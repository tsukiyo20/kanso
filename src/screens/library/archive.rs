//! Physical 3D archive shelf stage, scrubber, and live inspection strip.

use kanso_core::{Book, ReadingProgress};
use nsh_core::prelude::*;

use crate::state::AppState;
use crate::ui::button;
use crate::ui::icon::Glyph;
use crate::ui::surface;
use crate::ui::tokens::{display_family, mono_family, palette, space, type_size};
use crate::widgets::shelf::archive_bank;

use super::{
    ARCHIVE_COMPACT_MAX_WIDTH, ARCHIVE_MAX_WIDTH, Layout, author_line, chapter_line, empty_state,
    is_web, meta_line, progress_fraction, summary_line, when_line,
};

// ---------------------------------------------------------------------------
// archive shelf

pub(super) fn archive_body(state: AppState, layout: Layout) -> View {
    // The canvas surfaces are theme samples, not adaptive colors; rebuild
    // the stage when the light changes.
    let _appearance = state.appearance();
    let books = state.visible_books();
    let all = state.library_len();
    if all == 0 || books.is_empty() {
        return empty_state(state, layout, all == 0);
    }
    // The stage is built once per book list. The native scroll owns the
    // selected position, so only the detail below follows `selected`; a
    // scroll must not rebuild (and reset) the stage.
    let selected = state.selected_index_untracked();
    // The shelf's live index: it follows the bank at every detent, while the
    // store is written only when a gesture settles. The header and the note
    // read this one signal, so they never disagree with the pulled volume.
    let shelf_index = signal(selected);
    let stage_height = if layout.compact { 350.0 } else { 416.0 };
    let body = view()
        .w_full()
        .flex_col()
        .px(px(layout.margin))
        .pt(px(if layout.compact { 12.0 } else { 18.0 }))
        .pb(px(28.0))
        .child(archive_stage(
            state.clone(),
            &books,
            selected,
            shelf_index,
            layout.content,
            stage_height,
        ))
        .child(dynamic({
            let state = state;
            move || archive_detail_live(state.clone(), layout, shelf_index)
        }));
    view()
        .flex_1()
        .w_full()
        .min_h(px(0.0))
        .child(scroll().flex_1().w_full().child(body))
}

/// The selected volume's note, rebuilt when the shelf comes to rest on a
/// different book. Kept out of the stage so scrolling never resets it.
fn archive_detail_live(state: AppState, layout: Layout, active: Signal<usize>) -> View {
    let books = state.visible_books();
    let selected = active.get();
    let Some(book) = books.get(selected).cloned() else {
        return view();
    };
    let progress = state.progress(&book.id);
    archive_detail(state, layout, book, progress, selected, books.len())
}

