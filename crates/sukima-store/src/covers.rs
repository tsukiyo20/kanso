//! Book covers on disk, one file per book.
//!
//! The library file keeps the cover's path, not its bytes: a shelf of a
//! hundred EPUBs would otherwise be a hundred megabytes of JSON. The file
//! name is a hash of the book's id, so a book's cover changes in place when
//! the book is imported again, and the extension says what the bytes are.

use std::path::{Path, PathBuf};

use sukima_core::{BookId, Error, Result};

/// The extensions a cover may have, in the order a lookup tries them.
const EXTENSIONS: [&str; 6] = ["jpg", "png", "webp", "gif", "avif", "bmp"];

/// The covers of a library, in one directory.
#[derive(Debug, Clone)]
pub struct CoverCache {
    directory: PathBuf,
}

impl CoverCache {
    /// Covers in `directory`. The directory is made when a cover is stored.
    pub fn new(directory: impl Into<PathBuf>) -> Self {
        Self {
            directory: directory.into(),
        }
    }

    /// Where the covers are kept.
    pub fn directory(&self) -> &Path {
        &self.directory
    }

    /// The extension a cover of `media_type` is stored with.
    pub fn extension(media_type: &str) -> &'static str {
        match media_type.trim().to_ascii_lowercase().as_str() {
            "image/png" => "png",
            "image/webp" => "webp",
            "image/gif" => "gif",
            "image/avif" => "avif",
            "image/bmp" => "bmp",
            _ => "jpg",
        }
    }

    /// Stores `bytes` as `id`'s cover and answers the file's path. A cover
    /// the book had is replaced, whatever its format.
    pub fn store(&self, id: &BookId, media_type: &str, bytes: &[u8]) -> Result<PathBuf> {
        std::fs::create_dir_all(&self.directory)?;
        let extension = Self::extension(media_type);
        let name = name(id);
        let path = self.directory.join(format!("{name}.{extension}"));
        let temporary = self.directory.join(format!("{name}.{extension}.tmp"));
        std::fs::write(&temporary, bytes)?;
        std::fs::rename(&temporary, &path)?;

        // An import may give the same book a cover in another format; the
        // old file would be found first by a lookup in extension order.
        for other in EXTENSIONS {
            if other == extension {
                continue;
            }
            let stale = self.directory.join(format!("{name}.{other}"));
            if stale.exists() {
                std::fs::remove_file(&stale).map_err(|error| {
                    Error::Io(std::io::Error::new(
                        error.kind(),
                        format!("{}: {error}", stale.display()),
                    ))
                })?;
            }
        }
        Ok(path)
    }

    /// The cover `id` has, when it has one.
    pub fn find(&self, id: &BookId) -> Option<PathBuf> {
        let name = name(id);
        EXTENSIONS
            .iter()
            .map(|extension| self.directory.join(format!("{name}.{extension}")))
            .find(|path| path.is_file())
    }

    /// Removes `id`'s cover, when it has one.
    pub fn remove(&self, id: &BookId) {
        let name = name(id);
        for extension in EXTENSIONS {
            let path = self.directory.join(format!("{name}.{extension}"));
            if let Err(error) = std::fs::remove_file(&path)
                && error.kind() != std::io::ErrorKind::NotFound
            {
                log::warn!("covers: {}: {error}", path.display());
            }
        }
    }
}

/// The file name a book's cover is stored under: the book's id hashed.
///
/// An id is a path or a URL and cannot be a file name. FNV-1a 64 is small,
/// stable across runs and Rust versions, and two of a shelf's books
/// colliding is not worth a bigger name.
fn name(id: &BookId) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in id.as_str().as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stored_cover_is_found_with_its_bytes() {
        let directory = tempfile::tempdir().unwrap();
        let covers = CoverCache::new(directory.path().join("covers"));
        let id = BookId::new("local:/books/a.epub");

        let path = covers.store(&id, "image/jpeg", b"jpeg bytes").unwrap();

        assert_eq!(path.extension().unwrap(), "jpg");
        assert_eq!(std::fs::read(&path).unwrap(), b"jpeg bytes");
        assert_eq!(covers.find(&id), Some(path));
    }

    #[test]
    fn a_book_without_a_cover_has_none() {
        let directory = tempfile::tempdir().unwrap();
        let covers = CoverCache::new(directory.path());
        assert!(covers.find(&BookId::new("local:/books/a.epub")).is_none());
    }

    #[test]
    fn a_new_cover_replaces_one_of_another_format() {
        let directory = tempfile::tempdir().unwrap();
        let covers = CoverCache::new(directory.path());
        let id = BookId::new("a");
        let old = covers.store(&id, "image/png", b"png").unwrap();
        let new = covers.store(&id, "image/webp", b"webp").unwrap();

        assert_eq!(new.extension().unwrap(), "webp");
        assert!(!old.exists(), "the old cover is gone");
        assert_eq!(covers.find(&id), Some(new));
    }

    #[test]
    fn removing_drops_the_cover() {
        let directory = tempfile::tempdir().unwrap();
        let covers = CoverCache::new(directory.path());
        let id = BookId::new("a");
        covers.store(&id, "image/jpeg", b"bytes").unwrap();
        covers.remove(&id);
        assert!(covers.find(&id).is_none());
        covers.remove(&id);
    }

    #[test]
    fn different_books_keep_different_files() {
        let directory = tempfile::tempdir().unwrap();
        let covers = CoverCache::new(directory.path());
        let a = covers.store(&BookId::new("a"), "image/jpeg", b"a").unwrap();
        let b = covers.store(&BookId::new("b"), "image/jpeg", b"b").unwrap();
        assert_ne!(a, b);
        assert_eq!(std::fs::read(a).unwrap(), b"a");
        assert_eq!(std::fs::read(b).unwrap(), b"b");
    }

    #[test]
    fn media_types_map_to_extensions() {
        assert_eq!(CoverCache::extension("image/jpeg"), "jpg");
        assert_eq!(CoverCache::extension("image/png"), "png");
        assert_eq!(CoverCache::extension("IMAGE/WEBP"), "webp");
        assert_eq!(CoverCache::extension("something else"), "jpg");
    }
}
