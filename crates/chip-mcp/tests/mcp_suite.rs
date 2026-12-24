#![deny(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Comprehensive protocol, transport, security, write-gate, and end-to-end CAM workflow
//! test suite for `chip-mcp` (Milestone 138).

use std::{
    collections::BTreeSet,
    io::{BufReader, Cursor, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use chip_mcp::{
    BindScope, HeadlessMcpBackend, HeadlessMcpConfig, HttpServerConfig, HttpTransportError,
    JSONRPC_INVALID_PARAMS, JSONRPC_INVALID_REQUEST, JSONRPC_METHOD_NOT_FOUND, JSONRPC_PARSE_ERROR,
    MCP_PROTOCOL_FALLBACK_VERSION, MCP_PROTOCOL_VERSION, McpDispatchOutcome, McpServer,
    SecurityValidationError, base64, constant_time_eq, generate_bearer_token, serve_stdio_with_io,
    start_http_server,
};
use serde_json::{Value, json};

struct ScopedTempDir(PathBuf);

impl ScopedTempDir {
    fn new(tag: &str) -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let id = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("chip_mcp_test_{tag}_{}_{}", std::process::id(), id));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }
}

impl Drop for ScopedTempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn new_server(allow_write: bool, cfg_dir: Option<PathBuf>) -> McpServer<HeadlessMcpBackend> {
    let backend = HeadlessMcpBackend::new(HeadlessMcpConfig {
        initial_project: None,
        config_dir: cfg_dir,
        allow_write,
    })
    .expect("initialize headless backend");
    McpServer::new(backend)
}

fn rpc_ok(server: &mut McpServer<HeadlessMcpBackend>, req: Value) -> Value {
    let raw = serde_json::to_string(&req).unwrap();
    match server.handle_raw_message(&raw) {
        McpDispatchOutcome::Response(resp) => {
            assert!(
                resp.error.is_none(),
                "expected JSON-RPC ok, got error: {:?}",
                resp.error
            );
            resp.result.expect("missing result")
        }
        McpDispatchOutcome::NotificationAccepted => panic!("expected response, got notification"),
    }
}

fn call_tool_json(
    server: &mut McpServer<HeadlessMcpBackend>,
    name: &str,
    arguments: Value,
) -> (bool, Value) {
    let res = rpc_ok(
        server,
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": { "name": name, "arguments": arguments }
        }),
    );
    let is_error = res.get("isError").and_then(Value::as_bool).unwrap_or(false);
    let text = res["content"][0]["text"]
        .as_str()
        .expect("tool text content");
    let parsed =
        serde_json::from_str::<Value>(text).unwrap_or_else(|_| Value::String(text.to_string()));
    (is_error, parsed)
}

fn send_raw_http(addr: SocketAddr, raw_request: &[u8]) -> (u16, String, String) {
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(3)).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("set_read_timeout");
    stream.write_all(raw_request).expect("write request");
    stream.flush().expect("flush");

    let mut buf = Vec::new();
    let _ = stream.read_to_end(&mut buf);
    let text = String::from_utf8_lossy(&buf).into_owned();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let status = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    (status, head.to_string(), body.to_string())
}

#[test]
fn base64_roundtrips_and_rejects_malformed_inputs() {
    let cases: &[&[u8]] = &[
        b"",
        b"f",
        b"fo",
        b"foo",
        b"foob",
        b"fooba",
        b"foobar",
        b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\xff\xfe\x80\x01",
    ];
    for &raw in cases {
        let enc = base64::encode(raw);
        let dec = base64::decode(&enc).expect("decode valid base64");
        assert_eq!(dec, raw);
    }
    assert_eq!(base64::encode(b"foobar"), "Zm9vYmFy");
    assert!(base64::decode("abc").is_err());
    assert!(base64::decode("@@@@").is_err());
    assert!(base64::decode("ab=c").is_err());
}

#[test]
fn bearer_token_generation_and_constant_time_eq() {
    let t1 = generate_bearer_token();
    let t2 = generate_bearer_token();
    assert_eq!(t1.len(), 64);
    assert_eq!(t2.len(), 64);
    assert!(
        t1.chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    );
    assert_ne!(t1, t2);
    assert!(constant_time_eq(t1.as_bytes(), t1.as_bytes()));
    assert!(!constant_time_eq(t1.as_bytes(), t2.as_bytes()));
    assert!(!constant_time_eq(b"short", b"longer"));
}