fn archive_stage(
    state: AppState,
    books: &[Book],
    selected: usize,
    active: Signal<usize>,
    width: f32,
    height: f32,
) -> View {
    let palette = palette();
    let web = books.iter().filter(|book| is_web(book)).count();
    let local = books.len().saturating_sub(web);
    let count = books.len();
    let shelf_width = width.min(if height < 400.0 {
        ARCHIVE_COMPACT_MAX_WIDTH
    } else {
        ARCHIVE_MAX_WIDTH
    });
    // Keep the extracted volumes clear of both control rows.
    let bank_height = height - 68.;
    let stage_ref = element_ref();
    let prev_state = state.clone();
    let next_state = state.clone();
    let scrubber_state = state.clone();
    view()
        .w(px(width))
        .h(px(height))
        .flex_none()
        .relative()
        .bg(palette.paper)
        .child(
            view()
                .absolute()
                .left(px(0.0))
                .right(px(0.0))
                .bottom(px(0.0))
                .z_index(81)
                .child(surface::hairline_h()),
        )
        .child(
            view()
                .absolute()
                .left(px(0.0))
                .right(px(0.0))
                .top(px(0.0))
                .z_index(80)
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            view()
                                .w(px(6.0))
                                .h(px(6.0))
                                .rounded_full()
                                .bg(palette.accent)
                                .flex_none(),
                        )
                        .child(
                            text(format!("{} / {:02}", t!("library.archive_shelf"), count))
                                .role(AccessibilityRole::Header)
                                .accessibility_level(2)
                                .text_size(px(type_size::LABEL))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(palette.faint),
                        ),
                )
                .child(
                    text(move || format!("{:02} / {:02}", active.get() + 1, count))
                        .font_family(mono_family())
                        .text_size(px(type_size::CAPTION))
                        .text_color(palette.faint),
                ),
        )
        .child(
            view()
                .absolute()
                .left(px(0.))
                .right(px(0.))
                .top(px(22.))
                .items_center()
                .justify_center()
                .child(
                    view()
                        .element_ref(&stage_ref)
                        .w(px(shelf_width))
                        .h(px(bank_height))
                        .relative()
                        .child(archive_bank(
                            state,
                            books,
                            selected,
                            active,
                            stage_ref,
                            shelf_width,
                            bank_height,
                        )),
                ),
        )
        .child(dynamic(move || {
            if count <= 1 || active.get() == 0 {
                return view();
            }
            let step = prev_state.clone();
            view()
                .absolute()
                .left(px(4.0))
                .top(px(height * 0.5 - 18.0))
                .z_index(82)
                .child(surface::glass_pill(view().p(px(2.0)).child(
                    button::icon_button(
                        Glyph::ChevronLeft,
                        t!("library.previous").to_string(),
                        move || step.select_relative(-1),
                    ),
                )))
        }))
        .child(dynamic(move || {
            if count <= 1 || active.get() + 1 >= count {
                return view();
            }
            let step = next_state.clone();
            view()
                .absolute()
                .right(px(4.0))
                .top(px(height * 0.5 - 18.0))
                .z_index(82)
                .child(surface::glass_pill(view().p(px(2.0)).child(
                    button::icon_button(
                        Glyph::ChevronRight,
                        t!("library.next").to_string(),
                        move || step.select_relative(1),
                    ),
                )))
        }))
        .child(
            view()
                .absolute()
                .left(px(0.0))
                .right(px(0.0))
                .bottom(px(8.0))
                .z_index(80)
                .flex_row()
                .items_end()
                .justify_between()
                .child(
                    view()
                        .flex_col()
                        .gap(px(3.0))
                        .child(
                            text(format!("NO.{:03}—{:03}", 1, count))
                                .font_family(mono_family())
                                .text_size(px(type_size::CAPTION))
                                .letter_spacing(px(0.8))
                                .text_color(palette.faint),
                        )
                        .child(
                            text(t!("library.local_web", local = local, web = web))
                                .text_size(px(type_size::CAPTION))
                                .text_color(palette.faint),
                        ),
                )
                .child(dynamic(move || {
                    shelf_scrubber(scrubber_state.clone(), count, active.get())
                }))
                .child(
                    view()
                        .flex_col()
                        .items_end()
                        .gap(px(3.0))
                        .child(
                            text("←  →")
                                .font_family(mono_family())
                                .text_size(px(type_size::CAPTION))
                                .letter_spacing(px(1.0))
                                .text_color(palette.faint),
                        )
                        .child(
                            text(move || {
                                format!("{} {:02}", t!("library.selected"), active.get() + 1)
                            })
                            .text_size(px(type_size::CAPTION))
                            .text_color(palette.faint),
                        ),
                ),
        )
}

