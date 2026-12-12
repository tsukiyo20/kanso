//! Illustration files on disk, one file per image.
//!
//! A chapter of Wenku8 illustrations is several megabytes of JPEG; the
//! database keeps the URL, path and size, and the bytes stay here. The file
//! name hashes the book, chapter and image URL, so an image is stored once
//! and a changed URL is a new file.

use std::path::{Path, PathBuf};

use kanso_core::{BookId, Result};

use crate::CoverCache;

/// The illustrations of a library, in one directory.
#[derive(Debug, Clone)]
pub struct ImageCache {
    directory: PathBuf,
}

impl ImageCache {
    /// Images in `directory`. The directory is made when one is stored.
    pub fn new(directory: impl Into<PathBuf>) -> Self {
        Self {
            directory: directory.into(),
        }
    }

    /// Where the images are kept.
    pub fn directory(&self) -> &Path {
        &self.directory
    }

    /// Stores `bytes` as the image at `image_url` in `chapter_url` of
    /// `book`, and answers the file's path.
    pub fn store(
        &self,
        book: &BookId,
        chapter_url: &str,
        image_url: &str,
        media_type: &str,
        bytes: &[u8],
    ) -> Result<PathBuf> {
        std::fs::create_dir_all(&self.directory)?;
        let extension = CoverCache::extension(media_type);
        let name = name(book, chapter_url, image_url);
        let path = self.directory.join(format!("{name}.{extension}"));
        let temporary = self.directory.join(format!("{name}.{extension}.tmp"));
        std::fs::write(&temporary, bytes)?;
        std::fs::rename(&temporary, &path)?;
        Ok(path)
    }
}

/// A file name from a book, a chapter and an image URL.
fn name(book: &BookId, chapter_url: &str, image_url: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for bytes in [
        book.as_str().as_bytes(),
        chapter_url.as_bytes(),
        image_url.as_bytes(),
    ] {
        for byte in bytes {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        hash ^= 0xff;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_image_is_stored_by_its_url() {
        let directory = tempfile::tempdir().unwrap();
        let cache = ImageCache::new(directory.path().join("illustrations"));
        let book = BookId::from("remote:demo:1");
        let first = cache
            .store(
                &book,
                "https://example.test/1.htm",
                "https://pic.example/1.jpg",
                "image/jpeg",
                b"jpeg",
            )
            .unwrap();
        let second = cache
            .store(
                &book,
                "https://example.test/1.htm",
                "https://pic.example/2.jpg",
                "image/png",
                b"png",
            )
            .unwrap();
        assert_ne!(first, second);
        assert_eq!(first.extension().unwrap(), "jpg");
        assert_eq!(second.extension().unwrap(), "png");
        assert_eq!(std::fs::read(&first).unwrap(), b"jpeg");
        assert_eq!(std::fs::read(&second).unwrap(), b"png");
    }
}
