//! Runs the regex crate's own test suite, copied into `testdata/rust-regex`.

use std::collections::BTreeMap;
use std::fmt;
use std::panic::{catch_unwind, AssertUnwindSafe};

use regex_lens::Flags;
use serde::Deserialize;

use crate::engine::{walk, Engine, Maker, Refusal, Search, Slots};
use crate::syntax;
use crate::table::{thousands, Table};

macro_rules! files {
    ($($name:literal)*) => {
        [$(($name, include_str!(concat!("../testdata/rust-regex/", $name, ".toml")))),*]
    };
}

const FILES: [(&str, &str); 26] = files! {
    "anchored" "bytes" "crazy" "crlf" "earliest" "empty" "expensive" "flags" "iter"
    "leftmost-all" "line-terminator" "misc" "multiline" "no-unicode" "overlapping"
    "regex-lite" "regression" "set" "substring" "unicode" "utf8" "word-boundary"
    "word-boundary-special" "fowler/basic" "fowler/nullsubexpr" "fowler/repetition"
};

/// One test, with the names and defaults the suite's own format gives them.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
struct Test {
    name: String,
    regex: Patterns,
    haystack: String,
    matches: Vec<Want>,
    bounds: Option<Bounds>,
    match_limit: Option<usize>,
    #[serde(default = "yes")]
    compiles: bool,
    #[serde(default)]
    anchored: bool,
    #[serde(default)]
    case_insensitive: bool,
    /// The haystack is spelled with escapes such as `\xFF`.
    #[serde(default)]
    unescape: bool,
    #[serde(default = "yes")]
    unicode: bool,
    #[serde(default = "yes")]
    utf8: bool,
    line_terminator: Option<String>,
    match_kind: Option<String>,
    search_kind: Option<String>,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Patterns {
    One(String),
    Set(serde::de::IgnoredAny),
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Bounds {
    Pair([usize; 2]),
    Named { start: usize, end: usize },
}

/// What one match should be.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Want {
    Span([usize; 2]),
    /// Every group. `[]` is one that took no part.
    Groups(Vec<Vec<usize>>),
    /// Which pattern of a set it was, and where.
    OfSet(serde::de::IgnoredAny),
}

impl Want {
    fn slots(&self) -> Slots {
        match self {
            Want::Span(ends) => ends.map(Some).to_vec(),
            Want::Groups(groups) => groups
                .iter()
                .flat_map(|g| [g.first().copied(), g.get(1).copied()])
                .collect(),
            Want::OfSet(_) => unreachable!("tests of sets are skipped"),
        }
    }
}

#[derive(Debug, Default)]
pub struct Report {
    pub passed: usize,
    /// How many tests were left out for each reason.
    pub skipped: BTreeMap<&'static str, usize>,
    pub failures: Vec<Failure>,
}

#[derive(Debug)]
pub struct Failure {
    pub test: String,
    pub pattern: String,
    pub question: &'static str,
    pub want: String,
    pub got: String,
}

enum Outcome {
    Passed,
    Skipped(&'static str),
    Failed(Failure),
}

/// Runs every test that a leftmost-first search for one pattern can answer.
pub fn run(maker: &dyn Maker) -> Report {
    #[derive(Deserialize)]
    struct File {
        test: Vec<Test>,
    }
    let mut report = Report::default();
    for (file, source) in FILES {
        let tests: File = toml::from_str(source).expect("a test file that parses");
        for test in tests.test {
            match run_test(maker, file, &test) {
                Outcome::Passed => report.passed += 1,
                Outcome::Skipped(reason) => *report.skipped.entry(reason).or_default() += 1,
                Outcome::Failed(failure) => report.failures.push(failure),
            }
        }
    }
    report
}

fn run_test(maker: &dyn Maker, file: &str, test: &Test) -> Outcome {
    if file == "regex-lite" {
        return Outcome::Skipped("written for the regex-lite crate");
    }
    let pattern = match &test.regex {
        Patterns::One(pattern) => pattern,
        Patterns::Set(_) => return Outcome::Skipped("sets of patterns"),
    };
    let text = match test.unescape {
        true => unescape(&test.haystack),
        false => test.haystack.clone().into_bytes(),
    };
    if let Some(reason) = out_of_scope(test, pattern, &text) {
        return Outcome::Skipped(reason);
    }
    let fail = |question, want: String, got: String| {
        Outcome::Failed(Failure {
            test: format!("{file}/{}", test.name),
            pattern: pattern.clone(),
            question,
            want,
            got,
        })
    };
    let engine = match catch(|| maker.make(pattern, flags(test))) {
        Err(panic) => return fail("the pattern", "an answer".into(), panic),
        Ok(Err(Refusal::Unsupported)) => {
            return match missing_feature(pattern) {
                Some(reason) => Outcome::Skipped(reason),
                None => fail("the pattern", "accepted".into(), "unsupported".into()),
            }
        }
        Ok(Err(_)) if !test.compiles => return Outcome::Passed,
        Ok(Err(refusal)) => {
            return fail("the pattern", "accepted".into(), format!("{refusal:?}"));
        }
        Ok(Ok(_)) if !test.compiles => {
            return fail("the pattern", "refused".into(), "accepted".into());
        }
        Ok(Ok(engine)) => engine,
    };
    let search = search(test, &text);
    if search.end < text.len() && !engine.can_end_early() {
        return Outcome::Skipped("the engine can't end a search early");
    }
    let want: Vec<Slots> = test.matches.iter().map(Want::slots).collect();
    match catch(|| check(&*engine, &text, search, test.match_limit, &want)) {
        Err(panic) => fail("the search", "an answer".into(), panic),
        Ok(Some((question, got))) => fail(question, format!("{want:?}"), got),
        Ok(None) => Outcome::Passed,
    }
}

/// Asks every question the engine takes. Returns the first one it gets wrong,
/// with its answer.
fn check(
    engine: &dyn Engine,
    text: &[u8],
    search: Search,
    limit: Option<usize>,
    want: &[Slots],
) -> Option<(&'static str, String)> {
    let limit = limit.unwrap_or(usize::MAX);
    let whole = search == Search::whole(text);
    let is_match = match whole {
        true => engine.is_match(text),
        false => engine.find_in(text, search).is_some(),
    };
    if is_match == want.is_empty() {
        return Some(("is_match", is_match.to_string()));
    }

    let ends: Vec<_> = want
        .iter()
        .map(|w| (w[0].unwrap(), w[1].unwrap()))
        .collect();
    let stepped = walk(text, search, |s| engine.find_in(text, s).map(|m| (m, m)));
    let found = whole.then(|| engine.find_all(text));
    for mut found in [Some(stepped), found].into_iter().flatten() {
        found.truncate(limit);
        if found != ends {
            return Some(("find", format!("{found:?}")));
        }
    }

    let stepped = walk(text, search, |s| {
        let slots = engine.captures_in(text, s)?;
        Some(((slots[0]?, slots[1]?), slots))
    });
    let found = whole.then(|| engine.captures_all(text));
    for mut found in [Some(stepped), found].into_iter().flatten() {
        found.truncate(limit);
        let same = |(got, want): (&Slots, &Slots)| match want.len() {
            // The suite gives only the whole match when that is its point.
            2 => got[..2] == want[..],
            _ => got == want,
        };
        if found.len() != want.len() || !found.iter().zip(want).all(same) {
            return Some(("captures", format!("{found:?}")));
        }
    }
    None
}

/// A panic is a failure of the test, not of the run.
fn catch<T>(work: impl FnOnce() -> T) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(work)).map_err(|_| "a panic".to_string())
}

