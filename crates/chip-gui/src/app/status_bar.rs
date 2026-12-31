//! Persistent docked Bottom Status Bar with active job progress/cancel, workspace telemetry,
//! and clickable **MCP Server** toggle pill (`specs/13-mcp-automation.md` §8).

use std::time::Duration;

use chip_math::DisplayUnit;
use chip_mcp::{FALLBACK_CLIENT_NAME, sanitize_client_label};
use chip_sim::{SimComputeBackendChoice, SimEngineKind};
use egui::{CornerRadius, FontId, Margin, Pos2, Response, Sense, Stroke, StrokeKind, Ui, Vec2};

use crate::{
    app::{
        ChipCutterApp, GuiMcpStatus, GuiMcpTelemetry,
        toolbar::{ToolbarJobProgress, resolve_toolbar_job_progress},
    },
    layout::{WorkspacePane, focus_workspace_pane},
    panels::{settings::SettingsSection, welcome_gallery::SampleGalleryModalState},
    theme::ThemeTokens,
    widgets::{BadgeTone, IconKind, badge_pill, inline_icon, truncate_ellipsis},
};

/// Stable `egui::Id` salt for the docked bottom status bar panel.
pub const STATUS_BAR_PANEL_ID: &str = "chipcutter_status_bar";

/// Fixed single-line height of the docked bottom status bar in logical pixels.
pub const STATUS_BAR_HEIGHT: f32 = 24.0;

/// Maximum characters shown for the primary connected agent name inside the compact status bar pill.
const MAX_PILL_AGENT_NAME_CHARS: usize = 18;
/// Maximum connected agent lines rendered in the status bar hover tooltip.
const MAX_TOOLTIP_AGENT_LINES: usize = 6;

/// Live MCP status classification rendered in the bottom status bar's far-right toggle pill.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StatusBarMcpPillState {
    Off,
    RunningLoopback {
        port: u16,
        endpoint_url: String,
    },
    RunningNetwork {
        host: String,
        port: u16,
        endpoint_url: String,
    },
    ConnectedAgents {
        port: u16,
        endpoint_url: String,
        active_agent_count: usize,
        primary_agent_label: String,
        in_flight_tool: Option<String>,
        is_network_auth: bool,
    },
    Error(String),
}

impl StatusBarMcpPillState {
    /// Returns the semantic [`BadgeTone`] used to distinguish stopped, listening,
    /// agent-connected, and error states visually in Dark and Light themes.
    #[must_use]
    pub(crate) const fn badge_tone(&self) -> BadgeTone {
        match self {
            Self::Off => BadgeTone::Neutral,
            Self::RunningLoopback { .. } | Self::RunningNetwork { .. } => BadgeTone::Clean,
            Self::ConnectedAgents { .. } => BadgeTone::Info,
            Self::Error(_) => BadgeTone::Error,
        }
    }

    /// Returns `true` when the server is running and waiting with zero connected agents.
    #[must_use]
    pub const fn is_listening(&self) -> bool {
        matches!(
            self,
            Self::RunningLoopback { .. } | Self::RunningNetwork { .. }
        )
    }

    /// Returns `true` when at least one external MCP agent session is actively connected.
    #[must_use]
    pub const fn is_connected(&self) -> bool {
        matches!(self, Self::ConnectedAgents { .. })
    }
}

/// Active background job classification displayed in the bottom status bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusBarJobKind {
    Generating,
    Simulating,
    LoadingCad,
}

/// Read-only structured snapshot of the bottom status bar telemetry (shared by UI rendering and
/// headless/BDD verification). Never stores or formats MCP bearer tokens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusBarSnapshot {
    pub dirty: bool,
    pub setup_name: String,
    pub wcs_label: String,
    pub units_label: &'static str,
    pub sim_summary: String,
    pub active_job: Option<StatusBarJobKind>,
    pub active_job_label: Option<String>,
    pub mcp_pill_label: String,
    pub mcp_state: StatusBarMcpPillState,
    pub mcp_tooltip: String,
    pub connected_agent_count: usize,
}

impl ChipCutterApp {
    /// Computes the current structured telemetry snapshot rendered in the bottom status bar.
    #[must_use]
    pub fn status_bar_snapshot(&self) -> StatusBarSnapshot {
        let telemetry = self.mcp_telemetry_snapshot();
        self.status_bar_snapshot_with_telemetry(&telemetry)
    }

