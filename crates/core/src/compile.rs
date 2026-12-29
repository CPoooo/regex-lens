//! [`Ast`] to [`Program`], by Thompson's construction.
//!
//! It takes two walks. The first turns the tree into `Part`s: it drops what
//! would leave no state behind, puts sequences in the order they will be read,
//! and counts states, so that a pattern that is too big is refused before any
//! of it is built. The second lays the parts out as states.
//!
//! The states of a part are next to each other and the first of them is always
//! its entrance. So the machine starts at state 0 and its numbers follow the
//! pattern. After them come the match, then the loop that lets a search start
//! late:
//!
//! ```text
//! a+b
//! 0: set a -> 1
//! 1: union 0 2
//! 2: set b -> 3
//! 3: match
//! 4: union 0 5
//! 5: any -> 4
//! ```

use crate::ast::{Ast, AstKind, Span};
use crate::charset::CharSet;
use crate::error::{Error, ErrorKind};
use crate::input::Direction;
use crate::look::Look;
use crate::program::{Inst, Program, StateId};

/// The most states a program may have unless the caller says otherwise.
pub const DEFAULT_STATE_LIMIT: usize = 50_000;

/// Builds the machine for `ast`.
///
/// `groups` counts capture groups including group 0. A reverse program matches
/// the same text read right to left, and has no `Save` states.
///
/// A state's span is that of the innermost node it stands for: both ends of a
/// group have the group's span, and the choice to go round again has the span
/// of the whole repetition. States that stand for no node have an empty span:
/// the search loop sits just before the pattern, and the match at the side
/// where reading ends.
///
/// # Errors
///
/// [`ErrorKind::TooBig`] if the program would have more than `state_limit`
/// states, or its tables would be too large. The span is the repetition
/// responsible, if there is one.
pub fn compile(
    ast: &Ast,
    groups: usize,
    direction: Direction,
    state_limit: usize,
) -> Result<Program, Error> {
    let planner = Planner {
        direction,
        state_limit,
    };
    let part = planner.plan_all(ast)?;

    let mut builder = Builder::default();
    if let Some(part) = &part {
        builder.part(part);
    }
    let (before, after) = (ast.span.start, ast.span.end);
    let last = match direction {
        Direction::Forward => after,
        Direction::Reverse => before,
    };
    builder.push(Inst::Match, Span::new(last, last));

    let search_start = match direction {
        Direction::Forward => builder.search_loop(Span::new(before, before)),
        Direction::Reverse => 0,
    };
    Program::new(
        builder.insts,
        builder.spans,
        0,
        search_start,
        direction,
        groups,
    )
    .ok_or_else(|| {
        let message = "too big: this tells too many characters apart";
        Error::new(ErrorKind::TooBig, message, ast.span)
    })
}

/// A piece of pattern that takes at least one state.
struct Part<'a> {
    kind: PartKind<'a>,
    span: Span,
    /// How many states it takes. `usize::MAX` stands for anything beyond.
    size: usize,
    /// Whether it might match without consuming anything.
    nullable: bool,
}

