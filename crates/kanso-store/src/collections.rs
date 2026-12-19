//! User-created book collections (custom reading lists / shelves).

use std::collections::{HashMap, HashSet};

use kanso_core::{BookId, Result};
use rusqlite::params;

use crate::{Store, database};

/// One user-defined collection in the library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Collection {
    /// Stable collection identifier.
    pub id: String,
    /// Display name chosen by the reader.
    pub name: String,
    /// Creation time in Unix milliseconds.
    pub created_at: i64,
}

impl Store {
    /// Lists every user-defined collection, ordered by creation time.
    pub fn collections(&self) -> Result<Vec<Collection>> {
        let connection = self.connection()?;
        let mut statement = connection
            .prepare(
                "SELECT id, name, created_at FROM collections ORDER BY created_at ASC, name ASC",
            )
            .map_err(database)?;
        let mut rows = statement.query([]).map_err(database)?;
        let mut out = Vec::new();
        while let Some(row) = rows.next().map_err(database)? {
            out.push(Collection {
                id: row.get(0).map_err(database)?,
                name: row.get(1).map_err(database)?,
                created_at: row.get(2).map_err(database)?,
            });
        }
        Ok(out)
    }

    /// Creates or replaces a collection.
    pub fn upsert_collection(&self, collection: &Collection) -> Result<()> {
        let connection = self.connection()?;
        connection
            .execute(
                "INSERT INTO collections (id, name, created_at)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(id) DO UPDATE SET name = excluded.name",
                params![
                    collection.id.as_str(),
                    collection.name.as_str(),
                    collection.created_at
                ],
            )
            .map_err(database)?;
        Ok(())
    }

    /// Deletes a collection and its membership rows (books themselves stay).
    pub fn delete_collection(&self, id: &str) -> Result<()> {
        let connection = self.connection()?;
        connection
            .execute("DELETE FROM collections WHERE id = ?1", [id])
            .map_err(database)?;
        Ok(())
    }

    /// Loads all collection memberships as `collection_id -> set of BookId`.
    pub fn collection_members(&self) -> Result<HashMap<String, HashSet<BookId>>> {
        let connection = self.connection()?;
        let mut statement = connection
            .prepare("SELECT collection_id, book_id FROM book_collections")
            .map_err(database)?;
        let mut rows = statement.query([]).map_err(database)?;
        let mut map: HashMap<String, HashSet<BookId>> = HashMap::new();
        while let Some(row) = rows.next().map_err(database)? {
            let cid: String = row.get(0).map_err(database)?;
            let bid: String = row.get(1).map_err(database)?;
            map.entry(cid).or_default().insert(BookId::from(bid));
        }
        Ok(map)
    }

    /// Adds or removes `book_id` from `collection_id`.
    pub fn set_book_in_collection(
        &self,
        collection_id: &str,
        book_id: &BookId,
        present: bool,
    ) -> Result<()> {
        let connection = self.connection()?;
        if present {
            connection
                .execute(
                    "INSERT OR IGNORE INTO book_collections (collection_id, book_id)
                     VALUES (?1, ?2)",
                    params![collection_id, book_id.as_str()],
                )
                .map_err(database)?;
        } else {
            connection
                .execute(
                    "DELETE FROM book_collections WHERE collection_id = ?1 AND book_id = ?2",
                    params![collection_id, book_id.as_str()],
                )
                .map_err(database)?;
        }
        Ok(())
    }
}
