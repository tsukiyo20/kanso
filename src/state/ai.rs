//! Local/OpenAI/Anthropic AI translation, comic VLM bubbles, glossary, study, and recaps.

use std::collections::HashMap;
use std::time::Duration;

use kanso_ai::{
    AiConfig, AiProviderPreset, ComicBubble, GlossaryEntry, TranslationDisplayMode,
    deserialize_comic_bubbles, serialize_comic_bubbles,
};
use kanso_core::{BookId, BookSource, Position, ReadingProgress, now_ms};
use kanso_formats::ChapterBody;
use kanso_store::AiTranslation;
use nsh_core::prelude::*;

use super::AppState;
use super::helpers::{next_text, recent_text};

impl AppState {
    // ── Local AI Translation & Reading Assistant (kanso-ai) ──────────────

    /// Current local/OpenAI-compatible AI provider configuration.
    pub fn ai_config(&self) -> AiConfig {
        self.ai_config.get()
    }

    /// Whether the reader's floating AI assistant popover is open.
    pub fn ai_panel_open(&self) -> bool {
        self.ai_panel_open.get()
    }

    /// Toggles the reader's floating AI assistant popover.
    pub fn toggle_ai_panel(&self) {
        let next = !self.ai_panel_open.get_untracked();
        if next {
            self.typography_open.set(false);
            self.contents.set(false);
            self.ai_error.set(None);
        }
        self.ai_panel_open.set(next);
    }

    /// Closes the reader's floating AI assistant popover.
    pub fn close_ai_panel(&self) {
        self.ai_panel_open.set(false);
    }

    /// Whether the AI model configuration modal is open.
    pub fn ai_settings_open(&self) -> bool {
        self.ai_settings_open.get()
    }

    /// Close button ref of the AI model configuration modal.
    pub fn ai_settings_close(&self) -> ElementRef {
        self.ai_settings_close
    }

    /// Opens the AI model configuration modal.
    pub fn open_ai_settings(&self) {
        self.ai_panel_open.set(false);
        self.settings_open.set(false);
        self.sync_open.set(false);
        self.sources_open.set(false);
        self.ai_error.set(None);
        self.ai_settings_open.set(true);
        let state = self.clone();
        set_timeout(Duration::from_millis(16), move || {
            state.ai_settings_close.focus()
        });
    }

    /// Closes the AI model configuration modal.
    pub fn close_ai_settings(&self) {
        self.ai_settings_open.set(false);
    }

    /// Whether probing `/models` on the configured AI endpoint is running.
    pub fn ai_probing(&self) -> bool {
        self.ai_probing.get()
    }

    /// Model IDs discovered from the configured AI endpoint.
    pub fn ai_models(&self) -> Vec<String> {
        self.ai_models.get()
    }

    /// Whether an AI translation or recap request is in flight.
    pub fn ai_busy(&self) -> bool {
        self.ai_busy.get()
    }

    /// Error message from the last AI request, if any.
    pub fn ai_error(&self) -> Option<SharedString> {
        self.ai_error.get()
    }

    /// How novel translation is displayed (`Off`, `Bilingual`, `Replace`).
    pub fn translation_mode(&self) -> TranslationDisplayMode {
        self.translation_mode.get()
    }

    /// Translated prose for the currently open novel chapter, when available.
    pub fn translated_chapter(&self) -> Option<String> {
        self.translated_chapter.get()
    }

    /// Translated speech bubbles for comic `page`, when available.
    pub fn comic_bubbles_for(&self, page: usize) -> Vec<ComicBubble> {
        self.comic_bubbles
            .get()
            .get(&page)
            .cloned()
            .unwrap_or_default()
    }

    pub fn edit_bubble(&self, which: Option<(usize, usize)>) {
        self.editing_bubble.set(which);
    }
    pub fn editing_bubble(&self) -> Option<ComicBubble> {
        let (page, index) = self.editing_bubble.get()?;
        self.comic_bubbles
            .get_untracked()
            .get(&page)?
            .get(index)
            .cloned()
    }
    pub fn commit_bubble(&self, value: ComicBubble) {
        let Some((page, index)) = self.editing_bubble.get_untracked() else {
            return;
        };
        let Some(o) = self.opened_untracked() else {
            return;
        };
        let mut bubbles = self.comic_bubbles_for(page);
        let Some(old) = bubbles.get_mut(index) else {
            return;
        };
        *old = value;
        let config = self.ai_config.get_untracked();
        if let Some(store) = &self.store
            && let Some(content) = serialize_comic_bubbles(&bubbles)
            && let Err(error) = store.save_ai_translation(&AiTranslation {
                book_id: &o.book.id,
                chapter: o.chapter,
                kind: &format!("comic:{page}"),
                target_lang: &config.target_lang,
                model: "manual",
                content: &content,
                updated_at: now_ms(),
            })
        {
            self.notice.set(Some(error.to_string().into()));
            return;
        }
        self.comic_bubbles.update(|map| {
            map.insert(page, bubbles);
        });
        self.edit_bubble(None);
    }

