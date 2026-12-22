//! The four Unicode facts the engine needs: what counts as a digit, a space
//! and a word character, and which characters are equal when case is ignored.

mod tables;

use crate::charset::CharSet;

/// `\d`: general category Nd.
pub fn digit() -> CharSet {
    CharSet::from_table(&tables::DIGIT)
}

/// `\s`: the White_Space property.
pub fn space() -> CharSet {
    CharSet::from_table(&tables::SPACE)
}

/// `\w`: the word characters of UTS #18.
pub fn word() -> CharSet {
    CharSet::from_table(&tables::WORD)
}

/// Adds every character that equals a member of `set` under simple case
/// folding.
pub fn fold_case(set: &CharSet) -> CharSet {
    let ring = &tables::CASE_RING;
    let mut out: Vec<(char, char)> = set.ranges().to_vec();
    for &(lo, hi) in set.ranges() {
        let first = ring.partition_point(|&(c, _)| c < lo as u32);
        for &(c, mut other) in ring[first..].iter().take_while(|e| e.0 <= hi as u32) {
            while other != c {
                let ch = char::from_u32(other).expect("table holds scalar values");
                out.push((ch, ch));
                let at = ring.partition_point(|&(x, _)| x < other);
                other = ring[at].1;
            }
        }
    }
    CharSet::new(out)
}
