//! The library: a paper catalogue, and a physical shelf for the same books.
//!
//! The catalogue is the default view. A large cover, the reader's note and a
//! flat cover index; the shelf is a second, packed bank of physical volumes
//! that can be switched with the same selected book.

mod archive;
mod batch;
mod catalog;
mod detail;
mod onboarding;
#[cfg(test)]
mod tests;

use kanso_core::{Book, BookFormat, ReadingProgress, Sort};
use nsh_core::element::{ImageSrc, input};
use nsh_core::prelude::*;

use crate::preferences::ViewMode;
use crate::state::{AppState, ShelfFilter};
use crate::ui::button;
use crate::ui::dialog;
use crate::ui::icon::{Glyph, icon};
use crate::ui::menu as ui_menu;
use crate::ui::segmented;
use crate::ui::surface;
use crate::ui::titlebar;
use crate::ui::tokens::{
    card_shadow, display_family, mono_family, palette, radius, size, space, type_size,
};

use archive::archive_body;
use batch::{batch_action_bar, sidebar_collections};
use catalog::catalog_body;
#[cfg(test)]
use catalog::catalog_cover_width;
use detail::detail_sheet;
use onboarding::onboarding_banner;

/// The full rail.
const RAIL: f32 = 204.0;
/// The tighter rail.
const RAIL_TIGHT: f32 = 196.0;
/// The icon rail of the smallest window.
const RAIL_COMPACT: f32 = 60.0;

/// The bounds of the catalogue's hero cover; width is a layout decision,
/// while its 2:3 height is an invariant of the object. See
/// `docs/engineering-standards.md`.
const HERO_COVER_MIN: f32 = 160.0;
const HERO_COVER_MAX: f32 = 250.0;

/// The bounds of one cover in the flat index.
const INDEX_COVER_MIN: f32 = 84.0;
const INDEX_COVER_MAX: f32 = 136.0;

/// The desktop archive stage stays bounded so wide monitors keep a balanced
/// focal width while giving large libraries room for soft edge fades.
const ARCHIVE_MAX_WIDTH: f32 = 660.0;
/// The compact stage is shorter, so its volumes are smaller. Cap the bank
/// earlier there so the stage stays proportionate.
const ARCHIVE_COMPACT_MAX_WIDTH: f32 = 520.0;

/// The cover in the detail sheet.
const DETAIL_COVER: f32 = 112.0;

/// How the window is divided into the rail, the page margins and the page.
#[derive(Debug, Clone, Copy)]
struct Layout {
    width: f32,
    height: f32,
    compact: bool,
    rail: f32,
    margin: f32,
    content: f32,
}

impl Layout {
    fn for_viewport(width: f32, height: f32) -> Self {
        let compact = width < 900.0;
        let rail = if width < 620. {
            0.
        } else if compact {
            RAIL_COMPACT
        } else if width >= 1280.0 {
            RAIL
        } else {
            RAIL_TIGHT
        };
        let margin = if compact {
            16.0
        } else if width >= 1440.0 {
            50.0
        } else if width >= 1280.0 {
            38.0
        } else {
            30.0
        };
        Self {
            width,
            height,
            compact,
            rail,
            margin,
            content: (width - rail - 2.0 * margin).max(0.0),
        }
    }

    fn tight(&self) -> bool {
        self.rail <= RAIL_TIGHT
    }

    fn wide(&self) -> bool {
        self.width >= 1200.0
    }

    fn show_note(&self) -> bool {
        !self.compact && self.width >= 1200.0
    }
}

/// The library screen. It measures its own size: the rail, the cover and the
/// index all follow the window.
pub fn library(state: AppState) -> impl IntoElement {
    let width = signal(0.0_f32);
    let height = signal(0.0_f32);
    let measured_width = width;
    let measured_height = height;
    let screen = state.clone();
    let drop_state = state;
    view()
        .flex_1()
        .w_full()
        .h_full()
        .relative()
        .overflow_hidden()
        .bg(palette().paper)
        .text_color(palette().ink)
        .on_file_drop(move |event: &FileDropEvent| {
            drop_state.import_dropped_uris(&event.uris);
        })
        .on_layout(move |bounds: &Bounds<Points>| {
            let next_width = bounds.size.width.0;
            if (measured_width.get_untracked() - next_width).abs() > 0.5 {
                measured_width.set(next_width);
            }
            let next_height = bounds.size.height.0;
            if (measured_height.get_untracked() - next_height).abs() > 0.5 {
                measured_height.set(next_height);
            }
        })
        .child(dynamic(move || {
            let width = if width.get() > 0.0 {
                width.get()
            } else {
                window().width.0
            };
            let height = if height.get() > 0.0 {
                height.get()
            } else {
                window().height.0
            };
            library_body(screen.clone(), Layout::for_viewport(width, height))
        }))
}

