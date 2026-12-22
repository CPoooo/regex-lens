//! Runs a [`Program`] by keeping every possibility alive at once.
//!
//! A thread is one way of matching that hasn't failed yet: a state and the
//! captures collected on the way there. All threads move over the text
//! together, one symbol at a time, listed from most to least preferred. Two
//! threads in the same state have the same future, so only the more preferred
//! one is kept. That bounds the list by the size of the program, whatever the
//! text.

use crate::alphabet::Class;
use crate::input::{decode, Direction, Input};
use crate::look::Side;
use crate::program::{Inst, Program, Slots, StateId};
use crate::trace::{PikeStep, PikeTrace, Thread};

/// Working memory, reusable between searches and between programs.
#[derive(Debug, Default)]
pub struct PikeCache {
    walk: FreeWalk,
    /// The threads at the current position.
    alive: Threads,
    /// The threads at the next one, while it is being worked out.
    next: Threads,
    /// Captures of a thread that has only just begun.
    fresh: Slots,
    dead_ends: DeadEnds,
}

/// Finds the leftmost match and the captures of its most preferred way of
/// matching. `slots.len()` is `program.slots()`; it is filled only on a match.
///
/// # Panics
///
/// If `program` reads backwards or `slots` has the wrong length.
pub fn search(
    program: &Program,
    cache: &mut PikeCache,
    input: &Input,
    slots: &mut [Option<usize>],
) -> bool {
    run(program, cache, input, slots, &mut Silent)
}

/// The same search as [`search`], recorded. Stops after `max_steps` positions.
pub fn trace(program: &Program, input: &Input, max_steps: usize) -> PikeTrace {
    let mut tape = Tape {
        trace: PikeTrace::default(),
        max_steps,
    };
    let mut slots = vec![None; program.slots()];
    let found = run(
        program,
        &mut PikeCache::default(),
        input,
        &mut slots,
        &mut tape,
    );
    let mut trace = tape.trace;
    trace.result = (found && !trace.truncated).then_some(slots);
    trace
}

fn run<R: Recorder>(
    program: &Program,
    cache: &mut PikeCache,
    input: &Input,
    slots: &mut [Option<usize>],
    recorder: &mut R,
) -> bool {
    assert_eq!(program.direction(), Direction::Forward);
    assert_eq!(slots.len(), program.slots());
    cache.reset(program);
    let mut here = Position::new(program, input);
    let mut found = false;
    loop {
        let inherited = !cache.alive.is_empty();
        let may_begin = !input.anchored || here.at == input.start;
        // A match already in the list is preferred over anything that begins
        // later, so there is no point in beginning.
        if may_begin && !found && cache.alive.matched.is_none() {
            cache.begin(program, &here);
        }
        if !recorder.arrive(&here, &cache.walk.visited.members, &cache.alive) {
            return found;
        }
        if let Some(i) = cache.alive.matched {
            slots.copy_from_slice(cache.alive.captures(i));
            found = true;
        }
        if here.at >= input.end || (found && input.earliest) {
            return found;
        }
        let there = here.after(program, input.text);
        let moved = cache.advance(program, &here, &there, recorder);
        if cache.alive.is_empty() {
            if found || input.anchored {
                return found;
            }
            if !inherited && !moved {
                cache.dead_ends.learn(&here);
            }
        }
        here = there;
        if !R::EVERY_POSITION && cache.alive.is_empty() {
            // Threads may have come this far and failed an assertion. The
            // states they went through can still be of use further on.
            cache.walk.visited.clear();
            while here.at < input.end && cache.dead_ends.knows(&here) {
                here = here.after(program, input.text);
            }
        }
    }
}

impl PikeCache {
    fn reset(&mut self, program: &Program) {
        let width = program.slots();
        self.walk.reset(program.len());
        self.alive.reset(width);
        self.next.reset(width);
        self.fresh.clear();
        self.fresh.resize(width, None);
        self.dead_ends.reset(program.alphabet().len());
    }

    /// Adds a match that starts `here`, as the least preferred thread.
    fn begin(&mut self, program: &Program, here: &Position) {
        self.fresh[0] = Some(here.at);
        let start = program.start();
        self.walk
            .follow(program, here, start, &mut self.fresh, &mut self.alive);
    }

    /// Moves every thread that can consume the symbol `here` over to `there`,
    /// and drops the rest, along with those less preferred than a match.
    /// Returns whether any thread could.
    fn advance<R: Recorder>(
        &mut self,
        program: &Program,
        here: &Position,
        there: &Position,
        recorder: &mut R,
    ) -> bool {
        self.walk.visited.clear();
        self.next.clear();
        let kept = self.alive.matched.unwrap_or(self.alive.states.len());
        let mut moved = false;
        for i in 0..kept {
            let state = self.alive.states[i];
            if !program.accepts(state, here.class) {
                continue;
            }
            moved = true;
            recorder.advanced(i);
            let (Inst::Set { next, .. } | Inst::Any { next }) = program.inst(state) else {
                unreachable!("only these accept a symbol")
            };
            let captures = self.alive.captures_mut(i);
            self.walk
                .follow(program, there, *next, captures, &mut self.next);
        }
        std::mem::swap(&mut self.alive, &mut self.next);
        moved
    }
}

