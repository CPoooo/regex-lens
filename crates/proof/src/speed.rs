//! How fast engines find every match of everyday patterns in a long text.

use std::fmt;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

use regex_lens::testkit::Rng;

use crate::table::{thousands, Table};

const PATTERNS: [(&str, &str); 13] = [
    ("a word", "timeout"),
    ("a word that isn't there", "zeppelin"),
    ("any of four words", "timeout|refused|denied|expired"),
    ("a word in any case", "(?i)warning"),
    ("words ending in ing", r"\b\w+ing\b"),
    ("every word", r"\w+"),
    ("date", r"\d{4}-\d{2}-\d{2}"),
    ("date, by parts", r"(\d{4})-(\d{2})-(\d{2})"),
    ("IP address", r"\b\d{1,3}(?:\.\d{1,3}){3}\b"),
    ("e-mail address", r"[\w.+-]+@[\w-]+\.[a-z]{2,}"),
    ("web address", r#"https?://[^\s"]+"#),
    ("quoted text", r#""[^"\n]*""#),
    ("lines with ERROR", r"(?m)^.*ERROR.*$"),
];

const WORDS: &str = "the the the a a of of and and to to in in is was for on that with as at by \
    from it be this are or an were which had not but they one all their has when there more if \
    out up into time cache server request worker queue thread index table column record reading \
    writing running waiting building testing nothing something morning evening garden river \
    window letter paper bridge station market kitchen summer winter village mountain harbour \
    engine signal message packet socket buffer kernel module config backup restart deploy \
    release café naïve résumé Zürich";

const EVENTS: [&str; 8] = [
    "connection refused by upstream",
    "request completed",
    "timeout while waiting for a reply",
    "permission denied",
    "Warning: disk almost full",
    "session expired",
    "cache rebuilt",
    "retrying in 30 seconds",
];

const LEVELS: [&str; 8] = [
    "INFO", "INFO", "INFO", "INFO", "DEBUG", "DEBUG", "WARNING", "ERROR",
];

/// About `size` bytes of log lines and prose. Always the same for the same
/// `seed`.
pub fn text(seed: u64, size: usize) -> String {
    let words: Vec<&str> = WORDS.split_whitespace().collect();
    let mut rng = Rng::new(seed);
    let mut out = String::with_capacity(size + 1000);
    while out.len() < size {
        if rng.chance(50) {
            out += &log_line(&mut rng, &words);
        } else {
            sentence(&mut rng, &words, &mut out);
        }
        out.push('\n');
    }
    out
}

fn log_line(rng: &mut Rng, words: &[&str]) -> String {
    let (month, day) = (1 + rng.below(12), 1 + rng.below(28));
    let (hour, minute, second) = (rng.below(24), rng.below(60), rng.below(60));
    let level = rng.pick(&LEVELS);
    let event = rng.pick(&EVENTS);
    let (a, b) = (*rng.pick(words), *rng.pick(words));
    let detail = match rng.below(5) {
        0 => format!("user={a}.{b}@example.com"),
        1 => format!("url=https://example.com/{a}/{b}?id={}", rng.below(100_000)),
        2 => format!("name=\"{a} {b}\" size={}", rng.below(1_000_000)),
        _ => {
            let [x, y, z] = [(); 3].map(|()| rng.below(256));
            format!("client=10.{x}.{y}.{z} took={}ms", rng.below(5_000))
        }
    };
    format!("2026-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02} {level} {event} {detail}")
}

fn sentence(rng: &mut Rng, words: &[&str], out: &mut String) {
    for i in 0..8 + rng.below(20) {
        if i > 0 {
            *out += if rng.chance(8) { ", " } else { " " };
        }
        *out += rng.pick(words);
    }
    out.push('.');
}

/// Counts the matches in a text.
pub type Counter = Box<dyn Fn(&str) -> usize>;

/// Makes a counter for a pattern, or says why not.
pub type Build = fn(&str) -> Result<Counter, String>;

pub fn regex_lens(pattern: &str) -> Result<Counter, String> {
    let regex = regex_lens::Regex::new(pattern).map_err(|e| e.to_string())?;
    let captures = regex.group_names().len() > 1;
    Ok(Box::new(move |text| match captures {
        true => regex.captures_iter(text.as_bytes()).count(),
        false => regex.find_iter(text.as_bytes()).count(),
    }))
}

pub fn regex_crate(pattern: &str) -> Result<Counter, String> {
    let regex = regex::Regex::new(pattern).map_err(|e| e.to_string())?;
    let captures = regex.captures_len() > 1;
    Ok(Box::new(move |text| match captures {
        true => regex.captures_iter(text).count(),
        false => regex.find_iter(text).count(),
    }))
}

/// What one engine did with one pattern.
struct Run {
    matches: usize,
    seconds: f64,
}

pub struct Report {
    bytes: usize,
    engines: Vec<String>,
    /// For each pattern, one entry for each engine.
    runs: Vec<Vec<Result<Run, String>>>,
}

/// Times each engine, and Python's if it is installed, on `text`.
pub fn run(engines: &[(&str, Build)], text: &str) -> std::io::Result<Report> {
    let python = Python::new(text)?;
    let mut names: Vec<String> = engines.iter().map(|e| e.0.to_string()).collect();
    names.extend(python.as_ref().map(|_| "Python re".to_string()));
    let runs = PATTERNS.iter().map(|(_, pattern)| {
        let own = engines.iter().map(|(_, build)| time(*build, pattern, text));
        let python = python.iter().map(|python| python.time(pattern));
        own.chain(python).collect()
    });
    Ok(Report {
        bytes: text.len(),
        runs: runs.collect(),
        engines: names,
    })
}

/// The best of three passes over the text.
fn time(build: Build, pattern: &str, text: &str) -> Result<Run, String> {
    let count = build(pattern)?;
    let passes = (0..3).map(|_| {
        let started = Instant::now();
        let matches = count(text);
        Run {
            matches,
            seconds: started.elapsed().as_secs_f64(),
        }
    });
    let best = passes.min_by(|a, b| a.seconds.total_cmp(&b.seconds));
    Ok(best.expect("three passes"))
}

/// Python reads the text from a file, which goes when this does.
struct Python {
    file: std::path::PathBuf,
}

const PYTHON: &str = "import re, sys, time
text = open(sys.argv[1], encoding='utf-8', newline='').read()
p = re.compile(sys.argv[2])
a = time.perf_counter()
n = sum(1 for _ in p.finditer(text))
print(n, time.perf_counter() - a)";

impl Python {
    fn new(text: &str) -> std::io::Result<Option<Python>> {
        if Command::new("python3").arg("--version").output().is_err() {
            return Ok(None);
        }
        let name = format!("regex-lens-speed-{}.txt", std::process::id());
        let file = std::env::temp_dir().join(name);
        std::fs::write(&file, text)?;
        Ok(Some(Python { file }))
    }

    fn time(&self, pattern: &str) -> Result<Run, String> {
        let file: &Path = &self.file;
        let output = Command::new("python3")
            .args(["-I", "-c", PYTHON])
            .args([file.as_os_str(), pattern.as_ref()])
            .output()
            .map_err(|e| e.to_string())?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        let parsed = stdout.trim().split_once(' ').and_then(|(n, s)| {
            Some(Run {
                matches: n.parse().ok()?,
                seconds: s.parse().ok()?,
            })
        });
        parsed.ok_or_else(|| "no answer from python3".to_string())
    }
}

impl Drop for Python {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.file);
    }
}

