//! Pure-Rust comic panel (frame) detection for Guided Panel View.
//!
//! Uses recursive XY gutter projection inside the page's ink bounds to locate
//! panel frames and order them in authentic reading order (right-to-left top-to-bottom
//! for Japanese manga, left-to-right top-to-bottom for Western comics).

use crate::comic::{Direction, white_margins};

/// One detected comic panel in normalized `[0.0, 1.0]` page coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PanelRect {
    /// Normalized left coordinate (`0.0..=1.0`).
    pub x: f32,
    /// Normalized top coordinate (`0.0..=1.0`).
    pub y: f32,
    /// Normalized width (`0.0..=1.0`).
    pub w: f32,
    /// Normalized height (`0.0..=1.0`).
    pub h: f32,
}

#[derive(Debug, Clone, Copy)]
struct Rect {
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
}

impl Rect {
    fn w(self) -> usize {
        self.x1.saturating_sub(self.x0)
    }

    fn h(self) -> usize {
        self.y1.saturating_sub(self.y0)
    }
}

/// Detects panel frames on a straight RGBA comic page in normalized `[0.0, 1.0]`
/// coordinates. Returns an empty vector for tiny or single-frame splash pages.
pub fn detect_panels(w: u32, h: u32, pixels: &[u8]) -> Vec<PanelRect> {
    let (wu, hu) = (w as usize, h as usize);
    if wu < 64 || hu < 64 || pixels.len() != wu * hu * 4 {
        return Vec::new();
    }

    // Downsample to at most ~320px on the longest edge for sub-millisecond detection.
    let step = (wu.max(hu) / 320).max(1);
    let sw = wu / step;
    let sh = hu / step;
    if sw < 24 || sh < 24 {
        return Vec::new();
    }

    let mut is_ink = vec![false; sw * sh];
    for sy in 0..sh {
        let py = sy * step;
        for sx in 0..sw {
            let px = sx * step;
            let at = (py * wu + px) * 4;
            let [r, g, b, a] = [pixels[at], pixels[at + 1], pixels[at + 2], pixels[at + 3]];
            is_ink[sy * sw + sx] = a > 24 && (r < 236 || g < 236 || b < 236);
        }
    }

    let [ml, mt, mr, mb] = white_margins(w, h, pixels);
    let root = Rect {
        x0: (ml as usize / step).min(sw.saturating_sub(1)),
        y0: (mt as usize / step).min(sh.saturating_sub(1)),
        x1: ((wu.saturating_sub(mr as usize)) / step).clamp(1, sw),
        y1: ((hu.saturating_sub(mb as usize)) / step).clamp(1, sh),
    };

    let mut rects = Vec::new();
    split_recursive(&is_ink, sw, root, 0, &mut rects);

    // Filter out tiny artifacts and convert back to normalized [0.0, 1.0] with 1% breathing pad.
    let min_w = (sw / 8).max(4);
    let min_h = (sh / 10).max(4);
    let mut panels: Vec<PanelRect> = rects
        .into_iter()
        .filter(|r| r.w() >= min_w && r.h() >= min_h)
        .map(|r| {
            let tight = trim_rect(&is_ink, sw, r);
            let pad_x = 0.012;
            let pad_y = 0.012;
            let x0 = (tight.x0 as f32 / sw as f32 - pad_x).clamp(0.0, 1.0);
            let y0 = (tight.y0 as f32 / sh as f32 - pad_y).clamp(0.0, 1.0);
            let x1 = (tight.x1 as f32 / sw as f32 + pad_x).clamp(x0, 1.0);
            let y1 = (tight.y1 as f32 / sh as f32 + pad_y).clamp(y0, 1.0);
            PanelRect {
                x: x0,
                y: y0,
                w: (x1 - x0).max(0.05),
                h: (y1 - y0).max(0.05),
            }
        })
        .collect();

    if panels.len() <= 1 {
        panels.clear();
    }
    panels
}

/// Orders detected panels in authentic comic reading order: top-to-bottom tiers,
/// then right-to-left (`Rtl`) or left-to-right (`Ltr`) within each tier.
pub fn ordered_panels(panels: &[PanelRect], direction: Direction) -> Vec<PanelRect> {
    let mut out = panels.to_vec();
    out.sort_by(|a, b| {
        // Two panels belong to the same visual tier if their vertical ranges overlap substantially.
        let overlap = (a.y + a.h).min(b.y + b.h) - a.y.max(b.y);
        let min_h = a.h.min(b.h).max(0.01);
        if overlap > min_h * 0.35 {
            match direction {
                Direction::Rtl => b.x.total_cmp(&a.x),
                Direction::Ltr => a.x.total_cmp(&b.x),
            }
        } else {
            a.y.total_cmp(&b.y)
        }
    });
    out
}

fn split_recursive(is_ink: &[bool], sw: usize, rect: Rect, depth: usize, out: &mut Vec<Rect>) {
    let rect = trim_rect(is_ink, sw, rect);
    if depth >= 3 || rect.w() < 12 || rect.h() < 12 {
        out.push(rect);
        return;
    }

    // Prefer horizontal tier splits first (standard manga/comic reading flow),
    // then vertical column splits inside each tier.
    if let Some(bands) = find_horizontal_splits(is_ink, sw, rect) {
        for band in bands {
            split_recursive(is_ink, sw, band, depth + 1, out);
        }
        return;
    }
    if let Some(cols) = find_vertical_splits(is_ink, sw, rect) {
        for col in cols {
            split_recursive(is_ink, sw, col, depth + 1, out);
        }
        return;
    }
    out.push(rect);
}

