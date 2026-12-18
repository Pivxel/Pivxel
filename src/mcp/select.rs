//! Selection tool: rectangles, ellipses, magic wand, select by color, polygons.

use serde_json::{json, Map, Value};

use crate::canvas::selection::{self, SelectOp, Selection};
use crate::canvas::{parse_hex_color, SharedStudioState, StudioState};

use super::handlers::{opt_bool, req_i32, req_str, tool_err, tool_ok, ToolCallResult};
use super::protocol::INVALID_PARAMS;

type ToolResult = Result<(ToolCallResult, bool), (i64, String)>;

pub(super) fn definitions() -> Vec<Value> {
    vec![json!({
        "name": "select",
        "description": "Set the selection. Drawing tools in the GUI, delete, copy/cut and 'transform' then work only on the selected pixels. Modes: 'rect' (x, y, w, h), 'ellipse' (the ellipse inside the box x, y, w, h; same shape as draw_ellipse), 'magic_wand' (x, y: the pixels of that color on the active layer connected to it; contiguous=false takes every pixel of that color), 'by_color' (every pixel of 'color', or of the color at x, y, on the active layer), 'polygon' (points: [[x, y], ...] in canvas units, (0,0) = top-left corner of pixel 0; pixels whose centers are inside are selected), 'all', 'none'. op 'add' or 'subtract' combine with the current selection instead of replacing it. Returns the selection's bounds and pixel count (null when empty).",
        "inputSchema": { "type": "object", "properties": {
            "mode": { "type": "string", "enum": ["rect", "ellipse", "magic_wand", "by_color", "polygon", "all", "none"] },
            "op": { "type": "string", "enum": ["replace", "add", "subtract"], "default": "replace" },
            "x": { "type": "integer" },
            "y": { "type": "integer" },
            "w": { "type": "integer", "minimum": 1 },
            "h": { "type": "integer", "minimum": 1 },
            "contiguous": { "type": "boolean", "default": true, "description": "magic_wand: only connected pixels" },
            "color": { "type": "string", "description": "by_color: hex color to select" },
            "points": {
                "type": "array",
                "items": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 },
                "description": "polygon: at least 3 [x, y] vertices"
            }
        }, "required": ["mode"] }
    })]
}

/// The selection as JSON (null when nothing is selected).
fn selection_json(g: &StudioState) -> Value {
    match &g.selection {
        Some(s) => json!({ "x": s.x, "y": s.y, "w": s.w, "h": s.h, "pixels": s.count(), "shaped": !s.is_rect() }),
        None => Value::Null,
    }
}

