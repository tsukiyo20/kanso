//! The app's store: the shelf, the open book and the screen in front.
//!
//! The signals are private. Screens call tracked read methods from bindings
//! and named actions for writes, so a view cannot change one field past the
//! operation that owns its invariants. Work that would block (reading a
//! file, downloading a chapter) holds the store and writes through the same
//! actions; the rules are in `docs/engineering-standards.md`.

mod ai;
mod collections;
mod comic;
mod helpers;
mod library;
mod navigation;
mod notes;
mod sources;
mod sync;
#[cfg(test)]
mod tests;
mod typography;
mod updates;
mod vocab;

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use kanso_ai::{AiConfig, ComicBubble, ExtractedCast, GlossaryEntry, TranslationDisplayMode};
use kanso_core::{
    Annotation, Book, BookId, Bookmark, HighlightTone, Library, ReadingProgress, Sort,
};
use kanso_formats::{Chapter, ChapterBody, FootnoteRef, ImportedBook, TextStyleRun};
use kanso_sources::{FeedPage, RemoteChapterRef, SourceConfig, builtin_presets};
use kanso_store::{CachedImage, Collection, CoverCache, ImageCache, Store, VocabEntry};
use kanso_sync::{
    DiscoveredPeer, LanSyncNode, PairedPeer, PairingTtl, default_icloud_dir, deserialize_peers,
    generate_secret,
};
use nsh_core::TextGeometry;
use nsh_core::prelude::*;

use crate::comic::{Comic, ComicPages, Drag, Page, PageCache, Sizes};
use crate::gestures::PageTurns;
use crate::pagination::Pagination;
use crate::preferences::{
    AppearanceMode, FONT_SIZE_DEFAULT, Language, LineSpacing, ReaderPaper, UpdateChannel, ViewMode,
    parse_font_size,
};
use crate::script::Script;

use helpers::default_device_name;

/// How old a cached remote catalog may be before opening checks it again.
const CATALOG_CHECK_MS: i64 = 6 * 60 * 60 * 1000;

/// Catalog titles and their one-based chapter numbers, kept for previews.
type CatalogEntries = Vec<(String, usize)>;

/// Rendered geometry of one saved highlight/note in the current chapter.
#[derive(Debug, Clone, PartialEq)]
pub struct NoteMarker {
    /// The underlying saved highlight or note.
    pub annotation: Annotation,
    /// Reflowed line rectangles covering `[offset, end_offset)`.
    pub rects: Vec<Bounds<Points>>,
    /// End-of-passage `(x, y)` position for the inline note/highlight badge.
    pub tail: Point<Points>,
}

/// Rendered geometry of one saved bookmark in the current chapter.
#[derive(Debug, Clone, PartialEq)]
pub struct BookmarkMarker {
    /// The underlying saved bookmark.
    pub bookmark: Bookmark,
    /// Reflowed line rectangles highlighting the bookmarked paragraph.
    pub rects: Vec<Bounds<Points>>,
    /// End-of-passage `(x, y)` position for the inline bookmark badge.
    pub tail: Point<Points>,
}

/// An active mouse text selection inside the open novel chapter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextSelection {
    /// Zero-based chapter index.
    pub chapter: usize,
    /// Start UTF-16 offset (inclusive).
    pub start: u32,
    /// End UTF-16 offset (exclusive).
    pub end: u32,
    /// Extracted selected text.
    pub quote: String,
    /// Whether the pointer button is still held down (dragging).
    pub dragging: bool,
}

/// One image shown inside the full-screen illustration lightbox.
#[derive(Debug, Clone, PartialEq)]
pub enum LightboxImage {
    /// A cached image file on disk (remote illustrations).
    File(PathBuf),
    /// A decoded RGBA image from an EPUB archive.
    Rgba {
        /// Width in pixels.
        width: u32,
        /// Height in pixels.
        height: u32,
        /// Straight 8-bit RGBA pixels.
        pixels: Arc<[u8]>,
    },
}

/// State of the full-screen illustration lightbox.
#[derive(Debug, Clone, PartialEq)]
pub struct LightboxState {
    /// Images in this chapter's illustration gallery.
    pub items: Vec<LightboxImage>,
    archive: Rc<Vec<(PathBuf, String)>>,
    /// Currently viewed image index.
    pub index: usize,
    /// Zoom factor (`1.0` = fit to window).
    pub zoom: f32,
}

impl LightboxState {
    pub fn len(&self) -> usize {
        self.items.len().max(self.archive.len())
    }
    pub fn current(&self) -> Option<&LightboxImage> {
        self.items.get(if self.archive.is_empty() {
            self.index
        } else {
            0
        })
    }
}

/// One match from an in-book full-text search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
    /// Zero-based chapter index.
    pub chapter: usize,
    /// Heading of the matching chapter.
    pub chapter_title: String,
    /// UTF-16 offset of the match within the chapter text.
    pub utf16_offset: u32,
    /// Short surrounding excerpt for context.
    pub snippet: String,
}

/// Which tab is active inside the reader's left drawer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ContentsTab {
    /// Chapter table of contents.
    #[default]
    Chapters,
    /// Saved bookmarks for the open book.
    Bookmarks,
    /// Saved highlights and reading notes for the open book.
    Notes,
    Memory,
}

/// Which screen is in front.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    /// The shelf.
    Library,
    /// The open book.
    Reader,
}

/// Which books the shelf shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ShelfFilter {
    /// Every book.
    #[default]
    All,
    /// Prose, including web novels.
    Novels,
    /// Fixed-page books and comics.
    Comics,
    /// Books imported from this machine.
    Local,
    /// Books read from online sources (or cached from one).
    Remote,
}

/// One illustration of a remote chapter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteImage {
    /// Its place in the chapter, counted from zero.
    pub position: usize,
    /// Its address at the source.
    pub url: String,
    /// The cached file, once it has been fetched.
    pub file: Option<PathBuf>,
    /// Its width in pixels, once known.
    pub width: u32,
    /// Its height in pixels, once known.
    pub height: u32,
}

impl RemoteImage {
    /// The cached file, when it has one.
    pub fn path(&self) -> Option<&PathBuf> {
        self.file.as_ref()
    }
}

impl From<CachedImage> for RemoteImage {
    fn from(image: CachedImage) -> Self {
        Self {
            position: image.position,
            url: image.url,
            file: image.file,
            width: image.width,
            height: image.height,
        }
    }
}

