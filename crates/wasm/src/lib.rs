//! The engine as a WebAssembly module for the page.
//!
//! Strings go in as UTF-8 in memory from [`lens_alloc`] and come out as JSON.
//! `web/engine.js` is the other half. All offsets are bytes.

mod json;

use regex_lens::input::{decode, Direction, Input};
use regex_lens::look::Side;
use regex_lens::program::{Inst, Program};
use regex_lens::trace::{DfaTrace, PikeTrace};
use regex_lens::{dfa, pike, Error, ErrorKind, Flags, Options, Regex};

use json::Json;

/// Matches listed by [`search`] and [`explain`] at most.
const MAX_MATCHES: usize = 1000;

/// Compiles `pattern` and records the first search of `text` that begins at
/// byte `from`. `flags` is any of the letters `imsU`.
///
/// ```text
/// {"error": {"kind": "syntax|unsupported|too big", "message", "start", "end"}}
/// ```
/// or
/// ```text
/// {"tree": "(cat ...)",            printed Ast
///  "listing": "forward start=...", printed Program
///  "groups": [null, "name", ...],
///  "states": [{"op": "set|any|union|look|save|match", "next": [id, ...],
///              "span": [start, end], "label": "..."}],
///  "start": id, "searchStart": id,
///  "classes": ["[a-z]", ..., "broken byte", "edge"],
///  "symbols": [{"at", "len", "text": "a" or null if broken, "class"}],
///  "nfa": {"steps": [{"at", "len", "class", "visited": [id], "advanced": [i],
///                     "threads": [{"state", "slots"}], "matched": i or null}],
///          "result": slots or null, "truncated"},
///  "dfa": {"states": [{"nfa": [id], "before": "edge|newline|word|other|broken", "dead"}],
///          "steps": [{"at", "class", "from", "to", "built", "matched"}],
///          "result": end or null, "truncated"},
///  "matches": [slots, ...]}        every match in the text
/// ```
pub fn explain(pattern: &str, flags: &str, text: &[u8], from: usize, max_steps: usize) -> String {
    let mut j = Json::default();
    let regex = match compile(pattern, flags) {
        Ok(regex) => regex,
        Err(e) => {
            error(&mut j, &e);
            return j.finish();
        }
    };
    let program = regex.forward();
    let input = Input::new(text).span(from.min(text.len()), text.len());
    j.object(|j| {
        j.key("tree").string(&regex.ast().to_string());
        j.key("listing").string(&program.to_string());
        j.key("groups")
            .list(regex.group_names(), |j, name| match name {
                Some(name) => j.string(name),
                None => j.null(),
            });
        states(j.key("states"), program, pattern);
        j.key("start").number(program.start() as usize);
        j.key("searchStart").number(program.search_start() as usize);
        classes(j.key("classes"), program);
        symbols(j.key("symbols"), program, text);
        nfa(j.key("nfa"), &pike::trace(program, &input, max_steps));
        dfa_trace(j.key("dfa"), &dfa::trace(program, &input, max_steps));
        let matches = regex.captures_iter(text).take(MAX_MATCHES);
        j.key("matches").list(matches, |j, slots| j.slots(&slots));
    });
    j.finish()
}

/// Finds matches the fast way: `{"matches": [[start, end], ...], "states": n}`,
/// where `states` counts the DFA states that took. Errors are as in [`explain`].
pub fn search(pattern: &str, flags: &str, text: &[u8]) -> String {
    let mut j = Json::default();
    match compile(pattern, flags) {
        Ok(regex) => j.object(|j| {
            let matches = regex.find_iter(text).take(MAX_MATCHES);
            j.key("matches")
                .list(matches, |j, m| j.list([m.start, m.end], Json::number));
            let (forward, reverse) = regex.dfa_states();
            j.key("states").number(forward + reverse);
        }),
        Err(e) => error(&mut j, &e),
    }
    j.finish()
}

fn compile(pattern: &str, flags: &str) -> Result<Regex, Error> {
    let on = |letter| flags.contains(letter);
    let flags = Flags {
        ignore_case: on('i'),
        multi_line: on('m'),
        dot_all: on('s'),
        swap_greed: on('U'),
    };
    let options = Options {
        flags,
        ..Options::default()
    };
    Regex::with_options(pattern, options)
}

