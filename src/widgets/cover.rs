//! Book covers: the file's own art, or a typographic cover when it has none.

use std::path::PathBuf;

use nsh_core::prelude::*;

/// A book's face, filling the box it is given.
///
/// A cover the file carried is drawn as an image and cropped to the box; a
/// book without one gets its stable tint, its first character, and the
/// format's name. The spine strip on the left is drawn either way, so a
/// real cover still reads as a bound book.
pub fn book_cover(
    cover: Option<PathBuf>,
    tint: Rgba,
    initial: String,
    label: Option<&'static str>,
) -> View {
    let art = view().relative().w_full().h_full();
    let art = match cover {
        Some(path) => art.child(
            image(path.to_string_lossy().into_owned())
                .w_full()
                .h_full()
                .object_fit(ResizeMode::Cover),
        ),
        None => {
            let face = view()
                .w_full()
                .h_full()
                .bg(tint)
                .items_center()
                .justify_center()
                .gap(px(8.0))
                .child(
                    text(initial)
                        .text_size(px(46.0))
                        .font_weight(FontWeight::LIGHT)
                        .text_color(rgb(0xfff8ef)),
                );
            match label {
                Some(label) => face.child(
                    text(label)
                        .text_size(px(10.0))
                        .text_color(rgb(0xfff8ef))
                        .opacity(0.72),
                ),
                None => face,
            }
        }
    };
    art.child(
        view()
            .absolute()
            .top(px(0.0))
            .left(px(0.0))
            .bottom(px(0.0))
            .w(px(8.0))
            .bg(rgb(0x000000))
            .opacity(0.18),
    )
    .child(
        view()
            .absolute()
            .top(px(0.0))
            .left(px(8.0))
            .bottom(px(0.0))
            .w(px(1.0))
            .bg(rgb(0xffffff))
            .opacity(0.12),
    )
}
