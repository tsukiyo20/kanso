//! Remote catalog, chapter prose, and illustration cache storage.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use kanso_core::{BookId, Error, Result};
use rusqlite::{OptionalExtension, params};

use crate::{Store, database};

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

impl Store {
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
}
