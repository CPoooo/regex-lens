//! Holds a pattern against the lines of a text.

use std::cell::RefCell;
use std::ops::Range;

use regex_lens::ast::{Ast, AstKind, Span};
use regex_lens::charset::CharSet;
use regex_lens::compile::{compile, DEFAULT_STATE_LIMIT};
use regex_lens::dfa::{self, DfaCache};
use regex_lens::input::{Direction, Input};
use regex_lens::look::{Look, Side};
use regex_lens::pike::{self, PikeCache};
use regex_lens::program::{Program, Slots};
use regex_lens::{Error, Match, Regex};

use crate::compile_pattern;

/// Before a whole word comes the start of the line or something that isn't
/// part of a word, and after it the same.
const WORD_BEFORE: &str = r"(?:^|\b{start}|\W)";
const WORD_AFTER: &str = r"(?:$|\b{end}|\W)";

/// A pattern ready to look for lines, and for matches within a line.
pub struct Matcher {
    /// Finds lines. It reads many at once, yet every match it finds lies
    /// within one line and is a match in that line by itself.
    lines: Program,
    caches: RefCell<(DfaCache, PikeCache)>,
    /// Finds matches in one line.
    regex: Regex,
    /// Only there if matches must be whole words. Then group 1 of both is the
    /// match, and this one is for where the search begins, when what is to the
    /// left is known not to be part of a word.
    here: Option<Regex>,
}

impl Matcher {
    pub fn new(pattern: &str, ignore_case: bool, words: bool) -> Result<Matcher, Error> {
        // On its own first, so that an error points into the user's pattern.
        let mut regex = compile_pattern(pattern, ignore_case)?;
        let mut here = None;
        if words {
            let whole = Span::new(0, pattern.len());
            let wrap = |before: &str| {
                compile_pattern(&format!("{before}({pattern}){WORD_AFTER}"), ignore_case)
                    .map_err(|e| Error { span: whole, ..e })
            };
            regex = wrap(WORD_BEFORE)?;
            here = Some(wrap("")?);
        }
        let mut ast = regex.ast().clone();
        confine_to_lines(&mut ast);
        let groups = regex.group_names().len();
        let lines = compile(&ast, groups, Direction::Forward, DEFAULT_STATE_LIMIT)?;
        let dfa = DfaCache::new(&lines, dfa::DEFAULT_CACHE_BYTES);
        Ok(Matcher {
            caches: RefCell::new((dfa, PikeCache::default())),
            lines,
            regex,
            here,
        })
    }

    /// The first line with a match among those that begin at `from` or later.
    /// `from` must be where a line begins.
    pub fn next_line(&self, text: &[u8], from: usize) -> Option<Range<usize>> {
        let input = Input::new(text).span(from, text.len()).earliest(true);
        let (dfa, pike) = &mut *self.caches.borrow_mut();
        let inside = dfa::search(&self.lines, dfa, &input).unwrap_or_else(|dfa::GaveUp| {
            let mut slots = vec![None; self.lines.slots()];
            pike::search(&self.lines, pike, &input, &mut slots);
            slots[1]
        })?;
        let is_newline = |&b: &u8| b == b'\n';
        let start = text[from..inside].iter().rposition(is_newline);
        let end = text[inside..].iter().position(is_newline);
        Some(start.map_or(from, |n| from + n + 1)..end.map_or(text.len(), |n| inside + n))
    }

    /// Every match in `line` that isn't empty. The slots are those of
    /// [`Regex::captures`], or only the first two if `groups` is false.
    pub fn matches(&self, line: &[u8], groups: bool) -> Vec<Slots> {
        let ends = |m: Match| vec![Some(m.start), Some(m.end)];
        let mut found: Vec<Slots> = match &self.here {
            Some(here) => whole_words(&self.regex, here, line).collect(),
            None if groups => self.regex.captures_iter(line).collect(),
            None => self.regex.find_iter(line).map(ends).collect(),
        };
        found.retain(|slots| slots[0] != slots[1]);
        found
    }

    /// States held by the DFA that finds lines.
    pub fn dfa_states(&self) -> usize {
        self.caches.borrow().0.states()
    }
}

/// Steps through the whole-word matches of a line.
///
/// `anywhere` has to read what is to the left of a match, so it can't find one
/// right where the search begins. `here` is asked about that place first.
///
/// A broken byte can't be read, so a match with a broken byte next to it counts
/// only if it is also the start or end of a word there.
fn whole_words<'a>(
    anywhere: &'a Regex,
    here: &'a Regex,
    line: &'a [u8],
) -> impl Iterator<Item = Slots> + 'a {
    let mut next = Some(0);
    std::iter::from_fn(move || {
        let input = Input::new(line).span(next?, line.len());
        let (before, _) = input.sides(anywhere.forward().alphabet(), input.start);
        let slots = match before {
            Side::Word => None,
            _ => here.captures_in(&input.anchored(true)),
        };
        let mut slots = slots.or_else(|| anywhere.captures_in(&input))?;
        slots.drain(..2);
        next = slots[1];
        if slots[0] == slots[1] {
            let after = input.step(Direction::Forward, next?);
            next = after.map(|(_, after)| after);
        }
        Some(slots)
    })
}

