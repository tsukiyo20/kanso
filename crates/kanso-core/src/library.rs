//! The shelf: every book the reader has, and where they stopped.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::book::{Book, BookId};
use crate::progress::ReadingProgress;

/// How the shelf orders its books.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Sort {
    /// The book opened most recently first, then the newest additions.
    #[default]
    RecentlyOpened,
    /// The newest additions first.
    RecentlyAdded,
    /// By title, in Unicode code point order.
    ///
    /// This is not a collation: Chinese titles are not ordered by pinyin and
    /// Japanese ones are not ordered by reading. A later version can order
    /// them with the platform's collator.
    Title,
}

/// Every book in the library and the reader's place in each.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Library {
    books: BTreeMap<BookId, Book>,
    #[serde(default)]
    progress: BTreeMap<BookId, ReadingProgress>,
}

impl Library {
    /// An empty library.
    pub fn new() -> Self {
        Self::default()
    }

    /// How many books the library holds.
    pub fn len(&self) -> usize {
        self.books.len()
    }

    /// Whether there are no books.
    pub fn is_empty(&self) -> bool {
        self.books.is_empty()
    }

    /// Every book, in id order.
    pub fn books(&self) -> impl Iterator<Item = &Book> {
        self.books.values()
    }

    /// The book with `id`, when it is in the library.
    pub fn get(&self, id: &BookId) -> Option<&Book> {
        self.books.get(id)
    }

    /// Adds `book`, or replaces the book with its id, and answers the book
    /// it replaced.
    ///
    /// Replacing a book keeps the reader's progress: importing a file again
    /// after editing it does not send the reader back to the first page.
    pub fn upsert(&mut self, book: Book) -> Option<Book> {
        self.books.insert(book.id.clone(), book)
    }

    /// Removes a book and the reader's place in it.
    pub fn remove(&mut self, id: &BookId) -> Option<Book> {
        self.progress.remove(id);
        self.books.remove(id)
    }

    /// Records the cover `id` has on disk, answering whether the book is in
    /// the library.
    pub fn set_cover(&mut self, id: &BookId, cover: Option<std::path::PathBuf>) -> bool {
        match self.books.get_mut(id) {
            Some(book) => {
                book.cover = cover;
                true
            }
            None => false,
        }
    }

    /// Records that `id` was opened at `now` (Unix milliseconds), answering
    /// whether the book is in the library.
    pub fn touch(&mut self, id: &BookId, now: i64) -> bool {
        match self.books.get_mut(id) {
            Some(book) => {
                book.touch(now);
                true
            }
            None => false,
        }
    }

    /// Records where the reader is in `id`. Answers `false` when the book is
    /// not in the library.
    pub fn set_progress(&mut self, id: &BookId, progress: ReadingProgress) -> bool {
        if !self.books.contains_key(id) {
            return false;
        }
        self.progress.insert(id.clone(), progress);
        true
    }

    /// Clears the saved reading place for `id`, marking it unread again.
    pub fn clear_progress(&mut self, id: &BookId) -> bool {
        self.progress.remove(id).is_some()
    }

    /// Where the reader is in `id`, when they started it.
    pub fn progress(&self, id: &BookId) -> Option<&ReadingProgress> {
        self.progress.get(id)
    }

    /// The books that were started, the newest place first.
    pub fn in_progress(&self) -> Vec<(&Book, &ReadingProgress)> {
        let mut started: Vec<(&Book, &ReadingProgress)> = self
            .progress
            .iter()
            .filter(|(_, p)| !p.finished)
            .filter_map(|(id, progress)| self.books.get(id).map(|book| (book, progress)))
            .collect();
        started.sort_by_key(|(_, progress)| std::cmp::Reverse(progress.updated_at));
        started
    }

    /// The books in `sort`'s order.
    ///
    /// "Recently read" follows the reading place, not the file's last open:
    /// opening a book and turning no page does not push it in front of a
    /// book whose page was actually turned.
    pub fn sorted(&self, sort: Sort) -> Vec<&Book> {
        let mut books: Vec<&Book> = self.books.values().collect();
        let read_at = |book: &Book| {
            self.progress
                .get(&book.id)
                .map(|progress| progress.updated_at)
                .or(book.last_opened_at)
                .unwrap_or(book.added_at)
        };
        books.sort_by(|a, b| match sort {
            Sort::RecentlyOpened => read_at(b)
                .cmp(&read_at(a))
                .then_with(|| a.title.cmp(&b.title)),
            Sort::RecentlyAdded => b
                .added_at
                .cmp(&a.added_at)
                .then_with(|| a.title.cmp(&b.title)),
            Sort::Title => a
                .series
                .as_ref()
                .unwrap_or(&a.title)
                .cmp(b.series.as_ref().unwrap_or(&b.title))
                .then_with(|| {
                    a.series_index
                        .unwrap_or(u32::MAX)
                        .cmp(&b.series_index.unwrap_or(u32::MAX))
                })
                .then_with(|| a.title.cmp(&b.title)),
        });
        books
    }

