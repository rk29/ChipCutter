//! Zero-external-dependency MCP transports: newline-delimited `stdio` and pure-Rust
//! `std::net::TcpListener` Streamable HTTP/1.1 (`POST /mcp`, `DELETE /mcp`, `GET /health`).

pub mod http;
pub mod sessions;
pub mod stdio;

pub use http::{
    HttpServerHandle, HttpTransportError, SessionChangeCallback, start_http_server,
    start_http_server_with_hooks,
};
pub use sessions::{
    DEFAULT_SESSION_IDLE_TTL_SECS, MAX_REMEMBERED_CLIENTS, MAX_TRACKED_SESSIONS, McpSessionInfo,
    McpSessionRegistry, McpSessionsSnapshot, SessionAttachOutcome,
};
pub use stdio::{StdioTransportError, serve_stdio, serve_stdio_with_io};
