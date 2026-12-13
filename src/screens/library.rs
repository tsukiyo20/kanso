//! The library: a paper catalogue, and a physical shelf for the same books.
//!
//! The catalogue is the default view. A large cover, the reader's note and a
//! flat cover index; the shelf is a second, packed bank of physical volumes
//! that can be switched with the same selected book.

use kanso_core::{Book, BookFormat, ReadingProgress, Sort};
use nsh_core::element::{ImageSrc, input};
use nsh_core::prelude::*;

use crate::preferences::ViewMode;
use crate::state::{AppState, ShelfFilter};
use crate::theme::cover_tint;
use crate::ui::button;
use crate::ui::dialog;
use crate::ui::icon::{Glyph, icon};
use crate::ui::menu as ui_menu;
use crate::ui::segmented;
use crate::ui::surface;
use crate::ui::titlebar;
use crate::ui::tokens::{
    accent_tint, card_shadow, clear, cover_shadow, display_family, mono_family, palette, radius,
    size, space, type_size,
};
use crate::widgets::cover::{book_face, cover_height};
use crate::widgets::shelf::archive_bank;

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
    let screen = state;
    view()
        .flex_1()
        .w_full()
        .h_full()
        .relative()
        .overflow_hidden()
        .bg(palette().paper)
        .text_color(palette().ink)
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
    for filter in [
        ShelfFilter::All,
        ShelfFilter::Reading,
        ShelfFilter::Finished,
    ] {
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
    let p = palette();
    let query = signal(String::new());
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
                .child(
                    text(t!("nav.journal").to_string())
                        .text_size(px(type_size::TITLE))
                        .text_color(p.ink),
                )
                .child(button::icon_button(
                    Glyph::Xmark,
                    t!("reader.cancel").to_string(),
                    move || close.dismiss_journal(),
                )),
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
            input()
                .w_full()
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
            let q = query.get();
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
    for filter in [
        ShelfFilter::All,
        ShelfFilter::Reading,
        ShelfFilter::Finished,
    ] {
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
        .child(view().flex_1())
        .child(view().mx(px(space::SM)).child(surface::hairline_h()))
        .child(
            view()
                .mt(px(space::MD))
                .flex_col()
                .gap(px(2.0))
                .child(sync_row(sync_state, layout))
                .child(settings_row(state, layout)),
        )
        .child(
            text(move || t!("settings.version", version = env!("CARGO_PKG_VERSION")))
                .px(px(space::SM))
                .pt(px(10.0))
                .font_family(mono_family())
                .text_size(px(type_size::MICRO))
                .letter_spacing(px(0.6))
                .text_color(palette.quiet),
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
        ShelfFilter::Reading => Glyph::Bookmark,
        ShelfFilter::Finished => Glyph::Check,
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
                    text(move || filter_name(title_state.filter()))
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
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(if compact { 6.0 } else { 8.0 }))
                .child(sort_control(sorts, layout))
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
// catalogue

fn catalog_body(state: AppState, layout: Layout) -> View {
    let books = state.visible_books();
    let all = state.library_len();
    if all == 0 || books.is_empty() {
        return empty_state(state, layout, all == 0);
    }
    let selected = state.selected_index();
    let selected_book = books.get(selected).cloned();
    let Some(book) = selected_book else {
        return empty_state(state, layout, all == 0);
    };
    let progress = state.progress(&book.id);
    let body = view()
        .w_full()
        .flex_col()
        .px(px(layout.margin))
        .pt(px(if layout.compact || layout.height < 900.0 {
            16.0
        } else {
            24.0
        }))
        .pb(px(30.0))
        .child(catalog_hero(
            state.clone(),
            layout,
            book.clone(),
            progress,
            selected,
            books.len(),
        ))
        .child(catalog_index(state, layout, &books, selected));
    view()
        .flex_1()
        .w_full()
        .min_h(px(0.0))
        .child(scroll().flex_1().w_full().child(body))
}

fn catalog_hero(
    state: AppState,
    layout: Layout,
    book: Book,
    progress: Option<ReadingProgress>,
    selected: usize,
    total: usize,
) -> View {
    let cover_w = catalog_cover_width(layout);
    let cover_h = cover_height(cover_w);
    let height = cover_h + 26.0;
    let note_w = if layout.show_note() {
        (layout.content * 0.31).clamp(300.0, 352.0)
    } else {
        0.0
    };
    let gap = if layout.show_note() {
        if layout.wide() { 44.0 } else { 32.0 }
    } else if layout.compact {
        24.0
    } else {
        30.0
    };
    let gaps = if note_w > 0.0 { 2.0 } else { 1.0 };
    let copy_width = (layout.content - cover_w - note_w - gap * gaps).max(160.0);
    let mut row = view()
        .w_full()
        .flex_row()
        .items_start()
        .gap(px(gap))
        .child(catalog_cover_column(
            state.clone(),
            book.clone(),
            cover_w,
            selected,
            total,
        ))
        .child(catalog_copy(
            state.clone(),
            layout,
            book.clone(),
            progress,
            copy_width,
            height,
            selected,
            total,
        ));
    if note_w > 0.0 {
        row = row.child(catalog_note(
            state, layout, book, progress, note_w, height, selected,
        ));
    }
    row
}

fn catalog_cover_width(layout: Layout) -> f32 {
    if layout.width < 620. {
        (layout.content * 0.31).clamp(88., 156.)
    } else if layout.compact {
        (layout.content * 0.26).clamp(170.0, 200.0)
    } else {
        let ratio = if layout.height >= 900.0 { 0.22 } else { 0.19 };
        (layout.content * ratio).clamp(HERO_COVER_MIN, HERO_COVER_MAX)
    }
}

fn catalog_cover_column(
    state: AppState,
    book: Book,
    width: f32,
    selected: usize,
    total: usize,
) -> View {
    let palette = palette();
    let height = cover_height(width);
    let open = state.clone();
    let id = book.id.clone();
    let title = book.title.clone();
    let cover = view()
        .w(px(width))
        .h(px(height))
        .flex_none()
        .rounded(px(radius::CONTROL))
        .overflow_hidden()
        .bg(palette.card)
        .shadow(cover_shadow())
        .child(book_face(book, cover_tint(&title), width));
    let cover = button::content(
        format!("{title}，{}", t!("library.open")),
        true,
        move || open.open(id.clone()),
        cover,
    );
    view()
        .w(px(width))
        .flex_none()
        .flex_col()
        .child(cover)
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .justify_between()
                .pt(px(13.0))
                .child(
                    text(book_code(selected))
                        .font_family(mono_family())
                        .text_size(px(type_size::CAPTION))
                        .letter_spacing(px(0.8))
                        .text_color(palette.faint),
                )
                .child(
                    text(format!("{:02} / {:02}", selected + 1, total))
                        .font_family(mono_family())
                        .text_size(px(type_size::CAPTION))
                        .letter_spacing(px(0.8))
                        .text_color(palette.faint),
                ),
        )
}

#[allow(clippy::too_many_arguments)]
fn catalog_copy(
    state: AppState,
    layout: Layout,
    book: Book,
    progress: Option<ReadingProgress>,
    width: f32,
    height: f32,
    selected: usize,
    total: usize,
) -> View {
    let palette = palette();
    let open = state.clone();
    let details = state.clone();
    let id = book.id.clone();
    let compact = layout.compact;
    let title_size = if compact {
        28.0
    } else if layout.wide() {
        44.0
    } else if layout.content >= 760.0 {
        36.0
    } else {
        32.0
    };
    let fraction = state
        .resume_fraction(&book.id)
        .unwrap_or_else(|| progress_fraction(&book, progress.as_ref()));
    let percent = (fraction * 100.0).round() as i32;
    let started = progress.is_some();
    let author = author_line(&book);
    let meta = meta_line(&book);
    let summary = summary_line(&book);
    let chapter = chapter_line(&book, progress.as_ref());
    let when = when_line(&book, progress.as_ref());
    let mut column = view()
        .w(px(width))
        .h(px(height))
        .min_w(px(0.0))
        .flex_none()
        .flex_col()
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(
                    view()
                        .w(px(6.0))
                        .h(px(6.0))
                        .rounded_full()
                        .bg(palette.accent)
                        .flex_none(),
                )
                .child(
                    text(format!(
                        "{:02} / {:02}  ·  {}",
                        selected + 1,
                        total,
                        t!("library.selected")
                    ))
                    .text_size(px(type_size::CAPTION))
                    .text_color(palette.faint),
                ),
        )
        .child(
            text(book.title.clone())
                .number_of_lines(2)
                .font_family(display_family())
                .text_size(px(title_size))
                .line_height(px(title_size * 1.12))
                .font_weight(FontWeight::SEMIBOLD)
                .letter_spacing(px(if compact { -0.5 } else { -1.0 }))
                .text_color(palette.ink)
                .mt(px(if compact { 13.0 } else { 17.0 })),
        );
    if let Some(author) = author {
        column = column.child(
            text(author)
                .number_of_lines(1)
                .mt(px(if compact { 4.0 } else { 5.0 }))
                .text_size(px(type_size::BODY))
                .text_color(palette.muted),
        );
    }
    column = column
        .child(
            text(meta)
                .number_of_lines(1)
                .mt(px(if compact { 6.0 } else { 8.0 }))
                .text_size(px(type_size::CAPTION))
                .text_color(palette.faint),
        )
        .child(
            text(summary)
                .number_of_lines(if compact { 2 } else { 3 })
                .mt(px(if compact { 13.0 } else { 23.0 }))
                .text_size(px(type_size::BODY))
                .line_height(px(if compact { 19.0 } else { 23.0 }))
                .text_color(palette.muted),
        )
        .child(view().flex_1())
        .child(
            view()
                .w(px(width))
                .child(
                    view()
                        .flex_row()
                        .items_baseline()
                        .justify_between()
                        .gap(px(space::SM))
                        .child(
                            text(move || t!("library.progress"))
                                .text_size(px(type_size::CAPTION))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(palette.faint),
                        )
                        .child(
                            text(format!("{percent}%"))
                                .font_family(mono_family())
                                .text_size(px(type_size::CAPTION))
                                .text_color(palette.muted),
                        ),
                )
                .child(
                    view()
                        .mt(px(8.0))
                        .w_full()
                        .h(px(4.0))
                        .rounded_full()
                        .overflow_hidden()
                        .bg(palette.well)
                        .child(
                            view()
                                .w(percentage(fraction))
                                .h_full()
                                .rounded_full()
                                .bg(palette.accent),
                        ),
                )
                .child(
                    view()
                        .mt(px(space::SM))
                        .flex_row()
                        .items_baseline()
                        .justify_between()
                        .gap(px(space::SM))
                        .child(
                            text(chapter)
                                .number_of_lines(1)
                                .text_size(px(type_size::CAPTION))
                                .text_color(if started {
                                    palette.muted
                                } else {
                                    palette.faint
                                }),
                        )
                        .child(
                            text(when)
                                .number_of_lines(1)
                                .text_size(px(type_size::CAPTION))
                                .text_color(palette.faint),
                        ),
                ),
        )
        .child(
            view()
                .mt(px(if compact { 12.0 } else { 15.0 }))
                .flex_row()
                .items_center()
                .gap(px(17.0))
                .child(button::primary(
                    if started {
                        t!("library.continue_reading").to_string()
                    } else {
                        t!("library.start_reading").to_string()
                    },
                    Some(Glyph::ArrowRight),
                    move || open.open(id.clone()),
                ))
                .child(button::ghost_ref(
                    t!("library.details").to_string(),
                    details.detail_trigger(),
                    move || details.open_detail(),
                )),
        );
    column
}

