//! Reading books from files.
//!
//! One entry point, [`import`], turns a file into an [`ImportedBook`]: the
//! metadata the shelf shows and the chapters the reader lays out. Each
//! format lives in its own module, and all of them answer the same types, so
//! the reader never asks what it is reading.
//!
//! Comic pages stay in their archive: [`ChapterBody::Images`] names the
//! entries, and [`page_bytes`] reads one when the reader shows it. A whole
//! volume of decoded pages would not fit in memory beside the library.

mod cbz;
mod epub;
mod natural;
mod text;
mod util;

use std::fs::File;
use std::io::Read;
use std::path::Path;

use sukima_core::{Book, BookFormat, BookId, BookSource, Error, Result};

pub(crate) use sukima_core::now_ms;

/// What one imported file held.
#[derive(Debug, Clone)]
pub struct ImportedBook {
    /// The metadata the shelf keeps.
    pub book: Book,
    /// The book's chapters, in reading order.
    pub chapters: Vec<Chapter>,
    /// The cover the file carried, when it had one.
    pub cover: Option<CoverImage>,
}

/// One chapter, either text or comic pages.
#[derive(Debug, Clone, PartialEq)]
pub struct Chapter {
    /// The chapter's heading, as the file spelled it.
    pub title: String,
    /// What the chapter holds.
    pub body: ChapterBody,
}

/// What a chapter holds.
#[derive(Debug, Clone, PartialEq)]
pub enum ChapterBody {
    /// The chapter's text, with `\n` between paragraphs.
    Text(String),
    /// The chapter's comic pages, in reading order.
    Images(Vec<ImagePage>),
}

impl ChapterBody {
    /// How many characters of text the chapter holds (zero for comics).
    pub fn character_count(&self) -> u64 {
        match self {
            Self::Text(text) => text.chars().count() as u64,
            Self::Images(_) => 0,
        }
    }
}

/// One comic page inside its archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImagePage {
    /// The archive entry's name, as [`page_bytes`] reads it.
    pub entry: String,
    /// The page's index in its chapter, counted from zero.
    pub index: usize,
}

/// A cover image as the file stored it, still encoded.
#[derive(Debug, Clone)]
pub struct CoverImage {
    /// The encoded image: PNG, JPEG, WebP, GIF or AVIF as stored.
    pub bytes: Vec<u8>,
    /// The image's media type, e.g. `image/jpeg`.
    pub media_type: String,
}

/// The format `path` holds, from its extension or, when the extension says
/// nothing, from its contents.
pub fn detect(path: &Path) -> Option<BookFormat> {
    if let Some(extension) = path.extension().and_then(|extension| extension.to_str())
        && let Some(format) = BookFormat::from_extension(extension)
    {
        return Some(format);
    }

    // `.zip` and extensionless files are told apart by what they hold.
    match path.extension().and_then(|extension| extension.to_str()) {
        None | Some("zip" | "ZIP") => sniff_zip(path),
        _ => None,
    }
}

/// Whether `path` is the archive `format` expects.
fn sniff_zip(path: &Path) -> Option<BookFormat> {
    let file = File::open(path).ok()?;
    let mut archive = zip::ZipArchive::new(file).ok()?;
    let mut has_container = false;
    let mut has_image = false;
    for index in 0..archive.len() {
        let Ok(entry) = archive.by_index(index) else {
            continue;
        };
        let name = entry
            .name()
            .map_or_else(|_| String::new(), |name| name.to_ascii_lowercase());
        if name == "meta-inf/container.xml" {
            has_container = true;
        }
        if is_image_entry(&name) {
            has_image = true;
        }
    }
    match (has_container, has_image) {
        (true, _) => Some(BookFormat::Epub),
        (false, true) => Some(BookFormat::Cbz),
        (false, false) => None,
    }
}

/// Reads the book at `path`.
///
/// The book's id is derived from its canonical path, so importing the same
/// file again replaces its library entry rather than adding another.
pub fn import(path: &Path) -> Result<ImportedBook> {
    let canonical = std::fs::canonicalize(path).map_err(|error| {
        Error::Io(std::io::Error::new(
            error.kind(),
            format!("{}: {error}", path.display()),
        ))
    })?;
    let format = detect(&canonical).ok_or_else(|| {
        Error::Unsupported(format!(
            "{} is not TXT, EPUB or CBZ",
            path.file_name().map_or_else(
                || path.display().to_string(),
                |name| name.to_string_lossy().into()
            ),
        ))
    })?;

    let now = now_ms();
    let mut imported = match format {
        BookFormat::Text => text::import(&canonical, now)?,
        BookFormat::Epub => epub::import(&canonical, now)?,
        BookFormat::Cbz => cbz::import(&canonical, now)?,
    };

    let id = BookId::new(format!("local:{}", canonical.display()));
    imported.book.id = id;
    imported.book.format = format;
    imported.book.source = BookSource::Local { path: canonical };
    imported.book.chapter_count = imported.chapters.len();
    imported.book.character_count = imported
        .chapters
        .iter()
        .map(|chapter| chapter.body.character_count())
        .sum();
    Ok(imported)
}

/// The bytes of a comic page, as [`ImagePage::entry`] names it.
pub fn page_bytes(book_path: &Path, entry: &str) -> Result<Vec<u8>> {
    let file = File::open(book_path)?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|error| Error::Corrupt(format!("{}: {error}", book_path.display())))?;
    let mut page = archive
        .by_name(entry)
        .map_err(|_| Error::Corrupt(format!("{} has no entry {entry}", book_path.display())))?;
    let mut bytes = Vec::with_capacity(usize::try_from(page.size()).unwrap_or(0));
    page.read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// The media type an image file's extension promises.
pub(crate) fn image_media_type(name: &str) -> &'static str {
    match name
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .as_deref()
    {
        Some("png") => "image/png",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("avif") => "image/avif",
        Some("bmp") => "image/bmp",
        _ => "image/jpeg",
    }
}

/// Whether an archive entry is a page image.
pub(crate) fn is_image_entry(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    if name.starts_with("__macosx/")
        || name
            .rsplit('/')
            .next()
            .is_some_and(|file| file.starts_with('.'))
    {
        return false;
    }
    [".jpg", ".jpeg", ".png", ".webp", ".gif", ".avif", ".bmp"]
        .iter()
        .any(|extension| name.ends_with(extension))
}
