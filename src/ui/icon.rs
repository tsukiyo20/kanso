//! The line icons the interface draws.
//!
//! Each is inline SVG, stroked in `currentColor` so it takes the ink of the
//! control it sits in. Inline markup draws in the first frame, with no load
//! and no asset lookup.

use nsh_core::element::ImageSrc;
use nsh_core::prelude::*;

/// One icon in the interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Glyph {
    /// Novel category.
    Novel,
    /// Comic category.
    Comic,
    /// A magnifier.
    Search,
    /// A plus.
    Plus,
    /// A globe: the web source.
    Globe,
    /// Three sliders: settings.
    Sliders,
    /// A left chevron.
    ChevronLeft,
    /// A right chevron.
    ChevronRight,
    /// A chevron pointing down.
    ChevronDown,
    /// A bookmark.
    Bookmark,
    /// A checkmark.
    Check,
    /// Shelves seen from the front.
    Library,
    /// A grid of covers.
    Grid,
    /// A cross.
    Xmark,
    /// An arrow pointing right.
    ArrowRight,
    /// A laptop: a local book.
    Laptop,
    /// An ellipsis.
    More,
    /// Two arrows in a circle: multi-device sync.
    Sync,
}

impl Glyph {
    /// The SVG document of the icon.
    fn markup(self) -> &'static str {
        match self {
            Self::Novel => include_str!("../../assets/icons/novel.svg"),
            Self::Comic => include_str!("../../assets/icons/comic.svg"),
            Self::Search => include_str!("../../assets/icons/search.svg"),
            Self::Plus => include_str!("../../assets/icons/plus.svg"),
            Self::Globe => include_str!("../../assets/icons/globe.svg"),
            Self::Sliders => include_str!("../../assets/icons/sliders.svg"),
            Self::ChevronLeft => include_str!("../../assets/icons/chevron-left.svg"),
            Self::ChevronRight => include_str!("../../assets/icons/chevron-right.svg"),
            Self::ChevronDown => include_str!("../../assets/icons/chevron-down.svg"),
            Self::Bookmark => include_str!("../../assets/icons/bookmark.svg"),
            Self::Check => include_str!("../../assets/icons/check.svg"),
            Self::Library => include_str!("../../assets/icons/library.svg"),
            Self::Grid => include_str!("../../assets/icons/grid.svg"),
            Self::Xmark => include_str!("../../assets/icons/xmark.svg"),
            Self::ArrowRight => include_str!("../../assets/icons/arrow-right.svg"),
            Self::Laptop => include_str!("../../assets/icons/laptop.svg"),
            Self::More => include_str!("../../assets/icons/more.svg"),
            Self::Sync => include_str!("../../assets/icons/sync.svg"),
        }
    }
}

/// `glyph`, `size` points across, in `color`.
pub fn icon(glyph: Glyph, size: f32, color: AdaptiveColor) -> Svg {
    svg(ImageSrc::svg_markup(glyph.markup()))
        .w(px(size))
        .h(px(size))
        .text_color(color)
}
