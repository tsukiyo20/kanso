//! The physical archive shelf: a packed bank of paper volumes.
//!
//! The books overlap; only the pulled-out volume shows its whole cover. A
//! drag or wheel moves one animated offset across the bank and springs it to
//! the nearest volume; the same offset drives each volume's extraction. The
//! projection is one isometric plane: spine, top face and cover share the
//! same depth vector. No wood, no photographic light, no second palette.

use nsh_core::prelude::*;
use sukima_core::Book;

use crate::state::AppState;
use crate::theme::cover_tint;
use crate::ui::button;
use crate::ui::tokens::{display_family, mono_family, palette, shelf_ground, spine_shade};
use crate::widgets::cover::book_face;

/// The shelf in its design space, in points. The stage scales the whole
/// drawing uniformly. See `docs/engineering-standards.md`.
#[derive(Debug, Clone, Copy)]
struct ShelfScene {
    /// The design height of the stage.
    stage: f32,
    /// The uncut top of a standing book at rest.
    top: f32,
    /// The cover's unprojected width.
    cover: f32,
    /// The standing height of a book.
    body: f32,
    /// The sheared spine's width.
    spine: f32,
    /// The distance between adjacent volumes.
    pitch: f32,
}

const SHELF: ShelfScene = ShelfScene {
    stage: 500.0,
    top: 190.0,
    cover: 160.0,
    body: 260.0,
    spine: 20.0,
    pitch: 36.0,
};

/// The isometric depth vector, per point of cover width.
const DEPTH_X: f32 = 0.66;
const DEPTH_Y: f32 = -0.30;
/// How far a centred book leaves the bank at full weight.
const PULL: f32 = 0.84;
/// How far the cover face starts below the spine's top.
const FACE_LIFT: f32 = 0.10;
/// The cover face's overhang below the standing body.
const FACE_OVERHANG: f32 = 0.30;
/// The full extraction window, in pitches, from the reference shelf.
const WEIGHT_RADIUS: f32 = 1.48;

/// The bank keeps enough copies to fill the viewport even with a very
/// small collection, so the shelf never looks like a sparse diagram.
const MAX_COPIES: usize = 8;

/// The sizes the current stage uses, derived from the design board.
#[derive(Debug, Clone, Copy)]
struct ShelfMetrics {
    scale: f32,
    top: f32,
    cover: f32,
    body: f32,
    spine: f32,
    pitch: f32,
    footprint: f32,
    pull_x: f32,
}

impl ShelfMetrics {
    fn for_stage(stage_height: f32) -> Self {
        let scale = (stage_height / SHELF.stage).clamp(0.55, 1.05);
        let cover = SHELF.cover * scale;
        let spine = SHELF.spine * scale;
        let pull = cover * PULL;
        Self {
            scale,
            top: SHELF.top * scale,
            cover,
            body: SHELF.body * scale,
            spine,
            pitch: SHELF.pitch * scale,
            footprint: spine + cover * DEPTH_X,
            pull_x: pull * DEPTH_X,
        }
    }

    /// How far a centred volume is shifted out of the bank.
    fn extraction(&self, weight: AnimatedNode) -> (AnimatedNode, AnimatedNode) {
        let w2 = weight.mul(&weight);
        let lift = w2.mul(3.0).sub(&w2.mul(&weight).mul(2.0));
        let pull = weight
            .mul(self.cover * PULL)
            .mul(&weight.mul(-0.24).add(1.24));
        let x = pull.mul(-DEPTH_X);
        let y = pull.mul(-DEPTH_Y).sub(&lift.mul(self.body * 0.60));
        (x, y)
    }
}

