//! Pure-Rust Streamable HTTP/1.1 MCP transport built directly on `std::net::TcpListener`.
//!
//! Handles:
//! - `POST /mcp` (JSON-RPC 2.0 request -> `200 OK`, notification -> `202 Accepted`, `Mcp-Session-Id`)
//! - `DELETE /mcp` (`204 No Content` session termination)
//! - `GET /mcp` (`405 Method Not Allowed`, `Allow: POST, DELETE`)
//! - `GET /health` (`200 OK`, `{"status":"ok","server":"chipcutter-mcp"}`)
//!
//! Enforces every security invariant from `specs/13-mcp-automation.md` §5:
//! - Non-loopback bind strictly requires non-empty bearer token (`HttpServerConfig::validate()`).
//! - Mode-aware `Host` (DNS-rebinding protection) & `Origin` (cross-origin rejection) checks.
//! - Constant-time `Authorization: Bearer <token>` verification when configured.
//! - `16 KiB` header cap (`431`), `16 MiB` body cap (`413`), `30 s` read timeout, bounded concurrency (`503`).

use std::{
    collections::BTreeMap,
    io::{self, BufRead, BufReader, Read, Write},
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use serde_json::json;
use thiserror::Error;

use crate::{
    backend::McpBackend,
    protocol::{MAX_SANITIZED_CLIENT_LABEL_CHARS, MCP_SERVER_NAME, sanitize_printable_ascii},
    security::{
        HttpServerConfig, MAX_CONCURRENT_HTTP_REQUESTS, SecurityValidationError,
        ValidatedHttpServerConfig, generate_bearer_token, validate_http_request_security,
    },
    server::{
        McpDispatchOutcome, McpRequestMeta, McpServer, McpServerStats, inspect_raw_request_meta,
    },
    transport::sessions::{McpSessionRegistry, McpSessionsSnapshot},
};

/// Callback invoked whenever tracked MCP client sessions connect, change active tool,
/// disconnect, or expire due to idle TTL.
pub type SessionChangeCallback = Arc<dyn Fn() + Send + Sync>;

/// Errors produced when starting the Streamable HTTP MCP transport.
#[derive(Debug, Error)]
pub enum HttpTransportError {
    #[error(transparent)]
    Security(#[from] SecurityValidationError),
    #[error(
        "MCP HTTP port {addr} is already in use; choose another port (`--port <port>`) or stop the conflicting process"
    )]
    PortInUse { addr: SocketAddr },
    #[error("failed to bind MCP HTTP listener on {addr}: {source}")]
    Bind { addr: SocketAddr, source: io::Error },
    #[error("failed to query bound MCP HTTP socket address: {0}")]
    LocalAddr(io::Error),
    #[error("failed to configure MCP HTTP listener: {0}")]
    Configure(io::Error),
    #[error("failed to spawn MCP HTTP listener thread: {0}")]
    Spawn(io::Error),
}

/// Live handle to a running Streamable HTTP MCP server thread.
///
/// Calling [`Self::shutdown`] (or dropping the handle) signals the listener to stop and joins
/// the acceptor thread cleanly in `< 20 ms`.
pub struct HttpServerHandle {
    bound_addr: SocketAddr,
    session_id: String,
    config: ValidatedHttpServerConfig,
    stop_flag: Arc<AtomicBool>,
    active_requests: Arc<AtomicUsize>,
    stats_snapshot: Arc<Mutex<McpServerStats>>,
    session_registry: Arc<Mutex<McpSessionRegistry>>,
    join_handle: Option<JoinHandle<()>>,
}

impl HttpServerHandle {
    /// Returns the actual bound socket address (useful when `port = 0` was requested).
    #[must_use]
    pub const fn bound_addr(&self) -> SocketAddr {
        self.bound_addr
    }

    /// Returns the full HTTP endpoint URL (`http://<host>:<port>/mcp`).
    #[must_use]
    pub fn endpoint_url(&self) -> String {
        match self.bound_addr.ip() {
            IpAddr::V6(v6) => format!("http://[{v6}]:{}/mcp", self.bound_addr.port()),
            IpAddr::V4(v4) => format!("http://{v4}:{}/mcp", self.bound_addr.port()),
        }
    }

    /// Returns the server's `Mcp-Session-Id` header value.
    #[must_use]
    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    /// Returns the validated server configuration.
    #[must_use]
    pub const fn config(&self) -> &ValidatedHttpServerConfig {
        &self.config
    }

    /// Returns `true` while the server listener has not been asked to stop.
    #[must_use]
    pub fn is_running(&self) -> bool {
        !self.stop_flag.load(Ordering::Acquire)
    }

    /// Returns the number of currently active in-flight HTTP requests.
    #[must_use]
    pub fn active_requests(&self) -> usize {
        self.active_requests.load(Ordering::Relaxed)
    }

