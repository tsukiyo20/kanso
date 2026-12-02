//! Wenku8, as a source of books.
//!
//! The crate knows the site's URLs and how to read the pages it serves; it
//! does not fetch anything. The app fetches with NSH's network stack (which
//! applies the app's `network` capability) and hands the HTML to the parsers
//! here, so the parsing is testable without a network and the transport
//! stays replaceable.
//!
//! Only the parts Sukima needs are read: a book's title, author and cover,
//! the address of its catalog, its chapter list, and a chapter's text. Page
//! bytes are decoded here too, because Wenku8 serves GBK and the transport
//! only deals in bytes.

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

/// Reads the book id out of what a reader pasted: the number itself, a
/// `book/<id>.htm` address, or a catalog or chapter address under
/// `novel/<class>/<id>/`.
pub fn parse_book_id(input: &str) -> Option<BookId> {
    let input = input.trim();
    let path = input
        .split(['?', '#'])
        .next()
        .unwrap_or(input)
        .trim_end_matches('/');
    let segments: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    let number = if let Some(index) = segments
        .iter()
        .position(|part| part.eq_ignore_ascii_case("book"))
    {
        segments.get(index + 1)?
    } else if let Some(index) = segments
        .iter()
        .position(|part| part.eq_ignore_ascii_case("novel"))
    {
        segments.get(index + 2)?
    } else {
        path
    };
    let number = number
        .strip_suffix(".htm")
        .or_else(|| number.strip_suffix(".html"))
        .unwrap_or(number);
    let id = number.parse::<u32>().ok()?;
    (id > 0).then_some(BookId(id))
}

/// Decodes a Wenku8 page. Its markup names the encoding (GBK, GB2312 or,
/// rarely, Big5); a page that does not say is read as GB18030, which
/// covers both GBK and GB2312.
pub fn decode_page(bytes: &[u8]) -> String {
    let encoding = if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        encoding_rs::UTF_8
    } else {
        page_encoding(bytes).unwrap_or(encoding_rs::GB18030)
    };
    encoding.decode(bytes).0.into_owned()
}

/// The encoding named by the page's first few kilobytes.
fn page_encoding(bytes: &[u8]) -> Option<&'static encoding_rs::Encoding> {
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]).to_ascii_lowercase();
    let start = head.find("charset=")? + "charset=".len();
    let name: String = head[start..]
        .trim_start_matches(['"', '\'', ' '])
        .chars()
        .take_while(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_'))
        .collect();
    match name.as_str() {
        "gbk" | "gb2312" | "gb18030" | "x-gbk" => Some(encoding_rs::GB18030),
        "big5" | "big-5" => Some(encoding_rs::BIG5),
        "utf-8" | "utf8" => Some(encoding_rs::UTF_8),
        _ => None,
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
    /// The chapter list's absolute URL, when the page links to it.
    pub catalog: Option<String>,
}

/// One entry of a book's catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChapterRef {
    /// The chapter's heading, as the catalog spells it.
    pub title: String,
    /// The chapter's absolute URL.
    pub url: String,
}

/// A chapter page: its text, and the illustrations it holds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChapterPage {
    /// The chapter's text, when it has any.
    pub text: Option<String>,
    /// The chapter's illustrations, in page order.
    pub images: Vec<String>,
}

/// Reads a chapter page into its text and illustrations.
pub fn parse_chapter_page(html: &str, page_url: &str) -> ChapterPage {
    ChapterPage {
        text: parse_chapter(html),
        images: chapter_images(html, page_url),
    }
}

/// The illustration URLs inside a chapter's content element.
///
/// Wenku8's illustration chapters put one image in each `divimage`, and mark
/// the images `imagecontent`; that class is what tells them apart from the
/// site's chrome and advertisements on other pages.
fn chapter_images(html: &str, page_url: &str) -> Vec<String> {
    let content = element_inner_by_id(html, "content").unwrap_or(html);
    let mut found = Vec::new();
    let mut rest = content;
    while let Some(start) = find_ascii_case_insensitive(rest, "<img") {
        let after = &rest[start..];
        let Some(end) = after.find('>') else {
            break;
        };
        let tag = &after[..end];
        rest = &after[end + 1..];
        if !attribute(tag, "class").is_some_and(|class| class.contains("imagecontent")) {
            continue;
        }
        let Some(src) = attribute(tag, "src") else {
            continue;
        };
        let url = resolve_url(page_url, &src);
        if !found.contains(&url) {
            found.push(url);
        }
    }
    found
}

