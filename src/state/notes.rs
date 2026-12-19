//! Bookmarks, highlights, reading notes, pointer text selection, and story cards.

use std::collections::HashMap;
use std::time::Duration;

use kanso_ai::TranslationDisplayMode;
use kanso_core::{
    Annotation, BookId, Bookmark, HighlightTone, Position, export_notes_markdown, now_ms,
};
use kanso_formats::ChapterBody;
use nsh_core::prelude::*;
use nsh_core::{Affinity, TextGeometry, TextPosition};

use crate::comic::ComicMode;

use super::helpers::{paragraph_bounds_utf16, slice_utf16};
use super::{AppState, BookmarkMarker, ContentsTab, NoteMarker, TextSelection};

impl AppState {
    /// Shows the chapter list, or hides it.
    /// Active tab inside the reader's left drawer.
    pub fn contents_tab(&self) -> ContentsTab {
        self.contents_tab.get()
    }

    /// Switches the reader drawer tab.
    pub fn set_contents_tab(&self, tab: ContentsTab) {
        self.contents_tab.set(tab);
    }

    /// Earlier finished volumes and cards through the end of the visible
    /// source page. Translated text has no reliable source offset.
    pub fn story_cards(&self) -> Vec<(String, Annotation)> {
        let Some(opened) = self.opened() else {
            return vec![];
        };
        let mut cards = Vec::new();
        let library = self.library.get();
        if let (Some(series), Some(n), Some(store)) =
            (&opened.book.series, opened.book.series_index, &self.store)
        {
            for (volume, _) in library.volumes(series) {
                if volume.series_index.is_some_and(|idx| idx < n)
                    && volume.format.media() == opened.book.format.media()
                    && library.progress(&volume.id).is_some_and(|p| p.finished)
                    && let Ok(notes) = store.annotations(&volume.id)
                {
                    let mut notes = notes;
                    notes.sort_by_key(|a| (a.chapter, a.offset));
                    cards.extend(
                        notes
                            .into_iter()
                            .filter(|a| crate::memory::split(&a.note).0.is_some())
                            .map(|a| (volume.title.clone(), a)),
                    );
                }
            }
        }
        let is_comic = self.current_is_comic();
        let limit = if is_comic {
            let comic = self.comic();
            let page = if comic.mode == ComicMode::Strip {
                self.strip_page.get()
            } else {
                comic.page
            };
            let end = if comic.mode == ComicMode::Spread {
                self.strip_sizes
                    .get()
                    .and_then(|sizes| sizes.spread(page, 0))
                    .map(|range| range.end)
            } else {
                None
            };
            end.unwrap_or_else(|| page.saturating_add(1)) as u32
        } else if self.translation_mode() != TranslationDisplayMode::Off
            || self.pagination().is_pending()
            || self.pagination().lines().is_empty()
        {
            0
        } else {
            self.pagination().next_start().unwrap_or(u32::MAX)
        };
        let mut notes = self.annotations();
        notes.sort_by_key(|a| (a.chapter, a.offset));
        cards.extend(
            notes
                .into_iter()
                .filter(|a| crate::memory::visible(a, opened.chapter, limit, is_comic))
                .map(|a| (opened.book.title.clone(), a)),
        );
        cards
    }

    /// Only match user-authored scene anchors in the other medium.
    /// Show their location, never a preview of the other book's text.
    pub fn adaptations(&self) -> HashMap<String, Vec<(String, Annotation)>> {
        let mut out: HashMap<String, Vec<(String, Annotation)>> = HashMap::new();
        let (Some(o), Some(store)) = (self.opened(), self.store.as_ref()) else {
            return out;
        };
        let Some(series) = o.book.series.as_deref() else {
            return out;
        };
        for (b, _) in self.library.get().volumes(series) {
            if b.format.media() == o.book.format.media() {
                continue;
            }
            for note in store.annotations(&b.id).unwrap_or_default() {
                if let Some(key) = crate::memory::scene_key(&note.note) {
                    out.entry(key).or_default().push((b.title.clone(), note));
                }
            }
        }
        out
    }

