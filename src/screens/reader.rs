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

use kanso_ai::{TranslationDisplayMode, build_bilingual_text};
use kanso_core::{BookFormat, HighlightTone, Position};
use kanso_formats::ChapterBody;
use nsh_core::element::{ImageSrc, input};
use nsh_core::prelude::*;

use crate::preferences::{FONT_SIZE_MAX, FONT_SIZE_MIN, LayoutProfile, LineSpacing, ReaderPaper};
use crate::state::{AppState, ContentsTab, LightboxImage};
use crate::theme::book_family;
use crate::ui::button;
use crate::ui::icon::{Glyph, icon};
use crate::ui::segmented;
use crate::ui::surface;
use crate::ui::titlebar;
use crate::ui::tokens::{
    accent_tint, bookmark_tint, card_shadow, clear, highlight_swatch, highlight_tint, mono_family,
    overlay_surface, palette, radius, reader_paper_colors, reader_paper_swatch, scrim, space,
    type_size,
};

/// The book's measure: how wide a page is, in points.
const MEASURE: f32 = 760.0;
const FACING_GUTTER: f32 = 40.;
fn column_count(facing: bool, width: f32) -> usize {
    if facing && width >= 840. { 2 } else { 1 }
}
fn column_window(page: usize, lines: usize, columns: usize, column: usize) -> (usize, usize) {
    let rows = (lines / columns).max(1);
    (page * lines + column * rows, rows)
}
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
/// The fewest lines a page holds, however short the window.
const MIN_LINES: usize = 5;
/// The height of one row of the chapter list.
const ROW_HEIGHT: f32 = 34.0;

/// The computed line height for the current prose typography settings.
fn line_height_for(font_size: f32, spacing: LineSpacing) -> f32 {
    (font_size * spacing.multiplier()).round()
}

/// How many lines a window `height` points tall holds at `line_height`.
fn lines_per_page(height: f32, line_height: f32) -> usize {
    let chrome = 2.0 * SHEET_MARGIN_Y + 2.0 * SHEET_PADDING_Y + HEADER_HEIGHT + FOOTER_HEIGHT;
    let lines = (height - chrome) / line_height.max(16.0);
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
    let correction = state.clone();
    let ending = state.clone();
    let top_state = state.clone();
    let body_state = state.clone();
    let footer_state = state.clone();
    let toc_state = state.clone();
    let typo_state = state.clone();
    let note_state = state.clone();
    let preview_state = state.clone();
    let search_state = state.clone();
    let selection_state = state.clone();
    let comic_sel_state = state.clone();
    let lightbox_state = state.clone();
    let ai_panel_state = state.clone();
    let ai_recap_state = state.clone();
    let ai_settings_state = state.clone();
    let focus_pill_state = state.clone();
    let measure = signal(MEASURE);
    let body_height = signal(0.0_f32);

    // Keep whole-line pagination synchronized whenever window height, font size
    // or line spacing changes.
    let repage_state = state;
    effect(move || {
        let height = body_height.get();
        let font_size = repage_state.reader_font_size();
        let spacing = repage_state.reader_spacing();
        if height > 0.0 && !repage_state.vertical() {
            repage_state.set_per_page(
                column_count(repage_state.facing(), measure.get())
                    * lines_per_page(height, line_height_for(font_size, spacing)),
            );
        }
    });

    view()
        .flex_1()
        .w_full()
        .h_full()
        .flex_col()
        .relative()
        .bg(stage_bg())
        .child(dynamic(move || {
            if top_state.reader_immersive() {
                view().h(px(titlebar::inset())).w_full().flex_none()
            } else {
                view()
                    .w_full()
                    .flex_none()
                    .flex_col()
                    .child(top_bar(top_state.clone()))
                    .child(surface::hairline_h())
            }
        }))
        .child(body(body_state, measure, body_height))
        .child(dynamic(move || {
            if footer_state.reader_immersive() {
                view().into_element()
            } else {
                footer(footer_state.clone()).into_element()
            }
        }))
        .child(dynamic(move || {
            crate::screens::comic::correction(correction.clone())
        }))
        .child(dynamic(move || closing_page(ending.clone())))
        .child(dynamic(move || immersive_pill(focus_pill_state.clone())))
        .child(dynamic(move || {
            selection_bar_overlay(selection_state.clone())
        }))
        .child(dynamic(move || {
            comic_selection_bar_overlay(comic_sel_state.clone())
        }))
        .child(dynamic(move || note_preview_overlay(preview_state.clone())))
        .child(dynamic(move || typography_overlay(typo_state.clone())))
        .child(dynamic(move || ai_popover_overlay(ai_panel_state.clone())))
        .child(dynamic(move || ai_recap_overlay(ai_recap_state.clone())))
        .child(dynamic(move || {
            crate::screens::ai_settings::ai_settings_overlay(ai_settings_state.clone())
        }))
        .child(dynamic(move || note_composer_overlay(note_state.clone())))
        .child(dynamic(move || search_overlay(search_state.clone())))
        .child(dynamic(move || contents_overlay(toc_state.clone())))
        .child(dynamic(move || lightbox_overlay(lightbox_state.clone())))
}

/// The bar above the page: the way back, left-aligned contents toggle, book
/// title, and right-aligned `Aa` typography, chapter navigation and focus mode.
fn top_bar(state: AppState) -> AnyElement {
    if window().width.0 < 620. {
        let back = state.clone();
        let toc = state.clone();
        let find = state.clone();
        let typo = state.clone();
        let ai = state.clone();
        let focus = state.clone();
        return view()
            .w_full()
            .pt(px(titlebar::inset()))
            .px(px(8.))
            .h(px(46. + titlebar::inset()))
            .flex_row()
            .items_center()
            .justify_between()
            .child(button::icon_button(
                Glyph::ChevronLeft,
                t!("reader.library").to_string(),
                move || back.close(),
            ))
            .child(button::ghost(
                t!("reader.contents").to_string(),
                move || toc.toggle_contents(),
            ))
            .child(if state.current_is_comic() {
                view()
            } else {
                view()
                    .flex_row()
                    .items_center()
                    .child(button::icon_button(
                        Glyph::Search,
                        t!("reader.search").to_string(),
                        move || find.open_reader_search(),
                    ))
                    .child(button::chip("Aa", state.typography_open(), move || {
                        typo.toggle_typography()
                    }))
            })
            .child(button::chip("AI", state.ai_panel_open(), move || {
                ai.toggle_ai_panel()
            }))
            .child(button::ghost(
                t!("reader.focus_mode").to_string(),
                move || focus.toggle_reader_immersive(),
            ))
            .into_element();
    }
    let palette = palette();
    let back = state.clone();
    let contents = state.clone();
    let title = state.clone();
    let find = state.clone();
    let art = state.clone();
    let ai = state.clone();
    let typo = state.clone();
    let counter = state.clone();
    let previous = state.clone();
    let next = state.clone();
    let focus = state;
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
                .gap(px(8.0))
                .px(px(20.0))
                .child(button::icon_button(
                    Glyph::ChevronLeft,
                    t!("reader.library").to_string(),
                    move || back.close(),
                ))
                .child(button::ghost(
                    t!("reader.contents").to_string(),
                    move || contents.toggle_contents(),
                ))
                .child(
                    view()
                        .flex_col()
                        .gap(px(1.0))
                        .min_w(px(0.0))
                        .pl(px(space::XS))
                        .child(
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
                        .child(dynamic(move || {
                            let count = art.current_epub_illustration_count();
                            if count == 0 {
                                return view().into_element();
                            }
                            let open = art.clone();
                            button::chip(
                                t!("reader.chapter_illustrations", count = count).to_string(),
                                art.lightbox().is_some(),
                                move || open.open_epub_illustrations(0),
                            )
                            .into_element()
                        }))
                        .child(dynamic(move || {
                            if find.current_is_comic() || find.current_has_images() {
                                return view().into_element();
                            }
                            let active = find.reader_search_open();
                            let open = find.clone();
                            button::content(
                                t!("reader.search").to_string(),
                                active,
                                move || open.open_reader_search(),
                                view()
                                    .w(px(28.0))
                                    .h(px(28.0))
                                    .rounded(px(radius::CONTROL))
                                    .items_center()
                                    .justify_center()
                                    .bg(if active { accent_tint() } else { clear() })
                                    .child(icon(
                                        Glyph::Search,
                                        14.0,
                                        if active {
                                            crate::ui::tokens::palette().accent
                                        } else {
                                            crate::ui::tokens::palette().muted
                                        },
                                    )),
                            )
                            .into_element()
                        }))
                        .child(dynamic(move || {
                            if typo.current_is_comic() || typo.current_has_images() {
                                return view().into_element();
                            }
                            let toggle = typo.clone();
                            button::chip("Aa", typo.typography_open(), move || {
                                toggle.toggle_typography();
                            })
                            .into_element()
                        }))
                        .child(dynamic(move || {
                            let _ = ai.language();
                            let active = ai.ai_panel_open()
                                || ai.ai_busy()
                                || ai.translation_mode() != TranslationDisplayMode::Off
                                || (ai.current_is_comic()
                                    && ai.comic_has_bubbles(ai.comic().page)
                                    && !ai.comic_peek_original());
                            let label = if ai.ai_busy() {
                                t!("ai.translating_short").to_string()
                            } else {
                                "AI".to_owned()
                            };
                            let toggle = ai.clone();
                            button::chip(label, active, move || {
                                toggle.toggle_ai_panel();
                            })
                            .into_element()
                        }))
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
                        ))
                        .child(button::ghost(
                            t!("reader.focus_mode").to_string(),
                            move || focus.toggle_reader_immersive(),
                        )),
                ),
        )
        .into_element()
}

/// Quiet top-right Liquid Glass pill shown during immersive focus mode so
/// pointer users can always bring the controls back in one click.
fn immersive_pill(state: AppState) -> View {
    if !state.reader_immersive() {
        return view();
    }
    let show = state;
    view()
        .absolute()
        .top(px(titlebar::inset() + 8.0))
        .right(px(20.0))
        .z_index(110)
        .child(surface::glass_pill(view().px(px(4.0)).py(px(2.0)).child(
            button::ghost(t!("reader.show_controls").to_string(), move || {
                show.show_reader_chrome()
            }),
        )))
}

