//! Patterns that are large but legal, and ones that have to be refused.

use std::time::{Duration, Instant};

use regex_lens::{ErrorKind, Regex};

/// `count` different characters in a row.
fn different(count: u32) -> String {
    ('\u{4E00}'..).take(count as usize).collect()
}

#[test]
fn many_different_characters_compile_fast() {
    let text = different(20_000);
    let started = Instant::now();
    let regex = Regex::new(&text).unwrap();
    assert!(started.elapsed() < Duration::from_secs(2));
    let found = regex.find(text.as_bytes()).unwrap();
    assert_eq!((found.start, found.end), (0, text.len()));
}

#[test]
fn oversized_tables_are_refused() {
    let characters = different(40_000);
    let groups = "(a?)".repeat(12_000);
    for pattern in [characters, groups] {
        let started = Instant::now();
        assert_eq!(Regex::new(&pattern).unwrap_err().kind, ErrorKind::TooBig);
        assert!(started.elapsed() < Duration::from_secs(2));
    }
}
