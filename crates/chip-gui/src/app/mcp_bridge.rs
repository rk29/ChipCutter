//! Embedded opt-in Desktop GUI MCP Server bridge (`M139`, `specs/13-mcp-automation.md` §5–§7).
//!
//! Architecture invariants:
//! - Disabled by default: zero TCP sockets are opened unless `prefs.mcp_enabled == true` or
//!   explicit CLI launch flags (`--mcp-host` / `--mcp-port` / `--mcp-token`) are passed.
//! - Zero off-thread document mutation: the background `chip-mcp` HTTP worker sends
//!   [`GuiMcpEnvelope`] requests over a bounded `crossbeam_channel` (`capacity = 32`) and wakes
//!   the UI thread via `egui_ctx.request_repaint()`. [`ChipCutterApp::poll_mcp_requests`] drains
//!   and executes all mutations on the main `egui` thread with atomic Undo snapshots.
//! - Non-blocking heavy jobs: `generate` and `simulate` dispatch via existing background workers
//!   (`JobDispatcher` and `SimulationPanelState`) so the desktop UI remains responsive at 60 FPS.

use std::{
    collections::{BTreeMap, VecDeque},
    net::{IpAddr, SocketAddr},
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use chip_cad::{CadDocument, CadPicker, TopologyGraph};
use chip_cam::OperationStatus;
use chip_math::DVec3;
use chip_mcp::{
    BackendCapabilities, BindScope, CallToolResult, DEFAULT_GUI_HTTP_PORT, DEFAULT_HTTP_HOST,
    HttpServerConfig, HttpServerHandle, LoadedCadAssets, McpBackend, McpError, McpServer,
    McpSessionContext, McpSessionExecutor, PromptDefinition, PromptMessage, ResourceContent,
    ResourceDefinition, ResourceTemplate, ToolAnnotations, ToolDefinition, core_prompt_definitions,
    core_resource_templates, core_static_resources, core_tool_definitions, render_core_prompt,
    start_http_server, tool_requires_write,
};
use chip_project::{TempExtractGuard, mark_ops_dirty_with_rest};
use chip_sim::{SimComputeBackendChoice, SimEngineKind, SimResolution, SimSeverity};
use crossbeam_channel::{Receiver, Sender, TrySendError, bounded};
use serde_json::{Value, json};

use crate::{
    app::{ChipCutterApp, LoadedModelState},
    camera::OrbitMode,
    capture::CaptureView,
    panels::{InspectorFocus, OperationTab, SetupTab},
    viewport::{
        encode_rgba_to_png, render_offscreen_rgba_headless, render_offscreen_rgba_on_device,
    },
};

/// Static MCP resource URI exposing live desktop GUI session state.
pub const URI_GUI_STATE: &str = "chipcutter://gui/state";

/// Maximum bounded pending MCP requests queued for the UI thread.
const MCP_REQUEST_QUEUE_CAPACITY: usize = 32;
/// Maximum recent tool calls retained in telemetry for the Settings UI.
const MAX_RECENT_MCP_CALLS: usize = 20;
/// Timeout for fast UI/inspection/mutation MCP requests waiting on the UI thread.
const FAST_UI_TIMEOUT: Duration = Duration::from_secs(15);
/// Timeout for heavy generation/simulation/viewport-capture MCP requests.
const HEAVY_UI_TIMEOUT: Duration = Duration::from_secs(120);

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
    pub total_calls: u64,
    pub recent_calls: VecDeque<GuiMcpActivityEntry>,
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

/// Returns the 6 live desktop GUI extension tool definitions exposed exclusively by [`GuiMcpBackend`].
#[must_use]
pub fn gui_tool_definitions() -> Vec<ToolDefinition> {
    let ro = Some(ToolAnnotations {
        read_only_hint: Some(true),
        destructive_hint: Some(false),
        idempotent_hint: Some(true),
        open_world_hint: Some(false),
    });
    let ui_edit = Some(ToolAnnotations {
        read_only_hint: Some(false),
        destructive_hint: Some(false),
        idempotent_hint: Some(true),
        open_world_hint: Some(false),
    });
    let doc_edit = Some(ToolAnnotations {
        read_only_hint: Some(false),
        destructive_hint: Some(false),
        idempotent_hint: Some(false),
        open_world_hint: Some(false),
    });

    vec![
        ToolDefinition {
            name: "gui_get_session_state".to_string(),
            description: "Inspect live ChipCutter desktop GUI state: active project path, unsaved dirty flag, active setup/op/inspector focus, 3D viewport camera pose, layer visibility toggles, simulation status, and undo/redo depths.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
            annotations: ro.clone(),
        },
        ToolDefinition {
            name: "gui_set_camera".to_string(),
            description: "Set the live 3D viewport camera using a standard view preset ('iso', 'top', 'bottom', 'front', 'back', 'right', 'left', 'setup_top', 'sketch', 'fit'), explicit eye_mm/target_mm coordinates, distance_mm, or orthographic projection toggle.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "view": {
                        "type": "string",
                        "description": "Named view preset: iso, top, bottom, front, back, right, left, setup_top, sketch, or fit."
                    },
                    "fit": {
                        "type": "boolean",
                        "description": "When true, frames the active part/stock cleanly inside the 3D viewport."
                    },
                    "eye_mm": {
                        "type": "array",
                        "items": { "type": "number" },
                        "minItems": 3,
                        "maxItems": 3,
                        "description": "Explicit camera eye position [x, y, z] in world mm."
                    },
                    "target_mm": {
                        "type": "array",
                        "items": { "type": "number" },
                        "minItems": 3,
                        "maxItems": 3,
                        "description": "Explicit camera look-at target [x, y, z] in world mm."
                    },
                    "eye": {
                        "type": "array",
                        "items": { "type": "number" },
                        "minItems": 3,
                        "maxItems": 3,
                        "description": "Alias for eye_mm."
                    },
                    "target": {
                        "type": "array",
                        "items": { "type": "number" },
                        "minItems": 3,
                        "maxItems": 3,
                        "description": "Alias for target_mm."
                    },
                    "distance_mm": {
                        "type": "number",
                        "description": "Camera orbit distance from target_mm in mm."
                    },
                    "orthographic": {
                        "type": "boolean",
                        "description": "true for parallel orthographic projection, false for perspective."
                    }
                },
                "additionalProperties": false
            }),
            annotations: ui_edit.clone(),
        },
        ToolDefinition {
            name: "gui_set_visibility".to_string(),
            description: "Selectively toggle live 3D viewport visibility layers (toolpaths/paths, rapids, stock, fixtures, ghost_part/ghost, sim_stock/sim, sim_cutter, sim_heatmap/heatmap, reach_heatmap, z_planes, grid). Only keys supplied in arguments are modified.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "toolpaths": { "type": "boolean" },
                    "paths": { "type": "boolean" },
                    "rapids": { "type": "boolean" },
                    "stock": { "type": "boolean" },
                    "fixtures": { "type": "boolean" },
                    "ghost_part": { "type": "boolean" },
                    "ghost": { "type": "boolean" },
                    "sim_stock": { "type": "boolean" },
                    "sim": { "type": "boolean" },
                    "sim_cutter": { "type": "boolean" },
                    "sim_heatmap": { "type": "boolean" },
                    "heatmap": { "type": "boolean" },
                    "reach_heatmap": { "type": "boolean" },
                    "z_planes": { "type": "boolean" },
                    "grid": { "type": "boolean" }
                },
                "additionalProperties": false
            }),
            annotations: ui_edit.clone(),
        },
        ToolDefinition {
            name: "gui_focus_item".to_string(),
            description: "Focus a Project, Setup, Operation, Sketch, Model, Fixture, Keep-Out, or Tool node in the desktop Project Tree and right-hand Inspector, optionally switching the active sub-tab.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "kind": {
                        "type": "string",
                        "enum": ["project", "setup", "operation", "op", "sketch", "model", "fixture", "keepout", "tool"],
                        "description": "Item category to focus."
                    },
                    "setup": {
                        "description": "Optional Setup ID, name, or 0-based index (defaults to active setup)."
                    },
                    "id": {
                        "description": "Target item ID, name, tool number, or 0-based index."
                    },
                    "index": {
                        "type": "integer",
                        "minimum": 0,
                        "description": "Optional explicit 0-based item index."
                    },
                    "tab": {
                        "type": "string",
                        "description": "Optional sub-tab ('wcs'|'stock'|'fixtures'|'rotary'|'heights' for setup; 'tool'|'geometry'|'heights'|'passes'|'linking' for operation)."
                    }
                },
                "required": ["kind"],
                "additionalProperties": false
            }),
            annotations: ui_edit,
        },
        ToolDefinition {
            name: "gui_capture_viewport".to_string(),
            description: "Render the current live 3D CAD/CAM viewport offscreen via wgpu and return a base64 PNG image content block alongside camera and dimension metadata.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "width": {
                        "type": "integer",
                        "minimum": 64,
                        "maximum": 1920,
                        "description": "Output image width in pixels (default 800, clamped 64..=1920)."
                    },
                    "height": {
                        "type": "integer",
                        "minimum": 64,
                        "maximum": 1080,
                        "description": "Output image height in pixels (default 600, clamped 64..=1080)."
                    }
                },
                "additionalProperties": false
            }),
            annotations: ro,
        },
        ToolDefinition {
            name: "gui_undo_redo".to_string(),
            description: "Invoke atomic Undo or Redo against the live desktop GUI UndoHistory stack and return updated history depths and dirty status.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "action": {
                        "type": "string",
                        "enum": ["undo", "redo"],
                        "description": "History action to perform ('undo' or 'redo')."
                    }
                },
                "required": ["action"],
                "additionalProperties": false
            }),
            annotations: doc_edit,
        },
    ]
}

