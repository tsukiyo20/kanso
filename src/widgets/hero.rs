//! The shelf's cover flight into the book-detail sheet.
//!
//! NSH has no shared-element API. The shelf measures the pulled cover's exact
//! isometric origin and dimensions, the sheet measures its flat destination
//! cover, and this window-level layer unfolds the cover from its isometric
//! plane (`skew_y`, `scale_x`) onto the flat sheet rectangle on the UI thread.

use nsh_core::TransformKind;
use nsh_core::prelude::*;

use crate::state::AppState;
use crate::theme::cover_tint;
use crate::ui::tokens::{cover_shadow, palette, radius};
use crate::widgets::cover::book_face;
use crate::widgets::shelf::{COVER_SKEW_DEG, DEPTH_X};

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
    let skew_y = progress.interpolate(&[0.0, 1.0], &[COVER_SKEW_DEG, 0.0]);
    let scale_x = progress.interpolate(&[0.0, 1.0], &[DEPTH_X, target_w / source_w]);
    let scale_y = progress.interpolate(&[0.0, 1.0], &[1.0, target_h / source_h]);
    let title = hero.book.title.clone();
    view()
        .absolute()
        .left(px(source_x))
        .top(px(source_y))
        .w(px(source_w))
        .h(px(source_h))
        .origin_top_left()
        .z_index(20_000)
        .pointer_events(PointerEvents::None)
        .accessibility_elements_hidden(true)
        .bind_translate_x(&x)
        .bind_translate_y(&y)
        .bind_transform(TransformKind::SkewY, &skew_y)
        .bind_transform(TransformKind::ScaleX, &scale_x)
        .bind_transform(TransformKind::ScaleY, &scale_y)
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