#[test]
fn jsonrpc_handshake_versions_errors_and_catalog_integrity() {
    let mut server = new_server(false, None);

    // Parse error (-32700)
    let McpDispatchOutcome::Response(parse_err) = server.handle_raw_message("{not valid json")
    else {
        panic!("expected error response");
    };
    assert_eq!(parse_err.error.unwrap().code, JSONRPC_PARSE_ERROR);

    // Invalid jsonrpc version (-32600)
    let McpDispatchOutcome::Response(ver_err) =
        server.handle_raw_message(r#"{"jsonrpc":"1.0","id":1,"method":"ping"}"#)
    else {
        panic!("expected error response");
    };
    assert_eq!(ver_err.error.unwrap().code, JSONRPC_INVALID_REQUEST);

    // Method not found (-32601)
    let McpDispatchOutcome::Response(meth_err) =
        server.handle_raw_message(r#"{"jsonrpc":"2.0","id":2,"method":"unknown/method"}"#)
    else {
        panic!("expected error response");
    };
    assert_eq!(meth_err.error.unwrap().code, JSONRPC_METHOD_NOT_FOUND);

    // Invalid params (-32602)
    let McpDispatchOutcome::Response(param_err) =
        server.handle_raw_message(r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{}}"#)
    else {
        panic!("expected error response");
    };
    assert_eq!(param_err.error.unwrap().code, JSONRPC_INVALID_PARAMS);

    // Negotiate 2025-03-26
    let init_new = rpc_ok(
        &mut server,
        json!({
            "jsonrpc": "2.0",
            "id": 10,
            "method": "initialize",
            "params": {
                "protocolVersion": MCP_PROTOCOL_VERSION,
                "clientInfo": { "name": "test-client", "version": "1.0" }
            }
        }),
    );
    assert_eq!(init_new["protocolVersion"], MCP_PROTOCOL_VERSION);
    assert!(init_new["capabilities"]["tools"].is_object());
    assert!(init_new["capabilities"]["resources"].is_object());
    assert!(init_new["capabilities"]["prompts"].is_object());

    // Negotiate fallback 2024-11-05
    let init_old = rpc_ok(
        &mut server,
        json!({
            "jsonrpc": "2.0",
            "id": 11,
            "method": "initialize",
            "params": { "protocolVersion": MCP_PROTOCOL_FALLBACK_VERSION }
        }),
    );
    assert_eq!(init_old["protocolVersion"], MCP_PROTOCOL_FALLBACK_VERSION);

    // Notification accepted with no response
    assert_eq!(
        server.handle_raw_message(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#),
        McpDispatchOutcome::NotificationAccepted
    );
    assert!(server.stats().initialized);

    // Ping
    let ping = rpc_ok(
        &mut server,
        json!({"jsonrpc": "2.0", "id": 12, "method": "ping"}),
    );
    assert_eq!(ping, json!({}));

    // Tools catalog: 53 unique valid schemas
    let tools_res = rpc_ok(
        &mut server,
        json!({"jsonrpc": "2.0", "id": 13, "method": "tools/list"}),
    );
    let tools = tools_res["tools"].as_array().expect("tools array");
    assert_eq!(tools.len(), 53, "expected all 53 core CAM tools");
    let mut seen_names = BTreeSet::new();
    for t in tools {
        let name = t["name"].as_str().expect("tool name");
        assert!(
            seen_names.insert(name.to_string()),
            "duplicate tool '{name}'"
        );
        assert!(!t["description"].as_str().unwrap_or("").is_empty());
        assert_eq!(t["inputSchema"]["type"], "object");
        assert!(t["inputSchema"]["properties"].is_object());
    }

    // Resources (7 static) + Templates (2) + Prompts (4)
    let res_list = rpc_ok(
        &mut server,
        json!({"jsonrpc": "2.0", "id": 14, "method": "resources/list"}),
    );
    assert_eq!(res_list["resources"].as_array().unwrap().len(), 7);

    let tmpl_list = rpc_ok(
        &mut server,
        json!({"jsonrpc": "2.0", "id": 15, "method": "resources/templates/list"}),
    );
    assert_eq!(tmpl_list["resourceTemplates"].as_array().unwrap().len(), 2);

    let prompt_list = rpc_ok(
        &mut server,
        json!({"jsonrpc": "2.0", "id": 16, "method": "prompts/list"}),
    );
    assert_eq!(prompt_list["prompts"].as_array().unwrap().len(), 4);
}

#[test]
fn read_only_default_blocks_mutations_and_allows_reads() {
    let tmp = ScopedTempDir::new("readonly_gate");
    let mut server = new_server(false, Some(tmp.0.clone()));

    // Read-only tools succeed out of the box
    let (err, info) = call_tool_json(&mut server, "project_info", json!({}));
    assert!(!err, "project_info must work in read-only mode: {info}");
    let (err, mats) = call_tool_json(&mut server, "materials_list", json!({}));
    assert!(!err);
    assert_eq!(mats["count"], 13);
    let (err, calc) = call_tool_json(
        &mut server,
        "tools_calc",
        json!({ "diameter_mm": 6.0, "flutes": 3, "sfm": 200.0, "chipload_mm": 0.04, "ae_mm": 0.6 }),
    );
    assert!(!err, "tools_calc failed: {calc}");
    let (err, samples) = call_tool_json(&mut server, "samples_manage", json!({ "action": "list" }));
    assert!(!err);
    assert!(samples["count"].as_u64().unwrap() >= 30);

    // Mutating and file-writing tools MUST return structured isError: true citing --allow-write
    for (tool, args) in [
        ("project_new", json!({ "name": "Blocked" })),
        (
            "project_save",
            json!({ "output_path": tmp.0.join("x.chip.toml").display().to_string() }),
        ),
        ("setup_manage", json!({ "action": "add" })),
        ("op_add", json!({ "strategy": "pocket_2d" })),
        ("sketch_manage", json!({ "action": "create", "name": "Sk" })),
        ("workholding_add", json!({ "kind": "spoilboard" })),
        ("advisor_fix", json!({})),
        (
            "build_gcode",
            json!({ "output_dir": tmp.0.join("out").display().to_string() }),
        ),
        (
            "machines_manage",
            json!({ "action": "clone", "id": "generic", "new_id": "g2" }),
        ),
        (
            "posts_manage",
            json!({ "action": "clone", "id": "grbl", "new_id": "p2" }),
        ),
        (
            "samples_manage",
            json!({ "action": "load", "slug": "machined-plate" }),
        ),
        (
            "generate",
            json!({ "emit_cl_path": tmp.0.join("cl.json").display().to_string() }),
        ),
    ] {
        let (is_err, payload) = call_tool_json(&mut server, tool, args);
        assert!(is_err, "tool '{tool}' must be blocked in read-only mode");
        let msg = payload.as_str().unwrap_or("");
        assert!(
            msg.contains("--allow-write"),
            "tool '{tool}' error must guide user to --allow-write, got: {msg}"
        );
    }
}

#[test]
fn http_config_security_validation_enforces_non_loopback_bearer_token() {
    // Default loopback config without token is valid
    let valid_lo = HttpServerConfig::default().validate().expect("loopback ok");
    assert_eq!(valid_lo.scope, BindScope::Loopback);

    // Non-loopback without token MUST be rejected
    for host in ["0.0.0.0", "::", "192.168.1.50"] {
        let cfg = HttpServerConfig {
            host: host.to_string(),
            port: 0,
            auth_token: None,
            ..HttpServerConfig::default()
        };
        let err = cfg
            .validate()
            .expect_err("non-loopback without token must fail");
        assert!(matches!(
            err,
            SecurityValidationError::NonLoopbackRequiresToken { .. }
        ));
    }

    // Whitespace-only token MUST be rejected
    let ws_cfg = HttpServerConfig {
        host: "0.0.0.0".to_string(),
        port: 0,
        auth_token: Some("   \t ".to_string()),
        ..HttpServerConfig::default()
    };
    assert!(matches!(
        ws_cfg.validate().unwrap_err(),
        SecurityValidationError::EmptyAuthToken
    ));

    // Non-loopback WITH non-empty token MUST succeed
    let net_cfg = HttpServerConfig {
        host: "0.0.0.0".to_string(),
        port: 0,
        auth_token: Some("super-secret-token".to_string()),
        ..HttpServerConfig::default()
    }
    .validate()
    .expect("0.0.0.0 with token must succeed");
    assert_eq!(net_cfg.scope, BindScope::Network);
}

#[test]
fn http_transport_loopback_security_headers_chunked_limits_and_addr_in_use() {
    let server = new_server(false, None);
    let mut cfg = HttpServerConfig::loopback(0);
    cfg.max_body_bytes = 2048;
    cfg.max_header_bytes = 1024;

    let mut handle = start_http_server(server, cfg).expect("start loopback http server");
    let addr = handle.bound_addr();

    // 1. AddrInUse diagnostic when binding same port again
    let conflict_err = match start_http_server(
        new_server(false, None),
        HttpServerConfig::loopback(addr.port()),
    ) {
        Ok(_) => panic!("expected PortInUse error"),
        Err(err) => err,
    };
    assert!(
        matches!(conflict_err, HttpTransportError::PortInUse { .. }),
        "expected PortInUse, got: {conflict_err}"
    );

    // 2. GET /health -> 200 OK
    let req = format!(
        "GET /health HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n\r\n",
        addr.port()
    );
    let (status, _, body) = send_raw_http(addr, req.as_bytes());
    assert_eq!(status, 200);
    assert!(body.contains("chipcutter-mcp"));

    // 3. GET /mcp -> 405 Method Not Allowed with Allow: POST, DELETE
    let req = format!(
        "GET /mcp HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n\r\n",
        addr.port()
    );
    let (status, head, _) = send_raw_http(addr, req.as_bytes());
    assert_eq!(status, 405);
    assert!(head.contains("Allow: POST, DELETE"));

    // 4. DNS-rebinding bad Host -> 403 Forbidden
    let req = b"POST /mcp HTTP/1.1\r\nHost: attacker.example:7842\r\nContent-Length: 2\r\n\r\n{}";
    let (status, _, _) = send_raw_http(addr, req);
    assert_eq!(status, 403);

    // 5. Cross-origin Origin headers -> 403 Forbidden (including localhost suffix trick)
    for bad_origin in ["https://evil.example", "http://localhost.evil.example"] {
        let req = format!(
            "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nOrigin: {bad_origin}\r\nContent-Length: 2\r\n\r\n{{}}",
            addr.port()
        );
        let (status, _, _) = send_raw_http(addr, req.as_bytes());
        assert_eq!(status, 403, "origin '{bad_origin}' must be rejected");
    }

    // 6. Valid loopback Origin + POST /mcp initialize -> 200 OK + Mcp-Session-Id
    let payload = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26"}}"#;
    let req = format!(
        "POST /mcp HTTP/1.1\r\nHost: localhost:{}\r\nOrigin: http://127.0.0.1:5173\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
        addr.port(),
        payload.len(),
        payload
    );
    let (status, head, body) = send_raw_http(addr, req.as_bytes());
    assert_eq!(status, 200);
    assert!(head.contains("Mcp-Session-Id:"));
    assert!(
        !head
            .to_ascii_lowercase()
            .contains("access-control-allow-origin: *")
    );
    let parsed: Value = serde_json::from_str(&body).expect("valid json");
    assert_eq!(parsed["result"]["protocolVersion"], MCP_PROTOCOL_VERSION);

    // 7. Chunked Transfer-Encoding -> 200 OK
    let ping = r#"{"jsonrpc":"2.0","id":2,"method":"ping"}"#;
    let req = format!(
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{}\r\n0\r\n\r\n",
        addr.port(),
        ping.len(),
        ping
    );
    let (status, _, body) = send_raw_http(addr, req.as_bytes());
    assert_eq!(status, 200);
    assert!(body.contains("\"result\":{}"));

    // 8. Notification -> 202 Accepted
    let notif = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;
    let req = format!(
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Length: {}\r\n\r\n{}",
        addr.port(),
        notif.len(),
        notif
    );
    let (status, _, _) = send_raw_http(addr, req.as_bytes());
    assert_eq!(status, 202);

    // 9. Oversized body (> 2048 bytes configured above) -> 413 Payload Too Large
    let big = "a".repeat(3000);
    let req = format!(
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Length: {}\r\n\r\n{}",
        addr.port(),
        big.len(),
        big
    );
    let (status, _, _) = send_raw_http(addr, req.as_bytes());
    assert_eq!(status, 413);

    // 10. DELETE /mcp -> 204 No Content
    let req = format!(
        "DELETE /mcp HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n\r\n",
        addr.port()
    );
    let (status, _, _) = send_raw_http(addr, req.as_bytes());
    assert_eq!(status, 204);

    handle.shutdown();
    assert!(!handle.is_running());
}

#[test]
fn http_transport_network_mode_requires_bearer_token_and_rejects_cross_origin() {
    let token = generate_bearer_token();
    let cfg = HttpServerConfig {
        host: "0.0.0.0".to_string(),
        port: 0,
        auth_token: Some(token.clone()),
        ..HttpServerConfig::default()
    };
    let mut handle = start_http_server(new_server(false, None), cfg).expect("start network http");
    let connect_addr = SocketAddr::from(([127, 0, 0, 1], handle.bound_addr().port()));

    let ping = r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#;

    // Missing token -> 401 Unauthorized
    let req = format!(
        "POST /mcp HTTP/1.1\r\nHost: 192.168.1.10:{}\r\nContent-Length: {}\r\n\r\n{}",
        connect_addr.port(),
        ping.len(),
        ping
    );
    let (status, head, _) = send_raw_http(connect_addr, req.as_bytes());
    assert_eq!(status, 401);
    assert!(head.contains("WWW-Authenticate: Bearer"));

    // Wrong token -> 401 Unauthorized
    let req = format!(
        "POST /mcp HTTP/1.1\r\nHost: 192.168.1.10:{}\r\nAuthorization: Bearer wrong-token\r\nContent-Length: {}\r\n\r\n{}",
        connect_addr.port(),
        ping.len(),
        ping
    );
    let (status, _, _) = send_raw_http(connect_addr, req.as_bytes());
    assert_eq!(status, 401);

    // Cross-origin browser request even WITH valid token -> 403 Forbidden
    let req = format!(
        "POST /mcp HTTP/1.1\r\nHost: 192.168.1.10:{}\r\nOrigin: https://evil.example\r\nAuthorization: Bearer {token}\r\nContent-Length: {}\r\n\r\n{}",
        connect_addr.port(),
        ping.len(),
        ping
    );
    let (status, _, _) = send_raw_http(connect_addr, req.as_bytes());
    assert_eq!(status, 403);

    // Valid Bearer token -> 200 OK
    let req = format!(
        "POST /mcp HTTP/1.1\r\nHost: 192.168.1.10:{}\r\nAuthorization: Bearer {token}\r\nContent-Length: {}\r\n\r\n{}",
        connect_addr.port(),
        ping.len(),
        ping
    );
    let (status, _, body) = send_raw_http(connect_addr, req.as_bytes());
    assert_eq!(status, 200);
    assert!(body.contains("\"result\":{}"));

    handle.shutdown();
    // Ensure port is immediately released
    let _rebind = TcpListener::bind(connect_addr);
}

#[test]
fn stdio_transport_and_end_to_end_headless_cam_workflow_with_allow_write() {
    let tmp = ScopedTempDir::new("e2e_workflow");
    let cfg_dir = tmp.0.join("cfg");
    std::fs::create_dir_all(&cfg_dir).unwrap();
    let proj_path = tmp.0.join("mcp_bracket.chip.toml");
    let out_dir = tmp.0.join("gcode_out");

    // 1. Verify stdio transport line-delimited framing (initialize + notification + ping)
    let mut stdio_server = new_server(false, Some(cfg_dir.clone()));
    let input = concat!(
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2025-03-26\"}}\n",
        "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n",
        "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"ping\"}\n"
    );
    let mut out_bytes = Vec::new();
    serve_stdio_with_io(
        &mut stdio_server,
        BufReader::new(Cursor::new(input)),
        &mut out_bytes,
    )
    .expect("serve stdio");
    let out_text = String::from_utf8(out_bytes).expect("utf8 stdio output");
    let lines: Vec<&str> = out_text.lines().collect();
    assert_eq!(lines.len(), 2, "notification must produce no stdout line");
    let r1: Value = serde_json::from_str(lines[0]).unwrap();
    let r2: Value = serde_json::from_str(lines[1]).unwrap();
    assert_eq!(r1["id"], 1);
    assert_eq!(r1["result"]["protocolVersion"], MCP_PROTOCOL_VERSION);
    assert_eq!(r2["id"], 2);
    assert_eq!(r2["result"], json!({}));

    // 2. End-to-end CAM workflow with allow_write = true
    let mut server = new_server(true, Some(cfg_dir));

    let (err, res) = call_tool_json(
        &mut server,
        "project_new",
        json!({
            "name": "MCP Bracket",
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
    assert!(proj_path.is_file());

    let (err, res) = call_tool_json(
        &mut server,
        "workholding_add",
        json!({ "kind": "spoilboard", "thickness_mm": 18.0, "allowed_overcut_mm": 0.5 }),
    );
    assert!(!err, "workholding_add failed: {res}");

    let (err, res) = call_tool_json(
        &mut server,
        "sketch_manage",
        json!({ "action": "create", "id": "sk_plate", "name": "Plate", "cut_depth_mm": 6.0 }),
    );
    assert!(!err, "sketch create failed: {res}");

    let (err, res) = call_tool_json(
        &mut server,
        "sketch_manage",
        json!({
            "action": "add_rect",
            "sketch": "sk_plate",
            "id": "pocket",
            "x": 50.0,
            "y": 30.0,
            "width": 40.0,
            "height": 20.0,
            "corner_radius": 4.0
        }),
    );
    assert!(!err, "add_rect pocket failed: {res}");

    let (err, res) = call_tool_json(
        &mut server,
        "sketch_manage",
        json!({
            "action": "add_rect",
            "sketch": "sk_plate",
            "id": "outer",
            "x": 50.0,
            "y": 30.0,
            "width": 80.0,
            "height": 40.0,
            "corner_radius": 4.0
        }),
    );
    assert!(!err, "add_rect outer failed: {res}");

    let (err, res) = call_tool_json(
        &mut server,
        "op_add",
        json!({
            "strategy": "pocket_2d",
            "id": "op_pocket",
            "name": "Center Pocket",
            "tool": "T1",
            "preset": "auto",
            "top": "stock_top",
            "bottom": "stock_top-3",
            "stepdown": "1.5",
            "multiple_depths": true
        }),
    );
    assert!(!err, "op_add pocket failed: {res}");

    let (err, res) = call_tool_json(
        &mut server,
        "op_select",
        json!({ "op": "op_pocket", "sketches": ["sk_plate/entity/pocket"] }),
    );
    assert!(!err, "op_select pocket failed: {res}");

    let (err, res) = call_tool_json(
        &mut server,
        "op_add",
        json!({
            "strategy": "contour_2d",
            "id": "op_profile",
            "name": "Outer Profile",
            "tool": "T1",
            "preset": "auto",
            "top": "stock_top",
            "bottom": "stock_bottom",
            "stepdown": "2.0",
            "multiple_depths": true,
            "tabs_count": 4,
            "tabs_width": "5",
            "tabs_height": "1.5"
        }),
    );
    assert!(!err, "op_add contour failed: {res}");

    let (err, res) = call_tool_json(
        &mut server,
        "op_select",
        json!({ "op": "op_profile", "sketches": ["sk_plate/entity/outer"] }),
    );
    assert!(!err, "op_select contour failed: {res}");

    let (err, val) = call_tool_json(
        &mut server,
        "validate",
        json!({ "generate": true, "physics": true, "strict_physics": true }),
    );
    assert!(!err, "validate tool error: {val}");
    assert_eq!(val["passed"], json!(true), "validate did not pass: {val}");

    let (err, sim) = call_tool_json(
        &mut server,
        "simulate",
        json!({ "engine": "heightmap", "backend": "cpu" }),
    );
    assert!(!err, "simulate error: {sim}");
    assert_eq!(sim["passed"], json!(true), "simulate failed: {sim}");
    assert_eq!(sim["setups"][0]["critical_error_count"], 0);

    let (err, built) = call_tool_json(
        &mut server,
        "build_gcode",
        json!({ "output_dir": out_dir.display().to_string() }),
    );
    assert!(!err, "build_gcode error: {built}");
    assert!(built["file_count"].as_u64().unwrap_or(0) >= 1);
    assert!(out_dir.join("build_summary.json").is_file());

    // 3. Verify all static & templated resource reads
    for uri in [
        "chipcutter://project/manifest",
        "chipcutter://project/summary",
        "chipcutter://materials",
        "chipcutter://machines",
        "chipcutter://posts",
        "chipcutter://tools/global",
        "chipcutter://samples",
        "chipcutter://setup/setup_1",
        "chipcutter://operation/setup_1/op_pocket",
    ] {
        let res = rpc_ok(
            &mut server,
            json!({
                "jsonrpc": "2.0",
                "id": 99,
                "method": "resources/read",
                "params": { "uri": uri }
            }),
        );
        let text = res["contents"][0]["text"].as_str().expect("resource text");
        assert!(!text.is_empty(), "resource {uri} returned empty text");
    }

    // 4. Verify all 4 guided machinist prompts render cleanly
    for prompt_name in [
        "setup-new-part",
        "diagnose-machinability",
        "verify-and-post",
        "two-sided-flip-setup",
    ] {
        let res = rpc_ok(
            &mut server,
            json!({
                "jsonrpc": "2.0",
                "id": 100,
                "method": "prompts/get",
                "params": { "name": prompt_name, "arguments": {} }
            }),
        );
        assert!(!res["messages"].as_array().unwrap().is_empty());
    }
}

#[test]
fn mcp_simulate_schema_harmonized_and_build_gcode_warning_gate() {
    let tmp = ScopedTempDir::new("mcp_warning_gate");
    let cfg_dir = tmp.0.join("cfg");
    let blocked_dir = tmp.0.join("gcode_blocked");
    let allowed_dir = tmp.0.join("gcode_allowed");
    let mut server = new_server(true, Some(cfg_dir));

    let (err, _) = call_tool_json(
        &mut server,
        "project_new",
        json!({ "name": "MCP Warning Gate", "machine_id": "carvera-air", "material_id": "al-6061" }),
    );
    assert!(!err);

    // Add a short-flute 6mm flat endmill (flute_length = 4 mm, stickout = 30 mm) so a 6 mm pocket
    // triggers FluteLengthExceeded (Warning) with 0 critical errors.
    let (err, tool_res) = call_tool_json(
        &mut server,
        "tools_manage",
        json!({
            "action": "add",
            "tool": "t_short_flute",
            "tool_number": 99,
            "name": "6mm Short Flute",
            "cutter_type": "flat",
            "diameter_mm": 6.0,
            "flute_length_mm": 4.0,
            "overall_length_mm": 50.0,
            "stickout_mm": 30.0,
            "flutes": 3
        }),
    );
    assert!(!err, "tools_manage add failed: {tool_res}");

    let (err, _) = call_tool_json(
        &mut server,
        "setup_set_stock",
        json!({ "mode": "fixed_box", "width_x": 60.0, "depth_y": 40.0, "height_z": 20.0 }),
    );
    assert!(!err);

    let (err, res) = call_tool_json(
        &mut server,
        "op_add",
        json!({
            "strategy": "facing",
            "id": "op_deep_face",
            "name": "Deep Face",
            "tool": "t_short_flute",
            "top": "stock_top",
            "bottom": "stock_top-6",
            "multiple_depths": false
        }),
    );
    assert!(!err, "op_add failed: {res}");

    let (err, gen_res) = call_tool_json(&mut server, "generate", json!({}));
    assert!(!err, "generate failed: {gen_res}");

    // 1. Verify harmonized simulate JSON schema for BOTH single-setup and all_setups=true
    for all_setups in [false, true] {
        let (err, sim) = call_tool_json(
            &mut server,
            "simulate",
            json!({ "engine": "heightmap", "backend": "cpu", "all_setups": all_setups }),
        );
        assert!(!err, "simulate(all_setups={all_setups}) failed: {sim}");
        assert_eq!(sim["passed"], json!(true));
        let setup_entry = &sim["setups"][0];
        assert_eq!(setup_entry["passed"], json!(true));
        assert_eq!(setup_entry["critical_error_count"], json!(0));
        assert!(
            setup_entry["warning_count"].as_u64().unwrap_or(0) >= 1,
            "expected >= 1 warning for all_setups={all_setups}: {sim}"
        );
        assert_eq!(
            setup_entry["diagnostic_count"],
            setup_entry["issue_counts"]["total"]
        );
        assert!(setup_entry["engine"].is_string());
        assert!(
            setup_entry["issue_counts"]["flute_length_exceeded"]
                .as_u64()
                .unwrap_or(0)
                >= 1,
            "expected issue_counts.flute_length_exceeded >= 1: {sim}"
        );
    }

    // 2. Without allow_warnings=true, build_gcode MUST block and emit zero files
    let (err, blocked) = call_tool_json(
        &mut server,
        "build_gcode",
        json!({ "output_dir": blocked_dir.display().to_string() }),
    );
    assert!(
        err,
        "build_gcode must block on simulation warnings: {blocked}"
    );
    assert!(
        blocked
            .as_str()
            .unwrap_or("")
            .contains("allow_warnings=true"),
        "expected allow_warnings=true hint, got: {blocked}"
    );
    if blocked_dir.exists() {
        let count = std::fs::read_dir(&blocked_dir).unwrap().count();
        assert_eq!(count, 0, "blocked build_gcode must not emit G-code files");
    }

    // 3. With allow_warnings=true, build_gcode MUST succeed and emit G-code + build_summary.json
    let (err, allowed) = call_tool_json(
        &mut server,
        "build_gcode",
        json!({ "output_dir": allowed_dir.display().to_string(), "allow_warnings": true }),
    );
    assert!(
        !err,
        "build_gcode with allow_warnings=true failed: {allowed}"
    );
    assert!(allowed["file_count"].as_u64().unwrap_or(0) >= 1);
    assert!(allowed_dir.join("build_summary.json").is_file());
}

#[test]
fn expanded_workholding_fixtures_mcp_parity() {
    let dir = ScopedTempDir::new("workholding_parity");
    let mut server = new_server(true, Some(dir.0.clone()));

    let (err, _) = call_tool_json(
        &mut server,
        "project_new",
        json!({ "name": "MCP Workholding Parity" }),
    );
    assert!(!err);

    let (err, _) = call_tool_json(
        &mut server,
        "setup_set_stock",
        json!({
            "mode": "fixed_box",
            "width_x": 80.0,
            "depth_y": 60.0,
            "height_z": 20.0
        }),
    );
    assert!(!err);

    // 1. Inception Low Profile Vise with reversible 3 mm step smooth jaws
    let (err, vise_res) = call_tool_json(
        &mut server,
        "workholding_add",
        json!({
            "kind": "vise",
            "vise_preset": "inception_low_profile",
            "jaw_mode": "step_smooth_3mm",
            "include_vise_body": true
        }),
    );
    assert!(!err, "inception vise add failed: {vise_res}");
    assert_eq!(vise_res["kind"], json!("Low-Pro Vise"));
    assert!(vise_res["triangle_count"].as_u64().unwrap_or(0) > 0);
    assert_eq!(
        vise_res["telemetry"]["vise_preset"],
        json!("inception_low_profile")
    );
    assert_eq!(vise_res["telemetry"]["jaw_mode"], json!("step_smooth_3mm"));
    assert_eq!(vise_res["telemetry"]["within_jaw_capacity"], json!(true));

    // 2. Precision V-Block with overhead bridge clamp
    let (err, vb_res) = call_tool_json(
        &mut server,
        "workholding_add",
        json!({
            "kind": "vblock",
            "axis": "x",
            "v_angle_deg": 90.0,
            "block_width_mm": 50.0,
            "block_length_mm": 60.0,
            "block_height_mm": 40.0,
            "groove_depth_mm": 18.0,
            "pair_count": 2,
            "stock_profile": "round_bar",
            "include_bridge_clamp": true
        }),
    );
    assert!(!err, "vblock add failed: {vb_res}");
    assert_eq!(vb_res["kind"], json!("V-Block"));
    assert!(vb_res["triangle_count"].as_u64().unwrap_or(0) > 0);
    assert_eq!(vb_res["telemetry"]["pair_count"], json!(2));
    assert_eq!(vb_res["telemetry"]["include_bridge_clamp"], json!(true));

    // 3. Matched machinist parallels pair
    let (err, par_res) = call_tool_json(
        &mut server,
        "workholding_add",
        json!({
            "kind": "parallels",
            "preset": "thin_3mm",
            "clamp_axis": "y",
            "spacing_mode": "auto"
        }),
    );
    assert!(!err, "parallels add failed: {par_res}");
    assert_eq!(par_res["kind"], json!("Parallels"));
    assert!(par_res["triangle_count"].as_u64().unwrap_or(0) > 0);
    assert!(
        par_res["telemetry"]["clear_channel_width_mm"]
            .as_f64()
            .unwrap_or(0.0)
            > 50.0
    );

    // 4. 1-2-3 setup block (explicit riser_pair, metric on-edge 50 mm up)
    let (err, b123_res) = call_tool_json(
        &mut server,
        "workholding_add",
        json!({
            "kind": "block_123",
            "standard": "metric_255075",
            "orientation": "on_edge_2_up",
            "layout": "riser_pair",
            "yaw_deg": 0.0,
            "pair_spacing_mm": 70.0
        }),
    );
    assert!(!err, "block_123 add failed: {b123_res}");
    assert_eq!(b123_res["kind"], json!("1-2-3 Block"));
    assert!(b123_res["triangle_count"].as_u64().unwrap_or(0) > 0);
    assert_eq!(b123_res["telemetry"]["height_mm"], json!(50.0));
    assert_eq!(b123_res["telemetry"]["layout"], json!("riser_pair"));

    // 4b. 1-2-3 setup block with omitted layout defaults to single individual block
    let (err, b123_single_res) = call_tool_json(
        &mut server,
        "workholding_add",
        json!({
            "kind": "block_123",
            "x_mm": 35.0,
            "y_mm": -15.0
        }),
    );
    assert!(
        !err,
        "default single block_123 add failed: {b123_single_res}"
    );
    assert_eq!(b123_single_res["kind"], json!("1-2-3 Block"));
    assert_eq!(b123_single_res["triangle_count"], json!(12));
    assert_eq!(b123_single_res["telemetry"]["layout"], json!("single"));

    // 5. workholding_list reflects all 5 fixtures with telemetry
    let (err, list_res) = call_tool_json(&mut server, "workholding_list", json!({}));
    assert!(!err, "workholding_list failed: {list_res}");
    let fixtures = list_res["setups"][0]["fixtures"]
        .as_array()
        .expect("fixtures array");
    assert_eq!(fixtures.len(), 5);
    assert!(fixtures.iter().all(|f| f["telemetry"].is_object()));

    // 6. Verify Inception Low Profile Vise jaw capacity error when stock exceeds 128 mm
    let (err, _) = call_tool_json(
        &mut server,
        "setup_set_stock",
        json!({
            "mode": "fixed_box",
            "width_x": 80.0,
            "depth_y": 150.0,
            "height_z": 20.0
        }),
    );
    assert!(!err);
    let (err, val_res) = call_tool_json(&mut server, "validate", json!({}));
    assert!(!err, "validate failed: {val_res}");
    assert_eq!(val_res["passed"], json!(false));
    let val_str = val_res.to_string();
    assert!(
        val_str.contains("jaw opening"),
        "expected jaw opening validation error, got: {val_str}"
    );
}

#[test]
fn workholding_add_mcp_cli_parity_params_and_nonpositive_rejection() {
    let dir = ScopedTempDir::new("workholding_mcp_parity_validation");
    let mut server = new_server(true, Some(dir.0.clone()));

    let (err, _) = call_tool_json(
        &mut server,
        "project_new",
        json!({ "name": "MCP Workholding Parity & Validation" }),
    );
    assert!(!err);
    let (err, _) = call_tool_json(
        &mut server,
        "setup_set_stock",
        json!({
            "mode": "fixed_box",
            "width_x": 100.0,
            "depth_y": 60.0,
            "height_z": 20.0
        }),
    );
    assert!(!err);

    // 1. V-Block full CLI/GUI parity parameters: pair_spacing_mm, seat_mode, x_mm, y_mm, z_ref, z_offset_mm
    let (err, vb) = call_tool_json(
        &mut server,
        "workholding_add",
        json!({
            "kind": "vblock",
            "pair_count": 2,
            "pair_spacing_mm": 85.0,
            "seat_mode": "explicit_z",
            "x_mm": 4.5,
            "y_mm": -2.5,
            "z_ref": "wcs_origin",
            "z_offset_mm": -6.0
        }),
    );
    assert!(!err, "vblock parity add failed: {vb}");
    assert_eq!(vb["telemetry"]["pair_spacing_mm"], json!(85.0));
    assert_eq!(vb["telemetry"]["seat_mode"], json!("explicit_z"));
    assert_eq!(vb["telemetry"]["center_offset_xy_mm"], json!([4.5, -2.5]));
    assert_eq!(vb["telemetry"]["z_ref"], json!("wcs_origin"));
    assert_eq!(vb["telemetry"]["z_offset_mm"], json!(-6.0));
    assert!((vb["telemetry"]["block_top_z_wcs_mm"].as_f64().unwrap() - (-6.0)).abs() < 1e-6);

    // 2. Parallels default preset is thin_3mm + z_ref / z_offset_mm parity
    let (err, par) = call_tool_json(
        &mut server,
        "workholding_add",
        json!({
            "kind": "parallels",
            "z_ref": "wcs_origin",
            "z_offset_mm": -12.5,
            "explicit_span_mm": 54.0
        }),
    );
    assert!(!err, "parallels parity add failed: {par}");
    assert_eq!(par["telemetry"]["preset"], json!("thin_3mm"));
    assert_eq!(par["telemetry"]["parallel_width_mm"], json!(3.0));
    assert_eq!(par["telemetry"]["parallel_height_mm"], json!(24.0));
    assert_eq!(par["telemetry"]["parallel_length_mm"], json!(150.0));
    assert_eq!(par["telemetry"]["auto_space_to_stock"], json!(false));
    assert_eq!(par["telemetry"]["z_ref"], json!("wcs_origin"));
    assert_eq!(par["telemetry"]["z_offset_mm"], json!(-12.5));
    assert!((par["telemetry"]["stock_bottom_z_wcs_mm"].as_f64().unwrap() - (-12.5)).abs() < 1e-6);

    // 3. 1-2-3 setup block z_ref + z_offset_mm parity
    let (err, b123) = call_tool_json(
        &mut server,
        "workholding_add",
        json!({
            "kind": "block_123",
            "layout": "riser_pair",
            "pair_spacing_mm": 82.0,
            "z_ref": "stock_top",
            "z_offset_mm": -18.0
        }),
    );
    assert!(!err, "block_123 parity add failed: {b123}");
    assert_eq!(b123["telemetry"]["pair_spacing_mm"], json!(82.0));
    assert_eq!(b123["telemetry"]["z_ref"], json!("stock_top"));
    assert_eq!(b123["telemetry"]["z_offset_mm"], json!(-18.0));

    // 4. Reject non-positive (<= 0) / out-of-range dimensions explicitly (never silently clamp)
    let invalid_cases = [
        json!({ "kind": "vblock", "block_width_mm": 0.0 }),
        json!({ "kind": "vblock", "block_length_mm": -10.0 }),
        json!({ "kind": "vblock", "block_height_mm": 0.0 }),
        json!({ "kind": "vblock", "groove_depth_mm": -1.0 }),
        json!({ "kind": "vblock", "v_angle_deg": 0.0 }),
        json!({ "kind": "vblock", "v_angle_deg": 25.0 }),
        json!({ "kind": "vblock", "pair_spacing_mm": 0.0 }),
        json!({ "kind": "vblock", "seat_mode": "bogus_mode" }),
        json!({ "kind": "vblock", "z_ref": "bogus_zref" }),
        json!({ "kind": "parallels", "thickness_mm": 0.0 }),
        json!({ "kind": "parallels", "height_mm": -5.0 }),
        json!({ "kind": "parallels", "length_mm": 0.0 }),
        json!({ "kind": "parallels", "explicit_span_mm": -20.0 }),
        json!({ "kind": "parallels", "z_ref": "invalid" }),
        json!({ "kind": "block_123", "pair_spacing_mm": 0.0 }),
        json!({ "kind": "block_123", "pair_spacing_mm": -15.0 }),
        json!({ "kind": "block_123", "z_ref": "invalid" }),
        json!({ "kind": "spoilboard", "thickness_mm": 0.0 }),
        json!({ "kind": "parallels", "margin_mm": -0.5 }),
    ];
    for case in &invalid_cases {
        let (is_err, res) = call_tool_json(&mut server, "workholding_add", case.clone());
        assert!(
            is_err,
            "expected explicit validation rejection for {case}, got success: {res}"
        );
    }

    // Confirm failed calls did not mutate the project (still exactly 3 valid fixtures)
    let (err, list_res) = call_tool_json(&mut server, "workholding_list", json!({}));
    assert!(!err);
    assert_eq!(
        list_res["setups"][0]["fixtures"].as_array().unwrap().len(),
        3
    );
}

#[test]
fn verify_gcode_mcp_pass_crash_inline_workspace_scope_and_write_gate() {
    let dir = ScopedTempDir::new("verify_gcode_mcp");
    let proj_path = dir.0.join("workspace.chip.toml");
    let gcode_clean_path = dir.0.join("clean.nc");
    let gcode_crash_path = dir.0.join("crash.nc");
    let stl_out_path = dir.0.join("final_stock.stl");
    let report_out_path = dir.0.join("report.json");

    let clean_gcode = "\
G90 G21 G17 G54
T1 M6
S12000 M3
G0 X0 Y0 Z15
G0 X0 Y0 Z2
G1 Z-2 F300
G1 X30 Y0 F800
G1 X30 Y20
G1 X0 Y20
G1 X0 Y0
G0 Z15
M5
M30
";
    let crash_gcode = "\
G90 G21 G17 G54
T1 M6
S12000 M3
G0 X0 Y0 Z15
G1 Z-2 F300
G1 X20 Y0 F800
G0 X30 Y10 Z-4
G0 Z15
M5
M30
";
    std::fs::write(&gcode_clean_path, clean_gcode).unwrap();
    std::fs::write(&gcode_crash_path, crash_gcode).unwrap();

    // Create a minimal project so ctx.project_dir is anchored at `dir.0`
    let mut ro_server = new_server(false, Some(dir.0.clone()));
    // Anchor workspace via an empty project file on disk
    let empty_proj = chip_project::ProjectDocument::new("Backplot Workspace");
    std::fs::write(&proj_path, empty_proj.to_toml_string().unwrap()).unwrap();
    let (err, _) = call_tool_json(
        &mut ro_server,
        "project_open",
        json!({ "path": proj_path.display().to_string() }),
    );
    assert!(!err);

    // 1. Read-only verify_gcode with inline gcode_text & explicit tool override succeeds
    let (err, ok_res) = call_tool_json(
        &mut ro_server,
        "verify_gcode",
        json!({
            "gcode_text": clean_gcode,
            "tools": [{ "tool_number": 1, "type": "flat", "diameter_mm": 6.0, "flute_length_mm": 18.0, "stickout_length_mm": 28.0 }],
            "engine": "tri-dexel",
            "backend": "cpu"
        }),
    );
    assert!(!err, "verify_gcode clean failed: {ok_res}");
    assert_eq!(ok_res["passed"], json!(true));
    assert_eq!(ok_res["critical_error_count"], json!(0));
    assert!(ok_res["removed_volume_mm3"].as_f64().unwrap() > 10.0);

    // 2. Read-only verify_gcode detects rapid crash with exact 1-based source_line & source_gcode
    let (err, crash_res) = call_tool_json(
        &mut ro_server,
        "verify_gcode",
        json!({
            "gcode_path": "crash.nc",
            "tools": [{ "tool_number": 1, "diameter_mm": 6.0 }],
            "engine": "tri-dexel",
            "backend": "cpu"
        }),
    );
    assert!(!err, "verify_gcode crash call errored: {crash_res}");
    assert_eq!(crash_res["passed"], json!(false));
    let diags = crash_res["diagnostics"].as_array().unwrap();
    let rapid_diag = diags
        .iter()
        .find(|d| d["kind"] == json!("rapid_into_stock"))
        .expect("expected rapid_into_stock diagnostic");
    assert_eq!(rapid_diag["source_line"], json!(7));
    assert!(
        rapid_diag["source_gcode"]
            .as_str()
            .unwrap_or("")
            .contains("G0 X30 Y10 Z-4")
    );

    // 3. Reject mutually exclusive / missing inputs
    let (err, _) = call_tool_json(&mut ro_server, "verify_gcode", json!({}));
    assert!(
        err,
        "expected rejection when neither gcode_path nor gcode_text given"
    );
    let (err, _) = call_tool_json(
        &mut ro_server,
        "verify_gcode",
        json!({ "gcode_path": "clean.nc", "gcode_text": clean_gcode }),
    );
    assert!(
        err,
        "expected rejection when both gcode_path and gcode_text given"
    );

    // 4. Workspace path confinement rejects `..` traversal and paths outside workspace root
    let (err, _) = call_tool_json(
        &mut ro_server,
        "verify_gcode",
        json!({ "gcode_path": "../outside.nc" }),
    );
    assert!(err, "expected traversal rejection");

    // 5. Conditional write-gate blocks export_stock_stl / report_path in read-only mode
    let (err, denied_stl) = call_tool_json(
        &mut ro_server,
        "verify_gcode",
        json!({
            "gcode_text": clean_gcode,
            "export_stock_stl": "final_stock.stl"
        }),
    );
    assert!(
        err,
        "expected read-only denial for export_stock_stl: {denied_stl}"
    );
    assert!(!stl_out_path.exists());

    // 6. Write-enabled session exports STL and JSON report inside workspace root
    let mut rw_server = new_server(true, Some(dir.0.clone()));
    let (err, _) = call_tool_json(
        &mut rw_server,
        "project_open",
        json!({ "path": proj_path.display().to_string() }),
    );
    assert!(!err);
    let (err, exp_res) = call_tool_json(
        &mut rw_server,
        "verify_gcode",
        json!({
            "gcode_path": "clean.nc",
            "tools": { "T1": { "diameter_mm": 6.0 } },
            "engine": "tri-dexel",
            "backend": "cpu",
            "export_stock_stl": "final_stock.stl",
            "report_path": "report.json"
        }),
    );
    assert!(!err, "verify_gcode write-enabled export failed: {exp_res}");
    assert_eq!(exp_res["passed"], json!(true));
    assert!(stl_out_path.exists());
    assert!(report_out_path.exists());
    assert!(exp_res["exported_stock_stl_triangles"].as_u64().unwrap() > 0);
}

#[test]
fn mcp_multimodel_project_models_cad_inspect_and_setup_set_part_pose() {
    let dir = ScopedTempDir::new("multimodel_mcp");
    let step_a = chip_fixtures::sample_multi_feature_bracket_step(false).unwrap();
    let (step_b, _) = chip_fixtures::sample_revised_part_pair_step().unwrap();
    let step_a_path = dir.0.join("part_a.step");
    let step_b_path = dir.0.join("part_b.step");
    std::fs::write(&step_a_path, step_a.as_bytes()).unwrap();
    std::fs::write(&step_b_path, step_b.as_bytes()).unwrap();

    // 1. Read-only server rejects setup_set_part_pose cleanly via write gate
    let mut ro = new_server(false, Some(dir.0.clone()));
    let (err, denied) = call_tool_json(
        &mut ro,
        "setup_set_part_pose",
        json!({ "part": "model_1", "translate_mm": [10.0, 0.0, 0.0] }),
    );
    assert!(
        err,
        "expected write gate denial for setup_set_part_pose: {denied}"
    );

    // 2. Write-enabled session adds two part models, inspects each by model_id, and positions them
    let mut rw = new_server(true, Some(dir.0.clone()));
    let (err, add_a) = call_tool_json(
        &mut rw,
        "project_models",
        json!({ "action": "add", "model_id": "part_a", "path": step_a_path.display().to_string() }),
    );
    assert!(!err, "add part_a failed: {add_a}");
    let (err, add_b) = call_tool_json(
        &mut rw,
        "project_models",
        json!({ "action": "add", "model_id": "part_b", "path": step_b_path.display().to_string() }),
    );
    assert!(!err, "add part_b failed: {add_b}");

    let (err, list_res) = call_tool_json(&mut rw, "project_models", json!({ "action": "list" }));
    assert!(!err, "list models failed: {list_res}");
    assert_eq!(list_res["models"].as_array().unwrap().len(), 2);

    let (err, insp_b) = call_tool_json(&mut rw, "cad_inspect", json!({ "model_id": "part_b" }));
    assert!(!err, "cad_inspect part_b failed: {insp_b}");
    assert!(!insp_b["bodies"].as_array().unwrap().is_empty());

    // Position part_b at X=+140 mm and verify shared stock expands across both parts
    let (err, pose_res) = call_tool_json(
        &mut rw,
        "setup_set_part_pose",
        json!({
            "part": "part_b",
            "translate_mm": [140.0, 0.0, 0.0],
            "included": true
        }),
    );
    assert!(!err, "setup_set_part_pose failed: {pose_res}");
    assert_eq!(pose_res["part_placements_count"], json!(2));

    let (err, setup_both) = call_tool_json(&mut rw, "setup_inspect", json!({}));
    assert!(!err, "setup_inspect failed: {setup_both}");
    let stock_w_both = setup_both["resolved"]["stock_size_mm"][0].as_f64().unwrap();
    assert!(
        stock_w_both > 180.0,
        "expected wide shared stock, got {stock_w_both}"
    );

    // Exclude part_b and confirm stock shrinks back to part_a alone
    let (err, excl_res) = call_tool_json(
        &mut rw,
        "setup_set_part_pose",
        json!({ "part": "part_b", "included": false }),
    );
    assert!(!err, "exclude part_b failed: {excl_res}");
    let (err, setup_one) = call_tool_json(&mut rw, "setup_inspect", json!({}));
    assert!(!err, "setup_inspect after exclude failed: {setup_one}");
    let stock_w_one = setup_one["resolved"]["stock_size_mm"][0].as_f64().unwrap();
    assert!(
        stock_w_one + 50.0 < stock_w_both,
        "excluding part_b must shrink shared stock: {stock_w_one} vs {stock_w_both}"
    );
}

#[test]
fn mcp_setup_pattern_parts_rect_polar_mirror_update_clear_and_validation() {
    let dir = ScopedTempDir::new("mcp_pattern_parts");
    let step_path = dir.0.join("part_a.step");
    let step_bytes = chip_fixtures::sample_machined_plate_step().expect("sample plate step");
    std::fs::write(&step_path, step_bytes.as_bytes()).expect("write step");

    let mut rw = new_server(true, Some(dir.0.clone()));
    let (err, add_res) = call_tool_json(
        &mut rw,
        "project_models",
        json!({
            "action": "add",
            "model_id": "model_1",
            "path": step_path.display().to_string(),
        }),
    );
    assert!(!err, "add model_1 failed: {add_res}");

    // 1. Rectangular 2x2 array
    let (err, rect_res) = call_tool_json(
        &mut rw,
        "setup_pattern_parts",
        json!({
            "mode": "rect",
            "pattern_id": "grid_1",
            "count_x": 2,
            "count_y": 2,
            "spacing_x_mm": 120.0,
            "spacing_y_mm": 90.0
        }),
    );
    assert!(!err, "rect pattern failed: {rect_res}");
    assert_eq!(rect_res["pattern_id"], json!("grid_1"));
    assert_eq!(rect_res["derived_count"], json!(3));
    assert_eq!(rect_res["total_instance_count"], json!(4));

    // 2. Toggle mirror_x on derived instance via setup_set_part_pose
    let (err, pose_res) = call_tool_json(
        &mut rw,
        "setup_set_part_pose",
        json!({
            "part": "model_1#grid_1_r0_c1",
            "mirror_x": true
        }),
    );
    assert!(!err, "mirror pose on instance failed: {pose_res}");
    assert_eq!(pose_res["placement"]["mirror_x"], json!(true));
    assert_eq!(pose_res["placement"]["instance_id"], json!("grid_1_r0_c1"));

    // 3. Clear rectangular pattern
    let (err, clear_res) = call_tool_json(
        &mut rw,
        "setup_pattern_parts",
        json!({ "action": "clear", "pattern_id": "grid_1" }),
    );
    assert!(!err, "clear pattern failed: {clear_res}");
    assert_eq!(clear_res["removed_instance_count"], json!(3));
    assert_eq!(clear_res["remaining_placement_count"], json!(1));

    // 4. Polar array -> update count/sweep -> clear
    let (err, polar1) = call_tool_json(
        &mut rw,
        "setup_pattern_parts",
        json!({
            "mode": "polar",
            "pattern_id": "pol_1",
            "count": 4,
            "center_xy_mm": [0.0, 0.0],
            "radius_mm": 150.0,
            "sweep_deg": 360.0,
            "rotate_instances": true
        }),
    );
    assert!(!err, "polar pattern failed: {polar1}");
    assert_eq!(polar1["total_instance_count"], json!(4));

    let (err, polar2) = call_tool_json(
        &mut rw,
        "setup_pattern_parts",
        json!({
            "mode": "polar",
            "pattern_id": "pol_1",
            "count": 3,
            "center_xy_mm": [0.0, 0.0],
            "radius_mm": 150.0,
            "sweep_deg": 180.0,
            "rotate_instances": true
        }),
    );
    assert!(!err, "polar update failed: {polar2}");
    assert_eq!(polar2["total_instance_count"], json!(3));

    // 5. List patterns (read-only)
    let (err, list_res) =
        call_tool_json(&mut rw, "setup_pattern_parts", json!({ "action": "list" }));
    assert!(!err, "list patterns failed: {list_res}");
    assert_eq!(list_res["pattern_count"], json!(1));
    assert_eq!(list_res["placement_count"], json!(3));

    // 6. Invalid pattern rejected cleanly without mutating state
    let (err, bad_res) = call_tool_json(
        &mut rw,
        "setup_pattern_parts",
        json!({
            "mode": "rect",
            "count_x": 0,
            "count_y": 2,
            "spacing_x_mm": -5.0,
            "spacing_y_mm": 50.0
        }),
    );
    assert!(err, "invalid pattern must fail, got: {bad_res}");
    let (err, after_bad) =
        call_tool_json(&mut rw, "setup_pattern_parts", json!({ "action": "list" }));
    assert!(!err);
    assert_eq!(after_bad["placement_count"], json!(3));
}

#[test]
fn mcp_setup_nest_sheet_and_shared_tabs_e2e_verifies_intact_bridges() {
    let dir = ScopedTempDir::new("mcp_nest_sheet");
    let step_path = dir.0.join("plate.step");
    let step_bytes = chip_fixtures::sample_machined_plate_step().expect("sample plate step");
    std::fs::write(&step_path, step_bytes.as_bytes()).expect("write plate.step");

    let mut rw = new_server(true, Some(dir.0.clone()));
    let (err, add_res) = call_tool_json(
        &mut rw,
        "project_models",
        json!({
            "action": "add",
            "model_id": "plate",
            "path": step_path.display().to_string(),
        }),
    );
    assert!(!err, "add plate failed: {add_res}");

    // 1. Nest 2 STEP plates onto a 300x160 mm sheet with 7mm spacing, 10mm margin, and sync_stock=true
    let (err, nest_res) = call_tool_json(
        &mut rw,
        "setup_nest_sheet",
        json!({
            "sheet_width_mm": 300.0,
            "sheet_height_mm": 160.0,
            "border_margin_mm": 10.0,
            "part_spacing_mm": 7.0,
            "tool_diameter_mm": 6.0,
            "grain_rule": "locked",
            "sync_stock": true,
            "quantities": [{ "part": "plate", "quantity": 2 }]
        }),
    );
    assert!(!err, "setup_nest_sheet failed: {nest_res}");
    assert_eq!(nest_res["placed_count"], json!(2));
    assert_eq!(nest_res["stock_synced"], json!(true));
    assert!(
        nest_res["unplaced_overflow"]
            .as_array()
            .is_some_and(Vec::is_empty)
    );
    assert!(
        !nest_res["shared_tab_pairs"].as_array().unwrap().is_empty(),
        "expected adjacent nested pair within shared tab range: {nest_res}"
    );

    // 2. Add Contour2D with shared_tabs + PartOuterSilhouettes, generate, and simulate with verify_tabs=true!
    let (err, op_res) = call_tool_json(
        &mut rw,
        "op_add",
        json!({
            "strategy": "contour_2d",
            "id": "op_outer",
            "tool": "T1",
            "top": "stock_top",
            "bottom": "stock_bottom",
            "multiple_depths": true,
            "stepdown": "5.0",
            "stock_radial": "0.0",
            "stock_axial": "0.0",
            "tabs_count": 4,
            "tabs_width": "6.0",
            "tabs_height": "2.5",
            "tabs_shape": "rectangular",
            "shared_tabs": true
        }),
    );
    assert!(!err, "op_add contour_2d failed: {op_res}");
    let (err, sel_res) = call_tool_json(
        &mut rw,
        "op_select",
        json!({ "op": "op_outer", "part_outer_silhouettes": true }),
    );
    assert!(!err, "op_select part_outer_silhouettes failed: {sel_res}");

    let (err, sim_res) = call_tool_json(
        &mut rw,
        "simulate",
        json!({ "engine": "heightmap", "resolution": "fine", "verify_tabs": true }),
    );
    assert!(!err, "simulate failed: {sim_res}");
    assert_eq!(sim_res["passed"], json!(true), "sim failed: {sim_res}");
    let setup_sim = &sim_res["setups"][0];
    assert_eq!(setup_sim["critical_error_count"], json!(0));
    assert_eq!(setup_sim["tab_verification"]["failed_tabs"], json!(0));
    assert!(
        setup_sim["tab_verification"]["intact_tabs"]
            .as_u64()
            .unwrap_or(0)
            >= 1
    );

    // 3. Reject non-positive sheet dimensions cleanly without mutating existing placements
    let (err, bad_res) = call_tool_json(
        &mut rw,
        "setup_nest_sheet",
        json!({
            "sheet_width_mm": -10.0,
            "sheet_height_mm": 160.0,
            "tool_diameter_mm": 6.0
        }),
    );
    assert!(err, "invalid sheet width must be rejected: {bad_res}");
}

#[test]
fn mcp_stl_mesh_25d_import_inspect_measure_and_op_select() {
    use chip_cad::encode_binary_stl;
    use chip_math::DVec3;
    use std::f64::consts::TAU;

    let tmp_dir =
        std::env::temp_dir().join(format!("chipcutter_p52_m4_mcp_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&tmp_dir);
    let stl_path = tmp_dir.join("prismatic_mcp.stl");

    let push_quad = |tris: &mut Vec<[DVec3; 3]>, a: DVec3, b: DVec3, c: DVec3, d: DVec3| {
        tris.push([a, b, c]);
        tris.push([a, c, d]);
    };
    let mut tris: Vec<[DVec3; 3]> = Vec::new();
    let n = 48usize;
    let q = n / 4;
    let push_ring = |tris: &mut Vec<[DVec3; 3]>,
                     x0: f64,
                     x1: f64,
                     y0: f64,
                     y1: f64,
                     z: f64,
                     cx: f64,
                     cy: f64,
                     r: f64,
                     up: bool| {
        let ring: Vec<DVec3> = (0..n)
            .map(|i| {
                let th = (i as f64) * TAU / (n as f64);
                DVec3::new(cx + r * th.cos(), cy + r * th.sin(), z)
            })
            .collect();
        let corners = [
            DVec3::new(x1, y1, z),
            DVec3::new(x0, y1, z),
            DVec3::new(x0, y0, z),
            DVec3::new(x1, y0, z),
        ];
        for qi in 0..4 {
            let corner = corners[qi];
            let next_c = corners[(qi + 1) % 4];
            let s0 = qi * q;
            for step in 0..q {
                let (a, b, c) = (corner, ring[(s0 + step + 1) % n], ring[s0 + step]);
                tris.push(if up { [a, b, c] } else { [a, c, b] });
            }
            let (a, b, c) = (corner, next_c, ring[(s0 + q) % n]);
            tris.push(if up { [a, b, c] } else { [a, c, b] });
        }
    };
    let push_cyl =
        |tris: &mut Vec<[DVec3; 3]>, cx: f64, cy: f64, r: f64, zb: f64, zt: f64, internal: bool| {
            for i in 0..n {
                let t0 = (i as f64) * TAU / (n as f64);
                let t1 = ((i + 1) % n) as f64 * TAU / (n as f64);
                let b0 = DVec3::new(cx + r * t0.cos(), cy + r * t0.sin(), zb);
                let b1 = DVec3::new(cx + r * t1.cos(), cy + r * t1.sin(), zb);
                let u0 = DVec3::new(cx + r * t0.cos(), cy + r * t0.sin(), zt);
                let u1 = DVec3::new(cx + r * t1.cos(), cy + r * t1.sin(), zt);
                if internal {
                    push_quad(tris, b0, u0, u1, b1);
                } else {
                    push_quad(tris, b0, b1, u1, u0);
                }
            }
        };
    push_ring(&mut tris, 0.0, 40.0, 0.0, 40.0, 16.0, 20.0, 20.0, 4.5, true);
    push_ring(&mut tris, 0.0, 40.0, 0.0, 40.0, 0.0, 20.0, 20.0, 4.5, false);
    push_cyl(&mut tris, 20.0, 20.0, 4.5, 0.0, 16.0, true);
    push_ring(
        &mut tris, 40.0, 80.0, 0.0, 40.0, 16.0, 60.0, 20.0, 8.0, true,
    );
    push_cyl(&mut tris, 60.0, 20.0, 8.0, 16.0, 24.0, false);
    let cap_c = DVec3::new(60.0, 20.0, 24.0);
    for i in 0..n {
        let t0 = (i as f64) * TAU / (n as f64);
        let t1 = ((i + 1) % n) as f64 * TAU / (n as f64);
        tris.push([
            cap_c,
            DVec3::new(60.0 + 8.0 * t0.cos(), 20.0 + 8.0 * t0.sin(), 24.0),
            DVec3::new(60.0 + 8.0 * t1.cos(), 20.0 + 8.0 * t1.sin(), 24.0),
        ]);
    }
    push_quad(
        &mut tris,
        DVec3::new(40.0, 0.0, 0.0),
        DVec3::new(40.0, 40.0, 0.0),
        DVec3::new(80.0, 40.0, 0.0),
        DVec3::new(80.0, 0.0, 0.0),
    );
    for (xa, xb) in [(0.0, 40.0), (40.0, 80.0)] {
        push_quad(
            &mut tris,
            DVec3::new(xa, 0.0, 0.0),
            DVec3::new(xb, 0.0, 0.0),
            DVec3::new(xb, 0.0, 16.0),
            DVec3::new(xa, 0.0, 16.0),
        );
    }
    for (xa, xb) in [(80.0, 40.0), (40.0, 0.0)] {
        push_quad(
            &mut tris,
            DVec3::new(xa, 40.0, 0.0),
            DVec3::new(xb, 40.0, 0.0),
            DVec3::new(xb, 40.0, 16.0),
            DVec3::new(xa, 40.0, 16.0),
        );
    }
    push_quad(
        &mut tris,
        DVec3::new(0.0, 40.0, 0.0),
        DVec3::new(0.0, 0.0, 0.0),
        DVec3::new(0.0, 0.0, 16.0),
        DVec3::new(0.0, 40.0, 16.0),
    );
    push_quad(
        &mut tris,
        DVec3::new(80.0, 0.0, 0.0),
        DVec3::new(80.0, 40.0, 0.0),
        DVec3::new(80.0, 40.0, 16.0),
        DVec3::new(80.0, 0.0, 16.0),
    );
    std::fs::write(&stl_path, encode_binary_stl("prismatic_mcp", &tris)).unwrap();

    let mut rw = new_server(true, Some(tmp_dir.clone()));
    let (err, imp) = call_tool_json(
        &mut rw,
        "cad_import_mesh",
        json!({ "path": stl_path.to_str().unwrap(), "unit_override": "mm" }),
    );
    assert!(!err, "cad_import_mesh failed: {imp}");
    let summary = &imp["imported"];
    assert!(summary["planar_face_count"].as_u64().unwrap() >= 6);
    assert!(summary["horizontal_planar_face_count"].as_u64().unwrap() >= 3);
    assert_eq!(summary["internal_hole_face_count"].as_u64().unwrap(), 1);
    assert_eq!(summary["external_cylinder_face_count"].as_u64().unwrap(), 1);
    assert_eq!(summary["logical_hole_count"].as_u64().unwrap(), 1);
    assert!(summary["arc_edge_count"].as_u64().unwrap() >= 2);
    let hole_d = summary["internal_holes"][0]["diameter_mm"]
        .as_f64()
        .unwrap();
    assert!((hole_d - 9.0).abs() < 0.05, "hole_d={hole_d}");
    let boss_d = summary["external_cylinders"][0]["diameter_mm"]
        .as_f64()
        .unwrap();
    assert!((boss_d - 16.0).abs() < 0.05, "boss_d={boss_d}");

    let (err, insp) = call_tool_json(&mut rw, "cad_inspect", json!({}));
    assert!(!err, "cad_inspect failed: {insp}");
    assert_eq!(insp["logical_hole_count"], json!(1));
    assert_eq!(insp["external_cylinder_face_count"], json!(1));

    let (err, meas) = call_tool_json(&mut rw, "measure", json!({ "mode": "entities" }));
    assert!(!err, "measure(entities) failed: {meas}");
    assert!(meas["face_count"].as_u64().unwrap() >= 8);
    assert!(meas["arc_edge_count"].as_u64().unwrap() >= 2);
    let hole_fid = meas["logical_holes"][0]["representative_face_id"]
        .as_u64()
        .unwrap();
    let top_fid = meas["faces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["kind"] == "plane" && f["normal_wcs"][2].as_f64().unwrap_or(0.0) > 0.99)
        .unwrap()["face_id"]
        .as_u64()
        .unwrap();

    let (err, add_drill) = call_tool_json(
        &mut rw,
        "op_add",
        json!({ "id": "op_drill_stl", "name": "Drill STL Hole", "strategy": "drill" }),
    );
    assert!(!err, "op_add drill failed: {add_drill}");
    let (err, sel_drill) = call_tool_json(
        &mut rw,
        "op_select",
        json!({ "op": "op_drill_stl", "holes": [hole_fid] }),
    );
    assert!(!err, "op_select hole failed: {sel_drill}");
    assert_eq!(sel_drill["selection_count"], json!(1));

    let (err, add_face) = call_tool_json(
        &mut rw,
        "op_add",
        json!({ "id": "op_face_stl", "name": "Face STL Top", "strategy": "facing" }),
    );
    assert!(!err, "op_add facing failed: {add_face}");
    let (err, sel_face) = call_tool_json(
        &mut rw,
        "op_select",
        json!({ "op": "op_face_stl", "faces": [top_fid] }),
    );
    assert!(!err, "op_select face failed: {sel_face}");
    assert_eq!(sel_face["selection_count"], json!(1));

    let _ = std::fs::remove_dir_all(&tmp_dir);
}
