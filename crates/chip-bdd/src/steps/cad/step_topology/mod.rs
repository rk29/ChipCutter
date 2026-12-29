//! Modular `chip-cad` STEP surface, picking, topology expansion, measurement, transform, and
//! reload-warning BDD steps (`behavior/cad/step_surfaces_picking_and_topology.feature`):
//! - `builders.rs`: Parametric STEP builders for stepped holed cylinders, spherical domes, and nested SRRWT assemblies
//! - `surfaces.rs`: Freeform B-spline/spherical STEP, multi-hole planar plates, nested assemblies, and stepped holed cylinders
//! - `picking_expand.rs`: Single-filter 3D picking & single-rule topology selection expansion
//! - `measure_reload.rs`: Extended pair measurement, Y-up/mirror transforms, and missing-loop/ambiguous-face reload warnings

mod builders;
mod measure_reload;
mod picking_expand;
mod surfaces;

use std::collections::BTreeMap;

use chip_cad::{CadDocument, EdgeId, FaceId, OrientedEdgeUse};
use chip_math::{Aabb3, DVec3};
use chip_project::{CadReloadReport, ProjectDocument};

pub(super) use builders::wrap_step_brep;
#[cfg(test)]
pub use measure_reload::verify_mirrored_outward_orientation;
#[cfg(test)]
pub use measure_reload::{
    verify_copyable_measurement_readout, verify_extended_pair_metric,
    verify_reload_missing_loop_and_ambiguous_face_warnings, verify_reload_warning_change,
    verify_single_model_transform_action, verify_yup_and_mirrored_bounds,
};
pub(super) use measure_reload::{
    when_measure_extended_pair_targets, when_reload_revised_step_ambiguous_face_rematch,
    when_reload_revised_step_removed_edge_loop,
};
#[cfg(test)]
pub use picking_expand::{
    verify_filtered_3d_picks, verify_single_3d_pick, verify_single_topology_expansion,
    verify_topology_expansions,
};
#[cfg(test)]
pub use surfaces::{
    verify_curved_step_models, verify_multi_hole_planar_openings,
    verify_nested_assembly_body_aabbs, verify_single_curved_step_model,
    verify_stepped_holed_cylinder_area,
};

use crate::{
    driver::{DriverCadPickOutcome, DriverExtendedPairMeasureOutcome},
    registry::StepRegistry,
    steps::params::CadPickFilter,
};

/// Scenario state for `behavior/cad/step_surfaces_picking_and_topology.feature`.
#[derive(Debug, Clone, Default)]
pub struct StepTopologyP45State {
    // Freeform B-spline & spherical dome STEP
    pub freeform_step_bytes: Vec<u8>,
    pub freeform_expected_size_mm: [f64; 3],
    pub sphere_step_bytes: Vec<u8>,
    pub sphere_expected_size_mm: [f64; 3],
    pub imported_freeform: Option<CadDocument>,
    pub imported_sphere: Option<CadDocument>,

    // Multi-hole planar plate STEP
    pub multi_hole_step_bytes: Vec<u8>,
    pub multi_hole_plate_size_mm: [f64; 3],
    pub multi_hole_centers_r: Vec<(f64, f64, f64)>,
    pub imported_multi_hole: Option<CadDocument>,

    // Nested multi-level SRRWT STEP assembly
    pub nested_asm_bytes: Vec<u8>,
    pub nested_asm_expected_aabb: Option<Aabb3>,
    pub nested_asm_expected_body_aabbs: Vec<Aabb3>,
    pub imported_nested_asm: Option<CadDocument>,

    // Filtered 3D picking
    pub pick_results: BTreeMap<CadPickFilter, DriverCadPickOutcome>,
    pub expected_top_normal: DVec3,

    // Topology selection expansion
    pub topo_chain_start: Option<EdgeId>,
    pub topo_chain_end: Option<EdgeId>,
    pub topo_coplanar_seed: Option<FaceId>,
    pub topo_expected_coplanar_count: usize,
    pub topo_same_dia_seed: Option<FaceId>,
    pub topo_expected_same_dia_hole_count: usize,
    pub topo_coax_seed: Option<FaceId>,
    pub topo_open_chain_res: Option<Vec<OrientedEdgeUse>>,
    pub topo_coplanar_res: Vec<FaceId>,
    pub topo_same_dia_res: Vec<FaceId>,
    pub topo_coax_res: Vec<FaceId>,

    // Extended pair measurement & copyable readout
    pub ext_pair_active: bool,
    pub ext_pair_v1_edge: Option<EdgeId>,
    pub ext_pair_v1_hint: DVec3,
    pub ext_pair_v2_edge: Option<EdgeId>,
    pub ext_pair_v2_hint: DVec3,
    pub ext_pair_plane_face: Option<FaceId>,
    pub ext_pair_coax1: Option<FaceId>,
    pub ext_pair_coax2: Option<FaceId>,
    pub ext_pair_expected_v2v_mm: f64,
    pub ext_pair_expected_p2p_mm: f64,
    pub ext_pair_expected_radial_wall_mm: f64,
    pub ext_pair_outcome: Option<DriverExtendedPairMeasureOutcome>,

    // Y-up -> Z-up & mirror transforms
    pub yup_transformed_doc: Option<CadDocument>,
    pub mirrored_transformed_doc: Option<CadDocument>,

    // Missing edge loop & ambiguous face rematch warnings
    pub reload_warn_plate_size: [f64; 3],
    pub reload_warn_cb_r: f64,
    pub reload_warn_pilot_r: f64,
    pub reload_warn_cb_depth: f64,
    pub reload_warn_v1_bytes: Vec<u8>,
    pub reload_warn_base_project: Option<ProjectDocument>,
    pub reload_missing_loop_report: Option<CadReloadReport>,
    pub reload_missing_loop_project: Option<ProjectDocument>,
    pub reload_ambig_face_report: Option<CadReloadReport>,
    pub reload_ambig_face_project: Option<ProjectDocument>,

    // Stepped periodic cylinder with radial cutout window
    pub stepped_cyl_bytes: Vec<u8>,
    pub stepped_cyl_expected_size_mm: [f64; 3],
    pub stepped_cyl_expected_area_mm2: f64,
    pub imported_stepped_cyl: Option<CadDocument>,
}

pub(super) fn register(reg: &mut StepRegistry) {
    surfaces::register(reg);
    picking_expand::register(reg);
    measure_reload::register(reg);
}
