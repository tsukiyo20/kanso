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

mod cb7;
mod cbr;
mod cbz;
mod epub;
mod folder;
mod natural;
mod pdf;
mod rich;
mod series;
mod text;
mod util;

pub use text::clean_copy;

use std::fs::File;
use std::io::Read;
use std::path::Path;

use kanso_core::{Book, BookFormat, BookId, BookSource, Error, Result};

pub(crate) use kanso_core::now_ms;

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

/// Inline typographic emphasis preserved from EPUB XHTML.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextStyleKind {
    /// `<b>` / `<strong>`.
    Bold,
    /// `<i>` / `<em>`.
    Italic,
    /// Nested bold + italic.
    BoldItalic,
    /// `<blockquote>`.
    Quote,
}

/// One UTF-16 range of inline rich styling inside [`ChapterBody::Text`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextStyleRun {
    /// Inclusive UTF-16 start offset.
    pub start: u32,
    /// Exclusive UTF-16 end offset.
    pub end: u32,
    /// Style to apply to this range.
    pub kind: TextStyleKind,
}

/// One clickable footnote reference inside [`ChapterBody::Text`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FootnoteRef {
    /// Inclusive UTF-16 start offset of the marker in chapter text.
    pub start: u32,
    /// Exclusive UTF-16 end offset of the marker in chapter text.
    pub end: u32,
    /// Short visible marker label (e.g. `[1]`, `※1`).
    pub label: String,
    /// Resolved plain-text body of the footnote.
    pub body: String,
}

/// One chapter, either text or comic pages.
#[derive(Debug, Clone, PartialEq)]
pub struct Chapter {
    /// The chapter's heading, as the file spelled it.
    pub title: String,
    /// What the chapter holds.
    pub body: ChapterBody,
    /// Inline illustrations embedded in this chapter (archive entry paths for
    /// EPUB). Empty for plain text and CBZ chapters.
    pub illustrations: Vec<String>,
    /// Inline rich-text style runs (UTF-16 ranges into [`ChapterBody::Text`]).
    pub styles: Vec<TextStyleRun>,
    /// Clickable footnote references resolved from EPUB XHTML.
    pub footnotes: Vec<FootnoteRef>,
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
    if path.is_dir() {
        return Some(BookFormat::Folder);
    }
    if let Some(extension) = path.extension().and_then(|extension| extension.to_str()) {
        // Many `.cbr` files in the wild are actually ZIP archives; handle those
        // natively via CBZ for zero-overhead decoding, and fall back to CBR for
        // true RAR4/RAR5 archives.
        if extension.eq_ignore_ascii_case("cbr") {
            return sniff_zip(path).or(Some(BookFormat::Cbr));
        }
        if let Some(format) = BookFormat::from_extension(extension) {
            return Some(format);
        }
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
            "{} is not TXT, EPUB, CBZ, CB7, CBR, PDF or an image folder",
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
        BookFormat::Cb7 => cb7::import(&canonical, now)?,
        BookFormat::Cbr => cbr::import(&canonical, now)?,
        BookFormat::Pdf => pdf::import(&canonical, now)?,
        BookFormat::Folder => folder::import(&canonical, now)?,
        BookFormat::Web => {
            return Err(Error::Unsupported(
                "a web book has no file to import".to_owned(),
            ));
        }
    };

    let id = BookId::new(format!("local:{}", canonical.display()));
    if imported.book.series.is_none()
        && let Some((series, index)) = series::infer(&imported.book.title)
            .or_else(|| series::infer(canonical.file_stem()?.to_str()?))
    {
        imported.book = imported.book.with_series(series, Some(index));
    }
    imported.book.id = id;
    imported.book.format = format;
    imported.book.source = BookSource::Local { path: canonical };
    imported.book.chapter_count = imported.chapters.len();
    imported.book.page_count = imported
        .chapters
        .iter()
        .filter_map(|chapter| match &chapter.body {
            ChapterBody::Images(pages) => Some(pages.len() as u32),
            ChapterBody::Text(_) => None,
        })
        .sum();
    imported.book.character_count = imported
        .chapters
        .iter()
        .map(|chapter| chapter.body.character_count())
        .sum();
    Ok(imported)
}

/// The bytes of a comic page, as [`ImagePage::entry`] names it.
pub fn page_bytes(book_path: &Path, entry: &str) -> Result<Vec<u8>> {
    if book_path.is_dir() {
        let target = safe_folder_entry(book_path, entry)?;
        return Ok(std::fs::read(&target)?);
    }
    match detect(book_path) {
        Some(BookFormat::Cb7) => return cb7::page_bytes(book_path, entry),
        Some(BookFormat::Cbr) => return cbr::page_bytes(book_path, entry),
        _ => {}
    }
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

fn safe_folder_entry(root: &Path, entry: &str) -> Result<std::path::PathBuf> {
    let rel = Path::new(entry);
    if rel.is_absolute()
        || rel
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(Error::Corrupt(format!("invalid page entry {entry}")));
    }
    Ok(root.join(rel))
}

/// A comic page decoded to pixels the reader can show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedPage {
    /// The image's width in pixels.
    pub width: u32,
    /// The image's height in pixels.
    pub height: u32,
    /// Straight (not premultiplied) 8-bit RGBA, rows top to bottom.
    pub pixels: Vec<u8>,
}

