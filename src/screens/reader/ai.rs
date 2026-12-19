//! Reader AI assistant popover and spoiler-free story recap modal.

use kanso_ai::TranslationDisplayMode;
use nsh_core::element::input;
use nsh_core::prelude::*;

use crate::state::AppState;
use crate::ui::button;
use crate::ui::icon::Glyph;
use crate::ui::segmented;
use crate::ui::surface;
use crate::ui::titlebar;
use crate::ui::tokens::{card_shadow, mono_family, palette, radius, scrim, space, type_size};

/// Floating Apple-style AI assistant popover anchored below the top-right `AI` chip.
pub(super) fn ai_popover_overlay(state: AppState) -> View {
    let _ = state.language();
    if !state.ai_panel_open() {
        return view();
    }
    let palette = palette();
    let config = state.ai_config();
    let is_comic = state.current_is_comic();
    let busy = state.ai_busy();
    let error = state.ai_error();
    let close_bg = state.clone();
    let open_settings = state.clone();

    let mut card = view()
        .w(px(340.0_f32.min((window().width.0 - 36.).max(1.))))
        .rounded(px(radius::CARD))
        .bg(palette.card)
        .border_1()
        .border_color(palette.line)
        .shadow(card_shadow())
        .p(px(space::MD))
        .flex_col()
        .gap(px(space::MD))
        .on_press(|| {});

    // Header row: title + model settings button
    card = card.child(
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
                        text(t!("ai.panel_title").to_string())
                            .text_size(px(type_size::SUBHEAD))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(palette.ink),
                    )
                    .child(
                        text(format!(
                            "{} · {}",
                            config.preset.label(),
                            if is_comic {
                                config.vision_model.clone()
                            } else {
                                config.text_model.clone()
                            }
                        ))
                        .number_of_lines(1)
                        .text_size(px(type_size::CAPTION))
                        .font_family(mono_family())
                        .text_color(palette.faint),
                    ),
            )
            .child(button::ghost(
                t!("ai.configure_models").to_string(),
                move || open_settings.open_ai_settings(),
            )),
    );

    card = card.child(surface::hairline_h());

    if is_comic {
        let page_idx = state.comic().page;
        let has_bubbles = state.comic_has_bubbles(page_idx);
        let peeking = state.comic_peek_original();
        let translate = state.clone();
        let retranslate = state.clone();
        let peek = state.clone();
        let pretrans = state.clone();
        let auto_pre = state.comic_auto_pretranslate();

        card = card
            .child(
                view()
                    .w_full()
                    .flex_row()
                    .items_center()
                    .gap(px(space::SM))
                    .child(view().flex_1().child(button::primary(
                        if busy {
                            t!("ai.translating").to_string()
                        } else if has_bubbles {
                            t!("ai.retranslate_page").to_string()
                        } else {
                            t!("ai.translate_page").to_string()
                        },
                        None,
                        move || {
                            if !busy {
                                translate.translate_current_comic_page(has_bubbles);
                            }
                        },
                    )))
                    .child(dynamic(move || {
                        if !has_bubbles {
                            return view().into_element();
                        }
                        let p = peek.clone();
                        button::chip(t!("ai.peek_original").to_string(), peeking, move || {
                            p.toggle_comic_peek_original()
                        })
                        .into_element()
                    })),
            )
            .child(
                view()
                    .w_full()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(button::chip(
                        t!("ai.comic_pretranslate").to_string(),
                        auto_pre,
                        move || pretrans.toggle_comic_auto_pretranslate(),
                    )),
            )
            .child(
                text(t!("ai.comic_hint").to_string())
                    .text_size(px(type_size::CAPTION))
                    .text_color(palette.muted),
            );
        let _ = retranslate;
    } else {
        // Novel mode switcher: Off / Bilingual / Replace
        let mode = state.translation_mode();
        let set_mode = state.clone();
        let has_cache = state.translated_chapter().is_some();
        let translate = state.clone();
        let recap = state.clone();
        let extract = state.clone();

        card = card
            .child(
                view()
                    .w_full()
                    .flex_col()
                    .gap(px(space::XS))
                    .child(
                        text(t!("ai.display_mode").to_string())
                            .text_size(px(type_size::CAPTION))
                            .text_color(palette.muted),
                    )
                    .child(segmented::group(
                        [
                            (TranslationDisplayMode::Off, t!("ai.mode_off").to_string()),
                            (
                                TranslationDisplayMode::Bilingual,
                                t!("ai.mode_bilingual").to_string(),
                            ),
                            (
                                TranslationDisplayMode::Replace,
                                t!("ai.mode_replace").to_string(),
                            ),
                        ]
                        .into_iter()
                        .map(|(choice, label)| {
                            let pick = set_mode.clone();
                            segmented::text_item(label, mode == choice, move || {
                                pick.set_translation_mode(choice);
                            })
                            .into_element()
                        }),
                    )),
            )
            .child(
                view()
                    .w_full()
                    .flex_row()
                    .items_center()
                    .gap(px(space::SM))
                    .child(view().flex_1().child(button::primary(
                        if busy {
                            t!("ai.translating").to_string()
                        } else if has_cache {
                            t!("ai.retranslate_chapter").to_string()
                        } else {
                            t!("ai.translate_chapter").to_string()
                        },
                        None,
                        move || {
                            if !busy {
                                translate.translate_current_chapter(has_cache);
                            }
                        },
                    )))
                    .child(button::ghost(
                        t!("ai.recap_button").to_string(),
                        move || {
                            if !busy {
                                recap.generate_book_recap();
                            }
                        },
                    )),
            )
            .child(
                view()
                    .w_full()
                    .flex_row()
                    .items_center()
                    .gap(px(space::XS))
                    .child(button::chip(
                        t!("ai.extract_cast").to_string(),
                        false,
                        move || {
                            if !busy {
                                extract.extract_cast_so_far();
                            }
                        },
                    )),
            );
        if let Some(cast) = state.extracted_cast()
            && (!cast.glossary.is_empty() || !cast.relations.is_empty())
        {
            let dismiss = state.clone();
            let mut box_col = view()
                .w_full()
                .p(px(space::SM))
                .rounded(px(radius::SM))
                .bg(palette.well)
                .flex_col()
                .gap(px(space::XS))
                .child(
                    view()
                        .w_full()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            text(t!("ai.extract_cast_title").to_string())
                                .text_size(px(type_size::CAPTION))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(palette.ink),
                        )
                        .child(button::icon_button(
                            Glyph::Xmark,
                            t!("reader.cancel").to_string(),
                            move || dismiss.dismiss_extracted_cast(),
                        )),
                );
            if !cast.glossary.is_empty() {
                let mut row = view().flex_row().flex_wrap().gap(px(4.0));
                for entry in cast.glossary {
                    let add = state.clone();
                    let label = format!("+ {} → {}", entry.source_term, entry.target_term);
                    row = row.child(button::chip(label, false, move || {
                        add.accept_extracted_term(entry.clone())
                    }));
                }
                box_col = box_col.child(row);
            }
            if !cast.relations.is_empty() {
                let mut row = view().flex_row().flex_wrap().gap(px(4.0));
                for rel in cast.relations {
                    let add = state.clone();
                    let label = if rel.label.is_empty() {
                        format!("+ {} → {}", rel.from, rel.to)
                    } else {
                        format!("+ {} → {} ({})", rel.from, rel.to, rel.label)
                    };
                    row = row.child(button::chip(label, false, move || {
                        add.accept_extracted_relation(rel.clone())
                    }));
                }
                box_col = box_col.child(row);
            }
            card = card.child(box_col);
        }
        if state.can_prefetch() && !busy {
            let prepare = state.clone();
            card = card.child(button::ghost(
                t!("ai.prepare_next").to_string(),
                move || prepare.pretranslate_next(),
            ));
        }
    }

    if let Some(err) = error {
        card = card.child(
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

    // Per-book mandatory glossary section
    let glossary = state.book_glossary();
    let src_val = state.clone();
    let src_chg = state.clone();
    let dst_val = state.clone();
    let dst_chg = state.clone();
    let add_term = state.clone();

    let mut glossary_col = view()
        .w_full()
        .flex_col()
        .gap(px(space::XS))
        .child(surface::hairline_h())
        .child(
            text(t!("ai.glossary_title").to_string())
                .text_size(px(type_size::CAPTION))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(palette.muted),
        )
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .gap(px(space::XS))
                .child(
                    input()
                        .value(move || src_val.glossary_src_input())
                        .placeholder(t!("ai.glossary_source"))
                        .text_size(px(type_size::CAPTION))
                        .text_color(palette.ink)
                        .flex_1()
                        .px(px(8.0))
                        .py(px(6.0))
                        .rounded(px(radius::CONTROL))
                        .bg(palette.well)
                        .on_change(move |v: &str| src_chg.set_glossary_src_input(v.to_owned())),
                )
                .child(
                    input()
                        .value(move || dst_val.glossary_dst_input())
                        .placeholder(t!("ai.glossary_target"))
                        .text_size(px(type_size::CAPTION))
                        .text_color(palette.ink)
                        .flex_1()
                        .px(px(8.0))
                        .py(px(6.0))
                        .rounded(px(radius::CONTROL))
                        .bg(palette.well)
                        .on_change(move |v: &str| dst_chg.set_glossary_dst_input(v.to_owned())),
                )
                .child(button::chip(
                    t!("ai.glossary_add").to_string(),
                    false,
                    move || add_term.add_glossary_term(),
                )),
        );

    if !glossary.is_empty() {
        let mut list = view().w_full().flex_col().gap(px(4.0));
        for entry in glossary.into_iter().take(6) {
            let rm_state = state.clone();
            let src_key = entry.source_term.clone();
            list = list.child(
                view()
                    .w_full()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .px(px(8.0))
                    .py(px(4.0))
                    .rounded(px(radius::SM))
                    .bg(palette.well)
                    .child(
                        text(format!("{} → {}", entry.source_term, entry.target_term))
                            .number_of_lines(1)
                            .text_size(px(type_size::CAPTION))
                            .text_color(palette.ink),
                    )
                    .child(button::icon_button(
                        Glyph::Xmark,
                        t!("ai.glossary_remove").to_string(),
                        move || rm_state.remove_glossary_term(src_key.clone()),
                    )),
            );
        }
        glossary_col = glossary_col.child(list);
    }

    card = card.child(glossary_col);

    view()
        .absolute()
        .inset_0()
        .z_index(120)
        .on_press(move || close_bg.close_ai_panel())
        .child(
            view()
                .absolute()
                .top(px(titlebar::inset() + 52.0))
                .right(px(16.0))
                .max_h(px(
                    (window().height.0 - titlebar::inset() - 76.).clamp(80., 580.)
                ))
                .child(
                    scroll()
                        .w(px(340.0_f32.min((window().width.0 - 36.).max(1.))))
                        .child(card),
                ),
        )
}

