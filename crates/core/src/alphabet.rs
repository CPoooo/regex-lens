//! Groups all characters into the few classes a program can tell apart.
//!
//! For `[a-z]+\d` there are three kinds of character: `a-z`, digits and
//! everything else. Two characters share a class when every set in the program
//! contains both or neither, so the DFA needs one table column per class
//! instead of one per character.

use std::collections::{HashMap, HashSet};

use crate::charset::CharSet;
use crate::look::Side;
use crate::unicode;

/// A class number. Characters come first, then [`Alphabet::invalid`], then
/// [`Alphabet::edge`].
pub type Class = u16;

/// One step of the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Symbol {
    Char(char),
    /// One byte that isn't part of valid UTF-8.
    Invalid,
    /// Past either end of the text.
    Edge,
}

#[derive(Clone, Debug)]
pub struct Alphabet {
    ascii: [Class; 128],
    /// First character of each run and the class of that run.
    runs: Vec<(char, Class)>,
    /// One member of each character class.
    samples: Vec<char>,
    sides: Vec<Side>,
}

impl Alphabet {
    /// `lines` keeps `\n` apart from everything else; `words` keeps `\w` apart.
    /// `None` if there are more classes than a [`Class`] can number.
    pub fn new<'a>(
        sets: impl IntoIterator<Item = &'a CharSet>,
        lines: bool,
        words: bool,
    ) -> Option<Alphabet> {
        let (newline, word) = (CharSet::single('\n'), unicode::word());
        let mut distinct: HashSet<&CharSet> = sets.into_iter().collect();
        if lines {
            distinct.insert(&newline);
        }
        if words {
            distinct.insert(&word);
        }

        // Sweep the boundaries of every range, tracking which sets we're in.
        // Each set has a random-looking mark, and the marks of the sets we're
        // in, combined by xor, name the class. With 128 bits, two classes that
        // share a name by chance aren't a practical concern.
        let mut flips: Vec<(char, u128)> = Vec::new();
        for (i, set) in distinct.iter().enumerate() {
            let mark =
                u128::from(scramble(2 * i as u64)) << 64 | u128::from(scramble(2 * i as u64 + 1));
            for &(lo, hi) in set.ranges() {
                flips.push((lo, mark));
                if let Some(after) = crate::charset::next_char(hi) {
                    flips.push((after, mark));
                }
            }
        }
        flips.sort_unstable();
        let mut inside = 0u128;
        let mut ids: HashMap<u128, Class> = HashMap::new();
        let mut runs: Vec<(char, Class)> = Vec::new();
        let mut samples = Vec::new();
        let mut at = 0;
        let mut from = '\0';
        loop {
            while at < flips.len() && flips[at].0 == from {
                inside ^= flips[at].1;
                at += 1;
            }
            // Two numbers are kept for `invalid` and `edge`.
            if ids.len() > Class::MAX as usize - 2 {
                return None;
            }
            let id = *ids.entry(inside).or_insert_with(|| {
                samples.push(from);
                samples.len() as Class - 1
            });
            if runs.last().is_none_or(|r| r.1 != id) {
                runs.push((from, id));
            }
            match flips.get(at) {
                Some(&(c, _)) => from = c,
                None => break,
            }
        }

        let sides = samples
            .iter()
            .map(|&c| match c {
                '\n' => Side::Newline,
                c if word.contains(c) => Side::Word,
                _ => Side::Other,
            })
            .chain([Side::Invalid, Side::Edge])
            .collect();
        let mut alphabet = Alphabet {
            ascii: [0; 128],
            runs,
            samples,
            sides,
        };
        for b in 0..128u8 {
            alphabet.ascii[b as usize] = alphabet.lookup(b as char);
        }
        Some(alphabet)
    }

    /// The classes that make up `set`, one of those the alphabet was made from.
    /// A class can be listed more than once.
    pub fn classes_in<'a>(&'a self, set: &'a CharSet) -> impl Iterator<Item = Class> + 'a {
        set.ranges().iter().flat_map(|&(lo, hi)| {
            let first = self.runs.partition_point(|r| r.0 <= lo) - 1;
            let inside = self.runs[first..].iter().take_while(move |r| r.0 <= hi);
            inside.map(|r| r.1)
        })
    }

    fn lookup(&self, c: char) -> Class {
        let at = self.runs.partition_point(|r| r.0 <= c);
        self.runs[at - 1].1
    }

    /// How many classes there are, counting `invalid` and `edge`.
    pub fn len(&self) -> usize {
        self.sides.len()
    }

    pub fn is_empty(&self) -> bool {
        false
    }

    /// How many classes stand for characters: `0..char_classes()`.
    pub fn char_classes(&self) -> usize {
        self.samples.len()
    }

    /// The class of a byte that isn't valid UTF-8.
    pub fn invalid(&self) -> Class {
        self.samples.len() as Class
    }

    /// The class of the ends of the text.
    pub fn edge(&self) -> Class {
        self.samples.len() as Class + 1
    }

    /// The class of an ASCII byte. `b` must be below 128.
    #[inline(always)]
    pub fn ascii(&self, b: u8) -> Class {
        self.ascii[b as usize]
    }

    #[inline]
    pub fn class(&self, symbol: Symbol) -> Class {
        match symbol {
            Symbol::Char(c) if c.is_ascii() => self.ascii[c as usize],
            Symbol::Char(c) => self.lookup(c),
            Symbol::Invalid => self.invalid(),
            Symbol::Edge => self.edge(),
        }
    }

    /// What assertions see when a member of `class` is next to a position.
    ///
    /// Only as fine as the program needs: if it has no line assertion, a class
    /// can hold both `\n` and `x`, and this answers for one of them.
    pub fn side(&self, class: Class) -> Side {
        self.sides[class as usize]
    }

    /// A member of a character class; `None` for `invalid` and `edge`.
    pub fn sample(&self, class: Class) -> Option<char> {
        self.samples.get(class as usize).copied()
    }

    /// Every character in `class`.
    pub fn members(&self, class: Class) -> CharSet {
        let ends = self.runs[1..]
            .iter()
            .map(|r| crate::charset::prev_char(r.0).expect("runs start above zero"))
            .chain([char::MAX]);
        CharSet::new(
            self.runs
                .iter()
                .zip(ends)
                .filter(|(r, _)| r.1 == class)
                .map(|(r, hi)| (r.0, hi)),
        )
    }
}

