//! Multi-Driver BDD Architecture (`InProcessDriver`, `CliDriver`, `GuiDriver`, `McpDriver`).
//!
//! Decouples Gherkin behavioral scenarios (`behavior/**/*.feature`) from the user-interface
//! boundary exercising ChipCutter so the exact same `.feature` files run identically across:
//! - [`DriverKind::InProcess`]: direct Rust domain crate APIs.
//! - [`DriverKind::Cli`]: real `chipcutter` CLI parser (`clap`), command dispatcher, exit codes,
//!   stdout/stderr/JSON output, and on-disk project/G-code/STL/bundle artifacts.
//! - [`DriverKind::Gui`]: headless `egui` / `wgpu` GUI interaction layer (`@gui` scenarios).
//! - [`DriverKind::Mcp`]: real `chip-mcp` JSON-RPC 2.0 `McpServer<HeadlessMcpBackend>` tool,
//!   resource, and prompt dispatch over isolated on-disk workspaces.

pub(crate) mod backplot_shared;
pub mod cli;
pub mod gui;
pub mod in_process;
pub mod mcp;
pub(crate) mod mcp_shared;
pub mod p46_types;
pub mod remediation_r1_types;
pub mod remediation_r2_types;
pub mod remediation_r3_types;
pub mod remediation_r4_types;
pub mod surface_types;
pub use remediation_r1_types::*;
pub use remediation_r3_types::*;

use std::{
    collections::{BTreeMap, BTreeSet},
    env, fmt, fs,
    path::{Path, PathBuf},
    str::FromStr,
    sync::Arc,
};

use chip_cad::{
    CadDocument, CadError, EdgeId, FaceId, MeasurementResult, MeshUnitKind, ModelTransform,
    OrientedEdgeUse, PartKey, PickFilter, PickTarget,
};
use chip_cam::{
    CamError, FixturePlateClamp, FixturePlatePin, FixturePlatePreset, FixturePlateSlotIssue,
    GeneratedToolpath, GridCoord, InceptionJawMode, OperationKind, ParallelsSpec, PinWcsZDatum,
    ProbedPinDatumSummary, ReachAnalysisResult, ResolvedSetup, RotaryChuckKind,
    RotaryFixturePreset, RotaryJawOrientation, SetupBlock123Spec, SetupModelTransform,
    StockTransform, VBlockSpec, VisePreset,
};
use chip_cli::CliRunOutput;
use chip_demos::SampleId;
use chip_machines::MachineDefinition;
use chip_math::{ArcPolyline2D, DVec2, DVec3, Ray3};
use chip_post::{PostError, PostOutputFile, PostProfile};
use chip_project::{
    CadReloadReport, FixturePlateWorkflowConfig, FlipJigConfig, FlipJigPlan,
    GenerationProgressSnapshot, ProjectDocument, ProjectMachinabilityReport,
    ProjectValidationReport, SoftJawConfig, SoftJawPlan, TempExtractGuard, ToolpathCache,
    create_private_temp_extract_dir,
};
use chip_sim::{
    SetupSimulationResult, SimComputeBackendChoice, SimDiagnostic, SimDiagnosticCounts,
    SimEngineKind, SimIssueKind, SimResolution, SimVerificationConfig, SurfaceFinishReport,
};
use chip_sketch::{
    DxfImportReport, SketchEntityEntry, SketchLayer, SketchPickHit, SketchSnapResult,
    SketchTextSpec, SvgImportReport, VectorImportUnits,
};
use chip_stock::StockErrorReport;
use chip_tools::{ChipThinningHint, CuttingPreset, FusionImportError, FusionImportReport, Tool};

use crate::registry::StepError;

#[cfg(test)]
pub use backplot_shared::BackplotParseDiagObs;
pub use backplot_shared::{BackplotRunObservation, BackplotSimDiagObs, DriverBackplotRequest};
pub use cli::CliDriver;
pub use gui::GuiDriver;
pub use in_process::InProcessDriver;
pub use mcp::McpDriver;
pub use remediation_r4_types::*;
pub use surface_types::*;

/// Supported user-interface drivers for executing `behavior/**/*.feature` scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DriverKind {
    /// Direct in-process Rust crate API execution (default).
    InProcess,
    /// Real `chipcutter` CLI invocation (`chip_cli::run_from_args`) over scoped disk workspaces.
    Cli,
    /// Headless `egui` / `wgpu` GUI driver exercising interactive UI controls and viewport workflows.
    Gui,
    /// Real `chip-mcp` JSON-RPC 2.0 server (`McpServer<HeadlessMcpBackend>`) over scoped workspaces.
    Mcp,
}

impl DriverKind {
    /// Ordered list of all available drivers (used by `--driver all` parity reports).
    pub const ALL: [Self; 4] = [Self::InProcess, Self::Cli, Self::Gui, Self::Mcp];

    /// Canonical lowercase CLI/env identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InProcess => "in-process",
            Self::Cli => "cli",
            Self::Gui => "gui",
            Self::Mcp => "mcp",
        }
    }

    /// Instantiates a fresh boxed [`BddDriver`] for this driver kind.
    #[must_use]
    pub fn create_driver(self) -> Box<dyn BddDriver> {
        match self {
            Self::InProcess => Box::new(InProcessDriver::new()),
            Self::Cli => Box::new(CliDriver::new()),
            Self::Gui => Box::new(GuiDriver::new()),
            Self::Mcp => Box::new(McpDriver::new()),
        }
    }
}

impl fmt::Display for DriverKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for DriverKind {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "in-process" | "in_process" | "inprocess" => Ok(Self::InProcess),
            "cli" => Ok(Self::Cli),
            "gui" => Ok(Self::Gui),
            "mcp" => Ok(Self::Mcp),
            other => Err(format!(
                "invalid BDD driver `{other}` (expected `in-process`, `cli`, `gui`, or `mcp`)"
            )),
        }
    }
}

/// Driver selection parsed from `CHIP_BDD_DRIVER` or `bdd-report --driver <...>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DriverSelection {
    Single(DriverKind),
    All,
}

impl DriverSelection {
    /// Expands this selection into the ordered list of [`DriverKind`]s to execute.
    #[must_use]
    pub fn drivers(self) -> Vec<DriverKind> {
        match self {
            Self::Single(d) => vec![d],
            Self::All => DriverKind::ALL.to_vec(),
        }
    }
}

impl fmt::Display for DriverSelection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Single(d) => d.fmt(f),
            Self::All => f.write_str("all"),
        }
    }
}

impl FromStr for DriverSelection {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let norm = s.trim().to_ascii_lowercase();
        if norm == "all" {
            Ok(Self::All)
        } else {
            DriverKind::from_str(&norm).map(Self::Single)
        }
    }
}

/// Reads `CHIP_BDD_DRIVER` (defaulting to [`DriverSelection::Single(DriverKind::InProcess)`]).
pub fn configured_driver_selection() -> Result<DriverSelection, String> {
    match env::var("CHIP_BDD_DRIVER") {
        Ok(raw) if !raw.trim().is_empty() => DriverSelection::from_str(&raw),
        _ => Ok(DriverSelection::Single(DriverKind::InProcess)),
    }
}

/// Helper for returning a uniform [`StepError::UnsupportedByDriver`].
#[must_use]
pub fn unsupported(driver: DriverKind, action: impl Into<String>) -> StepError {
    StepError::UnsupportedByDriver {
        driver,
        action: action.into(),
    }
}

/// Helper for returning a uniform [`StepError::NotApplicableToDriver`] for behaviors that
/// permanently belong to a different interface surface (e.g., pointer/viewport GUI interactions
/// under [`DriverKind::Cli`], or CLI-only build flags under [`DriverKind::Gui`]).
#[must_use]
pub fn not_applicable(driver: DriverKind, action: impl Into<String>) -> StepError {
    StepError::NotApplicableToDriver {
        driver,
        action: action.into(),
    }
}

/// Scoped temporary workspace pool shared by filesystem-backed BDD drivers ([`CliDriver`],
/// [`GuiDriver`]). Every directory allocated through [`Self::alloc_dir`] is tracked by a
/// [`TempExtractGuard`] and automatically cleaned up when the owning driver is dropped.
#[derive(Debug, Default)]
pub(crate) struct TempWorkspacePool {
    guards: Vec<TempExtractGuard>,
}

impl TempWorkspacePool {
    /// Allocates a fresh private temporary directory with `prefix` and registers it for cleanup.
    pub(crate) fn alloc_dir(&mut self, prefix: &str) -> Result<PathBuf, StepError> {
        let dir = create_private_temp_extract_dir(prefix).map_err(|e| {
            StepError::Execution(format!("create private temp dir '{prefix}': {e}"))
        })?;
        self.guards.push(TempExtractGuard::new(dir.clone()));
        Ok(dir)
    }

    /// Writes `bytes` to `dir.join(rel)`, creating parent directories as needed, and returns the
    /// resulting file path.
    pub(crate) fn write_file(dir: &Path, rel: &str, bytes: &[u8]) -> Result<PathBuf, StepError> {
        let path = dir.join(rel);
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent).map_err(|e| {
                StepError::Execution(format!("create dir '{}': {e}", parent.display()))
            })?;
        }
        fs::write(&path, bytes)
            .map_err(|e| StepError::Execution(format!("write file '{}': {e}", path.display())))?;
        Ok(path)
    }

    /// Number of tracked temporary workspaces currently owned by this pool.
    #[must_use]
    pub(crate) fn len(&self) -> usize {
        self.guards.len()
    }
}

/// Summary of raw vs. smoothed preview mesh extraction and metrology invariance.
#[derive(Debug, Clone)]
pub struct DriverSmoothPreviewSummary {
    pub raw_vertex_count: usize,
    pub raw_triangle_count: usize,
    pub raw_non_flat_quad_count: usize,
    pub smoothed_vertex_count: usize,
    pub smoothed_triangle_count: usize,
    pub smoothed_non_flat_quad_count: usize,
    pub volume_before_mm3: f64,
    pub volume_after_mm3: f64,
    pub volume_delta_mm3: f64,
    pub metrology_invariant: bool,
}

/// One solid span intersected along a WCS ray probe in final simulated stock.
#[derive(Debug, Clone)]
pub struct DriverRaySpan {
    pub t_enter: f64,
    pub t_exit: f64,
    pub length_mm: f64,
    pub entry_wcs: [f64; 3],
    pub exit_wcs: [f64; 3],
}

/// Result of probing final simulated stock along a single WCS ray.
#[derive(Debug, Clone)]
pub struct DriverRayProbeResult {
    pub origin_wcs: [f64; 3],
    pub dir_wcs: [f64; 3],
    pub hit: bool,
    pub span_count: usize,
    pub spans: Vec<DriverRaySpan>,
}

/// Verification result for a single holding-tab bridge in simulated final stock.
#[derive(Debug, Clone)]
pub struct DriverTabCheck {
    pub op_id: String,
    pub op_name: String,
    pub tab_index: usize,
    pub expected_min_bridge_z_wcs: f64,
    pub actual_bridge_z_wcs: f64,
    pub adjacent_kerf_z_wcs: f64,
    pub intact: bool,
    pub detail: Option<String>,
}

/// Aggregate holding-tab verification summary from simulation.
#[derive(Debug, Clone)]
pub struct DriverTabVerification {
    pub total_tabs: usize,
    pub intact_tabs: usize,
    pub failed_tabs: usize,
    pub passed: bool,
    pub checks: Vec<DriverTabCheck>,
}

