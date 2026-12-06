//! Tilemap tools: build a tileset and paint levels with it.

use std::collections::HashMap;
use std::path::Path;

use serde_json::{json, Map, Value};

use crate::canvas::{parse_hex_color, RgbaColor, SharedStudioState, StudioState};

use super::handlers::{opt_bool, req_non_negative_u32, req_str, tool_err, tool_ok, ToolCallResult};
use super::protocol::INVALID_PARAMS;

type ToolResult = Result<(ToolCallResult, bool), (i64, String)>;

pub(super) fn definitions() -> Vec<Value> {
    let int = json!({ "type": "integer" });
    let rows = json!({ "type": "array", "items": { "type": "string" } });
    vec![
        json!({
            "name": "create_tilemap",
            "description": "Start a tilemap: adds a tilemap layer (or, with convert=true, cuts the active pixel layer into tiles, merging repeats). A sprite has one tileset shared by all its tilemap layers. Draw tiles with draw_tile, then paint the level with set_tiles / fill_tiles. Canvas size = cells x tile size, so size the canvas first (create_canvas), e.g. 20x15 cells of 16px = 320x240.",
            "inputSchema": { "type": "object", "properties": {
                "tile_size": { "type": "integer", "minimum": 2, "maximum": 64, "description": "Tile width and height (default 16; ignored if the tileset exists)" },
                "tile_height": { "type": "integer", "minimum": 2, "maximum": 64, "description": "For non-square tiles" },
                "name": { "type": "string", "description": "Layer name (default 'Tilemap N')" },
                "convert": { "type": "boolean", "default": false }
            } }
        }),
        json!({
            "name": "draw_tile",
            "description": "Draw a tile from text rows (one char per pixel, like draw_map). Omit 'tile' to add a new tile; give an id to redraw it, and every cell using it updates. Unmapped chars, '.' and ' ' are transparent on a new tile and unchanged on an existing one. Returns the tile id to use in set_tiles.",
            "inputSchema": { "type": "object", "properties": {
                "tile": int,
                "rows": rows,
                "legend": { "type": "object", "additionalProperties": { "type": "string" }, "description": "char -> hex color" }
            }, "required": ["rows", "legend"] }
        }),
        json!({
            "name": "set_tiles",
            "description": "Paint cells of the active tilemap layer from text rows, one char per cell, starting at cell (x, y). 'legend' maps chars to tile ids (0 = empty). '.' and ' ' leave cells unchanged. Lay out a whole level in one call.",
            "inputSchema": { "type": "object", "properties": {
                "x": int, "y": int,
                "rows": rows,
                "legend": { "type": "object", "description": "char -> tile id, or a string with flips/turns: \"3h\" (flip x), \"3v\" (flip y), \"3r\" / \"3r180\" / \"3r270\" (rotate clockwise). e.g. {\"g\":1,\"c\":\"4r90\"}" },
                "layer": { "type": "string", "description": "Tilemap layer to select first" }
            }, "required": ["rows", "legend"] }
        }),
        json!({
            "name": "fill_tiles",
            "description": "Fill a rectangle of cells with one tile (0 clears). Coordinates are in cells, not pixels.",
            "inputSchema": { "type": "object", "properties": {
                "x": int, "y": int, "w": int, "h": int,
                "tile": int,
                "layer": { "type": "string" }
            }, "required": ["x", "y", "w", "h", "tile"] }
        }),
        json!({
            "name": "create_terrain",
            "description": "Auto-tiling: define a terrain from 16 tiles, keyed by which sides connect to the same terrain (letters N E S W, e.g. \"NESW\" = middle, \"ES\" = top-left corner, \"none\" = single island). Missing ones fall back to the closest. Then paint_terrain picks edges and corners automatically.",
            "inputSchema": { "type": "object", "properties": {
                "name": { "type": "string" },
                "tiles": { "type": "object", "additionalProperties": { "type": "integer" }, "description": "e.g. {\"NESW\":5,\"ES\":1,\"ESW\":2,\"SW\":3, ...}" }
            }, "required": ["tiles"] }
        }),
        json!({
            "name": "paint_terrain",
            "description": "Paint a terrain on the active tilemap layer from text rows starting at cell (x, y): # paints, - erases, anything else is skipped. Edges and corners are chosen automatically.",
            "inputSchema": { "type": "object", "properties": {
                "terrain": { "description": "Name or index (optional with one terrain)" },
                "x": int, "y": int,
                "rows": rows,
                "layer": { "type": "string" }
            }, "required": ["rows"] }
        }),
        json!({
            "name": "animate_tile",
            "description": "Animate a tile: every cell using it cycles through frames (tile ids, usually starting with itself) every ms milliseconds. Shown live in the editor and saved in .tmj exports. Empty frames removes the animation.",
            "inputSchema": { "type": "object", "properties": {
                "tile": int,
                "frames": { "type": "array", "items": int },
                "ms": { "type": "integer", "minimum": 20, "maximum": 5000, "default": 200 }
            }, "required": ["tile"] }
        }),
        json!({
            "name": "get_tilemap",
            "description": "Read the tileset size and the active tilemap layer's cells (rows of tile ids, 0 = empty).",
            "inputSchema": { "type": "object", "properties": { "layer": { "type": "string" } } }
        }),
        json!({
            "name": "export_tilemap",
            "description": "Export the tileset as a PNG and the current frame's tilemap layers as a Tiled map (.tmj JSON) that Godot, Unity, MonoGame and Tiled can load. The PNG is written next to the map with the same name.",
            "inputSchema": { "type": "object", "properties": {
                "path": { "type": "string", "description": "e.g. C:/game/level1.tmj" },
                "scale": { "type": "integer", "minimum": 1, "maximum": 8, "default": 1 }
            }, "required": ["path"] }
        }),
    ]
}

