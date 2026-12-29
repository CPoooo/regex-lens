//! A regular expression engine that shows its work.
//!
//! Text goes through four stages, each its own module:
//!
//! 1. [`parser`] reads a pattern into an [`ast::Ast`].
//! 2. [`compile`](mod@compile) turns that into a [`program::Program`], a small NFA.
//! 3. [`dfa`] runs it fast, to find where a match starts and ends.
//! 4. [`pike`] runs it with bookkeeping, to find what each group matched.
//!
//! [`Regex`] ties them together. Finding a match takes time in proportion to the
//! length of the text times the size of the pattern, and finding what the groups
//! matched takes up to that times the number of groups.
//!
//! ```
//! use regex_lens::Regex;
//!
//! let date = Regex::new(r"(?<year>\d{4})-(\d\d)").unwrap();
//! let slots = date.captures(b"due 2026-12").unwrap();
//! assert_eq!(&slots[..4], &[Some(4), Some(11), Some(4), Some(8)]);
//! ```

#![forbid(unsafe_code)]

pub mod alphabet;
pub mod ast;
pub mod charset;
pub mod compile;
pub mod dfa;
pub mod error;
pub mod input;
pub mod look;
pub mod parser;
pub mod pike;
pub mod program;
mod regex;
#[cfg(any(test, feature = "testkit"))]
pub mod testkit;
pub mod trace;
pub mod unicode;

pub use crate::error::{Error, ErrorKind};
pub use crate::parser::Flags;
pub use crate::regex::{CapturesIter, FindIter, Match, Options, Regex};