/// Draws the archive bank. `selected` is the initial centre only; after
/// that the scroll position is the source of truth and the state follows
/// it when it comes to rest.
pub fn archive_bank(
    state: AppState,
    books: &[Book],
    selected: usize,
    width: f32,
    stage_height: f32,
) -> impl IntoElement {
    let count = books.len();
    if count == 0 {
        return view().absolute().inset_0();
    }
    let metrics = ShelfMetrics::for_stage(stage_height);
    let copies = copies_for(count, width, metrics.pitch);
    let lanes = count * copies;
    let content_width = metrics.content_width(width, lanes);
    let initial_lane = if copies > 1 {
        (copies / 2) * count + selected.min(count - 1)
    } else {
        selected.min(count - 1)
    };
    let initial = metrics.rest(initial_lane);
    let shift = animated_value(initial);
    let offset = signal(initial);
    let active_lane = signal(initial_lane);

    let follow = state.clone();
    let follow_shift = shift;
    let follow_offset = offset;
    let follow_active = active_lane;
    effect(move || {
        let index = follow.selected_index();
        let now = follow_offset.get_untracked();
        let lane = nearest_lane(index, count, copies, now, &metrics);
        let target = metrics.rest(lane);
        if (now - target).abs() > 0.5 {
            settle(&follow_shift, target);
            follow_offset.set(target);
            follow_active.set(lane);
        }
    });

    let mut row = view()
        .absolute()
        .left(px(0.0))
        .top(px(0.0))
        .w(px(content_width))
        .h(px(stage_height))
        .relative()
        .flex_none()
        .child(floor(metrics, content_width, lanes, width));
    for lane in 0..lanes {
        row = row.child(book_shadow(metrics, lane, width, active_lane));
    }
    for lane in 0..lanes {
        let index = lane % count;
        let Some(book) = books.get(index).cloned() else {
            continue;
        };
        row = row.child(bank_book(
            state.clone(),
            book,
            index,
            lane,
            width,
            count,
            copies,
            metrics,
            &shift,
            offset,
            active_lane,
        ));
    }

    let drag_end_state = state.clone();
    let drag_end_shift = shift;
    let drag_end_offset = offset;
    let drag_end_active = active_lane;
    let wheel_state = state.clone();
    let wheel_shift = shift;
    let wheel_offset = offset;
    let wheel_active = active_lane;
    let last_step = std::rc::Rc::new(std::cell::Cell::new(None::<std::time::Instant>));
    view()
        .absolute()
        .inset_0()
        .overflow_hidden()
        .pan_values(Some(&shift), None)
        .on_pan_end(move |event: &PanEvent| {
            let now = event
                .value_x
                .unwrap_or_else(|| drag_end_offset.get_untracked());
            let projected = now - event.velocity_x * 0.18;
            let lane = ((projected - metrics.pull_x) / metrics.pitch)
                .round()
                .clamp(0.0, (lanes - 1) as f32) as usize;
            let target = metrics.rest(lane);
            settle(&drag_end_shift, target);
            drag_end_offset.set(target);
            drag_end_active.set(lane);
            drag_end_state.select(lane % count);
        })
        .on_wheel(move |event: &WheelEvent| {
            let (x, y) = match event.delta {
                WheelDelta::Points(point) => (point.x.0, point.y.0),
                WheelDelta::Lines(point) => (point.x * 34.0, point.y * 34.0),
            };
            let delta = if x.abs() > y.abs() { x } else { y };
            if delta.abs() < 0.5 {
                return;
            }
            let now = std::time::Instant::now();
            if last_step
                .get()
                .is_some_and(|last| now.duration_since(last).as_millis() < 90)
            {
                return;
            }
            last_step.set(Some(now));
            let lane = active_lane.get_untracked();
            let next = if delta > 0.0 {
                (lane + 1).min(lanes - 1)
            } else {
                lane.saturating_sub(1)
            };
            let target = metrics.rest(next);
            settle(&wheel_shift, target);
            wheel_offset.set(target);
            wheel_active.set(next);
            wheel_state.select(next % count);
        })
        .child(row.bind_translate_x(&shift.mul(-1.0)))
}

/// One spring for every snap; reduced motion sets the value at once.
fn settle(shift: &AnimatedValue, target: f32) {
    if reduce_motion() {
        shift.set(target);
    } else {
        shift.spring(target, Spring::new(260.0).damping_ratio(0.78));
    }
}

fn copies_for(count: usize, viewport: f32, pitch: f32) -> usize {
    if count < 2 {
        return 1;
    }
    let target = (viewport / pitch).ceil() as usize + 4;
    target.div_ceil(count).clamp(1, MAX_COPIES)
}

fn nearest_lane(
    index: usize,
    count: usize,
    copies: usize,
    current: f32,
    metrics: &ShelfMetrics,
) -> usize {
    if copies == 1 {
        return index.min(count.saturating_sub(1));
    }
    let mut best = index;
    let mut distance = f32::INFINITY;
    for copy in 0..copies {
        let lane = copy * count + index;
        let d = (metrics.rest(lane) - current).abs();
        if d < distance {
            distance = d;
            best = lane;
        }
    }
    best
}

