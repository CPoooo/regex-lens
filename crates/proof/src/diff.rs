//! Puts the same random questions to two engines and reports where their
//! answers differ.

use std::fmt;
use std::ops::AddAssign;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use regex_lens::input::Input;
use regex_lens::program::Slots;
use regex_lens::testkit::Rng;
use regex_lens::Flags;

use crate::engine::{Engine, Maker, Refusal, Search};
use crate::generate::{self, Source, TEXTS};
use crate::syntax;
use crate::table::{thousands, Table};

/// How much to try.
#[derive(Clone, Copy, Debug)]
pub struct Plan {
    /// Pattern number `n` depends only on this and `n`.
    pub seed: u64,
    pub patterns: usize,
    /// Stop early after this long. A run stopped by time covers a different
    /// number of patterns each time, but the same ones in the same order.
    pub time: Duration,
    pub threads: usize,
    /// Stop early after this many differences.
    pub differences: usize,
}

impl Plan {
    /// A repeatable run of `patterns` patterns.
    pub fn count(seed: u64, patterns: usize) -> Plan {
        Plan {
            seed,
            patterns,
            time: Duration::MAX,
            threads: 1,
            differences: 5,
        }
    }

    pub fn time(seed: u64, time: Duration) -> Plan {
        Plan {
            time,
            ..Plan::count(seed, usize::MAX)
        }
    }
}

/// What a run got through. Without these a run that tested nothing would look
/// like a pass.
#[derive(Clone, Copy, Debug, Default)]
pub struct Counts {
    pub patterns: usize,
    /// Patterns both engines took.
    pub compared: usize,
    /// Patterns neither took.
    pub refused: usize,
    /// Patterns one of them says it doesn't support.
    pub unsupported: usize,
    /// Patterns too big for one of them.
    pub too_big: usize,
    /// Pattern and text pairs compared.
    pub pairs: usize,
    /// Of those, pairs with a match.
    pub matched: usize,
    /// Pairs left out, for the reasons in [`syntax::may_split_characters`] and
    /// [`syntax::may_misread_boundary`].
    pub left_out: usize,
}

impl AddAssign for Counts {
    fn add_assign(&mut self, other: Counts) {
        self.patterns += other.patterns;
        self.compared += other.compared;
        self.refused += other.refused;
        self.unsupported += other.unsupported;
        self.too_big += other.too_big;
        self.pairs += other.pairs;
        self.matched += other.matched;
        self.left_out += other.left_out;
    }
}

#[derive(Debug, Default)]
pub struct Report {
    /// One entry for each of [`Source::ALL`].
    pub counts: [Counts; 4],
    pub differences: Vec<Difference>,
}

impl Report {
    pub fn total(&self) -> Counts {
        let mut total = Counts::default();
        self.counts.iter().for_each(|&c| total += c);
        total
    }
}

/// A pattern, a text, and two engines that don't agree about them.
#[derive(Clone, Debug)]
pub struct Difference {
    /// Which pattern of the run this was.
    pub number: usize,
    /// The pattern before it was made smaller.
    pub first_seen: String,
    pub case: Case,
    /// The question they answered differently.
    pub question: &'static str,
    /// Each engine's name and answer.
    pub answers: [(String, String); 2],
}

#[derive(Clone, Debug)]
pub struct Case {
    pub pattern: String,
    pub flags: Flags,
    pub text: Vec<u8>,
}

/// Runs `plan`, comparing `ours` with `theirs`.
pub fn run(ours: &dyn Maker, theirs: &dyn Maker, plan: &Plan) -> Report {
    let started = Instant::now();
    let (next, found) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let work = || {
        let mut report = Report::default();
        while started.elapsed() < plan.time && found.load(Ordering::Relaxed) < plan.differences {
            let number = next.fetch_add(1, Ordering::Relaxed);
            if number >= plan.patterns {
                break;
            }
            if let Some(difference) = try_pattern(ours, theirs, plan.seed, number, &mut report) {
                found.fetch_add(1, Ordering::Relaxed);
                report.differences.push(difference);
            }
        }
        report
    };
    let mut report = Report::default();
    std::thread::scope(|scope| {
        let threads: Vec<_> = (0..plan.threads).map(|_| scope.spawn(work)).collect();
        for thread in threads {
            let part = thread.join().expect("panics are caught where they start");
            for (total, counts) in report.counts.iter_mut().zip(part.counts) {
                *total += counts;
            }
            report.differences.extend(part.differences);
        }
    });
    report.differences.sort_by_key(|d| d.number);
    report
}

