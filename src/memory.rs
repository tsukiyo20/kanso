//! Story cards are ordinary notes with portable Markdown tags. They remain
//! searchable, exportable and syncable even in older readers.
use kanso_core::Annotation;

pub(crate) const TAGS: [&str; 5] = ["#person", "#event", "#clue", "#world", "#link"];

pub(crate) fn split(note: &str) -> (Option<usize>, &str) {
    let (tag, body) = note.split_once(char::is_whitespace).unwrap_or((note, ""));
    match TAGS.iter().position(|t| *t == tag) {
        Some(i) => (Some(i), body.trim_start()),
        None => (None, note),
    }
}

pub(crate) fn toggle(note: &str, kind: usize) -> String {
    let (current, rest) = split(note);
    if current == Some(kind) {
        rest.to_owned()
    } else {
        format!("{} {rest}", TAGS[kind])
    }
}

pub(crate) fn visible(a: &Annotation, chapter: usize, limit: u32) -> bool {
    split(&a.note).0.is_some()
        && (a.chapter < chapter
            || (a.chapter == chapter && a.offset < limit && a.end_offset <= limit))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn story_tags_keep_text_and_exclude_unread_anchors() {
        assert_eq!(toggle("#person Alice", 2), "#clue Alice");
        assert_eq!(toggle("#link Alice → Ben", 4), "Alice → Ben");
        assert_eq!(split("#personality trait").0, None);
        let a = Annotation {
            id: 1,
            book_id: "id".into(),
            chapter: 1,
            offset: 8,
            end_offset: 13,
            quote: "Alice".into(),
            note: "#person courier".into(),
            color: kanso_core::HighlightTone::Yellow,
            created_at: 0,
            updated_at: 0,
        };
        assert!(visible(&a, 1, 13));
        assert!(!visible(&a, 1, 12));
        assert!(!visible(&a, 0, u32::MAX));
        assert!(visible(&a, 2, 0));
    }
}
