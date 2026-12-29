mod metrology_ui;
mod playback;
mod ui;
mod worker;

use std::{
    hash::{Hash as _, Hasher as _},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use chip_cad::CadDocument;
use chip_math::{DVec3, DisplayUnit};
use chip_project::{ProjectDocument, ToolpathCache};
#[cfg(feature = "gpu-compute")]
use chip_sim::GpuSimContext;
use chip_sim::{
    ActiveSimBackendInfo, SetupSimulationResult, SimComputeBackendChoice, SimDiagnostic,
    SimEngineKind, SimProgressSnapshot, SimProgressTracker, SimResolution, SimStockColorMode,
    SimStockMesh, SimTimingBreakdown, SimVerificationConfig, StockErrorReport, SurfaceFinishReport,
    default_surface_finish_material, format_cycle_time_hms,
};
use chip_tools::{ToolId, WorkpieceMaterialProfile};
use crossbeam_channel::{Receiver, Sender, unbounded};
use serde::{Deserialize, Serialize};

#[cfg(feature = "gpu-compute")]
use crate::viewport::GpuStockRenderHandle;
use crate::viewport::{SimStockRenderSource, SimToolMesh};

/// Human-readable GUI description for a simulation engine combobox tooltip.
pub(crate) const fn sim_engine_description(engine: SimEngineKind) -> &'static str {
    match engine {
        SimEngineKind::Heightmap => {
            "Fast 2.5D Z-dexel heightfield (or polar cylindrical grid on 4th-axis setups). Best for rapid interactive scrubbing and quick crash checks; vertical walls snap to XY columns and overhangs/undercuts are not modeled."
        }
        SimEngineKind::TriDexel => {
            "Full 3D volumetric stock using 3 orthogonal ray grids (X, Y, Z) with exact sub-voxel endpoints. Accurately models vertical walls, steep reliefs, undercuts, and 3D error-volume/RMS metrology (slower than Heightmap)."
        }
    }
}

/// Engine-aware GUI display label reflecting the grid tier used by `engine`.
pub(crate) const fn sim_resolution_label_for_engine(
    res: SimResolution,
    engine: SimEngineKind,
) -> &'static str {
    match (engine, res) {
        (SimEngineKind::Heightmap, SimResolution::Standard) => "Standard (512)",
        (SimEngineKind::Heightmap, SimResolution::Fine) => "Fine (1024)",
        (SimEngineKind::Heightmap, SimResolution::Ultra) => "Ultra (2048)",
        (SimEngineKind::TriDexel, SimResolution::Standard) => "Standard (160³)",
        (SimEngineKind::TriDexel, SimResolution::Fine) => "Fine (288³)",
        (SimEngineKind::TriDexel, SimResolution::Ultra) => "Ultra (448³)",
    }
}

/// Human-readable GUI tooltip explaining what `res` means for `engine`.
pub(crate) const fn sim_resolution_description_for_engine(
    res: SimResolution,
    engine: SimEngineKind,
) -> &'static str {
    match (engine, res) {
        (SimEngineKind::Heightmap, SimResolution::Standard) => {
            "Up to 512 cells along the longest XY stock axis. Fast interactive scrubbing and quick crash checks."
        }
        (SimEngineKind::Heightmap, SimResolution::Fine) => {
            "Up to 1024 cells along the longest XY stock axis (4x cells). Crisper small features and finer surface metrology."
        }
        (SimEngineKind::Heightmap, SimResolution::Ultra) => {
            "Up to 2048 cells along the longest XY stock axis (16x cells). Highest 2.5D detail for tiny engravings and fine finishes (uses more RAM/CPU)."
        }
        (SimEngineKind::TriDexel, SimResolution::Standard) => {
            "160³ cubic-equivalent 3D budget across X, Y, and Z ray planes (adaptively refines thin/flat stock up to 512 cells/axis). Fast 3D volumetric verification and metrology."
        }
        (SimEngineKind::TriDexel, SimResolution::Fine) => {
            "288³ cubic-equivalent 3D budget across X, Y, and Z ray planes (~3.2x rays, adaptively up to 768 cells/axis). High-precision 3D walls, scallops, and error-volume benchmarking."
        }
        (SimEngineKind::TriDexel, SimResolution::Ultra) => {
            "448³ cubic-equivalent 3D budget across X, Y, and Z ray planes (~7.8x rays, adaptively up to 1020 cells/axis). Ultra-fine 3D inspection and metrology (slower, higher memory use)."
        }
    }
}

use self::worker::{SimWorkerMsg, StockMeshMeta, StockRemeshKey, StockRemeshWorker};

struct InFlightSim {
    run_id: u64,
    started_at: Instant,
    cancel: Arc<AtomicBool>,
    progress: Arc<SimProgressTracker>,
}

/// Per-setup entry captured by a background **Simulate All Setups** run (`M89`).
#[derive(Debug, Clone)]
pub struct MultiSetupSimEntry {
    pub setup_idx: usize,
    pub setup_id: String,
    pub setup_name: String,
    pub result: Arc<SetupSimulationResult>,
}

/// Completed multi-setup simulation & verification chain summary (`M89`).
#[derive(Debug, Clone)]
pub struct MultiSetupSimSummary {
    pub engine: SimEngineKind,
    pub resolution: SimResolution,
    pub elapsed: Duration,
    pub setups: Vec<MultiSetupSimEntry>,
    pub cumulative_error_report: Option<StockErrorReport>,
}

/// Structured per-setup JSON metrology & crash verification payload exported by
/// **Export Metrology JSON...** (`M89`).
#[derive(Debug, Serialize)]
pub struct SetupMetrologyReportJson {
    pub setup_id: String,
    pub setup_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub carried_over_from_setup: Option<String>,
    pub engine: SimEngineKind,
    pub stock_kind: String,
    pub resolution: SimResolution,
    pub backend: ActiveSimBackendInfo,
    pub timing: SimTimingBreakdown,
    pub total_time_sec: f64,
    pub total_time_hms: String,
    pub cutting_time_sec: f64,
    pub rapid_time_sec: f64,
    pub tool_change_time_sec: f64,
    pub initial_stock_volume_mm3: f64,
    pub remaining_stock_volume_mm3: f64,
    pub removed_volume_mm3: f64,
    pub critical_error_count: usize,
    pub warning_count: usize,
    pub diagnostics: Vec<SimDiagnostic>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_report: Option<StockErrorReport>,
}

