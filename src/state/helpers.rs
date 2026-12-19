//! Pure helper routines shared across `AppState` domain submodules.

use std::collections::{BTreeMap, HashMap};

use kanso_core::{Book, BookFormat, BookSource, Position};
use kanso_formats::{ChapterBody, ImagePage};
use kanso_sources::RemoteChapterRef;
use kanso_store::CachedCatalog;

use crate::comic::{Comic, Page};

use super::{Opened, OpenedChapter, RemoteImage, SearchHit, ShelfFilter};

pub(super) fn read_art(chapters: &[OpenedChapter], through: usize) -> Vec<String> {
    chapters
        .iter()
        .take(through)
        .flat_map(|c| c.epub_images.iter().cloned())
        .collect()
}

/// How many decoded strip pages are kept, and how many bytes.
pub(super) const STRIP_KEEP: usize = 12;
pub(super) const STRIP_BYTES: usize = 96 * 1024 * 1024;

/// Drops the strip pages furthest from the reader until the rest fit the
/// budget: a long strip would otherwise hold a chapter of pixels.
pub(super) fn prune_strip(map: &mut BTreeMap<usize, Page>, at: usize) {
    loop {
        let bytes: usize = map.values().map(|page| page.pixels.len()).sum();
        if map.len() <= 1 || (map.len() <= STRIP_KEEP && bytes <= STRIP_BYTES) {
            break;
        }
        let Some(far) = map.keys().max_by_key(|index| index.abs_diff(at)).copied() else {
            break;
        };
        map.remove(&far);
    }
}

/// The (index, entry) pairs a comic view shows.
pub(super) fn comic_pages(
    comic: &Comic,
    pages: &[ImagePage],
    total: usize,
) -> Vec<(usize, String)> {
    comic
        .visible(total)
        .into_iter()
        .filter_map(|index| pages.get(index).map(|page| (index, page.entry.clone())))
        .collect()
}

/// Merges a fetched catalog into an open book: loaded bodies follow their
/// URLs, and the reader stays at the chapter they were on when it is still
/// there.
pub(super) fn merge_catalog(
    opened: &Opened,
    chapters: &[RemoteChapterRef],
) -> (Vec<OpenedChapter>, usize) {
    let bodies: std::collections::HashMap<String, ChapterBody> = opened
        .chapters
        .iter()
        .filter_map(|chapter| chapter.url.clone().zip(chapter.body.clone()))
        .collect();
    let images: std::collections::HashMap<String, Vec<RemoteImage>> = opened
        .chapters
        .iter()
        .filter_map(|chapter| chapter.url.clone().map(|url| (url, chapter.images.clone())))
        .collect();
    let current = opened.current().and_then(|chapter| chapter.url.clone());
    let chapters: Vec<OpenedChapter> = chapters
        .iter()
        .map(|chapter| OpenedChapter {
            title: chapter.title.clone(),
            body: bodies.get(&chapter.url).cloned(),
            url: Some(chapter.url.clone()),
            images: images.get(&chapter.url).cloned().unwrap_or_default(),
            epub_images: Vec::new(),
            styles: Vec::new(),
            footnotes: Vec::new(),
        })
        .collect();
    let chapter = current
        .and_then(|url| {
            chapters
                .iter()
                .position(|chapter| chapter.url.as_deref() == Some(url.as_str()))
        })
        .unwrap_or_else(|| opened.chapter.min(chapters.len().saturating_sub(1)));
    (chapters, chapter)
}

/// A cached catalog as the reader opens it; the text is fetched one chapter
/// at a time.
pub(super) fn chapter_refs(catalog: &CachedCatalog) -> Vec<RemoteChapterRef> {
    catalog
        .chapters
        .iter()
        .map(|chapter| RemoteChapterRef {
            title: chapter.title.clone(),
            url: chapter.url.clone(),
        })
        .collect()
}

