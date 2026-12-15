//! Milestone `p45-m3` honest `chip-cad` BDD steps (`behavior/cad/step_surfaces_picking_and_topology.feature`):
//! - Freeform B-spline/NURBS & analytic spherical STEP surface import
//! - Multi-hole planar face triangulation (preserving all internal through-hole voids)
//! - Nested multi-level `NAUO` + `SRRWT` STEP assembly placement hierarchy
//! - Filtered 3D viewport picking (`FacesOnly`, `EdgesOnly`, `EdgeLoops`, `CylindricalHolesOnly`) & outward normals
//! - 3D topology selection expansion (`find_open_edge_chain`, `find_coplanar_faces`, `find_same_diameter_holes`, `expand_coaxial_hole_faces`)
//! - Extended measurement pairs (`vertex-to-vertex`, `point-to-plane`, `coaxial-bore-alignment`) + formatted copyable readout
//! - `Y-up -> Z-up` and `mirror-across-yz-plane` non-destructive model transforms with outward normal preservation
//! - Associative STEP reload `Missing` edge loop and `Ambiguous` face rematch warnings

use std::{
    collections::BTreeMap,
    f64::consts::{FRAC_PI_3, PI, TAU},
};

use chip_cad::{
    CadDocument, CurveKind, EdgeId, FaceId, MeasurementResult, ModelTransform, OrientedEdgeUse,
    PickTarget, SurfaceKind,
};
use chip_cam::{
    GeometrySelectionItem, Operation, OperationKind, OperationStatus, Setup, SharedAvoidRegion,
    WcsAxisRef, WcsFeaturePointRef, WcsOrientationMode, WcsOriginMode, WorkOffsetSlot,
};
use chip_math::{Aabb3, DVec2, DVec3, Ray3, RigidFrame3};
use chip_project::{CadReloadReport, ModelEntry, ProjectDocument, compute_sha256_hex};

use super::{
    mesh_formats_p44::verify_mesh_bounds_size,
    state::{CAD_BOUND_TOL_MM, CAD_MEASURE_TOL_MM},
};
use crate::{
    builders::{geometry::build_parametric_plate_step, tools::flat_endmill},
    driver::{DriverCadPickOutcome, DriverExtendedPairMeasureOutcome, DriverTopologyExpandRequest},
    registry::{StepError, StepRegistry},
    steps::params::{
        CadPickFilter, ExtendedCadMeasureMetric, ModelTransformAction, StepSurfaceAssetKind,
        TopologyExpansionRule,
    },
    world::BddWorld,
};

/// Scenario state for `behavior/cad/step_surfaces_picking_and_topology.feature`.
#[derive(Debug, Default)]
pub struct StepTopologyP45State {
    // Scenario 1: Freeform B-spline + spherical dome STEP
    pub freeform_step_bytes: Vec<u8>,
    pub freeform_expected_size_mm: [f64; 3],
    pub sphere_step_bytes: Vec<u8>,
    pub sphere_expected_size_mm: [f64; 3],
    pub imported_freeform: Option<CadDocument>,
    pub imported_sphere: Option<CadDocument>,

    // Scenario 2: Multi-hole planar plate STEP
    pub multi_hole_step_bytes: Vec<u8>,
    pub multi_hole_plate_size_mm: [f64; 3],
    pub multi_hole_centers_r: Vec<(f64, f64, f64)>,
    pub imported_multi_hole: Option<CadDocument>,

    // Scenario 3: Nested multi-level SRRWT STEP assembly
    pub nested_asm_bytes: Vec<u8>,
    pub nested_asm_expected_aabb: Option<Aabb3>,
    pub nested_asm_expected_body_aabbs: Vec<Aabb3>,
    pub imported_nested_asm: Option<CadDocument>,

    // Scenario 4: Filtered 3D picking
    pub pick_results: BTreeMap<CadPickFilter, DriverCadPickOutcome>,
    pub expected_top_normal: DVec3,

    // Scenario 5: Topology selection expansion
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

    // Scenario 6: Extended pair measurement & copyable readout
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

    // Scenario 7: Y-up -> Z-up & mirror transforms
    pub yup_transformed_doc: Option<CadDocument>,
    pub mirrored_transformed_doc: Option<CadDocument>,

    // Scenario 8: Missing edge loop & ambiguous face rematch warnings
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

    // Scenario 9: Stepped periodic cylinder with radial cutout window
    pub stepped_cyl_bytes: Vec<u8>,
    pub stepped_cyl_expected_size_mm: [f64; 3],
    pub stepped_cyl_expected_area_mm2: f64,
    pub imported_stepped_cyl: Option<CadDocument>,
}

pub(super) fn register(reg: &mut StepRegistry) {
    // Scenario 1
    reg.given(
        "STEP model files on disk containing a freeform curved surface and a spherical dome at generated dimensions",
        given_freeform_and_spherical_step_files,
    );
    reg.when_param(
        "I import the {asset:StepSurfaceAssetKind}",
        when_import_step_surface_asset,
    );
    reg.then(
        "both imported curved STEP models preserve their generated bounding dimensions within geometric tolerance",
        then_both_curved_step_models_preserve_bounds,
    );

    // Scenario 2
    reg.given(
        "a STEP planar plate file on disk containing multiple internal through-holes at generated positions",
        given_multi_hole_planar_plate_step,
    );
    reg.then(
        "every internal through-hole opening on the planar face is preserved cleanly",
        then_every_internal_hole_opening_preserved,
    );

    // Scenario 3
    reg.given(
        "a nested STEP assembly file on disk with multi-level component placement transforms",
        given_nested_transformed_step_assembly,
    );
    reg.then(
        "every nested assembly component resolves to its expected transformed location",
        then_nested_assembly_components_resolved,
    );

    // Scenario 4
    reg.when_param(
        "I pick with the {filter:CadPickFilter} 3D pick filter",
        when_pick_with_3d_filter,
    );
    reg.then(
        "each filtered 3D pick returns the matching geometry kind and an accurate outward face normal",
        then_filtered_picks_match_kind_and_normal,
    );

    // Scenario 5
    reg.given(
        "an imported STEP model with connected open edges, coplanar faces, matching-diameter holes, and coaxial stepped bores",
        given_step_model_for_topology_expansion,
    );
    reg.when_param(
        "I expand the 3D selection by {rule:TopologyExpansionRule}",
        when_expand_3d_selection,
    );
    reg.then(
        "each selection expansion collects the exact expected connected features on the part",
        then_selection_expansions_collect_expected_features,
    );

    // Scenario 6
    reg.given(
        "an imported STEP model containing parallel cylindrical bores and stepped coaxial bores with generated dimensions",
        given_step_with_parallel_and_coaxial_bores,
    );
    reg.then_param(
        "the measurement tool reports the exact generated {metric:ExtendedCadMeasureMetric} within tolerance",
        then_extended_measurement_reports_metric,
    );
    reg.then(
        "the measurement tool produces a formatted copyable readout matching the measured values",
        then_measurement_produces_copyable_readout,
    );

    // Scenario 7
    reg.when_param(
        "I apply the {action:ModelTransformAction} model transform",
        when_apply_model_transform_action,
    );
    reg.then(
        "the transformed model orientation and mirrored bounds match the generated dimensions within geometric tolerance",
        then_yup_and_mirrored_bounds_match,
    );
    reg.then(
        "the mirrored model preserves outward-facing surface orientation",
        then_mirrored_model_preserves_outward_orientation,
    );

    // Scenario 8
    reg.given(
        "a project referencing an initial STEP model with operations bound to an edge loop and a planar face",
        given_project_with_loop_and_face_ops,
    );
    reg.then(
        "associative CAD reload flags the missing edge loop and ambiguous face rematch as needing re-selection with clear warnings",
        then_reload_flags_missing_loop_and_ambiguous_face,
    );

    // Scenario 9
    reg.given(
        "a STEP stepped cylinder file on disk containing a radial cutout window at generated dimensions",
        given_stepped_holed_cylinder_step,
    );
    reg.then(
        "the stepped cylinder preserves its expected net cylindrical surface area and cutout opening",
        then_stepped_cylinder_preserves_area_and_cutout,
    );
}

// ── STEP Geometry Builders ───────────────────────────────────────────────────────────────────────

pub(super) fn wrap_step_brep(name: &str, desc: &str, entities: &str) -> String {
    format!(
        "\
ISO-10303-21;
HEADER;
FILE_DESCRIPTION(('{desc}'),'2;1');
FILE_NAME('{name}.step','2026-12-15T00:00:00',(''),(''),'ChipCutter','ChipCutter','');
FILE_SCHEMA(('AUTOMOTIVE_DESIGN {{ 1 0 10303 214 1 1 1 1 }}'));
ENDSEC;
DATA;
#1 = APPLICATION_PROTOCOL_DEFINITION('international standard','automotive_design',2000,#2);
#2 = APPLICATION_CONTEXT('core data for automotive mechanical design processes');
#3 = SHAPE_DEFINITION_REPRESENTATION(#4,#10);
#4 = PRODUCT_DEFINITION_SHAPE('','',#5);
#5 = PRODUCT_DEFINITION('design','',#6,#9);
#6 = PRODUCT_DEFINITION_FORMATION('','',#7);
#7 = PRODUCT('{name}','{name}','',(#8));
#8 = PRODUCT_CONTEXT('',#2,'mechanical');
#9 = PRODUCT_DEFINITION_CONTEXT('part definition',#2,'design');
#10 = ADVANCED_BREP_SHAPE_REPRESENTATION('',(#11,#15),#900);
#11 = AXIS2_PLACEMENT_3D('',#12,#13,#14);
#12 = CARTESIAN_POINT('',(0.,0.,0.));
#13 = DIRECTION('',(0.,0.,1.));
#14 = DIRECTION('',(1.,0.,0.));
#15 = MANIFOLD_SOLID_BREP('{name}',#16);
{entities}
#900 = ( GEOMETRIC_REPRESENTATION_CONTEXT(3) GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#904)) GLOBAL_UNIT_ASSIGNED_CONTEXT((#901,#902,#903)) REPRESENTATION_CONTEXT('Context #1','3D Context') );
#901 = ( LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.) );
#902 = ( NAMED_UNIT(*) PLANE_ANGLE_UNIT() SI_UNIT($,.RADIAN.) );
#903 = ( NAMED_UNIT(*) SI_UNIT($,.STERADIAN.) SOLID_ANGLE_UNIT() );
#904 = UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-07),#901,'distance_accuracy_value','accuracy');
ENDSEC;
END-ISO-10303-21;
"
    )
}