/// Top-level JSON metrology report emitted by **Export Metrology JSON...** (`M89`).
#[derive(Debug, Serialize)]
pub struct SimMetrologyReportJson {
    pub project_name: String,
    pub passed: bool,
    pub heatmap_tolerance_mm: f64,
    pub heatmap_max_scale_mm: f64,
    pub verify_config: SimVerificationConfig,
    pub setups: Vec<SetupMetrologyReportJson>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cumulative_error_report: Option<StockErrorReport>,
}

/// Unified 3D stock visualization mode for `[Simulation Timeline]`, `Simulate` menu, `Ctrl+K`
/// Command Palette, and live GUI MCP visibility controls (`p38-m2`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SimStockDisplayMode {
    /// Uniform machined metallic shading (uncut raw stock slightly darker).
    Metallic,
    /// Distinct color per machining operation / tool.
    #[default]
    ByOperation,
    /// Signed stock-vs-target deviation heatmap (Red = Gouge, Green = In-Tol, Blue = Excess).
    ErrorHeatmap,
    /// Effective peripheral cutting-speed heatmap (Violet = Rubbing, Green = Optimal, Red = Spike).
    CuttingSpeedHeatmap,
    /// Estimated surface finish / cusp-height heatmap (Teal/Green = Smooth, Yellow = Moderate, Red = Rough).
    FinishEstimateHeatmap,
}

impl SimStockDisplayMode {
    pub const ALL: [Self; 5] = [
        Self::Metallic,
        Self::ByOperation,
        Self::ErrorHeatmap,
        Self::CuttingSpeedHeatmap,
        Self::FinishEstimateHeatmap,
    ];

    /// Compact segmented-button label (plain ASCII).
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Metallic => "Metallic",
            Self::ByOperation => "By Op",
            Self::ErrorHeatmap => "Error",
            Self::CuttingSpeedHeatmap => "Speed",
            Self::FinishEstimateHeatmap => "Finish",
        }
    }

    /// Full human-readable display name (plain ASCII).
    #[must_use]
    pub const fn full_label(self) -> &'static str {
        match self {
            Self::Metallic => "Metallic",
            Self::ByOperation => "By Operation",
            Self::ErrorHeatmap => "Error Heatmap",
            Self::CuttingSpeedHeatmap => "Cutting-Speed Heatmap",
            Self::FinishEstimateHeatmap => "Finish-Estimate Heatmap",
        }
    }

    /// Canonical machine-readable slug for MCP/JSON diagnostics.
    #[must_use]
    pub const fn as_slug(self) -> &'static str {
        match self {
            Self::Metallic => "metallic",
            Self::ByOperation => "by_operation",
            Self::ErrorHeatmap => "error_heatmap",
            Self::CuttingSpeedHeatmap => "cutting_speed_heatmap",
            Self::FinishEstimateHeatmap => "finish_estimate_heatmap",
        }
    }

    /// Plain-ASCII tooltip explaining the mode and its color bands.
    #[must_use]
    pub const fn tooltip(self) -> &'static str {
        match self {
            Self::Metallic => "Uniform machined metallic shading with darker uncut raw stock",
            Self::ByOperation => {
                "Color machined stock surfaces by the operation that last cut them"
            }
            Self::ErrorHeatmap => {
                "Signed stock-vs-target deviation heatmap (Red = Gouge, Green = Within Tolerance, Blue = Uncut Excess)"
            }
            Self::CuttingSpeedHeatmap => {
                "Effective peripheral cutting-speed heatmap (Violet/Magenta = Center-Tip Rubbing, Amber = Under-Speed, Emerald = Optimal SFM, Orange/Red = Speed Spike)"
            }
            Self::FinishEstimateHeatmap => {
                "Predicted surface finish and cusp-height heatmap (Teal/Emerald = Smooth Finish, Yellow = Moderate Cusp, Coral/Red = Rough Cusp, Rubbing, or Dwell)"
            }
        }
    }

    #[inline]
    #[must_use]
    pub const fn is_heatmap(self) -> bool {
        matches!(
            self,
            Self::ErrorHeatmap | Self::CuttingSpeedHeatmap | Self::FinishEstimateHeatmap
        )
    }

    #[inline]
    #[must_use]
    pub const fn is_surface_analysis_heatmap(self) -> bool {
        matches!(
            self,
            Self::CuttingSpeedHeatmap | Self::FinishEstimateHeatmap
        )
    }
}

/// Snapshot describing the active floating 3D viewport stock-heatmap colorbar legend (`p38-m2`).
#[derive(Debug, Clone, PartialEq)]
pub struct ViewportStockHeatmapLegend {
    pub mode: SimStockDisplayMode,
    pub title: &'static str,
    pub unit_label: &'static str,
    pub low_label: String,
    pub mid_label: String,
    pub high_label: String,
    pub summary_line: String,
    pub color_mode: SimStockColorMode,
}

/// Deterministic hash of the material parameters that govern surface cutting-speed & rubbing thresholds.
pub(crate) fn compute_material_profile_hash(material: &WorkpieceMaterialProfile) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    material.id.hash(&mut h);
    material
        .recommended_sfm_range_m_min
        .0
        .to_bits()
        .hash(&mut h);
    material
        .recommended_sfm_range_m_min
        .1
        .to_bits()
        .hash(&mut h);
    material.min_chip_thickness_mm.to_bits().hash(&mut h);
    h.finish()
}

/// Formats a canonical `m/min` surface cutting speed in the project's active display unit (`m/min` or `SFM`).
pub(crate) fn format_surface_speed(vc_m_min: f64, unit: DisplayUnit) -> String {
    let v = unit.surface_speed_from_m_min(vc_m_min);
    let suffix = unit.surface_speed_suffix();
    if v >= 100.0 {
        format!("{v:.0} {suffix}")
    } else {
        format!("{v:.1} {suffix}")
    }
}

