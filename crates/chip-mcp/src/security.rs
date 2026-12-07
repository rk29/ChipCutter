//! Transport security guards, bind-address validation, constant-time bearer auth,
//! 256-bit token generation, DoS limits, and read-only write-gate enforcement (`specs/13-mcp-automation.md` §5).

use std::{
    collections::hash_map::RandomState,
    hash::{BuildHasher, Hasher},
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use sha2::{Digest, Sha256};
use thiserror::Error;

use crate::protocol::CallToolResult;

/// Default localhost bind host for both standalone CLI and embedded GUI HTTP MCP servers.
pub const DEFAULT_HTTP_HOST: &str = "127.0.0.1";
/// Default Streamable HTTP port for standalone `chipcutter mcp --transport http`.
pub const DEFAULT_STANDALONE_HTTP_PORT: u16 = 7842;
/// Default Streamable HTTP port for embedded `chip-gui` MCP server (M139).
pub const DEFAULT_GUI_HTTP_PORT: u16 = 7843;

/// Maximum allowed HTTP request header section size (`16 KiB`).
pub const MAX_HEADER_BYTES: usize = 16 * 1024;
/// Maximum allowed HTTP / stdio JSON-RPC payload size (`16 MiB`).
pub const MAX_BODY_BYTES: usize = 16 * 1024 * 1024;
/// Default socket read timeout (`30 s`).
pub const SOCKET_READ_TIMEOUT_SECS: u64 = 30;
/// Maximum concurrent in-flight HTTP requests before returning `503 Service Unavailable`.
pub const MAX_CONCURRENT_HTTP_REQUESTS: usize = 32;
/// Default idle timeout before an inactive HTTP MCP client session expires (`120 s`).
pub const DEFAULT_SESSION_IDLE_TTL_SECS: u64 = 120;

/// Network bind scope classification derived from the validated bind IP.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindScope {
    /// Loopback interface (`127.0.0.1`, `::1`, or other loopback IP).
    Loopback,
    /// Non-loopback / LAN / wildcard interface (`0.0.0.0`, `::`, or LAN IP).
    /// Always requires a non-empty bearer token.
    Network,
}

/// Configuration for the Streamable HTTP MCP transport (`POST /mcp`, `DELETE /mcp`, `GET /health`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpServerConfig {
    /// IP address (or `"localhost"`) to bind. Defaults to `"127.0.0.1"`.
    pub host: String,
    /// TCP port to bind (`0` selects an OS-assigned ephemeral port). Defaults to `7842`.
    pub port: u16,
    /// Optional bearer authentication token for loopback binds; **MANDATORY** (non-empty) for any
    /// non-loopback bind address (`!ip.is_loopback()`).
    pub auth_token: Option<String>,
    /// Maximum HTTP header size in bytes (default `16 KiB`).
    pub max_header_bytes: usize,
    /// Maximum HTTP request body size in bytes (default `16 MiB`).
    pub max_body_bytes: usize,
    /// Per-connection socket read timeout in seconds (default `30 s`).
    pub read_timeout_secs: u64,
    /// Idle TTL before an inactive tracked MCP client session expires (default `120 s`).
    pub session_idle_ttl: Duration,
}

impl Default for HttpServerConfig {
    fn default() -> Self {
        Self {
            host: DEFAULT_HTTP_HOST.to_string(),
            port: DEFAULT_STANDALONE_HTTP_PORT,
            auth_token: None,
            max_header_bytes: MAX_HEADER_BYTES,
            max_body_bytes: MAX_BODY_BYTES,
            read_timeout_secs: SOCKET_READ_TIMEOUT_SECS,
            session_idle_ttl: Duration::from_secs(DEFAULT_SESSION_IDLE_TTL_SECS),
        }
    }
}

impl HttpServerConfig {
    /// Creates a loopback-only config on `127.0.0.1:<port>` with no auth token.
    #[must_use]
    pub fn loopback(port: u16) -> Self {
        Self {
            port,
            ..Self::default()
        }
    }

