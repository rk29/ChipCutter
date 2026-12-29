#![allow(dead_code)]

use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use chip_mcp::{HeadlessMcpBackend, HeadlessMcpConfig, McpDispatchOutcome, McpServer};
use serde_json::{Value, json};

static TEMP_DIR_SEQ: AtomicU64 = AtomicU64::new(0);

pub struct TempDirGuard(pub PathBuf);

impl TempDirGuard {
    pub fn new(tag: &str) -> Self {
        let id = TEMP_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("chip_mcp_suite_{tag}_{}_{id}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn new_headless_server(
    config_dir: Option<PathBuf>,
    initial_project: Option<PathBuf>,
) -> McpServer<HeadlessMcpBackend> {
    let backend = HeadlessMcpBackend::new(HeadlessMcpConfig {
        initial_project,
        config_dir,
    })
    .expect("create HeadlessMcpBackend");
    McpServer::new(backend)
}

pub fn new_server(cfg_dir: Option<PathBuf>) -> McpServer<HeadlessMcpBackend> {
    new_headless_server(cfg_dir, None)
}

pub fn init_server(backend: HeadlessMcpBackend) -> McpServer<HeadlessMcpBackend> {
    let mut srv = McpServer::new(backend);
    let _ = rpc_ok(
        &mut srv,
        json!({
            "jsonrpc": "2.0",
            "id": 0,
            "method": "initialize",
            "params": { "protocolVersion": "2025-11-25" }
        }),
    );
    srv
}

pub fn new_rw_server(cfg_dir: PathBuf) -> McpServer<HeadlessMcpBackend> {
    let backend = HeadlessMcpBackend::new(HeadlessMcpConfig {
        initial_project: None,
        config_dir: Some(cfg_dir),
    })
    .expect("create rw headless mcp backend");
    init_server(backend)
}

pub fn rpc_ok(server: &mut McpServer<HeadlessMcpBackend>, req: Value) -> Value {
    let raw = serde_json::to_string(&req).unwrap();
    match server.handle_raw_message(&raw) {
        McpDispatchOutcome::Response(resp) => {
            assert!(
                resp.error.is_none(),
                "expected JSON-RPC ok, got error: {:?} for req: {req}",
                resp.error
            );
            resp.result.expect("missing result")
        }
        McpDispatchOutcome::NotificationAccepted => {
            panic!("expected response, got notification for req: {req}")
        }
    }
}

pub fn call_tool(
    server: &mut McpServer<HeadlessMcpBackend>,
    name: &str,
    args: Value,
) -> (bool, Value) {
    let res = rpc_ok(
        server,
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": { "name": name, "arguments": args }
        }),
    );
    let is_err = res.get("isError").and_then(Value::as_bool).unwrap_or(false);
    let text = res["content"][0]["text"].as_str().unwrap_or("");
    let parsed =
        serde_json::from_str::<Value>(text).unwrap_or_else(|_| Value::String(text.to_string()));
    (is_err, parsed)
}

pub fn call_tool_ok(server: &mut McpServer<HeadlessMcpBackend>, name: &str, args: Value) -> Value {
    let (is_err, parsed) = call_tool(server, name, args);
    assert!(!is_err, "MCP tool '{name}' unexpectedly failed: {parsed}");
    parsed
}

pub fn send_raw_http(addr: SocketAddr, raw_request: &[u8]) -> (u16, String, String) {
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(5)).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .expect("set_read_timeout");
    stream
        .set_write_timeout(Some(Duration::from_secs(5)))
        .expect("set_write_timeout");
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

pub fn send_http(
    addr: SocketAddr,
    method: &str,
    path: &str,
    host_header: &str,
    extra_headers: &[(&str, &str)],
    body: &str,
) -> (u16, String, String) {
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
    send_raw_http(addr, req.as_bytes())
}

pub fn http_rpc(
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

pub fn http_call_tool(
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

pub fn http_call_tool_ok(
    addr: SocketAddr,
    host_header: &str,
    token: Option<&str>,
    id: i64,
    name: &str,
    arguments: Value,
) -> Value {
    let (is_err, parsed) = http_call_tool(addr, host_header, token, id, name, arguments);
    assert!(
        !is_err,
        "HTTP MCP tool '{name}' unexpectedly failed: {parsed}"
    );
    parsed
}
