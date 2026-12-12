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

use kanso_core::{
    Book, BookFormat, BookId, BookSource, Library, Position, ReadingProgress, Sort, now_ms,
};
use kanso_formats::{Chapter, ChapterBody, CoverImage, ImagePage, ImportedBook, image_dimensions};
use kanso_sources::{
    CatalogEntry, EntryKind, FeedPage, RemoteBookDetail, RemoteChapterRef, SourceAuth,
    SourceConfig, builtin_presets, extension_for_media, user_source_id,
};
use kanso_store::{
    CachedCatalog, CachedChapter, CachedImage, ChapterEntry, CoverCache, ImageCache, ImageFile,
    Store,
};
use nsh_core::WheelDelta;
use nsh_core::file_dialog::{FileFilter, OpenDialog};
use nsh_core::prelude::*;

use crate::comic::{Comic, ComicMode, ComicPages, Drag, Page, PageCache, Sizes};
use crate::gestures::PageTurns;
use crate::pagination::Pagination;
use crate::preferences::{
    AppearanceMode, FONT_SIZE_DEFAULT, FONT_SIZE_MAX, FONT_SIZE_MIN, FONT_SIZE_STEP, Language,
    LineSpacing, ReaderPaper, ViewMode, parse_font_size,
};

/// How old a cached remote catalog may be before opening checks it again.
const CATALOG_CHECK_MS: i64 = 6 * 60 * 60 * 1000;

/// Catalog titles and their one-based chapter numbers, kept for previews.
type CatalogEntries = Vec<(String, usize)>;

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
    /// Books the reader has started and not finished.
    Reading,
    /// Books whose last chapter the reader reached.
    Finished,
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
}

impl From<Chapter> for OpenedChapter {
    fn from(chapter: Chapter) -> Self {
        Self {
            title: chapter.title,
            body: Some(chapter.body),
            url: None,
            images: Vec::new(),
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
    /// Whether the reader's `Aa` typography popover is open.
    typography_open: Signal<bool>,
    /// Whether the reader is hiding chrome bars for distraction-free focus.
    reader_immersive: Signal<bool>,
    /// The novel reader's prose font size, in points.
    reader_font_size: Signal<f32>,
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
    view_mode: Signal<ViewMode>,
    /// Whether the settings sheet is open.
    settings_open: Signal<bool>,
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
    /// Where book covers are kept, beside the library.
    covers: Option<CoverCache>,
    /// Where illustration files are kept, beside the library.
    images: Option<ImageCache>,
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
        language.apply();
        appearance.apply();
        let state = Self {
            screen: signal(Screen::Library),
            library: signal(library),
            opened: signal(None),
            pagination: signal(Pagination::new()),
            contents: signal(false),
            typography_open: signal(false),
            reader_immersive: signal(false),
            reader_font_size: signal(reader_font_size),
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
            view_mode: signal(view_mode),
            settings_open: signal(false),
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
            covers,
            images,
        };
        // Open on the book the reader was last in, not merely the one whose
        // file was touched most recently.
        if let Some((book, _)) = state.continue_reading() {
            state.select_book(&book.id);
        }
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
        self.comic.get()
    }

    /// The open comic, for an event listener: reading it subscribes nothing.
    pub fn comic_untracked(&self) -> Comic {
        self.comic.get_untracked()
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
    ) -> Vec<Book> {
        library
            .sorted(sort)
            .into_iter()
            .filter(|book| {
                matches(book, query) && visible_in(filter, book, library.progress(&book.id))
            })
            .cloned()
            .collect()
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
            .filter(|book| self.shows(filter, book))
            .count()
    }

    /// Whether `filter` shows `book`.
    fn shows(&self, filter: ShelfFilter, book: &Book) -> bool {
        let library = self.library.get();
        visible_in(filter, book, library.progress(&book.id))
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
        let progress = ReadingProgress::text(last, 0, now_ms());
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
            self.remember("reader_font_size", &format!("{next:.0}"));
        }
    }

    /// The novel reader's line-height rhythm.
    pub fn reader_spacing(&self) -> LineSpacing {
        self.reader_spacing.get()
    }

    /// Updates and remembers the novel reader's line-height rhythm.
    pub fn set_reader_spacing(&self, spacing: LineSpacing) {
        self.reader_spacing.set(spacing);
        self.remember("reader_spacing", spacing.key());
    }

    /// The novel reader's page paper tint.
    pub fn reader_paper(&self) -> ReaderPaper {
        self.reader_paper.get()
    }