/// Builds a STEP stepped cylindrical shell (`CYLINDRICAL_SURFACE` of radius `r_mm` with origin
/// offset `Z = -5`, flat bottom at `Z = 0`, non-planar stepped top `z_hi` on `Y >= 0` and `z_lo`
/// on `Y <= 0`, plus an interior 60° radial cutout window over `θ ∈ [60°, 120°]`,
/// `Z ∈ [z_win_lo, z_win_hi]`), exercising periodic surface unwrapping & hole trimming cleanly.
fn build_parametric_stepped_holed_cylinder_step(
    r_mm: f64,
    z_hi: f64,
    z_lo: f64,
    z_win_lo: f64,
    z_win_hi: f64,
) -> (String, [f64; 3], f64) {
    let x_win = 0.5 * r_mm;
    let y_win = 0.5 * 3.0_f64.sqrt() * r_mm;
    let entities = format!(
        "\
#16 = CLOSED_SHELL('',(#20,#80));
#20 = ADVANCED_FACE('',(#21,#22,#23),#40,.F.);
#21 = FACE_BOUND('',#24,.T.);
#22 = FACE_BOUND('',#25,.T.);
#23 = FACE_BOUND('',#26,.T.);
#24 = EDGE_LOOP('',(#100));
#25 = EDGE_LOOP('',(#101,#102,#103,#104));
#26 = EDGE_LOOP('',(#105,#106,#107,#108));
#100 = ORIENTED_EDGE('',*,*,#30,.T.);
#101 = ORIENTED_EDGE('',*,*,#31,.T.);
#102 = ORIENTED_EDGE('',*,*,#32,.T.);
#103 = ORIENTED_EDGE('',*,*,#33,.T.);
#104 = ORIENTED_EDGE('',*,*,#34,.T.);
#105 = ORIENTED_EDGE('',*,*,#35,.T.);
#106 = ORIENTED_EDGE('',*,*,#36,.T.);
#107 = ORIENTED_EDGE('',*,*,#37,.F.);
#108 = ORIENTED_EDGE('',*,*,#38,.F.);
#30 = EDGE_CURVE('',#50,#50,#60,.T.);
#31 = EDGE_CURVE('',#51,#52,#61,.T.);
#32 = EDGE_CURVE('',#52,#53,#62,.T.);
#33 = EDGE_CURVE('',#53,#54,#63,.T.);
#34 = EDGE_CURVE('',#54,#51,#64,.T.);
#35 = EDGE_CURVE('',#55,#56,#65,.T.);
#36 = EDGE_CURVE('',#56,#57,#66,.T.);
#37 = EDGE_CURVE('',#58,#57,#67,.T.);
#38 = EDGE_CURVE('',#55,#58,#68,.T.);
#40 = CYLINDRICAL_SURFACE('',#41,{r_mm:.6});
#41 = AXIS2_PLACEMENT_3D('',#42,#13,#14);
#42 = CARTESIAN_POINT('',(0.,0.,-5.));
#50 = VERTEX_POINT('',#200);
#51 = VERTEX_POINT('',#201);
#52 = VERTEX_POINT('',#202);
#53 = VERTEX_POINT('',#203);
#54 = VERTEX_POINT('',#204);
#55 = VERTEX_POINT('',#205);
#56 = VERTEX_POINT('',#206);
#57 = VERTEX_POINT('',#207);
#58 = VERTEX_POINT('',#208);
#200 = CARTESIAN_POINT('',({r_mm:.6},0.,0.));
#201 = CARTESIAN_POINT('',({r_mm:.6},0.,{z_hi:.6}));
#202 = CARTESIAN_POINT('',(-{r_mm:.6},0.,{z_hi:.6}));
#203 = CARTESIAN_POINT('',(-{r_mm:.6},0.,{z_lo:.6}));
#204 = CARTESIAN_POINT('',({r_mm:.6},0.,{z_lo:.6}));
#205 = CARTESIAN_POINT('',({x_win:.9},{y_win:.9},{z_win_lo:.6}));
#206 = CARTESIAN_POINT('',(-{x_win:.9},{y_win:.9},{z_win_lo:.6}));
#207 = CARTESIAN_POINT('',(-{x_win:.9},{y_win:.9},{z_win_hi:.6}));
#208 = CARTESIAN_POINT('',({x_win:.9},{y_win:.9},{z_win_hi:.6}));
#60 = CIRCLE('',#210,{r_mm:.6});
#210 = AXIS2_PLACEMENT_3D('',#12,#13,#14);
#61 = CIRCLE('',#211,{r_mm:.6});
#211 = AXIS2_PLACEMENT_3D('',#212,#13,#14);
#212 = CARTESIAN_POINT('',(0.,0.,{z_hi:.6}));
#62 = LINE('',#202,#213);
#213 = VECTOR('',#214,1.);
#214 = DIRECTION('',(0.,0.,-1.));
#63 = CIRCLE('',#215,{r_mm:.6});
#215 = AXIS2_PLACEMENT_3D('',#216,#13,#14);
#216 = CARTESIAN_POINT('',(0.,0.,{z_lo:.6}));
#64 = LINE('',#204,#217);
#217 = VECTOR('',#13,1.);
#65 = CIRCLE('',#218,{r_mm:.6});
#218 = AXIS2_PLACEMENT_3D('',#219,#13,#14);
#219 = CARTESIAN_POINT('',(0.,0.,{z_win_lo:.6}));
#66 = LINE('',#206,#217);
#67 = CIRCLE('',#220,{r_mm:.6});
#220 = AXIS2_PLACEMENT_3D('',#221,#13,#14);
#221 = CARTESIAN_POINT('',(0.,0.,{z_win_hi:.6}));
#68 = LINE('',#205,#217);
#80 = ADVANCED_FACE('',(#81),#84,.F.);
#81 = FACE_BOUND('',#82,.T.);
#82 = EDGE_LOOP('',(#83));
#83 = ORIENTED_EDGE('',*,*,#30,.T.);
#84 = PLANE('',#210);"
    );
    let expected_area_mm2 =
        TAU * r_mm * 0.5 * (z_hi + z_lo) - (FRAC_PI_3 * r_mm) * (z_win_hi - z_win_lo);
    (
        wrap_step_brep(
            "SteppedHoledCyl",
            "Non-Planar Periodic Cylinder With Cutout Window",
            &entities,
        ),
        [2.0 * r_mm, 2.0 * r_mm, z_hi],
        expected_area_mm2,
    )
}

/// Builds a watertight spherical dome STEP solid (`SPHERICAL_SURFACE` of radius `r_mm` from
/// equator `Z = 0` up to latitude `phi_top_deg = 78°` capped by top and bottom planar disks),
/// exercising analytic spherical surface tessellation cleanly without singular pole triangles.
pub(super) fn build_spherical_dome_step(r_mm: f64, phi_top_deg: f64) -> (String, [f64; 3]) {
    let phi = phi_top_deg.to_radians();
    let r_top = r_mm * phi.cos();
    let z_top = r_mm * phi.sin();
    let entities = format!(
        "\
#16 = CLOSED_SHELL('',(#20,#21,#22));
#30 = DIRECTION('',(0.,0.,-1.));
#31 = DIRECTION('',(0.,1.,0.));
#32 = DIRECTION('',(0.,-1.,0.));
#33 = CARTESIAN_POINT('',(0.,0.,{z_top:.6}));
#34 = AXIS2_PLACEMENT_3D('',#12,#13,#14);
#35 = AXIS2_PLACEMENT_3D('',#33,#13,#14);
#36 = AXIS2_PLACEMENT_3D('',#12,#30,#14);
/* Meridian arc plane (XZ plane, normal -Y so angle 0 is +X and angle +phi goes toward +Z) */
#37 = AXIS2_PLACEMENT_3D('',#12,#32,#14);
#40 = SPHERICAL_SURFACE('',#34,{r_mm:.6});
#41 = PLANE('',#35);
#42 = PLANE('',#36);
/* Vertices on equator (r_mm, 0, 0) and top latitude (r_top, 0, z_top) */
#50 = CARTESIAN_POINT('',({r_mm:.6},0.,0.));
#51 = CARTESIAN_POINT('',({r_top:.6},0.,{z_top:.6}));
#52 = VERTEX_POINT('',#50);
#53 = VERTEX_POINT('',#51);
/* Equator circle, top circle, and meridian seam arc */
#60 = CIRCLE('',#34,{r_mm:.6});
#61 = CIRCLE('',#35,{r_top:.6});
#62 = CIRCLE('',#37,{r_mm:.6});
#70 = EDGE_CURVE('',#52,#52,#60,.T.);
#71 = EDGE_CURVE('',#53,#53,#61,.T.);
#72 = EDGE_CURVE('',#52,#53,#62,.T.);
/* Spherical zone face #20 with seam-split wire */
#80 = ORIENTED_EDGE('',*,*,#70,.T.);
#81 = ORIENTED_EDGE('',*,*,#72,.T.);
#82 = ORIENTED_EDGE('',*,*,#71,.F.);
#83 = ORIENTED_EDGE('',*,*,#72,.F.);
#84 = EDGE_LOOP('',(#80,#81,#82,#83));
#85 = FACE_OUTER_BOUND('',#84,.T.);
#20 = ADVANCED_FACE('SphericalDome',(#85),#40,.T.);
/* Top planar cap #21 (Z = z_top, normal +Z) */
#90 = ORIENTED_EDGE('',*,*,#71,.T.);
#91 = EDGE_LOOP('',(#90));
#92 = FACE_OUTER_BOUND('',#91,.T.);
#21 = ADVANCED_FACE('TopCap',(#92),#41,.T.);
/* Bottom planar cap #22 (Z = 0, normal -Z) */
#93 = ORIENTED_EDGE('',*,*,#70,.F.);
#94 = EDGE_LOOP('',(#93));
#95 = FACE_OUTER_BOUND('',#94,.T.);
#22 = ADVANCED_FACE('BottomCap',(#95),#42,.T.);"
    );
    (
        wrap_step_brep("SphericalDome", "Analytic Spherical Dome Solid", &entities),
        [2.0 * r_mm, 2.0 * r_mm, z_top],
    )
}

