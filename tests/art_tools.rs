use serde_json::{json, Value};

use pivxel::canvas::{RgbaColor, SharedStudioState, StudioState};
use pivxel::mcp::handle_jsonrpc_value;

fn call(state: &SharedStudioState, name: &str, args: Value) -> Value {
    let resp = handle_jsonrpc_value(
        json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":name,"arguments":args}}),
        state,
        None,
    )
    .expect("response");
    assert!(resp.get("error").is_none(), "{} failed: {}", name, resp);
    resp["result"].clone()
}

fn text(result: &Value) -> Value {
    let t = result["content"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["type"] == "text")
        .unwrap()["text"]
        .as_str()
        .unwrap();
    serde_json::from_str(t).unwrap_or(Value::String(t.into()))
}

fn b64_decode(s: &str) -> Vec<u8> {
    let val = |c: u8| match c {
        b'A'..=b'Z' => c - b'A',
        b'a'..=b'z' => c - b'a' + 26,
        b'0'..=b'9' => c - b'0' + 52,
        b'+' => 62,
        _ => 63,
    };
    let bytes: Vec<u8> = s.bytes().filter(|&c| c != b'=').collect();
    let mut out = Vec::new();
    for chunk in bytes.chunks(4) {
        let mut n = 0u32;
        for (i, &c) in chunk.iter().enumerate() {
            n |= (val(c) as u32) << (18 - 6 * i);
        }
        out.push((n >> 16) as u8);
        if chunk.len() > 2 {
            out.push((n >> 8) as u8);
        }
        if chunk.len() > 3 {
            out.push(n as u8);
        }
    }
    out
}

#[test]
fn draw_see_lint_round_trip() {
    let state = StudioState::new_shared();
    call(&state, "create_canvas", json!({"width": 16, "height": 16}));

    // Body + head with shapes, eyes via draw_map, mirrored.
    let r = call(&state, "draw_ellipse", json!({"x":3,"y":2,"w":10,"h":10,"hex":"#3b5dc9","filled":true}));
    assert!(text(&r)["changed"].as_u64().unwrap() > 50);
    call(&state, "draw_map", json!({"x":5,"y":5,"rows":["kw"," k"],"legend":{"k":"#1a1c2c","w":"#ffffff"}}));
    call(&state, "mirror", json!({"axis":"x"}));
    {
        let g = state.lock().unwrap();
        assert_eq!(g.doc.get_pixel(5, 5), g.doc.get_pixel(10, 5));
        assert_eq!(g.doc.get_pixel(6, 5), Some(RgbaColor::WHITE));
        assert_eq!(g.doc.get_pixel(9, 5), Some(RgbaColor::WHITE));
    }
    let r = call(&state, "outline", json!({"hex":"#1a1c2c"}));
    assert!(text(&r)["changed"].as_u64().unwrap() > 20);
    call(&state, "draw_line", json!({"points":[[2,14],[13,14]],"hex":"#333c57"}));
    call(&state, "set_pixels", json!({"pixels":[{"x":0,"y":0,"hex":"#ff0000"}]}));

    // Lint spots the stray pixel.
    let report = text(&call(&state, "lint", json!({})));
    assert!(report["issues"].as_array().unwrap().iter().any(|i| i["kind"] == "stray_pixel" && i["x"] == 0 && i["y"] == 0), "{}", report);

    // Undo is one step per tool.
    call(&state, "undo", json!({}));
    assert_eq!(state.lock().unwrap().doc.get_pixel(0, 0), Some(RgbaColor::TRANSPARENT));

    // Ramp + recolor.
    let ramp = text(&call(&state, "color_ramp", json!({"hex":"#3b5dc9","steps":5})));
    assert_eq!(ramp["ramp_dark_to_light"][2], "#3B5DC9");
    let r = call(&state, "replace_color", json!({"from":"#3b5dc9","to":"#b13e53"}));
    assert!(text(&r)["changed"].as_u64().unwrap() > 30);

    // Export, reload as reference, preview side by side.
    let dir = std::env::temp_dir().join("pivxel_art_tools_test");
    std::fs::create_dir_all(&dir).unwrap();
    let png_path = dir.join("sprite.png");
    call(&state, "export_png", json!({"path": png_path.to_str().unwrap()}));
    let lr = text(&call(&state, "load_reference", json!({"path": png_path.to_str().unwrap(), "opacity": 0.5})));
    assert_eq!(lr["size"], json!([16, 16]));
    call(&state, "add_frame", json!({}));
    call(&state, "import_image", json!({"path": png_path.to_str().unwrap()}));
    call(&state, "shift_layer", json!({"dx":0,"dy":-1}));

    let pv = call(&state, "preview", json!({"frames":"all"}));
    let img = pv["content"].as_array().unwrap().iter().find(|c| c["type"] == "image").unwrap();
    assert_eq!(img["mimeType"], "image/png");
    let bytes = b64_decode(img["data"].as_str().unwrap());
    let decoded = image::load_from_memory(&bytes).unwrap();
    assert!(decoded.width() > 3 * 16 * 8);
    std::fs::write(dir.join("preview_all.png"), &bytes).unwrap();

    let pv = call(&state, "preview", json!({"reference":"under","frame_index":1}));
    let img = pv["content"].as_array().unwrap().iter().find(|c| c["type"] == "image").unwrap();
    std::fs::write(dir.join("preview_under.png"), b64_decode(img["data"].as_str().unwrap())).unwrap();
}