    fn status_bar_snapshot_with_telemetry(&self, telemetry: &GuiMcpTelemetry) -> StatusBarSnapshot {
        let (dirty, setup_name, wcs_label, units_label, sim_summary, active_job, active_job_label) =
            if let Some(tab) = self.tab_manager.active_tab() {
                let dirty = tab.is_dirty();
                let active_setup = tab.project().setups.get(tab.selection.active_setup_idx);
                let setup_name =
                    active_setup.map_or_else(|| "No Setup".to_string(), |s| s.name.clone());
                let wcs_label = active_setup.map_or_else(
                    || "G54".to_string(),
                    |s| s.wcs_slot.short_code().to_string(),
                );
                let units_label = match tab.project().display_units {
                    DisplayUnit::Millimeter => "mm",
                    DisplayUnit::Inch => "in",
                };

                let engine_label = match tab.sim_panel.engine {
                    SimEngineKind::Heightmap
                        if active_setup.is_some_and(|s| s.rotary.is_enabled()) =>
                    {
                        "Cylindrical"
                    }
                    SimEngineKind::Heightmap => "Heightmap",
                    SimEngineKind::TriDexel => "Tri-Dexel",
                };
                let backend_label = if let Some(res) = &tab.sim_panel.active_result
                    && tab.sim_panel.active_setup_idx == tab.selection.active_setup_idx
                {
                    if res.active_backend.is_gpu {
                        "GPU"
                    } else {
                        "CPU"
                    }
                } else if tab.sim_panel.backend_choice == SimComputeBackendChoice::Cpu {
                    "CPU"
                } else if tab.sim_panel.gpu_adapter_info().is_some() {
                    "GPU"
                } else {
                    "CPU"
                };
                let sim_summary = format!("{engine_label} ({backend_label})");

                let (active_job, active_job_label) = if tab.workers.dispatcher.is_busy() {
                    let label = match tab.workers.dispatcher.batch_progress() {
                        Some(p) if p.total > 0 => {
                            format!("Generating {}/{}...", p.completed, p.total)
                        }
                        _ => "Generating...".to_string(),
                    };
                    (Some(StatusBarJobKind::Generating), Some(label))
                } else if tab.sim_panel.is_busy() {
                    let label = match tab.sim_panel.in_flight_progress() {
                        Some(p) => format!("Simulating {}%...", p.percent_rounded()),
                        None => "Simulating...".to_string(),
                    };
                    (Some(StatusBarJobKind::Simulating), Some(label))
                } else if tab.workers.loading_in_flight {
                    (
                        Some(StatusBarJobKind::LoadingCad),
                        Some("Loading CAD...".to_string()),
                    )
                } else {
                    (None, None)
                };
                (
                    dirty,
                    setup_name,
                    wcs_label,
                    units_label,
                    sim_summary,
                    active_job,
                    active_job_label,
                )
            } else if let Some(bp_tab) = self.tab_manager.active_backplot_tab() {
                let units_label = match self.display_unit() {
                    DisplayUnit::Millimeter => "mm",
                    DisplayUnit::Inch => "in",
                };
                let status_tag = if bp_tab.session.worker_in_flight {
                    "[NC] VERIFYING".to_string()
                } else if bp_tab.session.passed() == Some(true) {
                    let warns = bp_tab.session.warning_count();
                    if warns > 0 {
                        format!("[NC] PASS ({warns} warn)")
                    } else {
                        "[NC] PASS".to_string()
                    }
                } else if bp_tab.session.passed() == Some(false) {
                    format!("[NC] FAIL ({} err)", bp_tab.session.critical_error_count())
                } else {
                    "[NC] READY".to_string()
                };
                let engine_lbl = bp_tab.session.engine.label();
                let backend_lbl = if let Some(sim) = bp_tab
                    .session
                    .last_report
                    .as_ref()
                    .and_then(|r| r.sim_result.as_ref())
                {
                    if sim.active_backend.is_gpu {
                        "GPU"
                    } else {
                        "CPU"
                    }
                } else {
                    match bp_tab.session.backend_choice {
                        SimComputeBackendChoice::Auto => "Auto",
                        SimComputeBackendChoice::Cpu => "CPU",
                        SimComputeBackendChoice::Gpu => "GPU",
                    }
                };
                let cursor_tail = bp_tab
                    .session
                    .active_line
                    .map(|ln| {
                        if let Some(tip) = bp_tab.session.active_cutter_tip_wcs() {
                            format!(" | L{ln} ({:.1},{:.1},{:.1})", tip.x, tip.y, tip.z)
                        } else {
                            format!(" | L{ln}")
                        }
                    })
                    .unwrap_or_default();
                let (active_job, active_job_label) = if bp_tab.session.worker_in_flight {
                    (
                        Some(StatusBarJobKind::Simulating),
                        Some("Verifying G-code...".to_string()),
                    )
                } else {
                    (None, None)
                };
                (
                    false,
                    format!(
                        "Backplot: {} ({} lines)",
                        bp_tab.display_title(),
                        bp_tab.session.raw_lines.len()
                    ),
                    status_tag,
                    units_label,
                    format!("{engine_lbl} ({backend_lbl}){cursor_tail}"),
                    active_job,
                    active_job_label,
                )
            } else if let Some(mt) = self.tab_manager.active_machine_tab() {
                (
                    mt.is_dirty(),
                    format!("Machine: {}", mt.machine.name),
                    "[M]".to_string(),
                    "mm",
                    mt.machine.id.clone(),
                    None,
                    None,
                )
            } else if let Some(pt) = self.tab_manager.active_post_tab() {
                (
                    pt.is_dirty(),
                    format!("Post: {}", pt.profile.name),
                    "[P]".to_string(),
                    pt.profile.units.unit_suffix(),
                    pt.profile.id.clone(),
                    None,
                    None,
                )
            } else {
                let units_label = match self.session.prefs.default_units {
                    DisplayUnit::Millimeter => "mm",
                    DisplayUnit::Inch => "in",
                };
                let engine_label = match self.session.prefs.sim_engine {
                    SimEngineKind::Heightmap => "Heightmap",
                    SimEngineKind::TriDexel => "Tri-Dexel",
                };
                let backend_label =
                    if self.session.prefs.sim_backend == SimComputeBackendChoice::Cpu {
                        "CPU"
                    } else {
                        #[cfg(feature = "gpu-compute")]
                        let has_gpu = self.shared_gpu_ctx.is_some();
                        #[cfg(not(feature = "gpu-compute"))]
                        let has_gpu = false;
                        if has_gpu { "GPU" } else { "CPU" }
                    };
                (
                    false,
                    "Welcome".to_string(),
                    "-".to_string(),
                    units_label,
                    format!("{engine_label} ({backend_label})"),
                    None,
                    None,
                )
            };

        let (mcp_state, mcp_pill_label) = classify_mcp_pill(telemetry);
        let mcp_tooltip = format_mcp_pill_tooltip(
            &mcp_state,
            telemetry,
            &self.session.prefs.mcp_bind_host,
            self.session.prefs.mcp_port,
        );
        let connected_agent_count = match &mcp_state {
            StatusBarMcpPillState::ConnectedAgents {
                active_agent_count, ..
            } => *active_agent_count,
            _ => 0,
        };

        StatusBarSnapshot {
            dirty,
            setup_name,
            wcs_label,
            units_label,
            sim_summary,
            active_job,
            active_job_label,
            mcp_pill_label,
            mcp_state,
            mcp_tooltip,
            connected_agent_count,
        }
    }

