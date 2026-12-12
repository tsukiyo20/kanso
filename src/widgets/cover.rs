//! Book covers: the file's own art, or a quiet cloth binding set when it
//! has none.
//!
//! A cover is the one place the shelf lets a book speak. The queue keeps
//! its bindings blank; only the book pulled out to face the reader shows
//! its art, title and marks.

use kanso_core::{Book, BookFormat, BookSource};
use nsh_core::prelude::*;

use crate::theme::{binding, display_family, mono_family};
use crate::ui::tokens::{space, type_size};

/// A book cover's width-to-height ratio: the 2:3 of a printed book.
///
/// This is content, not UI geometry: the window may change the width, but
/// never the proportion of the object the book depicts. Height is always
/// derived, so no call site can drift from the ratio.
pub const RATIO: f32 = 1.5;

/// The height of a cover `width` points wide.
pub fn cover_height(width: f32) -> f32 {
    width * RATIO
}

/// A book's face, filling the box it is given.
pub fn book_face(book: Book, _tint: Rgba, width: f32) -> View {
    match book.cover.clone() {
        Some(path) => art_cover(path),
        None => cloth_cover(&book, width),
    }
}

/// A cover the file carried: art, cropped, with the small marks of a bound
/// object over it.
fn art_cover(path: std::path::PathBuf) -> View {
    view()
        .relative()
        .w_full()
        .h_full()
        .overflow_hidden()
        .bg(rgb(0xe9e4dc))
        .child(
            image(path.to_string_lossy().into_owned())
                .w_full()
                .h_full()
                .object_fit(ResizeMode::Cover),
        )
        // The hinge and the top light are drawn over the art, not part of
        // it: at every size they sit on the same millimetres of the book.
        .child(
            view()
                .absolute()
                .inset_0()
                .bg_linear_to_br()
                .gradient_from(rgba(0xffffff14))
                .gradient_to(rgba(0x00000016)),
        )
        .child(
            view()
                .absolute()
                .top(px(0.0))
                .bottom(px(0.0))
                .left(px(0.0))
                .w(px(2.0))
                .bg_linear_to_b()
                .gradient_from(rgba(0xffffff55))
                .gradient_to(rgba(0x00000033)),
        )
        .child(
            view()
                .absolute()
                .top(px(0.0))
                .bottom(px(0.0))
                .right(px(0.0))
                .w(px(3.0))
                .bg_linear_to_r()
                .gradient_from(rgba(0xece8df00))
                .gradient_to(rgba(0xd8d3c8cc)),
        )
        .child(
            view()
                .absolute()
                .inset(px(1.0))
                .border_1()
                .border_color(rgba(0xffffff33)),
        )
}

/// A book with no cover: one of the six bindings, a title and the small
/// marks of an edition.
fn cloth_cover(book: &Book, width: f32) -> View {
    let style = binding(book.series.as_deref().unwrap_or(&book.title));
    let background = style.background();
    let ink = style.ink();
    let title_size = (width / 8.4).clamp(8.0, 28.0);
    let detail = width >= 150.0;
    let compact = width < 80.0;

    if compact {
        return view()
            .relative()
            .w_full()
            .h_full()
            .overflow_hidden()
            .bg(background)
            .p(px(3.0))
            .flex_col()
            .child(
                text(book.title.clone())
                    .font_family(display_family())
                    .number_of_lines(2)
                    .text_size(px(type_size::MICRO))
                    .line_height(px(7.5))
                    .text_color(ink),
            );
    }

    let mut face = view()
        .relative()
        .w_full()
        .h_full()
        .overflow_hidden()
        .bg(background)
        .p(px(if detail { 17.0 } else { 12.0 }))
        .flex_col()
        .child(
            view()
                .absolute()
                .inset(px(if detail { 9.0 } else { 7.0 }))
                .border_1()
                .border_color(ink)
                .opacity(0.22),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    text("KANSO")
                        .font_family(mono_family())
                        .text_size(px(if detail { 6.5 } else { 5.5 }))
                        .letter_spacing(px(1.4))
                        .text_color(ink)
                        .opacity(0.62),
                )
                .child(
                    text(match book.format {
                        BookFormat::Text => "TXT",
                        BookFormat::Epub => "EPUB",
                        BookFormat::Cbz => "CBZ",
                        BookFormat::Cb7 => "CB7",
                        BookFormat::Cbr => "CBR",
                        BookFormat::Pdf => "PDF",
                        BookFormat::Folder => "DIR",
                        BookFormat::Web => "WEB",
                    })
                    .font_family(mono_family())
                    .text_size(px(if detail { 6.5 } else { 5.5 }))
                    .letter_spacing(px(1.1))
                    .text_color(ink)
                    .opacity(0.5),
                ),
        )
        .child(view().flex_1())
        .child({
            view()
                .w(px(if detail { 42.0 } else { 26.0 }))
                .h(px(1.0))
                .mb(px(if detail { 15.0 } else { 9.0 }))
                .bg(ink)
                .opacity(0.55)
                .into_element()
        })
        .child(
            text(book.title.clone())
                .font_family(display_family())
                .number_of_lines(if detail { 4 } else { 3 })
                .text_size(px(title_size))
                .line_height(px(title_size * 1.22))
                .font_weight(FontWeight::SEMIBOLD)
                .letter_spacing(px(-0.4))
                .text_color(ink),
        );

    if detail {
        if let Some(author) = book.author.clone() {
            face = face.child(
                text(author)
                    .number_of_lines(1)
                    .pt(px(10.0))
                    .text_size(px(type_size::CAPTION))
                    .letter_spacing(px(0.2))
                    .text_color(ink)
                    .opacity(0.62),
            );
        }
        face = face
            .child(view().flex_1())
            .child(view().h(px(1.0)).w(px(26.0)).bg(ink).opacity(0.35))
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .pt(px(space::SM))
                    .child(
                        text(r#"THE QUIET ARCHIVE"#)
                            .font_family(mono_family())
                            .text_size(px(type_size::MICRO))
                            .letter_spacing(px(1.2))
                            .text_color(ink)
                            .opacity(0.46),
                    )
                    .child(
                        text(match book.source {
                            BookSource::Remote { .. } => "ONLINE",
                            BookSource::Local { .. } => "LOCAL",
                        })
                        .font_family(mono_family())
                        .text_size(px(type_size::MICRO))
                        .letter_spacing(px(1.0))
                        .text_color(ink)
                        .opacity(0.46),
                    ),
            )
            .child(
                view()
                    .absolute()
                    .right(px(12.0))
                    .bottom(px(12.0))
                    .w(px(12.0))
                    .h(px(12.0))
                    .border_r_1()
                    .border_b_1()
                    .border_color(ink)
                    .opacity(0.28),
            );
    } else {
        face = face
            .child(view().flex_1())
            .child(view().h(px(1.0)).w(px(18.0)).bg(ink).opacity(0.38));
    }
    face
}
