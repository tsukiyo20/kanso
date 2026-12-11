//! The physical archive shelf (v2): a crisp isometric bank of milk-paper volumes.
//!
//! Geometry and proportion follow the architectural paper-archive grammar:
//! slender spines, exact shared vertices across cover, top cap and spine,
//! per-volume isometric floor shadows that ride the same rail as each volume,
//! and lazy cover mounting so distant queue volumes remain pure milk paper.
//!
//! Desktop enhancements built on top of that baseline:
//! - Resting spines stay pure solid paper; the centred volume smoothly
//!   transitions into a high-contrast ink binding on the UI thread as it pulls
//!   out.
//! - Books currently being read carry a solid sage registration dot at the foot
//!   of the spine.
//! - Hovering any resting volume peeks it gently forward along the depth axis.
//! - An extracted volume casts a live diagonal shadow onto its immediate right
//!   neighbour's cover face.
//! - Multi-book collections loop symmetrically with soft paper-veil edge fades.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use nsh_core::canvas::CanvasGradient;
use nsh_core::prelude::*;
use sukima_core::{Book, BookFormat, BookSource};

use crate::state::AppState;
use crate::theme::cover_tint;
use crate::ui::button;
use crate::ui::tokens::{
    display_family, mono_family, palette, resolve, shelf_cap, shelf_cap_edge, shelf_cast_shadow,
    shelf_ground, shelf_hairline, shelf_hover_sheen, shelf_milk, shelf_spine_focus,
    shelf_spine_focus_ink, shelf_spine_focus_sub, shelf_spine_rest,
};
use crate::widgets::cover::book_face;

/// The shelf in its design space, in points. The stage scales the whole
/// drawing uniformly. See `docs/engineering-standards.md`.
#[derive(Debug, Clone, Copy)]
struct ShelfScene {
    /// The design height of the stage.
    stage: f32,
    /// The resting top of a standing book's spine.
    top: f32,
    /// The cover's unprojected width.
    cover: f32,
    /// The standing height of a book (slender ~1.81:1 proportion).
    body: f32,
    /// The sheared spine's width (~1:6.6 of cover width).
    spine: f32,
    /// The horizontal pitch between adjacent volumes.
    pitch: f32,
}

const SHELF: ShelfScene = ShelfScene {
    stage: 380.0,
    top: 116.0,
    cover: 128.0,
    body: 232.0,
    spine: 19.5,
    pitch: 31.5,
};

/// The isometric depth vector, per point of cover width.
pub const DEPTH_X: f32 = 0.66;
/// Gentle architectural depth slope.
const DEPTH_Y: f32 = -0.27;
/// Exact vertical skew angle in degrees matching `DEPTH_Y` under NSH's
/// `ScaleX * SkewY` composition (`atan(-0.27) ≈ -15.11°`).
pub const COVER_SKEW_DEG: f32 = -15.11;
/// Spine vertical shear (`atan(0.10) ≈ 5.71°`).
const FACE_LIFT: f32 = 0.10;
const SPINE_SKEW_DEG: f32 = 5.71;
/// How far a centred book pulls forward along the depth axis at full weight.
const PULL: f32 = 0.80;
/// Grounded vertical lift as a fraction of body height at full weight.
const LIFT_RATIO: f32 = 0.34;
/// The full extraction window, in pitches.
const WEIGHT_RADIUS: f32 = 1.48;
/// Extra buffer lanes on each side of an infinite pool so a wrap never exposes
/// a blank edge.
const EDGE_BUFFER: usize = 3;

/// Whether a collection of `count` books uses the infinite looping pool so the
/// pulled-out centre volume is always framed symmetrically on both sides.
pub fn is_infinite(count: usize) -> bool {
    count >= 2
}

/// Reading state visualised on the shelf via the silk ribbon and footer dot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReadingStatus {
    Unread,
    Reading,
    Finished,
}

fn reading_status(state: &AppState, book: &Book) -> ReadingStatus {
    let Some(progress) = state.progress(&book.id) else {
        return ReadingStatus::Unread;
    };
    if book.chapter_count > 0 && progress.chapter + 1 >= book.chapter_count {
        ReadingStatus::Finished
    } else {
        ReadingStatus::Reading
    }
}