    /// Handles a click on the bottom status bar's **MCP Server** toggle pill.
    ///
    /// - When running: stops the embedded MCP server.
    /// - When stopped or in error: builds a candidate [`chip_mcp::HttpServerConfig`] from `prefs`
    ///   and validates it via [`chip_mcp::HttpServerConfig::validate`]:
    ///   - If valid: starts the server immediately.
    ///   - If invalid (e.g., non-loopback bind without a bearer token): refuses to bind and opens
    ///     `Application Settings -> MCP Server` so the user can configure or generate a bearer
    ///     token safely.
    ///
    /// Returns `true` if the embedded MCP server is running after handling the click.
    pub fn toggle_mcp_server_from_status_bar(&mut self, ctx: &egui::Context) -> bool {
        if self.is_mcp_server_running() {
            self.stop_embedded_mcp_server();
            return false;
        }

        let was_error = matches!(self.mcp_telemetry_snapshot().status, GuiMcpStatus::Error(_));
        let candidate_cfg = self.mcp_http_config_from_prefs();

        match candidate_cfg.validate() {
            Ok(_) => match self.start_mcp_server_from_prefs(ctx) {
                Ok(_) => self.is_mcp_server_running(),
                Err(_) => {
                    if was_error {
                        self.modals
                            .settings
                            .open_section(SettingsSection::McpServer);
                    }
                    false
                }
            },
            Err(err) => {
                self.modals
                    .settings
                    .open_section(SettingsSection::McpServer);
                self.push_log(format!(
                    "[MCP] Cannot start embedded MCP server ({err}). Opened Application Settings -> MCP Server."
                ));
                false
            }
        }
    }

    /// Configures embedded MCP server preferences in headless/BDD sessions without touching disk.
    pub fn configure_mcp_prefs_headless(
        &mut self,
        bind_host: impl Into<String>,
        port: u16,
        auth_token: Option<String>,
    ) {
        self.stop_embedded_mcp_server();
        self.session.prefs.mcp_bind_host = bind_host.into();
        self.session.prefs.mcp_port = port;
        self.session.prefs.mcp_auth_token = auth_token;
    }

    /// Returns `true` when `Application Settings` is currently open on `section`.
    #[must_use]
    pub fn is_settings_modal_open_on(&self, section: SettingsSection) -> bool {
        self.modals.settings.open && self.modals.settings.active_section == section
    }

    /// Opens the Sample Projects Gallery modal.
    pub fn open_sample_gallery_modal(&mut self) {
        self.modals.sample_gallery.open = true;
    }

    /// Returns a shared reference to the Sample Projects Gallery modal state.
    #[must_use]
    pub fn sample_gallery_modal_state(&self) -> &SampleGalleryModalState {
        &self.modals.sample_gallery
    }

    /// Returns a mutable reference to the Sample Projects Gallery modal state.
    pub fn sample_gallery_modal_state_mut(&mut self) -> &mut SampleGalleryModalState {
        &mut self.modals.sample_gallery
    }

