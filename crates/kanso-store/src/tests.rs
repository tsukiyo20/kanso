use super::*;
use kanso_core::{
    Annotation, Book, BookFormat, BookSource, Bookmark, HighlightTone, ReadingProgress,
};

fn library() -> Library {
    let mut library = Library::new();
    let mut book = Book::new(
        "a",
        "A Book",
        BookFormat::Epub,
        BookSource::Local {
            path: "/tmp/a.epub".into(),
        },
        1,
    )
    .with_author("Someone")
    .with_language("zh")
    .with_cover("/tmp/a.jpg");
    book.chapter_count = 12;
    book.character_count = 3456;
    book.page_count = 92;
    book.last_opened_at = Some(9);
    library.upsert(book);
    library.set_progress(&"a".into(), ReadingProgress::text(2, 300, 4));
    library
}

fn store() -> (tempfile::TempDir, Store) {
    let directory = tempfile::tempdir().unwrap();
    let store = Store::open(directory.path().join("nested/kanso.db")).unwrap();
    (directory, store)
}

#[test]
fn a_missing_database_is_an_empty_library() {
    let (_directory, store) = store();
    assert!(store.load().unwrap().is_empty());
}

#[test]
fn monthly_reading_deduplicates_dates_and_ignores_other_years() {
    let (_dir, store) = store();
    let mut book = library().get(&"a".into()).unwrap().clone();
    let now = 1_800_000_000_000;
    for name in ["a", "b"] {
        book.id = name.into();
        store.upsert_book(&book).unwrap();
        for delta in [0, 1, 40, 366] {
            store
                .record_activity(&book.id, now + delta * 86_400_000, 0, true, false)
                .unwrap();
        }
    }
    assert_eq!(
        store.monthly_days(now).unwrap(),
        [2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
    );
    assert_eq!(store.monthly_days(now - 366 * 86_400_000).unwrap(), [0; 12]);
}

#[test]
fn activity_counts_sessions_not_idle_time_and_resets_by_year() {
    let (_dir, store) = store();
    let id: BookId = "a".into();
    store.upsert_book(library().get(&id).unwrap()).unwrap();
    let now = 1_800_000_000_000;
    store
        .record_activity(&id, now, 900_000, true, false)
        .unwrap();
    store
        .record_activity(&id, now, 120_000, false, true)
        .unwrap();
    store.record_activity(&id, now, 60_000, true, true).unwrap();
    assert_eq!(
        store.reading_stats(None, now).unwrap(),
        ReadingStats {
            books: 1,
            days: 1,
            sessions: 2,
            minutes: 3,
            finished: 1
        }
    );
    assert_eq!(
        store.reading_stats(None, now - 366 * 86400000).unwrap(),
        ReadingStats::default()
    );
    store.remove_book(&id).unwrap();
    assert_eq!(
        store.reading_stats(Some(&id), now).unwrap(),
        ReadingStats::default()
    );
}

#[test]
fn explicit_completion_roundtrips_and_can_be_reset() {
    let (_dir, store) = store();
    let id: BookId = "a".into();
    store.upsert_book(library().get(&id).unwrap()).unwrap();
    let mut p = ReadingProgress::page(0, 17, 1);
    p.finished = true;
    store.set_progress(&id, p).unwrap();
    let loaded = store.load().unwrap();
    assert_eq!(loaded.progress(&id), Some(&p));
    assert!(loaded.in_progress().is_empty());
    p.finished = false;
    store.set_progress(&id, p).unwrap();
    assert_eq!(store.load().unwrap().in_progress().len(), 1);
}

#[test]
fn preview_tracks_only_the_current_place() {
    let (_dir, store) = store();
    let id = BookId::from("a");
    store.upsert_book(library().get(&id).unwrap()).unwrap();
    store
        .set_progress(&id, ReadingProgress::text(0, 10, 1))
        .unwrap();
    store.set_preview(&id, 1, 0.5, &"雨".repeat(96)).unwrap();
    assert_eq!(store.preview(&id).unwrap(), Some((0.5, "雨".repeat(80))));
    store
        .set_progress(&id, ReadingProgress::text(0, 20, 2))
        .unwrap();
    assert_eq!(store.preview(&id).unwrap(), None);
    store.clear_progress(&id).unwrap();
    store
        .set_progress(&id, ReadingProgress::text(0, 10, 1))
        .unwrap();
    assert_eq!(store.preview(&id).unwrap(), None);
}

#[test]
fn books_and_progress_round_trip() {
    let (_directory, store) = store();
    let library = library();
    let book = library.get(&"a".into()).unwrap().clone();
    store.upsert_book(&book).unwrap();
    store
        .set_progress(&"a".into(), *library.progress(&"a".into()).unwrap())
        .unwrap();
    assert_eq!(store.load().unwrap(), library);
}

#[test]
fn reopening_keeps_the_library() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("kanso.db");
    let library = library();
    {
        let store = Store::open(&path).unwrap();
        store
            .upsert_book(library.get(&"a".into()).unwrap())
            .unwrap();
        store
            .set_progress(&"a".into(), *library.progress(&"a".into()).unwrap())
            .unwrap();
    }
    let store = Store::open(&path).unwrap();
    assert_eq!(store.load().unwrap(), library);
}

