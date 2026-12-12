//! Folder-based incremental sync (iCloud Drive, Dropbox, Syncthing, or any
//! shared directory).
//!
//! Each device writes its own snapshot atomically to
//! `<sync_dir>/devices/<device_id>.json` and merges every other device's file,
//! eliminating write-write conflicts across iCloud Drive devices.

use std::path::{Path, PathBuf};

use kanso_core::{Error, Result};
use kanso_store::Store;

use crate::snapshot::{SyncReport, SyncSnapshot, apply_snapshot, export_snapshot};

/// Returns the default macOS iCloud Drive sync folder when iCloud Drive is
/// present on the system (`~/Library/Mobile Documents/com~apple~CloudDocs/KansoSync`).
pub fn default_icloud_dir() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from)?;
    let cloud_docs = home.join("Library/Mobile Documents/com~apple~CloudDocs");
    if cloud_docs.is_dir() {
        Some(cloud_docs.join("KansoSync"))
    } else {
        None
    }
}

/// Runs a full push-and-pull incremental sync against `sync_dir`.
///
/// 1. Atomically writes this device's snapshot to `<sync_dir>/devices/<device_id>.json`.
/// 2. Reads every other `*.json` file in `<sync_dir>/devices/` and merges newer
///    progress, bookmarks, highlights, notes, and series metadata into `store`.
pub fn sync_folder(
    store: &Store,
    sync_dir: &Path,
    device_id: &str,
    device_name: &str,
) -> Result<SyncReport> {
    let devices_dir = sync_dir.join("devices");
    std::fs::create_dir_all(&devices_dir)?;

    let local_snapshot = export_snapshot(store, device_id, device_name, None)?;
    let payload = serde_json::to_vec_pretty(&local_snapshot)
        .map_err(|error| Error::Corrupt(format!("sync serialize: {error}")))?;

    let safe_id = sanitize_filename(device_id);
    let target = devices_dir.join(format!("{safe_id}.json"));
    let temp = devices_dir.join(format!(".{safe_id}.json.tmp"));
    std::fs::write(&temp, &payload)?;
    std::fs::rename(&temp, &target)?;

    let mut combined = SyncReport::default();
    let entries = std::fs::read_dir(&devices_dir)?;
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !name.ends_with(".json") || name.starts_with('.') {
            continue;
        }
        if name == format!("{safe_id}.json") {
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let Ok(remote) = serde_json::from_slice::<SyncSnapshot>(&bytes) else {
            continue;
        };
        if remote.device_id == device_id {
            continue;
        }
        let report = apply_snapshot(store, &remote)?;
        combined.merge(report);
    }

    Ok(combined)
}

fn sanitize_filename(raw: &str) -> String {
    let clean: String = raw
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                ch
            } else {
                '_'
            }
        })
        .take(64)
        .collect();
    if clean.is_empty() {
        "device".to_owned()
    } else {
        clean
    }
}
