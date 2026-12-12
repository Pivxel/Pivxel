//! Sprite-sheet import and gradient fill tools.

use std::path::Path;

use serde_json::{json, Map, Value};

use crate::canvas::gradient::{self, Gradient, GradientMode, GradientShape};
use crate::canvas::{parse_hex_color, Selection, SharedStudioState, StudioState};
use crate::sheet_import::{build_document, find_sheet_json, parse_sheet_json, GridSpec, SheetImage};

use super::handlers::{opt_bool, req_i32, req_non_negative_u32, req_str, tool_err, tool_ok, ToolCallResult};
use super::protocol::INVALID_PARAMS;

type ToolResult = Result<(ToolCallResult, bool), (i64, String)>;

pub(super) fn definitions() -> Vec<Value> {
    let int = json!({ "type": "integer" });
    let uint = json!({ "type": "integer", "minimum": 0 });
    vec![
        json!({
            "name": "import_sprite_sheet",
            "description": "Replace the sprite with frames cut from a sprite-sheet PNG (one undo step). Give frame_width/frame_height (cell size) or columns/rows, plus optional offset and padding between cells; cells are read row by row. If a JSON in Aseprite or TexturePacker format (array or hash, like export_sprite_sheet writes) sits next to the PNG, its frame rects, durations and tags are used instead (json: 'auto', the default). Fully transparent cells are skipped unless skip_empty is false.",
            "inputSchema": { "type": "object", "properties": {
                "path": { "type": "string", "description": "The sheet PNG" },
                "frame_width": uint, "frame_height": uint,
                "columns": uint, "rows": uint,
                "offset_x": uint, "offset_y": uint,
                "padding_x": uint, "padding_y": uint,
                "json": { "type": "string", "default": "auto", "description": "'auto' = use <name>.json beside the PNG if it is a sheet JSON, 'none' = ignore it, or a path to the JSON" },
                "skip_empty": { "type": "boolean", "default": true }
            }, "required": ["path"] }
        }),
        json!({
            "name": "gradient_fill",
            "description": "Fill a region of the active layer with a gradient from colors[0] at (x0,y0) to colors[1] at (x1,y1), as one undo step. mode 'dither' (default) mixes only the two colors with an ordered 4x4 Bayer pattern, 'palette_steps' bands through the palette colors between them (or 5 blended bands if they are not both in the palette), 'smooth' blends RGBA (adds new colors). shape 'radial' makes rings around (x0,y0) with radius |(x1,y1)-(x0,y0)|. The region is the rect x,y,w,h if given, else the whole layer with region 'layer', else the same-color area under (x0,y0).",
            "inputSchema": { "type": "object", "properties": {
                "x0": int, "y0": int, "x1": int, "y1": int,
                "colors": { "type": "array", "items": { "type": "string" }, "minItems": 2, "maxItems": 2, "description": "[from, to] hex colors; default: the GUI's primary and secondary colors" },
                "mode": { "type": "string", "enum": ["dither", "palette_steps", "smooth"], "default": "dither" },
                "shape": { "type": "string", "enum": ["linear", "radial"], "default": "linear" },
                "x": int, "y": int, "w": uint, "h": uint,
                "region": { "type": "string", "enum": ["contiguous", "layer"], "default": "contiguous" },
                "alpha_lock": { "type": "boolean", "default": false, "description": "Leave transparent pixels transparent" }
            }, "required": ["x0", "y0", "x1", "y1"] }
        }),
    ]
}

pub(super) fn dispatch(name: &str, args: &Map<String, Value>, state: &SharedStudioState) -> Option<ToolResult> {
    Some(match name {
        "import_sprite_sheet" => import_sprite_sheet(args, state),
        "gradient_fill" => gradient_fill(args, state),
        _ => return None,
    })
}

fn lock(state: &SharedStudioState) -> Result<std::sync::MutexGuard<'_, StudioState>, (i64, String)> {
    state.lock().map_err(|_| (INVALID_PARAMS, "StudioState lock poisoned".to_string()))
}

fn has(args: &Map<String, Value>, key: &str) -> bool {
    args.get(key).is_some_and(|v| !v.is_null())
}

fn opt_u32(args: &Map<String, Value>, key: &str) -> Result<Option<u32>, (i64, String)> {
    if has(args, key) {
        req_non_negative_u32(args, key).map(Some)
    } else {
        Ok(None)
    }
}

