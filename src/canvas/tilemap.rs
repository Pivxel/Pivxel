//! Tilemaps: one tileset per sprite, plus tilemap layers whose cells point at
//! tiles. A tilemap layer still keeps its `pixels`, rendered from the cells,
//! so compositing, onion skin, previews and every exporter work unchanged.

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

use super::document::CanvasDocument;
use super::layer::{Frame, Layer};
use super::palette::RgbaColor;

pub const MIN_TILE: u32 = 2;
pub const MAX_TILE: u32 = 64;
pub const MAX_TILES: usize = 1024;

/// Cell flags, the same bits Tiled uses, so maps export as-is.
pub const FLIP_H: u32 = 0x8000_0000;
pub const FLIP_V: u32 = 0x4000_0000;
/// Swap x and y (applied first). Only valid for square tiles.
pub const FLIP_D: u32 = 0x2000_0000;
pub const FLAGS: u32 = FLIP_H | FLIP_V | FLIP_D;

pub fn tile_id(cell: u32) -> u32 {
    cell & !FLAGS
}

/// Where displayed pixel (x, y) of a flipped/rotated tile comes from.
pub fn src_pixel(flags: u32, x: u32, y: u32, tw: u32, th: u32) -> (u32, u32) {
    let (mut x, mut y) = (x, y);
    if flags & FLIP_V != 0 {
        y = th - 1 - y;
    }
    if flags & FLIP_H != 0 {
        x = tw - 1 - x;
    }
    if flags & FLIP_D != 0 && tw == th {
        std::mem::swap(&mut x, &mut y);
    }
    (x, y)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TileOp {
    FlipH,
    FlipV,
    RotateCw,
}

/// Apply a flip or a 90° turn to a cell's current orientation flags.
pub fn transform_flags(flags: u32, op: TileOp, square: bool) -> u32 {
    if op == TileOp::RotateCw && !square {
        return flags;
    }
    let n = 3;
    let want = |x: u32, y: u32| {
        let (x, y) = match op {
            TileOp::FlipH => (n - 1 - x, y),
            TileOp::FlipV => (x, n - 1 - y),
            TileOp::RotateCw => (y, n - 1 - x),
        };
        src_pixel(flags, x, y, n, n)
    };
    (0..8u32)
        .map(|i| (if i & 1 != 0 { FLIP_H } else { 0 }) | (if i & 2 != 0 { FLIP_V } else { 0 }) | (if i & 4 != 0 { FLIP_D } else { 0 }))
        .filter(|f| square || f & FLIP_D == 0)
        .find(|&f| (0..n).all(|y| (0..n).all(|x| src_pixel(f, x, y, n, n) == want(x, y))))
        .unwrap_or(flags)
}

/// Terrain sides, as bits of a 16-tile "match sides" set.
pub const SIDE_N: u8 = 1;
pub const SIDE_E: u8 = 2;
pub const SIDE_S: u8 = 4;
pub const SIDE_W: u8 = 8;

/// The usual 4x4 sheet layout of a 16-tile terrain (row-major masks).
pub const TERRAIN_LAYOUT: [u8; 16] = [4, 6, 14, 12, 5, 7, 15, 13, 1, 3, 11, 9, 0, 2, 10, 8];

pub fn mask_label(mask: u8) -> String {
    let s: String = [(SIDE_N, 'N'), (SIDE_E, 'E'), (SIDE_S, 'S'), (SIDE_W, 'W')]
        .iter()
        .filter(|(b, _)| mask & b != 0)
        .map(|(_, c)| *c)
        .collect();
    if s.is_empty() { "none".into() } else { s }
}

pub fn parse_mask(s: &str) -> Option<u8> {
    let s = s.trim().to_ascii_uppercase();
    if s == "NONE" || s == "0" || s.is_empty() {
        return Some(0);
    }
    s.chars().try_fold(0u8, |m, c| match c {
        'N' => Some(m | SIDE_N),
        'E' => Some(m | SIDE_E),
        'S' => Some(m | SIDE_S),
        'W' => Some(m | SIDE_W),
        _ => None,
    })
}

/// Auto-tiling: which tile to use for each combination of matching sides.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Terrain {
    pub name: String,
    /// Indexed by side mask; 0 = not drawn yet.
    pub tiles: [u32; 16],
}