/// The page on the desk, centered in what the window leaves.
fn body(state: AppState, measure: Signal<f32>, body_height: Signal<f32>) -> impl IntoElement {
    let swipe = state.clone();
    let start = std::cell::Cell::new(None);
    let wheeled = state.clone();
    let page_state = state;
    let sized = measure;
    let height_signal = body_height;
    let width = measure;
    view()
        .flex_1()
        .w_full()
        .items_center()
        .justify_center()
        .px(px(space::XL))
        .bg(stage_bg())
        .on_touch(move |event: &nsh_core::TouchEvent| {
            let [point] = event.points.as_slice() else {
                start.set(None);
                return;
            };
            if point.pointer_type != nsh_core::PointerType::Touch {
                return;
            }
            match event.phase {
                nsh_core::TouchPhase::Start => {
                    start.set(Some((point.id, point.page, event.timestamp)))
                }
                nsh_core::TouchPhase::Cancel => start.set(None),
                nsh_core::TouchPhase::End => {
                    let Some((id, from, time)) = start.take() else {
                        return;
                    };
                    if point.id != id || swipe.current_has_images() || swipe.contents_open() {
                        return;
                    }
                    let comic = swipe.comic_untracked();
                    let rtl = if swipe.current_is_comic() {
                        if comic.zoom > 1. || comic.mode == crate::comic::ComicMode::Strip {
                            return;
                        }
                        comic.direction == crate::comic::Direction::Rtl
                    } else {
                        swipe.vertical()
                    };
                    let delta = crate::gestures::swipe(
                        point.page.x.0 - from.x.0,
                        point.page.y.0 - from.y.0,
                        event.timestamp - time,
                        rtl,
                    );
                    if delta != 0 {
                        swipe.clear_text_selection();
                        swipe.turn_page(delta);
                    }
                }
                _ => {}
            }
        })
        .on_wheel(move |event: &WheelEvent| {
            if !wheeled.current_has_images() {
                wheeled.wheel(event.delta);
            }
        })
        .on_layout(move |bounds: &Bounds<Points>| {
            let next_h = bounds.size.height.0;
            if (height_signal.get_untracked() - next_h).abs() > 0.5 {
                height_signal.set(next_h);
            }
            let next = (bounds.size.width.0 - 48.0).clamp(320.0, 1280.);
            if (sized.get_untracked() - next).abs() > 0.5 {
                sized.set(next);
            }
        })
        .child(dynamic(move || {
            if page_state.current_has_images() {
                return illustration(page_state.clone(), width.get().min(MEASURE));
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
                let w = width.get();
                page(
                    page_state.clone(),
                    if !page_state.vertical() && column_count(page_state.facing(), w) == 2 {
                        w
                    } else {
                        w.min(MEASURE)
                    },
                    body_height.get(),
                )
            }
        }))
}

/// Stack grapheme clusters from the right margin. Page anchors remain in
/// the source string and are shared with the horizontal text engine.
fn vertical_page(state: AppState, body: &str, ink: AdaptiveColor, width: f32, height: f32) -> View {
    let size = state.reader_font_size();
    let pitch = line_height_for(size, state.reader_spacing());
    let stride = (size * 1.28).ceil();
    let rows = ((height - 2. * (SHEET_MARGIN_Y + SHEET_PADDING_Y) - HEADER_HEIGHT - FOOTER_HEIGHT)
        / stride)
        .floor()
        .max(4.) as usize;
    let capacity = ((width - 2. * SHEET_PADDING_X) / pitch).floor().max(1.) as usize;
    let columns = crate::vertical::columns(body, rows);
    let starts = columns.iter().map(|c| c.start).collect::<Vec<_>>();
    let mut position = state.pagination();
    if position.is_pending() || position.lines() != starts || position.per_page() != capacity {
        position.set_per_page(capacity);
        position.set_lines(starts.clone());
        let update = state.clone();
        let book = state.opened_untracked().map(|o| (o.book.id, o.chapter));
        effect(move || {
            if update.vertical()
                && update.opened_untracked().map(|o| (o.book.id, o.chapter)) == book
            {
                update.set_per_page(capacity);
                update.set_lines(starts.clone());
            }
        });
    }
    let mut page = view()
        .w_full()
        .h(px(stride * rows as f32))
        .flex_row()
        .justify_end()
        .items_start()
        .overflow_hidden();
    for c in columns
        .iter()
        .skip(position.page() * capacity)
        .take(capacity)
        .rev()
    {
        page = page.child(
            view().w(px(pitch)).flex_none().items_center().child(
                text(c.text.clone())
                    .w_full()
                    .text_center()
                    .text_size(px(size))
                    .line_height(px(stride))
                    .text_color(ink)
                    .font_family(crate::theme::prose_family(&state.reader_family())),
            ),
        );
    }
    page
}

