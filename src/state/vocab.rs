//! Offline dictionary index and vocabulary notebook actions.

use std::path::PathBuf;

use kanso_core::now_ms;
use kanso_formats::ChapterBody;
use kanso_store::VocabEntry;
use nsh_core::file_dialog::{FileFilter, OpenDialog};
use nsh_core::prelude::*;

use crate::dict::{DictEntry, OfflineDict};

use super::AppState;

impl AppState {
    /// `(dictionary_files, indexed_entries)` loaded in the offline dictionary.
    pub fn dict_stats(&self) -> (usize, usize) {
        self.dict_stats.get()
    }

    /// 0ms offline lookup for a selected word or short phrase.
    pub fn lookup_word(&self, query: &str) -> Vec<DictEntry> {
        let _ = self.dict_stats.get();
        self.offline_dict.borrow().lookup(query)
    }

    /// All saved vocabulary entries, newest first.
    pub fn vocab_entries(&self) -> Vec<VocabEntry> {
        self.vocab.get()
    }

    /// Opens a native file dialog to import a TSV / StarDict tabfile / CC-CEDICT
    /// offline dictionary into `<data_dir>/dictionaries/`.
    pub fn import_dictionary(&self) {
        let Some(dict_dir) = self.dict_dir.clone() else {
            return;
        };
        let picked = pick_paths(
            OpenDialog::files()
                .filter(FileFilter::new(
                    "Dictionaries",
                    ["tsv", "txt", "u8", "cedict", "tab"],
                ))
                .button_label("Import"),
        );
        let state = self.clone();
        Owner::detached().run(move || {
            spawn(async move {
                let Some(path) = picked.await.ok().flatten().and_then(|mut list| list.pop()) else {
                    return;
                };
                let target_dir = dict_dir.clone();
                let outcome = blocking(move || copy_and_reload_dict(&path, &target_dir)).await;
                match outcome {
                    Ok(Ok(index)) => {
                        let counts = (index.dict_count(), index.entry_count());
                        *state.offline_dict.borrow_mut() = index;
                        state.dict_stats.set(counts);
                        state.flash_notice(
                            t!("vocab.dict_imported", dicts = counts.0, entries = counts.1)
                                .to_string()
                                .into(),
                        );
                    }
                    Ok(Err(err)) => {
                        state.flash_notice(format!("Dictionary import failed: {err}").into());
                    }
                    Err(_) => {}
                }
            });
        });
    }

    /// Saves the currently selected passage/word into the SQLite vocabulary book,
    /// enriching reading & meaning from the offline dictionary when available.
    pub fn save_selection_to_vocab(&self) {
        let Some(sel) = self.text_selection.get_untracked() else {
            return;
        };
        let word = sel.quote.trim().to_owned();
        if word.is_empty() {
            return;
        }
        let hits = self.offline_dict.borrow().lookup(&word);
        let (reading, meaning) = hits
            .first()
            .map(|h| (h.reading.clone(), h.meaning.clone()))
            .unwrap_or_default();
        let (book_id, book_title, context) = self
            .opened
            .get_untracked()
            .map(|open| {
                let body = match open.current().and_then(|c| c.body.as_ref()) {
                    Some(ChapterBody::Text(t)) => t.as_str(),
                    _ => "",
                };
                let ctx = extract_sentence_context(body, sel.start);
                (Some(open.book.id.clone()), open.book.title.clone(), ctx)
            })
            .unwrap_or((None, String::new(), String::new()));

        if let Some(store) = self.store.as_ref() {
            match store.add_vocab(
                book_id.as_ref(),
                &book_title,
                &word,
                &reading,
                &meaning,
                &context,
                now_ms(),
            ) {
                Ok(_) => {
                    if let Ok(rows) = store.vocab_entries() {
                        self.vocab.set(rows);
                    }
                    self.flash_notice(t!("vocab.saved", word = word).to_string().into());
                }
                Err(error) => {
                    log::warn!("vocab save: {error}");
                }
            }
        }
        self.clear_text_selection();
    }

    /// Removes one entry from the vocabulary notebook.
    pub fn remove_vocab_entry(&self, id: i64) {
        if let Some(store) = self.store.as_ref()
            && let Err(error) = store.remove_vocab(id)
        {
            log::warn!("vocab remove: {error}");
            return;
        }
        let mut rows = self.vocab.get_untracked();
        rows.retain(|entry| entry.id != id);
        self.vocab.set(rows);
    }

    /// Exports all saved vocabulary entries to an Anki-importable TSV file.
    pub fn export_vocab_anki(&self) {
        let Some(store) = self.store.as_ref() else {
            return;
        };
        let Some(dir) = self.exports_dir.as_ref() else {
            return;
        };
        let tsv = match store.export_vocab_anki_tsv() {
            Ok(data) => data,
            Err(error) => {
                log::warn!("vocab export: {error}");
                return;
            }
        };
        if let Err(error) = std::fs::create_dir_all(dir) {
            log::warn!("vocab export dir: {error}");
            return;
        }
        let path = dir.join("kanso-vocab-anki.tsv");
        match std::fs::write(&path, tsv) {
            Ok(()) => {
                self.flash_notice(
                    t!("vocab.exported", path = path.display().to_string())
                        .to_string()
                        .into(),
                );
            }
            Err(error) => {
                log::warn!("vocab export write: {error}");
            }
        }
    }
}

fn copy_and_reload_dict(src: &PathBuf, dir: &PathBuf) -> std::io::Result<OfflineDict> {
    std::fs::create_dir_all(dir)?;
    let file_name = src
        .file_name()
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "missing filename"))?;
    let dest = dir.join(file_name);
    if dest != *src {
        std::fs::copy(src, &dest)?;
    }
    Ok(OfflineDict::load_dir(dir))
}

pub(super) fn extract_sentence_context(text: &str, utf16_offset: u32) -> String {
    if text.is_empty() {
        return String::new();
    }
    let mut byte_idx = 0;
    let mut u16_pos = 0u32;
    for (i, ch) in text.char_indices() {
        if u16_pos >= utf16_offset {
            byte_idx = i;
            break;
        }
        u16_pos += ch.len_utf16() as u32;
        byte_idx = i + ch.len_utf8();
    }
    let is_stop = |c: char| matches!(c, '\n' | '。' | '！' | '？' | '.' | '!' | '?');
    let start = text[..byte_idx]
        .rfind(is_stop)
        .map(|i| i + text[i..].chars().next().map_or(0, char::len_utf8))
        .unwrap_or(0);
    let end = text[byte_idx..]
        .find(is_stop)
        .map(|rel| {
            let p = byte_idx + rel;
            p + text[p..].chars().next().map_or(0, char::len_utf8)
        })
        .unwrap_or(text.len());
    let snippet = text[start..end].trim();
    if snippet.chars().count() > 140 {
        let mut short: String = snippet.chars().take(140).collect();
        short.push('…');
        short
    } else {
        snippet.to_owned()
    }
}
