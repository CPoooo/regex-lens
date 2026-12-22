//! Every scalar value, against the tables of the Rust regex crate.

use regex_lens::{charset::CharSet, unicode};
use regex_syntax::hir::{Class, HirKind};

fn theirs(pattern: &str) -> CharSet {
    match regex_syntax::parse(pattern).unwrap().kind() {
        HirKind::Class(Class::Unicode(c)) => CharSet::new(c.iter().map(|r| (r.start(), r.end()))),
        other => panic!("{other:?}"),
    }
}

#[test]
fn perl_classes_are_identical() {
    assert_eq!(unicode::digit(), theirs(r"\d"));
    assert_eq!(unicode::space(), theirs(r"\s"));
    assert_eq!(unicode::word(), theirs(r"\w"));
}

#[test]
fn case_folding_is_identical_for_every_character() {
    let mut folded = 0;
    for c in '\0'..=char::MAX {
        let ours = unicode::fold_case(&CharSet::single(c));
        let mut class =
            regex_syntax::hir::ClassUnicode::new([regex_syntax::hir::ClassUnicodeRange::new(c, c)]);
        class.case_fold_simple();
        let theirs = CharSet::new(class.iter().map(|r| (r.start(), r.end())));
        assert_eq!(ours, theirs, "{c:?}");
        folded += (ours != CharSet::single(c)) as usize;
    }
    assert_eq!(folded, 2938);
}
