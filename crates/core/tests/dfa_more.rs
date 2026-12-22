//! The parts of the lazy DFA that short random texts don't reach: long runs,
//! a table that keeps filling up, and the rule for giving up.

use regex_lens::dfa::{search, trace, DfaCache, GaveUp, DEFAULT_CACHE_BYTES};
use regex_lens::input::{Direction, Input};
use regex_lens::program::Program;
use regex_lens::testkit::{assemble, random_program, reference_all_ends, reference_captures, Rng};

fn reference(program: &Program, input: &Input) -> Option<usize> {
    match program.direction() {
        Direction::Forward => reference_captures(program, input).map(|s| s[1].unwrap()),
        Direction::Reverse => reference_all_ends(program, input).last().copied(),
    }
}

/// `[ab]*a[ab]{n}`. The DFA has to remember which of the last `n` letters were
/// an `a`, so it has 2^n states or more.
fn exploding(n: usize) -> Program {
    let mut text = format!(
        "forward start=0 search={} groups=1
        0: union 1 2
        1: set [ab] -> 0
        2: set a -> 3\n",
        n + 4
    );
    for i in 3..n + 3 {
        text += &format!("{i}: set [ab] -> {}\n", i + 1);
    }
    text += &format!("{}: match\n", n + 3);
    text += &format!("{}: union 0 {}\n", n + 4, n + 5);
    text += &format!("{}: any -> {}\n", n + 5, n + 4);
    assemble(&text)
}

/// Where `[ab]*a[ab]{n}` ends in text made of `a` and `b` only.
fn exploding_end(text: &[u8], n: usize) -> Option<usize> {
    let last = text.len().checked_sub(n + 1)?;
    let a = text[..=last].iter().rposition(|&b| b == b'a')?;
    Some(a + n + 1)
}

#[test]
fn memory_stays_within_the_budget() {
    let program = exploding(12);
    let mut rng = Rng::new(51);
    let text: Vec<u8> = (0..30_000).map(|_| *rng.pick(b"ab")).collect();
    for budget in [0, 300, 1000, 5000, 20_000, 100_000, DEFAULT_CACHE_BYTES] {
        let mut cache = DfaCache::new(&program, budget);
        let (mut gave_up, mut most) = (0, 0);
        for _ in 0..3000 {
            let (a, b) = (rng.below(text.len() + 1), rng.below(200));
            let input = Input::new(&text).span(a, (a + b).min(text.len()));
            let want = exploding_end(&text[input.start..input.end], 12).map(|end| a + end);
            match search(&program, &mut cache, &input) {
                Ok(got) => assert_eq!(got, want),
                Err(GaveUp) => gave_up += 1,
            }
            assert!(cache.bytes() <= budget || cache.states() <= 4);
            most = most.max(cache.bytes());
        }
        match budget {
            DEFAULT_CACHE_BYTES => assert_eq!((cache.clears(), gave_up), (0, 0)),
            _ => assert!(cache.clears() > 0 && gave_up > 0),
        }
        assert!(most > budget / 2, "{most} of {budget} bytes used");
    }
}

#[test]
fn a_table_that_pays_its_way_is_emptied_as_often_as_it_takes() {
    let program = assemble(
        "forward start=0 search=0 groups=1
        0: set a -> 1
        1: union 0 2
        2: set b -> 3
        3: union 2 4
        4: set c -> 5
        5: union 4 6
        6: set d -> 7
        7: union 6 8
        8: set e -> 9
        9: union 8 10
        10: set f -> 11
        11: union 10 0 12
        12: match",
    );
    let runs = |len: usize| -> Vec<u8> {
        let letters = b"abcdef".iter().cycle().take(6 * 50);
        letters.flat_map(|&b| vec![b; len]).collect()
    };
    let mut cache = DfaCache::new(&program, 0);
    let long = runs(100);
    let found = search(&program, &mut cache, &Input::new(&long).anchored(true));
    assert_eq!(found, Ok(Some(long.len())));
    assert!(cache.clears() > 50);

    let mut cache = DfaCache::new(&program, 0);
    let short = runs(2);
    let found = search(&program, &mut cache, &Input::new(&short).anchored(true));
    assert_eq!(found, Err(GaveUp));
}

