use super::helpers::*;
use super::*;
use kanso_core::{BookFormat, BookSource, Position};

fn book(title: &str, author: Option<&str>) -> Book {
    let book = Book::new(
        title,
        title,
        BookFormat::Text,
        BookSource::Local {
            path: "/tmp/a.txt".into(),
        },
        0,
    );
    match author {
        Some(author) => book.with_author(author),
        None => book,
    }
}

#[test]
fn a_search_matches_titles_and_authors() {
    let book = book("纸上的灯", Some("Kanso"));
    assert!(matches(&book, ""));
    assert!(matches(&book, "   "));
    assert!(matches(&book, "纸上"));
    assert!(matches(&book, "kanso"), "authors are searched case aside");
    assert!(!matches(&book, "长夜"));
}

#[test]
fn shelf_keeps_recent_series_together_without_reordering_other_books() {
    let mut books = vec![
        book("2", None).with_series("Cloud", Some(2)),
        book("Z", None),
        book("1", None).with_series("Cloud", Some(1)),
        book("A", None),
    ];
    group_volumes(&mut books);
    assert_eq!(
        books.iter().map(|b| b.title.as_str()).collect::<Vec<_>>(),
        ["1", "2", "Z", "A"]
    );
}

#[test]
fn the_shelf_filters_by_media_and_source() {
    use BookFormat::*;
    let mut local = book("A Local Book", None);
    assert!(visible_in(ShelfFilter::Local, &local));
    assert!(!visible_in(ShelfFilter::Remote, &local));
    for format in [Text, Epub, Web, Cbz, Cb7, Cbr, Pdf, Folder] {
        local.format = format;
        let novel = matches!(format, Text | Epub | Web);
        assert_eq!(visible_in(ShelfFilter::Novels, &local), novel);
        assert_eq!(visible_in(ShelfFilter::Comics, &local), !novel);
    }
    let remote = Book::new(
        "remote:demo:1",
        "A Web Book",
        BookFormat::Web,
        BookSource::Remote {
            provider: "demo".into(),
            remote_id: "1".into(),
            url: None,
        },
        0,
    );
    assert!(visible_in(ShelfFilter::Remote, &remote));
    assert!(!visible_in(ShelfFilter::Local, &remote));
    assert!(visible_in(ShelfFilter::Novels, &remote));
}

#[test]
fn every_space_in_a_query_counts() {
    let book = book("The Long Night", Some("A. Writer"));
    assert!(matches(&book, "long "));
    assert!(!matches(&book, "long  night"), "two spaces are not one");
}

#[test]
fn a_catalog_refresh_keeps_bodies_and_follows_the_chapter_by_url() {
    let book = Book::new(
        "remote:demo:1",
        "A Remote Book",
        BookFormat::Web,
        BookSource::Remote {
            provider: "demo".into(),
            remote_id: "1".into(),
            url: None,
        },
        0,
    );
    let old = Opened {
        book,
        chapters: Rc::new(vec![
            OpenedChapter {
                title: "One".to_owned(),
                body: Some(ChapterBody::Text("first".to_owned())),
                url: Some("https://example.test/1.htm".to_owned()),
                images: Vec::new(),
                epub_images: Vec::new(),
                styles: Vec::new(),
                footnotes: Vec::new(),
            },
            OpenedChapter {
                title: "Two".to_owned(),
                body: Some(ChapterBody::Text("second".to_owned())),
                url: Some("https://example.test/2.htm".to_owned()),
                images: vec![RemoteImage {
                    position: 0,
                    url: "https://pic.example/2.jpg".to_owned(),
                    file: Some("/tmp/2.jpg".into()),
                    width: 100,
                    height: 200,
                }],
                epub_images: Vec::new(),
                styles: Vec::new(),
                footnotes: Vec::new(),
            },
        ]),
        chapter: 1,
    };
    let fetched = vec![
        RemoteChapterRef {
            title: "A new first".to_owned(),
            url: "https://example.test/0.htm".to_owned(),
        },
        RemoteChapterRef {
            title: "Two".to_owned(),
            url: "https://example.test/2.htm".to_owned(),
        },
    ];
    let (chapters, chapter) = merge_catalog(&old, &fetched);
    assert_eq!(chapter, 1, "the reader stays on the same URL");
    assert_eq!(chapters.len(), 2);
    assert_eq!(chapters[0].body, None);
    assert_eq!(
        chapters[1].body,
        Some(ChapterBody::Text("second".to_owned()))
    );
    assert_eq!(chapters[1].images.len(), 1);
    assert_eq!(chapters[1].images[0].url, "https://pic.example/2.jpg");
}

