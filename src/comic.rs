//! Comic reading: which pages a view shows, how big they are, and the
//! pixels decoded so far.
//!
//! A comic page is a picture, not text: the reader lays it out to fit the
//! window, zooms and pans it, and shows one page, a spread or a continuous
//! strip of them. Decoding a page is slow enough to block, so pages are
//! decoded on a background thread and the few last ones are kept: turning
//! back should not decode again.

mod panels;

pub use panels::{PanelRect, detect_panels, ordered_panels};

use std::collections::{BTreeSet, HashMap, VecDeque};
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

    fn key(self) -> &'static str {
        match self {
            Self::Single => "single",
            Self::Spread => "spread",
            Self::Strip => "strip",
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.key() == key)
    }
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
    /// Whether a spread shows the first portrait page (the cover) alone, so
    /// the facing pages after it pair as a printed volume does.
    pub cover: bool,
    /// Guided Panel View: steps through detected comic panels one frame at a time.
    pub guided: bool,
    /// Active panel index on the current page when [`Self::guided`] is enabled.
    pub panel: usize,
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
            cover: false,
            guided: false,
            panel: 0,
            mode: ComicMode::Single,
            direction: Direction::Ltr,
            page: 0,
            zoom: 1.0,
            pan: (0.0, 0.0),
        }
    }
}

impl Comic {
    /// The reading preferences a book remembers: mode, direction, crop, ink,
    /// cover pairing and guided panel view. The place is not included.
    pub fn preferences_key(&self) -> String {
        let flag = |on: bool| if on { "1" } else { "0" };
        format!(
            "{},{},{},{},{},{}",
            self.mode.key(),
            match self.direction {
                Direction::Ltr => "ltr",
                Direction::Rtl => "rtl",
            },
            flag(self.crop),
            flag(self.ink),
            flag(self.cover),
            flag(self.guided),
        )
    }

    /// Applies preferences saved by [`Self::preferences_key`]; unknown or
    /// missing fields keep their current value.
    pub fn apply_preferences(&mut self, saved: &str) {
        let mut fields = saved.split(',');
        if let Some(mode) = fields.next().and_then(ComicMode::from_key) {
            self.mode = mode;
        }
        match fields.next() {
            Some("rtl") => self.direction = Direction::Rtl,
            Some("ltr") => self.direction = Direction::Ltr,
            _ => {}
        }
        for flag in [
            &mut self.crop,
            &mut self.ink,
            &mut self.cover,
            &mut self.guided,
        ] {
            match fields.next() {
                Some("1") => *flag = true,
                Some("0") => *flag = false,
                _ => {}
            }
        }
    }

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
    /// Detected panel frames in normalized `[0.0, 1.0]` coordinates.
    pub panels: Vec<PanelRect>,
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
        let margins = if crop { self.margins } else { [0; 4] };
        self.bounds_with(margins)
    }

    /// The visible rectangle `(x, y, width, height)` once `margins`
    /// (left, top, right, bottom) are trimmed.
    pub fn bounds_with(&self, margins: [u32; 4]) -> (u32, u32, u32, u32) {
        let [left, top, right, bottom] = margins;
        (
            left,
            top,
            self.width.saturating_sub(left + right).max(1),
            self.height.saturating_sub(top + bottom).max(1),
        )
    }
}

/// Margins to trim from each page of a view, in reading order on screen
/// (left page first). Facing pages share their top and bottom trim so they
/// stay level, and a linked spread keeps its inner edges so the artwork
/// still meets at the gutter.
pub fn view_margins(pages: &[&Page], crop: bool, linked: bool) -> Vec<[u32; 4]> {
    if !crop {
        return vec![[0; 4]; pages.len()];
    }
    let mut margins: Vec<[u32; 4]> = pages.iter().map(|page| page.margins).collect();
    if margins.len() == 2 {
        let top = margins[0][1].min(margins[1][1]);
        let bottom = margins[0][3].min(margins[1][3]);
        for side in &mut margins {
            side[1] = top;
            side[3] = bottom;
        }
        if linked {
            margins[0][2] = 0;
            margins[1][0] = 0;
        }
    }
    margins
}

/// Samples taken along each vertical page edge.
const EDGE_SAMPLES: usize = 32;

/// What the outer columns of a page look like: a luminance profile down
/// each side and how much of it carries ink. Enough to tell whether two
/// facing pages are the halves of one picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Edges {
    /// Mean luminance down the left edge, top to bottom.
    pub left: [u8; EDGE_SAMPLES],
    /// Mean luminance down the right edge, top to bottom.
    pub right: [u8; EDGE_SAMPLES],
}

/// Reads the edge profiles of a straight RGBA page.
pub fn page_edges(w: u32, h: u32, pixels: &[u8]) -> Option<Edges> {
    let (w, h) = (w as usize, h as usize);
    if w < 8 || h < EDGE_SAMPLES || pixels.len() != w * h * 4 {
        return None;
    }
    // A band a few pixels wide, so a one-pixel scanner line is ignored.
    let band = (w / 200).clamp(2, 6);
    let column = |xs: std::ops::Range<usize>| {
        let mut profile = [0_u8; EDGE_SAMPLES];
        for (bin, slot) in profile.iter_mut().enumerate() {
            let (y0, y1) = (bin * h / EDGE_SAMPLES, (bin + 1) * h / EDGE_SAMPLES);
            let mut sum = 0_u64;
            let mut count = 0_u64;
            for y in y0..y1 {
                for x in xs.clone() {
                    let at = (y * w + x) * 4;
                    let [r, g, b, a] = [pixels[at], pixels[at + 1], pixels[at + 2], pixels[at + 3]];
                    // Transparent pixels read as paper.
                    let luma =
                        (u32::from(r) * 299 + u32::from(g) * 587 + u32::from(b) * 114) / 1000;
                    let luma = (luma * u32::from(a) + 255 * (255 - u32::from(a))) / 255;
                    sum += u64::from(luma);
                    count += 1;
                }
            }
            *slot = (sum / count.max(1)) as u8;
        }
        profile
    };
    Some(Edges {
        left: column(0..band),
        right: column(w - band..w),
    })
}

