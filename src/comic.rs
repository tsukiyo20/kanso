//! Comic reading: which pages a view shows, how big they are, and the
//! pixels decoded so far.
//!
//! A comic page is a picture, not text: the reader lays it out to fit the
//! window, zooms and pans it, and shows one page, a spread or a continuous
//! strip of them. Decoding a page is slow enough to block, so pages are
//! decoded on a background thread and the few last ones are kept: turning
//! back should not decode again.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

/// How far a page can be zoomed in, as a multiple of its fitted size.
pub const MAX_ZOOM: f32 = 3.0;
/// The gap between two pages of a strip, in points.
pub const STRIP_GAP: f32 = 10.0;
/// The margin around a page on the stage.
pub const STAGE_MARGIN: f32 = 20.0;
/// The widest a strip page gets, however wide the window.
pub const STRIP_WIDTH: f32 = 900.0;

/// The width a strip's pages take in a window `wide` points wide.
pub fn strip_width(wide: f32) -> f32 {
    (wide - 2.0 * STAGE_MARGIN).clamp(120.0, STRIP_WIDTH)
}
/// How many decoded pages are kept before the oldest is dropped.
pub const CACHE_PAGES: usize = 8;
/// How many bytes of decoded pages are kept, however few pages that is.
pub const CACHE_BYTES: usize = 96 * 1024 * 1024;

/// How a comic's pages are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ComicMode {
    /// One page at a time.
    #[default]
    Single,
    /// Two pages side by side.
    Spread,
    /// Every page, one under the next, scrolled through.
    Strip,
}

impl ComicMode {
    /// Every mode, in the order the interface offers them.
    pub const ALL: [Self; 3] = [Self::Single, Self::Spread, Self::Strip];
}

/// Which way a spread and the page turns read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Direction {
    /// Left to right, as Western comics.
    #[default]
    Ltr,
    /// Right to left, as Japanese manga.
    Rtl,
}

impl Direction {
    /// The other direction.
    pub fn flipped(self) -> Self {
        match self {
            Self::Ltr => Self::Rtl,
            Self::Rtl => Self::Ltr,
        }
    }
}

/// The reader's place in a comic chapter.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Comic {
    pub crop: bool,
    pub ink: bool,
    /// How the pages are shown.
    pub mode: ComicMode,
    /// Which way a spread reads.
    pub direction: Direction,
    /// The first page in view, counted from zero.
    pub page: usize,
    /// The zoom over the fitted size, from 1 to [`MAX_ZOOM`].
    pub zoom: f32,
    /// How far a zoomed page is panned from its center, in points.
    pub pan: (f32, f32),
}

impl Default for Comic {
    fn default() -> Self {
        Self {
            crop: false,
            ink: false,
            mode: ComicMode::Single,
            direction: Direction::Ltr,
            page: 0,
            zoom: 1.0,
            pan: (0.0, 0.0),
        }
    }
}

impl Comic {
    /// The strip scrolls independently of the page used for its initial jump.
    pub fn at_scroll(mut self, first: usize) -> Self {
        if self.mode == ComicMode::Strip {
            self.page = first;
        }
        self
    }

    /// Shows `page` of `total`, clamped to the chapter.
    pub fn open_at(&mut self, page: usize, total: usize) {
        self.page = page.min(total.saturating_sub(1));
        self.pan = (0.0, 0.0);
    }

    /// The pages the current view shows, in reading order.
    pub fn visible(&self, total: usize) -> Vec<usize> {
        match self.mode {
            ComicMode::Spread => {
                if self.page + 1 < total {
                    vec![self.page, self.page + 1]
                } else {
                    vec![self.page]
                }
            }
            ComicMode::Single | ComicMode::Strip => vec![self.page],
        }
    }

    /// The page a turn lands on: `delta` views forward (or back), clamped
    /// to the chapter. Answers `None` when the turn leaves the chapter.
    pub fn step(&self, delta: isize, total: usize) -> Option<usize> {
        let step = match self.mode {
            ComicMode::Spread => 2,
            ComicMode::Single | ComicMode::Strip => 1,
        };
        let next = self.page as isize + delta * step;
        if next < 0 || next as usize >= total {
            None
        } else {
            Some(next as usize)
        }
    }

    /// The last page a view can start on (the last spread, for a spread).
    pub fn last_start(&self, total: usize) -> usize {
        let total = total.max(1);
        match self.mode {
            ComicMode::Spread if total > 1 => total - 2,
            _ => total - 1,
        }
    }