    pub fn visit_card(&self, a: &Annotation) {
        self.close_contents();
        if self
            .opened
            .get_untracked()
            .is_some_and(|o| o.book.id == a.book_id)
        {
            self.jump_to_annotation(a);
        } else {
            self.close();
            self.open_entry(a);
        }
    }

    /// Saved bookmarks for the open book.
    pub fn bookmarks(&self) -> Vec<Bookmark> {
        self.bookmarks.get()
    }

    /// Saved highlights and notes for the open book.
    pub fn annotations(&self) -> Vec<Annotation> {
        self.annotations.get()
    }

    /// Whether the highlight/note composer popover is open.
    pub fn note_composer_open(&self) -> bool {
        self.note_composer_open.get()
    }

    /// Current excerpt draft in the note composer.
    pub fn note_quote(&self) -> String {
        self.note_quote.get()
    }

    /// Updates the excerpt draft in the note composer.
    pub fn set_note_quote(&self, quote: &str) {
        self.note_quote.set(quote.to_owned());
    }

    /// Current commentary draft in the note composer.
    pub fn note_draft(&self) -> String {
        self.note_draft.get()
    }

    /// Updates the commentary draft in the note composer.
    pub fn set_note_draft(&self, note: &str) {
        self.note_draft.set(note.to_owned());
    }

    /// Selected highlight color in the note composer.
    pub fn note_color(&self) -> HighlightTone {
        self.note_color.get()
    }

    /// Changes the selected highlight color in the note composer.
    pub fn set_note_color(&self, color: HighlightTone) {
        self.note_color.set(color);
    }

    /// Loads bookmarks and annotations for `book_id` from SQLite.
    pub(super) fn load_book_notes(&self, book_id: &BookId) {
        let Some(store) = self.store.as_ref() else {
            self.bookmarks.set(Vec::new());
            self.annotations.set(Vec::new());
            return;
        };
        let marks = store.bookmarks(book_id).unwrap_or_default();
        let notes = store.annotations(book_id).unwrap_or_default();
        self.bookmarks.set(marks);
        self.annotations.set(notes);
    }

    /// Returns the bookmark matching the reader's current chapter and page, if any.
    pub(super) fn current_page_bookmark(&self) -> Option<Bookmark> {
        if self.showing_translation() {
            return None;
        }
        let opened = self.opened.get()?;
        let chapter = opened.chapter;
        let marks = self.bookmarks.get();
        if self.current_is_comic() {
            let page = self.comic().page;
            return marks.into_iter().find(|mark| {
                mark.chapter == chapter
                    && matches!(mark.position, Position::Page { index } if index == page)
            });
        }
        let pagination = self.pagination.get();
        let start = usize::try_from(pagination.start()).unwrap_or(0);
        let end = pagination
            .next_start()
            .and_then(|value| usize::try_from(value).ok());
        marks.into_iter().find(|mark| {
            mark.chapter == chapter
                && match mark.position {
                    Position::Text { utf16_offset } => {
                        utf16_offset >= start && end.is_none_or(|limit| utf16_offset < limit)
                    }
                    Position::Page { .. } => false,
                }
        })
    }

    /// Extracts a short snippet from the current text page starting at its UTF-16 offset.
    pub(super) fn current_page_snippet(&self, max_chars: usize) -> String {
        let Some(opened) = self.opened.get_untracked() else {
            return String::new();
        };
        let Some(ChapterBody::Text(body)) =
            opened.current().and_then(|chapter| chapter.body.as_ref())
        else {
            return String::new();
        };
        let start_utf16 = self.pagination.get_untracked().start() as usize;
        let mut seen_utf16 = 0usize;
        let mut byte_start = 0usize;
        for (idx, ch) in body.char_indices() {
            if seen_utf16 >= start_utf16 {
                byte_start = idx;
                break;
            }
            seen_utf16 += ch.len_utf16();
            byte_start = idx + ch.len_utf8();
        }
        let slice = body.get(byte_start..).unwrap_or("");
        let first_line = slice
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .unwrap_or("");
        let mut out = String::new();
        for ch in first_line.chars().take(max_chars) {
            out.push(ch);
        }
        if first_line.chars().count() > max_chars {
            out.push('…');
        }
        out
    }

