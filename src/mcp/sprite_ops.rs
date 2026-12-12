//! Sprite and layer operations: merge down, flatten, crop / autocrop and
//! reversing frames. Each call is one undo step.

use serde_json::{json, Map, Value};

use crate::canvas::{SharedStudioState, StudioState};

use super::handlers::{req_i32, req_non_negative_u32, req_str, tool_err, tool_ok, ToolCallResult};
use super::protocol::INVALID_PARAMS;

type ToolResult = Result<(ToolCallResult, bool), (i64, String)>;

pub(super) fn definitions() -> Vec<Value> {
    let int = json!({ "type": "integer" });
    vec![
        json!({
            "name": "merge_down",
            "description": "Merge the active layer (or 'layer') into the layer below it, in every frame. The result looks exactly like the two layers did: opacities are baked in and a hidden layer contributes nothing. Tilemap layers can't be merged.",
            "inputSchema": { "type": "object", "properties": {
                "layer": { "type": "string", "description": "Layer to merge down; default: active layer" }
            }, "required": [] }
        }),
        json!({
            "name": "flatten",
            "description": "Merge all visible layers into one layer named 'Flattened' in every frame (hidden layers are dropped, opacity baked in, tilemap layers become pixels).",
            "inputSchema": { "type": "object", "properties": {}, "required": [] }
        }),
        json!({
            "name": "crop",
            "description": "Crop the canvas to [x, x+w) x [y, y+h) in every frame and layer, or to the current selection when no rectangle is given. The reference image moves along. With tilemap layers, x and y must be multiples of the tile size.",
            "inputSchema": { "type": "object", "properties": {
                "x": int, "y": int,
                "w": { "type": "integer", "minimum": 1 },
                "h": { "type": "integer", "minimum": 1 }
            }, "required": [] }
        }),
        json!({
            "name": "autocrop",
            "description": "Trim transparent borders: crop to the smallest rectangle holding every non-transparent pixel of every frame and layer. Returns the rectangle kept (in old canvas coordinates).",
            "inputSchema": { "type": "object", "properties": {}, "required": [] }
        }),
        json!({
            "name": "reverse_frames",
            "description": "Reverse the order of frames from..to (inclusive), of one tag's frames, or of all frames. Frame durations stay with their frames; tags inside the range are mirrored, other tags keep their range.",
            "inputSchema": { "type": "object", "properties": {
                "from": { "type": "integer", "minimum": 0 },
                "to": { "type": "integer", "minimum": 0 },
                "tag": { "type": "string", "description": "Reverse this tag's frames (overrides from/to)" }
            }, "required": [] }
        }),
    ]
}

pub(super) fn dispatch(name: &str, args: &Map<String, Value>, state: &SharedStudioState) -> Option<ToolResult> {
    Some(match name {
        "merge_down" => merge_down(args, state),
        "flatten" => flatten(state),
        "crop" => crop(args, state),
        "autocrop" => autocrop(state),
        "reverse_frames" => reverse_frames(args, state),
        _ => return None,
    })
}

fn lock(state: &SharedStudioState) -> Result<std::sync::MutexGuard<'_, StudioState>, (i64, String)> {
    state.lock().map_err(|_| (INVALID_PARAMS, "StudioState lock poisoned".to_string()))
}

fn has(args: &Map<String, Value>, key: &str) -> bool {
    args.get(key).map_or(false, |v| !v.is_null())
}

fn summary(g: &StudioState, extra: Value) -> String {
    let mut out = json!({
        "canvas": [g.doc.width, g.doc.height],
        "layers": g.doc.frames[0].layers.iter().map(|l| l.name.clone()).collect::<Vec<_>>(),
        "active_layer": g.doc.active_layer_ref().name,
        "frame_count": g.doc.frames.len(),
    });
    if let (Value::Object(o), Value::Object(e)) = (&mut out, extra) {
        o.extend(e);
    }
    out.to_string()
}

fn finish(mut g: std::sync::MutexGuard<'_, StudioState>, tool: &str, result: Result<Value, String>) -> ToolResult {
    match result {
        Ok(extra) => {
            g.last_mcp_tool = Some(tool.to_string());
            Ok((tool_ok(summary(&g, extra)), true))
        }
        Err(e) => Ok((tool_err(e), false)),
    }
}

