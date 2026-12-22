//! Pattern text to [`Ast`].
//!
//! The syntax is that of the Rust `regex` crate in Unicode mode. What that
//! crate accepts and this parser doesn't is refused with
//! [`ErrorKind::Unsupported`], and the message names it.
//!
//! The parser goes down one function per level of the grammar: alternation,
//! branch, atom. It calls itself only for nested groups and classes, and
//! [`MAX_DEPTH`] bounds those.

mod class;
mod escape;
mod group;

use std::collections::HashSet;

use crate::ast::{Ast, AstKind, Span};
use crate::charset::CharSet;
use crate::error::{Error, ErrorKind};
use crate::look::Look;
use crate::unicode;

use escape::Escape;

/// How deep groups, classes and repetitions may nest, counted together.
const MAX_DEPTH: usize = 250;

/// Flags in force when parsing starts, as if the pattern began with `(?ims)`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flags {
    /// `i`: ignore case, by Unicode simple case folding.
    pub ignore_case: bool,
    /// `m`: `^` and `$` also hold at `\n`.
    pub multi_line: bool,
    /// `s`: `.` also matches `\n`.
    pub dot_all: bool,
    /// `U`: repetitions are lazy, and `?` makes them greedy.
    pub swap_greed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parsed {
    pub ast: Ast,
    /// The name of each group. Index 0 is the whole match and never has one.
    pub names: Vec<Option<String>>,
}

/// Reads a whole pattern. `flags` hold until the pattern changes them.
pub fn parse(pattern: &str, flags: Flags) -> Result<Parsed, Error> {
    let mut parser = Parser {
        text: pattern,
        at: 0,
        flags,
        depth: 0,
        names: vec![None],
        taken: HashSet::new(),
    };
    let tree = parser.alternation()?;
    if parser.at < pattern.len() {
        let span = Span::new(parser.at, parser.at + 1);
        return Err(syntax("this ) has no ( to close", span));
    }
    Ok(Parsed {
        ast: tree.ast,
        names: parser.names,
    })
}

struct Parser<'p> {
    text: &'p str,
    /// Byte offset of the next character to read.
    at: usize,
    /// The flags in force here.
    flags: Flags,
    /// How many groups and classes are open here.
    depth: usize,
    names: Vec<Option<String>>,
    /// Group names already used.
    taken: HashSet<&'p str>,
}

/// A finished piece of the tree.
struct Tree {
    ast: Ast,
    /// The most groups and repetitions on any path down from here.
    height: usize,
}

impl Tree {
    fn leaf(kind: AstKind, span: Span) -> Tree {
        Tree {
            ast: Ast::new(kind, span),
            height: 0,
        }
    }

    /// Joins `parts` with `join`, unless there is only one.
    fn join(mut parts: Vec<Tree>, span: Span, join: fn(Vec<Ast>) -> AstKind) -> Tree {
        if parts.len() == 1 {
            return parts.remove(0);
        }
        let height = parts.iter().map(|p| p.height).max().unwrap_or(0);
        let items = parts.into_iter().map(|p| p.ast).collect();
        Tree {
            ast: Ast::new(join(items), span),
            height,
        }
    }
}

fn syntax(message: impl Into<String>, span: Span) -> Error {
    Error::new(ErrorKind::Syntax, message, span)
}

fn unsupported(message: impl Into<String>, span: Span) -> Error {
    Error::new(ErrorKind::Unsupported, message, span)
}

/// Moving through the text.
impl<'p> Parser<'p> {
    fn rest(&self) -> &'p str {
        &self.text[self.at..]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.at += c.len_utf8();
        Some(c)
    }

    /// Steps over `wanted` if it comes next.
    fn eat(&mut self, wanted: &str) -> bool {
        let found = self.rest().starts_with(wanted);
        if found {
            self.at += wanted.len();
        }
        found
    }

    /// Steps over characters for as long as `keep` holds and returns them.
    fn eat_while(&mut self, keep: impl Fn(char) -> bool) -> &'p str {
        let rest = self.rest();
        let len = rest.find(|c| !keep(c)).unwrap_or(rest.len());
        self.at += len;
        &rest[..len]
    }

    /// From `start` to here.
    fn since(&self, start: usize) -> Span {
        Span::new(start, self.at)
    }

    /// Steps over the bracket that opens a group or class and goes one level
    /// deeper.
    fn descend(&mut self) -> Result<(), Error> {
        let bracket = Span::new(self.at, self.at + 1);
        self.at += 1;
        self.depth += 1;
        self.check_depth(0, bracket)
    }

    /// Refuses a piece of `height` levels here if that is too deep in total.
    fn check_depth(&self, height: usize, span: Span) -> Result<(), Error> {
        if self.depth + height > MAX_DEPTH {
            let message = format!("nested more than {MAX_DEPTH} levels deep");
            return Err(Error::new(ErrorKind::TooBig, message, span));
        }
        Ok(())
    }
}

