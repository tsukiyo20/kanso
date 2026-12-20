//! Shelf filtering, selection, detail sheet, metadata editing, and book lifecycle.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use kanso_ai::TranslationDisplayMode;
use kanso_core::{
    Annotation, Book, BookId, BookSource, HighlightTone, Library, Position, ReadingProgress, Sort,
    now_ms,
};
use kanso_formats::ImportedBook;
use nsh_core::file_dialog::{FileFilter, OpenDialog};
use nsh_core::prelude::*;

use crate::comic::ComicMode;
use crate::preferences::{AppearanceMode, Language, ViewMode};

use super::helpers::{file_uri_to_path, group_volumes, matches, safe_filename, visible_in};
use super::{
    AppState, ContentsTab, DetailPhase, HeroFlight, Opened, Screen, ShelfFilter, SourceAuthMode,
};

impl AppState {
    // -----------------------------------------------------------------------
    // Store actions
    //
    // A view calls one of these; it never writes a field. Each action owns its
    // invariants (for example, a new filter resets the selection).

    /// Shows only `filter`'s books, at the first one.
    pub fn set_filter(&self, filter: ShelfFilter) {
        self.active_collection.set(None);
        self.filter.set(filter);
        self.reset_selection();
    }

    /// Orders the shelf by `sort` and closes the sort menu.
    pub fn choose_sort(&self, sort: Sort) {
        self.sort_open.set(false);
        self.sort.set(sort);
        self.reset_selection();
    }

    /// Opens or closes the sort menu.
    pub fn set_sort_menu_open(&self, open: bool) {
        self.sort_open.set(open);
    }

    /// Replaces the search text and returns to the first result.
    pub fn set_search(&self, query: String) {
        self.search.set(query);
        self.reset_selection();
    }

    /// Clears the search and shows every book again.
    pub fn clear_library_filters(&self) {
        self.active_collection.set(None);
        self.search.set(String::new());
        self.filter.set(ShelfFilter::All);
        self.reset_selection();
    }

    /// Records whether the search field holds the keyboard focus.
    pub fn search_focus_changed(&self, focused: bool) {
        self.search_focused.set(focused);
    }

    /// Updates the search text inside the Sources sheet.
    pub fn set_source_search(&self, query: &str) {
        self.source_search.set(query.to_owned());
    }

    /// Updates the URL field of the "Add Source" form.
    pub fn set_source_url_input(&self, url: &str) {
        self.source_url_input.set(url.to_owned());
        self.source_add_error.set(None);
        self.source_add_login_url.set(None);
    }

    /// Updates the optional custom name field of the "Add Source" form.
    pub fn set_source_name_input(&self, name: &str) {
        self.source_name_input.set(name.to_owned());
    }

    /// Selects the authentication mode in the "Add Source" form.
    pub fn set_source_auth_mode(&self, mode: SourceAuthMode) {
        if self.source_auth_mode.get_untracked() != mode {
            self.source_auth_mode.set(mode);
            self.source_add_error.set(None);
            self.source_add_login_url.set(None);
        }
    }

    /// Updates the optional HTTP Basic Auth username field.
    pub fn set_source_user_input(&self, username: &str) {
        self.source_user_input.set(username.to_owned());
    }

    /// Updates the optional HTTP Basic Auth password field.
    pub fn set_source_pass_input(&self, password: &str) {
        self.source_pass_input.set(password.to_owned());
    }

    /// Updates the Bearer token field of the "Add Source" form.
    pub fn set_source_token_input(&self, token: &str) {
        self.source_token_input.set(token.to_owned());
    }

    /// Updates the custom header name field of the "Add Source" form.
    pub fn set_source_header_name_input(&self, name: &str) {
        self.source_header_name_input.set(name.to_owned());
    }

    /// Updates the custom header value field of the "Add Source" form.
    pub fn set_source_header_value_input(&self, value: &str) {
        self.source_header_value_input.set(value.to_owned());
    }

    /// Opens an `http://` or `https://` URL in the user's default system browser
    /// (for interactive sign-in / CAPTCHA verification on external sources).
    pub fn open_external_url(&self, url: String) {
        if !url.starts_with("http://") && !url.starts_with("https://") {
            return;
        }
        Owner::detached().run(move || {
            spawn(async move {
                if !open_url(url.clone()).await {
                    log::warn!("open_url: could not open {url}");
                }
            });
        });
    }

    /// Dismisses the reader's current notice.
    pub fn dismiss_notice(&self) {
        self.notice.set(None);
    }

    /// The shelf's books: those matching the search and filter, in the
    /// chosen order.
    pub fn visible_books(&self) -> Vec<Book> {
        let library = self.library.get();
        let _active_col = self.active_collection.get();
        let _members = self.collection_members.get();
        self.visible_from(
            &library,
            &self.search.get(),
            self.filter.get(),
            self.sort.get(),
            self.view_mode.get(),
        )
    }

    /// The visible books from values already read, so a caller can choose
    /// tracked or untracked reads.
    pub(super) fn visible_from(
        &self,
        library: &Library,
        query: &str,
        filter: ShelfFilter,
        sort: Sort,
        mode: ViewMode,
    ) -> Vec<Book> {
        let active_col = self.active_collection.get_untracked();
        let members = active_col
            .as_deref()
            .and_then(|cid| self.collection_members.get_untracked().get(cid).cloned());
        let exact_series = !query.trim().is_empty()
            && library
                .books()
                .any(|b| b.series.as_deref() == Some(query.trim()));
        let mut books: Vec<_> = library
            .sorted(if exact_series { Sort::Title } else { sort })
            .into_iter()
            .filter(|book| {
                let in_collection = members.as_ref().is_none_or(|set| set.contains(&book.id));
                let matches_scope = if active_col.is_some() {
                    in_collection
                } else {
                    visible_in(filter, book)
                };
                (if exact_series {
                    book.series.as_deref() == Some(query.trim())
                } else {
                    matches(book, query)
                }) && matches_scope
            })
            .cloned()
            .collect();
        if mode == ViewMode::Shelf {
            group_volumes(&mut books);
        }
        books
    }

