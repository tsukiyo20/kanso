//! The domain model of Kanso.
//!
//! Everything here is plain data with no I/O: what a book is, where it came
//! from, how far the reader got in it, and the library that holds them. The
//! importers in `kanso-formats`, the persistence in `kanso-store` and the
//! NSH views in the `kanso` crate all speak these types.

mod book;
mod error;
mod library;
mod notes;
mod progress;
mod time;

pub use book::{Book, BookFormat, BookId, BookSource, MediaKind};
pub use error::{Error, Result};
pub use library::{Library, Sort};
pub use notes::{Annotation, Bookmark, HighlightTone, export_notes_markdown};
pub use progress::{Position, ReadingProgress};
pub use time::now_ms;
