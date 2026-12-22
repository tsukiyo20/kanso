//! Decentralized LAN peer pairing, UDP discovery, and HMAC-authenticated
//! bidirectional incremental sync (`#![forbid(unsafe_code)]`, pure `std::net`).

use std::collections::HashSet;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use kanso_core::{BookSource, Error, Result, now_ms};
use kanso_store::Store;
use serde::{Deserialize, Serialize};

use crate::crypto::{ct_eq, generate_pin, generate_secret, sign_payload, verify_payload};
use crate::snapshot::{SyncReport, SyncSnapshot, apply_snapshot, book_sync_key, export_snapshot};

/// UDP port used for zero-config LAN discovery beacons.
pub const DISCOVERY_PORT: u16 = 47831;
/// Maximum HTTP request/response body size accepted on the LAN sync socket (16 MiB).
const MAX_BODY_BYTES: usize = 16 * 1024 * 1024;
/// Maximum single book file size streamed over LAN transfer (128 MiB).
const MAX_BOOK_BYTES: u64 = 128 * 1024 * 1024;
/// How long a discovered LAN peer stays considered online without a fresh beacon.
const DISCOVERY_TTL_MS: i64 = 25_000;

/// Pairing duration preset chosen when pairing two LAN devices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PairingTtl {
    /// Pair expires after 7 days.
    Days7,
    /// Pair expires after 30 days.
    #[default]
    Days30,
    /// Pair never expires until explicitly unpaired.
    Never,
}

impl PairingTtl {
    /// All presets in UI order.
    pub const ALL: [Self; 3] = [Self::Days7, Self::Days30, Self::Never];

    /// Computes the expiration timestamp from `now` in Unix milliseconds.
    pub fn expires_at(self, now: i64) -> Option<i64> {
        match self {
            Self::Days7 => Some(now + 7 * 24 * 60 * 60 * 1000),
            Self::Days30 => Some(now + 30 * 24 * 60 * 60 * 1000),
            Self::Never => None,
        }
    }
}

/// A paired LAN peer stored persistently in SQLite settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairedPeer {
    /// Stable device identifier of the peer.
    pub device_id: String,
    /// Human-readable device name.
    pub device_name: String,
    /// 256-bit shared HMAC secret (hex-encoded).
    pub shared_secret: String,
    /// When the devices were paired (Unix ms).
    pub paired_at: i64,
    /// Optional expiration timestamp (Unix ms); `None` means never expires.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<i64>,
    /// Whether the user explicitly revoked / unpaired this device.
    #[serde(default)]
    pub revoked: bool,
    /// Last successful sync timestamp (Unix ms).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_sync_at: Option<i64>,
    /// Last known LAN `ip:port` address for automatic sync.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_addr: Option<String>,
}

impl PairedPeer {
    /// Whether this pairing is active right now (neither revoked nor expired).
    pub fn is_active(&self, now: i64) -> bool {
        !self.revoked && self.expires_at.is_none_or(|exp| now < exp)
    }
}

/// A live Kanso device discovered on the local network via UDP beacons.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredPeer {
    /// Peer device id.
    pub device_id: String,
    /// Peer display name.
    pub device_name: String,
    /// Reachable `ip:port` TCP sync address.
    pub addr: String,
    /// Last beacon timestamp (Unix ms).
    pub last_seen_at: i64,
}

/// One local book file offered by a paired LAN peer for direct transfer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShareableBook {
    /// Deterministic sync key matching [`book_sync_key`].
    pub sync_key: String,
    /// Book title for display.
    pub title: String,
    /// Original sanitized filename (basename only).
    pub filename: String,
    /// File size in bytes.
    pub size: u64,
}

