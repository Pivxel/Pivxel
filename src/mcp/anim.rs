//! Animation tools: tags (named frame ranges) and per-frame durations.

use serde_json::{json, Map, Value};

use crate::canvas::{SharedStudioState, StudioState, TagDirection};

use super::handlers::{req_non_negative_u32, req_str, tool_err, tool_ok, ToolCallResult};
use super::protocol::INVALID_PARAMS;

type ToolResult = Result<(ToolCallResult, bool), (i64, String)>;

pub(super) fn definitions() -> Vec<Value> {
    vec![
        json!({
            "name": "set_tag",
            "description": "Name a range of frames as one animation (e.g. 'idle' = 0-3, 'walk' = 4-9). Setting an existing name redefines it. Tags grow and move as frames are added or deleted. Use the tag name in preview, export_gif and export_sprite_sheet to work on just that animation; sprite-sheet JSON lists tags for game engines.",
            "inputSchema": { "type": "object", "properties": {
                "name": { "type": "string" },
                "from": { "type": "integer", "minimum": 0, "description": "First frame (inclusive)" },
                "to": { "type": "integer", "minimum": 0, "description": "Last frame (inclusive)" },
                "direction": { "type": "string", "enum": ["forward", "reverse", "ping_pong"], "default": "forward" }
            }, "required": ["name", "from", "to"] }
        }),
        json!({
            "name": "delete_tag",
            "description": "Remove an animation tag. The frames stay.",
            "inputSchema": { "type": "object", "properties": {
                "name": { "type": "string" }
            }, "required": ["name"] }
        }),
        json!({
            "name": "set_frame_duration",
            "description": "Hold a frame longer or shorter than the FPS gives (e.g. a 300 ms anticipation pose). Applies to frame_index, every frame of 'tag', or the active frame. duration_ms 0 goes back to the FPS. Exported GIFs and sprite-sheet JSON keep these timings.",
            "inputSchema": { "type": "object", "properties": {
                "duration_ms": { "type": "integer", "minimum": 0, "maximum": 10000 },
                "frame_index": { "type": "integer", "minimum": 0 },
                "tag": { "type": "string", "description": "Set every frame of this tag" }
            }, "required": ["duration_ms"] }
        }),
    ]
}

pub(super) fn dispatch(name: &str, args: &Map<String, Value>, state: &SharedStudioState) -> Option<ToolResult> {
    Some(match name {
        "set_tag" => set_tag(args, state),
        "delete_tag" => delete_tag(args, state),
        "set_frame_duration" => set_frame_duration(args, state),
        _ => return None,
    })
}

fn lock(state: &SharedStudioState) -> Result<std::sync::MutexGuard<'_, StudioState>, (i64, String)> {
    state.lock().map_err(|_| (INVALID_PARAMS, "StudioState lock poisoned".to_string()))
}

/// The document's tags as JSON (also used by get_canvas_state).
pub(super) fn tags_json(g: &StudioState) -> Value {
    json!(g
        .doc
        .tags
        .iter()
        .map(|t| json!({ "name": t.name, "from": t.from, "to": t.to, "direction": t.direction }))
        .collect::<Vec<_>>())
}

fn set_tag(args: &Map<String, Value>, state: &SharedStudioState) -> ToolResult {
    let name = req_str(args, "name")?;
    let from = req_non_negative_u32(args, "from")? as usize;
    let to = req_non_negative_u32(args, "to")? as usize;
    let direction = match args.get("direction").and_then(|v| v.as_str()) {
        None => TagDirection::Forward,
        Some(s) => match TagDirection::parse(s) {
            Ok(d) => d,
            Err(e) => return Ok((tool_err(e), false)),
        },
    };
    let mut g = lock(state)?;
    match g.apply_doc_change(|d| d.set_tag(name, from, to, direction)) {
        Ok(()) => {
            g.last_mcp_tool = Some("set_tag".into());
            Ok((tool_ok(json!({ "tags": tags_json(&g) }).to_string()), true))
        }
        Err(e) => Ok((tool_err(e), false)),
    }
}

fn delete_tag(args: &Map<String, Value>, state: &SharedStudioState) -> ToolResult {
    let name = req_str(args, "name")?;
    let mut g = lock(state)?;
    match g.apply_doc_change(|d| d.delete_tag(name)) {
        Ok(()) => {
            g.last_mcp_tool = Some("delete_tag".into());
            Ok((tool_ok(json!({ "tags": tags_json(&g) }).to_string()), true))
        }
        Err(e) => Ok((tool_err(e), false)),
    }
}

fn set_frame_duration(args: &Map<String, Value>, state: &SharedStudioState) -> ToolResult {
    let ms = req_non_negative_u32(args, "duration_ms")?;
    let ms = if ms == 0 { None } else { Some(ms) };
    let mut g = lock(state)?;
    let frames: Vec<usize> = if let Some(tag) = args.get("tag").and_then(|v| v.as_str()) {
        match g.doc.tag(tag) {
            Ok(t) => t.range(),
            Err(e) => return Ok((tool_err(e), false)),
        }
    } else if args.get("frame_index").map_or(false, |v| !v.is_null()) {
        vec![req_non_negative_u32(args, "frame_index")? as usize]
    } else {
        vec![g.doc.active_frame]
    };
    let result = g.apply_doc_change(|d| {
        for &f in &frames {
            d.set_frame_duration(f, ms)?;
        }
        Ok(())
    });
    match result {
        Ok(()) => {
            g.last_mcp_tool = Some("set_frame_duration".into());
            let durations: Vec<_> = frames.iter().map(|&f| json!([f, g.doc.frame_duration_ms(f)])).collect();
            Ok((tool_ok(json!({ "frame_durations_ms": durations }).to_string()), true))
        }
        Err(e) => Ok((tool_err(e), false)),
    }
}
