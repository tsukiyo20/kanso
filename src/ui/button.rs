//! Apple HIG buttons, built on `nsh/base`'s [`button`] so presses, disabled
//! states and keyboard activation stay native.

use nsh_base::button;
use nsh_core::element::IntoProp;
use nsh_core::prelude::*;

use crate::ui::icon::{Glyph, icon};
use crate::ui::tokens::{
    accent_tint, clear, destructive, focus_ring, hover_fill, mono_family, motion, palette, radius,
    size, space, type_size,
};

/// What a button means in the interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The one primary Apple `systemBlue` decision in a region.
    Primary,
    /// A borderless soft-filled secondary Apple control.
    Secondary,
    /// A quiet toolbar or chrome action.
    Ghost,
}

/// A labelled button with an optional icon.
pub fn action(
    label: impl Into<SharedString>,
    glyph: Option<Glyph>,
    kind: Kind,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let palette = palette();
    let label = label.into();
    let text_color = match kind {
        Kind::Primary => palette.on_accent,
        Kind::Secondary => palette.ink,
        Kind::Ghost => palette.muted,
    };
    let mut content = view()
        .flex_row()
        .items_center()
        .gap(px(space::XS + 2.0))
        .flex_none();
    if let Some(glyph) = glyph {
        content = content.child(icon(
            glyph,
            size::ICON,
            match kind {
                Kind::Primary => palette.on_accent,
                Kind::Secondary => palette.ink,
                Kind::Ghost => palette.faint,
            },
        ));
    }
    content = content.child(
        text(label.clone())
            .text_size(px(type_size::BODY))
            .font_weight(if kind == Kind::Primary {
                FontWeight::MEDIUM
            } else {
                FontWeight::NORMAL
            })
            .text_color(text_color),
    );

    let corner = match kind {
        Kind::Primary | Kind::Secondary => radius::FULL,
        Kind::Ghost => radius::CONTROL,
    };
    let mut control = button()
        .accessibility_label(label)
        .on_press(on_press)
        .min_h(px(size::CONTROL))
        .flex_row()
        .px(px(match kind {
            Kind::Primary => 14.0,
            Kind::Secondary => 12.0,
            Kind::Ghost => 9.0,
        }))
        .rounded(px(corner))
        .items_center()
        .justify_center()
        .transition_colors()
        .duration(motion::FAST)
        .focus_visible(|style| style.shadow(focus_ring()))
        .active(|style| style.opacity(0.72))
        .disabled_style(|style| style.opacity(0.4));
    control = match kind {
        Kind::Primary => control
            .bg(palette.accent)
            .hover(|style| style.opacity(0.88)),
        Kind::Secondary => control
            .bg(palette.well)
            .hover(|style| style.bg(palette.selection)),
        Kind::Ghost => control.hover(|style| style.bg(hover_fill())),
    };
    control.child(content)
}

/// A primary `systemBlue` capsule action.
pub fn primary(
    label: impl Into<SharedString>,
    glyph: Option<Glyph>,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    action(label, glyph, Kind::Primary, on_press)
}

/// A borderless soft-filled secondary Apple action.
pub fn secondary(
    label: impl Into<SharedString>,
    glyph: Option<Glyph>,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    action(label, glyph, Kind::Secondary, on_press)
}

/// A quiet labelled action.
pub fn ghost(label: impl Into<SharedString>, on_press: impl Fn() + 'static) -> impl IntoElement {
    action(label, None, Kind::Ghost, on_press)
}

/// A destructive `systemRed` capsule action (remove confirmation).
pub fn destructive_action(
    label: impl Into<SharedString>,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let palette = palette();
    let label = label.into();
    button()
        .accessibility_label(label.clone())
        .on_press(on_press)
        .min_h(px(size::ROW))
        .px(px(14.0))
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(px(radius::FULL))
        .bg(destructive())
        .transition_colors()
        .duration(motion::FAST)
        .focus_visible(|style| style.shadow(focus_ring()))
        .hover(|style| style.opacity(0.88))
        .active(|style| style.opacity(0.72))
        .child(
            text(label)
                .text_size(px(type_size::BODY))
                .font_weight(FontWeight::MEDIUM)
                .text_color(palette.on_accent),
        )
}

/// A square icon-only button. Its label is what screen readers say.
pub fn icon_button(
    glyph: Glyph,
    label: impl Into<SharedString>,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let palette = palette();
    let label = label.into();
    button()
        .accessibility_label(label)
        .on_press(on_press)
        .w(px(size::CONTROL))
        .h(px(size::CONTROL))
        .rounded(px(radius::FULL))
        .items_center()
        .justify_center()
        .transition_colors()
        .duration(motion::FAST)
        .focus_visible(|style| style.shadow(focus_ring()))
        .hover(|style| style.bg(hover_fill()))
        .active(|style| style.opacity(0.72))
        .disabled_style(|style| style.opacity(0.4))
        .child(icon(glyph, size::ICON_LARGE, palette.muted))
}

