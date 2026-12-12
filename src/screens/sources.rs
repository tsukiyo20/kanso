//! Discover & Online Sources sheet: browse and search OPDS 1.2/2.0 catalogs
//! (public-domain libraries or self-hosted Komga / Kavita / Calibre-Web) and
//! user-configured external servers speaking Kanso Source Protocol v1.
//!
//! Only `sources_open` is read at the top level of [`sources_sheet`]; every
//! inner region updates inside its own `dynamic` boundary so clicking sources,
//! drilling into categories, searching, or toggling the Add Source form never
//! unmounts the surrounding modal.

use kanso_sources::{CatalogEntry, EntryKind, SourceConfig, SourceKind};
use nsh_core::element::input;
use nsh_core::prelude::*;

use crate::state::{AppState, SourceAuthMode};
use crate::ui::button;
use crate::ui::dialog;
use crate::ui::icon::{Glyph, icon};
use crate::ui::segmented;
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
    let right_state = state.clone();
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
                .child(source_sidebar(state))
                .child(surface::hairline_v())
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .h_full()
                        .flex_col()
                        .child(dynamic(move || right_pane(right_state.clone()))),
                ),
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
    let toggle_state = state.clone();
    let close = state;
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
                .child(dynamic(move || {
                    let adding = toggle_state.source_adding();
                    let action = toggle_state.clone();
                    button::secondary(
                        if adding {
                            t!("sources.back_to_browse").to_string()
                        } else {
                            t!("sources.add_source").to_string()
                        },
                        if adding { None } else { Some(Glyph::Plus) },
                        move || action.toggle_source_adding(),
                    )
                }))
                .child(button::icon_button(
                    Glyph::Xmark,
                    t!("library.close").to_string(),
                    move || close.close_sources(),
                )),
        )
}

fn source_sidebar(state: AppState) -> View {
    let palette = palette();
    let list_state = state;
    view()
        .w(px(222.0))
        .h_full()
        .flex_none()
        .flex_col()
        .p(px(space::MD))
        .child(
            scroll()
                .flex_1()
                .w_full()
                .child(dynamic(move || source_list(list_state.clone()))),
        )
        .child(view().my(px(space::SM)).child(surface::hairline_h()))
        .child(
            text(move || t!("sources.disclaimer"))
                .text_size(px(type_size::CAPTION))
                .line_height(px(16.0))
                .text_color(palette.faint),
        )
}

fn source_list(state: AppState) -> View {
    let sources = state.sources();
    let active_id = state.active_source_id();
    let adding = state.source_adding();
    let mut list = view().flex_col().gap(px(3.0)).w_full();
    for source in sources {
        let selected = source.id == active_id && !adding;
        list = list.child(source_row(state.clone(), source, selected));
    }
    list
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

fn right_pane(state: AppState) -> View {
    if state.source_adding() {
        add_source_form(state)
    } else {
        browser_pane(state)
    }
}

fn browser_pane(state: AppState) -> View {
    let back_slot = state.clone();
    let heading_slot = state.clone();
    let search_slot = state.clone();
    let feed_slot = state;

    let toolbar = view()
        .w_full()
        .flex_none()
        .flex_row()
        .items_center()
        .gap(px(space::SM))
        .px(px(space::LG))
        .py(px(space::MD))
        .child(dynamic(move || back_button(back_slot.clone())))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .child(dynamic(move || toolbar_heading(heading_slot.clone()))),
        )
        .child(dynamic(move || search_bar(search_slot.clone())));

    view()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .flex_col()
        .child(toolbar)
        .child(surface::hairline_h())
        .child(
            view()
                .flex_1()
                .w_full()
                .min_h(px(0.0))
                .flex_col()
                .child(dynamic(move || feed_body(feed_slot.clone()))),
        )
}

fn back_button(state: AppState) -> AnyElement {
    if !state.source_can_go_back() {
        return view().into_element();
    }
    button::icon_button(
        Glyph::ChevronLeft,
        t!("sources.back").to_string(),
        move || state.source_go_back(),
    )
    .into_element()
}

fn toolbar_heading(state: AppState) -> View {
    let palette = palette();
    let feed = state.source_feed();
    let active_source = state.active_source();
    let heading = feed
        .as_ref()
        .map(|f| f.title.clone())
        .filter(|t| !t.trim().is_empty())
        .or_else(|| active_source.as_ref().map(|s| s.name.clone()))
        .unwrap_or_default();
    view().w_full().min_w(px(0.0)).child(
        text(heading)
            .number_of_lines(1)
            .text_size(px(type_size::SUBHEAD))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(palette.ink),
    )
}