/// One chapter of an open book.
#[derive(Debug, Clone, PartialEq)]
pub struct OpenedChapter {
    /// The chapter's heading.
    pub title: String,
    /// What the chapter holds; `None` while a remote chapter is fetched.
    pub body: Option<ChapterBody>,
    /// Where a remote chapter is read from.
    pub url: Option<String>,
    /// A remote chapter's illustrations; empty for text and local chapters.
    pub images: Vec<RemoteImage>,
    /// Inline illustrations embedded in an EPUB chapter (ZIP entry names).
    pub epub_images: Vec<String>,
    /// Inline rich-text style runs (UTF-16 ranges into `ChapterBody::Text`).
    pub styles: Vec<TextStyleRun>,
    /// Clickable footnote references resolved from EPUB XHTML.
    pub footnotes: Vec<FootnoteRef>,
}

impl From<Chapter> for OpenedChapter {
    fn from(chapter: Chapter) -> Self {
        Self {
            title: chapter.title,
            body: Some(chapter.body),
            url: None,
            images: Vec::new(),
            epub_images: chapter.illustrations,
            styles: chapter.styles,
            footnotes: chapter.footnotes,
        }
    }
}

/// How far a whole-book download has come.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Download {
    /// The book being downloaded.
    pub book: BookId,
    /// Chapters whose text is cached.
    pub done: usize,
    /// Chapters in the catalog.
    pub total: usize,
    /// Whether chapters are still being fetched.
    pub running: bool,
}

/// A book whose chapters are loaded.
#[derive(Debug, Clone, PartialEq)]
pub struct Opened {
    /// The book's metadata.
    pub book: Book,
    /// Its chapters, in reading order.
    pub chapters: Rc<Vec<OpenedChapter>>,
    /// The chapter in front, counted from zero.
    pub chapter: usize,
}

impl Opened {
    /// An opened book, at `chapter` when it exists.
    fn new(imported: ImportedBook, chapter: usize) -> Self {
        let chapter = chapter.min(imported.chapters.len().saturating_sub(1));
        Self {
            book: imported.book,
            chapters: Rc::new(imported.chapters.into_iter().map(Into::into).collect()),
            chapter,
        }
    }

    /// An opened remote book, whose chapters are fetched as they are read.
    fn remote(book: Book, chapters: Vec<RemoteChapterRef>, chapter: usize) -> Self {
        let chapter = chapter.min(chapters.len().saturating_sub(1));
        Self {
            book,
            chapters: Rc::new(
                chapters
                    .into_iter()
                    .map(|chapter| OpenedChapter {
                        title: chapter.title,
                        body: None,
                        url: Some(chapter.url),
                        images: Vec::new(),
                        epub_images: Vec::new(),
                        styles: Vec::new(),
                        footnotes: Vec::new(),
                    })
                    .collect(),
            ),
            chapter,
        }
    }

    /// The chapter in front.
    pub fn current(&self) -> Option<&OpenedChapter> {
        self.chapters.get(self.chapter)
    }
}

/// Authentication mode selected in the inline "Add Source" form.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SourceAuthMode {
    /// Anonymous access without credentials.
    #[default]
    None,
    /// HTTP Basic Auth (username + optional password).
    Basic,
    /// HTTP Bearer Token (`Authorization: Bearer ...`).
    Bearer,
    /// Custom HTTP request header (e.g. `X-API-Key` or `Cookie`).
    Header,
}

/// How the book-detail sheet is on screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DetailPhase {
    /// Not shown.
    #[default]
    Closed,
    /// Appearing.
    Opening,
    /// At rest, and holding the keyboard focus.
    Open,
    /// Going away; still on screen for the length of its transition.
    Closing,
}

/// A cover flight from the shelf to the detail sheet's cover.
#[derive(Debug, Clone, PartialEq)]
pub struct HeroFlight {
    /// The book whose cover is flying.
    pub book: Book,
    /// The cover's source rectangle in window points.
    pub source: (f32, f32, f32, f32),
    /// The detail cover's rectangle, once the sheet has laid out.
    pub target: Option<(f32, f32, f32, f32)>,
}

/// One excerpt from a book's cached text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Excerpt {
    /// The sentence.
    pub text: String,
    /// The chapter it comes from, as short as a citation: `序章`, `第一章`.
    pub cite: String,
}