    /// Validates this HTTP server configuration and enforces the **hard non-loopback bearer token
    /// security invariant**: binding to ANY non-loopback address (`!ip.is_loopback()`, such as
    /// `0.0.0.0`, `::`, or a LAN interface IP) strictly requires a non-empty `auth_token`.
    pub fn validate(&self) -> Result<ValidatedHttpServerConfig, SecurityValidationError> {
        let host_trimmed = self.host.trim();
        if host_trimmed.is_empty() {
            return Err(SecurityValidationError::InvalidHost {
                host: self.host.clone(),
                reason: "bind host cannot be empty".to_string(),
            });
        }

        let ip: IpAddr = if host_trimmed.eq_ignore_ascii_case("localhost") {
            IpAddr::V4(Ipv4Addr::LOCALHOST)
        } else {
            let unbracketed = host_trimmed
                .strip_prefix('[')
                .and_then(|s| s.strip_suffix(']'))
                .unwrap_or(host_trimmed);
            unbracketed
                .parse::<IpAddr>()
                .map_err(|e| SecurityValidationError::InvalidHost {
                    host: self.host.clone(),
                    reason: format!("expected an IP address (e.g. 127.0.0.1, ::1, 0.0.0.0): {e}"),
                })?
        };

        let normalized_token = match &self.auth_token {
            Some(tok) => {
                let trimmed = tok.trim();
                if trimmed.is_empty() {
                    return Err(SecurityValidationError::EmptyAuthToken);
                }
                Some(trimmed.to_string())
            }
            None => None,
        };

        let scope = if ip.is_loopback() {
            BindScope::Loopback
        } else {
            if normalized_token.is_none() {
                return Err(SecurityValidationError::NonLoopbackRequiresToken {
                    host: ip.to_string(),
                });
            }
            BindScope::Network
        };

        if self.max_header_bytes == 0 || self.max_body_bytes == 0 || self.session_idle_ttl.is_zero()
        {
            return Err(SecurityValidationError::InvalidLimit);
        }

        Ok(ValidatedHttpServerConfig {
            bind_addr: SocketAddr::new(ip, self.port),
            scope,
            auth_token: normalized_token,
            max_header_bytes: self.max_header_bytes,
            max_body_bytes: self.max_body_bytes,
            read_timeout_secs: self.read_timeout_secs.max(1),
            session_idle_ttl: self.session_idle_ttl,
        })
    }
}

/// Validated, immutable HTTP server configuration ready for `TcpListener::bind`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedHttpServerConfig {
    pub bind_addr: SocketAddr,
    pub scope: BindScope,
    pub auth_token: Option<String>,
    pub max_header_bytes: usize,
    pub max_body_bytes: usize,
    pub read_timeout_secs: u64,
    pub session_idle_ttl: Duration,
}

impl ValidatedHttpServerConfig {
    /// Returns `true` when listening exclusively on a loopback address.
    #[must_use]
    pub const fn is_loopback(&self) -> bool {
        matches!(self.scope, BindScope::Loopback)
    }
}

/// Errors produced when validating [`HttpServerConfig`].
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SecurityValidationError {
    #[error("invalid MCP bind host '{host}': {reason}")]
    InvalidHost { host: String, reason: String },
    #[error(
        "refusing to bind MCP HTTP server to non-loopback address '{host}' without a non-empty bearer token; pass `--token <token>` (or set `CHIPCUTTER_MCP_TOKEN`) or bind to `127.0.0.1`"
    )]
    NonLoopbackRequiresToken { host: String },
    #[error("MCP auth token cannot be empty or whitespace-only")]
    EmptyAuthToken,
    #[error("HTTP header and body size limits must be greater than zero")]
    InvalidLimit,
}

/// HTTP-level security rejection mapped to `401` or `403`.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum HttpSecurityError {
    #[error("unauthorized: {0}")]
    Unauthorized(String),
    #[error("forbidden: {0}")]
    Forbidden(String),
}