/// One room of the macOS sidebar rail. Selected rows use a soft Apple tint
/// with a `systemBlue` icon.
pub fn rail_action(
    label: impl Into<SharedString>,
    glyph: Glyph,
    count: String,
    active: Memo<bool>,
    compact: bool,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let palette = palette();
    let label = label.into();
    let mut control = button()
        .selected(move || active.get())
        .accessibility_label(label.clone())
        .on_press(on_press)
        .min_h(px(size::ROW))
        .flex_row()
        .items_center()
        .gap(px(space::SM))
        .px(px(space::SM))
        .rounded(px(radius::CONTROL))
        .transition_colors()
        .duration(motion::FAST)
        .focus_visible(|style| style.shadow(focus_ring()))
        .hover(|style| style.bg(hover_fill()))
        .active(|style| style.opacity(0.76))
        .bg(move || if active.get() { accent_tint() } else { clear() });
    if compact {
        control = control.w(px(34.0)).px(px(0.0)).justify_center();
        return control.child(dynamic(move || {
            icon(
                glyph,
                size::ICON_LARGE,
                if active.get() {
                    palette.accent
                } else {
                    palette.muted
                },
            )
            .into_element()
        }));
    }
    control = control
        .w_full()
        .child(dynamic(move || {
            icon(
                glyph,
                size::ICON,
                if active.get() {
                    palette.accent
                } else {
                    palette.muted
                },
            )
            .into_element()
        }))
        .child(
            text(label)
                .text_size(px(type_size::BODY))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || {
                    if active.get() {
                        palette.ink
                    } else {
                        palette.muted
                    }
                }),
        )
        .child(view().flex_1())
        .child(
            text(count)
                .font_family(mono_family())
                .text_size(px(type_size::CAPTION))
                .text_color(move || {
                    if active.get() {
                        palette.accent
                    } else {
                        palette.faint
                    }
                }),
        );
    control
}

/// A primary circular icon-only action (the compact Import button).
pub fn primary_icon(
    glyph: Glyph,
    label: impl Into<SharedString>,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let palette = palette();
    let label = label.into();
    button()
        .accessibility_label(label)
        .on_press(on_press)
        .w(px(size::CONTROL))
        .h(px(size::CONTROL))
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(px(radius::FULL))
        .focus_visible(|style| style.shadow(focus_ring()))
        .hover(|style| style.opacity(0.88))
        .active(|style| style.opacity(0.72))
        .disabled_style(|style| style.opacity(0.4))
        .bg(palette.accent)
        .child(icon(glyph, size::ICON, palette.on_accent))
}

/// Wrap rich content (a book card, a cover, a chapter row) in the base
/// button's press, focus and selected behavior.
pub fn content(
    label: impl Into<SharedString>,
    selected: bool,
    on_press: impl Fn() + 'static,
    content: impl IntoElement,
) -> impl IntoElement {
    let label: SharedString = label.into();
    button()
        .selected(selected)
        .accessibility_label(label)
        .on_press(on_press)
        .flex_col()
        .focusable(true)
        .focus_visible(|style| style.shadow(focus_ring()))
        .active(|style| style.opacity(0.92))
        .child(content)
}

/// A selectable rounded card (catalogue book grid) with Apple pointer hover.
pub fn card(
    label: impl Into<SharedString>,
    selected: bool,
    on_press: impl Fn() + 'static,
    content: impl IntoElement,
) -> impl IntoElement {
    let label: SharedString = label.into();
    button()
        .selected(selected)
        .accessibility_label(label)
        .on_press(on_press)
        .flex_col()
        .rounded(px(radius::CARD))
        .transition_colors()
        .duration(motion::FAST)
        .focusable(true)
        .focus_visible(|style| style.shadow(focus_ring()))
        .hover(move |style| {
            if selected {
                style
            } else {
                style.bg(hover_fill())
            }
        })
        .active(|style| style.opacity(0.90))
        .child(content)
}

/// A tiny circular clear button embedded inside a pill search field.
pub fn clear_icon(
    label: impl Into<SharedString>,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let palette = palette();
    button()
        .accessibility_label(label.into())
        .on_press(on_press)
        .w(px(18.0))
        .h(px(18.0))
        .rounded(px(radius::FULL))
        .items_center()
        .justify_center()
        .bg(palette.selection)
        .transition_colors()
        .duration(motion::FAST)
        .focus_visible(|style| style.shadow(focus_ring()))
        .hover(|style| style.opacity(0.82))
        .active(|style| style.opacity(0.64))
        .child(icon(Glyph::Xmark, 10.0, palette.muted))
}

