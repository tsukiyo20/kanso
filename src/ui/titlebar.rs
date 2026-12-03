//! The app-drawn desktop title bar: a transparent drag strip across the top
//! where the window's native controls float. The screens keep their own
//! backgrounds to the window edge and inset their content by
//! [`inset`].

use nsh_core::desktop::TitleBarStyle;
use nsh_core::desktop::{TitleBarOptions, WindowAttributes};
use nsh_core::element::desktop::{current_window, title_bar};
use nsh_core::prelude::*;

/// How much room the system's window controls need at the top.
pub fn inset() -> f32 {
    title_bar().top.0
}

/// The transparent strip a press drags the window by.
pub fn drag_area() -> View {
    view()
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .right(px(0.0))
        .h(px(inset()))
        .z_index(900)
        .window_drag(true)
}

/// Hides the system title bar and asks for an app-drawn one. Called once
/// from the root; `nsh run` and `nsh package` also read `nsh.json`.
pub fn configure() {
    let mut bar = TitleBarOptions::default();
    bar.style = TitleBarStyle::Hidden;
    bar.height = Some(px(inset().max(34.0)));
    let mut attributes = WindowAttributes::default();
    attributes.title_bar = Some(bar);
    current_window().set(attributes);
}