fn error(j: &mut Json, e: &Error) {
    j.object(|j| {
        j.key("error").object(|j| {
            j.key("kind").string(match e.kind {
                ErrorKind::Syntax => "syntax",
                ErrorKind::Unsupported => "unsupported",
                ErrorKind::TooBig => "too big",
            });
            j.key("message").string(&e.message);
            j.key("start").number(e.span.start);
            j.key("end").number(e.span.end);
        })
    });
}

fn states(j: &mut Json, program: &Program, pattern: &str) {
    j.list(0..program.len() as u32, |j, id| {
        let span = program.span(id);
        let source = || pattern[span.start..span.end].to_string();
        let (op, next, label) = match program.inst(id) {
            Inst::Set { next, .. } => ("set", vec![*next], source()),
            Inst::Any { next } => ("any", vec![*next], "any".to_string()),
            Inst::Union { next } => ("union", next.clone(), source()),
            Inst::Look { next, .. } => ("look", vec![*next], source()),
            Inst::Save { slot, next } => ("save", vec![*next], slot.to_string()),
            Inst::Match => ("match", vec![], "match".to_string()),
        };
        j.object(|j| {
            j.key("op").string(op);
            j.key("next").numbers(&next);
            j.key("span").list([span.start, span.end], Json::number);
            j.key("label").string(&label);
        });
    });
}

fn classes(j: &mut Json, program: &Program) {
    let alphabet = program.alphabet();
    j.list(0..alphabet.len() as u16, |j, class| {
        if class == alphabet.invalid() {
            j.string("broken byte");
        } else if class == alphabet.edge() {
            j.string("edge");
        } else {
            j.string(&short(&alphabet.members(class).to_string()));
        }
    });
}

/// `\w` alone is 796 ranges, more than anyone wants to read.
fn short(set: &str) -> String {
    match set.char_indices().nth(40) {
        Some((at, _)) => format!("{}…]", &set[..at]),
        None => set.to_string(),
    }
}

fn symbols(j: &mut Json, program: &Program, text: &[u8]) {
    let input = Input::new(text);
    let mut at = 0;
    let all = std::iter::from_fn(|| {
        let (symbol, next) = input.step(Direction::Forward, at)?;
        let start = std::mem::replace(&mut at, next);
        Some((start, next, symbol))
    });
    j.list(all, |j, (start, end, symbol)| {
        j.object(|j| {
            j.key("at").number(start);
            j.key("len").number(end - start);
            match std::str::from_utf8(&text[start..end]) {
                Ok(s) => j.key("text").string(s),
                Err(_) => j.key("text").null(),
            }
            j.key("class")
                .number(program.alphabet().class(symbol) as usize);
        });
    });
    debug_assert_eq!(decode(text, at).1, 0);
}

fn nfa(j: &mut Json, trace: &PikeTrace) {
    j.object(|j| {
        j.key("steps").list(&trace.steps, |j, step| {
            j.object(|j| {
                j.key("at").number(step.at);
                j.key("len").number(step.len);
                j.key("class").number(step.class as usize);
                j.key("visited").numbers(&step.visited);
                j.key("threads").list(&step.threads, |j, thread| {
                    j.object(|j| {
                        j.key("state").number(thread.state as usize);
                        j.key("slots").slots(&thread.slots);
                    });
                });
                j.key("advanced").list(&step.advanced, |j, &i| j.number(i));
                j.key("matched").maybe(step.matched);
            });
        });
        match &trace.result {
            Some(slots) => j.key("result").slots(slots),
            None => j.key("result").null(),
        }
        j.key("truncated").boolean(trace.truncated);
    });
}

