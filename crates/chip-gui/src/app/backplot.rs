//! Dedicated External G-Code Backplot session state (`BackplotSessionState`) and
//! non-blocking background parse + Tri-Dexel verification worker (`p64-m3`).
//!
//! Opening external `.nc`/`.ngc`/`.tap`/`.gcode`/`.cnc` files opens (or focuses) a first-class
//! `TabContent::GCodeBackplot(Box<BackplotTab>)` tab (`[NC]`) without creating an orphaned
//! CAM tab or mutating/dirtying any open CAM [`ProjectDocument`].

use std::{
    collections::{BTreeMap, BTreeSet},
    hash::{Hash as _, Hasher as _},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use chip_cad::{CadDocument, load_model_bytes_cad_doc};
use chip_gcode::ParseOptions;
use chip_math::{DVec3, RigidFrame3};
use chip_mcp::CallToolResult;
use chip_project::{
    BackplotReport, BackplotRequest, BackplotStockSpec, BackplotToolBinding, ProjectDocument,
    reports::VerifyGcodeReportJson, run_gcode_backplot,
};
use chip_sim::{
    SimComputeBackendChoice, SimDiagnostic, SimEngineKind, SimResolution, SimVerificationConfig,
};
use crossbeam_channel::{Receiver, Sender, unbounded};

use crate::{
    app::{
        ChipCutterApp,
        backplot_tab::BackplotTab,
        mcp_bridge::GuiMcpResponse,
        tabs::{TabContent, TabId, TabManager, WorkspaceTab},
    },
    camera::StandardView,
    panels::simulation::SimulationPanelState,
    viewport::ToolpathRenderEntry,
};

/// File extensions automatically dispatched into dedicated `[NC]` G-Code Backplot tabs.
pub const GCODE_BACKPLOT_EXTENSIONS: &[&str] = &["nc", "ngc", "tap", "gcode", "cnc"];

/// Debounce interval for opt-in Auto Re-Verify inside the Backplot Inspector.
pub const BACKPLOT_AUTO_REVERIFY_DEBOUNCE: Duration = Duration::from_millis(350);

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

/// Top-level workspace isolation mode queryable by headless/MCP/BDD callers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WorkspaceMode {
    /// Standard CAM project authoring, setup, operation, simulation, and posting mode.
    #[default]
    CamProject,
    /// Dedicated standalone external G-code backplot & 6-rule volumetric verification tab active.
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
    pub config_sig: u64,
    pub result: Result<BackplotReport, String>,
}

pub(crate) struct PendingBackplotMcpReply {
    pub generation: u64,
    pub strict: bool,
    pub reply_tx: Sender<GuiMcpResponse>,
}

