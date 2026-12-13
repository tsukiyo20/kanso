//! Apple modal sheets and dialogs. `nsh/base`'s `dialog` owns the layer, focus
//! trap, Escape and dialog role; this module applies the `modal` thick-vibrancy
//! surface (`16 px` corners, `xl` elevation, specular rim) and `40%` scrim.

use std::rc::Rc;

use nsh_base::dialog;
use nsh_core::prelude::*;

use crate::ui::surface;
use crate::ui::tokens::{motion, scrim};

/// A centered Apple modal sheet with a scrim and fixed card size.
pub fn modal(
    label: impl IntoReactive<SharedString>,
    width: f32,
    height: f32,
    on_cancel: impl Fn() + 'static,
    content: impl IntoElement,
) -> impl IntoElement {
    modal_with_overlay(label, width, height, on_cancel, content, view())
}

/// [`modal`] with one extra layer inside the modal's native window layer above
/// the card (used by the shelf's isometric cover unfold flight).
pub fn modal_with_overlay(
    label: impl IntoReactive<SharedString>,
    width: f32,
    height: f32,
    on_cancel: impl Fn() + 'static,
    content: impl IntoElement,
    overlay: impl IntoElement,
) -> impl IntoElement {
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
    let width = width.min((window().width.0 - 24.).max(1.));
    let height = height.min((window().height.0 - 64.).max(1.));
    let card = surface::modal(
        view()
            .w(px(width))
            .h(px(height))
            .flex_none()
            .flex_col()
            .child(content),
    );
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
