use std::io::{BufRead, BufReader, Cursor};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use pivxel::canvas::{
    blend_over, CanvasDocument, RepaintCallback, RgbaColor, StudioState,
};
use pivxel::export::{
    export_frame_png_bytes, export_sprite_sheet_png_bytes, render_sprite_sheet, scale_nearest,
    EXPORT_SCALE_PRESETS,
};
use pivxel::mcp::{
    handle_jsonrpc_value_with_outcome, run_bridge_loop, run_stdio_loop, start_http_server,
    INVALID_PARAMS, PARSE_ERROR,
};

fn repaint_counter() -> (Arc<AtomicUsize>, RepaintCallback) {
    let count = Arc::new(AtomicUsize::new(0));
    let clone = count.clone();
    let cb: RepaintCallback = Arc::new(move || {
        clone.fetch_add(1, Ordering::SeqCst);
    });
    (count, cb)
}

fn reference_flood_fill(
    pixels: &mut [RgbaColor],
    width: usize,
    height: usize,
    sx: usize,
    sy: usize,
    replacement: RgbaColor,
) -> u32 {
    let target = pixels[sy * width + sx];
    if target == replacement {
        return 0;
    }
    let mut visited = vec![false; width * height];
    let mut stack = vec![(sx, sy)];
    visited[sy * width + sx] = true;
    let mut count = 0u32;

    while let Some((x, y)) = stack.pop() {
        let idx = y * width + x;
        if pixels[idx] != target {
            continue;
        }
        pixels[idx] = replacement;
        count += 1;

        let neighbors = [
            (x.checked_sub(1), Some(y)),
            (if x + 1 < width { Some(x + 1) } else { None }, Some(y)),
            (Some(x), y.checked_sub(1)),
            (Some(x), if y + 1 < height { Some(y + 1) } else { None }),
        ];
        for (nx_opt, ny_opt) in neighbors {
            if let (Some(nx), Some(ny)) = (nx_opt, ny_opt) {
                let nidx = ny * width + nx;
                if !visited[nidx] && pixels[nidx] == target {
                    visited[nidx] = true;
                    stack.push((nx, ny));
                }
            }
        }
    }
    count
}

fn reference_blend_over_f64(dst: RgbaColor, src: RgbaColor) -> RgbaColor {
    if src.a == 0 {
        return dst;
    }
    if src.a == 255 || dst.a == 0 {
        return src;
    }
    let sa = src.a as f64 / 255.0;
    let da = dst.a as f64 / 255.0;
    let out_a = sa + da * (1.0 - sa);
    if out_a <= 0.0 {
        return RgbaColor::TRANSPARENT;
    }
    let r = (src.r as f64 * sa + dst.r as f64 * da * (1.0 - sa)) / out_a;
    let g = (src.g as f64 * sa + dst.g as f64 * da * (1.0 - sa)) / out_a;
    let b = (src.b as f64 * sa + dst.b as f64 * da * (1.0 - sa)) / out_a;
    RgbaColor::new(
        r.round().clamp(0.0, 255.0) as u8,
        g.round().clamp(0.0, 255.0) as u8,
        b.round().clamp(0.0, 255.0) as u8,
        (out_a * 255.0).round().clamp(0.0, 255.0) as u8,
    )
}

