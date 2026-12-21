//! GitHub Releases dual-channel update helpers.
//!
//! - **Stable** releases use NSH's built-in updater (`nsh/updater` ->
//!   `releases/latest/download/latest.json`, which GitHub automatically scopes
//!   to non-prerelease stable tags).
//! - **Beta / Prerelease** channel queries GitHub's Releases API for the newest
//!   prerelease (or newer stable release) and compares semver cleanly.

use nsh_core::prelude::*;
use serde_json::Value;

const GITHUB_RELEASES_API: &str =
    "https://api.github.com/repos/tsukiyo20/kanso/releases?per_page=10";

/// Metadata for a newer GitHub prerelease (or release) discovered on the Beta channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BetaRelease {
    /// Git tag name (e.g. `v0.2.1-beta.1`).
    pub tag: String,
    /// Normalized version without leading `v`.
    pub version: String,
    /// Release title on GitHub.
    pub name: String,
    /// Release notes body.
    pub notes: String,
    /// Public GitHub Release page URL.
    pub html_url: String,
    /// Direct download URL for the current platform's installer asset, if present.
    pub asset_url: Option<String>,
    /// Filename of the matched installer asset, if present.
    pub asset_name: Option<String>,
    /// Whether GitHub flagged this release as a prerelease.
    pub prerelease: bool,
}

/// Fetches the newest Beta/Prerelease (or newer release) from GitHub Releases.
pub async fn fetch_beta_release(current_version: &str) -> Result<Option<BetaRelease>, String> {
    let req = HttpRequest::get(GITHUB_RELEASES_API)
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", "Kanso");
    let resp = fetch(req).await?;
    if !resp.ok() {
        return Err(format!("GitHub API HTTP {}", resp.status()));
    }
    let body = String::from_utf8_lossy(&resp.body);
    Ok(parse_latest_beta_release(&body, current_version))
}

/// Parses a GitHub Releases JSON array and returns the newest non-draft
/// prerelease (or newer formal release) whose semver is greater than `current_version`.
pub fn parse_latest_beta_release(json: &str, current_version: &str) -> Option<BetaRelease> {
    let val: Value = serde_json::from_str(json).ok()?;
    let list = val.as_array()?;

    let mut best: Option<BetaRelease> = None;
    for item in list {
        if item.get("draft").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let Some(tag) = item.get("tag_name").and_then(Value::as_str) else {
            continue;
        };
        let Some(html_url) = item.get("html_url").and_then(Value::as_str) else {
            continue;
        };
        if !(html_url.starts_with("https://github.com/")
            || html_url.starts_with("https://api.github.com/"))
        {
            continue;
        }
        let version = normalize_version(tag);
        if !is_newer_version(version, current_version) {
            continue;
        }
        let prerelease = item
            .get("prerelease")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let name = item
            .get("name")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(tag)
            .to_owned();
        let notes = item
            .get("body")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let (asset_name, asset_url) = pick_platform_asset(item.get("assets"));
        let candidate = BetaRelease {
            tag: tag.to_owned(),
            version: version.to_owned(),
            name,
            notes,
            html_url: html_url.to_owned(),
            asset_url,
            asset_name,
            prerelease,
        };
        if best
            .as_ref()
            .is_none_or(|prev| is_newer_version(&candidate.version, &prev.version))
        {
            best = Some(candidate);
        }
    }
    best
}

/// Returns `true` if `candidate` is strictly newer than `current` under SemVer
/// ordering (tolerating a leading `v` and prerelease tags like `-beta.1`, `-rc.2`).
pub fn is_newer_version(candidate: &str, current: &str) -> bool {
    let (Some(a), Some(b)) = (parse_semver(candidate), parse_semver(current)) else {
        return false;
    };
    if a.0 != b.0 {
        return a.0 > b.0;
    }
    match (a.1, b.1) {
        (None, None) => false,
        // Stable release is newer than a prerelease of the same major.minor.patch.
        (None, Some(_)) => true,
        (Some(_), None) => false,
        (Some(pa), Some(pb)) => compare_prerelease(&pa, &pb) == std::cmp::Ordering::Greater,
    }
}

