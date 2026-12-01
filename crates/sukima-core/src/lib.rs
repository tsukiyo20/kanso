//! The domain model of Sukima.
//!
//! Everything here is plain data with no I/O: what a book is, where it came
//! from, how far the reader got in it, and the library that holds them. The
//! importers in `sukima-formats`, the persistence in `sukima-store` and the
//! NSH views in the `sukima` crate all speak these types.

mod book;
mod error;
mod library;
mod progress;
mod time;

pub use book::{Book, BookFormat, BookId, BookSource, MediaKind};
pub use error::{Error, Result};
pub use library::{Library, Sort};
pub use progress::{Position, ReadingProgress};
pub use time::now_ms;