/// Compares the engines on pattern `number` of the run and a few texts.
fn try_pattern(
    ours: &dyn Maker,
    theirs: &dyn Maker,
    seed: u64,
    number: usize,
    report: &mut Report,
) -> Option<Difference> {
    let mut rng = Rng::new(seed.wrapping_mul(1_000_003).wrapping_add(number as u64));
    let source = number % Source::ALL.len();
    let counts = &mut report.counts[source];
    let (pattern, flags) = generate::pattern(&mut rng, Source::ALL[source]);
    counts.patterns += 1;

    let made = [make(ours, &pattern, flags), make(theirs, &pattern, flags)];
    let explain = |text: &[u8]| {
        let case = Case {
            pattern: pattern.clone(),
            flags,
            text: text.to_vec(),
        };
        explain(ours, theirs, number, case)
    };
    let [a, b] = match made {
        [Ok(a), Ok(b)] => [a, b],
        [a, b] => {
            let failures = [a.err(), b.err()];
            let is = |refusal| failures.contains(&Some(Failure::Refused(refusal)));
            if is(Refusal::Unsupported) {
                counts.unsupported += 1;
            } else if is(Refusal::TooBig) {
                counts.too_big += 1;
            } else if failures[0] == failures[1] {
                counts.refused += 1;
            } else {
                return Some(explain(b""));
            }
            return None;
        }
    };
    counts.compared += 1;
    let hir = syntax::read(&pattern, flags);
    let texts = generate::texts(&mut rng, hir.as_ref());
    debug_assert_eq!(texts.len(), TEXTS);
    for text in texts {
        if set_aside(hir.as_ref(), &text) {
            counts.left_out += 1;
            continue;
        }
        let (a, b) = (ask(&*a, &text), ask(&*b, &text));
        counts.pairs += 1;
        counts.matched += usize::from(b.as_ref().is_ok_and(|answers| answers.is_match));
        if a != b {
            return Some(explain(&text));
        }
    }
    None
}

fn set_aside(hir: Option<&regex_syntax::hir::Hir>, text: &[u8]) -> bool {
    std::str::from_utf8(text).is_err()
        && hir.is_some_and(|hir| {
            syntax::may_split_characters(hir, text) || syntax::may_misread_boundary(hir, text)
        })
}

#[derive(Debug, PartialEq, Eq)]
enum Failure {
    Refused(Refusal),
    Panicked(String),
}

/// Everything asked of an engine about one text.
#[derive(Debug, PartialEq, Eq)]
struct Answers {
    is_match: bool,
    find_all: Vec<(usize, usize)>,
    captures_all: Vec<Slots>,
    /// The first match from half way in, and then one that must start there.
    from_middle: Option<Slots>,
    at_middle: Option<Slots>,
}

fn make(maker: &dyn Maker, pattern: &str, flags: Flags) -> Result<Box<dyn Engine>, Failure> {
    guard(|| maker.make(pattern, flags))?.map_err(Failure::Refused)
}

fn ask(engine: &dyn Engine, text: &[u8]) -> Result<Answers, Failure> {
    let middle = |anchored| Search {
        start: middle(text),
        anchored,
        ..Search::whole(text)
    };
    guard(|| Answers {
        is_match: engine.is_match(text),
        find_all: engine.find_all(text),
        captures_all: engine.captures_all(text).into_iter().map(trim).collect(),
        from_middle: engine.captures_in(text, middle(false)).map(trim),
        at_middle: engine.captures_in(text, middle(true)).map(trim),
    })
}

/// Drops the groups at the end that took no part. The regex crate forgets ones
/// that never could, such as `(a){0}`, so its lists can be shorter.
fn trim(mut slots: Slots) -> Slots {
    while slots.last() == Some(&None) {
        slots.pop();
    }
    slots
}

/// The first place between characters at or after half way.
fn middle(text: &[u8]) -> usize {
    let mut at = 0;
    while at < text.len() / 2 {
        at += regex_lens::input::decode(text, at).1;
    }
    at
}

/// A panic is an answer like any other, and a wrong one.
fn guard<T>(work: impl FnOnce() -> T) -> Result<T, Failure> {
    catch_unwind(AssertUnwindSafe(work)).map_err(|panic| {
        let message = panic
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| panic.downcast_ref::<&str>().map(|s| s.to_string()));
        Failure::Panicked(message.unwrap_or_default())
    })
}

/// Shrinks a case the engines differ on and writes down both answers.
fn explain(ours: &dyn Maker, theirs: &dyn Maker, number: usize, case: Case) -> Difference {
    let first_seen = case.pattern.clone();
    let case = shrink(case, |case| compare(ours, theirs, case).is_some());
    let (question, [a, b]) = compare(ours, theirs, &case).expect("shrinking keeps the difference");
    Difference {
        number,
        first_seen,
        case,
        question,
        answers: [(ours.name().into(), a), (theirs.name().into(), b)],
    }
}