/// Reads a book's page.
pub fn parse_book(html: &str, page_url: &str) -> BookInfo {
    let content = element_inner_by_id(html, "content").unwrap_or(html);
    let title = element_text_by_id(html, "title")
        .or_else(|| {
            element_text(html, "title")
                .map(|title| trim_site_suffix(&title))
                .map(|title| page_title(&title))
        })
        .unwrap_or_default();
    let text = text_with_breaks(content);
    let author = find_after(&text, "作者")
        .map(|author| author.trim().to_owned())
        .filter(|author| !author.is_empty());
    let cover = images(content)
        .find(|src| is_cover(src))
        .map(|src| resolve_url(page_url, &src))
        .map(|url| secure_url(&url));
    let catalog = catalog_link(html, page_url);
    BookInfo {
        title,
        author,
        cover,
        catalog,
    }
}

/// Reads a book's catalog page: every chapter link, in the page's order.
///
/// The catalog's markup has changed before, so this reads the links rather
/// than a table: any anchor to a `.htm` page that is not the book's own page
/// is a chapter, in the order the page lists them.
pub fn parse_catalog(html: &str, page_url: &str) -> Vec<ChapterRef> {
    let mut chapters: Vec<ChapterRef> = Vec::new();
    for anchor in anchors(html) {
        let href = &anchor.href;
        if !href.contains(".htm") || href.contains("/book/") || href.starts_with('#') {
            continue;
        }
        if anchor.text.is_empty() {
            continue;
        }
        let url = resolve_url(page_url, href);
        if chapters.last().is_some_and(|chapter| chapter.url == url) {
            continue;
        }
        chapters.push(ChapterRef {
            title: anchor.text,
            url,
        });
    }
    chapters
}

/// Whether a chapter page has the `<div id="content">` a chapter's text
/// lives in. An illustration chapter has one, but no text; a wrong page
/// has neither.
pub fn has_chapter_content(html: &str) -> bool {
    element_inner_by_id(html, "content").is_some()
}

/// Reads a chapter page's text: paragraphs separated by `\n`.
///
/// The text lives in `<div id="content">`; a page without it has no text.
/// Wenku8 wraps its own notices in `<ul id="contentdp">`, which are removed
/// so a reader sees only the chapter.
pub fn parse_chapter(html: &str) -> Option<String> {
    let content = element_inner_by_id(html, "content").unwrap_or(html);
    let content = remove_elements_by_id(content, "ul", "contentdp");
    let content = tighten_breaks(&content);
    let text = text_with_breaks(&content);
    let text = collapse_lines(&text);
    (!text.is_empty()).then_some(text)
}

/// A link's address and its text.
struct Anchor {
    href: String,
    text: String,
}

/// Every link in `html`, in order.
fn anchors(html: &str) -> Vec<Anchor> {
    let mut found = Vec::new();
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
        found.push(Anchor {
            href,
            text: collapse(&strip_tags(inner)),
        });
    }
    found
}

/// The absolute address of the book's chapter list, when it links to one.
fn catalog_link(html: &str, page_url: &str) -> Option<String> {
    anchors(html)
        .into_iter()
        .find(|anchor| {
            anchor.text == "小说目录"
                || (anchor.href.contains("/novel/") && anchor.href.contains("index.htm"))
        })
        .map(|anchor| resolve_url(page_url, &anchor.href))
}

/// Every image's `src` in `html`, in order.
fn images(html: &str) -> impl Iterator<Item = String> + '_ {
    let mut rest = html;
    std::iter::from_fn(move || {
        while let Some(start) = find_ascii_case_insensitive(rest, "<img") {
            let after = &rest[start..];
            let Some(end) = after.find('>') else {
                rest = "";
                return None;
            };
            rest = &after[end + 1..];
            if let Some(src) = attribute(&after[..end], "src") {
                return Some(src);
            }
        }
        None
    })
}

