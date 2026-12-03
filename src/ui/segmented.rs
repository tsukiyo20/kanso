//! The app's segmented control, built on `nsh/base`'s `ToggleGroup` so
//! Tab, the arrow keys, Space and Return and the pressed state are native.

use nsh_base::{toggle, toggle_group};
use nsh_core::geometry::Axis;
use nsh_core::prelude::*;

use crate::ui::icon::{Glyph, icon};
use crate::ui::tokens::{clear, focus_ring, palette, radius, space, type_size};

/// The outline around a set of segments.
pub fn group(children: impl IntoIterator<Item = AnyElement>) -> impl IntoElement {
    let palette = palette();
    let mut group = toggle_group()
        .axis(Axis::Horizontal)
        .h(px(26.0))
        .flex_none()
        .self_start()
        .flex_row()
        .rounded(px(radius::CONTROL))
        .border_1()
        .border_color(palette.line_strong)
        .overflow_hidden();
    for child in children {
        group = group.child(child);
    }
    group
}

/// One segment. `first` keeps the joined outline to one line per edge.
pub fn item(
    label: impl Into<SharedString>,
    glyph: Glyph,
    active: bool,
    compact: bool,
    first: bool,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let palette = palette();
    let label = label.into();
    let label_text = label.clone();
    let mut segment = toggle()
        .pressed(active)
        .accessibility_label(label)
        .h(px(24.0))
        .px(px(if compact { 7.0 } else { space::SM }))
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(space::XS))
        .bg(if active { palette.ink } else { clear() })
        .transition_colors()
        .focus_visible(|style| style.shadow(focus_ring()))
        .active(|style| style.opacity(0.78))
        .on_change(move |_: &bool| on_press())
        .child(icon(
            glyph,
            10.0,
            if active { palette.paper } else { palette.muted },
        ));
    if !compact {
        segment = segment.child(
            text(label_text)
                .text_size(px(type_size::MICRO))
                .text_color(if active { palette.paper } else { palette.muted }),
        );
    }
    if !first {
        segment =
            segment
                .border_l_1()
                .border_color(if active { palette.ink } else { palette.line });
    }
    segment
}