/// The page: a chapter line, the text, and its folio.
fn page(state: AppState, measure: f32, height: f32) -> View {
    let palette = palette();
    let paper = state.reader_paper();
    let (paper_bg, prose_ink, paper_muted) = reader_paper_colors(paper);
    let opened = state.opened();
    let sheet = view()
        .w(px(measure))
        .px(px(SHEET_PADDING_X))
        .py(px(SHEET_PADDING_Y))
        .rounded(px(radius::CARD))
        .bg(paper_bg)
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
    let epub_art_count = chapter
        .as_ref()
        .map_or(0, |chapter| chapter.epub_images.len());
    let content = match chapter.and_then(|chapter| chapter.body) {
        Some(ChapterBody::Text(body)) if body.trim().is_empty() => {
            if epub_art_count > 0 {
                let open_art = state.clone();
                view()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .gap(px(space::MD))
                    .child(button::primary(
                        t!("reader.view_illustrations", count = epub_art_count).to_string(),
                        None,
                        move || open_art.open_epub_illustrations(0),
                    ))
            } else {
                empty_chapter()
            }
        }
        Some(ChapterBody::Text(body)) => {
            let mode = state.translation_mode();
            let displayed = match (mode, state.translated_chapter()) {
                (TranslationDisplayMode::Bilingual, Some(translated)) => {
                    build_bilingual_text(&body, &translated)
                }
                (TranslationDisplayMode::Replace, Some(translated)) => translated,
                _ => state.display_source(body),
            };
            if state.vertical() {
                vertical_page(state.clone(), &displayed, prose_ink, measure, height)
            } else if column_count(state.facing(), measure) == 2 {
                let w = (measure - 2. * SHEET_PADDING_X - FACING_GUTTER) * 0.5;
                let pane = |n| {
                    view().w(px(w)).flex_none().child(text_column(
                        state.clone(),
                        displayed.clone(),
                        prose_ink,
                        w,
                        (n, 2),
                    ))
                };
                view()
                    .w_full()
                    .flex_row()
                    .gap(px(FACING_GUTTER))
                    .child(pane(0))
                    .child(pane(1))
            } else {
                text_column(
                    state.clone(),
                    displayed,
                    prose_ink,
                    measure - 2. * SHEET_PADDING_X,
                    (0, 1),
                )
            }
        }
        Some(ChapterBody::Images(_)) => view().flex_1().items_center().justify_center().child(
            text(move || t!("reader.no_text"))
                .text_size(px(type_size::SUBHEAD))
                .text_color(paper_muted),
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
                        .text_color(paper_muted),
                ),
        )
        .child(content)
        .child(folio(state, paper_muted))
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
    let ready_files: Vec<std::path::PathBuf> = images
        .iter()
        .filter_map(|pic| pic.path().cloned())
        .collect();
    let mut ready_index = 0usize;
    for (index, picture) in images.iter().enumerate() {
        column = if let Some(path) = picture.path() {
            let ratio = if picture.height > 0 {
                picture.width as f32 / picture.height as f32
            } else {
                2.0 / 3.0
            };
            let open_state = state.clone();
            let files = ready_files.clone();
            let target_idx = ready_index;
            ready_index += 1;
            column.child(
                view()
                    .w_full()
                    .rounded(px(radius::SM))
                    .overflow_hidden()
                    .shadow_md()
                    .on_press(move || open_state.open_lightbox_files(files.clone(), target_idx))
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

/// The chapter's text as a tall column behind the page's window, with live
/// reflowing highlight bands, bookmark margin pins, and pointer drag /
/// double-click paragraph selection.
fn text_column(
    state: AppState,
    body: String,
    ink: AdaptiveColor,
    measure: f32,
    (column, columns): (usize, usize),
) -> View {
    let font_size = state.reader_font_size();
    let line_height = line_height_for(font_size, state.reader_spacing());
    let indent = 2.0 * font_size;
    let pagination = state.pagination();
    let (first, rows) = column_window(pagination.page(), pagination.per_page(), columns, column);
    let page_height = rows as f32 * line_height;
    let offset = first as f32 * line_height;
    let max_badge_x = (measure - 20.0).max(0.0);
    let laid_out = state.clone();
    let down = state.clone();
    let moving = state.clone();
    let up = state.clone();
    let bg_state = state.clone();
    let family = crate::theme::prose_family(&state.reader_family());
    let badge_state = state;

    view()
        .test_id(if column == 0 {
            "reader-prose"
        } else {
            "reader-prose-right"
        })
        .h(px(page_height))
        .w_full()
        .overflow_hidden()
        .relative()
        .cursor(Cursor::Text)
        .on_press_down(move |event: &PressEvent| {
            let p = Point {
                x: event.position.x,
                y: Points(event.position.y.0 + offset),
            };
            down.begin_text_select(p, event.clicks);
        })
        .on_mouse_move(move |event: &MouseEvent| {
            if event.pressed_button.is_some() {
                let p = Point {
                    x: event.position.x,
                    y: Points(event.position.y.0 + offset),
                };
                moving.drag_text_select(p);
            }
        })
        .on_mouse_up(move |event: &MouseEvent| {
            let p = Point {
                x: event.position.x,
                y: Points(event.position.y.0 + offset),
            };
            up.end_text_select(p);
        })
        .child(
            view()
                .w_full()
                .relative()
                .translate_y(px(-offset))
                .child(dynamic(move || {
                    let bookmarks = bg_state.current_bookmark_markers();
                    let notes = bg_state.current_note_markers();
                    let selection = bg_state.current_selection_rects();
                    let mut layer = view()
                        .absolute()
                        .inset_0()
                        .pointer_events(PointerEvents::None);
                    for bm in bookmarks {
                        for rect in bm.rects {
                            layer = layer.child(
                                view()
                                    .absolute()
                                    .left(px(rect.origin.x.0))
                                    .top(px(rect.origin.y.0 + 1.0))
                                    .w(px(rect.size.width.0))
                                    .h(px((rect.size.height.0 - 2.0).max(4.0)))
                                    .rounded(px(3.0))
                                    .bg(bookmark_tint()),
                            );
                        }
                    }
                    for marker in notes {
                        let tone = marker.annotation.color;
                        for rect in marker.rects {
                            layer = layer.child(
                                view()
                                    .absolute()
                                    .left(px(rect.origin.x.0))
                                    .top(px(rect.origin.y.0 + 1.0))
                                    .w(px(rect.size.width.0))
                                    .h(px((rect.size.height.0 - 2.0).max(4.0)))
                                    .rounded(px(3.0))
                                    .bg(highlight_tint(tone)),
                            );
                        }
                    }
                    for rect in selection {
                        if rect.size.width.0 < 1.0 {
                            continue;
                        }
                        layer = layer.child(
                            view()
                                .absolute()
                                .left(px(rect.origin.x.0))
                                .top(px(rect.origin.y.0 + 1.0))
                                .w(px(rect.size.width.0))
                                .h(px((rect.size.height.0 - 2.0).max(4.0)))
                                .rounded(px(3.0))
                                .bg(accent_tint()),
                        );
                    }
                    layer
                }))
                .child(
                    text(body)
                        .font_family(family)
                        .text_size(px(font_size))
                        .line_height(px(line_height))
                        .text_indent(px(indent))
                        .text_justify()
                        .text_color(ink)
                        .on_text_layout(move |geometry: &nsh_core::TextGeometry| {
                            if column != 0 {
                                return;
                            }
                            let lines = geometry
                                .lines()
                                .iter()
                                .map(|line| line.start)
                                .collect::<Vec<u32>>();
                            laid_out.set_lines(lines);
                            laid_out.set_text_geometry(geometry.clone());
                        }),
                )
                .child(dynamic(move || {
                    let bookmarks = badge_state.current_bookmark_markers();
                    let notes = badge_state.current_note_markers();
                    let palette = crate::ui::tokens::palette();
                    let mut layer = view()
                        .absolute()
                        .inset_0()
                        .pointer_events(PointerEvents::BoxNone);
                    for bm in bookmarks {
                        let x = bm.tail.x.0.min(max_badge_x);
                        let y = bm.tail.y.0;
                        layer = layer.child(
                            view()
                                .absolute()
                                .left(px(x))
                                .top(px(y))
                                .w(px(16.0))
                                .h(px(16.0))
                                .rounded(px(4.0))
                                .bg(accent_tint())
                                .items_center()
                                .justify_center()
                                .pointer_events(PointerEvents::None)
                                .child(icon(Glyph::Bookmark, 10.0, palette.accent)),
                        );
                    }
                    for marker in notes {
                        let x = marker.tail.x.0.min(max_badge_x);
                        let y = marker.tail.y.0;
                        let has_note = !marker.annotation.note.trim().is_empty();
                        let tone = marker.annotation.color;
                        if has_note {
                            let hover_state = badge_state.clone();
                            let hover_note = marker.annotation.clone();
                            let click_state = badge_state.clone();
                            let click_note = marker.annotation.clone();
                            layer = layer.child(
                                view()
                                    .absolute()
                                    .left(px(x))
                                    .top(px(y))
                                    .w(px(18.0))
                                    .h(px(16.0))
                                    .rounded(px(4.0))
                                    .bg(highlight_swatch(tone))
                                    .items_center()
                                    .justify_center()
                                    .cursor(Cursor::Pointer)
                                    .on_mouse_enter(move |_: &MouseEvent| {
                                        hover_state.show_note_preview(hover_note.clone());
                                    })
                                    .on_press(move || {
                                        click_state.show_note_preview(click_note.clone());
                                    })
                                    .child(
                                        text("注")
                                            .text_size(px(9.5))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(palette.paper),
                                    ),
                            );
                        } else {
                            let click_state = badge_state.clone();
                            let click_note = marker.annotation.clone();
                            layer = layer.child(
                                view()
                                    .absolute()
                                    .left(px(x))
                                    .top(px(y + 3.0))
                                    .w(px(10.0))
                                    .h(px(10.0))
                                    .rounded_full()
                                    .bg(highlight_swatch(tone))
                                    .cursor(Cursor::Pointer)
                                    .on_press(move || {
                                        click_state.show_note_preview(click_note.clone());
                                    }),
                            );
                        }
                    }
                    layer
                })),
        )
}

/// Floating Liquid Glass action capsule shown when long-pressing any comic
/// page (single, spread, or vertical strip): bookmark that exact page or write
/// a note for it.
fn comic_selection_bar_overlay(state: AppState) -> View {
    let Some((_, page_index)) = state.comic_selection() else {
        return view();
    };
    let palette = palette();
    let bookmarked = state.is_comic_page_bookmarked(page_index);
    let bm_label = if bookmarked {
        t!("reader.bookmark_removed").to_string()
    } else {
        t!("reader.selection_bookmark").to_string()
    };
    let bm_state = state.clone();
    let note_state = state.clone();
    let close_state = state;

    let bar = surface::glass_pill(
        view()
            .h(px(38.0))
            .px(px(space::MD))
            .flex_row()
            .items_center()
            .gap(px(space::SM))
            .child(
                text(format!("P.{}", page_index + 1))
                    .font_family(mono_family())
                    .text_size(px(type_size::CAPTION))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(palette.accent),
            )
            .child(surface::hairline_v())
            .child(button::ghost(bm_label, move || {
                bm_state.toggle_comic_page_bookmark(page_index)
            }))
            .child(button::ghost(
                t!("reader.selection_note").to_string(),
                move || note_state.open_note_composer_for_comic_page(page_index),
            ))
            .child(button::icon_button(
                Glyph::Xmark,
                t!("reader.cancel").to_string(),
                move || close_state.clear_comic_selection(),
            )),
    );

    view()
        .absolute()
        .top(px(titlebar::inset() + 56.0))
        .left(px(0.0))
        .right(px(0.0))
        .z_index(115)
        .items_center()
        .pointer_events(PointerEvents::BoxNone)
        .child(bar)
}

/// Floating Apple vibrancy preview card shown when hovering or clicking an
/// inline end-of-passage note badge.
fn note_preview_overlay(state: AppState) -> View {
    let Some(item) = state.active_note_preview() else {
        return view();
    };
    let palette = palette();
    let close = state.clone();
    let del = state;
    let note_id = item.id;
    let has_note = !item.note.trim().is_empty();

    let mut content = view().flex_1().min_w(px(0.0)).flex_col().gap(px(space::XS));
    if has_note {
        content = content.child(
            text(item.note.clone())
                .number_of_lines(6)
                .text_size(px(type_size::BODY))
                .line_height(px(19.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(palette.ink),
        );
    }
    content = content.child(
        text(format!("“{}”", item.quote.trim()))
            .number_of_lines(3)
            .text_size(px(type_size::CAPTION))
            .line_height(px(16.0))
            .text_color(palette.muted),
    );

    let card = surface::overlay(
        view()
            .w_full()
            .flex_row()
            .items_start()
            .gap(px(space::SM))
            .p(px(space::MD))
            .child(
                view()
                    .w(px(3.5))
                    .h(px(40.0))
                    .rounded(px(2.0))
                    .bg(highlight_swatch(item.color)),
            )
            .child(content)
            .child(
                view()
                    .flex_col()
                    .items_end()
                    .gap(px(space::XS))
                    .child(button::icon_button(
                        Glyph::Xmark,
                        t!("reader.cancel").to_string(),
                        move || close.clear_note_preview(),
                    ))
                    .child(button::ghost(
                        t!("reader.delete_item").to_string(),
                        move || del.remove_annotation(note_id),
                    )),
            ),
        12.0,
    );

    view()
        .absolute()
        .top(px(titlebar::inset() + 56.0))
        .right(px(24.0))
        .w(px(320.0_f32.min((window().width.0 - 36.).max(1.))))
        .z_index(116)
        .child(card)
}

/// Floating Apple Liquid Glass action capsule shown when the reader selects a
/// passage by dragging or double-clicking a paragraph: 4 highlight swatches,
/// Write Note, Bookmark Here, and dismiss.
fn selection_bar_overlay(state: AppState) -> View {
    let Some(sel) = state.text_selection() else {
        return view();
    };
    if sel.dragging || sel.start >= sel.end || sel.quote.trim().is_empty() {
        return view();
    }
    let mut swatches = view().flex_row().items_center().gap(px(6.0));
    for tone in HighlightTone::ALL {
        let pick = state.clone();
        swatches = swatches.child(button::content(
            tone.as_str(),
            false,
            move || pick.highlight_selection(tone),
            view()
                .w(px(18.0))
                .h(px(18.0))
                .rounded_full()
                .bg(highlight_swatch(tone)),
        ));
    }
    let explain = state.clone();
    let history = state.clone();
    let can_recall = state.translation_mode() == TranslationDisplayMode::Off;
    let note_state = state.clone();
    let bm_state = state.clone();
    let close_state = state;

    let bar = surface::glass_pill(
        view()
            .h(px(38.0))
            .px(px(space::MD))
            .flex_row()
            .items_center()
            .gap(px(space::SM))
            .child(swatches)
            .child(surface::hairline_v())
            .child(if can_recall {
                view()
                    .flex_row()
                    .child(button::ghost(t!("ai.study").to_string(), move || {
                        explain.explain_selection()
                    }))
                    .child(button::ghost(t!("reader.recall").to_string(), move || {
                        history.recall_selection()
                    }))
            } else {
                view()
            })
            .child(button::ghost(
                t!("reader.selection_note").to_string(),
                move || note_state.open_note_composer_from_selection(),
            ))
            .child(button::ghost(
                t!("reader.selection_bookmark").to_string(),
                move || bm_state.bookmark_selection(),
            ))
            .child(button::icon_button(
                Glyph::Xmark,
                t!("reader.cancel").to_string(),
                move || close_state.clear_text_selection(),
            )),
    );

    view()
        .absolute()
        .top(px(titlebar::inset() + 56.0))
        .left(px(0.0))
        .right(px(0.0))
        .z_index(115)
        .items_center()
        .pointer_events(PointerEvents::BoxNone)
        .child(if window().width.0 < 600. {
            view()
                .w(px((window().width.0 - 24.).max(1.)))
                .h(px(46.))
                .child(scroll().horizontal().w_full().child(bar))
        } else {
            view().child(bar)
        })
}

/// The page number at the foot of the page.
fn folio(state: AppState, color: AdaptiveColor) -> impl IntoElement {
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
            .text_color(color),
        )
}

/// Apple Books-style `Aa` floating vibrancy popover for prose typography and
/// paper tint.
fn typography_overlay(state: AppState) -> Vec<View> {
    if !state.typography_open() {
        return Vec::new();
    }
    let palette = palette();
    let dismiss = state.clone();
    let backdrop = view()
        .absolute()
        .inset_0()
        .z_index(120)
        .on_press(move || dismiss.close_typography());

    let font_size = state.reader_font_size();
    let spacing = state.reader_spacing();
    let paper = state.reader_paper();
    let smaller = state.clone();
    let larger = state.clone();

    let mut spacing_row = view().flex_row().items_center().gap(px(space::XS));
    for choice in LineSpacing::ALL {
        let pick = state.clone();
        let label = match choice {
            LineSpacing::Compact => t!("reader.spacing_tight"),
            LineSpacing::Standard => t!("reader.spacing_normal"),
            LineSpacing::Relaxed => t!("reader.spacing_relaxed"),
        };
        spacing_row = spacing_row.child(button::chip(label, spacing == choice, move || {
            pick.set_reader_spacing(choice);
        }));
    }

    let mut paper_row = view().flex_row().items_center().justify_between().w_full();
    for choice in ReaderPaper::ALL {
        let pick = state.clone();
        let active = paper == choice;
        let label = match choice {
            ReaderPaper::Warm => t!("reader.paper_warm"),
            ReaderPaper::White => t!("reader.paper_white"),
            ReaderPaper::Sepia => t!("reader.paper_sepia"),
            ReaderPaper::Night => t!("reader.paper_night"),
        };
        let swatch = view()
            .flex_col()
            .items_center()
            .gap(px(5.0))
            .px(px(6.0))
            .py(px(4.0))
            .child(
                view()
                    .w(px(34.0))
                    .h(px(34.0))
                    .rounded_full()
                    .bg(reader_paper_swatch(choice))
                    .border_2()
                    .border_color(if active { palette.accent } else { palette.line })
                    .shadow(card_shadow()),
            )
            .child(
                text(label.clone())
                    .text_size(px(type_size::CAPTION))
                    .font_weight(if active {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::NORMAL
                    })
                    .text_color(if active {
                        palette.accent
                    } else {
                        palette.muted
                    }),
            );
        paper_row = paper_row.child(button::content(
            label,
            active,
            move || pick.set_reader_paper(choice),
            swatch,
        ));
    }

    let vertical = state.clone();
    let facing = state.clone();
    let mut profiles = view().w_full().flex_row().justify_between();
    for (label, profile) in [
        (t!("reader.prose"), LayoutProfile::PROSE),
        (t!("reader.dense"), LayoutProfile::DENSE),
        (t!("reader.night_profile"), LayoutProfile::NIGHT),
    ] {
        let pick = state.clone();
        profiles = profiles.child(button::chip(
            label.to_string(),
            profile == LayoutProfile(font_size, spacing, state.reader_paper()),
            move || pick.apply_profile(profile),
        ));
    }

    let family = state.clone();
    let set = state.clone();
    let reset = state.clone();
    let family_row = view()
        .w_full()
        .flex_row()
        .items_center()
        .gap(px(space::XS))
        .child(
            input()
                .flex_1()
                .test_id("reader-family")
                .value(move || family.reader_family())
                .placeholder(t!("reader.family_hint"))
                .text_size(px(type_size::CAPTION))
                .text_color(palette.ink)
                .px(px(8.))
                .py(px(6.))
                .rounded(px(radius::CONTROL))
                .bg(palette.well)
                .on_submit(move |name: &str| set.set_reader_family(name)),
        )
        .child(button::chip(
            t!("reader.family_reset").to_string(),
            false,
            move || reset.set_reader_family(""),
        ));
    use crate::script::Script;
    let mut scripts = view().w_full().flex_row().justify_between();
    for (script, label) in [
        (Script::Original, t!("reader.original_script")),
        (Script::Simplified, "简体".into()),
        (Script::Traditional, "繁體".into()),
    ] {
        let set = state.clone();
        scripts = scripts.child(button::chip(
            label.to_string(),
            state.script() == script,
            move || set.set_script(script),
        ));
    }
    let options = view()
        .w_full()
        .flex_col()
        .gap(px(space::XS))
        .child(family_row)
        .child(scripts);
    #[cfg(target_os = "macos")]
    let options = {
        let speech = state.clone();
        options.child(button::chip(
            if state.speaking() {
                t!("reader.stop_voice")
            } else {
                t!("reader.read_page")
            }
            .to_string(),
            state.speaking(),
            move || speech.toggle_speech(),
        ))
    };
    let card = surface::overlay(
        view()
            .w_full()
            .flex_col()
            .p(px(space::LG))
            .gap(px(space::MD))
            .child(
                text(move || t!("reader.typography"))
                    .role(AccessibilityRole::Header)
                    .accessibility_level(2)
                    .text_size(px(type_size::BODY))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(palette.ink),
            )
            .child(profiles)
            .child(options)
            .child(button::chip(
                t!("reader.vertical").to_string(),
                state.vertical(),
                move || vertical.toggle_vertical(),
            ))
            .child(button::chip(
                t!("reader.facing").to_string(),
                state.facing(),
                move || {
                    if facing.vertical() {
                        facing.toggle_vertical();
                        if facing.facing() {
                            return;
                        }
                    }
                    facing.toggle_facing()
                },
            ))
            .child(surface::hairline_h())
            .child(
                view()
                    .w_full()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        text(move || t!("reader.font_size"))
                            .text_size(px(type_size::LABEL))
                            .text_color(palette.muted),
                    )
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap(px(space::SM))
                            .child(button::secondary("A−", None, move || {
                                if font_size > FONT_SIZE_MIN {
                                    smaller.step_reader_font_size(-1);
                                }
                            }))
                            .child(
                                text(format!("{font_size:.0}"))
                                    .font_family(mono_family())
                                    .text_size(px(type_size::LABEL))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(palette.ink),
                            )
                            .child(button::secondary("A+", None, move || {
                                if font_size < FONT_SIZE_MAX {
                                    larger.step_reader_font_size(1);
                                }
                            })),
                    ),
            )
            .child(surface::hairline_h())
            .child(
                view()
                    .w_full()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        text(move || t!("reader.line_spacing"))
                            .text_size(px(type_size::LABEL))
                            .text_color(palette.muted),
                    )
                    .child(spacing_row),
            )
            .child(surface::hairline_h())
            .child(
                view()
                    .w_full()
                    .flex_col()
                    .gap(px(space::SM))
                    .child(
                        text(move || t!("reader.paper"))
                            .text_size(px(type_size::LABEL))
                            .text_color(palette.muted),
                    )
                    .child(paper_row),
            ),
        14.0,
    );

    let panel = view()
        .absolute()
        .top(px(titlebar::inset() + 54.0))
        .right(px(20.0))
        .w(px(286.0_f32.min((window().width.0 - 36.).max(1.))))
        .z_index(121)
        .bottom(px(14.))
        .child(scroll().w_full().child(card));
    vec![backdrop, panel]
}

/// Floating Apple-style highlight & note composer popover.
fn note_composer_overlay(state: AppState) -> Vec<View> {
    if !state.note_composer_open() {
        return Vec::new();
    }
    let palette = palette();
    let dismiss = state.clone();
    let backdrop = view()
        .absolute()
        .inset_0()
        .z_index(120)
        .bg(scrim())
        .on_press(move || dismiss.close_note_composer());

    let quote_val = state.clone();
    let quote_chg = state.clone();
    let draft_val = state.clone();
    let draft_chg = state.clone();
    let draft_sub = state.clone();
    let color_state = state.clone();
    let cancel = state.clone();
    let save = state.clone();

    let tags = state.clone();
    let kinds = dynamic(move || {
        let draft = tags.note_draft();
        let mut row = view().w_full().flex_row().justify_between();
        for (i, label) in memory_labels().into_iter().enumerate() {
            let pick = tags.clone();
            row = row.child(button::chip(
                label,
                crate::memory::split(&draft).0 == Some(i),
                move || pick.set_note_draft(&crate::memory::toggle(&pick.note_draft(), i)),
            ));
        }
        if let Some(kind @ (4 | 5)) = crate::memory::split(&draft).0 {
            view().flex_col().gap(px(4.)).child(row).child(
                text(
                    if kind == 4 {
                        t!("memory.relation_hint")
                    } else {
                        t!("memory.scene_hint")
                    }
                    .to_string(),
                )
                .text_color(crate::ui::tokens::palette().muted)
                .text_size(px(type_size::CAPTION)),
            )
        } else {
            row
        }
    });
    let card = surface::overlay(
        view()
            .w_full()
            .flex_col()
            .p(px(space::LG))
            .gap(px(space::MD))
            .child(
                view()
                    .w_full()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        text(move || t!("reader.note_composer_title"))
                            .role(AccessibilityRole::Header)
                            .accessibility_level(2)
                            .text_size(px(type_size::SUBHEAD))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(palette.ink),
                    )
                    .child(button::icon_button(
                        Glyph::Xmark,
                        t!("reader.cancel").to_string(),
                        {
                            let close = state.clone();
                            move || close.close_note_composer()
                        },
                    )),
            )
            .child(kinds)
            .child(surface::hairline_h())
            .child(
                view()
                    .w_full()
                    .flex_col()
                    .gap(px(space::XS))
                    .child(
                        text(move || t!("reader.note_color"))
                            .text_size(px(type_size::CAPTION))
                            .text_color(palette.muted),
                    )
                    .child(dynamic(move || {
                        let current = color_state.note_color();
                        let p = crate::ui::tokens::palette();
                        let mut row = view().flex_row().items_center().gap(px(space::SM));
                        for choice in HighlightTone::ALL {
                            let pick = color_state.clone();
                            let active = current == choice;
                            row = row.child(button::content(
                                choice.as_str(),
                                active,
                                move || pick.set_note_color(choice),
                                view()
                                    .w(px(24.0))
                                    .h(px(24.0))
                                    .rounded_full()
                                    .bg(highlight_swatch(choice))
                                    .border_2()
                                    .border_color(if active { p.ink } else { clear() }),
                            ));
                        }
                        row
                    })),
            )
            .child(
                view()
                    .w_full()
                    .flex_col()
                    .gap(px(space::XS))
                    .child(
                        text(move || t!("reader.note_quote_label"))
                            .text_size(px(type_size::CAPTION))
                            .text_color(palette.muted),
                    )
                    .child(
                        input()
                            .value(move || quote_val.note_quote())
                            .placeholder(t!("reader.note_quote_placeholder"))
                            .text_size(px(type_size::BODY))
                            .text_color(palette.ink)
                            .w_full()
                            .px(px(10.0))
                            .py(px(space::SM))
                            .rounded(px(radius::CONTROL))
                            .bg(palette.well)
                            .on_change(move |value: &str| quote_chg.set_note_quote(value)),
                    ),
            )
            .child(
                view()
                    .w_full()
                    .flex_col()
                    .gap(px(space::XS))
                    .child(
                        text(move || t!("reader.note_draft_label"))
                            .text_size(px(type_size::CAPTION))
                            .text_color(palette.muted),
                    )
                    .child(
                        input()
                            .value(move || draft_val.note_draft())
                            .placeholder(t!("reader.note_draft_placeholder"))
                            .auto_focus(true)
                            .text_size(px(type_size::BODY))
                            .text_color(palette.ink)
                            .w_full()
                            .px(px(10.0))
                            .py(px(space::SM))
                            .rounded(px(radius::CONTROL))
                            .bg(palette.well)
                            .on_change(move |value: &str| draft_chg.set_note_draft(value))
                            .on_submit(move |_: &str| draft_sub.save_annotation()),
                    ),
            )
            .child(
                view()
                    .w_full()
                    .flex_row()
                    .items_center()
                    .justify_end()
                    .gap(px(space::SM))
                    .child(button::ghost(t!("reader.cancel").to_string(), move || {
                        cancel.close_note_composer()
                    }))
                    .child(button::primary(
                        t!("reader.note_save").to_string(),
                        None,
                        move || save.save_annotation(),
                    )),
            ),
        14.0,
    );

    let panel = view()
        .absolute()
        .top(px(titlebar::inset() + 56.0))
        .right(px(20.0))
        .w(px(360.0_f32.min((window().width.0 - 36.).max(1.))))
        .z_index(121)
        .child(card);
    vec![backdrop, panel]
}

/// Floating in-book full-text search overlay (⌘F).
fn search_overlay(state: AppState) -> Vec<View> {
    if !state.reader_search_open() {
        return Vec::new();
    }
    let palette = palette();
    let dismiss = state.clone();
    let backdrop = view()
        .absolute()
        .inset_0()
        .z_index(120)
        .on_press(move || dismiss.close_reader_search());

    let history = state.clone();
    let query_val = state.clone();
    let query_chg = state.clone();
    let close_btn = state.clone();
    let results_state = state;

    let card = surface::overlay(
        view()
            .w_full()
            .h(px(440.0))
            .flex_col()
            .child(
                view()
                    .w_full()
                    .px(px(space::LG))
                    .pt(px(space::MD))
                    .pb(px(space::SM))
                    .flex_col()
                    .gap(px(space::SM))
                    .child(
                        view()
                            .w_full()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(
                                text(move || {
                                    if history.history_search() {
                                        t!("reader.past")
                                    } else {
                                        t!("reader.search")
                                    }
                                })
                                .role(AccessibilityRole::Header)
                                .accessibility_level(2)
                                .text_size(px(type_size::SUBHEAD))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(palette.ink),
                            )
                            .child(button::icon_button(
                                Glyph::Xmark,
                                t!("reader.cancel").to_string(),
                                move || close_btn.close_reader_search(),
                            )),
                    )
                    .child(
                        input()
                            .value(move || query_val.reader_search_query())
                            .placeholder(t!("reader.search_placeholder"))
                            .auto_focus(true)
                            .text_size(px(type_size::BODY))
                            .text_color(palette.ink)
                            .w_full()
                            .px(px(10.0))
                            .py(px(space::SM))
                            .rounded(px(radius::CONTROL))
                            .bg(palette.well)
                            .on_change(move |value: &str| query_chg.set_reader_search_query(value)),
                    ),
            )
            .child(surface::hairline_h())
            .child(dynamic(move || {
                let p = crate::ui::tokens::palette();
                let query = results_state.reader_search_query();
                let hits = results_state.reader_search_hits();
                if query.trim().is_empty() {
                    return view()
                        .flex_1()
                        .w_full()
                        .items_center()
                        .justify_center()
                        .px(px(space::XL))
                        .child(
                            text(move || t!("reader.search_hint"))
                                .text_size(px(type_size::BODY))
                                .text_color(p.faint),
                        )
                        .into_element();
                }
                if hits.is_empty() {
                    return view()
                        .flex_1()
                        .w_full()
                        .items_center()
                        .justify_center()
                        .px(px(space::XL))
                        .child(
                            text(move || t!("reader.search_empty"))
                                .text_size(px(type_size::BODY))
                                .text_color(p.faint),
                        )
                        .into_element();
                }
                let count = hits.len();
                let mut rows = Vec::with_capacity(count);
                for hit in hits {
                    let jump_state = results_state.clone();
                    let jump_hit = hit.clone();
                    let card_row = view()
                        .w_full()
                        .flex_col()
                        .gap(px(2.0))
                        .px(px(space::MD))
                        .py(px(space::SM))
                        .rounded(px(radius::CONTROL))
                        .bg(p.well)
                        .child(
                            text(hit.chapter_title.clone())
                                .number_of_lines(1)
                                .text_size(px(type_size::CAPTION))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.accent),
                        )
                        .child(
                            text(hit.snippet.clone())
                                .number_of_lines(2)
                                .text_size(px(type_size::BODY))
                                .text_color(p.ink),
                        );
                    rows.push(
                        button::content(
                            hit.snippet.clone(),
                            false,
                            move || jump_state.jump_to_search_hit(&jump_hit),
                            card_row,
                        )
                        .into_element(),
                    );
                }
                view()
                    .flex_1()
                    .w_full()
                    .flex_col()
                    .child(
                        view().px(px(space::LG)).py(px(space::XS)).child(
                            text(t!("reader.search_count", count = count).to_string())
                                .text_size(px(type_size::CAPTION))
                                .text_color(p.faint),
                        ),
                    )
                    .child(
                        scroll().flex_1().child(
                            view()
                                .flex_col()
                                .w_full()
                                .p(px(space::SM))
                                .gap(px(space::XS))
                                .child(rows),
                        ),
                    )
                    .into_element()
            })),
        14.0,
    );

    let panel = view()
        .absolute()
        .top(px(titlebar::inset() + 56.0))
        .right(px(20.0))
        .w(px(368.0_f32.min((window().width.0 - 36.).max(1.))))
        .z_index(121)
        .child(card);
    vec![backdrop, panel]
}

