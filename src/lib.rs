//! Kanso: a quiet reader for novels and comics, written in Rust with NSH.
//!
//! The app is its Rust crate: there is no TypeScript entry and no JavaScript
//! runtime. [`App`] is the root component, mounted by `nsh run` and
//! `nsh package` on every platform, and by `src/main.rs` for `cargo run`.

mod ai;
mod comic;
mod dict;
mod gestures;
mod memory;
mod pagination;
mod preferences;
mod ruby;
mod samples;
mod screens;
mod script;
mod source;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
mod speech;
mod state;
mod theme;
mod ui;
mod updater;
mod vertical;
mod widgets;

use nsh_core::element::desktop::window as app_window;
use nsh_core::prelude::*;

/// The crate's UI set: what a TSX entry may import from `kanso/native`.
///
/// The registry also ships the crate's assets: the book face and its
/// license, which the engine registers before the first frame.
#[native_module("kanso/native")]
fn native(registry: &mut Registry) {
    registry.register::<App>();
    registry.register::<ReaderSurface>();
    registry.assets(assets!());
}

/// The application's root component: the first window's content on the
/// desktops, the app's screen off them.
#[component]
pub fn App() -> impl IntoElement {
    app_window().id("main").content(build_surface())
}

/// Hosts that already own a window can mount the same content directly.
#[component]
pub fn ReaderSurface() -> impl IntoElement {
    build_surface()()
}

fn build_surface() -> impl Fn() -> View {
    let app = state::AppState::new();
    app.bind_keys();
    ui::titlebar::configure();
    let screen = app.clone();
    let library = app.clone();
    let gallery = app.clone();
    let reader = app;
    move || {
        let library_state = library.clone();
        let reader_state = reader.clone();
        view()
            .p_safe_area()
            .flex_1()
            .w_full()
            .h_full()
            .flex_col()
            .relative()
            .bg(move || theme::palette().paper)
            .text_color(move || theme::palette().ink)
            .child(when(
                {
                    let screen = screen.clone();
                    move || screen.screen() == state::Screen::Library
                },
                move || screens::library::library(library_state.clone()),
            ))
            .child(when(
                {
                    let screen = screen.clone();
                    move || screen.screen() == state::Screen::Reader
                },
                move || screens::reader::reader(reader_state.clone()),
            ))
            .child({
                let gallery = gallery.clone();
                dynamic(move || {
                    if gallery.gallery_open() {
                        let close = gallery.clone();
                        ui::gallery::gallery(move || close.close_gallery())
                    } else {
                        view().into_element()
                    }
                })
            })
            .child(ui::titlebar::drag_area())
    }
}
