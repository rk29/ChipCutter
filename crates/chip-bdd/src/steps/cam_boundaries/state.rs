//! Dedicated [`crate::world::BddWorld`] state for overhang, reach, and undercut/thread-milling
//! behaviors (non-pilot scenarios still pending `p40-m3` contextual migration).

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
    NarrowSlotHelicalFallback,
}

/// Scenario state carried on [`crate::world::BddWorld`] for overhang, undercut, and thread-mill
/// verification behaviors.
#[derive(Clone, Default)]
pub struct CamBoundariesState {
    // Deburr3D auto-detect sharp edges
    pub auto_deburr_expected_z_mm: f64,

    // Undercut3D lollipop neck clipping
    pub lollipop_wall_len_x_mm: f64,
    pub lollipop_lip_y_mm: f64,
    pub lollipop_r_sphere_mm: f64,
    pub lollipop_r_neck_mm: f64,
    pub lollipop_neck_clr_mm: f64,

    // Thread mill fault-injection & warning state
    pub pending_thread_fault: Option<ThreadFaultKind>,
    pub overhang_reach_warn: Option<OverhangReachWarnKind>,
    pub boundary_gen_warn: Option<BoundaryGenWarnKind>,
    pub tm_fault_no_pilot_z_mm: f64,
    pub tm_fault_too_deep_z_mm: f64,
    pub tm_no_pilot_sims: Vec<(&'static str, DriverSimResult)>,
    pub tm_too_deep_sims: Vec<(&'static str, DriverSimResult)>,
}
