//! The shelf: every book, most recently opened first.

use nsh_core::prelude::*;

use crate::state::AppState;
use crate::theme::palette;
use crate::widgets::book_card::book_card;
use crate::widgets::button::primary_button;

/// The library screen.
pub fn library(state: AppState) -> impl IntoElement {
    let condition = state.clone();
    let empty_state = state.clone();
    let shelf_state = state.clone();
    let footer_state = state.clone();

    view()
        .flex_1()
        .flex_col()
        .child(header(state))
        .child(
            view().flex_1().px(px(40.0)).pb(px(28.0)).child(
                when(
                    move || condition.library.get().is_empty(),
                    move || empty(empty_state.clone()),
                )
                .otherwise(move || shelf(shelf_state.clone())),
            ),
        )
        .child(footer(footer_state))
}

/// The app's name and the way in.
fn header(state: AppState) -> impl IntoElement {
    let palette = palette();
    view()
        .flex_row()
        .items_end()
        .justify_between()
        .px(px(40.0))
        .pt(px(34.0))
        .pb(px(26.0))
        .child(
            view()
                .flex_col()
                .gap(px(3.0))
                .child(
                    text("Sukima")
                        .text_size(px(30.0))
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(
                    text("the space between")
                        .text_size(px(12.0))
                        .text_color(palette.faint),
                ),
        )
        .child(primary_button("Import books", move || state.import()))
}

/// What an empty shelf shows: a shelf drawn in spines, and one instruction.
fn empty(state: AppState) -> impl IntoElement {
    let palette = palette();
    view()
        .flex_1()
        .items_center()
        .justify_center()
        .gap(px(28.0))
        .child(shelf_graphic())
        .child(
            view()
                .flex_col()
                .items_center()
                .gap(px(7.0))
                .child(
                    text("The shelf is empty")
                        .text_size(px(20.0))
                        .font_weight(FontWeight::MEDIUM),
                )
                .child(
                    text("Import a TXT, EPUB or CBZ file to begin.")
                        .text_size(px(14.0))
                        .text_color(palette.muted),
                ),
        )
        .child(primary_button("Import books", move || state.import()))
}

/// A few spines standing on a shelf board.
fn shelf_graphic() -> impl IntoElement {
    let palette = palette();
    view()
        .flex_col()
        .items_center()
        .child(
            view()
                .flex_row()
                .items_end()
                .gap(px(5.0))
                .h(px(170.0))
                .child(spine(0x8c4a3f, 158.0, 24.0))
                .child(spine(0x3f5566, 140.0, 20.0))
                .child(spine(0x6b5a3f, 166.0, 28.0))
                .child(spine(0x44604d, 128.0, 18.0))
                .child(spine(0x5a4a6b, 150.0, 22.0))
                .child(spine(0x7a5a4a, 120.0, 16.0))
                .child(spine(0x4a5a6b, 162.0, 26.0)),
        )
        .child(
            view()
                .w(px(310.0))
                .h(px(6.0))
                .rounded(px(3.0))
                .bg(palette.line),
        )
}

/// One spine: the book's color, with a paper label near its top.
fn spine(color: u32, height: f32, width: f32) -> impl IntoElement {
    view()
        .w(px(width))
        .h(px(height))
        .rounded(px(2.0))
        .bg(rgb(color))
        .child(
            view()
                .mt(px(18.0))
                .w_full()
                .h(px(2.0))
                .bg(rgb(0xffffff))
                .opacity(0.3),
        )
}

/// Every book, as cards.
fn shelf(state: AppState) -> impl IntoElement {
    let palette = palette();
    let row = state.clone();
    view()
        .flex_col()
        .gap(px(16.0))
        .child(
            text(move || {
                let library = row.library.get();
                if library.is_empty() {
                    String::new()
                } else {
                    format!("{} books", library.len())
                }
            })
            .text_size(px(12.0))
            .text_color(palette.muted),
        )
        .child(
            view().flex_row().flex_wrap().gap(px(26.0)).child(
                state
                    .books()
                    .into_iter()
                    .map(move |book| book_card(state.clone(), book)),
            ),
        )
}

/// The bottom line: how many books, and what went wrong.
fn footer(state: AppState) -> impl IntoElement {
    let palette = palette();
    let counts = state.clone();
    let notice = state.clone();
    let dismiss = state;
    view()
        .flex_col()
        .child(view().h(px(1.0)).w_full().bg(palette.line))
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .px(px(40.0))
                .py(px(13.0))
                .child(
                    text(move || format!("{} books · TXT, EPUB, CBZ", counts.library.get().len()))
                        .text_size(px(12.0))
                        .text_color(palette.muted),
                )
                .child(
                    view()
                        .max_w(px(560.0))
                        .on_press(move || dismiss.notice.set(None))
                        .child(
                            text(move || {
                                notice
                                    .notice
                                    .get()
                                    .map(|notice| notice.to_string())
                                    .unwrap_or_default()
                            })
                            .number_of_lines(1)
                            .text_size(px(12.0))
                            .text_color(palette.accent),
                        ),
                ),
        )
}
