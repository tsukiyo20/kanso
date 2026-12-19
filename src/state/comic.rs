//! Comic stage viewport, single/spread/strip decoding, pan/zoom, and persistence.

use std::path::PathBuf;
use std::sync::Arc;

use kanso_core::{Book, BookId, Position, ReadingProgress, now_ms};
use kanso_formats::{ChapterBody, CoverImage, ImagePage};
use nsh_core::prelude::*;

use crate::comic::{Comic, ComicMode, ComicPages, Drag, Page, Sizes};

use super::AppState;
use super::helpers::{comic_pages, prune_strip, resume_preview};

impl AppState {
    /// Whether the chapter in front is comic pages.
    pub fn current_is_comic(&self) -> bool {
        self.opened.get().is_some_and(|opened| {
            opened
                .current()
                .and_then(|chapter| chapter.body.as_ref())
                .is_some_and(|body| matches!(body, ChapterBody::Images(_)))
        })
    }

    /// Whether the chapter in front is a remote illustration chapter.
    pub fn current_has_images(&self) -> bool {
        self.opened.get().is_some_and(|opened| {
            opened
                .current()
                .is_some_and(|chapter| !chapter.images.is_empty())
        })
    }

    /// The size the comic stage last laid out at.
    pub fn comic_viewport(&self) -> (f32, f32) {
        self.comic_size.get()
    }

    /// Records the comic stage's size, for fitting pages.
    pub fn set_comic_viewport(&self, size: (f32, f32)) {
        if self.comic_size.get_untracked() != size {
            self.comic_size.set(size);
        }
    }

    /// Loads and shows the comic pages the reader's place calls for.
    pub fn show_comic(&self) {
        let Some(opened) = self.opened.get_untracked() else {
            return;
        };
        let Some(ChapterBody::Images(pages)) =
            opened.current().and_then(|chapter| chapter.body.clone())
        else {
            return;
        };
        let Some(path) = opened.book.source.path().cloned() else {
            return;
        };
        let total = pages.len();
        let mut comic = self.comic.get_untracked();
        comic.open_at(comic.page, total);
        if self.comic.get_untracked() != comic {
            self.comic.set(comic);
        }
        if comic.mode == ComicMode::Strip {
            self.strip_page.set(comic.page);
            self.prepare_strip(path, &pages);
            return;
        }

        if comic.mode == ComicMode::Spread {
            let Some(sizes) = self.strip_sizes.get_untracked() else {
                self.prepare_strip(path, &pages);
                return;
            };
            let Some(range) = sizes.spread(comic.page, 0) else {
                return;
            };
            self.comic.update(|c| c.page = range.start);
            let token = self.next_comic_token();
            let entries = |range: std::ops::Range<usize>| {
                range
                    .filter_map(|i| pages.get(i).map(|p| (i, p.entry.clone())))
                    .collect()
            };
            for i in range.clone() {
                self.load_cached_comic_bubbles(i);
            }
            self.load_comic_pages(path.clone(), entries(range.clone()), total, token, true);
            // Inspect the page right after this view too, so if the second
            // page of this pair actually forms a wide picture with the next
            // page, the seam is spotted and the spread re-aligns at once.
            let lookahead_end = sizes
                .spread(comic.page, 1)
                .map_or(range.end.saturating_add(1).min(total), |next| next.end);
            if range.end < lookahead_end {
                self.load_comic_pages(path, entries(range.end..lookahead_end), total, token, false);
            }
            return;
        }

        let token = self.next_comic_token();
        let wanted = comic_pages(&comic, &pages, total);
        self.load_comic_pages(path.clone(), wanted, total, token, true);

        // The next view is decoded behind this one, so a turn is instant.
        if let Some(page) = comic.step(1, total) {
            let ahead = Comic { page, ..comic };
            let wanted = comic_pages(&ahead, &pages, total);
            self.load_comic_pages(path, wanted, total, token, false);
        }
    }