    /// Renders the single-line docked Bottom Status Bar.
    ///
    /// Must be called strictly **before** `egui::CentralPanel::default()` in `eframe::App::ui` so
    /// workspace panes dock cleanly above it with zero overlap.
    pub fn draw_bottom_status_bar(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let tok = ThemeTokens::for_theme(self.theme);
        let telemetry = self.mcp_telemetry_snapshot();
        let snap = self.status_bar_snapshot_with_telemetry(&telemetry);
        if telemetry.sessions.active_count > 0
            && let Some(next_expiry) = telemetry.sessions.next_expiry_in
        {
            ctx.request_repaint_after(
                next_expiry.clamp(Duration::from_millis(250), Duration::from_secs(5)),
            );
        }
        let job_progress = self.tab_manager.active_tab().and_then(|tab| {
            resolve_toolbar_job_progress(
                tab.workers.dispatcher.batch_progress(),
                tab.sim_panel.in_flight_progress(),
            )
        });
        let project_tooltip = if let Some(tab) = self.tab_manager.active_tab() {
            match &tab.session.project_file_path {
                Some(p) if snap.dirty => {
                    format!(
                        "Project '{}' has unsaved changes ({})",
                        tab.project().project_name,
                        p.display()
                    )
                }
                Some(p) => format!(
                    "Project '{}' saved at {}",
                    tab.project().project_name,
                    p.display()
                ),
                None if snap.dirty => {
                    format!(
                        "Project '{}' has unsaved changes (not saved to disk yet)",
                        tab.project().project_name
                    )
                }
                None => format!("Project '{}' (clean)", tab.project().project_name),
            }
        } else {
            "No project tab open (Welcome View)".to_string()
        };

        let mut toggle_mcp_clicked = false;
        let mut open_sim_settings = false;
        let mut cancel_job: Option<StatusBarJobKind> = None;

        egui::Panel::bottom(STATUS_BAR_PANEL_ID)
            .exact_size(STATUS_BAR_HEIGHT)
            .frame(
                egui::Frame::NONE
                    .fill(tok.panel_bg)
                    .stroke(Stroke::new(1.0, tok.border))
                    .inner_margin(Margin::symmetric(8, 2)),
            )
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;

                    // 1. Project Dirty / Saved Pill
                    let (dirty_text, dirty_tone) = if snap.dirty {
                        ("Unsaved", BadgeTone::Warn)
                    } else {
                        ("Saved", BadgeTone::Neutral)
                    };
                    badge_pill(ui, dirty_text, dirty_tone).on_hover_text(&project_tooltip);

                    status_bar_divider(ui, &tok);

                    // 2. Active Setup + WCS Slot
                    inline_icon(ui, IconKind::Setup, tok.text_muted, 12.0);
                    let setup_display = truncate_ellipsis(&snap.setup_name, 24);
                    ui.label(
                        egui::RichText::new(setup_display)
                            .small()
                            .color(tok.text_primary),
                    )
                    .on_hover_text(format!("Active Setup: {}", snap.setup_name));
                    badge_pill(ui, &snap.wcs_label, BadgeTone::Info)
                        .on_hover_text(format!("Active Work Coordinate Offset: {}", snap.wcs_label));

                    status_bar_divider(ui, &tok);

                    // 3. Display Units
                    ui.label(
                        egui::RichText::new(format!("Units: {}", snap.units_label))
                            .small()
                            .color(tok.text_secondary),
                    )
                    .on_hover_text(format!(
                        "Project display units: {}",
                        match self.display_unit() {
                            DisplayUnit::Millimeter => "Millimeters (mm)",
                            DisplayUnit::Inch => "Inches (in)",
                        }
                    ));

                    status_bar_divider(ui, &tok);

                    // 4. Simulation Engine & Backend Summary
                    let sim_resp = ui
                        .add(
                            egui::Label::new(
                                egui::RichText::new(format!("Sim: {}", snap.sim_summary))
                                    .small()
                                    .color(tok.text_secondary),
                            )
                            .sense(Sense::click()),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(
                            "Active simulation engine & compute backend. Click to open Simulation Settings.",
                        );
                    if sim_resp.clicked() {
                        open_sim_settings = true;
                    }

                    // Right-aligned zone: MCP Server Toggle Pill + Active Job Progress/Cancel
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;

                        if status_bar_mcp_pill(ui, &tok, &snap).clicked() {
                            toggle_mcp_clicked = true;
                        }

                        status_bar_divider(ui, &tok);

                        if let Some(job_kind) = snap.active_job {
                            if status_bar_cancel_button(ui, &tok, job_kind).clicked() {
                                cancel_job = Some(job_kind);
                            }
                            if let Some(prog) = job_progress.as_ref() {
                                let bar_resp = status_bar_progress_bar(ui, &tok, prog);
                                if bar_resp.clicked() && job_kind == StatusBarJobKind::Simulating {
                                    focus_workspace_pane(
                                        &mut self.tree,
                                        WorkspacePane::SimulationTimeline,
                                    );
                                }
                            }
                            if let Some(lbl) = snap.active_job_label.as_deref() {
                                ui.label(
                                    egui::RichText::new(lbl)
                                        .small()
                                        .color(tok.text_primary),
                                );
                            }
                        } else {
                            ui.label(
                                egui::RichText::new("Ready")
                                    .small()
                                    .color(tok.text_muted),
                            );
                        }
                    });
                });
            });

        if open_sim_settings {
            self.modals
                .settings
                .open_section(SettingsSection::Simulation);
        }
        if let Some(kind) = cancel_job {
            match kind {
                StatusBarJobKind::Generating => self.cancel_generation_with_log(),
                StatusBarJobKind::Simulating => {
                    if let Some(tab) = self.tab_manager.active_tab_mut() {
                        if let Some(d) = tab.sim_panel.cancel_in_flight() {
                            tab.logs.push(format!(
                                "Cancelled in-flight simulation after {}.",
                                chip_project::format_exec_duration(d)
                            ));
                        } else {
                            tab.logs.push("Cancelled in-flight simulation.".to_string());
                        }
                    }
                }
                StatusBarJobKind::LoadingCad => {
                    self.cancel_in_flight_model_loads();
                    self.push_log("Cancelled in-flight CAD load.");
                }
            }
        }
        if toggle_mcp_clicked {
            let _ = self.toggle_mcp_server_from_status_bar(&ctx);
        }
    }
}

