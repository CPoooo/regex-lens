//! The NFA simulation on machines and texts too large for the contract test.

use std::fmt::Write;
use std::time::{Duration, Instant};

use regex_lens::input::{Direction, Input};
use regex_lens::pike::{search, trace, PikeCache};
use regex_lens::program::Program;
use regex_lens::testkit::{
    assemble, random_input, random_program, random_text, reference_captures, Rng,
};

/// A forward program from its states, starting at state 0. The `Any` loop is
/// left out because the simulation doesn't use it.
fn machine(groups: usize, states: &[String]) -> Program {
    let mut text = format!("forward start=0 search=0 groups={groups}\n");
    for (i, state) in states.iter().enumerate() {
        writeln!(text, "{i}: {state}").unwrap();
    }
    assemble(&text)
}

/// `(a*)*b`
fn nested_stars() -> Program {
    assemble(
        "forward start=0 search=0 groups=2
        0: union 1 5
        1: save 2 -> 2
        2: union 3 4
        3: set a -> 2
        4: save 3 -> 0
        5: set b -> 6
        6: match",
    )
}

/// `(a?){n}a{n}b`, with the group left out.
fn optionals(n: usize) -> Program {
    let mut states = Vec::new();
    for i in 0..n {
        states.push(format!("union {} {}", 2 * i + 1, 2 * i + 2));
        states.push(format!("set a -> {}", 2 * i + 2));
    }
    for i in 2 * n..3 * n {
        states.push(format!("set a -> {}", i + 1));
    }
    states.push(format!("set b -> {}", 3 * n + 1));
    states.push("match".to_string());
    machine(1, &states)
}

/// `(\w+)@(\w+)`, near enough.
fn addresses() -> Program {
    assemble(
        "forward start=0 search=0 groups=3
        0: save 2 -> 1
        1: set [a-zA-Z0-9_] -> 2
        2: union 1 3
        3: save 3 -> 4
        4: set @ -> 5
        5: save 4 -> 6
        6: set [a-zA-Z0-9_] -> 7
        7: union 6 8
        8: save 5 -> 9
        9: match",
    )
}

fn word(word: &str) -> Program {
    let mut states: Vec<String> = word
        .chars()
        .enumerate()
        .map(|(i, c)| format!("set {c} -> {}", i + 1))
        .collect();
    states.push("match".to_string());
    machine(1, &states)
}

fn find(program: &Program, cache: &mut PikeCache, input: &Input) -> Option<Vec<Option<usize>>> {
    let mut slots = vec![None; program.slots()];
    search(program, cache, input, &mut slots).then_some(slots)
}

/// Total states visited over a whole search.
fn work(program: &Program, text: &[u8]) -> usize {
    let traced = trace(program, &Input::new(text), usize::MAX);
    assert_eq!(traced.steps.len(), text.len() + 1);
    traced.steps.iter().map(|s| s.visited.len()).sum()
}

#[test]
fn work_grows_in_step_with_the_text() {
    for program in [nested_stars(), optionals(30)] {
        let [one, two, three] = [1_000, 2_000, 3_000].map(|n| work(&program, &vec![b'a'; n]));
        assert_eq!(three - two, two - one);
        assert!((two - one) <= 1_000 * program.len());
    }
}

/// Trying one path at a time would need about 2^30 steps from each position.
#[test]
fn hostile_patterns_finish_quickly() {
    let text = vec![b'a'; 200_000];
    let mut cache = PikeCache::default();
    let began = Instant::now();
    for program in [nested_stars(), optionals(30)] {
        assert_eq!(find(&program, &mut cache, &Input::new(&text)), None);
    }
    assert!(began.elapsed() < Duration::from_secs(20));
}

#[test]
fn nested_stars_keep_the_last_round_that_matched() {
    let mut text = vec![b'a'; 50_000];
    text.push(b'b');
    let found = find(
        &nested_stars(),
        &mut PikeCache::default(),
        &Input::new(&text),
    );
    let want = reference_captures(&nested_stars(), &Input::new(&text));
    assert!(want.is_some());
    assert_eq!(found, want);
}

