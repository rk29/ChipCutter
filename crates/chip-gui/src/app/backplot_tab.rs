//! First-class dedicated external G-Code Backplot document tab (`TabContent::GCodeBackplot`,
//! `[NC]`) and its purpose-built 4-pane workspace layout (`p64-m3`).
//!
//! Layout (`egui_tiles::Tree<BackplotPane>`):
//! - Top row (76% height): Left = Interactive G-Code Listing + docked Playback Scrubber Bar (28%)
//!   | Center = 3D Backplot Viewport + clean Backplot HUD (46%) | Right = Collapsible
//!   `DisplayUnit`-aware Backplot Configuration Inspector (26%)
//! - Bottom row (24% height): Backplot Verification Diagnostics & Log

use std::path::{Path, PathBuf};

use chip_gcode::UnitsFallback;
use egui_tiles::{Linear, LinearDir, Shares, TileId, Tiles, Tree};

use crate::{
    app::{ChipCutterApp, backplot::BackplotSessionState, tabs::TabId},
    camera::{CadCamera, MousePreset, OrbitMode},
    panels::{
        backplot_inspector::{BackplotInspectorAction, show_backplot_inspector_with_unit},
        backplot_listing::{BackplotListingAction, show_backplot_listing_ui},
        diagnostics::{BackplotDiagnosticsAction, show_backplot_diagnostics_panel},
    },
    theme::{AppTheme, ThemeTokens},
    viewport::{HighlightState, draw_view_cube_overlay},
    widgets::{IconKind, hud_toggle_pill, icon_button},
};

/// Dockable panes inside a dedicated `[NC]` Backplot workspace tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackplotPane {
    GCodeListing,
    Viewport3D,
    Inspector,
    DiagnosticsLog,
}

impl BackplotPane {
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::GCodeListing => "G-Code Listing",
            Self::Viewport3D => "3D Backplot Viewport",
            Self::Inspector => "Backplot Inspector",
            Self::DiagnosticsLog => "Diagnostics & Log",
        }
    }
}

/// Builds the dedicated 4-zone Backplot workspace tree:
/// - Top row (76%): `GCodeListing` (28%) | `Viewport3D` (46%) | `Inspector` (26%)
/// - Bottom row (24%): `DiagnosticsLog` (100%)
#[must_use]
pub fn create_default_backplot_tree() -> Tree<BackplotPane> {
    let mut tiles: Tiles<BackplotPane> = Tiles::default();
    let listing: TileId = tiles.insert_pane(BackplotPane::GCodeListing);
    let viewport: TileId = tiles.insert_pane(BackplotPane::Viewport3D);
    let inspector: TileId = tiles.insert_pane(BackplotPane::Inspector);
    let diagnostics: TileId = tiles.insert_pane(BackplotPane::DiagnosticsLog);

    let mut top_shares = Shares::default();
    top_shares.set_share(listing, 0.28);
    top_shares.set_share(viewport, 0.46);
    top_shares.set_share(inspector, 0.26);

    let top_row = tiles.insert_container(Linear {
        children: vec![listing, viewport, inspector],
        dir: LinearDir::Horizontal,
        shares: top_shares,
    });

    let mut root_shares = Shares::default();
    root_shares.set_share(top_row, 0.76);
    root_shares.set_share(diagnostics, 0.24);

    let root = tiles.insert_container(Linear {
        children: vec![top_row, diagnostics],
        dir: LinearDir::Vertical,
        shares: root_shares,
    });

    Tree::new(
        egui::Id::unique("chipcutter_backplot_workspace"),
        root,
        tiles,
    )
}

/// Completely isolated first-class external G-Code Backplot document tab (`[NC]`).
pub struct BackplotTab {
    pub id: TabId,
    pub session: BackplotSessionState,
    pub canonical_source_path: Option<PathBuf>,
    pub camera: CadCamera,
    pub highlight: HighlightState,
    pub logs: Vec<String>,
    pub tree: Tree<BackplotPane>,
}

impl Drop for BackplotTab {
    fn drop(&mut self) {
        self.session.cancel_in_flight();
        self.session.sim_panel.cancel_in_flight();
    }
}

impl BackplotTab {
    /// Creates a new isolated [`BackplotTab`] inheriting user navigation/display preferences.
    pub fn new(
        id: TabId,
        session: BackplotSessionState,
        canonical_source_path: Option<PathBuf>,
        theme: AppTheme,
        mouse_preset: MousePreset,
        orbit_mode: OrbitMode,
        orthographic: bool,
    ) -> Self {
        let mut camera = CadCamera {
            mouse_preset,
            ..CadCamera::default()
        };
        camera.set_orbit_mode(orbit_mode);
        if !orthographic && camera.projection.is_orthographic() {
            camera.toggle_projection();
        }
        let highlight = HighlightState {
            theme,
            show_toolpaths: true,
            show_rapids: true,
            show_stock: true,
            show_fixtures: false,
            ghost_part: false,
            ..HighlightState::default()
        };
        Self {
            id,
            session,
            canonical_source_path,
            camera,
            highlight,
            logs: Vec::new(),
            tree: create_default_backplot_tree(),
        }
    }

