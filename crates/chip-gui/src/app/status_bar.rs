//! Persistent docked Bottom Status Bar with active job progress/cancel, workspace telemetry,
//! and clickable **MCP Server** toggle pill (`M144`, Backlog 7.4, `specs/13-mcp-automation.md` §8).

use chip_math::DisplayUnit;
use chip_mcp::HttpServerConfig;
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
    Error(String),
}

/// Active background job classification displayed in the bottom status bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusBarJobKind {
    Generating,
    Simulating,
    LoadingCad,
}

/// Read-only structured snapshot of the bottom status bar telemetry (shared by UI rendering and
/// headless/BDD verification).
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
}

impl ChipCutterApp {
    /// Computes the current structured telemetry snapshot rendered in the bottom status bar.
    #[must_use]
    pub fn status_bar_snapshot(&self) -> StatusBarSnapshot {
        let dirty = self.is_project_dirty();
        let active_setup = self.project.setups.get(self.selection.active_setup_idx);
        let setup_name = active_setup.map_or_else(|| "No Setup".to_string(), |s| s.name.clone());
        let wcs_label = active_setup.map_or_else(
            || "G54".to_string(),
            |s| s.wcs_slot.short_code().to_string(),
        );
        let units_label = match self.project.display_units {
            DisplayUnit::Millimeter => "mm",
            DisplayUnit::Inch => "in",
        };

        let engine_label = match self.sim_panel.engine {
            SimEngineKind::Heightmap if active_setup.is_some_and(|s| s.rotary.is_enabled()) => {
                "Cylindrical"
            }
            SimEngineKind::Heightmap => "Heightmap",
            SimEngineKind::TriDexel => "Tri-Dexel",
        };
        let backend_label = if let Some(res) = &self.sim_panel.active_result
            && self.sim_panel.active_setup_idx == self.selection.active_setup_idx
        {
            if res.active_backend.is_gpu {
                "GPU"
            } else {
                "CPU"
            }
        } else if self.sim_panel.backend_choice == SimComputeBackendChoice::Cpu {
            "CPU"
        } else if self.sim_panel.gpu_adapter_info().is_some() {
            "GPU"
        } else {
            "CPU"
        };
        let sim_summary = format!("{engine_label} ({backend_label})");

        let (active_job, active_job_label) = if self.workers.dispatcher.is_busy() {
            let label = match self.workers.dispatcher.batch_progress() {
                Some(p) if p.total > 0 => {
                    format!("Generating {}/{}...", p.completed, p.total)
                }
                _ => "Generating...".to_string(),
            };
            (Some(StatusBarJobKind::Generating), Some(label))
        } else if self.sim_panel.is_busy() {
            let label = match self.sim_panel.in_flight_progress() {
                Some(p) => format!("Simulating {}%...", p.percent_rounded()),
                None => "Simulating...".to_string(),
            };
            (Some(StatusBarJobKind::Simulating), Some(label))
        } else if self.workers.loading_in_flight {
            (
                Some(StatusBarJobKind::LoadingCad),
                Some("Loading CAD...".to_string()),
            )
        } else {
            (None, None)
        };

        let telemetry = self.mcp_telemetry_snapshot();
        let (mcp_state, mcp_pill_label) = classify_mcp_pill(&telemetry);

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
        }
    }

    /// Handles a click on the bottom status bar's **MCP Server** toggle pill.
    ///
    /// - When running: stops the embedded MCP server and sets `prefs.mcp_enabled = false`.
    /// - When stopped or in error: builds a candidate [`HttpServerConfig`] from `prefs` and
    ///   validates it via [`HttpServerConfig::validate`]:
    ///   - If valid: sets `prefs.mcp_enabled = true` and starts the server.
    ///   - If invalid (e.g., non-loopback bind without a bearer token): refuses to bind, keeps
    ///     `prefs.mcp_enabled = false`, and opens `Application Settings -> MCP Server` so the
    ///     user can configure or generate a bearer token safely.
    ///
    /// Returns `true` if the embedded MCP server is running after handling the click.
    pub fn toggle_mcp_server_from_status_bar(&mut self, ctx: &egui::Context) -> bool {
        if self.is_mcp_server_running() {
            self.stop_embedded_mcp_server();
            self.session.prefs.mcp_enabled = false;
            return false;
        }

        let was_error = matches!(self.mcp_telemetry_snapshot().status, GuiMcpStatus::Error(_));

        let normalized_token = self
            .session
            .prefs
            .mcp_auth_token
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_string);
        let candidate_cfg = HttpServerConfig {
            host: self.session.prefs.mcp_bind_host.clone(),
            port: self.session.prefs.mcp_port,
            auth_token: normalized_token,
            ..HttpServerConfig::default()
        };

        match candidate_cfg.validate() {
            Ok(_) => {
                self.session.prefs.mcp_enabled = true;
                match self.apply_mcp_settings_from_prefs(ctx) {
                    Ok(()) => self.is_mcp_server_running(),
                    Err(_) => {
                        self.session.prefs.mcp_enabled = false;
                        if was_error {
                            self.modals
                                .settings
                                .open_section(SettingsSection::McpServer);
                        }
                        false
                    }
                }
            }
            Err(err) => {
                self.session.prefs.mcp_enabled = false;
                self.modals
                    .settings
                    .open_section(SettingsSection::McpServer);
                self.logs.push(format!(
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
        self.session.prefs.mcp_enabled = false;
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
        let snap = self.status_bar_snapshot();
        let telemetry = self.mcp_telemetry_snapshot();
        let job_progress = resolve_toolbar_job_progress(
            self.workers.dispatcher.batch_progress(),
            self.sim_panel.in_flight_progress(),
        );
        let project_tooltip = match &self.session.project_file_path {
            Some(p) if snap.dirty => {
                format!(
                    "Project '{}' has unsaved changes ({})",
                    self.project.project_name,
                    p.display()
                )
            }
            Some(p) => format!(
                "Project '{}' saved at {}",
                self.project.project_name,
                p.display()
            ),
            None if snap.dirty => {
                format!(
                    "Project '{}' has unsaved changes (not saved to disk yet)",
                    self.project.project_name
                )
            }
            None => format!("Project '{}' (clean)", self.project.project_name),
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
                        match self.project.display_units {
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

                        if status_bar_mcp_pill(ui, &tok, &snap, &telemetry, &self.session.prefs)
                            .clicked()
                        {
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
                    if let Some(d) = self.sim_panel.cancel_in_flight() {
                        self.logs.push(format!(
                            "Cancelled in-flight simulation after {}.",
                            chip_project::format_exec_duration(d)
                        ));
                    } else {
                        self.logs
                            .push("Cancelled in-flight simulation.".to_string());
                    }
                }
                StatusBarJobKind::LoadingCad => {
                    self.cancel_in_flight_model_loads();
                    self.logs.push("Cancelled in-flight CAD load.".to_string());
                }
            }
        }
        if toggle_mcp_clicked {
            let _ = self.toggle_mcp_server_from_status_bar(&ctx);
        }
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
            if *is_network_bind {
                let host = bound_addr.ip().to_string();
                let port = bound_addr.port();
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
                let port = bound_addr.port();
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

fn status_bar_mcp_pill(
    ui: &mut Ui,
    tok: &ThemeTokens,
    snap: &StatusBarSnapshot,
    telemetry: &GuiMcpTelemetry,
    prefs: &crate::prefs::UserPreferences,
) -> Response {
    let (tone, dot_color, tooltip) = match &snap.mcp_state {
        StatusBarMcpPillState::RunningLoopback { endpoint_url, .. } => (
            BadgeTone::Clean,
            tok.clean_fg,
            format!(
                "Embedded MCP Server running (Loopback)\nEndpoint: {endpoint_url}\nTotal calls: {}\nClick to stop.",
                telemetry.total_calls
            ),
        ),
        StatusBarMcpPillState::RunningNetwork { endpoint_url, .. } => (
            BadgeTone::Clean,
            tok.clean_fg,
            format!(
                "Embedded MCP Server running (Network + Bearer Auth)\nEndpoint: {endpoint_url}\nTotal calls: {}\nClick to stop.",
                telemetry.total_calls
            ),
        ),
        StatusBarMcpPillState::Error(err) => (
            BadgeTone::Error,
            tok.error_fg,
            format!(
                "Embedded MCP Server error: {err}\nClick to retry or open MCP Server settings."
            ),
        ),
        StatusBarMcpPillState::Off => (
            BadgeTone::Neutral,
            tok.text_muted,
            format!(
                "Embedded MCP Server stopped.\nConfigured endpoint: {}:{}\nClick to start.",
                prefs.mcp_bind_host, prefs.mcp_port
            ),
        ),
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
        .on_hover_text(tooltip)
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
                    5 => app.workers.loading_in_flight = true,
                    10 => {
                        app.workers.loading_in_flight = false;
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
        app.workers.loading_in_flight = true;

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
            !app.workers.loading_in_flight,
            "clicking inline Cancel button must cancel in-flight CAD load"
        );
    }
}