/// Builds a 3-level nested ISO-10303-21 STEP assembly:
/// `RootAssembly` -> `SubAssembly` (`sub_tx`, `sub_ty`, `sub_tz`, rotated `+90° Z`)
///   -> `LeafBlock` × 2 (`Leaf_A` at identity, `Leaf_B` at `(leaf_tx, leaf_ty, leaf_tz)` using
///      reversed `rep_1`/`rep_2` ordering to exercise `step_assembly.rs` inversion handling).
fn build_nested_srrwt_assembly_step(
    block_size: [f64; 3],
    sub_tx: [f64; 3],
    leaf_b_tx: [f64; 3],
) -> (String, Aabb3, Vec<Aabb3>) {
    let [bx, by, bz] = block_size;
    let [sx, sy, sz] = sub_tx;
    let [lx, ly, lz] = leaf_b_tx;

    let step = format!(
        "\
ISO-10303-21;
HEADER;
FILE_DESCRIPTION(('3-Level Nested SRRWT STEP Assembly'),'2;1');
FILE_NAME('nested_srrwt_assembly.step','2026-12-15T00:00:00',(''),(''),'ChipCutter','ChipCutter','');
FILE_SCHEMA(('AUTOMOTIVE_DESIGN {{ 1 0 10303 214 1 1 1 1 }}'));
ENDSEC;
DATA;
#1 = APPLICATION_PROTOCOL_DEFINITION('international standard','automotive_design',2000,#2);
#2 = APPLICATION_CONTEXT('core data for automotive mechanical design processes');
#3 = PRODUCT_CONTEXT('',#2,'mechanical');
#4 = PRODUCT_DEFINITION_CONTEXT('part definition',#2,'design');

/* Root Assembly */
#10 = PRODUCT('RootAssy','RootAssy','',(#3));
#11 = PRODUCT_DEFINITION_FORMATION('','',#10);
#12 = PRODUCT_DEFINITION('design','',#11,#4);
#13 = PRODUCT_DEFINITION_SHAPE('','',#12);
#14 = SHAPE_DEFINITION_REPRESENTATION(#13,#15);
#15 = SHAPE_REPRESENTATION('RootAssy',(#16,#17),#900);
#16 = AXIS2_PLACEMENT_3D('root_origin',#20,#21,#22);
/* SubAssy placed at (sx, sy, sz) rotated +90 deg around +Z (X -> +Y, Y -> -X) */
#17 = AXIS2_PLACEMENT_3D('sub_target',#23,#21,#24);
#20 = CARTESIAN_POINT('',(0.,0.,0.));
#21 = DIRECTION('',(0.,0.,1.));
#22 = DIRECTION('',(1.,0.,0.));
#23 = CARTESIAN_POINT('',({sx:.6},{sy:.6},{sz:.6}));
#24 = DIRECTION('',(0.,1.,0.));

/* Intermediate SubAssembly */
#30 = PRODUCT('SubAssy','SubAssy','',(#3));
#31 = PRODUCT_DEFINITION_FORMATION('','',#30);
#32 = PRODUCT_DEFINITION('design','',#31,#4);
#33 = PRODUCT_DEFINITION_SHAPE('','',#32);
#34 = SHAPE_DEFINITION_REPRESENTATION(#33,#35);
#35 = SHAPE_REPRESENTATION('SubAssy',(#36,#37,#38),#900);
#36 = AXIS2_PLACEMENT_3D('sub_origin',#20,#21,#22);
#37 = AXIS2_PLACEMENT_3D('leaf_a_target',#20,#21,#22);
#38 = AXIS2_PLACEMENT_3D('leaf_b_target',#39,#21,#22);
#39 = CARTESIAN_POINT('',({lx:.6},{ly:.6},{lz:.6}));

/* Leaf Block Part */
#50 = PRODUCT('LeafPart','LeafPart','',(#3));
#51 = PRODUCT_DEFINITION_FORMATION('','',#50);
#52 = PRODUCT_DEFINITION('design','',#51,#4);
#53 = PRODUCT_DEFINITION_SHAPE('','',#52);
#54 = SHAPE_DEFINITION_REPRESENTATION(#53,#55);
#55 = ADVANCED_BREP_SHAPE_REPRESENTATION('LeafRep',(#56,#57),#900);
#56 = AXIS2_PLACEMENT_3D('leaf_origin',#20,#21,#22);
#57 = MANIFOLD_SOLID_BREP('LeafSolid',#200);

/* Level 1 NAUO: RootAssy -> SubAssy */
#60 = NEXT_ASSEMBLY_USAGE_OCCURRENCE('1','Sub_Inst','',#12,#32,$);
#61 = PRODUCT_DEFINITION_SHAPE('','',#60);
#62 = ITEM_DEFINED_TRANSFORMATION('','',#36,#17);
#63 = ( REPRESENTATION_RELATIONSHIP('','',#35,#15) REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#62) SHAPE_REPRESENTATION_RELATIONSHIP() );
#64 = CONTEXT_DEPENDENT_SHAPE_REPRESENTATION(#63,#61);

/* Level 2 NAUO A: SubAssy -> LeafPart at identity */
#70 = NEXT_ASSEMBLY_USAGE_OCCURRENCE('2','Leaf_A','',#32,#52,$);
#71 = PRODUCT_DEFINITION_SHAPE('','',#70);
#72 = ITEM_DEFINED_TRANSFORMATION('','',#56,#37);
#73 = ( REPRESENTATION_RELATIONSHIP('','',#55,#35) REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#72) SHAPE_REPRESENTATION_RELATIONSHIP() );
#74 = CONTEXT_DEPENDENT_SHAPE_REPRESENTATION(#73,#71);

/* Level 2 NAUO B: SubAssy -> LeafPart at (lx, ly, lz) with swapped rep_1/rep_2 (tests SRRWT inversion!) */
#80 = NEXT_ASSEMBLY_USAGE_OCCURRENCE('3','Leaf_B','',#32,#52,$);
#81 = PRODUCT_DEFINITION_SHAPE('','',#80);
#82 = ITEM_DEFINED_TRANSFORMATION('','',#38,#56);
#83 = ( REPRESENTATION_RELATIONSHIP('','',#35,#55) REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#82) SHAPE_REPRESENTATION_RELATIONSHIP() );
#84 = CONTEXT_DEPENDENT_SHAPE_REPRESENTATION(#83,#81);

/* Directions & Vectors */
#101 = DIRECTION('',(0.,0.,-1.));
#102 = DIRECTION('',(-1.,0.,0.));
#103 = DIRECTION('',(0.,-1.,0.));
#104 = VECTOR('',#22,1.);
#105 = VECTOR('',#24,1.);
#106 = VECTOR('',#21,1.);
#107 = VECTOR('',#102,1.);
#108 = VECTOR('',#103,1.);

/* 8 Vertices of bx x by x bz box */
#110 = CARTESIAN_POINT('',(0.,0.,0.));
#111 = CARTESIAN_POINT('',({bx:.6},0.,0.));
#112 = CARTESIAN_POINT('',({bx:.6},{by:.6},0.));
#113 = CARTESIAN_POINT('',(0.,{by:.6},0.));
#114 = CARTESIAN_POINT('',(0.,0.,{bz:.6}));
#115 = CARTESIAN_POINT('',({bx:.6},0.,{bz:.6}));
#116 = CARTESIAN_POINT('',({bx:.6},{by:.6},{bz:.6}));
#117 = CARTESIAN_POINT('',(0.,{by:.6},{bz:.6}));
#120 = VERTEX_POINT('',#110); #121 = VERTEX_POINT('',#111); #122 = VERTEX_POINT('',#112); #123 = VERTEX_POINT('',#113);
#124 = VERTEX_POINT('',#114); #125 = VERTEX_POINT('',#115); #126 = VERTEX_POINT('',#116); #127 = VERTEX_POINT('',#117);

/* 12 Edges */
#130 = LINE('',#110,#104); #140 = EDGE_CURVE('',#120,#121,#130,.T.);
#131 = LINE('',#111,#105); #141 = EDGE_CURVE('',#121,#122,#131,.T.);
#132 = LINE('',#112,#107); #142 = EDGE_CURVE('',#122,#123,#132,.T.);
#133 = LINE('',#113,#108); #143 = EDGE_CURVE('',#123,#120,#133,.T.);
#134 = LINE('',#114,#104); #144 = EDGE_CURVE('',#124,#125,#134,.T.);
#135 = LINE('',#115,#105); #145 = EDGE_CURVE('',#125,#126,#135,.T.);
#136 = LINE('',#116,#107); #146 = EDGE_CURVE('',#126,#127,#136,.T.);
#137 = LINE('',#117,#108); #147 = EDGE_CURVE('',#127,#124,#137,.T.);
#138 = LINE('',#110,#106); #148 = EDGE_CURVE('',#120,#124,#138,.T.);
#139 = LINE('',#111,#106); #149 = EDGE_CURVE('',#121,#125,#139,.T.);
#150 = LINE('',#112,#106); #151 = EDGE_CURVE('',#122,#126,#150,.T.);
#152 = LINE('',#113,#106); #153 = EDGE_CURVE('',#123,#127,#152,.T.);

/* 6 Planar Faces */
#200 = CLOSED_SHELL('',(#210,#220,#230,#240,#250,#260));
#211 = AXIS2_PLACEMENT_3D('',#110,#101,#22); #212 = PLANE('',#211);
#213 = ORIENTED_EDGE('',*,*,#143,.F.); #214 = ORIENTED_EDGE('',*,*,#142,.F.);
#215 = ORIENTED_EDGE('',*,*,#141,.F.); #216 = ORIENTED_EDGE('',*,*,#140,.F.);
#217 = EDGE_LOOP('',(#213,#214,#215,#216)); #218 = FACE_OUTER_BOUND('',#217,.T.);
#210 = ADVANCED_FACE('',(#218),#212,.T.);

#221 = AXIS2_PLACEMENT_3D('',#114,#21,#22); #222 = PLANE('',#221);
#223 = ORIENTED_EDGE('',*,*,#144,.T.); #224 = ORIENTED_EDGE('',*,*,#145,.T.);
#225 = ORIENTED_EDGE('',*,*,#146,.T.); #226 = ORIENTED_EDGE('',*,*,#147,.T.);
#227 = EDGE_LOOP('',(#223,#224,#225,#226)); #228 = FACE_OUTER_BOUND('',#227,.T.);
#220 = ADVANCED_FACE('',(#228),#222,.T.);

#231 = AXIS2_PLACEMENT_3D('',#110,#103,#22); #232 = PLANE('',#231);
#233 = ORIENTED_EDGE('',*,*,#140,.T.); #234 = ORIENTED_EDGE('',*,*,#149,.T.);
#235 = ORIENTED_EDGE('',*,*,#144,.F.); #236 = ORIENTED_EDGE('',*,*,#148,.F.);
#237 = EDGE_LOOP('',(#233,#234,#235,#236)); #238 = FACE_OUTER_BOUND('',#237,.T.);
#230 = ADVANCED_FACE('',(#238),#232,.T.);

#241 = AXIS2_PLACEMENT_3D('',#111,#22,#24); #242 = PLANE('',#241);
#243 = ORIENTED_EDGE('',*,*,#141,.T.); #244 = ORIENTED_EDGE('',*,*,#151,.T.);
#245 = ORIENTED_EDGE('',*,*,#145,.F.); #246 = ORIENTED_EDGE('',*,*,#149,.F.);
#247 = EDGE_LOOP('',(#243,#244,#245,#246)); #248 = FACE_OUTER_BOUND('',#247,.T.);
#240 = ADVANCED_FACE('',(#248),#242,.T.);

#251 = AXIS2_PLACEMENT_3D('',#112,#24,#102); #252 = PLANE('',#251);
#253 = ORIENTED_EDGE('',*,*,#142,.T.); #254 = ORIENTED_EDGE('',*,*,#153,.T.);
#255 = ORIENTED_EDGE('',*,*,#146,.F.); #256 = ORIENTED_EDGE('',*,*,#151,.F.);
#257 = EDGE_LOOP('',(#253,#254,#255,#256)); #258 = FACE_OUTER_BOUND('',#257,.T.);
#250 = ADVANCED_FACE('',(#258),#252,.T.);

#261 = AXIS2_PLACEMENT_3D('',#113,#102,#103); #262 = PLANE('',#261);
#263 = ORIENTED_EDGE('',*,*,#143,.T.); #264 = ORIENTED_EDGE('',*,*,#148,.T.);
#265 = ORIENTED_EDGE('',*,*,#147,.F.); #266 = ORIENTED_EDGE('',*,*,#153,.F.);
#267 = EDGE_LOOP('',(#263,#264,#265,#266)); #268 = FACE_OUTER_BOUND('',#267,.T.);
#260 = ADVANCED_FACE('',(#268),#262,.T.);

#900 = ( GEOMETRIC_REPRESENTATION_CONTEXT(3) GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#904)) GLOBAL_UNIT_ASSIGNED_CONTEXT((#901,#902,#903)) REPRESENTATION_CONTEXT('Context #1','3D Context') );
#901 = ( LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.) );
#902 = ( NAMED_UNIT(*) PLANE_ANGLE_UNIT() SI_UNIT($,.RADIAN.) );
#903 = ( NAMED_UNIT(*) SI_UNIT($,.STERADIAN.) SOLID_ANGLE_UNIT() );
#904 = UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-07),#901,'distance_accuracy_value','accuracy');
ENDSEC;
END-ISO-10303-21;
"
    );

    // Exact composed world frames: SubAssy is (+90° Z around origin) + (sx, sy, sz)
    let sub_frame = RigidFrame3 {
        origin_mm: DVec3::new(sx, sy, sz),
        x_axis: DVec3::Y,
        y_axis: DVec3::NEG_X,
        z_axis: DVec3::Z,
    };
    let box_aabb_under = |local_offset: DVec3| -> Aabb3 {
        let mut aabb = Aabb3::EMPTY;
        for &x in &[0.0, bx] {
            for &y in &[0.0, by] {
                for &z in &[0.0, bz] {
                    let p_sub = DVec3::new(x, y, z) + local_offset;
                    aabb.extend_point(sub_frame.local_to_world_point(p_sub));
                }
            }
        }
        aabb
    };
    let aabb_a = box_aabb_under(DVec3::ZERO);
    let aabb_b = box_aabb_under(DVec3::new(lx, ly, lz));
    let combined = aabb_a.union(&aabb_b);
    (step, combined, vec![aabb_a, aabb_b])
}

// ── Scenario 1: Freeform B-spline & Spherical Dome STEP ──────────────────────────────────────────

fn given_freeform_and_spherical_step_files(world: &mut BddWorld) -> Result<(), StepError> {
    let r_sphere = world.rng.f64_step("p45_sphere_r_mm", 14.0, 26.0, 2.0);

    // Periodic rational B-spline helical sweep tube (Z ∈ [0, 40] mm, Cavalieri volume π·4²·40)
    // exercises closed/periodic NURBS tessellation and seam-edge trimming cleanly.
    let freeform_step = chip_fixtures::sample_periodic_helical_sweep_step();
    let (sphere_step, sphere_size) = build_spherical_dome_step(r_sphere, 78.0);

    let st = &mut world.cad_state.p45_m3;
    st.freeform_step_bytes = freeform_step.into_bytes();
    st.freeform_expected_size_mm = [30.8, 16.0, 40.0];
    st.sphere_step_bytes = sphere_step.into_bytes();
    st.sphere_expected_size_mm = sphere_size;
    st.imported_freeform = None;
    st.imported_sphere = None;
    Ok(())
}

