//! Scenario state structs stored on [`crate::world::BddWorld`] for 4th-axis rotary machining
//! scenarios.

use chip_cad::CadDocument;
use chip_cam::{GeneratedToolpath, Operation, ResolvedRotaryConfig, RotaryAxisKind, Setup};
use chip_project::{ProjectDocument, ToolpathCache};
use chip_stock::StockErrorReport;
use chip_tools::Tool;

#[derive(Debug, Clone)]
pub struct SingleRotary2LinearState {
    pub axis: RotaryAxisKind,
    pub is_spiral: bool,
    pub resolved_rotary: ResolvedRotaryConfig,
}

#[derive(Debug, Clone)]
pub struct WrapPocketState {
    pub wrap_radius_mm: f64,
    pub pocket_arc_height_mm: f64,
    pub pocket_depth_mm: f64,
    pub tool_radius_mm: f64,
    pub resolved_rotary: ResolvedRotaryConfig,
}

#[derive(Debug, Clone)]
pub struct IndexedFourFlatsState {
    pub expected_angles_deg: Vec<f64>,
    pub safe_z_wcs: f64,
}

#[derive(Debug, Clone)]
pub struct SingleRotary4AxisState {
    pub axis: RotaryAxisKind,
    pub lateral_offset_mm: Option<f64>,
    pub resolved_rotary: ResolvedRotaryConfig,
}

#[derive(Clone)]
pub struct SingleSteppedCeilingState {
    pub label: String,
    pub doc: CadDocument,
    pub stl_bytes: Vec<u8>,
    pub tool: Tool,
    pub setup_cfg: Setup,
    pub op_full: Operation,
    pub op_low: Operation,
    pub pass_full: usize,
    pub pass_low: usize,
    pub proj_low: Option<ProjectDocument>,
    pub cache_low: ToolpathCache,
    pub sim_checks: Vec<CeilingSimMetric>,
}

#[derive(Debug, Clone)]
pub struct CeilingSimMetric {
    pub label: String,
    pub max_gouge_mm: f64,
    pub max_allowed_mm: f64,
}

#[derive(Clone)]
pub struct RotaryCuspQualityState {
    pub doc_4ax: CadDocument,
    pub stl_4ax: Vec<u8>,
    pub doc_2lin: CadDocument,
    pub stl_2lin: Vec<u8>,
    pub tool: Tool,
    pub setup_4ax_cfg: Setup,
    pub setup_2lin_cfg: Setup,
    pub op_4ax: Operation,
    pub op_2lin: Operation,
    pub gouge_tol_mm: f64,
    pub proj_4ax: Option<ProjectDocument>,
    pub cache_4ax: ToolpathCache,
    pub proj_2lin: Option<ProjectDocument>,
    pub cache_2lin: ToolpathCache,
    pub metrics_4ax: Option<RotaryZoneQualityMetrics>,
    pub metrics_2lin: Option<RotaryZoneQualityMetrics>,
}

#[derive(Debug, Clone)]
pub struct RotaryZoneQualityMetrics {
    pub critical_count: usize,
    pub critical_summary: String,
    pub sample_count: usize,
    pub rms_mm: f64,
    pub signed_bias_mm: f64,
    pub max_gouge_mm: f64,
    pub in_tol_pct: f64,
}

#[derive(Debug, Clone)]
pub struct RotaryMetrologyState {
    pub doc: CadDocument,
    pub stl_bytes: Vec<u8>,
    pub tool: Tool,
    pub setup_cfg: Setup,
    pub toolpath: GeneratedToolpath,
    pub op_name: String,
    pub tight_tol_mm: f64,
    pub loose_tol_mm: f64,
    pub proj: Option<ProjectDocument>,
    pub report: Option<StockErrorReport>,
    pub tight_report: Option<StockErrorReport>,
    pub loose_report: Option<StockErrorReport>,
}

#[derive(Debug, Clone)]
pub struct SingleBoxStockRotaryState {
    pub label: String,
    pub r_stock_mm: f64,
    pub max_stepdown_mm: f64,
    pub stepover_mm: f64,
}

#[derive(Debug, Clone, Default)]
pub struct RotaryOffAxisReachState {
    pub max_gouge_mm: f64,
    pub crankpin_underside_excess_mm: f64,
    pub left_journal_underside_excess_mm: f64,
    pub right_journal_underside_excess_mm: f64,
}

#[derive(Debug, Clone)]
pub struct EccentricPolarVoidState {
    pub air_tp: GeneratedToolpath,
    pub polar_has_void_warn: bool,
    pub polar_warn_mentions_tridexel: bool,
    pub td_eccentric_has_void_warn: bool,
}

#[derive(Debug, Clone)]
pub struct StubbedShaftMetrologyState {
    pub turn_tp: GeneratedToolpath,
    pub stub_cyl_report: Option<StockErrorReport>,
    pub stub_td_report: Option<StockErrorReport>,
}

/// Consolidated state stored on [`crate::world::BddWorld`] for 4th-axis rotary machining scenarios.
#[derive(Clone, Default)]
pub struct CamRotaryState {
    pub sim_both_engines: bool,
    pub rotary_2lin_single: Option<SingleRotary2LinearState>,
    pub wrap_pocket: Option<WrapPocketState>,
    pub indexed_four_flats: Option<IndexedFourFlatsState>,
    pub rotary_4ax_single: Option<SingleRotary4AxisState>,
    pub stepped_ceiling: Option<SingleSteppedCeilingState>,
    pub rotary_cusp_quality: Option<RotaryCuspQualityState>,
    pub rotary_metrology: Option<RotaryMetrologyState>,
    pub box_stock_single: Option<SingleBoxStockRotaryState>,
    pub rotary_offaxis_reach: Option<RotaryOffAxisReachState>,
    pub eccentric_polar_void: Option<EccentricPolarVoidState>,
    pub stubbed_shaft_metrology: Option<StubbedShaftMetrologyState>,
}
