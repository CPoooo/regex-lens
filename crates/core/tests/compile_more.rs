//! The compiler: what programs look like, how big they get, and what happens
//! when one would be too big.

use std::time::{Duration, Instant};

use regex_lens::ast::{Ast, AstKind, Span};
use regex_lens::charset::CharSet;
use regex_lens::compile::{compile, DEFAULT_STATE_LIMIT};
use regex_lens::error::ErrorKind;
use regex_lens::input::{Direction, Input};
use regex_lens::look::Look;
use regex_lens::program::{Inst, Program};
use regex_lens::testkit::{pattern_of, random_ast, random_text, reference_captures, Rng};
use Direction::{Forward, Reverse};

/// Gives every node an empty span, for tests that don't look at them.
fn node(kind: AstKind) -> Ast {
    Ast::new(kind, Span::default())
}

fn empty() -> Ast {
    node(AstKind::Empty)
}

fn lit(c: char) -> Ast {
    node(AstKind::Set(CharSet::single(c)))
}

fn look(look: Look) -> Ast {
    node(AstKind::Look(look))
}

fn cat(items: impl Into<Vec<Ast>>) -> Ast {
    node(AstKind::Concat(items.into()))
}

fn alt(items: impl Into<Vec<Ast>>) -> Ast {
    node(AstKind::Alternate(items.into()))
}

fn group(index: u32, body: Ast) -> Ast {
    node(AstKind::Group {
        node: Box::new(body),
        index,
    })
}

fn repeat(body: Ast, min: u32, max: Option<u32>) -> Ast {
    node(AstKind::Repeat {
        node: Box::new(body),
        min,
        max,
        greedy: true,
    })
}

fn lazy(mut ast: Ast) -> Ast {
    if let AstKind::Repeat { greedy, .. } = &mut ast.kind {
        *greedy = false;
    }
    ast
}

fn at(mut ast: Ast, start: usize, end: usize) -> Ast {
    ast.span = Span::new(start, end);
    ast
}

fn build(ast: &Ast, groups: usize, direction: Direction) -> Program {
    compile(ast, groups, direction, DEFAULT_STATE_LIMIT).unwrap()
}

/// Compares the printed program with `want`, whose lines may be indented.
#[track_caller]
fn check(ast: Ast, groups: usize, direction: Direction, want: &str) {
    let got = build(&ast, groups, direction).to_string();
    let want: Vec<&str> = want.lines().map(str::trim).collect();
    let got: Vec<&str> = got.lines().collect();
    assert_eq!(got, want, "{}", pattern_of(&ast));
}

#[test]
fn empty_pattern() {
    let want = "forward start=0 search=1 groups=1
        0: match
        1: union 0 2
        2: any -> 1";
    check(empty(), 1, Forward, want);
    check(repeat(empty(), 2, None), 1, Forward, want);
    check(alt([empty(), cat([empty(), empty()])]), 1, Forward, want);
    check(repeat(group(1, lit('a')), 0, Some(0)), 1, Forward, want);
}

/// `a*b+?c?`
#[test]
fn simple_loops() {
    let ast = cat([
        repeat(lit('a'), 0, None),
        lazy(repeat(lit('b'), 1, None)),
        repeat(lit('c'), 0, Some(1)),
    ]);
    check(
        ast,
        1,
        Forward,
        "forward start=0 search=7 groups=1
        0: union 1 2
        1: set a -> 0
        2: set b -> 3
        3: union 4 2
        4: union 5 6
        5: set c -> 6
        6: match
        7: union 0 8
        8: any -> 7",
    );
}

/// `x(a||b|)y`: the second empty branch can never win.
#[test]
fn branches_and_groups() {
    let choice = alt([lit('a'), empty(), lit('b'), empty()]);
    let ast = cat([lit('x'), group(1, choice), lit('y')]);
    check(
        ast.clone(),
        2,
        Forward,
        "forward start=0 search=8 groups=2
        0: set x -> 1
        1: save 2 -> 2
        2: union 3 5 4
        3: set a -> 5
        4: set b -> 5
        5: save 3 -> 6
        6: set y -> 7
        7: match
        8: union 0 9
        9: any -> 8",
    );
    check(
        ast,
        2,
        Reverse,
        "reverse start=0 search=0 groups=2
        0: set y -> 1
        1: union 2 4 3
        2: set a -> 4
        3: set b -> 4
        4: set x -> 5
        5: match",
    );
}

/// `(a){2,4}`
#[test]
fn counted_repetition() {
    check(
        repeat(group(1, lit('a')), 2, Some(4)),
        2,
        Forward,
        "forward start=0 search=15 groups=2
        0: save 2 -> 1
        1: set a -> 2
        2: save 3 -> 3
        3: save 2 -> 4
        4: set a -> 5
        5: save 3 -> 6
        6: union 7 14
        7: save 2 -> 8
        8: set a -> 9
        9: save 3 -> 10
        10: union 11 14
        11: save 2 -> 12
        12: set a -> 13
        13: save 3 -> 14
        14: match
        15: union 0 16
        16: any -> 15",
    );
}

