//! The shelf: a quiet navigation rail, the book the reader was last in,
//! and a cabinet of books standing in warm light.
//!
//! The rail chooses what the shelf shows. The search and the order stay in
//! the head of the page; the cabinet below watches all three.

use nsh_core::element::input;
use nsh_core::prelude::*;
use sukima_core::{Book, Sort};

use crate::state::{AppState, ShelfFilter};
use crate::theme::{clear, cover_tint, palette};
use crate::widgets::controls::{ghost_button, icon_button, primary_button, segmented};
use crate::widgets::cover::book_face;
use crate::widgets::icons::{Glyph, icon};
use crate::widgets::shelf::{book_case, columns_for, room_for, usable_width, width_for};

/// The width of the navigation rail.
const RAIL: f32 = 218.0;
/// The page's side margin.
const MARGIN: f32 = 34.0;

/// The library screen.
pub fn library(state: AppState) -> impl IntoElement {
    let rail = state.clone();
    let head = state.clone();
    let continued = state.clone();
    let sorts = state.clone();
    let shelf = state.clone();
    let overlay = state.clone();
    let toast = state.clone();
    let dialog = state;
    view()
        .flex_1()
        .w_full()
        .h_full()
        .flex_row()
        .relative()
        .child(dynamic(move || sidebar(rail.clone())))
        .child(
            view()
                .flex_1()
                .h_full()
                .flex_col()
                .child(header(head))
                .child(
                    scroll().flex_1().child(
                        view()
                            .flex_col()
                            .w_full()
                            .px(px(MARGIN))
                            .pb(px(40.0))
                            .child(dynamic(move || continue_reading(continued.clone())))
                            .child(section_bar(sorts))
                            .child(dynamic(move || shelf_section(shelf.clone()))),
                    ),
                ),
        )
        .child(dynamic(move || settings(overlay.clone())))
        .child(dynamic(move || wenku8_dialog(dialog.clone())))
        .child(dynamic(move || notice_toast(toast.clone())))
}

fn settings(state: AppState) -> Vec<View> {
    crate::screens::settings::settings_sheet(state)
}

/// The left rail: the library's rooms, the sources, and the way to settings.
fn sidebar(state: AppState) -> View {
    let palette = palette();
    let mut nav = view().flex_col().gap(px(1.0)).px(px(12.0));
    for filter in [
        ShelfFilter::All,
        ShelfFilter::Reading,
        ShelfFilter::Finished,
    ] {
        nav = nav.child(nav_item(state.clone(), filter));
    }
    let mut sources = view().flex_col().gap(px(1.0)).px(px(12.0));
    for filter in [ShelfFilter::Local, ShelfFilter::Wenku8] {
        sources = sources.child(nav_item(state.clone(), filter));
    }
    let open = state.clone();
    view()
        .w(px(RAIL))
        .h_full()
        .flex_col()
        .bg(palette.sidebar)
        .border_r_1()
        .border_color(palette.line)
        .child(brand())
        .child(
            view().pt(px(14.0)).pb(px(6.0)).child(
                text(move || t!("nav.library"))
                    .px(px(22.0))
                    .pb(px(7.0))
                    .text_size(px(9.5))
                    .font_weight(FontWeight::MEDIUM)
                    .letter_spacing(px(1.2))
                    .text_color(palette.faint),
            ),
        )
        .child(nav)
        .child(
            text(move || t!("nav.sources"))
                .px(px(22.0))
                .pt(px(22.0))
                .pb(px(7.0))
                .text_size(px(9.5))
                .font_weight(FontWeight::MEDIUM)
                .letter_spacing(px(1.2))
                .text_color(palette.faint),
        )
        .child(sources)
        .child(view().flex_1())
        .child(view().h(px(1.0)).mx(px(18.0)).bg(palette.line))
        .child(
            view()
                .px(px(12.0))
                .py(px(10.0))
                .child(settings_row(move || open.open_settings())),
        )
        .child(
            text(move || t!("settings.version", version = env!("CARGO_PKG_VERSION")))
                .px(px(22.0))
                .pb(px(16.0))
                .text_size(px(9.0))
                .text_color(palette.faint),
        )
}

