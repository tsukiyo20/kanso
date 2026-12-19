//! Reader floating overlays: selection bars, note preview/composer, `Aa` typography,
//! in-book full-text search, and full-screen illustration lightbox.

use kanso_ai::TranslationDisplayMode;
use kanso_core::HighlightTone;
use nsh_core::element::{ImageSrc, input};
use nsh_core::prelude::*;

use crate::preferences::{FONT_SIZE_MAX, FONT_SIZE_MIN, LayoutProfile, LineSpacing, ReaderPaper};
use crate::state::{AppState, LightboxImage};
use crate::ui::button;
use crate::ui::icon::Glyph;
use crate::ui::surface;
use crate::ui::titlebar;
use crate::ui::tokens::{
    card_shadow, clear, highlight_swatch, mono_family, palette, radius, reader_paper_swatch, scrim,
    space, type_size,
};

use super::contents::memory_labels;

/// Floating Liquid Glass action capsule shown when long-pressing any comic
/// page (single, spread, or vertical strip): bookmark that exact page or write
/// a note for it.
pub(super) fn comic_selection_bar_overlay(state: AppState) -> View {
    let Some((_, page_index)) = state.comic_selection() else {
        return view();
    };
    let palette = palette();
    let bookmarked = state.is_comic_page_bookmarked(page_index);
    let bm_label = if bookmarked {
        t!("reader.bookmark_removed").to_string()
    } else {
        t!("reader.selection_bookmark").to_string()
    };
    let bm_state = state.clone();
    let note_state = state.clone();
    let close_state = state;

    let bar = surface::glass_pill(
        view()
            .h(px(38.0))
            .px(px(space::MD))
            .flex_row()
            .items_center()
            .gap(px(space::SM))
            .child(
                text(format!("P.{}", page_index + 1))
                    .font_family(mono_family())
                    .text_size(px(type_size::CAPTION))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(palette.accent),
            )
            .child(surface::hairline_v())
            .child(button::ghost(bm_label, move || {
                bm_state.toggle_comic_page_bookmark(page_index)
            }))
            .child(button::ghost(
                t!("reader.selection_note").to_string(),
                move || note_state.open_note_composer_for_comic_page(page_index),
            ))
            .child(button::icon_button(
                Glyph::Xmark,
                t!("reader.cancel").to_string(),
                move || close_state.clear_comic_selection(),
            )),
    );

    view()
        .absolute()
        .top(px(titlebar::inset() + 56.0))
        .left(px(0.0))
        .right(px(0.0))
        .z_index(115)
        .items_center()
        .pointer_events(PointerEvents::BoxNone)
        .child(bar)
}

