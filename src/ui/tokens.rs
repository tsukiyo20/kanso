//! The scales, Apple HIG surfaces and motion curves of Kanso's UI.
//!
//! Colors are resolved from `theme.json`; translucent Apple vibrancy/glass
//! fills, Retina separators and focus rings live here so no screen invents raw
//! colors or shadows of its own.

use kanso_core::HighlightTone;
use nsh_core::prelude::*;

use crate::preferences::ReaderPaper;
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

/// The interface type scale (aligned to Apple HIG desktop sizes).
pub mod type_size {
    /// Archive codes, counters and keyboard hints.
    pub const MICRO: f32 = 9.0;
    /// Metadata and captions.
    pub const CAPTION: f32 = 11.0;
    /// Labels and navigation.
    pub const LABEL: f32 = 12.0;
    /// Body copy and controls.
    pub const BODY: f32 = 13.0;
    /// A control with a clear label.
    pub const CONTROL: f32 = 13.5;
    /// A subhead.
    pub const SUBHEAD: f32 = 14.0;
    /// A section heading.
    pub const SECTION: f32 = 16.0;
    /// A page title.
    pub const TITLE: f32 = 18.0;
    /// A compact page title.
    pub const HEADLINE: f32 = 22.0;
    /// The library's Apple large display title.
    pub const DISPLAY: f32 = 28.0;
}

/// Continuous Apple corner radii: `SM` (5), `CONTROL` (8), `CARD` (12),
/// `DIALOG` (16), `FULL` (capsule).
pub mod radius {
    /// Small inset controls and menu rows.
    pub const SM: f32 = 5.0;
    /// Buttons, inputs, segmented track and covers.
    pub const CONTROL: f32 = 8.0;
    /// Cards, grouped settings panels and popovers.
    pub const CARD: f32 = 12.0;
    /// Dialogs and modal sheets.
    pub const DIALOG: f32 = 16.0;
    /// Capsules, pills and circular icon buttons.
    pub const FULL: f32 = 999.0;
}

/// The motion scale, in milliseconds.
pub mod motion {
    /// Hover and press state transitions (Apple 120 ms out-cubic).
    pub const FAST: f32 = 120.0;
    /// Surface entrances and popovers.
    pub const BASE: f32 = 220.0;
}

/// Apple desktop control sizes.
pub mod size {
    /// A small icon.
    pub const ICON: f32 = 14.0;
    /// A toolbar icon.
    pub const ICON_LARGE: f32 = 16.0;
    /// Standard desktop pointer control height.
    pub const CONTROL: f32 = 28.0;
    /// A standard list or menu row.
    pub const ROW: f32 = 30.0;
    /// The appearance preview's sample page.
    pub const PREVIEW: f32 = 58.0;
}

/// Apple HIG spring presets (from `shadcn-nsh/themes/apple`).
pub mod spring {
    use nsh_core::prelude::Spring;

    /// Snappy spring for presses and segmented indicators (`520 / 34`).
    pub fn snappy() -> Spring {
        Spring::new(520.0).damping_ratio(0.75)
    }

    /// Smooth spring for drawers, popovers and shelf settles (`340 / 34`).
    pub fn smooth() -> Spring {
        Spring::new(340.0).damping_ratio(0.84)
    }
}

/// Apple HIG translucent separator (`UIColor.separator`: 20% light, 55% dark),
/// designed for Retina 0.5 px hairlines that lift cleanly off any surface.
pub fn separator() -> AdaptiveColor {
    AdaptiveColor {
        light: rgba(0x3c3c4333).into(),
        dark: rgba(0x5454588c).into(),
    }
}

/// Quiet 6% foreground tint for Apple pointer hover states.
pub fn hover_fill() -> AdaptiveColor {
    AdaptiveColor {
        light: rgba(0x0000000f).into(),
        dark: rgba(0xffffff12).into(),
    }
}

/// 12% `systemBlue` tint for selected items and active reading rows.
pub fn accent_tint() -> AdaptiveColor {
    AdaptiveColor {
        light: rgba(0x007aff1f).into(),
        dark: rgba(0x0a84ff26).into(),
    }
}

/// Subtle 9% `systemBlue` wash for bookmarked passages in the reader.
pub fn bookmark_tint() -> AdaptiveColor {
    AdaptiveColor {
        light: rgba(0x007aff17).into(),
        dark: rgba(0x0a84ff1c).into(),
    }
}

/// Apple `systemRed` for destructive actions (remove book).
pub fn destructive() -> AdaptiveColor {
    AdaptiveColor {
        light: rgb(0xff3b30).into(),
        dark: rgb(0xff453a).into(),
    }
}

