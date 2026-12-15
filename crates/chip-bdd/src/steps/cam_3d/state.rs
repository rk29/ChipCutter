//! Dedicated `BddWorld` sub-state for 3D Surfacing, Deburr/Undercuts, 4th-Axis Rotary,
//! Operation Lifecycle, Feedrate Optimization, and Machinability Advisor scenarios.

use std::sync::Arc;

use chip_cam::{
    GeneratedToolpath, MachinabilityCheckKind, MachinabilityFix, OperationMachinabilityReport,
    ResolvedRotaryConfig, SetupMachinabilityReport,
};
use chip_machines::MachineDefinition;

use super::extended_strategies::ExtendedCamState;

/// State for 3-axis roughing/finishing machining boundaries & rest machining.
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

/// State for 3-axis finishing overhang roof protection.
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

/// State for 3D edge deburring wall-clearance trimming.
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

/// State for T-slot & dovetail undercut open-air entry/exit.
#[derive(Debug, Clone)]
pub struct UndercutOpenAirState {
    pub stock_half_x_mm: f64,
    pub stock_top_z_wcs: f64,
    pub tslot_tool_r_mm: f64,
    pub dovetail_tool_r_mm: f64,
}

/// State for 4th-axis rotary axial/angular bounds & chuck keep-out.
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

/// State for indexed multi-angle rotary stock carryover.
#[derive(Debug, Clone)]
pub struct RotaryIndexedCarryoverState {
    pub angle_first_deg: f64,
    pub angle_second_deg: f64,
}

/// State for operation suppression & upstream roughing rest invalidation.
#[derive(Debug, Clone)]
pub struct OperationLifecycleState {
    pub suppressed_op_name: String,
    pub suppressed_tool_number: u32,
    pub active_ops_generated_before_edit: bool,
    pub suppressed_op_cached_before_edit: bool,
}

/// State for engagement-aware feedrate optimization vs baseline.
#[derive(Debug, Clone)]
pub struct FeedOptComparisonState {
    pub nominal_cut_feed_mm_min: f64,
    pub min_feed_fraction: f64,
    pub tool_radius_mm: f64,
    pub baseline_pocket: Option<Arc<GeneratedToolpath>>,
    pub baseline_drill: Option<Arc<GeneratedToolpath>>,
}

/// State for Machinability Advisor critical hazard detection & fix resolution.
#[derive(Debug, Clone)]
pub struct MachinabilityAdvisorState {
    pub machine: MachineDefinition,
    pub initial_report: Option<OperationMachinabilityReport>,
    pub applied_fix_kind: Option<MachinabilityCheckKind>,
    pub applied_fix: Option<MachinabilityFix>,
    pub after_fix_report: Option<OperationMachinabilityReport>,
    pub apply_all_fixes: bool,
    pub initial_setup_report: Option<SetupMachinabilityReport>,
    pub after_setup_report: Option<SetupMachinabilityReport>,
}

/// State for `p45-m4` bull-nose cusp-height 3D parallel finishing.
#[derive(Debug, Clone)]
pub struct BullNoseCuspState {
    pub op_idx: usize,
    pub tool_d_mm: f64,
    pub corner_r_mm: f64,
    pub target_cusp_mm: f64,
    pub fallback_stepover_mm: f64,
}

/// Consolidated scenario state for all 3D, Undercut, Rotary, Lifecycle, FeedOpt & Advisor steps.
#[derive(Debug, Clone, Default)]
pub struct Cam3dState {
    pub surface_boundary_rest: Option<SurfaceBoundaryRestState>,
    pub overhang_protection: Option<OverhangProtectionState>,
    pub deburr_wall: Option<DeburrWallClearanceState>,
    pub undercut_open_air: Option<UndercutOpenAirState>,
    pub rotary_bounds: Option<RotaryBoundsState>,
    pub rotary_indexed: Option<RotaryIndexedCarryoverState>,
    pub lifecycle: Option<OperationLifecycleState>,
    pub feed_opt: Option<FeedOptComparisonState>,
    pub advisor: Option<MachinabilityAdvisorState>,
    pub bull_nose_cusp: Option<BullNoseCuspState>,
    pub extended: ExtendedCamState,
}
