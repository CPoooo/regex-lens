//! `lens PATTERN`: goes through files and prints the lines it picks.

use std::cell::Cell;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, BufWriter, IsTerminal, Read, StdoutLock, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::Instant;

use regex_lens::Error;

use crate::args::{Args, Options};
use crate::files::{read, walk};
use crate::matcher::Matcher;
use crate::paint::{Paint, LINE_NUMBER, PATH, SEPARATOR};
use crate::{warn, FAILED, NOT_PICKED, PICKED};

/// Runs a whole search and gives the exit status. The inner error is for
/// writing; files that can't be read are reported and passed over.
pub fn run(args: &Args) -> Result<io::Result<u8>, Error> {
    let options = args.options;
    let matcher = Matcher::new(&args.pattern, options.ignore_case, options.words)?;
    Ok(search(&matcher, &args.rest, options))
}

fn search(matcher: &Matcher, paths: &[OsString], options: Options) -> io::Result<u8> {
    let began = Instant::now();
    let failed = Cell::new(false);
    let complain = |path: &Path, e: io::Error| {
        failed.set(true);
        warn(format_args!("lens: {}: {e}", path.display()));
    };
    let (sources, show_names) = sources(paths, complain);
    let mut picker = Picker {
        matcher,
        options,
        show_names,
        paint: Paint::new(options.color),
        out: BufWriter::with_capacity(1 << 16, io::stdout().lock()),
        files: 0,
        bytes: 0,
        lines: 0,
        line_number: 1,
        counted: 0,
    };
    let mut text = Vec::new();
    for source in &sources {
        match source
            .open()
            .and_then(|f| read(f, &mut text, source.walked))
        {
            Ok(true) => picker.search(source, &text)?,
            Ok(false) => {}
            Err(e) => complain(&source.path, e),
        }
    }
    picker.out.flush()?;
    if options.stats {
        let seconds = began.elapsed().as_secs_f64();
        warn(format_args!(
            "{} bytes in {} files, {} lines picked, {:.1} ms ({:.0} MB/s), {} DFA states",
            picker.bytes,
            picker.files,
            picker.lines,
            seconds * 1e3,
            picker.bytes as f64 / seconds / 1e6,
            matcher.dfa_states(),
        ));
    }
    Ok(match (failed.get(), picker.lines) {
        (true, _) => FAILED,
        (false, 0) => NOT_PICKED,
        (false, _) => PICKED,
    })
}

/// Something to search. The path `-` is piped input.
struct Source {
    path: PathBuf,
    /// Found in a folder, so passed over if it is binary.
    walked: bool,
}

impl Source {
    fn open(&self) -> io::Result<Box<dyn Read>> {
        Ok(match self.path == Path::new("-") {
            true => Box::new(io::stdin().lock()),
            false => Box::new(File::open(&self.path)?),
        })
    }

    fn name(&self) -> &[u8] {
        match self.path.as_os_str().as_encoded_bytes() {
            b"-" => b"(standard input)",
            name => name,
        }
    }
}

/// What to search, and whether to print names: only a single file or piped
/// input goes without.
fn sources(paths: &[OsString], complain: impl Fn(&Path, io::Error)) -> (Vec<Source>, bool) {
    let source = |walked| move |path| Source { path, walked };
    if paths.is_empty() && io::stdin().is_terminal() {
        let files = walk(Path::new("."), complain).into_iter();
        let short = files.map(|path| path.strip_prefix(".").unwrap_or(&path).to_path_buf());
        return (short.map(source(true)).collect(), true);
    }
    let piped = [OsString::from("-")];
    let paths = if paths.is_empty() { &piped } else { paths };
    let mut show_names = paths.len() > 1;
    let mut sources = Vec::new();
    for path in paths.iter().map(PathBuf::from) {
        if path != Path::new("-") && fs::metadata(&path).is_ok_and(|m| m.is_dir()) {
            show_names = true;
            sources.extend(walk(&path, &complain).into_iter().map(source(true)));
        } else {
            sources.push(source(false)(path));
        }
    }
    (sources, show_names)
}