/// Full-screen illustration lightbox with zoom, prev/next navigation, and Escape dismiss.
fn lightbox_overlay(state: AppState) -> Vec<View> {
    let Some(lb) = state.lightbox() else {
        return Vec::new();
    };
    let Some(current) = lb.current().cloned() else {
        return Vec::new();
    };
    let palette = palette();
    let total = lb.len();
    let index = lb.index;
    let zoom = lb.zoom;

    let dismiss = state.clone();
    let prev = state.clone();
    let next = state.clone();
    let zoom_out = state.clone();
    let zoom_reset = state.clone();
    let zoom_in = state.clone();
    let close_btn = state;

    let base_w = (680.0 * zoom).clamp(240.0, 2600.0);
    let base_h = (520.0 * zoom).clamp(200.0, 2000.0);
    let picture = match current {
        LightboxImage::File(path) => image(path.to_string_lossy().into_owned())
            .w(px(base_w))
            .h(px(base_h))
            .object_fit(ResizeMode::Contain),
        LightboxImage::Rgba {
            width,
            height,
            pixels,
        } => {
            let ratio = if height > 0 {
                width as f32 / height as f32
            } else {
                1.0
            };
            let fit_w = if ratio >= 1.0 { base_w } else { base_h * ratio };
            let fit_h = fit_w / ratio.max(0.05);
            image(ImageSrc::rgba(width, height, pixels))
                .w(px(fit_w))
                .h(px(fit_h))
                .object_fit(ResizeMode::Contain)
        }
    };

    let controls = surface::glass_pill(
        view()
            .h(px(40.0))
            .px(px(space::MD))
            .flex_row()
            .items_center()
            .gap(px(space::SM))
            .child(button::icon_button(
                Glyph::ChevronLeft,
                t!("reader.previous_page").to_string(),
                move || prev.lightbox_step(-1),
            ))
            .child(
                text(format!("{} / {}", index + 1, total))
                    .font_family(mono_family())
                    .text_size(px(type_size::CAPTION))
                    .text_color(palette.ink),
            )
            .child(button::icon_button(
                Glyph::ChevronRight,
                t!("reader.next_page").to_string(),
                move || next.lightbox_step(1),
            ))
            .child(surface::hairline_v())
            .child(button::ghost("−".to_string(), move || {
                zoom_out.lightbox_zoom(0.8)
            }))
            .child(button::ghost(format!("{:.0}%", zoom * 100.0), move || {
                zoom_reset.lightbox_reset_zoom()
            }))
            .child(button::ghost("+".to_string(), move || {
                zoom_in.lightbox_zoom(1.25)
            }))
            .child(surface::hairline_v())
            .child(button::icon_button(
                Glyph::Xmark,
                t!("reader.lightbox_close").to_string(),
                move || close_btn.close_lightbox(),
            )),
    );

    let stage = view()
        .absolute()
        .inset_0()
        .z_index(150)
        .bg(scrim())
        .flex_col()
        .items_center()
        .justify_center()
        .on_press(move || dismiss.close_lightbox())
        .child(
            scroll().flex_1().w_full().child(
                view()
                    .w_full()
                    .min_h(px(520.0))
                    .p(px(space::XL))
                    .items_center()
                    .justify_center()
                    .child(
                        view()
                            .rounded(px(radius::SM))
                            .overflow_hidden()
                            .shadow_lg()
                            .child(picture),
                    ),
            ),
        )
        .child(
            view()
                .w_full()
                .flex_none()
                .items_center()
                .justify_center()
                .pb(px(20.0))
                .child(controls),
        );
    vec![stage]
}

