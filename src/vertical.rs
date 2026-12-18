//! Right-to-left CJK columns with JIS X 4051 kinsoku line-breaking and
//! optional side-by-side furigana (振り仮名). The original UTF-16 positions
//! remain the canonical anchors even when vertical presentation forms are
//! substituted or furigana readings are lifted beside the column.
use unicode_segmentation::UnicodeSegmentation;

use crate::ruby::find_ruby;

/// One furigana reading placed alongside `row..row + span` of a vertical column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RubySide {
    /// Starting glyph row inside the column (counted from zero).
    pub row: usize,
    /// How many base glyph rows this reading spans.
    pub span: usize,
    /// Vertical reading string (`\n`-separated kana).
    pub reading: String,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Column {
    pub start: u32,
    pub text: String,
    pub rubies: Vec<RubySide>,
}

fn vertical_form(g: &str) -> &str {
    match g {
        "。" => "︒",
        "、" => "︑",
        "，" => "︐",
        "：" => "︓",
        "；" => "︔",
        "！" => "︕",
        "？" => "︖",
        "「" => "﹁",
        "」" => "﹂",
        "『" => "﹃",
        "』" => "﹄",
        "（" | "(" => "︵",
        "）" | ")" => "︶",
        "《" => "︽",
        "》" => "︾",
        "〈" => "︿",
        "〉" => "﹀",
        "【" => "︻",
        "】" => "︼",
        "〔" => "︹",
        "〕" => "︺",
        "［" | "[" => "﹇",
        "］" | "]" => "﹈",
        "｛" | "{" => "︷",
        "｝" | "}" => "︸",
        "…" => "︙",
        "‥" => "︰",
        "―" | "—" => "︱",
        "–" => "︲",
        "ー" | "〜" | "～" => "丨",
        _ => g,
    }
}

/// Characters forbidden at the top of a new vertical column (行頭禁則).
fn forbidden_at_column_start(g: &str) -> bool {
    matches!(
        g,
        "、" | "。"
            | "，"
            | "："
            | "；"
            | "？"
            | "！"
            | "）"
            | ")"
            | "〉"
            | "》"
            | "】"
            | "〕"
            | "］"
            | "]"
            | "｝"
            | "}"
            | "」"
            | "』"
            | "…"
            | "‥"
            | "ー"
            | "〜"
            | "～"
            | "々"
            | "ゝ"
            | "ゞ"
            | "ヽ"
            | "ヾ"
            | "ぁ"
            | "ぃ"
            | "ぅ"
            | "ぇ"
            | "ぉ"
            | "っ"
            | "ゃ"
            | "ゅ"
            | "ょ"
            | "ゎ"
            | "ァ"
            | "ィ"
            | "ゥ"
            | "ェ"
            | "ォ"
            | "ッ"
            | "ャ"
            | "ュ"
            | "ョ"
            | "ヮ"
            | "ヵ"
            | "ヶ"
    )
}

/// Opening brackets forbidden at the bottom of a vertical column (行末禁則).
fn forbidden_at_column_end(g: &str) -> bool {
    matches!(
        g,
        "「" | "『" | "（" | "(" | "《" | "【" | "〈" | "〔" | "［" | "[" | "｛" | "{"
    )
}

struct Unit<'a> {
    glyph: &'a str,
    /// Canonical UTF-16 offset where this glyph begins in `text`.
    utf16_start: u32,
    /// Non-zero on the first glyph of a ruby base: `(base_glyph_len, reading)`.
    ruby_head: Option<(usize, String)>,
}

fn vertical_reading(raw: &str) -> String {
    let mut out = String::new();
    for g in raw.trim().graphemes(true) {
        if g.trim().is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(vertical_form(g));
    }
    out
}

fn line_units<'a>(line_no_nl: &'a str, base_offset: &mut u32) -> Vec<Unit<'a>> {
    let tokens = find_ruby(line_no_nl);
    if tokens.is_empty() {
        let mut units = Vec::new();
        for g in line_no_nl.graphemes(true) {
            let start = *base_offset;
            *base_offset += g.encode_utf16().count() as u32;
            units.push(Unit {
                glyph: g,
                utf16_start: start,
                ruby_head: None,
            });
        }
        return units;
    }

    let mut units = Vec::new();
    let mut cursor = 0_usize;
    for token in tokens {
        if token.full_start > cursor {
            for g in line_no_nl[cursor..token.full_start].graphemes(true) {
                let start = *base_offset;
                *base_offset += g.encode_utf16().count() as u32;
                units.push(Unit {
                    glyph: g,
                    utf16_start: start,
                    ruby_head: None,
                });
            }
        }
        let token_start_offset = *base_offset;
        let prefix_u16 = line_no_nl[token.full_start..token.base.start]
            .encode_utf16()
            .count() as u32;
        let base_str = &line_no_nl[token.base.clone()];
        let base_glyphs: Vec<&str> = base_str.graphemes(true).collect();
        let reading = vertical_reading(&line_no_nl[token.reading]);
        let full_u16 = line_no_nl[token.full_start..token.full_end]
            .encode_utf16()
            .count() as u32;

        let mut running = token_start_offset + prefix_u16;
        for (idx, &g) in base_glyphs.iter().enumerate() {
            let utf16_start = if idx == 0 {
                token_start_offset
            } else {
                running
            };
            running += g.encode_utf16().count() as u32;
            units.push(Unit {
                glyph: g,
                utf16_start,
                ruby_head: (idx == 0 && !reading.is_empty())
                    .then(|| (base_glyphs.len(), reading.clone())),
            });
        }
        *base_offset = token_start_offset + full_u16;
        cursor = token.full_end;
    }
    if cursor < line_no_nl.len() {
        for g in line_no_nl[cursor..].graphemes(true) {
            let start = *base_offset;
            *base_offset += g.encode_utf16().count() as u32;
            units.push(Unit {
                glyph: g,
                utf16_start: start,
                ruby_head: None,
            });
        }
    }
    units
}