/// Formats a canonical micron (`um`) surface cusp height in plain ASCII (`um` or `uin`).
pub(crate) fn format_cusp_height(cusp_um: f64, unit: DisplayUnit) -> String {
    match unit {
        DisplayUnit::Millimeter => {
            if cusp_um >= 100.0 {
                format!("{cusp_um:.0} um")
            } else {
                format!("{cusp_um:.1} um")
            }
        }
        DisplayUnit::Inch => {
            let uin = cusp_um / 0.0254;
            format!("{uin:.0} uin")
        }
    }
}

/// Interactive UI & background worker state for `[Simulation Timeline]` (`06-simulation.md`).
pub struct SimulationPanelState {
    pub engine: SimEngineKind,
    /// True when the user or headless settings explicitly selected a simulation engine (suppresses
    /// default automatic promotion of `Heightmap` -> `TriDexel` for undercut setups so explicit
    /// `Heightmap` requests still emit `HeightmapUndercutAdvisory`).
    pub engine_explicit: bool,
    pub backend_choice: SimComputeBackendChoice,
    pub resolution: SimResolution,
    pub mesh_skinning: bool,
    pub show_simulation: bool,
    pub show_machined_stock: bool,
    pub stock_display_mode: SimStockDisplayMode,
    pub color_by_operation: bool,
    pub show_error_heatmap: bool,
    pub heatmap_tolerance_mm: f64,
    pub heatmap_max_scale_mm: f64,
    pub finish_target_cusp_um: f64,
    pub finish_max_cusp_um: f64,
    pub verify_config: SimVerificationConfig,
    pub show_cutter_assembly: bool,
    pub trail_up_to_cutter: bool,
    pub scrub_by_distance: bool,
    pub is_playing: bool,
    pub speed_multiplier: f64,
    pub current_time_sec: f64,

    synced_legacy_flags: (bool, bool),

    next_run_id: u64,
    in_flight: Option<InFlightSim>,
    tx: Sender<SimWorkerMsg>,
    rx: Receiver<SimWorkerMsg>,

    active_run_id: u64,
    pub(crate) active_setup_idx: usize,
    active_signature: u64,
    pub active_result: Option<Arc<SetupSimulationResult>>,
    pub multi_setup_summary: Option<MultiSetupSimSummary>,
    verified_setup_results: std::collections::BTreeMap<usize, (u64, Arc<SetupSimulationResult>)>,
    pub(crate) last_error: Option<String>,

    remesh_worker: StockRemeshWorker,
    next_remesh_request_id: u64,
    min_accept_remesh_request_id: u64,
    last_applied_remesh_request_id: u64,
    last_submitted_remesh_key: Option<StockRemeshKey>,
    cached_stock_run_identity: Option<(u64, usize)>,
    repaint_ctx: Option<egui::Context>,

    cached_error_report_key: Option<(u64, u32)>,
    cached_error_report: Option<StockErrorReport>,
    cached_surface_finish_report: Option<SurfaceFinishReport>,
    /// Cached Part-A2 [`chip_sim::SimulationMetricsReport`] keyed by `(active_run_id, setup_idx,
    /// active_result_ptr)`, populated once per completed simulation via
    /// `ProjectQuery::QuerySimulationMetrics`.
    pub(crate) cached_metrics_report:
        Option<(u64, usize, usize, chip_sim::SimulationMetricsReport)>,

    cached_stock_meta: Option<StockMeshMeta>,
    cached_stock_rev: u64,
    cached_stock_mesh: Option<Arc<SimStockMesh>>,
    #[cfg(feature = "gpu-compute")]
    gpu_ctx: Option<Arc<GpuSimContext>>,
    #[cfg(feature = "gpu-compute")]
    cached_gpu_handle: Option<Arc<GpuStockRenderHandle>>,
    #[cfg(feature = "gpu-compute")]
    cached_gpu_handle_key: Option<StockRemeshKey>,

    cached_tool_key: Option<(ToolId, bool)>,
    cached_tool_rev: u64,
    cached_tool_mesh: Option<Arc<SimToolMesh>>,
    next_gpu_mesh_rev: u64,
    /// Optional loaded multi-part CAD map for multi-setup / carryover simulation composition.
    pub(crate) part_cads: Option<Arc<std::collections::BTreeMap<String, CadDocument>>>,
}

/// Arguments for spawning a background stock simulation run.
pub struct SimTriggerArgs<'a> {
    pub project: &'a ProjectDocument,
    pub setup_idx: usize,
    pub cad_doc: Arc<CadDocument>,
    pub cad_revision: u64,
    pub cache: &'a ToolpathCache,
    pub project_dir: Option<&'a std::path::Path>,
    pub preloaded_fixture_models: Option<&'a std::collections::HashMap<String, Arc<CadDocument>>>,
    pub egui_ctx: egui::Context,
    pub logs: &'a mut Vec<String>,
}

/// Pass #6 GPU stock render source, revolved cutter assembly, and trail segment cap returned by
/// [`SimulationPanelState::resolve_viewport_visuals`] /
/// [`SimulationPanelState::resolve_viewport_visuals_sync`].
pub struct SimViewportVisuals {
    pub sim_active: bool,
    pub stock: Option<SimStockRenderSource>,
    pub cutter: Option<(u64, Arc<SimToolMesh>, DVec3)>,
    pub trail_limit: Option<usize>,
    pub rotary_deg: f64,
}

/// Context references passed to [`SimulationPanelState::show_ui`].
pub struct SimPanelCtx<'a> {
    pub project: &'a ProjectDocument,
    pub setup_idx: usize,
    pub cad_doc: Option<&'a Arc<CadDocument>>,
    pub cad_revision: u64,
    pub cache: &'a ToolpathCache,
    pub project_dir: Option<&'a std::path::Path>,
    pub preloaded_fixture_models: Option<&'a std::collections::HashMap<String, Arc<CadDocument>>>,
    pub logs: &'a mut Vec<String>,
}

/// Actions emitted by `[Simulation Timeline]` back to `ChipCutterApp`.
#[derive(Debug, Clone)]
pub enum SimulationUiAction {
    FocusDiagnosticsTab,
    CenterCameraWcs(DVec3),
    OpenSimulationSettings,
}

