//! The compiled form of a pattern: a small machine whose states either consume
//! one character or jump for free.
//!
//! This is Thompson's construction as Pike and Cox describe it. A program is a
//! nondeterministic finite automaton (NFA); the matchers differ only in how
//! they keep track of the many states it can be in.

use std::fmt;

use crate::alphabet::{Alphabet, Class};
use crate::ast::Span;
use crate::charset::CharSet;
use crate::input::Direction;
use crate::look::Look;

/// Index of an instruction in [`Program::insts`].
pub type StateId = u32;

/// A slot holds the text offset where a group starts (even) or ends (odd).
/// Slots 0 and 1 are the whole match.
pub type Slots = Vec<Option<usize>>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Inst {
    /// Consume one character that is in `set`. Never consumes an invalid byte.
    Set { set: CharSet, next: StateId },
    /// Consume one symbol of any kind, invalid bytes included. Only the loop
    /// that lets a search start late uses this.
    Any { next: StateId },
    /// Try each of `next` in order. Earlier ones win. Never empty.
    Union { next: Vec<StateId> },
    /// Go on only if the assertion holds here.
    Look { look: Look, next: StateId },
    /// Record the position in `slot`. The compiler emits these for groups
    /// only, so `slot` is 2 or more; matchers fill in slots 0 and 1.
    Save { slot: u32, next: StateId },
    /// A match ends here.
    Match,
}

impl Inst {
    /// Whether reaching this state consumes text or ends the match. The rest
    /// are followed at once, without reading anything.
    pub fn is_stop(&self) -> bool {
        matches!(self, Inst::Set { .. } | Inst::Any { .. } | Inst::Match)
    }
}

#[derive(Clone, Debug)]
pub struct Program {
    insts: Vec<Inst>,
    spans: Vec<Span>,
    start: StateId,
    search_start: StateId,
    direction: Direction,
    groups: usize,
    has_look: bool,
    alphabet: Alphabet,
    /// One bit per (state, class).
    accepts: Vec<u64>,
    row: usize,
}

/// The most bits the table behind [`Program::accepts`] may have: 64 MB.
const MOST_ACCEPT_BITS: usize = 1 << 29;

impl Program {
    /// Checks and finishes a program. `None` if it tells apart so many
    /// characters, in so many states, that its table would be too large.
    ///
    /// - `spans[i]` is the piece of pattern `insts[i]` came from.
    /// - `start` begins an anchored match.
    /// - `search_start` begins an unanchored search: a loop over `Any` that
    ///   prefers to enter `start`. A reverse program has no use for one and
    ///   passes `start` again.
    /// - `groups` counts capture groups including group 0.
    ///
    /// # Panics
    ///
    /// If a state is out of range, a union is empty or a slot has no group.
    pub fn new(
        insts: Vec<Inst>,
        spans: Vec<Span>,
        start: StateId,
        search_start: StateId,
        direction: Direction,
        groups: usize,
    ) -> Option<Program> {
        assert_eq!(insts.len(), spans.len());
        assert!(groups >= 1);
        let ok = |id: StateId| assert!((id as usize) < insts.len(), "no state {id}");
        ok(start);
        ok(search_start);
        let (mut lines, mut words, mut has_look) = (false, false, false);
        for inst in &insts {
            match inst {
                Inst::Set { next, .. } | Inst::Any { next } => ok(*next),
                Inst::Union { next } => {
                    assert!(!next.is_empty());
                    next.iter().for_each(|&n| ok(n));
                }
                Inst::Look { look, next } => {
                    ok(*next);
                    has_look = true;
                    words |= look.is_word();
                    lines |= matches!(look, Look::LineStart | Look::LineEnd);
                }
                Inst::Save { slot, next } => {
                    ok(*next);
                    assert!(*slot >= 2 && (*slot as usize) < groups * 2);
                }
                Inst::Match => {}
            }
        }
        let sets = insts.iter().filter_map(|i| match i {
            Inst::Set { set, .. } => Some(set),
            _ => None,
        });
        let alphabet = Alphabet::new(sets, lines, words)?;
        let row = alphabet.len().div_ceil(64);
        if row * 64 * insts.len() > MOST_ACCEPT_BITS {
            return None;
        }
        let mut accepts = vec![0u64; row * insts.len()];
        for (inst, bits) in insts.iter().zip(accepts.chunks_exact_mut(row)) {
            let mut accept = |class: Class| bits[class as usize / 64] |= 1 << (class % 64);
            match inst {
                Inst::Set { set, .. } => alphabet.classes_in(set).for_each(accept),
                Inst::Any { .. } => (0..alphabet.edge()).for_each(&mut accept),
                _ => {}
            }
        }
        Some(Program {
            insts,
            spans,
            start,
            search_start,
            direction,
            groups,
            has_look,
            alphabet,
            accepts,
            row,
        })
    }

    pub fn insts(&self) -> &[Inst] {
        &self.insts
    }

    #[inline]
    pub fn inst(&self, id: StateId) -> &Inst {
        &self.insts[id as usize]
    }

    /// How many states there are.
    pub fn len(&self) -> usize {
        self.insts.len()
    }

    pub fn is_empty(&self) -> bool {
        self.insts.is_empty()
    }

    /// The piece of pattern a state came from.
    pub fn span(&self, id: StateId) -> Span {
        self.spans[id as usize]
    }

    /// Where an anchored match begins.
    pub fn start(&self) -> StateId {
        self.start
    }

    /// Where an unanchored search begins.
    pub fn search_start(&self) -> StateId {
        self.search_start
    }

    pub fn direction(&self) -> Direction {
        self.direction
    }

    /// Capture groups, counting the whole match as one.
    pub fn groups(&self) -> usize {
        self.groups
    }

    /// Two per group.
    pub fn slots(&self) -> usize {
        self.groups * 2
    }

    /// Whether any state is an assertion.
    pub fn has_look(&self) -> bool {
        self.has_look
    }

    pub fn alphabet(&self) -> &Alphabet {
        &self.alphabet
    }

    /// Whether state `id` consumes a symbol of this class. Always false for
    /// states that don't consume and for the edge class.
    #[inline(always)]
    pub fn accepts(&self, id: StateId, class: Class) -> bool {
        let word = self.accepts[id as usize * self.row + class as usize / 64];
        word >> (class % 64) & 1 != 0
    }
}

/// One line per state. `lens explain` prints it and
/// `testkit::assemble` reads it back.
///
/// ```text
/// forward start=0 search=4 groups=1
/// 0: set [a-z] -> 1
/// 1: union 0 2
/// 2: look \b -> 3
/// 3: match
/// 4: union 0 5
/// 5: any -> 4
/// ```
impl fmt::Display for Program {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let direction = match self.direction {
            Direction::Forward => "forward",
            Direction::Reverse => "reverse",
        };
        writeln!(
            f,
            "{direction} start={} search={} groups={}",
            self.start, self.search_start, self.groups
        )?;
        for (i, inst) in self.insts.iter().enumerate() {
            write!(f, "{i}: ")?;
            match inst {
                Inst::Set { set, next } => writeln!(f, "set {set} -> {next}")?,
                Inst::Any { next } => writeln!(f, "any -> {next}")?,
                Inst::Union { next } => {
                    f.write_str("union")?;
                    next.iter().try_for_each(|n| write!(f, " {n}"))?;
                    f.write_str("\n")?;
                }
                Inst::Look { look, next } => writeln!(f, "look {look} -> {next}")?,
                Inst::Save { slot, next } => writeln!(f, "save {slot} -> {next}")?,
                Inst::Match => writeln!(f, "match")?,
            }
        }
        Ok(())
    }
}