impl Terrain {
    pub fn new(name: impl Into<String>) -> Self {
        Self { name: name.into(), tiles: [0; 16] }
    }

    pub fn contains(&self, id: u32) -> bool {
        id != 0 && self.tiles.contains(&id)
    }

    /// The tile for these sides, or the closest one that exists.
    pub fn pick(&self, mask: u8) -> Option<u32> {
        if self.tiles[mask as usize] != 0 {
            return Some(self.tiles[mask as usize]);
        }
        (0..16u8)
            .filter(|m| self.tiles[*m as usize] != 0)
            .min_by_key(|m| ((m ^ mask).count_ones(), (*m != 15) as u8))
            .map(|m| self.tiles[m as usize])
    }
}

/// An animated tile cycles through `frames` (tile ids) every `ms` milliseconds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TileAnim {
    pub tile: u32,
    pub frames: Vec<u32>,
    pub ms: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tileset {
    pub tile_w: u32,
    pub tile_h: u32,
    /// Tile `id` is `tiles[id - 1]`; id 0 is the empty cell.
    pub tiles: Vec<Vec<RgbaColor>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub terrains: Vec<Terrain>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub anims: Vec<TileAnim>,
}

impl Tileset {
    pub fn new(tile_w: u32, tile_h: u32) -> Self {
        Self { tile_w, tile_h, tiles: Vec::new(), terrains: Vec::new(), anims: Vec::new() }
    }

    pub fn square(&self) -> bool {
        self.tile_w == self.tile_h
    }

    pub fn anim(&self, id: u32) -> Option<&TileAnim> {
        self.anims.iter().find(|a| a.tile == id && !a.frames.is_empty())
    }

    /// Tile shown for `id` at time `t_ms` (itself when not animated).
    pub fn frame_at(&self, id: u32, t_ms: u64) -> u32 {
        match self.anim(id) {
            Some(a) => a.frames[((t_ms / a.ms.max(1) as u64) % a.frames.len() as u64) as usize],
            None => id,
        }
    }

    /// Changes whenever any animated tile switches frame.
    pub fn anim_key(&self, t_ms: u64) -> Vec<u32> {
        self.anims.iter().map(|a| self.frame_at(a.tile, t_ms)).collect()
    }

    pub fn terrain_of(&self, cell: u32) -> Option<usize> {
        let id = tile_id(cell);
        self.terrains.iter().position(|t| t.contains(id))
    }

    pub fn tile_len(&self) -> usize {
        (self.tile_w * self.tile_h) as usize
    }

    pub fn blank(&self) -> Vec<RgbaColor> {
        vec![RgbaColor::TRANSPARENT; self.tile_len()]
    }

    pub fn tile(&self, id: u32) -> Option<&[RgbaColor]> {
        if id == 0 {
            return None;
        }
        self.tiles.get(id as usize - 1).map(|t| t.as_slice())
    }

    pub fn add(&mut self, pixels: Vec<RgbaColor>) -> Result<u32, String> {
        if pixels.len() != self.tile_len() {
            return Err(format!("A tile needs {} pixels, got {}", self.tile_len(), pixels.len()));
        }
        if self.tiles.len() >= MAX_TILES {
            return Err(format!("A tileset holds at most {} tiles", MAX_TILES));
        }
        self.tiles.push(pixels);
        Ok(self.tiles.len() as u32)
    }

