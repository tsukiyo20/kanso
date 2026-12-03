//! Settings: the light the app is read in, and the language it speaks. Both
//! change at once and are remembered.
//!
//! The surface is the app's `ui::dialog` (an `nsh/base` Dialog), so the
//! scrim, the focus trap, Escape and the screen-reader name are native. The
//! choices are RadioGroups: one Tab stop each, arrow keys between the
//! choices, checked states spoken.

use nsh_core::geometry::Axis;
use nsh_core::prelude::*;

use crate::preferences::{AppearanceMode, Language};
use crate::state::AppState;
use crate::ui::button;
use crate::ui::dialog;
use crate::ui::icon::Glyph;
use crate::ui::radio;
use crate::ui::tokens::{PreviewTone, palette, preview, radius, space, type_size};

/// The settings dialog over the library, when it is open.
pub fn settings_sheet(state: AppState) -> AnyElement {
    if !state.settings_open.get() {
        return view().into_element();
    }
    let close = state.clone();
    let height = (window().height.0 - 100.0).clamp(360.0, 560.0);
    let content = view()
        .h_full()
        .flex_col()
        .child(header(state.clone()))
        .child(view().h(px(1.0)).w_full().flex_none().bg(palette().line))
        .child(
            scroll().flex_1().w_full().child(
                view()
                    .p(px(space::XL))
                    .flex_col()
                    .gap(px(space::XL))
                    .child(appearance_section(state.clone()))
                    .child(language_section(state.clone()))
                    .child(about_section()),
            ),
        );
    dialog::modal(
        t!("settings.title").to_string(),
        560.0,
        height,
        move || close.close_settings(),
        content,
    )
    .into_element()
}

/// The dialog's name and the way out.
fn header(state: AppState) -> View {
    let palette = palette();
    let close_ref = state.settings_close;
    let close = state;
    view()
        .flex_row()
        .items_center()
        .justify_between()
        .px(px(space::XL))
        .py(px(space::LG))
        .child(
            text(move || t!("settings.title"))
                .role(AccessibilityRole::Header)
                .accessibility_level(1)
                .text_size(px(type_size::TITLE))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(palette.ink),
        )
        .child(button::icon_button_ref(
            Glyph::Xmark,
            t!("settings.close").to_string(),
            close_ref,
            move || close.close_settings(),
        ))
}

/// A section name with heading semantics; no tracking and no mono face on
/// translated text.
fn section_label(label: impl Into<SharedString>) -> impl IntoElement {
    let palette = palette();
    text(label.into())
        .role(AccessibilityRole::Header)
        .accessibility_level(2)
        .text_size(px(type_size::LABEL))
        .font_weight(FontWeight::MEDIUM)
        .text_color(palette.muted)
}

/// Three lights: follow the system, or stay light or dark.
fn appearance_section(state: AppState) -> View {
    let mut cards = Vec::new();
    for mode in AppearanceMode::ALL {
        let active = state.clone();
        let pick = state.clone();
        let checked = computed(move || active.appearance.get() == mode);
        cards.push(
            radio::card(
                appearance_name(mode),
                checked,
                move || pick.set_appearance(mode),
                appearance_preview(mode),
            )
            .into_element(),
        );
    }
    view()
        .flex_col()
        .gap(px(space::SM))
        .child(section_label(t!("settings.appearance").to_string()))
        .child(radio::group(
            t!("settings.appearance").to_string(),
            Axis::Horizontal,
            cards,
        ))
}