    /// The selected place, read for a one-shot layout choice. Changes to the
    /// selection do not rebuild the shelf stage: the native scroll owns
    /// that, and this is only its starting position.
    pub fn selected_index_untracked(&self) -> usize {
        let library = self.library.get_untracked();
        let books = self.visible_from(
            &library,
            &self.search.get_untracked(),
            self.filter.get_untracked(),
            self.sort.get_untracked(),
            self.view_mode.get_untracked(),
        );
        let len = books.len();
        if len == 0 {
            0
        } else {
            self.selected.get_untracked().min(len - 1)
        }
    }

    /// How many books a filter holds, whatever the search says.
    pub fn filter_count(&self, filter: ShelfFilter) -> usize {
        self.library
            .get()
            .books()
            .filter(|book| visible_in(filter, book))
            .count()
    }

    /// The selected book's place in the visible list, clamped when a
    /// filter or a search shrank the list under it.
    pub fn selected_index(&self) -> usize {
        let len = self.visible_books().len();
        if len == 0 {
            0
        } else {
            self.selected.get().min(len - 1)
        }
    }

    /// The book in front on the shelf, and the reader's place in it.
    pub fn selected_book(&self) -> Option<(Book, Option<ReadingProgress>)> {
        let books = self.visible_books();
        let book = books.get(self.selected_index())?.clone();
        let progress = self.library.get().progress(&book.id).copied();
        Some((book, progress))
    }

    /// Puts the book at `index` in front.
    pub fn select(&self, index: usize) {
        let len = self.visible_books().len();
        if len == 0 {
            return;
        }
        let index = index.min(len - 1);
        if self.selected.get_untracked() != index {
            self.selected.set(index);
        }
    }

    /// Moves the focus `delta` books along the shelf, stopping cleanly at its ends.
    pub fn select_relative(&self, delta: isize) {
        let len = self.visible_books().len();
        if len == 0 {
            return;
        }
        let current = self.selected_index() as isize;
        let next = (current + delta).clamp(0, (len - 1) as isize) as usize;
        self.select(next);
    }

    /// Puts `id` in front, when it is on the shelf.
    pub fn select_book(&self, id: &BookId) {
        if let Some(index) = self.visible_books().iter().position(|book| &book.id == id) {
            self.select(index);
        }
    }

    /// Forgets the selection after the shelf's contents changed.
    pub fn reset_selection(&self) {
        if self.selected.get_untracked() != 0 {
            self.selected.set(0);
        }
    }

    /// Shows the book-detail sheet, focusing its close button once it is
    /// in place.
    pub fn open_detail(&self) {
        if self.detail_open.get_untracked() {
            return;
        }
        self.hero.set(None);
        self.detail_menu_open.set(false);
        self.detail_confirm_remove.set(false);
        self.detail_phase.set(DetailPhase::Opening);
        self.detail_open.set(true);
        // One frame at the sheet's starting scale and opacity, then the
        // transition to rest.
        let state = self.clone();
        set_timeout(Duration::from_millis(16), move || {
            if state.detail_open.get_untracked()
                && state.detail_phase.get_untracked() == DetailPhase::Opening
            {
                state.detail_phase.set(DetailPhase::Open);
            }
        });
        let state = self.clone();
        let delay = if reduce_motion() { 130 } else { 260 };
        set_timeout(Duration::from_millis(delay), move || {
            if state.detail_open.get_untracked()
                && state.detail_phase.get_untracked() == DetailPhase::Open
            {
                state.detail_close.focus();
            }
        });
    }

    /// The sheet's cover, for the cover flight the detail sheet measures.
    pub fn detail_cover(&self) -> ElementRef {
        self.detail_cover
    }

    /// The cover flight in progress, if any.
    pub fn hero(&self) -> Option<HeroFlight> {
        self.hero.get()
    }

    /// Opens the detail sheet with the shelf's cover flying into its cover.
    /// The target is measured once the sheet has laid out; until then the
    /// sheet is already in place underneath.
    pub fn open_detail_hero(&self, source: (f32, f32, f32, f32)) {
        if self.detail_open.get_untracked() || reduce_motion() {
            self.open_detail();
            return;
        }
        let Some((book, _)) = self.selected_book() else {
            return;
        };
        self.open_detail();
        self.hero.set(Some(HeroFlight {
            book,
            source,
            target: None,
        }));
        let state = self.clone();
        set_timeout(Duration::from_millis(50), move || {
            if !state.detail_open.get_untracked() {
                return;
            }
            let state = state.clone();
            spawn(async move {
                if let Some(measured) = state.detail_cover.measure().await {
                    let rect = (
                        measured.page.x.0,
                        measured.page.y.0,
                        measured.frame.size.width.0,
                        measured.frame.size.height.0,
                    );
                    state.hero.update(|flight| {
                        if let Some(flight) = flight {
                            flight.target = Some(rect);
                        }
                    });
                }
            });
        });
        let state = self.clone();
        set_timeout(Duration::from_millis(460), move || {
            if state.hero.get_untracked().is_some() {
                state.hero.set(None);
            }
        });
    }