    /// Turns `delta` views through a comic, at the chapter's ends turning
    /// the chapter.
    pub fn turn_comic(&self, delta: isize) {
        if self.ending.get_untracked() {
            return;
        }
        if self.contents.get_untracked() {
            return;
        }
        let Some(opened) = self.opened.get_untracked() else {
            return;
        };
        let Some(ChapterBody::Images(pages)) =
            opened.current().and_then(|chapter| chapter.body.clone())
        else {
            return;
        };
        let total = pages.len();
        let comic = self.comic_untracked();
        // Guided Panel View: advance panel-by-panel within the current page before turning pages.
        if comic.guided && comic.mode == ComicMode::Single && delta != 0 {
            let panel_count = self
                .comic_view
                .get_untracked()
                .and_then(|v| v.pages().first().map(|p| p.panels.len()))
                .unwrap_or(0);
            if panel_count > 1 {
                let current = comic.panel.min(panel_count - 1);
                if delta > 0 && current + 1 < panel_count {
                    self.comic.update(|c| c.panel = current + 1);
                    return;
                }
                if delta < 0 && current > 0 {
                    self.comic.update(|c| c.panel = current - 1);
                    return;
                }
            }
        }
        let next = if comic.mode == ComicMode::Spread {
            let Some(sizes) = self.strip_sizes.get_untracked() else {
                return;
            };
            sizes.spread(comic.page, delta).map(|range| range.start)
        } else {
            comic.step(delta, total)
        };
        match next {
            Some(page) => {
                self.comic.update(|c| {
                    c.page = page;
                    c.panel = if delta < 0 && c.guided { usize::MAX } else { 0 };
                });
                if comic.mode == ComicMode::Strip {
                    // The strip is already laid out: move it rather than
                    // show another view of the same pages.
                    self.scroll_strip_to(page);
                    self.strip_page.set(page);
                } else {
                    self.show_comic();
                }
                self.load_cached_comic_bubbles(page);
                if self.comic_bubbles.get_untracked().contains_key(&page) {
                    self.pretranslate_comic_ahead(page);
                }
                self.remember_here();
            }
            None => self.turn(delta.signum()),
        }
    }

    /// Scrolls the strip so `page` is at its top.
    pub(super) fn scroll_strip_to(&self, page: usize) {
        let width = crate::comic::strip_width(self.comic_viewport().0);
        let Some(sizes) = self.strip_sizes.get_untracked() else {
            return;
        };
        let layout = crate::comic::strip_layout(sizes.as_slice(), width, crate::comic::STRIP_GAP);
        if let Some(top) = layout.tops.get(page) {
            self.strip_scroll.scroll_to(
                Point {
                    x: Points::ZERO,
                    y: Points(*top),
                },
                false,
            );
        }
    }

    /// Zooms the comic page in or out by `factor`.
    pub fn zoom_comic(&self, factor: f32) {
        self.comic.update(|comic| comic.zoom_by(factor));
    }

    /// Sets the comic's zoom, 1 being the fitted page.
    pub fn set_comic_zoom(&self, zoom: f32) {
        self.comic.update(|comic| comic.zoom_to(zoom));
    }

    /// Pans a zoomed comic page by `delta` points.
    pub fn pan_comic(&self, delta_x: f32, delta_y: f32) {
        self.comic.update(|comic| {
            comic.pan.0 += delta_x;
            comic.pan.1 += delta_y;
        });
    }

    /// Starts dragging a zoomed page at `position`.
    pub fn begin_comic_drag(&self, position: (f32, f32)) {
        let pan = self.comic.get_untracked().pan;
        self.comic_drag.set(Some(Drag {
            from: position,
            pan,
        }));
    }

    /// Drags a zoomed page to `position`.
    pub fn drag_comic(&self, position: (f32, f32)) {
        if let Some(drag) = self.comic_drag.get() {
            self.comic.update(|comic| {
                comic.pan = (
                    drag.pan.0 + position.0 - drag.from.0,
                    drag.pan.1 + position.1 - drag.from.1,
                );
            });
        }
    }

    /// Ends a pan.
    pub fn end_comic_drag(&self) {
        self.comic_drag.set(None);
    }

    pub(super) fn remember_comic(&self) {
        if let Some(opened) = self.opened.get_untracked() {
            let key = self.comic.get_untracked().preferences_key();
            self.remember(&format!("comic/{}", opened.book.id.as_str()), &key);
        }
    }

    /// Rebuilds spread pairing rules from `comic.cover` and the page edges
    /// decoded so far; returns `true` when the pairing changed.
    pub(super) fn sync_spread_rules(&self) -> bool {
        let Some(current) = self.strip_sizes.get_untracked() else {
            return false;
        };
        let comic = self.comic_untracked();
        let linked = crate::comic::linked_pairs(
            current.as_slice(),
            &self.comic_edges.borrow(),
            comic.direction,
        );
        let updated = current.with_rules(comic.cover, linked);
        if updated == current {
            return false;
        }
        self.strip_sizes.set(Some(updated));
        true
    }

