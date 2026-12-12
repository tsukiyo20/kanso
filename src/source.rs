//! Network transport for Kanso's neutral online source protocols.
//!
//! [`kanso_sources`] parses OPDS 1.2/2.0 catalogs and Kanso Source Protocol v1
//! payloads without a network stack; this module connects those pure parsers to
//! NSH's `fetch` runtime.

use std::fmt;
use std::time::Duration;

use kanso_formats::CoverImage;
use kanso_sources::{
    FeedPage, RemoteBookDetail, RemoteChapterContent, SourceAuth, SourceConfig, SourceKind,
    expand_search_template, kanso_v1, parse_auth_challenge, parse_opds, parse_opensearch_template,
    sanitize_http_url,
};
use nsh_core::prelude::*;

/// The user agent every request carries.
pub const USER_AGENT: &str = concat!(
    "Kanso/",
    env!("CARGO_PKG_VERSION"),
    " (+https://github.com/tsukiyo20/kanso)"
);

/// An image as a remote server served it, still encoded.
#[derive(Debug, Clone)]
pub struct FetchedImage {
    /// The encoded image bytes.
    pub bytes: Vec<u8>,
    /// Its media type, e.g. `image/jpeg`.
    pub media_type: String,
}

/// Error returned when a source request fails, optionally carrying a browser
/// `login_url` when the server requests interactive sign-in / verification.
#[derive(Debug, Clone)]
pub struct FetchError {
    /// Human-readable error message for display.
    pub message: String,
    /// Optional safe `http://` or `https://` browser URL for manual login/CAPTCHA.
    pub login_url: Option<String>,
}

impl FetchError {
    fn plain(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            login_url: None,
        }
    }

    fn with_fallback_login(mut self, fallback: Option<String>) -> Self {
        if self.login_url.is_none() {
            self.login_url = fallback;
        }
        self
    }
}

impl fmt::Display for FetchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

/// Metadata detected while probing a custom OPDS or Kanso Source v1 URL.
#[derive(Debug, Clone)]
pub struct ProbedSource {
    /// Protocol spoken by the server.
    pub kind: SourceKind,
    /// Suggested display name.
    pub name: String,
    /// Optional short subtitle.
    pub subtitle: Option<String>,
    /// Optional search template advertised by `manifest.json`.
    pub search_template: Option<String>,
    /// Optional browser login/setup URL advertised by `manifest.json`.
    pub login_url: Option<String>,
}

/// Fetches a catalog page (root or child navigation feed) from `source`.
pub async fn fetch_feed(
    source: &SourceConfig,
    page_url: Option<&str>,
) -> Result<FeedPage, FetchError> {
    let auth = source.auth_header();
    let auth_ref = auth.as_ref().map(|(k, v)| (k.as_str(), v.as_str()));
    let fallback_login = source.safe_login_url();
    match source.kind {
        SourceKind::Opds => {
            let url = page_url.unwrap_or(&source.url);
            let response = fetch_response(url, auth_ref)
                .await
                .map_err(|err| err.with_fallback_login(fallback_login))?;
            let mut feed = parse_opds(&response.body, url).map_err(|error| {
                FetchError::plain(t!("source.parse_failed", url = url, error = error).to_string())
            })?;
            if feed.search_template.is_none()
                && let Some(desc_url) = feed.opensearch_url.clone()
                && let Ok(desc_resp) = fetch_response(&desc_url, auth_ref).await
            {
                feed.search_template = parse_opensearch_template(&desc_resp.body, &desc_url);
            }
            if feed.search_template.is_none() {
                feed.search_template = source.search_template.clone();
            }
            Ok(feed)
        }
        SourceKind::KansoV1 => {
            let default_url = kanso_v1::browse_url(&source.url);
            let url = page_url.unwrap_or(&default_url);
            let response = fetch_response(url, auth_ref)
                .await
                .map_err(|err| err.with_fallback_login(fallback_login))?;
            kanso_v1::parse_feed(&response.body, &source.url).map_err(|error| {
                FetchError::plain(t!("source.parse_failed", url = url, error = error).to_string())
            })
        }
    }
}

/// Searches `source` using its advertised search template and `query`.
pub async fn search_source(
    source: &SourceConfig,
    template: &str,
    query: &str,
) -> Result<FeedPage, FetchError> {
    let auth = source.auth_header();
    let auth_ref = auth.as_ref().map(|(k, v)| (k.as_str(), v.as_str()));
    let fallback_login = source.safe_login_url();
    let url = expand_search_template(template, query);
    let response = fetch_response(&url, auth_ref)
        .await
        .map_err(|err| err.with_fallback_login(fallback_login))?;
    match source.kind {
        SourceKind::Opds => parse_opds(&response.body, &url).map_err(|error| {
            FetchError::plain(t!("source.parse_failed", url = url, error = error).to_string())
        }),
        SourceKind::KansoV1 => kanso_v1::parse_feed(&response.body, &source.url).map_err(|error| {
            FetchError::plain(t!("source.parse_failed", url = url, error = error).to_string())
        }),
    }
}