fn library_body(state: AppState, layout: Layout) -> View {
    let rail = state.clone();
    let main = state.clone();
    let settings = state.clone();
    let sync = state.clone();
    let ai_settings = state.clone();
    let sources = state.clone();
    let detail = state.clone();
    let journal = state.clone();
    let batch_bar = state.clone();
    let toast = state;
    let phone = layout.width < 620.;
    let shell = if phone {
        view().flex_col()
    } else {
        view().flex_row()
    };
    shell
        .flex_1()
        .w_full()
        .h_full()
        .relative()
        .child(if phone {
            view().into_element()
        } else {
            view()
                .h_full()
                .flex_row()
                .child(dynamic(move || {
                    let _lang = rail.language();
                    sidebar(rail.clone(), layout)
                }))
                .child(surface::hairline_v())
                .into_element()
        })
        .child(dynamic(move || {
            let _lang = main.language();
            main_area(main.clone(), layout)
        }))
        .child(if phone {
            phone_bar(journal.clone(), layout)
        } else {
            view()
        })
        .child(dynamic(move || {
            crate::screens::settings::settings_sheet(settings.clone())
        }))
        .child(dynamic(move || {
            crate::screens::sync::sync_sheet(sync.clone())
        }))
        .child(dynamic(move || {
            crate::screens::ai_settings::ai_settings_overlay(ai_settings.clone())
        }))
        .child(dynamic(move || {
            crate::screens::sources::sources_sheet(sources.clone())
        }))
        .child(dynamic(move || journal_sheet(journal.clone())))
        .child(dynamic(move || detail_sheet(detail.clone())))
        .child(dynamic(move || batch_action_bar(batch_bar.clone())))
        .child(dynamic(move || notice_toast(toast.clone())))
}

// ---------------------------------------------------------------------------
// rail

fn phone_bar(state: AppState, layout: Layout) -> View {
    let journal = state.clone();
    let sources = state.clone();
    let active = state.clone();
    let mut bar = view()
        .w_full()
        .flex_none()
        .flex_row()
        .items_center()
        .justify_between()
        .px(px(10.))
        .py(px(6.))
        .bg(palette().paper);
    for filter in [ShelfFilter::All, ShelfFilter::Novels, ShelfFilter::Comics] {
        bar = bar.child(nav_item(state.clone(), filter, layout));
    }
    bar.child(button::rail_action(
        t!("nav.journal").to_string(),
        Glyph::Grid,
        String::new(),
        computed(move || active.journal_open()),
        true,
        move || journal.show_journal(),
    ))
    .child(button::icon_button(
        Glyph::Globe,
        t!("library.discover").to_string(),
        move || sources.open_sources(),
    ))
    .child(sync_row(state.clone(), layout))
    .child(settings_row(state, layout))
}

fn matches_entry(title: &str, a: &kanso_core::Annotation, query: &str) -> bool {
    let key = query.trim().to_lowercase();
    key.is_empty()
        || [title, &a.quote, &a.note]
            .iter()
            .any(|v| v.to_lowercase().contains(&key))
}

fn year_chart(months: [u8; 12]) -> View {
    let p = palette();
    let mut row = view().flex_row().w_full().items_end().gap(px(3.));
    let max = months.iter().copied().max().unwrap_or_default().max(1);
    for (i, days) in months.into_iter().enumerate() {
        let count = if days > 0 {
            days.to_string()
        } else {
            String::new()
        };
        row = row.child(
            view()
                .flex_1()
                .flex_col()
                .items_center()
                .gap(px(3.))
                .child(text(count).text_size(px(10.)).text_color(p.ink))
                .child(
                    view()
                        .w(px(10.))
                        .h(px(2. + 26. * f32::from(days) / f32::from(max)))
                        .rounded(px(3.))
                        .bg(if days > 0 { p.accent } else { p.line }),
                )
                .child(
                    text(format!("{:02}", i + 1))
                        .text_size(px(10.))
                        .font_family(mono_family())
                        .text_color(p.muted),
                ),
        );
    }
    view()
        .flex_col()
        .p(px(space::SM))
        .rounded(px(radius::CONTROL))
        .bg(p.well)
        .child(
            text(t!("journal.monthly").to_string())
                .text_size(px(type_size::CAPTION))
                .text_color(p.muted),
        )
        .child(row)
}

