//! Scenario state structs stored on [`crate::world::BddWorld`] for fixture/keep-out avoidance,
//! tool reach inspection, and Machinability Advisor scenarios.

use chip_cad::{CadDocument, FaceId};
use chip_cam::{
    GeneratedToolpath, Operation, ReachAnalysisResult, ResolvedSetup, Setup,
    SetupMachinabilityReport,
};
use chip_machines::MachineDefinition;
use chip_project::{ProjectDocument, ProjectMachinabilityReport};
use chip_sketch::SketchLayer;
use chip_tools::Tool;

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

/// Consolidated state stored on [`crate::world::BddWorld`] for fixture/keep-out avoidance,
/// reach inspection, and Machinability Advisor scenarios.
#[derive(Debug, Default)]
pub struct KeepoutReachState {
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
