use super::*;

fn page(index: usize, entry: &str) -> Page {
    Page {
        index,
        entry: entry.to_owned(),
        margins: [0; 4],
        panels: Vec::new(),
        width: 1,
        height: 1,
        pixels: Arc::from(vec![0_u8; 4]),
    }
}

#[test]
fn white_edges_keep_padding_and_blank_pages() {
    let mut pixels = vec![255; 100 * 100 * 4];
    assert_eq!(white_margins(100, 100, &pixels), [0; 4]);
    for y in 10..90 {
        for x in 5..95 {
            pixels[(y * 100 + x) * 4] = 0;
        }
    }
    assert_eq!(white_margins(100, 100, &pixels), [3, 8, 3, 8]);
    pixels[0] = 0;
    assert_eq!(white_margins(100, 100, &pixels), [0, 0, 3, 8]);
}

#[test]
fn landscape_spreads_are_single_and_reversible() {
    let p = (500, 800);
    let w = (1200, 800);
    let sizes = Sizes::new(vec![p, p, p, w, w, p, p, w]);
    let mut previous = None;
    for range in [0..2, 2..3, 3..4, 4..5, 5..7, 7..8] {
        for page in range.clone() {
            assert_eq!(sizes.spread(page, 0), Some(range.clone()));
            assert_eq!(sizes.spread(page, -1), previous);
        }
        previous = Some(range);
    }
    assert_eq!(sizes.spread(7, 1), None);
    assert_eq!(sizes.spread(2, 1), Some(3..4));
}

#[test]
fn the_cover_stands_alone_and_linked_halves_face_each_other() {
    let p = (500, 800);
    let sizes = Sizes::new(vec![p; 8]);
    let ranges = |s: &Sizes| {
        let mut out = Vec::new();
        let mut page = 0;
        while let Some(range) = s.spread(page, 0) {
            page = range.end;
            out.push(range);
        }
        out
    };
    assert_eq!(ranges(&sizes), vec![0..2, 2..4, 4..6, 6..8]);
    let cover = sizes.with_rules(true, BTreeSet::new());
    assert_eq!(ranges(&cover), vec![0..1, 1..3, 3..5, 5..7, 7..8]);
    // Pages 4 and 5 are one picture: page 3 goes alone so they face.
    let linked = sizes.with_rules(true, BTreeSet::from([4]));
    assert_eq!(ranges(&linked), vec![0..1, 1..3, 3..4, 4..6, 6..8]);
    assert!(linked.is_linked(4));
    assert_ne!(cover, linked);
    // A pair that is linked itself is never broken up.
    let both = sizes.with_rules(false, BTreeSet::from([2, 3]));
    assert_eq!(ranges(&both), vec![0..2, 2..4, 4..6, 6..8]);
}

fn picture(w: u32, h: u32, shade: impl Fn(u32, u32) -> u8) -> Vec<u8> {
    let mut pixels = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let v = shade(x, y);
            pixels.extend_from_slice(&[v, v, v, 255]);
        }
    }
    pixels
}

#[test]
fn artwork_running_across_the_gutter_links_two_pages() {
    let (w, h) = (100, 160);
    // One gradient drawn across a 200-pixel-wide spread, then cut.
    let sky = |x: u32, y: u32| (40 + (y * 120 / h) + x / 50) as u8;
    let left = picture(w, h, sky);
    let right = picture(w, h, |x, y| sky(x + w, y));
    let blank = picture(w, h, |x, _| if x < 90 { 60 } else { 255 });
    let l = page_edges(w, h, &left).unwrap();
    let r = page_edges(w, h, &right).unwrap();
    let b = page_edges(w, h, &blank).unwrap();
    assert!(seam_linked(&l, &r, Direction::Ltr));
    // Read right to left, the first page sits on the right.
    assert!(seam_linked(&r, &l, Direction::Rtl));
    // A paper margin at the gutter keeps a page on its own.
    assert!(!seam_linked(&b, &r, Direction::Ltr));
    // So does a flat border on both sides of the gutter.
    let night = page_edges(w, h, &picture(w, h, |_, _| 12)).unwrap();
    assert!(!seam_linked(&night, &night, Direction::Ltr));

    let sizes = vec![(w, h); 3];
    let edges = HashMap::from([(0, b), (1, l), (2, r)]);
    assert_eq!(
        linked_pairs(&sizes, &edges, Direction::Ltr),
        BTreeSet::from([1])
    );
}

