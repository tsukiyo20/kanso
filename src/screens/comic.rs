//! The comic stage: a page or a spread fitted to the window, zoomed and
//! panned, or a strip the reader scrolls through.
//!
//! Pages are decoded on a background thread; the stage shows a page when it
//! arrives and the reader's place is a page index, so a chapter can be left
//! and reopened without losing it.

use kanso_formats::ChapterBody;
use nsh_core::element::ImageSrc;
use nsh_core::prelude::*;

use crate::comic::{
    ComicMode, Direction, Page, STAGE_MARGIN, STRIP_GAP, clamp_pan, fitted, ordered_panels,
    strip_layout, strip_width, view_margins,
};
use crate::state::AppState;
use crate::ui::button;
use crate::ui::icon::{Glyph, icon};
use crate::ui::surface;
use crate::ui::tokens::{accent_tint, mono_family, palette, radius, type_size};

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
        .bg(if dark() {
            palette().paper
        } else {
            palette().shelf
        })
        .on_layout(move |bounds: &Bounds<Points>| {
            measured.set_comic_viewport((bounds.size.width.0, bounds.size.height.0));
        })
        .child(dynamic(move || {
            if shown.comic().mode == ComicMode::Strip {
                strip_view(shown.clone())
            } else {
                page_view(shown.clone())
            }
        }))
        .child(dynamic(move || folio(folio_state.clone())))
}

/// One page or a spread, fitted and zoomed.
fn page_view(state: AppState) -> View {
    let comic = state.comic();
    let viewport = state.comic_viewport();
    let Some(pages_view) = state.comic_view() else {
        return loading(&state, comic.page);
    };
    let available = (
        (viewport.0 - 2.0 * STAGE_MARGIN).max(80.0),
        (viewport.1 - 2.0 * STAGE_MARGIN).max(80.0),
    );
    let count = pages_view.pages().len();
    let linked = count == 2
        && state
            .strip_sizes()
            .is_some_and(|sizes| sizes.is_linked(pages_view.pages()[0].index));
    let gutter = if count > 1 && !linked { GUTTER } else { 0.0 };
    let each = if count > 1 {
        ((available.0 - gutter) / 2.0, available.1)
    } else {
        available
    };

    let mut pages: Vec<(usize, &Page)> = pages_view
        .pages()
        .iter()
        .map(|page| (page.index, page))
        .collect();
    if comic.direction == Direction::Rtl {
        pages.reverse();
    }
    let zoom = comic.zoom;
    let page_refs: Vec<&Page> = pages.iter().map(|(_, page)| *page).collect();
    let trims = view_margins(&page_refs, comic.crop, linked);
    let guided_panel = (comic.guided && count == 1)
        .then(|| {
            let page = pages[0].1;
            let ordered = ordered_panels(&page.panels, comic.direction);
            if ordered.len() <= 1 {
                return None;
            }
            let idx = comic.panel.min(ordered.len() - 1);
            let rect = ordered[idx];
            let x = (rect.x * page.width as f32).round() as u32;
            let y = (rect.y * page.height as f32).round() as u32;
            let w = (rect.w * page.width as f32).round().max(1.0) as u32;
            let h = (rect.h * page.height as f32).round().max(1.0) as u32;
            Some((
                x,
                y,
                w.min(page.width.saturating_sub(x)).max(1),
                h.min(page.height.saturating_sub(y)).max(1),
            ))
        })
        .flatten();
    let sizes: Vec<(f32, f32)> = pages
        .iter()
        .zip(&trims)
        .map(|((_, page), margins)| {
            let (_, _, w, h) = guided_panel.unwrap_or_else(|| page.bounds_with(*margins));
            fitted((w, h), each)
        })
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
    for (((page_index, page), size), margins) in pages.iter().zip(&sizes).zip(&trims) {
        let idx = *page_index;
        let long_press = state.clone();
        let bm_state = state.clone();
        let bubble_state = state.clone();
        let page_w = size.0 * zoom;
        let page_h = size.1 * zoom;
        let (x, y, w, h) = guided_panel.unwrap_or_else(|| page.bounds_with(*margins));
        let sx = page_w / w as f32;
        let sy = page_h / h as f32;
        let full_w = sx * page.width as f32;
        let full_h = sy * page.height as f32;
        row = row.child(
            view()
                .w(px(page_w))
                .h(px(page_h))
                .relative()
                .rounded(px(if linked { 0.0 } else { radius::SM }))
                .overflow_hidden()
                .shadow_lg()
                .on_long_press(move || long_press.open_comic_page_menu(idx))
                .child(
                    view()
                        .absolute()
                        .left(px(-(x as f32) * sx))
                        .top(px(-(y as f32) * sy))
                        .w(px(full_w))
                        .h(px(full_h))
                        .child(
                            image(ImageSrc::rgba(page.width, page.height, page.pixels.clone()))
                                .w_full()
                                .h_full()
                                .object_fit(ResizeMode::Stretch),
                        )
                        .child(dynamic(move || {
                            bubble_layer(&bubble_state, idx, full_w, full_h)
                        })),
                )
                .child(dynamic(move || {
                    if !bm_state.is_comic_page_bookmarked(idx) {
                        return view();
                    }
                    view()
                        .absolute()
                        .top(px(10.0))
                        .right(px(10.0))
                        .w(px(24.0))
                        .h(px(24.0))
                        .rounded(px(6.0))
                        .bg(accent_tint())
                        .items_center()
                        .justify_center()
                        .pointer_events(PointerEvents::None)
                        .child(icon(Glyph::Bookmark, 13.0, palette().accent))
                })),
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
                let zoom = double.comic_untracked().zoom;
                double.set_comic_zoom(if zoom > 1.0 { 1.0 } else { 2.0 });
            }
        })
        .child(row)
}