/// The sizes the current stage uses, derived uniformly from `SHELF`.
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
    top_rise: f32,
}

impl ShelfMetrics {
    fn for_stage(stage_height: f32) -> Self {
        let scale = (stage_height / SHELF.stage).clamp(0.62, 1.12);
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
            top_rise: -DEPTH_Y * cover,
        }
    }

    /// How far a centred volume shifts out of the bank at `weight`.
    fn extraction(&self, weight: &AnimatedNode) -> (AnimatedNode, AnimatedNode) {
        let w2 = weight.mul(weight);
        let lift = w2.mul(3.0).sub(&w2.mul(weight).mul(2.0));
        let pull = weight
            .mul(self.cover * PULL)
            .mul(&weight.mul(-0.24).add(1.24));
        let x = pull.mul(-DEPTH_X);
        let y = pull.mul(-DEPTH_Y).sub(&lift.mul(self.body * LIFT_RATIO));
        (x, y)
    }

    /// Continuous cosine-squared extraction weight for `lane` at `display`.
    fn weight_for(&self, display: &AnimatedNode, lane: usize) -> AnimatedNode {
        let rest = self.rest(lane);
        let points = [
            rest - WEIGHT_RADIUS * self.pitch,
            rest - self.pitch,
            rest - self.pitch * 0.5,
            rest,
            rest + self.pitch * 0.5,
            rest + self.pitch,
            rest + WEIGHT_RADIUS * self.pitch,
        ];
        display.interpolate(&points, &[0.0, 0.24, 0.74, 1.0, 0.74, 0.24, 0.0])
    }

    /// Shallow architectural rail curve: gentle enough that every volume's
    /// feet stay grounded while keeping the row from feeling mechanically flat.
    fn rail_y(self, distance: f32) -> f32 {
        let distance = distance.clamp(-6.0, 6.0);
        (distance * 1.15 + distance * distance * 0.22) * self.scale
    }

    /// Animated rail offset for `lane` sampled across the visible window.
    fn rail(self, display: &AnimatedNode, lane: usize) -> AnimatedNode {
        let mut points = Vec::with_capacity(15);
        let mut values = Vec::with_capacity(15);
        for step in -7..=7 {
            let step = step as f32;
            points.push(self.rest(lane) + step * self.pitch);
            values.push(self.rail_y(-step));
        }
        display.interpolate(&points, &values)
    }

    /// The number of buffer lanes on each side and the total pool size.
    /// Small libraries (`count < INFINITE_THRESHOLD`) stay honest and finite;
    /// larger ones repeat around the centre slice so wrapping changes no pixels.
    fn pool(self, count: usize, viewport: f32) -> (usize, usize) {
        if !is_infinite(count) {
            return (0, count);
        }
        let edge = (viewport / (2.0 * self.pitch)).ceil() as usize + EDGE_BUFFER;
        (edge, count + edge * 2)
    }

    fn cycle(self, count: usize) -> f32 {
        count.max(1) as f32 * self.pitch
    }

    /// The visible scroll offset: wrapped in infinite mode, direct in finite mode.
    fn display(self, shift: AnimatedNode, edge: usize, count: usize) -> AnimatedNode {
        if !is_infinite(count) {
            return shift;
        }
        let origin = self.rest(edge);
        shift.sub(origin).modulo(self.cycle(count)).add(origin)
    }

    fn wrap(self, shift: f32, edge: usize, count: usize) -> f32 {
        if !is_infinite(count) {
            let max_lane = count.saturating_sub(1);
            return shift.clamp(self.rest(0), self.rest(max_lane));
        }
        let origin = self.rest(edge);
        let cycle = self.cycle(count);
        origin + (shift - origin).rem_euclid(cycle)
    }

    /// The physical lane at the centre for a logical offset.
    fn focus_lane(self, shift: f32, edge: usize, count: usize) -> usize {
        if count <= 1 {
            return 0;
        }
        let display = self.wrap(shift, edge, count);
        let lane = ((display - self.pull_x) / self.pitch).round() as isize;
        lane.clamp(edge as isize, (edge + count - 1) as isize) as usize
    }

    /// The logical offset that centres `lane`, taking the shortest equivalent
    /// path across wraps in infinite mode and moving directly in finite mode.
    fn target_for(self, shift: f32, lane: usize, edge: usize, count: usize) -> f32 {
        if !is_infinite(count) {
            return self.rest(lane.min(count.saturating_sub(1)));
        }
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

    /// The x of `lane`'s unprojected left edge inside the content strip.
    fn lane_x(self, lane: usize, viewport: f32) -> f32 {
        let pad = (viewport - self.footprint) / 2.0 + self.pull_x;
        pad + lane as f32 * self.pitch
    }
}

