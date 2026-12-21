//! Settings: the light the app is read in, and the language it speaks. Both
//! change at once and are remembered.
//!
//! The surface is the app's `ui::dialog` (an `nsh/base` Dialog), so the
//! scrim, the focus trap, Escape and the screen-reader name are native. The
//! choices are RadioGroups: one Tab stop each, arrow keys between the
//! choices, checked states spoken.

use nsh_core::geometry::Axis;
use nsh_core::prelude::*;

use crate::preferences::{AppearanceMode, Language, UpdateChannel};
use crate::state::AppState;
use crate::ui::button;
use crate::ui::dialog;
use crate::ui::icon::Glyph;
use crate::ui::preview::{self, PreviewTone};
use crate::ui::radio;
use crate::ui::surface;
use crate::ui::tokens::{card_shadow, palette, radius, space, type_size};

/// The settings dialog over the library, when it is open.
pub fn settings_sheet(state: AppState) -> AnyElement {
    let _lang = state.language();
    if !state.settings_open() {
        return view().into_element();
    }
    let close = state.clone();
    let height = (window().height.0 - 100.0).clamp(360.0, 560.0);
    let content = view()
        .h_full()
        .flex_col()
        .child(header(state.clone()))
        .child(surface::hairline_h())
        .child(
            scroll().flex_1().w_full().child(
                view()
                    .p(px(space::XL))
                    .flex_col()
                    .gap(px(space::XL))
                    .child(appearance_section(state.clone()))
                    .child(language_section(state.clone()))
                    .child(dynamic({
                        let s = state.clone();
                        move || ai_section(s.clone())
                    }))
                    .child(dynamic({
                        let s = state.clone();
                        move || watch_folder_section(s.clone())
                    }))
                    .child(dynamic({
                        let s = state.clone();
                        move || dictionary_section(s.clone())
                    }))
                    .child(dynamic(move || about_section(state.clone()))),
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
    let close_ref = state.settings_close();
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
        let checked = computed(move || active.appearance() == mode);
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
    preview::appearance(tone)
}

/// Local AI translation & reading assistant configuration entry.
fn ai_section(state: AppState) -> View {
    let palette = palette();
    let config = state.ai_config();
    let open = state;
    view()
        .flex_col()
        .gap(px(space::SM))
        .child(section_label(t!("ai.settings_title").to_string()))
        .child(
            view()
                .w_full()
                .rounded(px(radius::CARD))
                .bg(palette.card)
                .border_1()
                .border_color(palette.line)
                .shadow(card_shadow())
                .px(px(space::LG))
                .py(px(space::MD))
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
                            text(if config.text_model.is_empty() {
                                config.preset.label().to_owned()
                            } else {
                                format!("{} · {}", config.preset.label(), config.text_model)
                            })
                            .text_size(px(type_size::BODY))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(palette.ink),
                        )
                        .child(
                            text(t!("ai.settings_subtitle").to_string())
                                .text_size(px(type_size::CAPTION))
                                .text_color(palette.muted),
                        ),
                )
                .child(button::chip(
                    t!("ai.configure_models").to_string(),
                    false,
                    move || open.open_ai_settings(),
                )),
        )
}

/// Watch-folder configuration for automatic background book discovery.
fn watch_folder_section(state: AppState) -> View {
    let palette = palette();
    let folder = state.watch_folder();
    let scanning = state.watch_scanning();
    let configured = !folder.trim().is_empty();
    let pick = state.clone();
    let scan = state.clone();
    let clear = state;
    view()
        .flex_col()
        .gap(px(space::SM))
        .child(section_label(t!("watch.title").to_string()))
        .child(
            view()
                .w_full()
                .rounded(px(radius::CARD))
                .bg(palette.card)
                .border_1()
                .border_color(palette.line)
                .shadow(card_shadow())
                .px(px(space::LG))
                .py(px(space::MD))
                .flex_col()
                .gap(px(space::SM))
                .child(
                    view()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            text(if configured {
                                folder
                            } else {
                                t!("watch.not_set").to_string()
                            })
                            .number_of_lines(1)
                            .text_size(px(type_size::BODY))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(palette.ink),
                        )
                        .child(
                            text(t!("watch.subtitle").to_string())
                                .text_size(px(type_size::CAPTION))
                                .text_color(palette.muted),
                        ),
                )
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(px(space::XS))
                        .child(button::chip(
                            t!("watch.choose").to_string(),
                            false,
                            move || pick.pick_watch_folder(),
                        ))
                        .child(if configured {
                            button::chip(
                                if scanning {
                                    t!("watch.scanning").to_string()
                                } else {
                                    t!("watch.scan_now").to_string()
                                },
                                scanning,
                                move || scan.scan_watch_folder(false),
                            )
                            .into_element()
                        } else {
                            view().into_element()
                        })
                        .child(if configured {
                            button::ghost(t!("library.batch_clear").to_string(), move || {
                                clear.clear_watch_folder()
                            })
                            .into_element()
                        } else {
                            view().into_element()
                        }),
                ),
        )
}

