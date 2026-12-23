//! The checkers check themselves: the regex crate stands in for regex-lens,
//! first as it is and then with bugs planted in it.

mod bugs;

use std::time::Duration;

use bugs::Bug;
use proof::diff::{self, Plan};
use proof::rust_regex::RustRegex;
use proof::suite;

#[test]
fn an_engine_agrees_with_itself() {
    let report = diff::run(&RustRegex, &RustRegex, &Plan::count(1, 4_000));
    println!("{report}");
    assert!(report.differences.is_empty());
    for counts in report.counts {
        assert_eq!(counts.patterns, 1_000);
        assert!(counts.compared > 300, "{counts:?}");
        assert!(counts.pairs > 8 * counts.compared, "{counts:?}");
        assert!(counts.matched * 5 > 2 * counts.pairs, "{counts:?}");
        assert_eq!(counts.compared + counts.refused, counts.patterns);
    }
}

#[test]
fn fuzzing_finds_planted_bugs() {
    for bug in Bug::ALL {
        let plan = Plan {
            differences: 1,
            ..Plan::time(2, Duration::from_secs(5))
        };
        let report = diff::run(&bug, &RustRegex, &plan);
        println!("{bug:?} after {} patterns", report.total().patterns);
        let found = report.differences.first();
        let found = found.unwrap_or_else(|| panic!("{bug:?} was not found"));
        println!("{found}");
        assert!(found.case.pattern.chars().count() <= 20);
        assert!(found.case.text.len() <= 8);
    }
}

#[test]
fn the_same_seed_makes_the_same_run() {
    let plan = |threads| Plan {
        threads,
        ..Plan::count(3, 400)
    };
    let once = diff::run(&RustRegex, &RustRegex, &plan(1));
    let again = diff::run(&RustRegex, &RustRegex, &plan(3));
    assert_eq!(once.to_string(), again.to_string());
}

#[test]
fn the_suite_passes_on_the_crate_it_came_from() {
    let report = suite::run(&RustRegex);
    println!("{report}");
    assert!(report.failures.is_empty());
    assert_eq!(report.passed + report.skips(), 1207);
    assert!(report.passed > 700);
}

#[test]
fn the_suite_fails_on_planted_bugs() {
    for bug in [Bug::SwappedGreed, Bug::LastMatchLost, Bug::GroupEndsEarly] {
        let failed = suite::run(&bug).failures.len();
        println!("{bug:?} fails {failed} tests");
        assert!(failed > 10, "{bug:?}");
    }
}