/// The app's store. Its fields stay private: see the read and action
/// sections in `impl AppState`.
#[derive(Clone)]
pub struct AppState {
    /// The screen in front.
    screen: Signal<Screen>,
    /// Every book on the shelf.
    library: Signal<Library>,
    /// The book being read, when its chapters are loaded.
    opened: Signal<Option<Opened>>,
    /// Where the open book's chapter falls on the reader's pages.
    pagination: Signal<Pagination>,
    /// Whether the chapter list is open.
    contents: Signal<bool>,
    /// Active tab inside the reader drawer (Chapters / Bookmarks / Notes).
    contents_tab: Signal<ContentsTab>,
    /// Saved bookmarks for the currently open book.
    bookmarks: Signal<Vec<Bookmark>>,
    /// Saved highlights and notes for the currently open book.
    annotations: Signal<Vec<Annotation>>,
    /// Whether the highlight & note composer popover is open.
    note_composer_open: Signal<bool>,
    /// Draft excerpt text in the note composer.
    note_quote: Signal<String>,
    /// Draft reader commentary in the note composer.
    note_draft: Signal<String>,
    /// Selected highlight color in the note composer.
    note_color: Signal<HighlightTone>,
    /// Optional exact UTF-16 `(start, end)` range captured for the note composer.
    note_range: Rc<Cell<Option<(u32, u32)>>>,
    /// Saved note currently previewed in a floating popover (hover/click on inline badge).
    active_note_preview: Signal<Option<Annotation>>,
    /// Currently tapped EPUB footnote shown in the floating footnote popover.
    active_footnote: Signal<Option<FootnoteRef>>,
    /// Whether the novel-comic cross-media scene comparison popover is open.
    compare_open: Signal<bool>,
    /// Long-pressed comic page `(chapter, page_index)` showing the floating action bar.
    comic_selection: Signal<Option<(usize, usize)>>,
    /// Active drag or double-click text selection in the novel reader.
    text_selection: Signal<Option<TextSelection>>,
    /// Anchor UTF-16 offset where a pointer drag started.
    selection_anchor: Rc<Cell<Option<u32>>>,
    /// Click count recorded on `PressDown` (for double-click paragraph selection).
    selection_clicks: Rc<Cell<u32>>,
    /// Incremented whenever `text_geometry` refreshes (resize, font change, chapter load).
    text_layout_epoch: Signal<u64>,
    /// Latest laid-out text geometry for hit-testing and highlight rectangles.
    text_geometry: Rc<RefCell<Option<TextGeometry>>>,
    /// Monotonic token for auto-dismissing transient HUD notices.
    notice_token: Rc<Cell<u64>>,
    /// Whether the in-book full-text search panel is open.
    reader_search_open: Signal<bool>,
    history_limit: Signal<Option<(usize, u32)>>,
    /// Current query in the in-book full-text search panel.
    reader_search_query: Signal<String>,
    /// Current match list for `reader_search_query`.
    reader_search_hits: Signal<Vec<SearchHit>>,
    /// Full-screen illustration lightbox, when open.
    lightbox: Signal<Option<LightboxState>>,
    art_token: Rc<Cell<u64>>,
    /// Whether the reader's `Aa` typography popover is open.
    typography_open: Signal<bool>,
    /// Whether the reader is hiding chrome bars for distraction-free focus.
    reader_immersive: Signal<bool>,
    /// The novel reader's prose font size, in points.
    script: Signal<Script>,
    converted: Signal<Option<Rc<(Script, String, String)>>>,
    reader_family: Signal<String>,
    reader_font_size: Signal<f32>,
    facing: Signal<bool>,
    vertical: Signal<bool>,
    ruby: Signal<bool>,
    /// The novel reader's line-height rhythm.
    reader_spacing: Signal<LineSpacing>,
    /// The novel reader's page paper tint.
    reader_paper: Signal<ReaderPaper>,
    /// The chapter list's scroll view, scrolled to the chapter in front.
    contents_scroll: ElementRef,
    /// How the open comic is shown and where the reader is in it.
    comic: Signal<Comic>,
    /// The decoded pages of the current comic view.
    comic_view: Signal<Option<ComicPages>>,
    /// The page sizes of the open comic chapter, for the strip.
    strip_sizes: Signal<Option<Sizes>>,
    /// Counts changes to the strip's decoded pages.
    comic_epoch: Signal<u64>,
    /// The strip's scroll view, scrolled to the page the reader is on.
    strip_scroll: ElementRef,
    /// What the shelf's search field holds.
    search: Signal<String>,
    /// Whether the compact window's search field is in front.
    search_open: Signal<bool>,
    /// Whether the search field has the keyboard focus.
    search_focused: Signal<bool>,
    /// The shelf's search field, so a key can put the cursor in it.
    search_field: ElementRef,
    /// The book in front on the shelf: its place in the visible list.
    selected: Signal<usize>,
    /// Whether the book-detail sheet is on screen.
    detail_open: Signal<bool>,
    /// Whether the book-detail sheet's `···` action menu is open.
    detail_menu_open: Signal<bool>,
    /// Whether the book-detail sheet is asking to confirm removing the book.
    detail_confirm_remove: Signal<bool>,
    /// Whether the book-detail sheet is editing the book's metadata inline.
    detail_editing: Signal<bool>,
    /// Draft title in the metadata editor.
    edit_title: Signal<String>,
    /// Draft author in the metadata editor.
    edit_author: Signal<String>,
    /// Draft series name in the metadata editor.
    edit_series: Signal<String>,
    /// Draft 1-based volume number in the metadata editor.
    edit_series_index: Signal<String>,
    /// How the book-detail sheet is on screen.
    detail_phase: Signal<DetailPhase>,
    /// The sheet's close button, focused when the sheet finishes opening.
    detail_close: ElementRef,
    /// The sheet's cover, measured for the shelf's cover flight.
    detail_cover: ElementRef,
    /// A cover flying from the shelf to the detail sheet.
    hero: Signal<Option<HeroFlight>>,
    /// The sheet's "show on shelf" button.
    detail_shelf: ElementRef,
    /// The sheet's "continue reading" button.
    detail_continue: ElementRef,
    /// The control that opened the sheet, focused when it closes.
    detail_trigger: ElementRef,
    /// The order the shelf is in.
    sort: Signal<Sort>,
    /// Whether the collection bar's sort menu is open.
    sort_open: Signal<bool>,
    /// Which books the shelf shows.
    filter: Signal<ShelfFilter>,
    /// User-created custom collections (reading lists).
    collections: Signal<Vec<Collection>>,
    /// Collection membership map (`collection_id -> book ids`).
    collection_members: Signal<HashMap<String, HashSet<BookId>>>,
    /// Active custom collection filter, when browsing one collection.
    active_collection: Signal<Option<String>>,
    /// Whether the sidebar inline "New Collection" input is visible.
    collection_adding: Signal<bool>,
    /// Draft name for a new collection.
    collection_draft: Signal<String>,
    /// Whether multi-select batch management mode is active in the library.
    batch_mode: Signal<bool>,
    /// Checked book IDs in batch management mode.
    batch_selected: Signal<HashSet<BookId>>,
    /// Draft series name in the batch action bar.
    batch_series_input: Signal<String>,
    /// Draft author name in the batch action bar.
    batch_author_input: Signal<String>,
    /// Whether batch delete confirmation is armed.
    batch_confirm_delete: Signal<bool>,
    /// Optional local directory watched for newly added books.
    watch_folder: Signal<String>,
    /// Whether a watch-folder scan is currently running.
    watch_scanning: Signal<bool>,
    /// The language the app speaks.
    language: Signal<Language>,
    /// The light the app is drawn in.
    appearance: Signal<AppearanceMode>,
    /// Selected update channel (Stable formal releases vs Beta prereleases).
    update_channel: Signal<UpdateChannel>,
    /// Latest discovered beta/prerelease update, when on the Beta channel.
    beta_update: Signal<Option<crate::updater::BetaRelease>>,
    /// Whether an update check is currently running.
    update_checking: Signal<bool>,
    /// Download/check progress (`None` idle, `Some(-1.0)` indeterminate, `Some(0.0..=1.0)`).
    update_progress: Signal<Option<f32>>,
    /// Status message from the last update check.
    update_status: Signal<Option<SharedString>>,
    /// Whether the first-launch quick setup guide is shown (skippable).
    onboarding_open: Signal<bool>,
    /// Current step (0..=2) inside the full-screen onboarding wizard.
    onboarding_step: Signal<usize>,
    /// How the library is shown: a cover catalogue or a physical shelf.
    view_mode: Signal<ViewMode>,
    /// Whether the settings sheet is open.
    settings_open: Signal<bool>,
    /// Whether the multi-device sync modal is open.
    sync_open: Signal<bool>,
    /// The sync modal's close button, focused when it opens.
    sync_close: ElementRef,
    /// Whether the developer UI gallery is open.
    gallery_open: Signal<bool>,
    /// The settings dialog's close button, focused when it opens.
    settings_close: ElementRef,
    /// A message for the reader: an import that failed, or what is coming.
    notice: Signal<Option<SharedString>>,
    /// Why the remote chapter in front could not be fetched.
    chapter_notice: Signal<Option<SharedString>>,
    /// The whole-book download in progress or just finished.
    download: Signal<Option<Download>>,
    /// Configured online sources (built-in public-domain OPDS + user sources).
    sources: Signal<Vec<SourceConfig>>,
    /// Whether the Discover / Online Sources sheet is open.
    sources_open: Signal<bool>,
    /// Currently selected source id inside the Sources sheet.
    active_source: Signal<String>,
    /// Current browsed or searched catalog page in the Sources sheet.
    source_feed: Signal<Option<FeedPage>>,
    /// Navigation history stack `(title, url)` for drilling into sub-catalogs.
    source_history: Signal<Vec<(String, String)>>,
    /// Search input inside the Sources sheet.
    source_search: Signal<String>,
    /// Whether the active source currently exposes an in-app search bar.
    source_searchable: Signal<bool>,
    /// Whether a feed/search fetch is currently running in the Sources sheet.
    source_loading: Signal<bool>,
    /// Error message from the last source fetch/search.
    source_error: Signal<Option<SharedString>>,
    /// Optional browser login/verification URL from a 401/403 source challenge.
    source_login_url: Signal<Option<String>>,
    /// Whether the inline "Add Source" form is expanded.
    source_adding: Signal<bool>,
    /// Whether probing a custom source URL is in flight.
    source_probing: Signal<bool>,
    /// URL field of the "Add Source" form.
    source_url_input: Signal<String>,
    /// Optional custom name field of the "Add Source" form.
    source_name_input: Signal<String>,
    /// Authentication mode selected in the "Add Source" form.
    source_auth_mode: Signal<SourceAuthMode>,
    /// Optional HTTP Basic Auth username field of the "Add Source" form.
    source_user_input: Signal<String>,
    /// Optional HTTP Basic Auth password field of the "Add Source" form.
    source_pass_input: Signal<String>,
    /// Bearer token field of the "Add Source" form.
    source_token_input: Signal<String>,
    /// Custom header name field of the "Add Source" form.
    source_header_name_input: Signal<String>,
    /// Custom header value field of the "Add Source" form.
    source_header_value_input: Signal<String>,
    /// Error from probing/adding a custom source URL.
    source_add_error: Signal<Option<SharedString>>,
    /// Optional browser login/verification URL returned while probing a new source.
    source_add_login_url: Signal<Option<String>>,
    /// Catalog entry id currently being downloaded or added.
    source_busy_id: Signal<Option<String>>,
    /// Monotonic token so stale source fetches never overwrite a newer selection.
    source_token: Rc<Cell<u64>>,
    /// Directory where books downloaded from OPDS catalogs are saved.
    downloads_dir: Option<PathBuf>,
    /// Directory where exported Markdown notes are written.
    exports_dir: Option<PathBuf>,
    /// Directory storing imported offline dictionaries.
    dict_dir: Option<PathBuf>,
    /// In-memory 0ms offline dictionary index.
    offline_dict: Rc<RefCell<crate::dict::OfflineDict>>,
    /// `(dictionary_files, indexed_entries)` for reactive settings display.
    dict_stats: Signal<(usize, usize)>,
    /// Saved vocabulary notebook entries.
    vocab: Signal<Vec<VocabEntry>>,
    /// The remote chapters being fetched now, by URL.
    remote_inflight: Rc<RefCell<HashSet<String>>>,
    /// The remote chapters whose illustrations are being fetched now.
    image_inflight: Rc<RefCell<HashSet<String>>>,
    /// Counts books opened; a late answer for an older one is dropped.
    open_token: Rc<Cell<u64>>,
    /// Whether a catalog check is already running.
    refresh_inflight: Rc<Cell<bool>>,
    /// The wheel deltas since the last page turn.
    paging: Rc<Cell<PageTurns>>,
    /// The decoded pages kept for turning back.
    comic_cache: Rc<RefCell<PageCache>>,
    /// Vertical edge profiles of decoded comic pages, for linking split spreads.
    comic_edges: Rc<RefCell<HashMap<usize, crate::comic::Edges>>>,
    /// The pages the strip is showing.
    strip_pages: Rc<RefCell<BTreeMap<usize, Page>>>,
    /// The page the strip is at, which the reader's progress records.
    strip_page: Rc<Cell<usize>>,
    /// Whether the strip has been scrolled to the reader's page.
    strip_jumped: Rc<Cell<bool>>,
    /// The entries being decoded now.
    comic_inflight: Rc<RefCell<HashSet<String>>>,
    /// The current comic view's token: a late page is dropped.
    comic_token: Rc<Cell<u64>>,
    /// The size the comic stage last laid out at.
    comic_size: Signal<(f32, f32)>,
    /// A drag that pans a zoomed page: where it started and the pan then.
    comic_drag: Rc<Cell<Option<Drag>>>,
    /// Excerpts already read from the cache, by book.
    excerpts: Rc<RefCell<HashMap<BookId, Option<Excerpt>>>>,
    /// Catalog titles already read from the cache, by book.
    catalogs: Rc<RefCell<HashMap<BookId, CatalogEntries>>>,
    /// Where the library is saved, when there is a data directory.
    store: Option<Arc<Store>>,
    /// Stable device id for cross-device sync.
    sync_device_id: String,
    /// Human-readable name for this device.
    sync_device_name: String,
    /// Whether iCloud Drive / folder incremental sync is enabled.
    sync_icloud_enabled: Signal<bool>,
    /// Path to the iCloud Drive or custom shared sync folder.
    sync_folder_path: Signal<String>,
    /// Whether decentralized LAN pairing & auto-sync is enabled.
    sync_lan_enabled: Signal<bool>,
    /// Display `ip:port` of the running local LAN sync server.
    sync_lan_addr: Signal<String>,
    /// Current 6-digit pairing PIN for incoming LAN pairing requests.
    sync_lan_pin: Signal<String>,
    /// Chosen pairing expiration preset for new LAN pairings.
    sync_lan_ttl: Signal<PairingTtl>,
    /// Persisted paired LAN peers.
    sync_lan_peers: Signal<Vec<PairedPeer>>,
    /// Online Kanso devices discovered on the local network.
    sync_lan_discovered: Signal<Vec<DiscoveredPeer>>,
    /// Target `ip:port` entered in the LAN pairing form.
    sync_pair_addr: Signal<String>,
    /// Target 6-digit PIN entered in the LAN pairing form.
    sync_pair_pin: Signal<String>,
    /// Status message for the last sync or pairing operation.
    sync_status: Signal<Option<SharedString>>,
    /// WebDAV server base URL for cloud snapshot sync.
    sync_webdav_url: Signal<String>,
    /// Optional WebDAV username.
    sync_webdav_user: Signal<String>,
    /// Optional WebDAV password.
    sync_webdav_pass: Signal<String>,
    /// Optional Komga server base URL for reading-progress write-back.
    sync_komga_url: Signal<String>,
    /// Optional Komga API key (`X-API-Key`).
    sync_komga_key: Signal<String>,
    /// Running LAN sync node when LAN sync is enabled.
    lan_node: Rc<RefCell<Option<Arc<LanSyncNode>>>>,
    /// Where book covers are kept, beside the library.
    covers: Option<CoverCache>,
    /// Where illustration files are kept, beside the library.
    images: Option<ImageCache>,
    /// Local / OpenAI-compatible AI configuration.
    ai_config: Signal<AiConfig>,
    /// Whether the reader's floating AI assistant popover is open.
    ai_panel_open: Signal<bool>,
    /// Whether the AI model settings modal is open.
    ai_settings_open: Signal<bool>,
    /// Close button ref of the AI settings modal.
    ai_settings_close: ElementRef,
    /// Whether probing `/models` on the configured AI endpoint is running.
    ai_probing: Signal<bool>,
    /// Model IDs discovered from the configured AI endpoint.
    ai_models: Signal<Vec<String>>,
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    speech_stop: Rc<RefCell<Option<Rc<std::sync::mpsc::Sender<()>>>>>,
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    speaking: Signal<bool>,
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    speaking_range: Signal<Option<(u32, u32)>>,
    /// Whether an AI translation or recap request is currently in flight.
    ai_busy: Signal<bool>,
    /// Error message from the last AI request, if any.
    ai_error: Signal<Option<SharedString>>,
    /// How novel translation is displayed (`Off`, `Bilingual`, `Replace`).
    translation_mode: Signal<TranslationDisplayMode>,
    /// Cached or freshly translated text for the currently open novel chapter.
    translated_chapter: Signal<Option<String>>,
    /// Cached or freshly translated speech bubbles by comic page index.
    editing_bubble: Signal<Option<(usize, usize)>>,
    comic_bubbles: Signal<HashMap<usize, Vec<ComicBubble>>>,
    /// When true, temporarily hides comic bubble overlays to peek at the original art.
    comic_peek_original: Signal<bool>,
    /// When true, silently pre-translates the next 2 comic pages in the background.
    comic_auto_pretranslate: Signal<bool>,
    /// Comic page indices currently being silently pre-translated.
    comic_prefetch_inflight: Rc<RefCell<HashSet<usize>>>,
    /// Per-book mandatory glossary terms for consistent character/term translation.
    book_glossary: Signal<Vec<GlossaryEntry>>,
    /// Draft source term input in the glossary editor.
    glossary_src_input: Signal<String>,
    /// Draft target term input in the glossary editor.
    glossary_dst_input: Signal<String>,
    /// Whether the spoiler-free story recap sheet is open.
    ai_recap_open: Signal<bool>,
    studying: Signal<bool>,
    ending: Signal<bool>,
    last_activity: Rc<Cell<Option<Instant>>>,
    journal: Signal<bool>,
    journal_rows: Signal<Rc<Vec<(String, Annotation)>>>,
    /// Generated spoiler-free story recap text.
    ai_recap_text: Signal<Option<String>>,
    /// Spoiler-free cast, terminology, and relation suggestions extracted so far.
    extracted_cast: Signal<Option<ExtractedCast>>,
    /// Monotonic token so late AI replies for an earlier chapter/book are dropped.
    ai_token: Rc<Cell<u64>>,
}