/// The chapter list: a floating vibrancy drawer over the page, scrolled to
/// the chapter in front, with tabs for Chapters, Bookmarks, and Notes.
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
    let body_state = state.clone();
    let drawer = surface::overlay(
        view()
            .w_full()
            .h_full()
            .flex_col()
            .child(contents_header(state))
            .child(surface::hairline_h())
            .child(dynamic(move || match body_state.contents_tab() {
                ContentsTab::Chapters => contents_rows(body_state.clone()).into_element(),
                ContentsTab::Bookmarks => bookmarks_rows(body_state.clone()).into_element(),
                ContentsTab::Memory => memory_rows(body_state.clone()).into_element(),
                ContentsTab::Notes => notes_rows(body_state.clone()).into_element(),
            })),
        14.0,
    );
    let panel = view()
        .absolute()
        .top(px(titlebar::inset() + 12.0))
        .left(px(12.0))
        .bottom(px(12.0))
        .w(px(352.0_f32.min((window().width.0 - 24.).max(1.))))
        .z_index(121)
        .child(drawer);
    vec![backdrop, panel]
}

/// The panel's title, how many chapters there are, and remote actions.
fn contents_header(state: AppState) -> impl IntoElement {
    let palette = palette();
    let close = state.clone();
    let counter = state.clone();
    let tabs = state.clone();
    let check = state.clone();
    let download = state.clone();
    let remote = state
        .opened_untracked()
        .is_some_and(|opened| opened.book.format == BookFormat::Web);
    let gallery = state.clone();
    let epub = state
        .opened_untracked()
        .is_some_and(|o| o.book.format == BookFormat::Epub);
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
    } else if epub {
        view().child(button::ghost(
            t!("reader.series_art").to_string(),
            move || gallery.open_series_art(),
        ))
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
        .child(view().pt(px(space::SM)).child(dynamic(move || {
            let active = tabs.contents_tab();
            let bm_count = tabs.bookmarks().len();
            let note_count = tabs.annotations().len();
            let bm_label = if bm_count > 0 {
                format!("{} ({bm_count})", t!("reader.bookmarks"))
            } else {
                t!("reader.bookmarks").to_string()
            };
            let note_label = if note_count > 0 {
                format!("{} ({note_count})", t!("reader.notes"))
            } else {
                t!("reader.notes").to_string()
            };
            let t1 = tabs.clone();
            let t2 = tabs.clone();
            let t3 = tabs.clone();
            let t4 = tabs.clone();
            segmented::group([
                segmented::text_item(
                    t!("reader.contents").to_string(),
                    active == ContentsTab::Chapters,
                    move || t1.set_contents_tab(ContentsTab::Chapters),
                )
                .into_element(),
                segmented::text_item(bm_label, active == ContentsTab::Bookmarks, move || {
                    t2.set_contents_tab(ContentsTab::Bookmarks)
                })
                .into_element(),
                segmented::text_item(note_label, active == ContentsTab::Notes, move || {
                    t3.set_contents_tab(ContentsTab::Notes)
                })
                .into_element(),
                segmented::text_item(
                    t!("memory.title").to_string(),
                    active == ContentsTab::Memory,
                    move || t4.set_contents_tab(ContentsTab::Memory),
                )
                .into_element(),
            ])
        })))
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

/// Saved bookmarks list inside the reader drawer.
fn bookmarks_rows(state: AppState) -> impl IntoElement {
    let palette = palette();
    let marks = state.bookmarks();
    if marks.is_empty() {
        return view()
            .flex_1()
            .w_full()
            .items_center()
            .justify_center()
            .px(px(space::XL))
            .child(
                text(move || t!("reader.bookmarks_empty"))
                    .text_size(px(type_size::BODY))
                    .line_height(px(20.0))
                    .text_color(palette.faint),
            )
            .into_element();
    }
    let opened = state.opened_untracked();
    let mut rows = Vec::with_capacity(marks.len());
    for mark in marks {
        let chapter_title = opened
            .as_ref()
            .and_then(|o| o.chapters.get(mark.chapter))
            .map(|c| c.title.clone())
            .unwrap_or_else(|| format!("{}", mark.chapter + 1));
        let subtitle = match mark.position {
            Position::Page { index } => format!("P.{}", index + 1),
            Position::Text { .. } => mark.label.clone(),
        };
        let jump_state = state.clone();
        let jump_mark = mark.clone();
        let del_state = state.clone();
        let mark_id = mark.id;
        let row = view()
            .w_full()
            .flex_row()
            .items_center()
            .gap(px(space::SM))
            .px(px(space::MD))
            .py(px(space::SM))
            .rounded(px(radius::CONTROL))
            .bg(palette.well)
            .child(
                view()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        text(chapter_title)
                            .number_of_lines(1)
                            .text_size(px(type_size::CAPTION))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(palette.accent),
                    )
                    .child(
                        text(subtitle)
                            .number_of_lines(2)
                            .text_size(px(type_size::BODY))
                            .text_color(palette.ink),
                    ),
            )
            .child(button::icon_button(
                Glyph::Xmark,
                t!("reader.delete_item").to_string(),
                move || del_state.remove_bookmark(mark_id),
            ));
        rows.push(
            button::content(
                mark.label.clone(),
                false,
                move || jump_state.jump_to_bookmark(&jump_mark),
                row,
            )
            .into_element(),
        );
    }
    scroll()
        .flex_1()
        .child(
            view()
                .flex_col()
                .w_full()
                .p(px(space::SM))
                .gap(px(space::SM))
                .child(rows),
        )
        .into_element()
}