#[derive(Debug, Serialize, Deserialize)]
struct BookFetchRequest {
    sync_key: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct BeaconPacket {
    kanso_sync: u32,
    device_id: String,
    device_name: String,
    tcp_port: u16,
}

#[derive(Debug, Serialize, Deserialize)]
struct PairRequest {
    device_id: String,
    device_name: String,
    pin: String,
    ttl: PairingTtl,
}

#[derive(Debug, Serialize, Deserialize)]
struct PairResponse {
    device_id: String,
    device_name: String,
    shared_secret: String,
    expires_at: Option<i64>,
}

/// Shared runtime state of a local LAN sync server.
struct NodeState {
    device_id: String,
    device_name: String,
    store: Arc<Store>,
    peers: Mutex<Vec<PairedPeer>>,
    discovered: Mutex<Vec<DiscoveredPeer>>,
    pairing_pin: Mutex<String>,
    pairing_ttl: Mutex<PairingTtl>,
    stop: AtomicBool,
}

/// Running decentralized LAN sync node (TCP sync server + optional UDP discovery).
pub struct LanSyncNode {
    state: Arc<NodeState>,
    listen_addr: SocketAddr,
    threads: Vec<JoinHandle<()>>,
}

impl LanSyncNode {
    /// Starts a LAN sync server bound to `bind_addr` (pass `"0.0.0.0:0"` for LAN
    /// or `"127.0.0.1:0"` for tests). When `enable_discovery` is true, also
    /// broadcasts and listens for UDP LAN discovery beacons.
    pub fn start(
        store: Arc<Store>,
        device_id: String,
        device_name: String,
        initial_peers: Vec<PairedPeer>,
        bind_addr: &str,
        enable_discovery: bool,
    ) -> Result<Self> {
        let listener = TcpListener::bind(bind_addr)?;
        listener.set_nonblocking(true)?;
        let listen_addr = listener.local_addr()?;

        let pin = generate_pin(&device_id);
        let state = Arc::new(NodeState {
            device_id,
            device_name,
            store,
            peers: Mutex::new(initial_peers),
            discovered: Mutex::new(Vec::new()),
            pairing_pin: Mutex::new(pin),
            pairing_ttl: Mutex::new(PairingTtl::Days30),
            stop: AtomicBool::new(false),
        });

        let mut threads = Vec::new();
        {
            let srv_state = Arc::clone(&state);
            threads.push(thread::spawn(move || accept_loop(listener, srv_state)));
        }

        if enable_discovery {
            let disc_state = Arc::clone(&state);
            let port = listen_addr.port();
            threads.push(thread::spawn(move || discovery_loop(disc_state, port)));
        }

        Ok(Self {
            state,
            listen_addr,
            threads,
        })
    }

    /// TCP address this node is listening on.
    pub fn listen_addr(&self) -> SocketAddr {
        self.listen_addr
    }

    /// Best-effort LAN `ip:port` string to display to the user.
    pub fn display_addr(&self) -> String {
        let ip = local_lan_ip().unwrap_or(self.listen_addr.ip());
        format!("{ip}:{}", self.listen_addr.port())
    }

