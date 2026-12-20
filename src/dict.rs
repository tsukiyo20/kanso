//! Zero-dependency offline dictionary index for 0ms raw-text lookup.
//!
//! Supports two ubiquitous plain-text formats stored under
//! `<data_dir>/dictionaries/`:
//! - **TSV / StarDict tabfile** (`.tsv`, `.txt`): `word\treading\tmeaning` or `word\tmeaning`
//! - **CC-CEDICT** (`.u8`, `.cedict`, `.txt`): `Traditional Simplified [pinyin] /def1/def2/`

use std::collections::HashMap;
use std::path::Path;

/// One dictionary entry returned by an offline lookup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DictEntry {
    /// Headword matched in the dictionary.
    pub headword: String,
    /// Optional phonetic reading (furigana, pinyin, IPA).
    pub reading: String,
    /// Concise definition text.
    pub meaning: String,
    /// Name of the dictionary file providing this entry.
    pub source: String,
}

/// In-memory hash index over all imported offline dictionaries.
#[derive(Debug, Default, Clone)]
pub struct OfflineDict {
    entries: HashMap<String, Vec<DictEntry>>,
    dict_count: usize,
    entry_count: usize,
}

impl OfflineDict {
    /// Loads every supported dictionary file inside `dir`.
    pub fn load_dir(dir: &Path) -> Self {
        let mut index = Self::default();
        let Ok(read_dir) = std::fs::read_dir(dir) else {
            return index;
        };
        let mut files: Vec<_> = read_dir
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file() && is_dict_file(p))
            .collect();
        files.sort();
        for path in files {
            if let Ok(content) = std::fs::read_to_string(&path) {
                let source = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("dict")
                    .to_owned();
                let added = index.load_str(&content, &source);
                if added > 0 {
                    index.dict_count += 1;
                }
            }
        }
        index
    }

    /// Parses one dictionary file's text into the index, returning how many
    /// entries were inserted.
    pub fn load_str(&mut self, text: &str, source: &str) -> usize {
        let mut added = 0;
        for raw_line in text.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((keys, entry)) = parse_cedict_line(line, source) {
                for key in keys {
                    self.insert(key, entry.clone());
                }
                added += 1;
                continue;
            }
            if let Some((key, entry)) = parse_tsv_line(line, source) {
                self.insert(key, entry);
                added += 1;
            }
        }
        added
    }

    fn insert(&mut self, key: String, entry: DictEntry) {
        let normalized = normalize_key(&key);
        if normalized.is_empty() {
            return;
        }
        let bucket = self.entries.entry(normalized).or_default();
        if bucket.len() < 8 {
            bucket.push(entry);
            self.entry_count += 1;
        }
    }

    /// Number of loaded dictionary files.
    pub fn dict_count(&self) -> usize {
        self.dict_count
    }

    /// Total indexed entries across all loaded dictionaries.
    pub fn entry_count(&self) -> usize {
        self.entry_count
    }

    /// Instant O(1) lookup for the selected text, with graceful prefix
    /// trimming of surrounding punctuation/whitespace.
    pub fn lookup(&self, query: &str) -> Vec<DictEntry> {
        let trimmed = trim_query(query);
        if trimmed.is_empty() {
            return Vec::new();
        }
        let key = normalize_key(trimmed);
        if let Some(hits) = self.entries.get(&key) {
            return hits.clone();
        }
        // Fallback: try longest prefix match up to 12 chars for CJK/JP phrases.
        let chars: Vec<char> = trimmed.chars().collect();
        let max_len = chars.len().min(12);
        for len in (2..max_len).rev() {
            let prefix: String = chars[..len].iter().collect();
            if let Some(hits) = self.entries.get(&normalize_key(&prefix)) {
                return hits.clone();
            }
        }
        Vec::new()
    }
}

fn is_dict_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "tsv" | "txt" | "u8" | "cedict" | "tab"
            )
        })
}

fn trim_query(q: &str) -> &str {
    q.trim_matches(|c: char| {
        c.is_whitespace()
            || matches!(
                c,
                '「' | '」'
                    | '『'
                    | '』'
                    | '（'
                    | '）'
                    | '。'
                    | '、'
                    | '，'
                    | '！'
                    | '？'
                    | '“'
                    | '”'
                    | '"'
                    | '\''
                    | '('
                    | ')'
                    | '.'
                    | ','
                    | '!'
                    | '?'
                    | ':'
                    | ';'
            )
    })
}

