//! Sprite and layer operations: merge down, flatten, crop / autocrop and
//! reversing frames. Each call is one undo step.

use serde_json::{json, Map, Value};

use crate::canvas::{ColorAdjust, SharedStudioState, Slice, SliceRect, StudioState};

use super::handlers::{opt_bool, req_i32, req_non_negative_u32, req_str, tool_err, tool_ok, ToolCallResult};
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
        json!({
            "name": "adjust_color",
            "description": "Adjust Hue, Saturation, Lightness, Brightness, Contrast, and/or Invert colors as one undo step. Respects active selection; skips locked, tilemap, and editable text layers.",
            "inputSchema": { "type": "object", "properties": {
                "hue": { "type": "number", "minimum": -180, "maximum": 180, "description": "Hue shift in degrees" },
                "saturation": { "type": "number", "minimum": -100, "maximum": 100, "description": "Saturation shift (-100..100)" },
                "lightness": { "type": "number", "minimum": -100, "maximum": 100, "description": "Lightness shift (-100..100)" },
                "brightness": { "type": "number", "minimum": -100, "maximum": 100, "description": "Brightness shift (-100..100)" },
                "contrast": { "type": "number", "minimum": -100, "maximum": 100, "description": "Contrast shift (-100..100)" },
                "invert": { "type": "boolean", "default": false, "description": "Invert RGB channels (keeps alpha)" },
                "all_layers": { "type": "boolean", "default": false },
                "all_frames": { "type": "boolean", "default": false }
            }, "required": [] }
        }),
        json!({
            "name": "invert_colors",
            "description": "Invert RGB channels (preserving alpha) as one undo step. Respects active selection; skips locked, tilemap, and editable text layers.",
            "inputSchema": { "type": "object", "properties": {
                "all_layers": { "type": "boolean", "default": false },
                "all_frames": { "type": "boolean", "default": false }
            }, "required": [] }
        }),
        json!({
            "name": "manage_group",
            "description": "Create, delete, assign layers to, or control layer groups (folders). Actions: create, delete, assign, unassign, toggle_visibility, set_opacity.",
            "inputSchema": { "type": "object", "properties": {
                "action": { "type": "string", "enum": ["create", "delete", "assign", "unassign", "toggle_visibility", "set_opacity"] },
                "name": { "type": "string", "description": "Group name" },
                "parent": { "type": "string", "description": "Optional parent group name (for create)" },
                "layer": { "type": "string", "description": "Layer name for assign/unassign (default: active layer)" },
                "opacity": { "type": "number", "minimum": 0, "maximum": 1, "description": "Group opacity for set_opacity" }
            }, "required": ["action"] }
        }),
        json!({
            "name": "link_cels",
            "description": "Link a layer's cels across frames [from..=to] so editing one updates all linked cels on that layer. Copies the 'from' frame's pixels across.",
            "inputSchema": { "type": "object", "properties": {
                "layer": { "type": "string", "description": "Layer name (default: active layer)" },
                "from": { "type": "integer", "minimum": 0, "description": "Start frame index (default: 0)" },
                "to": { "type": "integer", "minimum": 0, "description": "End frame index (default: last frame)" }
            }, "required": [] }
        }),
        json!({
            "name": "unlink_cel",
            "description": "Unlink a cel on the specified (or active) frame and layer so future edits stay local to that frame.",
            "inputSchema": { "type": "object", "properties": {
                "layer": { "type": "string", "description": "Layer name (default: active layer)" },
                "frame_index": { "type": "integer", "minimum": 0, "description": "Frame index (default: active frame)" }
            }, "required": [] }
        }),
        json!({
            "name": "move_frame",
            "description": "Move a frame from one index to another in the timeline (shifts intermediate frames cleanly).",
            "inputSchema": { "type": "object", "properties": {
                "from": { "type": "integer", "minimum": 0 },
                "to": { "type": "integer", "minimum": 0 }
            }, "required": ["from", "to"] }
        }),
        json!({
            "name": "set_slice",
            "description": "Create or update a named slice (bounds + optional 9-slice center and pivot point), exported in sprite-sheet JSON under meta.slices.",
            "inputSchema": { "type": "object", "properties": {
                "name": { "type": "string" },
                "x": int, "y": int,
                "w": { "type": "integer", "minimum": 1 },
                "h": { "type": "integer", "minimum": 1 },
                "center_x": int, "center_y": int,
                "center_w": { "type": "integer", "minimum": 1 },
                "center_h": { "type": "integer", "minimum": 1 },
                "pivot_x": int, "pivot_y": int
            }, "required": ["name", "x", "y", "w", "h"] }
        }),
        json!({
            "name": "delete_slice",
            "description": "Delete a named slice.",
            "inputSchema": { "type": "object", "properties": {
                "name": { "type": "string" }
            }, "required": ["name"] }
        }),
        json!({
            "name": "list_slices",
            "description": "List all slices (with bounds, optional 9-slice center, and optional pivot).",
            "inputSchema": { "type": "object", "properties": {}, "required": [] }
        }),
        json!({
            "name": "export_normal_map",
            "description": "Generate and export an OpenGL tangent-space normal map PNG for a frame or the whole sprite sheet.",
            "inputSchema": { "type": "object", "properties": {
                "path": { "type": "string" },
                "frame_index": { "type": "integer", "minimum": 0 },
                "scale": { "type": "integer", "minimum": 1, "maximum": 8, "default": 1 },
                "strength": { "type": "number", "minimum": 0.1, "maximum": 10.0, "default": 2.0 },
                "use_luminance": { "type": "boolean", "default": false },
                "sheet": { "type": "boolean", "default": false },
                "columns": { "type": "integer", "minimum": 1 }
            }, "required": ["path"] }
        }),
        json!({
            "name": "list_history",
            "description": "List the undo history, oldest step first. 'current' is how many steps are applied; steps after it can be redone. Pass a step number to jump_history to go there.",
            "inputSchema": { "type": "object", "properties": {}, "required": [] }
        }),
        json!({
            "name": "jump_history",
            "description": "Undo or redo several steps at once, so that the document is as it was right after 'step' (a number from list_history; 0 = before the oldest step kept). Later steps stay available until the next edit.",
            "inputSchema": { "type": "object", "properties": {
                "step": { "type": "integer", "minimum": 0 }
            }, "required": ["step"] }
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
        "adjust_color" => adjust_color(args, state),
        "invert_colors" => invert_colors(args, state),
        "manage_group" => manage_group(args, state),
        "link_cels" => link_cels(args, state),
        "unlink_cel" => unlink_cel(args, state),
        "move_frame" => move_frame(args, state),
        "set_slice" => set_slice(args, state),
        "delete_slice" => delete_slice(args, state),
        "list_slices" => list_slices(state),
        "export_normal_map" => export_normal_map(args, state),
        "list_history" => list_history(state),
        "jump_history" => jump_history(args, state),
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

fn opt_f64(args: &Map<String, Value>, key: &str, min: f64, max: f64) -> Result<f64, (i64, String)> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(0.0),
        Some(v) => v
            .as_f64()
            .filter(|x| x.is_finite() && *x >= min && *x <= max)
            .ok_or_else(|| (INVALID_PARAMS, format!("'{}' must be a number in {}..={}", key, min, max))),
    }
}

