use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use pivxel::canvas::StudioState;
use pivxel::mcp::SERVER_ERROR;
use pivxel::ui::status_bar::CLAUDE_TIER_NOTICE;
use pivxel::ui::timeline_panel::advance_playback;
use pivxel::ui::PlaybackState;

struct ChildGuard(Option<Child>);

impl ChildGuard {
    fn new(child: Child) -> Self {
        Self(Some(child))
    }

    fn kill_and_wait(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        self.kill_and_wait();
    }
}

fn pivxel_bin() -> &'static str {
    env!("CARGO_BIN_EXE_pivxel")
}

#[test]
fn cli_help_documents_all_mcp_flags() {
    let output = Command::new(pivxel_bin())
        .arg("--help")
        .output()
        .expect("run pivxel --help");
    assert!(
        output.status.success(),
        "pivxel --help exited with {:?}",
        output.status
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    for flag in [
        "--mcp-stdio",
        "--mcp-bridge",
        "--mcp-port",
        "--mcp-url",
        "--no-mcp-http",
    ] {
        assert!(
            stdout.contains(flag),
            "expected '{}' in --help output:\n{}",
            flag,
            stdout
        );
    }
}

#[test]
fn cli_mcp_stdio_subprocess_executes_tools_and_exits_cleanly() {
    let mut child = Command::new(pivxel_bin())
        .arg("--mcp-stdio")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn pivxel --mcp-stdio");

    let payload = [
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-03-26"}}).to_string(),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}).to_string(),
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}).to_string(),
        json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "create_canvas", "arguments": {"width": 6, "height": 4, "bg_color": "#102030"}}}).to_string(),
        json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"name": "set_pixels", "arguments": {"pixels": [{"x": 1, "y": 2, "hex": "#FF004D"}]}}}).to_string(),
        json!({"jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": {"name": "get_canvas_state", "arguments": {}}}).to_string(),
    ]
    .join("\n")
        + "\n";

    {
        let mut stdin = child.stdin.take().expect("piped stdin");
        stdin.write_all(payload.as_bytes()).expect("write stdin");
        stdin.flush().expect("flush stdin");
    }

    let output = child.wait_with_output().expect("wait pivxel --mcp-stdio");
    assert!(
        output.status.success(),
        "pivxel --mcp-stdio failed: stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8(output.stdout).expect("UTF-8 stdout");
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines.len(), 5, "notification must not produce stdout line");

    let r_init: Value = serde_json::from_str(lines[0]).unwrap();
    assert_eq!(r_init["id"], 1);
    assert_eq!(r_init["result"]["serverInfo"]["name"], "pivxel");

    let r_list: Value = serde_json::from_str(lines[1]).unwrap();
    assert_eq!(r_list["id"], 2);
    assert_eq!(r_list["result"]["tools"].as_array().unwrap().len(), 35);

    let r_create: Value = serde_json::from_str(lines[2]).unwrap();
    assert_eq!(r_create["result"]["isError"], false);

    let r_set: Value = serde_json::from_str(lines[3]).unwrap();
    assert_eq!(r_set["result"]["isError"], false);

    let r_state: Value = serde_json::from_str(lines[4]).unwrap();
    assert_eq!(r_state["id"], 5);
    assert_eq!(r_state["result"]["isError"], false);
    let state_json: Value =
        serde_json::from_str(r_state["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(state_json["width"], 6);
    assert_eq!(state_json["height"], 4);
    assert_eq!(state_json["rows"][0][0], "#102030");
    assert_eq!(state_json["rows"][2][1], "#FF004D");
}

#[test]
fn cli_mcp_bridge_unreachable_emits_server_error_and_exits_cleanly() {
    let unused_port = {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral port");
        listener.local_addr().unwrap().port()
    };

    let mut child = Command::new(pivxel_bin())
        .args(["--mcp-bridge", "--mcp-port", &unused_port.to_string()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn pivxel --mcp-bridge");

    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": { "protocolVersion": "2025-03-26" }
    })
    .to_string()
        + "\n";

    {
        let mut stdin = child.stdin.take().expect("piped stdin");
        stdin.write_all(req.as_bytes()).expect("write stdin");
        stdin.flush().expect("flush stdin");
    }

    let output = child.wait_with_output().expect("wait pivxel --mcp-bridge");
    assert!(
        output.status.success(),
        "pivxel --mcp-bridge exited with {:?}",
        output.status
    );

    let stdout = String::from_utf8(output.stdout).expect("UTF-8 stdout");
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines.len(), 1);

    let err_val: Value = serde_json::from_str(lines[0]).unwrap();
    assert_eq!(err_val["id"], 1);
    assert_eq!(err_val["error"]["code"], SERVER_ERROR);
}

