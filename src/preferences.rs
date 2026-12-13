//! The reader's own choices: the language the app speaks and the light it
//! is read in. Both are remembered in the library database.
//!
//! [`Language`], [`AppearanceMode`] and [`ViewMode`] hold the reader's choices;
//! applying one calls NSH, which updates every view that reads `t!`, an
//! adaptive color or the library's view.

use nsh_core::platform::Locale;
use nsh_core::prelude::*;

/// The language the app speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Language {
    /// The language of the system, when the app has translations for it.
    #[default]
    System,
    /// English.
    English,
    /// Simplified Chinese.
    Chinese,
    /// Traditional Chinese.
    TraditionalChinese,
}

impl Language {
    /// Every choice, in the order the settings offer them.
    pub const ALL: [Self; 4] = [
        Self::System,
        Self::English,
        Self::Chinese,
        Self::TraditionalChinese,
    ];

    /// The key the choice is saved under.
    pub fn key(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::English => "en",
            Self::Chinese => "zh",
            Self::TraditionalChinese => "zh-Hant",
        }
    }

    /// The choice saved as `key`, if it is one this app knows.
    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "system" => Some(Self::System),
            "en" => Some(Self::English),
            "zh" | "zh-CN" | "zh-Hans" => Some(Self::Chinese),
            "zh-Hant" | "zh-TW" | "zh-HK" => Some(Self::TraditionalChinese),
            _ => None,
        }
    }

    /// Makes the app speak this language.
    pub fn apply(self) {
        match self {
            Self::System => set_locale(None),
            Self::English => set_locale(Some(Locale::parse("en").expect("a language tag"))),
            Self::Chinese => set_locale(Some(Locale::parse("zh-CN").expect("a language tag"))),
            Self::TraditionalChinese => {
                set_locale(Some(Locale::parse("zh-Hant").expect("a language tag")))
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShelfFinish {
    #[default]
    Paper,
    Walnut,
    Oak,
    Aluminum,
    Acrylic,
}
impl ShelfFinish {
    const ALL: [Self; 5] = [
        Self::Paper,
        Self::Walnut,
        Self::Oak,
        Self::Aluminum,
        Self::Acrylic,
    ];
    pub fn key(self) -> &'static str {
        ["paper", "walnut", "oak", "aluminum", "acrylic"][self as usize]
    }
    pub fn from_key(value: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|f| f.key() == value)
            .unwrap_or_default()
    }
    pub fn next(self) -> Self {
        Self::ALL[(self as usize + 1) % Self::ALL.len()]
    }
}
#[test]
fn shelf_finishes_round_trip_and_cycle() {
    let mut current = ShelfFinish::default();
    for i in 0..5 {
        assert_eq!(current, ShelfFinish::ALL[i]);
        assert_eq!(ShelfFinish::from_key(current.key()), current);
        current = current.next();
    }
    assert_eq!(current, ShelfFinish::Paper);
}

/// How the library's books are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ViewMode {
    /// A large cover, the note column and a flat cover index.
    #[default]
    Catalog,
    /// A flat, isometric shelf of the same books.
    Shelf,
}

impl ViewMode {
    /// Every view, in the order the switch offers them.
    pub const ALL: [Self; 2] = [Self::Catalog, Self::Shelf];

    /// The key the view is saved under.
    pub fn key(self) -> &'static str {
        match self {
            Self::Catalog => "catalog",
            Self::Shelf => "shelf",
        }
    }

    /// The view saved as `key`, if it is one this app knows.
    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "catalog" => Some(Self::Catalog),
            "shelf" => Some(Self::Shelf),
            _ => None,
        }
    }
}

/// The light the app is drawn in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AppearanceMode {
    /// Follow the system.
    #[default]
    System,
    /// Always light.
    Light,
    /// Always dark.
    Dark,
}

impl AppearanceMode {
    /// Every choice, in the order the settings offer them.
    pub const ALL: [Self; 3] = [Self::System, Self::Light, Self::Dark];

    /// The key the choice is saved under.
    pub fn key(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    /// The choice saved as `key`, if it is one this app knows.
    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "system" => Some(Self::System),
            "light" => Some(Self::Light),
            "dark" => Some(Self::Dark),
            _ => None,
        }
    }

    /// Makes the app draw in this appearance.
    pub fn apply(self) {
        match self {
            Self::System => set_color_scheme(Appearance::System),
            Self::Light => set_color_scheme(Appearance::Light),
            Self::Dark => set_color_scheme(Appearance::Dark),
        }
    }
}

/// The novel reader's line-height rhythm.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineSpacing {
    /// Tighter column for dense reading (`1.65×`).
    Compact,
    /// Balanced Apple Books rhythm (`1.88×`).
    #[default]
    Standard,
    /// Generous airy spacing (`2.15×`).
    Relaxed,
}

impl LineSpacing {
    /// Every choice, in the order the `Aa` popover offers them.
    pub const ALL: [Self; 3] = [Self::Compact, Self::Standard, Self::Relaxed];

