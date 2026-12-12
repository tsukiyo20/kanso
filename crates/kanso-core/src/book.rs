//! What a book is and where it came from.

use std::fmt;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// A stable identifier for a book in the library.
///
/// The importer chooses it: a local book is keyed by its absolute path and a
/// remote book by its source + remote identifier, so importing the same entry
/// twice updates one record instead of adding a duplicate.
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
    /// A 7z comic book archive of images.
    Cb7,
    /// A RAR comic book archive of images (desktop external CLI).
    Cbr,
    /// A PDF document rendered page-by-page.
    Pdf,
    /// A local directory of comic images (one chapter per subdirectory).
    Folder,
    /// A book read from an online source, without a file of its own.
    Web,
}

impl BookFormat {
    /// Every format Kanso imports from a file.
    pub const ALL: [Self; 6] = [
        Self::Text,
        Self::Epub,
        Self::Cbz,
        Self::Cb7,
        Self::Cbr,
        Self::Pdf,
    ];

    /// The file extension books of this format use.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Text => "txt",
            Self::Epub => "epub",
            Self::Cbz => "cbz",
            Self::Cb7 => "cb7",
            Self::Cbr => "cbr",
            Self::Pdf => "pdf",
            Self::Folder => "",
            Self::Web => "htm",
        }
    }

    /// What the format holds.
    pub fn media(self) -> MediaKind {
        match self {
            Self::Text | Self::Epub | Self::Web => MediaKind::Text,
            Self::Cbz | Self::Cb7 | Self::Cbr | Self::Pdf | Self::Folder => MediaKind::Comic,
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
            "cb7" | "7z" => Some(Self::Cb7),
            "cbr" => Some(Self::Cbr),
            "pdf" => Some(Self::Pdf),
            _ => None,
        }
    }

    /// A name for the format in the interface.
    pub fn label(self) -> &'static str {
        match self {
            Self::Text => "TXT",
            Self::Epub => "EPUB",
            Self::Cbz => "CBZ",
            Self::Cb7 => "CB7",
            Self::Cbr => "CBR",
            Self::Pdf => "PDF",
            Self::Folder => "DIR",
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
    /// A file on disk (imported directly or downloaded from an OPDS catalog).
    Local {
        /// The absolute path the book was imported from.
        path: PathBuf,
    },
    /// A book streamed chapter-by-chapter from an external source (or cached
    /// locally from an earlier source).
    #[serde(alias = "wenku8")]
    Remote {
        /// Identifier of the configured external source (empty for legacy
        /// offline-cached entries).
        #[serde(default)]
        provider: String,
        /// Stable book identifier within that source.
        #[serde(alias = "id", deserialize_with = "deserialize_remote_id")]
        remote_id: String,
        /// Optional canonical book detail URL for refreshing its catalog.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        url: Option<String>,
    },
}

fn deserialize_remote_id<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum IdValue {
        Text(String),
        Number(u64),
    }
    match IdValue::deserialize(deserializer)? {
        IdValue::Text(s) => Ok(s),
        IdValue::Number(n) => Ok(n.to_string()),
    }
}

impl BookSource {
    /// The local path, when the book is a file.
    pub fn path(&self) -> Option<&PathBuf> {
        match self {
            Self::Local { path } => Some(path),
            Self::Remote { .. } => None,
        }
    }

    /// Whether this book comes from a remote streaming source rather than a
    /// local file.
    pub fn is_remote(&self) -> bool {
        matches!(self, Self::Remote { .. })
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
    /// Optional series name for grouping multi-volume novels or manga.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub series: Option<String>,
    /// Optional 1-based volume number within [`Self::series`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub series_index: Option<u32>,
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
    /// Total fixed-layout image pages, zero for prose or unknown.
    #[serde(default)]
    pub page_count: u32,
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
            series: None,
            series_index: None,
            language: None,
            format,
            source,
            cover: None,
            chapter_count: 0,
            character_count: 0,
            page_count: 0,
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

    /// Sets the series name and optional 1-based volume number.
    #[must_use]
    pub fn with_series(mut self, series: impl Into<String>, index: Option<u32>) -> Self {
        let series = series.into();
        let trimmed = series.trim();
        if trimmed.is_empty() {
            self.series = None;
            self.series_index = None;
        } else {
            self.series = Some(trimmed.to_owned());
            self.series_index = index.filter(|&n| n > 0);
        }
        self
    }

    /// Formats the series badge, e.g. `"Monogatari · #1"` or `"Monogatari"`.
    pub fn series_label(&self) -> Option<String> {
        let series = self
            .series
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())?;
        Some(match self.series_index {
            Some(index) => format!("{series} · #{index}"),
            None => series.to_owned(),
        })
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