/// A rich, positioned object used as a button (a shelf volume): the base
/// button supplies presses, focus, selected and accessible semantics; the
/// caller owns the object's look and position.
pub fn scene<M>(
    label: impl IntoProp<Option<SharedString>, M>,
    selected: bool,
    on_press: impl Fn() + 'static,
    content: impl IntoElement,
) -> impl IntoElement {
    button()
        .accessibility_label(label)
        .selected(selected)
        .on_press(on_press)
        .w_full()
        .h_full()
        .focusable(true)
        .focus_visible(|style| style.shadow(focus_ring()))
        .transition_opacity()
        .duration(motion::FAST)
        .active(|style| style.opacity(0.94))
        .child(content)
}

/// A quiet text action that a screen or sheet can focus by ref.
pub fn ghost_ref(
    label: impl Into<SharedString>,
    reference: ElementRef,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let palette = palette();
    let label = label.into();
    button()
        .accessibility_label(label.clone())
        .element_ref(&reference)
        .on_press(on_press)
        .min_h(px(size::ROW))
        .flex_row()
        .items_center()
        .justify_center()
        .px(px(space::MD))
        .rounded(px(radius::FULL))
        .focusable(true)
        .focus_visible(|style| style.shadow(focus_ring()))
        .transition_colors()
        .hover(|style| style.bg(hover_fill()))
        .active(|style| style.opacity(0.72))
        .child(
            text(label)
                .text_size(px(type_size::BODY))
                .text_color(palette.muted),
        )
}

/// A primary `systemBlue` capsule action that a sheet can focus by ref.
pub fn primary_ref(
    label: impl Into<SharedString>,
    glyph: Option<Glyph>,
    reference: ElementRef,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let palette = palette();
    let label = label.into();
    let mut content = view().flex_row().items_center().gap(px(space::XS + 2.0));
    if let Some(glyph) = glyph {
        content = content.child(icon(glyph, size::ICON, palette.on_accent));
    }
    content = content.child(
        text(label.clone())
            .text_size(px(type_size::BODY))
            .font_weight(FontWeight::MEDIUM)
            .text_color(palette.on_accent),
    );
    button()
        .accessibility_label(label)
        .element_ref(&reference)
        .on_press(on_press)
        .min_h(px(size::ROW))
        .px(px(16.0))
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(px(radius::FULL))
        .bg(palette.accent)
        .focusable(true)
        .focus_visible(|style| style.shadow(focus_ring()))
        .hover(|style| style.opacity(0.88))
        .active(|style| style.opacity(0.72))
        .child(content)
}

/// A circular icon-only button a sheet can focus by ref (macOS sheet close).
pub fn icon_button_ref(
    glyph: Glyph,
    label: impl Into<SharedString>,
    reference: ElementRef,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let palette = palette();
    let label = label.into();
    button()
        .accessibility_label(label)
        .element_ref(&reference)
        .on_press(on_press)
        .w(px(size::CONTROL))
        .h(px(size::CONTROL))
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(px(radius::FULL))
        .bg(palette.well)
        .focusable(true)
        .focus_visible(|style| style.shadow(focus_ring()))
        .hover(|style| style.bg(palette.selection))
        .active(|style| style.opacity(0.72))
        .child(icon(glyph, size::ICON, palette.muted))
}

/// A borderless soft-filled secondary capsule action a sheet can focus by ref.
pub fn secondary_ref(
    label: impl Into<SharedString>,
    reference: ElementRef,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let palette = palette();
    let label = label.into();
    button()
        .accessibility_label(label.clone())
        .element_ref(&reference)
        .on_press(on_press)
        .min_h(px(size::ROW))
        .px(px(14.0))
        .rounded(px(radius::FULL))
        .bg(palette.well)
        .flex_row()
        .items_center()
        .justify_center()
        .focusable(true)
        .focus_visible(|style| style.shadow(focus_ring()))
        .hover(|style| style.bg(palette.selection))
        .active(|style| style.opacity(0.72))
        .child(
            text(label)
                .text_size(px(type_size::BODY))
                .text_color(palette.ink),
        )
}

/// A compact Apple capsule toggle for reader and comic HUD modes.
pub fn chip(
    label: impl Into<SharedString>,
    active: bool,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let palette = palette();
    let label = label.into();
    button()
        .selected(active)
        .accessibility_label(label.clone())
        .on_press(on_press)
        .h(px(24.0))
        .flex_row()
        .items_center()
        .justify_center()
        .px(px(10.0))
        .rounded(px(radius::FULL))
        .bg(if active { palette.accent } else { clear() })
        .transition_colors()
        .duration(motion::FAST)
        .focus_visible(|style| style.shadow(focus_ring()))
        .hover(move |style| {
            if active {
                style.opacity(0.88)
            } else {
                style.bg(hover_fill())
            }
        })
        .active(|style| style.opacity(0.72))
        .child(
            text(label)
                .text_size(px(type_size::LABEL))
                .font_weight(if active {
                    FontWeight::MEDIUM
                } else {
                    FontWeight::NORMAL
                })
                .text_color(if active {
                    palette.on_accent
                } else {
                    palette.ink
                }),
        )
}