    /// Return volumes in numerical order. A gap is attached to the first
    /// volume after it so a large index never creates thousands of rows.
    pub fn volumes(&self, series: &str) -> Vec<(&Book, Option<(u32, u32)>)> {
        let mut books: Vec<_> = self
            .books()
            .filter(|b| b.series.as_deref() == Some(series))
            .collect();
        books.sort_by_key(|b| (b.series_index.unwrap_or(u32::MAX), &b.title));
        let mut previous = 0_u32;
        books
            .into_iter()
            .map(|book| {
                let missing = book.series_index.and_then(|n| {
                    let start = previous.saturating_add(1);
                    previous = n;
                    if n > start {
                        Some((start, n - 1))
                    } else {
                        None
                    }
                });
                (book, missing)
            })
            .collect()
    }

    /// The next unambiguous volume in the same medium. Never skip gaps.
    pub fn next_volume(&self, id: &BookId) -> Option<&Book> {
        let book = self.get(id)?;
        let series = book.series.as_ref()?;
        let next = book.series_index?.checked_add(1)?;
        let mut matches = self.books().filter(|other| {
            other.series.as_ref() == Some(series)
                && other.series_index == Some(next)
                && other.format.media() == book.format.media()
                && !matches!((&book.author,&other.author),(Some(a),Some(b)) if a != b)
        });
        let result = matches.next()?;
        matches.next().is_none().then_some(result)
    }

