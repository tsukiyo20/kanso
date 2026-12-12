//! Cross-device incremental sync snapshot & conflict-free merge.

use std::collections::HashMap;

use kanso_core::{
    Annotation, Book, BookId, BookSource, Bookmark, HighlightTone, Position, ReadingProgress,
    Result, now_ms,
};
use kanso_store::Store;
use serde::{Deserialize, Serialize};

/// Current wire format version for Kanso sync snapshots.
pub const SNAPSHOT_VERSION: u32 = 1;

/// Computes a path-independent cross-device matching key for `book`.
///
/// Local files live at different paths across macOS, iOS, Windows, Linux, and
/// Android, so books are matched by normalized format + title + author (or by
/// `provider:remote_id` for remote catalogs).
pub fn book_sync_key(book: &Book) -> String {
    match &book.source {
        BookSource::Remote {
            provider,
            remote_id,
            ..
        } => format!(
            "remote:{}:{}",
            provider.trim().to_ascii_lowercase(),
            remote_id.trim()
        ),
        BookSource::Local { .. } => {
            let title = book.title.trim().to_lowercase();
            let author = book
                .author
                .as_deref()
                .map(|a| a.trim().to_lowercase())
                .unwrap_or_default();
            format!(
                "local:{}:{}:{}",
                book.format.label().to_ascii_lowercase(),
                title,
                author
            )
        }
    }
}

/// Synced reading progress for one book.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncedProgress {
    /// Completion is explicit, since even a whole comic can be a single chapter.
    #[serde(default)]
    pub finished: bool,

    /// Cross-device book key.
    pub sync_key: String,
    /// Zero-based chapter index.
    pub chapter: usize,
    /// Reader position within the chapter.
    pub position: Position,
    /// Last-write timestamp in Unix milliseconds.
    pub updated_at: i64,
}

/// Synced bookmark for one book.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncedBookmark {
    /// Cross-device book key.
    pub sync_key: String,
    /// Zero-based chapter index.
    pub chapter: usize,
    /// Bookmark position within the chapter.
    pub position: Position,
    /// Preview label.
    pub label: String,
    /// Creation timestamp in Unix milliseconds.
    pub created_at: i64,
}

/// Synced highlight/note for one book.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncedAnnotation {
    /// Cross-device book key.
    pub sync_key: String,
    /// Zero-based chapter index.
    pub chapter: usize,
    /// Start UTF-16 offset.
    pub offset: u32,
    /// End UTF-16 offset.
    pub end_offset: u32,
    /// Saved excerpt.
    pub quote: String,
    /// Optional commentary.
    pub note: String,
    /// Highlight tint.
    pub color: HighlightTone,
    /// Creation timestamp in Unix milliseconds.
    pub created_at: i64,
    /// Last update timestamp in Unix milliseconds.
    pub updated_at: i64,
}

/// Synced series metadata for one book.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncedMetadata {
    /// Cross-device book key.
    pub sync_key: String,
    /// Optional series name.
    pub series: Option<String>,
    /// Optional 1-based volume index.
    pub series_index: Option<u32>,
}

/// Incremental sync snapshot exchanged over iCloud Drive or LAN peers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncSnapshot {
    /// Wire format version.
    pub version: u32,
    /// Originating device identifier.
    pub device_id: String,
    /// Human-readable device name.
    pub device_name: String,
    /// Snapshot creation time in Unix milliseconds.
    pub exported_at: i64,
    /// Reading progress entries.
    #[serde(default)]
    pub progress: Vec<SyncedProgress>,
    /// Bookmarks.
    #[serde(default)]
    pub bookmarks: Vec<SyncedBookmark>,
    /// Highlights and notes.
    #[serde(default)]
    pub annotations: Vec<SyncedAnnotation>,
    /// Series metadata entries.
    #[serde(default)]
    pub metadata: Vec<SyncedMetadata>,
}

/// Summary of changes applied during a sync merge.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SyncReport {
    /// Number of books whose reading progress advanced from remote data.
    pub progress_updated: usize,
    /// Number of new bookmarks imported.
    pub bookmarks_added: usize,
    /// Number of highlights/notes added or updated.
    pub annotations_merged: usize,
    /// Number of books whose series metadata was updated.
    pub metadata_updated: usize,
}

impl SyncReport {
    /// Total number of items updated locally.
    pub fn total_changes(self) -> usize {
        self.progress_updated
            + self.bookmarks_added
            + self.annotations_merged
            + self.metadata_updated
    }

    /// Accumulates another report into `self`.
    pub fn merge(&mut self, other: Self) {
        self.progress_updated += other.progress_updated;
        self.bookmarks_added += other.bookmarks_added;
        self.annotations_merged += other.annotations_merged;
        self.metadata_updated += other.metadata_updated;
    }
}