    /// Whether comic `page` has translated speech bubbles loaded.
    pub fn comic_has_bubbles(&self, page: usize) -> bool {
        self.comic_bubbles
            .get()
            .get(&page)
            .is_some_and(|bubbles| !bubbles.is_empty())
    }

    /// Whether comic bubble overlays are temporarily hidden to peek at original art.
    pub fn comic_peek_original(&self) -> bool {
        self.comic_peek_original.get()
    }

    /// Toggles temporarily hiding comic bubble overlays ("Peek Original").
    pub fn toggle_comic_peek_original(&self) {
        let next = !self.comic_peek_original.get_untracked();
        self.comic_peek_original.set(next);
    }

    /// Whether Kanso silently pre-translates the next 2 comic pages in the background.
    pub fn comic_auto_pretranslate(&self) -> bool {
        self.comic_auto_pretranslate.get()
    }

    /// Toggles background silent pre-translation of upcoming comic pages.
    pub fn toggle_comic_auto_pretranslate(&self) {
        let next = !self.comic_auto_pretranslate.get_untracked();
        self.comic_auto_pretranslate.set(next);
        self.remember("ai_comic_pretranslate", if next { "1" } else { "0" });
        if next && self.current_is_comic() {
            let page = self.comic_untracked().page;
            if self.comic_has_bubbles(page) {
                self.pretranslate_comic_ahead(page);
            }
        }
    }

    /// Per-book mandatory glossary terms.
    pub fn book_glossary(&self) -> Vec<GlossaryEntry> {
        self.book_glossary.get()
    }

    /// Draft source term input in the glossary editor.
    pub fn glossary_src_input(&self) -> String {
        self.glossary_src_input.get()
    }

    /// Updates the draft source term input.
    pub fn set_glossary_src_input(&self, value: String) {
        self.glossary_src_input.set(value);
    }

    /// Draft target term input in the glossary editor.
    pub fn glossary_dst_input(&self) -> String {
        self.glossary_dst_input.get()
    }

    /// Updates the draft target term input.
    pub fn set_glossary_dst_input(&self, value: String) {
        self.glossary_dst_input.set(value);
    }

    /// Whether the spoiler-free story recap modal is open.
    pub fn ai_recap_open(&self) -> bool {
        self.ai_recap_open.get()
    }

    /// Generated spoiler-free story recap text, if ready.
    pub fn ai_recap_text(&self) -> Option<String> {
        self.ai_recap_text.get()
    }

    /// Closes the spoiler-free story recap modal.
    pub fn close_ai_recap(&self) {
        self.ai_recap_open.set(false);
    }

    pub(super) fn persist_ai_config(&self, config: &AiConfig) {
        if let Some(json) = config.to_json() {
            self.remember("ai_config_v1", &json);
        }
    }

    pub(super) fn change_ai_connection(&self, config: AiConfig) {
        self.ai_error.set(None);
        self.ai_models.set(Vec::new());
        self.persist_ai_config(&config);
        self.ai_config.set(config);
    }

    /// Return to the last Chat Completions service after using Messages.
    pub fn restore_openai_preset(&self) {
        let last = self
            .store
            .as_ref()
            .and_then(|s| s.setting("ai_last_openai").ok().flatten());
        let preset = AiProviderPreset::OPENAI
            .into_iter()
            .find(|p| Some(p.label()) == last.as_deref())
            .unwrap_or(AiProviderPreset::Custom);
        self.set_ai_preset(preset);
    }

    /// Restore each service independently, including its own credentials.
    pub fn set_ai_preset(&self, preset: AiProviderPreset) {
        let current = self.ai_config.get_untracked();
        if current.preset == preset {
            return;
        }
        if !current.anthropic() {
            self.remember("ai_last_openai", current.preset.label());
        }
        let profile = |p: AiProviderPreset| format!("ai_profile_v1_{}", p.label());
        if let Some(json) = current.to_json() {
            self.remember(&profile(current.preset), &json);
        }
        let mut config = self
            .store
            .as_ref()
            .and_then(|s| s.setting(&profile(preset)).ok().flatten())
            .map(|raw| AiConfig::from_json(&raw))
            .filter(|c| c.preset == preset)
            .unwrap_or_else(|| {
                let mut c = AiConfig {
                    preset,
                    base_url: preset.default_url().to_owned(),
                    ..Default::default()
                };
                if preset != AiProviderPreset::Ollama {
                    c.text_model.clear();
                    c.vision_model.clear();
                }
                c
            });
        config.target_lang = current.target_lang;
        self.remember(&profile(preset), "");
        self.change_ai_connection(config);
    }