/// 12% `systemRed` tint for destructive menu row hover states.
pub fn destructive_tint() -> AdaptiveColor {
    AdaptiveColor {
        light: rgba(0xff3b301f).into(),
        dark: rgba(0xff453a26).into(),
    }
}

/// Paper surface `(background, prose_ink, muted_ink)` for the novel reader's
/// `ReaderPaper` choice, adapting cleanly in light and dark mode.
pub fn reader_paper_colors(paper: ReaderPaper) -> (AdaptiveColor, AdaptiveColor, AdaptiveColor) {
    let p = palette();
    match paper {
        ReaderPaper::Warm => (p.reading_paper, p.ink, p.muted),
        ReaderPaper::White => (
            AdaptiveColor {
                light: rgb(0xffffff).into(),
                dark: rgb(0x161618).into(),
            },
            p.ink,
            p.muted,
        ),
        ReaderPaper::Sepia => (
            AdaptiveColor {
                light: rgb(0xf4ecd8).into(),
                dark: rgb(0x24201a).into(),
            },
            AdaptiveColor {
                light: rgb(0x2c2419).into(),
                dark: rgb(0xe8dfd1).into(),
            },
            AdaptiveColor {
                light: rgb(0x6e5f4b).into(),
                dark: rgb(0x9e917d).into(),
            },
        ),
        ReaderPaper::Night => (
            AdaptiveColor {
                light: rgb(0x1c1c1e).into(),
                dark: rgb(0x1c1c1e).into(),
            },
            AdaptiveColor {
                light: rgb(0xe5e5ea).into(),
                dark: rgb(0xe5e5ea).into(),
            },
            AdaptiveColor {
                light: rgb(0x8e8e93).into(),
                dark: rgb(0x8e8e93).into(),
            },
        ),
    }
}

/// Swatch dot fill for a `ReaderPaper` choice inside the `Aa` popover.
pub fn reader_paper_swatch(paper: ReaderPaper) -> Hsla {
    match paper {
        ReaderPaper::Warm => rgb(0xfaf9f5).into(),
        ReaderPaper::White => rgb(0xffffff).into(),
        ReaderPaper::Sepia => rgb(0xf4ecd8).into(),
        ReaderPaper::Night => rgb(0x1c1c1e).into(),
    }
}

/// Accent swatch color for a highlight/note tint (Apple system palette).
pub fn highlight_swatch(color: HighlightTone) -> AdaptiveColor {
    match color {
        HighlightTone::Yellow => AdaptiveColor {
            light: rgb(0xf5a623).into(),
            dark: rgb(0xffd60a).into(),
        },
        HighlightTone::Blue => AdaptiveColor {
            light: rgb(0x007aff).into(),
            dark: rgb(0x0a84ff).into(),
        },
        HighlightTone::Green => AdaptiveColor {
            light: rgb(0x34c759).into(),
            dark: rgb(0x30d158).into(),
        },
        HighlightTone::Pink => AdaptiveColor {
            light: rgb(0xff2d55).into(),
            dark: rgb(0xff375f).into(),
        },
    }
}

/// Subtle translucent background wash for a highlighted quote card.
pub fn highlight_tint(color: HighlightTone) -> AdaptiveColor {
    match color {
        HighlightTone::Yellow => AdaptiveColor {
            light: rgba(0xf5a6231a).into(),
            dark: rgba(0xffd60a1f).into(),
        },
        HighlightTone::Blue => AdaptiveColor {
            light: rgba(0x007aff18).into(),
            dark: rgba(0x0a84ff1f).into(),
        },
        HighlightTone::Green => AdaptiveColor {
            light: rgba(0x34c75918).into(),
            dark: rgba(0x30d1581f).into(),
        },
        HighlightTone::Pink => AdaptiveColor {
            light: rgba(0xff2d5518).into(),
            dark: rgba(0xff375f1f).into(),
        },
    }
}

/// `NSSegmentedControl` track fill (`tertiarySystemFill`: 12% light, 24% dark).
pub fn segment_track() -> AdaptiveColor {
    AdaptiveColor {
        light: rgba(0x7676801f).into(),
        dark: rgba(0x7676803d).into(),
    }
}

/// `NSSegmentedControl` active segment thumb (pure white light, `systemGray` dark).
pub fn segment_active() -> AdaptiveColor {
    AdaptiveColor {
        light: rgb(0xffffff).into(),
        dark: rgb(0x636366).into(),
    }
}

