//! Neutral online book catalog protocols for Kanso.
//!
//! This crate intentionally contains **zero** site-specific scrapers. It
//! implements two open, vendor-neutral protocols that work without a window or
//! network stack so every parser is directly unit-testable:
//!
//! 1. **OPDS 1.2 (Atom/XML) & OPDS 2.0 (JSON)** — the standard catalog protocol
//!    spoken by public-domain libraries (Standard Ebooks, Project Gutenberg,
//!    Internet Archive) and self-hosted servers (Komga, Kavita, Calibre-Web).
//! 2. **Kanso Source Protocol v1 (`kanso-source-v1`)** — a minimal, neutral
//!    4-endpoint JSON contract (`manifest`, `search`, `book`, `chapter`) that
//!    any user-configured local or remote bridge service can implement.

pub mod kanso_v1;
pub mod opds;
pub mod url;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Errors returned when parsing a catalog feed or protocol payload.
#[derive(Debug, Error)]
pub enum SourceError {
    /// XML payload could not be parsed as OPDS 1.2 Atom.
    #[error("invalid OPDS XML: {0}")]
    Xml(String),
    /// JSON payload could not be parsed as OPDS 2.0 or Kanso Source v1.
    #[error("invalid source JSON: {0}")]
    Json(#[from] serde_json::Error),
    /// Payload did not match any supported catalog format.
    #[error("unsupported catalog format")]
    UnsupportedFormat,
}

/// Which neutral protocol a configured source speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    /// Standard OPDS 1.2 (Atom/XML) or OPDS 2.0 (JSON) catalog.
    #[default]
    Opds,
    /// External HTTP/JSON service implementing Kanso Source Protocol v1.
    KansoV1,
}

/// A saved source configuration (either built-in public domain or user-added).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceConfig {
    /// Stable identifier (e.g. `"preset:standard-ebooks"` or `"user:<hash>"`).
    pub id: String,
    /// Human-readable display name.
    pub name: String,
    /// Protocol spoken by this source.
    #[serde(default)]
    pub kind: SourceKind,
    /// Root catalog URL (OPDS feed URL or Kanso v1 base URL).
    pub url: String,
    /// Optional short description shown in the Sources sidebar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    /// Whether this source is a built-in public-domain preset.
    #[serde(default)]
    pub builtin: bool,
}

/// Built-in, 100% legal public-domain OPDS catalogs shipped as defaults.
pub fn builtin_presets() -> Vec<SourceConfig> {
    vec![
        SourceConfig {
            id: "preset:standard-ebooks".into(),
            name: "Standard Ebooks".into(),
            kind: SourceKind::Opds,
            url: "https://standardebooks.org/feeds/opds".into(),
            subtitle: Some("Public domain literature (OPDS)".into()),
            builtin: true,
        },
        SourceConfig {
            id: "preset:gutenberg".into(),
            name: "Project Gutenberg".into(),
            kind: SourceKind::Opds,
            url: "https://m.gutenberg.org/ebooks.opds/".into(),
            subtitle: Some("Free public domain ebooks (OPDS)".into()),
            builtin: true,
        },
        SourceConfig {
            id: "preset:internet-archive".into(),
            name: "Internet Archive".into(),
            kind: SourceKind::Opds,
            url: "https://bookserver.archive.org/catalog/".into(),
            subtitle: Some("Open Library & Archive catalog (OPDS)".into()),
            builtin: true,
        },
    ]
}

/// A downloadable file link advertised by an OPDS entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcquisitionLink {
    /// Absolute download URL.
    pub href: String,
    /// MIME media type (e.g. `application/epub+zip`, `application/vnd.comicbook+zip`).
    pub media_type: String,
    /// Short format tag (`EPUB`, `CBZ`, `TXT`), when supported by Kanso.
    pub format_label: String,
}

/// What kind of item a catalog entry represents.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EntryKind {
    /// A sub-catalog or collection that drills down into another [`FeedPage`].
    Navigation {
        /// Absolute URL of the child feed.
        href: String,
    },
    /// A downloadable book (`.epub`, `.cbz`, `.txt`) from an OPDS feed.
    Acquisition {
        /// Supported download links, ordered by preference.
        links: Vec<AcquisitionLink>,
    },
    /// A streamable chapter-based book from a Kanso Source Protocol v1 server.
    StreamBook {
        /// Book identifier within the external source.
        remote_id: String,
        /// Optional direct book detail URL.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        book_url: Option<String>,
    },
}

/// One row or card inside a browsed or searched [`FeedPage`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogEntry {
    /// Stable entry id within the feed.
    pub id: String,
    /// Display title.
    pub title: String,
    /// Optional author or byline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    /// Optional short summary / subtitle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// Optional absolute cover thumbnail URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_url: Option<String>,
    /// Navigation link, downloadable file links, or streamable book reference.
    pub kind: EntryKind,
}