    /// Current 6-digit pairing PIN for incoming pairing requests.
    pub fn pairing_pin(&self) -> String {
        self.state
            .pairing_pin
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    /// Rotates the 6-digit pairing PIN.
    pub fn rotate_pin(&self) -> String {
        let next = generate_pin(&format!("{}:{}", self.state.device_id, now_ms()));
        if let Ok(mut guard) = self.state.pairing_pin.lock() {
            *guard = next.clone();
        }
        next
    }

    /// Sets the default pairing TTL offered to peers.
    pub fn set_pairing_ttl(&self, ttl: PairingTtl) {
        if let Ok(mut guard) = self.state.pairing_ttl.lock() {
            *guard = ttl;
        }
    }

    /// Returns a snapshot of all paired peers (active, expired, or revoked).
    pub fn peers(&self) -> Vec<PairedPeer> {
        self.state
            .peers
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    /// Returns currently online LAN peers seen within [`DISCOVERY_TTL_MS`].
    pub fn discovered_peers(&self) -> Vec<DiscoveredPeer> {
        let now = now_ms();
        let Ok(mut guard) = self.state.discovered.lock() else {
            return Vec::new();
        };
        guard.retain(|p| now - p.last_seen_at <= DISCOVERY_TTL_MS);
        guard.clone()
    }

    /// Revokes / unpairs `peer_device_id` immediately so future sync requests
    /// from or to that peer are rejected.
    pub fn unpair(&self, peer_device_id: &str) -> Vec<PairedPeer> {
        let Ok(mut guard) = self.state.peers.lock() else {
            return Vec::new();
        };
        if let Some(peer) = guard.iter_mut().find(|p| p.device_id == peer_device_id) {
            peer.revoked = true;
        }
        guard.clone()
    }

    /// Removes a revoked/expired peer entry from the list.
    pub fn forget_peer(&self, peer_device_id: &str) -> Vec<PairedPeer> {
        let Ok(mut guard) = self.state.peers.lock() else {
            return Vec::new();
        };
        guard.retain(|p| p.device_id != peer_device_id);
        guard.clone()
    }

    /// Pairs with a remote Kanso device at `addr` (`ip:port`) using its 6-digit `pin`.
    pub fn pair_with(&self, addr: &str, pin: &str, ttl: PairingTtl) -> Result<PairedPeer> {
        let req = PairRequest {
            device_id: self.state.device_id.clone(),
            device_name: self.state.device_name.clone(),
            pin: pin.trim().to_owned(),
            ttl,
        };
        let body =
            serde_json::to_vec(&req).map_err(|e| Error::Corrupt(format!("pair serialize: {e}")))?;
        let (status, resp_body) = http_post(addr, "/pair", &[], &body)?;
        if status != 200 {
            let msg = String::from_utf8_lossy(&resp_body);
            return Err(Error::Corrupt(format!("pairing failed ({status}): {msg}")));
        }
        let resp: PairResponse = serde_json::from_slice(&resp_body)
            .map_err(|e| Error::Corrupt(format!("pair response: {e}")))?;

        let peer = PairedPeer {
            device_id: resp.device_id,
            device_name: resp.device_name,
            shared_secret: resp.shared_secret,
            paired_at: now_ms(),
            expires_at: resp.expires_at,
            revoked: false,
            last_sync_at: None,
            last_addr: Some(addr.to_owned()),
        };
        upsert_peer(&self.state.peers, peer.clone());
        Ok(peer)
    }

    /// Performs one authenticated bidirectional incremental sync with `peer_device_id`
    /// at `addr_override` (or its last known LAN address).
    pub fn sync_with_peer(
        &self,
        peer_device_id: &str,
        addr_override: Option<&str>,
    ) -> Result<SyncReport> {
        let now = now_ms();
        let peer = self
            .state
            .peers
            .lock()
            .ok()
            .and_then(|g| g.iter().find(|p| p.device_id == peer_device_id).cloned())
            .ok_or_else(|| Error::Corrupt("peer not found".to_owned()))?;
        if !peer.is_active(now) {
            return Err(Error::Corrupt("pairing is expired or revoked".to_owned()));
        }
        let addr = addr_override
            .map(ToOwned::to_owned)
            .or(peer.last_addr.clone())
            .ok_or_else(|| Error::Corrupt("peer has no known LAN address".to_owned()))?;

        let local_snapshot = export_snapshot(
            &self.state.store,
            &self.state.device_id,
            &self.state.device_name,
            None,
        )?;
        let body = serde_json::to_vec(&local_snapshot)
            .map_err(|e| Error::Corrupt(format!("sync serialize: {e}")))?;
        let ts = now_ms();
        let sig = sign_payload(&peer.shared_secret, &self.state.device_id, ts, &body);
        let headers = [
            ("X-Kanso-Device", self.state.device_id.as_str()),
            ("X-Kanso-Timestamp", &ts.to_string()),
            ("X-Kanso-Signature", sig.as_str()),
        ];

        let (status, resp_body) = http_post(&addr, "/sync", &headers, &body)?;
        if status != 200 {
            let msg = String::from_utf8_lossy(&resp_body);
            return Err(Error::Corrupt(format!("sync rejected ({status}): {msg}")));
        }
        let remote_snapshot: SyncSnapshot = serde_json::from_slice(&resp_body)
            .map_err(|e| Error::Corrupt(format!("sync response: {e}")))?;
        let report = apply_snapshot(&self.state.store, &remote_snapshot)?;

        if let Ok(mut guard) = self.state.peers.lock()
            && let Some(p) = guard.iter_mut().find(|p| p.device_id == peer_device_id)
        {
            p.last_sync_at = Some(now_ms());
            p.last_addr = Some(addr);
        }
        Ok(report)
    }

    /// Lists local book files available on a paired LAN peer.
    pub fn list_peer_books(
        &self,
        peer_device_id: &str,
        addr_override: Option<&str>,
    ) -> Result<Vec<ShareableBook>> {
        let (peer, addr) = self.resolve_active_peer(peer_device_id, addr_override)?;
        let body = b"{}";
        let ts = now_ms();
        let sig = sign_payload(&peer.shared_secret, &self.state.device_id, ts, body);
        let ts_s = ts.to_string();
        let headers = [
            ("X-Kanso-Device", self.state.device_id.as_str()),
            ("X-Kanso-Timestamp", ts_s.as_str()),
            ("X-Kanso-Signature", sig.as_str()),
        ];
        let (status, resp_body) = http_post(&addr, "/books", &headers, body)?;
        if status != 200 {
            let msg = String::from_utf8_lossy(&resp_body);
            return Err(Error::Corrupt(format!(
                "book list rejected ({status}): {msg}"
            )));
        }
        serde_json::from_slice(&resp_body)
            .map_err(|e| Error::Corrupt(format!("book list response: {e}")))
    }

    /// Pulls any local books present on `peer_device_id` that are missing from
    /// this device's library, saving them into `target_dir` and returning their
    /// local paths for import.
    pub fn pull_missing_books(
        &self,
        peer_device_id: &str,
        addr_override: Option<&str>,
        target_dir: &Path,
    ) -> Result<Vec<PathBuf>> {
        let (peer, addr) = self.resolve_active_peer(peer_device_id, addr_override)?;
        let remote_books = self.list_peer_books(peer_device_id, Some(&addr))?;
        let local_lib = self.state.store.load()?;
        let local_keys: HashSet<String> = local_lib.books().map(book_sync_key).collect();

        std::fs::create_dir_all(target_dir)?;
        let mut downloaded = Vec::new();
        for remote in remote_books {
            if local_keys.contains(&remote.sync_key) || remote.size > MAX_BOOK_BYTES {
                continue;
            }
            let req = BookFetchRequest {
                sync_key: remote.sync_key.clone(),
            };
            let body = serde_json::to_vec(&req)
                .map_err(|e| Error::Corrupt(format!("book req serialize: {e}")))?;
            let ts = now_ms();
            let sig = sign_payload(&peer.shared_secret, &self.state.device_id, ts, &body);
            let ts_s = ts.to_string();
            let headers = [
                ("X-Kanso-Device", self.state.device_id.as_str()),
                ("X-Kanso-Timestamp", ts_s.as_str()),
                ("X-Kanso-Signature", sig.as_str()),
            ];
            let (status, bytes) = http_post(&addr, "/book", &headers, &body)?;
            if status != 200 || bytes.is_empty() {
                continue;
            }
            let safe_name = Path::new(&remote.filename)
                .file_name()
                .and_then(|n| n.to_str())
                .filter(|n| !n.is_empty() && !n.contains(".."))
                .unwrap_or("book.epub");
            let dest = target_dir.join(safe_name);
            std::fs::write(&dest, &bytes)?;
            downloaded.push(dest);
        }
        Ok(downloaded)
    }

    fn resolve_active_peer(
        &self,
        peer_device_id: &str,
        addr_override: Option<&str>,
    ) -> Result<(PairedPeer, String)> {
        let now = now_ms();
        let peer = self
            .state
            .peers
            .lock()
            .ok()
            .and_then(|g| g.iter().find(|p| p.device_id == peer_device_id).cloned())
            .ok_or_else(|| Error::Corrupt("peer not found".to_owned()))?;
        if !peer.is_active(now) {
            return Err(Error::Corrupt("pairing is expired or revoked".to_owned()));
        }
        let addr = addr_override
            .map(ToOwned::to_owned)
            .or(peer.last_addr.clone())
            .ok_or_else(|| Error::Corrupt("peer has no known LAN address".to_owned()))?;
        Ok((peer, addr))
    }

    /// Automatically syncs with every currently online, active (non-expired,
    /// non-revoked) paired peer on the LAN.
    pub fn auto_sync_online_peers(&self) -> SyncReport {
        let now = now_ms();
        let discovered = self.discovered_peers();
        let peers = self.peers();
        let mut total = SyncReport::default();
        for peer in peers {
            if !peer.is_active(now) {
                continue;
            }
            let addr = discovered
                .iter()
                .find(|d| d.device_id == peer.device_id)
                .map(|d| d.addr.as_str())
                .or(peer.last_addr.as_deref());
            if let Some(addr) = addr
                && let Ok(report) = self.sync_with_peer(&peer.device_id, Some(addr))
            {
                total.merge(report);
            }
        }
        total
    }
}

impl Drop for LanSyncNode {
    fn drop(&mut self) {
        self.state.stop.store(true, Ordering::SeqCst);
        for handle in self.threads.drain(..) {
            let _ = handle.join();
        }
    }
}

fn upsert_peer(peers: &Mutex<Vec<PairedPeer>>, peer: PairedPeer) {
    if let Ok(mut guard) = peers.lock() {
        if let Some(existing) = guard.iter_mut().find(|p| p.device_id == peer.device_id) {
            *existing = peer;
        } else {
            guard.push(peer);
        }
    }
}

fn accept_loop(listener: TcpListener, state: Arc<NodeState>) {
    while !state.stop.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((stream, remote_addr)) => {
                let conn_state = Arc::clone(&state);
                let _ = handle_connection(stream, remote_addr, &conn_state);
            }
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(30));
            }
            Err(_) => {
                thread::sleep(Duration::from_millis(100));
            }
        }
    }
}