fn journal_sheet(state: AppState) -> AnyElement {
    if !state.journal_open() {
        return view().into_element();
    }
    let close = state.clone();
    let cancel = state.clone();
    let export_state = state.clone();
    let p = palette();
    let query = signal(String::new());
    let tab = signal(0usize);
    let stats = state.reading_stats(None);
    let content = view()
        .h_full()
        .flex_col()
        .p(px(space::LG))
        .gap(px(space::MD))
        .child(
            view()
                .flex_row()
                .justify_between()
                .items_center()
                .gap(px(space::SM))
                .child(
                    text(t!("nav.journal").to_string())
                        .text_size(px(type_size::TITLE))
                        .text_color(p.ink),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(space::XS))
                        .child(dynamic(move || {
                            let active = tab.get();
                            segmented::group([
                                segmented::text_item(
                                    t!("reader.notes").to_string(),
                                    active == 0,
                                    move || tab.set(0),
                                )
                                .into_element(),
                                segmented::text_item(
                                    t!("vocab.title").to_string(),
                                    active == 1,
                                    move || tab.set(1),
                                )
                                .into_element(),
                            ])
                        }))
                        .child(button::icon_button(
                            Glyph::Xmark,
                            t!("reader.cancel").to_string(),
                            move || close.dismiss_journal(),
                        )),
                ),
        )
        .child(
            text(
                t!(
                    "journal.year",
                    days = stats.days,
                    books = stats.books,
                    minutes = stats.minutes,
                    finished = stats.finished
                )
                .to_string(),
            )
            .text_size(px(type_size::LABEL))
            .text_color(p.muted),
        )
        .child(year_chart(state.monthly_days()))
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .gap(px(space::SM))
                .child(
                    input()
                        .flex_1()
                        .value(move || query.get())
                        .on_change(move |q: &str| query.set(q.to_owned()))
                        .placeholder(t!("journal.search"))
                        .px(px(10.))
                        .py(px(8.))
                        .bg(p.well)
                        .rounded(px(radius::CONTROL))
                        .text_color(p.ink),
                )
                .child(dynamic(move || {
                    if tab.get() == 1 {
                        let exp = export_state.clone();
                        button::chip(t!("vocab.export_anki").to_string(), false, move || {
                            exp.export_vocab_anki()
                        })
                        .into_element()
                    } else {
                        view().into_element()
                    }
                })),
        )
        .child(dynamic(move || {
            let q = query.get();
            if tab.get() == 1 {
                let needle = q.trim().to_lowercase();
                let words = state.vocab_entries();
                let mut list = view().w_full().flex_col().gap(px(space::SM));
                let mut count = 0;
                for entry in words.into_iter().filter(|e| {
                    needle.is_empty()
                        || e.word.to_lowercase().contains(&needle)
                        || e.reading.to_lowercase().contains(&needle)
                        || e.meaning.to_lowercase().contains(&needle)
                        || e.book_title.to_lowercase().contains(&needle)
                }) {
                    count += 1;
                    let del = state.clone();
                    let id = entry.id;
                    let mut header = view().flex_row().items_center().gap(px(space::SM)).child(
                        text(entry.word.clone())
                            .text_size(px(type_size::BODY))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.ink),
                    );
                    if !entry.reading.is_empty() {
                        header = header.child(
                            text(format!("[{}]", entry.reading))
                                .font_family(mono_family())
                                .text_size(px(type_size::CAPTION))
                                .text_color(p.accent),
                        );
                    }
                    let mut card = view()
                        .w_full()
                        .flex_col()
                        .gap(px(4.))
                        .p(px(space::MD))
                        .bg(p.well)
                        .rounded(px(radius::CONTROL))
                        .child(
                            view()
                                .w_full()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .child(header)
                                .child(button::icon_button(
                                    Glyph::Xmark,
                                    t!("reader.delete_item").to_string(),
                                    move || del.remove_vocab_entry(id),
                                )),
                        );
                    if !entry.meaning.is_empty() {
                        card = card.child(
                            text(entry.meaning.clone())
                                .number_of_lines(3)
                                .text_size(px(type_size::LABEL))
                                .text_color(p.ink),
                        );
                    }
                    if !entry.context.is_empty() {
                        card = card.child(
                            text(entry.context.clone())
                                .number_of_lines(2)
                                .text_size(px(type_size::CAPTION))
                                .text_color(p.muted),
                        );
                    }
                    list = list.child(card);
                }
                if count == 0 {
                    list = list.child(text(t!("vocab.empty").to_string()).text_color(p.muted));
                }
                return scroll().flex_1().w_full().child(list);
            }
            let rows = state.journal_entries();
            let mut list = view().w_full().flex_col().gap(px(space::MD));
            let mut count = 0;
            for (title, a) in rows.iter().filter(|(title, a)| matches_entry(title, a, &q)) {
                count += 1;
                let jump = state.clone();
                let entry = a.clone();
                let label = format!("{}  ·  {}", title, a.chapter + 1);
                let mut row = view()
                    .w_full()
                    .flex_col()
                    .gap(px(5.))
                    .p(px(space::MD))
                    .bg(p.well)
                    .rounded(px(radius::CONTROL))
                    .child(
                        text(label.clone())
                            .text_color(p.accent)
                            .text_size(px(type_size::CAPTION)),
                    )
                    .child(
                        text(a.quote.clone())
                            .number_of_lines(4)
                            .text_color(p.ink)
                            .text_size(px(type_size::BODY)),
                    );
                if !a.note.is_empty() {
                    row = row.child(
                        text(a.note.clone())
                            .text_color(p.muted)
                            .text_size(px(type_size::LABEL)),
                    );
                }
                list = list.child(button::content(
                    label,
                    false,
                    move || jump.open_entry(&entry),
                    row,
                ));
            }
            if count == 0 {
                list = list.child(text(t!("journal.empty").to_string()).text_color(p.muted));
            }
            scroll().flex_1().w_full().child(list)
        }));
    dialog::modal(
        t!("nav.journal").to_string(),
        610.,
        500.,
        move || cancel.dismiss_journal(),
        content,
    )
    .into_element()
}