/// Turns a book title + entry id into a safe, deterministic local filename stem.
pub(super) fn safe_filename(title: &str, id: &str) -> String {
    let mut slug: String = title
        .chars()
        .filter(|ch| ch.is_alphanumeric() || matches!(ch, '-' | '_' | ' '))
        .take(40)
        .collect::<String>()
        .trim()
        .replace(' ', "-");
    if slug.is_empty() {
        slug = "book".to_owned();
    }
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in id.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{slug}-{hash:08x}")
}

/// The first sentence of a chapter that reads like prose, skipping the
/// board credits and site notes that often open a cached chapter.
pub(super) fn first_sentence(body: &str) -> Option<String> {
    for line in body.lines() {
        let line = line.trim();
        if line.chars().count() < 6 || line.chars().count() > 120 {
            continue;
        }
        if ["转自", "录入", "图源", "轻书架", "天使动漫", "http"]
            .iter()
            .any(|skip| line.contains(skip))
        {
            continue;
        }
        let sentence = line.trim_matches(|character: char| {
            matches!(
                character,
                '“' | '”' | '「' | '」' | '『' | '』' | '"' | '\'' | ' '
            )
        });
        if sentence.chars().count() >= 6 && sentence.ends_with(['。', '！', '？', '!', '?']) {
            return Some(sentence.to_owned());
        }
    }
    None
}

/// A catalog chapter's title cut to its citation: `序章`, `第一章`.
pub(super) fn short_cite(title: &str) -> String {
    title
        .split_whitespace()
        .next()
        .unwrap_or(title)
        .trim()
        .to_owned()
}

/// Whether `book` is what the search field asks for: a title, author, or series
/// that contains the query, case aside.
pub(super) fn matches(book: &Book, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    query.is_empty()
        || book.title.to_lowercase().contains(&query)
        || book
            .author
            .as_deref()
            .is_some_and(|author| author.to_lowercase().contains(&query))
        || book
            .series
            .as_deref()
            .is_some_and(|series| series.to_lowercase().contains(&query))
}

/// Keep each set together at the rank of its highest-priority volume.
pub(super) fn group_volumes(books: &mut [Book]) {
    let mut ranks = HashMap::new();
    let mut order = HashMap::new();
    for (idx, b) in books.iter().enumerate() {
        let rank = b
            .series
            .as_ref()
            .map_or(idx, |s| *ranks.entry(s.clone()).or_insert(idx));
        order.insert(b.id.clone(), (rank, b.series_index.unwrap_or(u32::MAX)));
    }
    books.sort_by_key(|b| order[&b.id]);
}

/// Category membership is independent of reading progress.
pub(super) fn visible_in(filter: ShelfFilter, book: &Book) -> bool {
    match filter {
        ShelfFilter::All => true,
        ShelfFilter::Novels => book.format.media() == kanso_core::MediaKind::Text,
        ShelfFilter::Comics => book.format.media() == kanso_core::MediaKind::Comic,
        ShelfFilter::Local => matches!(book.source, BookSource::Local { .. }),
        ShelfFilter::Remote => matches!(book.format, BookFormat::Web),
    }
}

/// Searches loaded text chapters for `query` (case-insensitive) and returns up
/// to 200 matches with UTF-16 offsets and short surrounding context snippets.
#[cfg(test)]
pub(super) fn search_opened_chapters(chapters: &[OpenedChapter], query: &str) -> Vec<SearchHit> {
    search_scoped(chapters, query, None)
}

