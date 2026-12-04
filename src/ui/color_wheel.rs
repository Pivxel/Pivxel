//! HSV color wheel: hue ring around a saturation/value square.

use crate::canvas::{RgbaColor, SharedStudioState};

use super::pixui::{PixUi, Rect};
use super::skin::{COL_OUTLINE, COL_TEXT};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Drag {
    Ring,
    Square,
}

#[derive(Clone, Debug)]
pub struct ColorWheelState {
    pub h: f32,
    pub s: f32,
    pub v: f32,
    synced: Option<RgbaColor>,
    drag: Option<Drag>,
}

impl Default for ColorWheelState {
    fn default() -> Self {
        Self { h: 0.0, s: 0.0, v: 0.0, synced: None, drag: None }
    }
}

pub fn rgb_to_hsv(c: RgbaColor) -> (f32, f32, f32) {
    let r = c.r as f32 / 255.0;
    let g = c.g as f32 / 255.0;
    let b = c.b as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d <= f32::EPSILON {
        0.0
    } else if max == r {
        60.0 * ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    let s = if max <= f32::EPSILON { 0.0 } else { d / max };
    (h, s, max)
}

pub fn hsv_to_rgb(h: f32, s: f32, v: f32, a: u8) -> RgbaColor {
    let c = v * s;
    let hp = h.rem_euclid(360.0) / 60.0;
    let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r, g, b) = match hp as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    let to8 = |f: f32| ((f + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    RgbaColor::new(to8(r), to8(g), to8(b), a)
}

impl ColorWheelState {
    /// Pull HSV from the primary color when it changed elsewhere (palette,
    /// eyedropper, hex box, MCP). Hue/saturation are kept for grays and black
    /// so the wheel doesn't jump.
    fn sync_from(&mut self, c: RgbaColor) {
        if self.synced == Some(c) {
            return;
        }
        let (h, s, v) = rgb_to_hsv(c);
        if v > 0.0 && s > 0.0 {
            self.h = h;
        }
        if v > 0.0 {
            self.s = s;
        }
        self.v = v;
        self.synced = Some(c);
    }
}

/// Square inscribed in the ring's inner circle.
fn geometry(rect: Rect) -> (f32, f32, f32, f32, Rect) {
    let d = rect.w.min(rect.h);
    let cx = rect.x as f32 + rect.w as f32 / 2.0;
    let cy = rect.y as f32 + rect.h as f32 / 2.0;
    let r_out = d as f32 / 2.0;
    let r_in = (r_out - (d as f32 * 0.13).max(6.0)).max(4.0);
    let side = ((r_in - 2.0) * std::f32::consts::SQRT_2).floor() as i32;
    let sq = Rect::new((cx - side as f32 / 2.0).round() as i32, (cy - side as f32 / 2.0).round() as i32, side, side);
    (cx, cy, r_out, r_in, sq)
}

pub fn show_color_wheel(ui: &mut PixUi<'_>, rect: Rect, shared: &SharedStudioState, st: &mut ColorWheelState) {
    let primary = shared.lock().expect("studio state lock").primary_color;
    st.sync_from(primary);
    let (cx, cy, r_out, r_in, sq) = geometry(rect);

    // ---- input ----
    let mx = ui.input.mouse_x as f32 + 0.5;
    let my = ui.input.mouse_y as f32 + 0.5;
    let dist = ((mx - cx).powi(2) + (my - cy).powi(2)).sqrt();
    if ui.input.left_pressed && ui.hovered(rect) {
        if sq.contains(ui.input.mouse_x, ui.input.mouse_y) {
            st.drag = Some(Drag::Square);
        } else if dist >= r_in - 1.0 && dist <= r_out + 1.0 {
            st.drag = Some(Drag::Ring);
        }
    }
    if !ui.input.left_down {
        st.drag = None;
    }
    let mut changed = false;
    match st.drag {
        Some(Drag::Ring) => {
            let ang = (my - cy).atan2(mx - cx).to_degrees();
            // 0 deg (red) at the top, increasing clockwise.
            st.h = (ang + 90.0).rem_euclid(360.0);
            if st.s == 0.0 && st.v > 0.0 {
                st.s = 1.0;
            }
            changed = true;
        }
        Some(Drag::Square) => {
            st.s = ((mx - sq.x as f32) / (sq.w as f32 - 1.0).max(1.0)).clamp(0.0, 1.0);
            st.v = 1.0 - ((my - sq.y as f32) / (sq.h as f32 - 1.0).max(1.0)).clamp(0.0, 1.0);
            changed = true;
        }
        None => {}
    }
    if changed {
        let c = hsv_to_rgb(st.h, st.s, st.v, primary.a.max(1));
        let mut g = shared.lock().expect("studio state lock");
        g.primary_color = c;
        st.synced = Some(c);
    }
    if ui.hovered(rect) && (sq.contains(ui.input.mouse_x, ui.input.mouse_y) || (dist >= r_in && dist <= r_out)) {
        ui.set_tooltip("Drag ring: hue\nDrag square: saturation / brightness");
    }

    // ---- draw ----
    let prev = ui.buf.clip_rect();
    ui.buf.set_clip(rect.intersect(prev));
    for py in rect.y..rect.bottom() {
        for px in rect.x..rect.right() {
            let fx = px as f32 + 0.5 - cx;
            let fy = py as f32 + 0.5 - cy;
            let d = (fx * fx + fy * fy).sqrt();
            if d <= r_out && d >= r_in {
                let hue = (fy.atan2(fx).to_degrees() + 90.0).rem_euclid(360.0);
                // Soft 1px edge so the ring reads round, not jagged.
                let edge = (r_out - d).min(d - r_in).clamp(0.0, 1.0);
                let mut c = hsv_to_rgb(hue, 1.0, 1.0, 255);
                c.a = (edge * 255.0) as u8;
                ui.buf.put_pixel(px, py, c);
            }
        }
    }
    for py in 0..sq.h {
        for px in 0..sq.w {
            let s = px as f32 / (sq.w - 1).max(1) as f32;
            let v = 1.0 - py as f32 / (sq.h - 1).max(1) as f32;
            ui.buf.put_pixel(sq.x + px, sq.y + py, hsv_to_rgb(st.h, s, v, 255));
        }
    }
    ui.buf.stroke_rect(Rect::new(sq.x - 1, sq.y - 1, sq.w + 2, sq.h + 2), COL_OUTLINE);

    // Hue marker on the ring.
    let a = (st.h - 90.0).to_radians();
    let rm = (r_in + r_out) / 2.0;
    let hx = (cx + a.cos() * rm).round() as i32;
    let hy = (cy + a.sin() * rm).round() as i32;
    ui.buf.stroke_rect(Rect::new(hx - 3, hy - 3, 7, 7), COL_OUTLINE);
    ui.buf.stroke_rect(Rect::new(hx - 2, hy - 2, 5, 5), COL_TEXT);

    // S/V marker in the square.
    let sx = sq.x + (st.s * (sq.w - 1) as f32).round() as i32;
    let sy = sq.y + ((1.0 - st.v) * (sq.h - 1) as f32).round() as i32;
    let ring = if st.v > 0.55 { COL_OUTLINE } else { COL_TEXT };
    ui.buf.stroke_rect(Rect::new(sx - 2, sy - 2, 5, 5), ring);
    ui.buf.set_clip(prev);
}

/// Height the color panel needs for a given width.
pub fn color_panel_height(width: i32) -> i32 {
    (width - 10) + 30
}

/// Panel with title, wheel and the current color's hex readout.
pub fn show_color_panel(ui: &mut PixUi<'_>, rect: Rect, shared: &SharedStudioState, st: &mut ColorWheelState) {
    ui.panel(rect);
    ui.buf.draw_text_shadow(rect.x + 6, rect.y + 6, "COLOR", super::skin::COL_ACCENT_GOLD);
    let d = (rect.w - 10).min(rect.h - 30).max(16);
    let wheel = Rect::new(rect.x + (rect.w - d) / 2, rect.y + 16, d, d);
    show_color_wheel(ui, wheel, shared, st);
    let c = shared.lock().expect("studio state lock").primary_color;
    let sw = Rect::new(rect.x + 6, wheel.bottom() + 2, 10, 10);
    ui.draw_color_swatch(sw, c, false);
    ui.buf.draw_text(sw.right() + 4, sw.y + 2, &c.to_hex(), COL_TEXT);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hsv_round_trips() {
        for c in [RgbaColor::rgb(255, 0, 0), RgbaColor::rgb(30, 200, 90), RgbaColor::rgb(12, 34, 250), RgbaColor::rgb(128, 128, 128)] {
            let (h, s, v) = rgb_to_hsv(c);
            assert_eq!(hsv_to_rgb(h, s, v, 255), c);
        }
    }
}
