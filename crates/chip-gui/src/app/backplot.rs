//! Isolated Standalone External G-Code Backplot workspace mode (`WorkspaceMode::GCodeBackplot`)
//! and non-blocking background parse + Tri-Dexel verification worker.
//!
//! Opening external `.nc`/`.ngc`/`.tap`/`.gcode`/`.cnc` files never mutates, dirties, or drops
//! the active CAM [`ProjectDocument`] or its [`chip_project::UndoHistory`].

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use chip_cad::{CadDocument, load_model_bytes_cad_doc};
use chip_gcode::ParseOptions;
use chip_math::{DVec3, RigidFrame3};
use chip_mcp::{CallToolResult, backplot_report_to_json};
use chip_project::{
    BackplotReport, BackplotRequest, BackplotStockSpec, BackplotToolBinding, ProjectDocument,
    run_gcode_backplot,
};
use chip_sim::{
    SimComputeBackendChoice, SimDiagnostic, SimEngineKind, SimResolution, SimVerificationConfig,
};
use crossbeam_channel::{Receiver, Sender, unbounded};

use crate::{
    app::{ChipCutterApp, mcp_bridge::GuiMcpResponse},
    camera::StandardView,
    layout::{WorkspacePane, focus_workspace_pane},
    panels::simulation::SimulationPanelState,
    viewport::ToolpathRenderEntry,
};

/// File extensions automatically dispatched into standalone G-Code Backplot Mode.
pub const GCODE_BACKPLOT_EXTENSIONS: &[&str] = &["nc", "ngc", "tap", "gcode", "cnc"];

/// Returns `true` when `path` has an external G-code file extension.
#[must_use]
pub fn is_gcode_backplot_path(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|s| s.to_str()) else {
        return false;
    };
    GCODE_BACKPLOT_EXTENSIONS
        .iter()
        .any(|known| ext.eq_ignore_ascii_case(known))
}

/// Top-level workspace isolation mode for [`ChipCutterApp`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WorkspaceMode {
    /// Standard CAM project authoring, setup, operation, simulation, and posting mode.
    #[default]
    CamProject,
    /// Isolated standalone external G-code backplot & 6-rule volumetric verification mode.
    GCodeBackplot,
}

impl WorkspaceMode {
    #[must_use]
    pub const fn as_slug(self) -> &'static str {
        match self {
            Self::CamProject => "cam_project",
            Self::GCodeBackplot => "gcode_backplot",
        }
    }
}

pub(crate) struct BackplotWorkerOutput {
    pub generation: u64,
    pub result: Result<BackplotReport, String>,
}

pub(crate) struct PendingBackplotMcpReply {
    pub generation: u64,
    pub strict: bool,
    pub engine: SimEngineKind,
    pub resolution: SimResolution,
    pub reply_tx: Sender<GuiMcpResponse>,
}

/// Self-contained state for standalone external G-code backplot & verification,
/// strictly isolated from `ChipCutterApp::project`, `history`, `toolpath_cache`, and `sim_panel`.
pub struct BackplotSessionState {
    pub file_path: Option<PathBuf>,
    pub source_label: String,
    pub raw_text: String,
    pub raw_lines: Vec<String>,
    pub tool_overrides: BTreeMap<u32, BackplotToolBinding>,
    pub stock_spec: BackplotStockSpec,
    pub target_cad_path: Option<PathBuf>,
    pub target_cad: Option<Arc<CadDocument>>,
    pub selected_machine_id: Option<String>,
    pub engine: SimEngineKind,
    pub resolution: SimResolution,
    pub backend_choice: SimComputeBackendChoice,
    pub parse_options: ParseOptions,
    pub verify_config: SimVerificationConfig,
    pub last_report: Option<Arc<BackplotReport>>,
    pub last_error: Option<String>,
    /// Private synthetic document carrying only the resolved backplot tools so `sim_panel`
    /// can render 3D cutter assemblies without touching `ChipCutterApp::project`.
    pub(crate) synthetic_project: ProjectDocument,
    pub sim_panel: SimulationPanelState,
    pub active_line: Option<usize>,
    pub scroll_to_line_request: Option<usize>,
    pub worker_in_flight: bool,
    pub job_generation: u64,
    pub(crate) cancel_token: Option<Arc<AtomicBool>>,
    pub(crate) job_tx: Sender<BackplotWorkerOutput>,
    pub(crate) job_rx: Receiver<BackplotWorkerOutput>,
    pub(crate) pending_camera_fit: bool,
    pub(crate) pending_mcp_replies: Vec<PendingBackplotMcpReply>,
}

