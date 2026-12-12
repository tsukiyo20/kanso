//! Bookmarks, highlights and reading notes for a book.
//!
//! Plain data with no I/O: [`kanso-store`] persists them in SQLite and the
//! reader presents, jumps to, and exports them as Markdown.

use serde::{Deserialize, Serialize};

use crate::{Book, BookId, Position};

/// The semantic highlight tint attached to a saved excerpt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HighlightTone {
    /// Warm amber highlight, the default.
    #[default]
    Yellow,
    /// Calm blue highlight.
    Blue,
    /// Soft leaf green highlight.
    Green,
    /// Gentle rose pink highlight.
    Pink,
}

impl HighlightTone {
    /// Every highlight tint in presentation order.
    pub const ALL: [Self; 4] = [Self::Yellow, Self::Blue, Self::Green, Self::Pink];

    /// The stable key stored in SQLite.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Yellow => "yellow",
            Self::Blue => "blue",
            Self::Green => "green",
            Self::Pink => "pink",
        }
    }

    /// Parses a stored key, falling back to [`Self::Yellow`].
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "blue" => Self::Blue,
            "green" => Self::Green,
            "pink" => Self::Pink,
            _ => Self::Yellow,
        }
    }
}

/// A saved place in a book (either a novel page offset or a comic page).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bookmark {
    /// Stable database id (`0` before persistence).
    pub id: i64,
    /// The book this bookmark belongs to.
    pub book_id: BookId,
    /// Zero-based chapter index.
    pub chapter: usize,
    /// Position within the chapter (UTF-16 text offset or comic page index).
    pub position: Position,
    /// Short human-readable preview label (first line of page, or page number).
    pub label: String,
    /// Creation timestamp in Unix milliseconds.
    pub created_at: i64,
}

/// A highlighted excerpt with an optional reader note.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Annotation {
    /// Stable database id (`0` before persistence).
    pub id: i64,
    /// The book this annotation belongs to.
    pub book_id: BookId,
    /// Zero-based chapter index.
    pub chapter: usize,
    /// UTF-16 offset in the chapter where the excerpt starts (inclusive).
    pub offset: u32,
    /// UTF-16 offset in the chapter where the excerpt ends (exclusive).
    #[serde(default)]
    pub end_offset: u32,
    /// The saved excerpt from the book.
    pub quote: String,
    /// The reader's optional commentary.
    pub note: String,
    /// Highlight tint.
    pub color: HighlightTone,
    /// Creation timestamp in Unix milliseconds.
    pub created_at: i64,
    /// Last update timestamp in Unix milliseconds.
    pub updated_at: i64,
}

/// Formats a book's bookmarks and annotations as clean Markdown.
pub fn export_notes_markdown(
    book: &Book,
    chapter_titles: &[String],
    bookmarks: &[Bookmark],
    annotations: &[Annotation],
) -> String {
    let mut out = String::new();
    out.push_str("# ");
    out.push_str(&book.title);
    out.push('\n');
    if let Some(author) = book.author.as_deref().filter(|a| !a.trim().is_empty()) {
        out.push_str("\n- Author: ");
        out.push_str(author);
        out.push('\n');
    }

    if !annotations.is_empty() {
        out.push_str("\n## Highlights & Notes\n");
        let mut last_chapter: Option<usize> = None;
        for item in annotations {
            if last_chapter != Some(item.chapter) {
                last_chapter = Some(item.chapter);
                out.push_str("\n### ");
                out.push_str(&chapter_heading(chapter_titles, item.chapter));
                out.push('\n');
            }
            out.push('\n');
            for line in item.quote.lines() {
                out.push_str("> ");
                out.push_str(line.trim());
                out.push('\n');
            }
            if !item.note.trim().is_empty() {
                out.push('\n');
                out.push_str(item.note.trim());
                out.push('\n');
            }
        }
    }

    if !bookmarks.is_empty() {
        out.push_str("\n## Bookmarks\n\n");
        for mark in bookmarks {
            let heading = chapter_heading(chapter_titles, mark.chapter);
            let detail = match mark.position {
                Position::Page { index } => format!("Page {}", index + 1),
                Position::Text { .. } => mark.label.clone(),
            };
            if detail.trim().is_empty() {
                out.push_str(&format!("- **{heading}**\n"));
            } else {
                out.push_str(&format!("- **{heading}** — {}\n", detail.trim()));
            }
        }
    }

    out
}

fn chapter_heading(titles: &[String], index: usize) -> String {
    titles
        .get(index)
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| format!("Chapter {}", index + 1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BookFormat, BookSource};

    #[test]
    fn highlight_color_round_trips() {
        for color in HighlightTone::ALL {
            assert_eq!(HighlightTone::parse(color.as_str()), color);
        }
        assert_eq!(HighlightTone::parse("unknown"), HighlightTone::Yellow);
    }

    #[test]
    fn markdown_export_includes_highlights_notes_and_bookmarks() {
        let book = Book::new(
            "b1",
            "Snow Country",
            BookFormat::Epub,
            BookSource::Local {
                path: "/tmp/snow.epub".into(),
            },
            1,
        )
        .with_author("Yasunari Kawabata");
        let titles = vec!["Chapter 1".to_string(), "Chapter 2".to_string()];
        let annotations = vec![Annotation {
            id: 1,
            book_id: "b1".into(),
            chapter: 0,
            offset: 12,
            end_offset: 72,
            quote: "The train came out of the long tunnel into the snow country.".into(),
            note: "Iconic opening line.".into(),
            color: HighlightTone::Yellow,
            created_at: 100,
            updated_at: 100,
        }];
        let bookmarks = vec![Bookmark {
            id: 1,
            book_id: "b1".into(),
            chapter: 1,
            position: Position::Text { utf16_offset: 40 },
            label: "The earth lay white under the night sky.".into(),
            created_at: 200,
        }];
        let md = export_notes_markdown(&book, &titles, &bookmarks, &annotations);
        assert!(md.contains("# Snow Country"));
        assert!(md.contains("- Author: Yasunari Kawabata"));
        assert!(md.contains("> The train came out of the long tunnel into the snow country."));
        assert!(md.contains("Iconic opening line."));
        assert!(md.contains("- **Chapter 2** — The earth lay white under the night sky."));
    }
}
