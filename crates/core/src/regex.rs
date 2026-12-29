//! The front door: compile a pattern, then ask it questions.

use std::cell::RefCell;

use crate::ast::Ast;
use crate::compile::{self, compile};
use crate::dfa::{self, DfaCache};
use crate::error::{Error, ErrorKind};
use crate::input::{decode, Direction, Input};
use crate::parser::{parse, Flags};
use crate::pike::{self, PikeCache};
use crate::program::{Program, Slots};

/// The most slots, over all threads, that a search for groups may need: 64 MB.
const MOST_THREAD_SLOTS: usize = 1 << 22;

/// How to compile a pattern.
#[derive(Clone, Copy, Debug)]
pub struct Options {
    pub flags: Flags,
    /// The most NFA states a pattern may compile to.
    pub state_limit: usize,
    /// The most memory each of the two DFA tables may take.
    pub dfa_bytes: usize,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            flags: Flags::default(),
            state_limit: compile::DEFAULT_STATE_LIMIT,
            dfa_bytes: dfa::DEFAULT_CACHE_BYTES,
        }
    }
}

/// A match, as byte offsets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Match {
    pub start: usize,
    pub end: usize,
}

/// A compiled pattern.
///
/// It holds its working memory, so it is not `Sync`; clone it to search from
/// another thread.
#[derive(Debug)]
pub struct Regex {
    pattern: String,
    options: Options,
    ast: Ast,
    names: Vec<Option<String>>,
    forward: Program,
    reverse: Program,
    cache: RefCell<Cache>,
}

#[derive(Debug)]
struct Cache {
    pike: PikeCache,
    forward: DfaCache,
    reverse: DfaCache,
}

impl Cache {
    fn new(forward: &Program, reverse: &Program, bytes: usize) -> RefCell<Cache> {
        RefCell::new(Cache {
            pike: PikeCache::default(),
            forward: DfaCache::new(forward, bytes),
            reverse: DfaCache::new(reverse, bytes),
        })
    }
}

impl Clone for Regex {
    fn clone(&self) -> Regex {
        Regex {
            pattern: self.pattern.clone(),
            options: self.options,
            ast: self.ast.clone(),
            names: self.names.clone(),
            forward: self.forward.clone(),
            reverse: self.reverse.clone(),
            cache: Cache::new(&self.forward, &self.reverse, self.options.dfa_bytes),
        }
    }
}

impl Regex {
    pub fn new(pattern: &str) -> Result<Regex, Error> {
        Regex::with_options(pattern, Options::default())
    }

    pub fn with_options(pattern: &str, options: Options) -> Result<Regex, Error> {
        let parsed = parse(pattern, options.flags)?;
        let groups = parsed.names.len();
        let build = |dir| compile(&parsed.ast, groups, dir, options.state_limit);
        let forward = build(Direction::Forward)?;
        let reverse = build(Direction::Reverse)?;
        // There is at most one thread for each of these, and it carries every slot.
        let waiting = forward.insts().iter().filter(|i| i.is_stop()).count();
        if waiting.saturating_mul(forward.slots()) > MOST_THREAD_SLOTS {
            let message = "too big: too many groups for a pattern this long";
            return Err(Error::new(ErrorKind::TooBig, message, parsed.ast.span));
        }
        Ok(Regex {
            pattern: pattern.to_string(),
            options,
            cache: Cache::new(&forward, &reverse, options.dfa_bytes),
            ast: parsed.ast,
            names: parsed.names,
            forward,
            reverse,
        })
    }

    pub fn is_match(&self, text: &[u8]) -> bool {
        self.is_match_in(&Input::new(text))
    }

    pub fn is_match_in(&self, input: &Input) -> bool {
        let input = input.earliest(true);
        let cache = &mut *self.cache.borrow_mut();
        match dfa::search(&self.forward, &mut cache.forward, &input) {
            Ok(end) => end.is_some(),
            Err(dfa::GaveUp) => {
                let mut slots = vec![None; self.forward.slots()];
                pike::search(&self.forward, &mut cache.pike, &input, &mut slots)
            }
        }
    }

    /// The leftmost match.
    pub fn find(&self, text: &[u8]) -> Option<Match> {
        self.find_in(&Input::new(text))
    }

    /// The leftmost match within `input`.
    ///
    /// One DFA runs forward to where the match ends. A second runs the pattern
    /// backwards from there to where it starts. If either gives up, the NFA
    /// answers.
    pub fn find_in(&self, input: &Input) -> Option<Match> {
        let cache = &mut *self.cache.borrow_mut();
        self.find_with(cache, input)
    }

