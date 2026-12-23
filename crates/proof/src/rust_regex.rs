//! The Rust `regex` crate, in the role of the engine that is right.

use std::cell::OnceCell;

use regex_lens::Flags;

use crate::engine::{Engine, Maker, Refusal, Search, Slots};

pub struct RustRegex;

impl Maker for RustRegex {
    fn name(&self) -> &str {
        "regex crate"
    }

    fn make(&self, pattern: &str, flags: Flags) -> Result<Box<dyn Engine>, Refusal> {
        let strict = regex::RegexBuilder::new(pattern)
            .case_insensitive(flags.ignore_case)
            .multi_line(flags.multi_line)
            .dot_matches_new_line(flags.dot_all)
            .swap_greed(flags.swap_greed)
            .build()
            .map_err(|e| match e {
                regex::Error::CompiledTooBig(_) => Refusal::TooBig,
                _ => Refusal::Syntax,
            })?;
        Ok(Box::new(Both {
            strict,
            bytes: OnceCell::new(),
            flags,
        }))
    }
}

/// The crate has one type for valid UTF-8 and one for any bytes. Only the first
/// promises never to split a character, so the second is kept for broken text.
struct Both {
    strict: regex::Regex,
    bytes: OnceCell<regex::bytes::Regex>,
    flags: Flags,
}

impl Both {
    fn bytes(&self) -> &regex::bytes::Regex {
        self.bytes.get_or_init(|| {
            regex::bytes::RegexBuilder::new(self.strict.as_str())
                .case_insensitive(self.flags.ignore_case)
                .multi_line(self.flags.multi_line)
                .dot_matches_new_line(self.flags.dot_all)
                .swap_greed(self.flags.swap_greed)
                .build()
                .expect("a pattern the stricter type took")
        })
    }
}

/// Flattens either kind of `Captures`.
macro_rules! slots {
    ($captures:expr) => {
        $captures
            .iter()
            .flat_map(|group| [group.map(|m| m.start()), group.map(|m| m.end())])
            .collect::<Slots>()
    };
}

impl Engine for Both {
    fn is_match(&self, text: &[u8]) -> bool {
        match std::str::from_utf8(text) {
            Ok(text) => self.strict.is_match(text),
            Err(_) => self.bytes().is_match(text),
        }
    }

    fn find_all(&self, text: &[u8]) -> Vec<(usize, usize)> {
        match std::str::from_utf8(text) {
            Ok(text) => self
                .strict
                .find_iter(text)
                .map(|m| (m.start(), m.end()))
                .collect(),
            Err(_) => self
                .bytes()
                .find_iter(text)
                .map(|m| (m.start(), m.end()))
                .collect(),
        }
    }

    fn captures_all(&self, text: &[u8]) -> Vec<Slots> {
        match std::str::from_utf8(text) {
            Ok(text) => self.strict.captures_iter(text).map(|c| slots!(c)).collect(),
            Err(_) => self
                .bytes()
                .captures_iter(text)
                .map(|c| slots!(c))
                .collect(),
        }
    }

    /// The crate can start a search part way in but not end one early.
    fn can_end_early(&self) -> bool {
        false
    }

    fn find_in(&self, text: &[u8], search: Search) -> Option<(usize, usize)> {
        assert_eq!(search.end, text.len());
        let found = match std::str::from_utf8(text) {
            Ok(text) => self
                .strict
                .find_at(text, search.start)
                .map(|m| (m.start(), m.end())),
            Err(_) => self
                .bytes()
                .find_at(text, search.start)
                .map(|m| (m.start(), m.end())),
        };
        // If any match begins at `start`, the leftmost one does.
        found.filter(|m| !search.anchored || m.0 == search.start)
    }

    fn captures_in(&self, text: &[u8], search: Search) -> Option<Slots> {
        assert_eq!(search.end, text.len());
        let slots = match std::str::from_utf8(text) {
            Ok(text) => self
                .strict
                .captures_at(text, search.start)
                .map(|c| slots!(c)),
            Err(_) => self
                .bytes()
                .captures_at(text, search.start)
                .map(|c| slots!(c)),
        };
        slots.filter(|s| !search.anchored || s[0] == Some(search.start))
    }
}