/// Whether an image is a book's cover rather than the site's logo.
fn is_cover(src: &str) -> bool {
    !src.trim().is_empty() && !src.contains("/themes/") && !src.contains("logo")
}

/// Removes the whitespace authors put between a `<br>` and the next line.
///
/// Newlines in HTML are spaces, not paragraph breaks; only the `<br>` tags
/// should decide where a paragraph ends. Without this, formatting newlines
/// after every `<br>` would separate paragraphs twice.
fn tighten_breaks(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(start) = find_ascii_case_insensitive(rest, "<br") {
        out.push_str(&rest[..start]);
        let after = &rest[start..];
        let Some(end) = after.find('>') else {
            out.push_str(after);
            return out;
        };
        out.push_str(&after[..end + 1]);
        rest = after[end + 1..].trim_start_matches([' ', '\t', '\r', '\n']);
    }
    out.push_str(rest);
    out
}

/// The page title's first part: Wenku8 writes `Title - Author - Label -
/// Site`, while a catalog page's `#title` is already just the title.
fn page_title(title: &str) -> String {
    title.split(" - ").next().unwrap_or(title).trim().to_owned()
}

/// The URL with the site's image host switched to HTTPS, which the
/// platform's network stack accepts where it may refuse plain HTTP.
fn secure_url(url: &str) -> String {
    if let Some(rest) = url.strip_prefix("http://") {
        let host = rest.split('/').next().unwrap_or("");
        if host == "img.wenku8.com" || host.ends_with(".wenku8.com") {
            return format!("https://{rest}");
        }
    }
    url.to_owned()
}

/// `html` without every `<tag id="id">…</tag>` element.
fn remove_elements_by_id(html: &str, tag: &str, id: &str) -> String {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(start) = find_ascii_case_insensitive(rest, &open) {
        let after = &rest[start..];
        let Some(end) = after.find('>') else {
            break;
        };
        if attribute(&after[..end], "id").is_some_and(|value| value.eq_ignore_ascii_case(id))
            && let Some(close_at) = find_ascii_case_insensitive(&after[end + 1..], &close)
        {
            out.push_str(&rest[..start]);
            rest = &after[end + 1 + close_at + close.len()..];
            continue;
        }
        out.push_str(&rest[..start + end + 1]);
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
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
            let close = closing_tag(inner, "div")?;
            return Some(&inner[..close]);
        }
        rest = &after[end + 1..];
    }
    None
}

/// Where the element's own closing tag starts in `html`, which begins just
/// after its opening tag: nested elements of the same name are counted.
fn closing_tag(html: &str, tag: &str) -> Option<usize> {
    let open = format!("<{tag}");
    let close = format!("</{tag}");
    let mut depth = 1_usize;
    let mut at = 0_usize;
    while at < html.len() {
        let next_open = find_ascii_case_insensitive(&html[at..], &open)
            .map(|index| at + index)
            .filter(|&index| starts_a_tag(html, index + open.len()));
        let next_close = find_ascii_case_insensitive(&html[at..], &close)
            .map(|index| at + index)
            .filter(|&index| starts_a_tag(html, index + close.len()));
        match (next_open, next_close) {
            (Some(open_at), Some(close_at)) if open_at < close_at => {
                depth += 1;
                at = open_at + open.len();
            }
            (_, Some(close_at)) => {
                depth -= 1;
                if depth == 0 {
                    return Some(close_at);
                }
                at = close_at + close.len();
            }
            (Some(open_at), None) => {
                depth += 1;
                at = open_at + open.len();
            }
            (None, None) => break,
        }
    }
    None
}