pub(super) fn search_scoped(
    chapters: &[OpenedChapter],
    query: &str,
    limit: Option<(usize, u32)>,
) -> Vec<SearchHit> {
    const MAX_TOTAL: usize = 200;
    const MAX_PER_CHAPTER: usize = 30;
    const CONTEXT_CHARS: usize = 22;

    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return Vec::new();
    }
    let needle_chars: Vec<char> = needle.chars().collect();
    let needle_len = needle_chars.len();
    let mut hits = Vec::new();

    let count = limit.map_or(chapters.len(), |(idx, _)| {
        chapters.len().min(idx.saturating_add(1))
    });
    for i in 0..count {
        let chapter_idx = if limit.is_some() { count - 1 - i } else { i };
        let chapter = &chapters[chapter_idx];
        let Some(ChapterBody::Text(body)) = chapter.body.as_ref() else {
            continue;
        };
        let body = match limit {
            Some((idx, offset)) if idx == chapter_idx => before_offset(body, offset),
            _ => body.as_str(),
        };
        let orig_chars: Vec<char> = body.chars().collect();
        let lower_chars: Vec<char> = orig_chars
            .iter()
            .map(|ch| ch.to_lowercase().next().unwrap_or(*ch))
            .collect();
        if lower_chars.len() < needle_len {
            continue;
        }
        let mut utf16_prefix = Vec::with_capacity(orig_chars.len() + 1);
        let mut acc = 0usize;
        utf16_prefix.push(0);
        for &ch in &orig_chars {
            acc += ch.len_utf16();
            utf16_prefix.push(acc);
        }

        let mut chapter_hits = 0usize;
        let mut cursor = 0usize;
        while cursor + needle_len <= lower_chars.len() {
            let pos = if limit.is_some() {
                lower_chars.len() - needle_len - cursor
            } else {
                cursor
            };
            if lower_chars[pos..pos + needle_len] == needle_chars[..] {
                let start = pos.saturating_sub(CONTEXT_CHARS);
                let end = (pos + needle_len + CONTEXT_CHARS).min(orig_chars.len());
                let mut snippet = String::new();
                if start > 0 {
                    snippet.push('…');
                }
                for &ch in &orig_chars[start..end] {
                    if ch == '\n' || ch == '\r' {
                        snippet.push(' ');
                    } else {
                        snippet.push(ch);
                    }
                }
                if end < orig_chars.len() {
                    snippet.push('…');
                }
                hits.push(SearchHit {
                    chapter: chapter_idx,
                    chapter_title: chapter.title.clone(),
                    utf16_offset: u32::try_from(utf16_prefix[pos]).unwrap_or(u32::MAX),
                    snippet: snippet.trim().to_owned(),
                });
                chapter_hits += 1;
                if hits.len() >= MAX_TOTAL || chapter_hits >= MAX_PER_CHAPTER {
                    break;
                }
                cursor += needle_len;
            } else {
                cursor += 1;
            }
        }
        if hits.len() >= MAX_TOTAL {
            break;
        }
    }
    hits
}

pub(super) fn default_device_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            if cfg!(target_os = "macos") {
                "Mac".to_owned()
            } else if cfg!(target_os = "ios") {
                "iPhone / iPad".to_owned()
            } else if cfg!(target_os = "android") {
                "Android".to_owned()
            } else if cfg!(target_os = "windows") {
                "Windows PC".to_owned()
            } else {
                "Linux".to_owned()
            }
        })
}

/// Extracts the substring spanning UTF-16 offsets `[start, end)`.
pub(super) fn slice_utf16(text: &str, start: u32, end: u32) -> String {
    if start >= end {
        return String::new();
    }
    let start = start as usize;
    let end = end as usize;
    let mut pos = 0usize;
    let mut out = String::new();
    for ch in text.chars() {
        let len = ch.len_utf16();
        let next = pos + len;
        if next > start && pos < end {
            out.push(ch);
        }
        pos = next;
        if pos >= end {
            break;
        }
    }
    out
}

/// Finds the enclosing paragraph's UTF-16 `(start, end)` around `offset`.
pub(super) fn paragraph_bounds_utf16(text: &str, offset: u32) -> (u32, u32) {
    let target = offset as usize;
    let mut para_start = 0usize;
    let mut pos = 0usize;
    let mut found = false;
    for ch in text.chars() {
        let len = ch.len_utf16();
        if ch == '\n' {
            if pos >= target {
                return (
                    u32::try_from(para_start).unwrap_or(u32::MAX),
                    u32::try_from(pos).unwrap_or(u32::MAX),
                );
            }
            para_start = pos + len;
        } else if pos >= target {
            found = true;
        }
        pos += len;
    }
    if found || para_start < pos {
        (
            u32::try_from(para_start).unwrap_or(u32::MAX),
            u32::try_from(pos).unwrap_or(u32::MAX),
        )
    } else {
        (0, 0)
    }
}

