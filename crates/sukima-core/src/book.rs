//! What a book is and where it came from.

use std::fmt;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// A stable identifier for a book in the library.
///
/// The importer chooses it: a local book is keyed by its absolute path, a
/// Wenku8 book by its numeric id, so importing the same file twice updates
/// one entry instead of adding a second.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct BookId(String);

impl BookId {
    /// An id from anything that is a stable name.
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// The id as it is stored.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for BookId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<&str> for BookId {
    fn from(id: &str) -> Self {
        Self(id.to_owned())
    }
}

impl From<String> for BookId {
    fn from(id: String) -> Self {
        Self(id)
    }
}

/// The file format a local book was imported from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BookFormat {
    /// Plain text, chapters found by their headings.
    #[default]
    Text,
    /// An EPUB package: text in chapters.
    Epub,
    /// A comic book archive of images, one directory per chapter.
    Cbz,
    /// A book read from an online source, without a file of its own.
    Web,
}

impl BookFormat {
    /// Every format Sukima imports from a file.
    pub const ALL: [Self; 3] = [Self::Text, Self::Epub, Self::Cbz];

    /// The file extension books of this format use.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Text => "txt",
            Self::Epub => "epub",
            Self::Cbz => "cbz",
            Self::Web => "htm",
        }
    }

    /// What the format holds.
    pub fn media(self) -> MediaKind {
        match self {
            Self::Text | Self::Epub | Self::Web => MediaKind::Text,
            Self::Cbz => MediaKind::Comic,
        }
    }

    /// The format for a file extension, with or without its leading dot and
    /// in any case. `.epub` and `.epub3` both give [`Self::Epub`]; a `.zip`
    /// may hold either an EPUB or a comic, so it is not guessed here.
    pub fn from_extension(extension: &str) -> Option<Self> {
        let extension = extension.trim_start_matches('.').to_ascii_lowercase();
        match extension.as_str() {
            "txt" | "text" => Some(Self::Text),
            "epub" | "epub3" => Some(Self::Epub),
            "cbz" => Some(Self::Cbz),
            _ => None,
        }
    }

    /// A name for the format in the interface.
    pub fn label(self) -> &'static str {
        match self {
            Self::Text => "TXT",
            Self::Epub => "EPUB",
            Self::Cbz => "CBZ",
            Self::Web => "WEB",
        }
    }
}

/// Whether a book is read as text or looked at as images.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MediaKind {
    /// Running text, laid out and paginated by the reader.
    Text,
    /// Comic pages, shown one or two at a time.
    Comic,
}

/// Where a book's content lives.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BookSource {
    /// A file on disk.
    Local {
        /// The absolute path the book was imported from.
        path: PathBuf,
    },
    /// A book on Wenku8, read through its numeric id.
    Wenku8 {
        /// The id in `https://www.wenku8.net/book/<id>.htm`.
        id: u32,
    },
}

impl BookSource {
    /// The local path, when the book is a file.
    pub fn path(&self) -> Option<&PathBuf> {
        match self {
            Self::Local { path } => Some(path),
            Self::Wenku8 { .. } => None,
        }
    }
}

/// A book in the library.
///
/// This is the metadata the shelf shows; the chapters themselves are read
/// when the book is opened, so a library of thousands of books stays small.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Book {
    /// The stable id, see [`BookId`].
    pub id: BookId,
    /// The title as the importer found it.
    pub title: String,
    /// The author, when the file or source names one.
    pub author: Option<String>,
    /// The book's language as a BCP 47 tag (`zh`, `ja`, `en`), when the
    /// importer knows it. The reader picks fonts and line-breaking rules
    /// from it.
    pub language: Option<String>,
    /// The format the book was imported from.
    pub format: BookFormat,
    /// Where the content is.
    pub source: BookSource,
    /// A cover image on disk, when one was extracted.
    pub cover: Option<PathBuf>,
    /// How many chapters the book has, when the importer counted them.
    pub chapter_count: usize,
    /// How many characters of text the book has, for the shelf's weight.
    pub character_count: u64,
    /// When the book entered the library, in Unix milliseconds.
    pub added_at: i64,
    /// When the book was last opened, in Unix milliseconds.
    pub last_opened_at: Option<i64>,
}

impl Book {
    /// A book with the required fields and nothing else.
    pub fn new(
        id: impl Into<BookId>,
        title: impl Into<String>,
        format: BookFormat,
        source: BookSource,
        added_at: i64,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            author: None,
            language: None,
            format,
            source,
            cover: None,
            chapter_count: 0,
            character_count: 0,
            added_at,
            last_opened_at: None,
        }
    }

    /// Sets the author.
    #[must_use]
    pub fn with_author(mut self, author: impl Into<String>) -> Self {
        let author = author.into();
        self.author = (!author.trim().is_empty()).then_some(author);
        self
    }

    /// Sets the language tag.
    #[must_use]
    pub fn with_language(mut self, language: impl Into<String>) -> Self {
        let language = language.into();
        self.language = (!language.trim().is_empty()).then_some(language);
        self
    }

    /// Sets the cover path.
    #[must_use]
    pub fn with_cover(mut self, cover: impl Into<PathBuf>) -> Self {
        self.cover = Some(cover.into());
        self
    }

    /// Records that the book was opened at `now` (Unix milliseconds).
    pub fn touch(&mut self, now: i64) {
        self.last_opened_at = Some(now);
    }

    /// What the shelf shows under the title: the author, or the format.
    pub fn byline(&self) -> &str {
        self.author
            .as_deref()
            .unwrap_or_else(|| self.format.label())
    }
}
