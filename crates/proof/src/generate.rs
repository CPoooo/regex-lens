//! Random patterns, and texts that nearly match them.

use regex_lens::testkit::{pattern_of, random_ast, random_text, Rng};
use regex_lens::Flags;
use regex_syntax::hir::{Class, ClassUnicode, Hir, HirKind};

/// How a random pattern was made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// A random tree, spelled out in full.
    Tree,
    /// Written by a small grammar that uses the whole syntax.
    Written,
    /// A written pattern with a few pieces added, dropped or swapped. Many are
    /// just barely not valid.
    Damaged,
    /// Pieces of syntax in any order. Few are valid.
    Soup,
}

impl Source {
    pub const ALL: [Source; 4] = [Source::Tree, Source::Written, Source::Damaged, Source::Soup];

    pub fn name(self) -> &'static str {
        match self {
            Source::Tree => "random trees",
            Source::Written => "written by a grammar",
            Source::Damaged => "written, then damaged",
            Source::Soup => "syntax soup",
        }
    }
}

/// Characters that patterns and texts share. Among them are the odd ones out of
/// case folding, such as `ſ` and the Kelvin sign `K`, and digits, word
/// characters and spaces outside ASCII.
const CHARS: [char; 32] = [
    'a', 'a', 'a', 'b', 'b', 'c', 'z', 'A', 'B', 'k', 'K', '\u{212A}', 's', 'S', 'ſ', 'é', 'É',
    'ß', 'σ', 'ς', 'Σ', '0', '7', '٣', '_', '-', ' ', '\u{A0}', '\n', '\r', '☃', '😀',
];

const PERL: [&str; 6] = [r"\d", r"\D", r"\w", r"\W", r"\s", r"\S"];

const POSIX: [&str; 14] = [
    "alnum", "alpha", "ascii", "blank", "cntrl", "digit", "graph", "lower", "print", "punct",
    "space", "upper", "word", "xdigit",
];

const LOOKS: [&str; 14] = [
    "^",
    "^",
    "$",
    "$",
    r"\b",
    r"\b",
    r"\b",
    r"\B",
    r"\A",
    r"\z",
    r"\<",
    r"\>",
    r"\b{start}",
    r"\b{end}",
];

const COUNTS: [&str; 16] = [
    "*", "*", "*", "+", "+", "+", "?", "?", "{2}", "{0,2}", "{1,3}", "{2,}", "{0}", "{1}", "{0,}",
    "{3,4}",
];

/// What soup is made of, along with [`CHARS`]. The last row is syntax that
/// other engines have and regex-lens says it doesn't.
const PIECES: [&str; 62] = [
    "(",
    "(",
    ")",
    ")",
    ")",
    "(?:",
    "(?",
    "(?i)",
    "(?i:",
    "(?m)",
    "(?s-m:",
    "(?U)",
    "(?-i)",
    "(?<n>",
    "(?P<n>",
    "(?<é1>",
    "(?<1>",
    "(?-)", //
    "[",
    "[",
    "[^",
    "]",
    "]",
    "]",
    "-",
    "&&",
    "--",
    "~~",
    "[:alpha:]",
    "[:^space:]",
    "[:nope:]",
    "|",
    "|",
    "*",
    "+",
    "?",
    "??",
    "{2}",
    "{1,2}",
    "{2,1}",
    "{",
    "}",
    "{,2}",
    "{ 1 , 2 }",
    ",",
    r"\",
    r"\",
    ".",
    ".",
    "^",
    "$",
    r"\x41",
    r"\x{e9}",
    r"\x{110000}",
    r"\u{73}",
    r"\u00E9",
    r"\q", //
    r"\pL",
    r"\p{Greek}",
    r"\1",
    "(?=a)",
    "(?x)",
];

pub fn pattern(rng: &mut Rng, source: Source) -> (String, Flags) {
    let pattern = match source {
        Source::Tree => pattern_of(&random_ast(rng, 4).0),
        Source::Written => Writer::write(rng),
        Source::Damaged => {
            let written = Writer::write(rng);
            damage(rng, &written)
        }
        Source::Soup => (0..1 + rng.below(9)).map(|_| piece(rng)).collect(),
    };
    let flags = Flags {
        ignore_case: rng.chance(20),
        multi_line: rng.chance(15),
        dot_all: rng.chance(15),
        swap_greed: rng.chance(10),
    };
    (pattern, flags)
}

fn piece(rng: &mut Rng) -> String {
    match rng.below(10) {
        0..=4 => rng.pick(&PIECES).to_string(),
        5 => rng.pick(&PERL).to_string(),
        6 => rng.pick(&LOOKS).to_string(),
        _ => rng.pick(&CHARS).to_string(),
    }
}

