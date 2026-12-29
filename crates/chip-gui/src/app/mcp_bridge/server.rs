use std::{
    net::SocketAddr,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use chip_mcp::{
    BackendCapabilities, BindScope, CallToolResult, HttpServerConfig, HttpServerHandle, McpBackend,
    McpError, McpServer, McpSessionsSnapshot, PromptDefinition, PromptMessage, ResourceContent,
    ResourceDefinition, ResourceTemplate, ToolDefinition, core_prompt_definitions,
    core_resource_templates, core_static_resources, core_tool_definitions, render_core_prompt,
    start_http_server_with_hooks,
};
use chip_project::TempExtractGuard;
use crossbeam_channel::{Receiver, Sender, TrySendError, bounded};
use serde_json::Value;

use super::{
    FAST_UI_TIMEOUT, GuiMcpActivityEntry, GuiMcpEnvelope, GuiMcpRequest, GuiMcpResponse,
    GuiMcpStatus, GuiMcpTelemetry, HEAVY_UI_TIMEOUT, MAX_RECENT_MCP_CALLS,
    MCP_REQUEST_QUEUE_CAPACITY, McpLaunchOverride, PendingMcpJob, gui_state_resource_definition,
    gui_tool_definitions,
};
use crate::app::ChipCutterApp;

/// [`McpBackend`] implementation running on the background `chip-mcp` HTTP thread,
/// marshaling every tool/resource request safely onto the main `egui` UI thread.
pub struct GuiMcpBackend {
    req_tx: Sender<GuiMcpEnvelope>,
    egui_ctx: egui::Context,
    telemetry: Arc<Mutex<GuiMcpTelemetry>>,
    read_only: Arc<AtomicBool>,
}

impl GuiMcpBackend {
    fn new(
        req_tx: Sender<GuiMcpEnvelope>,
        egui_ctx: egui::Context,
        telemetry: Arc<Mutex<GuiMcpTelemetry>>,
        read_only: Arc<AtomicBool>,
    ) -> Self {
        Self {
            req_tx,
            egui_ctx,
            telemetry,
            read_only,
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
            allow_write: !self.read_only.load(Ordering::Acquire),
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
                | "verify_gcode"
                | "cad_import_mesh"
                | "cad_import_2d"
                | "project_open"
                | "samples_manage"
                | "gui_capture_viewport"
                | "gui_open_gcode_backplot"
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
    pub(super) req_rx: Receiver<GuiMcpEnvelope>,
    active_config: HttpServerConfig,
}

impl GuiMcpHandle {
    pub(crate) fn bound_addr(&self) -> SocketAddr {
        self.http_handle.bound_addr()
    }

    pub(crate) fn session_snapshot(&self) -> McpSessionsSnapshot {
        self.http_handle.session_snapshot()
    }

    pub(crate) fn shutdown(&mut self) {
        self.http_handle.shutdown();
    }
}

/// Embedded MCP runtime state owned by [`ChipCutterApp`].
pub(crate) struct GuiMcpRuntime {
    pub handle: Option<GuiMcpHandle>,
    pub telemetry: Arc<Mutex<GuiMcpTelemetry>>,
    pub read_only: Arc<AtomicBool>,
    pub launch_override: Option<McpLaunchOverride>,
    pub pending_jobs: Vec<PendingMcpJob>,
    pub temp_extract_guard: Option<TempExtractGuard>,
    pub session_idle_ttl_override: Option<Duration>,
}

impl Default for GuiMcpRuntime {
    fn default() -> Self {
        Self {
            handle: None,
            telemetry: Arc::new(Mutex::new(GuiMcpTelemetry::default())),
            read_only: Arc::new(AtomicBool::new(false)),
            launch_override: None,
            pending_jobs: Vec::new(),
            temp_extract_guard: None,
            session_idle_ttl_override: None,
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
// ChipCutterApp MCP Server Lifecycle
// ─────────────────────────────────────────────────────────────────────────────

impl ChipCutterApp {
    /// Returns a cloned snapshot of live embedded MCP status, total calls, recent activity, and
    /// active connected client sessions without ever locking `McpServer<B>`.
    #[must_use]
    pub fn mcp_telemetry_snapshot(&self) -> GuiMcpTelemetry {
        let mut snap = self
            .mcp
            .telemetry
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        snap.sessions = self
            .mcp
            .handle
            .as_ref()
            .map(GuiMcpHandle::session_snapshot)
            .unwrap_or_default();
        snap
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
            self.push_log("Stopped embedded MCP HTTP server.");
        }
        self.mcp.pending_jobs.clear();
        if let Ok(mut guard) = self.mcp.telemetry.lock() {
            guard.status = GuiMcpStatus::Stopped;
            guard.active_config = None;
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
                    guard.active_config = None;
                }
                self.push_log(format!("[MCP] Security validation error: {msg}"));
                return Err(msg);
            }
        };

        self.stop_embedded_mcp_server();

        self.sync_mcp_read_only_flag();
        let (req_tx, req_rx) = bounded(MCP_REQUEST_QUEUE_CAPACITY);
        let backend = GuiMcpBackend::new(
            req_tx,
            ctx.clone(),
            Arc::clone(&self.mcp.telemetry),
            Arc::clone(&self.mcp.read_only),
        );
        let server = McpServer::new(backend);
        let repaint_ctx = ctx.clone();
        let on_session_change: chip_mcp::SessionChangeCallback =
            Arc::new(move || repaint_ctx.request_repaint());

        match start_http_server_with_hooks(server, config.clone(), Some(on_session_change)) {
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
                    guard.active_config = Some(config.clone());
                }
                self.push_log(format!(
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
                    guard.active_config = None;
                }
                self.push_log(format!("[MCP] Failed to start server: {msg}"));
                Err(msg)
            }
        }
    }

    /// Builds the normalized [`HttpServerConfig`] corresponding to current `self.session.prefs`.
    #[must_use]
    pub fn mcp_http_config_from_prefs(&self) -> HttpServerConfig {
        let default_cfg = HttpServerConfig::default();
        HttpServerConfig {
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
            session_idle_ttl: self
                .mcp
                .session_idle_ttl_override
                .unwrap_or(default_cfg.session_idle_ttl),
            ..default_cfg
        }
    }

    /// Overrides the idle session TTL used for subsequent embedded MCP server starts in headless
    /// or BDD tests without touching persisted disk preferences.
    pub fn set_mcp_session_idle_ttl_headless(&mut self, ttl: Option<Duration>) {
        self.mcp.session_idle_ttl_override = ttl;
    }

    /// Configures and starts the embedded MCP server in headless/BDD sessions with an explicit
    /// idle-session TTL without mutating persisted disk preferences.
    pub fn start_embedded_mcp_server_with_idle_ttl(
        &mut self,
        ctx: &egui::Context,
        bind_host: impl Into<String>,
        port: u16,
        auth_token: Option<String>,
        session_idle_ttl: Duration,
    ) -> Result<SocketAddr, String> {
        let host = bind_host.into();
        self.configure_mcp_prefs_headless(host.clone(), port, auth_token.clone());
        self.mcp.session_idle_ttl_override = Some(session_idle_ttl);
        let cfg = self.mcp_http_config_from_prefs();
        self.start_embedded_mcp_server(ctx, cfg)
    }

    /// Starts (or restarts if settings changed) the embedded HTTP MCP listener using the current
    /// `self.session.prefs` bind host, port, and bearer token.
    pub fn start_mcp_server_from_prefs(
        &mut self,
        ctx: &egui::Context,
    ) -> Result<SocketAddr, String> {
        let cfg = self.mcp_http_config_from_prefs();
        if let Some(existing) = &self.mcp.handle
            && existing.active_config == cfg
        {
            return Ok(existing.bound_addr());
        }
        self.start_embedded_mcp_server(ctx, cfg)
    }

    /// Synchronizes the shared atomic read-only policy flag used by [`GuiMcpBackend`] with
    /// `self.session.prefs.mcp_read_only`.
    pub fn sync_mcp_read_only_flag(&self) {
        self.mcp
            .read_only
            .store(self.session.prefs.mcp_read_only, Ordering::Release);
    }

    /// Configures read-only write-policy protection for the embedded MCP server in headless or
    /// BDD sessions without mutating persisted disk preferences.
    pub fn set_mcp_read_only_headless(&mut self, read_only: bool) {
        self.session.prefs.mcp_read_only = read_only;
        self.sync_mcp_read_only_flag();
    }

    /// Returns `true` when the embedded desktop MCP server is configured for read-only mode.
    #[must_use]
    pub fn is_mcp_read_only(&self) -> bool {
        self.session.prefs.mcp_read_only
    }

    /// Headless test helper that advances background workers, drains pending MCP requests, and
    /// synchronizes viewport scene state in a single step.
    pub fn step_mcp_headless(&mut self, ctx: &egui::Context) {
        self.poll_background_jobs(ctx);
        self.poll_mcp_requests(ctx);
        self.sync_loaded_model_transform();
        self.sync_viewport_scene_state();
    }
}
