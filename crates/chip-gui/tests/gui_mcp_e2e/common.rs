use std::{
    io::{Read as _, Write as _},
    net::{SocketAddr, TcpStream},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use chip_gui::app::ChipCutterApp;
use chip_mcp::HttpServerConfig;
use serde_json::{Value, json};

pub const PNG_SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

pub struct ScopedTempDir(pub PathBuf);

impl ScopedTempDir {
    pub fn new(tag: &str) -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let id = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "chip_gui_mcp_e2e_{tag}_{}_{}",
            std::process::id(),
            id
        ));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }
}

impl Drop for ScopedTempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn send_http(
    addr: SocketAddr,
    method: &str,
    path: &str,
    host_header: &str,
    extra_headers: &[(&str, &str)],
    body: &str,
) -> (u16, String, String) {
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(5))
        .expect("connect to embedded GUI MCP HTTP server");
    stream
        .set_read_timeout(Some(Duration::from_secs(150)))
        .unwrap();
    stream
        .set_write_timeout(Some(Duration::from_secs(5)))
        .unwrap();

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

    stream.write_all(req.as_bytes()).unwrap();
    stream.flush().unwrap();

    let mut raw = String::new();
    stream.read_to_string(&mut raw).unwrap();
    let (head, resp_body) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
    let status = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    (status, head.to_string(), resp_body.to_string())
}

pub fn extract_session_id_header(head: &str) -> Option<String> {
    head.lines().find_map(|line| {
        let (k, v) = line.split_once(':')?;
        k.trim()
            .eq_ignore_ascii_case("mcp-session-id")
            .then(|| v.trim().to_string())
    })
}

/// Runs an HTTP client closure on a worker thread while pumping `app.step_mcp_headless(&ctx)`
/// on the main thread (mirroring the real `eframe::App::ui()` event loop).
pub fn run_with_ui_pump<T: Send + 'static>(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    client_fn: impl FnOnce() -> T + Send + 'static,
) -> T {
    let done = Arc::new(AtomicBool::new(false));
    let done_worker = Arc::clone(&done);
    let handle = std::thread::spawn(move || {
        let out = client_fn();
        done_worker.store(true, Ordering::Release);
        out
    });

    let deadline = Instant::now() + Duration::from_secs(165);
    while !done.load(Ordering::Acquire) {
        assert!(
            Instant::now() < deadline,
            "timed out pumping headless GUI thread for embedded MCP request"
        );
        app.step_mcp_headless(ctx);
        std::thread::sleep(Duration::from_millis(2));
    }
    app.step_mcp_headless(ctx);
    handle.join().expect("MCP client thread panicked")
}

pub fn post_mcp_json(
    addr: SocketAddr,
    host_header: &str,
    auth_token: Option<&str>,
    payload: &Value,
) -> (u16, Value) {
    let body = payload.to_string();
    let mut headers: Vec<(&str, String)> = vec![("Content-Type", "application/json".to_string())];
    if let Some(tok) = auth_token {
        headers.push(("Authorization", format!("Bearer {tok}")));
    }
    let refs: Vec<(&str, &str)> = headers.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let (status, _, resp_body) = send_http(addr, "POST", "/mcp", host_header, &refs, &body);
    let parsed = serde_json::from_str::<Value>(&resp_body)
        .unwrap_or_else(|_| Value::String(resp_body.clone()));
    (status, parsed)
}

/// Shared headless GUI + embedded MCP HTTP test harness.
pub struct McpHarness {
    pub ctx: egui::Context,
    pub app: ChipCutterApp,
    pub addr: SocketAddr,
    pub host: String,
    pub auth_token: Option<String>,
    next_id: i64,
}

impl McpHarness {
    pub fn loopback(pure2d: bool, auth_token: Option<String>) -> Self {
        let ctx = egui::Context::default();
        let mut app = if pure2d {
            pure2d_headless_app(&ctx)
        } else {
            ChipCutterApp::new_headless(&ctx)
        };
        let cfg = HttpServerConfig {
            host: "127.0.0.1".to_string(),
            port: 0,
            auth_token: auth_token.clone(),
            ..HttpServerConfig::default()
        };
        let addr = app
            .start_embedded_mcp_server(&ctx, cfg)
            .expect("start loopback GUI MCP server");
        let host = format!("127.0.0.1:{}", addr.port());
        Self {
            ctx,
            app,
            addr,
            host,
            auth_token,
            next_id: 1,
        }
    }

    pub fn call(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        let req = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        let (addr, host, tok) = (self.addr, self.host.clone(), self.auth_token.clone());
        let (status, body) = run_with_ui_pump(&mut self.app, &self.ctx, move || {
            post_mcp_json(addr, &host, tok.as_deref(), &req)
        });
        assert_eq!(status, 200, "method {method} HTTP {status}: {body}");
        assert!(body["error"].is_null(), "method {method} RPC error: {body}");
        body["result"].clone()
    }

    pub fn tool(&mut self, name: &str, arguments: Value) -> Value {
        let res = self.call(
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
        );
        assert_ne!(
            res["isError"],
            Value::Bool(true),
            "tool {name} failed: {res}"
        );
        res
    }

    pub fn tool_json(&mut self, name: &str, arguments: Value) -> Value {
        let res = self.tool(name, arguments);
        serde_json::from_str(res["content"][0]["text"].as_str().unwrap()).unwrap()
    }

    pub fn resource_json(&mut self, uri: &str) -> Value {
        let res = self.call("resources/read", json!({ "uri": uri }));
        serde_json::from_str(res["contents"][0]["text"].as_str().unwrap()).unwrap()
    }

    pub fn stop(&mut self) {
        self.app.stop_embedded_mcp_server();
    }
}

pub fn pure2d_headless_app(ctx: &egui::Context) -> ChipCutterApp {
    let mut app = ChipCutterApp::new_headless(ctx);
    let tools = chip_tools::default_starter_tool_library().tools;
    let demo_proj = chip_demos::build_pure2d_router_panel_demo_project(None, &tools);
    app.install_headless_scene(
        demo_proj,
        Arc::new(chip_cad::CadDocument::empty()),
        0,
        chip_project::ToolpathCache::new(128),
        0,
    );
    app
}

pub fn assert_png_capture_response(cap_res: &Value, width: u32, height: u32) -> image::RgbaImage {
    let blocks = cap_res["content"].as_array().unwrap();
    assert_eq!(blocks[0]["type"], "image");
    assert_eq!(blocks[0]["mimeType"], "image/png");
    let png_bytes =
        chip_mcp::base64::decode(blocks[0]["data"].as_str().unwrap()).expect("valid base64 PNG");
    assert!(
        png_bytes.starts_with(PNG_SIGNATURE),
        "decoded viewport capture must begin with PNG signature"
    );
    let img = image::load_from_memory_with_format(&png_bytes, image::ImageFormat::Png)
        .expect("decode PNG image");
    assert_eq!(img.width(), width);
    assert_eq!(img.height(), height);
    img.to_rgba8()
}