#[cfg(test)]
pub fn columns(text: &str, capacity: usize) -> Vec<Column> {
    columns_with_ruby(text, capacity, true)
}

/// Vertical right-to-left columns with optional furigana side rails.
pub fn columns_with_ruby(text: &str, capacity: usize, show_ruby: bool) -> Vec<Column> {
    let mut result = Vec::new();
    let mut offset = 0_u32;
    let capacity = capacity.max(3);
    for line in text.split_inclusive('\n') {
        let stripped = line.trim_end_matches('\n');
        let units = line_units(stripped, &mut offset);
        if units.is_empty() {
            result.push(Column {
                start: offset,
                text: String::new(),
                rubies: Vec::new(),
            });
        }
        let mut pos = 0_usize;
        while pos < units.len() {
            let mut end = (pos + capacity).min(units.len());
            // Keep a multi-kanji ruby word intact when it fits in a column.
            for (idx, unit) in units.iter().enumerate().take(end).skip(pos + 1) {
                if let Some((span, _)) = unit.ruby_head
                    && idx + span > end
                    && span <= capacity
                {
                    end = idx;
                    break;
                }
            }
            while end < units.len()
                && end > pos + 1
                && (forbidden_at_column_start(units[end].glyph)
                    || forbidden_at_column_end(units[end - 1].glyph))
            {
                end -= 1;
            }
            let start = units[pos].utf16_start;
            let mut display = String::new();
            let mut rubies = Vec::new();
            for (row, unit) in units[pos..end].iter().enumerate() {
                if !display.is_empty() {
                    display.push('\n');
                }
                display.push_str(vertical_form(unit.glyph));
                if show_ruby && let Some((span, ref reading)) = unit.ruby_head {
                    rubies.push(RubySide {
                        row,
                        span: span.min(end - pos - row).max(1),
                        reading: reading.clone(),
                    });
                }
            }
            result.push(Column {
                start,
                text: display,
                rubies,
            });
            pos = end;
        }
        if line.ends_with('\n') {
            offset += 1;
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn vertical_columns_keep_punctuation_and_utf16_anchors() {
        let c = columns("雪🌙道。\n\n朝「旅人」", 3);
        assert_eq!(c[0].text, "雪\n🌙");
        assert_eq!(c[1].start, 3);
        assert_eq!(c[1].text, "道\n︒");
        assert_eq!(c[2].start, 6);
        assert_eq!(c[3].start, 7);
        assert!(c.iter().all(|col| !col.text.ends_with('﹁')));
        assert_eq!(columns("がくせい", 3)[1].start, 4);
    }

    #[test]
    fn vertical_ruby_lifts_furigana_beside_kanji_and_preserves_utf16_offsets() {
        // "東京（とうきょう）駅" -> 東(1)+京(1)+（(1)+とうきょう(5)+）(1)+駅(1) = 10 units before の
        let sample = "東京（とうきょう）駅の朝\n｜超電磁砲《レールガン》";
        let cols = columns_with_ruby(sample, 3, true);
        assert_eq!(cols[0].start, 0);
        assert_eq!(cols[0].text, "東\n京\n駅");
        assert_eq!(
            cols[0].rubies,
            vec![RubySide {
                row: 0,
                span: 2,
                reading: "と\nう\nき\nょ\nう".to_owned(),
            }]
        );
        // Next column starts at `の`, exact source UTF-16 offset 10!
        assert_eq!(cols[1].start, 10);
        assert_eq!(cols[1].text, "の\n朝");
        // Line 2 starts at offset 13 (`10 + 2(の朝) + 1(\n)`).
        assert_eq!(cols[2].start, 13);
        assert_eq!(cols[2].text, "超\n電\n磁");
        assert_eq!(cols[2].rubies[0].reading, "レ\n丨\nル\nガ\nン");

        // Hiding ruby omits side notes while keeping identical UTF-16 anchors.
        let hidden = columns_with_ruby(sample, 3, false);
        assert!(hidden[0].rubies.is_empty());
        assert_eq!(hidden[1].start, 10);
    }
}
