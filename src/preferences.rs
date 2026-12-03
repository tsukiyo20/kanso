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

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(Language::from_key("zh-CN"), Some(Language::Chinese));
        assert_eq!(AppearanceMode::from_key("sepia"), None);
        assert_eq!(ViewMode::from_key("grid"), None);
    }
}
