//! `lens explain`: a pattern as a tree, as a machine, and at work on a text.

use std::io::{self, BufWriter, Write};

use regex_lens::ast::{Ast, AstKind, Span};
use regex_lens::charset::CharSet;
use regex_lens::look::{Look, Side};
use regex_lens::program::{Inst, Program};
use regex_lens::{Error, Regex};

use crate::args::Args;
use crate::paint::{Paint, FAINT, HEADING};
use crate::{chart, compile_pattern, PICKED};

/// The longest a set may be written out. Longer ones go by the piece of
/// pattern they came from: `\w` is 796 ranges.
const MAX_SET: usize = 20;

/// Explains a pattern. The inner error is for writing.
pub fn run(args: &Args) -> Result<io::Result<u8>, Error> {
    let regex = compile_pattern(&args.pattern, args.options.ignore_case)?;
    let text = args.rest.first().map(|text| text.as_encoded_bytes());
    let paint = Paint::new(args.options.color);
    Ok(print(&regex, text, paint).map(|()| PICKED))
}

fn print(regex: &Regex, text: Option<&[u8]>, paint: Paint) -> io::Result<()> {
    let out = &mut BufWriter::new(io::stdout().lock());
    paint.put(out, HEADING, b"The pattern as a tree\n\n")?;
    print_tree(out, regex, regex.ast(), "  ", "  ")?;
    paint.put(out, HEADING, b"\nThe machine\n\n")?;
    print_machine(out, regex, paint)?;
    paint.put(out, HEADING, b"\nThe characters it can tell apart\n\n")?;
    print_classes(out, regex)?;
    if let Some(text) = text {
        paint.put(out, HEADING, b"\nThe run\n\n")?;
        chart::print(out, regex, text, paint)?;
    }
    out.flush()
}

/// Prints a node and what is inside it. `first` leads its own line and `rest`
/// those below.
fn print_tree(
    out: &mut impl Write,
    regex: &Regex,
    ast: &Ast,
    first: &str,
    rest: &str,
) -> io::Result<()> {
    let children: &[Ast] = match &ast.kind {
        AstKind::Repeat { node, .. } | AstKind::Group { node, .. } => std::slice::from_ref(node),
        AstKind::Concat(items) | AstKind::Alternate(items) => items,
        _ => &[],
    };
    writeln!(out, "{first}{}", describe(regex, ast))?;
    let literal = |ast: &Ast| match &ast.kind {
        AstKind::Set(set) => set.as_single(),
        _ => None,
    };
    let in_order = matches!(ast.kind, AstKind::Concat(_));
    let mut runs = children
        .chunk_by(|a, b| in_order && literal(a).is_some() && literal(b).is_some())
        .peekable();
    while let Some(run) = runs.next() {
        let (branch, below) = match runs.peek() {
            Some(_) => ("├─ ", "│  "),
            None => ("└─ ", "   "),
        };
        let first = format!("{rest}{branch}");
        match run {
            [one] => print_tree(out, regex, one, &first, &format!("{rest}{below}"))?,
            _ => {
                let text: String = run.iter().filter_map(literal).collect();
                writeln!(out, "{first}\"{}\"", printable(&text))?;
            }
        }
    }
    Ok(())
}

fn describe(regex: &Regex, ast: &Ast) -> String {
    match &ast.kind {
        AstKind::Empty => "nothing".to_string(),
        AstKind::Set(set) => set_name(set, &source(regex, ast.span)),
        AstKind::Look(look) => format!("{}, {}", source(regex, ast.span), meaning(*look)),
        AstKind::Repeat {
            min, max, greedy, ..
        } => {
            let times = match (min, max) {
                (0, Some(1)) => "at most once".to_string(),
                (_, None) => format!("{min} or more times"),
                (_, Some(max)) if min == max => format!("{min} times"),
                (_, Some(max)) => format!("{min} to {max} times"),
            };
            // How eager it is makes no difference to a fixed number of times.
            match *greedy || *max == Some(*min) {
                true => times,
                false => format!("{times}, as few as will do"),
            }
        }
        AstKind::Group { index, .. } => match &regex.group_names()[*index as usize] {
            Some(name) => format!("group {index}, called {name}"),
            None => format!("group {index}"),
        },
        AstKind::Concat(_) => "all of these in order".to_string(),
        AstKind::Alternate(_) => "one of these, the first that works".to_string(),
    }
}