impl ShelfMetrics {
    fn content_width(self, viewport: f32, lanes: usize) -> f32 {
        let pad = (viewport - self.footprint) / 2.0 + self.pull_x;
        pad * 2.0 + (lanes.saturating_sub(1)) as f32 * self.pitch + self.footprint
    }

    /// The scroll offset that centres `lane`.
    fn rest(self, lane: usize) -> f32 {
        lane as f32 * self.pitch + self.pull_x
    }

    /// The x of a lane's unprojected left edge in the content.
    fn lane_x(self, lane: usize, viewport: f32) -> f32 {
        let pad = (viewport - self.footprint) / 2.0 + self.pull_x;
        pad + lane as f32 * self.pitch
    }
}

/// A contact shadow at the base of each volume. The book lifts out of it;
/// the shadow itself stays on the shelf.
fn book_shadow(
    metrics: ShelfMetrics,
    lane: usize,
    viewport: f32,
    active_lane: Signal<usize>,
) -> View {
    view()
        .absolute()
        .left(px(metrics.lane_x(lane, viewport) + metrics.spine * 0.6))
        .top(px(metrics.top + metrics.body - 5.0 * metrics.scale))
        .w(px(metrics.cover * DEPTH_X * 0.82))
        .h(px(10.0 * metrics.scale))
        .rounded_full()
        .bg(palette().line)
        .z_index(move || if active_lane.get() == lane { 999 } else { 0 })
        .opacity(move || {
            if active_lane.get() == lane {
                0.32_f32
            } else {
                0.08_f32
            }
        })
}

fn floor(metrics: ShelfMetrics, width: f32, lanes: usize, viewport: f32) -> impl IntoElement {
    let painter = move || {
        let mut painter = Painter::new().fill_color(shelf_ground()).global_alpha(0.55);
        for lane in 0..lanes {
            let x = metrics.lane_x(lane, viewport);
            let base = metrics.top + metrics.body;
            let depth = (metrics.cover * DEPTH_X, metrics.cover * DEPTH_Y);
            painter = painter
                .begin_path()
                .move_to(x, base)
                .line_to(x + metrics.spine, base + metrics.spine * FACE_LIFT)
                .line_to(
                    x + metrics.spine + depth.0,
                    base + metrics.spine * FACE_LIFT + depth.1,
                )
                .line_to(x + depth.0, base + depth.1)
                .close_path()
                .fill();
        }
        painter
    };
    canvas(painter)
        .absolute()
        .left(px(0.0))
        .top(px(0.0))
        .w(px(width))
        .h(px(metrics.top
            + metrics.body
            + metrics.cover * FACE_OVERHANG))
        .text_color(palette().line)
        .opacity(0.72)
}