fn sidebar(state: AppState, layout: Layout) -> View {
    let compact = layout.compact;
    let palette = palette();
    let width = layout.rail;

    let mut nav = view().flex_col().gap(px(1.0));
    for filter in [ShelfFilter::All, ShelfFilter::Novels, ShelfFilter::Comics] {
        nav = nav.child(nav_item(state.clone(), filter, layout));
    }
    let mut sources = view().flex_col().gap(px(1.0));
    for filter in [ShelfFilter::Local, ShelfFilter::Remote] {
        sources = sources.child(nav_item(state.clone(), filter, layout));
    }

    let open_journal = state.clone();
    let active = state.clone();
    nav = nav.child(button::rail_action(
        t!("nav.journal").to_string(),
        Glyph::Bookmark,
        String::new(),
        computed(move || active.journal_open()),
        compact,
        move || open_journal.show_journal(),
    ));
    let mut rail = surface::chrome(
        view()
            .w(px(width))
            .h_full()
            .flex_none()
            .flex_col()
            .px(px(if compact { 7.0 } else { 14.0 }))
            .pt(px(titlebar::inset() + if compact { 12.0 } else { 20.0 }))
            .pb(px(if compact { 10.0 } else { 16.0 })),
    );

    if compact {
        let sync_state = state.clone();
        rail = rail
            .items_center()
            .child(brand_mark(26.0))
            .child(view().h(px(12.0)))
            .child(nav)
            .child(view().w(px(28.0)).my(px(7.0)).child(surface::hairline_h()))
            .child(sources)
            .child(view().flex_1())
            .child(view().w(px(28.0)).mb(px(7.0)).child(surface::hairline_h()))
            .child(sync_row(sync_state, layout))
            .child(settings_row(state, layout));
        return rail;
    }

    let sync_state = state.clone();
    let col_state = state.clone();
    rail = rail
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .px(px(space::SM))
                .pb(px(22.0))
                .child(brand_mark(28.0))
                .child(
                    text("Kanso")
                        .font_family(display_family())
                        .text_size(px(type_size::TITLE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .letter_spacing(px(-0.4))
                        .text_color(palette.ink),
                ),
        )
        .child(nav_label(t!("nav.library"), layout.tight()))
        .child(nav)
        .child(
            view()
                .pt(px(18.0))
                .child(nav_label(t!("nav.sources"), layout.tight())),
        )
        .child(sources)
        .child(dynamic(move || sidebar_collections(col_state.clone())))
        .child(view().flex_1())
        .child(view().mx(px(space::SM)).child(surface::hairline_h()))
        .child(
            view()
                .mt(px(space::MD))
                .flex_col()
                .gap(px(2.0))
                .child(sync_row(sync_state, layout))
                .child(settings_row(state, layout)),
        );
    rail
}

fn nav_label(label: String, _tight: bool) -> impl IntoElement {
    view().px(px(space::SM)).pb(px(5.0)).child(
        text(label)
            .role(AccessibilityRole::Header)
            .accessibility_level(3)
            .text_size(px(type_size::CAPTION))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(palette().faint),
    )
}

fn brand_mark(size: f32) -> View {
    view()
        .w(px(size))
        .h(px(size))
        .flex_none()
        .rounded(px((size * 0.24).round()))
        .overflow_hidden()
        .shadow(card_shadow())
        .child(
            image(move || {
                if dark() {
                    ImageSrc::from(&crate::theme::BRAND_LIGHT)
                } else {
                    ImageSrc::from(&crate::theme::BRAND_DARK)
                }
            })
            .w_full()
            .h_full()
            .object_fit(ResizeMode::Cover),
        )
}

/// One room of the library, as a selected, keyboard-reachable button.
fn nav_item(state: AppState, filter: ShelfFilter, layout: Layout) -> impl IntoElement {
    let count = state.filter_count(filter).to_string();
    let active_state = state.clone();
    let active = computed(move || active_state.filter() == filter);
    let pick = state;
    let glyph = match filter {
        ShelfFilter::All => Glyph::Library,
        ShelfFilter::Novels => Glyph::Novel,
        ShelfFilter::Comics => Glyph::Comic,
        ShelfFilter::Local => Glyph::Laptop,
        ShelfFilter::Remote => Glyph::Globe,
    };
    button::rail_action(
        filter_name(filter),
        glyph,
        count,
        active,
        layout.compact,
        move || pick.set_filter(filter),
    )
}

/// Top-level Multi-Device Sync entry above Settings in the left rail.
fn sync_row(state: AppState, layout: Layout) -> impl IntoElement {
    let active_state = state.clone();
    let badge = if state.sync_any_active() {
        "●".to_owned()
    } else {
        String::new()
    };
    let open = state;
    button::rail_action(
        t!("nav.sync").to_string(),
        Glyph::Sync,
        badge,
        computed(move || active_state.sync_open()),
        layout.compact,
        move || open.open_sync(),
    )
}

/// The way to the settings, at the foot of the rail.
fn settings_row(state: AppState, layout: Layout) -> impl IntoElement {
    let open = state;
    button::rail_action(
        t!("nav.settings").to_string(),
        Glyph::Sliders,
        String::new(),
        computed(|| false),
        layout.compact,
        move || open.open_settings(),
    )
}

// ---------------------------------------------------------------------------
// head and collection line

fn main_area(state: AppState, layout: Layout) -> View {
    let head = state.clone();
    let onboard = state.clone();
    let body = state.clone();
    let overlay = state.clone();
    view()
        .flex_1()
        .h_full()
        .min_w(px(0.0))
        .relative()
        .flex_col()
        .bg(palette().paper)
        .child(header(head, layout))
        .child(surface::hairline_h())
        .child(dynamic(move || {
            onboarding_banner(onboard.clone(), layout.margin)
        }))
        .child(
            view()
                .flex_1()
                .w_full()
                .min_h(px(0.0))
                .relative()
                .child(dynamic(move || match body.view_mode() {
                    ViewMode::Catalog => catalog_body(body.clone(), layout),
                    ViewMode::Shelf => archive_body(body.clone(), layout),
                })),
        )
        .child(dynamic(move || {
            if layout.compact && overlay.search_open() {
                search_overlay(overlay.clone())
            } else {
                view()
            }
        }))
}

fn header(state: AppState, layout: Layout) -> View {
    let palette = palette();
    let compact = layout.compact;
    let title_state = state.clone();
    let count_state = state.clone();
    let sorts = state.clone();
    let switch = state.clone();
    let search = state.clone();
    let search_icon = state.clone();
    let discover = state.clone();
    let batch_btn = state.clone();
    let import = state;

    view()
        .w_full()
        .pb(px(if compact { 10.0 } else { 14.0 }))
        .flex_none()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(space::MD))
        .px(px(layout.margin))
        .pt(px(titlebar::inset()
            + if compact {
                8.0
            } else if layout.wide() {
                18.0
            } else {
                14.0
            }))
        .child(
            view()
                .flex_col()
                .min_w(px(0.0))
                .child(
                    text(move || {
                        title_state
                            .active_collection_name()
                            .unwrap_or_else(|| filter_name(title_state.filter()))
                    })
                    .role(AccessibilityRole::Header)
                    .accessibility_level(1)
                    .number_of_lines(1)
                    .font_family(display_family())
                    .text_size(px(if compact {
                        type_size::HEADLINE
                    } else {
                        type_size::DISPLAY
                    }))
                    .line_height(px(if compact { 24.0 } else { 34.0 }))
                    .font_weight(FontWeight::BOLD)
                    .letter_spacing(px(-0.8))
                    .text_color(palette.ink),
                )
                .child(if compact {
                    view().into_element()
                } else {
                    text(move || books_count(count_state.visible_books().len()))
                        .text_size(px(type_size::LABEL))
                        .text_color(palette.faint)
                        .mt(px(2.0))
                        .into_element()
                }),
        )
        .child(view().flex_1().h(px(40.0)).window_drag(true))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(if compact { 6.0 } else { 8.0 }))
                .child(sort_control(sorts, layout))
                .child(dynamic(move || {
                    if layout.width < 620. || batch_btn.library_len() == 0 {
                        return view().into_element();
                    }
                    let active = batch_btn.batch_mode();
                    let toggle = batch_btn.clone();
                    button::chip(
                        if active {
                            t!("library.batch_done").to_string()
                        } else {
                            t!("library.batch_select").to_string()
                        },
                        active,
                        move || toggle.toggle_batch_mode(),
                    )
                    .into_element()
                }))
                .child(dynamic(move || view_switch(switch.clone(), layout)))
                .child(if compact {
                    button::icon_button(
                        Glyph::Search,
                        t!("library.search_short").to_string(),
                        move || search_icon.focus_search(),
                    )
                    .into_element()
                } else {
                    search_field(search, layout).into_element()
                })
                .child(if layout.width < 620. {
                    view().into_element()
                } else if compact {
                    button::icon_button(
                        Glyph::Globe,
                        t!("library.discover").to_string(),
                        move || discover.open_sources(),
                    )
                    .into_element()
                } else {
                    button::secondary(
                        t!("library.discover").to_string(),
                        Some(Glyph::Globe),
                        move || discover.open_sources(),
                    )
                    .into_element()
                })
                .child(if compact {
                    button::primary_icon(Glyph::Plus, t!("library.import").to_string(), move || {
                        import.import()
                    })
                    .into_element()
                } else {
                    button::primary(
                        t!("library.import").to_string(),
                        Some(Glyph::Plus),
                        move || import.import(),
                    )
                    .into_element()
                }),
        )
}