#[test]
fn facing_pages_share_their_vertical_trim_and_keep_a_linked_gutter() {
    let mut a = page(0, "a");
    let mut b = page(1, "b");
    a.margins = [5, 10, 6, 12];
    b.margins = [7, 4, 8, 20];
    assert_eq!(view_margins(&[&a, &b], false, false), vec![[0; 4]; 2]);
    assert_eq!(
        view_margins(&[&a, &b], true, false),
        vec![[5, 4, 6, 12], [7, 4, 8, 12]]
    );
    assert_eq!(
        view_margins(&[&a, &b], true, true),
        vec![[5, 4, 0, 12], [0, 4, 8, 12]]
    );
    assert_eq!(view_margins(&[&a], true, false), vec![[5, 10, 6, 12]]);
}

#[test]
fn a_books_comic_preferences_round_trip() {
    let mut comic = Comic {
        mode: ComicMode::Spread,
        direction: Direction::Rtl,
        crop: true,
        cover: true,
        ..Comic::default()
    };
    let key = comic.preferences_key();
    assert_eq!(key, "spread,rtl,1,0,1,0");
    let mut restored = Comic::default();
    restored.apply_preferences(&key);
    assert_eq!(restored.mode, ComicMode::Spread);
    assert_eq!(restored.direction, Direction::Rtl);
    assert!(restored.crop && !restored.ink && restored.cover);
    // Garbage leaves what was there.
    comic.apply_preferences("nonsense");
    assert_eq!(comic.mode, ComicMode::Spread);
}

#[test]
fn a_spread_shows_two_pages_and_the_last_one_alone() {
    let comic = Comic::default();
    assert_eq!(comic.visible(5), vec![0]);
    let spread = Comic {
        mode: ComicMode::Spread,
        ..Comic::default()
    };
    assert_eq!(spread.visible(5), vec![0, 1]);
    assert_eq!(spread.visible(1), vec![0], "a chapter of one page");
    let last = Comic { page: 4, ..spread };
    assert_eq!(last.visible(5), vec![4], "the odd page out");
}

#[test]
fn a_turn_keeps_a_spread_aligned_and_stops_at_the_ends() {
    let mut comic = Comic {
        mode: ComicMode::Spread,
        ..Comic::default()
    };
    assert_eq!(comic.step(1, 6), Some(2));
    comic.page = 4;
    assert_eq!(comic.step(1, 6), None, "the last spread");
    assert_eq!(comic.step(-3, 6), None);
    assert_eq!(comic.step(-2, 6), Some(0));
    assert_eq!(comic.step(-1, 6), Some(2));

    let single = Comic::default();
    assert_eq!(single.step(1, 1), None);
    assert_eq!(single.step(-1, 1), None);
    assert_eq!(Comic { page: 0, ..single }.step(1, 2), Some(1));
}

#[test]
fn the_last_view_starts_at_the_last_spread() {
    let single = Comic::default();
    assert_eq!(single.last_start(0), 0);
    assert_eq!(single.last_start(5), 4);
    let spread = Comic {
        mode: ComicMode::Spread,
        ..single
    };
    assert_eq!(spread.last_start(5), 3);
    assert_eq!(spread.last_start(1), 0);
}

#[test]
fn a_page_is_fitted_inside_the_window_without_stretching() {
    let narrow = fitted((1000, 1500), (500.0, 400.0));
    assert!((narrow.0 - 266.6667).abs() < 0.01);
    assert!((narrow.1 - 400.0).abs() < 0.01);
    assert_eq!(fitted((2000, 1000), (500.0, 400.0)), (500.0, 250.0));
    assert_eq!(
        fitted((0, 0), (500.0, 400.0)),
        (400.0, 400.0),
        "a page of no size stays square"
    );
}

#[test]
fn a_fitted_page_cannot_be_panned() {
    assert_eq!(
        clamp_pan(1.0, (500.0, 400.0), (500.0, 400.0), (30.0, -30.0)),
        (0.0, 0.0)
    );
}

