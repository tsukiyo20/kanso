//! The app's modal surfaces. `nsh/base`'s `dialog` owns the layer, the
//! focus trap, Escape and the screen-reader dialog role; this module owns
//! the paper card and the scrim.

use nsh_base::dialog;
use std::rc::Rc;

use nsh_core::prelude::*;

use crate::ui::tokens::{dialog_shadow, motion, palette, radius, scrim};

/// A centered modal with a scrim and a fixed card size.
///
/// The content keeps its own scroll and footer. `on_cancel` runs for
/// Escape, the back button, or a press on the scrim; the caller closes its
/// own signal.
pub fn modal(
    label: impl IntoReactive<SharedString>,
    width: f32,
    height: f32,
    on_cancel: impl Fn() + 'static,
    content: impl IntoElement,
) -> impl IntoElement {
    modal_with_overlay(label, width, height, on_cancel, content, view())
}

/// [`modal`] with one more layer inside the modal's native window layer,
/// above the card. The shelf's cover flight uses it: a root-level view cannot
/// paint over a dialog, which has its own window layer.
pub fn modal_with_overlay(
    label: impl IntoReactive<SharedString>,
    width: f32,
    height: f32,
    on_cancel: impl Fn() + 'static,
    content: impl IntoElement,
    overlay: impl IntoElement,
) -> impl IntoElement {
    let palette = palette();
    let cancel: Rc<dyn Fn()> = Rc::new(on_cancel);
    let backdrop_close = {
        let cancel = cancel.clone();
        move || cancel()
    };
    let dialog_close = move || cancel();
    let backdrop = view()
        .absolute()
        .inset_0()
        .bg(scrim())
        .on_press(backdrop_close)
        .transition_opacity()
        .duration(motion::BASE);
    let card = view()
        .w(px(width))
        .h(px(height))
        .flex_none()
        .flex_col()
        .rounded(px(radius::DIALOG))
        .overflow_hidden()
        .bg(palette.card)
        .border_1()
        .border_color(palette.line)
        .shadow(dialog_shadow())
        .child(content);
    let layer = view()
        .absolute()
        .inset_0()
        .items_center()
        .justify_center()
        .pointer_events(PointerEvents::BoxNone)
        .child(card);
    dialog()
        .label(label)
        .animation(ModalAnimation::Fade)
        .on_cancel(dialog_close)
        .child(
            view()
                .w_full()
                .h_full()
                .child(backdrop)
                .child(layer)
                .child(overlay),
        )
}