fn search_bar(state: AppState) -> AnyElement {
    if !state.source_searchable() {
        return view().into_element();
    }
    let palette = palette();
    let search_val = state.clone();
    let search_change = state.clone();
    let search_submit = state.clone();
    let search_btn = state;
    view()
        .h(px(size::CONTROL))
        .w(px(236.0))
        .flex_none()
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
        ))
        .into_element()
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
        let login_url = state.source_login_url();
        let retry = state.clone();
        let mut actions = view()
            .flex_row()
            .items_center()
            .justify_center()
            .gap(px(space::SM));
        if let Some(url) = login_url.clone() {
            let open_login = state;
            actions = actions.child(button::primary(
                t!("sources.open_login").to_string(),
                Some(Glyph::Globe),
                move || open_login.open_external_url(url.clone()),
            ));
        }
        actions = actions.child(button::secondary(
            t!("reader.retry").to_string(),
            None,
            move || retry.reload_source_feed(),
        ));
        let mut box_view = view()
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
                    .text_color(palette.ink),
            );
        if login_url.is_some() {
            box_view = box_view.child(
                text(move || t!("sources.login_hint"))
                    .number_of_lines(2)
                    .text_size(px(type_size::CAPTION))
                    .line_height(px(17.0))
                    .text_color(palette.muted),
            );
        }
        return box_view.child(actions);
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
    let auth_state = state.clone();
    let error_state = state.clone();
    let cancel = state.clone();
    let submit_state = state;

    let form = view()
        .w_full()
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
        .child(labeled_field(
            move || t!("sources.url_label"),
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
        ))
        .child(labeled_field(
            move || t!("sources.name_label"),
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
        ))
        .child(dynamic(move || auth_section(auth_state.clone())))
        .child(dynamic(move || {
            let error_palette = crate::ui::tokens::palette();
            let Some(error) = error_state.source_add_error() else {
                return view().into_element();
            };
            let login_url = error_state.source_add_login_url();
            let mut banner = view().w_full().flex_col().gap(px(space::XS)).child(
                text(error)
                    .number_of_lines(3)
                    .text_size(px(type_size::LABEL))
                    .text_color(error_palette.accent),
            );
            if let Some(url) = login_url {
                let open_login = error_state.clone();
                banner = banner
                    .child(
                        text(move || t!("sources.login_hint"))
                            .number_of_lines(2)
                            .text_size(px(type_size::CAPTION))
                            .text_color(error_palette.muted),
                    )
                    .child(view().pt(px(2.0)).self_start().child(button::secondary(
                        t!("sources.open_login").to_string(),
                        Some(Glyph::Globe),
                        move || open_login.open_external_url(url.clone()),
                    )));
            }
            banner.into_element()
        }))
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
                .child(dynamic(move || {
                    let probing = submit_state.source_probing();
                    let submit = submit_state.clone();
                    button::primary(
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
                    )
                })),
        );

    view()
        .flex_1()
        .w_full()
        .min_h(px(0.0))
        .child(scroll().flex_1().w_full().child(form))
}

