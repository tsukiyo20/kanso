//! A book standing on the shelf: its cover, turned a little into the room.

use nsh_core::prelude::*;
use sukima_core::Book;

use crate::state::AppState;
use crate::theme::{cover_tint, palette};
use crate::widgets::cover::book_cover;

/// How wide one book stands.
pub const BOOK_WIDTH: f32 = 132.0;
/// How tall its cover is.
pub const BOOK_HEIGHT: f32 = 196.0;
/// The gap between two books.
pub const BOOK_GAP: f32 = 18.0;
/// The shelf board under the books.
pub const BOARD_HEIGHT: f32 = 7.0;
/// The space between the board and the book's name.
pub const CAPTION_GAP: f32 = 11.0;

/// One book, as the shelf shows it.
///
/// `index` decides which way the book leans: a shelf of books all at the
/// same angle looks printed, so they alternate. Hovering a book lifts it
/// off the shelf and turns it to face the reader.
pub fn book_card(state: AppState, book: Book, index: usize) -> View {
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
    let title = book.title.clone();
    let cover = book.cover.clone();
    let label = progress_label(&state, &book, &byline);
    let id = book.id.clone();
    let angle = if index.is_multiple_of(2) { -5.0 } else { -2.5 };

    view()
        .w(px(BOOK_WIDTH))
        .flex_col()
        .child(
            view()
                .w_full()
                .h(px(BOOK_HEIGHT))
                .relative()
                .perspective(px(1100.0))
                .rotate_y(deg(angle))
                .transition_transform()
                .hover(|style| style.rotate_y(deg(0.0)).translate_y(px(-10.0)))
                .active(|style| style.translate_y(px(-4.0)))
                .rounded(px(3.0))
                .overflow_hidden()
                .shadow_lg()
                .on_press(move || state.open(id.clone()))
                .child(book_cover(cover, tint, initial, Some(format))),
        )
        .child(
            view()
                .mt(px(BOARD_HEIGHT + CAPTION_GAP))
                .w_full()
                .flex_col()
                .gap(px(2.0))
                .child(
                    text(title)
                        .number_of_lines(1)
                        .text_size(px(12.0))
                        .font_weight(FontWeight::MEDIUM),
                )
                .child(
                    text(label)
                        .number_of_lines(1)
                        .text_size(px(11.0))
                        .text_color(palette.muted),
                ),
        )
}

/// What the shelf says under a book: how far the reader got, else the
/// author (or the format, for a book without one).
fn progress_label(state: &AppState, book: &Book, byline: &str) -> String {
    let Some(progress) = state.library.get().progress(&book.id).copied() else {
        return byline.to_owned();
    };
    if book.chapter_count == 0 {
        return byline.to_owned();
    }
    format!("{} / {} chapters", progress.chapter + 1, book.chapter_count)
}