impl AppState {
    /// The state, with the library loaded from the data directory.
    pub fn new() -> Self {
        let directory = std::env::var_os("KANSO_DATA_DIR")
            .filter(|value| !value.is_empty())
            .map(std::path::PathBuf::from)
            .or_else(data_dir);
        let store = directory.as_ref().and_then(|directory| {
            match Store::open(directory.join("kanso.db")) {
                Ok(store) => Some(Arc::new(store)),
                Err(error) => {
                    log::warn!("library: {error}");
                    None
                }
            }
        });
        let covers = directory
            .as_ref()
            .map(|directory| CoverCache::new(directory.join("covers")));
        let downloads_dir = directory
            .as_ref()
            .map(|directory| directory.join("downloads"));
        let exports_dir = directory
            .as_ref()
            .map(|directory| directory.join("exports"));
        let dict_dir = directory
            .as_ref()
            .map(|directory| directory.join("dictionaries"));
        let offline_dict = dict_dir
            .as_ref()
            .map(|dir| crate::dict::OfflineDict::load_dir(dir))
            .unwrap_or_default();
        let dict_counts = (offline_dict.dict_count(), offline_dict.entry_count());
        let vocab = store
            .as_ref()
            .and_then(|s| s.vocab_entries().ok())
            .unwrap_or_default();
        let images = directory.map(|directory| ImageCache::new(directory.join("illustrations")));
        let library = store
            .as_ref()
            .and_then(|store| match store.load() {
                Ok(library) => Some(library),
                Err(error) => {
                    log::warn!("library: {error}");
                    None
                }
            })
            .unwrap_or_default();
        let language = store
            .as_ref()
            .and_then(|store| store.setting("language").ok().flatten())
            .and_then(|key| Language::from_key(&key))
            .unwrap_or_default();
        let appearance = store
            .as_ref()
            .and_then(|store| store.setting("appearance").ok().flatten())
            .and_then(|key| AppearanceMode::from_key(&key))
            .unwrap_or_default();
        let update_channel = store
            .as_ref()
            .and_then(|store| store.setting("update_channel").ok().flatten())
            .and_then(|key| UpdateChannel::from_key(&key))
            .unwrap_or_default();
        let onboarding_open = std::env::var_os("KANSO_SKIP_ONBOARDING").is_none()
            && store.as_ref().is_none_or(|store| {
                store
                    .setting("onboarding_completed")
                    .ok()
                    .flatten()
                    .as_deref()
                    != Some("1")
            });
        let view_mode = store
            .as_ref()
            .and_then(|store| store.setting("library_view").ok().flatten())
            .and_then(|key| ViewMode::from_key(&key))
            .unwrap_or_default();
        let reader_font_size = store
            .as_ref()
            .and_then(|store| store.setting("reader_font_size").ok().flatten())
            .and_then(|raw| parse_font_size(&raw))
            .unwrap_or(FONT_SIZE_DEFAULT);
        let reader_spacing = store
            .as_ref()
            .and_then(|store| store.setting("reader_spacing").ok().flatten())
            .and_then(|key| LineSpacing::from_key(&key))
            .unwrap_or_default();
        let reader_paper = store
            .as_ref()
            .and_then(|store| store.setting("reader_paper").ok().flatten())
            .and_then(|key| ReaderPaper::from_key(&key))
            .unwrap_or_default();
        let mut sources = builtin_presets();
        if let Some(saved) = store
            .as_ref()
            .and_then(|store| store.setting("sources_v1").ok().flatten())
            .and_then(|json| kanso_sources::deserialize_configs(&json))
        {
            for custom in saved {
                if !sources.iter().any(|existing| existing.id == custom.id) {
                    sources.push(custom);
                }
            }
        }
        let default_searchable = sources.first().is_some_and(|source| {
            source.search_template.is_some() || source.kind == kanso_sources::SourceKind::KansoV1
        });
        let default_source = sources
            .first()
            .map(|source| source.id.clone())
            .unwrap_or_default();
        let sync_device_id = store
            .as_ref()
            .and_then(|s| s.setting("sync_device_id").ok().flatten())
            .filter(|id| !id.trim().is_empty())
            .unwrap_or_else(|| {
                let id = generate_secret("kanso-device")[..16].to_owned();
                if let Some(s) = store.as_ref() {
                    let _ = s.set_setting("sync_device_id", &id);
                }
                id
            });
        let sync_device_name = store
            .as_ref()
            .and_then(|s| s.setting("sync_device_name").ok().flatten())
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(default_device_name);
        let sync_icloud_enabled = store
            .as_ref()
            .and_then(|s| s.setting("sync_icloud_enabled").ok().flatten())
            .is_some_and(|v| v == "1" || v == "true");
        let sync_folder_path = store
            .as_ref()
            .and_then(|s| s.setting("sync_folder_path").ok().flatten())
            .filter(|p| !p.trim().is_empty())
            .or_else(|| default_icloud_dir().map(|p| p.to_string_lossy().into_owned()))
            .unwrap_or_default();
        let sync_lan_enabled = store
            .as_ref()
            .and_then(|s| s.setting("sync_lan_enabled").ok().flatten())
            .is_some_and(|v| v == "1" || v == "true");
        let sync_lan_peers: Vec<PairedPeer> = store
            .as_ref()
            .and_then(|s| s.setting("sync_lan_peers").ok().flatten())
            .map(|raw| deserialize_peers(&raw))
            .unwrap_or_default();
        let ai_config: AiConfig = store
            .as_ref()
            .and_then(|s| s.setting("ai_config_v1").ok().flatten())
            .map(|raw| AiConfig::from_json(&raw))
            .unwrap_or_default();
        let collections = store
            .as_ref()
            .and_then(|s| s.collections().ok())
            .unwrap_or_default();
        let collection_members = store
            .as_ref()
            .and_then(|s| s.collection_members().ok())
            .unwrap_or_default();
        let comic_auto_pretranslate = store
            .as_ref()
            .and_then(|s| s.setting("ai_comic_pretranslate").ok().flatten())
            .is_none_or(|v| v != "0");
        let watch_folder = store
            .as_ref()
            .and_then(|s| s.setting("watch_folder_path").ok().flatten())
            .unwrap_or_default();
        let sync_webdav_url = store
            .as_ref()
            .and_then(|s| s.setting("sync_webdav_url").ok().flatten())
            .unwrap_or_default();
        let sync_webdav_user = store
            .as_ref()
            .and_then(|s| s.setting("sync_webdav_user").ok().flatten())
            .unwrap_or_default();
        let sync_webdav_pass = store
            .as_ref()
            .and_then(|s| s.setting("sync_webdav_pass").ok().flatten())
            .unwrap_or_default();
        let sync_komga_url = store
            .as_ref()
            .and_then(|s| s.setting("sync_komga_url").ok().flatten())
            .unwrap_or_default();
        let sync_komga_key = store
            .as_ref()
            .and_then(|s| s.setting("sync_komga_key").ok().flatten())
            .unwrap_or_default();
        language.apply();
        appearance.apply();
        let state = Self {
            screen: signal(Screen::Library),
            library: signal(library),
            opened: signal(None),
            pagination: signal(Pagination::new()),
            contents: signal(false),
            contents_tab: signal(ContentsTab::Chapters),
            bookmarks: signal(Vec::new()),
            annotations: signal(Vec::new()),
            note_composer_open: signal(false),
            note_quote: signal(String::new()),
            note_draft: signal(String::new()),
            note_color: signal(HighlightTone::Yellow),
            note_range: Rc::new(Cell::new(None)),
            active_note_preview: signal(None),
            active_footnote: signal(None),
            compare_open: signal(false),
            comic_selection: signal(None),
            text_selection: signal(None),
            selection_anchor: Rc::new(Cell::new(None)),
            selection_clicks: Rc::new(Cell::new(0)),
            text_layout_epoch: signal(0),
            text_geometry: Rc::new(RefCell::new(None)),
            notice_token: Rc::new(Cell::new(0)),
            reader_search_open: signal(false),
            history_limit: signal(None),
            reader_search_query: signal(String::new()),
            reader_search_hits: signal(Vec::new()),
            lightbox: signal(None),
            art_token: Rc::new(Cell::new(0)),
            typography_open: signal(false),
            reader_immersive: signal(false),
            script: signal(Script::Original),
            converted: signal(None),
            reader_family: signal(String::new()),
            reader_font_size: signal(reader_font_size),
            facing: signal(false),
            vertical: signal(false),
            ruby: signal(true),
            reader_spacing: signal(reader_spacing),
            reader_paper: signal(reader_paper),
            contents_scroll: element_ref(),
            search: signal(String::new()),
            search_open: signal(false),
            search_focused: signal(false),
            search_field: element_ref(),
            selected: signal(0),
            detail_open: signal(false),
            detail_menu_open: signal(false),
            detail_confirm_remove: signal(false),
            detail_editing: signal(false),
            edit_title: signal(String::new()),
            edit_author: signal(String::new()),
            edit_series: signal(String::new()),
            edit_series_index: signal(String::new()),
            detail_phase: signal(DetailPhase::Closed),
            detail_close: element_ref(),
            detail_cover: element_ref(),
            hero: signal(None),
            detail_shelf: element_ref(),
            detail_continue: element_ref(),
            detail_trigger: element_ref(),
            sort: signal(Sort::RecentlyOpened),
            sort_open: signal(false),
            filter: signal(ShelfFilter::All),
            collections: signal(collections),
            collection_members: signal(collection_members),
            active_collection: signal(None),
            collection_adding: signal(false),
            collection_draft: signal(String::new()),
            batch_mode: signal(false),
            batch_selected: signal(HashSet::new()),
            batch_series_input: signal(String::new()),
            batch_author_input: signal(String::new()),
            batch_confirm_delete: signal(false),
            watch_folder: signal(watch_folder),
            watch_scanning: signal(false),
            language: signal(language),
            appearance: signal(appearance),
            update_channel: signal(update_channel),
            beta_update: signal(None),
            update_checking: signal(false),
            update_progress: signal(None),
            update_status: signal(None),
            onboarding_open: signal(onboarding_open),
            onboarding_step: signal(0),
            view_mode: signal(view_mode),
            settings_open: signal(false),
            sync_open: signal(false),
            sync_close: element_ref(),
            gallery_open: signal(false),
            settings_close: element_ref(),
            notice: signal(None),
            chapter_notice: signal(None),
            download: signal(None),
            sources: signal(sources),
            sources_open: signal(false),
            active_source: signal(default_source),
            source_feed: signal(None),
            source_history: signal(Vec::new()),
            source_search: signal(String::new()),
            source_searchable: signal(default_searchable),
            source_loading: signal(false),
            source_error: signal(None),
            source_login_url: signal(None),
            source_adding: signal(false),
            source_probing: signal(false),
            source_url_input: signal(String::new()),
            source_name_input: signal(String::new()),
            source_auth_mode: signal(SourceAuthMode::None),
            source_user_input: signal(String::new()),
            source_pass_input: signal(String::new()),
            source_token_input: signal(String::new()),
            source_header_name_input: signal(String::new()),
            source_header_value_input: signal(String::new()),
            source_add_error: signal(None),
            source_add_login_url: signal(None),
            source_busy_id: signal(None),
            source_token: Rc::new(Cell::new(0)),
            downloads_dir,
            exports_dir,
            dict_dir,
            offline_dict: Rc::new(RefCell::new(offline_dict)),
            dict_stats: signal(dict_counts),
            vocab: signal(vocab),
            remote_inflight: Rc::new(RefCell::new(HashSet::new())),
            image_inflight: Rc::new(RefCell::new(HashSet::new())),
            open_token: Rc::new(Cell::new(0)),
            refresh_inflight: Rc::new(Cell::new(false)),
            comic: signal(Comic::default()),
            comic_view: signal(None),
            strip_sizes: signal(None),
            comic_epoch: signal(0),
            strip_scroll: element_ref(),
            paging: Rc::new(Cell::new(PageTurns::new())),
            comic_cache: Rc::new(RefCell::new(PageCache::default())),
            comic_edges: Rc::new(RefCell::new(HashMap::new())),
            strip_pages: Rc::new(RefCell::new(BTreeMap::new())),
            strip_page: Rc::new(Cell::new(0)),
            strip_jumped: Rc::new(Cell::new(false)),
            comic_inflight: Rc::new(RefCell::new(HashSet::new())),
            comic_token: Rc::new(Cell::new(0)),
            comic_size: signal((0.0, 0.0)),
            comic_drag: Rc::new(Cell::new(None)),
            excerpts: Rc::new(RefCell::new(HashMap::new())),
            catalogs: Rc::new(RefCell::new(HashMap::new())),
            store,
            sync_device_id,
            sync_device_name,
            sync_icloud_enabled: signal(sync_icloud_enabled),
            sync_folder_path: signal(sync_folder_path),
            sync_lan_enabled: signal(sync_lan_enabled),
            sync_lan_addr: signal(String::new()),
            sync_lan_pin: signal(String::new()),
            sync_lan_ttl: signal(PairingTtl::Days30),
            sync_lan_peers: signal(sync_lan_peers),
            sync_lan_discovered: signal(Vec::new()),
            sync_pair_addr: signal(String::new()),
            sync_pair_pin: signal(String::new()),
            sync_status: signal(None),
            sync_webdav_url: signal(sync_webdav_url),
            sync_webdav_user: signal(sync_webdav_user),
            sync_webdav_pass: signal(sync_webdav_pass),
            sync_komga_url: signal(sync_komga_url),
            sync_komga_key: signal(sync_komga_key),
            lan_node: Rc::new(RefCell::new(None)),
            covers,
            images,
            ai_config: signal(ai_config),
            ai_panel_open: signal(false),
            ai_settings_open: signal(false),
            ai_settings_close: element_ref(),
            ai_probing: signal(false),
            ai_models: signal(Vec::new()),
            #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
            speech_stop: Rc::new(RefCell::new(None)),
            #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
            speaking: signal(false),
            #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
            speaking_range: signal(None),
            ai_busy: signal(false),
            ai_error: signal(None),
            translation_mode: signal(TranslationDisplayMode::Off),
            translated_chapter: signal(None),
            comic_bubbles: signal(HashMap::new()),
            editing_bubble: signal(None),
            comic_peek_original: signal(false),
            comic_auto_pretranslate: signal(comic_auto_pretranslate),
            comic_prefetch_inflight: Rc::new(RefCell::new(HashSet::new())),
            book_glossary: signal(Vec::new()),
            glossary_src_input: signal(String::new()),
            glossary_dst_input: signal(String::new()),
            ai_recap_open: signal(false),
            studying: signal(false),
            ending: signal(false),
            last_activity: Rc::new(Cell::new(None)),
            journal: signal(false),
            journal_rows: signal(Rc::new(Vec::new())),
            ai_recap_text: signal(None),
            extracted_cast: signal(None),
            ai_token: Rc::new(Cell::new(0)),
        };
        // Open on the book the reader was last in, not merely the one whose
        // file was touched most recently.
        if let Some((book, _)) = state.continue_reading() {
            state.select_book(&book.id);
        }
        let convert = state.clone();
        effect(move || convert.refresh_script());
        state.init_sync_services();
        state.init_watch_folder();
        state.check_for_updates(true);
        state
    }

