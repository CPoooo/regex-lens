//! Draws a search as a strip chart: the text runs across, and every state that
//! waits for a character has a row.

use std::collections::BTreeMap;
use std::io::{self, Write};

use regex_lens::alphabet::Symbol;
use regex_lens::input::{decode, Input};
use regex_lens::program::{Slots, StateId};
use regex_lens::trace::{DfaTrace, PikeTrace};
use regex_lens::{dfa, pike, Regex};

use crate::explain::{printable, shorten, state_name};
use crate::paint::{Paint, FAINT, MATCH, NEW};

/// Columns of the terminal the chart may take.
const WIDTH: usize = 100;

/// The longest name a row may have.
const MAX_NAME: usize = 18;

/// Characters shown before a match that is too far along to fit.
const LEAD: usize = 8;

const KEY: &str = "
  Digits rank the ways of matching still open; 1 is preferred. * is a match that ends there, kept
  unless a preferred way goes on to match. The DFA gives each column of the chart a number. Its
  move to the next column is + if it had to be worked out and . if it was already in the table.
";

/// One character of the text.
struct Cell {
    at: usize,
    glyph: char,
    /// Terminal columns the glyph takes.
    width: usize,
}

/// The part of the search that fits.
struct Window<'t> {
    /// The characters shown, and one more for the end of the text if it is
    /// reached.
    cells: &'t [Cell],
    /// Terminal columns for each.
    pitch: usize,
    nfa: PikeTrace,
    dfa: DfaTrace,
}

/// Prints the first search of `text`.
pub fn print(out: &mut impl Write, regex: &Regex, text: &[u8], paint: Paint) -> io::Result<()> {
    let slots = regex.captures(text);
    let cells = cells(text);
    let window = fit(regex, text, &cells, slots.as_ref());
    draw(out, regex, &window, slots.as_ref(), paint)?;

    let first = window.cells[0].at;
    let before = cells.iter().take_while(|c| c.at < first).count();
    let after = cells.len() - before - window.cells.len();
    if before > 0 {
        writeln!(
            out,
            "\n  {before} characters before this are left out; the run is drawn as if it began here."
        )?;
    }
    if after > 0 {
        writeln!(out, "\n  {after} characters after this are left out.")?;
    }
    out.write_all(KEY.as_bytes())?;
    print_result(out, regex, text, slots.as_ref())
}

fn cells(text: &[u8]) -> Vec<Cell> {
    let mut cells = Vec::new();
    let mut at = 0;
    loop {
        let (symbol, len) = decode(text, at);
        let glyph = match symbol {
            Symbol::Char('\n') => '␊',
            Symbol::Char('\t') => '␉',
            Symbol::Char(c) if !c.is_control() => c,
            Symbol::Char(_) | Symbol::Invalid => '\u{FFFD}',
            Symbol::Edge => '┤',
        };
        let width = columns(glyph);
        cells.push(Cell { at, glyph, width });
        if len == 0 {
            return cells;
        }
        at += len;
    }
}

/// Terminal columns a character takes: near enough for a chart.
fn columns(c: char) -> usize {
    match c as u32 {
        0x300..=0x36F | 0x200B..=0x200F | 0xFE00..=0xFE0F => 0,
        0x1100..=0x115F
        | 0x2E80..=0xA4CF
        | 0xAC00..=0xD7A3
        | 0xF900..=0xFAFF
        | 0xFE30..=0xFE6F
        | 0xFF00..=0xFF60
        | 0x1F300..=0x1FAFF
        | 0x20000..=0x3FFFD => 2,
        _ => 1,
    }
}

/// Runs the search over as much of the text as can be shown.
///
/// Wide characters and DFA states with long numbers need wider columns, and
/// how wide is known only after the run. So it is run again with more room
/// until it fits.
fn fit<'t>(regex: &Regex, text: &[u8], cells: &'t [Cell], slots: Option<&Slots>) -> Window<'t> {
    let program = regex.forward();
    let room = WIDTH - 2 - MAX_NAME - 2;
    let mut pitch = 1;
    loop {
        let shown = room / pitch;
        let place = |slot: usize| {
            let at = slots.and_then(|s| s[slot]).unwrap_or(0);
            cells.partition_point(|c| c.at < at)
        };
        let from = match place(1) < shown {
            true => 0,
            false => place(0).saturating_sub(LEAD),
        };
        let cells = &cells[from..cells.len().min(from + shown)];
        let input = Input::new(text).span(cells[0].at, text.len());
        let window = Window {
            cells,
            pitch,
            nfa: pike::trace(program, &input, cells.len()),
            dfa: dfa::trace(program, &input, cells.len()),
        };
        let digits = window.dfa.states.len().saturating_sub(1).to_string().len();
        let widest = cells.iter().map(|c| c.width).max().unwrap_or(1);
        let needed = widest.max(if digits > 1 { digits + 1 } else { 1 });
        if needed <= pitch {
            return window;
        }
        pitch = needed;
    }
}

