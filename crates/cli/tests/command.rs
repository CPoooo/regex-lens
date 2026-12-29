//! What the command does around a search: folders, pipes, errors, colour.

mod common;

use std::fs;
use std::io::Read;
use std::process::Stdio;

use common::{folder, lens, pipe, result};

#[test]
fn folders_are_walked_in_order_without_what_is_not_source() {
    let root = folder("walk");
    let files = [
        "b.txt",
        "a/z.txt",
        "a/b/deep.txt",
        "a.txt",
        ".hidden",
        ".git/config",
        "target/built",
        "a/node_modules/x.js",
        "src/target",
    ];
    for file in files {
        let path = root.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "hit\n").unwrap();
    }
    fs::write(root.join("binary"), b"hit\n\0\n").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&root, root.join("loop")).unwrap();

    let search = |args: &[&str]| result(&lens().current_dir(&root).args(args).output().unwrap());
    let expected = "./a/b/deep.txt\n./a/z.txt\n./a.txt\n./b.txt\n./src/target\n";
    assert_eq!(search(&["-l", "hit", "."]), (expected.into(), 0));
    // What is named is searched, whatever it is.
    assert_eq!(search(&["hit", "binary"]), ("hit\n".into(), 0));
    assert_eq!(search(&["hit", "target"]), ("target/built:hit\n".into(), 0));
}

#[test]
fn a_file_that_cannot_be_read_is_reported_and_the_rest_searched() {
    let root = folder("missing");
    fs::write(root.join("here"), "hit\n").unwrap();
    let mut search = lens();
    let output = search.current_dir(&root).args(["hit", "gone", "here"]);
    let output = output.output().unwrap();
    assert_eq!(result(&output), ("here:hit\n".into(), 2));
    let errors = String::from_utf8(output.stderr).unwrap();
    assert!(errors.starts_with("lens: gone: "), "{errors}");
    assert_eq!(errors.lines().count(), 1);
}

#[test]
fn piped_input_is_searched_without_a_name() {
    assert_eq!(result(&pipe(&["b"], b"a\nb")), ("b\n".into(), 0));
    assert_eq!(result(&pipe(&["c"], b"a\nb")), (String::new(), 1));
    let named = result(&pipe(&["-c", "b", "-", "/dev/null"], b"a\nb"));
    assert_eq!(named, ("(standard input):1\n/dev/null:0\n".into(), 0));
}

#[test]
fn a_reader_that_leaves_early_is_no_error() {
    let text = folder("pipe").join("text");
    fs::write(&text, "line\n".repeat(500_000)).unwrap();
    let mut child = lens()
        .arg("line")
        .arg(&text)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut first = [0; 5];
    let mut output = child.stdout.take().unwrap();
    output.read_exact(&mut first).unwrap();
    drop(output);
    let done = child.wait_with_output().unwrap();
    assert!(done.status.success());
    assert_eq!(String::from_utf8(done.stderr).unwrap(), "");
}

#[test]
fn groups_have_their_own_colours() {
    let output = pipe(
        &["-n", "--color=always", r"(\d+)-((\d)\d)"],
        b"on 2026-12!\n",
    );
    let shown = result(&output)
        .0
        .replace("\x1b[m", ">")
        .replace("\x1b[", "<");
    assert_eq!(
        shown,
        "<32m1><36m:>on <1;32m2026><1;31m-><1;33m1><1;34m2>!\n"
    );
}

#[test]
fn a_bad_pattern_is_shown_with_the_fault_marked() {
    let cases = [
        ("a(b", "  a(b\n   ^\nlens: this ( is never closed\n"),
        (
            "é[z-a]",
            "  é[z-a]\n    ^^^\nlens: this range runs backwards\n",
        ),
    ];
    for (pattern, message) in cases {
        for args in [&["-w", pattern][..], &["explain", pattern]] {
            let output = lens().args(args).output().unwrap();
            assert_eq!(result(&output), (String::new(), 2));
            assert_eq!(String::from_utf8(output.stderr).unwrap(), message);
        }
    }
}

#[test]
fn bad_options_say_where_to_look() {
    let output = lens().args(["-z", "a"]).output().unwrap();
    assert_eq!(result(&output), (String::new(), 2));
    let message = "lens: there is no option -z\nTry lens --help\n";
    assert_eq!(String::from_utf8(output.stderr).unwrap(), message);
}

#[test]
fn help_is_printed_when_there_is_nothing_else_to_do() {
    let (help, status) = result(&lens().output().unwrap());
    assert_eq!(status, 0);
    assert_eq!(help, result(&lens().arg("-h").output().unwrap()).0);
    assert!(help.lines().all(|line| line.len() <= 80));
}

#[test]
fn stats_go_to_stderr() {
    let output = pipe(&["--stats", "a"], b"a\nb\na");
    assert_eq!(result(&output), ("a\na\n".into(), 0));
    let stats = String::from_utf8(output.stderr).unwrap();
    let start = "5 bytes in 1 files, 2 lines picked, ";
    assert!(
        stats.starts_with(start) && stats.ends_with(" DFA states\n"),
        "{stats}"
    );
}