/// Spreads a small number over 64 bits (the finishing step of splitmix64).
fn scramble(n: u64) -> u64 {
    let n = (n + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let n = (n ^ n >> 30).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let n = (n ^ n >> 27).wrapping_mul(0x94D0_49BB_1331_11EB);
    n ^ n >> 31
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classes_agree_with_the_sets_they_came_from() {
        let sets = [
            CharSet::new([('a', 'm'), ('é', 'é')]),
            CharSet::new([('g', 'z')]),
            unicode::digit(),
        ];
        let alphabet = Alphabet::new(&sets, true, true).unwrap();
        let word = unicode::word();
        for c in '\0'..=char::MAX {
            let class = alphabet.class(Symbol::Char(c));
            let sample = alphabet.sample(class).unwrap();
            for set in &sets {
                assert_eq!(set.contains(c), set.contains(sample), "{c:?}");
            }
            let side = match c {
                '\n' => Side::Newline,
                c if word.contains(c) => Side::Word,
                _ => Side::Other,
            };
            assert_eq!(alphabet.side(class), side);
        }
        let all = (0..alphabet.char_classes()).fold(CharSet::empty(), |s, c| {
            s.union(&alphabet.members(c as Class))
        });
        assert_eq!(all, CharSet::all());
    }

    #[test]
    fn letters_then_digit_has_three_classes() {
        let sets = [CharSet::new([('a', 'z')]), CharSet::new([('0', '9')])];
        let alphabet = Alphabet::new(&sets, false, false).unwrap();
        assert_eq!(alphabet.char_classes(), 3);
        assert_eq!(alphabet.len(), 5);
    }
}