fn damage(rng: &mut Rng, pattern: &str) -> String {
    let mut chars: Vec<char> = pattern.chars().collect();
    for _ in 0..1 + rng.below(3) {
        let at = rng.below(chars.len() + 1);
        let gone = rng.below(3).min(chars.len() - at);
        let new = if rng.chance(60) {
            piece(rng)
        } else {
            String::new()
        };
        chars.splice(at..at + gone, new.chars());
    }
    chars.into_iter().collect()
}

/// Writes patterns that are nearly always valid.
struct Writer<'r> {
    rng: &'r mut Rng,
    out: String,
    names: usize,
}

impl Writer<'_> {
    fn write(rng: &mut Rng) -> String {
        let depth = 1 + rng.below(4);
        let mut writer = Writer {
            rng,
            out: String::new(),
            names: 0,
        };
        if writer.rng.chance(20) {
            let flags = writer.flags();
            writer.out += &format!("(?{flags})");
        }
        writer.choices(depth);
        writer.out
    }

    fn choices(&mut self, depth: usize) {
        self.sequence(depth);
        while self.rng.chance(25) {
            self.out.push('|');
            self.sequence(depth);
        }
    }

    fn sequence(&mut self, depth: usize) {
        for _ in 0..self.rng.below(5) {
            self.item(depth);
        }
    }

    fn item(&mut self, depth: usize) {
        match self.rng.below(if depth == 0 { 14 } else { 20 }) {
            0..=6 => self.literal(),
            7 => self.out.push('.'),
            8 => self.out += self.rng.pick(&PERL),
            9 | 10 => self.class(2),
            // Assertions stand alone: `^*` is valid but rarely what is meant.
            11 | 12 => return self.out += self.rng.pick(&LOOKS),
            13 if self.rng.chance(50) => {
                let flags = self.flags();
                return self.out += &format!("(?{flags})");
            }
            13 => self.out += r"\n?",
            _ => self.group(depth - 1),
        }
        if self.rng.chance(35) {
            self.out += self.rng.pick(&COUNTS);
            if self.rng.chance(30) {
                self.out.push('?');
            }
        }
    }

    fn group(&mut self, depth: usize) {
        let open = match self.rng.below(10) {
            0..=4 => "(".to_string(),
            5 | 6 => "(?:".to_string(),
            7 => format!("(?{}:", self.flags()),
            named => {
                self.names += 1;
                let p = if named == 8 { "P" } else { "" };
                format!("(?{p}<n{}>", self.names)
            }
        };
        self.out += &open;
        self.choices(depth);
        self.out.push(')');
    }

    /// One or two flags, on or off.
    fn flags(&mut self) -> String {
        let (a, b) = *self
            .rng
            .pick(&[('i', 'm'), ('i', 's'), ('s', 'U'), ('m', 'i')]);
        match self.rng.below(5) {
            0..=2 => a.to_string(),
            3 => format!("{a}-{b}"),
            _ => format!("-{a}"),
        }
    }

    fn literal(&mut self) {
        let c = *self.rng.pick(&CHARS);
        let code = u32::from(c);
        self.out += &match self.rng.below(12) {
            0 => format!(r"\x{{{code:x}}}"),
            1 if code < 0x100 => format!(r"\x{code:02X}"),
            2 if code < 0x1_0000 => format!(r"\u{code:04x}"),
            3 => format!(r"\U{code:08X}"),
            4 => self
                .rng
                .pick(&[r"\.", r"\*", r"\t", r"\-", r"\]"])
                .to_string(),
            _ => c.to_string(),
        };
    }

    fn class(&mut self, depth: usize) {
        self.out.push('[');
        if self.rng.chance(30) {
            self.out.push('^');
        }
        self.class_items(depth);
        while self.rng.chance(15) {
            self.out += self.rng.pick(&["&&", "&&", "--", "~~"]);
            self.class_items(depth);
        }
        self.out.push(']');
    }

    fn class_items(&mut self, depth: usize) {
        for _ in 0..1 + self.rng.below(3) {
            match self.rng.below(12) {
                0..=4 => self.class_char(),
                5..=7 => {
                    let ranges = ["a-c", "a-z", "A-Z", "0-9", "B-k", "à-ü", "Α-ω", "\u{0}- "];
                    self.out += self.rng.pick(&ranges);
                }
                8 => self.out += self.rng.pick(&PERL),
                9 => {
                    let not = if self.rng.chance(30) { "^" } else { "" };
                    let name = self.rng.pick(&POSIX);
                    self.out += &format!("[:{not}{name}:]");
                }
                _ if depth > 0 => self.class(depth - 1),
                _ => self.class_char(),
            }
        }
    }

    fn class_char(&mut self) {
        match *self.rng.pick(&CHARS) {
            '-' => self.out += r"\-",
            c => self.out.push(c),
        }
    }
}

/// How many texts [`texts`] returns.
pub const TEXTS: usize = 10;