/// Self-contained state for a dedicated external G-code backplot & verification tab,
/// strictly isolated from any CAM [`ProjectDocument`].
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
    /// can render 3D cutter assemblies without touching any CAM `ProjectTab`.
    pub(crate) synthetic_project: ProjectDocument,
    pub sim_panel: SimulationPanelState,
    pub active_line: Option<usize>,
    pub scroll_to_line_request: Option<usize>,
    pub search_query: String,
    pub search_match_idx: usize,
    pub search_has_focus: bool,
    pub clear_search_focus_request: bool,
    pub auto_reverify: bool,
    pub auto_reverify_deadline: Option<Instant>,
    pub verified_config_sig: Option<u64>,
    pub last_observed_config_sig: u64,
    pub last_exported_report_path: Option<PathBuf>,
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

        let mut state = Self {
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
            search_query: String::new(),
            search_match_idx: 0,
            search_has_focus: false,
            clear_search_focus_request: false,
            auto_reverify: false,
            auto_reverify_deadline: None,
            verified_config_sig: None,
            last_observed_config_sig: 0,
            last_exported_report_path: None,
            worker_in_flight: false,
            job_generation: 0,
            cancel_token: None,
            job_tx,
            job_rx,
            pending_camera_fit: false,
            pending_mcp_replies: Vec::new(),
        };
        state.last_observed_config_sig = state.config_signature();
        state
    }

    /// Deterministic configuration signature covering stock, tools, target CAD, machine,
    /// parser options, compute backend, simulation engine/resolution, and tolerances.
    #[must_use]
    pub fn config_signature(&self) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for (tnum, binding) in &self.tool_overrides {
            tnum.hash(&mut h);
            if let Ok(s) = serde_json::to_string(binding) {
                s.hash(&mut h);
            }
        }
        if let Ok(s) = serde_json::to_string(&self.stock_spec) {
            s.hash(&mut h);
        }
        self.target_cad_path.hash(&mut h);
        self.target_cad.is_some().hash(&mut h);
        self.selected_machine_id.hash(&mut h);
        std::mem::discriminant(&self.engine).hash(&mut h);
        std::mem::discriminant(&self.resolution).hash(&mut h);
        std::mem::discriminant(&self.backend_choice).hash(&mut h);
        std::mem::discriminant(&self.parse_options.units_fallback).hash(&mut h);
        std::mem::discriminant(&self.parse_options.arc_ijk_mode).hash(&mut h);
        self.parse_options.skip_block_delete.hash(&mut h);
        self.verify_config.gouge_tol_mm.to_bits().hash(&mut h);
        self.verify_config.rapid_crash_tol_mm.to_bits().hash(&mut h);
        self.verify_config
            .radial_wall_skin_mm
            .to_bits()
            .hash(&mut h);
        h.finish()
    }

    /// Returns `true` when current inspector settings have diverged from `last_report` and
    /// no verification job is currently in flight.
    #[must_use]
    pub fn is_config_dirty(&self) -> bool {
        self.last_report.is_some()
            && !self.worker_in_flight
            && self.verified_config_sig != Some(self.config_signature())
    }

    /// Observes the current configuration signature and, if changed while `auto_reverify` is
    /// enabled, schedules a debounced re-verification deadline.
    pub fn observe_config_change(&mut self) -> bool {
        let cur = self.config_signature();
        if cur != self.last_observed_config_sig {
            self.last_observed_config_sig = cur;
            if self.auto_reverify && self.verified_config_sig != Some(cur) {
                self.auto_reverify_deadline =
                    Some(Instant::now() + BACKPLOT_AUTO_REVERIFY_DEBOUNCE);
            }
            return true;
        }
        false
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
        self.verified_config_sig = None;
        self.auto_reverify_deadline = None;
        self.active_line = None;
        self.scroll_to_line_request = None;
        self.sim_panel.clear_result();
        self.pending_camera_fit = true;
        self.last_observed_config_sig = self.config_signature();
    }

    /// Replaces the G-code program text (e.g. `Reload from Disk`) while preserving the user's
    /// configured stock, tools, target CAD, parser options, and verification engine settings.
    pub fn reload_text_preserving_config(&mut self, text: String) {
        self.cancel_in_flight();
        self.raw_lines = text.lines().map(str::to_string).collect();
        self.raw_text = text;
        self.last_error = None;
        self.verified_config_sig = None;
        self.auto_reverify_deadline = None;
        self.active_line = None;
        self.scroll_to_line_request = None;
        self.sim_panel.clear_result();
        self.last_observed_config_sig = self.config_signature();
    }

    /// Clears the interactive listing search query and surrenders search input focus.
    pub fn clear_search(&mut self) {
        self.search_query.clear();
        self.search_match_idx = 0;
        self.search_has_focus = false;
        self.clear_search_focus_request = true;
    }

    /// Returns all 1-based line numbers matching the current case-insensitive `search_query`.
    #[must_use]
    pub fn search_matching_lines(&self) -> Vec<usize> {
        let needle = self.search_query.trim().to_ascii_lowercase();
        if needle.is_empty() {
            return Vec::new();
        }
        self.raw_lines
            .iter()
            .enumerate()
            .filter_map(|(idx, line)| {
                line.to_ascii_lowercase()
                    .contains(&needle)
                    .then_some(idx + 1)
            })
            .collect()
    }

    /// Returns sorted deduplicated 1-based source line numbers for all parse and simulation
    /// diagnostics in `last_report`.
    #[must_use]
    pub fn diagnostic_source_lines(&self) -> Vec<usize> {
        let Some(rep) = &self.last_report else {
            return Vec::new();
        };
        let mut lines = BTreeSet::new();
        for d in &rep.parse_diagnostics {
            if d.line > 0 {
                lines.insert(d.line);
            }
        }
        if let Some(sim) = &rep.sim_result {
            for d in &sim.diagnostics {
                if let Some(ln) = d.source_line
                    && ln > 0
                {
                    lines.insert(ln);
                }
            }
        }
        lines.into_iter().collect()
    }

    /// Steps to the next (`delta > 0`) or previous (`delta < 0`) diagnostic source line,
    /// highlights and scrolls to it, and seeks the 3D playback cursor to the matching move.
    pub fn step_issue(&mut self, delta: isize) -> Option<usize> {
        let lines = self.diagnostic_source_lines();
        if lines.is_empty() {
            return None;
        }
        let target_line = match self.active_line {
            Some(cur) => {
                if delta >= 0 {
                    lines
                        .iter()
                        .copied()
                        .find(|&ln| ln > cur)
                        .unwrap_or(lines[0])
                } else {
                    lines
                        .iter()
                        .rev()
                        .copied()
                        .find(|&ln| ln < cur)
                        .unwrap_or(*lines.last().unwrap_or(&lines[0]))
                }
            }
            None => {
                if delta >= 0 {
                    lines[0]
                } else {
                    *lines.last().unwrap_or(&lines[0])
                }
            }
        };

        self.active_line = Some(target_line);
        self.scroll_to_line_request = Some(target_line);

        // Prefer exact simulation diagnostic timestamp for `target_line` when present
        let sim_diag_time = self
            .last_report
            .as_ref()
            .and_then(|r| r.sim_result.as_ref())
            .and_then(|s| {
                s.diagnostics
                    .iter()
                    .find(|d| d.source_line == Some(target_line))
                    .map(|d| d.timeline_time_sec)
            });
        if let Some(t) = sim_diag_time {
            self.sim_panel.jump_to_time(t);
        } else if let Some(sim) = self.sim_panel.active_result.clone()
            && let Some(t) = sim.timeline.first_time_for_source_line(target_line)
        {
            self.sim_panel.jump_to_time(t);
        }
        Some(target_line)
    }

    /// Steps the 3D playback cursor backward (`-1`) or forward (`+1`) by one motion segment and
    /// synchronizes `active_line` + listing scroll.
    pub fn step_move(&mut self, delta: isize) -> bool {
        let Some(sim) = self.sim_panel.active_result.clone() else {
            return false;
        };
        self.sim_panel.is_playing = false;
        self.sim_panel.show_simulation = true;
        self.sim_panel.show_cutter_assembly = true;
        let cur_seg = sim
            .timeline
            .sample_at_time(self.sim_panel.current_time_sec)
            .map_or(0, |s| s.global_seg_idx);
        self.sim_panel.current_time_sec = sim.timeline.step_segment_time(cur_seg, delta);
        self.sync_active_line_from_scrubber();
        if let Some(ln) = self.active_line {
            self.scroll_to_line_request = Some(ln);
        }
        true
    }

    /// Toggles Play / Pause on the backplot playback timeline (rewinding from end if needed).
    pub fn toggle_playback(&mut self) {
        let Some(sim) = &self.sim_panel.active_result else {
            self.sim_panel.is_playing = false;
            return;
        };
        if !self.sim_panel.is_playing
            && self.sim_panel.current_time_sec >= sim.timeline.total_time_sec - 1e-4
        {
            self.sim_panel.current_time_sec = 0.0;
        }
        self.sim_panel.show_simulation = true;
        self.sim_panel.is_playing = !self.sim_panel.is_playing;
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
        self.last_report
            .as_deref()
            .map_or(0, BackplotReport::warning_count)
    }

    #[must_use]
    pub fn critical_error_count(&self) -> usize {
        self.last_report.as_deref().map_or_else(
            || usize::from(self.last_error.is_some()),
            BackplotReport::critical_error_count,
        )
    }

    /// Total parse + volumetric simulation diagnostic entries currently reported.
    #[must_use]
    pub fn total_diagnostic_count(&self) -> usize {
        self.last_report.as_ref().map_or(0, |r| {
            r.parse_diagnostics.len() + r.sim_result.as_ref().map_or(0, |s| s.diagnostics.len())
        })
    }
}

