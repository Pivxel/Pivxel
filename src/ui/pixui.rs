use std::time::Instant;

use crate::canvas::RgbaColor;

use super::font::{draw_text_into, measure_text, CHAR_ADVANCE, GLYPH_H};
use super::skin::{
    icon_bitmap, IconKind, PatchKind, SkinAtlas, COL_ACCENT_GOLD, COL_BTN_DISABLED_TEXT,
    COL_OUTLINE, COL_PANEL_HI, COL_PANEL_SH, COL_TEXT, COL_TEXT_DARK, COL_TEXT_DIM,
    COL_TEXT_SHADOW, COL_TOOLTIP_BG, COL_TOOLTIP_BORDER, COL_WELL_BG,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub fn right(self) -> i32 {
        self.x + self.w
    }

    pub fn bottom(self) -> i32 {
        self.y + self.h
    }

    pub fn contains(self, px: i32, py: i32) -> bool {
        px >= self.x && py >= self.y && px < self.right() && py < self.bottom()
    }

    pub fn intersect(self, other: Rect) -> Rect {
        let x0 = self.x.max(other.x);
        let y0 = self.y.max(other.y);
        let x1 = self.right().min(other.right());
        let y1 = self.bottom().min(other.bottom());
        Rect::new(x0, y0, (x1 - x0).max(0), (y1 - y0).max(0))
    }

    pub fn inset(self, pad: i32) -> Rect {
        Rect::new(
            self.x + pad,
            self.y + pad,
            (self.w - pad * 2).max(0),
            (self.h - pad * 2).max(0),
        )
    }

    pub fn is_empty(self) -> bool {
        self.w <= 0 || self.h <= 0
    }
}

pub struct PixelBuffer {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
    clip: Rect,
}

impl PixelBuffer {
    pub fn new(width: u32, height: u32) -> Self {
        let w = width.max(1);
        let h = height.max(1);
        Self {
            width: w,
            height: h,
            pixels: vec![0; (w * h * 4) as usize],
            clip: Rect::new(0, 0, w as i32, h as i32),
        }
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        let w = width.max(1);
        let h = height.max(1);
        if self.width != w || self.height != h {
            self.width = w;
            self.height = h;
            self.pixels.resize((w * h * 4) as usize, 0);
        }
        self.clip = Rect::new(0, 0, w as i32, h as i32);
    }

    pub fn full_rect(&self) -> Rect {
        Rect::new(0, 0, self.width as i32, self.height as i32)
    }

    pub fn set_clip(&mut self, rect: Rect) {
        self.clip = rect.intersect(self.full_rect());
    }

    pub fn reset_clip(&mut self) {
        self.clip = self.full_rect();
    }

    pub fn clip_rect(&self) -> Rect {
        self.clip
    }

    pub fn clear(&mut self, c: RgbaColor) {
        for chunk in self.pixels.chunks_exact_mut(4) {
            chunk[0] = c.r;
            chunk[1] = c.g;
            chunk[2] = c.b;
            chunk[3] = c.a;
        }
    }

    #[inline]
    pub fn put_pixel(&mut self, x: i32, y: i32, c: RgbaColor) {
        if c.a == 0 || !self.clip.contains(x, y) {
            return;
        }
        let idx = ((y as u32 * self.width + x as u32) * 4) as usize;
        if c.a == 255 {
            self.pixels[idx] = c.r;
            self.pixels[idx + 1] = c.g;
            self.pixels[idx + 2] = c.b;
            self.pixels[idx + 3] = 255;
        } else {
            let a = c.a as u32;
            let inv = 255 - a;
            self.pixels[idx] = ((c.r as u32 * a + self.pixels[idx] as u32 * inv) / 255) as u8;
            self.pixels[idx + 1] =
                ((c.g as u32 * a + self.pixels[idx + 1] as u32 * inv) / 255) as u8;
            self.pixels[idx + 2] =
                ((c.b as u32 * a + self.pixels[idx + 2] as u32 * inv) / 255) as u8;
            self.pixels[idx + 3] = 255;
        }
    }

    pub fn fill_rect(&mut self, rect: Rect, c: RgbaColor) {
        if c.a == 0 {
            return;
        }
        let r = rect.intersect(self.clip);
        if r.is_empty() {
            return;
        }
        if c.a == 255 {
            for y in r.y..r.bottom() {
                let row_start = ((y as u32 * self.width + r.x as u32) * 4) as usize;
                let row_end = row_start + (r.w as usize) * 4;
                for chunk in self.pixels[row_start..row_end].chunks_exact_mut(4) {
                    chunk[0] = c.r;
                    chunk[1] = c.g;
                    chunk[2] = c.b;
                    chunk[3] = 255;
                }
            }
        } else {
            for y in r.y..r.bottom() {
                for x in r.x..r.right() {
                    self.put_pixel(x, y, c);
                }
            }
        }
    }