#[test]
fn preferences_survive_reopening() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("kanso.db");
    {
        let store = Store::open(&path).unwrap();
        assert_eq!(store.setting("locale").unwrap(), None);
        store.set_setting("locale", "zh").unwrap();
        store.set_setting("appearance", "dark").unwrap();
    }
    let store = Store::open(&path).unwrap();
    assert_eq!(store.setting("locale").unwrap().as_deref(), Some("zh"));
    assert_eq!(
        store.setting("appearance").unwrap().as_deref(),
        Some("dark")
    );
    store.set_setting("appearance", "light").unwrap();
    assert_eq!(
        store.setting("appearance").unwrap().as_deref(),
        Some("light")
    );
}

#[test]
fn replacing_a_book_keeps_its_progress() {
    let (_directory, store) = store();
    let library = library();
    store
        .upsert_book(library.get(&"a".into()).unwrap())
        .unwrap();
    store
        .set_progress(&"a".into(), *library.progress(&"a".into()).unwrap())
        .unwrap();

    let mut revised = library.get(&"a".into()).unwrap().clone();
    revised.title = "A Book, Revised".to_owned();
    store.upsert_book(&revised).unwrap();

    let loaded = store.load().unwrap();
    assert_eq!(loaded.get(&"a".into()).unwrap().title, "A Book, Revised");
    assert_eq!(loaded.progress(&"a".into()).unwrap().chapter, 2);
}

#[test]
fn removing_a_book_removes_its_progress() {
    let (_directory, store) = store();
    let library = library();
    store
        .upsert_book(library.get(&"a".into()).unwrap())
        .unwrap();
    store
        .set_progress(&"a".into(), *library.progress(&"a".into()).unwrap())
        .unwrap();
    store.remove_book(&"a".into()).unwrap();
    assert!(store.load().unwrap().is_empty());
}

#[test]
fn an_in_memory_database_works() {
    let store = Store::open_in_memory().unwrap();
    store
        .upsert_book(library().get(&"a".into()).unwrap())
        .unwrap();
    assert_eq!(store.load().unwrap().len(), 1);
}

#[test]
fn a_newer_schema_is_refused() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("kanso.db");
    {
        let connection = Connection::open(&path).unwrap();
        connection.pragma_update(None, "user_version", 99).unwrap();
    }
    assert!(matches!(Store::open(&path), Err(Error::Corrupt(_))));
}

fn remote_book() -> Book {
    Book::new(
        "remote:demo:1",
        "A Web Book",
        BookFormat::Web,
        BookSource::Remote {
            provider: "demo".into(),
            remote_id: "1".into(),
            url: None,
        },
        1,
    )
}

