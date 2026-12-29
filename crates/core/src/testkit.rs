//! What the tests share: a slow matcher simple enough to trust, a reader for
//! printed programs, and random programs and texts.

use crate::ast::{Ast, AstKind, Span};
use crate::charset::CharSet;
use crate::input::{Direction, Input};
use crate::look::Look;
use crate::program::{Inst, Program, Slots, StateId};

/// A small repeatable random number generator (xorshift64*).
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    pub fn bits(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// A number in `0..n`. `n` must not be 0.
    pub fn below(&mut self, n: usize) -> usize {
        ((self.bits() >> 32) as usize * n) >> 32
    }

    pub fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }

    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }
}

/// Forward search by trying one path at a time, most preferred first, never
/// visiting the same state at the same position twice.
///
/// This defines what [`pike::search`](crate::pike::search) must return, and its
/// slot 1 is what [`dfa::search`](crate::dfa::search) must return.
pub fn reference_captures(program: &Program, input: &Input) -> Option<Slots> {
    assert_eq!(program.direction(), Direction::Forward);
    let mut seen = vec![false; program.len() * (input.text.len() + 1)];
    let mut from = input.start;
    loop {
        // Each entry carries its own captures. Wasteful, and hard to get wrong.
        let mut slots: Slots = vec![None; program.slots()];
        slots[0] = Some(from);
        let mut stack = vec![(program.start(), from, slots)];
        while let Some((id, at, mut slots)) = stack.pop() {
            let mark = &mut seen[id as usize * (input.text.len() + 1) + at];
            if std::mem::replace(mark, true) {
                continue;
            }
            match program.inst(id) {
                Inst::Match => {
                    slots[1] = Some(at);
                    return Some(slots);
                }
                Inst::Save { slot, next } => {
                    slots[*slot as usize] = Some(at);
                    stack.push((*next, at, slots));
                }
                Inst::Union { next } => {
                    stack.extend(next.iter().rev().map(|&n| (n, at, slots.clone())));
                }
                _ => {
                    if let Some((next, at)) = advance(program, input, id, at) {
                        stack.push((next, at, slots));
                    }
                }
            }
        }
        if input.anchored {
            return None;
        }
        from = input.step(Direction::Forward, from)?.1;
    }
}

/// Every position a match can end at, anchored where the search begins, in the
/// order the program reads. The last one is the longest match, which is what
/// [`dfa::search`](crate::dfa::search) must return for a reverse program. The
/// first is what a search with `earliest` must return.
pub fn reference_all_ends(program: &Program, input: &Input) -> Vec<usize> {
    let dir = program.direction();
    let mut seen = vec![false; program.len() * (input.text.len() + 1)];
    let mut stack = vec![(program.start(), input.origin(dir))];
    let mut ends = Vec::new();
    while let Some((id, at)) = stack.pop() {
        let mark = &mut seen[id as usize * (input.text.len() + 1) + at];
        if std::mem::replace(mark, true) {
            continue;
        }
        match program.inst(id) {
            Inst::Match => ends.push(at),
            Inst::Save { next, .. } => stack.push((*next, at)),
            Inst::Union { next } => stack.extend(next.iter().map(|&n| (n, at))),
            _ => stack.extend(advance(program, input, id, at)),
        }
    }
    ends.sort_unstable();
    ends.dedup();
    if dir == Direction::Reverse {
        ends.reverse();
    }
    ends
}

fn advance(program: &Program, input: &Input, id: StateId, at: usize) -> Option<(StateId, usize)> {
    match program.inst(id) {
        Inst::Look { look, next } => {
            let (before, after) = input.sides(program.alphabet(), at);
            look.holds(before, after).then_some((*next, at))
        }
        Inst::Set { next, .. } | Inst::Any { next } => {
            let (symbol, after) = input.step(program.direction(), at)?;
            let class = program.alphabet().class(symbol);
            program.accepts(id, class).then_some((*next, after))
        }
        _ => unreachable!("handled by the caller"),
    }
}

/// Reads the text that a [`Program`] prints. Sets may be `[...]` with ranges,
/// `^` and the escapes the printer uses, or a single character. Spans are lost.
///
/// # Panics
///
/// On anything it can't read.
pub fn assemble(text: &str) -> Program {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    let head: Vec<&str> = lines.next().expect("a header").split(' ').collect();
    let direction = match head[0] {
        "forward" => Direction::Forward,
        "reverse" => Direction::Reverse,
        other => panic!("direction {other:?}"),
    };
    let field = |i: usize, name: &str| -> usize {
        let (key, value) = head[i].split_once('=').expect("key=value");
        assert_eq!(key, name);
        value.parse().expect("a number")
    };
    let insts: Vec<Inst> = lines
        .enumerate()
        .map(|(i, line)| {
            let (id, rest) = line.split_once(": ").expect("a state number");
            assert_eq!(id.parse::<usize>().unwrap(), i, "states in order");
            let (op, rest) = rest.split_once(' ').unwrap_or((rest, ""));
            let (arg, next) = match rest.rsplit_once("-> ") {
                Some((arg, next)) => (arg.trim_end(), next.parse().expect("a state")),
                None => (rest, 0),
            };
            match op {
                "set" => Inst::Set {
                    set: read_set(arg),
                    next,
                },
                "any" => Inst::Any { next },
                "union" => Inst::Union {
                    next: arg.split(' ').map(|n| n.parse().unwrap()).collect(),
                },
                "look" => Inst::Look {
                    look: *Look::ALL
                        .iter()
                        .find(|l| l.name() == arg)
                        .unwrap_or_else(|| panic!("assertion {arg:?}")),
                    next,
                },
                "save" => Inst::Save {
                    slot: arg.parse().unwrap(),
                    next,
                },
                "match" => Inst::Match,
                other => panic!("instruction {other:?}"),
            }
        })
        .collect();
    let spans = vec![Span::default(); insts.len()];
    let state = |i, name| field(i, name) as StateId;
    Program::new(
        insts,
        spans,
        state(1, "start"),
        state(2, "search"),
        direction,
        field(3, "groups"),
    )
    .expect("a small program")
}

