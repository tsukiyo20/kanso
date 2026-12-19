//! Reader left vibrancy drawer: Chapters, Bookmarks, Story cards, and Notes.

use kanso_core::{BookFormat, Position};
use nsh_core::element::input;
use nsh_core::prelude::*;

use crate::state::{AppState, ContentsTab};
use crate::ui::button;
use crate::ui::icon::Glyph;
use crate::ui::segmented;
use crate::ui::surface;
use crate::ui::titlebar;
use crate::ui::tokens::{
    accent_tint, clear, highlight_swatch, highlight_tint, mono_family, palette, radius, scrim,
    space, type_size,
};

use super::ROW_HEIGHT;

/// The chapter list: a floating vibrancy drawer over the page, scrolled to
/// the chapter in front, with tabs for Chapters, Bookmarks, and Notes.
pub(super) fn contents_overlay(state: AppState) -> Vec<View> {
    if !state.contents_open() {
        return Vec::new();
    }
    let backdrop_state = state.clone();
    let backdrop = view()
        .absolute()
        .inset_0()
        .z_index(120)
        .bg(scrim())
        .on_press(move || backdrop_state.close_contents());
    let body_state = state.clone();
    let drawer = surface::overlay(
        view()
            .w_full()
            .h_full()
            .flex_col()
            .child(contents_header(state))
            .child(surface::hairline_h())
            .child(dynamic(move || match body_state.contents_tab() {
                ContentsTab::Chapters => contents_rows(body_state.clone()).into_element(),
                ContentsTab::Bookmarks => bookmarks_rows(body_state.clone()).into_element(),
                ContentsTab::Memory => memory_rows(body_state.clone()).into_element(),
                ContentsTab::Notes => notes_rows(body_state.clone()).into_element(),
            })),
        14.0,
    );
    let panel = view()
        .absolute()
        .top(px(titlebar::inset() + 12.0))
        .left(px(12.0))
        .bottom(px(12.0))
        .w(px(352.0_f32.min((window().width.0 - 24.).max(1.))))
        .z_index(121)
        .child(drawer);
    vec![backdrop, panel]
}

/// The panel's title, how many chapters there are, and remote actions.
fn contents_header(state: AppState) -> impl IntoElement {
    let palette = palette();
    let close = state.clone();
    let counter = state.clone();
    let tabs = state.clone();
    let check = state.clone();
    let download = state.clone();
    let remote = state
        .opened_untracked()
        .is_some_and(|opened| opened.book.format == BookFormat::Web);
    let gallery = state.clone();
    let epub = state
        .opened_untracked()
        .is_some_and(|o| o.book.format == BookFormat::Epub);
    let actions = if remote {
        view()
            .flex_row()
            .items_center()
            .gap(px(space::XS))
            .pt(px(8.0))
            .child(button::ghost(t!("reader.check").to_string(), move || {
                check.check_updates()
            }))
            .child(dynamic(move || download_control(download.clone())))
    } else if epub {
        view().child(button::ghost(
            t!("reader.series_art").to_string(),
            move || gallery.open_series_art(),
        ))
    } else {
        view()
    };
    view()
        .px(px(20.0))
        .pt(px(18.0))
        .pb(px(14.0))
        .flex_col()
        .gap(px(3.0))
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    text(move || t!("reader.contents"))
                        .text_size(px(type_size::SECTION))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette.ink),
                )
                .child(button::icon_button(
                    Glyph::Xmark,
                    t!("reader.close_contents").to_string(),
                    move || close.close_contents(),
                )),
        )
        .child(
            text(move || {
                counter.opened().map_or_else(String::new, |opened| {
                    t!("reader.chapters", count = opened.chapters.len()).to_string()
                })
            })
            .text_size(px(type_size::LABEL))
            .text_color(palette.faint),
        )
        .child(view().pt(px(space::SM)).child(dynamic(move || {
            let active = tabs.contents_tab();
            let bm_count = tabs.bookmarks().len();
            let note_count = tabs.annotations().len();
            let bm_label = if bm_count > 0 {
                format!("{} ({bm_count})", t!("reader.bookmarks"))
            } else {
                t!("reader.bookmarks").to_string()
            };
            let note_label = if note_count > 0 {
                format!("{} ({note_count})", t!("reader.notes"))
            } else {
                t!("reader.notes").to_string()
            };
            let t1 = tabs.clone();
            let t2 = tabs.clone();
            let t3 = tabs.clone();
            let t4 = tabs.clone();
            segmented::group([
                segmented::text_item(
                    t!("reader.contents").to_string(),
                    active == ContentsTab::Chapters,
                    move || t1.set_contents_tab(ContentsTab::Chapters),
                )
                .into_element(),
                segmented::text_item(bm_label, active == ContentsTab::Bookmarks, move || {
                    t2.set_contents_tab(ContentsTab::Bookmarks)
                })
                .into_element(),
                segmented::text_item(note_label, active == ContentsTab::Notes, move || {
                    t3.set_contents_tab(ContentsTab::Notes)
                })
                .into_element(),
                segmented::text_item(
                    t!("memory.title").to_string(),
                    active == ContentsTab::Memory,
                    move || t4.set_contents_tab(ContentsTab::Memory),
                )
                .into_element(),
            ])
        })))
        .child(actions)
}