/// One row of the chart: what to write in each column, and in which colour.
type Row = Vec<Option<(String, &'static str)>>;

fn draw(
    out: &mut impl Write,
    regex: &Regex,
    window: &Window,
    slots: Option<&Slots>,
    paint: Paint,
) -> io::Result<()> {
    let program = regex.forward();
    let blank = || vec![None; window.cells.len()];
    let mut states: BTreeMap<StateId, Row> = BTreeMap::new();
    for (column, step) in window.nfa.steps.iter().enumerate() {
        for (i, thread) in step.threads.iter().enumerate() {
            let row = states.entry(thread.state).or_insert_with(blank);
            row[column] = Some(match step.matched == Some(i) {
                true => ("*".to_string(), MATCH),
                false if step.advanced.contains(&i) => (rank(i), ""),
                false => (rank(i), FAINT),
            });
        }
    }
    let (mut numbers, mut moves) = (blank(), blank());
    for (column, step) in window.dfa.steps.iter().enumerate() {
        numbers[column] = Some((step.from.to_string(), ""));
        moves[column] = Some(match step.built {
            true => ("+".to_string(), NEW),
            false => (".".to_string(), FAINT),
        });
    }

    let glyphs = window.cells.iter();
    let glyphs = glyphs.map(|c| Some((c.glyph.to_string(), "")));
    let mut rows = vec![("text".to_string(), glyphs.collect())];
    if let Some((start, end)) = slots.and_then(|s| Some((s[0]?, s[1]?))) {
        let inside = |c: &Cell| c.at == start || (start..end).contains(&c.at);
        let carets = window.cells.iter();
        let carets = carets.map(|c| inside(c).then(|| ("^".to_string(), MATCH)));
        rows.push(("first match".to_string(), carets.collect()));
    }
    rows.push((String::new(), Vec::new()));
    for (id, row) in states {
        rows.push((format!("{id} {}", state_name(regex, program, id)), row));
    }
    rows.push((String::new(), Vec::new()));
    rows.push(("DFA state".to_string(), numbers));
    rows.push(("DFA move".to_string(), moves));

    let names = rows.iter().map(|(name, _)| name.chars().count());
    let margin = names.max().unwrap_or(0).min(MAX_NAME);
    for (name, row) in &rows {
        if name.is_empty() {
            writeln!(out)?;
            continue;
        }
        let name = shorten(name, MAX_NAME);
        let mut gap = margin - name.chars().count() + 2;
        write!(out, "  {name}")?;
        for cell in row {
            let Some((text, colour)) = cell else {
                gap += window.pitch;
                continue;
            };
            write!(out, "{:gap$}", "")?;
            let wide: usize = text.chars().map(columns).sum();
            gap = window.pitch - wide.min(window.pitch);
            match colour.is_empty() {
                true => out.write_all(text.as_bytes())?,
                false => paint.put(out, colour, text.as_bytes())?,
            }
        }
        writeln!(out)?;
    }
    Ok(())
}

/// One character for the thread with this many before it: 1 to 9, then a to
/// z, then a plus sign for all the rest.
fn rank(before: usize) -> String {
    let digit = u32::try_from(before + 1).ok();
    let digit = digit.and_then(|n| char::from_digit(n, 36));
    digit.unwrap_or('+').to_string()
}

/// Says in words what matched.
fn print_result(
    out: &mut impl Write,
    regex: &Regex,
    text: &[u8],
    slots: Option<&Slots>,
) -> io::Result<()> {
    let Some(slots) = slots else {
        return writeln!(out, "\n  No match.");
    };
    writeln!(out)?;
    for (group, name) in regex.group_names().iter().enumerate() {
        let title = match (group, name) {
            (0, _) => "match".to_string(),
            (_, Some(name)) => format!("group {group}, {name}"),
            (_, None) => format!("group {group}"),
        };
        match (slots[group * 2], slots[group * 2 + 1]) {
            (Some(start), Some(end)) => {
                let found = printable(&String::from_utf8_lossy(&text[start..end]));
                let found = shorten(&found, WIDTH - 40);
                writeln!(out, "  {title}: bytes {start} to {end}, {found}")?;
            }
            _ => writeln!(out, "  {title}: took no part")?,
        }
    }
    Ok(())
}
