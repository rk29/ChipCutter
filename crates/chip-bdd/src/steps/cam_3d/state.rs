//! Dedicated `BddWorld` sub-state for 3D Surfacing, Deburr/Undercuts, 4th-Axis Rotary,
//! Operation Lifecycle, Feedrate Optimization, and Machinability Advisor scenarios.

use std::sync::Arc;

use chip_cam::{
    GeneratedToolpath, MachinabilityCheckKind, MachinabilityFix, OperationMachinabilityReport,
    ResolvedRotaryConfig,
};
use chip_machines::MachineDefinition;
use chip_project::{BatchGenerationReport, ProjectValidationReport};

/// State for Scenario 1: 3-axis roughing/finishing machining boundaries & rest machining.
#[derive(Debug, Clone)]
pub struct SurfaceBoundaryRestState {
    pub boundary_half_x_mm: f64,
    pub boundary_half_y_mm: f64,
    pub boss_radius_mm: f64,
    pub rough_tool_d_mm: f64,
    pub finish_tool_d_mm: f64,
    pub sketch_id: String,
    pub sketch_entity_id: String,
}

/// State for Scenario 2: 3-axis finishing overhang roof protection.
#[derive(Debug, Clone)]
pub struct OverhangProtectionState {
    pub roof_half_x_mm: f64,
    pub stem_half_x_mm: f64,
    pub part_ly_mm: f64,
    pub base_top_z_wcs: f64,
    pub roof_bottom_z_wcs: f64,
    pub roof_top_z_wcs: f64,
    pub finish_tool_d_mm: f64,
}

/// State for Scenario 3: 3D edge deburring wall-clearance trimming.
#[derive(Debug, Clone)]
pub struct DeburrWallClearanceState {
    pub wall_x_wcs: f64,
    pub wall_top_z_wcs: f64,
    pub shelf_top_z_wcs: f64,
    pub wall_clearance_mm: f64,
    pub chamfer_width_mm: f64,
    pub tip_offset_mm: f64,
    pub cutter_diameter_mm: f64,
}

/// State for Scenario 4: T-slot & dovetail undercut open-air entry/exit.
#[derive(Debug, Clone)]
pub struct UndercutOpenAirState {
    pub stock_half_x_mm: f64,
    pub stock_top_z_wcs: f64,
    pub tslot_tool_r_mm: f64,
    pub dovetail_tool_r_mm: f64,
}

/// State for Scenario 5: invalid undercut / underside deburr validation errors.
#[derive(Debug, Clone)]
pub struct UndercutValidationState {
    pub bad_deburr_op_id: String,
    pub bad_dovetail_op_id: String,
    pub bad_tslot_op_id: String,
    pub validation_report: Option<ProjectValidationReport>,
}

/// State for Scenario 6: 4th-axis rotary axial/angular bounds & chuck keep-out.
#[derive(Debug, Clone)]
pub struct RotaryBoundsState {
    pub explicit_u_start_mm: f64,
    pub explicit_u_end_mm: f64,
    pub start_angle_deg: f64,
    pub end_angle_deg: f64,
    pub chuck_guard_u_mm: f64,
    pub resolved_rotary: ResolvedRotaryConfig,
    pub tool_d_mm: f64,
}

/// State for Scenario 7: indexed multi-angle rotary stock carryover.
#[derive(Debug, Clone)]
pub struct RotaryIndexedCarryoverState {
    pub angle_first_deg: f64,
    pub angle_second_deg: f64,
}

/// State for Scenario 8: inverted rotary angular span & wrapped chuck intrusion validation.
#[derive(Debug, Clone)]
pub struct RotaryValidationState {
    pub inverted_op_id: String,
    pub wrap_chuck_op_id: String,
    pub validation_report: Option<ProjectValidationReport>,
}

/// State for Scenario 9: operation suppression & upstream roughing rest invalidation.
#[derive(Debug, Clone)]
pub struct OperationLifecycleState {
    pub rough_op_id: String,
    pub rest_op_id: String,
    pub suppressed_op_id: String,
    pub suppressed_op_name: String,
    pub suppressed_tool_number: u32,
    pub regen_batch: Option<BatchGenerationReport>,
}

/// State for Scenario 10: engagement-aware feedrate optimization vs baseline.
#[derive(Debug, Clone)]
pub struct FeedOptComparisonState {
    pub nominal_cut_feed_mm_min: f64,
    pub min_feed_fraction: f64,
    pub tool_radius_mm: f64,
    pub concave_arc_radius_mm: f64,
    pub baseline_pocket: Option<Arc<GeneratedToolpath>>,
    pub optimized_pocket: Option<Arc<GeneratedToolpath>>,
    pub baseline_drill: Option<Arc<GeneratedToolpath>>,
    pub optimized_drill: Option<Arc<GeneratedToolpath>>,
}

/// State for Scenario 11: Machinability Advisor critical hazard detection & fix resolution.
#[derive(Debug, Clone)]
pub struct MachinabilityAdvisorState {
    pub machine: MachineDefinition,
    pub initial_report: Option<OperationMachinabilityReport>,
    pub applied_fix_kind: Option<MachinabilityCheckKind>,
    pub applied_fix: Option<MachinabilityFix>,
    pub after_fix_report: Option<OperationMachinabilityReport>,
}

/// Consolidated scenario state for all 3D, Undercut, Rotary, Lifecycle, FeedOpt & Advisor steps.
#[derive(Debug, Clone, Default)]
pub struct Cam3dState {
    pub surface_boundary_rest: Option<SurfaceBoundaryRestState>,
    pub overhang_protection: Option<OverhangProtectionState>,
    pub deburr_wall: Option<DeburrWallClearanceState>,
    pub undercut_open_air: Option<UndercutOpenAirState>,
    pub undercut_validation: Option<UndercutValidationState>,
    pub rotary_bounds: Option<RotaryBoundsState>,
    pub rotary_indexed: Option<RotaryIndexedCarryoverState>,
    pub rotary_validation: Option<RotaryValidationState>,
    pub lifecycle: Option<OperationLifecycleState>,
    pub feed_opt: Option<FeedOptComparisonState>,
    pub advisor: Option<MachinabilityAdvisorState>,
}