pub(super) fn dispatch(name: &str, args: &Map<String, Value>, state: &SharedStudioState) -> Option<ToolResult> {
    Some(match name {
        "create_tilemap" => create_tilemap(args, state),
        "draw_tile" => draw_tile(args, state),
        "set_tiles" => set_tiles(args, state),
        "fill_tiles" => fill_tiles(args, state),
        "get_tilemap" => get_tilemap(args, state),
        "export_tilemap" => export_tilemap(args, state),
        "create_terrain" => create_terrain(args, state),
        "paint_terrain" => paint_terrain(args, state),
        "animate_tile" => animate_tile(args, state),
        _ => return None,
    })
}

fn lock(state: &SharedStudioState) -> Result<std::sync::MutexGuard<'_, StudioState>, (i64, String)> {
    state.lock().map_err(|_| (INVALID_PARAMS, "StudioState lock poisoned".to_string()))
}

fn opt_u32(args: &Map<String, Value>, key: &str) -> Result<Option<u32>, (i64, String)> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(_) => req_non_negative_u32(args, key).map(Some),
    }
}

fn opt_i32(args: &Map<String, Value>, key: &str) -> Result<i32, (i64, String)> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(0),
        Some(v) => v
            .as_i64()
            .and_then(|n| i32::try_from(n).ok())
            .ok_or_else(|| (INVALID_PARAMS, format!("Parameter '{}' must be an integer", key))),
    }
}

fn rows_arg(args: &Map<String, Value>) -> Result<Vec<String>, (i64, String)> {
    args.get("rows")
        .and_then(|v| v.as_array())
        .ok_or_else(|| (INVALID_PARAMS, "Parameter 'rows' must be an array of strings".to_string()))?
        .iter()
        .map(|r| r.as_str().map(str::to_string))
        .collect::<Option<_>>()
        .ok_or_else(|| (INVALID_PARAMS, "Every entry of 'rows' must be a string".to_string()))
}

fn legend_chars<'a>(args: &'a Map<String, Value>) -> Result<Vec<(char, &'a Value)>, String> {
    let obj = args.get("legend").and_then(|v| v.as_object()).ok_or("Parameter 'legend' must be an object")?;
    obj.iter()
        .map(|(k, v)| {
            let mut c = k.chars();
            match (c.next(), c.next()) {
                (Some(ch), None) => Ok((ch, v)),
                _ => Err(format!("Legend key '{}' must be exactly one character", k)),
            }
        })
        .collect()
}

