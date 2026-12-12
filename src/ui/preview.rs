//! The miniature Apple desktop window drawn inside the appearance picker.
//! Depicts System (split light/dark), Light, and Dark using fixed sample
//! colours so each option stays recognisable regardless of the active theme.

use nsh_core::prelude::*;

use crate::ui::tokens::{radius, size, space};

/// The three samples the appearance picker draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewTone {
    /// Follow the system (split light / dark).
    System,
    /// Apple Light appearance.
    Light,
    /// Apple Dark appearance.
    Dark,
}

#[derive(Debug, Clone, Copy)]
struct SamplePalette {
    bg: Rgba,
    sidebar: Rgba,
    card: Rgba,
    ink: Rgba,
    accent: Rgba,
}

const LIGHT_SAMPLE: SamplePalette = SamplePalette {
    bg: rgb(0xffffff),
    sidebar: rgb(0xf2f2f7),
    card: rgb(0xf6f6f8),
    ink: rgb(0x1c1c1e),
    accent: rgb(0x007aff),
};

const DARK_SAMPLE: SamplePalette = SamplePalette {
    bg: rgb(0x000000),
    sidebar: rgb(0x1c1c1e),
    card: rgb(0x2c2c2e),
    ink: rgb(0xffffff),
    accent: rgb(0x0a84ff),
};

/// A miniature Apple window in `tone`'s appearance.
pub fn appearance(tone: PreviewTone) -> View {
    match tone {
        PreviewTone::Light => half_window(LIGHT_SAMPLE, true),
        PreviewTone::Dark => half_window(DARK_SAMPLE, true),
        PreviewTone::System => view()
            .h(px(size::PREVIEW))
            .w_full()
            .flex_none()
            .flex_row()
            .overflow_hidden()
            .child(
                view()
                    .flex_1()
                    .h_full()
                    .overflow_hidden()
                    .child(half_window(LIGHT_SAMPLE, false)),
            )
            .child(
                view()
                    .flex_1()
                    .h_full()
                    .overflow_hidden()
                    .child(half_window(DARK_SAMPLE, false)),
            ),
    }
}

fn half_window(sample: SamplePalette, show_lights: bool) -> View {
    let mut sidebar = view()
        .w(px(30.0))
        .h_full()
        .bg(sample.sidebar)
        .p(px(5.0))
        .flex_col()
        .gap(px(4.0));
    if show_lights {
        sidebar = sidebar.child(
            view()
                .flex_row()
                .gap(px(2.5))
                .child(
                    view()
                        .w(px(4.0))
                        .h(px(4.0))
                        .rounded_full()
                        .bg(rgb(0xff5f57)),
                )
                .child(
                    view()
                        .w(px(4.0))
                        .h(px(4.0))
                        .rounded_full()
                        .bg(rgb(0xfebc2e)),
                )
                .child(
                    view()
                        .w(px(4.0))
                        .h(px(4.0))
                        .rounded_full()
                        .bg(rgb(0x28c840)),
                ),
        );
    }
    sidebar = sidebar
        .child(
            view()
                .mt(px(if show_lights { 4.0 } else { 10.0 }))
                .w_full()
                .h(px(6.0))
                .rounded(px(2.0))
                .bg(sample.accent)
                .opacity(0.28),
        )
        .child(
            view()
                .w_full()
                .h(px(4.0))
                .rounded(px(2.0))
                .bg(sample.ink)
                .opacity(0.14),
        );

    let main = view()
        .flex_1()
        .h_full()
        .bg(sample.bg)
        .p(px(space::XS + 2.0))
        .flex_col()
        .justify_between()
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    view()
                        .w(px(24.0))
                        .h(px(4.0))
                        .rounded(px(2.0))
                        .bg(sample.ink)
                        .opacity(0.75),
                )
                .child(
                    view()
                        .w(px(14.0))
                        .h(px(6.0))
                        .rounded(px(radius::FULL))
                        .bg(sample.accent),
                ),
        )
        .child(
            view()
                .w_full()
                .h(px(28.0))
                .rounded(px(radius::SM))
                .bg(sample.card)
                .p(px(4.0))
                .flex_col()
                .justify_center()
                .gap(px(3.0))
                .child(
                    view()
                        .w(px(28.0))
                        .h(px(2.5))
                        .rounded(px(1.5))
                        .bg(sample.ink)
                        .opacity(0.55),
                )
                .child(
                    view()
                        .w(px(18.0))
                        .h(px(2.0))
                        .rounded(px(1.0))
                        .bg(sample.ink)
                        .opacity(0.25),
                ),
        );

    view()
        .h(px(size::PREVIEW))
        .w_full()
        .flex_none()
        .flex_row()
        .child(sidebar)
        .child(main)
}
