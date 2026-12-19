//! Editorial cover catalogue view (hero cover, reading note, and flat index).

use kanso_core::{Book, ReadingProgress};
use nsh_core::prelude::*;

use crate::state::{AppState, ShelfFilter};
use crate::theme::cover_tint;
use crate::ui::button;
use crate::ui::icon::Glyph;
use crate::ui::surface;
use crate::ui::tokens::{
    accent_tint, card_shadow, clear, cover_shadow, display_family, mono_family, palette, radius,
    space, type_size,
};
use crate::widgets::cover::{book_face, cover_height};

use super::{
    HERO_COVER_MAX, HERO_COVER_MIN, INDEX_COVER_MAX, INDEX_COVER_MIN, Layout, author_line,
    chapter_line, empty_state, filter_name, format_label, meta_line, progress_fraction,
    sort_subtitle, summary_line, when_line, when_only,
};

// ---------------------------------------------------------------------------
// catalogue

pub(super) fn catalog_body(state: AppState, layout: Layout) -> View {
    let books = state.visible_books();
    let all = state.library_len();
    if all == 0 || books.is_empty() {
        return empty_state(state, layout, all == 0);
    }
    let selected = state.selected_index();
    let selected_book = books.get(selected).cloned();
    let Some(book) = selected_book else {
        return empty_state(state, layout, all == 0);
    };
    let progress = state.progress(&book.id);
    let body = view()
        .w_full()
        .flex_col()
        .px(px(layout.margin))
        .pt(px(if layout.compact || layout.height < 900.0 {
            16.0
        } else {
            24.0
        }))
        .pb(px(30.0))
        .child(catalog_hero(
            state.clone(),
            layout,
            book.clone(),
            progress,
            selected,
            books.len(),
        ))
        .child(catalog_index(state, layout, &books, selected));
    view()
        .flex_1()
        .w_full()
        .min_h(px(0.0))
        .child(scroll().flex_1().w_full().child(body))
}

fn catalog_hero(
    state: AppState,
    layout: Layout,
    book: Book,
    progress: Option<ReadingProgress>,
    selected: usize,
    total: usize,
) -> View {
    let cover_w = catalog_cover_width(layout);
    let cover_h = cover_height(cover_w);
    let height = cover_h + 26.0;
    let note_w = if layout.show_note() {
        (layout.content * 0.31).clamp(300.0, 352.0)
    } else {
        0.0
    };
    let gap = if layout.show_note() {
        if layout.wide() { 44.0 } else { 32.0 }
    } else if layout.compact {
        24.0
    } else {
        30.0
    };
    let gaps = if note_w > 0.0 { 2.0 } else { 1.0 };
    let copy_width = (layout.content - cover_w - note_w - gap * gaps).max(160.0);
    let mut row = view()
        .w_full()
        .flex_row()
        .items_start()
        .gap(px(gap))
        .child(catalog_cover_column(
            state.clone(),
            book.clone(),
            cover_w,
            selected,
            total,
        ))
        .child(catalog_copy(
            state.clone(),
            layout,
            book.clone(),
            progress,
            copy_width,
            height,
            selected,
            total,
        ));
    if note_w > 0.0 {
        row = row.child(catalog_note(
            state, layout, book, progress, note_w, height, selected,
        ));
    }
    row
}

pub(super) fn catalog_cover_width(layout: Layout) -> f32 {
    if layout.width < 620. {
        (layout.content * 0.31).clamp(88., 156.)
    } else if layout.compact {
        (layout.content * 0.26).clamp(170.0, 200.0)
    } else {
        let ratio = if layout.height >= 900.0 { 0.22 } else { 0.19 };
        (layout.content * ratio).clamp(HERO_COVER_MIN, HERO_COVER_MAX)
    }
}