fn catalog_note(
    state: AppState,
    layout: Layout,
    book: Book,
    progress: Option<ReadingProgress>,
    width: f32,
    height: f32,
    selected: usize,
) -> View {
    let palette = palette();
    let excerpt = state.excerpt(&book);
    let chapter = chapter_line(&book, progress.as_ref());
    let when = when_only(&book, progress.as_ref());
    let chapter_number = progress.map_or(1, |progress| progress.chapter + 1);
    let note = if progress.is_some() {
        t!("library.note_continue", chapter = chapter_number)
    } else {
        t!("library.note_unread")
    };
    let mut column = view()
        .w(px(width))
        .h(px(height))
        .flex_none()
        .flex_col()
        .pl(px(28.0))
        .pt(px(if layout.wide() { 30.0 } else { 22.0 }))
        .border_l_1()
        .border_color(palette.line)
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(
                    view()
                        .w(px(6.0))
                        .h(px(6.0))
                        .rounded_full()
                        .bg(palette.accent)
                        .flex_none(),
                )
                .child(
                    text(t!("library.line_to_keep"))
                        .role(AccessibilityRole::Header)
                        .accessibility_level(2)
                        .text_size(px(type_size::LABEL))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.faint),
                ),
        );
    if let Some(excerpt) = excerpt {
        let quote_size = ((width - 28.0) / 17.0).clamp(15.0, 20.0);
        column = column
            .child(
                text(format!("“{}”", excerpt.text))
                    .number_of_lines(3)
                    .font_family(display_family())
                    .text_size(px(quote_size))
                    .line_height(px(quote_size * 1.6))
                    .text_color(palette.ink)
                    .mt(px(19.0)),
            )
            .child(
                text(excerpt.cite)
                    .mt(px(space::SM))
                    .font_family(mono_family())
                    .text_size(px(type_size::CAPTION))
                    .text_color(palette.faint),
            );
    }
    column = column
        .child(view().my(px(space::XL)).child(surface::hairline_h()))
        .child(
            view()
                .flex_col()
                .gap(px(space::SM))
                .child(note_row(
                    t!("library.current_place").to_string(),
                    chapter,
                    palette,
                ))
                .child(note_row(
                    t!("library.last_opened").to_string(),
                    when,
                    palette,
                ))
                .child(note_row(
                    t!("library.file").to_string(),
                    book_code(selected),
                    palette,
                )),
        )
        .child(
            text(note)
                .number_of_lines(3)
                .mt(px(17.0))
                .text_size(px(type_size::LABEL))
                .line_height(px(18.0))
                .text_color(palette.faint),
        )
        .child(view().flex_1())
        .child(
            text(format!("CATALOG / {}", book_code(selected)))
                .font_family(mono_family())
                .text_size(px(type_size::CAPTION))
                .letter_spacing(px(0.8))
                .text_color(palette.faint),
        );
    column
}

fn note_row(label: String, value: String, palette: crate::theme::Palette) -> View {
    view()
        .flex_row()
        .items_baseline()
        .justify_between()
        .gap(px(space::SM))
        .pb(px(7.0))
        .border_b_1()
        .border_color(palette.line)
        .child(
            text(label)
                .text_size(px(type_size::CAPTION))
                .text_color(palette.faint),
        )
        .child(
            text(value)
                .number_of_lines(1)
                .font_family(mono_family())
                .text_size(px(type_size::CAPTION))
                .text_color(palette.muted),
        )
}

