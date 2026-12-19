//! Plain text novels: decode the file, then find the chapter headings.

use std::path::Path;

use kanso_core::{Book, BookFormat, BookSource, Error, Result};

use crate::util;
use crate::{Chapter, ChapterBody, ImportedBook};

/// Characters a fallback chapter holds when the file has no headings.
const CHUNK_CHARS: usize = 6_000;

/// Write a separate UTF-8 edition, never change the source or its anchors.
pub fn clean_copy(source: &Path, target: &Path) -> Result<ImportedBook> {
    use std::io::Write;
    let input = decode(&std::fs::read(source)?)?;
    let cleaned = clean_prose(&input);
    if cleaned.is_empty() {
        return Err(Error::Corrupt("no prose left after cleanup".into()));
    }
    let mut output = std::fs::File::create_new(target)?;
    output.write_all(cleaned.as_bytes())?;
    drop(output);
    crate::import(target)
}

fn clean_prose(input: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut blank = false;
    let mut join = false;
    for raw in input.replace("\r\n", "\n").replace('\r', "\n").lines() {
        let line = raw.trim().trim_matches(['\u{feff}', '\u{200b}']).trim();
        if line.is_empty() {
            blank = true;
            join = false;
            continue;
        }
        if ["本书下载自", "本书由www.", "更多免费小说", "请记住本站域名"]
            .iter()
            .any(|p| line.starts_with(*p))
            && (line.contains("www.") || line.contains("http"))
        {
            continue;
        }
        let heading = heading_of(line).is_some();
        if blank && !lines.is_empty() {
            lines.push(String::new());
        }
        blank = false;
        if join
            && !heading
            && !raw.starts_with(char::is_whitespace)
            && line.starts_with(|c| matches!(c, '一'..='龥'))
            && let Some(last) = lines.last_mut()
        {
            last.push_str(line);
        } else {
            lines.push(line.to_owned());
        }
        join = !heading
            && (line.ends_with(['，', '、'])
                || (line.chars().count() >= 24 && line.ends_with(|c| matches!(c, '一'..='龥'))));
    }
    lines.join("\n")
}

/// Reads `path` as plain text.
pub(crate) fn import(path: &Path, now: i64) -> Result<ImportedBook> {
    let bytes = std::fs::read(path)?;
    if bytes.is_empty() {
        return Err(Error::Corrupt("the file is empty".to_owned()));
    }
    let text = decode(&bytes)?;
    let text = text
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .trim_start_matches('\u{feff}')
        .to_owned();
    if text.trim().is_empty() {
        return Err(Error::Corrupt("the file has no text".to_owned()));
    }

    let title = path.file_stem().map_or_else(
        || "Untitled".to_owned(),
        |stem| stem.to_string_lossy().into_owned(),
    );
    let book = Book::new(
        "",
        title,
        BookFormat::Text,
        BookSource::Local {
            path: path.to_path_buf(),
        },
        now,
    );
    let chapters = split_chapters(&text);
    if chapters.is_empty() {
        return Err(Error::Corrupt("the file has no text".to_owned()));
    }
    Ok(ImportedBook {
        book,
        chapters,
        cover: None,
    })
}

/// Decodes a text file: its BOM first, then UTF-8, UTF-16 without a BOM, and
/// GB18030, which most Chinese downloads use.
fn decode(bytes: &[u8]) -> Result<String> {
    if let Some(rest) = bytes.strip_prefix(b"\xEF\xBB\xBF") {
        return Ok(String::from_utf8_lossy(rest).into_owned());
    }
    if let Some(rest) = bytes.strip_prefix(b"\xFF\xFE") {
        return Ok(utf16(rest, false));
    }
    if let Some(rest) = bytes.strip_prefix(b"\xFE\xFF") {
        return Ok(utf16(rest, true));
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        return Ok(text.to_owned());
    }
    if let Some(big_endian) = utf16_hint(bytes) {
        return Ok(utf16(bytes, big_endian));
    }

    let (text, _, had_errors) = encoding_rs::GB18030.decode(bytes);
    if !had_errors {
        return Ok(text.into_owned());
    }
    Ok(String::from_utf8_lossy(bytes).into_owned())
}

/// Decodes UTF-16 units, keeping unpaired surrogates as replacement
/// characters.
fn utf16(bytes: &[u8], big_endian: bool) -> String {
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| {
            if big_endian {
                u16::from_be_bytes(*pair)
            } else {
                u16::from_le_bytes(*pair)
            }
        })
        .collect();
    String::from_utf16_lossy(&units)
}