    #[must_use]
    pub fn display_title(&self) -> String {
        if self.session.source_label.trim().is_empty() {
            "G-Code Backplot".to_string()
        } else {
            self.session.source_label.clone()
        }
    }

    #[must_use]
    pub fn tooltip_text(&self) -> String {
        match &self.session.file_path {
            Some(p) => format!("G-Code Backplot — {}", p.display()),
            None => format!("G-Code Backplot — {}", self.display_title()),
        }
    }

    #[must_use]
    pub fn matches_canonical_path(&self, canonical: &Path) -> bool {
        self.canonical_source_path
            .as_deref()
            .is_some_and(|p| p == canonical)
    }

    pub fn reset_layout(&mut self) {
        self.tree = create_default_backplot_tree();
    }
}

struct BackplotPaneBehavior<'a> {
    app: &'a mut ChipCutterApp,
}

impl egui_tiles::Behavior<BackplotPane> for BackplotPaneBehavior<'_> {
    fn tab_title_for_pane(&mut self, pane: &BackplotPane) -> egui::WidgetText {
        pane.title().into()
    }

    fn pane_ui(
        &mut self,
        ui: &mut egui::Ui,
        _tile_id: egui_tiles::TileId,
        pane: &mut BackplotPane,
    ) -> egui_tiles::UiResponse {
        match *pane {
            BackplotPane::GCodeListing => self.ui_listing(ui),
            BackplotPane::Viewport3D => self.ui_viewport(ui),
            BackplotPane::Inspector => self.ui_inspector(ui),
            BackplotPane::DiagnosticsLog => self.ui_diagnostics(ui),
        }
        egui_tiles::UiResponse::None
    }
}

impl BackplotPaneBehavior<'_> {
    fn ui_listing(&mut self, ui: &mut egui::Ui) {
        let mut act: Option<BackplotListingAction> = None;
        egui::Frame::NONE.inner_margin(6.0).show(ui, |ui| {
            if let Some(bp_tab) = self.app.tab_manager.active_backplot_tab_mut() {
                act = show_backplot_listing_ui(
                    ui,
                    &mut bp_tab.session,
                    Some(&mut bp_tab.highlight.show_toolpaths),
                );
            }
        });
        if let Some(a) = act {
            self.app.handle_backplot_listing_action(a);
        }
    }

    fn ui_viewport(&mut self, ui: &mut egui::Ui) {
        self.app.render_backplot_3d_viewport_ui(ui);
    }

    fn ui_inspector(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let unit = self.app.display_unit();
        let mut bp_action: Option<BackplotInspectorAction> = None;
        egui::Frame::NONE.inner_margin(8.0).show(ui, |ui| {
            if let Some(bp_tab) = self.app.tab_manager.active_backplot_tab_mut() {
                bp_action = show_backplot_inspector_with_unit(
                    ui,
                    &mut bp_tab.session,
                    &self.app.global_tools,
                    &self.app.machines,
                    unit,
                );
            }
        });
        if let Some(act) = bp_action {
            self.app.handle_backplot_inspector_action(act, &ctx);
        }
    }

    fn ui_diagnostics(&mut self, ui: &mut egui::Ui) {
        let mut bp_act: Option<BackplotDiagnosticsAction> = None;
        egui::Frame::NONE.inner_margin(6.0).show(ui, |ui| {
            if let Some(bp_tab) = self.app.tab_manager.active_backplot_tab() {
                bp_act = show_backplot_diagnostics_panel(ui, &bp_tab.session, &bp_tab.logs);
            }
        });
        if let Some(act) = bp_act {
            match act {
                BackplotDiagnosticsAction::JumpToSimDiagnostic(diag) => {
                    self.app.jump_to_backplot_diagnostic(&diag);
                }
                BackplotDiagnosticsAction::JumpToGCodeLine(ln) => {
                    self.app.jump_to_backplot_line(ln);
                }
            }
        }
    }
}

