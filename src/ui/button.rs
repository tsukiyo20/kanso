//! The app's buttons, built on `nsh/base`'s [`button`] so presses, disabled
//! and keyboard activation keep their native behavior.

use nsh_base::button;
use nsh_core::element::IntoProp;
use nsh_core::prelude::*;

use crate::ui::icon::{Glyph, icon};
use crate::ui::tokens::{
    clear, focus_ring, mono_family, motion, palette, radius, size, space, type_size,
};

/// What a button means in the interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The one decision in a region.
    Primary,
    /// A bordered, secondary action.
    Secondary,
    /// A quiet toolbar action.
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
        Kind::Primary => palette.paper,
        Kind::Secondary | Kind::Ghost => palette.muted,
    };
    let mut content = view()
        .flex_row()
        .items_center()
        .gap(px(space::SM))
        .flex_none();
    if let Some(glyph) = glyph {
        content = content.child(icon(
            glyph,
            size::ICON,
            match kind {
                Kind::Primary => palette.paper,
                Kind::Secondary | Kind::Ghost => palette.faint,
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

    let mut control = button()
        .accessibility_label(label)
        .on_press(on_press)
        .min_h(px(size::CONTROL))
        .flex_row()
        .px(px(match kind {
            Kind::Primary => 12.0,
            Kind::Secondary => 10.0,
            Kind::Ghost => 8.0,
        }))
        .rounded(px(radius::CONTROL))
        .items_center()
        .justify_center()
        .transition_colors()
        .duration(motion::FAST)
        .focus_visible(|style| style.shadow(focus_ring()))
        .active(|style| style.opacity(0.78))
        .disabled_style(|style| style.opacity(0.4));
    control = match kind {
        Kind::Primary => control.bg(palette.ink).hover(|style| style.opacity(0.92)),
        Kind::Secondary => control
            .border_1()
            .border_color(palette.line_strong)
            .hover(|style| style.bg(palette.well)),
        Kind::Ghost => control.hover(|style| style.bg(palette.selection)),
    };
    control.child(content)
}

/// A primary action.
pub fn primary(
    label: impl Into<SharedString>,
    glyph: Option<Glyph>,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    action(label, glyph, Kind::Primary, on_press)
}

/// A bordered secondary action.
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
        .rounded(px(radius::CONTROL))
        .items_center()
        .justify_center()
        .transition_colors()
        .duration(motion::FAST)
        .focus_visible(|style| style.shadow(focus_ring()))
        .hover(|style| style.bg(palette.selection))
        .active(|style| style.opacity(0.78))
        .disabled_style(|style| style.opacity(0.4))
        .child(icon(glyph, size::ICON_LARGE, palette.muted))
}

/// One room of the library rail. The active room is a selected button, so
/// screen readers hear which filter is current and the keyboard can reach
/// every room.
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
        .px(px(space::XS))
        .rounded(px(radius::CONTROL))
        .transition_colors()
        .duration(motion::FAST)
        .focus_visible(|style| style.shadow(focus_ring()))
        .hover(|style| style.bg(palette.selection))
        .active(|style| style.opacity(0.78))
        .bg(move || {
            if active.get() {
                palette.selection
            } else {
                clear()
            }
        });
    if compact {
        control = control.w(px(32.0)).justify_center();
        return control.child(dynamic(move || {
            icon(
                glyph,
                size::ICON_LARGE,
                if active.get() {
                    palette.ink
                } else {
                    palette.faint
                },
            )
            .into_element()
        }));
    }
    control = control
        .w_full()
        .pr(px(space::XS))
        .child(dynamic(move || {
            icon(
                glyph,
                size::ICON,
                if active.get() {
                    palette.ink
                } else {
                    palette.faint
                },
            )
            .into_element()
        }))
        .child(
            text(label)
                .text_size(px(type_size::LABEL))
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
                .text_size(px(type_size::MICRO))
                .text_color(move || {
                    if active.get() {
                        palette.muted
                    } else {
                        palette.faint
                    }
                }),
        );
    control
}

/// A primary icon-only action (the compact Import button).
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
        .rounded(px(radius::CONTROL))
        .focus_visible(|style| style.shadow(focus_ring()))
        .hover(|style| style.opacity(0.92))
        .active(|style| style.opacity(0.78))
        .disabled_style(|style| style.opacity(0.4))
        .bg(palette.ink)
        .child(icon(glyph, size::ICON, palette.paper))
}

/// Wrap rich content (a book card, a cover) in the base button's press,
/// focus and selected behavior without giving it the look of a toolbar
/// button.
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
        .active(|style| style.opacity(0.96))
        .child(content)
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
        .px(px(space::SM))
        .rounded(px(radius::CONTROL))
        .focusable(true)
        .focus_visible(|style| style.shadow(focus_ring()))
        .transition_colors()
        .hover(|style| style.bg(palette.selection))
        .active(|style| style.opacity(0.78))
        .child(
            text(label)
                .text_size(px(type_size::BODY))
                .text_color(palette.muted),
        )
}

/// A primary action that a sheet can focus by ref.
pub fn primary_ref(
    label: impl Into<SharedString>,
    glyph: Option<Glyph>,
    reference: ElementRef,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let palette = palette();
    let label = label.into();
    let mut content = view().flex_row().items_center().gap(px(space::SM));
    if let Some(glyph) = glyph {
        content = content.child(icon(glyph, size::ICON, palette.paper));
    }
    content = content.child(
        text(label.clone())
            .text_size(px(type_size::BODY))
            .font_weight(FontWeight::MEDIUM)
            .text_color(palette.paper),
    );
    button()
        .accessibility_label(label)
        .element_ref(&reference)
        .on_press(on_press)
        .min_h(px(size::ROW))
        .px(px(space::MD))
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(px(radius::CONTROL))
        .bg(palette.ink)
        .focusable(true)
        .focus_visible(|style| style.shadow(focus_ring()))
        .hover(|style| style.opacity(0.92))
        .active(|style| style.opacity(0.78))
        .child(content)
}

/// An icon-only button a sheet can focus by ref.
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
        .active(|style| style.opacity(0.78))
        .child(icon(glyph, size::ICON, palette.muted))
}

/// A secondary action a sheet can focus by ref.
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
        .px(px(space::SM))
        .rounded(px(radius::CONTROL))
        .border_1()
        .border_color(palette.line)
        .flex_row()
        .items_center()
        .justify_center()
        .focusable(true)
        .focus_visible(|style| style.shadow(focus_ring()))
        .hover(|style| style.bg(palette.well))
        .active(|style| style.opacity(0.78))
        .child(
            text(label)
                .text_size(px(type_size::BODY))
                .text_color(palette.muted),
        )
}

/// A small pill toggle for reader and comic modes.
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
        .px(px(space::SM))
        .rounded(px(radius::FULL))
        .border_1()
        .border_color(if active { palette.accent } else { palette.line })
        .bg(if active { palette.accent } else { clear() })
        .transition_colors()
        .focus_visible(|style| style.shadow(focus_ring()))
        .hover(move |style| {
            if active {
                style.opacity(0.9)
            } else {
                style.border_color(palette.accent)
            }
        })
        .active(|style| style.opacity(0.78))
        .child(
            text(label)
                .text_size(px(type_size::LABEL))
                .text_color(if active {
                    palette.on_accent
                } else {
                    palette.muted
                }),
        )
}
