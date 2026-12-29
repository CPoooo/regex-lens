//! Colour for terminals.

use std::env;
use std::io::{self, IsTerminal, Write};

use crate::args::Color;

/// What a piece of output is, and the terminal code that colours it.
pub const MATCH: &str = "1;31";
pub const PATH: &str = "35";
pub const LINE_NUMBER: &str = "32";
pub const SEPARATOR: &str = "36";
pub const HEADING: &str = "1";
pub const FAINT: &str = "2";
pub const NEW: &str = "33";

/// Groups take these in turn.
const GROUPS: [&str; 5] = ["1;32", "1;34", "1;33", "1;35", "1;36"];

#[derive(Clone, Copy)]
pub struct Paint {
    pub on: bool,
}

impl Paint {
    pub fn new(color: Color) -> Paint {
        let wanted = || {
            let is_set = |name| env::var_os(name).is_some_and(|v| !v.is_empty());
            io::stdout().is_terminal()
                && !is_set("NO_COLOR")
                && env::var_os("TERM").is_none_or(|term| term != "dumb")
        };
        let on = match color {
            Color::Auto => wanted(),
            Color::Always => true,
            Color::Never => false,
        };
        Paint { on }
    }

    pub fn put(&self, out: &mut impl Write, code: &str, text: &[u8]) -> io::Result<()> {
        if !self.on || text.is_empty() {
            return out.write_all(text);
        }
        write!(out, "\x1b[{code}m")?;
        out.write_all(text)?;
        out.write_all(b"\x1b[m")
    }

    /// Writes one match, with what each group matched in a colour of its own.
    /// Where groups are nested the inner one shows.
    pub fn put_match(
        &self,
        out: &mut impl Write,
        line: &[u8],
        slots: &[Option<usize>],
    ) -> io::Result<()> {
        let range = |group: &[Option<usize>]| Some((group[0]?, group[1]?));
        let groups: Vec<_> = slots.chunks_exact(2).map(range).collect();
        let Some((start, end)) = groups[0] else {
            return Ok(());
        };
        let mut edges: Vec<usize> = groups.iter().flatten().flat_map(|g| [g.0, g.1]).collect();
        edges.retain(|at| (start..=end).contains(at));
        edges.sort_unstable();
        edges.dedup();
        for piece in edges.windows(2) {
            // An inner group has a higher number than the one around it.
            let covers =
                |g: &Option<(usize, usize)>| g.is_some_and(|g| g.0 <= piece[0] && piece[1] <= g.1);
            let code = match groups.iter().rposition(covers) {
                None | Some(0) => MATCH,
                Some(group) => GROUPS[(group - 1) % GROUPS.len()],
            };
            self.put(out, code, &line[piece[0]..piece[1]])?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_inner_group_shows() {
        let slots = [0, 6, 1, 5, 2, 3].map(Some);
        let mut out = Vec::new();
        let paint = Paint { on: true };
        paint.put_match(&mut out, b"abcdef", &slots).unwrap();
        let plain = String::from_utf8(out).unwrap().replace("\x1b[", "<");
        assert_eq!(plain, "<1;31ma<m<1;32mb<m<1;34mc<m<1;32mde<m<1;31mf<m");
    }
}