    /// The id of an identical tile, adding it if new. Fully transparent → 0.
    pub fn find_or_add(&mut self, pixels: Vec<RgbaColor>) -> Result<u32, String> {
        if pixels.iter().all(|p| p.a == 0) {
            return Ok(0);
        }
        if let Some(i) = self.tiles.iter().position(|t| *t == pixels) {
            return Ok(i as u32 + 1);
        }
        self.add(pixels)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TileGrid {
    pub cols: u32,
    pub rows: u32,
    /// Row-major tile ids, 0 = empty.
    pub cells: Vec<u32>,
}

impl TileGrid {
    pub fn new(cols: u32, rows: u32) -> Self {
        Self { cols, rows, cells: vec![0; (cols * rows) as usize] }
    }

    pub fn for_canvas(width: u32, height: u32, ts: &Tileset) -> Self {
        Self::new(width.div_ceil(ts.tile_w), height.div_ceil(ts.tile_h))
    }

    pub fn get(&self, c: i32, r: i32) -> Option<u32> {
        if c < 0 || r < 0 || c >= self.cols as i32 || r >= self.rows as i32 {
            return None;
        }
        Some(self.cells[(r as u32 * self.cols + c as u32) as usize])
    }

    fn resize(&mut self, cols: u32, rows: u32) {
        let mut next = vec![0; (cols * rows) as usize];
        for r in 0..rows.min(self.rows) {
            for c in 0..cols.min(self.cols) {
                next[(r * cols + c) as usize] = self.cells[(r * self.cols + c) as usize];
            }
        }
        *self = Self { cols, rows, cells: next };
    }
}

pub fn validate_tile_size(w: u32, h: u32) -> Result<(), String> {
    if !(MIN_TILE..=MAX_TILE).contains(&w) || !(MIN_TILE..=MAX_TILE).contains(&h) {
        return Err(format!("Tile size {}x{} must be {}..={}", w, h, MIN_TILE, MAX_TILE));
    }
    Ok(())
}

/// Draw the tile layer's cells into `out`. Only the cell in `only` is redrawn
/// when given; with `t_ms`, animated tiles show their frame at that time.
fn render_cells(
    grid: &TileGrid,
    out: &mut [RgbaColor],
    ts: &Tileset,
    width: u32,
    height: u32,
    only: Option<(u32, u32)>,
    t_ms: Option<u64>,
) {
    let (tw, th) = (ts.tile_w, ts.tile_h);
    let cells: Vec<(u32, u32)> = match only {
        Some(c) => vec![c],
        None => (0..grid.rows).flat_map(|r| (0..grid.cols).map(move |c| (c, r))).collect(),
    };
    for (c, r) in cells {
        let cell = grid.cells[(r * grid.cols + c) as usize];
        let mut id = tile_id(cell);
        if let Some(t) = t_ms {
            id = ts.frame_at(id, t);
        }
        let flags = cell & FLAGS;
        let tile = ts.tile(id);
        for ty in 0..th {
            let y = r * th + ty;
            if y >= height {
                break;
            }
            for tx in 0..tw {
                let x = c * tw + tx;
                if x >= width {
                    break;
                }
                out[(y * width + x) as usize] = tile.map_or(RgbaColor::TRANSPARENT, |t| {
                    let (sx, sy) = src_pixel(flags, tx, ty, tw, th);
                    t[(sy * tw + sx) as usize]
                });
            }
        }
    }
}

fn render_layer(layer: &mut Layer, ts: &Tileset, width: u32, height: u32, only: Option<(u32, u32)>) {
    let Some(grid) = layer.tiles.as_ref() else { return };
    render_cells(grid, &mut layer.pixels, ts, width, height, only, None);
}

impl CanvasDocument {
    pub fn is_tile_layer(&self) -> bool {
        self.active_layer_ref().tiles.is_some()
    }

    /// Redraw every tilemap layer in every frame from its cells.
    pub fn render_tilemaps(&mut self) {
        let Some(ts) = self.tileset.as_ref() else { return };
        let (w, h) = (self.width, self.height);
        for frame in &mut self.frames {
            for layer in &mut frame.layers {
                render_layer(layer, ts, w, h, None);
            }
        }
    }

    /// Cell under a canvas pixel on the active tile layer: (col, row, tile id).
    pub fn tile_at(&self, x: i32, y: i32) -> Option<(i32, i32, u32)> {
        let ts = self.tileset.as_ref()?;
        let grid = self.active_layer_ref().tiles.as_ref()?;
        if x < 0 || y < 0 {
            return None;
        }
        let (c, r) = (x / ts.tile_w as i32, y / ts.tile_h as i32);
        grid.get(c, r).map(|id| (c, r, id))
    }

    /// Put a tile in a cell of the active tile layer. Returns true if it changed.
    pub fn set_tile(&mut self, c: i32, r: i32, id: u32) -> bool {
        let Some(ts) = self.tileset.as_ref() else { return false };
        if tile_id(id) as usize > ts.tiles.len() || (id & FLIP_D != 0 && !ts.square()) {
            return false;
        }
        let id = if tile_id(id) == 0 { 0 } else { id };
        let (w, h) = (self.width, self.height);
        let (f, l) = (self.active_frame, self.active_layer);
        let ts = self.tileset.take().expect("checked above");
        let layer = &mut self.frames[f].layers[l];
        let changed = match layer.tiles.as_mut() {
            Some(g) if g.get(c, r).is_some_and(|old| old != id) => {
                let i = (r as u32 * g.cols + c as u32) as usize;
                g.cells[i] = id;
                render_layer(layer, &ts, w, h, Some((c as u32, r as u32)));
                true
            }
            _ => false,
        };
        self.tileset = Some(ts);
        changed
    }

    /// Like `composite_frame`, but animated tiles show their frame at `t_ms`.
    pub fn composite_frame_at(&self, frame_idx: usize, t_ms: u64) -> Result<Vec<RgbaColor>, String> {
        let Some(ts) = self.tileset.as_ref().filter(|t| !t.anims.is_empty()) else {
            return self.composite_frame(frame_idx);
        };
        let frame = self.frames.get(frame_idx).ok_or("Frame out of range")?;
        let mut out = vec![RgbaColor::TRANSPARENT; (self.width * self.height) as usize];
        let mut buf = Vec::new();
        for layer in frame.layers.iter().filter(|l| l.visible) {
            let px: &[RgbaColor] = match &layer.tiles {
                Some(grid) => {
                    buf.clone_from(&layer.pixels);
                    render_cells(grid, &mut buf, ts, self.width, self.height, None, Some(t_ms));
                    &buf
                }
                None => &layer.pixels,
            };
            for (dst, &src) in out.iter_mut().zip(px) {
                *dst = super::blend::blend_pixel(*dst, super::layer::with_opacity(src, layer.opacity), layer.blend);
            }
        }
        Ok(out)
    }

    /// Change one cell's orientation on the active layer. Returns true if it changed.
    pub fn transform_tile(&mut self, c: i32, r: i32, op: TileOp) -> bool {
        let Some(ts) = self.tileset.as_ref() else { return false };
        let square = ts.square();
        let Some(cell) = self.active_layer_ref().tiles.as_ref().and_then(|g| g.get(c, r)) else { return false };
        if tile_id(cell) == 0 {
            return false;
        }
        let next = tile_id(cell) | transform_flags(cell & FLAGS, op, square);
        self.set_tile(c, r, next)
    }

    // ---------- terrains (auto-tiling) ----------

    fn terrain_member(&self, c: i32, r: i32, t: usize) -> bool {
        let Some(grid) = self.active_layer_ref().tiles.as_ref() else { return false };
        match grid.get(c, r) {
            // Past the map edge counts as connected, so borders don't sprout edges.
            None => true,
            Some(cell) => self.tileset.as_ref().is_some_and(|ts| ts.terrains[t].contains(tile_id(cell))),
        }
    }

    /// Pick the right edge/corner tile for a terrain cell from its neighbours.
    fn refresh_terrain_cell(&mut self, c: i32, r: i32) -> bool {
        let Some(grid) = self.active_layer_ref().tiles.as_ref() else { return false };
        let Some(cell) = grid.get(c, r) else { return false };
        let Some(t) = self.tileset.as_ref().and_then(|ts| ts.terrain_of(cell)) else { return false };
        let mut mask = 0u8;
        for (dc, dr, bit) in [(0, -1, SIDE_N), (1, 0, SIDE_E), (0, 1, SIDE_S), (-1, 0, SIDE_W)] {
            if self.terrain_member(c + dc, r + dr, t) {
                mask |= bit;
            }
        }
        match self.tileset.as_ref().and_then(|ts| ts.terrains[t].pick(mask)) {
            Some(id) => self.set_tile(c, r, id),
            None => false,
        }
    }

    /// Paint (Some) or erase (None) a terrain cell and fix up its neighbours.
    pub fn paint_terrain(&mut self, c: i32, r: i32, terrain: Option<usize>) -> bool {
        let Some(ts) = self.tileset.as_ref() else { return false };
        let id = match terrain {
            Some(t) => match ts.terrains.get(t).and_then(|tr| {
                let cur = self.active_layer_ref().tiles.as_ref().and_then(|g| g.get(c, r));
                // Already this terrain: leave it, neighbours decide its shape.
                if cur.is_some_and(|cell| tr.contains(tile_id(cell))) { Some(tile_id(cur.unwrap_or(0))) } else { tr.pick(15) }
            }) {
                Some(id) => id,
                None => return false,
            },
            None => 0,
        };
        let mut changed = self.set_tile(c, r, id);
        for (dc, dr) in [(0, 0), (0, -1), (1, 0), (0, 1), (-1, 0)] {
            changed |= self.refresh_terrain_cell(c + dc, r + dr);
        }
        changed
    }

    /// Cells connected to (c, r) holding the same value (for Bucket).
    pub fn fill_region(&self, c: i32, r: i32) -> Vec<(i32, i32)> {
        let Some(grid) = self.active_layer_ref().tiles.as_ref() else { return Vec::new() };
        let Some(target) = grid.get(c, r) else { return Vec::new() };
        let (cols, rows) = (grid.cols as i32, grid.rows as i32);
        let mut seen = vec![false; (cols * rows) as usize];
        let mut queue = VecDeque::from([(c, r)]);
        let mut out = Vec::new();
        seen[(r * cols + c) as usize] = true;
        while let Some((x, y)) = queue.pop_front() {
            out.push((x, y));
            for (nx, ny) in [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)] {
                if nx < 0 || ny < 0 || nx >= cols || ny >= rows || seen[(ny * cols + nx) as usize] {
                    continue;
                }
                if grid.cells[(ny * cols + nx) as usize] == target {
                    seen[(ny * cols + nx) as usize] = true;
                    queue.push_back((nx, ny));
                }
            }
        }
        out
    }

    /// Add a terrain; returns its index.
    pub fn add_terrain(&mut self, name: &str) -> Result<usize, String> {
        let ts = self.tileset.as_mut().ok_or("This sprite has no tileset")?;
        let name = if name.trim().is_empty() { format!("Terrain {}", ts.terrains.len() + 1) } else { name.trim().to_string() };
        ts.terrains.push(Terrain::new(name));
        Ok(ts.terrains.len() - 1)
    }

    /// Animate a tile (empty `frames` removes the animation).
    pub fn set_tile_anim(&mut self, id: u32, frames: Vec<u32>, ms: u32) -> Result<(), String> {
        let ts = self.tileset.as_mut().ok_or("This sprite has no tileset")?;
        let n = ts.tiles.len() as u32;
        if id == 0 || id > n || frames.iter().any(|f| *f == 0 || *f > n) {
            return Err(format!("Tile ids must be 1..={}", n));
        }
        ts.anims.retain(|a| a.tile != id);
        if !frames.is_empty() {
            ts.anims.push(TileAnim { tile: id, frames, ms: ms.clamp(20, 5000) });
        }
        Ok(())
    }

    /// Flood-fill connected cells of the same tile. Returns cells changed.
    pub fn fill_tiles(&mut self, c: i32, r: i32, id: u32) -> u32 {
        self.fill_region(c, r).into_iter().filter(|&(x, y)| self.set_tile(x, y, id)).count() as u32
    }

    /// Fill a rectangle of cells (inclusive corners). Returns cells changed.
    pub fn fill_tile_rect(&mut self, c0: i32, r0: i32, c1: i32, r1: i32, id: u32) -> u32 {
        let mut n = 0;
        for r in r0.min(r1)..=r0.max(r1) {
            for c in c0.min(c1)..=c0.max(c1) {
                n += self.set_tile(c, r, id) as u32;
            }
        }
        n
    }

    /// Make sure the sprite has a tileset with this tile size.
    fn ensure_tileset(&mut self, tile_w: u32, tile_h: u32) -> Result<(), String> {
        validate_tile_size(tile_w, tile_h)?;
        match &self.tileset {
            Some(ts) if (ts.tile_w, ts.tile_h) != (tile_w, tile_h) => Err(format!(
                "This sprite's tileset uses {}x{} tiles",
                ts.tile_w, ts.tile_h
            )),
            Some(_) => Ok(()),
            None => {
                self.tileset = Some(Tileset::new(tile_w, tile_h));
                Ok(())
            }
        }
    }

    /// Add an empty tilemap layer on top and select it.
    pub fn add_tilemap_layer(&mut self, name: &str, tile_w: u32, tile_h: u32) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Layer name cannot be empty".into());
        }
        if self.frames[0].layers.iter().any(|l| l.name == name) {
            return Err(format!("Layer '{}' already exists", name));
        }
        self.ensure_tileset(tile_w, tile_h)?;
        let ts = self.tileset.as_ref().expect("just ensured");
        let grid = TileGrid::for_canvas(self.width, self.height, ts);
        for frame in &mut self.frames {
            let mut layer = Layer::new(name, self.width, self.height, RgbaColor::TRANSPARENT);
            layer.tiles = Some(grid.clone());
            frame.layers.push(layer);
        }
        self.active_layer = self.frames[0].layers.len() - 1;
        Ok(())
    }

    /// Chop a pixel layer into tiles (duplicates share one tile) and turn it
    /// into a tilemap layer. Returns how many new tiles were added.
    pub fn convert_to_tilemap(&mut self, idx: usize, tile_w: u32, tile_h: u32) -> Result<u32, String> {
        if idx >= self.frames[0].layers.len() {
            return Err(format!("Layer index {} out of range", idx));
        }
        if self.frames[0].layers[idx].tiles.is_some() {
            return Err("That layer is already a tilemap".into());
        }
        self.ensure_tileset(tile_w, tile_h)?;
        let mut ts = self.tileset.take().expect("just ensured");
        let before = ts.tiles.len();
        let (w, h) = (self.width, self.height);
        let mut result = Ok(());
        for frame in &mut self.frames {
            let layer = &mut frame.layers[idx];
            let mut grid = TileGrid::for_canvas(w, h, &ts);
            for r in 0..grid.rows {
                for c in 0..grid.cols {
                    let mut px = ts.blank();
                    for ty in 0..tile_h {
                        for tx in 0..tile_w {
                            let (x, y) = (c * tile_w + tx, r * tile_h + ty);
                            if x < w && y < h {
                                px[(ty * tile_w + tx) as usize] = layer.pixels[(y * w + x) as usize];
                            }
                        }
                    }
                    match ts.find_or_add(px) {
                        Ok(id) => grid.cells[(r * grid.cols + c) as usize] = id,
                        Err(e) => result = Err(e),
                    }
                }
            }
            layer.tiles = Some(grid);
        }
        let added = (ts.tiles.len() - before) as u32;
        self.tileset = Some(ts);
        result?;
        self.render_tilemaps();
        Ok(added)
    }

    /// Replace a tile's pixels; every cell using it updates.
    pub fn set_tile_pixels(&mut self, id: u32, pixels: Vec<RgbaColor>) -> Result<(), String> {
        let ts = self.tileset.as_mut().ok_or("This sprite has no tileset")?;
        if pixels.len() != ts.tile_len() {
            return Err(format!("A tile needs {} pixels", ts.tile_len()));
        }
        let slot = ts
            .tiles
            .get_mut((id as usize).wrapping_sub(1))
            .ok_or_else(|| format!("Tile {} does not exist", id))?;
        *slot = pixels;
        self.render_tilemaps();
        Ok(())
    }

    /// Append a tile (blank when `pixels` is None). Returns its id.
    pub fn add_tile(&mut self, pixels: Option<Vec<RgbaColor>>) -> Result<u32, String> {
        let ts = self.tileset.as_mut().ok_or("This sprite has no tileset")?;
        let px = pixels.unwrap_or_else(|| ts.blank());
        ts.add(px)
    }

    /// Remove a tile; cells that used it become empty and later ids shift down.
    pub fn delete_tile(&mut self, id: u32) -> Result<(), String> {
        let ts = self.tileset.as_mut().ok_or("This sprite has no tileset")?;
        if id == 0 || id as usize > ts.tiles.len() {
            return Err(format!("Tile {} does not exist", id));
        }
        ts.tiles.remove(id as usize - 1);
        let shift = |t: u32| if t == id { 0 } else if t > id { t - 1 } else { t };
        for tr in ts.terrains.iter_mut() {
            for t in tr.tiles.iter_mut() {
                *t = shift(*t);
            }
        }
        for a in ts.anims.iter_mut() {
            a.tile = shift(a.tile);
            a.frames = a.frames.iter().map(|&f| shift(f)).filter(|&f| f != 0).collect();
        }
        ts.anims.retain(|a| a.tile != 0 && !a.frames.is_empty());
        for frame in &mut self.frames {
            for grid in frame.layers.iter_mut().filter_map(|l| l.tiles.as_mut()) {
                for cell in grid.cells.iter_mut() {
                    let t = tile_id(*cell);
                    if t == id {
                        *cell = 0;
                    } else if t > id {
                        *cell -= 1;
                    }
                }
            }
        }
        self.render_tilemaps();
        Ok(())
    }

    /// After a canvas resize: grow or shrink the grids and redraw.
    pub(super) fn fit_tile_grids(&mut self) {
        let Some(ts) = self.tileset.as_ref() else { return };
        let (cols, rows) = (self.width.div_ceil(ts.tile_w), self.height.div_ceil(ts.tile_h));
        for frame in &mut self.frames {
            for grid in frame.layers.iter_mut().filter_map(|l| l.tiles.as_mut()) {
                grid.resize(cols, rows);
            }
        }
        self.render_tilemaps();
    }

    /// Loading: drop grids that don't fit, then redraw from the cells.
    pub fn normalize_tilemaps(&mut self) {
        let Some(ts) = self.tileset.as_ref() else {
            for layer in self.frames.iter_mut().flat_map(|f: &mut Frame| f.layers.iter_mut()) {
                layer.tiles = None;
            }
            return;
        };
        let count = ts.tiles.len() as u32;
        let bad = ts.tiles.iter().any(|t| t.len() != ts.tile_len()) || validate_tile_size(ts.tile_w, ts.tile_h).is_err();
        let square = ts.square();
        if bad {
            self.tileset = None;
            return self.normalize_tilemaps();
        }
        let (cols, rows) = (self.width.div_ceil(ts.tile_w), self.height.div_ceil(ts.tile_h));
        for frame in &mut self.frames {
            for grid in frame.layers.iter_mut().filter_map(|l| l.tiles.as_mut()) {
                if grid.cells.len() != (grid.cols * grid.rows) as usize {
                    *grid = TileGrid::new(cols, rows);
                }
                grid.resize(cols, rows);
                for cell in grid.cells.iter_mut().filter(|c| tile_id(**c) > count) {
                    *cell = 0;
                }
                if !square {
                    for cell in grid.cells.iter_mut() {
                        *cell &= !FLIP_D;
                    }
                }
            }
        }
        self.render_tilemaps();
    }
}