/// Auto-detects whether `url` speaks Kanso Source Protocol v1 or OPDS 1.2/2.0.
pub async fn probe_source(url: &str, auth: &SourceAuth) -> Result<ProbedSource, FetchError> {
    let trimmed = url.trim();
    let auth_pair = auth.header_pair();
    let auth_ref = auth_pair.as_ref().map(|(k, v)| (k.as_str(), v.as_str()));
    // 1. Try Kanso Source Protocol v1 manifest when URL does not end in `.xml`/`.opds`.
    let looks_like_manifest_host = !trimmed.ends_with(".xml") && !trimmed.ends_with(".opds");
    if looks_like_manifest_host {
        let manifest_url = kanso_v1::manifest_url(trimmed);
        if let Ok(resp) = fetch_once(&manifest_url, auth_ref).await {
            if resp.ok()
                && let Ok(manifest) = kanso_v1::parse_manifest(&resp.body)
                && manifest.version == 1
            {
                let login_url = manifest
                    .login_url
                    .as_deref()
                    .and_then(|raw| sanitize_http_url(trimmed, raw));
                let search_template = manifest
                    .search_template
                    .as_deref()
                    .map(|raw| kanso_sources::url::resolve(trimmed, raw));
                return Ok(ProbedSource {
                    kind: SourceKind::KansoV1,
                    name: manifest.name,
                    subtitle: manifest.description,
                    search_template,
                    login_url,
                });
            }
            if matches!(resp.status(), 401 | 403)
                && let Some(challenge) = parse_auth_challenge(&resp.body, &manifest_url)
            {
                return Err(format_http_error(
                    &manifest_url,
                    resp.status(),
                    Some(challenge),
                ));
            }
        }
    }
    // 2. Otherwise probe as OPDS 1.2 (Atom/XML) or OPDS 2.0 (JSON).
    let resp = fetch_response(trimmed, auth_ref).await?;
    let feed = parse_opds(&resp.body, trimmed).map_err(|error| {
        FetchError::plain(t!("source.parse_failed", url = trimmed, error = error).to_string())
    })?;
    let name = if feed.title.trim().is_empty() {
        trimmed.to_owned()
    } else {
        feed.title
    };
    Ok(ProbedSource {
        kind: SourceKind::Opds,
        name,
        subtitle: Some("OPDS".to_owned()),
        search_template: feed.search_template,
        login_url: None,
    })
}

/// Downloads a book archive (`.epub`, `.cbz`, `.txt`) from an OPDS acquisition link.
pub async fn download_file(url: &str, auth: Option<(&str, &str)>) -> Result<Vec<u8>, String> {
    let response = fetch_response(url, auth).await.map_err(|err| err.message)?;
    if response.body.is_empty() {
        return Err(t!("source.empty_page", url = url).to_string());
    }
    Ok(response.body)
}

/// Fetches book metadata and chapter list from a Kanso Source Protocol v1 server.
pub async fn remote_book(
    base_url: &str,
    remote_id: &str,
    book_url: Option<&str>,
    auth: Option<(&str, &str)>,
) -> Result<RemoteBookDetail, String> {
    let default_url = kanso_v1::book_detail_url(base_url, remote_id);
    let url = book_url.unwrap_or(&default_url);
    let response = fetch_response(url, auth).await.map_err(|err| err.message)?;
    let detail = kanso_v1::parse_book_detail(&response.body, base_url)
        .map_err(|error| t!("source.parse_failed", url = url, error = error).to_string())?;
    if detail.chapters.is_empty() {
        return Err(t!("source.no_chapters", url = url).to_string());
    }
    Ok(detail)
}

/// Fetches one chapter's text or images from a Kanso Source Protocol v1 server.
pub async fn remote_chapter(
    base_url: &str,
    chapter_url: &str,
    auth: Option<(&str, &str)>,
) -> Result<RemoteChapterContent, String> {
    let url = kanso_v1::chapter_fetch_url(base_url, chapter_url);
    let response = fetch_response(&url, auth)
        .await
        .map_err(|err| err.message)?;
    kanso_v1::parse_chapter_content(&response.body, base_url)
        .map_err(|error| t!("source.parse_failed", url = url, error = error).to_string())
}

/// Fetches a cover image, still encoded as the server served it.
pub async fn cover(url: &str, auth: Option<(&str, &str)>) -> Result<CoverImage, String> {
    let image = image_with_auth(url, auth).await?;
    Ok(CoverImage {
        bytes: image.bytes,
        media_type: image.media_type,
    })
}

