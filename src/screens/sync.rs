//! Multi-device incremental sync modal: iCloud Drive / shared folder sync and
//! decentralized LAN pairing with automatic background sync.

use kanso_core::now_ms;
use kanso_sync::PairingTtl;
use nsh_core::element::input;
use nsh_core::prelude::*;

use crate::state::AppState;
use crate::ui::button;
use crate::ui::dialog;
use crate::ui::icon::Glyph;
use crate::ui::segmented;
use crate::ui::surface;
use crate::ui::tokens::{card_shadow, destructive, mono_family, palette, radius, space, type_size};

/// The top-level Multi-Device Sync modal over the library, when open.
pub fn sync_sheet(state: AppState) -> AnyElement {
    let _lang = state.language();
    if !state.sync_open() {
        return view().into_element();
    }
    let close = state.clone();
    let height = (window().height.0 - 96.0).clamp(400.0, 620.0);
    let device_name = state.sync_device_name();
    let device_id = state.sync_device_id();
    let icloud_state = state.clone();
    let lan_state = state.clone();
    let webdav_state = state.clone();
    let status_state = state.clone();

    let content = view()
        .h_full()
        .flex_col()
        .child(header(state))
        .child(surface::hairline_h())
        .child(
            scroll().flex_1().w_full().child(
                view()
                    .p(px(space::XL))
                    .flex_col()
                    .gap(px(space::LG))
                    .child(
                        text(
                            t!("sync.device_label", name = device_name, id = device_id).to_string(),
                        )
                        .font_family(mono_family())
                        .text_size(px(type_size::CAPTION))
                        .text_color(palette().faint),
                    )
                    .child(dynamic(move || {
                        let Some(msg) = status_state.sync_status() else {
                            return view().into_element();
                        };
                        let p = crate::ui::tokens::palette();
                        view()
                            .w_full()
                            .px(px(space::MD))
                            .py(px(space::SM))
                            .rounded(px(radius::CONTROL))
                            .bg(p.well)
                            .child(
                                text(msg)
                                    .text_size(px(type_size::LABEL))
                                    .text_color(p.accent),
                            )
                            .into_element()
                    }))
                    .child(
                        view()
                            .flex_col()
                            .rounded(px(radius::CARD))
                            .bg(palette().card)
                            .shadow(card_shadow())
                            .overflow_hidden()
                            .child(icloud_sync_card(icloud_state))
                            .child(surface::hairline_h())
                            .child(lan_sync_card(lan_state))
                            .child(surface::hairline_h())
                            .child(webdav_komga_card(webdav_state)),
                    ),
            ),
        );

    dialog::modal(
        t!("sync.section").to_string(),
        580.0,
        height,
        move || close.close_sync(),
        content,
    )
    .into_element()
}

fn header(state: AppState) -> View {
    let palette = palette();
    let close_ref = state.sync_close();
    let close = state;
    view()
        .flex_row()
        .items_center()
        .justify_between()
        .px(px(space::XL))
        .py(px(space::LG))
        .child(
            text(move || t!("sync.section"))
                .role(AccessibilityRole::Header)
                .accessibility_level(1)
                .text_size(px(type_size::TITLE))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(palette.ink),
        )
        .child(button::icon_button_ref(
            Glyph::Xmark,
            t!("settings.close").to_string(),
            close_ref,
            move || close.close_sync(),
        ))
}

