use std::time::Instant;

use crate::RgbaColor;

use super::font::{draw_text_into, measure_text, CHAR_ADVANCE, GLYPH_H};
use super::skin::{icon_bitmap, IconKind, PatchKind, SkinAtlas, ThemeColors, COL_TEXT_SHADOW};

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
    Tab,
    Delete,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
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
    pub alt: bool,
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
            alt: false,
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

/// Immediate-mode widgets for one frame. Create with [`crate::UiState::frame`].
pub struct KiwiUI<'a> {
    pub buf: &'a mut PixelBuffer,
    pub skin: &'a SkinAtlas,
    pub input: &'a InputState,
    pub focused_input: &'a mut Option<&'static str>,
    pub active_slider: &'a mut Option<&'static str>,
    pub tooltip: Option<(i32, i32, String)>,
    pub modal_blocking: bool,
    pub start_time: Instant,
    /// Caret, selection and Tab-order state shared by all text inputs.
    pub text: &'a mut TextEditState,
}

/// Editing state for the focused text input (only one is focused at a time).
#[derive(Clone, Debug, Default)]
pub struct TextEditState {
    /// Caret position in characters.
    pub caret: usize,
    /// Other end of the selection; equal to `caret` when nothing is selected.
    pub anchor: usize,
    /// Input that had focus last frame, to detect newly focused inputs.
    pub last_focus: Option<&'static str>,
    /// Inputs drawn this pass (unblocked ones), in order, for Tab navigation.
    pub order: Vec<&'static str>,
    /// Set when Tab / Shift+Tab was pressed in an input: (from, backwards).
    pub tab_request: Option<(&'static str, bool)>,
    dragging: bool,
    scroll: i32,
}

impl TextEditState {
    /// Move focus to the next (or previous) input after a Tab press.
    pub fn resolve_tab(&mut self, focused: &mut Option<&'static str>) {
        let Some((from, back)) = self.tab_request.take() else {
            return;
        };
        if self.order.is_empty() {
            return;
        }
        let n = self.order.len();
        let next = match self.order.iter().position(|id| *id == from) {
            Some(i) if back => self.order[(i + n - 1) % n],
            Some(i) => self.order[(i + 1) % n],
            None => self.order[0],
        };
        *focused = Some(next);
        self.last_focus = None;
    }
}

impl<'a> KiwiUI<'a> {
    pub fn hovered(&self, rect: Rect) -> bool {
        !self.modal_blocking
            && self
                .buf
                .clip_rect()
                .contains(self.input.mouse_x, self.input.mouse_y)
            && rect.contains(self.input.mouse_x, self.input.mouse_y)
    }

