//! Dedicated Setup, WCS, Stock, and Workholding BDD scenario state and expectation types.

use chip_cam::{
    BoxAnchor27, ParallelsSpec, ResolvedSetup, ResolvedStockGeometry, RotaryAxisKind, Setup,
    SetupBlock123Spec, StockAxis, VBlockSpec,
};
use chip_math::{Aabb2, DVec2, DVec3};
use chip_project::{FlipJigConfig, ProjectValidationReport, SoftJawConfig};
use chip_sketch::SketchLayer;

use crate::driver::{DriverFlipJigOutcome, DriverSimResult, DriverSoftJawOutcome};

/// Geometric tolerance (`mm`) for WCS-aligned tilted STEP part dimensions.
pub const TILTED_WCS_BOUND_TOL_MM: f64 = 0.08;

/// Dedicated Setup/WCS/Stock/Workholding BDD scenario state stored on `BddWorld`.
#[derive(Debug, Default)]
pub struct SetupsState {
    pub part_size_xyz_mm: [f64; 3],
    pub wcs_anchor: Option<BoxAnchor27>,
    pub wcs_extra_offset_mm: DVec3,
    pub wcs_margins_xy_z: [f64; 6],
    pub resolved_setup: Option<ResolvedSetup>,
    pub baseline_resolved_setup: Option<ResolvedSetup>,
    pub stock_mode_checks: Vec<(String, ResolvedStockGeometry, StockExpectation)>,
    pub validation_reports: Vec<(String, ProjectValidationReport)>,
    pub last_generation_failed: Option<bool>,
    pub last_generation_errors: Vec<String>,
    pub fixture_model_id: Option<String>,
    pub keepout_box_aabb_wcs: Option<Aabb2>,
    pub keepout_clearance_mm: f64,
    pub keepout_tool_radius_mm: f64,
    pub flip_jig_config: Option<FlipJigConfig>,
    pub flip_jig_outcome: Option<DriverFlipJigOutcome>,
    pub soft_jaw_config: Option<SoftJawConfig>,
    pub soft_jaw_outcome: Option<DriverSoftJawOutcome>,
    pub rotary_expected: Option<RotaryExpectation>,

    // Tilted WCS & Pure-2D Fixed-Box Stock
    pub tilted_expected_dims_mm: [f64; 3],
    pub tilted_allowances_mm: [f64; 3],
    pub tilted_setup: Option<Setup>,
    pub tilted_resolved: Option<ResolvedSetup>,
    pub pure2d_stock_dims_mm: [f64; 3],
    pub pure2d_initial_xy: DVec2,
    pub pure2d_moved_xy: DVec2,
    pub pure2d_setup: Option<Setup>,
    pub pure2d_sketch: Option<SketchLayer>,
    pub pure2d_first_resolved: Option<ResolvedSetup>,
    pub pure2d_first_hole_wcs: Option<DVec3>,
    pub pure2d_second_resolved: Option<ResolvedSetup>,
    pub pure2d_second_hole_wcs: Option<DVec3>,

    // Expanded Workholding Fixtures (Phase 37 / M142)
    pub expanded_workholding: ExpandedWorkholdingState,
}

/// Scenario state for `behavior/setups/expanded_workholding_fixtures.feature`.
#[derive(Debug, Default)]
pub struct ExpandedWorkholdingState {
    pub added_fixture_idx: Option<usize>,
    pub stock_dims_xyz_mm: [f64; 3],
    pub cyl_diameter_mm: f64,
    pub cyl_length_mm: f64,
    pub expected_vblock: Option<VBlockSpec>,
    pub expected_parallels: Option<ParallelsSpec>,
    pub expected_block123: Option<SetupBlock123Spec>,
    pub encroaching_sim: Option<DriverSimResult>,
}

/// Expected stock bounds used to verify RelativeBox, FixedBox, RelativeCylinder, and FixedCylinder.
#[derive(Debug, Clone)]
pub struct StockExpectation {
    pub expected_size_xyz: Option<DVec3>,
    pub expected_cylinder_axis: Option<StockAxis>,
    pub expected_radius_mm: Option<f64>,
    pub expected_length_mm: Option<f64>,
}

/// Expected resolved 4th-axis rotary kinematics parameters.
#[derive(Debug, Clone)]
pub struct RotaryExpectation {
    pub axis: RotaryAxisKind,
    pub expected_letter: char,
    pub expected_center_wcs: DVec3,
    pub clearance_radial_offset_mm: f64,
    pub chuck_length_mm: f64,
    pub chuck_diameter_mm: f64,
    pub chuck_end_positive: bool,
}
