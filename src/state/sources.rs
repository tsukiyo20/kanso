//! Online OPDS / Kanso Source v1 catalog browsing, downloads, and remote chapter caching.

use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use kanso_core::{Book, BookFormat, BookId, BookSource, now_ms};
use kanso_formats::{ChapterBody, image_dimensions};
use kanso_sources::{
    CatalogEntry, EntryKind, RemoteBookDetail, RemoteChapterRef, SourceAuth, SourceConfig,
    extension_for_media, user_source_id,
};
use kanso_store::{CachedCatalog, CachedChapter, CachedImage, ChapterEntry, ImageFile};
use nsh_core::prelude::*;

use super::helpers::{chapter_refs, merge_catalog, safe_filename};
use super::{AppState, CATALOG_CHECK_MS, Download, Opened, RemoteImage, Screen, SourceAuthMode};

impl AppState {
    /// Opens the Discover / Online Sources sheet and loads the selected source.
    pub fn open_sources(&self) {
        self.sort_open.set(false);
        self.sources_open.set(true);
        if self.source_feed.get_untracked().is_none() && !self.source_loading.get_untracked() {
            let id = self.active_source.get_untracked();
            self.load_source_root(&id);
        }
    }

    /// Closes the Discover / Online Sources sheet.
    pub fn close_sources(&self) {
        self.sources_open.set(false);
        self.source_adding.set(false);
        self.source_add_error.set(None);
        self.source_add_login_url.set(None);
    }

    /// Switches to source `id` inside the Sources sheet and loads its root feed.
    pub fn select_source(&self, id: String) {
        self.active_source.set(id.clone());
        self.source_adding.set(false);
        self.source_search.set(String::new());
        self.source_history.set(Vec::new());
        self.source_feed.set(None);
        self.source_login_url.set(None);
        let can_search = self.source_by_id(&id).is_some_and(|source| {
            source.search_template.is_some() || source.kind == kanso_sources::SourceKind::KansoV1
        });
        if self.source_searchable.get_untracked() != can_search {
            self.source_searchable.set(can_search);
        }
        self.load_source_root(&id);
    }

    /// Toggles the inline "Add Source" form.
    pub fn toggle_source_adding(&self) {
        let next = !self.source_adding.get_untracked();
        self.source_adding.set(next);
        self.source_add_error.set(None);
        self.source_add_login_url.set(None);
        if next {
            self.source_url_input.set(String::new());
            self.source_name_input.set(String::new());
            self.source_auth_mode.set(SourceAuthMode::None);
            self.source_user_input.set(String::new());
            self.source_pass_input.set(String::new());
            self.source_token_input.set(String::new());
            self.source_header_name_input.set(String::new());
            self.source_header_value_input.set(String::new());
        }
    }

    pub(super) fn build_source_auth(&self) -> SourceAuth {
        match self.source_auth_mode.get_untracked() {
            SourceAuthMode::None => SourceAuth::None,
            SourceAuthMode::Basic => {
                let username = self.source_user_input.get_untracked().trim().to_owned();
                let password = self.source_pass_input.get_untracked();
                if username.is_empty() && password.is_empty() {
                    SourceAuth::None
                } else {
                    SourceAuth::Basic { username, password }
                }
            }
            SourceAuthMode::Bearer => {
                let token = self.source_token_input.get_untracked().trim().to_owned();
                if token.is_empty() {
                    SourceAuth::None
                } else {
                    SourceAuth::Bearer { token }
                }
            }
            SourceAuthMode::Header => {
                let name = self
                    .source_header_name_input
                    .get_untracked()
                    .trim()
                    .to_owned();
                let value = self
                    .source_header_value_input
                    .get_untracked()
                    .trim()
                    .to_owned();
                if name.is_empty() || value.is_empty() {
                    SourceAuth::None
                } else {
                    SourceAuth::Header { name, value }
                }
            }
        }
    }

    /// Probes and saves a user-provided OPDS or Kanso v1 source URL.
    pub fn submit_add_source(&self) {
        let raw_url = self.source_url_input.get_untracked().trim().to_owned();
        if raw_url.is_empty()
            || (!raw_url.starts_with("http://") && !raw_url.starts_with("https://"))
        {
            self.source_add_error
                .set(Some(t!("sources.invalid_url").to_string().into()));
            self.source_add_login_url.set(None);
            return;
        }
        let custom_name = self.source_name_input.get_untracked().trim().to_owned();
        let auth = self.build_source_auth();
        self.source_probing.set(true);
        self.source_add_error.set(None);
        self.source_add_login_url.set(None);
        let state = self.clone();
        Owner::detached().run(move || {
            spawn(async move {
                match crate::source::probe_source(&raw_url, &auth).await {
                    Ok(probed) => {
                        let name = if custom_name.is_empty() {
                            probed.name
                        } else {
                            custom_name
                        };
                        let id = user_source_id(&raw_url);
                        let config = SourceConfig {
                            id: id.clone(),
                            name,
                            kind: probed.kind,
                            url: raw_url,
                            subtitle: probed.subtitle,
                            search_template: probed.search_template,
                            login_url: probed.login_url,
                            auth,
                            username: None,
                            password: None,
                            builtin: false,
                        };
                        let mut list = state.sources.get_untracked();
                        list.retain(|existing| existing.id != id);
                        list.push(config);
                        state.sources.set(list.clone());
                        state.persist_custom_sources(&list);
                        state.source_adding.set(false);
                        state.source_probing.set(false);
                        state.select_source(id);
                    }
                    Err(error) => {
                        state.source_probing.set(false);
                        state.source_add_login_url.set(error.login_url);
                        state.source_add_error.set(Some(error.message.into()));
                    }
                }
            });
        });
    }

