//! The reader: the open book's chapter, set as pages.
//!
//! The text engine lays the whole chapter out as one column of lines; a
//! page is a window onto that column. [`crate::pagination`] keeps the line
//! starts the engine reports, the window moves down the column as pages
//! turn, and the saved place is the UTF-16 offset of the page's first line,
//! so a narrower or wider window re-pages without losing the reader.
//!
//! Pages are sized in whole lines: the sheet is as tall as the window can
//! hold, rounded down to a multiple of the line height, so a page boundary
//! never cuts a line in half.

use kanso_core::BookFormat;
use kanso_formats::ChapterBody;
use nsh_core::prelude::*;

use crate::state::AppState;
use crate::theme::book_family;
use crate::ui::button;
use crate::ui::icon::Glyph;
use crate::ui::surface;
use crate::ui::titlebar;
use crate::ui::tokens::{
    accent_tint, card_shadow, clear, mono_family, overlay_surface, palette, radius, scrim, space,
    type_size,
};

/// The book's measure: how wide a page is, in points.
const MEASURE: f32 = 760.0;
/// The page's horizontal padding.
const SHEET_PADDING_X: f32 = 56.0;
/// The page's vertical padding.
const SHEET_PADDING_Y: f32 = 40.0;
/// The margin above and below the page.
const SHEET_MARGIN_Y: f32 = 22.0;
/// The chapter line above the text.
const HEADER_HEIGHT: f32 = 40.0;
/// The folio below the text.
const FOOTER_HEIGHT: f32 = 36.0;
/// The book's type size.
const TYPE_SIZE: f32 = 18.0;
/// The height of one line of the book.
const LINE_HEIGHT: f32 = 34.0;
/// The first line of a paragraph, indented two characters in.
const PARAGRAPH_INDENT: f32 = 2.0 * TYPE_SIZE;
/// The fewest lines a page holds, however short the window.
const MIN_LINES: usize = 5;
/// The height of one row of the chapter list.
const ROW_HEIGHT: f32 = 34.0;

/// How many lines a window `height` points tall holds.
fn lines_per_page(height: f32) -> usize {
    let chrome = 2.0 * SHEET_MARGIN_Y + 2.0 * SHEET_PADDING_Y + HEADER_HEIGHT + FOOTER_HEIGHT;
    let lines = (height - chrome) / LINE_HEIGHT;
    if lines.is_finite() && lines >= 1.0 {
        (lines.floor() as usize).max(MIN_LINES)
    } else {
        MIN_LINES
    }
}

/// The reader canvas behind the page sheet.
fn stage_bg() -> AdaptiveColor {
    if dark() {
        palette().paper
    } else {
        palette().shelf
    }
}

/// The reader screen.
pub fn reader(state: AppState) -> impl IntoElement {
    let back = state.clone();
    let body_state = state.clone();
    let footer_state = state.clone();
    let overlay_state = state;
    let measure = signal(MEASURE);
    view()
        .flex_1()
        .w_full()
        .h_full()
        .flex_col()
        .relative()
        .bg(stage_bg())
        .child(top_bar(back))
        .child(surface::hairline_h())
        .child(body(body_state, measure))
        .child(dynamic(move || footer(footer_state.clone())))
        .child(dynamic(move || contents_overlay(overlay_state.clone())))
}