fn discovery_loop(state: Arc<NodeState>, tcp_port: u16) {
    let socket =
        UdpSocket::bind(("0.0.0.0", DISCOVERY_PORT)).or_else(|_| UdpSocket::bind("0.0.0.0:0"));
    let Ok(socket) = socket else {
        return;
    };
    let _ = socket.set_broadcast(true);
    let _ = socket.set_read_timeout(Some(Duration::from_millis(250)));

    let beacon = BeaconPacket {
        kanso_sync: 1,
        device_id: state.device_id.clone(),
        device_name: state.device_name.clone(),
        tcp_port,
    };
    let beacon_bytes = serde_json::to_vec(&beacon).unwrap_or_default();
    let broadcast_target = SocketAddr::from(([255, 255, 255, 255], DISCOVERY_PORT));
    let mut last_broadcast = 0i64;
    let mut buf = [0u8; 1024];

    while !state.stop.load(Ordering::SeqCst) {
        let now = now_ms();
        if now - last_broadcast >= 4000 {
            let _ = socket.send_to(&beacon_bytes, broadcast_target);
            last_broadcast = now;
        }
        if let Ok((len, src)) = socket.recv_from(&mut buf)
            && let Ok(pkt) = serde_json::from_slice::<BeaconPacket>(&buf[..len])
            && pkt.kanso_sync == 1
            && pkt.device_id != state.device_id
        {
            let addr = format!("{}:{}", src.ip(), pkt.tcp_port);
            if let Ok(mut guard) = state.discovered.lock() {
                if let Some(existing) = guard.iter_mut().find(|d| d.device_id == pkt.device_id) {
                    existing.device_name = pkt.device_name.clone();
                    existing.addr = addr.clone();
                    existing.last_seen_at = now;
                } else {
                    guard.push(DiscoveredPeer {
                        device_id: pkt.device_id.clone(),
                        device_name: pkt.device_name.clone(),
                        addr: addr.clone(),
                        last_seen_at: now,
                    });
                }
            }
            if let Ok(mut peers) = state.peers.lock()
                && let Some(p) = peers.iter_mut().find(|p| p.device_id == pkt.device_id)
            {
                p.last_addr = Some(addr);
            }
        }
    }
}

