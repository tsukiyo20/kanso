//! Full-screen first-launch setup wizard (3 concise steps, skippable anytime).
//!
//! Covers the whole window cleanly on first launch so the user can configure
//! Language, Appearance, Update Channel (Stable vs Beta), and an optional
//! Watch Folder before entering the library — or click "Skip" immediately.

use nsh_core::element::ImageSrc;
use nsh_core::prelude::*;

use crate::preferences::{AppearanceMode, Language, UpdateChannel};
use crate::state::AppState;
use crate::ui::button;
use crate::ui::surface;
use crate::ui::titlebar;
use crate::ui::tokens::{
    accent_tint, card_shadow, clear, display_family, palette, radius, space, type_size,
};

/// Full-screen skippable onboarding overlay mounted at the top of the library shell.
pub(super) fn onboarding_overlay(state: AppState) -> View {
    let _lang = state.language();
    if !state.onboarding_open() {
        return view();
    }
    let palette = palette();
    let step = state.onboarding_step();
    let skip = state.clone();
    let back = state.clone();
    let next = state.clone();
    let finish = state.clone();

    let mut dots = view().flex_row().items_center().gap(px(6.0));
    for idx in 0..3 {
        let active = idx == step;
        dots = dots.child(
            view()
                .w(px(if active { 20.0 } else { 6.0 }))
                .h(px(6.0))
                .rounded_full()
                .bg(if active { palette.accent } else { palette.line }),
        );
    }

    let step_body = match step {
        0 => step_welcome_and_style(state.clone()),
        1 => step_updates_and_folder(state.clone()),
        _ => step_ready(),
    };

    let card_w = 560.0_f32.min((window().width.0 - 40.0).max(300.0));
    let card = view()
        .w(px(card_w))
        .rounded(px(18.0))
        .bg(palette.card)
        .border_1()
        .border_color(palette.line)
        .shadow(card_shadow())
        .p(px(28.0))
        .flex_col()
        .gap(px(space::LG))
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .justify_between()
                .child(dots)
                .child(button::ghost(
                    t!("onboarding.skip").to_string(),
                    move || skip.dismiss_onboarding(),
                )),
        )
        .child(step_body)
        .child(surface::hairline_h())
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .justify_between()
                .child(if step > 0 {
                    button::ghost(t!("onboarding.back").to_string(), move || {
                        back.set_onboarding_step(step - 1)
                    })
                    .into_element()
                } else {
                    view().into_element()
                })
                .child(if step < 2 {
                    button::primary(t!("onboarding.next").to_string(), None, move || {
                        next.set_onboarding_step(step + 1)
                    })
                    .into_element()
                } else {
                    button::primary(t!("onboarding.done").to_string(), None, move || {
                        finish.dismiss_onboarding()
                    })
                    .into_element()
                }),
        );

    view()
        .absolute()
        .inset_0()
        .z_index(130)
        .pt(px(titlebar::inset()))
        .bg(palette.paper)
        .items_center()
        .justify_center()
        .child(card)
}

fn brand_emblem() -> View {
    view()
        .w(px(56.0))
        .h(px(56.0))
        .rounded(px(14.0))
        .overflow_hidden()
        .shadow(card_shadow())
        .child(
            image(move || {
                if dark() {
                    ImageSrc::from(&crate::theme::BRAND_LIGHT)
                } else {
                    ImageSrc::from(&crate::theme::BRAND_DARK)
                }
            })
            .w_full()
            .h_full()
            .object_fit(ResizeMode::Cover),
        )
}

fn step_welcome_and_style(state: AppState) -> View {
    let palette = palette();
    let cur_lang = state.language();
    let cur_mode = state.appearance();

    let mut lang_row = view().flex_row().flex_wrap().gap(px(8.0));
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

    let mut mode_row = view().flex_row().flex_wrap().gap(px(8.0));
    for mode in AppearanceMode::ALL {
        let pick = state.clone();
        let label = match mode {
            AppearanceMode::System => t!("settings.appearance.system").to_string(),
            AppearanceMode::Light => t!("settings.appearance.light").to_string(),
            AppearanceMode::Dark => t!("settings.appearance.dark").to_string(),
        };
        mode_row = mode_row.child(button::chip(label, cur_mode == mode, move || {
            pick.set_appearance(mode)
        }));
    }

    view()
        .w_full()
        .flex_col()
        .gap(px(space::LG))
        .child(
            view()
                .flex_col()
                .items_center()
                .gap(px(space::SM))
                .child(brand_emblem())
                .child(
                    text(t!("onboarding.title").to_string())
                        .font_family(display_family())
                        .text_size(px(type_size::DISPLAY))
                        .font_weight(FontWeight::BOLD)
                        .text_color(palette.ink),
                )
                .child(
                    text(t!("onboarding.subtitle").to_string())
                        .text_size(px(type_size::BODY))
                        .text_color(palette.muted),
                ),
        )
        .child(
            view()
                .w_full()
                .flex_col()
                .gap(px(space::XS))
                .child(
                    text(t!("settings.language").to_string())
                        .text_size(px(type_size::CAPTION))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette.muted),
                )
                .child(lang_row),
        )
        .child(
            view()
                .w_full()
                .flex_col()
                .gap(px(space::XS))
                .child(
                    text(t!("settings.appearance").to_string())
                        .text_size(px(type_size::CAPTION))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette.muted),
                )
                .child(mode_row),
        )
}