/// Draws the archive bank. `selected` is the initial centre; after that the
/// scroll offset owns the bank, and `shelf_index` stays in step at every
/// detent without rebuilding the stage.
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
    let infinite = is_infinite(count);
    let (edge, lanes) = metrics.pool(count, width);
    let content_width = metrics.content_width(width, lanes);
    let initial_lane = edge + selected.min(count - 1);
    let initial = metrics.rest(initial_lane);
    let shift = animated_value(initial);
    let offset = signal(initial);
    let active_lane = signal(initial_lane);
    let dragging = signal(false);
    let display = metrics.display(*shift.node(), edge, count);

    // Subtle depth-axis assembly on mount, skipped under reduced motion.
    let entrance = animated_value(if reduce_motion() { 1.0 } else { 0.0 });
    if !reduce_motion() {
        entrance.timing(1.0, 560.0, Easing::Curve(Curve::Cubic, EaseMode::Out));
    }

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

    // Pass 1: Per-volume isometric ground shadows (each moves with its lane's rail_y).
    let mut row = view()
        .absolute()
        .left(px(0.0))
        .top(px(0.0))
        .w(px(content_width))
        .h(px(stage_height))
        .relative()
        .flex_none();

    for lane in 0..lanes {
        row = row.child(volume_shadow(
            metrics,
            lane,
            width,
            &display,
            entrance.node(),
        ));
    }

    // Pass 2: Paint volumes strictly left-to-right (fixed physical occlusion order).
    let statuses: Vec<ReadingStatus> = books
        .iter()
        .map(|book| reading_status(&state, book))
        .collect();
    for lane in 0..lanes {
        let index = book_index(lane, edge, count);
        let Some(book) = books.get(index).cloned() else {
            continue;
        };
        let status = statuses
            .get(index)
            .copied()
            .unwrap_or(ReadingStatus::Unread);
        let prev_weight = if lane > 0 {
            Some(metrics.weight_for(&display, lane - 1))
        } else {
            None
        };
        row = row.child(bank_book(
            state.clone(),
            book,
            status,
            index,
            lane,
            edge,
            width,
            count,
            metrics,
            display,
            prev_weight,
            *entrance.node(),
            shift,
            offset,
            active_lane,
            dragging,
            stage_ref,
        ));
    }

    let drag_state = state.clone();
    let drag_end_shift = shift;
    let drag_end_offset = offset;
    let drag_end_active = active_lane;
    let drag_index = shelf_index;
    let drag_watch = dragging;
    let drag_generation = Rc::new(Cell::new(0_u64));
    let drag_start_generation = drag_generation.clone();
    let drag_end_generation = drag_generation.clone();

    let wheel_state = state.clone();
    let wheel_shift = shift;
    let wheel_offset = offset;
    let wheel_active = active_lane;
    let wheel_index = shelf_index;
    let wheel_generation = Rc::new(Cell::new(0_u64));

    let mut stage = view()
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
            if delta.abs() < 0.25 {
                return;
            }
            // Continuous desktop trackpad/wheel glide with magnetic settle.
            let now = wheel_offset.get_untracked();
            let raw_next = now + delta * 0.52;
            let next = if infinite {
                raw_next
            } else {
                raw_next.clamp(metrics.rest(0), metrics.rest(count - 1))
            };
            wheel_shift.set(next);
            wheel_offset.set(next);
            let lane = metrics.focus_lane(next, edge, count);
            if wheel_active.get_untracked() != lane {
                wheel_active.set(lane);
                wheel_index.set(lane - edge);
                haptic(Haptic::Selection);
            }
            let generation = wheel_generation.get() + 1;
            wheel_generation.set(generation);
            let gen_check = wheel_generation.clone();
            let settle_shift = wheel_shift;
            let settle_offset = wheel_offset;
            let settle_active = wheel_active;
            let settle_index = wheel_index;
            let settle_state = wheel_state.clone();
            set_timeout(Duration::from_millis(120), move || {
                if gen_check.get() != generation {
                    return;
                }
                let settled_now = settle_offset.get_untracked();
                let target_lane = metrics.focus_lane(settled_now, edge, count);
                let target = metrics.target_for(settled_now, target_lane, edge, count);
                settle(&settle_shift, target);
                settle_offset.set(target);
                settle_active.set(target_lane);
                let idx = target_lane - edge;
                settle_index.set(idx);
                settle_state.select(idx);
            });
        })
        .child(row.bind_translate_x(&display.mul(-1.0)));

    if infinite {
        let fade_w = (width * 0.16).clamp(56.0, 108.0);
        let paper = resolve(palette().paper);
        let paper_clear = paper.opacity(0.0);
        stage = stage
            .child(
                view()
                    .absolute()
                    .left(px(0.0))
                    .top(px(0.0))
                    .bottom(px(0.0))
                    .w(px(fade_w))
                    .z_index(40)
                    .pointer_events(PointerEvents::None)
                    .bg_linear_to_r()
                    .gradient_from(paper)
                    .gradient_to(paper_clear),
            )
            .child(
                view()
                    .absolute()
                    .right(px(0.0))
                    .top(px(0.0))
                    .bottom(px(0.0))
                    .w(px(fade_w))
                    .z_index(40)
                    .pointer_events(PointerEvents::None)
                    .bg_linear_to_r()
                    .gradient_from(paper_clear)
                    .gradient_to(paper),
            );
    }

    stage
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