#[test]
fn boundary_stress_512x512_flood_fill_get_state_and_8x_export() {
    let mut state = StudioState::new_shared();
    let start = Instant::now();
    {
        let mut guard = state.lock().unwrap();
        guard
            .apply_create_canvas(512, 512, RgbaColor::rgb(10, 20, 30), false)
            .expect("512x512 creation");
        let filled = guard
            .apply_flood_fill(0, 0, RgbaColor::rgb(40, 50, 60))
            .expect("512x512 flood_fill from (0,0)");
        assert_eq!(filled, 512 * 512);
        let filled2 = guard
            .apply_flood_fill(511, 511, RgbaColor::rgb(70, 80, 90))
            .expect("512x512 flood_fill from (w-1,h-1)");
        assert_eq!(filled2, 512 * 512);
        assert_eq!(
            guard.doc.get_pixel(256, 256),
            Some(RgbaColor::rgb(70, 80, 90))
        );
    }
    let flood_elapsed = start.elapsed();
    assert!(
        flood_elapsed < Duration::from_secs(5),
        "512x512 flood fills took too long: {:?}",
        flood_elapsed
    );

    // get_canvas_state on 512x512 must omit `rows` (> 4096 pixels) and include non_transparent_pixels.
    let get_req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": { "name": "get_canvas_state", "arguments": { "include_pixels": true } }
    });
    let outcome = handle_jsonrpc_value_with_outcome(get_req, &state, None);
    assert!(!outcome.mutated);
    let resp = outcome.response.unwrap();
    assert_eq!(resp["result"]["isError"], false);
    let parsed: Value =
        serde_json::from_str(resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(parsed["width"], 512);
    assert_eq!(parsed["height"], 512);
    assert!(parsed.get("rows").is_none(), "rows must be omitted for >4096 pixels");
    assert_eq!(
        parsed["non_transparent_pixels"].as_array().unwrap().len(),
        512 * 512
    );

    // 8x PNG export of 512x512 -> 4096x4096
    let doc = state.lock().unwrap().doc.clone();
    let png_bytes = export_frame_png_bytes(&doc, 0, 8).expect("8x export of 512x512");
    let img = image::load_from_memory(&png_bytes)
        .expect("decode 4096x4096 PNG")
        .to_rgba8();
    assert_eq!(img.dimensions(), (4096, 4096));
    assert_eq!(img.get_pixel(0, 0).0, [70, 80, 90, 255]);
    assert_eq!(img.get_pixel(4095, 4095).0, [70, 80, 90, 255]);

    // Overflow and MAX_EXPORT_PIXELS limit protection in export
    assert!(scale_nearest(&vec![RgbaColor::BLACK; 4], 2, 2, u32::MAX).is_err());
    assert!(scale_nearest(&[RgbaColor::BLACK], 1, 1, 16384).is_err());
    assert!(render_sprite_sheet(&doc, u32::MAX, None).is_err());
    assert!(render_sprite_sheet(&doc, 8, Some(u32::MAX)).is_err());
    let small = CanvasDocument::new_canvas(2, 2, RgbaColor::BLACK).unwrap();
    assert!(render_sprite_sheet(&small, 1, Some(u32::MAX)).is_err());
    let doc_1x1 = CanvasDocument::new_canvas(1, 1, RgbaColor::BLACK).unwrap();
    assert!(render_sprite_sheet(&doc_1x1, 1, Some(u32::MAX)).is_err());
    let _ = &mut state;
}