/// Interactive bottom indicator for the finite shelf: clickable capsule dots
/// for small collections, or a proportional Apple progress pill for large ones.
fn shelf_scrubber(state: AppState, count: usize, active: usize) -> View {
    if count <= 1 {
        return view();
    }
    let palette = palette();
    if count <= 16 {
        let mut dots = view().flex_row().items_center().gap(px(5.0)).pb(px(4.0));
        for index in 0..count {
            let pick = state.clone();
            let current = index == active;
            let dot = view().px(px(2.0)).py(px(4.0)).child(
                view()
                    .w(px(if current { 18.0 } else { 6.0 }))
                    .h(px(6.0))
                    .rounded_full()
                    .bg(if current {
                        palette.accent
                    } else {
                        palette.line_strong
                    }),
            );
            dots = dots.child(button::content(
                format!("{:02} / {:02}", index + 1, count),
                current,
                move || pick.select(index),
                dot,
            ));
        }
        return dots;
    }
    let track_w = 160.0_f32;
    let thumb_w = (track_w / count as f32).clamp(18.0, 44.0);
    let ratio = active as f32 / (count - 1).max(1) as f32;
    let offset = ratio * (track_w - thumb_w);
    view().pb(px(6.0)).child(
        view()
            .w(px(track_w))
            .h(px(4.0))
            .rounded_full()
            .bg(palette.well)
            .relative()
            .overflow_hidden()
            .child(
                view()
                    .absolute()
                    .left(px(offset))
                    .top(px(0.0))
                    .w(px(thumb_w))
                    .h_full()
                    .rounded_full()
                    .bg(palette.accent),
            ),
    )
}

fn archive_detail(
    state: AppState,
    layout: Layout,
    book: Book,
    progress: Option<ReadingProgress>,
    selected: usize,
    total: usize,
) -> View {
    let palette = palette();
    let excerpt = state.excerpt(&book);
    let fraction = state
        .resume_fraction(&book.id)
        .unwrap_or_else(|| progress_fraction(&book, progress.as_ref()));
    let percent = (fraction * 100.0).round() as i32;
    let started = progress.is_some();
    let chapter = chapter_line(&book, progress.as_ref());
    let when = when_line(&book, progress.as_ref());
    let author = author_line(&book);
    let meta = meta_line(&book);
    let summary = summary_line(&book);
    let open = state.clone();
    let details = state.clone();
    let id = book.id.clone();
    let upnext = archive_upnext(state, &book, progress);
    let right_upnext = if layout.height >= 900.0 {
        upnext.clone()
    } else {
        Vec::new()
    };

    // Three columns need 864 points of content. A tighter page stacks the
    // note under the title instead of letting the action row run off the
    // window; the page already scrolls.
    if layout.compact || layout.tight() {
        let mut column = view()
            .w_full()
            .flex_col()
            .pt(px(22.0))
            .child(archive_detail_title(
                &book, author, meta, selected, total, true,
            ))
            .child(
                text(summary)
                    .number_of_lines(3)
                    .mt(px(17.0))
                    .text_size(px(type_size::BODY))
                    .line_height(px(20.0))
                    .text_color(palette.muted),
            );
        if let Some(excerpt) = excerpt {
            column = column.child(
                text(format!("“{}”", excerpt.text))
                    .number_of_lines(3)
                    .mt(px(17.0))
                    .font_family(display_family())
                    .text_size(px(type_size::TITLE))
                    .line_height(px(28.0))
                    .text_color(palette.ink),
            );
        }
        column = column.child(archive_place(
            &book, progress, chapter, when, percent, started, open, details, id, upnext, true,
        ));
        return detail_motion(column);
    }

    let place_width = if layout.content >= 1050.0 {
        320.0
    } else {
        280.0
    };
    let title_width = if layout.content >= 1050.0 {
        330.0
    } else {
        280.0
    };
    let gap = if layout.content >= 1050.0 { 46.0 } else { 32.0 };
    let copy_width = (layout.content - title_width - place_width - gap * 2.0).max(240.0);
    let row = view()
        .w_full()
        .pt(px(space::XL))
        .flex_row()
        .items_start()
        .gap(px(gap))
        .child(
            view()
                .w(px(title_width))
                .flex_none()
                .child(archive_detail_title(
                    &book, author, meta, selected, total, false,
                )),
        )
        .child(
            view()
                .w(px(copy_width))
                .min_w(px(0.0))
                .flex_col()
                .child(
                    text(summary)
                        .number_of_lines(3)
                        .text_size(px(type_size::CONTROL))
                        .line_height(px(23.0))
                        .text_color(palette.muted),
                )
                .child(if let Some(excerpt) = excerpt {
                    text(format!("“{}”", excerpt.text))
                        .number_of_lines(2)
                        .mt(px(22.0))
                        .font_family(display_family())
                        .text_size(px(20.0))
                        .line_height(px(33.0))
                        .text_color(palette.ink)
                        .into_element()
                } else {
                    view().into_element()
                }),
        )
        .child(view().w(px(place_width)).flex_none().child(archive_place(
            &book,
            progress,
            chapter,
            when,
            percent,
            started,
            open,
            details,
            id,
            right_upnext,
            false,
        )));
    let mut detail = view().w_full().child(row);
    if layout.height < 900.0 && !upnext.is_empty() {
        detail = detail.child(upnext_strip(&upnext, palette));
    }
    detail_motion(detail)
}

