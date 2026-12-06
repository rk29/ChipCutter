//! Dedicated Domain 3 BDD scenario state and expectation types.

use chip_cam::{BoxAnchor27, ResolvedSetup, ResolvedStockGeometry, RotaryAxisKind, StockAxis};
use chip_math::{Aabb2, DVec3};
use chip_project::{FlipJigConfig, ProjectValidationReport, SoftJawConfig};

use crate::driver::{DriverFlipJigOutcome, DriverSoftJawOutcome};

/// Dedicated Domain 3 BDD scenario state stored on `BddWorld`.
#[derive(Debug, Default)]
pub struct SetupsExtState {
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
