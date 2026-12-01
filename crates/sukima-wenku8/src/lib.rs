//! Wenku8, as a source of books.
//!
//! The crate knows the site's URLs and how to read the pages it serves; it
//! does not fetch anything. The app fetches with NSH's network stack (which
//! applies the app's `network` capability) and hands the HTML to the parsers
//! here, so the parsing is testable without a network and the transport
//! stays replaceable.
//!
//! Only the parts Sukima needs are read: a book's title, author and cover,
//! its chapter list, and a chapter's text.

use std::fmt;

/// Where Wenku8 is served.
pub const DEFAULT_BASE: &str = "https://www.wenku8.net";

/// A book's id in `https://www.wenku8.net/book/<id>.htm`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BookId(pub u32);

impl fmt::Display for BookId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl From<u32> for BookId {
    fn from(id: u32) -> Self {
        Self(id)
    }
}

/// The Wenku8 site at a base address.
#[derive(Debug, Clone)]
pub struct Wenku8 {
    base: String,
}

impl Default for Wenku8 {
    fn default() -> Self {
        Self::new(DEFAULT_BASE)
    }
}

impl Wenku8 {
    /// The site at `base`, without its trailing slash.
    pub fn new(base: impl Into<String>) -> Self {
        let mut base = base.into();
        while base.ends_with('/') {
            base.pop();
        }
        Self { base }
    }

    /// The base address.
    pub fn base(&self) -> &str {
        &self.base
    }

    /// A book's page, where its metadata is.
    pub fn book_url(&self, id: BookId) -> String {
        format!("{}/book/{}.htm", self.base, id.0)
    }

    /// A chapter's page, as the catalog named it.
    pub fn chapter_url<'a>(&self, chapter: &'a ChapterRef) -> &'a str {
        &chapter.url
    }
}

/// A book's metadata, as its page shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BookInfo {
    /// The title.
    pub title: String,
    /// The author, when the page names one.
    pub author: Option<String>,
    /// The cover's absolute URL.
    pub cover: Option<String>,
}

/// One entry of a book's catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChapterRef {
    /// The chapter's heading, as the catalog spells it.
    pub title: String,
    /// The chapter's absolute URL.
    pub url: String,
}

/// Reads a book's page.
pub fn parse_book(html: &str, page_url: &str) -> BookInfo {
    let title = element_text_by_id(html, "title")
        .or_else(|| element_text(html, "title"))
        .map(|title| trim_site_suffix(&title))
        .unwrap_or_default();
    let text = text_with_breaks(html);
    let author = find_after(&text, "作者")
        .map(|author| author.trim().to_owned())
        .filter(|author| !author.is_empty());
    let cover = first_image(html).map(|src| resolve_url(page_url, &src));
    BookInfo {
        title,
        author,
        cover,
    }
}

/// Reads a book's catalog page: every chapter link, in the page's order.
///
/// The catalog's markup has changed before, so this reads the links rather
/// than a table: any anchor to a `.htm` page that is not the book's own page
/// is a chapter, in the order the page lists them.
pub fn parse_catalog(html: &str, page_url: &str) -> Vec<ChapterRef> {
    let mut chapters: Vec<ChapterRef> = Vec::new();
    let mut rest = html;
    while let Some(start) = find_ascii_case_insensitive(rest, "<a ") {
        let after = &rest[start..];
        let Some(end) = after.find('>') else {
            break;
        };
        let tag = &after[..end];
        let text_start = end + 1;
        let Some(close) = after[text_start..].find("</a>") else {
            break;
        };
        let inner = &after[text_start..text_start + close];
        rest = &after[text_start + close + 4..];

        let Some(href) = attribute(tag, "href") else {
            continue;
        };
        if !href.contains(".htm") || href.contains("/book/") || href.starts_with('#') {
            continue;
        }
        let title = collapse(&strip_tags(inner));
        if title.is_empty() {
            continue;
        }
        let url = resolve_url(page_url, &href);
        if chapters.last().is_some_and(|chapter| chapter.url == url) {
            continue;
        }
        chapters.push(ChapterRef { title, url });
    }
    chapters
}

/// Reads a chapter page's text: paragraphs separated by `\n`.
///
/// The text lives in `<div id="content">`; a page without it has no text.
pub fn parse_chapter(html: &str) -> Option<String> {
    let content = element_inner_by_id(html, "content").unwrap_or(html);
    let text = text_with_breaks(content);
    let text = collapse_lines(&text);
    (!text.is_empty()).then_some(text)
}

