//! Embedded opt-in Desktop GUI MCP Server bridge (`specs/13-mcp-automation.md` §5–§7).
//!
//! Architecture invariants:
//! - Stopped by default on launch: zero TCP sockets are opened unless the user explicitly starts
//!   the server (via `Application Settings -> MCP Server` or the bottom status bar pill) or passes
//!   explicit CLI launch flags (`--mcp-host` / `--mcp-port` / `--mcp-token`).
//! - Zero off-thread document mutation: the background `chip-mcp` HTTP worker sends
//!   [`GuiMcpEnvelope`] requests over a bounded `crossbeam_channel` (`capacity = 32`) and wakes
//!   the UI thread via `egui_ctx.request_repaint()`. [`crate::app::ChipCutterApp::poll_mcp_requests`]
//!   drains and executes all mutations on the main `egui` thread with atomic Undo snapshots.
//! - Non-blocking heavy jobs: `generate` and `simulate` dispatch via existing background workers
//!   (`JobDispatcher` and `SimulationPanelState`) so the desktop UI remains responsive at 60 FPS.

mod dispatch;
mod gui_tools;
mod helpers;
mod jobs;
mod schema;
mod server;

use std::{
    collections::VecDeque,
    net::{IpAddr, SocketAddr},
    time::Duration,
};

use chip_mcp::{
    CallToolResult, DEFAULT_GUI_HTTP_PORT, DEFAULT_HTTP_HOST, HttpServerConfig, McpError,
    McpSessionsSnapshot, ResourceContent,
};
use crossbeam_channel::Sender;
use serde_json::{Value, json};

pub(crate) use jobs::PendingMcpJob;
pub use schema::{gui_state_resource_definition, gui_tool_definitions};
pub use server::GuiMcpBackend;
pub(crate) use server::GuiMcpRuntime;

/// Static MCP resource URI exposing live desktop GUI session state.
pub const URI_GUI_STATE: &str = "chipcutter://gui/state";

/// Maximum bounded pending MCP requests queued for the UI thread.
pub(super) const MCP_REQUEST_QUEUE_CAPACITY: usize = 32;
/// Maximum recent tool calls retained in telemetry for the Settings UI.
pub(super) const MAX_RECENT_MCP_CALLS: usize = 20;
/// Timeout for fast UI/inspection/mutation MCP requests waiting on the UI thread.
pub(super) const FAST_UI_TIMEOUT: Duration = Duration::from_secs(15);
/// Timeout for heavy generation/simulation/build/viewport-capture MCP requests (aligned with
/// `HEADLESS_GUI_TIMEOUT = 300 s` for slow software-GPU runners and multi-setup Tri-Dexel builds).
pub(super) const HEAVY_UI_TIMEOUT: Duration = Duration::from_secs(300);

/// Ephemeral CLI launch override (`--mcp-host` / `--mcp-port` / `--mcp-token`) that enables the
/// embedded GUI MCP server for a single desktop session without mutating `prefs.toml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpLaunchOverride {
    pub host: String,
    pub port: u16,
    pub auth_token: Option<String>,
}

impl McpLaunchOverride {
    /// Converts this launch override into an [`HttpServerConfig`].
    #[must_use]
    pub fn to_http_config(&self) -> HttpServerConfig {
        HttpServerConfig {
            host: self.host.clone(),
            port: self.port,
            auth_token: self.auth_token.clone(),
            ..HttpServerConfig::default()
        }
    }
}

/// Parses and validates optional `--mcp-host`, `--mcp-port`, and `--mcp-token` CLI flags.
///
/// Returns `Ok(None)` when none of the explicit CLI flags were passed (preserving disabled-by-default
/// startup). When any flag is passed, enforces [`HttpServerConfig::validate`] strictly so
/// non-loopback binds without a non-empty bearer token are rejected immediately before startup.
pub fn parse_mcp_launch_override(
    mcp_host: Option<String>,
    mcp_port: Option<u16>,
    mcp_token: Option<String>,
    env_token: Option<String>,
) -> Result<Option<McpLaunchOverride>, String> {
    if mcp_host.is_none() && mcp_port.is_none() && mcp_token.is_none() {
        return Ok(None);
    }
    let host = mcp_host.unwrap_or_else(|| DEFAULT_HTTP_HOST.to_string());
    let port = mcp_port.unwrap_or(DEFAULT_GUI_HTTP_PORT);
    let auth_token = mcp_token
        .or(env_token)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let cfg = HttpServerConfig {
        host: host.clone(),
        port,
        auth_token: auth_token.clone(),
        ..HttpServerConfig::default()
    };
    cfg.validate().map_err(|e| e.to_string())?;
    Ok(Some(McpLaunchOverride {
        host,
        port,
        auth_token,
    }))
}

/// Live status of the embedded desktop GUI MCP HTTP server.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum GuiMcpStatus {
    #[default]
    Stopped,
    Running {
        bound_addr: SocketAddr,
        endpoint_url: String,
        requires_bearer_auth: bool,
        is_network_bind: bool,
    },
    Error(String),
}

/// Single recent MCP tool-call entry displayed in Application Settings -> MCP Server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuiMcpActivityEntry {
    pub seq: u64,
    pub tool_name: String,
    pub ok: bool,
    pub elapsed_ms: u64,
}

/// Thread-safe telemetry snapshot shared between the HTTP bridge and Settings UI.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GuiMcpTelemetry {
    pub status: GuiMcpStatus,
    pub active_config: Option<HttpServerConfig>,
    pub total_calls: u64,
    pub recent_calls: VecDeque<GuiMcpActivityEntry>,
    pub sessions: McpSessionsSnapshot,
}

/// Formats a ready-to-paste MCP client JSON configuration snippet for the given bind host,
/// port, and optional bearer token.
#[must_use]
pub fn format_mcp_client_config_json(host: &str, port: u16, auth_token: Option<&str>) -> String {
    let trimmed = host.trim();
    let connect_host = match trimmed {
        "" | "127.0.0.1" | "localhost" => "127.0.0.1".to_string(),
        "0.0.0.0" | "::" | "[::]" => "<this-machine-ip>".to_string(),
        other => {
            if let Ok(IpAddr::V6(v6)) = other
                .trim_start_matches('[')
                .trim_end_matches(']')
                .parse::<IpAddr>()
            {
                format!("[{v6}]")
            } else {
                other.to_string()
            }
        }
    };
    let url = format!("http://{connect_host}:{port}/mcp");
    let token_clean = auth_token.map(str::trim).filter(|t| !t.is_empty());
    let server_entry = if let Some(tok) = token_clean {
        json!({
            "type": "http",
            "url": url,
            "headers": {
                "Authorization": format!("Bearer {tok}")
            }
        })
    } else {
        json!({
            "type": "http",
            "url": url
        })
    };
    let root = json!({
        "mcpServers": {
            "chipcutter-gui": server_entry
        }
    });
    serde_json::to_string_pretty(&root).unwrap_or_else(|_| root.to_string())
}

pub(crate) enum GuiMcpRequest {
    CallTool { name: String, args: Value },
    ReadResource { uri: String },
}

pub(crate) enum GuiMcpResponse {
    Tool(Result<CallToolResult, McpError>),
    Resource(Result<ResourceContent, McpError>),
}

pub(crate) struct GuiMcpEnvelope {
    pub request: GuiMcpRequest,
    pub reply_tx: Sender<GuiMcpResponse>,
}