fn normalize_version(raw: &str) -> &str {
    raw.trim().trim_start_matches(['v', 'V'])
}

fn pick_platform_asset(assets: Option<&Value>) -> (Option<String>, Option<String>) {
    let Some(list) = assets.and_then(Value::as_array) else {
        return (None, None);
    };
    let preferred: &[&str] = if cfg!(target_os = "windows") {
        &[".msi", "windows-x86_64.zip", ".zip"]
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        &[
            "macos-aarch64.dmg",
            "arm64.dmg",
            ".dmg",
            "macos-aarch64.tar.gz",
        ]
    } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        &[
            "macos-x86_64.dmg",
            "x86_64.dmg",
            ".dmg",
            "macos-x86_64.tar.gz",
        ]
    } else {
        &[".deb", ".AppImage", ".rpm", "linux-x86_64.tar.gz"]
    };
    for suffix in preferred {
        for asset in list {
            let Some(name) = asset.get("name").and_then(Value::as_str) else {
                continue;
            };
            let Some(url) = asset
                .get("browser_download_url")
                .and_then(Value::as_str)
                .filter(|u| u.starts_with("https://github.com/"))
            else {
                continue;
            };
            if name.ends_with(suffix) {
                return (Some(name.to_owned()), Some(url.to_owned()));
            }
        }
    }
    (None, None)
}

fn parse_semver(raw: &str) -> Option<((u64, u64, u64), Option<String>)> {
    let s = normalize_version(raw);
    let (core, pre) = match s.split_once('-') {
        Some((c, p)) => (c, Some(p.split('+').next().unwrap_or(p).to_owned())),
        None => (s.split('+').next().unwrap_or(s), None),
    };
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some(((major, minor, patch), pre))
}

fn compare_prerelease(a: &str, b: &str) -> std::cmp::Ordering {
    let pa: Vec<&str> = a.split('.').collect();
    let pb: Vec<&str> = b.split('.').collect();
    for (x, y) in pa.iter().zip(pb.iter()) {
        let ord = match (x.parse::<u64>(), y.parse::<u64>()) {
            (Ok(nx), Ok(ny)) => nx.cmp(&ny),
            (Ok(_), Err(_)) => std::cmp::Ordering::Less,
            (Err(_), Ok(_)) => std::cmp::Ordering::Greater,
            (Err(_), Err(_)) => x.cmp(y),
        };
        if ord != std::cmp::Ordering::Equal {
            return ord;
        }
    }
    pa.len().cmp(&pb.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_stable_and_prerelease_semver_correctly() {
        assert!(is_newer_version("v0.2.1-beta.1", "0.2.0"));
        assert!(is_newer_version("0.2.1-beta.2", "0.2.1-beta.1"));
        assert!(is_newer_version("0.2.1-beta.10", "0.2.1-beta.2"));
        assert!(is_newer_version("0.2.1", "0.2.1-beta.10"));
        assert!(!is_newer_version("0.2.0-beta.9", "0.2.0"));
        assert!(!is_newer_version("v0.2.0", "0.2.0"));
    }

    #[test]
    fn parses_newest_non_draft_beta_release() {
        let payload = r#"[
            {"tag_name":"v0.3.0-alpha.1","name":"Draft","draft":true,"prerelease":true,"html_url":"https://github.com/tsukiyo20/kanso/releases/tag/v0.3.0-alpha.1","body":"draft"},
            {"tag_name":"v0.2.1-beta.1","name":"Kanso 0.2.1 Beta 1","draft":false,"prerelease":true,"html_url":"https://github.com/tsukiyo20/kanso/releases/tag/v0.2.1-beta.1","body":"Beta fixes"},
            {"tag_name":"v0.2.0","name":"Kanso 0.2.0","draft":false,"prerelease":false,"html_url":"https://github.com/tsukiyo20/kanso/releases/tag/v0.2.0","body":"Stable"}
        ]"#;
        let found = parse_latest_beta_release(payload, "0.2.0").unwrap();
        assert_eq!(found.tag, "v0.2.1-beta.1");
        assert!(found.prerelease);
        assert_eq!(found.notes, "Beta fixes");

        assert!(parse_latest_beta_release(payload, "0.2.1").is_none());
    }
}