/// Changes a pattern for one line into one for a text of many: nothing in it
/// can read a `\n`, and the ends of the text become the ends of a line.
fn confine_to_lines(ast: &mut Ast) {
    match &mut ast.kind {
        AstKind::Set(set) => *set = set.difference(&CharSet::single('\n')),
        AstKind::Look(look @ Look::TextStart) => *look = Look::LineStart,
        AstKind::Look(look @ Look::TextEnd) => *look = Look::LineEnd,
        AstKind::Empty | AstKind::Look(_) => {}
        AstKind::Repeat { node, .. } | AstKind::Group { node, .. } => confine_to_lines(node),
        AstKind::Concat(items) | AstKind::Alternate(items) => {
            items.iter_mut().for_each(confine_to_lines);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(pattern: &str, words: bool, line: &str) -> Vec<(usize, usize)> {
        let matcher = Matcher::new(pattern, false, words).unwrap();
        let slots = matcher.matches(line.as_bytes(), true);
        slots
            .iter()
            .map(|s| (s[0].unwrap(), s[1].unwrap()))
            .collect()
    }

    #[test]
    fn whole_words_may_touch_each_other_and_try_other_ways_to_match() {
        assert_eq!(found("-", true, "--"), [(0, 1), (1, 2)]);
        assert_eq!(found("a|ab", true, "ab a"), [(0, 2), (3, 4)]);
        assert_eq!(found("-?1", true, "x-1 -1"), [(2, 3), (4, 6)]);
        assert_eq!(found("é+", true, "éé (é) ée"), [(0, 4), (6, 8)]);
        assert_eq!(found("x*", true, "ab x"), [(3, 4)]);
    }

    #[test]
    fn a_word_may_end_next_to_a_broken_byte_but_other_matches_may_not() {
        let matches = |pattern: &str, line: &[u8]| {
            let matcher = Matcher::new(pattern, false, true).unwrap();
            assert_eq!(
                matcher.next_line(line, 0).is_some(),
                !matcher.matches(line, false).is_empty()
            );
            matcher.next_line(line, 0).is_some()
        };
        assert!(matches("a", b"\xFFa\xFF"));
        assert!(!matches("-", b"-\xFF"));
        assert!(!matches("-", b"\xFF-"));
    }

    #[test]
    fn a_line_is_found_the_same_way_alone_and_among_others() {
        let mut rng = 1u64;
        let mut below = |n: u64| {
            rng = rng.wrapping_mul(6364136223846793005).wrapping_add(99);
            (rng >> 33) % n
        };
        let patterns = [
            "a", "^", "$", "^$", r"\Aa", r"b\z", "a.b", "a[^b]", r"\s", r"a\s*b", r"\ba", r"\B",
            r"a\Bb", "(?s)a.+b", "(?m)^b$", "a*", "\n", "(a|b)+é", r"\W", "é$",
        ];
        for pattern in patterns {
            for words in [false, true] {
                let matcher = Matcher::new(pattern, false, words).unwrap();
                for _ in 0..500 {
                    let pieces: [&[u8]; 7] = [b"a", b"b", b"\n", b"\n", b" ", b"\xC3\xA9", b"\xC3"];
                    let text: Vec<u8> = (0..below(12))
                        .flat_map(|_| pieces[below(7) as usize])
                        .copied()
                        .collect();
                    let mut ours = Vec::new();
                    let mut from = 0;
                    while from <= text.len() {
                        let Some(line) = matcher.next_line(&text, from) else {
                            break;
                        };
                        from = line.end + 1;
                        ours.push(line);
                    }
                    let mut start = 0;
                    let mut alone = Vec::new();
                    for line in text.split(|&b| b == b'\n') {
                        if matcher.next_line(line, 0).is_some() {
                            alone.push(start..start + line.len());
                        }
                        if !words {
                            let regex = Regex::new(pattern).unwrap();
                            let hit = matcher.next_line(line, 0).is_some();
                            assert_eq!(regex.is_match(line), hit, "{pattern} {line:?}");
                        }
                        start += line.len() + 1;
                    }
                    assert_eq!(ours, alone, "{pattern} {text:?}");
                }
            }
        }
    }
}
