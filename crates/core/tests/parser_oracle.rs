//! The parser against `regex-syntax`, the parser of the Rust regex crate.

use regex_lens::ast::{Ast, AstKind, Span};
use regex_lens::charset::CharSet;
use regex_lens::error::ErrorKind;
use regex_lens::look::Look;
use regex_lens::parser::{parse, Flags, Parsed};
use regex_lens::testkit::{pattern_of, random_ast, Rng};
use regex_syntax::hir;

/// Pieces that random patterns are glued from, heavy on syntax.
const PIECES: &[&str] = &[
    "a",
    "b",
    "k",
    "S",
    "é",
    "ß",
    "0",
    "5",
    " ",
    "\n",
    "\u{a0}",
    ",",
    ":",
    "=",
    "!",
    "<",
    ">",
    "P",
    "-",
    "_",
    "#",
    "&",
    "~",
    "^",
    "$",
    ".",
    "|",
    "*",
    "+",
    "?",
    "{",
    "}",
    "[",
    "]",
    "(",
    ")",
    "\\",
    "\\",
    "(",
    ")",
    "[",
    "]",
    "-",
    "?",
    "{2}",
    "{2,}",
    "{1,3}",
    "{ 2 , 3 }",
    "{,3}",
    "{3,2}",
    "{4294967295}",
    "{4294967296}",
    "(?",
    "(?:",
    "(?i)",
    "(?-i:",
    "(?s-m:",
    "(?mU)",
    "(?i-s",
    "(?<",
    "(?P<",
    "(?<n>",
    "(?<é_1>",
    "(?P<n[0].x>",
    "&&",
    "--",
    "~~",
    "[^",
    "[[",
    "]]",
    "[:alpha:]",
    "[:^digit:]",
    "[:lower:]",
    "[:",
    ":]",
    r"\d",
    r"\D",
    r"\w",
    r"\W",
    r"\s",
    r"\S",
    r"\n",
    r"\a",
    r"\x",
    r"\x6",
    r"\x4b",
    r"\x{",
    r"\x{212A}",
    r"\u017f",
    r"\U0000004b",
    r"\u{D800}",
    r"\A",
    r"\z",
    r"\b",
    r"\B",
    r"\<",
    r"\>",
    r"\b{start}",
    r"\b{end}",
    r"\b{",
    r"\-",
    r"\]",
    r"\\",
    r"\.",
    r"\&",
    r"\ ",
    r"\e",
    r"\Z",
];

fn random_flags(rng: &mut Rng) -> Flags {
    let mut flag = || rng.chance(20);
    Flags {
        ignore_case: flag(),
        multi_line: flag(),
        dot_all: flag(),
        swap_greed: flag(),
    }
}

/// What the regex crate makes of a pattern. Its own depth limit is out of the
/// way, so that only this parser's limit counts.
fn judge(pattern: &str, flags: Flags) -> Result<hir::Hir, String> {
    regex_syntax::ParserBuilder::new()
        .case_insensitive(flags.ignore_case)
        .multi_line(flags.multi_line)
        .dot_matches_new_line(flags.dot_all)
        .swap_greed(flags.swap_greed)
        .nest_limit(10_000)
        .build()
        .parse(pattern)
        .map_err(|error| error.to_string())
}

