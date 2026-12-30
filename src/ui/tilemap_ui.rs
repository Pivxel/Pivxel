//! Tilemap UI: the Tileset panel, the tile editor and the New Tilemap dialog.

use std::time::{Duration, Instant};

use crate::canvas::tilemap::Tileset;
use crate::canvas::{bresenham_line, RgbaColor, SharedStudioState, ToolController};

use super::font::{measure_text, GLYPH_H};
use kiwiui::{KiwiUI, Rect, SimpleKey};
use super::skin::IconKind;

const CHECK_A: RgbaColor = RgbaColor::new(150, 146, 160, 255);
const CHECK_B: RgbaColor = RgbaColor::new(112, 108, 124, 255);

/// Draw tile pixels scaled into `r` over a checkerboard.
fn draw_tile(ui: &mut KiwiUI<'_>, r: Rect, ts: &Tileset, px: &[RgbaColor]) {
    let (tw, th) = (ts.tile_w as i32, ts.tile_h as i32);
    for y in 0..r.h {
        let ty = y * th / r.h;
        for x in 0..r.w {
            let tx = x * tw / r.w;
            let bg = if ((x / 3) + (y / 3)) % 2 == 0 { CHECK_A } else { CHECK_B };
            ui.buf.put_pixel(r.x + x, r.y + y, bg);
            ui.buf.put_pixel(r.x + x, r.y + y, px[(ty * tw + tx) as usize]);
        }
    }
}

// ---------------- Tileset panel ----------------

#[derive(Clone, Debug, Default)]
pub struct TilesetPanelState {
    pub scroll: i32,
    last_click: Option<(u32, Instant)>,
}

