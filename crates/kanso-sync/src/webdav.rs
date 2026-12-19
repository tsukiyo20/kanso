//! WebDAV snapshot URL/auth helpers and Komga reading-progress write-back builders.

use kanso_core::{Error, Result};

/// Builds the full WebDAV URL for Kanso's merged sync snapshot file.
pub fn webdav_snapshot_url(base_url: &str, filename: &str) -> Result<String> {
    let base = validate_http_url(base_url)?;
    let name = filename.trim().trim_start_matches('/');
    if name.is_empty() || name.contains("..") {
        return Err(Error::Corrupt("invalid WebDAV filename".into()));
    }
    if base.ends_with(".json") {
        Ok(base.to_owned())
    } else {
        Ok(format!("{base}/{name}"))
    }
}

/// Builds an HTTP `Authorization: Basic ...` header value if username or password is non-empty.
pub fn basic_auth_header(username: &str, password: &str) -> Option<String> {
    let user = username.trim();
    if user.is_empty() && password.is_empty() {
        return None;
    }
    let raw = format!("{user}:{password}");
    Some(format!("Basic {}", encode_base64(raw.as_bytes())))
}

/// Builds the URL and JSON payload for a Komga `PATCH /api/v1/books/{id}/read-progress` call.
pub fn komga_progress_request(
    base_url: &str,
    komga_book_id: &str,
    page_one_based: usize,
    completed: bool,
) -> Result<(String, String)> {
    let base = validate_http_url(base_url)?;
    let book_id = komga_book_id.trim();
    if book_id.is_empty() || book_id.contains(['/', '?', '#', ' ']) {
        return Err(Error::Corrupt("invalid Komga book id".into()));
    }
    let url = format!("{base}/api/v1/books/{book_id}/read-progress");
    let body = serde_json::json!({
        "page": page_one_based.max(1),
        "completed": completed,
    })
    .to_string();
    Ok((url, body))
}

fn validate_http_url(raw: &str) -> Result<&str> {
    let trimmed = raw.trim().trim_end_matches('/');
    if !(trimmed.starts_with("https://") || trimmed.starts_with("http://")) {
        return Err(Error::Corrupt(
            "expected an http:// or https:// server URL".into(),
        ));
    }
    Ok(trimmed)
}

fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = if chunk.len() > 1 {
            u32::from(chunk[1])
        } else {
            0
        };
        let b2 = if chunk.len() > 2 {
            u32::from(chunk[2])
        } else {
            0
        };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_webdav_and_komga_requests() {
        assert_eq!(
            webdav_snapshot_url("https://dav.example.com/kanso/", "kanso-snapshot.json").unwrap(),
            "https://dav.example.com/kanso/kanso-snapshot.json"
        );
        assert_eq!(
            basic_auth_header("alice", "secret").as_deref(),
            Some("Basic YWxpY2U6c2VjcmV0")
        );
        let (url, body) =
            komga_progress_request("http://192.168.1.5:25600/", "0B8K2", 14, false).unwrap();
        assert_eq!(
            url,
            "http://192.168.1.5:25600/api/v1/books/0B8K2/read-progress"
        );
        assert!(body.contains("\"page\":14"));
        assert!(body.contains("\"completed\":false"));
    }
}
