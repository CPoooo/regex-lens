//! Assertions about a position: `^`, `$`, `\b` and friends.

use std::fmt;

/// What stands on one side of a position.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    /// The start or end of the text.
    Edge,
    /// `\n`.
    Newline,
    /// A character matched by `\w`.
    Word,
    /// Any other character.
    Other,
    /// A byte that isn't part of valid UTF-8.
    Invalid,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Look {
    /// `\A`, and `^` without `(?m)`.
    TextStart,
    /// `\z`, and `$` without `(?m)`.
    TextEnd,
    /// `^` under `(?m)`.
    LineStart,
    /// `$` under `(?m)`.
    LineEnd,
    /// `\b`
    WordBoundary,
    /// `\B`
    NotWordBoundary,
    /// `\b{start}` and `\<`
    WordStart,
    /// `\b{end}` and `\>`
    WordEnd,
}

impl Look {
    pub const ALL: [Look; 8] = [
        Look::TextStart,
        Look::TextEnd,
        Look::LineStart,
        Look::LineEnd,
        Look::WordBoundary,
        Look::NotWordBoundary,
        Look::WordStart,
        Look::WordEnd,
    ];

    /// Whether the assertion holds between `before` and `after`, which are
    /// always in text order, even when the search runs backwards.
    pub fn holds(self, before: Side, after: Side) -> bool {
        let (word_before, word_after) = (before == Side::Word, after == Side::Word);
        match self {
            Look::TextStart => before == Side::Edge,
            Look::TextEnd => after == Side::Edge,
            Look::LineStart => matches!(before, Side::Edge | Side::Newline),
            Look::LineEnd => matches!(after, Side::Edge | Side::Newline),
            Look::WordBoundary => word_before != word_after,
            // Next to invalid UTF-8 neither \b's opposite nor its absence is
            // claimed. This follows the Rust regex crate.
            Look::NotWordBoundary => {
                word_before == word_after && before != Side::Invalid && after != Side::Invalid
            }
            Look::WordStart => !word_before && word_after,
            Look::WordEnd => word_before && !word_after,
        }
    }

    /// Whether the answer depends on `\w`.
    pub fn is_word(self) -> bool {
        matches!(
            self,
            Look::WordBoundary | Look::NotWordBoundary | Look::WordStart | Look::WordEnd
        )
    }

    /// The spelling used by [`fmt::Display`].
    pub fn name(self) -> &'static str {
        match self {
            Look::TextStart => "\\A",
            Look::TextEnd => "\\z",
            Look::LineStart => "(?m:^)",
            Look::LineEnd => "(?m:$)",
            Look::WordBoundary => "\\b",
            Look::NotWordBoundary => "\\B",
            Look::WordStart => "\\b{start}",
            Look::WordEnd => "\\b{end}",
        }
    }
}

impl fmt::Display for Look {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}
