//! Apple vibrancy menus, built on `nsh/base`'s `Menu` so anchoring, keyboard
//! traversal, typeahead, Escape and focus return stay native.

use nsh_base::menu_item;
use nsh_core::element::StyleRefinement;
use nsh_core::prelude::*;

use crate::ui::icon::{Glyph, icon};
use crate::ui::tokens::{
    destructive, destructive_tint, focus_ring, hover_fill, motion, overlay_surface, palette,
    popover_shadow, radius, size, space, type_size,
};

/// The trigger of a menu: the current value and a chevron.
pub fn trigger(
    label: impl Into<SharedString>,
    accessibility: impl Into<SharedString>,
) -> impl IntoElement {
    let palette = palette();
    let label = label.into();
    nsh_base::button()
        .accessibility_label(accessibility.into())
        .role(AccessibilityRole::Button)
        .h(px(size::CONTROL))
        .flex_row()
        .items_center()
        .gap(px(space::XS + 1.0))
        .px(px(10.0))
        .rounded(px(radius::CONTROL))
        .transition_colors()
        .duration(motion::FAST)
        .focus_visible(|style| style.shadow(focus_ring()))
        .hover(|style| style.bg(hover_fill()))
        .active(|style| style.opacity(0.72))
        .child(
            text(label)
                .font_weight(FontWeight::MEDIUM)
                .text_size(px(type_size::BODY))
                .text_color(palette.ink),
        )
        .child(icon(Glyph::ChevronDown, 10.0, palette.faint))
}

/// A circular icon-only menu trigger (used for `···` sheet actions).
pub fn icon_trigger(glyph: Glyph, accessibility: impl Into<SharedString>) -> impl IntoElement {
    let palette = palette();
    nsh_base::button()
        .accessibility_label(accessibility.into())
        .role(AccessibilityRole::Button)
        .w(px(size::CONTROL))
        .h(px(size::CONTROL))
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(px(radius::FULL))
        .bg(palette.well)
        .transition_colors()
        .duration(motion::FAST)
        .focus_visible(|style| style.shadow(focus_ring()))
        .hover(|style| style.bg(palette.selection))
        .active(|style| style.opacity(0.72))
        .child(icon(glyph, size::ICON, palette.muted))
}

/// The vibrancy panel every menu uses: `12 px` corners, `vibrancy/regular`
/// frosted blur, Apple `lg` shadow and zero heavy borders.
pub fn panel_style() -> impl FnOnce(StyleRefinement) -> StyleRefinement {
    move |style| {
        style
            .w(px(188.0))
            .p(px(space::XS + 1.0))
            .bg(overlay_surface())
            .backdrop_blur(px(20.0))
            .backdrop_saturate(1.6)
            .rounded(px(radius::CARD))
            .shadow(popover_shadow())
    }
}

/// A checkable menu item with an icon column and `systemBlue` active check.
pub fn item(
    label: impl Into<SharedString>,
    checked: bool,
    on_select: impl Fn() + 'static,
) -> impl IntoElement {
    let palette = palette();
    let label = label.into();
    menu_item()
        .checked(Some(checked))
        .role(AccessibilityRole::MenuItemRadio)
        .on_select(on_select)
        .h(px(size::ROW))
        .w_full()
        .flex_row()
        .items_center()
        .gap(px(space::SM))
        .px(px(space::SM))
        .rounded(px(radius::SM + 2.0))
        .transition_colors()
        .duration(motion::FAST)
        .focus(|style| style.bg(hover_fill()).shadow(focus_ring()))
        .hover(|style| style.bg(hover_fill()))
        .indicator(if checked {
            icon(Glyph::Check, 12.0, palette.accent).into_element()
        } else {
            view().w(px(12.0)).h(px(12.0)).into_element()
        })
        .child(
            text(label)
                .font_weight(if checked {
                    FontWeight::MEDIUM
                } else {
                    FontWeight::NORMAL
                })
                .text_size(px(type_size::BODY))
                .text_color(if checked { palette.ink } else { palette.muted }),
        )
}

/// A plain or destructive menu action row (no radio checkmark).
pub fn action_item(
    label: impl Into<SharedString>,
    is_destructive: bool,
    on_select: impl Fn() + 'static,
) -> impl IntoElement {
    let palette = palette();
    let label = label.into();
    let hover_bg = if is_destructive {
        destructive_tint()
    } else {
        hover_fill()
    };
    let ink = if is_destructive {
        destructive()
    } else {
        palette.ink
    };
    menu_item()
        .role(AccessibilityRole::Menuitem)
        .on_select(on_select)
        .h(px(size::ROW))
        .w_full()
        .flex_row()
        .items_center()
        .px(px(space::MD))
        .rounded(px(radius::SM + 2.0))
        .transition_colors()
        .duration(motion::FAST)
        .focus(move |style| style.bg(hover_bg).shadow(focus_ring()))
        .hover(move |style| style.bg(hover_bg))
        .child(
            text(label)
                .font_weight(if is_destructive {
                    FontWeight::MEDIUM
                } else {
                    FontWeight::NORMAL
                })
                .text_size(px(type_size::BODY))
                .text_color(ink),
        )
}

/// A menu attached to `trigger`, with the app's shared vibrancy panel and rows.
pub fn menu(
    trigger: impl IntoElement,
    open: impl Fn() -> bool + 'static,
    on_open_change: impl Fn(bool) + 'static,
    items: impl FnOnce() -> Vec<AnyElement>,
) -> impl IntoElement {
    let mut menu = nsh_base::menu()
        .open(move || Some(open()))
        .placement(Placement::Bottom)
        .align(Align::End)
        .offset(px(space::XS + 2.0))
        .on_open_change(move |event: &nsh_base::MenuEvent| {
            if let nsh_base::MenuEvent::OpenChange(next, _) = event {
                on_open_change(*next);
            }
        })
        .popup_style(panel_style())
        .trigger(trigger);
    for item in items() {
        menu = menu.child(item);
    }
    menu
}