#[test]
fn legacy_remote_source_deserializes_without_breaking_existing_libraries() {
    let parsed: BookSource = serde_json::from_str(r#"{"kind":"wenku8","id":42}"#).unwrap();
    assert_eq!(
        parsed,
        BookSource::Remote {
            provider: String::new(),
            remote_id: "42".into(),
            url: None,
        }
    );
}

fn entries() -> Vec<ChapterEntry> {
    vec![
        ChapterEntry {
            title: "One".to_owned(),
            url: "https://example.test/1.htm".to_owned(),
        },
        ChapterEntry {
            title: "Two".to_owned(),
            url: "https://example.test/2.htm".to_owned(),
        },
    ]
}

#[test]
fn a_catalog_and_its_chapters_round_trip() {
    let (_directory, store) = store();
    store.upsert_book(&remote_book()).unwrap();
    store
        .save_catalog(
            &"remote:demo:1".into(),
            "https://example.test/index.htm",
            &entries(),
            10,
        )
        .unwrap();

    let catalog = store
        .cached_catalog(&"remote:demo:1".into())
        .unwrap()
        .unwrap();
    assert_eq!(catalog.catalog_url, "https://example.test/index.htm");
    assert_eq!(catalog.checked_at, 10);
    assert_eq!(catalog.chapters.len(), 2);
    assert_eq!(catalog.cached_count(), 0);

    store
        .save_chapter(
            &"remote:demo:1".into(),
            &entries()[0],
            0,
            "The first chapter.",
            20,
        )
        .unwrap();
    let catalog = store
        .cached_catalog(&"remote:demo:1".into())
        .unwrap()
        .unwrap();
    assert_eq!(catalog.cached_count(), 1);
    assert_eq!(catalog.chapters[0].fetched_at, Some(20));
    assert_eq!(
        store
            .cached_chapter(&"remote:demo:1".into(), &entries()[0].url)
            .unwrap()
            .as_deref(),
        Some("The first chapter.")
    );
    assert_eq!(
        store
            .cached_chapter(&"remote:demo:1".into(), &entries()[1].url)
            .unwrap(),
        None
    );
}

#[test]
fn refreshing_a_catalog_keeps_the_bodies_of_chapters_it_still_lists() {
    let (_directory, store) = store();
    store.upsert_book(&remote_book()).unwrap();
    store
        .save_catalog(
            &"remote:demo:1".into(),
            "https://example.test/index.htm",
            &entries(),
            10,
        )
        .unwrap();
    store
        .save_chapter(
            &"remote:demo:1".into(),
            &entries()[0],
            0,
            "The first chapter.",
            20,
        )
        .unwrap();

    let mut revised = entries();
    revised.remove(1);
    revised.insert(
        0,
        ChapterEntry {
            title: "A new first chapter".to_owned(),
            url: "https://example.test/0.htm".to_owned(),
        },
    );
    store
        .save_catalog(
            &"remote:demo:1".into(),
            "https://example.test/index.htm",
            &revised,
            30,
        )
        .unwrap();

    let catalog = store
        .cached_catalog(&"remote:demo:1".into())
        .unwrap()
        .unwrap();
    assert_eq!(catalog.cached_count(), 1, "the kept URL keeps its body");
    assert_eq!(catalog.chapters.len(), 2);
    assert_eq!(catalog.chapters[0].title, "A new first chapter");
    assert!(!catalog.chapters[0].cached);
    assert!(catalog.chapters[1].cached);
    assert_eq!(catalog.chapters[1].url, "https://example.test/1.htm");
    assert_eq!(catalog.checked_at, 30);
}

#[test]
fn removing_a_book_removes_its_cache() {
    let (_directory, store) = store();
    store.upsert_book(&remote_book()).unwrap();
    store
        .save_catalog(
            &"remote:demo:1".into(),
            "https://example.test/index.htm",
            &entries(),
            10,
        )
        .unwrap();
    store
        .save_chapter(
            &"remote:demo:1".into(),
            &entries()[0],
            0,
            "The first chapter.",
            20,
        )
        .unwrap();

    store.remove_book(&"remote:demo:1".into()).unwrap();
    assert!(
        store
            .cached_catalog(&"remote:demo:1".into())
            .unwrap()
            .is_none()
    );
    assert!(
        store
            .cached_chapter(&"remote:demo:1".into(), &entries()[0].url)
            .unwrap()
            .is_none()
    );
}

#[test]
fn a_chapter_needs_its_catalog() {
    let (_directory, store) = store();
    store.upsert_book(&remote_book()).unwrap();
    assert!(matches!(
        store.save_chapter(&"remote:demo:1".into(), &entries()[0], 0, "No catalog.", 20),
        Err(Error::Corrupt(_))
    ));
}

#[test]
fn version_eight_preserves_progress_and_notes_through_two_opens() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("legacy.db");
    let id = BookId::from("a");
    let progress = ReadingProgress::text(1, 72, 100);
    {
        let store = Store::open(&path).unwrap();
        store.upsert_book(library().get(&id).unwrap()).unwrap();
        store.set_progress(&id, progress).unwrap();
        store
            .add_annotation(&Annotation {
                id: 0,
                book_id: id.clone(),
                chapter: 1,
                offset: 6,
                end_offset: 9,
                quote: "旧书架".into(),
                note: "保留".into(),
                color: HighlightTone::Green,
                created_at: 99,
                updated_at: 99,
            })
            .unwrap();
        store.connection().unwrap().execute_batch("DROP TABLE reading_previews;DROP TABLE reading_days;ALTER TABLE progress DROP COLUMN finished;ALTER TABLE books DROP COLUMN page_count;PRAGMA user_version=8;").unwrap();
    }
    for _ in 0..2 {
        let store = Store::open(&path).unwrap();
        let library = store.load().unwrap();
        assert_eq!(library.progress(&id), Some(&progress));
        assert_eq!(library.get(&id).unwrap().page_count, 0);
        assert_eq!(store.annotations(&id).unwrap()[0].note, "保留");
        assert_eq!(store.preview(&id).unwrap(), None);
    }
}