#[test]
fn a_remote_book_opens_at_a_chapter_whose_body_is_still_coming() {
    let book = Book::new(
        "remote:demo:1",
        "A Remote Book",
        BookFormat::Web,
        BookSource::Remote {
            provider: "demo".into(),
            remote_id: "1".into(),
            url: None,
        },
        0,
    );
    let chapters = vec![
        RemoteChapterRef {
            title: "One".to_owned(),
            url: "https://example.test/1.htm".to_owned(),
        },
        RemoteChapterRef {
            title: "Two".to_owned(),
            url: "https://example.test/2.htm".to_owned(),
        },
    ];
    let opened = Opened::remote(book, chapters, 9);
    assert_eq!(opened.chapter, 1, "the chapter is clamped to the catalog");
    let chapter = opened.current().unwrap();
    assert_eq!(chapter.title, "Two");
    assert_eq!(chapter.body, None);
    assert_eq!(chapter.url.as_deref(), Some("https://example.test/2.htm"));
}

#[test]
fn read_gallery_excludes_current_and_future_chapters() {
    let chapters: Vec<_> = ["past", "current", "future"]
        .into_iter()
        .map(|entry| OpenedChapter {
            title: entry.into(),
            body: None,
            url: None,
            images: vec![],
            epub_images: vec![entry.into()],
            styles: Vec::new(),
            footnotes: Vec::new(),
        })
        .collect();
    assert_eq!(read_art(&chapters, 1), ["past"]);
    assert!(read_art(&chapters, 0).is_empty());
}

#[test]
fn prefetch_only_targets_immediate_loaded_prose() {
    let chapters: Vec<_> = ["now", "next", " ", "future"]
        .into_iter()
        .map(|body| OpenedChapter {
            title: "".into(),
            body: Some(ChapterBody::Text(body.into())),
            url: None,
            images: vec![],
            epub_images: vec![],
            styles: Vec::new(),
            footnotes: Vec::new(),
        })
        .collect();
    assert_eq!(next_text(&chapters, 0), Some((1, "next")));
    assert_eq!(next_text(&chapters, 1), None);
    assert_eq!(next_text(&chapters, 3), None);
}

#[test]
fn history_search_clips_snippets_and_prioritizes_recent_hits() {
    let chapters: Vec<_> = ["Ada", "🌙Ada met Ada!SECRET", "Ada tomorrow"]
        .into_iter()
        .map(|body| OpenedChapter {
            title: "Past".into(),
            body: Some(ChapterBody::Text(body.into())),
            url: None,
            images: vec![],
            epub_images: vec![],
            styles: Vec::new(),
            footnotes: Vec::new(),
        })
        .collect();
    let hits = search_scoped(&chapters, "Ada", Some((1, 14)));
    assert_eq!(
        hits.iter()
            .map(|h| (h.chapter, h.utf16_offset))
            .collect::<Vec<_>>(),
        [(1, 10), (1, 2), (0, 0)]
    );
    assert!(hits.iter().all(|h| !h.snippet.contains("SECRET")));
    assert!(search_scoped(&chapters, "Ada", Some((0, 0))).is_empty());
}

#[test]
fn resume_preview_stops_before_the_page_and_counts_utf16() {
    let ch = OpenedChapter {
        title: String::new(),
        body: Some(ChapterBody::Text("雨🌧未读完".into())),
        url: None,
        images: vec![],
        epub_images: vec![],
        styles: Vec::new(),
        footnotes: Vec::new(),
    };
    let chapters = [ch];
    assert_eq!(
        resume_preview(&chapters, 0, Position::Text { utf16_offset: 3 }),
        (0.5, "雨🌧".to_owned())
    );
    assert_eq!(
        resume_preview(&chapters, 0, Position::Text { utf16_offset: 0 }),
        (0., String::new())
    );
}

#[test]
fn recap_respects_page_boundary_and_recent_tail() {
    let chapters: Vec<_> = ["序言过去", "雪🌙秘密", "未来"]
        .into_iter()
        .map(|text| OpenedChapter {
            title: text.chars().next().unwrap().to_string(),
            body: Some(ChapterBody::Text(text.into())),
            url: None,
            images: vec![],
            epub_images: vec![],
            styles: Vec::new(),
            footnotes: Vec::new(),
        })
        .collect();
    assert_eq!(recent_text(&chapters, 0, 0, 100), "");
    assert_eq!(recent_text(&chapters, 1, 0, 2), "### 序\n过去");
    assert_eq!(recent_text(&chapters, 1, 2, 1), "### 雪\n雪");
    assert_eq!(
        recent_text(&chapters, 1, 3, 4),
        "### 序\n过去\n\n### 雪\n雪🌙"
    );
}