/// Per-volume isometric floor shadow polygon moving in lockstep with `lane`'s
/// rail offset so the ground plane never disagrees with the standing feet.
fn volume_shadow(
    metrics: ShelfMetrics,
    lane: usize,
    viewport: f32,
    display: &AnimatedNode,
    entrance: &AnimatedNode,
) -> impl IntoElement {
    let spine = metrics.spine;
    let spine_drop = spine * FACE_LIFT;
    let dx = metrics.cover * DEPTH_X;
    let dy = metrics.cover * DEPTH_Y;
    let bleed = 11.0 * metrics.scale;
    let top_pad = -dy;
    let canvas_w = bleed + spine + dx;
    let canvas_h = top_pad + spine_drop + bleed;
    let painter = move || {
        let ground = shelf_ground();
        let ox = bleed;
        let oy = top_pad;
        let gradient = CanvasGradient::linear(
            point(px(ox + dx), px(oy + dy)),
            point(px(ox - bleed), px(oy + bleed)),
        )
        .add_color_stop(percentage(0.0), ground)
        .add_color_stop(percentage(1.0), ground.opacity(0.0));
        Painter::new()
            .fill_style(gradient)
            .begin_path()
            .move_to(ox, oy)
            .line_to(ox + spine, oy + spine_drop)
            .line_to(ox + spine + dx, oy + spine_drop + dy)
            .line_to(ox + dx, oy + dy)
            .line_to(ox + dx - bleed, oy + dy + bleed)
            .line_to(ox - bleed, oy + bleed)
            .close_path()
            .fill()
    };
    let rail = metrics.rail(display, lane);
    let asm = entrance.mul(-1.0).add(1.0).mul(30.0 * metrics.scale);
    let asm_x = asm.mul(DEPTH_X);
    let asm_y = asm.mul(DEPTH_Y);
    canvas(painter)
        .absolute()
        .left(px(metrics.lane_x(lane, viewport) - bleed))
        .top(px(metrics.top + metrics.body - top_pad))
        .w(px(canvas_w))
        .h(px(canvas_h))
        .pointer_events(PointerEvents::None)
        .bind_translate_x(&asm_x)
        .bind_translate_y(&rail.add(&asm_y))
}