fn flags(test: &Test) -> Flags {
    Flags {
        ignore_case: test.case_insensitive,
        ..Flags::default()
    }
}

fn search(test: &Test, text: &[u8]) -> Search {
    let (start, end) = match test.bounds {
        None => (0, text.len()),
        Some(Bounds::Pair([start, end]) | Bounds::Named { start, end }) => (start, end),
    };
    Search {
        start,
        end,
        anchored: test.anchored,
    }
}

/// Why a test asks for something no engine here is meant to do.
fn out_of_scope(test: &Test, pattern: &str, text: &[u8]) -> Option<&'static str> {
    let differs = |setting: &Option<String>, usual| setting.as_ref().is_some_and(|s| s != usual);
    if differs(&test.search_kind, "leftmost") {
        return Some("overlapping or earliest searches");
    }
    if differs(&test.match_kind, "leftmost-first") {
        return Some("every match, not the preferred one");
    }
    if differs(&test.line_terminator, "\n") {
        return Some("another line terminator");
    }
    // On ASCII text the ASCII and Unicode readings of a pattern agree.
    if !test.unicode && !(text.is_ascii() && pattern.is_ascii()) {
        return Some("needs (?-u)");
    }
    let splits = |at: usize| std::str::from_utf8(text).is_ok_and(|t| !t.is_char_boundary(at));
    let search = search(test, text);
    if splits(search.start) || splits(search.end) {
        return Some("a search that starts inside a character");
    }
    let hir = syntax::read(pattern, flags(test));
    if test.compiles && hir.is_none() {
        return Some("matches parts of a character");
    }
    if !test.utf8 && hir.is_some_and(|hir| syntax::may_split_characters(&hir, text)) {
        return Some("empty matches inside a character");
    }
    None
}

