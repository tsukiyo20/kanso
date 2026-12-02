//! The controls every screen shares: buttons, icon buttons and the small
//! segmented switch the shelf and settings use.

use nsh_core::prelude::*;

use crate::theme::palette;
use crate::widgets::icons::{Glyph, icon};

/// The one filled button: importing, adding, continuing.
pub fn primary_button(
    label: impl IntoReactive<SharedString> + 'static,
    glyph: Option<Glyph>,
    on_press: impl Fn() + 'static,
) -> View {
    let palette = palette();
    let mut row = view().flex_row().items_center().gap(px(6.0));
    if let Some(glyph) = glyph {
        row = row.child(icon(glyph, 14.0, palette.on_accent));
    }
    row.child(
        text(label)
            .text_size(px(13.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(palette.on_accent),
    )
    .px(px(14.0))
    .py(px(8.0))
    .rounded(px(8.0))
    .bg(palette.accent)
    .shadow_sm()
    .transition_colors()
    .hover(|style| style.opacity(0.92))
    .active(|style| style.opacity(0.82))
    .role(AccessibilityRole::Button)
    .on_press(on_press)
}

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

/// A row of choices, one of which is on.
///
/// `options` gives each choice's label and whether it is on; `pick` hears
/// the index of the one pressed.
pub fn segmented(
    options: Vec<(SharedString, bool)>,
    pick: impl Fn(usize) + Clone + 'static,
) -> View {
    let palette = palette();
    let mut row = view()
        .flex_row()
        .items_center()
        .gap(px(2.0))
        .p(px(2.0))
        .rounded(px(7.0))
        .bg(palette.selection);
    for (index, (label, active)) in options.into_iter().enumerate() {
        let choose = pick.clone();
        row = row.child(
            view()
                .px(px(9.0))
                .py(px(4.0))
                .rounded(px(5.0))
                .bg(if active {
                    palette.card
                } else {
                    crate::theme::clear()
                })
                .shadow(if active {
                    vec![BoxShadow {
                        offset_y: px(1.0),
                        blur: px(2.0),
                        color: rgba(0x00000022).into(),
                        ..BoxShadow::default()
                    }]
                } else {
                    Vec::<BoxShadow>::new()
                })
                .transition_colors()
                .role(AccessibilityRole::Button)
                .on_press(move || choose(index))
                .child(
                    text(label)
                        .text_size(px(11.0))
                        .font_weight(if active {
                            FontWeight::MEDIUM
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(if active { palette.ink } else { palette.muted }),
                ),
        );
    }
    row
}
