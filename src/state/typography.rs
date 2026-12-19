//! Novel typography, vertical/ruby/facing layout, OpenCC script conversion, and TTS.

use std::rc::Rc;

use kanso_ai::TranslationDisplayMode;
use kanso_core::{Book, BookId};
use kanso_formats::ChapterBody;
use nsh_core::prelude::*;

use crate::comic::Comic;
use crate::preferences::{
    FONT_SIZE_DEFAULT, FONT_SIZE_MAX, FONT_SIZE_MIN, FONT_SIZE_STEP, LayoutProfile, LineSpacing,
    ReaderPaper, parse_font_size,
};
use crate::script::Script;

use super::helpers::{first_sentence, short_cite, slice_utf16};
use super::{AppState, Excerpt};

impl AppState {
    /// Whether the reader's `Aa` typography popover is open.
    pub fn typography_open(&self) -> bool {
        self.typography_open.get()
    }

    /// Toggles the reader's `Aa` typography popover.
    pub fn toggle_typography(&self) {
        let next = !self.typography_open.get_untracked();
        if next {
            self.contents.set(false);
            self.reader_immersive.set(false);
        }
        self.typography_open.set(next);
    }

    /// Closes the reader's `Aa` typography popover.
    pub fn close_typography(&self) {
        self.typography_open.set(false);
    }

    /// Whether the reader is currently hiding chrome bars for focus.
    pub fn reader_immersive(&self) -> bool {
        self.reader_immersive.get()
    }

    /// Toggles reader immersive focus mode (hides top bar & bottom pill).
    pub fn toggle_reader_immersive(&self) {
        let next = !self.reader_immersive.get_untracked();
        if next {
            self.contents.set(false);
            self.typography_open.set(false);
        }
        self.reader_immersive.set(next);
    }

    /// Leaves reader immersive mode so chrome bars are shown.
    pub fn show_reader_chrome(&self) {
        self.reader_immersive.set(false);
    }

    /// The novel reader's prose font size, in points.
    pub fn reader_font_size(&self) -> f32 {
        self.reader_font_size.get()
    }

    /// Steps the novel reader's prose font size by `delta` steps (`-1` or `+1`).
    pub fn step_reader_font_size(&self, delta: i32) {
        let next = (self.reader_font_size.get_untracked() + delta as f32 * FONT_SIZE_STEP)
            .clamp(FONT_SIZE_MIN, FONT_SIZE_MAX)
            .round();
        if (next - self.reader_font_size.get_untracked()).abs() > 0.1 {
            self.reader_font_size.set(next);
            self.save_layout();
        }
    }

    /// The novel reader's line-height rhythm.
    pub fn reader_spacing(&self) -> LineSpacing {
        self.reader_spacing.get()
    }

    /// Updates and remembers the novel reader's line-height rhythm.
    pub fn set_reader_spacing(&self, spacing: LineSpacing) {
        self.reader_spacing.set(spacing);
        self.save_layout();
    }

    /// The novel reader's page paper tint.
    pub fn reader_paper(&self) -> ReaderPaper {
        self.reader_paper.get()
    }

    /// Updates and remembers the novel reader's page paper tint.
    pub fn set_reader_paper(&self, paper: ReaderPaper) {
        self.reader_paper.set(paper);
        self.save_layout();
    }

    pub fn vertical(&self) -> bool {
        self.vertical.get()
    }
    pub fn toggle_vertical(&self) {
        let enabled = !self.vertical.get_untracked();
        self.vertical.set(enabled);
        self.clear_text_selection();
        *self.text_geometry.borrow_mut() = None;
        if let Some(o) = self.opened.get_untracked() {
            self.remember(
                &format!("vertical/{}", o.book.id.as_str()),
                if enabled { "1" } else { "0" },
            );
        }
    }

    pub fn facing(&self) -> bool {
        self.facing.get()
    }

    /// Whether Japanese furigana (振り仮名 / ルビ) styling and vertical side
    /// readings are enabled for the open book.
    pub fn ruby(&self) -> bool {
        self.ruby.get()
    }

    /// Toggles Japanese furigana readings for the open book.
    pub fn toggle_ruby(&self) {
        let enabled = !self.ruby.get_untracked();
        self.ruby.set(enabled);
        self.text_layout_epoch.update(|v| *v = v.wrapping_add(1));
        if let Some(o) = self.opened.get_untracked() {
            self.remember(
                &format!("ruby/{}", o.book.id.as_str()),
                if enabled { "1" } else { "0" },
            );
        }
    }
    pub fn toggle_facing(&self) {
        let enabled = !self.facing.get_untracked();
        self.facing.set(enabled);
        if let Some(o) = self.opened.get_untracked() {
            self.remember(
                &format!("facing/{}", o.book.id.as_str()),
                if enabled { "1" } else { "0" },
            );
        }
    }