    // -----------------------------------------------------------------------
    // Store reads
    //
    // Views never see a writable signal. Every read below is tracked: call
    // it inside a text/style/dynamic binding and that binding follows the
    // value. Listeners use the explicit `*_untracked` reads where noted.

    /// The screen in front.
    pub fn screen(&self) -> Screen {
        self.screen.get()
    }

    /// Currently active EPUB footnote preview, if any.
    pub fn active_footnote(&self) -> Option<FootnoteRef> {
        self.active_footnote.get()
    }

    /// Opens the floating footnote popover for `footnote`.
    pub fn show_footnote(&self, footnote: FootnoteRef) {
        self.active_note_preview.set(None);
        self.active_footnote.set(Some(footnote));
    }

    /// Closes the floating footnote popover.
    pub fn clear_footnote(&self) {
        if self.active_footnote.get_untracked().is_some() {
            self.active_footnote.set(None);
        }
    }

    /// Whether the developer gallery is open.
    pub fn gallery_open(&self) -> bool {
        self.gallery_open.get()
    }

    /// How many books the library holds, whatever the filter or search.
    pub fn library_len(&self) -> usize {
        self.library.get().len()
    }

    /// The reader's saved place in `id`.
    pub fn progress(&self, id: &BookId) -> Option<ReadingProgress> {
        self.library.get().progress(id).copied()
    }