#[allow(clippy::too_many_arguments)]
fn bank_book(
    state: AppState,
    book: Book,
    status: ReadingStatus,
    index: usize,
    lane: usize,
    edge: usize,
    viewport: f32,
    count: usize,
    metrics: ShelfMetrics,
    display: AnimatedNode,
    prev_weight: Option<AnimatedNode>,
    entrance: AnimatedNode,
    scroll: AnimatedValue,
    offset: Signal<f32>,
    active_lane: Signal<usize>,
    dragging: Signal<bool>,
    stage_ref: ElementRef,
) -> View {
    let palette = palette();
    let title = book.title.clone();
    let selected = computed(move || active_lane.get() == lane);
    let hovered = signal(false);
    let peek = animated_value(0.0);

    // Clear hover peek immediately when this volume becomes active or dragging begins.
    let reset_peek = peek;
    let reset_hovered = hovered;
    effect(move || {
        if active_lane.get() == lane || dragging.get() {
            reset_hovered.set(false);
            reset_peek.set(0.0);
        }
    });

    let weight = metrics.weight_for(&display, lane);
    let (extract_x, extract_y) = metrics.extraction(&weight);
    let rail_y = metrics.rail(&display, lane);

    // Desktop hover peek along the exact isometric depth axis.
    let peek_dist = peek.node().mul(14.0 * metrics.scale);
    let peek_x = peek_dist.mul(-DEPTH_X);
    let peek_y = peek_dist
        .mul(-DEPTH_Y)
        .sub(&peek.node().mul(6.0 * metrics.scale));

    // Gentle staggered depth-axis arrival on mount.
    let asm = entrance.mul(-1.0).add(1.0).mul(30.0 * metrics.scale);
    let asm_x = asm.mul(DEPTH_X);
    let asm_y = asm.mul(DEPTH_Y);

    let total_x = extract_x.add(&peek_x).add(&asm_x);
    let total_y = extract_y.add(&rail_y).add(&peek_y).add(&asm_y);

    // Smooth UI-thread spine colour transition from pure milk paper to ink binding.
    let spine_bg = weight.interpolate_colors(
        &[0.0, 0.32, 0.88, 1.0],
        &[
            shelf_spine_rest(),
            shelf_spine_rest(),
            shelf_spine_focus(),
            shelf_spine_focus(),
        ],
    );
    let spine_border = weight.interpolate_colors(
        &[0.0, 0.32, 0.88, 1.0],
        &[
            shelf_hairline(),
            shelf_hairline(),
            shelf_spine_focus(),
            shelf_spine_focus(),
        ],
    );
    let spine_fg = weight.interpolate_colors(
        &[0.0, 0.32, 0.88, 1.0],
        &[
            palette.ink,
            palette.ink,
            shelf_spine_focus_ink(),
            shelf_spine_focus_ink(),
        ],
    );
    let spine_sub = weight.interpolate_colors(
        &[0.0, 0.32, 0.88, 1.0],
        &[
            palette.faint,
            palette.faint,
            shelf_spine_focus_sub(),
            shelf_spine_focus_sub(),
        ],
    );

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
            let target_lane = edge + index;
            let target = metrics.target_for(now, target_lane, edge, count);
            press.select(index);
            press_offset.set(target);
            press_active.set(target_lane);
            settle(&press_shift, target);
            haptic(Haptic::Selection);
        }
    };

    let title_size = (metrics.cover * 0.076).clamp(8.5, 11.5);
    let code_size = (metrics.cover * 0.064).clamp(6.5, 9.0);
    let top_rise = metrics.top_rise;
    let cap_height = top_rise + metrics.spine * FACE_LIFT;

    // Lazy cover mounting: only the centred volume, its immediate left/right
    // neighbours and any hovered volume render their artwork plate. Distant
    // volumes stay pure clean milk paper so no clipped half-glyphs pollute the
    // narrow inter-spine gaps.
    let show_art = computed(move || lane.abs_diff(active_lane.get()) <= 1 || hovered.get());
    let art_veil_opacity = weight.interpolate(&[0.0, 0.92, 1.0], &[0.24, 0.0, 0.0]);
    let source_tag = source_tag_label(&book);
    let file_code = file_code_label(&book, index);
    let face_book = book.clone();
    let face_title = title.clone();

    let face = dynamic(move || {
        if !show_art.get() {
            return view().w_full().h_full().bg(shelf_milk()).into_element();
        }
        let pad = (metrics.cover * 0.072).clamp(6.0, 10.5);
        let art_width = (metrics.cover - pad * 2.0).max(16.0);
        let art_height = (metrics.body - pad * 2.0 - 26.0 * metrics.scale).max(24.0);
        let selected_now = selected.get();
        let plate = view()
            .w_full()
            .h_full()
            .overflow_hidden()
            .bg(shelf_milk())
            .p(px(pad))
            .flex_col()
            .child(
                view()
                    .w_full()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        text(format!("NO.{:03}", index + 1))
                            .font_family(mono_family())
                            .text_size(px(code_size))
                            .line_height(px(code_size * 1.15))
                            .letter_spacing(px(0.5))
                            .text_color(palette.faint),
                    )
                    .child(if selected_now {
                        text(source_tag.clone())
                            .font_family(mono_family())
                            .text_size(px(code_size * 0.92))
                            .line_height(px(code_size * 1.15))
                            .text_color(palette.accent)
                            .into_element()
                    } else {
                        view().into_element()
                    }),
            )
            .child(
                view()
                    .w_full()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .pt(px((pad * 0.45).max(2.0)))
                    .pb(px((pad * 0.35).max(2.0)))
                    .child(
                        view()
                            .relative()
                            .w(px(art_width))
                            .h(px(art_height))
                            .overflow_hidden()
                            .border_1()
                            .border_color(shelf_hairline())
                            .child(book_face(
                                face_book.clone(),
                                cover_tint(&face_title),
                                art_width,
                            ))
                            .child(
                                view()
                                    .absolute()
                                    .inset_0()
                                    .pointer_events(PointerEvents::None)
                                    .bg(shelf_milk())
                                    .bind_opacity(&art_veil_opacity),
                            ),
                    ),
            )
            .child(
                text(file_code.clone())
                    .font_family(mono_family())
                    .text_size(px(code_size * 0.88))
                    .line_height(px(code_size * 1.1))
                    .letter_spacing(px(0.4))
                    .text_color(palette.faint),
            );
        plate.into_element()
    });

    // Exact shared vertex with top_cap & spine: top = cap_height.
    let mut cover = view()
        .absolute()
        .left(px(metrics.spine))
        .top(px(cap_height))
        .w(px(metrics.cover))
        .h(px(metrics.body))
        .origin_top_left()
        .skew_y(deg(COVER_SKEW_DEG))
        .scale_x(DEPTH_X)
        .overflow_hidden()
        .bg(shelf_milk())
        .border_1()
        .border_color(shelf_hairline())
        .child(face);

    // Live diagonal cast shadow from the immediate left volume when it pulls out.
    if let Some(prev) = prev_weight {
        cover = cover.child(
            view()
                .absolute()
                .left(px(0.0))
                .top(px(0.0))
                .bottom(px(0.0))
                .w(px(metrics.cover * 0.50))
                .pointer_events(PointerEvents::None)
                .bg_linear_to_r()
                .gradient_from(shelf_cast_shadow())
                .gradient_to(shelf_cast_shadow().opacity(0.0))
                .bind_opacity(&prev),
        );
    }

    // Pure solid milk-paper spine transitioning to high-contrast ink when centred.
    // Exact shared vertex with top_cap: top = top_rise.
    let reading_now = status == ReadingStatus::Reading;
    let spine = view()
        .absolute()
        .left(px(0.0))
        .top(px(top_rise))
        .w(px(metrics.spine))
        .h(px(metrics.body))
        .origin_top_left()
        .skew_y(deg(SPINE_SKEW_DEG))
        .overflow_hidden()
        .border_1()
        .bind_background(&spine_bg)
        .bind_border_color(&spine_border)
        .child(
            view()
                .absolute()
                .inset_0()
                .pointer_events(PointerEvents::None)
                .bg(shelf_hover_sheen())
                .bind_opacity(peek.node()),
        )
        .child(
            view()
                .absolute()
                .inset_0()
                .flex_col()
                .items_center()
                .pt(px(9.0 * metrics.scale))
                .pb(px(9.0 * metrics.scale))
                .child(
                    text(format!("{:02}", index + 1))
                        .w_full()
                        .text_center()
                        .font_family(mono_family())
                        .text_size(px(code_size))
                        .line_height(px(code_size * 1.1))
                        .bind_color(&spine_sub),
                )
                .child(spine_title(&title, spine_fg, title_size, metrics))
                .child(if reading_now {
                    view()
                        .w(px(4.5 * metrics.scale))
                        .h(px(4.5 * metrics.scale))
                        .rounded_full()
                        .bg(palette.accent)
                        .into_element()
                } else {
                    view()
                        .w(px(4.5 * metrics.scale))
                        .h(px(4.5 * metrics.scale))
                        .rounded_full()
                        .border_1()
                        .bind_border_color(&spine_sub)
                        .into_element()
                }),
        );

    let box_height = cap_height + metrics.body + 4.0 * metrics.scale;
    let content = view()
        .relative()
        .w(px(metrics.spine + metrics.cover))
        .h(px(box_height))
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

    let enter_peek = peek;
    let enter_hovered = hovered;
    let enter_active = active_lane;
    let enter_dragging = dragging;
    let leave_peek = peek;
    let leave_hovered = hovered;

    view()
        .absolute()
        .left(px(metrics.lane_x(lane, viewport)))
        .top(px(metrics.top - top_rise))
        .w(px(metrics.spine + metrics.cover))
        .h(px(box_height))
        .cursor_pointer()
        .bind_translate_x(&total_x)
        .bind_translate_y(&total_y)
        .on_mouse_enter(move |_event: &MouseEvent| {
            if enter_dragging.get_untracked() || enter_active.get_untracked() == lane {
                return;
            }
            enter_hovered.set(true);
            if reduce_motion() {
                enter_peek.set(1.0);
            } else {
                enter_peek.timing(1.0, 160.0, Easing::Curve(Curve::Cubic, EaseMode::Out));
            }
        })
        .on_mouse_leave(move |_event: &MouseEvent| {
            leave_hovered.set(false);
            if reduce_motion() {
                leave_peek.set(0.0);
            } else {
                leave_peek.timing(0.0, 150.0, Easing::Curve(Curve::Cubic, EaseMode::Out));
            }
        })
        .child(target)
}

