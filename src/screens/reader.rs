//! The reader: one chapter at a time, set like a page.
//!
//! Pagination is not here yet; a chapter scrolls. The text is laid out by
//! NSH's text engine with a book's measure, line height and justification.

use nsh_core::prelude::*;
use sukima_formats::ChapterBody;

use crate::state::AppState;
use crate::theme::palette;
use crate::widgets::button::ghost_button;

/// The reader screen.
pub fn reader(state: AppState) -> impl IntoElement {
    let back = state.clone();
    let body_state = state.clone();
    let footer_state = state;
    view()
        .flex_1()
        .flex_col()
        .child(top_bar(back))
        .child(self::body(body_state))
        .child(footer(footer_state))
}

/// The bar above the page: the way back, the book, the chapter.
fn top_bar(state: AppState) -> impl IntoElement {
    let palette = palette();
    let title = state.clone();
    let chapters = state.clone();
    view()
        .flex_row()
        .items_center()
        .gap(px(18.0))
        .px(px(28.0))
        .py(px(14.0))
        .child(ghost_button("Library", move || state.close()))
        .child(
            view().flex_1().items_center().child(
                text(move || {
                    title
                        .opened
                        .get()
                        .map_or_else(String::new, |opened| opened.book.title.clone())
                })
                .number_of_lines(1)
                .text_size(px(13.0))
                .text_color(palette.muted),
            ),
        )
        .child(
            text(move || {
                chapters.opened.get().map_or_else(String::new, |opened| {
                    format!("{} / {}", opened.chapter + 1, opened.chapters.len())
                })
            })
            .text_size(px(12.0))
            .text_color(palette.faint),
        )
}

/// The page.
fn body(state: AppState) -> impl IntoElement {
    let palette = palette();
    let opened = state.opened.get();
    match opened {
        None => view().flex_1().items_center().justify_center().child(
            text("Opening…")
                .text_size(px(14.0))
                .text_color(palette.muted),
        ),
        Some(opened) => {
            let heading = opened
                .current()
                .map(|chapter| chapter.title.clone())
                .unwrap_or_default();
            let content = match opened.current().map(|chapter| &chapter.body) {
                Some(ChapterBody::Text(text_body)) => view()
                    .flex_col()
                    .gap(px(28.0))
                    .child(text(heading).text_size(px(12.0)).text_color(palette.muted))
                    .child(
                        text(text_body.clone())
                            .text_size(px(18.0))
                            .line_height(px(34.0))
                            .text_justify()
                            .text_color(palette.ink),
                    ),
                Some(ChapterBody::Images(pages)) => view()
                    .flex_col()
                    .gap(px(16.0))
                    .child(text(heading).text_size(px(12.0)).text_color(palette.muted))
                    .child(
                        text(format!(
                            "{} pages · the comic reader is the next milestone",
                            pages.len()
                        ))
                        .text_size(px(14.0))
                        .text_color(palette.muted),
                    ),
                None => view().child(text("This chapter is empty.")),
            };
            view().flex_1().child(
                scroll().flex_1().items_center().child(
                    // The page: a sheet of paper on the desk.
                    view()
                        .w(px(760.0))
                        .my(px(36.0))
                        .px(px(56.0))
                        .py(px(52.0))
                        .rounded(px(6.0))
                        .bg(palette.card)
                        .border_1()
                        .border_color(palette.line)
                        .shadow_lg()
                        .child(content),
                ),
            )
        }
    }
}

/// The bottom bar: turning chapters.
fn footer(state: AppState) -> impl IntoElement {
    let palette = palette();
    let previous = state.clone();
    let next = state;
    view()
        .flex_col()
        .child(view().h(px(1.0)).w_full().bg(palette.line))
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .px(px(28.0))
                .py(px(10.0))
                .child(ghost_button("Previous chapter", move || previous.turn(-1)))
                .child(
                    text("NSH · Rust")
                        .text_size(px(10.0))
                        .text_color(palette.faint),
                )
                .child(ghost_button("Next chapter", move || next.turn(1))),
        )
}
