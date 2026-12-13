//! Display-only script conversion with original UTF-16 anchors.
use opencc_fmmseg::OpenCC;
use std::sync::OnceLock;

#[derive(Default, PartialEq, Eq, Clone, Copy, Debug)]
pub enum Script {
    #[default]
    Original,
    Simplified,
    Traditional,
}

impl Script {
    pub fn key(self) -> &'static str {
        match self {
            Self::Original => "original",
            Self::Simplified => "simplified",
            Self::Traditional => "traditional",
        }
    }
    pub fn from_key(key: &str) -> Self {
        match key {
            "simplified" => Self::Simplified,
            "traditional" => Self::Traditional,
            _ => Self::Original,
        }
    }
    pub fn convert(self, body: &str) -> String {
        static DICT: OnceLock<OpenCC> = OnceLock::new();
        if self == Self::Original {
            return body.to_owned();
        }
        let cc = DICT.get_or_init(|| {
            let mut cc = OpenCC::new();
            cc.set_parallel(false);
            cc
        });
        let mut output = String::with_capacity(body.len());
        for line in body.split_inclusive('\n') {
            let converted = if self == Self::Traditional {
                cc.s2t(line, false)
            } else {
                cc.t2s(line, false)
            };
            // A rare variant may occupy a different number of UTF-16 units.
            // Keep the source line if conversion would shift a saved anchor.
            if line
                .chars()
                .map(char::len_utf16)
                .eq(converted.chars().map(char::len_utf16))
            {
                output.push_str(&converted);
            } else {
                output.push_str(line);
            }
        }
        output
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chinese_scripts_preserve_source_anchors() {
        let body = "阅读📚\n图书馆里的一本书。";
        let traditional = Script::Traditional.convert(body);
        assert!(traditional.starts_with("閱讀📚\n圖書館"));
        assert_eq!(Script::Simplified.convert(&traditional), body);
        for mode in [Script::Original, Script::Traditional, Script::Simplified] {
            assert_eq!(Script::from_key(mode.key()), mode);
            assert!(
                mode.convert(body)
                    .chars()
                    .map(char::len_utf16)
                    .eq(body.chars().map(char::len_utf16))
            );
        }
    }
}
