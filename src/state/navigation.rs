//! Chapter/page turning, illustration lightbox, in-book search, and app-wide keybindings.

use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use kanso_ai::TranslationDisplayMode;
use kanso_core::BookFormat;
use kanso_formats::ChapterBody;
use nsh_core::WheelDelta;
use nsh_core::prelude::*;

use crate::comic::ComicMode;
use crate::preferences::ViewMode;

use super::helpers::{read_art, search_scoped};
use super::{AppState, LightboxImage, LightboxState, Screen, SearchHit};

impl AppState {
    /// Moves `delta` chapters through the open book.
    pub fn turn(&self, delta: isize) {
        self.stop_speech();
        if self.ending.get_untracked() {
            return;
        }
        if self.contents.get_untracked() {
            return;
        }
        let Some(mut opened) = self.opened.get_untracked() else {
            return;
        };
        let last = opened.chapters.len().saturating_sub(1);
        let next = opened.chapter.saturating_add_signed(delta).min(last);
        if next == opened.chapter {
            let at_end = opened.current().is_some_and(|chapter| {
                if !chapter.images.is_empty() {
                    return true;
                }
                match &chapter.body {
                    Some(ChapterBody::Text(_)) => self.pagination.get_untracked().at_end(),
                    Some(ChapterBody::Images(pages)) if !pages.is_empty() => {
                        let comic = self.comic_untracked();
                        if comic.mode == ComicMode::Spread {
                            self.strip_sizes
                                .get_untracked()
                                .and_then(|s| s.spread(comic.page, 0))
                                .is_some_and(|r| r.end == pages.len())
                        } else {
                            comic.page + 1 == pages.len()
                        }
                    }
                    _ => false,
                }
            });
            if delta > 0 && at_end {
                self.record_activity(true);
                self.mark_book_finished(&opened.book.id);
                self.clear_notice();
                self.ending.set(true);
            }
            return;
        }
        opened.chapter = next;
        self.opened.set(Some(opened));
        self.active_note_preview.set(None);
        self.comic_selection.set(None);
        self.text_selection.set(None);
        self.selection_anchor.set(None);
        *self.text_geometry.borrow_mut() = None;
        self.clear_notice();

        // Forwards the new chapter starts at its first page; backwards it
        // is read from its end, which the layout reports.
        if self.current_is_comic() {
            self.clear_comic();
            if let Some(ChapterBody::Images(pages)) = self
                .opened
                .get_untracked()
                .and_then(|opened| opened.current().and_then(|chapter| chapter.body.clone()))
            {
                let total = pages.len();
                let mut comic = self.comic.get_untracked();
                let page = if delta < 0 {
                    if comic.mode == ComicMode::Spread {
                        total.saturating_sub(1)
                    } else {
                        comic.last_start(total)
                    }
                } else {
                    0
                };
                comic.open_at(page, total);
                self.comic.set(comic);
            }
            self.show_comic();
            self.refresh_chapter_ai_cache();
            self.remember_here();
            return;
        }
        self.pagination.update(|pagination| {
            if delta < 0 {
                pagination.open_at_end();
            } else {
                pagination.restart();
            }
        });
        self.remember_here();
        self.refresh_chapter_ai_cache();
        self.ensure_chapter();
    }

    /// Turns `delta` pages; at a chapter's edges, turns the chapter.
    pub fn turn_page(&self, delta: isize) {
        self.stop_speech();
        if self.ending.get_untracked() {
            return;
        }
        if self.contents.get_untracked() || self.opened.get_untracked().is_none() {
            return;
        }
        if self.current_has_images() {
            return;
        }
        if self.current_is_comic() {
            self.comic_selection.set(None);
            self.clear_notice();
            self.turn_comic(delta);
            return;
        }
        let pagination = self.pagination.get_untracked();
        if pagination.is_pending() || pagination.lines().is_empty() {
            return;
        }
        let mut next = pagination;
        if next.turn(delta) {
            self.active_note_preview.set(None);
            self.text_selection.set(None);
            self.selection_anchor.set(None);
            self.clear_notice();
            self.pagination.set(next);
            self.remember_here();
        } else {
            self.turn(delta.signum());
        }
    }