/// Translucent fill for `chrome` sidebars (pairs with native vibrancy).
pub fn chrome_surface() -> AdaptiveColor {
    AdaptiveColor {
        light: rgba(0xf2f2f7d9).into(),
        dark: rgba(0x1c1c1ed9).into(),
    }
}

/// Translucent fill for `overlay` panels (menus, popovers, reader contents).
pub fn overlay_surface() -> AdaptiveColor {
    AdaptiveColor {
        light: rgba(0xffffffe0).into(),
        dark: rgba(0x2c2c2ee0).into(),
    }
}

/// Translucent fill for `modal` sheets (detail sheet, settings, dialogs).
pub fn modal_surface() -> AdaptiveColor {
    AdaptiveColor {
        light: rgba(0xffffffeb).into(),
        dark: rgba(0x242426eb).into(),
    }
}

/// Translucent fill for decorative Liquid Glass floating HUD pills.
pub fn glass_surface() -> AdaptiveColor {
    AdaptiveColor {
        light: rgba(0xffffffb8).into(),
        dark: rgba(0x2c2c2eb8).into(),
    }
}

/// Top 1 px specular rim highlight on Apple glass and vibrancy panels.
pub fn glass_sheen() -> AdaptiveColor {
    AdaptiveColor {
        light: rgba(0xffffff8c).into(),
        dark: rgba(0xffffff29).into(),
    }
}

/// Subtle 0.5 px outer rim on floating glass pills.
pub fn glass_border() -> AdaptiveColor {
    AdaptiveColor {
        light: rgba(0x00000014).into(),
        dark: rgba(0xffffff22).into(),
    }
}

/// The scrim behind a modal surface (`#00000066`, Apple 40% black).
pub fn scrim() -> Hsla {
    rgba(0x00000066).into()
}

/// The 3 px `systemBlue` ring keyboard focus draws.
pub fn focus_ring() -> Vec<BoxShadow> {
    vec![BoxShadow {
        offset_x: px(0.0),
        offset_y: px(0.0),
        blur: px(0.0),
        spread: px(3.0),
        color: if dark() {
            rgba(0x0a84ff73).into()
        } else {
            rgba(0x007aff73).into()
        },
        inset: false,
    }]
}

/// Apple `lg` elevation for menus, popovers and floating TOC drawers.
pub fn popover_shadow() -> Vec<BoxShadow> {
    vec![
        BoxShadow {
            offset_y: px(8.0),
            blur: px(24.0),
            color: if dark() {
                rgba(0x00000061).into()
            } else {
                rgba(0x00000024).into()
            },
            ..BoxShadow::default()
        },
        BoxShadow {
            spread: px(0.5),
            color: if dark() {
                rgba(0xffffff1a).into()
            } else {
                rgba(0x00000014).into()
            },
            ..BoxShadow::default()
        },
    ]
}

/// Apple `xl` elevation for modal dialogs and sheets.
pub fn dialog_shadow() -> Vec<BoxShadow> {
    vec![
        BoxShadow {
            offset_y: px(18.0),
            blur: px(48.0),
            color: if dark() {
                rgba(0x00000080).into()
            } else {
                rgba(0x00000033).into()
            },
            ..BoxShadow::default()
        },
        BoxShadow {
            spread: px(0.5),
            color: if dark() {
                rgba(0xffffff1a).into()
            } else {
                rgba(0x00000014).into()
            },
            ..BoxShadow::default()
        },
    ]
}

/// Crisp floating elevation for Liquid Glass HUD pills.
pub fn glass_shadow() -> Vec<BoxShadow> {
    vec![
        BoxShadow {
            offset_y: px(6.0),
            blur: px(20.0),
            color: if dark() {
                rgba(0x00000055).into()
            } else {
                rgba(0x0000001c).into()
            },
            ..BoxShadow::default()
        },
        BoxShadow {
            spread: px(0.5),
            color: if dark() {
                rgba(0xffffff24).into()
            } else {
                rgba(0x00000012).into()
            },
            ..BoxShadow::default()
        },
    ]
}

/// Subtle `sm` elevation for the reader's paper sheet and catalogue covers.
pub fn card_shadow() -> Vec<BoxShadow> {
    vec![
        BoxShadow {
            offset_y: px(2.0),
            blur: px(12.0),
            color: if dark() {
                rgba(0x00000040).into()
            } else {
                rgba(0x00000012).into()
            },
            ..BoxShadow::default()
        },
        BoxShadow {
            spread: px(0.5),
            color: if dark() {
                rgba(0xffffff14).into()
            } else {
                rgba(0x0000000f).into()
            },
            ..BoxShadow::default()
        },
    ]
}

