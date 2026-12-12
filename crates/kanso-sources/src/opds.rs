//! OPDS 1.2 (Atom/XML) and OPDS 2.0 (JSON) catalog parsers.

use quick_xml::Reader;
use quick_xml::events::Event;
use serde::Deserialize;

use crate::url::resolve;
use crate::{
    AcquisitionLink, CatalogEntry, EntryKind, FeedPage, SourceError, supported_media_format,
};

/// Parses an OPDS 1.2 Atom XML feed.
pub fn parse_opds1_xml(body: &[u8], base_url: &str) -> Result<FeedPage, SourceError> {
    let xml = String::from_utf8_lossy(body);
    let mut reader = Reader::from_str(&xml);
    reader.config_mut().trim_text(true);

    let mut page = FeedPage::default();
    let mut in_entry = false;
    let mut in_author = false;
    let mut summary_depth: usize = 0;
    let mut summary_locked = false;
    let mut current_tag = String::new();
    let mut entry_builder = EntryBuilder::default();

    loop {
        match reader.read_event() {
            Ok(Event::Start(event)) => {
                let name = event.name().local_name().as_ref().to_owned();
                if name == "entry" {
                    in_entry = true;
                    in_author = false;
                    summary_depth = 0;
                    summary_locked = false;
                    entry_builder = EntryBuilder::default();
                } else if in_entry && name == "author" {
                    in_author = true;
                } else if in_entry && matches!(name.as_str(), "summary" | "content") {
                    if summary_depth > 0 {
                        summary_depth += 1;
                    } else if !summary_locked && entry_builder.summary.is_empty() {
                        summary_depth = 1;
                    }
                } else if summary_depth > 0 {
                    summary_depth += 1;
                } else if name == "link" {
                    let link = LinkAttrs::from_event(&event);
                    if in_entry {
                        entry_builder.push_link(link, base_url);
                    } else {
                        apply_feed_link(&mut page, link, base_url);
                    }
                }
                current_tag = name;
            }
            Ok(Event::Empty(event)) => {
                let name = event.name().local_name().as_ref().to_owned();
                if name == "link" && summary_depth == 0 {
                    let link = LinkAttrs::from_event(&event);
                    if in_entry {
                        entry_builder.push_link(link, base_url);
                    } else {
                        apply_feed_link(&mut page, link, base_url);
                    }
                }
            }
            Ok(Event::Text(event)) => {
                let text = unescape_xml(event.as_ref());
                if text.is_empty() {
                    continue;
                }
                if in_entry {
                    if summary_depth > 0 {
                        let cleaned = strip_tags(&text);
                        if !cleaned.is_empty() {
                            if !entry_builder.summary.is_empty() {
                                entry_builder.summary.push(' ');
                            }
                            entry_builder.summary.push_str(&cleaned);
                        }
                    } else {
                        match current_tag.as_str() {
                            "id" if !in_author => entry_builder.id.push_str(&text),
                            "title" if !in_author => entry_builder.title.push_str(&text),
                            "name" if in_author => {
                                if !entry_builder.authors.is_empty() {
                                    entry_builder.authors.push_str(", ");
                                }
                                entry_builder.authors.push_str(&text);
                            }
                            _ => {}
                        }
                    }
                } else if current_tag == "title" {
                    page.title.push_str(&text);
                }
            }
            Ok(Event::CData(event)) => {
                let text = event.as_ref();
                if in_entry && summary_depth > 0 {
                    let cleaned = strip_tags(text);
                    if !cleaned.is_empty() {
                        if !entry_builder.summary.is_empty() {
                            entry_builder.summary.push(' ');
                        }
                        entry_builder.summary.push_str(&cleaned);
                    }
                }
            }
            Ok(Event::End(event)) => {
                let qname = event.name();
                let name = qname.local_name();
                if name.as_ref() == "entry" {
                    if let Some(entry) = std::mem::take(&mut entry_builder).finish() {
                        page.entries.push(entry);
                    }
                    in_entry = false;
                    in_author = false;
                    summary_depth = 0;
                    summary_locked = false;
                } else if summary_depth > 0 {
                    summary_depth -= 1;
                    if summary_depth == 0 && !entry_builder.summary.is_empty() {
                        summary_locked = true;
                    }
                } else if name.as_ref() == "author" {
                    in_author = false;
                }
                current_tag.clear();
            }
            Ok(Event::Eof) => break,
            Err(error) => return Err(SourceError::Xml(error.to_string())),
            _ => {}
        }
    }

    Ok(page)
}