    /// Returns the latest server telemetry snapshot.
    #[must_use]
    pub fn stats(&self) -> McpServerStats {
        self.stats_snapshot
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    /// Returns a non-blocking, token-free snapshot of currently active MCP client sessions,
    /// pruning any idle-expired sessions against `Instant::now()`.
    ///
    /// Never locks `McpServer<B>`, so UI polling cannot deadlock even while an MCP tool call is
    /// waiting on the UI thread.
    #[must_use]
    pub fn session_snapshot(&self) -> McpSessionsSnapshot {
        self.session_registry
            .lock()
            .map(|mut reg| reg.snapshot_at(Instant::now()).0)
            .unwrap_or_default()
    }

    /// Signals graceful shutdown, wakes the acceptor socket, and waits for the listener thread to exit.
    pub fn shutdown(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
        // Nudge the listener so any blocking/polling accept wakes immediately.
        let nudge_ip = match self.bound_addr.ip() {
            IpAddr::V4(v4) if v4.is_unspecified() => IpAddr::V4(Ipv4Addr::LOCALHOST),
            IpAddr::V6(v6) if v6.is_unspecified() => IpAddr::V6(Ipv6Addr::LOCALHOST),
            other => other,
        };
        let _ = TcpStream::connect_timeout(
            &SocketAddr::new(nudge_ip, self.bound_addr.port()),
            Duration::from_millis(50),
        );
        if let Some(handle) = self.join_handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for HttpServerHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Validates `config`, binds a pure-Rust `TcpListener`, and starts the Streamable HTTP MCP server
/// in a background thread.
pub fn start_http_server<B: McpBackend + 'static>(
    server: McpServer<B>,
    config: HttpServerConfig,
) -> Result<HttpServerHandle, HttpTransportError> {
    start_http_server_with_hooks(server, config, None)
}

/// Validates `config`, binds a pure-Rust `TcpListener`, and starts the Streamable HTTP MCP server
/// in a background thread with an optional session lifecycle notification callback.
pub fn start_http_server_with_hooks<B: McpBackend + 'static>(
    server: McpServer<B>,
    config: HttpServerConfig,
    on_session_change: Option<SessionChangeCallback>,
) -> Result<HttpServerHandle, HttpTransportError> {
    let validated = config.validate()?;

    let listener = TcpListener::bind(validated.bind_addr).map_err(|err| {
        if err.kind() == io::ErrorKind::AddrInUse {
            HttpTransportError::PortInUse {
                addr: validated.bind_addr,
            }
        } else {
            HttpTransportError::Bind {
                addr: validated.bind_addr,
                source: err,
            }
        }
    })?;
    let bound_addr = listener
        .local_addr()
        .map_err(HttpTransportError::LocalAddr)?;
    listener
        .set_nonblocking(true)
        .map_err(HttpTransportError::Configure)?;

    let session_id = format!("chipmcp-{}", &generate_bearer_token()[..24]);
    let stop_flag = Arc::new(AtomicBool::new(false));
    let active_requests = Arc::new(AtomicUsize::new(0));
    let stats_snapshot = Arc::new(Mutex::new(server.stats().clone()));
    let session_registry = Arc::new(Mutex::new(McpSessionRegistry::new(
        validated.session_idle_ttl,
    )));
    let shared_server = Arc::new(Mutex::new(server));

    let thread_stop = Arc::clone(&stop_flag);
    let thread_active = Arc::clone(&active_requests);
    let thread_stats = Arc::clone(&stats_snapshot);
    let thread_sessions = Arc::clone(&session_registry);
    let thread_cfg = validated.clone();
    let thread_sid = session_id.clone();

    let join_handle = thread::Builder::new()
        .name("chip-mcp-http".to_string())
        .spawn(move || {
            accept_loop(
                listener,
                shared_server,
                thread_cfg,
                thread_sid,
                thread_stop,
                thread_active,
                thread_stats,
                thread_sessions,
                on_session_change,
            );
        })
        .map_err(HttpTransportError::Spawn)?;

    Ok(HttpServerHandle {
        bound_addr,
        session_id,
        config: validated,
        stop_flag,
        active_requests,
        stats_snapshot,
        session_registry,
        join_handle: Some(join_handle),
    })
}

#[allow(clippy::too_many_arguments)]
fn accept_loop<B: McpBackend + 'static>(
    listener: TcpListener,
    server: Arc<Mutex<McpServer<B>>>,
    config: ValidatedHttpServerConfig,
    session_id: String,
    stop_flag: Arc<AtomicBool>,
    active_requests: Arc<AtomicUsize>,
    stats_snapshot: Arc<Mutex<McpServerStats>>,
    session_registry: Arc<Mutex<McpSessionRegistry>>,
    on_session_change: Option<SessionChangeCallback>,
) {
    let mut last_prune = Instant::now();
    while !stop_flag.load(Ordering::Acquire) {
        if last_prune.elapsed() >= Duration::from_millis(100) {
            last_prune = Instant::now();
            let expired = session_registry
                .lock()
                .map(|mut reg| reg.prune_expired_at(last_prune))
                .unwrap_or(0);
            if expired > 0
                && let Some(cb) = &on_session_change
            {
                cb();
            }
        }

        match listener.accept() {
            Ok((stream, _peer)) => {
                if stop_flag.load(Ordering::Acquire) {
                    break;
                }
                let prev = active_requests.fetch_add(1, Ordering::AcqRel);
                if prev >= MAX_CONCURRENT_HTTP_REQUESTS {
                    active_requests.fetch_sub(1, Ordering::AcqRel);
                    let mut stream = stream;
                    let _ = stream.set_nonblocking(false);
                    let _ = write_http_response(
                        &mut stream,
                        503,
                        "Service Unavailable",
                        &[("Content-Type", "application/json")],
                        br#"{"error":"MCP server busy; too many concurrent requests"}"#,
                    );
                    continue;
                }

                let srv = Arc::clone(&server);
                let cfg = config.clone();
                let sid = session_id.clone();
                let active = Arc::clone(&active_requests);
                let stats_out = Arc::clone(&stats_snapshot);
                let sessions = Arc::clone(&session_registry);
                let on_change = on_session_change.clone();

                let spawned = thread::Builder::new()
                    .name("chip-mcp-conn".to_string())
                    .spawn(move || {
                        let _guard = ActiveRequestGuard(active);
                        handle_connection(
                            stream, &srv, &cfg, &sid, &stats_out, &sessions, &on_change,
                        );
                    });
                if spawned.is_err() {
                    active_requests.fetch_sub(1, Ordering::AcqRel);
                }
            }
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(5));
            }
            Err(_) => {
                if stop_flag.load(Ordering::Acquire) {
                    break;
                }
                thread::sleep(Duration::from_millis(10));
            }
        }
    }
}

struct ActiveRequestGuard(Arc<AtomicUsize>);

impl Drop for ActiveRequestGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

