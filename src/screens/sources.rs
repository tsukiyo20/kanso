//! Discover & Online Sources sheet: browse and search OPDS 1.2/2.0 catalogs
//! (public-domain libraries or self-hosted Komga / Kavita / Calibre-Web) and
//! user-configured external servers speaking Kanso Source Protocol v1.

use kanso_sources::{CatalogEntry, EntryKind, SourceConfig, SourceKind};
use nsh_core::element::input;
use nsh_core::prelude::*;

use crate::state::AppState;
use crate::ui::button;
use crate::ui::dialog;
use crate::ui::icon::{Glyph, icon};
use crate::ui::surface;
use crate::ui::tokens::{
    accent_tint, card_shadow, clear, mono_family, palette, radius, size, space, type_size,
};

/// The Discover & Online Sources sheet over the library, when it is open.
pub fn sources_sheet(state: AppState) -> AnyElement {
    if !state.sources_open() {
        return view().into_element();
    }
    let close = state.clone();
    let width = (window().width.0 - 80.0).clamp(640.0, 860.0);
    let height = (window().height.0 - 96.0).clamp(440.0, 620.0);
    let content = view()
        .h_full()
        .flex_col()
        .child(header(state.clone()))
        .child(surface::hairline_h())
        .child(
            view()
                .flex_1()
                .min_h(px(0.0))
                .w_full()
                .flex_row()
                .child(source_sidebar(state.clone()))
                .child(surface::hairline_v())
                .child(browser_pane(state)),
        );
    dialog::modal(
        t!("sources.title").to_string(),
        width,
        height,
        move || close.close_sources(),
        content,
    )
    .into_element()
}

fn header(state: AppState) -> View {
    let palette = palette();
    let toggle_add = state.clone();
    let close = state.clone();
    let adding = state.source_adding();
    view()
        .w_full()
        .h(px(52.0))
        .flex_none()
        .flex_row()
        .items_center()
        .justify_between()
        .px(px(20.0))
        .child(
            view()
                .flex_row()
                .items_baseline()
                .gap(px(space::SM))
                .child(
                    text(move || t!("sources.title"))
                        .role(AccessibilityRole::Header)
                        .accessibility_level(1)
                        .text_size(px(type_size::TITLE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette.ink),
                )
                .child(
                    text("OPDS · Kanso v1")
                        .font_family(mono_family())
                        .text_size(px(type_size::CAPTION))
                        .text_color(palette.faint),
                ),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(space::SM))
                .child(button::secondary(
                    if adding {
                        t!("sources.back_to_browse").to_string()
                    } else {
                        t!("sources.add_source").to_string()
                    },
                    if adding { None } else { Some(Glyph::Plus) },
                    move || toggle_add.toggle_source_adding(),
                ))
                .child(button::icon_button(
                    Glyph::Xmark,
                    t!("library.close").to_string(),
                    move || close.close_sources(),
                )),
        )
}

fn source_sidebar(state: AppState) -> View {
    let palette = palette();
    let sources = state.sources();
    let active_id = state.active_source_id();
    let mut list = view().flex_col().gap(px(3.0)).w_full();
    for source in sources {
        let selected = source.id == active_id && !state.source_adding();
        list = list.child(source_row(state.clone(), source, selected));
    }
    view()
        .w(px(222.0))
        .h_full()
        .flex_none()
        .flex_col()
        .p(px(space::MD))
        .child(scroll().flex_1().w_full().child(list))
        .child(view().my(px(space::SM)).child(surface::hairline_h()))
        .child(
            text(move || t!("sources.disclaimer"))
                .text_size(px(type_size::CAPTION))
                .line_height(px(16.0))
                .text_color(palette.faint),
        )
}

