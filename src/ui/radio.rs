//! Apple HIG radio choices, built on `nsh/base`'s `RadioGroup` so one Tab
//! stop, arrow keys, Space and checked semantics stay native.

use nsh_base::{radio, radio_group};
use nsh_core::element::Memo;
use nsh_core::geometry::Axis;
use nsh_core::prelude::*;

use crate::ui::icon::{Glyph, icon};
use crate::ui::tokens::{
    accent_tint, clear, focus_ring, hover_fill, motion, palette, radius, space, type_size,
};

/// A radio group with an explicit reading direction.
pub fn group(
    label: impl Into<SharedString>,
    axis: Axis,
    children: impl IntoIterator<Item = AnyElement>,
) -> impl IntoElement {
    let label: SharedString = label.into();
    let mut group = radio_group()
        .axis(axis)
        .accessibility_label(Some(label))
        .gap(px(if axis == Axis::Horizontal {
            space::MD
        } else {
            0.0
        }))
        .w_full();
    group = if axis == Axis::Horizontal {
        group.flex_row()
    } else {
        group.flex_col()
    };
    for child in children {
        group = group.child(child);
    }
    group
}

/// An Apple System Settings appearance card: miniature window preview with a
/// `2 px` `systemBlue` ring when selected.
pub fn card(
    label: impl Into<SharedString>,
    checked: Memo<bool>,
    on_change: impl Fn() + 'static,
    preview: impl IntoElement,
) -> impl IntoElement {
    let palette = palette();
    let label = label.into();
    radio()
        .checked(move || checked.get())
        .accessibility_label(label.clone())
        .on_change(move |_: &bool| on_change())
        .flex_1()
        .flex_col()
        .items_center()
        .rounded(px(radius::CARD))
        .border_2()
        .border_color(move || {
            if checked.get() {
                palette.accent
            } else {
                palette.line
            }
        })
        .bg(move || {
            if checked.get() {
                accent_tint()
            } else {
                clear()
            }
        })
        .transition_colors()
        .duration(motion::FAST)
        .hover(|style| style.border_color(palette.accent))
        .focus_visible(|style| style.shadow(focus_ring()))
        .child(
            view().w_full().p(px(space::XS + 2.0)).child(
                view()
                    .w_full()
                    .rounded(px(radius::CONTROL))
                    .overflow_hidden()
                    .child(preview),
            ),
        )
        .child(
            text(label)
                .px(px(space::SM))
                .pb(px(space::SM))
                .text_center()
                .text_size(px(type_size::LABEL))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || {
                    if checked.get() {
                        palette.ink
                    } else {
                        palette.muted
                    }
                }),
        )
}

/// An Apple InsetGrouped list row with a trailing `systemBlue` checkmark.
pub fn row(
    label: impl Into<SharedString>,
    checked: Memo<bool>,
    on_change: impl Fn() + 'static,
) -> impl IntoElement {
    let palette = palette();
    let label = label.into();
    radio()
        .checked(move || checked.get())
        .accessibility_label(label.clone())
        .on_change(move |_: &bool| on_change())
        .w_full()
        .min_h(px(38.0))
        .flex_row()
        .items_center()
        .justify_between()
        .px(px(space::LG))
        .bg(move || {
            if checked.get() {
                accent_tint()
            } else {
                clear()
            }
        })
        .transition_colors()
        .duration(motion::FAST)
        .hover(|style| style.bg(hover_fill()))
        .focus_visible(|style| style.shadow(focus_ring()))
        .child(
            text(label)
                .text_size(px(type_size::BODY))
                .font_weight(FontWeight::NORMAL)
                .text_color(palette.ink),
        )
        .child(dynamic(move || {
            if checked.get() {
                icon(Glyph::Check, 14.0, palette.accent).into_element()
            } else {
                view().w(px(14.0)).h(px(14.0)).into_element()
            }
        }))
}