/// The selected cover's exact isometric origin and unprojected dimensions
/// relative to the shelf container, so the hero cover flight starts on the
/// exact isometric plane and unfolds smoothly into the detail sheet.
fn selected_cover_source(metrics: ShelfMetrics, viewport: f32) -> (f32, f32, f32, f32) {
    let pull = metrics.cover * PULL;
    let pull_x = -pull * DEPTH_X;
    let pull_y = pull * -DEPTH_Y - metrics.body * LIFT_RATIO;
    let left = (viewport - metrics.footprint) / 2.0 + pull_x + metrics.spine;
    let top = metrics.top + metrics.spine * FACE_LIFT + pull_y;
    (left, top, metrics.cover, metrics.body)
}

fn top_cap(metrics: ShelfMetrics) -> impl IntoElement {
    let cover = metrics.cover;
    let spine = metrics.spine;
    let y = metrics.top_rise;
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
        painter = path(painter.stroke_color(shelf_cap_edge()).line_width(0.55)).stroke();

        // Single quiet page seam along the depth axis.
        let seam = shelf_cap_edge().opacity(0.55);
        painter = painter
            .stroke_color(seam)
            .line_width(0.45)
            .begin_path()
            .move_to(spine * 0.5, y + spine * 0.5 * FACE_LIFT)
            .line_to(cover * DEPTH_X + spine * 0.5, spine * 0.5 * FACE_LIFT)
            .stroke();
        painter
    };
    canvas(painter)
        .absolute()
        .left(px(0.0))
        .top(px(0.0))
        .w(px(width))
        .h(px(height))
}

