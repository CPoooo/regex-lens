//! regex-lens itself, held to everything the checkers check.

use std::time::{Duration, Instant};

use proof::diff::{self, Plan};
use proof::engine::{Lens, Maker, Search};
use proof::hang::TRAPS;
use proof::rust_regex::RustRegex;
use proof::suite;
use regex_lens::Flags;

#[test]
#[ignore = "until the engine is joined"]
fn passes_the_regex_crates_suite() {
    let report = suite::run(&Lens);
    println!("{report}");
    assert!(report.failures.is_empty());
    assert!(report.passed > 700);
}

#[test]
#[ignore = "until the engine is joined"]
fn agrees_with_the_regex_crate() {
    for seed in [1, 2, 3] {
        let plan = Plan {
            time: Duration::from_secs(7),
            ..Plan::count(seed, 6_000)
        };
        let report = diff::run(&Lens, &RustRegex, &plan);
        println!("{report}");
        assert!(report.differences.is_empty());
        let total = report.total();
        assert!(total.compared * 2 > total.patterns);
        assert!(total.unsupported * 10 < total.patterns);
        assert!(total.matched > 1_000);
    }
}

/// Seconds for one search, the best of several with a newly made engine.
fn time(pattern: &str, text: &str) -> f64 {
    let search = Search::whole(text.as_bytes());
    let runs = (0..7).map(|_| {
        let engine = Lens.make(pattern, Flags::default()).unwrap();
        let started = Instant::now();
        std::hint::black_box(engine.captures_in(text.as_bytes(), search));
        started.elapsed().as_secs_f64()
    });
    runs.fold(f64::MAX, f64::min)
}

#[test]
#[ignore = "until the engine is joined"]
fn twice_the_text_takes_about_twice_the_time() {
    for trap in &TRAPS {
        let pattern = (trap.pattern)(20);
        // Long enough that building the first few DFA states doesn't count.
        let times = [200_000, 400_000, 800_000].map(|n| time(&pattern, &(trap.text)(n)));
        println!("{pattern}: {times:?}");
        for pair in times.windows(2) {
            // One trap matches near the start, in no time worth comparing.
            let allowed = 2.6 * pair[0].max(0.001);
            assert!(pair[1] < allowed, "{pattern}: {times:?}");
        }
    }
}
