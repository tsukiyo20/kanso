//! Story cards are ordinary notes with portable Markdown tags. They remain
//! searchable, exportable and syncable even in older readers.
use kanso_core::Annotation;

pub(crate) const TAGS: [&str; 6] = ["#person", "#event", "#clue", "#world", "#link", "#scene"];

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

pub(crate) fn visible(a: &Annotation, chapter: usize, limit: u32, comic: bool) -> bool {
    split(&a.note).0.is_some()
        && (a.chapter < chapter
            || (a.chapter == chapter && a.offset < limit && (comic || a.end_offset <= limit)))
}

pub fn scene_key(note: &str) -> Option<String> {
    let (tag, key) = split(note);
    let key = key
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    (tag == Some(5) && !key.is_empty()).then_some(key)
}

/// Only explicit edges become navigation. Keep the rest of the note free-form.
pub fn relation(note: &str) -> Option<(&str, &str)> {
    let (Some(4), body) = split(note) else {
        return None;
    };
    let pair = body.split(['：', ':', '\n']).next()?;
    let (a, b) = pair.split_once('→').or_else(|| pair.split_once("->"))?;
    let (a, b) = (a.trim(), b.trim());
    if [a, b]
        .iter()
        .any(|s| s.is_empty() || s.chars().count() > 32 || s.contains('→') || s.contains("->"))
        || a == b
    {
        return None;
    }
    Some((a, b))
}

pub fn mentions(note: &str, quote: &str, query: &str) -> bool {
    let q = query.trim().to_lowercase();
    q.is_empty() || split(note).1.to_lowercase().contains(&q) || quote.to_lowercase().contains(&q)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn story_relations_only_follow_explicit_names() {
        assert_eq!(
            relation("#link 林澈 → 守塔人：借钥匙"),
            Some(("林澈", "守塔人"))
        );
        assert_eq!(
            relation("#link Ada Lee -> Lin: mail"),
            Some(("Ada Lee", "Lin"))
        );
        for bad in [
            "#clue A → B",
            "#link → B",
            "#link A → B → C",
            "#link Alice → Alice",
        ] {
            assert_eq!(relation(bad), None);
        }
        assert!(mentions(
            "#clue Blue envelope",
            "Ada Lee came in",
            "ada lee"
        ));
        assert!(mentions("#link 林澈 → 守塔人", "钥匙", "林澈"));
        assert!(!mentions("#link 林澈 → 守塔人", "钥匙", "link"));
    }

    #[test]
    fn scenes_require_the_same_explicit_nonempty_key() {
        assert_eq!(
            scene_key("#scene  Last   Train"),
            scene_key("#scene last train")
        );
        assert_ne!(
            scene_key("#scene last train"),
            scene_key("#scene first train")
        );
        assert_eq!(scene_key("#scene "), None);
        assert_eq!(scene_key("#event Last Train"), None);
    }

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
        assert!(visible(&a, 1, 13, false));
        assert!(visible(&a, 1, 9, true));
        assert!(!visible(&a, 1, 8, true));
        assert!(!visible(&a, 1, 12, false));
        assert!(!visible(&a, 0, u32::MAX, false));
        assert!(visible(&a, 2, 0, false));
    }
}