    /// Removes a user-added source by `id`.
    pub fn remove_source(&self, id: &str) {
        let mut list = self.sources.get_untracked();
        list.retain(|source| source.builtin || source.id != id);
        self.sources.set(list.clone());
        self.persist_custom_sources(&list);
        if self.active_source.get_untracked() == id
            && let Some(first) = list.first()
        {
            self.select_source(first.id.clone());
        }
    }

    pub(super) fn persist_custom_sources(&self, list: &[SourceConfig]) {
        let custom: Vec<&SourceConfig> = list.iter().filter(|s| !s.builtin).collect();
        if let Some(json) = kanso_sources::serialize_configs(&custom) {
            self.remember("sources_v1", &json);
        }
    }

    pub(super) fn next_source_token(&self) -> u64 {
        let next = self.source_token.get().wrapping_add(1);
        self.source_token.set(next);
        next
    }

    pub(super) fn source_by_id(&self, id: &str) -> Option<SourceConfig> {
        self.sources
            .get_untracked()
            .into_iter()
            .find(|source| source.id == id)
    }

    pub(super) fn load_source_root(&self, id: &str) {
        let Some(source) = self.source_by_id(id) else {
            return;
        };
        let url = source.url.clone();
        let name = source.name.clone();
        self.source_history.set(vec![(name, url)]);
        self.fetch_source_page(source, None);
    }

    /// Drills into a navigation entry inside the active source.
    pub fn source_open_nav(&self, title: String, href: String) {
        let Some(source) = self.source_by_id(&self.active_source.get_untracked()) else {
            return;
        };
        let mut history = self.source_history.get_untracked();
        history.push((title, href.clone()));
        self.source_history.set(history);
        self.fetch_source_page(source, Some(href));
    }

    /// Goes back one level in the Sources sheet navigation history.
    pub fn source_go_back(&self) {
        let Some(source) = self.source_by_id(&self.active_source.get_untracked()) else {
            return;
        };
        let mut history = self.source_history.get_untracked();
        if history.len() <= 1 {
            return;
        }
        history.pop();
        let target = history.last().map(|(_, url)| url.clone());
        self.source_history.set(history);
        self.fetch_source_page(source, target);
    }

    /// Loads the next page of a paginated feed.
    pub fn source_next_page(&self) {
        let Some(source) = self.source_by_id(&self.active_source.get_untracked()) else {
            return;
        };
        let Some(next_url) = self
            .source_feed
            .get_untracked()
            .and_then(|feed| feed.next_url)
        else {
            return;
        };
        let mut history = self.source_history.get_untracked();
        history.push((t!("sources.next_page").to_string(), next_url.clone()));
        self.source_history.set(history);
        self.fetch_source_page(source, Some(next_url));
    }

    /// Reloads the current feed inside the Sources sheet.
    pub fn reload_source_feed(&self) {
        let Some(source) = self.source_by_id(&self.active_source.get_untracked()) else {
            return;
        };
        let target = self
            .source_history
            .get_untracked()
            .last()
            .map(|(_, url)| url.clone());
        self.fetch_source_page(source, target);
    }

    /// Runs an in-app search against the active source's search template.
    pub fn submit_source_search(&self) {
        let query = self.source_search.get_untracked().trim().to_owned();
        let Some(source) = self.source_by_id(&self.active_source.get_untracked()) else {
            return;
        };
        if query.is_empty() {
            self.load_source_root(&source.id);
            return;
        }
        let template = self
            .source_feed
            .get_untracked()
            .and_then(|feed| feed.search_template)
            .or_else(|| source.search_template.clone())
            .or_else(|| {
                (source.kind == kanso_sources::SourceKind::KansoV1)
                    .then(|| kanso_sources::kanso_v1::default_search_template(&source.url))
            });
        let Some(template) = template else {
            self.source_error
                .set(Some(t!("sources.no_search").to_string().into()));
            return;
        };
        let search_url = kanso_sources::expand_search_template(&template, &query);
        let mut history = self.source_history.get_untracked();
        if history.is_empty() {
            history.push((source.name.clone(), source.url.clone()));
        }
        history.push((query.clone(), search_url));
        self.source_history.set(history);
        let token = self.next_source_token();
        self.source_loading.set(true);
        self.source_error.set(None);
        self.source_login_url.set(None);
        let state = self.clone();
        Owner::detached().run(move || {
            spawn(async move {
                let result = crate::source::search_source(&source, &template, &query).await;
                if state.source_token.get() != token {
                    return;
                }
                state.source_loading.set(false);
                match result {
                    Ok(mut feed) => {
                        if feed.search_template.is_none() {
                            feed.search_template = Some(template);
                        }
                        state.source_login_url.set(None);
                        state.source_feed.set(Some(feed));
                    }
                    Err(error) => {
                        state.source_login_url.set(error.login_url);
                        state.source_error.set(Some(error.message.into()));
                    }
                }
            });
        });
    }

