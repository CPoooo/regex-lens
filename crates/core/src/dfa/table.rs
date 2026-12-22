//! The DFA's states and the moves between them, packed into two vectors.

use std::hash::{DefaultHasher, Hash, Hasher};

use super::SIDES;
use crate::alphabet::Class;
use crate::look::Side;
use crate::program::StateId;

/// Where one state goes on one class.
///
/// The low bits say where the state's row begins in the table. The top bits
/// tell the search what it must react to, without another trip to memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Move(u32);

impl Move {
    /// Not worked out yet.
    pub const UNKNOWN: Move = Move(u32::MAX);
    /// Leads to the state with nothing in it, which has no row.
    pub const DEAD: Move = Move(Move::STOP);

    /// The search can't simply follow this move: it is dead or unknown.
    const STOP: u32 = 1 << 31;
    const MATCHED: u32 = 1 << 30;
    const ROW: u32 = Move::MATCHED - 1;

    pub fn with_match(self, matched: bool) -> Move {
        Move(self.0 | if matched { Move::MATCHED } else { 0 })
    }

    /// The same move with nothing said about a match: a name for the state.
    pub fn target(self) -> Move {
        Move(self.0 & !Move::MATCHED)
    }

    /// Whether a match ends at the position this move leaves.
    #[inline(always)]
    pub fn matched(self) -> bool {
        self.0 & Move::MATCHED != 0
    }

    #[inline(always)]
    pub fn is_stop(self) -> bool {
        self.0 & Move::STOP != 0
    }

    pub fn is_dead(self) -> bool {
        self.target() == Move::DEAD
    }

    #[inline(always)]
    fn row(self) -> usize {
        (self.0 & Move::ROW) as usize
    }
}

/// Marks a free place in `Table::index`.
const FREE: u32 = u32::MAX;

/// However small the budget, this many states fit.
pub const MIN_STATES: usize = 4;

/// In `cells`, a state is one run of numbers: a move for each class, then its
/// `behind` side, then how many members it has, then the members.
#[derive(Debug)]
pub struct Table {
    cells: Vec<u32>,
    /// A hash table of where each state begins, to find one by its members.
    /// Its length is a power of two and at most half of it is used.
    index: Vec<u32>,
    states: usize,
    classes: usize,
    /// The budget for `cells` and `index` together, in cells.
    max_cells: usize,
}

impl Table {
    pub fn new(classes: usize, max_bytes: usize) -> Table {
        Table {
            cells: Vec::new(),
            index: Vec::new(),
            states: 0,
            classes,
            max_cells: (max_bytes / size_of::<u32>()).min(Move::ROW as usize),
        }
    }

    pub fn states(&self) -> usize {
        self.states
    }

    /// Memory held, spare room included.
    pub fn bytes(&self) -> usize {
        (self.cells.capacity() + self.index.capacity()) * size_of::<u32>()
    }

    pub fn clear(&mut self) {
        self.cells = Vec::new();
        self.index = Vec::new();
        self.states = 0;
    }

    #[inline(always)]
    pub fn get(&self, from: Move, class: Class) -> Move {
        Move(self.cells[from.row() + class as usize])
    }

    pub fn set(&mut self, from: Move, class: Class, to: Move) {
        self.cells[from.row() + class as usize] = to.0;
    }