/// Where a part may be missing, `None` stands for one that takes no states:
/// it matches the empty string and records nothing.
enum PartKind<'a> {
    Set(&'a CharSet),
    Look(Look),
    Group {
        body: Option<Box<Part<'a>>>,
        index: u32,
    },
    /// In the order the machine reads them.
    Row(Vec<Part<'a>>),
    /// Most preferred first, with at most one `None`.
    Choice(Vec<Option<Part<'a>>>),
    Repeat {
        body: Box<Part<'a>>,
        min: u32,
        max: Option<u32>,
        greedy: bool,
    },
}

struct Planner {
    direction: Direction,
    state_limit: usize,
}

impl Planner {
    /// The states [`compile`] adds around the pattern.
    fn extra_states(&self) -> usize {
        match self.direction {
            Direction::Forward => 3,
            Direction::Reverse => 1,
        }
    }

    fn plan_all<'a>(&self, ast: &'a Ast) -> Result<Option<Part<'a>>, Error> {
        if self.extra_states() > self.state_limit {
            return Err(self.too_big(ast.span));
        }
        self.plan(ast)
    }

    /// Plans one node. `None` if it takes no states.
    fn plan<'a>(&self, ast: &'a Ast) -> Result<Option<Part<'a>>, Error> {
        let Some(part) = self.plan_kind(ast)? else {
            return Ok(None);
        };
        if part.size.saturating_add(self.extra_states()) > self.state_limit {
            let blame = main_repeat(&part, part.size / 2).unwrap_or(&part);
            return Err(self.too_big(blame.span));
        }
        Ok(Some(part))
    }

    fn plan_kind<'a>(&self, ast: &'a Ast) -> Result<Option<Part<'a>>, Error> {
        let (kind, size, nullable) = match &ast.kind {
            AstKind::Empty => return Ok(None),
            AstKind::Set(set) => (PartKind::Set(set), 1, false),
            AstKind::Look(look) => (PartKind::Look(*look), 1, true),
            AstKind::Group { node, .. } if self.direction == Direction::Reverse => {
                return self.plan(node);
            }
            AstKind::Group { node, index } => {
                let (body, index) = (self.plan(node)?.map(Box::new), *index);
                let (size, nullable) = body.as_ref().map_or((0, true), |b| (b.size, b.nullable));
                let kind = PartKind::Group { body, index };
                (kind, size.saturating_add(2), nullable)
            }
            AstKind::Concat(items) => return self.plan_row(items, ast.span),
            AstKind::Alternate(items) => return self.plan_choice(items, ast.span),
            // The body may be as big as it likes if there are no copies of it.
            AstKind::Repeat { max: Some(0), .. } => return Ok(None),
            AstKind::Repeat {
                node,
                min,
                max,
                greedy,
            } => {
                let Some(body) = self.plan(node)? else {
                    return Ok(None);
                };
                let size = repeat_size(&body, *min, *max);
                let nullable = *min == 0 || body.nullable;
                let kind = PartKind::Repeat {
                    body: Box::new(body),
                    min: *min,
                    max: *max,
                    greedy: *greedy,
                };
                (kind, size, nullable)
            }
        };
        Ok(Some(Part {
            kind,
            span: ast.span,
            size,
            nullable,
        }))
    }

    fn plan_row<'a>(&self, items: &'a [Ast], span: Span) -> Result<Option<Part<'a>>, Error> {
        let mut parts = Vec::with_capacity(items.len());
        for item in items {
            parts.extend(self.plan(item)?);
        }
        if parts.len() <= 1 {
            return Ok(parts.pop());
        }
        if self.direction == Direction::Reverse {
            parts.reverse();
        }
        Ok(Some(Part {
            size: total_size(&parts),
            nullable: parts.iter().all(|p| p.nullable),
            kind: PartKind::Row(parts),
            span,
        }))
    }

    fn plan_choice<'a>(&self, items: &'a [Ast], span: Span) -> Result<Option<Part<'a>>, Error> {
        let mut branches: Vec<Option<Part>> = Vec::with_capacity(items.len());
        let mut has_empty = false;
        for item in items {
            let branch = self.plan(item)?;
            // A second empty branch is never tried: the first one always wins.
            if branch.is_some() || !has_empty {
                has_empty |= branch.is_none();
                branches.push(branch);
            }
        }
        if branches.len() <= 1 {
            return Ok(branches.pop().flatten());
        }
        Ok(Some(Part {
            size: total_size(branches.iter().flatten()).saturating_add(1),
            nullable: has_empty || branches.iter().flatten().any(|p| p.nullable),
            kind: PartKind::Choice(branches),
            span,
        }))
    }

    fn too_big(&self, span: Span) -> Error {
        let message = format!(
            "too big: this would take more than {} states",
            self.state_limit
        );
        Error::new(ErrorKind::TooBig, message, span)
    }
}

fn total_size<'p, 'a: 'p>(parts: impl IntoIterator<Item = &'p Part<'a>>) -> usize {
    parts
        .into_iter()
        .fold(0, |sum, part| sum.saturating_add(part.size))
}

/// How many states [`Builder::repeat`] makes.
fn repeat_size(body: &Part, min: u32, max: Option<u32>) -> usize {
    let (copies, choices) = match max {
        Some(max) => (max.max(min), max.saturating_sub(min)),
        None if min == 0 && body.nullable => (1, 2),
        None => (min.max(1), 1),
    };
    body.size
        .saturating_mul(copies as usize)
        .saturating_add(choices as usize)
}

/// The outermost repetition with more than `half` the states, if there is one.
fn main_repeat<'p, 'a>(part: &'p Part<'a>, half: usize) -> Option<&'p Part<'a>> {
    if part.size <= half {
        return None;
    }
    match &part.kind {
        PartKind::Repeat { .. } => Some(part),
        PartKind::Set(_) | PartKind::Look(_) => None,
        PartKind::Group { body, .. } => main_repeat(body.as_deref()?, half),
        PartKind::Row(parts) => parts.iter().find_map(|p| main_repeat(p, half)),
        PartKind::Choice(branches) => branches.iter().flatten().find_map(|p| main_repeat(p, half)),
    }
}

/// A way out of a state that leads nowhere yet.
#[derive(Clone, Copy)]
struct Exit {
    state: StateId,
    /// Which of a union's choices. 0 for other states.
    choice: usize,
}

/// Lays out states in the order they are read.
///
/// `open` holds every exit that should lead to whatever comes next. A part that
/// can be skipped just leaves an exit there, so no state exists only to join
/// paths together.
#[derive(Default)]
struct Builder {
    insts: Vec<Inst>,
    spans: Vec<Span>,
    open: Vec<Exit>,
}