/// The documented gap in regex-lens that explains a refusal, if there is one.
fn missing_feature(pattern: &str) -> Option<&'static str> {
    if pattern.contains(r"\p") || pattern.contains(r"\P") {
        return Some(r"needs \p classes");
    }
    if pattern.contains("-half}") {
        return Some(r"needs \b{start-half} or \b{end-half}");
    }
    let flags = pattern.split("(?").skip(1).filter_map(|rest| {
        let end = rest.find([':', ')'])?;
        let flags = &rest[..end];
        let letters = |c: char| c == '-' || c.is_ascii_alphabetic();
        flags.chars().all(letters).then_some(flags)
    });
    let flags: String = flags.collect();
    if flags.contains('R') {
        Some("needs (?R)")
    } else if flags.contains('u') {
        Some("needs (?u) or (?-u)")
    } else if flags.contains('x') {
        Some("needs (?x)")
    } else {
        None
    }
}

/// Reads `\n`, `\r`, `\t`, `\\` and `\xFF`. Any other backslash stands for
/// itself.
fn unescape(text: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let mut rest = text.as_bytes();
    while let [first, tail @ ..] = rest {
        let hex = |digits: &[u8]| {
            let digits = std::str::from_utf8(digits).ok()?;
            u8::from_str_radix(digits, 16).ok()
        };
        let (byte, used) = match (first, tail) {
            (b'\\', [b'n', ..]) => (b'\n', 2),
            (b'\\', [b'r', ..]) => (b'\r', 2),
            (b'\\', [b't', ..]) => (b'\t', 2),
            (b'\\', [b'\\', ..]) => (b'\\', 2),
            (b'\\', [b'x', a, b, ..]) => match hex(&[*a, *b]) {
                Some(byte) => (byte, 4),
                None => (b'\\', 1),
            },
            _ => (*first, 1),
        };
        out.push(byte);
        rest = &rest[used..];
    }
    out
}

impl Report {
    pub fn skips(&self) -> usize {
        self.skipped.values().sum()
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "failed {} ({})", self.test, self.question)?;
        writeln!(f, "  pattern  {}", self.pattern)?;
        writeln!(f, "  want     {}", self.want)?;
        writeln!(f, "  got      {}", self.got)
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const SHOWN: usize = 20;
        for failure in self.failures.iter().take(SHOWN) {
            writeln!(f, "{failure}")?;
        }
        if self.failures.len() > SHOWN {
            writeln!(f, "and {} more\n", self.failures.len() - SHOWN)?;
        }
        let mut table = Table::new(["regex crate test suite", "tests"]);
        table.row(["passed".to_string(), thousands(self.passed)]);
        table.row(["failed".to_string(), thousands(self.failures.len())]);
        table.row(["skipped".to_string(), thousands(self.skips())]);
        for (reason, count) in &self.skipped {
            table.row([format!("  {reason}"), thousands(*count)]);
        }
        write!(f, "{table}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unescapes() {
        assert_eq!(unescape(r"a\n\xFF\\x\XX"), b"a\n\xFF\\x\\XX");
    }

    #[test]
    fn names_what_is_missing() {
        assert_eq!(missing_feature(r"(?i-u)k"), Some("needs (?u) or (?-u)"));
        assert_eq!(missing_feature(r"\PL"), Some(r"needs \p classes"));
        assert_eq!(missing_feature("(?<x>a)(?:R)(?i)"), None);
    }
}