fn catalog_cover_column(
    state: AppState,
    book: Book,
    width: f32,
    selected: usize,
    total: usize,
) -> View {
    let palette = palette();
    let height = cover_height(width);
    let open = state.clone();
    let id = book.id.clone();
    let title = book.title.clone();
    let cover = view()
        .w(px(width))
        .h(px(height))
        .flex_none()
        .rounded(px(radius::CONTROL))
        .overflow_hidden()
        .bg(palette.card)
        .shadow(cover_shadow())
        .child(book_face(book, cover_tint(&title), width));
    let cover = button::content(
        format!("{title}，{}", t!("library.open")),
        true,
        move || open.open(id.clone()),
        cover,
    );
    view()
        .w(px(width))
        .flex_none()
        .flex_col()
        .child(cover)
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .justify_between()
                .pt(px(13.0))
                .child(
                    text(book_code(selected))
                        .font_family(mono_family())
                        .text_size(px(type_size::CAPTION))
                        .letter_spacing(px(0.8))
                        .text_color(palette.faint),
                )
                .child(
                    text(format!("{:02} / {:02}", selected + 1, total))
                        .font_family(mono_family())
                        .text_size(px(type_size::CAPTION))
                        .letter_spacing(px(0.8))
                        .text_color(palette.faint),
                ),
        )
}

#[allow(clippy::too_many_arguments)]
fn catalog_copy(
    state: AppState,
    layout: Layout,
    book: Book,
    progress: Option<ReadingProgress>,
    width: f32,
    height: f32,
    selected: usize,
    total: usize,
) -> View {
    let palette = palette();
    let open = state.clone();
    let details = state.clone();
    let id = book.id.clone();
    let compact = layout.compact;
    let title_size = if compact {
        28.0
    } else if layout.wide() {
        44.0
    } else if layout.content >= 760.0 {
        36.0
    } else {
        32.0
    };
    let fraction = state
        .resume_fraction(&book.id)
        .unwrap_or_else(|| progress_fraction(&book, progress.as_ref()));
    let percent = (fraction * 100.0).round() as i32;
    let started = progress.is_some();
    let author = author_line(&book);
    let meta = meta_line(&book);
    let summary = summary_line(&book);
    let chapter = chapter_line(&book, progress.as_ref());
    let when = when_line(&book, progress.as_ref());
    let mut column = view()
        .w(px(width))
        .min_h(px(height))
        .min_w(px(0.0))
        .flex_none()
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
                .text_size(px(title_size))
                .line_height(px(title_size * 1.12))
                .font_weight(FontWeight::SEMIBOLD)
                .letter_spacing(px(if compact { -0.5 } else { -1.0 }))
                .text_color(palette.ink)
                .mt(px(if compact { 13.0 } else { 17.0 })),
        );
    if let Some(author) = author {
        column = column.child(
            text(author)
                .number_of_lines(1)
                .mt(px(if compact { 4.0 } else { 5.0 }))
                .text_size(px(type_size::BODY))
                .text_color(palette.muted),
        );
    }
    column = column
        .child(
            text(meta)
                .number_of_lines(1)
                .mt(px(if compact { 6.0 } else { 8.0 }))
                .text_size(px(type_size::CAPTION))
                .text_color(palette.faint),
        )
        .child(
            text(summary)
                .number_of_lines(if compact { 2 } else { 3 })
                .mt(px(if compact { 13.0 } else { 23.0 }))
                .text_size(px(type_size::BODY))
                .line_height(px(if compact { 19.0 } else { 23.0 }))
                .text_color(palette.muted),
        )
        .child(view().flex_1().min_h(px(space::SM)))
        .child(
            view()
                .w(px(width))
                .child(
                    view()
                        .flex_row()
                        .items_baseline()
                        .justify_between()
                        .gap(px(space::SM))
                        .child(
                            text(move || t!("library.progress"))
                                .text_size(px(type_size::CAPTION))
                                .font_weight(FontWeight::MEDIUM)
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
                                .w(percentage(fraction))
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
                ),
        )
        .child(
            view()
                .mt(px(if compact { 12.0 } else { 15.0 }))
                .flex_row()
                .items_center()
                .flex_wrap()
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
    column
}

fn catalog_note(
    state: AppState,
    layout: Layout,
    book: Book,
    progress: Option<ReadingProgress>,
    width: f32,
    height: f32,
    selected: usize,
) -> View {
    let palette = palette();
    let excerpt = state.excerpt(&book);
    let chapter = chapter_line(&book, progress.as_ref());
    let when = when_only(&book, progress.as_ref());
    let chapter_number = progress.map_or(1, |progress| progress.chapter + 1);
    let note = if progress.is_some() {
        t!("library.note_continue", chapter = chapter_number)
    } else {
        t!("library.note_unread")
    };
    let mut column = view()
        .w(px(width))
        .h(px(height))
        .flex_none()
        .flex_col()
        .pl(px(28.0))
        .pt(px(if layout.wide() { 30.0 } else { 22.0 }))
        .border_l_1()
        .border_color(palette.line)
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
                    text(t!("library.line_to_keep"))
                        .role(AccessibilityRole::Header)
                        .accessibility_level(2)
                        .text_size(px(type_size::LABEL))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.faint),
                ),
        );
    if let Some(excerpt) = excerpt {
        let quote_size = ((width - 28.0) / 17.0).clamp(15.0, 20.0);
        column = column
            .child(
                text(format!("“{}”", excerpt.text))
                    .number_of_lines(3)
                    .font_family(display_family())
                    .text_size(px(quote_size))
                    .line_height(px(quote_size * 1.6))
                    .text_color(palette.ink)
                    .mt(px(19.0)),
            )
            .child(
                text(excerpt.cite)
                    .mt(px(space::SM))
                    .font_family(mono_family())
                    .text_size(px(type_size::CAPTION))
                    .text_color(palette.faint),
            );
    }
    column = column
        .child(view().my(px(space::XL)).child(surface::hairline_h()))
        .child(
            view()
                .flex_col()
                .gap(px(space::SM))
                .child(note_row(
                    t!("library.current_place").to_string(),
                    chapter,
                    palette,
                ))
                .child(note_row(
                    t!("library.last_opened").to_string(),
                    when,
                    palette,
                ))
                .child(note_row(
                    t!("library.file").to_string(),
                    book_code(selected),
                    palette,
                )),
        )
        .child(
            text(note)
                .number_of_lines(3)
                .mt(px(17.0))
                .text_size(px(type_size::LABEL))
                .line_height(px(18.0))
                .text_color(palette.faint),
        )
        .child(view().flex_1())
        .child(
            text(format!("CATALOG / {}", book_code(selected)))
                .font_family(mono_family())
                .text_size(px(type_size::CAPTION))
                .letter_spacing(px(0.8))
                .text_color(palette.faint),
        );
    column
}