pub fn show_tileset_panel(
    ui: &mut KiwiUI<'_>,
    rect: Rect,
    shared: &SharedStudioState,
    tool_ctrl: &mut ToolController,
    st: &mut TilesetPanelState,
    dialogs: &mut TileDialogs,
) {
    ui.panel(rect);
    let (ts, active) = {
        let g = shared.lock().expect("studio state lock");
        match &g.doc.tileset {
            Some(ts) => (ts.clone(), g.active_tile),
            None => return,
        }
    };
    let th = ui.theme();
    let title = format!("TILES {}x{}", ts.tile_w, ts.tile_h);
    ui.section_header(rect.x + 6, rect.y + 6, rect.w - 12, &title);

    // New / Edit / Dup / Del
    let by = rect.y + 17;
    let wide = (rect.w - 10 - 36 - 6) / 2;
    let has = active > 0 && active as usize <= ts.tiles.len();
    let buttons = [
        ("", Some(IconKind::Plus), 18, "Add a blank tile and edit it", true),
        ("Edit", None, wide, "Edit the selected tile (or double-click it)", has),
        ("Dup", None, wide, "Duplicate the selected tile", has),
        ("", Some(IconKind::Trash), 18, "Delete the selected tile; cells using it become empty", has),
    ];
    let mut clicked = None;
    let mut bx = rect.x + 5;
    for (i, (label, icon, w, tip, enabled)) in buttons.iter().enumerate() {
        let r = Rect::new(bx, by, *w, 15);
        bx += w + 2;
        if ui.button(r, label, *icon, false, *enabled, Some(tip)) {
            clicked = Some(i);
        }
    }
    if let Some(i) = clicked {
        tool_ctrl.abort_stroke();
        let mut g = shared.lock().expect("studio state lock");
        let snap = g.doc.clone();
        let res = match i {
            0 => g.doc.add_tile(None),
            2 => {
                let px = ts.tile(active).map(|t| t.to_vec());
                g.doc.add_tile(px)
            }
            3 => g.doc.delete_tile(active).map(|_| active.saturating_sub(1).max(1)),
            _ => Ok(active),
        };
        if let Ok(id) = res {
            if i != 1 {
                g.history.push(snap);
            }
            g.active_tile = id;
            g.revision += 1;
            if i <= 1 {
                dialogs.editor.open_tile(id);
            }
        }
    }

    // Brush: flip / rotate / animate
    let (flags, terrain, names) = {
        let g = shared.lock().expect("studio state lock");
        (g.tile_flags, g.brush_terrain(), ts.terrains.iter().map(|t| t.name.clone()).collect::<Vec<_>>())
    };
    use crate::canvas::tilemap::{transform_flags, TileOp, FLIP_D, FLIP_H, FLIP_V};
    let by2 = by + 17;
    let anim_w = rect.w - 10 - 18 - 18 - 24 - 6;
    let row2 = [
        ("H", 18, "Flip the brush tile horizontally (X)", flags & FLIP_H != 0, terrain.is_none()),
        ("V", 18, "Flip the brush tile vertically (Y)", flags & FLIP_V != 0, terrain.is_none()),
        ("Rot", 24, "Rotate the brush tile 90 degrees (R)", flags & FLIP_D != 0, terrain.is_none() && ts.square()),
        ("Anim", anim_w, "Animate the selected tile", ts.anim(active).is_some(), has),
    ];
    let mut bx = rect.x + 5;
    let mut op = None;
    for (i, (label, w, tip, on, enabled)) in row2.iter().enumerate() {
        if ui.button(Rect::new(bx, by2, *w, 15), label, None, *on, *enabled, Some(tip)) {
            op = Some(i);
        }
        bx += w + 2;
    }
    match op {
        Some(3) => dialogs.anim.open_tile(active),
        Some(i) => {
            let o = [TileOp::FlipH, TileOp::FlipV, TileOp::RotateCw][i];
            let mut g = shared.lock().expect("studio state lock");
            g.tile_flags = transform_flags(g.tile_flags, o, ts.square());
            g.revision += 1;
        }
        None => {}
    }

    // Brush: single tile or a terrain (auto-tiling)
    let by3 = by2 + 17;
    let label = match terrain {
        Some(t) => names[t].clone(),
        None => "Single tile".to_string(),
    };
    let cyc = Rect::new(rect.x + 5, by3, rect.w - 10 - 28, 15);
    if ui.button(cyc, &label, None, terrain.is_some(), true, Some("Brush: one tile, or a terrain that picks edges and corners for you. Click to switch.")) {
        let mut g = shared.lock().expect("studio state lock");
        g.active_terrain = match terrain {
            None if !names.is_empty() => Some(0),
            Some(t) if t + 1 < names.len() => Some(t + 1),
            _ => None,
        };
        g.revision += 1;
    }
    if ui.button(Rect::new(cyc.right() + 2, by3, 26, 15), "Set", None, false, true, Some("Set up this terrain's 16 tiles (or make a new terrain)")) {
        let mut g = shared.lock().expect("studio state lock");
        let t = match terrain {
            Some(t) => Some(t),
            None => {
                let snap = g.doc.clone();
                let t = g.doc.add_terrain("").ok();
                if t.is_some() {
                    g.history.push(snap);
                    g.active_terrain = t;
                    g.revision += 1;
                }
                t
            }
        };
        if let Some(t) = t {
            dialogs.terrain.open_terrain(t);
        }
    }

    // Tile grid
    let well = Rect::new(rect.x + 5, by3 + 19, rect.w - 10, rect.h - (by3 + 19 - rect.y) - 5);
    ui.sunken(well);
    let inner = well.inset(3);
    let gap = 2;
    let cols = 4;
    let cell = ((inner.w - gap * (cols - 1)) / cols).max(8);
    let rows = (ts.tiles.len() as i32 + cols - 1) / cols;
    let max_scroll = (rows * (cell + gap) - inner.h).max(0);
    if ui.hovered(well) && ui.input.scroll_y.abs() > 0.0 {
        st.scroll -= (ui.input.scroll_y * 12.0) as i32;
    }
    st.scroll = st.scroll.clamp(0, max_scroll);

    let prev = ui.buf.clip_rect();
    ui.buf.set_clip(inner.intersect(prev));
    if ts.tiles.is_empty() {
        ui.buf.draw_text(inner.x + 2, inner.y + 2, "No tiles yet.", th.text_dim);
        ui.buf.draw_text(inner.x + 2, inner.y + 12, "Press New.", th.text_dim);
    }
    let mut pick = None;
    for (i, px) in ts.tiles.iter().enumerate() {
        let id = i as u32 + 1;
        let r = Rect::new(
            inner.x + (i as i32 % cols) * (cell + gap),
            inner.y + (i as i32 / cols) * (cell + gap) - st.scroll,
            cell,
            cell,
        );
        if r.bottom() < inner.y || r.y > inner.bottom() {
            continue;
        }
        draw_tile(ui, r, &ts, px);
        if ts.anim(id).is_some() {
            ui.buf.fill_rect(Rect::new(r.right() - 4, r.y + 1, 3, 3), th.accent);
        }
        if id == active {
            ui.buf.stroke_rect(Rect::new(r.x - 1, r.y - 1, r.w + 2, r.h + 2), th.accent);
        }
        if ui.hovered(r) {
            ui.set_tooltip(format!("Tile {}\nClick: paint with it\nDouble-click: edit", id));
            if ui.input.left_pressed {
                pick = Some(id);
            }
        }
    }
    ui.buf.set_clip(prev);

    if let Some(id) = pick {
        let now = Instant::now();
        let double = st
            .last_click
            .is_some_and(|(t, at)| t == id && now.duration_since(at) < Duration::from_millis(400));
        st.last_click = Some((id, now));
        let mut g = shared.lock().expect("studio state lock");
        if g.active_tile != id || g.active_terrain.is_some() {
            g.active_tile = id;
            g.active_terrain = None;
            g.revision += 1;
        }
        if double {
            dialogs.editor.open_tile(id);
        }
    }
}

