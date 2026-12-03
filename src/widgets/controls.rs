//! The quiet buttons the reader and the dialogs share.

use nsh_core::prelude::*;

use crate::theme::palette;
use crate::widgets::icons::{Glyph, icon};

/// A quiet button: going back, turning a chapter.
pub fn ghost_button(
    label: impl IntoReactive<SharedString> + 'static,
    on_press: impl Fn() + 'static,
) -> View {
    let palette = palette();
    view()
        .px(px(10.0))
        .py(px(6.0))
        .rounded(px(7.0))
        .transition_colors()
        .hover(|style| style.bg(palette.selection))
        .active(|style| style.opacity(0.72))
        .role(AccessibilityRole::Button)
        .on_press(on_press)
        .child(text(label).text_size(px(12.0)).text_color(palette.muted))
}

/// A square, quiet button holding one icon.
pub fn icon_button(
    glyph: Glyph,
    label: impl IntoReactive<SharedString> + 'static,
    on_press: impl Fn() + 'static,
) -> View {
    let palette = palette();
    view()
        .w(px(32.0))
        .h(px(32.0))
        .items_center()
        .justify_center()
        .rounded(px(8.0))
        .transition_colors()
        .hover(|style| style.bg(palette.selection))
        .active(|style| style.opacity(0.72))
        .role(AccessibilityRole::Button)
        .label(label)
        .on_press(on_press)
        .child(icon(glyph, 16.0, palette.muted))
}