fn icloud_sync_card(state: AppState) -> View {
    let palette = palette();
    let toggle_state = state.clone();
    let folder_state = state.clone();
    let pick_state = state.clone();
    let now_state = state;

    view()
        .flex_col()
        .gap(px(space::SM))
        .p(px(space::LG))
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(space::SM))
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            text(move || t!("sync.icloud_title"))
                                .text_size(px(type_size::BODY))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(palette.ink),
                        )
                        .child(
                            text(move || t!("sync.icloud_desc"))
                                .text_size(px(type_size::CAPTION))
                                .line_height(px(16.0))
                                .text_color(palette.muted),
                        ),
                )
                .child(dynamic(move || {
                    let on = toggle_state.sync_icloud_enabled();
                    let flip = toggle_state.clone();
                    let label = if on {
                        t!("sync.enabled")
                    } else {
                        t!("sync.disabled")
                    };
                    button::chip(label, on, move || flip.toggle_sync_icloud())
                })),
        )
        .child(dynamic(move || {
            let p = crate::ui::tokens::palette();
            let folder = folder_state.sync_folder_path();
            if folder.is_empty() {
                return view().into_element();
            }
            text(folder)
                .number_of_lines(1)
                .font_family(mono_family())
                .text_size(px(type_size::CAPTION))
                .text_color(p.faint)
                .into_element()
        }))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(space::SM))
                .child(button::secondary(
                    t!("sync.choose_folder").to_string(),
                    None,
                    move || pick_state.pick_sync_folder(),
                ))
                .child(button::ghost(t!("sync.sync_now").to_string(), move || {
                    now_state.sync_icloud_now()
                })),
        )
}

fn lan_sync_card(state: AppState) -> View {
    let palette = palette();
    let toggle_state = state.clone();
    let body_state = state;

    view()
        .flex_col()
        .gap(px(space::MD))
        .p(px(space::LG))
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(space::SM))
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            text(move || t!("sync.lan_title"))
                                .text_size(px(type_size::BODY))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(palette.ink),
                        )
                        .child(
                            text(move || t!("sync.lan_desc"))
                                .text_size(px(type_size::CAPTION))
                                .line_height(px(16.0))
                                .text_color(palette.muted),
                        ),
                )
                .child(dynamic(move || {
                    let on = toggle_state.sync_lan_enabled();
                    let flip = toggle_state.clone();
                    let label = if on {
                        t!("sync.enabled")
                    } else {
                        t!("sync.disabled")
                    };
                    button::chip(label, on, move || flip.toggle_sync_lan())
                })),
        )
        .child(dynamic(move || {
            if !body_state.sync_lan_enabled() {
                return view().into_element();
            }
            lan_active_controls(body_state.clone()).into_element()
        }))
}