fn search_field(state: AppState, layout: Layout) -> View {
    let palette = palette();
    let field = state.search_field();
    let value = state.clone();
    let submit = state.clone();
    let change = state.clone();
    let trailing = state.clone();
    view()
        .h(px(size::CONTROL))
        .w(px(if layout.wide() { 196.0 } else { 156.0 }))
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .px(px(10.0))
        .rounded(px(radius::FULL))
        .bg(palette.well)
        .child(icon(Glyph::Search, 13.0, palette.faint))
        .child(
            input()
                .value(move || value.search())
                .placeholder(t!("library.search"))
                .text_size(px(type_size::LABEL))
                .text_color(palette.ink)
                .flex_1()
                .element_ref(&field)
                .on_focus({
                    let state = state.clone();
                    move || state.search_focus_changed(true)
                })
                .on_blur({
                    let state = state.clone();
                    move || state.search_focus_changed(false)
                })
                .return_key_type(ReturnKeyType::Search)
                .on_submit(move |text: &str| submit.set_search(text.to_owned()))
                .on_change(move |text: &str| change.set_search(text.to_owned())),
        )
        .child(dynamic(move || {
            if trailing.search().is_empty() {
                text("⌘F")
                    .font_family(mono_family())
                    .text_size(px(type_size::MICRO))
                    .text_color(palette.quiet)
                    .into_element()
            } else {
                let clear_state = trailing.clone();
                button::clear_icon(t!("library.clear_search").to_string(), move || {
                    clear_state.set_search(String::new());
                })
                .into_element()
            }
        }))
}