/// Picks lines and prints what the options ask for.
struct Picker<'a> {
    matcher: &'a Matcher,
    options: Options,
    show_names: bool,
    paint: Paint,
    out: BufWriter<StdoutLock<'static>>,
    /// Totals so far, in all files.
    files: usize,
    bytes: usize,
    lines: usize,
    /// The number of the line that holds byte `counted` of the current file.
    line_number: usize,
    counted: usize,
}

impl Picker<'_> {
    /// Goes through one file.
    fn search(&mut self, source: &Source, text: &[u8]) -> io::Result<()> {
        self.files += 1;
        self.bytes += text.len();
        self.line_number = 1;
        self.counted = 0;
        let before = self.lines;
        if !text.is_empty() {
            // Without the last newline every line, even an empty one, begins at
            // or before the end.
            self.pick(source, text.strip_suffix(b"\n").unwrap_or(text))?;
        }
        if self.options.names_only {
            if self.lines > before {
                self.paint.put(&mut self.out, PATH, source.name())?;
                self.out.write_all(b"\n")?;
            }
        } else if self.options.count {
            self.print_name(source)?;
            writeln!(self.out, "{}", self.lines - before)?;
        }
        self.out.flush()
    }

    fn pick(&mut self, source: &Source, text: &[u8]) -> io::Result<()> {
        let before = self.lines;
        let mut from = 0;
        while from <= text.len() && !(self.options.names_only && self.lines > before) {
            let hit = self.matcher.next_line(text, from);
            let end = text.len() + 1;
            let (start, next) = hit.as_ref().map_or((end, end), |l| (l.start, l.end + 1));
            if self.options.invert {
                while from < start {
                    let end = text[from..].iter().position(|&b| b == b'\n');
                    let line = from..end.map_or(text.len(), |n| from + n);
                    from = line.end + 1;
                    self.print(source, text, line)?;
                }
            } else if let Some(line) = hit {
                self.print(source, text, line)?;
            }
            from = next;
        }
        Ok(())
    }

    /// Prints a picked line, or its matches, unless only totals are wanted.
    fn print(&mut self, source: &Source, text: &[u8], line: Range<usize>) -> io::Result<()> {
        self.lines += 1;
        if self.options.count || self.options.names_only {
            return Ok(());
        }
        if self.options.line_numbers {
            let passed = &text[self.counted..line.start];
            self.line_number += passed.iter().filter(|&&b| b == b'\n').count();
            self.counted = line.start;
        }
        let line = &text[line];
        let only_matching = self.options.only_matching;
        let matches = match (self.paint.on || only_matching) && !self.options.invert {
            true => self.matcher.matches(line, self.paint.on),
            false => Vec::new(),
        };
        if only_matching {
            for slots in &matches {
                self.print_prefix(source)?;
                self.paint.put_match(&mut self.out, line, slots)?;
                self.out.write_all(b"\n")?;
            }
            return Ok(());
        }
        self.print_prefix(source)?;
        let mut done = 0;
        for slots in &matches {
            let start = slots[0].expect("set on a match");
            self.out.write_all(&line[done..start])?;
            self.paint.put_match(&mut self.out, line, slots)?;
            done = slots[1].expect("set on a match");
        }
        self.out.write_all(&line[done..])?;
        self.out.write_all(b"\n")
    }

    fn print_prefix(&mut self, source: &Source) -> io::Result<()> {
        self.print_name(source)?;
        if self.options.line_numbers {
            let number = self.line_number.to_string();
            self.paint
                .put(&mut self.out, LINE_NUMBER, number.as_bytes())?;
            self.paint.put(&mut self.out, SEPARATOR, b":")?;
        }
        Ok(())
    }

    fn print_name(&mut self, source: &Source) -> io::Result<()> {
        if self.show_names {
            self.paint.put(&mut self.out, PATH, source.name())?;
            self.paint.put(&mut self.out, SEPARATOR, b":")?;
        }
        Ok(())
    }
}