    /// Shows a brief HUD toast that clears automatically after 2.2 seconds.
    pub(super) fn flash_notice(&self, message: SharedString) {
        let token = self.notice_token.get().wrapping_add(1);
        self.notice_token.set(token);
        self.notice.set(Some(message));
        let state = self.clone();
        set_timeout(Duration::from_millis(2200), move || {
            if state.notice_token.get() == token {
                state.notice.set(None);
            }
        });
    }

    /// Immediately clears any transient HUD toast.
    pub(super) fn clear_notice(&self) {
        let token = self.notice_token.get().wrapping_add(1);
        self.notice_token.set(token);
        self.notice.set(None);
    }

    /// Long-pressed comic `(chapter, page_index)` currently showing the action bar.
    pub fn comic_selection(&self) -> Option<(usize, usize)> {
        self.comic_selection.get()
    }

    /// Opens the floating bookmark/note action bar for a specific comic `page_index`.
    pub fn open_comic_page_menu(&self, page_index: usize) {
        let Some(opened) = self.opened.get_untracked() else {
            return;
        };
        self.comic_selection.set(Some((opened.chapter, page_index)));
    }

    /// Dismisses the comic page action bar.
    pub fn clear_comic_selection(&self) {
        self.comic_selection.set(None);
    }

    /// Whether a specific comic `page_index` in the current chapter has a bookmark.
    pub fn is_comic_page_bookmarked(&self, page_index: usize) -> bool {
        let Some(opened) = self.opened.get() else {
            return false;
        };
        self.bookmarks.get().into_iter().any(|mark| {
            mark.chapter == opened.chapter
                && matches!(mark.position, Position::Page { index } if index == page_index)
        })
    }

    /// Adds or removes a bookmark on a specific comic `page_index`.
    pub fn toggle_comic_page_bookmark(&self, page_index: usize) {
        let Some(opened) = self.opened.get_untracked() else {
            return;
        };
        let existing = self.bookmarks.get_untracked().into_iter().find(|mark| {
            mark.chapter == opened.chapter
                && matches!(mark.position, Position::Page { index } if index == page_index)
        });
        if let Some(mark) = existing {
            self.remove_bookmark(mark.id);
            self.comic_selection.set(None);
            self.flash_notice(t!("reader.bookmark_removed").into());
            return;
        }
        let bookmark = Bookmark {
            id: 0,
            book_id: opened.book.id.clone(),
            chapter: opened.chapter,
            position: Position::Page { index: page_index },
            label: t!(
                "comic.page_of",
                page = page_index + 1,
                total = self.current_comic_total()
            )
            .to_string(),
            created_at: now_ms(),
        };
        if let Some(store) = self.store.as_ref()
            && let Err(error) = store.add_bookmark(&bookmark)
        {
            log::warn!("comic bookmark add: {error}");
            return;
        }
        self.load_book_notes(&opened.book.id);
        self.comic_selection.set(None);
        self.flash_notice(t!("reader.bookmark_added").into());
    }

    /// Opens the note composer anchored to a specific comic `page_index`.
    pub fn open_note_composer_for_comic_page(&self, page_index: usize) {
        self.typography_open.set(false);
        self.contents.set(false);
        self.reader_immersive.set(false);
        self.comic_selection.set(None);
        let offset = u32::try_from(page_index).unwrap_or(0);
        self.note_range.set(Some((offset, offset)));
        self.note_quote.set(
            t!(
                "comic.page_of",
                page = page_index + 1,
                total = self.current_comic_total()
            )
            .to_string(),
        );
        self.note_draft.set(String::new());
        self.note_color.set(HighlightTone::Yellow);
        self.note_composer_open.set(true);
    }

