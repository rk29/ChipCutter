//! `chipcutter mcp` — Standalone headless Model Context Protocol (MCP `2025-03-26` / `2024-11-05`)
//! server over `stdio` or Streamable HTTP (`127.0.0.1:7842/mcp` by default).
//!
//! Defaults to **read-only (`allow_write = false`)** unless `--allow-write` is explicitly passed.
//! Binding Streamable HTTP to any non-loopback `--host` (e.g. `0.0.0.0`) strictly requires a
//! non-empty `--token` (or `CHIPCUTTER_MCP_TOKEN`), enforced by [`HttpServerConfig::validate`].

use std::{path::PathBuf, thread, time::Duration};

use chip_mcp::{
    DEFAULT_HTTP_HOST, DEFAULT_STANDALONE_HTTP_PORT, HeadlessMcpBackend, HeadlessMcpConfig,
    HttpServerConfig, McpServer, serve_stdio, start_http_server,
};
use clap::{Args, ValueEnum};

use crate::io::CliExitCode;

/// Transport protocol for `chipcutter mcp`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, ValueEnum)]
pub enum McpTransport {
    /// Newline-delimited JSON-RPC 2.0 over stdin/stdout (all diagnostics strictly on stderr).
    #[default]
    Stdio,
    /// Pure-Rust Streamable HTTP/1.1 server (`POST /mcp`, `DELETE /mcp`, `GET /health`).
    Http,
}

#[derive(Debug, Args)]
pub struct McpArgs {
    /// MCP transport mode (`stdio` or `http`).
    #[arg(long, value_enum, default_value_t = McpTransport::Stdio)]
    pub transport: McpTransport,
    /// Bind IP address for `--transport http` (non-loopback addresses require `--token` or `CHIPCUTTER_MCP_TOKEN`).
    #[arg(long, default_value = DEFAULT_HTTP_HOST)]
    pub host: String,
    /// TCP port for `--transport http` (`0` picks an OS-assigned ephemeral port).
    #[arg(long, default_value_t = DEFAULT_STANDALONE_HTTP_PORT)]
    pub port: u16,
    /// Optional `.chip.toml` project file or `.chipz` bundle preloaded into the MCP session on startup.
    #[arg(long)]
    pub project: Option<PathBuf>,
    /// Optional isolated user configuration root directory for custom tools, machines, and posts (also honors `CHIPCUTTER_CONFIG_DIR`).
    #[arg(long)]
    pub config_dir: Option<PathBuf>,
    /// Optional bearer token for loopback HTTP; mandatory for any non-loopback `--host` (also honors `CHIPCUTTER_MCP_TOKEN`).
    #[arg(long)]
    pub token: Option<String>,
    /// Explicitly enable mutating and file-writing MCP tools (standalone `chipcutter mcp` defaults to read-only when omitted).
    #[arg(long)]
    pub allow_write: bool,
}

fn resolve_effective_token(cli_token: Option<String>) -> Option<String> {
    if let Some(tok) = cli_token {
        return Some(tok);
    }
    std::env::var("CHIPCUTTER_MCP_TOKEN")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

#[inline(never)]
pub fn run_mcp(args: McpArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let backend = HeadlessMcpBackend::new(HeadlessMcpConfig {
        initial_project: args.project,
        config_dir: args.config_dir,
        allow_write: args.allow_write,
    })
    .map_err(|e| format!("failed to initialize MCP backend: {e}"))?;

    let mut server = McpServer::new(backend);

    match args.transport {
        McpTransport::Stdio => {
            serve_stdio(&mut server)?;
            Ok(CliExitCode::SUCCESS)
        }
        McpTransport::Http => {
            let auth_token = resolve_effective_token(args.token);
            let cfg = HttpServerConfig {
                host: args.host,
                port: args.port,
                auth_token,
                ..HttpServerConfig::default()
            };
            let handle = start_http_server(server, cfg)?;
            let mode = if args.allow_write {
                "read-write (--allow-write)"
            } else {
                "read-only (default; pass --allow-write to enable edits)"
            };
            crate::cli_eprintln!(
                "ChipCutter MCP HTTP server listening on {} ({mode})",
                handle.endpoint_url()
            );
            while handle.is_running() {
                thread::sleep(Duration::from_millis(200));
            }
            Ok(CliExitCode::SUCCESS)
        }
    }
}