impl Report {
    /// Patterns on which the engines count different numbers of matches.
    pub fn disagreements(&self) -> Vec<&'static str> {
        let differ = |runs: &&Vec<Result<Run, String>>| {
            let mut counts = runs.iter().flatten().map(|run| run.matches);
            let first = counts.next();
            counts.any(|n| Some(n) != first)
        };
        let all = PATTERNS.iter().zip(&self.runs);
        all.filter(|(_, runs)| differ(runs))
            .map(|(p, _)| p.1)
            .collect()
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let size = self.bytes as f64 / 1e6;
        writeln!(
            f,
            "Finding every match in {size:.0} MB, in MB per second.\n"
        )?;
        let head = ["looking for", "pattern", "matches"].map(String::from);
        let mut table = Table::new(head.into_iter().chain(self.engines.iter().cloned()));
        for ((name, pattern), runs) in PATTERNS.iter().zip(&self.runs) {
            let matches = runs.iter().flatten().next().map_or(0, |run| run.matches);
            let speeds = runs.iter().map(|run| match run {
                Ok(run) => thousands((size / run.seconds).round() as usize),
                Err(_) => "refused".to_string(),
            });
            let row = [name.to_string(), pattern.to_string(), thousands(matches)];
            table.row(row.into_iter().chain(speeds));
        }
        write!(f, "{table}")?;
        for pattern in self.disagreements() {
            writeln!(f, "\nThe engines count different matches for {pattern}")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pattern_but_one_finds_something() {
        let text = text(1, 200_000);
        assert!((200_000..201_000).contains(&text.len()));
        for (name, pattern) in PATTERNS {
            let found = regex_crate(pattern).unwrap()(&text);
            assert_eq!(found == 0, name.contains("isn't there"), "{name}");
        }
    }
}