    pub fn toggle_ink(&self) {
        let current = self.comic_untracked();
        self.comic.update(|c| {
            c.ink = !current.ink;
            c.page = current.page;
        });
        self.remember_comic();
        self.comic_cache.borrow_mut().clear();
        self.clear_comic();
        self.show_comic();
    }

    pub fn toggle_crop(&self) {
        self.comic.update(|comic| comic.crop = !comic.crop);
        self.remember_comic();
    }

    /// Toggles showing the cover page alone in two-page spread mode.
    pub fn toggle_comic_cover(&self) {
        self.comic.update(|comic| comic.cover = !comic.cover);
        self.remember_comic();
        self.sync_spread_rules();
        if self.comic_untracked().mode == ComicMode::Spread {
            self.show_comic();
        }
    }

    /// Toggles Guided Panel View (frame-by-frame reading in single-page mode).
    pub fn toggle_comic_guided(&self) {
        self.comic.update(|comic| {
            comic.guided = !comic.guided;
            comic.panel = 0;
            comic.pan = (0.0, 0.0);
        });
        self.remember_comic();
    }

    /// Shows the comic as `mode` shows it.
    pub fn set_comic_mode(&self, mode: ComicMode) {
        let current = self.comic_untracked();
        if current.mode == mode {
            return;
        }
        self.comic.update(|comic| {
            comic.page = current.page;
            comic.mode = mode;
            comic.pan = (0.0, 0.0);
        });
        self.remember_comic();
        self.clear_comic();
        self.show_comic();
        self.refresh_chapter_ai_cache();
        self.remember_here();
    }

    /// Flips the direction a spread reads.
    pub fn flip_comic_direction(&self) {
        self.comic.update(|comic| {
            comic.direction = comic.direction.flipped();
        });
        self.remember_comic();
        if self.sync_spread_rules() && self.comic_untracked().mode == ComicMode::Spread {
            self.show_comic();
        }
    }

    /// Scrolls the strip and decodes the pages it shows.
    ///
    /// The reader's place in the strip is the page at its top; it is saved
    /// as the strip moves, so closing the book keeps it.
    pub fn strip_scrolled(&self, offset: f32, size: (f32, f32)) {
        let Some(sizes) = self.strip_sizes.get_untracked() else {
            return;
        };
        let layout = crate::comic::strip_layout(sizes.as_slice(), size.0, crate::comic::STRIP_GAP);
        let visible = layout.visible(offset, size.1);
        if let Some(&first) = visible.first()
            && self.strip_page.get() != first
        {
            self.strip_page.set(first);
            self.load_cached_comic_bubbles(first);
            self.remember_here();
        }
        let Some(opened) = self.opened.get_untracked() else {
            return;
        };
        let Some(ChapterBody::Images(pages)) =
            opened.current().and_then(|chapter| chapter.body.clone())
        else {
            return;
        };
        let Some(path) = opened.book.source.path().cloned() else {
            return;
        };
        let wanted: Vec<(usize, String)> = visible
            .into_iter()
            .filter_map(|index| pages.get(index).map(|page| (index, page.entry.clone())))
            .collect();
        self.load_strip_pages(path, wanted);
    }

    /// One decoded strip page, cloned (its pixels are shared), or `None`
    /// while it is still being decoded.
    pub fn strip_page(&self, index: usize) -> Option<Page> {
        self.strip_pages.borrow().get(&index).cloned()
    }

    /// Whether the strip still has to scroll to the reader's page.
    pub fn strip_needs_jump(&self) -> bool {
        !self.strip_jumped.get()
    }

    /// Records that the strip scrolled to the reader's page.
    pub fn strip_jumped(&self) {
        self.strip_jumped.set(true);
    }

    /// The strip's scroll position for the page the reader is on.
    pub fn strip_position(&self, width: f32) -> f32 {
        let Some(sizes) = self.strip_sizes.get_untracked() else {
            return 0.0;
        };
        let layout = crate::comic::strip_layout(sizes.as_slice(), width, crate::comic::STRIP_GAP);
        let page = self
            .comic
            .get_untracked()
            .page
            .min(layout.tops.len().saturating_sub(1));
        layout.tops.get(page).copied().unwrap_or(0.0)
    }