    /// Reset credentials when changing the destination.
    pub fn set_ai_base_url(&self, value: String) {
        let mut config = self.ai_config.get_untracked();
        if config.base_url == value {
            return;
        }
        config.base_url = value;
        config.api_key.clear();
        self.change_ai_connection(config);
    }

    /// Updates the optional AI API key.
    pub fn set_ai_api_key(&self, value: String) {
        let mut config = self.ai_config.get_untracked();
        config.api_key = value;
        self.change_ai_connection(config);
    }

    /// Updates the text model ID used for novel translation and recaps.
    pub fn set_ai_text_model(&self, value: String) {
        let mut config = self.ai_config.get_untracked();
        config.text_model = value;
        self.persist_ai_config(&config);
        self.ai_config.set(config);
    }

    /// Updates the vision model ID used for comic speech-bubble translation.
    pub fn set_ai_vision_model(&self, value: String) {
        let mut config = self.ai_config.get_untracked();
        config.vision_model = value;
        self.persist_ai_config(&config);
        self.ai_config.set(config);
    }

    /// Updates the translation target language and reloads cached translations.
    pub fn set_ai_target_lang(&self, value: String) {
        let mut config = self.ai_config.get_untracked();
        config.target_lang = value;
        self.persist_ai_config(&config);
        self.ai_config.set(config);
        self.refresh_chapter_ai_cache();
    }

    /// Probes `GET /models` on the configured AI endpoint to discover local models.
    pub fn probe_ai_models(&self) {
        if self.ai_probing.get_untracked() {
            return;
        }
        let config = self.ai_config.get_untracked();
        self.ai_models.set(Vec::new());
        self.ai_probing.set(true);
        self.ai_error.set(None);
        let state = self.clone();
        Owner::detached().run(move || {
            spawn(async move {
                let result = crate::ai::probe_models(&config).await;
                state.ai_probing.set(false);
                let active = state.ai_config.get_untracked();
                if active.preset != config.preset
                    || active.base_url != config.base_url
                    || active.api_key != config.api_key
                {
                    return;
                }
                match result {
                    Ok(models) if models.is_empty() => state
                        .ai_error
                        .set(Some(t!("ai.no_models").to_string().into())),
                    Ok(models) => {
                        state.ai_models.set(models);
                    }
                    Err(error) => {
                        state.ai_error.set(Some(error.into()));
                    }
                }
            });
        });
    }

    /// Sets the novel translation display mode (`Off`, `Bilingual`, `Replace`).
    pub(super) fn showing_translation(&self) -> bool {
        self.translation_mode() != TranslationDisplayMode::Off
            && self.translated_chapter().is_some()
    }

    pub(super) fn require_original(&self) -> bool {
        if self.showing_translation() {
            self.flash_notice(t!("ai.require_original").into());
            return false;
        }
        true
    }

    pub(super) fn reset_text_coordinates(&self, offset: u32) {
        self.stop_speech();
        self.clear_text_selection();
        self.active_note_preview.set(None);
        *self.text_geometry.borrow_mut() = None;
        self.pagination.update(|p| p.open_at(offset));
        self.text_layout_epoch
            .update(|epoch| *epoch = epoch.wrapping_add(1));
    }

    pub(super) fn show_translation(&self, text: String) {
        self.translated_chapter.set(Some(text));
        if self.translation_mode.get_untracked() == TranslationDisplayMode::Off {
            self.translation_mode.set(TranslationDisplayMode::Bilingual);
        }
        self.reset_text_coordinates(0);
    }

    pub(super) fn original_anchor(&self) -> u32 {
        let Some(o) = self.opened.get_untracked() else {
            return 0;
        };
        let library = self.library.get_untracked();
        match library.progress(&o.book.id) {
            Some(ReadingProgress {
                chapter,
                position: Position::Text { utf16_offset },
                ..
            }) if *chapter == o.chapter => *utf16_offset as u32,
            _ => 0,
        }
    }

    pub fn set_translation_mode(&self, mode: TranslationDisplayMode) {
        let old = self.translation_mode.get_untracked();
        self.translation_mode.set(mode);
        if old != mode && self.translated_chapter.get_untracked().is_some() {
            self.reset_text_coordinates(if mode == TranslationDisplayMode::Off {
                self.original_anchor()
            } else {
                0
            });
            return;
        }
        if mode != TranslationDisplayMode::Off && self.translated_chapter.get_untracked().is_none()
        {
            self.translate_current_chapter(false);
        } else {
            self.text_layout_epoch
                .update(|epoch| *epoch = epoch.wrapping_add(1));
        }
    }