fn find_horizontal_splits(is_ink: &[bool], sw: usize, rect: Rect) -> Option<Vec<Rect>> {
    let w = rect.w();
    let max_ink_in_gutter = w / 30;
    let min_gutter = (rect.h() / 60).max(2);
    let min_band = (rect.h() / 8).max(6);

    let mut gutters: Vec<(usize, usize)> = Vec::new();
    let mut run_start: Option<usize> = None;
    for y in rect.y0..rect.y1 {
        let row_ink = (rect.x0..rect.x1).filter(|&x| is_ink[y * sw + x]).count();
        if row_ink <= max_ink_in_gutter {
            run_start.get_or_insert(y);
        } else if let Some(s) = run_start.take()
            && y - s >= min_gutter
        {
            gutters.push((s, y));
        }
    }

    let mut bands = Vec::new();
    let mut cursor = rect.y0;
    for (g0, g1) in gutters {
        if g0.saturating_sub(cursor) >= min_band {
            bands.push(Rect {
                x0: rect.x0,
                y0: cursor,
                x1: rect.x1,
                y1: g0,
            });
            cursor = g1;
        }
    }
    if rect.y1.saturating_sub(cursor) >= min_band {
        bands.push(Rect {
            x0: rect.x0,
            y0: cursor,
            x1: rect.x1,
            y1: rect.y1,
        });
    }
    (bands.len() >= 2).then_some(bands)
}

fn find_vertical_splits(is_ink: &[bool], sw: usize, rect: Rect) -> Option<Vec<Rect>> {
    let h = rect.h();
    let max_ink_in_gutter = h / 30;
    let min_gutter = (rect.w() / 60).max(2);
    let min_col = (rect.w() / 6).max(6);

    let mut gutters: Vec<(usize, usize)> = Vec::new();
    let mut run_start: Option<usize> = None;
    for x in rect.x0..rect.x1 {
        let col_ink = (rect.y0..rect.y1).filter(|&y| is_ink[y * sw + x]).count();
        if col_ink <= max_ink_in_gutter {
            run_start.get_or_insert(x);
        } else if let Some(s) = run_start.take()
            && x - s >= min_gutter
        {
            gutters.push((s, x));
        }
    }

    let mut cols = Vec::new();
    let mut cursor = rect.x0;
    for (g0, g1) in gutters {
        if g0.saturating_sub(cursor) >= min_col {
            cols.push(Rect {
                x0: cursor,
                y0: rect.y0,
                x1: g0,
                y1: rect.y1,
            });
            cursor = g1;
        }
    }
    if rect.x1.saturating_sub(cursor) >= min_col {
        cols.push(Rect {
            x0: cursor,
            y0: rect.y0,
            x1: rect.x1,
            y1: rect.y1,
        });
    }
    (cols.len() >= 2).then_some(cols)
}

fn trim_rect(is_ink: &[bool], sw: usize, rect: Rect) -> Rect {
    let mut x0 = rect.x1;
    let mut y0 = rect.y1;
    let mut x1 = rect.x0;
    let mut y1 = rect.y0;
    for y in rect.y0..rect.y1 {
        for x in rect.x0..rect.x1 {
            if is_ink[y * sw + x] {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x + 1);
                y1 = y1.max(y + 1);
            }
        }
    }
    if x1 <= x0 || y1 <= y0 {
        rect
    } else {
        Rect { x0, y0, x1, y1 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_four_manga_panels_and_orders_rtl_vs_ltr() {
        let (w, h) = (200u32, 300u32);
        let mut pixels = vec![255u8; (w * h * 4) as usize];
        let mut fill = |x0: u32, y0: u32, x1: u32, y1: u32| {
            for y in y0..y1 {
                for x in x0..x1 {
                    let at = ((y * w + x) * 4) as usize;
                    pixels[at] = 20;
                    pixels[at + 1] = 20;
                    pixels[at + 2] = 20;
                }
            }
        };
        // Top tier: two side-by-side panels separated by a white vertical gutter
        fill(16, 16, 92, 136);
        fill(108, 16, 184, 136);
        // Bottom tier: one wide panel separated by a white horizontal gutter
        fill(16, 156, 184, 280);

        let raw = detect_panels(w, h, &pixels);
        assert_eq!(raw.len(), 3);

        let rtl = ordered_panels(&raw, Direction::Rtl);
        // Manga RTL: top-right first, then top-left, then bottom wide panel
        assert!(rtl[0].x > rtl[1].x);
        assert!(rtl[2].y > rtl[0].y);

        let ltr = ordered_panels(&raw, Direction::Ltr);
        // Western LTR: top-left first, then top-right, then bottom wide panel
        assert!(ltr[0].x < ltr[1].x);
        assert!(ltr[2].y > ltr[0].y);
    }

    #[test]
    fn solid_page_without_gutters_returns_empty_for_full_page_fallback() {
        let w = 80u32;
        let h = 100u32;
        let rgba = vec![40u8; (w * h * 4) as usize];
        let panels = detect_panels(w, h, &rgba);
        assert!(panels.is_empty());
    }
}