/// A page that is being decoded.
fn loading(state: &AppState, page: usize) -> View {
    let palette = palette();
    let total = comic_total(state);
    let notice = state.notice();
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
                .text_size(px(type_size::CONTROL))
                .text_color(palette.muted),
        )
        .child(
            text(status.0)
                .text_size(px(type_size::LABEL))
                .text_color(status.1),
        )
}

/// How many pages the open comic chapter has.
fn comic_total(state: &AppState) -> usize {
    state
        .opened_untracked()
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
    let Some(sizes) = state.strip_sizes() else {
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
    for (index, &height) in layout.heights.iter().enumerate() {
        if index > 0 {
            column = column.child(view().w_full().h(px(STRIP_GAP)));
        }
        column = column.child(strip_cell(state.clone(), index, width, height));
    }

    let scroll_ref = state.strip_scroll();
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
    let inner = state.clone();
    let long_press = state.clone();
    let bubble_state = state.clone();
    let bm_state = state;
    view()
        .w(px(width))
        .h(px(height))
        .relative()
        .overflow_hidden()
        .rounded(px(radius::SM))
        .on_long_press(move || long_press.open_comic_page_menu(index))
        .child(dynamic(move || {
            let _decoded = inner.comic_epoch();
            let crop = inner.comic().crop;
            let bubble_inner = bubble_state.clone();
            let mut cell = view().w_full().h_full().relative();
            match inner.strip_page(index) {
                Some(page) => {
                    let (x, y, w, h) = page.bounds(crop);
                    let sx = width / w as f32;
                    let sy = height / h as f32;
                    let full_w = sx * page.width as f32;
                    let full_h = sy * page.height as f32;
                    cell = cell.child(
                        view()
                            .absolute()
                            .left(px(-(x as f32) * sx))
                            .top(px(-(y as f32) * sy))
                            .w(px(full_w))
                            .h(px(full_h))
                            .child(
                                image(ImageSrc::rgba(page.width, page.height, page.pixels.clone()))
                                    .w_full()
                                    .h_full()
                                    .object_fit(ResizeMode::Stretch),
                            )
                            .child(dynamic(move || {
                                bubble_layer(&bubble_inner, index, full_w, full_h)
                            })),
                    );
                }
                None => {
                    let palette = palette();
                    cell = cell
                        .bg(palette.card)
                        .items_center()
                        .justify_center()
                        .child(
                            text(format!("{}", index + 1))
                                .text_size(px(type_size::CONTROL))
                                .text_color(palette.faint),
                        )
                        .child(dynamic(move || {
                            bubble_layer(&bubble_inner, index, width, height)
                        }));
                }
            }
            cell
        }))
        .child(dynamic(move || {
            if !bm_state.is_comic_page_bookmarked(index) {
                return view();
            }
            view()
                .absolute()
                .top(px(10.0))
                .right(px(10.0))
                .w(px(24.0))
                .h(px(24.0))
                .rounded(px(6.0))
                .bg(accent_tint())
                .items_center()
                .justify_center()
                .pointer_events(PointerEvents::None)
                .child(icon(Glyph::Bookmark, 13.0, palette().accent))
        }))
}

/// Renders non-destructive translated speech bubbles over a comic page.
fn bubble_layer(state: &AppState, page_index: usize, width: f32, height: f32) -> View {
    if state.comic_peek_original() {
        return view();
    }
    let bubbles = state.comic_bubbles_for(page_index);
    if bubbles.is_empty() {
        return view();
    }
    let palette = palette();
    let mut layer = view()
        .absolute()
        .inset_0()
        .pointer_events(PointerEvents::BoxNone);
    for (index, bubble) in bubbles.into_iter().enumerate() {
        let edit = state.clone();
        let bx = (bubble.x * width).clamp(4.0, (width - 36.0).max(4.0));
        let by = (bubble.y * height).clamp(4.0, (height - 24.0).max(4.0));
        let bw = (bubble.w * width).clamp(56.0, (width - bx - 4.0).max(56.0));
        let bh = (bubble.h * height).clamp(24.0, (height - by - 4.0).max(24.0));
        let font_size = (bw * 0.11).clamp(10.5, 14.5);
        layer = layer.child(
            view()
                .absolute()
                .on_press(move || edit.edit_bubble(Some((page_index, index))))
                .left(px(bx))
                .top(px(by))
                .w(px(bw))
                .min_h(px(bh))
                .px(px(6.0))
                .py(px(4.0))
                .rounded(px(radius::SM))
                .bg(palette.card)
                .border_1()
                .border_color(palette.line)
                .items_center()
                .justify_center()
                .shadow_sm()
                .child(
                    text(bubble.translated)
                        .text_size(px(font_size))
                        .line_height(px(font_size * 1.25))
                        .text_color(palette.ink),
                ),
        );
    }
    layer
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
                .text_size(px(type_size::BODY))
                .text_color(palette().faint),
        )
}