    /// Loads per-book glossary terms and clears stale AI caches when opening a book.
    pub(super) fn load_book_ai_state(&self, book_id: &BookId) {
        self.ai_token.set(self.ai_token.get().wrapping_add(1));
        self.ai_busy.set(false);
        self.ai_error.set(None);
        self.ai_recap_open.set(false);
        self.ai_recap_text.set(None);
        self.translated_chapter.set(None);
        self.comic_bubbles.set(HashMap::new());
        self.comic_prefetch_inflight.borrow_mut().clear();
        self.comic_peek_original.set(false);
        let glossary = self
            .store
            .as_ref()
            .and_then(|store| store.book_glossary(book_id).ok())
            .unwrap_or_default()
            .into_iter()
            .map(|(source_term, target_term)| GlossaryEntry {
                source_term,
                target_term,
            })
            .collect();
        self.book_glossary.set(glossary);
    }

    /// Loads cached AI novel translation or comic bubbles for the current chapter/page.
    pub(super) fn refresh_chapter_ai_cache(&self) {
        self.ai_token.set(self.ai_token.get().wrapping_add(1));
        self.ai_busy.set(false);
        self.ai_error.set(None);
        let Some(opened) = self.opened.get_untracked() else {
            self.translated_chapter.set(None);
            self.comic_bubbles.set(HashMap::new());
            return;
        };
        let config = self.ai_config.get_untracked();
        if self.current_is_comic() {
            self.translated_chapter.set(None);
            self.comic_bubbles.set(HashMap::new());
            let page = self.comic_untracked().page;
            self.load_cached_comic_bubbles(page);
            return;
        }
        let cached = self.store.as_ref().and_then(|store| {
            store
                .ai_translation(
                    &opened.book.id,
                    opened.chapter,
                    "novel",
                    &config.target_lang,
                )
                .ok()
                .flatten()
        });
        self.translated_chapter.set(cached);
        self.text_layout_epoch
            .update(|epoch| *epoch = epoch.wrapping_add(1));
    }

    pub(super) fn load_cached_comic_bubbles(&self, page: usize) {
        let Some(opened) = self.opened.get_untracked() else {
            return;
        };
        let config = self.ai_config.get_untracked();
        let kind = format!("comic:{page}");
        let cached = self
            .store
            .as_ref()
            .and_then(|store| {
                store
                    .ai_translation(&opened.book.id, opened.chapter, &kind, &config.target_lang)
                    .ok()
                    .flatten()
            })
            .and_then(|raw| deserialize_comic_bubbles(&raw));
        if let Some(bubbles) = cached {
            self.comic_bubbles.update(|map| {
                map.insert(page, bubbles);
            });
        }
    }

    /// Route incomplete configurations back to model selection before sending content.
    pub(super) fn require_ai_model(&self, model: &str, label: String) -> bool {
        if !model.trim().is_empty() {
            return true;
        }
        self.open_ai_settings();
        self.ai_error.set(Some(
            t!("ai.missing_model", model = label).to_string().into(),
        ));
        false
    }

    /// Translate the current chapter, reusing the cache unless `force` is true.
    pub fn translate_current_chapter(&self, force: bool) {
        let Some(opened) = self.opened.get_untracked() else {
            return;
        };
        let Some(ChapterBody::Text(source_text)) = opened
            .current()
            .and_then(|chapter| chapter.body.as_ref())
            .cloned()
        else {
            return;
        };
        if source_text.trim().is_empty() {
            return;
        }
        let config = self.ai_config.get_untracked();
        let book_id = opened.book.id.clone();
        let chapter = opened.chapter;

        if !force
            && let Some(cached) = self.store.as_ref().and_then(|store| {
                store
                    .ai_translation(&book_id, chapter, "novel", &config.target_lang)
                    .ok()
                    .flatten()
            })
        {
            self.show_translation(cached);
            return;
        }

        if !self.require_ai_model(&config.text_model, t!("ai.text_model").to_string()) {
            return;
        }
        let token = self.ai_token.get().wrapping_add(1);
        self.ai_token.set(token);
        self.ai_busy.set(true);
        self.ai_error.set(None);
        let glossary = self.translation_terms(&book_id);
        let state = self.clone();
        Owner::detached().run(move || {
            spawn(async move {
                let result = crate::ai::translate_novel(&config, &source_text, &glossary).await;
                if state.ai_token.get() != token {
                    return;
                }
                state.ai_busy.set(false);
                match result {
                    Ok(translated) => {
                        if let Some(store) = state.store.as_ref() {
                            let _ = store.save_ai_translation(&AiTranslation {
                                book_id: &book_id,
                                chapter,
                                kind: "novel",
                                target_lang: &config.target_lang,
                                model: &config.text_model,
                                content: &translated,
                                updated_at: now_ms(),
                            });
                        }
                        state.show_translation(translated);
                    }
                    Err(error) => {
                        state.ai_error.set(Some(error.into()));
                    }
                }
            });
        });
    }