    /// Active text selection in the novel reader, when any.
    pub fn text_selection(&self) -> Option<TextSelection> {
        self.text_selection.get()
    }

    /// Stores the latest `TextGeometry` reported by the prose text engine so
    /// highlights, bookmark pins, and pointer hit-testing stay locked to the
    /// reflowed text across font-size and window-size changes.
    pub fn set_text_geometry(&self, geometry: TextGeometry) {
        *self.text_geometry.borrow_mut() = Some(geometry);
        let next = self.text_layout_epoch.get_untracked().wrapping_add(1);
        self.text_layout_epoch.set(next);
    }

    /// Starts a pointer text selection at `point` (in the prose text's local
    /// coordinates, including the current page's vertical offset).
    pub fn begin_text_select(&self, point: Point<Points>, clicks: u32) {
        if self.showing_translation() {
            return;
        }
        let Some(opened) = self.opened.get_untracked() else {
            return;
        };
        let offset = {
            let guard = self.text_geometry.borrow();
            let Some(geometry) = guard.as_ref() else {
                return;
            };
            geometry.hit_test(point).offset
        };
        self.selection_anchor.set(Some(offset));
        self.selection_clicks.set(clicks);
        self.text_selection.set(Some(TextSelection {
            chapter: opened.chapter,
            start: offset,
            end: offset,
            quote: String::new(),
            dragging: true,
        }));
    }

    /// Extends an active pointer drag selection to `point`.
    pub fn drag_text_select(&self, point: Point<Points>) {
        let Some(anchor) = self.selection_anchor.get() else {
            return;
        };
        let Some(opened) = self.opened.get_untracked() else {
            return;
        };
        let focus = {
            let guard = self.text_geometry.borrow();
            let Some(geometry) = guard.as_ref() else {
                return;
            };
            geometry.hit_test(point).offset
        };
        let (start, end) = if anchor <= focus {
            (anchor, focus)
        } else {
            (focus, anchor)
        };
        let quote = self.chapter_slice_utf16(opened.chapter, start, end);
        self.text_selection.set(Some(TextSelection {
            chapter: opened.chapter,
            start,
            end,
            quote,
            dragging: true,
        }));
    }

    /// Finishes a pointer selection on true `MouseUp`. Double-clicking selects
    /// the whole paragraph under `point` and opens the floating highlight/note/
    /// bookmark toolbar.
    pub fn end_text_select(&self, point: Point<Points>) {
        let anchor = self.selection_anchor.take();
        let clicks = self.selection_clicks.replace(0);
        let Some(opened) = self.opened.get_untracked() else {
            self.text_selection.set(None);
            return;
        };
        if let Some(current) = self.text_selection.get_untracked()
            && current.start < current.end
            && !current.quote.trim().is_empty()
        {
            self.text_selection.set(Some(TextSelection {
                dragging: false,
                ..current
            }));
            return;
        }
        if clicks >= 2 {
            let offset = anchor.or_else(|| {
                self.text_geometry
                    .borrow()
                    .as_ref()
                    .map(|g| g.hit_test(point).offset)
            });
            if let Some(offset) = offset
                && let Some(ChapterBody::Text(body)) =
                    opened.current().and_then(|chapter| chapter.body.as_ref())
            {
                let (start, end) = paragraph_bounds_utf16(body, offset);
                let quote = slice_utf16(body, start, end);
                if start < end && !quote.trim().is_empty() {
                    self.text_selection.set(Some(TextSelection {
                        chapter: opened.chapter,
                        start,
                        end,
                        quote,
                        dragging: false,
                    }));
                    return;
                }
            }
        }
        self.text_selection.set(None);
    }

    /// Dismisses the active text selection and its floating action bar.
    pub fn clear_text_selection(&self) {
        self.selection_anchor.set(None);
        self.text_selection.set(None);
    }