/// Guesses UTF-16 from the NUL bytes an ASCII-heavy text leaves in one of
/// its byte positions: `Some(true)` for big-endian, `Some(false)` for
/// little-endian, `None` when the bytes do not look like UTF-16.
fn utf16_hint(bytes: &[u8]) -> Option<bool> {
    let sample = &bytes[..bytes.len().min(4_096)];
    let mut even = 0usize;
    let mut odd = 0usize;
    for (index, byte) in sample.iter().enumerate() {
        if *byte == 0 {
            if index % 2 == 0 {
                even += 1;
            } else {
                odd += 1;
            }
        }
    }
    let half = sample.len() / 2;
    if half == 0 {
        return None;
    }
    if odd > half / 2 {
        Some(false)
    } else if even > half / 2 {
        Some(true)
    } else {
        None
    }
}

/// Splits `text` at its headings; without headings, into reading-sized
/// chunks.
fn split_chapters(text: &str) -> Vec<Chapter> {
    let mut chapters: Vec<Chapter> = Vec::new();
    let mut current: Option<(String, String)> = None;
    let mut preface = String::new();

    for line in text.lines() {
        if let Some(title) = heading_of(line) {
            if let Some((title, body)) = current.take() {
                push_chapter(&mut chapters, title, body);
            }
            current = Some((title.to_owned(), String::new()));
            continue;
        }
        let target = match &mut current {
            Some((_, body)) => body,
            None => &mut preface,
        };
        target.push_str(line.trim_end());
        target.push('\n');
    }
    if let Some((title, body)) = current.take() {
        push_chapter(&mut chapters, title, body);
    }

    if chapters.is_empty() {
        return chunk(text);
    }

    // A short preamble (a title page, a disclaimer) belongs to the first
    // chapter; a long one is a chapter of its own.
    let preface = preface.trim();
    if !preface.is_empty() {
        if preface.chars().count() > 200 {
            chapters.insert(
                0,
                Chapter {
                    title: "前言".to_owned(),
                    body: ChapterBody::Text(util::unescape_entities(preface)),
                    illustrations: Vec::new(),
                    styles: Vec::new(),
                    footnotes: Vec::new(),
                },
            );
        } else if let Some(first) = chapters.first_mut() {
            first.body = match &first.body {
                ChapterBody::Text(body) => {
                    ChapterBody::Text(format!("{}\n\n{body}", preface.trim()))
                }
                body => body.clone(),
            };
        }
    }
    chapters
}

/// Adds `body` as a chapter when it has words in it.
fn push_chapter(chapters: &mut Vec<Chapter>, title: String, body: String) {
    let body = body.trim();
    if body.is_empty() {
        return;
    }
    chapters.push(Chapter {
        title,
        body: ChapterBody::Text(body.to_owned()),
        illustrations: Vec::new(),
        styles: Vec::new(),
        footnotes: Vec::new(),
    });
}

/// The heading `line` is, when it is one.
fn heading_of(line: &str) -> Option<&str> {
    let trimmed = line.trim();
    let length = trimmed.chars().count();
    if length == 0 || length > 40 {
        return None;
    }
    if trimmed.ends_with([
        '。', '，', '！', '？', '；', '：', '、', '…', '」', '』', '.', ',', '!', '?', ';', ':',
    ]) {
        return None;
    }
    if is_chinese_heading(trimmed) || is_english_heading(trimmed) {
        Some(trimmed)
    } else {
        None
    }
}

/// `第一章`, `第 12 节`, `序章`, `番外一` and the like.
fn is_chinese_heading(line: &str) -> bool {
    const OPENINGS: [&str; 11] = [
        "序章", "序言", "楔子", "引子", "尾声", "终章", "后记", "番外", "前言", "正文", "目录",
    ];
    if OPENINGS.iter().any(|opening| line.starts_with(opening)) {
        return true;
    }
    let Some(rest) = line.strip_prefix('第') else {
        return false;
    };
    const MARKERS: [char; 7] = ['章', '节', '回', '卷', '部', '篇', '集'];
    rest.char_indices()
        .take(8)
        .any(|(_, character)| MARKERS.contains(&character))
}