    /// Explicitly prefetch one available chapter. Never fetch missing source
    /// text, enqueue another chapter, or replace an existing translation.
    pub fn pretranslate_next(&self) {
        if self.ai_busy.get_untracked() {
            return;
        }
        let (Some(opened), Some(store)) = (self.opened.get_untracked(), self.store.clone()) else {
            return;
        };
        let Some((chapter, text)) = next_text(&opened.chapters, opened.chapter) else {
            return;
        };
        let config = self.ai_config.get_untracked();
        let id = opened.book.id.clone();
        if store
            .ai_translation(&id, chapter, "novel", &config.target_lang)
            .ok()
            .flatten()
            .is_some()
        {
            self.flash_notice(t!("ai.next_ready").into());
            self.close_ai_panel();
            return;
        }
        let glossary = self.translation_terms(&id);
        let text = text.to_owned();
        let state = self.clone();
        if !self.require_ai_model(&config.text_model, t!("ai.text_model").to_string()) {
            return;
        }
        let token = self.ai_token.get().wrapping_add(1);
        self.ai_token.set(token);
        self.ai_busy.set(true);
        self.ai_error.set(None);
        self.close_ai_panel();
        Owner::detached().run(move || {
            spawn(async move {
                let result = crate::ai::translate_novel(&config, &text, &glossary).await;
                if state.ai_token.get() == token {
                    state.ai_busy.set(false);
                }
                let result = result.and_then(|content| {
                    if store
                        .ai_translation(&id, chapter, "novel", &config.target_lang)
                        .map_err(|e| e.to_string())?
                        .is_none()
                    {
                        store
                            .save_ai_translation(&AiTranslation {
                                book_id: &id,
                                chapter,
                                kind: "novel",
                                target_lang: &config.target_lang,
                                model: &config.text_model,
                                content: &content,
                                updated_at: now_ms(),
                            })
                            .map_err(|e| e.to_string())?;
                    }
                    Ok(())
                });
                if state
                    .opened
                    .get_untracked()
                    .is_some_and(|book| book.book.id == id)
                {
                    if state.ai_token.get() == token {
                        state.flash_notice(match result {
                            Ok(()) => t!("ai.next_ready").into(),
                            Err(e) => e.into(),
                        });
                    } else if result.is_ok()
                        && !state.ai_busy.get_untracked()
                        && state
                            .opened
                            .get_untracked()
                            .is_some_and(|b| b.chapter == chapter)
                        && state.ai_config.get_untracked().target_lang == config.target_lang
                    {
                        state.refresh_chapter_ai_cache();
                    }
                }
            })
        });
    }

    pub fn can_prefetch(&self) -> bool {
        self.store.is_some()
            && self
                .opened
                .get()
                .is_some_and(|o| next_text(&o.chapters, o.chapter).is_some())
    }

