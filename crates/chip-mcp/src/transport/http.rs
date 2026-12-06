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
    time::Duration,
};

use serde_json::json;
use thiserror::Error;

use crate::{
    backend::McpBackend,
    protocol::MCP_SERVER_NAME,
    security::{
        HttpServerConfig, MAX_CONCURRENT_HTTP_REQUESTS, SecurityValidationError,
        ValidatedHttpServerConfig, generate_bearer_token, validate_http_request_security,
    },
    server::{McpDispatchOutcome, McpServer, McpServerStats},
};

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
    let shared_server = Arc::new(Mutex::new(server));

    let thread_stop = Arc::clone(&stop_flag);
    let thread_active = Arc::clone(&active_requests);
    let thread_stats = Arc::clone(&stats_snapshot);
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
        join_handle: Some(join_handle),
    })
}

fn accept_loop<B: McpBackend + 'static>(
    listener: TcpListener,
    server: Arc<Mutex<McpServer<B>>>,
    config: ValidatedHttpServerConfig,
    session_id: String,
    stop_flag: Arc<AtomicBool>,
    active_requests: Arc<AtomicUsize>,
    stats_snapshot: Arc<Mutex<McpServerStats>>,
) {
    while !stop_flag.load(Ordering::Acquire) {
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

                let spawned = thread::Builder::new()
                    .name("chip-mcp-conn".to_string())
                    .spawn(move || {
                        let _guard = ActiveRequestGuard(active);
                        handle_connection(stream, &srv, &cfg, &sid, &stats_out);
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
    session_id: &str,
    stats_snapshot: &Arc<Mutex<McpServerStats>>,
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
            let _ = write_http_response(
                &mut stream,
                204,
                "No Content",
                &[("Mcp-Session-Id", session_id)],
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
                let outcome = guard.handle_raw_message(body_str.trim());
                if let Ok(mut snap) = stats_snapshot.lock() {
                    *snap = guard.stats().clone();
                }
                outcome
            };

            match outcome {
                McpDispatchOutcome::NotificationAccepted => {
                    let _ = write_http_response(
                        &mut stream,
                        202,
                        "Accepted",
                        &[("Mcp-Session-Id", session_id)],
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
                                ("Mcp-Session-Id", session_id),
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
        let chunk = reader.fill_buf().map_err(|_| HttpParseError::Io)?;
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
    stream.flush()
}