    fn find_with(&self, cache: &mut Cache, input: &Input) -> Option<Match> {
        let ends = dfa::search(&self.forward, &mut cache.forward, input).and_then(|end| {
            let Some(end) = end else { return Ok(None) };
            if input.anchored {
                return Ok(Some((input.start, end)));
            }
            let back = input.span(input.start, end).anchored(true).earliest(false);
            let start = dfa::search(&self.reverse, &mut cache.reverse, &back)?;
            Ok(Some((start.expect("a match that ends has a start"), end)))
        });
        match ends {
            Ok(ends) => ends.map(|(start, end)| Match { start, end }),
            Err(dfa::GaveUp) => {
                let mut slots = vec![None; self.forward.slots()];
                pike::search(&self.forward, &mut cache.pike, input, &mut slots).then(|| Match {
                    start: slots[0].expect("set on a match"),
                    end: slots[1].expect("set on a match"),
                })
            }
        }
    }

    /// The leftmost match and what each group matched: slot `2n` is where group
    /// `n` starts, slot `2n + 1` where it ends.
    pub fn captures(&self, text: &[u8]) -> Option<Slots> {
        self.captures_in(&Input::new(text))
    }

    /// The DFAs find the match first, so the NFA only reads the text inside it.
    pub fn captures_in(&self, input: &Input) -> Option<Slots> {
        let cache = &mut *self.cache.borrow_mut();
        let found = self.find_with(cache, input)?;
        let mut slots = vec![None; self.forward.slots()];
        if self.forward.groups() == 1 {
            slots[0] = Some(found.start);
            slots[1] = Some(found.end);
            return Some(slots);
        }
        // Cutting the text off at the end of the match can't change the answer:
        // a way of matching preferred over this one never matches anywhere.
        let inside = input.span(found.start, found.end).anchored(true);
        let ok = pike::search(&self.forward, &mut cache.pike, &inside, &mut slots);
        debug_assert!(ok && slots[1] == Some(found.end));
        ok.then_some(slots)
    }

    /// Every match, left to right, none overlapping.
    pub fn find_iter<'r, 't>(&'r self, text: &'t [u8]) -> FindIter<'r, 't> {
        FindIter {
            regex: self,
            walk: Walk::new(Input::new(text)),
        }
    }

    pub fn captures_iter<'r, 't>(&'r self, text: &'t [u8]) -> CapturesIter<'r, 't> {
        CapturesIter {
            regex: self,
            walk: Walk::new(Input::new(text)),
        }
    }

    pub fn pattern(&self) -> &str {
        &self.pattern
    }

    pub fn ast(&self) -> &Ast {
        &self.ast
    }

    /// The name of each group; index 0 is the whole match.
    pub fn group_names(&self) -> &[Option<String>] {
        &self.names
    }

    /// The machine that reads left to right.
    pub fn forward(&self) -> &Program {
        &self.forward
    }

    /// The machine that reads right to left, used to find where a match starts.
    pub fn reverse(&self) -> &Program {
        &self.reverse
    }

    /// States held right now by the forward and reverse DFA tables.
    pub fn dfa_states(&self) -> (usize, usize) {
        let cache = self.cache.borrow();
        (cache.forward.states(), cache.reverse.states())
    }
}

/// Steps from match to match. An empty match is skipped when it touches the end
/// of the one before, so the walk always moves on.
struct Walk<'t> {
    input: Input<'t>,
    last_end: Option<usize>,
    done: bool,
}

impl<'t> Walk<'t> {
    fn new(input: Input<'t>) -> Walk<'t> {
        Walk {
            input,
            last_end: None,
            done: false,
        }
    }

    fn next<T>(&mut self, find: impl Fn(&Input) -> Option<(Match, T)>) -> Option<T> {
        while !self.done {
            let Some((m, value)) = find(&self.input) else {
                self.done = true;
                break;
            };
            if m.start == m.end && self.last_end == Some(m.end) {
                let (_, len) = decode(self.input.text, self.input.start);
                if len == 0 {
                    self.done = true;
                } else {
                    self.input.start += len;
                }
                continue;
            }
            self.input.start = m.end;
            self.last_end = Some(m.end);
            return Some(value);
        }
        None
    }
}

pub struct FindIter<'r, 't> {
    regex: &'r Regex,
    walk: Walk<'t>,
}

impl Iterator for FindIter<'_, '_> {
    type Item = Match;

    fn next(&mut self) -> Option<Match> {
        let regex = self.regex;
        self.walk.next(|input| regex.find_in(input).map(|m| (m, m)))
    }
}

pub struct CapturesIter<'r, 't> {
    regex: &'r Regex,
    walk: Walk<'t>,
}

impl Iterator for CapturesIter<'_, '_> {
    type Item = Slots;

    fn next(&mut self) -> Option<Slots> {
        let regex = self.regex;
        self.walk.next(|input| {
            let slots = regex.captures_in(input)?;
            let m = Match {
                start: slots[0].expect("set on a match"),
                end: slots[1].expect("set on a match"),
            };
            Some((m, slots))
        })
    }
}
