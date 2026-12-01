//! The reader: the open book's chapter, set as pages.
//!
//! The text engine lays the whole chapter out as one column of lines; a
//! page is a window onto that column. [`crate::pagination`] keeps the line
//! starts the engine reports, the window moves down the column as pages
//! turn, and the saved place is the UTF-16 offset of the page's first line,
//! so a narrower or wider window re-pages without losing the reader.
//!
//! Pages are sized in whole lines: the sheet is as tall as the window can
//! hold, rounded down to a multiple of the line height, so a page boundary
//! never cuts a line in half.

use nsh_core::prelude::*;
use sukima_formats::ChapterBody;

use crate::state::AppState;
use crate::theme::palette;
use crate::widgets::button::ghost_button;

/// The book's measure: how wide a page is, in points.
const MEASURE: f32 = 760.0;
/// The page's horizontal padding.
const SHEET_PADDING_X: f32 = 56.0;
/// The page's vertical padding.
const SHEET_PADDING_Y: f32 = 40.0;
/// The margin above and below the page.
const SHEET_MARGIN_Y: f32 = 22.0;
/// The chapter line above the text.
const HEADER_HEIGHT: f32 = 40.0;
/// The folio below the text.
const FOOTER_HEIGHT: f32 = 36.0;
/// The book's type size.
const TYPE_SIZE: f32 = 18.0;
/// The height of one line of the book.
const LINE_HEIGHT: f32 = 34.0;
/// The fewest lines a page holds, however short the window.
const MIN_LINES: usize = 5;

/// How many lines a window `height` points tall holds.
fn lines_per_page(height: f32) -> usize {
    let chrome = 2.0 * SHEET_MARGIN_Y + 2.0 * SHEET_PADDING_Y + HEADER_HEIGHT + FOOTER_HEIGHT;
    let lines = (height - chrome) / LINE_HEIGHT;
    if lines.is_finite() && lines >= 1.0 {
        (lines.floor() as usize).max(MIN_LINES)
    } else {
        MIN_LINES
    }
}

/// The reader screen.
pub fn reader(state: AppState) -> impl IntoElement {
    let back = state.clone();
    let body_state = state.clone();
    let footer_state = state;
    view()
        .flex_1()
        .flex_col()
        .child(top_bar(back))
        .child(body(body_state))
        .child(footer(footer_state))
}

/// The bar above the page: the way back, the book, the chapter.
fn top_bar(state: AppState) -> impl IntoElement {
    let palette = palette();
    let back = state.clone();
    let title = state.clone();
    let counter = state.clone();
    let previous = state.clone();
    let next = state;
    view()
        .flex_row()
        .items_center()
        .gap(px(18.0))
        .px(px(28.0))
        .py(px(12.0))
        .child(ghost_button("Library", move || back.close()))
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
            view()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(ghost_button("‹", move || previous.turn(-1)))
                .child(
                    text(move || {
                        counter.opened.get().map_or_else(String::new, |opened| {
                            format!("{} / {}", opened.chapter + 1, opened.chapters.len())
                        })
                    })
                    .text_size(px(12.0))
                    .text_color(palette.faint),
                )
                .child(ghost_button("›", move || next.turn(1))),
        )
}

/// The page on the desk, centered in what the window leaves.
fn body(state: AppState) -> impl IntoElement {
    let measured = state.clone();
    let page_state = state;
    view()
        .flex_1()
        .w_full()
        .items_center()
        .justify_center()
        .on_layout(move |bounds: &Bounds<Points>| {
            measured.set_per_page(lines_per_page(bounds.size.height.0));
        })
        .child(dynamic(move || page(page_state.clone())))
}

/// The page: a chapter line, the text, and its folio.
fn page(state: AppState) -> impl IntoElement {
    let palette = palette();
    let opened = state.opened.get();
    let sheet = view()
        .w(px(MEASURE))
        .px(px(SHEET_PADDING_X))
        .py(px(SHEET_PADDING_Y))
        .rounded(px(6.0))
        .bg(palette.card)
        .border_1()
        .border_color(palette.line)
        .shadow_lg()
        .flex_col();

    let Some(opened) = opened else {
        let notice = state.notice.get();
        let message = notice.map_or_else(|| "Opening…".to_owned(), |notice| notice.to_string());
        return sheet
            .h(px(360.0))
            .items_center()
            .justify_center()
            .gap(px(6.0))
            .child(text(message).text_size(px(14.0)).text_color(palette.muted));
    };

    let chapter = opened.current().cloned();
    let heading = chapter
        .as_ref()
        .map_or_else(String::new, |chapter| chapter.title.clone());
    let content = match chapter.map(|chapter| chapter.body) {
        Some(ChapterBody::Text(body)) => text_column(state.clone(), body),
        Some(ChapterBody::Images(pages)) => view().flex_1().items_center().justify_center().child(
            text(format!(
                "{} pages · the comic reader is the next milestone",
                pages.len()
            ))
            .text_size(px(14.0))
            .text_color(palette.muted),
        ),
        None => view()
            .flex_1()
            .items_center()
            .justify_center()
            .child(text("This chapter is empty.")),
    };

    sheet
        .child(
            view()
                .h(px(HEADER_HEIGHT))
                .w_full()
                .flex_row()
                .items_start()
                .child(
                    text(heading)
                        .number_of_lines(1)
                        .text_size(px(12.0))
                        .text_color(palette.muted),
                ),
        )
        .child(content)
        .child(folio(state))
}

/// The chapter's text as a tall column behind the page's window.
fn text_column(state: AppState, body: String) -> View {
    let palette = palette();
    let pagination = state.pagination.get();
    let page_height = (pagination.per_page() as f32) * LINE_HEIGHT;
    let offset = page_height * pagination.page() as f32;
    let laid_out = state;
    view().h(px(page_height)).w_full().overflow_hidden().child(
        view().w_full().translate_y(px(-offset)).child(
            text(body)
                .text_size(px(TYPE_SIZE))
                .line_height(px(LINE_HEIGHT))
                .text_justify()
                .text_color(palette.ink)
                .on_text_layout(move |geometry: &nsh_core::TextGeometry| {
                    let lines = geometry
                        .lines()
                        .iter()
                        .map(|line| line.start)
                        .collect::<Vec<u32>>();
                    laid_out.set_lines(lines);
                }),
        ),
    )
}

/// The page number at the foot of the page.
fn folio(state: AppState) -> impl IntoElement {
    let palette = palette();
    let pages = state;
    view()
        .h(px(FOOTER_HEIGHT))
        .w_full()
        .items_center()
        .justify_center()
        .child(
            text(move || {
                let pagination = pages.pagination.get();
                format!("{} / {}", pagination.page() + 1, pagination.pages())
            })
            .text_size(px(11.0))
            .text_color(palette.faint),
        )
}

/// The bottom bar: turning pages, and the keys that do it.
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
                .py(px(8.0))
                .child(ghost_button("‹ Page", move || previous.turn_page(-1)))
                .child(
                    text(move || {
                        format!(
                            "{} {} pages · {} {} chapters · space next page",
                            key_label("left"),
                            key_label("right"),
                            key_label("mod+left"),
                            key_label("mod+right"),
                        )
                    })
                    .text_size(px(11.0))
                    .text_color(palette.faint),
                )
                .child(ghost_button("Page ›", move || next.turn_page(1))),
        )
}
