//! Reading text one character at a time, forwards or backwards.

use crate::alphabet::{Alphabet, Class, Symbol};
use crate::look::Side;

/// Which way a program reads the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Direction {
    Forward,
    Reverse,
}

/// What to search and where. All offsets are bytes.
///
/// Matches lie inside `start..end`, but assertions see the whole of `text`:
/// `^` doesn't hold at `start` unless `start` is 0.
#[derive(Clone, Copy, Debug)]
pub struct Input<'t> {
    pub text: &'t [u8],
    pub start: usize,
    pub end: usize,
    /// The match must begin exactly where the search begins.
    pub anchored: bool,
    /// Any match will do, so stop at the first sign of one. The end reported is
    /// the first position at which some match is known to end.
    pub earliest: bool,
}

impl<'t> Input<'t> {
    pub fn new(text: &'t [u8]) -> Input<'t> {
        Input {
            text,
            start: 0,
            end: text.len(),
            anchored: false,
            earliest: false,
        }
    }

    pub fn span(self, start: usize, end: usize) -> Input<'t> {
        assert!(start <= end && end <= self.text.len());
        Input { start, end, ..self }
    }

    pub fn anchored(self, anchored: bool) -> Input<'t> {
        Input { anchored, ..self }
    }

    pub fn earliest(self, earliest: bool) -> Input<'t> {
        Input { earliest, ..self }
    }

    /// Where a search in `dir` begins.
    pub fn origin(&self, dir: Direction) -> usize {
        match dir {
            Direction::Forward => self.start,
            Direction::Reverse => self.end,
        }
    }

    /// The next symbol a search in `dir` consumes at `at`, and where it leaves
    /// off. `None` once the span is used up.
    #[inline]
    pub fn step(&self, dir: Direction, at: usize) -> Option<(Symbol, usize)> {
        match dir {
            Direction::Forward if at < self.end => {
                let (symbol, len) = decode(self.text, at);
                Some((symbol, at + len))
            }
            Direction::Reverse if at > self.start => {
                let (symbol, len) = decode_before(self.text, at);
                Some((symbol, at - len))
            }
            _ => None,
        }
    }

    /// The symbol to the left of `at`, ignoring the span.
    pub fn symbol_before(&self, at: usize) -> Symbol {
        decode_before(self.text, at).0
    }

    /// The symbol to the right of `at`, ignoring the span.
    pub fn symbol_after(&self, at: usize) -> Symbol {
        decode(self.text, at).0
    }

    /// Both sides of `at` as assertions see them, in text order.
    pub fn sides(&self, alphabet: &Alphabet, at: usize) -> (Side, Side) {
        let side = |s| alphabet.side(alphabet.class(s));
        (side(self.symbol_before(at)), side(self.symbol_after(at)))
    }

    /// The class of the symbol a search in `dir` would meet at `at`, looking
    /// past the end of the span if it has to.
    pub fn class_ahead(&self, alphabet: &Alphabet, dir: Direction, at: usize) -> Class {
        alphabet.class(match dir {
            Direction::Forward => self.symbol_after(at),
            Direction::Reverse => self.symbol_before(at),
        })
    }
}

/// The symbol that starts at `at` and its length in bytes. Past the end it is
/// `Edge` with length 0.
#[inline]
pub fn decode(text: &[u8], at: usize) -> (Symbol, usize) {
    let Some(&first) = text.get(at) else {
        return (Symbol::Edge, 0);
    };
    let len = match first {
        0..=0x7F => return (Symbol::Char(first as char), 1),
        0xC2..=0xDF => 2,
        0xE0..=0xEF => 3,
        0xF0..=0xF4 => 4,
        _ => return (Symbol::Invalid, 1),
    };
    let char = text
        .get(at..at + len)
        .and_then(|bytes| std::str::from_utf8(bytes).ok())
        .and_then(|s| s.chars().next());
    match char {
        Some(c) => (Symbol::Char(c), len),
        None => (Symbol::Invalid, 1),
    }
}

/// The symbol that ends at `at` and its length in bytes. At 0 it is `Edge` with
/// length 0. Splits any text into the same symbols as [`decode`].
#[inline]
pub fn decode_before(text: &[u8], at: usize) -> (Symbol, usize) {
    if at == 0 {
        return (Symbol::Edge, 0);
    }
    let last = text[at - 1];
    if last < 0x80 {
        return (Symbol::Char(last as char), 1);
    }
    for len in 2..=4.min(at) {
        if let (Symbol::Char(c), n) = decode(text, at - len) {
            if n == len {
                return (Symbol::Char(c), len);
            }
        }
    }
    (Symbol::Invalid, 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_directions_split_text_the_same_way() {
        let mut rng = crate::testkit::Rng::new(3);
        // Pieces of real characters, so that broken ones turn up often.
        let bytes = b"a\n\xC3\xA9\xE2\x82\xAC\xF0\x9F\x98\x80\xED\xA0\x80\xFF\xC0";
        for _ in 0..200_000 {
            let text: Vec<u8> = (0..rng.below(9))
                .map(|_| bytes[rng.below(bytes.len())])
                .collect();
            let input = Input::new(&text);
            let mut forward = vec![];
            let mut at = 0;
            while let Some((s, next)) = input.step(Direction::Forward, at) {
                forward.push((at, next, s));
                at = next;
            }
            let mut backward = vec![];
            while let Some((s, next)) = input.step(Direction::Reverse, at) {
                backward.push((next, at, s));
                at = next;
            }
            backward.reverse();
            assert_eq!(forward, backward, "{text:x?}");
            let ours: String = forward
                .iter()
                .filter_map(|x| match x.2 {
                    Symbol::Char(c) => Some(c),
                    _ => None,
                })
                .collect();
            let std: String = text.utf8_chunks().map(|c| c.valid()).collect();
            assert_eq!(ours, std);
        }
    }
}