impl BackplotSessionState {
    pub fn new(
        #[cfg(feature = "gpu-compute")] gpu_ctx: Option<Arc<chip_sim::GpuSimContext>>,
    ) -> Self {
        let (job_tx, job_rx) = unbounded();
        #[cfg(feature = "gpu-compute")]
        let mut sim_panel = SimulationPanelState::with_prefs_and_gpu(
            SimEngineKind::TriDexel,
            SimComputeBackendChoice::Auto,
            gpu_ctx,
        );
        #[cfg(not(feature = "gpu-compute"))]
        let mut sim_panel = SimulationPanelState::with_engine(SimEngineKind::TriDexel);
        sim_panel.engine = SimEngineKind::TriDexel;
        sim_panel.show_simulation = true;
        sim_panel.show_cutter_assembly = true;
        sim_panel.show_machined_stock = true;

        Self {
            file_path: None,
            source_label: String::new(),
            raw_text: String::new(),
            raw_lines: Vec::new(),
            tool_overrides: BTreeMap::new(),
            stock_spec: BackplotStockSpec::default(),
            target_cad_path: None,
            target_cad: None,
            selected_machine_id: None,
            engine: SimEngineKind::TriDexel,
            resolution: SimResolution::Standard,
            backend_choice: SimComputeBackendChoice::Auto,
            parse_options: ParseOptions::default(),
            verify_config: SimVerificationConfig::default(),
            last_report: None,
            last_error: None,
            synthetic_project: ProjectDocument::new("Backplot Session"),
            sim_panel,
            active_line: None,
            scroll_to_line_request: None,
            worker_in_flight: false,
            job_generation: 0,
            cancel_token: None,
            job_tx,
            job_rx,
            pending_camera_fit: false,
            pending_mcp_replies: Vec::new(),
        }
    }

    pub fn cancel_in_flight(&mut self) {
        if let Some(tok) = self.cancel_token.take() {
            tok.store(true, Ordering::Relaxed);
        }
        self.worker_in_flight = false;
    }

    pub fn load_text(&mut self, file_path: Option<PathBuf>, source_label: String, text: String) {
        self.cancel_in_flight();
        self.file_path = file_path;
        self.source_label = source_label;
        self.raw_lines = text.lines().map(str::to_string).collect();
        self.raw_text = text;
        self.last_report = None;
        self.last_error = None;
        self.active_line = None;
        self.scroll_to_line_request = None;
        self.sim_panel.clear_result();
        self.pending_camera_fit = true;
    }

    /// Click-line-to-scrub: jumps the simulation timeline, 3D cutter, and Tri-Dexel stock
    /// directly to the first motion span originating on 1-based `line_1based`.
    pub fn select_gcode_line(&mut self, line_1based: usize) -> bool {
        self.active_line = Some(line_1based);
        if let Some(sim) = self.sim_panel.active_result.clone()
            && let Some(t) = sim.timeline.first_time_for_source_line(line_1based)
        {
            self.sim_panel.jump_to_time(t);
            return true;
        }
        false
    }

    /// Synchronizes `active_line` from the current timeline scrubber position when a simulation is active.
    pub fn sync_active_line_from_scrubber(&mut self) {
        if let Some(sim) = &self.sim_panel.active_result
            && let Some(snap) = sim.timeline.sample_at_time(self.sim_panel.current_time_sec)
            && snap.source_line.is_some()
        {
            self.active_line = snap.source_line;
        }
    }

    /// Returns the live interpolated 3D cutter tip position in WCS millimeters, if simulation is active.
    #[must_use]
    pub fn active_cutter_tip_wcs(&self) -> Option<DVec3> {
        let sim = self.sim_panel.active_result.as_ref()?;
        let snap = sim
            .timeline
            .sample_at_time(self.sim_panel.current_time_sec)?;
        Some(snap.tip_pos_wcs)
    }

    #[must_use]
    pub fn passed(&self) -> Option<bool> {
        self.last_report.as_ref().map(|r| r.passed)
    }

