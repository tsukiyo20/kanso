//! Turning markup and entities into the plain text the reader lays out.
//!
//! EPUB chapters are XHTML; the reader shows their text, not their styling.
//! [`html_to_text`] keeps the words, the paragraph breaks and nothing else.

/// One named entity Kanso understands, besides numeric ones.
const NAMED: [(&str, char); 14] = [
    ("amp", '&'),
    ("lt", '<'),
    ("gt", '>'),
    ("quot", '"'),
    ("apos", '\''),
    ("nbsp", '\u{00a0}'),
    ("mdash", '\u{2014}'),
    ("ndash", '\u{2013}'),
    ("hellip", '\u{2026}'),
    ("lsquo", '\u{2018}'),
    ("rsquo", '\u{2019}'),
    ("ldquo", '\u{201c}'),
    ("rdquo", '\u{201d}'),
    ("middot", '\u{00b7}'),
];

/// Replaces the entities in `text` with their characters.
///
/// An entity it does not know is left as it is, so nothing is lost.
pub(crate) fn unescape_entities(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        let after = &rest[start..];
        let Some(end) = after.find(';').filter(|end| *end <= 12) else {
            out.push('&');
            rest = &after[1..];
            continue;
        };
        let name = &after[1..end];
        if let Some(character) = entity(name) {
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

/// The character `name` stands for, when it is one Kanso knows.
fn entity(name: &str) -> Option<char> {
    if let Some(number) = name.strip_prefix('#') {
        let value = if let Some(hex) = number.strip_prefix(['x', 'X']) {
            u32::from_str_radix(hex, 16).ok()?
        } else {
            number.parse::<u32>().ok()?
        };
        return char::from_u32(value);
    }
    NAMED
        .iter()
        .find(|(entity, _)| entity.eq_ignore_ascii_case(name))
        .map(|(_, character)| *character)
}

/// The text of an XHTML document: paragraphs separated by `\n`, no tags, no
/// script or style content, entities decoded.
pub(crate) fn html_to_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len() / 2);
    let mut rest = html;

    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        let after = &rest[start..];

        if let Some(comment) = after.strip_prefix("<!--") {
            match comment.find("-->") {
                Some(end) => rest = &comment[end + 3..],
                None => break,
            }
            continue;
        }

        let Some(end) = after.find('>') else {
            break;
        };
        let tag = &after[1..end];
        rest = &after[end + 1..];

        let name: String = tag
            .trim_start_matches('/')
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();

        // Preserve Japanese readings as an inline fallback in plain text.
        // Ignore <rp> fallback punctuation to avoid duplicate parentheses.
        if name == "rt" {
            if !tag.ends_with('/') {
                out.push(if tag.starts_with('/') { '）' } else { '（' });
            }
            continue;
        }
        if name == "rp" {
            if !tag.starts_with('/')
                && !tag.ends_with('/')
                && let Some(end) = rest
                    .as_bytes()
                    .iter()
                    .take(96)
                    .position(|b| *b == b'<')
                    .filter(|&n| {
                        rest.get(n..n + 5)
                            .is_some_and(|v| v.eq_ignore_ascii_case("</rp>"))
                    })
            {
                rest = &rest[end + 5..];
            }
            continue;
        }

        if name == "script" || name == "style" || name == "head" {
            if tag.starts_with('/') {
                continue;
            }
            // Skip the element's content up to its closing tag.
            let closing = format!("</{name}");
            let lower = rest.to_ascii_lowercase();
            match lower.find(&closing) {
                Some(position) => {
                    rest = &rest[position..];
                    if let Some(end) = rest.find('>') {
                        rest = &rest[end + 1..];
                    } else {
                        break;
                    }
                }
                None => break,
            }
            continue;
        }

        if is_break(&name) {
            // `<br>` always ends a line; a block's opening and closing tags
            // both end one, so they share the break.
            if name == "br" || !out.ends_with('\n') {
                out.push('\n');
            }
        }
    }
    out.push_str(rest);

    normalize(&unescape_entities(&out))
}