    /// Line height multiplier relative to the prose font size.
    pub fn multiplier(self) -> f32 {
        match self {
            Self::Compact => 1.65,
            Self::Standard => 1.88,
            Self::Relaxed => 2.15,
        }
    }

    /// The key the spacing is saved under.
    pub fn key(self) -> &'static str {
        match self {
            Self::Compact => "compact",
            Self::Standard => "standard",
            Self::Relaxed => "relaxed",
        }
    }

    /// The spacing saved as `key`, if known.
    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "compact" => Some(Self::Compact),
            "standard" => Some(Self::Standard),
            "relaxed" => Some(Self::Relaxed),
            _ => None,
        }
    }
}

/// The novel reader's page paper tint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ReaderPaper {
    /// Eye-friendly warm paper (`#FAF9F5` light / `#1C1C1E` dark).
    #[default]
    Warm,
    /// Pure crisp white (`#FFFFFF` light / `#161618` dark).
    White,
    /// Classic warm parchment (`#F4ECD8` light / `#24201A` dark).
    Sepia,
    /// Always-dark night sheet (`#1C1C1E`), even in light mode.
    Night,
}

impl ReaderPaper {
    /// Every paper option offered in the `Aa` popover.
    pub const ALL: [Self; 4] = [Self::Warm, Self::White, Self::Sepia, Self::Night];

    /// The key the paper choice is saved under.
    pub fn key(self) -> &'static str {
        match self {
            Self::Warm => "warm",
            Self::White => "white",
            Self::Sepia => "sepia",
            Self::Night => "night",
        }
    }

    /// The paper saved as `key`, if known.
    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "warm" => Some(Self::Warm),
            "white" => Some(Self::White),
            "sepia" => Some(Self::Sepia),
            "night" => Some(Self::Night),
            _ => None,
        }
    }
}

/// Minimum, default and maximum prose font sizes in points.
pub const FONT_SIZE_MIN: f32 = 14.0;
pub const FONT_SIZE_DEFAULT: f32 = 18.0;
pub const FONT_SIZE_MAX: f32 = 26.0;
pub const FONT_SIZE_STEP: f32 = 2.0;

/// Clamps and rounds a persisted prose font size.
pub fn parse_font_size(raw: &str) -> Option<f32> {
    let parsed: f32 = raw.trim().parse().ok()?;
    if !parsed.is_finite() {
        return None;
    }
    Some(parsed.clamp(FONT_SIZE_MIN, FONT_SIZE_MAX).round())
}

/// Saved proportions of a single book. The serialized form uses stable
/// preference keys so that choices survive language changes.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct LayoutProfile(pub f32, pub LineSpacing, pub ReaderPaper);
impl LayoutProfile {
    pub const PROSE: Self = Self(20., LineSpacing::Relaxed, ReaderPaper::Warm);
    pub const DENSE: Self = Self(16., LineSpacing::Compact, ReaderPaper::White);
    pub const NIGHT: Self = Self(19., LineSpacing::Standard, ReaderPaper::Night);
    pub fn encode(self) -> String {
        format!("{}/{}/{}", self.0, self.1.key(), self.2.key())
    }
    pub fn decode(key: &str) -> Option<Self> {
        let mut parts = key.split('/');
        Some(Self(
            parse_font_size(parts.next()?)?,
            LineSpacing::from_key(parts.next()?)?,
            ReaderPaper::from_key(parts.next()?)?,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profiles_restore_size_spacing_and_paper() {
        for profile in [
            LayoutProfile::PROSE,
            LayoutProfile::DENSE,
            LayoutProfile::NIGHT,
        ] {
            assert_eq!(LayoutProfile::decode(&profile.encode()), Some(profile));
        }
        assert_eq!(LayoutProfile::decode("x/y/z"), None);
    }

    #[test]
    fn every_choice_survives_its_saved_key() {
        for language in Language::ALL {
            assert_eq!(Language::from_key(language.key()), Some(language));
        }
        for appearance in AppearanceMode::ALL {
            assert_eq!(AppearanceMode::from_key(appearance.key()), Some(appearance));
        }
        for view in ViewMode::ALL {
            assert_eq!(ViewMode::from_key(view.key()), Some(view));
        }
        for spacing in LineSpacing::ALL {
            assert_eq!(LineSpacing::from_key(spacing.key()), Some(spacing));
        }
        for paper in ReaderPaper::ALL {
            assert_eq!(ReaderPaper::from_key(paper.key()), Some(paper));
        }
        assert_eq!(parse_font_size("20"), Some(20.0));
        assert_eq!(parse_font_size("99"), Some(FONT_SIZE_MAX));
        assert_eq!(parse_font_size("8"), Some(FONT_SIZE_MIN));
        assert_eq!(Language::from_key("zh-CN"), Some(Language::Chinese));
        assert_eq!(AppearanceMode::from_key("sepia"), None);
        assert_eq!(ViewMode::from_key("grid"), None);
    }
}
