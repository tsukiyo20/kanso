//! The flat shelf: five paper volumes in a shallow isometric bank.
//!
//! This is deliberately an illustration, not a room. There is one projection,
//! one paper ink and no blur; the selected book is pulled down and forward by
//! a few points, and the cover is the only bit of colour.

use nsh_core::prelude::*;
use sukima_core::Book;

use crate::state::AppState;
use crate::theme::cover_tint;
use crate::ui::tokens::{display_family, mono_family, palette};
use crate::widgets::cover::book_face;

/// The shelf in its own design space, in points. It is one illustration:
/// the stage scales the whole board uniformly, so every drawn dimension is
/// derived from this scene rather than from the UI scales. See
/// `docs/engineering-standards.md` before changing a value here.
#[derive(Debug, Clone, Copy)]
struct ShelfScene {
    /// The board the bank is composed on.
    width: f32,
    /// The board's height; the bank must fit inside it.
    height: f32,
    /// The full cover width before the shallow face projection.
    cover: f32,
    /// The standing height of every book.
    book: f32,
    /// The narrow sheared spine.
    spine: f32,
    /// The distance between neighbouring spines.
    pitch: f32,
    /// The space above the tallest book.
    top: f32,
}

const SHELF: ShelfScene = ShelfScene {
    width: 700.0,
    height: 390.0,
    cover: 210.0,
    book: 300.0,
    spine: 38.0,
    pitch: 124.0,
    top: 27.0,
};

/// How much of the cover's width the face projection keeps.
const FACE_PROJECTION: f32 = 0.66;
/// How far the cover face projects below the standing book.
const FACE_OVERHANG: f32 = 0.30;
/// How far the cover face starts below the spine's top edge.
const FACE_LIFT: f32 = 0.10;
/// How far the selected book is pulled out of the bank.
const PULL: (f32, f32) = (-14.0, 10.0);
/// The rule below the bank, and the accent mark below it.
const FLOOR_GAP: f32 = 18.0;
const MARK_GAP: f32 = 30.0;
/// The smallest the whole drawing may shrink at the compact stage.
const MIN_SCALE: f32 = 0.42;

/// Draws up to five books around `selected`, as a flat isometric bank.
pub fn archive_bank(
    state: AppState,
    books: &[Book],
    selected: usize,
    width: f32,
    stage_height: f32,
) -> View {
    let count = books.len();
    if count == 0 {
        return view().absolute().inset_0();
    }
    let slots = bank_slots(count, selected);
    let visible = slots.len();
    let selected_slot = if count <= 5 {
        count / 2
    } else {
        selected.saturating_sub(slots[0]).min(visible - 1)
    };
    let scale = (width / SHELF.width)
        .min(stage_height / SHELF.height)
        .clamp(MIN_SCALE, 1.0);
    let cover = SHELF.cover * scale;
    let h = SHELF.book * scale;
    let spine = SHELF.spine * scale;
    let pitch = SHELF.pitch * scale;
    let visual_width = (visible.saturating_sub(1)) as f32 * pitch + spine + cover * FACE_PROJECTION;
    let left = (width - visual_width) / 2.0;
    let top = SHELF.top * scale;
    let mut bank = view().absolute().inset_0();
    for (slot, &index) in slots.iter().enumerate() {
        let Some(book) = books.get(index) else {
            continue;
        };
        let active = slot == selected_slot;
        let pull_x = if active { PULL.0 * scale } else { 0.0 };
        let pull_y = if active { PULL.1 * scale } else { 0.0 };
        let x = left + slot as f32 * pitch + pull_x;
        let y = top + pull_y;
        bank = bank.child(bank_book(
            state.clone(),
            book.clone(),
            index,
            active,
            x,
            y,
            cover,
            h,
            spine,
            scale,
        ));
    }
    // A single pale floor line, plus the sage place under the pulled book.
    bank = bank
        .child(
            view()
                .absolute()
                .left(px(left + spine))
                .top(px(top + h + FLOOR_GAP * scale))
                .w(px((visual_width - spine).max(1.0)))
                .h(px(1.0))
                .bg(palette().line),
        )
        .child(
            view()
                .absolute()
                .left(px(left
                    + selected_slot as f32 * pitch
                    + spine
                    + cover * 0.33
                    - 10.0 * scale))
                .top(px(top + h + MARK_GAP * scale))
                .w(px(21.0 * scale))
                .h(px(2.0 * scale))
                .bg(palette().accent),
        );
    bank
}

fn bank_slots(count: usize, selected: usize) -> Vec<usize> {
    if count <= 5 {
        let offset = (selected + count - count / 2) % count;
        (0..count).map(|slot| (slot + offset) % count).collect()
    } else {
        let start = selected.saturating_sub(2).min(count - 5);
        (start..start + 5).collect()
    }
}