fn truncate_ascii_ellipsis(raw: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let clean = sanitize_client_label(raw);
    if clean.len() <= max_chars {
        return clean;
    }
    if max_chars <= 3 {
        return ".".repeat(max_chars);
    }
    let mut prefix = clean[..(max_chars - 3)].trim_end().to_string();
    if prefix.is_empty() {
        prefix = clean[..(max_chars - 3)].to_string();
    }
    format!("{prefix}...")
}

fn format_compact_duration_ascii(d: Duration) -> String {
    let secs = d.as_secs();
    if secs < 60 {
        format!("{secs}s")
    } else if secs < 3600 {
        format!("{}m {:02}s", secs / 60, secs % 60)
    } else {
        format!("{}h {:02}m", secs / 3600, (secs % 3600) / 60)
    }
}

fn classify_mcp_pill(telemetry: &GuiMcpTelemetry) -> (StatusBarMcpPillState, String) {
    match &telemetry.status {
        GuiMcpStatus::Running {
            bound_addr,
            endpoint_url,
            is_network_bind,
            ..
        } => {
            let port = bound_addr.port();
            let active_count = telemetry.sessions.active_count;
            if active_count > 0 {
                let primary_raw = telemetry
                    .sessions
                    .sessions
                    .first()
                    .map_or(FALLBACK_CLIENT_NAME, |s| s.client_name.as_str());
                let primary_agent_label =
                    truncate_ascii_ellipsis(primary_raw, MAX_PILL_AGENT_NAME_CHARS);
                let in_flight_tool = telemetry
                    .sessions
                    .sessions
                    .iter()
                    .find_map(|s| s.in_flight_tool.clone());
                let auth_suffix = if *is_network_bind { " [Auth]" } else { "" };
                let label = if active_count == 1 {
                    format!("MCP: {primary_agent_label} ({port}){auth_suffix}")
                } else {
                    format!("MCP: {active_count} Agents ({port}){auth_suffix}")
                };
                return (
                    StatusBarMcpPillState::ConnectedAgents {
                        port,
                        endpoint_url: endpoint_url.clone(),
                        active_agent_count: active_count,
                        primary_agent_label,
                        in_flight_tool,
                        is_network_auth: *is_network_bind,
                    },
                    label,
                );
            }

            if *is_network_bind {
                let host = bound_addr.ip().to_string();
                let label = format!("MCP: {host}:{port} [Auth]");
                (
                    StatusBarMcpPillState::RunningNetwork {
                        host,
                        port,
                        endpoint_url: endpoint_url.clone(),
                    },
                    label,
                )
            } else {
                let label = format!("MCP: 127.0.0.1:{port}");
                (
                    StatusBarMcpPillState::RunningLoopback {
                        port,
                        endpoint_url: endpoint_url.clone(),
                    },
                    label,
                )
            }
        }
        GuiMcpStatus::Error(msg) => (
            StatusBarMcpPillState::Error(msg.clone()),
            "MCP: Error".to_string(),
        ),
        GuiMcpStatus::Stopped => (StatusBarMcpPillState::Off, "MCP: Off".to_string()),
    }
}

/// Formats the plain-ASCII hover tooltip for the status bar MCP pill.
///
/// Security invariant: never accepts or formats any MCP bearer token value.
fn format_mcp_pill_tooltip(
    state: &StatusBarMcpPillState,
    telemetry: &GuiMcpTelemetry,
    configured_host: &str,
    configured_port: u16,
) -> String {
    let requires_bearer_auth = matches!(
        telemetry.status,
        GuiMcpStatus::Running {
            requires_bearer_auth: true,
            ..
        }
    );

    match state {
        StatusBarMcpPillState::RunningLoopback { endpoint_url, .. } => {
            let mut lines = vec![
                "Embedded MCP Server listening (Loopback)".to_string(),
                "Connected agents: 0".to_string(),
                format!("Endpoint: {endpoint_url}"),
            ];
            if requires_bearer_auth {
                lines.push("Auth: Bearer auth active".to_string());
            }
            lines.push(format!("Total calls: {}", telemetry.total_calls));
            lines.push("Click to stop embedded MCP server.".to_string());
            lines.join("\n")
        }
        StatusBarMcpPillState::RunningNetwork { endpoint_url, .. } => {
            let lines = [
                "Embedded MCP Server listening (Network + Bearer Auth)".to_string(),
                "Connected agents: 0".to_string(),
                format!("Endpoint: {endpoint_url}"),
                "Auth: Bearer auth active".to_string(),
                format!("Total calls: {}", telemetry.total_calls),
                "Click to stop embedded MCP server.".to_string(),
            ];
            lines.join("\n")
        }
        StatusBarMcpPillState::ConnectedAgents {
            endpoint_url,
            active_agent_count,
            is_network_auth,
            ..
        } => {
            let scope = if *is_network_auth {
                "Network + Bearer Auth"
            } else {
                "Loopback"
            };
            let mut lines = vec![format!(
                "Embedded MCP Server connected ({active_agent_count} active, {scope})"
            )];
            for session in telemetry
                .sessions
                .sessions
                .iter()
                .take(MAX_TOOLTIP_AGENT_LINES)
            {
                let name = session.display_name_with_version();
                let dur = format_compact_duration_ascii(session.connected_duration());
                let active_tool = match &session.in_flight_tool {
                    Some(tool) => format!(", running {tool}"),
                    None => String::new(),
                };
                lines.push(format!(
                    "- {name} (connected {dur}, {} reqs, {} tools{active_tool})",
                    session.request_count, session.tool_call_count
                ));
            }
            let hidden = telemetry
                .sessions
                .sessions
                .len()
                .saturating_sub(MAX_TOOLTIP_AGENT_LINES);
            if hidden > 0 {
                lines.push(format!("... and {hidden} more connected agent(s)"));
            }
            lines.push(format!("Endpoint: {endpoint_url}"));
            if *is_network_auth || requires_bearer_auth {
                lines.push("Auth: Bearer auth active".to_string());
            }
            lines.push(format!("Total calls: {}", telemetry.total_calls));
            lines.push("Click to stop embedded MCP server.".to_string());
            lines.join("\n")
        }
        StatusBarMcpPillState::Error(err) => {
            format!("Embedded MCP Server error: {err}\nClick to retry or open MCP Server settings.")
        }
        StatusBarMcpPillState::Off => {
            format!(
                "Embedded MCP Server stopped.\nConfigured endpoint: {configured_host}:{configured_port}\nClick to start."
            )
        }
    }
}