/// Floating Apple vibrancy preview card shown when hovering or clicking an
/// inline end-of-passage note badge.
pub(super) fn note_preview_overlay(state: AppState) -> View {
    let Some(item) = state.active_note_preview() else {
        return view();
    };
    let palette = palette();
    let close = state.clone();
    let del = state;
    let note_id = item.id;
    let has_note = !item.note.trim().is_empty();

    let mut content = view().flex_1().min_w(px(0.0)).flex_col().gap(px(space::XS));
    if has_note {
        content = content.child(
            text(item.note.clone())
                .number_of_lines(6)
                .text_size(px(type_size::BODY))
                .line_height(px(19.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(palette.ink),
        );
    }
    content = content.child(
        text(format!("“{}”", item.quote.trim()))
            .number_of_lines(3)
            .text_size(px(type_size::CAPTION))
            .line_height(px(16.0))
            .text_color(palette.muted),
    );

    let card = surface::overlay(
        view()
            .w_full()
            .flex_row()
            .items_start()
            .gap(px(space::SM))
            .p(px(space::MD))
            .child(
                view()
                    .w(px(3.5))
                    .h(px(40.0))
                    .rounded(px(2.0))
                    .bg(highlight_swatch(item.color)),
            )
            .child(content)
            .child(
                view()
                    .flex_col()
                    .items_end()
                    .gap(px(space::XS))
                    .child(button::icon_button(
                        Glyph::Xmark,
                        t!("reader.cancel").to_string(),
                        move || close.clear_note_preview(),
                    ))
                    .child(button::ghost(
                        t!("reader.delete_item").to_string(),
                        move || del.remove_annotation(note_id),
                    )),
            ),
        12.0,
    );

    view()
        .absolute()
        .top(px(titlebar::inset() + 56.0))
        .right(px(24.0))
        .w(px(320.0_f32.min((window().width.0 - 36.).max(1.))))
        .z_index(116)
        .child(card)
}

/// Floating Apple vibrancy popover shown when tapping an inline EPUB footnote
/// reference, so readers can read the note without losing their place.
pub(super) fn footnote_popover_overlay(state: AppState) -> View {
    let Some(item) = state.active_footnote() else {
        return view();
    };
    let palette = palette();
    let close = state;

    let card = surface::overlay(
        view()
            .w_full()
            .flex_col()
            .gap(px(space::SM))
            .p(px(space::MD))
            .child(
                view()
                    .w_full()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap(px(space::XS))
                            .child(
                                text(t!("reader.footnote_title").to_string())
                                    .text_size(px(type_size::CAPTION))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(palette.accent),
                            )
                            .child(
                                text(item.label)
                                    .font_family(mono_family())
                                    .text_size(px(type_size::CAPTION))
                                    .text_color(palette.muted),
                            ),
                    )
                    .child(button::icon_button(
                        Glyph::Xmark,
                        t!("reader.cancel").to_string(),
                        move || close.clear_footnote(),
                    )),
            )
            .child(surface::hairline_h())
            .child(
                scroll().max_h(px(220.0)).w_full().child(
                    text(item.body)
                        .text_size(px(type_size::BODY))
                        .line_height(px(20.0))
                        .text_color(palette.ink),
                ),
            ),
        12.0,
    );

    view()
        .absolute()
        .bottom(px(72.0))
        .left(px(0.0))
        .right(px(0.0))
        .z_index(118)
        .items_center()
        .pointer_events(PointerEvents::BoxNone)
        .child(
            view()
                .w(px(420.0_f32.min((window().width.0 - 36.).max(1.))))
                .child(card),
        )
}

/// Floating Apple vibrancy sheet comparing linked novel & comic `#scene`
/// moments across volumes in the same series, with 1-click cross-media jump.
pub(super) fn adaptation_compare_overlay(state: AppState) -> View {
    if !state.compare_open() {
        return view();
    }
    let palette = palette();
    let linked = state.adaptations();
    let close = state.clone();

    let mut body = view().w_full().flex_col().gap(px(space::MD));
    if linked.is_empty() {
        body = body.child(
            text(t!("reader.compare_empty").to_string())
                .text_size(px(type_size::LABEL))
                .text_color(palette.muted),
        );
    } else {
        for (scene, entries) in linked {
            let mut row = view()
                .w_full()
                .flex_col()
                .gap(px(space::XS))
                .p(px(space::SM))
                .rounded(px(radius::CONTROL))
                .bg(palette.well)
                .child(
                    text(format!("#scene {scene}"))
                        .font_family(mono_family())
                        .text_size(px(type_size::CAPTION))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette.accent),
                );
            for (title, ann) in entries {
                let jump = state.clone();
                let target = ann.clone();
                let (_, note_body) = crate::memory::split(&ann.note);
                let mut item = view()
                    .w_full()
                    .flex_col()
                    .gap(px(2.0))
                    .p(px(space::SM))
                    .rounded(px(radius::SM))
                    .bg(palette.card)
                    .border_1()
                    .border_color(palette.line)
                    .child(
                        text(format!("↗ {}  ·  Ch.{}", title, ann.chapter + 1))
                            .text_size(px(type_size::CAPTION))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(palette.accent),
                    )
                    .child(
                        text(ann.quote.clone())
                            .number_of_lines(3)
                            .text_size(px(type_size::BODY))
                            .text_color(palette.ink),
                    );
                if !note_body.is_empty() {
                    item = item.child(
                        text(note_body.to_owned())
                            .number_of_lines(2)
                            .text_size(px(type_size::CAPTION))
                            .text_color(palette.muted),
                    );
                }
                row = row.child(button::content(
                    format!("{title} {}", ann.chapter + 1),
                    false,
                    move || {
                        jump.close_compare();
                        jump.visit_card(&target);
                    },
                    item,
                ));
            }
            body = body.child(row);
        }
    }

    let card = surface::overlay(
        view()
            .w_full()
            .flex_col()
            .gap(px(space::SM))
            .p(px(space::MD))
            .child(
                view()
                    .w_full()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        text(t!("reader.compare_title").to_string())
                            .text_size(px(type_size::SUBHEAD))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(palette.ink),
                    )
                    .child(button::icon_button(
                        Glyph::Xmark,
                        t!("reader.cancel").to_string(),
                        move || close.close_compare(),
                    )),
            )
            .child(surface::hairline_h())
            .child(scroll().max_h(px(360.0)).w_full().child(body)),
        12.0,
    );

    view()
        .absolute()
        .top(px(titlebar::inset() + 56.0))
        .right(px(24.0))
        .w(px(380.0_f32.min((window().width.0 - 36.).max(1.))))
        .z_index(119)
        .child(card)
}

