//! Vocabulary notebook saved while reading raw foreign-language texts.

use kanso_core::{BookId, Result};
use rusqlite::params;

use crate::{Store, database};

/// One saved vocabulary entry from a novel or comic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VocabEntry {
    /// Row identifier in SQLite.
    pub id: i64,
    /// Optional book where the word was encountered.
    pub book_id: Option<BookId>,
    /// Snapshot of the book title so the card stays readable even if removed.
    pub book_title: String,
    /// Headword or expression.
    pub word: String,
    /// Phonetic reading (furigana, pinyin, IPA, etc.).
    pub reading: String,
    /// Concise definition or gloss.
    pub meaning: String,
    /// Surrounding sentence or quote context.
    pub context: String,
    /// Creation timestamp in Unix milliseconds.
    pub created_at: i64,
}

impl Store {
    /// Lists all saved vocabulary entries, newest first.
    pub fn vocab_entries(&self) -> Result<Vec<VocabEntry>> {
        let connection = self.connection()?;
        let mut stmt = connection
            .prepare(
                "SELECT id, book_id, book_title, word, reading, meaning, context, created_at
                 FROM vocab
                 ORDER BY created_at DESC, id DESC",
            )
            .map_err(database)?;
        let rows = stmt
            .query_map([], |row| {
                let book_id: Option<String> = row.get(1)?;
                Ok(VocabEntry {
                    id: row.get(0)?,
                    book_id: book_id.map(BookId::from),
                    book_title: row.get(2)?,
                    word: row.get(3)?,
                    reading: row.get(4)?,
                    meaning: row.get(5)?,
                    context: row.get(6)?,
                    created_at: row.get(7)?,
                })
            })
            .map_err(database)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(database)?);
        }
        Ok(out)
    }

    /// Inserts a vocabulary entry and returns its new row id.
    #[allow(clippy::too_many_arguments)]
    pub fn add_vocab(
        &self,
        book_id: Option<&BookId>,
        book_title: &str,
        word: &str,
        reading: &str,
        meaning: &str,
        context: &str,
        created_at: i64,
    ) -> Result<i64> {
        let word = word.trim();
        let connection = self.connection()?;
        connection
            .execute(
                "INSERT INTO vocab (book_id, book_title, word, reading, meaning, context, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    book_id.map(BookId::as_str),
                    book_title.trim(),
                    word,
                    reading.trim(),
                    meaning.trim(),
                    context.trim(),
                    created_at
                ],
            )
            .map_err(database)?;
        Ok(connection.last_insert_rowid())
    }

    /// Deletes a vocabulary entry by row id.
    pub fn remove_vocab(&self, id: i64) -> Result<()> {
        self.connection()?
            .execute("DELETE FROM vocab WHERE id = ?1", params![id])
            .map_err(database)?;
        Ok(())
    }

    /// Formats all vocabulary entries as an Anki-ready UTF-8 TSV file
    /// (`Word\tReading\tMeaning\tContext\tSource`).
    pub fn export_vocab_anki_tsv(&self) -> Result<String> {
        let entries = self.vocab_entries()?;
        let mut out = String::from("#separator:tab\n#html:false\n");
        for entry in entries {
            out.push_str(&clean_tsv(&entry.word));
            out.push('\t');
            out.push_str(&clean_tsv(&entry.reading));
            out.push('\t');
            out.push_str(&clean_tsv(&entry.meaning));
            out.push('\t');
            out.push_str(&clean_tsv(&entry.context));
            out.push('\t');
            out.push_str(&clean_tsv(&entry.book_title));
            out.push('\n');
        }
        Ok(out)
    }
}

fn clean_tsv(s: &str) -> String {
    s.replace(['\t', '\r', '\n'], " ").trim().to_owned()
}