fn import_sprite_sheet(args: &Map<String, Value>, state: &SharedStudioState) -> ToolResult {
    let path = Path::new(req_str(args, "path")?);
    let json_arg = if has(args, "json") { req_str(args, "json")? } else { "auto" };
    let skip_empty = opt_bool(args, "skip_empty", true)?;
    let offset = (opt_u32(args, "offset_x")?.unwrap_or(0), opt_u32(args, "offset_y")?.unwrap_or(0));
    let pad = (opt_u32(args, "padding_x")?.unwrap_or(0), opt_u32(args, "padding_y")?.unwrap_or(0));
    let cell = (opt_u32(args, "frame_width")?, opt_u32(args, "frame_height")?);
    let grid = (opt_u32(args, "columns")?, opt_u32(args, "rows")?);

    let img = match SheetImage::load(path) {
        Ok(i) => i,
        Err(e) => return Ok((tool_err(e), false)),
    };
    let json = match json_arg {
        "none" => None,
        "auto" => find_sheet_json(path),
        p => match std::fs::read_to_string(p).map_err(|e| format!("Can't read {}: {}", p, e)).and_then(|t| parse_sheet_json(&t)) {
            Ok(l) => Some((p.into(), l)),
            Err(e) => return Ok((tool_err(e), false)),
        },
    };
    let (layout, source) = if let Some((jp, l)) = json {
        (l, format!("json {}", jp.display()))
    } else {
        let spec = match (cell, grid) {
            ((Some(w), Some(h)), _) if w > 0 && h > 0 => {
                GridSpec { frame_w: w, frame_h: h, offset_x: offset.0, offset_y: offset.1, pad_x: pad.0, pad_y: pad.1 }
            }
            (_, (Some(c), Some(r))) => match GridSpec::from_cells(img.width, img.height, c, r, offset, pad) {
                Some(s) => s,
                None => return Ok((tool_err(format!("A {}x{} grid doesn't fit the {}x{} image", c, r, img.width, img.height)), false)),
            },
            _ => {
                return Ok((
                    tool_err("Give frame_width and frame_height, or columns and rows (no sheet JSON was found next to the PNG)".into()),
                    false,
                ))
            }
        };
        (spec.layout(img.width, img.height), format!("grid {}x{} cells", spec.frame_w, spec.frame_h))
    };
    let (doc, report) = match build_document(&img, &layout, skip_empty) {
        Ok(r) => r,
        Err(e) => return Ok((tool_err(e), false)),
    };
    let mut g = lock(state)?;
    let snapshot = std::mem::replace(&mut g.doc, doc);
    g.history.push(snapshot);
    g.selection = None;
    g.revision += 1;
    g.last_mcp_tool = Some("import_sprite_sheet".into());
    let out = json!({
        "source": source,
        "image_size": [img.width, img.height],
        "frame_size": [report.width, report.height],
        "frames": report.frames,
        "skipped_empty": report.skipped_empty,
        "fps": g.doc.fps,
        "tags": super::anim::tags_json(&g),
    });
    Ok((tool_ok(out.to_string()), true))
}