    /// The open book, when its chapters are loaded.
    pub fn opened(&self) -> Option<Opened> {
        self.opened.get()
    }

    /// The open book, for an event listener: reading it subscribes nothing.
    pub fn opened_untracked(&self) -> Option<Opened> {
        self.opened.get_untracked()
    }

    /// Where the open chapter falls on the reader's pages.
    pub fn pagination(&self) -> Pagination {
        self.pagination.get()
    }

    /// Whether the chapter list is open.
    pub fn contents_open(&self) -> bool {
        self.contents.get()
    }

    /// The chapter list's scroll view.
    pub fn contents_scroll(&self) -> ElementRef {
        self.contents_scroll
    }

    /// How the open comic is shown and where the reader is in it.
    pub fn comic(&self) -> Comic {
        self.comic.get().at_scroll(self.strip_page.get())
    }

    /// The open comic, for an event listener: reading it subscribes nothing.
    pub fn comic_untracked(&self) -> Comic {
        self.comic.get_untracked().at_scroll(self.strip_page.get())
    }

    /// The decoded pages of the current comic view.
    pub fn comic_view(&self) -> Option<ComicPages> {
        self.comic_view.get()
    }

    /// The page sizes of the open comic chapter, for the strip.
    pub fn strip_sizes(&self) -> Option<Sizes> {
        self.strip_sizes.get()
    }