    /// Turns a page for a wheel or trackpad flick, when it is big enough.
    pub fn wheel(&self, delta: WheelDelta) {
        if self.current_is_comic()
            && self.comic.get_untracked().zoom > 1.0
            && !self.contents.get_untracked()
        {
            let (x, y) = match delta {
                WheelDelta::Points(point) => (point.x.0, point.y.0),
                WheelDelta::Lines(point) => (point.x * 34.0, point.y * 34.0),
            };
            self.pan_comic(-x, -y);
            return;
        }
        let pages = self.paging.get().wheel(delta, Instant::now());
        if pages != 0 {
            self.turn_page(pages);
        }
    }

    /// Replaces the page's lines with the text engine's last layout.
    pub fn set_lines(&self, lines: Vec<u32>) {
        // A hidden or not-yet-measured text reports no lines; that is not a
        // chapter with no text, and must not throw away the page's lines.
        // The chapter list also covers the page, so its layout is not the
        // page's.
        if lines.is_empty() || self.contents.get_untracked() {
            return;
        }
        let mut pagination = self.pagination.get_untracked();
        pagination.set_lines(lines);
        self.pagination.set(pagination);
        // The page can be the same as before (a chapter opens at its start)
        // and still be the first time there is a place to save.
        self.remember_here();
    }

    /// Sets how many lines a page holds, now that the window is measured.
    pub fn set_per_page(&self, per_page: usize) {
        let mut pagination = self.pagination.get_untracked();
        let before = (pagination.page(), pagination.start());
        pagination.set_per_page(per_page);
        let after = (pagination.page(), pagination.start());
        self.pagination.set(pagination);
        if after != before {
            self.remember_here();
        }
    }

    /// Opens chapter `index` at a specific UTF-16 `offset` and hides the drawer.
    pub fn open_chapter_at(&self, index: usize, offset: u32) {
        self.stop_speech();
        let Some(mut opened) = self.opened.get_untracked() else {
            return;
        };
        if index >= opened.chapters.len() {
            return;
        }
        let same_chapter = index == opened.chapter;
        if self.translation_mode.get_untracked() != TranslationDisplayMode::Off {
            self.translation_mode.set(TranslationDisplayMode::Off);
            self.reset_text_coordinates(offset);
        }
        opened.chapter = index;
        self.opened.set(Some(opened));
        self.contents.set(false);
        self.clear_text_selection();
        self.clear_notice();
        if self.current_is_comic() {
            self.open_comic_at(index, 0);
            return;
        }
        if same_chapter {
            let lines = self.pagination.get_untracked().lines().to_vec();
            self.pagination.update(|pagination| {
                pagination.open_at(offset);
                if !lines.is_empty() {
                    pagination.set_lines(lines);
                }
            });
            self.remember_here();
            return;
        }
        self.pagination
            .update(|pagination| pagination.open_at(offset));
        self.refresh_chapter_ai_cache();
        self.remember_here();
        self.ensure_chapter();
    }

    /// Opens a comic chapter at a specific `page` index and hides the drawer.
    pub fn open_comic_at(&self, chapter_index: usize, page: usize) {
        let Some(mut opened) = self.opened.get_untracked() else {
            return;
        };
        if chapter_index >= opened.chapters.len() {
            return;
        }
        opened.chapter = chapter_index;
        self.opened.set(Some(opened));
        self.contents.set(false);
        self.clear_comic();
        if let Some(ChapterBody::Images(pages)) = self
            .opened
            .get_untracked()
            .and_then(|opened| opened.current().and_then(|chapter| chapter.body.clone()))
        {
            let total = pages.len();
            self.comic
                .update(|comic| comic.open_at(page.min(total.saturating_sub(1)), total));
        }
        self.show_comic();
        self.refresh_chapter_ai_cache();
        self.remember_here();
    }

    /// Current full-screen illustration lightbox state, when open.
    pub fn lightbox(&self) -> Option<LightboxState> {
        self.lightbox.get()
    }

    /// How many inline EPUB illustrations the current chapter carries.
    pub fn current_epub_illustration_count(&self) -> usize {
        self.opened
            .get()
            .and_then(|opened| opened.current().map(|chapter| chapter.epub_images.len()))
            .unwrap_or(0)
    }

    /// Opens the full-screen lightbox for a list of on-disk image files.
    pub fn open_lightbox_files(&self, files: Vec<PathBuf>, index: usize) {
        if files.is_empty() {
            return;
        }
        let items: Vec<LightboxImage> = files.into_iter().map(LightboxImage::File).collect();
        let clamped = index.min(items.len().saturating_sub(1));
        self.lightbox.set(Some(LightboxState {
            items,
            archive: Rc::default(),
            index: clamped,
            zoom: 1.0,
        }));
    }

