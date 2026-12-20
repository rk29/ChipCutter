//! Scenario state structs stored on [`crate::world::BddWorld`] for fixture/keep-out avoidance,
//! tool reach inspection, and Machinability Advisor scenarios.

use chip_cad::FaceId;
use chip_cam::ReachAnalysisResult;
use chip_tools::Tool;

#[derive(Debug, Clone)]
pub struct RapidAvoidState {
    pub clamp_id: String,
}

/// Per-operation sketched keep-out verification metadata recorded directly on the active
/// scenario project.
#[derive(Debug, Clone)]
pub struct SketchedKeepoutCheck {
    pub setup_idx: usize,
    pub op_idx: usize,
    pub label: String,
    pub rect_wcs: [f64; 4],
    pub min_clearance_mm: f64,
    pub min_passes: usize,
    pub drill_total_holes: Option<usize>,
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

/// Single-project tool reach inspection metadata & result for `reach_and_machinability_advisor.feature`.
#[derive(Debug, Clone)]
pub struct SingleToolReachState {
    pub tool: Tool,
    pub fillet_face_id: Option<FaceId>,
    pub fillet_r_mm: Option<f64>,
    pub pocket_depth_mm: Option<f64>,
    pub result: Option<ReachAnalysisResult>,
}

/// Randomized reduced facing cut-depth parameters stored for `When I reduce the facing cut depth`.
#[derive(Debug, Clone, Copy)]
pub struct FacingDepthReductionState {
    pub reduced_stepdown_mm: f64,
    pub reduced_stepover_mm: f64,
}

/// Consolidated state stored on [`crate::world::BddWorld`] for fixture/keep-out avoidance,
/// reach inspection, and Machinability Advisor scenarios.
#[derive(Debug, Clone, Default)]
pub struct KeepoutReachState {
    pub rapid_avoid: Option<RapidAvoidState>,
    pub sketched_keepouts: Vec<SketchedKeepoutCheck>,
    pub rotary_axial_keepout: Option<RotaryAxialKeepoutState>,
    pub indexed_fixture_avoid: Option<IndexedFixtureAvoidState>,
    pub single_tool_reach: Option<SingleToolReachState>,
    pub facing_depth_reduction: Option<FacingDepthReductionState>,
    pub advisor_use_model: bool,
    pub advisor_require_ok_severity: bool,
    pub advisor_require_zero_warnings: bool,
}