    pub(super) fn fetch_source_page(&self, source: SourceConfig, page_url: Option<String>) {
        let token = self.next_source_token();
        let previous_template = self
            .source_feed
            .get_untracked()
            .and_then(|feed| feed.search_template);
        self.source_loading.set(true);
        self.source_error.set(None);
        self.source_login_url.set(None);
        let state = self.clone();
        Owner::detached().run(move || {
            spawn(async move {
                let result = crate::source::fetch_feed(&source, page_url.as_deref()).await;
                if state.source_token.get() != token {
                    return;
                }
                state.source_loading.set(false);
                match result {
                    Ok(mut feed) => {
                        if feed.search_template.is_none() {
                            feed.search_template = previous_template.or(source.search_template);
                        }
                        let can_search = feed.search_template.is_some()
                            || source.kind == kanso_sources::SourceKind::KansoV1;
                        if state.source_searchable.get_untracked() != can_search {
                            state.source_searchable.set(can_search);
                        }
                        state.source_login_url.set(None);
                        state.source_feed.set(Some(feed));
                    }
                    Err(error) => {
                        state.source_login_url.set(error.login_url);
                        state.source_error.set(Some(error.message.into()));
                    }
                }
            });
        });
    }

    /// Downloads an OPDS book entry into Kanso's local downloads folder and
    /// imports it onto the shelf.
    pub fn download_opds_entry(&self, entry: CatalogEntry) {
        let EntryKind::Acquisition { links } = &entry.kind else {
            return;
        };
        let Some(link) = links.first().cloned() else {
            return;
        };
        let Some(dir) = self.downloads_dir.clone() else {
            self.notice
                .set(Some(t!("notice.no_database").to_string().into()));
            return;
        };
        let ext = extension_for_media(&link.media_type).unwrap_or("epub");
        let auth = self
            .source_by_id(&self.active_source.get_untracked())
            .and_then(|source| source.auth_header());
        let entry_id = entry.id.clone();
        let title = entry.title.clone();
        let author = entry.author.clone();
        let cover_url = entry.cover_url.clone();
        self.source_busy_id.set(Some(entry_id.clone()));
        self.notice.set(Some(
            t!("notice.downloading", title = title).to_string().into(),
        ));
        let state = self.clone();
        Owner::detached().run(move || {
            spawn(async move {
                let auth_ref = auth.as_ref().map(|(k, v)| (k.as_str(), v.as_str()));
                let bytes = match crate::source::download_file(&link.href, auth_ref).await {
                    Ok(bytes) => bytes,
                    Err(error) => {
                        state.source_busy_id.set(None);
                        state.notice.set(Some(error.into()));
                        return;
                    }
                };
                let filename = format!("{}.{ext}", safe_filename(&title, &entry_id));
                let target = dir.join(filename);
                let write_path = target.clone();
                let write_res = blocking(move || -> std::io::Result<PathBuf> {
                    std::fs::create_dir_all(&dir)?;
                    std::fs::write(&write_path, &bytes)?;
                    Ok(write_path)
                })
                .await;
                let saved_path = match write_res {
                    Ok(Ok(path)) => path,
                    Ok(Err(error)) => {
                        state.source_busy_id.set(None);
                        state.notice.set(Some(error.to_string().into()));
                        return;
                    }
                    Err(error) => {
                        state.source_busy_id.set(None);
                        state.notice.set(Some(error.to_string().into()));
                        return;
                    }
                };
                let import_path = saved_path.clone();
                match blocking(move || kanso_formats::import(&import_path)).await {
                    Ok(Ok(mut imported)) => {
                        if imported.book.author.is_none()
                            && let Some(author) = author
                        {
                            imported.book = imported.book.with_author(author);
                        }
                        if let Some(cover) = imported.cover.as_ref() {
                            imported.book.cover = state.store_cover(&imported.book.id, cover);
                        } else if let Some(url) = cover_url.as_deref()
                            && let Ok(cover) = crate::source::cover(url, auth_ref).await
                        {
                            imported.book.cover = state.store_cover(&imported.book.id, &cover);
                        }
                        let book = imported.book.clone();
                        let mut library = state.library.get_untracked();
                        library.upsert(book.clone());
                        state.library.set(library);
                        state.save_book(&book);
                        state.select_book(&book.id);
                        state.source_busy_id.set(None);
                        state.notice.set(Some(
                            t!("notice.downloaded", title = book.title)
                                .to_string()
                                .into(),
                        ));
                    }
                    Ok(Err(error)) => {
                        state.source_busy_id.set(None);
                        state.notice.set(Some(
                            t!("notice.import_one", name = title, error = error)
                                .to_string()
                                .into(),
                        ));
                    }
                    Err(error) => {
                        state.source_busy_id.set(None);
                        state.notice.set(Some(error.to_string().into()));
                    }
                }
            });
        });
    }