#[test]
fn integer_boundaries_set_pixels_fill_rect_and_flood_fill() {
    let mut state = StudioState::new();
    state
        .apply_create_canvas(8, 8, RgbaColor::TRANSPARENT, false)
        .unwrap();
    state.history.clear();
    let rev0 = state.revision;

    let red = RgbaColor::rgb(255, 0, 0);
    let blue = RgbaColor::rgb(0, 0, 255);
    let green = RgbaColor::rgb(0, 255, 0);

    // set_pixels with i32::MIN and i32::MAX
    let (applied, oob) = state.apply_set_pixels(&[(i32::MIN, 0, red), (i32::MAX, i32::MAX, red)]);
    assert_eq!((applied, oob), (0, 2));
    assert_eq!(state.revision, rev0);
    assert!(!state.history.can_undo());

    // fill_rect with x = -5, w = 10 -> covers x in 0..5 (5 cols * 4 rows = 20)
    let written = state.apply_fill_rect(-5, 2, 10, 4, red);
    assert_eq!(written, 20);
    for y in 2..6 {
        for x in 0..5 {
            assert_eq!(state.doc.get_pixel(x, y), Some(red));
        }
        assert_eq!(state.doc.get_pixel(5, y), Some(RgbaColor::TRANSPARENT));
    }

    // fill_rect with x = i32::MAX, w = u32::MAX -> completely outside 8x8, no overflow
    assert_eq!(state.apply_fill_rect(i32::MAX, 0, u32::MAX, u32::MAX, blue), 0);
    assert_eq!(state.apply_fill_rect(0, i32::MAX, u32::MAX, u32::MAX, blue), 0);

    // fill_rect with x = i32::MIN, w = 10 -> x1 = -2147483638 < 0 -> 0 pixels
    assert_eq!(state.apply_fill_rect(i32::MIN, 0, 10, 10, blue), 0);

    // fill_rect with x = i32::MIN, w = u32::MAX -> covers x in 0..8
    let full_w = state.apply_fill_rect(i32::MIN, 0, u32::MAX, 1, green);
    assert_eq!(full_w, 8);
    for x in 0..8 {
        assert_eq!(state.doc.get_pixel(x, 0), Some(green));
    }

    // flood_fill corners and OOB
    assert!(state.apply_flood_fill(8, 7, blue).is_err());
    assert!(state.apply_flood_fill(7, 8, blue).is_err());
    assert!(state.apply_flood_fill(i32::MIN, i32::MAX, blue).is_err());
    assert_eq!(state.apply_flood_fill(0, 0, green).unwrap(), 0);
    assert_eq!(state.apply_flood_fill(7, 7, blue).unwrap(), 36);

    // MCP i64 overflow rejection (-32602)
    let shared = StudioState::new_shared();
    let bad_x = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {
            "name": "set_pixels",
            "arguments": { "pixels": [{ "x": (i32::MAX as i64) + 1, "y": 0, "hex": "#FF0000" }] }
        }
    });
    let r_bad_x = handle_jsonrpc_value_with_outcome(bad_x, &shared, None).response.unwrap();
    assert_eq!(r_bad_x["error"]["code"], INVALID_PARAMS);

    let bad_w = json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": {
            "name": "fill_rect",
            "arguments": { "x": 0, "y": 0, "w": (u32::MAX as i64) + 1, "h": 1, "hex": "#FF0000" }
        }
    });
    let r_bad_w = handle_jsonrpc_value_with_outcome(bad_w, &shared, None).response.unwrap();
    assert_eq!(r_bad_w["error"]["code"], INVALID_PARAMS);
}