    /// Closes the book-detail sheet, giving the keyboard focus back to the
    /// control that opened it.
    pub fn close_detail(&self) {
        if !self.detail_open.get_untracked()
            || self.detail_phase.get_untracked() == DetailPhase::Closing
        {
            return;
        }
        self.detail_phase.set(DetailPhase::Closing);
        self.detail_menu_open.set(false);
        self.detail_confirm_remove.set(false);
        self.detail_editing.set(false);
        self.hero.set(None);
        let state = self.clone();
        let delay = if reduce_motion() { 120 } else { 170 };
        set_timeout(Duration::from_millis(delay), move || {
            if state.detail_phase.get_untracked() == DetailPhase::Closing {
                state.detail_open.set(false);
                state.detail_phase.set(DetailPhase::Closed);
                state.detail_trigger.focus();
            }
        });
    }

    /// Closes the sheet at once, without handing the focus back: the reader
    /// is about to take the screen.
    pub fn dismiss_detail(&self) {
        self.detail_open.set(false);
        self.detail_menu_open.set(false);
        self.detail_confirm_remove.set(false);
        self.detail_editing.set(false);
        self.detail_phase.set(DetailPhase::Closed);
        self.hero.set(None);
    }

    /// Whether the book-detail sheet's `···` menu is open.
    pub fn detail_menu_open(&self) -> bool {
        self.detail_menu_open.get()
    }

    /// Sets whether the book-detail sheet's `···` menu is open.
    pub fn set_detail_menu_open(&self, open: bool) {
        self.detail_menu_open.set(open);
    }

    /// Whether the book-detail sheet is in inline metadata-editing mode.
    pub fn detail_editing(&self) -> bool {
        self.detail_editing.get()
    }

    /// Draft title in the metadata editor.
    pub fn edit_title(&self) -> String {
        self.edit_title.get()
    }

    /// Updates the draft title in the metadata editor.
    pub fn set_edit_title(&self, value: &str) {
        self.edit_title.set(value.to_owned());
    }

    /// Draft author in the metadata editor.
    pub fn edit_author(&self) -> String {
        self.edit_author.get()
    }

    /// Updates the draft author in the metadata editor.
    pub fn set_edit_author(&self, value: &str) {
        self.edit_author.set(value.to_owned());
    }

    /// Draft series name in the metadata editor.
    pub fn edit_series(&self) -> String {
        self.edit_series.get()
    }

    /// Updates the draft series name in the metadata editor.
    pub fn set_edit_series(&self, value: &str) {
        self.edit_series.set(value.to_owned());
    }

    /// Draft volume number string in the metadata editor.
    pub fn edit_series_index(&self) -> String {
        self.edit_series_index.get()
    }

    /// Updates the draft volume number string in the metadata editor.
    pub fn set_edit_series_index(&self, value: &str) {
        self.edit_series_index.set(value.to_owned());
    }

    /// Enters inline metadata editing for the currently selected book.
    pub fn begin_edit_metadata(&self) {
        let Some((book, _)) = self.selected_book() else {
            return;
        };
        self.detail_menu_open.set(false);
        self.detail_confirm_remove.set(false);
        self.edit_title.set(book.title);
        self.edit_author.set(book.author.unwrap_or_default());
        self.edit_series.set(book.series.unwrap_or_default());
        self.edit_series_index
            .set(book.series_index.map(|n| n.to_string()).unwrap_or_default());
        self.detail_editing.set(true);
    }

    /// Exits inline metadata editing without saving.
    pub fn cancel_edit_metadata(&self) {
        self.detail_editing.set(false);
    }

    /// Saves the edited metadata for the currently selected book to SQLite.
    pub fn save_edit_metadata(&self) {
        let Some((mut book, _)) = self.selected_book() else {
            self.detail_editing.set(false);
            return;
        };
        let title = self.edit_title.get_untracked().trim().to_owned();
        if !title.is_empty() {
            book.title = title;
        }
        let author = self.edit_author.get_untracked().trim().to_owned();
        book.author = (!author.is_empty()).then_some(author);
        let series = self.edit_series.get_untracked().trim().to_owned();
        let series_index = self
            .edit_series_index
            .get_untracked()
            .trim()
            .parse::<u32>()
            .ok()
            .filter(|&n| n > 0);
        book = book.with_series(series, series_index);

        let mut library = self.library.get_untracked();
        library.upsert(book.clone());
        self.library.set(library);
        self.save_book(&book);
        self.detail_editing.set(false);
    }

    pub fn volumes(&self, series: &str) -> Vec<(Book, Option<(u32, u32)>)> {
        self.library
            .get()
            .volumes(series)
            .into_iter()
            .map(|(book, gap)| (book.clone(), gap))
            .collect()
    }

    /// Filters the library to show all volumes in `series` and closes the detail sheet.
    pub fn filter_by_series(&self, series: &str) {
        self.search.set(series.to_owned());
        self.filter.set(ShelfFilter::All);
        self.selected.set(0);
        self.close_detail();
    }

    /// Whether the book-detail sheet is confirming book removal.
    pub fn detail_confirm_remove(&self) -> bool {
        self.detail_confirm_remove.get()
    }

    /// Switches the detail sheet footer into remove-confirmation state.
    pub fn arm_remove_book(&self) {
        self.detail_menu_open.set(false);
        self.detail_confirm_remove.set(true);
    }

    /// Cancels remove confirmation inside the detail sheet.
    pub fn cancel_remove_book(&self) {
        self.detail_confirm_remove.set(false);
    }