pub(super) fn select(args: &Map<String, Value>, state: &SharedStudioState) -> ToolResult {
    let mode = req_str(args, "mode")?;
    let op = match args.get("op").and_then(|v| v.as_str()) {
        None => SelectOp::Replace,
        Some(s) => match SelectOp::parse(s) {
            Ok(op) => op,
            Err(e) => return Ok((tool_err(e), false)),
        },
    };
    let has = |k: &str| args.get(k).map_or(false, |v| !v.is_null());
    let mut g = state.lock().map_err(|_| (INVALID_PARAMS, "StudioState lock poisoned".to_string()))?;
    let (dw, dh) = (g.doc.width, g.doc.height);
    let picked = match mode {
        "none" => {
            g.selection = None;
            g.revision += 1;
            g.last_mcp_tool = Some("select".into());
            return Ok((tool_ok(json!({ "selection": Value::Null }).to_string()), true));
        }
        "all" => Some(Selection::all(&g.doc)),
        "rect" | "ellipse" => {
            let (x, y, w, h) = (req_i32(args, "x")?, req_i32(args, "y")?, req_i32(args, "w")?, req_i32(args, "h")?);
            if w < 1 || h < 1 {
                return Ok((tool_err("w and h must be at least 1".into()), false));
            }
            if mode == "ellipse" {
                selection::ellipse(x, y, w, h, dw, dh)
            } else {
                Selection::rect(x, y, w as u32, h as u32).clamped(dw, dh)
            }
        }
        "magic_wand" | "by_color" => {
            if g.doc.is_tile_layer() {
                return Ok((tool_err("Selecting by color works on pixel layers, not tilemap layers".into()), false));
            }
            if mode == "by_color" && has("color") {
                match parse_hex_color(req_str(args, "color")?) {
                    Ok(c) => selection::select_color(&g.doc, c),
                    Err(e) => return Ok((tool_err(e), false)),
                }
            } else {
                let (x, y) = (req_i32(args, "x")?, req_i32(args, "y")?);
                if g.doc.get_pixel(x, y).is_none() {
                    return Ok((tool_err(format!("({}, {}) is outside the {}x{} canvas", x, y, dw, dh)), false));
                }
                let contiguous = mode == "magic_wand" && opt_bool(args, "contiguous", true)?;
                selection::magic_wand(&g.doc, x, y, contiguous)
            }
        }
        "polygon" => {
            let pts: Option<Vec<(f32, f32)>> = args.get("points").and_then(|v| v.as_array()).map(|list| {
                list.iter()
                    .filter_map(|p| {
                        let p = p.as_array()?;
                        Some((p.first()?.as_f64()? as f32, p.get(1)?.as_f64()? as f32))
                    })
                    .collect()
            });
            match pts {
                Some(p) if p.len() >= 3 => selection::polygon(&p, dw, dh),
                _ => return Ok((tool_err("polygon needs 'points': at least 3 [x, y] pairs".into()), false)),
            }
        }
        other => return Ok((tool_err(format!("Unknown select mode '{}'", other)), false)),
    };
    g.selection = Selection::combine(g.selection.as_ref(), picked, op);
    g.revision += 1;
    g.last_mcp_tool = Some("select".into());
    Ok((tool_ok(json!({ "selection": selection_json(&g) }).to_string()), true))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::{CanvasDocument, RgbaColor};

    fn call(state: &SharedStudioState, args: Value) -> Value {
        let args = args.as_object().unwrap().clone();
        let (res, _) = select(&args, state).unwrap();
        let text = serde_json::to_value(&res).unwrap()["content"][0]["text"].as_str().unwrap().to_string();
        serde_json::from_str(&text).unwrap_or(Value::String(text))
    }

    #[test]
    fn select_modes_and_ops() {
        let state = StudioState::new_shared();
        {
            let mut g = state.lock().unwrap();
            g.doc = CanvasDocument::new_canvas(8, 8, RgbaColor::TRANSPARENT).unwrap();
            g.doc.fill_rect(0, 0, 2, 2, RgbaColor::rgb(255, 0, 0));
            g.doc.fill_rect(6, 6, 2, 2, RgbaColor::rgb(255, 0, 0));
        }
        let out = call(&state, json!({ "mode": "magic_wand", "x": 0, "y": 0 }));
        assert_eq!(out["selection"]["pixels"], 4);
        let out = call(&state, json!({ "mode": "by_color", "color": "#ff0000" }));
        assert_eq!(out["selection"]["pixels"], 8);
        assert_eq!(out["selection"]["shaped"], true);
        let out = call(&state, json!({ "mode": "rect", "x": 0, "y": 0, "w": 8, "h": 4, "op": "subtract" }));
        assert_eq!(out["selection"]["pixels"], 4);
        let out = call(&state, json!({ "mode": "polygon", "points": [[0, 0], [2, 0], [2, 2], [0, 2]], "op": "add" }));
        assert_eq!(out["selection"]["pixels"], 8);
        let out = call(&state, json!({ "mode": "all" }));
        assert_eq!(out["selection"]["pixels"], 64);
        let out = call(&state, json!({ "mode": "none" }));
        assert!(out["selection"].is_null());
        assert!(state.lock().unwrap().selection.is_none());
        let out = call(&state, json!({ "mode": "polygon", "points": [[0, 0]] }));
        assert!(out.is_string(), "error text for a bad polygon");
    }
}