    /// The book to offer on the shelf's first row: the one opened last, else
    /// the newest one.
    pub fn continue_reading(&self) -> Option<&Book> {
        self.books
            .values()
            .max_by_key(|book| (book.last_opened_at, book.added_at))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::book::{BookFormat, BookSource};

    fn book(id: &str, title: &str, added_at: i64) -> Book {
        Book::new(
            id,
            title,
            BookFormat::Text,
            BookSource::Local {
                path: format!("/books/{id}.txt").into(),
            },
            added_at,
        )
    }

    #[test]
    fn gaps_stay_compact_with_duplicate_editions_and_large_indices() {
        let mut library = Library::new();
        for (title, n) in [("b", 2), ("a", 2), ("z", u32::MAX)] {
            library.upsert(book(title, title, 0).with_series("Map", Some(n)));
        }
        assert_eq!(
            library
                .volumes("Map")
                .into_iter()
                .map(|(_, gap)| gap)
                .collect::<Vec<_>>(),
            [Some((1, 1)), None, Some((3, u32::MAX - 1))]
        );
    }

    #[test]
    fn next_volume_rejects_gaps_duplicates_and_adaptations() {
        let mut library = Library::new();
        let first = book("1", "One", 0).with_series("River", Some(1));
        library.upsert(first.clone());
        library.upsert(book("3", "Three", 0).with_series("River", Some(3)));
        let mut comic = book("comic", "Two", 0).with_series("River", Some(2));
        comic.format = BookFormat::Cbz;
        library.upsert(comic);
        assert!(library.next_volume(&first.id).is_none());
        library.upsert(book("2", "Two", 0).with_series("River", Some(2)));
        assert_eq!(library.next_volume(&first.id).unwrap().title, "Two");
        library.upsert(book("other", "Other", 0).with_series("River", Some(2)));
        assert!(library.next_volume(&first.id).is_none());
    }

    #[test]
    fn volumes_sort_numerically_with_unindexed_extras_last() {
        let mut library = Library::new();
        for (title, n) in [("10", Some(10)), ("2", Some(2)), ("0", None)] {
            library.upsert(book(title, title, 0).with_series("River", n));
        }
        let titles: Vec<_> = library
            .sorted(Sort::Title)
            .into_iter()
            .map(|b| b.title.as_str())
            .collect();
        assert_eq!(titles, ["2", "10", "0"]);
    }

    #[test]
    fn upsert_replaces_and_keeps_progress() {
        let mut library = Library::new();
        library.upsert(book("a", "A", 1));
        library.set_progress(&"a".into(), ReadingProgress::text(3, 42, 10));

        library.upsert(book("a", "A revised", 2));

        assert_eq!(library.len(), 1);
        assert_eq!(library.get(&"a".into()).unwrap().title, "A revised");
        assert_eq!(library.progress(&"a".into()).unwrap().chapter, 3);
    }

    #[test]
    fn progress_needs_a_book() {
        let mut library = Library::new();
        assert!(!library.set_progress(&"missing".into(), ReadingProgress::default()));
        assert!(library.progress(&"missing".into()).is_none());
    }

    #[test]
    fn sorted_puts_the_last_opened_first() {
        let mut library = Library::new();
        library.upsert(book("a", "A", 1));
        library.upsert(book("b", "B", 2));
        library.upsert(book("c", "C", 3));
        library.books.get_mut(&"a".into()).unwrap().touch(99);

        let ids: Vec<&str> = library
            .sorted(Sort::RecentlyOpened)
            .iter()
            .map(|book| book.id.as_str())
            .collect();
        assert_eq!(ids, ["a", "c", "b"]);
    }

    #[test]
    fn recently_read_follows_the_turning_of_a_page() {
        let mut library = Library::new();
        library.upsert(book("a", "A", 1));
        library.upsert(book("b", "B", 2));
        library.books.get_mut(&"a".into()).unwrap().touch(99);
        library.set_progress(&"b".into(), ReadingProgress::text(0, 0, 120));

        let ids: Vec<&str> = library
            .sorted(Sort::RecentlyOpened)
            .iter()
            .map(|book| book.id.as_str())
            .collect();
        assert_eq!(ids, ["b", "a"]);
    }

    #[test]
    fn in_progress_lists_started_books_newest_first() {
        let mut library = Library::new();
        assert!(library.in_progress().is_empty());
        library.upsert(book("a", "A", 1));
        library.upsert(book("b", "B", 2));
        library.upsert(book("c", "C", 3));
        library.set_progress(&"a".into(), ReadingProgress::text(0, 10, 5));
        library.set_progress(&"b".into(), ReadingProgress::text(1, 0, 9));

        let ids: Vec<&str> = library
            .in_progress()
            .iter()
            .map(|(book, _)| book.id.as_str())
            .collect();
        assert_eq!(ids, ["b", "a"]);
    }

    #[test]
    fn continue_reading_prefers_the_last_opened() {
        let mut library = Library::new();
        assert!(library.continue_reading().is_none());
        library.upsert(book("a", "A", 1));
        library.upsert(book("b", "B", 5));
        assert_eq!(library.continue_reading().unwrap().id.as_str(), "b");

        library.books.get_mut(&"a".into()).unwrap().touch(9);
        assert_eq!(library.continue_reading().unwrap().id.as_str(), "a");
    }

    #[test]
    fn a_cover_needs_a_book() {
        let mut library = Library::new();
        library.upsert(book("a", "A", 1));
        assert!(library.set_cover(&"a".into(), Some("/covers/a.jpg".into())));
        assert_eq!(
            library.get(&"a".into()).unwrap().cover.as_deref(),
            Some(std::path::Path::new("/covers/a.jpg"))
        );
        assert!(!library.set_cover(&"missing".into(), None));
    }

    #[test]
    fn touching_a_book_marks_when_it_was_opened() {
        let mut library = Library::new();
        library.upsert(book("a", "A", 1));
        assert!(library.touch(&"a".into(), 42));
        assert_eq!(library.get(&"a".into()).unwrap().last_opened_at, Some(42));
        assert!(!library.touch(&"missing".into(), 42));
    }

    #[test]
    fn removing_a_book_drops_its_progress() {
        let mut library = Library::new();
        library.upsert(book("a", "A", 1));
        library.set_progress(&"a".into(), ReadingProgress::page(0, 2, 3));

        assert!(library.remove(&"a".into()).is_some());
        assert!(library.progress(&"a".into()).is_none());
        assert!(library.is_empty());
    }

    #[test]
    fn library_round_trips_through_json() {
        let mut library = Library::new();
        library.upsert(book("a", "A", 1).with_author("Someone"));
        library.set_progress(&"a".into(), ReadingProgress::page(1, 4, 7));

        let json = serde_json::to_string(&library).unwrap();
        let read: Library = serde_json::from_str(&json).unwrap();
        assert_eq!(read, library);
    }
}