/// The inner HTML of the element with `id`.
fn element_inner_by_id<'a>(html: &'a str, id: &str) -> Option<&'a str> {
    let mut rest = html;
    while let Some(start) = find_ascii_case_insensitive(rest, "<div") {
        let after = &rest[start..];
        let end = after.find('>')?;
        let tag = &after[..end];
        if attribute(tag, "id").is_some_and(|value| value.eq_ignore_ascii_case(id)) {
            let inner = &after[end + 1..];
            let close = find_ascii_case_insensitive(inner, "</div>")?;
            return Some(&inner[..close]);
        }
        rest = &after[end + 1..];
    }
    None
}

/// The text of the element with `id`.
fn element_text_by_id(html: &str, id: &str) -> Option<String> {
    element_inner_by_id(html, id).map(|inner| collapse(&text_with_breaks(inner)))
}

/// The text of the first element named `tag`.
fn element_text(html: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}");
    let start = find_ascii_case_insensitive(html, &open)?;
    let after = &html[start..];
    let end = after.find('>')?;
    let inner = &after[end + 1..];
    let close = format!("</{tag}>");
    let close = find_ascii_case_insensitive(inner, &close)?;
    Some(collapse(&text_with_breaks(&inner[..close])))
}

/// The `src` of the first `<img>` in `html`.
fn first_image(html: &str) -> Option<String> {
    let start = find_ascii_case_insensitive(html, "<img")?;
    let after = &html[start..];
    let end = after.find('>')?;
    attribute(&after[..end], "src")
}

/// The value of the `name` attribute in `tag`.
fn attribute(tag: &str, name: &str) -> Option<String> {
    let mut rest = tag;
    loop {
        let index = find_ascii_case_insensitive(rest, name)?;
        let before_ok = rest[..index]
            .chars()
            .next_back()
            .is_none_or(|character| character.is_whitespace());
        let after = &rest[index + name.len()..];
        let after = after.trim_start();
        if before_ok && after.starts_with('=') {
            let value = after[1..].trim_start();
            let quote = value.chars().next()?;
            if quote == '"' || quote == '\'' {
                let value = &value[1..];
                let end = value.find(quote)?;
                return Some(unescape(&value[..end]));
            }
            let end = value
                .find(|character: char| character.is_whitespace() || character == '>')
                .unwrap_or(value.len());
            return Some(unescape(&value[..end]));
        }
        rest = &rest[index + name.len()..];
    }
}

/// `text` with tags removed, but its lines kept.
fn text_with_breaks(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        out.push_str(&unescape(&rest[..start]));
        let after = &rest[start..];
        let Some(end) = after.find('>') else {
            break;
        };
        let tag = after[1..end]
            .trim_start_matches('/')
            .trim()
            .to_ascii_lowercase();
        if tag.starts_with("br") || tag.starts_with("p") || tag.starts_with("div") {
            out.push('\n');
        }
        rest = &after[end + 1..];
    }
    out.push_str(&unescape(rest));
    out
}

/// `html` as one line with its tags removed.
fn strip_tags(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        let Some(end) = rest[start..].find('>') else {
            break;
        };
        rest = &rest[start + end + 1..];
    }
    out.push_str(rest);
    unescape(&out)
}

/// The words of `text` after `label` and a colon, up to the line's end.
fn find_after(text: &str, label: &str) -> Option<String> {
    let start = text.find(label)? + label.len();
    let rest = text[start..].trim_start();
    let rest = rest.strip_prefix(['：', ':']).unwrap_or(rest).trim_start();
    let end = rest.find(['\n', '<']).unwrap_or(rest.len());
    Some(collapse(&rest[..end]))
}

/// Collapses runs of whitespace in `text`.
fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Collapses spaces within lines, drops blank lines at the ends and keeps at
/// most one empty line between paragraphs.
fn collapse_lines(text: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    for line in text.replace("\r\n", "\n").replace('\r', "\n").split('\n') {
        let line = collapse(line);
        if line.is_empty() {
            if lines.last().is_some_and(String::is_empty) {
                continue;
            }
            lines.push(String::new());
        } else {
            lines.push(line);
        }
    }
    while lines.first().is_some_and(String::is_empty) {
        lines.remove(0);
    }
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    lines.join("\n")
}

/// Removes the site's name from a page title.
fn trim_site_suffix(title: &str) -> String {
    let title = title.trim();
    for suffix in [" - 文库8", "_文库8", " - 文庫8", "｜文库8"] {
        if let Some(stripped) = title.strip_suffix(suffix) {
            return stripped.trim().to_owned();
        }
    }
    title.to_owned()
}