/// Texts with runs long enough for the search to take them many bytes at a
/// time, with something else at any place in between.
fn random_runs(rng: &mut Rng) -> Vec<u8> {
    let mut text = Vec::new();
    for _ in 0..1 + rng.below(4) {
        let piece = *rng.pick(&["a", "b", "ab", "aab", " ", "\n", "é", "a", "b"]);
        let times = *rng.pick(&[1, 2, 15, 16, 17, 40, 70]);
        text.extend(piece.repeat(times).bytes());
        if rng.chance(10) {
            text.push(0xFF);
        }
    }
    text
}

#[test]
fn long_runs_agree_with_the_reference() {
    let mut rng = Rng::new(52);
    for i in 0..20_000 {
        let direction = [Direction::Forward, Direction::Reverse][i % 2];
        let program = random_program(&mut rng, direction);
        let budget = *rng.pick(&[0, 200, 1000, DEFAULT_CACHE_BYTES]);
        let mut cache = DfaCache::new(&program, budget);
        for _ in 0..2 {
            let text = random_runs(&mut rng);
            let input = Input::new(&text).anchored(rng.chance(50));
            let want = reference(&program, &input);
            if let Ok(got) = search(&program, &mut cache, &input) {
                assert_eq!(got, want, "{program}on {text:?} {input:?}");
            }
            assert_eq!(trace(&program, &input, usize::MAX).result, want);
        }
    }
}

/// `a+\B` in a run of `a` before a space: the last position where a match ends
/// is one short of where the run does, however the run was cut into pieces.
#[test]
fn a_match_that_ends_just_before_a_run_does_is_seen() {
    let forward = "forward start=0 search=0 groups=1
        0: set a -> 1
        1: union 0 2
        2: look \\B -> 3
        3: match";
    let reverse = forward.replace("forward", "reverse");
    for len in 2..100 {
        let run = "a".repeat(len);
        let (after, before) = (format!("{run} "), format!(" {run}"));
        for (program, text, want) in [(forward, after, len - 1), (&reverse, before, 2)] {
            let program = assemble(program);
            let mut cache = DfaCache::new(&program, DEFAULT_CACHE_BYTES);
            let input = match program.direction() {
                Direction::Forward => Input::new(text.as_bytes()).anchored(true),
                Direction::Reverse => Input::new(text.as_bytes()),
            };
            assert_eq!(
                search(&program, &mut cache, &input),
                Ok(Some(want)),
                "{len}"
            );
        }
    }
}

/// In `(?:(?:\b|a)(?:|b))*`, going round through `\b` leads back to the loop
/// while it is still being entered. The way out through `b` comes before the
/// one through `a`, and losing track of that changes which end wins.
#[test]
fn an_assertion_inside_a_loop_keeps_the_order_of_preference() {
    let program = assemble(
        r"forward start=0 search=0 groups=1
        0: union 1 7
        1: union 2 3
        2: look \b -> 4
        3: set [ab] -> 5
        4: union 0 6
        5: set [ab] -> 7
        6: set [ab] -> 7
        7: match",
    );
    let input = Input::new(b"ab").anchored(true);
    assert_eq!(reference(&program, &input), Some(1));
    let mut cache = DfaCache::new(&program, DEFAULT_CACHE_BYTES);
    assert_eq!(search(&program, &mut cache, &input), Ok(Some(1)));
}

#[test]
fn a_trace_stops_when_told_to() {
    let program = exploding(3);
    let input = Input::new(b"abababab");
    let whole = trace(&program, &input, usize::MAX);
    assert_eq!((whole.steps.len(), whole.result), (9, Some(8)));
    let cut = trace(&program, &input, 5);
    assert!(cut.truncated);
    assert_eq!((&cut.steps[..], cut.result), (&whole.steps[..5], None));
}
