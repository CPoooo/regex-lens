//! Holds the output of `lens` against `grep`, and against the same search done
//! line by line with the regex crate.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use common::{folder, lens};

const PATTERNS: &[&str] = &[
    "fn",
    "a",
    "^",
    "$",
    "^$",
    r"\bset\b",
    r"\Bs\B",
    r"^\s+",
    r"\s+$",
    r"\r$",
    r"^[^a-z]*$",
    r"[A-Z]\w+",
    "(foo|foobar)(baz)?",
    "x*",
    "-?1",
    r"\(.*\)",
    r"&(mut )?self",
    r"(\w+)::(\w+)",
    "é|ß",
    r"caf\w",
    r"\w+é",
    r"[^\x00-\x7f]",
    ".",
    r"a.b",
    "a{2,3}?",
    "no line has this in it",
];

const OPTIONS: &[&str] = &[
    "", "-n", "-c", "-l", "-o", "-on", "-v", "-vn", "-vc", "-vl", "-i", "-in", "-w", "-wo", "-wv",
    "-iwc",
];

/// Files whose ends, and whose bytes, are easy to get wrong.
const AWKWARD: &[(&str, &[u8])] = &[
    ("empty", b""),
    ("newline", b"\n"),
    ("newlines", b"\n\n\nfn a\n\n"),
    ("no-final-newline", b"fn main\nset aab\nlast a1"),
    ("one-line", b"foobarbaz -1 x-1"),
    ("crlf", b"fn a\r\n\r\nset \r\nfoobar"),
    (
        "broken",
        b"fn a\xFF\nset\xC3 a\xC3b aab\n\xE2\x82\nfn \xFFset\xFF -1\n\xF0\x9F\x98",
    ),
    (
        "accents",
        "café Café\nß é éé\nECHTE Straße\n漢字 é1\n".as_bytes(),
    ),
    (
        "case",
        b"FN\nfn\nSet\nFOObarBAZ foo_bar foobar\n--\nx x-1\n",
    ),
];

/// The awkward files and every Rust file of this repository.
fn files(test: &str) -> Vec<PathBuf> {
    let folder = folder(test);
    let mut files = Vec::new();
    for (name, bytes) in AWKWARD {
        fs::write(folder.join(name), bytes).unwrap();
        files.push(folder.join(name));
    }
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut waiting = vec![crates.canonicalize().unwrap()];
    while let Some(path) = waiting.pop() {
        if path.is_dir() {
            waiting.extend(fs::read_dir(path).unwrap().map(|e| e.unwrap().path()));
        } else if path.extension().is_some_and(|e| e == "rs") {
            files.push(path);
        }
    }
    assert!(files.len() > AWKWARD.len() + 10);
    files
}

fn run(command: &mut Command) -> (Vec<u8>, i32) {
    let output = command.output().unwrap();
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(errors.is_empty(), "{command:?}: {errors}");
    (output.stdout, output.status.code().unwrap())
}

/// Runs `other` on every pattern with every one of `options` and compares.
///
/// Whole words are left out where bytes are broken. There the three disagree
/// by design; see `whole_words` in the matcher.
fn compare(
    files: &[PathBuf],
    options: &[&str],
    other: impl Fn(&str, &str, &[PathBuf]) -> (Vec<u8>, i32),
) {
    for pattern in PATTERNS {
        for option in options {
            let mut files = files.to_vec();
            files.retain(|f| !(option.contains('w') && f.ends_with("broken")));
            for files in [&files, &files[3..4]] {
                let mut command = lens();
                command.args([*option].iter().filter(|o| !o.is_empty()));
                let ours = run(command.arg("--").arg(pattern).args(files));
                let theirs = other(pattern, option, files);
                if ours != theirs {
                    let lines = |text: &[u8]| -> Vec<String> {
                        text.split(|&b| b == b'\n')
                            .map(|line| line.escape_ascii().to_string())
                            .collect()
                    };
                    let (a, b) = (lines(&ours.0), lines(&theirs.0));
                    let at = a.iter().zip(&b).take_while(|(a, b)| a == b).count();
                    panic!(
                        "{option} {pattern}: exit {} and {}, line {at}\nours   {:?}\ntheirs {:?}",
                        ours.1,
                        theirs.1,
                        a.get(at),
                        b.get(at)
                    );
                }
            }
        }
    }
}

fn version(name: &str) -> String {
    let output = Command::new(name).arg("--version").output();
    output.map_or(String::new(), |o| {
        String::from_utf8_lossy(&o.stdout).into_owned()
    })
}