#[test]
fn concurrent_http_mcp_threads_no_deadlock_monotonic_revision_and_valid_state() {
    let state = StudioState::new_shared();
    let (repaints, cb) = repaint_counter();
    let mut handle = start_http_server("127.0.0.1:0".parse().unwrap(), state.clone(), cb).unwrap();
    let url = format!("http://127.0.0.1:{}/mcp", handle.port);

    // Initialize a 16x16 canvas
    let init_agent = ureq::Agent::new();
    let init_resp: Value = init_agent
        .post(&url)
        .set("Content-Type", "application/json")
        .send_string(
            &json!({
                "jsonrpc": "2.0",
                "id": 0,
                "method": "tools/call",
                "params": { "name": "create_canvas", "arguments": { "width": 16, "height": 16 } }
            })
            .to_string(),
        )
        .unwrap()
        .into_json()
        .unwrap();
    assert_eq!(init_resp["result"]["isError"], false);

    let thread_count = 8usize;
    let barrier = Arc::new(Barrier::new(thread_count));
    let mut joins = Vec::new();

    for tid in 0..thread_count {
        let url = url.clone();
        let barrier = barrier.clone();
        joins.push(std::thread::spawn(move || {
            let agent = ureq::Agent::new();
            barrier.wait();

            for step in 0..15 {
                let req = match (tid + step) % 4 {
                    0 => json!({
                        "jsonrpc": "2.0",
                        "id": step,
                        "method": "tools/call",
                        "params": {
                            "name": "set_pixels",
                            "arguments": {
                                "pixels": [{ "x": (tid * 2) as i32 % 16, "y": step as i32 % 16, "hex": "#FF004D" }]
                            }
                        }
                    }),
                    1 => json!({
                        "jsonrpc": "2.0",
                        "id": step,
                        "method": "tools/call",
                        "params": {
                            "name": "manage_layer",
                            "arguments": { "action": "create", "name": format!("T{}_{}", tid, step) }
                        }
                    }),
                    2 => json!({
                        "jsonrpc": "2.0",
                        "id": step,
                        "method": "tools/call",
                        "params": {
                            "name": "get_canvas_state",
                            "arguments": { "include_pixels": true }
                        }
                    }),
                    _ => json!({
                        "jsonrpc": "2.0",
                        "id": step,
                        "method": "tools/call",
                        "params": {
                            "name": "create_canvas",
                            "arguments": { "width": 16, "height": 16, "preserve_existing": true }
                        }
                    }),
                };

                let resp = agent
                    .post(&url)
                    .set("Content-Type", "application/json")
                    .send_string(&req.to_string())
                    .expect("concurrent POST /mcp");
                assert_eq!(resp.status(), 200);
                let val: Value = resp.into_json().expect("valid JSON response");
                assert!(val.get("result").is_some(), "unexpected error: {}", val);
            }
        }));
    }

    for j in joins {
        j.join().expect("worker thread must not panic");
    }

    let guard = state.lock().unwrap();
    assert_eq!(guard.doc.width, 16);
    assert_eq!(guard.doc.height, 16);
    assert!(guard.revision >= 60, "expected monotonic revision growth, got {}", guard.revision);
    assert!(repaints.load(Ordering::SeqCst) >= 60);
    let comp = guard.doc.composite_frame(0).expect("valid composite after concurrent edits");
    assert_eq!(comp.len(), 256);
    let expected_layers = guard.doc.frames[0].layers.len();
    for frame in &guard.doc.frames {
        assert_eq!(frame.layers.len(), expected_layers);
        for layer in &frame.layers {
            assert_eq!(layer.pixels.len(), 256);
        }
    }
    drop(guard);

    handle.shutdown();
}