/// The bar above the page: the way back, the book, the chapter.
fn top_bar(state: AppState) -> impl IntoElement {
    let palette = palette();
    let back = state.clone();
    let title = state.clone();
    let counter = state.clone();
    let previous = state.clone();
    let contents = state.clone();
    let next = state;
    view()
        .w_full()
        .flex_none()
        .pt(px(titlebar::inset()))
        .bg(overlay_surface())
        .backdrop_blur(px(20.0))
        .backdrop_saturate(1.6)
        .child(
            view()
                .w_full()
                .h(px(46.0))
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .px(px(20.0))
                .child(button::icon_button(
                    Glyph::ChevronLeft,
                    t!("reader.library").to_string(),
                    move || back.close(),
                ))
                .child(
                    view().flex_col().gap(px(1.0)).min_w(px(0.0)).child(
                        text(move || {
                            title
                                .opened()
                                .map_or_else(String::new, |opened| opened.book.title.clone())
                        })
                        .number_of_lines(1)
                        .text_size(px(type_size::BODY))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette.ink),
                    ),
                )
                .child(view().flex_1())
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(space::XS))
                        .child(button::ghost(
                            t!("reader.contents").to_string(),
                            move || contents.toggle_contents(),
                        ))
                        .child(button::icon_button(
                            Glyph::ChevronLeft,
                            t!("reader.previous_chapter").to_string(),
                            move || previous.turn(-1),
                        ))
                        .child(
                            text(move || {
                                counter.opened().map_or_else(String::new, |opened| {
                                    format!("{} / {}", opened.chapter + 1, opened.chapters.len())
                                })
                            })
                            .font_family(mono_family())
                            .text_size(px(type_size::CAPTION))
                            .text_color(palette.faint),
                        )
                        .child(button::icon_button(
                            Glyph::ChevronRight,
                            t!("reader.next_chapter").to_string(),
                            move || next.turn(1),
                        )),
                ),
        )
}

/// The page on the desk, centered in what the window leaves.
fn body(state: AppState, measure: Signal<f32>) -> impl IntoElement {
    let measured = state.clone();
    let wheeled = state.clone();
    let page_state = state;
    let sized = measure;
    let width = measure;
    view()
        .flex_1()
        .w_full()
        .items_center()
        .justify_center()
        .px(px(space::XL))
        .bg(stage_bg())
        .on_wheel(move |event: &WheelEvent| {
            if !wheeled.current_has_images() {
                wheeled.wheel(event.delta);
            }
        })
        .on_layout(move |bounds: &Bounds<Points>| {
            measured.set_per_page(lines_per_page(bounds.size.height.0));
            let next = (bounds.size.width.0 - 48.0).clamp(320.0, MEASURE);
            if (sized.get_untracked() - next).abs() > 0.5 {
                sized.set(next);
            }
        })
        .child(dynamic(move || {
            if page_state.current_has_images() {
                return illustration(page_state.clone(), width.get());
            }
            let comic = page_state.opened().is_some_and(|opened| {
                opened
                    .current()
                    .and_then(|chapter| chapter.body.as_ref())
                    .is_some_and(|body| matches!(body, ChapterBody::Images(_)))
            });
            if comic {
                crate::screens::comic::stage(page_state.clone())
            } else {
                page(page_state.clone(), width.get())
            }
        }))
}

/// The page: a chapter line, the text, and its folio.
fn page(state: AppState, measure: f32) -> View {
    let palette = palette();
    let opened = state.opened();
    let sheet = view()
        .w(px(measure))
        .px(px(SHEET_PADDING_X))
        .py(px(SHEET_PADDING_Y))
        .rounded(px(radius::CARD))
        .bg(palette.reading_paper)
        .shadow(card_shadow())
        .flex_col();

    let Some(opened) = opened else {
        let notice = state.notice();
        let message = notice.map_or_else(
            || t!("reader.opening").to_string(),
            |notice| notice.to_string(),
        );
        return sheet
            .h(px(360.0))
            .items_center()
            .justify_center()
            .gap(px(6.0))
            .child(
                text(message)
                    .text_size(px(type_size::SUBHEAD))
                    .text_color(palette.muted),
            );
    };

    let chapter = opened.current().cloned();
    let heading = chapter
        .as_ref()
        .map_or_else(String::new, |chapter| chapter.title.clone());
    let content = match chapter.and_then(|chapter| chapter.body) {
        Some(ChapterBody::Text(body)) if body.trim().is_empty() => empty_chapter(),
        Some(ChapterBody::Text(body)) => text_column(state.clone(), body),
        Some(ChapterBody::Images(_)) => view().flex_1().items_center().justify_center().child(
            text(move || t!("reader.no_text"))
                .text_size(px(type_size::SUBHEAD))
                .text_color(palette.muted),
        ),
        None => chapter_loading(state.clone()),
    };

    sheet
        .child(
            view()
                .h(px(HEADER_HEIGHT))
                .w_full()
                .flex_row()
                .items_start()
                .child(
                    text(heading)
                        .number_of_lines(1)
                        .text_size(px(type_size::BODY))
                        .text_color(palette.muted),
                ),
        )
        .child(content)
        .child(folio(state))
}

