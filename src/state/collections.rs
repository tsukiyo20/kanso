//! User-created collections (custom reading lists) and library batch management.

use std::collections::HashSet;

use kanso_core::{BookId, now_ms};
use kanso_store::Collection;
use nsh_core::prelude::*;

use super::AppState;

impl AppState {
    // ── Custom Collections (书单) ─────────────────────────────────────────

    /// All user-defined collections, ordered by creation time.
    pub fn collections(&self) -> Vec<Collection> {
        self.collections.get()
    }

    /// Currently selected custom collection id, when filtering by a collection.
    pub fn active_collection(&self) -> Option<String> {
        self.active_collection.get()
    }

    /// Display name of the currently active collection, if any.
    pub fn active_collection_name(&self) -> Option<String> {
        let active = self.active_collection.get()?;
        self.collections
            .get()
            .into_iter()
            .find(|c| c.id == active)
            .map(|c| c.name)
    }

    /// Number of existing library books belonging to collection `id`.
    pub fn collection_count(&self, id: &str) -> usize {
        let library = self.library.get();
        self.collection_members.get().get(id).map_or(0, |set| {
            set.iter().filter(|b| library.get(b).is_some()).count()
        })
    }

    /// Filters the library to collection `id` (or clears collection filter if `None`).
    pub fn select_collection(&self, id: Option<String>) {
        self.active_collection.set(id);
        self.reset_selection();
    }

    /// Whether the inline "New Collection" input in the sidebar is expanded.
    pub fn collection_adding(&self) -> bool {
        self.collection_adding.get()
    }

    /// Toggles the inline "New Collection" input in the sidebar.
    pub fn toggle_collection_adding(&self) {
        let next = !self.collection_adding.get_untracked();
        if next {
            self.collection_draft.set(String::new());
        }
        self.collection_adding.set(next);
    }

    /// Current draft name in the "New Collection" input.
    pub fn collection_draft(&self) -> String {
        self.collection_draft.get()
    }

    /// Updates the draft name in the "New Collection" input.
    pub fn set_collection_draft(&self, value: &str) {
        self.collection_draft.set(value.to_owned());
    }

    /// Creates a new custom collection from `collection_draft` and selects it.
    pub fn submit_create_collection(&self) {
        let name = self.collection_draft.get_untracked().trim().to_owned();
        if name.is_empty() {
            self.collection_adding.set(false);
            return;
        }
        let now = now_ms();
        let id = format!("col-{now}");
        let collection = Collection {
            id: id.clone(),
            name,
            created_at: now,
        };
        if let Some(store) = self.store.as_ref()
            && let Err(error) = store.upsert_collection(&collection)
        {
            log::warn!("collection create: {error}");
            return;
        }
        self.collections.update(|list| list.push(collection));
        self.collection_draft.set(String::new());
        self.collection_adding.set(false);
        self.select_collection(Some(id));
    }

    /// Deletes collection `id` (books themselves remain in the library).
    pub fn delete_collection(&self, id: &str) {
        if let Some(store) = self.store.as_ref()
            && let Err(error) = store.delete_collection(id)
        {
            log::warn!("collection delete: {error}");
            return;
        }
        self.collections.update(|list| list.retain(|c| c.id != id));
        self.collection_members.update(|map| {
            map.remove(id);
        });
        if self.active_collection.get_untracked().as_deref() == Some(id) {
            self.active_collection.set(None);
            self.reset_selection();
        }
    }

    /// Whether `book_id` currently belongs to `collection_id`.
    pub fn book_in_collection(&self, collection_id: &str, book_id: &BookId) -> bool {
        self.collection_members
            .get()
            .get(collection_id)
            .is_some_and(|set| set.contains(book_id))
    }

    /// Toggles membership of `book_id` in `collection_id`.
    pub fn toggle_book_in_collection(&self, collection_id: &str, book_id: BookId) {
        let present = !self
            .collection_members
            .get_untracked()
            .get(collection_id)
            .is_some_and(|set| set.contains(&book_id));
        if let Some(store) = self.store.as_ref()
            && let Err(error) = store.set_book_in_collection(collection_id, &book_id, present)
        {
            log::warn!("collection member update: {error}");
            return;
        }
        self.collection_members.update(|map| {
            let set = map.entry(collection_id.to_owned()).or_default();
            if present {
                set.insert(book_id);
            } else {
                set.remove(&book_id);
            }
        });
    }

    // ── Library Batch Management (批量管理) ───────────────────────────────

    /// Whether the library is in multi-select batch management mode.
    pub fn batch_mode(&self) -> bool {
        self.batch_mode.get()
    }

    /// Toggles library batch management mode.
    pub fn toggle_batch_mode(&self) {
        if self.batch_mode.get_untracked() {
            self.exit_batch_mode();
        } else {
            self.dismiss_detail();
            self.sort_open.set(false);
            self.batch_selected.set(HashSet::new());
            self.batch_series_input.set(String::new());
            self.batch_author_input.set(String::new());
            self.batch_confirm_delete.set(false);
            self.batch_mode.set(true);
        }
    }