fn note_row(label: String, value: String, palette: crate::theme::Palette) -> View {
    view()
        .flex_row()
        .items_baseline()
        .justify_between()
        .gap(px(space::SM))
        .pb(px(7.0))
        .border_b_1()
        .border_color(palette.line)
        .child(
            text(label)
                .text_size(px(type_size::CAPTION))
                .text_color(palette.faint),
        )
        .child(
            text(value)
                .number_of_lines(1)
                .font_family(mono_family())
                .text_size(px(type_size::CAPTION))
                .text_color(palette.muted),
        )
}

fn catalog_index(state: AppState, layout: Layout, books: &[Book], selected: usize) -> View {
    let palette = palette();
    let gap = if layout.compact {
        14.0
    } else if layout.content >= 1000.0 {
        20.0
    } else {
        16.0
    };
    let (columns, cover_ratio) = if layout.compact {
        (3.0, 0.56)
    } else if layout.content >= 940.0 {
        (5.0, if layout.height >= 900.0 { 0.68 } else { 0.60 })
    } else {
        (4.0, 0.62)
    };
    let card_width = ((layout.content - 2.0 - gap * (columns - 1.0)) / columns)
        .floor()
        .max(60.0);
    let cover_width = (card_width * cover_ratio)
        .clamp(INDEX_COVER_MIN, INDEX_COVER_MAX)
        .min((card_width - space::SM * 2.0).max(52.0));
    let mut row = view().w_full().flex_row().flex_wrap().gap(px(gap));
    for (index, book) in books.iter().enumerate() {
        row = row.child(catalog_card(
            state.clone(),
            layout,
            book.clone(),
            index,
            selected,
            card_width,
            cover_width,
        ));
    }
    view()
        .w_full()
        .mt(px(if layout.compact || layout.height < 900.0 {
            16.0
        } else {
            22.0
        }))
        .child(surface::hairline_h())
        .child(
            view()
                .w_full()
                .pt(px(14.0))
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(7.0))
                        .child(
                            view()
                                .w(px(6.0))
                                .h(px(6.0))
                                .rounded_full()
                                .bg(palette.accent)
                                .flex_none(),
                        )
                        .child(
                            text(t!("library.index"))
                                .role(AccessibilityRole::Header)
                                .accessibility_level(2)
                                .text_size(px(type_size::LABEL))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(palette.muted),
                        )
                        .child(
                            text(format!("{:02}", books.len()))
                                .font_family(mono_family())
                                .text_size(px(type_size::CAPTION))
                                .text_color(palette.faint),
                        ),
                )
                .child(if layout.compact {
                    view().into_element()
                } else {
                    text(format!(
                        "{}  ·  {}",
                        filter_name(ShelfFilter::All),
                        sort_subtitle(state.sort())
                    ))
                    .text_size(px(type_size::CAPTION))
                    .text_color(palette.faint)
                    .into_element()
                }),
        )
        .child(row.mt(px(13.0)))
}