/// A remote book's download action, or how far it has come.
fn download_control(state: AppState) -> AnyElement {
    let palette = palette();
    let current = state.opened_untracked().map(|opened| opened.book.id);
    if let Some(download) = state
        .download()
        .filter(|download| Some(&download.book) == current.as_ref())
    {
        let label = if download.running {
            t!(
                "reader.downloading",
                done = download.done,
                total = download.total
            )
            .to_string()
        } else {
            t!(
                "reader.downloaded",
                done = download.done,
                total = download.total
            )
            .to_string()
        };
        return text(label)
            .text_size(px(type_size::LABEL))
            .text_color(palette.muted)
            .into_element();
    }
    let press = state;
    button::ghost(t!("reader.download_all").to_string(), move || {
        press.download_book()
    })
    .into_element()
}

/// Every chapter, the one in front marked, scrolled into view.
fn contents_rows(state: AppState) -> impl IntoElement {
    let palette = palette();
    let scroll_ref = state.contents_scroll();
    let jumped = std::cell::Cell::new(false);
    let at = state
        .opened_untracked()
        .map_or(0.0, |opened| opened.chapter as f32 * ROW_HEIGHT);
    let rows = match state.opened() {
        Some(opened) => {
            let current = opened.chapter;
            opened
                .chapters
                .iter()
                .enumerate()
                .map(|(index, chapter)| {
                    let pick = state.clone();
                    let active = index == current;
                    let title_color = if active { palette.accent } else { palette.ink };
                    let row = view()
                        .h(px(ROW_HEIGHT))
                        .w_full()
                        .flex_row()
                        .items_center()
                        .gap(px(space::MD))
                        .px(px(space::MD))
                        .rounded(px(radius::CONTROL))
                        .bg(if active { accent_tint() } else { clear() })
                        .child(
                            text(format!("{}", index + 1))
                                .font_family(mono_family())
                                .text_size(px(type_size::CAPTION))
                                .text_color(if active {
                                    palette.accent
                                } else {
                                    palette.faint
                                }),
                        )
                        .child(
                            view().flex_1().child(
                                text(chapter.title.clone())
                                    .number_of_lines(1)
                                    .text_size(px(type_size::BODY))
                                    .font_weight(if active {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .text_color(title_color),
                            ),
                        );
                    button::content(
                        format!("{} {}", index + 1, chapter.title),
                        active,
                        move || pick.open_chapter(index),
                        row,
                    )
                    .into_element()
                })
                .collect::<Vec<AnyElement>>()
        }
        None => Vec::new(),
    };
    scroll()
        .flex_1()
        .element_ref(&scroll_ref)
        .on_layout(move |_: &Bounds<Points>| {
            if !jumped.replace(true) {
                scroll_ref.scroll_to(
                    Point {
                        x: Points::ZERO,
                        y: Points(at),
                    },
                    false,
                );
            }
        })
        .child(
            view()
                .flex_col()
                .w_full()
                .p(px(space::SM))
                .gap(px(2.0))
                .child(rows),
        )
}

/// Saved bookmarks list inside the reader drawer.
fn bookmarks_rows(state: AppState) -> impl IntoElement {
    let palette = palette();
    let marks = state.bookmarks();
    if marks.is_empty() {
        return view()
            .flex_1()
            .w_full()
            .items_center()
            .justify_center()
            .px(px(space::XL))
            .child(
                text(move || t!("reader.bookmarks_empty"))
                    .text_size(px(type_size::BODY))
                    .line_height(px(20.0))
                    .text_color(palette.faint),
            )
            .into_element();
    }
    let opened = state.opened_untracked();
    let mut rows = Vec::with_capacity(marks.len());
    for mark in marks {
        let chapter_title = opened
            .as_ref()
            .and_then(|o| o.chapters.get(mark.chapter))
            .map(|c| c.title.clone())
            .unwrap_or_else(|| format!("{}", mark.chapter + 1));
        let subtitle = match mark.position {
            Position::Page { index } => format!("P.{}", index + 1),
            Position::Text { .. } => mark.label.clone(),
        };
        let jump_state = state.clone();
        let jump_mark = mark.clone();
        let del_state = state.clone();
        let mark_id = mark.id;
        let row = view()
            .w_full()
            .flex_row()
            .items_center()
            .gap(px(space::SM))
            .px(px(space::MD))
            .py(px(space::SM))
            .rounded(px(radius::CONTROL))
            .bg(palette.well)
            .child(
                view()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        text(chapter_title)
                            .number_of_lines(1)
                            .text_size(px(type_size::CAPTION))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(palette.accent),
                    )
                    .child(
                        text(subtitle)
                            .number_of_lines(2)
                            .text_size(px(type_size::BODY))
                            .text_color(palette.ink),
                    ),
            )
            .child(button::icon_button(
                Glyph::Xmark,
                t!("reader.delete_item").to_string(),
                move || del_state.remove_bookmark(mark_id),
            ));
        rows.push(
            button::content(
                mark.label.clone(),
                false,
                move || jump_state.jump_to_bookmark(&jump_mark),
                row,
            )
            .into_element(),
        );
    }
    scroll()
        .flex_1()
        .child(
            view()
                .flex_col()
                .w_full()
                .p(px(space::SM))
                .gap(px(space::SM))
                .child(rows),
        )
        .into_element()
}

/// Saved highlights & notes list inside the reader drawer, with Markdown export.
pub(super) fn memory_labels() -> [String; 6] {
    [
        t!("memory.people"),
        t!("memory.events"),
        t!("memory.clues"),
        t!("memory.world"),
        t!("memory.links"),
        t!("memory.scene"),
    ]
    .map(|s| s.to_string())
}

fn memory_rows(state: AppState) -> View {
    let p = palette();
    let cards = state.story_cards();
    let linked = if cards
        .iter()
        .any(|(_, a)| crate::memory::scene_key(&a.note).is_some())
    {
        state.adaptations()
    } else {
        std::collections::HashMap::new()
    };
    let labels = memory_labels();
    let query = signal(String::new());
    let timeline = signal(false);
    view()
        .flex_1()
        .min_h(px(0.))
        .flex_col()
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .gap(px(space::XS))
                .p(px(space::SM))
                .child(
                    input()
                        .flex_1()
                        .value(move || query.get())
                        .placeholder(t!("memory.search"))
                        .bg(p.well)
                        .text_color(p.ink)
                        .rounded(px(radius::CONTROL))
                        .p(px(space::SM))
                        .on_change(move |v: &str| query.set(v.to_owned())),
                )
                .child(dynamic(move || {
                    let by_time = timeline.get();
                    button::chip(t!("memory.timeline").to_string(), by_time, move || {
                        timeline.set(!by_time)
                    })
                })),
        )
        .child(dynamic(move || {
            let q = query.get();
            let mut list = view()
                .w_full()
                .flex_col()
                .gap(px(space::MD))
                .p(px(space::MD));
            if !q.is_empty() {
                list = list.child(button::ghost(t!("memory.clear").to_string(), move || {
                    query.set(String::new())
                }));
            }
            // Visual cast relationship graph summary: unique character nodes
            // extracted from `#link A → B` story cards with clickable filters.
            let mut node_counts: std::collections::BTreeMap<String, usize> =
                std::collections::BTreeMap::new();
            for (_, a) in &cards {
                if let Some((from, to)) = crate::memory::relation(&a.note) {
                    *node_counts.entry(from.to_owned()).or_insert(0) += 1;
                    *node_counts.entry(to.to_owned()).or_insert(0) += 1;
                }
            }
            if !node_counts.is_empty() {
                let mut nodes_row = view().w_full().flex_row().flex_wrap().gap(px(4.0));
                for (name, deg) in node_counts {
                    let active = q == name;
                    let pick = name.clone();
                    nodes_row = nodes_row.child(button::chip(
                        format!("{name} ({deg})"),
                        active,
                        move || {
                            if query.get_untracked() == pick {
                                query.set(String::new());
                            } else {
                                query.set(pick.clone());
                                timeline.set(true);
                            }
                        },
                    ));
                }
                list = list.child(
                    view()
                        .w_full()
                        .p(px(space::SM))
                        .rounded(px(radius::CONTROL))
                        .bg(p.well)
                        .flex_col()
                        .gap(px(space::XS))
                        .child(
                            text(t!("memory.graph_title").to_string())
                                .text_size(px(type_size::CAPTION))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.muted),
                        )
                        .child(nodes_row),
                );
            }
            let mut visible: Vec<_> = cards
                .iter()
                .filter(|(_, a)| crate::memory::mentions(&a.note, &a.quote, &q))
                .collect();
            if visible.is_empty() {
                list = list.child(
                    text(
                        if cards.is_empty() {
                            t!("memory.hint")
                        } else {
                            t!("memory.empty")
                        }
                        .to_string(),
                    )
                    .text_color(p.muted)
                    .text_size(px(type_size::LABEL)),
                );
            }
            let chronological = timeline.get();
            if !chronological {
                visible.sort_by_key(|(_, a)| crate::memory::split(&a.note).0);
            }
            let mut previous = None;
            for (title, a) in visible {
                let (Some(i), note) = crate::memory::split(&a.note) else {
                    continue;
                };
                if !chronological && previous != Some(i) {
                    previous = Some(i);
                    list = list.child(
                        text(labels[i].clone())
                            .text_color(p.accent)
                            .font_weight(FontWeight::SEMIBOLD),
                    );
                }
                if let Some((from, to)) = crate::memory::relation(&a.note) {
                    let person = |name: &str| {
                        let name = name.to_owned();
                        button::chip(name.clone(), q == name, move || {
                            query.set(name.clone());
                            timeline.set(true);
                        })
                    };
                    list = list.child(
                        view().w_full().child(
                            scroll().horizontal().child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(space::XS))
                                    .child(person(from))
                                    .child(text("→").text_color(p.muted))
                                    .child(person(to)),
                            ),
                        ),
                    );
                }
                let entry = a.clone();
                let jump = state.clone();
                let row = view()
                    .w_full()
                    .p(px(space::SM))
                    .flex_col()
                    .gap(px(4.))
                    .bg(p.well)
                    .rounded(px(radius::CONTROL))
                    .child(
                        text(a.quote.clone())
                            .number_of_lines(2)
                            .text_size(px(type_size::BODY))
                            .text_color(p.ink),
                    )
                    .child(
                        text(note.to_owned())
                            .text_size(px(type_size::LABEL))
                            .text_color(p.muted),
                    )
                    .child(
                        text(format!("{}  ·  {}  ·  {}", labels[i], title, a.chapter + 1))
                            .number_of_lines(1)
                            .text_size(px(type_size::CAPTION))
                            .text_color(p.faint),
                    );
                list = list.child(button::content(
                    a.quote.clone(),
                    false,
                    move || jump.visit_card(&entry),
                    row,
                ));
                if let Some(key) = crate::memory::scene_key(&a.note)
                    && let Some(entries) = linked.get(&key)
                {
                    for (other, location) in entries {
                        let open = state.clone();
                        let target = location.clone();
                        let label = format!("↗ {} · {}", other, location.chapter + 1);
                        list = list.child(button::ghost(label, move || open.visit_card(&target)));
                    }
                }
            }
            view()
                .flex_1()
                .min_h(px(0.))
                .child(scroll().w_full().h_full().child(list))
        }))
}