    /// Adds a Kanso Source Protocol v1 streamable book entry to the shelf.
    pub fn add_stream_entry(&self, entry: CatalogEntry) {
        let EntryKind::StreamBook {
            remote_id,
            book_url,
        } = &entry.kind
        else {
            return;
        };
        let Some(source) = self.source_by_id(&self.active_source.get_untracked()) else {
            return;
        };
        let entry_id = entry.id.clone();
        let remote_id = remote_id.clone();
        let book_url = book_url.clone();
        let title = entry.title.clone();
        self.source_busy_id.set(Some(entry_id));
        self.notice.set(Some(
            t!("notice.downloading", title = title).to_string().into(),
        ));
        let state = self.clone();
        Owner::detached().run(move || {
            spawn(async move {
                let auth = source.auth_header();
                let auth_ref = auth.as_ref().map(|(k, v)| (k.as_str(), v.as_str()));
                let remote = match crate::source::remote_book(
                    &source.url,
                    &remote_id,
                    book_url.as_deref(),
                    auth_ref,
                )
                .await
                {
                    Ok(remote) => remote,
                    Err(error) => {
                        state.source_busy_id.set(None);
                        state.notice.set(Some(error.into()));
                        return;
                    }
                };
                let mut book = Book::new(
                    format!("{}:{remote_id}", source.id),
                    remote.title.clone(),
                    BookFormat::Web,
                    BookSource::Remote {
                        provider: source.id.clone(),
                        remote_id: remote_id.clone(),
                        url: book_url.clone(),
                    },
                    now_ms(),
                );
                if let Some(author) = remote.author.clone() {
                    book = book.with_author(author);
                }
                book.chapter_count = remote.chapters.len();
                if let Some(existing) = state.library.get_untracked().get(&book.id) {
                    book.added_at = existing.added_at;
                    book.last_opened_at = existing.last_opened_at;
                    book.cover = existing.cover.clone();
                }
                if let Some(url) = remote.cover_url.as_deref()
                    && let Ok(cover) = crate::source::cover(url, auth_ref).await
                {
                    book.cover = state.store_cover(&book.id, &cover);
                }
                let mut library = state.library.get_untracked();
                library.upsert(book.clone());
                state.library.set(library);
                state.save_book(&book);
                state.cache_remote_catalog(&book.id, &remote);
                state.select_book(&book.id);
                state.source_busy_id.set(None);
                state.notice.set(Some(
                    t!("notice.downloaded", title = book.title)
                        .to_string()
                        .into(),
                ));
            });
        });
    }

    /// Resolves the configured base URL and optional auth header for a
    /// `BookSource::Remote` provider.
    pub(super) fn provider_connection(
        &self,
        provider: &str,
    ) -> Option<(String, Option<(String, String)>)> {
        if provider.is_empty() {
            return None;
        }
        self.source_by_id(provider)
            .map(|source| (source.url.clone(), source.auth_header()))
    }

    /// Opens a remote book from its cached catalog, or fetches one when its
    /// configured external source is available.
    pub(super) fn open_remote(
        &self,
        book: Book,
        provider: String,
        remote_id: String,
        book_url: Option<String>,
        chapter: usize,
        token: u64,
    ) {
        if let Some(catalog) = self
            .cached_catalog(&book.id)
            .filter(|catalog| !catalog.chapters.is_empty())
        {
            self.show_remote(book.clone(), chapter_refs(&catalog), chapter);
            self.check_updates_if_stale(
                book,
                provider,
                remote_id,
                book_url,
                token,
                catalog.checked_at,
            );
            return;
        }
        let Some((base_url, auth)) = self.provider_connection(&provider) else {
            self.notice
                .set(Some(t!("source.provider_missing").to_string().into()));
            return;
        };

        let state = self.clone();
        Owner::detached().run(move || {
            spawn(async move {
                let auth_ref = auth.as_ref().map(|(k, v)| (k.as_str(), v.as_str()));
                let result = crate::source::remote_book(
                    &base_url,
                    &remote_id,
                    book_url.as_deref(),
                    auth_ref,
                )
                .await;
                match result {
                    Ok(remote) => {
                        state.cache_remote_catalog(&book.id, &remote);
                        if state.open_token.get() == token
                            && state.screen.get_untracked() == Screen::Reader
                            && state.opened.get_untracked().is_none()
                        {
                            state.show_remote(book, remote.chapters, chapter);
                        }
                    }
                    Err(error) => {
                        log::warn!("remote source: {error}");
                        if state.open_token.get() == token {
                            state.notice.set(Some(error.into()));
                        }
                    }
                }
            });
        });
    }

    /// Shows a fetched remote book at `chapter`, and starts fetching it.
    pub(super) fn show_remote(&self, book: Book, chapters: Vec<RemoteChapterRef>, chapter: usize) {
        self.chapter_notice.set(None);
        self.remote_inflight.borrow_mut().clear();
        self.opened
            .set(Some(Opened::remote(book, chapters, chapter)));
        self.screen.set(Screen::Reader);
        self.ensure_chapter();
    }

    /// A remote book's catalog from the database, when it has one.
    pub(super) fn cached_catalog(&self, id: &BookId) -> Option<CachedCatalog> {
        let store = self.store.as_ref()?;
        match store.cached_catalog(id) {
            Ok(catalog) => catalog,
            Err(error) => {
                log::warn!("wenku8 cache: {error}");
                None
            }
        }
    }