fn source_tag_label(book: &Book) -> String {
    if matches!(book.source, BookSource::Wenku8 { .. }) {
        "WK8".to_owned()
    } else {
        match book.format {
            BookFormat::Text => "TXT".to_owned(),
            BookFormat::Epub => "EPUB".to_owned(),
            BookFormat::Cbz => "CBZ".to_owned(),
            BookFormat::Web => "WEB".to_owned(),
        }
    }
}

fn file_code_label(book: &Book, index: usize) -> String {
    match book.source {
        BookSource::Wenku8 { id } => format!("WK-{id:05}"),
        BookSource::Local { .. } => match book.format {
            BookFormat::Epub => format!("EP-{:05}", index + 1),
            BookFormat::Cbz => format!("CB-{:05}", index + 1),
            BookFormat::Text | BookFormat::Web => format!("TX-{:05}", index + 1),
        },
    }
}

/// Vertical title on a spine: CJK stacked cleanly (up to 7 characters + `…`)
/// between the colour tab and the registration dot; Latin rotated cleanly.
fn spine_title(title: &str, color: AnimatedNode, size: f32, metrics: ShelfMetrics) -> View {
    let scale = metrics.scale;
    let cjk = title.chars().any(|character| character as u32 >= 0x2e80);
    if !cjk {
        let length = (metrics.body - 44.0 * scale).max(40.0);
        return view().relative().w_full().flex_1().overflow_hidden().child(
            view()
                .absolute()
                .left(px(metrics.spine / 2.0 - length / 2.0))
                .top(px(metrics.body * 0.30))
                .w(px(length))
                .h(px(metrics.spine))
                .origin_center()
                .rotate(deg(90.0))
                .child(
                    text(title.to_owned())
                        .number_of_lines(1)
                        .text_center()
                        .font_family(display_family())
                        .text_size(px((size * 0.78).clamp(5.5, 9.0)))
                        .letter_spacing(px(0.3))
                        .bind_color(&color),
                ),
        );
    }
    let mut column = view()
        .w_full()
        .flex_1()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(0.5 * scale))
        .overflow_hidden();
    let chars: Vec<char> = title.chars().collect();
    let truncated = chars.len() > 7;
    for character in chars.into_iter().take(7) {
        column = column.child(
            text(character.to_string())
                .font_family(display_family())
                .text_size(px(size))
                .line_height(px(size * 1.14))
                .font_weight(FontWeight::SEMIBOLD)
                .bind_color(&color),
        );
    }
    if truncated {
        column = column.child(
            text("…")
                .font_family(display_family())
                .text_size(px(size))
                .line_height(px(size * 1.0))
                .font_weight(FontWeight::SEMIBOLD)
                .bind_color(&color),
        );
    }
    column
}