fn catalog_index(state: AppState, layout: Layout, books: &[Book], selected: usize) -> View {
    let palette = palette();
    let gap = if layout.compact {
        14.0
    } else if layout.content >= 1000.0 {
        20.0
    } else {
        16.0
    };
    let (columns, cover_ratio) = if layout.compact {
        (3.0, 0.56)
    } else if layout.content >= 940.0 {
        (5.0, if layout.height >= 900.0 { 0.68 } else { 0.60 })
    } else {
        (4.0, 0.62)
    };
    let card_width = ((layout.content - 2.0 - gap * (columns - 1.0)) / columns)
        .floor()
        .max(60.0);
    let cover_width = (card_width * cover_ratio)
        .clamp(INDEX_COVER_MIN, INDEX_COVER_MAX)
        .min((card_width - space::SM * 2.0).max(52.0));
    let mut row = view().w_full().flex_row().flex_wrap().gap(px(gap));
    for (index, book) in books.iter().enumerate() {
        row = row.child(catalog_card(
            state.clone(),
            layout,
            book.clone(),
            index,
            selected,
            card_width,
            cover_width,
        ));
    }
    view()
        .w_full()
        .mt(px(if layout.compact || layout.height < 900.0 {
            16.0
        } else {
            22.0
        }))
        .child(surface::hairline_h())
        .child(
            view()
                .w_full()
                .pt(px(14.0))
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(7.0))
                        .child(
                            view()
                                .w(px(6.0))
                                .h(px(6.0))
                                .rounded_full()
                                .bg(palette.accent)
                                .flex_none(),
                        )
                        .child(
                            text(t!("library.index"))
                                .role(AccessibilityRole::Header)
                                .accessibility_level(2)
                                .text_size(px(type_size::LABEL))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(palette.muted),
                        )
                        .child(
                            text(format!("{:02}", books.len()))
                                .font_family(mono_family())
                                .text_size(px(type_size::CAPTION))
                                .text_color(palette.faint),
                        ),
                )
                .child(if layout.compact {
                    view().into_element()
                } else {
                    text(format!(
                        "{}  ·  {}",
                        filter_name(ShelfFilter::All),
                        sort_subtitle(state.sort())
                    ))
                    .text_size(px(type_size::CAPTION))
                    .text_color(palette.faint)
                    .into_element()
                }),
        )
        .child(row.mt(px(13.0)))
}

#[allow(clippy::too_many_arguments)]
fn catalog_card(
    state: AppState,
    layout: Layout,
    book: Book,
    index: usize,
    selected: usize,
    card_width: f32,
    cover_width: f32,
) -> impl IntoElement {
    let palette = palette();
    let picked = index == selected;
    let pick = state.clone();
    let title = book.title.clone();
    let author = author_line(&book).unwrap_or_else(|| format_label(&book).to_string());
    let code = index_code(index);
    let label = format!("{title}，{}", t!("library.select"));
    let card = view()
        .w(px(card_width))
        .flex_none()
        .flex_col()
        .p(px(space::SM))
        .rounded(px(radius::CARD))
        .bg(if picked { accent_tint() } else { clear() })
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .h(px(12.0))
                .child(
                    text(code)
                        .font_family(mono_family())
                        .text_size(px(type_size::MICRO))
                        .letter_spacing(px(0.6))
                        .text_color(if picked {
                            palette.accent
                        } else {
                            palette.faint
                        }),
                )
                .child(if picked {
                    view()
                        .w(px(6.0))
                        .h(px(6.0))
                        .rounded_full()
                        .bg(palette.accent)
                        .into_element()
                } else {
                    view().into_element()
                }),
        )
        .child(
            view()
                .mt(px(7.0))
                .w(px(cover_width))
                .h(px(cover_height(cover_width)))
                .rounded(px(radius::CONTROL))
                .overflow_hidden()
                .shadow(card_shadow())
                .child(book_face(book, cover_tint(&title), cover_width)),
        )
        .child(
            text(title)
                .number_of_lines(1)
                .mt(px(9.0))
                .text_size(px(if layout.compact {
                    type_size::CAPTION
                } else {
                    type_size::LABEL
                }))
                .font_weight(if picked {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                })
                .text_color(palette.ink),
        )
        .child(
            text(author)
                .number_of_lines(1)
                .mt(px(3.0))
                .font_family(mono_family())
                .text_size(px(type_size::CAPTION))
                .text_color(palette.faint),
        );
    button::card(label, picked, move || pick.select(index), card)
}

fn book_code(index: usize) -> String {
    format!("KS-{:05}", index + 1)
}

fn index_code(index: usize) -> String {
    format!("NO.{:03}", index + 1)
}

// ---------------------------------------------------------------------------
// archive shelf

fn archive_body(state: AppState, layout: Layout) -> View {
    // The canvas surfaces are theme samples, not adaptive colors; rebuild
    // the stage when the light changes.
    let _appearance = state.appearance();
    let books = state.visible_books();
    let all = state.library_len();
    if all == 0 || books.is_empty() {
        return empty_state(state, layout, all == 0);
    }
    // The stage is built once per book list. The native scroll owns the
    // selected position, so only the detail below follows `selected`; a
    // scroll must not rebuild (and reset) the stage.
    let selected = state.selected_index_untracked();
    // The shelf's live index: it follows the bank at every detent, while the
    // store is written only when a gesture settles. The header and the note
    // read this one signal, so they never disagree with the pulled volume.
    let shelf_index = signal(selected);
    let stage_height = if layout.compact { 350.0 } else { 416.0 };
    let body = view()
        .w_full()
        .flex_col()
        .px(px(layout.margin))
        .pt(px(if layout.compact { 12.0 } else { 18.0 }))
        .pb(px(28.0))
        .child(archive_stage(
            state.clone(),
            &books,
            selected,
            shelf_index,
            layout.content,
            stage_height,
        ))
        .child(dynamic({
            let state = state;
            move || archive_detail_live(state.clone(), layout, shelf_index)
        }));
    view()
        .flex_1()
        .w_full()
        .min_h(px(0.0))
        .child(scroll().flex_1().w_full().child(body))
}

/// The selected volume's note, rebuilt when the shelf comes to rest on a
/// different book. Kept out of the stage so scrolling never resets it.
fn archive_detail_live(state: AppState, layout: Layout, active: Signal<usize>) -> View {
    let books = state.visible_books();
    let selected = active.get();
    let Some(book) = books.get(selected).cloned() else {
        return view();
    };
    let progress = state.progress(&book.id);
    archive_detail(state, layout, book, progress, selected, books.len())
}