/// Reads and decodes the page [`ImagePage::entry`] names.
///
/// Decoding is slow, so the reader does it off the engine thread; the result
/// is what `ImageSrc::rgba` shows.
pub fn page_image(path: &Path, entry: &str) -> Result<DecodedPage> {
    if entry.starts_with("pdf:") {
        return pdf::render_page(path, entry);
    }
    let bytes = page_bytes(path, entry)?;
    let image = image::load_from_memory(&bytes)
        .map_err(|error| Error::Corrupt(format!("{entry}: {error}")))?;
    let rgba = image.to_rgba8();
    let (width, height) = rgba.dimensions();
    Ok(DecodedPage {
        width,
        height,
        pixels: rgba.into_raw(),
    })
}

/// Returns encoded image bytes and MIME type for a comic or PDF page, suitable
/// for sending to a local/remote Vision-Language Model.
pub fn page_encoded(path: &Path, entry: &str) -> Result<(Vec<u8>, &'static str)> {
    if entry.starts_with("pdf:") {
        let decoded = pdf::render_page(path, entry)?;
        let mut png = Vec::new();
        let encoder = image::codecs::png::PngEncoder::new(&mut png);
        image::ImageEncoder::write_image(
            encoder,
            &decoded.pixels,
            decoded.width,
            decoded.height,
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|error| Error::Corrupt(format!("{entry}: {error}")))?;
        return Ok((png, "image/png"));
    }
    let bytes = page_bytes(path, entry)?;
    let lower = entry.to_ascii_lowercase();
    let media_type = if lower.ends_with(".png") {
        "image/png"
    } else if lower.ends_with(".webp") {
        "image/webp"
    } else if lower.ends_with(".gif") {
        "image/gif"
    } else {
        "image/jpeg"
    };
    Ok((bytes, media_type))
}

/// The size of the page [`ImagePage::entry`] names, in pixels, without
/// decoding its pixels.
pub fn page_size(path: &Path, entry: &str) -> Result<(u32, u32)> {
    let bytes = page_bytes(path, entry)?;
    dimensions(&bytes, entry)
}

/// The size of an encoded image in pixels, without decoding its pixels.
pub fn image_dimensions(bytes: &[u8]) -> Result<(u32, u32)> {
    dimensions(bytes, "image")
}

/// The sizes of `entries` in pixels, reading the archive once.
pub fn page_sizes(path: &Path, entries: &[String]) -> Result<Vec<(u32, u32)>> {
    if entries.first().is_some_and(|e| e.starts_with("pdf:")) {
        return pdf::page_sizes(path, entries);
    }
    if path.is_dir() {
        let mut sizes = Vec::with_capacity(entries.len());
        for entry in entries {
            let target = safe_folder_entry(path, entry)?;
            let bytes = std::fs::read(&target)?;
            sizes.push(dimensions(&bytes, entry)?);
        }
        return Ok(sizes);
    }
    match detect(path) {
        Some(BookFormat::Cb7) => return cb7::page_sizes(path, entries),
        Some(BookFormat::Cbr) => return cbr::page_sizes(path, entries),
        _ => {}
    }
    let file = File::open(path)?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|error| Error::Corrupt(format!("{}: {error}", path.display())))?;
    let mut sizes = Vec::with_capacity(entries.len());
    for entry in entries {
        let mut page = archive
            .by_name(entry)
            .map_err(|_| Error::Corrupt(format!("{} has no entry {entry}", path.display())))?;
        let mut bytes = Vec::with_capacity(usize::try_from(page.size()).unwrap_or(0));
        page.read_to_end(&mut bytes)?;
        sizes.push(dimensions(&bytes, entry)?);
    }
    Ok(sizes)
}

/// `bytes`' image size, without decoding its pixels.
fn dimensions(bytes: &[u8], entry: &str) -> Result<(u32, u32)> {
    let reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|error| Error::Corrupt(format!("{entry}: {error}")))?;
    reader
        .into_dimensions()
        .map_err(|error| Error::Corrupt(format!("{entry}: {error}")))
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};

    /// A CBZ with two PNGs: 3×2 red, then 2×3 blue.
    fn comic() -> (tempfile::TempDir, std::path::PathBuf) {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("comic.cbz");
        let mut archive = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        for (name, size, color) in [
            ("1.png", (3u32, 2u32), [255, 0, 0, 255]),
            ("2.png", (2, 3), [0, 0, 255, 255]),
        ] {
            let image = image::RgbaImage::from_pixel(size.0, size.1, image::Rgba(color));
            let mut png = Vec::new();
            image
                .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
                .unwrap();
            archive.start_file(name, options).unwrap();
            archive.write_all(&png).unwrap();
        }
        archive.finish().unwrap();
        (directory, path)
    }

    #[test]
    fn a_page_decodes_to_rgba() {
        let (_directory, path) = comic();
        let page = page_image(&path, "1.png").unwrap();
        assert_eq!((page.width, page.height), (3, 2));
        assert_eq!(page.pixels.len(), 3 * 2 * 4);
        assert_eq!(&page.pixels[0..4], &[255, 0, 0, 255]);
    }

    #[test]
    fn a_pages_size_is_read_without_its_pixels() {
        let (_directory, path) = comic();
        assert_eq!(page_size(&path, "2.png").unwrap(), (2, 3));
        assert_eq!(
            page_sizes(&path, &["1.png".to_owned(), "2.png".to_owned()]).unwrap(),
            vec![(3, 2), (2, 3)]
        );
    }

    #[test]
    fn a_missing_page_is_an_error() {
        let (_directory, path) = comic();
        assert!(matches!(page_image(&path, "3.png"), Err(Error::Corrupt(_))));
        assert!(matches!(
            page_sizes(&path, &["3.png".to_owned()]),
            Err(Error::Corrupt(_))
        ));
    }
}