/// The grammar outside of brackets.
impl Parser<'_> {
    /// Reads branches up to a `)` or the end of the pattern.
    fn alternation(&mut self) -> Result<Tree, Error> {
        let start = self.at;
        let mut branches = vec![self.branch()?];
        while self.eat("|") {
            branches.push(self.branch()?);
        }
        Ok(Tree::join(branches, self.since(start), AstKind::Alternate))
    }

    /// Reads items up to a `|`, a `)` or the end of the pattern.
    fn branch(&mut self) -> Result<Tree, Error> {
        let start = self.at;
        let mut items = Vec::new();
        while let Some(next) = self.peek().filter(|c| !"|)".contains(*c)) {
            let item_start = self.at;
            if let Some(atom) = self.atom(next)? {
                items.push(self.repetitions(atom, item_start)?);
            }
        }
        let span = self.since(start);
        if items.is_empty() {
            return Ok(Tree::leaf(AstKind::Empty, span));
        }
        Ok(Tree::join(items, span, AstKind::Concat))
    }

    /// Reads one thing that can be repeated, whose first character is `next`.
    /// `None` is a flag setting such as `(?i)`, which matches nothing and can't
    /// be repeated.
    fn atom(&mut self, next: char) -> Result<Option<Tree>, Error> {
        let start = self.at;
        let kind = match next {
            '(' => return self.group(),
            '[' => AstKind::Set(self.class()?),
            '\\' => match self.escape()? {
                Escape::Char(c) => self.literal(c),
                Escape::Set(set) => AstKind::Set(set),
                Escape::Look(look) => AstKind::Look(look),
            },
            '*' | '+' | '?' | '{' => {
                let span = Span::new(start, start + 1);
                return Err(syntax(format!("nothing to repeat before {next}"), span));
            }
            _ => {
                self.at += next.len_utf8();
                self.plain(next)
            }
        };
        Ok(Some(Tree::leaf(kind, self.since(start))))
    }

    /// The meaning of an unescaped character that starts nothing longer.
    fn plain(&self, c: char) -> AstKind {
        match c {
            '^' if self.flags.multi_line => AstKind::Look(Look::LineStart),
            '^' => AstKind::Look(Look::TextStart),
            '$' if self.flags.multi_line => AstKind::Look(Look::LineEnd),
            '$' => AstKind::Look(Look::TextEnd),
            '.' if self.flags.dot_all => AstKind::Set(CharSet::all()),
            '.' => AstKind::Set(CharSet::single('\n').negate()),
            c => self.literal(c),
        }
    }

    fn literal(&self, c: char) -> AstKind {
        AstKind::Set(self.fold(CharSet::single(c)))
    }

    /// Adds the other cases of each member if case is being ignored.
    fn fold(&self, set: CharSet) -> CharSet {
        if self.flags.ignore_case {
            unicode::fold_case(&set)
        } else {
            set
        }
    }

    /// Reads every repetition that follows `tree`, which began at `start`.
    /// They stack: `a*+` is one or more of `a*`.
    fn repetitions(&mut self, mut tree: Tree, start: usize) -> Result<Tree, Error> {
        loop {
            let operator = self.at;
            let (min, max) = match self.peek() {
                Some('{') => self.count()?,
                Some(c @ ('*' | '+' | '?')) => {
                    self.at += 1;
                    ((c == '+') as u32, (c == '?').then_some(1))
                }
                _ => return Ok(tree),
            };
            let marked = self.eat("?");
            tree.height += 1;
            self.check_depth(tree.height, self.since(operator))?;
            let kind = AstKind::Repeat {
                node: Box::new(tree.ast),
                min,
                max,
                greedy: marked == self.flags.swap_greed,
            };
            tree.ast = Ast::new(kind, self.since(start));
        }
    }

    /// Reads `{n}`, `{n,}` or `{n,m}`. Spaces may surround a number.
    fn count(&mut self) -> Result<(u32, Option<u32>), Error> {
        let open = self.at;
        self.at += 1;
        let min = self.count_number(open)?;
        let max = if !self.eat(",") {
            Some(min)
        } else if self.rest().starts_with('}') {
            None
        } else {
            Some(self.count_number(open)?)
        };
        if !self.eat("}") {
            return Err(self.bad_count(open));
        }
        if max.is_some_and(|max| max < min) {
            let message = "these counts run backwards";
            return Err(syntax(message, self.since(open)));
        }
        Ok((min, max))
    }

    fn count_number(&mut self, open: usize) -> Result<u32, Error> {
        self.eat_while(char::is_whitespace);
        let start = self.at;
        let digits = self.eat_while(|c| c.is_ascii_digit());
        if digits.is_empty() {
            return Err(self.bad_count(open));
        }
        let number = digits
            .parse()
            .map_err(|_| syntax("this count is too large", self.since(start)))?;
        self.eat_while(char::is_whitespace);
        Ok(number)
    }

    fn bad_count(&self, open: usize) -> Error {
        let message = r"{ needs a count such as {2}, {2,} or {2,5}; write \{ for a plain {";
        syntax(message, Span::new(open, self.at))
    }
}