/// Select the named layer if given; fail unless the active layer is a tilemap.
fn tile_layer(g: &mut StudioState, args: &Map<String, Value>) -> Result<(), String> {
    if let Some(name) = args.get("layer").and_then(|v| v.as_str()) {
        let idx = g.doc.frames[0]
            .layers
            .iter()
            .position(|l| l.name == name)
            .ok_or_else(|| format!("Layer '{}' not found", name))?;
        g.doc.active_layer = idx;
    }
    if !g.doc.is_tile_layer() {
        return Err("The active layer is not a tilemap layer. Use create_tilemap first, or pass 'layer'.".into());
    }
    if g.doc.active_layer_ref().locked {
        return Err("The active layer is locked".into());
    }
    Ok(())
}

fn done(g: &mut StudioState, snap: crate::canvas::CanvasDocument, tool: &str, out: Value, changed: bool) -> ToolResult {
    if changed {
        g.history.push(snap);
        g.revision += 1;
        g.last_mcp_tool = Some(tool.to_string());
    }
    Ok((tool_ok(out.to_string()), changed))
}

fn create_tilemap(args: &Map<String, Value>, state: &SharedStudioState) -> ToolResult {
    let size = opt_u32(args, "tile_size")?.unwrap_or(16);
    let height = opt_u32(args, "tile_height")?.unwrap_or(size);
    let convert = opt_bool(args, "convert", false)?;
    let mut g = lock(state)?;
    let (tw, th) = g.doc.tileset.as_ref().map_or((size, height), |t| (t.tile_w, t.tile_h));
    let snap = g.doc.clone();
    let res = if convert {
        let idx = g.doc.active_layer;
        g.doc.convert_to_tilemap(idx, tw, th).map(|n| n as usize)
    } else {
        let name = match args.get("name").and_then(|v| v.as_str()) {
            Some(n) => n.to_string(),
            None => {
                let n = (1..).find(|i| !g.doc.frames[0].layers.iter().any(|l| l.name == format!("Tilemap {}", i))).unwrap_or(1);
                format!("Tilemap {}", n)
            }
        };
        g.doc.add_tilemap_layer(&name, tw, th).map(|_| 0)
    };
    match res {
        Ok(added) => {
            let grid = g.doc.active_layer_ref().tiles.clone().expect("tile layer");
            let out = json!({
                "layer": g.doc.active_layer_ref().name,
                "tile_size": [tw, th],
                "cells": [grid.cols, grid.rows],
                "tiles": g.doc.tileset.as_ref().map_or(0, |t| t.tiles.len()),
                "new_tiles": added
            });
            if g.active_tile == 0 {
                g.active_tile = 1;
            }
            done(&mut g, snap, "create_tilemap", out, true)
        }
        Err(e) => {
            g.doc = snap;
            Ok((tool_err(e), false))
        }
    }
}

fn draw_tile(args: &Map<String, Value>, state: &SharedStudioState) -> ToolResult {
    let rows = rows_arg(args)?;
    let id = opt_u32(args, "tile")?;
    let legend: HashMap<char, RgbaColor> = match legend_chars(args).and_then(|l| {
        l.into_iter()
            .map(|(ch, v)| {
                let hex = v.as_str().ok_or_else(|| format!("Legend value for '{}' must be a hex string", ch))?;
                parse_hex_color(hex).map(|c| (ch, c))
            })
            .collect()
    }) {
        Ok(l) => l,
        Err(e) => return Ok((tool_err(e), false)),
    };
    let mut g = lock(state)?;
    let Some(ts) = g.doc.tileset.as_ref() else {
        return Ok((tool_err("This sprite has no tileset. Call create_tilemap first.".into()), false));
    };
    let (tw, th) = (ts.tile_w as usize, ts.tile_h as usize);
    let mut px = match id {
        Some(i) => match ts.tile(i) {
            Some(t) => t.to_vec(),
            None => return Ok((tool_err(format!("Tile {} does not exist ({} tiles)", i, ts.tiles.len())), false)),
        },
        None => ts.blank(),
    };
    if rows.len() > th || rows.iter().any(|r| r.chars().count() > tw) {
        return Ok((tool_err(format!("Tiles are {}x{}; rows must fit", tw, th)), false));
    }
    let mut unknown = Vec::new();
    for (y, row) in rows.iter().enumerate() {
        for (x, ch) in row.chars().enumerate() {
            match legend.get(&ch) {
                Some(&c) => px[y * tw + x] = g.doc.constrain(c),
                None if ch != '.' && ch != ' ' && !unknown.contains(&ch) => unknown.push(ch),
                None => {}
            }
        }
    }
    let snap = g.doc.clone();
    let res = match id {
        Some(i) => g.doc.set_tile_pixels(i, px).map(|_| i),
        None => g.doc.add_tile(Some(px)),
    };
    match res {
        Ok(tile) => {
            let mut out = json!({ "tile": tile, "tiles": g.doc.tileset.as_ref().map_or(0, |t| t.tiles.len()) });
            if !unknown.is_empty() {
                out["warning"] = json!(format!("characters not in legend were skipped: {:?}", unknown));
            }
            done(&mut g, snap, "draw_tile", out, true)
        }
        Err(e) => Ok((tool_err(e), false)),
    }
}

