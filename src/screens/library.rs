//! The library: a paper catalogue, and a physical shelf for the same books.
//!
//! The catalogue is the default view. A large cover, the reader's note and a
//! flat cover index; the shelf is a second, packed bank of physical volumes
//! that can be switched with the same selected book.

use nsh_core::element::input;
use nsh_core::prelude::*;
use sukima_core::{Book, BookFormat, BookSource, ReadingProgress, Sort};

use crate::preferences::ViewMode;
use crate::state::{AppState, ShelfFilter};
use crate::theme::cover_tint;
use crate::ui::button;
use crate::ui::dialog;
use crate::ui::icon::{Glyph, icon};
use crate::ui::menu as ui_menu;
use crate::ui::segmented;
use crate::ui::titlebar;
use crate::ui::tokens::{
    clear, cover_shadow, display_family, mono_family, palette, radius, space, toast_shadow,
    type_size,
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

/// The archive bank is a physical object, not a full-width banner: past
/// this width the extra space belongs to the reader's note, not to more
/// duplicated spines. The reference shelf caps at 520 on mobile; a desktop
/// stage can hold a longer table without losing the packed-bank reading.
const ARCHIVE_MAX_WIDTH: f32 = 600.0;
/// The compact stage is shorter, so its volumes are smaller. Cap the bank
/// earlier there; otherwise the same stage width turns the packed bank into
/// a picket fence.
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
        let rail = if compact {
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

    fn collection_height(&self) -> f32 {
        if self.compact { 30.0 } else { 38.0 }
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
    let wenku8 = state.clone();
    let detail = state.clone();
    let toast = state;
    view()
        .flex_1()
        .w_full()
        .h_full()
        .flex_row()
        .relative()
        .child(sidebar(rail, layout))
        .child(main_area(main, layout))
        .child(dynamic(move || {
            crate::screens::settings::settings_sheet(settings.clone())
        }))
        .child(dynamic(move || wenku8_dialog(wenku8.clone())))
        .child(dynamic(move || detail_sheet(detail.clone())))
        .child(dynamic(move || notice_toast(toast.clone())))
}

// ---------------------------------------------------------------------------
// rail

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
    for filter in [ShelfFilter::Local, ShelfFilter::Wenku8] {
        sources = sources.child(nav_item(state.clone(), filter, layout));
    }

    let mut rail = view()
        .w(px(width))
        .h_full()
        .flex_none()
        .flex_col()
        .bg(palette.sidebar)
        .border_r_1()
        .border_color(palette.line)
        .px(px(if compact { 7.0 } else { 16.0 }))
        .pt(px(titlebar::inset() + if compact { 12.0 } else { 24.0 }))
        .pb(px(if compact { 10.0 } else { 18.0 }));

    if compact {
        rail = rail
            .items_center()
            .child(brand_mark(25.0))
            .child(view().h(px(12.0)))
            .child(nav)
            .child(view().h(px(1.0)).w(px(28.0)).my(px(7.0)).bg(palette.line))
            .child(sources)
            .child(view().flex_1())
            .child(view().w(px(28.0)).h(px(1.0)).mb(px(7.0)).bg(palette.line))
            .child(settings_row(state, layout));
        return rail;
    }

    rail = rail
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .px(px(space::XS))
                .pb(px(26.0))
                .child(brand_mark(31.0))
                .child(
                    view()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            text("Sukima")
                                .font_family(display_family())
                                .text_size(px(type_size::TITLE))
                                .font_weight(FontWeight::SEMIBOLD)
                                .letter_spacing(px(-0.4))
                                .text_color(palette.ink),
                        )
                        .child(
                            text("READING ARCHIVE")
                                .font_family(mono_family())
                                .text_size(px(type_size::MICRO))
                                .letter_spacing(px(1.4))
                                .text_color(palette.faint),
                        ),
                ),
        )
        .child(nav_label(t!("nav.library"), layout.tight()))
        .child(nav)
        .child(
            view()
                .pt(px(22.0))
                .child(nav_label(t!("nav.sources"), layout.tight())),
        )
        .child(sources)
        .child(view().flex_1())
        .child(view().h(px(1.0)).mx(px(space::XS)).bg(palette.line))
        .child(view().mt(px(space::MD)).child(settings_row(state, layout)))
        .child(
            text(move || t!("settings.version", version = env!("CARGO_PKG_VERSION")))
                .px(px(space::XS))
                .pt(px(10.0))
                .font_family(mono_family())
                .text_size(px(type_size::MICRO))
                .letter_spacing(px(0.8))
                .text_color(palette.quiet),
        );
    rail
}