/// Saved highlights & notes list inside the reader drawer, with Markdown export.
fn memory_labels() -> [String; 6] {
    [
        t!("memory.people"),
        t!("memory.events"),
        t!("memory.clues"),
        t!("memory.world"),
        t!("memory.links"),
        t!("memory.scene"),
    ]
    .map(|s| s.to_string())
}

fn memory_rows(state: AppState) -> View {
    let p = palette();
    let cards = state.story_cards();
    let linked = if cards
        .iter()
        .any(|(_, a)| crate::memory::scene_key(&a.note).is_some())
    {
        state.adaptations()
    } else {
        std::collections::HashMap::new()
    };
    let labels = memory_labels();
    let query = signal(String::new());
    let timeline = signal(false);
    view()
        .flex_1()
        .min_h(px(0.))
        .flex_col()
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .gap(px(space::XS))
                .p(px(space::SM))
                .child(
                    input()
                        .flex_1()
                        .value(move || query.get())
                        .placeholder(t!("memory.search"))
                        .bg(p.well)
                        .text_color(p.ink)
                        .rounded(px(radius::CONTROL))
                        .p(px(space::SM))
                        .on_change(move |v: &str| query.set(v.to_owned())),
                )
                .child(dynamic(move || {
                    let by_time = timeline.get();
                    button::chip(t!("memory.timeline").to_string(), by_time, move || {
                        timeline.set(!by_time)
                    })
                })),
        )
        .child(dynamic(move || {
            let q = query.get();
            let mut list = view()
                .w_full()
                .flex_col()
                .gap(px(space::MD))
                .p(px(space::MD));
            if !q.is_empty() {
                list = list.child(button::ghost(t!("memory.clear").to_string(), move || {
                    query.set(String::new())
                }));
            }
            let mut visible: Vec<_> = cards
                .iter()
                .filter(|(_, a)| crate::memory::mentions(&a.note, &a.quote, &q))
                .collect();
            if visible.is_empty() {
                list = list.child(
                    text(
                        if cards.is_empty() {
                            t!("memory.hint")
                        } else {
                            t!("memory.empty")
                        }
                        .to_string(),
                    )
                    .text_color(p.muted)
                    .text_size(px(type_size::LABEL)),
                );
            }
            let chronological = timeline.get();
            if !chronological {
                visible.sort_by_key(|(_, a)| crate::memory::split(&a.note).0);
            }
            let mut previous = None;
            for (title, a) in visible {
                let (Some(i), note) = crate::memory::split(&a.note) else {
                    continue;
                };
                if !chronological && previous != Some(i) {
                    previous = Some(i);
                    list = list.child(
                        text(labels[i].clone())
                            .text_color(p.accent)
                            .font_weight(FontWeight::SEMIBOLD),
                    );
                }
                if let Some((from, to)) = crate::memory::relation(&a.note) {
                    let person = |name: &str| {
                        let name = name.to_owned();
                        button::chip(name.clone(), q == name, move || {
                            query.set(name.clone());
                            timeline.set(true);
                        })
                    };
                    list = list.child(
                        view().w_full().child(
                            scroll().horizontal().child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(space::XS))
                                    .child(person(from))
                                    .child(text("→").text_color(p.muted))
                                    .child(person(to)),
                            ),
                        ),
                    );
                }
                let entry = a.clone();
                let jump = state.clone();
                let row = view()
                    .w_full()
                    .p(px(space::SM))
                    .flex_col()
                    .gap(px(4.))
                    .bg(p.well)
                    .rounded(px(radius::CONTROL))
                    .child(
                        text(a.quote.clone())
                            .number_of_lines(2)
                            .text_size(px(type_size::BODY))
                            .text_color(p.ink),
                    )
                    .child(
                        text(note.to_owned())
                            .text_size(px(type_size::LABEL))
                            .text_color(p.muted),
                    )
                    .child(
                        text(format!("{}  ·  {}  ·  {}", labels[i], title, a.chapter + 1))
                            .number_of_lines(1)
                            .text_size(px(type_size::CAPTION))
                            .text_color(p.faint),
                    );
                list = list.child(button::content(
                    a.quote.clone(),
                    false,
                    move || jump.visit_card(&entry),
                    row,
                ));
                if let Some(key) = crate::memory::scene_key(&a.note)
                    && let Some(entries) = linked.get(&key)
                {
                    for (other, location) in entries {
                        let open = state.clone();
                        let target = location.clone();
                        let label = format!("↗ {} · {}", other, location.chapter + 1);
                        list = list.child(button::ghost(label, move || open.visit_card(&target)));
                    }
                }
            }
            view()
                .flex_1()
                .min_h(px(0.))
                .child(scroll().w_full().h_full().child(list))
        }))
}

