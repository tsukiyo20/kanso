//! First-launch skippable quick-setup card shown at the top of the library.
//!
//! Lets first-time readers pick Language, Appearance, Update Channel
//! (Stable formal releases vs Beta prereleases), and an optional Watch Folder
//! without blocking the library below.

use nsh_core::prelude::*;

use crate::preferences::{AppearanceMode, Language, UpdateChannel};
use crate::state::AppState;
use crate::ui::button;
use crate::ui::surface;
use crate::ui::tokens::{card_shadow, palette, radius, space, type_size};

/// Non-blocking Apple-style welcome setup card for first-time users.
pub(super) fn onboarding_banner(state: AppState, margin: f32) -> View {
    let _lang = state.language();
    if !state.onboarding_open() {
        return view();
    }
    let palette = palette();
    let skip = state.clone();
    let done = state.clone();
    let watch = state.clone();
    let cur_lang = state.language();
    let cur_appearance = state.appearance();
    let cur_channel = state.update_channel();

    let mut lang_row = view().flex_row().flex_wrap().items_center().gap(px(6.0));
    for lang in Language::ALL {
        let pick = state.clone();
        let label = match lang {
            Language::System => t!("settings.language.system").to_string(),
            Language::English => "English".to_owned(),
            Language::Chinese => "简体中文".to_owned(),
            Language::TraditionalChinese => "繁體中文".to_owned(),
        };
        lang_row = lang_row.child(button::chip(label, cur_lang == lang, move || {
            pick.set_language(lang)
        }));
    }

    let mut appearance_row = view().flex_row().flex_wrap().items_center().gap(px(6.0));
    for mode in AppearanceMode::ALL {
        let pick = state.clone();
        let label = match mode {
            AppearanceMode::System => t!("settings.appearance.system").to_string(),
            AppearanceMode::Light => t!("settings.appearance.light").to_string(),
            AppearanceMode::Dark => t!("settings.appearance.dark").to_string(),
        };
        appearance_row =
            appearance_row.child(button::chip(label, cur_appearance == mode, move || {
                pick.set_appearance(mode)
            }));
    }

    let mut channel_row = view().flex_row().flex_wrap().items_center().gap(px(6.0));
    for ch in UpdateChannel::ALL {
        let pick = state.clone();
        let label = match ch {
            UpdateChannel::Stable => t!("updates.channel_stable").to_string(),
            UpdateChannel::Beta => t!("updates.channel_beta").to_string(),
        };
        channel_row = channel_row.child(button::chip(label, cur_channel == ch, move || {
            pick.set_update_channel(ch)
        }));
    }

    view()
        .w_full()
        .flex_none()
        .px(px(margin))
        .pt(px(space::MD))
        .child(
            view()
                .w_full()
                .rounded(px(radius::CARD))
                .bg(palette.card)
                .border_1()
                .border_color(palette.line)
                .shadow(card_shadow())
                .p(px(space::LG))
                .flex_col()
                .gap(px(space::MD))
                .child(
                    view()
                        .w_full()
                        .flex_row()
                        .items_start()
                        .justify_between()
                        .gap(px(space::MD))
                        .child(
                            view()
                                .flex_1()
                                .flex_col()
                                .gap(px(2.0))
                                .child(
                                    text(t!("onboarding.title").to_string())
                                        .text_size(px(type_size::SUBHEAD))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(palette.ink),
                                )
                                .child(
                                    text(t!("onboarding.subtitle").to_string())
                                        .text_size(px(type_size::CAPTION))
                                        .text_color(palette.muted),
                                ),
                        )
                        .child(button::ghost(
                            t!("onboarding.skip").to_string(),
                            move || skip.dismiss_onboarding(),
                        )),
                )
                .child(surface::hairline_h())
                .child(
                    view()
                        .w_full()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(px(space::LG))
                        .child(
                            view()
                                .flex_col()
                                .gap(px(4.0))
                                .child(
                                    text(t!("settings.language").to_string())
                                        .text_size(px(type_size::CAPTION))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(palette.muted),
                                )
                                .child(lang_row),
                        )
                        .child(
                            view()
                                .flex_col()
                                .gap(px(4.0))
                                .child(
                                    text(t!("settings.appearance").to_string())
                                        .text_size(px(type_size::CAPTION))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(palette.muted),
                                )
                                .child(appearance_row),
                        )
                        .child(
                            view()
                                .flex_col()
                                .gap(px(4.0))
                                .child(
                                    text(t!("updates.channel").to_string())
                                        .text_size(px(type_size::CAPTION))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(palette.muted),
                                )
                                .child(channel_row),
                        ),
                )
                .child(
                    view()
                        .w_full()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(space::SM))
                        .child(button::ghost(t!("watch.choose").to_string(), move || {
                            watch.pick_watch_folder()
                        }))
                        .child(button::primary(
                            t!("onboarding.done").to_string(),
                            None,
                            move || done.dismiss_onboarding(),
                        )),
                ),
        )
}