#[cfg(test)]
mod tests {
    use super::{ShelfMetrics, is_infinite};

    #[test]
    fn single_book_stays_finite_and_multi_book_loops_symmetrically() {
        let metrics = ShelfMetrics::for_stage(376.0);
        assert!(!is_infinite(1));
        assert_eq!(metrics.pool(1, 700.0), (0, 1));

        assert!(is_infinite(5));
        let (edge, lanes) = metrics.pool(5, 700.0);
        assert_eq!(edge * 2 + 5, lanes);
        assert!(
            (lanes as f32) * metrics.pitch >= 700.0,
            "the infinite pool must cover a 700-point stage"
        );
    }

    #[test]
    fn the_centre_lane_is_the_selected_book() {
        let metrics = ShelfMetrics::for_stage(376.0);
        for count in [1, 5, 10] {
            let (edge, _) = metrics.pool(count, 700.0);
            for selected in 0..count {
                assert_eq!(
                    super::book_index(edge + selected, edge, count),
                    selected,
                    "the centre copy is the selected catalogue entry"
                );
            }
        }
    }

    #[test]
    fn the_display_wraps_without_moving_the_bank() {
        let metrics = ShelfMetrics::for_stage(376.0);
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
        let metrics = ShelfMetrics::for_stage(376.0);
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
    fn the_cover_flight_starts_on_the_pulled_isometric_plane() {
        let metrics = ShelfMetrics::for_stage(376.0);
        let (x, y, width, height) = super::selected_cover_source(metrics, 760.0);
        assert!(x > 0.0 && y > 0.0);
        assert!((width - metrics.cover).abs() < 1e-3);
        assert!((height - metrics.body).abs() < 1e-3);
    }

    #[test]
    fn the_rail_curves_gently_and_clamps_the_edges() {
        let metrics = ShelfMetrics::for_stage(376.0);
        assert_eq!(metrics.rail_y(0.0), 0.0);
        assert!(metrics.rail_y(-2.0) < 0.0);
        assert!(metrics.rail_y(2.0) > 0.0);
        assert!((metrics.rail_y(9.0) - metrics.rail_y(6.0)).abs() < 1e-3);
    }

    #[test]
    fn the_extraction_window_is_symmetric() {
        let metrics = ShelfMetrics::for_stage(376.0);
        let rest = metrics.rest(3);
        assert!(rest > 0.0);
        assert!((metrics.rest(4) - rest - metrics.pitch).abs() < 1e-3);
    }
}