    pub fn stroke_rect(&mut self, rect: Rect, c: RgbaColor) {
        if rect.w <= 0 || rect.h <= 0 {
            return;
        }
        self.fill_rect(Rect::new(rect.x, rect.y, rect.w, 1), c);
        self.fill_rect(Rect::new(rect.x, rect.bottom() - 1, rect.w, 1), c);
        self.fill_rect(Rect::new(rect.x, rect.y, 1, rect.h), c);
        self.fill_rect(Rect::new(rect.right() - 1, rect.y, 1, rect.h), c);
    }

    pub fn draw_text(&mut self, x: i32, y: i32, text: &str, color: RgbaColor) {
        draw_text_into(x, y, text, color, |px, py, c| self.put_pixel(px, py, c));
    }

    pub fn draw_text_shadow(&mut self, x: i32, y: i32, text: &str, color: RgbaColor) {
        self.draw_text(x, y + 1, text, COL_TEXT_SHADOW);
        self.draw_text(x, y, text, color);
    }

    pub fn draw_icon(&mut self, x: i32, y: i32, kind: IconKind, fg: RgbaColor, accent: RgbaColor) {
        let rows = icon_bitmap(kind);
        for (ry, line) in rows.iter().enumerate() {
            for (rx, ch) in line.bytes().enumerate() {
                match ch {
                    b'#' => self.put_pixel(x + rx as i32, y + ry as i32, fg),
                    b'o' => self.put_pixel(x + rx as i32, y + ry as i32, accent),
                    _ => {}
                }
            }
        }
    }

