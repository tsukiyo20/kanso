//! Apple HIG / Liquid Glass cross-platform surface primitives.
//!
//! Four semantic layers — `chrome`, `overlay`, `modal` and `glass` — keep
//! backdrop materials, blur fallbacks, top specular hairlines and elevations
//! consistent across macOS, Windows and Linux without leaking platform flags
//! into screens.

use nsh_core::prelude::*;
use nsh_core::{
    BackdropMaterial, GlassEffect, MacOsBackdrop, MacOsBackdropBlending, MacOsBackdropMaterial,
    MacOsBackdropState, WindowsBackdrop, WindowsBackdropMaterial,
};

use crate::ui::tokens::{
    chrome_surface, dialog_shadow, glass_border, glass_shadow, glass_sheen, glass_surface,
    modal_surface, overlay_surface, popover_shadow, radius, separator,
};

/// A Retina `0.5 px` horizontal separator using Apple's translucent `separator`.
pub fn hairline_h() -> View {
    view().w_full().h(px(0.5)).flex_none().bg(separator())
}

/// A Retina `0.5 px` vertical separator using Apple's translucent `separator`.
pub fn hairline_v() -> View {
    view().h_full().w(px(0.5)).flex_none().bg(separator())
}

/// Top 1 px specular rim highlight placed inside floating glass/vibrancy panels.
pub fn top_sheen() -> View {
    view()
        .absolute()
        .left(px(0.0))
        .right(px(0.0))
        .top(px(0.0))
        .h(px(1.0))
        .pointer_events(PointerEvents::None)
        .bg(glass_sheen())
}

/// Sidebar / navigation rail chrome: native macOS `Sidebar` vibrancy, Windows
/// blur backdrop, and a translucent tint that stays legible everywhere.
pub fn chrome(surface: View) -> View {
    let mut macos = MacOsBackdrop::default();
    macos.material = MacOsBackdropMaterial::Sidebar;
    macos.blending = MacOsBackdropBlending::BehindWindow;
    macos.state = MacOsBackdropState::FollowsWindowActiveState;
    let mut windows = WindowsBackdrop::default();
    windows.material = WindowsBackdropMaterial::Blur;
    surface
        .bg(chrome_surface())
        .backdrop_material(BackdropMaterial::Thin)
        .macos_backdrop(Some(macos))
        .windows_backdrop(Some(windows))
}

/// Reading-safe overlay panel (popovers, reader contents drawer, floating top
/// bar): regular vibrancy without refraction so text stays razor sharp.
pub fn overlay(surface: View, corner: f32) -> View {
    surface
        .relative()
        .rounded(px(corner))
        .overflow_hidden()
        .bg(overlay_surface())
        .backdrop_material(BackdropMaterial::Regular)
        .backdrop_blur(px(20.0))
        .backdrop_saturate(1.6)
        .shadow(popover_shadow())
        .child(top_sheen())
}

/// Modal dialog or sheet (`16 px` continuous corners, thick vibrancy, `xl`
/// shadow and specular rim).
pub fn modal(surface: View) -> View {
    surface
        .relative()
        .rounded(px(radius::DIALOG))
        .overflow_hidden()
        .bg(modal_surface())
        .backdrop_material(BackdropMaterial::Thick)
        .backdrop_blur(px(28.0))
        .backdrop_saturate(1.5)
        .shadow(dialog_shadow())
        .child(top_sheen())
}

/// Decorative floating Liquid Glass capsule (reader bottom HUD, comic bar,
/// floating folio pill): uses native `NSGlassEffectView` on macOS 26+ and
/// high-saturation frosted blur with specular rim on earlier macOS / Windows /
/// Linux.
pub fn glass_pill(surface: View) -> View {
    surface
        .relative()
        .rounded(px(radius::FULL))
        .overflow_hidden()
        .bg(glass_surface())
        .glass_effect(GlassEffect::Regular)
        .backdrop_blur(px(26.0))
        .backdrop_saturate(2.0)
        .border_1()
        .border_color(glass_border())
        .shadow(glass_shadow())
        .child(top_sheen())
}