    /// Decode just one image at a time, even for a multi-volume art collection.
    pub fn open_epub_illustrations(&self, index: usize) {
        let Some(o) = self.opened_untracked() else {
            return;
        };
        let Some(path) = o.book.source.path() else {
            return;
        };
        let Some(ch) = o.current() else {
            return;
        };
        let entries = ch
            .epub_images
            .iter()
            .map(|name| (path.clone(), name.clone()))
            .collect();
        self.load_art(Rc::new(entries), index);
    }

    pub fn open_series_art(&self) {
        let Some(o) = self.opened_untracked() else {
            return;
        };
        let Some(path) = o.book.source.path().cloned() else {
            return;
        };
        let library = self.library.get_untracked();
        let mut paths = Vec::new();
        if let (Some(series), Some(n)) = (&o.book.series, o.book.series_index) {
            for (b, _) in library.volumes(series) {
                if b.format == BookFormat::Epub
                    && b.series_index.is_some_and(|i| i < n)
                    && library.progress(&b.id).is_some_and(|p| p.finished)
                    && let Some(path) = b.source.path()
                {
                    paths.push(path.clone());
                }
            }
        }
        let through = if library.progress(&o.book.id).is_some_and(|p| p.finished) {
            o.chapters.len()
        } else {
            o.chapter
        };
        let current = read_art(&o.chapters, through);
        self.close_contents();
        let state = self.clone();
        let token = self.open_token.get();
        Owner::detached().run(move || {
            spawn(async move {
                let entries = blocking(move || {
                    let mut entries = Vec::new();
                    for archive in paths {
                        if let Ok(imported) = kanso_formats::import(&archive) {
                            entries.extend(
                                imported
                                    .chapters
                                    .into_iter()
                                    .flat_map(|c| c.illustrations)
                                    .map(|entry| (archive.clone(), entry)),
                            );
                        }
                    }
                    entries.extend(current.into_iter().map(|entry| (path.clone(), entry)));
                    let mut seen = HashSet::new();
                    entries.retain(|item| seen.insert(item.clone()));
                    entries
                })
                .await
                .unwrap_or_default();
                if token != state.open_token.get() {
                    return;
                }
                if entries.is_empty() {
                    state.flash_notice(t!("reader.no_art").into());
                    return;
                }
                state.load_art(Rc::new(entries), 0);
            })
        });
    }

    pub(super) fn load_art(&self, entries: Rc<Vec<(PathBuf, String)>>, index: usize) {
        let Some((path, entry)) = entries.get(index).cloned() else {
            return;
        };
        let state = self.clone();
        let token = self.open_token.get();
        let request = self.art_token.get().wrapping_add(1);
        self.art_token.set(request);
        Owner::detached().run(move || {
            spawn(async move {
                let result = blocking(move || kanso_formats::page_image(&path, &entry)).await;
                if token != state.open_token.get() || request != state.art_token.get() {
                    return;
                }
                let Ok(Ok(page)) = result else {
                    state.flash_notice(t!("reader.illustration_error").into());
                    return;
                };
                let image = LightboxImage::Rgba {
                    width: page.width,
                    height: page.height,
                    pixels: Arc::from(page.pixels),
                };
                state.lightbox.set(Some(LightboxState {
                    items: vec![image],
                    archive: entries,
                    index,
                    zoom: 1.,
                }));
            })
        });
    }

    /// Closes the full-screen illustration lightbox.
    pub fn close_lightbox(&self) {
        self.art_token.set(self.art_token.get().wrapping_add(1));
        self.lightbox.set(None);
    }

    /// Steps through illustrations in the lightbox (`-1` previous, `+1` next).
    pub fn lightbox_step(&self, delta: isize) {
        if let Some(lb) = self.lightbox.get_untracked()
            && !lb.archive.is_empty()
        {
            let next = lb
                .index
                .saturating_add_signed(delta)
                .min(lb.archive.len() - 1);
            if next != lb.index {
                self.load_art(lb.archive, next);
            }
            return;
        }
        self.lightbox.update(|slot| {
            if let Some(lb) = slot.as_mut() {
                if lb.items.is_empty() {
                    return;
                }
                let next = lb
                    .index
                    .saturating_add_signed(delta)
                    .min(lb.items.len() - 1);
                if next != lb.index {
                    lb.index = next;
                    lb.zoom = 1.0;
                }
            }
        });
    }