#[test]
fn in_book_search_finds_utf16_offsets_across_chapters() {
    let chapters = vec![
        OpenedChapter {
            title: "序章".into(),
            body: Some(ChapterBody::Text("雪国的列车穿过长长的隧道。".into())),
            url: None,
            images: Vec::new(),
            epub_images: Vec::new(),
            styles: Vec::new(),
            footnotes: Vec::new(),
        },
        OpenedChapter {
            title: "Chapter 2".into(),
            body: Some(ChapterBody::Text("Into the SNOW Country again.".into())),
            url: None,
            images: Vec::new(),
            epub_images: Vec::new(),
            styles: Vec::new(),
            footnotes: Vec::new(),
        },
    ];
    let hits = search_opened_chapters(&chapters, "隧道");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].chapter, 0);
    assert_eq!(hits[0].utf16_offset, 10);
    assert!(hits[0].snippet.contains("隧道"));

    let hits = search_opened_chapters(&chapters, "snow");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].chapter, 1);
    assert_eq!(hits[0].utf16_offset, 9);
}

#[test]
fn utf16_slice_and_paragraph_bounds_follow_character_offsets() {
    let text = "第一段内容。\n第二段内容在这里。\n第三段。";
    let (start, end) = paragraph_bounds_utf16(text, 9);
    assert_eq!(slice_utf16(text, start, end), "第二段内容在这里。");
    assert_eq!(slice_utf16(text, 0, 3), "第一段");
}

#[test]
fn decodes_percent_encoded_file_drop_uris() {
    assert_eq!(
        file_uri_to_path("file:///Users/test/My%20Books/%E9%9B%AA%E5%9B%BD.epub"),
        Some(std::path::PathBuf::from("/Users/test/My Books/雪国.epub"))
    );
    assert_eq!(
        file_uri_to_path("file://localhost/tmp/manga.cbz"),
        Some(std::path::PathBuf::from("/tmp/manga.cbz"))
    );
    assert_eq!(file_uri_to_path("https://example.com/book.epub"), None);
}

#[test]
fn watch_folder_discovers_books_and_comic_dirs_while_skipping_existing_and_nonbooks() {
    let root = std::env::temp_dir().join(format!(
        "kanso-watch-{}-{}",
        std::process::id(),
        kanso_core::now_ms()
    ));
    std::fs::create_dir_all(root.join("Vol1")).unwrap();
    std::fs::create_dir_all(root.join("Notes")).unwrap();

    let epub = root.join("novel.epub");
    let txt = root.join("existing.txt");
    let md = root.join("readme.md");
    std::fs::write(&epub, b"epub").unwrap();
    std::fs::write(&txt, b"txt").unwrap();
    std::fs::write(&md, b"ignore").unwrap();
    std::fs::write(root.join("Vol1/001.png"), b"png").unwrap();
    std::fs::write(root.join("Notes/memo.txt"), b"nested").unwrap();

    let epub_canon = std::fs::canonicalize(&epub).unwrap();
    let vol1_canon = std::fs::canonicalize(root.join("Vol1")).unwrap();
    let txt_canon = std::fs::canonicalize(&txt).unwrap();
    let md_canon = std::fs::canonicalize(&md).unwrap();

    let mut existing = std::collections::HashSet::new();
    existing.insert(txt_canon.clone());

    let found = super::library::discover_watch_books(root.clone(), &existing);
    std::fs::remove_dir_all(&root).unwrap();

    assert!(found.contains(&epub_canon));
    assert!(found.contains(&vol1_canon));
    assert!(
        !found.contains(&txt_canon),
        "already imported book must be skipped"
    );
    assert!(
        !found.contains(&md_canon),
        "unsupported extension must be ignored"
    );
}

#[test]
fn vocab_sentence_context_extracts_bounded_surrounding_sentence() {
    let text = "第一句结束了。夜空に星屑が降る静かな夜。Third sentence here.";
    let offset = "第一句结束了。夜空に".encode_utf16().count() as u32;
    let ctx = super::vocab::extract_sentence_context(text, offset);
    assert_eq!(ctx, "夜空に星屑が降る静かな夜。");
}