/// Texts to try a pattern on. Most are built from strings it matches; the last
/// two are broken UTF-8.
pub fn texts(rng: &mut Rng, hir: Option<&Hir>) -> Vec<Vec<u8>> {
    let mut texts: Vec<Vec<u8>> = (0..TEXTS)
        .map(|i| match hir {
            Some(hir) if i % 5 != 4 => near_match(rng, hir, if i == 0 { 12 } else { 2 }),
            _ => random_text(rng, 10, false),
        })
        .collect();
    for text in &mut texts[TEXTS - 2..] {
        break_text(rng, text);
    }
    texts
}

/// Up to `pieces` strings the pattern matches, with other characters between
/// them and a few changed ones inside.
fn near_match(rng: &mut Rng, hir: &Hir, pieces: usize) -> Vec<u8> {
    let mut text = String::new();
    for _ in 0..1 + rng.below(pieces) {
        while rng.chance(35) {
            text.push(*rng.pick(&CHARS));
        }
        let mut piece = String::new();
        sample(rng, hir, &mut piece);
        text += &if rng.chance(50) {
            change(rng, &piece)
        } else {
            piece
        };
    }
    if rng.chance(35) {
        text.push(*rng.pick(&CHARS));
    }
    text.into_bytes()
}

/// Drops, doubles or replaces one character.
fn change(rng: &mut Rng, text: &str) -> String {
    let mut chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return String::new();
    }
    let at = rng.below(chars.len());
    match rng.below(4) {
        0 => {
            chars.remove(at);
        }
        1 => chars.insert(at, chars[at]),
        2 => chars[at] = *rng.pick(&CHARS),
        // One past the end of a range is where mistakes show.
        _ => chars[at] = char::from_u32(u32::from(chars[at]) + 1).unwrap_or('a'),
    }
    chars.into_iter().collect()
}

fn break_text(rng: &mut Rng, text: &mut Vec<u8>) {
    for _ in 0..1 + rng.below(3) {
        let at = rng.below(text.len() + 1);
        if rng.chance(30) && at < text.len() {
            text.remove(at);
        } else {
            text.insert(at, *rng.pick(&[0xFF, 0x80, 0xC3, 0xE2, 0xF0, 0xBF]));
        }
    }
}

/// Appends a string that `hir` matches, if its assertions happen to hold.
fn sample(rng: &mut Rng, hir: &Hir, out: &mut String) {
    const LONG_ENOUGH: usize = 200;
    if out.len() > LONG_ENOUGH {
        return;
    }
    match hir.kind() {
        HirKind::Empty | HirKind::Look(_) => {}
        HirKind::Literal(literal) => *out += &String::from_utf8_lossy(&literal.0),
        HirKind::Class(Class::Unicode(class)) => out.extend(member(rng, class)),
        HirKind::Class(Class::Bytes(_)) => {}
        HirKind::Capture(group) => sample(rng, &group.sub, out),
        HirKind::Concat(items) => items.iter().for_each(|item| sample(rng, item, out)),
        HirKind::Alternation(items) => {
            let item = rng.pick(items);
            sample(rng, item, out);
        }
        HirKind::Repetition(repeat) => {
            let spare = repeat.max.map_or(3, |max| (max - repeat.min).min(3));
            for _ in 0..repeat.min as usize + rng.below(spare as usize + 1) {
                sample(rng, &repeat.sub, out);
            }
        }
    }
}

/// A character of the class, preferring shared ones and the ends of ranges.
fn member(rng: &mut Rng, class: &ClassUnicode) -> Option<char> {
    let holds = |c: char| class.iter().any(|r| r.start() <= c && c <= r.end());
    for _ in 0..4 {
        let c = *rng.pick(&CHARS);
        if holds(c) {
            return Some(c);
        }
    }
    if class.ranges().is_empty() {
        return None;
    }
    let range = rng.pick(class.ranges());
    let (lo, hi) = (u32::from(range.start()), u32::from(range.end()));
    match rng.below(3) {
        0 => Some(range.start()),
        1 => Some(range.end()),
        _ => char::from_u32(lo + rng.below((hi - lo) as usize + 1) as u32),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::syntax;

    /// How many of 2,000 patterns from `source` are valid.
    fn valid(source: Source) -> usize {
        let mut rng = Rng::new(5);
        let ok = |_: &usize| {
            let (pattern, flags) = pattern(&mut rng, source);
            syntax::read(&pattern, flags).is_some()
        };
        (0..2000).filter(ok).count()
    }

    #[test]
    fn sources_differ_in_how_much_is_valid() {
        assert_eq!(valid(Source::Tree), 2000);
        assert!(valid(Source::Written) > 1900);
        let damaged = valid(Source::Damaged);
        assert!((500..1700).contains(&damaged), "{damaged}");
        let soup = valid(Source::Soup);
        assert!((200..1000).contains(&soup), "{soup}");
    }
}
