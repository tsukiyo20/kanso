//! What the app holds while it runs: the shelf, the open book and the
//! screen in front.
//!
//! The state is a handful of signals. Views read them; handlers change them;
//! work that would block (reading a file, downloading a chapter) runs on a
//! background thread and writes back through the same signals.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

use nsh_core::WheelDelta;
use nsh_core::file_dialog::{FileFilter, OpenDialog};
use nsh_core::prelude::*;
use sukima_core::{Book, BookId, BookSource, Library, Position, ReadingProgress, Sort, now_ms};
use sukima_formats::{Chapter, ChapterBody, CoverImage, ImportedBook};
use sukima_store::{CoverCache, LibraryFile};

use crate::gestures::PageTurns;
use crate::pagination::Pagination;

/// Which screen is in front.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    /// The shelf.
    Library,
    /// The open book.
    Reader,
}

/// A book whose chapters are loaded.
#[derive(Debug, Clone, PartialEq)]
pub struct Opened {
    /// The book's metadata.
    pub book: Book,
    /// Its chapters, in reading order.
    pub chapters: Rc<Vec<Chapter>>,
    /// The chapter in front, counted from zero.
    pub chapter: usize,
}

impl Opened {
    /// An opened book, at `chapter` when it exists.
    fn new(imported: ImportedBook, chapter: usize) -> Self {
        let chapter = chapter.min(imported.chapters.len().saturating_sub(1));
        Self {
            book: imported.book,
            chapters: Rc::new(imported.chapters),
            chapter,
        }
    }

    /// The chapter in front.
    pub fn current(&self) -> Option<&Chapter> {
        self.chapters.get(self.chapter)
    }
}

/// The app's state.
#[derive(Clone)]
pub struct AppState {
    /// The screen in front.
    pub screen: Signal<Screen>,
    /// Every book on the shelf.
    pub library: Signal<Library>,
    /// The book being read, when its chapters are loaded.
    pub opened: Signal<Option<Opened>>,
    /// Where the open book's chapter falls on the reader's pages.
    pub pagination: Signal<Pagination>,
    /// Whether the chapter list is open.
    pub contents: Signal<bool>,
    /// The chapter list's scroll view, scrolled to the chapter in front.
    pub contents_scroll: ElementRef,
    /// What the shelf's search field holds.
    pub search: Signal<String>,
    /// The shelf's search field, so a key can put the cursor in it.
    pub search_field: ElementRef,
    /// The order the shelf is in.
    pub sort: Signal<Sort>,
    /// A message for the reader: an import that failed, or what is coming.
    pub notice: Signal<Option<SharedString>>,
    /// The wheel deltas since the last page turn.
    paging: Rc<Cell<PageTurns>>,
    /// Where the library is saved, when there is a data directory.
    store: Option<LibraryFile>,
    /// Where book covers are kept, beside the library.
    covers: Option<CoverCache>,
}

impl AppState {
    /// The state, with the library loaded from the data directory.
    pub fn new() -> Self {
        let directory = data_dir();
        let store = directory
            .as_ref()
            .map(|directory| LibraryFile::new(directory.join("library.json")));
        let covers = directory.map(|directory| CoverCache::new(directory.join("covers")));
        let library = store
            .as_ref()
            .and_then(|file| match file.load() {
                Ok(library) => Some(library),
                Err(error) => {
                    log::warn!("library: {error}");
                    None
                }
            })
            .unwrap_or_default();
        Self {
            screen: signal(Screen::Library),
            library: signal(library),
            opened: signal(None),
            pagination: signal(Pagination::new()),
            contents: signal(false),
            contents_scroll: element_ref(),
            search: signal(String::new()),
            search_field: element_ref(),
            sort: signal(Sort::RecentlyOpened),
            notice: signal(None),
            paging: Rc::new(Cell::new(PageTurns::new())),
            store,
            covers,
        }
    }

    /// The shelf's books: those matching the search, in the chosen order.
    pub fn visible_books(&self) -> Vec<Book> {
        let query = self.search.get();
        self.library
            .get()
            .sorted(self.sort.get())
            .into_iter()
            .filter(|book| matches(book, &query))
            .cloned()
            .collect()
    }

    /// The book the reader was last in, and how far, when one was started.
    pub fn continue_reading(&self) -> Option<(Book, ReadingProgress)> {
        let library = self.library.get();
        let (book, progress) = library.in_progress().into_iter().next()?;
        Some((book.clone(), *progress))
    }

    /// Shows the shelf.
    pub fn close(&self) {
        self.opened.set(None);
        self.pagination.update(|pagination| pagination.clear());
        self.contents.set(false);
        self.screen.set(Screen::Library);
    }

