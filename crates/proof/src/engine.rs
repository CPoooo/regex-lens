//! One face for every engine under test, so that the comparison code can't
//! favour one of them.

use regex_lens::input::{decode, Input};
use regex_lens::{ErrorKind, Flags};

/// Byte offsets of each group: `[start0, end0, start1, end1, ...]`.
pub type Slots = Vec<Option<usize>>;

/// The part of a text a match must lie in. Assertions still see all of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Search {
    pub start: usize,
    pub end: usize,
    /// The match must begin exactly at `start`.
    pub anchored: bool,
}

impl Search {
    pub fn whole(text: &[u8]) -> Search {
        Search {
            start: 0,
            end: text.len(),
            anchored: false,
        }
    }
}

pub trait Engine {
    fn is_match(&self, text: &[u8]) -> bool;
    /// Every match, left to right.
    fn find_all(&self, text: &[u8]) -> Vec<(usize, usize)>;
    /// The groups of every match.
    fn captures_all(&self, text: &[u8]) -> Vec<Slots>;

    /// Whether a [`Search`] may end before the text does.
    fn can_end_early(&self) -> bool {
        true
    }
    /// The leftmost match of `search`.
    fn find_in(&self, text: &[u8], search: Search) -> Option<(usize, usize)>;
    /// The groups of the leftmost match of `search`.
    fn captures_in(&self, text: &[u8], search: Search) -> Option<Slots>;
}

/// Calls `find` for one match after another until there are no more.
///
/// Matches never overlap, and an empty one that touches the end of the match
/// before it doesn't count. `find` returns the ends of a match along with
/// whatever the caller wants to collect.
pub fn walk<T>(
    text: &[u8],
    mut search: Search,
    find: impl Fn(Search) -> Option<((usize, usize), T)>,
) -> Vec<T> {
    let mut found = Vec::new();
    let mut last_end = None;
    while let Some(((start, end), value)) = find(search) {
        if start == end && last_end == Some(end) {
            let (_, len) = decode(text, end);
            // An anchored search moves on by one byte. Inside a character
            // nothing can match, so there it ends.
            if len == 0 || end + len > search.end || (search.anchored && len > 1) {
                break;
            }
            search.start = end + len;
            continue;
        }
        search.start = end;
        last_end = Some(end);
        found.push(value);
    }
    found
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

pub trait Maker: Sync {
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

fn input(text: &[u8], search: Search) -> Input<'_> {
    Input::new(text)
        .span(search.start, search.end)
        .anchored(search.anchored)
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

    fn find_in(&self, text: &[u8], search: Search) -> Option<(usize, usize)> {
        regex_lens::Regex::find_in(self, &input(text, search)).map(|m| (m.start, m.end))
    }

    fn captures_in(&self, text: &[u8], search: Search) -> Option<Slots> {
        regex_lens::Regex::captures_in(self, &input(text, search))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A walk over the empty pattern visits each character boundary once.
    #[test]
    fn walks_past_empty_matches() {
        let empty_at = |s: Search| Some(((s.start, s.start), s.start));
        let text = "aé☃".as_bytes();
        assert_eq!(walk(text, Search::whole(text), empty_at), [0, 1, 3, 6]);
        let anchored = Search {
            anchored: true,
            ..Search::whole(text)
        };
        assert_eq!(walk(text, anchored, empty_at), [0, 1]);
    }
}
