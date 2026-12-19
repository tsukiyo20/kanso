//! Sidebar custom collections section and floating batch-management bar.

use nsh_core::element::input;
use nsh_core::prelude::*;

use crate::state::AppState;
use crate::ui::button;
use crate::ui::icon::Glyph;
use crate::ui::surface;
use crate::ui::tokens::{accent_tint, clear, mono_family, palette, radius, space, type_size};

/// Sidebar section listing user-created collections with an inline `+` creator.
pub(super) fn sidebar_collections(state: AppState) -> View {
    let palette = palette();
    let collections = state.collections();
    let active_id = state.active_collection();
    let adding = state.collection_adding();
    let toggle_add = state.clone();

    let mut section = view().w_full().flex_col().gap(px(2.0)).pt(px(16.0)).child(
        view()
            .w_full()
            .flex_row()
            .items_center()
            .justify_between()
            .px(px(space::SM))
            .pb(px(4.0))
            .child(
                text(t!("nav.collections").to_string())
                    .text_size(px(type_size::CAPTION))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(palette.faint),
            )
            .child(button::icon_button(
                Glyph::Plus,
                t!("nav.collections").to_string(),
                move || toggle_add.toggle_collection_adding(),
            )),
    );

    if adding {
        let draft_val = state.clone();
        let draft_chg = state.clone();
        let draft_sub = state.clone();
        section = section.child(
            view().w_full().px(px(space::SM)).pb(px(4.0)).child(
                input()
                    .w_full()
                    .value(move || draft_val.collection_draft())
                    .placeholder(t!("library.collection_placeholder"))
                    .text_size(px(type_size::CAPTION))
                    .text_color(palette.ink)
                    .px(px(8.0))
                    .py(px(5.0))
                    .rounded(px(radius::CONTROL))
                    .bg(palette.well)
                    .on_change(move |v: &str| draft_chg.set_collection_draft(v))
                    .on_submit(move |_: &str| draft_sub.submit_create_collection()),
            ),
        );
    }

    for col in collections {
        let is_active = active_id.as_deref() == Some(col.id.as_str());
        let count = state.collection_count(&col.id);
        let pick_state = state.clone();
        let pick_id = col.id.clone();
        let del_state = state.clone();
        let del_id = col.id.clone();
        let row_label = col.name.clone();

        let item = view()
            .flex_1()
            .min_w(px(0.0))
            .h(px(28.0))
            .px(px(space::SM))
            .rounded(px(radius::CONTROL))
            .bg(if is_active { accent_tint() } else { clear() })
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(space::XS))
            .child(
                text(col.name)
                    .number_of_lines(1)
                    .text_size(px(type_size::LABEL))
                    .font_weight(if is_active {
                        FontWeight::MEDIUM
                    } else {
                        FontWeight::NORMAL
                    })
                    .text_color(if is_active {
                        palette.accent
                    } else {
                        palette.ink
                    }),
            )
            .child(
                text(format!("{count}"))
                    .font_family(mono_family())
                    .text_size(px(type_size::MICRO))
                    .text_color(if is_active {
                        palette.accent
                    } else {
                        palette.faint
                    }),
            );

        section = section.child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .gap(px(2.0))
                .child(button::content(
                    row_label,
                    is_active,
                    move || pick_state.select_collection(Some(pick_id.clone())),
                    item,
                ))
                .child(button::icon_button(
                    Glyph::Xmark,
                    t!("reader.delete_item").to_string(),
                    move || del_state.delete_collection(&del_id),
                )),
        );
    }

    section
}

/// Floating bottom vibrancy bar shown during library multi-select batch mode.
pub(super) fn batch_action_bar(state: AppState) -> View {
    if !state.batch_mode() {
        return view();
    }
    let palette = palette();
    let count = state.batch_selected_count();
    let confirming = state.batch_confirm_delete();
    let collections = state.collections();

    let all_state = state.clone();
    let clear_state = state.clone();
    let done_state = state.clone();
    let series_val = state.clone();
    let series_chg = state.clone();
    let author_val = state.clone();
    let author_chg = state.clone();
    let apply_state = state.clone();
    let arm_del = state.clone();
    let confirm_del = state.clone();
    let cancel_del = state.clone();

    let mut content = view()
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
                .gap(px(space::SM))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(space::SM))
                        .child(
                            text(t!("library.batch_selected", count = count).to_string())
                                .text_size(px(type_size::BODY))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(palette.ink),
                        )
                        .child(button::ghost(
                            t!("library.batch_select_all").to_string(),
                            move || all_state.batch_select_all_visible(),
                        ))
                        .child(button::ghost(
                            t!("library.batch_clear").to_string(),
                            move || clear_state.batch_clear_selection(),
                        )),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(space::XS))
                        .child(if confirming {
                            view()
                                .flex_row()
                                .items_center()
                                .gap(px(space::XS))
                                .child(button::primary(
                                    t!("library.batch_confirm_delete", count = count).to_string(),
                                    None,
                                    move || confirm_del.confirm_batch_delete(),
                                ))
                                .child(button::ghost(t!("reader.cancel").to_string(), move || {
                                    cancel_del.cancel_batch_delete()
                                }))
                                .into_element()
                        } else {
                            button::ghost(t!("library.batch_delete").to_string(), move || {
                                arm_del.arm_batch_delete()
                            })
                            .into_element()
                        })
                        .child(button::chip(
                            t!("library.batch_done").to_string(),
                            true,
                            move || done_state.exit_batch_mode(),
                        )),
                ),
        )
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .gap(px(space::XS))
                .child(
                    input()
                        .flex_1()
                        .value(move || series_val.batch_series_input())
                        .placeholder(t!("library.batch_series_placeholder"))
                        .text_size(px(type_size::CAPTION))
                        .text_color(palette.ink)
                        .px(px(8.0))
                        .py(px(6.0))
                        .rounded(px(radius::CONTROL))
                        .bg(palette.well)
                        .on_change(move |v: &str| series_chg.set_batch_series_input(v)),
                )
                .child(
                    input()
                        .flex_1()
                        .value(move || author_val.batch_author_input())
                        .placeholder(t!("library.batch_author_placeholder"))
                        .text_size(px(type_size::CAPTION))
                        .text_color(palette.ink)
                        .px(px(8.0))
                        .py(px(6.0))
                        .rounded(px(radius::CONTROL))
                        .bg(palette.well)
                        .on_change(move |v: &str| author_chg.set_batch_author_input(v)),
                )
                .child(button::primary(
                    t!("library.batch_apply").to_string(),
                    None,
                    move || apply_state.batch_apply_metadata(),
                )),
        );

    if !collections.is_empty() && count > 0 {
        let mut col_row = view()
            .w_full()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(space::XS))
            .child(
                text(t!("detail.collections").to_string())
                    .text_size(px(type_size::CAPTION))
                    .text_color(palette.muted),
            );
        for col in collections {
            let add = state.clone();
            let cid = col.id.clone();
            col_row = col_row.child(button::chip(format!("+ {}", col.name), false, move || {
                add.batch_add_to_collection(&cid);
            }));
        }
        content = content.child(col_row);
    }

    let card = surface::overlay(content, 14.0);
    view()
        .absolute()
        .bottom(px(18.0))
        .left(px(0.0))
        .right(px(0.0))
        .z_index(90)
        .items_center()
        .pointer_events(PointerEvents::BoxNone)
        .child(
            view()
                .w(px(640.0_f32.min((window().width.0 - 40.0).max(280.0))))
                .child(card),
        )
}
