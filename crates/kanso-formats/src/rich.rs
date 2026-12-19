//! Streaming EPUB XHTML → plain text + out-of-band UTF-16 style & footnote spans.
//!
//! Keeps [`crate::ChapterBody::Text`] 100% plain text (zero inline markup
//! pollution for search, TTS, OpenCC, or AI translation) while preserving
//! bold, italic, blockquote emphasis and clickable footnote references at
//! exact UTF-16 offsets.

use std::collections::HashMap;

use crate::util::{html_to_text, unescape_entities};
use crate::{FootnoteRef, TextStyleKind, TextStyleRun};

/// Parsed plain text plus out-of-band style runs and unresolved footnote links.
#[derive(Debug, Default)]
pub(crate) struct ParsedXhtml {
    pub text: String,
    pub styles: Vec<TextStyleRun>,
    pub raw_footnotes: Vec<RawFootnoteRef>,
    pub definitions: HashMap<String, String>,
}

/// A footnote reference before its `href` target has been resolved.
#[derive(Debug, Clone)]
pub(crate) struct RawFootnoteRef {
    pub start: u32,
    pub end: u32,
    pub label: String,
    pub href: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CharMark {
    style: Option<TextStyleKind>,
    footnote_idx: Option<usize>,
}

/// Parses EPUB XHTML into normalized plain text, exact UTF-16 style runs,
/// footnote link spans, and an `#id -> plain text` definition map.
pub(crate) fn parse_xhtml(html: &str) -> ParsedXhtml {
    let definitions = extract_id_definitions(html);

    let mut raw_chars: Vec<(char, CharMark)> = Vec::with_capacity(html.len());
    let mut raw_footnotes: Vec<RawFootnoteRef> = Vec::new();

    let mut bold_depth = 0usize;
    let mut italic_depth = 0usize;
    let mut quote_depth = 0usize;
    let mut sup_depth = 0usize;
    let mut active_footnote: Option<usize> = None;

    let current_style = |b: usize, i: usize, q: usize| -> Option<TextStyleKind> {
        match (b > 0, i > 0, q > 0) {
            (true, true, _) => Some(TextStyleKind::BoldItalic),
            (true, false, _) => Some(TextStyleKind::Bold),
            (false, true, _) => Some(TextStyleKind::Italic),
            (false, false, true) => Some(TextStyleKind::Quote),
            (false, false, false) => None,
        }
    };

    let push_text = |chunk: &str, mark: CharMark, out: &mut Vec<(char, CharMark)>| {
        if chunk.is_empty() {
            return;
        }
        let decoded = unescape_entities(chunk);
        for ch in decoded.chars() {
            out.push((ch, mark));
        }
    };

    let mut rest = html;
    while let Some(start) = rest.find('<') {
        let mark = CharMark {
            style: current_style(bold_depth, italic_depth, quote_depth),
            footnote_idx: active_footnote,
        };
        push_text(&rest[..start], mark, &mut raw_chars);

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

        let closing = tag.starts_with('/');
        let self_closing = tag.ends_with('/');
        let name: String = tag
            .trim_start_matches('/')
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();

        // Mirror `util::html_to_text` ruby handling verbatim.
        if name == "rt" {
            if !self_closing {
                let mark = CharMark {
                    style: current_style(bold_depth, italic_depth, quote_depth),
                    footnote_idx: active_footnote,
                };
                raw_chars.push((if closing { '）' } else { '（' }, mark));
            }
            continue;
        }
        if name == "rp" {
            if !closing
                && !self_closing
                && let Some(rp_end) = rest
                    .as_bytes()
                    .iter()
                    .take(96)
                    .position(|b| *b == b'<')
                    .filter(|&n| {
                        rest.get(n..n + 5)
                            .is_some_and(|v| v.eq_ignore_ascii_case("</rp>"))
                    })
            {
                rest = &rest[rp_end + 5..];
            }
            continue;
        }
        if name == "script" || name == "style" || name == "head" {
            if closing {
                continue;
            }
            let close_tag = format!("</{name}");
            let lower = rest.to_ascii_lowercase();
            match lower.find(&close_tag) {
                Some(pos) => {
                    rest = &rest[pos..];
                    if let Some(close_end) = rest.find('>') {
                        rest = &rest[close_end + 1..];
                    } else {
                        break;
                    }
                }
                None => break,
            }
            continue;
        }

        // Inline rich-text formatting depth tracking.
        if !self_closing {
            match name.as_str() {
                "b" | "strong" => {
                    if closing {
                        bold_depth = bold_depth.saturating_sub(1);
                    } else {
                        bold_depth += 1;
                    }
                }
                "i" | "em" => {
                    if closing {
                        italic_depth = italic_depth.saturating_sub(1);
                    } else {
                        italic_depth += 1;
                    }
                }
                "blockquote" => {
                    if closing {
                        quote_depth = quote_depth.saturating_sub(1);
                    } else {
                        quote_depth += 1;
                    }
                }
                "sup" => {
                    if closing {
                        sup_depth = sup_depth.saturating_sub(1);
                    } else {
                        sup_depth += 1;
                    }
                }
                "a" => {
                    if closing {
                        active_footnote = None;
                    } else if let Some(href) = extract_noteref_href(tag, sup_depth > 0) {
                        let idx = raw_footnotes.len();
                        raw_footnotes.push(RawFootnoteRef {
                            start: 0,
                            end: 0,
                            label: String::new(),
                            href,
                        });
                        active_footnote = Some(idx);
                    }
                }
                _ => {}
            }
        }

        if is_break(&name) && (name == "br" || !raw_chars.last().is_some_and(|&(c, _)| c == '\n')) {
            raw_chars.push((
                '\n',
                CharMark {
                    style: None,
                    footnote_idx: None,
                },
            ));
        }
    }
    let tail_mark = CharMark {
        style: current_style(bold_depth, italic_depth, quote_depth),
        footnote_idx: active_footnote,
    };
    push_text(rest, tail_mark, &mut raw_chars);

    let (text, styles) = normalize_with_marks(&raw_chars, &mut raw_footnotes);
    ParsedXhtml {
        text,
        styles,
        raw_footnotes,
        definitions,
    }
}

/// Resolves raw footnote links using same-chapter definitions and an optional
/// cross-file lookup closure `(relative_href_path, fragment_id) -> Option<String>`.
pub(crate) fn resolve_footnotes(
    parsed: ParsedXhtml,
    mut external_lookup: impl FnMut(&str, &str) -> Option<String>,
) -> (String, Vec<TextStyleRun>, Vec<FootnoteRef>) {
    let mut footnotes = Vec::new();
    for raw in parsed.raw_footnotes {
        if raw.end <= raw.start || raw.label.trim().is_empty() {
            continue;
        }
        let body = if let Some(frag) = raw.href.strip_prefix('#') {
            parsed.definitions.get(frag).cloned()
        } else if let Some((file, frag)) = raw.href.split_once('#') {
            external_lookup(file, frag)
        } else {
            None
        };
        if let Some(body) = body
            && !body.trim().is_empty()
        {
            footnotes.push(FootnoteRef {
                start: raw.start,
                end: raw.end,
                label: raw.label.trim().to_owned(),
                body,
            });
        }
    }
    (parsed.text, parsed.styles, footnotes)
}

/// Extracts `id -> plain text` definitions for `<aside>`, `<div>`, `<p>`, `<li>`,
/// `<section>` elements carrying an `id="..."` attribute, used to resolve
/// `#fn1`-style EPUB footnote targets.
pub(crate) fn extract_id_definitions(html: &str) -> HashMap<String, String> {
    let mut defs = HashMap::new();
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        let after = &rest[start..];
        let Some(end) = after.find('>') else {
            break;
        };
        let tag = &after[1..end];
        rest = &after[end + 1..];
        if tag.starts_with('/') || tag.ends_with('/') || tag.starts_with('!') {
            continue;
        }
        let name: String = tag
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        if !matches!(
            name.as_str(),
            "aside" | "div" | "p" | "li" | "section" | "dd"
        ) {
            continue;
        }
        let Some(id) = attr_value(tag, "id") else {
            continue;
        };
        if id.is_empty() || defs.contains_key(&id) {
            continue;
        }
        // Find matching closing tag, respecting simple nesting of the same tag.
        let open_needle = format!("<{name}");
        let close_needle = format!("</{name}");
        let lower = rest.to_ascii_lowercase();
        let mut depth = 1usize;
        let mut scan = 0usize;
        let mut body_end = None;
        while scan < lower.len() {
            let next_open = lower[scan..].find(&open_needle).map(|p| scan + p);
            let next_close = lower[scan..].find(&close_needle).map(|p| scan + p);
            match (next_open, next_close) {
                (_, None) => break,
                (Some(o), Some(c)) if o < c => {
                    let after_o = lower.as_bytes().get(o + open_needle.len()).copied();
                    if matches!(after_o, Some(b' ' | b'>' | b'\t' | b'\n' | b'\r')) {
                        depth += 1;
                    }
                    scan = o + open_needle.len();
                }
                (_, Some(c)) => {
                    depth -= 1;
                    if depth == 0 {
                        body_end = Some(c);
                        break;
                    }
                    scan = c + close_needle.len();
                }
            }
        }
        if let Some(end_pos) = body_end {
            let plain = html_to_text(&rest[..end_pos]);
            let trimmed = plain.trim();
            if !trimmed.is_empty() && trimmed.chars().count() <= 1500 {
                defs.insert(id, trimmed.to_owned());
            }
        }
    }
    defs
}