/// An illustration chapter: its pictures, one under the next.
fn illustration(state: AppState, measure: f32) -> View {
    let palette = palette();
    let images = state
        .opened()
        .and_then(|opened| opened.current().map(|chapter| chapter.images.clone()))
        .unwrap_or_default();
    let total = images.len();
    let done = images.iter().filter(|image| image.file.is_some()).count();
    let error = state.chapter_notice();

    let mut column = view()
        .w(px(measure))
        .flex_col()
        .items_center()
        .gap(px(18.0))
        .py(px(22.0));
    for (index, picture) in images.iter().enumerate() {
        column = if let Some(path) = picture.path() {
            let ratio = if picture.height > 0 {
                picture.width as f32 / picture.height as f32
            } else {
                2.0 / 3.0
            };
            column.child(
                view()
                    .w_full()
                    .rounded(px(radius::SM))
                    .overflow_hidden()
                    .shadow_md()
                    .child(
                        image(path.to_string_lossy().into_owned())
                            .w_full()
                            .aspect_ratio(ratio)
                            .object_fit(ResizeMode::Contain),
                    ),
            )
        } else {
            column.child(
                view()
                    .w_full()
                    .h(px(300.0))
                    .items_center()
                    .justify_center()
                    .rounded(px(radius::SM))
                    .bg(palette.shelf)
                    .child(
                        text(t!(
                            "reader.illustration_loading",
                            index = index + 1,
                            total = total
                        ))
                        .text_size(px(type_size::BODY))
                        .text_color(palette.faint),
                    ),
            )
        };
    }

    let status = if let Some(error) = error {
        text(error)
            .text_size(px(type_size::LABEL))
            .text_color(palette.accent)
    } else {
        text(t!("reader.illustrations", done = done, total = total))
            .text_size(px(type_size::LABEL))
            .text_color(palette.muted)
    };
    view()
        .flex_1()
        .w_full()
        .flex_col()
        .items_center()
        .child(view().py(px(space::SM)).child(status))
        .child(
            scroll()
                .flex_1()
                .w_full()
                .child(view().w_full().items_center().child(column)),
        )
}

/// A chapter that has its content element but no text: illustrations, or
/// an empty chapter.
fn empty_chapter() -> View {
    let palette = palette();
    view()
        .flex_1()
        .items_center()
        .justify_center()
        .px(px(space::XL))
        .child(
            text(move || t!("reader.no_text"))
                .text_size(px(type_size::CONTROL))
                .text_color(palette.muted),
        )
}

/// What a remote chapter shows while it is on its way, or when it failed.
fn chapter_loading(state: AppState) -> View {
    let palette = palette();
    let error = state.chapter_notice();
    let message = error.as_ref().map_or_else(
        || t!("reader.fetching").to_string(),
        |error| error.to_string(),
    );
    let retry = state.clone();
    view()
        .flex_1()
        .items_center()
        .justify_center()
        .gap(px(10.0))
        .px(px(space::XL))
        .child(
            text(message)
                .text_size(px(type_size::CONTROL))
                .text_color(if error.is_some() {
                    palette.accent
                } else {
                    palette.muted
                }),
        )
        .child(if error.is_some() {
            button::ghost(t!("reader.retry").to_string(), move || {
                retry.ensure_chapter()
            })
            .into_element()
        } else {
            view().into_element()
        })
}

/// The chapter's text as a tall column behind the page's window.
fn text_column(state: AppState, body: String) -> View {
    let palette = palette();
    let pagination = state.pagination();
    let page_height = (pagination.per_page() as f32) * LINE_HEIGHT;
    let offset = page_height * pagination.page() as f32;
    let laid_out = state;
    view().h(px(page_height)).w_full().overflow_hidden().child(
        view().w_full().translate_y(px(-offset)).child(
            text(body)
                .font_family(book_family())
                .text_size(px(TYPE_SIZE))
                .line_height(px(LINE_HEIGHT))
                .text_indent(px(PARAGRAPH_INDENT))
                .text_justify()
                .text_color(palette.ink)
                .on_text_layout(move |geometry: &nsh_core::TextGeometry| {
                    let lines = geometry
                        .lines()
                        .iter()
                        .map(|line| line.start)
                        .collect::<Vec<u32>>();
                    laid_out.set_lines(lines);
                }),
        ),
    )
}

