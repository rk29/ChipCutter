//! Driver-neutral request, query-environment, and report re-exports for Phase 54 unified
//! `ProjectSession::query` & `SetOperationBottomHeightWcs` BDD routing (`p54-m5`–`p54-m8`).

use std::{collections::BTreeMap, path::Path};

use chip_cad::CadDocument;
use chip_project::{ProjectDocument, ToolpathCache};
use chip_sim::SetupSimulationResult;
use chip_tools::ToolLibrary;

pub use chip_cad::{CadMeasureTargetSpec, CadMeasurementReport, CadModelInspectionReport};
pub use chip_cam::ToolpathInspectionReport;
pub use chip_project::{
    CommandError, CommandOutcome, QueryError, SetupClearanceReport, SetupInspectionReport,
    SetupToolpathSummaryReport,
};
pub use chip_sim::{
    MultiSetupSimulationMetrics, SimulationMetricsReport, StockCaliperProbe, StockCaliperReport,
};
pub use chip_sketch::SketchInspectionReport;
pub use chip_tools::ToolProfileReport;

/// Request payload for `BddDriver::apply_measured_operation_bottom_height`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SetOperationBottomHeightRequest {
    pub setup_idx: usize,
    pub op_idx: usize,
    pub z_wcs: f64,
}

/// Borrowed scenario snapshot supplied to `BddDriver::query_*` / `probe_simulated_stock` so all
/// four drivers (`InProcess`, `Cli`, `Gui`, `Mcp`) consume the active project, CAD assets,
/// toolpath cache, and simulation state through a single typed parameter.
#[derive(Clone, Copy)]
pub struct P54QueryEnv<'a> {
    pub project: Option<&'a ProjectDocument>,
    pub cad_doc: Option<&'a CadDocument>,
    pub primary_model_bytes: Option<(&'a str, &'a [u8])>,
    pub model_files: &'a BTreeMap<String, Vec<u8>>,
    pub cad_revision: u64,
    pub toolpath_cache: &'a ToolpathCache,
    pub sim_results: &'a [SetupSimulationResult],
    pub tool_library: Option<&'a ToolLibrary>,
    pub project_dir: Option<&'a Path>,
    /// `true` once at least one setup simulation has completed in the active scenario.
    pub has_simulated_setup: bool,
}

impl<'a> P54QueryEnv<'a> {
    /// Borrows the current scenario state from `world` (infallible, supporting both standalone
    /// CAD/mesh inspection scenarios with `project == None` and full CAM project scenarios).
    #[must_use]
    pub fn from_world(world: &'a crate::world::BddWorld) -> Self {
        Self {
            project: world.project.as_ref(),
            cad_doc: world.cad_doc.as_ref(),
            primary_model_bytes: world
                .primary_model_bytes
                .as_ref()
                .map(|(n, b)| (n.as_str(), b.as_slice())),
            model_files: &world.model_files,
            cad_revision: world.cad_revision,
            toolpath_cache: &world.toolpath_cache,
            sim_results: &world.sim_results,
            tool_library: None,
            project_dir: None,
            has_simulated_setup: !world.driver_sim_results.is_empty()
                || !world.sim_results.is_empty(),
        }
    }

    /// Attaches an optional global [`ToolLibrary`] (for Tool B5 profile inspection).
    #[must_use]
    pub const fn with_tool_library(mut self, lib: &'a ToolLibrary) -> Self {
        self.tool_library = Some(lib);
        self
    }

    /// Attaches an optional project directory (for resolving relative fixture/font paths).
    #[must_use]
    pub const fn with_project_dir(mut self, dir: &'a Path) -> Self {
        self.project_dir = Some(dir);
        self
    }
}

/// Phase 54 scenario observation state stored on [`crate::world::BddWorld`] for quantitative
/// simulation metrology, simulated stock caliper probing, and single-fault query rejections.
#[derive(Debug, Clone, Default)]
pub struct P54MeasurementState {
    pub last_sim_metrics: Option<SimulationMetricsReport>,
    pub single_setup_removed_volume_mm3: Option<f64>,
    pub last_stock_caliper: Option<StockCaliperReport>,
    pub last_query_error: Option<QueryError>,
    pub last_cad_inspection: Option<CadModelInspectionReport>,
    pub last_cad_measure: Option<CadMeasurementReport>,
    pub last_setup_inspection: Option<SetupInspectionReport>,
    pub last_toolpath_summary: Option<SetupToolpathSummaryReport>,
    pub last_toolpath_inspection: Option<ToolpathInspectionReport>,
    pub last_setup_clearances: Option<SetupClearanceReport>,
    pub last_sketch_inspection: Option<SketchInspectionReport>,
    pub last_tool_profile: Option<ToolProfileReport>,
    pub previous_op_bottom_height_mm: Option<f64>,
    pub measured_target_z_wcs_mm: Option<f64>,
}