/// Rebuilds a tree with the regex crate's own constructors. They simplify, and
/// its parser goes through the same ones, so equal meaning gives equal trees.
fn to_hir(ast: &Ast, names: &[Option<String>]) -> hir::Hir {
    let all = |items: &[Ast]| items.iter().map(|item| to_hir(item, names)).collect();
    match &ast.kind {
        AstKind::Empty => hir::Hir::empty(),
        AstKind::Set(set) => {
            let ranges = set.ranges().iter();
            let ranges = ranges.map(|&(lo, hi)| hir::ClassUnicodeRange::new(lo, hi));
            hir::Hir::class(hir::Class::Unicode(hir::ClassUnicode::new(ranges)))
        }
        AstKind::Look(look) => hir::Hir::look(match look {
            Look::TextStart => hir::Look::Start,
            Look::TextEnd => hir::Look::End,
            Look::LineStart => hir::Look::StartLF,
            Look::LineEnd => hir::Look::EndLF,
            Look::WordBoundary => hir::Look::WordUnicode,
            Look::NotWordBoundary => hir::Look::WordUnicodeNegate,
            Look::WordStart => hir::Look::WordStartUnicode,
            Look::WordEnd => hir::Look::WordEndUnicode,
        }),
        AstKind::Repeat {
            node,
            min,
            max,
            greedy,
        } => hir::Hir::repetition(hir::Repetition {
            min: *min,
            max: *max,
            greedy: *greedy,
            sub: Box::new(to_hir(node, names)),
        }),
        AstKind::Group { node, index } => hir::Hir::capture(hir::Capture {
            index: *index,
            name: names[*index as usize].as_deref().map(Into::into),
            sub: Box::new(to_hir(node, names)),
        }),
        AstKind::Concat(items) => hir::Hir::concat(all(items)),
        AstKind::Alternate(items) => hir::Hir::alternation(all(items)),
    }
}

/// Every span is a piece of the pattern and lies within its parent's.
fn check_spans(ast: &Ast, within: Span, pattern: &str) {
    let Span { start, end } = ast.span;
    assert!(within.start <= start && end <= within.end, "{pattern:?}");
    assert!(pattern.get(start..end).is_some(), "{pattern:?}");
    match &ast.kind {
        AstKind::Repeat { node, .. } | AstKind::Group { node, .. } => {
            check_spans(node, ast.span, pattern);
        }
        AstKind::Concat(items) | AstKind::Alternate(items) => {
            assert!(items.len() >= 2, "{pattern:?}");
            for item in items {
                check_spans(item, ast.span, pattern);
            }
            for pair in items.windows(2) {
                assert!(pair[0].span.end <= pair[1].span.start, "{pattern:?}");
            }
        }
        AstKind::Empty | AstKind::Set(_) | AstKind::Look(_) => {}
    }
}

#[derive(Debug, Default)]
struct Tally {
    accepted: usize,
    refused: usize,
    skipped: usize,
}

impl Tally {
    /// Compares one pattern. Both must refuse it, or read it the same way.
    fn compare(&mut self, pattern: &str, flags: Flags) {
        let ours = parse(pattern, flags);
        if let Err(error) = &ours {
            let Span { start, end } = error.span;
            assert!(start < end, "{pattern:?}: {error}");
            assert!(pattern.get(start..end).is_some(), "{pattern:?}: {error}");
            if error.kind != ErrorKind::Syntax {
                self.skipped += 1;
                return;
            }
        }
        match (ours, judge(pattern, flags)) {
            (Ok(Parsed { ast, names }), Ok(want)) => {
                check_spans(&ast, Span::new(0, pattern.len()), pattern);
                assert_eq!(to_hir(&ast, &names), want, "{pattern:?} {flags:?}");
                self.accepted += 1;
            }
            (Err(_), Err(_)) => self.refused += 1,
            (Ok(Parsed { ast, .. }), Err(error)) => {
                panic!("{pattern:?} {flags:?}\nread as {ast}, but {error}")
            }
            (Err(error), Ok(_)) => panic!("{pattern:?} {flags:?}\nis valid, but {error}"),
        }
    }
}

#[test]
fn random_pieces_read_the_same() {
    let mut rng = Rng::new(1);
    let mut tally = Tally::default();
    for _ in 0..400_000 {
        let pieces = 1 + rng.below(8);
        let pattern: String = (0..pieces).map(|_| *rng.pick(PIECES)).collect();
        tally.compare(&pattern, random_flags(&mut rng));
    }
    println!("random pieces: {tally:?}");
    assert!(tally.accepted > 50_000 && tally.refused > 50_000);
}