/// Floating Apple Liquid Glass action capsule shown when the reader selects a
/// passage by dragging or double-clicking a paragraph: 4 highlight swatches,
/// Write Note, Bookmark Here, and dismiss.
pub(super) fn selection_bar_overlay(state: AppState) -> View {
    let Some(sel) = state.text_selection() else {
        return view();
    };
    if sel.dragging || sel.start >= sel.end || sel.quote.trim().is_empty() {
        return view();
    }
    let mut swatches = view().flex_row().items_center().gap(px(6.0));
    for tone in HighlightTone::ALL {
        let pick = state.clone();
        swatches = swatches.child(button::content(
            tone.as_str(),
            false,
            move || pick.highlight_selection(tone),
            view()
                .w(px(18.0))
                .h(px(18.0))
                .rounded_full()
                .bg(highlight_swatch(tone)),
        ));
    }
    let explain = state.clone();
    let history = state.clone();
    let vocab_state = state.clone();
    let dict_hits = state.lookup_word(&sel.quote);
    let can_recall = state.translation_mode() == TranslationDisplayMode::Off;
    let note_state = state.clone();
    let bm_state = state.clone();
    let close_state = state;

    let bar = surface::glass_pill(
        view()
            .h(px(38.0))
            .px(px(space::MD))
            .flex_row()
            .items_center()
            .gap(px(space::SM))
            .child(swatches)
            .child(surface::hairline_v())
            .child(if can_recall {
                view()
                    .flex_row()
                    .child(button::ghost(t!("ai.study").to_string(), move || {
                        explain.explain_selection()
                    }))
                    .child(button::ghost(t!("reader.recall").to_string(), move || {
                        history.recall_selection()
                    }))
            } else {
                view()
            })
            .child(button::ghost(t!("vocab.save").to_string(), move || {
                vocab_state.save_selection_to_vocab()
            }))
            .child(button::ghost(
                t!("reader.selection_note").to_string(),
                move || note_state.open_note_composer_from_selection(),
            ))
            .child(button::ghost(
                t!("reader.selection_bookmark").to_string(),
                move || bm_state.bookmark_selection(),
            ))
            .child(button::icon_button(
                Glyph::Xmark,
                t!("reader.cancel").to_string(),
                move || close_state.clear_text_selection(),
            )),
    );

    let mut stack =
        view()
            .flex_col()
            .items_center()
            .gap(px(space::XS))
            .child(if window().width.0 < 600. {
                view()
                    .w(px((window().width.0 - 24.).max(1.)))
                    .h(px(46.))
                    .child(scroll().horizontal().w_full().child(bar))
            } else {
                view().child(bar)
            });

    if let Some(hit) = dict_hits.first() {
        let palette = palette();
        let mut head = view().flex_row().items_center().gap(px(space::SM)).child(
            text(hit.headword.clone())
                .text_size(px(type_size::BODY))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(palette.ink),
        );
        if !hit.reading.is_empty() {
            head = head.child(
                text(format!("[{}]", hit.reading))
                    .font_family(mono_family())
                    .text_size(px(type_size::CAPTION))
                    .text_color(palette.accent),
            );
        }
        head = head.child(
            text(hit.source.clone())
                .text_size(px(type_size::MICRO))
                .text_color(palette.faint),
        );
        stack = stack.child(
            view()
                .w(px(380.0_f32.min((window().width.0 - 36.).max(1.))))
                .child(surface::overlay(
                    view()
                        .w_full()
                        .flex_col()
                        .gap(px(4.0))
                        .p(px(space::MD))
                        .child(head)
                        .child(
                            text(hit.meaning.clone())
                                .number_of_lines(3)
                                .text_size(px(type_size::LABEL))
                                .line_height(px(18.0))
                                .text_color(palette.muted),
                        ),
                    12.0,
                )),
        );
    }

    view()
        .absolute()
        .top(px(titlebar::inset() + 56.0))
        .left(px(0.0))
        .right(px(0.0))
        .z_index(115)
        .items_center()
        .pointer_events(PointerEvents::BoxNone)
        .child(stack)
}

