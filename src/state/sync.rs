//! Multi-device incremental sync (iCloud Drive folder + decentralized LAN P2P).

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use kanso_sync::{
    DiscoveredPeer, LanSyncNode, PairedPeer, PairingTtl, default_icloud_dir, serialize_peers,
    sync_folder,
};
use nsh_core::file_dialog::OpenDialog;
use nsh_core::prelude::*;

use super::AppState;

impl AppState {
    // ── Multi-device incremental sync (iCloud Drive + LAN P2P) ───────────

    /// Whether the multi-device sync modal is open.
    pub fn sync_open(&self) -> bool {
        self.sync_open.get()
    }

    /// Close button ref of the multi-device sync modal.
    pub fn sync_close(&self) -> ElementRef {
        self.sync_close
    }

    /// Opens the top-level Multi-Device Sync modal.
    pub fn open_sync(&self) {
        self.sort_open.set(false);
        self.settings_open.set(false);
        self.sources_open.set(false);
        self.sync_open.set(true);
        let state = self.clone();
        set_timeout(Duration::from_millis(16), move || state.sync_close.focus());
    }

    /// Closes the Multi-Device Sync modal.
    pub fn close_sync(&self) {
        self.sync_open.set(false);
    }

    /// Whether any sync channel (iCloud or LAN) is currently active.
    pub fn sync_any_active(&self) -> bool {
        self.sync_icloud_enabled.get() || self.sync_lan_enabled.get()
    }

    /// This device's stable sync identifier.
    pub fn sync_device_id(&self) -> String {
        self.sync_device_id.clone()
    }

    /// This device's display name for sync peers.
    pub fn sync_device_name(&self) -> String {
        self.sync_device_name.clone()
    }

    /// Whether iCloud Drive / folder incremental sync is enabled.
    pub fn sync_icloud_enabled(&self) -> bool {
        self.sync_icloud_enabled.get()
    }

    /// Configured iCloud Drive or shared folder sync path.
    pub fn sync_folder_path(&self) -> String {
        self.sync_folder_path.get()
    }

    /// Whether decentralized LAN pairing & auto-sync is enabled.
    pub fn sync_lan_enabled(&self) -> bool {
        self.sync_lan_enabled.get()
    }

    /// Running LAN server address (`ip:port`), when enabled.
    pub fn sync_lan_addr(&self) -> String {
        self.sync_lan_addr.get()
    }

    /// Current 6-digit pairing PIN for incoming LAN pairing requests.
    pub fn sync_lan_pin(&self) -> String {
        self.sync_lan_pin.get()
    }

    /// Selected pairing expiration preset.
    pub fn sync_lan_ttl(&self) -> PairingTtl {
        self.sync_lan_ttl.get()
    }

    /// Persisted paired LAN peers.
    pub fn sync_lan_peers(&self) -> Vec<PairedPeer> {
        self.sync_lan_peers.get()
    }

    /// Currently discovered online Kanso peers on the LAN.
    pub fn sync_lan_discovered(&self) -> Vec<DiscoveredPeer> {
        self.sync_lan_discovered.get()
    }

    /// Target LAN peer address in the pairing form.
    pub fn sync_pair_addr(&self) -> String {
        self.sync_pair_addr.get()
    }

    /// Updates target LAN peer address in the pairing form.
    pub fn set_sync_pair_addr(&self, value: &str) {
        self.sync_pair_addr.set(value.to_owned());
    }

    /// Target 6-digit PIN in the pairing form.
    pub fn sync_pair_pin(&self) -> String {
        self.sync_pair_pin.get()
    }

    /// Updates target 6-digit PIN in the pairing form.
    pub fn set_sync_pair_pin(&self, value: &str) {
        self.sync_pair_pin.set(value.to_owned());
    }

    /// Last sync or pairing status message.
    pub fn sync_status(&self) -> Option<SharedString> {
        self.sync_status.get()
    }

    /// Starts enabled background sync channels on app launch.
    pub(super) fn init_sync_services(&self) {
        if self.sync_lan_enabled.get_untracked() {
            self.start_lan_node();
        }
        if self.sync_icloud_enabled.get_untracked() {
            let state = self.clone();
            set_timeout(Duration::from_millis(1200), move || {
                state.sync_icloud_now();
            });
        }
    }