/// 25,000 saves in a row, each with a branch beside it. The branch beside the
/// first must see no captures at all.
#[test]
fn long_chains_of_free_moves_restore_captures() {
    let links = 25_000;
    let (all, some, none, done) = (2 * links, 2 * links + 1, 2 * links + 2, 2 * links + 3);
    let mut states = Vec::new();
    for i in 0..links {
        let beside = if i == 0 { none } else { some };
        states.push(format!("union {} {beside}", 2 * i + 1));
        states.push(format!("save {} -> {}", 2 + i % 2, 2 * i + 2));
    }
    states.push(format!("set a -> {done}"));
    states.push(format!("set b -> {done}"));
    states.push(format!("set c -> {done}"));
    states.push("match".to_string());
    assert_eq!(states.len(), done + 1);
    assert_eq!(states[all], format!("set a -> {done}"));
    let program = machine(2, &states);
    let mut cache = PikeCache::default();
    let mut after = |text| find(&program, &mut cache, &Input::new(text)).unwrap();
    assert_eq!(after(b"xa"), [1, 2, 1, 1].map(Some));
    assert_eq!(after(b"xb"), [1, 2, 1, 1].map(Some));
    assert_eq!(after(b"xc"), [Some(1), Some(2), None, None]);
}

/// `(?m)(?:b|)$`. The second `b` leads to a `$` that fails just before an `a`,
/// where nothing can begin. The same `$` must be tried again before the `\n`.
#[test]
fn a_failed_assertion_is_tried_again_further_on() {
    let program = assemble(
        "forward start=0 search=0 groups=1
        0: union 1 2
        1: set b -> 2
        2: look (?m:$) -> 3
        3: match",
    );
    let input = Input::new(b"aabaaba\n");
    let found = find(&program, &mut PikeCache::default(), &input);
    assert_eq!(found, Some(vec![Some(7), Some(7)]));
}

/// Long enough for threads to die out and searches to restart many times.
#[test]
fn longer_texts_equal_the_reference() {
    let mut rng = Rng::new(41);
    let mut cache = PikeCache::default();
    for _ in 0..30_000 {
        let program = random_program(&mut rng, Direction::Forward);
        let text = random_text(&mut rng, 80, true);
        let input = random_input(&mut rng, &text);
        let want = reference_captures(&program, &input);
        let got = find(&program, &mut cache, &input);
        assert_eq!(got, want, "{program}on {text:?} {input:?}");
    }
}

#[test]
fn a_trace_stopped_early_agrees_with_the_search() {
    let mut rng = Rng::new(42);
    let mut cache = PikeCache::default();
    for _ in 0..20_000 {
        let program = random_program(&mut rng, Direction::Forward);
        let text = random_text(&mut rng, 20, true);
        let input = random_input(&mut rng, &text).earliest(true);
        let whole = trace(&program, &input, usize::MAX);
        let found = find(&program, &mut cache, &input);
        assert_eq!(whole.result, found, "{program}on {text:?} {input:?}");
        let limit = rng.below(whole.steps.len() + 1);
        let part = trace(&program, &input, limit);
        assert_eq!(part.steps, whole.steps[..limit]);
        assert_eq!(part.truncated, limit < whole.steps.len());
        assert_eq!(part.result, found.filter(|_| !part.truncated));
    }
}

#[test]
fn slots_are_left_alone_without_a_match() {
    let program = nested_stars();
    let before = [Some(7), None, Some(8), Some(9)];
    let mut slots = before;
    let input = Input::new(b"aaaa");
    assert!(!search(
        &program,
        &mut PikeCache::default(),
        &input,
        &mut slots
    ));
    assert_eq!(slots, before);
}

/// `cargo test --release --test pike_more -- --ignored --nocapture`
#[test]
#[ignore = "prints timings"]
fn throughput() {
    let line = "The quick brown fox jumps over the lazy dog, then naps for 90 minutes.\n";
    let prose = line.repeat((8 << 20) / line.len());
    let only_a = "a".repeat(1 << 20);
    let mut cache = PikeCache::default();
    let machines = [
        ("rare first letter", word("Zebra"), &prose),
        ("common first letter", word("nape"), &prose),
        ("two words round an @", addresses(), &prose),
        ("(a*)*b on a's", nested_stars(), &only_a),
        ("(a?){30}a{30}b on a's", optionals(30), &only_a),
    ];
    for (name, program, text) in machines {
        let input = Input::new(text.as_bytes());
        let mut fastest = Duration::MAX;
        for _ in 0..3 {
            let began = Instant::now();
            assert_eq!(find(&program, &mut cache, &input), None);
            fastest = fastest.min(began.elapsed());
        }
        let rate = text.len() as f64 / 1e6 / fastest.as_secs_f64();
        println!("{name}: {rate:.1} MB/s");
    }
}