fn read_set(text: &str) -> CharSet {
    let mut chars = text.chars().peekable();
    let one = |c: char, chars: &mut std::iter::Peekable<std::str::Chars>| match c {
        '\\' => match chars.next().unwrap() {
            'n' => '\n',
            'r' => '\r',
            't' => '\t',
            'x' => {
                assert_eq!((chars.next(), chars.next()), (Some('2'), Some('0')));
                ' '
            }
            'u' => {
                let hex: String = chars
                    .skip_while(|&c| c == '{')
                    .take_while(|&c| c != '}')
                    .collect();
                char::from_u32(u32::from_str_radix(&hex, 16).unwrap()).unwrap()
            }
            c => c,
        },
        c => c,
    };
    let first = chars.next().expect("a set");
    if first != '[' {
        return CharSet::single(one(first, &mut chars));
    }
    let negated = chars.next_if_eq(&'^').is_some();
    let mut ranges = Vec::new();
    while let Some(c) = chars.next() {
        if c == ']' {
            break;
        }
        let lo = one(c, &mut chars);
        let hi = match chars.next_if_eq(&'-') {
            Some(_) => {
                let c = chars.next().unwrap();
                one(c, &mut chars)
            }
            None => lo,
        };
        ranges.push((lo, hi));
    }
    let set = CharSet::new(ranges);
    if negated {
        set.negate()
    } else {
        set
    }
}

/// A random machine. Its states are wired at random, so it has the loops of
/// free moves and the unreachable corners that compiled patterns rarely do.
/// Forward ones get the `Any` loop in front, as the compiler does it.
pub fn random_program(rng: &mut Rng, direction: Direction) -> Program {
    let n = 2 + rng.below(10);
    let groups = match direction {
        Direction::Forward => 1 + rng.below(3),
        Direction::Reverse => 1,
    };
    let looks = rng.chance(50);
    let mut insts: Vec<Inst> = (0..n)
        .map(|_| {
            let next = rng.below(n + 1) as StateId;
            match rng.below(10) {
                0..=4 => {
                    let set = CharSet::new((0..1 + rng.below(2)).map(|_| {
                        *rng.pick(&[
                            ('a', 'a'),
                            ('b', 'b'),
                            ('a', 'b'),
                            ('b', 'c'),
                            (' ', ' '),
                            ('\n', '\n'),
                            ('é', 'é'),
                            ('a', '\u{10FFFF}'),
                        ])
                    }));
                    Inst::Set { set, next }
                }
                5..=7 => Inst::Union {
                    next: (0..1 + rng.below(3))
                        .map(|_| rng.below(n + 1) as StateId)
                        .collect(),
                },
                8 if looks => Inst::Look {
                    look: *rng.pick(&Look::ALL),
                    next,
                },
                9 if groups > 1 => Inst::Save {
                    slot: 2 + rng.below(groups * 2 - 2) as u32,
                    next,
                },
                _ => Inst::Union { next: vec![next] },
            }
        })
        .collect();
    insts.push(Inst::Match);
    let mut search_start = 0;
    if direction == Direction::Forward {
        search_start = insts.len() as StateId;
        insts.push(Inst::Union {
            next: vec![0, search_start + 1],
        });
        insts.push(Inst::Any { next: search_start });
    }
    let spans = vec![Span::default(); insts.len()];
    Program::new(insts, spans, 0, search_start, direction, groups).expect("a small program")
}

/// A random tree and its number of groups, counting group 0. Repetitions of
/// things that can be empty, and lazy ones, come up often.
pub fn random_ast(rng: &mut Rng, depth: usize) -> (Ast, usize) {
    let mut groups = 1;
    let ast = grow(rng, depth, &mut groups);
    (ast, groups)
}

