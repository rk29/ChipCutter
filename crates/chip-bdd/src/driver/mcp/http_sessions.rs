//! Real loopback Streamable HTTP session lifecycle, chunked transfer framing, security
//! rejection, and structured read-only executor negative error implementations on [`McpDriver`]
//! for `behavior/automation/mcp_http_sessions_and_errors.feature` (`p45-m5`).

use std::{
    collections::BTreeMap,
    fmt,
    io::{Read as _, Write as _},
    net::{SocketAddr, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use chip_mcp::{
    HeadlessMcpBackend, HeadlessMcpConfig, HttpServerConfig, HttpServerHandle, McpServer,
    catalog::resources::URI_PROJECT_MANIFEST, security::generate_bearer_token,
    start_http_server_with_hooks,
};
use chip_project::ProjectDocument;
use serde_json::{Value, json};

use crate::{
    driver::{
        McpExecutorErrorRecord, McpHttpChunkedPingCapture, McpHttpIdleExpiryCapture,
        McpHttpMultiSessionCapture, McpHttpRejectRecord, McpTrackedClientSummary, mcp::McpDriver,
    },
    registry::StepError,
    steps::params::{McpExecutorErrorCase, McpHttpRejectCase},
};

/// Live loopback HTTP MCP server owned by [`McpDriver`] for multi-step HTTP session scenarios.
pub(super) struct LiveLoopbackMcpHttp {
    handle: HttpServerHandle,
    addr: SocketAddr,
    host_header: String,
    auth_token: String,
    change_count: Arc<AtomicUsize>,
    original_manifest: String,
    next_id: i64,
}

impl fmt::Debug for LiveLoopbackMcpHttp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LiveLoopbackMcpHttp")
            .field("addr", &self.addr)
            .finish_non_exhaustive()
    }
}

impl LiveLoopbackMcpHttp {
    fn next_id(&mut self) -> i64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn auth_header_value(&self) -> String {
        format!("Bearer {}", self.auth_token)
    }

    fn read_manifest_over_http(&mut self) -> Result<String, StepError> {
        let id = self.next_id();
        let body = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "resources/read",
            "params": { "uri": URI_PROJECT_MANIFEST }
        })
        .to_string();
        let auth = self.auth_header_value();
        let (status, _hdrs, resp_body) = send_http_raw_parsed(
            self.addr,
            "POST",
            "/mcp",
            &self.host_header,
            &[
                ("Content-Type", "application/json"),
                ("Authorization", auth.as_str()),
            ],
            &body,
        )?;
        if status != 200 {
            return Err(StepError::Execution(format!(
                "HTTP read manifest failed with status {status}: {resp_body}"
            )));
        }
        let v: Value = serde_json::from_str(&resp_body)
            .map_err(|e| StepError::Execution(format!("parse HTTP manifest JSON: {e}")))?;
        v["result"]["contents"][0]["text"]
            .as_str()
            .map(ToOwned::to_owned)
            .ok_or_else(|| {
                StepError::Execution(format!("HTTP manifest missing contents[0].text: {v}"))
            })
    }
}

/// Sends a raw HTTP/1.1 request and returns `(status_code, lowercased_headers, body)`.
fn send_http_raw_parsed(
    addr: SocketAddr,
    method: &str,
    path: &str,
    host_header: &str,
    extra_headers: &[(&str, &str)],
    body: &str,
) -> Result<(u16, BTreeMap<String, String>, String), StepError> {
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
    send_raw_wire_bytes(addr, req.as_bytes())
}

/// Sends a `Transfer-Encoding: chunked` HTTP/1.1 `POST /mcp` request split across multiple chunks.
fn send_http_chunked_parsed(
    addr: SocketAddr,
    host_header: &str,
    extra_headers: &[(&str, &str)],
    body_bytes: &[u8],
    chunk_size: usize,
) -> Result<(u16, BTreeMap<String, String>, String), StepError> {
    let mut wire = Vec::new();
    let head = format!(
        "POST /mcp HTTP/1.1\r\nHost: {host_header}\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n"
    );
    wire.extend_from_slice(head.as_bytes());
    for (k, v) in extra_headers {
        wire.extend_from_slice(format!("{k}: {v}\r\n").as_bytes());
    }
    wire.extend_from_slice(b"\r\n");
    let step = chunk_size.max(1);
    for chunk in body_bytes.chunks(step) {
        wire.extend_from_slice(format!("{:x}\r\n", chunk.len()).as_bytes());
        wire.extend_from_slice(chunk);
        wire.extend_from_slice(b"\r\n");
    }
    wire.extend_from_slice(b"0\r\n\r\n");
    send_raw_wire_bytes(addr, &wire)
}