fn normalize_key(key: &str) -> String {
    key.trim().to_lowercase()
}

fn parse_tsv_line(line: &str, source: &str) -> Option<(String, DictEntry)> {
    let mut parts = line.split('\t');
    let headword = parts.next()?.trim();
    if headword.is_empty() {
        return None;
    }
    let second = parts.next()?.trim();
    let third = parts.next().map(str::trim);
    let (reading, meaning) = match third {
        Some(m) if !m.is_empty() => (second.to_owned(), m.to_owned()),
        _ => (String::new(), second.to_owned()),
    };
    if meaning.is_empty() {
        return None;
    }
    Some((
        headword.to_owned(),
        DictEntry {
            headword: headword.to_owned(),
            reading,
            meaning: meaning.replace("\\n", "; "),
            source: source.to_owned(),
        },
    ))
}

fn parse_cedict_line(line: &str, source: &str) -> Option<(Vec<String>, DictEntry)> {
    let bracket_start = line.find('[')?;
    let bracket_end = line[bracket_start + 1..].find(']')? + bracket_start + 1;
    let slash_start = line[bracket_end + 1..].find('/')? + bracket_end + 1;
    let slash_end = line.rfind('/')?;
    if slash_end <= slash_start {
        return None;
    }
    let head_part = line[..bracket_start].trim();
    let mut heads = head_part.split_whitespace();
    let trad = heads.next()?;
    let simp = heads.next().unwrap_or(trad);
    let reading = line[bracket_start + 1..bracket_end].trim().to_owned();
    let meaning = line[slash_start + 1..slash_end]
        .split('/')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("; ");
    if meaning.is_empty() {
        return None;
    }
    let mut keys = vec![trad.to_owned()];
    if simp != trad {
        keys.push(simp.to_owned());
    }
    Some((
        keys,
        DictEntry {
            headword: simp.to_owned(),
            reading,
            meaning,
            source: source.to_owned(),
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tsv_and_cedict_and_looks_up_in_constant_time() {
        let mut dict = OfflineDict::default();
        let added = dict.load_str(
            "# comment\n\
             桜\tさくら\tcherry blossom\n\
             ephemeral\tlasting for a very short time\n\
             簡素 简素 [jian3 su4] /simple/plain/unadorned/\n",
            "sample",
        );
        assert_eq!(added, 3);

        let jp = dict.lookup("「桜」");
        assert_eq!(jp.len(), 1);
        assert_eq!(jp[0].reading, "さくら");
        assert_eq!(jp[0].meaning, "cherry blossom");

        let en = dict.lookup("Ephemeral.");
        assert_eq!(en.len(), 1);
        assert_eq!(en[0].meaning, "lasting for a very short time");

        let zh = dict.lookup("簡素");
        assert_eq!(zh.len(), 1);
        assert_eq!(zh[0].reading, "jian3 su4");
        assert_eq!(zh[0].meaning, "simple; plain; unadorned");
    }

    #[test]
    fn loads_directory_of_multiple_dicts_and_falls_back_to_longest_prefix() {
        let dir = std::env::temp_dir().join(format!(
            "kanso-dict-{}-{}",
            std::process::id(),
            kanso_core::now_ms()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("jp.tsv"), "夜空\tよぞら\tnight sky\n").unwrap();
        std::fs::write(
            dir.join("cedict.u8"),
            "星屑 星屑 [xing1 xie4] /stardust/starlight/\n",
        )
        .unwrap();
        std::fs::write(dir.join("ignored.json"), "{}").unwrap();

        let index = OfflineDict::load_dir(&dir);
        std::fs::remove_dir_all(&dir).unwrap();

        assert_eq!(index.dict_count(), 2);
        assert!(index.entry_count() >= 2);
        // Longest prefix fallback when selection includes trailing particles.
        let hit = index.lookup("夜空に輝く");
        assert_eq!(hit.len(), 1);
        assert_eq!(hit[0].headword, "夜空");
        assert_eq!(hit[0].reading, "よぞら");
    }
}