// ---------------- Tile editor ----------------

#[derive(Clone, Debug, Default)]
pub struct TileEditorState {
    pub open: bool,
    pub tile: u32,
    last_px: Option<(i32, i32)>,
}

impl TileEditorState {
    pub fn open_tile(&mut self, id: u32) {
        self.open = id > 0;
        self.tile = id;
        self.last_px = None;
    }
}

/// Zoomed editor for one tile. Every cell using the tile updates live.
pub fn show_tile_editor(ui: &mut KiwiUI<'_>, shared: &SharedStudioState, st: &mut TileEditorState) {
    if !st.open {
        return;
    }
    let (ts, palette, primary) = {
        let g = shared.lock().expect("studio state lock");
        match &g.doc.tileset {
            Some(ts) if st.tile >= 1 && st.tile as usize <= ts.tiles.len() => {
                (ts.clone(), g.doc.palette.colors.clone(), g.primary_color)
            }
            _ => {
                st.open = false;
                return;
            }
        }
    };
    ui.modal_blocking = false;
    ui.draw_dim_overlay();

    let (tw, th) = (ts.tile_w as i32, ts.tile_h as i32);
    let zoom = (192 / tw.max(th)).clamp(3, 24);
    let (gw, gh) = (tw * zoom, th * zoom);
    let mw = (gw + 16).max(232);
    let sw = 10;
    let per_row = (mw - 16 + 2) / (sw + 2);
    let pal_rows = (palette.len() as i32 + per_row - 1) / per_row;
    let mh = 20 + gh + 8 + pal_rows * (sw + 2) + 8 + GLYPH_H + 8 + 22;
    let fb_w = ui.buf.width as i32;
    let fb_h = ui.buf.height as i32;
    let win = Rect::new((fb_w - mw) / 2, ((fb_h - mh) / 2).max(2), mw, mh);
    ui.panel(win);
    let title_r = Rect::new(win.x + 2, win.y + 2, win.w - 4, 16);
    ui.titlebar(title_r, &format!("TILE {} OF {}", st.tile, ts.tiles.len()));
    let close = Rect::new(title_r.right() - 15, title_r.y + 1, 14, 14);
    if ui.button(close, "", Some(IconKind::Close), false, true, Some("Close")) || ui.input.key_pressed(SimpleKey::Escape) {
        st.open = false;
        return;
    }

    // Pixel grid
    let theme = ui.theme();
    let grid = Rect::new(win.x + (mw - gw) / 2, title_r.bottom() + 4, gw, gh);
    ui.buf.stroke_rect(Rect::new(grid.x - 1, grid.y - 1, grid.w + 2, grid.h + 2), theme.outline);
    let px = ts.tiles[st.tile as usize - 1].clone();
    for ty in 0..th {
        for tx in 0..tw {
            let r = Rect::new(grid.x + tx * zoom, grid.y + ty * zoom, zoom, zoom);
            let half = (zoom / 2).max(1);
            for (i, q) in [(0, 0), (1, 0), (0, 1), (1, 1)].iter().enumerate() {
                let bg = if i == 0 || i == 3 { CHECK_A } else { CHECK_B };
                ui.buf.fill_rect(Rect::new(r.x + q.0 * half, r.y + q.1 * half, if q.0 == 0 { half } else { zoom - half }, if q.1 == 0 { half } else { zoom - half }), bg);
            }
            ui.buf.fill_rect(r, px[(ty * tw + tx) as usize]);
        }
    }
    if zoom >= 6 {
        let line = RgbaColor::new(30, 28, 38, 70);
        for i in 1..tw {
            ui.buf.fill_rect(Rect::new(grid.x + i * zoom, grid.y, 1, gh), line);
        }
        for i in 1..th {
            ui.buf.fill_rect(Rect::new(grid.x, grid.y + i * zoom, gw, 1), line);
        }
    }

    // Paint: left = primary color, right = erase, Alt+left = pick color.
    let painting = ui.input.left_down || ui.input.right_down;
    let over = ui.hovered(grid);
    if over {
        let (hx, hy) = ((ui.input.mouse_x - grid.x) / zoom, (ui.input.mouse_y - grid.y) / zoom);
        ui.buf.stroke_rect(Rect::new(grid.x + hx * zoom, grid.y + hy * zoom, zoom, zoom), theme.accent);
    }
    if !painting {
        st.last_px = None;
    } else if over || st.last_px.is_some() {
        let hx = ((ui.input.mouse_x - grid.x) / zoom).clamp(0, tw - 1);
        let hy = ((ui.input.mouse_y - grid.y) / zoom).clamp(0, th - 1);
        let mut g = shared.lock().expect("studio state lock");
        if ui.input.alt && ui.input.left_down && over {
            let c = px[(hy * tw + hx) as usize];
            if c.a > 0 {
                g.primary_color = c;
            }
        } else {
            let pressed = ui.input.left_pressed || ui.input.right_pressed;
            if pressed && over {
                let snap = g.doc.clone();
                g.history.push(snap);
            }
            if pressed && over || st.last_px.is_some() {
                let color = if ui.input.right_down { RgbaColor::TRANSPARENT } else { g.doc.constrain(primary) };
                let (x0, y0) = st.last_px.unwrap_or((hx, hy));
                let mut next = px.clone();
                for (x, y) in bresenham_line(x0, y0, hx, hy) {
                    next[(y * tw + x) as usize] = color;
                }
                if next != px && g.doc.set_tile_pixels(st.tile, next).is_ok() {
                    g.revision += 1;
                }
                st.last_px = Some((hx, hy));
            }
        }
    }

    // Palette
    let mut y = grid.bottom() + 8;
    for (i, &c) in palette.iter().enumerate() {
        let r = Rect::new(win.x + 8 + (i as i32 % per_row) * (sw + 2), y + (i as i32 / per_row) * (sw + 2), sw, sw);
        ui.draw_color_swatch(r, c, c == primary);
        if ui.hovered(r) && ui.input.left_pressed {
            shared.lock().expect("studio state lock").primary_color = c;
        }
    }
    y += pal_rows * (sw + 2) + 6;
    ui.buf.draw_text(win.x + 8, y, "LMB paint  RMB erase  Alt pick", theme.text_dim);

    // Prev / Next / Done
    let by = win.bottom() - 22;
    let n = ts.tiles.len() as u32;
    if ui.button(Rect::new(win.x + 8, by, 40, 16), "Prev", None, false, st.tile > 1, None) {
        st.open_tile(st.tile - 1);
    }
    if ui.button(Rect::new(win.x + 52, by, 40, 16), "Next", None, false, st.tile < n, None) {
        st.open_tile(st.tile + 1);
    }
    if ui.button(Rect::new(win.right() - 68, by, 60, 16), "Done", None, true, true, None)
        || ui.input.key_pressed(SimpleKey::Enter)
    {
        st.open = false;
    }
}