impl ChipCutterApp {
    /// Dispatches actions emitted by [`show_backplot_listing_ui`] or the playback bar.
    pub(crate) fn handle_backplot_listing_action(&mut self, action: BackplotListingAction) {
        match action {
            BackplotListingAction::SelectLine(ln) => {
                self.jump_to_backplot_line(ln);
            }
            BackplotListingAction::StepIssue(delta) => {
                let _ = self.step_backplot_issue(delta);
            }
            BackplotListingAction::StepMove(delta) => {
                if let Some(bp_tab) = self.tab_manager.active_backplot_tab_mut()
                    && bp_tab.session.step_move(delta)
                    && let Some(tip) = bp_tab.session.active_cutter_tip_wcs()
                {
                    bp_tab.camera.target_mm = tip;
                }
                self.sync_viewport_scene_state();
            }
            BackplotListingAction::TogglePlay => {
                if let Some(bp_tab) = self.tab_manager.active_backplot_tab_mut() {
                    bp_tab.session.toggle_playback();
                }
                self.sync_viewport_scene_state();
            }
        }
    }

    /// Dispatches actions emitted by [`show_backplot_inspector_with_unit`].
    pub(crate) fn handle_backplot_inspector_action(
        &mut self,
        action: BackplotInspectorAction,
        ctx: &egui::Context,
    ) {
        match action {
            BackplotInspectorAction::ReVerify => {
                self.trigger_backplot_reverify(ctx);
            }
            BackplotInspectorAction::CancelVerify => {
                if let Some(bp_tab) = self.tab_manager.active_backplot_tab_mut() {
                    bp_tab.session.cancel_in_flight();
                    bp_tab
                        .logs
                        .push("Cancelled in-flight backplot verification.".to_string());
                }
            }
            BackplotInspectorAction::ReloadFromDisk => {
                if let Err(err) = self.reload_active_backplot_from_disk(ctx) {
                    self.push_log(format!("Backplot reload error: {err}"));
                }
            }
            BackplotInspectorAction::ExportReportJson => {
                self.export_backplot_report_json_dialog();
            }
            BackplotInspectorAction::LoadTargetCad(path) => {
                if let Err(err) = self.load_backplot_target_cad_file(&path) {
                    self.push_log(format!("Backplot Target CAD error: {err}"));
                } else {
                    self.trigger_backplot_reverify(ctx);
                }
            }
            BackplotInspectorAction::ClearTargetCad => {
                self.clear_backplot_target_cad();
                self.trigger_backplot_reverify(ctx);
            }
            BackplotInspectorAction::ReturnToProject | BackplotInspectorAction::CloseTab => {
                self.exit_gcode_backplot_mode();
            }
        }
    }