    /// Translates speech bubbles on the currently visible comic/PDF page using
    /// the configured Vision-Language Model.
    pub fn translate_current_comic_page(&self, force: bool) {
        let Some(opened) = self.opened.get_untracked() else {
            return;
        };
        let BookSource::Local { path } = opened.book.source.clone() else {
            self.ai_error
                .set(Some(t!("ai.local_comic_only").to_string().into()));
            return;
        };
        let Some(ChapterBody::Images(pages)) = opened
            .current()
            .and_then(|chapter| chapter.body.as_ref())
            .cloned()
        else {
            return;
        };
        let page_index = self.comic_untracked().page;
        let Some(page) = pages.get(page_index).cloned() else {
            return;
        };
        let config = self.ai_config.get_untracked();
        let book_id = opened.book.id.clone();
        let chapter = opened.chapter;
        let kind = format!("comic:{page_index}");

        if !force
            && let Some(raw) = self.store.as_ref().and_then(|store| {
                store
                    .ai_translation(&book_id, chapter, &kind, &config.target_lang)
                    .ok()
                    .flatten()
            })
            && let Some(bubbles) = deserialize_comic_bubbles(&raw)
        {
            self.comic_bubbles.update(|map| {
                map.insert(page_index, bubbles);
            });
            self.comic_peek_original.set(false);
            self.pretranslate_comic_ahead(page_index);
            return;
        }

        if !self.require_ai_model(&config.vision_model, t!("ai.vision_model").to_string()) {
            return;
        }
        let token = self.ai_token.get().wrapping_add(1);
        self.ai_token.set(token);
        self.ai_busy.set(true);
        self.ai_error.set(None);
        let glossary = self.translation_terms(&book_id);
        let state = self.clone();
        Owner::detached().run(move || {
            spawn(async move {
                let entry = page.entry;
                let encoded = blocking(move || kanso_formats::page_encoded(&path, &entry)).await;
                if state.ai_token.get() != token {
                    return;
                }
                let (bytes, media_type) = match encoded {
                    Ok(Ok(pair)) => pair,
                    Ok(Err(error)) => {
                        state.ai_busy.set(false);
                        state.ai_error.set(Some(error.to_string().into()));
                        return;
                    }
                    Err(error) => {
                        state.ai_busy.set(false);
                        state.ai_error.set(Some(error.to_string().into()));
                        return;
                    }
                };
                let result =
                    crate::ai::translate_comic_page(&config, &bytes, media_type, &glossary).await;
                if state.ai_token.get() != token {
                    return;
                }
                state.ai_busy.set(false);
                match result {
                    Ok(bubbles) => {
                        if let Some(store) = state.store.as_ref()
                            && let Some(json) = serialize_comic_bubbles(&bubbles)
                        {
                            let _ = store.save_ai_translation(&AiTranslation {
                                book_id: &book_id,
                                chapter,
                                kind: &kind,
                                target_lang: &config.target_lang,
                                model: &config.vision_model,
                                content: &json,
                                updated_at: now_ms(),
                            });
                        }
                        state.comic_bubbles.update(|map| {
                            map.insert(page_index, bubbles);
                        });
                        state.comic_peek_original.set(false);
                        state.pretranslate_comic_ahead(page_index);
                    }
                    Err(error) => {
                        state.ai_error.set(Some(error.into()));
                    }
                }
            });
        });
    }

    /// Silently pre-translates up to the next 2 upcoming comic pages in the
    /// background so turning pages shows cached speech-bubble overlays instantly.
    pub(super) fn pretranslate_comic_ahead(&self, from_page: usize) {
        if !self.comic_auto_pretranslate.get_untracked() {
            return;
        }
        let Some(opened) = self.opened.get_untracked() else {
            return;
        };
        let BookSource::Local { path } = opened.book.source.clone() else {
            return;
        };
        let Some(ChapterBody::Images(pages)) = opened
            .current()
            .and_then(|chapter| chapter.body.as_ref())
            .cloned()
        else {
            return;
        };
        let config = self.ai_config.get_untracked();
        if config.vision_model.trim().is_empty() {
            return;
        }
        let book_id = opened.book.id.clone();
        let chapter = opened.chapter;
        let mut queue: Vec<(usize, String)> = Vec::new();
        let loaded = self.comic_bubbles.get_untracked();
        for offset in 1..=2usize {
            let idx = from_page + offset;
            let Some(page) = pages.get(idx) else {
                break;
            };
            if loaded.contains_key(&idx) {
                continue;
            }
            let kind = format!("comic:{idx}");
            if let Some(raw) = self.store.as_ref().and_then(|store| {
                store
                    .ai_translation(&book_id, chapter, &kind, &config.target_lang)
                    .ok()
                    .flatten()
            }) && let Some(bubbles) = deserialize_comic_bubbles(&raw)
            {
                self.comic_bubbles.update(|map| {
                    map.insert(idx, bubbles);
                });
                continue;
            }
            if self.comic_prefetch_inflight.borrow_mut().insert(idx) {
                queue.push((idx, page.entry.clone()));
            }
        }
        if queue.is_empty() {
            return;
        }
        let token = self.ai_token.get();
        let glossary = self.translation_terms(&book_id);
        let state = self.clone();
        Owner::detached().run(move || {
            spawn(async move {
                for (page_index, entry) in queue {
                    if state.ai_token.get() != token {
                        state
                            .comic_prefetch_inflight
                            .borrow_mut()
                            .remove(&page_index);
                        continue;
                    }
                    let p = path.clone();
                    let e = entry.clone();
                    let encoded = blocking(move || kanso_formats::page_encoded(&p, &e)).await;
                    if state.ai_token.get() != token {
                        state
                            .comic_prefetch_inflight
                            .borrow_mut()
                            .remove(&page_index);
                        continue;
                    }
                    if let Ok(Ok((bytes, media_type))) = encoded
                        && let Ok(bubbles) =
                            crate::ai::translate_comic_page(&config, &bytes, media_type, &glossary)
                                .await
                        && state.ai_token.get() == token
                    {
                        let kind = format!("comic:{page_index}");
                        if let Some(store) = state.store.as_ref()
                            && let Some(json) = serialize_comic_bubbles(&bubbles)
                        {
                            let _ = store.save_ai_translation(&AiTranslation {
                                book_id: &book_id,
                                chapter,
                                kind: &kind,
                                target_lang: &config.target_lang,
                                model: &config.vision_model,
                                content: &json,
                                updated_at: now_ms(),
                            });
                        }
                        state.comic_bubbles.update(|map| {
                            map.insert(page_index, bubbles);
                        });
                    }
                    state
                        .comic_prefetch_inflight
                        .borrow_mut()
                        .remove(&page_index);
                }
            });
        });
    }