    /// Scales the lightbox zoom by `factor`, clamped to `[0.5, 4.0]`.
    pub fn lightbox_zoom(&self, factor: f32) {
        self.lightbox.update(|slot| {
            if let Some(lb) = slot.as_mut() {
                lb.zoom = (lb.zoom * factor).clamp(0.5, 4.0);
            }
        });
    }

    /// Resets the lightbox zoom to `100%`.
    pub fn lightbox_reset_zoom(&self) {
        self.lightbox.update(|slot| {
            if let Some(lb) = slot.as_mut() {
                lb.zoom = 1.0;
            }
        });
    }

    /// Whether the in-book full-text search panel is open.
    pub fn reader_search_open(&self) -> bool {
        self.reader_search_open.get()
    }

    /// Current query in the in-book search panel.
    pub fn reader_search_query(&self) -> String {
        self.reader_search_query.get()
    }

    /// Current matches for the in-book search query.
    pub fn reader_search_hits(&self) -> Vec<SearchHit> {
        self.reader_search_hits.get()
    }

    /// Opens the in-book full-text search panel (novel mode only).
    pub fn open_reader_search(&self) {
        if self.current_is_comic() || self.current_has_images() {
            return;
        }
        self.typography_open.set(false);
        self.note_composer_open.set(false);
        self.contents.set(false);
        self.reader_immersive.set(false);
        if self.history_limit.get_untracked().is_some() {
            self.history_limit.set(None);
            self.set_reader_search_query("");
        }
        self.reader_search_open.set(true);
    }

    /// Look back from the selected word without revealing its next appearance.
    pub fn recall_selection(&self) {
        let Some(sel) = self.text_selection.get_untracked() else {
            return;
        };
        if self.translation_mode.get_untracked() != TranslationDisplayMode::Off {
            return;
        }
        self.clear_text_selection();
        self.open_reader_search();
        self.history_limit.set(Some((sel.chapter, sel.start)));
        self.set_reader_search_query(sel.quote.trim());
    }

    pub fn history_search(&self) -> bool {
        self.history_limit.get().is_some()
    }

    /// Closes the in-book full-text search panel.
    pub fn close_reader_search(&self) {
        self.reader_search_open.set(false);
    }

    /// Updates the in-book search query and recomputes matches across chapters.
    pub fn set_reader_search_query(&self, query: &str) {
        self.reader_search_query.set(query.to_owned());
        let Some(opened) = self.opened.get_untracked() else {
            self.reader_search_hits.set(Vec::new());
            return;
        };
        let hits = search_scoped(&opened.chapters, query, self.history_limit.get_untracked());
        self.reader_search_hits.set(hits);
    }

    /// Jumps to a search match and closes the search panel.
    pub fn jump_to_search_hit(&self, hit: &SearchHit) {
        self.reader_search_open.set(false);
        self.open_chapter_at(hit.chapter, hit.utf16_offset);
    }

    pub fn toggle_contents(&self) {
        let open = !self.contents.get_untracked();
        if open {
            self.typography_open.set(false);
            self.note_composer_open.set(false);
            self.reader_search_open.set(false);
            self.reader_immersive.set(false);
        }
        self.contents.set(open);
    }

    /// Hides the chapter list.
    pub fn close_contents(&self) {
        if self.contents.get_untracked() {
            self.contents.set(false);
        }
    }

    /// Opens chapter `index` and hides the chapter list.
    pub fn open_chapter(&self, index: usize) {
        self.stop_speech();
        let Some(mut opened) = self.opened.get_untracked() else {
            return;
        };
        if index >= opened.chapters.len() {
            return;
        }
        if index == opened.chapter {
            self.close_contents();
            return;
        }
        opened.chapter = index;
        self.opened.set(Some(opened));
        self.contents.set(false);
        if self.current_is_comic() {
            self.clear_comic();
            if let Some(ChapterBody::Images(pages)) = self
                .opened
                .get_untracked()
                .and_then(|opened| opened.current().and_then(|chapter| chapter.body.clone()))
            {
                let total = pages.len();
                self.comic.update(|comic| comic.open_at(0, total));
            }
            self.show_comic();
            self.refresh_chapter_ai_cache();
            self.remember_here();
            return;
        }
        self.pagination.update(|pagination| pagination.restart());
        self.refresh_chapter_ai_cache();
        self.remember_here();
        self.ensure_chapter();
    }

