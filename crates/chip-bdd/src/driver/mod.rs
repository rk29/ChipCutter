//! Multi-Driver BDD Architecture (`InProcessDriver`, `CliDriver`, `GuiDriver`).
//!
//! Decouples Gherkin behavioral scenarios (`behavior/**/*.feature`) from the user-interface
//! boundary exercising ChipCutter so the exact same `.feature` files run identically across:
//! - [`DriverKind::InProcess`]: direct Rust domain crate APIs (all 161 scenarios).
//! - [`DriverKind::Cli`]: real `chipcutter` CLI parser (`clap`), command dispatcher, exit codes,
//!   stdout/stderr/JSON output, and on-disk project/G-code/STL/bundle artifacts.
//! - [`DriverKind::Gui`]: headless `egui` / `wgpu` GUI interaction layer (`@gui` scenarios).

pub mod cli;
pub mod gui;
pub mod in_process;
pub(crate) mod phase34_shared;
pub(crate) mod phase36_shared;

use std::{
    env, fmt, fs,
    path::{Path, PathBuf},
    str::FromStr,
    sync::Arc,
};

use chip_cad::{CadDocument, CadError, FaceId, MeasurementResult, MeshUnitKind, ModelTransform};
use chip_cam::{
    CamError, EffectiveCuttingParams, FixtureGridPattern, FixturePlateClamp, FixturePlatePin,
    FixturePlatePreset, FixturePlateSlotIssue, GeneratedToolpath, GridCoord, OperationStatus,
    PinWcsZDatum, ProbedPinDatumSummary, ReachAnalysisResult, ResolvedSetup, RotaryChuckKind,
    RotaryFixturePreset, RotaryJawOrientation, SetupModelTransform, StockTransform,
};
use chip_cli::CliRunOutput;
use chip_machines::MachineDefinition;
use chip_math::{ArcPolyline2D, DVec2, DVec3};
use chip_post::{PostError, PostOutputFile, PostProfile};
use chip_project::{
    CadReloadReport, FixturePlateWorkflowConfig, FlipJigConfig, FlipJigPlan, ProjectDocument,
    ProjectMachinabilityReport, ProjectPresetMatchSummary, ProjectValidationReport, SoftJawConfig,
    SoftJawPlan, TempExtractGuard, ToolpathCache, create_private_temp_extract_dir,
};
use chip_sim::{
    SetupSimulationResult, SimDiagnostic, SimDiagnosticCounts, SimEngineKind, SimResolution,
    SimVerificationConfig,
};
use chip_sketch::{DxfImportReport, SketchTextSpec, SvgImportReport, VectorImportUnits};
use chip_stock::StockErrorReport;
use chip_tools::{
    ChipThinningHint, CuttingPreset, FusionImportError, FusionImportReport, PresetMatchQuality,
    Tool,
};

use crate::registry::StepError;

pub use cli::CliDriver;
pub use gui::GuiDriver;
pub use in_process::InProcessDriver;

/// Supported user-interface drivers for executing `behavior/**/*.feature` scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DriverKind {
    /// Direct in-process Rust crate API execution (default).
    InProcess,
    /// Real `chipcutter` CLI invocation (`chip_cli::run_from_args`) over scoped disk workspaces.
    Cli,
    /// Headless `egui` / `wgpu` GUI driver exercising interactive UI controls and viewport workflows.
    Gui,
}

impl DriverKind {
    /// Ordered list of all available drivers (used by `--driver all` parity reports).
    pub const ALL: [Self; 3] = [Self::InProcess, Self::Cli, Self::Gui];

