//! The bookshelf: a cabinet of warm wood, books standing in rows, their
//! covers turned a little into the room.
//!
//! The cabinet is drawn from a few planes: a wood frame, a recessed linen
//! back, boards with a lit top and a shadowed edge, and the books. A book
//! is a cover with a page block on its cut edge and a spine on its hinge;
//! it leans on the board, lifts when the pointer finds it, and shows its
//! name and place underneath.

use nsh_core::prelude::*;
use nsh_core::shader::Shader;
use sukima_core::Book;

use crate::state::AppState;
use crate::theme::{cover_tint, palette};
use crate::widgets::cover::book_face;

/// The widest a book stands.
pub const BOOK_WIDTH: f32 = 124.0;
/// The tallest a book stands.
pub const BOOK_HEIGHT: f32 = 198.0;
/// The gap between two books.
pub const BOOK_GAP: f32 = 14.0;
/// The board's lit top and its shadowed front.
const BOARD_TOP: f32 = 7.0;
const BOARD_EDGE: f32 = 11.0;
/// The board's full height.
const BOARD_HEIGHT: f32 = BOARD_TOP + BOARD_EDGE;
/// The space between the board and the book's name.
const CAPTION_GAP: f32 = 13.0;
/// The room the cabinet's wood frame takes on each side.
const FRAME: f32 = 14.0;
/// The room the recessed back takes inside the frame.
const WELL: f32 = 22.0;
/// The air above the books in a row.
const HEADROOM: f32 = 10.0;
/// The space below one row's captions and the next row's books.
const ROW_GAP: f32 = 30.0;
/// The caption's height, reserved so rows line up.
const CAPTION_HEIGHT: f32 = 32.0;

/// The grain on the cabinet's wood: fine, still, and warm.
const WOOD: &str = r#"
fn hash(p: vec2f) -> f32 {
    return fract(sin(dot(p, vec2f(127.1, 311.7))) * 43758.5453);
}

fn noise(p: vec2f) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(hash(i), hash(i + vec2f(1.0, 0.0)), u.x),
        mix(hash(i + vec2f(0.0, 1.0)), hash(i + vec2f(1.0, 1.0)), u.x),
        u.y,
    );
}

fn shade(uv: vec2f) -> vec4f {
    let p = uv * vec2f(nsh.size.x / 190.0, nsh.size.y / 70.0);
    let warp = noise(p * vec2f(1.4, 3.2)) * 2.4;
    let grain = sin((p.x * 10.0 + warp) * 3.14159265) * 0.5 + 0.5;
    let fine = noise(p * vec2f(34.0, 120.0));
    let alpha = 0.045 + grain * 0.045 + fine * 0.025;
    let dark = vec4f(0.15, 0.09, 0.05, alpha);
    let sheen = vec4f(1.0, 0.93, 0.80, (1.0 - grain) * 0.022);
    return dark + sheen;
}
"#;

/// The shelf's wood program, compiled once.
fn wood() -> Option<&'static Shader> {
    static WOOD_PROGRAM: std::sync::OnceLock<Option<Shader>> = std::sync::OnceLock::new();
    WOOD_PROGRAM
        .get_or_init(|| match Shader::compile(WOOD) {
            Ok(shader) => Some(shader),
            Err(error) => {
                log::error!("shelf wood: {error}");
                None
            }
        })
        .as_ref()
}

/// The room books have inside a cabinet `width` points wide, after its
/// frame and the recessed back take theirs.
pub fn usable_width(width: f32) -> f32 {
    (width - 2.0 * (FRAME + WELL)).max(0.0)
}

/// How many books fit in a cabinet `width` points wide.
pub fn columns_for(width: f32) -> usize {
    let usable = usable_width(width);
    let columns = ((usable + BOOK_GAP) / (BOOK_WIDTH + BOOK_GAP)).floor();
    if columns.is_finite() && columns >= 1.0 {
        columns as usize
    } else {
        1
    }
}

/// The cabinet, with `books` standing in rows `columns` wide.
pub fn book_case(state: AppState, books: &[Book], columns: usize, width: f32) -> View {
    let palette = palette();
    let mut rows = view().flex_col().w_full().gap(px(ROW_GAP));
    for (index, chunk) in books.chunks(columns.max(1)).enumerate() {
        rows = rows.child(shelf_row(state.clone(), chunk, index, width));
    }

    let frame = view()
        .relative()
        .w_full()
        .rounded(px(16.0))
        .overflow_hidden()
        .bg(palette.wood)
        .shadow([
            BoxShadow {
                offset_y: px(12.0),
                blur: px(30.0),
                color: rgba(0x0000002a).into(),
                ..BoxShadow::default()
            },
            BoxShadow {
                offset_y: px(2.0),
                blur: px(5.0),
                color: rgba(0x00000024).into(),
                ..BoxShadow::default()
            },
        ]);
    let frame = match wood() {
        Some(program) => frame.child(shader().absolute().inset_0().source(program.clone())),
        None => frame,
    };

    frame
        .child(
            view()
                .absolute()
                .top(px(0.0))
                .left(px(0.0))
                .right(px(0.0))
                .h(px(1.0))
                .bg(rgb(0xffffff))
                .opacity(0.18),
        )
        .child(
            view()
                .m(px(FRAME))
                .rounded(px(8.0))
                .overflow_hidden()
                .bg(palette.shelf)
                .shadow([BoxShadow {
                    offset_y: px(2.0),
                    blur: px(10.0),
                    color: rgba(0x00000030).into(),
                    inset: true,
                    ..BoxShadow::default()
                }])
                .p(px(WELL))
                .pt(px(WELL))
                .child(rows),
        )
}

