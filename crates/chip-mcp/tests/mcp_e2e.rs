#![deny(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! End-to-End MCP Integration Test Suite (`Milestone 140`).
//!
//! Exercises cross-transport (`stdio` + Streamable HTTP) workflows, read-only default vs.
//! `--allow-write` opt-in gating, mandatory non-loopback bearer-token security, mode-aware
//! `Host`/`Origin` defenses, protocol error codes, configurable port & `AddrInUse` diagnostics,
//! full Pure-2D / 3D CAM authoring → validation → Tri-Dexel simulation → G-code posting → `.chipz`
//! bundle round-trips, resource templates, and machinist prompts.

use std::{
    io::{BufReader, Cursor, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use chip_mcp::{
    BindScope, ContentBlock, HeadlessMcpBackend, HeadlessMcpConfig, HttpServerConfig,
    HttpTransportError, JSONRPC_INVALID_PARAMS, JSONRPC_INVALID_REQUEST, JSONRPC_METHOD_NOT_FOUND,
    JSONRPC_PARSE_ERROR, MCP_PROTOCOL_FALLBACK_VERSION, MCP_PROTOCOL_VERSION, McpBackend,
    McpServer, SecurityValidationError, generate_bearer_token, serve_stdio_with_io,
    start_http_server,
};
use chip_project::ProjectDocument;
use serde_json::{Value, json};

struct ScopedTempDir(PathBuf);

impl ScopedTempDir {
    fn new(tag: &str) -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let id = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("chip_mcp_e2e_{tag}_{}_{}", std::process::id(), id));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }
}

impl Drop for ScopedTempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn new_headless_server(
    allow_write: bool,
    config_dir: Option<PathBuf>,
    initial_project: Option<PathBuf>,
) -> McpServer<HeadlessMcpBackend> {
    let backend = HeadlessMcpBackend::new(HeadlessMcpConfig {
        initial_project,
        config_dir,
        allow_write,
    })
    .expect("create HeadlessMcpBackend");
    McpServer::new(backend)
}

fn send_http(
    addr: SocketAddr,
    method: &str,
    path: &str,
    host_header: &str,
    extra_headers: &[(&str, &str)],
    body: &str,
) -> (u16, String, String) {
    let mut stream =
        TcpStream::connect_timeout(&addr, Duration::from_secs(5)).expect("connect HTTP MCP");
    stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .expect("set_read_timeout");
    stream
        .set_write_timeout(Some(Duration::from_secs(5)))
        .expect("set_write_timeout");

    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {host_header}\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    for (k, v) in extra_headers {
        req.push_str(k);
        req.push_str(": ");
        req.push_str(v);
        req.push_str("\r\n");
    }
    req.push_str("\r\n");
    req.push_str(body);

    stream.write_all(req.as_bytes()).expect("write HTTP req");
    stream.flush().expect("flush HTTP req");

    let mut buf = Vec::new();
    let _ = stream.read_to_end(&mut buf);
    let raw = String::from_utf8_lossy(&buf).into_owned();
    let (head, resp_body) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
    let status = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    (status, head.to_string(), resp_body.to_string())
}

fn http_rpc(
    addr: SocketAddr,
    host_header: &str,
    token: Option<&str>,
    payload: &Value,
) -> (u16, String, Value) {
    let body = payload.to_string();
    let mut headers: Vec<(&str, String)> = vec![("Content-Type", "application/json".to_string())];
    if let Some(tok) = token {
        headers.push(("Authorization", format!("Bearer {tok}")));
    }
    let header_refs: Vec<(&str, &str)> = headers.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let (status, head, resp_body) =
        send_http(addr, "POST", "/mcp", host_header, &header_refs, &body);
    let parsed = if resp_body.trim().is_empty() {
        Value::Null
    } else {
        serde_json::from_str::<Value>(&resp_body)
            .unwrap_or_else(|_| Value::String(resp_body.clone()))
    };
    (status, head, parsed)
}

fn http_call_tool(
    addr: SocketAddr,
    host_header: &str,
    token: Option<&str>,
    id: i64,
    name: &str,
    arguments: Value,
) -> (bool, Value) {
    let (status, _, body) = http_rpc(
        addr,
        host_header,
        token,
        &json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "tools/call",
            "params": { "name": name, "arguments": arguments }
        }),
    );
    assert_eq!(status, 200, "tool '{name}' HTTP status {status}: {body}");
    assert!(
        body["error"].is_null(),
        "tool '{name}' returned JSON-RPC error: {body}"
    );
    let res = &body["result"];
    let is_error = res.get("isError").and_then(Value::as_bool).unwrap_or(false);
    let text = res["content"][0]["text"]
        .as_str()
        .expect("tool response text");
    let parsed =
        serde_json::from_str::<Value>(text).unwrap_or_else(|_| Value::String(text.to_string()));
    (is_error, parsed)
}

