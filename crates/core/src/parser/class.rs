//! `[...]`: ranges, nested classes and set operators.

use super::{syntax, Escape, Parser};
use crate::ast::Span;
use crate::charset::CharSet;
use crate::error::Error;

type SetOperator = fn(&CharSet, &CharSet) -> CharSet;

/// All bind equally tight and group to the left.
const OPERATORS: [(&str, SetOperator); 3] = [
    ("&&", CharSet::intersect),
    ("--", CharSet::difference),
    ("~~", CharSet::symmetric_difference),
];

/// The names that `[:name:]` can hold. They cover ASCII only.
const POSIX: [(&str, &[(char, char)]); 14] = [
    ("alnum", &[('0', '9'), ('A', 'Z'), ('a', 'z')]),
    ("alpha", &[('A', 'Z'), ('a', 'z')]),
    ("ascii", &[('\0', '\x7F')]),
    ("blank", &[('\t', '\t'), (' ', ' ')]),
    ("cntrl", &[('\0', '\x1F'), ('\x7F', '\x7F')]),
    ("digit", &[('0', '9')]),
    ("graph", &[('!', '~')]),
    ("lower", &[('a', 'z')]),
    ("print", &[(' ', '~')]),
    ("punct", &[('!', '/'), (':', '@'), ('[', '`'), ('{', '~')]),
    ("space", &[('\t', '\r'), (' ', ' ')]),
    ("upper", &[('A', 'Z')]),
    ("word", &[('0', '9'), ('A', 'Z'), ('_', '_'), ('a', 'z')]),
    ("xdigit", &[('0', '9'), ('A', 'F'), ('a', 'f')]),
];

/// The part of a class read so far.
#[derive(Default)]
struct Partial {
    /// What stands before the last operator, and that operator.
    left: Option<(CharSet, SetOperator)>,
    /// Everything since, with other cases already added if case is ignored.
    ranges: Vec<(char, char)>,
}

impl Partial {
    fn add(&mut self, set: &CharSet) {
        self.ranges.extend(set.ranges());
    }

    /// Applies the pending operator, if there is one.
    fn settle(self) -> CharSet {
        let right = CharSet::new(self.ranges);
        match self.left {
            Some((left, operator)) => operator(&left, &right),
            None => right,
        }
    }
}

/// The smallest piece of a class.
enum Atom {
    Char(char),
    Set(CharSet),
}

impl Parser<'_> {
    /// Reads a class, starting at the `[`.
    ///
    /// Case is folded as each character or range is added, before any operator
    /// or negation applies, so `(?i)[^k]` leaves out `K` too.
    pub(super) fn class(&mut self) -> Result<CharSet, Error> {
        let open = self.at;
        self.descend()?;
        let negated = self.eat("^");
        let mut partial = Partial::default();
        self.leading_literals(&mut partial);
        while !self.eat("]") {
            if self.peek().is_none() {
                let span = Span::new(open, open + 1);
                return Err(syntax("this [ is never closed", span));
            }
            self.class_item(&mut partial)?;
        }
        self.depth -= 1;
        let set = partial.settle();
        Ok(if negated { set.negate() } else { set })
    }

    /// A `]` that comes first is plain. So is every `-` in a run of them that
    /// comes first, where `--` would otherwise be an operator.
    fn leading_literals(&mut self, partial: &mut Partial) {
        if self.eat("]") {
            partial.ranges.push((']', ']'));
            return;
        }
        while self.eat("-") {
            partial.ranges.push(('-', '-'));
        }
    }

    fn class_item(&mut self, partial: &mut Partial) -> Result<(), Error> {
        for (spelling, operator) in OPERATORS {
            if self.eat(spelling) {
                let left = std::mem::take(partial).settle();
                partial.left = Some((left, operator));
                return Ok(());
            }
        }
        if self.peek() != Some('[') {
            return self.class_range(partial);
        }
        let set = match self.posix() {
            Some(set) => set,
            None => self.class()?,
        };
        partial.add(&set);
        Ok(())
    }

    /// Reads `[:alpha:]` or `[:^alpha:]`. Anything else is an ordinary class
    /// that happens to start with a colon.
    fn posix(&mut self) -> Option<CharSet> {
        let start = self.at;
        if self.eat("[:") {
            let negated = self.eat("^");
            let name = self.eat_while(|c| c.is_ascii_lowercase());
            let known = POSIX.iter().find(|entry| entry.0 == name);
            if let (Some((_, ranges)), true) = (known, self.eat(":]")) {
                let set = self.fold(CharSet::new(ranges.iter().copied()));
                return Some(if negated { set.negate() } else { set });
            }
        }
        self.at = start;
        None
    }

    /// Reads `a`, `\d` or `a-z`. A `-` before `]` or another `-` makes no
    /// range.
    fn class_range(&mut self, partial: &mut Partial) -> Result<(), Error> {
        let start = self.at;
        let first = self.class_atom()?;
        let first_span = self.since(start);
        let mut after = self.rest().chars();
        let ranged = after.next() == Some('-') && !matches!(after.next(), None | Some(']' | '-'));
        if !ranged {
            match first {
                Atom::Char(c) => partial.add(&self.fold(CharSet::single(c))),
                Atom::Set(set) => partial.add(&set),
            }
            return Ok(());
        }
        self.at += 1;
        let second_start = self.at;
        let second = self.class_atom()?;
        let lo = range_end(first, first_span)?;
        let hi = range_end(second, self.since(second_start))?;
        if lo > hi {
            let message = "this range runs backwards";
            return Err(syntax(message, self.since(start)));
        }
        partial.add(&self.fold(CharSet::new([(lo, hi)])));
        Ok(())
    }

    /// Reads one character or escape. The caller has made sure there is one.
    fn class_atom(&mut self) -> Result<Atom, Error> {
        let start = self.at;
        if self.peek() != Some('\\') {
            return Ok(Atom::Char(self.bump().expect("checked by the caller")));
        }
        match self.escape()? {
            Escape::Char(c) => Ok(Atom::Char(c)),
            Escape::Set(set) => Ok(Atom::Set(set)),
            Escape::Look(_) => {
                let spelled = &self.text[start..self.at];
                let message = format!("{spelled} can't stand inside [ ]");
                Err(syntax(message, self.since(start)))
            }
        }
    }
}

fn range_end(atom: Atom, span: Span) -> Result<char, Error> {
    match atom {
        Atom::Char(c) => Ok(c),
        Atom::Set(_) => Err(syntax("only single characters can end a range", span)),
    }
}