fn adjust_color(args: &Map<String, Value>, state: &SharedStudioState) -> ToolResult {
    let adj = ColorAdjust {
        hue: opt_f64(args, "hue", -180.0, 180.0)?,
        saturation: opt_f64(args, "saturation", -100.0, 100.0)?,
        lightness: opt_f64(args, "lightness", -100.0, 100.0)?,
        brightness: opt_f64(args, "brightness", -100.0, 100.0)?,
        contrast: opt_f64(args, "contrast", -100.0, 100.0)?,
        invert: opt_bool(args, "invert", false)?,
    };
    let all_layers = opt_bool(args, "all_layers", false)?;
    let all_frames = opt_bool(args, "all_frames", false)?;
    let mut g = lock(state)?;
    let r = g.apply_color_adjust(&adj, all_layers, all_frames).map(|n| json!({ "pixels_changed": n }));
    finish(g, "adjust_color", r)
}

fn invert_colors(args: &Map<String, Value>, state: &SharedStudioState) -> ToolResult {
    let all_layers = opt_bool(args, "all_layers", false)?;
    let all_frames = opt_bool(args, "all_frames", false)?;
    let mut g = lock(state)?;
    let r = g.apply_invert_colors(all_layers, all_frames).map(|n| json!({ "pixels_changed": n }));
    finish(g, "invert_colors", r)
}

fn resolve_layer(g: &StudioState, args: &Map<String, Value>) -> Result<usize, String> {
    if has(args, "layer") {
        let name = args["layer"].as_str().ok_or("'layer' must be a string")?;
        g.doc.frames[0]
            .layers
            .iter()
            .position(|l| l.name == name)
            .ok_or_else(|| format!("Layer '{}' not found", name))
    } else {
        Ok(g.doc.active_layer)
    }
}