#[test]
fn failed_schema_upgrade_rolls_back_earlier_changes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("broken.db");
    let db = Connection::open(&path).unwrap();
    db.execute_batch("CREATE TABLE progress(book_id TEXT PRIMARY KEY); CREATE VIEW books AS SELECT 'a' AS id; PRAGMA user_version=8;").unwrap();
    assert!(Store::open(&path).is_err());
    assert_eq!(
        db.query_row("PRAGMA user_version", [], |r| r.get::<_, i32>(0))
            .unwrap(),
        8
    );
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM sqlite_master WHERE name='reading_days'",
            [],
            |r| r.get::<_, i32>(0)
        )
        .unwrap(),
        0
    );
}

#[test]
fn a_version_one_database_gains_the_cache_tables() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("kanso.db");
    {
        let connection = Connection::open(&path).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE books (
                    id TEXT PRIMARY KEY NOT NULL,
                    title TEXT NOT NULL,
                    author TEXT,
                    language TEXT,
                    format TEXT NOT NULL,
                    source TEXT NOT NULL,
                    cover TEXT,
                    chapter_count INTEGER NOT NULL DEFAULT 0,
                    character_count INTEGER NOT NULL DEFAULT 0,
                    added_at INTEGER NOT NULL,
                    last_opened_at INTEGER
                );
                CREATE TABLE progress (
                    book_id TEXT PRIMARY KEY NOT NULL REFERENCES books(id) ON DELETE CASCADE,
                    chapter INTEGER NOT NULL,
                    position TEXT NOT NULL,
                    updated_at INTEGER NOT NULL
                );
                PRAGMA user_version = 1;",
            )
            .unwrap();
    }
    let store = Store::open(&path).unwrap();
    store.upsert_book(&remote_book()).unwrap();
    store
        .save_catalog(
            &"remote:demo:1".into(),
            "https://example.test/index.htm",
            &entries(),
            10,
        )
        .unwrap();
    assert_eq!(
        store
            .cached_catalog(&"remote:demo:1".into())
            .unwrap()
            .unwrap()
            .chapters
            .len(),
        2
    );
}