    #[must_use]
    pub fn warning_count(&self) -> usize {
        let Some(rep) = self.last_report.as_ref() else {
            return 0;
        };
        let fallback_warns = rep
            .resolved_tools
            .values()
            .filter(|t| t.warning.is_some())
            .count();
        let sim_warns = rep
            .sim_result
            .as_ref()
            .map_or(0, |s| s.diagnostic_counts().warnings);
        rep.parsed.warning_count() + rep.machine_warnings.len() + fallback_warns + sim_warns
    }

    #[must_use]
    pub fn critical_error_count(&self) -> usize {
        let Some(rep) = self.last_report.as_ref() else {
            return usize::from(self.last_error.is_some());
        };
        let sim_crit = rep
            .sim_result
            .as_ref()
            .map_or(0, |s| s.diagnostic_counts().critical_errors);
        rep.parsed.error_count() + sim_crit + usize::from(rep.sim_error.is_some())
    }
}

fn fallback_backplot() -> &'static BackplotSessionState {
    static EMPTY: OnceLock<BackplotSessionState> = OnceLock::new();
    EMPTY.get_or_init(|| {
        BackplotSessionState::new(
            #[cfg(feature = "gpu-compute")]
            None,
        )
    })
}

impl ChipCutterApp {
    /// Returns the active top-level workspace mode (`CamProject` vs. `GCodeBackplot`).
    #[must_use]
    pub fn workspace_mode(&self) -> WorkspaceMode {
        self.tab_manager
            .active_tab()
            .map_or(WorkspaceMode::CamProject, |t| t.workspace_mode)
    }

    /// Read-only access to the active tab's isolated standalone G-code backplot session state.
    #[must_use]
    pub fn backplot(&self) -> &BackplotSessionState {
        match self.tab_manager.active_tab() {
            Some(t) => &t.backplot,
            None => fallback_backplot(),
        }
    }

    /// Mutable access to the active tab's isolated standalone G-code backplot session state.
    pub fn backplot_mut(&mut self) -> &mut BackplotSessionState {
        &mut self.ensure_active_tab_mut().backplot
    }

    /// Opens an OS file dialog filtered for external G-code files and enters Backplot Mode.
    pub fn open_gcode_backplot_dialog(&mut self, egui_ctx: &egui::Context) {
        let dialog = rfd::FileDialog::new()
            .set_title("Open G-Code for Backplot & Verification")
            .add_filter("CNC G-Code", GCODE_BACKPLOT_EXTENSIONS)
            .add_filter("All Files", &["*"]);
        if let Some(path) = dialog.pick_file()
            && let Err(err) = self.open_gcode_backplot_file(&path, egui_ctx)
        {
            self.push_log(format!("Backplot open error: {err}"));
        }
    }