pub(super) fn next_text(chapters: &[OpenedChapter], current: usize) -> Option<(usize, &str)> {
    let idx = current.checked_add(1)?;
    let ChapterBody::Text(text) = chapters.get(idx)?.body.as_ref()? else {
        return None;
    };
    (!text.trim().is_empty()).then_some((idx, text.as_str()))
}

pub(super) fn before_offset(body: &str, offset: u32) -> &str {
    let mut left = offset as usize;
    let end = body
        .char_indices()
        .find_map(|(i, c)| {
            if left < c.len_utf16() {
                return Some(i);
            }
            left -= c.len_utf16();
            None
        })
        .unwrap_or(body.len());
    &body[..end]
}

pub(super) fn resume_preview(
    chapters: &[OpenedChapter],
    chapter: usize,
    position: Position,
) -> (f32, String) {
    let mut text = String::new();
    let part = match (
        chapters.get(chapter).and_then(|c| c.body.as_ref()),
        position,
    ) {
        (Some(ChapterBody::Images(pages)), Position::Page { index }) => {
            index as f32 / pages.len().max(1) as f32
        }
        (Some(ChapterBody::Text(body)), Position::Text { utf16_offset }) => {
            for (i, c) in chapters.iter().enumerate().take(chapter + 1).rev() {
                let Some(ChapterBody::Text(source)) = &c.body else {
                    continue;
                };
                let past = if i == chapter {
                    before_offset(source, utf16_offset as u32)
                } else {
                    source
                }
                .trim_end();
                if past.is_empty() {
                    continue;
                }
                let start = past.char_indices().rev().nth(63).map_or(0, |(i, _)| i);
                text = past[start..]
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
                if start > 0 {
                    text.insert(0, '…');
                }
                break;
            }
            utf16_offset as f32 / body.encode_utf16().count().max(1) as f32
        }
        _ => 0.,
    };
    (
        ((chapter as f32 + part) / chapters.len().max(1) as f32).clamp(0., 0.99),
        text,
    )
}

/// Collect the latest text strictly before the current page. Avoid rounding
/// a partial UTF-16 surrogate pair forward into the unread portion.
pub(super) fn recent_text(
    chapters: &[OpenedChapter],
    current: usize,
    offset: u32,
    mut remaining: usize,
) -> String {
    let mut chunks = Vec::new();
    for (idx, ch) in chapters
        .iter()
        .enumerate()
        .take(current.saturating_add(1))
        .rev()
    {
        if remaining == 0 {
            break;
        }
        let Some(ChapterBody::Text(body)) = &ch.body else {
            continue;
        };
        let prefix = if idx == current {
            before_offset(body, offset)
        } else {
            body.as_str()
        };
        if prefix.trim().is_empty() {
            continue;
        }
        let start = prefix
            .char_indices()
            .rev()
            .take(remaining)
            .last()
            .map_or(0, |(i, _)| i);
        let tail = &prefix[start..];
        remaining -= tail.chars().count();
        chunks.push(format!("### {}\n{}", ch.title, tail));
    }
    chunks.reverse();
    chunks.join("\n\n")
}

/// Decodes a `file://` URI (from native drag-and-drop) into a local [`std::path::PathBuf`].
pub(super) fn file_uri_to_path(uri: &str) -> Option<std::path::PathBuf> {
    let raw = uri
        .strip_prefix("file://localhost")
        .or_else(|| uri.strip_prefix("file://"))?;
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3])
            && let Ok(val) = u8::from_str_radix(hex, 16)
        {
            out.push(val);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    let decoded = String::from_utf8(out).ok()?;
    if decoded.is_empty() {
        return None;
    }
    Some(std::path::PathBuf::from(decoded))
}