fn extract_noteref_href(tag: &str, inside_sup: bool) -> Option<String> {
    let href = attr_value(tag, "href")?;
    if !href.contains('#') || href.starts_with("http://") || href.starts_with("https://") {
        return None;
    }
    let lower = tag.to_ascii_lowercase();
    let explicit = lower.contains("noteref")
        || lower.contains("footnote")
        || lower.contains("endnote")
        || lower.contains("doc-noteref");
    if explicit || inside_sup {
        Some(href)
    } else {
        None
    }
}

fn attr_value(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let needle = format!("{name}=");
    let mut search = 0;
    while let Some(pos) = lower[search..].find(&needle) {
        let abs = search + pos;
        let boundary = abs == 0 || bytes[abs - 1].is_ascii_whitespace();
        search = abs + needle.len();
        if !boundary {
            continue;
        }
        let val_rest = &tag[abs + needle.len()..];
        let mut chars = val_rest.chars();
        let quote = chars.next()?;
        if quote == '"' || quote == '\'' {
            let end = val_rest[1..].find(quote)?;
            return Some(unescape_entities(&val_rest[1..1 + end]));
        }
    }
    None
}

fn normalize_with_marks(
    raw: &[(char, CharMark)],
    footnotes: &mut [RawFootnoteRef],
) -> (String, Vec<TextStyleRun>) {
    // Split into lines (normalizing \r\n and \r), collapse whitespace inside
    // each line identically to `util::normalize`, and preserve each kept
    // character's style & footnote mark.
    let mut lines: Vec<Vec<(char, CharMark)>> = Vec::new();
    let mut current: Vec<(char, CharMark)> = Vec::new();
    let mut i = 0;
    while i < raw.len() {
        let (ch, mark) = raw[i];
        if ch == '\r' {
            if raw.get(i + 1).is_some_and(|&(n, _)| n == '\n') {
                i += 1;
            }
            push_normalized_line(&mut lines, &current);
            current.clear();
        } else if ch == '\n' {
            push_normalized_line(&mut lines, &current);
            current.clear();
        } else {
            let ch = if ch == '\u{00a0}' { ' ' } else { ch };
            current.push((ch, mark));
        }
        i += 1;
    }
    push_normalized_line(&mut lines, &current);

    while lines.first().is_some_and(Vec::is_empty) {
        lines.remove(0);
    }
    while lines.last().is_some_and(Vec::is_empty) {
        lines.pop();
    }

    let mut out = String::new();
    let mut styles: Vec<TextStyleRun> = Vec::new();
    let mut utf16: u32 = 0;
    let mut open_style: Option<(u32, TextStyleKind)> = None;

    for (line_idx, line) in lines.iter().enumerate() {
        if line_idx > 0 {
            if let Some((s, kind)) = open_style.take()
                && utf16 > s
            {
                styles.push(TextStyleRun {
                    start: s,
                    end: utf16,
                    kind,
                });
            }
            out.push('\n');
            utf16 += 1;
        }
        for &(ch, mark) in line {
            let len = ch.len_utf16() as u32;
            match (open_style, mark.style) {
                (Some((s, prev)), Some(next)) if prev == next => {
                    open_style = Some((s, prev));
                }
                (Some((s, prev)), next) => {
                    if utf16 > s {
                        styles.push(TextStyleRun {
                            start: s,
                            end: utf16,
                            kind: prev,
                        });
                    }
                    open_style = next.map(|k| (utf16, k));
                }
                (None, Some(next)) => {
                    open_style = Some((utf16, next));
                }
                (None, None) => {}
            }
            if let Some(fn_idx) = mark.footnote_idx
                && let Some(entry) = footnotes.get_mut(fn_idx)
            {
                if entry.end == 0 && entry.label.is_empty() {
                    entry.start = utf16;
                }
                entry.end = utf16 + len;
                entry.label.push(ch);
            }
            out.push(ch);
            utf16 += len;
        }
    }
    if let Some((s, kind)) = open_style
        && utf16 > s
    {
        styles.push(TextStyleRun {
            start: s,
            end: utf16,
            kind,
        });
    }

    (out, styles)
}