    /// Sets the zoom, keeping it in range and dropping the pan when the page
    /// fits again.
    pub fn zoom_to(&mut self, zoom: f32) {
        self.zoom = zoom.clamp(1.0, MAX_ZOOM);
        if self.zoom <= 1.0 {
            self.pan = (0.0, 0.0);
        }
    }

    /// Zooms by `factor`, as a pinch does.
    pub fn zoom_by(&mut self, factor: f32) {
        self.zoom_to(self.zoom * factor);
    }
}

/// A drag that pans a zoomed page: where it started and the pan then.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drag {
    /// The point the pointer went down at.
    pub from: (f32, f32),
    /// The pan when the drag started.
    pub pan: (f32, f32),
}

/// A decoded page, ready to show.
#[derive(Debug, Clone)]
pub struct Page {
    pub margins: [u32; 4],
    /// The page's index in its chapter.
    pub index: usize,
    /// The archive entry it came from.
    pub entry: String,
    /// Its width in pixels.
    pub width: u32,
    /// Its height in pixels.
    pub height: u32,
    /// Its pixels: straight RGBA, rows top to bottom.
    pub pixels: Arc<[u8]>,
}

/// Deepen faded neutral inks without recoloring color plates or transparency.
pub fn enhance_ink(pixels: &mut [u8]) {
    for pixel in pixels.as_chunks_mut::<4>().0 {
        let [r, g, b, a] = *pixel;
        if a == 0 || r.max(g).max(b) - r.min(g).min(b) > 12 {
            continue;
        }
        for c in &mut pixel[..3] {
            *c = ((i32::from(*c) * 5 - 185) / 4).clamp(0, 255) as u8;
        }
    }
}

#[test]
fn ink_contrast_protects_color_and_alpha() {
    let mut page = [
        90, 90, 90, 255, 230, 230, 230, 170, 200, 10, 24, 255, 10, 10, 10, 0,
    ];
    enhance_ink(&mut page);
    assert_eq!(
        page,
        [
            66, 66, 66, 255, 241, 241, 241, 170, 200, 10, 24, 255, 10, 10, 10, 0
        ]
    );
}

/// Conservative RGBA ink bounds. Leave padding and never trim more than
/// a fifth of either side, even on nearly blank pages.
pub fn white_margins(w: u32, h: u32, pixels: &[u8]) -> [u32; 4] {
    if w < 20 || h < 20 || pixels.len() as u64 != u64::from(w) * u64::from(h) * 4 {
        return [0; 4];
    }
    let mut margins = [w, h, w, h];
    for (y, row) in pixels.chunks_exact(w as usize * 4).enumerate() {
        let y = y as u32;
        let ink = |p: &[u8; 4]| p[3] > 24 && p[..3].iter().any(|&c| c < 236);
        if let Some(left) = row.as_chunks::<4>().0.iter().position(ink) {
            let right = row
                .as_chunks::<4>()
                .0
                .iter()
                .rev()
                .position(ink)
                .unwrap_or(0);
            margins[0] = margins[0].min(left as u32);
            margins[1] = margins[1].min(y);
            margins[2] = margins[2].min(right as u32);
            margins[3] = margins[3].min(h - 1 - y);
        }
    }
    if margins[0] == w {
        return [0; 4];
    }
    for (value, dimension) in margins.iter_mut().zip([w, h, w, h]) {
        *value = value
            .saturating_sub((dimension / 100).max(2))
            .min(dimension / 5);
    }
    margins
}

impl Page {
    pub fn bounds(&self, crop: bool) -> (u32, u32, u32, u32) {
        let [left, top, right, bottom] = if crop { self.margins } else { [0; 4] };
        (
            left,
            top,
            self.width - left - right,
            self.height - top - bottom,
        )
    }
}

/// The last decoded pages, so turning back is instant.
#[derive(Debug)]
pub struct PageCache {
    entries: HashMap<String, Page>,
    order: VecDeque<String>,
    capacity: usize,
    bytes: usize,
    max_bytes: usize,
}

impl Default for PageCache {
    fn default() -> Self {
        Self::with_capacity(CACHE_PAGES)
    }
}

impl PageCache {
    /// A cache of `capacity` pages, up to [`CACHE_BYTES`] of pixels.
    pub fn with_capacity(capacity: usize) -> Self {
        Self::with_limits(capacity, CACHE_BYTES)
    }

