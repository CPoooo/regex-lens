//! Sets of characters, kept as sorted, non-touching, inclusive ranges.

use std::fmt;
use std::sync::Arc;

const SURROGATE_LO: u32 = 0xD800;
const SURROGATE_HI: u32 = 0xDFFF;

/// A set of Unicode scalar values. Clones share their ranges, since `\w{1000}`
/// puts the same 796 of them in a thousand states.
#[derive(Clone, PartialEq, Eq, Hash, Default)]
pub struct CharSet {
    ranges: Arc<[(char, char)]>,
}

/// The scalar value after `c`, stepping over the surrogate gap.
pub fn next_char(c: char) -> Option<char> {
    match c as u32 + 1 {
        SURROGATE_LO => char::from_u32(SURROGATE_HI + 1),
        n => char::from_u32(n),
    }
}

/// The scalar value before `c`, stepping over the surrogate gap.
pub fn prev_char(c: char) -> Option<char> {
    match (c as u32).checked_sub(1)? {
        SURROGATE_HI => char::from_u32(SURROGATE_LO - 1),
        n => char::from_u32(n),
    }
}

impl CharSet {
    /// Builds a set from inclusive ranges in any order. A range whose ends are
    /// reversed is empty.
    pub fn new(ranges: impl IntoIterator<Item = (char, char)>) -> CharSet {
        let mut sorted: Vec<(char, char)> =
            ranges.into_iter().filter(|(lo, hi)| lo <= hi).collect();
        sorted.sort_unstable();
        let mut out: Vec<(char, char)> = Vec::with_capacity(sorted.len());
        for (lo, hi) in sorted {
            match out.last_mut() {
                Some(last) if next_char(last.1).is_none_or(|n| lo <= n) => {
                    last.1 = last.1.max(hi);
                }
                _ => out.push((lo, hi)),
            }
        }
        CharSet { ranges: out.into() }
    }

    pub fn empty() -> CharSet {
        CharSet::default()
    }

    /// Every scalar value.
    pub fn all() -> CharSet {
        CharSet::new([('\0', char::MAX)])
    }

    pub fn single(c: char) -> CharSet {
        CharSet::new([(c, c)])
    }

    /// Ranges from a table of scalar values.
    pub fn from_table(table: &[(u32, u32)]) -> CharSet {
        let ch = |n| char::from_u32(n).expect("table holds scalar values");
        CharSet::new(table.iter().map(|&(lo, hi)| (ch(lo), ch(hi))))
    }

    /// The ranges, sorted, inclusive at both ends, with a gap between each.
    pub fn ranges(&self) -> &[(char, char)] {
        &self.ranges
    }

    pub fn is_empty(&self) -> bool {
        self.ranges.is_empty()
    }

    pub fn contains(&self, c: char) -> bool {
        let at = self.ranges.partition_point(|&(_, hi)| hi < c);
        self.ranges.get(at).is_some_and(|&(lo, _)| lo <= c)
    }

    /// The only member, if there is exactly one.
    pub fn as_single(&self) -> Option<char> {
        match self.ranges[..] {
            [(lo, hi)] if lo == hi => Some(lo),
            _ => None,
        }
    }

    pub fn negate(&self) -> CharSet {
        let mut out = Vec::with_capacity(self.ranges.len() + 1);
        let mut from = Some('\0');
        for &(lo, hi) in self.ranges.iter() {
            if let (Some(a), Some(b)) = (from, prev_char(lo)) {
                if a <= b {
                    out.push((a, b));
                }
            }
            from = next_char(hi);
        }
        if let Some(a) = from {
            out.push((a, char::MAX));
        }
        CharSet::new(out)
    }

    pub fn union(&self, other: &CharSet) -> CharSet {
        CharSet::new(self.ranges.iter().chain(other.ranges.iter()).copied())
    }

    pub fn intersect(&self, other: &CharSet) -> CharSet {
        let (a, b) = (&self.ranges, &other.ranges);
        let (mut i, mut j) = (0, 0);
        let mut out = Vec::new();
        while i < a.len() && j < b.len() {
            out.push((a[i].0.max(b[j].0), a[i].1.min(b[j].1)));
            if a[i].1 < b[j].1 {
                i += 1;
            } else {
                j += 1;
            }
        }
        CharSet::new(out)
    }

    pub fn difference(&self, other: &CharSet) -> CharSet {
        self.intersect(&other.negate())
    }

    pub fn symmetric_difference(&self, other: &CharSet) -> CharSet {
        self.union(other).difference(&self.intersect(other))
    }
}

/// Writes one character the way it can appear inside `[...]` or on its own.
pub fn write_char(f: &mut impl fmt::Write, c: char) -> fmt::Result {
    match c {
        '\n' => f.write_str("\\n"),
        '\r' => f.write_str("\\r"),
        '\t' => f.write_str("\\t"),
        ' ' => f.write_str("\\x20"),
        '!'..='~' if c.is_ascii_alphanumeric() || "_,;:!%@=\"'/`<>".contains(c) => f.write_char(c),
        '!'..='~' => write!(f, "\\{c}"),
        _ if c.is_alphanumeric() => f.write_char(c),
        _ => write!(f, "\\u{{{:x}}}", c as u32),
    }
}

/// Prints as a pattern: `a`, `[a-z0-9]`, `.` or `[^\n]` style classes.
impl fmt::Display for CharSet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(c) = self.as_single() {
            return write_char(f, c);
        }
        let negated = self.negate();
        if self.is_empty() {
            return f.write_str("[^\\u{0}-\\u{10ffff}]");
        }
        // The shorter spelling reads better: [^\n] over [\u{0}-\t\u{b}-\u{10ffff}].
        let (caret, ranges) = if self.contains(char::MAX) && !negated.is_empty() {
            ("^", &negated.ranges)
        } else {
            ("", &self.ranges)
        };
        write!(f, "[{caret}")?;
        for &(lo, hi) in ranges.iter() {
            write_char(f, lo)?;
            if lo != hi {
                if next_char(lo) != Some(hi) {
                    f.write_str("-")?;
                }
                write_char(f, hi)?;
            }
        }
        f.write_str("]")
    }
}

impl fmt::Debug for CharSet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn touching_ranges_merge() {
        let s = CharSet::new([('d', 'f'), ('a', 'c'), ('e', 'z')]);
        assert_eq!(s.ranges(), [('a', 'z')]);
        let gap = CharSet::new([('\u{D7FF}', '\u{D7FF}'), ('\u{E000}', '\u{E000}')]);
        assert_eq!(gap.ranges().len(), 1);
    }

    #[test]
    fn set_algebra_matches_membership() {
        let mut rng = crate::testkit::Rng::new(7);
        for _ in 0..2000 {
            let mut make = || {
                CharSet::new((0..rng.below(5)).map(|_| {
                    let a = b'a' + rng.below(12) as u8;
                    (a as char, (a + rng.below(4) as u8) as char)
                }))
            };
            let (a, b) = (make(), make());
            for c in 'a'..='q' {
                let (x, y) = (a.contains(c), b.contains(c));
                assert_eq!(a.negate().contains(c), !x);
                assert_eq!(a.union(&b).contains(c), x || y);
                assert_eq!(a.intersect(&b).contains(c), x && y);
                assert_eq!(a.difference(&b).contains(c), x && !y);
                assert_eq!(a.symmetric_difference(&b).contains(c), x != y);
            }
            assert_eq!(a.negate().negate(), a);
        }
        assert_eq!(CharSet::all().negate(), CharSet::empty());
    }
}