fn push_normalized_line(lines: &mut Vec<Vec<(char, CharMark)>>, raw_line: &[(char, CharMark)]) {
    let mut collapsed: Vec<(char, CharMark)> = Vec::new();
    let mut in_space = true;
    for &(ch, mark) in raw_line {
        if ch.is_whitespace() {
            if !in_space {
                collapsed.push((' ', mark));
                in_space = true;
            }
        } else {
            collapsed.push((ch, mark));
            in_space = false;
        }
    }
    if collapsed.last().is_some_and(|&(c, _)| c == ' ') {
        collapsed.pop();
    }
    if collapsed.is_empty() {
        if lines.last().is_some_and(Vec::is_empty) {
            return;
        }
        lines.push(Vec::new());
    } else {
        lines.push(collapsed);
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;

    fn slice_utf16(text: &str, start: u32, end: u32) -> String {
        let mut out = String::new();
        let mut pos = 0u32;
        for ch in text.chars() {
            let len = ch.len_utf16() as u32;
            if pos >= start && pos + len <= end {
                out.push(ch);
            }
            pos += len;
        }
        out
    }

    #[test]
    fn parses_bold_italic_blockquote_and_same_chapter_footnotes_with_exact_utf16_offsets() {
        let html = r##"<html><body>
            <p>She whispered <em>quietly</em> and <strong>firmly</strong> with <b><i>fire</i></b><a epub:type="noteref" href="#fn1">[1]</a>.</p>
            <blockquote>A remembered line from winter.</blockquote>
            <aside epub:type="footnote" id="fn1"><p>First mentioned in the prologue.</p></aside>
        </body></html>"##;

        let parsed = parse_xhtml(html);
        let (text, styles, footnotes) = resolve_footnotes(parsed, |_, _| None);

        assert!(text.contains("She whispered quietly and firmly with fire[1]."));
        assert!(text.contains("A remembered line from winter."));

        let styled_slices: Vec<(String, TextStyleKind)> = styles
            .iter()
            .map(|r| (slice_utf16(&text, r.start, r.end), r.kind))
            .collect();
        assert_eq!(
            styled_slices,
            vec![
                ("quietly".to_owned(), TextStyleKind::Italic),
                ("firmly".to_owned(), TextStyleKind::Bold),
                ("fire".to_owned(), TextStyleKind::BoldItalic),
                (
                    "A remembered line from winter.".to_owned(),
                    TextStyleKind::Quote
                ),
            ]
        );

        assert_eq!(footnotes.len(), 1);
        assert_eq!(
            slice_utf16(&text, footnotes[0].start, footnotes[0].end),
            "[1]"
        );
        assert_eq!(footnotes[0].label, "[1]");
        assert_eq!(footnotes[0].body, "First mentioned in the prologue.");
    }
}