fn send_raw_wire_bytes(
    addr: SocketAddr,
    wire: &[u8],
) -> Result<(u16, BTreeMap<String, String>, String), StepError> {
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(5))
        .map_err(|e| StepError::Execution(format!("connect loopback MCP HTTP {addr}: {e}")))?;
    stream
        .set_read_timeout(Some(Duration::from_secs(15)))
        .map_err(|e| StepError::Execution(format!("set_read_timeout: {e}")))?;
    stream
        .set_write_timeout(Some(Duration::from_secs(5)))
        .map_err(|e| StepError::Execution(format!("set_write_timeout: {e}")))?;
    stream
        .write_all(wire)
        .map_err(|e| StepError::Execution(format!("write HTTP wire bytes: {e}")))?;
    stream
        .flush()
        .map_err(|e| StepError::Execution(format!("flush HTTP stream: {e}")))?;

    let mut buf = Vec::new();
    let _ = stream.read_to_end(&mut buf);
    let raw = String::from_utf8_lossy(&buf).into_owned();
    let (head, resp_body) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
    let mut lines = head.lines();
    let status = lines
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or_else(|| StepError::Execution(format!("malformed HTTP status line: {head}")))?;
    let mut hdrs = BTreeMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            hdrs.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }
    Ok((status, hdrs, resp_body.to_string()))
}

impl McpDriver {
    pub(super) fn mcp_http_start_server_impl(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        idle_ttl_ms: u64,
    ) -> Result<(), StepError> {
        let (dir, proj_path, cfg_dir) =
            self.write_project_and_optional_model("bdd_mcp_http_srv", project, model_bytes)?;
        let _ = dir;

        let backend = HeadlessMcpBackend::new(HeadlessMcpConfig {
            initial_project: Some(proj_path),
            config_dir: Some(cfg_dir),
            allow_write: true,
        })
        .map_err(|e| StepError::Execution(format!("init HTTP HeadlessMcpBackend: {e}")))?;

        let auth_token = generate_bearer_token();
        let change_count = Arc::new(AtomicUsize::new(0));
        let cb_counter = Arc::clone(&change_count);
        let cfg = HttpServerConfig {
            host: "127.0.0.1".to_string(),
            port: 0,
            auth_token: Some(auth_token.clone()),
            session_idle_ttl: Duration::from_millis(idle_ttl_ms.max(50)),
            ..HttpServerConfig::default()
        };
        let handle = start_http_server_with_hooks(
            McpServer::new(backend),
            cfg,
            Some(Arc::new(move || {
                cb_counter.fetch_add(1, Ordering::Relaxed);
            })),
        )
        .map_err(|e| StepError::Execution(format!("start loopback HTTP MCP server: {e}")))?;

        let addr = handle.bound_addr();
        let host_header = format!("127.0.0.1:{}", addr.port());
        let mut live = LiveLoopbackMcpHttp {
            handle,
            addr,
            host_header,
            auth_token,
            change_count,
            original_manifest: String::new(),
            next_id: 1,
        };
        // Capture initial manifest via read_resource over a fresh non-session stateless call,
        // then clear any synthetic stateless session so session-tracking scenarios start at 0!
        live.original_manifest = live.read_manifest_over_http()?;
        let snap = live.handle.session_snapshot();
        let auth = live.auth_header_value();
        for s in &snap.sessions {
            let _ = send_http_raw_parsed(
                live.addr,
                "DELETE",
                "/mcp",
                &live.host_header,
                &[
                    ("Authorization", auth.as_str()),
                    ("Mcp-Session-Id", s.session_id.as_str()),
                ],
                "",
            )?;
        }
        live.change_count.store(0, Ordering::Relaxed);
        self.active_http = Some(live);
        Ok(())
    }