fn nav_label(label: String, _tight: bool) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .gap(px(space::SM))
        .px(px(space::XS))
        .pb(px(7.0))
        .child(
            text(label)
                .role(AccessibilityRole::Header)
                .accessibility_level(3)
                .text_size(px(type_size::LABEL))
                .font_weight(FontWeight::MEDIUM)
                .text_color(palette().faint),
        )
        .child(view().h(px(1.0)).flex_1().bg(palette().line))
}

fn brand_mark(size: f32) -> View {
    let palette = palette();
    view()
        .w(px(size))
        .h(px(size))
        .flex_none()
        .items_center()
        .justify_center()
        .bg(palette.ink)
        .child(
            text("S")
                .font_family(display_family())
                .text_size(px(size * 0.66))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(palette.paper),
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
        ShelfFilter::Wenku8 => Glyph::Globe,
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
    let bar = state.clone();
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
        .child(collection_bar(bar, layout))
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
    let books = state.visible_books().len();
    let subtitle = state.clone();
    let search = state.clone();
    let search_icon = state.clone();
    let wenku8 = state.clone();
    let import = state.clone();
    let more = state.clone();
    let kicker = format!("SUKIMA / LIBRARY / {books:02}");

    view()
        .w_full()
        .pb(px(if compact { 5.0 } else { 14.0 }))
        .flex_none()
        .flex_row()
        .items_start()
        .justify_between()
        .gap(px(space::MD))
        .px(px(layout.margin))
        .pt(px(titlebar::inset()
            + if compact {
                8.0
            } else if layout.wide() {
                24.0
            } else {
                20.0
            }))
        .child(
            view()
                .flex_col()
                .min_w(px(0.0))
                .child(if compact {
                    view().into_element()
                } else {
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .child(view().w(px(5.0)).h(px(5.0)).bg(palette.accent).flex_none())
                        .child(
                            text(kicker)
                                .font_family(mono_family())
                                .text_size(px(type_size::CAPTION))
                                .letter_spacing(px(1.3))
                                .text_color(palette.faint),
                        )
                        .into_element()
                })
                .child(
                    text(move || t!("library.title"))
                        .role(AccessibilityRole::Header)
                        .accessibility_level(1)
                        .number_of_lines(1)
                        .font_family(display_family())
                        .text_size(px(if compact {
                            type_size::HEADLINE
                        } else {
                            type_size::DISPLAY
                        }))
                        .line_height(px(if compact { 23.0 } else { 38.0 }))
                        .font_weight(FontWeight::SEMIBOLD)
                        .letter_spacing(px(-0.9))
                        .text_color(palette.ink)
                        .mt(px(if compact { 0.0 } else { 7.0 })),
                )
                .child(if compact {
                    view().into_element()
                } else {
                    let books = subtitle.visible_books().len();
                    text(format!(
                        "{}  ·  {}",
                        books_count(books),
                        sort_subtitle(subtitle.sort())
                    ))
                    .text_size(px(type_size::LABEL))
                    .text_color(palette.faint)
                    .mt(px(3.0))
                    .into_element()
                }),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(if compact { 5.0 } else { 8.0 }))
                .pt(px(if compact { 0.0 } else { 2.0 }))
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
                .child(if compact {
                    button::icon_button(Glyph::Globe, t!("library.wenku8").to_string(), move || {
                        wenku8.add_wenku8()
                    })
                    .into_element()
                } else {
                    button::secondary(
                        t!("library.wenku8").to_string(),
                        Some(Glyph::Globe),
                        move || wenku8.add_wenku8(),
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
                })
                .child(if compact {
                    view().into_element()
                } else {
                    button::icon_button(Glyph::More, t!("nav.settings").to_string(), move || {
                        more.open_settings()
                    })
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
    view()
        .h(px(31.0))
        .w(px(if layout.wide() { 218.0 } else { 200.0 }))
        .flex_row()
        .items_center()
        .gap(px(7.0))
        .border_b_1()
        .border_color(palette.line_strong)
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
        .child(
            text("⌘F")
                .font_family(mono_family())
                .text_size(px(type_size::CAPTION))
                .text_color(palette.quiet),
        )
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
    view()
        .absolute()
        .left(px(12.0))
        .right(px(12.0))
        .top(px(8.0))
        .h(px(36.0))
        .z_index(80)
        .flex_row()
        .items_center()
        .gap(px(7.0))
        .px(px(10.0))
        .bg(palette.card)
        .border_1()
        .border_color(palette.line_strong)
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
        ))
}

fn collection_bar(state: AppState, layout: Layout) -> View {
    let palette = palette();
    let name = state.clone();
    let count = state.clone();
    let sorts = state.clone();
    let switch = state.clone();
    let compact = layout.compact;
    view()
        .w_full()
        .h(px(layout.collection_height()))
        .flex_none()
        .px(px(layout.margin))
        .border_t_1()
        .border_b_1()
        .border_color(palette.line)
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .child(
            text(move || filter_name(name.filter()))
                .font_weight(FontWeight::MEDIUM)
                .text_size(px(if compact {
                    type_size::LABEL
                } else {
                    type_size::BODY
                }))
                .text_color(palette.ink),
        )
        .child(
            text(move || format!("{:02}", count.visible_books().len()))
                .font_family(mono_family())
                .text_size(px(type_size::CAPTION))
                .text_color(palette.faint),
        )
        .child(view().flex_1())
        .child(sort_control(sorts, layout))
        .child(dynamic(move || view_switch(switch.clone(), layout)))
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
    if layout.compact {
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
        .relative()
        .w(px(width))
        .h(px(height))
        .flex_none()
        .child(
            view()
                .absolute()
                .left(px(5.0))
                .top(px(5.0))
                .w(px(width))
                .h(px(height))
                .bg(palette.shelf_edge)
                .border_1()
                .border_color(palette.line),
        )
        .child(
            view()
                .w(px(width))
                .h(px(height))
                .overflow_hidden()
                .bg(palette.card)
                .border_1()
                .border_color(palette.line_strong)
                .child(book_face(book, cover_tint(&title), width)),
        );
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
    let fraction = progress_fraction(&book, progress.as_ref());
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
                .child(view().w(px(5.0)).h(px(5.0)).bg(palette.accent).flex_none())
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
                        .mt(px(9.0))
                        .w_full()
                        .h(px(2.0))
                        .bg(palette.line_strong)
                        .child(view().w(percentage(fraction)).h_full().bg(palette.accent)),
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
                .child(view().w(px(5.0)).h(px(5.0)).bg(palette.accent).flex_none())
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
        .child(
            view()
                .h(px(1.0))
                .w_full()
                .bg(palette.line)
                .my(px(space::XL)),
        )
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
        16.0
    } else if layout.content >= 1000.0 {
        24.0
    } else {
        16.0
    };
    let (columns, cover_ratio) = if layout.compact {
        (3.0, 0.50)
    } else {
        (5.0, if layout.height >= 900.0 { 0.68 } else { 0.59 })
    };
    let card_width = ((layout.content - gap * (columns - 1.0)) / columns).max(60.0);
    let cover_width = (card_width * cover_ratio).clamp(INDEX_COVER_MIN, INDEX_COVER_MAX);
    let mut row = view().w_full().flex_row();
    if layout.compact {
        row = row.flex_wrap().gap(px(gap));
    } else {
        row = row.gap(px(gap));
    }
    for (index, book) in books
        .iter()
        .take(if layout.compact { 6 } else { 5 })
        .enumerate()
    {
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
    if !layout.compact && books.len() < 5 {
        row = row.child(view().flex_1());
    }
    view()
        .w_full()
        .mt(px(if layout.compact || layout.height < 900.0 {
            16.0
        } else {
            22.0
        }))
        .pt(px(14.0))
        .border_t_1()
        .border_color(palette.line)
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(7.0))
                        .child(view().w(px(5.0)).h(px(5.0)).bg(palette.accent).flex_none())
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
        .pt(px(11.0))
        .border_t_1()
        .border_color(if picked { palette.ink } else { clear() })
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
                        .letter_spacing(px(0.7))
                        .text_color(palette.faint),
                )
                .child(if picked {
                    view()
                        .w(px(4.0))
                        .h(px(4.0))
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
                .overflow_hidden()
                .border_1()
                .border_color(if picked { palette.ink } else { palette.line })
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
    button::content(label, picked, move || pick.select(index), card)
}

fn book_code(index: usize) -> String {
    format!("WK-{:05}", index + 1)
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
    let stage_height = if layout.compact { 330.0 } else { 460.0 };
    // The reference shelf is a 520-point object, not a full-width banner.
    // On a window that can hold both, the note sits beside it, as in the
    // reference's wide archive; on a compact window the note stacks.
    let split = !layout.compact && layout.content >= 760.0;
    let shelf_width = if split {
        (layout.content * 0.60).clamp(460.0, 560.0)
    } else {
        layout.content.min(ARCHIVE_MAX_WIDTH)
    };
    let detail_width = (layout.content - shelf_width - 36.0).max(240.0);
    let detail_layout = Layout {
        width: detail_width,
        height: layout.height,
        compact: true,
        rail: 0.0,
        margin: 0.0,
        content: detail_width,
    };
    let mut body = view()
        .w_full()
        .flex_col()
        .px(px(layout.margin))
        .pt(px(if layout.compact { 12.0 } else { 22.0 }))
        .pb(px(34.0));
    if split {
        body = body.child(
            view()
                .w_full()
                .flex_row()
                .items_start()
                .gap(px(36.0))
                .child(archive_stage(
                    state.clone(),
                    &books,
                    selected,
                    shelf_index,
                    shelf_width,
                    stage_height,
                ))
                .child(view().w(px(detail_width)).flex_none().child(dynamic({
                    let state = state.clone();
                    move || archive_detail_live(state.clone(), detail_layout, shelf_index)
                }))),
        );
    } else {
        body = body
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
    }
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
    let stage_ref = element_ref();
    view()
        .element_ref(&stage_ref)
        .w(px(width))
        .h(px(height))
        .flex_none()
        .relative()
        .border_b_1()
        .border_color(palette.line)
        .child(
            view()
                .absolute()
                .inset_0()
                .bg_linear_to_b()
                .gradient_from(palette.paper)
                .gradient_to(palette.shelf_mid),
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
                        .child(view().w(px(5.0)).h(px(5.0)).bg(palette.accent).flex_none())
                        .child(
                            text(format!("{} / {:02}", t!("library.archive_shelf"), count))
                                .role(AccessibilityRole::Header)
                                .accessibility_level(2)
                                .text_size(px(type_size::LABEL))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(palette.faint),
                        ),
                )
                .child(
                    text(move || {
                        format!(
                            "{}  ·  {:02} / {:02}",
                            t!("library.recently_read"),
                            active.get() + 1,
                            count
                        )
                    })
                    .text_size(px(type_size::CAPTION))
                    .text_color(palette.faint),
                ),
        )
        .child(
            view()
                .absolute()
                .inset_0()
                .items_center()
                .justify_center()
                .child(
                    view()
                        .w(px(shelf_width))
                        .h(px(height))
                        .relative()
                        .child(archive_bank(
                            state,
                            books,
                            selected,
                            active,
                            stage_ref,
                            shelf_width,
                            height,
                        )),
                ),
        )
        .child(
            view()
                .absolute()
                .left(px(0.0))
                .right(px(0.0))
                .bottom(px(4.0))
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
    let fraction = progress_fraction(&book, progress.as_ref());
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
                .child(view().w(px(5.0)).h(px(5.0)).bg(palette.accent).flex_none())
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
    id: sukima_core::BookId,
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
                .mt(px(9.0))
                .w_full()
                .h(px(2.0))
                .bg(palette.line_strong)
                .child(
                    view()
                        .w(percentage(percent as f32 / 100.0))
                        .h_full()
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
            ShelfFilter::Wenku8 => (
                t!("library.empty_wenku8_title"),
                t!("library.empty_wenku8_body"),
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
    let wenku8 = state.clone();
    let mut actions = view().flex_row().items_center().gap(px(space::SM));
    if whole_library {
        actions = actions
            .child(button::secondary(
                t!("library.empty_wenku8").to_string(),
                None,
                move || wenku8.add_wenku8(),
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
                .child(view().w(px(5.0)).h(px(5.0)).bg(palette.accent))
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
                .child(actions.mt(px(18.0))),
        )
}

// ---------------------------------------------------------------------------
// detail sheet

fn detail_sheet(state: AppState) -> AnyElement {
    if !state.detail_open() {
        return view().into_element();
    }
    let Some((book, progress)) = state.selected_book() else {
        return view().into_element();
    };
    let close = state.clone();
    let flight = state.clone();
    let content = view()
        .h_full()
        .flex_col()
        .child(sheet_head(state.clone(), book.clone()))
        .child(sheet_body(
            state.clone(),
            book.clone(),
            detail_position(&state),
            state.detail_cover(),
        ))
        .child(sheet_foot(state, book, progress.as_ref()));
    dialog::modal_with_overlay(
        t!("library.sheet_title").to_string(),
        660.0,
        448.0,
        move || close.close_detail(),
        content,
        crate::widgets::hero::flight(flight),
    )
    .into_element()
}

fn detail_position(state: &AppState) -> (usize, usize, String) {
    let books = state.visible_books();
    let index = state.selected_index();
    let source = books
        .get(index)
        .map(|book| {
            if is_web(book) {
                t!("library.wenku8")
            } else {
                format_label(book).to_owned()
            }
        })
        .unwrap_or_default();
    (index + 1, books.len(), source)
}

fn sheet_head(state: AppState, _book: Book) -> View {
    let palette = palette();
    let close = state.clone();
    view()
        .w_full()
        .h(px(48.0))
        .flex_none()
        .flex_row()
        .items_center()
        .justify_between()
        .px(px(22.0))
        .pr(px(18.0))
        .border_b_1()
        .border_color(palette.line)
        .child(
            view()
                .flex_col()
                .gap(px(2.0))
                .child(
                    text("SUKIMA / LIBRARY")
                        .font_family(mono_family())
                        .text_size(px(type_size::MICRO))
                        .letter_spacing(px(1.5))
                        .text_color(palette.quiet),
                )
                .child(
                    text(move || t!("library.sheet_title"))
                        .role(AccessibilityRole::Header)
                        .accessibility_level(1)
                        .text_size(px(type_size::BODY))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette.ink),
                ),
        )
        .child(button::icon_button_ref(
            Glyph::Xmark,
            t!("library.close").to_string(),
            state.detail_close(),
            move || {
                close.close_detail();
            },
        ))
}

fn sheet_body(
    state: AppState,
    book: Book,
    (code, total, source): (usize, usize, String),
    cover_ref: ElementRef,
) -> View {
    let palette = palette();
    let flying = state.hero().is_some();
    let meta = meta_line(&book);
    let summary = summary_line(&book);
    let author = author_line(&book);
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
                .rounded(px(radius::SM))
                .overflow_hidden()
                .shadow(cover_shadow())
                .element_ref(&cover_ref)
                .opacity(if flying { 0.0 } else { 1.0 })
                .child(book_face(
                    book.clone(),
                    cover_tint(&book.title),
                    DETAIL_COVER,
                )),
        )
        .child(copy)
}

fn sheet_foot(state: AppState, book: Book, progress: Option<&ReadingProgress>) -> View {
    let palette = palette();
    let shelf = state.clone();
    let continue_reading = state.clone();
    let id = book.id.clone();
    let fraction = progress_fraction(&book, progress);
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
        .border_t_1()
        .border_color(palette.line)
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
                        .h(px(2.0))
                        .rounded(px(radius::SM))
                        .bg(palette.line_strong)
                        .child(
                            view()
                                .w(percentage(fraction))
                                .h_full()
                                .rounded(px(radius::SM))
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
// dialogs and notices

/// The form that asks for a Wenku8 book, over the shelf.
fn wenku8_dialog(state: AppState) -> AnyElement {
    if !state.wenku8_open() {
        return view().into_element();
    }
    let palette = palette();

    let value = state.clone();
    let change = state.clone();
    let escape = state.clone();
    let enter = state.clone();
    let cancel = state.clone();
    let add = state.clone();
    let error = state.wenku8_error();
    let field = input()
        .value(move || value.wenku8_input())
        .placeholder("https://www.wenku8.net/book/1.htm")
        .auto_focus(true)
        .text_size(px(type_size::BODY))
        .text_color(palette.ink)
        .w_full()
        .px(px(11.0))
        .py(px(space::SM))
        .rounded(px(radius::CONTROL))
        .bg(palette.well)
        .border_1()
        .border_color(palette.line)
        .on_change(move |text: &str| change.edit_wenku8_address(text))
        .on_key_press(move |key: &str| match key {
            "Escape" => escape.close_wenku8(),
            "Enter" | "Return" => enter.submit_wenku8(),
            _ => {}
        });

    let close = state.clone();
    let card = view()
        .p(px(space::XL))
        .flex_col()
        .gap(px(space::SM))
        .child(
            text(move || t!("wenku.title"))
                .font_family(display_family())
                .text_size(px(19.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(palette.ink),
        )
        .child(
            text(move || t!("wenku.body"))
                .text_size(px(type_size::BODY))
                .text_color(palette.muted),
        )
        .child(field)
        .child(if let Some(error) = error {
            text(error)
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
                .pt(px(6.0))
                .child(button::secondary(
                    t!("wenku.cancel").to_string(),
                    None,
                    move || cancel.close_wenku8(),
                ))
                .child(button::primary(
                    t!("wenku.add").to_string(),
                    None,
                    move || add.submit_wenku8(),
                )),
        );

    dialog::modal(
        t!("wenku.title").to_string(),
        430.0,
        300.0,
        move || close.close_wenku8(),
        card,
    )
    .into_element()
}

/// A message for the reader, in a small card at the foot of the page.
fn notice_toast(state: AppState) -> View {
    let Some(notice) = state.notice() else {
        return view();
    };
    let palette = palette();
    let dismiss = state;
    view()
        .absolute()
        .bottom(px(18.0))
        .right(px(22.0))
        .z_index(100)
        .max_w(px(420.0))
        .on_press(move || dismiss.dismiss_notice())
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(9.0))
                .px(px(13.0))
                .py(px(10.0))
                .rounded(px(radius::CARD))
                .bg(palette.paper)
                .border_1()
                .border_color(palette.line)
                .shadow(toast_shadow())
                .child(
                    view()
                        .w(px(6.0))
                        .h(px(6.0))
                        .rounded(px(radius::SM))
                        .bg(palette.accent),
                )
                .child(
                    text(notice)
                        .number_of_lines(3)
                        .text_size(px(type_size::LABEL))
                        .text_color(palette.ink),
                ),
        )
}

// ---------------------------------------------------------------------------
// words

fn filter_name(filter: ShelfFilter) -> String {
    match filter {
        ShelfFilter::All => t!("nav.all"),
        ShelfFilter::Reading => t!("nav.reading"),
        ShelfFilter::Finished => t!("nav.finished"),
        ShelfFilter::Local => t!("nav.local"),
        ShelfFilter::Wenku8 => t!("nav.wenku8"),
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
        BookFormat::Web => "WEB",
    }
}

fn is_web(book: &Book) -> bool {
    matches!(book.source, BookSource::Wenku8 { .. })
}

fn author_line(book: &Book) -> Option<String> {
    book.author
        .as_deref()
        .map(|author| t!("library.by", author = author))
}

fn meta_line(book: &Book) -> String {
    if book.chapter_count == 0 {
        if is_web(book) {
            t!("library.wenku8")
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
    let now = sukima_core::now_ms();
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
    ((progress.chapter + 1) as f32 / book.chapter_count as f32).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn a_books_place_is_the_last_chapter_started() {
        let book = book(10);
        let progress = ReadingProgress::text(4, 0, 0);
        assert!((progress_fraction(&book, Some(&progress)) - 0.5).abs() < f32::EPSILON);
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