    /// A cache of `capacity` pages and `max_bytes` of pixels.
    pub fn with_limits(capacity: usize, max_bytes: usize) -> Self {
        Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
            capacity,
            bytes: 0,
            max_bytes,
        }
    }

    /// The page `entry` names, when it is still here.
    pub fn get(&mut self, entry: &str) -> Option<Page> {
        let page = self.entries.get(entry)?.clone();
        self.touch(entry);
        Some(page)
    }

    /// Keeps `page`, dropping the least recently used when full or over
    /// its byte budget. The newest page is never dropped.
    pub fn insert(&mut self, page: Page) {
        let size = page.pixels.len();
        let entry = page.entry.clone();
        self.touch(&entry);
        if let Some(old) = self.entries.insert(entry, page) {
            self.bytes = self.bytes.saturating_sub(old.pixels.len());
        }
        self.bytes += size;
        while self.entries.len() > 1
            && (self.entries.len() > self.capacity || self.bytes > self.max_bytes)
        {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            if let Some(page) = self.entries.remove(&oldest) {
                self.bytes = self.bytes.saturating_sub(page.pixels.len());
            }
        }
    }

    /// Forgets every page.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
        self.bytes = 0;
    }

    /// Marks `entry` as the most recently used.
    fn touch(&mut self, entry: &str) {
        if let Some(at) = self.order.iter().position(|name| name == entry) {
            self.order.remove(at);
        }
        self.order.push_back(entry.to_owned());
    }
}

/// The pages of one view, ready to draw.
#[derive(Debug, Clone)]
pub struct ComicPages {
    pages: Arc<Vec<Page>>,
    total: usize,
}

impl ComicPages {
    /// The pages to draw from a chapter of `total` pages.
    pub fn new(pages: Vec<Page>, total: usize) -> Self {
        Self {
            pages: Arc::new(pages),
            total,
        }
    }

    /// The pages to draw, in page order.
    pub fn pages(&self) -> &[Page] {
        &self.pages
    }

    /// How many pages the chapter has.
    pub fn total(&self) -> usize {
        self.total
    }
}

impl PartialEq for ComicPages {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.pages, &other.pages) && self.total == other.total
    }
}

/// The sizes of a chapter's pages, for laying out the strip.
#[derive(Debug, Clone)]
pub struct Sizes(Arc<Vec<(u32, u32)>>);

impl Sizes {
    /// The sizes, in page order.
    pub fn new(sizes: Vec<(u32, u32)>) -> Self {
        Self(Arc::new(sizes))
    }

    /// Stable spread boundaries in either turning direction. Never pair a
    /// landscape illustration with a neighboring portrait page.
    pub fn spread(&self, page: usize, delta: isize) -> Option<std::ops::Range<usize>> {
        let mut starts = Vec::new();
        let mut cursor = 0;
        let portrait = |i| self.0.get(i).is_some_and(|&(w, h)| w <= h);
        while cursor < self.0.len() {
            starts.push(cursor);
            cursor += if portrait(cursor) && portrait(cursor + 1) {
                2
            } else {
                1
            };
        }
        let current = starts.partition_point(|&i| i <= page).checked_sub(1)?;
        let idx = current.checked_add_signed(delta)?;
        Some(*starts.get(idx)?..starts.get(idx + 1).copied().unwrap_or(self.0.len()))
    }

    /// The sizes, in page order.
    pub fn as_slice(&self) -> &[(u32, u32)] {
        &self.0
    }
}