    /// Reads the page sizes the strip needs, once per chapter.
    pub(super) fn prepare_strip(&self, path: PathBuf, pages: &[ImagePage]) {
        if self.strip_sizes.get_untracked().is_some() {
            return;
        }
        let entries: Vec<String> = pages.iter().map(|page| page.entry.clone()).collect();
        let total = entries.len();
        let token = self.next_comic_token();
        let state = self.clone();
        Owner::detached().run(move || {
            spawn(async move {
                let result = blocking(move || kanso_formats::page_sizes(&path, &entries)).await;
                if token != state.comic_token.get() {
                    return;
                }
                let list = match result {
                    Ok(Ok(list)) if list.len() == total => list,
                    _ => vec![(2, 3); total],
                };
                let comic = state.comic.get_untracked();
                let linked =
                    crate::comic::linked_pairs(&list, &state.comic_edges.borrow(), comic.direction);
                state
                    .strip_sizes
                    .set(Some(Sizes::new(list).with_rules(comic.cover, linked)));
                if comic.mode == ComicMode::Spread {
                    state.show_comic();
                }
            });
        });
    }

    /// Decodes the strip's visible pages that are not here yet.
    pub(super) fn load_strip_pages(&self, path: PathBuf, wanted: Vec<(usize, String)>) {
        let mut missing = Vec::new();
        {
            let mut cache = self.comic_cache.borrow_mut();
            for (index, entry) in wanted {
                if let Some(page) = cache.get(&entry) {
                    self.keep_strip_page(page);
                } else if !self.comic_inflight.borrow().contains(&entry) {
                    missing.push((index, entry));
                }
            }
        }
        if missing.is_empty() {
            return;
        }
        let token = self.comic_token.get();
        let tokens = self.comic_token.clone();
        let cache = self.comic_cache.clone();
        let inflight = self.comic_inflight.clone();
        let pages = self.strip_pages.clone();
        let current = self.strip_page.clone();
        let epoch = self.comic_epoch;
        let state = self.clone();
        Owner::detached().run(move || {
            spawn(async move {
                for (index, entry) in missing {
                    if !inflight.borrow_mut().insert(entry.clone()) {
                        continue;
                    }
                    let path = path.clone();
                    let name = entry.clone();
                    let ink = state.comic_untracked().ink;
                    let decoded = blocking(move || {
                        kanso_formats::page_image(&path, &name).map(|mut decoded| {
                            let margins = crate::comic::white_margins(
                                decoded.width,
                                decoded.height,
                                &decoded.pixels,
                            );
                            let edges = crate::comic::page_edges(
                                decoded.width,
                                decoded.height,
                                &decoded.pixels,
                            );
                            let panels = crate::comic::detect_panels(
                                decoded.width,
                                decoded.height,
                                &decoded.pixels,
                            );
                            if ink {
                                crate::comic::enhance_ink(&mut decoded.pixels);
                            }
                            (decoded, margins, edges, panels)
                        })
                    })
                    .await;
                    if tokens.get() != token {
                        return;
                    }
                    inflight.borrow_mut().remove(&entry);
                    match decoded {
                        Ok(Ok((decoded, margins, edges, panels))) => {
                            if let Some(edges) = edges {
                                state.comic_edges.borrow_mut().insert(index, edges);
                                state.sync_spread_rules();
                            }
                            let page = Page {
                                margins,
                                panels,
                                index,
                                entry,
                                width: decoded.width,
                                height: decoded.height,
                                pixels: Arc::from(decoded.pixels),
                            };
                            cache.borrow_mut().insert(page.clone());
                            let mut map = pages.borrow_mut();
                            map.insert(index, page);
                            prune_strip(&mut map, current.get());
                            epoch.update(|count| *count += 1);
                        }
                        Ok(Err(error)) => {
                            log::warn!("comic: {error}");
                            state.notice.set(Some(format!("{error}").into()));
                        }
                        Err(error) => log::warn!("comic: {error}"),
                    }
                }
            });
        });
    }

    /// Shows a decoded strip page without decoding it again.
    pub(super) fn keep_strip_page(&self, page: Page) {
        let mut map = self.strip_pages.borrow_mut();
        if map.get(&page.index).is_none() {
            map.insert(page.index, page);
            drop(map);
            self.comic_epoch.update(|count| *count += 1);
        }
    }