/// Extracts an OPDS search URL template from an OpenSearch XML document.
pub fn parse_opensearch_xml(body: &[u8], base_url: &str) -> Option<String> {
    let xml = String::from_utf8_lossy(body);
    let mut reader = Reader::from_str(&xml);
    let mut fallback = None;

    loop {
        match reader.read_event() {
            Ok(Event::Start(event) | Event::Empty(event)) => {
                if event.name().local_name().as_ref() == "Url" {
                    let mut template = None;
                    let mut media_type = String::new();
                    for attr in event.attributes().flatten() {
                        let key = attr.key.local_name();
                        let value = unescape_xml(attr.value.as_ref());
                        match key.as_ref() {
                            "template" => template = Some(value),
                            "type" => media_type = value.to_ascii_lowercase(),
                            _ => {}
                        }
                    }
                    if let Some(template) = template {
                        let resolved = resolve(base_url, &template);
                        if media_type.contains("atom+xml") || media_type.contains("opds") {
                            return Some(resolved);
                        }
                        if fallback.is_none() {
                            fallback = Some(resolved);
                        }
                    }
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    fallback
}

/// Parses an OPDS 2.0 JSON feed (`application/opds+json`).
pub fn parse_opds2_json(body: &[u8], base_url: &str) -> Result<FeedPage, SourceError> {
    #[derive(Deserialize)]
    struct Opds2Feed {
        #[serde(default)]
        metadata: Opds2Metadata,
        #[serde(default)]
        links: Vec<Opds2Link>,
        #[serde(default)]
        navigation: Vec<Opds2Link>,
        #[serde(default)]
        publications: Vec<Opds2Publication>,
    }

    #[derive(Default, Deserialize)]
    struct Opds2Metadata {
        #[serde(default)]
        title: Option<serde_json::Value>,
        #[serde(default)]
        author: Option<serde_json::Value>,
        #[serde(default)]
        description: Option<String>,
        #[serde(default)]
        identifier: Option<String>,
    }

    #[derive(Deserialize)]
    struct Opds2Link {
        href: String,
        #[serde(default)]
        title: Option<String>,
        #[serde(default, rename = "type")]
        media_type: Option<String>,
        #[serde(default)]
        rel: Option<serde_json::Value>,
        #[serde(default)]
        templated: bool,
    }

    #[derive(Deserialize)]
    struct Opds2Publication {
        #[serde(default)]
        metadata: Opds2Metadata,
        #[serde(default)]
        links: Vec<Opds2Link>,
        #[serde(default)]
        images: Vec<Opds2Link>,
    }

    let feed: Opds2Feed = serde_json::from_slice(body)?;
    let mut page = FeedPage {
        title: json_localized_text(feed.metadata.title.as_ref()).unwrap_or_default(),
        ..FeedPage::default()
    };

    for link in &feed.links {
        let href = resolve(base_url, &link.href);
        if link_has_rel(link.rel.as_ref(), "search") {
            if link.templated || href.contains('{') {
                page.search_template = Some(href.replace("{query}", "{searchTerms}"));
            } else {
                page.opensearch_url = Some(href);
            }
        } else if link_has_rel(link.rel.as_ref(), "next") {
            page.next_url = Some(href);
        }
    }

    for nav in feed.navigation {
        let href = resolve(base_url, &nav.href);
        let title = nav.title.unwrap_or_else(|| href.clone());
        page.entries.push(CatalogEntry {
            id: href.clone(),
            title,
            author: None,
            summary: None,
            cover_url: None,
            kind: EntryKind::Navigation { href },
        });
    }

    for (index, pub_item) in feed.publications.into_iter().enumerate() {
        let title = json_localized_text(pub_item.metadata.title.as_ref())
            .unwrap_or_else(|| format!("Book {}", index + 1));
        let author = extract_opds2_author(pub_item.metadata.author.as_ref());
        let cover_url = pub_item
            .images
            .first()
            .map(|img| resolve(base_url, &img.href));
        let mut links = Vec::new();
        for link in pub_item.links {
            let Some(media_type) = link.media_type else {
                continue;
            };
            if let Some(format_label) = supported_media_format(&media_type) {
                links.push(AcquisitionLink {
                    href: resolve(base_url, &link.href),
                    media_type,
                    format_label: format_label.to_owned(),
                });
            }
        }
        if links.is_empty() {
            continue;
        }
        let id = pub_item
            .metadata
            .identifier
            .unwrap_or_else(|| links[0].href.clone());
        page.entries.push(CatalogEntry {
            id,
            title,
            author,
            summary: pub_item.metadata.description,
            cover_url,
            kind: EntryKind::Acquisition { links },
        });
    }

    Ok(page)
}

fn json_localized_text(value: Option<&serde_json::Value>) -> Option<String> {
    match value? {
        serde_json::Value::String(s) => Some(s.clone()),
        serde_json::Value::Object(map) => map.values().find_map(|v| v.as_str().map(str::to_owned)),
        _ => None,
    }
}

fn extract_opds2_author(value: Option<&serde_json::Value>) -> Option<String> {
    match value? {
        serde_json::Value::String(s) => Some(s.clone()),
        serde_json::Value::Object(map) => json_localized_text(map.get("name")),
        serde_json::Value::Array(items) => {
            let names: Vec<String> = items
                .iter()
                .filter_map(|item| extract_opds2_author(Some(item)))
                .collect();
            (!names.is_empty()).then(|| names.join(", "))
        }
        _ => None,
    }
}

fn link_has_rel(rel: Option<&serde_json::Value>, target: &str) -> bool {
    match rel {
        Some(serde_json::Value::String(s)) => s == target,
        Some(serde_json::Value::Array(arr)) => arr.iter().any(|v| v.as_str() == Some(target)),
        _ => false,
    }
}

#[derive(Default)]
struct LinkAttrs {
    rel: String,
    href: String,
    media_type: String,
}

impl LinkAttrs {
    fn from_event(event: &quick_xml::events::BytesStart<'_>) -> Self {
        let mut attrs = Self::default();
        for attr in event.attributes().flatten() {
            let key = attr.key.local_name();
            let value = unescape_xml(attr.value.as_ref());
            match key.as_ref() {
                "rel" => attrs.rel = value.to_ascii_lowercase(),
                "href" => attrs.href = value,
                "type" => attrs.media_type = value.to_ascii_lowercase(),
                _ => {}
            }
        }
        attrs
    }
}

fn apply_feed_link(page: &mut FeedPage, link: LinkAttrs, base_url: &str) {
    if link.href.is_empty() {
        return;
    }
    let href = resolve(base_url, &link.href);
    if link.rel == "search" {
        if href.contains("{searchTerms}") {
            page.search_template = Some(href);
        } else if link.media_type.contains("opensearchdescription") || page.opensearch_url.is_none()
        {
            page.opensearch_url = Some(href);
        }
    } else if link.rel == "next" {
        page.next_url = Some(href);
    }
}

#[derive(Default)]
struct EntryBuilder {
    id: String,
    title: String,
    authors: String,
    summary: String,
    cover_url: Option<String>,
    acquisitions: Vec<AcquisitionLink>,
    nav_href: Option<String>,
}

impl EntryBuilder {
    fn push_link(&mut self, link: LinkAttrs, base_url: &str) {
        if link.href.is_empty() {
            return;
        }
        let href = resolve(base_url, &link.href);
        if link.rel.contains("image") || link.rel.contains("thumbnail") {
            let trimmed = link.href.trim();
            if !trimmed.starts_with("data:")
                && (self.cover_url.is_none() || link.rel.contains("thumbnail"))
            {
                self.cover_url = Some(href);
            }
            return;
        }
        if link.rel.contains("acquisition") {
            if let Some(format_label) = supported_media_format(&link.media_type) {
                self.acquisitions.push(AcquisitionLink {
                    href,
                    media_type: link.media_type,
                    format_label: format_label.to_owned(),
                });
            }
            return;
        }
        if self.nav_href.is_none()
            && (link.media_type.contains("atom+xml")
                || link.media_type.contains("opds")
                || link.rel == "subsection"
                || link.rel.is_empty())
        {
            self.nav_href = Some(href);
        }
    }

    fn finish(self) -> Option<CatalogEntry> {
        let title = self.title.trim().to_owned();
        if title.is_empty() {
            return None;
        }
        let kind = if !self.acquisitions.is_empty() {
            EntryKind::Acquisition {
                links: self.acquisitions,
            }
        } else {
            EntryKind::Navigation {
                href: self.nav_href?,
            }
        };
        let id = if self.id.trim().is_empty() {
            title.clone()
        } else {
            self.id.trim().to_owned()
        };
        let author = (!self.authors.trim().is_empty()).then(|| self.authors.trim().to_owned());
        let summary = (!self.summary.trim().is_empty()).then(|| self.summary.trim().to_owned());
        Some(CatalogEntry {
            id,
            title,
            author,
            summary,
            cover_url: self.cover_url,
            kind,
        })
    }
}

fn unescape_xml(input: &str) -> String {
    input
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
}

fn strip_tags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut inside = false;
    for ch in input.chars() {
        match ch {
            '<' => inside = true,
            '>' => inside = false,
            _ if !inside => out.push(ch),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_opds1_acquisition_and_navigation_feed() {
        let xml = br#"<?xml version="1.0" encoding="utf-8"?>
        <feed xmlns="http://www.w3.org/2005/Atom">
          <title>Standard Ebooks</title>
          <link rel="search" type="application/opensearchdescription+xml" href="/feeds/opds/opensearch.xml"/>
          <link rel="next" href="/feeds/opds/all?page=2"/>
          <entry>
            <id>urn:uuid:nav-1</id>
            <title>Newest Releases</title>
            <link rel="subsection" type="application/atom+xml;profile=opds-catalog" href="/feeds/opds/new-releases"/>
          </entry>
          <entry>
            <id>urn:uuid:book-1</id>
            <title>Pride and Prejudice</title>
            <author><name>Jane Austen</name></author>
            <summary>A classic novel of manners.</summary>
            <link rel="http://opds-spec.org/image/thumbnail" type="image/jpeg" href="/covers/pnp.jpg"/>
            <link rel="http://opds-spec.org/acquisition" type="application/epub+zip" href="/ebooks/pnp.epub"/>
          </entry>
        </feed>"#;
        let feed = parse_opds1_xml(xml, "https://standardebooks.org/feeds/opds").unwrap();
        assert_eq!(feed.title, "Standard Ebooks");
        assert_eq!(
            feed.opensearch_url.as_deref(),
            Some("https://standardebooks.org/feeds/opds/opensearch.xml")
        );
        assert_eq!(
            feed.next_url.as_deref(),
            Some("https://standardebooks.org/feeds/opds/all?page=2")
        );
        assert_eq!(feed.entries.len(), 2);
        assert!(matches!(feed.entries[0].kind, EntryKind::Navigation { .. }));
        match &feed.entries[1].kind {
            EntryKind::Acquisition { links } => {
                assert_eq!(links.len(), 1);
                assert_eq!(links[0].format_label, "EPUB");
                assert_eq!(links[0].href, "https://standardebooks.org/ebooks/pnp.epub");
            }
            other => panic!("expected acquisition, got {other:?}"),
        }
        assert_eq!(feed.entries[1].author.as_deref(), Some("Jane Austen"));
        assert_eq!(
            feed.entries[1].cover_url.as_deref(),
            Some("https://standardebooks.org/covers/pnp.jpg")
        );
    }

    #[test]
    fn parses_xhtml_content_and_ignores_data_uri_thumbnails() {
        let xml = br#"<?xml version="1.0" encoding="utf-8"?>
        <feed xmlns="http://www.w3.org/2005/Atom">
          <title>Project Gutenberg</title>
          <entry>
            <id>urn:gutenberg:1342:2</id>
            <title>Pride and Prejudice</title>
            <author><name>Austen, Jane</name></author>
            <content type="xhtml">
              <div xmlns="http://www.w3.org/1999/xhtml">
                <p>This edition had all images removed.</p>
              </div>
            </content>
            <link rel="http://opds-spec.org/image/thumbnail" type="image/png" href="data:image/png;base64,AAAA"/>
            <link rel="http://opds-spec.org/acquisition" type="application/epub+zip" href="/ebooks/1342.epub.noimages"/>
          </entry>
        </feed>"#;
        let feed = parse_opds1_xml(xml, "https://www.gutenberg.org/ebooks/1342.opds").unwrap();
        assert_eq!(feed.entries.len(), 1);
        assert_eq!(
            feed.entries[0].summary.as_deref(),
            Some("This edition had all images removed.")
        );
        assert_eq!(feed.entries[0].cover_url, None);
    }

    #[test]
    fn parses_opensearch_xml_template() {
        let xml = br#"<?xml version="1.0" encoding="UTF-8"?>
        <OpenSearchDescription xmlns="http://a9.com/-/spec/opensearch/1.1/">
          <Url type="application/atom+xml;profile=opds-catalog" template="/search?q={searchTerms}"/>
        </OpenSearchDescription>"#;
        let tpl = parse_opensearch_xml(xml, "https://standardebooks.org/feeds/opds/opensearch.xml");
        assert_eq!(
            tpl.as_deref(),
            Some("https://standardebooks.org/search?q={searchTerms}")
        );
    }

    #[test]
    fn parses_opds2_json_publications_and_navigation() {
        let json = br#"{
          "metadata": { "title": "My Komga Library" },
          "links": [
            { "rel": "search", "href": "/opds/v2/search?query={query}", "templated": true }
          ],
          "navigation": [
            { "title": "Manga Series", "href": "/opds/v2/series" }
          ],
          "publications": [
            {
              "metadata": {
                "identifier": "komga:42",
                "title": "Vol. 1",
                "author": { "name": "Demo Artist" }
              },
              "images": [{ "href": "/api/v1/books/42/thumbnail" }],
              "links": [
                { "href": "/api/v1/books/42/file", "type": "application/vnd.comicbook+zip" }
              ]
            }
          ]
        }"#;
        let feed = parse_opds2_json(json, "http://127.0.0.1:25600/opds/v2/catalog").unwrap();
        assert_eq!(feed.title, "My Komga Library");
        assert_eq!(
            feed.search_template.as_deref(),
            Some("http://127.0.0.1:25600/opds/v2/search?query={searchTerms}")
        );
        assert_eq!(feed.entries.len(), 2);
        match &feed.entries[1].kind {
            EntryKind::Acquisition { links } => {
                assert_eq!(links[0].format_label, "CBZ");
                assert_eq!(links[0].href, "http://127.0.0.1:25600/api/v1/books/42/file");
            }
            other => panic!("expected acquisition, got {other:?}"),
        }
    }
}