    /// Marks `id` as finished by setting its progress to its last chapter.
    pub fn mark_book_finished(&self, id: &BookId) {
        self.detail_menu_open.set(false);
        let Some(book) = self.library.get_untracked().get(id).cloned() else {
            return;
        };
        let last = book.chapter_count.saturating_sub(1);
        let mut progress = self
            .library
            .get_untracked()
            .progress(id)
            .copied()
            .unwrap_or_else(|| ReadingProgress::text(last, 0, now_ms()));
        progress.updated_at = now_ms();
        progress.finished = true;
        let mut library = self.library.get_untracked();
        if library.set_progress(id, progress) {
            self.library.set(library);
            if let Some(store) = self.store.as_ref()
                && let Err(error) = store.set_progress(id, progress)
            {
                log::warn!("progress: {error}");
            }
            self.notice.set(Some(
                t!("notice.marked_finished", title = book.title)
                    .to_string()
                    .into(),
            ));
        }
    }

    /// Clears reading progress for `id`, returning it to unread.
    pub fn reset_book_progress(&self, id: &BookId) {
        self.detail_menu_open.set(false);
        let Some(book) = self.library.get_untracked().get(id).cloned() else {
            return;
        };
        let mut library = self.library.get_untracked();
        if library.clear_progress(id) {
            self.library.set(library);
            if let Some(store) = self.store.as_ref()
                && let Err(error) = store.clear_progress(id)
            {
                log::warn!("progress: {error}");
            }
            self.notice.set(Some(
                t!("notice.progress_reset", title = book.title)
                    .to_string()
                    .into(),
            ));
        }
    }

    /// Removes `id` from the library, SQLite store and cached covers.
    pub fn remove_book(&self, id: &BookId) {
        let mut library = self.library.get_untracked();
        let Some(book) = library.remove(id) else {
            return;
        };
        self.dismiss_detail();
        self.library.set(library);
        self.collection_members.update(|map| {
            for set in map.values_mut() {
                set.remove(id);
            }
        });
        self.batch_selected.update(|set| {
            set.remove(id);
        });
        self.excerpts.borrow_mut().remove(id);
        self.catalogs.borrow_mut().remove(id);
        if let Some(covers) = self.covers.as_ref() {
            covers.remove(id);
        }
        if let Some(store) = self.store.as_ref()
            && let Err(error) = store.remove_book(id)
        {
            log::warn!("remove book: {error}");
        }
        let remaining = self.visible_books().len();
        if remaining == 0 {
            self.selected.set(0);
        } else {
            let current = self.selected.get_untracked();
            if current >= remaining {
                self.selected.set(remaining - 1);
            }
        }
        self.notice.set(Some(
            t!("notice.removed", title = book.title).to_string().into(),
        ));
    }

    /// Shows the settings sheet.
    pub fn open_settings(&self) {
        self.sort_open.set(false);
        self.settings_open.set(true);
        let close = self.settings_close;
        set_timeout(Duration::from_millis(30), move || close.focus());
    }

    /// Hides the settings sheet.
    pub fn close_settings(&self) {
        self.settings_open.set(false);
    }

    /// Shows the developer UI gallery.
    pub fn toggle_gallery(&self) {
        self.gallery_open.set(!self.gallery_open.get_untracked());
    }

    /// Hides the developer UI gallery.
    pub fn close_gallery(&self) {
        self.gallery_open.set(false);
    }

    /// Makes the app speak `language`, and remembers it.
    pub fn set_language(&self, language: Language) {
        self.language.set(language);
        language.apply();
        self.remember("language", language.key());
    }

    /// Draws the app in `appearance`, and remembers it.
    pub fn set_appearance(&self, appearance: AppearanceMode) {
        self.appearance.set(appearance);
        appearance.apply();
        self.remember("appearance", appearance.key());
    }

    /// Shows the library as `mode`, and remembers it.
    pub fn set_view_mode(&self, mode: ViewMode) {
        if self.view_mode.get_untracked() == mode {
            return;
        }
        // A view switch happens behind a sheet only from "Show on Shelf";
        // close that sheet at once, so its key trap cannot outlive the view.
        self.dismiss_detail();
        self.sort_open.set(false);
        let selected = self.selected_book().map(|(b, _)| b.id);
        self.view_mode.set(mode);
        if let Some(id) = selected {
            self.select_book(&id);
        }
        self.remember("library_view", mode.key());
    }

    /// Switches between the cover catalogue and the physical shelf.
    pub fn toggle_view_mode(&self) {
        let next = match self.view_mode.get_untracked() {
            ViewMode::Catalog => ViewMode::Shelf,
            ViewMode::Shelf => ViewMode::Catalog,
        };
        self.set_view_mode(next);
    }

    /// Saves one preference in the library database.
    pub(super) fn remember(&self, key: &str, value: &str) {
        let Some(store) = self.store.as_ref() else {
            return;
        };
        if let Err(error) = store.set_setting(key, value) {
            log::warn!("preference {key}: {error}");
        }
    }

    /// The book the reader was last in, and how far, when one was started.
    pub fn continue_reading(&self) -> Option<(Book, ReadingProgress)> {
        let library = self.library.get();
        let (book, progress) = library.in_progress().into_iter().next()?;
        Some((book.clone(), *progress))
    }

    pub fn monthly_days(&self) -> [u8; 12] {
        self.store
            .as_ref()
            .and_then(|s| s.monthly_days(now_ms()).ok())
            .unwrap_or_default()
    }

    pub fn reading_stats(&self, book: Option<&BookId>) -> kanso_store::ReadingStats {
        self.store
            .as_ref()
            .and_then(|s| s.reading_stats(book, now_ms()).ok())
            .unwrap_or_default()
    }