/// The first question on which the engines differ, with both answers.
fn compare(
    ours: &dyn Maker,
    theirs: &dyn Maker,
    case: &Case,
) -> Option<(&'static str, [String; 2])> {
    if set_aside(syntax::read(&case.pattern, case.flags).as_ref(), &case.text) {
        return None;
    }
    let answer =
        |maker| make(maker, &case.pattern, case.flags).and_then(|engine| ask(&*engine, &case.text));
    let (a, b) = match (answer(ours), answer(theirs)) {
        (Ok(a), Ok(b)) => (a, b),
        (a, b) => {
            let beyond = |r: &Result<Answers, Failure>| {
                use Refusal::{TooBig, Unsupported};
                matches!(r, Err(Failure::Refused(Unsupported | TooBig)))
            };
            if a == b || beyond(&a) || beyond(&b) {
                return None;
            }
            let show = |r: Result<Answers, Failure>| match r {
                Ok(_) => "accepted".to_string(),
                Err(Failure::Refused(_)) => "not a valid pattern".to_string(),
                Err(Failure::Panicked(message)) => format!("panicked: {message}"),
            };
            return Some(("the pattern", [show(a), show(b)]));
        }
    };
    let show = |slots: &Option<Slots>| slots.as_deref().map_or("none".into(), show_slots);
    let show_all = |all: &[Slots]| all.iter().map(|s| show_slots(s)).collect::<Vec<_>>();
    if a.is_match != b.is_match {
        let answers = [a.is_match, b.is_match].map(|x| x.to_string());
        return Some(("is_match", answers));
    }
    if a.find_all != b.find_all {
        let answers = [a.find_all, b.find_all].map(|x| format!("{x:?}"));
        return Some(("find_all", answers));
    }
    if a.captures_all != b.captures_all {
        let answers = [a.captures_all, b.captures_all].map(|x| show_all(&x).join(" then "));
        return Some(("captures_all", answers));
    }
    if a.from_middle != b.from_middle {
        let answers = [show(&a.from_middle), show(&b.from_middle)];
        return Some(("captures, starting half way in", answers));
    }
    (a.at_middle != b.at_middle).then(|| {
        let answers = [show(&a.at_middle), show(&b.at_middle)];
        ("captures, anchored half way in", answers)
    })
}

/// `0..3 [1..2 -]`: the match, then each group.
fn show_slots(slots: &[Option<usize>]) -> String {
    let show = |ends: &[Option<usize>]| match ends {
        [Some(start), Some(end)] => format!("{start}..{end}"),
        [None, None] => "-".to_string(),
        other => format!("{other:?}"),
    };
    let mut groups = slots.chunks(2).map(show);
    let whole = groups.next().unwrap_or_default();
    match groups.collect::<Vec<_>>() {
        groups if groups.is_empty() => whole,
        groups => format!("{whole} [{}]", groups.join(" ")),
    }
}

/// Makes a case smaller for as long as `fails` still says yes to it.
pub fn shrink(mut case: Case, fails: impl Fn(&Case) -> bool) -> Case {
    loop {
        let before = (case.pattern.clone(), case.text.clone(), case.flags);
        for flags in fewer_flags(case.flags) {
            keep_if(&mut case, &fails, |case| case.flags = flags);
        }
        let pattern: Vec<char> = case.pattern.chars().collect();
        let mut keep = |chars: &[char]| {
            let pattern = chars.iter().collect();
            keep_if(&mut case, &fails, |case| case.pattern = pattern)
        };
        let pattern = shrink_list(&pattern, &'a', &mut keep);
        drop_brackets(&pattern, &mut keep);
        shrink_list(&symbols(&case.text), &b"a".to_vec(), |parts| {
            let text = parts.concat();
            keep_if(&mut case, &fails, |case| case.text = text)
        });
        if before == (case.pattern.clone(), case.text.clone(), case.flags) {
            return case;
        }
    }
}

fn keep_if(case: &mut Case, fails: impl Fn(&Case) -> bool, edit: impl FnOnce(&mut Case)) -> bool {
    let mut smaller = case.clone();
    edit(&mut smaller);
    let keep = fails(&smaller);
    if keep {
        *case = smaller;
    }
    keep
}