/// Driver-neutral simulation summary returned by both [`InProcessDriver`] and [`CliDriver`].
#[derive(Debug)]
pub struct DriverSimResult {
    pub carried_over_from_setup: Option<String>,
    pub stock_kind: String,
    pub initial_stock_volume_mm3: f64,
    pub starting_stock_volume_mm3: f64,
    pub remaining_stock_volume_mm3: f64,
    pub removed_volume_mm3: f64,
    pub total_time_sec: f64,
    pub critical_error_count: usize,
    pub warning_count: usize,
    pub diagnostics: Vec<SimDiagnostic>,
    pub error_report: Option<StockErrorReport>,
    pub surface_finish_report: Option<SurfaceFinishReport>,
    pub smooth_preview: Option<DriverSmoothPreviewSummary>,
    pub ray_probes: Vec<DriverRayProbeResult>,
    pub tab_verification: Option<DriverTabVerification>,
    /// Optional cylindrical rotary U-zone quality metrics when `rotary_u_zones` were requested.
    pub rotary_zone_metrics: Option<DriverRotaryZoneMetrics>,
    /// Populated by [`InProcessDriver`] for deep stock/mesh assertions (tab bridges, display mesh).
    pub full_result: Option<SetupSimulationResult>,
    /// Whether this simulation executed on a GPU compute backend (`wgpu`).
    pub backend_is_gpu: bool,
    /// Optional binary STL bytes exported from the final remaining stock mesh.
    pub exported_stock_stl_bytes: Option<Vec<u8>>,
}

/// Cylindrical rotary U-zone surface quality metrology summary.
#[derive(Debug, Clone)]
pub struct DriverRotaryZoneMetrics {
    pub sample_count: usize,
    pub rms_mm: f64,
    pub signed_bias_mm: f64,
    pub max_gouge_mm: f64,
    pub in_tol_pct: f64,
}

impl DriverSimResult {
    /// Clones all driver-neutral summary, metrology, diagnostic, and backend fields without the
    /// heavy in-process `full_result` handle.
    #[must_use]
    pub fn clone_summary(&self) -> Self {
        Self {
            carried_over_from_setup: self.carried_over_from_setup.clone(),
            stock_kind: self.stock_kind.clone(),
            initial_stock_volume_mm3: self.initial_stock_volume_mm3,
            starting_stock_volume_mm3: self.starting_stock_volume_mm3,
            remaining_stock_volume_mm3: self.remaining_stock_volume_mm3,
            removed_volume_mm3: self.removed_volume_mm3,
            total_time_sec: self.total_time_sec,
            critical_error_count: self.critical_error_count,
            warning_count: self.warning_count,
            diagnostics: self.diagnostics.clone(),
            error_report: self.error_report.clone(),
            surface_finish_report: self.surface_finish_report.clone(),
            smooth_preview: self.smooth_preview.clone(),
            ray_probes: self.ray_probes.clone(),
            tab_verification: self.tab_verification.clone(),
            rotary_zone_metrics: self.rotary_zone_metrics.clone(),
            full_result: None,
            backend_is_gpu: self.backend_is_gpu,
            exported_stock_stl_bytes: self.exported_stock_stl_bytes.clone(),
        }
    }

    /// Wraps a full in-process [`SetupSimulationResult`].
    #[must_use]
    pub fn from_in_process(sim: SetupSimulationResult) -> Self {
        let starting_stock_volume_mm3 = sim.reconstruct_stock_at_time(0.0).compute_volume_mm3();
        let stock_kind = match sim.stock_kind() {
            chip_sim::StockModelKind::Heightfield25D => "heightfield",
            chip_sim::StockModelKind::TriDexel3D => "tri_dexel",
            chip_sim::StockModelKind::Cylindrical4Axis(_) => "cylindrical",
        }
        .to_string();
        let counts = sim.diagnostic_counts();
        let backend_is_gpu = sim.active_backend.is_gpu;
        Self {
            carried_over_from_setup: sim.carried_over_from_setup.clone(),
            stock_kind,
            initial_stock_volume_mm3: sim.initial_stock_volume_mm3,
            starting_stock_volume_mm3,
            remaining_stock_volume_mm3: sim.remaining_stock_volume_mm3,
            removed_volume_mm3: sim.removed_volume_mm3,
            total_time_sec: sim.timeline.total_time_sec,
            critical_error_count: counts.critical_errors,
            warning_count: counts.warnings,
            diagnostics: sim.diagnostics.clone(),
            error_report: sim.error_report.clone(),
            surface_finish_report: sim.surface_finish_report.clone(),
            smooth_preview: None,
            ray_probes: Vec::new(),
            tab_verification: None,
            rotary_zone_metrics: None,
            full_result: Some(sim),
            backend_is_gpu,
            exported_stock_stl_bytes: None,
        }
    }

    /// Returns a single-pass canonical tally of all simulation diagnostics.
    #[must_use]
    pub fn diagnostic_counts(&self) -> SimDiagnosticCounts {
        SimDiagnosticCounts::from_diagnostics(&self.diagnostics)
    }

    /// Returns the deduplicated, deterministically ordered set of fixture IDs that triggered
    /// [`SimIssueKind::FixtureCollision`] diagnostics.
    #[must_use]
    pub fn colliding_fixture_ids(&self) -> BTreeSet<String> {
        self.diagnostics
            .iter()
            .filter(|d| d.kind == SimIssueKind::FixtureCollision)
            .filter_map(|d| d.fixture_id.clone())
            .collect()
    }

    /// Returns `true` when this simulation used rotary cylindrical stock.
    #[must_use]
    pub fn is_cylindrical(&self) -> bool {
        self.stock_kind == "cylindrical"
    }

    /// Returns `true` when this simulation reported at least one critical error.
    #[must_use]
    pub fn has_critical_errors(&self) -> bool {
        self.critical_error_count > 0
    }
}

/// Result of reloading a revised STEP model through a [`BddDriver`].
#[derive(Debug)]
pub struct DriverReloadOutcome {
    pub cad_doc: CadDocument,
    pub report: CadReloadReport,
}

/// Parameters for single-setup simulation through [`BddDriver::simulate_setup`].
pub struct DriverSimSetupRequest<'a> {
    pub project: &'a ProjectDocument,
    pub setup_idx: usize,
    pub cad_doc: &'a CadDocument,
    pub cad_revision: u64,
    pub cache: &'a ToolpathCache,
    pub model_bytes: Option<(&'a str, &'a [u8])>,
    /// Optional multi-model map (`rel_path -> raw bytes`) materialized alongside `model_bytes`
    /// by disk-backed drivers (`CliDriver`).
    pub extra_model_files: Option<&'a BTreeMap<String, Vec<u8>>>,
    pub resolution: SimResolution,
    pub engine: SimEngineKind,
    pub verify_config: SimVerificationConfig,
    /// Initialize volumetric Tri-Dexel stock from the target part solid.
    pub initial_stock_from_part: bool,
    /// Extract raw vs. crease-preserving smoothed preview meshes and verify metrology invariance.
    pub smooth_preview: bool,
    /// Evaluate surface cutting-speed, rubbing/dwell/spike, and theoretical finish roughness.
    pub surface_finish: bool,
    /// Verify uncut holding-tab bridge Z material at every generated tab marker.
    pub verify_tabs: bool,
    /// Optional WCS rays `(origin, dir)` to probe solid stock spans in final stock.
    pub probe_rays: Vec<(DVec3, DVec3)>,
    /// Optional surface deviation tolerance override (`--tolerance`) for `StockErrorReport`.
    pub tolerance_mm: Option<f64>,
    /// Optional pre-built `(op_id, GeneratedToolpath)` pairs for fault-injection / synthetic CL sim.
    pub cl_override: Option<&'a [(String, GeneratedToolpath)]>,
    /// Optional cylindrical rotary U-intervals `(u_min, u_max)` for surface-quality metrology.
    pub rotary_u_zones: Vec<(f64, f64)>,
    /// Compute backend selection (`Cpu`, `Auto`, or `Gpu`).
    pub backend_choice: SimComputeBackendChoice,
    /// When `true`, export the final remaining stock mesh as binary STL bytes.
    pub export_stock_stl: bool,
}

impl<'a> DriverSimSetupRequest<'a> {
    /// Builds a standard simulation request with optional extensions defaulted off.
    #[must_use]
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        project: &'a ProjectDocument,
        setup_idx: usize,
        cad_doc: &'a CadDocument,
        cad_revision: u64,
        cache: &'a ToolpathCache,
        model_bytes: Option<(&'a str, &'a [u8])>,
        resolution: SimResolution,
        engine: SimEngineKind,
        verify_config: SimVerificationConfig,
    ) -> Self {
        Self {
            project,
            setup_idx,
            cad_doc,
            cad_revision,
            cache,
            model_bytes,
            extra_model_files: None,
            resolution,
            engine,
            verify_config,
            initial_stock_from_part: false,
            smooth_preview: false,
            surface_finish: false,
            verify_tabs: false,
            probe_rays: Vec::new(),
            tolerance_mm: None,
            cl_override: None,
            rotary_u_zones: Vec::new(),
            backend_choice: SimComputeBackendChoice::Cpu,
            export_stock_stl: false,
        }
    }
}

/// Parameters for parallel toolpath generation through [`BddDriver::generate_project`].
pub struct DriverGenerateRequest<'a> {
    pub project: &'a mut ProjectDocument,
    pub cad_doc: &'a CadDocument,
    pub cad_revision: u64,
    pub cache: &'a mut ToolpathCache,
    pub model_bytes: Option<(&'a str, &'a [u8])>,
    /// Optional multi-model map (`rel_path -> raw bytes`) materialized alongside `model_bytes`
    /// by disk-backed drivers (`CliDriver`).
    pub extra_model_files: Option<&'a BTreeMap<String, Vec<u8>>>,
    pub setup_filter: Option<&'a str>,
    pub op_filter: Option<&'a str>,
}

/// Outcome of toolpath generation through [`BddDriver::generate_project`].
#[derive(Debug)]
pub struct DriverGenerateOutcome {
    pub generated: Vec<(String, String, Arc<GeneratedToolpath>)>,
    pub errors: Vec<(String, String)>,
}

impl DriverGenerateOutcome {
    /// Returns `true` when zero operation errors occurred.
    #[must_use]
    pub fn is_ok(&self) -> bool {
        self.errors.is_empty()
    }
}

/// Outcome of applying Machinability Advisor fixes through [`BddDriver::apply_machinability_fixes`].
#[derive(Debug)]
pub struct DriverAdvisorFixOutcome {
    pub before: ProjectMachinabilityReport,
    pub after: ProjectMachinabilityReport,
    pub applied_count: usize,
}

/// Inputs for the coupled feeds/speeds & radial chip-thinning calculator.
#[derive(Debug, Clone)]
pub struct DriverFeedsCalcRequest {
    pub diameter_mm: f64,
    pub flutes: u32,
    pub vc_initial_m_min: f64,
    pub fz_initial_mm_tooth: f64,
    pub vc_updated_m_min: f64,
    pub rpm_updated: f64,
    pub fz_updated_mm_tooth: f64,
    pub vf_updated_mm_min: f64,
    pub stepover_mm: f64,
}

/// Coupled feeds/speeds & radial chip-thinning results across all update modes.
#[derive(Debug, Clone)]
pub struct DriverFeedsCalcResult {
    pub preset_after_vc_lock: CuttingPreset,
    pub preset_after_vc_unlock: CuttingPreset,
    pub preset_after_rpm: CuttingPreset,
    pub preset_after_fz: CuttingPreset,
    pub preset_after_vf: CuttingPreset,
    pub thinning_hint: Option<ChipThinningHint>,
    pub no_thinning_hint: Option<ChipThinningHint>,
    pub adaptive_feed: f64,
}

