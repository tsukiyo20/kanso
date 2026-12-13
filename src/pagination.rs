//! Where a chapter's text falls on the reader's pages.
//!
//! The text engine lays a chapter out as one column of lines; a page is a
//! window onto that column. Pagination keeps the line starts the engine
//! reported and how many of them a page holds, and answers which page a
//! UTF-16 offset is on and where a page starts.
//!
//! Offsets, not page numbers, are the reader's place: a window that becomes
//! narrower or wider re-breaks the lines and changes how many pages a
//! chapter has, but the page holding the reader's offset is still the page
//! they were reading. A resize therefore keeps the offset and moves the
//! page, and the saved progress is the offset of the page's first line.

/// How many lines a page holds by default, before the window is measured.
pub const DEFAULT_LINES: usize = 16;

/// Where a chapter's lines fall on pages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pagination {
    /// The UTF-16 offset every laid-out line starts at, in reading order.
    lines: Vec<u32>,
    /// How many lines a page holds.
    per_page: usize,
    /// The page in front, counted from zero.
    page: usize,
    /// Where to go once the next layout arrives.
    pending: Option<Pending>,
}

/// A place to move to when lines arrive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pending {
    /// The page holding this UTF-16 offset.
    Offset(u32),
    /// The chapter's last page (to read backwards into a chapter).
    Last,
}

impl Default for Pagination {
    fn default() -> Self {
        Self::new()
    }
}

impl Pagination {
    /// Pagination before any layout has been reported.
    pub fn new() -> Self {
        Self {
            lines: Vec::new(),
            per_page: DEFAULT_LINES,
            page: 0,
            pending: None,
        }
    }

    /// The offset every line starts at.
    pub fn lines(&self) -> &[u32] {
        &self.lines
    }

    /// How many lines fit on a page.
    pub fn per_page(&self) -> usize {
        self.per_page
    }

    /// How many pages the chapter has (at least one, even when it is empty).
    pub fn pages(&self) -> usize {
        self.lines.len().div_ceil(self.per_page).max(1)
    }

    /// The page in front.
    pub fn page(&self) -> usize {
        self.page
    }

    /// The UTF-16 offset the page in front starts at.
    pub fn start(&self) -> u32 {
        self.start_of(self.page)
    }

    /// The UTF-16 offset where the next page starts, or `None` on the last page.
    pub fn next_start(&self) -> Option<u32> {
        let next_line = (self.page + 1) * self.per_page;
        self.lines.get(next_line).copied()
    }

    /// An unmeasured chapter cannot establish completion.
    pub fn at_end(&self) -> bool {
        !self.is_pending() && !self.lines.is_empty() && self.next_start().is_none()
    }

    /// Whether a place is waiting for a layout.
    pub fn is_pending(&self) -> bool {
        self.pending.is_some()
    }

    /// Replaces the laid-out lines, keeping the place the reader is at.
    pub fn set_lines(&mut self, lines: Vec<u32>) {
        let anchor = self.anchor();
        let pending = self.pending.take();
        self.lines = lines;
        self.page = match pending {
            Some(Pending::Offset(offset)) => self.page_at(offset),
            Some(Pending::Last) => self.pages() - 1,
            None => self.page_at(anchor),
        };
    }

    /// Sets how many lines a page holds, keeping the place the reader is at.
    pub fn set_per_page(&mut self, per_page: usize) {
        let per_page = per_page.max(1);
        if per_page == self.per_page {
            return;
        }
        let anchor = self.anchor();
        self.per_page = per_page;
        if self.pending.is_none() {
            self.page = self.page_at(anchor);
        }
        self.clamp();
    }

    /// Moves to the page holding `offset` once lines arrive. Until then the
    /// chapter has no lines: the page in front is the first.
    pub fn open_at(&mut self, offset: u32) {
        self.lines.clear();
        self.page = 0;
        self.pending = Some(Pending::Offset(offset));
    }

    /// Starts the chapter over: the first page, once lines arrive.
    pub fn restart(&mut self) {
        self.open_at(0);
    }

    /// Enters a chapter from its end, for turning back into it.
    pub fn open_at_end(&mut self) {
        self.lines.clear();
        self.page = 0;
        self.pending = Some(Pending::Last);
    }

    /// Forgets the laid-out chapter, keeping how many lines a page holds.
    pub fn clear(&mut self) {
        self.lines.clear();
        self.page = 0;
        self.pending = None;
    }

    /// Turns `delta` pages, answering whether the page moved. At the first
    /// or last page the page stays; the caller turns the chapter instead.
    pub fn turn(&mut self, delta: isize) -> bool {
        let page = self.page.saturating_add_signed(delta).min(self.pages() - 1);
        if page == self.page {
            return false;
        }
        self.page = page;
        true
    }

    /// The page holding `offset`.
    fn page_at(&self, offset: u32) -> usize {
        if self.lines.is_empty() {
            return 0;
        }
        let line = self.lines.partition_point(|&start| start <= offset);
        (line.saturating_sub(1)) / self.per_page
    }

    /// The offset of the page in front, before a change.
    fn anchor(&self) -> u32 {
        if self.lines.is_empty() {
            0
        } else {
            self.start_of(self.page)
        }
    }

