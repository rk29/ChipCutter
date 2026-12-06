//! Zero-external-dependency MCP transports: newline-delimited `stdio` and pure-Rust
//! `std::net::TcpListener` Streamable HTTP/1.1 (`POST /mcp`, `DELETE /mcp`, `GET /health`).

pub mod http;
pub mod stdio;

pub use http::{HttpServerHandle, HttpTransportError, start_http_server};
pub use stdio::{StdioTransportError, serve_stdio, serve_stdio_with_io};