#[test]
fn cli_gui_http_and_mcp_bridge_live_smoke() {
    let mut gui_child = Command::new(pivxel_bin())
        .args(["--mcp-port", "0"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn pivxel GUI");

    let stderr = gui_child.stderr.take().expect("piped stderr");
    let mut gui_guard = ChildGuard::new(gui_child);

    let (tx, rx) = mpsc::channel::<String>();
    std::thread::spawn(move || {
        let reader = BufReader::new(stderr);
        for line in reader.lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });

    let deadline = Instant::now() + Duration::from_secs(15);
    let prefix = "Pivxel MCP listening on http://127.0.0.1:";
    let mut port: Option<u16> = None;
    let mut stderr_log = Vec::new();

    while Instant::now() < deadline {
        let remaining = deadline.saturating_duration_since(Instant::now());
        match rx.recv_timeout(remaining.min(Duration::from_millis(500))) {
            Ok(line) => {
                if let Some(rest) = line.trim().strip_prefix(prefix) {
                    if let Ok(p) = rest.trim().parse::<u16>() {
                        port = Some(p);
                        break;
                    }
                }
                stderr_log.push(line);
            }
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    let bound_port = port.unwrap_or_else(|| {
        panic!(
            "Timed out waiting for '{}' on GUI stderr. Collected stderr:\n{}",
            prefix,
            stderr_log.join("\n")
        )
    });

    let agent = ureq::Agent::new();
    let health: Value = agent
        .get(&format!("http://127.0.0.1:{}/health", bound_port))
        .call()
        .expect("GET /health from live GUI")
        .into_json()
        .expect("parse health JSON");
    assert_eq!(health["status"], "ok");
    assert_eq!(health["app"], "pivxel");
    assert_eq!(health["port"], bound_port);

    let mut bridge_child = Command::new(pivxel_bin())
        .args(["--mcp-bridge", "--mcp-port", &bound_port.to_string()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn pivxel --mcp-bridge against live GUI");

    let bridge_payload = [
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-03-26"}}).to_string(),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}).to_string(),
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "create_canvas", "arguments": {"width": 8, "height": 8}}}).to_string(),
        json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "set_pixels", "arguments": {"pixels": [{"x": 3, "y": 4, "hex": "#00E436"}]}}}).to_string(),
        json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"name": "get_canvas_state", "arguments": {}}}).to_string(),
    ]
    .join("\n")
        + "\n";

    {
        let mut stdin = bridge_child.stdin.take().expect("bridge piped stdin");
        stdin
            .write_all(bridge_payload.as_bytes())
            .expect("write bridge stdin");
        stdin.flush().expect("flush bridge stdin");
    }

    let bridge_out = bridge_child
        .wait_with_output()
        .expect("wait bridge subprocess");
    assert!(
        bridge_out.status.success(),
        "bridge failed: stderr={}",
        String::from_utf8_lossy(&bridge_out.stderr)
    );

    let bridge_stdout = String::from_utf8(bridge_out.stdout).expect("UTF-8 bridge stdout");
    let bridge_lines: Vec<&str> = bridge_stdout.lines().collect();
    assert_eq!(bridge_lines.len(), 4);

    let state_resp: Value = serde_json::from_str(bridge_lines[3]).unwrap();
    assert_eq!(state_resp["id"], 4);
    assert_eq!(state_resp["result"]["isError"], false);
    let canvas_state: Value =
        serde_json::from_str(state_resp["result"]["content"][0]["text"].as_str().unwrap())
            .unwrap();
    assert_eq!(canvas_state["width"], 8);
    assert_eq!(canvas_state["height"], 8);
    assert_eq!(canvas_state["rows"][4][3], "#00E436");

    gui_guard.kill_and_wait();
}

#[test]
fn ui_status_notice_and_timeline_playback_smoke() {
    assert!(CLAUDE_TIER_NOTICE.contains("Claude Free tier"));
    assert!(CLAUDE_TIER_NOTICE.contains("Pro plan"));

    let state = StudioState::new_shared();
    {
        let mut guard = state.lock().unwrap();
        guard.apply_add_frame();
        guard.apply_add_frame();
        guard.doc.set_fps(12);
        guard.doc.active_frame = 2;
    }

    let mut playback = PlaybackState {
        playing: true,
        last_tick: Some(Instant::now() - Duration::from_millis(100)),
        accumulator_secs: 0.0,
    };
    let next = advance_playback(&state, &mut playback);
    assert!(next.is_some());
    assert_eq!(state.lock().unwrap().doc.active_frame, 0);
}
