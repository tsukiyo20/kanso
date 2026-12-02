//! The comic stage: a page or a spread fitted to the window, zoomed and
//! panned, or a strip the reader scrolls through.
//!
//! Pages are decoded on a background thread; the stage shows a page when it
//! arrives and the reader's place is a page index, so a chapter can be left
//! and reopened without losing it.

use nsh_core::element::ImageSrc;
use nsh_core::prelude::*;
use sukima_formats::ChapterBody;

use crate::comic::{
    ComicMode, Direction, Page, STAGE_MARGIN, STRIP_GAP, clamp_pan, fitted, strip_layout,
    strip_width,
};
use crate::state::AppState;
use crate::theme::{clear, palette};
use crate::widgets::controls::ghost_button;

/// The gutter between the two pages of a spread.
const GUTTER: f32 = 8.0;

/// The comic stage, filling what the reader leaves.
pub fn stage(state: AppState) -> View {
    let measured = state.clone();
    let shown = state.clone();
    let folio_state = state;
    view()
        .flex_1()
        .w_full()
        .h_full()
        .relative()
        .overflow_hidden()
        .bg(palette().shelf)
        .on_layout(move |bounds: &Bounds<Points>| {
            measured.set_comic_viewport((bounds.size.width.0, bounds.size.height.0));
        })
        .child(dynamic(move || {
            if shown.comic.get().mode == ComicMode::Strip {
                strip_view(shown.clone())
            } else {
                page_view(shown.clone())
            }
        }))
        .child(dynamic(move || folio(folio_state.clone())))
}

/// One page or a spread, fitted and zoomed.
fn page_view(state: AppState) -> View {
    let comic = state.comic.get();
    let viewport = state.comic_viewport();
    let Some(pages_view) = state.comic_view.get() else {
        return loading(&state, comic.page);
    };
    let available = (
        (viewport.0 - 2.0 * STAGE_MARGIN).max(80.0),
        (viewport.1 - 2.0 * STAGE_MARGIN).max(80.0),
    );
    let count = pages_view.pages().len();
    let gutter = if count > 1 { GUTTER } else { 0.0 };
    let each = if count > 1 {
        ((available.0 - gutter) / 2.0, available.1)
    } else {
        available
    };

    let mut pages: Vec<&Page> = pages_view.pages().iter().collect();
    if comic.direction == Direction::Rtl {
        pages.reverse();
    }
    let zoom = comic.zoom;
    let sizes: Vec<(f32, f32)> = pages
        .iter()
        .map(|page| fitted((page.width, page.height), each))
        .collect();
    let content_width =
        sizes.iter().map(|size| size.0).sum::<f32>() + gutter * (count.saturating_sub(1)) as f32;
    let content_height = sizes.iter().map(|size| size.1).fold(0.0, f32::max);
    let pan = clamp_pan(zoom, (content_width, content_height), available, comic.pan);

    let mut row = view()
        .flex_row()
        .items_center()
        .gap(px(gutter * zoom))
        .translate_x(px(pan.0))
        .translate_y(px(pan.1));
    for (page, size) in pages.iter().zip(&sizes) {
        row = row.child(
            view()
                .w(px(size.0 * zoom))
                .h(px(size.1 * zoom))
                .rounded(px(2.0))
                .overflow_hidden()
                .shadow_lg()
                .child(
                    image(ImageSrc::rgba(page.width, page.height, page.pixels.clone()))
                        .w_full()
                        .h_full()
                        .object_fit(ResizeMode::Stretch),
                ),
        );
    }

    let down = state.clone();
    let moving = state.clone();
    let ending = state.clone();
    let pinching = state.clone();
    let double = state;
    view()
        .w_full()
        .h_full()
        .items_center()
        .justify_center()
        .overflow_hidden()
        .on_press_down(move |event: &PressEvent| {
            down.begin_comic_drag((event.position.x.0, event.position.y.0));
        })
        .on_mouse_move(move |event: &MouseEvent| {
            if event.pressed_button.is_some() {
                moving.drag_comic((event.position.x.0, event.position.y.0));
            }
        })
        .on_press_up(move |_: &PressEvent| ending.end_comic_drag())
        .on_pinch(move |event: &PinchEvent| pinching.zoom_comic(1.0 + event.delta.0))
        .on_press(move |event: &PressEvent| {
            if event.clicks == 2 {
                let zoom = double.comic.get_untracked().zoom;
                double.set_comic_zoom(if zoom > 1.0 { 1.0 } else { 2.0 });
            }
        })
        .child(row)
}