impl Default for SimulationPanelState {
    fn default() -> Self {
        let (tx, rx) = unbounded();
        Self {
            engine: SimEngineKind::Heightmap,
            engine_explicit: false,
            backend_choice: SimComputeBackendChoice::Auto,
            resolution: SimResolution::Standard,
            mesh_skinning: true,
            show_simulation: true,
            show_machined_stock: true,
            stock_display_mode: SimStockDisplayMode::ByOperation,
            color_by_operation: true,
            show_error_heatmap: false,
            heatmap_tolerance_mm: 0.05,
            heatmap_max_scale_mm: 1.0,
            finish_target_cusp_um: 5.0,
            finish_max_cusp_um: 30.0,
            verify_config: SimVerificationConfig::default(),
            show_cutter_assembly: true,
            trail_up_to_cutter: false,
            scrub_by_distance: false,
            is_playing: false,
            speed_multiplier: 1.0,
            current_time_sec: 0.0,
            synced_legacy_flags: (true, false),
            next_run_id: 1,
            in_flight: None,
            tx,
            rx,
            active_run_id: 0,
            active_setup_idx: 0,
            active_signature: 0,
            active_result: None,
            multi_setup_summary: None,
            verified_setup_results: std::collections::BTreeMap::new(),
            last_error: None,
            remesh_worker: StockRemeshWorker::new(),
            next_remesh_request_id: 1,
            min_accept_remesh_request_id: 1,
            last_applied_remesh_request_id: 0,
            last_submitted_remesh_key: None,
            cached_stock_run_identity: None,
            repaint_ctx: None,
            cached_error_report_key: None,
            cached_error_report: None,
            cached_surface_finish_report: None,
            cached_metrics_report: None,
            cached_stock_meta: None,
            cached_stock_rev: 0,
            cached_stock_mesh: None,
            #[cfg(feature = "gpu-compute")]
            gpu_ctx: None,
            #[cfg(feature = "gpu-compute")]
            cached_gpu_handle: None,
            #[cfg(feature = "gpu-compute")]
            cached_gpu_handle_key: None,
            cached_tool_key: None,
            cached_tool_rev: 0,
            cached_tool_mesh: None,
            next_gpu_mesh_rev: 1,
            part_cads: None,
        }
    }
}

impl SimulationPanelState {
    pub fn set_part_cads(
        &mut self,
        part_cads: Option<std::collections::BTreeMap<String, CadDocument>>,
    ) {
        self.part_cads = part_cads.map(Arc::new);
    }
    pub fn with_engine(engine: SimEngineKind) -> Self {
        Self {
            engine,
            ..Self::default()
        }
    }

    pub fn with_prefs(engine: SimEngineKind, backend_choice: SimComputeBackendChoice) -> Self {
        Self {
            engine,
            backend_choice,
            ..Self::default()
        }
    }

    #[cfg(all(test, feature = "gpu-compute"))]
    pub fn with_engine_and_gpu(engine: SimEngineKind, gpu_ctx: Option<Arc<GpuSimContext>>) -> Self {
        let mut s = Self::with_engine(engine);
        s.set_gpu_context(gpu_ctx);
        s
    }

    #[cfg(feature = "gpu-compute")]
    pub fn with_prefs_and_gpu(
        engine: SimEngineKind,
        backend_choice: SimComputeBackendChoice,
        gpu_ctx: Option<Arc<GpuSimContext>>,
    ) -> Self {
        let mut s = Self::with_prefs(engine, backend_choice);
        s.set_gpu_context(gpu_ctx);
        s
    }

    /// Clears the active simulation result, playback clock, and cached display meshes.
    pub fn clear_result(&mut self) {
        self.is_playing = false;
        self.current_time_sec = 0.0;
        self.active_result = None;
        self.verified_setup_results.clear();
        self.last_error = None;
        self.clear_stock_display_cache();
    }

    /// Installs an externally produced [`SetupSimulationResult`] (e.g., from standalone G-code
    /// backplot) and resets playback to the final machined stock state for immediate inspection.
    pub fn install_external_simulation_result(&mut self, res: Arc<SetupSimulationResult>) {
        self.is_playing = false;
        self.active_run_id = self.active_run_id.saturating_add(1).max(1);
        self.active_setup_idx = 0;
        self.engine = res.engine;
        self.resolution = res.resolution;
        self.current_time_sec = res.timeline.total_time_sec;
        self.show_simulation = true;
        self.show_machined_stock = true;
        self.show_cutter_assembly = true;
        self.active_result = Some(res);
        self.last_error = None;
        self.clear_stock_display_cache();
    }

    #[cfg(feature = "gpu-compute")]
    pub fn set_gpu_context(&mut self, gpu_ctx: Option<Arc<GpuSimContext>>) {
        // Keep `eframe`'s presentation `wgpu::Device` strictly main-thread-only: never hand it to
        // background worker threads, because `wgpu-core`'s `Surface::configure` requires the
        // presentation device queue to be completely empty on window resize (otherwise concurrent
        // background `queue.submit` calls fail with `ConfigureSurfaceError::GpuWaitTimeout`).
        self.gpu_ctx = gpu_ctx;
    }

    #[cfg(feature = "gpu-compute")]
    #[must_use]
    pub(crate) fn gpu_context(&self) -> Option<&Arc<GpuSimContext>> {
        self.gpu_ctx.as_ref()
    }

    #[inline]
    pub fn has_gpu_context(&self) -> bool {
        #[cfg(feature = "gpu-compute")]
        {
            self.gpu_ctx.is_some()
        }
        #[cfg(not(feature = "gpu-compute"))]
        {
            false
        }
    }

    #[inline]
    pub fn gpu_adapter_info(&self) -> Option<&ActiveSimBackendInfo> {
        #[cfg(feature = "gpu-compute")]
        {
            self.gpu_ctx.as_ref().map(|ctx| ctx.adapter_info())
        }
        #[cfg(not(feature = "gpu-compute"))]
        {
            None
        }
    }