/// Apple Books-style `Aa` floating vibrancy popover for prose typography and
/// paper tint.
pub(super) fn typography_overlay(state: AppState) -> Vec<View> {
    if !state.typography_open() {
        return Vec::new();
    }
    let palette = palette();
    let dismiss = state.clone();
    let backdrop = view()
        .absolute()
        .inset_0()
        .z_index(120)
        .on_press(move || dismiss.close_typography());

    let font_size = state.reader_font_size();
    let spacing = state.reader_spacing();
    let paper = state.reader_paper();
    let smaller = state.clone();
    let larger = state.clone();

    let mut spacing_row = view().flex_row().items_center().gap(px(space::XS));
    for choice in LineSpacing::ALL {
        let pick = state.clone();
        let label = match choice {
            LineSpacing::Compact => t!("reader.spacing_tight"),
            LineSpacing::Standard => t!("reader.spacing_normal"),
            LineSpacing::Relaxed => t!("reader.spacing_relaxed"),
        };
        spacing_row = spacing_row.child(button::chip(label, spacing == choice, move || {
            pick.set_reader_spacing(choice);
        }));
    }

    let mut paper_row = view().flex_row().items_center().justify_between().w_full();
    for choice in ReaderPaper::ALL {
        let pick = state.clone();
        let active = paper == choice;
        let label = match choice {
            ReaderPaper::Warm => t!("reader.paper_warm"),
            ReaderPaper::White => t!("reader.paper_white"),
            ReaderPaper::Sepia => t!("reader.paper_sepia"),
            ReaderPaper::Night => t!("reader.paper_night"),
        };
        let swatch = view()
            .flex_col()
            .items_center()
            .gap(px(5.0))
            .px(px(6.0))
            .py(px(4.0))
            .child(
                view()
                    .w(px(34.0))
                    .h(px(34.0))
                    .rounded_full()
                    .bg(reader_paper_swatch(choice))
                    .border_2()
                    .border_color(if active { palette.accent } else { palette.line })
                    .shadow(card_shadow()),
            )
            .child(
                text(label.clone())
                    .text_size(px(type_size::CAPTION))
                    .font_weight(if active {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::NORMAL
                    })
                    .text_color(if active {
                        palette.accent
                    } else {
                        palette.muted
                    }),
            );
        paper_row = paper_row.child(button::content(
            label,
            active,
            move || pick.set_reader_paper(choice),
            swatch,
        ));
    }

    let vertical = state.clone();
    let facing = state.clone();
    let ruby = state.clone();
    let mut profiles = view().w_full().flex_row().justify_between();
    for (label, profile) in [
        (t!("reader.prose"), LayoutProfile::PROSE),
        (t!("reader.dense"), LayoutProfile::DENSE),
        (t!("reader.night_profile"), LayoutProfile::NIGHT),
    ] {
        let pick = state.clone();
        profiles = profiles.child(button::chip(
            label.to_string(),
            profile == LayoutProfile(font_size, spacing, state.reader_paper()),
            move || pick.apply_profile(profile),
        ));
    }

    let family = state.clone();
    let set = state.clone();
    let reset = state.clone();
    let family_row = view()
        .w_full()
        .flex_row()
        .items_center()
        .gap(px(space::XS))
        .child(
            input()
                .flex_1()
                .test_id("reader-family")
                .value(move || family.reader_family())
                .placeholder(t!("reader.family_hint"))
                .text_size(px(type_size::CAPTION))
                .text_color(palette.ink)
                .px(px(8.))
                .py(px(6.))
                .rounded(px(radius::CONTROL))
                .bg(palette.well)
                .on_submit(move |name: &str| set.set_reader_family(name)),
        )
        .child(button::chip(
            t!("reader.family_reset").to_string(),
            false,
            move || reset.set_reader_family(""),
        ));
    use crate::script::Script;
    let mut scripts = view().w_full().flex_row().flex_wrap().gap(px(space::XS));
    for (script, label) in [
        (Script::Original, t!("reader.original_script")),
        (Script::Simplified, "简体".into()),
        (Script::Traditional, "繁體".into()),
        (Script::Taiwan, "台灣正體".into()),
        (Script::HongKong, "香港繁體".into()),
    ] {
        let set = state.clone();
        scripts = scripts.child(button::chip(
            label.to_string(),
            state.script() == script,
            move || set.set_script(script),
        ));
    }
    let options = view()
        .w_full()
        .flex_col()
        .gap(px(space::XS))
        .child(family_row)
        .child(scripts);
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    let options = {
        let speech = state.clone();
        options.child(button::chip(
            if state.speaking() {
                t!("reader.stop_voice")
            } else {
                t!("reader.read_page")
            }
            .to_string(),
            state.speaking(),
            move || speech.toggle_speech(),
        ))
    };
    let card = surface::overlay(
        view()
            .w_full()
            .flex_col()
            .p(px(space::LG))
            .gap(px(space::MD))
            .child(
                text(move || t!("reader.typography"))
                    .role(AccessibilityRole::Header)
                    .accessibility_level(2)
                    .text_size(px(type_size::BODY))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(palette.ink),
            )
            .child(profiles)
            .child(options)
            .child(button::chip(
                t!("reader.vertical").to_string(),
                state.vertical(),
                move || vertical.toggle_vertical(),
            ))
            .child(button::chip(
                t!("reader.ruby").to_string(),
                state.ruby(),
                move || ruby.toggle_ruby(),
            ))
            .child(button::chip(
                t!("reader.facing").to_string(),
                state.facing(),
                move || {
                    if facing.vertical() {
                        facing.toggle_vertical();
                        if facing.facing() {
                            return;
                        }
                    }
                    facing.toggle_facing()
                },
            ))
            .child(surface::hairline_h())
            .child(
                view()
                    .w_full()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        text(move || t!("reader.font_size"))
                            .text_size(px(type_size::LABEL))
                            .text_color(palette.muted),
                    )
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap(px(space::SM))
                            .child(button::secondary("A−", None, move || {
                                if font_size > FONT_SIZE_MIN {
                                    smaller.step_reader_font_size(-1);
                                }
                            }))
                            .child(
                                text(format!("{font_size:.0}"))
                                    .font_family(mono_family())
                                    .text_size(px(type_size::LABEL))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(palette.ink),
                            )
                            .child(button::secondary("A+", None, move || {
                                if font_size < FONT_SIZE_MAX {
                                    larger.step_reader_font_size(1);
                                }
                            })),
                    ),
            )
            .child(surface::hairline_h())
            .child(
                view()
                    .w_full()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        text(move || t!("reader.line_spacing"))
                            .text_size(px(type_size::LABEL))
                            .text_color(palette.muted),
                    )
                    .child(spacing_row),
            )
            .child(surface::hairline_h())
            .child(
                view()
                    .w_full()
                    .flex_col()
                    .gap(px(space::SM))
                    .child(
                        text(move || t!("reader.paper"))
                            .text_size(px(type_size::LABEL))
                            .text_color(palette.muted),
                    )
                    .child(paper_row),
            ),
        14.0,
    );

    let panel = view()
        .absolute()
        .top(px(titlebar::inset() + 54.0))
        .right(px(20.0))
        .w(px(286.0_f32.min((window().width.0 - 36.).max(1.))))
        .z_index(121)
        .bottom(px(14.))
        .child(scroll().w_full().child(card));
    vec![backdrop, panel]
}