/// Static resource metadata for `chipcutter://gui/state`.
#[must_use]
pub fn gui_state_resource_definition() -> ResourceDefinition {
    ResourceDefinition {
        uri: URI_GUI_STATE.to_string(),
        name: "Live Desktop GUI Session State".to_string(),
        description: "Live JSON snapshot of the open ChipCutter desktop workspace (project path, dirty flag, active setup/inspector focus, camera pose, visibility toggles, simulation state, and undo/redo depths).".to_string(),
        mime_type: "application/json".to_string(),
    }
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

/// [`McpBackend`] implementation running on the background `chip-mcp` HTTP thread,
/// marshaling every tool/resource request safely onto the main `egui` UI thread.
pub struct GuiMcpBackend {
    req_tx: Sender<GuiMcpEnvelope>,
    egui_ctx: egui::Context,
    telemetry: Arc<Mutex<GuiMcpTelemetry>>,
}

impl GuiMcpBackend {
    fn new(
        req_tx: Sender<GuiMcpEnvelope>,
        egui_ctx: egui::Context,
        telemetry: Arc<Mutex<GuiMcpTelemetry>>,
    ) -> Self {
        Self {
            req_tx,
            egui_ctx,
            telemetry,
        }
    }

    fn record_tool_activity(&self, tool_name: &str, ok: bool, elapsed_ms: u64) {
        if let Ok(mut guard) = self.telemetry.lock() {
            guard.total_calls = guard.total_calls.saturating_add(1);
            let seq = guard.total_calls;
            guard.recent_calls.push_front(GuiMcpActivityEntry {
                seq,
                tool_name: tool_name.to_string(),
                ok,
                elapsed_ms,
            });
            while guard.recent_calls.len() > MAX_RECENT_MCP_CALLS {
                guard.recent_calls.pop_back();
            }
        }
    }

    fn dispatch_to_ui(
        &self,
        request: GuiMcpRequest,
        timeout: Duration,
    ) -> Result<GuiMcpResponse, McpError> {
        let (reply_tx, reply_rx) = bounded(1);
        let env = GuiMcpEnvelope { request, reply_tx };
        match self.req_tx.try_send(env) {
            Ok(()) => {}
            Err(TrySendError::Full(_)) => {
                return Err(McpError::Internal(
                    "GUI MCP request queue is busy; retry shortly".to_string(),
                ));
            }
            Err(TrySendError::Disconnected(_)) => {
                return Err(McpError::Internal(
                    "ChipCutter desktop GUI session is closed".to_string(),
                ));
            }
        }
        self.egui_ctx.request_repaint();
        reply_rx.recv_timeout(timeout).map_err(|err| {
            McpError::Internal(format!(
                "timed out waiting for ChipCutter UI thread response: {err}"
            ))
        })
    }
}

impl McpBackend for GuiMcpBackend {
    fn capabilities(&self) -> BackendCapabilities {
        BackendCapabilities {
            tools: true,
            resources: true,
            prompts: true,
            allow_write: true,
            embedded_gui: true,
        }
    }

    fn list_tools(&self) -> Vec<ToolDefinition> {
        let mut tools = core_tool_definitions();
        tools.extend(gui_tool_definitions());
        tools
    }

    fn call_tool(&mut self, name: &str, args: Value) -> Result<CallToolResult, McpError> {
        let t0 = Instant::now();
        let timeout = if matches!(
            name,
            "generate"
                | "simulate"
                | "build_gcode"
                | "cad_import_mesh"
                | "cad_import_2d"
                | "project_open"
                | "samples_manage"
                | "gui_capture_viewport"
        ) {
            HEAVY_UI_TIMEOUT
        } else {
            FAST_UI_TIMEOUT
        };

        let result = match self.dispatch_to_ui(
            GuiMcpRequest::CallTool {
                name: name.to_string(),
                args,
            },
            timeout,
        ) {
            Ok(GuiMcpResponse::Tool(r)) => r,
            Ok(GuiMcpResponse::Resource(_)) => Err(McpError::Internal(
                "unexpected resource response for tool call".to_string(),
            )),
            Err(e) => Err(e),
        };

        let ok = matches!(&result, Ok(r) if !r.is_error);
        let elapsed_ms = u64::try_from(t0.elapsed().as_millis()).unwrap_or(u64::MAX);
        self.record_tool_activity(name, ok, elapsed_ms);
        result
    }

    fn list_resources(&self) -> Vec<ResourceDefinition> {
        let mut res = core_static_resources();
        res.push(gui_state_resource_definition());
        res
    }

    fn list_resource_templates(&self) -> Vec<ResourceTemplate> {
        core_resource_templates()
    }

    fn read_resource(&mut self, uri: &str) -> Result<ResourceContent, McpError> {
        match self.dispatch_to_ui(
            GuiMcpRequest::ReadResource {
                uri: uri.to_string(),
            },
            FAST_UI_TIMEOUT,
        )? {
            GuiMcpResponse::Resource(r) => r,
            GuiMcpResponse::Tool(_) => Err(McpError::Internal(
                "unexpected tool response for resource read".to_string(),
            )),
        }
    }

    fn list_prompts(&self) -> Vec<PromptDefinition> {
        core_prompt_definitions()
    }

    fn get_prompt(&self, name: &str, args: Value) -> Result<Vec<PromptMessage>, McpError> {
        render_core_prompt(name, &args)
    }
}

/// Live handle to the running embedded HTTP MCP server owned by [`ChipCutterApp`].
pub(crate) struct GuiMcpHandle {
    http_handle: HttpServerHandle,
    req_rx: Receiver<GuiMcpEnvelope>,
    active_config: HttpServerConfig,
}

impl GuiMcpHandle {
    pub(crate) fn bound_addr(&self) -> SocketAddr {
        self.http_handle.bound_addr()
    }

    pub(crate) fn shutdown(&mut self) {
        self.http_handle.shutdown();
    }
}

/// Pending asynchronous MCP job parked across frames while background workers execute.
pub(crate) enum PendingMcpJob {
    Generate {
        reply_tx: Sender<GuiMcpResponse>,
        setup_filter: Option<String>,
        op_filter: Option<String>,
        emit_cl_path: Option<String>,
    },
    SimulateAfterGenerate {
        reply_tx: Sender<GuiMcpResponse>,
        setup_idx: usize,
        export_stock_stl: Option<String>,
        report_path: Option<String>,
    },
    Simulate {
        reply_tx: Sender<GuiMcpResponse>,
        setup_idx: usize,
        export_stock_stl: Option<String>,
        report_path: Option<String>,
    },
    BackgroundResult {
        reply_tx: Sender<GuiMcpResponse>,
        result_rx: Receiver<Result<CallToolResult, McpError>>,
    },
}

/// Embedded MCP runtime state owned by [`ChipCutterApp`].
pub(crate) struct GuiMcpRuntime {
    pub handle: Option<GuiMcpHandle>,
    pub telemetry: Arc<Mutex<GuiMcpTelemetry>>,
    pub launch_override: Option<McpLaunchOverride>,
    pub pending_jobs: Vec<PendingMcpJob>,
    pub temp_extract_guard: Option<TempExtractGuard>,
}

impl Default for GuiMcpRuntime {
    fn default() -> Self {
        Self {
            handle: None,
            telemetry: Arc::new(Mutex::new(GuiMcpTelemetry::default())),
            launch_override: None,
            pending_jobs: Vec::new(),
            temp_extract_guard: None,
        }
    }
}

impl Drop for GuiMcpRuntime {
    fn drop(&mut self) {
        if let Some(mut handle) = self.handle.take() {
            handle.shutdown();
        }
        self.pending_jobs.clear();
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// ChipCutterApp MCP Lifecycle & Main-Thread Execution
// ─────────────────────────────────────────────────────────────────────────────

impl ChipCutterApp {
    /// Returns a cloned snapshot of live embedded MCP status, total calls, and recent activity.
    #[must_use]
    pub fn mcp_telemetry_snapshot(&self) -> GuiMcpTelemetry {
        self.mcp
            .telemetry
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    /// Returns `true` when the embedded desktop GUI MCP HTTP server is actively listening.
    #[must_use]
    pub fn is_mcp_server_running(&self) -> bool {
        self.mcp.handle.is_some()
    }

    /// Returns the actual bound TCP socket address when the embedded MCP server is running.
    #[must_use]
    pub fn mcp_bound_addr(&self) -> Option<SocketAddr> {
        self.mcp.handle.as_ref().map(GuiMcpHandle::bound_addr)
    }

    /// Returns the active CLI launch override if the app was started with `--mcp-*` flags.
    #[must_use]
    pub fn mcp_launch_override(&self) -> Option<&McpLaunchOverride> {
        self.mcp.launch_override.as_ref()
    }

    /// Stops the embedded desktop GUI MCP HTTP server if running.
    pub fn stop_embedded_mcp_server(&mut self) {
        if let Some(mut handle) = self.mcp.handle.take() {
            handle.shutdown();
            self.logs
                .push("Stopped embedded MCP HTTP server.".to_string());
        }
        self.mcp.pending_jobs.clear();
        if let Ok(mut guard) = self.mcp.telemetry.lock() {
            guard.status = GuiMcpStatus::Stopped;
        }
    }

    /// Validates `config`, stops any previous listener, and starts the embedded desktop GUI MCP
    /// Streamable HTTP server bound to `config.host:config.port`.
    pub fn start_embedded_mcp_server(
        &mut self,
        ctx: &egui::Context,
        config: HttpServerConfig,
    ) -> Result<SocketAddr, String> {
        // Validate BEFORE touching any running listener so an invalid config never silently kills a valid server.
        let validated = match config.validate() {
            Ok(v) => v,
            Err(err) => {
                let msg = err.to_string();
                if let Ok(mut guard) = self.mcp.telemetry.lock() {
                    guard.status = GuiMcpStatus::Error(msg.clone());
                }
                self.logs
                    .push(format!("[MCP] Security validation error: {msg}"));
                return Err(msg);
            }
        };

        self.stop_embedded_mcp_server();

        let (req_tx, req_rx) = bounded(MCP_REQUEST_QUEUE_CAPACITY);
        let backend = GuiMcpBackend::new(req_tx, ctx.clone(), Arc::clone(&self.mcp.telemetry));
        let server = McpServer::new(backend);

        match start_http_server(server, config.clone()) {
            Ok(http_handle) => {
                let bound_addr = http_handle.bound_addr();
                let endpoint_url = http_handle.endpoint_url();
                let requires_bearer_auth = validated.auth_token.is_some();
                let is_network_bind = matches!(validated.scope, BindScope::Network);
                if let Ok(mut guard) = self.mcp.telemetry.lock() {
                    guard.status = GuiMcpStatus::Running {
                        bound_addr,
                        endpoint_url: endpoint_url.clone(),
                        requires_bearer_auth,
                        is_network_bind,
                    };
                }
                self.logs.push(format!(
                    "[MCP] Embedded GUI MCP server listening on {endpoint_url}{}",
                    if requires_bearer_auth {
                        " (Bearer auth required)"
                    } else {
                        " (Loopback only)"
                    }
                ));
                self.mcp.handle = Some(GuiMcpHandle {
                    http_handle,
                    req_rx,
                    active_config: config,
                });
                Ok(bound_addr)
            }
            Err(err) => {
                let msg = err.to_string();
                if let Ok(mut guard) = self.mcp.telemetry.lock() {
                    guard.status = GuiMcpStatus::Error(msg.clone());
                }
                self.logs
                    .push(format!("[MCP] Failed to start server: {msg}"));
                Err(msg)
            }
        }
    }

    /// Applies the current `self.session.prefs` MCP settings (starting, restarting, or stopping
    /// the embedded HTTP listener).
    pub fn apply_mcp_settings_from_prefs(&mut self, ctx: &egui::Context) -> Result<(), String> {
        if !self.session.prefs.mcp_enabled {
            self.stop_embedded_mcp_server();
            return Ok(());
        }
        let cfg = HttpServerConfig {
            host: self.session.prefs.mcp_bind_host.clone(),
            port: self.session.prefs.mcp_port,
            auth_token: self
                .session
                .prefs
                .mcp_auth_token
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string),
            ..HttpServerConfig::default()
        };
        if let Some(existing) = &self.mcp.handle
            && existing.active_config == cfg
        {
            return Ok(());
        }
        self.start_embedded_mcp_server(ctx, cfg).map(|_| ())
    }

    /// Headless test helper that advances background workers, drains pending MCP requests, and
    /// synchronizes viewport scene state in a single step.
    pub fn step_mcp_headless(&mut self, ctx: &egui::Context) {
        self.poll_background_jobs(ctx);
        self.poll_mcp_requests(ctx);
        self.sync_loaded_model_transform();
        self.sync_viewport_scene_state();
    }

    /// Main-thread MCP pump invoked on every `eframe::App::ui()` frame.
    ///
    /// Drains pending background MCP jobs (`generate`, `simulate`) and services any inbound
    /// [`GuiMcpEnvelope`] requests strictly on the UI thread.
    pub fn poll_mcp_requests(&mut self, ctx: &egui::Context) {
        // 1. Progress any in-flight non-blocking MCP jobs first.
        self.poll_pending_mcp_jobs(ctx);

        // 2. Drain inbound envelopes from the HTTP worker thread without holding a borrow on `self.mcp.handle`.
        let envelopes: Vec<GuiMcpEnvelope> = if let Some(handle) = &self.mcp.handle {
            let mut batch = Vec::new();
            while let Ok(env) = handle.req_rx.try_recv() {
                batch.push(env);
            }
            batch
        } else {
            return;
        };

        for env in envelopes {
            match env.request {
                GuiMcpRequest::CallTool { name, args } => {
                    self.handle_mcp_tool_on_ui_thread(ctx, &name, args, env.reply_tx);
                }
                GuiMcpRequest::ReadResource { uri } => {
                    let resp = self.handle_mcp_resource_on_ui_thread(&uri);
                    let _ = env.reply_tx.send(GuiMcpResponse::Resource(resp));
                }
            }
        }
    }

    fn poll_pending_mcp_jobs(&mut self, ctx: &egui::Context) {
        if self.mcp.pending_jobs.is_empty() {
            return;
        }
        let pending = std::mem::take(&mut self.mcp.pending_jobs);
        let mut still_pending = Vec::new();

        for job in pending {
            match job {
                PendingMcpJob::Generate {
                    reply_tx,
                    setup_filter,
                    op_filter,
                    emit_cl_path,
                } => {
                    if self.workers.dispatcher.is_busy() {
                        still_pending.push(PendingMcpJob::Generate {
                            reply_tx,
                            setup_filter,
                            op_filter,
                            emit_cl_path,
                        });
                    } else {
                        self.sync_viewport_scene_state();
                        ctx.request_repaint();
                        let res = self.build_generate_mcp_response(
                            setup_filter.as_deref(),
                            op_filter.as_deref(),
                            emit_cl_path.as_deref(),
                        );
                        let _ = reply_tx.send(GuiMcpResponse::Tool(res));
                    }
                }
                PendingMcpJob::SimulateAfterGenerate {
                    reply_tx,
                    setup_idx,
                    export_stock_stl,
                    report_path,
                } => {
                    if self.workers.dispatcher.is_busy() {
                        still_pending.push(PendingMcpJob::SimulateAfterGenerate {
                            reply_tx,
                            setup_idx,
                            export_stock_stl,
                            report_path,
                        });
                    } else {
                        let gen_errors = self.collect_setup_op_errors(setup_idx);
                        if !gen_errors.is_empty() {
                            let _ = reply_tx.send(GuiMcpResponse::Tool(Ok(CallToolResult::error(
                                format!(
                                    "toolpath generation failed before simulation: {gen_errors:?}"
                                ),
                            ))));
                        } else {
                            self.selection.active_setup_idx = setup_idx;
                            self.trigger_active_setup_simulation(ctx);
                            still_pending.push(PendingMcpJob::Simulate {
                                reply_tx,
                                setup_idx,
                                export_stock_stl,
                                report_path,
                            });
                        }
                    }
                }
                PendingMcpJob::Simulate {
                    reply_tx,
                    setup_idx,
                    export_stock_stl,
                    report_path,
                } => {
                    if self.sim_panel.is_busy() {
                        still_pending.push(PendingMcpJob::Simulate {
                            reply_tx,
                            setup_idx,
                            export_stock_stl,
                            report_path,
                        });
                    } else {
                        self.sync_viewport_scene_state();
                        ctx.request_repaint();
                        let res = self.build_simulate_mcp_response(
                            setup_idx,
                            export_stock_stl.as_deref(),
                            report_path.as_deref(),
                        );
                        let _ = reply_tx.send(GuiMcpResponse::Tool(res));
                    }
                }
                PendingMcpJob::BackgroundResult {
                    reply_tx,
                    result_rx,
                } => match result_rx.try_recv() {
                    Ok(res) => {
                        let _ = reply_tx.send(GuiMcpResponse::Tool(res));
                    }
                    Err(crossbeam_channel::TryRecvError::Empty) => {
                        still_pending.push(PendingMcpJob::BackgroundResult {
                            reply_tx,
                            result_rx,
                        });
                    }
                    Err(crossbeam_channel::TryRecvError::Disconnected) => {
                        let _ = reply_tx.send(GuiMcpResponse::Tool(Err(McpError::Internal(
                            "background MCP worker terminated unexpectedly".to_string(),
                        ))));
                    }
                },
            }
        }

        self.mcp.pending_jobs = still_pending;
        if !self.mcp.pending_jobs.is_empty() {
            ctx.request_repaint();
        }
    }

    fn handle_mcp_resource_on_ui_thread(&mut self, uri: &str) -> Result<ResourceContent, McpError> {
        if uri == URI_GUI_STATE {
            let state = self.build_gui_session_state_json();
            return ResourceContent::json(URI_GUI_STATE, &state);
        }
        let assets = self.snapshot_mcp_cad_assets();
        let mcp_ctx = self.build_mcp_session_context();
        McpSessionExecutor::read_resource(&self.project, &assets, &mcp_ctx, uri)
    }

    fn handle_mcp_tool_on_ui_thread(
        &mut self,
        ctx: &egui::Context,
        name: &str,
        args: Value,
        reply_tx: Sender<GuiMcpResponse>,
    ) {
        // 1. Live Desktop GUI Extension Tools (6 tools)
        match name {
            "gui_get_session_state" => {
                let payload = self.build_gui_session_state_json();
                let _ = reply_tx.send(GuiMcpResponse::Tool(CallToolResult::json(&payload)));
                return;
            }
            "gui_set_camera" => {
                let res = self.exec_gui_set_camera(ctx, &args);
                let _ = reply_tx.send(GuiMcpResponse::Tool(res));
                return;
            }
            "gui_set_visibility" => {
                let res = self.exec_gui_set_visibility(ctx, &args);
                let _ = reply_tx.send(GuiMcpResponse::Tool(res));
                return;
            }
            "gui_focus_item" => {
                let res = self.exec_gui_focus_item(ctx, &args);
                let _ = reply_tx.send(GuiMcpResponse::Tool(res));
                return;
            }
            "gui_capture_viewport" => {
                let res = self.exec_gui_capture_viewport(&args);
                let _ = reply_tx.send(GuiMcpResponse::Tool(res));
                return;
            }
            "gui_undo_redo" => {
                let res = self.exec_gui_undo_redo(ctx, &args);
                let _ = reply_tx.send(GuiMcpResponse::Tool(res));
                return;
            }
            // 2. Non-blocking heavy pipeline tools (`generate` & `simulate`)
            "generate" => {
                self.dispatch_mcp_generate(ctx, &args, reply_tx);
                return;
            }
            "simulate" => {
                self.dispatch_mcp_simulate(ctx, &args, reply_tx);
                return;
            }
            _ => {}
        }

        // 3. Shared Core CAM Tools (delegated to `chip_mcp::McpSessionExecutor`)
        let res = self.exec_core_cam_tool(ctx, name, args);
        let _ = reply_tx.send(GuiMcpResponse::Tool(res));
    }

    fn exec_core_cam_tool(
        &mut self,
        ctx: &egui::Context,
        name: &str,
        args: Value,
    ) -> Result<CallToolResult, McpError> {
        let is_project_replacement = matches!(name, "project_new" | "project_open")
            || (name == "samples_manage"
                && args
                    .get("action")
                    .and_then(Value::as_str)
                    .is_some_and(|a| a.trim().eq_ignore_ascii_case("load")));
        let might_mutate = is_project_replacement || tool_requires_write(name, &args);
        let before_snapshot = might_mutate.then(|| self.project.clone());

        let mut assets = self.snapshot_mcp_cad_assets();
        let before_cad_rev = assets.cad_revision;
        let before_fixture_keys: Vec<String> = assets.fixture_cads.keys().cloned().collect();
        let mut mcp_ctx = self.build_mcp_session_context();

        let result = McpSessionExecutor::execute_tool(
            &mut self.project,
            &mut assets,
            &mut self.toolpath_cache,
            &mut mcp_ctx,
            &mut self.mcp.temp_extract_guard,
            name,
            args,
        )?;

        if result.is_error {
            // Roll back any partial in-memory edits if the core executor reported an error.
            if let Some(before) = before_snapshot {
                self.project = before;
            }
            return Ok(result);
        }

        let project_changed = before_snapshot
            .as_ref()
            .is_some_and(|before| *before != self.project);

        if is_project_replacement {
            self.clear_bundle_extract_dir();
            self.session.project_file_path = mcp_ctx.project_path;
            self.history.clear();
            self.session.clean_undo_len = Some(0);
            self.install_mcp_cad_assets(assets, true);
            self.selection.active_setup_idx = 0;
            self.selection.inspector_focus = if self.project.setups.is_empty() {
                InspectorFocus::Project
            } else {
                InspectorFocus::Setup { setup_idx: 0 }
            };
            self.sim_panel.cancel_in_flight();
            self.sim_panel.active_result = None;
            self.sync_active_machine_tools();
            self.invalidate_headless_preview_caches();
            self.refresh_dependent_expressions();
            self.fit_scene_to_viewport();
            self.sync_viewport_scene_state();
            ctx.request_repaint();
            return Ok(result);
        }

        if name == "project_save" {
            if mcp_ctx.project_path.is_some() {
                self.session.project_file_path = mcp_ctx.project_path;
            }
            self.session.clean_undo_len = Some(self.history.undo_len());
            return Ok(result);
        }

        if project_changed {
            if let Some(before) = before_snapshot {
                self.history
                    .record_before_edit(format!("MCP: {name}"), None, &before);
            }
            // Propagate Dirty flags to any affected & downstream Rest Machining operations.
            self.propagate_dirty_after_mcp_mutation(name);
            let cad_changed = assets.cad_revision != before_cad_rev
                || assets.fixture_cads.keys().cloned().collect::<Vec<_>>() != before_fixture_keys;
            if cad_changed {
                self.install_mcp_cad_assets(assets, false);
            }
            self.clamp_selection_bounds();
            self.sync_active_machine_tools();
            self.sync_loaded_model_transform();
            self.invalidate_headless_preview_caches();
            self.refresh_dependent_expressions();
            self.sync_viewport_scene_state();
            ctx.request_repaint();
        } else if assets.cad_revision != before_cad_rev {
            self.install_mcp_cad_assets(assets, false);
            self.invalidate_headless_preview_caches();
            self.sync_viewport_scene_state();
            ctx.request_repaint();
        }

        Ok(result)
    }

    fn propagate_dirty_after_mcp_mutation(&mut self, tool_name: &str) {
        if let Some((_, cad_rev)) = self.effective_cad_arc() {
            self.workers
                .dispatcher
                .cancel_stale_jobs(&self.project, cad_rev);
            let inflight = self.workers.dispatcher.in_flight_ids();
            self.toolpath_cache
                .reconcile_project_statuses(&mut self.project, cad_rev, &inflight);
        }
        // Setup/workholding/sketch/model changes mark all operations in affected setups dirty + downstream Rest ops.
        if matches!(
            tool_name,
            "setup_set_wcs"
                | "setup_set_stock"
                | "setup_set_model_pose"
                | "setup_set_rotary"
                | "workholding_add"
                | "workholding_remove"
                | "workholding_wizard"
                | "keepout_manage"
                | "sketch_manage"
                | "project_models"
                | "project_swap_machine"
                | "tools_manage"
        ) {
            for setup in &mut self.project.setups {
                let indices: Vec<usize> = (0..setup.operations.len()).collect();
                mark_ops_dirty_with_rest(setup, &indices);
            }
        }
    }

    fn clamp_selection_bounds(&mut self) {
        if self.project.setups.is_empty() {
            self.selection.active_setup_idx = 0;
            self.selection.inspector_focus = InspectorFocus::Project;
            return;
        }
        if self.selection.active_setup_idx >= self.project.setups.len() {
            self.selection.active_setup_idx = self.project.setups.len() - 1;
        }
        match self.selection.inspector_focus {
            InspectorFocus::Setup { setup_idx } if setup_idx >= self.project.setups.len() => {
                self.selection.inspector_focus = InspectorFocus::Setup {
                    setup_idx: self.selection.active_setup_idx,
                };
            }
            InspectorFocus::Operation { setup_idx, op_idx } => {
                let valid = self
                    .project
                    .setups
                    .get(setup_idx)
                    .is_some_and(|s| op_idx < s.operations.len());
                if !valid {
                    self.selection.inspector_focus = InspectorFocus::Setup {
                        setup_idx: self.selection.active_setup_idx,
                    };
                }
            }
            InspectorFocus::Sketch { sketch_idx } if sketch_idx >= self.project.sketches.len() => {
                self.selection.inspector_focus = InspectorFocus::Setup {
                    setup_idx: self.selection.active_setup_idx,
                };
            }
            InspectorFocus::Model { model_idx } if model_idx >= self.project.models.len() => {
                self.selection.inspector_focus = InspectorFocus::Setup {
                    setup_idx: self.selection.active_setup_idx,
                };
            }
            InspectorFocus::KeepOutRegion { region_idx }
                if region_idx >= self.project.avoid_regions.len() =>
            {
                self.selection.inspector_focus = InspectorFocus::Setup {
                    setup_idx: self.selection.active_setup_idx,
                };
            }
            InspectorFocus::ProjectTool { tool_idx } if tool_idx >= self.project.tools.len() => {
                self.selection.inspector_focus = InspectorFocus::Setup {
                    setup_idx: self.selection.active_setup_idx,
                };
            }
            _ => {}
        }
    }

    fn snapshot_mcp_cad_assets(&self) -> LoadedCadAssets {
        let (primary_cad, cad_revision) = if let Some(m) = &self.assets.model {
            ((*m.doc).clone(), m.revision)
        } else {
            (CadDocument::empty(), 0)
        };
        let fixture_cads: BTreeMap<String, CadDocument> = self
            .assets
            .fixture_models
            .iter()
            .map(|(k, v)| (k.clone(), (**v).clone()))
            .collect();
        LoadedCadAssets {
            primary_cad,
            cad_revision,
            fixture_cads,
        }
    }

    fn install_mcp_cad_assets(&mut self, assets: LoadedCadAssets, clear_if_empty: bool) {
        let has_geom = !assets.primary_cad.bodies.is_empty()
            || !assets.primary_cad.meshes.is_empty()
            || !assets.primary_cad.faces.is_empty();
        if has_geom {
            let doc_arc = Arc::new(assets.primary_cad);
            let picker = CadPicker::build(&doc_arc);
            let topo = TopologyGraph::build(&doc_arc);
            let rev = self.assets.next_revision;
            self.assets.next_revision = self.assets.next_revision.saturating_add(1);
            let applied_transform = self
                .project
                .primary_part_model()
                .map(|m| m.transform)
                .unwrap_or(chip_cad::ModelTransform::IDENTITY);
            let applied_unit_override = self
                .project
                .primary_part_model()
                .and_then(|m| m.unit_override);
            self.assets.model = Some(LoadedModelState {
                raw_doc: Arc::clone(&doc_arc),
                applied_transform,
                applied_unit_override,
                doc: doc_arc,
                picker,
                topo,
                raw_step_bytes: Vec::new(),
                source_path: None,
                revision: rev,
            });
        } else if clear_if_empty {
            self.assets.model = None;
        }

        self.assets.fixture_models.clear();
        for (id, doc) in assets.fixture_cads {
            self.assets.fixture_models.insert(id, Arc::new(doc));
        }
        self.assets.fixture_models_revision = self.assets.fixture_models_revision.wrapping_add(1);
    }

    fn build_mcp_session_context(&self) -> McpSessionContext {
        let project_dir = self.active_project_dir().map(|p| {
            if p.as_os_str().is_empty() {
                PathBuf::from(".")
            } else {
                p.to_path_buf()
            }
        });
        McpSessionContext {
            project_path: self.session.project_file_path.clone(),
            project_dir,
            config_dir: None,
            allow_write: true,
        }
    }

    // ─────────────────────────────────────────────────────────────────────────
    // Non-blocking `generate` and `simulate` MCP dispatch
    // ─────────────────────────────────────────────────────────────────────────

    fn dispatch_mcp_generate(
        &mut self,
        ctx: &egui::Context,
        args: &Value,
        reply_tx: Sender<GuiMcpResponse>,
    ) {
        if self.effective_cad_arc().is_none() {
            let _ = reply_tx.send(GuiMcpResponse::Tool(Ok(CallToolResult::error(
                "Cannot generate toolpaths: load a STEP model or 2D Sketch first.",
            ))));
            return;
        }

        let setup_filter = json_str(args, "setup").map(str::to_string);
        let op_filter = json_str(args, "op").map(str::to_string);
        let emit_cl_path = json_str(args, "emit_cl_path").map(str::to_string);

        let only_setup_idx = match setup_filter.as_deref() {
            Some(sf) => match resolve_setup_idx(&self.project, Some(sf)) {
                Ok(si) => Some(si),
                Err(e) => {
                    let _ = reply_tx.send(GuiMcpResponse::Tool(Ok(CallToolResult::error(e))));
                    return;
                }
            },
            None => None,
        };

        let resolved_op_id = if let Some(of) = op_filter.as_deref() {
            match resolve_op_id_in_project(&self.project, of, only_setup_idx) {
                Ok((si, op_id)) => Some((si, op_id)),
                Err(e) => {
                    let _ = reply_tx.send(GuiMcpResponse::Tool(Ok(CallToolResult::error(e))));
                    return;
                }
            }
        } else {
            None
        };

        self.overlay_prefs.auto_sim_after_gen = false;
        if let Some((si, op_id)) = resolved_op_id {
            self.trigger_generate_dirty(Some(si), Some(&op_id));
        } else {
            self.trigger_generate_dirty(only_setup_idx, None);
        }

        if self.workers.dispatcher.is_busy() {
            self.mcp.pending_jobs.push(PendingMcpJob::Generate {
                reply_tx,
                setup_filter,
                op_filter,
                emit_cl_path,
            });
            ctx.request_repaint();
        } else {
            self.sync_viewport_scene_state();
            let res = self.build_generate_mcp_response(
                setup_filter.as_deref(),
                op_filter.as_deref(),
                emit_cl_path.as_deref(),
            );
            let _ = reply_tx.send(GuiMcpResponse::Tool(res));
        }
    }

    fn build_generate_mcp_response(
        &self,
        setup_filter: Option<&str>,
        op_filter: Option<&str>,
        emit_cl_path: Option<&str>,
    ) -> Result<CallToolResult, McpError> {
        let Some((_, cad_rev)) = self.effective_cad_arc() else {
            return Ok(CallToolResult::error("no CAD model or sketch loaded"));
        };

        let mut ops_out = Vec::new();
        let mut cl_ops = BTreeMap::new();
        let mut errors = Vec::new();
        let mut generated_count = 0usize;
        let mut total_est_sec = 0.0_f64;

        for (si, setup) in self.project.setups.iter().enumerate() {
            if let Some(sf) = setup_filter
                && !setup_matches(setup, si, sf)
            {
                continue;
            }
            for (oi, op) in setup.operations.iter().enumerate() {
                if let Some(of) = op_filter
                    && !op.id.eq_ignore_ascii_case(of)
                    && !op.name.eq_ignore_ascii_case(of)
                {
                    continue;
                }
                if op.suppressed {
                    continue;
                }
                if let OperationStatus::Error { message } = &op.runtime_status {
                    errors.push(format!("{}/{}: {message}", setup.id, op.id));
                }
                if let Some((_, tp)) =
                    self.toolpath_cache
                        .get_for_operation(&self.project, si, oi, cad_rev)
                {
                    generated_count += 1;
                    total_est_sec += tp.stats.total_est_time_sec;
                    ops_out.push(json!({
                        "setup_id": setup.id,
                        "op_id": op.id,
                        "op_name": op.name,
                        "segment_count": tp.segments_wcs.len(),
                        "cutting_distance_mm": tp.stats.cutting_distance_mm,
                        "rapid_distance_mm": tp.stats.rapid_distance_mm,
                        "est_time_sec": tp.stats.total_est_time_sec,
                        "warnings": tp.warnings,
                    }));
                    if emit_cl_path.is_some() {
                        cl_ops.insert(
                            format!("{}/{}", setup.id, op.id),
                            json!({
                                "setup_id": setup.id,
                                "op_id": op.id,
                                "toolpath": tp.as_ref(),
                            }),
                        );
                    }
                }
            }
        }

        let emitted_cl = if let Some(emit_path) = emit_cl_path {
            let p = PathBuf::from(emit_path);
            if let Some(parent) = p.parent().filter(|d| !d.as_os_str().is_empty())
                && let Err(e) = std::fs::create_dir_all(parent)
            {
                return Ok(CallToolResult::error(format!(
                    "failed to create directory: {e}"
                )));
            }
            let bundle = json!({
                "schema_version": 1,
                "project_name": self.project.project_name,
                "operations": cl_ops,
            });
            let text = serde_json::to_string_pretty(&bundle)
                .map_err(|e| McpError::Internal(e.to_string()))?;
            if let Err(e) = std::fs::write(&p, text) {
                return Ok(CallToolResult::error(format!(
                    "failed to write CL bundle '{}': {e}",
                    p.display()
                )));
            }
            Some(p.display().to_string())
        } else {
            None
        };

        CallToolResult::json(&json!({
            "project_name": self.project.project_name,
            "passed": errors.is_empty(),
            "generated_count": generated_count,
            "error_count": errors.len(),
            "errors": errors,
            "total_est_time_sec": total_est_sec,
            "emitted_cl_path": emitted_cl,
            "operations": ops_out,
        }))
    }

    fn dispatch_mcp_simulate(
        &mut self,
        ctx: &egui::Context,
        args: &Value,
        reply_tx: Sender<GuiMcpResponse>,
    ) {
        if self.effective_cad_arc().is_none() {
            let _ = reply_tx.send(GuiMcpResponse::Tool(Ok(CallToolResult::error(
                "Cannot simulate: load a STEP model or 2D Sketch first.",
            ))));
            return;
        }

        let all_setups = args
            .get("all_setups")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if all_setups {
            // Run multi-setup simulation on a dedicated background worker thread so the UI never freezes.
            let mut project_clone = self.project.clone();
            let mut assets_clone = self.snapshot_mcp_cad_assets();
            let mut cache_clone = self.toolpath_cache.clone();
            let mut mcp_ctx = self.build_mcp_session_context();
            let args_clone = args.clone();
            let egui_ctx = ctx.clone();
            let (res_tx, res_rx) = bounded(1);
            std::thread::spawn(move || {
                let mut guard = None;
                let res = McpSessionExecutor::execute_tool(
                    &mut project_clone,
                    &mut assets_clone,
                    &mut cache_clone,
                    &mut mcp_ctx,
                    &mut guard,
                    "simulate",
                    args_clone,
                );
                let _ = res_tx.send(res);
                egui_ctx.request_repaint();
            });
            self.mcp.pending_jobs.push(PendingMcpJob::BackgroundResult {
                reply_tx,
                result_rx: res_rx,
            });
            return;
        }

        let setup_idx = match resolve_setup_idx(&self.project, json_str(args, "setup")) {
            Ok(si) => si,
            Err(e) => {
                let _ = reply_tx.send(GuiMcpResponse::Tool(Ok(CallToolResult::error(e))));
                return;
            }
        };

        if let Some(eng) = json_str(args, "engine") {
            self.sim_panel.engine = match eng.to_ascii_lowercase().as_str() {
                "tri-dexel" | "tri_dexel" => SimEngineKind::TriDexel,
                _ => SimEngineKind::Heightmap,
            };
        }
        if let Some(res) = json_str(args, "resolution") {
            self.sim_panel.resolution = match res.to_ascii_lowercase().as_str() {
                "fine" => SimResolution::Fine,
                "ultra" => SimResolution::Ultra,
                _ => SimResolution::Standard,
            };
        }
        if let Some(bk) = json_str(args, "backend") {
            self.sim_panel.backend_choice = match bk.to_ascii_lowercase().as_str() {
                "auto" => SimComputeBackendChoice::Auto,
                "gpu" => SimComputeBackendChoice::Gpu,
                _ => SimComputeBackendChoice::Cpu,
            };
        }
        if let Some(gt) = args.get("gouge_tol_mm").and_then(Value::as_f64)
            && gt.is_finite()
        {
            self.sim_panel.verify_config.gouge_tol_mm = gt.max(1e-4);
        }

        let export_stock_stl = json_str(args, "export_stock_stl").map(str::to_string);
        let report_path = json_str(args, "report_path").map(str::to_string);

        // Ensure setup toolpaths are generated first via the non-blocking JobDispatcher.
        let needs_gen = self.project.setups[setup_idx]
            .operations
            .iter()
            .any(|o| !o.suppressed && !matches!(o.runtime_status, OperationStatus::Clean));
        self.overlay_prefs.auto_sim_after_gen = false;
        if needs_gen {
            self.trigger_generate_dirty(Some(setup_idx), None);
        }
        if self.workers.dispatcher.is_busy() {
            self.mcp
                .pending_jobs
                .push(PendingMcpJob::SimulateAfterGenerate {
                    reply_tx,
                    setup_idx,
                    export_stock_stl,
                    report_path,
                });
            ctx.request_repaint();
            return;
        }

        let gen_errors = self.collect_setup_op_errors(setup_idx);
        if !gen_errors.is_empty() {
            let _ = reply_tx.send(GuiMcpResponse::Tool(Ok(CallToolResult::error(format!(
                "toolpath generation failed before simulation: {gen_errors:?}"
            )))));
            return;
        }

        self.selection.active_setup_idx = setup_idx;
        self.trigger_active_setup_simulation(ctx);
        if self.sim_panel.is_busy() {
            self.mcp.pending_jobs.push(PendingMcpJob::Simulate {
                reply_tx,
                setup_idx,
                export_stock_stl,
                report_path,
            });
            ctx.request_repaint();
        } else {
            let res = self.build_simulate_mcp_response(
                setup_idx,
                export_stock_stl.as_deref(),
                report_path.as_deref(),
            );
            let _ = reply_tx.send(GuiMcpResponse::Tool(res));
        }
    }

    fn collect_setup_op_errors(&self, setup_idx: usize) -> Vec<String> {
        let Some(setup) = self.project.setups.get(setup_idx) else {
            return Vec::new();
        };
        setup
            .operations
            .iter()
            .filter_map(|op| match &op.runtime_status {
                OperationStatus::Error { message } if !op.suppressed => {
                    Some(format!("{}/{}: {message}", setup.id, op.id))
                }
                _ => None,
            })
            .collect()
    }

    fn build_simulate_mcp_response(
        &self,
        setup_idx: usize,
        export_stock_stl: Option<&str>,
        report_path: Option<&str>,
    ) -> Result<CallToolResult, McpError> {
        if let Some(err) = &self.sim_panel.last_error {
            return Ok(CallToolResult::error(err.clone()));
        }
        let Some(res) = &self.sim_panel.active_result else {
            return Ok(CallToolResult::error(
                "simulation completed without producing a result",
            ));
        };
        let setup = self
            .project
            .setups
            .get(setup_idx)
            .ok_or_else(|| McpError::Internal(format!("invalid setup index {setup_idx}")))?;

        let crit = res
            .diagnostics
            .iter()
            .filter(|d| d.severity == SimSeverity::CriticalError)
            .count();
        let warns = res
            .diagnostics
            .iter()
            .filter(|d| d.severity == SimSeverity::Warning)
            .count();

        let exported_stl = if let Some(stl_path) = export_stock_stl {
            let p = PathBuf::from(stl_path);
            let mesh = res.extract_stock_mesh_with_options(
                &res.final_stock,
                chip_sim::SimMeshOptions::new(chip_sim::SimStockColorMode::Metallic, false),
            );
            let mut tris = Vec::with_capacity(mesh.indices.len() / 3);
            for tri in mesh.indices.as_chunks::<3>().0 {
                let (Some(v0), Some(v1), Some(v2)) = (
                    mesh.vertices.get(tri[0] as usize),
                    mesh.vertices.get(tri[1] as usize),
                    mesh.vertices.get(tri[2] as usize),
                ) else {
                    continue;
                };
                tris.push([
                    DVec3::new(
                        f64::from(v0.pos_mm[0]),
                        f64::from(v0.pos_mm[1]),
                        f64::from(v0.pos_mm[2]),
                    ),
                    DVec3::new(
                        f64::from(v1.pos_mm[0]),
                        f64::from(v1.pos_mm[1]),
                        f64::from(v1.pos_mm[2]),
                    ),
                    DVec3::new(
                        f64::from(v2.pos_mm[0]),
                        f64::from(v2.pos_mm[1]),
                        f64::from(v2.pos_mm[2]),
                    ),
                ]);
            }
            let stl_bytes = chip_cad::encode_binary_stl("chipcutter_sim_stock", &tris);
            if let Err(e) = std::fs::write(&p, stl_bytes) {
                return Ok(CallToolResult::error(format!(
                    "failed to write STL '{}': {e}",
                    p.display()
                )));
            }
            Some(p.display().to_string())
        } else {
            None
        };

        let report = json!({
            "project_name": self.project.project_name,
            "passed": crit == 0,
            "setups": [{
                "setup_id": setup.id,
                "setup_name": setup.name,
                "engine": self.sim_panel.engine,
                "total_time_sec": res.timeline.total_time_sec,
                "initial_stock_volume_mm3": res.initial_stock_volume_mm3,
                "remaining_stock_volume_mm3": res.remaining_stock_volume_mm3,
                "critical_error_count": crit,
                "warning_count": warns,
                "diagnostics": res.diagnostics,
                "exported_stock_stl": exported_stl,
            }],
        });

        if let Some(rp) = report_path {
            let p = PathBuf::from(rp);
            let text = serde_json::to_string_pretty(&report)
                .map_err(|e| McpError::Internal(e.to_string()))?;
            if let Err(e) = std::fs::write(&p, text) {
                return Ok(CallToolResult::error(format!(
                    "failed to write simulation report '{}': {e}",
                    p.display()
                )));
            }
        }

        CallToolResult::json(&report)
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 6 Live Desktop GUI Extension Tools
    // ─────────────────────────────────────────────────────────────────────────

    pub(crate) fn build_gui_session_state_json(&self) -> Value {
        let active_setup = self.project.setups.get(self.selection.active_setup_idx);
        let (eye, _, _, _) = self.camera.basis();
        let total_sim_sec = self
            .sim_panel
            .active_result
            .as_ref()
            .map_or(0.0, |r| r.timeline.total_time_sec);
        let progress = if total_sim_sec > 1e-9 {
            (self.sim_panel.current_time_sec / total_sim_sec).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let diag_count = self
            .sim_panel
            .active_result
            .as_ref()
            .map_or(0, |r| r.diagnostics.len());

        json!({
            "project_path": self.session.project_file_path.as_ref().map(|p| p.display().to_string()),
            "project_name": self.project.project_name,
            "is_dirty": self.is_project_dirty(),
            "active_setup_idx": self.selection.active_setup_idx,
            "active_setup_id": active_setup.map(|s| s.id.as_str()),
            "inspector_focus": format_inspector_focus(&self.project, self.selection.inspector_focus),
            "setup_tab": format_setup_tab(self.selection.setup_tab),
            "op_tab": format_op_tab(self.selection.op_tab),
            "camera": {
                "eye_mm": [eye.x, eye.y, eye.z],
                "target_mm": [self.camera.target_mm.x, self.camera.target_mm.y, self.camera.target_mm.z],
                "distance_mm": self.camera.distance_mm,
                "yaw_rad": self.camera.yaw_rad,
                "pitch_rad": self.camera.pitch_rad,
                "orthographic": self.camera.projection.is_orthographic(),
            },
            "visibility": {
                "toolpaths": self.highlight.show_toolpaths,
                "rapids": self.highlight.show_rapids,
                "stock": self.highlight.show_stock,
                "fixtures": self.highlight.show_fixtures,
                "ghost_part": self.highlight.ghost_part,
                "sim_stock": self.sim_panel.show_machined_stock,
                "sim_cutter": self.sim_panel.show_cutter_assembly,
                "sim_heatmap": self.sim_panel.show_error_heatmap,
                "reach_heatmap": self.highlight.show_reach_heatmap,
                "z_planes": self.overlay_prefs.show_z_planes,
                "grid": self.highlight.show_grid,
            },
            "sim": {
                "engine": self.sim_panel.engine,
                "resolution": self.sim_panel.resolution,
                "show_simulation": self.sim_panel.show_simulation,
                "current_time_sec": self.sim_panel.current_time_sec,
                "total_time_sec": total_sim_sec,
                "progress": progress,
                "is_busy": self.sim_panel.is_busy(),
                "diagnostics_count": diag_count,
            },
            "history": {
                "undo_len": self.history.undo_len(),
                "redo_len": self.history.redo_len(),
            },
        })
    }

    fn exec_gui_set_camera(
        &mut self,
        ctx: &egui::Context,
        args: &Value,
    ) -> Result<CallToolResult, McpError> {
        if let Some(ortho) = args.get("orthographic").and_then(Value::as_bool)
            && ortho != self.camera.projection.is_orthographic()
        {
            self.camera.toggle_projection();
            self.session.prefs.orthographic = ortho;
        }

        if let Some(view_raw) = json_str(args, "view") {
            let norm = view_raw.trim().to_ascii_lowercase();
            if norm == "fit" {
                self.fit_scene_to_viewport();
            } else {
                let parsed = match CaptureView::parse(&norm) {
                    Ok(v) => v,
                    Err(e) => return Ok(CallToolResult::error(e)),
                };
                match parsed {
                    CaptureView::Standard(sv) => self.camera.set_standard_view(sv),
                    CaptureView::SetupTop => self.align_camera_to_active_setup(),
                    CaptureView::ActiveSketch => {
                        let sk_idx = match self.selection.inspector_focus {
                            InspectorFocus::Sketch { sketch_idx } => sketch_idx,
                            _ => 0,
                        };
                        self.align_camera_to_sketch(sk_idx);
                    }
                }
            }
        }

        let explicit_target = match parse_opt_vec3(args, "target_mm").and_then(|v| {
            if v.is_some() {
                Ok(v)
            } else {
                parse_opt_vec3(args, "target")
            }
        }) {
            Ok(v) => v,
            Err(e) => return Ok(CallToolResult::error(e)),
        };
        let explicit_eye = match parse_opt_vec3(args, "eye_mm").and_then(|v| {
            if v.is_some() {
                Ok(v)
            } else {
                parse_opt_vec3(args, "eye")
            }
        }) {
            Ok(v) => v,
            Err(e) => return Ok(CallToolResult::error(e)),
        };

        if let Some(t) = explicit_target {
            self.camera.target_mm = DVec3::new(t[0], t[1], t[2]);
        }
        if let Some(e) = explicit_eye {
            let eye = DVec3::new(e[0], e[1], e[2]);
            let offset = eye - self.camera.target_mm;
            let dist = offset.length();
            if !dist.is_finite() || dist < 1e-4 {
                return Ok(CallToolResult::error(
                    "eye_mm must be distinct from target_mm (distance > 1e-4 mm)",
                ));
            }
            let dir_local = self
                .camera
                .turntable_frame
                .world_to_local_dir(offset / dist)
                .normalize_or_zero();
            let prev_mode = self.camera.orbit_mode;
            self.camera.set_orbit_mode(OrbitMode::TurntableZUp);
            self.camera.distance_mm = dist.clamp(5.0, 1e6);
            self.camera.pitch_rad = dir_local.z.clamp(-1.0, 1.0).asin();
            self.camera.yaw_rad = dir_local.y.atan2(dir_local.x);
            if prev_mode == OrbitMode::FreeTrackball {
                self.camera.set_orbit_mode(OrbitMode::FreeTrackball);
            }
        }
        if let Some(dist) = args.get("distance_mm").and_then(Value::as_f64) {
            if !dist.is_finite() || dist <= 0.0 {
                return Ok(CallToolResult::error(
                    "distance_mm must be a positive finite number",
                ));
            }
            self.camera.distance_mm = dist.clamp(5.0, 1e6);
        }
        if args.get("fit").and_then(Value::as_bool).unwrap_or(false) {
            self.fit_scene_to_viewport();
        }

        self.sync_viewport_scene_state();
        ctx.request_repaint();

        let (eye, _, _, _) = self.camera.basis();
        CallToolResult::json(&json!({
            "camera": {
                "eye_mm": [eye.x, eye.y, eye.z],
                "target_mm": [self.camera.target_mm.x, self.camera.target_mm.y, self.camera.target_mm.z],
                "distance_mm": self.camera.distance_mm,
                "yaw_rad": self.camera.yaw_rad,
                "pitch_rad": self.camera.pitch_rad,
                "orthographic": self.camera.projection.is_orthographic(),
            }
        }))
    }

    fn exec_gui_set_visibility(
        &mut self,
        ctx: &egui::Context,
        args: &Value,
    ) -> Result<CallToolResult, McpError> {
        if let Some(v) = json_bool_any(args, &["toolpaths", "paths"]) {
            self.highlight.show_toolpaths = v;
            self.session.prefs.show_toolpaths = v;
        }
        if let Some(v) = json_bool_any(args, &["rapids"]) {
            self.highlight.show_rapids = v;
            self.session.prefs.show_rapids = v;
        }
        if let Some(v) = json_bool_any(args, &["stock"]) {
            self.highlight.show_stock = v;
            self.session.prefs.show_stock = v;
        }
        if let Some(v) = json_bool_any(args, &["fixtures"]) {
            self.highlight.show_fixtures = v;
            self.session.prefs.show_fixtures = v;
        }
        if let Some(v) = json_bool_any(args, &["ghost_part", "ghost"]) {
            self.highlight.ghost_part = v;
            self.session.prefs.ghost_part = v;
        }
        if let Some(v) = json_bool_any(args, &["sim"]) {
            self.sim_panel.show_simulation = v;
            self.sim_panel.show_machined_stock = v;
        }
        if let Some(v) = json_bool_any(args, &["sim_stock"]) {
            self.sim_panel.show_machined_stock = v;
        }
        if let Some(v) = json_bool_any(args, &["sim_cutter"]) {
            self.sim_panel.show_cutter_assembly = v;
        }
        if let Some(v) = json_bool_any(args, &["sim_heatmap", "heatmap"]) {
            self.sim_panel.show_error_heatmap = v;
        }
        if let Some(v) = json_bool_any(args, &["reach_heatmap"]) {
            self.highlight.show_reach_heatmap = v;
        }
        if let Some(v) = json_bool_any(args, &["z_planes"]) {
            self.overlay_prefs.show_z_planes = v;
        }
        if let Some(v) = json_bool_any(args, &["grid"]) {
            self.highlight.show_grid = v;
        }

        self.sync_viewport_scene_state();
        ctx.request_repaint();

        CallToolResult::json(&json!({
            "visibility": {
                "toolpaths": self.highlight.show_toolpaths,
                "rapids": self.highlight.show_rapids,
                "stock": self.highlight.show_stock,
                "fixtures": self.highlight.show_fixtures,
                "ghost_part": self.highlight.ghost_part,
                "sim_stock": self.sim_panel.show_machined_stock,
                "sim_cutter": self.sim_panel.show_cutter_assembly,
                "sim_heatmap": self.sim_panel.show_error_heatmap,
                "reach_heatmap": self.highlight.show_reach_heatmap,
                "z_planes": self.overlay_prefs.show_z_planes,
                "grid": self.highlight.show_grid,
            }
        }))
    }

    fn exec_gui_focus_item(
        &mut self,
        ctx: &egui::Context,
        args: &Value,
    ) -> Result<CallToolResult, McpError> {
        let Some(kind) = json_str(args, "kind") else {
            return Ok(CallToolResult::error(
                "gui_focus_item requires a non-empty 'kind' argument",
            ));
        };
        let setup_selector = json_str_or_usize(args, "setup");
        let item_selector = json_str_or_usize(args, "id");
        let explicit_idx = args
            .get("index")
            .and_then(Value::as_u64)
            .and_then(|v| usize::try_from(v).ok());
        let tab_raw = json_str(args, "tab");

        let prev_setup = self.selection.active_setup_idx;
        match kind.to_ascii_lowercase().as_str() {
            "project" => {
                self.selection.inspector_focus = InspectorFocus::Project;
            }
            "setup" => {
                let si = if let Some(idx) = explicit_idx {
                    if idx >= self.project.setups.len() {
                        return Ok(CallToolResult::error(format!(
                            "setup index {idx} out of range (count = {})",
                            self.project.setups.len()
                        )));
                    }
                    idx
                } else {
                    let sel = item_selector.as_deref().or(setup_selector.as_deref());
                    match resolve_setup_idx(&self.project, sel) {
                        Ok(si) => si,
                        Err(e) => return Ok(CallToolResult::error(e)),
                    }
                };
                self.selection.active_setup_idx = si;
                self.selection.inspector_focus = InspectorFocus::Setup { setup_idx: si };
                if let Some(tab) = tab_raw {
                    match parse_setup_tab_str(tab) {
                        Ok(t) => self.selection.setup_tab = t,
                        Err(e) => return Ok(CallToolResult::error(e)),
                    }
                }
            }
            "operation" | "op" => {
                let si = if let Some(sf) = setup_selector.as_deref() {
                    match resolve_setup_idx(&self.project, Some(sf)) {
                        Ok(si) => si,
                        Err(e) => return Ok(CallToolResult::error(e)),
                    }
                } else {
                    self.selection
                        .active_setup_idx
                        .min(self.project.setups.len().saturating_sub(1))
                };
                let Some(setup) = self.project.setups.get(si) else {
                    return Ok(CallToolResult::error("project contains no setups"));
                };
                let oi = if let Some(idx) = explicit_idx {
                    if idx >= setup.operations.len() {
                        return Ok(CallToolResult::error(format!(
                            "operation index {idx} out of range in setup '{}'",
                            setup.id
                        )));
                    }
                    idx
                } else if let Some(sel) = item_selector.as_deref() {
                    match resolve_op_idx_in_setup(setup, sel) {
                        Ok(oi) => oi,
                        Err(e) => return Ok(CallToolResult::error(e)),
                    }
                } else if !setup.operations.is_empty() {
                    0
                } else {
                    return Ok(CallToolResult::error(format!(
                        "setup '{}' contains no operations",
                        setup.id
                    )));
                };
                self.selection.active_setup_idx = si;
                self.selection.inspector_focus = InspectorFocus::Operation {
                    setup_idx: si,
                    op_idx: oi,
                };
                if let Some(tab) = tab_raw {
                    match parse_op_tab_str(tab) {
                        Ok(t) => self.selection.op_tab = t,
                        Err(e) => return Ok(CallToolResult::error(e)),
                    }
                }
            }
            "sketch" => {
                let idx = if let Some(i) = explicit_idx {
                    if i >= self.project.sketches.len() {
                        return Ok(CallToolResult::error(format!(
                            "sketch index {i} out of range (count = {})",
                            self.project.sketches.len()
                        )));
                    }
                    i
                } else if let Some(sel) = item_selector.as_deref() {
                    match resolve_sketch_idx(&self.project, sel) {
                        Ok(i) => i,
                        Err(e) => return Ok(CallToolResult::error(e)),
                    }
                } else if !self.project.sketches.is_empty() {
                    0
                } else {
                    return Ok(CallToolResult::error("project contains no sketches"));
                };
                self.selection.inspector_focus = InspectorFocus::Sketch { sketch_idx: idx };
                self.selection.selected_sketch_entity_idx = None;
            }
            "model" => {
                let idx = if let Some(i) = explicit_idx {
                    if i >= self.project.models.len() {
                        return Ok(CallToolResult::error(format!(
                            "model index {i} out of range (count = {})",
                            self.project.models.len()
                        )));
                    }
                    i
                } else if let Some(sel) = item_selector.as_deref() {
                    match self.project.models.iter().position(|m| {
                        m.id.eq_ignore_ascii_case(sel) || m.path.eq_ignore_ascii_case(sel)
                    }) {
                        Some(i) => i,
                        None => match sel.parse::<usize>() {
                            Ok(i) if i < self.project.models.len() => i,
                            _ => {
                                return Ok(CallToolResult::error(format!(
                                    "model '{sel}' not found"
                                )));
                            }
                        },
                    }
                } else if !self.project.models.is_empty() {
                    0
                } else {
                    return Ok(CallToolResult::error("project contains no models"));
                };
                self.selection.inspector_focus = InspectorFocus::Model { model_idx: idx };
            }
            "fixture" => {
                let si = if let Some(sf) = setup_selector.as_deref() {
                    match resolve_setup_idx(&self.project, Some(sf)) {
                        Ok(si) => si,
                        Err(e) => return Ok(CallToolResult::error(e)),
                    }
                } else {
                    self.selection
                        .active_setup_idx
                        .min(self.project.setups.len().saturating_sub(1))
                };
                let Some(setup) = self.project.setups.get(si) else {
                    return Ok(CallToolResult::error("project contains no setups"));
                };
                let fi = if let Some(i) = explicit_idx {
                    if i >= setup.fixtures.len() {
                        return Ok(CallToolResult::error(format!(
                            "fixture index {i} out of range in setup '{}'",
                            setup.id
                        )));
                    }
                    i
                } else if let Some(sel) = item_selector.as_deref() {
                    match setup.fixtures.iter().position(|f| {
                        f.id.eq_ignore_ascii_case(sel) || f.name.eq_ignore_ascii_case(sel)
                    }) {
                        Some(i) => i,
                        None => match sel.parse::<usize>() {
                            Ok(i) if i < setup.fixtures.len() => i,
                            _ => {
                                return Ok(CallToolResult::error(format!(
                                    "fixture '{sel}' not found in setup '{}'",
                                    setup.id
                                )));
                            }
                        },
                    }
                } else if !setup.fixtures.is_empty() {
                    0
                } else {
                    return Ok(CallToolResult::error(format!(
                        "setup '{}' contains no fixtures",
                        setup.id
                    )));
                };
                self.selection.active_setup_idx = si;
                self.selection.inspector_focus = InspectorFocus::Setup { setup_idx: si };
                self.selection.setup_tab = SetupTab::Fixtures;
                self.selection.selected_fixture_idx = Some(fi);
            }
            "keepout" => {
                let idx = if let Some(i) = explicit_idx {
                    if i >= self.project.avoid_regions.len() {
                        return Ok(CallToolResult::error(format!(
                            "keep-out region index {i} out of range (count = {})",
                            self.project.avoid_regions.len()
                        )));
                    }
                    i
                } else if let Some(sel) = item_selector.as_deref() {
                    match self.project.avoid_regions.iter().position(|r| {
                        r.id.eq_ignore_ascii_case(sel) || r.name.eq_ignore_ascii_case(sel)
                    }) {
                        Some(i) => i,
                        None => match sel.parse::<usize>() {
                            Ok(i) if i < self.project.avoid_regions.len() => i,
                            _ => {
                                return Ok(CallToolResult::error(format!(
                                    "keep-out region '{sel}' not found"
                                )));
                            }
                        },
                    }
                } else if !self.project.avoid_regions.is_empty() {
                    0
                } else {
                    return Ok(CallToolResult::error(
                        "project contains no keep-out regions",
                    ));
                };
                self.selection.inspector_focus = InspectorFocus::KeepOutRegion { region_idx: idx };
            }
            "tool" => {
                let idx = if let Some(i) = explicit_idx {
                    if i >= self.project.tools.len() {
                        return Ok(CallToolResult::error(format!(
                            "tool index {i} out of range (count = {})",
                            self.project.tools.len()
                        )));
                    }
                    i
                } else if let Some(sel) = item_selector.as_deref() {
                    let num_str = sel
                        .strip_prefix('T')
                        .or_else(|| sel.strip_prefix('t'))
                        .unwrap_or(sel);
                    match self.project.tools.iter().position(|t| {
                        t.id.0.eq_ignore_ascii_case(sel)
                            || t.name.eq_ignore_ascii_case(sel)
                            || num_str.parse::<u32>().is_ok_and(|n| t.tool_number == n)
                    }) {
                        Some(i) => i,
                        None => match sel.parse::<usize>() {
                            Ok(i) if i < self.project.tools.len() => i,
                            _ => {
                                return Ok(CallToolResult::error(format!(
                                    "project tool '{sel}' not found"
                                )));
                            }
                        },
                    }
                } else if !self.project.tools.is_empty() {
                    0
                } else {
                    return Ok(CallToolResult::error("project contains no embedded tools"));
                };
                self.selection.inspector_focus = InspectorFocus::ProjectTool { tool_idx: idx };
            }
            other => {
                return Ok(CallToolResult::error(format!(
                    "unknown gui_focus_item kind '{other}'; expected project, setup, operation, sketch, model, fixture, keepout, or tool"
                )));
            }
        }

        if self.selection.active_setup_idx != prev_setup {
            self.workers.cached_frame_geo = None;
        }
        self.sync_viewport_scene_state();
        ctx.request_repaint();

        CallToolResult::json(&json!({
            "active_setup_idx": self.selection.active_setup_idx,
            "inspector_focus": format_inspector_focus(&self.project, self.selection.inspector_focus),
            "setup_tab": format_setup_tab(self.selection.setup_tab),
            "op_tab": format_op_tab(self.selection.op_tab),
            "selected_fixture_idx": self.selection.selected_fixture_idx,
        }))
    }

    fn exec_gui_capture_viewport(&mut self, args: &Value) -> Result<CallToolResult, McpError> {
        let width = args
            .get("width")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or(800)
            .clamp(64, 1920);
        let height = args
            .get("height")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or(600)
            .clamp(64, 1080);

        self.sync_viewport_scene_state();
        let doc_opt = self.assets.model.as_ref().map(|m| m.doc.as_ref());

        let rgba_res = if let Some(rs) = &self.wgpu_render_state {
            render_offscreen_rgba_on_device(
                &rs.device,
                &rs.queue,
                doc_opt,
                &self.camera,
                &self.highlight,
                width,
                height,
            )
        } else {
            render_offscreen_rgba_headless(doc_opt, &self.camera, &self.highlight, width, height)
        };

        let pixels = match rgba_res {
            Ok(px) => px,
            Err(err) => {
                return Ok(CallToolResult::error(format!(
                    "viewport offscreen capture failed: {err}"
                )));
            }
        };
        let png_bytes = match encode_rgba_to_png(&pixels, width, height) {
            Ok(bytes) => bytes,
            Err(err) => {
                return Ok(CallToolResult::error(format!(
                    "viewport PNG encode failed: {err}"
                )));
            }
        };

        let (eye, _, _, _) = self.camera.basis();
        let meta = serde_json::to_string_pretty(&json!({
            "width": width,
            "height": height,
            "png_bytes": png_bytes.len(),
            "camera": {
                "eye_mm": [eye.x, eye.y, eye.z],
                "target_mm": [self.camera.target_mm.x, self.camera.target_mm.y, self.camera.target_mm.z],
                "orthographic": self.camera.projection.is_orthographic(),
            }
        }))
        .ok();

        Ok(CallToolResult::png_image(&png_bytes, meta))
    }

    fn exec_gui_undo_redo(
        &mut self,
        ctx: &egui::Context,
        args: &Value,
    ) -> Result<CallToolResult, McpError> {
        let Some(action) = json_str(args, "action") else {
            return Ok(CallToolResult::error(
                "gui_undo_redo requires 'action' ('undo' or 'redo')",
            ));
        };
        let before_undo = self.history.undo_len();
        let before_redo = self.history.redo_len();
        let norm = action.to_ascii_lowercase();
        let applied = match norm.as_str() {
            "undo" => {
                self.perform_undo();
                self.history.undo_len() != before_undo
            }
            "redo" => {
                self.perform_redo();
                self.history.redo_len() != before_redo
            }
            other => {
                return Ok(CallToolResult::error(format!(
                    "invalid gui_undo_redo action '{other}'; expected 'undo' or 'redo'"
                )));
            }
        };

        self.clamp_selection_bounds();
        self.sync_viewport_scene_state();
        ctx.request_repaint();

        CallToolResult::json(&json!({
            "action": norm,
            "applied": applied,
            "undo_len": self.history.undo_len(),
            "redo_len": self.history.redo_len(),
            "is_dirty": self.is_project_dirty(),
        }))
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Pure JSON / lookup helpers
// ─────────────────────────────────────────────────────────────────────────────

fn json_str<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn json_str_or_usize(args: &Value, key: &str) -> Option<String> {
    let v = args.get(key)?;
    if let Some(s) = v.as_str().map(str::trim).filter(|s| !s.is_empty()) {
        return Some(s.to_string());
    }
    v.as_u64().map(|n| n.to_string())
}

fn json_bool_any(args: &Value, keys: &[&str]) -> Option<bool> {
    for key in keys {
        if let Some(b) = args.get(*key).and_then(Value::as_bool) {
            return Some(b);
        }
    }
    None
}

fn parse_opt_vec3(args: &Value, key: &str) -> Result<Option<[f64; 3]>, String> {
    let Some(val) = args.get(key) else {
        return Ok(None);
    };
    let arr = val
        .as_array()
        .ok_or_else(|| format!("'{key}' must be a 3-element array [x, y, z]"))?;
    if arr.len() != 3 {
        return Err(format!("'{key}' must contain exactly 3 numbers"));
    }
    let mut out = [0.0; 3];
    for (i, item) in arr.iter().enumerate() {
        out[i] = item
            .as_f64()
            .filter(|v| v.is_finite())
            .ok_or_else(|| format!("'{key}[{i}]' must be a finite number"))?;
    }
    Ok(Some(out))
}

fn setup_matches(setup: &chip_cam::Setup, setup_idx: usize, filter: &str) -> bool {
    setup.id.eq_ignore_ascii_case(filter)
        || setup.name.eq_ignore_ascii_case(filter)
        || filter.parse::<usize>().is_ok_and(|i| i == setup_idx)
}

fn resolve_setup_idx(
    project: &chip_project::ProjectDocument,
    filter: Option<&str>,
) -> Result<usize, String> {
    if project.setups.is_empty() {
        return Err("project contains no setups".to_string());
    }
    let Some(raw) = filter.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(0);
    };
    if let Ok(idx) = raw.parse::<usize>()
        && idx < project.setups.len()
    {
        return Ok(idx);
    }
    project
        .setups
        .iter()
        .position(|s| s.id.eq_ignore_ascii_case(raw) || s.name.eq_ignore_ascii_case(raw))
        .ok_or_else(|| format!("setup '{raw}' not found in project"))
}

fn resolve_op_idx_in_setup(setup: &chip_cam::Setup, filter: &str) -> Result<usize, String> {
    if let Some(i) = setup
        .operations
        .iter()
        .position(|o| o.id.eq_ignore_ascii_case(filter) || o.name.eq_ignore_ascii_case(filter))
    {
        return Ok(i);
    }
    if let Ok(i) = filter.parse::<usize>()
        && i < setup.operations.len()
    {
        return Ok(i);
    }
    Err(format!(
        "operation '{filter}' not found in setup '{}'",
        setup.id
    ))
}

fn resolve_op_id_in_project(
    project: &chip_project::ProjectDocument,
    op_filter: &str,
    only_setup_idx: Option<usize>,
) -> Result<(usize, String), String> {
    let setups: Vec<usize> = match only_setup_idx {
        Some(si) => vec![si],
        None => (0..project.setups.len()).collect(),
    };
    for &si in &setups {
        if let Some(op) = project.setups[si].operations.iter().find(|o| {
            o.id.eq_ignore_ascii_case(op_filter) || o.name.eq_ignore_ascii_case(op_filter)
        }) {
            return Ok((si, op.id.clone()));
        }
    }
    if setups.len() == 1
        && let Ok(oi) = op_filter.parse::<usize>()
    {
        let si = setups[0];
        if let Some(op) = project.setups[si].operations.get(oi) {
            return Ok((si, op.id.clone()));
        }
    }
    Err(format!("operation '{op_filter}' not found in project"))
}

fn resolve_sketch_idx(
    project: &chip_project::ProjectDocument,
    filter: &str,
) -> Result<usize, String> {
    if let Some(i) = project
        .sketches
        .iter()
        .position(|s| s.id.eq_ignore_ascii_case(filter) || s.name.eq_ignore_ascii_case(filter))
    {
        return Ok(i);
    }
    if let Ok(i) = filter.parse::<usize>()
        && i < project.sketches.len()
    {
        return Ok(i);
    }
    Err(format!("sketch '{filter}' not found in project"))
}

fn parse_setup_tab_str(raw: &str) -> Result<SetupTab, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "wcs" => Ok(SetupTab::Wcs),
        "stock" => Ok(SetupTab::Stock),
        "fixtures" | "fixture" | "workholding" => Ok(SetupTab::Fixtures),
        "rotary" | "4th" | "4axis" => Ok(SetupTab::Rotary),
        "heights" => Ok(SetupTab::Heights),
        other => Err(format!(
            "invalid setup tab '{other}'; expected wcs, stock, fixtures, rotary, or heights"
        )),
    }
}

fn parse_op_tab_str(raw: &str) -> Result<OperationTab, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "tool" => Ok(OperationTab::Tool),
        "geometry" | "geo" => Ok(OperationTab::Geometry),
        "heights" => Ok(OperationTab::Heights),
        "passes" => Ok(OperationTab::Passes),
        "linking" => Ok(OperationTab::Linking),
        other => Err(format!(
            "invalid operation tab '{other}'; expected tool, geometry, heights, passes, or linking"
        )),
    }
}

fn format_setup_tab(tab: SetupTab) -> &'static str {
    match tab {
        SetupTab::Wcs => "wcs",
        SetupTab::Stock => "stock",
        SetupTab::Fixtures => "fixtures",
        SetupTab::Rotary => "rotary",
        SetupTab::Heights => "heights",
    }
}

fn format_op_tab(tab: OperationTab) -> &'static str {
    match tab {
        OperationTab::Tool => "tool",
        OperationTab::Geometry => "geometry",
        OperationTab::Heights => "heights",
        OperationTab::Passes => "passes",
        OperationTab::Linking => "linking",
    }
}

