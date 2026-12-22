//! What a backslash can start.

use super::{syntax, unsupported, Parser};
use crate::ast::Span;
use crate::charset::CharSet;
use crate::error::Error;
use crate::look::Look;
use crate::unicode;

pub(super) enum Escape {
    /// One exact character, before any case folding.
    Char(char),
    /// `\d` and friends. These are the same whether case counts or not.
    Set(CharSet),
    Look(Look),
}

impl Parser<'_> {
    /// Reads an escape, starting at the backslash.
    pub(super) fn escape(&mut self) -> Result<Escape, Error> {
        let start = self.at;
        self.at += 1;
        let Some(c) = self.bump() else {
            let message = r"nothing follows this \";
            return Err(syntax(message, self.since(start)));
        };
        Ok(match c {
            'd' => Escape::Set(unicode::digit()),
            'D' => Escape::Set(unicode::digit().negate()),
            's' => Escape::Set(unicode::space()),
            'S' => Escape::Set(unicode::space().negate()),
            'w' => Escape::Set(unicode::word()),
            'W' => Escape::Set(unicode::word().negate()),
            'n' => Escape::Char('\n'),
            'r' => Escape::Char('\r'),
            't' => Escape::Char('\t'),
            'f' => Escape::Char('\x0C'),
            'v' => Escape::Char('\x0B'),
            'a' => Escape::Char('\x07'),
            'x' => Escape::Char(self.hex(start, 2)?),
            'u' => Escape::Char(self.hex(start, 4)?),
            'U' => Escape::Char(self.hex(start, 8)?),
            'A' => Escape::Look(Look::TextStart),
            'z' => Escape::Look(Look::TextEnd),
            'b' => Escape::Look(self.boundary(start)?),
            'B' => Escape::Look(Look::NotWordBoundary),
            '<' => Escape::Look(Look::WordStart),
            '>' => Escape::Look(Look::WordEnd),
            c if c.is_ascii() && !c.is_ascii_alphanumeric() => Escape::Char(c),
            c => return Err(self.unknown_escape(c, start)),
        })
    }

    /// Reads the rest of `\b`, `\b{start}` or `\b{end}`. `\b{2}` is `\b`
    /// repeated, so that `{` is left alone.
    fn boundary(&mut self, start: usize) -> Result<Look, Error> {
        let mut after = self.rest().chars();
        let is_name = |c: char| c.is_ascii_alphabetic() || c == '-';
        if after.next() != Some('{') || !after.next().is_some_and(is_name) {
            return Ok(Look::WordBoundary);
        }
        self.at += 1;
        let name = self.eat_while(is_name);
        let closed = self.eat("}");
        let span = self.since(start);
        match name {
            _ if !closed => Err(syntax(r"this \b{ needs a } after its name", span)),
            "start" => Ok(Look::WordStart),
            "end" => Ok(Look::WordEnd),
            "start-half" | "end-half" => {
                let message = format!(r"\b{{{name}}} is not supported");
                Err(unsupported(message, span))
            }
            _ => Err(syntax(r"only \b{start} and \b{end} exist", span)),
        }
    }

    /// Reads the digits after `\x`, `\u` or `\U`: `width` of them, or any
    /// number in braces.
    fn hex(&mut self, start: usize, width: usize) -> Result<char, Error> {
        let digits_start = self.at;
        let braced = self.eat("{");
        let digits = if braced {
            self.eat_while(|c| c.is_ascii_hexdigit())
        } else {
            let rest = self.rest();
            let is_hex = |b: &u8| b.is_ascii_hexdigit();
            let len = rest.bytes().take(width).take_while(is_hex).count();
            self.at += len;
            &rest[..len]
        };
        let complete = if braced {
            !digits.is_empty() && self.eat("}")
        } else {
            digits.len() == width
        };
        if !complete {
            let name = &self.text[start..digits_start];
            let message =
                format!("{name} needs {width} hex digits, or some in braces: {name}{{41}}");
            return Err(syntax(message, self.since(start)));
        }
        // Too many digits for a u32 are too many for a character.
        u32::from_str_radix(digits, 16)
            .ok()
            .and_then(char::from_u32)
            .ok_or_else(|| syntax("no character has this number", self.since(start)))
    }

    fn unknown_escape(&mut self, c: char, start: usize) -> Error {
        match c {
            'p' | 'P' => {
                self.property_name();
                let message = format!(r"\{c} (Unicode properties) is not supported");
                unsupported(message, self.since(start))
            }
            '1'..='9' => {
                self.eat_while(|c| c.is_ascii_digit());
                let message = "backreferences are not supported";
                unsupported(message, self.since(start))
            }
            '0' => syntax(r"write \x00 for the zero character", self.since(start)),
            _ => {
                let message = format!(r"\{c} means nothing; write {c} for the character");
                syntax(message, Span::new(start, self.at))
            }
        }
    }

    /// Steps over `{Greek}` or the one letter of `\pL`.
    fn property_name(&mut self) {
        if self.eat("{") {
            self.eat_while(|c| c != '}');
            self.eat("}");
        } else {
            self.bump();
        }
    }
}
