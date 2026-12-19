//! Book detail modal sheet, series volume strip, and inline metadata editor.

use kanso_core::{Book, BookFormat, ReadingProgress};
use nsh_core::element::input;
use nsh_core::prelude::*;

use crate::preferences::ViewMode;
use crate::state::AppState;
use crate::theme::cover_tint;
use crate::ui::button;
use crate::ui::dialog;
use crate::ui::icon::Glyph;
use crate::ui::menu as ui_menu;
use crate::ui::surface;
use crate::ui::tokens::{
    cover_shadow, display_family, mono_family, palette, radius, space, type_size,
};
use crate::widgets::cover::{book_face, cover_height};

use super::{
    DETAIL_COVER, author_line, chapter_line, format_label, is_web, meta_line, progress_fraction,
    summary_line,
};

// ---------------------------------------------------------------------------
// detail sheet

pub(super) fn detail_sheet(state: AppState) -> AnyElement {
    if !state.detail_open() {
        return view().into_element();
    }
    let close = state.clone();
    let head = state.clone();
    let body = state.clone();
    let foot = state.clone();
    let flight = state;
    let content = view()
        .h_full()
        .flex_col()
        .child(dynamic(move || {
            let Some((book, progress)) = head.selected_book() else {
                return view().into_element();
            };
            sheet_head(head.clone(), book, progress.as_ref()).into_element()
        }))
        .child(surface::hairline_h())
        .child(sheet_body_slot(body))
        .child(surface::hairline_h())
        .child(dynamic(move || {
            let Some((book, progress)) = foot.selected_book() else {
                return view().into_element();
            };
            sheet_foot(foot.clone(), book, progress.as_ref()).into_element()
        }));
    dialog::modal_with_overlay(
        t!("library.sheet_title").to_string(),
        660.0,
        if window().width.0 < 560. { 580. } else { 448. },
        move || close.close_detail(),
        content,
        crate::widgets::hero::flight(flight),
    )
    .into_element()
}

fn sheet_body_slot(state: AppState) -> View {
    if window().width.0 < 560. {
        return view()
            .flex_1()
            .min_h(px(0.))
            .p(px(space::MD))
            .child(dynamic(move || {
                let Some((book, _)) = state.selected_book() else {
                    return view().into_element();
                };
                let mut column = view().w_full().flex_col().gap(px(space::LG));
                if !state.detail_editing() {
                    column = column.child(
                        view().w_full().items_center().py(px(space::SM)).child(
                            view()
                                .w(px(DETAIL_COVER))
                                .h(px(cover_height(DETAIL_COVER)))
                                .element_ref(&state.detail_cover())
                                .rounded(px(radius::CONTROL))
                                .shadow(cover_shadow())
                                .overflow_hidden()
                                .child(book_face(
                                    book.clone(),
                                    cover_tint(&book.title),
                                    DETAIL_COVER,
                                )),
                        ),
                    );
                }
                scroll()
                    .w_full()
                    .h_full()
                    .child(column.child(sheet_body_copy(
                        state.clone(),
                        book,
                        detail_position(&state),
                    )))
                    .into_element()
            }));
    }
    let cover_ref = state.detail_cover();
    let cover_state = state.clone();
    let copy_state = state;
    view()
        .flex_1()
        .min_h(px(0.0))
        .flex_row()
        .gap(px(22.0))
        .px(px(22.0))
        .pt(px(20.0))
        .pb(px(10.0))
        .child(
            view()
                .w(px(DETAIL_COVER))
                .h(px(cover_height(DETAIL_COVER)))
                .flex_none()
                .element_ref(&cover_ref)
                .child(dynamic(move || {
                    let Some((book, _)) = cover_state.selected_book() else {
                        return view().into_element();
                    };
                    let flying = cover_state.hero().is_some();
                    view()
                        .w(px(DETAIL_COVER))
                        .h(px(cover_height(DETAIL_COVER)))
                        .rounded(px(radius::CONTROL))
                        .overflow_hidden()
                        .shadow(cover_shadow())
                        .opacity(if flying { 0.0 } else { 1.0 })
                        .child(book_face(
                            book.clone(),
                            cover_tint(&book.title),
                            DETAIL_COVER,
                        ))
                        .into_element()
                })),
        )
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .flex_col()
                .child(dynamic(move || {
                    let Some((book, _)) = copy_state.selected_book() else {
                        return view().into_element();
                    };
                    scroll()
                        .w_full()
                        .h_full()
                        .child(sheet_body_copy(
                            copy_state.clone(),
                            book,
                            detail_position(&copy_state),
                        ))
                        .into_element()
                })),
        )
}