    pub fn hovered_unblocked(&self, rect: Rect) -> bool {
        self.buf
            .clip_rect()
            .contains(self.input.mouse_x, self.input.mouse_y)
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

    pub fn theme(&self) -> ThemeColors {
        self.skin.colors
    }

    pub fn draw_text_shadow(&mut self, x: i32, y: i32, text: &str, color: RgbaColor) {
        self.buf
            .draw_text(x, y + 1, text, self.skin.colors.text_shadow);
        self.buf.draw_text(x, y, text, color);
    }

    /// Quiet panel heading: dim text with a hairline under it, so the accent
    /// color stays reserved for what is active.
    pub fn section_header(&mut self, x: i32, y: i32, w: i32, title: &str) {
        let th = self.skin.colors;
        self.buf.draw_text(x, y, title, th.text_dim);
        let tw = measure_text(title);
        let lx = x + tw + 4;
        let lw = w - tw - 4;
        if lw > 4 {
            self.buf
                .fill_rect(Rect::new(lx, y + GLYPH_H / 2, lw, 1), th.panel_hi);
        }
    }

    pub fn titlebar(&mut self, rect: Rect, title: &str) {
        self.buf.draw_patch(self.skin, PatchKind::TitleBar, rect);
        let ty = rect.y + (rect.h - GLYPH_H) / 2;
        self.draw_text_shadow(rect.x + 6, ty, title, self.skin.colors.text);
    }

    pub fn separator_v(&mut self, x: i32, y: i32, h: i32) {
        let th = self.skin.colors;
        self.buf.fill_rect(Rect::new(x, y, 1, h), th.panel_sh);
        self.buf.fill_rect(Rect::new(x + 1, y, 1, h), th.panel_hi);
    }

    pub fn separator_h(&mut self, x: i32, y: i32, w: i32) {
        let th = self.skin.colors;
        self.buf.fill_rect(Rect::new(x, y, w, 1), th.panel_sh);
        self.buf.fill_rect(Rect::new(x, y + 1, w, 1), th.panel_hi);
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

        let th = self.skin.colors;
        let text_col = if !enabled {
            th.btn_disabled_text
        } else if active {
            th.text_dark
        } else {
            th.text
        };
        let accent_col = if !enabled {
            th.btn_disabled_text
        } else if active {
            th.outline
        } else {
            th.accent
        };

        let shift = if pressed { 1 } else { 0 };
        let text_w = measure_text(label);
        let icon_w = if icon.is_some() { 9 } else { 0 };
        let gap = if icon.is_some() && !label.is_empty() {
            3
        } else {
            0
        };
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
                self.draw_text_shadow(tx, ty, label, text_col);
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
        let th = self.skin.colors;
        if *checked {
            self.buf.fill_rect(box_rect.inset(3), th.accent);
        }
        let ty = rect.y + (rect.h - GLYPH_H) / 2;
        self.buf.draw_text(rect.x + 15, ty, label, th.text);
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
        let clicked_here = hov && self.input.left_pressed;
        if self.input.left_pressed {
            if hov {
                *self.focused_input = Some(id);
            } else if *self.focused_input == Some(id) {
                *self.focused_input = None;
            }
        }
        if !self.modal_blocking {
            self.text.order.push(id);
        }

        let focused = *self.focused_input == Some(id);
        let mut resp = TextInputResp {
            changed: false,
            committed: false,
            focused,
        };
        let inner = rect.inset(3);

        if !focused {
            if self.text.last_focus == Some(id) {
                self.text.last_focus = None;
            }
        } else {
            let st = &mut *self.text;
            let n = text.chars().count();
            let origin = inner.x + 1 - st.scroll;
            let mouse_caret = |mx: i32| -> usize {
                (((mx - origin) + CHAR_ADVANCE / 2) / CHAR_ADVANCE).clamp(0, n as i32) as usize
            };

            let newly = st.last_focus != Some(id);
            if newly {
                st.last_focus = Some(id);
                st.scroll = 0;
                if clicked_here {
                    st.caret = mouse_caret(self.input.mouse_x);
                    st.anchor = st.caret;
                    st.dragging = true;
                } else {
                    // Focused from the keyboard (Tab, dialog opening): select everything.
                    st.anchor = 0;
                    st.caret = n;
                }
            } else if clicked_here {
                st.caret = mouse_caret(self.input.mouse_x);
                if !self.input.shift {
                    st.anchor = st.caret;
                }
                st.dragging = true;
            }
            if st.dragging {
                if self.input.left_down {
                    st.caret = mouse_caret(self.input.mouse_x);
                } else {
                    st.dragging = false;
                }
            }
            st.caret = st.caret.min(n);
            st.anchor = st.anchor.min(n);

            let shift = self.input.shift;
            let ctrl = self.input.ctrl;
            let mut chars: Vec<char> = text.chars().collect();
            let mut edited = false;

            fn sel(st: &TextEditState) -> (usize, usize) {
                (st.caret.min(st.anchor), st.caret.max(st.anchor))
            }
            fn delete_sel(st: &mut TextEditState, chars: &mut Vec<char>) -> bool {
                let (a, b) = sel(st);
                if a == b {
                    return false;
                }
                chars.drain(a..b);
                st.caret = a;
                st.anchor = a;
                true
            }
            fn insert(
                st: &mut TextEditState,
                chars: &mut Vec<char>,
                s: &str,
                max_len: usize,
            ) -> bool {
                let mut any = false;
                for ch in s.chars().filter(|c| !c.is_control()) {
                    if chars.len() >= max_len {
                        break;
                    }
                    chars.insert(st.caret, ch);
                    st.caret += 1;
                    any = true;
                }
                st.anchor = st.caret;
                any
            }
            // Jump to the next word boundary (Ctrl+Left / Ctrl+Right).
            fn word(chars: &[char], from: usize, right: bool) -> usize {
                let mut i = from;
                if right {
                    while i < chars.len() && !chars[i].is_alphanumeric() {
                        i += 1;
                    }
                    while i < chars.len() && chars[i].is_alphanumeric() {
                        i += 1;
                    }
                } else {
                    while i > 0 && !chars[i - 1].is_alphanumeric() {
                        i -= 1;
                    }
                    while i > 0 && chars[i - 1].is_alphanumeric() {
                        i -= 1;
                    }
                }
                i
            }

            for &key in &self.input.keys_pressed {
                let len = chars.len();
                match key {
                    SimpleKey::Left | SimpleKey::Right => {
                        let right = key == SimpleKey::Right;
                        let (a, b) = sel(st);
                        st.caret = if a != b && !shift {
                            if right {
                                b
                            } else {
                                a
                            }
                        } else if ctrl {
                            word(&chars, st.caret, right)
                        } else if right {
                            (st.caret + 1).min(len)
                        } else {
                            st.caret.saturating_sub(1)
                        };
                        if !shift {
                            st.anchor = st.caret;
                        }
                    }
                    SimpleKey::Home | SimpleKey::Up => {
                        st.caret = 0;
                        if !shift {
                            st.anchor = 0;
                        }
                    }
                    SimpleKey::End | SimpleKey::Down => {
                        st.caret = len;
                        if !shift {
                            st.anchor = len;
                        }
                    }
                    SimpleKey::Backspace => {
                        if !delete_sel(st, &mut chars) && st.caret > 0 {
                            let from = if ctrl {
                                word(&chars, st.caret, false)
                            } else {
                                st.caret - 1
                            };
                            chars.drain(from..st.caret);
                            st.caret = from;
                            st.anchor = from;
                        }
                        edited = true;
                    }
                    SimpleKey::Delete => {
                        if !delete_sel(st, &mut chars) && st.caret < len {
                            let to = if ctrl {
                                word(&chars, st.caret, true)
                            } else {
                                st.caret + 1
                            };
                            chars.drain(st.caret..to);
                        }
                        edited = true;
                    }
                    SimpleKey::Char(c) if ctrl => match c.to_ascii_lowercase() {
                        'a' => {
                            st.anchor = 0;
                            st.caret = len;
                        }
                        #[cfg(feature = "clipboard")]
                        'c' | 'x' => {
                            let (a, b) = sel(st);
                            if a != b {
                                let s: String = chars[a..b].iter().collect();
                                if let Ok(mut cb) = arboard::Clipboard::new() {
                                    let _ = cb.set_text(s);
                                }
                                if c.to_ascii_lowercase() == 'x' {
                                    delete_sel(st, &mut chars);
                                    edited = true;
                                }
                            }
                        }
                        #[cfg(feature = "clipboard")]
                        'v' => {
                            let pasted = arboard::Clipboard::new()
                                .ok()
                                .and_then(|mut cb| cb.get_text().ok());
                            if let Some(s) = pasted {
                                delete_sel(st, &mut chars);
                                let one_line = s.lines().next().unwrap_or("").trim().to_string();
                                insert(st, &mut chars, &one_line, max_len);
                                edited = true;
                            }
                        }
                        _ => {}
                    },
                    SimpleKey::Enter => {
                        resp.committed = true;
                    }
                    SimpleKey::Escape => {}
                    SimpleKey::Tab => {
                        st.tab_request = Some((id, shift));
                    }
                    _ => {}
                }
            }
            if !self.input.typed_chars.is_empty() {
                let typed: String = self.input.typed_chars.iter().collect();
                delete_sel(st, &mut chars);
                insert(st, &mut chars, &typed, max_len);
                edited = true;
            }

            if edited {
                let new_text: String = chars.iter().collect();
                if new_text != *text {
                    *text = new_text;
                    resp.changed = true;
                }
            }
            let n = text.chars().count();
            st.caret = st.caret.min(n);
            st.anchor = st.anchor.min(n);

            // Keep the caret in view.
            let caret_px = st.caret as i32 * CHAR_ADVANCE;
            if caret_px - st.scroll > inner.w - 4 {
                st.scroll = caret_px - (inner.w - 4);
            } else if caret_px < st.scroll {
                st.scroll = caret_px;
            }
            st.scroll = st.scroll.max(0);

            if resp.committed
                || st.tab_request.is_some()
                || self.input.key_pressed(SimpleKey::Escape)
            {
                *self.focused_input = None;
                st.last_focus = None;
                resp.focused = false;
            }
        }

        // ---- draw ----
        let th = self.skin.colors;
        self.buf.draw_patch(self.skin, PatchKind::Sunken, rect);
        let focused_now = *self.focused_input == Some(id);
        if focused_now {
            self.buf.stroke_rect(rect, th.accent);
        }
        let prev_clip = self.buf.clip_rect();
        self.buf.set_clip(inner.intersect(prev_clip));
        let ty = rect.y + (rect.h - GLYPH_H) / 2;
        if text.is_empty() && !focused_now {
            self.buf
                .draw_text(inner.x + 1, ty, placeholder, th.text_dim);
        } else {
            let scroll = if focused_now { self.text.scroll } else { 0 };
            let origin = inner.x + 1 - scroll;
            if focused_now {
                let (a, b) = (
                    self.text.caret.min(self.text.anchor),
                    self.text.caret.max(self.text.anchor),
                );
                if a != b {
                    let x0 = origin + a as i32 * CHAR_ADVANCE - 1;
                    let w = (b - a) as i32 * CHAR_ADVANCE + 1;
                    self.buf
                        .fill_rect(Rect::new(x0, ty - 2, w, GLYPH_H + 4), th.selection);
                }
            }
            self.buf.draw_text(origin, ty, text, th.text);
            if focused_now {
                let blink = (self.start_time.elapsed().as_millis() / 500) % 2 == 0;
                if blink || self.text.caret != self.text.anchor {
                    let cx = origin + self.text.caret as i32 * CHAR_ADVANCE - 1;
                    self.buf
                        .fill_rect(Rect::new(cx, ty - 1, 1, GLYPH_H + 2), th.accent);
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
        let th = self.skin.colors;
        let r = Rect::new(x, y, w, h);
        self.buf.reset_clip();
        self.buf
            .fill_rect(Rect::new(r.x + 1, r.y + 1, r.w, r.h), th.outline);
        self.buf.fill_rect(r, th.tooltip_bg);
        self.buf.stroke_rect(r, th.tooltip_border);
        for (i, line) in lines.iter().enumerate() {
            self.buf.draw_text(
                r.x + 4,
                r.y + 4 + (i as i32) * (GLYPH_H + 2),
                line,
                th.text_dark,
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
                    Rect::new(
                        px,
                        py,
                        (inner.right() - px).min(4),
                        (inner.bottom() - py).min(4),
                    ),
                    c,
                );
            }
        }
        let th = self.skin.colors;
        self.buf.fill_rect(inner, color);
        if active {
            self.buf.stroke_rect(rect, th.outline);
            self.buf.stroke_rect(rect.inset(1), th.text);
        } else {
            self.buf.stroke_rect(rect, th.outline);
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
        self.skin.colors.well_bg
    }
}

#[cfg(test)]
mod text_input_tests {
    use super::*;

    struct Harness {
        buf: PixelBuffer,
        skin: SkinAtlas,
        input: InputState,
        focused: Option<&'static str>,
        slider: Option<&'static str>,
        text_state: TextEditState,
        text: String,
    }

    impl Harness {
        fn new(text: &str) -> Self {
            Self {
                buf: PixelBuffer::new(200, 40),
                skin: SkinAtlas::new(),
                input: InputState::default(),
                focused: Some("t"),
                slider: None,
                text_state: TextEditState::default(),
                text: text.to_string(),
            }
        }
        fn frame(&mut self) -> TextInputResp {
            let mut ui = KiwiUI {
                buf: &mut self.buf,
                skin: &self.skin,
                input: &self.input,
                focused_input: &mut self.focused,
                active_slider: &mut self.slider,
                tooltip: None,
                modal_blocking: false,
                start_time: Instant::now(),
                text: &mut self.text_state,
            };
            let r = ui.text_input("t", Rect::new(0, 0, 180, 15), &mut self.text, "", 40);
            self.input.end_frame();
            r
        }
        fn keys(&mut self, keys: &[SimpleKey]) {
            self.input.keys_pressed.extend_from_slice(keys);
            self.frame();
        }
        fn typed(&mut self, s: &str) {
            self.input.typed_chars.extend(s.chars());
            self.frame();
        }
    }

    #[test]
    fn caret_movement_selection_and_editing() {
        let mut h = Harness::new("hello");
        h.frame(); // keyboard focus selects all
        assert_eq!((h.text_state.anchor, h.text_state.caret), (0, 5));
        h.keys(&[SimpleKey::End, SimpleKey::Left, SimpleKey::Left]);
        h.typed("X");
        assert_eq!(h.text, "helXlo");

        // Shift+Home selects back to the start, typing replaces the selection.
        h.input.shift = true;
        h.keys(&[SimpleKey::Home]);
        h.input.shift = false;
        h.typed("Y");
        assert_eq!(h.text, "Ylo");

        // Delete removes the character after the caret; Backspace the one before.
        h.keys(&[SimpleKey::Delete]);
        assert_eq!(h.text, "Yo");
        h.keys(&[SimpleKey::End, SimpleKey::Backspace]);
        assert_eq!(h.text, "Y");

        // Ctrl+A then typing replaces everything.
        h.input.ctrl = true;
        h.keys(&[SimpleKey::Char('a')]);
        h.input.ctrl = false;
        h.typed("64");
        assert_eq!(h.text, "64");
    }

    #[test]
    fn tab_requests_next_input_and_releases_focus() {
        let mut h = Harness::new("32");
        h.frame();
        h.keys(&[SimpleKey::Tab]);
        assert_eq!(h.focused, None);
        assert_eq!(h.text_state.tab_request, Some(("t", false)));
        h.text_state.order = vec!["t", "u"];
        let mut f = None;
        h.text_state.resolve_tab(&mut f);
        assert_eq!(f, Some("u"));
    }
}
