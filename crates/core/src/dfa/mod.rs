//! Turns a [`Program`] into a DFA while searching, building only the states the
//! text leads to.
//!
//! The simulation in [`pike`](crate::pike) keeps a list of NFA states and works
//! through all of it for every character. Here each different list gets a row
//! in a table that says which list comes next, so that work is done once per
//! list and class and a character then costs one lookup.

mod subset;
mod table;

use std::collections::HashMap;

use crate::alphabet::{Alphabet, Class};
use crate::input::{Direction, Input};
use crate::look::Side;
use crate::program::{Inst, Program};
use crate::trace::{DfaState, DfaStep, DfaTrace};
use subset::Subset;
use table::{Move, Table};

/// Default for [`DfaCache::new`].
pub const DEFAULT_CACHE_BYTES: usize = 2 << 20;

/// How often a table may be emptied before it has to prove its worth.
const FREE_CLEARS: usize = 4;

/// After that it is emptied only if it was used to read this many bytes for
/// each state in it. Below that, building states costs more than they save.
const BYTES_PER_STATE: usize = 10;

/// `SIDES[side as usize]` is `side`.
const SIDES: [Side; 5] = [
    Side::Edge,
    Side::Newline,
    Side::Word,
    Side::Other,
    Side::Invalid,
];

/// The part of the DFA built so far. Belongs to one program.
#[derive(Debug)]
pub struct DfaCache {
    table: Table,
    subset: Subset,
    /// Where searches begin: by whether they are anchored, then by what is
    /// behind the origin.
    starts: [[Move; SIDES.len()]; 2],
    clears: usize,
    /// Bytes read since the table was last emptied.
    read: usize,
}

impl DfaCache {
    /// `max_bytes` bounds the memory the table may take. When it is full the
    /// table is emptied and building starts over.
    ///
    /// Four states are always allowed, whatever they take. Working memory, a
    /// few bytes per state of the program, is not counted.
    pub fn new(program: &Program, max_bytes: usize) -> DfaCache {
        DfaCache {
            table: Table::new(program.alphabet().len(), max_bytes),
            subset: Subset::new(program),
            starts: [[Move::UNKNOWN; SIDES.len()]; 2],
            clears: 0,
            read: 0,
        }
    }

    /// States in the table now.
    pub fn states(&self) -> usize {
        self.table.states()
    }

    /// Bytes the table takes now, as counted against the limit.
    pub fn bytes(&self) -> usize {
        self.table.bytes()
    }

    /// How many times the table has been emptied.
    pub fn clears(&self) -> usize {
        self.clears
    }

    fn start(&mut self, program: &Program, input: &Input) -> Result<Move, GaveUp> {
        let anchored = input.anchored || program.direction() == Direction::Reverse;
        let behind = match program.has_look() {
            true => side_behind(program, input),
            false => Side::Other,
        };
        let known = self.starts[anchored as usize][behind as usize];
        if known != Move::UNKNOWN {
            return Ok(known);
        }
        let from = match anchored {
            true => program.start(),
            false => program.search_start(),
        };
        self.subset.start(program, from, behind);
        let start = self.add_state()?;
        self.starts[anchored as usize][behind as usize] = start;
        Ok(start)
    }

    /// The move out of `from` on `class`, worked out if it isn't known.
    ///
    /// This may empty the table. After that only the state it returns exists.
    fn next(&mut self, program: &Program, from: Move, class: Class) -> Result<Move, GaveUp> {
        let known = self.table.get(from, class);
        if known != Move::UNKNOWN {
            return Ok(known);
        }
        let (behind, members) = self.table.contents(from);
        let matched = self.subset.step(program, members, behind, class);
        let clears = self.clears;
        let next = self.add_state()?.with_match(matched);
        if self.clears == clears {
            self.table.set(from, class, next);
        }
        Ok(next)
    }

