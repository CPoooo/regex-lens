//! `(...)` in all its forms, and flags.

use super::{syntax, unsupported, Flags, Parser, Tree};
use crate::ast::{Ast, AstKind, Span};
use crate::error::Error;

/// What the text between `(` and the group's body asks for.
enum Opening {
    /// `(`, `(?<name>` or `(?P<name>`, with the index of the group.
    Capture(u32),
    /// `(?:` or `(?i:`
    Plain(Flags),
    /// `(?i)`: no body.
    Setting(Flags),
}

impl<'p> Parser<'p> {
    /// Reads from `(` to the matching `)`. `None` if it only sets flags.
    pub(super) fn group(&mut self) -> Result<Option<Tree>, Error> {
        let open = self.at;
        let outer_flags = self.flags;
        self.descend()?;
        let index = match self.opening(open)? {
            Opening::Capture(index) => Some(index),
            Opening::Plain(flags) => {
                self.flags = flags;
                None
            }
            Opening::Setting(flags) => {
                self.flags = flags;
                self.depth -= 1;
                return Ok(None);
            }
        };
        let mut tree = self.alternation()?;
        if !self.eat(")") {
            return Err(never_closed(open));
        }
        self.flags = outer_flags;
        self.depth -= 1;
        tree.height += 1;
        if let Some(index) = index {
            let node = Box::new(tree.ast);
            tree.ast = Ast::new(AstKind::Group { node, index }, self.since(open));
        }
        Ok(Some(tree))
    }

    fn opening(&mut self, open: usize) -> Result<Opening, Error> {
        if !self.eat("?") {
            return Ok(Opening::Capture(self.add_group(None)));
        }
        for (mark, message) in [
            ("=", "lookahead is not supported"),
            ("!", "lookahead is not supported"),
            ("<=", "lookbehind is not supported"),
            ("<!", "lookbehind is not supported"),
            ("P=", "backreferences are not supported"),
        ] {
            if self.eat(mark) {
                return Err(unsupported(message, self.since(open)));
            }
        }
        if self.eat("<") || self.eat("P<") {
            let name = self.group_name()?;
            return Ok(Opening::Capture(self.add_group(Some(name))));
        }
        self.flag_list(open)
    }

    fn add_group(&mut self, name: Option<&str>) -> u32 {
        self.names.push(name.map(str::to_string));
        (self.names.len() - 1) as u32
    }

    /// Reads a name and the `>` after it.
    fn group_name(&mut self) -> Result<&'p str, Error> {
        let start = self.at;
        let name = self.eat_while(|c| c.is_alphanumeric() || "_.[]".contains(c));
        let span = self.since(start);
        let stop = self.bump();
        let starts_well = |c: char| c.is_alphabetic() || c == '_';
        match stop {
            None => {
                let message = "this group name needs a > after it";
                Err(syntax(message, Span::new(start - 1, self.at)))
            }
            Some('>') if name.is_empty() => {
                let span = Span::new(start - 1, self.at);
                Err(syntax("this group name is empty", span))
            }
            Some(_) if !name.starts_with(starts_well) => {
                let first = self.text[start..].chars().next().map_or(0, char::len_utf8);
                let message = "a group name starts with a letter or _";
                Err(syntax(message, Span::new(start, start + first)))
            }
            Some('>') if self.taken.insert(name) => Ok(name),
            Some('>') => Err(syntax(format!("there are two groups named {name}"), span)),
            Some(c) => {
                let message = format!("a group name can't contain {c:?}");
                Err(syntax(message, self.since(span.end)))
            }
        }
    }

    /// Reads flags such as `i-s` and the `:` or `)` after them.
    fn flag_list(&mut self, open: usize) -> Result<Opening, Error> {
        let mut flags = self.flags;
        let mut seen = String::new();
        loop {
            let start = self.at;
            let Some(c) = self.bump() else {
                return Err(never_closed(open));
            };
            let span = self.since(start);
            if matches!(c, ':' | ')') && seen.ends_with('-') {
                let minus = Span::new(start - 1, start);
                return Err(syntax("no flag follows this -", minus));
            }
            let flag = match c {
                ':' => return Ok(Opening::Plain(flags)),
                ')' if seen.is_empty() => {
                    return Err(syntax("this group names no flags", self.since(open)));
                }
                ')' => return Ok(Opening::Setting(flags)),
                '-' => None,
                'i' => Some(&mut flags.ignore_case),
                'm' => Some(&mut flags.multi_line),
                's' => Some(&mut flags.dot_all),
                'U' => Some(&mut flags.swap_greed),
                'x' => return Err(unsupported("flag x (free spacing) is not supported", span)),
                'R' => return Err(unsupported("flag R (CRLF lines) is not supported", span)),
                'u' => {
                    let message = "flag u is not supported: Unicode is always on";
                    return Err(unsupported(message, span));
                }
                _ => return Err(syntax(format!("there is no flag {c:?}"), span)),
            };
            if seen.contains(c) {
                return Err(syntax(format!("{c} appears twice in this group"), span));
            }
            if let Some(flag) = flag {
                *flag = !seen.contains('-');
            }
            seen.push(c);
        }
    }
}

fn never_closed(open: usize) -> Error {
    syntax("this ( is never closed", Span::new(open, open + 1))
}
