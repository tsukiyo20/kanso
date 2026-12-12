//! Neutral HTTP/JSON client helpers for Kanso Source Protocol v1.
//!
//! Any external companion server (in any language, local or remote) that
//! implements these four JSON endpoints can be connected to Kanso by URL:
//!
//! - `GET {base}/manifest.json` → [`SourceManifest`]
//! - `GET {base}/search?q={query}` → [`SearchResponse`]
//! - `GET {base}/books/{id}` → [`RemoteBookDetail`]
//! - `GET {base}/chapter?url={chapter_url}` → [`RemoteChapterContent`]

use serde::{Deserialize, Serialize};

use crate::url::{percent_encode, resolve};
use crate::{
    CatalogEntry, EntryKind, FeedPage, RemoteBookDetail, RemoteChapterContent, SourceError,
};

/// Manifest returned by `GET {base}/manifest.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceManifest {
    /// Protocol version (must be `1`).
    pub version: u32,
    /// Display name of the source.
    pub name: String,
    /// Optional short description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Optional featured/browse endpoint path (defaults to `/browse`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browse_path: Option<String>,
    /// Optional search endpoint template (defaults to `/search?q={searchTerms}`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search_template: Option<String>,
    /// Optional human-facing browser login/setup page (e.g. for sites that
    /// require manual sign-in or CAPTCHA verification).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub login_url: Option<String>,
}

/// One book item returned by `/browse` or `/search`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProtocolBookItem {
    /// Book identifier inside the external source.
    pub id: String,
    /// Book title.
    pub title: String,
    /// Optional author.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    /// Optional summary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// Optional cover image URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_url: Option<String>,
    /// Optional explicit book detail URL (defaults to `{base}/books/{id}`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub book_url: Option<String>,
}

/// Payload returned by `/browse` or `/search?q=...`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchResponse {
    /// Optional heading for this list.
    #[serde(default)]
    pub title: String,
    /// Matching books.
    #[serde(default)]
    pub books: Vec<ProtocolBookItem>,
    /// Optional next-page URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_url: Option<String>,
}

/// Builds the manifest URL for a Kanso v1 base URL.
pub fn manifest_url(base_url: &str) -> String {
    format!("{}/manifest.json", base_url.trim_end_matches('/'))
}

/// Builds the default browse URL for a Kanso v1 base URL.
pub fn browse_url(base_url: &str) -> String {
    format!("{}/browse", base_url.trim_end_matches('/'))
}

/// Builds the default search template for a Kanso v1 base URL.
pub fn default_search_template(base_url: &str) -> String {
    format!(
        "{}/search?q={{searchTerms}}",
        base_url.trim_end_matches('/')
    )
}

/// Builds the book detail URL for `remote_id` under `base_url`.
pub fn book_detail_url(base_url: &str, remote_id: &str) -> String {
    format!(
        "{}/books/{}",
        base_url.trim_end_matches('/'),
        percent_encode(remote_id)
    )
}

/// Builds the chapter fetch URL for `chapter_url` under `base_url`.
pub fn chapter_fetch_url(base_url: &str, chapter_url: &str) -> String {
    if chapter_url.starts_with("http://") || chapter_url.starts_with("https://") {
        format!(
            "{}/chapter?url={}",
            base_url.trim_end_matches('/'),
            percent_encode(chapter_url)
        )
    } else {
        resolve(base_url, chapter_url)
    }
}

/// Parses a `manifest.json` payload.
pub fn parse_manifest(body: &[u8]) -> Result<SourceManifest, SourceError> {
    Ok(serde_json::from_slice(body)?)
}

/// Parses a `/browse` or `/search` response into a unified [`FeedPage`].
pub fn parse_feed(body: &[u8], base_url: &str) -> Result<FeedPage, SourceError> {
    let response: SearchResponse = serde_json::from_slice(body)?;
    let entries = response
        .books
        .into_iter()
        .map(|item| {
            let book_url = item
                .book_url
                .map(|u| resolve(base_url, &u))
                .or_else(|| Some(book_detail_url(base_url, &item.id)));
            let cover_url = item.cover_url.map(|u| resolve(base_url, &u));
            CatalogEntry {
                id: item.id.clone(),
                title: item.title,
                author: item.author,
                summary: item.summary,
                cover_url,
                kind: EntryKind::StreamBook {
                    remote_id: item.id,
                    book_url,
                },
            }
        })
        .collect();
    Ok(FeedPage {
        title: response.title,
        entries,
        search_template: Some(default_search_template(base_url)),
        opensearch_url: None,
        next_url: response.next_url.map(|u| resolve(base_url, &u)),
    })
}

/// Parses a `/books/{id}` response into a [`RemoteBookDetail`].
pub fn parse_book_detail(body: &[u8], base_url: &str) -> Result<RemoteBookDetail, SourceError> {
    let mut detail: RemoteBookDetail = serde_json::from_slice(body)?;
    detail.cover_url = detail.cover_url.map(|u| resolve(base_url, &u));
    detail.catalog_url = detail.catalog_url.map(|u| resolve(base_url, &u));
    for chapter in &mut detail.chapters {
        chapter.url = resolve(base_url, &chapter.url);
    }
    Ok(detail)
}

/// Parses a `/chapter` response into a [`RemoteChapterContent`].
pub fn parse_chapter_content(
    body: &[u8],
    base_url: &str,
) -> Result<RemoteChapterContent, SourceError> {
    let mut content: RemoteChapterContent = serde_json::from_slice(body)?;
    for image in &mut content.images {
        *image = resolve(base_url, image);
    }
    Ok(content)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_kanso_v1_search_and_book_detail() {
        let base = "http://127.0.0.1:8787";
        let feed = parse_feed(
            br#"{
                "title": "Results",
                "books": [
                    { "id": "42", "title": "Demo Novel", "author": "Author", "cover_url": "/covers/42.jpg" }
                ]
            }"#,
            base,
        )
        .unwrap();
        assert_eq!(feed.entries.len(), 1);
        assert_eq!(
            feed.entries[0].cover_url.as_deref(),
            Some("http://127.0.0.1:8787/covers/42.jpg")
        );
        match &feed.entries[0].kind {
            EntryKind::StreamBook {
                remote_id,
                book_url,
            } => {
                assert_eq!(remote_id, "42");
                assert_eq!(book_url.as_deref(), Some("http://127.0.0.1:8787/books/42"));
            }
            other => panic!("unexpected entry kind: {other:?}"),
        }

        let detail = parse_book_detail(
            br#"{
                "id": "42",
                "title": "Demo Novel",
                "chapters": [
                    { "title": "Chapter 1", "url": "/chapters/42/1" }
                ]
            }"#,
            base,
        )
        .unwrap();
        assert_eq!(
            detail.chapters[0].url,
            "http://127.0.0.1:8787/chapters/42/1"
        );
    }
}
