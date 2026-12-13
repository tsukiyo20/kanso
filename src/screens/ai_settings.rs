//! Local & OpenAI-compatible AI model configuration modal.
//!
//! Shared by both the Library (Settings) and the Reader (`AI` popover), so
//! readers can switch between Ollama, LM Studio, llama.cpp, or custom
//! endpoints and detect local models without leaving their current book.

use kanso_ai::AiProviderPreset;
use nsh_core::element::input;
use nsh_core::prelude::*;

use crate::state::AppState;
use crate::ui::button;
use crate::ui::icon::Glyph;
use crate::ui::segmented;
use crate::ui::surface;
use crate::ui::tokens::{card_shadow, mono_family, palette, radius, scrim, space, type_size};

const TARGET_LANGUAGES: [&str; 4] = ["简体中文", "繁體中文", "English", "日本語"];

/// Full-screen scrim + Apple-style card for configuring local/remote AI models.
pub fn ai_settings_overlay(state: AppState) -> View {
    let _ = state.language();
    if !state.ai_settings_open() {
        return view();
    }
    let palette = palette();
    let config = state.ai_config();
    let probing = state.ai_probing();
    let models = state.ai_models();
    let error = state.ai_error();
    let close_bg = state.clone();
    let close_btn = state.clone();
    let close_ref = state.ai_settings_close();

    let preset_state = state.clone();
    let url_val = state.clone();
    let url_chg = state.clone();
    let key_val = state.clone();
    let key_chg = state.clone();
    let probe_state = state.clone();
    let text_val = state.clone();
    let text_chg = state.clone();
    let vision_val = state.clone();
    let vision_chg = state.clone();

    let mut lang_row = view().w_full().flex_row().flex_wrap().gap(px(space::XS));
    for lang in TARGET_LANGUAGES {
        let pick = state.clone();
        let active = config.target_lang == lang;
        let value = lang.to_owned();
        lang_row = lang_row.child(button::chip(lang, active, move || {
            pick.set_ai_target_lang(value.clone());
        }));
    }

    let mut card = view()
        .w(px(540.0))
        .max_w(px(580.0))
        .max_h(px(620.0))
        .rounded(px(radius::CARD))
        .bg(palette.card)
        .border_1()
        .border_color(palette.line)
        .shadow(card_shadow())
        .p(px(space::LG))
        .flex_col()
        .gap(px(space::MD))
        .on_press(|| {})
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    view()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            text(t!("ai.settings_title").to_string())
                                .role(AccessibilityRole::Header)
                                .accessibility_level(2)
                                .text_size(px(type_size::SUBHEAD))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(palette.ink),
                        )
                        .child(
                            text(t!("ai.settings_subtitle").to_string())
                                .text_size(px(type_size::CAPTION))
                                .text_color(palette.muted),
                        ),
                )
                .child(view().element_ref(&close_ref).child(button::icon_button(
                    Glyph::Xmark,
                    t!("settings.close").to_string(),
                    move || close_btn.close_ai_settings(),
                ))),
        )
        .child(surface::hairline_h());

    let mut form = view()
        .w_full()
        .flex_col()
        .gap(px(space::MD))
        .child(
            view()
                .w_full()
                .flex_col()
                .gap(px(space::XS))
                .child(field_label(t!("ai.provider").to_string()))
                .child(segmented::group(AiProviderPreset::OPENAI.into_iter().map(
                    |preset| {
                        let pick = preset_state.clone();
                        segmented::text_item(preset.label(), config.preset == preset, move || {
                            pick.set_ai_preset(preset);
                        })
                        .into_element()
                    },
                ))),
        )
        .child(
            view()
                .w_full()
                .flex_col()
                .gap(px(space::XS))
                .child(
                    view()
                        .w_full()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(field_label(t!("ai.base_url").to_string()))
                        .child(button::chip(
                            if probing {
                                t!("ai.probing_models").to_string()
                            } else {
                                t!("ai.probe_models").to_string()
                            },
                            probing,
                            move || probe_state.probe_ai_models(),
                        )),
                )
                .child(
                    input()
                        .value(move || url_val.ai_config().base_url)
                        .placeholder("http://127.0.0.1:11434/v1")
                        .font_family(mono_family())
                        .text_size(px(type_size::BODY))
                        .text_color(palette.ink)
                        .w_full()
                        .px(px(10.0))
                        .py(px(space::SM))
                        .rounded(px(radius::CONTROL))
                        .bg(palette.well)
                        .on_change(move |v: &str| url_chg.set_ai_base_url(v.to_owned())),
                ),
        );

    if let Some(err) = error {
        form = form.child(
            view()
                .w_full()
                .p(px(space::SM))
                .rounded(px(radius::SM))
                .bg(palette.well)
                .child(
                    text(err)
                        .text_size(px(type_size::CAPTION))
                        .text_color(palette.accent),
                ),
        );
    }

    if !models.is_empty() {
        let mut chips = view().w_full().flex_row().flex_wrap().gap(px(space::XS));
        for model_id in models.into_iter().take(12) {
            let pick_text = state.clone();
            let id_for_text = model_id.clone();
            let active = config.text_model == model_id || config.vision_model == model_id;
            chips = chips.child(button::chip(model_id.clone(), active, move || {
                let lower = id_for_text.to_ascii_lowercase();
                if lower.contains("vl")
                    || lower.contains("vision")
                    || lower.contains("llava")
                    || lower.contains("minicpm-v")
                {
                    pick_text.set_ai_vision_model(id_for_text.clone());
                } else {
                    pick_text.set_ai_text_model(id_for_text.clone());
                }
            }));
        }
        form = form.child(
            view()
                .w_full()
                .flex_col()
                .gap(px(space::XS))
                .child(field_label(t!("ai.discovered_models").to_string()))
                .child(chips),
        );
    }

    form = form
        .child(
            view()
                .w_full()
                .flex_row()
                .gap(px(space::SM))
                .child(
                    view()
                        .flex_1()
                        .flex_col()
                        .gap(px(space::XS))
                        .child(field_label(t!("ai.text_model").to_string()))
                        .child(
                            input()
                                .value(move || text_val.ai_config().text_model)
                                .placeholder("qwen2.5:7b")
                                .font_family(mono_family())
                                .text_size(px(type_size::BODY))
                                .text_color(palette.ink)
                                .w_full()
                                .px(px(10.0))
                                .py(px(space::SM))
                                .rounded(px(radius::CONTROL))
                                .bg(palette.well)
                                .on_change(move |v: &str| text_chg.set_ai_text_model(v.to_owned())),
                        ),
                )
                .child(
                    view()
                        .flex_1()
                        .flex_col()
                        .gap(px(space::XS))
                        .child(field_label(t!("ai.vision_model").to_string()))
                        .child(
                            input()
                                .value(move || vision_val.ai_config().vision_model)
                                .placeholder("qwen2.5vl:7b")
                                .font_family(mono_family())
                                .text_size(px(type_size::BODY))
                                .text_color(palette.ink)
                                .w_full()
                                .px(px(10.0))
                                .py(px(space::SM))
                                .rounded(px(radius::CONTROL))
                                .bg(palette.well)
                                .on_change(move |v: &str| {
                                    vision_chg.set_ai_vision_model(v.to_owned())
                                }),
                        ),
                ),
        )
        .child(
            view()
                .w_full()
                .flex_col()
                .gap(px(space::XS))
                .child(field_label(t!("ai.api_key").to_string()))
                .child(
                    input()
                        .value(move || key_val.ai_config().api_key)
                        .placeholder(t!("ai.api_key_placeholder"))
                        .font_family(mono_family())
                        .text_size(px(type_size::BODY))
                        .text_color(palette.ink)
                        .w_full()
                        .px(px(10.0))
                        .py(px(space::SM))
                        .rounded(px(radius::CONTROL))
                        .bg(palette.well)
                        .on_change(move |v: &str| key_chg.set_ai_api_key(v.to_owned())),
                ),
        )
        .child(
            view()
                .w_full()
                .flex_col()
                .gap(px(space::XS))
                .child(field_label(t!("ai.target_lang").to_string()))
                .child(lang_row),
        );

    card = card.child(scroll().w_full().flex_1().child(form));

    view()
        .absolute()
        .inset_0()
        .z_index(150)
        .bg(scrim())
        .items_center()
        .justify_center()
        .on_press(move || close_bg.close_ai_settings())
        .child(card)
}

fn field_label(label: String) -> impl IntoElement {
    text(label)
        .text_size(px(type_size::CAPTION))
        .font_weight(FontWeight::MEDIUM)
        .text_color(palette().muted)
}