/// A page that is being decoded.
fn loading(state: &AppState, page: usize) -> View {
    let palette = palette();
    let total = comic_total(state);
    let notice = state.notice.get();
    let status = notice.map_or_else(
        || (t!("comic.decoding").to_string(), palette.faint),
        |notice| (notice.to_string(), palette.accent),
    );
    view()
        .w_full()
        .h_full()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .child(
            text(t!("comic.page_of", page = page + 1, total = total))
                .text_size(px(13.0))
                .text_color(palette.muted),
        )
        .child(text(status.0).text_size(px(11.0)).text_color(status.1))
}

/// How many pages the open comic chapter has.
fn comic_total(state: &AppState) -> usize {
    state
        .opened
        .get_untracked()
        .and_then(|opened| {
            opened
                .current()
                .and_then(|chapter| match chapter.body.as_ref() {
                    Some(ChapterBody::Images(pages)) => Some(pages.len()),
                    _ => None,
                })
        })
        .unwrap_or(0)
}

/// The strip: every page, one under the next, decoded as it comes into view.
fn strip_view(state: AppState) -> View {
    let Some(sizes) = state.strip_sizes.get() else {
        return measuring();
    };
    let viewport = state.comic_viewport();
    let width = strip_width(viewport.0);
    let layout = strip_layout(sizes.as_slice(), width, STRIP_GAP);

    let mut column = view()
        .flex_col()
        .items_center()
        .w_full()
        .py(px(STAGE_MARGIN));
    for index in 0..sizes.len() {
        if index > 0 {
            column = column.child(view().w_full().h(px(STRIP_GAP)));
        }
        column = column.child(strip_cell(
            state.clone(),
            index,
            width,
            layout.heights[index],
        ));
    }

    let scroll_ref = state.strip_scroll;
    let jumped = state.clone();
    let at = state.strip_position(width);
    let scrolled = state.clone();
    view().flex_1().w_full().flex_col().child(
        scroll()
            .flex_1()
            .w_full()
            .element_ref(&scroll_ref)
            .on_layout(move |_: &Bounds<Points>| {
                if jumped.strip_needs_jump() {
                    jumped.strip_jumped();
                    scroll_ref.scroll_to(
                        Point {
                            x: Points::ZERO,
                            y: Points(at),
                        },
                        false,
                    );
                }
            })
            .on_scroll(move |event: &ScrollEvent| {
                scrolled.strip_scrolled(event.offset.y.0, (width, event.size.height.0));
            })
            .child(column),
    )
}

/// One page of the strip: its picture once decoded, a numbered placeholder
/// until then.
fn strip_cell(state: AppState, index: usize, width: f32, height: f32) -> View {
    let inner = state;
    view()
        .w(px(width))
        .h(px(height))
        .overflow_hidden()
        .rounded(px(2.0))
        .child(dynamic(move || {
            let _decoded = inner.comic_epoch.get();
            let pages = inner.strip_pages();
            let mut cell = view().w_full().h_full();
            match pages.get(&index) {
                Some(page) => {
                    cell = cell.child(
                        image(ImageSrc::rgba(page.width, page.height, page.pixels.clone()))
                            .w_full()
                            .h_full()
                            .object_fit(ResizeMode::Stretch),
                    );
                }
                None => {
                    let palette = palette();
                    cell = cell.bg(palette.card).items_center().justify_center().child(
                        text(format!("{}", index + 1))
                            .text_size(px(13.0))
                            .text_color(palette.faint),
                    );
                }
            }
            cell
        }))
}

