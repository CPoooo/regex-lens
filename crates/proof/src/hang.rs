//! Patterns that make backtracking engines hang, timed on growing texts.

use std::fmt::{self, Write};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use regex_lens::Flags;

use crate::engine::Maker;
use crate::table::{seconds, thousands, Table};

/// A pattern and a text that take a backtracking engine a long time.
///
/// Each text has every character the pattern can't do without. Perl looks for
/// those first and, not finding one, would answer without running the pattern.
pub struct Trap {
    pub name: &'static str,
    /// The pattern for size `n`. Most ignore it.
    pub pattern: fn(usize) -> String,
    pub text: fn(usize) -> String,
    pub sizes: &'static [usize],
}

const EXPONENTIAL: &[usize] = &[10, 15, 20, 25, 30, 35, 100, 1_000, 10_000, 100_000];

pub const TRAPS: [Trap; 6] = [
    Trap {
        name: "nested repeat",
        pattern: |_| "(a+)+$".into(),
        text: |n| "a".repeat(n) + "!",
        sizes: EXPONENTIAL,
    },
    Trap {
        name: "same choice twice",
        pattern: |_| "(a|a)*b".into(),
        text: |n| "a".repeat(n) + "!b",
        sizes: EXPONENTIAL,
    },
    Trap {
        name: "n optional, n required",
        pattern: |n| format!("(a?){{{n}}}a{{{n}}}"),
        text: |n| "a".repeat(n),
        sizes: &[5, 10, 15, 20, 25, 30, 50, 100, 200],
    },
    Trap {
        name: "two ways to split",
        pattern: |_| "(x+x+)+y".into(),
        text: |n| "x".repeat(n) + "!y",
        sizes: EXPONENTIAL,
    },
    Trap {
        name: "five wildcards",
        pattern: |_| "(.*)(.*)(.*)(.*)(.*)x".into(),
        text: |n| "a".repeat(n) + "\nx",
        sizes: &[10, 20, 50, 100, 200, 500, 1_000, 10_000, 100_000],
    },
    // Published by OWASP as an example of a validator seen in the wild.
    Trap {
        name: "e-mail validator",
        pattern: |_| {
            let local = r"^([a-zA-Z0-9])(([\-.]|[_]+)?([a-zA-Z0-9]+))*";
            let domain = r"(@){1}[a-z0-9]+[.]{1}(([a-z]{2,3})|([a-z]{2,3}[.]{1}[a-z]{2,3}))$";
            format!("{local}{domain}")
        },
        text: |n| "a".repeat(n) + "!@b.com",
        sizes: EXPONENTIAL,
    },
];

/// A backtracking engine that runs as its own process, so it can be stopped.
struct Rival {
    name: &'static str,
    program: &'static str,
    version: &'static [&'static str],
    /// How to run [`Rival::script`]. The pattern and the text come after it.
    options: &'static [&'static str],
    /// Prints how many seconds one search took.
    script: &'static str,
}

const RIVALS: [Rival; 3] = [
    Rival {
        name: "Python re",
        program: "python3",
        version: &["--version"],
        options: &["-I", "-c"],
        script: "import re, sys, time
p, t = re.compile(sys.argv[1]), sys.argv[2]
a = time.perf_counter()
p.search(t)
print(time.perf_counter() - a)",
    },
    Rival {
        name: "Node RegExp",
        program: "node",
        version: &["--version"],
        options: &["-e"],
        script: "const [p, t] = process.argv.slice(1);
const re = new RegExp(p);
const a = process.hrtime.bigint();
re.test(t);
console.log(Number(process.hrtime.bigint() - a) / 1e9);",
    },
    Rival {
        name: "Perl",
        program: "perl",
        version: &["-e", "print $^V"],
        options: &["-MTime::HiRes=time", "-e"],
        script: "my ($p, $t) = @ARGV;
my $re = qr/$p/;
my $a = time;
$t =~ $re;
printf '%.9f', time - $a;",
    },
];

