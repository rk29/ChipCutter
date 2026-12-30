//! Driver-neutral request, observation, and summary DTOs re-exported from [`super`].

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::Arc,
};

use chip_cad::{CadDocument, EdgeId, FaceId, MeasurementResult, OrientedEdgeUse, PickTarget};
use chip_cam::{
    FixturePlateClamp, FixturePlatePin, FixturePlatePreset, FixturePlateSlotIssue,
    GeneratedToolpath, GridCoord, ProbedPinDatumSummary,
};
use chip_machines::MachineDefinition;
use chip_math::{DVec2, DVec3};
use chip_post::PostProfile;
use chip_project::{
    CadReloadReport, FlipJigPlan, GenerationProgressSnapshot, ProjectDocument,
    ProjectMachinabilityReport, ProjectValidationReport, SetupSimReportJson, SoftJawPlan,
    ToolpathCache,
};
use chip_sim::{
    SetupSimulationResult, SimComputeBackendChoice, SimDiagnostic, SimDiagnosticCounts,
    SimEngineKind, SimResolution, SimSeverity, SimVerificationConfig, SurfaceFinishReport,
};
use chip_stock::StockErrorReport;
use chip_tools::{ChipThinningHint, CuttingPreset};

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
#[derive(Debug, Clone)]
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
    /// Optional cylindrical rotary U-zone quality metrics summary.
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
        let stock_kind = chip_stock::stock_kind_slug(sim.stock_kind()).to_string();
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

    /// Projects a canonical [`SetupSimReportJson`] (from CLI, Standalone MCP, or Embedded GUI MCP)
    /// into a driver-neutral [`DriverSimResult`].
    #[must_use]
    pub fn from_report_json(s: SetupSimReportJson) -> Self {
        Self {
            carried_over_from_setup: s.carried_over_from_setup,
            stock_kind: s.stock_kind,
            initial_stock_volume_mm3: s.initial_stock_volume_mm3,
            starting_stock_volume_mm3: s.starting_stock_volume_mm3,
            remaining_stock_volume_mm3: s.remaining_stock_volume_mm3,
            removed_volume_mm3: s.removed_volume_mm3,
            total_time_sec: s.total_time_sec,
            critical_error_count: s.critical_error_count,
            warning_count: s.warning_count,
            diagnostics: s.diagnostics,
            error_report: s.error_report,
            surface_finish_report: s.surface_finish_report,
            smooth_preview: s.smooth_preview.map(|sp| DriverSmoothPreviewSummary {
                raw_vertex_count: sp.raw_vertex_count,
                raw_triangle_count: sp.raw_triangle_count,
                raw_non_flat_quad_count: sp.raw_non_flat_quad_count,
                smoothed_vertex_count: sp.smoothed_vertex_count,
                smoothed_triangle_count: sp.smoothed_triangle_count,
                smoothed_non_flat_quad_count: sp.smoothed_non_flat_quad_count,
                volume_before_mm3: sp.volume_before_mm3,
                volume_after_mm3: sp.volume_after_mm3,
                volume_delta_mm3: sp.volume_delta_mm3,
                metrology_invariant: sp.metrology_invariant,
            }),
            ray_probes: s
                .ray_probes
                .into_iter()
                .map(|rp| DriverRayProbeResult {
                    origin_wcs: rp.origin_wcs,
                    dir_wcs: rp.dir_wcs,
                    hit: rp.hit,
                    span_count: rp.span_count,
                    spans: rp
                        .spans
                        .into_iter()
                        .map(|sp| DriverRaySpan {
                            t_enter: sp.t_enter,
                            t_exit: sp.t_exit,
                            length_mm: sp.length_mm,
                            entry_wcs: sp.entry_wcs,
                            exit_wcs: sp.exit_wcs,
                        })
                        .collect(),
                })
                .collect(),
            tab_verification: s.tab_verification.map(|tv| DriverTabVerification {
                total_tabs: tv.total_tabs,
                intact_tabs: tv.intact_tabs,
                failed_tabs: tv.failed_tabs,
                passed: tv.passed,
                checks: tv
                    .checks
                    .into_iter()
                    .map(|c| DriverTabCheck {
                        op_id: c.op_id,
                        op_name: c.op_name,
                        tab_index: c.tab_index,
                        expected_min_bridge_z_wcs: c.expected_min_bridge_z_wcs,
                        actual_bridge_z_wcs: c.actual_bridge_z_wcs,
                        adjacent_kerf_z_wcs: c.adjacent_kerf_z_wcs,
                        intact: c.intact,
                        detail: c.detail,
                    })
                    .collect(),
            }),
            rotary_zone_metrics: s.rotary_zone_metrics.map(|m| DriverRotaryZoneMetrics {
                sample_count: m.sample_count,
                rms_mm: m.rms_mm,
                signed_bias_mm: m.signed_bias_mm,
                max_gouge_mm: m.max_gouge_mm,
                in_tol_pct: m.in_tol_pct,
            }),
            full_result: None,
            backend_is_gpu: s.backend.is_gpu,
            exported_stock_stl_bytes: None,
        }
    }

    /// Returns a single-pass canonical tally of all simulation diagnostics.
    #[must_use]
    pub fn diagnostic_counts(&self) -> SimDiagnosticCounts {
        SimDiagnosticCounts::from_diagnostics(&self.diagnostics)
    }

    /// Iterates over all critical-error diagnostics reported by this simulation.
    pub fn critical_diagnostics(&self) -> impl Iterator<Item = &SimDiagnostic> {
        self.diagnostics
            .iter()
            .filter(|d| d.severity == SimSeverity::CriticalError)
    }

    /// Returns the deduplicated, deterministically ordered set of fixture IDs that triggered
    /// [`chip_sim::SimIssueKind::FixtureCollision`] diagnostics.
    #[must_use]
    pub fn colliding_fixture_ids(&self) -> BTreeSet<String> {
        SimDiagnosticCounts::colliding_fixture_ids(&self.diagnostics)
            .into_iter()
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
#[derive(Debug, Clone)]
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
    /// Optional user-configured resolution override (`None` exercises surface default).
    pub resolution: Option<SimResolution>,
    /// Optional user-configured simulation engine override (`None` exercises surface default).
    pub engine: Option<SimEngineKind>,
    pub verify_config: SimVerificationConfig,
    /// Initialize volumetric Tri-Dexel stock from the target part solid.
    pub initial_stock_from_part: bool,
    /// Extract raw vs. crease-preserving smoothed preview meshes and verify metrology invariance.
    pub smooth_preview: bool,
    /// Evaluate surface cutting-speed, rubbing/dwell/spike, and theoretical finish roughness.
    pub surface_finish: bool,
    /// Optional surface deviation tolerance override (`--tolerance`) for `StockErrorReport`.
    pub tolerance_mm: Option<f64>,
    /// Optional pre-built `(op_id, GeneratedToolpath)` pairs for fault-injection / synthetic CL sim.
    pub cl_override: Option<&'a [(String, GeneratedToolpath)]>,
    /// Optional user-configured compute backend override (`None` exercises surface default).
    pub backend_choice: Option<SimComputeBackendChoice>,
    /// When `true`, export the final remaining stock mesh as binary STL bytes.
    pub export_stock_stl: bool,
}

