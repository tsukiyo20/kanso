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

mod ai;
mod contents;
mod overlays;
mod rich;
#[cfg(test)]
mod tests;

use kanso_ai::{TranslationDisplayMode, build_bilingual_text};
use kanso_formats::{ChapterBody, FootnoteRef, TextStyleRun};
use nsh_core::prelude::*;

use crate::preferences::LineSpacing;
use crate::state::AppState;
use crate::theme::book_family;
use crate::ui::button;
use crate::ui::icon::{Glyph, icon};
use crate::ui::surface;
use crate::ui::titlebar;
use crate::ui::tokens::{
    accent_tint, bookmark_tint, card_shadow, clear, highlight_swatch, highlight_tint, mono_family,
    overlay_surface, palette, radius, reader_paper_colors, scrim, space, type_size,
};

use ai::{ai_popover_overlay, ai_recap_overlay};
use contents::contents_overlay;
use overlays::{
    adaptation_compare_overlay, comic_selection_bar_overlay, footnote_popover_overlay,
    lightbox_overlay, note_composer_overlay, note_preview_overlay, search_overlay,
    selection_bar_overlay, typography_overlay,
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
    let footnote_state = state.clone();
    let compare_state = state.clone();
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
        .child(dynamic(move || {
            footnote_popover_overlay(footnote_state.clone())
        }))
        .child(dynamic(move || {
            adaptation_compare_overlay(compare_state.clone())
        }))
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
    let compare = state.clone();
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
                .child(view().flex_1().h_full().window_drag(true))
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
                            if compare.adaptations().is_empty() {
                                return view().into_element();
                            }
                            let toggle = compare.clone();
                            button::chip(
                                t!("reader.compare").to_string(),
                                compare.compare_open(),
                                move || toggle.toggle_compare(),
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
fn vertical_page(
    state: AppState,
    body: &str,
    ink: AdaptiveColor,
    muted: AdaptiveColor,
    width: f32,
    height: f32,
) -> View {
    let size = state.reader_font_size();
    let show_ruby = state.ruby();
    let pitch = line_height_for(size, state.reader_spacing());
    let stride = (size * 1.28).ceil();
    let rows = ((height - 2. * (SHEET_MARGIN_Y + SHEET_PADDING_Y) - HEADER_HEIGHT - FOOTER_HEIGHT)
        / stride)
        .floor()
        .max(4.) as usize;
    let capacity = ((width - 2. * SHEET_PADDING_X) / pitch).floor().max(1.) as usize;
    let columns = crate::vertical::columns_with_ruby(body, rows, show_ruby);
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
    let family = crate::theme::prose_family(&state.reader_family());
    let ruby_size = (size * 0.44).clamp(8.5, 11.5);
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
        let mut col = view()
            .w(px(pitch))
            .flex_none()
            .relative()
            .items_center()
            .child(
                text(c.text.clone())
                    .w_full()
                    .text_center()
                    .text_size(px(size))
                    .line_height(px(stride))
                    .text_color(ink)
                    .font_family(family.clone()),
            );
        for note in &c.rubies {
            let count = note.reading.lines().count().max(1) as f32;
            let span_h = note.span as f32 * stride;
            let ruby_lh = (span_h / count).clamp(ruby_size, ruby_size * 1.35);
            col = col.child(
                view()
                    .absolute()
                    .right(px(-1.0))
                    .top(px(note.row as f32 * stride))
                    .w(px(ruby_size + 3.0))
                    .pointer_events(PointerEvents::None)
                    .items_center()
                    .child(
                        text(note.reading.clone())
                            .text_center()
                            .text_size(px(ruby_size))
                            .line_height(px(ruby_lh))
                            .text_color(muted)
                            .font_family(family.clone()),
                    ),
            );
        }
        page = page.child(col);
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
    let raw_heading = chapter
        .as_ref()
        .map_or_else(String::new, |chapter| chapter.title.clone());
    let heading = if state.translation_mode() == TranslationDisplayMode::Off {
        state.script().convert(&raw_heading)
    } else {
        raw_heading
    };
    let epub_art_count = chapter
        .as_ref()
        .map_or(0, |chapter| chapter.epub_images.len());
    let chapter_styles = chapter
        .as_ref()
        .map(|c| c.styles.clone())
        .unwrap_or_default();
    let chapter_footnotes = chapter
        .as_ref()
        .map(|c| c.footnotes.clone())
        .unwrap_or_default();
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
            let (displayed, styles, footnotes) = match (mode, state.translated_chapter()) {
                (TranslationDisplayMode::Bilingual, Some(translated)) => (
                    build_bilingual_text(&body, &translated),
                    Vec::new(),
                    Vec::new(),
                ),
                (TranslationDisplayMode::Replace, Some(translated)) => {
                    (translated, Vec::new(), Vec::new())
                }
                _ => (
                    state.display_source(body),
                    chapter_styles,
                    chapter_footnotes,
                ),
            };
            if state.vertical() {
                vertical_page(
                    state.clone(),
                    &displayed,
                    prose_ink,
                    paper_muted,
                    measure,
                    height,
                )
            } else if column_count(state.facing(), measure) == 2 {
                let w = (measure - 2. * SHEET_PADDING_X - FACING_GUTTER) * 0.5;
                let pane = |n| {
                    view().w(px(w)).flex_none().child(text_column(
                        state.clone(),
                        displayed.clone(),
                        &styles,
                        &footnotes,
                        prose_ink,
                        paper_muted,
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
                    &styles,
                    &footnotes,
                    prose_ink,
                    paper_muted,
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
#[allow(clippy::too_many_arguments)]
fn text_column(
    state: AppState,
    body: String,
    styles: &[TextStyleRun],
    footnotes: &[FootnoteRef],
    ink: AdaptiveColor,
    paper_muted: AdaptiveColor,
    measure: f32,
    (column, columns): (usize, usize),
) -> View {
    let font_size = state.reader_font_size();
    let show_ruby = state.ruby();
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
    let prose_state = state.clone();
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
                    let speaking = bg_state.current_speaking_rects();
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
                    for rect in speaking {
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
                    rich::prose_text(
                        prose_state,
                        body,
                        styles,
                        footnotes,
                        show_ruby,
                        font_size,
                        paper_muted,
                    )
                    .font_family(family)
                    .text_size(px(font_size))
                    .line_height(px(line_height))
                    .text_indent(px(indent))
                    .text_justify()
                    .text_color(ink)
                    .on_text_layout(
                        move |geometry: &nsh_core::TextGeometry| {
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
                        },
                    ),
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
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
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
