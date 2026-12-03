//! The settings sheet: the light the app is read in, and the language it
//! speaks. Both change at once and are remembered.

use nsh_core::prelude::*;

use crate::preferences::{AppearanceMode, Language};
use crate::state::AppState;
use crate::theme::{clear, palette};
use crate::widgets::controls::icon_button;
use crate::widgets::icons::{Glyph, icon};

/// The settings sheet over the shelf, when it is open.
pub fn settings_sheet(state: AppState) -> Vec<View> {
    if !state.settings_open.get() {
        return Vec::new();
    }
    let palette = palette();
    let close = state.clone();
    let backdrop = view()
        .absolute()
        .inset_0()
        .z_index(200)
        .bg(rgba(0x121215b8))
        .opacity(0.5)
        .backdrop_blur(px(3.0))
        .on_press(move || close.close_settings());

    let card_height = (window().height.0 - 100.0).clamp(360.0, 480.0);
    let card = view()
        .w(px(560.0))
        .h(px(card_height))
        .rounded(px(16.0))
        .overflow_hidden()
        .bg(palette.card)
        .border_1()
        .border_color(palette.line)
        .shadow([
            BoxShadow {
                offset_y: px(24.0),
                blur: px(70.0),
                color: rgba(0x00000055).into(),
                ..BoxShadow::default()
            },
            BoxShadow {
                offset_y: px(2.0),
                blur: px(8.0),
                color: rgba(0x00000026).into(),
                ..BoxShadow::default()
            },
        ])
        .flex_col()
        .child(header(state.clone()))
        .child(view().h(px(1.0)).w_full().bg(palette.line))
        .child(
            scroll().flex_1().w_full().child(
                view()
                    .p(px(24.0))
                    .flex_col()
                    .gap(px(22.0))
                    .child(appearance_section(state.clone()))
                    .child(language_section(state.clone()))
                    .child(about_section()),
            ),
        );

    let layer = view()
        .absolute()
        .inset_0()
        .z_index(201)
        .items_center()
        .justify_center()
        .pointer_events(PointerEvents::BoxNone)
        .child(card);
    vec![backdrop, layer]
}

/// The sheet's name and the way out.
fn header(state: AppState) -> View {
    let close = state;
    view()
        .flex_row()
        .items_center()
        .justify_between()
        .px(px(24.0))
        .py(px(16.0))
        .child(
            text(move || t!("settings.title"))
                .text_size(px(19.0))
                .font_weight(FontWeight::SEMIBOLD),
        )
        .child(icon_button(
            Glyph::Xmark,
            move || t!("settings.close"),
            move || close.close_settings(),
        ))
}

/// Three lights: follow the system, or stay light or dark.
fn appearance_section(state: AppState) -> View {
    let palette = palette();
    let mut row = view().flex_row().w_full().gap(px(10.0));
    for mode in AppearanceMode::ALL {
        let pick = state.clone();
        row = row.child(appearance_card(state.clone(), mode, move || {
            pick.set_appearance(mode)
        }));
    }
    view()
        .flex_col()
        .gap(px(10.0))
        .child(
            text(move || t!("settings.appearance"))
                .text_size(px(11.0))
                .font_weight(FontWeight::MEDIUM)
                .letter_spacing(px(0.7))
                .text_color(palette.muted),
        )
        .child(row)
}

