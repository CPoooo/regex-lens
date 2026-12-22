//! One face for every engine under test, so that the comparison code can't
//! favour one of them.

use regex_lens::{ErrorKind, Flags};

/// Byte offsets of each group: `[start0, end0, start1, end1, ...]`.
pub type Slots = Vec<Option<usize>>;

pub trait Engine {
    fn is_match(&self, text: &[u8]) -> bool;
    /// Every match, left to right.
    fn find_all(&self, text: &[u8]) -> Vec<(usize, usize)>;
    /// The groups of every match.
    fn captures_all(&self, text: &[u8]) -> Vec<Slots>;
}

/// Why an engine won't take a pattern.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    Syntax,
    /// The engine says it doesn't do this. Never counted as a difference, but
    /// always counted and reported.
    Unsupported,
    TooBig,
}

pub trait Maker {
    fn name(&self) -> &str;
    fn make(&self, pattern: &str, flags: Flags) -> Result<Box<dyn Engine>, Refusal>;
}

/// This repository's engine.
pub struct Lens;

impl Maker for Lens {
    fn name(&self) -> &str {
        "regex-lens"
    }

    fn make(&self, pattern: &str, flags: Flags) -> Result<Box<dyn Engine>, Refusal> {
        let options = regex_lens::Options {
            flags,
            ..Default::default()
        };
        match regex_lens::Regex::with_options(pattern, options) {
            Ok(re) => Ok(Box::new(re)),
            Err(e) => Err(match e.kind {
                ErrorKind::Syntax => Refusal::Syntax,
                ErrorKind::Unsupported => Refusal::Unsupported,
                ErrorKind::TooBig => Refusal::TooBig,
            }),
        }
    }
}

impl Engine for regex_lens::Regex {
    fn is_match(&self, text: &[u8]) -> bool {
        regex_lens::Regex::is_match(self, text)
    }

    fn find_all(&self, text: &[u8]) -> Vec<(usize, usize)> {
        self.find_iter(text).map(|m| (m.start, m.end)).collect()
    }

    fn captures_all(&self, text: &[u8]) -> Vec<Slots> {
        self.captures_iter(text).collect()
    }
}