/// Floating Apple-style highlight & note composer popover.
pub(super) fn note_composer_overlay(state: AppState) -> Vec<View> {
    if !state.note_composer_open() {
        return Vec::new();
    }
    let palette = palette();
    let dismiss = state.clone();
    let backdrop = view()
        .absolute()
        .inset_0()
        .z_index(120)
        .bg(scrim())
        .on_press(move || dismiss.close_note_composer());

    let quote_val = state.clone();
    let quote_chg = state.clone();
    let draft_val = state.clone();
    let draft_chg = state.clone();
    let draft_sub = state.clone();
    let color_state = state.clone();
    let cancel = state.clone();
    let save = state.clone();

    let tags = state.clone();
    let kinds = dynamic(move || {
        let draft = tags.note_draft();
        let mut row = view().w_full().flex_row().justify_between();
        for (i, label) in memory_labels().into_iter().enumerate() {
            let pick = tags.clone();
            row = row.child(button::chip(
                label,
                crate::memory::split(&draft).0 == Some(i),
                move || pick.set_note_draft(&crate::memory::toggle(&pick.note_draft(), i)),
            ));
        }
        if let Some(kind @ (4 | 5)) = crate::memory::split(&draft).0 {
            view().flex_col().gap(px(4.)).child(row).child(
                text(
                    if kind == 4 {
                        t!("memory.relation_hint")
                    } else {
                        t!("memory.scene_hint")
                    }
                    .to_string(),
                )
                .text_color(crate::ui::tokens::palette().muted)
                .text_size(px(type_size::CAPTION)),
            )
        } else {
            row
        }
    });
    let card = surface::overlay(
        view()
            .w_full()
            .flex_col()
            .p(px(space::LG))
            .gap(px(space::MD))
            .child(
                view()
                    .w_full()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        text(move || t!("reader.note_composer_title"))
                            .role(AccessibilityRole::Header)
                            .accessibility_level(2)
                            .text_size(px(type_size::SUBHEAD))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(palette.ink),
                    )
                    .child(button::icon_button(
                        Glyph::Xmark,
                        t!("reader.cancel").to_string(),
                        {
                            let close = state.clone();
                            move || close.close_note_composer()
                        },
                    )),
            )
            .child(kinds)
            .child(surface::hairline_h())
            .child(
                view()
                    .w_full()
                    .flex_col()
                    .gap(px(space::XS))
                    .child(
                        text(move || t!("reader.note_color"))
                            .text_size(px(type_size::CAPTION))
                            .text_color(palette.muted),
                    )
                    .child(dynamic(move || {
                        let current = color_state.note_color();
                        let p = crate::ui::tokens::palette();
                        let mut row = view().flex_row().items_center().gap(px(space::SM));
                        for choice in HighlightTone::ALL {
                            let pick = color_state.clone();
                            let active = current == choice;
                            row = row.child(button::content(
                                choice.as_str(),
                                active,
                                move || pick.set_note_color(choice),
                                view()
                                    .w(px(24.0))
                                    .h(px(24.0))
                                    .rounded_full()
                                    .bg(highlight_swatch(choice))
                                    .border_2()
                                    .border_color(if active { p.ink } else { clear() }),
                            ));
                        }
                        row
                    })),
            )
            .child(
                view()
                    .w_full()
                    .flex_col()
                    .gap(px(space::XS))
                    .child(
                        text(move || t!("reader.note_quote_label"))
                            .text_size(px(type_size::CAPTION))
                            .text_color(palette.muted),
                    )
                    .child(
                        input()
                            .value(move || quote_val.note_quote())
                            .placeholder(t!("reader.note_quote_placeholder"))
                            .text_size(px(type_size::BODY))
                            .text_color(palette.ink)
                            .w_full()
                            .px(px(10.0))
                            .py(px(space::SM))
                            .rounded(px(radius::CONTROL))
                            .bg(palette.well)
                            .on_change(move |value: &str| quote_chg.set_note_quote(value)),
                    ),
            )
            .child(
                view()
                    .w_full()
                    .flex_col()
                    .gap(px(space::XS))
                    .child(
                        text(move || t!("reader.note_draft_label"))
                            .text_size(px(type_size::CAPTION))
                            .text_color(palette.muted),
                    )
                    .child(
                        input()
                            .value(move || draft_val.note_draft())
                            .placeholder(t!("reader.note_draft_placeholder"))
                            .auto_focus(true)
                            .text_size(px(type_size::BODY))
                            .text_color(palette.ink)
                            .w_full()
                            .px(px(10.0))
                            .py(px(space::SM))
                            .rounded(px(radius::CONTROL))
                            .bg(palette.well)
                            .on_change(move |value: &str| draft_chg.set_note_draft(value))
                            .on_submit(move |_: &str| draft_sub.save_annotation()),
                    ),
            )
            .child(
                view()
                    .w_full()
                    .flex_row()
                    .items_center()
                    .justify_end()
                    .gap(px(space::SM))
                    .child(button::ghost(t!("reader.cancel").to_string(), move || {
                        cancel.close_note_composer()
                    }))
                    .child(button::primary(
                        t!("reader.note_save").to_string(),
                        None,
                        move || save.save_annotation(),
                    )),
            ),
        14.0,
    );

    let panel = view()
        .absolute()
        .top(px(titlebar::inset() + 56.0))
        .right(px(20.0))
        .w(px(360.0_f32.min((window().width.0 - 36.).max(1.))))
        .z_index(121)
        .child(card);
    vec![backdrop, panel]
}