    /// Saves the active text selection directly as a highlight in `tone`.
    pub fn highlight_selection(&self, tone: HighlightTone) {
        let Some(opened) = self.opened.get_untracked() else {
            return;
        };
        let Some(sel) = self.text_selection.get_untracked() else {
            return;
        };
        if sel.start >= sel.end || sel.quote.trim().is_empty() {
            self.clear_text_selection();
            return;
        }
        let now = now_ms();
        let annotation = Annotation {
            id: 0,
            book_id: opened.book.id.clone(),
            chapter: sel.chapter,
            offset: sel.start,
            end_offset: sel.end,
            quote: sel.quote.trim().to_owned(),
            note: String::new(),
            color: tone,
            created_at: now,
            updated_at: now,
        };
        if let Some(store) = self.store.as_ref()
            && let Err(error) = store.add_annotation(&annotation)
        {
            log::warn!("highlight add: {error}");
            return;
        }
        self.load_book_notes(&opened.book.id);
        self.clear_text_selection();
        self.flash_notice(t!("reader.highlight_saved").into());
    }

    /// Opens the note composer pre-filled with the active text selection's exact
    /// UTF-16 range and quote.
    pub fn open_note_composer_from_selection(&self) {
        let Some(sel) = self.text_selection.get_untracked() else {
            self.open_note_composer();
            return;
        };
        self.typography_open.set(false);
        self.contents.set(false);
        self.reader_immersive.set(false);
        self.note_range.set(Some((sel.start, sel.end)));
        self.note_quote.set(sel.quote.trim().to_owned());
        self.note_draft.set(String::new());
        self.note_color.set(HighlightTone::Yellow);
        self.clear_text_selection();
        self.note_composer_open.set(true);
    }

    /// Places a bookmark anchored at the active text selection's exact UTF-16
    /// start offset (immune to font-size repagination).
    pub fn bookmark_selection(&self) {
        let Some(opened) = self.opened.get_untracked() else {
            return;
        };
        let Some(sel) = self.text_selection.get_untracked() else {
            self.toggle_current_bookmark();
            return;
        };
        let mut label = String::new();
        for ch in sel.quote.trim().chars().take(48) {
            label.push(if ch == '\n' || ch == '\r' { ' ' } else { ch });
        }
        if sel.quote.trim().chars().count() > 48 {
            label.push('…');
        }
        let bookmark = Bookmark {
            id: 0,
            book_id: opened.book.id.clone(),
            chapter: sel.chapter,
            position: Position::Text {
                utf16_offset: sel.start as usize,
            },
            label,
            created_at: now_ms(),
        };
        if let Some(store) = self.store.as_ref()
            && let Err(error) = store.add_bookmark(&bookmark)
        {
            log::warn!("bookmark add: {error}");
            return;
        }
        self.load_book_notes(&opened.book.id);
        self.clear_text_selection();
        self.flash_notice(t!("reader.bookmark_added").into());
    }

    /// Note currently shown in the inline hover/click preview card, if any.
    pub fn active_note_preview(&self) -> Option<Annotation> {
        self.active_note_preview.get()
    }

    /// Shows the floating preview card for `annotation`.
    pub fn show_note_preview(&self, annotation: Annotation) {
        self.active_note_preview.set(Some(annotation));
    }

    /// Dismisses the floating note preview card.
    pub fn clear_note_preview(&self) {
        self.active_note_preview.set(None);
    }

    /// Whether the novel-comic cross-media scene comparison view is open.
    pub fn compare_open(&self) -> bool {
        self.compare_open.get()
    }

    /// Toggles the cross-media scene comparison popover.
    pub fn toggle_compare(&self) {
        let next = !self.compare_open.get_untracked();
        if next {
            self.typography_open.set(false);
            self.ai_panel_open.set(false);
        }
        self.compare_open.set(next);
    }

    /// Closes the cross-media scene comparison popover.
    pub fn close_compare(&self) {
        self.compare_open.set(false);
    }