#[test]
fn illustrations_keep_their_files_when_their_urls_stay() {
    let (directory, store) = store();
    store.upsert_book(&remote_book()).unwrap();
    store
        .save_catalog(
            &"remote:demo:1".into(),
            "https://example.test/index.htm",
            &entries(),
            10,
        )
        .unwrap();
    let chapter = &entries()[0];
    let urls = vec![
        "https://pic.example/1.jpg".to_owned(),
        "https://pic.example/2.jpg".to_owned(),
    ];
    store
        .save_chapter_images(&"remote:demo:1".into(), &chapter.url, &urls)
        .unwrap();
    let images = store
        .cached_chapter_images(&"remote:demo:1".into(), &chapter.url)
        .unwrap();
    assert_eq!(images.len(), 2);
    assert_eq!(images[0].file, None);

    let file = directory.path().join("one.jpg");
    std::fs::write(&file, b"jpeg").unwrap();
    store
        .save_chapter_image(
            &"remote:demo:1".into(),
            &chapter.url,
            ImageFile {
                position: 0,
                file: &file,
                width: 100,
                height: 200,
            },
            30,
        )
        .unwrap();
    store
        .save_chapter_images(&"remote:demo:1".into(), &chapter.url, &urls)
        .unwrap();
    let images = store
        .cached_chapter_images(&"remote:demo:1".into(), &chapter.url)
        .unwrap();
    assert_eq!(images[0].file.as_deref(), Some(file.as_path()));
    assert_eq!((images[0].width, images[0].height), (100, 200));

    store.remove_book(&"remote:demo:1".into()).unwrap();
    assert!(
        store
            .cached_chapter_images(&"remote:demo:1".into(), &chapter.url)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn an_empty_chapter_from_version_two_is_fetched_again() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("kanso.db");
    {
        let store = Store::open(&path).unwrap();
        store.upsert_book(&remote_book()).unwrap();
        store
            .save_catalog(
                &"remote:demo:1".into(),
                "https://example.test/index.htm",
                &entries(),
                10,
            )
            .unwrap();
        store
            .save_chapter(&"remote:demo:1".into(), &entries()[0], 0, "", 20)
            .unwrap();
        // Pretend this is a version-two database: the image-cache
        // columns do not exist yet, and an empty body meant an image
        // chapter.
        let connection = store.connection().unwrap();
        connection.pragma_update(None, "user_version", 2).unwrap();
    }
    let store = Store::open(&path).unwrap();
    assert_eq!(
        store
            .cached_chapter(&"remote:demo:1".into(), &entries()[0].url)
            .unwrap(),
        None
    );
}

#[test]
fn bookmarks_and_annotations_round_trip_and_cascade_on_remove() {
    let (_dir, store) = store();
    let lib = library();
    let id: BookId = "a".into();
    store.upsert_book(lib.get(&id).unwrap()).unwrap();

    let bm_id = store
        .add_bookmark(&Bookmark {
            id: 0,
            book_id: id.clone(),
            chapter: 1,
            position: Position::Text { utf16_offset: 120 },
            label: "First line of page".into(),
            created_at: 1000,
        })
        .unwrap();
    let marks = store.bookmarks(&id).unwrap();
    assert_eq!(marks.len(), 1);
    assert_eq!(marks[0].id, bm_id);
    assert_eq!(marks[0].label, "First line of page");

    let note_id = store
        .add_annotation(&Annotation {
            id: 0,
            book_id: id.clone(),
            chapter: 2,
            offset: 55,
            end_offset: 76,
            quote: "A memorable sentence.".into(),
            note: "Initial thought".into(),
            color: HighlightTone::Blue,
            created_at: 2000,
            updated_at: 2000,
        })
        .unwrap();
    store
        .update_annotation(note_id, "Refined thought", HighlightTone::Green, 3000)
        .unwrap();
    let notes = store.annotations(&id).unwrap();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].note, "Refined thought");
    assert_eq!(notes[0].color, HighlightTone::Green);

    store.remove_book(&id).unwrap();
    assert!(store.bookmarks(&id).unwrap().is_empty());
    assert!(store.annotations(&id).unwrap().is_empty());
}

#[test]
fn glossary_inherits_only_prior_volumes_and_respects_local_overrides() {
    let (_dir, store) = store();
    for n in 1..=3 {
        let mut b = library()
            .get(&"a".into())
            .unwrap()
            .clone()
            .with_series("River", Some(n));
        b.id = BookId::new(n.to_string());
        store.upsert_book(&b).unwrap();
    }
    let id = BookId::new("2");
    store
        .upsert_glossary_term(&"1".into(), "Ada", "艾达")
        .unwrap();
    store
        .upsert_glossary_term(&"3".into(), "secret", "秘密")
        .unwrap();
    assert_eq!(
        store.translation_glossary(&id).unwrap(),
        [("Ada".into(), "艾达".into())]
    );
    store.upsert_glossary_term(&id, "Ada", "爱达").unwrap();
    assert_eq!(
        store.translation_glossary(&id).unwrap(),
        [("Ada".into(), "爱达".into())]
    );
    store.remove_glossary_term(&id, "Ada").unwrap();
    assert_eq!(
        store.translation_glossary(&id).unwrap(),
        [("Ada".into(), "艾达".into())]
    );
}