fn notes_rows(state: AppState) -> impl IntoElement {
    let palette = palette();
    let notes = state.annotations();
    if notes.is_empty() {
        return view()
            .flex_1()
            .w_full()
            .items_center()
            .justify_center()
            .px(px(space::XL))
            .child(
                text(move || t!("reader.notes_empty"))
                    .text_size(px(type_size::BODY))
                    .line_height(px(20.0))
                    .text_color(palette.faint),
            )
            .into_element();
    }
    let opened = state.opened_untracked();
    let export_state = state.clone();
    let mut rows = Vec::with_capacity(notes.len());
    for item in notes {
        let chapter_title = opened
            .as_ref()
            .and_then(|o| o.chapters.get(item.chapter))
            .map(|c| c.title.clone())
            .unwrap_or_else(|| format!("{}", item.chapter + 1));
        let jump_state = state.clone();
        let jump_item = item.clone();
        let del_state = state.clone();
        let note_id = item.id;
        let has_note = !item.note.trim().is_empty();
        let mut body = view()
            .flex_1()
            .min_w(px(0.0))
            .flex_col()
            .gap(px(4.0))
            .child(
                text(chapter_title)
                    .number_of_lines(1)
                    .text_size(px(type_size::CAPTION))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(palette.muted),
            )
            .child(
                text(item.quote.clone())
                    .number_of_lines(3)
                    .text_size(px(type_size::BODY))
                    .line_height(px(19.0))
                    .text_color(palette.ink),
            );
        if has_note {
            body = body.child(
                text(item.note.clone())
                    .number_of_lines(3)
                    .text_size(px(type_size::LABEL))
                    .text_color(palette.muted),
            );
        }
        let card = view()
            .w_full()
            .flex_row()
            .items_start()
            .gap(px(space::SM))
            .px(px(space::MD))
            .py(px(space::SM))
            .rounded(px(radius::CONTROL))
            .bg(highlight_tint(item.color))
            .child(
                view()
                    .w(px(3.0))
                    .h(px(36.0))
                    .rounded(px(2.0))
                    .bg(highlight_swatch(item.color)),
            )
            .child(body)
            .child(button::icon_button(
                Glyph::Xmark,
                t!("reader.delete_item").to_string(),
                move || del_state.remove_annotation(note_id),
            ));
        rows.push(
            button::content(
                item.quote.clone(),
                false,
                move || jump_state.jump_to_annotation(&jump_item),
                card,
            )
            .into_element(),
        );
    }
    view()
        .flex_1()
        .w_full()
        .flex_col()
        .child(
            view()
                .w_full()
                .px(px(space::MD))
                .py(px(space::SM))
                .flex_row()
                .justify_end()
                .child(button::secondary(
                    t!("reader.export_notes").to_string(),
                    None,
                    move || export_state.export_book_notes(),
                )),
        )
        .child(surface::hairline_h())
        .child(
            scroll().flex_1().child(
                view()
                    .flex_col()
                    .w_full()
                    .p(px(space::SM))
                    .gap(px(space::SM))
                    .child(rows),
            ),
        )
        .into_element()
}