/// The app's mark and name.
fn brand() -> View {
    let palette = palette();
    view()
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .px(px(22.0))
        .pt(px(26.0))
        .pb(px(10.0))
        .child(
            view()
                .w(px(30.0))
                .h(px(30.0))
                .rounded(px(8.0))
                .bg(palette.accent)
                .items_center()
                .justify_center()
                .shadow_sm()
                .child(
                    text("S")
                        .font_family(crate::theme::book_family())
                        .text_size(px(18.0))
                        .text_color(palette.on_accent),
                ),
        )
        .child(
            view()
                .flex_col()
                .gap(px(1.0))
                .child(
                    text("Sukima")
                        .text_size(px(17.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette.ink),
                )
                .child(
                    text(move || t!("app.tagline"))
                        .text_size(px(8.5))
                        .letter_spacing(px(1.2))
                        .text_color(palette.faint),
                ),
        )
}

/// One room of the library.
fn nav_item(state: AppState, filter: ShelfFilter) -> View {
    let palette = palette();
    let active = state.filter.get() == filter;
    let count = state.filter_count(filter);
    let glyph = match filter {
        ShelfFilter::All => Glyph::Library,
        ShelfFilter::Reading => Glyph::Bookmark,
        ShelfFilter::Finished => Glyph::Check,
        ShelfFilter::Local => Glyph::BookOpen,
        ShelfFilter::Wenku8 => Glyph::Globe,
    };
    let pick = state;
    view()
        .h(px(33.0))
        .w_full()
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .px(px(10.0))
        .rounded(px(7.0))
        .bg(if active { palette.selection } else { clear() })
        .transition_colors()
        .hover(|style| style.bg(palette.selection))
        .role(AccessibilityRole::Button)
        .on_press(move || pick.filter.set(filter))
        .child(icon(
            glyph,
            15.0,
            if active {
                palette.accent
            } else {
                palette.muted
            },
        ))
        .child(
            text(filter_name(filter))
                .text_size(px(12.0))
                .font_weight(if active {
                    FontWeight::MEDIUM
                } else {
                    FontWeight::NORMAL
                })
                .text_color(if active { palette.ink } else { palette.muted }),
        )
        .child(view().flex_1())
        .child(
            text(format!("{count}"))
                .text_size(px(10.0))
                .text_color(if active { palette.muted } else { palette.faint }),
        )
}

/// The way to the settings, at the foot of the rail.
fn settings_row(on_press: impl Fn() + 'static) -> View {
    let palette = palette();
    view()
        .h(px(34.0))
        .w_full()
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .px(px(10.0))
        .rounded(px(7.0))
        .transition_colors()
        .hover(|style| style.bg(palette.selection))
        .role(AccessibilityRole::Button)
        .on_press(on_press)
        .child(icon(Glyph::Sliders, 15.0, palette.muted))
        .child(
            text(move || t!("nav.settings"))
                .text_size(px(12.0))
                .text_color(palette.muted),
        )
}

/// The filter's name in the language the app speaks.
fn filter_name(filter: ShelfFilter) -> SharedString {
    match filter {
        ShelfFilter::All => t!("nav.all").into(),
        ShelfFilter::Reading => t!("nav.reading").into(),
        ShelfFilter::Finished => t!("nav.finished").into(),
        ShelfFilter::Local => t!("nav.local").into(),
        ShelfFilter::Wenku8 => t!("nav.wenku8").into(),
    }
}

/// The head of the page: what is on the shelf, the search, and the ways in.
fn header(state: AppState) -> View {
    let palette = palette();
    let title = state.clone();
    let count = state.clone();
    view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .px(px(MARGIN))
        .pt(px(24.0))
        .pb(px(16.0))
        .child(
            view()
                .flex_col()
                .gap(px(2.0))
                .min_w(px(0.0))
                .child(
                    text(move || filter_name(title.filter.get()))
                        .number_of_lines(1)
                        .text_size(px(24.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette.ink),
                )
                .child(
                    text(move || count_label(&count))
                        .number_of_lines(1)
                        .text_size(px(11.0))
                        .text_color(palette.muted),
                ),
        )
        .child(actions(state))
}

/// Search, add a Wenku8 book, import files.
fn actions(state: AppState) -> View {
    let wenku8 = state.clone();
    let import = state.clone();
    let settings = state.clone();
    view()
        .flex_row()
        .items_center()
        .gap(px(7.0))
        .child(search_field(state))
        .child(icon_button(
            Glyph::Globe,
            move || t!("library.wenku8"),
            move || wenku8.add_wenku8(),
        ))
        .child(primary_button(
            move || t!("library.import"),
            Some(Glyph::Plus),
            move || import.import(),
        ))
        .child(icon_button(
            Glyph::Sliders,
            move || t!("nav.settings"),
            move || settings.open_settings(),
        ))
}

/// The search field, with its magnifier.
fn search_field(state: AppState) -> View {
    let palette = palette();
    view()
        .h(px(32.0))
        .w(px(212.0))
        .flex_row()
        .items_center()
        .gap(px(7.0))
        .px(px(9.0))
        .rounded(px(8.0))
        .bg(palette.card)
        .border_1()
        .border_color(palette.line)
        .child(icon(Glyph::Search, 13.0, palette.faint))
        .child(
            input()
                .value(move || state.search.get())
                .placeholder(t!("library.search"))
                .text_size(px(12.0))
                .text_color(palette.ink)
                .flex_1()
                .element_ref(&state.search_field)
                .return_key_type(ReturnKeyType::Search)
                .on_submit(move |text: &str| state.search.set(text.to_owned()))
                .on_change(move |text: &str| state.search.set(text.to_owned())),
        )
        .child(
            text("↵")
                .text_size(px(10.0))
                .text_color(palette.faint)
                .opacity(0.7),
        )
}

/// "4 books", or "2 of 4 books" while the search hides some.
fn count_label(state: &AppState) -> String {
    let total = state.library.get().len();
    let shown = state.visible_books().len();
    if total == 0 {
        return t!("library.no_books").to_string();
    }
    if shown == total {
        books_count(total)
    } else {
        t!("library.books_of", shown = shown, total = total).to_string()
    }
}

/// "1 book" or "4 books".
fn books_count(count: usize) -> String {
    if count == 1 {
        t!("library.books_one", count = count).to_string()
    } else {
        t!("library.books_other", count = count).to_string()
    }
}

/// The note above the shelf, and the order it is in.
fn section_bar(state: AppState) -> View {
    let palette = palette();
    let sorts = state.clone();
    let count = state;
    view()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(16.0))
        .pt(px(26.0))
        .pb(px(13.0))
        .child(
            view()
                .flex_row()
                .items_end()
                .gap(px(9.0))
                .child(
                    text(move || t!("library.shelf"))
                        .text_size(px(15.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette.ink),
                )
                .child(
                    text(move || books_count(count.visible_books().len()))
                        .pb(px(1.0))
                        .text_size(px(10.0))
                        .text_color(palette.faint),
                ),
        )
        .child(dynamic(move || sort_control(sorts.clone())))
}

/// Recent, added, or by title.
fn sort_control(state: AppState) -> View {
    let options = [
        (Sort::RecentlyOpened, t!("library.recent").into()),
        (Sort::RecentlyAdded, t!("library.added").into()),
        (Sort::Title, t!("library.title_sort").into()),
    ];
    let active = state.sort.get();
    let pick = state;
    segmented(
        options
            .into_iter()
            .map(|(sort, label)| (label, sort == active))
            .collect(),
        move |index| {
            pick.sort.set(match index {
                0 => Sort::RecentlyOpened,
                1 => Sort::RecentlyAdded,
                _ => Sort::Title,
            })
        },
    )
}

/// The band over the shelf: the book the reader was last in, and how far.
fn continue_reading(state: AppState) -> View {
    let Some((book, progress)) = state.continue_reading() else {
        return view();
    };
    let palette = palette();
    let fraction = progress_fraction(&book, progress.chapter);
    let counted = book.chapter_count > 0;
    let percent = (fraction * 100.0).round() as i32;
    let label = if counted {
        t!(
            "library.chapter_of",
            chapter = progress.chapter + 1,
            total = book.chapter_count
        )
        .to_string()
    } else {
        book.byline().to_owned()
    };
    let id = book.id.clone();
    let open = state;
    view().pb(px(2.0)).child(
        view()
            .w_full()
            .flex_row()
            .items_center()
            .gap(px(18.0))
            .p(px(15.0))
            .rounded(px(12.0))
            .bg(palette.card)
            .border_1()
            .border_color(palette.line)
            .shadow_sm()
            .transition_shadow()
            .hover(|style| style.shadow_md())
            .role(AccessibilityRole::Button)
            .on_press(move || open.open(id.clone()))
            .child(thumbnail(&book))
            .child(
                view()
                    .flex_col()
                    .gap(px(3.0))
                    .min_w(px(0.0))
                    .child(
                        text(move || t!("library.continue"))
                            .text_size(px(9.5))
                            .font_weight(FontWeight::MEDIUM)
                            .letter_spacing(px(0.9))
                            .text_color(palette.accent),
                    )
                    .child(
                        text(book.title.clone())
                            .number_of_lines(1)
                            .text_size(px(19.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(palette.ink),
                    )
                    .child(
                        text(label)
                            .number_of_lines(1)
                            .text_size(px(11.0))
                            .text_color(palette.muted),
                    )
                    .child(
                        view()
                            .pt(px(7.0))
                            .flex_row()
                            .items_center()
                            .gap(px(10.0))
                            .child(progress_bar(fraction, 200.0))
                            .child(
                                text(format!("{percent}%"))
                                    .text_size(px(10.0))
                                    .text_color(palette.faint),
                            ),
                    ),
            )
            .child(view().flex_1())
            .child(
                view()
                    .h(px(34.0))
                    .flex_row()
                    .items_center()
                    .gap(px(5.0))
                    .px(px(12.0))
                    .rounded(px(17.0))
                    .bg(palette.selection)
                    .child(
                        text(move || t!("library.continue_action"))
                            .text_size(px(11.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(palette.ink),
                    )
                    .child(icon(Glyph::ArrowRight, 13.0, palette.muted)),
            ),
    )
}

/// A small stand-in for the book's cover.
fn thumbnail(book: &Book) -> View {
    let tint = cover_tint(&book.title);
    view()
        .w(px(58.0))
        .h(px(84.0))
        .rounded(px(3.0))
        .overflow_hidden()
        .shadow_sm()
        .child(book_face(book.clone(), tint, 58.0))
        .child(
            view()
                .absolute()
                .top(px(0.0))
                .bottom(px(0.0))
                .left(px(0.0))
                .w(px(4.0))
                .bg(rgb(0x000000))
                .opacity(0.22),
        )
}

/// A thin track with the reader's place in it.
fn progress_bar(fraction: f32, width: f32) -> View {
    let palette = palette();
    view()
        .w(px(width))
        .h(px(3.0))
        .rounded(px(2.0))
        .bg(palette.line)
        .child(
            view()
                .w(px(width * fraction.clamp(0.0, 1.0)))
                .h_full()
                .rounded(px(2.0))
                .bg(palette.accent),
        )
}

/// How far through the book a chapter is, from zero to one.
fn progress_fraction(book: &Book, chapter: usize) -> f32 {
    if book.chapter_count == 0 {
        return 0.0;
    }
    ((chapter + 1) as f32 / book.chapter_count as f32).clamp(0.0, 1.0)
}

/// The cabinet, or why there is nothing in it.
fn shelf_section(state: AppState) -> View {
    let columns = signal(1_usize);
    let size = signal(0.0_f32);
    let measured = state.clone();
    view()
        .w_full()
        .on_layout(move |bounds: &Bounds<Points>| {
            size.set(bounds.size.width.0);
            columns.set(columns_for(bounds.size.width.0));
        })
        .child(dynamic(move || {
            let count = measured.library.get().len();
            if count == 0 {
                return empty_shelf(measured.clone()).into_element();
            }
            let books = measured.visible_books();
            if books.is_empty() {
                if measured.search.get().trim().is_empty() {
                    return empty_filter(measured.clone()).into_element();
                }
                return no_results(measured.clone()).into_element();
            }
            let mut columns = columns.get();
            // A book's page block and shadow stand a little past its
            // cover, so the row leaves that room at the cabinet's edge.
            let room = (usable_width(size.get()) - 20.0).max(0.0);
            if books.len() == columns + 1 && room_for(room, columns + 1) >= 106.0 {
                columns += 1;
            }
            let width = width_for(room, columns);
            book_case(measured.clone(), &books, columns, width).into_element()
        }))
}

/// What an empty shelf shows: a cabinet with a few waiting bindings, and
/// the two ways to fill it.
fn empty_shelf(state: AppState) -> View {
    let palette = palette();
    let wenku8 = state.clone();
    let import = state;
    view()
        .w_full()
        .py(px(26.0))
        .items_center()
        .gap(px(26.0))
        .child(empty_cabinet())
        .child(
            view()
                .flex_col()
                .items_center()
                .gap(px(6.0))
                .child(
                    text(move || t!("library.empty_title"))
                        .text_size(px(20.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette.ink),
                )
                .child(
                    text(move || t!("library.empty_body"))
                        .text_size(px(12.0))
                        .text_color(palette.muted),
                ),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(ghost_button(
                    move || t!("library.empty_wenku8"),
                    move || wenku8.add_wenku8(),
                ))
                .child(primary_button(
                    move || t!("library.empty_import"),
                    Some(Glyph::Plus),
                    move || import.import(),
                )),
        )
}

/// A little cabinet, drawn in planes: glass-dark back, oak boards, and
/// four bindings waiting for books.
fn empty_cabinet() -> View {
    let palette = palette();
    let tints = [0x8c4a3f, 0x3f5566, 0x6b5a3f, 0x44604d, 0x5a4a6b];
    let mut books = view().flex_row().items_end().gap(px(7.0)).h(px(102.0));
    for (index, tint) in tints.into_iter().enumerate() {
        let width = if index % 2 == 0 { 15.0 } else { 19.0 };
        books = books.child(
            view()
                .relative()
                .w(px(width))
                .h(px(78.0 + (index % 3) as f32 * 8.0))
                .rounded(px(2.0))
                .bg(rgb(tint))
                .shadow_sm()
                .child(
                    view()
                        .absolute()
                        .top(px(9.0))
                        .left(px(2.0))
                        .right(px(2.0))
                        .h(px(1.0))
                        .bg(rgb(0xffffff))
                        .opacity(0.36),
                ),
        );
    }
    view()
        .w(px(296.0))
        .rounded(px(10.0))
        .bg(palette.wood)
        .p(px(9.0))
        .shadow_md()
        .child(
            view()
                .rounded(px(5.0))
                .bg(palette.shelf)
                .p(px(14.0))
                .flex_col()
                .child(books)
                .child(view().h(px(7.0)).w_full().bg(palette.wood_top))
                .child(view().h(px(7.0)).w_full().bg(palette.wood_edge)),
        )
}

/// A room of the library with no books in it yet.
fn empty_filter(state: AppState) -> View {
    let palette = palette();
    let filter = state.filter.get();
    let (title, body) = match filter {
        ShelfFilter::Reading => (
            t!("library.empty_reading_title"),
            t!("library.empty_reading_body"),
        ),
        ShelfFilter::Finished => (
            t!("library.empty_finished_title"),
            t!("library.empty_finished_body"),
        ),
        ShelfFilter::Local => (
            t!("library.empty_local_title"),
            t!("library.empty_local_body"),
        ),
        ShelfFilter::Wenku8 => (
            t!("library.empty_wenku8_title"),
            t!("library.empty_wenku8_body"),
        ),
        ShelfFilter::All => (t!("library.empty_title"), t!("library.empty_body")),
    };
    view()
        .w_full()
        .py(px(86.0))
        .items_center()
        .gap(px(7.0))
        .child(icon(Glyph::BookOpen, 26.0, palette.faint))
        .child(
            text(title)
                .text_size(px(17.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(palette.ink),
        )
        .child(text(body).text_size(px(12.0)).text_color(palette.muted))
}

/// Nothing matched the search.
fn no_results(state: AppState) -> View {
    let palette = palette();
    let query = state.search.get();
    view()
        .w_full()
        .py(px(100.0))
        .items_center()
        .gap(px(10.0))
        .child(icon(Glyph::Search, 26.0, palette.faint))
        .child(
            text(t!("library.no_match", query = query))
                .text_size(px(16.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(palette.ink),
        )
        .child(
            text(move || t!("library.no_match_body"))
                .text_size(px(12.0))
                .text_color(palette.muted),
        )
        .child(ghost_button(
            move || t!("library.clear_search"),
            move || state.search.set(String::new()),
        ))
}

/// The form that asks for a Wenku8 book, over the shelf.
fn wenku8_dialog(state: AppState) -> Vec<View> {
    if !state.wenku8_open.get() {
        return Vec::new();
    }
    let palette = palette();
    let close = state.clone();
    let backdrop = view()
        .absolute()
        .inset_0()
        .bg(rgb(0x000000))
        .opacity(0.36)
        .on_press(move || close.close_wenku8());

    let value = state.clone();
    let change = state.clone();
    let escape = state.clone();
    let enter = state.clone();
    let cancel = state.clone();
    let add = state.clone();
    let error = state.wenku8_error.get();
    let field = input()
        .value(move || value.wenku8_input.get())
        .placeholder("https://www.wenku8.net/book/1.htm")
        .auto_focus(true)
        .text_size(px(12.0))
        .text_color(palette.ink)
        .w_full()
        .px(px(11.0))
        .py(px(8.0))
        .rounded(px(8.0))
        .bg(palette.paper)
        .border_1()
        .border_color(palette.line)
        .on_change(move |text: &str| {
            change.wenku8_input.set(text.to_owned());
            change.wenku8_error.set(None);
        })
        .on_key_press(move |key: &str| match key {
            "Escape" => escape.close_wenku8(),
            "Enter" | "Return" => enter.submit_wenku8(),
            _ => {}
        });

    let card = view()
        .w(px(430.0))
        .p(px(24.0))
        .rounded(px(14.0))
        .bg(palette.card)
        .border_1()
        .border_color(palette.line)
        .shadow_lg()
        .flex_col()
        .gap(px(9.0))
        .child(
            text(move || t!("wenku.title"))
                .text_size(px(17.0))
                .font_weight(FontWeight::SEMIBOLD),
        )
        .child(
            text(move || t!("wenku.body"))
                .text_size(px(12.0))
                .text_color(palette.muted),
        )
        .child(field)
        .child(if let Some(error) = error {
            text(error)
                .text_size(px(11.0))
                .text_color(palette.accent)
                .into_element()
        } else {
            view().into_element()
        })
        .child(
            view()
                .flex_row()
                .justify_end()
                .gap(px(8.0))
                .pt(px(6.0))
                .child(ghost_button(
                    move || t!("wenku.cancel"),
                    move || cancel.close_wenku8(),
                ))
                .child(primary_button(
                    move || t!("wenku.add"),
                    None,
                    move || add.submit_wenku8(),
                )),
        );

    let layer = view()
        .absolute()
        .inset_0()
        .items_center()
        .justify_center()
        .pointer_events(PointerEvents::BoxNone)
        .child(card);
    vec![backdrop, layer]
}

/// A message for the reader, in a small card at the foot of the page.
fn notice_toast(state: AppState) -> View {
    let Some(notice) = state.notice.get() else {
        return view();
    };
    let palette = palette();
    let dismiss = state;
    view()
        .absolute()
        .bottom(px(18.0))
        .right(px(22.0))
        .max_w(px(420.0))
        .on_press(move || dismiss.notice.set(None))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(9.0))
                .px(px(13.0))
                .py(px(10.0))
                .rounded(px(10.0))
                .bg(palette.card)
                .border_1()
                .border_color(palette.line)
                .shadow_lg()
                .child(
                    view()
                        .w(px(6.0))
                        .h(px(6.0))
                        .rounded(px(3.0))
                        .bg(palette.accent),
                )
                .child(
                    text(notice)
                        .number_of_lines(3)
                        .text_size(px(11.0))
                        .text_color(palette.ink),
                ),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_books_progress_is_its_chapter_over_its_chapters() {
        let book = Book::new(
            "a",
            "A",
            sukima_core::BookFormat::Text,
            sukima_core::BookSource::Local {
                path: "/tmp/a.txt".into(),
            },
            0,
        );
        assert_eq!(progress_fraction(&book, 0), 0.0, "no chapters counted");

        let mut book = book;
        book.chapter_count = 4;
        assert_eq!(progress_fraction(&book, 0), 0.25);
        assert_eq!(progress_fraction(&book, 3), 1.0);
        assert_eq!(progress_fraction(&book, 9), 1.0);
    }
}