    /// Canonical lowercase CLI/env identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InProcess => "in-process",
            Self::Cli => "cli",
            Self::Gui => "gui",
        }
    }

    /// Instantiates a fresh boxed [`BddDriver`] for this driver kind.
    #[must_use]
    pub fn create_driver(self) -> Box<dyn BddDriver> {
        match self {
            Self::InProcess => Box::new(InProcessDriver),
            Self::Cli => Box::new(CliDriver::new()),
            Self::Gui => Box::new(GuiDriver::new()),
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
            other => Err(format!(
                "invalid BDD driver `{other}` (expected `in-process`, `cli`, or `gui`)"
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
    pub smooth_preview: Option<DriverSmoothPreviewSummary>,
    pub ray_probes: Vec<DriverRayProbeResult>,
    pub tab_verification: Option<DriverTabVerification>,
    /// Optional cylindrical rotary U-zone quality metrics when `rotary_u_zones` were requested.
    pub rotary_zone_metrics: Option<DriverRotaryZoneMetrics>,
    /// Populated by [`InProcessDriver`] for deep stock/mesh assertions (tab bridges, display mesh).
    pub full_result: Option<SetupSimulationResult>,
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
            smooth_preview: None,
            ray_probes: Vec::new(),
            tab_verification: None,
            rotary_zone_metrics: None,
            full_result: Some(sim),
        }
    }

    /// Returns a single-pass canonical tally of all simulation diagnostics.
    #[must_use]
    pub fn diagnostic_counts(&self) -> SimDiagnosticCounts {
        SimDiagnosticCounts::from_diagnostics(&self.diagnostics)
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
    pub resolution: SimResolution,
    pub engine: SimEngineKind,
    pub verify_config: SimVerificationConfig,
    /// Initialize volumetric Tri-Dexel stock from the target part solid.
    pub initial_stock_from_part: bool,
    /// Extract raw vs. crease-preserving smoothed preview meshes and verify metrology invariance.
    pub smooth_preview: bool,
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
            resolution,
            engine,
            verify_config,
            initial_stock_from_part: false,
            smooth_preview: false,
            verify_tabs: false,
            probe_rays: Vec::new(),
            tolerance_mm: None,
            cl_override: None,
            rotary_u_zones: Vec::new(),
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

/// Outcome of exercising built-in post-processor read-only guards and custom cloning.
#[derive(Debug)]
pub struct DriverPostGuardOutcome {
    pub save_builtin_err: Option<PostError>,
    pub delete_builtin_err: Option<PostError>,
    pub shadow_clone_err: Option<PostError>,
    pub reloaded_custom: Option<PostProfile>,
    pub custom_deleted: bool,
}

/// Outcome of exercising built-in machine profile read-only guards and custom cloning.
#[derive(Debug)]
pub struct DriverMachineGuardOutcome {
    pub save_builtin_err: Option<String>,
    pub delete_builtin_err: Option<String>,
    pub shadow_clone_err: Option<String>,
    pub reloaded_custom: Option<MachineDefinition>,
    pub builtin_still_readonly: bool,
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

/// Outcome of exercising the ATC workpiece material auto-match & preset application workflow.
#[derive(Debug, Clone)]
pub struct DriverMaterialWorkflowOutcome {
    pub effective_initial_material_id: String,
    pub op0_initial_preset: Option<String>,
    pub op1_initial_preset: Option<String>,
    pub op0_preset_after_apply: Option<String>,
    pub op0_rpm_after_apply: Option<f64>,
    pub op0_preset_after_undo: Option<String>,
    pub doc_unmatched_before: (usize, usize),
    pub doc_updated_count: usize,
    pub doc_op0_preset_after: Option<String>,
    pub doc_op0_rpm_after: Option<f64>,
    pub doc_op0_feed_after: Option<f64>,
    pub doc_op0_status_after: OperationStatus,
    pub doc_op1_status_after: OperationStatus,
    pub doc_unmatched_after: (usize, usize),
}

/// Parameters for posting G-code for a setup through [`BddDriver::post_project_setup`].
pub struct DriverPostRequest<'a> {
    pub project: &'a ProjectDocument,
    pub setup_idx: usize,
    pub cad_doc: &'a CadDocument,
    pub cad_revision: u64,
    pub cache: &'a ToolpathCache,
    pub model_bytes: Option<(&'a str, &'a [u8])>,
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

/// Outcome of attempting to unpack an unsafe or corrupted `.chipz` archive.
#[derive(Debug)]
pub struct DriverUnsafeBundleError {
    pub is_unsafe_path: bool,
    pub message: String,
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

/// Driver-neutral summary of a modular fixture plate and its grid-snapped hardware (`M110`).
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

/// Driver-neutral resolved probed dowel-pin datum summary (`M110`).
#[derive(Debug, Clone)]
pub struct DriverProbedPinDatum {
    pub resolved_setup: ResolvedSetup,
    pub datum: ProbedPinDatumSummary,
    pub emit_probe_datum_macro: bool,
}

/// Driver-neutral outcome of running the Vise-to-Fixture-Plate Dowel Flip Wizard (`M110`).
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

/// Request parameters for verifying mismatch detection, Machinability Advisor warning,
/// physics-derived preset upgrade, manual override preservation, and Undo/rollback (`M127`).
#[derive(Debug, Clone)]
pub struct DriverDerivedPresetMismatchRequest {
    pub machine_id: String,
    pub initial_material_id: String,
    pub uncovered_material_id: String,
    pub cutter_diameter_mm: f64,
    pub cutter_flutes: u32,
    pub stickout_mm: f64,
    pub manual_rpm_override: f64,
}

/// Outcome of [`BddDriver::exercise_derived_preset_mismatch_upgrade`].
#[derive(Debug, Clone)]
pub struct DriverDerivedPresetMismatchOutcome {
    pub initial_preset_id: String,
    pub machine_max_rpm: f64,
    pub summary_before_apply: ProjectPresetMatchSummary,
    pub advisor_mismatch_warning_before: bool,
    pub advisor_suggested_preset_id: Option<String>,
    pub updated_count: usize,
    pub preset_id_after_apply: Option<String>,
    pub summary_after_apply: ProjectPresetMatchSummary,
    pub advisor_mismatch_warning_after: bool,
    pub manual_rpm_override_preserved: Option<f64>,
    pub effective_params_with_override: EffectiveCuttingParams,
    pub derived_preset_for_uncovered: CuttingPreset,
    pub preset_id_after_undo: Option<String>,
}

/// Request parameters for materializing a physics-derived preset onto a project tool and
/// verifying canonical `material_id` persistence across `.chip.toml` save/reload (`M127`).
#[derive(Debug, Clone)]
pub struct DriverMaterializePresetRequest {
    pub machine_id: String,
    pub material_id: String,
    pub cutter_diameter_mm: f64,
    pub cutter_flutes: u32,
    pub stickout_mm: f64,
}

/// Outcome of [`BddDriver::exercise_materialize_derived_preset_persistence`].
#[derive(Debug, Clone)]
pub struct DriverMaterializePresetOutcome {
    pub machine_max_rpm: f64,
    pub saved_preset_id: String,
    pub reloaded_op_preset_id: Option<String>,
    pub reloaded_preset: CuttingPreset,
    pub match_quality_after_reload: PresetMatchQuality,
    pub summary_after_reload: ProjectPresetMatchSummary,
}

/// Request parameters for verifying Global Tool Library cross-machine availability and
/// machine-preferred prioritization (`M127`).
#[derive(Debug, Clone)]
pub struct DriverGlobalToolCatalogRequest {
    pub source_machine_id: String,
    pub target_machine_id: String,
    pub custom_tool_id: String,
    pub custom_tool_number: u32,
    pub custom_tool_diameter_mm: f64,
    pub custom_tool_flutes: u32,
}

/// Outcome of [`BddDriver::exercise_global_tool_cross_machine_availability`].
#[derive(Debug, Clone)]
pub struct DriverGlobalToolCatalogOutcome {
    pub source_preferred_count: usize,
    pub source_total_count: usize,
    pub custom_tool_present_on_source: bool,
    pub custom_tool_preferred_on_source: bool,
    pub foreign_builtin_tool_id: String,
    pub foreign_builtin_present_on_source: bool,
    pub foreign_builtin_preferred_on_source: bool,
    pub assigned_foreign_tool_id_on_source: Option<String>,
    pub assigned_custom_tool_id_on_source: Option<String>,
    pub target_preferred_count: usize,
    pub foreign_builtin_preferred_on_target: bool,
    pub custom_tool_present_on_target: bool,
    pub assigned_custom_tool_id_after_switch: Option<String>,
}

/// Request parameters for verifying built-in 4th-axis rotary module collision fixtures (`M128`/`M131`).
#[derive(Debug, Clone)]
pub struct DriverRotaryFixtureRequest {
    pub preset: RotaryFixturePreset,
    pub chuck_kind: RotaryChuckKind,
    pub jaw_orientation: RotaryJawOrientation,
    pub include_tailstock: bool,
    pub stock_diameter_mm: f64,
    pub stock_length_mm: f64,
}

/// Outcome of [`BddDriver::exercise_rotary_module_fixture`].
#[derive(Debug, Clone)]
pub struct DriverRotaryFixtureOutcome {
    pub default_chuck_is_four_jaw: bool,
    pub applied_chuck_kind: RotaryChuckKind,
    pub applied_jaw_orientation: RotaryJawOrientation,
    pub has_tailstock: bool,
    pub resolved_triangle_count: usize,
    pub resolved_span_u_mm: f64,
    pub encroaching_fixture_collisions: usize,
    pub safe_fixture_collisions: usize,
}

/// Request parameters for verifying SMW 20mm staggered default grid, `"makera-z1"` alias
/// resolution, and opposite-end/side balanced clamps (`M128`/`M131`).
#[derive(Debug, Clone)]
pub struct DriverSmwAliasClampsRequest {
    pub part_size_xyz_mm: [f64; 3],
    pub flip_axis: chip_project::FlipAxis,
}

/// Outcome of [`BddDriver::exercise_smw_plate_alias_and_opposing_clamps`].
#[derive(Debug, Clone)]
pub struct DriverSmwAliasClampsOutcome {
    pub smw_default_pattern: FixtureGridPattern,
    pub alias_resolved_id: String,
    pub alias_resolved_name: String,
    pub clamp_count: usize,
    pub clamp_inward_dot: f64,
    pub sim_fixture_collisions: usize,
    pub sim_rapid_crashes: usize,
}

/// Request parameters for verifying independent per-setup model orientation & placement,
/// two-setup volumetric carryover, and Undo rollback (`M129`/`M131`).
#[derive(Debug, Clone)]
pub struct DriverPerSetupModelPoseRequest {
    pub part_size_xyz_mm: [f64; 3],
    pub setup1_axis: [f64; 3],
    pub setup1_angle_deg: f64,
    pub setup1_translate_mm: [f64; 3],
    pub setup2_euler_deg: [f64; 3],
    pub setup2_translate_mm: [f64; 3],
}

/// Outcome of [`BddDriver::exercise_per_setup_model_pose_carryover_and_undo`].
#[derive(Debug, Clone)]
pub struct DriverPerSetupModelPoseOutcome {
    pub setup1_model_aabb_size: [f64; 3],
    pub setup2_model_aabb_size: [f64; 3],
    pub setup1_pose_unchanged_after_setup2_edit: bool,
    pub setup1_pose_applied: SetupModelTransform,
    pub setup2_pose_applied: SetupModelTransform,
    pub carryover_from_setup1: Option<String>,
    pub setup1_removed_volume_mm3: f64,
    pub setup2_starting_volume_mm3: f64,
    pub setup2_initial_volume_mm3: f64,
    pub total_critical_errors: usize,
    pub pose_restored_after_undo: bool,
}

/// Request parameters for verifying arbitrary rotated/translated stock orientation, automatic
/// volumetric Tri-Dexel promotion, facing + 3D roughing clearance, and `.chip.toml` round-trip
/// persistence (`M130`/`M131`).
#[derive(Debug, Clone)]
pub struct DriverOrientedStockRequest {
    pub part_size_xyz_mm: [f64; 3],
    pub tilt_rx_deg: f64,
    pub tilt_ry_deg: f64,
    pub yaw_rz_deg: f64,
    pub translate_mm: [f64; 3],
    pub stock_margin_xy_mm: f64,
    pub stock_margin_top_mm: f64,
    pub stock_margin_bottom_mm: f64,
}

/// Outcome of [`BddDriver::exercise_oriented_stock_volumetric_sim_and_roundtrip`].
#[derive(Debug, Clone)]
pub struct DriverOrientedStockOutcome {
    pub requires_volumetric_sim: bool,
    pub sim_stock_kind: String,
    pub facing_and_roughing_generated: bool,
    pub removed_volume_mm3: f64,
    pub critical_error_count: usize,
    pub reloaded_stock_transform: StockTransform,
}

/// Request parameters for verifying read-only default protection and write-enabled automated
/// CAM project authoring, validation, simulation, and G-code posting (`M140`).
#[derive(Debug, Clone)]
pub struct DriverMcpWorkflowRequest {
    pub stock_x_mm: f64,
    pub stock_y_mm: f64,
    pub stock_z_mm: f64,
    pub pocket_width_mm: f64,
    pub pocket_height_mm: f64,
    pub pocket_depth_mm: f64,
}

/// Outcome of [`BddDriver::exercise_mcp_project_build_workflow`].
#[derive(Debug, Clone)]
pub struct DriverMcpWorkflowOutcome {
    pub readonly_allowed_reads: bool,
    pub readonly_blocked_writes: bool,
    pub readonly_guided_allow_write: bool,
    pub validation_passed: bool,
    pub simulation_passed: bool,
    pub critical_error_count: usize,
    pub gcode_file_count: usize,
    pub summary_file_exists: bool,
}

/// Request parameters for verifying MCP transport security (non-loopback mandatory bearer token,
/// `401` on missing/wrong token, `403` on cross-origin) and Undo state preservation (`M140`).
#[derive(Debug, Clone)]
pub struct DriverMcpSecurityUndoRequest {
    pub bearer_token: String,
    pub authorized_op_name: String,
}

/// Outcome of [`BddDriver::exercise_mcp_security_and_undo`].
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

/// Request parameters for verifying live desktop GUI MCP session inspection, camera/visibility
/// controls, and offscreen PNG viewport preview capture (`M140`).
#[derive(Debug, Clone)]
pub struct DriverGuiMcpViewportRequest {
    pub camera_preset: String,
    pub orthographic: bool,
    pub show_rapids: bool,
    pub show_grid: bool,
    pub width: u32,
    pub height: u32,
}

/// Outcome of [`BddDriver::exercise_gui_mcp_viewport_inspection`].
#[derive(Debug, Clone)]
pub struct DriverGuiMcpViewportOutcome {
    pub session_matches_project: bool,
    pub camera_applied: bool,
    pub visibility_applied: bool,
    pub png_valid_header: bool,
    pub captured_width: u32,
    pub captured_height: u32,
    pub has_nonzero_pixels: bool,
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

    /// Exercises the ATC project workpiece material auto-match, override preservation, and rollback workflow.
    fn exercise_material_preset_workflow(
        &mut self,
        manual_rpm_override: f64,
        expected_doc_rpm: f64,
        expected_doc_feed: f64,
    ) -> Result<DriverMaterialWorkflowOutcome, StepError>;

    /// Exercises read-only guards on a built-in post profile plus cloning, editing, discovery, and deletion.
    fn exercise_post_profile_guards_and_clone(
        &mut self,
        builtin: &PostProfile,
        custom_id: &str,
        custom_name: &str,
        custom_decimals: usize,
    ) -> Result<DriverPostGuardOutcome, StepError>;

    /// Exercises read-only guards on a built-in machine profile plus cloning, editing, and discovery.
    fn exercise_machine_profile_guards_and_clone(
        &mut self,
        builtin: &MachineDefinition,
        custom_id: &str,
        custom_name: &str,
        new_x_travel_mm: f64,
    ) -> Result<DriverMachineGuardOutcome, StepError>;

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

    /// Exercises material mismatch detection, Machinability Advisor flagging, physics-derived
    /// preset upgrade, manual override preservation, and Undo/rollback (`M127`).
    fn exercise_derived_preset_mismatch_upgrade(
        &mut self,
        req: &DriverDerivedPresetMismatchRequest,
    ) -> Result<DriverDerivedPresetMismatchOutcome, StepError>;

    /// Exercises saving a physics-derived preset onto a project tool with canonical `material_id`
    /// and verifying exact-match persistence across `.chip.toml` save and reload (`M127`).
    fn exercise_materialize_derived_preset_persistence(
        &mut self,
        req: &DriverMaterializePresetRequest,
    ) -> Result<DriverMaterializePresetOutcome, StepError>;

    /// Exercises Global Tool Library prioritization of machine-preferred tools while keeping
    /// non-preferred user and built-in cutters assignable across machine switches (`M127`).
    fn exercise_global_tool_cross_machine_availability(
        &mut self,
        req: &DriverGlobalToolCatalogRequest,
    ) -> Result<DriverGlobalToolCatalogOutcome, StepError>;

    /// Exercises built-in 4th-axis rotary module fixtures (headstock, 4-jaw/3-jaw chuck,
    /// tailstock) and verifies encroaching collision detection vs. safe-clearance passes (`M128`/`M131`).
    fn exercise_rotary_module_fixture(
        &mut self,
        req: &DriverRotaryFixtureRequest,
    ) -> Result<DriverRotaryFixtureOutcome, StepError>;

    /// Exercises SMW 20mm staggered combined default hole grid, `"makera-z1"` machine alias
    /// resolution, and opposing balanced 2-clamp placement in the modular plate flip wizard (`M128`/`M131`).
    fn exercise_smw_plate_alias_and_opposing_clamps(
        &mut self,
        req: &DriverSmwAliasClampsRequest,
    ) -> Result<DriverSmwAliasClampsOutcome, StepError>;

    /// Exercises independent per-setup `SetupModelTransform` across Op 1 and Op 2 on one shared
    /// 3D part, volumetric stock carryover simulation, and Undo restoration (`M129`/`M131`).
    fn exercise_per_setup_model_pose_carryover_and_undo(
        &mut self,
        req: &DriverPerSetupModelPoseRequest,
    ) -> Result<DriverPerSetupModelPoseOutcome, StepError>;

    /// Exercises arbitrary rotated and translated `StockTransform`, automatic volumetric simulation
    /// promotion on X/Y tilt, facing + 3D roughing clearance, and `.chip.toml` persistence (`M130`/`M131`).
    fn exercise_oriented_stock_volumetric_sim_and_roundtrip(
        &mut self,
        req: &DriverOrientedStockRequest,
    ) -> Result<DriverOrientedStockOutcome, StepError>;

    /// Exercises standalone read-only default gating and write-enabled automated CAM authoring,
    /// validation, stock simulation, and G-code posting (`M140`).
    fn exercise_mcp_project_build_workflow(
        &mut self,
        req: &DriverMcpWorkflowRequest,
    ) -> Result<DriverMcpWorkflowOutcome, StepError>;

    /// Exercises non-loopback bearer-token enforcement, `401`/`403` security rejections, authorized
    /// edit application, and Undo rollback (`M140`).
    fn exercise_mcp_security_and_undo(
        &mut self,
        req: &DriverMcpSecurityUndoRequest,
    ) -> Result<DriverMcpSecurityUndoOutcome, StepError>;

    /// Exercises live desktop GUI MCP session readout, camera/visibility switching, and PNG
    /// viewport capture (`InProcess` & `Gui`; `NotApplicableToDriver` on `Cli`, `M140`).
    fn exercise_gui_mcp_viewport_inspection(
        &mut self,
        req: &DriverGuiMcpViewportRequest,
    ) -> Result<DriverGuiMcpViewportOutcome, StepError>;
}