#[test]
fn ai_translations_and_glossary_round_trip_and_cascade() {
    let (_dir, store) = store();
    let lib = library();
    let id: BookId = "a".into();
    store.upsert_book(lib.get(&id).unwrap()).unwrap();

    assert_eq!(
        store.ai_translation(&id, 0, "novel", "简体中文").unwrap(),
        None
    );
    store
        .save_ai_translation(&AiTranslation {
            book_id: &id,
            chapter: 0,
            kind: "novel",
            target_lang: "简体中文",
            model: "qwen2.5:7b",
            content: "第一段译文",
            updated_at: 1000,
        })
        .unwrap();
    assert_eq!(
        store
            .ai_translation(&id, 0, "novel", "简体中文")
            .unwrap()
            .as_deref(),
        Some("第一段译文")
    );
    store
        .save_ai_translation(&AiTranslation {
            book_id: &id,
            chapter: 0,
            kind: "novel",
            target_lang: "简体中文",
            model: "qwen2.5:14b",
            content: "修订译文",
            updated_at: 2000,
        })
        .unwrap();
    assert_eq!(
        store
            .ai_translation(&id, 0, "novel", "简体中文")
            .unwrap()
            .as_deref(),
        Some("修订译文")
    );

    store.upsert_glossary_term(&id, "キリト", "桐人").unwrap();
    store.upsert_glossary_term(&id, "アスナ", "亚丝娜").unwrap();
    assert_eq!(
        store.book_glossary(&id).unwrap(),
        vec![
            ("アスナ".into(), "亚丝娜".into()),
            ("キリト".into(), "桐人".into()),
        ]
    );
    store.remove_glossary_term(&id, "アスナ").unwrap();
    assert_eq!(
        store.book_glossary(&id).unwrap(),
        vec![("キリト".into(), "桐人".into())]
    );

    store.remove_book(&id).unwrap();
    assert_eq!(
        store.ai_translation(&id, 0, "novel", "简体中文").unwrap(),
        None
    );
    assert!(store.book_glossary(&id).unwrap().is_empty());
}

#[test]
fn collections_round_trip_and_cascade_on_book_or_collection_delete() {
    let (_dir, store) = store();
    let lib = library();
    let a: BookId = "a".into();
    let b: BookId = "b".into();
    store.upsert_book(lib.get(&a).unwrap()).unwrap();
    let book_b = Book::new(
        b.clone(),
        "Second Volume",
        BookFormat::Text,
        BookSource::Local {
            path: "/tmp/b.txt".into(),
        },
        200,
    );
    store.upsert_book(&book_b).unwrap();

    let c1 = Collection {
        id: "col-1".into(),
        name: "Favorites".into(),
        created_at: 100,
    };
    store.upsert_collection(&c1).unwrap();
    store.set_book_in_collection("col-1", &a, true).unwrap();
    store.set_book_in_collection("col-1", &b, true).unwrap();

    assert_eq!(store.collections().unwrap(), vec![c1]);
    let members = store.collection_members().unwrap();
    assert_eq!(members["col-1"].len(), 2);

    // Removing book `a` cascades out of `book_collections`.
    store.remove_book(&a).unwrap();
    let members = store.collection_members().unwrap();
    assert_eq!(members["col-1"].len(), 1);
    assert!(members["col-1"].contains(&b));

    // Deleting the collection removes its memberships while keeping book `b`.
    store.delete_collection("col-1").unwrap();
    assert!(store.collections().unwrap().is_empty());
    assert!(store.collection_members().unwrap().is_empty());
    assert!(store.load().unwrap().get(&b).is_some());
}

#[test]
fn vocab_round_trip_and_anki_tsv_export() {
    let (_dir, store) = store();
    let lib = library();
    let a: BookId = "a".into();
    store.upsert_book(lib.get(&a).unwrap()).unwrap();

    let id = store
        .add_vocab(
            Some(&a),
            "Night Train",
            "星屑",
            "ほしくず",
            "stardust",
            "夜空に星屑が降る。",
            1000,
        )
        .unwrap();
    let rows = store.vocab_entries().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, id);
    assert_eq!(rows[0].word, "星屑");
    assert_eq!(rows[0].reading, "ほしくず");

    let tsv = store.export_vocab_anki_tsv().unwrap();
    assert!(tsv.contains("#separator:tab"));
    assert!(tsv.contains("星屑\tほしくず\tstardust\t夜空に星屑が降る。\tNight Train"));

    store.remove_vocab(id).unwrap();
    assert!(store.vocab_entries().unwrap().is_empty());
}