impl ChipCutterApp {
    /// Returns the active top-level workspace mode (`CamProject` vs. `GCodeBackplot`).
    #[must_use]
    pub fn workspace_mode(&self) -> WorkspaceMode {
        if self.tab_manager.active_backplot_tab().is_some() {
            WorkspaceMode::GCodeBackplot
        } else {
            WorkspaceMode::CamProject
        }
    }

    /// Read-only access to the active dedicated Backplot tab's session state (or staging defaults
    /// when no Backplot tab is currently active).
    #[must_use]
    pub fn backplot(&self) -> &BackplotSessionState {
        match self.tab_manager.active_backplot_tab() {
            Some(t) => &t.session,
            None => &self.backplot_staging,
        }
    }

    /// Mutable access to the active dedicated Backplot tab's session state (or staging defaults
    /// when configuring engine/backend preferences prior to opening a Backplot tab).
    pub fn backplot_mut(&mut self) -> &mut BackplotSessionState {
        if let Some(t) = self.tab_manager.active_backplot_tab_mut() {
            &mut t.session
        } else {
            &mut self.backplot_staging
        }
    }

    /// Opens an OS file dialog filtered for external G-code files and opens a dedicated `[NC]` tab.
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

    /// Opens an external G-code file from disk into a dedicated `TabContent::GCodeBackplot`
    /// (`[NC]`) workspace tab — or focuses its existing `[NC]` tab if that canonical path is
    /// already open — without hijacking any CAM project tab or spawning an orphaned `"Untitled Job"`.
    pub fn open_gcode_backplot_file(
        &mut self,
        path: &Path,
        egui_ctx: &egui::Context,
    ) -> Result<(), String> {
        if let Some(existing_id) = self.tab_manager.find_backplot_tab_by_canonical_path(path) {
            let _ = self.switch_to_tab(existing_id);
            self.record_recent_file(path);
            self.push_log(format!(
                "Focused existing Backplot tab for '{}'.",
                path.display()
            ));
            return Ok(());
        }
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("failed to read '{}': {e}", path.display()))?;
        let label = path
            .file_name()
            .and_then(|s| s.to_str())
            .map(str::to_string)
            .unwrap_or_else(|| path.display().to_string());
        self.record_recent_file(path);
        self.open_gcode_backplot_text(label, Some(path.to_path_buf()), text, egui_ctx);
        Ok(())
    }

    /// Creates (or focuses by canonical path) a dedicated `TabContent::GCodeBackplot` (`[NC]`)
    /// tab for inline or file-backed G-code text and dispatches non-blocking background parse +
    /// Tri-Dexel verification.
    pub fn open_gcode_backplot_text(
        &mut self,
        source_label: String,
        file_path: Option<PathBuf>,
        text: String,
        egui_ctx: &egui::Context,
    ) {
        let canonical = file_path.as_deref().map(TabManager::canonicalize_path);
        if let Some(ref cp) = canonical
            && let Some(existing_id) = self.tab_manager.find_backplot_tab_by_canonical_path(cp)
        {
            let _ = self.switch_to_tab(existing_id);
            if let Some(bp_tab) = self.tab_manager.backplot_tab_by_id_mut(existing_id) {
                bp_tab
                    .session
                    .load_text(file_path, source_label.clone(), text);
                bp_tab
                    .logs
                    .push(format!("Reloaded Backplot tab for '{source_label}'."));
            }
            self.trigger_backplot_reverify(egui_ctx);
            return;
        }

        let mut session = BackplotSessionState::new(
            #[cfg(feature = "gpu-compute")]
            self.shared_gpu_ctx.clone(),
        );
        // Inherit pre-open staging execution defaults (used by headless/BDD callers that
        // configure `app.backplot_mut().engine / backend_choice / resolution` before opening).
        session.engine = self.backplot_staging.engine;
        session.resolution = self.backplot_staging.resolution;
        session.backend_choice = self.backplot_staging.backend_choice;
        session.parse_options = self.backplot_staging.parse_options.clone();
        session.verify_config = self.backplot_staging.verify_config;
        session.load_text(file_path, source_label.clone(), text);

        let id = self.tab_manager.alloc_tab_id();
        let prefs = &self.session.prefs;
        let mut bp_tab = BackplotTab::new(
            id,
            session,
            canonical,
            self.theme,
            prefs.mouse_preset,
            prefs.orbit_mode,
            prefs.orthographic,
        );
        bp_tab.logs.push(format!(
            "Opened dedicated Backplot tab for '{source_label}'."
        ));

        let _ = self
            .tab_manager
            .push_workspace_tab_and_activate(WorkspaceTab {
                id,
                content: TabContent::GCodeBackplot(Box::new(bp_tab)),
            });
        self.invalidate_viewport_for_tab_change();
        self.trigger_backplot_reverify(egui_ctx);
    }

    /// Re-reads the active dedicated Backplot tab's source file from disk, preserving all
    /// configured stock/tool/parser/machine settings, and triggers fresh verification.
    pub fn reload_active_backplot_from_disk(
        &mut self,
        egui_ctx: &egui::Context,
    ) -> Result<(), String> {
        let path = self
            .tab_manager
            .active_backplot_tab()
            .and_then(|t| t.session.file_path.clone())
            .ok_or_else(|| "Active backplot tab has no backing file path on disk.".to_string())?;
        let text = std::fs::read_to_string(&path)
            .map_err(|e| format!("failed to reload '{}': {e}", path.display()))?;
        if let Some(bp_tab) = self.tab_manager.active_backplot_tab_mut() {
            bp_tab.session.reload_text_preserving_config(text);
            bp_tab
                .logs
                .push(format!("Reloaded '{}' from disk.", path.display()));
        }
        self.trigger_backplot_reverify(egui_ctx);
        Ok(())
    }

    /// Writes the active Backplot tab's verification report to `path` as canonical pretty-printed
    /// [`VerifyGcodeReportJson`].
    pub fn export_backplot_report_json_to_path(
        &mut self,
        path: &Path,
    ) -> Result<VerifyGcodeReportJson, String> {
        let (report, engine, resolution) = {
            let bp_tab = self
                .tab_manager
                .active_backplot_tab()
                .ok_or_else(|| "No active Backplot tab to export.".to_string())?;
            let rep = bp_tab.session.last_report.clone().ok_or_else(|| {
                "No completed backplot verification report available.".to_string()
            })?;
            (rep, bp_tab.session.engine, bp_tab.session.resolution)
        };
        let dto = VerifyGcodeReportJson::from_report_with_options(
            &report,
            engine,
            resolution,
            false,
            None,
            None,
            Some(path.display().to_string()),
        );
        let json_str = serde_json::to_string_pretty(&dto)
            .map_err(|e| format!("failed to serialize verification report JSON: {e}"))?;
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create directory '{}': {e}", parent.display()))?;
        }
        std::fs::write(path, json_str)
            .map_err(|e| format!("failed to write '{}': {e}", path.display()))?;
        if let Some(bp_tab) = self.tab_manager.active_backplot_tab_mut() {
            bp_tab.session.last_exported_report_path = Some(path.to_path_buf());
            bp_tab.logs.push(format!(
                "Exported backplot verification report JSON to '{}'.",
                path.display()
            ));
        }
        Ok(dto)
    }

    /// Opens an OS Save dialog and exports the active Backplot tab's verification report JSON.
    pub fn export_backplot_report_json_dialog(&mut self) {
        let default_name = self
            .tab_manager
            .active_backplot_tab()
            .map(|t| {
                let stem = Path::new(&t.session.source_label)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("backplot_report");
                format!("{stem}.verify.json")
            })
            .unwrap_or_else(|| "backplot_report.verify.json".to_string());
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Export Backplot Verification Report JSON")
            .set_file_name(&default_name)
            .add_filter("JSON Report", &["json"])
            .save_file()
            && let Err(err) = self.export_backplot_report_json_to_path(&path)
        {
            self.push_log(format!("Backplot JSON export error: {err}"));
        }
    }

    /// Cancels any stale backplot verification job on the active Backplot tab and spawns a fresh
    /// non-blocking background worker.
    pub fn trigger_backplot_reverify(&mut self, egui_ctx: &egui::Context) {
        let Some(tab_id) = self.tab_manager.active_backplot_tab().map(|t| t.id) else {
            return;
        };
        self.trigger_backplot_reverify_for_tab(tab_id, egui_ctx);
    }

    pub(crate) fn trigger_backplot_reverify_for_tab(
        &mut self,
        tab_id: TabId,
        egui_ctx: &egui::Context,
    ) {
        let machine_id = self
            .tab_manager
            .backplot_tab_by_id(tab_id)
            .and_then(|t| t.session.selected_machine_id.clone());
        let machine = machine_id.as_deref().and_then(|id| {
            self.machines
                .iter()
                .find(|m| m.id.eq_ignore_ascii_case(id))
                .cloned()
        });
        let global_tools = self.global_tools.clone();
        let Some(bp_tab) = self.tab_manager.backplot_tab_by_id_mut(tab_id) else {
            return;
        };
        bp_tab.session.cancel_in_flight();
        bp_tab.session.auto_reverify_deadline = None;
        bp_tab.session.job_generation = bp_tab.session.job_generation.saturating_add(1);
        let generation = bp_tab.session.job_generation;
        let config_sig = bp_tab.session.config_signature();
        bp_tab.session.last_observed_config_sig = config_sig;
        let cancel = Arc::new(AtomicBool::new(false));
        bp_tab.session.cancel_token = Some(Arc::clone(&cancel));
        bp_tab.session.worker_in_flight = true;
        bp_tab.session.last_error = None;

        let mut req = BackplotRequest::new(bp_tab.session.raw_text.clone());
        req.source_name = Some(bp_tab.session.file_path.as_ref().map_or_else(
            || bp_tab.session.source_label.clone(),
            |p| p.display().to_string(),
        ));
        req.parse_options = bp_tab.session.parse_options.clone();
        req.tool_overrides = bp_tab.session.tool_overrides.clone();
        req.tool_library = Some(global_tools);
        req.stock = bp_tab.session.stock_spec;
        req.target_cad = bp_tab.session.target_cad.clone();
        req.machine = machine;
        req.engine = bp_tab.session.engine;
        req.backend_choice = bp_tab.session.backend_choice;
        req.resolution = bp_tab.session.resolution;
        req.verify_config = bp_tab.session.verify_config;
        req.cancel = Some(cancel);

        let tx = bp_tab.session.job_tx.clone();
        let repaint_ctx = egui_ctx.clone();
        let _ = std::thread::Builder::new()
            .name(format!("backplot-verify-{generation}"))
            .spawn(move || {
                let res = run_gcode_backplot(&req).map_err(|e| e.to_string());
                let _ = tx.send(BackplotWorkerOutput {
                    generation,
                    config_sig,
                    result: res,
                });
                repaint_ctx.request_repaint();
            });
    }

    /// Closes the active dedicated `[NC]` Backplot tab immediately (cancelling any in-flight
    /// verification worker and restoring focus to the neighboring CAM project tab or Welcome View).
    pub fn exit_gcode_backplot_mode(&mut self) {
        let Some(active_id) = self.tab_manager.active_backplot_tab().map(|t| t.id) else {
            return;
        };
        if let Some(bp_tab) = self.tab_manager.backplot_tab_by_id_mut(active_id) {
            bp_tab.session.cancel_in_flight();
        }
        let _ = self.tab_manager.remove_tab_by_id(active_id);
        self.invalidate_viewport_for_tab_change();
        self.sync_active_machine_tools();
        self.sync_viewport_scene_state();
        self.egui_ctx.request_repaint();
    }

    /// Loads an optional reference 3D target CAD/mesh file into the active Backplot tab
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
        let bp = self.backplot_mut();
        bp.target_cad_path = Some(path.to_path_buf());
        bp.target_cad = Some(Arc::new(doc));
        let _ = bp.observe_config_change();
        Ok(())
    }

    pub fn clear_backplot_target_cad(&mut self) {
        let bp = self.backplot_mut();
        bp.target_cad_path = None;
        bp.target_cad = None;
        let _ = bp.observe_config_change();
    }

    /// Fits the active Backplot tab's 3D camera to the resolved stock bounding box.
    pub fn fit_active_backplot_camera(&mut self) {
        if let Some(bp_tab) = self.tab_manager.active_backplot_tab_mut()
            && let Some(rep) = &bp_tab.session.last_report
        {
            let aabb = rep.resolved_stock.geometry.aabb_wcs();
            if aabb.is_valid() {
                bp_tab.camera.turntable_frame = RigidFrame3::IDENTITY;
                bp_tab.camera.fit_aabb(&aabb);
            }
        }
    }

    /// Polls completed background backplot verification results for a single Backplot `tab_id`.
    pub(crate) fn poll_backplot_worker_for_tab(
        &mut self,
        tab_id: TabId,
        egui_ctx: &egui::Context,
    ) -> bool {
        let Some(bp_tab) = self.tab_manager.backplot_tab_by_id_mut(tab_id) else {
            return false;
        };
        let mut latest: Option<BackplotWorkerOutput> = None;
        while let Ok(msg) = bp_tab.session.job_rx.try_recv() {
            if msg.generation == bp_tab.session.job_generation {
                latest = Some(msg);
            }
        }
        let Some(output) = latest else {
            return false;
        };

        bp_tab.session.worker_in_flight = false;
        bp_tab.session.cancel_token = None;

        match output.result {
            Ok(report) => {
                let mut synth = ProjectDocument::new("Backplot Session");
                for res in report.resolved_tools.values() {
                    synth.ensure_tool_embedded(&res.tool);
                }
                bp_tab.session.synthetic_project = synth;

                if let Some(sim) = report.sim_result.clone() {
                    bp_tab
                        .session
                        .sim_panel
                        .install_external_simulation_result(Arc::new(sim));
                    bp_tab.session.sync_active_line_from_scrubber();
                } else {
                    bp_tab.session.sim_panel.clear_result();
                }

                let stock_aabb = report.resolved_stock.geometry.aabb_wcs();
                let passed = report.passed;
                let crit = report.critical_error_count();
                let label = bp_tab.session.source_label.clone();

                let report_arc = Arc::new(report);
                bp_tab.session.last_report = Some(Arc::clone(&report_arc));
                bp_tab.session.verified_config_sig = Some(output.config_sig);

                if bp_tab.session.pending_camera_fit && stock_aabb.is_valid() {
                    bp_tab.session.pending_camera_fit = false;
                    bp_tab.camera.turntable_frame = RigidFrame3::IDENTITY;
                    bp_tab.camera.set_standard_view(StandardView::Isometric);
                    bp_tab.camera.fit_aabb(&stock_aabb);
                }

                bp_tab.logs.push(format!(
                    "Backplot verification for '{label}': {} ({crit} critical error(s)).",
                    if passed { "PASSED" } else { "FAILED" }
                ));

                let mut remaining = Vec::new();
                for pending in bp_tab.session.pending_mcp_replies.drain(..) {
                    if pending.generation <= output.generation {
                        let payload =
                            VerifyGcodeReportJson::from_report(&report_arc, pending.strict);
                        let mut val =
                            serde_json::to_value(&payload).unwrap_or(serde_json::Value::Null);
                        if let Some(obj) = val.as_object_mut() {
                            obj.insert("tab_id".to_string(), serde_json::json!(tab_id.0));
                        }
                        let _ = pending
                            .reply_tx
                            .send(GuiMcpResponse::Tool(CallToolResult::json(&val)));
                    } else {
                        remaining.push(pending);
                    }
                }
                bp_tab.session.pending_mcp_replies = remaining;
            }
            Err(err) => {
                bp_tab.session.last_error = Some(err.clone());
                bp_tab
                    .logs
                    .push(format!("Backplot verification failed: {err}"));
                let mut remaining = Vec::new();
                for pending in bp_tab.session.pending_mcp_replies.drain(..) {
                    if pending.generation <= output.generation {
                        let _ = pending
                            .reply_tx
                            .send(GuiMcpResponse::Tool(Ok(CallToolResult::error(err.clone()))));
                    } else {
                        remaining.push(pending);
                    }
                }
                bp_tab.session.pending_mcp_replies = remaining;
            }
        }

        egui_ctx.request_repaint();
        true
    }

    /// Polls completed background backplot verification results and debounced auto-reverify timers
    /// across all open dedicated `[NC]` Backplot tabs.
    pub fn poll_backplot_worker(&mut self, egui_ctx: &egui::Context) {
        let tab_ids: Vec<TabId> = self
            .tab_manager
            .iter_backplot_tabs()
            .map(|t| t.id)
            .collect();
        let now = Instant::now();
        let mut auto_reverify_ids = Vec::new();
        for tab_id in tab_ids {
            let _ = self.poll_backplot_worker_for_tab(tab_id, egui_ctx);
            if let Some(bp_tab) = self.tab_manager.backplot_tab_by_id(tab_id)
                && bp_tab.session.auto_reverify
                && !bp_tab.session.worker_in_flight
                && bp_tab.session.is_config_dirty()
                && let Some(deadline) = bp_tab.session.auto_reverify_deadline
            {
                if now >= deadline {
                    auto_reverify_ids.push(tab_id);
                } else {
                    egui_ctx.request_repaint_after(deadline.saturating_duration_since(now));
                }
            }
        }
        for tab_id in auto_reverify_ids {
            self.trigger_backplot_reverify_for_tab(tab_id, egui_ctx);
        }
    }

    /// Blocks up to `timeout` pumping `poll_backplot_worker` for deterministic headless tests & BDD.
    pub fn wait_for_backplot_idle(&mut self, egui_ctx: &egui::Context, timeout: Duration) -> bool {
        let start = Instant::now();
        while self
            .tab_manager
            .active_backplot_tab()
            .is_some_and(|t| t.session.worker_in_flight)
        {
            self.poll_backplot_worker(egui_ctx);
            if !self
                .tab_manager
                .active_backplot_tab()
                .is_some_and(|t| t.session.worker_in_flight)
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

    /// Jumps 3D camera, simulation scrubber, and G-code listing highlight to a backplot diagnostic.
    pub fn jump_to_backplot_diagnostic(&mut self, diag: &SimDiagnostic) {
        if let Some(bp_tab) = self.tab_manager.active_backplot_tab_mut() {
            bp_tab
                .session
                .sim_panel
                .jump_to_time(diag.timeline_time_sec);
            bp_tab.camera.target_mm = diag.location_wcs;
            if let Some(ln) = diag.source_line {
                bp_tab.session.active_line = Some(ln);
                bp_tab.session.scroll_to_line_request = Some(ln);
            } else {
                bp_tab.session.sync_active_line_from_scrubber();
            }
        }
        self.sync_viewport_scene_state();
    }

    /// Click-line-to-scrub handler invoked by the G-code listing and Diagnostics pane.
    pub fn jump_to_backplot_line(&mut self, line_1based: usize) {
        if let Some(bp_tab) = self.tab_manager.active_backplot_tab_mut() {
            let _ = bp_tab.session.select_gcode_line(line_1based);
            bp_tab.session.scroll_to_line_request = Some(line_1based);
            if let Some(tip) = bp_tab.session.active_cutter_tip_wcs() {
                bp_tab.camera.target_mm = tip;
            }
        }
        self.sync_viewport_scene_state();
    }

    /// Steps to the next (`+1`) or previous (`-1`) verification issue in the active Backplot tab,
    /// highlighting the source line and updating the 3D playback cursor & camera target.
    pub fn step_backplot_issue(&mut self, delta: isize) -> Option<usize> {
        let line = {
            let bp_tab = self.tab_manager.active_backplot_tab_mut()?;
            let ln = bp_tab.session.step_issue(delta)?;
            if let Some(tip) = bp_tab.session.active_cutter_tip_wcs() {
                bp_tab.camera.target_mm = tip;
            }
            ln
        };
        self.sync_viewport_scene_state();
        Some(line)
    }

    /// Synchronizes active `BackplotTab`'s `highlight` for the 3D viewport.
    pub(crate) fn sync_backplot_viewport_scene_state(&mut self) {
        let theme = self.theme;
        let is_self_test = self.self_test.is_some();
        let Some(bp_tab) = self.tab_manager.active_backplot_tab_mut() else {
            return;
        };
        bp_tab.highlight.theme = theme;
        bp_tab.highlight.extra_selected_faces.clear();
        bp_tab.highlight.extra_selected_edges.clear();
        bp_tab.highlight.extra_selected_sketch_regions.clear();
        bp_tab.highlight.extra_selected_sketch_entities.clear();
        bp_tab.highlight.sketch_visuals.clear();
        bp_tab.highlight.fixture_meshes.clear();
        bp_tab.highlight.probed_pin_datum = None;
        bp_tab.highlight.chain_arrows.clear();
        bp_tab.highlight.z_planes_wcs.clear();
        bp_tab.highlight.boundary_preview = None;
        bp_tab.highlight.wcs_frame = RigidFrame3::IDENTITY;
        bp_tab.highlight.cad_model_pose = RigidFrame3::IDENTITY;
        bp_tab.camera.turntable_frame = RigidFrame3::IDENTITY;
        bp_tab.highlight.has_rotary_module_fixture = false;

        let vis = if is_self_test {
            bp_tab
                .session
                .sim_panel
                .resolve_viewport_visuals_sync(&bp_tab.session.synthetic_project, 0)
        } else {
            bp_tab
                .session
                .sim_panel
                .resolve_viewport_visuals(&bp_tab.session.synthetic_project, 0)
        };
        bp_tab.highlight.sim_active = vis.sim_active;
        bp_tab.highlight.sim_stock_source = vis.stock;
        bp_tab.highlight.sim_tool_mesh = vis.cutter;
        bp_tab.highlight.sim_trail_limit = vis.trail_limit;
        bp_tab.highlight.sim_rotary_deg = vis.rotary_deg;

        if bp_tab.session.sim_panel.is_playing {
            bp_tab.session.sync_active_line_from_scrubber();
        }

        if let Some(rep) = &bp_tab.session.last_report {
            bp_tab.highlight.stock = Some(rep.resolved_stock.geometry);
            bp_tab.highlight.rotary = rep.resolved_stock.rotary;
            let mut entries = Vec::with_capacity(rep.parsed.sections.len());
            for (sec_idx, sec) in rep.parsed.sections.iter().enumerate() {
                let mut cache_key = [0u8; 32];
                cache_key[0..8].copy_from_slice(&bp_tab.session.job_generation.to_le_bytes());
                cache_key[8..16].copy_from_slice(&(sec_idx as u64).to_le_bytes());
                entries.push(ToolpathRenderEntry {
                    op_id: sec.toolpath.op_id.clone(),
                    cache_key,
                    toolpath: Arc::new(sec.toolpath.clone()),
                    is_focused: true,
                });
            }
            bp_tab.highlight.toolpaths = entries;
        } else {
            bp_tab.highlight.stock = None;
            bp_tab.highlight.rotary = None;
            bp_tab.highlight.toolpaths.clear();
        }
    }
}