#[allow(clippy::too_many_arguments)]
fn catalog_card(
    state: AppState,
    layout: Layout,
    book: Book,
    index: usize,
    selected: usize,
    card_width: f32,
    cover_width: f32,
) -> impl IntoElement {
    let palette = palette();
    let batch = state.batch_mode();
    let checked = batch && state.is_batch_selected(&book.id);
    let picked = if batch { checked } else { index == selected };
    let pick = state.clone();
    let book_id = book.id.clone();
    let title = book.title.clone();
    let author = author_line(&book).unwrap_or_else(|| format_label(&book).to_string());
    let code = index_code(index);
    let label = format!("{title}，{}", t!("library.select"));
    let card = view()
        .w(px(card_width))
        .flex_none()
        .flex_col()
        .p(px(space::SM))
        .rounded(px(radius::CARD))
        .bg(if picked { accent_tint() } else { clear() })
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .h(px(14.0))
                .child(
                    text(code)
                        .font_family(mono_family())
                        .text_size(px(type_size::MICRO))
                        .letter_spacing(px(0.6))
                        .text_color(if picked {
                            palette.accent
                        } else {
                            palette.faint
                        }),
                )
                .child(if batch {
                    view()
                        .w(px(14.0))
                        .h(px(14.0))
                        .rounded_full()
                        .bg(if checked { palette.accent } else { clear() })
                        .border_1()
                        .border_color(if checked {
                            palette.accent
                        } else {
                            palette.line
                        })
                        .items_center()
                        .justify_center()
                        .child(if checked {
                            text("✓")
                                .text_size(px(9.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(palette.on_accent)
                                .into_element()
                        } else {
                            view().into_element()
                        })
                        .into_element()
                } else if picked {
                    view()
                        .w(px(6.0))
                        .h(px(6.0))
                        .rounded_full()
                        .bg(palette.accent)
                        .into_element()
                } else {
                    view().into_element()
                }),
        )
        .child(
            view()
                .mt(px(7.0))
                .w(px(cover_width))
                .h(px(cover_height(cover_width)))
                .rounded(px(radius::CONTROL))
                .overflow_hidden()
                .shadow(card_shadow())
                .child(book_face(book, cover_tint(&title), cover_width)),
        )
        .child(
            text(title)
                .number_of_lines(1)
                .mt(px(9.0))
                .text_size(px(if layout.compact {
                    type_size::CAPTION
                } else {
                    type_size::LABEL
                }))
                .font_weight(if picked {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                })
                .text_color(palette.ink),
        )
        .child(
            text(author)
                .number_of_lines(1)
                .mt(px(3.0))
                .font_family(mono_family())
                .text_size(px(type_size::CAPTION))
                .text_color(palette.faint),
        );
    button::card(
        label,
        picked,
        move || {
            if batch {
                pick.toggle_batch_select(book_id.clone());
            } else {
                pick.select(index);
            }
        },
        card,
    )
}

fn book_code(index: usize) -> String {
    format!("KS-{:05}", index + 1)
}

fn index_code(index: usize) -> String {
    format!("NO.{:03}", index + 1)
}