    /// Finds or adds the state `subset` has just built.
    fn add_state(&mut self) -> Result<Move, GaveUp> {
        let Subset {
            members, behind, ..
        } = &self.subset;
        if members.is_empty() {
            return Ok(Move::DEAD);
        }
        if let Some(state) = self.table.find_or_add(*behind, members) {
            return Ok(state);
        }
        let paid_off = self.read >= BYTES_PER_STATE * self.table.states();
        if self.clears >= FREE_CLEARS && !paid_off {
            return Err(GaveUp);
        }
        self.table.clear();
        self.starts = [[Move::UNKNOWN; SIDES.len()]; 2];
        self.clears += 1;
        self.read = 0;
        let state = self.table.find_or_add(*behind, members);
        Ok(state.expect("an empty table takes a state of any size"))
    }
}

/// What a search has behind it when it begins.
fn side_behind(program: &Program, input: &Input) -> Side {
    let (left, right) = input.sides(program.alphabet(), input.origin(program.direction()));
    match program.direction() {
        Direction::Forward => left,
        Direction::Reverse => right,
    }
}

/// The search was abandoned because the table kept filling up. The caller
/// should use the NFA instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GaveUp;

/// Finds how far the match reaches.
///
/// For a forward program: where the leftmost, most preferred match ends.
/// For a reverse program: the smallest offset at which a match that ends
/// exactly at `input.end` can begin; preference plays no part, and
/// `input.anchored` is taken as true.
pub fn search(
    program: &Program,
    cache: &mut DfaCache,
    input: &Input,
) -> Result<Option<usize>, GaveUp> {
    match program.direction() {
        Direction::Forward => run::<true>(program, cache, input),
        Direction::Reverse => run::<false>(program, cache, input),
    }
}

/// Where a search is.
struct Cursor {
    at: usize,
    state: Move,
    /// The last position at which a match was seen to end.
    found: Option<usize>,
}

fn run<const FORWARD: bool>(
    program: &Program,
    cache: &mut DfaCache,
    input: &Input,
) -> Result<Option<usize>, GaveUp> {
    let dir = program.direction();
    let alphabet = program.alphabet();
    let state = cache.start(program, input)?;
    if state.is_dead() {
        return Ok(None);
    }
    let mut cursor = Cursor {
        at: input.origin(dir),
        state,
        found: None,
    };
    let mut counted = cursor.at;
    loop {
        glide::<FORWARD>(&cache.table, alphabet, input, &mut cursor);
        cache.read += cursor.at.abs_diff(counted);
        counted = cursor.at;

        let (class, after) = read(alphabet, input, dir, cursor.at);
        let next = cache.next(program, cursor.state, class)?;
        if next.matched() {
            cursor.found = Some(cursor.at);
        }
        match after {
            Some(after) if !next.is_dead() && !(input.earliest && next.matched()) => {
                cursor.at = after;
                cursor.state = next;
            }
            _ => return Ok(cursor.found),
        }
    }
}

/// The class of the next symbol and the position after it. At the end of the
/// span there is no position after, but what lies beyond can still decide an
/// assertion.
fn read(alphabet: &Alphabet, input: &Input, dir: Direction, at: usize) -> (Class, Option<usize>) {
    match input.step(dir, at) {
        Some((symbol, after)) => (alphabet.class(symbol), Some(after)),
        None => (input.class_ahead(alphabet, dir, at), None),
    }
}

/// Bytes [`glide`] takes at a time.
const CHUNK: usize = 16;