    /// Toggles iCloud Drive / folder incremental sync.
    pub fn toggle_sync_icloud(&self) {
        let next = !self.sync_icloud_enabled.get_untracked();
        self.sync_icloud_enabled.set(next);
        self.save_setting("sync_icloud_enabled", if next { "1" } else { "0" });
        if next {
            if self.sync_folder_path.get_untracked().is_empty()
                && let Some(dir) = default_icloud_dir()
            {
                let path = dir.to_string_lossy().into_owned();
                self.sync_folder_path.set(path.clone());
                self.save_setting("sync_folder_path", &path);
            }
            self.sync_icloud_now();
        }
    }

    /// Lets the user pick an iCloud Drive or custom folder for incremental sync.
    pub fn pick_sync_folder(&self) {
        let picked = pick_paths(OpenDialog::folders().button_label("Select"));
        let state = self.clone();
        Owner::detached().run(move || {
            spawn(async move {
                if let Ok(Some(paths)) = picked.await
                    && let Some(dir) = paths.into_iter().next()
                {
                    let path = dir.to_string_lossy().into_owned();
                    state.sync_folder_path.set(path.clone());
                    state.save_setting("sync_folder_path", &path);
                    state.sync_icloud_enabled.set(true);
                    state.save_setting("sync_icloud_enabled", "1");
                    state.sync_icloud_now();
                }
            });
        });
    }

    /// Runs one iCloud Drive / folder incremental sync off the UI thread.
    pub fn sync_icloud_now(&self) {
        let Some(store) = self.store.clone() else {
            return;
        };
        let folder = self.sync_folder_path.get_untracked();
        if folder.trim().is_empty() {
            self.sync_status.set(Some(t!("sync.no_folder").into()));
            return;
        }
        let path = PathBuf::from(folder);
        let device_id = self.sync_device_id.clone();
        let device_name = self.sync_device_name.clone();
        let state = self.clone();
        Owner::detached().run(move || {
            spawn(async move {
                let res =
                    blocking(move || sync_folder(&store, &path, &device_id, &device_name)).await;
                match res {
                    Ok(Ok(report)) => {
                        state.reload_library_from_store();
                        state.sync_status.set(Some(
                            t!("sync.done", count = report.total_changes())
                                .to_string()
                                .into(),
                        ));
                    }
                    Ok(Err(error)) => {
                        state.sync_status.set(Some(error.to_string().into()));
                    }
                    Err(error) => {
                        state.sync_status.set(Some(error.to_string().into()));
                    }
                }
            });
        });
    }

    /// Toggles decentralized LAN pairing & auto-sync.
    pub fn toggle_sync_lan(&self) {
        let next = !self.sync_lan_enabled.get_untracked();
        self.sync_lan_enabled.set(next);
        self.save_setting("sync_lan_enabled", if next { "1" } else { "0" });
        if next {
            self.start_lan_node();
        } else {
            *self.lan_node.borrow_mut() = None;
            self.sync_lan_addr.set(String::new());
            self.sync_lan_pin.set(String::new());
            self.sync_lan_discovered.set(Vec::new());
        }
    }

    /// Starts the local LAN sync server and periodic auto-sync tick.
    pub(super) fn start_lan_node(&self) {
        if self.lan_node.borrow().is_some() {
            return;
        }
        let Some(store) = self.store.clone() else {
            return;
        };
        let peers = self.sync_lan_peers.get_untracked();
        match LanSyncNode::start(
            store,
            self.sync_device_id.clone(),
            self.sync_device_name.clone(),
            peers,
            "0.0.0.0:0",
            true,
        ) {
            Ok(node) => {
                let node = Arc::new(node);
                self.sync_lan_addr.set(node.display_addr());
                self.sync_lan_pin.set(node.pairing_pin());
                *self.lan_node.borrow_mut() = Some(node);
                self.schedule_lan_tick();
            }
            Err(error) => {
                self.sync_status.set(Some(error.to_string().into()));
                self.sync_lan_enabled.set(false);
                self.save_setting("sync_lan_enabled", "0");
            }
        }
    }