    pub(super) fn save_layout(&self) {
        if let Some(opened) = self.opened.get_untracked() {
            let profile = LayoutProfile(
                self.reader_font_size.get_untracked(),
                self.reader_spacing.get_untracked(),
                self.reader_paper.get_untracked(),
            );
            self.remember(
                &format!("profile/{}", opened.book.id.as_str()),
                &profile.encode(),
            );
        }
    }

    pub fn apply_profile(&self, profile: LayoutProfile) {
        self.reader_font_size.set(profile.0);
        self.reader_spacing.set(profile.1);
        self.reader_paper.set(profile.2);
        self.save_layout();
    }

    pub(super) fn stop_speech(&self) {
        #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
        if let Some(stop) = self.speech_stop.borrow_mut().take() {
            let _ = stop.send(());
            self.speaking.set(false);
            self.speaking_range.set(None);
        }
    }

    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    pub fn speaking(&self) -> bool {
        self.speaking.get()
    }

    /// Reflowed highlight rectangles for the sentence currently being spoken aloud.
    pub fn current_speaking_rects(&self) -> Vec<Bounds<Points>> {
        #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
        {
            let _epoch = self.text_layout_epoch.get();
            let Some((start, end)) = self.speaking_range.get() else {
                return Vec::new();
            };
            let borrow = self.text_geometry.borrow();
            let Some(geo) = borrow.as_ref() else {
                return Vec::new();
            };
            geo.range_rects(start..end)
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            Vec::new()
        }
    }

    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    pub fn toggle_speech(&self) {
        if self.speaking.get_untracked() {
            self.stop_speech();
            return;
        }
        self.close_typography();
        self.start_page_speech();
    }

    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    fn start_page_speech(&self) {
        let Some(o) = self.opened_untracked() else {
            return;
        };
        let Some(ChapterBody::Text(source)) = o.current().and_then(|c| c.body.as_ref()) else {
            return;
        };
        let displayed = match (
            self.translation_mode.get_untracked(),
            self.translated_chapter.get_untracked(),
        ) {
            (TranslationDisplayMode::Replace, Some(t)) => t,
            (TranslationDisplayMode::Bilingual, Some(t)) => {
                kanso_ai::build_bilingual_text(source, &t)
            }
            _ => self.display_source(source.clone()),
        };
        let page = self.pagination.get_untracked();
        if page.is_pending() || page.lines().is_empty() {
            return;
        }
        let start_u16 = page.start();
        let text = slice_utf16(&displayed, start_u16, page.next_start().unwrap_or(u32::MAX));
        let sentences = crate::speech::split_sentences_utf16(&text, start_u16);
        if sentences.is_empty() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let tx = Rc::new(tx);
        *self.speech_stop.borrow_mut() = Some(tx.clone());
        self.speaking.set(true);
        let state = self.clone();
        Owner::detached().run(move || {
            spawn(async move {
                let mut rx = rx;
                let mut completed_page = true;
                for (seg_start, seg_end, sentence) in sentences {
                    if !state
                        .speech_stop
                        .borrow()
                        .as_ref()
                        .is_some_and(|active| Rc::ptr_eq(active, &tx))
                    {
                        completed_page = false;
                        break;
                    }
                    state.speaking_range.set(Some((seg_start, seg_end)));
                    let step = blocking(move || {
                        let res = crate::speech::read_sentence(sentence, &rx);
                        (res, rx)
                    })
                    .await;
                    match step {
                        Ok((Ok(true), returned_rx)) => {
                            rx = returned_rx;
                        }
                        Ok((Ok(false), _)) => {
                            completed_page = false;
                            break;
                        }
                        _ => {
                            if state
                                .speech_stop
                                .borrow()
                                .as_ref()
                                .is_some_and(|active| Rc::ptr_eq(active, &tx))
                            {
                                state.stop_speech();
                                state.flash_notice(t!("reader.speech_error").into());
                            }
                            return;
                        }
                    }
                }
                if state
                    .speech_stop
                    .borrow()
                    .as_ref()
                    .is_some_and(|active| Rc::ptr_eq(active, &tx))
                {
                    let has_more = state.pagination.get_untracked().next_start().is_some();
                    state.stop_speech();
                    if completed_page && has_more {
                        state.turn_page(1);
                        state.start_page_speech();
                    }
                }
            })
        });
    }

    pub fn script(&self) -> Script {
        self.script.get()
    }
    pub fn set_script(&self, mode: Script) {
        if let Some(o) = self.opened_untracked() {
            self.stop_speech();
            self.remember(&format!("script/{}", o.book.id.as_str()), mode.key());
            self.script.set(mode);
        }
    }

    pub(super) fn refresh_script(&self) {
        let mode = self.script.get();
        let opened = self.opened();
        self.converted.set(None);
        if mode == Script::Original {
            return;
        }
        let Some(o) = opened else {
            return;
        };
        let Some(ChapterBody::Text(body)) = o.current().and_then(|c| c.body.as_ref()) else {
            return;
        };
        let source = body.clone();
        let ready = self.converted;
        spawn(async move {
            if let Ok(pair) = blocking(move || {
                let result = mode.convert(&source);
                (mode, source, result)
            })
            .await
            {
                ready.set(Some(Rc::new(pair)));
            }
        });
    }