fn status_bar_divider(ui: &mut Ui, tok: &ThemeTokens) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(1.0, 12.0), Sense::hover());
    if ui.is_rect_visible(rect) {
        ui.painter().line_segment(
            [rect.center_top(), rect.center_bottom()],
            Stroke::new(1.0, tok.border),
        );
    }
}

fn status_bar_cancel_button(ui: &mut Ui, tok: &ThemeTokens, kind: StatusBarJobKind) -> Response {
    let tip = match kind {
        StatusBarJobKind::Generating => "Cancel in-flight toolpath generation",
        StatusBarJobKind::Simulating => "Cancel in-flight stock simulation",
        StatusBarJobKind::LoadingCad => "Cancel in-flight CAD model load",
    };
    let font = FontId::proportional(10.5);
    let galley = ui
        .painter()
        .layout_no_wrap("Cancel".to_owned(), font.clone(), tok.error_fg);
    let size = Vec2::new(galley.size().x + 10.0, 17.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        let (bg, border, fg) = if resp.hovered() {
            (tok.error_bg, tok.error_fg, tok.error_fg)
        } else {
            (tok.card_bg, tok.error_border, tok.error_fg)
        };
        ui.painter().rect(
            rect,
            CornerRadius::same(4),
            bg,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );
        let paint_galley = ui.painter().layout_no_wrap("Cancel".to_owned(), font, fg);
        let text_pos = Pos2::new(
            rect.center().x - paint_galley.size().x * 0.5,
            rect.center().y - paint_galley.size().y * 0.5,
        );
        ui.painter().galley(text_pos, paint_galley, fg);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tip)
}

fn status_bar_progress_bar(
    ui: &mut Ui,
    tok: &ThemeTokens,
    progress: &ToolbarJobProgress,
) -> Response {
    let size = Vec2::new(64.0, 14.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        painter.rect(
            rect,
            CornerRadius::same(3),
            tok.card_bg,
            Stroke::new(1.0, tok.border),
            StrokeKind::Inside,
        );
        let inner = rect.shrink(1.0);
        let frac = progress.fraction.clamp(0.0, 1.0);
        let fill_w = (inner.width() * frac).clamp(0.0, inner.width());
        if fill_w > 0.5 {
            let fill_rect = egui::Rect::from_min_size(inner.min, Vec2::new(fill_w, inner.height()));
            painter.rect_filled(fill_rect, CornerRadius::same(2), tok.accent);
        }
    }
    resp.on_hover_text(&progress.tooltip)
}