/// The page number at the foot of the page.
fn folio(state: AppState) -> impl IntoElement {
    let palette = palette();
    let pages = state;
    view()
        .h(px(FOOTER_HEIGHT))
        .w_full()
        .items_center()
        .justify_center()
        .child(
            text(move || {
                let pagination = pages.pagination();
                format!("{} / {}", pagination.page() + 1, pagination.pages())
            })
            .text_size(px(type_size::LABEL))
            .text_color(palette.faint),
        )
}

/// The chapter list: a floating vibrancy drawer over the page, scrolled to
/// the chapter in front.
fn contents_overlay(state: AppState) -> Vec<View> {
    if !state.contents_open() {
        return Vec::new();
    }
    let backdrop_state = state.clone();
    let backdrop = view()
        .absolute()
        .inset_0()
        .z_index(120)
        .bg(scrim())
        .on_press(move || backdrop_state.close_contents());
    let drawer = surface::overlay(
        view()
            .w_full()
            .h_full()
            .flex_col()
            .child(contents_header(state.clone()))
            .child(surface::hairline_h())
            .child(contents_rows(state)),
        14.0,
    );
    let panel = view()
        .absolute()
        .top(px(titlebar::inset() + 12.0))
        .left(px(12.0))
        .bottom(px(12.0))
        .w(px(336.0))
        .z_index(121)
        .child(drawer);
    vec![backdrop, panel]
}

/// The panel's title, how many chapters there are, and remote actions.
fn contents_header(state: AppState) -> impl IntoElement {
    let palette = palette();
    let close = state.clone();
    let counter = state.clone();
    let check = state.clone();
    let download = state.clone();
    let remote = state
        .opened_untracked()
        .is_some_and(|opened| opened.book.format == BookFormat::Web);
    let actions = if remote {
        view()
            .flex_row()
            .items_center()
            .gap(px(space::XS))
            .pt(px(8.0))
            .child(button::ghost(t!("reader.check").to_string(), move || {
                check.check_updates()
            }))
            .child(dynamic(move || download_control(download.clone())))
    } else {
        view()
    };
    view()
        .px(px(20.0))
        .pt(px(18.0))
        .pb(px(14.0))
        .flex_col()
        .gap(px(3.0))
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    text(move || t!("reader.contents"))
                        .text_size(px(type_size::SECTION))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette.ink),
                )
                .child(button::icon_button(
                    Glyph::Xmark,
                    t!("reader.close_contents").to_string(),
                    move || close.close_contents(),
                )),
        )
        .child(
            text(move || {
                counter.opened().map_or_else(String::new, |opened| {
                    t!("reader.chapters", count = opened.chapters.len()).to_string()
                })
            })
            .text_size(px(type_size::LABEL))
            .text_color(palette.faint),
        )
        .child(actions)
}

/// A remote book's download action, or how far it has come.
fn download_control(state: AppState) -> AnyElement {
    let palette = palette();
    let current = state.opened_untracked().map(|opened| opened.book.id);
    if let Some(download) = state
        .download()
        .filter(|download| Some(&download.book) == current.as_ref())
    {
        let label = if download.running {
            t!(
                "reader.downloading",
                done = download.done,
                total = download.total
            )
            .to_string()
        } else {
            t!(
                "reader.downloaded",
                done = download.done,
                total = download.total
            )
            .to_string()
        };
        return text(label)
            .text_size(px(type_size::LABEL))
            .text_color(palette.muted)
            .into_element();
    }
    let press = state;
    button::ghost(t!("reader.download_all").to_string(), move || {
        press.download_book()
    })
    .into_element()
}