fn manage_group(args: &Map<String, Value>, state: &SharedStudioState) -> ToolResult {
    let action = req_str(args, "action")?.trim().to_ascii_lowercase();
    let name = if has(args, "name") { Some(req_str(args, "name")?.to_string()) } else { None };
    let parent = if has(args, "parent") { Some(req_str(args, "parent")?.to_string()) } else { None };
    let opacity = if has(args, "opacity") {
        let v = args["opacity"]
            .as_f64()
            .filter(|x| x.is_finite() && (0.0..=1.0).contains(x))
            .ok_or_else(|| (INVALID_PARAMS, "'opacity' must be in 0.0..=1.0".to_string()))?;
        Some((v * 255.0).round() as u8)
    } else {
        None
    };

    let mut g = lock(state)?;
    let res = match action.as_str() {
        "create" => {
            let Some(n) = name else { return Ok((tool_err("'name' is required for create".into()), false)) };
            g.apply_create_group(&n, parent).map(|m| json!({ "message": m }))
        }
        "delete" => {
            let Some(n) = name else { return Ok((tool_err("'name' is required for delete".into()), false)) };
            g.apply_delete_group(&n).map(|m| json!({ "message": m }))
        }
        "assign" => {
            let Some(n) = name else { return Ok((tool_err("'name' is required for assign".into()), false)) };
            match resolve_layer(&g, args) {
                Ok(li) => g.apply_set_layer_group(li, Some(n.clone())).map(|_| json!({ "group": n })),
                Err(e) => Err(e),
            }
        }
        "unassign" => match resolve_layer(&g, args) {
            Ok(li) => g.apply_set_layer_group(li, None).map(|_| json!({ "group": Value::Null })),
            Err(e) => Err(e),
        },
        "toggle_visibility" => {
            let Some(n) = name else { return Ok((tool_err("'name' is required for toggle_visibility".into()), false)) };
            g.apply_toggle_group_visibility(&n).map(|v| json!({ "visible": v }))
        }
        "set_opacity" => {
            let Some(n) = name else { return Ok((tool_err("'name' is required for set_opacity".into()), false)) };
            let Some(op) = opacity else { return Ok((tool_err("'opacity' is required for set_opacity".into()), false)) };
            g.apply_set_group_opacity(&n, op).map(|_| json!({ "opacity": op as f64 / 255.0 }))
        }
        other => Err(format!("Unknown group action '{}'", other)),
    };
    finish(g, "manage_group", res)
}

fn link_cels(args: &Map<String, Value>, state: &SharedStudioState) -> ToolResult {
    let from = if has(args, "from") { Some(req_non_negative_u32(args, "from")? as usize) } else { None };
    let to = if has(args, "to") { Some(req_non_negative_u32(args, "to")? as usize) } else { None };
    let mut g = lock(state)?;
    let li = match resolve_layer(&g, args) {
        Ok(i) => i,
        Err(e) => return Ok((tool_err(e), false)),
    };
    let last = g.doc.frames.len().saturating_sub(1);
    let r = g.apply_link_cels(li, from.unwrap_or(0), to.unwrap_or(last)).map(|gid| json!({ "link_group": gid }));
    finish(g, "link_cels", r)
}

fn unlink_cel(args: &Map<String, Value>, state: &SharedStudioState) -> ToolResult {
    let fi = if has(args, "frame_index") { Some(req_non_negative_u32(args, "frame_index")? as usize) } else { None };
    let mut g = lock(state)?;
    let li = match resolve_layer(&g, args) {
        Ok(i) => i,
        Err(e) => return Ok((tool_err(e), false)),
    };
    let f = fi.unwrap_or(g.doc.active_frame);
    let r = g.apply_unlink_cel(f, li).map(|_| json!({ "unlinked_frame": f }));
    finish(g, "unlink_cel", r)
}

fn move_frame(args: &Map<String, Value>, state: &SharedStudioState) -> ToolResult {
    let from = req_non_negative_u32(args, "from")? as usize;
    let to = req_non_negative_u32(args, "to")? as usize;
    let mut g = lock(state)?;
    let r = g.apply_move_frame_to(from, to).map(|_| json!({ "from": from, "to": to }));
    finish(g, "move_frame", r)
}

