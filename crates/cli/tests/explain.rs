//! `lens explain`, as printed.

mod common;

use common::{lens, result};

fn explain(args: &[&str]) -> String {
    let output = lens().arg("explain").args(args).output().unwrap();
    let (text, status) = result(&output);
    assert_eq!(status, 0, "{args:?}");
    text
}

#[test]
fn the_whole_page() {
    let text = explain(&[r"(?<user>\w+)@(\w+)\.com", "mail ada@lovelace.com now"]);
    assert_eq!(text, include_str!("explain.txt"));
}

#[test]
fn a_far_match_is_brought_into_view_and_the_rest_is_counted() {
    let text = format!("{}needle{}", "x".repeat(300), "y".repeat(300));
    let page = explain(&["needle", &text]);
    assert!(page.contains("\n  292 characters before this are left out"));
    assert!(page.contains("xxxxxxxxneedleyy"));
    assert!(page.contains(" characters after this are left out.\n"));
    assert!(page.contains("match: bytes 300 to 306, needle\n"));
}

#[test]
fn lines_stay_within_100_columns() {
    let long = "ab1 é\t".repeat(40);
    let patterns = [
        r"\w+\s",
        r"(?i)(\W|\d|k)+?é{2}",
        r"\bfoo\B|^$",
        r"[\w&&[^a-f]]*",
        "a|b|1|é|\t| |",
        "(?:a|b|1){9}",
    ];
    for pattern in patterns {
        for text in ["", "a", "nothing", "ab\u{1F600}漢1", &long] {
            let page = explain(&[pattern, text]);
            for line in page.lines() {
                assert!(line.chars().count() <= 100, "{pattern}: {line}");
            }
        }
    }
}

#[test]
fn colour_is_only_colour() {
    let args = [r"(\w+)x|\s", "one two axe"];
    let coloured = explain(&["--color=always", args[0], args[1]]);
    let codes = regex::Regex::new("\x1b\\[[0-9;]*m").unwrap();
    assert!(codes.is_match(&coloured));
    assert_eq!(codes.replace_all(&coloured, ""), explain(&args));
}