    pub(super) fn translation_terms(&self, id: &BookId) -> Vec<GlossaryEntry> {
        self.store
            .as_ref()
            .and_then(|s| s.translation_glossary(id).ok())
            .map(|terms| {
                terms
                    .into_iter()
                    .map(|(source_term, target_term)| GlossaryEntry {
                        source_term,
                        target_term,
                    })
                    .collect()
            })
            .unwrap_or_else(|| self.book_glossary.get_untracked())
    }

    /// Saves a new source→target glossary term for the currently open book.
    pub fn add_glossary_term(&self) {
        let Some(opened) = self.opened.get_untracked() else {
            return;
        };
        let src = self.glossary_src_input.get_untracked().trim().to_owned();
        let dst = self.glossary_dst_input.get_untracked().trim().to_owned();
        if src.is_empty() || dst.is_empty() {
            return;
        }
        if let Some(store) = self.store.as_ref() {
            let _ = store.upsert_glossary_term(&opened.book.id, &src, &dst);
        }
        self.book_glossary.update(|list| {
            if let Some(existing) = list.iter_mut().find(|e| e.source_term == src) {
                existing.target_term = dst.clone();
            } else {
                list.push(GlossaryEntry {
                    source_term: src.clone(),
                    target_term: dst.clone(),
                });
                list.sort_by(|a, b| a.source_term.cmp(&b.source_term));
            }
        });
        self.glossary_src_input.set(String::new());
        self.glossary_dst_input.set(String::new());
    }

    /// Removes one glossary term from the currently open book.
    pub fn remove_glossary_term(&self, source_term: String) {
        let Some(opened) = self.opened.get_untracked() else {
            return;
        };
        if let Some(store) = self.store.as_ref() {
            let _ = store.remove_glossary_term(&opened.book.id, &source_term);
        }
        self.book_glossary
            .update(|list| list.retain(|e| e.source_term != source_term));
    }

    pub fn studying(&self) -> bool {
        self.studying.get()
    }

    pub fn explain_selection(&self) {
        if self.ai_busy.get_untracked()
            || self.translation_mode.get_untracked() != TranslationDisplayMode::Off
        {
            return;
        }
        let (Some(sel), Some(opened)) = (
            self.text_selection.get_untracked(),
            self.opened.get_untracked(),
        ) else {
            return;
        };
        if sel.chapter != opened.chapter {
            return;
        }
        let context = recent_text(&opened.chapters, sel.chapter, sel.start, 360);
        self.run_reading_aid(true, sel.quote, context);
    }

    pub fn save_explanation(&self) {
        let Some(note) = self.ai_recap_text.get_untracked() else {
            return;
        };
        if !self.studying.get_untracked() || self.text_selection.get_untracked().is_none() {
            return;
        }
        self.close_ai_recap();
        self.open_note_composer_from_selection();
        self.set_note_draft(&note);
    }

    /// Generates a spoiler-free story recap bounded strictly to chapters
    /// already read up to the reader's current chapter.
    pub fn generate_book_recap(&self) {
        let Some(opened) = self.opened.get_untracked() else {
            return;
        };
        // Translated pages have no reliable source offsets.
        let offset = if self.translation_mode.get_untracked() == TranslationDisplayMode::Off {
            self.pagination.get_untracked().start()
        } else {
            0
        };
        let read_so_far = recent_text(&opened.chapters, opened.chapter, offset, 6000);
        if read_so_far.is_empty() {
            self.ai_error.set(Some(t!("ai.no_history").into()));
            return;
        }
        self.run_reading_aid(false, opened.book.title, read_so_far);
    }

    pub(super) fn run_reading_aid(&self, study: bool, title: String, read_so_far: String) {
        self.studying.set(study);
        let config = self.ai_config.get_untracked();
        if !self.require_ai_model(&config.text_model, t!("ai.text_model").to_string()) {
            return;
        }
        let token = self.ai_token.get().wrapping_add(1);
        self.ai_token.set(token);
        self.ai_panel_open.set(false);
        self.ai_recap_open.set(true);
        self.ai_recap_text.set(None);
        self.ai_busy.set(true);
        self.ai_error.set(None);
        let state = self.clone();
        Owner::detached().run(move || {
            spawn(async move {
                let result = if study {
                    crate::ai::post_chat(
                        &config,
                        kanso_ai::build_study_request(&config, &title, &read_so_far),
                    )
                    .await
                } else {
                    crate::ai::generate_recap(&config, &title, &read_so_far).await
                };
                if state.ai_token.get() != token {
                    return;
                }
                state.ai_busy.set(false);
                match result {
                    Ok(recap) => state.ai_recap_text.set(Some(recap)),
                    Err(error) => state.ai_error.set(Some(error.into())),
                }
            });
        });
    }