fn source_row(state: AppState, source: SourceConfig, selected: bool) -> View {
    let palette = palette();
    let pick = state.clone();
    let remove = state;
    let id = source.id.clone();
    let remove_id = source.id.clone();
    let badge = match source.kind {
        SourceKind::Opds => "OPDS",
        SourceKind::KansoV1 => "V1",
    };
    let body = view()
        .w_full()
        .flex_row()
        .items_center()
        .gap(px(space::SM))
        .px(px(space::SM))
        .py(px(7.0))
        .rounded(px(radius::CONTROL))
        .bg(if selected { accent_tint() } else { clear() })
        .child(icon(
            Glyph::Globe,
            size::ICON,
            if selected {
                palette.accent
            } else {
                palette.muted
            },
        ))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .flex_col()
                .gap(px(1.0))
                .child(
                    text(source.name.clone())
                        .number_of_lines(1)
                        .text_size(px(type_size::BODY))
                        .font_weight(if selected {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::MEDIUM
                        })
                        .text_color(if selected {
                            palette.accent
                        } else {
                            palette.ink
                        }),
                )
                .child(
                    text(badge)
                        .font_family(mono_family())
                        .text_size(px(type_size::MICRO))
                        .text_color(palette.faint),
                ),
        );

    let mut row = view()
        .w_full()
        .flex_row()
        .items_center()
        .gap(px(2.0))
        .child(view().flex_1().min_w(px(0.0)).child(button::content(
            source.name,
            selected,
            move || pick.select_source(id.clone()),
            body,
        )));
    if !source.builtin {
        row = row.child(button::clear_icon(
            t!("sources.remove_source").to_string(),
            move || remove.remove_source(&remove_id),
        ));
    }
    row
}

fn browser_pane(state: AppState) -> View {
    if state.source_adding() {
        return add_source_form(state);
    }
    let palette = palette();
    let back_state = state.clone();
    let search_val = state.clone();
    let search_change = state.clone();
    let search_submit = state.clone();
    let search_btn = state.clone();
    let feed = state.source_feed();
    let active_source = state.active_source();
    let heading = feed
        .as_ref()
        .map(|f| f.title.clone())
        .filter(|t| !t.trim().is_empty())
        .or_else(|| active_source.as_ref().map(|s| s.name.clone()))
        .unwrap_or_default();
    let can_search = feed.as_ref().is_some_and(|f| f.search_template.is_some())
        || active_source
            .as_ref()
            .is_some_and(|s| s.kind == SourceKind::KansoV1);

    let mut toolbar = view()
        .w_full()
        .flex_none()
        .flex_row()
        .items_center()
        .gap(px(space::SM))
        .px(px(space::LG))
        .py(px(space::MD));

    if state.source_can_go_back() {
        toolbar = toolbar.child(button::icon_button(
            Glyph::ChevronLeft,
            t!("sources.back").to_string(),
            move || back_state.source_go_back(),
        ));
    }
    toolbar = toolbar.child(
        text(heading)
            .number_of_lines(1)
            .text_size(px(type_size::SUBHEAD))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(palette.ink)
            .flex_1(),
    );

    if can_search {
        toolbar = toolbar.child(
            view()
                .h(px(size::CONTROL))
                .w(px(230.0))
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .px(px(10.0))
                .rounded(px(radius::FULL))
                .bg(palette.well)
                .child(icon(Glyph::Search, 13.0, palette.faint))
                .child(
                    input()
                        .value(move || search_val.source_search())
                        .placeholder(t!("sources.search_placeholder"))
                        .text_size(px(type_size::LABEL))
                        .text_color(palette.ink)
                        .flex_1()
                        .return_key_type(ReturnKeyType::Search)
                        .on_change(move |q: &str| search_change.set_source_search(q))
                        .on_submit(move |_: &str| search_submit.submit_source_search()),
                )
                .child(button::ghost(
                    t!("library.search_short").to_string(),
                    move || search_btn.submit_source_search(),
                )),
        );
    }

    view()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .flex_col()
        .child(toolbar)
        .child(surface::hairline_h())
        .child(feed_body(state))
}