fn archive_stage(
    state: AppState,
    books: &[Book],
    selected: usize,
    active: Signal<usize>,
    width: f32,
    height: f32,
) -> View {
    let palette = palette();
    let web = books.iter().filter(|book| is_web(book)).count();
    let local = books.len().saturating_sub(web);
    let count = books.len();
    let shelf_width = width.min(if height < 400.0 {
        ARCHIVE_COMPACT_MAX_WIDTH
    } else {
        ARCHIVE_MAX_WIDTH
    });
    // Keep the board and extracted volumes clear of both control rows.
    let bank_height = height - 68.;
    let stage_ref = element_ref();
    let prev_state = state.clone();
    let next_state = state.clone();
    use crate::preferences::ShelfFinish::*;
    let change = state.clone();
    let name = match state.finish() {
        Paper => t!("finish.paper"),
        Walnut => t!("finish.walnut"),
        Oak => t!("finish.oak"),
        Aluminum => t!("finish.aluminum"),
        Acrylic => t!("finish.acrylic"),
    };
    let scrubber_state = state.clone();
    view()
        .w(px(width))
        .h(px(height))
        .flex_none()
        .relative()
        .bg(palette.paper)
        .child(
            view()
                .absolute()
                .left(px(0.0))
                .right(px(0.0))
                .bottom(px(0.0))
                .z_index(81)
                .child(surface::hairline_h()),
        )
        .child(
            view()
                .absolute()
                .left(px(0.0))
                .right(px(0.0))
                .top(px(0.0))
                .z_index(80)
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            view()
                                .w(px(6.0))
                                .h(px(6.0))
                                .rounded_full()
                                .bg(palette.accent)
                                .flex_none(),
                        )
                        .child(
                            text(format!("{} / {:02}", t!("library.archive_shelf"), count))
                                .role(AccessibilityRole::Header)
                                .accessibility_level(2)
                                .text_size(px(type_size::LABEL))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(palette.faint),
                        ),
                )
                .child(button::chip(format!("{name} ↻"), false, move || {
                    change.cycle_finish()
                }))
                .child(
                    text(move || format!("{:02} / {:02}", active.get() + 1, count))
                        .font_family(mono_family())
                        .text_size(px(type_size::CAPTION))
                        .text_color(palette.faint),
                ),
        )
        .child(
            view()
                .absolute()
                .left(px(0.))
                .right(px(0.))
                .top(px(22.))
                .items_center()
                .justify_center()
                .child(
                    view()
                        .element_ref(&stage_ref)
                        .w(px(shelf_width))
                        .h(px(bank_height))
                        .relative()
                        .child(archive_bank(
                            state,
                            books,
                            selected,
                            active,
                            stage_ref,
                            shelf_width,
                            bank_height,
                        )),
                ),
        )
        .child(dynamic(move || {
            if count <= 1 || active.get() == 0 {
                return view();
            }
            let step = prev_state.clone();
            view()
                .absolute()
                .left(px(4.0))
                .top(px(height * 0.5 - 18.0))
                .z_index(82)
                .child(surface::glass_pill(view().p(px(2.0)).child(
                    button::icon_button(
                        Glyph::ChevronLeft,
                        t!("library.previous").to_string(),
                        move || step.select_relative(-1),
                    ),
                )))
        }))
        .child(dynamic(move || {
            if count <= 1 || active.get() + 1 >= count {
                return view();
            }
            let step = next_state.clone();
            view()
                .absolute()
                .right(px(4.0))
                .top(px(height * 0.5 - 18.0))
                .z_index(82)
                .child(surface::glass_pill(view().p(px(2.0)).child(
                    button::icon_button(
                        Glyph::ChevronRight,
                        t!("library.next").to_string(),
                        move || step.select_relative(1),
                    ),
                )))
        }))
        .child(
            view()
                .absolute()
                .left(px(0.0))
                .right(px(0.0))
                .bottom(px(8.0))
                .z_index(80)
                .flex_row()
                .items_end()
                .justify_between()
                .child(
                    view()
                        .flex_col()
                        .gap(px(3.0))
                        .child(
                            text(format!("NO.{:03}—{:03}", 1, count))
                                .font_family(mono_family())
                                .text_size(px(type_size::CAPTION))
                                .letter_spacing(px(0.8))
                                .text_color(palette.faint),
                        )
                        .child(
                            text(t!("library.local_web", local = local, web = web))
                                .text_size(px(type_size::CAPTION))
                                .text_color(palette.faint),
                        ),
                )
                .child(dynamic(move || {
                    shelf_scrubber(scrubber_state.clone(), count, active.get())
                }))
                .child(
                    view()
                        .flex_col()
                        .items_end()
                        .gap(px(3.0))
                        .child(
                            text("←  →")
                                .font_family(mono_family())
                                .text_size(px(type_size::CAPTION))
                                .letter_spacing(px(1.0))
                                .text_color(palette.faint),
                        )
                        .child(
                            text(move || {
                                format!("{} {:02}", t!("library.selected"), active.get() + 1)
                            })
                            .text_size(px(type_size::CAPTION))
                            .text_color(palette.faint),
                        ),
                ),
        )
}

/// Interactive bottom indicator for the finite shelf: clickable capsule dots
/// for small collections, or a proportional Apple progress pill for large ones.
fn shelf_scrubber(state: AppState, count: usize, active: usize) -> View {
    if count <= 1 {
        return view();
    }
    let palette = palette();
    if count <= 16 {
        let mut dots = view().flex_row().items_center().gap(px(5.0)).pb(px(4.0));
        for index in 0..count {
            let pick = state.clone();
            let current = index == active;
            let dot = view().px(px(2.0)).py(px(4.0)).child(
                view()
                    .w(px(if current { 18.0 } else { 6.0 }))
                    .h(px(6.0))
                    .rounded_full()
                    .bg(if current {
                        palette.accent
                    } else {
                        palette.line_strong
                    }),
            );
            dots = dots.child(button::content(
                format!("{:02} / {:02}", index + 1, count),
                current,
                move || pick.select(index),
                dot,
            ));
        }
        return dots;
    }
    let track_w = 160.0_f32;
    let thumb_w = (track_w / count as f32).clamp(18.0, 44.0);
    let ratio = active as f32 / (count - 1).max(1) as f32;
    let offset = ratio * (track_w - thumb_w);
    view().pb(px(6.0)).child(
        view()
            .w(px(track_w))
            .h(px(4.0))
            .rounded_full()
            .bg(palette.well)
            .relative()
            .overflow_hidden()
            .child(
                view()
                    .absolute()
                    .left(px(offset))
                    .top(px(0.0))
                    .w(px(thumb_w))
                    .h_full()
                    .rounded_full()
                    .bg(palette.accent),
            ),
    )
}

fn archive_detail(
    state: AppState,
    layout: Layout,
    book: Book,
    progress: Option<ReadingProgress>,
    selected: usize,
    total: usize,
) -> View {
    let palette = palette();
    let excerpt = state.excerpt(&book);
    let fraction = state
        .resume_fraction(&book.id)
        .unwrap_or_else(|| progress_fraction(&book, progress.as_ref()));
    let percent = (fraction * 100.0).round() as i32;
    let started = progress.is_some();
    let chapter = chapter_line(&book, progress.as_ref());
    let when = when_line(&book, progress.as_ref());
    let author = author_line(&book);
    let meta = meta_line(&book);
    let summary = summary_line(&book);
    let open = state.clone();
    let details = state.clone();
    let id = book.id.clone();
    let upnext = archive_upnext(state, &book, progress);
    let right_upnext = if layout.height >= 900.0 {
        upnext.clone()
    } else {
        Vec::new()
    };

    // Three columns need 864 points of content. A tighter page stacks the
    // note under the title instead of letting the action row run off the
    // window; the page already scrolls.
    if layout.compact || layout.tight() {
        let mut column = view()
            .w_full()
            .flex_col()
            .pt(px(22.0))
            .child(archive_detail_title(
                &book, author, meta, selected, total, true,
            ))
            .child(
                text(summary)
                    .number_of_lines(3)
                    .mt(px(17.0))
                    .text_size(px(type_size::BODY))
                    .line_height(px(20.0))
                    .text_color(palette.muted),
            );
        if let Some(excerpt) = excerpt {
            column = column.child(
                text(format!("“{}”", excerpt.text))
                    .number_of_lines(3)
                    .mt(px(17.0))
                    .font_family(display_family())
                    .text_size(px(type_size::TITLE))
                    .line_height(px(28.0))
                    .text_color(palette.ink),
            );
        }
        column = column.child(archive_place(
            &book, progress, chapter, when, percent, started, open, details, id, upnext, true,
        ));
        return detail_motion(column);
    }

    let place_width = if layout.content >= 1050.0 {
        320.0
    } else {
        280.0
    };
    let title_width = if layout.content >= 1050.0 {
        330.0
    } else {
        280.0
    };
    let gap = if layout.content >= 1050.0 { 46.0 } else { 32.0 };
    let copy_width = (layout.content - title_width - place_width - gap * 2.0).max(240.0);
    let row = view()
        .w_full()
        .pt(px(space::XL))
        .flex_row()
        .items_start()
        .gap(px(gap))
        .child(
            view()
                .w(px(title_width))
                .flex_none()
                .child(archive_detail_title(
                    &book, author, meta, selected, total, false,
                )),
        )
        .child(
            view()
                .w(px(copy_width))
                .min_w(px(0.0))
                .flex_col()
                .child(
                    text(summary)
                        .number_of_lines(3)
                        .text_size(px(type_size::CONTROL))
                        .line_height(px(23.0))
                        .text_color(palette.muted),
                )
                .child(if let Some(excerpt) = excerpt {
                    text(format!("“{}”", excerpt.text))
                        .number_of_lines(2)
                        .mt(px(22.0))
                        .font_family(display_family())
                        .text_size(px(20.0))
                        .line_height(px(33.0))
                        .text_color(palette.ink)
                        .into_element()
                } else {
                    view().into_element()
                }),
        )
        .child(view().w(px(place_width)).flex_none().child(archive_place(
            &book,
            progress,
            chapter,
            when,
            percent,
            started,
            open,
            details,
            id,
            right_upnext,
            false,
        )));
    let mut detail = view().w_full().child(row);
    if layout.height < 900.0 && !upnext.is_empty() {
        detail = detail.child(upnext_strip(&upnext, palette));
    }
    detail_motion(detail)
}