    /// Decodes `wanted` (page indices and entries) and shows them when the
    /// page comes; `apply` is false for a prefetch.
    pub(super) fn load_comic_pages(
        &self,
        path: PathBuf,
        wanted: Vec<(usize, String)>,
        total: usize,
        token: u64,
        apply: bool,
    ) {
        let mut ready = Vec::new();
        let mut missing = Vec::new();
        {
            let mut cache = self.comic_cache.borrow_mut();
            for (index, entry) in wanted {
                match cache.get(&entry) {
                    Some(page) => ready.push(page),
                    None => missing.push((index, entry)),
                }
            }
        }
        if missing.is_empty() {
            if apply {
                ready.sort_by_key(|page| page.index);
                self.comic_view.set(Some(ComicPages::new(ready, total)));
            }
            return;
        }
        if apply {
            self.comic_view.set(None);
        }

        let cache = self.comic_cache.clone();
        let inflight = self.comic_inflight.clone();
        let view = self.comic_view;
        let tokens = self.comic_token.clone();
        let state = self.clone();
        Owner::detached().run(move || {
            spawn(async move {
                for (index, entry) in missing {
                    if !inflight.borrow_mut().insert(entry.clone()) && !apply {
                        continue;
                    }
                    let path = path.clone();
                    let name = entry.clone();
                    let ink = state.comic_untracked().ink;
                    let decoded = blocking(move || {
                        kanso_formats::page_image(&path, &name).map(|mut decoded| {
                            let margins = crate::comic::white_margins(
                                decoded.width,
                                decoded.height,
                                &decoded.pixels,
                            );
                            let edges = crate::comic::page_edges(
                                decoded.width,
                                decoded.height,
                                &decoded.pixels,
                            );
                            let panels = crate::comic::detect_panels(
                                decoded.width,
                                decoded.height,
                                &decoded.pixels,
                            );
                            if ink {
                                crate::comic::enhance_ink(&mut decoded.pixels);
                            }
                            (decoded, margins, edges, panels)
                        })
                    })
                    .await;
                    if tokens.get() != token {
                        return;
                    }
                    inflight.borrow_mut().remove(&entry);
                    match decoded {
                        Ok(Ok((decoded, margins, edges, panels))) => {
                            if let Some(edges) = edges {
                                state.comic_edges.borrow_mut().insert(index, edges);
                                state.sync_spread_rules();
                            }
                            let page = Page {
                                margins,
                                panels,
                                index,
                                entry,
                                width: decoded.width,
                                height: decoded.height,
                                pixels: Arc::from(decoded.pixels),
                            };
                            cache.borrow_mut().insert(page.clone());
                            ready.push(page);
                        }
                        Ok(Err(error)) => {
                            log::warn!("comic: {error}");
                            state.notice.set(Some(format!("{error}").into()));
                        }
                        Err(error) => log::warn!("comic: {error}"),
                    }
                }
                if apply && token == tokens.get() {
                    ready.sort_by_key(|page| page.index);
                    let realign = state.sync_spread_rules()
                        && state.comic_untracked().mode == ComicMode::Spread;
                    view.set(Some(ComicPages::new(ready, total)));
                    if realign {
                        state.show_comic();
                    }
                } else if !apply
                    && token == tokens.get()
                    && state.sync_spread_rules()
                    && state.comic_untracked().mode == ComicMode::Spread
                {
                    // A prefetched neighbor revealed a split double-page
                    // spread that changes the current view's pairing.
                    let page = state.comic_untracked().page;
                    let expected = state
                        .strip_sizes
                        .get_untracked()
                        .and_then(|s| s.spread(page, 0));
                    let shown = view.get_untracked().map(|v| {
                        let first = v.pages().first().map_or(0, |p| p.index);
                        let end = v.pages().last().map_or(0, |p| p.index + 1);
                        first..end
                    });
                    if expected != shown {
                        state.show_comic();
                    }
                }
            });
        });
    }

    /// Drops the comic's decoded view and layout, for another chapter or
    /// another mode.
    pub(super) fn clear_comic(&self) {
        self.editing_bubble.set(None);
        self.comic_view.set(None);
        self.strip_sizes.set(None);
        self.comic_edges.borrow_mut().clear();
        self.comic_prefetch_inflight.borrow_mut().clear();
        self.strip_pages.borrow_mut().clear();
        self.strip_page.set(0);
        self.strip_jumped.set(false);
        self.comic_inflight.borrow_mut().clear();
        self.next_comic_token();
        self.comic_epoch.update(|count| *count += 1);
    }