/// Fetches an illustration or cover image, still encoded.
pub async fn image(url: &str) -> Result<FetchedImage, String> {
    image_with_auth(url, None).await
}

/// Fetches an illustration or cover image with optional source auth headers.
pub async fn image_with_auth(
    url: &str,
    auth: Option<(&str, &str)>,
) -> Result<FetchedImage, String> {
    let response = fetch_response(url, auth).await.map_err(|err| err.message)?;
    if response.body.is_empty() {
        return Err(t!("source.empty_image", url = url).to_string());
    }
    let media_type = response
        .header("content-type")
        .and_then(|value| value.split(';').next())
        .map(str::trim)
        .filter(|value| value.starts_with("image/"))
        .map(str::to_owned)
        .or_else(|| sniff_image(&response.body).map(str::to_owned))
        .ok_or_else(|| t!("source.not_image", url = url).to_string())?;
    Ok(FetchedImage {
        bytes: response.body,
        media_type,
    })
}

/// The media type of an image's first bytes, for a server that does not say.
fn sniff_image(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0xFF, 0xD8, 0xFF, ..] => Some("image/jpeg"),
        [0x89, b'P', b'N', b'G', ..] => Some("image/png"),
        [b'G', b'I', b'F', b'8', ..] => Some("image/gif"),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => Some("image/webp"),
        [b'B', b'M', ..] => Some("image/bmp"),
        _ => None,
    }
}

async fn fetch_once(url: &str, auth: Option<(&str, &str)>) -> Result<HttpResponse, String> {
    let mut request = HttpRequest::get(url)
        .header("User-Agent", USER_AGENT)
        .header(
            "Accept",
            "application/opds+json, application/atom+xml, application/json, application/xml, image/*, */*;q=0.8",
        )
        .header("Accept-Language", "zh-CN,zh;q=0.9,en;q=0.7");
    if let Some((name, value)) = auth {
        request = request.header(name, value);
    }
    fetch(request).await
}

fn format_http_error(
    url: &str,
    status: u16,
    challenge: Option<kanso_sources::AuthChallenge>,
) -> FetchError {
    if let Some(challenge) = challenge {
        let message = match challenge.message {
            Some(detail) => format!("HTTP {status}: {detail}"),
            None => {
                let hint = if status == 401 {
                    t!("source.hint_auth").to_string()
                } else {
                    t!("source.hint_challenge").to_string()
                };
                t!("source.http", url = url, status = status, hint = hint).to_string()
            }
        };
        return FetchError {
            message,
            login_url: challenge.login_url,
        };
    }
    let hint = match status {
        401 => t!("source.hint_auth").to_string(),
        403 => t!("source.hint_challenge").to_string(),
        404 => t!("source.hint_missing").to_string(),
        429 => t!("source.hint_limited").to_string(),
        500..=599 => t!("source.hint_trouble").to_string(),
        _ => String::new(),
    };
    FetchError::plain(t!("source.http", url = url, status = status, hint = hint).to_string())
}

/// Fetches `url` with exponential backoff on 429 / 5xx / transient failures.
async fn fetch_response(url: &str, auth: Option<(&str, &str)>) -> Result<HttpResponse, FetchError> {
    const RETRIES: u32 = 2;
    for attempt in 0..=RETRIES {
        let response = fetch_once(url, auth).await;
        let (retry, error) = match response {
            Ok(response) if response.ok() => return Ok(response),
            Ok(response) => {
                let status = response.status();
                let challenge = matches!(status, 401 | 403)
                    .then(|| parse_auth_challenge(&response.body, url))
                    .flatten();
                (
                    status == 429 || (500..=599).contains(&status),
                    format_http_error(url, status, challenge),
                )
            }
            Err(error) => {
                let refused = error.contains("is not granted") || error.contains("capabilities.");
                (!refused, FetchError::plain(format!("{url}: {error}")))
            }
        };
        if !retry || attempt == RETRIES {
            return Err(error);
        }
        let wait = 1_200_u64 << attempt;
        log::warn!("source: {}; retrying in {wait} ms", error.message);
        let _ = blocking(move || std::thread::sleep(Duration::from_millis(wait))).await;
    }
    unreachable!("the last attempt returns")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_image_is_recognised_without_its_content_type() {
        assert_eq!(sniff_image(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("image/jpeg"));
        assert_eq!(sniff_image(b"\x89PNG\r\n\x1a\n"), Some("image/png"));
        assert_eq!(sniff_image(b"GIF89a"), Some("image/gif"));
        assert_eq!(
            sniff_image(b"RIFF\x00\x00\x00\x00WEBPVP8 "),
            Some("image/webp")
        );
        assert_eq!(sniff_image(b"not an image"), None);
    }
}
