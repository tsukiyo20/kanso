//! Multi-device incremental sync for Kanso:
//! - **iCloud Drive / Folder Sync**: conflict-free per-device snapshot files.
//! - **Decentralized LAN Sync**: UDP discovery, 6-digit PIN pairing with
//!   optional expiration & revocation, and HMAC-SHA256 authenticated
//!   bidirectional incremental sync.

mod crypto;
mod folder_sync;
mod lan;
mod snapshot;
mod webdav;

pub use crypto::{generate_pin, generate_secret};
pub use folder_sync::{default_icloud_dir, sync_folder};
pub use lan::{DISCOVERY_PORT, DiscoveredPeer, LanSyncNode, PairedPeer, PairingTtl, ShareableBook};
pub use snapshot::{
    SNAPSHOT_VERSION, SyncReport, SyncSnapshot, apply_snapshot, book_sync_key, export_snapshot,
};
pub use webdav::{basic_auth_header, komga_progress_request, webdav_snapshot_url};

/// Serializes paired LAN peers to JSON for SQLite settings storage.
pub fn serialize_peers(peers: &[PairedPeer]) -> Option<String> {
    serde_json::to_string(peers).ok()
}

/// Deserializes paired LAN peers from SQLite settings storage.
pub fn deserialize_peers(raw: &str) -> Vec<PairedPeer> {
    serde_json::from_str(raw).unwrap_or_default()
}

/// Serializes a [`SyncSnapshot`] to JSON bytes (for WebDAV PUT).
pub fn serialize_snapshot(snapshot: &SyncSnapshot) -> kanso_core::Result<Vec<u8>> {
    serde_json::to_vec(snapshot).map_err(|e| kanso_core::Error::Corrupt(e.to_string()))
}

/// Deserializes a [`SyncSnapshot`] from JSON bytes (for WebDAV GET).
pub fn deserialize_snapshot(bytes: &[u8]) -> kanso_core::Result<SyncSnapshot> {
    serde_json::from_slice(bytes).map_err(|e| kanso_core::Error::Corrupt(e.to_string()))
}

#[cfg(test)]
mod tests;
