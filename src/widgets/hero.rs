//! The shelf's cover flight into the book-detail sheet.
//!
//! NSH has no shared-element API. The library measures the selected cover,
//! the sheet measures its own cover, and this window-level layer carries one
//! cover between the two rectangles on the UI thread while the sheet mounts
//! underneath. It draws nothing once the flight is over.

use nsh_core::prelude::*;

use crate::state::AppState;
use crate::theme::cover_tint;
use crate::ui::tokens::{cover_shadow, palette, radius};
use crate::widgets::cover::book_face;

/// The window-level cover in flight, or nothing.
pub fn flight(state: AppState) -> AnyElement {
    let Some(hero) = state.hero() else {
        return view().into_element();
    };
    let Some((target_x, target_y, target_w, target_h)) = hero.target else {
        return view().into_element();
    };
    let (source_x, source_y, source_w, source_h) = hero.source;
    if source_w <= 0.0 || source_h <= 0.0 || target_w <= 0.0 || target_h <= 0.0 {
        return view().into_element();
    }
    let progress = animated_value(0.0);
    progress.timing(1.0, 340.0, Easing::Curve(Curve::Cubic, EaseMode::Out));
    let x = progress.interpolate(&[0.0, 1.0], &[0.0, target_x - source_x]);
    let y = progress.interpolate(&[0.0, 1.0], &[0.0, target_y - source_y]);
    let scale = progress.interpolate(&[0.0, 1.0], &[1.0, target_w / source_w]);
    let title = hero.book.title.clone();
    view()
        .absolute()
        .left(px(source_x))
        .top(px(source_y))
        .w(px(source_w))
        .h(px(source_h))
        .z_index(20_000)
        .pointer_events(PointerEvents::None)
        .accessibility_elements_hidden(true)
        .bind_translate_x(&x)
        .bind_translate_y(&y)
        .bind_scale(&scale)
        .child(
            view()
                .w_full()
                .h_full()
                .rounded(px(radius::SM))
                .overflow_hidden()
                .border_1()
                .border_color(palette().ink)
                .shadow(cover_shadow())
                .child(book_face(hero.book, cover_tint(&title), source_w)),
        )
        .into_element()
}