/// A new selected volume fades up with its note instead of replacing the
/// previous note between frames. The motion is created with the detail, so
/// it plays once per selection and obeys reduced motion natively.
fn detail_motion(detail: View) -> View {
    let reveal = motion().entering(
        MotionPreset::FadeInUp
            .spec()
            .timing(|_| KeyframeTiming::new(220.0)),
    );
    detail.bind_motion(&reveal)
}

fn upnext_strip(entries: &[(String, usize)], palette: crate::theme::Palette) -> View {
    let mut row = view().flex_row().items_center().gap(px(20.0));
    for (title, number) in entries.iter().take(3) {
        row = row.child(
            view()
                .flex_row()
                .items_baseline()
                .gap(px(6.0))
                .min_w(px(0.0))
                .child(
                    text(format!("{number:02}"))
                        .font_family(mono_family())
                        .text_size(px(type_size::CAPTION))
                        .text_color(palette.faint),
                )
                .child(
                    text(title.clone())
                        .number_of_lines(1)
                        .text_size(px(type_size::CAPTION))
                        .text_color(palette.muted),
                ),
        );
    }
    view()
        .w_full()
        .mt(px(14.0))
        .pt(px(9.0))
        .border_t_1()
        .border_color(palette.line)
        .flex_row()
        .items_center()
        .gap(px(20.0))
        .child(
            text(t!("library.up_next"))
                .role(AccessibilityRole::Header)
                .accessibility_level(2)
                .text_size(px(type_size::CAPTION))
                .font_weight(FontWeight::MEDIUM)
                .text_color(palette.faint),
        )
        .child(row)
}

fn archive_detail_title(
    book: &Book,
    author: Option<String>,
    meta: String,
    selected: usize,
    total: usize,
    compact: bool,
) -> View {
    let palette = palette();
    let mut column = view()
        .flex_col()
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(
                    view()
                        .w(px(6.0))
                        .h(px(6.0))
                        .rounded_full()
                        .bg(palette.accent)
                        .flex_none(),
                )
                .child(
                    text(format!(
                        "{:02} / {:02}  ·  {}",
                        selected + 1,
                        total,
                        t!("library.selected")
                    ))
                    .text_size(px(type_size::CAPTION))
                    .text_color(palette.faint),
                ),
        )
        .child(
            text(book.title.clone())
                .number_of_lines(2)
                .font_family(display_family())
                .text_size(px(if compact { 30.0 } else { 42.0 }))
                .line_height(px(if compact { 33.0 } else { 46.0 }))
                .font_weight(FontWeight::SEMIBOLD)
                .letter_spacing(px(-0.8))
                .text_color(palette.ink)
                .mt(px(15.0)),
        );
    if let Some(author) = author {
        column = column.child(
            text(author)
                .number_of_lines(1)
                .mt(px(space::XS))
                .text_size(px(type_size::BODY))
                .text_color(palette.muted),
        );
    }
    column.child(
        text(meta)
            .number_of_lines(1)
            .mt(px(space::SM))
            .text_size(px(type_size::CAPTION))
            .text_color(palette.faint),
    )
}

#[allow(clippy::too_many_arguments)]
fn archive_place(
    book: &Book,
    progress: Option<ReadingProgress>,
    chapter: String,
    when: String,
    percent: i32,
    started: bool,
    open: AppState,
    details: AppState,
    id: kanso_core::BookId,
    upnext: Vec<(String, usize)>,
    compact: bool,
) -> View {
    let palette = palette();
    let left = book
        .chapter_count
        .saturating_sub(progress.map_or(0, |progress| progress.chapter + 1));
    let mut column = view()
        .flex_col()
        .pt(px(if compact { 18.0 } else { 2.0 }))
        .child(
            view()
                .flex_row()
                .items_baseline()
                .justify_between()
                .gap(px(space::SM))
                .child(
                    text(move || t!("library.progress"))
                        .text_size(px(type_size::CAPTION))
                        .text_color(palette.faint),
                )
                .child(
                    text(format!("{percent}%"))
                        .font_family(mono_family())
                        .text_size(px(type_size::CAPTION))
                        .text_color(palette.muted),
                ),
        )
        .child(
            view()
                .mt(px(8.0))
                .w_full()
                .h(px(4.0))
                .rounded_full()
                .overflow_hidden()
                .bg(palette.well)
                .child(
                    view()
                        .w(percentage(percent as f32 / 100.0))
                        .h_full()
                        .rounded_full()
                        .bg(palette.accent),
                ),
        )
        .child(
            view()
                .mt(px(space::SM))
                .flex_row()
                .items_baseline()
                .justify_between()
                .gap(px(space::SM))
                .child(
                    text(chapter)
                        .number_of_lines(1)
                        .text_size(px(type_size::CAPTION))
                        .text_color(if started {
                            palette.muted
                        } else {
                            palette.faint
                        }),
                )
                .child(
                    text(when)
                        .number_of_lines(1)
                        .text_size(px(type_size::CAPTION))
                        .text_color(palette.faint),
                ),
        )
        .child(
            view()
                .mt(px(space::LG))
                .flex_row()
                .items_center()
                .gap(px(17.0))
                .child(button::primary(
                    if started {
                        t!("library.continue_reading").to_string()
                    } else {
                        t!("library.start_reading").to_string()
                    },
                    Some(Glyph::ArrowRight),
                    move || open.open(id.clone()),
                ))
                .child(button::ghost_ref(
                    t!("library.details").to_string(),
                    details.detail_trigger(),
                    move || details.open_detail(),
                )),
        );
    if !upnext.is_empty() {
        column = column.child(
            view()
                .mt(px(18.0))
                .pt(px(10.0))
                .border_t_1()
                .border_color(palette.line)
                .child(
                    view().flex_row().items_center().justify_between().child(
                        text(format!(
                            "{}  /  {}",
                            t!("library.up_next"),
                            t!("library.chapters_left", count = left)
                        ))
                        .text_size(px(type_size::CAPTION))
                        .text_color(palette.faint),
                    ),
                )
                .child(
                    view()
                        .flex_col()
                        .gap(px(5.0))
                        .mt(px(7.0))
                        .child(upnext_list(&upnext, palette)),
                ),
        );
    }
    column
}

fn upnext_list(entries: &[(String, usize)], palette: crate::theme::Palette) -> View {
    let mut list = view().flex_col().gap(px(5.0));
    for (title, number) in entries.iter().take(3) {
        list = list.child(
            view()
                .flex_row()
                .items_baseline()
                .gap(px(7.0))
                .child(
                    text(format!("{number:02}"))
                        .font_family(mono_family())
                        .text_size(px(type_size::CAPTION))
                        .text_color(palette.faint),
                )
                .child(
                    text(title.clone())
                        .number_of_lines(1)
                        .text_size(px(type_size::CAPTION))
                        .text_color(palette.muted),
                ),
        );
    }
    list
}