/// Decodes the entities a Wenku8 page uses.
fn unescape(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        let after = &rest[start..];
        let Some(end) = after.find(';').filter(|end| *end <= 10) else {
            out.push('&');
            rest = &after[1..];
            continue;
        };
        let name = &after[1..end];
        let character = match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" | "#39" => Some('\''),
            "nbsp" => Some(' '),
            "hellip" => Some('…'),
            "mdash" => Some('—'),
            "ldquo" => Some('“'),
            "rdquo" => Some('”'),
            other => other
                .strip_prefix('#')
                .and_then(|number| {
                    number.strip_prefix(['x', 'X']).map_or_else(
                        || number.parse::<u32>().ok(),
                        |hex| u32::from_str_radix(hex, 16).ok(),
                    )
                })
                .and_then(char::from_u32),
        };
        if let Some(character) = character {
            out.push(character);
            rest = &after[end + 1..];
        } else {
            out.push('&');
            rest = &after[1..];
        }
    }
    out.push_str(rest);
    out
}

/// Finds `needle` in `haystack`, ignoring ASCII case, answering the byte
/// offset of the match in `haystack`.
fn find_ascii_case_insensitive(haystack: &str, needle: &str) -> Option<usize> {
    let haystack = haystack.as_bytes();
    let needle = needle.as_bytes();
    if needle.is_empty() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|window| window.eq_ignore_ascii_case(needle))
}

/// `href` as an absolute URL on the page's site.
fn resolve_url(page_url: &str, href: &str) -> String {
    let href = href.trim();
    if href.starts_with("http://") || href.starts_with("https://") {
        return href.to_owned();
    }
    let scheme_end = page_url.find("://").map_or(0, |index| index + 3);
    let origin_end = page_url[scheme_end..]
        .find('/')
        .map_or(page_url.len(), |index| scheme_end + index);
    let origin = &page_url[..origin_end];
    if let Some(rest) = href.strip_prefix("//") {
        let scheme = page_url.split("://").next().unwrap_or("https");
        return format!("{scheme}://{rest}");
    }
    if href.starts_with('/') {
        return format!("{origin}{href}");
    }
    let directory = page_url
        .rsplit_once('/')
        .map_or(page_url, |(directory, _)| directory);
    format!("{directory}/{href}")
}

#[cfg(test)]
mod tests {
    use super::*;

    const CATALOG: &str = r#"
        <html><body>
        <div id="title">测试小说</div>
        <table>
          <tr><td class="vcss"><a href="/novel/1/1234/1001.htm">第一章 开始</a></td></tr>
          <tr><td class="vcss"><a href='/novel/1/1234/1002.htm'>第二章 继续</a></td></tr>
          <tr><td class="vcss"><a href="/book/1234.htm">返回</a></td></tr>
        </table>
        </body></html>"#;

    #[test]
    fn catalog_links_become_chapters() {
        let chapters = parse_catalog(CATALOG, "https://www.wenku8.net/novel/1/1234/");
        let titles: Vec<&str> = chapters
            .iter()
            .map(|chapter| chapter.title.as_str())
            .collect();
        assert_eq!(titles, ["第一章 开始", "第二章 继续"]);
        assert_eq!(
            chapters[0].url,
            "https://www.wenku8.net/novel/1/1234/1001.htm"
        );
    }

    #[test]
    fn chapter_text_keeps_paragraphs() {
        let html = r#"<html><body><div id="content">第一段<br /><br />第二段 &amp; 更多<br>第三段</div></body></html>"#;
        assert_eq!(
            parse_chapter(html).unwrap(),
            "第一段\n\n第二段 & 更多\n第三段"
        );
    }

    #[test]
    fn a_chapter_without_content_is_empty() {
        assert_eq!(
            parse_chapter("<html><body>没有正文</body></html>").as_deref(),
            Some("没有正文")
        );
        assert_eq!(parse_chapter("<html><body>   </body></html>"), None);
    }

    #[test]
    fn book_metadata_is_read() {
        let html = r#"<html><head><title>测试小说 - 文库8</title></head><body>
            <div id="title">测试小说</div>
            <div id="info">作者：某人<br>状态：连载</div>
            <div id="pic"><img src="https://img.example/cover.jpg" /></div>
            </body></html>"#;
        let info = parse_book(html, "https://www.wenku8.net/book/1234.htm");
        assert_eq!(info.title, "测试小说");
        assert_eq!(info.author.as_deref(), Some("某人"));
        assert_eq!(info.cover.as_deref(), Some("https://img.example/cover.jpg"));
    }

    #[test]
    fn urls_resolve() {
        assert_eq!(
            resolve_url("https://a.example/b/c.htm", "d.htm"),
            "https://a.example/b/d.htm"
        );
        assert_eq!(
            resolve_url("https://a.example/b/c.htm", "/x/y.htm"),
            "https://a.example/x/y.htm"
        );
        assert_eq!(
            resolve_url("https://a.example/b/c.htm", "//cdn.example/i.jpg"),
            "https://cdn.example/i.jpg"
        );
    }
}
