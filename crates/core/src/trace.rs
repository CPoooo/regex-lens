//! A record of a search, step by step. The page draws these.

use crate::alphabet::Class;
use crate::look::Side;
use crate::program::{Slots, StateId};

/// One way of matching that is still possible.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Thread {
    /// The state it waits in: always one where `Inst::is_stop` is true.
    pub state: StateId,
    /// Its captures so far. Slot 0 is where it began; slot 1 is set only on a
    /// match.
    pub slots: Slots,
}

/// What the NFA simulation did at one position.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PikeStep {
    /// Byte offset of the position.
    pub at: usize,
    /// Bytes of the symbol to the right of `at`; 0 at the end of the text.
    pub len: usize,
    /// The class of that symbol, looking past the end of the span.
    pub class: Class,
    /// Every state reached at this position, in the order it was reached. That
    /// includes the free ones passed through on the way.
    pub visited: Vec<StateId>,
    /// The threads alive at this position, most preferred first.
    pub threads: Vec<Thread>,
    /// Indexes into `threads` of those that consumed the symbol and live on.
    pub advanced: Vec<usize>,
    /// Index into `threads` of the one that matched. Those after it are
    /// dropped, because a more preferred way has succeeded.
    pub matched: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct PikeTrace {
    pub steps: Vec<PikeStep>,
    /// The captures of the match, if any. `None` too when `truncated`.
    pub result: Option<Slots>,
    /// The step limit was reached before the search was over.
    pub truncated: bool,
}

/// One state of the DFA: a set of NFA states, boxed up and given a number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DfaState {
    /// Its place in [`DfaTrace::states`].
    pub id: u32,
    /// The NFA states inside, most preferred first, following every free move
    /// that doesn't depend on the next character. An assertion that has to
    /// wait for the next character is listed itself.
    pub nfa: Vec<StateId>,
    /// What was to the left when it was entered, if the program can tell.
    /// `Other` when it has no assertions.
    pub before: Side,
    /// No match can come from here.
    pub dead: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DfaStep {
    pub at: usize,
    pub class: Class,
    pub from: u32,
    pub to: u32,
    /// This move was worked out just now. Otherwise the table already had it.
    pub built: bool,
    /// Taking this move showed that a match ends at `at`.
    pub matched: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct DfaTrace {
    /// In the order they were built. The first is the start.
    pub states: Vec<DfaState>,
    /// The last step of a search that reached the end of its span has the
    /// class just past it, and consumes nothing.
    pub steps: Vec<DfaStep>,
    /// The far end of the match: its end going forward, its start in reverse.
    pub result: Option<usize>,
    pub truncated: bool,
}
