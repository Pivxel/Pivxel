//! Animation tools: tags (named frame ranges) and per-frame durations.

use serde_json::{json, Map, Value};

use crate::canvas::{SharedStudioState, StudioState, TagDirection};

use super::handlers::{req_non_negative_u32, req_str, tool_err, tool_ok, ToolCallResult};
use super::protocol::INVALID_PARAMS;

type ToolResult = Result<(ToolCallResult, bool), (i64, String)>;

pub(super) fn definitions() -> Vec<Value> {
    let mut tools = vec![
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
    ];
    tools.extend(motion_tools());
    tools
}

pub(super) fn dispatch(
    name: &str,
    args: &Map<String, Value>,
    state: &SharedStudioState,
) -> Option<ToolResult> {
    Some(match name {
        "set_tag" => set_tag(args, state),
        "delete_tag" => delete_tag(args, state),
        "set_frame_duration" => set_frame_duration(args, state),
        "detect_beats" | "set_keyframe" | "tween_frames" | "set_camera" | "apply_animation" => {
            motion(name, args, state)
        }
        _ => return None,
    })
}

fn lock(
    state: &SharedStudioState,
) -> Result<std::sync::MutexGuard<'_, StudioState>, (i64, String)> {
    state
        .lock()
        .map_err(|_| (INVALID_PARAMS, "StudioState lock poisoned".to_string()))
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
            let durations: Vec<_> = frames
                .iter()
                .map(|&f| json!([f, g.doc.frame_duration_ms(f)]))
                .collect();
            Ok((
                tool_ok(json!({ "frame_durations_ms": durations }).to_string()),
                true,
            ))
        }
        Err(e) => Ok((tool_err(e), false)),
    }
}

fn motion_tools() -> Vec<Value> {
    let mut tools = vec![
        json!({"name":"detect_beats","description":"Estimate audio attacks from a local audio file. Returns times in seconds.","inputSchema":{"type":"object","properties":{"path":{"type":"string"}},"required":["path"]}}),
    ];
    for (name,desc) in [
 ("set_keyframe","Set a transform target on the active layer at frame_index. Extends the timeline if needed. Offsets are relative to the first cel of a future tween. clear removes a key."),
 ("tween_frames","Tween the active layer through intermediate keys over the inclusive frame range. Replaces destination cels. Defaults to the saved end key. The first frame is the untransformed source."),
 ("set_camera","Bake pan, rotation, scale and shake across all pixel layers using each frame's artwork. Positive x moves artwork right."),
 ("apply_animation","Bake a preset from the first cel of the active layer, replacing later cels. Float and bounce use y amplitude, shake uses shake in pixels.")
 ]{
 let mut props=json!({"x":{"type":"integer"},"y":{"type":"integer"},"angle":{"type":"integer","description":"Clockwise degrees"},"scale":{"type":"integer","minimum":1,"maximum":1600,"default":100},"opacity":{"type":"integer","minimum":0,"maximum":100,"default":100},"easing":{"oneOf":[{"type":"string","enum":["linear","ease_in","ease_out","ease_in_out","bounce","elastic"]},{"type":"object","required":["bezier"],"additionalProperties":false,"properties":{"bezier":{"description":"Percent [x1,y1,x2,y2], X 0..100, Y -50..150","type":"array","minItems":4,"maxItems":4,"items":{"type":"integer"}}}}]}});
 let mut required=vec![];
 if name=="set_keyframe"{
 props["frame_index"]=json!({"type":"integer","minimum":0});
 props["clear"]=json!({"type":"boolean"});
 }else{
 props["from"]=json!({"type":"integer","minimum":0,"description":"Existing zero-based frame"});
 props["to"]=json!({"type":"integer","minimum":1,"description":"Inclusive, extends timeline by up to 240 frames"});
 required.extend(["from","to"]);
 if name=="apply_animation"{
 props=json!({"from":props["from"],"to":props["to"],"y":props["y"],"easing":props["easing"],"preset":{"type":"string","enum":["float","bounce","spin","shake"]}});
 required.push("preset");
 }
 if name!="tween_frames"{props["shake"]=json!({"type":"integer","minimum":0,"maximum":512});}
 }
 tools.push(json!({"name":name,"description":desc,"inputSchema":{"type":"object","properties":props,"required":required,"additionalProperties":false}}));
 }
    tools
}
fn motion(name: &str, args: &Map<String, Value>, state: &SharedStudioState) -> ToolResult {
    use crate::canvas::motion::{Key, Mode};
    if name == "detect_beats" {
        let path = req_str(args, "path")?;
        return Ok(
            match crate::audio::AudioTrack::load(std::path::Path::new(path)) {
                Ok(t) => (
                    tool_ok(
                        json!({"beats_secs":t.beats,"duration_secs":t.duration_secs}).to_string(),
                    ),
                    false,
                ),
                Err(e) => (tool_err(e), false),
            },
        );
    }
    let mut g = lock(state)?;
    let single = name == "set_keyframe";
    let from = if single {
        g.doc.active_frame
    } else {
        req_non_negative_u32(args, "from")? as usize
    };
    let to = if !single {
        req_non_negative_u32(args, "to")? as usize
    } else if args.contains_key("frame_index") {
        req_non_negative_u32(args, "frame_index")? as usize
    } else {
        from
    };
    let mode = match name {
        "set_camera" => Mode::Camera,
        "apply_animation" => match req_str(args, "preset")? {
            "float" => Mode::Float,
            "bounce" => Mode::Bounce,
            "spin" => Mode::Spin,
            "shake" => Mode::Shake,
            _ => return Ok((tool_err("Unknown animation preset".into()), false)),
        },
        _ => Mode::Tween,
    };
    let shake = if args.contains_key("shake") {
        req_non_negative_u32(args, "shake")?
    } else {
        0
    };
    let old = if name == "tween_frames" {
        g.doc
            .frames
            .get(to)
            .and_then(|f| f.layers[g.doc.active_layer].motion)
    } else {
        None
    };
    let mut params = json!(old.unwrap_or_default());
    for k in ["x", "y", "scale", "angle", "opacity", "easing"] {
        if let Some(v) = args.get(k) {
            params[k] = v.clone()
        }
    }
    let key: Key = serde_json::from_value(params).map_err(|e| (INVALID_PARAMS, e.to_string()))?;
    let clear = match args.get("clear") {
        None => false,
        Some(Value::Bool(v)) => *v,
        _ => return Err((INVALID_PARAMS, "clear must be boolean".into())),
    };
    let result = g.apply_doc_change(|d| {
        if single {
            d.set_motion_key(to, (!clear).then_some(key))
        } else {
            d.apply_motion(from, to, mode, key, shake)
        }
    });
    Ok(match result {
        Ok(()) => {
            g.last_mcp_tool = Some(name.into());
            (tool_ok(json!({"frame_index":to,"frames":g.doc.frames.len(),"layer":g.doc.active_layer}).to_string()),true)
        }
        Err(e) => (tool_err(e), false),
    })
}
