//! Neutral online book catalog protocols for Kanso.
//!
//! This crate intentionally contains **zero** site-specific scrapers. It
//! implements two open, vendor-neutral protocols that work without a window or
//! network stack so every parser is directly unit-testable:
//!
//! 1. **OPDS 1.2 (Atom/XML) & OPDS 2.0 (JSON)** — the standard catalog protocol
//!    spoken by public-domain libraries (Project Gutenberg, Ebooks libres et
//!    gratuits, The Anarchist Library) and self-hosted servers (Komga, Kavita,
//!    Calibre-Web, Standard Ebooks Patrons).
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

/// Optional authentication credentials stored locally for a user-added source.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SourceAuth {
    /// Anonymous access (no authentication headers).
    #[default]
    None,
    /// HTTP Basic Authentication (`Authorization: Basic <base64(user:pass)>`).
    Basic {
        /// Account username or email.
        username: String,
        /// Account password (may be empty, e.g. Standard Ebooks Patrons).
        #[serde(default)]
        password: String,
    },
    /// HTTP Bearer token (`Authorization: Bearer <token>`).
    Bearer {
        /// API token or personal access token.
        token: String,
    },
    /// Arbitrary single HTTP request header (e.g. `X-API-Key` or `Cookie`).
    Header {
        /// HTTP header name.
        name: String,
        /// HTTP header value.
        value: String,
    },
}

impl SourceAuth {
    /// Returns `true` when no authentication credentials are configured.
    pub fn is_none(&self) -> bool {
        matches!(self, Self::None)
    }

    /// Converts configured credentials into a validated `(header_name, header_value)` pair.
    pub fn header_pair(&self) -> Option<(String, String)> {
        match self {
            Self::None => None,
            Self::Basic { username, password } => {
                let value = basic_auth_header(Some(username), Some(password))?;
                Some(("Authorization".to_owned(), value))
            }
            Self::Bearer { token } => {
                let trimmed = token.trim();
                if trimmed.is_empty() || contains_header_control(trimmed) {
                    return None;
                }
                Some(("Authorization".to_owned(), format!("Bearer {trimmed}")))
            }
            Self::Header { name, value } => {
                let clean_name = name.trim();
                let clean_value = value.trim();
                if !is_valid_header_name(clean_name)
                    || clean_value.is_empty()
                    || contains_header_control(clean_value)
                {
                    return None;
                }
                Some((clean_name.to_owned(), clean_value.to_owned()))
            }
        }
    }
}

/// Interactive authentication challenge returned by an external source (HTTP 401/403)
/// when the user must manually sign in or complete human verification in a browser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthChallenge {
    /// Human-readable explanation from the server, if provided.
    pub message: Option<String>,
    /// Safe `http://` or `https://` browser URL where the user can complete login/setup.
    pub login_url: Option<String>,
}

/// A saved source configuration (either built-in public domain or user-added).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceConfig {
    /// Stable identifier (e.g. `"preset:gutenberg"` or `"user:<hash>"`).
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
    /// Optional fallback search URL template containing `{searchTerms}` (used
    /// when a catalog's OpenSearch link is absent or broken).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search_template: Option<String>,
    /// Optional browser login/configuration page advertised by the source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub login_url: Option<String>,
    /// Authentication credentials for this source.
    #[serde(default, skip_serializing_if = "SourceAuth::is_none")]
    pub auth: SourceAuth,
    /// Legacy HTTP Basic Auth username (kept for backwards compatibility).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    /// Legacy HTTP Basic Auth password (kept for backwards compatibility).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    /// Whether this source is a built-in public-domain preset.
    #[serde(default)]
    pub builtin: bool,
}

impl SourceConfig {
    /// Returns the validated `(header_name, header_value)` authentication pair
    /// for this source, if any.
    pub fn auth_header(&self) -> Option<(String, String)> {
        if let Some(pair) = self.auth.header_pair() {
            return Some(pair);
        }
        basic_auth_header(self.username.as_deref(), self.password.as_deref())
            .map(|value| ("Authorization".to_owned(), value))
    }

    /// Returns a safe `http://` or `https://` fallback login URL configured on
    /// this source, if any.
    pub fn safe_login_url(&self) -> Option<String> {
        self.login_url
            .as_deref()
            .and_then(|raw| sanitize_http_url(&self.url, raw))
    }
}