    /// Leaves library batch management mode and clears the multi-selection.
    pub fn exit_batch_mode(&self) {
        self.batch_mode.set(false);
        self.batch_selected.set(HashSet::new());
        self.batch_confirm_delete.set(false);
    }

    /// How many books are currently checked in batch mode.
    pub fn batch_selected_count(&self) -> usize {
        self.batch_selected.get().len()
    }

    /// Whether `book_id` is currently checked in batch mode.
    pub fn is_batch_selected(&self, book_id: &BookId) -> bool {
        self.batch_selected.get().contains(book_id)
    }

    /// Checks or unchecks `book_id` in batch mode.
    pub fn toggle_batch_select(&self, book_id: BookId) {
        self.batch_confirm_delete.set(false);
        self.batch_selected.update(|set| {
            if !set.remove(&book_id) {
                set.insert(book_id);
            }
        });
    }

    /// Selects every book currently visible under the active filter/search/collection.
    pub fn batch_select_all_visible(&self) {
        let library = self.library.get_untracked();
        let visible = self.visible_from(
            &library,
            &self.search.get_untracked(),
            self.filter.get_untracked(),
            self.sort.get_untracked(),
            self.view_mode.get_untracked(),
        );
        self.batch_confirm_delete.set(false);
        self.batch_selected
            .set(visible.into_iter().map(|b| b.id).collect());
    }

    /// Clears all checked books while staying in batch mode.
    pub fn batch_clear_selection(&self) {
        self.batch_confirm_delete.set(false);
        self.batch_selected.set(HashSet::new());
    }

    /// Current series name draft in the batch metadata bar.
    pub fn batch_series_input(&self) -> String {
        self.batch_series_input.get()
    }

    /// Updates the series name draft in the batch metadata bar.
    pub fn set_batch_series_input(&self, value: &str) {
        self.batch_series_input.set(value.to_owned());
    }

    /// Current author draft in the batch metadata bar.
    pub fn batch_author_input(&self) -> String {
        self.batch_author_input.get()
    }

    /// Updates the author draft in the batch metadata bar.
    pub fn set_batch_author_input(&self, value: &str) {
        self.batch_author_input.set(value.to_owned());
    }

    /// Applies non-empty series and/or author fields to every selected book.
    pub fn batch_apply_metadata(&self) {
        let ids = self.batch_selected.get_untracked();
        if ids.is_empty() {
            return;
        }
        let series = self.batch_series_input.get_untracked().trim().to_owned();
        let author = self.batch_author_input.get_untracked().trim().to_owned();
        if series.is_empty() && author.is_empty() {
            return;
        }
        let mut library = self.library.get_untracked();
        let mut updated = Vec::new();
        for id in &ids {
            if let Some(mut book) = library.get(id).cloned() {
                if !series.is_empty() {
                    book.series = Some(series.clone());
                }
                if !author.is_empty() {
                    book.author = Some(author.clone());
                }
                library.upsert(book.clone());
                updated.push(book);
            }
        }
        self.library.set(library);
        for book in &updated {
            self.save_book(book);
        }
        self.batch_series_input.set(String::new());
        self.batch_author_input.set(String::new());
        self.notice.set(Some(
            t!("library.batch_updated", count = updated.len())
                .to_string()
                .into(),
        ));
    }

    /// Adds every checked book to collection `collection_id`.
    pub fn batch_add_to_collection(&self, collection_id: &str) {
        let ids = self.batch_selected.get_untracked();
        if ids.is_empty() {
            return;
        }
        if let Some(store) = self.store.as_ref() {
            for id in &ids {
                let _ = store.set_book_in_collection(collection_id, id, true);
            }
        }
        self.collection_members.update(|map| {
            let set = map.entry(collection_id.to_owned()).or_default();
            for id in &ids {
                set.insert(id.clone());
            }
        });
        self.notice.set(Some(
            t!("library.batch_added_collection", count = ids.len())
                .to_string()
                .into(),
        ));
    }

    /// Whether the batch action bar is asking for delete confirmation.
    pub fn batch_confirm_delete(&self) -> bool {
        self.batch_confirm_delete.get()
    }

    /// Arms two-step confirmation for deleting checked books.
    pub fn arm_batch_delete(&self) {
        if !self.batch_selected.get_untracked().is_empty() {
            self.batch_confirm_delete.set(true);
        }
    }

    /// Cancels two-step confirmation for deleting checked books.
    pub fn cancel_batch_delete(&self) {
        self.batch_confirm_delete.set(false);
    }

    /// Removes every checked book from the library and exits batch mode.
    pub fn confirm_batch_delete(&self) {
        let ids: Vec<BookId> = self.batch_selected.get_untracked().into_iter().collect();
        if ids.is_empty() {
            return;
        }
        let count = ids.len();
        for id in ids {
            self.remove_book(&id);
        }
        self.exit_batch_mode();
        self.notice.set(Some(
            t!("library.batch_removed", count = count)
                .to_string()
                .into(),
        ));
    }
}
