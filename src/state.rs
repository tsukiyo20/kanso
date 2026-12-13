//! The app's store: the shelf, the open book and the screen in front.
//!
//! The signals are private. Screens call tracked read methods from bindings
//! and named actions for writes, so a view cannot change one field past the
//! operation that owns its invariants. Work that would block (reading a
//! file, downloading a chapter) holds the store and writes through the same
//! actions; the rules are in `docs/engineering-standards.md`.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use kanso_ai::{
    AiConfig, AiProviderPreset, ComicBubble, GlossaryEntry, TranslationDisplayMode,
    deserialize_comic_bubbles, serialize_comic_bubbles,
};
use kanso_core::{
    Annotation, Book, BookFormat, BookId, BookSource, Bookmark, HighlightTone, Library, Position,
    ReadingProgress, Sort, export_notes_markdown, now_ms,
};
use kanso_formats::{Chapter, ChapterBody, CoverImage, ImagePage, ImportedBook, image_dimensions};
use kanso_sources::{
    CatalogEntry, EntryKind, FeedPage, RemoteBookDetail, RemoteChapterRef, SourceAuth,
    SourceConfig, builtin_presets, extension_for_media, user_source_id,
};
use kanso_store::{
    AiTranslation, CachedCatalog, CachedChapter, CachedImage, ChapterEntry, CoverCache, ImageCache,
    ImageFile, Store,
};
use kanso_sync::{
    DiscoveredPeer, LanSyncNode, PairedPeer, PairingTtl, default_icloud_dir, deserialize_peers,
    generate_secret, serialize_peers, sync_folder,
};
use nsh_core::file_dialog::{FileFilter, OpenDialog};
use nsh_core::prelude::*;
use nsh_core::{Affinity, TextGeometry, TextPosition, WheelDelta};

use crate::comic::{Comic, ComicMode, ComicPages, Drag, Page, PageCache, Sizes};
use crate::gestures::PageTurns;
use crate::pagination::Pagination;
use crate::preferences::{
    AppearanceMode, FONT_SIZE_DEFAULT, FONT_SIZE_MAX, FONT_SIZE_MIN, FONT_SIZE_STEP, Language,
    LayoutProfile, LineSpacing, ReaderPaper, ViewMode, parse_font_size,
};
use crate::script::Script;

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

fn read_art(chapters: &[OpenedChapter], through: usize) -> Vec<String> {
    chapters
        .iter()
        .take(through)
        .flat_map(|c| c.epub_images.iter().cloned())
        .collect()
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
}