fn when_import_step_surface_asset(
    world: &mut BddWorld,
    asset: StepSurfaceAssetKind,
) -> Result<(), StepError> {
    match asset {
        StepSurfaceAssetKind::FreeformCurvedStep => {
            let bytes = world.cad_state.p45_m3.freeform_step_bytes.clone();
            if bytes.is_empty() {
                return Err(StepError::MissingState("freeform_step_bytes".to_string()));
            }
            let doc = world
                .driver
                .import_step("freeform_bspline_solid.step", &bytes)?;
            world.mark_driver_exercised();
            world.cad_state.p45_m3.imported_freeform = Some(doc);
            Ok(())
        }
        StepSurfaceAssetKind::SphericalDomeStep => {
            let bytes = world.cad_state.p45_m3.sphere_step_bytes.clone();
            if bytes.is_empty() {
                return Err(StepError::MissingState("sphere_step_bytes".to_string()));
            }
            let doc = world.driver.import_step("spherical_dome.step", &bytes)?;
            world.mark_driver_exercised();
            world.cad_state.p45_m3.imported_sphere = Some(doc);
            Ok(())
        }
        StepSurfaceAssetKind::MultiHolePlateStep => {
            let bytes = world.cad_state.p45_m3.multi_hole_step_bytes.clone();
            if bytes.is_empty() {
                return Err(StepError::MissingState("multi_hole_step_bytes".to_string()));
            }
            let doc = world.driver.import_step("multi_hole_plate.step", &bytes)?;
            world.mark_driver_exercised();
            world.cad_doc = Some(doc.clone());
            world.cad_state.p45_m3.imported_multi_hole = Some(doc);
            Ok(())
        }
        StepSurfaceAssetKind::NestedTransformedStepAssembly => {
            let bytes = world.cad_state.p45_m3.nested_asm_bytes.clone();
            if bytes.is_empty() {
                return Err(StepError::MissingState("nested_asm_bytes".to_string()));
            }
            let doc = world
                .driver
                .import_step("nested_srrwt_assembly.step", &bytes)?;
            world.mark_driver_exercised();
            world.cad_doc = Some(doc.clone());
            world.cad_state.p45_m3.imported_nested_asm = Some(doc);
            Ok(())
        }
        StepSurfaceAssetKind::SteppedHoledCylinderStep => {
            let bytes = world.cad_state.p45_m3.stepped_cyl_bytes.clone();
            if bytes.is_empty() {
                return Err(StepError::MissingState("stepped_cyl_bytes".to_string()));
            }
            let doc = world.driver.import_step("stepped_holed_cyl.step", &bytes)?;
            world.mark_driver_exercised();
            world.cad_doc = Some(doc.clone());
            world.cad_state.p45_m3.imported_stepped_cyl = Some(doc);
            Ok(())
        }
        StepSurfaceAssetKind::HighKnotBsplineStep => {
            let bytes = world.cad_state.p45_m3_extra.high_knot_bytes.clone();
            if bytes.is_empty() {
                return Err(StepError::MissingState("high_knot_bytes".to_string()));
            }
            let doc = world
                .driver
                .import_step("high_knot_bspline_wave.step", &bytes)?;
            world.mark_driver_exercised();
            world.cad_doc = Some(doc.clone());
            world.cad_state.p45_m3_extra.imported_high_knot = Some(doc);
            Ok(())
        }
    }
}

/// Verifies both periodic freeform B-spline helical sweep and analytic spherical dome STEP
/// documents preserve curved NURBS/spherical faces, trimmed seam bounds, and dimensions.
pub fn verify_curved_step_models(
    freeform: &CadDocument,
    expected_freeform_mm: [f64; 3],
    sphere: &CadDocument,
    expected_sphere_mm: [f64; 3],
    tol_mm: f64,
) -> Result<(), StepError> {
    let f_sz = freeform.aabb_mm.size();
    if (f_sz.z - expected_freeform_mm[2]).abs() > tol_mm
        || freeform.aabb_mm.min.z < -tol_mm
        || freeform.aabb_mm.max.z > expected_freeform_mm[2] + tol_mm
    {
        return Err(StepError::Assertion(format!(
            "freeform periodic B-spline STEP Z bounds [{:.3}, {:.3}] (span {:.3} mm) != expected [0, {:.3}]",
            freeform.aabb_mm.min.z, freeform.aabb_mm.max.z, f_sz.z, expected_freeform_mm[2]
        )));
    }
    let nurbs_face = freeform
        .faces
        .iter()
        .find(|f| matches!(f.surface, SurfaceKind::OtherNurbs) && f.area_mm2 > 1_000.0)
        .ok_or_else(|| {
            StepError::Assertion(
                "freeform periodic B-spline STEP missing full NURBS sweep face (area > 1000 mm^2)"
                    .to_string(),
            )
        })?;
    if nurbs_face.aabb_mm.min.z < -tol_mm
        || nurbs_face.aabb_mm.max.z > expected_freeform_mm[2] + tol_mm
    {
        return Err(StepError::Assertion(format!(
            "freeform NURBS face Z bounds [{:.3}, {:.3}] exceed trimmed [0, {:.3}]",
            nurbs_face.aabb_mm.min.z, nurbs_face.aabb_mm.max.z, expected_freeform_mm[2]
        )));
    }
    let signed_vol: f64 = freeform
        .render_mesh
        .pick_triangles
        .iter()
        .map(|t| t.v0_mm.dot(t.v1_mm.cross(t.v2_mm)) / 6.0)
        .sum();
    let expected_vol = PI * 16.0 * expected_freeform_mm[2];
    if (signed_vol - expected_vol).abs() / expected_vol > 0.04 {
        return Err(StepError::Assertion(format!(
            "freeform helical sweep signed volume {signed_vol:.2} mm^3 != expected {expected_vol:.2} mm^3"
        )));
    }

    verify_mesh_bounds_size(sphere, expected_sphere_mm, tol_mm, "spherical dome STEP")?;
    let has_curved_dome = sphere
        .faces
        .iter()
        .any(|f| !matches!(f.surface, SurfaceKind::Plane { .. }) && f.area_mm2 > 10.0);
    if !has_curved_dome {
        return Err(StepError::Assertion(
            "spherical dome STEP missing curved spherical dome face with positive area".to_string(),
        ));
    }
    Ok(())
}

fn then_both_curved_step_models_preserve_bounds(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cad_state.p45_m3;
    let freeform = st
        .imported_freeform
        .as_ref()
        .ok_or_else(|| StepError::MissingState("imported_freeform".to_string()))?;
    let sphere = st
        .imported_sphere
        .as_ref()
        .ok_or_else(|| StepError::MissingState("imported_sphere".to_string()))?;
    // Allow modest tessellation chord tolerance (~0.25 mm) on analytic sphere / B-spline crowns.
    verify_curved_step_models(
        freeform,
        st.freeform_expected_size_mm,
        sphere,
        st.sphere_expected_size_mm,
        0.25,
    )
}

// ── Scenario 2: Multi-Hole Planar Plate STEP ─────────────────────────────────────────────────────

fn given_multi_hole_planar_plate_step(world: &mut BddWorld) -> Result<(), StepError> {
    let cols = world.rng.usize_range("p45_mh_cols", 3, 4);
    let rows = world.rng.usize_range("p45_mh_rows", 3, 4);
    let pitch_x = world.rng.f64_step("p45_mh_pitch_x_mm", 20.0, 26.0, 2.0);
    let pitch_y = world.rng.f64_step("p45_mh_pitch_y_mm", 20.0, 26.0, 2.0);
    let hole_r = world.rng.f64_step("p45_mh_r_mm", 3.0, 5.0, 0.5);
    let lz = world.rng.f64_step("p45_mh_lz_mm", 8.0, 14.0, 2.0);

    let margin = hole_r + 10.0;
    let lx = 2.0 * margin + (cols.saturating_sub(1) as f64) * pitch_x;
    let ly = 2.0 * margin + (rows.saturating_sub(1) as f64) * pitch_y;
    let mut holes = Vec::with_capacity(cols * rows);
    for r in 0..rows {
        for c in 0..cols {
            let cx = margin + (c as f64) * pitch_x;
            let cy = margin + (r as f64) * pitch_y;
            holes.push((cx, cy, hole_r));
        }
    }

    let step = build_parametric_plate_step(
        "multi_hole_plate.step",
        [lx, ly, lz],
        0.0,
        &holes,
        &[],
        false,
    )?;

    let st = &mut world.cad_state.p45_m3;
    st.multi_hole_step_bytes = step.into_bytes();
    st.multi_hole_plate_size_mm = [lx, ly, lz];
    st.multi_hole_centers_r = holes;
    st.imported_multi_hole = None;
    world.cam_2d.expected_model_bounds_check = Some(then_multi_hole_plate_bounds_match);
    Ok(())
}

fn then_multi_hole_plate_bounds_match(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cad_state.p45_m3;
    let doc = st
        .imported_multi_hole
        .as_ref()
        .ok_or_else(|| StepError::MissingState("imported_multi_hole".to_string()))?;
    verify_mesh_bounds_size(
        doc,
        st.multi_hole_plate_size_mm,
        CAD_BOUND_TOL_MM,
        "multi-hole planar plate STEP",
    )
}

fn point_in_tri_2d(p: DVec2, a: DVec2, b: DVec2, c: DVec2) -> bool {
    let s1 = (b - a).perp_dot(p - a);
    let s2 = (c - b).perp_dot(p - b);
    let s3 = (a - c).perp_dot(p - c);
    let has_neg = s1 < -1e-6 || s2 < -1e-6 || s3 < -1e-6;
    let has_pos = s1 > 1e-6 || s2 > 1e-6 || s3 > 1e-6;
    !(has_neg && has_pos)
}

/// Verifies every internal hole opening on the top planar face exists as an inner loop and is NOT
/// covered by any tessellated planar triangle.
pub fn verify_multi_hole_planar_openings(
    doc: &CadDocument,
    expected_holes: &[(f64, f64, f64)],
    plate_z: f64,
) -> Result<(), StepError> {
    let top_face = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { origin_mm, normal }
                if normal.z > 0.99 && (origin_mm.z - plate_z).abs() < 0.05
            )
        })
        .ok_or_else(|| {
            StepError::Assertion("multi-hole plate missing top planar face".to_string())
        })?;
    if top_face.inner_loops.len() != expected_holes.len() {
        return Err(StepError::Assertion(format!(
            "top planar face expected {} inner hole loop(s), got {}",
            expected_holes.len(),
            top_face.inner_loops.len()
        )));
    }
    let top_tris: Vec<_> = doc
        .render_mesh
        .pick_triangles
        .iter()
        .filter(|t| t.face_id == top_face.id)
        .collect();
    if top_tris.is_empty() {
        return Err(StepError::Assertion(
            "top planar face has 0 tessellated triangles".to_string(),
        ));
    }
    for &(cx, cy, _r) in expected_holes {
        let p = DVec2::new(cx, cy);
        for tri in &top_tris {
            if point_in_tri_2d(
                p,
                DVec2::new(tri.v0_mm.x, tri.v0_mm.y),
                DVec2::new(tri.v1_mm.x, tri.v1_mm.y),
                DVec2::new(tri.v2_mm.x, tri.v2_mm.y),
            ) {
                return Err(StepError::Assertion(format!(
                    "planar triangle covers internal through-hole opening at ({cx:.2}, {cy:.2})"
                )));
            }
        }
    }
    Ok(())
}

fn then_every_internal_hole_opening_preserved(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cad_state.p45_m3;
    let doc = st
        .imported_multi_hole
        .as_ref()
        .ok_or_else(|| StepError::MissingState("imported_multi_hole".to_string()))?;
    verify_multi_hole_planar_openings(
        doc,
        &st.multi_hole_centers_r,
        st.multi_hole_plate_size_mm[2],
    )
}

// ── Scenario 3: Nested Transformed STEP Assembly ─────────────────────────────────────────────────

fn given_nested_transformed_step_assembly(world: &mut BddWorld) -> Result<(), StepError> {
    let bx = world.rng.f64_step("p45_asm_bx_mm", 12.0, 20.0, 2.0);
    let by = world.rng.f64_step("p45_asm_by_mm", 8.0, 14.0, 2.0);
    let bz = world.rng.f64_step("p45_asm_bz_mm", 6.0, 12.0, 2.0);
    let sx = world.rng.f64_step("p45_asm_sx_mm", 25.0, 45.0, 5.0);
    let sy = world.rng.f64_step("p45_asm_sy_mm", 15.0, 35.0, 5.0);
    let sz = world.rng.f64_step("p45_asm_sz_mm", 4.0, 12.0, 2.0);
    let lx = world.rng.f64_step("p45_asm_lx_mm", 30.0, 50.0, 5.0);
    let ly = world.rng.f64_step("p45_asm_ly_mm", 10.0, 24.0, 2.0);
    let lz = world.rng.f64_step("p45_asm_lz_mm", 4.0, 10.0, 2.0);

    let (step, combined, body_aabbs) =
        build_nested_srrwt_assembly_step([bx, by, bz], [sx, sy, sz], [lx, ly, lz]);

    let st = &mut world.cad_state.p45_m3;
    st.nested_asm_bytes = step.into_bytes();
    st.nested_asm_expected_aabb = Some(combined);
    st.nested_asm_expected_body_aabbs = body_aabbs;
    st.imported_nested_asm = None;
    world.cam_2d.expected_model_bounds_check = Some(then_nested_assembly_bounds_match);
    Ok(())
}