    /// The next comic view's token: pages decoded for an older one are
    /// dropped when they arrive.
    pub(super) fn next_comic_token(&self) -> u64 {
        let token = self.comic_token.get() + 1;
        self.comic_inflight.borrow_mut().clear();
        self.comic_token.set(token);
        token
    }

    /// Records where the reader is in the open book and saves the shelf.
    pub(super) fn remember_here(&self) {
        let Some(opened) = self.opened.get_untracked() else {
            return;
        };
        let chapter = opened.chapter;
        let Some(current) = opened.current() else {
            return;
        };
        if matches!(current.body, Some(ChapterBody::Text(_)))
            && self.pagination.get_untracked().is_pending()
        {
            return;
        }
        let position = if !current.images.is_empty() {
            Position::Text { utf16_offset: 0 }
        } else {
            let Some(body) = current.body.as_ref() else {
                return;
            };
            match body {
                ChapterBody::Images(_) => {
                    let comic = self.comic.get_untracked();
                    Position::Page {
                        index: if comic.mode == ComicMode::Strip {
                            self.strip_page.get()
                        } else {
                            comic.page
                        },
                    }
                }
                _ => Position::Text {
                    utf16_offset: if self.showing_translation() {
                        self.original_anchor() as usize
                    } else {
                        self.pagination.get_untracked().start() as usize
                    },
                },
            }
        };
        if let Some(progress) = self
            .library
            .get_untracked()
            .progress(&opened.book.id)
            .copied()
            && progress.chapter == chapter
            && progress.position == position
        {
            return;
        }
        self.record_activity(false);
        let progress = ReadingProgress {
            finished: self
                .library
                .get_untracked()
                .progress(&opened.book.id)
                .is_some_and(|p| p.finished),
            chapter,
            position,
            updated_at: now_ms(),
        };
        let mut library = self.library.get_untracked();
        if library.set_progress(&opened.book.id, progress) {
            self.library.set(library);
            self.save_progress(&opened.book.id, progress);
            if !progress.finished
                && let Some(store) = &self.store
            {
                let (fraction, excerpt) = resume_preview(&opened.chapters, chapter, position);
                if let Err(e) =
                    store.set_preview(&opened.book.id, progress.updated_at, fraction, &excerpt)
                {
                    log::warn!("reading preview: {e}");
                }
            }
        }
    }

    /// Writes a book's cover beside the library and answers its path.
    pub(super) fn store_cover(
        &self,
        id: &BookId,
        cover: &CoverImage,
    ) -> Option<std::path::PathBuf> {
        let covers = self.covers.as_ref()?;
        match covers.store(id, &cover.media_type, &cover.bytes) {
            Ok(path) => Some(path),
            Err(error) => {
                log::warn!("covers: {error}");
                None
            }
        }
    }

    /// Saves a book's metadata, when there is a database.
    pub(super) fn save_book(&self, book: &Book) {
        let Some(store) = &self.store else {
            return;
        };
        if let Err(error) = store.upsert_book(book) {
            log::warn!("library: {error}");
        }
    }

    /// Saves the reader's place in a book, when there is a database.
    pub(super) fn save_progress(&self, id: &BookId, progress: ReadingProgress) {
        if let Some(store) = &self.store
            && let Err(error) = store.set_progress(id, progress)
        {
            log::warn!("library: {error}");
        }
        if let Some(opened) = self.opened.get_untracked()
            && &opened.book.id == id
            && let kanso_core::BookSource::Remote {
                url: Some(ref url), ..
            } = opened.book.source
            && let Some(komga_id) = url
                .split("/books/")
                .nth(1)
                .and_then(|rest| rest.split(['/', '?', '#']).next())
                .filter(|s| !s.is_empty())
        {
            let (page, completed) = match progress.position {
                Position::Page { index } => {
                    let total = match opened.current().and_then(|c| c.body.as_ref()) {
                        Some(ChapterBody::Images(pages)) => pages.len(),
                        _ => 0,
                    };
                    (index + 1, total > 0 && index + 1 >= total)
                }
                Position::Text { .. } => (
                    progress.chapter + 1,
                    progress.chapter + 1 >= opened.chapters.len().max(1),
                ),
            };
            self.push_komga_progress(komga_id.to_owned(), page, completed);
        }
    }
}
