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
    // No length is known for a pattern with a branch that can't match.
    hir.properties().minimum_len().unwrap_or(0) == 0 && has_long_character(text)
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

/// Whether the regex crate may take a stray continuation byte for the end of
/// the character before it: it finds `\b` at the end of `a\x80`, as if the text
/// stopped at `a`. regex-lens treats the byte as no character at all.
pub fn may_misread_boundary(hir: &Hir, text: &[u8]) -> bool {
    hir.properties().look_set().contains_word() && has_stray_continuation(text)
}

fn has_stray_continuation(text: &[u8]) -> bool {
    let (mut at, mut after_char) = (0, false);
    while at < text.len() {
        let (symbol, len) = decode(text, at);
        if after_char && symbol == Symbol::Invalid && text[at] & 0xC0 == 0x80 {
            return true;
        }
        after_char = matches!(symbol, Symbol::Char(_));
        at += len;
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
        assert!(may_split_characters(&hir("|[a&&b]"), b"\xFF\xC3\xA9"));
        assert!(!may_split_characters(&hir("a+"), b"\xFF\xC3\xA9"));
        assert!(!may_split_characters(&hir("a*"), b"\xFFa\xC3"));
    }

    #[test]
    fn only_word_assertions_beside_stray_bytes_are_set_aside() {
        let hir = |p| read(p, Flags::default()).unwrap();
        assert!(may_misread_boundary(&hir(r"\b"), b"a\x80"));
        assert!(!may_misread_boundary(&hir("a"), b"a\x80"));
        assert!(!may_misread_boundary(&hir(r"\b"), b"a\xFF \xE2\x82"));
    }
}