fn set_tiles(args: &Map<String, Value>, state: &SharedStudioState) -> ToolResult {
    let rows = rows_arg(args)?;
    let (x, y) = (opt_i32(args, "x")?, opt_i32(args, "y")?);
    let square = { lock(state)?.doc.tileset.as_ref().is_none_or(|t| t.square()) };
    let legend: HashMap<char, u32> = match legend_chars(args).and_then(|l| {
        l.into_iter().map(|(ch, v)| parse_tile_ref(v, square).map(|id| (ch, id))).collect()
    }) {
        Ok(l) => l,
        Err(e) => return Ok((tool_err(e), false)),
    };
    let mut g = lock(state)?;
    if let Err(e) = tile_layer(&mut g, args) {
        return Ok((tool_err(e), false));
    }
    let count = g.doc.tileset.as_ref().map_or(0, |t| t.tiles.len()) as u32;
    if let Some((ch, id)) = legend.iter().map(|(c, i)| (c, crate::canvas::tilemap::tile_id(*i))).find(|(_, id)| *id > count) {
        return Ok((tool_err(format!("Legend '{}' -> tile {} does not exist ({} tiles)", ch, id, count)), false));
    }
    let snap = g.doc.clone();
    let mut changed = 0;
    let mut unknown = Vec::new();
    for (ry, row) in rows.iter().enumerate() {
        for (rx, ch) in row.chars().enumerate() {
            match legend.get(&ch) {
                Some(&id) => changed += g.doc.set_tile(x + rx as i32, y + ry as i32, id) as u32,
                None if ch != '.' && ch != ' ' && !unknown.contains(&ch) => unknown.push(ch),
                None => {}
            }
        }
    }
    let mut out = json!({ "changed_cells": changed, "layer": g.doc.active_layer_ref().name });
    if !unknown.is_empty() {
        out["warning"] = json!(format!("characters not in legend were skipped: {:?}", unknown));
    }
    done(&mut g, snap, "set_tiles", out, changed > 0)
}

fn fill_tiles(args: &Map<String, Value>, state: &SharedStudioState) -> ToolResult {
    let (x, y) = (opt_i32(args, "x")?, opt_i32(args, "y")?);
    let (w, h) = (req_non_negative_u32(args, "w")? as i32, req_non_negative_u32(args, "h")? as i32);
    let tile = req_non_negative_u32(args, "tile")?;
    let mut g = lock(state)?;
    if let Err(e) = tile_layer(&mut g, args) {
        return Ok((tool_err(e), false));
    }
    if tile as usize > g.doc.tileset.as_ref().map_or(0, |t| t.tiles.len()) {
        return Ok((tool_err(format!("Tile {} does not exist", tile)), false));
    }
    if w == 0 || h == 0 {
        return Ok((tool_ok(json!({ "changed_cells": 0 }).to_string()), false));
    }
    let snap = g.doc.clone();
    let n = g.doc.fill_tile_rect(x, y, x + w - 1, y + h - 1, tile);
    done(&mut g, snap, "fill_tiles", json!({ "changed_cells": n }), n > 0)
}