/// Stands in for the target of an open exit.
const NOWHERE: StateId = StateId::MAX;

impl Builder {
    fn next_id(&self) -> StateId {
        self.insts.len() as StateId
    }

    /// Adds a state and leads every open exit to it.
    fn push(&mut self, inst: Inst, span: Span) -> StateId {
        let id = self.next_id();
        self.close(id);
        self.insts.push(inst);
        self.spans.push(span);
        id
    }

    /// Adds a state with one way out, which is left open.
    fn step(&mut self, inst: Inst, span: Span) {
        let state = self.push(inst, span);
        self.open.push(Exit { state, choice: 0 });
    }

    /// Leads every open exit to `target`.
    fn close(&mut self, target: StateId) {
        for exit in self.open.drain(..) {
            match &mut self.insts[exit.state as usize] {
                Inst::Set { next, .. }
                | Inst::Any { next }
                | Inst::Look { next, .. }
                | Inst::Save { next, .. } => *next = target,
                Inst::Union { next } => next[exit.choice] = target,
                Inst::Match => unreachable!("a match has no exit"),
            }
        }
    }

    fn part(&mut self, part: &Part) {
        let next = NOWHERE;
        match &part.kind {
            PartKind::Set(set) => {
                let set = (*set).clone();
                self.step(Inst::Set { set, next }, part.span);
            }
            PartKind::Look(look) => self.step(Inst::Look { look: *look, next }, part.span),
            PartKind::Group { body, index } => {
                let slot = index * 2;
                self.step(Inst::Save { slot, next }, part.span);
                if let Some(body) = body {
                    self.part(body);
                }
                let slot = slot + 1;
                self.step(Inst::Save { slot, next }, part.span);
            }
            PartKind::Row(parts) => parts.iter().for_each(|p| self.part(p)),
            PartKind::Choice(branches) => self.choice(branches, part.span),
            PartKind::Repeat {
                body,
                min,
                max: Some(max),
                greedy,
            } => {
                self.copies(body, *min);
                self.optional_copies(body, max.saturating_sub(*min), *greedy, part.span);
            }
            PartKind::Repeat {
                body,
                min,
                max: None,
                greedy,
            } => self.unbounded(body, *min, *greedy, part.span),
        }
    }

    fn choice(&mut self, branches: &[Option<Part>], span: Span) {
        let next = vec![NOWHERE; branches.len()];
        let state = self.push(Inst::Union { next }, span);
        let mut exits = Vec::new();
        for (choice, branch) in branches.iter().enumerate() {
            self.open.push(Exit { state, choice });
            if let Some(part) = branch {
                self.part(part);
            }
            exits.append(&mut self.open);
        }
        self.open = exits;
    }

    /// Adds the choice between one more round of a repetition and moving on.
    /// The way into the round is left open, the way past it is returned.
    fn round(&mut self, greedy: bool, span: Span) -> Exit {
        let next = vec![NOWHERE; 2];
        let state = self.push(Inst::Union { next }, span);
        let (enter, leave) = if greedy { (0, 1) } else { (1, 0) };
        self.open.push(Exit {
            state,
            choice: enter,
        });
        Exit {
            state,
            choice: leave,
        }
    }

    fn copies(&mut self, body: &Part, count: u32) {
        for _ in 0..count {
            self.part(body);
        }
    }

    /// `x{0,3}` as `(x(xx?)?)?`: giving up on one copy gives up on the rest.
    fn optional_copies(&mut self, body: &Part, count: u32, greedy: bool, span: Span) {
        let mut exits = Vec::new();
        for _ in 0..count {
            exits.push(self.round(greedy, span));
            self.part(body);
        }
        self.open.append(&mut exits);
    }

    fn unbounded(&mut self, body: &Part, min: u32, greedy: bool, span: Span) {
        if min > 0 {
            self.copies(body, min - 1);
            self.one_or_more(body, greedy, span);
        } else if body.nullable {
            // As `(x+)?`. If the choice came before the body, a round that
            // consumed nothing would return to a state already visited at this
            // position and be dropped, along with the groups it had set.
            let skip = self.round(greedy, span);
            self.one_or_more(body, greedy, span);
            self.open.push(skip);
        } else {
            let choice = self.next_id();
            let leave = self.round(greedy, span);
            self.part(body);
            self.close(choice);
            self.open.push(leave);
        }
    }

    fn one_or_more(&mut self, body: &Part, greedy: bool, span: Span) {
        let entrance = self.next_id();
        self.part(body);
        let leave = self.round(greedy, span);
        self.close(entrance);
        self.open.push(leave);
    }

    /// Adds a loop that tries state 0 and otherwise skips one symbol.
    fn search_loop(&mut self, span: Span) -> StateId {
        let start = self.next_id();
        let skip = start + 1;
        self.push(
            Inst::Union {
                next: vec![0, skip],
            },
            span,
        );
        self.push(Inst::Any { next: start }, span);
        start
    }
}
