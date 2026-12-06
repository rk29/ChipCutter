//! Newline-delimited JSON-RPC 2.0 `stdio` transport for standalone `chipcutter mcp`.
//!
//! All MCP JSON-RPC responses are written strictly to `stdout` (one UTF-8 JSON line per response),
//! while diagnostics and logs remain strictly on `stderr`.

use std::io::{self, BufRead, Write};

use thiserror::Error;

use crate::{
    backend::McpBackend,
    protocol::{JSONRPC_INVALID_REQUEST, JsonRpcId, JsonRpcResponse},
    security::MAX_BODY_BYTES,
    server::{McpDispatchOutcome, McpServer},
};

/// Errors returned by the `stdio` transport loop.
#[derive(Debug, Error)]
pub enum StdioTransportError {
    #[error("stdio I/O error: {0}")]
    Io(#[from] io::Error),
    #[error("failed to serialize JSON-RPC response: {0}")]
    Serialize(#[from] serde_json::Error),
}

/// Runs the blocking newline-delimited JSON-RPC 2.0 loop over process `stdin` / `stdout`.
pub fn serve_stdio<B: McpBackend>(server: &mut McpServer<B>) -> Result<(), StdioTransportError> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    serve_stdio_with_io(server, stdin.lock(), stdout.lock())
}

/// Runs the newline-delimited JSON-RPC 2.0 loop over arbitrary `BufRead` / `Write` streams
/// (used directly by unit and integration tests).
pub fn serve_stdio_with_io<B: McpBackend, R: BufRead, W: Write>(
    server: &mut McpServer<B>,
    mut reader: R,
    mut writer: W,
) -> Result<(), StdioTransportError> {
    let mut line_buf = Vec::new();
    let max_line = MAX_BODY_BYTES.saturating_add(1);

    loop {
        line_buf.clear();
        let mut total_read = 0usize;
        let mut exceeded = false;

        loop {
            let chunk = reader.fill_buf()?;
            if chunk.is_empty() {
                break;
            }
            let newline_pos = chunk.iter().position(|&b| b == b'\n');
            let take = match newline_pos {
                Some(idx) => idx + 1,
                None => chunk.len(),
            };
            total_read += take;
            if total_read <= max_line {
                line_buf.extend_from_slice(&chunk[..take]);
            } else {
                exceeded = true;
            }
            reader.consume(take);
            if newline_pos.is_some() {
                break;
            }
        }

        if total_read == 0 {
            break;
        }

        if exceeded {
            let err_resp = JsonRpcResponse::err(
                JsonRpcId::Null,
                JSONRPC_INVALID_REQUEST,
                format!("message exceeds maximum allowed payload size ({MAX_BODY_BYTES} bytes)"),
                None,
            );
            let encoded = serde_json::to_string(&err_resp)?;
            writeln!(writer, "{encoded}")?;
            writer.flush()?;
            continue;
        }

        let line = match String::from_utf8(std::mem::take(&mut line_buf)) {
            Ok(s) => s,
            Err(err) => {
                let err_resp = JsonRpcResponse::err(
                    JsonRpcId::Null,
                    JSONRPC_INVALID_REQUEST,
                    format!("invalid UTF-8 in JSON-RPC message: {err}"),
                    None,
                );
                let encoded = serde_json::to_string(&err_resp)?;
                writeln!(writer, "{encoded}")?;
                writer.flush()?;
                continue;
            }
        };

        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        match server.handle_raw_message(trimmed) {
            McpDispatchOutcome::Response(resp) => {
                let encoded = serde_json::to_string(&resp)?;
                writeln!(writer, "{encoded}")?;
                writer.flush()?;
            }
            McpDispatchOutcome::NotificationAccepted => {}
        }
    }

    Ok(())
}