fn archive_upnext(
    state: AppState,
    book: &Book,
    progress: Option<ReadingProgress>,
) -> Vec<(String, usize)> {
    let mut entries = state.catalog_preview(book, 4);
    if progress.is_some() && entries.len() > 1 {
        entries.remove(0);
    }
    entries.truncate(3);
    entries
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
            ShelfFilter::Reading => (
                t!("library.empty_reading_title"),
                t!("library.empty_reading_body"),
            ),
            ShelfFilter::Finished => (
                t!("library.empty_finished_title"),
                t!("library.empty_finished_body"),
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
// detail sheet

fn detail_sheet(state: AppState) -> AnyElement {
    if !state.detail_open() {
        return view().into_element();
    }
    let close = state.clone();
    let head = state.clone();
    let body = state.clone();
    let foot = state.clone();
    let flight = state;
    let content = view()
        .h_full()
        .flex_col()
        .child(dynamic(move || {
            let Some((book, progress)) = head.selected_book() else {
                return view().into_element();
            };
            sheet_head(head.clone(), book, progress.as_ref()).into_element()
        }))
        .child(surface::hairline_h())
        .child(sheet_body_slot(body))
        .child(surface::hairline_h())
        .child(dynamic(move || {
            let Some((book, progress)) = foot.selected_book() else {
                return view().into_element();
            };
            sheet_foot(foot.clone(), book, progress.as_ref()).into_element()
        }));
    dialog::modal_with_overlay(
        t!("library.sheet_title").to_string(),
        660.0,
        if window().width.0 < 560. { 580. } else { 448. },
        move || close.close_detail(),
        content,
        crate::widgets::hero::flight(flight),
    )
    .into_element()
}

fn sheet_body_slot(state: AppState) -> View {
    if window().width.0 < 560. {
        return view()
            .flex_1()
            .min_h(px(0.))
            .p(px(space::MD))
            .child(dynamic(move || {
                let Some((book, _)) = state.selected_book() else {
                    return view().into_element();
                };
                let mut column = view().w_full().flex_col().gap(px(space::LG));
                if !state.detail_editing() {
                    column = column.child(
                        view().w_full().items_center().py(px(space::SM)).child(
                            view()
                                .w(px(DETAIL_COVER))
                                .h(px(cover_height(DETAIL_COVER)))
                                .element_ref(&state.detail_cover())
                                .rounded(px(radius::CONTROL))
                                .shadow(cover_shadow())
                                .overflow_hidden()
                                .child(book_face(
                                    book.clone(),
                                    cover_tint(&book.title),
                                    DETAIL_COVER,
                                )),
                        ),
                    );
                }
                scroll()
                    .w_full()
                    .h_full()
                    .child(column.child(sheet_body_copy(
                        state.clone(),
                        book,
                        detail_position(&state),
                    )))
                    .into_element()
            }));
    }
    let cover_ref = state.detail_cover();
    let cover_state = state.clone();
    let copy_state = state;
    view()
        .flex_1()
        .min_h(px(0.0))
        .flex_row()
        .gap(px(22.0))
        .px(px(22.0))
        .pt(px(20.0))
        .pb(px(10.0))
        .child(
            view()
                .w(px(DETAIL_COVER))
                .h(px(cover_height(DETAIL_COVER)))
                .flex_none()
                .element_ref(&cover_ref)
                .child(dynamic(move || {
                    let Some((book, _)) = cover_state.selected_book() else {
                        return view().into_element();
                    };
                    let flying = cover_state.hero().is_some();
                    view()
                        .w(px(DETAIL_COVER))
                        .h(px(cover_height(DETAIL_COVER)))
                        .rounded(px(radius::CONTROL))
                        .overflow_hidden()
                        .shadow(cover_shadow())
                        .opacity(if flying { 0.0 } else { 1.0 })
                        .child(book_face(
                            book.clone(),
                            cover_tint(&book.title),
                            DETAIL_COVER,
                        ))
                        .into_element()
                })),
        )
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .flex_col()
                .child(dynamic(move || {
                    let Some((book, _)) = copy_state.selected_book() else {
                        return view().into_element();
                    };
                    scroll()
                        .w_full()
                        .h_full()
                        .child(sheet_body_copy(
                            copy_state.clone(),
                            book,
                            detail_position(&copy_state),
                        ))
                        .into_element()
                })),
        )
}

fn detail_position(state: &AppState) -> (usize, usize, String) {
    let books = state.visible_books();
    let index = state.selected_index();
    let source = books
        .get(index)
        .map(|book| {
            if is_web(book) {
                t!("library.online")
            } else {
                format_label(book).to_owned()
            }
        })
        .unwrap_or_default();
    (index + 1, books.len(), source)
}

fn sheet_head(state: AppState, book: Book, progress: Option<&ReadingProgress>) -> View {
    let palette = palette();
    let close = state.clone();
    let actions = detail_actions_menu(state.clone(), book, progress);
    view()
        .w_full()
        .h(px(48.0))
        .flex_none()
        .flex_row()
        .items_center()
        .justify_between()
        .px(px(22.0))
        .pr(px(18.0))
        .child(
            text(move || t!("library.sheet_title"))
                .role(AccessibilityRole::Header)
                .accessibility_level(1)
                .text_size(px(type_size::TITLE))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(palette.ink),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(space::SM))
                .child(actions)
                .child(button::icon_button_ref(
                    Glyph::Xmark,
                    t!("library.close").to_string(),
                    state.detail_close(),
                    move || {
                        close.close_detail();
                    },
                )),
        )
}

fn detail_actions_menu(
    state: AppState,
    book: Book,
    progress: Option<&ReadingProgress>,
) -> impl IntoElement {
    let started = progress.is_some();
    let finished = progress.is_some_and(|place| place.finished);
    let trigger = ui_menu::icon_trigger(Glyph::More, t!("library.more_actions").to_string());
    let open = {
        let state = state.clone();
        move || state.detail_menu_open()
    };
    let on_change = state.clone();
    let items = {
        let state = state.clone();
        let id = book.id.clone();
        move || {
            let mut entries = Vec::new();
            {
                let edit = state.clone();
                entries.push(
                    ui_menu::action_item(
                        t!("library.edit_metadata").to_string(),
                        false,
                        move || {
                            edit.begin_edit_metadata();
                        },
                    )
                    .into_element(),
                );
            }
            if book.format == BookFormat::Text && book.source.path().is_some() {
                let clean = state.clone();
                let original = book.clone();
                entries.push(
                    ui_menu::action_item(t!("library.clean_copy").to_string(), false, move || {
                        clean.clean_text_copy(original.clone())
                    })
                    .into_element(),
                );
            }
            if !finished {
                let mark = state.clone();
                let mark_id = id.clone();
                entries.push(
                    ui_menu::action_item(
                        t!("library.mark_finished").to_string(),
                        false,
                        move || {
                            mark.mark_book_finished(&mark_id);
                        },
                    )
                    .into_element(),
                );
            }
            if started {
                let reset = state.clone();
                let reset_id = id.clone();
                entries.push(
                    ui_menu::action_item(
                        t!("library.reset_progress").to_string(),
                        false,
                        move || {
                            reset.reset_book_progress(&reset_id);
                        },
                    )
                    .into_element(),
                );
            }
            let arm = state;
            entries.push(
                ui_menu::action_item(t!("library.remove_book").to_string(), true, move || {
                    arm.arm_remove_book();
                })
                .into_element(),
            );
            entries
        }
    };
    ui_menu::menu(
        trigger,
        open,
        move |next| on_change.set_detail_menu_open(next),
        items,
    )
}

