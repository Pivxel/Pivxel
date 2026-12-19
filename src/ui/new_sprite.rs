//! "New Sprite" / "Canvas Size" dialog: size, color mode and background.

use crate::canvas::{
    parse_hex_color, ColorMode, RgbaColor, SharedStudioState, ToolController, MAX_CANVAS_SIZE,
    MIN_CANVAS_SIZE,
};

use super::font::{measure_text, GLYPH_H};
use super::pixui::{PixUi, Rect, SimpleKey};
use super::skin::IconKind;
use super::{BackgroundChoice, CanvasViewportState, NewCanvasModalState};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewSpriteOutcome {
    Created,
    Resized,
}

/// A desktop background: draw at `w`x`h`, export at `scale` to fill the screen.
pub struct Wallpaper {
    pub label: &'static str,
    pub w: u32,
    pub h: u32,
    pub scale: u32,
    tip: &'static str,
}

pub const WALLPAPERS: [Wallpaper; 4] = [
    Wallpaper { label: "1080p", w: 480, h: 270, scale: 4, tip: "480x270, exported at 4x\nFills a 1920x1080 screen" },
    Wallpaper { label: "1200p", w: 480, h: 300, scale: 4, tip: "480x300, exported at 4x\nFills a 1920x1200 screen" },
    Wallpaper { label: "1440p", w: 320, h: 180, scale: 8, tip: "320x180, exported at 8x\nFills a 2560x1440 screen" },
    Wallpaper { label: "4K", w: 480, h: 270, scale: 8, tip: "480x270, exported at 8x\nFills a 3840x2160 screen" },
];

impl NewCanvasModalState {
    /// The chosen wallpaper preset, unless the size was changed afterwards.
    pub fn active_wallpaper(&self) -> Option<&'static Wallpaper> {
        let size = |s: &str| s.trim().parse::<u32>().ok();
        self.wallpaper
            .and_then(|i| WALLPAPERS.get(i))
            .filter(|p| size(&self.width_input) == Some(p.w) && size(&self.height_input) == Some(p.h))
    }

    /// Open as "New Sprite" (fresh document).
    pub fn open_new(&mut self) {
        self.preserve_existing = false;
        self.advanced = false;
        self.wallpaper = None;
        self.error = None;
        self.open = true;
    }

    /// Open as "Canvas Size" for the current sprite.
    pub fn open_resize(&mut self, w: u32, h: u32, mode: ColorMode) {
        self.width_input = w.to_string();
        self.height_input = h.to_string();
        self.color_mode = mode;
        self.preserve_existing = true;
        self.advanced = true;
        self.wallpaper = None;
        self.error = None;
        self.open = true;
    }

    fn background_color(&self) -> Result<RgbaColor, String> {
        match self.background {
            BackgroundChoice::Transparent => Ok(RgbaColor::TRANSPARENT),
            BackgroundChoice::White => Ok(RgbaColor::WHITE),
            BackgroundChoice::Black => Ok(RgbaColor::BLACK),
            BackgroundChoice::Custom => parse_hex_color(&self.bg_hex_input),
        }
    }
}

/// Big selectable tile with a little picture on top and a label underneath.
fn tile<F: FnOnce(&mut PixUi<'_>, Rect)>(ui: &mut PixUi<'_>, r: Rect, label: &str, selected: bool, art: F) -> bool {
    let clicked = ui.button(r, "", None, selected, true, None);
    let art_r = Rect::new(r.x + (r.w - 12) / 2, r.y + 4, 12, 12);
    art(ui, art_r);
    let th = ui.theme();
    let tx = r.x + (r.w - measure_text(label)) / 2;
    ui.buf.draw_text(tx, r.bottom() - GLYPH_H - 4, label, if selected { th.text_dark } else { th.text });
    clicked
}

fn section(ui: &mut PixUi<'_>, x: i32, y: i32, w: i32, title: &str) {
    let th = ui.theme();
    ui.buf.draw_text(x, y, title, th.accent);
    let lx = x + measure_text(title) + 4;
    for px in (lx..x + w).step_by(2) {
        ui.buf.put_pixel(px, y + GLYPH_H / 2, th.text_dim);
    }
}

fn checker(ui: &mut PixUi<'_>, r: Rect) {
    for py in 0..r.h {
        for px in 0..r.w {
            let c = if (px / 3 + py / 3) % 2 == 0 { RgbaColor::rgb(200, 200, 206) } else { RgbaColor::rgb(140, 140, 150) };
            ui.buf.put_pixel(r.x + px, r.y + py, c);
        }
    }
    ui.buf.stroke_rect(r, ui.theme().outline);
}

