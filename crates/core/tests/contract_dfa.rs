//! What the lazy DFA must do, judged by the slow matcher.

use regex_lens::dfa::{search, trace, DfaCache, GaveUp, DEFAULT_CACHE_BYTES};
use regex_lens::input::Direction;
use regex_lens::testkit::{
    random_input, random_program, random_text, reference_all_ends, reference_captures, Rng,
};

/// `budget` of 0 stands for the smallest table that works at all.
fn check(seed: u64, budget: usize) -> (usize, usize) {
    let mut rng = Rng::new(seed);
    let (mut clears, mut gave_up) = (0, 0);
    for i in 0..30_000 {
        let direction = [Direction::Forward, Direction::Reverse][i % 2];
        let program = random_program(&mut rng, direction);
        let mut cache = DfaCache::new(&program, budget);
        for _ in 0..4 {
            let text = random_text(&mut rng, 12, true);
            let input = random_input(&mut rng, &text);
            let want = match direction {
                Direction::Forward => reference_captures(&program, &input).map(|s| s[1].unwrap()),
                Direction::Reverse => reference_all_ends(&program, &input).last().copied(),
            };
            match search(&program, &mut cache, &input) {
                Ok(got) => assert_eq!(got, want, "{program}on {text:?} {input:?}"),
                Err(GaveUp) => gave_up += 1,
            }
            let traced = trace(&program, &input, usize::MAX);
            assert_eq!(traced.result, want, "traced {program}on {text:?} {input:?}");
        }
        clears += cache.clears();
    }
    (clears, gave_up)
}

#[test]
fn ends_equal_the_reference_on_random_machines() {
    let (_, gave_up) = check(41, DEFAULT_CACHE_BYTES);
    assert_eq!(gave_up, 0);
}

#[test]
fn a_tiny_table_changes_nothing_but_speed() {
    let (clears, _) = check(42, 0);
    assert!(clears > 1000, "the budget was never felt: {clears}");
}

#[test]
fn earliest_stops_at_the_first_end() {
    let mut rng = Rng::new(43);
    for _ in 0..30_000 {
        let program = random_program(&mut rng, Direction::Forward);
        let text = random_text(&mut rng, 10, true);
        let input = random_input(&mut rng, &text).earliest(true);
        let mut first = None;
        let mut from = Some(input.start);
        while let Some(at) = from {
            let end = reference_all_ends(&program, &input.span(at, input.end))
                .first()
                .copied();
            first = [first, end].into_iter().flatten().min();
            from = match input.anchored {
                true => None,
                false => input.step(Direction::Forward, at).map(|s| s.1),
            };
        }
        let mut cache = DfaCache::new(&program, DEFAULT_CACHE_BYTES);
        assert_eq!(
            search(&program, &mut cache, &input),
            Ok(first),
            "{program}on {text:?} {input:?}"
        );
    }
}

#[test]
fn a_trace_adds_up() {
    let mut rng = Rng::new(44);
    for i in 0..20_000 {
        let direction = [Direction::Forward, Direction::Reverse][i % 2];
        let program = random_program(&mut rng, direction);
        let text = random_text(&mut rng, 10, true);
        let input = random_input(&mut rng, &text);
        let traced = trace(&program, &input, usize::MAX);
        assert!(!traced.truncated);
        for (n, state) in traced.states.iter().enumerate() {
            assert_eq!(state.id as usize, n);
            assert_eq!(state.dead, state.nfa.is_empty());
        }
        let mut known = std::collections::HashMap::new();
        let mut at = 0;
        for step in &traced.steps {
            assert_eq!(step.from, at, "steps follow on from each other");
            at = step.to;
            let before = known.insert((step.from, step.class), step.to);
            assert_eq!(before.is_none(), step.built);
            assert!(before.is_none_or(|to| to == step.to));
        }
        let last = traced.steps.iter().rev().find(|s| s.matched).map(|s| s.at);
        assert_eq!(last, traced.result);
    }
}
