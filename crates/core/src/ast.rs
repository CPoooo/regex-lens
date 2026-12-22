//! The pattern as a tree. The parser makes it, the compiler reads it.
//!
//! Flags such as `(?i)` are already applied: a case-insensitive `k` arrives as
//! the set of characters it can match, and `^` arrives as the exact assertion
//! it stands for.

use std::fmt;

use crate::charset::CharSet;
use crate::look::Look;

/// A byte range of the pattern text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    pub fn new(start: usize, end: usize) -> Span {
        Span { start, end }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ast {
    pub kind: AstKind,
    /// The piece of pattern this came from.
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AstKind {
    /// Matches the empty string.
    Empty,
    /// Consumes one character from the set. A literal is a set of one. An
    /// empty set never matches.
    Set(CharSet),
    /// Consumes nothing; holds or doesn't at a position.
    Look(Look),
    Repeat {
        node: Box<Ast>,
        min: u32,
        /// `None` is unbounded.
        max: Option<u32>,
        greedy: bool,
    },
    /// A capture group. `index` counts from 1 in order of opening paren.
    /// Non-capturing groups leave no node behind.
    Group { node: Box<Ast>, index: u32 },
    /// Two or more pieces in a row.
    Concat(Vec<Ast>),
    /// Two or more choices, most preferred first.
    Alternate(Vec<Ast>),
}

impl Ast {
    pub fn new(kind: AstKind, span: Span) -> Ast {
        Ast { kind, span }
    }
}

/// Prints the shape without spans, for tests and `lens explain`:
/// `(cat a (star [b-c]) (group 1 (alt x empty)))`.
impl fmt::Display for Ast {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let list = |f: &mut fmt::Formatter<'_>, name: &str, items: &[Ast]| {
            write!(f, "({name}")?;
            for item in items {
                write!(f, " {item}")?;
            }
            f.write_str(")")
        };
        match &self.kind {
            AstKind::Empty => f.write_str("empty"),
            AstKind::Set(set) => write!(f, "{set}"),
            AstKind::Look(look) => write!(f, "{look}"),
            AstKind::Repeat {
                node,
                min,
                max,
                greedy,
            } => {
                let lazy = if *greedy { "" } else { "?" };
                match (min, max) {
                    (0, None) => write!(f, "(star{lazy} {node})"),
                    (1, None) => write!(f, "(plus{lazy} {node})"),
                    (0, Some(1)) => write!(f, "(opt{lazy} {node})"),
                    (_, None) => write!(f, "(repeat{lazy} {min}.. {node})"),
                    (_, Some(max)) => write!(f, "(repeat{lazy} {min}..{max} {node})"),
                }
            }
            AstKind::Group { node, index } => write!(f, "(group {index} {node})"),
            AstKind::Concat(items) => list(f, "cat", items),
            AstKind::Alternate(items) => list(f, "alt", items),
        }
    }
}