    pub(super) fn record_activity(&self, finished: bool) {
        let (Some(store), Some(o)) = (&self.store, self.opened.get_untracked()) else {
            return;
        };
        let now = Instant::now();
        let previous = self.last_activity.replace(Some(now));
        let elapsed = previous.map_or(0, |t| now.duration_since(t).as_millis() as i64);
        if let Err(e) =
            store.record_activity(&o.book.id, now_ms(), elapsed, previous.is_none(), finished)
        {
            log::warn!("reading activity: {e}");
        }
    }

    pub fn ending_open(&self) -> bool {
        self.ending.get()
    }
    pub fn dismiss_ending(&self) {
        self.ending.set(false);
    }
    pub fn next_book(&self) -> Option<Book> {
        let opened = self.opened.get()?;
        self.library.get().next_volume(&opened.book.id).cloned()
    }
    pub fn reflect(&self) {
        self.dismiss_ending();
        if self.current_is_comic() {
            let comic = self.comic.get_untracked();
            let page = if comic.mode == ComicMode::Strip {
                self.strip_page.get()
            } else {
                comic.page
            };
            self.open_note_composer_for_comic_page(page);
        } else {
            if self.showing_translation() {
                self.note_range
                    .set(Some((self.original_anchor(), self.original_anchor())));
                self.note_quote.set(String::new());
                self.note_draft.set(String::new());
                self.note_color.set(HighlightTone::Yellow);
                self.note_composer_open.set(true);
            } else {
                self.open_note_composer();
            }
        }
    }

    /// Shows the shelf.
    pub fn close(&self) {
        self.stop_speech();
        if !self.ending.get_untracked() {
            self.record_activity(false);
        }
        self.last_activity.set(None);
        self.ending.set(false);
        self.next_open_token();
        self.dismiss_detail();
        self.search_focused.set(false);
        self.opened.set(None);
        self.pagination.update(|pagination| pagination.clear());
        self.clear_comic();
        self.comic_cache.borrow_mut().clear();
        self.contents.set(false);
        self.contents_tab.set(ContentsTab::Chapters);
        self.bookmarks.set(Vec::new());
        self.annotations.set(Vec::new());
        self.note_composer_open.set(false);
        self.note_range.set(None);
        self.active_note_preview.set(None);
        self.active_footnote.set(None);
        self.comic_selection.set(None);
        self.text_selection.set(None);
        self.selection_anchor.set(None);
        *self.text_geometry.borrow_mut() = None;
        self.clear_notice();
        self.reader_search_open.set(false);
        self.reader_search_query.set(String::new());
        self.reader_search_hits.set(Vec::new());
        self.lightbox.set(None);
        self.typography_open.set(false);
        self.reader_immersive.set(false);
        self.ai_panel_open.set(false);
        self.ai_recap_open.set(false);
        self.ai_recap_text.set(None);
        self.ai_error.set(None);
        self.ai_busy.set(false);
        self.translation_mode.set(TranslationDisplayMode::Off);
        self.translated_chapter.set(None);
        self.comic_bubbles.set(HashMap::new());
        self.comic_peek_original.set(false);
        self.book_glossary.set(Vec::new());
        self.glossary_src_input.set(String::new());
        self.glossary_dst_input.set(String::new());
        self.ai_token.set(self.ai_token.get().wrapping_add(1));
        self.screen.set(Screen::Library);
    }

    /// The next open's token: a late answer for an earlier one is dropped.
    pub(super) fn next_open_token(&self) -> u64 {
        let token = self.open_token.get() + 1;
        self.open_token.set(token);
        token
    }

    /// Opens `id`: shows the reader at once and reads the file behind it.
    pub fn open(&self, id: BookId) {
        self.open_at_place(id, None);
    }

    pub fn journal_open(&self) -> bool {
        self.journal.get()
    }
    pub fn dismiss_journal(&self) {
        self.journal.set(false);
        self.journal_rows.set(Rc::new(Vec::new()));
    }

    pub fn show_journal(&self) {
        self.journal.set(true);
        let Some(store) = self.store.clone() else {
            return;
        };
        let state = self.clone();
        Owner::detached().run(move || {
            spawn(async move {
                let rows = blocking(move || -> kanso_core::Result<Vec<(String, Annotation)>> {
                    let library = store.load()?;
                    let mut entries = Vec::new();
                    for book in library.books() {
                        for a in store.annotations(&book.id)? {
                            entries.push((book.title.clone(), a));
                        }
                    }
                    entries.sort_by_key(|(_, a)| std::cmp::Reverse(a.updated_at));
                    Ok(entries)
                })
                .await;
                if !state.journal.get_untracked() {
                    return;
                }
                match rows {
                    Ok(Ok(rows)) => state.journal_rows.set(Rc::new(rows)),
                    Ok(Err(e)) => {
                        state.dismiss_journal();
                        state.notice.set(Some(e.to_string().into()));
                    }
                    Err(e) => {
                        state.dismiss_journal();
                        state.notice.set(Some(e.to_string().into()));
                    }
                }
            })
        });
    }

    pub fn journal_entries(&self) -> Rc<Vec<(String, Annotation)>> {
        self.journal_rows.get()
    }

    pub fn open_entry(&self, a: &Annotation) {
        let Some(book) = self.library.get_untracked().get(&a.book_id).cloned() else {
            return;
        };
        self.dismiss_journal();
        let position = if book.format.media() == kanso_core::MediaKind::Comic {
            ReadingProgress::page(a.chapter, a.offset as usize, now_ms())
        } else {
            ReadingProgress::text(a.chapter, a.offset as usize, now_ms())
        };
        self.open_at_place(a.book_id.clone(), Some(position));
    }