fn detail_position(state: &AppState) -> (usize, usize, String) {
    let books = state.visible_books();
    let index = state.selected_index();
    let source = books
        .get(index)
        .map(|book| {
            if is_web(book) {
                t!("library.online")
            } else {
                format_label(book).to_owned()
            }
        })
        .unwrap_or_default();
    (index + 1, books.len(), source)
}

fn sheet_head(state: AppState, book: Book, progress: Option<&ReadingProgress>) -> View {
    let palette = palette();
    let close = state.clone();
    let actions = detail_actions_menu(state.clone(), book, progress);
    view()
        .w_full()
        .h(px(48.0))
        .flex_none()
        .flex_row()
        .items_center()
        .justify_between()
        .px(px(22.0))
        .pr(px(18.0))
        .child(
            text(move || t!("library.sheet_title"))
                .role(AccessibilityRole::Header)
                .accessibility_level(1)
                .text_size(px(type_size::TITLE))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(palette.ink),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(space::SM))
                .child(actions)
                .child(button::icon_button_ref(
                    Glyph::Xmark,
                    t!("library.close").to_string(),
                    state.detail_close(),
                    move || {
                        close.close_detail();
                    },
                )),
        )
}

fn detail_actions_menu(
    state: AppState,
    book: Book,
    progress: Option<&ReadingProgress>,
) -> impl IntoElement {
    let started = progress.is_some();
    let finished = progress.is_some_and(|place| place.finished);
    let trigger = ui_menu::icon_trigger(Glyph::More, t!("library.more_actions").to_string());
    let open = {
        let state = state.clone();
        move || state.detail_menu_open()
    };
    let on_change = state.clone();
    let items = {
        let state = state.clone();
        let id = book.id.clone();
        move || {
            let mut entries = Vec::new();
            {
                let edit = state.clone();
                entries.push(
                    ui_menu::action_item(
                        t!("library.edit_metadata").to_string(),
                        false,
                        move || {
                            edit.begin_edit_metadata();
                        },
                    )
                    .into_element(),
                );
            }
            if book.format == BookFormat::Text && book.source.path().is_some() {
                let clean = state.clone();
                let original = book.clone();
                entries.push(
                    ui_menu::action_item(t!("library.clean_copy").to_string(), false, move || {
                        clean.clean_text_copy(original.clone())
                    })
                    .into_element(),
                );
            }
            if !finished {
                let mark = state.clone();
                let mark_id = id.clone();
                entries.push(
                    ui_menu::action_item(
                        t!("library.mark_finished").to_string(),
                        false,
                        move || {
                            mark.mark_book_finished(&mark_id);
                        },
                    )
                    .into_element(),
                );
            }
            if started {
                let reset = state.clone();
                let reset_id = id.clone();
                entries.push(
                    ui_menu::action_item(
                        t!("library.reset_progress").to_string(),
                        false,
                        move || {
                            reset.reset_book_progress(&reset_id);
                        },
                    )
                    .into_element(),
                );
            }
            let arm = state;
            entries.push(
                ui_menu::action_item(t!("library.remove_book").to_string(), true, move || {
                    arm.arm_remove_book();
                })
                .into_element(),
            );
            entries
        }
    };
    ui_menu::menu(
        trigger,
        open,
        move |next| on_change.set_detail_menu_open(next),
        items,
    )
}