/// The compact window's search field, over the page while it is open.
fn search_overlay(state: AppState) -> View {
    let palette = palette();
    let field = state.search_field();
    let value = state.clone();
    let submit = state.clone();
    let change = state.clone();
    let close = state.clone();
    let dismiss = state.clone();
    let bar = surface::overlay(
        view()
            .w_full()
            .h(px(38.0))
            .flex_row()
            .items_center()
            .gap(px(7.0))
            .px(px(12.0))
            .child(icon(Glyph::Search, 14.0, palette.faint))
            .child(
                input()
                    .value(move || value.search())
                    .placeholder(t!("library.search"))
                    .auto_focus(true)
                    .text_size(px(type_size::BODY))
                    .text_color(palette.ink)
                    .flex_1()
                    .element_ref(&field)
                    .on_focus({
                        let state = state.clone();
                        move || state.search_focus_changed(true)
                    })
                    .on_blur({
                        let state = state.clone();
                        move || state.search_focus_changed(false)
                    })
                    .return_key_type(ReturnKeyType::Search)
                    .on_submit(move |text: &str| {
                        submit.set_search(text.to_owned());
                        submit.close_search();
                    })
                    .on_change(move |text: &str| change.set_search(text.to_owned()))
                    .on_key_press(move |key: &str| {
                        if key == "Escape" {
                            close.close_search();
                        }
                    }),
            )
            .child(button::icon_button(
                Glyph::Xmark,
                t!("library.close").to_string(),
                move || dismiss.close_search(),
            )),
        radius::CARD,
    );
    view()
        .absolute()
        .left(px(12.0))
        .right(px(12.0))
        .top(px(8.0))
        .z_index(80)
        .child(bar)
}

const SORT_ORDER: [Sort; 3] = [Sort::RecentlyOpened, Sort::Title, Sort::RecentlyAdded];

fn sort_control(state: AppState, _layout: Layout) -> AnyElement {
    // Rebuild when the order changes: the trigger's label, accessibility
    // name and the checked row all follow `sort`, and the base Menu owns
    // only its open state.
    dynamic(move || sort_menu(state.clone())).into_element()
}