    pub(super) fn open_at_place(&self, id: BookId, place: Option<ReadingProgress>) {
        self.stop_speech();
        self.search_focused.set(false);
        let Some(book) = self.library.get_untracked().get(&id).cloned() else {
            return;
        };
        let progress = place.or_else(|| self.library.get_untracked().progress(&id).copied());
        let chapter = progress.map_or(0, |progress| progress.chapter);
        let token = self.next_open_token();
        let (offset, comic_page) = match progress.map(|progress| progress.position) {
            Some(Position::Text { utf16_offset }) => {
                (u32::try_from(utf16_offset).unwrap_or(u32::MAX), 0)
            }
            Some(Position::Page { index }) => (0, index),
            None => (0, 0),
        };

        let mut library = self.library.get_untracked();
        library.touch(&id, now_ms());
        self.library.set(library);
        if let Some(book) = self.library.get_untracked().get(&id).cloned() {
            self.save_book(&book);
        }

        // The chapter is laid out after the file is read; until then the
        // pagination only remembers where to open.
        self.pagination
            .update(|pagination| pagination.open_at(offset));
        self.comic.update(|comic| {
            comic.page = comic_page;
            comic.zoom = 1.0;
            comic.pan = (0.0, 0.0);
        });
        self.clear_comic();
        self.comic_cache.borrow_mut().clear();
        self.opened.set(None);
        self.load_book_notes(&id);
        self.restore_layout(&id);
        self.load_book_ai_state(&id);
        self.notice.set(None);
        self.screen.set(Screen::Reader);

        let BookSource::Local { path } = book.source.clone() else {
            if let BookSource::Remote {
                provider,
                remote_id,
                url,
            } = book.source.clone()
            {
                self.open_remote(book, provider, remote_id, url, chapter, token);
            }
            return;
        };
        let label = book.title.clone();
        let state = self.clone();
        // Under a detached owner: the task outlives the press that made it
        // (an owner's tasks end with it, and the library's view goes when
        // the reader shows).
        Owner::detached().run(move || {
            spawn(async move {
                match blocking(move || kanso_formats::import(&path)).await {
                    Ok(Ok(mut imported)) => {
                        if token != state.open_token.get() {
                            return;
                        }
                        let Some(metadata) = state
                            .library
                            .get_untracked()
                            .get(&imported.book.id)
                            .cloned()
                        else {
                            return;
                        };
                        imported.book.series = metadata.series;
                        imported.book.series_index = metadata.series_index;
                        imported.book.title = metadata.title;
                        imported.book.author = metadata.author;
                        // A library entry from before covers were kept gets
                        // its cover the first time the book is opened.
                        let id = imported.book.id.clone();
                        let missing = state
                            .library
                            .get_untracked()
                            .get(&id)
                            .is_some_and(|book| book.cover.is_none());
                        if missing
                            && let Some(cover) = imported.cover.as_ref()
                            && let Some(path) = state.store_cover(&id, cover)
                        {
                            let mut library = state.library.get_untracked();
                            library.set_cover(&id, Some(path));
                            state.library.set(library);
                            if let Some(book) = state.library.get_untracked().get(&id).cloned() {
                                state.save_book(&book);
                            }
                        }
                        state.opened.set(Some(Opened::new(imported, chapter)));
                        state.record_activity(false);
                        state.refresh_chapter_ai_cache();
                        if state.current_is_comic() {
                            state.show_comic();
                        }
                    }
                    Ok(Err(error)) => {
                        log::warn!("kanso: import failed: {error}");
                        state.notice.set(Some(
                            t!("notice.open_failed", title = label, error = error)
                                .to_string()
                                .into(),
                        ));
                    }
                    Err(error) => {
                        log::warn!("kanso: task failed: {error}");
                        state.notice.set(Some(format!("{label}: {error}").into()));
                    }
                }
            });
        });
    }

    /// Create a separate cleaned TXT edition, keeping old progress intact.
    pub fn clean_text_copy(&self, book: Book) {
        self.close_detail();
        let (Some(dir), Some(source)) = (self.downloads_dir.clone(), book.source.path().cloned())
        else {
            return;
        };
        let title = format!("{} · {}", book.title, t!("library.clean_suffix"));
        let path = dir.join(format!(
            "{}-{}.txt",
            safe_filename(&title, book.id.as_str()),
            now_ms()
        ));
        let state = self.clone();
        Owner::detached().run(move || {
            spawn(async move {
                match blocking(move || -> kanso_core::Result<ImportedBook> {
                    std::fs::create_dir_all(dir)?;
                    kanso_formats::clean_copy(&source, &path)
                })
                .await
                {
                    Ok(Ok(mut copy)) => {
                        copy.book.title = title;
                        copy.book.author = book.author;
                        copy.book.series = None;
                        copy.book.series_index = None;
                        state.save_book(&copy.book);
                        let id = copy.book.id.clone();
                        state.library.update(|lib| {
                            lib.upsert(copy.book);
                        });
                        state.clear_library_filters();
                        state.select_book(&id);
                    }
                    Ok(Err(e)) => state.notice.set(Some(e.to_string().into())),
                    Err(e) => state.notice.set(Some(e.to_string().into())),
                }
            })
        });
    }

