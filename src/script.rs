//! Display-only script and variant conversion with preserved source UTF-16 anchors.
use opencc_fmmseg::OpenCC;
use std::sync::OnceLock;

#[derive(Default, PartialEq, Eq, Clone, Copy, Debug)]
pub enum Script {
    #[default]
    Original,
    Simplified,
    Traditional,
    Taiwan,
    HongKong,
}

impl Script {
    #[cfg(test)]
    const ALL: [Self; 5] = [
        Self::Original,
        Self::Simplified,
        Self::Traditional,
        Self::Taiwan,
        Self::HongKong,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::Original => "original",
            Self::Simplified => "simplified",
            Self::Traditional => "traditional",
            Self::Taiwan => "taiwan",
            Self::HongKong => "hongkong",
        }
    }

    pub fn from_key(key: &str) -> Self {
        match key {
            "simplified" => Self::Simplified,
            "traditional" => Self::Traditional,
            "taiwan" => Self::Taiwan,
            "hongkong" => Self::HongKong,
            _ => Self::Original,
        }
    }

    pub fn convert(self, body: &str) -> String {
        static DICT: OnceLock<OpenCC> = OnceLock::new();
        if self == Self::Original || body.is_empty() {
            return body.to_owned();
        }
        let cc = DICT.get_or_init(|| {
            let mut cc = OpenCC::new();
            cc.set_parallel(false);
            cc
        });
        let mut output = String::with_capacity(body.len());
        for line in body.split_inclusive('\n') {
            let converted = convert_line(cc, self, line);
            push_anchor_safe(&mut output, line, &converted, |ch| {
                let mut buf = [0_u8; 4];
                convert_line(cc, self, ch.encode_utf8(&mut buf))
            });
        }
        output
    }
}

fn convert_line(cc: &OpenCC, mode: Script, input: &str) -> String {
    match mode {
        Script::Original => input.to_owned(),
        Script::Simplified => {
            // Normalize Taiwan/HK variants first so orthodox variants map cleanly.
            let std_trad = cc.tw2t(&cc.hk2t(input, false), false);
            cc.t2s(&std_trad, false)
        }
        Script::Traditional => cc.s2t(input, false),
        Script::Taiwan => {
            // Both Simplified (`s2tw`) and generic/HK Traditional (`t2tw`)
            // normalize into Taiwan orthodox variants (`裡`, `線`, `為`, `著`, `汙`).
            let trad = cc.s2tw(input, false);
            cc.t2tw(&trad, false)
        }
        Script::HongKong => {
            // Both Simplified (`s2hk`) and generic/TW Traditional (`t2hk`)
            // normalize into Hong Kong orthodox variants (`裏`, `綫`, `爲`, `説`).
            let trad = cc.s2hk(input, false);
            cc.t2hk(&trad, false)
        }
    }
}

/// Appends `converted` when its UTF-16 unit lengths match `source` 1-for-1;
/// if a rare astral/BMP variant or multi-character phrase altered lengths,
/// falls back character-by-character so a single rare character never aborts
/// conversion for the rest of the paragraph.
fn push_anchor_safe(
    output: &mut String,
    source: &str,
    converted: &str,
    mut per_char: impl FnMut(char) -> String,
) {
    if source
        .chars()
        .map(char::len_utf16)
        .eq(converted.chars().map(char::len_utf16))
    {
        output.push_str(converted);
        return;
    }
    for src_ch in source.chars() {
        if src_ch.is_ascii() {
            output.push(src_ch);
            continue;
        }
        let mapped = per_char(src_ch);
        let mut chars = mapped.chars();
        if let (Some(dst_ch), None) = (chars.next(), chars.next())
            && dst_ch.len_utf16() == src_ch.len_utf16()
        {
            output.push(dst_ch);
        } else {
            output.push(src_ch);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chinese_scripts_and_regional_variants_preserve_source_anchors() {
        let body = "阅读📚\n图书馆里的一根线，说着故事。";
        let traditional = Script::Traditional.convert(body);
        assert!(traditional.starts_with("閱讀📚\n圖書館"));
        assert_eq!(Script::Simplified.convert(&traditional), body);

        // Taiwan orthodox variants (`溫`, `戶`, `悅`, `裡`) vs Hong Kong variants (`温`, `户`, `悦`)
        let taiwan = Script::Taiwan.convert("房间裏面温暖的窗户令人喜悦。");
        assert!(taiwan.contains('裡'));
        assert!(taiwan.contains('溫'));
        assert!(taiwan.contains('戶'));
        assert!(taiwan.contains('悅'));

        let hk = Script::HongKong.convert(&taiwan);
        assert!(hk.contains('温'));
        assert!(hk.contains('户'));
        assert!(hk.contains('悦'));
        assert_eq!(
            Script::Simplified.convert(&hk),
            "房间里面温暖的窗户令人喜悦。"
        );

        for mode in Script::ALL {
            assert_eq!(Script::from_key(mode.key()), mode);
            let converted = mode.convert(body);
            assert!(
                converted
                    .chars()
                    .map(char::len_utf16)
                    .eq(body.chars().map(char::len_utf16))
            );
        }
    }
}