fn get_tilemap(args: &Map<String, Value>, state: &SharedStudioState) -> ToolResult {
    let mut g = lock(state)?;
    let prev = g.doc.active_layer;
    let res = tile_layer(&mut g, args);
    let ts = g.doc.tileset.clone();
    let out = match (res, ts) {
        (Ok(()), Some(ts)) => {
            let grid = g.doc.active_layer_ref().tiles.clone().expect("tile layer");
            let rows: Vec<Vec<u32>> = grid.cells.chunks(grid.cols as usize).map(|r| r.to_vec()).collect();
            Ok(json!({
                "layer": g.doc.active_layer_ref().name,
                "tile_size": [ts.tile_w, ts.tile_h],
                "tiles": ts.tiles.len(),
                "cells": [grid.cols, grid.rows],
                "rows": rows
            }))
        }
        (Err(e), _) => Err(e),
        (_, None) => Err("This sprite has no tileset".into()),
    };
    if out.is_err() {
        g.doc.active_layer = prev;
    }
    match out {
        Ok(v) => Ok((tool_ok(v.to_string()), false)),
        Err(e) => Ok((tool_err(e), false)),
    }
}

fn export_tilemap(args: &Map<String, Value>, state: &SharedStudioState) -> ToolResult {
    let path = req_str(args, "path")?;
    if path.trim().is_empty() {
        return Ok((tool_err("Export path cannot be empty".into()), false));
    }
    let scale = opt_u32(args, "scale")?.unwrap_or(1);
    let g = lock(state)?;
    match crate::export::export_tilemap_files(&g.doc, g.doc.active_frame, scale, Path::new(path)) {
        Ok(i) => Ok((
            tool_ok(json!({
                "map": path,
                "tileset_image": i.image_path.display().to_string(),
                "layers": i.layers,
                "tiles": i.tiles,
                "cells": [i.cols, i.rows]
            }).to_string()),
            false,
        )),
        Err(e) => Ok((tool_err(e), false)),
    }
}

/// A tile reference: 3, "3", or with transforms "3h", "3v", "3r", "3r180", "3hr270".
fn parse_tile_ref(v: &Value, square: bool) -> Result<u32, String> {
    use crate::canvas::tilemap::{transform_flags, TileOp};
    if let Some(n) = v.as_u64() {
        return u32::try_from(n).map_err(|_| "Tile id too large".to_string());
    }
    let s = v.as_str().ok_or("Tile must be an id or a string like \"3h\"")?.trim().to_ascii_lowercase();
    let digits: String = s.chars().take_while(|c| c.is_ascii_digit()).collect();
    let id: u32 = digits.parse().map_err(|_| format!("'{}' does not start with a tile id", s))?;
    let mut flags = 0;
    let mut rest = &s[digits.len()..];
    while let Some(c) = rest.chars().next() {
        rest = &rest[1..];
        match c {
            'h' => flags = transform_flags(flags, TileOp::FlipH, square),
            'v' => flags = transform_flags(flags, TileOp::FlipV, square),
            'r' => {
                if !square {
                    return Err("Only square tiles can be rotated".into());
                }
                let deg: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
                rest = &rest[deg.len()..];
                let turns = match deg.as_str() {
                    "" | "90" => 1,
                    "180" => 2,
                    "270" => 3,
                    d => return Err(format!("Rotation must be 90, 180 or 270, got {}", d)),
                };
                for _ in 0..turns {
                    flags = transform_flags(flags, TileOp::RotateCw, square);
                }
            }
            _ => return Err(format!("Unknown transform '{}' in '{}' (use h, v, r, r180, r270)", c, s)),
        }
    }
    Ok(if id == 0 { 0 } else { id | flags })
}

fn find_terrain(g: &StudioState, v: Option<&Value>) -> Result<usize, String> {
    let ts = g.doc.tileset.as_ref().ok_or("This sprite has no tileset")?;
    match v {
        Some(Value::Number(n)) => n
            .as_u64()
            .map(|n| n as usize)
            .filter(|n| *n < ts.terrains.len())
            .ok_or_else(|| format!("Terrain index out of range ({} terrains)", ts.terrains.len())),
        Some(Value::String(s)) => ts
            .terrains
            .iter()
            .position(|t| t.name.eq_ignore_ascii_case(s))
            .ok_or_else(|| format!("Terrain '{}' not found", s)),
        _ if ts.terrains.len() == 1 => Ok(0),
        _ => Err("Pass 'terrain' (name or index)".into()),
    }
}

