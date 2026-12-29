//! `lens`, the command: searches files, and explains patterns.

#![forbid(unsafe_code)]

mod args;
mod chart;
mod explain;
mod files;
mod matcher;
mod paint;
mod search;

use std::fmt;
use std::io::{self, Write};
use std::process::ExitCode;

use regex_lens::{Error, Flags, Options, Regex};

const PICKED: u8 = 0;
const NOT_PICKED: u8 = 1;
const FAILED: u8 = 2;

fn main() -> ExitCode {
    let status = match args::parse(std::env::args_os().skip(1).collect()) {
        Ok(None) => io::stdout()
            .write_all(args::HELP.as_bytes())
            .map(|()| PICKED),
        Ok(Some(args)) => {
            let run = if args.explain {
                explain::run
            } else {
                search::run
            };
            run(&args).unwrap_or_else(|e| {
                warn(format_args!("{}", point_at(&args.pattern, &e)));
                Ok(FAILED)
            })
        }
        Err(message) => {
            warn(format_args!("lens: {message}\nTry lens --help"));
            Ok(FAILED)
        }
    };
    match status {
        Ok(status) => ExitCode::from(status),
        // Whoever was reading has seen enough.
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(e) => {
            warn(format_args!("lens: can't write the output: {e}"));
            ExitCode::from(FAILED)
        }
    }
}

fn compile_pattern(pattern: &str, ignore_case: bool) -> Result<Regex, Error> {
    let options = Options {
        flags: Flags {
            ignore_case,
            ..Flags::default()
        },
        ..Options::default()
    };
    Regex::with_options(pattern, options)
}

/// Prints a line to stderr. If that can't be done there is no one to tell.
fn warn(message: fmt::Arguments) {
    let _ = writeln!(io::stderr(), "{message}");
}

/// The line of the pattern where the fault begins, carets under the fault, and
/// what it is.
fn point_at(pattern: &str, e: &Error) -> String {
    let line_start = pattern[..e.span.start].rfind('\n').map_or(0, |n| n + 1);
    let line = pattern[line_start..].split('\n').next().unwrap_or("");
    let line_end = line_start + line.len();
    let shown: String = line
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let width = |from: usize, to: usize| pattern[from..to].chars().count();
    let before = width(line_start, e.span.start);
    let under = width(e.span.start, e.span.end.clamp(e.span.start, line_end));
    let carets = "^".repeat(under.max(1));
    format!("  {shown}\n  {:before$}{carets}\nlens: {}", "", e.message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn carets_count_characters_and_stay_on_the_line() {
        let e = regex_lens::Regex::new("é\nüü(").unwrap_err();
        assert_eq!(
            point_at("é\nüü(", &e),
            format!("  üü(\n    ^\nlens: {}", e.message)
        );
    }
}