impl<'a> DriverSimSetupRequest<'a> {
    /// Builds a simulation request leaving engine, resolution, and compute backend at each
    /// surface's real user default (`None`).
    #[must_use]
    pub fn with_defaults(
        project: &'a ProjectDocument,
        setup_idx: usize,
        cad_doc: &'a CadDocument,
        cad_revision: u64,
        cache: &'a ToolpathCache,
        model_bytes: Option<(&'a str, &'a [u8])>,
    ) -> Self {
        Self {
            project,
            setup_idx,
            cad_doc,
            cad_revision,
            cache,
            model_bytes,
            extra_model_files: None,
            resolution: None,
            engine: None,
            verify_config: SimVerificationConfig::default(),
            initial_stock_from_part: false,
            smooth_preview: false,
            surface_finish: false,
            tolerance_mm: None,
            cl_override: None,
            backend_choice: None,
            export_stock_stl: false,
        }
    }

    /// Builds a simulation request with explicit resolution, engine, and CPU backend defaults.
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
            resolution: Some(resolution),
            engine: Some(engine),
            verify_config,
            initial_stock_from_part: false,
            smooth_preview: false,
            surface_finish: false,
            tolerance_mm: None,
            cl_override: None,
            backend_choice: Some(SimComputeBackendChoice::Cpu),
            export_stock_stl: false,
        }
    }
}