    pub fn draw_patch(&mut self, skin: &SkinAtlas, kind: PatchKind, rect: Rect) {
        let vis = rect.intersect(self.clip);
        if vis.is_empty() {
            return;
        }
        let patch = skin.patch(kind);
        let b = patch.border as i32;
        let pw = patch.w as i32;
        let ph = patch.h as i32;
        let mid_w = (pw - b * 2).max(1);
        let mid_h = (ph - b * 2).max(1);

        // 9-slice sampling: corners stay 1:1, edges tile/stretch, center fills cleanly
        for py in vis.y..vis.bottom() {
            let ly = py - rect.y;
            let sy = if ly < b {
                ly.min(ph - 1)
            } else if ly >= rect.h - b {
                (ph - (rect.h - ly)).clamp(0, ph - 1)
            } else {
                b + ((ly - b) % mid_h)
            };

            for px in vis.x..vis.right() {
                let lx = px - rect.x;
                let sx = if lx < b {
                    lx.min(pw - 1)
                } else if lx >= rect.w - b {
                    (pw - (rect.w - lx)).clamp(0, pw - 1)
                } else {
                    b + ((lx - b) % mid_w)
                };
                self.put_pixel(px, py, patch.get(sx as u32, sy as u32));
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SimpleKey {
    Backspace,
    Enter,
    Escape,
    Space,
    Char(char),
}

#[derive(Clone, Debug)]
pub struct InputState {
    pub mouse_x: i32,
    pub mouse_y: i32,
    pub prev_mouse_x: i32,
    pub prev_mouse_y: i32,
    pub left_down: bool,
    pub left_pressed: bool,
    pub left_released: bool,
    pub right_down: bool,
    pub right_pressed: bool,
    pub middle_down: bool,
    pub middle_pressed: bool,
    pub scroll_y: f32,
    pub ctrl: bool,
    pub shift: bool,
    pub space_down: bool,
    pub space_pressed: bool,
    pub space_released: bool,
    pub typed_chars: Vec<char>,
    pub keys_pressed: Vec<SimpleKey>,
}

impl Default for InputState {
    fn default() -> Self {
        Self {
            mouse_x: -1,
            mouse_y: -1,
            prev_mouse_x: -1,
            prev_mouse_y: -1,
            left_down: false,
            left_pressed: false,
            left_released: false,
            right_down: false,
            right_pressed: false,
            middle_down: false,
            middle_pressed: false,
            scroll_y: 0.0,
            ctrl: false,
            shift: false,
            space_down: false,
            space_pressed: false,
            space_released: false,
            typed_chars: Vec::new(),
            keys_pressed: Vec::new(),
        }
    }
}

impl InputState {
    pub fn begin_frame(&mut self) {
        self.prev_mouse_x = self.mouse_x;
        self.prev_mouse_y = self.mouse_y;
    }

    pub fn end_frame(&mut self) {
        self.left_pressed = false;
        self.left_released = false;
        self.right_pressed = false;
        self.middle_pressed = false;
        self.scroll_y = 0.0;
        self.space_pressed = false;
        self.space_released = false;
        self.typed_chars.clear();
        self.keys_pressed.clear();
    }

    pub fn drag_delta(&self) -> (i32, i32) {
        (
            self.mouse_x - self.prev_mouse_x,
            self.mouse_y - self.prev_mouse_y,
        )
    }

    pub fn key_pressed(&self, key: SimpleKey) -> bool {
        self.keys_pressed.contains(&key)
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct TextInputResp {
    pub changed: bool,
    pub committed: bool,
    pub focused: bool,
}

pub struct PixUi<'a> {
    pub buf: &'a mut PixelBuffer,
    pub skin: &'a SkinAtlas,
    pub input: &'a InputState,
    pub focused_input: &'a mut Option<&'static str>,
    pub active_slider: &'a mut Option<&'static str>,
    pub tooltip: Option<(i32, i32, String)>,
    pub modal_blocking: bool,
    pub start_time: Instant,
}

impl<'a> PixUi<'a> {
    pub fn hovered(&self, rect: Rect) -> bool {
        !self.modal_blocking
            && self.buf.clip_rect().contains(self.input.mouse_x, self.input.mouse_y)
            && rect.contains(self.input.mouse_x, self.input.mouse_y)
    }

    pub fn hovered_unblocked(&self, rect: Rect) -> bool {
        self.buf.clip_rect().contains(self.input.mouse_x, self.input.mouse_y)
            && rect.contains(self.input.mouse_x, self.input.mouse_y)
    }

    pub fn set_tooltip(&mut self, text: impl Into<String>) {
        self.tooltip = Some((self.input.mouse_x + 8, self.input.mouse_y + 12, text.into()));
    }

    pub fn panel(&mut self, rect: Rect) {
        self.buf.draw_patch(self.skin, PatchKind::Panel, rect);
    }

    pub fn sunken(&mut self, rect: Rect) {
        self.buf.draw_patch(self.skin, PatchKind::Sunken, rect);
    }

    pub fn titlebar(&mut self, rect: Rect, title: &str) {
        self.buf.draw_patch(self.skin, PatchKind::TitleBar, rect);
        let ty = rect.y + (rect.h - GLYPH_H) / 2;
        self.buf.draw_text_shadow(rect.x + 6, ty, title, COL_TEXT);
    }

    pub fn separator_v(&mut self, x: i32, y: i32, h: i32) {
        self.buf.fill_rect(Rect::new(x, y, 1, h), COL_PANEL_SH);
        self.buf.fill_rect(Rect::new(x + 1, y, 1, h), COL_PANEL_HI);
    }

    pub fn separator_h(&mut self, x: i32, y: i32, w: i32) {
        self.buf.fill_rect(Rect::new(x, y, w, 1), COL_PANEL_SH);
        self.buf.fill_rect(Rect::new(x, y + 1, w, 1), COL_PANEL_HI);
    }

    pub fn button(
        &mut self,
        rect: Rect,
        label: &str,
        icon: Option<IconKind>,
        active: bool,
        enabled: bool,
        tooltip: Option<&str>,
    ) -> bool {
        let hov = enabled && self.hovered(rect);
        let pressed = hov && self.input.left_down;
        let clicked = hov && self.input.left_pressed;

        if hov {
            if let Some(tip) = tooltip {
                self.set_tooltip(tip);
            }
        }

        let patch = if !enabled {
            PatchKind::ButtonDisabled
        } else if active {
            PatchKind::ButtonActive
        } else if pressed {
            PatchKind::ButtonPressed
        } else if hov {
            PatchKind::ButtonHover
        } else {
            PatchKind::ButtonNormal
        };

        self.buf.draw_patch(self.skin, patch, rect);

        let text_col = if !enabled {
            COL_BTN_DISABLED_TEXT
        } else if active {
            COL_TEXT_DARK
        } else {
            COL_TEXT
        };
        let accent_col = if !enabled {
            COL_BTN_DISABLED_TEXT
        } else if active {
            COL_OUTLINE
        } else {
            COL_ACCENT_GOLD
        };

        let shift = if pressed { 1 } else { 0 };
        let text_w = measure_text(label);
        let icon_w = if icon.is_some() { 9 } else { 0 };
        let gap = if icon.is_some() && !label.is_empty() { 3 } else { 0 };
        let total_w = icon_w + gap + text_w;
        let start_x = rect.x + (rect.w - total_w) / 2 + shift;

        let prev_clip = self.buf.clip_rect();
        self.buf.set_clip(rect.inset(2).intersect(prev_clip));

        if let Some(ic) = icon {
            let iy = rect.y + (rect.h - 9) / 2 + shift;
            self.buf.draw_icon(start_x, iy, ic, text_col, accent_col);
        }
        if !label.is_empty() {
            let tx = start_x + icon_w + gap;
            let ty = rect.y + (rect.h - GLYPH_H) / 2 + shift;
            if active || !enabled {
                self.buf.draw_text(tx, ty, label, text_col);
            } else {
                self.buf.draw_text_shadow(tx, ty, label, text_col);
            }
        }

        self.buf.set_clip(prev_clip);
        clicked
    }

    pub fn checkbox(&mut self, rect: Rect, checked: &mut bool, label: &str) -> bool {
        let hov = self.hovered(rect);
        let clicked = hov && self.input.left_pressed;
        if clicked {
            *checked = !*checked;
        }
        let box_rect = Rect::new(rect.x, rect.y + (rect.h - 11) / 2, 11, 11);
        self.buf.draw_patch(self.skin, PatchKind::Sunken, box_rect);
        if *checked {
            self.buf.fill_rect(box_rect.inset(3), COL_ACCENT_GOLD);
        }
        let ty = rect.y + (rect.h - GLYPH_H) / 2;
        self.buf.draw_text(rect.x + 15, ty, label, COL_TEXT);
        clicked
    }

    pub fn slider_u32(
        &mut self,
        id: &'static str,
        rect: Rect,
        value: &mut u32,
        min: u32,
        max: u32,
    ) -> bool {
        let hov = self.hovered(rect);
        if hov && self.input.left_pressed {
            *self.active_slider = Some(id);
        }
        if !self.input.left_down && *self.active_slider == Some(id) {
            *self.active_slider = None;
        }

        let dragging = *self.active_slider == Some(id);
        let mut changed = false;
        let thumb_w = 8;
        let usable_w = (rect.w - thumb_w - 4).max(1);

        if dragging {
            let rel = (self.input.mouse_x - (rect.x + 2 + thumb_w / 2)).clamp(0, usable_w);
            let frac = rel as f32 / usable_w as f32;
            let new_val = (min as f32 + frac * (max - min) as f32).round() as u32;
            let clamped = new_val.clamp(min, max);
            if clamped != *value {
                *value = clamped;
                changed = true;
            }
        }

        let track = Rect::new(rect.x, rect.y + (rect.h - 6) / 2, rect.w, 6);
        self.buf.draw_patch(self.skin, PatchKind::Sunken, track);

        let frac = if max > min {
            (*value - min) as f32 / (max - min) as f32
        } else {
            0.0
        };
        let thumb_x = rect.x + 2 + (frac * usable_w as f32).round() as i32;
        let thumb = Rect::new(thumb_x, rect.y + 1, thumb_w, rect.h - 2);
        let patch = if dragging {
            PatchKind::ButtonActive
        } else if hov {
            PatchKind::ButtonHover
        } else {
            PatchKind::ButtonNormal
        };
        self.buf.draw_patch(self.skin, patch, thumb);
        changed
    }

    pub fn text_input(
        &mut self,
        id: &'static str,
        rect: Rect,
        text: &mut String,
        placeholder: &str,
        max_len: usize,
    ) -> TextInputResp {
        let hov = self.hovered(rect);
        if self.input.left_pressed {
            if hov {
                *self.focused_input = Some(id);
            } else if *self.focused_input == Some(id) {
                *self.focused_input = None;
            }
        }

        let focused = *self.focused_input == Some(id);
        let mut resp = TextInputResp {
            changed: false,
            committed: false,
            focused,
        };

        if focused {
            if self.input.key_pressed(SimpleKey::Backspace) && !text.is_empty() {
                text.pop();
                resp.changed = true;
            }
            for &ch in &self.input.typed_chars {
                if !ch.is_control() && text.len() < max_len {
                    text.push(ch);
                    resp.changed = true;
                }
            }
            if self.input.key_pressed(SimpleKey::Enter) {
                resp.committed = true;
                *self.focused_input = None;
                resp.focused = false;
            }
            if self.input.key_pressed(SimpleKey::Escape) {
                *self.focused_input = None;
                resp.focused = false;
            }
        }

        self.buf.draw_patch(self.skin, PatchKind::Sunken, rect);
        if focused {
            self.buf.stroke_rect(rect, COL_ACCENT_GOLD);
        }

        let inner = rect.inset(3);
        let prev_clip = self.buf.clip_rect();
        self.buf.set_clip(inner.intersect(prev_clip));

        let ty = rect.y + (rect.h - GLYPH_H) / 2;
        if text.is_empty() && !focused {
            self.buf.draw_text(inner.x + 1, ty, placeholder, COL_TEXT_DIM);
        } else {
            let text_w = measure_text(text);
            let scroll_x = if text_w + 4 > inner.w {
                (text_w + 4) - inner.w
            } else {
                0
            };
            self.buf
                .draw_text(inner.x + 1 - scroll_x, ty, text, COL_TEXT);

            if focused {
                let blink = (self.start_time.elapsed().as_millis() / 500) % 2 == 0;
                if blink {
                    let caret_x = inner.x + 1 - scroll_x + text_w + if text.is_empty() { 0 } else { 2 };
                    self.buf.fill_rect(
                        Rect::new(caret_x, ty - 1, 1, GLYPH_H + 2),
                        COL_ACCENT_GOLD,
                    );
                }
            }
        }

        self.buf.set_clip(prev_clip);
        resp
    }

    pub fn draw_tooltip(&mut self) {
        let Some((tx, ty, text)) = self.tooltip.take() else {
            return;
        };
        let lines: Vec<&str> = text.lines().collect();
        let max_w = lines.iter().map(|l| measure_text(l)).max().unwrap_or(0);
        let w = max_w + 8;
        let h = (lines.len() as i32) * (GLYPH_H + 2) + 6;
        let mut x = tx;
        let mut y = ty;
        let bw = self.buf.width as i32;
        let bh = self.buf.height as i32;
        if x + w > bw - 2 {
            x = (bw - w - 2).max(2);
        }
        if y + h > bh - 2 {
            y = (ty - h - 14).max(2);
        }
        let r = Rect::new(x, y, w, h);
        self.buf.reset_clip();
        self.buf.fill_rect(Rect::new(r.x + 1, r.y + 1, r.w, r.h), COL_OUTLINE);
        self.buf.fill_rect(r, COL_TOOLTIP_BG);
        self.buf.stroke_rect(r, COL_TOOLTIP_BORDER);
        for (i, line) in lines.iter().enumerate() {
            self.buf.draw_text(
                r.x + 4,
                r.y + 4 + (i as i32) * (GLYPH_H + 2),
                line,
                COL_TEXT_DARK,
            );
        }
    }

    pub fn draw_color_swatch(&mut self, rect: Rect, color: RgbaColor, active: bool) {
        // Checkerboard under semi-transparent swatches
        let inner = rect.inset(1);
        for py in (inner.y..inner.bottom()).step_by(4) {
            for px in (inner.x..inner.right()).step_by(4) {
                let c = if ((px - inner.x) / 4 + (py - inner.y) / 4) % 2 == 0 {
                    RgbaColor::new(190, 190, 190, 255)
                } else {
                    RgbaColor::new(135, 135, 135, 255)
                };
                self.buf.fill_rect(
                    Rect::new(px, py, (inner.right() - px).min(4), (inner.bottom() - py).min(4)),
                    c,
                );
            }
        }
        self.buf.fill_rect(inner, color);
        if active {
            self.buf.stroke_rect(rect, COL_OUTLINE);
            self.buf.stroke_rect(rect.inset(1), COL_TEXT);
        } else {
            self.buf.stroke_rect(rect, COL_OUTLINE);
        }
    }

    pub fn draw_dim_overlay(&mut self) {
        self.buf.reset_clip();
        self.buf
            .fill_rect(self.buf.full_rect(), RgbaColor::new(12, 10, 18, 165));
    }

    pub fn measure(&self, text: &str) -> i32 {
        measure_text(text)
    }

    pub fn char_advance(&self) -> i32 {
        CHAR_ADVANCE
    }

    pub fn well_bg(&self) -> RgbaColor {
        COL_WELL_BG
    }
}