    /// Installs the opt-in sample shelf without opening a network connection.
    pub fn sample_shelf(&self) {
        let Some(dir) = self.downloads_dir.clone() else {
            return;
        };
        let state = self.clone();
        Owner::detached().run(move || {
            spawn(async move {
                match blocking(move || crate::samples::install(&dir)).await {
                    Ok(Ok(books)) => {
                        let mut library = state.library.get_untracked();
                        for imported in books {
                            if library.get(&imported.book.id).is_none() {
                                state.save_book(&imported.book);
                                library.upsert(imported.book);
                            }
                        }
                        state.library.set(library);
                        state.clear_library_filters();
                        state.choose_sort(Sort::Title);
                        state.set_view_mode(ViewMode::Shelf);
                    }
                    Ok(Err(e)) => state.notice.set(Some(e.into())),
                    Err(e) => state.notice.set(Some(e.to_string().into())),
                }
            });
        });
    }

    /// Asks for files and adds them to the shelf.
    pub fn import(&self) {
        let picked = pick_paths(
            OpenDialog::files_and_folders()
                .multiple(true)
                .filter(FileFilter::new(
                    "Books",
                    ["txt", "epub", "cbz", "cb7", "cbr", "pdf", "zip", "7z"],
                ))
                .button_label("Import"),
        );
        let state = self.clone();
        Owner::detached().run(move || {
            spawn(async move {
                let paths = match picked.await {
                    Ok(Some(paths)) => paths,
                    Ok(None) => return,
                    Err(error) => {
                        state.notice.set(Some(
                            t!("notice.no_dialog", error = error).to_string().into(),
                        ));
                        return;
                    }
                };
                state.import_paths(paths, false);
            });
        });
    }

    /// Imports local files or folders dropped directly onto the library window.
    pub fn import_dropped_uris(&self, uris: &[String]) {
        let paths: Vec<PathBuf> = uris
            .iter()
            .filter_map(|uri| file_uri_to_path(uri))
            .collect();
        if !paths.is_empty() {
            self.import_paths(paths, false);
        }
    }

    /// Shared background importer for picker, drag-and-drop, and watch-folder scans.
    pub(super) fn import_paths(&self, paths: Vec<PathBuf>, quiet: bool) {
        if paths.is_empty() {
            return;
        }
        let state = self.clone();
        Owner::detached().run(move || {
            spawn(async move {
                let mut added = 0usize;
                for path in paths {
                    let label = path.display().to_string();
                    match blocking(move || kanso_formats::import(&path)).await {
                        Ok(Ok(mut imported)) => {
                            if let Some(cover) = imported.cover.as_ref() {
                                imported.book.cover = state.store_cover(&imported.book.id, cover);
                            }
                            let mut library = state.library.get_untracked();
                            let is_new = library.get(&imported.book.id).is_none();
                            if let Some(previous) = library.get(&imported.book.id) {
                                imported.book.series.clone_from(&previous.series);
                                imported.book.series_index = previous.series_index;
                                imported.book.title.clone_from(&previous.title);
                                imported.book.author.clone_from(&previous.author);
                                imported.book.last_opened_at = previous.last_opened_at;
                                imported.book.added_at = previous.added_at;
                            }
                            let book = imported.book.clone();
                            library.upsert(imported.book);
                            state.library.set(library);
                            state.save_book(&book);
                            if is_new {
                                added += 1;
                            }
                        }
                        Ok(Err(error)) if !quiet => state.notice.set(Some(
                            t!("notice.import_one", name = label, error = error)
                                .to_string()
                                .into(),
                        )),
                        Err(error) if !quiet => state.notice.set(Some(
                            t!("notice.import_one", name = label, error = error)
                                .to_string()
                                .into(),
                        )),
                        _ => {}
                    }
                }
                if added > 0 && quiet {
                    state.notice.set(Some(
                        t!("watch.auto_imported", count = added).to_string().into(),
                    ));
                }
            });
        });
    }

    // ── Watch Folder (监控文件夹) ─────────────────────────────────────────

    /// Configured local watch folder path (empty when disabled).
    pub fn watch_folder(&self) -> String {
        self.watch_folder.get()
    }

    /// Whether a watch-folder scan is currently in progress.
    pub fn watch_scanning(&self) -> bool {
        self.watch_scanning.get()
    }

    /// Starts periodic background scanning if a watch folder is configured.
    pub(super) fn init_watch_folder(&self) {
        if !self.watch_folder.get_untracked().trim().is_empty() {
            self.scan_watch_folder(true);
            self.schedule_watch_tick();
        }
    }

    fn schedule_watch_tick(&self) {
        let state = self.clone();
        set_timeout(Duration::from_secs(60), move || {
            if !state.watch_folder.get_untracked().trim().is_empty() {
                state.scan_watch_folder(true);
                state.schedule_watch_tick();
            }
        });
    }

    /// Prompts the user to choose a local folder to watch for new books.
    pub fn pick_watch_folder(&self) {
        let picked = pick_paths(OpenDialog::folders().button_label("Watch"));
        let state = self.clone();
        Owner::detached().run(move || {
            spawn(async move {
                if let Ok(Some(paths)) = picked.await
                    && let Some(dir) = paths.into_iter().next()
                {
                    let display = dir.to_string_lossy().into_owned();
                    let was_empty = state.watch_folder.get_untracked().trim().is_empty();
                    state.remember("watch_folder_path", &display);
                    state.watch_folder.set(display);
                    state.scan_watch_folder(false);
                    if was_empty {
                        state.schedule_watch_tick();
                    }
                }
            });
        });
    }

    /// Disables the configured watch folder.
    pub fn clear_watch_folder(&self) {
        self.remember("watch_folder_path", "");
        self.watch_folder.set(String::new());
    }

