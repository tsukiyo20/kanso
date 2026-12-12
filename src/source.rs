//! Network transport for Kanso's neutral online source protocols.
//!
//! [`kanso_sources`] parses OPDS 1.2/2.0 catalogs and Kanso Source Protocol v1
//! payloads without a network stack; this module connects those pure parsers to
//! NSH's `fetch` runtime.

use std::time::Duration;

use kanso_formats::CoverImage;
use kanso_sources::{
    FeedPage, RemoteBookDetail, RemoteChapterContent, SourceConfig, SourceKind, basic_auth_header,
    expand_search_template, kanso_v1, parse_opds, parse_opensearch_template,
};
use nsh_core::prelude::*;

/// The user agent every request carries.
pub const USER_AGENT: &str = concat!(
    "Kanso/",
    env!("CARGO_PKG_VERSION"),
    " (+https://github.com/20Tsuki/kanso)"
);

/// An image as a remote server served it, still encoded.
#[derive(Debug, Clone)]
pub struct FetchedImage {
    /// The encoded image bytes.
    pub bytes: Vec<u8>,
    /// Its media type, e.g. `image/jpeg`.
    pub media_type: String,
}

/// Fetches a catalog page (root or child navigation feed) from `source`.
pub async fn fetch_feed(source: &SourceConfig, page_url: Option<&str>) -> Result<FeedPage, String> {
    let auth = source.basic_auth_header();
    match source.kind {
        SourceKind::Opds => {
            let url = page_url.unwrap_or(&source.url);
            let response = fetch_response(url, auth.as_deref()).await?;
            let mut feed = parse_opds(&response.body, url)
                .map_err(|error| t!("source.parse_failed", url = url, error = error).to_string())?;
            if feed.search_template.is_none()
                && let Some(desc_url) = feed.opensearch_url.clone()
                && let Ok(desc_resp) = fetch_response(&desc_url, auth.as_deref()).await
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
            let response = fetch_response(url, auth.as_deref()).await?;
            kanso_v1::parse_feed(&response.body, &source.url)
                .map_err(|error| t!("source.parse_failed", url = url, error = error).to_string())
        }
    }
}

/// Searches `source` using its advertised search template and `query`.
pub async fn search_source(
    source: &SourceConfig,
    template: &str,
    query: &str,
) -> Result<FeedPage, String> {
    let auth = source.basic_auth_header();
    let url = expand_search_template(template, query);
    let response = fetch_response(&url, auth.as_deref()).await?;
    match source.kind {
        SourceKind::Opds => parse_opds(&response.body, &url)
            .map_err(|error| t!("source.parse_failed", url = url, error = error).to_string()),
        SourceKind::KansoV1 => kanso_v1::parse_feed(&response.body, &source.url)
            .map_err(|error| t!("source.parse_failed", url = url, error = error).to_string()),
    }
}

/// Auto-detects whether `url` speaks Kanso Source Protocol v1 or OPDS 1.2/2.0,
/// returning `(kind, suggested_name, optional_subtitle)`.
pub async fn probe_source(
    url: &str,
    username: Option<&str>,
    password: Option<&str>,
) -> Result<(SourceKind, String, Option<String>), String> {
    let trimmed = url.trim();
    let auth = basic_auth_header(username, password);
    // 1. Try Kanso Source Protocol v1 manifest when URL does not end in `.xml`/`.opds`.
    let looks_like_manifest_host = !trimmed.ends_with(".xml") && !trimmed.ends_with(".opds");
    if looks_like_manifest_host {
        let manifest_url = kanso_v1::manifest_url(trimmed);
        if let Ok(resp) = fetch_once(&manifest_url, auth.as_deref()).await
            && resp.ok()
            && let Ok(manifest) = kanso_v1::parse_manifest(&resp.body)
            && manifest.version == 1
        {
            return Ok((SourceKind::KansoV1, manifest.name, manifest.description));
        }
    }
    // 2. Otherwise probe as OPDS 1.2 (Atom/XML) or OPDS 2.0 (JSON).
    let resp = fetch_response(trimmed, auth.as_deref()).await?;
    let feed = parse_opds(&resp.body, trimmed)
        .map_err(|error| t!("source.parse_failed", url = trimmed, error = error).to_string())?;
    let name = if feed.title.trim().is_empty() {
        trimmed.to_owned()
    } else {
        feed.title
    };
    Ok((SourceKind::Opds, name, Some("OPDS".to_owned())))
}

/// Downloads a book archive (`.epub`, `.cbz`, `.txt`) from an OPDS acquisition link.
pub async fn download_file(url: &str, auth: Option<&str>) -> Result<Vec<u8>, String> {
    let response = fetch_response(url, auth).await?;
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
) -> Result<RemoteBookDetail, String> {
    let default_url = kanso_v1::book_detail_url(base_url, remote_id);
    let url = book_url.unwrap_or(&default_url);
    let response = fetch_response(url, None).await?;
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
) -> Result<RemoteChapterContent, String> {
    let url = kanso_v1::chapter_fetch_url(base_url, chapter_url);
    let response = fetch_response(&url, None).await?;
    kanso_v1::parse_chapter_content(&response.body, base_url)
        .map_err(|error| t!("source.parse_failed", url = url, error = error).to_string())
}

/// Fetches a cover image, still encoded as the server served it.
pub async fn cover(url: &str, auth: Option<&str>) -> Result<CoverImage, String> {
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

async fn image_with_auth(url: &str, auth: Option<&str>) -> Result<FetchedImage, String> {
    let response = fetch_response(url, auth).await?;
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

async fn fetch_once(url: &str, auth: Option<&str>) -> Result<HttpResponse, String> {
    let mut request = HttpRequest::get(url)
        .header("User-Agent", USER_AGENT)
        .header(
            "Accept",
            "application/opds+json, application/atom+xml, application/json, application/xml, image/*, */*;q=0.8",
        )
        .header("Accept-Language", "zh-CN,zh;q=0.9,en;q=0.7");
    if let Some(header) = auth {
        request = request.header("Authorization", header);
    }
    fetch(request).await
}

/// Fetches `url` with exponential backoff on 429 / 5xx / transient failures.
async fn fetch_response(url: &str, auth: Option<&str>) -> Result<HttpResponse, String> {
    const RETRIES: u32 = 2;
    for attempt in 0..=RETRIES {
        let response = fetch_once(url, auth).await;
        let (retry, error) = match response {
            Ok(response) if response.ok() => return Ok(response),
            Ok(response) => {
                let status = response.status();
                let hint = match status {
                    401 => t!("source.hint_auth").to_string(),
                    403 => t!("source.hint_challenge").to_string(),
                    404 => t!("source.hint_missing").to_string(),
                    429 => t!("source.hint_limited").to_string(),
                    500..=599 => t!("source.hint_trouble").to_string(),
                    _ => String::new(),
                };
                (
                    status == 429 || (500..=599).contains(&status),
                    t!("source.http", url = url, status = status, hint = hint).to_string(),
                )
            }
            Err(error) => {
                let refused = error.contains("is not granted") || error.contains("capabilities.");
                (!refused, format!("{url}: {error}"))
            }
        };
        if !retry || attempt == RETRIES {
            return Err(error);
        }
        let wait = 1_200_u64 << attempt;
        log::warn!("source: {error}; retrying in {wait} ms");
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