/// Atomic post-processor profile store action executed inside an isolated `config_dir`.
#[derive(Debug, Clone)]
pub enum DriverPostProfileAction<'a> {
    /// Clone `source` onto `target_id` with `target_name` and persist in `config_dir`.
    Clone {
        source: &'a PostProfile,
        target_id: &'a str,
        target_name: &'a str,
    },
    /// Edit `coord_decimals` on `profile` and persist in `config_dir`.
    EditCoordDecimals {
        profile: &'a PostProfile,
        coord_decimals: usize,
    },
    /// Delete profile `id` from `config_dir`.
    Delete { id: &'a str },
    /// Export profile `id` from `config_dir` to `dest`.
    Export { id: &'a str, dest: &'a Path },
    /// Import profile from `src` into `config_dir`.
    Import { src: &'a Path },
}

/// Atomic machine profile store action executed inside an isolated `config_dir`.
#[derive(Debug, Clone)]
pub enum DriverMachineProfileAction<'a> {
    /// Clone `source` onto `target_id` with `target_name` and persist in `config_dir`.
    Clone {
        source: &'a MachineDefinition,
        target_id: &'a str,
        target_name: &'a str,
    },
    /// Edit `travel_mm.x_mm` on `machine` and persist in `config_dir`.
    EditXTravel {
        machine: &'a MachineDefinition,
        x_travel_mm: f64,
    },
    /// Delete machine `id` from `config_dir`.
    Delete { id: &'a str },
    /// Export machine `id` from `config_dir` to `dest`.
    Export { id: &'a str, dest: &'a Path },
    /// Import machine from `src` into `config_dir`.
    Import { src: &'a Path },
}

/// Specification for applying an independent per-setup model pose via
/// [`BddDriver::set_setup_model_pose`].
#[derive(Debug, Clone)]
pub enum DriverModelPoseSpec {
    /// Rotate by `angle_deg` around `axis` about the CAD AABB center, then translate.
    AxisAngle {
        axis: [f64; 3],
        angle_deg: f64,
        translate_mm: [f64; 3],
    },
    /// Apply direct intrinsic XYZ Euler angles (degrees) and linear translation.
    Euler {
        euler_deg: [f64; 3],
        translate_mm: [f64; 3],
    },
}

/// Single tool entry in a Global Tool Library catalog view for an active machine.
#[derive(Debug, Clone)]
pub struct DriverGlobalToolEntry {
    pub id: String,
    pub is_flat_endmill: bool,
    pub is_user: bool,
    pub is_preferred: bool,
}

/// Driver-neutral Global Tool Library catalog view queried for a specific machine profile.
#[derive(Debug, Clone)]
pub struct DriverGlobalToolCatalogView {
    pub preferred_count: usize,
    pub entries: Vec<DriverGlobalToolEntry>,
}

/// Specification for authoring a parametric stock-linked sketch with rectangle and bolt circle.
#[derive(Debug, Clone)]
pub struct DriverParametricSketchSpec {
    pub setup_id: String,
    pub sketch_id: String,
    pub sketch_name: String,
    pub rect_entity_id: String,
    pub pattern_entity_id: String,
    pub margin_mm: f64,
    pub corner_radius_mm: f64,
    pub bolt_circle_dia_mm: f64,
    pub hole_dia_mm: f64,
    pub hole_count: u32,
    pub start_angle_deg: f64,
}

/// Parameters for posting G-code for a setup through [`BddDriver::post_project_setup`].
pub struct DriverPostRequest<'a> {
    pub project: &'a ProjectDocument,
    pub setup_idx: usize,
    pub cad_doc: &'a CadDocument,
    pub cad_revision: u64,
    pub cache: &'a ToolpathCache,
    pub model_bytes: Option<(&'a str, &'a [u8])>,
    /// Optional multi-model map (`rel_path -> raw bytes`) materialized alongside `model_bytes`
    /// by disk-backed drivers (`CliDriver`).
    pub extra_model_files: Option<&'a BTreeMap<String, Vec<u8>>>,
    pub post_profile: &'a PostProfile,
    pub program_stem: &'a str,
}

/// Outcome of packing and unpacking a portable `.chipz` bundle through a [`BddDriver`].
#[derive(Debug)]
pub struct DriverBundleRoundtripOutcome {
    pub model_count: usize,
    pub custom_post_count: usize,
    pub custom_machine_count: usize,
    pub unpacked_project: ProjectDocument,
    pub extract_dir: PathBuf,
}

/// Structured classification for rejected `.chipz` bundle pack/unpack operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriverBundleErrorKind {
    CorruptZip,
    UnsafePath,
    ArchiveTooLarge,
    ExternalAssetBlocked,
    MissingProjectToml,
    MissingModelBytes,
    ModelHashMismatch,
    Other,
}

impl DriverBundleErrorKind {
    /// Classifies a human-readable CLI/MCP/GUI bundle error message into a canonical variant.
    #[must_use]
    pub fn classify_message(msg: &str) -> Self {
        let lower = msg.to_ascii_lowercase();
        if lower.contains("exceeds maximum")
            || lower.contains("too large")
            || lower.contains("entry limit")
        {
            Self::ArchiveTooLarge
        } else if lower.contains("allow-external-assets")
            || lower.contains("allow_external_assets")
            || lower.contains("outside the project directory")
            || lower.contains("external or unexpected asset")
        {
            Self::ExternalAssetBlocked
        } else if lower.contains("does not contain `project.chip.toml`")
            || lower.contains("missing") && lower.contains("project.chip.toml")
            || lower.contains("project.chip.toml") && lower.contains("not")
        {
            Self::MissingProjectToml
        } else if lower.contains("sha-256 mismatch")
            || lower.contains("hash mismatch")
            || lower.contains("checksum")
        {
            Self::ModelHashMismatch
        } else if lower.contains("missing step model bytes")
            || lower.contains("missing model")
            || lower.contains("no such file")
            || lower.contains("cannot find")
            || lower.contains("not found")
        {
            Self::MissingModelBytes
        } else if lower.contains("unsafe")
            || lower.contains("zip-slip")
            || lower.contains("traversal")
            || lower.contains("escape")
            || lower.contains("..")
        {
            Self::UnsafePath
        } else if lower.contains("zip") || lower.contains("archive") || lower.contains("corrupt") {
            Self::CorruptZip
        } else {
            Self::Other
        }
    }

    /// Classifies an exact [`chip_project::BundleError`] into a canonical [`Self`].
    #[must_use]
    pub fn from_bundle_error(err: &chip_project::BundleError) -> Self {
        match err {
            chip_project::BundleError::Zip(_) => Self::CorruptZip,
            chip_project::BundleError::UnsafeEntryPath { .. } => Self::UnsafePath,
            chip_project::BundleError::ArchiveTooLarge => Self::ArchiveTooLarge,
            chip_project::BundleError::ExternalAssetBlocked { .. } => Self::ExternalAssetBlocked,
            chip_project::BundleError::MissingProjectToml => Self::MissingProjectToml,
            chip_project::BundleError::MissingModelBytes { .. } => Self::MissingModelBytes,
            chip_project::BundleError::ModelHashMismatch { .. } => Self::ModelHashMismatch,
            chip_project::BundleError::Io { source, .. }
                if source.kind() == std::io::ErrorKind::NotFound =>
            {
                Self::MissingModelBytes
            }
            chip_project::BundleError::Io { .. } | chip_project::BundleError::ProjectIo(_) => {
                Self::Other
            }
        }
    }
}

/// Outcome of attempting to pack or unpack an unsafe or corrupted `.chipz` archive.
#[derive(Debug)]
pub struct DriverUnsafeBundleError {
    pub is_unsafe_path: bool,
    pub kind: DriverBundleErrorKind,
    pub message: String,
}

/// Outcome of opening a built-in catalog sample through a [`BddDriver`].
#[derive(Debug)]
pub struct DriverLoadedSample {
    pub project: ProjectDocument,
    pub cad_doc: CadDocument,
    pub project_dir: Option<PathBuf>,
    pub model_bytes: Option<(String, Vec<u8>)>,
    pub extra_model_files: BTreeMap<String, Vec<u8>>,
}

/// Outcome of measuring an edge length, bore-to-face clearance, and snapped mesh hit pair.
#[derive(Debug, Clone)]
pub struct DriverExtendedMeasurements {
    pub edge_result: MeasurementResult,
    pub bore_to_face_result: MeasurementResult,
    pub mesh_hit_result: MeasurementResult,
}

/// Outcome of filtered 3D viewport ray-picking (`CadPicker::pick` + `pick_surface_normal`).
#[derive(Debug, Clone)]
pub struct DriverCadPickOutcome {
    pub target: Option<PickTarget>,
    pub hit_point_mm: Option<DVec3>,
    pub ray_t: Option<f64>,
    pub surface_normal: Option<(DVec3, DVec3)>,
}

/// Request for interactive 3D topology selection expansion (`chip-cad::topology`).
#[derive(Debug, Clone)]
pub enum DriverTopologyExpandRequest {
    OpenEdgeChain {
        start_edge: EdgeId,
        end_edge: EdgeId,
    },
    CoplanarFaces {
        seed_face: FaceId,
        normal_tol_rad: f64,
        height_tol_mm: f64,
    },
    MatchingDiameterHoles {
        seed_face: FaceId,
        axis_tol_rad: f64,
        radius_tol_mm: f64,
    },
    CoaxialBores {
        seed_face: FaceId,
    },
}

/// Outcome of interactive 3D topology selection expansion.
#[derive(Debug, Clone, Default)]
pub struct DriverTopologyExpandOutcome {
    pub open_chain: Option<Vec<OrientedEdgeUse>>,
    pub faces: Vec<FaceId>,
}

/// Outcome of measuring vertex-to-vertex, point-to-plane, and coaxial-bore-alignment pairs plus
/// formatted copyable readouts (`p45-m3`).
#[derive(Debug, Clone)]
pub struct DriverExtendedPairMeasureOutcome {
    pub vertex_to_vertex: MeasurementResult,
    pub point_to_plane: MeasurementResult,
    pub coaxial_bore_alignment: MeasurementResult,
    pub copy_text_v2v_mm: String,
    pub copy_text_p2p_mm: String,
    pub copy_text_coax_mm: String,
    pub copy_text_v2v_in: String,
}

/// Observation of asynchronous background `JobDispatcher` generation (`p45-m3`).
#[derive(Debug, Clone, Default)]
pub struct DriverBackgroundGenOutcome {
    pub queued_count: usize,
    pub progress_snapshots: Vec<GenerationProgressSnapshot>,
    pub event_logs: Vec<String>,
    pub elapsed_ms: u64,
    pub idle_at_end: bool,
}

/// Observation of cancelling an in-flight asynchronous `JobDispatcher` batch (`p45-m3`).
#[derive(Debug, Clone, Default)]
pub struct DriverBackgroundCancelOutcome {
    pub queued_count: usize,
    pub in_flight_before_cancel: usize,
    pub cancelled_count: usize,
    pub idle_after_cancel: bool,
    pub event_logs: Vec<String>,
}

/// Outcome of batch-exporting G-code across all setups in a project (`p45-m3`).
#[derive(Debug, Clone, Default)]
pub struct DriverBatchExportOutcome {
    pub setup_count: usize,
    pub succeeded_setups: usize,
    pub failed_setups: usize,
    pub written_files: Vec<PathBuf>,
}

/// Outcome of undoable keep-out promotion/detachment and fixture-plate hardware mutations (`p45-m3`).
#[derive(Debug, Clone, Default)]
pub struct DriverKeepoutPlateMutationOutcome {
    pub promoted_shared_id: String,
    pub created_shared_id: String,
    pub detached_ok: bool,
    pub pin_updated: bool,
    pub clamp_updated: bool,
    pub hardware_removed: bool,
}

/// Single scrubbed checkpoint sample along a simulation timeline.
#[derive(Debug, Clone)]
pub struct DriverTimelineScrubSample {
    pub label: String,
    pub time_sec: f64,
    pub remaining_volume_mm3: f64,
    pub global_seg_idx: usize,
    pub op_id: String,
    pub tip_pos_wcs: DVec3,
}