fn step_updates_and_folder(state: AppState) -> View {
    let palette = palette();
    let cur_channel = state.update_channel();
    let folder = state.watch_folder();
    let pick_folder = state.clone();

    let mut channels = view().w_full().flex_row().gap(px(space::MD));
    for ch in UpdateChannel::ALL {
        let pick = state.clone();
        let active = cur_channel == ch;
        let (title, desc) = match ch {
            UpdateChannel::Stable => (
                t!("updates.channel_stable").to_string(),
                t!("updates.channel_stable_hint").to_string(),
            ),
            UpdateChannel::Beta => (
                t!("updates.channel_beta").to_string(),
                t!("updates.channel_beta_hint").to_string(),
            ),
        };
        let card = view()
            .flex_1()
            .p(px(space::MD))
            .rounded(px(radius::CONTROL))
            .bg(if active { accent_tint() } else { palette.well })
            .border_1()
            .border_color(if active { palette.accent } else { clear() })
            .flex_col()
            .gap(px(4.0))
            .child(
                text(title.clone())
                    .text_size(px(type_size::BODY))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if active { palette.accent } else { palette.ink }),
            )
            .child(
                text(desc)
                    .text_size(px(type_size::CAPTION))
                    .line_height(px(16.0))
                    .text_color(palette.muted),
            );
        channels = channels.child(view().flex_1().child(button::content(
            title,
            active,
            move || pick.set_update_channel(ch),
            card,
        )));
    }

    view()
        .w_full()
        .flex_col()
        .gap(px(space::LG))
        .child(
            view()
                .flex_col()
                .gap(px(4.0))
                .child(
                    text(t!("onboarding.step2_title").to_string())
                        .text_size(px(type_size::HEADLINE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette.ink),
                )
                .child(
                    text(t!("updates.channel").to_string())
                        .text_size(px(type_size::CAPTION))
                        .text_color(palette.muted),
                ),
        )
        .child(channels)
        .child(
            view()
                .w_full()
                .p(px(space::MD))
                .rounded(px(radius::CONTROL))
                .bg(palette.well)
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(space::MD))
                .child(
                    view()
                        .flex_1()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            text(t!("watch.title").to_string())
                                .text_size(px(type_size::BODY))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(palette.ink),
                        )
                        .child(
                            text(if folder.trim().is_empty() {
                                t!("watch.not_set").to_string()
                            } else {
                                folder
                            })
                            .number_of_lines(1)
                            .text_size(px(type_size::CAPTION))
                            .text_color(palette.muted),
                        ),
                )
                .child(button::chip(
                    t!("watch.choose").to_string(),
                    false,
                    move || pick_folder.pick_watch_folder(),
                )),
        )
}

fn step_ready() -> View {
    let palette = palette();
    let pill = |title: String| {
        view()
            .w_full()
            .p(px(space::MD))
            .rounded(px(radius::CONTROL))
            .bg(palette.well)
            .child(
                text(title)
                    .text_size(px(type_size::BODY))
                    .text_color(palette.ink),
            )
    };
    view()
        .w_full()
        .flex_col()
        .gap(px(space::MD))
        .child(
            view()
                .flex_col()
                .items_center()
                .gap(px(space::SM))
                .child(brand_emblem())
                .child(
                    text(t!("onboarding.step3_title").to_string())
                        .text_size(px(type_size::HEADLINE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette.ink),
                )
                .child(
                    text(t!("onboarding.step3_desc").to_string())
                        .text_size(px(type_size::CAPTION))
                        .text_color(palette.muted),
                ),
        )
        .child(pill(t!("onboarding.feature_formats").to_string()))
        .child(pill(t!("onboarding.feature_ai").to_string()))
        .child(pill(t!("onboarding.feature_sync").to_string()))
}