    /// Renders the dedicated 4-zone Backplot workspace inside `egui::CentralPanel`.
    pub(crate) fn draw_backplot_central_panel(&mut self, ui: &mut egui::Ui, _ctx: &egui::Context) {
        let tok = ThemeTokens::for_theme(self.theme);
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(tok.app_bg))
            .show(ui, |ui| {
                let mut tree = {
                    let Some(bp_tab) = self.tab_manager.active_backplot_tab_mut() else {
                        return;
                    };
                    std::mem::replace(
                        &mut bp_tab.tree,
                        Tree::empty(egui::Id::unique("backplot_tree_placeholder")),
                    )
                };
                let mut behavior = BackplotPaneBehavior { app: self };
                tree.ui(&mut behavior, ui);
                if let Some(bp_tab) = self.tab_manager.active_backplot_tab_mut() {
                    bp_tab.tree = tree;
                }
            });
    }

    /// Renders the 3D Viewport and clean Backplot-only HUD for the active `BackplotTab`.
    pub(crate) fn render_backplot_3d_viewport_ui(&mut self, ui: &mut egui::Ui) {
        let avail = ui.available_rect_before_wrap();
        let response = ui.allocate_rect(avail, egui::Sense::click_and_drag());

        if let Some(bp_tab) = self.tab_manager.active_backplot_tab_mut() {
            let _ = bp_tab.camera.handle_viewport_input(ui, &response);
        }

        let ppp = ui.ctx().pixels_per_point();
        let width_px = ((avail.width() * ppp).round() as u32).max(2);
        let height_px = ((avail.height() * ppp).round() as u32).max(2);
        let unit = self.display_unit();

        if let (Some(vp), Some(rs), Some(bp_tab)) = (
            self.viewport_renderer.as_mut(),
            self.wgpu_render_state.as_ref(),
            self.tab_manager.active_backplot_tab(),
        ) {
            let doc_ref = bp_tab
                .session
                .target_cad
                .as_ref()
                .map(|d| (d.as_ref(), bp_tab.session.job_generation.max(1)));
            let tex_id = vp.render_for_egui(
                rs,
                [width_px, height_px],
                &bp_tab.camera,
                doc_ref,
                &bp_tab.highlight,
                unit,
            );
            ui.painter().image(
                tex_id,
                avail,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                egui::Color32::WHITE,
            );
        }

        if let Some(bp_tab) = self.tab_manager.active_backplot_tab_mut() {
            draw_view_cube_overlay(ui, avail, &mut bp_tab.camera);
        }

        let mut request_fit = false;
        let mut request_top = false;
        if let Some(bp_tab) = self.tab_manager.active_backplot_tab_mut() {
            let tok = ThemeTokens::from_ui(ui);
            let wcs_str = bp_tab
                .session
                .last_report
                .as_ref()
                .map_or("G54", |r| r.parsed.active_wcs.short_code());
            let prog_units = bp_tab.session.last_report.as_ref().map_or("mm", |r| {
                match r.parsed.initial_units {
                    UnitsFallback::Millimeters => "mm",
                    UnitsFallback::Inches => "in",
                }
            });
            let line_suffix = bp_tab
                .session
                .active_line
                .map_or(String::new(), |ln| format!(" | Line {ln}"));
            let summary = format!(
                "Backplot: {} | {wcs_str} | {prog_units}{line_suffix}",
                bp_tab.display_title()
            );

            // Top-left Backplot telemetry pill (zero CAM setup/picking chrome)
            if avail.width() > 240.0 && avail.height() > 120.0 {
                let galley = ui.painter().layout_no_wrap(
                    summary.clone(),
                    egui::FontId::proportional(11.5),
                    tok.text_secondary,
                );
                let pill_rect = egui::Rect::from_min_size(
                    egui::pos2(avail.left() + 10.0, avail.top() + 10.0),
                    egui::vec2(galley.size().x + 16.0, 22.0),
                );
                let p = ui.painter_at(avail);
                p.rect(
                    pill_rect,
                    egui::CornerRadius::same(5),
                    tok.hud_bg,
                    egui::Stroke::new(1.0, tok.hud_border),
                    egui::StrokeKind::Inside,
                );
                p.text(
                    pill_rect.center(),
                    egui::Align2::CENTER_CENTER,
                    &summary,
                    egui::FontId::proportional(11.5),
                    tok.text_secondary,
                );
            }

            // Bottom-center compact Backplot camera & display HUD (no CAM Measure/Fixtures/Ghost)
            if avail.width() >= 380.0 && avail.height() >= 90.0 {
                let bar_w = (avail.width() - 24.0).min(460.0);
                let bar_h = 32.0;
                let bar_rect = egui::Rect::from_center_size(
                    egui::pos2(avail.center().x, avail.bottom() - 21.0),
                    egui::vec2(bar_w, bar_h),
                );
                ui.painter_at(avail).rect(
                    bar_rect,
                    egui::CornerRadius::same(7),
                    tok.hud_bg,
                    egui::Stroke::new(1.0, tok.hud_border),
                    egui::StrokeKind::Inside,
                );
                let inner = bar_rect.shrink2(egui::vec2(8.0, 4.0));
                let mut hud_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(inner)
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                );
                hud_ui.spacing_mut().item_spacing = egui::vec2(5.0, 2.0);

                let proj_lbl = if bp_tab.camera.projection.is_orthographic() {
                    "Ortho"
                } else {
                    "Persp"
                };
                if icon_button(
                    &mut hud_ui,
                    IconKind::OrthoCube,
                    Some(proj_lbl),
                    "Toggle Orthographic / Perspective Camera (P)",
                )
                .clicked()
                {
                    bp_tab.camera.toggle_projection();
                }
                if icon_button(
                    &mut hud_ui,
                    IconKind::FitView,
                    Some("Fit"),
                    "Fit Backplot Stock to Viewport (F)",
                )
                .clicked()
                {
                    request_fit = true;
                }
                if icon_button(
                    &mut hud_ui,
                    IconKind::TopView,
                    Some("Top"),
                    "Align Camera to Top (+Z)",
                )
                .clicked()
                {
                    request_top = true;
                }
                hud_ui.separator();
                let paths_icon = if bp_tab.highlight.show_toolpaths {
                    IconKind::Eye
                } else {
                    IconKind::EyeOff
                };
                let _ = hud_toggle_pill(
                    &mut hud_ui,
                    &mut bp_tab.highlight.show_toolpaths,
                    Some(paths_icon),
                    "Paths",
                    "Toggle 3D Backplot Toolpaths",
                );
                let _ = hud_toggle_pill(
                    &mut hud_ui,
                    &mut bp_tab.highlight.show_rapids,
                    None,
                    "Rapids",
                    "Toggle G0 Rapid Moves",
                );
                let _ = hud_toggle_pill(
                    &mut hud_ui,
                    &mut bp_tab.highlight.show_stock,
                    None,
                    "Stock",
                    "Toggle Stock Bounding Envelope",
                );
            }
        }

        if request_fit {
            self.fit_active_backplot_camera();
        }
        if request_top && let Some(bp_tab) = self.tab_manager.active_backplot_tab_mut() {
            bp_tab
                .camera
                .set_standard_view(crate::camera::StandardView::Top);
        }
    }
}