    /// Whether a text field or overlay in the reader owns the keyboard.
    pub(super) fn reader_has_keyboard(&self) -> bool {
        self.note_composer_open.get_untracked()
            || self.reader_search_open.get_untracked()
            || self.lightbox.get_untracked().is_some()
            || self.ai_panel_open.get_untracked()
            || self.ai_settings_open.get_untracked()
            || self.editing_bubble.get_untracked().is_some()
            || self.ending.get_untracked()
            || self.ai_recap_open.get_untracked()
    }

    /// Whether a text field or an overlay owns the keyboard, so the shelf's
    /// arrow keys must leave it alone.
    pub(super) fn shelf_has_keyboard(&self) -> bool {
        self.search_focused.get_untracked()
            || self.journal.get_untracked()
            || self.detail_open.get_untracked()
            || self.collection_adding.get_untracked()
            || self.batch_mode.get_untracked()
            || self.settings_open.get_untracked()
            || self.sync_open.get_untracked()
            || self.ai_settings_open.get_untracked()
            || self.gallery_open.get_untracked()
            || self.sort_open.get_untracked()
            || self.sources_open.get_untracked()
    }

    /// Puts the cursor in the shelf's search field, opening the compact
    /// window's search field when it is folded away.
    pub fn focus_search(&self) {
        self.sort_open.set(false);
        self.search_open.set(true);
        let state = self.clone();
        set_timeout(Duration::from_millis(16), move || {
            state.search_field.focus()
        });
    }

    /// Folds the compact search field away.
    pub fn close_search(&self) {
        self.search_open.set(false);
        self.search_focused.set(false);
    }