#[allow(clippy::too_many_arguments)]
fn bank_book(
    state: AppState,
    book: Book,
    index: usize,
    active: bool,
    x: f32,
    y: f32,
    cover: f32,
    height: f32,
    spine: f32,
    scale: f32,
) -> View {
    let palette = palette();
    let title = book.title.clone();
    let id = book.id.clone();
    let pick = state.clone();
    let selected = active;
    let ink = if selected { palette.paper } else { palette.ink };
    let spine_bg = if selected {
        palette.ink
    } else {
        palette.shelf_mid
    };
    let face_bg = if selected {
        palette.card
    } else {
        palette.shelf_edge
    };
    let code = format!("{:02}", index + 1);
    let title_size = (10.5 * scale).clamp(7.0, 10.5);
    let face = if selected {
        view()
            .relative()
            .w_full()
            .h_full()
            .child(book_face(book, cover_tint(&title), cover))
    } else {
        view().w_full().h_full().relative().bg(face_bg).child(
            text(format!("NO.{:03}", index + 1))
                .absolute()
                .left(px(12.0 * scale))
                .top(px(9.0 * scale))
                .font_family(mono_family())
                .text_size(px((6.0 * scale).clamp(4.5, 6.0)))
                .letter_spacing(px(0.5))
                .text_color(palette.faint),
        )
    };

    view()
        .absolute()
        .left(px(x))
        .top(px(y))
        .w(px(spine + cover))
        .h(px(height + cover * FACE_OVERHANG))
        .z_index(if selected { 50 } else { 10 + index as i32 })
        .role(AccessibilityRole::Button)
        .label({
            let action = if selected {
                t!("library.open")
            } else {
                t!("library.select")
            };
            format!("{title}，{action}")
        })
        .on_press(move || {
            if selected {
                pick.open(id.clone());
            } else {
                pick.select(index);
            }
        })
        // The spine face: a narrow, slightly sheared front.
        .child(
            view()
                .absolute()
                .left(px(0.0))
                .top(px(0.0))
                .w(px(spine))
                .h(px(height))
                .origin_top_left()
                .skew_y(deg(5.71))
                .overflow_hidden()
                .bg(spine_bg)
                .border_1()
                .border_color(if selected {
                    palette.ink
                } else {
                    palette.line_strong
                })
                .child(
                    text(code)
                        .absolute()
                        .top(px(12.0 * scale))
                        .left(px(0.0))
                        .right(px(0.0))
                        .text_center()
                        .font_family(mono_family())
                        .text_size(px((6.0 * scale).clamp(4.5, 6.0)))
                        .text_color(ink)
                        .opacity(0.55),
                )
                .child(spine_title(&title, ink, title_size, scale))
                .child(
                    view()
                        .absolute()
                        .left(px(spine / 2.0 - 2.0 * scale))
                        .bottom(px(11.0 * scale))
                        .w(px(4.0 * scale))
                        .h(px(4.0 * scale))
                        .rounded_full()
                        .bg(ink)
                        .opacity(0.45),
                ),
        )
        // The cover face: one shallow projection, no top cap and no shadow.
        .child(
            view()
                .absolute()
                .left(px(spine))
                .top(px(spine * FACE_LIFT))
                .w(px(cover))
                .h(px(height))
                .origin_top_left()
                .scale_x(FACE_PROJECTION)
                .skew_y(deg(-24.44))
                .overflow_hidden()
                .bg(face_bg)
                .border_1()
                .border_color(if selected { palette.ink } else { palette.line })
                .child(face),
        )
}

/// Vertical title on a spine: CJK stacked, Latin turned on its side.
fn spine_title(title: &str, ink: AdaptiveColor, size: f32, scale: f32) -> View {
    let cjk = title.chars().any(|character| character as u32 >= 0x2e80);
    if !cjk {
        return view()
            .absolute()
            .left(px(11.0 * scale))
            .top(px(35.0 * scale))
            .w(px(SHELF.cover * scale))
            .h(px(14.0 * scale))
            .origin_top_left()
            .rotate(deg(90.0))
            .overflow_hidden()
            .child(
                text(title.to_owned())
                    .number_of_lines(1)
                    .font_family(display_family())
                    .text_size(px((7.5 * scale).clamp(5.5, 7.5)))
                    .letter_spacing(px(0.4))
                    .text_color(ink),
            );
    }
    let mut column = view()
        .absolute()
        .left(px(0.0))
        .right(px(0.0))
        .top(px(34.0 * scale))
        .flex_col()
        .items_center()
        .gap(px(1.0 * scale))
        .overflow_hidden();
    for character in title.chars().take(8) {
        column = column.child(
            text(character.to_string())
                .font_family(display_family())
                .text_size(px(size))
                .line_height(px(size * 1.08))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(ink),
        );
    }
    column
}

#[cfg(test)]
mod tests {
    use super::{FACE_OVERHANG, FACE_PROJECTION, SHELF, bank_slots};

    #[test]
    fn the_selected_book_sits_in_the_middle() {
        assert_eq!(bank_slots(5, 0), vec![3, 4, 0, 1, 2]);
        assert_eq!(bank_slots(5, 2), vec![0, 1, 2, 3, 4]);
        assert_eq!(bank_slots(3, 0), vec![2, 0, 1]);
        assert_eq!(bank_slots(1, 0), vec![0]);
    }

    #[test]
    fn a_large_library_keeps_five_books_around_the_selection() {
        assert_eq!(bank_slots(8, 4), vec![2, 3, 4, 5, 6]);
        assert_eq!(bank_slots(8, 7), vec![3, 4, 5, 6, 7]);
    }

    #[test]
    fn the_bank_fits_its_design_board() {
        const {
            assert!(
                SHELF.top + SHELF.book + SHELF.cover * FACE_OVERHANG <= SHELF.height,
                "the scene is clipped below its own board"
            );
        }
        const {
            assert!(
                4.0 * SHELF.pitch + SHELF.spine + SHELF.cover * FACE_PROJECTION <= SHELF.width,
                "five books are wider than the board"
            );
        }
    }
}
