//! Apple `NSSegmentedControl`, built on `nsh/base`'s `ToggleGroup` so Tab,
//! arrow keys, Space, Return and pressed semantics stay native.
//!
//! Uses a borderless translucent `tertiarySystemFill` track (`12%` light /
//! `24%` dark) and a crisp elevated active thumb (`#FFFFFF` light / `#636366`
//! dark), following `shadcn-nsh/themes/apple`.

use nsh_base::{toggle, toggle_group};
use nsh_core::geometry::Axis;
use nsh_core::prelude::*;

use crate::ui::icon::{Glyph, icon};
use crate::ui::tokens::{
    clear, focus_ring, motion, palette, radius, segment_active, segment_track, space, type_size,
};

/// The borderless translucent Apple track around a set of segments.
pub fn group(children: impl IntoIterator<Item = AnyElement>) -> impl IntoElement {
    let mut group = toggle_group()
        .axis(Axis::Horizontal)
        .h(px(28.0))
        .p(px(2.0))
        .flex_none()
        .self_start()
        .flex_row()
        .items_center()
        .gap(px(2.0))
        .bg(segment_track())
        .rounded(px(radius::CONTROL))
        .overflow_hidden();
    for child in children {
        group = group.child(child);
    }
    group
}

/// One segment inside the Apple segmented control.
pub fn item(
    label: impl Into<SharedString>,
    glyph: Glyph,
    active: bool,
    compact: bool,
    _first: bool,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let palette = palette();
    let label = label.into();
    let label_text = label.clone();
    let mut segment = toggle()
        .pressed(active)
        .accessibility_label(label)
        .h(px(24.0))
        .px(px(if compact { 8.0 } else { 10.0 }))
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(space::XS + 1.0))
        .rounded(px(radius::CONTROL - 2.0))
        .bg(if active { segment_active() } else { clear() })
        .transition_colors()
        .duration(motion::FAST)
        .focus_visible(|style| style.shadow(focus_ring()))
        .active(|style| style.opacity(0.78))
        .on_change(move |_: &bool| on_press())
        .child(icon(
            glyph,
            12.0,
            if active { palette.ink } else { palette.muted },
        ));
    if !compact {
        segment = segment.child(
            text(label_text)
                .text_size(px(type_size::LABEL))
                .font_weight(if active {
                    FontWeight::MEDIUM
                } else {
                    FontWeight::NORMAL
                })
                .text_color(if active { palette.ink } else { palette.muted }),
        );
    }
    segment
}

/// One text-only segment inside an Apple segmented control.
pub fn text_item(
    label: impl Into<SharedString>,
    active: bool,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let palette = palette();
    let label = label.into();
    let label_text = label.clone();
    toggle()
        .pressed(active)
        .accessibility_label(label)
        .h(px(24.0))
        .px(px(10.0))
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(px(radius::CONTROL - 2.0))
        .bg(if active { segment_active() } else { clear() })
        .transition_colors()
        .duration(motion::FAST)
        .focus_visible(|style| style.shadow(focus_ring()))
        .active(|style| style.opacity(0.78))
        .on_change(move |_: &bool| on_press())
        .child(
            text(label_text)
                .text_size(px(type_size::LABEL))
                .font_weight(if active {
                    FontWeight::MEDIUM
                } else {
                    FontWeight::NORMAL
                })
                .text_color(if active { palette.ink } else { palette.muted }),
        )
}