fn lan_active_controls(state: AppState) -> View {
    let palette = palette();
    let addr_state = state.clone();
    let pin_state = state.clone();
    let rotate_state = state.clone();
    let ttl_state = state.clone();
    let disc_state = state.clone();
    let addr_val = state.clone();
    let addr_chg = state.clone();
    let pin_val = state.clone();
    let pin_chg = state.clone();
    let pin_sub = state.clone();
    let pair_btn = state.clone();
    let peers_state = state;

    view()
        .flex_col()
        .gap(px(space::MD))
        .child(
            view()
                .w_full()
                .p(px(space::MD))
                .rounded(px(radius::CONTROL))
                .bg(palette.well)
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(space::SM))
                .child(
                    view()
                        .flex_col()
                        .gap(px(3.0))
                        .child(
                            text(move || {
                                t!("sync.lan_addr", addr = addr_state.sync_lan_addr()).to_string()
                            })
                            .font_family(mono_family())
                            .text_size(px(type_size::CAPTION))
                            .text_color(palette.muted),
                        )
                        .child(
                            text(move || {
                                t!("sync.lan_pin", pin = pin_state.sync_lan_pin()).to_string()
                            })
                            .font_family(mono_family())
                            .text_size(px(type_size::SUBHEAD))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(palette.accent),
                        ),
                )
                .child(button::ghost(
                    t!("sync.rotate_pin").to_string(),
                    move || rotate_state.rotate_sync_pin(),
                )),
        )
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    text(move || t!("sync.ttl_label"))
                        .text_size(px(type_size::CAPTION))
                        .text_color(palette.muted),
                )
                .child(dynamic(move || {
                    let current = ttl_state.sync_lan_ttl();
                    let items: Vec<AnyElement> = PairingTtl::ALL
                        .into_iter()
                        .map(|choice| {
                            let pick = ttl_state.clone();
                            let label = match choice {
                                PairingTtl::Days7 => t!("sync.ttl_7d"),
                                PairingTtl::Days30 => t!("sync.ttl_30d"),
                                PairingTtl::Never => t!("sync.ttl_never"),
                            };
                            segmented::text_item(label, current == choice, move || {
                                pick.set_sync_lan_ttl(choice)
                            })
                            .into_element()
                        })
                        .collect();
                    segmented::group(items)
                })),
        )
        .child(dynamic(move || {
            let found = disc_state.sync_lan_discovered();
            if found.is_empty() {
                return view().into_element();
            }
            let p = crate::ui::tokens::palette();
            let mut list = view().flex_col().gap(px(space::XS)).child(
                text(move || t!("sync.discovered_title"))
                    .text_size(px(type_size::CAPTION))
                    .text_color(p.muted),
            );
            for peer in found {
                let pick = disc_state.clone();
                let addr = peer.addr.clone();
                list = list.child(button::chip(
                    format!("{} ({})", peer.device_name, peer.addr),
                    false,
                    move || pick.pick_discovered_peer(&addr),
                ));
            }
            list.into_element()
        }))
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .gap(px(space::SM))
                .child(
                    input()
                        .value(move || addr_val.sync_pair_addr())
                        .placeholder(t!("sync.pair_addr_placeholder"))
                        .text_size(px(type_size::LABEL))
                        .text_color(palette.ink)
                        .flex_1()
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(radius::CONTROL))
                        .bg(palette.well)
                        .on_change(move |v: &str| addr_chg.set_sync_pair_addr(v)),
                )
                .child(
                    input()
                        .value(move || pin_val.sync_pair_pin())
                        .placeholder(t!("sync.pair_pin_placeholder"))
                        .text_size(px(type_size::LABEL))
                        .text_color(palette.ink)
                        .w(px(104.0))
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(radius::CONTROL))
                        .bg(palette.well)
                        .on_change(move |v: &str| pin_chg.set_sync_pair_pin(v))
                        .on_submit(move |_: &str| pin_sub.submit_lan_pair()),
                )
                .child(button::primary(
                    t!("sync.pair_btn").to_string(),
                    None,
                    move || pair_btn.submit_lan_pair(),
                )),
        )
        .child(dynamic(move || {
            let peers = peers_state.sync_lan_peers();
            if peers.is_empty() {
                return view().into_element();
            }
            let p = crate::ui::tokens::palette();
            let now = now_ms();
            let mut list = view().flex_col().gap(px(space::XS)).child(
                text(move || t!("sync.peers_title"))
                    .text_size(px(type_size::CAPTION))
                    .text_color(p.muted),
            );
            for peer in peers {
                let active = peer.is_active(now);
                let status = if peer.revoked {
                    t!("sync.peer_revoked")
                } else if !active {
                    t!("sync.peer_expired")
                } else {
                    t!("sync.peer_active")
                };
                let sync_id = peer.device_id.clone();
                let sync_btn = peers_state.clone();
                let pull_id = peer.device_id.clone();
                let pull_btn = peers_state.clone();
                let unpair_id = peer.device_id.clone();
                let unpair_btn = peers_state.clone();
                let forget_id = peer.device_id.clone();
                let forget_btn = peers_state.clone();

                let mut actions = view().flex_row().items_center().gap(px(space::XS));
                if active {
                    actions = actions
                        .child(button::ghost(t!("sync.sync_now").to_string(), move || {
                            sync_btn.sync_lan_peer_now(sync_id.clone())
                        }))
                        .child(button::ghost(
                            t!("sync.pull_books").to_string(),
                            move || pull_btn.pull_lan_peer_books(pull_id.clone()),
                        ))
                        .child(button::ghost(t!("sync.unpair").to_string(), move || {
                            unpair_btn.unpair_lan_peer(&unpair_id)
                        }));
                } else {
                    actions = actions
                        .child(button::ghost(t!("sync.forget").to_string(), move || {
                            forget_btn.forget_lan_peer(&forget_id)
                        }));
                }

                list = list.child(
                    view()
                        .w_full()
                        .px(px(space::MD))
                        .py(px(space::SM))
                        .rounded(px(radius::CONTROL))
                        .bg(p.well)
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(space::SM))
                        .child(
                            view()
                                .flex_col()
                                .gap(px(1.0))
                                .child(
                                    text(peer.device_name.clone())
                                        .text_size(px(type_size::BODY))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(p.ink),
                                )
                                .child(
                                    text(status)
                                        .text_size(px(type_size::CAPTION))
                                        .text_color(if active { p.accent } else { destructive() }),
                                ),
                        )
                        .child(actions),
                );
            }
            list.into_element()
        }))
}