    /// Scans the configured watch folder off-thread and imports any new books.
    pub fn scan_watch_folder(&self, quiet: bool) {
        let raw = self.watch_folder.get_untracked();
        let root = raw.trim().to_owned();
        if root.is_empty() || self.watch_scanning.get_untracked() {
            return;
        }
        let existing: HashSet<PathBuf> = self
            .library
            .get_untracked()
            .books()
            .filter_map(|b| b.source.path().cloned())
            .collect();
        self.watch_scanning.set(true);
        let state = self.clone();
        Owner::detached().run(move || {
            spawn(async move {
                let candidates =
                    blocking(move || discover_watch_books(PathBuf::from(root), &existing))
                        .await
                        .unwrap_or_default();
                state.watch_scanning.set(false);
                if candidates.is_empty() {
                    if !quiet {
                        state
                            .notice
                            .set(Some(t!("watch.up_to_date").to_string().into()));
                    }
                } else {
                    state.import_paths(candidates, quiet);
                }
            });
        });
    }

    /// Active update channel (Stable formal releases vs Beta prereleases).
    pub fn update_channel(&self) -> crate::preferences::UpdateChannel {
        self.update_channel.get()
    }

    /// Switches between Stable and Beta update channels and persists the choice.
    pub fn set_update_channel(&self, channel: crate::preferences::UpdateChannel) {
        self.update_channel.set(channel);
        self.beta_update.set(None);
        self.update_status.set(None);
        self.remember("update_channel", channel.key());
    }

    /// Latest discovered beta release, if any.
    pub fn beta_update(&self) -> Option<crate::updater::BetaRelease> {
        self.beta_update.get()
    }

    /// Whether a manual/beta update check is currently running.
    pub fn update_checking(&self) -> bool {
        self.update_checking.get()
    }

    /// Status message from the last update check.
    pub fn update_status(&self) -> Option<SharedString> {
        self.update_status.get()
    }

    /// Opens the discovered beta release page in the system browser.
    pub fn open_beta_update(&self) {
        if let Some(rel) = self.beta_update.get_untracked() {
            Owner::detached().run(move || {
                spawn(async move {
                    let _ = open_url(rel.html_url).await;
                });
            });
        }
    }

    /// Whether the first-launch quick setup guide is currently visible.
    pub fn onboarding_open(&self) -> bool {
        self.onboarding_open.get()
    }

    /// Dismisses/skips the first-launch setup guide permanently.
    pub fn dismiss_onboarding(&self) {
        self.onboarding_open.set(false);
        self.remember("onboarding_completed", "1");
    }

    /// Re-opens the quick setup guide from Settings.
    pub fn reopen_onboarding(&self) {
        self.settings_open.set(false);
        self.onboarding_open.set(true);
    }

    /// Checks GitHub Releases (`tsukiyo20/kanso`) for a newer Kanso release.
    ///
    /// - **Stable**: uses NSH's built-in updater (`releases/latest/download/latest.json`,
    ///   which GitHub automatically restricts to formal non-prerelease builds).
    /// - **Beta**: queries GitHub Releases for the newest prerelease (or newer
    ///   formal release) and surfaces it with 1-click download.
    pub fn check_for_updates(&self, quiet: bool) {
        match self.update_channel.get_untracked() {
            crate::preferences::UpdateChannel::Stable => {
                let mut options = nsh_core::runtime::UpdatePromptOptions::default().quiet(quiet);
                let locale = match self.language.get_untracked() {
                    Language::English => Some("en"),
                    Language::Chinese => Some("zh-CN"),
                    Language::TraditionalChinese => Some("zh-Hant"),
                    Language::System => None,
                };
                if let Some(tag) = locale {
                    options = options.locale(tag);
                }
                Owner::detached().run(move || {
                    spawn(nsh_core::runtime::prompt_for_update(options));
                });
            }
            crate::preferences::UpdateChannel::Beta => {
                if self.update_checking.get_untracked() {
                    return;
                }
                self.update_checking.set(true);
                if !quiet {
                    self.update_status
                        .set(Some(t!("updates.checking").to_string().into()));
                }
                let state = self.clone();
                Owner::detached().run(move || {
                    spawn(async move {
                        let res =
                            crate::updater::fetch_beta_release(env!("CARGO_PKG_VERSION")).await;
                        state.update_checking.set(false);
                        match res {
                            Ok(Some(release)) => {
                                let tag = release.tag.clone();
                                state.beta_update.set(Some(release));
                                state.update_status.set(Some(
                                    t!("updates.beta_found", version = tag).to_string().into(),
                                ));
                            }
                            Ok(None) => {
                                state.beta_update.set(None);
                                if !quiet {
                                    state
                                        .update_status
                                        .set(Some(t!("updates.up_to_date").to_string().into()));
                                }
                            }
                            Err(err) => {
                                if !quiet {
                                    state.update_status.set(Some(err.into()));
                                }
                            }
                        }
                    });
                });
            }
        }
    }
}

/// Scans `root` (top-level files and direct child folders) for supported books
/// whose canonical path is not yet in `existing`.
pub(super) fn discover_watch_books(root: PathBuf, existing: &HashSet<PathBuf>) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(&root) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        let Ok(canonical) = std::fs::canonicalize(&path) else {
            continue;
        };
        if existing.contains(&canonical) {
            continue;
        }
        if path.is_file() {
            if kanso_formats::detect(&canonical).is_some() {
                found.push(canonical);
            }
        } else if path.is_dir() && dir_has_images(&canonical) {
            found.push(canonical);
        }
    }
    found.sort();
    found
}

fn dir_has_images(dir: &std::path::Path) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_file()
            && let Some(ext) = p.extension().and_then(|e| e.to_str())
            && matches!(
                ext.to_ascii_lowercase().as_str(),
                "jpg" | "jpeg" | "png" | "webp" | "gif" | "avif"
            )
        {
            return true;
        }
    }
    false
}