    /// Installs a precomputed simulation result for headless viewport/BDD testing without
    /// spawning background threads.
    pub fn install_headless_result(
        &mut self,
        setup_idx: usize,
        result: Arc<SetupSimulationResult>,
    ) {
        self.engine = result.engine;
        self.resolution = result.resolution;
        self.current_time_sec = result.timeline.total_time_sec;
        self.is_playing = false;
        self.next_run_id = self.next_run_id.saturating_add(1);
        self.active_run_id = self.next_run_id;
        self.active_setup_idx = setup_idx;
        self.active_result = Some(result);
        self.last_error = None;
        self.show_simulation = true;
        self.show_machined_stock = true;
        self.clear_stock_display_cache();
    }

    #[inline]
    pub(crate) fn is_gpu_direct_active(&self) -> bool {
        #[cfg(feature = "gpu-compute")]
        {
            self.gpu_ctx.is_some()
                && self
                    .active_result
                    .as_ref()
                    .is_some_and(|r| r.active_backend.is_gpu)
        }
        #[cfg(not(feature = "gpu-compute"))]
        {
            false
        }
    }

    pub fn is_busy(&self) -> bool {
        self.in_flight.is_some()
    }

    /// Returns live background simulation progress (`0.0..=1.0`, `0.0..=100.0%`, stage) while running.
    pub fn in_flight_progress(&self) -> Option<SimProgressSnapshot> {
        self.in_flight.as_ref().map(|job| job.progress.snapshot())
    }

    /// Returns `true` while the background stock remesh worker has an active or queued scrub job.
    pub fn is_remeshing(&self) -> bool {
        self.remesh_worker.is_busy()
    }

    pub fn cancel_in_flight(&mut self) -> Option<Duration> {
        if let Some(job) = self.in_flight.take() {
            job.cancel.store(true, Ordering::Relaxed);
            Some(job.started_at.elapsed())
        } else {
            None
        }
    }

    /// Cancels any in-flight simulation worker and clears all cached simulation results,
    /// machined stock meshes, playback state, and cutter visuals when switching projects or models.
    pub fn reset_for_new_project(&mut self) {
        self.cancel_in_flight();
        while self.rx.try_recv().is_ok() {}
        self.is_playing = false;
        self.current_time_sec = 0.0;
        self.active_run_id = 0;
        self.active_setup_idx = 0;
        self.active_signature = 0;
        self.active_result = None;
        self.multi_setup_summary = None;
        self.verified_setup_results.clear();
        self.last_error = None;
        self.clear_stock_display_cache();
        self.cached_tool_key = None;
        self.cached_tool_mesh = None;
    }