struct InFlightToolGuard {
    registry: Arc<Mutex<McpSessionRegistry>>,
    session_id: String,
    on_change: Option<SessionChangeCallback>,
}

impl Drop for InFlightToolGuard {
    fn drop(&mut self) {
        let changed = self
            .registry
            .lock()
            .map(|mut reg| reg.finish_tool_call_at(&self.session_id, Instant::now()))
            .unwrap_or(false);
        if changed && let Some(cb) = &self.on_change {
            cb();
        }
    }
}

struct ParsedHttpRequest {
    method: String,
    target: String,
    headers: BTreeMap<String, String>,
    body: Vec<u8>,
}

enum HttpParseError {
    BadRequest(String),
    HeaderTooLarge,
    BodyTooLarge,
    Io,
}

fn handle_connection<B: McpBackend>(
    mut stream: TcpStream,
    server: &Arc<Mutex<McpServer<B>>>,
    config: &ValidatedHttpServerConfig,
    default_session_id: &str,
    stats_snapshot: &Arc<Mutex<McpServerStats>>,
    session_registry: &Arc<Mutex<McpSessionRegistry>>,
    on_session_change: &Option<SessionChangeCallback>,
) {
    let _ = stream.set_nonblocking(false);
    let timeout = Duration::from_secs(config.read_timeout_secs);
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));

    let req = match read_http_request(&mut stream, config) {
        Ok(Some(r)) => r,
        Ok(None) => return,
        Err(HttpParseError::HeaderTooLarge) => {
            let _ = write_http_response(
                &mut stream,
                431,
                "Request Header Fields Too Large",
                &[("Content-Type", "application/json")],
                br#"{"error":"HTTP headers exceed maximum allowed size"}"#,
            );
            return;
        }
        Err(HttpParseError::BodyTooLarge) => {
            let _ = write_http_response(
                &mut stream,
                413,
                "Payload Too Large",
                &[("Content-Type", "application/json")],
                br#"{"error":"HTTP request body exceeds maximum allowed size"}"#,
            );
            return;
        }
        Err(HttpParseError::BadRequest(msg)) => {
            let body = json!({ "error": msg }).to_string();
            let _ = write_http_response(
                &mut stream,
                400,
                "Bad Request",
                &[("Content-Type", "application/json")],
                body.as_bytes(),
            );
            return;
        }
        Err(HttpParseError::Io) => return,
    };

    let path = req.target.split('?').next().unwrap_or(&req.target);
    let host_hdr = req.headers.get("host").map(String::as_str);
    let origin_hdr = req.headers.get("origin").map(String::as_str);
    let auth_hdr = req.headers.get("authorization").map(String::as_str);

    // `/health` checks Host & Origin security without requiring bearer auth so local probes work.
    if req.method == "GET" && path == "/health" {
        if let Err(sec_err) =
            validate_http_request_security(config, host_hdr, origin_hdr, auth_hdr, false)
        {
            let body = json!({ "error": sec_err.to_string() }).to_string();
            let _ = write_http_response(
                &mut stream,
                sec_err.status_code(),
                sec_err.reason_phrase(),
                &[("Content-Type", "application/json")],
                body.as_bytes(),
            );
            return;
        }
        let body = json!({
            "status": "ok",
            "server": MCP_SERVER_NAME,
            "version": env!("CARGO_PKG_VERSION"),
        })
        .to_string();
        let _ = write_http_response(
            &mut stream,
            200,
            "OK",
            &[("Content-Type", "application/json")],
            body.as_bytes(),
        );
        return;
    }

    if path != "/mcp" {
        let _ = write_http_response(
            &mut stream,
            404,
            "Not Found",
            &[("Content-Type", "application/json")],
            br#"{"error":"not found; use POST /mcp or GET /health"}"#,
        );
        return;
    }

    // All `/mcp` requests enforce Host, Origin, and Bearer auth (mandatory on non-loopback).
    if let Err(sec_err) =
        validate_http_request_security(config, host_hdr, origin_hdr, auth_hdr, true)
    {
        let body = json!({ "error": sec_err.to_string() }).to_string();
        let mut extra_headers: Vec<(&str, &str)> = vec![("Content-Type", "application/json")];
        if sec_err.status_code() == 401 {
            extra_headers.push(("WWW-Authenticate", "Bearer realm=\"chipcutter-mcp\""));
        }
        let _ = write_http_response(
            &mut stream,
            sec_err.status_code(),
            sec_err.reason_phrase(),
            &extra_headers,
            body.as_bytes(),
        );
        return;
    }

    let req_session_id = req
        .headers
        .get("mcp-session-id")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty());

    match req.method.as_str() {
        "GET" => {
            let _ = write_http_response(
                &mut stream,
                405,
                "Method Not Allowed",
                &[
                    ("Allow", "POST, DELETE"),
                    ("Content-Type", "application/json"),
                ],
                br#"{"error":"GET /mcp SSE streaming is not offered; use POST /mcp"}"#,
            );
        }
        "DELETE" => {
            let resp_sid = if let Some(sid) = req_session_id {
                let removed = session_registry
                    .lock()
                    .map(|mut reg| reg.remove_session(sid))
                    .unwrap_or(false);
                if removed && let Some(cb) = on_session_change {
                    cb();
                }
                sid
            } else {
                default_session_id
            };
            let _ = write_http_response(
                &mut stream,
                204,
                "No Content",
                &[("Mcp-Session-Id", resp_sid)],
                b"",
            );
        }
        "POST" => {
            let body_str = match String::from_utf8(req.body) {
                Ok(s) => s,
                Err(_) => {
                    let _ = write_http_response(
                        &mut stream,
                        400,
                        "Bad Request",
                        &[("Content-Type", "application/json")],
                        br#"{"error":"request body must be valid UTF-8 JSON"}"#,
                    );
                    return;
                }
            };

            let trimmed_body = body_str.trim();
            let req_meta = inspect_raw_request_meta(trimmed_body);
            let ua_client_hint = req
                .headers
                .get("user-agent")
                .and_then(|ua| extract_user_agent_client_name(ua));
            let mut attached_session_id: Option<String> = None;
            let mut in_flight_guard: Option<InFlightToolGuard> = None;

            if let Some(meta) = &req_meta
                && !matches!(meta, McpRequestMeta::Initialize { .. })
            {
                let (method, tool_name) = match meta {
                    McpRequestMeta::ToolCall { tool_name } => {
                        ("tools/call", Some(tool_name.as_str()))
                    }
                    McpRequestMeta::Other { method, .. } => (method.as_str(), None),
                    McpRequestMeta::Initialize { .. } => ("initialize", None),
                };
                if !method.trim().is_empty()
                    && let Ok(attach) = session_registry.lock().map(|mut reg| {
                        reg.touch_or_attach_request_at(
                            req_session_id,
                            method,
                            tool_name,
                            ua_client_hint.as_deref(),
                            Instant::now(),
                        )
                    })
                    && let Some(sid) = attach.session_id
                {
                    if tool_name.is_some() {
                        in_flight_guard = Some(InFlightToolGuard {
                            registry: Arc::clone(session_registry),
                            session_id: sid.clone(),
                            on_change: on_session_change.clone(),
                        });
                    }
                    if (attach.newly_attached || tool_name.is_some())
                        && let Some(cb) = on_session_change
                    {
                        cb();
                    }
                    attached_session_id = Some(sid);
                }
            }

            let outcome = {
                let Ok(mut guard) = server.lock() else {
                    let _ = write_http_response(
                        &mut stream,
                        500,
                        "Internal Server Error",
                        &[("Content-Type", "application/json")],
                        br#"{"error":"MCP server state lock poisoned"}"#,
                    );
                    return;
                };
                let outcome = guard.handle_raw_message(trimmed_body);
                if let Ok(mut snap) = stats_snapshot.lock() {
                    *snap = guard.stats().clone();
                }
                outcome
            };

            // Clear in-flight tool state immediately after dispatch completes (before sending HTTP response).
            drop(in_flight_guard);

            let response_session_id = if let Some(McpRequestMeta::Initialize {
                client_name,
                client_version,
            }) = &req_meta
                && matches!(&outcome, McpDispatchOutcome::Response(resp) if resp.error.is_none())
            {
                let effective_name = client_name
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .or(ua_client_hint.as_deref());
                let minted = session_registry.lock().ok().map(|mut reg| {
                    reg.register_session_at(
                        effective_name,
                        client_version.as_deref(),
                        req_session_id,
                        Instant::now(),
                    )
                    .session_id
                });
                if let Some(new_sid) = minted {
                    if let Some(cb) = on_session_change {
                        cb();
                    }
                    new_sid
                } else {
                    req_session_id.unwrap_or(default_session_id).to_string()
                }
            } else if let Some(sid) = attached_session_id {
                sid
            } else {
                req_session_id.unwrap_or(default_session_id).to_string()
            };

            match outcome {
                McpDispatchOutcome::NotificationAccepted => {
                    let _ = write_http_response(
                        &mut stream,
                        202,
                        "Accepted",
                        &[("Mcp-Session-Id", response_session_id.as_str())],
                        b"",
                    );
                }
                McpDispatchOutcome::Response(resp) => match serde_json::to_vec(&resp) {
                    Ok(bytes) => {
                        let _ = write_http_response(
                            &mut stream,
                            200,
                            "OK",
                            &[
                                ("Content-Type", "application/json"),
                                ("Mcp-Session-Id", response_session_id.as_str()),
                            ],
                            &bytes,
                        );
                    }
                    Err(_) => {
                        let _ = write_http_response(
                            &mut stream,
                            500,
                            "Internal Server Error",
                            &[("Content-Type", "application/json")],
                            br#"{"error":"failed to serialize JSON-RPC response"}"#,
                        );
                    }
                },
            }
        }
        _ => {
            let _ = write_http_response(
                &mut stream,
                405,
                "Method Not Allowed",
                &[
                    ("Allow", "POST, DELETE"),
                    ("Content-Type", "application/json"),
                ],
                br#"{"error":"method not allowed"}"#,
            );
        }
    }
}