fn gradient_fill(args: &Map<String, Value>, state: &SharedStudioState) -> ToolResult {
    let start = (req_i32(args, "x0")?, req_i32(args, "y0")?);
    let end = (req_i32(args, "x1")?, req_i32(args, "y1")?);
    let mode = match args.get("mode").and_then(|v| v.as_str()).map(GradientMode::parse).transpose() {
        Ok(m) => m.unwrap_or_default(),
        Err(e) => return Ok((tool_err(e), false)),
    };
    let shape = match args.get("shape").and_then(|v| v.as_str()).map(GradientShape::parse).transpose() {
        Ok(s) => s.unwrap_or_default(),
        Err(e) => return Ok((tool_err(e), false)),
    };
    let colors = match args.get("colors") {
        None | Some(Value::Null) => None,
        Some(Value::Array(a)) if a.len() == 2 => {
            let mut out = Vec::new();
            for v in a {
                match v.as_str().map(parse_hex_color) {
                    Some(Ok(c)) => out.push(c),
                    Some(Err(e)) => return Ok((tool_err(e), false)),
                    None => return Err((INVALID_PARAMS, "'colors' must hold two hex strings".into())),
                }
            }
            Some((out[0], out[1]))
        }
        Some(_) => return Err((INVALID_PARAMS, "'colors' must be an array of two hex strings".into())),
    };
    let rect = if ["x", "y", "w", "h"].iter().any(|k| has(args, k)) {
        Some(Selection { x: req_i32(args, "x")?, y: req_i32(args, "y")?, w: req_non_negative_u32(args, "w")?, h: req_non_negative_u32(args, "h")? })
    } else {
        None
    };
    let whole_layer = match args.get("region").and_then(|v| v.as_str()).unwrap_or("contiguous") {
        "contiguous" => false,
        "layer" | "all" => true,
        other => return Ok((tool_err(format!("Unknown region '{}' (contiguous, layer)", other)), false)),
    };
    let alpha_lock = opt_bool(args, "alpha_lock", false)?;

    let mut g = lock(state)?;
    if g.doc.active_layer_ref().locked {
        return Ok((tool_err("The active layer is locked".into()), false));
    }
    if g.doc.is_tile_layer() {
        return Ok((tool_err("Gradients paint pixel layers, not tilemap layers".into()), false));
    }
    let (from, to) = colors.unwrap_or((g.primary_color, g.secondary_color));
    let region = rect.or_else(|| whole_layer.then(|| Selection::all(&g.doc)));
    if region.is_none() && !g.doc.in_bounds(start.0, start.1) {
        return Ok((tool_err(format!("({}, {}) is outside the canvas; give a rect or region 'layer'", start.0, start.1)), false));
    }
    let mask = gradient::region_mask(&g.doc, region, start.0, start.1);
    let grad = Gradient::new(from, to, mode, shape, start, end, &g.doc.palette.colors);
    match g.apply_edit(|d| Ok(gradient::fill(d, &mask, &grad, alpha_lock))) {
        Ok(n) => {
            if n > 0 {
                g.last_mcp_tool = Some("gradient_fill".into());
            }
            let out = json!({
                "changed": n,
                "region_pixels": mask.iter().filter(|m| **m).count(),
                "mode": format!("{:?}", mode).to_lowercase(),
                "shape": format!("{:?}", shape).to_lowercase(),
                "layer": g.doc.active_layer_ref().name,
                "frame": g.doc.active_frame
            });
            Ok((tool_ok(out.to_string()), n > 0))
        }
        Err(e) => Ok((tool_err(e), false)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::{CanvasDocument, RgbaColor};

    fn call(state: &SharedStudioState, name: &str, args: Value) -> (ToolCallResult, bool) {
        dispatch(name, args.as_object().unwrap(), state).unwrap().unwrap()
    }

    #[test]
    fn gradient_fill_tool_dithers_a_rect() {
        let state = StudioState::new_shared();
        state.lock().unwrap().doc = CanvasDocument::new_canvas(8, 8, RgbaColor::TRANSPARENT).unwrap();
        let (r, mutated) = call(
            &state,
            "gradient_fill",
            json!({ "x0": 0, "y0": 0, "x1": 7, "y1": 0, "colors": ["#ff0000", "#0000ff"], "x": 0, "y": 0, "w": 8, "h": 4 }),
        );
        assert!(!r.is_error && mutated);
        let g = state.lock().unwrap();
        assert_eq!(g.doc.get_pixel(0, 0), Some(RgbaColor::rgb(255, 0, 0)));
        assert_eq!(g.doc.get_pixel(7, 3), Some(RgbaColor::rgb(0, 0, 255)));
        assert_eq!(g.doc.get_pixel(3, 5), Some(RgbaColor::TRANSPARENT));
        assert!(g.history.can_undo());
        drop(g);
        let (r, _) = call(&state, "gradient_fill", json!({ "x0": 0, "y0": 0, "x1": 1, "y1": 0, "mode": "fancy" }));
        assert!(r.is_error);
    }

    #[test]
    fn import_sprite_sheet_tool_slices_a_grid() {
        let dir = std::env::temp_dir().join(format!("pivxel_sheet_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let png = dir.join("strip.png");
        // 3 cells of 2x2, the middle one empty.
        let mut rgba = vec![0u8; 6 * 2 * 4];
        rgba[..4].copy_from_slice(&[255, 0, 0, 255]);
        rgba[(4 * 4)..(4 * 4 + 4)].copy_from_slice(&[0, 0, 255, 255]);
        std::fs::write(&png, crate::export::encode_rgba_png(6, 2, &rgba).unwrap()).unwrap();

        let state = StudioState::new_shared();
        let (r, mutated) = call(&state, "import_sprite_sheet", json!({ "path": png.to_str().unwrap(), "frame_width": 2, "frame_height": 2 }));
        assert!(!r.is_error && mutated);
        {
            let g = state.lock().unwrap();
            assert_eq!((g.doc.width, g.doc.height, g.doc.frames.len()), (2, 2, 2));
            assert!(g.history.can_undo());
        }
        let (r, _) = call(&state, "import_sprite_sheet", json!({ "path": png.to_str().unwrap(), "columns": 3, "rows": 1, "skip_empty": false }));
        assert!(!r.is_error);
        assert_eq!(state.lock().unwrap().doc.frames.len(), 3);
        let (r, _) = call(&state, "import_sprite_sheet", json!({ "path": png.to_str().unwrap() }));
        assert!(r.is_error, "no grid and no JSON");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