/// Follows known moves over ASCII text for as long as nothing else comes up:
/// another kind of byte, a move that is dead or unknown, the end of the span,
/// or a match if any match will do.
fn glide<const FORWARD: bool>(
    table: &Table,
    alphabet: &Alphabet,
    input: &Input,
    cursor: &mut Cursor,
) {
    let Cursor {
        mut at,
        mut state,
        mut found,
    } = *cursor;
    let mut looping = false;
    'text: loop {
        let chunk = match FORWARD {
            true => &input.text[at..input.end.min(at + CHUNK)],
            false => &input.text[input.start.max(at.saturating_sub(CHUNK))..at],
        };
        if chunk.is_empty() {
            break;
        }
        if looping && stays(table, alphabet, state, chunk) {
            at = if FORWARD {
                at + chunk.len()
            } else {
                at - chunk.len()
            };
            if state.matched() {
                found = Some(if FORWARD { at - 1 } else { at + 1 });
            }
            continue;
        }
        let entered = state;
        for i in 0..chunk.len() {
            let byte = chunk[if FORWARD { i } else { chunk.len() - 1 - i }];
            if !byte.is_ascii() {
                break 'text;
            }
            let next = table.get(state, alphabet.ascii(byte));
            if next.is_stop() || (next.matched() && input.earliest) {
                break 'text;
            }
            if next.matched() {
                found = Some(at);
            }
            state = next;
            at = if FORWARD { at + 1 } else { at - 1 };
        }
        looping = state == entered;
    }
    *cursor = Cursor { at, state, found };
}

/// Whether `chunk` is a full one, all of it ASCII on which `state` makes the
/// same move again.
///
/// Searches spend most of their time going round like this. Following moves
/// one by one, each lookup has to wait for the one before. Here none does.
#[inline(always)]
fn stays(table: &Table, alphabet: &Alphabet, state: Move, chunk: &[u8]) -> bool {
    let Ok(chunk) = <&[u8; CHUNK]>::try_from(chunk) else {
        return false;
    };
    let row = table.row(state);
    let same = |byte: &u8| byte.is_ascii() && row.get(alphabet.ascii(*byte)) == state;
    chunk.iter().all(same)
}

/// The same search as [`search`], recorded, starting from an empty table that
/// is never emptied. Stops after `max_steps` moves, and then has no result.
pub fn trace(program: &Program, input: &Input, max_steps: usize) -> DfaTrace {
    let dir = program.direction();
    let mut cache = DfaCache::new(program, usize::MAX);
    let mut recorder = Recorder {
        program,
        trace: DfaTrace::default(),
        ids: HashMap::new(),
    };
    let mut at = input.origin(dir);
    let mut state = cache.start(program, input).expect(NEVER_FULL);
    let mut from = recorder.number(&cache.table, state);
    let mut found = None;
    let mut open = !state.is_dead();
    while open {
        if recorder.trace.steps.len() == max_steps {
            recorder.trace.truncated = true;
            return recorder.trace;
        }
        let (class, after) = read(program.alphabet(), input, dir, at);
        let built = cache.table.get(state, class) == Move::UNKNOWN;
        let next = cache.next(program, state, class).expect(NEVER_FULL);
        let to = recorder.number(&cache.table, next);
        recorder.trace.steps.push(DfaStep {
            at,
            class,
            from,
            to,
            built,
            matched: next.matched(),
        });
        if next.matched() {
            found = Some(at);
        }
        open = after.is_some() && !next.is_dead() && !(input.earliest && next.matched());
        at = after.unwrap_or(at);
        (state, from) = (next, to);
    }
    recorder.trace.result = found;
    recorder.trace
}

const NEVER_FULL: &str = "a table without a budget doesn't fill up";

/// Numbers states in the order a trace meets them, which is the order they are
/// built in.
struct Recorder<'p> {
    program: &'p Program,
    trace: DfaTrace,
    ids: HashMap<Move, u32>,
}

impl Recorder<'_> {
    fn number(&mut self, table: &Table, state: Move) -> u32 {
        let state = state.target();
        // Unions are only there to keep the order right. See `Walk::revisited`.
        let shown = |&id: &u32| !matches!(self.program.inst(id), Inst::Union { .. });
        let states = &mut self.trace.states;
        *self.ids.entry(state).or_insert_with(|| {
            let id = states.len() as u32;
            let (before, members) = match state.is_dead() {
                true => (Side::Other, &[][..]),
                false => table.contents(state),
            };
            states.push(DfaState {
                id,
                nfa: members.iter().copied().filter(shown).collect(),
                before,
                dead: state.is_dead(),
            });
            id
        })
    }
}
