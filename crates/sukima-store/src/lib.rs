//! The library on disk: one JSON file, written whole.
//!
//! A library is small (a few hundred bytes per book), so it is saved as one
//! document rather than in a database. Writes go to a temporary file next to
//! the library and replace it in one rename, so a crash mid-save leaves the
//! previous library rather than a truncated one.

mod covers;

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sukima_core::{Error, Library, Result};

pub use covers::CoverCache;

/// The format version of the file, so a later version can migrate it.
const VERSION: u32 = 1;

/// What the file holds.
#[derive(Debug, Serialize, Deserialize)]
struct Document {
    version: u32,
    library: Library,
}

/// A library file at a path.
#[derive(Debug, Clone)]
pub struct LibraryFile {
    path: PathBuf,
}

impl LibraryFile {
    /// A library at `path`. The file need not exist yet.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// Where the library is stored.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Reads the library, or an empty one when the file does not exist yet.
    pub fn load(&self) -> Result<Library> {
        let bytes = match std::fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Library::new());
            }
            Err(error) => return Err(error.into()),
        };
        let document: Document = serde_json::from_slice(&bytes)
            .map_err(|error| Error::Corrupt(format!("{}: {error}", self.path.display())))?;
        if document.version > VERSION {
            log::warn!(
                "library: {} was written by a newer Sukima (format {}); reading it anyway",
                self.path.display(),
                document.version
            );
        }
        Ok(document.library)
    }

    /// Writes `library` in place of the file.
    pub fn save(&self, library: &Library) -> Result<()> {
        let document = Document {
            version: VERSION,
            library: library.clone(),
        };
        let json = serde_json::to_vec_pretty(&document)
            .map_err(|error| Error::Corrupt(format!("the library cannot be written: {error}")))?;

        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let temporary = self.path.with_extension("json.tmp");
        std::fs::write(&temporary, json)?;
        std::fs::rename(&temporary, &self.path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sukima_core::{Book, BookFormat, BookSource, ReadingProgress};

    fn library() -> Library {
        let mut library = Library::new();
        library.upsert(
            Book::new(
                "a",
                "A Book",
                BookFormat::Epub,
                BookSource::Local {
                    path: "/tmp/a.epub".into(),
                },
                1,
            )
            .with_author("Someone"),
        );
        library.set_progress(&"a".into(), ReadingProgress::text(2, 300, 4));
        library
    }

    #[test]
    fn missing_file_is_an_empty_library() {
        let directory = tempfile::tempdir().unwrap();
        let file = LibraryFile::new(directory.path().join("library.json"));
        assert!(file.load().unwrap().is_empty());
    }

    #[test]
    fn save_and_load_round_trip() {
        let directory = tempfile::tempdir().unwrap();
        let file = LibraryFile::new(directory.path().join("nested/library.json"));
        let library = library();
        file.save(&library).unwrap();
        assert_eq!(file.load().unwrap(), library);
    }

    #[test]
    fn saving_leaves_no_temporary_file() {
        let directory = tempfile::tempdir().unwrap();
        let file = LibraryFile::new(directory.path().join("library.json"));
        file.save(&library()).unwrap();
        file.save(&library()).unwrap();
        let names: Vec<String> = std::fs::read_dir(directory.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["library.json"]);
    }

    #[test]
    fn corrupt_file_is_reported() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("library.json");
        std::fs::write(&path, b"{not json").unwrap();
        assert!(matches!(
            LibraryFile::new(&path).load(),
            Err(Error::Corrupt(_))
        ));
    }
}