fn sort_menu(state: AppState) -> impl IntoElement {
    let current = state.sort();
    let trigger = ui_menu::trigger(
        sort_name(current),
        format!("{}: {}", t!("library.sort"), sort_name(current)),
    );
    let open = {
        let state = state.clone();
        move || state.sort_menu_open()
    };
    let close = state.clone();
    let items = {
        let state = state.clone();
        move || {
            SORT_ORDER
                .into_iter()
                .map(|sort| {
                    let pick = state.clone();
                    ui_menu::item(sort_name(sort), current == sort, move || {
                        pick.choose_sort(sort);
                    })
                    .into_element()
                })
                .collect()
        }
    };
    ui_menu::menu(
        trigger,
        open,
        move |next| close.set_sort_menu_open(next),
        items,
    )
}

fn view_switch(state: AppState, layout: Layout) -> impl IntoElement {
    let current = state.view_mode();
    let compact = layout.compact || layout.width < 1100.0;
    let mut items = Vec::new();
    for (position, mode) in ViewMode::ALL.into_iter().enumerate() {
        let target = state.clone();
        let label = match mode {
            ViewMode::Catalog => t!("library.view_catalog"),
            ViewMode::Shelf => t!("library.view_shelf"),
        };
        let glyph = match mode {
            ViewMode::Catalog => Glyph::Grid,
            ViewMode::Shelf => Glyph::Library,
        };
        items.push(
            segmented::item(
                label,
                glyph,
                current == mode,
                compact,
                position == 0,
                move || target.set_view_mode(mode),
            )
            .into_element(),
        );
    }
    segmented::group(items)
}

// ---------------------------------------------------------------------------
// empty

fn empty_state(state: AppState, layout: Layout, whole_library: bool) -> View {
    let palette = palette();
    let query = state.search();
    let (title, body) = if whole_library {
        (t!("library.empty_title"), t!("library.empty_body"))
    } else if query.trim().is_empty() {
        match state.filter() {
            ShelfFilter::Novels => (
                t!("library.empty_novels_title"),
                t!("library.empty_novels_body"),
            ),
            ShelfFilter::Comics => (
                t!("library.empty_comics_title"),
                t!("library.empty_comics_body"),
            ),
            ShelfFilter::Local => (
                t!("library.empty_local_title"),
                t!("library.empty_local_body"),
            ),
            ShelfFilter::Remote => (
                t!("library.empty_online_title"),
                t!("library.empty_online_body"),
            ),
            ShelfFilter::All => (t!("library.empty_title"), t!("library.empty_body")),
        }
    } else {
        (
            t!("library.no_match", query = query),
            t!("library.no_match_body"),
        )
    };
    let clear = state.clone();
    let import = state.clone();
    let discover = state.clone();
    let mut actions = view().flex_row().items_center().gap(px(space::SM));
    if whole_library {
        actions = actions
            .child(button::secondary(
                t!("library.empty_online").to_string(),
                None,
                move || discover.open_sources(),
            ))
            .child(button::primary(
                t!("library.empty_import").to_string(),
                Some(Glyph::Plus),
                move || import.import(),
            ));
    } else {
        actions = actions.child(button::secondary(
            if query.trim().is_empty() {
                t!("nav.all").to_string()
            } else {
                t!("library.clear_search").to_string()
            },
            None,
            move || clear.clear_library_filters(),
        ));
    }
    view()
        .w_full()
        .min_h(px((layout.height - 220.0).max(280.0)))
        .items_center()
        .justify_center()
        .px(px(layout.margin))
        .child(
            view()
                .w(px(if layout.compact { 340.0 } else { 380.0 }))
                .flex_col()
                .items_center()
                .child(
                    view()
                        .w(px(8.0))
                        .h(px(8.0))
                        .rounded_full()
                        .bg(palette.accent),
                )
                .child(
                    text(title)
                        .font_family(display_family())
                        .text_size(px(if layout.compact { 24.0 } else { 30.0 }))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette.ink)
                        .mt(px(14.0)),
                )
                .child(
                    text(body)
                        .text_size(px(type_size::LABEL))
                        .line_height(px(19.0))
                        .text_color(palette.faint)
                        .mt(px(space::SM)),
                )
                .child(actions.mt(px(18.0)))
                .child(if whole_library {
                    view().mt(px(space::MD)).child(button::ghost(
                        t!("library.samples").to_string(),
                        move || state.sample_shelf(),
                    ))
                } else {
                    view()
                }),
        )
}

// ---------------------------------------------------------------------------
// notices