    /// Periodically refreshes discovered LAN peers and auto-syncs with every
    /// online, active (non-expired, non-revoked) paired peer.
    pub(super) fn schedule_lan_tick(&self) {
        let state = self.clone();
        set_timeout(Duration::from_secs(12), move || {
            let Some(node) = state.lan_node.borrow().clone() else {
                return;
            };
            state.sync_lan_discovered.set(node.discovered_peers());
            state.sync_lan_pin.set(node.pairing_pin());
            let peers_before = node.peers();
            state.persist_lan_peers(&peers_before);

            let bg_state = state.clone();
            Owner::detached().run(move || {
                spawn(async move {
                    let sync_node = Arc::clone(&node);
                    let res = blocking(move || {
                        let report = sync_node.auto_sync_online_peers();
                        (report, sync_node.peers())
                    })
                    .await;
                    if let Ok((report, updated_peers)) = res {
                        bg_state.persist_lan_peers(&updated_peers);
                        if report.total_changes() > 0 {
                            bg_state.reload_library_from_store();
                            bg_state.sync_status.set(Some(
                                t!("sync.auto_done", count = report.total_changes())
                                    .to_string()
                                    .into(),
                            ));
                        }
                    }
                    if bg_state.sync_lan_enabled.get_untracked() {
                        bg_state.schedule_lan_tick();
                    }
                });
            });
        });
    }

    /// Updates the pairing TTL preset (7 days / 30 days / Never).
    pub fn set_sync_lan_ttl(&self, ttl: PairingTtl) {
        self.sync_lan_ttl.set(ttl);
        if let Some(node) = self.lan_node.borrow().as_ref() {
            node.set_pairing_ttl(ttl);
        }
    }

    /// Rotates the incoming 6-digit pairing PIN.
    pub fn rotate_sync_pin(&self) {
        if let Some(node) = self.lan_node.borrow().as_ref() {
            self.sync_lan_pin.set(node.rotate_pin());
        }
    }

    /// Selects a discovered LAN peer into the pairing address field.
    pub fn pick_discovered_peer(&self, addr: &str) {
        self.sync_pair_addr.set(addr.to_owned());
    }

    /// Pairs with the remote device specified by `sync_pair_addr` and `sync_pair_pin`.
    pub fn submit_lan_pair(&self) {
        let Some(node) = self.lan_node.borrow().clone() else {
            self.sync_status.set(Some(t!("sync.lan_off").into()));
            return;
        };
        let addr = self.sync_pair_addr.get_untracked().trim().to_owned();
        let pin = self.sync_pair_pin.get_untracked().trim().to_owned();
        if addr.is_empty() || pin.is_empty() {
            self.sync_status.set(Some(t!("sync.pair_missing").into()));
            return;
        }
        let ttl = self.sync_lan_ttl.get_untracked();
        let state = self.clone();
        Owner::detached().run(move || {
            spawn(async move {
                let res = blocking(move || {
                    let peer = node.pair_with(&addr, &pin, ttl)?;
                    let report = node.sync_with_peer(&peer.device_id, Some(&addr)).ok();
                    Ok::<_, kanso_core::Error>((peer, node.peers(), report))
                })
                .await;
                match res {
                    Ok(Ok((peer, peers, report))) => {
                        state.persist_lan_peers(&peers);
                        state.sync_pair_pin.set(String::new());
                        state.reload_library_from_store();
                        let changes = report.map_or(0, |r| r.total_changes());
                        state.sync_status.set(Some(
                            t!("sync.paired_ok", name = peer.device_name, count = changes)
                                .to_string()
                                .into(),
                        ));
                    }
                    Ok(Err(error)) => {
                        state.sync_status.set(Some(error.to_string().into()));
                    }
                    Err(error) => {
                        state.sync_status.set(Some(error.to_string().into()));
                    }
                }
            });
        });
    }

    /// Manually triggers bidirectional incremental sync with one paired LAN peer.
    pub fn sync_lan_peer_now(&self, peer_device_id: String) {
        let Some(node) = self.lan_node.borrow().clone() else {
            return;
        };
        let state = self.clone();
        Owner::detached().run(move || {
            spawn(async move {
                let res = blocking(move || {
                    let report = node.sync_with_peer(&peer_device_id, None)?;
                    Ok::<_, kanso_core::Error>((report, node.peers()))
                })
                .await;
                match res {
                    Ok(Ok((report, peers))) => {
                        state.persist_lan_peers(&peers);
                        state.reload_library_from_store();
                        state.sync_status.set(Some(
                            t!("sync.done", count = report.total_changes())
                                .to_string()
                                .into(),
                        ));
                    }
                    Ok(Err(error)) => {
                        state.sync_status.set(Some(error.to_string().into()));
                    }
                    Err(error) => {
                        state.sync_status.set(Some(error.to_string().into()));
                    }
                }
            });
        });
    }