fn set_slice(args: &Map<String, Value>, state: &SharedStudioState) -> ToolResult {
    let name = req_str(args, "name")?.to_string();
    let x = req_i32(args, "x")?;
    let y = req_i32(args, "y")?;
    let w = req_non_negative_u32(args, "w")?;
    let h = req_non_negative_u32(args, "h")?;
    let center = if ["center_x", "center_y", "center_w", "center_h"].iter().all(|k| has(args, k)) {
        Some(SliceRect {
            x: req_i32(args, "center_x")?,
            y: req_i32(args, "center_y")?,
            w: req_non_negative_u32(args, "center_w")?,
            h: req_non_negative_u32(args, "center_h")?,
        })
    } else {
        None
    };
    let pivot = if has(args, "pivot_x") && has(args, "pivot_y") {
        Some((req_i32(args, "pivot_x")?, req_i32(args, "pivot_y")?))
    } else {
        None
    };
    let slice = Slice { name: name.clone(), bounds: SliceRect { x, y, w, h }, center, pivot };
    let mut g = lock(state)?;
    let r = g.apply_set_slice(slice).map(|_| json!({ "slice": name, "count": g.doc.slices.len() }));
    finish(g, "set_slice", r)
}

fn delete_slice(args: &Map<String, Value>, state: &SharedStudioState) -> ToolResult {
    let name = req_str(args, "name")?.to_string();
    let mut g = lock(state)?;
    let r = g.apply_delete_slice(&name).map(|_| json!({ "deleted": name, "count": g.doc.slices.len() }));
    finish(g, "delete_slice", r)
}

fn list_slices(state: &SharedStudioState) -> ToolResult {
    let g = lock(state)?;
    Ok((tool_ok(json!({ "slices": g.doc.slices }).to_string()), false))
}

fn export_normal_map(args: &Map<String, Value>, state: &SharedStudioState) -> ToolResult {
    let path = req_str(args, "path")?.to_string();
    let fi = if has(args, "frame_index") { Some(req_non_negative_u32(args, "frame_index")? as usize) } else { None };
    let scale = if has(args, "scale") { req_non_negative_u32(args, "scale")?.clamp(1, 8) } else { 1 };
    let strength = match args.get("strength") {
        None | Some(Value::Null) => 2.0f32,
        Some(v) => v
            .as_f64()
            .filter(|x| x.is_finite() && (0.1..=10.0).contains(x))
            .map(|x| x as f32)
            .ok_or_else(|| (INVALID_PARAMS, "'strength' must be in 0.1..=10.0".to_string()))?,
    };
    let use_lum = opt_bool(args, "use_luminance", false)?;
    let sheet = opt_bool(args, "sheet", false)?;
    let columns = if has(args, "columns") { Some(req_non_negative_u32(args, "columns")?.max(1)) } else { None };
    let g = lock(state)?;
    let frame = fi.unwrap_or(g.doc.active_frame);
    match crate::export::export_normal_map_png_file(
        &g.doc,
        frame,
        scale,
        strength,
        use_lum,
        sheet,
        columns,
        std::path::Path::new(&path),
    ) {
        Ok((w, h)) => Ok((tool_ok(json!({ "path": path, "width": w, "height": h, "sheet": sheet }).to_string()), false)),
        Err(e) => Ok((tool_err(e), false)),
    }
}

fn list_history(state: &SharedStudioState) -> ToolResult {
    let mut g = lock(state)?;
    let current = g.history.undo_len();
    let steps: Vec<Value> = g
        .history_labels()
        .into_iter()
        .enumerate()
        .map(|(i, label)| json!({ "step": i + 1, "label": label, "applied": i < current }))
        .collect();
    Ok((tool_ok(json!({ "current": current, "steps": steps }).to_string()), false))
}