// ---------------- New tilemap / convert dialog ----------------

#[derive(Clone, Debug, Default)]
pub struct TilemapModalState {
    pub open: bool,
    /// Turn the active pixel layer into tiles instead of adding a new layer.
    pub convert: bool,
    pub size: u32,
    pub error: Option<String>,
}

impl TilemapModalState {
    pub fn open(&mut self, convert: bool) {
        *self = Self { open: true, convert, size: if self.size == 0 { 16 } else { self.size }, error: None };
    }
}

/// Returns a status message when a layer was created or converted.
pub fn show_tilemap_modal(
    ui: &mut KiwiUI<'_>,
    shared: &SharedStudioState,
    tool_ctrl: &mut ToolController,
    st: &mut TilemapModalState,
) -> Option<String> {
    if !st.open {
        return None;
    }
    let fixed = {
        let g = shared.lock().expect("studio state lock");
        g.doc.tileset.as_ref().map(|t| (t.tile_w, t.tile_h))
    };
    ui.modal_blocking = false;
    ui.draw_dim_overlay();
    let (mw, mh) = (272, 112);
    let fb_w = ui.buf.width as i32;
    let fb_h = ui.buf.height as i32;
    let win = Rect::new((fb_w - mw) / 2, ((fb_h - mh) / 2).max(2), mw, mh);
    ui.panel(win);
    let title_r = Rect::new(win.x + 2, win.y + 2, win.w - 4, 16);
    ui.titlebar(title_r, if st.convert { "CONVERT TO TILEMAP" } else { "NEW TILEMAP LAYER" });
    let close = Rect::new(title_r.right() - 15, title_r.y + 1, 14, 14);
    if ui.button(close, "", Some(IconKind::Close), false, true, Some("Close")) || ui.input.key_pressed(SimpleKey::Escape) {
        st.open = false;
        return None;
    }
    let th = ui.theme();
    let left = win.x + 8;
    let mut y = title_r.bottom() + 8;
    ui.buf.draw_text(left, y + 4, "Tile size", th.text);
    match fixed {
        Some((w, h)) => {
            ui.buf.draw_text(left + measure_text("Tile size") + 8, y + 4, &format!("{}x{} (this sprite's tileset)", w, h), th.text_dim);
        }
        None => {
            let mut bx = left + measure_text("Tile size") + 8;
            for s in [8u32, 16, 32] {
                let label = format!("{}x{}", s, s);
                let w = measure_text(&label) + 10;
                if ui.button(Rect::new(bx, y, w, 15), &label, None, st.size == s, true, None) {
                    st.size = s;
                }
                bx += w + 3;
            }
        }
    }
    y += 22;
    let note = if st.convert {
        "Cuts the layer into tiles. Repeats share one tile."
    } else {
        "Paint tiles with Pencil, Eraser, Line, Rect, Fill."
    };
    ui.buf.draw_text(left, y, note, th.text_dim);
    y += GLYPH_H + 4;
    if let Some(e) = &st.error {
        ui.buf.draw_text(left, y, e, th.status_err);
    }

    let by = win.bottom() - 22;
    let ok = ui.button(Rect::new(win.right() - 8 - 126, by, 60, 16), if st.convert { "Convert" } else { "Create" }, None, true, true, None)
        || ui.input.key_pressed(SimpleKey::Enter);
    if ui.button(Rect::new(win.right() - 8 - 60, by, 60, 16), "Cancel", None, false, true, None) {
        st.open = false;
        return None;
    }
    if !ok {
        return None;
    }
    let (tw, th) = fixed.unwrap_or((st.size, st.size));
    tool_ctrl.abort_stroke();
    let mut g = shared.lock().expect("studio state lock");
    let snap = g.doc.clone();
    let res = if st.convert {
        let idx = g.doc.active_layer;
        g.doc.convert_to_tilemap(idx, tw, th).map(|n| format!("Converted to a tilemap ({} new tiles)", n))
    } else {
        let n = (1..).find(|i| !g.doc.frames[0].layers.iter().any(|l| l.name == format!("Tilemap {}", i))).unwrap_or(1);
        g.doc.add_tilemap_layer(&format!("Tilemap {}", n), tw, th).map(|_| format!("Added Tilemap {}", n))
    };
    match res {
        Ok(msg) => {
            g.history.push(snap);
            if g.active_tile == 0 || g.active_tile as usize > g.doc.tileset.as_ref().map_or(0, |t| t.tiles.len()) {
                g.active_tile = 1;
            }
            g.revision += 1;
            st.open = false;
            Some(msg)
        }
        Err(e) => {
            g.doc = snap;
            st.error = Some(e);
            None
        }
    }
}

