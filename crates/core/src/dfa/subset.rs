//! Works out one move of the DFA from the program: the subset construction.
//!
//! A DFA state is the list of NFA states the simulation would be in, most
//! preferred first. An assertion can't be settled before the next symbol is
//! known, so it stays in the list and is settled by the move that reads that
//! symbol. For the same reason a match is reported by the move that leaves the
//! position where it ends.

use super::SIDES;
use crate::alphabet::Class;
use crate::input::Direction;
use crate::look::{Look, Side};
use crate::program::{Inst, Program, StateId};

/// Working memory for building states of one program.
#[derive(Debug)]
pub struct Subset {
    /// The NFA states in the DFA state built last. Empty means dead.
    pub members: Vec<StateId>,
    /// What was behind the position when that state was entered, or `Other` if
    /// no assertion in it is waiting to know.
    pub behind: Side,
    /// The members of the state being left, with their assertions settled.
    settled: Vec<StateId>,
    walk: Walk,
}

impl Subset {
    pub fn new(program: &Program) -> Subset {
        Subset {
            members: Vec::new(),
            behind: Side::Other,
            settled: Vec::new(),
            walk: Walk::new(program),
        }
    }

    /// Builds the state a search is in before it has read anything.
    pub fn start(&mut self, program: &Program, from: StateId, behind: Side) {
        self.members.clear();
        self.walk.seen.clear();
        let answer = |look| answer_early(program.direction(), look, behind);
        self.walk.follow(program, from, &mut self.members, answer);
        self.finish(program, behind);
    }

    /// Builds the state that comes after the one with these `members` when the
    /// next symbol is of `class`. Returns whether a match ends before that
    /// symbol.
    pub fn step(
        &mut self,
        program: &Program,
        members: &[StateId],
        behind: Side,
        class: Class,
    ) -> bool {
        let ahead = program.alphabet().side(class);
        self.settle(program, members, behind, ahead);
        self.members.clear();
        self.walk.seen.clear();
        // For the state being built, the symbol is what lies behind.
        let answer = |look| answer_early(program.direction(), look, ahead);
        for &id in &self.settled {
            match program.inst(id) {
                Inst::Set { next, .. } | Inst::Any { next } if program.accepts(id, class) => {
                    let done = self.walk.follow(program, *next, &mut self.members, answer);
                    if done {
                        break;
                    }
                }
                _ => {}
            }
        }
        self.finish(program, ahead);
        let is_match = |id: &StateId| matches!(program.inst(*id), Inst::Match);
        self.settled.iter().any(is_match)
    }

    /// Fills `settled` from `members`, following the assertions that hold.
    fn settle(&mut self, program: &Program, members: &[StateId], behind: Side, ahead: Side) {
        self.settled.clear();
        self.walk.seen.clear();
        let answer = |look| Some(holds(program.direction(), look, behind, ahead));
        for &id in members {
            if let Inst::Union { .. } = program.inst(id) {
                self.walk.seen.insert(id);
            } else if self.walk.follow(program, id, &mut self.settled, answer) {
                break;
            }
        }
    }

    /// Drops what makes no difference, so that equal situations become equal
    /// states.
    fn finish(&mut self, program: &Program, behind: Side) {
        self.behind = Side::Other;
        if program.has_look() {
            let is_look = |id: &StateId| matches!(program.inst(*id), Inst::Look { .. });
            let last_look = self.members.iter().rposition(is_look);
            if last_look.is_some() {
                self.behind = behind;
            }
            let mut at = 0..;
            self.members.retain(|&id| {
                at.next() < last_look || !matches!(program.inst(id), Inst::Union { .. })
            });
        }
        if program.direction() == Direction::Reverse {
            // The longest match wins whatever the order.
            self.members.sort_unstable();
        }
    }
}

/// Follows free moves without recursion.
#[derive(Debug)]
struct Walk {
    seen: Seen,
    stack: Vec<StateId>,
    /// Unions a walk could come back to by way of an assertion.
    ///
    /// Preference order is the order in which one walk over the free moves
    /// first finds things, and a walk ignores a union that it is still busy
    /// with. When an assertion has to wait, its part of the walk happens later,
    /// and by then it would no longer be known which unions were being visited.
    /// So these are listed among the members, in the place they were met.
    revisited: Vec<bool>,
}