/// One row: the books, the board they stand on, and their names below.
fn shelf_row(state: AppState, books: &[Book], row: usize, width: f32) -> View {
    let palette = palette();
    let mut columns = view().flex_row().items_start().gap(px(BOOK_GAP)).w_full();
    for (column, book) in books.iter().enumerate() {
        columns = columns.child(volume(
            state.clone(),
            book.clone(),
            row * 16 + column,
            width,
        ));
    }
    let count = books.len();
    view()
        .relative()
        .w_full()
        .child(columns)
        .child(board(palette, row, count))
}

/// The board: a lit oak top, a shadowed front, and a small edition mark.
fn board(palette: &crate::theme::Palette, row: usize, _count: usize) -> View {
    let top = view()
        .relative()
        .h(px(BOARD_TOP))
        .w_full()
        .bg(palette.wood_top);
    let top = match wood() {
        Some(program) => top.child(shader().absolute().inset_0().source(program.clone())),
        None => top,
    };
    let edge = view()
        .relative()
        .h(px(BOARD_EDGE))
        .w_full()
        .bg(palette.wood_edge)
        .items_center()
        .justify_end()
        .pr(px(10.0))
        .child(
            text(format!("{:02}", row + 1))
                .text_size(px(8.0))
                .letter_spacing(px(1.4))
                .text_color(palette.gold)
                .opacity(0.55),
        );
    let edge = match wood() {
        Some(program) => edge.child(shader().absolute().inset_0().source(program.clone())),
        None => edge,
    };
    view()
        .absolute()
        .top(px(HEADROOM + BOOK_HEIGHT))
        .left(px(-8.0))
        .right(px(-8.0))
        .h(px(BOARD_HEIGHT))
        .flex_col()
        .child(
            top.child(
                view()
                    .absolute()
                    .top(px(0.0))
                    .left(px(0.0))
                    .right(px(0.0))
                    .h(px(1.0))
                    .bg(rgb(0xffffff))
                    .opacity(0.34),
            ),
        )
        .child(edge)
        .child(
            view()
                .absolute()
                .top(px(BOARD_HEIGHT))
                .left(px(0.0))
                .right(px(0.0))
                .h(px(10.0))
                .bg(rgb(0x000000))
                .opacity(0.18),
        )
}

