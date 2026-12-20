use std::sync::Arc;

use kanso_core::{
    Annotation, Book, BookFormat, BookSource, Bookmark, HighlightTone, Position, ReadingProgress,
};
use kanso_store::Store;

use super::*;

fn seed_store(path: &str, chapter: usize, updated_at: i64) -> Arc<Store> {
    let store = Store::open_in_memory().unwrap();
    let book = Book::new(
        format!("local:{path}"),
        "Snow Country",
        BookFormat::Epub,
        BookSource::Local { path: path.into() },
        100,
    )
    .with_author("Yasunari Kawabata");
    store.upsert_book(&book).unwrap();
    store
        .set_progress(
            &book.id,
            ReadingProgress {
                finished: false,
                chapter,
                position: Position::Text { utf16_offset: 120 },
                updated_at,
            },
        )
        .unwrap();
    Arc::new(store)
}

#[test]
fn completion_syncs_without_local_excerpts_and_old_snapshots_still_load() {
    let sender = seed_store("/sender.epub", 1, 20);
    let recipient = seed_store("/recipient.epub", 0, 10);
    let id = "local:/sender.epub".into();
    let mut p = ReadingProgress::text(1, 20, 30);
    p.finished = true;
    sender.set_progress(&id, p).unwrap();
    sender.set_preview(&id, 30, 1., "private excerpt").unwrap();
    let snapshot = export_snapshot(&sender, "a", "sender", None).unwrap();
    let mut json = serde_json::to_value(&snapshot).unwrap();
    assert!(!json.to_string().contains("private excerpt"));
    apply_snapshot(&recipient, &snapshot).unwrap();
    assert_eq!(
        recipient
            .load()
            .unwrap()
            .progress(&"local:/recipient.epub".into()),
        Some(&p)
    );
    json["progress"][0]
        .as_object_mut()
        .unwrap()
        .remove("finished");
    let old: SyncSnapshot = serde_json::from_value(json).unwrap();
    assert!(!old.progress[0].finished);
    assert_eq!(
        apply_snapshot(&recipient, &old).unwrap().progress_updated,
        0
    );
}

