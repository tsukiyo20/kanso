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
    /// A raised surface: the reader's page, a card.
    pub card: AdaptiveColor,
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
    /// The shelf's back panel.
    pub shelf: AdaptiveColor,
}

/// The palette.
pub const PALETTE: Palette = Palette {
    paper: tone(0xf7f2e7, 0x12110f),
    card: tone(0xfffdf8, 0x1b1917),
    ink: tone(0x211e1a, 0xede7da),
    muted: tone(0x6e6559, 0x9a917f),
    faint: tone(0x9a8f7e, 0x6b6458),
    line: tone(0xe0d6c4, 0x2c2823),
    accent: tone(0xb04a33, 0xe2795e),
    on_accent: tone(0xfff8ef, 0x1b0e09),
    shelf: tone(0xefe7d8, 0x171512),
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
