//! A book on the shelf: its cover, its title, its author.

use std::path::PathBuf;

use nsh_core::prelude::*;
use sukima_core::Book;

use crate::state::AppState;
use crate::theme::{cover_tint, palette};

/// One book, as the shelf shows it.
pub fn book_card(state: AppState, book: Book) -> impl IntoElement {
    let palette = palette();
    let tint = cover_tint(&book.title);
    let initial = book
        .title
        .chars()
        .next()
        .map(|character| character.to_string())
        .unwrap_or_default();
    let format = book.format.label();
    let byline = book.byline().to_owned();
    let cover = book.cover.clone();
    let id = book.id;
    let title = book.title;

    view()
        .w(px(148.0))
        .flex_col()
        .gap(px(9.0))
        .child(
            view()
                .w_full()
                .h(px(202.0))
                .rounded(px(4.0))
                .overflow_hidden()
                .border_1()
                .border_color(palette.line)
                .shadow_lg()
                .transition_transform()
                .hover(|style| style.translate_y(px(-6.0)))
                .active(|style| style.translate_y(px(-2.0)))
                .on_press(move || state.open(id.clone()))
                .child(
                    view()
                        .flex_row()
                        .w_full()
                        .h_full()
                        // The spine, a shade darker than the cover.
                        .child(view().w(px(9.0)).h_full().bg(rgb(0x000000)).opacity(0.16))
                        .child(cover_art(cover, tint, initial, format)),
                ),
        )
        .child(
            text(title)
                .number_of_lines(1)
                .text_size(px(14.0))
                .font_weight(FontWeight::MEDIUM),
        )
        .child(
            text(byline)
                .number_of_lines(1)
                .text_size(px(12.0))
                .text_color(palette.muted),
        )
}

/// The book's own cover, or a typographic one when the file brought none.
fn cover_art(cover: Option<PathBuf>, tint: Rgba, initial: String, format: &'static str) -> View {
    let art = view().flex_1().h_full();
    match cover {
        Some(path) => art.child(
            image(path.to_string_lossy().into_owned())
                .w_full()
                .h_full()
                .object_fit(ResizeMode::Cover),
        ),
        None => art
            .bg(tint)
            .items_center()
            .justify_center()
            .gap(px(10.0))
            .child(
                text(initial)
                    .text_size(px(56.0))
                    .font_weight(FontWeight::LIGHT)
                    .text_color(rgb(0xfff8ef)),
            )
            .child(
                text(format)
                    .text_size(px(10.0))
                    .text_color(rgb(0xfff8ef))
                    .opacity(0.72),
            ),
    }
}