    /// Counts changes to the strip's decoded pages.
    pub fn comic_epoch(&self) -> u64 {
        self.comic_epoch.get()
    }

    /// The strip's scroll view.
    pub fn strip_scroll(&self) -> ElementRef {
        self.strip_scroll
    }

    /// What the library's search field holds.
    pub fn search(&self) -> String {
        self.search.get()
    }

    /// Whether the compact window's search field is in front.
    pub fn search_open(&self) -> bool {
        self.search_open.get()
    }

    /// The library's search field.
    pub fn search_field(&self) -> ElementRef {
        self.search_field
    }

    /// The order the shelf is in.
    pub fn sort(&self) -> Sort {
        self.sort.get()
    }

    /// Whether the sort menu is open.
    pub fn sort_menu_open(&self) -> bool {
        self.sort_open.get()
    }

    /// Which books the shelf shows.
    pub fn filter(&self) -> ShelfFilter {
        self.filter.get()
    }

    /// The language the app speaks.
    pub fn language(&self) -> Language {
        self.language.get()
    }

    /// The light the app is drawn in.
    pub fn appearance(&self) -> AppearanceMode {
        self.appearance.get()
    }

    /// How the library is shown.
    pub fn view_mode(&self) -> ViewMode {
        self.view_mode.get()
    }