/// Extracts a meaningful, sanitized printable-ASCII client product label from an HTTP
/// `User-Agent` header (e.g., `"Antigravity/2.4 (Linux)"` -> `Some("Antigravity")`),
/// returning `None` for empty, non-printable, or generic HTTP transport library tokens.
fn extract_user_agent_client_name(raw_ua: &str) -> Option<String> {
    let trimmed = raw_ua.trim();
    if trimmed.is_empty() {
        return None;
    }
    let first_token = trimmed.split_whitespace().next()?;
    let product = first_token.split('/').next().unwrap_or(first_token).trim();
    let clean = sanitize_printable_ascii(product, MAX_SANITIZED_CLIENT_LABEL_CHARS);
    if clean.is_empty() || !clean.bytes().any(|b| b.is_ascii_alphanumeric()) {
        return None;
    }
    let lower = clean.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "mozilla"
            | "curl"
            | "libcurl"
            | "wget"
            | "go-http-client"
            | "reqwest"
            | "hyper"
            | "undici"
            | "node"
            | "axios"
            | "got"
            | "fetch"
            | "urllib"
            | "python-urllib"
            | "python-requests"
            | "python-httpx"
            | "aiohttp"
            | "okhttp"
            | "apache-httpclient"
            | "java"
    ) {
        return None;
    }
    Some(clean)
}