/// Parses a structured `[error-code] message` or CLI/MCP error string back into a canonical
/// [`QueryError`] so negative query scenarios observe identical error codes across all 4 drivers.
#[must_use]
pub fn parse_query_error_code(code_or_msg: &str, detail: &str) -> QueryError {
    let low = code_or_msg.to_ascii_lowercase();
    let d_low = detail.to_ascii_lowercase();
    let has = |needle: &str| low.contains(needle) || d_low.contains(needle);
    if has("out-of-range-setup-index") {
        QueryError::SetupOutOfRange {
            setup_idx: usize::MAX,
            setup_count: 0,
        }
    } else if has("out-of-range-operation-index") {
        QueryError::OperationOutOfRange {
            setup_idx: 0,
            op_idx: usize::MAX,
            op_count: 0,
        }
    } else if has("unsimulated-setup") {
        QueryError::SimulationNotAvailable {
            setup_id: detail.to_string(),
        }
    } else if has("zero-length-ray") {
        QueryError::InvalidProbeGeometry {
            reason: format!("zero-length ray: {detail}"),
        }
    } else if has("invalid-probe-geometry") {
        QueryError::InvalidProbeGeometry {
            reason: detail.to_string(),
        }
    } else if has("ungenerated-operation") {
        QueryError::ToolpathNotGenerated {
            setup_id: String::new(),
            op_id: detail.to_string(),
        }
    } else if has("unknown-face-id") {
        QueryError::FaceNotFound { face_id: 0 }
    } else if has("unknown-edge-id") {
        QueryError::EdgeNotFound { edge_id: 0 }
    } else if has("sketch-not-found") {
        QueryError::SketchNotFound {
            sketch_id: detail.to_string(),
        }
    } else if has("unknown-tool-id") {
        QueryError::ToolNotFound {
            tool_id: detail.to_string(),
        }
    } else if has("negative-axial-height") {
        QueryError::NegativeAxialHeight { dz_mm: -1.0 }
    } else if has("model-not-found") {
        QueryError::ModelNotFound { model_key: None }
    } else if has("incompatible-measure-pair") {
        QueryError::IncompatibleMeasurePair {
            reason: detail.to_string(),
        }
    } else if has("setup-resolution-failed") {
        QueryError::SetupResolutionFailed {
            setup_id: String::new(),
            reason: detail.to_string(),
        }
    } else {
        QueryError::EntityNotFound {
            detail: detail.to_string(),
        }
    }
}

/// Converts a canonical [`chip_stock::StockRayProbeReport`] into [`crate::driver::DriverRayProbeResult`]
/// so existing pure `verify_*` helpers and negative unit tests remain contract-compatible.
#[must_use]
pub fn stock_ray_report_to_driver_probe(
    rep: &chip_stock::StockRayProbeReport,
) -> crate::driver::DriverRayProbeResult {
    crate::driver::DriverRayProbeResult {
        origin_wcs: rep.origin_wcs,
        dir_wcs: rep.dir_wcs,
        hit: rep.hit,
        span_count: rep.span_count,
        spans: rep
            .spans
            .iter()
            .map(|s| crate::driver::DriverRaySpan {
                t_enter: s.t_enter,
                t_exit: s.t_exit,
                length_mm: s.length_mm,
                entry_wcs: s.entry_wcs,
                exit_wcs: s.exit_wcs,
            })
            .collect(),
    }
}

/// Converts a canonical [`chip_sim::TabVerificationReport`] into [`crate::driver::DriverTabVerification`].
#[must_use]
pub fn tab_verification_report_to_driver(
    rep: &chip_sim::TabVerificationReport,
) -> crate::driver::DriverTabVerification {
    crate::driver::DriverTabVerification {
        total_tabs: rep.total_tabs,
        intact_tabs: rep.intact_tabs,
        failed_tabs: rep.failed_tabs,
        passed: rep.passed,
        checks: rep
            .checks
            .iter()
            .map(|c| crate::driver::DriverTabCheck {
                op_id: c.op_id.clone(),
                op_name: c.op_name.clone(),
                tab_index: c.tab_index,
                expected_min_bridge_z_wcs: c.expected_min_bridge_z_wcs,
                actual_bridge_z_wcs: c.actual_bridge_z_wcs,
                adjacent_kerf_z_wcs: c.adjacent_kerf_z_wcs,
                intact: c.intact,
                detail: c.detail.clone(),
            })
            .collect(),
    }
}