fn feed_body(state: AppState) -> View {
    let palette = palette();
    if state.source_loading() {
        return view()
            .flex_1()
            .w_full()
            .items_center()
            .justify_center()
            .child(
                text(move || t!("sources.loading"))
                    .text_size(px(type_size::BODY))
                    .text_color(palette.muted),
            );
    }
    if let Some(error) = state.source_error() {
        let retry = state;
        return view()
            .flex_1()
            .w_full()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(space::MD))
            .px(px(space::XL))
            .child(
                text(error)
                    .number_of_lines(4)
                    .text_size(px(type_size::BODY))
                    .text_color(palette.muted),
            )
            .child(button::secondary(
                t!("reader.retry").to_string(),
                None,
                move || retry.reload_source_feed(),
            ));
    }
    let Some(feed) = state.source_feed() else {
        return view().flex_1();
    };
    if feed.entries.is_empty() {
        return view()
            .flex_1()
            .w_full()
            .items_center()
            .justify_center()
            .child(
                text(move || t!("sources.empty"))
                    .text_size(px(type_size::BODY))
                    .text_color(palette.faint),
            );
    }

    let busy = state.source_busy_id();
    let mut column = view()
        .w_full()
        .flex_col()
        .p(px(space::LG))
        .gap(px(space::SM));
    for entry in feed.entries {
        let is_busy = busy.as_deref() == Some(entry.id.as_str());
        column = column.child(entry_row(state.clone(), entry, is_busy));
    }
    if feed.next_url.is_some() {
        let next = state;
        column = column.child(view().w_full().pt(px(space::SM)).items_center().child(
            button::secondary(
                t!("sources.next_page").to_string(),
                Some(Glyph::ChevronRight),
                move || next.source_next_page(),
            ),
        ));
    }
    view()
        .flex_1()
        .w_full()
        .min_h(px(0.0))
        .child(scroll().flex_1().w_full().child(column))
}

fn entry_row(state: AppState, entry: CatalogEntry, is_busy: bool) -> AnyElement {
    let palette = palette();
    match &entry.kind {
        EntryKind::Navigation { href } => {
            let nav = state;
            let title = entry.title.clone();
            let target = href.clone();
            let row = view()
                .w_full()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(space::MD))
                .px(px(space::MD))
                .py(px(10.0))
                .rounded(px(radius::CARD))
                .bg(palette.card)
                .shadow(card_shadow())
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            text(entry.title.clone())
                                .number_of_lines(1)
                                .text_size(px(type_size::BODY))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(palette.ink),
                        )
                        .child(if let Some(summary) = entry.summary.clone() {
                            text(summary)
                                .number_of_lines(1)
                                .text_size(px(type_size::CAPTION))
                                .text_color(palette.faint)
                                .into_element()
                        } else {
                            view().into_element()
                        }),
                )
                .child(icon(Glyph::ChevronRight, size::ICON, palette.faint));
            button::card(
                entry.title,
                false,
                move || nav.source_open_nav(title.clone(), target.clone()),
                row,
            )
            .into_element()
        }
        EntryKind::Acquisition { links } => {
            let format = links
                .first()
                .map(|l| l.format_label.clone())
                .unwrap_or_else(|| "BOOK".to_owned());
            let download = state;
            let payload = entry.clone();
            book_entry_card(
                entry,
                format,
                if is_busy {
                    t!("sources.downloading").to_string()
                } else {
                    t!("sources.download").to_string()
                },
                move || {
                    if !is_busy {
                        download.download_opds_entry(payload.clone());
                    }
                },
            )
            .into_element()
        }
        EntryKind::StreamBook { .. } => {
            let add = state;
            let payload = entry.clone();
            book_entry_card(
                entry,
                "WEB".to_owned(),
                if is_busy {
                    t!("sources.adding").to_string()
                } else {
                    t!("sources.add_to_shelf").to_string()
                },
                move || {
                    if !is_busy {
                        add.add_stream_entry(payload.clone());
                    }
                },
            )
            .into_element()
        }
    }
}