/// The page number in the corner "2 / 6", or "2–3 / 6" for a spread.
fn folio(state: AppState) -> View {
    if !state.current_is_comic() {
        return view();
    }
    let comic = state.comic();
    if comic.mode == ComicMode::Strip {
        return view();
    }
    let total = state
        .comic_view()
        .map_or_else(|| comic_total(&state), |view| view.total());
    if total == 0 {
        return view();
    }
    let first = comic.page + 1;
    let label = if comic.mode == ComicMode::Spread
        && state.comic_view().is_some_and(|v| v.pages().len() == 2)
    {
        format!("{first}–{} / {total}", first + 1)
    } else if comic.guided
        && comic.mode == ComicMode::Single
        && let Some(panel_total) = state
            .comic_view()
            .and_then(|v| v.pages().first().map(|p| p.panels.len()))
            .filter(|&n| n > 1)
    {
        let p = comic.panel.min(panel_total - 1) + 1;
        format!("{first} / {total} · {p}/{panel_total}")
    } else {
        format!("{first} / {total}")
    };
    let palette = palette();
    let badge = surface::glass_pill(
        view().px(px(10.0)).py(px(4.0)).child(
            text(label)
                .font_family(mono_family())
                .text_size(px(type_size::CAPTION))
                .font_weight(FontWeight::MEDIUM)
                .text_color(palette.ink),
        ),
    );
    view()
        .absolute()
        .bottom(px(12.0))
        .right(px(16.0))
        .child(badge)
}