    pub fn display_source(&self, body: String) -> String {
        if let Some(pair) = self.converted.get()
            && pair.0 == self.script()
            && pair.1 == body
        {
            return pair.2.clone();
        }
        body
    }

    pub fn reader_family(&self) -> String {
        self.reader_family.get()
    }

    pub fn set_reader_family(&self, name: &str) {
        let Some(o) = self.opened.get_untracked() else {
            return;
        };
        let family = crate::theme::clean_family(name);
        self.remember(&format!("family/{}", o.book.id.as_str()), &family);
        self.reader_family.set(family);
        self.text_layout_epoch.update(|v| *v = v.wrapping_add(1));
    }

    pub(super) fn restore_layout(&self, id: &BookId) {
        let setting = |key: &str| {
            self.store
                .as_ref()
                .and_then(|s| s.setting(key).ok().flatten())
        };
        self.script.set(Script::from_key(
            &setting(&format!("script/{}", id.as_str())).unwrap_or_default(),
        ));
        self.reader_family
            .set(setting(&format!("family/{}", id.as_str())).unwrap_or_default());
        self.facing
            .set(setting(&format!("facing/{}", id.as_str())).as_deref() == Some("1"));
        self.vertical
            .set(setting(&format!("vertical/{}", id.as_str())).as_deref() == Some("1"));
        self.ruby
            .set(setting(&format!("ruby/{}", id.as_str())).as_deref() != Some("0"));
        let saved_comic = setting(&format!("comic/{}", id.as_str()));
        self.comic.update(|comic| {
            let page = comic.page;
            *comic = Comic {
                page,
                ..Comic::default()
            };
            if let Some(saved) = saved_comic.as_deref() {
                comic.apply_preferences(saved);
            }
        });
        let profile = setting(&format!("profile/{}", id.as_str()))
            .as_deref()
            .and_then(LayoutProfile::decode)
            .unwrap_or_else(|| {
                LayoutProfile(
                    setting("reader_font_size")
                        .as_deref()
                        .and_then(parse_font_size)
                        .unwrap_or(FONT_SIZE_DEFAULT),
                    setting("reader_spacing")
                        .as_deref()
                        .and_then(LineSpacing::from_key)
                        .unwrap_or_default(),
                    setting("reader_paper")
                        .as_deref()
                        .and_then(ReaderPaper::from_key)
                        .unwrap_or_default(),
                )
            });
        self.reader_font_size.set(profile.0);
        self.reader_spacing.set(profile.1);
        self.reader_paper.set(profile.2);
    }

    pub fn resume_fraction(&self, id: &BookId) -> Option<f32> {
        self.store.as_ref()?.preview(id).ok().flatten().map(|p| p.0)
    }

    /// A sentence from the first cached chapter of `book`, for the shelf's
    /// reading note. Books whose text is not cached have none.
    pub fn excerpt(&self, book: &Book) -> Option<Excerpt> {
        if let Some((_, text)) = self.store.as_ref()?.preview(&book.id).ok().flatten()
            && !text.is_empty()
        {
            return Some(Excerpt {
                text,
                cite: t!("library.last_read_excerpt").to_string(),
            });
        }
        if let Some(cached) = self.excerpts.borrow().get(&book.id) {
            return cached.clone();
        }
        let store = self.store.as_ref()?;
        let catalog = store.cached_catalog(&book.id).ok().flatten()?;
        let mut found = None;
        for chapter in catalog.chapters {
            if !chapter.cached {
                continue;
            }
            let Ok(Some(body)) = store.cached_chapter(&book.id, &chapter.url) else {
                continue;
            };
            if let Some(text) = first_sentence(&body) {
                found = Some(Excerpt {
                    text,
                    cite: short_cite(&chapter.title),
                });
                break;
            }
        }
        self.excerpts
            .borrow_mut()
            .insert(book.id.clone(), found.clone());
        found
    }

    /// Up to `count` catalog entries around the reader's place, as title
    /// and one-based chapter number. Empty when the catalog is not cached.
    pub fn catalog_preview(&self, book: &Book, count: usize) -> Vec<(String, usize)> {
        let entries = if let Some(cached) = self.catalogs.borrow().get(&book.id) {
            cached.clone()
        } else {
            let entries = self
                .store
                .as_ref()
                .and_then(|store| store.cached_catalog(&book.id).ok().flatten())
                .map(|catalog| {
                    catalog
                        .chapters
                        .into_iter()
                        .map(|chapter| (chapter.title, chapter.position + 1))
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            self.catalogs
                .borrow_mut()
                .insert(book.id.clone(), entries.clone());
            entries
        };
        if entries.is_empty() {
            return Vec::new();
        }
        let current = self
            .library
            .get()
            .progress(&book.id)
            .map_or(0, |progress| progress.chapter);
        let start = current.min(entries.len().saturating_sub(count));
        entries.into_iter().skip(start).take(count).collect()
    }
}