/// The shadow under a book cover in the catalogue and detail sheet.
pub fn cover_shadow() -> Vec<BoxShadow> {
    vec![
        BoxShadow {
            offset_y: px(8.0),
            blur: px(22.0),
            color: if dark() {
                rgba(0x00000059).into()
            } else {
                rgba(0x00000024).into()
            },
            ..BoxShadow::default()
        },
        BoxShadow {
            spread: px(0.5),
            color: if dark() {
                rgba(0xffffff1a).into()
            } else {
                rgba(0x00000014).into()
            },
            ..BoxShadow::default()
        },
    ]
}

/// The solid neutral paper surface of a resting spine on the archive shelf.
pub fn shelf_spine_rest() -> AdaptiveColor {
    palette().shelf_mid
}

/// The high-contrast ink binding a centred shelf volume transitions into as it
/// pulls out of the bank.
pub fn shelf_spine_focus() -> AdaptiveColor {
    AdaptiveColor {
        light: rgb(0x1c1c1e).into(),
        dark: rgb(0xf2f2f7).into(),
    }
}

/// Primary title ink on a focused spine.
pub fn shelf_spine_focus_ink() -> AdaptiveColor {
    AdaptiveColor {
        light: rgb(0xffffff).into(),
        dark: rgb(0x000000).into(),
    }
}

/// Secondary index ink on a focused spine.
pub fn shelf_spine_focus_sub() -> AdaptiveColor {
    AdaptiveColor {
        light: rgba(0xffffffa8).into(),
        dark: rgba(0x00000099).into(),
    }
}

/// The pure paper board of a volume's cover face.
pub fn shelf_milk() -> AdaptiveColor {
    AdaptiveColor {
        light: rgb(0xfafafd).into(),
        dark: rgb(0x222225).into(),
    }
}

/// Quiet architectural hairline around a shelf spine or cover board.
pub fn shelf_hairline() -> AdaptiveColor {
    AdaptiveColor {
        light: rgba(0x3c3c432e).into(),
        dark: rgba(0xffffff22).into(),
    }
}

/// Subtle highlight wash over a resting spine while the desktop pointer peeks
/// at it.
pub fn shelf_hover_sheen() -> AdaptiveColor {
    AdaptiveColor {
        light: rgba(0xffffff73).into(),
        dark: rgba(0xffffff14).into(),
    }
}

/// The two stops of a book's top face, from the lit back edge to the front
/// edge.
pub fn shelf_cap() -> (Hsla, Hsla) {
    let palette = palette();
    if dark() {
        (palette.shelf_edge.dark, palette.shelf_mid.dark)
    } else {
        (palette.shelf_edge.light, shelf_milk().light)
    }
}

/// The hairline around a top face: quiet enough to read as a cut paper edge
/// rather than a drawn box.
pub fn shelf_cap_edge() -> Hsla {
    if dark() {
        rgba(0xffffff2e).into()
    } else {
        rgba(0x3c3c4338).into()
    }
}

/// The cool-neutral floor shadow drawn under each standing volume along its
/// exact isometric footprint.
pub fn shelf_ground() -> Hsla {
    if dark() {
        rgba(0x00000066).into()
    } else {
        rgba(0x1c1c1e1c).into()
    }
}

/// The diagonal shadow cast by an extracted volume onto its immediate right
/// neighbour's cover face.
pub fn shelf_cast_shadow() -> Hsla {
    if dark() {
        rgba(0x00000070).into()
    } else {
        rgba(0x1c1c1e24).into()
    }
}

/// Resolves an adaptive color for a canvas paint, which takes one concrete
/// color per drawing.
pub fn resolve(color: AdaptiveColor) -> Hsla {
    if dark() { color.dark } else { color.light }
}

/// Shelf plane, front edge and reflected light.
pub fn shelf_surface(finish: crate::preferences::ShelfFinish) -> Option<(Hsla, Hsla, Hsla)> {
    use crate::preferences::ShelfFinish::*;
    let (plane, lip, light) = match finish {
        Paper => return None,
        Walnut => (0x83593e, 0x503428, 0xbb8c68),
        Oak => (0xead6b6, 0xc4a17b, 0xfff0d3),
        Aluminum => (0xc1c4ca, 0x8e949d, 0xf5f6fa),
        Acrylic => (0xc8e6f1, 0x83b4ca, 0xf6feff),
    };
    let alpha = if dark() { 0.58 } else { 0.92 };
    let shade = |c| Hsla::from(rgb(c)).opacity(alpha);
    Some((shade(plane), shade(lip), shade(light)))
}