/// Inline metadata editor inside the book detail sheet.
fn sheet_metadata_editor(state: AppState) -> View {
    let palette = palette();
    let t_val = state.clone();
    let t_chg = state.clone();
    let a_val = state.clone();
    let a_chg = state.clone();
    let s_val = state.clone();
    let s_chg = state.clone();
    let v_val = state.clone();
    let v_chg = state.clone();
    let v_sub = state.clone();
    let cancel = state.clone();
    let save = state;

    let field_box = |label_text: String, field: AnyElement| -> View {
        view()
            .w_full()
            .flex_col()
            .gap(px(3.0))
            .child(
                text(label_text)
                    .text_size(px(type_size::CAPTION))
                    .text_color(palette.muted),
            )
            .child(field)
    };

    view()
        .flex_1()
        .min_w(px(0.0))
        .flex_col()
        .gap(px(space::SM))
        .child(field_box(
            t!("library.field_title").to_string(),
            input()
                .value(move || t_val.edit_title())
                .auto_focus(true)
                .text_size(px(type_size::BODY))
                .text_color(palette.ink)
                .w_full()
                .px(px(10.0))
                .py(px(6.0))
                .rounded(px(radius::CONTROL))
                .bg(palette.well)
                .on_change(move |value: &str| t_chg.set_edit_title(value))
                .into_element(),
        ))
        .child(field_box(
            t!("library.field_author").to_string(),
            input()
                .value(move || a_val.edit_author())
                .text_size(px(type_size::BODY))
                .text_color(palette.ink)
                .w_full()
                .px(px(10.0))
                .py(px(6.0))
                .rounded(px(radius::CONTROL))
                .bg(palette.well)
                .on_change(move |value: &str| a_chg.set_edit_author(value))
                .into_element(),
        ))
        .child(
            view()
                .w_full()
                .flex_row()
                .gap(px(space::SM))
                .child(
                    view().flex_1().min_w(px(0.0)).child(field_box(
                        t!("library.field_series").to_string(),
                        input()
                            .value(move || s_val.edit_series())
                            .placeholder(t!("library.series_placeholder"))
                            .text_size(px(type_size::BODY))
                            .text_color(palette.ink)
                            .w_full()
                            .px(px(10.0))
                            .py(px(6.0))
                            .rounded(px(radius::CONTROL))
                            .bg(palette.well)
                            .on_change(move |value: &str| s_chg.set_edit_series(value))
                            .into_element(),
                    )),
                )
                .child(
                    view().w(px(88.0)).flex_none().child(field_box(
                        t!("library.field_volume").to_string(),
                        input()
                            .value(move || v_val.edit_series_index())
                            .placeholder("1")
                            .text_size(px(type_size::BODY))
                            .text_color(palette.ink)
                            .w_full()
                            .px(px(10.0))
                            .py(px(6.0))
                            .rounded(px(radius::CONTROL))
                            .bg(palette.well)
                            .on_change(move |value: &str| v_chg.set_edit_series_index(value))
                            .on_submit(move |_: &str| v_sub.save_edit_metadata())
                            .into_element(),
                    )),
                ),
        )
        .child(
            view()
                .w_full()
                .pt(px(space::XS))
                .flex_row()
                .justify_end()
                .gap(px(space::SM))
                .child(button::ghost(t!("reader.cancel").to_string(), move || {
                    cancel.cancel_edit_metadata()
                }))
                .child(button::primary(
                    t!("library.save_metadata").to_string(),
                    None,
                    move || save.save_edit_metadata(),
                )),
        )
}

