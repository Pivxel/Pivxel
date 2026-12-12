//! Canvas & rendering tools: layer blend modes and the editor's tiled mode.

use serde_json::{json, Map, Value};

use crate::canvas::{BlendMode, SharedStudioState, StudioState, TiledMode};

use super::handlers::{opt_bool, req_str, tool_err, tool_ok, ToolCallResult};
use super::protocol::INVALID_PARAMS;

type ToolResult = Result<(ToolCallResult, bool), (i64, String)>;

pub(super) fn definitions() -> Vec<Value> {
    let modes: Vec<&str> = BlendMode::ALL.iter().map(|m| m.id()).collect();
    vec![
        json!({
            "name": "set_layer_blend",
            "description": "Set how a layer mixes with the layers under it (all frames). Normal covers; multiply darkens (shadows), screen/addition lighten (glows, light), overlay/soft_light/hard_light add contrast or tint, color_dodge/color_burn intensify, darken/lighten keep the darker/lighter color, difference/exclusion invert, subtract removes. Used by the canvas, preview and every export. One undo step.",
            "inputSchema": { "type": "object", "properties": {
                "name": { "type": "string", "description": "Layer name (default: the active layer)" },
                "mode": { "type": "string", "enum": modes }
            }, "required": ["mode"] }
        }),
        json!({
            "name": "set_tiled_mode",
            "description": "Turn the editor's tiled mode on or off: the canvas is shown repeated around itself (3x3 for both, 3x1 for x, 1x3 for y) and drawing in the GUI wraps around the edges. View setting only, not saved. To SEE seams yourself, use preview with tiled instead.",
            "inputSchema": { "type": "object", "properties": {
                "mode": { "type": "string", "enum": ["off", "both", "x", "y"] },
                "dim_copies": { "type": "boolean", "description": "Shade the repeated copies so the real canvas stands out (default: unchanged)" }
            }, "required": ["mode"] }
        }),
    ]
}

pub(super) fn dispatch(name: &str, args: &Map<String, Value>, state: &SharedStudioState) -> Option<ToolResult> {
    Some(match name {
        "set_layer_blend" => set_layer_blend(args, state),
        "set_tiled_mode" => set_tiled_mode(args, state),
        _ => return None,
    })
}

fn lock(state: &SharedStudioState) -> Result<std::sync::MutexGuard<'_, StudioState>, (i64, String)> {
    state.lock().map_err(|_| (INVALID_PARAMS, "StudioState lock poisoned".to_string()))
}

fn set_layer_blend(args: &Map<String, Value>, state: &SharedStudioState) -> ToolResult {
    let mode_str = req_str(args, "mode")?;
    let Some(mode) = BlendMode::parse(mode_str) else {
        let ids: Vec<&str> = BlendMode::ALL.iter().map(|m| m.id()).collect();
        return Ok((tool_err(format!("Unknown blend mode '{}' (use one of: {})", mode_str, ids.join(", "))), false));
    };
    let mut g = lock(state)?;
    let idx = match args.get("name").and_then(|v| v.as_str()) {
        None => g.doc.active_layer,
        Some(name) => match g.doc.frames[0].layers.iter().position(|l| l.name == name) {
            Some(i) => i,
            None => return Ok((tool_err(format!("Layer '{}' not found", name)), false)),
        },
    };
    if let Err(e) = g.apply_set_layer_blend(idx, mode) {
        return Ok((tool_err(e), false));
    }
    g.last_mcp_tool = Some("set_layer_blend".to_string());
    let out = json!({ "layer": g.doc.frames[0].layers[idx].name, "blend_mode": mode.id() });
    Ok((tool_ok(out.to_string()), true))
}

fn set_tiled_mode(args: &Map<String, Value>, state: &SharedStudioState) -> ToolResult {
    let mode_str = req_str(args, "mode")?;
    let Some(mode) = TiledMode::parse(mode_str) else {
        return Ok((tool_err(format!("Unknown tiled mode '{}' (use off, both, x or y)", mode_str)), false));
    };
    let mut g = lock(state)?;
    let dim = opt_bool(args, "dim_copies", g.tiled_dim)?;
    g.tiled = mode;
    g.tiled_dim = dim;
    g.last_mcp_tool = Some("set_tiled_mode".to_string());
    g.revision += 1;
    Ok((tool_ok(json!({ "tiled": mode.id(), "dim_copies": dim }).to_string()), true))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::RgbaColor;

    #[test]
    fn blend_and_tiled_tools() {
        let state = StudioState::new_shared();
        {
            let mut g = state.lock().unwrap();
            g.apply_create_canvas(1, 1, RgbaColor::rgb(200, 100, 50), false).unwrap();
            g.apply_manage_layer("create", "Top").unwrap();
            g.doc.set_pixel(0, 0, RgbaColor::rgb(128, 128, 128));
        }
        let args = |v: Value| v.as_object().unwrap().clone();
        let (_, changed) = dispatch("set_layer_blend", &args(json!({ "mode": "multiply" })), &state).unwrap().unwrap();
        assert!(changed);
        {
            let g = state.lock().unwrap();
            assert_eq!(g.doc.frames[0].layers[1].blend, BlendMode::Multiply);
            assert_eq!(g.doc.composite_frame(0).unwrap()[0], RgbaColor::rgb(100, 50, 25));
            assert!(g.history.can_undo());
        }
        let (res, _) = dispatch("set_layer_blend", &args(json!({ "name": "Nope", "mode": "screen" })), &state).unwrap().unwrap();
        assert!(res.is_error);
        let (res, _) = dispatch("set_layer_blend", &args(json!({ "mode": "hue" })), &state).unwrap().unwrap();
        assert!(res.is_error);

        dispatch("set_tiled_mode", &args(json!({ "mode": "x", "dim_copies": false })), &state).unwrap().unwrap();
        let g = state.lock().unwrap();
        assert_eq!((g.tiled, g.tiled_dim), (TiledMode::X, false));
    }
}