fn grow(rng: &mut Rng, depth: usize, groups: &mut usize) -> Ast {
    let kind = match rng.below(if depth == 0 { 8 } else { 20 }) {
        0 => AstKind::Empty,
        1 => AstKind::Look(*rng.pick(&Look::ALL)),
        2..=5 => AstKind::Set(CharSet::single(*rng.pick(&['a', 'b', 'c', ' ', 'é']))),
        6 => AstKind::Set(CharSet::new([*rng.pick(&[
            ('a', 'b'),
            ('b', 'c'),
            ('b', '☃'),
        ])])),
        7 => AstKind::Set(CharSet::single('\n').negate()),
        8..=11 => AstKind::Concat(
            (0..2 + rng.below(3))
                .map(|_| grow(rng, depth - 1, groups))
                .collect(),
        ),
        12..=13 => AstKind::Alternate(
            (0..2 + rng.below(2))
                .map(|_| grow(rng, depth - 1, groups))
                .collect(),
        ),
        14..=15 => {
            let index = *groups as u32;
            *groups += 1;
            AstKind::Group {
                node: Box::new(grow(rng, depth - 1, groups)),
                index,
            }
        }
        _ => {
            let (min, max) = *rng.pick(&[
                (0, None),
                (0, None),
                (1, None),
                (1, None),
                (0, Some(1)),
                (0, Some(0)),
                (2, None),
                (2, Some(2)),
                (0, Some(2)),
                (1, Some(3)),
            ]);
            AstKind::Repeat {
                node: Box::new(grow(rng, depth - 1, groups)),
                min,
                max,
                greedy: rng.chance(65),
            }
        }
    };
    Ast::new(kind, Span::default())
}

/// Spells a tree as a pattern any Perl-like engine with Unicode classes reads.
pub fn pattern_of(ast: &Ast) -> String {
    let wrapped = |items: &[Ast], between: &str| {
        let parts: Vec<String> = items.iter().map(pattern_of).collect();
        format!("(?:{})", parts.join(between))
    };
    match &ast.kind {
        AstKind::Empty => "(?:)".to_string(),
        AstKind::Set(set) => set.to_string(),
        AstKind::Look(look) => look.to_string(),
        AstKind::Group { node, .. } => format!("({})", pattern_of(node)),
        AstKind::Concat(items) => wrapped(items, ""),
        AstKind::Alternate(items) => wrapped(items, "|"),
        AstKind::Repeat {
            node,
            min,
            max,
            greedy,
        } => {
            let count = match (min, max) {
                (0, None) => "*".to_string(),
                (1, None) => "+".to_string(),
                (0, Some(1)) => "?".to_string(),
                (min, None) => format!("{{{min},}}"),
                (min, Some(max)) if min == max => format!("{{{min}}}"),
                (min, Some(max)) => format!("{{{min},{max}}}"),
            };
            let lazy = if *greedy { "" } else { "?" };
            format!("(?:{}){count}{lazy}", pattern_of(node))
        }
    }
}

/// Random text over the characters [`random_program`] cares about, with some
/// broken UTF-8 if `invalid`.
pub fn random_text(rng: &mut Rng, max_symbols: usize, invalid: bool) -> Vec<u8> {
    let mut text = Vec::new();
    for _ in 0..rng.below(max_symbols + 1) {
        if invalid && rng.chance(8) {
            text.push(*rng.pick(&[0x80, 0xC3, 0xFF, 0xE2]));
        } else {
            let c = *rng.pick(&['a', 'a', 'a', 'b', 'b', 'b', 'c', ' ', '\n', 'é', '☃']);
            text.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
        }
    }
    text
}

/// A random search over `text`: random span, sometimes anchored. The ends fall
/// between symbols.
pub fn random_input<'t>(rng: &mut Rng, text: &'t [u8]) -> Input<'t> {
    let whole = Input::new(text);
    let mut stops = vec![0];
    while let Some((_, at)) = whole.step(Direction::Forward, *stops.last().unwrap()) {
        stops.push(at);
    }
    let input = whole.anchored(rng.chance(30));
    if rng.chance(50) {
        return input;
    }
    let (a, b) = (*rng.pick(&stops), *rng.pick(&stops));
    input.span(a.min(b), a.max(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn printed_programs_read_back() {
        let mut rng = Rng::new(1);
        for i in 0..500 {
            let dir = [Direction::Forward, Direction::Reverse][i % 2];
            let program = random_program(&mut rng, dir);
            assert_eq!(assemble(&program.to_string()).insts(), program.insts());
        }
    }

    /// `a(b|bc)(c?)` by hand, against the answers of any Perl-like engine.
    #[test]
    fn reference_prefers_earlier_branches() {
        let program = assemble(
            r"forward start=0 search=11 groups=3
            0: set a -> 1
            1: save 2 -> 2
            2: union 3 4
            3: set b -> 6
            4: set b -> 5
            5: set c -> 6
            6: save 3 -> 7
            7: save 4 -> 8
            8: union 9 10
            9: set c -> 10
            10: save 5 -> 13
            11: union 0 12
            12: any -> 11
            13: match",
        );
        let found = reference_captures(&program, &Input::new(b"xabcc")).unwrap();
        let want = [1, 4, 2, 3, 3, 4].map(Some);
        assert_eq!(found, want);
        let ends = reference_all_ends(&program, &Input::new(b"abcc"));
        assert_eq!(ends, [2, 3, 4]);
    }
}
