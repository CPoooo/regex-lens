use std::fmt;

use crate::ast::Span;

/// Why a pattern was turned down.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub kind: ErrorKind,
    /// One plain sentence, lower case, no full stop: `missing closing )`.
    pub message: String,
    /// The part of the pattern at fault.
    pub span: Span,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    /// Not a valid pattern.
    Syntax,
    /// Valid elsewhere, but not something this engine does.
    Unsupported,
    /// Nested too deep, or too many states once compiled.
    TooBig,
}

impl Error {
    pub fn new(kind: ErrorKind, message: impl Into<String>, span: Span) -> Error {
        Error {
            kind,
            message: message.into(),
            span,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} at {}..{}",
            self.message, self.span.start, self.span.end
        )
    }
}

impl std::error::Error for Error {}
