use std::io::{BufRead, BufReader, Cursor};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use serde_json::{json, Value};

use pivxel::canvas::{parse_hex_color, RepaintCallback, RgbaColor, StudioState};
use pivxel::mcp::{
    run_bridge_loop, run_stdio_loop, start_http_server, INVALID_PARAMS, INVALID_REQUEST,
    METHOD_NOT_FOUND, PARSE_ERROR, SERVER_ERROR,
};

fn repaint_counter() -> (Arc<AtomicUsize>, RepaintCallback) {
    let count = Arc::new(AtomicUsize::new(0));
    let clone = count.clone();
    let cb: RepaintCallback = Arc::new(move || {
        clone.fetch_add(1, Ordering::SeqCst);
    });
    (count, cb)
}

fn run_stdio_lines(
    requests: &[&str],
    state: pivxel::canvas::SharedStudioState,
    repaint: Option<RepaintCallback>,
) -> Vec<Value> {
    let mut joined = String::new();
    for line in requests {
        joined.push_str(line);
        joined.push('\n');
    }
    let mut out = Vec::new();
    run_stdio_loop(Cursor::new(joined.as_bytes()), &mut out, state, repaint)
        .expect("run_stdio_loop should succeed");
    let text = String::from_utf8(out).expect("stdio output must be valid UTF-8");
    text.lines()
        .map(|l| serde_json::from_str::<Value>(l).expect("each stdio line must be valid JSON"))
        .collect()
}