/// Whether `first` and `second` (consecutive pages, in reading order) are
/// the two halves of one picture: both inner edges carry artwork and the
/// artwork lines up across the gutter.
pub fn seam_linked(first: &Edges, second: &Edges, direction: Direction) -> bool {
    // Left to right, the first page sits on the left; right to left, on
    // the right. Either way their inner edges face each other.
    let (a, b) = match direction {
        Direction::Ltr => (&first.right, &second.left),
        Direction::Rtl => (&first.left, &second.right),
    };
    let inked = |edge: &[u8; EDGE_SAMPLES]| edge.iter().filter(|&&v| v < 220).count();
    // A page with a paper margin at its gutter is a page of its own.
    if inked(a) * 2 < EDGE_SAMPLES || inked(b) * 2 < EDGE_SAMPLES {
        return false;
    }
    // Flat edges (a black flashback border on both pages, say) say nothing
    // about whether one picture continues: only structure that lines up does.
    let range = |edge: &[u8; EDGE_SAMPLES]| {
        edge.iter().max().copied().unwrap_or(0) - edge.iter().min().copied().unwrap_or(0)
    };
    if range(a).max(range(b)) < 24 {
        return false;
    }
    let diff: u32 = a
        .iter()
        .zip(b)
        .map(|(&x, &y)| u32::from(x.abs_diff(y)))
        .sum();
    diff / EDGE_SAMPLES as u32 <= 22
}

/// The first index of every consecutive pair of portrait pages whose
/// artwork continues across the gutter, from the edges known so far.
pub fn linked_pairs(
    sizes: &[(u32, u32)],
    edges: &HashMap<usize, Edges>,
    direction: Direction,
) -> BTreeSet<usize> {
    let portrait = |i: usize| sizes.get(i).is_some_and(|&(w, h)| w <= h);
    (0..sizes.len().saturating_sub(1))
        .filter(|&i| portrait(i) && portrait(i + 1))
        .filter(|&i| match (edges.get(&i), edges.get(&(i + 1))) {
            (Some(a), Some(b)) => seam_linked(a, b, direction),
            _ => false,
        })
        .collect()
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

/// The sizes of a chapter's pages, for laying out the strip, and the rules
/// that pair them into spreads.
#[derive(Debug, Clone)]
pub struct Sizes {
    sizes: Arc<Vec<(u32, u32)>>,
    cover: bool,
    linked: Arc<BTreeSet<usize>>,
}

impl Sizes {
    /// The sizes, in page order.
    pub fn new(sizes: Vec<(u32, u32)>) -> Self {
        Self {
            sizes: Arc::new(sizes),
            cover: false,
            linked: Arc::new(BTreeSet::new()),
        }
    }

    /// The same sizes paired with the cover alone (or not) and with the
    /// linked pairs kept together.
    pub fn with_rules(&self, cover: bool, linked: BTreeSet<usize>) -> Self {
        Self {
            sizes: self.sizes.clone(),
            cover,
            linked: Arc::new(linked),
        }
    }

    /// Whether pages `first` and `first + 1` are halves of one picture.
    pub fn is_linked(&self, first: usize) -> bool {
        self.linked.contains(&first)
    }

    /// Stable spread boundaries in either turning direction. Never pair a
    /// landscape illustration with a neighboring portrait page, show the
    /// cover alone when asked, and never split a picture that runs across
    /// two pages: a single page goes alone first so its halves face.
    pub fn spread(&self, page: usize, delta: isize) -> Option<std::ops::Range<usize>> {
        let total = self.sizes.len();
        if page >= total {
            return None;
        }
        let mut starts = Vec::new();
        let mut cursor = 0;
        let portrait = |i| self.sizes.get(i).is_some_and(|&(w, h)| w <= h);
        while cursor < total {
            starts.push(cursor);
            let cover = self.cover && cursor == 0 && portrait(0) && total > 2;
            let mut pair = !cover && portrait(cursor) && portrait(cursor + 1);
            if pair && !self.linked.contains(&cursor) && self.linked.contains(&(cursor + 1)) {
                pair = false;
            }
            cursor += if pair { 2 } else { 1 };
        }
        let current = starts.partition_point(|&i| i <= page).checked_sub(1)?;
        let idx = current.checked_add_signed(delta)?;
        Some(*starts.get(idx)?..starts.get(idx + 1).copied().unwrap_or(total))
    }

    /// The sizes, in page order.
    pub fn as_slice(&self) -> &[(u32, u32)] {
        &self.sizes
    }
}

impl PartialEq for Sizes {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.sizes, &other.sizes)
            && self.cover == other.cover
            && self.linked == other.linked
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
mod tests;