/// Where everything in the dialog sits for the current window size and state.
#[derive(Clone, Copy, Debug)]
pub struct NewSpriteLayout {
    pub win: Rect,
    pub close: Rect,
    pub width: Rect,
    pub height: Rect,
    pub presets: [Rect; 4],
    pub wallpapers: [Rect; 4],
    pub mode_tiles: [Rect; 3],
    pub bg_tiles: [Rect; 4],
    pub hex: Option<Rect>,
    pub advanced: Rect,
    pub resize: Option<Rect>,
    pub ok: Rect,
    pub cancel: Rect,
    size_y: i32,
    mode_y: i32,
    bg_y: i32,
    error_y: i32,
}

const TILE_H: i32 = 32;

pub fn new_sprite_layout(fb_w: i32, fb_h: i32, modal: &NewCanvasModalState) -> NewSpriteLayout {
    let show_custom = modal.background == BackgroundChoice::Custom;
    let mw = 236;
    let mut mh = 240;
    if modal.advanced {
        mh += 18;
    }
    if show_custom {
        mh += 19;
    }
    let win = Rect::new((fb_w - mw) / 2, (fb_h - mh) / 2, mw, mh);
    let title_r = Rect::new(win.x + 2, win.y + 2, win.w - 4, 16);
    let close = Rect::new(title_r.right() - 15, title_r.y + 1, 14, 14);
    let left = win.x + 8;
    let inner_w = win.w - 16;

    let size_y = title_r.bottom() + 6;
    let mut y = size_y + GLYPH_H + 5;
    let width = Rect::new(left + 52, y, 60, 15);
    let height = Rect::new(left + 52, y + 18, 60, 15);
    let mut presets = [Rect::new(0, 0, 0, 0); 4];
    for (i, p) in presets.iter_mut().enumerate() {
        let i = i as i32;
        *p = Rect::new(left + 140 + (i % 2) * 42, y + (i / 2) * 18, 38, 15);
    }
    y += 36;
    let mut wallpapers = [Rect::new(0, 0, 0, 0); 4];
    for (i, p) in wallpapers.iter_mut().enumerate() {
        *p = Rect::new(left + 67 + i as i32 * 39, y, 36, 15);
    }
    y += 18 + 4;

    let mode_y = y;
    y += GLYPH_H + 5;
    let tw = (inner_w - 8) / 3;
    let mut mode_tiles = [Rect::new(0, 0, 0, 0); 3];
    for (i, t) in mode_tiles.iter_mut().enumerate() {
        *t = Rect::new(left + i as i32 * (tw + 4), y, tw, TILE_H);
    }
    y += TILE_H + 6;

    let bg_y = y;
    y += GLYPH_H + 5;
    let bw = (inner_w - 12) / 4;
    let mut bg_tiles = [Rect::new(0, 0, 0, 0); 4];
    for (i, t) in bg_tiles.iter_mut().enumerate() {
        *t = Rect::new(left + i as i32 * (bw + 4), y, bw, TILE_H);
    }
    y += TILE_H + 5;
    let hex = if show_custom {
        let r = Rect::new(left + 52, y, 90, 15);
        y += 19;
        Some(r)
    } else {
        None
    };
    let advanced = Rect::new(left, y, inner_w, 14);
    y += 17;
    let resize = if modal.advanced {
        let r = Rect::new(left + 12, y, inner_w - 12, 14);
        y += 18;
        Some(r)
    } else {
        None
    };
    let btn_y = win.bottom() - 22;
    let bw = 60;
    NewSpriteLayout {
        win,
        close,
        width,
        height,
        presets,
        wallpapers,
        mode_tiles,
        bg_tiles,
        hex,
        advanced,
        resize,
        ok: Rect::new(win.right() - 8 - bw * 2 - 6, btn_y, bw, 16),
        cancel: Rect::new(win.right() - 8 - bw, btn_y, bw, 16),
        size_y,
        mode_y,
        bg_y,
        error_y: y,
    }
}

