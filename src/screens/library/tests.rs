use super::*;
use kanso_core::BookSource;

fn book(chapters: usize) -> Book {
    let mut book = Book::new(
        "a",
        "A",
        BookFormat::Epub,
        BookSource::Local {
            path: "/tmp/a.epub".into(),
        },
        0,
    );
    book.chapter_count = chapters;
    book
}

#[test]
fn phones_move_navigation_below_the_library() {
    for w in [320., 375., 430.] {
        let layout = Layout::for_viewport(w, 780.);
        assert_eq!(layout.rail, 0.);
        assert!(catalog_cover_width(layout) + 24. + 160. <= layout.content);
    }
    assert!(Layout::for_viewport(760., 800.).rail > 0.);
}

#[test]
fn the_catalogue_keeps_its_three_shapes() {
    let compact = Layout::for_viewport(760.0, 950.0);
    assert!(compact.compact);
    assert_eq!(compact.rail, RAIL_COMPACT);
    assert_eq!(compact.content, 668.0);

    let medium = Layout::for_viewport(1280.0, 800.0);
    assert!(!medium.compact);
    assert_eq!(medium.rail, RAIL);
    assert!(medium.show_note());
    assert_eq!(medium.content, 1000.0);

    let wide = Layout::for_viewport(1440.0, 960.0);
    assert_eq!(wide.rail, RAIL);
    assert_eq!(wide.content, 1136.0);
    assert!(wide.show_note());
}

#[test]
fn the_smallest_window_still_has_a_compact_layout() {
    // `nsh.json` declares 760 × 560; the layout is checked at the
    // height too, not only at the comfortable 950-point mock.
    let min = Layout::for_viewport(760.0, 560.0);
    assert!(min.compact);
    assert_eq!(min.rail, RAIL_COMPACT);
    assert_eq!(min.content, 668.0);
    assert!(catalog_cover_width(min) < min.content);
}

#[test]
fn covers_leave_room_for_a_short_window() {
    let tall = Layout::for_viewport(1440.0, 960.0);
    let short = Layout::for_viewport(1280.0, 800.0);
    assert!(catalog_cover_width(short) < catalog_cover_width(tall));
    assert!(catalog_cover_width(short) >= HERO_COVER_MIN);
    assert!(catalog_cover_width(tall) <= HERO_COVER_MAX);
}

#[test]
fn a_books_place_counts_completed_chapters() {
    let book = book(10);
    let progress = ReadingProgress::text(4, 0, 0);
    assert!((progress_fraction(&book, Some(&progress)) - 0.4).abs() < f32::EPSILON);
    assert_eq!(progress_fraction(&book, None), 0.0);
}

#[test]
fn the_sort_menu_offers_each_order_once() {
    assert_eq!(
        SORT_ORDER,
        [Sort::RecentlyOpened, Sort::Title, Sort::RecentlyAdded]
    );
}
