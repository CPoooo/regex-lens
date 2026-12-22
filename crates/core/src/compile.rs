//! [`Ast`] to [`Program`].

use crate::ast::Ast;
use crate::error::Error;
use crate::input::Direction;
use crate::program::Program;

/// The most states a program may have unless the caller says otherwise.
pub const DEFAULT_STATE_LIMIT: usize = 50_000;

/// Builds the machine for `ast`.
///
/// `groups` counts capture groups including group 0. A reverse program matches
/// the same text read right to left, and has no `Save` states.
pub fn compile(
    _ast: &Ast,
    _groups: usize,
    _direction: Direction,
    _state_limit: usize,
) -> Result<Program, Error> {
    todo!()
}
