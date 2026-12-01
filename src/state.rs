//! What the app holds while it runs: the shelf, the open book and the
//! screen in front.
//!
//! The state is a handful of signals. Views read them; handlers change them;
//! work that would block (reading a file, downloading a chapter) runs on a
//! background thread and writes back through the same signals.

use nsh_core::file_dialog::{FileFilter, OpenDialog};
use nsh_core::prelude::*;
use sukima_core::{Book, BookId, BookSource, Library, Position, ReadingProgress, Sort, now_ms};
use sukima_formats::{Chapter, ChapterBody, ImportedBook};
use sukima_store::LibraryFile;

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
    pub chapters: Vec<Chapter>,
    /// The chapter in front, counted from zero.
    pub chapter: usize,
}

impl Opened {
    /// An opened book, at `chapter` when it exists.
    fn new(imported: ImportedBook, chapter: usize) -> Self {
        let chapter = chapter.min(imported.chapters.len().saturating_sub(1));
        Self {
            book: imported.book,
            chapters: imported.chapters,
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
    /// A message for the reader: an import that failed, or what is coming.
    pub notice: Signal<Option<SharedString>>,
    /// Where the library is saved, when there is a data directory.
    store: Option<LibraryFile>,
}

impl AppState {
    /// The state, with the library loaded from the data directory.
    pub fn new() -> Self {
        let store = data_dir().map(|directory| LibraryFile::new(directory.join("library.json")));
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
            notice: signal(None),
            store,
        }
    }

    /// The shelf, most recently opened first.
    pub fn books(&self) -> Vec<Book> {
        self.library
            .get()
            .sorted(Sort::RecentlyOpened)
            .into_iter()
            .cloned()
            .collect()
    }

    /// Shows the shelf.
    pub fn close(&self) {
        self.opened.set(None);
        self.screen.set(Screen::Library);
    }

    /// Opens `id`: shows the reader at once and reads the file behind it.
    pub fn open(&self, id: BookId) {
        let Some(book) = self.library.get_untracked().get(&id).cloned() else {
            return;
        };
        let chapter = self
            .library
            .get_untracked()
            .progress(&id)
            .map_or(0, |progress| progress.chapter);

        let mut library = self.library.get_untracked();
        library.touch(&id, now_ms());
        self.library.set(library);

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
        spawn(async move {
            match blocking(move || sukima_formats::import(&path)).await {
                Ok(Ok(imported)) => state.opened.set(Some(Opened::new(imported, chapter))),
                Ok(Err(error)) => state
                    .notice
                    .set(Some(format!("Could not open {label}: {error}").into())),
                Err(error) => state.notice.set(Some(format!("{label}: {error}").into())),
            }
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
                    Ok(Ok(imported)) => {
                        let mut library = state.library.get_untracked();
                        library.upsert(imported.book);
                        state.library.set(library);
                        state.save();
                    }
                    Ok(Err(error)) => state.notice.set(Some(format!("{label}: {error}").into())),
                    Err(error) => state.notice.set(Some(format!("{label}: {error}").into())),
                }
            }
        });
    }

    /// Moves `delta` chapters through the open book.
    pub fn turn(&self, delta: isize) {
        let Some(mut opened) = self.opened.get_untracked() else {
            return;
        };
        let last = opened.chapters.len().saturating_sub(1);
        let next = opened.chapter.saturating_add_signed(delta).min(last);
        if next == opened.chapter {
            return;
        }
        opened.chapter = next;
        let book = opened.book.id.clone();
        self.opened.set(Some(opened));
        self.remember(&book, next);
    }

    /// Records the reader's place in `book` and saves the shelf.
    fn remember(&self, book: &BookId, chapter: usize) {
        let Some(opened) = self.opened.get_untracked() else {
            return;
        };
        let position = match opened.chapters.get(chapter).map(|chapter| &chapter.body) {
            Some(ChapterBody::Images(_)) => Position::Page { index: 0 },
            _ => Position::Text { utf16_offset: 0 },
        };
        let mut library = self.library.get_untracked();
        if library.set_progress(
            book,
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
