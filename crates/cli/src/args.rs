//! Reads the command line.

use std::ffi::OsString;

pub const HELP: &str = "\
lens finds lines that match a pattern, and explains patterns.

  lens [OPTIONS] PATTERN [PATH...]
  lens explain [-i] [--color WHEN] PATTERN [TEXT]

With no PATH it reads piped input, or else the current folder. `-` is piped
input. In folders it skips hidden entries, `target`, `node_modules`, symbolic
links and files that look binary.

  -i, --ignore-case         ignore case
  -w, --word-regexp         match whole words only
  -v, --invert-match        pick the lines that don't match
  -n, --line-number         print line numbers
  -c, --count               print how many lines were picked in each file
  -l, --files-with-matches  print only the names of files with a picked line
  -o, --only-matching       print each match on its own line
      --color WHEN          auto (the default), always or never
      --stats               print bytes, lines, time and DFA states to stderr
  -h, --help                print this
      --                    end of options, for a PATTERN that begins with `-`
                            or is the word `explain`

A pattern is held against one line at a time, so `^` and `$` mean the line's
ends. In a file with Windows line ends the \\r is part of the line.

Exit status: 0 if a line was picked, 1 if none was, 2 if something went wrong.
";

#[derive(Debug, PartialEq, Eq)]
pub struct Args {
    /// `lens explain`, not a search.
    pub explain: bool,
    pub pattern: String,
    /// The paths to search, or at most one text to explain.
    pub rest: Vec<OsString>,
    pub options: Options,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Options {
    pub ignore_case: bool,
    pub words: bool,
    pub invert: bool,
    pub line_numbers: bool,
    pub count: bool,
    pub names_only: bool,
    pub only_matching: bool,
    pub stats: bool,
    pub color: Color,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Color {
    #[default]
    Auto,
    Always,
    Never,
}

impl Options {
    /// Turns on the option with this name, long or short. False if there is
    /// none.
    fn set(&mut self, name: &str) -> bool {
        let option = match name {
            "i" | "ignore-case" => &mut self.ignore_case,
            "w" | "word-regexp" => &mut self.words,
            "v" | "invert-match" => &mut self.invert,
            "n" | "line-number" => &mut self.line_numbers,
            "c" | "count" => &mut self.count,
            "l" | "files-with-matches" => &mut self.names_only,
            "o" | "only-matching" => &mut self.only_matching,
            "stats" => &mut self.stats,
            _ => return false,
        };
        *option = true;
        true
    }
}

/// Reads the arguments that follow the program's name. `None` asks for help.
pub fn parse(mut args: Vec<OsString>) -> Result<Option<Args>, String> {
    let explain = args.first().is_some_and(|a| a == "explain");
    if explain {
        args.remove(0);
    } else if args.is_empty() {
        return Ok(None);
    }
    let Some((options, mut rest)) = split(args)? else {
        return Ok(None);
    };
    if rest.is_empty() {
        return Err("no pattern given".into());
    }
    let pattern = rest.remove(0).into_string();
    let pattern = pattern.map_err(|_| "the pattern is not valid UTF-8")?;
    let Options {
        ignore_case, color, ..
    } = options;
    let allowed = Options {
        ignore_case,
        color,
        ..Options::default()
    };
    if explain && options != allowed {
        return Err("explain takes no options but -i and --color".into());
    }
    if explain && rest.len() > 1 {
        return Err("explain takes one pattern and one text; put quotes around them".into());
    }
    Ok(Some(Args {
        explain,
        pattern,
        rest,
        options,
    }))
}

/// Separates the options from everything else. `None` if help was asked for.
fn split(args: Vec<OsString>) -> Result<Option<(Options, Vec<OsString>)>, String> {
    let mut options = Options::default();
    let mut rest = Vec::new();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let name = match arg.to_str() {
            Some("--") => {
                rest.extend(args);
                break;
            }
            Some(name) if name.len() > 1 && name.starts_with('-') => name,
            _ => {
                rest.push(arg);
                continue;
            }
        };
        if let Some(long) = name.strip_prefix("--") {
            if long == "help" {
                return Ok(None);
            } else if long == "color" {
                let when = args.next().ok_or("--color needs a value")?;
                options.color = color(&when.to_string_lossy())?;
            } else if let Some(when) = long.strip_prefix("color=") {
                options.color = color(when)?;
            } else if long.len() == 1 || !options.set(long) {
                return Err(format!("there is no option {name}"));
            }
            continue;
        }
        for letter in name[1..].chars() {
            if letter == 'h' {
                return Ok(None);
            }
            if !options.set(letter.encode_utf8(&mut [0; 4])) {
                return Err(format!("there is no option -{letter}"));
            }
        }
    }
    Ok(Some((options, rest)))
}

fn color(when: &str) -> Result<Color, String> {
    match when {
        "auto" => Ok(Color::Auto),
        "always" => Ok(Color::Always),
        "never" => Ok(Color::Never),
        _ => Err(format!("--color is auto, always or never, not {when}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(args: &[&str]) -> Result<Option<Args>, String> {
        parse(args.iter().map(OsString::from).collect())
    }

    fn search(args: &[&str]) -> Args {
        let args = read(args).unwrap().unwrap();
        assert!(!args.explain);
        args
    }

    #[test]
    fn options_can_be_joined_and_can_follow_the_pattern() {
        let s = search(&["-in", "a", "src", "--color", "always", "-", "-o"]);
        let options = Options {
            ignore_case: true,
            line_numbers: true,
            only_matching: true,
            color: Color::Always,
            ..Options::default()
        };
        assert_eq!((s.pattern.as_str(), s.options), ("a", options));
        assert_eq!(s.rest, ["src", "-"]);
    }

    #[test]
    fn two_dashes_end_the_options() {
        let s = search(&["-c", "--", "-v", "--"]);
        assert_eq!((s.pattern.as_str(), s.options.invert), ("-v", false));
        assert_eq!(s.rest, ["--"]);
        assert_eq!(search(&["--", "explain"]).pattern, "explain");
    }

    #[test]
    fn mistakes_are_named() {
        let cases: &[(&[&str], &str)] = &[
            (&["-n"], "no pattern given"),
            (&["-nz", "a"], "there is no option -z"),
            (&["--i", "a"], "there is no option --i"),
            (&["--color"], "--color needs a value"),
            (&["explain"], "no pattern given"),
            (
                &["explain", "-v", "a"],
                "explain takes no options but -i and --color",
            ),
        ];
        for (args, message) in cases {
            assert_eq!(read(args), Err(message.to_string()), "{args:?}");
        }
        assert_eq!(read(&[]), Ok(None));
        assert_eq!(read(&["a", "-nh"]), Ok(None));
    }
}