/// `(a*)*`: a round of the outer loop may consume nothing, so the choice to go
/// again (5) comes after the round, and the choice of no rounds (0) before.
#[test]
fn loop_over_something_that_can_be_empty() {
    let ast = repeat(group(1, repeat(lit('a'), 0, None)), 0, None);
    check(
        ast,
        2,
        Forward,
        "forward start=0 search=7 groups=2
        0: union 1 6
        1: save 2 -> 2
        2: union 3 4
        3: set a -> 2
        4: save 3 -> 5
        5: union 1 6
        6: match
        7: union 0 8
        8: any -> 7",
    );
}

/// `^ab{2,}\b` backwards: the assertions themselves don't change.
#[test]
fn reversed_sequence() {
    let ast = cat([
        look(Look::TextStart),
        lit('a'),
        repeat(lit('b'), 2, None),
        look(Look::WordEnd),
    ]);
    check(
        ast,
        1,
        Reverse,
        r"reverse start=0 search=0 groups=1
        0: look \b{end} -> 1
        1: set b -> 2
        2: set b -> 3
        3: union 2 4
        4: set a -> 5
        5: look \A -> 6
        6: match",
    );
}

/// `x(a|b)+`, with the text each state points at.
#[test]
fn states_point_at_their_source() {
    let pattern = "x(a|b)+";
    let choice = at(alt([at(lit('a'), 2, 3), at(lit('b'), 4, 5)]), 2, 5);
    let plus = at(repeat(at(group(1, choice), 1, 6), 1, None), 1, 7);
    let ast = at(cat([at(lit('x'), 0, 1), plus]), 0, 7);

    let sources = |program: &Program| -> Vec<(usize, &str)> {
        (0..program.len())
            .map(|id| program.span(id as u32))
            .map(|span| (span.start, &pattern[span.start..span.end]))
            .collect()
    };
    let forward = [
        (0, "x"),
        (1, "(a|b)"),
        (2, "a|b"),
        (2, "a"),
        (4, "b"),
        (1, "(a|b)"),
        (1, "(a|b)+"),
        (7, ""),
        (0, ""),
        (0, ""),
    ];
    assert_eq!(sources(&build(&ast, 2, Forward)), forward);
    let reverse = [
        (2, "a|b"),
        (2, "a"),
        (4, "b"),
        (1, "(a|b)+"),
        (0, "x"),
        (0, ""),
    ];
    assert_eq!(sources(&build(&ast, 2, Reverse)), reverse);
}

/// Every group has slots in the answer. The regex crate instead drops groups
/// at the end of the pattern that can never take part, like `(a){0}`.
fn regex_crate_captures(
    re: &regex::Regex,
    groups: usize,
    text: &str,
) -> Option<Vec<Option<usize>>> {
    let found = re.captures(text)?;
    let ends = |i| {
        found
            .get(i)
            .map_or([None; 2], |m| [Some(m.start()), Some(m.end())])
    };
    Some((0..groups).flat_map(ends).collect())
}

#[test]
fn captures_agree_with_the_regex_crate() {
    let mut rng = Rng::new(0xC0DE);
    for _ in 0..4_000 {
        let depth = 2 + rng.below(4);
        let (ast, groups) = random_ast(&mut rng, depth);
        let pattern = pattern_of(&ast);
        let theirs = regex::Regex::new(&pattern).unwrap();
        let program = build(&ast, groups, Forward);
        assert_eq!(program.groups(), groups);
        for _ in 0..10 {
            let text = String::from_utf8(random_text(&mut rng, 8, false)).unwrap();
            let want = regex_crate_captures(&theirs, groups, &text);
            let got = reference_captures(&program, &Input::new(text.as_bytes()));
            assert_eq!(got, want, "{pattern:?} on {text:?}\n{program}");
        }
    }
}

/// Every state can be reached, and every union offers two or more different
/// ways on. A union with one way would be a wasted state.
#[test]
fn random_programs_hold_no_idle_states() {
    let mut rng = Rng::new(0x1D1E);
    for _ in 0..10_000 {
        let depth = 2 + rng.below(4);
        let (ast, groups) = random_ast(&mut rng, depth);
        for direction in [Forward, Reverse] {
            let program = build(&ast, groups, direction);
            let mut seen = vec![false; program.len()];
            let mut stack = vec![program.search_start()];
            while let Some(id) = stack.pop() {
                if std::mem::replace(&mut seen[id as usize], true) {
                    continue;
                }
                match program.inst(id) {
                    Inst::Set { next, .. }
                    | Inst::Any { next }
                    | Inst::Look { next, .. }
                    | Inst::Save { next, .. } => stack.push(*next),
                    Inst::Union { next } => {
                        let mut ways = next.clone();
                        ways.sort_unstable();
                        ways.dedup();
                        assert_eq!(ways.len(), next.len(), "{}\n{program}", pattern_of(&ast));
                        assert!(ways.len() >= 2, "{}\n{program}", pattern_of(&ast));
                        stack.extend(next);
                    }
                    Inst::Match => {}
                }
            }
            assert!(seen.iter().all(|&s| s), "{}\n{program}", pattern_of(&ast));
        }
    }
}

