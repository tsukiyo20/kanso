//! Book covers: the file's own art, or a cloth cover set when it has none.

use nsh_core::prelude::*;
use sukima_core::Book;

use crate::theme::book_family;

/// A book's face, filling the box it is given.
///
/// A cover the file carried is drawn as an image and cropped to the box.
/// A book without one gets a cloth binding in its stable tint, the title
/// set in the book face, the author, and the small marks of an edition.
pub fn book_face(book: Book, tint: Rgba, width: f32) -> View {
    match book.cover.clone() {
        Some(path) => view()
            .relative()
            .w_full()
            .h_full()
            .child(
                image(path.to_string_lossy().into_owned())
                    .w_full()
                    .h_full()
                    .object_fit(ResizeMode::Cover),
            )
            .child(
                view()
                    .absolute()
                    .inset_0()
                    .border_1()
                    .border_color(rgb(0xffffff))
                    .opacity(0.10),
            ),
        None => cloth_cover(&book, tint, width),
    }
}

/// A book with no cover: cloth, a title, and the small marks of an edition.
fn cloth_cover(book: &Book, tint: Rgba, width: f32) -> View {
    let title_size = (width / 8.4).clamp(13.0, 17.0);
    let mut face = view()
        .relative()
        .w_full()
        .h_full()
        .bg(tint)
        .p(px(12.0))
        .flex_col()
        .child(
            view()
                .absolute()
                .inset(px(7.0))
                .rounded(px(1.0))
                .border_1()
                .border_color(rgb(0xffffff))
                .opacity(0.16),
        )
        .child(
            view()
                .h(px(1.0))
                .w(px(18.0))
                .bg(rgb(0xffffff))
                .opacity(0.55),
        )
        .child(
            view().pt(px(10.0)).child(
                text(book.title.clone())
                    .font_family(book_family())
                    .number_of_lines(4)
                    .text_size(px(title_size))
                    .line_height(px(title_size * 1.35))
                    .text_color(rgb(0xfff8ee)),
            ),
        )
        .child(view().flex_1());
    if let Some(author) = book.author.clone() {
        face = face.child(
            text(author)
                .number_of_lines(1)
                .text_size(px(9.0))
                .letter_spacing(px(0.3))
                .text_color(rgb(0xfff8ee))
                .opacity(0.76),
        );
    }
    face.child(
        view()
            .flex_row()
            .items_center()
            .justify_between()
            .pt(px(5.0))
            .child(
                text("SUKIMA")
                    .text_size(px(6.0))
                    .letter_spacing(px(1.3))
                    .text_color(rgb(0xfff8ee))
                    .opacity(0.46),
            )
            .child(
                text(book.format.label())
                    .text_size(px(7.0))
                    .letter_spacing(px(0.8))
                    .text_color(rgb(0xfff8ee))
                    .opacity(0.55),
            ),
    )
}
