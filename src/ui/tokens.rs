//! The scales and surfaces of Sukima's UI.
//!
//! Colors are resolved from the theme tokens in `theme.json`; the app-only
//! roles live there too. The spacing, type, radius and motion scales below
//! are the only steps screens should use. A literal point value is reserved
//! for content geometry (a cover, a window minimum) or a physical boundary.

use nsh_core::prelude::*;

pub use crate::theme::{clear, display_family, mono_family, palette};

/// Spacing relationships: optical, parts, controls, groups, sections.
pub mod space {
    /// Parts of one control.
    pub const XS: f32 = 4.0;
    /// Closely related controls.
    pub const SM: f32 = 8.0;
    /// A content group.
    pub const MD: f32 = 12.0;
    /// Groups in one section, and panel inset.
    pub const LG: f32 = 16.0;
    /// Sections.
    pub const XL: f32 = 24.0;
}

/// The interface type scale. `MICRO` is for machine codes only; translated
/// text starts at `CAPTION`.
pub mod type_size {
    /// Archive codes, counters and keyboard hints.
    pub const MICRO: f32 = 8.5;
    /// Metadata and captions.
    pub const CAPTION: f32 = 10.0;
    /// Labels and navigation.
    pub const LABEL: f32 = 11.0;
    /// Body copy and controls.
    pub const BODY: f32 = 12.0;
    /// A control with a clear label.
    pub const CONTROL: f32 = 13.0;
    /// A section heading.
    pub const SECTION: f32 = 16.0;
    /// A subhead.
    pub const SUBHEAD: f32 = 14.0;
    /// A page title.
    pub const TITLE: f32 = 17.0;
    /// A compact page title.
    pub const HEADLINE: f32 = 21.0;
    /// The library's display title.
    pub const DISPLAY: f32 = 34.0;
}

/// The radius scale. Segmented controls and menus use `SM`; cards `CARD`;
/// dialogs `DIALOG`; circles and pills `FULL`.
pub mod radius {
    /// Hairline-adjacent controls.
    pub const SM: f32 = 2.0;
    /// Buttons, menu rows, inputs.
    pub const CONTROL: f32 = 6.0;
    /// Cards and panels.
    pub const CARD: f32 = 10.0;
    /// Dialogs and sheets.
    pub const DIALOG: f32 = 16.0;
    /// Circles and pills.
    pub const FULL: f32 = 999.0;
}

/// The motion scale, in milliseconds.
pub mod motion {
    /// Hover and press feedback.
    pub const FAST: f32 = 120.0;
    /// Surface entrances.
    pub const BASE: f32 = 180.0;
}

/// The reusable control sizes.
pub mod size {
    /// A small icon.
    pub const ICON: f32 = 14.0;
    /// A toolbar icon.
    pub const ICON_LARGE: f32 = 16.0;
    /// A compact control.
    pub const CONTROL: f32 = 30.0;
    /// A standard row.
    pub const ROW: f32 = 32.0;
    /// The appearance preview's sample page.
    pub const PREVIEW: f32 = 54.0;
}

/// The scrim behind a modal surface.
pub fn scrim() -> Hsla {
    rgba(0x121215b8).into()
}

/// The ring the keyboard focus draws.
pub fn focus_ring() -> Vec<BoxShadow> {
    vec![BoxShadow {
        offset_x: px(0.0),
        offset_y: px(0.0),
        blur: px(0.0),
        spread: px(2.0),
        color: if dark() {
            rgba(0xa2b5a7ff).into()
        } else {
            rgba(0x61766aff).into()
        },
        inset: false,
    }]
}

/// The shadow of an anchored popover or menu.
pub fn popover_shadow() -> Vec<BoxShadow> {
    vec![
        BoxShadow {
            offset_y: px(10.0),
            blur: px(30.0),
            color: rgba(0x00000055).into(),
            ..BoxShadow::default()
        },
        BoxShadow {
            offset_y: px(1.0),
            blur: px(3.0),
            color: rgba(0x00000024).into(),
            ..BoxShadow::default()
        },
    ]
}

/// The shadow of a dialog or sheet.
pub fn dialog_shadow() -> Vec<BoxShadow> {
    vec![
        BoxShadow {
            offset_y: px(24.0),
            blur: px(70.0),
            color: rgba(0x00000055).into(),
            ..BoxShadow::default()
        },
        BoxShadow {
            offset_y: px(2.0),
            blur: px(8.0),
            color: rgba(0x00000026).into(),
            ..BoxShadow::default()
        },
    ]
}

/// The black behind a page or a strip while its image loads.
pub fn media_black() -> Hsla {
    rgb(0x000000).into()
}

/// The warm ink the comic folio draws on black.
pub fn media_ink() -> Hsla {
    rgb(0xf7f2e7).into()
}

/// The shadow under the small cover in the detail sheet.
pub fn cover_shadow() -> Vec<BoxShadow> {
    vec![
        BoxShadow {
            offset_y: px(8.0),
            blur: px(22.0),
            color: rgba(0x0000002e).into(),
            ..BoxShadow::default()
        },
        BoxShadow {
            spread: px(1.0),
            color: rgba(0x0000001a).into(),
            ..BoxShadow::default()
        },
    ]
}

/// The shade along a spine's curved edge: a paper falloff, not a light
/// source. It fades from nothing to a quiet edge in the current appearance.
pub fn spine_shade() -> (Rgba, Rgba) {
    if dark() {
        (rgba(0xffffff00), rgba(0xffffff1c))
    } else {
        (rgba(0x00000000), rgba(0x0000001a))
    }
}

/// The two stops of a book's top face, from the lit back edge to the front
/// edge. The same two tokens the shelf already owns; the gradient is the
/// physical falloff between them, not a second palette.
pub fn shelf_cap() -> (Hsla, Hsla) {
    let palette = palette();
    if dark() {
        (palette.shelf_edge.dark, palette.shelf_mid.dark)
    } else {
        (palette.shelf_edge.light, palette.shelf_mid.light)
    }
}

/// The hairline around a top face: the line token, quiet enough to read as
/// a cut paper edge rather than a border.
pub fn shelf_cap_edge() -> Hsla {
    resolve(palette().line_strong).opacity(0.35)
}

/// The floor shadow under a volume: one ink wash that fades to nothing along
/// the projected footprint, replacing a flat strip.
pub fn shelf_ground() -> Rgba {
    if dark() {
        rgba(0xffffff1a)
    } else {
        rgba(0x0000001a)
    }
}

/// Resolves an adaptive color for a canvas paint, which takes one concrete
/// color per drawing.
pub fn resolve(color: AdaptiveColor) -> Hsla {
    if dark() { color.dark } else { color.light }
}

/// The shadow of a toast or notice.
pub fn toast_shadow() -> Vec<BoxShadow> {
    vec![BoxShadow {
        offset_y: px(12.0),
        blur: px(36.0),
        color: rgba(0x00000038).into(),
        ..BoxShadow::default()
    }]
}