fn jump_history(args: &Map<String, Value>, state: &SharedStudioState) -> ToolResult {
    let step = req_non_negative_u32(args, "step")? as usize;
    let mut g = lock(state)?;
    if g.history.in_group() {
        return Ok((tool_err("jump_history can't be used inside a mod command".into()), false));
    }
    let total = g.history.undo_len() + g.history.redo_len();
    if step > total {
        return Ok((tool_err(format!("There is no step {} (the history has {})", step, total)), false));
    }
    let changed = g.jump_history(step);
    if changed {
        g.last_mcp_tool = Some("jump_history".to_string());
    }
    Ok((tool_ok(summary(&g, json!({ "changed": changed, "current": step, "steps": total }))), changed))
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

    #[test]
    fn tools_adjust_and_invert_colors() {
        let state = StudioState::new_shared();
        {
            let mut g = state.lock().unwrap();
            g.doc = crate::canvas::CanvasDocument::new_canvas(2, 1, RgbaColor::TRANSPARENT).unwrap();
            g.doc.set_pixel(0, 0, RgbaColor::new(255, 0, 0, 255));
        }
        let (ok, out) = call(&state, "invert_colors", json!({}));
        assert!(ok);
        assert_eq!(out["pixels_changed"], json!(1));
        assert_eq!(state.lock().unwrap().doc.get_pixel(0, 0), Some(RgbaColor::new(0, 255, 255, 255)));
        let (ok, out) = call(&state, "adjust_color", json!({ "hue": 180, "saturation": -100 }));
        assert!(ok);
        assert_eq!(out["pixels_changed"], json!(1));
        let p = state.lock().unwrap().doc.get_pixel(0, 0).unwrap();
        assert_eq!(p.r, p.g);
        assert_eq!(p.g, p.b);
        assert!(state.lock().unwrap().undo());
        assert!(state.lock().unwrap().undo());
        assert_eq!(state.lock().unwrap().doc.get_pixel(0, 0), Some(RgbaColor::new(255, 0, 0, 255)));
    }

    #[test]
    fn tools_groups_linked_cels_and_move_frame() {
        let state = StudioState::new_shared();
        {
            let mut g = state.lock().unwrap();
            g.doc = crate::canvas::CanvasDocument::new_canvas(2, 2, RgbaColor::TRANSPARENT).unwrap();
            g.doc.set_pixel(0, 0, RgbaColor::rgb(255, 0, 0));
            g.doc.add_frame();
        }
        // Layer groups: hide group -> composited pixel disappears.
        assert!(call(&state, "manage_group", json!({ "action": "create", "name": "FX" })).0);
        assert!(call(&state, "manage_group", json!({ "action": "assign", "name": "FX" })).0);
        assert!(call(&state, "manage_group", json!({ "action": "toggle_visibility", "name": "FX" })).0);
        assert_eq!(
            state.lock().unwrap().doc.composite_pixel(0, 0, 0),
            Some(RgbaColor::TRANSPARENT)
        );
        assert!(call(&state, "manage_group", json!({ "action": "toggle_visibility", "name": "FX" })).0);
        // Link cels 0..=1: frame 1 gets frame 0's pixel and stays synced on edits.
        assert!(call(&state, "link_cels", json!({ "from": 0, "to": 1 })).0);
        assert_eq!(
            state.lock().unwrap().doc.frames[1].layers[0].pixels[0],
            RgbaColor::rgb(255, 0, 0)
        );
        state.lock().unwrap().apply_flood_fill(0, 0, RgbaColor::rgb(0, 255, 0)).unwrap();
        assert_eq!(
            state.lock().unwrap().doc.frames[0].layers[0].pixels[0],
            RgbaColor::rgb(0, 255, 0)
        );
        // Unlink cel on frame 1 -> edits diverge.
        assert!(call(&state, "unlink_cel", json!({ "frame_index": 1 })).0);
        state.lock().unwrap().doc.active_frame = 0;
        state.lock().unwrap().apply_flood_fill(0, 0, RgbaColor::rgb(0, 0, 255)).unwrap();
        assert_eq!(
            state.lock().unwrap().doc.frames[1].layers[0].pixels[0],
            RgbaColor::rgb(0, 255, 0)
        );
        // Move frame 1 -> 0.
        assert!(call(&state, "move_frame", json!({ "from": 1, "to": 0 })).0);
        assert_eq!(
            state.lock().unwrap().doc.frames[0].layers[0].pixels[0],
            RgbaColor::rgb(0, 255, 0)
        );
    }

    #[test]
    fn tools_slices_and_sheet_json() {
        let state = StudioState::new_shared();
        let (ok, _) = call(
            &state,
            "set_slice",
            json!({
                "name": "btn",
                "x": 1, "y": 2, "w": 10, "h": 12,
                "center_x": 2, "center_y": 2, "center_w": 6, "center_h": 8,
                "pivot_x": 5, "pivot_y": 12
            }),
        );
        assert!(ok);
        let sheet = crate::export::sprite_sheet_json(&state.lock().unwrap().doc, &[0], 2, None, "btn.png");
        let s = &sheet["meta"]["slices"][0];
        assert_eq!(s["name"], "btn");
        assert_eq!(s["keys"][0]["bounds"], json!({ "x": 2, "y": 4, "w": 20, "h": 24 }));
        assert_eq!(s["keys"][0]["center"], json!({ "x": 4, "y": 4, "w": 12, "h": 16 }));
        assert_eq!(s["keys"][0]["pivot"], json!({ "x": 10, "y": 24 }));
        assert!(call(&state, "delete_slice", json!({ "name": "btn" })).0);
        assert!(state.lock().unwrap().doc.slices.is_empty());
    }
}