    /// Spoiler-free cast/glossary/relation suggestions extracted so far.
    pub fn extracted_cast(&self) -> Option<kanso_ai::ExtractedCast> {
        self.extracted_cast.get()
    }

    /// Dismisses the current cast extraction suggestions.
    pub fn dismiss_extracted_cast(&self) {
        self.extracted_cast.set(None);
    }

    /// Runs spoiler-free AI cast, term, and relationship extraction bounded
    /// strictly to chapters/text already read.
    pub fn extract_cast_so_far(&self) {
        if self.ai_busy.get_untracked() {
            return;
        }
        let Some(opened) = self.opened.get_untracked() else {
            return;
        };
        let config = self.ai_config.get_untracked();
        if !self.require_ai_model(&config.text_model, t!("ai.text_model").to_string()) {
            return;
        }
        let offset = if self.translation_mode.get_untracked() == TranslationDisplayMode::Off {
            self.pagination.get_untracked().start()
        } else {
            0
        };
        let read_so_far = recent_text(&opened.chapters, opened.chapter, offset, 6000);
        if read_so_far.is_empty() {
            self.ai_error.set(Some(t!("ai.no_history").into()));
            return;
        }
        let token = self.ai_token.get().wrapping_add(1);
        self.ai_token.set(token);
        self.ai_busy.set(true);
        self.ai_error.set(None);
        let state = self.clone();
        let title = opened.book.title;
        Owner::detached().run(move || {
            spawn(async move {
                let result = crate::ai::extract_cast(&config, &title, &read_so_far).await;
                if state.ai_token.get() != token {
                    return;
                }
                state.ai_busy.set(false);
                match result {
                    Ok(cast) => state.extracted_cast.set(Some(cast)),
                    Err(error) => state.ai_error.set(Some(error.into())),
                }
            });
        });
    }

    /// Accepts one extracted glossary term and saves it to the book's glossary.
    pub fn accept_extracted_term(&self, entry: GlossaryEntry) {
        let Some(opened) = self.opened.get_untracked() else {
            return;
        };
        if let Some(store) = self.store.as_ref() {
            let _ =
                store.upsert_glossary_term(&opened.book.id, &entry.source_term, &entry.target_term);
        }
        self.book_glossary.update(|list| {
            if let Some(existing) = list.iter_mut().find(|e| e.source_term == entry.source_term) {
                existing.target_term = entry.target_term.clone();
            } else {
                list.push(entry.clone());
                list.sort_by(|a, b| a.source_term.cmp(&b.source_term));
            }
        });
        self.extracted_cast.update(|opt| {
            if let Some(cast) = opt {
                cast.glossary.retain(|g| g.source_term != entry.source_term);
            }
        });
    }

    /// Accepts one extracted character relationship and saves it as a portable
    /// `#link A → B: label` story card at the reader's current position.
    pub fn accept_extracted_relation(&self, rel: kanso_ai::ExtractedRelation) {
        let Some(opened) = self.opened.get_untracked() else {
            return;
        };
        let note = if rel.label.trim().is_empty() {
            format!("#link {} → {}", rel.from.trim(), rel.to.trim())
        } else {
            format!(
                "#link {} → {}: {}",
                rel.from.trim(),
                rel.to.trim(),
                rel.label.trim()
            )
        };
        let quote = format!("{} → {}", rel.from.trim(), rel.to.trim());
        let anchor = self.original_anchor();
        let now = kanso_core::now_ms();
        let mut item = kanso_core::Annotation {
            id: 0,
            book_id: opened.book.id.clone(),
            chapter: opened.chapter,
            offset: anchor,
            end_offset: anchor,
            quote,
            note,
            color: kanso_core::HighlightTone::Blue,
            created_at: now,
            updated_at: now,
        };
        if let Some(store) = self.store.as_ref() {
            match store.add_annotation(&item) {
                Ok(id) => item.id = id,
                Err(error) => {
                    log::warn!("accept_extracted_relation: {error}");
                    return;
                }
            }
        }
        self.annotations.update(|list| list.insert(0, item));
        self.extracted_cast.update(|opt| {
            if let Some(cast) = opt {
                cast.relations
                    .retain(|r| !(r.from == rel.from && r.to == rel.to));
            }
        });
    }
}