/// How one search went.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Took {
    Seconds(f64),
    /// Stopped at the time limit.
    TooLong,
    /// The engine gave an error.
    Failed,
    /// Not tried, because a shorter text already took too long.
    Skipped,
}

pub struct Report {
    limit: Duration,
    /// Name and version of each engine. The first is the one under test.
    engines: Vec<(String, String)>,
    results: Vec<TrapResult>,
}

struct TrapResult {
    trap: &'static Trap,
    /// For each engine, one entry for each size.
    times: Vec<Vec<Took>>,
}

/// Times `ours` in this process and each backtracking engine found on this
/// machine in processes of their own, each stopped after `limit`.
pub fn run(ours: &dyn Maker, limit: Duration) -> Report {
    let rivals: Vec<(&Rival, String)> = RIVALS
        .iter()
        .filter_map(|rival| Some((rival, rival.find_version()?)))
        .collect();
    let mut engines = vec![(ours.name().to_string(), String::new())];
    engines.extend(rivals.iter().map(|(r, v)| (r.name.to_string(), v.clone())));

    let results = TRAPS.iter().map(|trap| {
        let ours = trap.sizes.iter().map(|&n| time_ours(ours, trap, n));
        let mut times = vec![ours.collect()];
        times.extend(rivals.iter().map(|(rival, _)| rival.time_all(trap, limit)));
        TrapResult { trap, times }
    });
    Report {
        limit,
        results: results.collect(),
        engines,
    }
}

/// The best of five first searches, each with a newly made engine: nothing
/// learned from one text helps with the next.
fn time_ours(maker: &dyn Maker, trap: &Trap, n: usize) -> Took {
    let (pattern, text) = ((trap.pattern)(n), (trap.text)(n));
    let mut best = f64::MAX;
    for _ in 0..5 {
        let Ok(engine) = maker.make(&pattern, Flags::default()) else {
            return Took::Failed;
        };
        let started = Instant::now();
        std::hint::black_box(engine.is_match(text.as_bytes()));
        best = best.min(started.elapsed().as_secs_f64());
    }
    Took::Seconds(best)
}

impl Rival {
    /// `None` if it isn't installed.
    fn find_version(&self) -> Option<String> {
        let out = Command::new(self.program)
            .args(self.version)
            .output()
            .ok()?;
        let version = String::from_utf8_lossy(&out.stdout);
        let number = version.trim().rsplit(' ').next()?.trim_start_matches('v');
        out.status.success().then(|| number.to_string())
    }

    fn time_all(&self, trap: &Trap, limit: Duration) -> Vec<Took> {
        let mut over = false;
        let time = |&n: &usize| {
            if over {
                return Took::Skipped;
            }
            let took = self.time(&(trap.pattern)(n), &(trap.text)(n), limit);
            over = took == Took::TooLong;
            took
        };
        trap.sizes.iter().map(time).collect()
    }

    fn time(&self, pattern: &str, text: &str, limit: Duration) -> Took {
        /// Allowance for the process to start.
        const START: Duration = Duration::from_secs(1);
        let child = Command::new(self.program)
            .args(self.options)
            .args([self.script, pattern, text])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn();
        let Ok(mut child) = child else {
            return Took::Failed;
        };
        let started = Instant::now();
        while started.elapsed() < limit + START {
            match child.try_wait() {
                Ok(Some(_)) => return read_time(child, limit),
                Ok(None) => std::thread::sleep(Duration::from_millis(2)),
                Err(_) => break,
            }
        }
        // It may have ended just now, so there may be nothing left to stop.
        let _ = child.kill();
        let _ = child.wait();
        Took::TooLong
    }
}

fn read_time(child: std::process::Child, limit: Duration) -> Took {
    let output = child.wait_with_output().ok();
    let seconds = output.and_then(|o| String::from_utf8(o.stdout).ok()?.trim().parse().ok());
    match seconds {
        Some(s) if s > limit.as_secs_f64() => Took::TooLong,
        Some(s) => Took::Seconds(s),
        None => Took::Failed,
    }
}