#[allow(clippy::too_many_arguments)]
fn bank_book(
    state: AppState,
    book: Book,
    index: usize,
    lane: usize,
    viewport: f32,
    count: usize,
    copies: usize,
    metrics: ShelfMetrics,
    scroll: &AnimatedValue,
    offset: Signal<f32>,
    active_lane: Signal<usize>,
) -> View {
    let palette = palette();
    let title = book.title.clone();
    let id = book.id.clone();
    let selected = computed(move || active_lane.get() == lane);
    let rest = metrics.rest(lane);
    let points = [
        rest - WEIGHT_RADIUS * metrics.pitch,
        rest - metrics.pitch,
        rest - metrics.pitch * 0.5,
        rest,
        rest + metrics.pitch * 0.5,
        rest + metrics.pitch,
        rest + WEIGHT_RADIUS * metrics.pitch,
    ];
    let weight = scroll.interpolate(&points, &[0.0, 0.24, 0.74, 1.0, 0.74, 0.24, 0.0]);
    let (pull_x, pull_y) = metrics.extraction(weight);
    let press = state.clone();
    let press_shift = *scroll;
    let press_offset = offset;
    let press_active = active_lane;
    let on_press = move || {
        if selected.get() && (press_offset.get_untracked() - rest).abs() < metrics.pitch * 0.35 {
            press.open(id.clone());
        } else {
            // Every copy is the same volume. Centre the middle copy so the
            // chosen book never lands at a blank edge of the loop.
            let target_lane = (copies / 2) * count + index;
            let target = metrics.rest(target_lane);
            press.select(index);
            press_offset.set(target);
            press_active.set(target_lane);
            settle(&press_shift, target);
        }
    };
    let ink = move || {
        if selected.get() {
            palette.paper
        } else {
            palette.ink
        }
    };
    let spine_bg = move || {
        if selected.get() {
            palette.ink
        } else {
            palette.shelf_mid
        }
    };
    let face_bg = move || {
        if selected.get() {
            palette.card
        } else {
            palette.shelf_edge
        }
    };
    let title_size = (metrics.cover * 0.075).clamp(6.5, 11.0);
    let code_size = (metrics.cover * 0.046).clamp(4.5, 6.5);
    let cap_height = -DEPTH_Y * metrics.cover + metrics.spine * FACE_LIFT;
    let face_book = book.clone();
    let face_title = title.clone();
    let face = dynamic(move || {
        if selected.get() {
            view()
                .relative()
                .w_full()
                .h_full()
                .bg(palette.card)
                .p(px(6.0 * metrics.scale))
                .child(book_face(
                    face_book.clone(),
                    cover_tint(&face_title),
                    metrics.cover - 12.0 * metrics.scale,
                ))
                .child(
                    text(format!("NO.{:03}", index + 1))
                        .absolute()
                        .left(px(7.0 * metrics.scale))
                        .top(px(2.0 * metrics.scale))
                        .font_family(mono_family())
                        .text_size(px(code_size * 0.85))
                        .letter_spacing(px(0.5))
                        .text_color(palette.faint),
                )
                .into_element()
        } else {
            view()
                .w_full()
                .h_full()
                .bg(face_bg)
                .child(
                    text(format!("NO.{:03}", index + 1))
                        .absolute()
                        .left(px(10.0 * metrics.scale))
                        .top(px(8.0 * metrics.scale))
                        .font_family(mono_family())
                        .text_size(px(code_size))
                        .letter_spacing(px(0.5))
                        .text_color(palette.faint),
                )
                .into_element()
        }
    });
    let cover = view()
        .absolute()
        .left(px(metrics.spine))
        .top(px(cap_height + metrics.spine * FACE_LIFT))
        .w(px(metrics.cover))
        .h(px(metrics.body))
        .origin_top_left()
        .scale_x(DEPTH_X)
        .skew_y(deg(-24.44))
        .overflow_hidden()
        .bg(face_bg)
        .border_1()
        .border_color(move || {
            if selected.get() {
                palette.ink
            } else {
                palette.line
            }
        })
        .child(face)
        .child(
            view()
                .absolute()
                .right(px(0.0))
                .top(px(0.0))
                .bottom(px(0.0))
                .w(px(3.0 * metrics.scale))
                .bg(palette.shelf_edge)
                .opacity(0.38),
        );
    let spine = view()
        .absolute()
        .left(px(0.0))
        .top(px(cap_height))
        .w(px(metrics.spine))
        .h(px(metrics.body))
        .origin_top_left()
        .skew_y(deg(5.71))
        .overflow_hidden()
        .bg(spine_bg)
        .border_1()
        .border_color(move || {
            if selected.get() {
                palette.ink
            } else {
                palette.line_strong
            }
        })
        .child({
            let (from, to) = spine_shade();
            view()
                .absolute()
                .inset_0()
                .bg_linear_to_r()
                .gradient_from(from)
                .gradient_to(to)
        })
        .child(
            text(format!("{:02}", index + 1))
                .absolute()
                .top(px(9.0 * metrics.scale))
                .left(px(0.0))
                .right(px(0.0))
                .text_center()
                .font_family(mono_family())
                .text_size(px(code_size))
                .text_color(ink)
                .opacity(0.55),
        )
        .child(spine_title(&title, ink, title_size, metrics.scale))
        .child(
            view()
                .absolute()
                .left(px(metrics.spine / 2.0 - 2.0 * metrics.scale))
                .bottom(px(8.0 * metrics.scale))
                .w(px(4.0 * metrics.scale))
                .h(px(4.0 * metrics.scale))
                .rounded_full()
                .bg(ink)
                .opacity(0.45),
        );
    let content = view()
        .relative()
        .w(px(metrics.spine + metrics.cover))
        .h(px(cap_height
            + metrics.body
            + metrics.cover * FACE_OVERHANG))
        .child(top_cap(metrics))
        .child(spine)
        .child(cover);
    let label = format!("{title}，{}", t!("library.select"));
    let target = button::scene(label, false, on_press, content);
    view()
        .absolute()
        .left(px(metrics.lane_x(lane, viewport)))
        .top(px(metrics.top - cap_height))
        .w(px(metrics.spine + metrics.cover))
        .h(px(cap_height
            + metrics.body
            + metrics.cover * FACE_OVERHANG))
        .z_index(move || {
            if selected.get() {
                1000
            } else {
                10 + lane as i32
            }
        })
        .bind_translate_x(&pull_x)
        .bind_translate_y(&pull_y)
        .child(target)
}