/// Inline metadata editor inside the book detail sheet.
fn sheet_metadata_editor(state: AppState) -> View {
    let palette = palette();
    let t_val = state.clone();
    let t_chg = state.clone();
    let a_val = state.clone();
    let a_chg = state.clone();
    let s_val = state.clone();
    let s_chg = state.clone();
    let v_val = state.clone();
    let v_chg = state.clone();
    let v_sub = state.clone();
    let cancel = state.clone();
    let save = state;

    let field_box = |label_text: String, field: AnyElement| -> View {
        view()
            .w_full()
            .flex_col()
            .gap(px(3.0))
            .child(
                text(label_text)
                    .text_size(px(type_size::CAPTION))
                    .text_color(palette.muted),
            )
            .child(field)
    };

    view()
        .flex_1()
        .min_w(px(0.0))
        .flex_col()
        .gap(px(space::SM))
        .child(field_box(
            t!("library.field_title").to_string(),
            input()
                .value(move || t_val.edit_title())
                .auto_focus(true)
                .text_size(px(type_size::BODY))
                .text_color(palette.ink)
                .w_full()
                .px(px(10.0))
                .py(px(6.0))
                .rounded(px(radius::CONTROL))
                .bg(palette.well)
                .on_change(move |value: &str| t_chg.set_edit_title(value))
                .into_element(),
        ))
        .child(field_box(
            t!("library.field_author").to_string(),
            input()
                .value(move || a_val.edit_author())
                .text_size(px(type_size::BODY))
                .text_color(palette.ink)
                .w_full()
                .px(px(10.0))
                .py(px(6.0))
                .rounded(px(radius::CONTROL))
                .bg(palette.well)
                .on_change(move |value: &str| a_chg.set_edit_author(value))
                .into_element(),
        ))
        .child(
            view()
                .w_full()
                .flex_row()
                .gap(px(space::SM))
                .child(
                    view().flex_1().min_w(px(0.0)).child(field_box(
                        t!("library.field_series").to_string(),
                        input()
                            .value(move || s_val.edit_series())
                            .placeholder(t!("library.series_placeholder"))
                            .text_size(px(type_size::BODY))
                            .text_color(palette.ink)
                            .w_full()
                            .px(px(10.0))
                            .py(px(6.0))
                            .rounded(px(radius::CONTROL))
                            .bg(palette.well)
                            .on_change(move |value: &str| s_chg.set_edit_series(value))
                            .into_element(),
                    )),
                )
                .child(
                    view().w(px(88.0)).flex_none().child(field_box(
                        t!("library.field_volume").to_string(),
                        input()
                            .value(move || v_val.edit_series_index())
                            .placeholder("1")
                            .text_size(px(type_size::BODY))
                            .text_color(palette.ink)
                            .w_full()
                            .px(px(10.0))
                            .py(px(6.0))
                            .rounded(px(radius::CONTROL))
                            .bg(palette.well)
                            .on_change(move |value: &str| v_chg.set_edit_series_index(value))
                            .on_submit(move |_: &str| v_sub.save_edit_metadata())
                            .into_element(),
                    )),
                ),
        )
        .child(
            view()
                .w_full()
                .pt(px(space::XS))
                .flex_row()
                .justify_end()
                .gap(px(space::SM))
                .child(button::ghost(t!("reader.cancel").to_string(), move || {
                    cancel.cancel_edit_metadata()
                }))
                .child(button::primary(
                    t!("library.save_metadata").to_string(),
                    None,
                    move || save.save_edit_metadata(),
                )),
        )
}

fn sheet_body_copy(
    state: AppState,
    book: Book,
    (code, total, source): (usize, usize, String),
) -> View {
    if state.detail_editing() {
        return sheet_metadata_editor(state);
    }
    let palette = palette();
    let meta = meta_line(&book);
    let summary = summary_line(&book);
    let author = author_line(&book);
    let series_badge = book.series.clone().zip(book.series_label());
    let excerpt = state.excerpt(&book);
    let toc = state.catalog_preview(&book, 3);
    let mut copy = view()
        .flex_1()
        .min_w(px(0.0))
        .flex_col()
        .child(
            text(format!("{code:02} / {total:02}  ·  {source}"))
                .font_family(mono_family())
                .text_size(px(type_size::CAPTION))
                .letter_spacing(px(1.0))
                .text_color(palette.faint),
        )
        .child(
            text(book.title.clone())
                .number_of_lines(1)
                .font_family(display_family())
                .text_size(px(25.0))
                .line_height(px(28.0))
                .font_weight(FontWeight::SEMIBOLD)
                .letter_spacing(px(-0.8))
                .text_color(palette.ink)
                .mt(px(9.0)),
        );
    if let Some(author) = author {
        copy = copy.child(
            text(author)
                .number_of_lines(1)
                .mt(px(7.0))
                .text_size(px(type_size::LABEL))
                .text_color(palette.muted),
        );
    }
    if let Some((series_name, label)) = series_badge {
        let filter_state = state.clone();
        copy = copy.child(view().mt(px(6.0)).flex_row().child(button::chip(
            label,
            true,
            move || filter_state.filter_by_series(&series_name),
        )));
    }
    copy = copy
        .child(
            text(meta)
                .number_of_lines(1)
                .mt(px(6.0))
                .text_size(px(type_size::CAPTION))
                .text_color(palette.faint),
        )
        .child(
            text(summary)
                .number_of_lines(3)
                .mt(px(space::MD))
                .text_size(px(type_size::LABEL))
                .line_height(px(17.0))
                .text_color(palette.muted),
        );
    if let Some(excerpt) = excerpt {
        copy = copy.child(
            view()
                .mt(px(10.0))
                .pl(px(10.0))
                .border_l_1()
                .border_color(palette.line_strong)
                .child(
                    text(format!("“{}”", excerpt.text))
                        .number_of_lines(1)
                        .font_family(display_family())
                        .text_size(px(type_size::LABEL))
                        .line_height(px(16.0))
                        .text_color(palette.muted),
                )
                .child(
                    text(excerpt.cite)
                        .mt(px(2.0))
                        .text_size(px(type_size::CAPTION))
                        .text_color(palette.faint),
                ),
        );
    }
    if let Some(series) = book.series.as_deref() {
        let volumes = state.volumes(series);
        let mut list = view()
            .w_full()
            .mt(px(space::SM))
            .flex_col()
            .gap(px(4.))
            .child(surface::hairline_h())
            .child(
                text(t!("library.volume_count", count = volumes.len()).to_string())
                    .text_color(palette.muted)
                    .text_size(px(type_size::CAPTION)),
            );
        for (volume, gap) in volumes {
            if let Some((a, b)) = gap {
                let range = if a == b {
                    a.to_string()
                } else {
                    format!("{a}–{b}")
                };
                list = list.child(
                    text(t!("library.gap", range = range).to_string())
                        .text_color(palette.quiet)
                        .text_size(px(type_size::CAPTION)),
                );
            }
            let selected = volume.id == book.id;
            let jump = state.clone();
            let progress = state.progress(&volume.id);
            let status = match progress {
                Some(p) if p.finished => "✓",
                Some(_) => "●",
                None => "○",
            };
            let index = volume
                .series_index
                .map_or_else(|| "—".to_string(), |n| format!("{n:02}"));
            let label = format!(
                "{status}  {index}   {}   ·  {}",
                volume.title,
                volume.format.label()
            );
            let row = view()
                .w_full()
                .px(px(space::SM))
                .py(px(5.))
                .rounded(px(radius::CONTROL))
                .bg(if selected { palette.well } else { palette.card })
                .child(
                    text(label.clone())
                        .number_of_lines(1)
                        .text_size(px(type_size::LABEL))
                        .text_color(if selected {
                            palette.accent
                        } else {
                            palette.ink
                        }),
                );
            list = list.child(button::content(
                label,
                selected,
                move || {
                    jump.dismiss_detail();
                    jump.open(volume.id.clone());
                },
                row,
            ));
        }
        copy = copy.child(list);
    }
    if !toc.is_empty() {
        let mut rows = view().flex_col().gap(px(1.0)).mt(px(3.0));
        for (title, number) in toc {
            rows = rows.child(
                view()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(space::MD))
                    .child(
                        text(title)
                            .number_of_lines(1)
                            .text_size(px(type_size::CAPTION))
                            .text_color(palette.muted),
                    )
                    .child(
                        text(format!("{number}"))
                            .font_family(mono_family())
                            .text_size(px(type_size::MICRO))
                            .text_color(palette.quiet),
                    ),
            );
        }
        copy = copy.child(
            view()
                .mt(px(10.0))
                .pt(px(7.0))
                .border_t_1()
                .border_color(palette.line)
                .child(
                    text(move || t!("library.contents"))
                        .role(AccessibilityRole::Header)
                        .accessibility_level(3)
                        .text_size(px(type_size::LABEL))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.faint)
                        .mb(px(3.0)),
                )
                .child(rows),
        );
    }

    copy
}