#[test]
fn malformed_http_sse_drop_oversized_stdio_and_bridge_probes() {
    let state = StudioState::new_shared();
    let (_, cb) = repaint_counter();
    let mut handle = start_http_server("127.0.0.1:0".parse().unwrap(), state.clone(), cb).unwrap();
    let base = format!("http://127.0.0.1:{}", handle.port);
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(3))
        .build();

    // 1. Malformed JSON and empty body on POST /mcp
    let bad_json_resp: Value = agent
        .post(&format!("{}/mcp", base))
        .set("Content-Type", "application/json")
        .send_string("{not json")
        .unwrap()
        .into_json()
        .unwrap();
    assert_eq!(bad_json_resp["error"]["code"], PARSE_ERROR);

    let empty_body_resp: Value = agent
        .post(&format!("{}/mcp", base))
        .set("Content-Type", "application/json")
        .send_string("")
        .unwrap()
        .into_json()
        .unwrap();
    assert_eq!(empty_body_resp["error"]["code"], PARSE_ERROR);

    let non_utf8_resp: Value = agent
        .post(&format!("{}/mcp", base))
        .set("Content-Type", "application/json")
        .send_bytes(&[0xFF, 0xFE, 0x00])
        .unwrap()
        .into_json()
        .unwrap();
    assert_eq!(non_utf8_resp["error"]["code"], PARSE_ERROR);

    // 2. Unknown HTTP method & unknown route
    let put_mcp = agent.put(&format!("{}/mcp", base)).call();
    assert!(matches!(put_mcp, Err(ureq::Error::Status(405, _))));

    let unknown_route = agent.get(&format!("{}/nope", base)).call();
    assert!(matches!(unknown_route, Err(ureq::Error::Status(404, _))));

    // 3. SSE connect + abrupt drop -> server stays healthy and shuts down cleanly without hanging
    let sse_stream = agent.get(&format!("{}/sse", base)).call().unwrap();
    let mut reader = BufReader::new(sse_stream.into_reader());
    let mut line = String::new();
    let mut endpoint = String::new();
    for _ in 0..8 {
        line.clear();
        if reader.read_line(&mut line).unwrap() == 0 {
            break;
        }
        if let Some(rest) = line.trim().strip_prefix("data:") {
            endpoint = rest.trim().to_string();
            break;
        }
    }
    assert!(endpoint.starts_with("/message?sessionId="));
    // Abruptly drop SSE client
    drop(reader);

    // Open a /mcp SSE stream and leave it open across shutdown to verify no hang!
    let _dangling_mcp_sse = agent
        .get(&format!("{}/mcp", base))
        .set("Accept", "text/event-stream")
        .call()
        .unwrap();

    // 4. Oversized valid request (~4,096 pixels in one set_pixels call) over bridge + stdio
    let big_pixels: Vec<Value> = (0..4096)
        .map(|i| json!({ "x": i % 64, "y": i / 64, "hex": "#123456" }))
        .collect();
    let create_64 = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": { "name": "create_canvas", "arguments": { "width": 64, "height": 64 } }
    })
    .to_string();
    let big_set = json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": { "name": "set_pixels", "arguments": { "pixels": big_pixels } }
    })
    .to_string();
    assert!(big_set.len() > 100_000);

    let bridge_input = format!("\r\n   \r\n{}\r\n{}\r\n", create_64, big_set);
    let mut bridge_out = Vec::new();
    run_bridge_loop(
        Cursor::new(bridge_input.as_bytes()),
        &mut bridge_out,
        &format!("{}/mcp", base),
    )
    .expect("bridge handles CRLF, empty lines, and >100KB payload");
    let bridge_lines: Vec<&str> = std::str::from_utf8(&bridge_out).unwrap().lines().collect();
    assert_eq!(bridge_lines.len(), 2);
    let r2: Value = serde_json::from_str(bridge_lines[1]).unwrap();
    let summary: Value =
        serde_json::from_str(r2["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(summary["applied"], 4096);

    // Same oversized + CRLF check on run_stdio_loop
    let stdio_state = StudioState::new_shared();
    let mut stdio_out = Vec::new();
    run_stdio_loop(
        Cursor::new(bridge_input.as_bytes()),
        &mut stdio_out,
        stdio_state.clone(),
        None,
    )
    .expect("stdio handles CRLF, empty lines, and >100KB payload");
    let stdio_lines: Vec<&str> = std::str::from_utf8(&stdio_out).unwrap().lines().collect();
    assert_eq!(stdio_lines.len(), 2);
    assert_eq!(
        stdio_state.lock().unwrap().doc.get_pixel(63, 63),
        Some(RgbaColor::rgb(0x12, 0x34, 0x56))
    );

    drop(_dangling_mcp_sse);
    let t_shut = Instant::now();
    handle.shutdown();
    assert!(
        t_shut.elapsed() < Duration::from_secs(2),
        "HTTP server shutdown hung for {:?}",
        t_shut.elapsed()
    );
}

#[test]
fn reference_differential_flood_fill_checkerboard_spiral_and_rings() {
    let fill = RgbaColor::rgb(255, 80, 10);
    let wall = RgbaColor::rgb(20, 20, 20);
    let alt = RgbaColor::rgb(10, 180, 220);

    // 1. 16x16 Checkerboard (each cell is isolated 4-connected region of size 1)
    let mut doc = CanvasDocument::new_canvas(16, 16, RgbaColor::TRANSPARENT).unwrap();
    for y in 0..16 {
        for x in 0..16 {
            let c = if (x + y) % 2 == 0 { wall } else { alt };
            doc.set_pixel(x, y, c);
        }
    }
    let mut ref_px = doc.active_layer_ref().pixels.clone();
    assert_eq!(doc.flood_fill(5, 5, fill).unwrap(), reference_flood_fill(&mut ref_px, 16, 16, 5, 5, fill));
    assert_eq!(doc.active_layer_ref().pixels, ref_px);

    // 2. 33x33 Spiral / labyrinth
    let mut spiral = CanvasDocument::new_canvas(33, 33, RgbaColor::TRANSPARENT).unwrap();
    for y in 0..33 {
        for x in 0..33 {
            spiral.set_pixel(x, y, wall);
        }
    }
    // Carve an inward 4-connected spiral corridor
    let mut x = 1i32;
    let mut y = 1i32;
    let mut min_x = 1i32;
    let mut max_x = 31i32;
    let mut min_y = 1i32;
    let mut max_y = 31i32;
    spiral.set_pixel(x, y, RgbaColor::TRANSPARENT);
    while min_x <= max_x && min_y <= max_y {
        while x < max_x {
            x += 1;
            spiral.set_pixel(x, y, RgbaColor::TRANSPARENT);
        }
        min_y += 2;
        while y < max_y {
            y += 1;
            spiral.set_pixel(x, y, RgbaColor::TRANSPARENT);
        }
        max_x -= 2;
        if min_x > max_x || min_y > max_y {
            break;
        }
        while x > min_x {
            x -= 1;
            spiral.set_pixel(x, y, RgbaColor::TRANSPARENT);
        }
        max_y -= 2;
        while y > min_y {
            y -= 1;
            spiral.set_pixel(x, y, RgbaColor::TRANSPARENT);
        }
        min_x += 2;
    }
    let mut ref_spiral = spiral.active_layer_ref().pixels.clone();
    let got_spiral = spiral.flood_fill(1, 1, fill).unwrap();
    let exp_spiral = reference_flood_fill(&mut ref_spiral, 33, 33, 1, 1, fill);
    assert_eq!(got_spiral, exp_spiral);
    assert_eq!(spiral.active_layer_ref().pixels, ref_spiral);

    // 3. 31x31 Concentric rings
    let mut rings = CanvasDocument::new_canvas(31, 31, RgbaColor::TRANSPARENT).unwrap();
    for y in 0..31i32 {
        for x in 0..31i32 {
            let d = (x - 15).abs().max((y - 15).abs());
            let c = if d % 2 == 0 { wall } else { alt };
            rings.set_pixel(x, y, c);
        }
    }
    let mut ref_rings = rings.active_layer_ref().pixels.clone();
    let got_rings = rings.flood_fill(10, 15, fill).unwrap();
    let exp_rings = reference_flood_fill(&mut ref_rings, 31, 31, 10, 15, fill);
    assert_eq!(got_rings, exp_rings);
    assert_eq!(rings.active_layer_ref().pixels, ref_rings);
}

#[test]
fn reference_differential_porter_duff_and_export_roundtrip() {
    let mut doc = CanvasDocument::new_canvas(5, 4, RgbaColor::new(12, 34, 56, 180)).unwrap();
    doc.manage_layer("create", "L2").unwrap();
    doc.manage_layer("create", "L3").unwrap();
    doc.manage_layer("create", "L4").unwrap();

    let layer_colors = [
        RgbaColor::new(12, 34, 56, 180),
        RgbaColor::new(255, 64, 32, 128),
        RgbaColor::new(32, 220, 160, 77),
        RgbaColor::new(200, 100, 250, 211),
    ];

    for (li, &c) in layer_colors.iter().enumerate() {
        doc.active_layer = li;
        doc.fill_rect(0, 0, 5, 4, c);
        // Also place edge alphas
        doc.set_pixel(0, 0, RgbaColor::new(255, 0, 0, 0));
        doc.set_pixel(1, 0, RgbaColor::new(10, 20, 30, 1));
        doc.set_pixel(2, 0, RgbaColor::new(240, 250, 10, 254));
        if li == 3 {
            doc.set_pixel(3, 0, RgbaColor::new(9, 8, 7, 255));
        }
    }

    let comp = doc.composite_frame(0).unwrap();
    for y in 0..4usize {
        for x in 0..5usize {
            let idx = y * 5 + x;
            let mut ref_out = RgbaColor::TRANSPARENT;
            for l in &doc.frames[0].layers {
                ref_out = reference_blend_over_f64(ref_out, l.pixels[idx]);
            }
            let got = comp[idx];
            assert_eq!(got, ref_out, "composite_frame must match f64 Porter-Duff at ({},{})", x, y);
            let mut chain = RgbaColor::TRANSPARENT;
            for l in &doc.frames[0].layers {
                chain = blend_over(chain, l.pixels[idx]);
            }
            assert_eq!(got, chain);
        }
    }

    // Multi-frame (5 frames) sprite sheet differential check with columns = Some(3)
    for f in 1..5 {
        doc.add_frame();
        doc.active_layer = f % 4;
        doc.set_pixel(f as i32, (f % 4) as i32, RgbaColor::rgb(40 * f as u8, 255 - 30 * f as u8, 123));
    }

    for &scale in &EXPORT_SCALE_PRESETS {
        // Single frame round-trip
        let frame_png = export_frame_png_bytes(&doc, 0, scale).unwrap();
        let frame_img = image::load_from_memory(&frame_png).unwrap().to_rgba8();
        assert_eq!(frame_img.dimensions(), (5 * scale, 4 * scale));
        for py in 0..(4 * scale) {
            for px in 0..(5 * scale) {
                let sx = (px / scale) as usize;
                let sy = (py / scale) as usize;
                let expected = comp[sy * 5 + sx];
                assert_eq!(
                    frame_img.get_pixel(px, py).0,
                    [expected.r, expected.g, expected.b, expected.a]
                );
            }
        }

        // Sprite sheet round-trip (5 frames in 3 cols x 2 rows)
        let sheet_png = export_sprite_sheet_png_bytes(&doc, scale, Some(3)).unwrap();
        let sheet_img = image::load_from_memory(&sheet_png).unwrap().to_rgba8();
        let cell_w = 5 * scale;
        let cell_h = 4 * scale;
        assert_eq!(sheet_img.dimensions(), (3 * cell_w, 2 * cell_h));

        let mut frame_comps = Vec::new();
        for fi in 0..5 {
            frame_comps.push(doc.composite_frame(fi).unwrap());
        }

        for py in 0..(2 * cell_h) {
            for px in 0..(3 * cell_w) {
                let col = px / cell_w;
                let row = py / cell_h;
                let frame_idx = (row * 3 + col) as usize;
                let expected = if frame_idx < 5 {
                    let sx = ((px % cell_w) / scale) as usize;
                    let sy = ((py % cell_h) / scale) as usize;
                    frame_comps[frame_idx][sy * 5 + sx]
                } else {
                    RgbaColor::TRANSPARENT
                };
                assert_eq!(
                    sheet_img.get_pixel(px, py).0,
                    [expected.r, expected.g, expected.b, expected.a],
                    "sheet mismatch at ({},{}) scale={}",
                    px,
                    py,
                    scale
                );
            }
        }
    }
}

#[test]
fn probe_zero_mutation_set_pixels_and_fill_rect_behavior() {
    let state = StudioState::new_shared();
    {
        let mut g = state.lock().unwrap();
        g.apply_create_canvas(4, 4, RgbaColor::TRANSPARENT, false)
            .unwrap();
        g.history.clear();
        g.last_mcp_tool = None;
    }
    let rev_before = state.lock().unwrap().revision;
    let (repaints, cb) = repaint_counter();

    // 1. set_pixels with empty array
    let empty_set = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": { "name": "set_pixels", "arguments": { "pixels": [] } }
    });
    let out1 = handle_jsonrpc_value_with_outcome(empty_set, &state, Some(&cb));
    assert!(!out1.mutated, "empty set_pixels must not report mutation");

    // 2. set_pixels with all OOB
    let oob_set = json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": { "name": "set_pixels", "arguments": { "pixels": [{ "x": -1, "y": 0, "hex": "#FF0000" }] } }
    });
    let out2 = handle_jsonrpc_value_with_outcome(oob_set, &state, Some(&cb));
    assert!(!out2.mutated, "all-OOB set_pixels must not report mutation");

    // 3. fill_rect with w=0
    let zero_rect = json!({
        "jsonrpc": "2.0",
        "id": 3,
        "method": "tools/call",
        "params": { "name": "fill_rect", "arguments": { "x": 0, "y": 0, "w": 0, "h": 4, "hex": "#FF0000" } }
    });
    let out3 = handle_jsonrpc_value_with_outcome(zero_rect, &state, Some(&cb));
    assert!(!out3.mutated, "w=0 fill_rect must not report mutation");

    // 4. fill_rect completely OOB
    let oob_rect = json!({
        "jsonrpc": "2.0",
        "id": 4,
        "method": "tools/call",
        "params": { "name": "fill_rect", "arguments": { "x": 100, "y": 100, "w": 4, "h": 4, "hex": "#FF0000" } }
    });
    let out4 = handle_jsonrpc_value_with_outcome(oob_rect, &state, Some(&cb));
    assert!(!out4.mutated, "OOB fill_rect must not report mutation");

    // 5. flood_fill same-color no-op (canvas is transparent at (0, 0))
    let noop_flood = json!({
        "jsonrpc": "2.0",
        "id": 5,
        "method": "tools/call",
        "params": { "name": "flood_fill", "arguments": { "x": 0, "y": 0, "hex": "transparent" } }
    });
    let out5 = handle_jsonrpc_value_with_outcome(noop_flood, &state, Some(&cb));
    assert!(!out5.mutated, "same-color flood_fill must not report mutation");

    let guard = state.lock().unwrap();
    assert_eq!(guard.revision, rev_before);
    assert!(!guard.history.can_undo());
    assert_eq!(repaints.load(Ordering::SeqCst), 0);
    assert_eq!(guard.last_mcp_tool, None);
}