    /// Binds the reader's keys, app-wide. Called once, when the app mounts.
    pub fn bind_keys(&self) {
        fn keys() -> KeyOptions {
            KeyOptions {
                scope: KeyScope::App,
                ..KeyOptions::default()
            }
        }

        let next = self.clone();
        on_key_with("right", keys(), move |_| {
            if next.lightbox.get_untracked().is_some() {
                next.lightbox_step(1);
                return;
            }
            if next.screen.get_untracked() == Screen::Library {
                if !next.shelf_has_keyboard() {
                    next.select_relative(1);
                }
            } else if !next.reader_has_keyboard() {
                next.turn_page(1);
            }
        });
        let next = self.clone();
        on_key_with("space", keys(), move |_| {
            if next.screen.get_untracked() == Screen::Reader && !next.reader_has_keyboard() {
                next.turn_page(1);
            }
        });
        let previous = self.clone();
        on_key_with("left", keys(), move |_| {
            if previous.lightbox.get_untracked().is_some() {
                previous.lightbox_step(-1);
                return;
            }
            if previous.screen.get_untracked() == Screen::Library {
                if !previous.shelf_has_keyboard() {
                    previous.select_relative(-1);
                }
            } else if !previous.reader_has_keyboard() {
                previous.turn_page(-1);
            }
        });
        let next = self.clone();
        on_key_with("mod+right", keys(), move |_| next.turn(1));
        let previous = self.clone();
        on_key_with("mod+left", keys(), move |_| previous.turn(-1));
        let list = self.clone();
        on_key_with("escape", keys(), move |_| {
            if list.detail_editing.get_untracked() {
                list.cancel_edit_metadata();
                return;
            }
            if list.batch_confirm_delete.get_untracked() {
                list.cancel_batch_delete();
                return;
            }
            if list.batch_mode.get_untracked() {
                list.exit_batch_mode();
                return;
            }
            if list.collection_adding.get_untracked() {
                list.toggle_collection_adding();
                return;
            }
            if list.detail_confirm_remove.get_untracked() {
                list.cancel_remove_book();
                return;
            }
            if list.detail_menu_open.get_untracked() {
                list.detail_menu_open.set(false);
                return;
            }
            if list.detail_open.get_untracked() {
                list.close_detail();
                return;
            }
            if list.gallery_open.get_untracked() {
                list.close_gallery();
                return;
            }
            if list.sort_open.get_untracked() {
                list.sort_open.set(false);
                return;
            }
            if list.lightbox.get_untracked().is_some() {
                list.close_lightbox();
                return;
            }
            if list.comic_selection.get_untracked().is_some() {
                list.clear_comic_selection();
                return;
            }
            if list.active_footnote.get_untracked().is_some() {
                list.clear_footnote();
                return;
            }
            if list.active_note_preview.get_untracked().is_some() {
                list.clear_note_preview();
                return;
            }
            if list.text_selection.get_untracked().is_some() {
                list.clear_text_selection();
                return;
            }
            if list.reader_search_open.get_untracked() {
                list.close_reader_search();
                return;
            }
            if list.note_composer_open.get_untracked() {
                list.close_note_composer();
                return;
            }
            if list.typography_open.get_untracked() {
                list.close_typography();
                return;
            }
            if list.ai_settings_open.get_untracked() {
                list.close_ai_settings();
                return;
            }
            if list.editing_bubble.get_untracked().is_some() {
                list.editing_bubble.set(None);
                return;
            }
            if list.ending.get_untracked() {
                list.dismiss_ending();
                return;
            }
            if list.ai_recap_open.get_untracked() {
                list.close_ai_recap();
                return;
            }
            if list.ai_panel_open.get_untracked() {
                list.close_ai_panel();
                return;
            }
            if list.reader_immersive.get_untracked() {
                list.show_reader_chrome();
                return;
            }
            list.close_contents();
            list.close_sources();
            list.close_sync();
            list.close_settings();
            list.close_search();
            if !list.search.get_untracked().is_empty() {
                list.search.set(String::new());
            }
        });
        let focus = self.clone();
        on_key_with("f", keys(), move |_| {
            if focus.screen.get_untracked() == Screen::Reader && !focus.reader_has_keyboard() {
                focus.toggle_reader_immersive();
            }
        });
        let peek = self.clone();
        on_key_with("o", keys(), move |_| {
            if peek.screen.get_untracked() == Screen::Reader
                && !peek.reader_has_keyboard()
                && peek.current_is_comic()
            {
                peek.toggle_comic_peek_original();
            }
        });
        let bookmark = self.clone();
        on_key_with("mod+d", keys(), move |_| {
            if bookmark.screen.get_untracked() == Screen::Reader {
                bookmark.toggle_current_bookmark();
            }
        });
        let search = self.clone();
        on_key_with("mod+f", keys(), move |_| {
            if search.screen.get_untracked() == Screen::Reader {
                search.open_reader_search();
            } else {
                search.focus_search();
            }
        });
        let settings = self.clone();
        on_key_with("mod+,", keys(), move |_| settings.open_settings());
        let gallery = self.clone();
        on_key_with("mod+shift+d", keys(), move |_| gallery.toggle_gallery());
        let details = self.clone();
        on_key_with("mod+i", keys(), move |_| {
            if details.screen.get_untracked() == Screen::Library {
                details.open_detail();
            }
        });
        let view = self.clone();
        on_key_with("v", keys(), move |_| {
            if view.screen.get_untracked() == Screen::Library && !view.shelf_has_keyboard() {
                view.toggle_view_mode();
            }
        });
        let catalog = self.clone();
        on_key_with("mod+1", keys(), move |_| {
            if catalog.screen.get_untracked() == Screen::Library && !catalog.shelf_has_keyboard() {
                catalog.set_view_mode(ViewMode::Catalog);
            }
        });
        let shelf = self.clone();
        on_key_with("mod+2", keys(), move |_| {
            if shelf.screen.get_untracked() == Screen::Library && !shelf.shelf_has_keyboard() {
                shelf.set_view_mode(ViewMode::Shelf);
            }
        });

        for (name, mode) in [
            ("1", ComicMode::Single),
            ("2", ComicMode::Spread),
            ("3", ComicMode::Strip),
        ] {
            let state = self.clone();
            on_key_with(name, keys(), move |_| {
                if state.current_is_comic() {
                    state.set_comic_mode(mode);
                }
            });
        }
        let direction = self.clone();
        on_key_with("r", keys(), move |_| {
            if direction.current_is_comic() {
                direction.flip_comic_direction();
            }
        });
        let zoom_in = self.clone();
        on_key_with("plus", keys(), move |_| {
            if zoom_in.lightbox.get_untracked().is_some() {
                zoom_in.lightbox_zoom(1.25);
            } else if zoom_in.current_is_comic() {
                zoom_in.zoom_comic(1.25);
            }
        });
        let zoom_out = self.clone();
        on_key_with("minus", keys(), move |_| {
            if zoom_out.lightbox.get_untracked().is_some() {
                zoom_out.lightbox_zoom(0.8);
            } else if zoom_out.current_is_comic() {
                zoom_out.zoom_comic(0.8);
            }
        });
        let zoom_reset = self.clone();
        on_key_with("0", keys(), move |_| {
            if zoom_reset.lightbox.get_untracked().is_some() {
                zoom_reset.lightbox_reset_zoom();
            } else if zoom_reset.current_is_comic() {
                zoom_reset.set_comic_zoom(1.0);
            }
        });
    }
}
