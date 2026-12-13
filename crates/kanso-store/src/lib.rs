//! The library on disk: a SQLite database.
//!
//! The library is structured data — books, where the reader stopped, and
//! later bookmarks and cached chapters — so it is kept in one SQLite file
//! beside the app's `storage.json`, not rewritten whole as JSON. Writes go
//! through [`Store`] one book or one place at a time; covers and imported
//! book files stay on disk.
//!
//! Connections are serialized behind a mutex. The app writes a few rows per
//! action, and SQLite's WAL mode lets reads proceed while a chapter is cached.

mod covers;
mod images;

mod activity;
pub use activity::ReadingStats;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use kanso_core::{
    Annotation, Book, BookFormat, BookId, BookSource, Bookmark, Error, HighlightTone, Library,
    Position, ReadingProgress, Result,
};
use rusqlite::{Connection, OptionalExtension, params};

pub use covers::CoverCache;
pub use images::ImageCache;

/// One entry of a source's catalog, before or after its text is cached.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChapterEntry {
    /// The chapter's heading.
    pub title: String,
    /// The chapter's address at the source.
    pub url: String,
}

/// A catalog entry as the cache has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedChapter {
    /// The chapter's heading.
    pub title: String,
    /// The chapter's address at the source.
    pub url: String,
    /// Its place in the catalog, counted from zero.
    pub position: usize,
    /// Whether its text is in the cache.
    pub cached: bool,
    /// When its text was cached, in Unix milliseconds.
    pub fetched_at: Option<i64>,
}

/// A fetched illustration file to record in the cache.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageFile<'a> {
    /// Its place in the chapter, counted from zero.
    pub position: usize,
    /// Its file on disk.
    pub file: &'a Path,
    /// Its width in pixels.
    pub width: u32,
    /// Its height in pixels.
    pub height: u32,
}

/// One illustration of a cached chapter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedImage {
    /// Its place in the chapter, counted from zero.
    pub position: usize,
    /// Its address at the source.
    pub url: String,
    /// The cached file, once it has been fetched.
    pub file: Option<PathBuf>,
    /// Its width in pixels, once known.
    pub width: u32,
    /// Its height in pixels, once known.
    pub height: u32,
}

/// A remote book's cached catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedCatalog {
    /// The page the catalog was read from.
    pub catalog_url: String,
    /// When the catalog was last checked, in Unix milliseconds.
    pub checked_at: i64,
    /// Its chapters, in reading order.
    pub chapters: Vec<CachedChapter>,
}

impl CachedCatalog {
    /// How many chapters have their text cached.
    pub fn cached_count(&self) -> usize {
        self.chapters
            .iter()
            .filter(|chapter| chapter.cached)
            .count()
    }
}

/// The schema version, kept in SQLite's `user_version`.
const SCHEMA_VERSION: i64 = 10;

/// The tables. Everything is created idempotently; a later version adds its
/// migrations beside this one.
const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS books (
    id TEXT PRIMARY KEY NOT NULL,
    title TEXT NOT NULL,
    author TEXT,
    language TEXT,
    format TEXT NOT NULL,
    source TEXT NOT NULL,
    cover TEXT,
    chapter_count INTEGER NOT NULL DEFAULT 0,
    character_count INTEGER NOT NULL DEFAULT 0,
    added_at INTEGER NOT NULL,
    last_opened_at INTEGER,
    series TEXT,
    series_index INTEGER
);

CREATE TABLE IF NOT EXISTS reading_days (
    book_id TEXT NOT NULL REFERENCES books(id) ON DELETE CASCADE,
    day TEXT NOT NULL,active_ms INTEGER NOT NULL,sessions INTEGER NOT NULL,finished INTEGER NOT NULL,
    PRIMARY KEY (book_id,day)
);