    /// Returns reflowed highlight rectangles and end-of-passage badge positions
    /// for every saved annotation in the current chapter.
    pub fn current_note_markers(&self) -> Vec<NoteMarker> {
        if self.showing_translation() {
            return vec![];
        }
        let _epoch = self.text_layout_epoch.get();
        let Some(opened) = self.opened.get() else {
            return Vec::new();
        };
        let notes = self.annotations.get();
        let guard = self.text_geometry.borrow();
        let Some(geometry) = guard.as_ref() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for annotation in notes {
            if annotation.chapter != opened.chapter || annotation.end_offset <= annotation.offset {
                continue;
            }
            let rects: Vec<Bounds<Points>> = geometry
                .range_rects(annotation.offset..annotation.end_offset)
                .into_iter()
                .filter(|r| r.size.width.0 >= 1.0)
                .collect();
            let Some(last) = rects.last() else {
                continue;
            };
            let tail = Point {
                x: Points(last.origin.x.0 + last.size.width.0 + 4.0),
                y: Points(last.origin.y.0 + (last.size.height.0 - 16.0).max(0.0) * 0.5),
            };
            out.push(NoteMarker {
                annotation,
                rects,
                tail,
            });
        }
        out
    }

    /// Returns reflowed paragraph tint rectangles and end-of-passage badge
    /// positions for every saved text bookmark in the current chapter.
    pub fn current_bookmark_markers(&self) -> Vec<BookmarkMarker> {
        if self.showing_translation() {
            return vec![];
        }
        let _epoch = self.text_layout_epoch.get();
        let Some(opened) = self.opened.get() else {
            return Vec::new();
        };
        let Some(ChapterBody::Text(body)) =
            opened.current().and_then(|chapter| chapter.body.as_ref())
        else {
            return Vec::new();
        };
        let marks = self.bookmarks.get();
        let guard = self.text_geometry.borrow();
        let Some(geometry) = guard.as_ref() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for bookmark in marks {
            if bookmark.chapter != opened.chapter {
                continue;
            }
            let Position::Text { utf16_offset } = bookmark.position else {
                continue;
            };
            let Ok(offset) = u32::try_from(utf16_offset) else {
                continue;
            };
            let (p_start, p_end) = paragraph_bounds_utf16(body, offset);
            let rects: Vec<Bounds<Points>> = if p_start < p_end {
                geometry
                    .range_rects(p_start..p_end)
                    .into_iter()
                    .filter(|r| r.size.width.0 >= 1.0)
                    .collect()
            } else {
                Vec::new()
            };
            let tail = if let Some(last) = rects.last() {
                Point {
                    x: Points(last.origin.x.0 + last.size.width.0 + 4.0),
                    y: Points(last.origin.y.0 + (last.size.height.0 - 16.0).max(0.0) * 0.5),
                }
            } else if let Some(caret) =
                geometry.caret_rect(TextPosition::new(offset, Affinity::Downstream))
            {
                Point {
                    x: Points(caret.origin.x.0 + 4.0),
                    y: Points(caret.origin.y.0 + 2.0),
                }
            } else {
                continue;
            };
            out.push(BookmarkMarker {
                bookmark,
                rects,
                tail,
            });
        }
        out
    }

    /// Returns the reflowed highlight rectangles for the active pointer selection.
    pub fn current_selection_rects(&self) -> Vec<Bounds<Points>> {
        let _epoch = self.text_layout_epoch.get();
        let Some(sel) = self.text_selection.get() else {
            return Vec::new();
        };
        if sel.start >= sel.end {
            return Vec::new();
        }
        let guard = self.text_geometry.borrow();
        let Some(geometry) = guard.as_ref() else {
            return Vec::new();
        };
        geometry.range_rects(sel.start..sel.end)
    }

    pub(super) fn chapter_slice_utf16(&self, chapter_idx: usize, start: u32, end: u32) -> String {
        let Some(opened) = self.opened.get_untracked() else {
            return String::new();
        };
        let Some(ChapterBody::Text(body)) = opened
            .chapters
            .get(chapter_idx)
            .and_then(|chapter| chapter.body.as_ref())
        else {
            return String::new();
        };
        slice_utf16(body, start, end)
    }

