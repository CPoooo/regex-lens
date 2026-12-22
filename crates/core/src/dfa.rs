//! Turns a [`Program`] into a DFA while searching, building only the states the
//! text leads to.

use crate::input::Input;
use crate::program::Program;
use crate::trace::DfaTrace;

/// Default for [`DfaCache::new`].
pub const DEFAULT_CACHE_BYTES: usize = 2 << 20;

/// The part of the DFA built so far. Belongs to one program.
#[derive(Debug)]
pub struct DfaCache {}

impl DfaCache {
    /// `max_bytes` bounds the memory the table may take. When it is full the
    /// table is emptied and building starts over.
    pub fn new(_program: &Program, _max_bytes: usize) -> DfaCache {
        todo!()
    }

    /// States in the table now.
    pub fn states(&self) -> usize {
        todo!()
    }

    /// Bytes the table takes now, as counted against the limit.
    pub fn bytes(&self) -> usize {
        todo!()
    }

    /// How many times the table has been emptied.
    pub fn clears(&self) -> usize {
        todo!()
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
    _program: &Program,
    _cache: &mut DfaCache,
    _input: &Input,
) -> Result<Option<usize>, GaveUp> {
    todo!()
}

/// The same search as [`search`], recorded, starting from an empty table that
/// is never emptied. Stops after `max_steps` moves.
pub fn trace(_program: &Program, _input: &Input, _max_steps: usize) -> DfaTrace {
    todo!()
}
