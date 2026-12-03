//! Sukima's look: milk paper, black ink, and one sage mark.
//!
//! The palette is deliberately small. Controls, labels and rules recede;
//! the books, their covers and the one accent are what the eye should find.
//! Every color is adaptive, so the platform switches it with the appearance
//! without a render.

use nsh_core::prelude::*;

/// The face novels are set in: a serif CJK subset shipped with the app.
pub const BOOK: FontAsset = asset!("fonts/SukimaSerifSC-Regular.woff2");

/// The reader's font list: the bundled face, and the system serif for the
/// characters the subset leaves out.
pub fn book_family() -> &'static str {
    static FAMILY: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    FAMILY.get_or_init(|| format!("{}, serif", BOOK.family))
}

/// Display type: Apple's New York, with Songti for CJK, and the book face
/// as the last resort.
pub fn display_family() -> &'static str {
    "New York, Songti SC, Sukima Serif SC, serif"
}

/// Archive codes, counts and progress numerals.
pub fn mono_family() -> &'static str {
    "SF Mono, Menlo, monospace"
}

/// A color for each appearance.
const fn tone(light: u32, dark: u32) -> AdaptiveColor {
    AdaptiveColor {
        light: rgb(light).to_hsla(),
        dark: rgb(dark).to_hsla(),
    }
}

/// A translucent color for each appearance.
const fn veil(light: u32, dark: u32) -> AdaptiveColor {
    AdaptiveColor {
        light: rgba(light).to_hsla(),
        dark: rgba(dark).to_hsla(),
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
    /// A recessed fill: search, segmented controls.
    pub well: AdaptiveColor,
    /// The selected row of a list, or a hovered control.
    pub selection: AdaptiveColor,
    /// The text.
    pub ink: AdaptiveColor,
    /// Supporting text: authors, counts, hints.
    pub muted: AdaptiveColor,
    /// The quietest text.
    pub faint: AdaptiveColor,
    /// Barely there: version numbers, disabled marks.
    pub quiet: AdaptiveColor,
    /// Borders and rules.
    pub line: AdaptiveColor,
    /// A rule that should be seen.
    pub line_strong: AdaptiveColor,
    /// The one accent: links, the focus ring, the reader's place.
    pub accent: AdaptiveColor,
    /// Text drawn on the accent.
    pub on_accent: AdaptiveColor,
    /// The recessed back of a shelf scene, and quiet fills.
    pub shelf: AdaptiveColor,
    /// The face of the plinth.
    pub shelf_mid: AdaptiveColor,
    /// The shadowed lip of the plinth.
    pub shelf_edge: AdaptiveColor,
}

/// The palette.
pub const PALETTE: Palette = Palette {
    paper: tone(0xf4f3ef, 0x191919),
    sidebar: tone(0xf0efea, 0x1d1d1d),
    card: tone(0xfbfaf6, 0x212120),
    well: tone(0xf0eee6, 0x292925),
    selection: tone(0xe9e7df, 0x2a2a26),
    ink: tone(0x181816, 0xf2f1ec),
    muted: tone(0x55554f, 0xb7b5ad),
    faint: tone(0x87867e, 0x8b8982),
    quiet: tone(0xaaa89e, 0x65635d),
    line: veil(0x1818161f, 0xf2f1ec1f),
    line_strong: veil(0x1818163d, 0xf2f1ec3d),
    accent: tone(0x61766a, 0xa2b5a7),
    on_accent: tone(0xfbfaf6, 0x191919),
    shelf: tone(0xf4f3ef, 0x191919),
    shelf_mid: tone(0xf0eee6, 0x2d2d2a),
    shelf_edge: tone(0xe4e1d6, 0x3a3a36),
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

/// Which quiet binding a book without cover art is given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Binding {
    /// Near black, like a night edition.
    Night,
    /// Warm paper.
    Paper,
    /// Blue grey.
    Slate,
    /// Pale mist.
    Mist,
    /// Dark lacquer.
    Lacquer,
    /// Stone.
    Stone,
}

impl Binding {
    /// The binding's paper or cloth.
    pub fn background(self) -> Rgba {
        match self {
            Self::Night => rgb(0x171719),
            Self::Paper => rgb(0xf2f0eb),
            Self::Slate => rgb(0x2a303a),
            Self::Mist => rgb(0xdfe3e5),
            Self::Lacquer => rgb(0x1e2228),
            Self::Stone => rgb(0xe9e6e0),
        }
    }

    /// The ink stamped on it.
    pub fn ink(self) -> Rgba {
        match self {
            Self::Night | Self::Slate | Self::Lacquer => rgb(0xf4f2ec),
            Self::Paper | Self::Mist | Self::Stone => rgb(0x19191b),
        }
    }
}

/// The binding `seed` is given: the same book keeps its binding.
pub fn binding(seed: &str) -> Binding {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in seed.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    match hash % 6 {
        0 => Binding::Night,
        1 => Binding::Paper,
        2 => Binding::Slate,
        3 => Binding::Mist,
        4 => Binding::Lacquer,
        _ => Binding::Stone,
    }
}

/// A stable cover color for `seed`: the same book keeps its color.
pub fn cover_tint(seed: &str) -> Rgba {
    binding(seed).background()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_book_face_is_the_family_the_reader_names() {
        assert_eq!(BOOK.family, "Sukima Serif SC");
        assert_eq!(book_family(), "Sukima Serif SC, serif");
    }

    #[test]
    fn a_binding_is_stable() {
        assert_eq!(binding("纸上的灯"), binding("纸上的灯"));
        assert_eq!(cover_tint("纸上的灯"), binding("纸上的灯").background());
    }
}