/// A new selected volume fades up with its note instead of replacing the
/// previous note between frames. The motion is created with the detail, so
/// it plays once per selection and obeys reduced motion natively.
fn detail_motion(detail: View) -> View {
    let reveal = motion().entering(
        MotionPreset::FadeInUp
            .spec()
            .timing(|_| KeyframeTiming::new(220.0)),
    );
    detail.bind_motion(&reveal)
}

fn upnext_strip(entries: &[(String, usize)], palette: crate::theme::Palette) -> View {
    let mut row = view().flex_row().items_center().gap(px(20.0));
    for (title, number) in entries.iter().take(3) {
        row = row.child(
            view()
                .flex_row()
                .items_baseline()
                .gap(px(6.0))
                .min_w(px(0.0))
                .child(
                    text(format!("{number:02}"))
                        .font_family(mono_family())
                        .text_size(px(type_size::CAPTION))
                        .text_color(palette.faint),
                )
                .child(
                    text(title.clone())
                        .number_of_lines(1)
                        .text_size(px(type_size::CAPTION))
                        .text_color(palette.muted),
                ),
        );
    }
    view()
        .w_full()
        .mt(px(14.0))
        .pt(px(9.0))
        .border_t_1()
        .border_color(palette.line)
        .flex_row()
        .items_center()
        .gap(px(20.0))
        .child(
            text(t!("library.up_next"))
                .role(AccessibilityRole::Header)
                .accessibility_level(2)
                .text_size(px(type_size::CAPTION))
                .font_weight(FontWeight::MEDIUM)
                .text_color(palette.faint),
        )
        .child(row)
}

fn archive_detail_title(
    book: &Book,
    author: Option<String>,
    meta: String,
    selected: usize,
    total: usize,
    compact: bool,
) -> View {
    let palette = palette();
    let mut column = view()
        .flex_col()
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(
                    view()
                        .w(px(6.0))
                        .h(px(6.0))
                        .rounded_full()
                        .bg(palette.accent)
                        .flex_none(),
                )
                .child(
                    text(format!(
                        "{:02} / {:02}  ·  {}",
                        selected + 1,
                        total,
                        t!("library.selected")
                    ))
                    .text_size(px(type_size::CAPTION))
                    .text_color(palette.faint),
                ),
        )
        .child(
            text(book.title.clone())
                .number_of_lines(2)
                .font_family(display_family())
                .text_size(px(if compact { 30.0 } else { 42.0 }))
                .line_height(px(if compact { 33.0 } else { 46.0 }))
                .font_weight(FontWeight::SEMIBOLD)
                .letter_spacing(px(-0.8))
                .text_color(palette.ink)
                .mt(px(15.0)),
        );
    if let Some(author) = author {
        column = column.child(
            text(author)
                .number_of_lines(1)
                .mt(px(space::XS))
                .text_size(px(type_size::BODY))
                .text_color(palette.muted),
        );
    }
    column.child(
        text(meta)
            .number_of_lines(1)
            .mt(px(space::SM))
            .text_size(px(type_size::CAPTION))
            .text_color(palette.faint),
    )
}