impl From<Chapter> for OpenedChapter {
    fn from(chapter: Chapter) -> Self {
        Self {
            title: chapter.title,
            body: Some(chapter.body),
            url: None,
            images: Vec::new(),
            epub_images: chapter.illustrations,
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
    /// The language the app speaks.
    language: Signal<Language>,
    /// The light the app is drawn in.
    appearance: Signal<AppearanceMode>,
    /// How the library is shown: a cover catalogue or a physical shelf.
    finish: Signal<crate::preferences::ShelfFinish>,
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
    #[cfg(target_os = "macos")]
    speech_stop: Rc<RefCell<Option<Rc<std::sync::mpsc::Sender<()>>>>>,
    #[cfg(target_os = "macos")]
    speaking: Signal<bool>,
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
        let finish = store
            .as_ref()
            .and_then(|s| s.setting("shelf_finish").ok().flatten())
            .as_deref()
            .map(crate::preferences::ShelfFinish::from_key)
            .unwrap_or_default();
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
            language: signal(language),
            appearance: signal(appearance),
            finish: signal(finish),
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
            lan_node: Rc::new(RefCell::new(None)),
            covers,
            images,
            ai_config: signal(ai_config),
            ai_panel_open: signal(false),
            ai_settings_open: signal(false),
            ai_settings_close: element_ref(),
            ai_probing: signal(false),
            ai_models: signal(Vec::new()),
            #[cfg(target_os = "macos")]
            speech_stop: Rc::new(RefCell::new(None)),
            #[cfg(target_os = "macos")]
            speaking: signal(false),
            ai_busy: signal(false),
            ai_error: signal(None),
            translation_mode: signal(TranslationDisplayMode::Off),
            translated_chapter: signal(None),
            comic_bubbles: signal(HashMap::new()),
            editing_bubble: signal(None),
            comic_peek_original: signal(false),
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
        state
    }

    // ── Multi-device incremental sync (iCloud Drive + LAN P2P) ───────────

    /// Whether the multi-device sync modal is open.
    pub fn sync_open(&self) -> bool {
        self.sync_open.get()
    }

    /// Close button ref of the multi-device sync modal.
    pub fn sync_close(&self) -> ElementRef {
        self.sync_close
    }

    /// Opens the top-level Multi-Device Sync modal.
    pub fn open_sync(&self) {
        self.sort_open.set(false);
        self.settings_open.set(false);
        self.sources_open.set(false);
        self.sync_open.set(true);
        let state = self.clone();
        set_timeout(Duration::from_millis(16), move || state.sync_close.focus());
    }

    /// Closes the Multi-Device Sync modal.
    pub fn close_sync(&self) {
        self.sync_open.set(false);
    }

    /// Whether any sync channel (iCloud or LAN) is currently active.
    pub fn sync_any_active(&self) -> bool {
        self.sync_icloud_enabled.get() || self.sync_lan_enabled.get()
    }

    /// This device's stable sync identifier.
    pub fn sync_device_id(&self) -> String {
        self.sync_device_id.clone()
    }

    /// This device's display name for sync peers.
    pub fn sync_device_name(&self) -> String {
        self.sync_device_name.clone()
    }

    /// Whether iCloud Drive / folder incremental sync is enabled.
    pub fn sync_icloud_enabled(&self) -> bool {
        self.sync_icloud_enabled.get()
    }

    /// Configured iCloud Drive or shared folder sync path.
    pub fn sync_folder_path(&self) -> String {
        self.sync_folder_path.get()
    }

    /// Whether decentralized LAN pairing & auto-sync is enabled.
    pub fn sync_lan_enabled(&self) -> bool {
        self.sync_lan_enabled.get()
    }

    /// Running LAN server address (`ip:port`), when enabled.
    pub fn sync_lan_addr(&self) -> String {
        self.sync_lan_addr.get()
    }

    /// Current 6-digit pairing PIN for incoming LAN pairing requests.
    pub fn sync_lan_pin(&self) -> String {
        self.sync_lan_pin.get()
    }

    /// Selected pairing expiration preset.
    pub fn sync_lan_ttl(&self) -> PairingTtl {
        self.sync_lan_ttl.get()
    }

    /// Persisted paired LAN peers.
    pub fn sync_lan_peers(&self) -> Vec<PairedPeer> {
        self.sync_lan_peers.get()
    }

    /// Currently discovered online Kanso peers on the LAN.
    pub fn sync_lan_discovered(&self) -> Vec<DiscoveredPeer> {
        self.sync_lan_discovered.get()
    }

    /// Target LAN peer address in the pairing form.
    pub fn sync_pair_addr(&self) -> String {
        self.sync_pair_addr.get()
    }

    /// Updates target LAN peer address in the pairing form.
    pub fn set_sync_pair_addr(&self, value: &str) {
        self.sync_pair_addr.set(value.to_owned());
    }

    /// Target 6-digit PIN in the pairing form.
    pub fn sync_pair_pin(&self) -> String {
        self.sync_pair_pin.get()
    }

    /// Updates target 6-digit PIN in the pairing form.
    pub fn set_sync_pair_pin(&self, value: &str) {
        self.sync_pair_pin.set(value.to_owned());
    }

    /// Last sync or pairing status message.
    pub fn sync_status(&self) -> Option<SharedString> {
        self.sync_status.get()
    }

    /// Starts enabled background sync channels on app launch.
    fn init_sync_services(&self) {
        if self.sync_lan_enabled.get_untracked() {
            self.start_lan_node();
        }
        if self.sync_icloud_enabled.get_untracked() {
            let state = self.clone();
            set_timeout(Duration::from_millis(1200), move || {
                state.sync_icloud_now();
            });
        }
    }

    /// Toggles iCloud Drive / folder incremental sync.
    pub fn toggle_sync_icloud(&self) {
        let next = !self.sync_icloud_enabled.get_untracked();
        self.sync_icloud_enabled.set(next);
        self.save_setting("sync_icloud_enabled", if next { "1" } else { "0" });
        if next {
            if self.sync_folder_path.get_untracked().is_empty()
                && let Some(dir) = default_icloud_dir()
            {
                let path = dir.to_string_lossy().into_owned();
                self.sync_folder_path.set(path.clone());
                self.save_setting("sync_folder_path", &path);
            }
            self.sync_icloud_now();
        }
    }

    /// Lets the user pick an iCloud Drive or custom folder for incremental sync.
    pub fn pick_sync_folder(&self) {
        let picked = pick_paths(OpenDialog::folders().button_label("Select"));
        let state = self.clone();
        Owner::detached().run(move || {
            spawn(async move {
                if let Ok(Some(paths)) = picked.await
                    && let Some(dir) = paths.into_iter().next()
                {
                    let path = dir.to_string_lossy().into_owned();
                    state.sync_folder_path.set(path.clone());
                    state.save_setting("sync_folder_path", &path);
                    state.sync_icloud_enabled.set(true);
                    state.save_setting("sync_icloud_enabled", "1");
                    state.sync_icloud_now();
                }
            });
        });
    }

    /// Runs one iCloud Drive / folder incremental sync off the UI thread.
    pub fn sync_icloud_now(&self) {
        let Some(store) = self.store.clone() else {
            return;
        };
        let folder = self.sync_folder_path.get_untracked();
        if folder.trim().is_empty() {
            self.sync_status.set(Some(t!("sync.no_folder").into()));
            return;
        }
        let path = PathBuf::from(folder);
        let device_id = self.sync_device_id.clone();
        let device_name = self.sync_device_name.clone();
        let state = self.clone();
        Owner::detached().run(move || {
            spawn(async move {
                let res =
                    blocking(move || sync_folder(&store, &path, &device_id, &device_name)).await;
                match res {
                    Ok(Ok(report)) => {
                        state.reload_library_from_store();
                        state.sync_status.set(Some(
                            t!("sync.done", count = report.total_changes())
                                .to_string()
                                .into(),
                        ));
                    }
                    Ok(Err(error)) => {
                        state.sync_status.set(Some(error.to_string().into()));
                    }
                    Err(error) => {
                        state.sync_status.set(Some(error.to_string().into()));
                    }
                }
            });
        });
    }

    /// Toggles decentralized LAN pairing & auto-sync.
    pub fn toggle_sync_lan(&self) {
        let next = !self.sync_lan_enabled.get_untracked();
        self.sync_lan_enabled.set(next);
        self.save_setting("sync_lan_enabled", if next { "1" } else { "0" });
        if next {
            self.start_lan_node();
        } else {
            *self.lan_node.borrow_mut() = None;
            self.sync_lan_addr.set(String::new());
            self.sync_lan_pin.set(String::new());
            self.sync_lan_discovered.set(Vec::new());
        }
    }

    /// Starts the local LAN sync server and periodic auto-sync tick.
    fn start_lan_node(&self) {
        if self.lan_node.borrow().is_some() {
            return;
        }
        let Some(store) = self.store.clone() else {
            return;
        };
        let peers = self.sync_lan_peers.get_untracked();
        match LanSyncNode::start(
            store,
            self.sync_device_id.clone(),
            self.sync_device_name.clone(),
            peers,
            "0.0.0.0:0",
            true,
        ) {
            Ok(node) => {
                let node = Arc::new(node);
                self.sync_lan_addr.set(node.display_addr());
                self.sync_lan_pin.set(node.pairing_pin());
                *self.lan_node.borrow_mut() = Some(node);
                self.schedule_lan_tick();
            }
            Err(error) => {
                self.sync_status.set(Some(error.to_string().into()));
                self.sync_lan_enabled.set(false);
                self.save_setting("sync_lan_enabled", "0");
            }
        }
    }

    /// Periodically refreshes discovered LAN peers and auto-syncs with every
    /// online, active (non-expired, non-revoked) paired peer.
    fn schedule_lan_tick(&self) {
        let state = self.clone();
        set_timeout(Duration::from_secs(12), move || {
            let Some(node) = state.lan_node.borrow().clone() else {
                return;
            };
            state.sync_lan_discovered.set(node.discovered_peers());
            state.sync_lan_pin.set(node.pairing_pin());
            let peers_before = node.peers();
            state.persist_lan_peers(&peers_before);

            let bg_state = state.clone();
            Owner::detached().run(move || {
                spawn(async move {
                    let sync_node = Arc::clone(&node);
                    let res = blocking(move || {
                        let report = sync_node.auto_sync_online_peers();
                        (report, sync_node.peers())
                    })
                    .await;
                    if let Ok((report, updated_peers)) = res {
                        bg_state.persist_lan_peers(&updated_peers);
                        if report.total_changes() > 0 {
                            bg_state.reload_library_from_store();
                            bg_state.sync_status.set(Some(
                                t!("sync.auto_done", count = report.total_changes())
                                    .to_string()
                                    .into(),
                            ));
                        }
                    }
                    if bg_state.sync_lan_enabled.get_untracked() {
                        bg_state.schedule_lan_tick();
                    }
                });
            });
        });
    }

    /// Updates the pairing TTL preset (7 days / 30 days / Never).
    pub fn set_sync_lan_ttl(&self, ttl: PairingTtl) {
        self.sync_lan_ttl.set(ttl);
        if let Some(node) = self.lan_node.borrow().as_ref() {
            node.set_pairing_ttl(ttl);
        }
    }

    /// Rotates the incoming 6-digit pairing PIN.
    pub fn rotate_sync_pin(&self) {
        if let Some(node) = self.lan_node.borrow().as_ref() {
            self.sync_lan_pin.set(node.rotate_pin());
        }
    }

    /// Selects a discovered LAN peer into the pairing address field.
    pub fn pick_discovered_peer(&self, addr: &str) {
        self.sync_pair_addr.set(addr.to_owned());
    }

    /// Pairs with the remote device specified by `sync_pair_addr` and `sync_pair_pin`.
    pub fn submit_lan_pair(&self) {
        let Some(node) = self.lan_node.borrow().clone() else {
            self.sync_status.set(Some(t!("sync.lan_off").into()));
            return;
        };
        let addr = self.sync_pair_addr.get_untracked().trim().to_owned();
        let pin = self.sync_pair_pin.get_untracked().trim().to_owned();
        if addr.is_empty() || pin.is_empty() {
            self.sync_status.set(Some(t!("sync.pair_missing").into()));
            return;
        }
        let ttl = self.sync_lan_ttl.get_untracked();
        let state = self.clone();
        Owner::detached().run(move || {
            spawn(async move {
                let res = blocking(move || {
                    let peer = node.pair_with(&addr, &pin, ttl)?;
                    let report = node.sync_with_peer(&peer.device_id, Some(&addr)).ok();
                    Ok::<_, kanso_core::Error>((peer, node.peers(), report))
                })
                .await;
                match res {
                    Ok(Ok((peer, peers, report))) => {
                        state.persist_lan_peers(&peers);
                        state.sync_pair_pin.set(String::new());
                        state.reload_library_from_store();
                        let changes = report.map_or(0, |r| r.total_changes());
                        state.sync_status.set(Some(
                            t!("sync.paired_ok", name = peer.device_name, count = changes)
                                .to_string()
                                .into(),
                        ));
                    }
                    Ok(Err(error)) => {
                        state.sync_status.set(Some(error.to_string().into()));
                    }
                    Err(error) => {
                        state.sync_status.set(Some(error.to_string().into()));
                    }
                }
            });
        });
    }

    /// Manually triggers bidirectional incremental sync with one paired LAN peer.
    pub fn sync_lan_peer_now(&self, peer_device_id: String) {
        let Some(node) = self.lan_node.borrow().clone() else {
            return;
        };
        let state = self.clone();
        Owner::detached().run(move || {
            spawn(async move {
                let res = blocking(move || {
                    let report = node.sync_with_peer(&peer_device_id, None)?;
                    Ok::<_, kanso_core::Error>((report, node.peers()))
                })
                .await;
                match res {
                    Ok(Ok((report, peers))) => {
                        state.persist_lan_peers(&peers);
                        state.reload_library_from_store();
                        state.sync_status.set(Some(
                            t!("sync.done", count = report.total_changes())
                                .to_string()
                                .into(),
                        ));
                    }
                    Ok(Err(error)) => {
                        state.sync_status.set(Some(error.to_string().into()));
                    }
                    Err(error) => {
                        state.sync_status.set(Some(error.to_string().into()));
                    }
                }
            });
        });
    }

    /// Revokes (unpairs) a paired LAN peer immediately.
    pub fn unpair_lan_peer(&self, peer_device_id: &str) {
        let updated = if let Some(node) = self.lan_node.borrow().as_ref() {
            node.unpair(peer_device_id)
        } else {
            let mut peers = self.sync_lan_peers.get_untracked();
            if let Some(p) = peers.iter_mut().find(|p| p.device_id == peer_device_id) {
                p.revoked = true;
            }
            peers
        };
        self.persist_lan_peers(&updated);
        self.sync_status.set(Some(t!("sync.unpaired").into()));
    }

    /// Removes a revoked or expired peer entry from the list.
    pub fn forget_lan_peer(&self, peer_device_id: &str) {
        let updated = if let Some(node) = self.lan_node.borrow().as_ref() {
            node.forget_peer(peer_device_id)
        } else {
            let mut peers = self.sync_lan_peers.get_untracked();
            peers.retain(|p| p.device_id != peer_device_id);
            peers
        };
        self.persist_lan_peers(&updated);
    }

    fn save_setting(&self, key: &str, value: &str) {
        if let Some(store) = self.store.as_ref()
            && let Err(error) = store.set_setting(key, value)
        {
            log::warn!("setting {key}: {error}");
        }
    }

    fn persist_lan_peers(&self, peers: &[PairedPeer]) {
        self.sync_lan_peers.set(peers.to_vec());
        if let Some(json) = serialize_peers(peers) {
            self.save_setting("sync_lan_peers", &json);
        }
    }

    fn reload_library_from_store(&self) {
        if let Some(store) = self.store.as_ref()
            && let Ok(library) = store.load()
        {
            self.library.set(library);
            if let Some(opened) = self.opened.get_untracked() {
                self.load_book_notes(&opened.book.id);
            }
        }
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

    pub fn finish(&self) -> crate::preferences::ShelfFinish {
        self.finish.get()
    }
    pub fn cycle_finish(&self) {
        let next = self.finish.get_untracked().next();
        self.remember("shelf_finish", next.key());
        self.finish.set(next);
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

    // -----------------------------------------------------------------------
    // Store actions
    //
    // A view calls one of these; it never writes a field. Each action owns its
    // invariants (for example, a new filter resets the selection).

    /// Shows only `filter`'s books, at the first one.
    pub fn set_filter(&self, filter: ShelfFilter) {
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
    fn visible_from(
        &self,
        library: &Library,
        query: &str,
        filter: ShelfFilter,
        sort: Sort,
        mode: ViewMode,
    ) -> Vec<Book> {
        let exact_series = !query.trim().is_empty()
            && library
                .books()
                .any(|b| b.series.as_deref() == Some(query.trim()));
        let mut books: Vec<_> = library
            .sorted(if exact_series { Sort::Title } else { sort })
            .into_iter()
            .filter(|book| {
                (if exact_series {
                    book.series.as_deref() == Some(query.trim())
                } else {
                    matches(book, query)
                }) && visible_in(filter, book)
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

    fn save_layout(&self) {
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

    fn stop_speech(&self) {
        #[cfg(target_os = "macos")]
        if let Some(stop) = self.speech_stop.borrow_mut().take() {
            let _ = stop.send(());
            self.speaking.set(false);
        }
    }

    #[cfg(target_os = "macos")]
    pub fn speaking(&self) -> bool {
        self.speaking.get()
    }

    #[cfg(target_os = "macos")]
    pub fn toggle_speech(&self) {
        if self.speaking.get_untracked() {
            self.stop_speech();
            return;
        }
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
        let text = slice_utf16(
            &displayed,
            page.start(),
            page.next_start().unwrap_or(u32::MAX),
        );
        if text.trim().is_empty() {
            return;
        }
        self.close_typography();
        let (tx, rx) = std::sync::mpsc::channel();
        let tx = Rc::new(tx);
        *self.speech_stop.borrow_mut() = Some(tx.clone());
        self.speaking.set(true);
        let state = self.clone();
        Owner::detached().run(move || {
            spawn(async move {
                let result = blocking(move || crate::speech::read_page(text, rx)).await;
                if state
                    .speech_stop
                    .borrow()
                    .as_ref()
                    .is_some_and(|active| Rc::ptr_eq(active, &tx))
                {
                    state.stop_speech();
                    if !matches!(result, Ok(Ok(()))) {
                        state.flash_notice(t!("reader.speech_error").into());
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

    fn refresh_script(&self) {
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

    fn restore_layout(&self, id: &BookId) {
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
    fn remember(&self, key: &str, value: &str) {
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

    fn record_activity(&self, finished: bool) {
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
    fn next_open_token(&self) -> u64 {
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

    fn open_at_place(&self, id: BookId, place: Option<ReadingProgress>) {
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
                for path in paths {
                    let label = path.display().to_string();
                    match blocking(move || kanso_formats::import(&path)).await {
                        Ok(Ok(mut imported)) => {
                            if let Some(cover) = imported.cover.as_ref() {
                                imported.book.cover = state.store_cover(&imported.book.id, cover);
                            }
                            let mut library = state.library.get_untracked();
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
                        }
                        Ok(Err(error)) => state.notice.set(Some(
                            t!("notice.import_one", name = label, error = error)
                                .to_string()
                                .into(),
                        )),
                        Err(error) => state.notice.set(Some(
                            t!("notice.import_one", name = label, error = error)
                                .to_string()
                                .into(),
                        )),
                    }
                }
            });
        });
    }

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

    fn build_source_auth(&self) -> SourceAuth {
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

    fn persist_custom_sources(&self, list: &[SourceConfig]) {
        let custom: Vec<&SourceConfig> = list.iter().filter(|s| !s.builtin).collect();
        if let Some(json) = kanso_sources::serialize_configs(&custom) {
            self.remember("sources_v1", &json);
        }
    }

    fn next_source_token(&self) -> u64 {
        let next = self.source_token.get().wrapping_add(1);
        self.source_token.set(next);
        next
    }

    fn source_by_id(&self, id: &str) -> Option<SourceConfig> {
        self.sources
            .get_untracked()
            .into_iter()
            .find(|source| source.id == id)
    }

    fn load_source_root(&self, id: &str) {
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

    fn fetch_source_page(&self, source: SourceConfig, page_url: Option<String>) {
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
    fn provider_connection(&self, provider: &str) -> Option<(String, Option<(String, String)>)> {
        if provider.is_empty() {
            return None;
        }
        self.source_by_id(provider)
            .map(|source| (source.url.clone(), source.auth_header()))
    }

    /// Opens a remote book from its cached catalog, or fetches one when its
    /// configured external source is available.
    fn open_remote(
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
    fn show_remote(&self, book: Book, chapters: Vec<RemoteChapterRef>, chapter: usize) {
        self.chapter_notice.set(None);
        self.remote_inflight.borrow_mut().clear();
        self.opened
            .set(Some(Opened::remote(book, chapters, chapter)));
        self.screen.set(Screen::Reader);
        self.ensure_chapter();
    }

    /// A remote book's catalog from the database, when it has one.
    fn cached_catalog(&self, id: &BookId) -> Option<CachedCatalog> {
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
    fn cache_remote_catalog(&self, id: &BookId, remote: &RemoteBookDetail) {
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
    fn cached_chapter(&self, id: &BookId, url: &str) -> Option<String> {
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
    fn cached_images(&self, id: &BookId, chapter_url: &str) -> Vec<CachedImage> {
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
    fn fill_images(&self, book: &BookId, url: &str, images: Vec<RemoteImage>) {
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
    fn fill_image(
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
    fn ensure_images(&self, book: &BookId, chapter_url: &str, images: &[RemoteImage]) {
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
    fn fill_chapter(&self, book: &BookId, index: usize, url: &str, text: String) {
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
    fn check_updates_if_stale(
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
    fn refresh_catalog(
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
    fn update_catalog(&self, id: &BookId, remote: &RemoteBookDetail, token: u64) {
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
    fn load_book_notes(&self, book_id: &BookId) {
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
    fn current_page_bookmark(&self) -> Option<Bookmark> {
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
    fn current_page_snippet(&self, max_chars: usize) -> String {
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
    fn flash_notice(&self, message: SharedString) {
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
    fn clear_notice(&self) {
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

    fn chapter_slice_utf16(&self, chapter_idx: usize, start: u32, end: u32) -> String {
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

    fn current_comic_total(&self) -> usize {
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

    fn load_art(&self, entries: Rc<Vec<(PathBuf, String)>>, index: usize) {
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
    fn reader_has_keyboard(&self) -> bool {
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
    fn shelf_has_keyboard(&self) -> bool {
        self.search_focused.get_untracked()
            || self.journal.get_untracked()
            || self.detail_open.get_untracked()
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
            self.load_comic_pages(path.clone(), entries(range), total, token, true);
            if let Some(next) = sizes.spread(comic.page, 1) {
                self.load_comic_pages(path, entries(next), total, token, false);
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
                self.comic.update(|comic| comic.page = page);
                if comic.mode == ComicMode::Strip {
                    // The strip is already laid out: move it rather than
                    // show another view of the same pages.
                    self.scroll_strip_to(page);
                    self.strip_page.set(page);
                } else {
                    self.show_comic();
                }
                self.load_cached_comic_bubbles(page);
                self.remember_here();
            }
            None => self.turn(delta.signum()),
        }
    }

    /// Scrolls the strip so `page` is at its top.
    fn scroll_strip_to(&self, page: usize) {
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

    pub fn toggle_ink(&self) {
        let current = self.comic_untracked();
        self.comic.update(|c| {
            c.ink = !current.ink;
            c.page = current.page;
        });
        self.comic_cache.borrow_mut().clear();
        self.clear_comic();
        self.show_comic();
    }

    pub fn toggle_crop(&self) {
        self.comic.update(|comic| comic.crop = !comic.crop);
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
    fn prepare_strip(&self, path: PathBuf, pages: &[ImagePage]) {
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
                state.strip_sizes.set(Some(Sizes::new(list)));
                if state.comic.get_untracked().mode == ComicMode::Spread {
                    state.show_comic();
                }
            });
        });
    }

    /// Decodes the strip's visible pages that are not here yet.
    fn load_strip_pages(&self, path: PathBuf, wanted: Vec<(usize, String)>) {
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
                            if ink {
                                crate::comic::enhance_ink(&mut decoded.pixels);
                            }
                            (decoded, margins)
                        })
                    })
                    .await;
                    if tokens.get() != token {
                        return;
                    }
                    inflight.borrow_mut().remove(&entry);
                    match decoded {
                        Ok(Ok((decoded, margins))) => {
                            let page = Page {
                                margins,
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
    fn keep_strip_page(&self, page: Page) {
        let mut map = self.strip_pages.borrow_mut();
        if map.get(&page.index).is_none() {
            map.insert(page.index, page);
            drop(map);
            self.comic_epoch.update(|count| *count += 1);
        }
    }

    /// Decodes `wanted` (page indices and entries) and shows them when the
    /// page comes; `apply` is false for a prefetch.
    fn load_comic_pages(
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
                            if ink {
                                crate::comic::enhance_ink(&mut decoded.pixels);
                            }
                            (decoded, margins)
                        })
                    })
                    .await;
                    if tokens.get() != token {
                        return;
                    }
                    inflight.borrow_mut().remove(&entry);
                    match decoded {
                        Ok(Ok((decoded, margins))) => {
                            let page = Page {
                                margins,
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
                    view.set(Some(ComicPages::new(ready, total)));
                }
            });
        });
    }

    /// Drops the comic's decoded view and layout, for another chapter or
    /// another mode.
    fn clear_comic(&self) {
        self.editing_bubble.set(None);
        self.comic_view.set(None);
        self.strip_sizes.set(None);
        self.strip_pages.borrow_mut().clear();
        self.strip_page.set(0);
        self.strip_jumped.set(false);
        self.comic_inflight.borrow_mut().clear();
        self.next_comic_token();
        self.comic_epoch.update(|count| *count += 1);
    }

    /// The next comic view's token: pages decoded for an older one are
    /// dropped when they arrive.
    fn next_comic_token(&self) -> u64 {
        let token = self.comic_token.get() + 1;
        self.comic_inflight.borrow_mut().clear();
        self.comic_token.set(token);
        token
    }

    /// Records where the reader is in the open book and saves the shelf.
    fn remember_here(&self) {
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
    fn store_cover(&self, id: &BookId, cover: &CoverImage) -> Option<std::path::PathBuf> {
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
    fn save_book(&self, book: &Book) {
        let Some(store) = &self.store else {
            return;
        };
        if let Err(error) = store.upsert_book(book) {
            log::warn!("library: {error}");
        }
    }

    /// Saves the reader's place in a book, when there is a database.
    fn save_progress(&self, id: &BookId, progress: ReadingProgress) {
        let Some(store) = &self.store else {
            return;
        };
        if let Err(error) = store.set_progress(id, progress) {
            log::warn!("library: {error}");
        }
    }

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

    fn persist_ai_config(&self, config: &AiConfig) {
        if let Some(json) = config.to_json() {
            self.remember("ai_config_v1", &json);
        }
    }

    fn change_ai_connection(&self, config: AiConfig) {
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
    fn showing_translation(&self) -> bool {
        self.translation_mode() != TranslationDisplayMode::Off
            && self.translated_chapter().is_some()
    }

    fn require_original(&self) -> bool {
        if self.showing_translation() {
            self.flash_notice(t!("ai.require_original").into());
            return false;
        }
        true
    }

    fn reset_text_coordinates(&self, offset: u32) {
        self.stop_speech();
        self.clear_text_selection();
        self.active_note_preview.set(None);
        *self.text_geometry.borrow_mut() = None;
        self.pagination.update(|p| p.open_at(offset));
        self.text_layout_epoch
            .update(|epoch| *epoch = epoch.wrapping_add(1));
    }

    fn show_translation(&self, text: String) {
        self.translated_chapter.set(Some(text));
        if self.translation_mode.get_untracked() == TranslationDisplayMode::Off {
            self.translation_mode.set(TranslationDisplayMode::Bilingual);
        }
        self.reset_text_coordinates(0);
    }

    fn original_anchor(&self) -> u32 {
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
    fn load_book_ai_state(&self, book_id: &BookId) {
        self.ai_token.set(self.ai_token.get().wrapping_add(1));
        self.ai_busy.set(false);
        self.ai_error.set(None);
        self.ai_recap_open.set(false);
        self.ai_recap_text.set(None);
        self.translated_chapter.set(None);
        self.comic_bubbles.set(HashMap::new());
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
    fn refresh_chapter_ai_cache(&self) {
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

    fn load_cached_comic_bubbles(&self, page: usize) {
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
    fn require_ai_model(&self, model: &str, label: String) -> bool {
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
                    }
                    Err(error) => {
                        state.ai_error.set(Some(error.into()));
                    }
                }
            });
        });
    }

    fn translation_terms(&self, id: &BookId) -> Vec<GlossaryEntry> {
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

    fn run_reading_aid(&self, study: bool, title: String, read_so_far: String) {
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
}

/// How many decoded strip pages are kept, and how many bytes.
const STRIP_KEEP: usize = 12;
const STRIP_BYTES: usize = 96 * 1024 * 1024;

/// Drops the strip pages furthest from the reader until the rest fit the
/// budget: a long strip would otherwise hold a chapter of pixels.
fn prune_strip(map: &mut BTreeMap<usize, Page>, at: usize) {
    loop {
        let bytes: usize = map.values().map(|page| page.pixels.len()).sum();
        if map.len() <= 1 || (map.len() <= STRIP_KEEP && bytes <= STRIP_BYTES) {
            break;
        }
        let Some(far) = map.keys().max_by_key(|index| index.abs_diff(at)).copied() else {
            break;
        };
        map.remove(&far);
    }
}

/// The (index, entry) pairs a comic view shows.
fn comic_pages(comic: &Comic, pages: &[ImagePage], total: usize) -> Vec<(usize, String)> {
    comic
        .visible(total)
        .into_iter()
        .filter_map(|index| pages.get(index).map(|page| (index, page.entry.clone())))
        .collect()
}

/// Merges a fetched catalog into an open book: loaded bodies follow their
/// URLs, and the reader stays at the chapter they were on when it is still
/// there.
fn merge_catalog(opened: &Opened, chapters: &[RemoteChapterRef]) -> (Vec<OpenedChapter>, usize) {
    let bodies: std::collections::HashMap<String, ChapterBody> = opened
        .chapters
        .iter()
        .filter_map(|chapter| chapter.url.clone().zip(chapter.body.clone()))
        .collect();
    let images: std::collections::HashMap<String, Vec<RemoteImage>> = opened
        .chapters
        .iter()
        .filter_map(|chapter| chapter.url.clone().map(|url| (url, chapter.images.clone())))
        .collect();
    let current = opened.current().and_then(|chapter| chapter.url.clone());
    let chapters: Vec<OpenedChapter> = chapters
        .iter()
        .map(|chapter| OpenedChapter {
            title: chapter.title.clone(),
            body: bodies.get(&chapter.url).cloned(),
            url: Some(chapter.url.clone()),
            images: images.get(&chapter.url).cloned().unwrap_or_default(),
            epub_images: Vec::new(),
        })
        .collect();
    let chapter = current
        .and_then(|url| {
            chapters
                .iter()
                .position(|chapter| chapter.url.as_deref() == Some(url.as_str()))
        })
        .unwrap_or_else(|| opened.chapter.min(chapters.len().saturating_sub(1)));
    (chapters, chapter)
}

/// A cached catalog as the reader opens it; the text is fetched one chapter
/// at a time.
fn chapter_refs(catalog: &CachedCatalog) -> Vec<RemoteChapterRef> {
    catalog
        .chapters
        .iter()
        .map(|chapter| RemoteChapterRef {
            title: chapter.title.clone(),
            url: chapter.url.clone(),
        })
        .collect()
}

/// Turns a book title + entry id into a safe, deterministic local filename stem.
fn safe_filename(title: &str, id: &str) -> String {
    let mut slug: String = title
        .chars()
        .filter(|ch| ch.is_alphanumeric() || matches!(ch, '-' | '_' | ' '))
        .take(40)
        .collect::<String>()
        .trim()
        .replace(' ', "-");
    if slug.is_empty() {
        slug = "book".to_owned();
    }
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in id.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{slug}-{hash:08x}")
}

/// The first sentence of a chapter that reads like prose, skipping the
/// board credits and site notes that often open a cached chapter.
fn first_sentence(body: &str) -> Option<String> {
    for line in body.lines() {
        let line = line.trim();
        if line.chars().count() < 6 || line.chars().count() > 120 {
            continue;
        }
        if ["转自", "录入", "图源", "轻书架", "天使动漫", "http"]
            .iter()
            .any(|skip| line.contains(skip))
        {
            continue;
        }
        let sentence = line.trim_matches(|character: char| {
            matches!(
                character,
                '“' | '”' | '「' | '」' | '『' | '』' | '"' | '\'' | ' '
            )
        });
        if sentence.chars().count() >= 6 && sentence.ends_with(['。', '！', '？', '!', '?']) {
            return Some(sentence.to_owned());
        }
    }
    None
}

/// A catalog chapter's title cut to its citation: `序章`, `第一章`.
fn short_cite(title: &str) -> String {
    title
        .split_whitespace()
        .next()
        .unwrap_or(title)
        .trim()
        .to_owned()
}

/// Whether `book` is what the search field asks for: a title, author, or series
/// that contains the query, case aside.
fn matches(book: &Book, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    query.is_empty()
        || book.title.to_lowercase().contains(&query)
        || book
            .author
            .as_deref()
            .is_some_and(|author| author.to_lowercase().contains(&query))
        || book
            .series
            .as_deref()
            .is_some_and(|series| series.to_lowercase().contains(&query))
}

/// Keep each set together at the rank of its highest-priority volume.
fn group_volumes(books: &mut [Book]) {
    let mut ranks = HashMap::new();
    let mut order = HashMap::new();
    for (idx, b) in books.iter().enumerate() {
        let rank = b
            .series
            .as_ref()
            .map_or(idx, |s| *ranks.entry(s.clone()).or_insert(idx));
        order.insert(b.id.clone(), (rank, b.series_index.unwrap_or(u32::MAX)));
    }
    books.sort_by_key(|b| order[&b.id]);
}

/// Category membership is independent of reading progress.
fn visible_in(filter: ShelfFilter, book: &Book) -> bool {
    match filter {
        ShelfFilter::All => true,
        ShelfFilter::Novels => book.format.media() == kanso_core::MediaKind::Text,
        ShelfFilter::Comics => book.format.media() == kanso_core::MediaKind::Comic,
        ShelfFilter::Local => matches!(book.source, BookSource::Local { .. }),
        ShelfFilter::Remote => matches!(book.format, BookFormat::Web),
    }
}

/// Searches loaded text chapters for `query` (case-insensitive) and returns up
/// to 200 matches with UTF-16 offsets and short surrounding context snippets.
#[cfg(test)]
fn search_opened_chapters(chapters: &[OpenedChapter], query: &str) -> Vec<SearchHit> {
    search_scoped(chapters, query, None)
}

fn search_scoped(
    chapters: &[OpenedChapter],
    query: &str,
    limit: Option<(usize, u32)>,
) -> Vec<SearchHit> {
    const MAX_TOTAL: usize = 200;
    const MAX_PER_CHAPTER: usize = 30;
    const CONTEXT_CHARS: usize = 22;

    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return Vec::new();
    }
    let needle_chars: Vec<char> = needle.chars().collect();
    let needle_len = needle_chars.len();
    let mut hits = Vec::new();

    let count = limit.map_or(chapters.len(), |(idx, _)| {
        chapters.len().min(idx.saturating_add(1))
    });
    for i in 0..count {
        let chapter_idx = if limit.is_some() { count - 1 - i } else { i };
        let chapter = &chapters[chapter_idx];
        let Some(ChapterBody::Text(body)) = chapter.body.as_ref() else {
            continue;
        };
        let body = match limit {
            Some((idx, offset)) if idx == chapter_idx => before_offset(body, offset),
            _ => body.as_str(),
        };
        let orig_chars: Vec<char> = body.chars().collect();
        let lower_chars: Vec<char> = orig_chars
            .iter()
            .map(|ch| ch.to_lowercase().next().unwrap_or(*ch))
            .collect();
        if lower_chars.len() < needle_len {
            continue;
        }
        let mut utf16_prefix = Vec::with_capacity(orig_chars.len() + 1);
        let mut acc = 0usize;
        utf16_prefix.push(0);
        for &ch in &orig_chars {
            acc += ch.len_utf16();
            utf16_prefix.push(acc);
        }

        let mut chapter_hits = 0usize;
        let mut cursor = 0usize;
        while cursor + needle_len <= lower_chars.len() {
            let pos = if limit.is_some() {
                lower_chars.len() - needle_len - cursor
            } else {
                cursor
            };
            if lower_chars[pos..pos + needle_len] == needle_chars[..] {
                let start = pos.saturating_sub(CONTEXT_CHARS);
                let end = (pos + needle_len + CONTEXT_CHARS).min(orig_chars.len());
                let mut snippet = String::new();
                if start > 0 {
                    snippet.push('…');
                }
                for &ch in &orig_chars[start..end] {
                    if ch == '\n' || ch == '\r' {
                        snippet.push(' ');
                    } else {
                        snippet.push(ch);
                    }
                }
                if end < orig_chars.len() {
                    snippet.push('…');
                }
                hits.push(SearchHit {
                    chapter: chapter_idx,
                    chapter_title: chapter.title.clone(),
                    utf16_offset: u32::try_from(utf16_prefix[pos]).unwrap_or(u32::MAX),
                    snippet: snippet.trim().to_owned(),
                });
                chapter_hits += 1;
                if hits.len() >= MAX_TOTAL || chapter_hits >= MAX_PER_CHAPTER {
                    break;
                }
                cursor += needle_len;
            } else {
                cursor += 1;
            }
        }
        if hits.len() >= MAX_TOTAL {
            break;
        }
    }
    hits
}

fn default_device_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            if cfg!(target_os = "macos") {
                "Mac".to_owned()
            } else if cfg!(target_os = "ios") {
                "iPhone / iPad".to_owned()
            } else if cfg!(target_os = "android") {
                "Android".to_owned()
            } else if cfg!(target_os = "windows") {
                "Windows PC".to_owned()
            } else {
                "Linux".to_owned()
            }
        })
}

/// Extracts the substring spanning UTF-16 offsets `[start, end)`.
fn slice_utf16(text: &str, start: u32, end: u32) -> String {
    if start >= end {
        return String::new();
    }
    let start = start as usize;
    let end = end as usize;
    let mut pos = 0usize;
    let mut out = String::new();
    for ch in text.chars() {
        let len = ch.len_utf16();
        let next = pos + len;
        if next > start && pos < end {
            out.push(ch);
        }
        pos = next;
        if pos >= end {
            break;
        }
    }
    out
}

/// Finds the enclosing paragraph's UTF-16 `(start, end)` around `offset`.
fn paragraph_bounds_utf16(text: &str, offset: u32) -> (u32, u32) {
    let target = offset as usize;
    let mut para_start = 0usize;
    let mut pos = 0usize;
    let mut found = false;
    for ch in text.chars() {
        let len = ch.len_utf16();
        if ch == '\n' {
            if pos >= target {
                return (
                    u32::try_from(para_start).unwrap_or(u32::MAX),
                    u32::try_from(pos).unwrap_or(u32::MAX),
                );
            }
            para_start = pos + len;
        } else if pos >= target {
            found = true;
        }
        pos += len;
    }
    if found || para_start < pos {
        (
            u32::try_from(para_start).unwrap_or(u32::MAX),
            u32::try_from(pos).unwrap_or(u32::MAX),
        )
    } else {
        (0, 0)
    }
}

fn next_text(chapters: &[OpenedChapter], current: usize) -> Option<(usize, &str)> {
    let idx = current.checked_add(1)?;
    let ChapterBody::Text(text) = chapters.get(idx)?.body.as_ref()? else {
        return None;
    };
    (!text.trim().is_empty()).then_some((idx, text.as_str()))
}

fn before_offset(body: &str, offset: u32) -> &str {
    let mut left = offset as usize;
    let end = body
        .char_indices()
        .find_map(|(i, c)| {
            if left < c.len_utf16() {
                return Some(i);
            }
            left -= c.len_utf16();
            None
        })
        .unwrap_or(body.len());
    &body[..end]
}

fn resume_preview(chapters: &[OpenedChapter], chapter: usize, position: Position) -> (f32, String) {
    let mut text = String::new();
    let part = match (
        chapters.get(chapter).and_then(|c| c.body.as_ref()),
        position,
    ) {
        (Some(ChapterBody::Images(pages)), Position::Page { index }) => {
            index as f32 / pages.len().max(1) as f32
        }
        (Some(ChapterBody::Text(body)), Position::Text { utf16_offset }) => {
            for (i, c) in chapters.iter().enumerate().take(chapter + 1).rev() {
                let Some(ChapterBody::Text(source)) = &c.body else {
                    continue;
                };
                let past = if i == chapter {
                    before_offset(source, utf16_offset as u32)
                } else {
                    source
                }
                .trim_end();
                if past.is_empty() {
                    continue;
                }
                let start = past.char_indices().rev().nth(63).map_or(0, |(i, _)| i);
                text = past[start..]
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
                if start > 0 {
                    text.insert(0, '…');
                }
                break;
            }
            utf16_offset as f32 / body.encode_utf16().count().max(1) as f32
        }
        _ => 0.,
    };
    (
        ((chapter as f32 + part) / chapters.len().max(1) as f32).clamp(0., 0.99),
        text,
    )
}

/// Collect the latest text strictly before the current page. Avoid rounding
/// a partial UTF-16 surrogate pair forward into the unread portion.
fn recent_text(
    chapters: &[OpenedChapter],
    current: usize,
    offset: u32,
    mut remaining: usize,
) -> String {
    let mut chunks = Vec::new();
    for (idx, ch) in chapters
        .iter()
        .enumerate()
        .take(current.saturating_add(1))
        .rev()
    {
        if remaining == 0 {
            break;
        }
        let Some(ChapterBody::Text(body)) = &ch.body else {
            continue;
        };
        let prefix = if idx == current {
            before_offset(body, offset)
        } else {
            body.as_str()
        };
        if prefix.trim().is_empty() {
            continue;
        }
        let start = prefix
            .char_indices()
            .rev()
            .take(remaining)
            .last()
            .map_or(0, |(i, _)| i);
        let tail = &prefix[start..];
        remaining -= tail.chars().count();
        chunks.push(format!("### {}\n{}", ch.title, tail));
    }
    chunks.reverse();
    chunks.join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use kanso_core::BookFormat;

    fn book(title: &str, author: Option<&str>) -> Book {
        let book = Book::new(
            title,
            title,
            BookFormat::Text,
            BookSource::Local {
                path: "/tmp/a.txt".into(),
            },
            0,
        );
        match author {
            Some(author) => book.with_author(author),
            None => book,
        }
    }

    #[test]
    fn a_search_matches_titles_and_authors() {
        let book = book("纸上的灯", Some("Kanso"));
        assert!(matches(&book, ""));
        assert!(matches(&book, "   "));
        assert!(matches(&book, "纸上"));
        assert!(matches(&book, "kanso"), "authors are searched case aside");
        assert!(!matches(&book, "长夜"));
    }

    #[test]
    fn shelf_keeps_recent_series_together_without_reordering_other_books() {
        let mut books = vec![
            book("2", None).with_series("Cloud", Some(2)),
            book("Z", None),
            book("1", None).with_series("Cloud", Some(1)),
            book("A", None),
        ];
        group_volumes(&mut books);
        assert_eq!(
            books.iter().map(|b| b.title.as_str()).collect::<Vec<_>>(),
            ["1", "2", "Z", "A"]
        );
    }

    #[test]
    fn the_shelf_filters_by_media_and_source() {
        use BookFormat::*;
        let mut local = book("A Local Book", None);
        assert!(visible_in(ShelfFilter::Local, &local));
        assert!(!visible_in(ShelfFilter::Remote, &local));
        for format in [Text, Epub, Web, Cbz, Cb7, Cbr, Pdf, Folder] {
            local.format = format;
            let novel = matches!(format, Text | Epub | Web);
            assert_eq!(visible_in(ShelfFilter::Novels, &local), novel);
            assert_eq!(visible_in(ShelfFilter::Comics, &local), !novel);
        }
        let remote = Book::new(
            "remote:demo:1",
            "A Web Book",
            BookFormat::Web,
            BookSource::Remote {
                provider: "demo".into(),
                remote_id: "1".into(),
                url: None,
            },
            0,
        );
        assert!(visible_in(ShelfFilter::Remote, &remote));
        assert!(!visible_in(ShelfFilter::Local, &remote));
        assert!(visible_in(ShelfFilter::Novels, &remote));
    }

    #[test]
    fn every_space_in_a_query_counts() {
        let book = book("The Long Night", Some("A. Writer"));
        assert!(matches(&book, "long "));
        assert!(!matches(&book, "long  night"), "two spaces are not one");
    }

    #[test]
    fn a_catalog_refresh_keeps_bodies_and_follows_the_chapter_by_url() {
        let book = Book::new(
            "remote:demo:1",
            "A Remote Book",
            BookFormat::Web,
            BookSource::Remote {
                provider: "demo".into(),
                remote_id: "1".into(),
                url: None,
            },
            0,
        );
        let old = Opened {
            book,
            chapters: Rc::new(vec![
                OpenedChapter {
                    title: "One".to_owned(),
                    body: Some(ChapterBody::Text("first".to_owned())),
                    url: Some("https://example.test/1.htm".to_owned()),
                    images: Vec::new(),
                    epub_images: Vec::new(),
                },
                OpenedChapter {
                    title: "Two".to_owned(),
                    body: Some(ChapterBody::Text("second".to_owned())),
                    url: Some("https://example.test/2.htm".to_owned()),
                    images: vec![RemoteImage {
                        position: 0,
                        url: "https://pic.example/2.jpg".to_owned(),
                        file: Some("/tmp/2.jpg".into()),
                        width: 100,
                        height: 200,
                    }],
                    epub_images: Vec::new(),
                },
            ]),
            chapter: 1,
        };
        let fetched = vec![
            RemoteChapterRef {
                title: "A new first".to_owned(),
                url: "https://example.test/0.htm".to_owned(),
            },
            RemoteChapterRef {
                title: "Two".to_owned(),
                url: "https://example.test/2.htm".to_owned(),
            },
        ];
        let (chapters, chapter) = merge_catalog(&old, &fetched);
        assert_eq!(chapter, 1, "the reader stays on the same URL");
        assert_eq!(chapters.len(), 2);
        assert_eq!(chapters[0].body, None);
        assert_eq!(
            chapters[1].body,
            Some(ChapterBody::Text("second".to_owned()))
        );
        assert_eq!(chapters[1].images.len(), 1);
        assert_eq!(chapters[1].images[0].url, "https://pic.example/2.jpg");
    }

    #[test]
    fn a_remote_book_opens_at_a_chapter_whose_body_is_still_coming() {
        let book = Book::new(
            "remote:demo:1",
            "A Remote Book",
            BookFormat::Web,
            BookSource::Remote {
                provider: "demo".into(),
                remote_id: "1".into(),
                url: None,
            },
            0,
        );
        let chapters = vec![
            RemoteChapterRef {
                title: "One".to_owned(),
                url: "https://example.test/1.htm".to_owned(),
            },
            RemoteChapterRef {
                title: "Two".to_owned(),
                url: "https://example.test/2.htm".to_owned(),
            },
        ];
        let opened = Opened::remote(book, chapters, 9);
        assert_eq!(opened.chapter, 1, "the chapter is clamped to the catalog");
        let chapter = opened.current().unwrap();
        assert_eq!(chapter.title, "Two");
        assert_eq!(chapter.body, None);
        assert_eq!(chapter.url.as_deref(), Some("https://example.test/2.htm"));
    }

    #[test]
    fn read_gallery_excludes_current_and_future_chapters() {
        let chapters: Vec<_> = ["past", "current", "future"]
            .into_iter()
            .map(|entry| OpenedChapter {
                title: entry.into(),
                body: None,
                url: None,
                images: vec![],
                epub_images: vec![entry.into()],
            })
            .collect();
        assert_eq!(read_art(&chapters, 1), ["past"]);
        assert!(read_art(&chapters, 0).is_empty());
    }

    #[test]
    fn prefetch_only_targets_immediate_loaded_prose() {
        let chapters: Vec<_> = ["now", "next", " ", "future"]
            .into_iter()
            .map(|body| OpenedChapter {
                title: "".into(),
                body: Some(ChapterBody::Text(body.into())),
                url: None,
                images: vec![],
                epub_images: vec![],
            })
            .collect();
        assert_eq!(next_text(&chapters, 0), Some((1, "next")));
        assert_eq!(next_text(&chapters, 1), None);
        assert_eq!(next_text(&chapters, 3), None);
    }

    #[test]
    fn history_search_clips_snippets_and_prioritizes_recent_hits() {
        let chapters: Vec<_> = ["Ada", "🌙Ada met Ada!SECRET", "Ada tomorrow"]
            .into_iter()
            .map(|body| OpenedChapter {
                title: "Past".into(),
                body: Some(ChapterBody::Text(body.into())),
                url: None,
                images: vec![],
                epub_images: vec![],
            })
            .collect();
        let hits = search_scoped(&chapters, "Ada", Some((1, 14)));
        assert_eq!(
            hits.iter()
                .map(|h| (h.chapter, h.utf16_offset))
                .collect::<Vec<_>>(),
            [(1, 10), (1, 2), (0, 0)]
        );
        assert!(hits.iter().all(|h| !h.snippet.contains("SECRET")));
        assert!(search_scoped(&chapters, "Ada", Some((0, 0))).is_empty());
    }

    #[test]
    fn resume_preview_stops_before_the_page_and_counts_utf16() {
        let ch = OpenedChapter {
            title: String::new(),
            body: Some(ChapterBody::Text("雨🌧未读完".into())),
            url: None,
            images: vec![],
            epub_images: vec![],
        };
        let chapters = [ch];
        assert_eq!(
            resume_preview(&chapters, 0, Position::Text { utf16_offset: 3 }),
            (0.5, "雨🌧".to_owned())
        );
        assert_eq!(
            resume_preview(&chapters, 0, Position::Text { utf16_offset: 0 }),
            (0., String::new())
        );
    }

    #[test]
    fn recap_respects_page_boundary_and_recent_tail() {
        let chapters: Vec<_> = ["序言过去", "雪🌙秘密", "未来"]
            .into_iter()
            .map(|text| OpenedChapter {
                title: text.chars().next().unwrap().to_string(),
                body: Some(ChapterBody::Text(text.into())),
                url: None,
                images: vec![],
                epub_images: vec![],
            })
            .collect();
        assert_eq!(recent_text(&chapters, 0, 0, 100), "");
        assert_eq!(recent_text(&chapters, 1, 0, 2), "### 序\n过去");
        assert_eq!(recent_text(&chapters, 1, 2, 1), "### 雪\n雪");
        assert_eq!(
            recent_text(&chapters, 1, 3, 4),
            "### 序\n过去\n\n### 雪\n雪🌙"
        );
    }

    #[test]
    fn in_book_search_finds_utf16_offsets_across_chapters() {
        let chapters = vec![
            OpenedChapter {
                title: "序章".into(),
                body: Some(ChapterBody::Text("雪国的列车穿过长长的隧道。".into())),
                url: None,
                images: Vec::new(),
                epub_images: Vec::new(),
            },
            OpenedChapter {
                title: "Chapter 2".into(),
                body: Some(ChapterBody::Text("Into the SNOW Country again.".into())),
                url: None,
                images: Vec::new(),
                epub_images: Vec::new(),
            },
        ];
        let hits = search_opened_chapters(&chapters, "隧道");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].chapter, 0);
        assert_eq!(hits[0].utf16_offset, 10);
        assert!(hits[0].snippet.contains("隧道"));

        let hits = search_opened_chapters(&chapters, "snow");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].chapter, 1);
        assert_eq!(hits[0].utf16_offset, 9);
    }

    #[test]
    fn utf16_slice_and_paragraph_bounds_follow_character_offsets() {
        let text = "第一段内容。\n第二段内容在这里。\n第三段。";
        let (start, end) = paragraph_bounds_utf16(text, 9);
        assert_eq!(slice_utf16(text, start, end), "第二段内容在这里。");
        assert_eq!(slice_utf16(text, 0, 3), "第一段");
    }
}