/// The strip before its page sizes are in.
fn measuring() -> View {
    view()
        .w_full()
        .h_full()
        .items_center()
        .justify_center()
        .child(
            text(move || t!("comic.measuring"))
                .text_size(px(12.0))
                .text_color(palette().faint),
        )
}

/// The page number in the corner "2 / 6", or "2–3 / 6" for a spread.
fn folio(state: AppState) -> View {
    if !state.current_is_comic() {
        return view();
    }
    let comic = state.comic.get_untracked();
    if comic.mode == ComicMode::Strip {
        return view();
    }
    let total = state
        .comic_view
        .get()
        .map_or_else(|| comic_total(&state), |view| view.total());
    if total == 0 {
        return view();
    }
    let first = comic.page + 1;
    let label = if comic.mode == ComicMode::Spread && comic.page + 1 < total {
        format!("{first}–{} / {total}", first + 1)
    } else {
        format!("{first} / {total}")
    };
    view()
        .absolute()
        .bottom(px(10.0))
        .right(px(14.0))
        .px(px(7.0))
        .py(px(3.0))
        .rounded(px(4.0))
        .bg(rgb(0x000000))
        .opacity(0.38)
        .child(text(label).text_size(px(11.0)).text_color(rgb(0xf7f2e7)))
}

/// The comic's controls, for the reader's foot: modes, direction and zoom.
pub fn controls(state: AppState) -> View {
    let palette = palette();
    let comic = state.comic.get();
    let mut row = view().flex_row().items_center().gap(px(5.0));
    for mode in ComicMode::ALL {
        let active = comic.mode == mode;
        let pick = state.clone();
        row = row.child(chip(mode_name(mode), active, move || {
            pick.set_comic_mode(mode)
        }));
    }
    let flipping = state.clone();
    let rtl = comic.direction == Direction::Rtl;
    let direction: SharedString = if rtl {
        t!("comic.rtl").into()
    } else {
        t!("comic.ltr").into()
    };
    row = row.child(chip(direction, false, move || {
        flipping.flip_comic_direction()
    }));
    if comic.mode != ComicMode::Strip {
        let out = state.clone();
        let input = state.clone();
        let shown = state;
        row = row
            .child(ghost_button("−", move || out.zoom_comic(0.8)))
            .child(
                text(move || format!("{:.0}%", shown.comic.get().zoom * 100.0))
                    .text_size(px(11.0))
                    .text_color(palette.faint),
            )
            .child(ghost_button("+", move || input.zoom_comic(1.25)));
    }
    row
}

/// The mode's name in the language the app speaks.
fn mode_name(mode: ComicMode) -> SharedString {
    match mode {
        ComicMode::Single => t!("comic.single").into(),
        ComicMode::Spread => t!("comic.spread").into(),
        ComicMode::Strip => t!("comic.strip").into(),
    }
}

/// A small mode or direction button.
fn chip(
    label: impl IntoReactive<SharedString> + 'static,
    active: bool,
    on_press: impl Fn() + 'static,
) -> View {
    let palette = palette();
    view()
        .px(px(8.0))
        .py(px(3.0))
        .rounded(px(999.0))
        .border_1()
        .border_color(if active { palette.accent } else { palette.line })
        .bg(if active { palette.accent } else { clear() })
        .transition_colors()
        .hover(move |style| {
            if active {
                style.opacity(0.9)
            } else {
                style.border_color(palette.accent)
            }
        })
        .on_press(on_press)
        .child(text(label).text_size(px(11.0)).text_color(if active {
            palette.on_accent
        } else {
            palette.muted
        }))
}