fn auth_section(state: AppState) -> View {
    let palette = palette();
    let mode = state.source_auth_mode();
    let pick_none = state.clone();
    let pick_basic = state.clone();
    let pick_bearer = state.clone();
    let pick_header = state.clone();
    let switcher = segmented::group([
        segmented::text_item(
            t!("sources.auth_none").to_string(),
            mode == SourceAuthMode::None,
            move || pick_none.set_source_auth_mode(SourceAuthMode::None),
        )
        .into_element(),
        segmented::text_item(
            t!("sources.auth_basic").to_string(),
            mode == SourceAuthMode::Basic,
            move || pick_basic.set_source_auth_mode(SourceAuthMode::Basic),
        )
        .into_element(),
        segmented::text_item(
            t!("sources.auth_bearer").to_string(),
            mode == SourceAuthMode::Bearer,
            move || pick_bearer.set_source_auth_mode(SourceAuthMode::Bearer),
        )
        .into_element(),
        segmented::text_item(
            t!("sources.auth_header").to_string(),
            mode == SourceAuthMode::Header,
            move || pick_header.set_source_auth_mode(SourceAuthMode::Header),
        )
        .into_element(),
    ]);

    let mut section = view().w_full().flex_col().gap(px(space::SM)).child(
        view()
            .w_full()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(space::MD))
            .child(
                text(move || t!("sources.auth_label"))
                    .text_size(px(type_size::CAPTION))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(palette.faint),
            )
            .child(switcher),
    );

    match mode {
        SourceAuthMode::None => {}
        SourceAuthMode::Basic => {
            let user_val = state.clone();
            let user_change = state.clone();
            let pass_val = state.clone();
            let pass_change = state.clone();
            let pass_submit = state;
            section = section.child(
                view()
                    .w_full()
                    .flex_row()
                    .gap(px(space::MD))
                    .child(
                        view().flex_1().min_w(px(0.0)).child(labeled_field(
                            move || t!("sources.username_label"),
                            input()
                                .value(move || user_val.source_user_input())
                                .placeholder(t!("sources.username_placeholder"))
                                .text_size(px(type_size::BODY))
                                .text_color(palette.ink)
                                .w_full()
                                .px(px(12.0))
                                .py(px(space::SM))
                                .rounded(px(radius::CONTROL))
                                .bg(palette.well)
                                .on_change(move |value: &str| {
                                    user_change.set_source_user_input(value)
                                }),
                        )),
                    )
                    .child(
                        view().flex_1().min_w(px(0.0)).child(labeled_field(
                            move || t!("sources.password_label"),
                            input()
                                .value(move || pass_val.source_pass_input())
                                .placeholder(t!("sources.password_placeholder"))
                                .masked(true)
                                .text_size(px(type_size::BODY))
                                .text_color(palette.ink)
                                .w_full()
                                .px(px(12.0))
                                .py(px(space::SM))
                                .rounded(px(radius::CONTROL))
                                .bg(palette.well)
                                .on_change(move |value: &str| {
                                    pass_change.set_source_pass_input(value)
                                })
                                .on_submit(move |_: &str| pass_submit.submit_add_source()),
                        )),
                    ),
            );
        }
        SourceAuthMode::Bearer => {
            let token_val = state.clone();
            let token_change = state.clone();
            let token_submit = state;
            section = section.child(labeled_field(
                move || t!("sources.token_label"),
                input()
                    .value(move || token_val.source_token_input())
                    .placeholder(t!("sources.token_placeholder"))
                    .masked(true)
                    .text_size(px(type_size::BODY))
                    .text_color(palette.ink)
                    .w_full()
                    .px(px(12.0))
                    .py(px(space::SM))
                    .rounded(px(radius::CONTROL))
                    .bg(palette.well)
                    .on_change(move |value: &str| token_change.set_source_token_input(value))
                    .on_submit(move |_: &str| token_submit.submit_add_source()),
            ));
        }
        SourceAuthMode::Header => {
            let name_val = state.clone();
            let name_change = state.clone();
            let val_get = state.clone();
            let val_change = state.clone();
            let val_submit = state;
            section = section.child(
                view()
                    .w_full()
                    .flex_row()
                    .gap(px(space::MD))
                    .child(
                        view().flex_1().min_w(px(0.0)).child(labeled_field(
                            move || t!("sources.header_name_label"),
                            input()
                                .value(move || name_val.source_header_name_input())
                                .placeholder(t!("sources.header_name_placeholder"))
                                .text_size(px(type_size::BODY))
                                .text_color(palette.ink)
                                .w_full()
                                .px(px(12.0))
                                .py(px(space::SM))
                                .rounded(px(radius::CONTROL))
                                .bg(palette.well)
                                .on_change(move |value: &str| {
                                    name_change.set_source_header_name_input(value)
                                }),
                        )),
                    )
                    .child(
                        view().flex_1().min_w(px(0.0)).child(labeled_field(
                            move || t!("sources.header_value_label"),
                            input()
                                .value(move || val_get.source_header_value_input())
                                .placeholder(t!("sources.header_value_placeholder"))
                                .masked(true)
                                .text_size(px(type_size::BODY))
                                .text_color(palette.ink)
                                .w_full()
                                .px(px(12.0))
                                .py(px(space::SM))
                                .rounded(px(radius::CONTROL))
                                .bg(palette.well)
                                .on_change(move |value: &str| {
                                    val_change.set_source_header_value_input(value)
                                })
                                .on_submit(move |_: &str| val_submit.submit_add_source()),
                        )),
                    ),
            );
        }
    }

    section.child(
        text(move || t!("sources.auth_hint"))
            .text_size(px(type_size::CAPTION))
            .line_height(px(16.0))
            .text_color(palette.faint),
    )
}

fn labeled_field(label: impl Fn() -> String + 'static, field: impl IntoElement) -> View {
    let palette = palette();
    view()
        .w_full()
        .flex_col()
        .gap(px(space::XS))
        .child(
            text(label)
                .text_size(px(type_size::CAPTION))
                .font_weight(FontWeight::MEDIUM)
                .text_color(palette.faint),
        )
        .child(field)
}