/// With `-P`, GNU grep knows only ASCII letters unless the pattern begins with
/// `(*UCP)`. Its `-w` puts text in front of that, so here the text is put in by
/// hand. It also thinks a line ends at a broken byte (`^$` matches `\xFF`), so
/// patterns for a whole line go to `-E`.
fn gnu_grep(pattern: &str, option: &str, files: &[PathBuf]) -> (Vec<u8>, i32) {
    let mut command = Command::new("grep");
    command
        .env("LC_ALL", "C.UTF-8")
        .args(["-a", "--color=never"]);
    if pattern.starts_with('^') && pattern.ends_with('$') {
        command.args(["-E", "-e", pattern]);
        command.args([option].iter().filter(|o| !o.is_empty()));
    } else {
        let pattern = match option.contains('w') {
            true => format!(r"(*UCP)(?<!\w)(?:{pattern})(?!\w)"),
            false => format!("(*UCP){pattern}"),
        };
        command.args(["-P", "-e", &pattern]);
        let option = option.replace('w', "");
        command.args([&option].iter().filter(|o| o.len() > 1));
    }
    run(command.args(files))
}

fn ripgrep(pattern: &str, option: &str, files: &[PathBuf]) -> (Vec<u8>, i32) {
    let mut command = Command::new("rg");
    let fixed = "--no-config -a -j1 --no-heading --color=never --include-zero";
    command.args(fixed.split(' ')).args(["-e", pattern]);
    command.args([option].iter().filter(|o| !o.is_empty()));
    run(command.args(files))
}

#[test]
fn same_as_grep() {
    let files = files("grep");
    if version("grep").contains("GNU grep") {
        compare(&files, OPTIONS, gnu_grep);
    } else if version("rg").contains("ripgrep") {
        // It prints an empty line for an empty match.
        let options: Vec<&str> = OPTIONS
            .iter()
            .copied()
            .filter(|o| !o.contains('o'))
            .collect();
        compare(&files, &options, ripgrep);
    } else {
        eprintln!("skipped: neither GNU grep nor rg is here");
    }
}

#[test]
fn same_as_the_regex_crate_line_by_line() {
    compare(&files("regex-crate"), OPTIONS, regex_crate);
}

/// What the command should print, worked out one line at a time.
fn regex_crate(pattern: &str, option: &str, files: &[PathBuf]) -> (Vec<u8>, i32) {
    let on = |letter| option.contains(letter);
    let pattern = match on('w') {
        true => format!(r"\b{{start-half}}(?:{pattern})\b{{end-half}}"),
        false => pattern.to_string(),
    };
    let regex = regex::bytes::RegexBuilder::new(&pattern)
        .case_insensitive(on('i'))
        .build()
        .unwrap();
    let mut out = Vec::new();
    let mut picked_any = false;
    for path in files {
        let name = path.to_str().unwrap();
        let prefix = match files.len() {
            1 => String::new(),
            _ => format!("{name}:"),
        };
        let text = fs::read(path).unwrap();
        let picked: Vec<(usize, &[u8])> = text
            .split_inclusive(|&b| b == b'\n')
            .map(|line| line.strip_suffix(b"\n").unwrap_or(line))
            .enumerate()
            .filter(|(_, line)| regex.is_match(line) != on('v'))
            .collect();
        picked_any |= !picked.is_empty();
        if on('l') {
            if !picked.is_empty() {
                out.extend(format!("{name}\n").bytes());
            }
            continue;
        }
        if on('c') {
            out.extend(format!("{prefix}{}\n", picked.len()).bytes());
            continue;
        }
        for (i, line) in picked {
            let pieces: Vec<&[u8]> = match on('o') {
                true => regex.find_iter(line).map(|m| m.as_bytes()).collect(),
                false => vec![line],
            };
            for piece in pieces {
                if on('o') && piece.is_empty() {
                    continue;
                }
                out.extend(prefix.bytes());
                if on('n') {
                    out.extend(format!("{}:", i + 1).bytes());
                }
                out.extend(piece);
                out.push(b'\n');
            }
        }
    }
    (out, i32::from(!picked_any))
}

/// Nearly every character here leads to a new DFA state, so the table fills up
/// again and again until the NFA has to take over.
#[test]
fn the_answer_holds_when_the_dfa_gives_up() {
    let mut seed = 1u64;
    let mut text = String::new();
    for i in 1..400_000 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        text.push(if seed >> 63 == 0 { 'a' } else { 'b' });
        if i % 50 == 0 {
            text.push('\n');
        }
    }
    let pattern = "[ab]*a[ab]{20}a[ab]{20}a$";
    let regex = regex::Regex::new(pattern).unwrap();
    let expected: Vec<&str> = text.lines().filter(|line| regex.is_match(line)).collect();
    let output = common::pipe(&[pattern], text.as_bytes());
    let (ours, _) = common::result(&output);
    assert!(expected.len() > 100);
    assert_eq!(ours.lines().collect::<Vec<_>>(), expected);
}

#[test]
fn colour_changes_nothing_but_colour() {
    let files = files("colour");
    let strip = regex::bytes::Regex::new("\x1b\\[[0-9;]*m").unwrap();
    for pattern in PATTERNS {
        for option in ["-n", "-on", "-in", "-wn", "-won", "-vn", "-c", "-l"] {
            let search = |colour| run(lens().args([option, colour, "--", pattern]).args(&files));
            let (plain, _) = search("--color=never");
            let (coloured, _) = search("--color=always");
            let stripped = strip.replace_all(&coloured, &b""[..]);
            assert!(stripped == plain, "{option} {pattern}");
        }
    }
}