/// A place in the text and what is on either side of it.
struct Position {
    at: usize,
    /// Bytes of the symbol to the right.
    len: usize,
    /// Class of the symbol to the right.
    class: Class,
    before: Side,
    after: Side,
}

impl Position {
    fn new(program: &Program, input: &Input) -> Position {
        let (before, _) = input.sides(program.alphabet(), input.start);
        Position::read(program, input.text, input.start, before)
    }

    /// The position one symbol further on.
    #[inline]
    fn after(&self, program: &Program, text: &[u8]) -> Position {
        Position::read(program, text, self.at + self.len, self.after)
    }

    #[inline]
    fn read(program: &Program, text: &[u8], at: usize, before: Side) -> Position {
        let (symbol, len) = decode(text, at);
        let class = program.alphabet().class(symbol);
        Position {
            at,
            len,
            class,
            before,
            after: program.alphabet().side(class),
        }
    }
}

/// A list of threads, most preferred first.
#[derive(Debug, Default)]
struct Threads {
    states: Vec<StateId>,
    /// `width` slots for each entry of `states`.
    slots: Slots,
    width: usize,
    /// The first thread that is in a match state.
    matched: Option<usize>,
}

impl Threads {
    fn reset(&mut self, width: usize) {
        self.width = width;
        self.clear();
    }

    fn clear(&mut self) {
        self.states.clear();
        self.slots.clear();
        self.matched = None;
    }

    fn is_empty(&self) -> bool {
        self.states.is_empty()
    }

    fn captures(&self, i: usize) -> &[Option<usize>] {
        &self.slots[i * self.width..][..self.width]
    }

    fn captures_mut(&mut self, i: usize) -> &mut [Option<usize>] {
        &mut self.slots[i * self.width..][..self.width]
    }

    #[inline]
    fn push(&mut self, state: StateId, captures: &[Option<usize>]) {
        self.states.push(state);
        self.slots.extend_from_slice(captures);
    }

    fn push_match(&mut self, state: StateId, captures: &[Option<usize>], at: usize) {
        let i = self.states.len();
        self.push(state, captures);
        if self.matched.is_none() {
            self.matched = Some(i);
            self.captures_mut(i)[1] = Some(at);
        }
    }
}

/// Follows the moves that consume nothing.
#[derive(Debug, Default)]
struct FreeWalk {
    /// The states reached at the position being worked out.
    visited: StateSet,
    /// Empty between walks. A stack of our own because a chain of free moves
    /// can be as long as the program.
    stack: Vec<Todo>,
}

#[derive(Debug)]
enum Todo {
    Visit(StateId),
    /// Everything after a `Save` has been visited: put the slot back.
    Restore {
        slot: usize,
        old: Option<usize>,
    },
}

impl FreeWalk {
    fn reset(&mut self, states: usize) {
        self.visited.reset(states);
        self.stack.clear();
    }

    /// Adds a thread to `into` for every state reachable from `from` that
    /// waits for a symbol or matches, in order of preference. States already
    /// visited at this position are left out. `captures` ends as it began.
    fn follow(
        &mut self,
        program: &Program,
        here: &Position,
        from: StateId,
        captures: &mut [Option<usize>],
        into: &mut Threads,
    ) {
        let mut todo = Todo::Visit(from);
        loop {
            match todo {
                Todo::Visit(state) => self.descend(program, here, state, captures, into),
                Todo::Restore { slot, old } => captures[slot] = old,
            }
            match self.stack.pop() {
                Some(next) => todo = next,
                None => return,
            }
        }
    }

    /// Follows the most preferred branch to its end and leaves the others on
    /// the stack.
    fn descend(
        &mut self,
        program: &Program,
        here: &Position,
        mut state: StateId,
        captures: &mut [Option<usize>],
        into: &mut Threads,
    ) {
        while self.visited.insert(state) {
            state = match program.inst(state) {
                Inst::Set { .. } | Inst::Any { .. } => return into.push(state, captures),
                Inst::Match => return into.push_match(state, captures, here.at),
                Inst::Look { look, next } if look.holds(here.before, here.after) => *next,
                Inst::Look { .. } => return,
                Inst::Save { slot, next } => {
                    let slot = *slot as usize;
                    let old = captures[slot].replace(here.at);
                    self.stack.push(Todo::Restore { slot, old });
                    *next
                }
                Inst::Union { next } => {
                    let others = next[1..].iter().rev();
                    self.stack.extend(others.map(|&id| Todo::Visit(id)));
                    next[0]
                }
            };
        }
    }
}