fn meaning(look: Look) -> &'static str {
    match look {
        Look::TextStart => "at the start of the text",
        Look::TextEnd => "at the end of the text",
        Look::LineStart => "at the start of a line",
        Look::LineEnd => "at the end of a line",
        Look::WordBoundary => "at the edge of a word",
        Look::NotWordBoundary => "not at the edge of a word",
        Look::WordStart => "at the start of a word",
        Look::WordEnd => "at the end of a word",
    }
}

/// The program as it prints itself, except for sets that are too long, with
/// the piece of pattern each state came from.
fn print_machine(out: &mut impl Write, regex: &Regex, paint: Paint) -> io::Result<()> {
    let program = regex.forward();
    let listing = program.to_string();
    let mut lines = listing.lines();
    writeln!(out, "  {}", lines.next().unwrap_or_default())?;
    for (id, line) in (0..).zip(lines) {
        let from = source(regex, program.span(id));
        let line = match program.inst(id) {
            Inst::Set { set, next } => format!("{id}: set {} -> {next}", set_name(set, &from)),
            _ => line.to_string(),
        };
        if from.is_empty() {
            writeln!(out, "  {line}")?;
        } else {
            write!(out, "  {line:<34}  ")?;
            paint.put(out, FAINT, shorten(&from, 60).as_bytes())?;
            writeln!(out)?;
        }
    }
    Ok(())
}

fn print_classes(out: &mut impl Write, regex: &Regex) -> io::Result<()> {
    let program = regex.forward();
    let alphabet = program.alphabet();
    for class in 0..alphabet.char_classes() as u16 {
        writeln!(out, "  {class}: {}", class_name(regex, class))?;
    }
    writeln!(out, "  {}: a byte that isn't UTF-8", alphabet.invalid())?;
    writeln!(out, "  {}: either end of the text", alphabet.edge())
}

/// A class that is too long to write out goes by a set that holds it.
fn class_name(regex: &Regex, class: u16) -> String {
    let program = regex.forward();
    let members = program.alphabet().members(class);
    let written = members.to_string();
    if written.chars().count() <= MAX_SET {
        return written;
    }
    let sets = (0..program.len() as u32).filter_map(|id| match program.inst(id) {
        Inst::Set { set, .. } if program.accepts(id, class) => Some((set, id)),
        _ => None,
    });
    match sets.min_by_key(|(set, _)| set.ranges().len()) {
        Some((set, id)) if *set == members => source(regex, program.span(id)),
        Some((_, id)) => format!("the rest of {}", source(regex, program.span(id))),
        None if program.alphabet().side(class) == Side::Word => "any other word character".into(),
        None => "anything else".into(),
    }
}

/// How the state is called at the side of the chart.
pub fn state_name(regex: &Regex, program: &Program, id: u32) -> String {
    match program.inst(id) {
        Inst::Set { set, .. } => set_name(set, &source(regex, program.span(id))),
        Inst::Any { .. } => "not begun".to_string(),
        _ => "match".to_string(),
    }
}

/// A set written out if it is short, or else as it is in the pattern.
fn set_name(set: &CharSet, source: &str) -> String {
    let written = set.to_string();
    match written.chars().count() <= MAX_SET {
        true => written,
        false => source.to_string(),
    }
}

fn source(regex: &Regex, span: Span) -> String {
    printable(&regex.pattern()[span.start..span.end])
}

/// `text` on one line, with control characters spelled out.
pub fn printable(text: &str) -> String {
    let spell = |c: char| match c.is_control() {
        true => c.escape_default().to_string(),
        false => c.to_string(),
    };
    text.chars().map(spell).collect()
}

/// At most `width` characters of `text`.
pub fn shorten(text: &str, width: usize) -> String {
    match text.chars().count() > width {
        true => text.chars().take(width - 1).chain(['…']).collect(),
        false => text.to_string(),
    }
}