#[test]
fn icloud_folder_sync_merges_progress_bookmarks_and_notes_across_different_paths() {
    let dir = tempfile::tempdir().unwrap();
    let store_a = seed_store("/Users/alice/Books/snow.epub", 5, 2000);
    let store_b = seed_store("/Users/bob/Documents/snow.epub", 2, 1000);

    store_a
        .add_bookmark(&Bookmark {
            id: 0,
            book_id: "local:/Users/alice/Books/snow.epub".into(),
            chapter: 5,
            position: Position::Text { utf16_offset: 120 },
            label: "Tunnel line".into(),
            created_at: 2000,
        })
        .unwrap();
    store_b
        .add_annotation(&Annotation {
            id: 0,
            book_id: "local:/Users/bob/Documents/snow.epub".into(),
            chapter: 2,
            offset: 10,
            end_offset: 30,
            quote: "Night sky".into(),
            note: "Lovely imagery".into(),
            color: HighlightTone::Blue,
            created_at: 1500,
            updated_at: 1500,
        })
        .unwrap();

    sync_folder(&store_a, dir.path(), "dev-a", "MacBook").unwrap();
    let rep_b = sync_folder(&store_b, dir.path(), "dev-b", "iPad").unwrap();
    assert_eq!(rep_b.progress_updated, 1);
    assert_eq!(rep_b.bookmarks_added, 1);

    let rep_a = sync_folder(&store_a, dir.path(), "dev-a", "MacBook").unwrap();
    assert_eq!(
        rep_a.progress_updated, 0,
        "older progress never overwrites newer"
    );
    assert_eq!(rep_a.annotations_merged, 1);

    let lib_b = store_b.load().unwrap();
    assert_eq!(
        lib_b
            .progress(&"local:/Users/bob/Documents/snow.epub".into())
            .unwrap()
            .chapter,
        5
    );
    assert_eq!(
        store_a
            .annotations(&"local:/Users/alice/Books/snow.epub".into())
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn lan_pairing_bidirectional_sync_and_revocation_work_end_to_end() {
    let store_a = seed_store("/mac/snow.epub", 8, 5000);
    let store_b = seed_store("/iphone/snow.epub", 1, 1000);

    let node_a = LanSyncNode::start(
        Arc::clone(&store_a),
        "dev-a".into(),
        "Mac".into(),
        Vec::new(),
        "127.0.0.1:0",
        false,
    )
    .unwrap();
    let node_b = LanSyncNode::start(
        Arc::clone(&store_b),
        "dev-b".into(),
        "iPhone".into(),
        Vec::new(),
        "127.0.0.1:0",
        false,
    )
    .unwrap();

    let addr_a = node_a.listen_addr().to_string();
    // Wrong PIN is rejected.
    assert!(
        node_b
            .pair_with(&addr_a, "000000", PairingTtl::Days7)
            .is_err()
    );

    // Correct PIN pairs both nodes.
    let pin = node_a.pairing_pin();
    let peer = node_b.pair_with(&addr_a, &pin, PairingTtl::Days7).unwrap();
    assert_eq!(peer.device_id, "dev-a");

    // Bidirectional sync propagates A's newer progress to B.
    let report = node_b.sync_with_peer("dev-a", Some(&addr_a)).unwrap();
    assert_eq!(report.progress_updated, 1);
    assert_eq!(
        store_b
            .load()
            .unwrap()
            .progress(&"local:/iphone/snow.epub".into())
            .unwrap()
            .chapter,
        8
    );

    // Once A revokes (unpairs) B, subsequent sync requests from B are rejected.
    node_a.unpair("dev-b");
    assert!(node_b.sync_with_peer("dev-a", Some(&addr_a)).is_err());
}

#[test]
fn lan_peer_pulls_missing_local_book_files() {
    let dir_a = tempfile::tempdir().unwrap();
    let dir_b = tempfile::tempdir().unwrap();
    let book_path = dir_a.path().join("night-train.txt");
    std::fs::write(&book_path, "Chapter 1\nThe silver train left the station.").unwrap();

    let store_a = Arc::new(Store::open_in_memory().unwrap());
    let store_b = Arc::new(Store::open_in_memory().unwrap());
    let book = Book::new(
        "local:night",
        "Night Train",
        BookFormat::Text,
        BookSource::Local { path: book_path },
        100,
    );
    store_a.upsert_book(&book).unwrap();

    let node_a = LanSyncNode::start(
        Arc::clone(&store_a),
        "dev-a".into(),
        "Mac".into(),
        Vec::new(),
        "127.0.0.1:0",
        false,
    )
    .unwrap();
    let node_b = LanSyncNode::start(
        Arc::clone(&store_b),
        "dev-b".into(),
        "iPad".into(),
        Vec::new(),
        "127.0.0.1:0",
        false,
    )
    .unwrap();

    let addr_a = node_a.listen_addr().to_string();
    let pin = node_a.pairing_pin();
    node_b.pair_with(&addr_a, &pin, PairingTtl::Never).unwrap();

    let pulled = node_b
        .pull_missing_books("dev-a", Some(&addr_a), dir_b.path())
        .unwrap();
    assert_eq!(pulled.len(), 1);
    assert_eq!(
        std::fs::read_to_string(&pulled[0]).unwrap(),
        "Chapter 1\nThe silver train left the station."
    );
}

#[test]
fn webdav_and_komga_reject_unsafe_inputs_and_round_trip_over_http() {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::thread;

    // Validation edge cases.
    assert!(webdav_snapshot_url("file:///etc/passwd", "snap.json").is_err());
    assert!(webdav_snapshot_url("https://dav.test", "../escape.json").is_err());
    assert!(komga_progress_request("ftp://host", "123", 1, false).is_err());
    assert!(komga_progress_request("http://host:25600", "bad/id", 1, false).is_err());

    // Build a remote snapshot with progress on chapter 7.
    let remote_store = Store::open_in_memory().unwrap();
    let remote_book = Book::new(
        "local:/remote/novel.epub",
        "Starlight",
        BookFormat::Epub,
        BookSource::Local {
            path: "/remote/novel.epub".into(),
        },
        10,
    );
    remote_store.upsert_book(&remote_book).unwrap();
    remote_store
        .set_progress(
            &remote_book.id,
            ReadingProgress {
                chapter: 7,
                position: Position::Text { utf16_offset: 320 },
                updated_at: 5000,
                finished: false,
            },
        )
        .unwrap();
    let remote_bytes =
        serialize_snapshot(&export_snapshot(&remote_store, "dev-remote", "iPad", None).unwrap())
            .unwrap();

    // Start a tiny loopback mock WebDAV + Komga server accepting GET, PUT, PATCH.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let expected_auth = basic_auth_header("kanso", "pass123").unwrap();
    let server_auth = expected_auth.clone();
    let server = thread::spawn(move || {
        let mut received_put = Vec::new();
        let mut received_patch = String::new();
        for _ in 0..3 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut req_line = String::new();
            reader.read_line(&mut req_line).unwrap();
            let mut content_len = 0usize;
            let mut auth = String::new();
            let mut api_key = String::new();
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    break;
                }
                if let Some((k, v)) = trimmed.split_once(':') {
                    match k.trim().to_ascii_lowercase().as_str() {
                        "content-length" => content_len = v.trim().parse().unwrap_or(0),
                        "authorization" => auth = v.trim().to_owned(),
                        "x-api-key" => api_key = v.trim().to_owned(),
                        _ => {}
                    }
                }
            }
            let mut body = vec![0u8; content_len];
            reader.read_exact(&mut body).unwrap();

            if req_line.starts_with("GET /kanso/kanso-snapshot.json ") {
                assert_eq!(auth, server_auth);
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    remote_bytes.len()
                );
                stream.write_all(head.as_bytes()).unwrap();
                stream.write_all(&remote_bytes).unwrap();
            } else if req_line.starts_with("PUT /kanso/kanso-snapshot.json ") {
                assert_eq!(auth, server_auth);
                received_put = body;
                stream
                    .write_all(b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                    .unwrap();
            } else if req_line.starts_with("PATCH /api/v1/books/0BK9/read-progress ") {
                assert_eq!(api_key, "secret-komga-key");
                received_patch = String::from_utf8(body).unwrap();
                stream
                    .write_all(b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                    .unwrap();
            } else {
                panic!("unexpected request: {req_line}");
            }
        }
        (received_put, received_patch)
    });

    // 1) Client GETs WebDAV snapshot, merges into local store (which has an older chapter 2).
    let local_store = Store::open_in_memory().unwrap();
    let local_book = Book::new(
        "local:/mac/novel.epub",
        "Starlight",
        BookFormat::Epub,
        BookSource::Local {
            path: "/mac/novel.epub".into(),
        },
        10,
    );
    local_store.upsert_book(&local_book).unwrap();
    local_store
        .set_progress(
            &local_book.id,
            ReadingProgress {
                chapter: 2,
                position: Position::Text { utf16_offset: 10 },
                updated_at: 1000,
                finished: false,
            },
        )
        .unwrap();

    let dav_url =
        webdav_snapshot_url(&format!("http://{addr}/kanso/"), "kanso-snapshot.json").unwrap();
    let dav_path = dav_url.strip_prefix(&format!("http://{addr}")).unwrap();
    let mut s = std::net::TcpStream::connect(addr).unwrap();
    write!(
        s,
        "GET {dav_path} HTTP/1.1\r\nHost: {addr}\r\nAuthorization: {expected_auth}\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).unwrap();
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
    let pulled = deserialize_snapshot(&raw[split..]).unwrap();
    let report = apply_snapshot(&local_store, &pulled).unwrap();
    assert_eq!(report.progress_updated, 1);
    assert_eq!(
        local_store
            .load()
            .unwrap()
            .progress(&local_book.id)
            .unwrap()
            .chapter,
        7
    );

    // 2) Client PUTs merged snapshot back to WebDAV.
    let merged_bytes =
        serialize_snapshot(&export_snapshot(&local_store, "dev-local", "Mac", None).unwrap())
            .unwrap();
    let mut s = std::net::TcpStream::connect(addr).unwrap();
    write!(
        s,
        "PUT {dav_path} HTTP/1.1\r\nHost: {addr}\r\nAuthorization: {expected_auth}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        merged_bytes.len()
    )
    .unwrap();
    s.write_all(&merged_bytes).unwrap();
    let mut resp = String::new();
    s.read_to_string(&mut resp).unwrap();
    assert!(resp.starts_with("HTTP/1.1 204"));

    // 3) Client PATCHes Komga reading progress.
    let (komga_url, komga_body) =
        komga_progress_request(&format!("http://{addr}"), "0BK9", 42, true).unwrap();
    let komga_path = komga_url.strip_prefix(&format!("http://{addr}")).unwrap();
    let mut s = std::net::TcpStream::connect(addr).unwrap();
    write!(
        s,
        "PATCH {komga_path} HTTP/1.1\r\nHost: {addr}\r\nX-API-Key: secret-komga-key\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{komga_body}",
        komga_body.len()
    )
    .unwrap();
    let mut resp = String::new();
    s.read_to_string(&mut resp).unwrap();
    assert!(resp.starts_with("HTTP/1.1 204"));

    let (received_put, received_patch) = server.join().unwrap();
    let put_snap = deserialize_snapshot(&received_put).unwrap();
    assert_eq!(put_snap.progress.len(), 1);
    assert_eq!(put_snap.progress[0].chapter, 7);
    assert!(received_patch.contains("\"page\":42"));
    assert!(received_patch.contains("\"completed\":true"));
}