/// A set of states that remembers the order they were added in and empties in
/// constant time.
#[derive(Debug, Default)]
struct StateSet {
    members: Vec<StateId>,
    /// Where in `members` a state would be. Entries of absent states are left
    /// over from earlier and mean nothing until checked against `members`.
    places: Vec<u32>,
}

impl StateSet {
    /// Empties the set and makes room for states below `states`.
    fn reset(&mut self, states: usize) {
        self.clear();
        if self.places.len() < states {
            self.places.resize(states, 0);
        }
    }

    fn clear(&mut self) {
        self.members.clear();
    }

    /// Returns false if `state` was there already.
    #[inline]
    fn insert(&mut self, state: StateId) -> bool {
        let place = &mut self.places[state as usize];
        if self.members.get(*place as usize) == Some(&state) {
            return false;
        }
        *place = self.members.len() as u32;
        self.members.push(state);
        true
    }
}

/// Surroundings in which a match can't begin.
///
/// Whether a fresh thread can match at once or consume its first symbol depends
/// only on what is before the position and the class of the symbol after it.
/// Once one has failed, the search passes over positions like that one without
/// trying again.
#[derive(Debug, Default)]
struct DeadEnds {
    known: Vec<bool>,
}

impl DeadEnds {
    const SIDES: usize = Side::Invalid as usize + 1;

    fn reset(&mut self, classes: usize) {
        self.known.clear();
        self.known.resize(classes * Self::SIDES, false);
    }

    #[inline]
    fn index(here: &Position) -> usize {
        here.class as usize * Self::SIDES + here.before as usize
    }

    fn learn(&mut self, here: &Position) {
        self.known[Self::index(here)] = true;
    }

    #[inline]
    fn knows(&self, here: &Position) -> bool {
        self.known[Self::index(here)]
    }
}

/// Watches a search. [`Silent`] compiles to nothing.
trait Recorder {
    /// Whether positions where nothing can begin must be shown as well.
    const EVERY_POSITION: bool;

    /// The threads at a position are known and none has moved yet. Returning
    /// false ends the search.
    fn arrive(&mut self, here: &Position, visited: &[StateId], threads: &Threads) -> bool;

    /// The thread at this index consumed the symbol ahead.
    fn advanced(&mut self, thread: usize);
}

struct Silent;

impl Recorder for Silent {
    const EVERY_POSITION: bool = false;

    #[inline(always)]
    fn arrive(&mut self, _: &Position, _: &[StateId], _: &Threads) -> bool {
        true
    }

    #[inline(always)]
    fn advanced(&mut self, _: usize) {}
}

struct Tape {
    trace: PikeTrace,
    max_steps: usize,
}

impl Recorder for Tape {
    const EVERY_POSITION: bool = true;

    fn arrive(&mut self, here: &Position, visited: &[StateId], threads: &Threads) -> bool {
        if self.trace.steps.len() == self.max_steps {
            self.trace.truncated = true;
            return false;
        }
        let thread = |(i, &state)| Thread {
            state,
            slots: threads.captures(i).to_vec(),
        };
        self.trace.steps.push(PikeStep {
            at: here.at,
            len: here.len,
            class: here.class,
            visited: visited.to_vec(),
            threads: threads.states.iter().enumerate().map(thread).collect(),
            advanced: Vec::new(),
            matched: threads.matched,
        });
        true
    }

    fn advanced(&mut self, thread: usize) {
        let step = self.trace.steps.last_mut();
        step.expect("a step was recorded on arrival")
            .advanced
            .push(thread);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::{random_program, random_text, Rng};

    fn capacities(cache: &PikeCache) -> [usize; 7] {
        [
            cache.walk.visited.members.capacity(),
            cache.walk.visited.places.capacity(),
            cache.walk.stack.capacity(),
            cache.alive.states.capacity() + cache.next.states.capacity(),
            cache.alive.slots.capacity() + cache.next.slots.capacity(),
            cache.fresh.capacity(),
            cache.dead_ends.known.capacity(),
        ]
    }

    #[test]
    fn a_warm_cache_stops_growing() {
        let mut rng = Rng::new(51);
        let searches: Vec<_> = (0..200)
            .map(|_| {
                let program = random_program(&mut rng, Direction::Forward);
                (program, random_text(&mut rng, 40, true))
            })
            .collect();
        let mut cache = PikeCache::default();
        let mut pass = || {
            for (program, text) in &searches {
                let mut slots = vec![None; program.slots()];
                search(program, &mut cache, &Input::new(text), &mut slots);
            }
            capacities(&cache)
        };
        // The two thread lists trade places, so it can take a few passes for
        // both to have held the longest list.
        let warm = (0..4).map(|_| pass()).last();
        assert_eq!(warm, Some(pass()));
    }
}