/// Deletes, doubles or replaces a few characters of `pattern`.
fn mutate(rng: &mut Rng, pattern: &str) -> String {
    let mut parts: Vec<String> = pattern.chars().map(String::from).collect();
    for _ in 0..rng.below(4) {
        let at = rng.below(parts.len() + 1);
        match rng.below(3) {
            0 if at < parts.len() => drop(parts.remove(at)),
            1 if at < parts.len() => parts[at] = parts[at].repeat(2),
            _ => parts.insert(at, rng.pick(PIECES).to_string()),
        }
    }
    parts.concat()
}

#[test]
fn damaged_patterns_read_the_same() {
    const SEEDS: &[&str] = &[
        r"(?<year>\d{4})-(?<month>\d\d)",
        r"(?i:straße|K+?)(?-i)\b{start}k{2,3}?",
        r"[a-z&&[^aeiou]--[x-z]]*|[]\-a-]",
        r"(?m)^\s*(#.*)?$",
        r"\x{212A}\u00e9\U0001F600|\x41",
        r"((a|b)*?c{ 2 , 5 }|(?U:x+))+",
        r"[[:alpha:][:^digit:]_~~\w]",
        r"(?s-m:.(?i).)[^\W\d_]",
    ];
    let mut rng = Rng::new(2);
    let mut tally = Tally::default();
    for i in 0..200_000 {
        let pattern = if i % 2 == 0 {
            rng.pick(SEEDS).to_string()
        } else {
            pattern_of(&random_ast(&mut rng, 3).0)
        };
        let pattern = mutate(&mut rng, &pattern);
        tally.compare(&pattern, random_flags(&mut rng));
    }
    println!("damaged patterns: {tally:?}");
    assert!(tally.accepted > 50_000 && tally.refused > 50_000);
}

fn random_class(rng: &mut Rng, depth: usize) -> String {
    let mut class = String::from(if rng.chance(30) { "[^" } else { "[" });
    for _ in 0..1 + rng.below(5) {
        match rng.below(12) {
            0..=1 if depth > 0 => class += &random_class(rng, depth - 1),
            2 => class += rng.pick(&["&&", "--", "~~"]),
            3 => class += rng.pick(&[r"\d", r"\D", r"\s", r"\S", r"\w", r"\W"]),
            4 => {
                let name = rng.pick(&[
                    "alnum", "alpha", "ascii", "blank", "cntrl", "digit", "graph", "lower",
                    "print", "punct", "space", "upper", "word", "xdigit",
                ]);
                let caret = if rng.chance(40) { "^" } else { "" };
                class += &format!("[:{caret}{name}:]");
            }
            5..=7 => {
                let ends = [
                    "!", "-", "0", "A", "K", "Z", "a", "k", "s", "z", "é", "ſ", "Σ", "K",
                ];
                class += rng.pick(&ends);
                class += "-";
                class += rng.pick(&ends);
            }
            _ => {
                class += rng.pick(&[
                    "a", "k", "S", "ß", "σ", "-", "^", "&", ":", r"\]", r"\x{1c5}",
                ])
            }
        }
    }
    class + "]"
}

#[test]
fn random_classes_hold_the_same_characters() {
    let mut rng = Rng::new(3);
    let mut tally = Tally::default();
    let mut distinct = std::collections::HashSet::new();
    for _ in 0..25_000 {
        let class = random_class(&mut rng, 3);
        let flags = Flags {
            ignore_case: rng.chance(50),
            ..Flags::default()
        };
        tally.compare(&class, flags);
        if let Ok(parsed) = parse(&class, flags) {
            if let AstKind::Set(set) = parsed.ast.kind {
                distinct.insert(set);
            }
        }
    }
    println!("random classes: {tally:?}, {} sets", distinct.len());
    assert!(tally.accepted > 10_000 && distinct.len() > 3_000);
}