fn read_http_request(
    stream: &mut TcpStream,
    config: &ValidatedHttpServerConfig,
) -> Result<Option<ParsedHttpRequest>, HttpParseError> {
    let mut reader = BufReader::new(stream);
    let mut header_bytes = Vec::new();

    loop {
        let mut line = Vec::new();
        let n = read_line_bounded(&mut reader, &mut line, config.max_header_bytes + 1)?;
        if n == 0 {
            if header_bytes.is_empty() {
                return Ok(None);
            }
            return Err(HttpParseError::BadRequest(
                "unexpected EOF in HTTP headers".to_string(),
            ));
        }
        header_bytes.extend_from_slice(&line);
        if header_bytes.len() > config.max_header_bytes {
            return Err(HttpParseError::HeaderTooLarge);
        }
        if line == b"\r\n" || line == b"\n" {
            break;
        }
    }

    let header_text = String::from_utf8(header_bytes)
        .map_err(|_| HttpParseError::BadRequest("non-UTF-8 HTTP headers".to_string()))?;
    let mut lines = header_text.lines();
    let request_line = lines
        .next()
        .ok_or_else(|| HttpParseError::BadRequest("empty HTTP request line".to_string()))?;
    let mut parts = request_line.split_whitespace();
    let method = parts
        .next()
        .ok_or_else(|| HttpParseError::BadRequest("missing HTTP method".to_string()))?
        .to_string();
    let target = parts
        .next()
        .ok_or_else(|| HttpParseError::BadRequest("missing HTTP request target".to_string()))?
        .to_string();
    let version = parts
        .next()
        .ok_or_else(|| HttpParseError::BadRequest("missing HTTP version".to_string()))?;
    if !version.starts_with("HTTP/1.") {
        return Err(HttpParseError::BadRequest(format!(
            "unsupported HTTP version '{version}'"
        )));
    }

    let mut headers = BTreeMap::new();
    for line in lines {
        if line.is_empty() {
            continue;
        }
        let Some((name, val)) = line.split_once(':') else {
            return Err(HttpParseError::BadRequest(format!(
                "malformed HTTP header line '{line}'"
            )));
        };
        headers.insert(name.trim().to_ascii_lowercase(), val.trim().to_string());
    }

    let is_chunked = headers
        .get("transfer-encoding")
        .is_some_and(|te| te.to_ascii_lowercase().contains("chunked"));

    let body = if is_chunked {
        read_chunked_body(&mut reader, config.max_body_bytes)?
    } else if let Some(cl_raw) = headers.get("content-length") {
        let len = cl_raw.parse::<usize>().map_err(|_| {
            HttpParseError::BadRequest(format!("invalid Content-Length '{cl_raw}'"))
        })?;
        if len > config.max_body_bytes {
            return Err(HttpParseError::BodyTooLarge);
        }
        let mut buf = vec![0u8; len];
        reader
            .read_exact(&mut buf)
            .map_err(|_| HttpParseError::Io)?;
        buf
    } else {
        Vec::new()
    };

    Ok(Some(ParsedHttpRequest {
        method,
        target,
        headers,
        body,
    }))
}

fn read_line_bounded<R: BufRead>(
    reader: &mut R,
    out: &mut Vec<u8>,
    max_len: usize,
) -> Result<usize, HttpParseError> {
    let mut total = 0usize;
    loop {
        let chunk = match reader.fill_buf() {
            Ok(c) => c,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(HttpParseError::Io),
        };
        if chunk.is_empty() {
            return Ok(total);
        }
        let newline_pos = chunk.iter().position(|&b| b == b'\n');
        let take = match newline_pos {
            Some(idx) => idx + 1,
            None => chunk.len(),
        };
        if total + take > max_len {
            return Err(HttpParseError::HeaderTooLarge);
        }
        out.extend_from_slice(&chunk[..take]);
        reader.consume(take);
        total += take;
        if newline_pos.is_some() {
            return Ok(total);
        }
    }
}

fn read_chunked_body<R: BufRead>(
    reader: &mut R,
    max_body_bytes: usize,
) -> Result<Vec<u8>, HttpParseError> {
    let mut body = Vec::new();
    let mut size_line = Vec::new();

    loop {
        size_line.clear();
        let n = read_line_bounded(reader, &mut size_line, 128)?;
        if n == 0 {
            return Err(HttpParseError::BadRequest(
                "unexpected EOF in chunked transfer body".to_string(),
            ));
        }
        let line_str = std::str::from_utf8(&size_line)
            .map_err(|_| HttpParseError::BadRequest("invalid UTF-8 in chunk size".to_string()))?
            .trim();
        let hex_part = line_str.split(';').next().unwrap_or("").trim();
        let chunk_len = usize::from_str_radix(hex_part, 16)
            .map_err(|_| HttpParseError::BadRequest(format!("invalid chunk size '{hex_part}'")))?;
        if chunk_len == 0 {
            // Drain optional trailing CRLF / trailer headers.
            let mut trailer = Vec::new();
            let _ = read_line_bounded(reader, &mut trailer, 1024);
            break;
        }
        if body.len().saturating_add(chunk_len) > max_body_bytes {
            return Err(HttpParseError::BodyTooLarge);
        }
        let start = body.len();
        body.resize(start + chunk_len, 0);
        reader
            .read_exact(&mut body[start..])
            .map_err(|_| HttpParseError::Io)?;
        // Consume trailing CRLF after chunk payload.
        let mut crlf = [0u8; 2];
        reader
            .read_exact(&mut crlf)
            .map_err(|_| HttpParseError::Io)?;
    }

    Ok(body)
}

