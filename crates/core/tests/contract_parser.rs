//! What the parser must do.

use regex_lens::error::ErrorKind;
use regex_lens::parser::{parse, Flags};
use regex_lens::testkit::{pattern_of, random_ast, Rng};

fn shape(pattern: &str) -> String {
    parse(pattern, Flags::default()).unwrap().ast.to_string()
}

#[test]
fn shapes() {
    for (pattern, want) in [
        ("", "empty"),
        ("a", "a"),
        ("abc", "(cat a b c)"),
        ("a|b|", "(alt a b empty)"),
        ("ab*|c+?", "(alt (cat a (star b)) (plus? c))"),
        ("a??", "(opt? a)"),
        ("a{2}", "(repeat 2..2 a)"),
        ("a{2,}", "(repeat 2.. a)"),
        ("a{2,5}?", "(repeat? 2..5 a)"),
        (
            "(a)(?:b)(c(d))",
            "(cat (group 1 a) b (group 2 (cat c (group 3 d))))",
        ),
        ("a.", r"(cat a [^\n])"),
        ("(?s).", r"[^\u{0}-\u{10ffff}]"),
        (r"^a$", r"(cat \A a \z)"),
        (r"(?m)^a$", r"(cat (?m:^) a (?m:$))"),
        (r"\Aa\z\b\B", r"(cat \A a \z \b \B)"),
        (r"[a-cx-z]", "[a-cx-z]"),
        (r"[^a-c]", "[^a-c]"),
        (r"[\]\-a]", r"[\-\]a]"),
        (r"\x41\u{e9}\n", r"(cat A é \n)"),
        (r"(?i)k", "[Kk\u{212A}]"),
        (r"(?i:a)b", "(cat [Aa] b)"),
        (r"(?U)a*a*?", "(cat (star? a) (star a))"),
        (r"[a-z&&[^aeiou]]", "[b-df-hj-np-tv-z]"),
    ] {
        // Every character prints as the complement of nothing.
        let want = if pattern == "(?s)." {
            regex_lens::charset::CharSet::all().to_string()
        } else {
            want.to_string()
        };
        assert_eq!(shape(pattern), want, "{pattern:?}");
    }
}

#[test]
fn names_and_spans() {
    let parsed = parse("x(?<year>a|b)(c)(?P<day>d)", Flags::default()).unwrap();
    let names: Vec<_> = parsed.names.iter().map(|n| n.as_deref()).collect();
    assert_eq!(names, [None, Some("year"), None, Some("day")]);
    assert_eq!((parsed.ast.span.start, parsed.ast.span.end), (0, 26));
    let regex_lens::ast::AstKind::Concat(items) = parsed.ast.kind else {
        panic!()
    };
    assert_eq!((items[1].span.start, items[1].span.end), (1, 13));
}

#[test]
fn refusals_point_at_the_fault() {
    use ErrorKind::*;
    for (pattern, kind, at) in [
        ("a(b", Syntax, (1, 2)),
        ("a)b", Syntax, (1, 2)),
        ("*a", Syntax, (0, 1)),
        ("[a", Syntax, (0, 1)),
        ("[z-a]", Syntax, (1, 4)),
        (r"a\", Syntax, (1, 2)),
        ("a{3,2}", Syntax, (1, 6)),
        (r"(a)\1", Unsupported, (3, 5)),
        ("a(?=b)", Unsupported, (1, 4)),
        ("a(?!b)", Unsupported, (1, 4)),
        ("(?<=a)b", Unsupported, (0, 4)),
        (r"\p{Greek}", Unsupported, (0, 9)),
        ("(?x)a b", Unsupported, (2, 3)),
    ] {
        let err = parse(pattern, Flags::default()).unwrap_err();
        assert_eq!(
            (err.kind, (err.span.start, err.span.end)),
            (kind, at),
            "{pattern:?} {err}"
        );
    }
    let deep = "(".repeat(100_000) + &")".repeat(100_000);
    assert_eq!(parse(&deep, Flags::default()).unwrap_err().kind, TooBig);
}

/// Spelling a tree and parsing it back gives a tree that is spelled the same.
#[test]
fn printed_trees_parse_back() {
    let mut rng = Rng::new(11);
    for _ in 0..20_000 {
        let (ast, groups) = random_ast(&mut rng, 4);
        let pattern = pattern_of(&ast);
        let parsed = parse(&pattern, Flags::default()).unwrap_or_else(|e| panic!("{pattern}: {e}"));
        assert_eq!(parsed.names.len(), groups);
        assert_eq!(pattern_of(&parsed.ast), pattern);
    }
}
