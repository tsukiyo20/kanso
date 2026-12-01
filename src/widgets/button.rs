//! Buttons, in the two weights the app uses.

use nsh_core::prelude::*;

use crate::theme::palette;

/// The one filled button: importing.
pub fn primary_button(label: &'static str, on_press: impl Fn() + 'static) -> impl IntoElement {
    let palette = palette();
    view()
        .px(px(20.0))
        .py(px(11.0))
        .rounded(px(8.0))
        .bg(palette.accent)
        .transition_colors()
        .hover(|style| style.opacity(0.9))
        .active(|style| style.opacity(0.8))
        .on_press(on_press)
        .child(
            text(label)
                .text_size(px(14.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(palette.on_accent),
        )
}

/// A quiet button: going back, turning a chapter.
pub fn ghost_button(label: &'static str, on_press: impl Fn() + 'static) -> impl IntoElement {
    let palette = palette();
    view()
        .px(px(12.0))
        .py(px(7.0))
        .rounded(px(6.0))
        .transition_colors()
        .hover(|style| style.bg(palette.shelf))
        .active(|style| style.opacity(0.7))
        .on_press(on_press)
        .child(text(label).text_size(px(13.0)).text_color(palette.muted))
}