/// `Chapter 3`, `CHAPTER IV` and the like.
fn is_english_heading(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    let Some(rest) = lower.strip_prefix("chapter") else {
        return false;
    };
    let rest = rest.trim_start();
    rest.starts_with(|character: char| character.is_ascii_digit() || character.is_ascii_uppercase())
        || rest.starts_with(['i', 'v', 'x'])
}

/// Splits text without headings into chapters of about [`CHUNK_CHARS`], at
/// paragraph boundaries.
fn chunk(text: &str) -> Vec<Chapter> {
    let mut chapters = Vec::new();
    let mut body = String::new();
    let mut count = 0usize;
    for paragraph in text.lines() {
        let length = paragraph.chars().count();
        if count > 0 && count + length > CHUNK_CHARS {
            chapters.push(Chapter {
                title: format!("第 {} 节", chapters.len() + 1),
                body: ChapterBody::Text(body.trim().to_owned()),
                illustrations: Vec::new(),
                styles: Vec::new(),
                footnotes: Vec::new(),
            });
            body.clear();
            count = 0;
        }
        body.push_str(paragraph.trim_end());
        body.push('\n');
        count += length + 1;
    }
    if !body.trim().is_empty() {
        chapters.push(Chapter {
            title: format!("第 {} 节", chapters.len() + 1),
            body: ChapterBody::Text(body.trim().to_owned()),
            illustrations: Vec::new(),
            styles: Vec::new(),
            footnotes: Vec::new(),
        });
    }
    chapters
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(chapters: &[Chapter]) -> Vec<&str> {
        chapters
            .iter()
            .map(|chapter| chapter.title.as_str())
            .collect()
    }

    #[test]
    fn clean_copy_keeps_original_and_respects_dialogue() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("source.txt");
        let dest = dir.path().join("copy.txt");
        let raw = "本书下载自 https://example.org\r\n第一章 雪\r\n　　雪停了，\n林澈起身。\n\n\n「别走。」\n第二章 雨\n下雨了。";
        std::fs::write(&src, raw).unwrap();
        assert_eq!(clean_copy(&src, &dest).unwrap().chapters.len(), 2);
        assert_eq!(std::fs::read_to_string(&src).unwrap(), raw);
        assert!(clean_copy(&src, &dest).is_err());
        assert_eq!(
            std::fs::read_to_string(dest).unwrap(),
            "第一章 雪\n雪停了，林澈起身。\n\n「别走。」\n第二章 雨\n下雨了。"
        );
    }

    #[test]
    fn headings_split_chapters() {
        let text = "书名：测试\n作者：某人\n\n第一章 开始\n第一段。\n\n第二段。\n\
                    第二章 继续\n第三段。";
        let chapters = split_chapters(text);
        assert_eq!(titles(&chapters), ["第一章 开始", "第二章 继续"]);
        match &chapters[0].body {
            ChapterBody::Text(body) => {
                assert!(body.starts_with("书名：测试"));
                assert!(body.contains("第二段。"));
            }
            other => panic!("expected text, got {other:?}"),
        }
    }

    #[test]
    fn prose_without_headings_is_chunked() {
        let paragraph = "字".repeat(100);
        let text = std::iter::repeat_n(paragraph, 100)
            .collect::<Vec<_>>()
            .join("\n");
        let chapters = split_chapters(&text);
        assert!(chapters.len() > 1);
        assert_eq!(chapters[0].title, "第 1 节");
    }

    #[test]
    fn sentences_are_not_headings() {
        assert_eq!(heading_of("第一件事情是这样的。"), None);
        assert_eq!(heading_of("第三方库"), None);
        assert_eq!(heading_of("第一章 开始"), Some("第一章 开始"));
        assert_eq!(heading_of("Chapter 3: Return"), Some("Chapter 3: Return"));
        assert_eq!(heading_of("番外一"), Some("番外一"));
    }

    #[test]
    fn gb18030_decodes() {
        let (bytes, _, _) = encoding_rs::GB18030.encode("第一章 你好");
        let decoded = decode(&bytes).unwrap();
        assert_eq!(decoded, "第一章 你好");
    }

    #[test]
    fn utf16_with_a_bom_decodes() {
        let mut bytes = vec![0xFF, 0xFE];
        for unit in "第一章".encode_utf16() {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        assert_eq!(decode(&bytes).unwrap(), "第一章");
    }

    #[test]
    fn utf8_with_a_bom_decodes() {
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice("你好".as_bytes());
        assert_eq!(decode(&bytes).unwrap(), "你好");
    }
}