#[test]
fn stdio_loop_protocol_errors_notifications_all_tools_and_repaint_callback() {
    let state = StudioState::new_shared();
    let (repaints, cb) = repaint_counter();

    // 1. Initialize negotiation (2024-11-05 vs 2025-03-26), notifications, ping, tools/list
    let init_2024 = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": { "protocolVersion": "2024-11-05" }
    })
    .to_string();
    let init_default = json!({
        "jsonrpc": "2.0",
        "id": "req-2",
        "method": "initialize",
        "params": { "protocolVersion": "2020-01-01" }
    })
    .to_string();
    let init_2025 = json!({
        "jsonrpc": "2.0",
        "id": 3,
        "method": "initialize",
        "params": { "protocolVersion": "2025-06-18" }
    })
    .to_string();
    let notif_init = json!({
        "jsonrpc": "2.0",
        "method": "notifications/initialized"
    })
    .to_string();
    let notif_cancel = json!({
        "jsonrpc": "2.0",
        "method": "notifications/cancelled",
        "params": { "requestId": 1 }
    })
    .to_string();
    let ping_req = json!({
        "jsonrpc": "2.0",
        "id": null,
        "method": "ping"
    })
    .to_string();
    let tools_list = json!({
        "jsonrpc": "2.0",
        "id": 4,
        "method": "tools/list"
    })
    .to_string();

    let responses = run_stdio_lines(
        &[
            "",
            "   ",
            &init_2024,
            &notif_init,
            &init_default,
            &notif_cancel,
            &init_2025,
            &ping_req,
            &tools_list,
        ],
        state.clone(),
        Some(cb.clone()),
    );

    assert_eq!(responses.len(), 5, "notifications must not emit replies");
    assert_eq!(responses[0]["id"], 1);
    assert_eq!(responses[0]["result"]["protocolVersion"], "2024-11-05");
    assert_eq!(responses[0]["result"]["serverInfo"]["name"], "pivxel");
    assert_eq!(
        responses[0]["result"]["capabilities"]["tools"]["listChanged"],
        false
    );

    assert_eq!(responses[1]["id"], "req-2");
    assert_eq!(responses[1]["result"]["protocolVersion"], "2025-03-26");

    assert_eq!(responses[2]["id"], 3);
    assert_eq!(responses[2]["result"]["protocolVersion"], "2025-06-18");

    assert_eq!(responses[3]["id"], Value::Null);
    assert_eq!(responses[3]["result"], json!({}));

    let tools = responses[4]["result"]["tools"]
        .as_array()
        .expect("tools array");
    assert_eq!(tools.len(), 34);
    let tool_names: Vec<&str> = tools
        .iter()
        .filter_map(|t| t.get("name").and_then(|v| v.as_str()))
        .collect();
    for expected in [
        "create_canvas",
        "set_pixels",
        "fill_rect",
        "flood_fill",
        "set_palette",
        "manage_layer",
        "get_canvas_state",
    ] {
        assert!(
            tool_names.contains(&expected),
            "missing tool '{}' in tools/list",
            expected
        );
    }
    assert_eq!(repaints.load(Ordering::SeqCst), 0);

    // 2. JSON-RPC protocol error cases (-32700, -32600, -32601, -32602)
    let bad_version = json!({"jsonrpc": "1.0", "id": 10, "method": "ping"}).to_string();
    let empty_batch = "[]";
    let unknown_method = json!({"jsonrpc": "2.0", "id": 11, "method": "bogus/method"}).to_string();
    let unknown_tool = json!({
        "jsonrpc": "2.0",
        "id": 12,
        "method": "tools/call",
        "params": { "name": "nonexistent_tool", "arguments": {} }
    })
    .to_string();
    let missing_params = json!({
        "jsonrpc": "2.0",
        "id": 13,
        "method": "tools/call",
        "params": { "name": "create_canvas", "arguments": { "width": 8 } }
    })
    .to_string();
    let neg_width = json!({
        "jsonrpc": "2.0",
        "id": 14,
        "method": "tools/call",
        "params": { "name": "create_canvas", "arguments": { "width": -4, "height": 8 } }
    })
    .to_string();
    let neg_fill_wh = json!({
        "jsonrpc": "2.0",
        "id": 15,
        "method": "tools/call",
        "params": { "name": "fill_rect", "arguments": { "x": 0, "y": 0, "w": -1, "h": 2, "hex": "#FF0000" } }
    })
    .to_string();

    let err_resps = run_stdio_lines(
        &[
            "{not valid json",
            &bad_version,
            empty_batch,
            &unknown_method,
            &unknown_tool,
            &missing_params,
            &neg_width,
            &neg_fill_wh,
        ],
        state.clone(),
        Some(cb.clone()),
    );
    assert_eq!(err_resps[0]["error"]["code"], PARSE_ERROR);
    assert_eq!(err_resps[0]["id"], Value::Null);
    assert_eq!(err_resps[1]["error"]["code"], INVALID_REQUEST);
    assert_eq!(err_resps[1]["id"], 10);
    assert_eq!(err_resps[2]["error"]["code"], INVALID_REQUEST);
    assert_eq!(err_resps[3]["error"]["code"], METHOD_NOT_FOUND);
    assert_eq!(err_resps[4]["error"]["code"], INVALID_PARAMS);
    assert_eq!(err_resps[5]["error"]["code"], INVALID_PARAMS);
    assert_eq!(err_resps[6]["error"]["code"], INVALID_PARAMS);
    assert_eq!(err_resps[7]["error"]["code"], INVALID_PARAMS);
    assert_eq!(repaints.load(Ordering::SeqCst), 0);

    // 3. Domain errors (isError: true, no mutation / no repaint)
    let out_of_range_dim = json!({
        "jsonrpc": "2.0",
        "id": 20,
        "method": "tools/call",
        "params": { "name": "create_canvas", "arguments": { "width": 0, "height": 8 } }
    })
    .to_string();
    let bad_hex = json!({
        "jsonrpc": "2.0",
        "id": 21,
        "method": "tools/call",
        "params": {
            "name": "set_pixels",
            "arguments": {
                "pixels": [
                    { "x": 0, "y": 0, "hex": "#FF0000" },
                    { "x": 1, "y": 0, "hex": "#NOTHEX" }
                ]
            }
        }
    })
    .to_string();
    let oob_flood = json!({
        "jsonrpc": "2.0",
        "id": 22,
        "method": "tools/call",
        "params": { "name": "flood_fill", "arguments": { "x": -1, "y": 0, "hex": "#FF0000" } }
    })
    .to_string();
    let empty_palette = json!({
        "jsonrpc": "2.0",
        "id": 23,
        "method": "tools/call",
        "params": { "name": "set_palette", "arguments": { "colors": [] } }
    })
    .to_string();
    let delete_last_layer = json!({
        "jsonrpc": "2.0",
        "id": 24,
        "method": "tools/call",
        "params": { "name": "manage_layer", "arguments": { "action": "delete", "name": "Layer 1" } }
    })
    .to_string();

    let domain_resps = run_stdio_lines(
        &[
            &out_of_range_dim,
            &bad_hex,
            &oob_flood,
            &empty_palette,
            &delete_last_layer,
        ],
        state.clone(),
        Some(cb.clone()),
    );
    for resp in &domain_resps {
        assert_eq!(resp["result"]["isError"], true, "expected isError: {}", resp);
    }
    assert_eq!(repaints.load(Ordering::SeqCst), 0);
    assert_eq!(
        state.lock().unwrap().doc.get_pixel(0, 0),
        Some(RgbaColor::TRANSPARENT),
        "failed set_pixels batch must not partially mutate"
    );

    // 4. Full 7-tool end-to-end workflow + repaint callback counts
    let c1 = json!({
        "jsonrpc": "2.0",
        "id": 30,
        "method": "tools/call",
        "params": { "name": "create_canvas", "arguments": { "width": 6, "height": 4 } }
    })
    .to_string();
    let c2 = json!({
        "jsonrpc": "2.0",
        "id": 31,
        "method": "tools/call",
        "params": { "name": "set_palette", "arguments": { "colors": ["#000000", "#FF0000", "#00FF00", "#0000FF80"] } }
    })
    .to_string();
    let c3 = json!({
        "jsonrpc": "2.0",
        "id": 32,
        "method": "tools/call",
        "params": {
            "name": "set_pixels",
            "arguments": {
                "pixels": [
                    { "x": 0, "y": 0, "hex": "#FF0000" },
                    { "x": 99, "y": 0, "hex": "#FF0000" }
                ]
            }
        }
    })
    .to_string();
    let c4 = json!({
        "jsonrpc": "2.0",
        "id": 33,
        "method": "tools/call",
        "params": { "name": "fill_rect", "arguments": { "x": 2, "y": 0, "w": 2, "h": 4, "hex": "#00FF00" } }
    })
    .to_string();
    let c5 = json!({
        "jsonrpc": "2.0",
        "id": 34,
        "method": "tools/call",
        "params": { "name": "flood_fill", "arguments": { "x": 5, "y": 3, "hex": "#112233" } }
    })
    .to_string();
    let c6 = json!({
        "jsonrpc": "2.0",
        "id": 35,
        "method": "tools/call",
        "params": { "name": "manage_layer", "arguments": { "action": "create", "name": "Overlay" } }
    })
    .to_string();
    let c7 = json!({
        "jsonrpc": "2.0",
        "id": 36,
        "method": "tools/call",
        "params": {
            "name": "set_pixels",
            "arguments": {
                "pixels": [{ "x": 0, "y": 0, "hex": "#0000FF80" }]
            }
        }
    })
    .to_string();
    let c8 = json!({
        "jsonrpc": "2.0",
        "id": 37,
        "method": "tools/call",
        "params": { "name": "get_canvas_state", "arguments": {} }
    })
    .to_string();
    let c9 = json!({
        "jsonrpc": "2.0",
        "id": 38,
        "method": "tools/call",
        "params": { "name": "get_canvas_state", "arguments": { "include_pixels": false } }
    })
    .to_string();

    let workflow = run_stdio_lines(
        &[&c1, &c2, &c3, &c4, &c5, &c6, &c7, &c8, &c9],
        state.clone(),
        Some(cb.clone()),
    );
    assert_eq!(workflow.len(), 9);
    for resp in &workflow {
        assert_eq!(resp["result"]["isError"], false);
    }

    // 7 mutating calls (c1..c7); 2 read calls (c8, c9)
    assert_eq!(repaints.load(Ordering::SeqCst), 7);

    let set_px_summary: Value =
        serde_json::from_str(workflow[2]["result"]["content"][0]["text"].as_str().unwrap())
            .unwrap();
    assert_eq!(set_px_summary["applied"], 1);
    assert_eq!(set_px_summary["out_of_bounds"], 1);

    let state_full: Value =
        serde_json::from_str(workflow[7]["result"]["content"][0]["text"].as_str().unwrap())
            .unwrap();
    assert_eq!(state_full["width"], 6);
    assert_eq!(state_full["height"], 4);
    assert_eq!(state_full["active_frame"], 0);
    assert_eq!(state_full["frame_count"], 1);
    assert_eq!(state_full["active_layer"], "Overlay");
    assert_eq!(state_full["layers"].as_array().unwrap().len(), 2);
    assert_eq!(
        state_full["palette"],
        json!(["#000000", "#FF0000", "#00FF00", "#0000FF80"])
    );
    let rows = state_full["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0].as_array().unwrap().len(), 6);
    // (0,0) has #0000FF80 blended over #FF0000
    let blended_hex = rows[0][0].as_str().unwrap();
    assert_ne!(blended_hex, "#FF0000");
    assert_eq!(rows[0][2], "#00FF00");
    assert_eq!(rows[3][5], "#112233");
    assert!(!state_full["non_transparent_pixels"]
        .as_array()
        .unwrap()
        .is_empty());

    let state_compact: Value =
        serde_json::from_str(workflow[8]["result"]["content"][0]["text"].as_str().unwrap())
            .unwrap();
    assert!(state_compact.get("non_transparent_pixels").is_none());
    assert!(state_compact.get("rows").is_none());

    // Verify large canvas (> 4096 pixels) omits `rows` while keeping `non_transparent_pixels`
    let large_c = json!({
        "jsonrpc": "2.0",
        "id": 39,
        "method": "tools/call",
        "params": { "name": "create_canvas", "arguments": { "width": 65, "height": 65, "bg_color": "#010203" } }
    })
    .to_string();
    let large_state = run_stdio_lines(&[&large_c, &c8], state, Some(cb));
    let large_json: Value = serde_json::from_str(
        large_state[1]["result"]["content"][0]["text"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    assert!(large_json.get("non_transparent_pixels").is_some());
    assert!(large_json.get("rows").is_none());
}

#[test]
fn streamable_http_and_legacy_sse_endpoints() {
    let state = StudioState::new_shared();
    let (repaints, cb) = repaint_counter();
    let mut handle = start_http_server("127.0.0.1:0".parse().unwrap(), state.clone(), cb)
        .expect("start_http_server should bind ephemeral port");
    assert_ne!(handle.port, 0);

    let base = format!("http://127.0.0.1:{}", handle.port);
    let agent = ureq::Agent::new();

    // GET /health
    let health: Value = agent
        .get(&format!("{}/health", base))
        .call()
        .expect("GET /health")
        .into_json()
        .expect("parse health JSON");
    assert_eq!(health["status"], "ok");
    assert_eq!(health["app"], "pivxel");
    assert_eq!(health["port"], handle.port);

    // POST /mcp initialize
    let init_resp = agent
        .post(&format!("{}/mcp", base))
        .set("Content-Type", "application/json")
        .send_string(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26"}}"#,
        )
        .expect("POST /mcp initialize");
    assert_eq!(init_resp.status(), 200);
    let sid = init_resp
        .header("Mcp-Session-Id")
        .expect("Mcp-Session-Id response header")
        .to_string();
    assert!(!sid.is_empty());
    let init_json: Value = init_resp.into_json().unwrap();
    assert_eq!(init_json["result"]["protocolVersion"], "2025-03-26");

    // POST /mcp notification -> 202 Accepted (empty body)
    let notif_resp = agent
        .post(&format!("{}/mcp", base))
        .set("Content-Type", "application/json")
        .set("Mcp-Session-Id", &sid)
        .send_string(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#)
        .expect("POST /mcp notification");
    assert_eq!(notif_resp.status(), 202);
    assert_eq!(notif_resp.header("Mcp-Session-Id"), Some(sid.as_str()));

    // POST /mcp tools/list
    let list_json: Value = agent
        .post(&format!("{}/mcp", base))
        .set("Content-Type", "application/json")
        .set("Mcp-Session-Id", &sid)
        .send_string(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#)
        .expect("POST /mcp tools/list")
        .into_json()
        .unwrap();
    assert_eq!(list_json["result"]["tools"].as_array().unwrap().len(), 34);

    // POST /mcp batch request: create_canvas + notification + set_pixels + get_canvas_state
    let batch_payload = json!([
        {
            "jsonrpc": "2.0",
            "id": 10,
            "method": "tools/call",
            "params": { "name": "create_canvas", "arguments": { "width": 4, "height": 4, "bg_color": "#102030" } }
        },
        {
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        },
        {
            "jsonrpc": "2.0",
            "id": 11,
            "method": "tools/call",
            "params": { "name": "set_pixels", "arguments": { "pixels": [{ "x": 2, "y": 1, "hex": "#AABBCC" }] } }
        },
        {
            "jsonrpc": "2.0",
            "id": 12,
            "method": "tools/call",
            "params": { "name": "get_canvas_state", "arguments": {} }
        }
    ])
    .to_string();

    let batch_resp: Value = agent
        .post(&format!("{}/mcp", base))
        .set("Content-Type", "application/json")
        .set("Mcp-Session-Id", &sid)
        .send_string(&batch_payload)
        .expect("POST /mcp batch")
        .into_json()
        .unwrap();
    let batch_arr = batch_resp.as_array().expect("batch response array");
    assert_eq!(batch_arr.len(), 3, "notification in batch produces no entry");
    assert_eq!(batch_arr[0]["id"], 10);
    assert_eq!(batch_arr[1]["id"], 11);
    assert_eq!(batch_arr[2]["id"], 12);
    let live_state: Value =
        serde_json::from_str(batch_arr[2]["result"]["content"][0]["text"].as_str().unwrap())
            .unwrap();
    assert_eq!(live_state["width"], 4);
    assert_eq!(live_state["height"], 4);
    assert_eq!(live_state["rows"][0][0], "#102030");
    assert_eq!(live_state["rows"][1][2], "#AABBCC");
    assert_eq!(repaints.load(Ordering::SeqCst), 2);

    // GET /mcp SSE stream headers check
    let get_mcp = agent
        .get(&format!("{}/mcp", base))
        .set("Accept", "text/event-stream")
        .set("Mcp-Session-Id", &sid)
        .call()
        .expect("GET /mcp SSE");
    assert_eq!(get_mcp.status(), 200);
    let ct = get_mcp.header("Content-Type").unwrap_or("");
    assert!(
        ct.to_ascii_lowercase().contains("text/event-stream"),
        "expected text/event-stream, got '{}'",
        ct
    );
    assert_eq!(get_mcp.header("Mcp-Session-Id"), Some(sid.as_str()));
    drop(get_mcp);

    // Legacy SSE: GET /sse -> event: endpoint + POST /message?sessionId=... -> event: message
    let sse_resp = agent.get(&format!("{}/sse", base)).call().expect("GET /sse");
    assert_eq!(sse_resp.status(), 200);
    let mut reader = BufReader::new(sse_resp.into_reader());
    let mut line = String::new();
    let mut saw_endpoint_event = false;
    let mut endpoint_uri = String::new();
    for _ in 0..10 {
        line.clear();
        if reader.read_line(&mut line).unwrap() == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed == "event: endpoint" {
            saw_endpoint_event = true;
        } else if let Some(rest) = trimmed.strip_prefix("data:") {
            let candidate = rest.trim();
            if candidate.starts_with("/message?sessionId=") {
                endpoint_uri = candidate.to_string();
                break;
            }
        }
    }
    assert!(saw_endpoint_event);
    assert!(endpoint_uri.starts_with("/message?sessionId="));

    // Notification over /message?sessionId=... -> 202 and no SSE message event emitted
    let sse_notif = agent
        .post(&format!("{}{}", base, endpoint_uri))
        .set("Content-Type", "application/json")
        .send_string(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#)
        .expect("POST /message notification");
    assert_eq!(sse_notif.status(), 202);

    // Request over /message?sessionId=... -> 202 and SSE message event delivered
    let sse_call = agent
        .post(&format!("{}{}", base, endpoint_uri))
        .set("Content-Type", "application/json")
        .send_string(
            r##"{"jsonrpc":"2.0","id":88,"method":"tools/call","params":{"name":"fill_rect","arguments":{"x":0,"y":0,"w":2,"h":2,"hex":"#FF8800"}}}"##,
        )
        .expect("POST /message tools/call");
    assert_eq!(sse_call.status(), 202);

    let mut saw_message_event = false;
    let mut msg_data = String::new();
    for _ in 0..15 {
        line.clear();
        if reader.read_line(&mut line).unwrap() == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed == "event: message" {
            saw_message_event = true;
        } else if let Some(rest) = trimmed.strip_prefix("data:") {
            let candidate = rest.trim();
            if candidate.starts_with('{') {
                msg_data = candidate.to_string();
                break;
            }
        }
    }
    assert!(saw_message_event);
    let sse_val: Value = serde_json::from_str(&msg_data).expect("valid SSE JSON-RPC message");
    assert_eq!(sse_val["id"], 88);
    assert_eq!(sse_val["result"]["isError"], false);
    assert_eq!(
        state.lock().unwrap().doc.get_pixel(0, 0),
        Some(parse_hex_color("#FF8800").unwrap())
    );

    // Unknown sessionId -> 404
    let missing_sid = agent
        .post(&format!("{}/message?sessionId=unknown-session-999", base))
        .set("Content-Type", "application/json")
        .send_string(r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#);
    assert!(matches!(missing_sid, Err(ureq::Error::Status(404, _))));

    // Omitted sessionId -> 200 direct JSON
    let direct_resp = agent
        .post(&format!("{}/message", base))
        .set("Content-Type", "application/json")
        .send_string(r#"{"jsonrpc":"2.0","id":99,"method":"ping"}"#)
        .expect("POST /message without sessionId");
    assert_eq!(direct_resp.status(), 200);
    let direct_json: Value = direct_resp.into_json().unwrap();
    assert_eq!(direct_json["id"], 99);
    assert_eq!(direct_json["result"], json!({}));

    // DELETE /mcp -> 204
    let del = agent
        .delete(&format!("{}/mcp", base))
        .set("Mcp-Session-Id", &sid)
        .call()
        .expect("DELETE /mcp");
    assert_eq!(del.status(), 204);

    drop(reader);
    handle.shutdown();
}

#[test]
fn mcp_bridge_forwards_to_http_server_and_emits_server_error_when_unreachable() {
    let state = StudioState::new_shared();
    let (repaints, cb) = repaint_counter();
    let mut handle = start_http_server("127.0.0.1:0".parse().unwrap(), state.clone(), cb)
        .expect("start_http_server");
    let target_url = format!("http://127.0.0.1:{}/mcp", handle.port);

    let lines = [
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-03-26"}}).to_string(),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}).to_string(),
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "create_canvas", "arguments": {"width": 5, "height": 5}}}).to_string(),
        json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "set_pixels", "arguments": {"pixels": [{"x": 2, "y": 3, "hex": "#29ADFF"}]}}}).to_string(),
        json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"name": "get_canvas_state", "arguments": {}}}).to_string(),
    ];
    let mut input = String::new();
    for l in &lines {
        input.push_str(l);
        input.push('\n');
    }

    let mut output = Vec::new();
    run_bridge_loop(Cursor::new(input.as_bytes()), &mut output, &target_url)
        .expect("run_bridge_loop live");

    let text = String::from_utf8(output).unwrap();
    let out_lines: Vec<&str> = text.lines().collect();
    assert_eq!(out_lines.len(), 4, "notification produces no bridge output");

    let r1: Value = serde_json::from_str(out_lines[0]).unwrap();
    assert_eq!(r1["id"], 1);
    assert_eq!(r1["result"]["protocolVersion"], "2025-03-26");

    let r2: Value = serde_json::from_str(out_lines[1]).unwrap();
    assert_eq!(r2["id"], 2);
    assert_eq!(r2["result"]["isError"], false);

    let r3: Value = serde_json::from_str(out_lines[2]).unwrap();
    assert_eq!(r3["id"], 3);
    assert_eq!(r3["result"]["isError"], false);

    let r4: Value = serde_json::from_str(out_lines[3]).unwrap();
    assert_eq!(r4["id"], 4);
    let canvas_json: Value =
        serde_json::from_str(r4["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(canvas_json["width"], 5);
    assert_eq!(canvas_json["height"], 5);
    assert_eq!(canvas_json["rows"][3][2], "#29ADFF");

    assert_eq!(
        state.lock().unwrap().doc.get_pixel(2, 3),
        Some(RgbaColor::rgb(0x29, 0xAD, 0xFF))
    );
    assert_eq!(repaints.load(Ordering::SeqCst), 2);

    handle.shutdown();

    // Unreachable server: notifications produce no stdout; id: null and numeric id emit -32000
    let unreachable_input = concat!(
        "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n",
        "{\"jsonrpc\":\"2.0\",\"id\":null,\"method\":\"ping\"}\n",
        "{\"jsonrpc\":\"2.0\",\"id\":42,\"method\":\"tools/list\"}\n"
    );
    let mut err_output = Vec::new();
    run_bridge_loop(
        Cursor::new(unreachable_input.as_bytes()),
        &mut err_output,
        &target_url,
    )
    .expect("run_bridge_loop unreachable handles transport error gracefully");

    let err_text = String::from_utf8(err_output).unwrap();
    let err_lines: Vec<&str> = err_text.lines().collect();
    assert_eq!(err_lines.len(), 2);

    let e_null: Value = serde_json::from_str(err_lines[0]).unwrap();
    assert_eq!(e_null["id"], Value::Null);
    assert_eq!(e_null["error"]["code"], SERVER_ERROR);

    let e_42: Value = serde_json::from_str(err_lines[1]).unwrap();
    assert_eq!(e_42["id"], 42);
    assert_eq!(e_42["error"]["code"], SERVER_ERROR);
}