#[test]
fn rows_4096_boundary_and_protocol_edge_cases() {
    let state = StudioState::new_shared();

    // Exact 4096 pixels (64x64) -> `rows` included
    handle_jsonrpc_value_with_outcome(
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": { "name": "create_canvas", "arguments": { "width": 64, "height": 64 } }
        }),
        &state,
        None,
    );
    let r_64 = handle_jsonrpc_value_with_outcome(
        json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": { "name": "get_canvas_state", "arguments": {} }
        }),
        &state,
        None,
    )
    .response
    .unwrap();
    let s_64: Value =
        serde_json::from_str(r_64["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(s_64["rows"].as_array().unwrap().len(), 64);

    // 4097 pixels (1x4097 -> invalid height > 512, so use 65x64 = 4160, and 17x241 = 4097)
    handle_jsonrpc_value_with_outcome(
        json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": { "name": "create_canvas", "arguments": { "width": 17, "height": 241 } }
        }),
        &state,
        None,
    );
    let r_4097 = handle_jsonrpc_value_with_outcome(
        json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": { "name": "get_canvas_state", "arguments": {} }
        }),
        &state,
        None,
    )
    .response
    .unwrap();
    let s_4097: Value =
        serde_json::from_str(r_4097["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert!(s_4097.get("rows").is_none(), "4097 pixels must omit rows");

    // Protocol edge cases: bool id -> -32600, primitive params -> -32602
    let bool_id = handle_jsonrpc_value_with_outcome(
        json!({ "jsonrpc": "2.0", "id": true, "method": "ping" }),
        &state,
        None,
    )
    .response
    .unwrap();
    assert_eq!(bool_id["error"]["code"], pivxel::mcp::INVALID_REQUEST);

    let prim_params = handle_jsonrpc_value_with_outcome(
        json!({ "jsonrpc": "2.0", "id": 5, "method": "ping", "params": 42 }),
        &state,
        None,
    )
    .response
    .unwrap();
    assert_eq!(prim_params["error"]["code"], INVALID_PARAMS);

    // Batch of only notifications -> None on stdio/outcome and 202 over HTTP bridge
    let notif_batch = handle_jsonrpc_value_with_outcome(
        json!([{ "jsonrpc": "2.0", "method": "notifications/initialized" }]),
        &state,
        None,
    );
    assert!(notif_batch.response.is_none());
}