fn sheet_foot(state: AppState, book: Book, progress: Option<&ReadingProgress>) -> View {
    let palette = palette();
    if state.detail_confirm_remove() {
        let cancel = state.clone();
        let confirm = state;
        let remove_id = book.id;
        return view()
            .w_full()
            .h(px(66.0))
            .flex_none()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(space::MD))
            .px(px(22.0))
            .child(
                text(t!("library.remove_confirm", title = book.title))
                    .number_of_lines(1)
                    .text_size(px(type_size::BODY))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(palette.ink)
                    .flex_1(),
            )
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(space::SM))
                    .child(button::secondary(
                        t!("library.cancel").to_string(),
                        None,
                        move || cancel.cancel_remove_book(),
                    ))
                    .child(button::destructive_action(
                        t!("library.remove_action").to_string(),
                        move || confirm.remove_book(&remove_id),
                    )),
            );
    }
    if window().width.0 < 560. {
        let go = state.clone();
        let pct = state
            .resume_fraction(&book.id)
            .unwrap_or_else(|| progress_fraction(&book, progress));
        return view()
            .w_full()
            .flex_none()
            .flex_row()
            .items_center()
            .justify_between()
            .p(px(space::MD))
            .child(
                text(format!("{:.0}%", pct * 100.))
                    .text_color(palette.muted)
                    .font_family(mono_family()),
            )
            .child(button::primary_ref(
                if progress.is_some() {
                    t!("library.continue_reading")
                } else {
                    t!("library.start_reading")
                }
                .to_string(),
                None,
                state.detail_continue(),
                move || {
                    go.dismiss_detail();
                    go.open(book.id.clone());
                },
            ));
    }
    let shelf = state.clone();
    let continue_reading = state.clone();
    let id = book.id.clone();
    let fraction = state
        .resume_fraction(&book.id)
        .unwrap_or_else(|| progress_fraction(&book, progress));
    let percent = (fraction * 100.0).round() as i32;
    let chapter = chapter_line(&book, progress);
    view()
        .w_full()
        .h(px(66.0))
        .flex_none()
        .flex_row()
        .items_center()
        .gap(px(space::MD))
        .px(px(22.0))
        .pt(px(space::SM))
        .pb(px(10.0))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .child(
                    text(move || t!("library.progress"))
                        .text_size(px(type_size::CAPTION))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.faint),
                )
                .child(
                    view()
                        .mt(px(6.0))
                        .w_full()
                        .h(px(4.0))
                        .rounded_full()
                        .overflow_hidden()
                        .bg(palette.well)
                        .child(
                            view()
                                .w(percentage(fraction))
                                .h_full()
                                .rounded_full()
                                .bg(palette.accent),
                        ),
                )
                .child(
                    view()
                        .mt(px(5.0))
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(space::SM))
                        .child(
                            text(chapter)
                                .number_of_lines(1)
                                .text_size(px(type_size::CAPTION))
                                .text_color(palette.faint),
                        )
                        .child(
                            text(format!("{percent}%"))
                                .font_family(mono_family())
                                .text_size(px(type_size::CAPTION))
                                .text_color(palette.muted),
                        ),
                ),
        )
        .child(button::secondary_ref(
            t!("library.show_on_shelf").to_string(),
            state.detail_shelf(),
            move || {
                shelf.select_book(&id);
                shelf.set_view_mode(ViewMode::Shelf);
            },
        ))
        .child(button::primary_ref(
            t!("library.continue_reading").to_string(),
            None,
            state.detail_continue(),
            move || {
                continue_reading.dismiss_detail();
                continue_reading.open(book.id.clone());
            },
        ))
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
        ShelfFilter::Reading => t!("nav.reading"),
        ShelfFilter::Finished => t!("nav.finished"),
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

#[cfg(test)]
mod tests {
    use super::*;
    use kanso_core::BookSource;

    fn book(chapters: usize) -> Book {
        let mut book = Book::new(
            "a",
            "A",
            BookFormat::Epub,
            BookSource::Local {
                path: "/tmp/a.epub".into(),
            },
            0,
        );
        book.chapter_count = chapters;
        book
    }

    #[test]
    fn phones_move_navigation_below_the_library() {
        for w in [320., 375., 430.] {
            let layout = Layout::for_viewport(w, 780.);
            assert_eq!(layout.rail, 0.);
            assert!(catalog_cover_width(layout) + 24. + 160. <= layout.content);
        }
        assert!(Layout::for_viewport(760., 800.).rail > 0.);
    }

    #[test]
    fn the_catalogue_keeps_its_three_shapes() {
        let compact = Layout::for_viewport(760.0, 950.0);
        assert!(compact.compact);
        assert_eq!(compact.rail, RAIL_COMPACT);
        assert_eq!(compact.content, 668.0);

        let medium = Layout::for_viewport(1280.0, 800.0);
        assert!(!medium.compact);
        assert_eq!(medium.rail, RAIL);
        assert!(medium.show_note());
        assert_eq!(medium.content, 1000.0);

        let wide = Layout::for_viewport(1440.0, 960.0);
        assert_eq!(wide.rail, RAIL);
        assert_eq!(wide.content, 1136.0);
        assert!(wide.show_note());
    }

    #[test]
    fn the_smallest_window_still_has_a_compact_layout() {
        // `nsh.json` declares 760 × 560; the layout is checked at the
        // height too, not only at the comfortable 950-point mock.
        let min = Layout::for_viewport(760.0, 560.0);
        assert!(min.compact);
        assert_eq!(min.rail, RAIL_COMPACT);
        assert_eq!(min.content, 668.0);
        assert!(catalog_cover_width(min) < min.content);
    }

    #[test]
    fn covers_leave_room_for_a_short_window() {
        let tall = Layout::for_viewport(1440.0, 960.0);
        let short = Layout::for_viewport(1280.0, 800.0);
        assert!(catalog_cover_width(short) < catalog_cover_width(tall));
        assert!(catalog_cover_width(short) >= HERO_COVER_MIN);
        assert!(catalog_cover_width(tall) <= HERO_COVER_MAX);
    }

    #[test]
    fn a_books_place_counts_completed_chapters() {
        let book = book(10);
        let progress = ReadingProgress::text(4, 0, 0);
        assert!((progress_fraction(&book, Some(&progress)) - 0.4).abs() < f32::EPSILON);
        assert_eq!(progress_fraction(&book, None), 0.0);
    }

    #[test]
    fn the_sort_menu_offers_each_order_once() {
        assert_eq!(
            SORT_ORDER,
            [Sort::RecentlyOpened, Sort::Title, Sort::RecentlyAdded]
        );
    }
}