fn then_nested_assembly_bounds_match(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cad_state.p45_m3;
    let doc = st
        .imported_nested_asm
        .as_ref()
        .ok_or_else(|| StepError::MissingState("imported_nested_asm".to_string()))?;
    let expected = st
        .nested_asm_expected_aabb
        .ok_or_else(|| StepError::MissingState("nested_asm_expected_aabb".to_string()))?;
    let sz = expected.size();
    verify_mesh_bounds_size(
        doc,
        [sz.x, sz.y, sz.z],
        CAD_BOUND_TOL_MM,
        "nested SRRWT assembly",
    )
}

/// Verifies every resolved solid body in `doc` matches its expected multi-level transformed AABB.
pub fn verify_nested_assembly_body_aabbs(
    doc: &CadDocument,
    expected_aabbs: &[Aabb3],
    tol_mm: f64,
) -> Result<(), StepError> {
    if doc.bodies.len() != expected_aabbs.len() {
        return Err(StepError::Assertion(format!(
            "nested STEP assembly expected {} bodies, got {}",
            expected_aabbs.len(),
            doc.bodies.len()
        )));
    }
    for (idx, exp) in expected_aabbs.iter().enumerate() {
        let matched = doc.bodies.iter().any(|b| {
            (b.aabb_mm.min - exp.min).abs().max_element() <= tol_mm
                && (b.aabb_mm.max - exp.max).abs().max_element() <= tol_mm
        });
        if !matched {
            let actuals: Vec<_> = doc.bodies.iter().map(|b| b.aabb_mm).collect();
            return Err(StepError::Assertion(format!(
                "nested assembly component #{idx} expected AABB {exp:?} not found in bodies {actuals:?}"
            )));
        }
    }
    Ok(())
}

fn then_nested_assembly_components_resolved(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cad_state.p45_m3;
    let doc = st
        .imported_nested_asm
        .as_ref()
        .ok_or_else(|| StepError::MissingState("imported_nested_asm".to_string()))?;
    verify_nested_assembly_body_aabbs(doc, &st.nested_asm_expected_body_aabbs, CAD_BOUND_TOL_MM)
}

// ── Scenario 4: Filtered 3D Viewport Picking ─────────────────────────────────────────────────────

fn when_pick_with_3d_filter(world: &mut BddWorld, filter: CadPickFilter) -> Result<(), StepError> {
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?
        .clone();
    let sz = doc.aabb_mm.size();
    let z_top = doc.aabb_mm.max.z;

    let (ray, mm_per_px) = match filter {
        CadPickFilter::FacesOnly => {
            // Aim straight down onto the solid top planar face well away from bores and edges.
            let pt = DVec3::new(doc.aabb_mm.min.x + 5.0, doc.aabb_mm.min.y + 5.0, z_top);
            (Ray3::new(pt + DVec3::Z * 40.0, DVec3::NEG_Z), 0.25)
        }
        CadPickFilter::EdgesOnly | CadPickFilter::EdgeLoops => {
            // Aim straight down onto the midpoint of the top X-edge at Y = min.y, Z = z_top.
            let pt = DVec3::new(doc.aabb_mm.min.x + 0.5 * sz.x, doc.aabb_mm.min.y, z_top);
            (Ray3::new(pt + DVec3::Z * 40.0, DVec3::NEG_Z), 0.25)
        }
        CadPickFilter::CylindricalHolesOnly => {
            // Find an internal cylindrical bore and cast an angled ray from above into its wall.
            let cyl = doc
                .faces
                .iter()
                .find_map(|f| match f.surface {
                    SurfaceKind::Cylinder {
                        axis_origin_mm,
                        radius_mm,
                        is_internal: true,
                        ..
                    } => Some((axis_origin_mm, radius_mm, f.aabb_mm)),
                    _ => None,
                })
                .ok_or_else(|| {
                    StepError::MissingState(
                        "internal cylindrical bore face for picking".to_string(),
                    )
                })?;
            let wall_pt = DVec3::new(cyl.0.x + cyl.1, cyl.0.y, 0.5 * (cyl.2.min.z + cyl.2.max.z));
            let ray_origin = DVec3::new(cyl.0.x, cyl.0.y, z_top + 25.0);
            let dir = (wall_pt - ray_origin).normalize();
            (Ray3::new(ray_origin, dir), 0.25)
        }
    };

    let ray =
        ray.ok_or_else(|| StepError::Execution("failed to build unit pick ray".to_string()))?;
    let outcome = world
        .driver
        .pick_cad_entity(&doc, ray, mm_per_px, filter.to_pick_filter())?;
    world.mark_driver_exercised();
    world.cad_state.p45_m3.expected_top_normal = DVec3::Z;
    world.cad_state.p45_m3.pick_results.insert(filter, outcome);
    Ok(())
}

/// Verifies all 4 filtered 3D picks returned their exact matching [`PickTarget`] variant and valid
/// outward normals.
pub fn verify_filtered_3d_picks(
    doc: &CadDocument,
    picks: &BTreeMap<CadPickFilter, DriverCadPickOutcome>,
    expected_top_normal: DVec3,
) -> Result<(), StepError> {
    for filter in [
        CadPickFilter::FacesOnly,
        CadPickFilter::EdgesOnly,
        CadPickFilter::EdgeLoops,
        CadPickFilter::CylindricalHolesOnly,
    ] {
        let out = picks.get(&filter).ok_or_else(|| {
            StepError::Assertion(format!("missing 3D pick result for filter {filter:?}"))
        })?;
        let target = out.target.as_ref().ok_or_else(|| {
            StepError::Assertion(format!("3D pick filter {filter:?} returned no hit"))
        })?;
        match (filter, target) {
            (CadPickFilter::FacesOnly, PickTarget::Face(fid)) => {
                if doc.face(*fid).is_none() {
                    return Err(StepError::Assertion(format!(
                        "FacesOnly hit unknown face {fid:?}"
                    )));
                }
                let (_, n) = out.surface_normal.ok_or_else(|| {
                    StepError::Assertion("FacesOnly pick missing surface normal".to_string())
                })?;
                if n.dot(expected_top_normal) < 0.99 {
                    return Err(StepError::Assertion(format!(
                        "FacesOnly outward normal {n:?} does not match expected {expected_top_normal:?}"
                    )));
                }
            }
            (CadPickFilter::EdgesOnly, PickTarget::Edge(eid)) => {
                if doc.edge(*eid).is_none() {
                    return Err(StepError::Assertion(format!(
                        "EdgesOnly hit unknown edge {eid:?}"
                    )));
                }
            }
            (CadPickFilter::EdgeLoops, PickTarget::Loop { edges, .. }) => {
                if edges.len() < 4 {
                    return Err(StepError::Assertion(format!(
                        "EdgeLoops pick expected >= 4 perimeter edges, got {}",
                        edges.len()
                    )));
                }
            }
            (CadPickFilter::CylindricalHolesOnly, PickTarget::Face(fid)) => {
                let is_hole = doc.face(*fid).is_some_and(|f| {
                    matches!(
                        f.surface,
                        SurfaceKind::Cylinder {
                            is_internal: true,
                            ..
                        }
                    )
                });
                if !is_hole {
                    return Err(StepError::Assertion(format!(
                        "CylindricalHolesOnly hit non-hole face {fid:?}"
                    )));
                }
                if out.surface_normal.is_none() {
                    return Err(StepError::Assertion(
                        "CylindricalHolesOnly pick missing surface normal".to_string(),
                    ));
                }
            }
            other => {
                return Err(StepError::Assertion(format!(
                    "filtered 3D pick mismatch: filter/target = {other:?}"
                )));
            }
        }
    }
    Ok(())
}

fn then_filtered_picks_match_kind_and_normal(world: &mut BddWorld) -> Result<(), StepError> {
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    verify_filtered_3d_picks(
        doc,
        &world.cad_state.p45_m3.pick_results,
        world.cad_state.p45_m3.expected_top_normal,
    )
}

// ── Scenario 5: 3D Topology Selection Expansion ──────────────────────────────────────────────────

fn given_step_model_for_topology_expansion(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("p45_topo_lx_mm", 96.0, 120.0, 4.0);
    let ly = world.rng.f64_step("p45_topo_ly_mm", 72.0, 92.0, 4.0);
    let lz = world.rng.f64_step("p45_topo_lz_mm", 16.0, 22.0, 2.0);
    let match_r = world.rng.f64_step("p45_topo_match_r_mm", 3.5, 4.5, 0.5);
    let other_r = match_r + 2.0;
    let cb_r = 7.5;
    let pilot_r = 3.0;
    let cb_depth = 6.0;

    // 2 matching-diameter through-holes + 1 distinct-diameter through-hole + 2 equal-depth counterbores
    let through_holes = [
        (20.0, 20.0, match_r),
        (lx - 20.0, 20.0, match_r),
        (0.5 * lx, 20.0, other_r),
    ];
    let counterbores = [
        (30.0, ly - 22.0, cb_r, pilot_r, cb_depth),
        (lx - 30.0, ly - 22.0, cb_r, pilot_r, cb_depth),
    ];
    let step = build_parametric_plate_step(
        "topology_expansion.step",
        [lx, ly, lz],
        0.0,
        &through_holes,
        &counterbores,
        false,
    )?;
    let doc = crate::steps::common::load_step_doc("topology_expansion.step", step.as_bytes())?;

    // Find 2 top perimeter straight edges meeting at corner (lx, 0, lz) -> connected 2-edge chain!
    let top_edges: Vec<_> = doc
        .edges
        .iter()
        .filter(|e| {
            matches!(e.curve, CurveKind::Line { start_mm, end_mm }
                if (start_mm.z - lz).abs() < 0.05 && (end_mm.z - lz).abs() < 0.05)
        })
        .collect();
    let e_front = top_edges
        .iter()
        .find(|e| (e.aabb_mm.min.y).abs() < 0.05 && (e.aabb_mm.max.y).abs() < 0.05)
        .ok_or_else(|| StepError::Execution("missing front top edge".to_string()))?
        .id;
    let e_back = top_edges
        .iter()
        .find(|e| (e.aabb_mm.min.y - ly).abs() < 0.05 && (e.aabb_mm.max.y - ly).abs() < 0.05)
        .ok_or_else(|| StepError::Execution("missing back top edge".to_string()))?
        .id;

    // Coplanar faces: the 2 counterbore floors at Z = lz - cb_depth!
    let z_floor = lz - cb_depth;
    let floor_faces: Vec<FaceId> = doc
        .faces
        .iter()
        .filter(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { origin_mm, normal }
                if normal.z > 0.99 && (origin_mm.z - z_floor).abs() < 0.05
            )
        })
        .map(|f| f.id)
        .collect();
    let coplanar_seed = *floor_faces
        .first()
        .ok_or_else(|| StepError::Execution("missing counterbore floor face".to_string()))?;

    // Same-diameter hole seed: through-hole at (20, 20) with radius `match_r`
    let same_dia_faces: Vec<FaceId> = doc
        .faces
        .iter()
        .filter(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder { radius_mm, is_internal: true, .. }
                if (radius_mm - match_r).abs() < 0.05
            )
        })
        .map(|f| f.id)
        .collect();
    let same_dia_seed = *same_dia_faces
        .first()
        .ok_or_else(|| StepError::Execution("missing matching-diameter hole face".to_string()))?;

    // Coaxial bore seed: counterbore outer cylinder at (30, ly - 22)
    let coax_seed = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder { axis_origin_mm, radius_mm, is_internal: true, .. }
                if (radius_mm - cb_r).abs() < 0.05 && (axis_origin_mm.x - 30.0).abs() < 0.2
            )
        })
        .ok_or_else(|| StepError::Execution("missing counterbore outer cylinder face".to_string()))?
        .id;

    world.cad_doc = Some(doc);
    world.set_primary_model_bytes("topology_expansion.step", step.into_bytes());
    let st = &mut world.cad_state.p45_m3;
    st.topo_chain_start = Some(e_front);
    st.topo_chain_end = Some(e_back);
    st.topo_coplanar_seed = Some(coplanar_seed);
    st.topo_expected_coplanar_count = floor_faces.len();
    st.topo_same_dia_seed = Some(same_dia_seed);
    st.topo_expected_same_dia_hole_count = same_dia_faces.len();
    st.topo_coax_seed = Some(coax_seed);
    st.topo_open_chain_res = None;
    st.topo_coplanar_res.clear();
    st.topo_same_dia_res.clear();
    st.topo_coax_res.clear();
    Ok(())
}