/// Floating in-book full-text search overlay (⌘F).
pub(super) fn search_overlay(state: AppState) -> Vec<View> {
    if !state.reader_search_open() {
        return Vec::new();
    }
    let palette = palette();
    let dismiss = state.clone();
    let backdrop = view()
        .absolute()
        .inset_0()
        .z_index(120)
        .on_press(move || dismiss.close_reader_search());

    let history = state.clone();
    let query_val = state.clone();
    let query_chg = state.clone();
    let close_btn = state.clone();
    let results_state = state;

    let card = surface::overlay(
        view()
            .w_full()
            .h(px(440.0))
            .flex_col()
            .child(
                view()
                    .w_full()
                    .px(px(space::LG))
                    .pt(px(space::MD))
                    .pb(px(space::SM))
                    .flex_col()
                    .gap(px(space::SM))
                    .child(
                        view()
                            .w_full()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(
                                text(move || {
                                    if history.history_search() {
                                        t!("reader.past")
                                    } else {
                                        t!("reader.search")
                                    }
                                })
                                .role(AccessibilityRole::Header)
                                .accessibility_level(2)
                                .text_size(px(type_size::SUBHEAD))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(palette.ink),
                            )
                            .child(button::icon_button(
                                Glyph::Xmark,
                                t!("reader.cancel").to_string(),
                                move || close_btn.close_reader_search(),
                            )),
                    )
                    .child(
                        input()
                            .value(move || query_val.reader_search_query())
                            .placeholder(t!("reader.search_placeholder"))
                            .auto_focus(true)
                            .text_size(px(type_size::BODY))
                            .text_color(palette.ink)
                            .w_full()
                            .px(px(10.0))
                            .py(px(space::SM))
                            .rounded(px(radius::CONTROL))
                            .bg(palette.well)
                            .on_change(move |value: &str| query_chg.set_reader_search_query(value)),
                    ),
            )
            .child(surface::hairline_h())
            .child(dynamic(move || {
                let p = crate::ui::tokens::palette();
                let query = results_state.reader_search_query();
                let hits = results_state.reader_search_hits();
                if query.trim().is_empty() {
                    return view()
                        .flex_1()
                        .w_full()
                        .items_center()
                        .justify_center()
                        .px(px(space::XL))
                        .child(
                            text(move || t!("reader.search_hint"))
                                .text_size(px(type_size::BODY))
                                .text_color(p.faint),
                        )
                        .into_element();
                }
                if hits.is_empty() {
                    return view()
                        .flex_1()
                        .w_full()
                        .items_center()
                        .justify_center()
                        .px(px(space::XL))
                        .child(
                            text(move || t!("reader.search_empty"))
                                .text_size(px(type_size::BODY))
                                .text_color(p.faint),
                        )
                        .into_element();
                }
                let count = hits.len();
                let mut rows = Vec::with_capacity(count);
                for hit in hits {
                    let jump_state = results_state.clone();
                    let jump_hit = hit.clone();
                    let card_row = view()
                        .w_full()
                        .flex_col()
                        .gap(px(2.0))
                        .px(px(space::MD))
                        .py(px(space::SM))
                        .rounded(px(radius::CONTROL))
                        .bg(p.well)
                        .child(
                            text(hit.chapter_title.clone())
                                .number_of_lines(1)
                                .text_size(px(type_size::CAPTION))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.accent),
                        )
                        .child(
                            text(hit.snippet.clone())
                                .number_of_lines(2)
                                .text_size(px(type_size::BODY))
                                .text_color(p.ink),
                        );
                    rows.push(
                        button::content(
                            hit.snippet.clone(),
                            false,
                            move || jump_state.jump_to_search_hit(&jump_hit),
                            card_row,
                        )
                        .into_element(),
                    );
                }
                view()
                    .flex_1()
                    .w_full()
                    .flex_col()
                    .child(
                        view().px(px(space::LG)).py(px(space::XS)).child(
                            text(t!("reader.search_count", count = count).to_string())
                                .text_size(px(type_size::CAPTION))
                                .text_color(p.faint),
                        ),
                    )
                    .child(
                        scroll().flex_1().child(
                            view()
                                .flex_col()
                                .w_full()
                                .p(px(space::SM))
                                .gap(px(space::XS))
                                .child(rows),
                        ),
                    )
                    .into_element()
            })),
        14.0,
    );

    let panel = view()
        .absolute()
        .top(px(titlebar::inset() + 56.0))
        .right(px(20.0))
        .w(px(368.0_f32.min((window().width.0 - 36.).max(1.))))
        .z_index(121)
        .child(card);
    vec![backdrop, panel]
}