    /// Opens `id`: shows the reader at once and reads the file behind it.
    pub fn open(&self, id: BookId) {
        let Some(book) = self.library.get_untracked().get(&id).cloned() else {
            return;
        };
        let progress = self.library.get_untracked().progress(&id).copied();
        let chapter = progress.map_or(0, |progress| progress.chapter);
        let offset = match progress.map(|progress| progress.position) {
            Some(Position::Text { utf16_offset }) => {
                u32::try_from(utf16_offset).unwrap_or(u32::MAX)
            }
            _ => 0,
        };

        let mut library = self.library.get_untracked();
        library.touch(&id, now_ms());
        self.library.set(library);

        // The chapter is laid out after the file is read; until then the
        // pagination only remembers where to open.
        self.pagination
            .update(|pagination| pagination.open_at(offset));
        self.opened.set(None);
        self.screen.set(Screen::Reader);
        self.save();

        let BookSource::Local { path } = book.source.clone() else {
            self.notice
                .set(Some("Wenku8 books arrive in a later milestone.".into()));
            return;
        };
        let label = book.title.clone();
        let state = self.clone();
        // Under a detached owner: the task outlives the press that made it
        // (an owner's tasks end with it, and the library's view goes when
        // the reader shows).
        Owner::detached().run(move || {
            spawn(async move {
                match blocking(move || sukima_formats::import(&path)).await {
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
                            state.save();
                        }
                        state.opened.set(Some(Opened::new(imported, chapter)));
                    }
                    Ok(Err(error)) => {
                        log::warn!("sukima: import failed: {error}");
                        state
                            .notice
                            .set(Some(format!("Could not open {label}: {error}").into()));
                    }
                    Err(error) => {
                        log::warn!("sukima: task failed: {error}");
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
                        state
                            .notice
                            .set(Some(format!("No file dialog: {error}").into()));
                        return;
                    }
                };
                for path in paths {
                    let label = path.display().to_string();
                    match blocking(move || sukima_formats::import(&path)).await {
                        Ok(Ok(mut imported)) => {
                            if let Some(cover) = imported.cover.as_ref() {
                                imported.book.cover = state.store_cover(&imported.book.id, cover);
                            }
                            let mut library = state.library.get_untracked();
                            library.upsert(imported.book);
                            state.library.set(library);
                            state.save();
                        }
                        Ok(Err(error)) => {
                            state.notice.set(Some(format!("{label}: {error}").into()))
                        }
                        Err(error) => state.notice.set(Some(format!("{label}: {error}").into())),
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
        self.pagination.update(|pagination| {
            if delta < 0 {
                pagination.open_at_end();
            } else {
                pagination.restart();
            }
        });
        self.remember_here();
    }

    /// Turns `delta` pages; at a chapter's edges, turns the chapter.
    pub fn turn_page(&self, delta: isize) {
        if self.contents.get_untracked() || self.opened.get_untracked().is_none() {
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
        let pages = self.paging.get().wheel(delta, Instant::now());
        if pages != 0 {
            self.turn_page(pages);
        }
    }

    /// Replaces the page's lines with the text engine's last layout.
    pub fn set_lines(&self, lines: Vec<u32>) {
        let mut pagination = self.pagination.get_untracked();
        let before = (pagination.page(), pagination.start());
        pagination.set_lines(lines);
        let after = (pagination.page(), pagination.start());
        self.pagination.set(pagination);
        if after != before {
            self.remember_here();
        }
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
        self.pagination.update(|pagination| pagination.restart());
        self.contents.set(false);
        self.remember_here();
    }

    /// Puts the cursor in the shelf's search field.
    pub fn focus_search(&self) {
        self.search_field.focus();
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
        on_key_with("right", keys(), move |_| next.turn_page(1));
        let next = self.clone();
        on_key_with("space", keys(), move |_| next.turn_page(1));
        let previous = self.clone();
        on_key_with("left", keys(), move |_| previous.turn_page(-1));
        let next = self.clone();
        on_key_with("mod+right", keys(), move |_| next.turn(1));
        let previous = self.clone();
        on_key_with("mod+left", keys(), move |_| previous.turn(-1));
        let list = self.clone();
        on_key_with("escape", keys(), move |_| {
            list.close_contents();
            if !list.search.get_untracked().is_empty() {
                list.search.set(String::new());
            }
        });
        let search = self.clone();
        on_key_with("mod+f", keys(), move |_| search.focus_search());
    }

    /// Records where the reader is in the open book and saves the shelf.
    fn remember_here(&self) {
        let Some(opened) = self.opened.get_untracked() else {
            return;
        };
        let chapter = opened.chapter;
        let position = match opened.current().map(|chapter| &chapter.body) {
            Some(ChapterBody::Images(_)) => Position::Page { index: 0 },
            _ => Position::Text {
                utf16_offset: self.pagination.get_untracked().start() as usize,
            },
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
        let mut library = self.library.get_untracked();
        if library.set_progress(
            &opened.book.id,
            ReadingProgress {
                chapter,
                position,
                updated_at: now_ms(),
            },
        ) {
            self.library.set(library);
            self.save();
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

    /// Saves the shelf, when there is somewhere to save it.
    fn save(&self) {
        let Some(store) = &self.store else {
            return;
        };
        if let Err(error) = store.save(&self.library.get_untracked()) {
            log::warn!("library: {error}");
        }
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use sukima_core::BookFormat;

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
        let book = book("纸上的灯", Some("Sukima"));
        assert!(matches(&book, ""));
        assert!(matches(&book, "   "));
        assert!(matches(&book, "纸上"));
        assert!(matches(&book, "sukima"), "authors are searched case aside");
        assert!(!matches(&book, "长夜"));
    }

    #[test]
    fn every_space_in_a_query_counts() {
        let book = book("The Long Night", Some("A. Writer"));
        assert!(matches(&book, "long "));
        assert!(!matches(&book, "long  night"), "two spaces are not one");
    }
}