/// One light, with a small room drawn in it.
fn appearance_card(state: AppState, mode: AppearanceMode, on_press: impl Fn() + 'static) -> View {
    let palette = palette();
    let active = state.appearance.get() == mode;
    let (paper, card, ink) = match mode {
        AppearanceMode::System => (rgb(0xf4f3ef), rgb(0xf0eee6), rgb(0x181816)),
        AppearanceMode::Light => (rgb(0xf4f3ef), rgb(0xfbfaf6), rgb(0x181816)),
        AppearanceMode::Dark => (rgb(0x191919), rgb(0x242422), rgb(0xf2f1ec)),
    };
    let glyph = match mode {
        AppearanceMode::System => Glyph::System,
        AppearanceMode::Light => Glyph::Sun,
        AppearanceMode::Dark => Glyph::Moon,
    };
    view()
        .flex_1()
        .rounded(px(10.0))
        .border_2()
        .border_color(if active { palette.accent } else { palette.line })
        .bg(if active { palette.selection } else { clear() })
        .transition_colors()
        .hover(|style| style.border_color(palette.accent))
        .role(AccessibilityRole::Button)
        .on_press(on_press)
        .child(
            view()
                .m(px(5.0))
                .h(px(54.0))
                .rounded(px(6.0))
                .overflow_hidden()
                .bg(paper)
                .child(
                    view()
                        .absolute()
                        .top(px(6.0))
                        .left(px(7.0))
                        .right(px(7.0))
                        .h(px(18.0))
                        .rounded(px(3.0))
                        .bg(card),
                )
                .child(
                    view()
                        .absolute()
                        .top(px(12.0))
                        .left(px(12.0))
                        .w(px(22.0))
                        .h(px(2.0))
                        .rounded(px(1.0))
                        .bg(ink),
                )
                .child(
                    view()
                        .absolute()
                        .top(px(18.0))
                        .left(px(12.0))
                        .w(px(14.0))
                        .h(px(2.0))
                        .rounded(px(1.0))
                        .bg(ink)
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
                        .gap(px(4.0))
                        .child(view().flex_1().rounded(px(2.0)).bg(ink).opacity(0.14))
                        .child(view().flex_1().rounded(px(2.0)).bg(ink).opacity(0.09)),
                ),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .px(px(9.0))
                .pb(px(7.0))
                .child(
                    text(move || appearance_name(mode))
                        .text_size(px(11.0))
                        .font_weight(if active {
                            FontWeight::MEDIUM
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(if active { palette.ink } else { palette.muted }),
                )
                .child(icon(
                    glyph,
                    13.0,
                    if active {
                        palette.accent
                    } else {
                        palette.faint
                    },
                )),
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
    let mut rows = view()
        .rounded(px(10.0))
        .border_1()
        .border_color(palette.line)
        .overflow_hidden()
        .flex_col();
    for (index, language) in Language::ALL.into_iter().enumerate() {
        let pick = state.clone();
        let active = state.language.get() == language;
        let row = view()
            .w_full()
            .h(px(38.0))
            .flex_row()
            .items_center()
            .justify_between()
            .px(px(14.0))
            .bg(if active { palette.selection } else { clear() })
            .transition_colors()
            .hover(|style| style.bg(palette.selection))
            .role(AccessibilityRole::Button)
            .on_press(move || pick.set_language(language))
            .child(
                text(move || language_name(language))
                    .text_size(px(13.0))
                    .text_color(palette.ink),
            )
            .child(if active {
                icon(Glyph::Check, 15.0, palette.accent).into_element()
            } else {
                view().into_element()
            });
        if index > 0 {
            rows = rows.child(view().h(px(1.0)).w_full().bg(palette.line));
        }
        rows = rows.child(row);
    }
    view()
        .flex_col()
        .gap(px(10.0))
        .child(
            text(move || t!("settings.language"))
                .text_size(px(11.0))
                .font_weight(FontWeight::MEDIUM)
                .letter_spacing(px(0.7))
                .text_color(palette.muted),
        )
        .child(rows)
        .child(
            text(move || t!("settings.language.hint"))
                .text_size(px(11.0))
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
        .gap(px(7.0))
        .child(
            text(move || t!("settings.about"))
                .text_size(px(11.0))
                .font_weight(FontWeight::MEDIUM)
                .letter_spacing(px(0.7))
                .text_color(palette.muted),
        )
        .child(
            text(move || t!("settings.about_body"))
                .text_size(px(12.0))
                .text_color(palette.ink),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .child(
                    text(move || t!("settings.version", version = env!("CARGO_PKG_VERSION")))
                        .text_size(px(10.0))
                        .text_color(palette.faint),
                )
                .child(
                    text(move || t!("settings.license"))
                        .text_size(px(10.0))
                        .text_color(palette.faint),
                )
                .child(text("Sukima").text_size(px(10.0)).text_color(palette.faint)),
        )
}