fn sheet_body_copy(
    state: AppState,
    book: Book,
    (code, total, source): (usize, usize, String),
) -> View {
    if state.detail_editing() {
        return sheet_metadata_editor(state);
    }
    let palette = palette();
    let meta = meta_line(&book);
    let summary = summary_line(&book);
    let author = author_line(&book);
    let series_badge = book.series.clone().zip(book.series_label());
    let excerpt = state.excerpt(&book);
    let toc = state.catalog_preview(&book, 3);
    let mut copy = view()
        .flex_1()
        .min_w(px(0.0))
        .flex_col()
        .child(
            text(format!("{code:02} / {total:02}  ·  {source}"))
                .font_family(mono_family())
                .text_size(px(type_size::CAPTION))
                .letter_spacing(px(1.0))
                .text_color(palette.faint),
        )
        .child(
            text(book.title.clone())
                .number_of_lines(1)
                .font_family(display_family())
                .text_size(px(25.0))
                .line_height(px(28.0))
                .font_weight(FontWeight::SEMIBOLD)
                .letter_spacing(px(-0.8))
                .text_color(palette.ink)
                .mt(px(9.0)),
        );
    if let Some(author) = author {
        copy = copy.child(
            text(author)
                .number_of_lines(1)
                .mt(px(7.0))
                .text_size(px(type_size::LABEL))
                .text_color(palette.muted),
        );
    }
    if let Some((series_name, label)) = series_badge {
        let filter_state = state.clone();
        copy = copy.child(view().mt(px(6.0)).flex_row().child(button::chip(
            label,
            true,
            move || filter_state.filter_by_series(&series_name),
        )));
    }
    copy = copy
        .child(
            text(meta)
                .number_of_lines(1)
                .mt(px(6.0))
                .text_size(px(type_size::CAPTION))
                .text_color(palette.faint),
        )
        .child(
            text(summary)
                .number_of_lines(3)
                .mt(px(space::MD))
                .text_size(px(type_size::LABEL))
                .line_height(px(17.0))
                .text_color(palette.muted),
        );
    if let Some(excerpt) = excerpt {
        copy = copy.child(
            view()
                .mt(px(10.0))
                .pl(px(10.0))
                .border_l_1()
                .border_color(palette.line_strong)
                .child(
                    text(format!("“{}”", excerpt.text))
                        .number_of_lines(1)
                        .font_family(display_family())
                        .text_size(px(type_size::LABEL))
                        .line_height(px(16.0))
                        .text_color(palette.muted),
                )
                .child(
                    text(excerpt.cite)
                        .mt(px(2.0))
                        .text_size(px(type_size::CAPTION))
                        .text_color(palette.faint),
                ),
        );
    }
    if let Some(series) = book.series.as_deref() {
        let volumes = state.volumes(series);
        let mut list = view()
            .w_full()
            .mt(px(space::SM))
            .flex_col()
            .gap(px(4.))
            .child(surface::hairline_h())
            .child(
                text(t!("library.volume_count", count = volumes.len()).to_string())
                    .text_color(palette.muted)
                    .text_size(px(type_size::CAPTION)),
            );
        for (volume, gap) in volumes {
            if let Some((a, b)) = gap {
                let range = if a == b {
                    a.to_string()
                } else {
                    format!("{a}–{b}")
                };
                list = list.child(
                    text(t!("library.gap", range = range).to_string())
                        .text_color(palette.quiet)
                        .text_size(px(type_size::CAPTION)),
                );
            }
            let selected = volume.id == book.id;
            let jump = state.clone();
            let progress = state.progress(&volume.id);
            let status = match progress {
                Some(p) if p.finished => "✓",
                Some(_) => "●",
                None => "○",
            };
            let index = volume
                .series_index
                .map_or_else(|| "—".to_string(), |n| format!("{n:02}"));
            let label = format!(
                "{status}  {index}   {}   ·  {}",
                volume.title,
                volume.format.label()
            );
            let row = view()
                .w_full()
                .px(px(space::SM))
                .py(px(5.))
                .rounded(px(radius::CONTROL))
                .bg(if selected { palette.well } else { palette.card })
                .child(
                    text(label.clone())
                        .number_of_lines(1)
                        .text_size(px(type_size::LABEL))
                        .text_color(if selected {
                            palette.accent
                        } else {
                            palette.ink
                        }),
                );
            list = list.child(button::content(
                label,
                selected,
                move || {
                    jump.dismiss_detail();
                    jump.open(volume.id.clone());
                },
                row,
            ));
        }
        copy = copy.child(list);
    }
    let collections = state.collections();
    if !collections.is_empty() {
        let mut chips = view()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(space::XS))
            .mt(px(4.0));
        for col in collections {
            let active = state.book_in_collection(&col.id, &book.id);
            let toggle = state.clone();
            let cid = col.id.clone();
            let bid = book.id.clone();
            chips = chips.child(button::chip(col.name, active, move || {
                toggle.toggle_book_in_collection(&cid, bid.clone());
            }));
        }
        copy = copy.child(
            view()
                .mt(px(10.0))
                .pt(px(7.0))
                .border_t_1()
                .border_color(palette.line)
                .child(
                    text(move || t!("detail.collections"))
                        .role(AccessibilityRole::Header)
                        .accessibility_level(3)
                        .text_size(px(type_size::LABEL))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.faint),
                )
                .child(chips),
        );
    }
    if !toc.is_empty() {
        let mut rows = view().flex_col().gap(px(1.0)).mt(px(3.0));
        for (title, number) in toc {
            rows = rows.child(
                view()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(space::MD))
                    .child(
                        text(title)
                            .number_of_lines(1)
                            .text_size(px(type_size::CAPTION))
                            .text_color(palette.muted),
                    )
                    .child(
                        text(format!("{number}"))
                            .font_family(mono_family())
                            .text_size(px(type_size::MICRO))
                            .text_color(palette.quiet),
                    ),
            );
        }
        copy = copy.child(
            view()
                .mt(px(10.0))
                .pt(px(7.0))
                .border_t_1()
                .border_color(palette.line)
                .child(
                    text(move || t!("library.contents"))
                        .role(AccessibilityRole::Header)
                        .accessibility_level(3)
                        .text_size(px(type_size::LABEL))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.faint)
                        .mb(px(3.0)),
                )
                .child(rows),
        );
    }

    copy
}