// ---------------- Terrain + animation dialogs ----------------

/// Everything the Tiles panel can open.
#[derive(Clone, Debug, Default)]
pub struct TileDialogs {
    pub editor: TileEditorState,
    pub terrain: TerrainModalState,
    pub anim: AnimModalState,
}

impl TileDialogs {
    pub fn any_open(&self) -> bool {
        self.editor.open || self.terrain.open || self.anim.open
    }

    pub fn close_all(&mut self) {
        self.editor.open = false;
        self.terrain.open = false;
        self.anim.open = false;
    }
}

/// A grid of every tile; returns the one clicked.
fn tile_picker(ui: &mut KiwiUI<'_>, area: Rect, ts: &Tileset, highlight: &[u32]) -> Option<u32> {
    let cell = 16;
    let cols = ((area.w + 2) / (cell + 2)).max(1);
    let mut picked = None;
    for (i, px) in ts.tiles.iter().enumerate() {
        let id = i as u32 + 1;
        let r = Rect::new(area.x + (i as i32 % cols) * (cell + 2), area.y + (i as i32 / cols) * (cell + 2), cell, cell);
        if r.bottom() > area.bottom() {
            break;
        }
        draw_tile(ui, r, ts, px);
        if highlight.contains(&id) {
            ui.buf.stroke_rect(Rect::new(r.x - 1, r.y - 1, r.w + 2, r.h + 2), ui.theme().accent);
        }
        if ui.hovered(r) {
            ui.set_tooltip(format!("Tile {}", id));
            if ui.input.left_pressed {
                picked = Some(id);
            }
        }
    }
    picked
}

