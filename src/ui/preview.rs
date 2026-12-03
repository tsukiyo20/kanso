//! The miniature page the appearance picker draws. It depicts the three
//! themes, not the theme in use, so its colors are fixed samples; the
//! geometry is the one `size::PREVIEW` sample page and UI spacing.
//!
//! This lives in the UI layer rather than in Settings: it is a shared
//! visual component, and a preview must stay recognisable across screens.

use nsh_core::prelude::*;

use crate::ui::tokens::{radius, size, space};

/// The three samples the appearance picker draws. They depict other themes,
/// not the theme in use, so their colors are data beside the drawing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewTone {
    /// Follow the system.
    System,
    /// The light theme.
    Light,
    /// The dark theme.
    Dark,
}

/// The colors of a sample page.
#[derive(Debug, Clone, Copy)]
struct PreviewColors {
    /// The sample paper.
    paper: Rgba,
    /// The raised sample card.
    card: Rgba,
    /// The sample ink.
    ink: Rgba,
}

/// The colors a preview of `tone` draws.
fn colors(tone: PreviewTone) -> PreviewColors {
    match tone {
        PreviewTone::System => PreviewColors {
            paper: rgb(0xf4f3ef),
            card: rgb(0xf0eee6),
            ink: rgb(0x181816),
        },
        PreviewTone::Light => PreviewColors {
            paper: rgb(0xf4f3ef),
            card: rgb(0xfbfaf6),
            ink: rgb(0x181816),
        },
        PreviewTone::Dark => PreviewColors {
            paper: rgb(0x191919),
            card: rgb(0x242422),
            ink: rgb(0xf2f1ec),
        },
    }
}

/// The two-rule sample inside the preview's header card.
const RULE: f32 = 2.0;

/// A miniature page in `tone`'s light.
pub fn appearance(tone: PreviewTone) -> View {
    let sample = colors(tone);
    // The card below carries the sample's own ink, not the app's: the
    // preview has to show another theme while this one is in use.
    view()
        .h(px(size::PREVIEW))
        .w_full()
        .flex_none()
        .p(px(space::XS))
        .flex_col()
        .gap(px(space::XS))
        .bg(sample.paper)
        .child(
            view()
                .flex_1()
                .w_full()
                .rounded(px(radius::SM))
                .bg(sample.card)
                .p(px(space::XS))
                .flex_col()
                .justify_center()
                .gap(px(space::XS))
                .child(
                    view()
                        .w(px(22.0))
                        .h(px(RULE))
                        .rounded(px(1.0))
                        .bg(sample.ink),
                )
                .child(
                    view()
                        .w(px(14.0))
                        .h(px(RULE))
                        .rounded(px(1.0))
                        .bg(sample.ink)
                        .opacity(0.42),
                ),
        )
        .child(
            view()
                .flex_1()
                .w_full()
                .flex_row()
                .gap(px(space::XS))
                .child(
                    view()
                        .flex_1()
                        .rounded(px(radius::SM))
                        .bg(sample.ink)
                        .opacity(0.14),
                )
                .child(
                    view()
                        .flex_1()
                        .rounded(px(radius::SM))
                        .bg(sample.ink)
                        .opacity(0.09),
                ),
        )
}
