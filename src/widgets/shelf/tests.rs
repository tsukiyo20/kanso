use super::ShelfMetrics;

#[test]
fn binding_weight_tracks_text_or_pages_without_changing_pitch() {
    let base = ShelfMetrics::for_stage(380.);
    let thin = base.for_volume(10000, 0);
    let thick = base.for_volume(0, 600);
    assert!(thin.spine < thick.spine && thick.spine < base.pitch);
    assert_eq!(thin.pitch, thick.pitch);
    assert_eq!(base.for_volume(0, 0).spine, base.spine);
}

#[test]
fn focus_lane_clamps_honestly_to_the_finite_bank() {
    let metrics = ShelfMetrics::for_stage(376.0);
    assert_eq!(metrics.focus_lane(-500.0, 5), 0);
    assert_eq!(metrics.focus_lane(metrics.rest(0), 5), 0);
    assert_eq!(metrics.focus_lane(metrics.rest(2), 5), 2);
    assert_eq!(metrics.focus_lane(metrics.rest(4) + 500.0, 5), 4);
    assert_eq!(metrics.focus_lane(100.0, 1), 0);
}

#[test]
fn target_for_centres_each_book_directly() {
    let metrics = ShelfMetrics::for_stage(376.0);
    for index in 0..5 {
        let target = metrics.target_for(index, 5);
        assert!((target - metrics.rest(index)).abs() < 1e-3);
        assert_eq!(metrics.focus_lane(target, 5), index);
    }
    assert!((metrics.target_for(99, 5) - metrics.rest(4)).abs() < 1e-3);
}

#[test]
fn edge_fades_activate_only_when_the_bank_overflows_the_stage() {
    let metrics = ShelfMetrics::for_stage(376.0);
    assert!(metrics.bank_span(5) < 660.0);
    assert!(metrics.bank_span(25) > 660.0);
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