/// Aggregated timeline scrubbing outcome across initial, intermediate, end, and crash checkpoints.
#[derive(Debug, Clone)]
pub struct DriverTimelineScrubReport {
    pub total_time_sec: f64,
    pub initial_volume_mm3: f64,
    pub final_volume_mm3: f64,
    pub samples: Vec<DriverTimelineScrubSample>,
    pub crash_diagnostic: Option<SimDiagnostic>,
    pub crash_sample: Option<DriverTimelineScrubSample>,
}

/// Outcome of running the Flip-Jig Wizard through a [`BddDriver`].
#[derive(Debug)]
pub struct DriverFlipJigOutcome {
    pub plan: Option<FlipJigPlan>,
    pub pin_centers_setup1_wcs: Vec<DVec2>,
    pub flip_axis: chip_project::FlipAxis,
    pub flip_centerline_mm: f64,
    pub min_part_clearance_mm: f64,
    pub max_symmetry_error_mm: f64,
    pub pin_sketch_entity_count: usize,
    pub setup2_flip: chip_cam::Setup,
}

/// Outcome of running the Auto Soft-Jaw Wizard through a [`BddDriver`].
#[derive(Debug)]
pub struct DriverSoftJawOutcome {
    pub plan: Option<SoftJawPlan>,
    pub machining_setup: Option<chip_cam::Setup>,
    pub pocket_sketch: Option<chip_sketch::SketchLayer>,
    pub has_both_pockets: bool,
    pub fixed_jaw_stl: Option<Vec<u8>>,
    pub movable_jaw_stl: Option<Vec<u8>>,
    pub fixed_jaw_triangle_count: usize,
    pub movable_jaw_triangle_count: usize,
}

/// Request to add a modular fixture plate with dowel pins and bolt-down clamps via a [`BddDriver`].
#[derive(Debug, Clone)]
pub struct DriverFixturePlateRequest {
    pub preset: FixturePlatePreset,
    pub pins: Vec<FixturePlatePin>,
    pub clamps: Vec<FixturePlateClamp>,
    pub snap_to_nearest_valid: bool,
    /// Optional incompatible pin grid coord (on a threaded hole) used to verify slot rejection.
    pub invalid_pin_grid: Option<GridCoord>,
    /// Optional incompatible clamp grid coord (on a reamed dowel hole) used to verify slot rejection.
    pub invalid_clamp_grid: Option<GridCoord>,
}

/// Driver-neutral summary of a modular fixture plate and its grid-snapped hardware.
#[derive(Debug, Clone)]
pub struct DriverFixturePlateSummary {
    pub fixture_id: String,
    pub fixture_idx: usize,
    pub preset: FixturePlatePreset,
    pub grid_pitch_mm: f64,
    pub pin_ids: Vec<String>,
    pub pin_grids: Vec<GridCoord>,
    pub clamp_grids: Vec<GridCoord>,
    pub invalid_pin_rejected: bool,
    pub invalid_clamp_rejected: bool,
    pub slot_issues: Vec<FixturePlateSlotIssue>,
    pub validation_report: ProjectValidationReport,
}

/// Driver-neutral resolved probed dowel-pin datum summary.
#[derive(Debug, Clone)]
pub struct DriverProbedPinDatum {
    pub resolved_setup: ResolvedSetup,
    pub datum: ProbedPinDatumSummary,
    pub emit_probe_datum_macro: bool,
}

/// Driver-neutral outcome of running the Vise-to-Fixture-Plate Dowel Flip Wizard.
#[derive(Debug, Clone)]
pub struct DriverPlateFlipOutcome {
    pub preset: FixturePlatePreset,
    pub grid_pitch_mm: f64,
    pub pin_spacing_mm: f64,
    pub max_flip_alignment_error_mm: f64,
    pub pin_grid_coords: Vec<GridCoord>,
    pub setup2_pin_grid_coords: Vec<GridCoord>,
    pub clamp_grid_coords: Vec<GridCoord>,
    pub vise_prep_setup_idx: Option<usize>,
    pub setup1_idx: usize,
    pub setup2_idx: usize,
    pub probed_pin_wcs: bool,
    pub emit_probe_macro: bool,
}

/// Outcome of [`BddDriver::probe_mcp_security_rejections`].
#[derive(Debug, Clone)]
pub struct DriverMcpSecurityRejectionOutcome {
    pub unauthenticated_network_bind_refused: bool,
    pub missing_token_status: u16,
    pub wrong_token_status: u16,
    pub cross_origin_status: u16,
    pub project_untouched_after_rejections: bool,
}

/// Outcome of [`BddDriver::apply_authorized_mcp_edit_and_undo`].
#[derive(Debug, Clone)]
pub struct DriverMcpAuthorizedUndoOutcome {
    pub authorized_edit_applied: bool,
    pub undo_restored_prior_state: bool,
}

/// Combined outcome of MCP security enforcement and Undo verification.
#[derive(Debug, Clone)]
pub struct DriverMcpSecurityUndoOutcome {
    pub unauthenticated_network_bind_refused: bool,
    pub missing_token_status: u16,
    pub wrong_token_status: u16,
    pub cross_origin_status: u16,
    pub project_untouched_after_rejections: bool,
    pub authorized_edit_applied: bool,
    pub undo_restored_prior_state: bool,
}

/// Returns `true` when `project` has multiple `ModelRole::Part` models or any Setup with explicit
/// `part_placements`, requiring multi-part composition (`compose_setup_cad_document`).
#[must_use]
pub(crate) fn project_uses_multimodel_composition(project: &ProjectDocument) -> bool {
    project.models.iter().filter(|m| m.role.is_part()).count() > 1
        || project.setups.iter().any(|s| !s.part_placements.is_empty())
}

/// Parses every `ModelRole::Part` model in `project` whose `path` is present in `files` into a
/// `model_id -> CadDocument` map (applying each `ModelEntry`'s `unit_override` and `transform`).
pub(crate) fn load_part_cads_from_files(
    project: &ProjectDocument,
    files: &BTreeMap<String, Vec<u8>>,
) -> Result<BTreeMap<String, CadDocument>, StepError> {
    let mut out = BTreeMap::new();
    for entry in &project.models {
        if !entry.role.is_part() {
            continue;
        }
        let bytes = files
            .get(&entry.path)
            .or_else(|| {
                let fname = Path::new(&entry.path).file_name()?.to_str()?;
                files.get(fname)
            })
            .ok_or_else(|| {
                StepError::MissingState(format!(
                    "model file '{}' for part '{}' not found in BddWorld.model_files",
                    entry.path, entry.id
                ))
            })?;
        let mut doc = chip_cad::load_model_bytes_cad_doc(&entry.path, bytes, entry.unit_override)
            .map_err(|e| {
            StepError::Execution(format!("load part '{}' ('{}'): {e}", entry.id, entry.path))
        })?;
        if !entry.transform.is_identity() {
            doc = doc.transformed(&entry.transform);
        }
        out.insert(entry.id.clone(), doc);
    }
    Ok(out)
}

/// Outcome of validating/opening a project file on disk (legacy migration vs corrupted/future).
#[derive(Debug)]
pub enum DriverProjectOpenOutcome {
    Loaded(Box<ProjectDocument>),
    ParseError(String),
    UnsupportedVersion { found: Option<u32>, message: String },
    OtherError(String),
}

/// Domain-action driver interface separating Gherkin step logic from the UI surface under test.
pub trait BddDriver {
    /// Returns the concrete [`DriverKind`] of this driver.
    fn kind(&self) -> DriverKind;

    /// Verifies this driver supports interactive GUI steps (supported by `InProcess` and `Gui`).
    fn require_gui(&mut self, action: &str) -> Result<(), StepError>;

    /// Opens an isolated headless desktop GUI session (`egui::Context` + `ChipCutterApp`) for
    /// `@gui` scenarios, returning [`StepError::NotApplicableToDriver`] on non-GUI drivers.
    fn open_desktop_session(
        &mut self,
        _theme: Option<chip_gui::theme::AppTheme>,
    ) -> Result<(egui::Context, chip_gui::app::ChipCutterApp), StepError> {
        Err(unsupported(self.kind(), "open_desktop_session"))
    }

    /// Materializes a built-in catalog sample project onto disk at `dest` via a headless desktop
    /// session without leaking secondary `ChipCutterApp` construction into step modules.
    fn export_catalog_sample_project_file(
        &mut self,
        _sample_id: SampleId,
        _dest: &Path,
    ) -> Result<(), StepError> {
        Err(unsupported(
            self.kind(),
            "export_catalog_sample_project_file",
        ))
    }

    /// Verifies this driver supports direct in-process-only domain steps (supported by `InProcess`).
    fn require_in_process_only(&mut self, action: &str) -> Result<(), StepError>;

    /// Imports/inspects a valid STEP model into a project.
    fn import_step(&mut self, file_name: &str, step_bytes: &[u8])
    -> Result<CadDocument, StepError>;

    /// Attempts to import/inspect a STEP file on disk that may be empty or malformed.
    fn attempt_import_step_file(
        &mut self,
        path: &Path,
    ) -> Result<Result<CadDocument, CadError>, StepError>;

    /// Reloads a revised STEP model into `project`, returning the updated `CadDocument` and
    /// [`CadReloadReport`].
    fn reload_step(
        &mut self,
        project: &mut ProjectDocument,
        v1_file_name: &str,
        v1_step_bytes: &[u8],
        v2_file_name: &str,
        v2_step_bytes: &[u8],
        expect_needs_repick: bool,
    ) -> Result<DriverReloadOutcome, StepError>;

    /// Imports a triangle mesh (`.stl`/`.obj`/`.3mf`) with optional unit override.
    fn import_mesh(
        &mut self,
        file_name: &str,
        bytes: &[u8],
        unit_override: Option<MeshUnitKind>,
    ) -> Result<Result<CadDocument, CadError>, StepError>;

    /// Applies a non-destructive [`ModelTransform`] to a saved CAD model file on disk.
    fn transform_model(
        &mut self,
        model_path: &Path,
        xf: &ModelTransform,
    ) -> Result<Result<CadDocument, CadError>, StepError>;

    /// Imports a DXF drawing with unit override and gap-healing join tolerance.
    fn import_dxf(
        &mut self,
        dxf_bytes: &[u8],
        units: VectorImportUnits,
        join_tol_mm: f64,
    ) -> Result<Result<DxfImportReport, String>, StepError>;

    /// Imports an SVG artwork with the configured pixel DPI.
    fn import_svg(
        &mut self,
        svg_bytes: &[u8],
        dpi: f64,
    ) -> Result<Result<SvgImportReport, String>, StepError>;

    /// Adds parametric vise, toe clamp, spoilboard, and fixture-role model to `project` and validates.
    fn add_workholding_fixtures(
        &mut self,
        project: &mut ProjectDocument,
        cad_doc: &CadDocument,
        part_step_bytes: Option<(&str, &[u8])>,
        clamp_xy: DVec2,
        fixture_model_id: &str,
    ) -> Result<ProjectValidationReport, StepError>;

    /// Runs the Flip-Jig Wizard on `project.setups[0]`.
    fn run_flip_jig_wizard(
        &mut self,
        project: &ProjectDocument,
        cad_doc: &CadDocument,
        part_step_bytes: Option<(&str, &[u8])>,
        config: &FlipJigConfig,
    ) -> Result<DriverFlipJigOutcome, StepError>;

    /// Runs the Auto Soft-Jaw Wizard on `project.setups[0]`.
    fn run_soft_jaw_wizard(
        &mut self,
        project: &ProjectDocument,
        cad_doc: &CadDocument,
        part_step_bytes: Option<(&str, &[u8])>,
        config: &SoftJawConfig,
    ) -> Result<DriverSoftJawOutcome, StepError>;

    /// Validates a project (optionally against a project directory, CAD doc, or machine override).
    fn validate_project(
        &mut self,
        project: &ProjectDocument,
        project_dir: Option<&Path>,
        cad_doc: Option<&CadDocument>,
        model_bytes: Option<(&str, &[u8])>,
        machine_override: Option<&MachineDefinition>,
    ) -> Result<ProjectValidationReport, StepError>;