impl HttpSecurityError {
    #[must_use]
    pub const fn status_code(&self) -> u16 {
        match self {
            Self::Unauthorized(_) => 401,
            Self::Forbidden(_) => 403,
        }
    }

    #[must_use]
    pub const fn reason_phrase(&self) -> &'static str {
        match self {
            Self::Unauthorized(_) => "Unauthorized",
            Self::Forbidden(_) => "Forbidden",
        }
    }
}

/// Constant-time byte-slice equality comparison (no early exit on mismatch).
#[must_use]
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    let max_len = a.len().max(b.len());
    let mut diff: u8 = if a.len() == b.len() { 0 } else { 1 };
    for i in 0..max_len {
        let ba = a.get(i).copied().unwrap_or(0);
        let bb = b.get(i).copied().unwrap_or(0);
        diff |= ba ^ bb;
    }
    diff == 0
}

/// Generates a 256-bit (64 lowercase hex characters) bearer token using SHA-256 mixed with
/// OS CSPRNG bytes (when available), `RandomState` per-process/per-call OS-seeded SipHash keys,
/// wall-clock nanoseconds, monotonic instant, process ID, and a monotonic counter.
#[must_use]
pub fn generate_bearer_token() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);

    let mut hasher = Sha256::new();

    // Mix OS CSPRNG bytes on Unix platforms when available (zero extra crate dependencies).
    #[cfg(unix)]
    {
        use std::io::Read;
        if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
            let mut buf = [0u8; 32];
            if f.read_exact(&mut buf).is_ok() {
                hasher.update(buf);
            }
        }
    }

    // Always mix multiple independent RandomState OS-seeded keys + high-res clocks + PID.
    for round in 0..4u64 {
        let state = RandomState::new();
        let mut h = state.build_hasher();
        h.write_u64(seq);
        h.write_u64(round);
        hasher.update(h.finish().to_le_bytes());
    }

    let now_ns = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    hasher.update(now_ns.to_le_bytes());
    hasher.update(format!("{:?}", Instant::now()).as_bytes());
    hasher.update(std::process::id().to_le_bytes());
    hasher.update(seq.to_le_bytes());

    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

/// Extracts the host portion from an HTTP `Host` header value (stripping optional `:port`).
fn extract_host_without_port(raw_host: &str) -> Option<&str> {
    let h = raw_host.trim();
    if h.is_empty()
        || h.bytes()
            .any(|b| b.is_ascii_whitespace() || b.is_ascii_control())
    {
        return None;
    }
    if let Some(rest) = h.strip_prefix('[') {
        let end = rest.find(']')?;
        let ipv6 = &rest[..end];
        let after = &rest[end + 1..];
        if !after.is_empty() {
            let port_str = after.strip_prefix(':')?;
            if port_str.is_empty() || port_str.parse::<u16>().is_err() {
                return None;
            }
        }
        return Some(ipv6);
    }
    if let Some((host, port_str)) = h.rsplit_once(':') {
        if port_str.is_empty() || port_str.parse::<u16>().is_err() {
            return None;
        }
        if host.is_empty() {
            return None;
        }
        return Some(host);
    }
    Some(h)
}

fn is_loopback_host_label(host_no_port: &str) -> bool {
    if host_no_port.eq_ignore_ascii_case("localhost") {
        return true;
    }
    host_no_port
        .parse::<IpAddr>()
        .is_ok_and(|ip| ip.is_loopback())
}

