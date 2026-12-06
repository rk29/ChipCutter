//! Scenario state structs stored on [`crate::world::BddWorld`] for 4th-axis rotary machining
//! scenarios.

use chip_cad::CadDocument;
use chip_cam::{GeneratedToolpath, Operation, ResolvedRotaryConfig, ResolvedSetup, Setup};
use chip_machines::MachineDefinition;
use chip_project::{ProjectDocument, ProjectMachinabilityReport};
use chip_sketch::SketchLayer;
use chip_stock::StockErrorReport;
use chip_tools::Tool;

#[derive(Debug, Clone)]
pub struct Rotary2LinearAxesState {
    pub doc: CadDocument,
    pub stl_bytes: Vec<u8>,
    pub tool: Tool,
    pub setup_x_cfg: Setup,
    pub setup_y_cfg: Setup,
    pub setup_x: ResolvedSetup,
    pub setup_y: ResolvedSetup,
    pub op_spiral: Operation,
    pub op_axial: Operation,
    pub tp_x_spiral: Option<GeneratedToolpath>,
    pub tp_x_axial: Option<GeneratedToolpath>,
    pub tp_y_spiral: Option<GeneratedToolpath>,
    pub sim_x_critical: usize,
    pub sim_y_critical: usize,
    pub sim_x_removed_mm3: f64,
    pub sim_y_removed_mm3: f64,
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
pub struct Rotary4AxisHelicalState {
    pub doc: CadDocument,
    pub stl_bytes: Vec<u8>,
    pub tool: Tool,
    pub setup_x_cfg: Setup,
    pub setup_y_cfg: Setup,
    pub setup_x: ResolvedSetup,
    pub setup_y: ResolvedSetup,
    pub op_spiral: Operation,
    pub op_flow: Operation,
    pub lateral_offset_mm: f64,
    pub tp_x_spiral: Option<GeneratedToolpath>,
    pub tp_x_flow: Option<GeneratedToolpath>,
    pub tp_y_spiral: Option<GeneratedToolpath>,
    pub sim_x_critical: usize,
    pub sim_y_critical: usize,
    pub sim_x_removed_mm3: f64,
}

#[derive(Debug, Clone)]
pub struct RotaryRejectState {
    pub doc: CadDocument,
    pub stl_bytes: Vec<u8>,
    pub tool: Tool,
    pub setup_cfg: Setup,
    pub resolved: ResolvedSetup,
    pub op: Operation,
    pub gen_err_msg: Option<String>,
}

#[derive(Debug, Clone)]
pub struct SteppedCeilingState {
    pub doc: CadDocument,
    pub stl_bytes: Vec<u8>,
    pub tool: Tool,
    pub setup_cfg: Setup,
    pub resolved: ResolvedSetup,
    pub op_2l_full: Operation,
    pub op_2l_low: Operation,
    pub op_4a_full: Operation,
    pub op_4a_low: Operation,
    pub pass_2l_full: usize,
    pub pass_2l_low: usize,
    pub pass_4a_full: usize,
    pub pass_4a_low: usize,
    pub sim_checks: Vec<CeilingSimMetric>,
}

#[derive(Debug, Clone)]
pub struct CeilingSimMetric {
    pub label: String,
    pub critical_count: usize,
    pub max_gouge_mm: f64,
    pub max_allowed_mm: f64,
}

#[derive(Debug, Clone)]
pub struct ChuckGuardCasesState {
    pub doc: CadDocument,
    pub stl_bytes: Vec<u8>,
    pub tool: Tool,
    pub cases: Vec<(Setup, Vec<SketchLayer>, Operation, String)>,
    pub results: Vec<(String, Option<String>)>,
}

#[derive(Debug, Clone)]
pub struct RotaryCuspQualityState {
    pub doc_4ax: CadDocument,
    pub stl_4ax: Vec<u8>,
    pub doc_2lin: CadDocument,
    pub stl_2lin: Vec<u8>,
    pub tool: Tool,
    pub setup_4ax_cfg: Setup,
    pub setup_2lin_cfg: Setup,
    pub resolved_4ax: ResolvedSetup,
    pub resolved_2lin: ResolvedSetup,
    pub op_4ax: Operation,
    pub op_2lin: Operation,
    pub gouge_tol_mm: f64,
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
    pub resolved: ResolvedSetup,
    pub toolpath: GeneratedToolpath,
    pub op_name: String,
    pub tight_tol_mm: f64,
    pub loose_tol_mm: f64,
    pub report: Option<StockErrorReport>,
    pub tight_report: Option<StockErrorReport>,
    pub loose_report: Option<StockErrorReport>,
}

#[derive(Debug, Clone)]
pub struct RotaryBoxStockState {
    pub doc: CadDocument,
    pub stl_bytes: Vec<u8>,
    pub tool: Tool,
    pub setup_2l: Setup,
    pub setup_4a: Setup,
    pub op_2l: Operation,
    pub op_4a: Operation,
    pub r_stock_mm: f64,
    pub max_stepdown_mm: f64,
    pub stepover_mm: f64,
    pub first_cut_z_2l: f64,
    pub first_cut_z_4a: f64,
    pub turns_2l: f64,
    pub turns_4a: f64,
    pub plunges_2l: usize,
    pub plunges_4a: usize,
    pub sim_critical_count: usize,
    pub sim_removed_mm3: f64,
}

#[derive(Debug, Clone)]
pub struct RotaryOffAxisReachState {
    pub doc: CadDocument,
    pub stl_bytes: Vec<u8>,
    pub rough_tool: Tool,
    pub finish_tool: Tool,
    pub setup_rough: Setup,
    pub setup_finish: Setup,
    pub op_rough: Operation,
    pub op_finish: Operation,
    pub min_finish_z: f64,
    pub max_abs_finish_y: f64,
    pub sim_critical_count: usize,
    pub max_gouge_mm: f64,
    pub crankpin_underside_excess_mm: f64,
    pub left_journal_underside_excess_mm: f64,
    pub right_journal_underside_excess_mm: f64,
}

#[derive(Debug, Clone)]
pub struct RotaryAdvisorParityState {
    pub machine: MachineDefinition,
    pub proj_preceded: ProjectDocument,
    pub proj_unroughed: ProjectDocument,
    pub parity_doc: CadDocument,
    pub parity_stl: Vec<u8>,
    pub parity_proj: ProjectDocument,
    pub rep_preceded: Option<ProjectMachinabilityReport>,
    pub rep_unroughed_before: Option<ProjectMachinabilityReport>,
    pub rep_unroughed_after: Option<ProjectMachinabilityReport>,
    pub unroughed_multi_depths_after: bool,
    pub est_time_sec: f64,
    pub sim_time_sec: f64,
}

#[derive(Debug, Clone)]
pub struct RotaryOffAxisMetrologyState {
    pub eccentric_doc: CadDocument,
    pub eccentric_stl: Vec<u8>,
    pub eccentric_proj: ProjectDocument,
    pub eccentric_air_tp: GeneratedToolpath,
    pub stub_doc: CadDocument,
    pub stub_stl: Vec<u8>,
    pub stub_proj: ProjectDocument,
    pub stub_turn_tp: GeneratedToolpath,
    pub polar_critical: usize,
    pub polar_has_void_warn: bool,
    pub polar_warn_mentions_tridexel: bool,
    pub td_eccentric_critical: usize,
    pub td_eccentric_has_void_warn: bool,
    pub stub_td_critical: usize,
    pub stub_cyl_critical: usize,
    pub stub_td_report: Option<StockErrorReport>,
    pub stub_cyl_report: Option<StockErrorReport>,
}

/// Consolidated state stored on [`crate::world::BddWorld`] for 4th-axis rotary machining scenarios.
#[derive(Debug, Default)]
pub struct CamRotaryState {
    pub sim_both_engines: bool,
    pub rotary_2lin_axes: Option<Rotary2LinearAxesState>,
    pub wrap_pocket: Option<WrapPocketState>,
    pub indexed_four_flats: Option<IndexedFourFlatsState>,
    pub rotary_4ax_helical: Option<Rotary4AxisHelicalState>,
    pub rotary_reject: Option<RotaryRejectState>,
    pub stepped_ceiling: Option<SteppedCeilingState>,
    pub chuck_guard_cases: Option<ChuckGuardCasesState>,
    pub rotary_cusp_quality: Option<RotaryCuspQualityState>,
    pub rotary_metrology: Option<RotaryMetrologyState>,
    pub rotary_box_stock: Option<RotaryBoxStockState>,
    pub rotary_offaxis_reach: Option<RotaryOffAxisReachState>,
    pub rotary_advisor_parity: Option<RotaryAdvisorParityState>,
    pub rotary_offaxis_metrology: Option<RotaryOffAxisMetrologyState>,
}