fn merge_down(args: &Map<String, Value>, state: &SharedStudioState) -> ToolResult {
    let layer = if has(args, "layer") { Some(req_str(args, "layer")?.to_string()) } else { None };
    let mut g = lock(state)?;
    let prev = g.doc.active_layer;
    if let Some(name) = layer {
        match g.doc.frames[0].layers.iter().position(|l| l.name == name) {
            Some(i) => g.doc.active_layer = i,
            None => return Ok((tool_err(format!("Layer '{}' not found", name)), false)),
        }
    }
    let r = g.apply_merge_layer_down().map(|m| json!({ "message": m }));
    if r.is_err() {
        g.doc.active_layer = prev;
    }
    finish(g, "merge_down", r)
}

fn flatten(state: &SharedStudioState) -> ToolResult {
    let mut g = lock(state)?;
    let r = g.apply_flatten().map(|m| json!({ "message": m }));
    finish(g, "flatten", r)
}

fn crop(args: &Map<String, Value>, state: &SharedStudioState) -> ToolResult {
    let rect = if ["x", "y", "w", "h"].iter().any(|k| has(args, k)) {
        let (x, y) = (req_i32(args, "x")?, req_i32(args, "y")?);
        let (w, h) = (req_non_negative_u32(args, "w")?, req_non_negative_u32(args, "h")?);
        if w == 0 || h == 0 {
            return Ok((tool_err("w and h must be at least 1".into()), false));
        }
        Some((x, y, w, h))
    } else {
        None
    };
    let mut g = lock(state)?;
    let r = match rect {
        Some((x, y, w, h)) => g.apply_crop(x, y, w, h),
        None => g.apply_crop_to_selection().map_err(|e| format!("{} (or pass x, y, w, h)", e)),
    };
    finish(g, "crop", r.map(|s| json!({ "kept": { "x": s.x, "y": s.y, "w": s.w, "h": s.h } })))
}

fn autocrop(state: &SharedStudioState) -> ToolResult {
    let mut g = lock(state)?;
    let r = g.apply_autocrop();
    finish(g, "autocrop", r.map(|s| json!({ "kept": { "x": s.x, "y": s.y, "w": s.w, "h": s.h } })))
}

fn reverse_frames(args: &Map<String, Value>, state: &SharedStudioState) -> ToolResult {
    let tag = if has(args, "tag") { Some(req_str(args, "tag")?.to_string()) } else { None };
    let from = if has(args, "from") { Some(req_non_negative_u32(args, "from")? as usize) } else { None };
    let to = if has(args, "to") { Some(req_non_negative_u32(args, "to")? as usize) } else { None };
    let mut g = lock(state)?;
    let last = g.doc.frames.len() - 1;
    let (from, to) = match tag {
        Some(name) => match g.doc.tag(&name) {
            Ok(t) => (t.from, t.to),
            Err(e) => return Ok((tool_err(e), false)),
        },
        None => (from.unwrap_or(0), to.unwrap_or(last)),
    };
    let r = g.apply_reverse_frames(from, to).map(|_| json!({ "reversed": [from.min(to), from.max(to)] }));
    finish(g, "reverse_frames", r)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::RgbaColor;

    fn call(state: &SharedStudioState, name: &str, args: Value) -> (bool, Value) {
        let (r, mutated) = dispatch(name, args.as_object().unwrap(), state).unwrap().unwrap();
        let text = r.content.iter().find_map(|c| c.text.clone()).unwrap_or_default();
        assert_eq!(r.is_error, !mutated);
        (mutated, serde_json::from_str(&text).unwrap_or(Value::String(text)))
    }

    #[test]
    fn tools_crop_merge_and_reverse() {
        let state = StudioState::new_shared();
        {
            let mut g = state.lock().unwrap();
            g.doc = crate::canvas::CanvasDocument::new_canvas(8, 8, RgbaColor::TRANSPARENT).unwrap();
            g.doc.set_pixel(3, 3, RgbaColor::BLACK);
        }
        assert!(!call(&state, "merge_down", json!({})).0, "single layer");
        assert!(!call(&state, "crop", json!({})).0, "no selection");
        let (ok, out) = call(&state, "autocrop", json!({}));
        assert!(ok);
        assert_eq!(out["canvas"], json!([1, 1]));
        assert!(state.lock().unwrap().undo());
        let (ok, out) = call(&state, "crop", json!({ "x": 2, "y": 2, "w": 4, "h": 3 }));
        assert!(ok);
        assert_eq!(out["canvas"], json!([4, 3]));
        assert!(!call(&state, "reverse_frames", json!({})).0, "one frame");
        state.lock().unwrap().apply_add_frame();
        let (ok, out) = call(&state, "reverse_frames", json!({}));
        assert!(ok);
        assert_eq!(out["reversed"], json!([0, 1]));
    }
}