    /// The moves of one state, by class.
    #[inline(always)]
    pub fn row(&self, state: Move) -> Row<'_> {
        Row(&self.cells[state.row()..][..self.classes])
    }

    /// What was behind the position when `state` was entered, and its members.
    pub fn contents(&self, state: Move) -> (Side, &[StateId]) {
        let at = state.row() + self.classes;
        let (side, len) = (self.cells[at], self.cells[at + 1] as usize);
        (SIDES[side as usize], &self.cells[at + 2..][..len])
    }

    /// The state with these contents, added if it isn't here yet. `None` if it
    /// would not fit in the budget.
    pub fn find_or_add(&mut self, side: Side, members: &[StateId]) -> Option<Move> {
        if let Some(state) = self.find(side, members) {
            return Some(state);
        }
        if !self.make_room(self.classes + 2 + members.len()) {
            return None;
        }
        let state = Move(self.cells.len() as u32);
        let blank = self.cells.len() + self.classes;
        self.cells.resize(blank, Move::UNKNOWN.0);
        self.cells.extend([side as u32, members.len() as u32]);
        self.cells.extend_from_slice(members);
        self.states += 1;
        self.add_to_index(state);
        Some(state)
    }

    fn find(&self, side: Side, members: &[StateId]) -> Option<Move> {
        if self.index.is_empty() {
            return None;
        }
        let mut at = self.place(side, members);
        while self.index[at] != FREE {
            let state = Move(self.index[at]);
            if self.contents(state) == (side, members) {
                return Some(state);
            }
            at = (at + 1) % self.index.len();
        }
        None
    }

    fn add_to_index(&mut self, state: Move) {
        let (side, members) = self.contents(state);
        let mut at = self.place(side, members);
        while self.index[at] != FREE {
            at = (at + 1) % self.index.len();
        }
        self.index[at] = state.0;
    }

    /// Where in the index to start looking for a state.
    fn place(&self, side: Side, members: &[StateId]) -> usize {
        let mut hasher = DefaultHasher::new();
        (side, members).hash(&mut hasher);
        hasher.finish() as usize & (self.index.len() - 1)
    }

    /// Makes both vectors big enough for a state of `extra` cells. False if
    /// that would break the budget.
    fn make_room(&mut self, extra: usize) -> bool {
        let need = self.cells.len() + extra;
        let index = match self.index.len() {
            len if (self.states + 1) * 2 > len => (len * 2).max(8),
            len => len,
        };
        if need + index > self.max_cells && self.states >= MIN_STATES {
            return false;
        }
        // Doubling keeps growth cheap, but the spare room counts as well.
        let most = self.max_cells.saturating_sub(index).max(need);
        self.cells.shrink_to(most);
        if need > self.cells.capacity() {
            let capacity = (self.cells.capacity() * 2).clamp(need, most);
            self.cells.reserve_exact(capacity - self.cells.len());
        }
        if index > self.index.len() {
            self.rebuild_index(index);
        }
        true
    }

    fn rebuild_index(&mut self, len: usize) {
        let old = std::mem::replace(&mut self.index, vec![FREE; len]);
        for state in old.into_iter().filter(|&state| state != FREE) {
            self.add_to_index(Move(state));
        }
    }
}

/// The moves of one state.
#[derive(Clone, Copy)]
pub struct Row<'a>(&'a [u32]);

impl Row<'_> {
    #[inline(always)]
    pub fn get(self, class: Class) -> Move {
        Move(self.0[class as usize])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn states_are_found_again_by_their_contents() {
        for (i, side) in SIDES.into_iter().enumerate() {
            assert_eq!(side as usize, i);
        }
        let mut table = Table::new(3, usize::MAX);
        let lists: Vec<Vec<StateId>> = (0..500).map(|n| (n..n + n % 7).collect()).collect();
        let mut add = |n: usize| table.find_or_add(SIDES[n % 5], &lists[n]).unwrap();
        let first: Vec<Move> = (0..500).map(&mut add).collect();
        let second: Vec<Move> = (0..500).map(&mut add).collect();
        assert_eq!(first, second);
        for (n, &state) in first.iter().enumerate() {
            assert_eq!(table.contents(state), (SIDES[n % 5], &lists[n][..]));
            assert_eq!(table.get(state, 2), Move::UNKNOWN);
        }
    }

    #[test]
    fn a_full_table_refuses_and_stays_within_its_budget() {
        for max_bytes in (0..6000).step_by(37) {
            let mut table = Table::new(5, max_bytes);
            let full = (0..).find(|&n| table.find_or_add(Side::Other, &[n, 1, 2]).is_none());
            let states = table.states();
            assert_eq!(full, Some(states as StateId));
            assert!(states >= MIN_STATES);
            assert!(states == MIN_STATES || table.bytes() <= max_bytes);
        }
    }
}
