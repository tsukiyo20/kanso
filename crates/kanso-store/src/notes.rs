//! Bookmarks, highlights/annotations, cached AI translations, and glossaries.

use kanso_core::{Annotation, BookId, Bookmark, HighlightTone, Position, Result};
use rusqlite::{OptionalExtension, params};

use crate::{Store, database, json};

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

impl Store {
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
}
