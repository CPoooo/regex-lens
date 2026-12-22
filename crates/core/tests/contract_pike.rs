//! What the NFA simulation must do, judged by the slow matcher.

use regex_lens::input::Direction;
use regex_lens::pike::{search, trace, PikeCache};
use regex_lens::testkit::{
    random_input, random_program, random_text, reference_all_ends, reference_captures, Rng,
};

#[test]
fn captures_equal_the_reference_on_random_machines() {
    let mut rng = Rng::new(31);
    let mut cache = PikeCache::default();
    for _ in 0..30_000 {
        let program = random_program(&mut rng, Direction::Forward);
        for _ in 0..4 {
            let text = random_text(&mut rng, 10, true);
            let input = random_input(&mut rng, &text);
            let want = reference_captures(&program, &input);
            let mut slots = vec![None; program.slots()];
            let found = search(&program, &mut cache, &input, &mut slots);
            let got = found.then_some(slots);
            assert_eq!(got, want, "{program}on {text:?} {input:?}");
            let traced = trace(&program, &input, usize::MAX);
            assert_eq!(traced.result, want, "traced {program}on {text:?} {input:?}");
        }
    }
}

#[test]
fn earliest_stops_at_the_first_end() {
    let mut rng = Rng::new(32);
    let mut cache = PikeCache::default();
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
        let mut slots = vec![None; program.slots()];
        let found = search(&program, &mut cache, &input, &mut slots);
        assert_eq!(
            found.then(|| slots[1].unwrap()),
            first,
            "{program}on {text:?} {input:?}"
        );
    }
}

#[test]
fn a_trace_adds_up() {
    let mut rng = Rng::new(33);
    for _ in 0..20_000 {
        let program = random_program(&mut rng, Direction::Forward);
        let text = random_text(&mut rng, 10, true);
        let input = random_input(&mut rng, &text);
        let traced = trace(&program, &input, usize::MAX);
        assert!(!traced.truncated);
        for pair in traced.steps.windows(2) {
            assert_eq!(pair[0].at + pair[0].len, pair[1].at);
        }
        for step in &traced.steps {
            for (i, thread) in step.threads.iter().enumerate() {
                assert!(program.inst(thread.state).is_stop());
                assert!(step.visited.contains(&thread.state));
                let kept = step.matched.is_none_or(|m| i < m);
                let moves =
                    kept && step.at < input.end && program.accepts(thread.state, step.class);
                assert_eq!(step.advanced.contains(&i), moves);
            }
            let mut states: Vec<_> = step.threads.iter().map(|t| t.state).collect();
            states.sort_unstable();
            states.dedup();
            assert_eq!(states.len(), step.threads.len(), "a state appears twice");
        }
        let short = trace(&program, &input, 1);
        assert!(short.steps.len() <= 1);
        assert_eq!(short.truncated, traced.steps.len() > 1);
    }
}