/// Every chapter, the one in front marked, scrolled into view.
fn contents_rows(state: AppState) -> impl IntoElement {
    let palette = palette();
    let scroll_ref = state.contents_scroll();
    let jumped = std::cell::Cell::new(false);
    let at = state
        .opened_untracked()
        .map_or(0.0, |opened| opened.chapter as f32 * ROW_HEIGHT);
    let rows = match state.opened() {
        Some(opened) => {
            let current = opened.chapter;
            opened
                .chapters
                .iter()
                .enumerate()
                .map(|(index, chapter)| {
                    let pick = state.clone();
                    let active = index == current;
                    let title_color = if active { palette.accent } else { palette.ink };
                    let row = view()
                        .h(px(ROW_HEIGHT))
                        .w_full()
                        .flex_row()
                        .items_center()
                        .gap(px(space::MD))
                        .px(px(space::MD))
                        .rounded(px(radius::CONTROL))
                        .bg(if active { accent_tint() } else { clear() })
                        .child(
                            text(format!("{}", index + 1))
                                .font_family(mono_family())
                                .text_size(px(type_size::CAPTION))
                                .text_color(if active {
                                    palette.accent
                                } else {
                                    palette.faint
                                }),
                        )
                        .child(
                            view().flex_1().child(
                                text(chapter.title.clone())
                                    .number_of_lines(1)
                                    .text_size(px(type_size::BODY))
                                    .font_weight(if active {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .text_color(title_color),
                            ),
                        );
                    button::content(
                        format!("{} {}", index + 1, chapter.title),
                        active,
                        move || pick.open_chapter(index),
                        row,
                    )
                    .into_element()
                })
                .collect::<Vec<AnyElement>>()
        }
        None => Vec::new(),
    };
    scroll()
        .flex_1()
        .element_ref(&scroll_ref)
        .on_layout(move |_: &Bounds<Points>| {
            if !jumped.replace(true) {
                scroll_ref.scroll_to(
                    Point {
                        x: Points::ZERO,
                        y: Points(at),
                    },
                    false,
                );
            }
        })
        .child(
            view()
                .flex_col()
                .w_full()
                .p(px(space::SM))
                .gap(px(2.0))
                .child(rows),
        )
}

/// The bottom floating Liquid Glass HUD pill: turning pages, and the keys or
/// comic controls that go with them.
fn footer(state: AppState) -> impl IntoElement {
    let previous = state.clone();
    let middle = state.clone();
    let next = state.clone();
    let hint = state;
    let paging = !hint.current_has_images();
    let pill = surface::glass_pill(
        view()
            .h(px(40.0))
            .flex_row()
            .items_center()
            .gap(px(space::MD))
            .px(px(12.0))
            .child(if paging {
                button::ghost(t!("reader.previous_page").to_string(), move || {
                    previous.turn_page(-1)
                })
                .into_element()
            } else {
                view().into_element()
            })
            .child(dynamic(move || footer_hint(middle.clone())))
            .child(if paging {
                button::ghost(t!("reader.next_page").to_string(), move || {
                    next.turn_page(1)
                })
                .into_element()
            } else {
                view().into_element()
            }),
    );
    view()
        .w_full()
        .flex_none()
        .items_center()
        .justify_center()
        .px(px(space::LG))
        .pt(px(2.0))
        .pb(px(14.0))
        .bg(stage_bg())
        .child(pill)
}

/// What the foot says: the comic's controls, or the reader's keys.
fn footer_hint(state: AppState) -> View {
    let _ = state.comic();
    if state.current_is_comic() {
        return crate::screens::comic::controls(state);
    }
    let palette = palette();
    if state.current_has_images() {
        return view().child(
            text(move || t!("reader.scroll_illustrations"))
                .text_size(px(type_size::LABEL))
                .text_color(palette.faint),
        );
    }
    if let Some(notice) = state.notice() {
        return view().child(
            text(notice)
                .number_of_lines(1)
                .text_size(px(type_size::LABEL))
                .text_color(palette.accent),
        );
    }
    view().child(
        text(move || t!("reader.keys"))
            .text_size(px(type_size::LABEL))
            .text_color(palette.faint),
    )
}