fn dfa_trace(j: &mut Json, trace: &DfaTrace) {
    j.object(|j| {
        j.key("states").list(&trace.states, |j, state| {
            j.object(|j| {
                j.key("nfa").numbers(&state.nfa);
                j.key("before").string(match state.before {
                    Side::Edge => "edge",
                    Side::Newline => "newline",
                    Side::Word => "word",
                    Side::Other => "other",
                    Side::Invalid => "broken",
                });
                j.key("dead").boolean(state.dead);
            });
        });
        j.key("steps").list(&trace.steps, |j, step| {
            j.object(|j| {
                j.key("at").number(step.at);
                j.key("class").number(step.class as usize);
                j.key("from").number(step.from as usize);
                j.key("to").number(step.to as usize);
                j.key("built").boolean(step.built);
                j.key("matched").boolean(step.matched);
            });
        });
        j.key("result").maybe(trace.result);
        j.key("truncated").boolean(trace.truncated);
    });
}

/// The raw exports. Nothing outside this module is unsafe.
#[cfg(target_arch = "wasm32")]
mod exports {
    /// Gives the page `len` bytes to write into.
    #[no_mangle]
    pub extern "C" fn lens_alloc(len: usize) -> *mut u8 {
        Box::into_raw(vec![0u8; len].into_boxed_slice()).cast()
    }

    /// Takes back memory from [`lens_alloc`] or from a returned string.
    ///
    /// # Safety
    ///
    /// `ptr` and `len` must be one such piece, freed once.
    #[no_mangle]
    pub unsafe extern "C" fn lens_free(ptr: *mut u8, len: usize) {
        drop(unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr, len)) });
    }

    /// # Safety
    ///
    /// Each pointer must be from [`lens_alloc`] and hold as many bytes as said.
    #[no_mangle]
    pub unsafe extern "C" fn lens_explain(
        pattern: *const u8,
        pattern_len: usize,
        flags: *const u8,
        flags_len: usize,
        text: *const u8,
        text_len: usize,
        from: usize,
        max_steps: usize,
    ) -> u64 {
        let [pattern, flags, text] = unsafe {
            [
                slice(pattern, pattern_len),
                slice(flags, flags_len),
                slice(text, text_len),
            ]
        };
        give(super::explain(
            &utf8(pattern),
            &utf8(flags),
            text,
            from,
            max_steps,
        ))
    }

    /// # Safety
    ///
    /// As for [`lens_explain`].
    #[no_mangle]
    pub unsafe extern "C" fn lens_search(
        pattern: *const u8,
        pattern_len: usize,
        flags: *const u8,
        flags_len: usize,
        text: *const u8,
        text_len: usize,
    ) -> u64 {
        let [pattern, flags, text] = unsafe {
            [
                slice(pattern, pattern_len),
                slice(flags, flags_len),
                slice(text, text_len),
            ]
        };
        give(super::search(&utf8(pattern), &utf8(flags), text))
    }

    unsafe fn slice<'a>(ptr: *const u8, len: usize) -> &'a [u8] {
        unsafe { std::slice::from_raw_parts(ptr, len) }
    }

    fn utf8(bytes: &[u8]) -> std::borrow::Cow<'_, str> {
        String::from_utf8_lossy(bytes)
    }

    /// Hands a string to the page: address in the high half, length in the low.
    fn give(text: String) -> u64 {
        let bytes = Box::leak(text.into_bytes().into_boxed_slice());
        (bytes.as_ptr() as u64) << 32 | bytes.len() as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explains_a_search() {
        let out = explain(r"(\w+)@", "", b"hi ada@x", 0, 100);
        for part in [
            r#""matches":[[3,7,3,6]]"#,
            r#""result":[3,7,3,6]"#,
            r#""label":"\\w""#,
            r#"{"at":2,"len":1,"text":" ","class":"#,
        ] {
            assert!(out.contains(part), "{part} in {out}");
        }
        assert!(explain("(", "", b"", 0, 9).starts_with(r#"{"error":{"kind":"syntax""#));
        assert!(explain("é", "i", b"\xFF", 0, 9).contains(r#""text":null"#));
    }

    #[test]
    fn searches() {
        let out = search("a+", "i", b"xaAb a");
        assert!(
            out.starts_with(r#"{"matches":[[1,3],[5,6]],"states":"#),
            "{out}"
        );
    }
}