/// Built-in, 100% legal public-domain OPDS catalogs verified for anonymous
/// access, working in-app search, and direct EPUB acquisition.
pub fn builtin_presets() -> Vec<SourceConfig> {
    vec![
        SourceConfig {
            id: "preset:gutenberg".into(),
            name: "Project Gutenberg".into(),
            kind: SourceKind::Opds,
            url: "https://www.gutenberg.org/ebooks.opds/".into(),
            subtitle: Some("75,000+ public domain ebooks (OPDS)".into()),
            search_template: Some(
                "https://www.gutenberg.org/ebooks/search.opds/?query={searchTerms}".into(),
            ),
            login_url: None,
            auth: SourceAuth::None,
            username: None,
            password: None,
            builtin: true,
        },
        SourceConfig {
            id: "preset:ebooksgratuits".into(),
            name: "Ebooks libres et gratuits".into(),
            kind: SourceKind::Opds,
            url: "https://www.ebooksgratuits.com/opds/index.php".into(),
            subtitle: Some("Public domain classics (OPDS)".into()),
            search_template: Some(
                "https://www.ebooksgratuits.com/opds/feed.php?mode=search&query={searchTerms}"
                    .into(),
            ),
            login_url: None,
            auth: SourceAuth::None,
            username: None,
            password: None,
            builtin: true,
        },
        SourceConfig {
            id: "preset:anarchist-library".into(),
            name: "The Anarchist Library".into(),
            kind: SourceKind::Opds,
            url: "https://theanarchistlibrary.org/opds".into(),
            subtitle: Some("Open-access essays & books (OPDS)".into()),
            search_template: Some(
                "https://theanarchistlibrary.org/opds/search?query={searchTerms}".into(),
            ),
            login_url: None,
            auth: SourceAuth::None,
            username: None,
            password: None,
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

/// Substitutes `{searchTerms}` (or RFC 6570 `{?query...}`) in an OpenSearch /
/// OPDS search template and removes any unexpanded optional placeholders.
pub fn expand_search_template(template: &str, query: &str) -> String {
    let encoded = url::percent_encode(query.trim());
    let mut expanded = template
        .replace("{searchTerms}", &encoded)
        .replace("{searchTerms?}", &encoded)
        .replace("{query}", &encoded)
        .replace("{query?}", &encoded);

    // Handle RFC 6570 query expansions such as `{?query}` or `{?query,limit}`
    // used by OPDS 2.0 catalogs (Open Library, Internet Archive, Komga).
    if let Some(start) = expanded.find("{?")
        && let Some(rel_end) = expanded[start..].find('}')
    {
        let end = start + rel_end;
        let inner = &expanded[start + 2..end];
        let param = inner
            .split(',')
            .map(str::trim)
            .find(|name| matches!(*name, "query" | "q" | "searchTerms"))
            .or_else(|| inner.split(',').next().map(str::trim))
            .unwrap_or("query");
        let sep = if expanded[..start].contains('?') {
            "&"
        } else {
            "?"
        };
        expanded.replace_range(start..=end, &format!("{sep}{param}={encoded}"));
    }

    // Clear any remaining optional `{...}` placeholders (e.g. `{atom:author}`).
    let mut cleaned = String::with_capacity(expanded.len());
    let mut rest = expanded.as_str();
    while let Some(open) = rest.find('{') {
        cleaned.push_str(&rest[..open]);
        if let Some(close) = rest[open..].find('}') {
            rest = &rest[open + close + 1..];
        } else {
            cleaned.push_str(&rest[open..]);
            rest = "";
            break;
        }
    }
    cleaned.push_str(rest);
    cleaned
}

/// Parses a JSON authentication challenge from an HTTP 401/403 response body.
///
/// Supports both:
/// - **Kanso Source Protocol v1** (`{"error":"auth_required","message":"...","login_url":"..."}`),
/// - **OPDS Authentication 1.0 / RFC 7807** (`{"title":"...","detail":"...","links":[{"rel":"authenticate","href":"..."}]}`).
pub fn parse_auth_challenge(body: &[u8], base_url: &str) -> Option<AuthChallenge> {
    let value: serde_json::Value = serde_json::from_slice(body).ok()?;
    let obj = value.as_object()?;

    let message = obj
        .get("message")
        .or_else(|| obj.get("detail"))
        .or_else(|| obj.get("title"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);

    let direct_login = obj
        .get("login_url")
        .or_else(|| obj.get("auth_url"))
        .and_then(|v| v.as_str())
        .and_then(|raw| sanitize_http_url(base_url, raw));

    let opds_auth_link = obj
        .get("links")
        .and_then(|v| v.as_array())
        .and_then(|links| {
            links.iter().find_map(|link| {
                let rel = link.get("rel")?;
                let is_auth_rel = match rel {
                    serde_json::Value::String(s) => {
                        matches!(s.as_str(), "authenticate" | "login" | "start")
                            || s.ends_with("/authenticate")
                    }
                    serde_json::Value::Array(arr) => arr.iter().any(|item| {
                        item.as_str().is_some_and(|s| {
                            matches!(s, "authenticate" | "login") || s.ends_with("/authenticate")
                        })
                    }),
                    _ => false,
                };
                if !is_auth_rel {
                    return None;
                }
                link.get("href")
                    .and_then(|href| href.as_str())
                    .and_then(|raw| sanitize_http_url(base_url, raw))
            })
        });

    let login_url = direct_login.or(opds_auth_link);
    if message.is_none() && login_url.is_none() {
        return None;
    }
    Some(AuthChallenge { message, login_url })
}

/// Resolves `raw` against `base_url` and returns it only if the resulting URL
/// uses the `http://` or `https://` scheme.
pub fn sanitize_http_url(base_url: &str, raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Reject explicit non-HTTP schemes before resolving so `javascript:...` or
    // `file://...` can never be turned into a relative URL.
    if let Some(colon) = trimmed.find(':') {
        let prefix = &trimmed[..colon];
        if !prefix.is_empty()
            && !prefix.contains('/')
            && !prefix.eq_ignore_ascii_case("http")
            && !prefix.eq_ignore_ascii_case("https")
        {
            return None;
        }
    }
    let resolved = url::resolve(base_url, trimmed);
    if resolved.starts_with("http://") || resolved.starts_with("https://") {
        Some(resolved)
    } else {
        None
    }
}

fn is_valid_header_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

fn contains_header_control(value: &str) -> bool {
    value
        .bytes()
        .any(|byte| byte == b'\r' || byte == b'\n' || byte == 0)
}

/// Builds an HTTP `Authorization: Basic ...` header value when `username` or
/// `password` is non-empty.
pub fn basic_auth_header(username: Option<&str>, password: Option<&str>) -> Option<String> {
    let user = username.map(str::trim).unwrap_or("");
    let pass = password.unwrap_or("");
    if user.is_empty() && pass.is_empty() {
        return None;
    }
    let raw = format!("{user}:{pass}");
    Some(format!("Basic {}", encode_base64(raw.as_bytes())))
}

fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = u32::from(chunk.get(1).copied().unwrap_or(0));
        let b2 = u32::from(chunk.get(2).copied().unwrap_or(0));
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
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
    fn search_template_handles_rfc6570_and_optional_placeholders() {
        assert_eq!(
            expand_search_template(
                "https://openlibrary.org/opds/search{?query,language,limit}",
                "alice"
            ),
            "https://openlibrary.org/opds/search?query=alice"
        );
        assert_eq!(
            expand_search_template(
                "https://wolnelektury.pl/opds/search/?q={searchTerms}&author={atom:author}",
                "hamlet"
            ),
            "https://wolnelektury.pl/opds/search/?q=hamlet&author="
        );
    }

    #[test]
    fn basic_auth_encodes_standard_rfc7617_credentials() {
        assert_eq!(basic_auth_header(None, None), None);
        assert_eq!(basic_auth_header(Some("  "), Some("")), None);
        assert_eq!(
            basic_auth_header(Some("Aladdin"), Some("open sesame")).as_deref(),
            Some("Basic QWxhZGRpbjpvcGVuIHNlc2FtZQ==")
        );
        assert_eq!(
            basic_auth_header(Some("patron@example.org"), None).as_deref(),
            Some("Basic cGF0cm9uQGV4YW1wbGUub3JnOg==")
        );
    }

    #[test]
    fn source_auth_formats_basic_bearer_and_custom_headers_safely() {
        assert_eq!(SourceAuth::None.header_pair(), None);
        assert_eq!(
            SourceAuth::Bearer {
                token: "  tok_123  ".into(),
            }
            .header_pair(),
            Some(("Authorization".into(), "Bearer tok_123".into()))
        );
        assert_eq!(
            SourceAuth::Header {
                name: "X-API-Key".into(),
                value: "secret-key".into(),
            }
            .header_pair(),
            Some(("X-API-Key".into(), "secret-key".into()))
        );
        // Header injection attempts are rejected.
        assert_eq!(
            SourceAuth::Header {
                name: "X-Bad:Header".into(),
                value: "ok".into(),
            }
            .header_pair(),
            None
        );
        assert_eq!(
            SourceAuth::Bearer {
                token: "bad\r\nX-Injected: 1".into(),
            }
            .header_pair(),
            None
        );
    }

    #[test]
    fn parses_kanso_v1_and_opds_auth_challenges_and_blocks_unsafe_schemes() {
        let v1 = parse_auth_challenge(
            br#"{"error":"auth_required","message":"Complete login in browser","login_url":"/setup"}"#,
            "http://127.0.0.1:8787/browse",
        )
        .unwrap();
        assert_eq!(v1.message.as_deref(), Some("Complete login in browser"));
        assert_eq!(v1.login_url.as_deref(), Some("http://127.0.0.1:8787/setup"));

        let opds = parse_auth_challenge(
            br#"{"title":"Sign in required","links":[{"rel":"authenticate","href":"https://library.example/login"}]}"#,
            "https://library.example/opds",
        )
        .unwrap();
        assert_eq!(opds.message.as_deref(), Some("Sign in required"));
        assert_eq!(
            opds.login_url.as_deref(),
            Some("https://library.example/login")
        );

        let unsafe_scheme = parse_auth_challenge(
            br#"{"message":"Auth","login_url":"javascript:alert(1)"}"#,
            "https://library.example/opds",
        )
        .unwrap();
        assert_eq!(unsafe_scheme.login_url, None);
    }

    #[test]
    fn builtin_presets_are_valid_opds_sources() {
        let presets = builtin_presets();
        assert!(presets.len() >= 3);
        assert!(presets.iter().all(|preset| {
            preset.builtin && preset.kind == SourceKind::Opds && preset.search_template.is_some()
        }));
    }
}
