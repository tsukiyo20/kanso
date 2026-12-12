//! How far the reader got in a book.

use serde::{Deserialize, Serialize};

/// Where the reader is in a chapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Position {
    /// A text offset, in UTF-16 code units from the chapter's start, the
    /// unit NSH's text APIs report positions in.
    Text {
        /// The offset in UTF-16 code units.
        utf16_offset: usize,
    },
    /// A comic page, counted from zero.
    Page {
        /// The page's index in the chapter.
        index: usize,
    },
}

/// How far the reader got in a book: the chapter, and the place in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadingProgress {
    /// Completion is explicit, since even a whole comic can be a single chapter.
    #[serde(default)]
    pub finished: bool,

    /// The chapter's index, counted from zero.
    pub chapter: usize,
    /// The place in the chapter.
    pub position: Position,
    /// When the reader was last there, in Unix milliseconds.
    pub updated_at: i64,
}

impl ReadingProgress {
    /// A place in a text chapter.
    pub fn text(chapter: usize, utf16_offset: usize, updated_at: i64) -> Self {
        Self {
            finished: false,
            chapter,
            position: Position::Text { utf16_offset },
            updated_at,
        }
    }

    /// A page in a comic chapter.
    pub fn page(chapter: usize, index: usize, updated_at: i64) -> Self {
        Self {
            finished: false,
            chapter,
            position: Position::Page { index },
            updated_at,
        }
    }
}

impl Default for ReadingProgress {
    fn default() -> Self {
        Self {
            finished: false,
            chapter: 0,
            position: Position::Text { utf16_offset: 0 },
            updated_at: 0,
        }
    }
}