    /// Writes a fetched catalog to the database, keeping chapter text.
    pub(super) fn cache_remote_catalog(&self, id: &BookId, remote: &RemoteBookDetail) {
        let Some(store) = &self.store else {
            return;
        };
        let catalog_url = remote.catalog_url.as_deref().unwrap_or(&remote.id);
        let entries: Vec<ChapterEntry> = remote
            .chapters
            .iter()
            .map(|chapter| ChapterEntry {
                title: chapter.title.clone(),
                url: chapter.url.clone(),
            })
            .collect();
        if let Err(error) = store.save_catalog(id, catalog_url, &entries, now_ms()) {
            log::warn!("remote cache: {error}");
        }
    }

    /// The cached text of a chapter, when it is already on disk.
    pub(super) fn cached_chapter(&self, id: &BookId, url: &str) -> Option<String> {
        let store = self.store.as_ref()?;
        match store.cached_chapter(id, url) {
            Ok(text) => text,
            Err(error) => {
                log::warn!("wenku8 cache: {error}");
                None
            }
        }
    }

    /// The cached illustrations of a chapter.
    pub(super) fn cached_images(&self, id: &BookId, chapter_url: &str) -> Vec<CachedImage> {
        let Some(store) = &self.store else {
            return Vec::new();
        };
        match store.cached_chapter_images(id, chapter_url) {
            Ok(images) => images,
            Err(error) => {
                log::warn!("wenku8 cache: {error}");
                Vec::new()
            }
        }
    }

    /// Fills a chapter's illustrations into the open book when it is there.
    pub(super) fn fill_images(&self, book: &BookId, url: &str, images: Vec<RemoteImage>) {
        let Some(mut opened) = self.opened.get_untracked() else {
            return;
        };
        if opened.book.id != *book {
            return;
        }
        let mut chapters = (*opened.chapters).clone();
        let Some(chapter) = chapters
            .iter_mut()
            .find(|chapter| chapter.url.as_deref() == Some(url))
        else {
            return;
        };
        chapter.images = images;
        opened.chapters = Rc::new(chapters);
        self.opened.set(Some(opened));
        self.remember_here();
    }

    /// Fills one illustration's cached file into the open book.
    pub(super) fn fill_image(
        &self,
        book: &BookId,
        chapter_url: &str,
        image_url: &str,
        file: PathBuf,
        width: u32,
        height: u32,
    ) {
        let Some(mut opened) = self.opened.get_untracked() else {
            return;
        };
        if opened.book.id != *book {
            return;
        }
        let mut chapters = (*opened.chapters).clone();
        let Some(chapter) = chapters
            .iter_mut()
            .find(|chapter| chapter.url.as_deref() == Some(chapter_url))
        else {
            return;
        };
        let Some(image) = chapter
            .images
            .iter_mut()
            .find(|image| image.url == image_url)
        else {
            return;
        };
        image.file = Some(file);
        image.width = width;
        image.height = height;
        opened.chapters = Rc::new(chapters);
        self.opened.set(Some(opened));
    }

    /// Fetches the illustrations of a chapter that are not on disk yet.
    pub(super) fn ensure_images(&self, book: &BookId, chapter_url: &str, images: &[RemoteImage]) {
        if images.is_empty() {
            return;
        }
        let missing: Vec<RemoteImage> = images
            .iter()
            .filter(|image| image.file.is_none())
            .cloned()
            .collect();
        if missing.is_empty() {
            return;
        }
        if !self
            .image_inflight
            .borrow_mut()
            .insert(chapter_url.to_owned())
        {
            return;
        }
        let Some(store) = self.store.clone() else {
            self.image_inflight.borrow_mut().remove(chapter_url);
            return;
        };
        let Some(cache) = self.images.clone() else {
            self.image_inflight.borrow_mut().remove(chapter_url);
            return;
        };
        let state = self.clone();
        let book = book.clone();
        let chapter_url = chapter_url.to_owned();
        Owner::detached().run(move || {
            spawn(async move {
                for image in missing {
                    match crate::source::image(&image.url).await {
                        Ok(fetched) => {
                            let dimensions = image_dimensions(&fetched.bytes);
                            let stored = cache.store(
                                &book,
                                &chapter_url,
                                &image.url,
                                &fetched.media_type,
                                &fetched.bytes,
                            );
                            match (dimensions, stored) {
                                (Ok((width, height)), Ok(file)) => {
                                    if let Err(error) = store.save_chapter_image(
                                        &book,
                                        &chapter_url,
                                        ImageFile {
                                            position: image.position,
                                            file: &file,
                                            width,
                                            height,
                                        },
                                        now_ms(),
                                    ) {
                                        log::warn!("wenku8 cache: {error}");
                                    }
                                    state.fill_image(
                                        &book,
                                        &chapter_url,
                                        &image.url,
                                        file,
                                        width,
                                        height,
                                    );
                                }
                                (Err(error), _) | (_, Err(error)) => {
                                    log::warn!("wenku8 illustration: {error}");
                                    state
                                        .chapter_notice
                                        .set(Some(t!("notice.images_failed").to_string().into()));
                                }
                            }
                        }
                        Err(error) => {
                            log::warn!("wenku8 illustration: {error}");
                            state.chapter_notice.set(Some(error.into()));
                        }
                    }
                    let _ = blocking(|| std::thread::sleep(Duration::from_millis(150))).await;
                }

                // When every file is here, mark the chapter's empty body so
                // a whole-book download counts it as done.
                if let Ok(cached) = store.cached_chapter_images(&book, &chapter_url)
                    && !cached.is_empty()
                    && cached.iter().all(|image| image.file.is_some())
                    && let Some(opened) = state.opened.get_untracked()
                    && let Some(index) = opened
                        .chapters
                        .iter()
                        .position(|chapter| chapter.url.as_deref() == Some(&chapter_url))
                {
                    let chapter = opened.chapters[index].clone();
                    let entry = ChapterEntry {
                        title: chapter.title,
                        url: chapter_url.clone(),
                    };
                    if let Err(error) = store.save_chapter(&book, &entry, index, "", now_ms()) {
                        log::warn!("wenku8 cache: {error}");
                    }
                }
                state.image_inflight.borrow_mut().remove(&chapter_url);
            });
        });
    }