fn format_inspector_focus(project: &chip_project::ProjectDocument, focus: InspectorFocus) -> Value {
    match focus {
        InspectorFocus::Project => json!({ "kind": "project" }),
        InspectorFocus::CadEntity => json!({ "kind": "cad_entity" }),
        InspectorFocus::Model { model_idx } => json!({
            "kind": "model",
            "model_idx": model_idx,
            "model_id": project.models.get(model_idx).map(|m| m.id.as_str()),
        }),
        InspectorFocus::Sketch { sketch_idx } => json!({
            "kind": "sketch",
            "sketch_idx": sketch_idx,
            "sketch_id": project.sketches.get(sketch_idx).map(|s| s.id.as_str()),
        }),
        InspectorFocus::KeepOutRegion { region_idx } => json!({
            "kind": "keepout",
            "region_idx": region_idx,
            "region_id": project.avoid_regions.get(region_idx).map(|r| r.id.as_str()),
        }),
        InspectorFocus::ProjectTool { tool_idx } => json!({
            "kind": "tool",
            "tool_idx": tool_idx,
            "tool_id": project.tools.get(tool_idx).map(|t| t.id.0.as_str()),
        }),
        InspectorFocus::Setup { setup_idx } => json!({
            "kind": "setup",
            "setup_idx": setup_idx,
            "setup_id": project.setups.get(setup_idx).map(|s| s.id.as_str()),
        }),
        InspectorFocus::Operation { setup_idx, op_idx } => json!({
            "kind": "operation",
            "setup_idx": setup_idx,
            "op_idx": op_idx,
            "setup_id": project.setups.get(setup_idx).map(|s| s.id.as_str()),
            "op_id": project.setups.get(setup_idx).and_then(|s| s.operations.get(op_idx)).map(|o| o.id.as_str()),
        }),
    }
}