#[test]
fn zooming_pans_no_further_than_the_page_edges() {
    assert_eq!(
        clamp_pan(2.0, (500.0, 400.0), (500.0, 400.0), (900.0, -900.0)),
        (250.0, -200.0)
    );
    assert_eq!(
        clamp_pan(1.5, (200.0, 200.0), (500.0, 500.0), (50.0, 50.0)),
        (0.0, 0.0),
        "a page still smaller than the window is centered"
    );
}

#[test]
fn zooming_out_forgets_the_pan() {
    let mut comic = Comic {
        zoom: 2.0,
        pan: (100.0, 50.0),
        ..Comic::default()
    };
    comic.zoom_to(1.0);
    assert_eq!(comic.zoom, 1.0);
    assert_eq!(comic.pan, (0.0, 0.0));
    comic.zoom_to(9.0);
    assert_eq!(comic.zoom, MAX_ZOOM);
}

#[test]
fn the_cache_keeps_the_pages_used_most_recently() {
    let mut cache = PageCache::with_capacity(2);
    cache.insert(page(0, "a"));
    cache.insert(page(1, "b"));
    assert!(cache.get("a").is_some(), "a is now the newest");
    cache.insert(page(2, "c"));
    assert!(cache.get("b").is_none(), "b was the oldest");
    assert!(cache.get("a").is_some());
    assert!(cache.get("c").is_some());
    cache.clear();
    assert!(cache.get("a").is_none());
    assert!(cache.get("c").is_none());
}

#[test]
fn the_cache_drops_pages_over_its_byte_budget() {
    // Each test page is four bytes of pixels.
    let mut cache = PageCache::with_limits(8, 8);
    cache.insert(page(0, "a"));
    cache.insert(page(1, "b"));
    assert!(cache.get("a").is_some());
    cache.insert(page(2, "c"));
    assert!(cache.get("b").is_none(), "the oldest goes first");
    assert!(cache.get("a").is_some());
    assert!(cache.get("c").is_some());
}

#[test]
fn showing_a_page_clamps_it_to_the_chapter() {
    let mut comic = Comic::default();
    comic.open_at(9, 3);
    assert_eq!(comic.page, 2);
    comic.open_at(9, 0);
    assert_eq!(comic.page, 0);
}

#[test]
fn strip_actions_follow_the_viewport_but_other_modes_keep_their_page() {
    let strip = Comic {
        mode: ComicMode::Strip,
        page: 1,
        ..Comic::default()
    };
    assert_eq!(strip.at_scroll(7).step(1, 10), Some(8));
    assert_eq!(strip.at_scroll(7).step(-1, 10), Some(6));
    assert_eq!(
        Comic {
            mode: ComicMode::Single,
            ..strip
        }
        .at_scroll(7)
        .page,
        1
    );
}

#[test]
fn the_strip_stacks_pages_of_their_width() {
    let layout = strip_layout(&[(100, 150), (200, 100)], 500.0, 10.0);
    assert_eq!(layout.heights, vec![750.0, 250.0]);
    assert_eq!(layout.tops, vec![0.0, 760.0]);
    assert_eq!(layout.height, 1010.0);
    assert_eq!(layout.visible(0.0, 700.0), vec![0]);
    assert_eq!(layout.visible(700.0, 200.0), vec![0, 1]);
    assert_eq!(layout.visible(760.0, 100.0), vec![1]);
    assert_eq!(layout.visible(2000.0, 100.0), Vec::<usize>::new());
}

#[test]
fn a_direction_flips_back() {
    assert_eq!(Direction::Ltr.flipped(), Direction::Rtl);
    assert_eq!(Direction::Rtl.flipped(), Direction::Ltr);
}

#[test]
fn ink_contrast_protects_color_and_alpha() {
    let mut page = [
        90, 90, 90, 255, 230, 230, 230, 170, 200, 10, 24, 255, 10, 10, 10, 0,
    ];
    enhance_ink(&mut page);
    assert_eq!(
        page,
        [
            66, 66, 66, 255, 241, 241, 241, 170, 200, 10, 24, 255, 10, 10, 10, 0
        ]
    );
}