    /// Revokes (unpairs) a paired LAN peer immediately.
    pub fn unpair_lan_peer(&self, peer_device_id: &str) {
        let updated = if let Some(node) = self.lan_node.borrow().as_ref() {
            node.unpair(peer_device_id)
        } else {
            let mut peers = self.sync_lan_peers.get_untracked();
            if let Some(p) = peers.iter_mut().find(|p| p.device_id == peer_device_id) {
                p.revoked = true;
            }
            peers
        };
        self.persist_lan_peers(&updated);
        self.sync_status.set(Some(t!("sync.unpaired").into()));
    }

    /// Removes a revoked or expired peer entry from the list.
    pub fn forget_lan_peer(&self, peer_device_id: &str) {
        let updated = if let Some(node) = self.lan_node.borrow().as_ref() {
            node.forget_peer(peer_device_id)
        } else {
            let mut peers = self.sync_lan_peers.get_untracked();
            peers.retain(|p| p.device_id != peer_device_id);
            peers
        };
        self.persist_lan_peers(&updated);
    }

    /// Pulls missing local book files from a paired LAN peer and imports them.
    pub fn pull_lan_peer_books(&self, peer_device_id: String) {
        let Some(node) = self.lan_node.borrow().clone() else {
            return;
        };
        let Some(target_dir) = self.downloads_dir.clone() else {
            return;
        };
        self.sync_status
            .set(Some(t!("sync.pulling_books").to_string().into()));
        let state = self.clone();
        Owner::detached().run(move || {
            spawn(async move {
                let res =
                    blocking(move || node.pull_missing_books(&peer_device_id, None, &target_dir))
                        .await;
                match res {
                    Ok(Ok(paths)) if paths.is_empty() => {
                        state
                            .sync_status
                            .set(Some(t!("sync.pull_none").to_string().into()));
                    }
                    Ok(Ok(paths)) => {
                        let count = paths.len();
                        state.import_paths(paths, false);
                        state
                            .sync_status
                            .set(Some(t!("sync.pull_done", count = count).to_string().into()));
                    }
                    Ok(Err(error)) => {
                        state.sync_status.set(Some(error.to_string().into()));
                    }
                    Err(error) => {
                        state.sync_status.set(Some(error.to_string().into()));
                    }
                }
            });
        });
    }

    /// Configured WebDAV server URL.
    pub fn sync_webdav_url(&self) -> String {
        self.sync_webdav_url.get()
    }

    /// Updates and persists the WebDAV server URL.
    pub fn set_sync_webdav_url(&self, value: &str) {
        self.sync_webdav_url.set(value.to_owned());
        self.remember("sync_webdav_url", value.trim());
    }

    /// Configured WebDAV username.
    pub fn sync_webdav_user(&self) -> String {
        self.sync_webdav_user.get()
    }

    /// Updates and persists the WebDAV username.
    pub fn set_sync_webdav_user(&self, value: &str) {
        self.sync_webdav_user.set(value.to_owned());
        self.remember("sync_webdav_user", value.trim());
    }

    /// Configured WebDAV password.
    pub fn sync_webdav_pass(&self) -> String {
        self.sync_webdav_pass.get()
    }

    /// Updates and persists the WebDAV password.
    pub fn set_sync_webdav_pass(&self, value: &str) {
        self.sync_webdav_pass.set(value.to_owned());
        self.remember("sync_webdav_pass", value);
    }

    /// Configured Komga server URL for reading-progress write-back.
    pub fn sync_komga_url(&self) -> String {
        self.sync_komga_url.get()
    }

    /// Updates and persists the Komga server URL.
    pub fn set_sync_komga_url(&self, value: &str) {
        self.sync_komga_url.set(value.to_owned());
        self.remember("sync_komga_url", value.trim());
    }

    /// Configured Komga API key (`X-API-Key`).
    pub fn sync_komga_key(&self) -> String {
        self.sync_komga_key.get()
    }

    /// Updates and persists the Komga API key.
    pub fn set_sync_komga_key(&self, value: &str) {
        self.sync_komga_key.set(value.to_owned());
        self.remember("sync_komga_key", value.trim());
    }