fn status_bar_mcp_pill(ui: &mut Ui, tok: &ThemeTokens, snap: &StatusBarSnapshot) -> Response {
    let tone = snap.mcp_state.badge_tone();
    let dot_color = match &snap.mcp_state {
        StatusBarMcpPillState::RunningLoopback { .. }
        | StatusBarMcpPillState::RunningNetwork { .. } => tok.clean_fg,
        StatusBarMcpPillState::ConnectedAgents { .. } => tok.info_fg,
        StatusBarMcpPillState::Error(_) => tok.error_fg,
        StatusBarMcpPillState::Off => tok.text_muted,
    };

    let (base_bg, base_border, base_fg) = tone.colors(tok);
    let font = FontId::proportional(10.5);
    let galley = ui
        .painter()
        .layout_no_wrap(snap.mcp_pill_label.clone(), font.clone(), base_fg);
    let dot_space = 11.0_f32;
    let pill_w = galley.size().x + dot_space + 12.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(pill_w, 18.0), Sense::click());

    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered();
        let (bg, border, fg) = if hovered {
            (base_bg, tok.accent, base_fg)
        } else {
            (base_bg, base_border, base_fg)
        };
        let painter = ui.painter();
        painter.rect(
            rect,
            CornerRadius::same(4),
            bg,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );
        let dot_center = Pos2::new(rect.left() + 8.0, rect.center().y);
        painter.circle_filled(dot_center, 3.0, dot_color);

        let paint_galley = painter.layout_no_wrap(snap.mcp_pill_label.clone(), font, fg);
        let text_pos = Pos2::new(
            rect.left() + 15.0,
            rect.center().y - paint_galley.size().y * 0.5,
        );
        painter.galley(text_pos, paint_galley, fg);
    }

    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(&snap.mcp_tooltip)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::theme::{AppTheme, apply_theme};

    fn collect_texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, egui::Rect)> {
        fn visit(shape: &egui::Shape, out: &mut Vec<(String, egui::Rect)>) {
            match shape {
                egui::Shape::Text(ts) => {
                    out.push((ts.galley.text().to_string(), ts.visual_bounding_rect()));
                }
                egui::Shape::Vec(v) => {
                    for s in v {
                        visit(s, out);
                    }
                }
                _ => {}
            }
        }
        let mut out = Vec::new();
        for cs in shapes {
            visit(&cs.shape, &mut out);
        }
        out
    }

    fn click_at(pos: egui::Pos2) -> Vec<egui::Event> {
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            },
        ]
    }

    #[test]
    fn status_bar_height_stays_stable_across_30_frames_of_busy_idle_and_mcp_states() {
        for theme in [AppTheme::Dark, AppTheme::Light] {
            let ctx = egui::Context::default();
            apply_theme(&ctx, theme);
            let mut app = ChipCutterApp::new_headless_for_test(&ctx);
            app.theme = theme;
            app.configure_mcp_prefs_headless("127.0.0.1", 0, None);

            let mut heights = Vec::with_capacity(30);
            for frame in 0..30 {
                match frame {
                    5 => {
                        app.tab_manager
                            .active_tab_mut()
                            .expect("active tab")
                            .workers
                            .loading_in_flight = true;
                    }
                    10 => {
                        app.tab_manager
                            .active_tab_mut()
                            .expect("active tab")
                            .workers
                            .loading_in_flight = false;
                        assert!(app.toggle_mcp_server_from_status_bar(&ctx));
                    }
                    18 => {
                        assert!(!app.toggle_mcp_server_from_status_bar(&ctx));
                    }
                    22 => {
                        if let Ok(mut guard) = app.mcp.telemetry.lock() {
                            guard.status = GuiMcpStatus::Error("port in use".to_string());
                        }
                    }
                    26 => {
                        if let Ok(mut guard) = app.mcp.telemetry.lock() {
                            guard.status = GuiMcpStatus::Stopped;
                        }
                    }
                    _ => {}
                }

                let mut panel_rect = None;
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(1280.0, 800.0),
                        )),
                        time: Some(frame as f64 * 0.016),
                        ..Default::default()
                    },
                    |ui| {
                        app.draw_bottom_status_bar(ui);
                        let resp = egui::CentralPanel::default().show(ui, |_ui| {});
                        panel_rect = Some(resp.response.rect);
                    },
                );
                out.textures_delta.clear();
                let central = panel_rect.expect("central panel rect");
                let status_h = 800.0 - central.bottom();
                heights.push(status_h);
            }

            let base = heights[2];
            assert!(
                (base - STATUS_BAR_HEIGHT).abs() <= 2.0,
                "theme={theme:?}: expected bottom status bar height near {STATUS_BAR_HEIGHT}, got {base}"
            );
            for (idx, &h) in heights.iter().enumerate().skip(3) {
                let dh = (h - base).abs();
                assert!(
                    dh <= 1.0,
                    "theme={theme:?} frame={idx}: bottom status bar drifted by dh={dh:.2} ({h:.2} vs {base:.2})"
                );
            }
            app.stop_embedded_mcp_server();
        }
    }

    #[test]
    fn status_bar_cancel_button_cancels_in_flight_load() {
        let ctx = egui::Context::default();
        let mut app = ChipCutterApp::new_headless_for_test(&ctx);
        app.tab_manager
            .active_tab_mut()
            .expect("active tab")
            .workers
            .loading_in_flight = true;

        let run_frame = |app: &mut ChipCutterApp, events: Vec<egui::Event>, t: f64| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1280.0, 800.0),
                    )),
                    time: Some(t),
                    events,
                    ..Default::default()
                },
                |ui| {
                    app.draw_bottom_status_bar(ui);
                    egui::CentralPanel::default().show(ui, |_ui| {});
                },
            );
            out.textures_delta.clear();
            collect_texts(&out.shapes)
        };

        let texts = run_frame(&mut app, Vec::new(), 0.1);
        assert!(texts.iter().any(|(t, _)| t == "Loading CAD..."));
        let cancel_pos = texts
            .iter()
            .find(|(t, _)| t == "Cancel")
            .expect("expected inline Cancel button while loading CAD")
            .1
            .center();
        let _ = run_frame(&mut app, click_at(cancel_pos), 0.2);
        assert!(
            !app.tab_manager
                .active_tab()
                .expect("active tab")
                .workers
                .loading_in_flight,
            "clicking inline Cancel button must cancel in-flight CAD load"
        );
    }

    #[test]
    fn mcp_pill_classification_preserves_zero_agent_labels_and_distinguishes_connected_agents() {
        use std::net::SocketAddr;
        use std::time::Instant;

        use chip_mcp::{HttpServerConfig, McpSessionInfo, McpSessionsSnapshot};

        let secret = "deadbeef_super_secret_bearer_token_9876543210";
        let lo_addr = SocketAddr::from(([127, 0, 0, 1], 7843));
        let net_addr = SocketAddr::from(([0, 0, 0, 0], 7849));

        // 1. Stopped
        let stopped = GuiMcpTelemetry::default();
        let (st_off, lbl_off) = classify_mcp_pill(&stopped);
        assert_eq!(st_off, StatusBarMcpPillState::Off);
        assert_eq!(st_off.badge_tone(), BadgeTone::Neutral);
        assert_eq!(lbl_off, "MCP: Off");

        // 2. Listening loopback (0 agents)
        let listening_lo = GuiMcpTelemetry {
            status: GuiMcpStatus::Running {
                bound_addr: lo_addr,
                endpoint_url: "http://127.0.0.1:7843/mcp".to_string(),
                requires_bearer_auth: false,
                is_network_bind: false,
            },
            active_config: Some(HttpServerConfig::loopback(7843)),
            total_calls: 0,
            recent_calls: Default::default(),
            sessions: McpSessionsSnapshot::default(),
        };
        let (st_lo, lbl_lo) = classify_mcp_pill(&listening_lo);
        assert_eq!(st_lo.badge_tone(), BadgeTone::Clean);
        assert_eq!(lbl_lo, "MCP: 127.0.0.1:7843");

        // 3. Listening network (0 agents)
        let listening_net = GuiMcpTelemetry {
            status: GuiMcpStatus::Running {
                bound_addr: net_addr,
                endpoint_url: "http://0.0.0.0:7849/mcp".to_string(),
                requires_bearer_auth: true,
                is_network_bind: true,
            },
            active_config: Some(HttpServerConfig {
                host: "0.0.0.0".to_string(),
                port: 7849,
                auth_token: Some(secret.to_string()),
                ..HttpServerConfig::default()
            }),
            total_calls: 0,
            recent_calls: Default::default(),
            sessions: McpSessionsSnapshot::default(),
        };
        let (st_net, lbl_net) = classify_mcp_pill(&listening_net);
        assert_eq!(st_net.badge_tone(), BadgeTone::Clean);
        assert_eq!(lbl_net, "MCP: 0.0.0.0:7849 [Auth]");

        // 4. Single connected agent (loopback) with long name -> truncated ASCII, Info tone
        let now = Instant::now();
        let mut connected_one = listening_lo.clone();
        connected_one.sessions = McpSessionsSnapshot {
            active_count: 1,
            sessions: vec![McpSessionInfo {
                session_id: "chipmcp-111111111111111111111111".to_string(),
                client_name: "VeryLongExternalAutomationAgentName".to_string(),
                client_version: Some("1.5.0".to_string()),
                connected_at: now,
                last_activity_at: now,
                request_count: 4,
                tool_call_count: 2,
                in_flight_tool: Some("simulate".to_string()),
            }],
            next_expiry_in: Some(Duration::from_secs(120)),
            stateless_request_count: 0,
        };
        let (st_c1, lbl_c1) = classify_mcp_pill(&connected_one);
        assert_eq!(st_c1.badge_tone(), BadgeTone::Info);
        assert!(lbl_c1.is_ascii());
        assert_eq!(lbl_c1, "MCP: VeryLongExterna... (7843)");
        let tip_c1 = format_mcp_pill_tooltip(&st_c1, &connected_one, "127.0.0.1", 7843);
        assert!(tip_c1.contains("VeryLongExternalAutomationAgentName 1.5.0"));
        assert!(tip_c1.contains("running simulate"));
        assert!(tip_c1.contains("Click to stop embedded MCP server."));

        // 5. Multiple connected agents in authenticated network mode -> zero bearer token exposure!
        let mut connected_net_two = listening_net.clone();
        connected_net_two.sessions = McpSessionsSnapshot {
            active_count: 2,
            sessions: vec![
                McpSessionInfo {
                    session_id: "chipmcp-aaaaaaaaaaaaaaaaaaaaaaaa".to_string(),
                    client_name: "Antigravity".to_string(),
                    client_version: Some("2.0".to_string()),
                    connected_at: now,
                    last_activity_at: now,
                    request_count: 3,
                    tool_call_count: 1,
                    in_flight_tool: None,
                },
                McpSessionInfo {
                    session_id: "chipmcp-bbbbbbbbbbbbbbbbbbbbbbbb".to_string(),
                    client_name: "Cursor".to_string(),
                    client_version: None,
                    connected_at: now,
                    last_activity_at: now,
                    request_count: 1,
                    tool_call_count: 0,
                    in_flight_tool: None,
                },
            ],
            next_expiry_in: Some(Duration::from_secs(90)),
            stateless_request_count: 0,
        };
        let (st_c2, lbl_c2) = classify_mcp_pill(&connected_net_two);
        assert_eq!(st_c2.badge_tone(), BadgeTone::Info);
        assert_eq!(lbl_c2, "MCP: 2 Agents (7849) [Auth]");
        assert!(!lbl_c2.contains(secret));
        let tip_c2 = format_mcp_pill_tooltip(&st_c2, &connected_net_two, "0.0.0.0", 7849);
        assert!(tip_c2.contains("Bearer auth active"));
        assert!(tip_c2.contains("Antigravity 2.0"));
        assert!(tip_c2.contains("Cursor"));
        assert!(!tip_c2.contains(secret));

        // 6. Error
        let err_tel = GuiMcpTelemetry {
            status: GuiMcpStatus::Error("port in use".to_string()),
            ..GuiMcpTelemetry::default()
        };
        let (st_err, lbl_err) = classify_mcp_pill(&err_tel);
        assert_eq!(st_err.badge_tone(), BadgeTone::Error);
        assert_eq!(lbl_err, "MCP: Error");
    }
}