/// The limit is exact: one state fewer is refused.
#[test]
fn limit_counts_the_states_built() {
    let mut rng = Rng::new(0x51_2E);
    for _ in 0..4_000 {
        let depth = 1 + rng.below(4);
        let (ast, groups) = random_ast(&mut rng, depth);
        for direction in [Forward, Reverse] {
            let len = build(&ast, groups, direction).len();
            assert!(compile(&ast, groups, direction, len).is_ok());
            let err = compile(&ast, groups, direction, len - 1).unwrap_err();
            assert_eq!(err.kind, ErrorKind::TooBig);
        }
    }
}

#[test]
fn size_grows_in_step_with_the_pattern() {
    let optional = |n| cat(vec![repeat(lit('a'), 0, Some(1)); n]);
    let branches = |n| alt(vec![cat([lit('a'), lit('b')]); n]);
    let nested = |n| (0..n).fold(lit('a'), |ast, _| repeat(group(1, ast), 1, None));
    for n in [2, 20, 200] {
        assert_eq!(build(&optional(n), 1, Forward).len(), 2 * n + 3);
        assert_eq!(build(&branches(n), 1, Forward).len(), 2 * n + 1 + 3);
        assert_eq!(build(&nested(n), 2, Forward).len(), 3 * n + 1 + 3);
    }
}

#[test]
fn refusal_names_the_repetition() {
    let refuse = |ast: &Ast| compile(ast, 2, Forward, 1000).unwrap_err();

    // x(a{999}): the group is the first node over the limit, but the
    // repetition inside it is what made it so.
    let big = at(repeat(at(lit('a'), 2, 3), 999, Some(999)), 2, 8);
    let ast = at(cat([at(lit('x'), 0, 1), at(group(1, big), 1, 9)]), 0, 9);
    let err = refuse(&ast);
    assert_eq!(err.span, Span::new(2, 8));
    assert_eq!(
        err.message,
        "too big: this would take more than 1000 states"
    );

    // (?:a{100}){100}: neither count is large by itself.
    let inner = at(repeat(at(lit('a'), 3, 4), 100, Some(100)), 3, 9);
    let ast = at(repeat(inner, 100, Some(100)), 0, 15);
    assert_eq!(refuse(&ast).span, Span::new(0, 15));

    // A long literal is nobody's fault in particular.
    let ast = at(cat(vec![lit('a'); 2000]), 0, 2000);
    assert_eq!(refuse(&ast).span, Span::new(0, 2000));
}

#[test]
fn limits_too_small_for_any_pattern() {
    for limit in 0..3 {
        assert!(compile(&empty(), 1, Forward, limit).is_err());
    }
    assert!(compile(&empty(), 1, Forward, 3).is_ok());
    assert!(compile(&empty(), 1, Reverse, 0).is_err());
    assert!(compile(&empty(), 1, Reverse, 1).is_ok());
}

/// Counts that would overflow, or that repeat something with no states, are
/// settled by arithmetic.
#[test]
fn enormous_counts_take_no_time() {
    let most = u32::MAX;
    let tower = |leaf: Ast| (0..200).fold(leaf, |ast, _| repeat(ast, most, Some(most)));
    let clock = Instant::now();
    for direction in [Forward, Reverse] {
        for max in [Some(most), None] {
            assert!(compile(&repeat(lit('a'), most, max), 1, direction, 50_000).is_err());
            assert!(compile(&repeat(empty(), most, max), 1, direction, 50_000).is_ok());
        }
        assert!(compile(&tower(lit('a')), 1, direction, usize::MAX - 1).is_err());
        assert!(compile(&tower(look(Look::WordStart)), 1, direction, 50_000).is_err());
        assert!(compile(&tower(empty()), 1, direction, 50_000).is_ok());

        // Few states, but a body that is slow to walk 40,000 times.
        let mut items = vec![empty(); 50_000];
        items.push(lit('a'));
        let body = cat([cat(items.clone()), alt(items)]);
        assert!(compile(&repeat(body, 10_000, Some(10_000)), 1, direction, 50_000).is_ok());
    }
    assert!(
        clock.elapsed() < Duration::from_secs(5),
        "{:?}",
        clock.elapsed()
    );
}

/// Groups that can never take part still have slots, which stay unset.
#[test]
fn groups_repeated_zero_times_still_exist() {
    let ast = cat([repeat(group(1, lit('a')), 0, Some(0)), group(2, lit('b'))]);
    let program = build(&ast, 4, Forward);
    let found = reference_captures(&program, &Input::new(b"ab")).unwrap();
    let want = [Some(1), Some(2), None, None, Some(1), Some(2), None, None];
    assert_eq!(found, want);
}