    /// Adds or removes a bookmark at the reader's current place.
    pub fn toggle_current_bookmark(&self) {
        if !self.require_original() {
            return;
        }
        let Some(opened) = self.opened.get_untracked() else {
            return;
        };
        if let Some(existing) = self.current_page_bookmark() {
            self.remove_bookmark(existing.id);
            self.flash_notice(t!("reader.bookmark_removed").into());
            return;
        }
        let (position, label) = if self.current_is_comic() {
            let page = self.comic_untracked().page;
            (
                Position::Page { index: page },
                t!(
                    "comic.page_of",
                    page = page + 1,
                    total = self.current_comic_total()
                )
                .to_string(),
            )
        } else {
            let offset = self.pagination.get_untracked().start() as usize;
            let snippet = self.current_page_snippet(48);
            (
                Position::Text {
                    utf16_offset: offset,
                },
                snippet,
            )
        };
        let mut bookmark = Bookmark {
            id: 0,
            book_id: opened.book.id.clone(),
            chapter: opened.chapter,
            position,
            label,
            created_at: now_ms(),
        };
        if let Some(store) = self.store.as_ref() {
            match store.add_bookmark(&bookmark) {
                Ok(id) => bookmark.id = id,
                Err(error) => {
                    log::warn!("bookmark add: {error}");
                    return;
                }
            }
        }
        self.load_book_notes(&opened.book.id);
        self.flash_notice(t!("reader.bookmark_added").into());
    }

    pub(super) fn current_comic_total(&self) -> usize {
        self.opened
            .get_untracked()
            .and_then(|opened| {
                opened
                    .current()
                    .and_then(|chapter| match chapter.body.as_ref() {
                        Some(ChapterBody::Images(pages)) => Some(pages.len()),
                        _ => None,
                    })
            })
            .unwrap_or(0)
    }

    /// Removes a bookmark by id.
    pub fn remove_bookmark(&self, id: i64) {
        if let Some(store) = self.store.as_ref()
            && let Err(error) = store.remove_bookmark(id)
        {
            log::warn!("bookmark remove: {error}");
        }
        if let Some(opened) = self.opened.get_untracked() {
            self.load_book_notes(&opened.book.id);
        }
    }

    /// Jumps to a saved bookmark and closes the drawer.
    pub fn jump_to_bookmark(&self, bookmark: &Bookmark) {
        match bookmark.position {
            Position::Text { utf16_offset } => {
                let offset = u32::try_from(utf16_offset).unwrap_or(0);
                self.open_chapter_at(bookmark.chapter, offset);
            }
            Position::Page { index } => {
                self.open_comic_at(bookmark.chapter, index);
            }
        }
    }

    /// Opens the highlight & note composer seeded with the current page's
    /// first non-empty paragraph (so saving highlights it cleanly in prose).
    pub fn open_note_composer(&self) {
        if !self.require_original() {
            return;
        }
        if self.current_is_comic() || self.current_has_images() {
            return;
        }
        self.typography_open.set(false);
        self.contents.set(false);
        self.reader_immersive.set(false);
        let page_start = self.pagination.get_untracked().start();
        let range = self.opened.get_untracked().and_then(|opened| {
            let ChapterBody::Text(body) = opened.current()?.body.as_ref()? else {
                return None;
            };
            let (s, e) = paragraph_bounds_utf16(body, page_start);
            let quote = slice_utf16(body, s, e);
            if s < e && !quote.trim().is_empty() {
                Some((s, e, quote))
            } else {
                None
            }
        });
        if let Some((s, e, quote)) = range {
            self.note_range.set(Some((s, e)));
            self.note_quote.set(quote.trim().to_owned());
        } else {
            self.note_range.set(None);
            self.note_quote.set(self.current_page_snippet(140));
        }
        self.note_draft.set(String::new());
        self.note_color.set(HighlightTone::Yellow);
        self.note_composer_open.set(true);
    }