fn fewer_flags(flags: Flags) -> Vec<Flags> {
    let off = |on: bool, edit: fn(&mut Flags)| {
        on.then(|| {
            let mut flags = flags;
            edit(&mut flags);
            flags
        })
    };
    [
        off(flags.ignore_case, |f| f.ignore_case = false),
        off(flags.multi_line, |f| f.multi_line = false),
        off(flags.dot_all, |f| f.dot_all = false),
        off(flags.swap_greed, |f| f.swap_greed = false),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// Offers `keep` shorter lists, then simpler ones of the same length, going on
/// from each one it accepts.
fn shrink_list<T: Clone + PartialEq>(
    list: &[T],
    simplest: &T,
    mut keep: impl FnMut(&[T]) -> bool,
) -> Vec<T> {
    /// Pieces up to this long are tried at every offset. `(?:` is 3.
    const SMALL: usize = 4;
    let mut list = list.to_vec();
    let mut size = list.len();
    while size > 0 {
        let mut at = 0;
        while at < list.len() {
            let mut shorter = list.clone();
            shorter.drain(at..(at + size).min(list.len()));
            if keep(&shorter) {
                list = shorter;
            } else {
                at += if size > SMALL { size } else { 1 };
            }
        }
        size = match size {
            0..=SMALL => size - 1,
            _ => (size / 2).max(SMALL),
        };
    }
    for at in 0..list.len() {
        if list[at] != *simplest {
            let mut simpler = list.clone();
            simpler[at] = simplest.clone();
            if keep(&simpler) {
                list = simpler;
            }
        }
    }
    list
}

/// Offers `keep` the pattern without one pair of brackets, going on from the
/// first one it accepts. Dropping either alone would leave no valid pattern.
fn drop_brackets(pattern: &[char], keep: &mut impl FnMut(&[char]) -> bool) {
    for (open, bracket) in pattern.iter().enumerate() {
        let closing = match bracket {
            '(' => ')',
            '[' => ']',
            _ => continue,
        };
        for close in open + 1..pattern.len() {
            let mut without = pattern.to_vec();
            if without.remove(close) == closing {
                without.remove(open);
                if keep(&without) {
                    return drop_brackets(&without, keep);
                }
            }
        }
    }
}

/// Splits text into characters and broken bytes.
fn symbols(text: &[u8]) -> Vec<Vec<u8>> {
    let input = Input::new(text);
    let mut parts = Vec::new();
    let mut at = 0;
    while let Some((_, next)) = input.step(regex_lens::input::Direction::Forward, at) {
        parts.push(text[at..next].to_vec());
        at = next;
    }
    parts
}

/// Text as a Rust literal in plain ASCII, because `K` may not be a K.
fn quote(text: &[u8]) -> String {
    let mut out = String::from("\"");
    for chunk in text.utf8_chunks() {
        out.extend(chunk.valid().escape_default());
        out.extend(chunk.invalid().iter().map(|b| format!("\\x{b:02X}")));
    }
    out + "\""
}

fn flag_letters(flags: Flags) -> String {
    let letters = [
        (flags.ignore_case, 'i'),
        (flags.multi_line, 'm'),
        (flags.dot_all, 's'),
        (flags.swap_greed, 'U'),
    ];
    letters.iter().filter(|l| l.0).map(|l| l.1).collect()
}

impl fmt::Display for Difference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Case {
            pattern,
            flags,
            text,
        } = &self.case;
        writeln!(f, "difference in {}", self.question)?;
        writeln!(f, "  pattern      {}", quote(pattern.as_bytes()))?;
        if *flags != Flags::default() {
            writeln!(f, "  flags        {}", flag_letters(*flags))?;
        }
        writeln!(f, "  text         {}", quote(text))?;
        for (name, answer) in &self.answers {
            writeln!(f, "  {name:<12} {answer}")?;
        }
        let from = quote(self.first_seen.as_bytes());
        writeln!(f, "  made smaller from pattern {} {from}", self.number)
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut table = Table::new([
            "patterns",
            "tried",
            "compared",
            "both refuse",
            "unsupported",
            "too big",
            "texts",
            "with a match",
            "left out",
        ]);
        let names = Source::ALL.iter().map(|s| s.name()).chain(["total"]);
        for (name, c) in names.zip(self.counts.into_iter().chain([self.total()])) {
            let numbers = [
                c.patterns,
                c.compared,
                c.refused,
                c.unsupported,
                c.too_big,
                c.pairs,
                c.matched,
                c.left_out,
            ];
            table.row([name.to_string()].into_iter().chain(numbers.map(thousands)));
        }
        writeln!(f, "{table}")?;
        for difference in &self.differences {
            writeln!(f, "{difference}")?;
        }
        writeln!(f, "{} differences", self.differences.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shrinks_to_what_matters() {
        let case = Case {
            pattern: "(?:x|[a-z]{2,3})☃+foo".into(),
            flags: Flags {
                ignore_case: true,
                multi_line: true,
                ..Flags::default()
            },
            text: "one two three".into(),
        };
        let small = shrink(case, |c| {
            c.pattern.contains('☃') && c.flags.multi_line && c.text.len() > 3
        });
        assert_eq!(small.pattern, "☃");
        assert_eq!(small.text, b"aaaa");
        assert_eq!(flag_letters(small.flags), "m");
    }

    #[test]
    fn quotes_broken_text() {
        assert_eq!(quote(b"a\n\xC3\xA9\xFF"), r#""a\n\u{e9}\xFF""#);
    }
}