impl Walk {
    fn new(program: &Program) -> Walk {
        let ordered = program.direction() == Direction::Forward;
        Walk {
            seen: Seen::new(program.len()),
            stack: Vec::new(),
            revisited: match ordered && program.has_look() {
                true => unions_past_assertions(program),
                false => vec![false; program.len()],
            },
        }
    }

    /// Adds to `found` every state that consumes or matches and can be reached
    /// from `from`, in order of preference, unless it was seen before. An
    /// assertion `answer` can't decide is added itself.
    ///
    /// Returns true on reaching a match that makes anything found later
    /// irrelevant.
    fn follow(
        &mut self,
        program: &Program,
        from: StateId,
        found: &mut Vec<StateId>,
        answer: impl Fn(Look) -> Option<bool>,
    ) -> bool {
        self.stack.clear();
        self.stack.push(from);
        while let Some(id) = self.stack.pop() {
            if !self.seen.insert(id) {
                continue;
            }
            match program.inst(id) {
                Inst::Set { .. } | Inst::Any { .. } => found.push(id),
                Inst::Save { next, .. } => self.stack.push(*next),
                Inst::Union { next } => {
                    if self.revisited[id as usize] {
                        found.push(id);
                    }
                    self.stack.extend(next.iter().rev());
                }
                Inst::Look { look, next } => match answer(*look) {
                    Some(true) => self.stack.push(*next),
                    Some(false) => {}
                    None => found.push(id),
                },
                Inst::Match => {
                    found.push(id);
                    if program.direction() == Direction::Forward {
                        return true;
                    }
                }
            }
        }
        false
    }
}

/// Whether `look` holds between what a search has just read and what it is
/// about to read.
fn holds(direction: Direction, look: Look, behind: Side, ahead: Side) -> bool {
    match direction {
        Direction::Forward => look.holds(behind, ahead),
        Direction::Reverse => look.holds(ahead, behind),
    }
}

/// The answer to an assertion if it is the same whatever comes next.
fn answer_early(direction: Direction, look: Look, behind: Side) -> Option<bool> {
    let [first, rest @ ..] = SIDES.map(|ahead| holds(direction, look, behind, ahead));
    rest.iter().all(|&answer| answer == first).then_some(first)
}

/// Marks the unions that free moves lead to from some assertion.
fn unions_past_assertions(program: &Program) -> Vec<bool> {
    let mut seen = vec![false; program.len()];
    let mut stack: Vec<StateId> = Vec::new();
    for inst in program.insts() {
        if let Inst::Look { next, .. } = inst {
            stack.push(*next);
        }
        while let Some(id) = stack.pop() {
            if std::mem::replace(&mut seen[id as usize], true) {
                continue;
            }
            match program.inst(id) {
                Inst::Union { next } => stack.extend(next),
                Inst::Look { next, .. } | Inst::Save { next, .. } => stack.push(*next),
                Inst::Set { .. } | Inst::Any { .. } | Inst::Match => {}
            }
        }
    }
    for (seen, inst) in seen.iter_mut().zip(program.insts()) {
        *seen &= matches!(inst, Inst::Union { .. });
    }
    seen
}

/// A set of NFA states that empties in constant time.
#[derive(Debug)]
struct Seen {
    /// The round in which each state was last added.
    rounds: Vec<u32>,
    now: u32,
}

impl Seen {
    fn new(len: usize) -> Seen {
        Seen {
            rounds: vec![0; len],
            now: 1,
        }
    }

    fn clear(&mut self) {
        if self.now == u32::MAX {
            self.rounds.fill(0);
            self.now = 0;
        }
        self.now += 1;
    }

    /// Whether `id` is new.
    fn insert(&mut self, id: StateId) -> bool {
        std::mem::replace(&mut self.rounds[id as usize], self.now) != self.now
    }
}