fn notes_rows(state: AppState) -> impl IntoElement {
    let palette = palette();
    let notes = state.annotations();
    if notes.is_empty() {
        return view()
            .flex_1()
            .w_full()
            .items_center()
            .justify_center()
            .px(px(space::XL))
            .child(
                text(move || t!("reader.notes_empty"))
                    .text_size(px(type_size::BODY))
                    .line_height(px(20.0))
                    .text_color(palette.faint),
            )
            .into_element();
    }
    let opened = state.opened_untracked();
    let export_state = state.clone();
    let mut rows = Vec::with_capacity(notes.len());
    for item in notes {
        let chapter_title = opened
            .as_ref()
            .and_then(|o| o.chapters.get(item.chapter))
            .map(|c| c.title.clone())
            .unwrap_or_else(|| format!("{}", item.chapter + 1));
        let jump_state = state.clone();
        let jump_item = item.clone();
        let del_state = state.clone();
        let note_id = item.id;
        let has_note = !item.note.trim().is_empty();
        let mut body = view()
            .flex_1()
            .min_w(px(0.0))
            .flex_col()
            .gap(px(4.0))
            .child(
                text(chapter_title)
                    .number_of_lines(1)
                    .text_size(px(type_size::CAPTION))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(palette.muted),
            )
            .child(
                text(item.quote.clone())
                    .number_of_lines(3)
                    .text_size(px(type_size::BODY))
                    .line_height(px(19.0))
                    .text_color(palette.ink),
            );
        if has_note {
            body = body.child(
                text(item.note.clone())
                    .number_of_lines(3)
                    .text_size(px(type_size::LABEL))
                    .text_color(palette.muted),
            );
        }
        let card = view()
            .w_full()
            .flex_row()
            .items_start()
            .gap(px(space::SM))
            .px(px(space::MD))
            .py(px(space::SM))
            .rounded(px(radius::CONTROL))
            .bg(highlight_tint(item.color))
            .child(
                view()
                    .w(px(3.0))
                    .h(px(36.0))
                    .rounded(px(2.0))
                    .bg(highlight_swatch(item.color)),
            )
            .child(body)
            .child(button::icon_button(
                Glyph::Xmark,
                t!("reader.delete_item").to_string(),
                move || del_state.remove_annotation(note_id),
            ));
        rows.push(
            button::content(
                item.quote.clone(),
                false,
                move || jump_state.jump_to_annotation(&jump_item),
                card,
            )
            .into_element(),
        );
    }
    view()
        .flex_1()
        .w_full()
        .flex_col()
        .child(
            view()
                .w_full()
                .px(px(space::MD))
                .py(px(space::SM))
                .flex_row()
                .justify_end()
                .child(button::secondary(
                    t!("reader.export_notes").to_string(),
                    None,
                    move || export_state.export_book_notes(),
                )),
        )
        .child(surface::hairline_h())
        .child(
            scroll().flex_1().child(
                view()
                    .flex_col()
                    .w_full()
                    .p(px(space::SM))
                    .gap(px(space::SM))
                    .child(rows),
            ),
        )
        .into_element()
}

/// The bottom floating Liquid Glass HUD pill: turning pages, and the keys or
/// comic controls that go with them.
fn footer(state: AppState) -> impl IntoElement {
    let previous = state.clone();
    let middle = state.clone();
    let next = state.clone();
    let hint = state;
    let paging =
        !hint.current_has_images() && (!hint.current_is_comic() || window().width.0 >= 620.);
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
    #[cfg(target_os = "macos")]
    if state.speaking() {
        return view().child(button::chip(
            t!("reader.stop_voice").to_string(),
            true,
            move || state.toggle_speech(),
        ));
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
    if window().width.0 < 620. {
        return view();
    }
    view().child(
        text(move || t!("reader.keys"))
            .text_size(px(type_size::LABEL))
            .text_color(palette.faint),
    )
}

/// Floating Apple-style AI assistant popover anchored below the top-right `AI` chip.
fn ai_popover_overlay(state: AppState) -> View {
    let _ = state.language();
    if !state.ai_panel_open() {
        return view();
    }
    let palette = palette();
    let config = state.ai_config();
    let is_comic = state.current_is_comic();
    let busy = state.ai_busy();
    let error = state.ai_error();
    let close_bg = state.clone();
    let open_settings = state.clone();

    let mut card = view()
        .w(px(340.0_f32.min((window().width.0 - 36.).max(1.))))
        .rounded(px(radius::CARD))
        .bg(palette.card)
        .border_1()
        .border_color(palette.line)
        .shadow(card_shadow())
        .p(px(space::MD))
        .flex_col()
        .gap(px(space::MD))
        .on_press(|| {});

    // Header row: title + model settings button
    card = card.child(
        view()
            .w_full()
            .flex_row()
            .items_center()
            .justify_between()
            .child(
                view()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        text(t!("ai.panel_title").to_string())
                            .text_size(px(type_size::SUBHEAD))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(palette.ink),
                    )
                    .child(
                        text(format!(
                            "{} · {}",
                            config.preset.label(),
                            if is_comic {
                                config.vision_model.clone()
                            } else {
                                config.text_model.clone()
                            }
                        ))
                        .number_of_lines(1)
                        .text_size(px(type_size::CAPTION))
                        .font_family(mono_family())
                        .text_color(palette.faint),
                    ),
            )
            .child(button::ghost(
                t!("ai.configure_models").to_string(),
                move || open_settings.open_ai_settings(),
            )),
    );

    card = card.child(surface::hairline_h());

    if is_comic {
        let page_idx = state.comic().page;
        let has_bubbles = state.comic_has_bubbles(page_idx);
        let peeking = state.comic_peek_original();
        let translate = state.clone();
        let retranslate = state.clone();
        let peek = state.clone();

        card = card
            .child(
                view()
                    .w_full()
                    .flex_row()
                    .items_center()
                    .gap(px(space::SM))
                    .child(view().flex_1().child(button::primary(
                        if busy {
                            t!("ai.translating").to_string()
                        } else if has_bubbles {
                            t!("ai.retranslate_page").to_string()
                        } else {
                            t!("ai.translate_page").to_string()
                        },
                        None,
                        move || {
                            if !busy {
                                translate.translate_current_comic_page(has_bubbles);
                            }
                        },
                    )))
                    .child(dynamic(move || {
                        if !has_bubbles {
                            return view().into_element();
                        }
                        let p = peek.clone();
                        button::chip(t!("ai.peek_original").to_string(), peeking, move || {
                            p.toggle_comic_peek_original()
                        })
                        .into_element()
                    })),
            )
            .child(
                text(t!("ai.comic_hint").to_string())
                    .text_size(px(type_size::CAPTION))
                    .text_color(palette.muted),
            );
        let _ = retranslate;
    } else {
        // Novel mode switcher: Off / Bilingual / Replace
        let mode = state.translation_mode();
        let set_mode = state.clone();
        let has_cache = state.translated_chapter().is_some();
        let translate = state.clone();
        let recap = state.clone();

        card = card
            .child(
                view()
                    .w_full()
                    .flex_col()
                    .gap(px(space::XS))
                    .child(
                        text(t!("ai.display_mode").to_string())
                            .text_size(px(type_size::CAPTION))
                            .text_color(palette.muted),
                    )
                    .child(segmented::group(
                        [
                            (TranslationDisplayMode::Off, t!("ai.mode_off").to_string()),
                            (
                                TranslationDisplayMode::Bilingual,
                                t!("ai.mode_bilingual").to_string(),
                            ),
                            (
                                TranslationDisplayMode::Replace,
                                t!("ai.mode_replace").to_string(),
                            ),
                        ]
                        .into_iter()
                        .map(|(choice, label)| {
                            let pick = set_mode.clone();
                            segmented::text_item(label, mode == choice, move || {
                                pick.set_translation_mode(choice);
                            })
                            .into_element()
                        }),
                    )),
            )
            .child(
                view()
                    .w_full()
                    .flex_row()
                    .items_center()
                    .gap(px(space::SM))
                    .child(view().flex_1().child(button::primary(
                        if busy {
                            t!("ai.translating").to_string()
                        } else if has_cache {
                            t!("ai.retranslate_chapter").to_string()
                        } else {
                            t!("ai.translate_chapter").to_string()
                        },
                        None,
                        move || {
                            if !busy {
                                translate.translate_current_chapter(has_cache);
                            }
                        },
                    )))
                    .child(button::ghost(
                        t!("ai.recap_button").to_string(),
                        move || {
                            if !busy {
                                recap.generate_book_recap();
                            }
                        },
                    )),
            );
        if state.can_prefetch() && !busy {
            let prepare = state.clone();
            card = card.child(button::ghost(
                t!("ai.prepare_next").to_string(),
                move || prepare.pretranslate_next(),
            ));
        }
    }

    if let Some(err) = error {
        card = card.child(
            view()
                .w_full()
                .p(px(space::SM))
                .rounded(px(radius::SM))
                .bg(palette.well)
                .child(
                    text(err)
                        .text_size(px(type_size::CAPTION))
                        .text_color(palette.accent),
                ),
        );
    }

    // Per-book mandatory glossary section
    let glossary = state.book_glossary();
    let src_val = state.clone();
    let src_chg = state.clone();
    let dst_val = state.clone();
    let dst_chg = state.clone();
    let add_term = state.clone();

    let mut glossary_col = view()
        .w_full()
        .flex_col()
        .gap(px(space::XS))
        .child(surface::hairline_h())
        .child(
            text(t!("ai.glossary_title").to_string())
                .text_size(px(type_size::CAPTION))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(palette.muted),
        )
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .gap(px(space::XS))
                .child(
                    input()
                        .value(move || src_val.glossary_src_input())
                        .placeholder(t!("ai.glossary_source"))
                        .text_size(px(type_size::CAPTION))
                        .text_color(palette.ink)
                        .flex_1()
                        .px(px(8.0))
                        .py(px(6.0))
                        .rounded(px(radius::CONTROL))
                        .bg(palette.well)
                        .on_change(move |v: &str| src_chg.set_glossary_src_input(v.to_owned())),
                )
                .child(
                    input()
                        .value(move || dst_val.glossary_dst_input())
                        .placeholder(t!("ai.glossary_target"))
                        .text_size(px(type_size::CAPTION))
                        .text_color(palette.ink)
                        .flex_1()
                        .px(px(8.0))
                        .py(px(6.0))
                        .rounded(px(radius::CONTROL))
                        .bg(palette.well)
                        .on_change(move |v: &str| dst_chg.set_glossary_dst_input(v.to_owned())),
                )
                .child(button::chip(
                    t!("ai.glossary_add").to_string(),
                    false,
                    move || add_term.add_glossary_term(),
                )),
        );

    if !glossary.is_empty() {
        let mut list = view().w_full().flex_col().gap(px(4.0));
        for entry in glossary.into_iter().take(6) {
            let rm_state = state.clone();
            let src_key = entry.source_term.clone();
            list = list.child(
                view()
                    .w_full()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .px(px(8.0))
                    .py(px(4.0))
                    .rounded(px(radius::SM))
                    .bg(palette.well)
                    .child(
                        text(format!("{} → {}", entry.source_term, entry.target_term))
                            .number_of_lines(1)
                            .text_size(px(type_size::CAPTION))
                            .text_color(palette.ink),
                    )
                    .child(button::icon_button(
                        Glyph::Xmark,
                        t!("ai.glossary_remove").to_string(),
                        move || rm_state.remove_glossary_term(src_key.clone()),
                    )),
            );
        }
        glossary_col = glossary_col.child(list);
    }

    card = card.child(glossary_col);

    view()
        .absolute()
        .inset_0()
        .z_index(120)
        .on_press(move || close_bg.close_ai_panel())
        .child(
            view()
                .absolute()
                .top(px(titlebar::inset() + 52.0))
                .right(px(16.0))
                .max_h(px(
                    (window().height.0 - titlebar::inset() - 76.).clamp(80., 580.)
                ))
                .child(
                    scroll()
                        .w(px(340.0_f32.min((window().width.0 - 36.).max(1.))))
                        .child(card),
                ),
        )
}

