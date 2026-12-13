//! Kanso's look: Apple HIG system surfaces, `systemBlue` accents, and a quiet
//! warm paper sheet reserved for reading prose.
//!
//! Every color is adaptive, resolved from `theme.json`, so the platform
//! switches light and dark appearances cleanly across macOS, Windows and Linux.

use nsh_base::theme as theme_source;
use nsh_core::prelude::*;

/// The face novels are set in: a serif CJK subset shipped with the app.
pub const BOOK: FontAsset = asset!("fonts/KansoSerifSC-Regular.woff2");

/// Sidebar brand mark for Light appearance (dark obsidian tile, white silhouette).
pub const BRAND_DARK: ImageAsset = asset!("brand-dark.png");

/// Sidebar brand mark for Dark appearance (warm paper tile, ink silhouette).
pub const BRAND_LIGHT: ImageAsset = asset!("brand-light.png");

/// The reader's font list: the bundled face, and the system serif for the
/// characters the subset leaves out.
pub fn book_family() -> &'static str {
    static FAMILY: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    FAMILY.get_or_init(|| format!("{}, serif", BOOK.family))
}

/// Accept a single installed family name, retaining the bundled fallback.
pub fn clean_family(name: &str) -> String {
    name.split(',')
        .next()
        .unwrap_or_default()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(80)
        .collect()
}
pub fn prose_family(name: &str) -> String {
    if name.is_empty() {
        book_family().to_owned()
    } else {
        format!("{name}, {}", book_family())
    }
}

#[test]
fn custom_family_always_keeps_the_book_face() {
    assert_eq!(clean_family("  Songti  SC, Arial"), "Songti SC");
    assert_eq!(prose_family(""), book_family());
    assert!(prose_family("宋体").ends_with(book_family()));
}

/// Display type: Apple's New York, with Songti for CJK, and the book face
/// as the last resort.
pub fn display_family() -> &'static str {
    "New York, Songti SC, Kanso Serif SC, serif"
}

/// Archive codes, counts and progress numerals.
pub fn mono_family() -> &'static str {
    "SF Mono, Menlo, monospace"
}

/// Every color Kanso draws with, by semantic role.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    /// The page behind everything.
    pub paper: AdaptiveColor,
    /// A raised surface: a card or grouped list.
    pub card: AdaptiveColor,
    /// A recessed fill: search, segmented controls.
    pub well: AdaptiveColor,
    /// The selected row of a list, or a hovered control.
    pub selection: AdaptiveColor,
    /// The text.
    pub ink: AdaptiveColor,
    /// Supporting text: authors, counts, hints.
    pub muted: AdaptiveColor,
    /// The quietest text that must still be read.
    pub faint: AdaptiveColor,
    /// Barely there: version numbers, disabled marks.
    pub quiet: AdaptiveColor,
    /// Borders and rules.
    pub line: AdaptiveColor,
    /// A rule that should be seen.
    pub line_strong: AdaptiveColor,
    /// The one accent: Apple `systemBlue` for links, primary CTAs, focus rings
    /// and reading progress.
    pub accent: AdaptiveColor,
    /// Text drawn on the accent.
    pub on_accent: AdaptiveColor,
    /// Warm, eye-friendly paper reserved for the novel reader's page card.
    pub reading_paper: AdaptiveColor,
    /// The recessed back of a shelf scene, and quiet fills.
    pub shelf: AdaptiveColor,
    /// The resting spine fill of the archive shelf.
    pub shelf_mid: AdaptiveColor,
    /// The shadowed lip / cap edge of the archive shelf.
    pub shelf_edge: AdaptiveColor,
}

/// The app's palette, resolved from the theme the platform loaded.
///
/// The hex values live in `theme.json`; no screen defines a color of its
/// own. The custom roles (`selection`, `faint`, `quiet`, `line-strong`,
/// `reading-paper`, `shelf`, `shelf-mid`, `shelf-edge`) are app tokens added
/// to that file, so an embedding host can retheme the whole app.
pub fn palette() -> Palette {
    let theme = theme_source();
    let color = |name: &str, fallback: AdaptiveColor| theme.color(name).unwrap_or(fallback);
    Palette {
        paper: theme.background,
        card: theme.card,
        well: theme.secondary,
        selection: color("selection", theme.accent),
        ink: theme.foreground,
        muted: theme.muted_foreground,
        faint: color("faint", theme.muted_foreground),
        quiet: color("quiet", theme.muted_foreground),
        line: theme.border,
        line_strong: color("line-strong", theme.border),
        accent: theme.ring,
        on_accent: theme.primary_foreground,
        reading_paper: color("reading-paper", theme.card),
        shelf: color("shelf", theme.background),
        shelf_mid: color("shelf-mid", theme.secondary),
        shelf_edge: color("shelf-edge", theme.border),
    }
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
        assert_eq!(BOOK.family, "Kanso Serif SC");
        assert_eq!(book_family(), "Kanso Serif SC, serif");
    }

    #[test]
    fn a_binding_is_stable() {
        assert_eq!(binding("纸上的灯"), binding("纸上的灯"));
        assert_eq!(cover_tint("纸上的灯"), binding("纸上的灯").background());
    }
}