/// One book's column: the volume on its board, then its name.
fn volume(state: AppState, book: Book, index: usize, base: f32) -> View {
    let palette = palette();
    let width = book_width(&book, base);
    let height = width * 1.46;
    let angle = if index.is_multiple_of(2) { -7.0 } else { -4.0 };
    let tint = cover_tint(&book.title);
    let title = book.title.clone();
    let progress = state.library.get().progress(&book.id).copied();
    let ribbon = progress.is_some();

    let cover = view()
        .relative()
        .w(px(width))
        .h(px(height))
        .origin_left()
        .rotate_y(deg(angle))
        .transition_transform()
        .hover(|style| style.rotate_y(deg(0.0)).translate_y(px(-13.0)))
        .active(|style| style.translate_y(px(-5.0)))
        .shadow([
            BoxShadow {
                offset_x: px(7.0),
                offset_y: px(11.0),
                blur: px(18.0),
                color: rgba(0x00000042).into(),
                ..BoxShadow::default()
            },
            BoxShadow {
                offset_x: px(1.0),
                offset_y: px(2.0),
                blur: px(4.0),
                color: rgba(0x00000030).into(),
                ..BoxShadow::default()
            },
        ])
        .on_press({
            let state = state.clone();
            let id = book.id.clone();
            move || state.open(id.clone())
        })
        .child(
            view()
                .absolute()
                .top(px(2.0))
                .bottom(px(2.0))
                .right(px(-6.0))
                .w(px(7.0))
                .rounded(px(1.0))
                .bg(palette.pages)
                .shadow([BoxShadow {
                    offset_x: px(1.0),
                    offset_y: px(0.0),
                    blur: px(2.0),
                    color: rgba(0x00000033).into(),
                    ..BoxShadow::default()
                }])
                .child(
                    view()
                        .absolute()
                        .top(px(3.0))
                        .bottom(px(3.0))
                        .left(px(2.0))
                        .w(px(1.0))
                        .bg(rgb(0xffffff))
                        .opacity(0.38),
                ),
        )
        .child(
            view()
                .h_full()
                .w_full()
                .overflow_hidden()
                .rounded(px(2.0))
                .child(book_face(book.clone(), tint, width)),
        )
        .child(
            view()
                .absolute()
                .top(px(0.0))
                .bottom(px(0.0))
                .left(px(0.0))
                .w(px(8.0))
                .bg(rgb(0x000000))
                .opacity(0.24),
        )
        .child(
            view()
                .absolute()
                .top(px(0.0))
                .bottom(px(0.0))
                .left(px(8.0))
                .w(px(1.0))
                .bg(rgb(0xffffff))
                .opacity(0.16),
        );

    let cover = if ribbon {
        cover.child(
            view()
                .absolute()
                .top(px(-1.0))
                .right(px(14.0))
                .w(px(7.0))
                .h(px(24.0))
                .bg(palette.accent)
                .opacity(0.92),
        )
    } else {
        cover
    };

    let caption_state = state.clone();
    let caption_book = book.clone();
    view()
        .relative()
        .w(px(width))
        .flex_col()
        .child(
            view()
                .absolute()
                .top(px(HEADROOM + BOOK_HEIGHT - 4.0))
                .left(px(8.0))
                .right(px(8.0))
                .h(px(7.0))
                .rounded(px(4.0))
                .bg(rgb(0x000000))
                .opacity(0.16),
        )
        .child(
            view()
                .w_full()
                .h(px(HEADROOM + BOOK_HEIGHT))
                .items_end()
                .justify_center()
                .perspective(px(1200.0))
                .child(cover),
        )
        .child(view().h(px(BOARD_HEIGHT + CAPTION_GAP)).w_full())
        .child(
            view()
                .h(px(CAPTION_HEIGHT))
                .w_full()
                .flex_col()
                .gap(px(2.0))
                .child(
                    text(title)
                        .number_of_lines(1)
                        .text_size(px(12.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.ink),
                )
                .child(
                    text(move || caption(&caption_state, &caption_book))
                        .number_of_lines(1)
                        .text_size(px(10.0))
                        .text_color(palette.muted),
                ),
        )
}

/// A book's width, varied a little so the row looks gathered rather than
/// printed. The same book always keeps the same width.
fn book_width(book: &Book, base: f32) -> f32 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in book.title.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    base - (hash % 3) as f32 * 2.0
}

/// The widest a book can stand in `columns` of `available` points, up to
/// its full width. A narrow window gets slightly smaller books rather than
/// a row that overflows.
pub fn width_for(available: f32, columns: usize) -> f32 {
    room_for(available, columns).clamp(106.0, BOOK_WIDTH)
}

/// The width one book may have in `columns` of `available` points, before
/// the smallest and largest are applied.
pub fn room_for(available: f32, columns: usize) -> f32 {
    if columns == 0 || !available.is_finite() || available <= 0.0 {
        return BOOK_WIDTH;
    }
    let gaps = BOOK_GAP * columns.saturating_sub(1) as f32;
    (available - gaps) / columns as f32
}

/// What the shelf says under a book: how far the reader got, else the
/// author (or the format, for a book without one).
fn caption(state: &AppState, book: &Book) -> String {
    let Some(progress) = state.library.get().progress(&book.id).copied() else {
        return book.byline().to_owned();
    };
    if book.chapter_count == 0 {
        return book.byline().to_owned();
    }
    t!(
        "library.chapters_progress",
        chapter = progress.chapter + 1,
        total = book.chapter_count
    )
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wood_program_compiles() {
        assert!(
            wood().is_some(),
            "the shelf's wood does not compile: {WOOD}"
        );
    }

    #[test]
    fn a_row_holds_what_fits_between_the_cabinet_walls() {
        assert_eq!(columns_for(0.0), 1);
        assert_eq!(columns_for(300.0), 1);
        assert_eq!(columns_for(440.0), 2);
        assert_eq!(columns_for(620.0), 4);
        assert_eq!(columns_for(800.0), 5);
        assert_eq!(columns_for(940.0), 6);
    }

    #[test]
    fn a_narrow_row_gets_narrower_books() {
        assert_eq!(width_for(0.0, 4), BOOK_WIDTH);
        assert_eq!(width_for(400.0, 3), (400.0 - 2.0 * BOOK_GAP) / 3.0);
        assert_eq!(width_for(800.0, 4), BOOK_WIDTH);
    }

    #[test]
    fn a_books_width_is_stable_and_fits_the_row() {
        let book = Book::new(
            "a",
            "A Book",
            sukima_core::BookFormat::Text,
            sukima_core::BookSource::Local {
                path: "/tmp/a.txt".into(),
            },
            0,
        );
        let width = book_width(&book, BOOK_WIDTH);
        assert_eq!(width, book_width(&book, BOOK_WIDTH));
        assert!((BOOK_WIDTH - 4.0..=BOOK_WIDTH).contains(&width));
    }
}