/// Exports the local library's syncable state into a [`SyncSnapshot`].
///
/// When `since_ms` is `Some(ts)`, only records updated at or after `ts` are
/// included for bandwidth-efficient incremental sync.
pub fn export_snapshot(
    store: &Store,
    device_id: &str,
    device_name: &str,
    since_ms: Option<i64>,
) -> Result<SyncSnapshot> {
    let library = store.load()?;
    let mut progress = Vec::new();
    let mut bookmarks = Vec::new();
    let mut annotations = Vec::new();
    let mut metadata = Vec::new();

    for book in library.books() {
        let key = book_sync_key(book);
        if let Some(p) = library.progress(&book.id)
            && since_ms.is_none_or(|since| p.updated_at >= since)
        {
            progress.push(SyncedProgress {
                sync_key: key.clone(),
                finished: p.finished,
                chapter: p.chapter,
                position: p.position,
                updated_at: p.updated_at,
            });
        }
        for mark in store.bookmarks(&book.id)? {
            if since_ms.is_none_or(|since| mark.created_at >= since) {
                bookmarks.push(SyncedBookmark {
                    sync_key: key.clone(),
                    chapter: mark.chapter,
                    position: mark.position,
                    label: mark.label,
                    created_at: mark.created_at,
                });
            }
        }
        for ann in store.annotations(&book.id)? {
            if since_ms.is_none_or(|since| ann.updated_at >= since) {
                annotations.push(SyncedAnnotation {
                    sync_key: key.clone(),
                    chapter: ann.chapter,
                    offset: ann.offset,
                    end_offset: ann.end_offset,
                    quote: ann.quote,
                    note: ann.note,
                    color: ann.color,
                    created_at: ann.created_at,
                    updated_at: ann.updated_at,
                });
            }
        }
        if book.series.is_some() {
            metadata.push(SyncedMetadata {
                sync_key: key,
                series: book.series.clone(),
                series_index: book.series_index,
            });
        }
    }

    Ok(SyncSnapshot {
        version: SNAPSHOT_VERSION,
        device_id: device_id.to_owned(),
        device_name: device_name.to_owned(),
        exported_at: now_ms(),
        progress,
        bookmarks,
        annotations,
        metadata,
    })
}

/// Applies a remote [`SyncSnapshot`] onto the local [`Store`] using idempotent,
/// conflict-free Last-Write-Wins rules.
pub fn apply_snapshot(store: &Store, snapshot: &SyncSnapshot) -> Result<SyncReport> {
    let library = store.load()?;
    let mut by_key: HashMap<String, BookId> = HashMap::new();
    for book in library.books() {
        by_key.insert(book_sync_key(book), book.id.clone());
    }

    let mut report = SyncReport::default();

    for remote in &snapshot.progress {
        let Some(book_id) = by_key.get(&remote.sync_key) else {
            continue;
        };
        let local_ts = library.progress(book_id).map_or(i64::MIN, |p| p.updated_at);
        if remote.updated_at > local_ts {
            store.set_progress(
                book_id,
                ReadingProgress {
                    finished: remote.finished,
                    chapter: remote.chapter,
                    position: remote.position,
                    updated_at: remote.updated_at,
                },
            )?;
            report.progress_updated += 1;
        }
    }

    for remote in &snapshot.bookmarks {
        let Some(book_id) = by_key.get(&remote.sync_key) else {
            continue;
        };
        let existing = store.bookmarks(book_id)?;
        let duplicate = existing
            .iter()
            .any(|b| b.chapter == remote.chapter && b.position == remote.position);
        if !duplicate {
            store.add_bookmark(&Bookmark {
                id: 0,
                book_id: book_id.clone(),
                chapter: remote.chapter,
                position: remote.position,
                label: remote.label.clone(),
                created_at: remote.created_at,
            })?;
            report.bookmarks_added += 1;
        }
    }

    for remote in &snapshot.annotations {
        let Some(book_id) = by_key.get(&remote.sync_key) else {
            continue;
        };
        let existing = store.annotations(book_id)?;
        if let Some(local) = existing.iter().find(|a| {
            a.chapter == remote.chapter && a.offset == remote.offset && a.quote == remote.quote
        }) {
            if remote.updated_at > local.updated_at
                && (remote.note != local.note || remote.color != local.color)
            {
                store.update_annotation(local.id, &remote.note, remote.color, remote.updated_at)?;
                report.annotations_merged += 1;
            }
        } else {
            store.add_annotation(&Annotation {
                id: 0,
                book_id: book_id.clone(),
                chapter: remote.chapter,
                offset: remote.offset,
                end_offset: remote.end_offset,
                quote: remote.quote.clone(),
                note: remote.note.clone(),
                color: remote.color,
                created_at: remote.created_at,
                updated_at: remote.updated_at,
            })?;
            report.annotations_merged += 1;
        }
    }

    for remote in &snapshot.metadata {
        let Some(book_id) = by_key.get(&remote.sync_key) else {
            continue;
        };
        let Some(mut book) = library.get(book_id).cloned() else {
            continue;
        };
        if book.series.is_none() && remote.series.is_some() {
            book.series = remote.series.clone();
            book.series_index = remote.series_index;
            store.upsert_book(&book)?;
            report.metadata_updated += 1;
        }
    }

    Ok(report)
}
