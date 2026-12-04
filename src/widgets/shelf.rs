//! The physical archive shelf: a packed bank of paper volumes.
//!
//! Every volume keeps its own face; the queue recedes under a paper veil
//! while the centred volume is pulled out and lifted. A drag or wheel moves
//! one logical offset through an infinite pool and springs it to the nearest
//! volume; the same offset drives every volume's extraction. The projection
//! is one isometric plane: spine, top face and cover share the same depth
//! vector. Covers paint first, then the cap, then the spine, the reference's
//! physical occlusion order. No wood, no photographic light, no second
//! palette.

use std::time::Duration;

use nsh_core::canvas::CanvasGradient;
use nsh_core::prelude::*;
use sukima_core::Book;

use crate::state::AppState;
use crate::theme::cover_tint;
use crate::ui::button;
use crate::ui::tokens::{
    display_family, mono_family, palette, resolve, shelf_cap, shelf_cap_edge, shelf_ground,
    spine_shade,
};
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

/// Extra lanes on each side of the visible centre, so the bank still fills
/// the viewport after a wrap. Two are the physical buffer; one covers the
/// pulled cover's overhang.
const EDGE_BUFFER: usize = 3;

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

/// Draws the archive bank. `selected` is the initial centre only; after that
/// the scroll position is the source of truth, and `shelf_index` is the
/// index the header and detail show while the bank is in motion. The bank
/// is an infinite pool: the logical offset is unbounded, while the visible
/// copy cycles inside a fixed pool exactly as the reference shelf does.
pub fn archive_bank(
    state: AppState,
    books: &[Book],
    selected: usize,
    shelf_index: Signal<usize>,
    stage_ref: ElementRef,
    width: f32,
    stage_height: f32,
) -> impl IntoElement {
    let count = books.len();
    if count == 0 {
        return view().absolute().inset_0();
    }
    let metrics = ShelfMetrics::for_stage(stage_height);
    let (edge, lanes) = metrics.pool(count, width);
    let content_width = metrics.content_width(width, lanes);
    let initial_lane = edge + selected.min(count - 1);
    let initial = metrics.rest(initial_lane);
    let shift = animated_value(initial);
    let offset = signal(initial);
    let active_lane = signal(initial_lane);
    let dragging = signal(false);
    let display = metrics.display(*shift.node(), edge, count);

    let follow = state.clone();
    let follow_shift = shift;
    let follow_offset = offset;
    let follow_active = active_lane;
    let follow_index = shelf_index;
    effect(move || {
        let index = follow.selected_index();
        let now = follow_offset.get_untracked();
        let lane = edge + index.min(count - 1);
        let target = metrics.target_for(now, lane, edge, count);
        if (now - target).abs() > 0.5 {
            settle(&follow_shift, target);
            follow_offset.set(target);
            follow_active.set(lane);
            follow_index.set(index);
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
        .child(floor(metrics, content_width, lanes, width))
        .child(
            view()
                .absolute()
                .left(px(0.0))
                .top(px(metrics.top + metrics.body))
                .w(px(content_width))
                .h(px(1.0))
                .bg(palette().line)
                .opacity(0.65),
        )
        .child({
            let line = resolve(palette().line);
            let pad = (width - metrics.footprint) / 2.0 + metrics.pull_x;
            view()
                .absolute()
                .left(px(pad + metrics.spine * 0.5))
                .top(px(metrics.top + metrics.body - 7.0 * metrics.scale))
                .w(px(metrics.cover * DEPTH_X * 0.96))
                .h(px(14.0 * metrics.scale))
                .rounded_full()
                .bg_linear_to_b()
                .gradient_from(line.opacity(0.30))
                .gradient_to(line.opacity(0.0))
        });
    for lane in 0..lanes {
        let index = book_index(lane, edge, count);
        let Some(book) = books.get(index).cloned() else {
            continue;
        };
        row = row.child(bank_book(
            state.clone(),
            book,
            index,
            lane,
            edge,
            width,
            count,
            metrics,
            display,
            shift,
            offset,
            active_lane,
            stage_ref,
        ));
    }

    let drag_state = state.clone();
    let drag_end_shift = shift;
    let drag_end_offset = offset;
    let drag_end_active = active_lane;
    let drag_index = shelf_index;
    let drag_watch = dragging;
    let drag_generation = std::rc::Rc::new(std::cell::Cell::new(0_u64));
    let drag_start_generation = drag_generation.clone();
    let drag_end_generation = drag_generation.clone();
    let wheel_state = state.clone();
    let wheel_shift = shift;
    let wheel_offset = offset;
    let wheel_active = active_lane;
    let wheel_index = shelf_index;
    let last_step = std::rc::Rc::new(std::cell::Cell::new(None::<std::time::Instant>));
    view()
        .absolute()
        .inset_0()
        .overflow_hidden()
        .pan_values(Some(&shift), None)
        .on_pan_start(move |_event: &PanEvent| {
            drag_watch.set(true);
            let generation = drag_start_generation.get() + 1;
            drag_start_generation.set(generation);
            let watch = drag_watch;
            let watch_shift = drag_end_shift;
            let watch_active = drag_end_active;
            let watch_index = drag_index;
            let generation_of = drag_start_generation.clone();
            spawn(async move {
                while watch.get_untracked() && generation_of.get() == generation {
                    let at = watch_shift.value().await;
                    if !watch.get_untracked() {
                        break;
                    }
                    let lane = metrics.focus_lane(at, edge, count);
                    if watch_active.get_untracked() != lane {
                        watch_active.set(lane);
                        watch_index.set(lane - edge);
                        haptic(Haptic::Selection);
                    }
                    timer(Duration::from_millis(16)).await;
                }
            });
        })
        .on_pan_end(move |event: &PanEvent| {
            drag_watch.set(false);
            drag_end_generation.set(drag_end_generation.get() + 1);
            let now = event
                .value_x
                .unwrap_or_else(|| drag_end_offset.get_untracked());
            let projected = now - event.velocity_x * 0.18;
            let lane = metrics.focus_lane(projected, edge, count);
            let target = metrics.target_for(now, lane, edge, count);
            settle(&drag_end_shift, target);
            drag_end_offset.set(target);
            drag_end_active.set(lane);
            let index = lane - edge;
            drag_index.set(index);
            drag_state.select(index);
            haptic(Haptic::Selection);
        })
        .on_wheel(move |event: &WheelEvent| {
            if count < 2 {
                return;
            }
            let (x, y) = match event.delta {
                WheelDelta::Points(point) => (point.x.0, point.y.0),
                WheelDelta::Lines(point) => (point.x * 34.0, point.y * 34.0),
            };
            let delta = if x.abs() > y.abs() { x } else { y };
            if delta.abs() < 0.5 {
                return;
            }
            let now_time = std::time::Instant::now();
            if last_step
                .get()
                .is_some_and(|last| now_time.duration_since(last).as_millis() < 90)
            {
                return;
            }
            last_step.set(Some(now_time));
            let now = wheel_offset.get_untracked();
            let lane = metrics.focus_lane(now, edge, count);
            let step = if delta > 0.0 { 1 } else { -1 };
            let next_index = ((lane - edge) as isize + step).rem_euclid(count as isize) as usize;
            let next = edge + next_index;
            let target = metrics.target_for(now, next, edge, count);
            settle(&wheel_shift, target);
            wheel_offset.set(target);
            wheel_active.set(next);
            wheel_index.set(next_index);
            wheel_state.select(next_index);
            haptic(Haptic::Selection);
        })
        .child(row.bind_translate_x(&display.mul(-1.0)))
}

/// One spring for every snap; reduced motion sets the value at once.
fn settle(shift: &AnimatedValue, target: f32) {
    if reduce_motion() {
        shift.set(target);
    } else {
        shift.spring(target, Spring::new(260.0).damping_ratio(0.78));
    }
}

/// The catalogue index of a physical lane. The pool's first centre lane,
/// `edge`, is always book 0; the copy at `edge + selected` is `selected`.
fn book_index(lane: usize, edge: usize, count: usize) -> usize {
    (lane as isize - edge as isize).rem_euclid(count.max(1) as isize) as usize
}

impl ShelfMetrics {
    /// The number of lanes on each side and the size of the whole pool.
    /// The pool repeats the catalogue; the centre copy stays at `edge`…
    /// `edge + count - 1`, so a wrap changes no pixels.
    fn pool(self, count: usize, viewport: f32) -> (usize, usize) {
        if count < 2 {
            return (0, 1);
        }
        let edge = (viewport / (2.0 * self.pitch)).ceil() as usize + EDGE_BUFFER;
        (edge, count + edge * 2)
    }

    fn cycle(self, count: usize) -> f32 {
        count.max(1) as f32 * self.pitch
    }

    /// The visible offset: the logical offset folded into one catalogue
    /// cycle around the first centre lane.
    fn display(self, shift: AnimatedNode, edge: usize, count: usize) -> AnimatedNode {
        let origin = self.rest(edge);
        shift.sub(origin).modulo(self.cycle(count)).add(origin)
    }

    fn wrap(self, shift: f32, edge: usize, count: usize) -> f32 {
        let origin = self.rest(edge);
        let cycle = self.cycle(count);
        origin + (shift - origin).rem_euclid(cycle)
    }

    /// The physical lane at the centre for a logical offset.
    fn focus_lane(self, shift: f32, edge: usize, count: usize) -> usize {
        let display = self.wrap(shift, edge, count);
        let lane = ((display - self.pull_x) / self.pitch).round() as isize;
        lane.clamp(edge as isize, (edge + count.max(1) - 1) as isize) as usize
    }

    /// The logical offset that centres `lane`, reached from `shift` by the
    /// shortest equivalent move. The result can pass through a wrap without
    /// changing what is on screen.
    fn target_for(self, shift: f32, lane: usize, edge: usize, count: usize) -> f32 {
        let cycle = self.cycle(count);
        let display = self.wrap(shift, edge, count);
        let target = self.rest(lane);
        let delta = (target - display + cycle * 0.5).rem_euclid(cycle) - cycle * 0.5;
        shift + delta
    }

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

fn floor(metrics: ShelfMetrics, width: f32, lanes: usize, viewport: f32) -> impl IntoElement {
    let painter = move || {
        let mut painter = Painter::new();
        let base = metrics.top + metrics.body;
        let depth = (metrics.cover * DEPTH_X, metrics.cover * DEPTH_Y);
        let tail = (-6.0 * metrics.scale, 6.0 * metrics.scale);
        let ground = shelf_ground();
        for lane in 0..lanes {
            let x = metrics.lane_x(lane, viewport);
            let front = (x + metrics.spine, base + metrics.spine * FACE_LIFT);
            let back = (x + depth.0, base + depth.1);
            let far = (
                x + metrics.spine + depth.0,
                base + metrics.spine * FACE_LIFT + depth.1,
            );
            let behind = (x + depth.0 + tail.0, base + depth.1 + tail.1);
            let start = (x, base);
            let gradient = CanvasGradient::linear(
                point(px(x + metrics.spine * 0.5), px(base)),
                point(px(back.0), px(back.1)),
            )
            .add_color_stop(percentage(0.0), ground.opacity(1.0))
            .add_color_stop(percentage(1.0), ground.opacity(0.0));
            painter = painter
                .fill_style(gradient)
                .begin_path()
                .move_to(start.0, start.1)
                .line_to(front.0, front.1)
                .line_to(far.0, far.1)
                .line_to(back.0, back.1)
                .line_to(behind.0, behind.1)
                .line_to(x + tail.0, base + tail.1)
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
            + metrics.cover * FACE_OVERHANG
            + 12.0))
}

#[allow(clippy::too_many_arguments)]
fn bank_book(
    state: AppState,
    book: Book,
    index: usize,
    lane: usize,
    edge: usize,
    viewport: f32,
    count: usize,
    metrics: ShelfMetrics,
    display: AnimatedNode,
    scroll: AnimatedValue,
    offset: Signal<f32>,
    active_lane: Signal<usize>,
    stage_ref: ElementRef,
) -> View {
    let palette = palette();
    let title = book.title.clone();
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
    let weight = display.interpolate(&points, &[0.0, 0.24, 0.74, 1.0, 0.74, 0.24, 0.0]);
    let (pull_x, pull_y) = metrics.extraction(weight);
    let press = state.clone();
    let press_shift = scroll;
    let press_offset = offset;
    let press_active = active_lane;
    let on_press = move || {
        let now = press_offset.get_untracked();
        let centred = metrics.focus_lane(now, edge, count) == lane;
        if selected.get() && centred {
            haptic(Haptic::Impact(HapticImpact::Soft));
            press.select(index);
            let state = press.clone();
            let stage = stage_ref;
            let source = selected_cover_source(metrics, viewport);
            spawn(async move {
                match stage.measure().await {
                    Some(measured) => {
                        state.open_detail_hero((
                            source.0 + measured.page.x.0,
                            source.1 + measured.page.y.0,
                            source.2,
                            source.3,
                        ));
                    }
                    None => state.open_detail(),
                }
            });
        } else {
            // Every copy is the same volume. Centre the copy at the pool's
            // centre lane, reached from where the bank is now by the
            // shortest equivalent move.
            let target_lane = edge + index;
            let target = metrics.target_for(now, target_lane, edge, count);
            press.select(index);
            press_offset.set(target);
            press_active.set(target_lane);
            settle(&press_shift, target);
            haptic(Haptic::Selection);
        }
    };
    let ink = move || palette.ink;
    let spine_bg = move || palette.shelf_mid;
    let face_bg = move || palette.card;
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
            // Every volume has a face, not only the pulled one. The queue
            // recedes under a paper veil, so the selected cover remains the
            // focus while the bank keeps the reference's solid overlap.
            view()
                .relative()
                .w_full()
                .h_full()
                .overflow_hidden()
                .bg(face_bg)
                .child(book_face(
                    face_book.clone(),
                    cover_tint(&face_title),
                    metrics.cover,
                ))
                .child(view().absolute().inset_0().bg(palette.paper).opacity(0.36))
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
        .skew_y(deg(-24.44))
        .scale_x(DEPTH_X)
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
        .child({
            let line = resolve(palette.line);
            view()
                .absolute()
                .left(px(0.0))
                .top(px(0.0))
                .bottom(px(0.0))
                .w(px(5.0 * metrics.scale))
                .bg_linear_to_r()
                .gradient_from(line.opacity(0.22))
                .gradient_to(line.opacity(0.0))
        })
        .child({
            let line = resolve(palette.line);
            view()
                .absolute()
                .left(px(0.0))
                .right(px(0.0))
                .top(px(0.0))
                .h(px(7.0 * metrics.scale))
                .bg_linear_to_b()
                .gradient_from(line.opacity(0.18))
                .gradient_to(line.opacity(0.0))
        })
        .child(
            view()
                .absolute()
                .right(px(0.0))
                .top(px(0.0))
                .bottom(px(0.0))
                .w(px(3.0 * metrics.scale))
                .bg(palette.shelf_edge)
                .opacity(0.38),
        )
        .child(
            view()
                .absolute()
                .left(px(0.0))
                .right(px(0.0))
                .bottom(px(0.0))
                .h(px(2.0 * metrics.scale))
                .bg(palette.line)
                .opacity(0.28),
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
        )
        .child(
            view()
                .absolute()
                .left(px(0.0))
                .right(px(0.0))
                .bottom(px(0.0))
                .h(px(2.0 * metrics.scale))
                .bg(palette.line)
                .opacity(0.28),
        );
    let content = view()
        .relative()
        .w(px(metrics.spine + metrics.cover))
        .h(px(cap_height
            + metrics.body
            + metrics.cover * FACE_OVERHANG))
        .child(cover)
        .child(top_cap(metrics))
        .child(spine);
    let label_title = title.clone();
    let label = move || {
        let action = if selected.get() {
            t!("library.details")
        } else {
            t!("library.select")
        };
        Some(format!("{label_title}，{action}").into())
    };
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

/// The selected cover's upright rectangle relative to the stage, before the
/// detail sheet has laid out. The flight starts here and lands on the sheet's
/// measured cover.
fn selected_cover_source(metrics: ShelfMetrics, viewport: f32) -> (f32, f32, f32, f32) {
    let width = metrics.cover;
    let height = width * 1.5;
    let pull = width * PULL;
    let pull_x = -pull * DEPTH_X;
    let pull_y = pull * -DEPTH_Y - metrics.body * 0.60;
    let left = viewport / 2.0 - width / 2.0 + pull_x;
    let top = metrics.top + metrics.spine * FACE_LIFT + pull_y + (metrics.body - height) / 2.0;
    (left, top, width, height)
}

fn top_cap(metrics: ShelfMetrics) -> impl IntoElement {
    let cover = metrics.cover;
    let spine = metrics.spine;
    let y = -DEPTH_Y * cover;
    let width = spine + cover * DEPTH_X;
    let height = y + spine * FACE_LIFT;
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
        let (lit, front) = shelf_cap();
        let gradient = CanvasGradient::linear(
            point(px(cover * DEPTH_X), px(0.0)),
            point(px(spine), px(y + spine * FACE_LIFT)),
        )
        .add_color_stop(percentage(0.0), lit)
        .add_color_stop(percentage(1.0), front);
        let mut painter = path(Painter::new().fill_style(gradient)).fill();
        painter = path(painter.stroke_color(shelf_cap_edge()).line_width(0.8)).stroke();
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
    use super::ShelfMetrics;

    #[test]
    fn the_pool_covers_a_viewport_and_its_overhang() {
        let metrics = ShelfMetrics::for_stage(400.0);
        let (edge, lanes) = metrics.pool(5, 700.0);
        assert!(edge * 2 + 5 == lanes);
        assert!(
            (lanes as f32) * metrics.pitch >= 700.0,
            "the pool must fill a 700 point stage"
        );
        assert_eq!(metrics.pool(1, 700.0), (0, 1));
    }

    #[test]
    fn the_centre_lane_is_the_selected_book() {
        let metrics = ShelfMetrics::for_stage(400.0);
        let count = 5;
        let (edge, _) = metrics.pool(count, 700.0);
        for selected in 0..count {
            assert_eq!(
                super::book_index(edge + selected, edge, count),
                selected,
                "the centre copy is the selected catalogue entry"
            );
        }
    }

    #[test]
    fn the_display_wraps_without_moving_the_bank() {
        let metrics = ShelfMetrics::for_stage(400.0);
        let count = 5;
        let (edge, _) = metrics.pool(count, 700.0);
        let cycle = metrics.cycle(count);
        let a = metrics.rest(edge + 2);
        let b = a + cycle;
        assert!((metrics.wrap(a, edge, count) - metrics.wrap(b, edge, count)).abs() < 1e-3);
        assert_eq!(
            metrics.focus_lane(a, edge, count),
            metrics.focus_lane(b, edge, count)
        );
    }

    #[test]
    fn a_target_takes_the_shortest_move_across_the_wrap() {
        let metrics = ShelfMetrics::for_stage(400.0);
        let count = 5;
        let (edge, _) = metrics.pool(count, 700.0);
        let cycle = metrics.cycle(count);
        let from = metrics.rest(edge + 1);
        let target = metrics.target_for(from, edge + 4, edge, count);
        assert!((target - from).abs() <= cycle * 0.5 + 1e-3);
        assert!(
            (metrics.wrap(target, edge, count) - metrics.rest(edge + 4)).abs() < 1e-3,
            "the chosen copy is centred after the move"
        );
    }

    #[test]
    fn the_cover_flight_starts_with_a_print_cover() {
        let metrics = ShelfMetrics::for_stage(460.0);
        let (x, y, width, height) = super::selected_cover_source(metrics, 600.0);
        assert!(x > 0.0 && y > 0.0);
        assert!((height - width * 1.5).abs() < 1e-3);
    }

    #[test]
    fn the_extraction_window_is_symmetric() {
        let metrics = ShelfMetrics::for_stage(400.0);
        let rest = metrics.rest(3);
        assert!(rest > 0.0);
        assert!((metrics.rest(4) - rest - metrics.pitch).abs() < 1e-3);
    }
}
