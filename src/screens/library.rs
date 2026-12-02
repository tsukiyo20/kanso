//! The shelf: what to continue, how to look for a book, and the books
//! themselves, standing in rows with their covers turned into the room.

use nsh_core::element::input;
use nsh_core::prelude::*;
use nsh_core::shader::Shader;
use sukima_core::{Book, Sort};

use crate::state::AppState;
use crate::theme::{clear, cover_tint, palette};
use crate::widgets::book_card::{BOARD_HEIGHT, CAPTION_GAP};
use crate::widgets::book_card::{BOOK_GAP, BOOK_HEIGHT, BOOK_WIDTH, book_card};
use crate::widgets::button::{ghost_button, primary_button};

/// The space between two rows of shelving.
const ROW_GAP: f32 = 26.0;
/// The width of the continue-reading progress bar.
const PROGRESS_WIDTH: f32 = 150.0;
/// The light the shelf is lit by: a warm glow that follows the pointer.
const SHELF_LIGHT: &str = r#"
struct Uniforms {
    center: vec2f,
}

fn shade(uv: vec2f) -> vec4f {
    let d = distance(uv, uniforms.center);
    let glow = smoothstep(0.7, 0.0, d);
    return vec4f(1.0, 0.92, 0.78, glow * 0.12);
}
"#;

/// The library screen.
pub fn library(state: AppState) -> impl IntoElement {
    let continued = state.clone();
    let toolbar_state = state.clone();
    let shelf_state = state.clone();
    let overlay_state = state.clone();
    let footer_state = state;
    view()
        .flex_1()
        .flex_col()
        .relative()
        .child(header(toolbar_state.clone()))
        .child(
            scroll().flex_1().child(
                view()
                    .flex_col()
                    .w_full()
                    .px(px(40.0))
                    .pb(px(34.0))
                    .child(dynamic(move || continue_reading(continued.clone())))
                    .child(toolbar(toolbar_state))
                    .child(shelf(shelf_state)),
            ),
        )
        .child(footer(footer_state))
        .child(dynamic(move || wenku8_dialog(overlay_state.clone())))
}