/// A message for the reader, in a small card at the foot of the page.
fn notice_toast(state: AppState) -> View {
    let Some(notice) = state.notice() else {
        return view();
    };
    let palette = palette();
    let dismiss = state;
    let toast = surface::overlay(
        view()
            .flex_row()
            .items_center()
            .gap(px(9.0))
            .px(px(14.0))
            .py(px(10.0))
            .child(
                view()
                    .w(px(7.0))
                    .h(px(7.0))
                    .rounded_full()
                    .bg(palette.accent)
                    .flex_none(),
            )
            .child(
                text(notice)
                    .number_of_lines(3)
                    .text_size(px(type_size::LABEL))
                    .text_color(palette.ink),
            ),
        radius::CARD,
    );
    view()
        .absolute()
        .bottom(px(18.0))
        .right(px(22.0))
        .z_index(100)
        .max_w(px(420.0))
        .on_press(move || dismiss.dismiss_notice())
        .child(toast)
}

// ---------------------------------------------------------------------------
// words

fn filter_name(filter: ShelfFilter) -> String {
    match filter {
        ShelfFilter::All => t!("nav.all"),
        ShelfFilter::Novels => t!("nav.novels"),
        ShelfFilter::Comics => t!("nav.comics"),
        ShelfFilter::Local => t!("nav.local"),
        ShelfFilter::Remote => t!("nav.online"),
    }
}

fn sort_name(sort: Sort) -> String {
    match sort {
        Sort::RecentlyOpened => t!("library.recent"),
        Sort::RecentlyAdded => t!("library.added"),
        Sort::Title => t!("library.title_sort"),
    }
}

fn sort_subtitle(sort: Sort) -> String {
    match sort {
        Sort::RecentlyOpened => t!("library.sort_recent"),
        Sort::RecentlyAdded => t!("library.sort_added"),
        Sort::Title => t!("library.sort_title"),
    }
}

fn books_count(count: usize) -> String {
    if count == 1 {
        t!("library.books_one", count = count)
    } else {
        t!("library.books_other", count = count)
    }
}

fn format_label(book: &Book) -> &'static str {
    match book.format {
        BookFormat::Text => "TXT",
        BookFormat::Epub => "EPUB",
        BookFormat::Cbz => "CBZ",
        BookFormat::Cb7 => "CB7",
        BookFormat::Cbr => "CBR",
        BookFormat::Pdf => "PDF",
        BookFormat::Folder => "DIR",
        BookFormat::Web => "WEB",
    }
}

fn is_web(book: &Book) -> bool {
    book.source.is_remote()
}

fn author_line(book: &Book) -> Option<String> {
    book.author
        .as_deref()
        .map(|author| t!("library.by", author = author))
}

fn meta_line(book: &Book) -> String {
    if book.chapter_count == 0 {
        if is_web(book) {
            t!("library.online")
        } else {
            format_label(book).to_owned()
        }
    } else if is_web(book) {
        t!("library.meta_web", chapters = book.chapter_count)
    } else {
        t!(
            "library.meta_local",
            format = format_label(book),
            chapters = book.chapter_count
        )
    }
}

fn summary_line(book: &Book) -> String {
    if is_web(book) {
        if book.chapter_count == 0 {
            t!("library.summary_web_short")
        } else {
            t!("library.summary_web", chapters = book.chapter_count)
        }
    } else if book.chapter_count == 0 {
        t!("library.summary_local_short", format = format_label(book))
    } else {
        t!(
            "library.summary_local",
            format = format_label(book),
            chapters = book.chapter_count
        )
    }
}

fn chapter_line(book: &Book, progress: Option<&ReadingProgress>) -> String {
    let Some(progress) = progress else {
        return t!("library.not_started");
    };
    if book.chapter_count == 0 {
        return t!("library.visited");
    }
    t!(
        "library.chapter_of",
        chapter = progress.chapter + 1,
        total = book.chapter_count
    )
}

fn when_line(_book: &Book, progress: Option<&ReadingProgress>) -> String {
    let Some(progress) = progress else {
        return t!("library.on_shelf");
    };
    t!("library.last_read", when = when_only(_book, Some(progress)))
}

fn when_only(_book: &Book, progress: Option<&ReadingProgress>) -> String {
    let Some(progress) = progress else {
        return t!("library.on_shelf");
    };
    let now = kanso_core::now_ms();
    let days = ((now - progress.updated_at).max(0) as f64 / 86_400_000.0).floor() as i64;
    if days < 1 {
        t!("library.today").to_string()
    } else if days < 7 {
        t!("library.days_ago", days = days).to_string()
    } else {
        t!("library.earlier").to_string()
    }
}

fn progress_fraction(book: &Book, progress: Option<&ReadingProgress>) -> f32 {
    let Some(progress) = progress else {
        return 0.0;
    };
    if book.chapter_count == 0 {
        return 0.0;
    }
    if progress.finished {
        return 1.0;
    }
    (progress.chapter as f32 / book.chapter_count as f32).clamp(0., 0.99)
}