    /// Opens an external G-code file from disk into isolated `WorkspaceMode::GCodeBackplot`
    /// without mutating or dirtying the active CAM project (creating the first tab if currently in
    /// the zero-tab Welcome View).
    pub fn open_gcode_backplot_file(
        &mut self,
        path: &Path,
        egui_ctx: &egui::Context,
    ) -> Result<(), String> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("failed to read '{}': {e}", path.display()))?;
        let label = path
            .file_name()
            .and_then(|s| s.to_str())
            .map(str::to_string)
            .unwrap_or_else(|| path.display().to_string());
        let tab = self.ensure_active_tab_mut();
        tab.backplot.tool_overrides.clear();
        tab.backplot.stock_spec = BackplotStockSpec::default();
        tab.backplot.target_cad_path = None;
        tab.backplot.target_cad = None;
        self.open_gcode_backplot_text(label, Some(path.to_path_buf()), text, egui_ctx);
        Ok(())
    }

    /// Loads inline or file-backed G-code text into isolated `WorkspaceMode::GCodeBackplot`
    /// and dispatches non-blocking background parse + Tri-Dexel verification.
    pub fn open_gcode_backplot_text(
        &mut self,
        source_label: String,
        file_path: Option<PathBuf>,
        text: String,
        egui_ctx: &egui::Context,
    ) {
        let tab = self.ensure_active_tab_mut();
        tab.workspace_mode = WorkspaceMode::GCodeBackplot;
        tab.backplot
            .load_text(file_path, source_label.clone(), text);
        tab.logs
            .push(format!("Entered Backplot Mode for '{source_label}'."));
        focus_workspace_pane(&mut self.tree, WorkspacePane::GCodePreview);
        self.trigger_backplot_reverify(egui_ctx);
    }

    /// Cancels any stale backplot verification job and spawns a fresh non-blocking background worker.
    pub fn trigger_backplot_reverify(&mut self, egui_ctx: &egui::Context) {
        let Some(tab_id) = self.tab_manager.active_tab_id() else {
            return;
        };
        let machine_id = self
            .tab_manager
            .tab_by_id(tab_id)
            .and_then(|t| t.backplot.selected_machine_id.clone());
        let machine = machine_id.as_deref().and_then(|id| {
            self.machines
                .iter()
                .find(|m| m.id.eq_ignore_ascii_case(id))
                .cloned()
        });
        let global_tools = self.global_tools.clone();
        let Some(tab) = self.tab_manager.tab_by_id_mut(tab_id) else {
            return;
        };
        tab.backplot.cancel_in_flight();
        tab.backplot.job_generation = tab.backplot.job_generation.saturating_add(1);
        let generation = tab.backplot.job_generation;
        let cancel = Arc::new(AtomicBool::new(false));
        tab.backplot.cancel_token = Some(Arc::clone(&cancel));
        tab.backplot.worker_in_flight = true;
        tab.backplot.last_error = None;

        let mut req = BackplotRequest::new(tab.backplot.raw_text.clone());
        req.source_name = Some(tab.backplot.file_path.as_ref().map_or_else(
            || tab.backplot.source_label.clone(),
            |p| p.display().to_string(),
        ));
        req.parse_options = tab.backplot.parse_options.clone();
        req.tool_overrides = tab.backplot.tool_overrides.clone();
        req.tool_library = Some(global_tools);
        req.stock = tab.backplot.stock_spec;
        req.target_cad = tab.backplot.target_cad.clone();
        req.machine = machine;
        req.engine = tab.backplot.engine;
        req.backend_choice = tab.backplot.backend_choice;
        req.resolution = tab.backplot.resolution;
        req.verify_config = tab.backplot.verify_config;
        req.cancel = Some(cancel);

        let tx = tab.backplot.job_tx.clone();
        let repaint_ctx = egui_ctx.clone();
        let _ = std::thread::Builder::new()
            .name(format!("backplot-verify-{generation}"))
            .spawn(move || {
                let res = run_gcode_backplot(&req).map_err(|e| e.to_string());
                let _ = tx.send(BackplotWorkerOutput {
                    generation,
                    result: res,
                });
                repaint_ctx.request_repaint();
            });
    }

    /// Returns from isolated `WorkspaceMode::GCodeBackplot` to `WorkspaceMode::CamProject`,
    /// cancelling any in-flight backplot worker and leaving the active CAM project untouched.
    pub fn exit_gcode_backplot_mode(&mut self) {
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.backplot.cancel_in_flight();
            tab.workspace_mode = WorkspaceMode::CamProject;
            tab.logs
                .push("Returned to CAM Project workspace.".to_string());
        }
        self.sync_viewport_scene_state();
    }

    /// Loads an optional reference 3D target CAD/mesh file into the active tab's Backplot session
    /// for Rule 2 (`TargetModelGouge`) verification and Error Heatmap display.
    pub fn load_backplot_target_cad_file(&mut self, path: &Path) -> Result<(), String> {
        let bytes = std::fs::read(path)
            .map_err(|e| format!("failed to read target CAD '{}': {e}", path.display()))?;
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("target.step");
        let doc = load_model_bytes_cad_doc(name, &bytes, None)
            .map_err(|e| format!("failed to load target CAD '{}': {e}", path.display()))?;
        let tab = self.ensure_active_tab_mut();
        tab.backplot.target_cad_path = Some(path.to_path_buf());
        tab.backplot.target_cad = Some(Arc::new(doc));
        Ok(())
    }

    pub fn clear_backplot_target_cad(&mut self) {
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.backplot.target_cad_path = None;
            tab.backplot.target_cad = None;
        }
    }

    /// Polls completed background backplot verification results for a single `tab_id`.
    pub(crate) fn poll_backplot_worker_for_tab(
        &mut self,
        tab_id: crate::app::tabs::TabId,
        egui_ctx: &egui::Context,
    ) -> bool {
        let Some(tab) = self.tab_manager.tab_by_id_mut(tab_id) else {
            return false;
        };
        let mut latest: Option<BackplotWorkerOutput> = None;
        while let Ok(msg) = tab.backplot.job_rx.try_recv() {
            if msg.generation == tab.backplot.job_generation {
                latest = Some(msg);
            }
        }
        let Some(output) = latest else {
            return false;
        };

        tab.backplot.worker_in_flight = false;
        tab.backplot.cancel_token = None;

        match output.result {
            Ok(report) => {
                let mut synth = ProjectDocument::new("Backplot Session");
                for res in report.resolved_tools.values() {
                    synth.ensure_tool_embedded(&res.tool);
                }
                tab.backplot.synthetic_project = synth;

                if let Some(sim) = report.sim_result.clone() {
                    tab.backplot
                        .sim_panel
                        .install_external_simulation_result(Arc::new(sim));
                    tab.backplot.sync_active_line_from_scrubber();
                } else {
                    tab.backplot.sim_panel.clear_result();
                }

                let stock_aabb = report.resolved_stock.geometry.aabb_wcs();
                let passed = report.passed;
                let crit = report.parsed.error_count()
                    + report
                        .sim_result
                        .as_ref()
                        .map_or(0, |s| s.diagnostic_counts().critical_errors);
                let label = tab.backplot.source_label.clone();

                let report_arc = Arc::new(report);
                tab.backplot.last_report = Some(Arc::clone(&report_arc));

                if tab.backplot.pending_camera_fit && stock_aabb.is_valid() {
                    tab.backplot.pending_camera_fit = false;
                    tab.camera.turntable_frame = RigidFrame3::IDENTITY;
                    tab.camera.set_standard_view(StandardView::Isometric);
                    tab.camera.fit_aabb(&stock_aabb);
                }

                tab.logs.push(format!(
                    "Backplot verification for '{label}': {} ({crit} critical error(s)).",
                    if passed { "PASSED" } else { "FAILED" }
                ));

                let mut remaining = Vec::new();
                for pending in tab.backplot.pending_mcp_replies.drain(..) {
                    if pending.generation <= output.generation {
                        let payload = backplot_report_to_json(
                            &report_arc,
                            pending.engine,
                            pending.resolution,
                            pending.strict,
                            None,
                            None,
                            None,
                        );
                        let _ = pending
                            .reply_tx
                            .send(GuiMcpResponse::Tool(CallToolResult::json(&payload)));
                    } else {
                        remaining.push(pending);
                    }
                }
                tab.backplot.pending_mcp_replies = remaining;
            }
            Err(err) => {
                tab.backplot.last_error = Some(err.clone());
                tab.logs
                    .push(format!("Backplot verification failed: {err}"));
                let mut remaining = Vec::new();
                for pending in tab.backplot.pending_mcp_replies.drain(..) {
                    if pending.generation <= output.generation {
                        let _ = pending
                            .reply_tx
                            .send(GuiMcpResponse::Tool(Ok(CallToolResult::error(err.clone()))));
                    } else {
                        remaining.push(pending);
                    }
                }
                tab.backplot.pending_mcp_replies = remaining;
            }
        }

        egui_ctx.request_repaint();
        true
    }

    /// Polls completed background backplot verification results across all open tabs.
    pub fn poll_backplot_worker(&mut self, egui_ctx: &egui::Context) {
        let tab_ids: Vec<crate::app::tabs::TabId> =
            self.tab_manager.tabs.iter().map(|t| t.id).collect();
        for tab_id in tab_ids {
            let _ = self.poll_backplot_worker_for_tab(tab_id, egui_ctx);
        }
    }

    /// Blocks up to `timeout` pumping `poll_backplot_worker` for deterministic headless tests & BDD.
    pub fn wait_for_backplot_idle(&mut self, egui_ctx: &egui::Context, timeout: Duration) -> bool {
        let start = Instant::now();
        while self
            .tab_manager
            .active_tab()
            .is_some_and(|t| t.backplot.worker_in_flight)
        {
            self.poll_backplot_worker(egui_ctx);
            if !self
                .tab_manager
                .active_tab()
                .is_some_and(|t| t.backplot.worker_in_flight)
            {
                break;
            }
            if start.elapsed() >= timeout {
                return false;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        self.poll_backplot_worker(egui_ctx);
        true
    }

    /// Jumps 3D camera, simulation scrubber, and `[G-Code Preview]` highlight to a backplot diagnostic.
    pub fn jump_to_backplot_diagnostic(&mut self, diag: &SimDiagnostic) {
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.backplot.sim_panel.jump_to_time(diag.timeline_time_sec);
            tab.camera.target_mm = diag.location_wcs;
            if let Some(ln) = diag.source_line {
                tab.backplot.active_line = Some(ln);
                tab.backplot.scroll_to_line_request = Some(ln);
            } else {
                tab.backplot.sync_active_line_from_scrubber();
            }
        }
        focus_workspace_pane(&mut self.tree, WorkspacePane::GCodePreview);
        self.sync_viewport_scene_state();
    }

    /// Click-line-to-scrub handler invoked by `[G-Code Preview]` and `[Diagnostics]`.
    pub fn jump_to_backplot_line(&mut self, line_1based: usize) {
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            let _ = tab.backplot.select_gcode_line(line_1based);
            tab.backplot.scroll_to_line_request = Some(line_1based);
            if let Some(tip) = tab.backplot.active_cutter_tip_wcs() {
                tab.camera.target_mm = tip;
            }
        }
        self.sync_viewport_scene_state();
    }

    /// Synchronizes active tab's `highlight` for the 3D viewport when in `WorkspaceMode::GCodeBackplot`.
    pub(crate) fn sync_backplot_viewport_scene_state(&mut self) {
        let theme = self.theme;
        let is_self_test = self.self_test.is_some();
        let Some(tab) = self.tab_manager.active_tab_mut() else {
            return;
        };
        tab.highlight.theme = theme;
        tab.highlight.extra_selected_faces.clear();
        tab.highlight.extra_selected_edges.clear();
        tab.highlight.extra_selected_sketch_regions.clear();
        tab.highlight.extra_selected_sketch_entities.clear();
        tab.highlight.sketch_visuals.clear();
        tab.highlight.fixture_meshes.clear();
        tab.highlight.probed_pin_datum = None;
        tab.highlight.chain_arrows.clear();
        tab.highlight.z_planes_wcs.clear();
        tab.highlight.boundary_preview = None;
        tab.highlight.wcs_frame = RigidFrame3::IDENTITY;
        tab.highlight.cad_model_pose = RigidFrame3::IDENTITY;
        tab.camera.turntable_frame = RigidFrame3::IDENTITY;
        tab.highlight.has_rotary_module_fixture = false;

        let vis = if is_self_test {
            tab.backplot
                .sim_panel
                .resolve_viewport_visuals_sync(&tab.backplot.synthetic_project, 0)
        } else {
            tab.backplot
                .sim_panel
                .resolve_viewport_visuals(&tab.backplot.synthetic_project, 0)
        };
        tab.highlight.sim_active = vis.sim_active;
        tab.highlight.sim_stock_source = vis.stock;
        tab.highlight.sim_tool_mesh = vis.cutter;
        tab.highlight.sim_trail_limit = vis.trail_limit;
        tab.highlight.sim_rotary_deg = vis.rotary_deg;

        if tab.backplot.sim_panel.is_playing {
            tab.backplot.sync_active_line_from_scrubber();
        }

        if let Some(rep) = &tab.backplot.last_report {
            tab.highlight.stock = Some(rep.resolved_stock.geometry);
            tab.highlight.rotary = rep.resolved_stock.rotary;
            let mut entries = Vec::with_capacity(rep.parsed.sections.len());
            for (sec_idx, sec) in rep.parsed.sections.iter().enumerate() {
                let mut cache_key = [0u8; 32];
                cache_key[0..8].copy_from_slice(&tab.backplot.job_generation.to_le_bytes());
                cache_key[8..16].copy_from_slice(&(sec_idx as u64).to_le_bytes());
                entries.push(ToolpathRenderEntry {
                    op_id: sec.toolpath.op_id.clone(),
                    cache_key,
                    toolpath: Arc::new(sec.toolpath.clone()),
                    is_focused: true,
                });
            }
            tab.highlight.toolpaths = entries;
        } else {
            tab.highlight.stock = None;
            tab.highlight.rotary = None;
            tab.highlight.toolpaths.clear();
        }
    }
}
