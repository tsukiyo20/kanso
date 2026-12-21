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
    #[cfg(target_os = "windows")]
    {
        title_bar().top.0.max(32.0)
    }
    #[cfg(not(target_os = "windows"))]
    {
        title_bar().top.0
    }
}

/// The transparent strip a press drags the window by.
///
/// Height and horizontal bounds are reactive so Windows (where `title_bar()`
/// updates after `WM_NCCALCSIZE`) never locks the drag strip at `0px`, and
/// native caption controls (`left` on macOS, `right` on Windows) remain
/// uncovered.
pub fn drag_area() -> View {
    view()
        .absolute()
        .top(px(0.0))
        .left(move || px(title_bar().left.0))
        .right(move || px(title_bar().right.0))
        .h(move || px(inset()))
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