/// Modal showing a spoiler-free story recap strictly bounded to read chapters.
pub(super) fn ai_recap_overlay(state: AppState) -> View {
    let _ = state.language();
    if !state.ai_recap_open() {
        return view();
    }
    let palette = palette();
    let close_bg = state.clone();
    let close_btn = state.clone();
    let busy = state.ai_busy();
    let study = state.studying();
    let save = state.clone();
    let recap_text = state.ai_recap_text();
    let error = state.ai_error();

    let body = if busy {
        view().w_full().py(px(space::XL)).items_center().child(
            text(if study {
                t!("ai.studying").to_string()
            } else {
                t!("ai.recap_generating").to_string()
            })
            .text_size(px(type_size::BODY))
            .text_color(palette.muted),
        )
    } else if let Some(err) = error {
        view().w_full().py(px(space::MD)).child(
            text(err)
                .text_size(px(type_size::BODY))
                .text_color(palette.accent),
        )
    } else if let Some(summary) = recap_text {
        view().w_full().max_h(px(360.0)).child(
            scroll().w_full().child(
                text(summary)
                    .text_size(px(type_size::BODY))
                    .line_height(px(22.0))
                    .text_color(palette.ink),
            ),
        )
    } else {
        view()
    };

    view()
        .absolute()
        .inset_0()
        .z_index(140)
        .bg(scrim())
        .items_center()
        .justify_center()
        .on_press(move || close_bg.close_ai_recap())
        .child(
            view()
                .w(px(500.0_f32.min((window().width.0 - 24.).max(1.))))
                .max_w(px(540.0))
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
                                    text(if study {
                                        t!("ai.study").to_string()
                                    } else {
                                        t!("ai.recap_title").to_string()
                                    })
                                    .role(AccessibilityRole::Header)
                                    .accessibility_level(2)
                                    .text_size(px(type_size::SUBHEAD))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(palette.ink),
                                )
                                .child(
                                    text(if study {
                                        t!("ai.study_hint").to_string()
                                    } else {
                                        t!("ai.recap_subtitle").to_string()
                                    })
                                    .text_size(px(type_size::CAPTION))
                                    .text_color(palette.muted),
                                ),
                        )
                        .child(button::icon_button(
                            Glyph::Xmark,
                            t!("settings.close").to_string(),
                            move || close_btn.close_ai_recap(),
                        )),
                )
                .child(surface::hairline_h())
                .child(if study && state.ai_recap_text().is_some() {
                    view().child(button::secondary(
                        t!("reader.selection_note").to_string(),
                        None,
                        move || save.save_explanation(),
                    ))
                } else {
                    view()
                })
                .child(body),
        )
}
