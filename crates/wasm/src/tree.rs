//! The pattern's tree as JSON, for the page to put into words.

use regex_lens::ast::{Ast, AstKind};
use regex_lens::charset::{next_char, CharSet};

use crate::json::Json;

/// A set is written out in full up to this many characters.
const MAX_CHARS: usize = 4;

/// ```text
/// {"kind": "empty|set|look|repeat|group|concat|alternate",
///  "span": [start, end], "source": "...",
///  "items": [node, ...],                      not for empty, set and look
///  "chars": "aA" or null, "newline": bool,    set: null if there are many
///  "look": "TextStart|WordBoundary|...",      look
///  "min", "max": n or null, "greedy": bool,   repeat
///  "index": n}                                group
/// ```
pub fn tree(j: &mut Json, ast: &Ast, pattern: &str) {
    let kind = match &ast.kind {
        AstKind::Empty => "empty",
        AstKind::Set(_) => "set",
        AstKind::Look(_) => "look",
        AstKind::Repeat { .. } => "repeat",
        AstKind::Group { .. } => "group",
        AstKind::Concat(_) => "concat",
        AstKind::Alternate(_) => "alternate",
    };
    let (start, end) = (ast.span.start, ast.span.end);
    j.object(|j| {
        j.key("kind").string(kind);
        j.key("span").list([start, end], Json::number);
        j.key("source").string(&pattern[start..end]);
        match &ast.kind {
            AstKind::Empty => {}
            AstKind::Set(set) => {
                match few(set) {
                    Some(chars) => j.key("chars").string(&chars),
                    None => j.key("chars").null(),
                }
                j.key("newline").boolean(set.contains('\n'));
            }
            AstKind::Look(look) => j.key("look").string(&format!("{look:?}")),
            AstKind::Repeat {
                node,
                min,
                max,
                greedy,
            } => {
                j.key("min").number(*min as usize);
                j.key("max").maybe(max.map(|max| max as usize));
                j.key("greedy").boolean(*greedy);
                items(j, std::slice::from_ref(&**node), pattern);
            }
            AstKind::Group { node, index } => {
                j.key("index").number(*index as usize);
                items(j, std::slice::from_ref(&**node), pattern);
            }
            AstKind::Concat(nodes) | AstKind::Alternate(nodes) => items(j, nodes, pattern),
        }
    });
}

fn items(j: &mut Json, nodes: &[Ast], pattern: &str) {
    j.key("items").list(nodes, |j, node| tree(j, node, pattern));
}

/// The members of a small set.
fn few(set: &CharSet) -> Option<String> {
    let mut chars = String::new();
    for (count, c) in set
        .ranges()
        .iter()
        .flat_map(|&(lo, hi)| {
            std::iter::successors(Some(lo), move |&c| next_char(c).filter(|&c| c <= hi))
        })
        .enumerate()
    {
        if count == MAX_CHARS {
            return None;
        }
        chars.push(c);
    }
    Some(chars)
}
