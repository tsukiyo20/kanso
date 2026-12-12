//! Right-to-left CJK columns. The original UTF-16 positions remain the
//! canonical anchors even when a vertical presentation form is substituted.
use unicode_segmentation::UnicodeSegmentation;

#[derive(Debug, PartialEq)]
pub struct Column {
    pub start: u32,
    pub text: String,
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
        "（" => "︵",
        "）" => "︶",
        "《" => "︽",
        "》" => "︾",
        "【" => "︻",
        "】" => "︼",
        "…" => "︙",
        "—" | "ー" => "丨",
        _ => g,
    }
}

/// Move punctuation together with its neighbor; keep small kana and
/// combining marks on the correct line without altering the source.
pub fn columns(text: &str, capacity: usize) -> Vec<Column> {
    let mut result = Vec::new();
    let mut offset = 0;
    let capacity = capacity.max(3);
    for line in text.split_inclusive('\n') {
        let mut pos = 0;
        let glyphs: Vec<_> = line.trim_end_matches('\n').graphemes(true).collect();
        if glyphs.is_empty() {
            result.push(Column {
                start: offset,
                text: String::new(),
            });
        }
        while pos < glyphs.len() {
            let mut end = (pos + capacity).min(glyphs.len());
            while end < glyphs.len()
                && end > pos + 1
                && ("、。，：；？！）〉》】」』…ぁぃぅぇぉっゃゅょァィゥェォッャュョー"
                    .contains(glyphs[end])
                    || "「『（《【〈".contains(glyphs[end - 1]))
            {
                end -= 1;
            }
            let start = offset;
            let mut display = String::new();
            for &g in &glyphs[pos..end] {
                if !display.is_empty() {
                    display.push('\n');
                }
                display.push_str(vertical_form(g));
                offset += g.encode_utf16().count() as u32;
            }
            result.push(Column {
                start,
                text: display,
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
}