fn closing_page(state: AppState) -> View {
    if !state.ending_open() {
        return view();
    }
    let Some(opened) = state.opened() else {
        return view();
    };
    let stats = state.reading_stats(Some(&opened.book.id));
    let p = palette();
    let dismiss = state.clone();
    let home = state.clone();
    let reflect = state.clone();
    let mut actions = (if window().width.0 < 460. {
        view().flex_col()
    } else {
        view().flex_row()
    })
    .gap(px(space::SM))
    .items_center()
    .child(button::ghost(t!("reader.library").to_string(), move || {
        home.close()
    }));
    if !state.current_has_images() {
        actions = actions.child(button::secondary(
            t!("reader.reflect").to_string(),
            None,
            move || reflect.reflect(),
        ));
    }
    if let Some(book) = state.next_book() {
        let next = state.clone();
        actions = actions.child(button::primary(
            t!("reader.next_volume").to_string(),
            None,
            move || {
                next.close();
                next.open(book.id.clone());
            },
        ));
    }
    view()
        .absolute()
        .inset_0()
        .z_index(155)
        .bg(scrim())
        .items_center()
        .justify_center()
        .child(
            view()
                .w_full()
                .max_w(px(440.0_f32.min((window().width.0 - 24.).max(1.))))
                .rounded(px(radius::CARD))
                .bg(p.card)
                .p(px(space::XL))
                .flex_col()
                .items_center()
                .gap(px(space::LG))
                .child(
                    view()
                        .w_full()
                        .flex_row()
                        .justify_end()
                        .child(button::icon_button(
                            Glyph::Xmark,
                            t!("reader.cancel").to_string(),
                            move || dismiss.dismiss_ending(),
                        )),
                )
                .child(
                    text(t!("reader.finished").to_string())
                        .text_color(p.muted)
                        .text_size(px(type_size::LABEL)),
                )
                .child(
                    text(opened.book.title)
                        .font_family(book_family())
                        .number_of_lines(2)
                        .text_size(px(24.))
                        .text_color(p.ink),
                )
                .child(
                    text(
                        t!(
                            "reader.closing_counts",
                            marks = state.bookmarks().len(),
                            notes = state.annotations().len()
                        )
                        .to_string(),
                    )
                    .text_color(p.muted)
                    .text_size(px(type_size::LABEL)),
                )
                .child(
                    text(
                        t!(
                            "reader.history",
                            days = stats.days,
                            sessions = stats.sessions,
                            minutes = stats.minutes
                        )
                        .to_string(),
                    )
                    .text_color(p.muted)
                    .text_size(px(type_size::LABEL)),
                )
                .child(surface::hairline_h())
                .child(actions),
        )
}

/// Modal showing a spoiler-free story recap strictly bounded to read chapters.
fn ai_recap_overlay(state: AppState) -> View {
    let _ = state.language();
    if !state.ai_recap_open() {
        return view();
    }
    let palette = palette();
    let close_bg = state.clone();
    let close_btn = state.clone();
    let busy = state.ai_busy();
    let study = state.studying();
    let save = state.clone();
    let recap_text = state.ai_recap_text();
    let error = state.ai_error();

    let body = if busy {
        view().w_full().py(px(space::XL)).items_center().child(
            text(if study {
                t!("ai.studying").to_string()
            } else {
                t!("ai.recap_generating").to_string()
            })
            .text_size(px(type_size::BODY))
            .text_color(palette.muted),
        )
    } else if let Some(err) = error {
        view().w_full().py(px(space::MD)).child(
            text(err)
                .text_size(px(type_size::BODY))
                .text_color(palette.accent),
        )
    } else if let Some(summary) = recap_text {
        view().w_full().max_h(px(360.0)).child(
            scroll().w_full().child(
                text(summary)
                    .text_size(px(type_size::BODY))
                    .line_height(px(22.0))
                    .text_color(palette.ink),
            ),
        )
    } else {
        view()
    };

    view()
        .absolute()
        .inset_0()
        .z_index(140)
        .bg(scrim())
        .items_center()
        .justify_center()
        .on_press(move || close_bg.close_ai_recap())
        .child(
            view()
                .w(px(500.0_f32.min((window().width.0 - 24.).max(1.))))
                .max_w(px(540.0))
                .rounded(px(radius::CARD))
                .bg(palette.card)
                .border_1()
                .border_color(palette.line)
                .shadow(card_shadow())
                .p(px(space::LG))
                .flex_col()
                .gap(px(space::MD))
                .on_press(|| {})
                .child(
                    view()
                        .w_full()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            view()
                                .flex_col()
                                .gap(px(2.0))
                                .child(
                                    text(if study {
                                        t!("ai.study").to_string()
                                    } else {
                                        t!("ai.recap_title").to_string()
                                    })
                                    .role(AccessibilityRole::Header)
                                    .accessibility_level(2)
                                    .text_size(px(type_size::SUBHEAD))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(palette.ink),
                                )
                                .child(
                                    text(if study {
                                        t!("ai.study_hint").to_string()
                                    } else {
                                        t!("ai.recap_subtitle").to_string()
                                    })
                                    .text_size(px(type_size::CAPTION))
                                    .text_color(palette.muted),
                                ),
                        )
                        .child(button::icon_button(
                            Glyph::Xmark,
                            t!("settings.close").to_string(),
                            move || close_btn.close_ai_recap(),
                        )),
                )
                .child(surface::hairline_h())
                .child(if study && state.ai_recap_text().is_some() {
                    view().child(button::secondary(
                        t!("reader.selection_note").to_string(),
                        None,
                        move || save.save_explanation(),
                    ))
                } else {
                    view()
                })
                .child(body),
        )
}

#[cfg(test)]
mod layout_tests {
    use super::*;
    #[test]
    fn facing_pages_cover_each_line_once_and_collapse_on_compact_windows() {
        assert_eq!(column_count(true, 839.), 1);
        assert_eq!(column_count(true, 1000.), 2);
        assert_eq!(column_count(false, 1280.), 1);
        assert_eq!(column_window(0, 32, 2, 1), (16, 16));
        assert_eq!(column_window(1, 32, 2, 0), (32, 16));
        assert_eq!(column_window(1, 16, 1, 0), (16, 16));
    }
}