pub fn show_new_sprite_modal(
    ui: &mut PixUi<'_>,
    shared_state: &SharedStudioState,
    tool_ctrl: &mut ToolController,
    viewport: &mut CanvasViewportState,
    modal: &mut NewCanvasModalState,
) -> Option<NewSpriteOutcome> {
    if !modal.open {
        return None;
    }
    ui.modal_blocking = false;
    ui.draw_dim_overlay();

    let resize = modal.preserve_existing;
    let l = new_sprite_layout(ui.buf.width as i32, ui.buf.height as i32, modal);
    let win = l.win;
    ui.panel(win);
    let title_r = Rect::new(win.x + 2, win.y + 2, win.w - 4, 16);
    ui.titlebar(title_r, if resize { "CANVAS SIZE" } else { "NEW SPRITE" });
    if ui.button(l.close, "", Some(IconKind::Close), false, true, Some("Close")) {
        *ui.focused_input = None;
        modal.open = false;
        return None;
    }
    let left = win.x + 8;
    let inner_w = win.w - 16;

    // ---- Size ----
    section(ui, left, l.size_y, inner_w, "Size");
    let th = ui.theme();
    for (label, id, buf, r) in [
        ("Width:", "nc_width", &mut modal.width_input, l.width),
        ("Height:", "nc_height", &mut modal.height_input, l.height),
    ] {
        ui.buf.draw_text(left + 4, r.y + (15 - GLYPH_H) / 2, label, th.text);
        ui.text_input(id, r, buf, "32", 4);
        ui.buf.draw_text(r.right() + 4, r.y + (15 - GLYPH_H) / 2, "px", th.text_dim);
    }
    for (s, r) in [16u32, 32, 64, 128].iter().zip(l.presets) {
        if ui.button(r, &s.to_string(), None, false, true, Some("Square preset")) {
            modal.width_input = s.to_string();
            modal.height_input = s.to_string();
        }
    }
    ui.buf.draw_text(left + 4, l.wallpapers[0].y + (15 - GLYPH_H) / 2, "Wallpaper:", th.text);
    let active = modal.active_wallpaper().map(|p| p.label);
    for (i, (p, r)) in WALLPAPERS.iter().zip(l.wallpapers).enumerate() {
        if ui.button(r, p.label, None, active == Some(p.label), true, Some(p.tip)) {
            modal.width_input = p.w.to_string();
            modal.height_input = p.h.to_string();
            modal.wallpaper = Some(i);
        }
    }

    // ---- Color mode ----
    section(ui, left, l.mode_y, inner_w, "Color Mode");
    let modes = [ColorMode::Rgba, ColorMode::Grayscale, ColorMode::Indexed];
    for (mode, r) in modes.into_iter().zip(l.mode_tiles) {
        let sel = modal.color_mode == mode;
        let clicked = tile(ui, r, mode.label(), sel, |ui, a| match mode {
            ColorMode::Rgba => {
                for (dx, dy, c) in [(1, 0, RgbaColor::rgb(230, 60, 60)), (6, 0, RgbaColor::rgb(70, 200, 90)), (3, 5, RgbaColor::rgb(70, 110, 240))] {
                    ui.buf.fill_rect(Rect::new(a.x + dx, a.y + dy + 1, 6, 6), c);
                }
            }
            ColorMode::Grayscale => {
                for k in 0..4 {
                    let v = (40 + k * 60) as u8;
                    ui.buf.fill_rect(Rect::new(a.x + k * 3, a.y + 2, 3, 9), RgbaColor::rgb(v, v, v));
                }
                ui.buf.stroke_rect(Rect::new(a.x - 1, a.y + 1, 14, 11), th.outline);
            }
            ColorMode::Indexed => {
                let cs = [RgbaColor::rgb(244, 180, 27), RgbaColor::rgb(98, 72, 138), RgbaColor::rgb(41, 173, 255), RgbaColor::rgb(0, 135, 81)];
                for (k, c) in cs.iter().enumerate() {
                    let k = k as i32;
                    ui.buf.fill_rect(Rect::new(a.x + 1 + (k % 2) * 5, a.y + 1 + (k / 2) * 5, 5, 5), *c);
                }
                ui.buf.stroke_rect(Rect::new(a.x, a.y, 12, 12), th.outline);
            }
        });
        if clicked {
            modal.color_mode = mode;
        }
        if ui.hovered(r) {
            ui.set_tooltip(match mode {
                ColorMode::Rgba => "Any color, with transparency",
                ColorMode::Grayscale => "Colors are drawn as grays\nPalette becomes a gray ramp",
                ColorMode::Indexed => "Colors snap to the palette",
            });
        }
    }

    // ---- Background ----
    section(ui, left, l.bg_y, inner_w, if resize { "Fill New Area" } else { "Background" });
    let bgs = [
        (BackgroundChoice::Transparent, "Clear"),
        (BackgroundChoice::White, "White"),
        (BackgroundChoice::Black, "Black"),
        (BackgroundChoice::Custom, "Custom"),
    ];
    let custom_col = parse_hex_color(&modal.bg_hex_input).ok().filter(|c| c.a > 0).unwrap_or(RgbaColor::rgb(98, 74, 138));
    for ((choice, label), r) in bgs.into_iter().zip(l.bg_tiles) {
        let clicked = tile(ui, r, label, modal.background == choice, |ui, a| match choice {
            BackgroundChoice::Transparent => checker(ui, a),
            BackgroundChoice::White => {
                ui.buf.fill_rect(a, RgbaColor::WHITE);
                ui.buf.stroke_rect(a, th.outline);
            }
            BackgroundChoice::Black => {
                ui.buf.fill_rect(a, RgbaColor::BLACK);
                ui.buf.stroke_rect(a, th.text_dim);
            }
            BackgroundChoice::Custom => {
                checker(ui, a);
                ui.buf.fill_rect(a.inset(1), custom_col);
            }
        });
        if clicked {
            modal.background = choice;
            if choice == BackgroundChoice::Custom && parse_hex_color(&modal.bg_hex_input).map_or(true, |c| c.a == 0) {
                modal.bg_hex_input = "#624A8A".into();
            }
        }
    }
    if let Some(r) = l.hex {
        ui.buf.draw_text(left + 4, r.y + (15 - GLYPH_H) / 2, "Hex:", th.text);
        ui.text_input("nc_bg", r, &mut modal.bg_hex_input, "#RRGGBB", 9);
    }

    // ---- Advanced ----
    ui.checkbox(l.advanced, &mut modal.advanced, "Advanced options");
    if let Some(r) = l.resize {
        ui.checkbox(r, &mut modal.preserve_existing, "Resize current sprite (keep art)");
    }
    if !modal.advanced {
        modal.preserve_existing = false;
    }

    if let Some(err) = modal.error.as_deref() {
        let prev = ui.buf.clip_rect();
        ui.buf.set_clip(win.inset(6));
        ui.buf.draw_text(left, l.error_y, err, th.status_err);
        ui.buf.set_clip(prev);
    }

    // ---- Buttons ----
    let ok = ui.button(l.ok, "OK", None, true, true, None)
        || (ui.input.key_pressed(SimpleKey::Enter) && ui.focused_input.map_or(true, |f| f.starts_with("nc_")));
    let cancel = ui.button(l.cancel, "Cancel", None, false, true, None);
    if cancel {
        *ui.focused_input = None;
        modal.open = false;
        return None;
    }
    if !ok {
        return None;
    }

    let parsed_w = modal.width_input.trim().parse::<u32>().ok().filter(|v| (MIN_CANVAS_SIZE..=MAX_CANVAS_SIZE).contains(v));
    let parsed_h = modal.height_input.trim().parse::<u32>().ok().filter(|v| (MIN_CANVAS_SIZE..=MAX_CANVAS_SIZE).contains(v));
    let (Some(w), Some(h)) = (parsed_w, parsed_h) else {
        modal.error = Some(format!("Width and height must be {}..{}", MIN_CANVAS_SIZE, MAX_CANVAS_SIZE));
        return None;
    };
    let bg = match modal.background_color() {
        Ok(c) => c,
        Err(e) => {
            modal.error = Some(e);
            return None;
        }
    };

    tool_ctrl.abort_stroke();
    let mut g = shared_state.lock().expect("studio state lock");
    let result = if modal.preserve_existing {
        let mode = modal.color_mode;
        g.apply_edit(|doc| {
            doc.resize(w, h, bg)?;
            if doc.color_mode != mode {
                if mode == ColorMode::Grayscale {
                    doc.palette.colors = crate::canvas::grayscale_palette();
                }
                doc.set_color_mode(mode);
            }
            Ok(1)
        })
        .map(|_| NewSpriteOutcome::Resized)
    } else {
        g.apply_new_sprite(w, h, bg, modal.color_mode).map(|_| NewSpriteOutcome::Created)
    };
    match result {
        Ok(outcome) => {
            modal.error = None;
            viewport.reset_view();
            *ui.focused_input = None;
            modal.open = false;
            Some(outcome)
        }
        Err(e) => {
            modal.error = Some(e);
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wallpapers_fill_their_screens_exactly() {
        let screens = [(1920, 1080), (1920, 1200), (2560, 1440), (3840, 2160)];
        for (p, screen) in WALLPAPERS.iter().zip(screens) {
            assert_eq!((p.w * p.scale, p.h * p.scale), screen, "{}", p.label);
            assert!(p.w <= MAX_CANVAS_SIZE && p.h <= MAX_CANVAS_SIZE, "{}", p.label);
            assert!([1, 2, 4, 8].contains(&p.scale), "{}", p.label);
        }
    }

    #[test]
    fn editing_the_size_drops_the_wallpaper_preset() {
        let mut m = NewCanvasModalState { wallpaper: Some(3), width_input: "480".into(), height_input: "270".into(), ..Default::default() };
        assert_eq!(m.active_wallpaper().map(|p| p.scale), Some(8));
        m.width_input = "64".into();
        assert!(m.active_wallpaper().is_none());
    }
}
