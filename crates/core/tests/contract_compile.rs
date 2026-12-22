//! What the compiler must do, judged by the Rust regex crate.

use regex_lens::ast::{Ast, AstKind, Span};
use regex_lens::charset::CharSet;
use regex_lens::compile::{compile, DEFAULT_STATE_LIMIT};
use regex_lens::error::ErrorKind;
use regex_lens::input::{Direction, Input};
use regex_lens::program::Inst;
use regex_lens::testkit::{
    pattern_of, random_ast, random_text, reference_all_ends, reference_captures, Rng,
};

/// A compiled tree, run by the slow matcher, captures what the regex crate
/// captures from the same pattern.
#[test]
fn forward_programs_mean_what_the_tree_means() {
    let mut rng = Rng::new(21);
    for _ in 0..4_000 {
        let (ast, groups) = random_ast(&mut rng, 4);
        let pattern = pattern_of(&ast);
        let theirs = regex::Regex::new(&pattern).unwrap();
        let program = compile(&ast, groups, Direction::Forward, DEFAULT_STATE_LIMIT).unwrap();
        for _ in 0..10 {
            let text = String::from_utf8(random_text(&mut rng, 8, false)).unwrap();
            let want = theirs.captures(&text).map(|c| {
                (0..c.len())
                    .flat_map(|i| [c.get(i).map(|m| m.start()), c.get(i).map(|m| m.end())])
                    .collect::<Vec<_>>()
            });
            let got = reference_captures(&program, &Input::new(text.as_bytes()));
            assert_eq!(got, want, "{pattern:?} on {text:?}\n{program}");
        }
    }
}

/// The reverse program matches `a..b` exactly when the forward one does.
#[test]
fn reverse_programs_match_the_same_spans() {
    let mut rng = Rng::new(22);
    for _ in 0..4_000 {
        let (ast, groups) = random_ast(&mut rng, 4);
        let forward = compile(&ast, groups, Direction::Forward, DEFAULT_STATE_LIMIT).unwrap();
        let reverse = compile(&ast, groups, Direction::Reverse, DEFAULT_STATE_LIMIT).unwrap();
        assert_eq!(reverse.start(), reverse.search_start());
        assert!(!reverse
            .insts()
            .iter()
            .any(|i| matches!(i, Inst::Save { .. })));
        let text = random_text(&mut rng, 8, true);
        let input = Input::new(&text);
        let mut stops = vec![0];
        while let Some((_, at)) = input.step(Direction::Forward, *stops.last().unwrap()) {
            stops.push(at);
        }
        let mut a: Vec<_> = stops
            .iter()
            .flat_map(|&s| {
                reference_all_ends(&forward, &input.span(s, text.len()))
                    .into_iter()
                    .map(move |e| (s, e))
            })
            .collect();
        let mut b: Vec<_> = stops
            .iter()
            .flat_map(|&e| {
                reference_all_ends(&reverse, &input.span(0, e))
                    .into_iter()
                    .map(move |s| (s, e))
            })
            .collect();
        a.sort_unstable();
        b.sort_unstable();
        assert_eq!(a, b, "{} on {text:?}\n{forward}{reverse}", pattern_of(&ast));
    }
}

fn node(kind: AstKind) -> Ast {
    Ast::new(kind, Span::default())
}

/// `((a{1000}){1000}){1000}` is refused quickly, without building it.
#[test]
fn huge_repetitions_are_refused() {
    let mut ast = node(AstKind::Set(CharSet::single('a')));
    for _ in 0..3 {
        ast = node(AstKind::Repeat {
            node: Box::new(ast),
            min: 1000,
            max: Some(1000),
            greedy: true,
        });
    }
    for dir in [Direction::Forward, Direction::Reverse] {
        let err = compile(&ast, 1, dir, DEFAULT_STATE_LIMIT).unwrap_err();
        assert_eq!(err.kind, ErrorKind::TooBig);
    }
}

/// Small patterns make small, readable machines: the page draws them.
#[test]
fn no_wasted_states() {
    let set = |c| node(AstKind::Set(CharSet::single(c)));
    let plus = node(AstKind::Repeat {
        node: Box::new(set('a')),
        min: 1,
        max: None,
        greedy: true,
    });
    let ast = node(AstKind::Concat(vec![plus, set('b')]));
    let program = compile(&ast, 1, Direction::Forward, 100).unwrap();
    // a, loop, b, match, and the two states of the search loop.
    assert_eq!(program.len(), 6, "{program}");
}