    /// Performs a bidirectional WebDAV snapshot sync (`GET` -> merge -> `PUT`).
    pub fn sync_webdav_now(&self) {
        let Some(store) = self.store.clone() else {
            return;
        };
        let base_url = self.sync_webdav_url.get_untracked();
        let url = match kanso_sync::webdav_snapshot_url(&base_url, "kanso-snapshot.json") {
            Ok(u) => u,
            Err(error) => {
                self.sync_status.set(Some(error.to_string().into()));
                return;
            }
        };
        let auth = kanso_sync::basic_auth_header(
            &self.sync_webdav_user.get_untracked(),
            &self.sync_webdav_pass.get_untracked(),
        );
        let device_id = self.sync_device_id.clone();
        let device_name = self.sync_device_name.clone();
        self.sync_status
            .set(Some(t!("sync.webdav_syncing").to_string().into()));
        let state = self.clone();
        Owner::detached().run(move || {
            spawn(async move {
                let mut get_req = HttpRequest::get(&url);
                if let Some(ref h) = auth {
                    get_req = get_req.header("Authorization", h.clone());
                }
                let mut changes = 0usize;
                if let Ok(resp) = fetch(get_req).await
                    && resp.ok()
                    && let Ok(remote) = kanso_sync::deserialize_snapshot(&resp.body)
                    && let Ok(report) = kanso_sync::apply_snapshot(&store, &remote)
                {
                    changes = report.total_changes();
                }

                let local =
                    match kanso_sync::export_snapshot(&store, &device_id, &device_name, None) {
                        Ok(snap) => snap,
                        Err(error) => {
                            state.sync_status.set(Some(error.to_string().into()));
                            return;
                        }
                    };
                let body = match kanso_sync::serialize_snapshot(&local) {
                    Ok(b) => b,
                    Err(error) => {
                        state.sync_status.set(Some(error.to_string().into()));
                        return;
                    }
                };
                let mut put_req = HttpRequest::new("PUT", &url)
                    .header("Content-Type", "application/json")
                    .body(body);
                if let Some(ref h) = auth {
                    put_req = put_req.header("Authorization", h.clone());
                }
                match fetch(put_req).await {
                    Ok(resp) if resp.ok() || resp.status() == 201 || resp.status() == 204 => {
                        if changes > 0 {
                            state.reload_library_from_store();
                        }
                        state.sync_status.set(Some(
                            t!("sync.webdav_done", count = changes).to_string().into(),
                        ));
                    }
                    Ok(resp) => {
                        state
                            .sync_status
                            .set(Some(format!("WebDAV PUT HTTP {}", resp.status()).into()));
                    }
                    Err(error) => {
                        state.sync_status.set(Some(error.into()));
                    }
                }
            });
        });
    }

    /// Writes reading progress back to a configured Komga server via
    /// `PATCH /api/v1/books/{id}/read-progress`.
    pub fn push_komga_progress(
        &self,
        komga_book_id: String,
        page_one_based: usize,
        completed: bool,
    ) {
        let base_url = self.sync_komga_url.get_untracked();
        if base_url.trim().is_empty() {
            return;
        }
        let Ok((url, body)) = kanso_sync::komga_progress_request(
            &base_url,
            &komga_book_id,
            page_one_based,
            completed,
        ) else {
            return;
        };
        let api_key = self.sync_komga_key.get_untracked();
        Owner::detached().run(move || {
            spawn(async move {
                let mut req = HttpRequest::new("PATCH", &url)
                    .header("Content-Type", "application/json")
                    .body(body.into_bytes());
                if !api_key.trim().is_empty() {
                    req = req.header("X-API-Key", api_key.trim().to_owned());
                }
                let _ = fetch(req).await;
            });
        });
    }

    pub(super) fn save_setting(&self, key: &str, value: &str) {
        if let Some(store) = self.store.as_ref()
            && let Err(error) = store.set_setting(key, value)
        {
            log::warn!("setting {key}: {error}");
        }
    }

    pub(super) fn persist_lan_peers(&self, peers: &[PairedPeer]) {
        self.sync_lan_peers.set(peers.to_vec());
        if let Some(json) = serialize_peers(peers) {
            self.save_setting("sync_lan_peers", &json);
        }
    }

    pub(super) fn reload_library_from_store(&self) {
        if let Some(store) = self.store.as_ref()
            && let Ok(library) = store.load()
        {
            self.library.set(library);
            if let Some(opened) = self.opened.get_untracked() {
                self.load_book_notes(&opened.book.id);
            }
        }
    }
}
