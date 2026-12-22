//! Pattern text to [`Ast`].

use crate::ast::Ast;
use crate::error::Error;

/// Flags in force when parsing starts, as if the pattern began with `(?ims)`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flags {
    /// `i`: ignore case, by Unicode simple case folding.
    pub ignore_case: bool,
    /// `m`: `^` and `$` also hold at `\n`.
    pub multi_line: bool,
    /// `s`: `.` also matches `\n`.
    pub dot_all: bool,
    /// `U`: repetitions are lazy, and `?` makes them greedy.
    pub swap_greed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parsed {
    pub ast: Ast,
    /// The name of each group. Index 0 is the whole match and never has one.
    pub names: Vec<Option<String>>,
}

pub fn parse(_pattern: &str, _flags: Flags) -> Result<Parsed, Error> {
    todo!()
}