    /// Fetches and stores one chapter for a whole-book download.
    async fn download_chapter(&self, book: &Book, chapter: &CachedChapter) -> Result<(), String> {
        let store = self
            .store
            .as_ref()
            .ok_or_else(|| t!("notice.no_database").to_string())?;
        let cache = self
            .images
            .as_ref()
            .ok_or_else(|| t!("notice.no_images").to_string())?;
        let entry = ChapterEntry {
            title: chapter.title.clone(),
            url: chapter.url.clone(),
        };
        let mut images = store
            .cached_chapter_images(&book.id, &chapter.url)
            .map_err(|error| error.to_string())?;
        if images.is_empty() {
            let BookSource::Remote { provider, .. } = &book.source else {
                return Err(t!("source.provider_missing").to_string());
            };
            let (base_url, auth) = self
                .provider_connection(provider)
                .ok_or_else(|| t!("source.provider_missing").to_string())?;
            let auth_ref = auth.as_ref().map(|(k, v)| (k.as_str(), v.as_str()));
            let page = crate::source::remote_chapter(&base_url, &chapter.url, auth_ref).await?;
            let has_text = page
                .text
                .as_deref()
                .is_some_and(|text| !text.trim().is_empty());
            if !page.images.is_empty() && !has_text {
                store
                    .save_chapter_images(&book.id, &chapter.url, &page.images)
                    .map_err(|error| error.to_string())?;
                images = store
                    .cached_chapter_images(&book.id, &chapter.url)
                    .map_err(|error| error.to_string())?;
            } else {
                let text = page.text.unwrap_or_default();
                store
                    .save_chapter(&book.id, &entry, chapter.position, &text, now_ms())
                    .map_err(|error| error.to_string())?;
                if let Some(opened) = self.opened.get_untracked()
                    && opened.book.id == book.id
                    && opened
                        .chapters
                        .get(chapter.position)
                        .is_some_and(|current| current.url.as_deref() == Some(&chapter.url))
                {
                    self.fill_chapter(&book.id, chapter.position, &chapter.url, text);
                }
                return Ok(());
            }
        }

        for image in images.iter().filter(|image| image.file.is_none()) {
            let fetched = crate::source::image(&image.url).await?;
            let (width, height) =
                image_dimensions(&fetched.bytes).map_err(|error| error.to_string())?;
            let file = cache
                .store(
                    &book.id,
                    &chapter.url,
                    &image.url,
                    &fetched.media_type,
                    &fetched.bytes,
                )
                .map_err(|error| error.to_string())?;
            store
                .save_chapter_image(
                    &book.id,
                    &chapter.url,
                    ImageFile {
                        position: image.position,
                        file: &file,
                        width,
                        height,
                    },
                    now_ms(),
                )
                .map_err(|error| error.to_string())?;
            self.fill_image(&book.id, &chapter.url, &image.url, file, width, height);
            let _ = blocking(|| std::thread::sleep(Duration::from_millis(150))).await;
        }

        let images = store
            .cached_chapter_images(&book.id, &chapter.url)
            .map_err(|error| error.to_string())?;
        if !images.is_empty() && images.iter().all(|image| image.file.is_some()) {
            store
                .save_chapter(&book.id, &entry, chapter.position, "", now_ms())
                .map_err(|error| error.to_string())?;
        }
        Ok(())
    }

    /// Fills one chapter's body into the open book when it is still there.
    pub(super) fn fill_chapter(&self, book: &BookId, index: usize, url: &str, text: String) {
        let Some(mut opened) = self.opened.get_untracked() else {
            return;
        };
        if opened.book.id != *book {
            return;
        }
        let mut chapters = (*opened.chapters).clone();
        let Some(chapter) = chapters.get_mut(index) else {
            return;
        };
        if chapter.url.as_deref() != Some(url) {
            return;
        }
        chapter.body = Some(ChapterBody::Text(text));
        opened.chapters = Rc::new(chapters);
        self.opened.set(Some(opened));
        self.chapter_notice.set(None);
    }

