//! The developer gallery: every shared control in one place, at the current
//! theme. Open it with `⌘⇧D`; it is a review surface, not a product screen.

use std::rc::Rc;

use nsh_core::geometry::Axis;
use nsh_core::prelude::*;

use crate::ui::button;
use crate::ui::dialog;
use crate::ui::icon::Glyph;
use crate::ui::radio;
use crate::ui::segmented;
use crate::ui::tokens::{palette, radius, space, type_size};

/// The gallery dialog.
pub fn gallery(close: impl Fn() + 'static) -> AnyElement {
    let palette = palette();
    let close: Rc<dyn Fn()> = Rc::new(close);
    let close_button = {
        let close = close.clone();
        move || close()
    };
    let height = (window().height.0 - 120.0).clamp(320.0, 640.0);
    let content = view()
        .h_full()
        .flex_col()
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .px(px(space::XL))
                .py(px(space::LG))
                .border_b_1()
                .border_color(palette.line)
                .child(
                    text("UI Gallery")
                        .role(AccessibilityRole::Header)
                        .accessibility_level(1)
                        .text_size(px(type_size::TITLE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette.ink),
                )
                .child(button::icon_button(
                    Glyph::Xmark,
                    "Close".to_string(),
                    close_button,
                )),
        )
        .child(
            scroll().flex_1().w_full().child(
                view()
                    .p(px(space::XL))
                    .flex_col()
                    .gap(px(space::XL))
                    .child(section("Buttons", buttons()))
                    .child(section("Segmented control", segmented_example()))
                    .child(section("Radio group", radio_example()))
                    .child(section("Type", type_example())),
            ),
        );
    dialog::modal("UI Gallery", 680.0, height, move || close(), content).into_element()
}

fn section(label: &str, content: impl IntoElement) -> View {
    let palette = palette();
    view()
        .flex_col()
        .gap(px(space::SM))
        .child(
            text(label.to_string())
                .role(AccessibilityRole::Header)
                .accessibility_level(2)
                .text_size(px(type_size::LABEL))
                .font_weight(FontWeight::MEDIUM)
                .text_color(palette.muted),
        )
        .child(content)
}

fn buttons() -> View {
    let palette = palette();
    view()
        .flex_row()
        .items_center()
        .gap(px(space::SM))
        .child(button::primary("Primary", Some(Glyph::Plus), || {}))
        .child(button::secondary("Secondary", Some(Glyph::Globe), || {}))
        .child(button::ghost("Ghost", || {}))
        .child(button::icon_button(Glyph::More, "More", || {}))
        .child(view().h(px(1.0)).w(px(space::XL)).bg(palette.line))
        .child(button::icon_button(Glyph::Search, "Search", || {}))
}

fn segmented_example() -> AnyElement {
    let selected = signal(0usize);
    dynamic(move || {
        let mut items = Vec::new();
        for (i, label) in ["Covers", "Shelf"].into_iter().enumerate() {
            let pick = selected;
            items.push(
                segmented::item(
                    label.to_string(),
                    if i == 0 { Glyph::Grid } else { Glyph::Library },
                    selected.get() == i,
                    false,
                    i == 0,
                    move || pick.set(i),
                )
                .into_element(),
            );
        }
        segmented::group(items).into_element()
    })
    .into_element()
}

fn radio_example() -> AnyElement {
    let selected = signal(1usize);
    let mut choices = Vec::new();
    for (i, label) in ["System", "Light", "Dark"].into_iter().enumerate() {
        let pick = selected;
        let checked = computed(move || selected.get() == i);
        choices.push(radio::row(label.to_string(), checked, move || pick.set(i)).into_element());
    }
    view()
        .w(px(360.0))
        .rounded(px(radius::CARD))
        .border_1()
        .border_color(palette().line)
        .overflow_hidden()
        .child(radio::group("Appearance", Axis::Vertical, choices))
        .into_element()
}

fn type_example() -> View {
    let palette = palette();
    view()
        .flex_col()
        .gap(px(space::XS))
        .child(
            text("Display")
                .font_family(crate::theme::display_family())
                .text_size(px(type_size::DISPLAY))
                .text_color(palette.ink),
        )
        .child(
            text("Headline")
                .font_family(crate::theme::display_family())
                .text_size(px(type_size::HEADLINE))
                .text_color(palette.ink),
        )
        .child(
            text("Body copy sits here.")
                .text_size(px(type_size::BODY))
                .text_color(palette.ink),
        )
        .child(
            text("Caption / metadata")
                .text_size(px(type_size::CAPTION))
                .text_color(palette.faint),
        )
        .child(
            text("WK-00001")
                .font_family(crate::theme::mono_family())
                .text_size(px(type_size::MICRO))
                .text_color(palette.faint),
        )
}