/// Offline dictionary management for 0ms raw-text lookup.
fn dictionary_section(state: AppState) -> View {
    let palette = palette();
    let (dicts, entries) = state.dict_stats();
    let import = state;
    view()
        .flex_col()
        .gap(px(space::SM))
        .child(section_label(t!("vocab.dict_title").to_string()))
        .child(
            view()
                .w_full()
                .rounded(px(radius::CARD))
                .bg(palette.card)
                .border_1()
                .border_color(palette.line)
                .shadow(card_shadow())
                .px(px(space::LG))
                .py(px(space::MD))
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
                            text(if dicts > 0 {
                                t!("vocab.dict_loaded", dicts = dicts, entries = entries)
                                    .to_string()
                            } else {
                                t!("vocab.dict_empty").to_string()
                            })
                            .text_size(px(type_size::BODY))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(palette.ink),
                        )
                        .child(
                            text(t!("vocab.dict_subtitle").to_string())
                                .text_size(px(type_size::CAPTION))
                                .text_color(palette.muted),
                        ),
                )
                .child(button::chip(
                    t!("vocab.dict_import").to_string(),
                    false,
                    move || import.import_dictionary(),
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
    let mut choices = Vec::new();
    for (index, language) in Language::ALL.into_iter().enumerate() {
        let active = state.clone();
        let pick = state.clone();
        let checked = computed(move || active.language() == language);
        if index > 0 {
            choices.push(
                view()
                    .w_full()
                    .pl(px(space::LG))
                    .child(surface::hairline_h())
                    .into_element(),
            );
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
                .bg(palette.card)
                .shadow(card_shadow())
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

/// The edition: what this is, under what license, dual-channel updater, and onboarding shortcut.
fn about_section(state: AppState) -> View {
    let palette = palette();
    let channel = state.update_channel();
    let checking = state.update_checking();
    let progress = state.update_progress();
    let status = state.update_status();
    let beta = state.beta_update();
    let check = state.clone();
    let download_beta = state.clone();
    let open_beta = state.clone();
    let reopen = state.clone();

    let mut channel_chips = view().flex_row().items_center().gap(px(6.0));
    for choice in UpdateChannel::ALL {
        let pick = state.clone();
        let label = match choice {
            UpdateChannel::Stable => t!("updates.channel_stable").to_string(),
            UpdateChannel::Beta => t!("updates.channel_beta").to_string(),
        };
        channel_chips = channel_chips.child(button::chip(label, channel == choice, move || {
            pick.set_update_channel(choice)
        }));
    }

    let mut card = view()
        .flex_col()
        .gap(px(space::SM))
        .p(px(space::LG))
        .rounded(px(radius::CARD))
        .bg(palette.card)
        .shadow(card_shadow())
        .child(
            text(move || t!("settings.about_body"))
                .text_size(px(type_size::BODY))
                .line_height(px(20.0))
                .text_color(palette.ink),
        )
        .child(surface::hairline_h())
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(space::SM))
                .child(
                    view()
                        .flex_1()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            text(t!("updates.channel").to_string())
                                .text_size(px(type_size::BODY))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(palette.ink),
                        )
                        .child(
                            text(match channel {
                                UpdateChannel::Stable => t!("updates.channel_stable_hint"),
                                UpdateChannel::Beta => t!("updates.channel_beta_hint"),
                            })
                            .text_size(px(type_size::CAPTION))
                            .text_color(palette.muted),
                        ),
                )
                .child(channel_chips),
        );

    if status.is_some() || progress.is_some() {
        let mut status_box = view()
            .w_full()
            .px(px(space::MD))
            .py(px(space::SM))
            .rounded(px(radius::CONTROL))
            .bg(palette.well)
            .flex_col()
            .gap(px(space::XS));

        if let Some(msg) = status {
            let mut top_row = view()
                .w_full()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(space::SM))
                .child(
                    text(msg)
                        .text_size(px(type_size::CAPTION))
                        .text_color(palette.accent),
                );
            if let Some(ref rel) = beta {
                let mut btns = view().flex_row().items_center().gap(px(space::XS));
                if rel.asset_url.is_some() {
                    btns = btns.child(button::chip(
                        t!("updates.download_install").to_string(),
                        true,
                        move || download_beta.download_beta_update(),
                    ));
                }
                btns = btns.child(button::ghost(
                    t!("updates.download_beta").to_string(),
                    move || open_beta.open_beta_update(),
                ));
                top_row = top_row.child(btns);
            }
            status_box = status_box.child(top_row);
        }

        if let Some(frac) = progress {
            let percent = if frac < 0.0 {
                35.0
            } else {
                (frac.clamp(0.0, 1.0) * 100.0).max(6.0)
            };
            status_box = status_box.child(
                view()
                    .w_full()
                    .h(px(5.0))
                    .rounded_full()
                    .overflow_hidden()
                    .bg(palette.line)
                    .child(
                        view()
                            .h_full()
                            .w(relative(percent / 100.0))
                            .rounded_full()
                            .bg(palette.accent),
                    ),
            );
        }
        card = card.child(status_box);
    }

    card = card.child(
        view()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(space::SM))
            .pt(px(space::XS))
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(space::MD))
                    .child(
                        text(move || t!("settings.version", version = env!("CARGO_PKG_VERSION")))
                            .text_size(px(type_size::LABEL))
                            .text_color(palette.faint),
                    )
                    .child(
                        text(move || t!("settings.license"))
                            .text_size(px(type_size::LABEL))
                            .text_color(palette.faint),
                    ),
            )
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(space::XS))
                    .child(button::ghost(
                        t!("onboarding.reopen").to_string(),
                        move || reopen.reopen_onboarding(),
                    ))
                    .child(button::chip(
                        if checking {
                            t!("updates.checking").to_string()
                        } else {
                            t!("settings.check_updates").to_string()
                        },
                        checking,
                        move || check.check_for_updates(false),
                    )),
            ),
    );

    view()
        .flex_col()
        .gap(px(space::SM))
        .child(section_label(t!("settings.about").to_string()))
        .child(card)
}