/// A small room drawn in the light the card offers.
fn appearance_preview(mode: AppearanceMode) -> View {
    let tone = match mode {
        AppearanceMode::System => PreviewTone::System,
        AppearanceMode::Light => PreviewTone::Light,
        AppearanceMode::Dark => PreviewTone::Dark,
    };
    let sample = preview(tone);
    view()
        .h(px(54.0))
        .w_full()
        .rounded(px(radius::CONTROL))
        .overflow_hidden()
        .bg(sample.paper)
        .child(
            view()
                .absolute()
                .top(px(6.0))
                .left(px(7.0))
                .right(px(7.0))
                .h(px(18.0))
                .rounded(px(radius::SM))
                .bg(sample.card),
        )
        .child(
            view()
                .absolute()
                .top(px(12.0))
                .left(px(12.0))
                .w(px(22.0))
                .h(px(2.0))
                .rounded(px(1.0))
                .bg(sample.ink),
        )
        .child(
            view()
                .absolute()
                .top(px(18.0))
                .left(px(12.0))
                .w(px(14.0))
                .h(px(2.0))
                .rounded(px(1.0))
                .bg(sample.ink)
                .opacity(0.42),
        )
        .child(
            view()
                .absolute()
                .top(px(30.0))
                .left(px(7.0))
                .right(px(7.0))
                .bottom(px(6.0))
                .flex_row()
                .gap(px(space::XS))
                .child(
                    view()
                        .flex_1()
                        .rounded(px(radius::SM))
                        .bg(sample.ink)
                        .opacity(0.14),
                )
                .child(
                    view()
                        .flex_1()
                        .rounded(px(radius::SM))
                        .bg(sample.ink)
                        .opacity(0.09),
                ),
        )
}

/// The name of an appearance in the language the app speaks.
fn appearance_name(mode: AppearanceMode) -> SharedString {
    match mode {
        AppearanceMode::System => t!("settings.appearance.system").into(),
        AppearanceMode::Light => t!("settings.appearance.light").into(),
        AppearanceMode::Dark => t!("settings.appearance.dark").into(),
    }
}

/// The languages the app carries, with the chosen one marked.
fn language_section(state: AppState) -> View {
    let palette = palette();
    let mut choices = Vec::new();
    for (index, language) in Language::ALL.into_iter().enumerate() {
        let active = state.clone();
        let pick = state.clone();
        let checked = computed(move || active.language.get() == language);
        if index > 0 {
            choices.push(view().h(px(1.0)).w_full().bg(palette.line).into_element());
        }
        choices.push(
            radio::row(language_name(language), checked, move || {
                pick.set_language(language)
            })
            .into_element(),
        );
    }
    view()
        .flex_col()
        .gap(px(space::SM))
        .child(section_label(t!("settings.language").to_string()))
        .child(
            view()
                .rounded(px(radius::CARD))
                .border_1()
                .border_color(palette.line)
                .overflow_hidden()
                .child(radio::group(
                    t!("settings.language").to_string(),
                    Axis::Vertical,
                    choices,
                )),
        )
        .child(
            text(move || t!("settings.language.hint"))
                .text_size(px(type_size::LABEL))
                .text_color(palette.faint),
        )
}

/// The name of a language in the language the app speaks.
fn language_name(language: Language) -> SharedString {
    match language {
        Language::System => t!("settings.language.system").into(),
        Language::English => "English".into(),
        Language::Chinese => "简体中文".into(),
        Language::TraditionalChinese => "繁體中文".into(),
    }
}

/// The edition: what this is, and under what license.
fn about_section() -> View {
    let palette = palette();
    view()
        .flex_col()
        .gap(px(space::SM))
        .child(section_label(t!("settings.about").to_string()))
        .child(
            text(move || t!("settings.about_body"))
                .text_size(px(type_size::BODY))
                .text_color(palette.ink),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(space::SM))
                .child(
                    text(move || t!("settings.version", version = env!("CARGO_PKG_VERSION")))
                        .text_size(px(type_size::MICRO))
                        .text_color(palette.faint),
                )
                .child(
                    text(move || t!("settings.license"))
                        .text_size(px(type_size::MICRO))
                        .text_color(palette.faint),
                )
                .child(
                    text("Sukima")
                        .text_size(px(type_size::MICRO))
                        .text_color(palette.faint),
                ),
        )
}