    /// Runs physics-backed Machinability Advisor analysis on `project` against `machine`.
    fn analyze_machinability(
        &mut self,
        project: &ProjectDocument,
        machine: &MachineDefinition,
        cad_doc: Option<&CadDocument>,
    ) -> Result<ProjectMachinabilityReport, StepError>;

    /// Opens/validates a saved `.chip.toml` file (legacy migration or invalid/future error check).
    fn open_project_file(&mut self, path: &Path) -> Result<DriverProjectOpenOutcome, StepError>;

    /// Runs single-setup stock simulation.
    fn simulate_setup(
        &mut self,
        req: DriverSimSetupRequest<'_>,
    ) -> Result<DriverSimResult, StepError>;

    /// Runs multi-setup volumetric stock simulation with carryover across all setups.
    fn simulate_all_setups(
        &mut self,
        project: &mut ProjectDocument,
        cad_doc: &CadDocument,
        cad_revision: u64,
        cache: &mut ToolpathCache,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<Vec<DriverSimResult>, StepError>;

    /// Posts G-code for a single setup using the requested post profile.
    fn post_project_setup(
        &mut self,
        req: DriverPostRequest<'_>,
    ) -> Result<Result<Vec<PostOutputFile>, String>, StepError>;

    /// Executes `chipcutter build <project_path> -o <output_dir>` directly against disk artifacts.
    fn run_cli_build_on_disk(
        &mut self,
        project_path: &Path,
        output_dir: &Path,
    ) -> Result<CliRunOutput, StepError>;

    /// Packs a saved project directory into a `.chipz` bundle and unpacks it into `extract_dir`.
    fn pack_and_unpack_bundle(
        &mut self,
        project: &ProjectDocument,
        src_dir: &Path,
        archive_path: &Path,
        extract_dir: &Path,
    ) -> Result<DriverBundleRoundtripOutcome, StepError>;

    /// Attempts to unpack an unsafe or corrupted `.chipz` archive into `extract_dir`.
    fn attempt_unpack_bundle(
        &mut self,
        archive_path: &Path,
        extract_dir: &Path,
    ) -> Result<Result<(), DriverUnsafeBundleError>, StepError>;

    /// Imports a Fusion 360 `.json` or `.tools` tool library.
    fn import_fusion_tools(
        &mut self,
        file_ext: &str,
        raw_bytes: &[u8],
        lib_name: &str,
    ) -> Result<Result<FusionImportReport, FusionImportError>, StepError>;

    /// Generates toolpaths in parallel for a project (or filtered setup/operation) and populates `cache`.
    fn generate_project(
        &mut self,
        req: DriverGenerateRequest<'_>,
    ) -> Result<DriverGenerateOutcome, StepError>;

    /// Suppresses an operation by ID within `project.setups[setup_idx]`.
    fn suppress_operation(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        op_id: &str,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<(), StepError>;

    /// Edits an operation's max axial stepdown (`mm`) and returns invalidated operation IDs (including Rest DAG dependents).
    fn edit_operation_stepdown(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        op_id: &str,
        stepdown_mm: f64,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<Vec<String>, StepError>;

    /// Measures a single cylindrical B-Rep bore face on `cad_doc`.
    fn measure_single_bore(
        &mut self,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        face_id: FaceId,
    ) -> Result<MeasurementResult, StepError>;

    /// Measures center-to-center pitch and minimum wall thickness between two cylindrical bore faces.
    fn measure_bore_pair(
        &mut self,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        face_a: FaceId,
        face_b: FaceId,
    ) -> Result<MeasurementResult, StepError>;

    /// Measures gap or dihedral angle between two planar B-Rep faces.
    fn measure_face_pair(
        &mut self,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        face_a: FaceId,
        face_b: FaceId,
    ) -> Result<MeasurementResult, StepError>;

    /// Analyzes minimum internal radii, blocked holes/slots, and flute/stickout reach for `tool` in `setup_idx`.
    fn analyze_tool_reach(
        &mut self,
        project: &ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        tool: &Tool,
    ) -> Result<ReachAnalysisResult, StepError>;

    /// Runs Machinability Advisor check + fix (`--all` when `apply_all` is true) and reloads `project`.
    fn apply_machinability_fixes(
        &mut self,
        project: &mut ProjectDocument,
        machine: &MachineDefinition,
        cad_doc: Option<&CadDocument>,
        model_bytes: Option<(&str, &[u8])>,
        apply_all: bool,
    ) -> Result<DriverAdvisorFixOutcome, StepError>;

    /// Evaluates coupled SFM/RPM/chipload/feed kinematics and radial chip thinning.
    fn calculate_feeds_and_speeds(
        &mut self,
        req: &DriverFeedsCalcRequest,
    ) -> Result<DriverFeedsCalcResult, StepError>;

    /// Matches the best cutting preset on `tool` for workpiece material `material_id` (with family fallback).
    fn match_material_preset(
        &mut self,
        tool: &Tool,
        material_id: &str,
    ) -> Result<Option<String>, StepError>;

    /// Executes an atomic post-profile store action (clone, edit, or delete) inside `config_dir`.
    fn run_post_profile_action(
        &mut self,
        config_dir: &Path,
        action: DriverPostProfileAction<'_>,
    ) -> Result<Result<(), PostError>, StepError>;

    /// Lists all available post-processor profiles (built-ins + custom profiles in `config_dir`).
    fn list_post_profiles(&mut self, config_dir: &Path) -> Result<Vec<PostProfile>, StepError>;

    /// Executes an atomic machine-profile store action (clone, edit, or delete) inside `config_dir`.
    fn run_machine_profile_action(
        &mut self,
        config_dir: &Path,
        action: DriverMachineProfileAction<'_>,
    ) -> Result<Result<(), String>, StepError>;

    /// Lists all available machine profiles (built-ins + custom profiles in `config_dir`).
    fn list_machine_profiles(
        &mut self,
        config_dir: &Path,
    ) -> Result<Vec<MachineDefinition>, StepError>;

    /// Resolves a Setup's WCS frame, stock AABB, model AABB, and rotary envelope.
    fn resolve_setup(
        &mut self,
        project: &ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<ResolvedSetup, StepError>;

    /// Authors a stock-linked parametric sketch with perimeter rectangle and bolt circle pattern.
    fn author_parametric_sketch(
        &mut self,
        project: &mut ProjectDocument,
        spec: &DriverParametricSketchSpec,
    ) -> Result<(), StepError>;

    /// Toggles `is_construction` on a sketch entity and rebuilds regions.
    fn set_sketch_entity_construction(
        &mut self,
        project: &mut ProjectDocument,
        sketch_id: &str,
        entity_id: &str,
        is_construction: bool,
    ) -> Result<(), StepError>;

    /// Extracts 2.5D CAM features from a sketch against `setup_idx` (validating spindle-axis alignment).
    fn extract_sketch_features(
        &mut self,
        project: &ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        sketch_id: &str,
        region_id: &str,
    ) -> Result<Result<(), CamError>, StepError>;

    /// Adds a typography entity (outline TrueType or single-line Hershey) to `sketch_id`, rebuilds regions,
    /// and returns evaluated stroke polylines.
    fn add_typography_sketch(
        &mut self,
        project: &mut ProjectDocument,
        sketch_id: &str,
        spec: &SketchTextSpec,
    ) -> Result<Vec<ArcPolyline2D>, StepError>;

    /// Links a shared keep-out region to the specified operation IDs in `setup_idx`.
    fn link_shared_keepout(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        keepout_id: &str,
        op_ids: &[String],
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<(), StepError>;

    /// Adds a modular fixture plate with grid-snapped dowel pins and low-profile bolt-down clamps
    /// to `project.setups[setup_idx]`, optionally verifying rejection of incompatible hole slots.
    fn add_fixture_plate_with_hardware(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        req: &DriverFixturePlateRequest,
    ) -> Result<DriverFixturePlateSummary, StepError>;

    /// Configures probed dowel-pin WCS (either anchoring WCS to `(fixture_id, pin_id, z_datum)` or
    /// preserving Part/Stock Center WCS with an active reference pin) and `emit_probe_datum_macro`,
    /// returning the resolved [`DriverProbedPinDatum`].
    fn set_probed_pin_wcs(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        anchor_to_pin: Option<(&str, &str, PinWcsZDatum)>,
        emit_probe_datum_macro: bool,
    ) -> Result<DriverProbedPinDatum, StepError>;

    /// Runs the Vise-to-Fixture-Plate Dowel Flip Wizard on `project.setups[setup_idx]` and applies
    /// the resulting multi-setup plan to `project`.
    fn run_fixture_plate_flip_wizard(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        config: &FixturePlateWorkflowConfig,
    ) -> Result<DriverPlateFlipOutcome, StepError>;

    /// Adds a built-in 4th-axis rotary module fixture to `project.setups[setup_idx]`.
    /// When `chuck_override` / `jaw_override` are `None`, preserves the preset defaults.
    #[allow(clippy::too_many_arguments)]
    fn add_rotary_module_fixture(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        preset: RotaryFixturePreset,
        chuck_override: Option<RotaryChuckKind>,
        jaw_override: Option<RotaryJawOrientation>,
        include_tailstock: bool,
    ) -> Result<usize, StepError>;

    /// Adds a catalog machinist vise preset (`Generic` or `InceptionLowProfile` with selectable
    /// reversible jaw mode) to `project.setups[setup_idx]`.
    fn add_vise_preset(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        preset: VisePreset,
        jaw_mode: InceptionJawMode,
    ) -> Result<usize, StepError>;

    /// Adds a parametric precision V-block fixture (`VBlockSpec`) to `project.setups[setup_idx]`.
    fn add_vblock_fixture(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        spec: &VBlockSpec,
    ) -> Result<usize, StepError>;

    /// Adds a matched pair of machinist parallels (`ParallelsSpec`) to `project.setups[setup_idx]`.
    fn add_parallels_fixture(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        spec: &ParallelsSpec,
    ) -> Result<usize, StepError>;

    /// Adds precision 1-2-3 setup blocks (`SetupBlock123Spec`) to `project.setups[setup_idx]`.
    fn add_block123_fixture(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        spec: &SetupBlock123Spec,
    ) -> Result<usize, StepError>;

    /// Resolves a built-in or user machine profile by canonical ID or alias (e.g., `"makera-z1"`).
    fn resolve_machine_profile(
        &mut self,
        id_or_alias: &str,
    ) -> Result<MachineDefinition, StepError>;

    /// Applies an independent per-setup `SetupModelTransform` to `project.setups[setup_idx]`.
    fn set_setup_model_pose(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        spec: &DriverModelPoseSpec,
    ) -> Result<(), StepError>;

    /// Reverts the last model-pose edit on `project.setups[setup_idx]` (via `UndoHistory` /
    /// GUI `undo_headless` / CLI `setup set-model-pose --reset`).
    fn revert_setup_model_pose(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<bool, StepError>;

    /// Applies a `StockTransform` (rotation + translation) to `project.setups[setup_idx]`.
    fn set_setup_stock_transform(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        transform: StockTransform,
    ) -> Result<(), StepError>;

    /// Saves `project` to a `.chip.toml` file on disk and reloads it through the driver surface.
    fn save_and_reload_project(
        &mut self,
        project: &ProjectDocument,
    ) -> Result<ProjectDocument, StepError>;

    /// Creates a project for `machine_id` and `material_id` and adds `op_kinds` so each newly
    /// added operation auto-matches the active workpiece material preset.
    fn create_project_and_add_ops_for_material(
        &mut self,
        machine_id: &str,
        material_id: &str,
        op_kinds: &[OperationKind],
    ) -> Result<ProjectDocument, StepError>;

    /// Sets `project`'s workpiece material to `material_id` and, when `apply_matching_presets`
    /// is `true`, updates unmatched operations to match while preserving manual overrides.
    fn apply_workpiece_material_presets(
        &mut self,
        project: &mut ProjectDocument,
        material_id: &str,
        apply_matching_presets: bool,
    ) -> Result<usize, StepError>;

    /// Undoes the last project edit recorded by this driver (`UndoHistory` / GUI `undo_headless`),
    /// or restores `fallback_snapshot` through `chipcutter project save` on stateless CLI runs.
    fn undo_last_project_edit(
        &mut self,
        project: &mut ProjectDocument,
        fallback_snapshot: &ProjectDocument,
    ) -> Result<bool, StepError>;

    /// Runs `advisor check` on `project` against `machine` independent of structural CAD/sketch validation.
    fn check_machinability_advisor(
        &mut self,
        project: &ProjectDocument,
        machine: &MachineDefinition,
    ) -> Result<ProjectMachinabilityReport, StepError>;

    /// Materializes a physics-derived cutting preset onto `project.setups[setup_idx].operations[op_idx]`'s
    /// cutter for the active workpiece material, assigns it to the operation, and returns the saved preset ID.
    fn materialize_derived_preset(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        op_idx: usize,
        machine_max_rpm: Option<f64>,
    ) -> Result<String, StepError>;

    /// Registers `custom_tool` in the isolated user Global Tool Library under `config_dir` and
    /// returns catalog views prioritized for each machine ID in `machine_ids`.
    fn register_and_list_global_tools(
        &mut self,
        config_dir: &Path,
        custom_tool: &Tool,
        machine_ids: &[&str],
    ) -> Result<Vec<DriverGlobalToolCatalogView>, StepError>;

    /// Optionally switches `project` to `switch_machine_id`, adds a new operation of `op_kind`
    /// with ID `op_id`, and assigns `tool_id` from the Global Tool Library under `config_dir`.
    #[allow(clippy::too_many_arguments)]
    fn assign_global_tool_to_new_op(
        &mut self,
        project: &mut ProjectDocument,
        config_dir: &Path,
        custom_tool: &Tool,
        switch_machine_id: Option<&str>,
        op_kind: OperationKind,
        op_id: &str,
        tool_id: &str,
    ) -> Result<Option<String>, StepError>;

    /// Executes an ordered sequence of `(tool_name, arguments)` MCP calls over this driver's native
    /// MCP transport (`InProcess`: direct `McpServer`, `Cli`: standalone HTTP server + optional
    /// `chipcutter validate`, `Gui`: embedded `ChipCutterApp` HTTP MCP server).
    fn run_mcp_tool_sequence(
        &mut self,
        config_dir: &Path,
        calls: &[(&str, serde_json::Value)],
        validate_project_path: Option<&Path>,
    ) -> Result<Vec<serde_json::Value>, StepError>;

    /// Probes MCP HTTP transport security rejections (unauthenticated `0.0.0.0` bind refusal,
    /// missing/wrong bearer token `401`, cross-origin `403`, and untouched project state).
    fn probe_mcp_security_rejections(
        &mut self,
        bearer_token: &str,
        authorized_op_name: &str,
    ) -> Result<DriverMcpSecurityRejectionOutcome, StepError>;

    /// Applies an authorized MCP edit with a valid bearer token and exercises Undo/rollback over
    /// this driver's native MCP surface.
    fn apply_authorized_mcp_edit_and_undo(
        &mut self,
        bearer_token: &str,
        authorized_op_name: &str,
    ) -> Result<DriverMcpAuthorizedUndoOutcome, StepError>;

    /// Updates a specific part model or STEP solid body's inclusion and/or rigid SE(3) placement on
    /// `project.setups[setup_idx]` (`InProcess`: `seed_setup_part_placements` + `apply_setup_part_placement`,
    /// `Cli`: `chipcutter setup set-part-pose`, `Gui`: `set_setup_part_pose_headless`).
    fn set_setup_part_pose(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        part_key: &PartKey,
        included: Option<bool>,
        transform: Option<SetupModelTransform>,
        model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<(), StepError>;

    /// Reloads a specific part model (`model_id`) in a multi-model project with revised CAD bytes,
    /// rebinding only operations targeting `model_id` without disturbing untouched sibling models
    /// (`InProcess`: `rebind_project_to_reloaded_cad`, `Cli`: `chipcutter reload-step --model`,
    /// `Gui`: `reload_part_model_headless`).
    fn reload_project_model(
        &mut self,
        project: &mut ProjectDocument,
        model_id: &str,
        v2_file_name: &str,
        v2_bytes: &[u8],
        model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<DriverReloadOutcome, StepError>;

    /// Attempts to pack `project_path` into `archive_path`, enforcing `allow_external_assets`.
    fn attempt_pack_bundle(
        &mut self,
        project_path: &Path,
        archive_path: &Path,
        allow_external_assets: bool,
    ) -> Result<Result<(), DriverUnsafeBundleError>, StepError>;

    /// Appends a sketch entity (`Slot`, `RegularPolygon`, `Polyline`, `PointPattern`, etc.) to
    /// `sketch_id` and rebuilds planar regions.
    fn author_sketch_entity(
        &mut self,
        project: &mut ProjectDocument,
        sketch_id: &str,
        entry: &SketchEntityEntry,
    ) -> Result<(), StepError>;

    /// Translates `entity_id` inside `sketch_id` by `(dx_mm, dy_mm)` and rebuilds planar regions.
    fn move_sketch_entity(
        &mut self,
        project: &mut ProjectDocument,
        sketch_id: &str,
        entity_id: &str,
        dx_mm: f64,
        dy_mm: f64,
    ) -> Result<(), StepError>;

    /// Removes `entity_id` from `sketch_id` and rebuilds planar regions.
    fn remove_sketch_entity(
        &mut self,
        project: &mut ProjectDocument,
        sketch_id: &str,
        entity_id: &str,
    ) -> Result<(), StepError>;

    /// Attempts to add a typography entity (supporting custom `.ttf` files and returning structured
    /// domain errors on corrupt font files).
    fn attempt_add_typography_sketch(
        &mut self,
        project: &mut ProjectDocument,
        sketch_id: &str,
        spec: &SketchTextSpec,
    ) -> Result<Result<Vec<ArcPolyline2D>, String>, StepError>;

    /// Materializes and opens a built-in catalog sample or tutorial through this driver surface.
    fn load_builtin_sample(&mut self, sample_id: SampleId)
    -> Result<DriverLoadedSample, StepError>;

    /// Measures a B-Rep edge length, cylindrical bore-to-planar-face clearance, and a snapped
    /// mesh-hit point pair on `cad_doc`.
    #[allow(clippy::too_many_arguments)]
    fn measure_entity_targets(
        &mut self,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        edge_id: EdgeId,
        bore_face_id: FaceId,
        plane_face_id: FaceId,
        mesh_p1: DVec3,
        mesh_p2: DVec3,
    ) -> Result<DriverExtendedMeasurements, StepError>;

    /// Runs simulation and scrubs checkpoints at `scrub_fractions` (and, when
    /// `scrub_crash_timestamp` is true, at the first critical diagnostic timestamp of `req`)
    /// to verify monotonic volume reduction and exact cursor sync.
    fn scrub_simulation_timeline(
        &mut self,
        req: DriverSimSetupRequest<'_>,
        scrub_fractions: &[(&str, f64)],
        scrub_crash_timestamp: bool,
    ) -> Result<DriverTimelineScrubReport, StepError>;

    /// Executes standalone G-code backplot verification through this driver's native surface
    /// (`InProcess`: `run_gcode_backplot`, `Cli`: `chipcutter verify-gcode --json`,
    /// `Gui`: `ChipCutterApp::open_gcode_backplot_file`, `Mcp`: `verify_gcode` tool).
    fn run_standalone_backplot(
        &mut self,
        req: &DriverBackplotRequest<'_>,
    ) -> Result<BackplotRunObservation, StepError>;

    /// Attempts to open or verify an invalid/oversized G-code file on disk through this driver,
    /// returning `Some(error_message)` when rejected or `None` if accepted.
    fn attempt_open_invalid_gcode_file(&mut self, path: &Path)
    -> Result<Option<String>, StepError>;

    /// Probes default standalone read-only MCP write-gating through this driver, returning whether
    /// read-only catalog inspection succeeded, mutating writes were blocked, and `--allow-write`
    /// guidance was surfaced.
    fn probe_standalone_mcp_readonly_mode(
        &mut self,
        config_dir: &Path,
    ) -> Result<DriverMcpReadonlyProbeOutcome, StepError>;

    /// Snaps a 2D sketch cursor coordinate against `sketch` (`InProcess` and `Gui`; returns
    /// `NotApplicableToDriver` on `Cli` and `Mcp`).
    fn snap_sketch_point_2d(
        &mut self,
        sketch: &SketchLayer,
        query_xy: DVec2,
        stock_xy_bounds: Option<chip_math::Aabb2>,
        projected_cad_points: &[DVec2],
        snap_radius_mm: f64,
        grid_step_mm: Option<f64>,
    ) -> Result<SketchSnapResult, StepError>;

    /// Picks a 2D sketch entity or closed region at `query_xy` (`InProcess` and `Gui`; returns
    /// `NotApplicableToDriver` on `Cli` and `Mcp`).
    fn pick_sketch_entity_2d(
        &mut self,
        sketch: &SketchLayer,
        query_xy: DVec2,
        edge_tol_mm: f64,
        prefer_regions: bool,
    ) -> Result<Option<SketchPickHit>, StepError>;

    /// Performs filtered 3D viewport ray-picking (`CadPicker::pick` + `pick_surface_normal`).
    /// Applicable to `InProcess` and `Gui`; returns `NotApplicableToDriver` on `Cli` and `Mcp`.
    fn pick_cad_entity(
        &mut self,
        _cad_doc: &CadDocument,
        _ray: Ray3,
        _mm_per_pixel: f64,
        _filter: PickFilter,
    ) -> Result<DriverCadPickOutcome, StepError> {
        Err(not_applicable(
            self.kind(),
            "interactive 3D viewport picking",
        ))
    }

    /// Expands a 3D CAD selection along connected edges, coplanar faces, matching-diameter holes,
    /// or coaxial bores. Applicable to `InProcess` and `Gui`; `NotApplicableToDriver` on `Cli`/`Mcp`.
    fn expand_cad_topology(
        &mut self,
        _cad_doc: &CadDocument,
        _req: &DriverTopologyExpandRequest,
    ) -> Result<DriverTopologyExpandOutcome, StepError> {
        Err(not_applicable(
            self.kind(),
            "interactive 3D topology selection expansion",
        ))
    }

    /// Measures vertex-to-vertex, point-to-plane, and coaxial-bore-alignment pairs plus formatted
    /// copyable readouts across all 4 drivers (`p45-m3`).
    #[allow(clippy::too_many_arguments)]
    fn measure_extended_pair_targets(
        &mut self,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        v1_edge: EdgeId,
        v1_hint: DVec3,
        v2_edge: EdgeId,
        v2_hint: DVec3,
        plane_face: FaceId,
        coax_bore_1: FaceId,
        coax_bore_2: FaceId,
    ) -> Result<DriverExtendedPairMeasureOutcome, StepError>;

    /// Runs asynchronous background `JobDispatcher` generation for `setup_idx` and observes staged
    /// progress until completion (`InProcess` and `Gui`; `NotApplicableToDriver` on `Cli`/`Mcp`).
    fn run_background_generation(
        &mut self,
        _project: &mut ProjectDocument,
        _cad_doc: &CadDocument,
        _cad_revision: u64,
        _cache: &mut ToolpathCache,
        _setup_filter: Option<usize>,
    ) -> Result<DriverBackgroundGenOutcome, StepError> {
        Err(not_applicable(
            self.kind(),
            "asynchronous background JobDispatcher progress polling",
        ))
    }

    /// Starts asynchronous background `JobDispatcher` generation for `setup_idx` and cancels it
    /// mid-flight (`InProcess` and `Gui`; `NotApplicableToDriver` on `Cli`/`Mcp`).
    fn start_and_cancel_background_generation(
        &mut self,
        _project: &mut ProjectDocument,
        _cad_doc: &CadDocument,
        _cad_revision: u64,
        _cache: &mut ToolpathCache,
        _setup_idx: usize,
    ) -> Result<DriverBackgroundCancelOutcome, StepError> {
        Err(not_applicable(
            self.kind(),
            "asynchronous background JobDispatcher cancellation",
        ))
    }

    /// Reorders sketches and operations in `project` and verifies deterministic persistence across
    /// all 4 drivers (`p45-m3`).
    fn reorder_project_sketches_and_ops(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        sketch_from: usize,
        sketch_to: usize,
        op_from: usize,
        op_to: usize,
    ) -> Result<(), StepError>;

    /// Batch-exports G-code files for every setup in `project` into `output_dir` across all 4
    /// drivers (`p45-m3`).
    fn export_all_setups_gcode(
        &mut self,
        project: &mut ProjectDocument,
        cad_doc: &CadDocument,
        cad_revision: u64,
        cache: &mut ToolpathCache,
        model_bytes: Option<(&str, &[u8])>,
        output_dir: &Path,
    ) -> Result<DriverBatchExportOutcome, StepError>;

    /// Exercises undoable shared keep-out promotion/creation/detachment and modular fixture-plate
    /// pin/clamp update & removal (`InProcess` and `Gui`; `NotApplicableToDriver` on `Cli`/`Mcp`).
    #[allow(clippy::too_many_arguments)]
    fn mutate_keepout_and_plate_hardware(
        &mut self,
        _project: &mut ProjectDocument,
        _setup_idx: usize,
        _op_idx: usize,
        _fixture_idx: usize,
        _updated_pin: chip_cam::FixturePlatePin,
        _updated_clamp: chip_cam::FixturePlateClamp,
        _remove_hardware_id: &str,
    ) -> Result<DriverKeepoutPlateMutationOutcome, StepError> {
        Err(not_applicable(
            self.kind(),
            "interactive keep-out promotion/detachment and fixture-plate hardware mutations",
        ))
    }

    /// Generates all dirty setups in `project` through this driver's native `generate_project`
    /// implementation, updating `cache` and operation statuses cleanly.
    #[allow(clippy::too_many_arguments)]
    fn generate_project_all_setups(
        &mut self,
        project: &mut ProjectDocument,
        cad_doc: &CadDocument,
        cache: &mut ToolpathCache,
        cad_revision: u64,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: Option<&BTreeMap<String, Vec<u8>>>,
    ) -> Result<DriverGenerateOutcome, StepError> {
        self.generate_project(DriverGenerateRequest {
            project,
            cad_doc,
            cad_revision,
            cache,
            model_bytes,
            extra_model_files,
            setup_filter: None,
            op_filter: None,
        })
    }

    // ── CLI-Surface-Scoped Operations (default: NotApplicableToDriver; implemented on CliDriver) ──

    /// Executes CLI project & setup CRUD commands (`project swap-machine/add-model/remove-model`,
    /// `setup add/duplicate/reorder/set-rotary/set-post/set-target-bodies/set-stock/set-wcs/remove`).
    fn cli_run_project_and_setup_crud(
        &mut self,
        _project: &ProjectDocument,
        _model_bytes: Option<(&str, &[u8])>,
        _extra_model_files: &BTreeMap<String, Vec<u8>>,
        _secondary_step_bytes: &[u8],
    ) -> Result<(ProjectSetupCrudCapture, ProjectDocument), StepError> {
        Err(not_applicable(
            self.kind(),
            "CLI-only project and setup CRUD commands",
        ))
    }

    /// Executes CLI operation & keep-out CRUD commands (`op list/inspect/select/suppress/duplicate/
    /// edit/reorder/remove`, `keepout add/list/edit/link/unlink/apply-to-setup/remove`).
    fn cli_run_op_and_keepout_crud(
        &mut self,
        _project: &ProjectDocument,
        _model_bytes: Option<(&str, &[u8])>,
        _extra_model_files: &BTreeMap<String, Vec<u8>>,
        _face_id: u32,
    ) -> Result<(OpKeepoutCrudCapture, ProjectDocument), StepError> {
        Err(not_applicable(
            self.kind(),
            "CLI-only operation and keep-out CRUD commands",
        ))
    }

    /// Executes CLI tool library & cutting preset CRUD commands (`tools materials/list/inspect/
    /// edit/duplicate/preset/remove/sync-from-machine/prune-unused/remove --force`).
    fn cli_run_tools_full_crud(
        &mut self,
        _project: &ProjectDocument,
        _model_bytes: Option<(&str, &[u8])>,
        _extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<(ToolsFullCrudCapture, ProjectDocument), StepError> {
        Err(not_applicable(
            self.kind(),
            "CLI-only tool library and preset CRUD commands",
        ))
    }

    /// Executes CLI custom fixture model attach/remove, post-processor catalog listing/inspect,
    /// and sample STEP generation.
    fn cli_run_workholding_and_samples(
        &mut self,
        _project: &ProjectDocument,
        _model_bytes: Option<(&str, &[u8])>,
        _extra_model_files: &BTreeMap<String, Vec<u8>>,
        _fixture_step_bytes: &[u8],
    ) -> Result<(WorkholdingSamplesCapture, ProjectDocument), StepError> {
        Err(not_applicable(
            self.kind(),
            "CLI-only workholding model, post listing, and sample STEP generation",
        ))
    }

    /// Executes standalone CLI `verify-gcode` across explicitly declared G-code inputs and flags.
    fn cli_run_verify_gcode_flags(
        &mut self,
        _req: &CliVerifyGcodeFlagsRequest,
    ) -> Result<VerifyGcodeFlagsCapture, StepError> {
        Err(not_applicable(
            self.kind(),
            "CLI-only verify-gcode flag verification",
        ))
    }

    /// Executes CLI `validate --generate`, `simulate --benchmark --export-stock-stl`, and
    /// `measure --entities --bores`.
    #[allow(clippy::too_many_arguments)]
    fn cli_run_validate_sim_measure_flags(
        &mut self,
        _project: &ProjectDocument,
        _model_bytes: Option<(&str, &[u8])>,
        _extra_model_files: &BTreeMap<String, Vec<u8>>,
        _expected_d1: f64,
        _expected_d2: f64,
        _expected_spacing: f64,
    ) -> Result<(ValidateSimMeasureCapture, ProjectValidationReport), StepError> {
        Err(not_applicable(
            self.kind(),
            "CLI-only validate/simulate benchmark/measure commands",
        ))
    }

    /// Runs one human-readable (non-`--json`) CLI inspection command (`inspect`, `setup-inspect`,
    /// `op-inspect`, `measure`, or `validate`).
    fn cli_run_human_inspect_cmd(
        &mut self,
        _cmd: crate::steps::params::CliHumanInspectCmd,
        _project: &ProjectDocument,
        _model_bytes: Option<(&str, &[u8])>,
        _extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliHumanOutputRecord, StepError> {
        Err(not_applicable(
            self.kind(),
            "CLI-only human-readable inspection terminal output",
        ))
    }

    /// Runs one human-readable (non-`--json`) CLI shop-catalog command (`tools-list`,
    /// `machines-list`, `posts-list`, `materials-list`, or `samples-list`).
    fn cli_run_human_catalog_cmd(
        &mut self,
        _cmd: crate::steps::params::CliHumanCatalogCmd,
        _project: &ProjectDocument,
        _model_bytes: Option<(&str, &[u8])>,
        _extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliHumanOutputRecord, StepError> {
        Err(not_applicable(
            self.kind(),
            "CLI-only human-readable catalog terminal output",
        ))
    }

    /// Runs one human-readable (non-`--json`) CLI execution command (`generate`, `sim`,
    /// `advisor`, `verify-gcode`, or `post`).
    fn cli_run_human_pipeline_cmd(
        &mut self,
        _cmd: crate::steps::params::CliHumanPipelineCmd,
        _project: &ProjectDocument,
        _model_bytes: Option<(&str, &[u8])>,
        _extra_model_files: &BTreeMap<String, Vec<u8>>,
        _gcode_text: Option<&str>,
    ) -> Result<CliHumanOutputRecord, StepError> {
        Err(not_applicable(
            self.kind(),
            "CLI-only human-readable execution terminal output",
        ))
    }

    /// Runs one negative CLI error-exit case and returns its non-zero status and stdout/stderr.
    fn cli_run_error_case(
        &mut self,
        _case: crate::steps::params::CliErrorCase,
        _project: &ProjectDocument,
        _model_bytes: Option<(&str, &[u8])>,
        _extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliErrorExitRecord, StepError> {
        Err(not_applicable(
            self.kind(),
            "CLI-only negative error exit verification",
        ))
    }

    /// Runs `workholding add-model` + `workholding list` in human-readable mode and updates `project`.
    fn cli_add_custom_fixture_model(
        &mut self,
        _project: &mut ProjectDocument,
        _model_bytes: Option<(&str, &[u8])>,
        _extra_model_files: &BTreeMap<String, Vec<u8>>,
        _fixture_path: &Path,
    ) -> Result<CliCustomFixtureLifecycleCapture, StepError> {
        Err(not_applicable(
            self.kind(),
            "CLI-only workholding add-model command",
        ))
    }

    /// Runs `workholding remove` in human-readable mode and updates `project` + `capture`.
    fn cli_remove_workholding_fixture(
        &mut self,
        _project: &mut ProjectDocument,
        _model_bytes: Option<(&str, &[u8])>,
        _extra_model_files: &BTreeMap<String, Vec<u8>>,
        _capture: &mut CliCustomFixtureLifecycleCapture,
    ) -> Result<(), StepError> {
        Err(not_applicable(
            self.kind(),
            "CLI-only workholding remove command",
        ))
    }

    // ── MCP-Surface-Scoped Operations (default: NotApplicableToDriver; implemented on McpDriver) ──

    /// Exercises project lifecycle, CAD inspect, measurement, reach, and sample catalog MCP tools.
    fn mcp_run_project_cad_reach_tools(
        &mut self,
        _project: &ProjectDocument,
        _model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpDomainToolsCapture, StepError> {
        Err(not_applicable(
            self.kind(),
            "MCP-only project/CAD/reach/sample tool surface",
        ))
    }

    /// Exercises setup, sketch, workholding, and keep-out MCP tools.
    fn mcp_run_setups_workholding_keepouts_tools(
        &mut self,
        _project: &ProjectDocument,
        _model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpDomainToolsCapture, StepError> {
        Err(not_applicable(
            self.kind(),
            "MCP-only setup/sketch/workholding/keep-out tool surface",
        ))
    }

    /// Exercises catalog, tool library, operation, advisor, backplot, bundle, and validate MCP tools.
    fn mcp_run_tools_ops_advisor_backplot_tools(
        &mut self,
        _project: &ProjectDocument,
        _model_bytes: Option<(&str, &[u8])>,
    ) -> Result<
        (
            McpDomainToolsCapture,
            ProjectDocument,
            ProjectValidationReport,
        ),
        StepError,
    > {
        Err(not_applicable(
            self.kind(),
            "MCP-only catalog/tool/operation/advisor/backplot/bundle/validate tool surface",
        ))
    }

    /// Reads MCP static or parameterized setup/operation resources via `resources/list` + `resources/read`.
    fn mcp_read_resources(
        &mut self,
        _kind: crate::steps::params::McpResourceKind,
        _project: &ProjectDocument,
        _model_bytes: Option<(&str, &[u8])>,
        _acc: &mut McpResourcesCapture,
    ) -> Result<(), StepError> {
        Err(not_applicable(
            self.kind(),
            "MCP-only resource catalog surface",
        ))
    }

    /// Lists and resolves all 4 guided machining MCP prompts via `prompts/list` + `prompts/get`.
    fn mcp_get_guided_prompts(
        &mut self,
        _project: &ProjectDocument,
        _model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpPromptsCapture, StepError> {
        Err(not_applicable(
            self.kind(),
            "MCP-only guided prompt surface",
        ))
    }

    /// Probes read-only write-gate refusal and workspace path-confinement rejections.
    fn mcp_probe_readonly_security_and_escapes(
        &mut self,
        _project: &ProjectDocument,
        _model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpReadOnlySecurityCapture, StepError> {
        Err(not_applicable(
            self.kind(),
            "MCP-only read-only security and workspace confinement surface",
        ))
    }

    /// Sends read-only inspection queries over `serve_stdio_with_io` newline-delimited JSON-RPC.
    fn mcp_run_readonly_stdio_queries(
        &mut self,
        _project: &ProjectDocument,
        _model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpStdioTransportCapture, StepError> {
        Err(not_applicable(
            self.kind(),
            "MCP-only stdio JSON-RPC transport surface",
        ))
    }

    /// Starts a live loopback HTTP MCP server (`start_http_server_with_hooks`) backed by `project`.
    fn mcp_http_start_server(
        &mut self,
        _project: &ProjectDocument,
        _model_bytes: Option<(&str, &[u8])>,
        _idle_ttl_ms: u64,
    ) -> Result<(), StepError> {
        Err(not_applicable(
            self.kind(),
            "MCP-only loopback HTTP server session lifecycle",
        ))
    }

    /// Connects multiple HTTP MCP clients with distinct identities (including `User-Agent` hint)
    /// and captures the active `McpSessionsSnapshot`.
    fn mcp_http_connect_clients(
        &mut self,
        _identities: &[(&str, Option<&str>, Option<&str>)],
    ) -> Result<McpHttpMultiSessionCapture, StepError> {
        Err(not_applicable(
            self.kind(),
            "MCP-only HTTP multi-session tracking",
        ))
    }

    /// Explicitly terminates `session_id` via `DELETE /mcp` and updates `capture`.
    fn mcp_http_disconnect_session(
        &mut self,
        _session_id: &str,
        _capture: &mut McpHttpMultiSessionCapture,
    ) -> Result<(), StepError> {
        Err(not_applicable(
            self.kind(),
            "MCP-only HTTP DELETE session teardown",
        ))
    }

    /// Waits past `session_idle_ttl`, observes idle expiry, and sends a follow-up request with
    /// the expired `Mcp-Session-Id` to verify clean revival.
    fn mcp_http_expire_and_followup(
        &mut self,
        _session_id: &str,
        _original_client_name: &str,
        _original_client_version: Option<&str>,
        _wait_ms: u64,
    ) -> Result<McpHttpIdleExpiryCapture, StepError> {
        Err(not_applicable(
            self.kind(),
            "MCP-only HTTP idle session expiry",
        ))
    }

    /// Sends a `Transfer-Encoding: chunked` JSON-RPC request over loopback HTTP.
    fn mcp_http_send_chunked_message(
        &mut self,
        _expected_project_name: &str,
        _capture: &mut McpHttpChunkedPingCapture,
    ) -> Result<(), StepError> {
        Err(not_applicable(
            self.kind(),
            "MCP-only HTTP chunked transfer framing",
        ))
    }

    /// Sends `GET /health`, stateless JSON-RPC `ping`, `initialize`, and `notifications/initialized`.
    fn mcp_http_send_health_ping_and_initialized(
        &mut self,
        _capture: &mut McpHttpChunkedPingCapture,
    ) -> Result<(), StepError> {
        Err(not_applicable(
            self.kind(),
            "MCP-only HTTP health ping and initialized notification",
        ))
    }

    /// Sends one negative HTTP/protocol rejection probe (`McpHttpRejectCase`) over loopback TCP.
    fn mcp_http_send_reject_probe(
        &mut self,
        _case: crate::steps::params::McpHttpRejectCase,
    ) -> Result<McpHttpRejectRecord, StepError> {
        Err(not_applicable(
            self.kind(),
            "MCP-only HTTP security/protocol rejection probes",
        ))
    }

    /// Verifies the active loopback HTTP server's `chipcutter://project/manifest` is unchanged.
    fn mcp_http_manifest_unchanged(&mut self) -> Result<bool, StepError> {
        Err(not_applicable(
            self.kind(),
            "MCP-only HTTP manifest integrity check",
        ))
    }

    /// Triggers one structured MCP executor/resource/prompt negative error class in read-only mode.
    fn mcp_trigger_executor_error(
        &mut self,
        _case: crate::steps::params::McpExecutorErrorCase,
    ) -> Result<McpExecutorErrorRecord, StepError> {
        Err(not_applicable(
            self.kind(),
            "MCP-only structured executor/resource/prompt negative errors",
        ))
    }

    // ── Live Desktop GUI–MCP Bridge & Offscreen Viewport Capture (`p45-m6`) ──────────────────────

    /// Seeds the open desktop workspace with an imported 3D model, a setup, and a cutting operation
    /// via `ChipCutterApp`'s headless sample-loading API.
    fn gui_mcp_seed_model_setup_and_op(
        &mut self,
        _app: &mut chip_gui::app::ChipCutterApp,
        _ctx: &egui::Context,
    ) -> Result<(), StepError> {
        Err(not_applicable(
            self.kind(),
            "GUI-only desktop workspace seeding for live MCP bridge",
        ))
    }

    /// Queries live desktop workspace state, resources, project details, camera/visibility/focus
    /// tools, and viewport capture over loopback HTTP MCP while pumping UI frames and auditing
    /// 10-frame layout stability and ASCII glyph hygiene.
    fn gui_mcp_query_live_state_and_project(
        &mut self,
        _app: &mut chip_gui::app::ChipCutterApp,
        _ctx: &egui::Context,
        _session_id: &str,
        _auth_token: Option<&str>,
    ) -> Result<GuiMcpInspectionCapture, StepError> {
        Err(not_applicable(
            self.kind(),
            "GUI-only live desktop MCP bridge state & project query",
        ))
    }

    /// Adds a setup operation, fixture, and keep-out region on the live desktop workspace over
    /// loopback HTTP MCP (`op_add`, `workholding_add`, `keepout_manage`).
    fn gui_mcp_add_op_fixture_keepout(
        &mut self,
        _app: &mut chip_gui::app::ChipCutterApp,
        _ctx: &egui::Context,
        _session_id: &str,
        _auth_token: Option<&str>,
    ) -> Result<GuiMcpAuthorUndoCapture, StepError> {
        Err(not_applicable(
            self.kind(),
            "GUI-only live desktop MCP bridge authoring",
        ))
    }

    /// Invokes live desktop workspace `gui_undo_redo` (`undo` then `redo`) over loopback HTTP MCP
    /// and records restored item counts in `cap`.
    fn gui_mcp_invoke_undo_and_redo(
        &mut self,
        _app: &mut chip_gui::app::ChipCutterApp,
        _ctx: &egui::Context,
        _session_id: &str,
        _auth_token: Option<&str>,
        _cap: &mut GuiMcpAuthorUndoCapture,
    ) -> Result<(), StepError> {
        Err(not_applicable(
            self.kind(),
            "GUI-only live desktop MCP bridge undo/redo",
        ))
    }

    /// Dispatches live async `generate` and `simulate` over loopback HTTP MCP while pumping
    /// headless frames through `poll_pending_mcp_jobs` until both complete.
    fn gui_mcp_run_live_generate_and_simulate(
        &mut self,
        _app: &mut chip_gui::app::ChipCutterApp,
        _ctx: &egui::Context,
        _session_id: &str,
        _auth_token: Option<&str>,
    ) -> Result<GuiMcpAsyncPipelineCapture, StepError> {
        Err(not_applicable(
            self.kind(),
            "GUI-only live desktop MCP async generate & simulate",
        ))
    }

    /// Probes read-only inspection and modifying edit refusal against a desktop MCP server in
    /// `local-read-only` mode, also auditing bottom status bar layout stability.
    fn gui_mcp_probe_read_only_guard(
        &mut self,
        _app: &mut chip_gui::app::ChipCutterApp,
        _ctx: &egui::Context,
        _session_id: &str,
        _auth_token: Option<&str>,
    ) -> Result<GuiMcpReadOnlyGuardCapture, StepError> {
        Err(not_applicable(
            self.kind(),
            "GUI-only live desktop MCP read-only guard",
        ))
    }

    /// Prepares the open desktop workspace scene for one [`ViewportCaptureScene`] variant.
    fn gui_viewport_prepare_scene(
        &mut self,
        _app: &mut chip_gui::app::ChipCutterApp,
        _ctx: &egui::Context,
        _scene: crate::steps::params::ViewportCaptureScene,
    ) -> Result<(), StepError> {
        Err(not_applicable(
            self.kind(),
            "GUI-only 3D viewport scene preparation",
        ))
    }

    /// Captures real offscreen `wgpu` PNG snapshot(s) for `scene`, decodes the PNG output, and
    /// computes foreground coverage, color diversity, and pixel delta against a baseline render.
    fn gui_viewport_capture_scene(
        &mut self,
        _app: &mut chip_gui::app::ChipCutterApp,
        _ctx: &egui::Context,
        _scene: crate::steps::params::ViewportCaptureScene,
    ) -> Result<GuiViewportCaptureAudit, StepError> {
        Err(not_applicable(
            self.kind(),
            "GUI-only offscreen wgpu 3D viewport capture",
        ))
    }
    fn drive_gui_r3(
        &mut self,
        _app: &mut chip_gui::app::ChipCutterApp,
        _ctx: &egui::Context,
        _req: GuiR3Request,
    ) -> Result<GuiR3Outcome, StepError> {
        Err(not_applicable(self.kind(), "GUI-only desktop r3"))
    }
    fn gui_r4_execute(
        &mut self,
        _app: &mut chip_gui::app::ChipCutterApp,
        _ctx: &egui::Context,
        _req: GuiR4Request,
    ) -> Result<GuiR4Outcome, StepError> {
        Err(not_applicable(self.kind(), "GUI-only desktop r4"))
    }
    fn mcp_execute_edge_workflow(
        &mut self,
        _req: McpEdgeWorkflowRequest<'_>,
    ) -> Result<McpEdgeWorkflowOutcome, StepError> {
        Err(not_applicable(self.kind(), "MCP-only executor workflow"))
    }
    fn cli_run_r2_action(
        &mut self,
        _action: remediation_r2_types::CliR2Action,
        _project: &mut ProjectDocument,
        _model_bytes: Option<(&str, &[u8])>,
        _extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<remediation_r2_types::CliR2Outcome, StepError> {
        Err(not_applicable(self.kind(), "CLI-only subcommand workflow"))
    }
    fn p46_execute(
        &mut self,
        _project: &mut ProjectDocument,
        _model_files: &BTreeMap<String, Vec<u8>>,
        _req: p46_types::P46CoreRequest,
    ) -> Result<p46_types::P46CoreOutcome, StepError> {
        Err(not_applicable(self.kind(), "Phase 46 core workflow"))
    }
    fn p46_gui_execute(
        &mut self,
        _app: &mut chip_gui::app::ChipCutterApp,
        _ctx: &egui::Context,
        _req: p46_types::P46GuiRequest,
    ) -> Result<p46_types::P46GuiOutcome, StepError> {
        Err(not_applicable(self.kind(), "Phase 46 GUI workflow"))
    }
}

/// Outcome of [`BddDriver::probe_standalone_mcp_readonly_mode`].
#[derive(Debug, Clone, Copy)]
pub struct DriverMcpReadonlyProbeOutcome {
    pub allowed_reads: bool,
    pub blocked_writes: bool,
    pub guided_allow_write: bool,
}