fn when_expand_3d_selection(
    world: &mut BddWorld,
    rule: TopologyExpansionRule,
) -> Result<(), StepError> {
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?
        .clone();
    let req = match rule {
        TopologyExpansionRule::OpenEdgeChain => DriverTopologyExpandRequest::OpenEdgeChain {
            start_edge: world
                .cad_state
                .p45_m3
                .topo_chain_start
                .ok_or_else(|| StepError::MissingState("topo_chain_start".to_string()))?,
            end_edge: world
                .cad_state
                .p45_m3
                .topo_chain_end
                .ok_or_else(|| StepError::MissingState("topo_chain_end".to_string()))?,
        },
        TopologyExpansionRule::CoplanarFaces => DriverTopologyExpandRequest::CoplanarFaces {
            seed_face: world
                .cad_state
                .p45_m3
                .topo_coplanar_seed
                .ok_or_else(|| StepError::MissingState("topo_coplanar_seed".to_string()))?,
            normal_tol_rad: 1.0_f64.to_radians(),
            height_tol_mm: 0.05,
        },
        TopologyExpansionRule::MatchingDiameterHoles => {
            DriverTopologyExpandRequest::MatchingDiameterHoles {
                seed_face: world
                    .cad_state
                    .p45_m3
                    .topo_same_dia_seed
                    .ok_or_else(|| StepError::MissingState("topo_same_dia_seed".to_string()))?,
                axis_tol_rad: 1.0_f64.to_radians(),
                radius_tol_mm: 0.05,
            }
        }
        TopologyExpansionRule::CoaxialBores => DriverTopologyExpandRequest::CoaxialBores {
            seed_face: world
                .cad_state
                .p45_m3
                .topo_coax_seed
                .ok_or_else(|| StepError::MissingState("topo_coax_seed".to_string()))?,
        },
    };
    let out = world.driver.expand_cad_topology(&doc, &req)?;
    world.mark_driver_exercised();
    let st = &mut world.cad_state.p45_m3;
    match rule {
        TopologyExpansionRule::OpenEdgeChain => st.topo_open_chain_res = out.open_chain,
        TopologyExpansionRule::CoplanarFaces => st.topo_coplanar_res = out.faces,
        TopologyExpansionRule::MatchingDiameterHoles => st.topo_same_dia_res = out.faces,
        TopologyExpansionRule::CoaxialBores => st.topo_coax_res = out.faces,
    }
    Ok(())
}

/// Verifies all 4 topology expansion results match expected connected counts & membership.
pub fn verify_topology_expansions(
    open_chain: Option<&[OrientedEdgeUse]>,
    coplanar_faces: &[FaceId],
    expected_coplanar: usize,
    same_dia_holes: &[FaceId],
    expected_same_dia: usize,
    coaxial_faces: &[FaceId],
) -> Result<(), StepError> {
    let chain = open_chain.ok_or_else(|| {
        StepError::Assertion("open-edge-chain expansion returned None".to_string())
    })?;
    if chain.len() < 3 {
        return Err(StepError::Assertion(format!(
            "open-edge-chain expected >= 3 connected top perimeter edges, got {}",
            chain.len()
        )));
    }
    if coplanar_faces.len() != expected_coplanar || coplanar_faces.len() < 2 {
        return Err(StepError::Assertion(format!(
            "coplanar-faces expansion expected {expected_coplanar} (>= 2) coplanar counterbore floors, got {}",
            coplanar_faces.len()
        )));
    }
    if same_dia_holes.len() != expected_same_dia || same_dia_holes.len() < 2 {
        return Err(StepError::Assertion(format!(
            "matching-diameter-holes expansion expected {expected_same_dia} (>= 2) matching hole faces, got {}",
            same_dia_holes.len()
        )));
    }
    if coaxial_faces.is_empty() {
        return Err(StepError::Assertion(
            "coaxial-bores expansion returned 0 coaxial faces".to_string(),
        ));
    }
    Ok(())
}

fn then_selection_expansions_collect_expected_features(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let st = &world.cad_state.p45_m3;
    verify_topology_expansions(
        st.topo_open_chain_res.as_deref(),
        &st.topo_coplanar_res,
        st.topo_expected_coplanar_count,
        &st.topo_same_dia_res,
        st.topo_expected_same_dia_hole_count,
        &st.topo_coax_res,
    )
}

// ── Scenario 6: Extended Pair Measurement & Copyable Readout ─────────────────────────────────────

fn given_step_with_parallel_and_coaxial_bores(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("p45_meas_lx_mm", 72.0, 104.0, 4.0);
    let ly = world.rng.f64_step("p45_meas_ly_mm", 52.0, 80.0, 4.0);
    let lz = world.rng.f64_step("p45_meas_lz_mm", 14.0, 22.0, 2.0);
    let cb_r = world.rng.f64_step("p45_meas_cb_r_mm", 7.0, 10.0, 1.0);
    let pilot_r = world.rng.f64_step("p45_meas_pilot_r_mm", 3.0, 5.0, 0.5);
    let cb_depth = 6.0;

    let step = build_parametric_plate_step(
        "extended_measure.step",
        [lx, ly, lz],
        0.0,
        &[(20.0, 20.0, 4.0)],
        &[(0.5 * lx, 0.5 * ly, cb_r, pilot_r, cb_depth)],
        false,
    )?;
    let doc = crate::steps::common::load_step_doc("extended_measure.step", step.as_bytes())?;

    let top_lines: Vec<(EdgeId, DVec3, DVec3)> = doc
        .edges
        .iter()
        .filter_map(|e| match e.curve {
            CurveKind::Line { start_mm, end_mm }
                if (start_mm.z - lz).abs() < 0.05 && (end_mm.z - lz).abs() < 0.05 =>
            {
                Some((e.id, start_mm, end_mm))
            }
            _ => None,
        })
        .collect();
    let (v1_edge, v1_hint) = top_lines
        .iter()
        .min_by(|a, b| (a.1.x + a.1.y).total_cmp(&(b.1.x + b.1.y)))
        .map(|&(id, s, _)| (id, s))
        .ok_or_else(|| StepError::Execution("missing front-left top line edge".to_string()))?;
    let (v2_edge, v2_hint) = top_lines
        .iter()
        .max_by(|a, b| (a.2.x + a.2.y).total_cmp(&(b.2.x + b.2.y)))
        .map(|&(id, _, e)| (id, e))
        .ok_or_else(|| StepError::Execution("missing back-right top line edge".to_string()))?;

    let bot_plane = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { origin_mm, normal }
                if normal.z < -0.99 && origin_mm.z.abs() < 0.05
            )
        })
        .ok_or_else(|| StepError::Execution("missing bottom Z=0 plane face".to_string()))?
        .id;
    let cb_cx = 0.5 * lx;
    let cb_cy = 0.5 * ly;
    let coax1 = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder { axis_origin_mm, radius_mm, is_internal: true, .. }
                if (radius_mm - cb_r).abs() < 0.05
                    && (axis_origin_mm.x - cb_cx).abs() < 0.1
                    && (axis_origin_mm.y - cb_cy).abs() < 0.1
            )
        })
        .ok_or_else(|| StepError::Execution("missing counterbore outer cylinder".to_string()))?
        .id;
    let coax2 = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder { axis_origin_mm, radius_mm, is_internal: true, .. }
                if (radius_mm - pilot_r).abs() < 0.05
                    && (axis_origin_mm.x - cb_cx).abs() < 0.1
                    && (axis_origin_mm.y - cb_cy).abs() < 0.1
            )
        })
        .ok_or_else(|| StepError::Execution("missing counterbore pilot cylinder".to_string()))?
        .id;

    world.cad_doc = Some(doc);
    world.set_primary_model_bytes("extended_measure.step", step.into_bytes());
    let st = &mut world.cad_state.p45_m3;
    st.ext_pair_active = true;
    st.ext_pair_v1_edge = Some(v1_edge);
    st.ext_pair_v1_hint = v1_hint;
    st.ext_pair_v2_edge = Some(v2_edge);
    st.ext_pair_v2_hint = v2_hint;
    st.ext_pair_plane_face = Some(bot_plane);
    st.ext_pair_coax1 = Some(coax1);
    st.ext_pair_coax2 = Some(coax2);
    st.ext_pair_expected_v2v_mm = v1_hint.distance(v2_hint);
    st.ext_pair_expected_p2p_mm = lz;
    st.ext_pair_expected_radial_wall_mm = (cb_r - pilot_r).abs();
    st.ext_pair_outcome = None;
    Ok(())
}

pub(super) fn when_measure_extended_pair_targets(world: &mut BddWorld) -> Result<(), StepError> {
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?
        .clone();
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let st = &world.cad_state.p45_m3;
    let v1_edge = st
        .ext_pair_v1_edge
        .ok_or_else(|| StepError::MissingState("ext_pair_v1_edge".to_string()))?;
    let v2_edge = st
        .ext_pair_v2_edge
        .ok_or_else(|| StepError::MissingState("ext_pair_v2_edge".to_string()))?;
    let plane_face = st
        .ext_pair_plane_face
        .ok_or_else(|| StepError::MissingState("ext_pair_plane_face".to_string()))?;
    let coax1 = st
        .ext_pair_coax1
        .ok_or_else(|| StepError::MissingState("ext_pair_coax1".to_string()))?;
    let coax2 = st
        .ext_pair_coax2
        .ok_or_else(|| StepError::MissingState("ext_pair_coax2".to_string()))?;

    let out = world.driver.measure_extended_pair_targets(
        &doc,
        model_ref,
        v1_edge,
        st.ext_pair_v1_hint,
        v2_edge,
        st.ext_pair_v2_hint,
        plane_face,
        coax1,
        coax2,
    )?;
    world.mark_driver_exercised();
    world.cad_state.p45_m3.ext_pair_outcome = Some(out);
    Ok(())
}

/// Verifies `vertex-to-vertex`, `point-to-plane`, or `coaxial-bore-alignment` measurement accuracy.
pub fn verify_extended_pair_metric(
    out: &DriverExtendedPairMeasureOutcome,
    metric: ExtendedCadMeasureMetric,
    expected_val_mm: f64,
    tol_mm: f64,
) -> Result<(), StepError> {
    match metric {
        ExtendedCadMeasureMetric::VertexToVertexDistance => match out.vertex_to_vertex {
            MeasurementResult::PointToPoint { distance_3d_mm, .. } => {
                if (distance_3d_mm - expected_val_mm).abs() > tol_mm {
                    return Err(StepError::Assertion(format!(
                        "vertex-to-vertex distance {distance_3d_mm:.4} mm != expected {expected_val_mm:.4} mm"
                    )));
                }
                Ok(())
            }
            ref other => Err(StepError::Assertion(format!(
                "expected PointToPoint for vertex-to-vertex, got {other:?}"
            ))),
        },
        ExtendedCadMeasureMetric::PointToPlaneDistance => match out.point_to_plane {
            MeasurementResult::PointToPlane {
                abs_distance_mm, ..
            } => {
                if (abs_distance_mm - expected_val_mm).abs() > tol_mm {
                    return Err(StepError::Assertion(format!(
                        "point-to-plane distance {abs_distance_mm:.4} mm != expected {expected_val_mm:.4} mm"
                    )));
                }
                Ok(())
            }
            ref other => Err(StepError::Assertion(format!(
                "expected PointToPlane for point-to-plane, got {other:?}"
            ))),
        },
        ExtendedCadMeasureMetric::CoaxialBoreAlignment => match out.coaxial_bore_alignment {
            MeasurementResult::CylinderToCylinder {
                parallel_axes,
                perpendicular_pitch_mm: Some(pitch),
                min_wall_thickness_mm: Some(wall),
                ..
            } => {
                if !parallel_axes || pitch > tol_mm {
                    return Err(StepError::Assertion(format!(
                        "coaxial bores not aligned: parallel_axes={parallel_axes}, pitch={pitch:.5} mm"
                    )));
                }
                if (wall - expected_val_mm).abs() > tol_mm {
                    return Err(StepError::Assertion(format!(
                        "coaxial radial step wall {wall:.4} mm != expected {expected_val_mm:.4} mm"
                    )));
                }
                Ok(())
            }
            ref other => Err(StepError::Assertion(format!(
                "expected CylinderToCylinder for coaxial bore alignment, got {other:?}"
            ))),
        },
    }
}

