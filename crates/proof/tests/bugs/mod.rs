//! The regex crate with something wrong with it.

use proof::engine::{walk, Engine, Maker, Refusal, Search, Slots};
use proof::rust_regex::RustRegex;
use regex_lens::Flags;

/// Mistakes that are easy to make in a regex engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bug {
    /// `*` is lazy and `*?` is greedy.
    SwappedGreed,
    /// The last of several matches goes missing.
    LastMatchLost,
    /// Group 1 ends a byte early.
    GroupEndsEarly,
    /// `a|ab` takes `ab`.
    LongestMatch,
    /// `\b` knows only ASCII letters.
    AsciiBoundary,
    /// `(?i)s` misses `ſ`, and `(?i)k` the Kelvin sign.
    ForgottenFolds,
    /// It falls over on broken text.
    PanicsOnBrokenText,
}

impl Bug {
    pub const ALL: [Bug; 7] = [
        Bug::SwappedGreed,
        Bug::LastMatchLost,
        Bug::GroupEndsEarly,
        Bug::LongestMatch,
        Bug::AsciiBoundary,
        Bug::ForgottenFolds,
        Bug::PanicsOnBrokenText,
    ];
}

impl Maker for Bug {
    fn name(&self) -> &str {
        "buggy engine"
    }

    fn make(&self, pattern: &str, mut flags: Flags) -> Result<Box<dyn Engine>, Refusal> {
        let mut pattern = pattern.to_string();
        let mut hides_folds = false;
        match self {
            Bug::SwappedGreed => flags.swap_greed = !flags.swap_greed,
            Bug::AsciiBoundary => pattern = ascii_boundaries(&pattern),
            Bug::ForgottenFolds => {
                let folds = flags.ignore_case || pattern.contains("(?i");
                hides_folds = folds && !pattern.contains(['ſ', '\u{212A}']);
            }
            _ => {}
        }
        let inner = RustRegex.make(&pattern, flags)?;
        let to_the_end = match self {
            Bug::LongestMatch => Some(RustRegex.make(&format!(r"(?:{pattern})\z"), flags)?),
            _ => None,
        };
        Ok(Box::new(Buggy {
            inner,
            to_the_end,
            bug: *self,
            hides_folds,
        }))
    }
}

/// Rewrites `\b` as `(?-u:\b)`, but not the `\\b` that is a backslash and a b.
fn ascii_boundaries(pattern: &str) -> String {
    let mut out = String::new();
    let mut chars = pattern.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        if c == '\\' {
            let escaped = chars.next();
            out.extend(escaped);
            if escaped == Some('b') && chars.peek() != Some(&'{') {
                out.truncate(out.len() - 2);
                out += r"(?-u:\b)";
            }
        }
    }
    out
}

struct Buggy {
    inner: Box<dyn Engine>,
    /// The same pattern, but it must match up to the end of the text.
    to_the_end: Option<Box<dyn Engine>>,
    bug: Bug,
    hides_folds: bool,
}

impl Buggy {
    /// The text as the bug sees it. Offsets stay the same.
    fn seen(&self, text: &[u8]) -> Vec<u8> {
        if self.bug == Bug::PanicsOnBrokenText {
            std::str::from_utf8(text).unwrap();
        }
        match std::str::from_utf8(text) {
            // Other letters, as long in bytes, that fold to neither s nor k.
            Ok(text) if self.hides_folds => {
                text.replace('ſ', "ƀ").replace('\u{212A}', "ꜳ").into_bytes()
            }
            _ => text.to_vec(),
        }
    }

    fn spoil(&self, mut slots: Slots) -> Slots {
        if self.bug == Bug::GroupEndsEarly && slots.len() > 2 && slots[2] < slots[3] {
            slots[3] = slots[3].map(|end| end - 1);
        }
        slots
    }
}

impl Engine for Buggy {
    fn is_match(&self, text: &[u8]) -> bool {
        self.inner.is_match(&self.seen(text))
    }

    fn find_all(&self, text: &[u8]) -> Vec<(usize, usize)> {
        let text = &self.seen(text);
        if self.bug == Bug::LongestMatch {
            return walk(text, Search::whole(text), |search| {
                self.find_in(text, search).map(|m| (m, m))
            });
        }
        let mut found = self.inner.find_all(text);
        if self.bug == Bug::LastMatchLost && found.len() > 1 {
            found.pop();
        }
        found
    }

    fn captures_all(&self, text: &[u8]) -> Vec<Slots> {
        let found = self.inner.captures_all(&self.seen(text));
        found.into_iter().map(|slots| self.spoil(slots)).collect()
    }

    fn can_end_early(&self) -> bool {
        self.inner.can_end_early()
    }

    fn find_in(&self, text: &[u8], search: Search) -> Option<(usize, usize)> {
        let text = &self.seen(text);
        let (start, end) = self.inner.find_in(text, search)?;
        let Some(to_the_end) = &self.to_the_end else {
            return Some((start, end));
        };
        let longest = (end..=text.len()).rev().find(|&end| {
            let search = Search {
                start,
                end,
                anchored: true,
            };
            to_the_end.find_in(&text[..end], search).is_some()
        });
        Some((start, longest.unwrap_or(end)))
    }

    fn captures_in(&self, text: &[u8], search: Search) -> Option<Slots> {
        let slots = self.inner.captures_in(&self.seen(text), search)?;
        Some(self.spoil(slots))
    }
}
