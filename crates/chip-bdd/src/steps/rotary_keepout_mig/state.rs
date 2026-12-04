//! Scenario state structs stored on [`crate::world::BddWorld`] for migrated 4th-axis rotary,
//! fixture/keep-out avoidance, tool reach inspection, and Machinability Advisor scenarios.

use chip_cad::{CadDocument, FaceId};
use chip_cam::{
    GeneratedToolpath, Operation, ReachAnalysisResult, ResolvedRotaryConfig, ResolvedSetup, Setup,
    SetupMachinabilityReport,
};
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
pub struct RapidAvoidState {
    pub project: ProjectDocument,
    pub cad_doc: CadDocument,
    pub step_bytes: Vec<u8>,
    pub clamp_id: String,
    pub lifts_off: usize,
    pub lifts_on: usize,
    pub collision_off: bool,
    pub collision_on: bool,
}

#[derive(Debug, Clone)]
pub struct FixtureTrim25d3dState {
    pub project_25d: ProjectDocument,
    pub cad_25d: CadDocument,
    pub bytes_25d: Vec<u8>,
    pub project_3d: ProjectDocument,
    pub cad_3d: CadDocument,
    pub bytes_3d: Vec<u8>,
    pub checks: Vec<FixtureTrimSimCheck>,
}

#[derive(Debug, Clone)]
pub struct FixtureTrimSimCheck {
    pub label: String,
    pub fixture_collisions: usize,
    pub rapid_hits: usize,
    pub target_gouges: usize,
    pub check_target_gouges: bool,
    pub removed_volume_mm3: f64,
    pub min_expected_removed_mm3: f64,
}

#[derive(Debug, Clone)]
pub struct MultiOpKeepoutState {
    pub contour_rect_wcs: [f64; 4],
    pub contour_min_clr_mm: f64,
    pub contour_tp: Option<GeneratedToolpath>,
    pub vcarve_rect_wcs: [f64; 4],
    pub vcarve_min_clr_mm: f64,
    pub vcarve_flat_min_clr_mm: f64,
    pub vcarve_tp: Option<GeneratedToolpath>,
    pub vcarve_flat_tp: Option<GeneratedToolpath>,
    pub drill_total_holes: usize,
    pub drill_tp: Option<GeneratedToolpath>,
    pub deburr_rect_wcs: [f64; 4],
    pub deburr_min_clr_mm: f64,
    pub deburr_tp: Option<GeneratedToolpath>,
    pub waterline_rect_wcs: [f64; 4],
    pub waterline_tp: Option<GeneratedToolpath>,
    // Setup parameters saved for When step
    pub radial_clearance_mm: f64,
    pub contour_depth_mm: f64,
    pub vcarve_flat_depth_mm: f64,
}

#[derive(Debug, Clone)]
pub struct FullBlockedKeepoutState {
    pub doc: CadDocument,
    pub stl_bytes: Vec<u8>,
    pub setup_cfg: Setup,
    pub sketches: Vec<SketchLayer>,
    pub resolved: ResolvedSetup,
    pub op: Operation,
    pub tool: Tool,
    pub gen_err_msg: Option<String>,
}

#[derive(Debug, Clone)]
pub struct RotaryAxialKeepoutState {
    pub excluded_half_x_mm: f64,
    pub safe_retract_z_min_mm: f64,
}

#[derive(Debug, Clone)]
pub struct IndexedFixtureAvoidState {
    pub clamp_half_xy_mm: f64,
    pub min_clearance_mm: f64,
}

#[derive(Debug, Clone)]
pub struct ReachCornerHoleState {
    pub doc_3d: CadDocument,
    pub step_bytes: Vec<u8>,
    pub fillet_face_id: FaceId,
    pub setup_3d: Setup,
    pub rs_3d: ResolvedSetup,
    pub sketch_2d: SketchLayer,
    pub setup_2d: Setup,
    pub rs_2d: ResolvedSetup,
    pub fillet_r_mm: f64,
    pub big_tool: Tool,
    pub small_tool: Tool,
    pub res_3d_big: Option<ReachAnalysisResult>,
    pub res_3d_small: Option<ReachAnalysisResult>,
    pub res_2d_big: Option<ReachAnalysisResult>,
    pub res_2d_small: Option<ReachAnalysisResult>,
}

#[derive(Debug, Clone)]
pub struct ReachDepthNeckState {
    pub doc: CadDocument,
    pub step_bytes: Vec<u8>,
    pub setup: Setup,
    pub rs: ResolvedSetup,
    pub pocket_depth_mm: f64,
    pub short_flute_tool: Tool,
    pub short_stickout_tool: Tool,
    pub relieved_tool: Tool,
    pub res_flute: Option<ReachAnalysisResult>,
    pub res_stickout: Option<ReachAnalysisResult>,
    pub res_relieved: Option<ReachAnalysisResult>,
}

#[derive(Debug, Clone)]
pub struct AdvisorPowerDepthState {
    pub air: MachineDefinition,
    pub z1: MachineDefinition,
    pub milo: MachineDefinition,
    pub facing_proj: ProjectDocument,
    pub reduced_stepdown_mm: f64,
    pub reduced_stepover_mm: f64,
    pub slotting_proj: ProjectDocument,
    pub rep_face_bad: Option<ProjectMachinabilityReport>,
    pub rep_face_ok: Option<ProjectMachinabilityReport>,
    pub rep_z1: Option<ProjectMachinabilityReport>,
    pub rep_milo: Option<ProjectMachinabilityReport>,
}

#[derive(Debug, Clone)]
pub struct AdvisorHelicalBoreState {
    pub machine: MachineDefinition,
    pub setup: Setup,
    pub sketches: Vec<SketchLayer>,
    pub rep_initial: Option<SetupMachinabilityReport>,
    pub rep_fixed: Option<SetupMachinabilityReport>,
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

/// Consolidated state stored on [`crate::world::BddWorld`] for all migrated & Phase 32 rotary scenarios.
#[derive(Debug, Default)]
pub struct RotaryKeepoutMigState {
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
    pub rapid_avoid: Option<RapidAvoidState>,
    pub fixture_trim_25d_3d: Option<FixtureTrim25d3dState>,
    pub multi_op_keepout: Option<MultiOpKeepoutState>,
    pub full_blocked_keepout: Option<FullBlockedKeepoutState>,
    pub rotary_axial_keepout: Option<RotaryAxialKeepoutState>,
    pub indexed_fixture_avoid: Option<IndexedFixtureAvoidState>,
    pub reach_corner_hole: Option<ReachCornerHoleState>,
    pub reach_depth_neck: Option<ReachDepthNeckState>,
    pub advisor_power_depth: Option<AdvisorPowerDepthState>,
    pub advisor_helical_bore: Option<AdvisorHelicalBoreState>,
}
