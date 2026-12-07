//! Dedicated [`crate::world::BddWorld`] state for boundary, overhang, and undercut behaviors.

use crate::driver::DriverSimResult;

/// Pending fault-injection case configured prior to running volumetric simulation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThreadFaultKind {
    NoPilot,
    TooDeep,
}

/// Which overhang reach-limit warning variant is active for `both 3-axis operations emit reach-limit warnings`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverhangReachWarnKind {
    Shank,
    Holder,
}

/// Which diagnostic warning check is expected for `Then toolpath generation emits a diagnostic warning`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoundaryGenWarnKind {
    EmptySelectedRegions,
    CollapsedModelBoundingBox,
    OverhangBridge25d,
}

/// Scenario state carried on [`crate::world::BddWorld`] for boundary, overhang, and undercut behaviors.
#[derive(Default)]
pub struct CamBoundariesState {
    // Circular dome silhouette & Adaptive3D containment
    pub dome_radius_mm: f64,
    pub dome_tool_r_mm: f64,
    pub box_half_stock_mm: f64,
    pub neg_offset_mm: f64,
    pub cyl_stock_r_mm: f64,
    pub cyl_boundary_offset_mm: f64,

    // Hollow ring silhouette through-hole toggle
    pub ring_r_outer_mm: f64,
    pub ring_r_inner_mm: f64,

    // ModelBoundingBox wavy concave bar & collapse guard
    pub wavy_half_x_mm: f64,
    pub wavy_y_end_mm: f64,
    pub wavy_bay_depth_mm: f64,
    pub wavy_tool_r_mm: f64,
    pub wavy_x_neg_off_mm: f64,
    pub wavy_x_pos_off_mm: f64,
    pub wavy_y_neg_off_mm: f64,
    pub wavy_y_pos_off_mm: f64,
    pub collapsed_neg_x_mm: f64,

    // Undercut3D SelectedRegions
    pub u3d_win_cx_mm: f64,
    pub u3d_win_w_mm: f64,
    pub u3d_tool_r_mm: f64,
    pub u3d_out_offset_mm: f64,

    // Deburr3D SelectedRegions
    pub deburr_split_x_mm: f64,

    // L-shape + raised boss Facing
    pub l_arm_mm: f64,
    pub l_deck_z_mm: f64,
    pub l_boss_top_z_mm: f64,
    pub l_boss_min_mm: f64,
    pub l_boss_max_mm: f64,
    pub l_tool_r_mm: f64,

    // 2D Pocket treat_outer_boundary_as_open
    pub open_pkt_min_x_mm: f64,
    pub open_pkt_max_x_mm: f64,
    pub open_pkt_min_y_mm: f64,
    pub open_pkt_max_y_mm: f64,
    pub open_pkt_tool_r_mm: f64,

    // Inside-out island pocket
    pub island_half_mm: f64,
    pub island_tool_r_mm: f64,

    // Adaptive2D circular island rest
    pub rest_island_radius_mm: f64,
    pub rest_finish_tool_r_mm: f64,

    // Contour2D open-chain extension & stock-bound clipping
    pub contour_line_x0_mm: f64,
    pub contour_line_x1_mm: f64,
    pub contour_ext_mm: f64,
    pub contour_stock_lx_mm: f64,

    // Deburr3D auto-detect sharp edges
    pub auto_deburr_expected_z_mm: f64,

    // Undercut3D lollipop neck clipping
    pub lollipop_wall_len_x_mm: f64,
    pub lollipop_lip_y_mm: f64,
    pub lollipop_r_sphere_mm: f64,
    pub lollipop_r_neck_mm: f64,
    pub lollipop_neck_clr_mm: f64,

    // Thread mill fault-injection state
    pub pending_thread_fault: Option<ThreadFaultKind>,
    pub overhang_reach_warn: Option<OverhangReachWarnKind>,
    pub boundary_gen_warn: Option<BoundaryGenWarnKind>,
    pub tm_fault_no_pilot_z_mm: f64,
    pub tm_fault_too_deep_z_mm: f64,
    pub tm_no_pilot_sims: Vec<(&'static str, DriverSimResult)>,
    pub tm_too_deep_sims: Vec<(&'static str, DriverSimResult)>,
}