fn sheet_foot(state: AppState, book: Book, progress: Option<&ReadingProgress>) -> View {
    let palette = palette();
    if state.detail_confirm_remove() {
        let cancel = state.clone();
        let confirm = state;
        let remove_id = book.id;
        return view()
            .w_full()
            .h(px(66.0))
            .flex_none()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(space::MD))
            .px(px(22.0))
            .child(
                text(t!("library.remove_confirm", title = book.title))
                    .number_of_lines(1)
                    .text_size(px(type_size::BODY))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(palette.ink)
                    .flex_1(),
            )
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(space::SM))
                    .child(button::secondary(
                        t!("library.cancel").to_string(),
                        None,
                        move || cancel.cancel_remove_book(),
                    ))
                    .child(button::destructive_action(
                        t!("library.remove_action").to_string(),
                        move || confirm.remove_book(&remove_id),
                    )),
            );
    }
    if window().width.0 < 560. {
        let go = state.clone();
        let pct = state
            .resume_fraction(&book.id)
            .unwrap_or_else(|| progress_fraction(&book, progress));
        return view()
            .w_full()
            .flex_none()
            .flex_row()
            .items_center()
            .justify_between()
            .p(px(space::MD))
            .child(
                text(format!("{:.0}%", pct * 100.))
                    .text_color(palette.muted)
                    .font_family(mono_family()),
            )
            .child(button::primary_ref(
                if progress.is_some() {
                    t!("library.continue_reading")
                } else {
                    t!("library.start_reading")
                }
                .to_string(),
                None,
                state.detail_continue(),
                move || {
                    go.dismiss_detail();
                    go.open(book.id.clone());
                },
            ));
    }
    let shelf = state.clone();
    let continue_reading = state.clone();
    let id = book.id.clone();
    let fraction = state
        .resume_fraction(&book.id)
        .unwrap_or_else(|| progress_fraction(&book, progress));
    let percent = (fraction * 100.0).round() as i32;
    let chapter = chapter_line(&book, progress);
    view()
        .w_full()
        .h(px(66.0))
        .flex_none()
        .flex_row()
        .items_center()
        .gap(px(space::MD))
        .px(px(22.0))
        .pt(px(space::SM))
        .pb(px(10.0))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .child(
                    text(move || t!("library.progress"))
                        .text_size(px(type_size::CAPTION))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.faint),
                )
                .child(
                    view()
                        .mt(px(6.0))
                        .w_full()
                        .h(px(4.0))
                        .rounded_full()
                        .overflow_hidden()
                        .bg(palette.well)
                        .child(
                            view()
                                .w(percentage(fraction))
                                .h_full()
                                .rounded_full()
                                .bg(palette.accent),
                        ),
                )
                .child(
                    view()
                        .mt(px(5.0))
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(space::SM))
                        .child(
                            text(chapter)
                                .number_of_lines(1)
                                .text_size(px(type_size::CAPTION))
                                .text_color(palette.faint),
                        )
                        .child(
                            text(format!("{percent}%"))
                                .font_family(mono_family())
                                .text_size(px(type_size::CAPTION))
                                .text_color(palette.muted),
                        ),
                ),
        )
        .child(button::secondary_ref(
            t!("library.show_on_shelf").to_string(),
            state.detail_shelf(),
            move || {
                shelf.select_book(&id);
                shelf.set_view_mode(ViewMode::Shelf);
            },
        ))
        .child(button::primary_ref(
            t!("library.continue_reading").to_string(),
            None,
            state.detail_continue(),
            move || {
                continue_reading.dismiss_detail();
                continue_reading.open(book.id.clone());
            },
        ))
}