/// Whether a tag name found at `at` ends there, rather than being a longer
/// name (`<div` in `<divider`).
fn starts_a_tag(html: &str, at: usize) -> bool {
    html[at..]
        .chars()
        .next()
        .is_none_or(|character| character.is_whitespace() || matches!(character, '>' | '/'))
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
    fn an_illustration_page_has_images_but_no_text() {
        let html = r#"<html><body><div id="content">
            <div class="divimage"><a href="/image/1.jpg"><img src="/image/1.jpg" class="imagecontent"></a></div>
            <div class="divimage"><a href="https://pic.example/2.jpg"><img src="https://pic.example/2.jpg" class="imagecontent"></a></div>
            <img src="/themes/logo.gif">
            </div></body></html>"#;
        assert!(has_chapter_content(html));
        assert_eq!(parse_chapter(html), None);
        let page = parse_chapter_page(html, "https://www.wenku8.net/novel/0/1/2.htm");
        assert_eq!(page.text, None);
        assert_eq!(
            page.images,
            [
                "https://www.wenku8.net/image/1.jpg",
                "https://pic.example/2.jpg"
            ]
        );
        assert!(!has_chapter_content("<html><body>没有正文</body></html>"));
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
    fn a_book_page_names_its_catalog_and_skips_the_site_logo() {
        let html = r#"<html><head>
            <title>测试小说 - 某人 - 某文库 - 轻小说文库</title>
            </head><body>
            <div id="content">
              <div style="width:99%">
                <img src="/themes/wenku8/logo.gif" alt="轻小说文库" />
                <img src="http://img.wenku8.com/image/0/1234/1234s.jpg" width="168" />
                <table><tr><td>小说作者：某人 </td></tr></table>
                <a href="/novel/0/1234/index.htm">小说目录</a>
              </div>
            </div>
            </body></html>"#;
        let info = parse_book(html, "https://www.wenku8.net/book/1234.htm");
        assert_eq!(info.title, "测试小说");
        assert_eq!(info.author.as_deref(), Some("某人"));
        assert_eq!(
            info.cover.as_deref(),
            Some("https://img.wenku8.com/image/0/1234/1234s.jpg")
        );
        assert_eq!(
            info.catalog.as_deref(),
            Some("https://www.wenku8.net/novel/0/1234/index.htm")
        );
    }

    #[test]
    fn a_catalogs_links_are_chapters_only_once() {
        let html = r#"<html><body><div id="title">测试小说</div>
            <table>
              <tr><td class="vcss" colspan="4">第一卷 开始</td></tr>
              <tr><td><a href="2.htm">第一章 开始</a></td></tr>
              <tr><td><a href="2.htm">第一章 开始</a></td></tr>
              <tr><td><a href="/book/1234.htm">返回书页</a></td></tr>
            </table></body></html>"#;
        let chapters = parse_catalog(html, "https://www.wenku8.net/novel/0/1234/index.htm");
        assert_eq!(chapters.len(), 1);
        assert_eq!(chapters[0].url, "https://www.wenku8.net/novel/0/1234/2.htm");
    }

    #[test]
    fn the_sites_own_notices_are_not_part_of_the_chapter() {
        let html = r#"<html><body><div id="content">
            <ul id="contentdp">本文来自 轻小说文库</ul>
            第一段<br /><br />第二段 &amp; 更多<br>
            第三段
            <ul id="contentdp">最新最全的轻小说</ul>
            </div></body></html>"#;
        assert_eq!(
            parse_chapter(html).unwrap(),
            "第一段\n\n第二段 & 更多\n第三段"
        );
    }

    #[test]
    fn a_gbk_page_is_decoded() {
        let (bytes, _, _) = encoding_rs::GBK
            .encode(r#"<html><head><meta charset="gbk"></head><body>中文页面</body></html>"#);
        let html = decode_page(&bytes);
        assert!(html.contains("中文页面"), "{html}");
    }

    #[test]
    fn a_big5_page_is_decoded_by_its_quoted_charset() {
        let (bytes, _, _) = encoding_rs::BIG5
            .encode(r#"<html><head><meta charset="big5"></head><body>中文頁面</body></html>"#);
        let html = decode_page(&bytes);
        assert!(html.contains("中文頁面"), "{html}");
    }

    #[test]
    fn a_book_id_is_read_from_what_was_pasted() {
        for input in [
            "1234",
            "/book/1234.htm",
            "https://www.wenku8.net/book/1234.htm",
            "https://www.wenku8.net/novel/0/1234/index.htm",
            "https://www.wenku8.net/novel/3/1234/5678.htm?x=1",
            "book/1234.htm",
        ] {
            assert_eq!(parse_book_id(input), Some(BookId(1234)), "{input}");
        }
        assert_eq!(parse_book_id("0"), None);
        assert_eq!(parse_book_id("https://www.wenku8.net/"), None);
        assert_eq!(parse_book_id("not a book"), None);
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
