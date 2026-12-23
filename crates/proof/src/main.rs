//! `proof`: checks and times regex-lens from the command line.

use std::process::ExitCode;
use std::str::FromStr;
use std::time::Duration;

use proof::diff::{self, Plan};
use proof::engine::{Lens, Maker};
use proof::rust_regex::RustRegex;
use proof::{hang, speed, suite};

const USAGE: &str = "\
Checks regex-lens against engines and suites it did not come from.

proof fuzz [--seconds 30] [--seed 1] [--threads 1]
    Random patterns and texts, compared with the regex crate.
proof suite
    The regex crate's own test suite.
proof hang [--limit 2] [--out docs/hang.json]
    Patterns that make backtracking engines hang, against Python, Node and Perl.
    --limit is in seconds. The numbers are also written to --out.
proof speed [--megabytes 20] [--seed 1]
    Everyday patterns on a long text, against the regex crate and Python.

--stand-in    test the regex crate in place of regex-lens, to check the checks
";

fn main() -> ExitCode {
    match run(std::env::args().skip(1).collect()) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::from(2)
        }
    }
}

/// Whether everything the command checked was right.
fn run(mut args: Vec<String>) -> Result<bool, String> {
    let stand_in = args.iter().position(|a| a == "--stand-in");
    let stand_in = stand_in.map(|at| args.remove(at)).is_some();
    let ours: &dyn Maker = if stand_in { &RustRegex } else { &Lens };
    if args.is_empty() || args.iter().any(|a| a == "--help" || a == "-h") {
        print!("{USAGE}");
        return Ok(true);
    }
    let command = args.remove(0);
    let mut options = Options(args);
    match command.as_str() {
        "fuzz" => {
            let seconds = options.take("--seconds", 30)?;
            let seed = options.take("--seed", 1)?;
            let threads = options.take("--threads", 1)?;
            options.finish()?;
            Ok(fuzz(ours, seconds, seed, threads))
        }
        "suite" => {
            options.finish()?;
            let report = suite::run(ours);
            print!("{report}");
            Ok(report.failures.is_empty() && report.passed > 0)
        }
        "hang" => {
            let limit = options.take("--limit", 2)?;
            let out = options.take("--out", "docs/hang.json".to_string())?;
            options.finish()?;
            let report = hang::run(ours, Duration::from_secs(limit));
            print!("{report}");
            std::fs::write(&out, report.to_json()).map_err(|e| format!("{out}: {e}"))?;
            Ok(true)
        }
        "speed" => {
            let megabytes: usize = options.take("--megabytes", 20)?;
            let seed = options.take("--seed", 1)?;
            options.finish()?;
            let lens: (&str, speed::Build) = ("regex-lens", speed::regex_lens);
            let mut engines = vec![lens, ("regex crate", speed::regex_crate)];
            engines.drain(..usize::from(stand_in));
            let text = speed::text(seed, megabytes * 1_000_000);
            let report = speed::run(&engines, &text).map_err(|e| e.to_string())?;
            print!("{report}");
            Ok(report.disagreements().is_empty())
        }
        other => Err(format!("no command {other:?}\n\n{USAGE}")),
    }
}

fn fuzz(ours: &dyn Maker, seconds: u64, seed: u64, threads: usize) -> bool {
    // Panics are caught and reported with the pattern that caused them.
    std::panic::set_hook(Box::new(|_| {}));
    let plan = Plan {
        threads,
        ..Plan::time(seed, Duration::from_secs(seconds))
    };
    println!("seed {seed}, {seconds} s, threads: {threads}\n");
    let report = diff::run(ours, &RustRegex, &plan);
    print!("{report}");
    report.differences.is_empty() && report.total().matched > 0
}

/// `--name value` pairs not yet read.
struct Options(Vec<String>);

impl Options {
    fn take<T: FromStr>(&mut self, name: &str, default: T) -> Result<T, String> {
        let Some(at) = self.0.iter().position(|a| a == name) else {
            return Ok(default);
        };
        let value = self.0.get(at + 1).ok_or(format!("{name} needs a value"))?;
        let value = value.parse().map_err(|_| format!("{name}: {value:?}?"))?;
        self.0.drain(at..at + 2);
        Ok(value)
    }

    fn finish(self) -> Result<(), String> {
        match self.0.first() {
            Some(extra) => Err(format!("what is {extra:?}?\n\n{USAGE}")),
            None => Ok(()),
        }
    }
}