#[test]
fn stdio_e2e_full_lifecycle_authoring_tridexel_sim_gcode_resources_and_prompts() {
    let tmp = ScopedTempDir::new("stdio_e2e");
    let cfg_dir = tmp.0.join("cfg");
    std::fs::create_dir_all(&cfg_dir).unwrap();
    let proj_path = tmp.0.join("stdio_plate.chip.toml");
    let out_dir = tmp.0.join("gcode");

    let messages = vec![
        // 1. Negotiate 2025-03-26 & fallback 2024-11-05
        json!({
            "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": { "protocolVersion": MCP_PROTOCOL_VERSION, "clientInfo": { "name": "e2e-stdio", "version": "1.0" } }
        }),
        json!({
            "jsonrpc": "2.0", "id": 2, "method": "initialize",
            "params": { "protocolVersion": MCP_PROTOCOL_FALLBACK_VERSION }
        }),
        // 2. Notification (must emit zero stdout lines)
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
        // 3. Ping & tools/list
        json!({ "jsonrpc": "2.0", "id": 3, "method": "ping" }),
        json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/list" }),
        // 4. Author project + spoilboard + sketch + custom tool + operations
        json!({
            "jsonrpc": "2.0", "id": 5, "method": "tools/call",
            "params": {
                "name": "project_new",
                "arguments": {
                    "name": "Stdio E2E Plate",
                    "output_path": proj_path.display().to_string(),
                    "units": "mm",
                    "machine": "generic",
                    "material": "aluminum-6061-t6",
                    "pure_2d": true,
                    "stock_x": 110.0,
                    "stock_y": 70.0,
                    "stock_z": 6.0
                }
            }
        }),
        json!({
            "jsonrpc": "2.0", "id": 6, "method": "tools/call",
            "params": {
                "name": "workholding_add",
                "arguments": { "kind": "spoilboard", "thickness_mm": 18.0, "allowed_overcut_mm": 0.5 }
            }
        }),
        json!({
            "jsonrpc": "2.0", "id": 7, "method": "tools/call",
            "params": {
                "name": "tools_manage",
                "arguments": {
                    "action": "add",
                    "name": "Stdio 4mm Flat",
                    "tool_number": 21,
                    "cutter_type": "flat",
                    "diameter_mm": 4.0,
                    "flute_length_mm": 14.0,
                    "overall_length_mm": 45.0,
                    "stickout_mm": 18.0,
                    "flutes": 3
                }
            }
        }),
        json!({
            "jsonrpc": "2.0", "id": 8, "method": "tools/call",
            "params": {
                "name": "sketch_manage",
                "arguments": { "action": "create", "id": "sk_main", "name": "Main", "cut_depth_mm": 6.0 }
            }
        }),
        json!({
            "jsonrpc": "2.0", "id": 9, "method": "tools/call",
            "params": {
                "name": "sketch_manage",
                "arguments": {
                    "action": "add_rect",
                    "sketch": "sk_main",
                    "id": "e_pocket",
                    "x": 55.0,
                    "y": 35.0,
                    "width": 36.0,
                    "height": 20.0,
                    "corner_radius": 4.0
                }
            }
        }),
        json!({
            "jsonrpc": "2.0", "id": 10, "method": "tools/call",
            "params": {
                "name": "op_add",
                "arguments": {
                    "strategy": "pocket_2d",
                    "id": "op_pocket",
                    "name": "Center Pocket",
                    "tool": "T21",
                    "preset": "auto",
                    "top": "stock_top",
                    "bottom": "stock_top-3",
                    "stepdown": "1.5",
                    "multiple_depths": true
                }
            }
        }),
        json!({
            "jsonrpc": "2.0", "id": 11, "method": "tools/call",
            "params": {
                "name": "op_select",
                "arguments": { "op": "op_pocket", "sketches": ["sk_main/entity/e_pocket"] }
            }
        }),
        // 5. Advisor -> Validate -> Generate -> Tri-Dexel Simulate -> Build G-code
        json!({
            "jsonrpc": "2.0", "id": 12, "method": "tools/call",
            "params": { "name": "advisor_check", "arguments": { "strict": true } }
        }),
        json!({
            "jsonrpc": "2.0", "id": 13, "method": "tools/call",
            "params": { "name": "validate", "arguments": { "generate": true, "physics": true, "strict_physics": true } }
        }),
        json!({
            "jsonrpc": "2.0", "id": 14, "method": "tools/call",
            "params": { "name": "generate", "arguments": {} }
        }),
        json!({
            "jsonrpc": "2.0", "id": 15, "method": "tools/call",
            "params": { "name": "simulate", "arguments": { "engine": "tri-dexel", "backend": "cpu" } }
        }),
        json!({
            "jsonrpc": "2.0", "id": 16, "method": "tools/call",
            "params": { "name": "build_gcode", "arguments": { "output_dir": out_dir.display().to_string() } }
        }),
        // 6. Resources (static + templates) & Prompt
        json!({
            "jsonrpc": "2.0", "id": 17, "method": "resources/read",
            "params": { "uri": "chipcutter://project/manifest" }
        }),
        json!({
            "jsonrpc": "2.0", "id": 18, "method": "resources/read",
            "params": { "uri": "chipcutter://setup/setup_1" }
        }),
        json!({
            "jsonrpc": "2.0", "id": 19, "method": "resources/read",
            "params": { "uri": "chipcutter://operation/setup_1/op_pocket" }
        }),
        json!({
            "jsonrpc": "2.0", "id": 20, "method": "prompts/get",
            "params": { "name": "verify-and-post", "arguments": {} }
        }),
    ];

    let mut wire_in = String::new();
    for msg in &messages {
        wire_in.push_str(&msg.to_string());
        wire_in.push('\n');
    }

    let mut server = new_headless_server(true, Some(cfg_dir), None);
    let mut wire_out = Vec::new();
    serve_stdio_with_io(
        &mut server,
        BufReader::new(Cursor::new(wire_in)),
        &mut wire_out,
    )
    .expect("serve_stdio_with_io pipeline");

    let out_text = String::from_utf8(wire_out).expect("utf8 stdio output");
    let lines: Vec<&str> = out_text.lines().collect();
    // 21 messages minus 1 notification = 20 response lines
    assert_eq!(lines.len(), 20, "expected 20 response lines:\n{out_text}");

    let responses: Vec<Value> = lines
        .iter()
        .map(|l| serde_json::from_str::<Value>(l).expect("valid JSON-RPC line"))
        .collect();

    assert_eq!(
        responses[0]["result"]["protocolVersion"],
        MCP_PROTOCOL_VERSION
    );
    assert_eq!(
        responses[1]["result"]["protocolVersion"],
        MCP_PROTOCOL_FALLBACK_VERSION
    );
    assert_eq!(responses[2]["result"], json!({}));
    assert_eq!(
        responses[3]["result"]["tools"].as_array().unwrap().len(),
        56
    );

    // Every tool call from id=5..=16 must succeed without isError
    for resp in &responses[4..16] {
        assert!(resp["error"].is_null(), "unexpected RPC error: {resp}");
        assert_ne!(
            resp["result"]["isError"],
            Value::Bool(true),
            "tool call failed: {resp}"
        );
    }

    // Verify Tri-Dexel simulation passed with 0 critical errors
    let sim_payload: Value = serde_json::from_str(
        responses[14]["result"]["content"][0]["text"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(sim_payload["passed"], Value::Bool(true));
    assert_eq!(sim_payload["setups"][0]["critical_error_count"], 0);
    assert!(
        sim_payload["setups"][0]["engine"]
            .to_string()
            .to_ascii_lowercase()
            .contains("dexel"),
        "expected Tri-Dexel engine in simulation report: {sim_payload}"
    );

    // Verify G-code + build_summary.json written
    assert!(out_dir.join("build_summary.json").is_file());
    let gcode_files: Vec<_> = std::fs::read_dir(&out_dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| {
            matches!(
                e.path().extension().and_then(|s| s.to_str()),
                Some("nc" | "ngc")
            )
        })
        .collect();
    assert!(!gcode_files.is_empty(), "expected posted G-code file(s)");

    // Verify resources & prompt content
    assert!(
        responses[16]["result"]["contents"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Stdio E2E Plate")
    );
    assert!(
        responses[17]["result"]["contents"][0]["text"]
            .as_str()
            .unwrap()
            .contains("setup_1")
    );
    assert!(
        responses[18]["result"]["contents"][0]["text"]
            .as_str()
            .unwrap()
            .contains("op_pocket")
    );
    assert!(
        !responses[19]["result"]["messages"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn http_e2e_read_only_default_vs_allow_write_and_bundle_roundtrip() {
    let tmp = ScopedTempDir::new("http_ro_rw");
    let cfg_dir = tmp.0.join("cfg");
    std::fs::create_dir_all(&cfg_dir).unwrap();
    let proj_path = tmp.0.join("http_job.chip.toml");
    let out_dir = tmp.0.join("gcode_http");
    let bundle_path = tmp.0.join("http_job.chipz");
    let unpack_dir = tmp.0.join("unpacked");

    // ── Phase A: Read-Write (--allow-write) over Streamable HTTP authors, simulates, builds, & packs ──
    let mut rw_handle = start_http_server(
        new_headless_server(true, Some(cfg_dir.clone()), None),
        HttpServerConfig::loopback(0),
    )
    .expect("start rw http server");
    let rw_addr = rw_handle.bound_addr();
    let rw_host = format!("127.0.0.1:{}", rw_addr.port());

    let (err, res) = http_call_tool(
        rw_addr,
        &rw_host,
        None,
        1,
        "project_new",
        json!({
            "name": "HTTP E2E Job",
            "output_path": proj_path.display().to_string(),
            "units": "mm",
            "machine": "generic",
            "material": "aluminum-6061-t6",
            "pure_2d": true,
            "stock_x": 100.0,
            "stock_y": 60.0,
            "stock_z": 6.0
        }),
    );
    assert!(!err, "project_new failed: {res}");

    let (err, res) = http_call_tool(
        rw_addr,
        &rw_host,
        None,
        2,
        "workholding_add",
        json!({ "kind": "spoilboard", "thickness_mm": 18.0, "allowed_overcut_mm": 0.5 }),
    );
    assert!(!err, "workholding_add failed: {res}");

    let (err, res) = http_call_tool(
        rw_addr,
        &rw_host,
        None,
        3,
        "sketch_manage",
        json!({ "action": "create", "id": "sk_1", "name": "Outline", "cut_depth_mm": 6.0 }),
    );
    assert!(!err, "sketch create failed: {res}");

    let (err, res) = http_call_tool(
        rw_addr,
        &rw_host,
        None,
        4,
        "sketch_manage",
        json!({
            "action": "add_rect",
            "sketch": "sk_1",
            "id": "r_outer",
            "x": 50.0,
            "y": 30.0,
            "width": 70.0,
            "height": 36.0,
            "corner_radius": 3.0
        }),
    );
    assert!(!err, "add_rect failed: {res}");

    let (err, res) = http_call_tool(
        rw_addr,
        &rw_host,
        None,
        5,
        "op_add",
        json!({
            "strategy": "contour_2d",
            "id": "op_outer",
            "name": "Outer Profile",
            "tool": "T1",
            "preset": "auto",
            "top": "stock_top",
            "bottom": "stock_bottom",
            "stepdown": "2.0",
            "multiple_depths": true,
            "tabs_count": 4,
            "tabs_width": "6",
            "tabs_height": "1.5"
        }),
    );
    assert!(!err, "op_add failed: {res}");

    let (err, res) = http_call_tool(
        rw_addr,
        &rw_host,
        None,
        6,
        "op_select",
        json!({ "op": "op_outer", "sketches": ["sk_1/entity/r_outer"] }),
    );
    assert!(!err, "op_select failed: {res}");

    let (err, val) = http_call_tool(
        rw_addr,
        &rw_host,
        None,
        7,
        "validate",
        json!({ "generate": true, "physics": true, "strict_physics": true }),
    );
    assert!(
        !err && val["passed"] == json!(true),
        "validate failed: {val}"
    );

    let (err, sim) = http_call_tool(
        rw_addr,
        &rw_host,
        None,
        8,
        "simulate",
        json!({ "engine": "heightmap", "backend": "cpu", "verify_tabs": true }),
    );
    assert!(
        !err && sim["passed"] == json!(true),
        "simulate failed: {sim}"
    );

    let (err, built) = http_call_tool(
        rw_addr,
        &rw_host,
        None,
        9,
        "build_gcode",
        json!({ "output_dir": out_dir.display().to_string() }),
    );
    assert!(
        !err && built["file_count"].as_u64().unwrap_or(0) >= 1,
        "build_gcode failed: {built}"
    );

    let (err, saved) = http_call_tool(
        rw_addr,
        &rw_host,
        None,
        10,
        "project_save",
        json!({ "output_path": proj_path.display().to_string() }),
    );
    assert!(!err, "project_save failed: {saved}");

    let (err, packed) = http_call_tool(
        rw_addr,
        &rw_host,
        None,
        11,
        "bundle_manage",
        json!({
            "action": "pack",
            "source_path": proj_path.display().to_string(),
            "output_path": bundle_path.display().to_string()
        }),
    );
    assert!(
        !err && bundle_path.is_file(),
        "bundle pack failed: {packed}"
    );

    let (err, unpacked) = http_call_tool(
        rw_addr,
        &rw_host,
        None,
        12,
        "bundle_manage",
        json!({
            "action": "unpack",
            "source_path": bundle_path.display().to_string(),
            "output_path": unpack_dir.display().to_string()
        }),
    );
    assert!(
        !err && unpack_dir.join("project.chip.toml").is_file(),
        "bundle unpack failed: {unpacked}"
    );

    rw_handle.shutdown();

    // ── Phase B: Default Read-Only mode (allow_write = false) over Streamable HTTP ──
    let mut ro_handle = start_http_server(
        new_headless_server(false, Some(cfg_dir), Some(proj_path.clone())),
        HttpServerConfig::loopback(0),
    )
    .expect("start ro http server");
    let ro_addr = ro_handle.bound_addr();
    let ro_host = format!("127.0.0.1:{}", ro_addr.port());

    // Read-only tools succeed on the preloaded project (including validate, advisor_check, in-memory simulate!)
    for (idx, (tool, args)) in [
        ("project_info", json!({})),
        ("setup_list", json!({})),
        ("op_list", json!({})),
        ("tools_list", json!({})),
        ("materials_list", json!({})),
        ("machines_manage", json!({ "action": "list" })),
        ("posts_manage", json!({ "action": "list" })),
        ("advisor_check", json!({})),
        ("validate", json!({ "generate": true, "physics": true })),
        (
            "simulate",
            json!({ "engine": "heightmap", "backend": "cpu" }),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let (is_err, payload) =
            http_call_tool(ro_addr, &ro_host, None, (idx + 1) as i64, tool, args);
        assert!(
            !is_err,
            "read-only tool '{tool}' must succeed with allow_write=false, got: {payload}"
        );
    }

    // Mutating and file-writing tools MUST return structured isError: true guiding --allow-write
    for (idx, (tool, args)) in [
        ("project_new", json!({ "name": "Blocked" })),
        (
            "project_save",
            json!({ "output_path": tmp.0.join("blocked.chip.toml").display().to_string() }),
        ),
        ("op_add", json!({ "strategy": "pocket_2d" })),
        (
            "build_gcode",
            json!({ "output_dir": tmp.0.join("blocked_gcode").display().to_string() }),
        ),
        (
            "bundle_manage",
            json!({ "action": "pack", "output_path": tmp.0.join("blocked.chipz").display().to_string() }),
        ),
        (
            "simulate",
            json!({ "report_path": tmp.0.join("blocked_report.json").display().to_string() }),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let (is_err, payload) =
            http_call_tool(ro_addr, &ro_host, None, (100 + idx) as i64, tool, args);
        assert!(is_err, "mutating tool '{tool}' must fail in read-only mode");
        assert!(
            payload.as_str().unwrap_or("").contains("--allow-write"),
            "mutating tool '{tool}' error must instruct --allow-write, got: {payload}"
        );
    }

    ro_handle.shutdown();
}

#[test]
fn http_e2e_security_non_loopback_bearer_origin_host_limits_error_codes_and_port_in_use() {
    // 1. Non-loopback bind without bearer token MUST be rejected before TcpListener::bind
    for host in ["0.0.0.0", "::"] {
        let cfg = HttpServerConfig {
            host: host.to_string(),
            port: 0,
            auth_token: None,
            ..HttpServerConfig::default()
        };
        let err = cfg
            .validate()
            .expect_err("non-loopback bind without bearer token must fail");
        assert!(matches!(
            err,
            SecurityValidationError::NonLoopbackRequiresToken { .. }
        ));
    }

    // 2. Non-loopback 0.0.0.0 WITH bearer token starts and strictly enforces 401/403/200
    let token = generate_bearer_token();
    let net_cfg = HttpServerConfig {
        host: "0.0.0.0".to_string(),
        port: 0,
        auth_token: Some(token.clone()),
        ..HttpServerConfig::default()
    };
    let validated = net_cfg.validate().expect("0.0.0.0 with token validates");
    assert_eq!(validated.scope, BindScope::Network);

    let mut net_handle =
        start_http_server(new_headless_server(false, None, None), net_cfg).expect("start 0.0.0.0");
    let net_connect = SocketAddr::from(([127, 0, 0, 1], net_handle.bound_addr().port()));
    let net_host = format!("192.168.10.20:{}", net_connect.port());
    let ping = json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" });

    // Missing token -> 401
    let (st_missing, head_missing, _) = http_rpc(net_connect, &net_host, None, &ping);
    assert_eq!(st_missing, 401);
    assert!(head_missing.contains("WWW-Authenticate: Bearer"));

    // Wrong token -> 401
    let (st_wrong, _, _) = http_rpc(net_connect, &net_host, Some("wrong-secret"), &ping);
    assert_eq!(st_wrong, 401);

    // Cross-origin Origin -> 403 even with valid Bearer token
    let auth_header = format!("Bearer {token}");
    let (st_origin, _, _) = send_http(
        net_connect,
        "POST",
        "/mcp",
        &net_host,
        &[
            ("Content-Type", "application/json"),
            ("Origin", "https://attacker.example"),
            ("Authorization", auth_header.as_str()),
        ],
        &ping.to_string(),
    );
    assert_eq!(st_origin, 403);

    // Valid Bearer token -> 200 OK
    let (st_ok, head_ok, body_ok) = http_rpc(net_connect, &net_host, Some(&token), &ping);
    assert_eq!(st_ok, 200);
    assert!(head_ok.contains("Mcp-Session-Id:"));
    assert_eq!(body_ok["result"], json!({}));

    net_handle.shutdown();

    // 3. Loopback mode: Host/Origin checks, HTTP verbs, oversized body, JSON-RPC error codes, AddrInUse
    let occupied = TcpListener::bind("127.0.0.1:0").expect("bind occupied port");
    let occupied_port = occupied.local_addr().unwrap().port();
    let port_err = match start_http_server(
        new_headless_server(false, None, None),
        HttpServerConfig::loopback(occupied_port),
    ) {
        Ok(_) => panic!("binding occupied port must fail with PortInUse"),
        Err(err) => err,
    };
    assert!(matches!(port_err, HttpTransportError::PortInUse { .. }));
    drop(occupied);

    let mut lo_cfg = HttpServerConfig::loopback(0);
    lo_cfg.max_body_bytes = 2048;
    let mut lo_handle =
        start_http_server(new_headless_server(false, None, None), lo_cfg).expect("start loopback");
    let lo_addr = lo_handle.bound_addr();
    let lo_host = format!("127.0.0.1:{}", lo_addr.port());

    // GET /health -> 200, GET /mcp -> 405, DELETE /mcp -> 204
    let (st, _, body) = send_http(lo_addr, "GET", "/health", &lo_host, &[], "");
    assert_eq!(st, 200);
    assert!(body.contains("chipcutter-mcp"));

    let (st, head, _) = send_http(lo_addr, "GET", "/mcp", &lo_host, &[], "");
    assert_eq!(st, 405);
    assert!(head.contains("Allow: POST, DELETE"));

    // DNS rebinding Host -> 403
    let (st, _, _) = send_http(
        lo_addr,
        "POST",
        "/mcp",
        "evil.example:7842",
        &[("Content-Type", "application/json")],
        "{}",
    );
    assert_eq!(st, 403);

    // Cross-origin Origin & localhost-prefix bypass -> 403
    for bad_origin in [
        "https://attacker.example",
        "http://localhost.attacker.example",
    ] {
        let (st, _, _) = send_http(
            lo_addr,
            "POST",
            "/mcp",
            &lo_host,
            &[("Content-Type", "application/json"), ("Origin", bad_origin)],
            "{}",
        );
        assert_eq!(st, 403, "origin '{bad_origin}' must be refused");
    }

    // Oversized body -> 413
    let oversized = "x".repeat(3000);
    let (st, _, _) = send_http(
        lo_addr,
        "POST",
        "/mcp",
        &lo_host,
        &[("Content-Type", "application/json")],
        &oversized,
    );
    assert_eq!(st, 413);

    // JSON-RPC error codes: -32700, -32600, -32601, -32602
    let (st, _, body) = send_http(
        lo_addr,
        "POST",
        "/mcp",
        &lo_host,
        &[("Content-Type", "application/json")],
        "{broken json",
    );
    assert_eq!(st, 200);
    let parsed: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(parsed["error"]["code"], JSONRPC_PARSE_ERROR);

    let (st, _, parsed) = http_rpc(
        lo_addr,
        &lo_host,
        None,
        &json!({ "jsonrpc": "1.0", "id": 1, "method": "ping" }),
    );
    assert_eq!(st, 200);
    assert_eq!(parsed["error"]["code"], JSONRPC_INVALID_REQUEST);

    let (st, _, parsed) = http_rpc(
        lo_addr,
        &lo_host,
        None,
        &json!({ "jsonrpc": "2.0", "id": 2, "method": "does/not/exist" }),
    );
    assert_eq!(st, 200);
    assert_eq!(parsed["error"]["code"], JSONRPC_METHOD_NOT_FOUND);

    let (st, _, parsed) = http_rpc(
        lo_addr,
        &lo_host,
        None,
        &json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {} }),
    );
    assert_eq!(st, 200);
    assert_eq!(parsed["error"]["code"], JSONRPC_INVALID_PARAMS);

    // Notification -> 202 Accepted
    let (st, _, _) = http_rpc(
        lo_addr,
        &lo_host,
        None,
        &json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
    );
    assert_eq!(st, 202);

    // DELETE /mcp -> 204 No Content
    let (st, _, _) = send_http(lo_addr, "DELETE", "/mcp", &lo_host, &[], "");
    assert_eq!(st, 204);

    lo_handle.shutdown();
}

fn backend_call_tool(backend: &mut HeadlessMcpBackend, name: &str, args: Value) -> (bool, Value) {
    let res = backend
        .call_tool(name, args)
        .unwrap_or_else(|e| panic!("tool '{name}' returned transport/protocol error: {e}"));
    let text = res
        .content
        .iter()
        .find_map(|block| match block {
            ContentBlock::Text { text } => Some(text.as_str()),
            ContentBlock::Image { .. } => None,
        })
        .unwrap_or("");
    let parsed =
        serde_json::from_str::<Value>(text).unwrap_or_else(|_| Value::String(text.to_string()));
    (res.is_error, parsed)
}

#[test]
fn portable_model_paths_project_new_add_reload_save_and_validate() {
    let tmp = ScopedTempDir::new("portable_paths_step");
    let job_dir = tmp.0.join("CrankShaft");
    std::fs::create_dir_all(&job_dir).unwrap();

    let (step_v1, step_v2) =
        chip_fixtures::sample_revised_part_pair_step().expect("sample revised step pair");
    let part_v1_path = job_dir.join("part.step");
    let part_v2_path = job_dir.join("part_v2.step");
    let fixture_stl_path = job_dir.join("fixture_stop.stl");
    std::fs::write(&part_v1_path, step_v1).unwrap();
    std::fs::write(&part_v2_path, step_v2).unwrap();
    std::fs::write(
        &fixture_stl_path,
        chip_fixtures::sample_step_stop_fixture_stl_bytes(),
    )
    .unwrap();

    let proj_path = job_dir.join("job.chip.toml");
    let mut backend = HeadlessMcpBackend::new(HeadlessMcpConfig {
        initial_project: None,
        config_dir: Some(tmp.0.join("cfg")),
        allow_write: true,
    })
    .unwrap();

    // 1. project_new(output_path=dir/job.chip.toml) -> project_models(add, dir/part.step)
    let (err, _) = backend_call_tool(
        &mut backend,
        "project_new",
        json!({
            "name": "Portable Path Job",
            "output_path": proj_path.display().to_string(),
        }),
    );
    assert!(!err);

    let (err, added) = backend_call_tool(
        &mut backend,
        "project_models",
        json!({
            "action": "add",
            "path": part_v1_path.display().to_string(),
        }),
    );
    assert!(!err, "project_models add failed: {added}");
    assert_eq!(
        added["added"]["path"].as_str(),
        Some("part.step"),
        "stored path must be sibling filename, not include parent directory name: {added}"
    );

    // Relative path resolved against ctx.project_dir (even though CWD != job_dir)
    let (err, added_fixture) = backend_call_tool(
        &mut backend,
        "project_models",
        json!({
            "action": "add",
            "path": "fixture_stop.stl",
            "role": "fixture",
        }),
    );
    assert!(!err, "relative fixture add failed: {added_fixture}");
    assert_eq!(
        added_fixture["added"]["path"].as_str(),
        Some("fixture_stop.stl")
    );

    let (err, saved) = backend_call_tool(&mut backend, "project_save", json!({}));
    assert!(!err, "project_save failed: {saved}");

    let on_disk = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert_eq!(on_disk.models.len(), 2);
    assert_eq!(on_disk.models[0].path, "part.step");
    assert_eq!(on_disk.models[1].path, "fixture_stop.stl");

    let (err, val) = backend_call_tool(&mut backend, "validate", json!({}));
    assert!(!err, "validate failed: {val}");
    assert_eq!(val["error_count"], 0, "validate errors: {val}");
    assert_eq!(val["passed"], true, "validate failed: {val}");

    // 2. project_models(reload, path=dir/part_v2.step) -> stored path == "part_v2.step"
    let (err, reloaded) = backend_call_tool(
        &mut backend,
        "project_models",
        json!({
            "action": "reload",
            "path": part_v2_path.display().to_string(),
        }),
    );
    assert!(!err, "project_models reload failed: {reloaded}");
    assert_eq!(reloaded["stored_path"].as_str(), Some("part_v2.step"));

    let (err, listed) =
        backend_call_tool(&mut backend, "project_models", json!({ "action": "list" }));
    assert!(!err);
    assert_eq!(listed["models"][0]["path"].as_str(), Some("part_v2.step"));

    let (err, _) = backend_call_tool(&mut backend, "project_save", json!({}));
    assert!(!err);
    let on_disk_v2 = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert_eq!(on_disk_v2.models[0].path, "part_v2.step");

    let (err, val_v2) = backend_call_tool(&mut backend, "validate", json!({}));
    assert!(!err);
    assert_eq!(val_v2["error_count"], 0, "validate after reload: {val_v2}");
    assert_eq!(val_v2["passed"], true);
}

#[test]
fn portable_model_paths_deferred_save_and_cross_directory_save_as() {
    let tmp = ScopedTempDir::new("portable_paths_deferred_save");
    let models_dir = tmp.0.join("models_dir");
    let cam_dir = tmp.0.join("cam_dir");
    std::fs::create_dir_all(&models_dir).unwrap();
    std::fs::create_dir_all(&cam_dir).unwrap();

    let step_text = chip_fixtures::sample_machined_plate_step().expect("sample plate step");
    let part_path = models_dir.join("part.step");
    std::fs::write(&part_path, step_text).unwrap();

    let mut backend = HeadlessMcpBackend::new(HeadlessMcpConfig {
        initial_project: None,
        config_dir: Some(tmp.0.join("cfg")),
        allow_write: true,
    })
    .unwrap();

    // 1. project_new() with NO output_path -> project_models(add, abs path) -> project_save(dir/job.chip.toml)
    let (err, _) = backend_call_tool(
        &mut backend,
        "project_new",
        json!({ "name": "Unsaved Job" }),
    );
    assert!(!err);

    let (err, added) = backend_call_tool(
        &mut backend,
        "project_models",
        json!({
            "action": "add",
            "path": part_path.display().to_string(),
        }),
    );
    assert!(!err, "add failed: {added}");

    let same_dir_proj = models_dir.join("job.chip.toml");
    let (err, saved) = backend_call_tool(
        &mut backend,
        "project_save",
        json!({ "output_path": same_dir_proj.display().to_string() }),
    );
    assert!(!err, "deferred save failed: {saved}");

    let (err, listed) =
        backend_call_tool(&mut backend, "project_models", json!({ "action": "list" }));
    assert!(!err);
    assert_eq!(
        listed["models"][0]["path"].as_str(),
        Some("part.step"),
        "deferred save must re-relativize model path to 'part.step': {listed}"
    );

    let on_disk = ProjectDocument::load_from_path(&same_dir_proj).unwrap();
    assert_eq!(on_disk.models[0].path, "part.step");

    let (err, val) = backend_call_tool(&mut backend, "validate", json!({}));
    assert!(!err);
    assert_eq!(val["error_count"], 0, "validate after deferred save: {val}");
    assert_eq!(val["passed"], true);

    // 2. Save As to a sibling directory must re-relativize "part.step" -> "../models_dir/part.step"
    let sibling_proj = cam_dir.join("job_copy.chip.toml");
    let (err, saved_as) = backend_call_tool(
        &mut backend,
        "project_save",
        json!({ "output_path": sibling_proj.display().to_string() }),
    );
    assert!(!err, "cross-dir save-as failed: {saved_as}");

    let on_disk_sibling = ProjectDocument::load_from_path(&sibling_proj).unwrap();
    assert_eq!(on_disk_sibling.models[0].path, "../models_dir/part.step");

    let (err, val_sibling) = backend_call_tool(&mut backend, "validate", json!({}));
    assert!(!err);
    assert_eq!(
        val_sibling["error_count"], 0,
        "validate after cross-dir save-as: {val_sibling}"
    );
    assert_eq!(val_sibling["passed"], true);
}

#[test]
fn portable_model_paths_cad_import_mesh_and_cad_import_2d() {
    let tmp = ScopedTempDir::new("portable_paths_mesh_2d");
    let work_dir = tmp.0.join("work_dir");
    std::fs::create_dir_all(&work_dir).unwrap();

    let stl_path = work_dir.join("dome.stl");
    let dxf_path = work_dir.join("panel.dxf");
    let svg_path = work_dir.join("logo.svg");
    std::fs::write(&stl_path, chip_fixtures::sample_sculpted_dome_stl_bytes()).unwrap();
    std::fs::write(&dxf_path, chip_fixtures::sample_router_panel_dxf()).unwrap();
    std::fs::write(&svg_path, chip_fixtures::sample_badge_logo_svg()).unwrap();

    let mut backend = HeadlessMcpBackend::new(HeadlessMcpConfig {
        initial_project: None,
        config_dir: Some(tmp.0.join("cfg")),
        allow_write: true,
    })
    .unwrap();

    // 1. cad_import_mesh with existing project_path
    let mesh_proj = work_dir.join("mesh_job.chip.toml");
    let (err, _) = backend_call_tool(
        &mut backend,
        "project_new",
        json!({
            "name": "Mesh Job",
            "output_path": mesh_proj.display().to_string(),
        }),
    );
    assert!(!err);

    let (err, mesh_res) = backend_call_tool(
        &mut backend,
        "cad_import_mesh",
        json!({
            "path": stl_path.display().to_string(),
            "replace_project": true,
        }),
    );
    assert!(!err, "cad_import_mesh failed: {mesh_res}");
    assert_eq!(
        mesh_res["project"]["models"][0]["path"].as_str(),
        Some("dome.stl"),
        "cad_import_mesh must store 'dome.stl', not 'work_dir/dome.stl': {mesh_res}"
    );

    let (err, _) = backend_call_tool(&mut backend, "project_save", json!({}));
    assert!(!err);
    let mesh_on_disk = ProjectDocument::load_from_path(&mesh_proj).unwrap();
    assert_eq!(mesh_on_disk.models[0].path, "dome.stl");
    let (err, val_mesh) = backend_call_tool(&mut backend, "validate", json!({}));
    assert!(!err);
    assert_eq!(val_mesh["error_count"], 0, "mesh validate: {val_mesh}");

    // 2. cad_import_2d (DXF + SVG) with existing project_path
    let sheet_proj = work_dir.join("sheet_job.chip.toml");
    let (err, _) = backend_call_tool(
        &mut backend,
        "project_new",
        json!({
            "name": "Sheet Job",
            "pure_2d": true,
            "output_path": sheet_proj.display().to_string(),
        }),
    );
    assert!(!err);

    let (err, dxf_res) = backend_call_tool(
        &mut backend,
        "cad_import_2d",
        json!({ "path": dxf_path.display().to_string() }),
    );
    assert!(!err, "cad_import_2d DXF failed: {dxf_res}");
    assert_eq!(dxf_res["source_path"].as_str(), Some("panel.dxf"));

    let (err, svg_res) = backend_call_tool(
        &mut backend,
        "cad_import_2d",
        json!({ "path": svg_path.display().to_string() }),
    );
    assert!(!err, "cad_import_2d SVG failed: {svg_res}");
    assert_eq!(svg_res["source_path"].as_str(), Some("logo.svg"));

    let (err, _) = backend_call_tool(&mut backend, "project_save", json!({}));
    assert!(!err);
    let sheet_on_disk = ProjectDocument::load_from_path(&sheet_proj).unwrap();
    assert_eq!(
        sheet_on_disk.sketches[0]
            .source_asset
            .as_ref()
            .map(|a| a.path.as_str()),
        Some("panel.dxf")
    );
    assert_eq!(
        sheet_on_disk.sketches[1]
            .source_asset
            .as_ref()
            .map(|a| a.path.as_str()),
        Some("logo.svg")
    );
    let (err, val_sheet) = backend_call_tool(&mut backend, "validate", json!({}));
    assert!(!err);
    assert_eq!(val_sheet["error_count"], 0, "2d validate: {val_sheet}");

    // 3. cad_import_2d without project_path -> project_save(output_path) normalizes source_asset path
    let (err, _) = backend_call_tool(
        &mut backend,
        "project_new",
        json!({ "name": "Deferred 2D", "pure_2d": true }),
    );
    assert!(!err);
    let (err, _) = backend_call_tool(
        &mut backend,
        "cad_import_2d",
        json!({ "path": dxf_path.display().to_string() }),
    );
    assert!(!err);
    let deferred_sheet = work_dir.join("sheet_deferred.chip.toml");
    let (err, _) = backend_call_tool(
        &mut backend,
        "project_save",
        json!({ "output_path": deferred_sheet.display().to_string() }),
    );
    assert!(!err);
    let deferred_on_disk = ProjectDocument::load_from_path(&deferred_sheet).unwrap();
    assert_eq!(
        deferred_on_disk.sketches[0]
            .source_asset
            .as_ref()
            .map(|a| a.path.as_str()),
        Some("panel.dxf")
    );
    let (err, val_def) = backend_call_tool(&mut backend, "validate", json!({}));
    assert!(!err);
    assert_eq!(val_def["error_count"], 0, "deferred 2d validate: {val_def}");
}

#[test]
fn mcp_simulate_surface_finish_emits_report_and_preserves_metrology() {
    let tmp = ScopedTempDir::new("surface_finish_report");
    let mut backend = HeadlessMcpBackend::new(HeadlessMcpConfig {
        initial_project: None,
        config_dir: Some(tmp.0.join("cfg")),
        allow_write: true,
    })
    .unwrap();

    let (err, sample_res) = backend_call_tool(
        &mut backend,
        "samples_manage",
        json!({
            "action": "load",
            "slug": "machined-plate",
            "output_dir": tmp.0.join("plate").display().to_string(),
        }),
    );
    assert!(!err, "samples_manage load failed: {sample_res}");

    let (err, sim_base) = backend_call_tool(
        &mut backend,
        "simulate",
        json!({ "backend": "cpu", "resolution": "standard" }),
    );
    assert!(!err, "baseline simulate failed: {sim_base}");
    assert!(
        sim_base["setups"][0].get("surface_finish_report").is_none(),
        "baseline simulate should omit surface_finish_report"
    );

    let (err, sim_sf) = backend_call_tool(
        &mut backend,
        "simulate",
        json!({ "backend": "cpu", "resolution": "standard", "surface_finish": true }),
    );
    assert!(!err, "surface_finish simulate failed: {sim_sf}");
    let sf = &sim_sf["setups"][0]["surface_finish_report"];
    assert!(
        sf.is_object(),
        "expected structured surface_finish_report object: {sim_sf}"
    );
    assert!(
        sf["analyzed_vertex_count"].as_u64().unwrap_or(0) > 0,
        "expected analyzed_vertex_count > 0: {sf}"
    );
    assert!(
        sf["median_vc_m_min"]
            .as_f64()
            .is_some_and(|v| v.is_finite() && v >= 0.0),
        "expected finite median_vc_m_min: {sf}"
    );
    assert_eq!(
        sim_base["setups"][0]["remaining_stock_volume_mm3"],
        sim_sf["setups"][0]["remaining_stock_volume_mm3"]
    );
    assert_eq!(
        sim_base["setups"][0]["diagnostics"],
        sim_sf["setups"][0]["diagnostics"]
    );
}

#[test]
fn mcp_tools_manage_and_verify_gcode_support_tapered_ball_and_chamfer_parity() {
    let tmp = ScopedTempDir::new("mcp_tapered_parity");
    let mut backend = HeadlessMcpBackend::new(HeadlessMcpConfig {
        initial_project: None,
        config_dir: Some(tmp.0.join("cfg")),
        allow_write: true,
    })
    .unwrap();

    // 1. Add TaperedBallEndmill via tools_manage
    let (err, add_tb) = backend_call_tool(
        &mut backend,
        "tools_manage",
        json!({
            "action": "add",
            "tool": "tb5_mcp",
            "tool_number": 28,
            "name": "5deg Tapered Ball",
            "cutter_type": "tapered_ball",
            "tip_diameter_mm": 1.0,
            "taper_angle_deg": 5.0,
            "shank_diameter_mm": 3.175,
            "flute_length_mm": 15.0,
            "overall_length_mm": 38.0,
            "flutes": 2
        }),
    );
    assert!(!err, "tools_manage add tapered_ball failed: {add_tb}");

    let (err, insp_tb) = backend_call_tool(
        &mut backend,
        "tools_manage",
        json!({ "action": "inspect", "tool": "tb5_mcp" }),
    );
    assert!(!err, "inspect tapered_ball failed: {insp_tb}");
    assert_eq!(insp_tb["geometry"]["type"], "tapered_ball_endmill");
    assert_eq!(insp_tb["geometry"]["tip_diameter_mm"], 1.0);
    assert_eq!(insp_tb["geometry"]["taper_angle_deg"], 5.0);
    assert_eq!(insp_tb["geometry"]["shank_diameter_mm"], 3.175);

    // 2. Edit TaperedBallEndmill via tools_manage
    let (err, edit_tb) = backend_call_tool(
        &mut backend,
        "tools_manage",
        json!({
            "action": "edit",
            "tool": "tb5_mcp",
            "tip_diameter_mm": 0.5,
            "taper_angle_deg": 7.5
        }),
    );
    assert!(!err, "tools_manage edit tapered_ball failed: {edit_tb}");
    assert_eq!(edit_tb["geometry"]["tip_diameter_mm"], 0.5);
    assert_eq!(edit_tb["geometry"]["taper_angle_deg"], 7.5);

    // 3. Add 20deg 0.1mm Tip ChamferMill (verifying tip_diameter_mm is NOT hardcoded to 0.2!)
    let (err, add_ch) = backend_call_tool(
        &mut backend,
        "tools_manage",
        json!({
            "action": "add",
            "tool": "v20_mcp",
            "tool_number": 27,
            "name": "20deg 0.1mm V-Engraver",
            "cutter_type": "chamfer",
            "diameter_mm": 3.175,
            "tip_diameter_mm": 0.1,
            "included_angle_deg": 20.0,
            "shank_diameter_mm": 3.175,
            "flute_length_mm": 8.75,
            "overall_length_mm": 38.0,
            "flutes": 1
        }),
    );
    assert!(!err, "tools_manage add chamfer failed: {add_ch}");

    let (err, insp_ch) = backend_call_tool(
        &mut backend,
        "tools_manage",
        json!({ "action": "inspect", "tool": "v20_mcp" }),
    );
    assert!(!err, "inspect chamfer failed: {insp_ch}");
    assert_eq!(insp_ch["geometry"]["type"], "chamfer_mill");
    assert_eq!(insp_ch["geometry"]["included_angle_deg"], 20.0);
    assert_eq!(insp_ch["geometry"]["tip_diameter_mm"], 0.1);
    assert_eq!(insp_ch["geometry"]["shank_diameter_mm"], 3.175);

    // 4. Edit ChamferMill angle & tip via tools_manage
    let (err, edit_ch) = backend_call_tool(
        &mut backend,
        "tools_manage",
        json!({
            "action": "edit",
            "tool": "v20_mcp",
            "included_angle_deg": 30.0,
            "tip_diameter_mm": 0.05
        }),
    );
    assert!(!err, "tools_manage edit chamfer failed: {edit_ch}");
    assert_eq!(edit_ch["geometry"]["included_angle_deg"], 30.0);
    assert_eq!(edit_ch["geometry"]["tip_diameter_mm"], 0.05);

    // 5. verify_gcode with explicit tapered_ball and 20deg chamfer tool overrides
    let (err, vg) = backend_call_tool(
        &mut backend,
        "verify_gcode",
        json!({
            "gcode_text": "G90 G21 G54\nT1 M6\nS15000 M3\nG0 X0 Y0 Z10\nG1 Z-1 F200\nG1 X10 F400\nG0 Z10\nT2 M6\nG0 X0 Y5 Z10\nG1 Z-0.5 F200\nG1 X10 F400\nG0 Z10\nM5\nM30\n",
            "backend": "cpu",
            "tools": [
                {
                    "tool_number": 1,
                    "type": "tapered_ball",
                    "tip_diameter_mm": 1.0,
                    "taper_angle_deg": 5.0,
                    "shank_diameter_mm": 3.175,
                    "flute_length_mm": 15.0,
                    "stickout_length_mm": 20.0
                },
                {
                    "tool_number": 2,
                    "type": "chamfer",
                    "diameter_mm": 3.175,
                    "tip_diameter_mm": 0.1,
                    "included_angle_deg": 20.0,
                    "flute_length_mm": 8.75,
                    "stickout_length_mm": 16.0
                }
            ]
        }),
    );
    assert!(!err, "verify_gcode tapered overrides failed: {vg}");
    assert_eq!(vg["passed"], json!(true));
    let resolved = vg["resolved_tools"].as_array().unwrap();
    let rt1 = resolved.iter().find(|t| t["tool_number"] == 1).unwrap();
    assert_eq!(rt1["kind"], "Tapered Ball Endmill");
    assert_eq!(rt1["tip_diameter_mm"], 1.0);
    assert_eq!(rt1["taper_angle_deg"], 5.0);
    assert_eq!(rt1["shank_diameter_mm"], 3.175);
    let rt2 = resolved.iter().find(|t| t["tool_number"] == 2).unwrap();
    assert_eq!(rt2["kind"], "Chamfer / Spot Mill");
    assert_eq!(rt2["included_angle_deg"], 20.0);
    assert_eq!(rt2["tip_diameter_mm"], 0.1);
}
