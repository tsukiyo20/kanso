use super::*;
#[test]
fn facing_pages_cover_each_line_once_and_collapse_on_compact_windows() {
    assert_eq!(column_count(true, 839.), 1);
    assert_eq!(column_count(true, 1000.), 2);
    assert_eq!(column_count(false, 1280.), 1);
    assert_eq!(column_window(0, 32, 2, 1), (16, 16));
    assert_eq!(column_window(1, 32, 2, 0), (32, 16));
    assert_eq!(column_window(1, 16, 1, 0), (16, 16));
}