impl Report {
    /// The numbers for drawing a chart.
    pub fn to_json(&self) -> String {
        let limit = self.limit.as_secs_f64();
        let mut out = format!("{{\n  \"limit_seconds\": {limit},\n  \"engines\": [\n");
        let engines = self.engines.iter().map(|(name, version)| {
            let (name, version) = (quote(name), quote(version));
            format!("    {{ \"name\": {name}, \"version\": {version} }}")
        });
        out += &engines.collect::<Vec<_>>().join(",\n");
        out += "\n  ],\n  \"traps\": [\n";
        let traps: Vec<String> = self.results.iter().map(|r| self.trap_json(r)).collect();
        out + &traps.join(",\n") + "\n  ]\n}\n"
    }

    fn trap_json(&self, result: &TrapResult) -> String {
        let trap = result.trap;
        let list = |items: Vec<String>| format!("[{}]", items.join(", "));
        let times = self.engines.iter().zip(&result.times).map(|(e, times)| {
            let times = times.iter().map(|took| match took {
                Took::Seconds(s) => format!("{s:.9}"),
                Took::TooLong => "\"too long\"".to_string(),
                Took::Failed => "\"failed\"".to_string(),
                Took::Skipped => "null".to_string(),
            });
            format!("        {}: {}", quote(&e.0), list(times.collect()))
        });
        let mut out = String::from("    {\n");
        let fields = [
            ("name", quote(trap.name)),
            ("pattern", quote(&shown_pattern(trap))),
            ("text", quote(&shown_text(trap))),
            (
                "sizes",
                list(trap.sizes.iter().map(usize::to_string).collect()),
            ),
        ];
        for (key, value) in fields {
            let _ = writeln!(out, "      \"{key}\": {value},");
        }
        let times = times.collect::<Vec<_>>().join(",\n");
        out + &format!("      \"seconds\": {{\n{times}\n      }}\n    }}")
    }
}

/// The pattern, with `n` where it depends on the size.
fn shown_pattern(trap: &Trap) -> String {
    (trap.pattern)(12_345).replace("12345", "n")
}

/// `aaa...a!`
fn shown_text(trap: &Trap) -> String {
    let text = (trap.text)(3);
    let (repeated, end) = text.split_at(3);
    format!("{repeated}...{}{}", &repeated[..1], end.escape_debug())
}

fn quote(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            c if c.is_control() => out += &format!("\\u{:04x}", u32::from(c)),
            c => out.push(c),
        }
    }
    out + "\""
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let limit = self.limit.as_secs_f64();
        writeln!(
            f,
            "Time for one search. n is how often the first letter of the text repeats."
        )?;
        writeln!(f, "Each engine but the first is stopped after {limit} s.\n")?;
        for result in &self.results {
            let trap = result.trap;
            let (pattern, text) = (shown_pattern(trap), shown_text(trap));
            writeln!(f, "{}: {pattern} on {text}", trap.name)?;
            let names = self.engines.iter().map(|(n, v)| format!("{n} {v}"));
            let names = names.map(|n| n.trim_end().to_string());
            let mut table = Table::new(["n".to_string()].into_iter().chain(names));
            for (i, &n) in trap.sizes.iter().enumerate() {
                let times = result.times.iter().map(|times| match times[i] {
                    Took::Seconds(s) => seconds(s),
                    Took::TooLong => format!("over {limit} s"),
                    Took::Failed => "error".to_string(),
                    Took::Skipped => String::new(),
                });
                table.row([thousands(n)].into_iter().chain(times));
            }
            writeln!(f, "{table}")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn traps_are_shown_with_n_for_the_size() {
        assert_eq!(shown_pattern(&TRAPS[2]), "(a?){n}a{n}");
        assert_eq!(shown_pattern(&TRAPS[0]), "(a+)+$");
        assert_eq!(shown_text(&TRAPS[0]), "aaa...a!");
        assert_eq!(shown_text(&TRAPS[4]), r"aaa...a\nx");
    }

    #[test]
    fn quotes() {
        assert_eq!(quote("\\d\"\n"), r#""\\d\"\u000a""#);
    }
}