CREATE TABLE IF NOT EXISTS progress (
    book_id TEXT PRIMARY KEY NOT NULL REFERENCES books(id) ON DELETE CASCADE,
    chapter INTEGER NOT NULL,
    position TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS reading_previews (
    book_id TEXT PRIMARY KEY NOT NULL REFERENCES progress(book_id) ON DELETE CASCADE,
    updated_at INTEGER NOT NULL,
    fraction REAL NOT NULL,
    excerpt TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS remote_catalogs (
    book_id TEXT PRIMARY KEY NOT NULL REFERENCES books(id) ON DELETE CASCADE,
    catalog_url TEXT NOT NULL,
    checked_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS remote_chapters (
    book_id TEXT NOT NULL REFERENCES remote_catalogs(book_id) ON DELETE CASCADE,
    url TEXT NOT NULL,
    position INTEGER NOT NULL,
    title TEXT NOT NULL,
    body TEXT,
    fetched_at INTEGER,
    PRIMARY KEY (book_id, url)
);

CREATE TABLE IF NOT EXISTS settings (
    key TEXT PRIMARY KEY NOT NULL,
    value TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS remote_images (
    book_id TEXT NOT NULL,
    chapter_url TEXT NOT NULL,
    position INTEGER NOT NULL,
    url TEXT NOT NULL,
    file TEXT,
    width INTEGER NOT NULL DEFAULT 0,
    height INTEGER NOT NULL DEFAULT 0,
    fetched_at INTEGER,
    PRIMARY KEY (book_id, chapter_url, position),
    FOREIGN KEY (book_id, chapter_url)
        REFERENCES remote_chapters(book_id, url) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS bookmarks (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    book_id TEXT NOT NULL REFERENCES books(id) ON DELETE CASCADE,
    chapter INTEGER NOT NULL,
    position TEXT NOT NULL,
    label TEXT NOT NULL DEFAULT '',
    created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS annotations (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    book_id TEXT NOT NULL REFERENCES books(id) ON DELETE CASCADE,
    chapter INTEGER NOT NULL,
    offset INTEGER NOT NULL,
    end_offset INTEGER NOT NULL DEFAULT 0,
    quote TEXT NOT NULL,
    note TEXT NOT NULL DEFAULT '',
    color TEXT NOT NULL DEFAULT 'yellow',
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS ai_translations (
    book_id TEXT NOT NULL REFERENCES books(id) ON DELETE CASCADE,
    chapter INTEGER NOT NULL,
    kind TEXT NOT NULL,
    target_lang TEXT NOT NULL,
    model TEXT NOT NULL,
    content TEXT NOT NULL,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (book_id, chapter, kind, target_lang)
);

CREATE TABLE IF NOT EXISTS book_glossary (
    book_id TEXT NOT NULL REFERENCES books(id) ON DELETE CASCADE,
    source_term TEXT NOT NULL,
    target_term TEXT NOT NULL,
    PRIMARY KEY (book_id, source_term)
);

CREATE INDEX IF NOT EXISTS books_last_opened ON books(last_opened_at DESC);
CREATE INDEX IF NOT EXISTS progress_updated ON progress(updated_at DESC);
CREATE INDEX IF NOT EXISTS remote_chapters_order ON remote_chapters(book_id, position);
CREATE INDEX IF NOT EXISTS remote_images_order ON remote_images(book_id, chapter_url, position);
CREATE INDEX IF NOT EXISTS bookmarks_book ON bookmarks(book_id, chapter, created_at DESC);
CREATE INDEX IF NOT EXISTS annotations_book ON annotations(book_id, chapter, offset);
"#;

/// The library database at a path.
pub struct Store {
    connection: Mutex<Connection>,
}

impl Store {
    /// Opens (or creates) the database at `path`.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        Self::from_connection(Connection::open(path).map_err(database)?)
    }

    /// A database in memory, for tests.
    pub fn open_in_memory() -> Result<Self> {
        Self::from_connection(Connection::open_in_memory().map_err(database)?)
    }

    fn from_connection(connection: Connection) -> Result<Self> {
        connection
            .busy_timeout(Duration::from_secs(5))
            .map_err(database)?;
        connection
            .execute_batch("PRAGMA foreign_keys = ON; PRAGMA synchronous = NORMAL;")
            .map_err(database)?;
        // WAL is persistent; an in-memory database answers "memory".
        let _: String = connection
            .query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))
            .map_err(database)?;

        // A failed upgrade must leave the previous layout and version together.
        let migration = connection.unchecked_transaction().map_err(database)?;
        let version: i64 = connection
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .map_err(database)?;
        if version > SCHEMA_VERSION {
            return Err(Error::Corrupt(format!(
                "library database version {version} is newer than this Kanso ({SCHEMA_VERSION})"
            )));
        }
        connection.execute_batch(SCHEMA).map_err(database)?;
        if version < 3 {
            // Before illustrations were cached, an image chapter was stored
            // as an empty body; make it fetchable again now that it has
            // images to read.
            connection
                .execute(
                    "UPDATE remote_chapters SET body = NULL, fetched_at = NULL WHERE body = ''",
                    [],
                )
                .map_err(database)?;
        }
        if version < 6 {
            ensure_column(&connection, "books", "series", "TEXT")?;
            ensure_column(&connection, "books", "series_index", "INTEGER")?;
        }
        if version < 7 {
            ensure_column(
                &connection,
                "annotations",
                "end_offset",
                "INTEGER NOT NULL DEFAULT 0",
            )?;
        }
        if version < 9 {
            ensure_column(
                &connection,
                "progress",
                "finished",
                "INTEGER NOT NULL DEFAULT 0",
            )?;
        }
        if version < 10 {
            ensure_column(
                &connection,
                "books",
                "page_count",
                "INTEGER NOT NULL DEFAULT 0",
            )?;
        }
        if version < SCHEMA_VERSION {
            connection
                .pragma_update(None, "user_version", SCHEMA_VERSION)
                .map_err(database)?;
        }

        migration.commit().map_err(database)?;
        Ok(Self {
            connection: Mutex::new(connection),
        })
    }

    /// Reads every book and the reader's place in it.
    pub fn load(&self) -> Result<Library> {
        let connection = self.connection()?;
        let mut library = Library::new();
        {
            let mut statement = connection
                .prepare(
                    "SELECT id, title, author, language, format, source, cover,
                            chapter_count, character_count, added_at, last_opened_at,
                            series, series_index,page_count
                     FROM books",
                )
                .map_err(database)?;
            let mut rows = statement.query([]).map_err(database)?;
            while let Some(row) = rows.next().map_err(database)? {
                library.upsert(read_book(row)?);
            }
        }
        {
            let mut statement = connection
                .prepare("SELECT book_id, chapter, position, updated_at, finished FROM progress")
                .map_err(database)?;
            let mut rows = statement.query([]).map_err(database)?;
            while let Some(row) = rows.next().map_err(database)? {
                let id = BookId::from(row.get::<_, String>(0).map_err(database)?);
                let chapter = row.get::<_, i64>(1).map_err(database)?;
                let position = row.get::<_, String>(2).map_err(database)?;
                let updated_at = row.get::<_, i64>(3).map_err(database)?;
                let position: Position = serde_json::from_str(&position).map_err(json)?;
                library.set_progress(
                    &id,
                    ReadingProgress {
                        finished: row.get(4).map_err(database)?,
                        chapter: usize::try_from(chapter).unwrap_or(0),
                        position,
                        updated_at,
                    },
                );
            }
        }
        Ok(library)
    }

    /// Adds `book`, or replaces the book with its id. The reader's progress
    /// is kept, as an import of the same book should not lose it.
    pub fn upsert_book(&self, book: &Book) -> Result<()> {
        let connection = self.connection()?;
        let format = serde_json::to_string(&book.format).map_err(json)?;
        let source = serde_json::to_string(&book.source).map_err(json)?;
        let cover = book.cover.as_ref().map(|path| path.to_string_lossy());
        connection
            .execute(
                "INSERT INTO books (id, title, author, language, format, source, cover,
                                    chapter_count, character_count, added_at, last_opened_at,
                                    series, series_index,page_count)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
                 ON CONFLICT(id) DO UPDATE SET
                     title = excluded.title,
                     author = excluded.author,
                     language = excluded.language,
                     format = excluded.format,
                     source = excluded.source,
                     cover = excluded.cover,
                     chapter_count = excluded.chapter_count,
                     character_count = excluded.character_count,
                     added_at = excluded.added_at,
                     last_opened_at = excluded.last_opened_at,
                     series = excluded.series,
                     series_index = excluded.series_index,page_count=excluded.page_count",
                params![
                    book.id.as_str(),
                    book.title.as_str(),
                    book.author.as_deref(),
                    book.language.as_deref(),
                    format,
                    source,
                    cover.as_deref(),
                    i64::try_from(book.chapter_count).unwrap_or(i64::MAX),
                    i64::try_from(book.character_count).unwrap_or(i64::MAX),
                    book.added_at,
                    book.last_opened_at,
                    book.series.as_deref(),
                    book.series_index.map(i64::from),
                    book.page_count,
                ],
            )
            .map_err(database)?;
        Ok(())
    }

    /// Records where the reader is in `id`.
    pub fn set_progress(&self, id: &BookId, progress: ReadingProgress) -> Result<()> {
        let connection = self.connection()?;
        let position = serde_json::to_string(&progress.position).map_err(json)?;
        connection
            .execute(
                "INSERT INTO progress (book_id, chapter, position, updated_at,finished)
                 VALUES (?1, ?2, ?3, ?4,?5)
                 ON CONFLICT(book_id) DO UPDATE SET
                     chapter = excluded.chapter,
                     position = excluded.position, finished=excluded.finished,
                     updated_at = excluded.updated_at",
                params![
                    id.as_str(),
                    i64::try_from(progress.chapter).unwrap_or(i64::MAX),
                    position,
                    progress.updated_at,
                    progress.finished,
                ],
            )
            .map_err(database)?;
        Ok(())
    }

    /// A short local preview tied to exactly one revision of a saved place.
    pub fn set_preview(&self, id: &BookId, at: i64, fraction: f32, excerpt: &str) -> Result<()> {
        self.connection()?.execute("INSERT OR REPLACE INTO reading_previews
            SELECT book_id, updated_at, ?3, substr(?4,1,80) FROM progress WHERE book_id=?1 AND updated_at=?2",
            params![id.as_str(),at,fraction,excerpt]).map_err(database)?;
        Ok(())
    }

    pub fn preview(&self, id: &BookId) -> Result<Option<(f32, String)>> {
        self.connection()?.query_row("SELECT fraction,excerpt FROM reading_previews JOIN progress USING(book_id,updated_at) WHERE book_id=?1",
        [id.as_str()],|r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(database)
    }

    /// Clears the reader's saved place for `id`, leaving the book on the shelf.
    pub fn clear_progress(&self, id: &BookId) -> Result<()> {
        let connection = self.connection()?;
        connection
            .execute("DELETE FROM progress WHERE book_id = ?1", [id.as_str()])
            .map_err(database)?;
        Ok(())
    }

    /// Reads a remote book's cached catalog, when it has one.
    ///
    /// Chapter text is not loaded; [`Self::cached_chapter`] reads the one
    /// chapter a reader asks for.
    pub fn cached_catalog(&self, id: &BookId) -> Result<Option<CachedCatalog>> {
        let connection = self.connection()?;
        let catalog: Option<(String, i64)> = connection
            .query_row(
                "SELECT catalog_url, checked_at FROM remote_catalogs WHERE book_id = ?1",
                [id.as_str()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(database)?;
        let Some((catalog_url, checked_at)) = catalog else {
            return Ok(None);
        };

        let mut statement = connection
            .prepare(
                "SELECT url, position, title, body IS NOT NULL, fetched_at
                 FROM remote_chapters WHERE book_id = ?1 ORDER BY position, url",
            )
            .map_err(database)?;
        let mut rows = statement.query([id.as_str()]).map_err(database)?;
        let mut chapters = Vec::new();
        while let Some(row) = rows.next().map_err(database)? {
            let url = row.get::<_, String>(0).map_err(database)?;
            let position = row.get::<_, i64>(1).map_err(database)?;
            let title = row.get::<_, String>(2).map_err(database)?;
            let cached = row.get::<_, i64>(3).map_err(database)? != 0;
            let fetched_at = row.get::<_, Option<i64>>(4).map_err(database)?;
            chapters.push(CachedChapter {
                title,
                url,
                position: usize::try_from(position).unwrap_or(0),
                cached,
                fetched_at,
            });
        }
        Ok(Some(CachedCatalog {
            catalog_url,
            checked_at,
            chapters,
        }))
    }

    /// Replaces a remote book's catalog, keeping cached text for chapters
    /// whose URL is still there.
    pub fn save_catalog(
        &self,
        id: &BookId,
        catalog_url: &str,
        chapters: &[ChapterEntry],
        checked_at: i64,
    ) -> Result<()> {
        let mut connection = self.connection()?;
        let transaction = connection.transaction().map_err(database)?;
        transaction
            .execute(
                "INSERT INTO remote_catalogs (book_id, catalog_url, checked_at)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(book_id) DO UPDATE SET
                     catalog_url = excluded.catalog_url,
                     checked_at = excluded.checked_at",
                params![id.as_str(), catalog_url, checked_at],
            )
            .map_err(database)?;

        for (position, chapter) in chapters.iter().enumerate() {
            transaction
                .execute(
                    "INSERT INTO remote_chapters
                        (book_id, url, position, title, body, fetched_at)
                     VALUES (?1, ?2, ?3, ?4, NULL, NULL)
                     ON CONFLICT(book_id, url) DO UPDATE SET
                         position = excluded.position,
                         title = excluded.title",
                    params![
                        id.as_str(),
                        chapter.url.as_str(),
                        i64::try_from(position).unwrap_or(i64::MAX),
                        chapter.title.as_str(),
                    ],
                )
                .map_err(database)?;
        }

        // A chapter the site no longer lists goes, with its text; the rest
        // keep theirs because the upsert above only touched title and order.
        let current: HashSet<&str> = chapters
            .iter()
            .map(|chapter| chapter.url.as_str())
            .collect();
        let stale: Vec<String> = {
            let mut statement = transaction
                .prepare("SELECT url FROM remote_chapters WHERE book_id = ?1")
                .map_err(database)?;
            let mut rows = statement.query([id.as_str()]).map_err(database)?;
            let mut stale = Vec::new();
            while let Some(row) = rows.next().map_err(database)? {
                let url: String = row.get(0).map_err(database)?;
                if !current.contains(url.as_str()) {
                    stale.push(url);
                }
            }
            stale
        };
        for url in stale {
            transaction
                .execute(
                    "DELETE FROM remote_chapters WHERE book_id = ?1 AND url = ?2",
                    params![id.as_str(), url],
                )
                .map_err(database)?;
        }

        transaction.commit().map_err(database)?;
        Ok(())
    }

    /// The cached text of one chapter, when it has been fetched.
    pub fn cached_chapter(&self, id: &BookId, url: &str) -> Result<Option<String>> {
        let connection = self.connection()?;
        connection
            .query_row(
                "SELECT body FROM remote_chapters WHERE book_id = ?1 AND url = ?2",
                params![id.as_str(), url],
                |row| row.get(0),
            )
            .optional()
            .map(Option::flatten)
            .map_err(database)
    }

    /// Stores one chapter's text. The catalog entry must already exist.
    pub fn save_chapter(
        &self,
        id: &BookId,
        chapter: &ChapterEntry,
        position: usize,
        body: &str,
        fetched_at: i64,
    ) -> Result<()> {
        let connection = self.connection()?;
        connection
            .execute(
                "INSERT INTO remote_chapters
                    (book_id, url, position, title, body, fetched_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT(book_id, url) DO UPDATE SET
                     position = excluded.position,
                     title = excluded.title,
                     body = excluded.body,
                     fetched_at = excluded.fetched_at",
                params![
                    id.as_str(),
                    chapter.url.as_str(),
                    i64::try_from(position).unwrap_or(i64::MAX),
                    chapter.title.as_str(),
                    body,
                    fetched_at,
                ],
            )
            .map_err(database)?;
        Ok(())
    }

    /// Records a chapter's illustration URLs, keeping files for images whose
    /// URL is still there.
    pub fn save_chapter_images(
        &self,
        id: &BookId,
        chapter_url: &str,
        urls: &[String],
    ) -> Result<()> {
        let mut connection = self.connection()?;
        let transaction = connection.transaction().map_err(database)?;
        for (position, url) in urls.iter().enumerate() {
            transaction
                .execute(
                    "INSERT INTO remote_images
                        (book_id, chapter_url, position, url, file, width, height, fetched_at)
                     VALUES (?1, ?2, ?3, ?4, NULL, 0, 0, NULL)
                     ON CONFLICT(book_id, chapter_url, position) DO UPDATE SET
                         url = excluded.url,
                         file = CASE WHEN remote_images.url = excluded.url
                                     THEN remote_images.file ELSE NULL END,
                         width = CASE WHEN remote_images.url = excluded.url
                                      THEN remote_images.width ELSE 0 END,
                         height = CASE WHEN remote_images.url = excluded.url
                                       THEN remote_images.height ELSE 0 END,
                         fetched_at = CASE WHEN remote_images.url = excluded.url
                                           THEN remote_images.fetched_at ELSE NULL END",
                    params![
                        id.as_str(),
                        chapter_url,
                        i64::try_from(position).unwrap_or(i64::MAX),
                        url.as_str(),
                    ],
                )
                .map_err(database)?;
        }

        let current: HashSet<&str> = urls.iter().map(String::as_str).collect();
        let stale: Vec<(i64, String)> = {
            let mut statement = transaction
                .prepare(
                    "SELECT position, url FROM remote_images
                     WHERE book_id = ?1 AND chapter_url = ?2",
                )
                .map_err(database)?;
            let mut rows = statement
                .query(params![id.as_str(), chapter_url])
                .map_err(database)?;
            let mut stale = Vec::new();
            while let Some(row) = rows.next().map_err(database)? {
                let position: i64 = row.get(0).map_err(database)?;
                let url: String = row.get(1).map_err(database)?;
                if !current.contains(url.as_str()) {
                    stale.push((position, url));
                }
            }
            stale
        };
        for (position, url) in stale {
            transaction
                .execute(
                    "DELETE FROM remote_images
                     WHERE book_id = ?1 AND chapter_url = ?2 AND position = ?3 AND url = ?4",
                    params![id.as_str(), chapter_url, position, url],
                )
                .map_err(database)?;
        }
        transaction.commit().map_err(database)?;
        Ok(())
    }

    /// The illustrations a chapter has, with their cached files when
    /// fetched.
    pub fn cached_chapter_images(
        &self,
        id: &BookId,
        chapter_url: &str,
    ) -> Result<Vec<CachedImage>> {
        let connection = self.connection()?;
        let mut statement = connection
            .prepare(
                "SELECT position, url, file, width, height FROM remote_images
                 WHERE book_id = ?1 AND chapter_url = ?2 ORDER BY position",
            )
            .map_err(database)?;
        let mut rows = statement
            .query(params![id.as_str(), chapter_url])
            .map_err(database)?;
        let mut images = Vec::new();
        while let Some(row) = rows.next().map_err(database)? {
            let position: i64 = row.get(0).map_err(database)?;
            let url: String = row.get(1).map_err(database)?;
            let file: Option<String> = row.get(2).map_err(database)?;
            let width: i64 = row.get(3).map_err(database)?;
            let height: i64 = row.get(4).map_err(database)?;
            images.push(CachedImage {
                position: usize::try_from(position).unwrap_or(0),
                url,
                file: file.map(PathBuf::from),
                width: u32::try_from(width).unwrap_or(0),
                height: u32::try_from(height).unwrap_or(0),
            });
        }
        Ok(images)
    }

    /// Records the cached file and size of one illustration.
    pub fn save_chapter_image(
        &self,
        id: &BookId,
        chapter_url: &str,
        image: ImageFile<'_>,
        fetched_at: i64,
    ) -> Result<()> {
        let connection = self.connection()?;
        let changed = connection
            .execute(
                "UPDATE remote_images
                 SET file = ?4, width = ?5, height = ?6, fetched_at = ?7
                 WHERE book_id = ?1 AND chapter_url = ?2 AND position = ?3",
                params![
                    id.as_str(),
                    chapter_url,
                    i64::try_from(image.position).unwrap_or(i64::MAX),
                    image.file.to_string_lossy(),
                    i64::from(image.width),
                    i64::from(image.height),
                    fetched_at,
                ],
            )
            .map_err(database)?;
        if changed == 0 {
            return Err(Error::Corrupt(format!(
                "chapter {chapter_url} has no illustration at {}",
                image.position
            )));
        }
        Ok(())
    }

    /// A preference the reader set, when it has been saved.
    pub fn setting(&self, key: &str) -> Result<Option<String>> {
        let connection = self.connection()?;
        connection
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |row| {
                row.get(0)
            })
            .optional()
            .map_err(database)
    }

    /// Saves a preference the reader set.
    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        let connection = self.connection()?;
        connection
            .execute(
                "INSERT INTO settings (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, value],
            )
            .map_err(database)?;
        Ok(())
    }

    /// Lists every bookmark saved for `book_id`, ordered by chapter and recency.
    pub fn bookmarks(&self, book_id: &BookId) -> Result<Vec<Bookmark>> {
        let connection = self.connection()?;
        let mut statement = connection
            .prepare(
                "SELECT id, chapter, position, label, created_at
                 FROM bookmarks
                 WHERE book_id = ?1
                 ORDER BY chapter ASC, created_at DESC",
            )
            .map_err(database)?;
        let mut rows = statement.query([book_id.as_str()]).map_err(database)?;
        let mut items = Vec::new();
        while let Some(row) = rows.next().map_err(database)? {
            let id: i64 = row.get(0).map_err(database)?;
            let chapter: i64 = row.get(1).map_err(database)?;
            let position: String = row.get(2).map_err(database)?;
            let label: String = row.get(3).map_err(database)?;
            let created_at: i64 = row.get(4).map_err(database)?;
            let position: Position = serde_json::from_str(&position).map_err(json)?;
            items.push(Bookmark {
                id,
                book_id: book_id.clone(),
                chapter: usize::try_from(chapter).unwrap_or(0),
                position,
                label,
                created_at,
            });
        }
        Ok(items)
    }

    /// Inserts a bookmark and returns its assigned database id.
    pub fn add_bookmark(&self, bookmark: &Bookmark) -> Result<i64> {
        let connection = self.connection()?;
        let position = serde_json::to_string(&bookmark.position).map_err(json)?;
        connection
            .execute(
                "INSERT INTO bookmarks (book_id, chapter, position, label, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    bookmark.book_id.as_str(),
                    i64::try_from(bookmark.chapter).unwrap_or(i64::MAX),
                    position,
                    bookmark.label.as_str(),
                    bookmark.created_at,
                ],
            )
            .map_err(database)?;
        Ok(connection.last_insert_rowid())
    }

    /// Deletes a bookmark by id.
    pub fn remove_bookmark(&self, id: i64) -> Result<()> {
        let connection = self.connection()?;
        connection
            .execute("DELETE FROM bookmarks WHERE id = ?1", [id])
            .map_err(database)?;
        Ok(())
    }

    /// Lists every highlight/note saved for `book_id`, in reading order.
    pub fn annotations(&self, book_id: &BookId) -> Result<Vec<Annotation>> {
        let connection = self.connection()?;
        let mut statement = connection
            .prepare(
                "SELECT id, chapter, offset, end_offset, quote, note, color, created_at, updated_at
                 FROM annotations
                 WHERE book_id = ?1
                 ORDER BY chapter ASC, offset ASC, created_at ASC",
            )
            .map_err(database)?;
        let mut rows = statement.query([book_id.as_str()]).map_err(database)?;
        let mut items = Vec::new();
        while let Some(row) = rows.next().map_err(database)? {
            let id: i64 = row.get(0).map_err(database)?;
            let chapter: i64 = row.get(1).map_err(database)?;
            let offset: i64 = row.get(2).map_err(database)?;
            let raw_end: i64 = row.get(3).map_err(database)?;
            let quote: String = row.get(4).map_err(database)?;
            let note: String = row.get(5).map_err(database)?;
            let color: String = row.get(6).map_err(database)?;
            let created_at: i64 = row.get(7).map_err(database)?;
            let updated_at: i64 = row.get(8).map_err(database)?;
            let start = u32::try_from(offset).unwrap_or(0);
            let mut end = u32::try_from(raw_end).unwrap_or(0);
            if end <= start {
                end =
                    start.saturating_add(u32::try_from(quote.encode_utf16().count()).unwrap_or(0));
            }
            items.push(Annotation {
                id,
                book_id: book_id.clone(),
                chapter: usize::try_from(chapter).unwrap_or(0),
                offset: start,
                end_offset: end,
                quote,
                note,
                color: HighlightTone::parse(&color),
                created_at,
                updated_at,
            });
        }
        Ok(items)
    }

    /// Inserts a highlight/note and returns its assigned database id.
    pub fn add_annotation(&self, annotation: &Annotation) -> Result<i64> {
        let connection = self.connection()?;
        let end_offset = if annotation.end_offset > annotation.offset {
            annotation.end_offset
        } else {
            annotation
                .offset
                .saturating_add(u32::try_from(annotation.quote.encode_utf16().count()).unwrap_or(0))
        };
        connection
            .execute(
                "INSERT INTO annotations
                    (book_id, chapter, offset, end_offset, quote, note, color, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    annotation.book_id.as_str(),
                    i64::try_from(annotation.chapter).unwrap_or(i64::MAX),
                    i64::from(annotation.offset),
                    i64::from(end_offset),
                    annotation.quote.as_str(),
                    annotation.note.as_str(),
                    annotation.color.as_str(),
                    annotation.created_at,
                    annotation.updated_at,
                ],
            )
            .map_err(database)?;
        Ok(connection.last_insert_rowid())
    }

    /// Updates a highlight's note text and color.
    pub fn update_annotation(
        &self,
        id: i64,
        note: &str,
        color: HighlightTone,
        updated_at: i64,
    ) -> Result<()> {
        let connection = self.connection()?;
        connection
            .execute(
                "UPDATE annotations SET note = ?2, color = ?3, updated_at = ?4 WHERE id = ?1",
                params![id, note, color.as_str(), updated_at],
            )
            .map_err(database)?;
        Ok(())
    }

    /// Deletes a highlight/note by id.
    pub fn remove_annotation(&self, id: i64) -> Result<()> {
        let connection = self.connection()?;
        connection
            .execute("DELETE FROM annotations WHERE id = ?1", [id])
            .map_err(database)?;
        Ok(())
    }

    /// Reads a cached AI translation (novel prose or comic bubble JSON).
    pub fn ai_translation(
        &self,
        book_id: &BookId,
        chapter: usize,
        kind: &str,
        target_lang: &str,
    ) -> Result<Option<String>> {
        let connection = self.connection()?;
        connection
            .query_row(
                "SELECT content FROM ai_translations
                 WHERE book_id = ?1 AND chapter = ?2 AND kind = ?3 AND target_lang = ?4",
                params![
                    book_id.as_str(),
                    i64::try_from(chapter).unwrap_or(i64::MAX),
                    kind,
                    target_lang,
                ],
                |row| row.get(0),
            )
            .optional()
            .map_err(database)
    }

    /// Saves or replaces a cached AI translation entry.
    pub fn save_ai_translation(&self, entry: &AiTranslation<'_>) -> Result<()> {
        let connection = self.connection()?;
        connection
            .execute(
                "INSERT INTO ai_translations
                    (book_id, chapter, kind, target_lang, model, content, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(book_id, chapter, kind, target_lang) DO UPDATE SET
                     model = excluded.model,
                     content = excluded.content,
                     updated_at = excluded.updated_at",
                params![
                    entry.book_id.as_str(),
                    i64::try_from(entry.chapter).unwrap_or(i64::MAX),
                    entry.kind,
                    entry.target_lang,
                    entry.model,
                    entry.content,
                    entry.updated_at,
                ],
            )
            .map_err(database)?;
        Ok(())
    }

    /// Earlier volumes provide defaults. Local overrides are edited separately
    /// so deleting a term here never edits another volume's dictionary.
    pub fn translation_glossary(&self, id: &BookId) -> Result<Vec<(String, String)>> {
        let connection = self.connection()?;
        let mut stmt=connection.prepare(
            "SELECT g.source_term, g.target_term FROM book_glossary g
             JOIN books b ON b.id=g.book_id JOIN books current_book ON current_book.id=?1
             WHERE b.id=?1 OR (b.series=current_book.series AND b.series_index<current_book.series_index
                 AND (b.author IS NULL OR current_book.author IS NULL OR b.author=current_book.author))
             ORDER BY b.series_index, b.id").map_err(database)?;
        let rows = stmt
            .query_map([id.as_str()], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })
            .map_err(database)?;
        let terms = rows
            .collect::<rusqlite::Result<std::collections::BTreeMap<_, _>>>()
            .map_err(database)?;
        Ok(terms.into_iter().collect())
    }

    /// Lists all glossary `(source_term, target_term)` pairs for `book_id`.
    pub fn book_glossary(&self, book_id: &BookId) -> Result<Vec<(String, String)>> {
        let connection = self.connection()?;
        let mut statement = connection
            .prepare(
                "SELECT source_term, target_term FROM book_glossary
                 WHERE book_id = ?1 ORDER BY source_term ASC",
            )
            .map_err(database)?;
        let mut rows = statement.query([book_id.as_str()]).map_err(database)?;
        let mut out = Vec::new();
        while let Some(row) = rows.next().map_err(database)? {
            out.push((
                row.get::<_, String>(0).map_err(database)?,
                row.get::<_, String>(1).map_err(database)?,
            ));
        }
        Ok(out)
    }

    /// Upserts one glossary mapping for `book_id`.
    pub fn upsert_glossary_term(
        &self,
        book_id: &BookId,
        source_term: &str,
        target_term: &str,
    ) -> Result<()> {
        let connection = self.connection()?;
        connection
            .execute(
                "INSERT INTO book_glossary (book_id, source_term, target_term)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(book_id, source_term) DO UPDATE SET
                     target_term = excluded.target_term",
                params![book_id.as_str(), source_term, target_term],
            )
            .map_err(database)?;
        Ok(())
    }

    /// Removes one glossary mapping from `book_id`.
    pub fn remove_glossary_term(&self, book_id: &BookId, source_term: &str) -> Result<()> {
        let connection = self.connection()?;
        connection
            .execute(
                "DELETE FROM book_glossary WHERE book_id = ?1 AND source_term = ?2",
                params![book_id.as_str(), source_term],
            )
            .map_err(database)?;
        Ok(())
    }

    /// Removes a book and the reader's place in it.
    pub fn remove_book(&self, id: &BookId) -> Result<()> {
        let connection = self.connection()?;
        connection
            .execute("DELETE FROM books WHERE id = ?1", [id.as_str()])
            .map_err(database)?;
        Ok(())
    }

    fn connection(&self) -> Result<MutexGuard<'_, Connection>> {
        self.connection
            .lock()
            .map_err(|_| Error::Corrupt("library database: the lock is poisoned".into()))
    }
}

/// One cached AI translation record (novel prose or comic bubble JSON).
pub struct AiTranslation<'a> {
    /// Book identifier.
    pub book_id: &'a BookId,
    /// Zero-based chapter index.
    pub chapter: usize,
    /// Translation kind (`"novel"` or `"comic:<page>"`).
    pub kind: &'a str,
    /// Target language label.
    pub target_lang: &'a str,
    /// Model identifier that produced this translation.
    pub model: &'a str,
    /// Translated prose or serialized bubble JSON.
    pub content: &'a str,
    /// Last updated timestamp in milliseconds.
    pub updated_at: i64,
}

fn read_book(row: &rusqlite::Row<'_>) -> Result<Book> {
    let id = BookId::from(row.get::<_, String>(0).map_err(database)?);
    let title = row.get::<_, String>(1).map_err(database)?;
    let format = row.get::<_, String>(4).map_err(database)?;
    let format: BookFormat = serde_json::from_str(&format).map_err(json)?;
    let source = row.get::<_, String>(5).map_err(database)?;
    let source: BookSource = serde_json::from_str(&source).map_err(json)?;
    let cover = row.get::<_, Option<String>>(6).map_err(database)?;

    let mut book = Book::new(
        id,
        title,
        format,
        source,
        row.get::<_, i64>(9).map_err(database)?,
    );
    book.author = row.get::<_, Option<String>>(2).map_err(database)?;
    book.language = row.get::<_, Option<String>>(3).map_err(database)?;
    book.cover = cover.map(PathBuf::from);
    book.chapter_count = usize::try_from(row.get::<_, i64>(7).map_err(database)?).unwrap_or(0);
    book.character_count = u64::try_from(row.get::<_, i64>(8).map_err(database)?).unwrap_or(0);
    book.last_opened_at = row.get::<_, Option<i64>>(10).map_err(database)?;
    book.page_count = row.get(13).map_err(database)?;
    book.series = row.get::<_, Option<String>>(11).map_err(database)?;
    book.series_index = row
        .get::<_, Option<i64>>(12)
        .map_err(database)?
        .and_then(|v| u32::try_from(v).ok())
        .filter(|&v| v > 0);
    Ok(book)
}

fn ensure_column(connection: &Connection, table: &str, column: &str, sql_type: &str) -> Result<()> {
    let mut statement = connection
        .prepare(&format!("PRAGMA table_info({table})"))
        .map_err(database)?;
    let mut rows = statement.query([]).map_err(database)?;
    while let Some(row) = rows.next().map_err(database)? {
        let name: String = row.get(1).map_err(database)?;
        if name == column {
            return Ok(());
        }
    }
    connection
        .execute(
            &format!("ALTER TABLE {table} ADD COLUMN {column} {sql_type}"),
            [],
        )
        .map_err(database)?;
    Ok(())
}

fn database(error: rusqlite::Error) -> Error {
    Error::Corrupt(format!("library database: {error}"))
}

fn json(error: serde_json::Error) -> Error {
    Error::Corrupt(format!("library database: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use kanso_core::{Book, BookFormat, BookSource, ReadingProgress};

    fn library() -> Library {
        let mut library = Library::new();
        let mut book = Book::new(
            "a",
            "A Book",
            BookFormat::Epub,
            BookSource::Local {
                path: "/tmp/a.epub".into(),
            },
            1,
        )
        .with_author("Someone")
        .with_language("zh")
        .with_cover("/tmp/a.jpg");
        book.chapter_count = 12;
        book.character_count = 3456;
        book.page_count = 92;
        book.last_opened_at = Some(9);
        library.upsert(book);
        library.set_progress(&"a".into(), ReadingProgress::text(2, 300, 4));
        library
    }

    fn store() -> (tempfile::TempDir, Store) {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::open(directory.path().join("nested/kanso.db")).unwrap();
        (directory, store)
    }

    #[test]
    fn a_missing_database_is_an_empty_library() {
        let (_directory, store) = store();
        assert!(store.load().unwrap().is_empty());
    }

    #[test]
    fn monthly_reading_deduplicates_dates_and_ignores_other_years() {
        let (_dir, store) = store();
        let mut book = library().get(&"a".into()).unwrap().clone();
        let now = 1_800_000_000_000;
        for name in ["a", "b"] {
            book.id = name.into();
            store.upsert_book(&book).unwrap();
            for delta in [0, 1, 40, 366] {
                store
                    .record_activity(&book.id, now + delta * 86_400_000, 0, true, false)
                    .unwrap();
            }
        }
        assert_eq!(
            store.monthly_days(now).unwrap(),
            [2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
        );
        assert_eq!(store.monthly_days(now - 366 * 86_400_000).unwrap(), [0; 12]);
    }

    #[test]
    fn activity_counts_sessions_not_idle_time_and_resets_by_year() {
        let (_dir, store) = store();
        let id: BookId = "a".into();
        store.upsert_book(library().get(&id).unwrap()).unwrap();
        let now = 1_800_000_000_000;
        store
            .record_activity(&id, now, 900_000, true, false)
            .unwrap();
        store
            .record_activity(&id, now, 120_000, false, true)
            .unwrap();
        store.record_activity(&id, now, 60_000, true, true).unwrap();
        assert_eq!(
            store.reading_stats(None, now).unwrap(),
            ReadingStats {
                books: 1,
                days: 1,
                sessions: 2,
                minutes: 3,
                finished: 1
            }
        );
        assert_eq!(
            store.reading_stats(None, now - 366 * 86400000).unwrap(),
            ReadingStats::default()
        );
        store.remove_book(&id).unwrap();
        assert_eq!(
            store.reading_stats(Some(&id), now).unwrap(),
            ReadingStats::default()
        );
    }

    #[test]
    fn explicit_completion_roundtrips_and_can_be_reset() {
        let (_dir, store) = store();
        let id: BookId = "a".into();
        store.upsert_book(library().get(&id).unwrap()).unwrap();
        let mut p = ReadingProgress::page(0, 17, 1);
        p.finished = true;
        store.set_progress(&id, p).unwrap();
        let loaded = store.load().unwrap();
        assert_eq!(loaded.progress(&id), Some(&p));
        assert!(loaded.in_progress().is_empty());
        p.finished = false;
        store.set_progress(&id, p).unwrap();
        assert_eq!(store.load().unwrap().in_progress().len(), 1);
    }

    #[test]
    fn preview_tracks_only_the_current_place() {
        let (_dir, store) = store();
        let id = BookId::from("a");
        store.upsert_book(library().get(&id).unwrap()).unwrap();
        store
            .set_progress(&id, ReadingProgress::text(0, 10, 1))
            .unwrap();
        store.set_preview(&id, 1, 0.5, &"雨".repeat(96)).unwrap();
        assert_eq!(store.preview(&id).unwrap(), Some((0.5, "雨".repeat(80))));
        store
            .set_progress(&id, ReadingProgress::text(0, 20, 2))
            .unwrap();
        assert_eq!(store.preview(&id).unwrap(), None);
        store.clear_progress(&id).unwrap();
        store
            .set_progress(&id, ReadingProgress::text(0, 10, 1))
            .unwrap();
        assert_eq!(store.preview(&id).unwrap(), None);
    }

    #[test]
    fn books_and_progress_round_trip() {
        let (_directory, store) = store();
        let library = library();
        let book = library.get(&"a".into()).unwrap().clone();
        store.upsert_book(&book).unwrap();
        store
            .set_progress(&"a".into(), *library.progress(&"a".into()).unwrap())
            .unwrap();
        assert_eq!(store.load().unwrap(), library);
    }

    #[test]
    fn reopening_keeps_the_library() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("kanso.db");
        let library = library();
        {
            let store = Store::open(&path).unwrap();
            store
                .upsert_book(library.get(&"a".into()).unwrap())
                .unwrap();
            store
                .set_progress(&"a".into(), *library.progress(&"a".into()).unwrap())
                .unwrap();
        }
        let store = Store::open(&path).unwrap();
        assert_eq!(store.load().unwrap(), library);
    }

    #[test]
    fn preferences_survive_reopening() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("kanso.db");
        {
            let store = Store::open(&path).unwrap();
            assert_eq!(store.setting("locale").unwrap(), None);
            store.set_setting("locale", "zh").unwrap();
            store.set_setting("appearance", "dark").unwrap();
        }
        let store = Store::open(&path).unwrap();
        assert_eq!(store.setting("locale").unwrap().as_deref(), Some("zh"));
        assert_eq!(
            store.setting("appearance").unwrap().as_deref(),
            Some("dark")
        );
        store.set_setting("appearance", "light").unwrap();
        assert_eq!(
            store.setting("appearance").unwrap().as_deref(),
            Some("light")
        );
    }

    #[test]
    fn replacing_a_book_keeps_its_progress() {
        let (_directory, store) = store();
        let library = library();
        store
            .upsert_book(library.get(&"a".into()).unwrap())
            .unwrap();
        store
            .set_progress(&"a".into(), *library.progress(&"a".into()).unwrap())
            .unwrap();

        let mut revised = library.get(&"a".into()).unwrap().clone();
        revised.title = "A Book, Revised".to_owned();
        store.upsert_book(&revised).unwrap();

        let loaded = store.load().unwrap();
        assert_eq!(loaded.get(&"a".into()).unwrap().title, "A Book, Revised");
        assert_eq!(loaded.progress(&"a".into()).unwrap().chapter, 2);
    }

    #[test]
    fn removing_a_book_removes_its_progress() {
        let (_directory, store) = store();
        let library = library();
        store
            .upsert_book(library.get(&"a".into()).unwrap())
            .unwrap();
        store
            .set_progress(&"a".into(), *library.progress(&"a".into()).unwrap())
            .unwrap();
        store.remove_book(&"a".into()).unwrap();
        assert!(store.load().unwrap().is_empty());
    }

    #[test]
    fn an_in_memory_database_works() {
        let store = Store::open_in_memory().unwrap();
        store
            .upsert_book(library().get(&"a".into()).unwrap())
            .unwrap();
        assert_eq!(store.load().unwrap().len(), 1);
    }

    #[test]
    fn a_newer_schema_is_refused() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("kanso.db");
        {
            let connection = Connection::open(&path).unwrap();
            connection.pragma_update(None, "user_version", 99).unwrap();
        }
        assert!(matches!(Store::open(&path), Err(Error::Corrupt(_))));
    }

    fn remote_book() -> Book {
        Book::new(
            "remote:demo:1",
            "A Web Book",
            BookFormat::Web,
            BookSource::Remote {
                provider: "demo".into(),
                remote_id: "1".into(),
                url: None,
            },
            1,
        )
    }

    #[test]
    fn legacy_remote_source_deserializes_without_breaking_existing_libraries() {
        let parsed: BookSource = serde_json::from_str(r#"{"kind":"wenku8","id":42}"#).unwrap();
        assert_eq!(
            parsed,
            BookSource::Remote {
                provider: String::new(),
                remote_id: "42".into(),
                url: None,
            }
        );
    }

    fn entries() -> Vec<ChapterEntry> {
        vec![
            ChapterEntry {
                title: "One".to_owned(),
                url: "https://example.test/1.htm".to_owned(),
            },
            ChapterEntry {
                title: "Two".to_owned(),
                url: "https://example.test/2.htm".to_owned(),
            },
        ]
    }

    #[test]
    fn a_catalog_and_its_chapters_round_trip() {
        let (_directory, store) = store();
        store.upsert_book(&remote_book()).unwrap();
        store
            .save_catalog(
                &"remote:demo:1".into(),
                "https://example.test/index.htm",
                &entries(),
                10,
            )
            .unwrap();

        let catalog = store
            .cached_catalog(&"remote:demo:1".into())
            .unwrap()
            .unwrap();
        assert_eq!(catalog.catalog_url, "https://example.test/index.htm");
        assert_eq!(catalog.checked_at, 10);
        assert_eq!(catalog.chapters.len(), 2);
        assert_eq!(catalog.cached_count(), 0);

        store
            .save_chapter(
                &"remote:demo:1".into(),
                &entries()[0],
                0,
                "The first chapter.",
                20,
            )
            .unwrap();
        let catalog = store
            .cached_catalog(&"remote:demo:1".into())
            .unwrap()
            .unwrap();
        assert_eq!(catalog.cached_count(), 1);
        assert_eq!(catalog.chapters[0].fetched_at, Some(20));
        assert_eq!(
            store
                .cached_chapter(&"remote:demo:1".into(), &entries()[0].url)
                .unwrap()
                .as_deref(),
            Some("The first chapter.")
        );
        assert_eq!(
            store
                .cached_chapter(&"remote:demo:1".into(), &entries()[1].url)
                .unwrap(),
            None
        );
    }

    #[test]
    fn refreshing_a_catalog_keeps_the_bodies_of_chapters_it_still_lists() {
        let (_directory, store) = store();
        store.upsert_book(&remote_book()).unwrap();
        store
            .save_catalog(
                &"remote:demo:1".into(),
                "https://example.test/index.htm",
                &entries(),
                10,
            )
            .unwrap();
        store
            .save_chapter(
                &"remote:demo:1".into(),
                &entries()[0],
                0,
                "The first chapter.",
                20,
            )
            .unwrap();

        let mut revised = entries();
        revised.remove(1);
        revised.insert(
            0,
            ChapterEntry {
                title: "A new first chapter".to_owned(),
                url: "https://example.test/0.htm".to_owned(),
            },
        );
        store
            .save_catalog(
                &"remote:demo:1".into(),
                "https://example.test/index.htm",
                &revised,
                30,
            )
            .unwrap();

        let catalog = store
            .cached_catalog(&"remote:demo:1".into())
            .unwrap()
            .unwrap();
        assert_eq!(catalog.cached_count(), 1, "the kept URL keeps its body");
        assert_eq!(catalog.chapters.len(), 2);
        assert_eq!(catalog.chapters[0].title, "A new first chapter");
        assert!(!catalog.chapters[0].cached);
        assert!(catalog.chapters[1].cached);
        assert_eq!(catalog.chapters[1].url, "https://example.test/1.htm");
        assert_eq!(catalog.checked_at, 30);
    }

    #[test]
    fn removing_a_book_removes_its_cache() {
        let (_directory, store) = store();
        store.upsert_book(&remote_book()).unwrap();
        store
            .save_catalog(
                &"remote:demo:1".into(),
                "https://example.test/index.htm",
                &entries(),
                10,
            )
            .unwrap();
        store
            .save_chapter(
                &"remote:demo:1".into(),
                &entries()[0],
                0,
                "The first chapter.",
                20,
            )
            .unwrap();

        store.remove_book(&"remote:demo:1".into()).unwrap();
        assert!(
            store
                .cached_catalog(&"remote:demo:1".into())
                .unwrap()
                .is_none()
        );
        assert!(
            store
                .cached_chapter(&"remote:demo:1".into(), &entries()[0].url)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn a_chapter_needs_its_catalog() {
        let (_directory, store) = store();
        store.upsert_book(&remote_book()).unwrap();
        assert!(matches!(
            store.save_chapter(&"remote:demo:1".into(), &entries()[0], 0, "No catalog.", 20),
            Err(Error::Corrupt(_))
        ));
    }

    #[test]
    fn version_eight_preserves_progress_and_notes_through_two_opens() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("legacy.db");
        let id = BookId::from("a");
        let progress = ReadingProgress::text(1, 72, 100);
        {
            let store = Store::open(&path).unwrap();
            store.upsert_book(library().get(&id).unwrap()).unwrap();
            store.set_progress(&id, progress).unwrap();
            store
                .add_annotation(&Annotation {
                    id: 0,
                    book_id: id.clone(),
                    chapter: 1,
                    offset: 6,
                    end_offset: 9,
                    quote: "旧书架".into(),
                    note: "保留".into(),
                    color: HighlightTone::Green,
                    created_at: 99,
                    updated_at: 99,
                })
                .unwrap();
            store.connection().unwrap().execute_batch("DROP TABLE reading_previews;DROP TABLE reading_days;ALTER TABLE progress DROP COLUMN finished;ALTER TABLE books DROP COLUMN page_count;PRAGMA user_version=8;").unwrap();
        }
        for _ in 0..2 {
            let store = Store::open(&path).unwrap();
            let library = store.load().unwrap();
            assert_eq!(library.progress(&id), Some(&progress));
            assert_eq!(library.get(&id).unwrap().page_count, 0);
            assert_eq!(store.annotations(&id).unwrap()[0].note, "保留");
            assert_eq!(store.preview(&id).unwrap(), None);
        }
    }

    #[test]
    fn failed_schema_upgrade_rolls_back_earlier_changes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("broken.db");
        let db = Connection::open(&path).unwrap();
        db.execute_batch("CREATE TABLE progress(book_id TEXT PRIMARY KEY); CREATE VIEW books AS SELECT 'a' AS id; PRAGMA user_version=8;").unwrap();
        assert!(Store::open(&path).is_err());
        assert_eq!(
            db.query_row("PRAGMA user_version", [], |r| r.get::<_, i32>(0))
                .unwrap(),
            8
        );
        assert_eq!(
            db.query_row(
                "SELECT count(*) FROM sqlite_master WHERE name='reading_days'",
                [],
                |r| r.get::<_, i32>(0)
            )
            .unwrap(),
            0
        );
    }

    #[test]
    fn a_version_one_database_gains_the_cache_tables() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("kanso.db");
        {
            let connection = Connection::open(&path).unwrap();
            connection
                .execute_batch(
                    "CREATE TABLE books (
                        id TEXT PRIMARY KEY NOT NULL,
                        title TEXT NOT NULL,
                        author TEXT,
                        language TEXT,
                        format TEXT NOT NULL,
                        source TEXT NOT NULL,
                        cover TEXT,
                        chapter_count INTEGER NOT NULL DEFAULT 0,
                        character_count INTEGER NOT NULL DEFAULT 0,
                        added_at INTEGER NOT NULL,
                        last_opened_at INTEGER
                    );
                    CREATE TABLE progress (
                        book_id TEXT PRIMARY KEY NOT NULL REFERENCES books(id) ON DELETE CASCADE,
                        chapter INTEGER NOT NULL,
                        position TEXT NOT NULL,
                        updated_at INTEGER NOT NULL
                    );
                    PRAGMA user_version = 1;",
                )
                .unwrap();
        }
        let store = Store::open(&path).unwrap();
        store.upsert_book(&remote_book()).unwrap();
        store
            .save_catalog(
                &"remote:demo:1".into(),
                "https://example.test/index.htm",
                &entries(),
                10,
            )
            .unwrap();
        assert_eq!(
            store
                .cached_catalog(&"remote:demo:1".into())
                .unwrap()
                .unwrap()
                .chapters
                .len(),
            2
        );
    }

    #[test]
    fn illustrations_keep_their_files_when_their_urls_stay() {
        let (directory, store) = store();
        store.upsert_book(&remote_book()).unwrap();
        store
            .save_catalog(
                &"remote:demo:1".into(),
                "https://example.test/index.htm",
                &entries(),
                10,
            )
            .unwrap();
        let chapter = &entries()[0];
        let urls = vec![
            "https://pic.example/1.jpg".to_owned(),
            "https://pic.example/2.jpg".to_owned(),
        ];
        store
            .save_chapter_images(&"remote:demo:1".into(), &chapter.url, &urls)
            .unwrap();
        let images = store
            .cached_chapter_images(&"remote:demo:1".into(), &chapter.url)
            .unwrap();
        assert_eq!(images.len(), 2);
        assert_eq!(images[0].file, None);

        let file = directory.path().join("one.jpg");
        std::fs::write(&file, b"jpeg").unwrap();
        store
            .save_chapter_image(
                &"remote:demo:1".into(),
                &chapter.url,
                ImageFile {
                    position: 0,
                    file: &file,
                    width: 100,
                    height: 200,
                },
                30,
            )
            .unwrap();
        store
            .save_chapter_images(&"remote:demo:1".into(), &chapter.url, &urls)
            .unwrap();
        let images = store
            .cached_chapter_images(&"remote:demo:1".into(), &chapter.url)
            .unwrap();
        assert_eq!(images[0].file.as_deref(), Some(file.as_path()));
        assert_eq!((images[0].width, images[0].height), (100, 200));

        store.remove_book(&"remote:demo:1".into()).unwrap();
        assert!(
            store
                .cached_chapter_images(&"remote:demo:1".into(), &chapter.url)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn an_empty_chapter_from_version_two_is_fetched_again() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("kanso.db");
        {
            let store = Store::open(&path).unwrap();
            store.upsert_book(&remote_book()).unwrap();
            store
                .save_catalog(
                    &"remote:demo:1".into(),
                    "https://example.test/index.htm",
                    &entries(),
                    10,
                )
                .unwrap();
            store
                .save_chapter(&"remote:demo:1".into(), &entries()[0], 0, "", 20)
                .unwrap();
            // Pretend this is a version-two database: the image-cache
            // columns do not exist yet, and an empty body meant an image
            // chapter.
            let connection = store.connection().unwrap();
            connection.pragma_update(None, "user_version", 2).unwrap();
        }
        let store = Store::open(&path).unwrap();
        assert_eq!(
            store
                .cached_chapter(&"remote:demo:1".into(), &entries()[0].url)
                .unwrap(),
            None
        );
    }

    #[test]
    fn bookmarks_and_annotations_round_trip_and_cascade_on_remove() {
        let (_dir, store) = store();
        let lib = library();
        let id: BookId = "a".into();
        store.upsert_book(lib.get(&id).unwrap()).unwrap();

        let bm_id = store
            .add_bookmark(&Bookmark {
                id: 0,
                book_id: id.clone(),
                chapter: 1,
                position: Position::Text { utf16_offset: 120 },
                label: "First line of page".into(),
                created_at: 1000,
            })
            .unwrap();
        let marks = store.bookmarks(&id).unwrap();
        assert_eq!(marks.len(), 1);
        assert_eq!(marks[0].id, bm_id);
        assert_eq!(marks[0].label, "First line of page");

        let note_id = store
            .add_annotation(&Annotation {
                id: 0,
                book_id: id.clone(),
                chapter: 2,
                offset: 55,
                end_offset: 76,
                quote: "A memorable sentence.".into(),
                note: "Initial thought".into(),
                color: HighlightTone::Blue,
                created_at: 2000,
                updated_at: 2000,
            })
            .unwrap();
        store
            .update_annotation(note_id, "Refined thought", HighlightTone::Green, 3000)
            .unwrap();
        let notes = store.annotations(&id).unwrap();
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].note, "Refined thought");
        assert_eq!(notes[0].color, HighlightTone::Green);

        store.remove_book(&id).unwrap();
        assert!(store.bookmarks(&id).unwrap().is_empty());
        assert!(store.annotations(&id).unwrap().is_empty());
    }

    #[test]
    fn glossary_inherits_only_prior_volumes_and_respects_local_overrides() {
        let (_dir, store) = store();
        for n in 1..=3 {
            let mut b = library()
                .get(&"a".into())
                .unwrap()
                .clone()
                .with_series("River", Some(n));
            b.id = BookId::new(n.to_string());
            store.upsert_book(&b).unwrap();
        }
        let id = BookId::new("2");
        store
            .upsert_glossary_term(&"1".into(), "Ada", "艾达")
            .unwrap();
        store
            .upsert_glossary_term(&"3".into(), "secret", "秘密")
            .unwrap();
        assert_eq!(
            store.translation_glossary(&id).unwrap(),
            [("Ada".into(), "艾达".into())]
        );
        store.upsert_glossary_term(&id, "Ada", "爱达").unwrap();
        assert_eq!(
            store.translation_glossary(&id).unwrap(),
            [("Ada".into(), "爱达".into())]
        );
        store.remove_glossary_term(&id, "Ada").unwrap();
        assert_eq!(
            store.translation_glossary(&id).unwrap(),
            [("Ada".into(), "艾达".into())]
        );
    }

    #[test]
    fn ai_translations_and_glossary_round_trip_and_cascade() {
        let (_dir, store) = store();
        let lib = library();
        let id: BookId = "a".into();
        store.upsert_book(lib.get(&id).unwrap()).unwrap();

        assert_eq!(
            store.ai_translation(&id, 0, "novel", "简体中文").unwrap(),
            None
        );
        store
            .save_ai_translation(&AiTranslation {
                book_id: &id,
                chapter: 0,
                kind: "novel",
                target_lang: "简体中文",
                model: "qwen2.5:7b",
                content: "第一段译文",
                updated_at: 1000,
            })
            .unwrap();
        assert_eq!(
            store
                .ai_translation(&id, 0, "novel", "简体中文")
                .unwrap()
                .as_deref(),
            Some("第一段译文")
        );
        store
            .save_ai_translation(&AiTranslation {
                book_id: &id,
                chapter: 0,
                kind: "novel",
                target_lang: "简体中文",
                model: "qwen2.5:14b",
                content: "修订译文",
                updated_at: 2000,
            })
            .unwrap();
        assert_eq!(
            store
                .ai_translation(&id, 0, "novel", "简体中文")
                .unwrap()
                .as_deref(),
            Some("修订译文")
        );

        store.upsert_glossary_term(&id, "キリト", "桐人").unwrap();
        store.upsert_glossary_term(&id, "アスナ", "亚丝娜").unwrap();
        assert_eq!(
            store.book_glossary(&id).unwrap(),
            vec![
                ("アスナ".into(), "亚丝娜".into()),
                ("キリト".into(), "桐人".into()),
            ]
        );
        store.remove_glossary_term(&id, "アスナ").unwrap();
        assert_eq!(
            store.book_glossary(&id).unwrap(),
            vec![("キリト".into(), "桐人".into())]
        );

        store.remove_book(&id).unwrap();
        assert_eq!(
            store.ai_translation(&id, 0, "novel", "简体中文").unwrap(),
            None
        );
        assert!(store.book_glossary(&id).unwrap().is_empty());
    }
}