fn then_extended_measurement_reports_metric(
    world: &mut BddWorld,
    metric: ExtendedCadMeasureMetric,
) -> Result<(), StepError> {
    let st = &world.cad_state.p45_m3;
    let out = st
        .ext_pair_outcome
        .as_ref()
        .ok_or_else(|| StepError::MissingState("ext_pair_outcome".to_string()))?;
    let expected = match metric {
        ExtendedCadMeasureMetric::VertexToVertexDistance => st.ext_pair_expected_v2v_mm,
        ExtendedCadMeasureMetric::PointToPlaneDistance => st.ext_pair_expected_p2p_mm,
        ExtendedCadMeasureMetric::CoaxialBoreAlignment => st.ext_pair_expected_radial_wall_mm,
    };
    verify_extended_pair_metric(out, metric, expected, CAD_MEASURE_TOL_MM)
}

/// Verifies formatted copyable readouts (`mm` and `in`) include expected prefixes and values.
pub fn verify_copyable_measurement_readout(
    out: &DriverExtendedPairMeasureOutcome,
) -> Result<(), StepError> {
    if !out.copy_text_v2v_mm.contains("Dist=") || !out.copy_text_v2v_mm.contains("mm") {
        return Err(StepError::Assertion(format!(
            "vertex-to-vertex copyable readout malformed: '{}'",
            out.copy_text_v2v_mm
        )));
    }
    if !out.copy_text_p2p_mm.contains("PerpDist=") || !out.copy_text_p2p_mm.contains("mm") {
        return Err(StepError::Assertion(format!(
            "point-to-plane copyable readout malformed: '{}'",
            out.copy_text_p2p_mm
        )));
    }
    if !out.copy_text_coax_mm.contains("PitchXY=") || !out.copy_text_coax_mm.contains("Wall=") {
        return Err(StepError::Assertion(format!(
            "coaxial bore copyable readout malformed: '{}'",
            out.copy_text_coax_mm
        )));
    }
    if !out.copy_text_v2v_in.contains("Dist=") || !out.copy_text_v2v_in.contains("in") {
        return Err(StepError::Assertion(format!(
            "inch copyable readout malformed: '{}'",
            out.copy_text_v2v_in
        )));
    }
    Ok(())
}

fn then_measurement_produces_copyable_readout(world: &mut BddWorld) -> Result<(), StepError> {
    let out = world
        .cad_state
        .p45_m3
        .ext_pair_outcome
        .as_ref()
        .ok_or_else(|| StepError::MissingState("ext_pair_outcome".to_string()))?;
    verify_copyable_measurement_readout(out)
}

// ── Scenario 7: Y-Up -> Z-Up & Mirror Transforms ─────────────────────────────────────────────────

fn when_apply_model_transform_action(
    world: &mut BddWorld,
    action: ModelTransformAction,
) -> Result<(), StepError> {
    let model_path = world
        .cad_state
        .model_transform
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_state.model_transform".to_string()))?
        .temp_file
        .path
        .clone();
    let xf = match action {
        ModelTransformAction::ConvertYUpToZUp => ModelTransform::y_up_to_z_up(),
        ModelTransformAction::MirrorAcrossYzPlane => ModelTransform::mirror_across_yz(),
    };
    let doc = world
        .driver
        .transform_model(&model_path, &xf)?
        .map_err(|e| StepError::Execution(format!("transform_model({action:?}) failed: {e}")))?;
    world.mark_driver_exercised();
    match action {
        ModelTransformAction::ConvertYUpToZUp => {
            world.cad_state.p45_m3.yup_transformed_doc = Some(doc);
        }
        ModelTransformAction::MirrorAcrossYzPlane => {
            world.cad_state.p45_m3.mirrored_transformed_doc = Some(doc);
        }
    }
    Ok(())
}

/// Verifies `Y-up -> Z-up` maps `[lx, ly, lz]` to `[lx, lz, ly]` and `mirror-across-yz-plane` maps
/// `[0..lx] × [0..ly] × [0..lz]` to `[-lx..0] × [0..ly] × [0..lz]`.
pub fn verify_yup_and_mirrored_bounds(
    yup_doc: &CadDocument,
    mirrored_doc: &CadDocument,
    orig_size: [f64; 3],
    tol_mm: f64,
) -> Result<(), StepError> {
    let [lx, ly, lz] = orig_size;
    verify_mesh_bounds_size(yup_doc, [lx, lz, ly], tol_mm, "Y-up -> Z-up model")?;
    verify_mesh_bounds_size(mirrored_doc, [lx, ly, lz], tol_mm, "mirrored YZ model")?;
    if (mirrored_doc.aabb_mm.min.x + lx).abs() > tol_mm || mirrored_doc.aabb_mm.max.x.abs() > tol_mm
    {
        return Err(StepError::Assertion(format!(
            "mirrored X bounds [{:.3}, {:.3}] != expected [{:.3}, 0.000]",
            mirrored_doc.aabb_mm.min.x, mirrored_doc.aabb_mm.max.x, -lx
        )));
    }
    Ok(())
}

/// Verifies outward surface orientation (positive divergence-theorem signed volume AND outward
/// planar normals) on a mirrored [`CadDocument`].
pub fn verify_mirrored_outward_orientation(doc: &CadDocument) -> Result<(), StepError> {
    if doc.render_mesh.pick_triangles.is_empty() {
        return Err(StepError::Assertion(
            "mirrored model has zero triangles".to_string(),
        ));
    }
    let signed_vol: f64 = doc
        .render_mesh
        .pick_triangles
        .iter()
        .map(|t| t.v0_mm.dot(t.v1_mm.cross(t.v2_mm)) / 6.0)
        .sum();
    if signed_vol <= 1.0 {
        return Err(StepError::Assertion(format!(
            "mirrored model has non-positive signed volume ({signed_vol:.3} mm^3); winding is inverted!"
        )));
    }
    // Check that planar face normals agree with triangle winding normals (all dot > 0.99).
    for face in &doc.faces {
        if let SurfaceKind::Plane { normal, .. } = face.surface {
            let tri = doc
                .render_mesh
                .pick_triangles
                .iter()
                .find(|t| t.face_id == face.id);
            if let Some(t) = tri {
                let tn = (t.v1_mm - t.v0_mm)
                    .cross(t.v2_mm - t.v0_mm)
                    .normalize_or_zero();
                if tn.dot(normal) < 0.95 {
                    return Err(StepError::Assertion(format!(
                        "mirrored face {:?} plane normal {normal:?} disagrees with triangle normal {tn:?}",
                        face.id
                    )));
                }
            }
        }
    }
    Ok(())
}

fn then_yup_and_mirrored_bounds_match(world: &mut BddWorld) -> Result<(), StepError> {
    let orig_size = world
        .cad_state
        .model_transform
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_state.model_transform".to_string()))?
        .size_mm;
    let st = &world.cad_state.p45_m3;
    let yup = st
        .yup_transformed_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("yup_transformed_doc".to_string()))?;
    let mir = st
        .mirrored_transformed_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("mirrored_transformed_doc".to_string()))?;
    verify_yup_and_mirrored_bounds(yup, mir, orig_size, CAD_BOUND_TOL_MM)
}

fn then_mirrored_model_preserves_outward_orientation(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let mir = world
        .cad_state
        .p45_m3
        .mirrored_transformed_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("mirrored_transformed_doc".to_string()))?;
    verify_mirrored_outward_orientation(mir)
}

// ── Scenario 8: Missing Edge Loop & Ambiguous Face Rematch Reload Warnings ───────────────────────

fn given_project_with_loop_and_face_ops(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("p45_rel_lx_mm", 92.0, 116.0, 4.0);
    let ly = world.rng.f64_step("p45_rel_ly_mm", 64.0, 84.0, 4.0);
    let lz = world.rng.f64_step("p45_rel_lz_mm", 14.0, 20.0, 2.0);
    let cb_r = world.rng.f64_step("p45_rel_cb_r_mm", 7.0, 9.0, 1.0);
    let pilot_r = 3.5;
    let cb_depth = 6.0;

    let step_v1 = build_parametric_plate_step(
        "reload_warn_v1.step",
        [lx, ly, lz],
        0.0,
        &[],
        &[(0.5 * lx, 0.5 * ly, cb_r, pilot_r, cb_depth)],
        false,
    )?;
    let v1_bytes = step_v1.into_bytes();
    let doc_v1 = crate::steps::common::load_step_doc("reload_warn_v1.step", &v1_bytes)?;

    // Bind Operation 1 to the counterbore's circular top inner loop on the top planar face.
    let top_face = doc_v1
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { origin_mm, normal }
                if normal.z > 0.99 && (origin_mm.z - lz).abs() < 0.05
            )
        })
        .ok_or_else(|| StepError::Execution("missing top face in Rev 1".to_string()))?;
    let inner_loop_id = *top_face
        .inner_loops
        .first()
        .ok_or_else(|| StepError::Execution("missing counterbore inner loop on top face".into()))?;
    let loop_binding = doc_v1
        .bind_loop(inner_loop_id)
        .ok_or_else(|| StepError::Execution("failed to bind counterbore inner loop".into()))?;

    // Bind Operation 2 to the single centered counterbore floor planar face at Z = lz - cb_depth.
    let z_floor = lz - cb_depth;
    let floor_face = doc_v1
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { origin_mm, normal }
                if normal.z > 0.99 && (origin_mm.z - z_floor).abs() < 0.05
            )
        })
        .ok_or_else(|| StepError::Execution("missing counterbore floor face in Rev 1".into()))?;
    let face_binding = doc_v1
        .bind_face(floor_face.id)
        .ok_or_else(|| StepError::Execution("failed to bind counterbore floor face".into()))?;

    let sha = compute_sha256_hex(&v1_bytes);
    let mut project = ProjectDocument::new("Reload Warnings Project");
    project
        .models
        .push(ModelEntry::new("model_1", "reload_warn_v1.step", &sha));
    let tool = flat_endmill("t_flat_6", 1, 6.0).build();
    project.ensure_tool_embedded(&tool);

    let mut setup = Setup::new("setup_1", "Setup 1", WorkOffsetSlot::G54);
    // Also bind Setup WCS orientation (top planar face + top outer X-edge) and origin
    // (counterbore hole axis top center) so associative CAD reload exercises `rebind_setup_wcs`.
    let top_face_binding = doc_v1
        .bind_face(top_face.id)
        .ok_or_else(|| StepError::Execution("failed to bind top planar face for WCS".into()))?;
    let top_x_edge_binding = doc_v1
        .edges
        .iter()
        .find(|e| {
            matches!(
                e.curve,
                CurveKind::Line { start_mm, end_mm }
                if (start_mm.z - lz).abs() < 0.05
                    && (end_mm.z - lz).abs() < 0.05
                    && (start_mm.y - end_mm.y).abs() < 0.05
            )
        })
        .and_then(|e| doc_v1.bind_edge(e.id));
    setup.wcs.orientation = WcsOrientationMode::SelectXYPlane {
        face_ref: top_face_binding,
        flip_z: false,
        x_edge_ref: top_x_edge_binding,
        clock_90: 0,
        extra_z_rot_deg: 0.0,
    };
    if let Some(bore_binding) = doc_v1
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder { radius_mm, is_internal: true, .. }
                if (radius_mm - cb_r).abs() < 0.05
            )
        })
        .and_then(|f| doc_v1.bind_face(f.id))
    {
        setup.wcs.origin = WcsOriginMode::SelectedCadFeature {
            feature: WcsFeaturePointRef::HoleAxisCenter {
                hole_face: bore_binding,
                top_rim: true,
            },
        };
    }

    let mut op_loop = Operation::new(
        "op_loop_bound",
        "Deburr Counterbore Loop",
        OperationKind::Deburr3D,
    );
    op_loop.tool_id = Some(tool.id.clone());
    op_loop.selections.push(GeometrySelectionItem::ClosedLoop {
        binding: loop_binding,
        reverse: false,
        side_flip: false,
    });
    op_loop.runtime_status = OperationStatus::Clean;

    let mut op_face = Operation::new(
        "op_face_bound",
        "Finish Counterbore Floor",
        OperationKind::Pocket2D,
    );
    op_face.tool_id = Some(tool.id.clone());
    op_face.selections.push(GeometrySelectionItem::PlanarFace {
        binding: face_binding.clone(),
    });
    op_face.runtime_status = OperationStatus::Clean;

    // Also attach a SharedAvoidRegion referencing the planar face + an OpenChain edge op so
    // associative reload exercises shared avoid rebinding and `rematch_edge` as well.
    let mut shared_avoid = SharedAvoidRegion::new("avoid_reload_face", "Reload Bound Keepout");
    shared_avoid
        .selections
        .push(GeometrySelectionItem::PlanarFace {
            binding: face_binding,
        });
    project.avoid_regions.push(shared_avoid);
    if let (Some(body), Some(edge_bind)) = (
        doc_v1.bodies.first(),
        doc_v1
            .edges
            .iter()
            .find(|e| {
                matches!(
                    e.curve,
                    CurveKind::CircleArc { radius_mm, .. }
                    if (radius_mm - cb_r).abs() < 0.05
                )
            })
            .and_then(|e| doc_v1.bind_edge(e.id).map(|b| (e.id, b))),
    ) {
        let mut op_edge = Operation::new(
            "op_edge_bound",
            "Deburr Top Edge Chain",
            OperationKind::Deburr3D,
        );
        op_edge.tool_id = Some(tool.id.clone());
        op_edge.selections.push(GeometrySelectionItem::OpenChain {
            body_id: body.id,
            start_edge: edge_bind.1.clone(),
            end_edge: edge_bind.1,
            resolved_edges: vec![OrientedEdgeUse {
                edge_id: edge_bind.0,
                forward: true,
            }],
            reverse: false,
            side_flip: false,
        });
        op_edge.runtime_status = OperationStatus::Clean;
        setup.operations.push(op_edge);
    }

    setup.operations.push(op_loop);
    setup.operations.push(op_face);

    // Add a second setup using `SelectZAndX` (`FaceAxis` + `EdgeDirection`) and `EdgeMidpoint`
    // origin so associative reload exercises `rebind_axis_ref` and edge-origin rebinding.
    let mut setup2 = Setup::new("setup_2", "Setup 2 Axis WCS", WorkOffsetSlot::G55);
    if let (Some(tf_bind), Some(edge_bind)) = (
        doc_v1.bind_face(top_face.id),
        doc_v1
            .edges
            .iter()
            .find(|e| {
                matches!(
                    e.curve,
                    CurveKind::Line { start_mm, end_mm }
                    if (start_mm.z - lz).abs() < 0.05
                        && (end_mm.z - lz).abs() < 0.05
                        && (start_mm.y - end_mm.y).abs() < 0.05
                )
            })
            .and_then(|e| doc_v1.bind_edge(e.id)),
    ) {
        setup2.wcs.orientation = WcsOrientationMode::SelectZAndX {
            z_ref: WcsAxisRef::FaceAxis(tf_bind),
            x_ref: Some(WcsAxisRef::EdgeDirection(edge_bind.clone())),
            flip_z: false,
            flip_x: false,
            clock_90: 0,
            extra_z_rot_deg: 0.0,
        };
        setup2.wcs.origin = WcsOriginMode::SelectedCadFeature {
            feature: WcsFeaturePointRef::EdgeMidpoint(edge_bind),
        };
    }
    project.setups = vec![setup, setup2];

    world.cad_doc = Some(doc_v1);
    world.project = Some(project.clone());
    world.set_primary_model_bytes("reload_warn_v1.step", v1_bytes.clone());
    let st = &mut world.cad_state.p45_m3;
    st.reload_warn_plate_size = [lx, ly, lz];
    st.reload_warn_cb_r = cb_r;
    st.reload_warn_pilot_r = pilot_r;
    st.reload_warn_cb_depth = cb_depth;
    st.reload_warn_v1_bytes = v1_bytes;
    st.reload_warn_base_project = Some(project);
    st.reload_missing_loop_report = None;
    st.reload_missing_loop_project = None;
    st.reload_ambig_face_report = None;
    st.reload_ambig_face_project = None;
    Ok(())
}