fn handle_connection(
    mut stream: TcpStream,
    remote_addr: SocketAddr,
    state: &NodeState,
) -> std::io::Result<()> {
    // Accepted streams inherit non-blocking mode from the listener on macOS/BSD.
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;

    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line)? == 0 {
        return Ok(());
    }
    let parts: Vec<&str> = request_line.split_whitespace().collect();
    if parts.len() < 2 {
        return write_http(&mut stream, 400, b"bad request");
    }
    let (method, path) = (parts[0], parts[1]);

    let mut content_len = 0usize;
    let mut header_device = String::new();
    let mut header_ts = 0i64;
    let mut header_sig = String::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line)?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim();
            match key.as_str() {
                "content-length" => content_len = val.parse().unwrap_or(0),
                "x-kanso-device" => header_device = val.to_owned(),
                "x-kanso-timestamp" => header_ts = val.parse().unwrap_or(0),
                "x-kanso-signature" => header_sig = val.to_owned(),
                _ => {}
            }
        }
    }
    if content_len > MAX_BODY_BYTES {
        return write_http(&mut stream, 413, b"payload too large");
    }
    let mut body = vec![0u8; content_len];
    reader.read_exact(&mut body)?;

    match (method, path) {
        ("POST", "/pair") => handle_pair(&mut stream, remote_addr, state, &body),
        ("POST", "/sync") => handle_sync(
            &mut stream,
            state,
            &header_device,
            header_ts,
            &header_sig,
            &body,
        ),
        ("POST", "/books") => handle_books_list(
            &mut stream,
            state,
            &header_device,
            header_ts,
            &header_sig,
            &body,
        ),
        ("POST", "/book") => handle_book_fetch(
            &mut stream,
            state,
            &header_device,
            header_ts,
            &header_sig,
            &body,
        ),
        _ => write_http(&mut stream, 404, b"not found"),
    }
}