/// Parameters for multi-setup stock simulation through [`BddDriver::simulate_all_setups`].
pub struct DriverAllSetupsSimRequest<'a> {
    pub project: &'a mut ProjectDocument,
    pub cad_doc: &'a CadDocument,
    pub cad_revision: u64,
    pub cache: &'a mut ToolpathCache,
    pub model_bytes: Option<(&'a str, &'a [u8])>,
    /// Optional multi-model map (`rel_path -> raw bytes`) materialized alongside `model_bytes`.
    pub extra_model_files: Option<&'a BTreeMap<String, Vec<u8>>>,
    /// Optional user-configured resolution override (`None` exercises surface default).
    pub resolution: Option<SimResolution>,
    /// Optional user-configured simulation engine override (`None` exercises surface default).
    pub engine: Option<SimEngineKind>,
    /// Optional user-configured compute backend override (`None` exercises surface default).
    pub backend_choice: Option<SimComputeBackendChoice>,
    pub verify_config: SimVerificationConfig,
}

impl<'a> DriverAllSetupsSimRequest<'a> {
    /// Builds a multi-setup simulation request leaving engine, resolution, and backend at real
    /// user defaults (`None`).
    #[must_use]
    pub fn with_defaults(
        project: &'a mut ProjectDocument,
        cad_doc: &'a CadDocument,
        cad_revision: u64,
        cache: &'a mut ToolpathCache,
        model_bytes: Option<(&'a str, &'a [u8])>,
    ) -> Self {
        Self {
            project,
            cad_doc,
            cad_revision,
            cache,
            model_bytes,
            extra_model_files: None,
            resolution: None,
            engine: None,
            backend_choice: None,
            verify_config: SimVerificationConfig::default(),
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
#[derive(Debug, Clone)]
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

/// Pure-data summary of the most recent driver toolpath generation run, stored on
/// [`crate::world::BddWorld::last_generate_outcome`] so `Then` verifiers can inspect generation
/// counts, errors, and warnings explicitly without implicit `When` assertions.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DriverGenerateSummary {
    /// `(scope_label, op_id)` pairs produced by the generation run.
    pub generated_ops: Vec<(String, String)>,
    /// Total number of generated toolpaths (`generated_ops.len()`).
    pub generated_count: usize,
    /// Number of operation generation errors returned by the driver.
    pub error_count: usize,
    /// Total number of diagnostic warnings across all generated toolpaths.
    pub warning_count: usize,
}

impl DriverGenerateSummary {
    /// Summarizes a [`DriverGenerateOutcome`] into cloneable pure-data counts and op IDs.
    #[must_use]
    pub fn from_outcome(outcome: &DriverGenerateOutcome) -> Self {
        let generated_ops: Vec<(String, String)> = outcome
            .generated
            .iter()
            .map(|(scope, op_id, _)| (scope.clone(), op_id.clone()))
            .collect();
        let warning_count: usize = outcome
            .generated
            .iter()
            .map(|(_, _, tp)| tp.warnings.len())
            .sum();
        Self {
            generated_count: generated_ops.len(),
            generated_ops,
            error_count: outcome.errors.len(),
            warning_count,
        }
    }
}

/// Outcome of applying Machinability Advisor fixes through [`BddDriver::apply_machinability_fixes`].
#[derive(Debug, Clone)]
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
#[derive(Debug, Clone)]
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
#[derive(Debug, Clone)]
pub struct DriverUnsafeBundleError {
    pub is_unsafe_path: bool,
    pub kind: DriverBundleErrorKind,
    pub message: String,
}

/// Outcome of opening a built-in catalog sample through a [`BddDriver`].
#[derive(Debug, Clone)]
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
#[derive(Debug, Clone)]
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
#[derive(Debug, Clone)]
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

/// Outcome of validating/opening a project file on disk (legacy migration vs corrupted/future).
#[derive(Debug, Clone)]
pub enum DriverProjectOpenOutcome {
    Loaded(Box<ProjectDocument>),
    ParseError(String),
    UnsupportedVersion { found: Option<u32>, message: String },
    OtherError(String),
}

/// Outcome of loading a project file on disk referencing a `builtin://sample/...` model URI.
#[derive(Debug, Clone)]
pub struct DriverBuiltinUriLoadOutcome {
    pub rejected_error: Option<String>,
    pub loaded_model_count: usize,
}