    pub(super) fn mcp_http_connect_clients_impl(
        &mut self,
        identities: &[(&str, Option<&str>, Option<&str>)],
    ) -> Result<McpHttpMultiSessionCapture, StepError> {
        let srv = self.active_http.as_mut().ok_or_else(|| {
            StepError::MissingState("active loopback HTTP MCP server".to_string())
        })?;
        let auth = srv.auth_header_value();
        let mut connected_session_ids = Vec::new();
        let mut expected_client_names = Vec::new();

        for &(client_name, client_version, user_agent) in identities {
            let id = srv.next_id();
            let mut client_info = serde_json::Map::new();
            if !client_name.is_empty() {
                client_info.insert("name".to_string(), json!(client_name));
            }
            if let Some(ver) = client_version {
                client_info.insert("version".to_string(), json!(ver));
            }
            let init_body = json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": "initialize",
                "params": {
                    "protocolVersion": chip_mcp::MCP_PROTOCOL_VERSION,
                    "capabilities": {},
                    "clientInfo": Value::Object(client_info),
                }
            })
            .to_string();

            let mut hdrs: Vec<(&str, &str)> = vec![
                ("Content-Type", "application/json"),
                ("Authorization", auth.as_str()),
            ];
            if let Some(ua) = user_agent {
                hdrs.push(("User-Agent", ua));
            }
            let (st, resp_hdrs, resp_body) = send_http_raw_parsed(
                srv.addr,
                "POST",
                "/mcp",
                &srv.host_header,
                &hdrs,
                &init_body,
            )?;
            if st != 200 {
                return Err(StepError::Execution(format!(
                    "HTTP initialize failed (status {st}): {resp_body}"
                )));
            }
            let sid = resp_hdrs.get("mcp-session-id").cloned().ok_or_else(|| {
                StepError::Assertion("initialize response missing Mcp-Session-Id".to_string())
            })?;

            // Send a real tools/call on this session to exercise active touch + InFlightToolGuard.
            let call_id = srv.next_id();
            let call_body = json!({
                "jsonrpc": "2.0",
                "id": call_id,
                "method": "tools/call",
                "params": { "name": "project_info", "arguments": {} }
            })
            .to_string();
            let (call_st, _, call_resp) = send_http_raw_parsed(
                srv.addr,
                "POST",
                "/mcp",
                &srv.host_header,
                &[
                    ("Content-Type", "application/json"),
                    ("Authorization", auth.as_str()),
                    ("Mcp-Session-Id", sid.as_str()),
                ],
                &call_body,
            )?;
            if call_st != 200 {
                return Err(StepError::Execution(format!(
                    "HTTP project_info failed (status {call_st}): {call_resp}"
                )));
            }