fn write_http_response(
    stream: &mut TcpStream,
    status: u16,
    reason: &str,
    headers: &[(&str, &str)],
    body: &[u8],
) -> io::Result<()> {
    let mut head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n",
        body.len()
    );
    for (k, v) in headers {
        head.push_str(k);
        head.push_str(": ");
        head.push_str(v);
        head.push_str("\r\n");
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes())?;
    if !body.is_empty() {
        stream.write_all(body)?;
    }
    stream.flush()?;
    // Gracefully half-close the write side (`FIN`) before dropping the socket so Windows Winsock
    // loopback clients observe clean EOF rather than racing into `WSAECONNRESET`.
    let _ = stream.shutdown(std::net::Shutdown::Write);
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::sync::{
        Condvar,
        atomic::{AtomicBool, AtomicUsize},
    };

    use serde_json::{Value, json};

    use super::*;
    use crate::{
        backend::BackendCapabilities,
        protocol::{
            CallToolResult, McpError, PromptDefinition, PromptMessage, ResourceContent,
            ResourceDefinition, ResourceTemplate, ToolDefinition,
        },
    };

    struct BlockingToolBackend {
        started: Arc<(Mutex<bool>, Condvar)>,
        release: Arc<(Mutex<bool>, Condvar)>,
    }

    impl McpBackend for BlockingToolBackend {
        fn capabilities(&self) -> BackendCapabilities {
            BackendCapabilities {
                tools: true,
                resources: false,
                prompts: false,
                embedded_gui: false,
            }
        }

        fn list_tools(&self) -> Vec<ToolDefinition> {
            vec![ToolDefinition {
                name: "slow_probe".to_string(),
                description: "Blocks until test releases latch".to_string(),
                input_schema: json!({"type": "object"}),
                annotations: None,
            }]
        }

        fn call_tool(&mut self, name: &str, _args: Value) -> Result<CallToolResult, McpError> {
            if name == "slow_probe" {
                {
                    let (lock, cv) = &*self.started;
                    let mut started = lock.lock().unwrap();
                    *started = true;
                    cv.notify_all();
                }
                let (lock, cv) = &*self.release;
                let mut rel = lock.lock().unwrap();
                while !*rel {
                    rel = cv.wait(rel).unwrap();
                }
                return Ok(CallToolResult::text("done"));
            }
            Ok(CallToolResult::text(format!("ok:{name}")))
        }

        fn list_resources(&self) -> Vec<ResourceDefinition> {
            Vec::new()
        }

        fn list_resource_templates(&self) -> Vec<ResourceTemplate> {
            Vec::new()
        }

        fn read_resource(&mut self, uri: &str) -> Result<ResourceContent, McpError> {
            Err(McpError::ResourceNotFound(uri.to_string()))
        }

        fn list_prompts(&self) -> Vec<PromptDefinition> {
            Vec::new()
        }

        fn get_prompt(&self, name: &str, _args: Value) -> Result<Vec<PromptMessage>, McpError> {
            Err(McpError::PromptNotFound(name.to_string()))
        }
    }

    fn raw_http(
        addr: SocketAddr,
        method: &str,
        path: &str,
        extra_headers: &[(&str, &str)],
        body: &str,
    ) -> (u16, BTreeMap<String, String>, String) {
        let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(3)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let host = format!("127.0.0.1:{}", addr.port());
        let mut req = format!(
            "{method} {path} HTTP/1.1\r\nHost: {host}\r\nContent-Length: {}\r\nConnection: close\r\n",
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
        let mut lines = head.lines();
        let status = lines
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(0);
        let mut hdrs = BTreeMap::new();
        for line in lines {
            if let Some((k, v)) = line.split_once(':') {
                hdrs.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
            }
        }
        (status, hdrs, resp_body.to_string())
    }

    #[test]
    fn http_session_lifecycle_in_flight_deadlock_immunity_and_idle_expiry() {
        let started = Arc::new((Mutex::new(false), Condvar::new()));
        let release = Arc::new((Mutex::new(false), Condvar::new()));
        let changes = Arc::new(AtomicUsize::new(0));
        let changes_cb = Arc::clone(&changes);

        let backend = BlockingToolBackend {
            started: Arc::clone(&started),
            release: Arc::clone(&release),
        };
        let cfg = HttpServerConfig {
            host: "127.0.0.1".to_string(),
            port: 0,
            session_idle_ttl: Duration::from_millis(120),
            ..HttpServerConfig::default()
        };
        let mut handle = start_http_server_with_hooks(
            McpServer::new(backend),
            cfg,
            Some(Arc::new(move || {
                changes_cb.fetch_add(1, Ordering::Relaxed);
            })),
        )
        .expect("start http server");
        let addr = handle.bound_addr();

        assert_eq!(handle.session_snapshot().active_count, 0);

        // 1. Stateless ping without Mcp-Session-Id still succeeds without registering a session.
        let ping = json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }).to_string();
        let (st, hdrs, _) = raw_http(
            addr,
            "POST",
            "/mcp",
            &[("Content-Type", "application/json")],
            &ping,
        );
        assert_eq!(st, 200);
        assert!(hdrs.contains_key("mcp-session-id"));
        let snap0 = handle.session_snapshot();
        assert_eq!(snap0.active_count, 0);
        assert_eq!(snap0.stateless_request_count, 1);

        // 2. Initialize mints per-client Mcp-Session-Id and sanitizes hostile clientInfo.
        let init_body = json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-03-26",
                "clientInfo": {
                    "name": "  Antigravity\r\n\u{202E}✓Agent  ",
                    "version": "2.4.0\t☑"
                }
            }
        })
        .to_string();
        let (st, hdrs, _) = raw_http(
            addr,
            "POST",
            "/mcp",
            &[("Content-Type", "application/json")],
            &init_body,
        );
        assert_eq!(st, 200);
        let sid = hdrs
            .get("mcp-session-id")
            .cloned()
            .expect("initialize must return Mcp-Session-Id");
        assert_ne!(sid, handle.session_id());

        let snap1 = handle.session_snapshot();
        assert_eq!(snap1.active_count, 1);
        assert_eq!(snap1.sessions[0].client_name, "Antigravity Agent");
        assert_eq!(snap1.sessions[0].client_version.as_deref(), Some("2.4.0"));
        assert!(changes.load(Ordering::Relaxed) >= 1);

        // 3. Blocking tools/call holds McpServer lock, yet session_snapshot() returns immediately!
        let call_done = Arc::new(AtomicBool::new(false));
        let call_done_w = Arc::clone(&call_done);
        let sid_call = sid.clone();
        let call_thread = thread::spawn(move || {
            let body = json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": { "name": "slow_probe", "arguments": {} }
            })
            .to_string();
            let (st, _, _) = raw_http(
                addr,
                "POST",
                "/mcp",
                &[
                    ("Content-Type", "application/json"),
                    ("Mcp-Session-Id", sid_call.as_str()),
                ],
                &body,
            );
            call_done_w.store(true, Ordering::Release);
            st
        });

        // Wait until tool is definitely executing inside McpServer::handle_request.
        {
            let (lock, cv) = &*started;
            let mut st_guard = lock.lock().unwrap();
            while !*st_guard {
                st_guard = cv.wait(st_guard).unwrap();
            }
        }
        assert!(!call_done.load(Ordering::Acquire));

        // Polling session_snapshot() MUST NOT deadlock and MUST show in_flight_tool == Some("slow_probe").
        let snap_inflight = handle.session_snapshot();
        assert_eq!(snap_inflight.active_count, 1);
        assert_eq!(
            snap_inflight.sessions[0].in_flight_tool.as_deref(),
            Some("slow_probe")
        );
        assert_eq!(snap_inflight.sessions[0].tool_call_count, 1);

        // Release tool and verify RAII guard clears in_flight_tool.
        {
            let (lock, cv) = &*release;
            let mut rel = lock.lock().unwrap();
            *rel = true;
            cv.notify_all();
        }
        assert_eq!(call_thread.join().unwrap(), 200);
        let snap_after = handle.session_snapshot();
        assert_eq!(snap_after.active_count, 1);
        assert!(snap_after.sessions[0].in_flight_tool.is_none());

        // 4. DELETE /mcp removes the session immediately.
        let (st_del, _, _) = raw_http(
            addr,
            "DELETE",
            "/mcp",
            &[("Mcp-Session-Id", sid.as_str())],
            "",
        );
        assert_eq!(st_del, 204);
        assert_eq!(handle.session_snapshot().active_count, 0);

        // 5. Re-connect a second session and verify idle TTL expiry clears it automatically.
        let init2 = json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "initialize",
            "params": { "protocolVersion": "2025-03-26", "clientInfo": { "name": "TempBot" } }
        })
        .to_string();
        let (st2, _, _) = raw_http(
            addr,
            "POST",
            "/mcp",
            &[("Content-Type", "application/json")],
            &init2,
        );
        assert_eq!(st2, 200);
        assert_eq!(handle.session_snapshot().active_count, 1);

        let changes_before_expiry = changes.load(Ordering::Relaxed);
        thread::sleep(Duration::from_millis(260));
        assert_eq!(handle.session_snapshot().active_count, 0);
        assert!(
            changes.load(Ordering::Relaxed) > changes_before_expiry,
            "background idle expiry pruner should invoke on_session_change"
        );

        handle.shutdown();
    }

    #[test]
    fn extract_user_agent_client_name_sanitizes_and_filters_generic_clients() {
        assert_eq!(
            extract_user_agent_client_name("Antigravity/2.4.0 (Linux x86_64)").as_deref(),
            Some("Antigravity")
        );
        assert_eq!(
            extract_user_agent_client_name("Claude-Code/1.9").as_deref(),
            Some("Claude-Code")
        );
        assert_eq!(
            extract_user_agent_client_name("  Evil\x1b\u{202E}✓Bot/9.0  ").as_deref(),
            Some("Evil Bot")
        );
        assert_eq!(extract_user_agent_client_name("Go-http-client/1.1"), None);
        assert_eq!(extract_user_agent_client_name("curl/8.5.0"), None);
        assert_eq!(extract_user_agent_client_name("Mozilla/5.0"), None);
        assert_eq!(extract_user_agent_client_name("   /1.0   "), None);
        assert_eq!(extract_user_agent_client_name(""), None);
    }

    #[test]
    fn http_revives_idle_expired_session_and_attaches_unknown_or_stateless_clients() {
        let started = Arc::new((Mutex::new(false), Condvar::new()));
        let release = Arc::new((Mutex::new(false), Condvar::new()));
        let changes = Arc::new(AtomicUsize::new(0));
        let changes_cb = Arc::clone(&changes);

        let backend = BlockingToolBackend {
            started: Arc::clone(&started),
            release: Arc::clone(&release),
        };
        let cfg = HttpServerConfig {
            host: "127.0.0.1".to_string(),
            port: 0,
            session_idle_ttl: Duration::from_millis(120),
            ..HttpServerConfig::default()
        };
        let mut handle = start_http_server_with_hooks(
            McpServer::new(backend),
            cfg,
            Some(Arc::new(move || {
                changes_cb.fetch_add(1, Ordering::Relaxed);
            })),
        )
        .expect("start http server");
        let addr = handle.bound_addr();

        // 1. Initialize "Antigravity" -> let idle TTL expire -> revive via tools/call!
        let init = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-03-26",
                "clientInfo": { "name": "Antigravity", "version": "3.0" }
            }
        })
        .to_string();
        let (st, hdrs, _) = raw_http(
            addr,
            "POST",
            "/mcp",
            &[("Content-Type", "application/json")],
            &init,
        );
        assert_eq!(st, 200);
        let sid = hdrs.get("mcp-session-id").cloned().unwrap();
        assert_eq!(handle.session_snapshot().active_count, 1);

        thread::sleep(Duration::from_millis(240));
        assert_eq!(handle.session_snapshot().active_count, 0);

        // Blocking tool call with the expired Mcp-Session-Id revives "Antigravity" and sets in_flight_tool.
        let changes_before_revive = changes.load(Ordering::Relaxed);
        let sid_revive = sid.clone();
        let revive_thread = thread::spawn(move || {
            let body = json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": { "name": "slow_probe", "arguments": {} }
            })
            .to_string();
            raw_http(
                addr,
                "POST",
                "/mcp",
                &[
                    ("Content-Type", "application/json"),
                    ("Mcp-Session-Id", sid_revive.as_str()),
                ],
                &body,
            )
        });
        {
            let (lock, cv) = &*started;
            let mut st_guard = lock.lock().unwrap();
            while !*st_guard {
                st_guard = cv.wait(st_guard).unwrap();
            }
        }
        let snap_reviving = handle.session_snapshot();
        assert_eq!(snap_reviving.active_count, 1);
        assert_eq!(snap_reviving.sessions[0].session_id, sid);
        assert_eq!(snap_reviving.sessions[0].client_name, "Antigravity");
        assert_eq!(
            snap_reviving.sessions[0].client_version.as_deref(),
            Some("3.0")
        );
        assert_eq!(
            snap_reviving.sessions[0].in_flight_tool.as_deref(),
            Some("slow_probe")
        );
        assert!(changes.load(Ordering::Relaxed) > changes_before_revive);

        {
            let (lock, cv) = &*release;
            let mut rel = lock.lock().unwrap();
            *rel = true;
            cv.notify_all();
        }
        let (st_rev, hdrs_rev, _) = revive_thread.join().unwrap();
        assert_eq!(st_rev, 200);
        assert_eq!(
            hdrs_rev.get("mcp-session-id").map(String::as_str),
            Some(sid.as_str())
        );
        let snap_rev_done = handle.session_snapshot();
        assert_eq!(snap_rev_done.active_count, 1);
        assert!(snap_rev_done.sessions[0].in_flight_tool.is_none());

        // 2. Initialized lone client omitting Mcp-Session-Id on follow-up tools/call refreshes existing session without duplicating.
        let fast_call = json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": { "name": "fast_op", "arguments": {} }
        })
        .to_string();
        let (st_f, hdrs_f, _) = raw_http(
            addr,
            "POST",
            "/mcp",
            &[("Content-Type", "application/json")],
            &fast_call,
        );
        assert_eq!(st_f, 200);
        assert_eq!(
            hdrs_f.get("mcp-session-id").map(String::as_str),
            Some(sid.as_str())
        );
        let snap_follow = handle.session_snapshot();
        assert_eq!(snap_follow.active_count, 1);
        assert_eq!(snap_follow.sessions[0].client_name, "Antigravity");
        assert_eq!(snap_follow.sessions[0].tool_call_count, 2);

        // 3. Explicit DELETE clears both active session and remembered_clients.
        let (st_del, _, _) = raw_http(
            addr,
            "DELETE",
            "/mcp",
            &[("Mcp-Session-Id", sid.as_str())],
            "",
        );
        assert_eq!(st_del, 204);
        assert_eq!(handle.session_snapshot().active_count, 0);

        // 4. Pre-restart / unrecognized Mcp-Session-Id attaches immediately using User-Agent hint.
        let changes_before_unknown = changes.load(Ordering::Relaxed);
        let (st_unk, hdrs_unk, _) = raw_http(
            addr,
            "POST",
            "/mcp",
            &[
                ("Content-Type", "application/json"),
                ("Mcp-Session-Id", "pre-restart-session-99"),
                ("User-Agent", "Cursor/0.46.0 (Linux)"),
            ],
            &fast_call,
        );
        assert_eq!(st_unk, 200);
        assert_eq!(
            hdrs_unk.get("mcp-session-id").map(String::as_str),
            Some("pre-restart-session-99")
        );
        let snap_unk = handle.session_snapshot();
        assert_eq!(snap_unk.active_count, 1);
        assert_eq!(snap_unk.sessions[0].client_name, "Cursor");
        assert_eq!(snap_unk.sessions[0].tool_call_count, 1);
        assert!(changes.load(Ordering::Relaxed) > changes_before_unknown);

        // Delete so we can verify pure stateless behavior from 0 active sessions.
        let (st_del2, _, _) = raw_http(
            addr,
            "DELETE",
            "/mcp",
            &[("Mcp-Session-Id", "pre-restart-session-99")],
            "",
        );
        assert_eq!(st_del2, 204);
        assert_eq!(handle.session_snapshot().active_count, 0);

        // 5. Stateless ping without Mcp-Session-Id still leaves active_count == 0.
        let ping = json!({ "jsonrpc": "2.0", "id": 4, "method": "ping" }).to_string();
        let (st_ping, _, _) = raw_http(
            addr,
            "POST",
            "/mcp",
            &[("Content-Type", "application/json")],
            &ping,
        );
        assert_eq!(st_ping, 200);
        assert_eq!(handle.session_snapshot().active_count, 0);

        // 6. Stateless tools/call without Mcp-Session-Id attaches synthetic session and notifies UI.
        let changes_before_stateless = changes.load(Ordering::Relaxed);
        let (st_sl, hdrs_sl, _) = raw_http(
            addr,
            "POST",
            "/mcp",
            &[
                ("Content-Type", "application/json"),
                ("User-Agent", "Go-http-client/1.1"),
            ],
            &fast_call,
        );
        assert_eq!(st_sl, 200);
        assert_eq!(
            hdrs_sl.get("mcp-session-id").map(String::as_str),
            Some("stateless:MCP-Agent")
        );
        let snap_sl = handle.session_snapshot();
        assert_eq!(snap_sl.active_count, 1);
        assert_eq!(snap_sl.sessions[0].client_name, "MCP Agent");
        assert_eq!(snap_sl.sessions[0].tool_call_count, 1);
        assert!(changes.load(Ordering::Relaxed) > changes_before_stateless);

        handle.shutdown();
    }
}
