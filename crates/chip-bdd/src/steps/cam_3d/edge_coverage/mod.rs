//! Cross-driver CAM, Tools, and CAD edge-coverage BDD steps
//! (`behavior/cam/cam_tools_and_cad_edge_coverage.feature`).
//!
//! Split cleanly into focused submodules:
//! - [`undercut_deburr_tools`]: blind T-slot entry-bore/rejection, explicit 3D edge deburr,
//!   fixture rapid bridging, CAD face avoid region, and specialty Fusion 360 tool import.
//! - [`rotary_stock_compose`]: simultaneous 4-axis spiral coverage, aligned fixed-box stock,
//!   multi-part STEP + rotated mesh composition, STEP-bounded axial-parallel rotary, and
//!   B-axis Y-cylinder rotary machining.

mod rotary_stock_compose;
mod undercut_deburr_tools;

use chip_math::DVec2;

use crate::registry::StepRegistry;

#[cfg(test)]
pub use rotary_stock_compose::{
    verify_b_axis_y_cylinder_rotary, verify_composed_multipart_toolpath_spans_both,
    verify_facing_covers_aligned_fixed_box_stock, verify_full_turn_box_spiral_multi_radial_passes,
    verify_partial_sector_spiral_window, verify_rotary2linear_step_angular_sector_report,
    verify_rotary2linear_step_u_window_report, verify_rotary2linear_step_window,
};
#[cfg(test)]
pub use undercut_deburr_tools::{
    verify_blind_slot_entry_bore, verify_blind_slot_entry_bore_and_multipass,
    verify_blind_slot_multipass, verify_blind_slot_rejection_error,
    verify_explicit_deburr_bore_and_open_chain, verify_fusion_coolant_modes,
    verify_fusion_zero_diameter_skipped, verify_parallel_3d_clears_cad_face_avoid_region,
    verify_rapid_fixture_routing_lifted_over_clamp, verify_single_specialty_fusion_cutter,
    verify_specialty_fusion_import,
};

/// Mutable per-scenario state slot on [`crate::world::BddWorld`] for
/// `cam_tools_and_cad_edge_coverage.feature`.
#[derive(Debug, Clone, Default)]
pub struct CamEdgeCoverageState {
    // Blind T-slot entry bore & multi-pass depth
    pub blind_slot_op_idx: Option<usize>,
    pub blind_slot_bore_center_xy: DVec2,
    pub blind_slot_bottom_z: f64,

    // Explicit 3D deburr on bore rim + open chain
    pub explicit_deburr_op_idx: Option<usize>,
    pub explicit_deburr_bore_center_xy: DVec2,
    pub explicit_deburr_bore_radius_mm: f64,
    pub explicit_deburr_open_chain_len_mm: f64,

    // Simultaneous 4-axis spiral coverage
    pub spiral_op_idx: Option<usize>,
    pub spiral_u_bounds: Option<(f64, f64)>,
    pub spiral_angle_bounds_deg: Option<(f64, f64)>,

    // Rapid fixture bridging over toe clamp
    pub fixture_bridge_op_idx: Option<usize>,
    pub clamp_top_z_wcs: f64,

    // CAD face avoid region
    pub avoid_boss_op_idx: Option<usize>,
    pub avoid_boss_xy_min: DVec2,
    pub avoid_boss_xy_max: DVec2,
    pub avoid_boss_tool_r: f64,

    // Aligned fixed-box stock with rotated/translated StockTransform
    pub fixed_stock_op_idx: Option<usize>,
    pub fixed_stock_expected_span_xy: (f64, f64),

    // Specialty Fusion 360 single-cutter expected diameter
    pub specialty_fusion_expected_diameter_mm: f64,

    // Multi-part STEP + rotated STL composition
    pub composed_op_idx: Option<usize>,
    pub composed_step_x_range: (f64, f64),
    pub composed_mesh_x_range: (f64, f64),

    // STEP face/edge selected-geometry axial-parallel rotary
    pub step_rotary_op_idx: Option<usize>,
    pub step_rotary_angle_bounds_deg: (f64, f64),
    pub step_rotary_u_bounds_mm: (f64, f64),

    // Y-axis relative cylindrical stock B-axis rotary
    pub y_rotary_op_idx: Option<usize>,
}

pub(super) fn register(reg: &mut StepRegistry) {
    undercut_deburr_tools::register(reg);
    rotary_stock_compose::register(reg);
}