fn webdav_komga_card(state: AppState) -> View {
    let palette = palette();
    let dav_url_v = state.clone();
    let dav_url_c = state.clone();
    let dav_user_v = state.clone();
    let dav_user_c = state.clone();
    let dav_pass_v = state.clone();
    let dav_pass_c = state.clone();
    let dav_sync = state.clone();
    let komga_url_v = state.clone();
    let komga_url_c = state.clone();
    let komga_key_v = state.clone();
    let komga_key_c = state;

    view()
        .flex_col()
        .gap(px(space::SM))
        .p(px(space::LG))
        .child(
            view()
                .flex_col()
                .gap(px(2.0))
                .child(
                    text(move || t!("sync.webdav_title"))
                        .text_size(px(type_size::BODY))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette.ink),
                )
                .child(
                    text(move || t!("sync.webdav_desc"))
                        .text_size(px(type_size::CAPTION))
                        .line_height(px(16.0))
                        .text_color(palette.muted),
                ),
        )
        .child(
            input()
                .w_full()
                .value(move || dav_url_v.sync_webdav_url())
                .placeholder(t!("sync.webdav_url_placeholder"))
                .text_size(px(type_size::LABEL))
                .text_color(palette.ink)
                .px(px(10.0))
                .py(px(6.0))
                .rounded(px(radius::CONTROL))
                .bg(palette.well)
                .on_change(move |v: &str| dav_url_c.set_sync_webdav_url(v)),
        )
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .gap(px(space::SM))
                .child(
                    input()
                        .flex_1()
                        .value(move || dav_user_v.sync_webdav_user())
                        .placeholder(t!("sources.username"))
                        .text_size(px(type_size::LABEL))
                        .text_color(palette.ink)
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(radius::CONTROL))
                        .bg(palette.well)
                        .on_change(move |v: &str| dav_user_c.set_sync_webdav_user(v)),
                )
                .child(
                    input()
                        .flex_1()
                        .value(move || dav_pass_v.sync_webdav_pass())
                        .placeholder(t!("sources.password"))
                        .text_size(px(type_size::LABEL))
                        .text_color(palette.ink)
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(radius::CONTROL))
                        .bg(palette.well)
                        .on_change(move |v: &str| dav_pass_c.set_sync_webdav_pass(v)),
                )
                .child(button::secondary(
                    t!("sync.sync_now").to_string(),
                    None,
                    move || dav_sync.sync_webdav_now(),
                )),
        )
        .child(surface::hairline_h())
        .child(
            view()
                .flex_col()
                .gap(px(2.0))
                .child(
                    text(move || t!("sync.komga_title"))
                        .text_size(px(type_size::BODY))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette.ink),
                )
                .child(
                    text(move || t!("sync.komga_desc"))
                        .text_size(px(type_size::CAPTION))
                        .line_height(px(16.0))
                        .text_color(palette.muted),
                ),
        )
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .gap(px(space::SM))
                .child(
                    input()
                        .flex_1()
                        .value(move || komga_url_v.sync_komga_url())
                        .placeholder(t!("sync.komga_url_placeholder"))
                        .text_size(px(type_size::LABEL))
                        .text_color(palette.ink)
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(radius::CONTROL))
                        .bg(palette.well)
                        .on_change(move |v: &str| komga_url_c.set_sync_komga_url(v)),
                )
                .child(
                    input()
                        .flex_1()
                        .value(move || komga_key_v.sync_komga_key())
                        .placeholder(t!("sync.komga_key_placeholder"))
                        .text_size(px(type_size::LABEL))
                        .text_color(palette.ink)
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(radius::CONTROL))
                        .bg(palette.well)
                        .on_change(move |v: &str| komga_key_c.set_sync_komga_key(v)),
                ),
        )
}
