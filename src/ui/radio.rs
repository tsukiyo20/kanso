//! The app's radio choices, built on `nsh/base`'s `RadioGroup` so one Tab
//! stop, the arrow keys, Space and the checked state are native.

use nsh_base::{radio, radio_group};
use nsh_core::element::Memo;
use nsh_core::geometry::Axis;
use nsh_core::prelude::*;

use crate::ui::icon::{Glyph, icon};
use crate::ui::tokens::{clear, focus_ring, palette, radius, space, type_size};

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
        .gap(px(space::SM))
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

/// A large appearance choice: a small room and its name in one radio.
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
                palette.selection
            } else {
                clear()
            }
        })
        .transition_colors()
        .hover(|style| style.border_color(palette.accent))
        .focus_visible(|style| style.shadow(focus_ring()))
        .child(
            view()
                .m(px(space::XS))
                .rounded(px(radius::CONTROL))
                .overflow_hidden()
                .child(preview),
        )
        .child(
            text(label)
                .px(px(space::SM))
                .pb(px(space::SM))
                .text_size(px(type_size::LABEL))
                .text_color(move || {
                    if checked.get() {
                        palette.ink
                    } else {
                        palette.muted
                    }
                }),
        )
}

/// A full-width language row with a check at its trailing edge.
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
        .px(px(space::MD))
        .bg(move || {
            if checked.get() {
                palette.selection
            } else {
                clear()
            }
        })
        .transition_colors()
        .hover(|style| style.bg(palette.selection))
        .focus_visible(|style| style.shadow(focus_ring()))
        .child(
            text(label)
                .text_size(px(type_size::CONTROL))
                .text_color(palette.ink),
        )
        .child(dynamic(move || {
            if checked.get() {
                icon(Glyph::Check, 15.0, palette.accent).into_element()
            } else {
                view().w(px(15.0)).h(px(15.0)).into_element()
            }
        }))
}