fn handle_pair(
    stream: &mut TcpStream,
    remote_addr: SocketAddr,
    state: &NodeState,
    body: &[u8],
) -> std::io::Result<()> {
    let Ok(req) = serde_json::from_slice::<PairRequest>(body) else {
        return write_http(stream, 400, b"invalid pair request");
    };
    let expected_pin = state
        .pairing_pin
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();
    if expected_pin.is_empty() || !ct_eq(expected_pin.as_bytes(), req.pin.trim().as_bytes()) {
        return write_http(stream, 403, b"invalid pairing PIN");
    }
    let now = now_ms();
    let shared_secret = generate_secret(&format!("{}:{}:{now}", state.device_id, req.device_id));
    let expires_at = req.ttl.expires_at(now);

    let peer = PairedPeer {
        device_id: req.device_id,
        device_name: req.device_name,
        shared_secret: shared_secret.clone(),
        paired_at: now,
        expires_at,
        revoked: false,
        last_sync_at: None,
        last_addr: Some(remote_addr.to_string()),
    };
    upsert_peer(&state.peers, peer);

    // Rotate PIN after successful pairing so one PIN cannot be reused.
    if let Ok(mut guard) = state.pairing_pin.lock() {
        *guard = generate_pin(&format!("{}:{now}", state.device_id));
    }

    let resp = PairResponse {
        device_id: state.device_id.clone(),
        device_name: state.device_name.clone(),
        shared_secret,
        expires_at,
    };
    let payload = serde_json::to_vec(&resp).unwrap_or_default();
    write_http(stream, 200, &payload)
}

fn handle_sync(
    stream: &mut TcpStream,
    state: &NodeState,
    device_id: &str,
    timestamp_ms: i64,
    signature: &str,
    body: &[u8],
) -> std::io::Result<()> {
    let now = now_ms();
    let peer = state
        .peers
        .lock()
        .ok()
        .and_then(|g| g.iter().find(|p| p.device_id == device_id).cloned());
    let Some(peer) = peer else {
        return write_http(stream, 403, b"unknown peer");
    };
    if !peer.is_active(now) {
        return write_http(stream, 403, b"pairing expired or revoked");
    }
    if !verify_payload(
        &peer.shared_secret,
        device_id,
        timestamp_ms,
        now,
        body,
        signature,
    ) {
        return write_http(stream, 403, b"invalid signature");
    }

    let Ok(remote_snapshot) = serde_json::from_slice::<SyncSnapshot>(body) else {
        return write_http(stream, 400, b"invalid snapshot");
    };
    if let Err(error) = apply_snapshot(&state.store, &remote_snapshot) {
        return write_http(stream, 500, error.to_string().as_bytes());
    }

    if let Ok(mut guard) = state.peers.lock()
        && let Some(p) = guard.iter_mut().find(|p| p.device_id == device_id)
    {
        p.last_sync_at = Some(now_ms());
    }

    let local_snapshot =
        match export_snapshot(&state.store, &state.device_id, &state.device_name, None) {
            Ok(s) => s,
            Err(error) => return write_http(stream, 500, error.to_string().as_bytes()),
        };
    let payload = serde_json::to_vec(&local_snapshot).unwrap_or_default();
    write_http(stream, 200, &payload)
}