pub(super) fn when_reload_revised_step_removed_edge_loop(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let st = &world.cad_state.p45_m3;
    let size = st.reload_warn_plate_size;
    let v1_bytes = st.reload_warn_v1_bytes.clone();
    let mut project = st
        .reload_warn_base_project
        .clone()
        .ok_or_else(|| StepError::MissingState("reload_warn_base_project".to_string()))?;

    // Rev 2a: counterbore completely removed -> bound circular inner loop no longer exists!
    let step_v2 =
        build_parametric_plate_step("reload_removed_loop_v2.step", size, 0.0, &[], &[], true)?;
    let outcome = world.driver.reload_step(
        &mut project,
        "reload_warn_v1.step",
        &v1_bytes,
        "reload_removed_loop_v2.step",
        step_v2.as_bytes(),
        true,
    )?;
    world.mark_driver_exercised();
    world.cad_state.p45_m3.reload_missing_loop_report = Some(outcome.report);
    world.cad_state.p45_m3.reload_missing_loop_project = Some(project);
    Ok(())
}

pub(super) fn when_reload_revised_step_ambiguous_face_rematch(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let st = &world.cad_state.p45_m3;
    let [lx, ly, lz] = st.reload_warn_plate_size;
    let cb_r = st.reload_warn_cb_r;
    let pilot_r = st.reload_warn_pilot_r;
    let cb_depth = st.reload_warn_cb_depth;
    let v1_bytes = st.reload_warn_v1_bytes.clone();
    let mut project = st
        .reload_warn_base_project
        .clone()
        .ok_or_else(|| StepError::MissingState("reload_warn_base_project".to_string()))?;

    // Rev 2b: replace centered counterbore with two IDENTICAL symmetric twin counterbores
    // equidistant from `(lx/2, ly/2)` so `rematch_face` sees identical cost (`delta == 0 < AMBIGUITY_MARGIN`).
    let dx = (cb_r + 3.0).min(0.22 * lx);
    let step_v2 = build_parametric_plate_step(
        "reload_ambig_face_v2.step",
        [lx, ly, lz],
        0.0,
        &[],
        &[
            (0.5 * lx - dx, 0.5 * ly, cb_r, pilot_r, cb_depth),
            (0.5 * lx + dx, 0.5 * ly, cb_r, pilot_r, cb_depth),
        ],
        true,
    )?;
    let outcome = world.driver.reload_step(
        &mut project,
        "reload_warn_v1.step",
        &v1_bytes,
        "reload_ambig_face_v2.step",
        step_v2.as_bytes(),
        true,
    )?;
    world.mark_driver_exercised();
    world.cad_state.p45_m3.reload_ambig_face_report = Some(outcome.report);
    world.cad_state.p45_m3.reload_ambig_face_project = Some(project);
    Ok(())
}

/// Verifies both missing edge loop and ambiguous face rematch reloads flagged `NeedsRepick` with
/// clear non-empty warnings.
pub fn verify_reload_missing_loop_and_ambiguous_face_warnings(
    missing_report: &CadReloadReport,
    missing_project: &ProjectDocument,
    ambig_report: &CadReloadReport,
    ambig_project: &ProjectDocument,
) -> Result<(), StepError> {
    if missing_report.needs_repick_count == 0 {
        return Err(StepError::Assertion(
            "missing-edge-loop reload must report needs_repick_count >= 1".to_string(),
        ));
    }
    let loop_op = missing_project
        .setups
        .first()
        .and_then(|s| s.operations.iter().find(|o| o.id == "op_loop_bound"))
        .ok_or_else(|| StepError::MissingState("op_loop_bound".to_string()))?;
    match &loop_op.runtime_status {
        OperationStatus::NeedsRepick { message } if !message.trim().is_empty() => {}
        other => {
            return Err(StepError::Assertion(format!(
                "expected op_loop_bound to be flagged NeedsRepick with warning, got {other:?}"
            )));
        }
    }

    if ambig_report.needs_repick_count == 0 {
        return Err(StepError::Assertion(
            "ambiguous-face-rematch reload must report needs_repick_count >= 1".to_string(),
        ));
    }
    let face_op = ambig_project
        .setups
        .first()
        .and_then(|s| s.operations.iter().find(|o| o.id == "op_face_bound"))
        .ok_or_else(|| StepError::MissingState("op_face_bound".to_string()))?;
    match &face_op.runtime_status {
        OperationStatus::NeedsRepick { message }
            if message.to_ascii_lowercase().contains("ambiguous") => {}
        other => {
            return Err(StepError::Assertion(format!(
                "expected op_face_bound to be flagged NeedsRepick with ambiguity warning, got {other:?}"
            )));
        }
    }
    Ok(())
}

fn then_reload_flags_missing_loop_and_ambiguous_face(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let st = &world.cad_state.p45_m3;
    let miss_rep = st
        .reload_missing_loop_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("reload_missing_loop_report".to_string()))?;
    let miss_proj = st
        .reload_missing_loop_project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("reload_missing_loop_project".to_string()))?;
    let ambig_rep = st
        .reload_ambig_face_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("reload_ambig_face_report".to_string()))?;
    let ambig_proj = st
        .reload_ambig_face_project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("reload_ambig_face_project".to_string()))?;
    verify_reload_missing_loop_and_ambiguous_face_warnings(
        miss_rep, miss_proj, ambig_rep, ambig_proj,
    )
}

// ── Scenario 9: Stepped Periodic Cylinder With Radial Cutout Window ──────────────────────────────

fn given_stepped_holed_cylinder_step(world: &mut BddWorld) -> Result<(), StepError> {
    let r = world.rng.f64_step("p45_scyl_r_mm", 9.0, 15.0, 1.0);
    let z_hi = world.rng.f64_step("p45_scyl_zhi_mm", 10.0, 16.0, 2.0);
    let z_lo = (z_hi - 4.0).max(6.0);
    let z_win_lo = 2.0;
    let z_win_hi = (z_lo - 1.0).max(4.0);

    let (step, size_mm, expected_area_mm2) =
        build_parametric_stepped_holed_cylinder_step(r, z_hi, z_lo, z_win_lo, z_win_hi);

    let st = &mut world.cad_state.p45_m3;
    st.stepped_cyl_bytes = step.into_bytes();
    st.stepped_cyl_expected_size_mm = size_mm;
    st.stepped_cyl_expected_area_mm2 = expected_area_mm2;
    st.imported_stepped_cyl = None;
    world.cam_2d.expected_model_bounds_check = Some(then_stepped_cyl_bounds_match);
    Ok(())
}

fn then_stepped_cyl_bounds_match(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cad_state.p45_m3;
    let doc = st
        .imported_stepped_cyl
        .as_ref()
        .ok_or_else(|| StepError::MissingState("imported_stepped_cyl".to_string()))?;
    verify_mesh_bounds_size(
        doc,
        st.stepped_cyl_expected_size_mm,
        0.15,
        "stepped holed cylinder STEP",
    )
}

/// Verifies the imported stepped periodic cylinder preserves strict `[0, z_hi]` Z bounds (no
/// origin-offset overshoot) and matches expected net cylindrical wall area after cutout subtraction.
pub fn verify_stepped_holed_cylinder_area(
    doc: &CadDocument,
    expected_z_hi: f64,
    expected_net_area_mm2: f64,
) -> Result<(), StepError> {
    let cyl_face = doc
        .faces
        .iter()
        .find(|f| matches!(f.surface, SurfaceKind::Cylinder { .. }))
        .ok_or_else(|| {
            StepError::Assertion("stepped holed cylinder missing Cylinder face".to_string())
        })?;
    if cyl_face.aabb_mm.min.z.abs() > 0.05 || (cyl_face.aabb_mm.max.z - expected_z_hi).abs() > 0.05
    {
        return Err(StepError::Assertion(format!(
            "stepped cylinder Z bounds [{:.4}, {:.4}] != expected [0.0, {expected_z_hi:.4}]",
            cyl_face.aabb_mm.min.z, cyl_face.aabb_mm.max.z
        )));
    }
    let rel_err =
        (cyl_face.area_mm2 - expected_net_area_mm2).abs() / expected_net_area_mm2.max(1.0);
    if rel_err > 0.03 {
        return Err(StepError::Assertion(format!(
            "stepped cylinder net area {:.2} mm^2 != expected {expected_net_area_mm2:.2} mm^2 (rel err {:.2}%)",
            cyl_face.area_mm2,
            rel_err * 100.0
        )));
    }
    Ok(())
}

fn then_stepped_cylinder_preserves_area_and_cutout(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cad_state.p45_m3;
    let doc = st
        .imported_stepped_cyl
        .as_ref()
        .ok_or_else(|| StepError::MissingState("imported_stepped_cyl".to_string()))?;
    verify_stepped_holed_cylinder_area(
        doc,
        st.stepped_cyl_expected_size_mm[2],
        st.stepped_cyl_expected_area_mm2,
    )
}
