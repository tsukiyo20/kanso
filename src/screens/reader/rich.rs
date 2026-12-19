//! Rich-text prose span builder combining EPUB inline emphasis (`<b>`, `<i>`,
//! `<blockquote>`), clickable EPUB footnote markers, and Japanese furigana
//! (`振り仮名`) without ever altering the underlying UTF-16 character stream.

use kanso_formats::{FootnoteRef, TextStyleKind, TextStyleRun};
use nsh_core::prelude::*;

use crate::state::AppState;
use crate::ui::tokens::palette;

#[derive(Clone, Copy, PartialEq, Eq)]
enum RubyPart {
    None,
    Pipe,
    Reading,
}

/// Converts UTF-16 code unit offset `u16_off` into a valid UTF-8 byte index in `s`.
fn utf16_to_byte(offsets: &[(u32, usize)], total_len: usize, u16_off: u32) -> usize {
    match offsets.binary_search_by_key(&u16_off, |&(u, _)| u) {
        Ok(i) => offsets[i].1,
        Err(i) => offsets.get(i).map_or(total_len, |&(_, b)| b),
    }
}

/// Builds an NSH `Text` element covering every byte of `body` verbatim while
/// styling EPUB emphasis runs, clickable footnote references, and Japanese ruby.
pub(super) fn prose_text(
    state: AppState,
    body: String,
    styles: &[TextStyleRun],
    footnotes: &[FootnoteRef],
    show_ruby: bool,
    font_size: f32,
    muted: AdaptiveColor,
) -> nsh_core::element::Text {
    let ruby_tokens = if show_ruby {
        crate::ruby::find_ruby(&body)
    } else {
        Vec::new()
    };
    if styles.is_empty() && footnotes.is_empty() && ruby_tokens.is_empty() {
        return text(body);
    }

    // Build a UTF-16 offset -> UTF-8 byte index table only when needed.
    let mut u16_map: Vec<(u32, usize)> = Vec::new();
    if !styles.is_empty() || !footnotes.is_empty() {
        let mut u16_pos = 0u32;
        for (b, ch) in body.char_indices() {
            u16_map.push((u16_pos, b));
            u16_pos += ch.len_utf16() as u32;
        }
        u16_map.push((u16_pos, body.len()));
    }

    let style_bytes: Vec<(usize, usize, TextStyleKind)> = styles
        .iter()
        .filter_map(|run| {
            let s = utf16_to_byte(&u16_map, body.len(), run.start);
            let e = utf16_to_byte(&u16_map, body.len(), run.end);
            (e > s).then_some((s, e, run.kind))
        })
        .collect();

    let fn_bytes: Vec<(usize, usize, &FootnoteRef)> = footnotes
        .iter()
        .filter_map(|fn_ref| {
            let s = utf16_to_byte(&u16_map, body.len(), fn_ref.start);
            let e = utf16_to_byte(&u16_map, body.len(), fn_ref.end);
            (e > s).then_some((s, e, fn_ref))
        })
        .collect();

    let mut cuts =
        Vec::with_capacity(2 + style_bytes.len() * 2 + fn_bytes.len() * 2 + ruby_tokens.len() * 4);
    cuts.push(0);
    cuts.push(body.len());
    for &(s, e, _) in &style_bytes {
        cuts.push(s);
        cuts.push(e);
    }
    for &(s, e, _) in &fn_bytes {
        cuts.push(s);
        cuts.push(e);
    }
    for token in &ruby_tokens {
        cuts.push(token.full_start);
        cuts.push(token.base.start);
        cuts.push(token.base.end);
        cuts.push(token.full_end);
    }
    cuts.sort_unstable();
    cuts.dedup();

    let ruby_size = (font_size * 0.65).round().max(10.0);
    let pipe_size = (font_size * 0.5).round().max(8.0);
    let fn_size = (font_size * 0.72).round().max(11.0);
    let accent = palette().accent;

    let mut root = text("");
    for pair in cuts.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if b <= a {
            continue;
        }
        let slice = &body[a..b];
        let style = style_bytes
            .iter()
            .find(|&&(s, e, _)| s <= a && b <= e)
            .map(|&(_, _, k)| k);
        let footnote = fn_bytes
            .iter()
            .find(|&&(s, e, _)| s <= a && b <= e)
            .map(|&(_, _, f)| f);
        let ruby = ruby_tokens
            .iter()
            .find_map(|t| {
                if t.full_start <= a && b <= t.base.start {
                    Some(RubyPart::Pipe)
                } else if t.base.end <= a && b <= t.full_end {
                    Some(RubyPart::Reading)
                } else {
                    None
                }
            })
            .unwrap_or(RubyPart::None);

        if style.is_none() && footnote.is_none() && ruby == RubyPart::None {
            root = root.child(slice.to_owned());
            continue;
        }

        let mut span = text(slice.to_owned());
        match style {
            Some(TextStyleKind::Bold) => {
                span = span.font_weight(FontWeight::SEMIBOLD);
            }
            Some(TextStyleKind::Italic) => {
                span = span.italic();
            }
            Some(TextStyleKind::BoldItalic) => {
                span = span.font_weight(FontWeight::SEMIBOLD).italic();
            }
            Some(TextStyleKind::Quote) => {
                span = span.italic().text_color(muted);
            }
            None => {}
        }
        match ruby {
            RubyPart::Pipe => {
                span = span.text_size(px(pipe_size)).text_color(muted);
            }
            RubyPart::Reading => {
                span = span.text_size(px(ruby_size)).text_color(muted);
            }
            RubyPart::None => {}
        }
        if let Some(fn_ref) = footnote {
            let open = state.clone();
            let target = fn_ref.clone();
            span = span
                .text_size(px(fn_size))
                .font_weight(FontWeight::MEDIUM)
                .text_color(accent)
                .underline()
                .cursor(Cursor::Pointer)
                .on_press(move || open.show_footnote(target.clone()));
        }
        root = root.child(span);
    }
    root
}