/// The comic's controls, for the reader's foot: modes, direction and zoom.
pub fn controls(state: AppState) -> View {
    let palette = palette();
    let comic = state.comic();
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
    let ink = state.clone();
    row = row.child(chip(t!("comic.ink").to_string(), comic.ink, move || {
        ink.toggle_ink()
    }));
    let crop = state.clone();
    row = row.child(chip(t!("comic.crop").to_string(), comic.crop, move || {
        crop.toggle_crop()
    }));
    if comic.mode == ComicMode::Single {
        let guided = state.clone();
        row = row.child(chip(
            t!("comic.panels").to_string(),
            comic.guided,
            move || guided.toggle_comic_guided(),
        ));
    }
    if comic.mode == ComicMode::Spread {
        let cover = state.clone();
        row = row.child(chip(
            t!("comic.cover").to_string(),
            comic.cover,
            move || cover.toggle_comic_cover(),
        ));
    }
    if comic.mode != ComicMode::Strip {
        let out = state.clone();
        let input = state.clone();
        let shown = state;
        row = row
            .child(button::ghost("−".to_string(), move || {
                out.zoom_comic(0.8)
            }))
            .child(
                text(move || format!("{:.0}%", shown.comic().zoom * 100.0))
                    .text_size(px(type_size::LABEL))
                    .text_color(palette.faint),
            )
            .child(button::ghost("+".to_string(), move || {
                input.zoom_comic(1.25)
            }));
    }
    let width = window().width.0;
    if width < 980. {
        let reserve = if width < 620. { 80. } else { 320. };
        return view()
            .w(px((width - reserve).max(160.)))
            .h(px(36.))
            .child(scroll().horizontal().w_full().child(row));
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
    label: impl Into<SharedString>,
    active: bool,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    button::chip(label, active, on_press)
}

/// Corrections are saved to the translation cache only.
pub fn correction(state: AppState) -> AnyElement {
    let Some(bubble) = state.editing_bubble() else {
        return view().into_element();
    };
    let cancel = state.clone();
    let close = state.clone();
    let p = palette();
    let original = bubble.original.clone();
    let draft = signal(bubble);
    let mut tools = view().w_full().flex_row().justify_between();
    for (label, x, y, w, h) in [
        ("←", -1., 0., 0., 0.),
        ("→", 1., 0., 0., 0.),
        ("↑", 0., -1., 0., 0.),
        ("↓", 0., 1., 0., 0.),
        ("−", 0., 0., -1., -1.),
        ("+", 0., 0., 1., 1.),
    ] {
        tools = tools.child(button::ghost(label, move || {
            draft.update(|b| b.adjust(x * 0.01, y * 0.01, w * 0.01, h * 0.01))
        }));
    }
    let content = view()
        .w_full()
        .flex_col()
        .p(px(18.))
        .gap(px(12.))
        .child(
            text(t!("comic.correct").to_string())
                .text_color(p.ink)
                .font_weight(FontWeight::SEMIBOLD),
        )
        .child(text(original).number_of_lines(3).text_color(p.muted))
        .child(
            nsh_core::element::input()
                .w_full()
                .p(px(8.))
                .bg(p.well)
                .text_color(p.ink)
                .value(move || draft.get().translated)
                .on_change(move |v: &str| draft.update(|b| b.translated = v.to_owned())),
        )
        .child(
            text(move || {
                let b = draft.get();
                format!(
                    "X {:.0}%   Y {:.0}%   ·   {:.0}% × {:.0}%",
                    100. * b.x,
                    100. * b.y,
                    100. * b.w,
                    100. * b.h
                )
            })
            .text_color(p.muted),
        )
        .child(tools)
        .child(
            view()
                .flex_row()
                .justify_end()
                .gap(px(8.))
                .child(button::ghost(t!("reader.cancel").to_string(), move || {
                    cancel.edit_bubble(None)
                }))
                .child(button::primary(
                    t!("comic.save").to_string(),
                    None,
                    move || state.commit_bubble(draft.get_untracked()),
                )),
        );
    crate::ui::dialog::modal(
        t!("comic.correct").to_string(),
        390.,
        314.,
        move || close.edit_bubble(None),
        content,
    )
    .into_element()
}