#[allow(clippy::too_many_arguments)]
fn archive_place(
    book: &Book,
    progress: Option<ReadingProgress>,
    chapter: String,
    when: String,
    percent: i32,
    started: bool,
    open: AppState,
    details: AppState,
    id: kanso_core::BookId,
    upnext: Vec<(String, usize)>,
    compact: bool,
) -> View {
    let palette = palette();
    let left = book
        .chapter_count
        .saturating_sub(progress.map_or(0, |progress| progress.chapter + 1));
    let mut column = view()
        .flex_col()
        .pt(px(if compact { 18.0 } else { 2.0 }))
        .child(
            view()
                .flex_row()
                .items_baseline()
                .justify_between()
                .gap(px(space::SM))
                .child(
                    text(move || t!("library.progress"))
                        .text_size(px(type_size::CAPTION))
                        .text_color(palette.faint),
                )
                .child(
                    text(format!("{percent}%"))
                        .font_family(mono_family())
                        .text_size(px(type_size::CAPTION))
                        .text_color(palette.muted),
                ),
        )
        .child(
            view()
                .mt(px(8.0))
                .w_full()
                .h(px(4.0))
                .rounded_full()
                .overflow_hidden()
                .bg(palette.well)
                .child(
                    view()
                        .w(percentage(percent as f32 / 100.0))
                        .h_full()
                        .rounded_full()
                        .bg(palette.accent),
                ),
        )
        .child(
            view()
                .mt(px(space::SM))
                .flex_row()
                .items_baseline()
                .justify_between()
                .gap(px(space::SM))
                .child(
                    text(chapter)
                        .number_of_lines(1)
                        .text_size(px(type_size::CAPTION))
                        .text_color(if started {
                            palette.muted
                        } else {
                            palette.faint
                        }),
                )
                .child(
                    text(when)
                        .number_of_lines(1)
                        .text_size(px(type_size::CAPTION))
                        .text_color(palette.faint),
                ),
        )
        .child(
            view()
                .mt(px(space::LG))
                .flex_row()
                .items_center()
                .gap(px(17.0))
                .child(button::primary(
                    if started {
                        t!("library.continue_reading").to_string()
                    } else {
                        t!("library.start_reading").to_string()
                    },
                    Some(Glyph::ArrowRight),
                    move || open.open(id.clone()),
                ))
                .child(button::ghost_ref(
                    t!("library.details").to_string(),
                    details.detail_trigger(),
                    move || details.open_detail(),
                )),
        );
    if !upnext.is_empty() {
        column = column.child(
            view()
                .mt(px(18.0))
                .pt(px(10.0))
                .border_t_1()
                .border_color(palette.line)
                .child(
                    view().flex_row().items_center().justify_between().child(
                        text(format!(
                            "{}  /  {}",
                            t!("library.up_next"),
                            t!("library.chapters_left", count = left)
                        ))
                        .text_size(px(type_size::CAPTION))
                        .text_color(palette.faint),
                    ),
                )
                .child(
                    view()
                        .flex_col()
                        .gap(px(5.0))
                        .mt(px(7.0))
                        .child(upnext_list(&upnext, palette)),
                ),
        );
    }
    column
}

fn upnext_list(entries: &[(String, usize)], palette: crate::theme::Palette) -> View {
    let mut list = view().flex_col().gap(px(5.0));
    for (title, number) in entries.iter().take(3) {
        list = list.child(
            view()
                .flex_row()
                .items_baseline()
                .gap(px(7.0))
                .child(
                    text(format!("{number:02}"))
                        .font_family(mono_family())
                        .text_size(px(type_size::CAPTION))
                        .text_color(palette.faint),
                )
                .child(
                    text(title.clone())
                        .number_of_lines(1)
                        .text_size(px(type_size::CAPTION))
                        .text_color(palette.muted),
                ),
        );
    }
    list
}

fn archive_upnext(
    state: AppState,
    book: &Book,
    progress: Option<ReadingProgress>,
) -> Vec<(String, usize)> {
    let mut entries = state.catalog_preview(book, 4);
    if progress.is_some() && entries.len() > 1 {
        entries.remove(0);
    }
    entries.truncate(3);
    entries
}
