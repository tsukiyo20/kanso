//! The app's menus, built on `nsh/base`'s `Menu` so anchoring, keyboard
//! traversal, typeahead, Escape and focus return keep their native behavior.

use nsh_base::menu_item;
use nsh_core::element::StyleRefinement;
use nsh_core::prelude::*;

use crate::ui::icon::{Glyph, icon};
use crate::ui::tokens::{focus_ring, palette, popover_shadow, radius, size, space, type_size};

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
        .gap(px(space::XS))
        .px(px(space::SM))
        .rounded(px(radius::CONTROL))
        .transition_colors()
        .focus_visible(|style| style.shadow(focus_ring()))
        .hover(|style| style.bg(palette.selection))
        .active(|style| style.opacity(0.78))
        .child(
            text(label)
                .font_weight(FontWeight::MEDIUM)
                .text_size(px(type_size::BODY))
                .text_color(palette.ink),
        )
        .child(icon(Glyph::ChevronDown, 10.0, palette.faint))
}

/// The panel every menu uses: popover surface, one border, one shadow.
pub fn panel_style() -> impl FnOnce(StyleRefinement) -> StyleRefinement {
    let palette = palette();
    move |style| {
        style
            .w(px(180.0))
            .p(px(space::XS))
            .bg(palette.popover)
            .rounded(px(radius::CONTROL))
            .border_1()
            .border_color(palette.line_strong)
            .shadow(popover_shadow())
    }
}

/// A checkable menu item with an icon column and a fixed row height.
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
        .rounded(px(radius::SM))
        .transition_colors()
        .focus(|style| style.bg(palette.selection).shadow(focus_ring()))
        .hover(|style| style.bg(palette.selection))
        .indicator(if checked {
            icon(Glyph::Check, 12.0, palette.ink).into_element()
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

/// A menu attached to `trigger`, with the app's shared panel and rows.
///
/// `open` is a read of the owner's state, controlled so the trigger and
/// Escape give focus back through the base Menu, and a chosen row can close
/// the menu at once.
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
        .offset(px(space::XS))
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