fn create_terrain(args: &Map<String, Value>, state: &SharedStudioState) -> ToolResult {
    use crate::canvas::tilemap::{mask_label, parse_mask};
    let name = args.get("name").and_then(|v| v.as_str()).unwrap_or("");
    let tiles = args
        .get("tiles")
        .and_then(|v| v.as_object())
        .ok_or_else(|| (INVALID_PARAMS, "Parameter 'tiles' must be an object".to_string()))?;
    let mut g = lock(state)?;
    let count = g.doc.tileset.as_ref().map_or(0, |t| t.tiles.len()) as u64;
    let mut set = [0u32; 16];
    for (k, v) in tiles {
        let Some(mask) = parse_mask(k) else {
            return Ok((tool_err(format!("'{}' is not a side set; use letters N, E, S, W (e.g. \"NE\") or \"none\"", k)), false));
        };
        match v.as_u64().filter(|id| *id >= 1 && *id <= count) {
            Some(id) => set[mask as usize] = id as u32,
            None => return Ok((tool_err(format!("Tile for '{}' must be an id 1..={}", k, count)), false)),
        }
    }
    let snap = g.doc.clone();
    match g.doc.add_terrain(name) {
        Ok(t) => {
            let ts = g.doc.tileset.as_mut().expect("has tileset");
            ts.terrains[t].tiles = set;
            let missing: Vec<String> = (0..16u8).filter(|m| set[*m as usize] == 0).map(mask_label).collect();
            let out = json!({ "terrain": t, "name": ts.terrains[t].name, "missing_sides": missing,
                "note": "Missing combinations fall back to the closest tile. All 16 give the cleanest edges." });
            done(&mut g, snap, "create_terrain", out, true)
        }
        Err(e) => Ok((tool_err(e), false)),
    }
}

fn paint_terrain(args: &Map<String, Value>, state: &SharedStudioState) -> ToolResult {
    let rows = rows_arg(args)?;
    let (x, y) = (opt_i32(args, "x")?, opt_i32(args, "y")?);
    let mut g = lock(state)?;
    if let Err(e) = tile_layer(&mut g, args) {
        return Ok((tool_err(e), false));
    }
    let t = match find_terrain(&g, args.get("terrain")) {
        Ok(t) => t,
        Err(e) => return Ok((tool_err(e), false)),
    };
    let snap = g.doc.clone();
    let mut changed = 0;
    for (ry, row) in rows.iter().enumerate() {
        for (rx, ch) in row.chars().enumerate() {
            let (c, r) = (x + rx as i32, y + ry as i32);
            changed += match ch {
                '#' => g.doc.paint_terrain(c, r, Some(t)) as u32,
                '-' => g.doc.paint_terrain(c, r, None) as u32,
                _ => 0,
            };
        }
    }
    done(&mut g, snap, "paint_terrain", json!({ "changed": changed > 0, "terrain": t }), changed > 0)
}

fn animate_tile(args: &Map<String, Value>, state: &SharedStudioState) -> ToolResult {
    let tile = req_non_negative_u32(args, "tile")?;
    let frames: Vec<u32> = match args.get("frames") {
        None | Some(Value::Null) => Vec::new(),
        Some(v) => v
            .as_array()
            .and_then(|a| a.iter().map(|f| f.as_u64().map(|n| n as u32)).collect())
            .ok_or_else(|| (INVALID_PARAMS, "Parameter 'frames' must be an array of tile ids".to_string()))?,
    };
    let ms = opt_u32(args, "ms")?.unwrap_or(200);
    let mut g = lock(state)?;
    let snap = g.doc.clone();
    match g.doc.set_tile_anim(tile, frames.clone(), ms) {
        Ok(()) => done(&mut g, snap, "animate_tile", json!({ "tile": tile, "frames": frames, "ms": ms.clamp(20, 5000) }), true),
        Err(e) => Ok((tool_err(e), false)),
    }
}