    /// Computes a deterministic signature of `(setup_idx, resolution, clean toolpath hashes)`
    /// so we know immediately whether `active_result` matches the current Setup toolpaths!
    pub fn compute_setup_sim_signature(
        &self,
        project: &ProjectDocument,
        setup_idx: usize,
        cache: &ToolpathCache,
        cad_revision: u64,
    ) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        cad_revision.hash(&mut h);
        setup_idx.hash(&mut h);
        self.engine.hash(&mut h);
        self.backend_choice.hash(&mut h);
        self.resolution.hash(&mut h);
        self.verify_config.gouge_tol_mm.to_bits().hash(&mut h);
        self.verify_config.rapid_crash_tol_mm.to_bits().hash(&mut h);
        self.verify_config
            .radial_wall_skin_mm
            .to_bits()
            .hash(&mut h);
        if let Some(setup) = project.setups.get(setup_idx) {
            setup.post_profile.hash(&mut h);
            setup.auto_avoid_fixtures_on_rapids.hash(&mut h);
            setup.carryover_from_setup_id.hash(&mut h);
            let hash_snap = cache.snapshot_hashes(project, cad_revision);
            if let Some(ref src_id) = setup.carryover_from_setup_id
                && let Some(src_idx) = project.setups[..setup_idx]
                    .iter()
                    .position(|s| &s.id == src_id)
            {
                let co_digest = hash_snap.carryover_digest(src_idx).unwrap_or_else(|| {
                    chip_project::compute_setup_carryover_digest(project, src_idx, cad_revision)
                });
                co_digest.hash(&mut h);
            }
            for fix in &setup.fixtures {
                if fix.enabled {
                    fix.id.hash(&mut h);
                    fix.clearance_margin.value_mm.to_bits().hash(&mut h);
                    fix.allowed_overcut.value_mm.to_bits().hash(&mut h);
                }
            }
            for (o_idx, op) in setup.operations.iter().enumerate() {
                op.suppressed.hash(&mut h);
                if !op.suppressed
                    && let Some((hash_key, _)) =
                        cache.get_for_operation_with_snapshot(&hash_snap, project, setup_idx, o_idx)
                {
                    hash_key.0.hash(&mut h);
                }
            }
        }
        h.finish()
    }

    pub fn is_verified_up_to_date(
        &self,
        project: &ProjectDocument,
        setup_idx: usize,
        cache: &ToolpathCache,
        cad_revision: u64,
    ) -> bool {
        let expected = self.compute_setup_sim_signature(project, setup_idx, cache, cad_revision);
        (self.active_result.is_some()
            && self.active_setup_idx == setup_idx
            && self.active_signature == expected)
            || self
                .verified_setup_results
                .get(&setup_idx)
                .is_some_and(|(sig, _)| *sig == expected)
    }

    /// Evaluates verification freshness and critical error count for a specific `setup_idx`,
    /// consulting the active single-setup result, per-setup verified cache, and multi-setup
    /// summary so both single-setup and batch G-code export safety gates share one source of truth.
    #[must_use]
    pub fn setup_verification_status(
        &self,
        project: &ProjectDocument,
        setup_idx: usize,
        cache: &ToolpathCache,
        cad_revision: u64,
    ) -> (bool, usize, Option<&SetupSimulationResult>) {
        let expected = self.compute_setup_sim_signature(project, setup_idx, cache, cad_revision);
        if self.active_setup_idx == setup_idx
            && let Some(res) = self.active_result.as_deref()
        {
            return (
                self.active_signature == expected,
                res.critical_error_count(),
                Some(res),
            );
        }
        if let Some((sig, res)) = self.verified_setup_results.get(&setup_idx) {
            return (
                *sig == expected,
                res.critical_error_count(),
                Some(res.as_ref()),
            );
        }
        if let Some(summary) = &self.multi_setup_summary
            && let Some(entry) = summary.setups.iter().find(|e| e.setup_idx == setup_idx)
        {
            return (
                false,
                entry.result.critical_error_count(),
                Some(entry.result.as_ref()),
            );
        }
        (false, 0, None)
    }

    /// Records a verified per-setup [`SetupSimulationResult`] stamped with the setup's current
    /// deterministic signature (used by background workers and deterministic unit tests).
    pub fn record_verified_setup_result(
        &mut self,
        project: &ProjectDocument,
        setup_idx: usize,
        cache: &ToolpathCache,
        cad_revision: u64,
        result: Arc<SetupSimulationResult>,
    ) {
        let sig = self.compute_setup_sim_signature(project, setup_idx, cache, cad_revision);
        self.verified_setup_results.insert(setup_idx, (sig, result));
    }

    fn active_run_identity(&self) -> Option<(u64, usize)> {
        self.active_result
            .as_ref()
            .map(|res| (self.active_run_id, Arc::as_ptr(res) as usize))
    }

    fn clear_stock_display_cache(&mut self) {
        self.remesh_worker.reset();
        self.min_accept_remesh_request_id = self.next_remesh_request_id;
        self.last_applied_remesh_request_id = 0;
        self.last_submitted_remesh_key = None;
        self.cached_stock_run_identity = None;
        self.cached_error_report_key = None;
        self.cached_error_report = None;
        self.cached_surface_finish_report = None;
        self.cached_stock_meta = None;
        self.cached_stock_mesh = None;
        #[cfg(feature = "gpu-compute")]
        {
            self.cached_gpu_handle = None;
            self.cached_gpu_handle_key = None;
        }
    }

    /// Returns the effective stock display mode, transparently honoring direct writes to legacy
    /// `show_error_heatmap` / `color_by_operation` fields for full backward compatibility.
    #[must_use]
    pub fn effective_stock_display_mode(&self) -> SimStockDisplayMode {
        if (self.color_by_operation, self.show_error_heatmap) == self.synced_legacy_flags {
            self.stock_display_mode
        } else if self.show_error_heatmap {
            SimStockDisplayMode::ErrorHeatmap
        } else if self.color_by_operation {
            SimStockDisplayMode::ByOperation
        } else {
            SimStockDisplayMode::Metallic
        }
    }

    /// Synchronizes `stock_display_mode` with any external mutations to legacy boolean fields.
    pub fn sync_legacy_display_flags(&mut self) {
        let mode = self.effective_stock_display_mode();
        self.set_stock_display_mode(mode);
    }

    /// Sets the active 3D stock visualization mode and keeps legacy `show_error_heatmap` and
    /// `color_by_operation` booleans synchronized.
    pub fn set_stock_display_mode(&mut self, mode: SimStockDisplayMode) {
        self.stock_display_mode = mode;
        match mode {
            SimStockDisplayMode::Metallic => {
                self.show_error_heatmap = false;
                self.color_by_operation = false;
            }
            SimStockDisplayMode::ByOperation => {
                self.show_error_heatmap = false;
                self.color_by_operation = true;
            }
            SimStockDisplayMode::ErrorHeatmap => {
                self.show_error_heatmap = true;
            }
            SimStockDisplayMode::CuttingSpeedHeatmap
            | SimStockDisplayMode::FinishEstimateHeatmap => {
                self.show_error_heatmap = false;
            }
        }
        self.synced_legacy_flags = (self.color_by_operation, self.show_error_heatmap);
    }

    /// Returns the non-heatmap base display mode (`ByOperation` or `Metallic`) to restore when a
    /// heatmap toggle is turned off.
    #[must_use]
    pub const fn non_heatmap_fallback_mode(&self) -> SimStockDisplayMode {
        if self.color_by_operation {
            SimStockDisplayMode::ByOperation
        } else {
            SimStockDisplayMode::Metallic
        }
    }

    /// Returns the latest cached or result-embedded [`SurfaceFinishReport`], if available.
    #[must_use]
    pub fn active_surface_finish_report(&self) -> Option<&SurfaceFinishReport> {
        self.cached_surface_finish_report.as_ref().or_else(|| {
            self.active_result
                .as_ref()
                .and_then(|r| r.surface_finish_report.as_ref())
        })
    }

    /// Returns the active [`StockErrorReport`] evaluated at `self.heatmap_tolerance_mm`,
    /// caching recomputation when the user drags the tolerance selector.
    pub fn active_error_report(&mut self) -> Option<&StockErrorReport> {
        let res = self.active_result.as_ref()?;
        let base = res.error_report.as_ref()?;
        let tol_mm = self.heatmap_tolerance_mm.clamp(1e-4, 50.0);
        if (base.tolerance_mm - tol_mm).abs() <= 1e-6 {
            return Some(base);
        }
        let tol_key = (tol_mm * 10_000.0).round() as u32;
        let key = (self.active_run_id, tol_key);
        if self.cached_error_report_key != Some(key) {
            self.cached_error_report = res.compute_error_report_at_tolerance(tol_mm);
            self.cached_error_report_key = Some(key);
        }
        self.cached_error_report.as_ref().or(Some(base))
    }

    /// Resolves the [`SimStockColorMode`] for `material`, deferring CPU-heavy heatmaps during
    /// live playback while keeping GPU direct `ErrorHeatmap` instantaneous.
    #[must_use]
    pub fn active_stock_color_mode_for_material(
        &self,
        material: &WorkpieceMaterialProfile,
    ) -> SimStockColorMode {
        let mode = self.effective_stock_display_mode();
        match mode {
            SimStockDisplayMode::ErrorHeatmap
                if !self.is_playing || self.is_gpu_direct_active() =>
            {
                let tol = self.heatmap_tolerance_mm.clamp(1e-4, 50.0);
                let max_scale = self.heatmap_max_scale_mm.max(tol * 2.0);
                SimStockColorMode::ErrorHeatmap {
                    tolerance_mm: tol,
                    max_scale_mm: max_scale,
                }
            }
            SimStockDisplayMode::CuttingSpeedHeatmap if !self.is_playing => {
                let lo = material.recommended_sfm_range_m_min.0.max(1.0);
                let hi = material.recommended_sfm_range_m_min.1.max(lo + 1.0);
                let target = 0.5 * (lo + hi);
                SimStockColorMode::CuttingSpeedHeatmap {
                    min_m_min: lo,
                    target_m_min: target,
                    max_m_min: hi,
                }
            }
            SimStockDisplayMode::FinishEstimateHeatmap if !self.is_playing => {
                let target = self.finish_target_cusp_um.clamp(0.5, 50.0);
                let max_cusp = self.finish_max_cusp_um.max(target + 1.0);
                SimStockColorMode::FinishEstimateHeatmap {
                    target_cusp_um: target,
                    max_cusp_um: max_cusp,
                }
            }
            SimStockDisplayMode::ByOperation => SimStockColorMode::ByOperation,
            SimStockDisplayMode::Metallic => SimStockColorMode::Metallic,
            _ => {
                if self.color_by_operation {
                    SimStockColorMode::ByOperation
                } else {
                    SimStockColorMode::Metallic
                }
            }
        }
    }

    #[must_use]
    pub fn active_stock_color_mode(&self) -> SimStockColorMode {
        let fallback = default_surface_finish_material();
        self.active_stock_color_mode_for_material(&fallback)
    }

    /// Builds the floating viewport colorbar legend snapshot for the currently active stock
    /// heatmap mode (`ErrorHeatmap`, `CuttingSpeedHeatmap`, or `FinishEstimateHeatmap`).
    #[must_use]
    pub fn active_viewport_heatmap_legend(
        &self,
        project: &ProjectDocument,
        setup_idx: usize,
    ) -> Option<ViewportStockHeatmapLegend> {
        if !self.show_simulation || !self.show_machined_stock {
            return None;
        }
        let res = self.active_result.as_ref()?;
        if self.active_setup_idx != setup_idx {
            return None;
        }
        let mode = self.effective_stock_display_mode();
        if !mode.is_heatmap() {
            return None;
        }
        let unit = project.display_units;
        let material = project.effective_workpiece_material();

        match mode {
            SimStockDisplayMode::ErrorHeatmap => {
                let tol = self.heatmap_tolerance_mm.clamp(1e-4, 50.0);
                let max_scale = self.heatmap_max_scale_mm.max(tol * 2.0);
                let err_ref = self
                    .cached_error_report
                    .as_ref()
                    .or(res.error_report.as_ref());
                let summary_line = if let Some(rep) = err_ref {
                    format!(
                        "In-Tol: {:.1}% | RMS: {}",
                        rep.in_tolerance_surface_pct,
                        unit.format_length(rep.rms_error_mm)
                    )
                } else {
                    format!(
                        "Band: +/-{} | Max: {}",
                        unit.format_length(tol),
                        unit.format_length(max_scale)
                    )
                };
                Some(ViewportStockHeatmapLegend {
                    mode,
                    title: "Error Deviation Heatmap",
                    unit_label: unit.suffix(),
                    low_label: format!("-{} Gouge", unit.format_length(max_scale)),
                    mid_label: format!("+/-{} Tol", unit.format_length(tol)),
                    high_label: format!("+{} Excess", unit.format_length(max_scale)),
                    summary_line,
                    color_mode: SimStockColorMode::ErrorHeatmap {
                        tolerance_mm: tol,
                        max_scale_mm: max_scale,
                    },
                })
            }
            SimStockDisplayMode::CuttingSpeedHeatmap => {
                let lo = material.recommended_sfm_range_m_min.0.max(1.0);
                let hi = material.recommended_sfm_range_m_min.1.max(lo + 1.0);
                let target = 0.5 * (lo + hi);
                let spike = 1.35 * hi;
                let summary_line = if let Some(rep) = self.active_surface_finish_report() {
                    format!(
                        "Med Vc: {} | Rub: {:.1}% | Spike: {:.1}%",
                        format_surface_speed(rep.median_vc_m_min, unit),
                        rep.rubbing_area_pct,
                        rep.speed_spike_area_pct
                    )
                } else {
                    "Computing surface cutting speed...".to_string()
                };
                Some(ViewportStockHeatmapLegend {
                    mode,
                    title: "Cutting-Speed Heatmap",
                    unit_label: unit.surface_speed_suffix(),
                    low_label: "0 Rub".to_string(),
                    mid_label: format!(
                        "{}-{} Opt",
                        unit.surface_speed_from_m_min(lo).round() as i64,
                        unit.surface_speed_from_m_min(hi).round() as i64
                    ),
                    high_label: format!("{} Spike", format_surface_speed(spike, unit)),
                    summary_line,
                    color_mode: SimStockColorMode::CuttingSpeedHeatmap {
                        min_m_min: lo,
                        target_m_min: target,
                        max_m_min: hi,
                    },
                })
            }
            SimStockDisplayMode::FinishEstimateHeatmap => {
                let target = self.finish_target_cusp_um.clamp(0.5, 50.0);
                let max_cusp = self.finish_max_cusp_um.max(target + 1.0);
                let unit_label = match unit {
                    DisplayUnit::Millimeter => "um",
                    DisplayUnit::Inch => "uin",
                };
                let summary_line = if let Some(rep) = self.active_surface_finish_report() {
                    format!(
                        "Cusp: {} | Dwell: {:.1}% | Score: {:.0}%",
                        format_cusp_height(rep.median_estimated_cusp_um, unit),
                        rep.dwell_area_pct,
                        rep.estimated_finish_score * 100.0
                    )
                } else {
                    "Computing surface finish estimate...".to_string()
                };
                Some(ViewportStockHeatmapLegend {
                    mode,
                    title: "Finish-Estimate Heatmap",
                    unit_label,
                    low_label: "0 Smooth".to_string(),
                    mid_label: format!("{} Target", format_cusp_height(target, unit)),
                    high_label: format!("{} Rough", format_cusp_height(max_cusp, unit)),
                    summary_line,
                    color_mode: SimStockColorMode::FinishEstimateHeatmap {
                        target_cusp_um: target,
                        max_cusp_um: max_cusp,
                    },
                })
            }
            SimStockDisplayMode::Metallic | SimStockDisplayMode::ByOperation => None,
        }
    }

    /// Extracts the preview stock mesh from the active [`SetupSimulationResult`] using this
    /// panel's active color mode and the requested `smooth_skinning` setting.
    pub fn extract_preview_mesh(&self, smooth_skinning: bool) -> Result<SimStockMesh, String> {
        let material = default_surface_finish_material();
        let (mesh, _) = self.extract_preview_mesh_for_material(smooth_skinning, &material)?;
        Ok(mesh)
    }

    /// Extracts the preview stock mesh and optional [`SurfaceFinishReport`] using `material`.
    pub fn extract_preview_mesh_for_material(
        &self,
        smooth_skinning: bool,
        material: &WorkpieceMaterialProfile,
    ) -> Result<(SimStockMesh, Option<SurfaceFinishReport>), String> {
        let Some(res) = self.active_result.as_ref() else {
            return Err("No active simulation result available for mesh extraction.".to_string());
        };
        let color_mode = self.active_stock_color_mode_for_material(material);
        let opts = chip_sim::SimMeshOptions::new(color_mode, smooth_skinning);
        if color_mode.is_surface_analysis_heatmap() {
            Ok(
                res.extract_stock_mesh_with_surface_analysis(
                    &res.final_stock,
                    opts,
                    material,
                    None,
                ),
            )
        } else {
            Ok((
                res.extract_stock_mesh_with_options(&res.final_stock, opts),
                None,
            ))
        }
    }

    /// Serializes the active single-setup simulation or completed multi-setup batch summary
    /// into a structured pretty-printed JSON metrology & crash report (`M89`).
    pub fn build_metrology_report_json(
        &mut self,
        project: &ProjectDocument,
    ) -> Result<String, String> {
        let tol_mm = self.heatmap_tolerance_mm.clamp(1e-4, 50.0);
        let max_scale_mm = self.heatmap_max_scale_mm.clamp(0.05, 20.0);

        let build_setup_entry = |setup_id: &str,
                                 setup_name: &str,
                                 sim: &SetupSimulationResult|
         -> SetupMetrologyReportJson {
            let err_report = sim.error_report.as_ref().map(|base| {
                if (base.tolerance_mm - tol_mm).abs() <= 1e-6 {
                    base.clone()
                } else {
                    sim.compute_error_report_at_tolerance(tol_mm)
                        .unwrap_or_else(|| base.clone())
                }
            });
            let stock_kind = chip_stock::stock_kind_slug(sim.stock_kind());
            let counts = sim.diagnostic_counts();
            SetupMetrologyReportJson {
                setup_id: setup_id.to_string(),
                setup_name: setup_name.to_string(),
                carried_over_from_setup: sim.carried_over_from_setup.clone(),
                engine: sim.engine,
                stock_kind: stock_kind.to_string(),
                resolution: sim.resolution,
                backend: sim.active_backend.clone(),
                timing: sim.timing,
                total_time_sec: sim.timeline.total_time_sec,
                total_time_hms: format_cycle_time_hms(sim.timeline.total_time_sec),
                cutting_time_sec: sim.timeline.total_cutting_time_sec,
                rapid_time_sec: sim.timeline.total_rapid_time_sec,
                tool_change_time_sec: sim.timeline.total_tool_change_time_sec,
                initial_stock_volume_mm3: sim.initial_stock_volume_mm3,
                remaining_stock_volume_mm3: sim.remaining_stock_volume_mm3,
                removed_volume_mm3: sim.removed_volume_mm3,
                critical_error_count: counts.critical_errors,
                warning_count: counts.warnings,
                diagnostics: sim.diagnostics.clone(),
                error_report: err_report,
            }
        };

        let (setups, cumulative_error_report) = if let Some(summary) = &self.multi_setup_summary {
            let entries: Vec<SetupMetrologyReportJson> = summary
                .setups
                .iter()
                .map(|s| build_setup_entry(&s.setup_id, &s.setup_name, s.result.as_ref()))
                .collect();
            let cumulative = entries.iter().rev().find_map(|e| e.error_report.clone());
            (entries, cumulative)
        } else if let Some(res) = self.active_result.clone() {
            let (sid, sname) = project.setups.get(self.active_setup_idx).map_or_else(
                || ("setup_1".to_string(), "Active Setup".to_string()),
                |s| (s.id.clone(), s.name.clone()),
            );
            let entry = build_setup_entry(&sid, &sname, res.as_ref());
            let cum = entry.error_report.clone();
            (vec![entry], cum)
        } else {
            return Err("No simulation result available to export.".to_string());
        };

        let passed = setups.iter().all(|s| s.critical_error_count == 0);
        let report = SimMetrologyReportJson {
            project_name: project.project_name.clone(),
            passed,
            heatmap_tolerance_mm: tol_mm,
            heatmap_max_scale_mm: max_scale_mm,
            verify_config: self.verify_config,
            setups,
            cumulative_error_report,
        };
        serde_json::to_string_pretty(&report).map_err(|e| format!("JSON serialization error: {e}"))
    }

    /// Prompts for a `.json` destination path and writes the metrology & crash verification report.
    pub fn export_metrology_json_dialog(
        &mut self,
        project: &ProjectDocument,
        logs: &mut Vec<String>,
    ) {
        let json = match self.build_metrology_report_json(project) {
            Ok(s) => s,
            Err(err) => {
                logs.push(format!("ERROR exporting metrology JSON: {err}"));
                return;
            }
        };
        let safe_stem: String = project
            .project_name
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        let default_name = if safe_stem.trim_matches('_').is_empty() {
            "simulation_metrology.json".to_string()
        } else {
            format!("{}_metrology.json", safe_stem.trim_matches('_'))
        };
        if let Some(dest) = rfd::FileDialog::new()
            .add_filter("Simulation Metrology JSON", &["json"])
            .set_file_name(default_name)
            .save_file()
        {
            match std::fs::write(&dest, json) {
                Ok(()) => logs.push(format!(
                    "Exported simulation metrology JSON report to '{}'.",
                    dest.display()
                )),
                Err(e) => logs.push(format!(
                    "ERROR writing metrology JSON '{}': {e}",
                    dest.display()
                )),
            }
        }
    }
}
