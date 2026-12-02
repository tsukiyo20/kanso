//! Sukima's look: warm paper, ink, and one vermilion accent.
//!
//! Colors are adaptive, so the platform switches them with the appearance
//! without a render. The palette is small on purpose: a reader should not
//! compete with what it shows.

use nsh_core::prelude::*;

/// The face novels are set in: a serif CJK subset shipped with the app.
pub const BOOK: FontAsset = asset!("fonts/SukimaSerifSC-Regular.woff2");

/// The reader's font list: the bundled face, and the system serif for the
/// characters the subset leaves out.
pub fn book_family() -> &'static str {
    static FAMILY: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    FAMILY.get_or_init(|| format!("{}, serif", BOOK.family))
}

/// A color for each appearance.
const fn tone(light: u32, dark: u32) -> AdaptiveColor {
    AdaptiveColor {
        light: rgb(light).to_hsla(),
        dark: rgb(dark).to_hsla(),
    }
}

/// Every color Sukima draws with.
pub struct Palette {
    /// The page behind everything.
    pub paper: AdaptiveColor,
    /// The navigation rail beside the shelf.
    pub sidebar: AdaptiveColor,
    /// A raised surface: the reader's page, a card.
    pub card: AdaptiveColor,
    /// The selected row of a list, or a hovered control.
    pub selection: AdaptiveColor,
    /// The text.
    pub ink: AdaptiveColor,
    /// Supporting text: authors, counts, hints.
    pub muted: AdaptiveColor,
    /// The quietest text.
    pub faint: AdaptiveColor,
    /// Borders and rules.
    pub line: AdaptiveColor,
    /// The one accent: links, the import button, the reader's marker.
    pub accent: AdaptiveColor,
    /// Text drawn on the accent.
    pub on_accent: AdaptiveColor,
    /// The recessed back of the shelf, and quiet fills.
    pub shelf: AdaptiveColor,
    /// The cabinet's wood.
    pub wood: AdaptiveColor,
    /// The lit top of a shelf board.
    pub wood_top: AdaptiveColor,
    /// The shadowed front edge of a shelf board.
    pub wood_edge: AdaptiveColor,
    /// The cut edge of a book's pages.
    pub pages: AdaptiveColor,
    /// Stamped details: a small rule, an edition mark.
    pub gold: AdaptiveColor,
}

/// The palette.
pub const PALETTE: Palette = Palette {
    paper: tone(0xf5f2ec, 0x0e0e10),
    sidebar: tone(0xece7de, 0x141416),
    card: tone(0xfffdfa, 0x1b1b1e),
    selection: tone(0xe5ded2, 0x29292d),
    ink: tone(0x1d1c19, 0xf2eee5),
    muted: tone(0x6f6a61, 0xa39d92),
    faint: tone(0x9b9488, 0x706c63),
    line: tone(0xded7ca, 0x2d2c2a),
    accent: tone(0xb3472f, 0xe37a5f),
    on_accent: tone(0xfffaf3, 0x1a0d08),
    shelf: tone(0xe9e2d6, 0x1d1a16),
    wood: tone(0xc7a47b, 0x4a3728),
    wood_top: tone(0xdfc5a0, 0x5f4731),
    wood_edge: tone(0xa07c54, 0x2c2017),
    pages: tone(0xefe6d2, 0xcfc6b2),
    gold: tone(0xa9854d, 0xb08a54),
};

/// The app's palette.
pub fn palette() -> &'static Palette {
    &PALETTE
}

/// A color that draws nothing, where a color of the palette is expected.
pub fn clear() -> AdaptiveColor {
    AdaptiveColor {
        light: transparent_black(),
        dark: transparent_black(),
    }
}

/// Cover tints for books without cover art, dark enough for light type.
const COVER_TINTS: [u32; 8] = [
    0x8c4a3f, 0x3f5566, 0x6b5a3f, 0x44604d, 0x5a4a6b, 0x7a5a4a, 0x4a5a6b, 0x6b4a55,
];

/// A stable cover color for `seed`: the same book keeps its color.
pub fn cover_tint(seed: &str) -> Rgba {
    // FNV-1a: small, stable across runs, and good enough for a color.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in seed.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    let index = (hash % COVER_TINTS.len() as u64) as usize;
    rgb(COVER_TINTS[index])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_book_face_is_the_family_the_reader_names() {
        assert_eq!(BOOK.family, "Sukima Serif SC");
        assert_eq!(book_family(), "Sukima Serif SC, serif");
    }
}