    /// Checks a cached catalog in the background when it is old enough.
    pub(super) fn check_updates_if_stale(
        &self,
        book: Book,
        provider: String,
        remote_id: String,
        book_url: Option<String>,
        token: u64,
        checked_at: i64,
    ) {
        if now_ms().saturating_sub(checked_at) >= CATALOG_CHECK_MS {
            self.refresh_catalog(book, provider, remote_id, book_url, token, false);
        }
    }

    /// Asks the configured source for the open book's current catalog.
    pub fn check_updates(&self) {
        let Some(opened) = self.opened.get_untracked() else {
            return;
        };
        let BookSource::Remote {
            provider,
            remote_id,
            url,
        } = &opened.book.source
        else {
            return;
        };
        self.refresh_catalog(
            opened.book.clone(),
            provider.clone(),
            remote_id.clone(),
            url.clone(),
            self.open_token.get(),
            true,
        );
    }

    /// Fetches every chapter of the open remote book that is not cached.
    pub fn download_book(&self) {
        let Some(opened) = self.opened.get_untracked() else {
            return;
        };
        if opened.book.format != BookFormat::Web {
            return;
        }
        if self
            .download
            .get_untracked()
            .is_some_and(|download| download.running)
        {
            self.notice
                .set(Some(t!("notice.download_running").to_string().into()));
            return;
        }
        let Some(store) = self.store.clone() else {
            self.notice
                .set(Some(t!("notice.no_database").to_string().into()));
            return;
        };
        let catalog = match store.cached_catalog(&opened.book.id) {
            Ok(Some(catalog)) => catalog,
            Ok(None) => {
                self.notice
                    .set(Some(t!("notice.open_once").to_string().into()));
                return;
            }
            Err(error) => {
                log::warn!("wenku8 cache: {error}");
                self.notice.set(Some(format!("{error}").into()));
                return;
            }
        };
        let missing: Vec<CachedChapter> = catalog
            .chapters
            .iter()
            .filter(|chapter| !chapter.cached)
            .cloned()
            .collect();
        let total = catalog.chapters.len();
        let mut done = total.saturating_sub(missing.len());
        if missing.is_empty() {
            self.download.set(Some(Download {
                book: opened.book.id.clone(),
                done: total,
                total,
                running: false,
            }));
            self.notice
                .set(Some(t!("notice.all_downloaded").to_string().into()));
            return;
        }

        let book = opened.book.clone();
        self.download.set(Some(Download {
            book: book.id.clone(),
            done,
            total,
            running: true,
        }));
        self.notice.set(Some(
            t!("notice.downloading", title = book.title)
                .to_string()
                .into(),
        ));
        let state = self.clone();
        Owner::detached().run(move || {
            spawn(async move {
                for chapter in missing {
                    match state.download_chapter(&book, &chapter).await {
                        Ok(()) => {
                            done += 1;
                            state.download.set(Some(Download {
                                book: book.id.clone(),
                                done,
                                total,
                                running: true,
                            }));
                            // Space the chapter requests out: Wenku8 answers
                            // a burst with HTTP 429.
                            let _ =
                                blocking(|| std::thread::sleep(Duration::from_millis(1_500))).await;
                        }
                        Err(error) => {
                            log::warn!("wenku8 download: {error}");
                            state.download.set(None);
                            state.notice.set(Some(error.into()));
                            return;
                        }
                    }
                }
                state.download.set(Some(Download {
                    book: book.id.clone(),
                    done,
                    total,
                    running: false,
                }));
                state.notice.set(Some(
                    t!("notice.downloaded", title = book.title)
                        .to_string()
                        .into(),
                ));
            });
        });
    }

    /// Fetches a book's catalog and merges it into the cache.
    pub(super) fn refresh_catalog(
        &self,
        book: Book,
        provider: String,
        remote_id: String,
        book_url: Option<String>,
        token: u64,
        manual: bool,
    ) {
        let Some((base_url, auth)) = self.provider_connection(&provider) else {
            if manual {
                self.notice
                    .set(Some(t!("source.provider_missing").to_string().into()));
            }
            return;
        };
        if self.refresh_inflight.replace(true) {
            if manual {
                self.notice
                    .set(Some(t!("notice.check_running").to_string().into()));
            }
            return;
        }
        let state = self.clone();
        Owner::detached().run(move || {
            spawn(async move {
                let auth_ref = auth.as_ref().map(|(k, v)| (k.as_str(), v.as_str()));
                let result = crate::source::remote_book(
                    &base_url,
                    &remote_id,
                    book_url.as_deref(),
                    auth_ref,
                )
                .await;
                state.refresh_inflight.set(false);
                match result {
                    Ok(remote) => {
                        state.cache_remote_catalog(&book.id, &remote);
                        state.update_catalog(&book.id, &remote, token);
                        if manual && state.open_token.get() == token {
                            state.notice.set(Some(
                                t!("notice.catalog", count = remote.chapters.len())
                                    .to_string()
                                    .into(),
                            ));
                        }
                    }
                    Err(error) => {
                        log::warn!("remote update: {error}");
                        if manual && state.open_token.get() == token {
                            state.notice.set(Some(error.into()));
                        }
                    }
                }
            });
        });
    }

