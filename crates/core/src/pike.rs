//! Runs a [`Program`] by keeping every possibility alive at once.

use crate::input::Input;
use crate::program::{Program, Slots};
use crate::trace::PikeTrace;

/// Working memory, reusable between searches and between programs.
#[derive(Debug, Default)]
pub struct PikeCache {}

/// Finds the leftmost match and the captures of its most preferred way of
/// matching. `slots.len()` is `program.slots()`; it is filled only on a match.
pub fn search(
    _program: &Program,
    _cache: &mut PikeCache,
    _input: &Input,
    _slots: &mut [Option<usize>],
) -> bool {
    todo!()
}

/// The same search as [`search`], recorded. Stops after `max_steps` positions.
pub fn trace(_program: &Program, _input: &Input, _max_steps: usize) -> PikeTrace {
    let _: Option<Slots> = None;
    todo!()
}