fn top_cap(metrics: ShelfMetrics) -> impl IntoElement {
    let cover = metrics.cover;
    let spine = metrics.spine;
    let y = -DEPTH_Y * cover;
    let width = spine + cover * DEPTH_X;
    let height = y + spine * FACE_LIFT;
    let cap = if dark() {
        palette().shelf_mid.dark
    } else {
        palette().shelf_mid.light
    };
    let edge = if dark() {
        palette().line_strong.dark
    } else {
        palette().line_strong.light
    };
    let painter = move || {
        let path = |painter: Painter| {
            painter
                .begin_path()
                .move_to(0.0, y)
                .line_to(spine, y + spine * FACE_LIFT)
                .line_to(spine + cover * DEPTH_X, spine * FACE_LIFT)
                .line_to(cover * DEPTH_X, 0.0)
                .close_path()
        };
        let mut painter = path(Painter::new().fill_color(cap)).fill();
        painter = path(painter.stroke_color(edge).line_width(0.6)).stroke();
        painter
    };
    canvas(painter)
        .absolute()
        .left(px(0.0))
        .top(px(0.0))
        .w(px(width))
        .h(px(height))
}

/// Vertical title on a spine: CJK stacked, Latin turned on its side.
fn spine_title(
    title: &str,
    ink: impl Fn() -> AdaptiveColor + Copy + 'static,
    size: f32,
    scale: f32,
) -> View {
    let cjk = title.chars().any(|character| character as u32 >= 0x2e80);
    if !cjk {
        return view()
            .absolute()
            .left(px(6.0 * scale))
            .top(px(30.0 * scale))
            .w(px(150.0 * scale))
            .h(px(12.0 * scale))
            .origin_top_left()
            .rotate(deg(90.0))
            .overflow_hidden()
            .child(
                text(title.to_owned())
                    .number_of_lines(1)
                    .font_family(display_family())
                    .text_size(px((6.0 * scale).clamp(4.5, 7.5)))
                    .letter_spacing(px(0.3))
                    .text_color(ink),
            );
    }
    let mut column = view()
        .absolute()
        .left(px(0.0))
        .right(px(0.0))
        .top(px(30.0 * scale))
        .flex_col()
        .items_center()
        .gap(px(0.5 * scale))
        .overflow_hidden();
    for character in title.chars().take(9) {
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
    use super::{ShelfMetrics, copies_for, nearest_lane};

    #[test]
    fn a_small_bank_loops_to_fill_the_shelf() {
        let metrics = ShelfMetrics::for_stage(400.0);
        assert_eq!(copies_for(1, 700.0, metrics.pitch), 1);
        assert!(copies_for(5, 700.0, metrics.pitch) >= 4);
        assert!(copies_for(40, 700.0, metrics.pitch) <= 2);
    }

    #[test]
    fn the_nearest_copy_keeps_a_selection_from_jumping() {
        let metrics = ShelfMetrics::for_stage(400.0);
        let count = 5;
        let copies = 6;
        let lane = nearest_lane(2, count, copies, metrics.rest(17), &metrics);
        assert_eq!(lane, 17, "the middle copy is nearest");
        let lane = nearest_lane(2, count, copies, metrics.rest(2), &metrics);
        assert_eq!(lane, 2, "the first copy is nearest at the start");
    }

    #[test]
    fn the_extraction_window_is_symmetric() {
        let metrics = ShelfMetrics::for_stage(400.0);
        let rest = metrics.rest(3);
        assert!(rest > 0.0);
        assert!((metrics.rest(4) - rest - metrics.pitch).abs() < 1e-3);
    }
}
