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

mod activity;
mod cache;
mod collections;
mod covers;
mod images;
mod notes;
#[cfg(test)]
mod tests;
mod vocab;

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use kanso_core::{
    Book, BookFormat, BookId, BookSource, Error, Library, Position, ReadingProgress, Result,
};
use rusqlite::{Connection, OptionalExtension, params};

pub use activity::ReadingStats;
pub use cache::{CachedCatalog, CachedChapter, CachedImage, ChapterEntry, ImageFile};
pub use collections::Collection;
pub use covers::CoverCache;
pub use images::ImageCache;
pub use notes::AiTranslation;
pub use vocab::VocabEntry;

/// The schema version, kept in SQLite's `user_version`.
const SCHEMA_VERSION: i64 = 12;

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

CREATE TABLE IF NOT EXISTS collections (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS book_collections (
    collection_id TEXT NOT NULL REFERENCES collections(id) ON DELETE CASCADE,
    book_id TEXT NOT NULL REFERENCES books(id) ON DELETE CASCADE,
    PRIMARY KEY (collection_id, book_id)
);

CREATE TABLE IF NOT EXISTS vocab (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    book_id TEXT REFERENCES books(id) ON DELETE SET NULL,
    book_title TEXT NOT NULL DEFAULT '',
    word TEXT NOT NULL,
    reading TEXT NOT NULL DEFAULT '',
    meaning TEXT NOT NULL DEFAULT '',
    context TEXT NOT NULL DEFAULT '',
    created_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS books_last_opened ON books(last_opened_at DESC);
CREATE INDEX IF NOT EXISTS progress_updated ON progress(updated_at DESC);
CREATE INDEX IF NOT EXISTS remote_chapters_order ON remote_chapters(book_id, position);
CREATE INDEX IF NOT EXISTS remote_images_order ON remote_images(book_id, chapter_url, position);
CREATE INDEX IF NOT EXISTS bookmarks_book ON bookmarks(book_id, chapter, created_at DESC);
CREATE INDEX IF NOT EXISTS annotations_book ON annotations(book_id, chapter, offset);
CREATE INDEX IF NOT EXISTS vocab_created ON vocab(created_at DESC);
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