            connected_session_ids.push(sid);
            if !client_name.is_empty() {
                expected_client_names.push(client_name.to_string());
            } else if let Some(ua) = user_agent
                && let Some(prod) = ua.split('/').next()
            {
                expected_client_names.push(prod.trim().to_string());
            }
        }

        let snap = srv.handle.session_snapshot();
        let tracked_while_connected: Vec<McpTrackedClientSummary> = snap
            .sessions
            .iter()
            .map(|s| {
                // Exercise connected_duration, idle_duration, and display_name_with_version.
                let _ = (s.connected_duration(), s.idle_duration());
                McpTrackedClientSummary {
                    session_id: s.session_id.clone(),
                    client_name: s.client_name.clone(),
                    client_version: s.client_version.clone(),
                    display_name: s.display_name_with_version(),
                    request_count: s.request_count,
                    tool_call_count: s.tool_call_count,
                }
            })
            .collect();

        Ok(McpHttpMultiSessionCapture {
            connected_session_ids,
            expected_client_names,
            active_count_while_connected: snap.active_count,
            tracked_while_connected,
            disconnected_session_id: String::new(),
            delete_http_status: 0,
            active_count_after_delete: snap.active_count,
            remaining_session_ids: snap.sessions.iter().map(|s| s.session_id.clone()).collect(),
            session_change_callbacks: srv.change_count.load(Ordering::Relaxed),
        })
    }

    pub(super) fn mcp_http_disconnect_session_impl(
        &mut self,
        session_id: &str,
        capture: &mut McpHttpMultiSessionCapture,
    ) -> Result<(), StepError> {
        let srv = self.active_http.as_mut().ok_or_else(|| {
            StepError::MissingState("active loopback HTTP MCP server".to_string())
        })?;
        let auth = srv.auth_header_value();
        let (st, _hdrs, _body) = send_http_raw_parsed(
            srv.addr,
            "DELETE",
            "/mcp",
            &srv.host_header,
            &[
                ("Authorization", auth.as_str()),
                ("Mcp-Session-Id", session_id),
            ],
            "",
        )?;
        let snap = srv.handle.session_snapshot();
        capture.disconnected_session_id = session_id.to_string();
        capture.delete_http_status = st;
        capture.active_count_after_delete = snap.active_count;
        capture.remaining_session_ids =
            snap.sessions.iter().map(|s| s.session_id.clone()).collect();
        capture.session_change_callbacks = srv.change_count.load(Ordering::Relaxed);
        Ok(())
    }

    pub(super) fn mcp_http_expire_idle_session_impl(
        &mut self,
        session_id: &str,
        original_client_name: &str,
        original_client_version: Option<&str>,
        wait_ms: u64,
    ) -> Result<McpHttpIdleExpiryCapture, StepError> {
        let srv = self.active_http.as_mut().ok_or_else(|| {
            StepError::MissingState("active loopback HTTP MCP server".to_string())
        })?;
        let active_count_before_expiry = srv.handle.session_snapshot().active_count;
        let changes_before = srv.change_count.load(Ordering::Relaxed);

        std::thread::sleep(Duration::from_millis(wait_ms));
        let snap_after_expiry = srv.handle.session_snapshot();
        let active_count_after_expiry = snap_after_expiry.active_count;
        let expiry_callback_fired = srv.change_count.load(Ordering::Relaxed) > changes_before;

        Ok(McpHttpIdleExpiryCapture {
            session_id: session_id.to_string(),
            original_client_name: original_client_name.to_string(),
            original_client_version: original_client_version.map(ToOwned::to_owned),
            active_count_before_expiry,
            active_count_after_expiry,
            expiry_callback_fired,
            ..McpHttpIdleExpiryCapture::default()
        })
    }

    pub(super) fn mcp_http_followup_expired_session_impl(
        &mut self,
        session_id: &str,
        capture: &mut McpHttpIdleExpiryCapture,
    ) -> Result<(), StepError> {
        let srv = self.active_http.as_mut().ok_or_else(|| {
            StepError::MissingState("active loopback HTTP MCP server".to_string())
        })?;
        let id = srv.next_id();
        let body = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "tools/call",
            "params": { "name": "project_info", "arguments": {} }
        })
        .to_string();
        let auth = srv.auth_header_value();
        let (st, hdrs, _resp) = send_http_raw_parsed(
            srv.addr,
            "POST",
            "/mcp",
            &srv.host_header,
            &[
                ("Content-Type", "application/json"),
                ("Authorization", auth.as_str()),
                ("Mcp-Session-Id", session_id),
            ],
            &body,
        )?;
        let returned_sid = hdrs.get("mcp-session-id").cloned().unwrap_or_default();
        let snap_after_followup = srv.handle.session_snapshot();
        let revived = snap_after_followup
            .sessions
            .iter()
            .find(|s| s.session_id == session_id);

        capture.followup_http_status = st;
        capture.followup_returned_session_id = returned_sid;
        capture.active_count_after_followup = snap_after_followup.active_count;
        capture.revived_client_name = revived.map(|s| s.client_name.clone()).unwrap_or_default();
        capture.revived_client_version = revived.and_then(|s| s.client_version.clone());
        Ok(())
    }

    pub(super) fn mcp_http_expire_and_followup_impl(
        &mut self,
        session_id: &str,
        original_client_name: &str,
        original_client_version: Option<&str>,
        wait_ms: u64,
    ) -> Result<McpHttpIdleExpiryCapture, StepError> {
        let mut cap = self.mcp_http_expire_idle_session_impl(
            session_id,
            original_client_name,
            original_client_version,
            wait_ms,
        )?;
        self.mcp_http_followup_expired_session_impl(session_id, &mut cap)?;
        Ok(cap)
    }

    pub(super) fn mcp_http_send_chunked_message_impl(
        &mut self,
        expected_project_name: &str,
        capture: &mut McpHttpChunkedPingCapture,
    ) -> Result<(), StepError> {
        let srv = self.active_http.as_mut().ok_or_else(|| {
            StepError::MissingState("active loopback HTTP MCP server".to_string())
        })?;
        let id = srv.next_id();
        let body = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "tools/call",
            "params": { "name": "project_info", "arguments": {} }
        })
        .to_string();
        let auth = srv.auth_header_value();
        let (st, _hdrs, resp_body) = send_http_chunked_parsed(
            srv.addr,
            &srv.host_header,
            &[
                ("Content-Type", "application/json"),
                ("Authorization", auth.as_str()),
            ],
            body.as_bytes(),
            17,
        )?;
        let parsed: Value = serde_json::from_str(&resp_body).unwrap_or(Value::Null);
        let has_result = parsed["error"].is_null() && !parsed["result"].is_null();
        let text = parsed["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or("");
        let info: Value = serde_json::from_str(text).unwrap_or(Value::Null);
        let name_matched = info["project_name"].as_str() == Some(expected_project_name);

        capture.chunked_http_status = st;
        capture.chunked_response_has_result = has_result;
        capture.chunked_project_name_matched = name_matched;
        Ok(())
    }

    pub(super) fn mcp_http_send_health_ping_and_initialized_impl(
        &mut self,
        capture: &mut McpHttpChunkedPingCapture,
    ) -> Result<(), StepError> {
        let srv = self.active_http.as_mut().ok_or_else(|| {
            StepError::MissingState("active loopback HTTP MCP server".to_string())
        })?;
        let auth = srv.auth_header_value();

        // 1. GET /health
        let (health_st, _hdrs, health_body) =
            send_http_raw_parsed(srv.addr, "GET", "/health", &srv.host_header, &[], "")?;
        let health_json: Value = serde_json::from_str(&health_body).unwrap_or(Value::Null);
        capture.health_http_status = health_st;
        capture.health_status_ok = health_json["status"].as_str() == Some("ok");

        // 2. Stateless JSON-RPC `ping`
        let ping_id = srv.next_id();
        let ping_body = json!({ "jsonrpc": "2.0", "id": ping_id, "method": "ping" }).to_string();
        let (ping_st, _hdrs, ping_resp) = send_http_raw_parsed(
            srv.addr,
            "POST",
            "/mcp",
            &srv.host_header,
            &[
                ("Content-Type", "application/json"),
                ("Authorization", auth.as_str()),
            ],
            &ping_body,
        )?;
        let ping_json: Value = serde_json::from_str(&ping_resp).unwrap_or(Value::Null);
        capture.ping_http_status = ping_st;
        capture.ping_has_result = ping_json["error"].is_null() && !ping_json["result"].is_null();
        capture.stateless_ping_count = srv.handle.session_snapshot().stateless_request_count;

        // 3. `initialize` + `notifications/initialized` (`202 Accepted`)
        let init_id = srv.next_id();
        let init_body = json!({
            "jsonrpc": "2.0",
            "id": init_id,
            "method": "initialize",
            "params": {
                "protocolVersion": chip_mcp::MCP_PROTOCOL_VERSION,
                "capabilities": {},
                "clientInfo": { "name": "Chunked-Client", "version": "1.0" }
            }
        })
        .to_string();
        let (init_st, init_hdrs, _init_resp) = send_http_raw_parsed(
            srv.addr,
            "POST",
            "/mcp",
            &srv.host_header,
            &[
                ("Content-Type", "application/json"),
                ("Authorization", auth.as_str()),
            ],
            &init_body,
        )?;
        let minted_sid = init_hdrs.get("mcp-session-id").cloned().unwrap_or_default();

        let notif_body = json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        })
        .to_string();
        let (notif_st, _hdrs, _notif_resp) = send_http_raw_parsed(
            srv.addr,
            "POST",
            "/mcp",
            &srv.host_header,
            &[
                ("Content-Type", "application/json"),
                ("Authorization", auth.as_str()),
                ("Mcp-Session-Id", minted_sid.as_str()),
            ],
            &notif_body,
        )?;

        capture.init_http_status = init_st;
        capture.init_minted_session_id = minted_sid;
        capture.initialized_notif_http_status = notif_st;
        Ok(())
    }

    pub(super) fn mcp_http_send_reject_probe_impl(
        &mut self,
        case: McpHttpRejectCase,
    ) -> Result<McpHttpRejectRecord, StepError> {
        let srv = self.active_http.as_mut().ok_or_else(|| {
            StepError::MissingState("active loopback HTTP MCP server".to_string())
        })?;
        let auth = srv.auth_header_value();

        let (status, resp_body) = match case {
            McpHttpRejectCase::MalformedPayload => {
                let (st, _, body) = send_http_raw_parsed(
                    srv.addr,
                    "POST",
                    "/mcp",
                    &srv.host_header,
                    &[
                        ("Content-Type", "application/json"),
                        ("Authorization", auth.as_str()),
                    ],
                    "{not-valid-json",
                )?;
                (st, body)
            }
            McpHttpRejectCase::UnknownMethod => {
                let id = srv.next_id();
                let req = json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "method": "nonexistent/method",
                    "params": {}
                })
                .to_string();
                let (st, _, body) = send_http_raw_parsed(
                    srv.addr,
                    "POST",
                    "/mcp",
                    &srv.host_header,
                    &[
                        ("Content-Type", "application/json"),
                        ("Authorization", auth.as_str()),
                    ],
                    &req,
                )?;
                (st, body)
            }
            McpHttpRejectCase::InvalidSessionToken => {
                let id = srv.next_id();
                let req = json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "method": "tools/call",
                    "params": { "name": "project_info", "arguments": {} }
                })
                .to_string();
                let (st, _, body) = send_http_raw_parsed(
                    srv.addr,
                    "POST",
                    "/mcp",
                    &srv.host_header,
                    &[
                        ("Content-Type", "application/json"),
                        ("Authorization", "Bearer invalid-session-token-999"),
                    ],
                    &req,
                )?;
                (st, body)
            }
            McpHttpRejectCase::DisallowedBrowserOrigin => {
                let id = srv.next_id();
                let req = json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "method": "ping"
                })
                .to_string();
                let (st, _, body) = send_http_raw_parsed(
                    srv.addr,
                    "POST",
                    "/mcp",
                    &srv.host_header,
                    &[
                        ("Content-Type", "application/json"),
                        ("Authorization", auth.as_str()),
                        ("Origin", "https://evil-attacker.example"),
                    ],
                    &req,
                )?;
                (st, body)
            }
            McpHttpRejectCase::NonLocalHostHeader => {
                let id = srv.next_id();
                let req = json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "method": "ping"
                })
                .to_string();
                let bad_host = format!("evil-dns-rebind.example:{}", srv.addr.port());
                let (st, _, body) = send_http_raw_parsed(
                    srv.addr,
                    "POST",
                    "/mcp",
                    &bad_host,
                    &[
                        ("Content-Type", "application/json"),
                        ("Authorization", auth.as_str()),
                    ],
                    &req,
                )?;
                (st, body)
            }
        };

        let parsed: Value = serde_json::from_str(&resp_body).unwrap_or(Value::Null);
        let jsonrpc_error_code = parsed["error"]["code"].as_i64();
        let error_message = parsed["error"]["message"]
            .as_str()
            .or_else(|| parsed["error"].as_str())
            .unwrap_or(resp_body.as_str())
            .to_string();

        Ok(McpHttpRejectRecord {
            http_status: status,
            jsonrpc_error_code,
            error_message,
        })
    }

    pub(super) fn mcp_http_manifest_unchanged_impl(&mut self) -> Result<bool, StepError> {
        let srv = self.active_http.as_mut().ok_or_else(|| {
            StepError::MissingState("active loopback HTTP MCP server".to_string())
        })?;
        let current = srv.read_manifest_over_http()?;
        Ok(current == srv.original_manifest)
    }

    pub(super) fn mcp_trigger_executor_error_impl(
        &mut self,
        case: McpExecutorErrorCase,
    ) -> Result<McpExecutorErrorRecord, StepError> {
        let cfg_dir = self.alloc_config_dir("bdd_mcp_exec_err")?;

        match case {
            McpExecutorErrorCase::UnopenedProject => {
                // Start a read-only loopback HTTP server with NO project opened.
                let backend = HeadlessMcpBackend::new(HeadlessMcpConfig {
                    initial_project: None,
                    config_dir: Some(cfg_dir),
                    allow_write: false,
                })
                .map_err(|e| StepError::Execution(format!("init empty read-only backend: {e}")))?;
                let mut handle = start_http_server_with_hooks(
                    McpServer::new(backend),
                    HttpServerConfig::loopback(0),
                    None,
                )
                .map_err(|e| StepError::Execution(format!("start empty read-only HTTP: {e}")))?;
                let addr = handle.bound_addr();
                let host = format!("127.0.0.1:{}", addr.port());

                let probes = [
                    ("measure", json!({ "mode": "bore", "face_id": 0 })),
                    ("reach_analyze", json!({ "tool": "missing_tool" })),
                    ("op_inspect", json!({ "op": "0" })),
                    (
                        "project_open",
                        json!({ "path": "nonexistent_unopened_job.chip.toml" }),
                    ),
                ];
                let mut rejected = 0usize;
                let mut msgs = Vec::new();
                for (i, (tool, args)) in probes.iter().enumerate() {
                    let body = json!({
                        "jsonrpc": "2.0",
                        "id": (i as i64) + 1,
                        "method": "tools/call",
                        "params": { "name": tool, "arguments": args }
                    })
                    .to_string();
                    let (st, _, resp_body) = send_http_raw_parsed(
                        addr,
                        "POST",
                        "/mcp",
                        &host,
                        &[("Content-Type", "application/json")],
                        &body,
                    )?;
                    let v: Value = serde_json::from_str(&resp_body).unwrap_or(Value::Null);
                    let is_err = st != 200
                        || !v["error"].is_null()
                        || v["result"]["isError"].as_bool() == Some(true);
                    if is_err {
                        rejected += 1;
                    }
                    let msg = v["result"]["content"][0]["text"]
                        .as_str()
                        .or_else(|| v["error"]["message"].as_str())
                        .unwrap_or("")
                        .to_string();
                    msgs.push(msg);
                }
                handle.shutdown();
                Ok(McpExecutorErrorRecord {
                    rejected_count: rejected,
                    total_probes: probes.len(),
                    error_messages: msgs,
                    state_unchanged: true,
                })
            }
            McpExecutorErrorCase::MissingIdentifier
            | McpExecutorErrorCase::UnknownResource
            | McpExecutorErrorCase::UnknownPrompt
            | McpExecutorErrorCase::ReadOnlyWriteAttempt => {
                // Start a read-only loopback HTTP server with a seeded valid project on disk.
                let mut proj = ProjectDocument::new("MCP Read-Only Negative Project");
                let dir = self.alloc_workspace("bdd_mcp_ro_proj")?;
                let proj_path = dir.join("ro_neg.chip.toml");
                if let Some(s) = proj.setups.first_mut() {
                    s.id = "setup_1".to_string();
                }
                proj.save_to_path(&proj_path)
                    .map_err(|e| StepError::Execution(format!("save ro_neg project: {e}")))?;

                let backend = HeadlessMcpBackend::new(HeadlessMcpConfig {
                    initial_project: Some(proj_path),
                    config_dir: Some(cfg_dir),
                    allow_write: false,
                })
                .map_err(|e| StepError::Execution(format!("init ro_neg backend: {e}")))?;
                let mut handle = start_http_server_with_hooks(
                    McpServer::new(backend),
                    HttpServerConfig::loopback(0),
                    None,
                )
                .map_err(|e| StepError::Execution(format!("start ro_neg HTTP: {e}")))?;
                let addr = handle.bound_addr();
                let host = format!("127.0.0.1:{}", addr.port());

                let read_manifest = |id: i64| -> Result<String, StepError> {
                    let body = json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "method": "resources/read",
                        "params": { "uri": URI_PROJECT_MANIFEST }
                    })
                    .to_string();
                    let (_, _, resp) = send_http_raw_parsed(
                        addr,
                        "POST",
                        "/mcp",
                        &host,
                        &[("Content-Type", "application/json")],
                        &body,
                    )?;
                    let v: Value = serde_json::from_str(&resp).unwrap_or(Value::Null);
                    Ok(v["result"]["contents"][0]["text"]
                        .as_str()
                        .unwrap_or("")
                        .to_string())
                };
                let manifest_before = read_manifest(1)?;

                let requests: Vec<Value> = match case {
                    McpExecutorErrorCase::MissingIdentifier => vec![
                        json!({"jsonrpc":"2.0","id":10,"method":"tools/call","params":{"name":"setup_inspect","arguments":{"setup":"missing_setup_999"}}}),
                        json!({"jsonrpc":"2.0","id":11,"method":"tools/call","params":{"name":"op_inspect","arguments":{"op":"missing_op_999"}}}),
                        json!({"jsonrpc":"2.0","id":12,"method":"tools/call","params":{"name":"reach_analyze","arguments":{"tool":"missing_tool_999"}}}),
                        json!({"jsonrpc":"2.0","id":13,"method":"tools/call","params":{"name":"machines_manage","arguments":{"action":"inspect","machine":"missing_machine_999"}}}),
                        json!({"jsonrpc":"2.0","id":14,"method":"tools/call","params":{"name":"posts_manage","arguments":{"action":"inspect","post":"missing_post_999"}}}),
                    ],
                    McpExecutorErrorCase::UnknownResource => vec![
                        json!({"jsonrpc":"2.0","id":20,"method":"resources/read","params":{"uri":"chipcutter://nonexistent/resource"}}),
                        json!({"jsonrpc":"2.0","id":21,"method":"resources/read","params":{"uri":"chipcutter://setup/missing_setup_999"}}),
                        json!({"jsonrpc":"2.0","id":22,"method":"resources/read","params":{"uri":"chipcutter://operation/setup_1/missing_op_999"}}),
                    ],
                    McpExecutorErrorCase::UnknownPrompt => vec![
                        json!({"jsonrpc":"2.0","id":30,"method":"prompts/get","params":{"name":"nonexistent-machining-prompt","arguments":{}}}),
                    ],
                    McpExecutorErrorCase::ReadOnlyWriteAttempt => vec![
                        json!({"jsonrpc":"2.0","id":40,"method":"tools/call","params":{"name":"project_set_properties","arguments":{"name":"Mutated"}}}),
                        json!({"jsonrpc":"2.0","id":41,"method":"tools/call","params":{"name":"setup_manage","arguments":{"action":"add","name":"Illegal Setup"}}}),
                        json!({"jsonrpc":"2.0","id":42,"method":"tools/call","params":{"name":"op_add","arguments":{"strategy":"facing","name":"Illegal Op"}}}),
                        json!({"jsonrpc":"2.0","id":43,"method":"tools/call","params":{"name":"tools_manage","arguments":{"action":"add","scope":"project","name":"Illegal Tool","kind":"flat","diameter_mm":6.0}}}),
                    ],
                    McpExecutorErrorCase::UnopenedProject => Vec::new(),
                };

                let mut rejected = 0usize;
                let mut msgs = Vec::new();
                for req in &requests {
                    let (st, _, resp_body) = send_http_raw_parsed(
                        addr,
                        "POST",
                        "/mcp",
                        &host,
                        &[("Content-Type", "application/json")],
                        &req.to_string(),
                    )?;
                    let v: Value = serde_json::from_str(&resp_body).unwrap_or(Value::Null);
                    let is_err = st != 200
                        || !v["error"].is_null()
                        || v["result"]["isError"].as_bool() == Some(true);
                    if is_err {
                        rejected += 1;
                    }
                    let msg = v["result"]["content"][0]["text"]
                        .as_str()
                        .or_else(|| v["error"]["message"].as_str())
                        .unwrap_or("")
                        .to_string();
                    msgs.push(msg);
                }

                let manifest_after = read_manifest(99)?;
                handle.shutdown();

                Ok(McpExecutorErrorRecord {
                    rejected_count: rejected,
                    total_probes: requests.len(),
                    error_messages: msgs,
                    state_unchanged: !manifest_before.is_empty()
                        && manifest_before == manifest_after,
                })
            }
        }
    }
}
