//! What a pattern means according to `regex-syntax`. Used to write texts that
//! nearly match it, never to judge an answer.

use regex_lens::alphabet::Symbol;
use regex_lens::input::decode;
use regex_lens::Flags;
use regex_syntax::hir::Hir;

/// The pattern as `regex-syntax` reads it, if it does.
pub fn read(pattern: &str, flags: Flags) -> Option<Hir> {
    regex_syntax::ParserBuilder::new()
        .case_insensitive(flags.ignore_case)
        .multi_line(flags.multi_line)
        .dot_matches_new_line(flags.dot_all)
        .swap_greed(flags.swap_greed)
        .build()
        .parse(pattern)
        .ok()
}

/// Whether the byte-oriented half of the regex crate may find an empty match
/// inside a character. It allows that and regex-lens doesn't, so such a pair
/// says nothing about either.
pub fn may_split_characters(hir: &Hir, text: &[u8]) -> bool {
    hir.properties().minimum_len() == Some(0) && has_long_character(text)
}

fn has_long_character(text: &[u8]) -> bool {
    let mut at = 0;
    while at < text.len() {
        match decode(text, at) {
            (Symbol::Char(_), len) if len > 1 => return true,
            (_, len) => at += len,
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_empty_matches_beside_long_characters_are_set_aside() {
        let hir = |p| read(p, Flags::default()).unwrap();
        assert!(may_split_characters(&hir("a*"), b"\xFF\xC3\xA9"));
        assert!(!may_split_characters(&hir("a+"), b"\xFF\xC3\xA9"));
        assert!(!may_split_characters(&hir("a*"), b"\xFFa\xC3"));
    }
}