    /// Closes the highlight & note composer without saving.
    pub fn close_note_composer(&self) {
        self.note_range.set(None);
        self.note_composer_open.set(false);
    }

    /// Persists the draft highlight & note in the composer.
    pub fn save_annotation(&self) {
        let Some(opened) = self.opened.get_untracked() else {
            return;
        };
        let quote = self.note_quote.get_untracked().trim().to_owned();
        let note = self.note_draft.get_untracked().trim().to_owned();
        if quote.is_empty() && note.is_empty() {
            self.note_range.set(None);
            self.note_composer_open.set(false);
            return;
        }
        let final_quote = if quote.is_empty() && !self.showing_translation() {
            self.current_page_snippet(80)
        } else {
            quote
        };
        let (start, end) = self.note_range.take().unwrap_or_else(|| {
            let start = self.pagination.get_untracked().start();
            let len = u32::try_from(final_quote.encode_utf16().count()).unwrap_or(0);
            (start, start.saturating_add(len))
        });
        let now = now_ms();
        let annotation = Annotation {
            id: 0,
            book_id: opened.book.id.clone(),
            chapter: opened.chapter,
            offset: start,
            end_offset: end,
            quote: final_quote,
            note,
            color: self.note_color.get_untracked(),
            created_at: now,
            updated_at: now,
        };
        if let Some(store) = self.store.as_ref()
            && let Err(error) = store.add_annotation(&annotation)
        {
            log::warn!("annotation add: {error}");
            return;
        }
        self.load_book_notes(&opened.book.id);
        self.note_composer_open.set(false);
        self.flash_notice(t!("reader.note_saved").into());
    }

    /// Removes a saved highlight/note by id.
    pub fn remove_annotation(&self, id: i64) {
        if self
            .active_note_preview
            .get_untracked()
            .is_some_and(|preview| preview.id == id)
        {
            self.active_note_preview.set(None);
        }
        if let Some(store) = self.store.as_ref()
            && let Err(error) = store.remove_annotation(id)
        {
            log::warn!("annotation remove: {error}");
        }
        if let Some(opened) = self.opened.get_untracked() {
            self.load_book_notes(&opened.book.id);
        }
    }

    /// Jumps to a saved highlight/note and closes the drawer.
    pub fn jump_to_annotation(&self, annotation: &Annotation) {
        if self.current_is_comic() {
            self.open_comic_at(annotation.chapter, annotation.offset as usize);
        } else {
            self.open_chapter_at(annotation.chapter, annotation.offset);
        }
    }

    /// Exports the open book's bookmarks and notes to a Markdown file.
    pub fn export_book_notes(&self) {
        let Some(opened) = self.opened.get_untracked() else {
            return;
        };
        let Some(dir) = self.exports_dir.as_ref() else {
            return;
        };
        let titles: Vec<String> = opened.chapters.iter().map(|c| c.title.clone()).collect();
        let marks = self.bookmarks.get_untracked();
        let notes = self.annotations.get_untracked();
        let markdown = export_notes_markdown(&opened.book, &titles, &marks, &notes);
        if let Err(error) = std::fs::create_dir_all(dir) {
            self.notice.set(Some(error.to_string().into()));
            return;
        }
        let safe_name: String = opened
            .book
            .title
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || c == '-' || c == '_' || c > '\u{7f}' {
                    c
                } else {
                    '_'
                }
            })
            .take(60)
            .collect();
        let filename = format!(
            "{}-notes.md",
            if safe_name.is_empty() {
                "kanso"
            } else {
                &safe_name
            }
        );
        let path = dir.join(&filename);
        match std::fs::write(&path, markdown) {
            Ok(()) => {
                self.flash_notice(
                    t!("reader.notes_exported", path = path.display().to_string())
                        .to_string()
                        .into(),
                );
            }
            Err(error) => {
                self.flash_notice(error.to_string().into());
            }
        }
    }
}