/// The app's name and the way in.
fn header(state: AppState) -> impl IntoElement {
    let palette = palette();
    let wenku8 = state.clone();
    let import = state;
    view()
        .flex_row()
        .items_end()
        .justify_between()
        .px(px(40.0))
        .pt(px(34.0))
        .pb(px(24.0))
        .child(
            view()
                .flex_col()
                .gap(px(3.0))
                .child(
                    text("Sukima")
                        .text_size(px(30.0))
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(
                    text("the space between")
                        .text_size(px(12.0))
                        .text_color(palette.faint),
                ),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(ghost_button("Wenku8", move || wenku8.add_wenku8()))
                .child(primary_button("Import books", move || import.import())),
        )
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
        .text_size(px(13.0))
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
        .w(px(460.0))
        .p(px(24.0))
        .rounded(px(12.0))
        .bg(palette.card)
        .border_1()
        .border_color(palette.line)
        .shadow_lg()
        .flex_col()
        .gap(px(10.0))
        .child(
            text("Add from Wenku8")
                .text_size(px(18.0))
                .font_weight(FontWeight::MEDIUM),
        )
        .child(
            text("Paste a book's page address, or its number.")
                .text_size(px(13.0))
                .text_color(palette.muted),
        )
        .child(field)
        .child(if let Some(error) = error {
            text(error)
                .text_size(px(12.0))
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
                .pt(px(4.0))
                .child(ghost_button("Cancel", move || cancel.close_wenku8()))
                .child(primary_button("Add", move || add.submit_wenku8())),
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

/// The band over the shelf: the book the reader was last in, and how far.
fn continue_reading(state: AppState) -> View {
    let Some((book, progress)) = state.continue_reading() else {
        return view();
    };
    let palette = palette();
    let fraction = progress_fraction(&book, progress.chapter);
    let counted = book.chapter_count > 0;
    let label = if counted {
        format!(
            "{} of {} chapters · {}",
            progress.chapter + 1,
            book.chapter_count,
            book.byline()
        )
    } else {
        book.byline().to_owned()
    };
    let id = book.id.clone();
    let open = state;
    let percent = (fraction * 100.0).round() as i32;

    view().pb(px(10.0)).child(
        view()
            .w_full()
            .flex_row()
            .items_center()
            .gap(px(16.0))
            .p(px(13.0))
            .rounded(px(10.0))
            .bg(palette.card)
            .border_1()
            .border_color(palette.line)
            .shadow_sm()
            .transition_shadow()
            .hover(|style| style.shadow_md())
            .on_press(move || open.open(id.clone()))
            .child(thumbnail(&book))
            .child(
                view()
                    .flex_col()
                    .gap(px(3.0))
                    .child(
                        text("Continue reading")
                            .text_size(px(10.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(palette.accent),
                    )
                    .child(
                        text(book.title.clone())
                            .number_of_lines(1)
                            .text_size(px(16.0))
                            .font_weight(FontWeight::MEDIUM),
                    )
                    .child(
                        text(label)
                            .number_of_lines(1)
                            .text_size(px(12.0))
                            .text_color(palette.muted),
                    ),
            )
            .child(view().flex_1())
            .child(if counted {
                progress_bar(fraction)
            } else {
                view()
            })
            .child(if counted {
                text(format!("{percent}%"))
                    .text_size(px(12.0))
                    .text_color(palette.faint)
                    .into_element()
            } else {
                view().into_element()
            }),
    )
}

/// A small stand-in for the book's cover.
fn thumbnail(book: &Book) -> View {
    let tint = cover_tint(&book.title);
    let initial = book
        .title
        .chars()
        .next()
        .map(|character| character.to_string())
        .unwrap_or_default();
    let frame = view()
        .w(px(52.0))
        .h(px(76.0))
        .rounded(px(3.0))
        .overflow_hidden()
        .shadow_sm();
    match book.cover.clone() {
        Some(path) => frame.child(
            image(path.to_string_lossy().into_owned())
                .w_full()
                .h_full()
                .object_fit(ResizeMode::Cover),
        ),
        None => frame
            .bg(tint)
            .items_center()
            .justify_center()
            .child(text(initial).text_size(px(22.0)).text_color(rgb(0xfff8ef))),
    }
}

/// A thin track with the reader's place in it.
fn progress_bar(fraction: f32) -> View {
    let palette = palette();
    view()
        .w(px(PROGRESS_WIDTH))
        .h(px(4.0))
        .rounded(px(2.0))
        .bg(palette.line)
        .child(
            view()
                .w(px(PROGRESS_WIDTH * fraction.clamp(0.0, 1.0)))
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

/// What the shelf shows above the books: how many, how ordered, and the
/// search field.
fn toolbar(state: AppState) -> impl IntoElement {
    let count = state.clone();
    let chips = state.clone();
    view()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(16.0))
        .py(px(14.0))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(12.0))
                .child(
                    text(move || count_label(&count))
                        .text_size(px(12.0))
                        .text_color(palette().muted),
                )
                .child(dynamic(move || sort_chips(chips.clone()))),
        )
        .child(search_field(state))
}

/// "4 books", or "2 of 4 books" while a search hides some.
fn count_label(state: &AppState) -> String {
    let total = state.library.get().len();
    let shown = state.visible_books().len();
    match (shown, total) {
        (0, 0) => "No books yet".to_owned(),
        (shown, total) if shown == total => format!("{total} books"),
        (shown, total) => format!("{shown} of {total} books"),
    }
}

/// The three orders the shelf can take.
fn sort_chips(state: AppState) -> View {
    let mut row = view().flex_row().items_center().gap(px(6.0));
    for sort in [Sort::RecentlyOpened, Sort::RecentlyAdded, Sort::Title] {
        row = row.child(sort_chip(state.clone(), sort));
    }
    row
}

fn sort_chip(state: AppState, sort: Sort) -> View {
    let palette = palette();
    let active = state.sort.get() == sort;
    let pick = state.clone();
    view()
        .px(px(10.0))
        .py(px(5.0))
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
        .on_press(move || pick.sort.set(sort))
        .child(
            text(sort_label(sort))
                .text_size(px(11.0))
                .text_color(if active {
                    palette.on_accent
                } else {
                    palette.muted
                }),
        )
}

fn sort_label(sort: Sort) -> &'static str {
    match sort {
        Sort::RecentlyOpened => "Recent",
        Sort::RecentlyAdded => "Added",
        Sort::Title => "Title",
    }
}

fn search_field(state: AppState) -> impl IntoElement {
    let palette = palette();
    input()
        .value(move || state.search.get())
        .placeholder("Search titles and authors")
        .text_size(px(13.0))
        .text_color(palette.ink)
        .w(px(230.0))
        .px(px(11.0))
        .py(px(7.0))
        .rounded(px(8.0))
        .bg(palette.card)
        .border_1()
        .border_color(palette.line)
        .element_ref(&state.search_field)
        .on_change(move |text: &str| state.search.set(text.to_owned()))
}

/// The shelf itself, and the light over it.
fn shelf(state: AppState) -> impl IntoElement {
    let columns = signal(1_usize);
    let size = signal((0.0_f32, 0.0_f32));
    let light = signal([0.5_f32, 0.2_f32]);
    let rows = state.clone();
    view()
        .relative()
        .w_full()
        .on_layout(move |bounds: &Bounds<Points>| {
            size.set((bounds.size.width.0, bounds.size.height.0));
            columns.set(columns_for(bounds.size.width.0));
        })
        .on_mouse_move(move |event: &MouseEvent| {
            let (width, height) = size.get_untracked();
            if width > 0.0 && height > 0.0 {
                light.set([
                    (event.position.x.0 / width).clamp(0.0, 1.0),
                    (event.position.y.0 / height).clamp(0.0, 1.0),
                ]);
            }
        })
        .child(light_layer(light))
        .child(dynamic(move || shelf_rows(rows.clone(), columns.get())))
}

/// The warm glow behind the books, following the pointer.
fn light_layer(light: Signal<[f32; 2]>) -> View {
    let mut layer = view().absolute().inset_0();
    if let Some(program) = shelf_light() {
        layer = layer.child(
            shader()
                .absolute()
                .inset_0()
                .source(program.clone())
                .uniform("center", move || light.get()),
        );
    }
    layer
}

/// The shelf's light program, compiled once.
fn shelf_light() -> Option<&'static Shader> {
    static LIGHT: std::sync::OnceLock<Option<Shader>> = std::sync::OnceLock::new();
    LIGHT
        .get_or_init(|| match Shader::compile(SHELF_LIGHT) {
            Ok(shader) => Some(shader),
            Err(error) => {
                log::error!("shelf light: {error}");
                None
            }
        })
        .as_ref()
}

/// How many books a row can hold between its margins.
fn columns_for(width: f32) -> usize {
    let columns = ((width + BOOK_GAP) / (BOOK_WIDTH + BOOK_GAP)).floor();
    if columns.is_finite() && columns >= 1.0 {
        columns as usize
    } else {
        1
    }
}

/// The books, in rows, or why there are none.
fn shelf_rows(state: AppState, columns: usize) -> View {
    if state.library.get().is_empty() {
        return empty(state);
    }
    let books = state.visible_books();
    if books.is_empty() {
        return no_results(state);
    }
    let mut rows = view().flex_col().gap(px(ROW_GAP));
    for (row, chunk) in books.chunks(columns.max(1)).enumerate() {
        rows = rows.child(shelf_row(state.clone(), chunk, row));
    }
    rows
}

/// One row of books on one board.
fn shelf_row(state: AppState, books: &[Book], row: usize) -> View {
    let palette = palette();
    let mut covers = view()
        .flex_row()
        .items_start()
        .gap(px(BOOK_GAP))
        .h(px(BOOK_HEIGHT + CAPTION_GAP + BOARD_HEIGHT));
    for (column, book) in books.iter().enumerate() {
        covers = covers.child(book_card(state.clone(), book.clone(), row * 8 + column));
    }
    view()
        .relative()
        .w_full()
        .child(
            view()
                .absolute()
                .top(px(BOOK_HEIGHT))
                .left(px(-12.0))
                .right(px(-12.0))
                .h(px(BOARD_HEIGHT))
                .rounded(px(2.0))
                .bg(palette.line),
        )
        .child(
            view()
                .absolute()
                .top(px(BOOK_HEIGHT + BOARD_HEIGHT))
                .left(px(-12.0))
                .right(px(-12.0))
                .h(px(1.0))
                .bg(palette.card),
        )
        .child(covers)
}

/// What an empty shelf shows: a shelf drawn in spines, and one instruction.
fn empty(state: AppState) -> View {
    let palette = palette();
    view()
        .w_full()
        .py(px(56.0))
        .items_center()
        .justify_center()
        .gap(px(28.0))
        .child(shelf_graphic())
        .child(
            view()
                .flex_col()
                .items_center()
                .gap(px(7.0))
                .child(
                    text("The shelf is empty")
                        .text_size(px(20.0))
                        .font_weight(FontWeight::MEDIUM),
                )
                .child(
                    text("Import a TXT, EPUB or CBZ file, or add a Wenku8 book.")
                        .text_size(px(14.0))
                        .text_color(palette.muted),
                ),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(ghost_button("Wenku8", {
                    let state = state.clone();
                    move || state.add_wenku8()
                }))
                .child(primary_button("Import books", move || state.import())),
        )
}

/// Nothing matched the search.
fn no_results(state: AppState) -> View {
    let palette = palette();
    let query = state.search.get();
    view()
        .w_full()
        .py(px(80.0))
        .items_center()
        .gap(px(10.0))
        .child(
            text(format!("No books match “{query}”"))
                .text_size(px(16.0))
                .text_color(palette.ink),
        )
        .child(
            text("Try a title, or an author’s name.")
                .text_size(px(13.0))
                .text_color(palette.muted),
        )
        .child(ghost_button("Clear the search", move || {
            state.search.set(String::new())
        }))
}

/// A few spines standing on a shelf board.
fn shelf_graphic() -> impl IntoElement {
    let palette = palette();
    view()
        .flex_col()
        .items_center()
        .child(
            view()
                .flex_row()
                .items_end()
                .gap(px(5.0))
                .h(px(170.0))
                .child(spine(0x8c4a3f, 158.0, 24.0))
                .child(spine(0x3f5566, 140.0, 20.0))
                .child(spine(0x6b5a3f, 166.0, 28.0))
                .child(spine(0x44604d, 128.0, 18.0))
                .child(spine(0x5a4a6b, 150.0, 22.0))
                .child(spine(0x7a5a4a, 120.0, 16.0))
                .child(spine(0x4a5a6b, 162.0, 26.0)),
        )
        .child(
            view()
                .w(px(310.0))
                .h(px(6.0))
                .rounded(px(3.0))
                .bg(palette.line),
        )
}

/// One spine: the book's color, with a paper label near its top.
fn spine(color: u32, height: f32, width: f32) -> impl IntoElement {
    view()
        .w(px(width))
        .h(px(height))
        .rounded(px(2.0))
        .bg(rgb(color))
        .child(
            view()
                .mt(px(18.0))
                .w_full()
                .h(px(2.0))
                .bg(rgb(0xffffff))
                .opacity(0.3),
        )
}

/// The bottom line: how many books, and what went wrong.
fn footer(state: AppState) -> impl IntoElement {
    let palette = palette();
    let counts = state.clone();
    let notice = state.clone();
    let dismiss = state;
    view()
        .flex_col()
        .child(view().h(px(1.0)).w_full().bg(palette.line))
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .px(px(40.0))
                .py(px(13.0))
                .child(
                    text(move || {
                        format!(
                            "{} books · TXT, EPUB, CBZ · Wenku8",
                            counts.library.get().len()
                        )
                    })
                    .text_size(px(12.0))
                    .text_color(palette.muted),
                )
                .child(
                    view()
                        .max_w(px(560.0))
                        .on_press(move || dismiss.notice.set(None))
                        .child(
                            text(move || {
                                notice
                                    .notice
                                    .get()
                                    .map(|notice| notice.to_string())
                                    .unwrap_or_default()
                            })
                            .number_of_lines(1)
                            .text_size(px(12.0))
                            .text_color(palette.accent),
                        ),
                ),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shelf_light_is_a_shader() {
        assert!(
            shelf_light().is_some(),
            "the shelf's light does not compile: {SHELF_LIGHT}"
        );
    }

    #[test]
    fn a_row_holds_what_fits_between_its_margins() {
        assert_eq!(columns_for(0.0), 1);
        assert_eq!(columns_for(100.0), 1);
        assert_eq!(columns_for(150.0), 1);
        assert_eq!(columns_for(160.0), 1, "a book and no gap is not a row");
        assert_eq!(columns_for(300.0), 2);
        assert_eq!(columns_for(887.0), 6);
    }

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
