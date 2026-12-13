//! Multi-device incremental sync for Kanso:
//! - **iCloud Drive / Folder Sync**: conflict-free per-device snapshot files.
//! - **Decentralized LAN Sync**: UDP discovery, 6-digit PIN pairing with
//!   optional expiration & revocation, and HMAC-SHA256 authenticated
//!   bidirectional incremental sync.

mod crypto;
mod folder_sync;
mod lan;
mod snapshot;

pub use crypto::{generate_pin, generate_secret};
pub use folder_sync::{default_icloud_dir, sync_folder};
pub use lan::{DISCOVERY_PORT, DiscoveredPeer, LanSyncNode, PairedPeer, PairingTtl};
pub use snapshot::{
    SNAPSHOT_VERSION, SyncReport, SyncSnapshot, apply_snapshot, book_sync_key, export_snapshot,
};

/// Serializes paired LAN peers to JSON for SQLite settings storage.
pub fn serialize_peers(peers: &[PairedPeer]) -> Option<String> {
    serde_json::to_string(peers).ok()
}

/// Deserializes paired LAN peers from SQLite settings storage.
pub fn deserialize_peers(raw: &str) -> Vec<PairedPeer> {
    serde_json::from_str(raw).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use kanso_core::{
        Annotation, Book, BookFormat, BookSource, Bookmark, HighlightTone, Position,
        ReadingProgress,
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
}