    /// Where `page` starts, clamped to the lines there are.
    fn start_of(&self, page: usize) -> u32 {
        if self.lines.is_empty() {
            return 0;
        }
        let index = (page * self.per_page).min(self.lines.len() - 1);
        self.lines[index]
    }

    /// Keeps the page inside the chapter.
    fn clamp(&mut self) {
        self.page = self.page.min(self.pages() - 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lines of one character each: line `n` starts at offset `n`.
    fn lines(count: u32) -> Vec<u32> {
        (0..count).collect()
    }

    #[test]
    fn a_chapter_has_as_many_pages_as_its_lines_need() {
        let mut pagination = Pagination::new();
        pagination.set_per_page(4);
        pagination.set_lines(lines(10));
        assert_eq!(pagination.pages(), 3);
        assert_eq!(pagination.page(), 0);
        assert_eq!(pagination.start(), 0);
    }

    #[test]
    fn an_empty_chapter_has_one_page() {
        let mut pagination = Pagination::new();
        pagination.set_lines(Vec::new());
        assert_eq!(pagination.pages(), 1);
        assert_eq!(pagination.start(), 0);
    }

    #[test]
    fn completion_requires_a_measured_final_page() {
        let mut p = Pagination::new();
        p.set_per_page(2);
        assert!(!p.at_end());
        p.set_lines(vec![0, 1, 2]);
        assert!(!p.at_end());
        assert!(p.turn(1));
        assert!(p.at_end());
        p.open_at_end();
        assert!(!p.at_end());
    }

    #[test]
    fn turning_stops_at_the_ends() {
        let mut pagination = Pagination::new();
        pagination.set_per_page(4);
        pagination.set_lines(lines(10));
        assert!(pagination.turn(1));
        assert_eq!(pagination.page(), 1);
        assert_eq!(pagination.start(), 4);
        assert!(pagination.turn(1));
        assert_eq!(pagination.page(), 2);
        assert!(!pagination.turn(1), "the last page stays");
        assert!(pagination.turn(-5));
        assert_eq!(pagination.page(), 0);
        assert!(!pagination.turn(-1));
    }

    #[test]
    fn opening_at_an_offset_finds_its_page() {
        let mut pagination = Pagination::new();
        pagination.set_per_page(4);
        pagination.open_at(6);
        pagination.set_lines(lines(10));
        assert_eq!(pagination.page(), 1);
        assert_eq!(pagination.start(), 4);
    }

    #[test]
    fn an_offset_past_the_text_is_the_last_page() {
        let mut pagination = Pagination::new();
        pagination.set_per_page(4);
        pagination.open_at(9_999);
        pagination.set_lines(lines(10));
        assert_eq!(pagination.page(), 2);
    }

    #[test]
    fn a_narrower_window_keeps_the_reader_on_the_same_text() {
        let mut pagination = Pagination::new();
        pagination.set_per_page(4);
        pagination.set_lines(lines(20));
        pagination.turn(2);
        assert_eq!(pagination.start(), 8);

        // Half the lines fit: the page holding offset 8 starts at 8, paged
        // by four lines from the new per-page count.
        pagination.set_per_page(2);
        assert_eq!(pagination.page(), 4);
        assert_eq!(pagination.start(), 8);
    }

    #[test]
    fn a_reflow_keeps_the_reader_in_the_same_text() {
        let mut pagination = Pagination::new();
        pagination.set_per_page(1);
        pagination.set_lines(vec![0, 5, 10, 15]);
        pagination.turn(1);
        assert_eq!(pagination.start(), 5);

        // Narrower, the line holding offset 5 starts at 3 instead.
        pagination.set_lines(vec![0, 3, 6, 9, 12, 15]);
        assert_eq!(pagination.page(), 1);
        assert_eq!(pagination.start(), 3);
        assert!(pagination.start() <= 5, "never past the reader's text");
    }

    #[test]
    fn opening_at_the_end_lands_on_the_last_page() {
        let mut pagination = Pagination::new();
        pagination.set_per_page(4);
        pagination.open_at_end();
        pagination.set_lines(lines(10));
        assert_eq!(pagination.page(), 2);
        assert_eq!(pagination.start(), 8);
    }

    #[test]
    fn restarting_clears_the_chapter() {
        let mut pagination = Pagination::new();
        pagination.set_per_page(4);
        pagination.set_lines(lines(10));
        pagination.turn(2);
        pagination.restart();
        assert_eq!(pagination.page(), 0);
        assert!(pagination.lines().is_empty());
        pagination.set_lines(lines(10));
        assert_eq!(pagination.page(), 0);
    }

    #[test]
    fn a_page_never_starts_past_the_lines_after_a_shorter_chapter() {
        let mut pagination = Pagination::new();
        pagination.set_per_page(4);
        pagination.set_lines(lines(100));
        pagination.turn(20);
        assert_eq!(pagination.page(), 20);
        pagination.set_lines(lines(3));
        assert_eq!(pagination.page(), 0);
        assert_eq!(pagination.start(), 0);
    }
}