    /// Whether the settings dialog is open.
    pub fn settings_open(&self) -> bool {
        self.settings_open.get()
    }

    /// The settings dialog's close button.
    pub fn settings_close(&self) -> ElementRef {
        self.settings_close
    }

    /// Whether the book-detail sheet is on screen.
    pub fn detail_open(&self) -> bool {
        self.detail_open.get()
    }

    /// The detail sheet's close button.
    pub fn detail_close(&self) -> ElementRef {
        self.detail_close
    }

    /// The detail sheet's "show on shelf" button.
    pub fn detail_shelf(&self) -> ElementRef {
        self.detail_shelf
    }

    /// The detail sheet's "continue reading" button.
    pub fn detail_continue(&self) -> ElementRef {
        self.detail_continue
    }

    /// The control that opened the detail sheet.
    pub fn detail_trigger(&self) -> ElementRef {
        self.detail_trigger
    }

    /// A message for the reader.
    pub fn notice(&self) -> Option<SharedString> {
        self.notice.get()
    }

    /// Why the remote chapter in front could not be fetched.
    pub fn chapter_notice(&self) -> Option<SharedString> {
        self.chapter_notice.get()
    }

    /// The whole-book download in progress or just finished.
    pub fn download(&self) -> Option<Download> {
        self.download.get()
    }

    /// Whether the Discover / Online Sources sheet is open.
    pub fn sources_open(&self) -> bool {
        self.sources_open.get()
    }

    /// Configured online sources (built-in OPDS presets + user-added sources).
    pub fn sources(&self) -> Vec<SourceConfig> {
        self.sources.get()
    }

    /// Currently active source id inside the Discover / Sources sheet.
    pub fn active_source_id(&self) -> String {
        self.active_source.get()
    }

    /// Currently selected source config, if any.
    pub fn active_source(&self) -> Option<SourceConfig> {
        let id = self.active_source.get();
        self.sources.get().into_iter().find(|s| s.id == id)
    }

    /// Current browsed/searched feed page inside the Sources sheet.
    pub fn source_feed(&self) -> Option<FeedPage> {
        self.source_feed.get()
    }

    /// Whether the Sources sheet can navigate back up a catalog level.
    pub fn source_can_go_back(&self) -> bool {
        self.source_history.get().len() > 1
    }

    /// Current search query inside the Sources sheet.
    pub fn source_search(&self) -> String {
        self.source_search.get()
    }

    /// Whether the active source currently exposes an in-app search box.
    pub fn source_searchable(&self) -> bool {
        self.source_searchable.get()
    }

    /// Whether a feed fetch is in flight inside the Sources sheet.
    pub fn source_loading(&self) -> bool {
        self.source_loading.get()
    }

    /// Error message from the last source request.
    pub fn source_error(&self) -> Option<SharedString> {
        self.source_error.get()
    }

    /// Optional browser login/verification URL from the last source error.
    pub fn source_login_url(&self) -> Option<String> {
        self.source_login_url.get()
    }

    /// Whether the inline "Add Source" form is visible.
    pub fn source_adding(&self) -> bool {
        self.source_adding.get()
    }

    /// Whether probing a custom source URL is currently in flight.
    pub fn source_probing(&self) -> bool {
        self.source_probing.get()
    }

    /// Current URL input in the "Add Source" form.
    pub fn source_url_input(&self) -> String {
        self.source_url_input.get()
    }

    /// Current name input in the "Add Source" form.
    pub fn source_name_input(&self) -> String {
        self.source_name_input.get()
    }

    /// Authentication mode selected in the "Add Source" form.
    pub fn source_auth_mode(&self) -> SourceAuthMode {
        self.source_auth_mode.get()
    }

    /// Current optional username input in the "Add Source" form.
    pub fn source_user_input(&self) -> String {
        self.source_user_input.get()
    }

    /// Current optional password input in the "Add Source" form.
    pub fn source_pass_input(&self) -> String {
        self.source_pass_input.get()
    }

    /// Current Bearer token input in the "Add Source" form.
    pub fn source_token_input(&self) -> String {
        self.source_token_input.get()
    }

    /// Current custom header name input in the "Add Source" form.
    pub fn source_header_name_input(&self) -> String {
        self.source_header_name_input.get()
    }

    /// Current custom header value input in the "Add Source" form.
    pub fn source_header_value_input(&self) -> String {
        self.source_header_value_input.get()
    }

    /// Error message from the "Add Source" form.
    pub fn source_add_error(&self) -> Option<SharedString> {
        self.source_add_error.get()
    }

    /// Optional browser login/verification URL returned while probing a new source.
    pub fn source_add_login_url(&self) -> Option<String> {
        self.source_add_login_url.get()
    }

    /// Entry id currently being downloaded or added to the shelf.
    pub fn source_busy_id(&self) -> Option<String> {
        self.source_busy_id.get()
    }
}