impl PartialEq for Sizes {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// The strip's vertical layout: where each page starts and how tall it is.
#[derive(Debug, Clone, PartialEq)]
pub struct StripLayout {
    /// Each page's top, in points from the strip's start.
    pub tops: Vec<f32>,
    /// Each page's height, in points.
    pub heights: Vec<f32>,
    /// The whole strip's height.
    pub height: f32,
    /// The gap between two pages.
    pub gap: f32,
}

impl StripLayout {
    /// The pages that intersect the window from `offset` to `offset + height`.
    pub fn visible(&self, offset: f32, height: f32) -> Vec<usize> {
        let start = offset.max(0.0);
        let end = start + height.max(0.0);
        let mut visible = Vec::new();
        for (index, top) in self.tops.iter().enumerate() {
            let bottom = top + self.heights[index];
            if bottom >= start && *top <= end {
                visible.push(index);
            }
        }
        visible
    }
}

/// The strip's layout for `sizes` fitted to `width`, with `gap` between pages.
pub fn strip_layout(sizes: &[(u32, u32)], width: f32, gap: f32) -> StripLayout {
    let mut tops = Vec::with_capacity(sizes.len());
    let mut heights = Vec::with_capacity(sizes.len());
    let mut top = 0.0;
    for (index, (page_width, page_height)) in sizes.iter().enumerate() {
        let height = if *page_width == 0 {
            width
        } else {
            width * *page_height as f32 / *page_width as f32
        };
        tops.push(top);
        heights.push(height);
        top += height;
        if index + 1 < sizes.len() {
            top += gap;
        }
    }
    StripLayout {
        tops,
        heights,
        height: top,
        gap,
    }
}

/// The size a page of `page` pixels takes in a `viewport`, fitted inside it.
pub fn fitted(page: (u32, u32), viewport: (f32, f32)) -> (f32, f32) {
    let page_width = page.0.max(1) as f32;
    let page_height = page.1.max(1) as f32;
    let scale = (viewport.0 / page_width)
        .min(viewport.1 / page_height)
        .max(0.0);
    (page_width * scale, page_height * scale)
}

/// A pan that keeps the zoomed page covering its window: no gap appears at
/// an edge, and a page smaller than the window stays centered.
pub fn clamp_pan(
    zoom: f32,
    fitted_size: (f32, f32),
    viewport: (f32, f32),
    pan: (f32, f32),
) -> (f32, f32) {
    let limit = |page: f32, window: f32, offset: f32| {
        let overflow = (page * zoom - window).max(0.0) / 2.0;
        offset.clamp(-overflow, overflow)
    };
    (
        limit(fitted_size.0, viewport.0, pan.0),
        limit(fitted_size.1, viewport.1, pan.1),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(index: usize, entry: &str) -> Page {
        Page {
            index,
            entry: entry.to_owned(),
            margins: [0; 4],
            width: 1,
            height: 1,
            pixels: Arc::from(vec![0_u8; 4]),
        }
    }

    #[test]
    fn white_edges_keep_padding_and_blank_pages() {
        let mut pixels = vec![255; 100 * 100 * 4];
        assert_eq!(white_margins(100, 100, &pixels), [0; 4]);
        for y in 10..90 {
            for x in 5..95 {
                pixels[(y * 100 + x) * 4] = 0;
            }
        }
        assert_eq!(white_margins(100, 100, &pixels), [3, 8, 3, 8]);
        pixels[0] = 0;
        assert_eq!(white_margins(100, 100, &pixels), [0, 0, 3, 8]);
    }

    #[test]
    fn landscape_spreads_are_single_and_reversible() {
        let p = (500, 800);
        let w = (1200, 800);
        let sizes = Sizes::new(vec![p, p, p, w, w, p, p, w]);
        let mut previous = None;
        for range in [0..2, 2..3, 3..4, 4..5, 5..7, 7..8] {
            for page in range.clone() {
                assert_eq!(sizes.spread(page, 0), Some(range.clone()));
                assert_eq!(sizes.spread(page, -1), previous);
            }
            previous = Some(range);
        }
        assert_eq!(sizes.spread(7, 1), None);
        assert_eq!(sizes.spread(2, 1), Some(3..4));
    }

    #[test]
    fn a_spread_shows_two_pages_and_the_last_one_alone() {
        let comic = Comic::default();
        assert_eq!(comic.visible(5), vec![0]);
        let spread = Comic {
            mode: ComicMode::Spread,
            ..Comic::default()
        };
        assert_eq!(spread.visible(5), vec![0, 1]);
        assert_eq!(spread.visible(1), vec![0], "a chapter of one page");
        let last = Comic { page: 4, ..spread };
        assert_eq!(last.visible(5), vec![4], "the odd page out");
    }

    #[test]
    fn a_turn_keeps_a_spread_aligned_and_stops_at_the_ends() {
        let mut comic = Comic {
            mode: ComicMode::Spread,
            ..Comic::default()
        };
        assert_eq!(comic.step(1, 6), Some(2));
        comic.page = 4;
        assert_eq!(comic.step(1, 6), None, "the last spread");
        assert_eq!(comic.step(-3, 6), None);
        assert_eq!(comic.step(-2, 6), Some(0));
        assert_eq!(comic.step(-1, 6), Some(2));

        let single = Comic::default();
        assert_eq!(single.step(1, 1), None);
        assert_eq!(single.step(-1, 1), None);
        assert_eq!(Comic { page: 0, ..single }.step(1, 2), Some(1));
    }

    #[test]
    fn the_last_view_starts_at_the_last_spread() {
        let single = Comic::default();
        assert_eq!(single.last_start(0), 0);
        assert_eq!(single.last_start(5), 4);
        let spread = Comic {
            mode: ComicMode::Spread,
            ..single
        };
        assert_eq!(spread.last_start(5), 3);
        assert_eq!(spread.last_start(1), 0);
    }

    #[test]
    fn a_page_is_fitted_inside_the_window_without_stretching() {
        let narrow = fitted((1000, 1500), (500.0, 400.0));
        assert!((narrow.0 - 266.6667).abs() < 0.01);
        assert!((narrow.1 - 400.0).abs() < 0.01);
        assert_eq!(fitted((2000, 1000), (500.0, 400.0)), (500.0, 250.0));
        assert_eq!(
            fitted((0, 0), (500.0, 400.0)),
            (400.0, 400.0),
            "a page of no size stays square"
        );
    }

    #[test]
    fn a_fitted_page_cannot_be_panned() {
        assert_eq!(
            clamp_pan(1.0, (500.0, 400.0), (500.0, 400.0), (30.0, -30.0)),
            (0.0, 0.0)
        );
    }

    #[test]
    fn zooming_pans_no_further_than_the_page_edges() {
        assert_eq!(
            clamp_pan(2.0, (500.0, 400.0), (500.0, 400.0), (900.0, -900.0)),
            (250.0, -200.0)
        );
        assert_eq!(
            clamp_pan(1.5, (200.0, 200.0), (500.0, 500.0), (50.0, 50.0)),
            (0.0, 0.0),
            "a page still smaller than the window is centered"
        );
    }

    #[test]
    fn zooming_out_forgets_the_pan() {
        let mut comic = Comic {
            zoom: 2.0,
            pan: (100.0, 50.0),
            ..Comic::default()
        };
        comic.zoom_to(1.0);
        assert_eq!(comic.zoom, 1.0);
        assert_eq!(comic.pan, (0.0, 0.0));
        comic.zoom_to(9.0);
        assert_eq!(comic.zoom, MAX_ZOOM);
    }

    #[test]
    fn the_cache_keeps_the_pages_used_most_recently() {
        let mut cache = PageCache::with_capacity(2);
        cache.insert(page(0, "a"));
        cache.insert(page(1, "b"));
        assert!(cache.get("a").is_some(), "a is now the newest");
        cache.insert(page(2, "c"));
        assert!(cache.get("b").is_none(), "b was the oldest");
        assert!(cache.get("a").is_some());
        assert!(cache.get("c").is_some());
        cache.clear();
        assert!(cache.get("a").is_none());
        assert!(cache.get("c").is_none());
    }

    #[test]
    fn the_cache_drops_pages_over_its_byte_budget() {
        // Each test page is four bytes of pixels.
        let mut cache = PageCache::with_limits(8, 8);
        cache.insert(page(0, "a"));
        cache.insert(page(1, "b"));
        assert!(cache.get("a").is_some());
        cache.insert(page(2, "c"));
        assert!(cache.get("b").is_none(), "the oldest goes first");
        assert!(cache.get("a").is_some());
        assert!(cache.get("c").is_some());
    }

    #[test]
    fn showing_a_page_clamps_it_to_the_chapter() {
        let mut comic = Comic::default();
        comic.open_at(9, 3);
        assert_eq!(comic.page, 2);
        comic.open_at(9, 0);
        assert_eq!(comic.page, 0);
    }

    #[test]
    fn strip_actions_follow_the_viewport_but_other_modes_keep_their_page() {
        let strip = Comic {
            mode: ComicMode::Strip,
            page: 1,
            ..Comic::default()
        };
        assert_eq!(strip.at_scroll(7).step(1, 10), Some(8));
        assert_eq!(strip.at_scroll(7).step(-1, 10), Some(6));
        assert_eq!(
            Comic {
                mode: ComicMode::Single,
                ..strip
            }
            .at_scroll(7)
            .page,
            1
        );
    }

    #[test]
    fn the_strip_stacks_pages_of_their_width() {
        let layout = strip_layout(&[(100, 150), (200, 100)], 500.0, 10.0);
        assert_eq!(layout.heights, vec![750.0, 250.0]);
        assert_eq!(layout.tops, vec![0.0, 760.0]);
        assert_eq!(layout.height, 1010.0);
        assert_eq!(layout.visible(0.0, 700.0), vec![0]);
        assert_eq!(layout.visible(700.0, 200.0), vec![0, 1]);
        assert_eq!(layout.visible(760.0, 100.0), vec![1]);
        assert_eq!(layout.visible(2000.0, 100.0), Vec::<usize>::new());
    }

    #[test]
    fn a_direction_flips_back() {
        assert_eq!(Direction::Ltr.flipped(), Direction::Rtl);
        assert_eq!(Direction::Rtl.flipped(), Direction::Ltr);
    }
}