/// Full-screen illustration lightbox with zoom, prev/next navigation, and Escape dismiss.
pub(super) fn lightbox_overlay(state: AppState) -> Vec<View> {
    let Some(lb) = state.lightbox() else {
        return Vec::new();
    };
    let Some(current) = lb.current().cloned() else {
        return Vec::new();
    };
    let palette = palette();
    let total = lb.len();
    let index = lb.index;
    let zoom = lb.zoom;

    let dismiss = state.clone();
    let prev = state.clone();
    let next = state.clone();
    let zoom_out = state.clone();
    let zoom_reset = state.clone();
    let zoom_in = state.clone();
    let close_btn = state;

    let base_w = (680.0 * zoom).clamp(240.0, 2600.0);
    let base_h = (520.0 * zoom).clamp(200.0, 2000.0);
    let picture = match current {
        LightboxImage::File(path) => image(path.to_string_lossy().into_owned())
            .w(px(base_w))
            .h(px(base_h))
            .object_fit(ResizeMode::Contain),
        LightboxImage::Rgba {
            width,
            height,
            pixels,
        } => {
            let ratio = if height > 0 {
                width as f32 / height as f32
            } else {
                1.0
            };
            let fit_w = if ratio >= 1.0 { base_w } else { base_h * ratio };
            let fit_h = fit_w / ratio.max(0.05);
            image(ImageSrc::rgba(width, height, pixels))
                .w(px(fit_w))
                .h(px(fit_h))
                .object_fit(ResizeMode::Contain)
        }
    };

    let controls = surface::glass_pill(
        view()
            .h(px(40.0))
            .px(px(space::MD))
            .flex_row()
            .items_center()
            .gap(px(space::SM))
            .child(button::icon_button(
                Glyph::ChevronLeft,
                t!("reader.previous_page").to_string(),
                move || prev.lightbox_step(-1),
            ))
            .child(
                text(format!("{} / {}", index + 1, total))
                    .font_family(mono_family())
                    .text_size(px(type_size::CAPTION))
                    .text_color(palette.ink),
            )
            .child(button::icon_button(
                Glyph::ChevronRight,
                t!("reader.next_page").to_string(),
                move || next.lightbox_step(1),
            ))
            .child(surface::hairline_v())
            .child(button::ghost("−".to_string(), move || {
                zoom_out.lightbox_zoom(0.8)
            }))
            .child(button::ghost(format!("{:.0}%", zoom * 100.0), move || {
                zoom_reset.lightbox_reset_zoom()
            }))
            .child(button::ghost("+".to_string(), move || {
                zoom_in.lightbox_zoom(1.25)
            }))
            .child(surface::hairline_v())
            .child(button::icon_button(
                Glyph::Xmark,
                t!("reader.lightbox_close").to_string(),
                move || close_btn.close_lightbox(),
            )),
    );

    let stage = view()
        .absolute()
        .inset_0()
        .z_index(150)
        .bg(scrim())
        .flex_col()
        .items_center()
        .justify_center()
        .on_press(move || dismiss.close_lightbox())
        .child(
            scroll().flex_1().w_full().child(
                view()
                    .w_full()
                    .min_h(px(520.0))
                    .p(px(space::XL))
                    .items_center()
                    .justify_center()
                    .child(
                        view()
                            .rounded(px(radius::SM))
                            .overflow_hidden()
                            .shadow_lg()
                            .child(picture),
                    ),
            ),
        )
        .child(
            view()
                .w_full()
                .flex_none()
                .items_center()
                .justify_center()
                .pb(px(20.0))
                .child(controls),
        );
    vec![stage]
}