fn modal_window(ui: &mut KiwiUI<'_>, mw: i32, mh: i32, title: &str) -> (Rect, bool) {
    ui.modal_blocking = false;
    ui.draw_dim_overlay();
    let fb_w = ui.buf.width as i32;
    let fb_h = ui.buf.height as i32;
    let win = Rect::new((fb_w - mw) / 2, ((fb_h - mh) / 2).max(2), mw, mh);
    ui.panel(win);
    let title_r = Rect::new(win.x + 2, win.y + 2, win.w - 4, 16);
    ui.titlebar(title_r, title);
    let close = Rect::new(title_r.right() - 15, title_r.y + 1, 14, 14);
    let closed = ui.button(close, "", Some(IconKind::Close), false, true, Some("Close"))
        || ui.input.key_pressed(SimpleKey::Escape);
    (win, closed)
}

#[derive(Clone, Debug, Default)]
pub struct TerrainModalState {
    pub open: bool,
    pub terrain: usize,
    /// Index into TERRAIN_LAYOUT.
    slot: usize,
}

impl TerrainModalState {
    pub fn open_terrain(&mut self, t: usize) {
        *self = Self { open: true, terrain: t, slot: 0 };
    }
}

/// Set up a terrain: which tile goes with which connected sides.
pub fn show_terrain_modal(ui: &mut KiwiUI<'_>, shared: &SharedStudioState, st: &mut TerrainModalState) {
    use crate::canvas::tilemap::{mask_label, SIDE_E, SIDE_N, SIDE_S, SIDE_W, TERRAIN_LAYOUT};
    if !st.open {
        return;
    }
    let ts = {
        let g = shared.lock().expect("studio state lock");
        match &g.doc.tileset {
            Some(ts) if st.terrain < ts.terrains.len() => ts.clone(),
            _ => {
                st.open = false;
                return;
            }
        }
    };
    let terrain = &ts.terrains[st.terrain];
    let slot = 26;
    let pick_w = 6 * 18 - 2;
    let pick_rows = ((ts.tiles.len() as i32 + 5) / 6).clamp(4, 10);
    let body_h = (4 * (slot + 2)).max(pick_rows * 18);
    let (mw, mh) = (8 + 4 * (slot + 2) + 10 + pick_w + 8, 20 + 6 + body_h + 8 + GLYPH_H * 2 + 6 + 26);
    let (win, closed) = modal_window(ui, mw, mh, &format!("TERRAIN: {}", terrain.name));
    if closed {
        st.open = false;
        return;
    }
    let top = win.y + 26;
    let mut assign: Option<(usize, u32)> = None;
    for (i, &mask) in TERRAIN_LAYOUT.iter().enumerate() {
        let r = Rect::new(win.x + 8 + (i as i32 % 4) * (slot + 2), top + (i as i32 / 4) * (slot + 2), slot, slot);
        ui.sunken(r);
        let id = terrain.tiles[mask as usize];
        if let Some(px) = ts.tile(id) {
            draw_tile(ui, r.inset(1), &ts, px);
        }
        // Gold ticks on the sides that connect to the same terrain.
        let gold = ui.theme().accent;
        let mid = |a: i32, len: i32| a + (len - 6) / 2;
        if mask & SIDE_N != 0 { ui.buf.fill_rect(Rect::new(mid(r.x, r.w), r.y, 6, 2), gold); }
        if mask & SIDE_S != 0 { ui.buf.fill_rect(Rect::new(mid(r.x, r.w), r.bottom() - 2, 6, 2), gold); }
        if mask & SIDE_W != 0 { ui.buf.fill_rect(Rect::new(r.x, mid(r.y, r.h), 2, 6), gold); }
        if mask & SIDE_E != 0 { ui.buf.fill_rect(Rect::new(r.right() - 2, mid(r.y, r.h), 2, 6), gold); }
        if i == st.slot {
            ui.buf.stroke_rect(Rect::new(r.x - 1, r.y - 1, r.w + 2, r.h + 2), RgbaColor::WHITE);
        }
        if ui.hovered(r) {
            ui.set_tooltip(format!("Connects: {}\nRMB: clear", mask_label(mask)));
            if ui.input.left_pressed {
                st.slot = i;
            } else if ui.input.right_pressed {
                assign = Some((i, 0));
            }
        }
    }
    let pick_area = Rect::new(win.x + 8 + 4 * (slot + 2) + 10, top, pick_w, body_h);
    let used: Vec<u32> = terrain.tiles.iter().copied().filter(|t| *t != 0).collect();
    if let Some(id) = tile_picker(ui, pick_area, &ts, &used) {
        assign = Some((st.slot, id));
    }
    let hy = top + body_h + 8;
    let th = ui.theme();
    ui.buf.draw_text(win.x + 8, hy, "Pick a slot, then its tile. Gold marks", th.text_dim);
    ui.buf.draw_text(win.x + 8, hy + GLYPH_H + 2, "show the sides that touch the same terrain.", th.text_dim);

    if let Some((i, id)) = assign {
        let mut guard = shared.lock().expect("studio state lock");
        let g = &mut *guard;
        let snap = g.doc.clone();
        if let Some(t) = g.doc.tileset.as_mut().and_then(|ts| ts.terrains.get_mut(st.terrain)) {
            t.tiles[TERRAIN_LAYOUT[i] as usize] = id;
            g.history.push(snap);
            g.revision += 1;
            if id != 0 {
                // Move on to the next empty slot.
                let tiles = t.tiles;
                st.slot = (1..=16).map(|k| (i + k) % 16).find(|&k| tiles[TERRAIN_LAYOUT[k] as usize] == 0).unwrap_or(i);
            }
        }
    }

    let by = win.bottom() - 22;
    if ui.button(Rect::new(win.x + 8, by, 60, 16), "Delete", Some(IconKind::Trash), false, true, Some("Delete this terrain (tiles stay)")) {
        let mut g = shared.lock().expect("studio state lock");
        let snap = g.doc.clone();
        if let Some(ts) = g.doc.tileset.as_mut() {
            ts.terrains.remove(st.terrain);
            g.history.push(snap);
            g.active_terrain = None;
            g.revision += 1;
        }
        st.open = false;
        return;
    }
    if ui.button(Rect::new(win.right() - 68, by, 60, 16), "Done", None, true, true, None) || ui.input.key_pressed(SimpleKey::Enter) {
        st.open = false;
    }
}

