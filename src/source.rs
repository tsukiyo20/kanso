//! Wenku8 over the network.
//!
//! [`sukima_wenku8`] knows the site's addresses and its pages; this module
//! is the transport, using NSH's `fetch` so requests pass through the
//! engine's network stack. It also turns the pages' bytes into text, following
//! the encoding each page declares.
//!
//! Requests name Sukima and its address, so the site can see who is reading;
//! only the read-only pages a reader asks for are fetched.

use std::time::Duration;

use nsh_core::prelude::*;
use sukima_formats::CoverImage;
use sukima_wenku8::{
    BookId as WenkuBookId, BookInfo, ChapterPage, ChapterRef, DEFAULT_BASE, Wenku8, decode_page,
    has_chapter_content, parse_book, parse_catalog, parse_chapter_page,
};

/// The user agent every request carries.
pub const USER_AGENT: &str = concat!(
    "Sukima/",
    env!("CARGO_PKG_VERSION"),
    " (+https://github.com/20Tsuki/sukima)"
);

/// A book's metadata and catalog, as two fetched pages give them.
#[derive(Debug, Clone)]
pub struct RemoteBook {
    /// The book's title, author and cover.
    pub info: BookInfo,
    /// Its chapters, in reading order.
    pub chapters: Vec<ChapterRef>,
}

/// An image as the site served it, still encoded.
#[derive(Debug, Clone)]
pub struct FetchedImage {
    /// The encoded image.
    pub bytes: Vec<u8>,
    /// Its media type, e.g. `image/jpeg`.
    pub media_type: String,
}

/// Fetches a book's page and then its catalog.
pub async fn book(id: WenkuBookId) -> Result<RemoteBook, String> {
    let site = Wenku8::new(DEFAULT_BASE);
    let page_url = site.book_url(id);
    let html = fetch_html(&page_url).await?;
    let info = parse_book(&html, &page_url);
    if info.title.trim().is_empty() {
        return Err(t!("source.no_title", url = page_url).to_string());
    }
    let catalog_url = info
        .catalog
        .clone()
        .ok_or_else(|| t!("source.no_catalog", url = page_url).to_string())?;
    let catalog_html = fetch_html(&catalog_url).await?;
    let chapters = parse_catalog(&catalog_html, &catalog_url);
    if chapters.is_empty() {
        return Err(t!("source.no_chapters", url = catalog_url).to_string());
    }
    Ok(RemoteBook { info, chapters })
}

/// Fetches one chapter's text and illustrations.
pub async fn chapter_page(url: &str) -> Result<ChapterPage, String> {
    let html = fetch_html(url).await?;
    let page = parse_chapter_page(&html, url);
    if page.text.is_none() && page.images.is_empty() {
        if has_chapter_content(&html) {
            // An empty chapter still has its content element; caching an
            // empty page lets a whole-book download continue.
            return Ok(ChapterPage::default());
        }
        return Err(t!("source.no_content", url = url).to_string());
    }
    Ok(page)
}

/// Fetches a cover image, still encoded as the site served it.
pub async fn cover(url: &str) -> Result<CoverImage, String> {
    let image = image(url).await?;
    Ok(CoverImage {
        bytes: image.bytes,
        media_type: image.media_type,
    })
}

/// Fetches an illustration, still encoded as the site served it.
pub async fn image(url: &str) -> Result<FetchedImage, String> {
    let response = fetch_response(url).await?;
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

/// Fetches `url` and decodes its page.
async fn fetch_html(url: &str) -> Result<String, String> {
    let response = fetch_response(url).await?;
    let html = decode_page(&response.body);
    if looks_like_a_challenge(&html) {
        return Err(t!("source.challenge", url = url).to_string());
    }
    if html.trim().is_empty() {
        return Err(t!("source.empty_page", url = url).to_string());
    }
    Ok(html)
}

/// Fetches `url` as a person reading Wenku8 would.
///
/// Wenku8 rate-limits bursts, and a long download meets that limit. A 429,
/// a 5xx or a dropped connection is retried after a pause; other refusals
/// are final.
async fn fetch_response(url: &str) -> Result<HttpResponse, String> {
    const RETRIES: u32 = 3;
    for attempt in 0..=RETRIES {
        let request = HttpRequest::get(url)
            .header("User-Agent", USER_AGENT)
            .header(
                "Accept",
                "text/html,application/xhtml+xml,image/avif,image/webp,*/*;q=0.8",
            )
            .header("Accept-Language", "zh-CN,zh;q=0.9,en;q=0.6");
        let response = fetch(request).await;
        let (retry, error) = match response {
            Ok(response) if response.ok() => return Ok(response),
            Ok(response) => {
                let status = response.status();
                let hint = match status {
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
                // A capability refusal is not a network hiccup; retrying it
                // cannot change the answer.
                let refused = error.contains("is not granted") || error.contains("capabilities.");
                (!refused, format!("{url}: {error}"))
            }
        };
        if !retry || attempt == RETRIES {
            return Err(error);
        }
        let wait = 1_500_u64 << attempt;
        log::warn!("wenku8: {error}; retrying in {wait} ms");
        let _ = blocking(move || std::thread::sleep(Duration::from_millis(wait))).await;
    }
    unreachable!("the last attempt returns")
}

/// Whether a 200 response is Cloudflare's interstitial rather than the page.
fn looks_like_a_challenge(html: &str) -> bool {
    html.contains("Just a moment...")
        || html.contains("cf-chl-")
        || html.contains("Attention Required! | Cloudflare")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_challenge_is_recognised() {
        assert!(looks_like_a_challenge(
            "<title>Just a moment...</title><div id=\"cf-chl-widget\"></div>"
        ));
        assert!(!looks_like_a_challenge(
            "<html><body><div id=\"content\">正文</div></body></html>"
        ));
    }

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