    /// Updates and remembers the novel reader's page paper tint.
    pub fn set_reader_paper(&self, paper: ReaderPaper) {
        self.reader_paper.set(paper);
        self.remember("reader_paper", paper.key());
    }

    /// A sentence from the first cached chapter of `book`, for the shelf's
    /// reading note. Books whose text is not cached have none.
    pub fn excerpt(&self, book: &Book) -> Option<Excerpt> {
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
        self.view_mode.set(mode);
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

    /// Shows the shelf.
    pub fn close(&self) {
        self.dismiss_detail();
        self.search_focused.set(false);
        self.opened.set(None);
        self.pagination.update(|pagination| pagination.clear());
        self.clear_comic();
        self.comic_cache.borrow_mut().clear();
        self.contents.set(false);
        self.typography_open.set(false);
        self.reader_immersive.set(false);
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
        self.search_focused.set(false);
        let Some(book) = self.library.get_untracked().get(&id).cloned() else {
            return;
        };
        let progress = self.library.get_untracked().progress(&id).copied();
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
        self.opened.set(None);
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
                    Ok(Ok(imported)) => {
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

    /// Asks for files and adds them to the shelf.
    pub fn import(&self) {
        let picked = pick_paths(
            OpenDialog::files()
                .multiple(true)
                .filter(FileFilter::new("Books", ["txt", "epub", "cbz"]))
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
                            let book = imported.book.clone();
                            let mut library = state.library.get_untracked();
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
        if self.contents.get_untracked() {
            return;
        }
        let Some(mut opened) = self.opened.get_untracked() else {
            return;
        };
        let last = opened.chapters.len().saturating_sub(1);
        let next = opened.chapter.saturating_add_signed(delta).min(last);
        if next == opened.chapter {
            return;
        }
        opened.chapter = next;
        self.opened.set(Some(opened));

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
                    comic.last_start(total)
                } else {
                    0
                };
                comic.open_at(page, total);
                self.comic.set(comic);
            }
            self.show_comic();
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
        self.ensure_chapter();
    }

    /// Turns `delta` pages; at a chapter's edges, turns the chapter.
    pub fn turn_page(&self, delta: isize) {
        if self.contents.get_untracked() || self.opened.get_untracked().is_none() {
            return;
        }
        if self.current_has_images() {
            return;
        }
        if self.current_is_comic() {
            self.turn_comic(delta);
            return;
        }
        let pagination = self.pagination.get_untracked();
        if pagination.is_pending() || pagination.lines().is_empty() {
            return;
        }
        let mut next = pagination;
        if next.turn(delta) {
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
    pub fn toggle_contents(&self) {
        let open = !self.contents.get_untracked();
        if open {
            self.typography_open.set(false);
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
            self.remember_here();
            return;
        }
        self.pagination.update(|pagination| pagination.restart());
        self.remember_here();
        self.ensure_chapter();
    }

    /// Whether a text field or an overlay owns the keyboard, so the shelf's
    /// arrow keys must leave it alone.
    fn shelf_has_keyboard(&self) -> bool {
        self.search_focused.get_untracked()
            || self.detail_open.get_untracked()
            || self.settings_open.get_untracked()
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
            if next.screen.get_untracked() == Screen::Library {
                if !next.shelf_has_keyboard() {
                    next.select_relative(1);
                }
            } else {
                next.turn_page(1);
            }
        });
        let next = self.clone();
        on_key_with("space", keys(), move |_| {
            if next.screen.get_untracked() == Screen::Reader {
                next.turn_page(1);
            }
        });
        let previous = self.clone();
        on_key_with("left", keys(), move |_| {
            if previous.screen.get_untracked() == Screen::Library {
                if !previous.shelf_has_keyboard() {
                    previous.select_relative(-1);
                }
            } else {
                previous.turn_page(-1);
            }
        });
        let next = self.clone();
        on_key_with("mod+right", keys(), move |_| next.turn(1));
        let previous = self.clone();
        on_key_with("mod+left", keys(), move |_| previous.turn(-1));
        let list = self.clone();
        on_key_with("escape", keys(), move |_| {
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
            if list.typography_open.get_untracked() {
                list.close_typography();
                return;
            }
            if list.reader_immersive.get_untracked() {
                list.show_reader_chrome();
                return;
            }
            list.close_contents();
            list.close_sources();
            list.close_settings();
            list.close_search();
            if !list.search.get_untracked().is_empty() {
                list.search.set(String::new());
            }
        });
        let focus = self.clone();
        on_key_with("f", keys(), move |_| {
            if focus.screen.get_untracked() == Screen::Reader {
                focus.toggle_reader_immersive();
            }
        });
        let search = self.clone();
        on_key_with("mod+f", keys(), move |_| search.focus_search());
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
            if zoom_in.current_is_comic() {
                zoom_in.zoom_comic(1.25);
            }
        });
        let zoom_out = self.clone();
        on_key_with("minus", keys(), move |_| {
            if zoom_out.current_is_comic() {
                zoom_out.zoom_comic(0.8);
            }
        });
        let zoom_reset = self.clone();
        on_key_with("0", keys(), move |_| {
            if zoom_reset.current_is_comic() {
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
            self.prepare_strip(path, &pages);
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
        let comic = self.comic.get_untracked();
        match comic.step(delta, total) {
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

    /// Shows the comic as `mode` shows it.
    pub fn set_comic_mode(&self, mode: ComicMode) {
        self.comic.update(|comic| {
            comic.mode = mode;
            comic.pan = (0.0, 0.0);
        });
        self.clear_comic();
        self.show_comic();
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
        let sizes = self.strip_sizes;
        let state = self.clone();
        Owner::detached().run(move || {
            spawn(async move {
                match blocking(move || kanso_formats::page_sizes(&path, &entries)).await {
                    Ok(Ok(list)) => sizes.set(Some(Sizes::new(list))),
                    Ok(Err(error)) => {
                        log::warn!("comic: {error}");
                        state.notice.set(Some(format!("{error}").into()));
                    }
                    Err(error) => log::warn!("comic: {error}"),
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
                    let decoded = blocking(move || kanso_formats::page_image(&path, &name)).await;
                    inflight.borrow_mut().remove(&entry);
                    match decoded {
                        Ok(Ok(decoded)) => {
                            let page = Page {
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
                    if !inflight.borrow_mut().insert(entry.clone()) {
                        continue;
                    }
                    let path = path.clone();
                    let name = entry.clone();
                    let decoded = blocking(move || kanso_formats::page_image(&path, &name)).await;
                    inflight.borrow_mut().remove(&entry);
                    match decoded {
                        Ok(Ok(decoded)) => {
                            let page = Page {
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
                    utf16_offset: self.pagination.get_untracked().start() as usize,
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
        let progress = ReadingProgress {
            chapter,
            position,
            updated_at: now_ms(),
        };
        let mut library = self.library.get_untracked();
        if library.set_progress(&opened.book.id, progress) {
            self.library.set(library);
            self.save_progress(&opened.book.id, progress);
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

/// Whether `book` is what the search field asks for: a title or an author
/// that contains the query, case aside.
fn matches(book: &Book, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    query.is_empty()
        || book.title.to_lowercase().contains(&query)
        || book
            .author
            .as_deref()
            .is_some_and(|author| author.to_lowercase().contains(&query))
}

/// Whether a shelf filter shows `book`, given the reader's place in it.
fn visible_in(filter: ShelfFilter, book: &Book, progress: Option<&ReadingProgress>) -> bool {
    let finished = book.chapter_count > 0
        && progress.is_some_and(|progress| progress.chapter + 1 >= book.chapter_count);
    match filter {
        ShelfFilter::All => true,
        ShelfFilter::Reading => progress.is_some() && !finished,
        ShelfFilter::Finished => finished,
        ShelfFilter::Local => matches!(book.source, BookSource::Local { .. }),
        ShelfFilter::Remote => matches!(book.format, BookFormat::Web),
    }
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
    fn the_shelf_filters_by_progress_and_source() {
        let mut local = book("A Local Book", None);
        local.chapter_count = 4;
        let reading = ReadingProgress::text(1, 0, 0);
        assert!(visible_in(ShelfFilter::Reading, &local, Some(&reading)));
        assert!(!visible_in(ShelfFilter::Finished, &local, Some(&reading)));
        assert!(visible_in(ShelfFilter::Local, &local, None));
        assert!(!visible_in(ShelfFilter::Remote, &local, None));

        let finished = ReadingProgress::text(3, 0, 0);
        assert!(!visible_in(ShelfFilter::Reading, &local, Some(&finished)));
        assert!(visible_in(ShelfFilter::Finished, &local, Some(&finished)));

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
        assert!(visible_in(ShelfFilter::Remote, &remote, None));
        assert!(!visible_in(ShelfFilter::Local, &remote, None));
        assert!(!visible_in(ShelfFilter::Reading, &remote, None));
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
}