/// Validates HTTP `Host`, `Origin`, and `Authorization: Bearer <token>` headers according to
/// `specs/13-mcp-automation.md` §5.
pub fn validate_http_request_security(
    config: &ValidatedHttpServerConfig,
    host_header: Option<&str>,
    origin_header: Option<&str>,
    authorization_header: Option<&str>,
    require_auth: bool,
) -> Result<(), HttpSecurityError> {
    // 1. Validate `Host` header (DNS-rebinding protection in loopback mode; syntax check in network mode).
    let raw_host = host_header
        .map(str::trim)
        .filter(|h| !h.is_empty())
        .ok_or_else(|| HttpSecurityError::Forbidden("missing Host header".to_string()))?;
    let host_no_port = extract_host_without_port(raw_host).ok_or_else(|| {
        HttpSecurityError::Forbidden(format!("malformed Host header '{raw_host}'"))
    })?;

    if config.is_loopback() && !is_loopback_host_label(host_no_port) {
        return Err(HttpSecurityError::Forbidden(format!(
            "DNS-rebinding protection rejected non-loopback Host header '{raw_host}'"
        )));
    }

    // 2. Validate `Origin` header (reject malicious cross-origin browser requests in BOTH modes).
    if let Some(raw_origin) = origin_header.map(str::trim).filter(|o| !o.is_empty()) {
        if config.is_loopback() {
            let after_scheme = raw_origin.strip_prefix("http://").ok_or_else(|| {
                HttpSecurityError::Forbidden(format!("rejected non-loopback Origin '{raw_origin}'"))
            })?;
            // Reject paths/queries/userinfo in Origin.
            if after_scheme.contains('/')
                || after_scheme.contains('?')
                || after_scheme.contains('#')
                || after_scheme.contains('@')
            {
                return Err(HttpSecurityError::Forbidden(format!(
                    "malformed Origin header '{raw_origin}'"
                )));
            }
            let origin_host = extract_host_without_port(after_scheme).ok_or_else(|| {
                HttpSecurityError::Forbidden(format!("malformed Origin header '{raw_origin}'"))
            })?;
            if !is_loopback_host_label(origin_host) {
                return Err(HttpSecurityError::Forbidden(format!(
                    "rejected cross-origin Origin header '{raw_origin}'"
                )));
            }
        } else {
            // Network mode: strictly reject browser cross-origin Origin headers.
            let authority = raw_origin
                .strip_prefix("http://")
                .or_else(|| raw_origin.strip_prefix("https://"))
                .ok_or_else(|| {
                    HttpSecurityError::Forbidden(format!(
                        "rejected cross-origin Origin header '{raw_origin}'"
                    ))
                })?;
            if authority.contains('/')
                || authority.contains('?')
                || authority.contains('#')
                || authority.contains('@')
                || !authority.eq_ignore_ascii_case(raw_host)
            {
                return Err(HttpSecurityError::Forbidden(format!(
                    "rejected cross-origin Origin header '{raw_origin}'"
                )));
            }
        }
    }

    // 3. Validate constant-time `Authorization: Bearer <token>` whenever a token is configured
    //    (optional on loopback, mandatory on network binds).
    if require_auth && let Some(expected_token) = config.auth_token.as_deref() {
        let auth = authorization_header.map(str::trim).ok_or_else(|| {
            HttpSecurityError::Unauthorized("missing Authorization: Bearer token".to_string())
        })?;
        let provided = auth
            .strip_prefix("Bearer ")
            .or_else(|| auth.strip_prefix("bearer "))
            .map(str::trim)
            .ok_or_else(|| {
                HttpSecurityError::Unauthorized(
                    "expected Authorization: Bearer <token> header".to_string(),
                )
            })?;
        if !constant_time_eq(provided.as_bytes(), expected_token.as_bytes()) {
            return Err(HttpSecurityError::Unauthorized(
                "invalid bearer token".to_string(),
            ));
        }
    }

    Ok(())
}

/// Write-gate check for standalone read-only-by-default mode (`allow_write = false`).
///
/// Returns a clear structured MCP tool error (`isError: true`) instructing the client/operator
/// to restart `chipcutter mcp` with `--allow-write` when a mutating or file-writing tool is called
/// in read-only mode.
pub fn require_write_access(allow_write: bool, tool_name: &str) -> Result<(), CallToolResult> {
    if allow_write {
        return Ok(());
    }
    Err(CallToolResult::error(format!(
        "Read-only mode: tool '{tool_name}' modifies project state or writes files and is disabled by default. Restart `chipcutter mcp` with `--allow-write` to enable mutating and file-writing tools."
    )))
}