#[derive(Clone, Debug, Default)]
pub struct AnimModalState {
    pub open: bool,
    pub tile: u32,
}

impl AnimModalState {
    pub fn open_tile(&mut self, id: u32) {
        self.open = id > 0;
        self.tile = id;
    }
}

/// Animate a tile: the frames it cycles through and how fast.
pub fn show_anim_modal(ui: &mut KiwiUI<'_>, shared: &SharedStudioState, st: &mut AnimModalState) {
    if !st.open {
        return;
    }
    let ts = {
        let g = shared.lock().expect("studio state lock");
        match &g.doc.tileset {
            Some(ts) if st.tile >= 1 && st.tile as usize <= ts.tiles.len() => ts.clone(),
            _ => {
                st.open = false;
                return;
            }
        }
    };
    let (frames, ms) = match ts.anim(st.tile) {
        Some(a) => (a.frames.clone(), a.ms),
        None => (vec![st.tile], 200),
    };
    let pick_w = 10 * 18 - 2;
    let pick_rows = ((ts.tiles.len() as i32 + 9) / 10).clamp(2, 8);
    let mw = (pick_w + 16).max(measure_text("Click tiles to add frames. RMB a frame to remove.") + 18);
    let mh = 20 + 6 + 40 + 8 + 20 + 8 + pick_rows * 18 + 6 + GLYPH_H + 6 + 26;
    let (win, closed) = modal_window(ui, mw, mh, &format!("ANIMATE TILE {}", st.tile));
    if closed {
        st.open = false;
        return;
    }
    let left = win.x + 8;
    let mut y = win.y + 26;

    // Live preview + frame strip
    let t = ui.start_time.elapsed().as_millis() as u64;
    let shown = frames[((t / ms.max(1) as u64) % frames.len() as u64) as usize];
    let prev_r = Rect::new(left, y, 40, 40);
    ui.sunken(prev_r);
    if let Some(px) = ts.tile(shown) {
        draw_tile(ui, prev_r.inset(2), &ts, px);
    }
    let mut next = frames.clone();
    let mut changed = false;
    for (i, f) in frames.iter().enumerate() {
        let r = Rect::new(left + 48 + i as i32 * 22, y + 10, 20, 20);
        if r.right() > win.right() - 8 {
            break;
        }
        if let Some(px) = ts.tile(*f) {
            draw_tile(ui, r, &ts, px);
        }
        if *f == shown {
            ui.buf.stroke_rect(Rect::new(r.x - 1, r.y - 1, r.w + 2, r.h + 2), ui.theme().accent);
        }
        if ui.hovered(r) {
            ui.set_tooltip(format!("Frame {}: tile {}\nRMB: remove", i + 1, f));
            if ui.input.right_pressed && frames.len() > 1 {
                next.remove(i);
                changed = true;
            }
        }
    }
    y += 48;

    // Speed
    let th = ui.theme();
    ui.buf.draw_text(left, y + 4, "Speed", th.text);
    let mut new_ms = ms;
    if ui.button(Rect::new(left + 36, y, 15, 15), "-", None, false, ms > 50, None) {
        new_ms = ms.saturating_sub(50).max(50);
    }
    let label = format!("{} ms", ms);
    ui.buf.draw_text(left + 56, y + 4, &label, th.text);
    if ui.button(Rect::new(left + 56 + measure_text("0000 ms") + 4, y, 15, 15), "+", None, false, ms < 2000, None) {
        new_ms = (ms + 50).min(2000);
    }
    y += 28;

    // Click tiles to add frames
    if let Some(id) = tile_picker(ui, Rect::new(left, y, pick_w, pick_rows * 18), &ts, &frames) {
        next.push(id);
        changed = true;
    }
    y += pick_rows * 18 + 6;
    ui.buf.draw_text(left, y, "Click tiles to add frames. RMB a frame to remove.", th.text_dim);

    let by = win.bottom() - 22;
    let clear = ui.button(Rect::new(left, by, 60, 16), "Clear", None, false, ts.anim(st.tile).is_some(), Some("Stop animating this tile"));
    if changed || new_ms != ms || clear {
        let mut g = shared.lock().expect("studio state lock");
        let snap = g.doc.clone();
        let frames = if clear || next.len() <= 1 && next.first() == Some(&st.tile) { Vec::new() } else { next };
        if g.doc.set_tile_anim(st.tile, frames, new_ms).is_ok() {
            g.history.push(snap);
            g.revision += 1;
        }
    }
    if ui.button(Rect::new(win.right() - 68, by, 60, 16), "Done", None, true, true, None) || ui.input.key_pressed(SimpleKey::Enter) {
        st.open = false;
    }
}
