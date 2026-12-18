//! Japanese furigana (振り仮名 / ルビ) recognition across EPUB `<ruby>`
//! inline fallbacks (`漢字（かんじ）`) and Aozora Bunko / web-novel notation
//! (`｜漢字《かんじ》`, `漢字《かんじ》`).
//!
//! All spans index into the original string by byte range so callers can
//! either style the inline reading without shifting UTF-16 offsets (horizontal
//! layout) or lift the reading into a side rail while advancing the canonical
//! UTF-16 counter (vertical tategaki layout).

/// One recognized ruby annotation inside a line or chapter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RubyToken {
    /// Byte index where the full token starts (including any leading `｜` / `|`).
    pub full_start: usize,
    /// Byte range of the base word (`漢字`).
    pub base: std::ops::Range<usize>,
    /// Byte range of the reading inside its brackets (`かんじ`).
    pub reading: std::ops::Range<usize>,
    /// Byte index right after the closing bracket (`）` or `》`).
    pub full_end: usize,
}

fn is_kanji_like(c: char) -> bool {
    matches!(
        c,
        '\u{3400}'..='\u{4DBF}'
            | '\u{4E00}'..='\u{9FFF}'
            | '\u{F900}'..='\u{FAFF}'
            | '々'
            | '〆'
            | '〇'
            | 'ヶ'
            | 'ヵ'
    )
}

fn is_kana_reading_char(c: char) -> bool {
    matches!(
        c,
        '\u{3041}'..='\u{3096}'
            | '\u{309D}'..='\u{309F}'
            | '\u{30A1}'..='\u{30FA}'
            | '\u{30FC}'..='\u{30FE}'
            | '・'
            | ' '
            | '　'
    )
}

fn is_pure_kana_reading(s: &str) -> bool {
    let trimmed = s.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 24 {
        return false;
    }
    trimmed.chars().all(is_kana_reading_char)
        && trimmed.chars().any(|c| !matches!(c, '・' | ' ' | '　'))
}

fn is_explicit_ruby_reading(s: &str) -> bool {
    let trimmed = s.trim();
    !trimmed.is_empty()
        && trimmed.chars().count() <= 24
        && !trimmed
            .chars()
            .any(|c| matches!(c, '\n' | '\r' | '《' | '》'))
}

/// Finds non-overlapping ruby tokens in `text`, in source order.
pub fn find_ruby(text: &str) -> Vec<RubyToken> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let len = chars.len();
    let byte_at = |idx: usize| chars.get(idx).map_or(text.len(), |&(b, _)| b);

    let mut tokens = Vec::new();
    let mut floor = 0_usize;
    let mut i = 0_usize;

    while i < len {
        let ch = chars[i].1;

        // 1. Explicit Aozora / web-novel pipe ruby: `｜base《reading》` or `|base《reading》`
        if (ch == '｜' || ch == '|') && i >= floor {
            let base_start_idx = i + 1;
            let mut open_idx = None;
            for (j, &(_, c)) in chars
                .iter()
                .enumerate()
                .take((base_start_idx + 21).min(len))
                .skip(base_start_idx)
            {
                if c == '\n' || c == '\r' || c == '｜' || c == '|' {
                    break;
                }
                if c == '《' {
                    open_idx = Some(j);
                    break;
                }
            }
            if let Some(open) = open_idx
                && open > base_start_idx
            {
                let read_start_idx = open + 1;
                let mut close_idx = None;
                for (k, &(_, c)) in chars
                    .iter()
                    .enumerate()
                    .take((read_start_idx + 25).min(len))
                    .skip(read_start_idx)
                {
                    if c == '\n' || c == '\r' {
                        break;
                    }
                    if c == '》' {
                        close_idx = Some(k);
                        break;
                    }
                }
                if let Some(close) = close_idx {
                    let reading_slice = &text[byte_at(read_start_idx)..byte_at(close)];
                    if is_explicit_ruby_reading(reading_slice) {
                        tokens.push(RubyToken {
                            full_start: byte_at(i),
                            base: byte_at(base_start_idx)..byte_at(open),
                            reading: byte_at(read_start_idx)..byte_at(close),
                            full_end: byte_at(close + 1),
                        });
                        floor = close + 1;
                        i = close + 1;
                        continue;
                    }
                }
            }
        }

        // 2. Implicit Kanji ruby: `<Kanji run>《<kana>》` or EPUB `<Kanji run>（<kana>）`
        if (ch == '《' || ch == '（') && i > floor {
            let close_delim = if ch == '《' { '》' } else { '）' };
            let mut base_start_idx = i;
            while base_start_idx > floor
                && i - base_start_idx < 12
                && is_kanji_like(chars[base_start_idx - 1].1)
            {
                base_start_idx -= 1;
            }
            if base_start_idx < i {
                // Include an immediately preceding `｜` or `|` if present for `（...）` too.
                let full_start_idx = if base_start_idx > floor
                    && matches!(chars[base_start_idx - 1].1, '｜' | '|')
                {
                    base_start_idx - 1
                } else {
                    base_start_idx
                };
                let read_start_idx = i + 1;
                let mut close_idx = None;
                for (k, &(_, c)) in chars
                    .iter()
                    .enumerate()
                    .take((read_start_idx + 25).min(len))
                    .skip(read_start_idx)
                {
                    if c == '\n' || c == '\r' {
                        break;
                    }
                    if c == close_delim {
                        close_idx = Some(k);
                        break;
                    }
                }
                if let Some(close) = close_idx {
                    let reading_slice = &text[byte_at(read_start_idx)..byte_at(close)];
                    if is_pure_kana_reading(reading_slice) {
                        tokens.push(RubyToken {
                            full_start: byte_at(full_start_idx),
                            base: byte_at(base_start_idx)..byte_at(i),
                            reading: byte_at(read_start_idx)..byte_at(close),
                            full_end: byte_at(close + 1),
                        });
                        floor = close + 1;
                        i = close + 1;
                        continue;
                    }
                }
            }
        }

        i += 1;
    }

    tokens
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_epub_and_aozora_ruby_without_touching_chinese_titles_or_asides() {
        let sample = "東京（とうきょう）駅で｜超電磁砲《レールガン》と雪国《ゆきぐに》を読む。";
        let tokens = find_ruby(sample);
        let pairs: Vec<(&str, &str)> = tokens
            .iter()
            .map(|t| (&sample[t.base.clone()], &sample[t.reading.clone()]))
            .collect();
        assert_eq!(
            pairs,
            vec![
                ("東京", "とうきょう"),
                ("超電磁砲", "レールガン"),
                ("雪国", "ゆきぐに"),
            ]
        );

        // Chinese book titles and kanji parenthetical remarks are untouched.
        let chinese = "他正在读《雪国》（川端康成著）与《银河铁道之夜》。";
        assert!(find_ruby(chinese).is_empty());
    }
}