fn book_entry_card(
    entry: CatalogEntry,
    badge: String,
    action_label: String,
    on_press: impl Fn() + 'static,
) -> View {
    let palette = palette();
    let mut info = view()
        .flex_1()
        .min_w(px(0.0))
        .flex_col()
        .gap(px(3.0))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(space::SM))
                .child(
                    text(entry.title)
                        .number_of_lines(1)
                        .text_size(px(type_size::BODY))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette.ink),
                )
                .child(
                    view()
                        .px(px(6.0))
                        .py(px(1.0))
                        .rounded(px(radius::SM))
                        .bg(palette.well)
                        .child(
                            text(badge)
                                .font_family(mono_family())
                                .text_size(px(type_size::MICRO))
                                .text_color(palette.muted),
                        ),
                ),
        );
    if let Some(author) = entry.author {
        info = info.child(
            text(author)
                .number_of_lines(1)
                .text_size(px(type_size::CAPTION))
                .text_color(palette.muted),
        );
    }
    if let Some(summary) = entry.summary {
        info = info.child(
            text(summary)
                .number_of_lines(2)
                .text_size(px(type_size::CAPTION))
                .line_height(px(16.0))
                .text_color(palette.faint),
        );
    }
    view()
        .w_full()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(space::MD))
        .p(px(space::MD))
        .rounded(px(radius::CARD))
        .bg(palette.card)
        .shadow(card_shadow())
        .child(info)
        .child(button::primary(action_label, None, on_press))
}

fn add_source_form(state: AppState) -> View {
    let palette = palette();
    let url_val = state.clone();
    let url_change = state.clone();
    let url_submit = state.clone();
    let name_val = state.clone();
    let name_change = state.clone();
    let cancel = state.clone();
    let submit = state.clone();
    let error = state.source_add_error();
    let probing = state.source_probing();

    view()
        .flex_1()
        .h_full()
        .flex_col()
        .p(px(space::XL))
        .gap(px(space::MD))
        .child(
            text(move || t!("sources.add_title"))
                .text_size(px(type_size::SECTION))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(palette.ink),
        )
        .child(
            text(move || t!("sources.add_body"))
                .text_size(px(type_size::BODY))
                .line_height(px(20.0))
                .text_color(palette.muted),
        )
        .child(
            view()
                .flex_col()
                .gap(px(space::XS))
                .child(
                    text(move || t!("sources.url_label"))
                        .text_size(px(type_size::CAPTION))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.faint),
                )
                .child(
                    input()
                        .value(move || url_val.source_url_input())
                        .placeholder(
                            "https://example.org/opds  /  http://127.0.0.1:25600/opds/v1.2/catalog",
                        )
                        .auto_focus(true)
                        .text_size(px(type_size::BODY))
                        .text_color(palette.ink)
                        .w_full()
                        .px(px(12.0))
                        .py(px(space::SM))
                        .rounded(px(radius::CONTROL))
                        .bg(palette.well)
                        .on_change(move |value: &str| url_change.set_source_url_input(value))
                        .on_submit(move |_: &str| url_submit.submit_add_source()),
                ),
        )
        .child(
            view()
                .flex_col()
                .gap(px(space::XS))
                .child(
                    text(move || t!("sources.name_label"))
                        .text_size(px(type_size::CAPTION))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.faint),
                )
                .child(
                    input()
                        .value(move || name_val.source_name_input())
                        .placeholder(t!("sources.name_placeholder"))
                        .text_size(px(type_size::BODY))
                        .text_color(palette.ink)
                        .w_full()
                        .px(px(12.0))
                        .py(px(space::SM))
                        .rounded(px(radius::CONTROL))
                        .bg(palette.well)
                        .on_change(move |value: &str| name_change.set_source_name_input(value)),
                ),
        )
        .child(if let Some(error) = error {
            text(error)
                .number_of_lines(3)
                .text_size(px(type_size::LABEL))
                .text_color(palette.accent)
                .into_element()
        } else {
            view().into_element()
        })
        .child(
            view()
                .flex_row()
                .justify_end()
                .gap(px(space::SM))
                .pt(px(space::SM))
                .child(button::secondary(
                    t!("library.cancel").to_string(),
                    None,
                    move || cancel.toggle_source_adding(),
                ))
                .child(button::primary(
                    if probing {
                        t!("sources.probing").to_string()
                    } else {
                        t!("sources.add_confirm").to_string()
                    },
                    None,
                    move || {
                        if !probing {
                            submit.submit_add_source();
                        }
                    },
                )),
        )
}