    /// Updates the shelf and the open book after a catalog fetch.
    pub(super) fn update_catalog(&self, id: &BookId, remote: &RemoteBookDetail, token: u64) {
        let mut library = self.library.get_untracked();
        if let Some(existing) = library.get(id).cloned() {
            let mut book = existing;
            book.title = remote.title.clone();
            book.author = remote.author.clone();
            book.chapter_count = remote.chapters.len();
            library.upsert(book.clone());
            self.library.set(library);
            self.save_book(&book);
        } else {
            return;
        }

        if self.open_token.get() != token {
            return;
        }
        let Some(mut opened) = self.opened.get_untracked() else {
            return;
        };
        if opened.book.id != *id {
            return;
        }
        let (chapters, chapter) = merge_catalog(&opened, &remote.chapters);
        opened.book.title = remote.title.clone();
        opened.book.author = remote.author.clone();
        opened.book.chapter_count = remote.chapters.len();
        opened.chapters = Rc::new(chapters);
        opened.chapter = chapter;
        self.opened.set(Some(opened));
        self.ensure_chapter();
    }

    /// Fetches the chapter in front when a remote book has not loaded it.
    pub fn ensure_chapter(&self) {
        let Some(opened) = self.opened.get_untracked() else {
            return;
        };
        let Some(chapter) = opened.current() else {
            return;
        };
        let Some(url) = chapter.url.clone() else {
            return;
        };
        let book = opened.book.id.clone();
        if !chapter.images.is_empty() {
            self.ensure_images(&book, &url, &chapter.images);
            return;
        }
        let cached_images: Vec<RemoteImage> = self
            .cached_images(&book, &url)
            .into_iter()
            .map(Into::into)
            .collect();
        if !cached_images.is_empty() {
            self.fill_images(&book, &url, cached_images.clone());
            self.ensure_images(&book, &url, &cached_images);
            return;
        }
        if chapter.body.is_some() {
            self.chapter_notice.set(None);
            return;
        }
        let title = chapter.title.clone();
        let index = opened.chapter;
        if let Some(text) = self.cached_chapter(&book, &url) {
            // Let the reader show the chapter on its next frame before the
            // text mounts; a text that is already there when the screen is
            // first built never reports its lines, and pagination stays at
            // one page.
            let state = self.clone();
            let cached_url = url.clone();
            Owner::detached().run(move || {
                spawn(async move {
                    let _ = blocking(|| std::thread::sleep(Duration::from_millis(16))).await;
                    state.fill_chapter(&book, index, &cached_url, text);
                });
            });
            return;
        }
        let BookSource::Remote { provider, .. } = &opened.book.source else {
            return;
        };
        let Some((base_url, auth)) = self.provider_connection(provider) else {
            self.chapter_notice
                .set(Some(t!("source.provider_missing").to_string().into()));
            return;
        };
        if !self.remote_inflight.borrow_mut().insert(url.clone()) {
            return;
        }
        self.chapter_notice.set(None);
        let state = self.clone();
        Owner::detached().run(move || {
            spawn(async move {
                let auth_ref = auth.as_ref().map(|(k, v)| (k.as_str(), v.as_str()));
                let result = crate::source::remote_chapter(&base_url, &url, auth_ref).await;
                state.remote_inflight.borrow_mut().remove(&url);
                match result {
                    Ok(page) => {
                        let has_text = page
                            .text
                            .as_deref()
                            .is_some_and(|text| !text.trim().is_empty());
                        if !page.images.is_empty() && !has_text {
                            if let Some(store) = &state.store
                                && let Err(error) =
                                    store.save_chapter_images(&book, &url, &page.images)
                            {
                                log::warn!("wenku8 cache: {error}");
                            }
                            let images: Vec<RemoteImage> = page
                                .images
                                .into_iter()
                                .enumerate()
                                .map(|(position, url)| RemoteImage {
                                    position,
                                    url,
                                    file: None,
                                    width: 0,
                                    height: 0,
                                })
                                .collect();
                            state.chapter_notice.set(None);
                            state.fill_images(&book, &url, images.clone());
                            state.ensure_images(&book, &url, &images);
                        } else {
                            let text = page.text.unwrap_or_default();
                            if let Some(store) = &state.store {
                                let entry = ChapterEntry {
                                    title: title.clone(),
                                    url: url.clone(),
                                };
                                if let Err(error) =
                                    store.save_chapter(&book, &entry, index, &text, now_ms())
                                {
                                    log::warn!("wenku8 cache: {error}");
                                }
                            }
                            state.fill_chapter(&book, index, &url, text);
                        }
                    }
                    Err(error) => {
                        log::warn!("wenku8: {error}");
                        let current = state.opened.get_untracked().is_some_and(|opened| {
                            opened.book.id == book
                                && opened.chapter == index
                                && opened.current().is_some_and(|chapter| {
                                    chapter.body.is_none() && chapter.images.is_empty()
                                })
                        });
                        if current {
                            state.chapter_notice.set(Some(error.into()));
                        }
                    }
                }
            });
        });
    }
}