/// A tag that ends a line of words.
fn is_break(name: &str) -> bool {
    matches!(
        name,
        "br" | "p"
            | "div"
            | "section"
            | "article"
            | "blockquote"
            | "li"
            | "tr"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "hr"
            | "dt"
            | "dd"
            | "figcaption"
            | "pre"
    )
}

/// Collapses runs of spaces, drops blank lines at the ends and keeps at most
/// one empty line between paragraphs.
fn normalize(text: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    for line in text.replace("\r\n", "\n").replace('\r', "\n").split('\n') {
        let line = line
            .chars()
            .map(|character| match character {
                '\u{00a0}' => ' ',
                other => other,
            })
            .collect::<String>();
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if line.is_empty() {
            if lines.last().is_some_and(|last| last.is_empty()) {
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

/// The text of the first element named `tag` in `html`, with its tags
/// removed, for a chapter's heading.
pub(crate) fn first_element_text(html: &str, tag: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let open = format!("<{tag}");
    let start = lower.find(&open)?;
    let after_open = &html[start..];
    let content_start = after_open.find('>')? + 1;
    let content = &after_open[content_start..];
    let close = format!("</{tag}");
    let end = content.to_ascii_lowercase().find(&close)?;
    let text = normalize(&unescape_entities(&strip_tags(&content[..end])));
    (!text.is_empty()).then_some(text)
}

/// Removes every tag from `text`.
fn strip_tags(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        let Some(end) = rest[start..].find('>') else {
            return out;
        };
        rest = &rest[start + end + 1..];
    }
    out.push_str(rest);
    out
}

/// Decodes the `%XX` escapes in an EPUB href.
pub(crate) fn percent_decode(href: &str) -> String {
    let bytes = href.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).ok();
            if let Some(byte) = hex.and_then(|hex| u8::from_str_radix(hex, 16).ok()) {
                out.push(byte);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entities_decode() {
        assert_eq!(
            unescape_entities("a &amp; b &lt;c&gt; &#20320;&#x597d;"),
            "a & b <c> 你好"
        );
        assert_eq!(unescape_entities("a &unknown; b"), "a &unknown; b");
        assert_eq!(unescape_entities("no entities"), "no entities");
    }

    #[test]
    fn ruby_keeps_readings_and_ignores_fallback_brackets() {
        assert_eq!(
            html_to_text("<ruby>東京<rp>(</rp><rt>とうきょう</rt><rp>)</rp></ruby>駅"),
            "東京（とうきょう）駅"
        );
        assert_eq!(
            html_to_text("<ruby>雪<rt>ゆき</rt>国<rt>ぐに</rt></ruby>"),
            "雪（ゆき）国（ぐに）"
        );
    }

    #[test]
    fn html_becomes_paragraphs() {
        let html = "<html><head><title>T</title><style>p{}</style></head>\
                    <body><h1>One</h1><p>Hello <b>world</b>.</p><p>Two</p>\
                    <script>var x = 1;</script></body></html>";
        assert_eq!(html_to_text(html), "One\nHello world.\nTwo");
    }

    #[test]
    fn entities_in_markup_decode() {
        assert_eq!(html_to_text("<p>Tom &amp; Jerry</p>"), "Tom & Jerry");
    }

    #[test]
    fn heading_is_found() {
        let html = "<body><h2 class=\"x\">Chapter <em>Two</em></h2><p>x</p></body>";
        assert_eq!(
            first_element_text(html, "h2").as_deref(),
            Some("Chapter Two")
        );
        assert_eq!(first_element_text(html, "h9"), None);
    }

    #[test]
    fn hrefs_decode() {
        assert_eq!(percent_decode("a%20b/c.xhtml"), "a b/c.xhtml");
        assert_eq!(percent_decode("plain.xhtml"), "plain.xhtml");
    }
}