/// `\w` and friends are never folded, which is right only if folding them
/// would add nothing.
#[test]
fn escaped_sets_are_closed_under_folding() {
    for escape in [r"\d", r"\D", r"\s", r"\S", r"\w", r"\W"] {
        let Ok(AstKind::Set(set)) = parse(escape, Flags::default()).map(|p| p.ast.kind) else {
            panic!("{escape} is a set")
        };
        assert_eq!(regex_lens::unicode::fold_case(&set), set, "{escape}");
    }
}

/// Every character on its own, escaped, and in each part of a group name.
#[test]
fn single_characters_read_the_same() {
    let mut tally = Tally::default();
    for c in '\0'..=char::MAX {
        for pattern in [
            c.to_string(),
            format!("\\{c}"),
            format!("(?<{c}>)"),
            format!("(?<a{c}b>)"),
        ] {
            tally.compare(&pattern, Flags::default());
        }
    }
    println!("single characters: {tally:?}");
}

#[test]
fn random_text_never_panics() {
    let mut rng = Rng::new(4);
    let mut accepted = 0;
    for _ in 0..200_000 {
        let len = rng.below(24);
        let pattern: String = (0..len)
            .map(|_| match rng.below(3) {
                0 => char::from_u32(rng.below(0x11_0000) as u32).unwrap_or('\u{FFFD}'),
                1 => rng.below(128) as u8 as char,
                _ => *rng.pick(&['(', '[', '\\', '?', '{', '-', '&', ':', ']', ')']),
            })
            .collect();
        accepted += parse(&pattern, random_flags(&mut rng)).is_ok() as usize;
    }
    println!("random text: {accepted} of 200000 accepted");
}

/// Any mix of nesting is safe on a thread with a small stack.
#[test]
fn deep_nesting_is_refused_before_the_stack_runs_out() {
    let nested = |open: &str, close: &str, n: usize| open.repeat(n) + "a" + &close.repeat(n);
    let check = move || {
        for (open, close) in [
            ("(", ")"),
            ("(?:b|", ")"),
            ("(?i:", ")*"),
            ("[", "]"),
            ("[^b&&", "]"),
            ("", "*"),
            ("", "{2}?"),
        ] {
            for n in [251, 1_000, 200_000] {
                let error = parse(&nested(open, close, n), Flags::default()).unwrap_err();
                assert_eq!(error.kind, ErrorKind::TooBig, "{open} {close} {n}");
            }
            assert!(parse(&nested(open, close, 125), Flags::default()).is_ok());
        }
        for (open, close) in [("(", ")"), ("(?:", ")"), ("[", "]"), ("", "+")] {
            assert!(parse(&nested(open, close, 250), Flags::default()).is_ok());
        }
    };
    let small = std::thread::Builder::new().stack_size(512 * 1024);
    small.spawn(check).unwrap().join().unwrap();
}

/// Long patterns take time in proportion to their length.
#[test]
fn long_patterns_are_quick() {
    let names: String = (0..50_000).map(|i| format!("(?<n{i}>)")).collect();
    let clock = std::time::Instant::now();
    for pattern in [
        names,
        "(?i)k|".repeat(100_000),
        "[[:alph:]]".repeat(100_000),
        "[a&&".to_string() + &"b--".repeat(200_000) + "]",
    ] {
        parse(&pattern, Flags::default()).unwrap();
    }
    assert!(clock.elapsed().as_secs() < 5, "{:?}", clock.elapsed());
}

#[test]
fn folding_happens_before_negation() {
    let set = |pattern: &str| match parse(pattern, Flags::default()).unwrap().ast.kind {
        AstKind::Set(set) => set,
        other => panic!("{pattern}: {other:?}"),
    };
    let k = CharSet::new([('K', 'K'), ('k', 'k'), ('\u{212A}', '\u{212A}')]);
    assert_eq!(set("(?i)[^k]"), k.negate());
    assert_eq!(set("(?i)[k--K]"), CharSet::empty());
    assert_eq!(set("(?i)[^[^k]]"), k);
}