fn verify_peer_request(
    state: &NodeState,
    device_id: &str,
    timestamp_ms: i64,
    signature: &str,
    body: &[u8],
) -> std::result::Result<(), (u16, &'static [u8])> {
    let now = now_ms();
    let peer = state
        .peers
        .lock()
        .ok()
        .and_then(|g| g.iter().find(|p| p.device_id == device_id).cloned())
        .ok_or((403, b"unknown peer".as_slice()))?;
    if !peer.is_active(now) {
        return Err((403, b"pairing expired or revoked"));
    }
    if !verify_payload(
        &peer.shared_secret,
        device_id,
        timestamp_ms,
        now,
        body,
        signature,
    ) {
        return Err((403, b"invalid signature"));
    }
    Ok(())
}

fn handle_books_list(
    stream: &mut TcpStream,
    state: &NodeState,
    device_id: &str,
    timestamp_ms: i64,
    signature: &str,
    body: &[u8],
) -> std::io::Result<()> {
    if let Err((code, msg)) = verify_peer_request(state, device_id, timestamp_ms, signature, body) {
        return write_http(stream, code, msg);
    }
    let Ok(lib) = state.store.load() else {
        return write_http(stream, 500, b"library load failed");
    };
    let mut list = Vec::new();
    for book in lib.books() {
        if let BookSource::Local { path } = &book.source
            && let Ok(meta) = std::fs::metadata(path)
            && meta.is_file()
            && meta.len() <= MAX_BOOK_BYTES
            && let Some(filename) = path.file_name().and_then(|n| n.to_str())
        {
            list.push(ShareableBook {
                sync_key: book_sync_key(book),
                title: book.title.clone(),
                filename: filename.to_owned(),
                size: meta.len(),
            });
        }
    }
    let payload = serde_json::to_vec(&list).unwrap_or_default();
    write_http(stream, 200, &payload)
}

fn handle_book_fetch(
    stream: &mut TcpStream,
    state: &NodeState,
    device_id: &str,
    timestamp_ms: i64,
    signature: &str,
    body: &[u8],
) -> std::io::Result<()> {
    if let Err((code, msg)) = verify_peer_request(state, device_id, timestamp_ms, signature, body) {
        return write_http(stream, code, msg);
    }
    let Ok(req) = serde_json::from_slice::<BookFetchRequest>(body) else {
        return write_http(stream, 400, b"invalid book request");
    };
    let Ok(lib) = state.store.load() else {
        return write_http(stream, 500, b"library load failed");
    };
    let found = lib.books().find_map(|book| {
        if book_sync_key(book) == req.sync_key
            && let BookSource::Local { path } = &book.source
        {
            Some(path.clone())
        } else {
            None
        }
    });
    let Some(path) = found else {
        return write_http(stream, 404, b"book not found");
    };
    let Ok(meta) = std::fs::metadata(&path) else {
        return write_http(stream, 404, b"book file missing");
    };
    if meta.len() > MAX_BOOK_BYTES {
        return write_http(stream, 413, b"book too large");
    }
    match std::fs::read(&path) {
        Ok(bytes) => write_http(stream, 200, &bytes),
        Err(_) => write_http(stream, 500, b"read failed"),
    }
}

fn write_http(stream: &mut TcpStream, status: u16, body: &[u8]) -> std::io::Result<()> {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        413 => "Payload Too Large",
        _ => "Internal Server Error",
    };
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}

fn http_post(
    addr: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &[u8],
) -> Result<(u16, Vec<u8>)> {
    let mut stream = TcpStream::connect(addr)?;
    stream.set_read_timeout(Some(Duration::from_secs(6)))?;
    stream.set_write_timeout(Some(Duration::from_secs(6)))?;

    let mut req = format!(
        "POST {path} HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    stream.write_all(req.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()?;

    let mut reader = BufReader::new(stream);
    let mut status_line = String::new();
    reader.read_line(&mut status_line)?;
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(500);

    let mut content_len = None;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line)?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':')
            && k.trim().eq_ignore_ascii_case("content-length")
        {
            content_len = v.trim().parse::<usize>().ok();
        }
    }

    let mut resp_body = Vec::new();
    if let Some(len) = content_len {
        let capped = len.min(MAX_BOOK_BYTES as usize);
        resp_body.resize(capped, 0);
        reader.read_exact(&mut resp_body)?;
    } else {
        reader.read_to_end(&mut resp_body)?;
    }
    Ok((status, resp_body))
}

fn local_lan_ip() -> Option<IpAddr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("8.8.8.8:80").ok()?;
    Some(socket.local_addr().ok()?.ip())
}