/// One page of entries returned by browsing or searching a source.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedPage {
    /// Title of this catalog view.
    pub title: String,
    /// Entries on this page.
    pub entries: Vec<CatalogEntry>,
    /// Search URL template containing `{searchTerms}` (if directly known).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search_template: Option<String>,
    /// OpenSearch description document URL (needs one extra GET to read template).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opensearch_url: Option<String>,
    /// Next page URL for paginated feeds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_url: Option<String>,
}

/// A chapter entry returned by a Kanso Source Protocol v1 server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteChapterRef {
    /// Chapter title.
    pub title: String,
    /// Absolute URL passed to the source's chapter endpoint.
    pub url: String,
}

/// Full metadata and chapter catalog of a streamable book (`kanso-source-v1`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteBookDetail {
    /// Stable book id within the external source.
    pub id: String,
    /// Book title.
    pub title: String,
    /// Optional author name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    /// Optional cover image URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_url: Option<String>,
    /// Canonical catalog URL for refreshing chapters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog_url: Option<String>,
    /// Chapters in reading order.
    pub chapters: Vec<RemoteChapterRef>,
}

/// One chapter's content returned by a `kanso-source-v1` server.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteChapterContent {
    /// Plain-text paragraphs separated by `\n\n`, when this is a text chapter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Ordered image URLs, when this is an illustration or comic chapter.
    #[serde(default)]
    pub images: Vec<String>,
}

/// Substitutes `{searchTerms}` in an OpenSearch / OPDS search template.
pub fn expand_search_template(template: &str, query: &str) -> String {
    let encoded = url::percent_encode(query.trim());
    template
        .replace("{searchTerms}", &encoded)
        .replace("{searchTerms?}", &encoded)
}

/// Parses an OPDS 1.2 Atom XML or OPDS 2.0 JSON feed automatically.
pub fn parse_opds(body: &[u8], base_url: &str) -> Result<FeedPage, SourceError> {
    let trimmed = body
        .iter()
        .copied()
        .find(|byte| !byte.is_ascii_whitespace());
    match trimmed {
        Some(b'{') => opds::parse_opds2_json(body, base_url),
        Some(b'<') => opds::parse_opds1_xml(body, base_url),
        _ => Err(SourceError::UnsupportedFormat),
    }
}

/// Parses an OpenSearch description XML document and extracts the search template URL.
pub fn parse_opensearch_template(body: &[u8], base_url: &str) -> Option<String> {
    opds::parse_opensearch_xml(body, base_url)
}

/// Maps a MIME type to a Kanso-supported format label (`EPUB`, `CBZ`, `TXT`).
pub fn supported_media_format(media_type: &str) -> Option<&'static str> {
    let base = media_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    match base.as_str() {
        "application/epub+zip" | "application/epub" => Some("EPUB"),
        "application/vnd.comicbook+zip" | "application/x-cbz" => Some("CBZ"),
        "text/plain" => Some("TXT"),
        _ => None,
    }
}

/// Derives a safe filename extension for a supported media type.
pub fn extension_for_media(media_type: &str) -> Option<&'static str> {
    match supported_media_format(media_type)? {
        "EPUB" => Some("epub"),
        "CBZ" => Some("cbz"),
        "TXT" => Some("txt"),
        _ => None,
    }
}

/// Generates a deterministic source id for a user-added source URL.
pub fn user_source_id(url: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in url.trim().as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("user:{hash:016x}")
}

/// Parses a persisted JSON list of custom [`SourceConfig`] entries.
pub fn deserialize_configs(json: &str) -> Option<Vec<SourceConfig>> {
    serde_json::from_str(json).ok()
}

/// Serializes custom [`SourceConfig`] entries to JSON for settings storage.
pub fn serialize_configs(configs: &[&SourceConfig]) -> Option<String> {
    serde_json::to_string(configs).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_template_percent_encodes_utf8_queries() {
        let expanded = expand_search_template(
            "https://example.org/search?q={searchTerms}&page=1",
            "文学 少女",
        );
        assert_eq!(
            expanded,
            "https://example.org/search?q=%E6%96%87%E5%AD%A6%20%E5%B0%91%E5%A5%B3&page=1"
        );
    }

    #[test]
    fn supported_formats_match_kanso_importers() {
        assert_eq!(supported_media_format("application/epub+zip"), Some("EPUB"));
        assert_eq!(
            supported_media_format("application/vnd.comicbook+zip; charset=utf-8"),
            Some("CBZ")
        );
        assert_eq!(
            supported_media_format("text/plain; charset=utf-8"),
            Some("TXT")
        );
        assert_eq!(supported_media_format("application/pdf"), None);
    }

    #[test]
    fn builtin_presets_are_valid_opds_sources() {
        let presets = builtin_presets();
        assert!(presets.len() >= 3);
        assert!(
            presets
                .iter()
                .all(|preset| preset.builtin && preset.kind == SourceKind::Opds)
        );
    }
}
