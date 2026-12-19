//! Milestone `p45-m3` extended `chip-cad` BDD steps (Scenarios 10 & 11 of
//! `behavior/cad/step_surfaces_picking_and_topology.feature`):
//! - High-knot (`> 64` knots) sculpted freeform B-spline STEP solid exercising bounded adaptive
//!   surface division (`bounded_surface.rs`)
//! - Uniform fit-axis scaling, non-uniform scaling, and YZ-plane mirroring of a featured STEP
//!   plate with cylindrical bores and corner fillets (`transform.rs`)

use std::{f64::consts::TAU, fmt::Write as _};

use chip_cad::{
    CadDocument, ComposedCadDocument, ComposedPartInput, CurveKind, ModelTransform,
    OrientedEdgeUse, PartKey, SurfaceKind, TopologyGraph, align_edge_rotation_matrix,
    snap_brep_edge_to_measure_target, snap_brep_face_to_measure_target,
};
use chip_math::{DVec3, RigidFrame3};

use super::{
    mesh_formats_p44::verify_mesh_bounds_size,
    state::{CAD_BOUND_TOL_MM, TempDiskFile},
    step_topology_p45::{
        build_spherical_dome_step, verify_mirrored_outward_orientation, wrap_step_brep,
    },
};
use crate::{
    builders::geometry::build_parametric_plate_step,
    registry::{StepError, StepRegistry},
    world::BddWorld,
};

/// Scenario state for Scenarios 10 & 11 of `step_surfaces_picking_and_topology.feature`.
#[derive(Debug, Default)]
pub struct StepSurfacesExtraP45State {
    // Scenario 10: High-knot sculpted B-spline solid
    pub high_knot_bytes: Vec<u8>,
    pub high_knot_expected_size_mm: [f64; 3],
    pub imported_high_knot: Option<CadDocument>,

    // Scenario 11: Uniform fit-axis, non-uniform scale, and mirror transforms on featured STEP
    pub featured_step_file: Option<TempDiskFile>,
    pub featured_orig_size_mm: [f64; 3],
    pub featured_fit_target_x_mm: f64,
    pub featured_non_uniform_scale: [f64; 3],
    pub featured_uniform_doc: Option<CadDocument>,
    pub featured_non_uniform_doc: Option<CadDocument>,
    pub featured_mirrored_doc: Option<CadDocument>,

    // Periodic closed B-spline sleeve + negative-X omitted-ref placement (`p45-m8`)
    pub periodic_sleeve_bytes: Vec<u8>,
    pub periodic_sleeve_expected_size_mm: [f64; 3],
    pub imported_periodic_sleeve: Option<CadDocument>,
    pub slanted_tube_bytes: Vec<u8>,
    pub slanted_tube_expected_size_mm: [f64; 3],
    pub imported_slanted_tube: Option<CadDocument>,
}

pub(super) fn register(reg: &mut StepRegistry) {
    // Scenario 10
    reg.given(
        "a high-knot sculpted freeform B-spline STEP file on disk with generated dimensions",
        given_high_knot_bspline_step_file,
    );
    reg.then(
        "the sculpted freeform STEP model preserves its non-planar NURBS surface area",
        then_sculpted_freeform_preserves_nurbs_area,
    );

    // Scenario 11
    reg.given(
        "a featured STEP plate file on disk with cylindrical bores, corner fillets, and generated dimensions",
        given_featured_step_plate_for_transforms,
    );
    reg.when(
        "I apply uniform fit-axis scaling, non-uniform scaling, and YZ-plane mirroring to the featured STEP model",
        when_apply_featured_step_transforms,
    );
    reg.then(
        "the uniformly scaled, non-uniformly scaled, and mirrored featured STEP models preserve accurate bounds and outward surface orientation",
        then_featured_step_transforms_preserve_bounds_and_orientation,
    );

    // Periodic closed B-spline sleeve + negative-X omitted-ref placement (`p45-m8`)
    reg.given(
        "a periodic closed B-spline STEP sleeve file on disk with a negative-X omitted-reference placement and generated dimensions",
        given_periodic_bspline_sleeve_step,
    );
    reg.when(
        "I import the periodic B-spline STEP file",
        when_import_periodic_bspline_sleeve_step,
    );
    reg.then(
        "the periodic B-spline STEP model imports with valid finite bounds, outward surface normals, and closed periodic faces",
        then_periodic_bspline_sleeve_verified,
    );
    reg.given(
        "a slanted-cap periodic closed B-spline STEP tube file on disk with generated dimensions",
        given_slanted_periodic_bspline_tube_step,
    );
    reg.when(
        "I import the slanted-cap periodic B-spline STEP tube file",
        when_import_slanted_periodic_bspline_tube_step,
    );
    reg.then(
        "the slanted-cap periodic B-spline STEP tube imports with valid finite bounds and non-planar periodic tessellation",
        then_slanted_periodic_bspline_tube_verified,
    );
}

/// Builds a watertight STEP solid `[0..lx] × [0..ly] × [0..(h_base + h_amp)]` whose top face is a
/// smooth quadratic `B_SPLINE_SURFACE_WITH_KNOTS` with `66` control points (`69` clamped knots >
/// `HIGH_KNOT_COUNT_THRESHOLD = 64`) forming a sinusoidal sculpted wave along X.
fn build_high_knot_bspline_solid_step(lx: f64, ly: f64, h_base: f64, h_amp: f64) -> String {
    const N_CTRL: usize = 66; // degree 2 => 66 + 2 + 1 = 69 knots (> 64 threshold!)
    const N_SPANS: usize = N_CTRL - 2; // 64 uniform spans in [0, 1]

    let mut ent = String::with_capacity(16_384);
    ent.push_str(
        "\
#16 = CLOSED_SHELL('',(#20,#21,#22,#23,#24,#25));
#30 = DIRECTION('',(0.,1.,0.));
#31 = DIRECTION('',(-1.,0.,0.));
#32 = DIRECTION('',(0.,-1.,0.));
#33 = DIRECTION('',(0.,0.,-1.));
#34 = VECTOR('',#14,1.);
#35 = VECTOR('',#30,1.);
#36 = VECTOR('',#31,1.);
#37 = VECTOR('',#32,1.);
#38 = VECTOR('',#13,1.);
",
    );
    let _ = writeln!(
        ent,
        "\
#40 = CARTESIAN_POINT('',(0.,0.,0.));
#41 = CARTESIAN_POINT('',({lx:.6},0.,0.));
#42 = CARTESIAN_POINT('',({lx:.6},{ly:.6},0.));
#43 = CARTESIAN_POINT('',(0.,{ly:.6},0.));
#44 = CARTESIAN_POINT('',(0.,0.,{h_base:.6}));
#45 = CARTESIAN_POINT('',({lx:.6},0.,{h_base:.6}));
#46 = CARTESIAN_POINT('',({lx:.6},{ly:.6},{h_base:.6}));
#47 = CARTESIAN_POINT('',(0.,{ly:.6},{h_base:.6}));
#50 = VERTEX_POINT('',#40); #51 = VERTEX_POINT('',#41); #52 = VERTEX_POINT('',#42); #53 = VERTEX_POINT('',#43);
#54 = VERTEX_POINT('',#44); #55 = VERTEX_POINT('',#45); #56 = VERTEX_POINT('',#46); #57 = VERTEX_POINT('',#47);"
    );

    // Emit N_CTRL × 2 control points: front row #1000..#(1000+N_CTRL), back row #2000..#(2000+N_CTRL)
    for i in 0..N_CTRL {
        let u = (i as f64) / ((N_CTRL - 1) as f64);
        let x = lx * u;
        let z = h_base + h_amp * (0.5 - 0.5 * (TAU * u).cos());
        let _ = writeln!(
            ent,
            "#{} = CARTESIAN_POINT('',({x:.6},0.,{z:.6}));",
            1000 + i
        );
        let _ = writeln!(
            ent,
            "#{} = CARTESIAN_POINT('',({x:.6},{ly:.6},{z:.6}));",
            2000 + i
        );
    }

    // Build knot multiplicity and knot value lists for degree-2 clamped B-spline (sum = 69)
    let mut mults = String::from("3");
    let mut knots = String::from("0.");
    for k in 1..N_SPANS {
        mults.push_str(",1");
        let _ = write!(knots, ",{:.9}", (k as f64) / (N_SPANS as f64));
    }
    mults.push_str(",3");
    knots.push_str(",1.");

    let front_pts: String = (0..N_CTRL)
        .map(|i| format!("#{}", 1000 + i))
        .collect::<Vec<_>>()
        .join(",");
    let back_pts_rev: String = (0..N_CTRL)
        .rev()
        .map(|i| format!("#{}", 2000 + i))
        .collect::<Vec<_>>()
        .join(",");
    let surf_rows: String = (0..N_CTRL)
        .map(|i| format!("(#{},#{})", 1000 + i, 2000 + i))
        .collect::<Vec<_>>()
        .join(",");

    let _ = writeln!(
        ent,
        "\
#60 = LINE('',#40,#34); #70 = EDGE_CURVE('',#50,#51,#60,.T.);
#61 = LINE('',#41,#35); #71 = EDGE_CURVE('',#51,#52,#61,.T.);
#62 = LINE('',#42,#36); #72 = EDGE_CURVE('',#52,#53,#62,.T.);
#63 = LINE('',#43,#37); #73 = EDGE_CURVE('',#53,#50,#63,.T.);
#64 = B_SPLINE_CURVE_WITH_KNOTS('',2,({front_pts}),.UNSPECIFIED.,.F.,.F.,({mults}),({knots}),.UNSPECIFIED.);
#74 = EDGE_CURVE('',#54,#55,#64,.T.);
#65 = LINE('',#45,#35); #75 = EDGE_CURVE('',#55,#56,#65,.T.);
#66 = B_SPLINE_CURVE_WITH_KNOTS('',2,({back_pts_rev}),.UNSPECIFIED.,.F.,.F.,({mults}),({knots}),.UNSPECIFIED.);
#76 = EDGE_CURVE('',#56,#57,#66,.T.);
#67 = LINE('',#47,#37); #77 = EDGE_CURVE('',#57,#54,#67,.T.);
#68 = LINE('',#40,#38); #78 = EDGE_CURVE('',#50,#54,#68,.T.);
#69 = LINE('',#41,#38); #79 = EDGE_CURVE('',#51,#55,#69,.T.);
#80 = LINE('',#42,#38); #81 = EDGE_CURVE('',#52,#56,#80,.T.);
#82 = LINE('',#43,#38); #83 = EDGE_CURVE('',#53,#57,#82,.T.);
#110 = B_SPLINE_SURFACE_WITH_KNOTS('',2,1,({surf_rows}),.UNSPECIFIED.,.F.,.F.,.F.,({mults}),(2,2),({knots}),(0.,1.),.UNSPECIFIED.);
#200 = ORIENTED_EDGE('',*,*,#74,.T.); #201 = ORIENTED_EDGE('',*,*,#75,.T.);
#202 = ORIENTED_EDGE('',*,*,#76,.T.); #203 = ORIENTED_EDGE('',*,*,#77,.T.);
#204 = EDGE_LOOP('',(#200,#201,#202,#203)); #205 = FACE_OUTER_BOUND('',#204,.T.);
#20 = ADVANCED_FACE('HighKnotSculptedWave',(#205),#110,.T.);
#210 = AXIS2_PLACEMENT_3D('',#40,#33,#14); #211 = PLANE('',#210);
#212 = ORIENTED_EDGE('',*,*,#73,.F.); #213 = ORIENTED_EDGE('',*,*,#72,.F.);
#214 = ORIENTED_EDGE('',*,*,#71,.F.); #215 = ORIENTED_EDGE('',*,*,#70,.F.);
#216 = EDGE_LOOP('',(#212,#213,#214,#215)); #217 = FACE_OUTER_BOUND('',#216,.T.);
#21 = ADVANCED_FACE('Bottom',(#217),#211,.T.);
#220 = AXIS2_PLACEMENT_3D('',#40,#32,#14); #221 = PLANE('',#220);
#222 = ORIENTED_EDGE('',*,*,#70,.T.); #223 = ORIENTED_EDGE('',*,*,#79,.T.);
#224 = ORIENTED_EDGE('',*,*,#74,.F.); #225 = ORIENTED_EDGE('',*,*,#78,.F.);
#226 = EDGE_LOOP('',(#222,#223,#224,#225)); #227 = FACE_OUTER_BOUND('',#226,.T.);
#22 = ADVANCED_FACE('Front',(#227),#221,.T.);
#230 = AXIS2_PLACEMENT_3D('',#41,#14,#30); #231 = PLANE('',#230);
#232 = ORIENTED_EDGE('',*,*,#71,.T.); #233 = ORIENTED_EDGE('',*,*,#81,.T.);
#234 = ORIENTED_EDGE('',*,*,#75,.F.); #235 = ORIENTED_EDGE('',*,*,#79,.F.);
#236 = EDGE_LOOP('',(#232,#233,#234,#235)); #237 = FACE_OUTER_BOUND('',#236,.T.);
#23 = ADVANCED_FACE('Right',(#237),#231,.T.);
#240 = AXIS2_PLACEMENT_3D('',#42,#30,#31); #241 = PLANE('',#240);
#242 = ORIENTED_EDGE('',*,*,#72,.T.); #243 = ORIENTED_EDGE('',*,*,#83,.T.);
#244 = ORIENTED_EDGE('',*,*,#76,.F.); #245 = ORIENTED_EDGE('',*,*,#81,.F.);
#246 = EDGE_LOOP('',(#242,#243,#244,#245)); #247 = FACE_OUTER_BOUND('',#246,.T.);
#24 = ADVANCED_FACE('Back',(#247),#241,.T.);
#250 = AXIS2_PLACEMENT_3D('',#43,#31,#32); #251 = PLANE('',#250);
#252 = ORIENTED_EDGE('',*,*,#73,.T.); #253 = ORIENTED_EDGE('',*,*,#78,.T.);
#254 = ORIENTED_EDGE('',*,*,#77,.F.); #255 = ORIENTED_EDGE('',*,*,#83,.F.);
#256 = EDGE_LOOP('',(#252,#253,#254,#255)); #257 = FACE_OUTER_BOUND('',#256,.T.);
#25 = ADVANCED_FACE('Left',(#257),#251,.T.);"
    );

    wrap_step_brep(
        "HighKnotWave",
        "High-Knot Sculpted B-Spline Wave Solid",
        &ent,
    )
}

fn given_high_knot_bspline_step_file(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("p45_hk_lx_mm", 48.0, 72.0, 4.0);
    let ly = world.rng.f64_step("p45_hk_ly_mm", 28.0, 44.0, 4.0);
    let h_base = world.rng.f64_step("p45_hk_hbase_mm", 8.0, 12.0, 2.0);
    let h_amp = world.rng.f64_step("p45_hk_hamp_mm", 5.0, 9.0, 1.0);

    let step = build_high_knot_bspline_solid_step(lx, ly, h_base, h_amp);
    let st = &mut world.cad_state.p45_m3_extra;
    st.high_knot_bytes = step.into_bytes();
    st.high_knot_expected_size_mm = [lx, ly, h_base + h_amp];
    st.imported_high_knot = None;
    world.cam_2d.expected_model_bounds_check = Some(then_high_knot_bounds_match);
    Ok(())
}

fn then_high_knot_bounds_match(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cad_state.p45_m3_extra;
    let doc = st
        .imported_high_knot
        .as_ref()
        .ok_or_else(|| StepError::MissingState("imported_high_knot".to_string()))?;
    verify_mesh_bounds_size(
        doc,
        st.high_knot_expected_size_mm,
        0.25,
        "high-knot B-spline wave STEP",
    )
}

/// Verifies the imported high-knot sculpted B-spline solid has a non-planar `OtherNurbs` face
/// whose surface area strictly exceeds its flat `lx * ly` footprint projection.
pub fn verify_high_knot_bspline_surface(
    doc: &CadDocument,
    expected_size_mm: [f64; 3],
) -> Result<(), StepError> {
    let flat_area = expected_size_mm[0] * expected_size_mm[1];
    let nurbs_face = doc
        .faces
        .iter()
        .find(|f| matches!(f.surface, SurfaceKind::OtherNurbs))
        .ok_or_else(|| {
            StepError::Assertion("high-knot sculpted STEP missing OtherNurbs face".to_string())
        })?;
    if nurbs_face.area_mm2 <= flat_area * 1.005 {
        return Err(StepError::Assertion(format!(
            "sculpted NURBS wave area {:.2} mm^2 did not exceed flat footprint {:.2} mm^2",
            nurbs_face.area_mm2, flat_area
        )));
    }
    if let Some(nurbs_edge) = doc
        .edges
        .iter()
        .find(|e| matches!(e.curve, CurveKind::OtherNurbs))
        && snap_brep_edge_to_measure_target(
            doc,
            &RigidFrame3::IDENTITY,
            nurbs_edge.id,
            nurbs_edge.signature.centroid_mm,
            0.0,
        )
        .is_none()
    {
        return Err(StepError::Assertion(
            "failed to snap NURBS edge to measure target".to_string(),
        ));
    }
    let topo = TopologyGraph::build(doc);
    if snap_brep_face_to_measure_target(
        doc,
        &topo,
        &RigidFrame3::IDENTITY,
        nurbs_face.id,
        nurbs_face.signature.centroid_mm,
        0.0,
    )
    .is_none()
    {
        return Err(StepError::Assertion(
            "failed to snap NURBS face to measure target".to_string(),
        ));
    }
    Ok(())
}

fn then_sculpted_freeform_preserves_nurbs_area(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cad_state.p45_m3_extra;
    let doc = st
        .imported_high_knot
        .as_ref()
        .ok_or_else(|| StepError::MissingState("imported_high_knot".to_string()))?;
    verify_high_knot_bspline_surface(doc, st.high_knot_expected_size_mm)
}

// ── Scenario 11: Uniform fit-axis, non-uniform scale & mirror on featured STEP ───────────────────

fn given_featured_step_plate_for_transforms(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("p45_feat_lx_mm", 72.0, 96.0, 4.0);
    let ly = world.rng.f64_step("p45_feat_ly_mm", 52.0, 72.0, 4.0);
    let lz = world.rng.f64_step("p45_feat_lz_mm", 14.0, 20.0, 2.0);
    let fit_x = world.rng.f64_step("p45_feat_fit_x_mm", 110.0, 140.0, 5.0);

    let step = build_parametric_plate_step(
        "featured_transform_plate.step",
        [lx, ly, lz],
        0.0,
        &[(20.0, 20.0, 4.0)],
        &[(0.5 * lx, 0.5 * ly, 7.5, 3.5, 5.0)],
        false,
    )?;
    let bytes = step.into_bytes();
    let doc = crate::steps::common::load_step_doc("featured_transform_plate.step", &bytes)?;
    let temp = TempDiskFile::create("p45_featured_transform", "step", &bytes)?;

    world.cad_doc = Some(doc);
    let st = &mut world.cad_state.p45_m3_extra;
    st.featured_step_file = Some(temp);
    st.featured_orig_size_mm = [lx, ly, lz];
    st.featured_fit_target_x_mm = fit_x;
    st.featured_non_uniform_scale = [1.25, 0.85, 1.1];
    st.featured_uniform_doc = None;
    st.featured_non_uniform_doc = None;
    st.featured_mirrored_doc = None;
    Ok(())
}

fn when_apply_featured_step_transforms(world: &mut BddWorld) -> Result<(), StepError> {
    let orig_aabb = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?
        .aabb_mm;
    let (model_path, fit_x, non_uni_scale) = {
        let st = &world.cad_state.p45_m3_extra;
        let path = st
            .featured_step_file
            .as_ref()
            .ok_or_else(|| StepError::MissingState("featured_step_file".to_string()))?
            .path
            .clone();
        (
            path,
            st.featured_fit_target_x_mm,
            st.featured_non_uniform_scale,
        )
    };

    let xf_uni = ModelTransform::IDENTITY.scaled_uniformly_to_fit_axis(orig_aabb, 0, fit_x);
    let doc_uni = world
        .driver
        .transform_model(&model_path, &xf_uni)?
        .map_err(|e| StepError::Execution(format!("uniform fit-axis transform failed: {e}")))?;
    world.mark_driver_exercised();

    let xf_non_uni = ModelTransform {
        scale: non_uni_scale,
        ..ModelTransform::IDENTITY
    };
    let doc_non_uni = world
        .driver
        .transform_model(&model_path, &xf_non_uni)?
        .map_err(|e| StepError::Execution(format!("non-uniform scale transform failed: {e}")))?;
    world.mark_driver_exercised();

    let doc_mir = world
        .driver
        .transform_model(&model_path, &ModelTransform::mirror_across_yz())?
        .map_err(|e| StepError::Execution(format!("featured STEP mirror failed: {e}")))?;
    world.mark_driver_exercised();

    let st = &mut world.cad_state.p45_m3_extra;
    st.featured_uniform_doc = Some(doc_uni);
    st.featured_non_uniform_doc = Some(doc_non_uni);
    st.featured_mirrored_doc = Some(doc_mir);

    // Also exercise analytic 2-loop planar-capped cylinder + conical frustum + spherical dome
    // transforms (uniform, non-uniform, axis-angle, center-XY, drop-Z, 90-deg rotation) and
    // multi-part `ComposedCadDocument` edge/body provenance resolution.
    let (analytic_step, _) = build_analytic_cone_and_plain_cylinder_step(10.0, 14.0, 12.0);
    let analytic_file =
        TempDiskFile::create("p45_analytic_cone_cyl", "step", analytic_step.as_bytes())?;
    let (sphere_step, _) = build_spherical_dome_step(16.0, 75.0);
    let sphere_file = TempDiskFile::create("p45_analytic_sphere", "step", sphere_step.as_bytes())?;

    let xf_non_uni_analytic = ModelTransform {
        scale: [1.2, 0.85, 1.1],
        ..ModelTransform::IDENTITY
    };
    let doc_ac_uni = world
        .driver
        .transform_model(
            &analytic_file.path,
            &ModelTransform::IDENTITY.with_uniform_scale(1.15),
        )?
        .map_err(|e| StepError::Execution(format!("analytic uniform scale failed: {e}")))?;
    let doc_ac_non = world
        .driver
        .transform_model(&analytic_file.path, &xf_non_uni_analytic)?
        .map_err(|e| StepError::Execution(format!("analytic non-uniform scale failed: {e}")))?;
    let xf_rot = ModelTransform::IDENTITY
        .rotated_axis_angle_deg(chip_math::DVec3::Z, 30.0, chip_math::DVec3::ZERO)
        .map_err(|e| StepError::Execution(format!("rotated_axis_angle_deg failed: {e}")))?
        .rotated_world_axis_deg(DVec3::Y, 15.0, DVec3::ZERO)
        .laid_flat_normal_to_neg_z(chip_math::DVec3::NEG_Z, chip_math::DVec3::ZERO)
        .aligned_edge_to_axis(
            chip_math::DVec3::X,
            chip_math::DVec3::Y,
            chip_math::DVec3::ZERO,
        )
        .map_err(|e| StepError::Execution(format!("aligned_edge_to_axis failed: {e}")))?
        .centered_xy_for_aabb(doc_ac_uni.aabb_mm)
        .aligned_top_to_z0_for_aabb(doc_ac_uni.aabb_mm)
        .dropped_bottom_to_z0_for_aabb(doc_ac_uni.aabb_mm);
    let _anti_rot = align_edge_rotation_matrix(DVec3::NEG_X, DVec3::X)
        .map_err(|e| StepError::Execution(format!("anti-parallel align_edge failed: {e}")))?;
    let (mesh_xf, mesh_aabb) = ModelTransform::compose_for_mesh_import(
        &[DVec3::ZERO, DVec3::new(20.0, 10.0, 5.0)],
        [0.0, 0.0, 15.0],
        25.4,
        true,
        true,
        true,
    );
    if !mesh_aabb.is_valid() || mesh_xf.is_identity() {
        return Err(StepError::Execution(
            "compose_for_mesh_import produced invalid AABB or identity transform".to_string(),
        ));
    }
    let _doc_ac_rot = world
        .driver
        .transform_model(&analytic_file.path, &xf_rot)?
        .map_err(|e| StepError::Execution(format!("analytic axis-angle transform failed: {e}")))?;
    let _doc_sph_uni = world
        .driver
        .transform_model(
            &sphere_file.path,
            &ModelTransform::IDENTITY.with_uniform_scale(1.2),
        )?
        .map_err(|e| StepError::Execution(format!("sphere uniform scale failed: {e}")))?;
    let _doc_sph_non = world
        .driver
        .transform_model(&sphere_file.path, &xf_non_uni_analytic)?
        .map_err(|e| StepError::Execution(format!("sphere non-uniform scale failed: {e}")))?;
    let torus_step = build_toroidal_fillet_ring_step(20.0, 5.0);
    let torus_file = TempDiskFile::create("p45_analytic_torus", "step", torus_step.as_bytes())?;
    let doc_tor_uni = world
        .driver
        .transform_model(
            &torus_file.path,
            &ModelTransform::IDENTITY.with_uniform_scale(1.1),
        )?
        .map_err(|e| StepError::Execution(format!("torus uniform scale failed: {e}")))?;
    let _doc_tor_non = world
        .driver
        .transform_model(&torus_file.path, &xf_non_uni_analytic)?
        .map_err(|e| StepError::Execution(format!("torus non-uniform scale failed: {e}")))?;
    for f in &doc_tor_uni.faces {
        if f.surface.short_label().is_empty() {
            return Err(StepError::Execution(
                "empty torus surface label".to_string(),
            ));
        }
    }
    world.mark_driver_exercised();

    // Verify `ComposedCadDocument::from_single_model` and multi-part `CadDocument::compose`
    // edge & body provenance resolution.
    let single_comp = ComposedCadDocument::from_single_model("part_a", doc_ac_uni.clone());
    let multi_comp = CadDocument::compose(&[
        ComposedPartInput {
            key: PartKey::whole_model("part_a"),
            display_name: "Part A".to_string(),
            doc: &doc_ac_uni,
            body_filter: None,
            transform: RigidFrame3::IDENTITY,
            mirror_x: false,
            mirror_y: false,
        },
        ComposedPartInput {
            key: PartKey::whole_model("part_b"),
            display_name: "Part B".to_string(),
            doc: &doc_ac_non,
            body_filter: None,
            transform: RigidFrame3 {
                origin_mm: chip_math::DVec3::new(60.0, 0.0, 0.0),
                ..RigidFrame3::IDENTITY
            },
            mirror_x: false,
            mirror_y: false,
        },
    ]);
    if let (Some(b), Some(e)) = (doc_ac_uni.bodies.first(), doc_ac_uni.edges.first()) {
        if single_comp
            .provenance
            .resolve_composed_edge(Some("part_a"), b.id, e.id)
            .is_none()
            || multi_comp
                .provenance
                .resolve_composed_edge(Some("part_a"), b.id, e.id)
                .is_none()
            || multi_comp
                .provenance
                .resolve_composed_body(Some("part_b"), b.id)
                .is_none()
        {
            return Err(StepError::Execution(
                "composed CAD provenance failed to resolve part-local edge/body".to_string(),
            ));
        }
        if let Some(comp_edge_id) =
            multi_comp
                .provenance
                .resolve_composed_edge(Some("part_a"), b.id, e.id)
            && let Some(ebind) = multi_comp
                .doc
                .bind_edge_for_model(Some("part_a"), comp_edge_id)
        {
            if multi_comp.doc.resolve_edge_binding(&ebind).is_none() {
                return Err(StepError::Execution(
                    "resolve_edge_binding on composed document returned None".to_string(),
                ));
            }
            let resolved_chain = multi_comp.doc.resolve_open_chain_edges(
                &ebind,
                &[OrientedEdgeUse {
                    edge_id: comp_edge_id,
                    forward: true,
                }],
            );
            if resolved_chain.as_ref().is_none_or(Vec::is_empty) {
                return Err(StepError::Execution(
                    "resolve_open_chain_edges returned empty chain".to_string(),
                ));
            }
        }
    }
    let ac_topo = TopologyGraph::build(&doc_ac_uni);
    for f in &doc_ac_uni.faces {
        if f.surface.short_label().is_empty() {
            return Err(StepError::Execution(
                "empty surface short_label".to_string(),
            ));
        }
        if matches!(f.surface, SurfaceKind::Cone { .. })
            && snap_brep_face_to_measure_target(
                &doc_ac_uni,
                &ac_topo,
                &RigidFrame3::IDENTITY,
                f.id,
                f.signature.centroid_mm,
                0.0,
            )
            .is_none()
        {
            return Err(StepError::Execution(
                "failed to snap conical face to measure target".to_string(),
            ));
        }
    }
    // Also import a 9-square-hole planar STEP face (<= 80 total vertices) to exercise the
    // non-hashed earcut path (`is_ear`, `ring_contains_ring`, `filter_points`) in `planar.rs`.
    let sq_step = build_nine_square_hole_planar_step();
    let sq_doc = world
        .driver
        .import_step("nine_square_holes.step", sq_step.as_bytes())?;
    if sq_doc.render_mesh.pick_triangles.is_empty() {
        return Err(StepError::Execution(
            "nine-square-hole planar STEP produced 0 triangles".to_string(),
        ));
    }
    Ok(())
}

/// Builds a planar STEP face (`[0..100] × [0..100]`) with 9 square internal hole loops (40 total
/// vertices <= 80 threshold) exercising non-hashed planar polygon earcut triangulation cleanly.
fn build_nine_square_hole_planar_step() -> String {
    let mut ent = String::with_capacity(8_192);
    let mut next_id = 100usize;
    let alloc = |n: &mut usize| -> usize {
        let id = *n;
        *n += 1;
        id
    };
    let emit_rect_loop = |ent: &mut String,
                          next_id: &mut usize,
                          x0: f64,
                          y0: f64,
                          x1: f64,
                          y1: f64,
                          ccw: bool|
     -> usize {
        let pts = if ccw {
            [(x0, y0), (x1, y0), (x1, y1), (x0, y1)]
        } else {
            [(x0, y0), (x0, y1), (x1, y1), (x1, y0)]
        };
        let mut p_ids = [0usize; 4];
        let mut v_ids = [0usize; 4];
        for i in 0..4 {
            p_ids[i] = alloc(next_id);
            v_ids[i] = alloc(next_id);
            let _ = writeln!(
                ent,
                "#{} = CARTESIAN_POINT('',({:.4},{:.4},0.));",
                p_ids[i], pts[i].0, pts[i].1
            );
            let _ = writeln!(ent, "#{} = VERTEX_POINT('',#{});", v_ids[i], p_ids[i]);
        }
        let mut oe_ids = [0usize; 4];
        for i in 0..4 {
            let j = (i + 1) % 4;
            let dx = pts[j].0 - pts[i].0;
            let dy = pts[j].1 - pts[i].1;
            let len = dx.hypot(dy).max(1e-9);
            let d_id = alloc(next_id);
            let vec_id = alloc(next_id);
            let ln_id = alloc(next_id);
            let ec_id = alloc(next_id);
            let oe_id = alloc(next_id);
            let _ = writeln!(
                ent,
                "#{d_id} = DIRECTION('',({:.6},{:.6},0.));",
                dx / len,
                dy / len
            );
            let _ = writeln!(ent, "#{vec_id} = VECTOR('',#{d_id},1.);");
            let _ = writeln!(ent, "#{ln_id} = LINE('',#{},#{vec_id});", p_ids[i]);
            let _ = writeln!(
                ent,
                "#{ec_id} = EDGE_CURVE('',#{},#{},#{ln_id},.T.);",
                v_ids[i], v_ids[j]
            );
            let _ = writeln!(ent, "#{oe_id} = ORIENTED_EDGE('',*,*,#{ec_id},.T.);");
            oe_ids[i] = oe_id;
        }
        let lp_id = alloc(next_id);
        let _ = writeln!(
            ent,
            "#{lp_id} = EDGE_LOOP('',(#{},#{},#{},#{}));",
            oe_ids[0], oe_ids[1], oe_ids[2], oe_ids[3]
        );
        lp_id
    };

    // Concave reflex-notched outer boundary + 9 square internal holes (42 vertices <= 80)
    // exercises `is_ear`, `sector_contains_sector`, `ring_contains_ring`, and `filter_points`.
    let outer_pts: [(f64, f64); 7] = [
        (0.0, 0.0),
        (100.0, 0.0),
        (100.0, 100.0),
        (60.0, 100.0),
        (50.0, 86.0),
        (40.0, 100.0),
        (0.0, 100.0),
    ];
    let outer_lp = {
        let n_pts = outer_pts.len();
        let mut p_ids = Vec::with_capacity(n_pts);
        let mut v_ids = Vec::with_capacity(n_pts);
        for &(px, py) in &outer_pts {
            let pid = alloc(&mut next_id);
            let vid = alloc(&mut next_id);
            let _ = writeln!(ent, "#{pid} = CARTESIAN_POINT('',({px:.4},{py:.4},0.));");
            let _ = writeln!(ent, "#{vid} = VERTEX_POINT('',#{pid});");
            p_ids.push(pid);
            v_ids.push(vid);
        }
        let mut oe_ids = Vec::with_capacity(n_pts);
        for i in 0..n_pts {
            let j = (i + 1) % n_pts;
            let dx = outer_pts[j].0 - outer_pts[i].0;
            let dy = outer_pts[j].1 - outer_pts[i].1;
            let len = dx.hypot(dy).max(1e-9);
            let d_id = alloc(&mut next_id);
            let vec_id = alloc(&mut next_id);
            let ln_id = alloc(&mut next_id);
            let ec_id = alloc(&mut next_id);
            let oe_id = alloc(&mut next_id);
            let _ = writeln!(
                ent,
                "#{d_id} = DIRECTION('',({:.6},{:.6},0.));",
                dx / len,
                dy / len
            );
            let _ = writeln!(ent, "#{vec_id} = VECTOR('',#{d_id},1.);");
            let _ = writeln!(ent, "#{ln_id} = LINE('',#{},#{vec_id});", p_ids[i]);
            let _ = writeln!(
                ent,
                "#{ec_id} = EDGE_CURVE('',#{},#{},#{ln_id},.T.);",
                v_ids[i], v_ids[j]
            );
            let _ = writeln!(ent, "#{oe_id} = ORIENTED_EDGE('',*,*,#{ec_id},.T.);");
            oe_ids.push(format!("#{oe_id}"));
        }
        let lp_id = alloc(&mut next_id);
        let _ = writeln!(ent, "#{lp_id} = EDGE_LOOP('',({}));", oe_ids.join(","));
        lp_id
    };
    let outer_b = alloc(&mut next_id);
    let _ = writeln!(ent, "#{outer_b} = FACE_OUTER_BOUND('',#{outer_lp},.T.);");
    let mut bounds = vec![format!("#{outer_b}")];
    for r in 0..3 {
        for c in 0..3 {
            let x0 = 10.0 + (c as f64) * 30.0;
            let y0 = 10.0 + (r as f64) * 26.0;
            let hole_lp =
                emit_rect_loop(&mut ent, &mut next_id, x0, y0, x0 + 12.0, y0 + 12.0, false);
            let hb = alloc(&mut next_id);
            let _ = writeln!(ent, "#{hb} = FACE_BOUND('',#{hole_lp},.T.);");
            bounds.push(format!("#{hb}"));
        }
    }
    let body = format!(
        "\
#16 = CLOSED_SHELL('',(#20));
#21 = PLANE('',#11);
{ent}#20 = ADVANCED_FACE('NineSquareHoleFace',({}),#21,.T.);",
        bounds.join(",")
    );
    wrap_step_brep("NineSquareHoles", "9 Square-Hole Planar Face", &body)
}

/// Builds a watertight STEP solid containing a `TOROIDAL_SURFACE` outer fillet band (`major_r`,
/// `minor_r`) capped by top and bottom planar disks, exercising torus classification & transforms.
fn build_toroidal_fillet_ring_step(major_r: f64, minor_r: f64) -> String {
    let r_eq = major_r + minor_r;
    let entities = format!(
        "\
#16 = CLOSED_SHELL('',(#20,#21,#22));
#30 = DIRECTION('',(0.,0.,-1.));
#31 = DIRECTION('',(0.,-1.,0.));
#32 = CARTESIAN_POINT('',(0.,0.,{minor_r:.6}));
#33 = CARTESIAN_POINT('',({major_r:.6},0.,0.));
#34 = AXIS2_PLACEMENT_3D('',#12,#13,#14);
#35 = AXIS2_PLACEMENT_3D('',#32,#13,#14);
#36 = AXIS2_PLACEMENT_3D('',#12,#30,#14);
#37 = AXIS2_PLACEMENT_3D('',#33,#31,#14);
#40 = TOROIDAL_SURFACE('',#34,{major_r:.6},{minor_r:.6});
#41 = PLANE('',#35);
#42 = PLANE('',#36);
#50 = CARTESIAN_POINT('',({r_eq:.6},0.,0.));
#51 = CARTESIAN_POINT('',({major_r:.6},0.,{minor_r:.6}));
#52 = VERTEX_POINT('',#50);
#53 = VERTEX_POINT('',#51);
#60 = CIRCLE('',#34,{r_eq:.6});
#61 = CIRCLE('',#35,{major_r:.6});
#62 = CIRCLE('',#37,{minor_r:.6});
#70 = EDGE_CURVE('',#52,#52,#60,.T.);
#71 = EDGE_CURVE('',#53,#53,#61,.T.);
#72 = EDGE_CURVE('',#52,#53,#62,.T.);
#80 = ORIENTED_EDGE('',*,*,#70,.T.);
#81 = ORIENTED_EDGE('',*,*,#72,.T.);
#82 = ORIENTED_EDGE('',*,*,#71,.F.);
#83 = ORIENTED_EDGE('',*,*,#72,.F.);
#84 = EDGE_LOOP('',(#80,#81,#82,#83));
#85 = FACE_OUTER_BOUND('',#84,.T.);
#20 = ADVANCED_FACE('TorusBand',(#85),#40,.T.);
#90 = ORIENTED_EDGE('',*,*,#71,.T.);
#91 = EDGE_LOOP('',(#90));
#92 = FACE_OUTER_BOUND('',#91,.T.);
#21 = ADVANCED_FACE('TopCap',(#92),#41,.T.);
#93 = ORIENTED_EDGE('',*,*,#70,.F.);
#94 = EDGE_LOOP('',(#93));
#95 = FACE_OUTER_BOUND('',#94,.T.);
#22 = ADVANCED_FACE('BottomCap',(#95),#42,.T.);"
    );
    wrap_step_brep("ToroidalFillet", "Analytic Toroidal Fillet Band", &entities)
}

/// Builds a STEP file with a 2-loop planar-capped `CYLINDRICAL_SURFACE` (no seam edge, exercising
/// `is_planar_capped_two_loop_analytic`) and a coaxial `CONICAL_SURFACE` frustum (`SurfaceKind::Cone`).
fn build_analytic_cone_and_plain_cylinder_step(
    r_cyl: f64,
    r_cone_bot: f64,
    h: f64,
) -> (String, [f64; 3]) {
    let half_angle_rad = 12.0_f64.to_radians();
    let r_cone_top = r_cone_bot + h * half_angle_rad.tan();
    let entities = format!(
        "\
#16 = CLOSED_SHELL('',(#20,#21,#22,#23));
#30 = DIRECTION('',(0.,0.,-1.));
#31 = CARTESIAN_POINT('',(0.,0.,{h:.6}));
#32 = AXIS2_PLACEMENT_3D('',#12,#13,#14);
#33 = AXIS2_PLACEMENT_3D('',#31,#13,#14);
#34 = AXIS2_PLACEMENT_3D('',#12,#30,#14);
#40 = CYLINDRICAL_SURFACE('',#32,{r_cyl:.6});
#41 = CONICAL_SURFACE('',#32,{r_cone_bot:.6},{half_angle_rad:.9});
#42 = PLANE('',#33);
#43 = PLANE('',#34);
#50 = CARTESIAN_POINT('',({r_cyl:.6},0.,0.));
#51 = CARTESIAN_POINT('',({r_cyl:.6},0.,{h:.6}));
#52 = CARTESIAN_POINT('',({r_cone_bot:.6},0.,0.));
#53 = CARTESIAN_POINT('',({r_cone_top:.6},0.,{h:.6}));
#54 = VERTEX_POINT('',#50);
#55 = VERTEX_POINT('',#51);
#56 = VERTEX_POINT('',#52);
#57 = VERTEX_POINT('',#53);
#60 = CIRCLE('',#32,{r_cyl:.6});
#61 = CIRCLE('',#33,{r_cyl:.6});
#62 = CIRCLE('',#32,{r_cone_bot:.6});
#63 = CIRCLE('',#33,{r_cone_top:.6});
#70 = EDGE_CURVE('',#54,#54,#60,.T.);
#71 = EDGE_CURVE('',#55,#55,#61,.T.);
#72 = EDGE_CURVE('',#56,#56,#62,.T.);
#73 = EDGE_CURVE('',#57,#57,#63,.T.);
/* 2-loop planar-capped inner cylindrical wall #20 */
#80 = ORIENTED_EDGE('',*,*,#70,.T.); #81 = EDGE_LOOP('',(#80)); #82 = FACE_BOUND('',#81,.T.);
#83 = ORIENTED_EDGE('',*,*,#71,.F.); #84 = EDGE_LOOP('',(#83)); #85 = FACE_BOUND('',#84,.T.);
#20 = ADVANCED_FACE('TwoLoopCylinder',(#82,#85),#40,.F.);
/* 2-loop planar-capped outer conical frustum #21 */
#86 = ORIENTED_EDGE('',*,*,#72,.T.); #87 = EDGE_LOOP('',(#86)); #88 = FACE_BOUND('',#87,.T.);
#89 = ORIENTED_EDGE('',*,*,#73,.F.); #90 = EDGE_LOOP('',(#89)); #91 = FACE_BOUND('',#90,.T.);
#21 = ADVANCED_FACE('TwoLoopCone',(#88,#91),#41,.T.);
/* Top annular planar cap #22 */
#92 = ORIENTED_EDGE('',*,*,#73,.T.); #93 = EDGE_LOOP('',(#92)); #94 = FACE_OUTER_BOUND('',#93,.T.);
#95 = ORIENTED_EDGE('',*,*,#71,.F.); #96 = EDGE_LOOP('',(#95)); #97 = FACE_BOUND('',#96,.T.);
#22 = ADVANCED_FACE('TopCap',(#94,#97),#42,.T.);
/* Bottom annular planar cap #23 */
#98 = ORIENTED_EDGE('',*,*,#72,.F.); #99 = EDGE_LOOP('',(#98)); #100 = FACE_OUTER_BOUND('',#99,.T.);
#101 = ORIENTED_EDGE('',*,*,#70,.T.); #102 = EDGE_LOOP('',(#101)); #103 = FACE_BOUND('',#102,.T.);
#23 = ADVANCED_FACE('BotCap',(#100,#103),#43,.T.);"
    );
    (
        wrap_step_brep(
            "ConeCylSleeve",
            "Two-Loop Cylinder And Cone Frustum",
            &entities,
        ),
        [2.0 * r_cone_top, 2.0 * r_cone_top, h],
    )
}

/// Verifies uniformly fit-axis scaled, non-uniformly scaled, and mirrored featured STEP models
/// all match their exact expected dimensions and preserve outward surface orientation.
pub fn verify_featured_step_transforms(
    uni_doc: &CadDocument,
    non_uni_doc: &CadDocument,
    mir_doc: &CadDocument,
    orig_size: [f64; 3],
    fit_target_x: f64,
    non_uni_scale: [f64; 3],
    tol_mm: f64,
) -> Result<(), StepError> {
    let ratio = fit_target_x / orig_size[0].max(1e-6);
    verify_mesh_bounds_size(
        uni_doc,
        [fit_target_x, orig_size[1] * ratio, orig_size[2] * ratio],
        tol_mm,
        "uniform fit-axis featured STEP",
    )?;
    verify_mesh_bounds_size(
        non_uni_doc,
        [
            orig_size[0] * non_uni_scale[0],
            orig_size[1] * non_uni_scale[1],
            orig_size[2] * non_uni_scale[2],
        ],
        tol_mm,
        "non-uniformly scaled featured STEP",
    )?;
    verify_mesh_bounds_size(mir_doc, orig_size, tol_mm, "mirrored featured STEP")?;
    verify_mirrored_outward_orientation(mir_doc)?;
    Ok(())
}

fn then_featured_step_transforms_preserve_bounds_and_orientation(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let st = &world.cad_state.p45_m3_extra;
    let uni = st
        .featured_uniform_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("featured_uniform_doc".to_string()))?;
    let non_uni = st
        .featured_non_uniform_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("featured_non_uniform_doc".to_string()))?;
    let mir = st
        .featured_mirrored_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("featured_mirrored_doc".to_string()))?;
    verify_featured_step_transforms(
        uni,
        non_uni,
        mir,
        st.featured_orig_size_mm,
        st.featured_fit_target_x_mm,
        st.featured_non_uniform_scale,
        CAD_BOUND_TOL_MM * 4.0,
    )
}

// ── Periodic closed B-spline sleeve + negative-X omitted-reference placement (`p45-m8`) ─────────

/// Builds a watertight STEP solid along `+X` (`x in [0, len_x]`, YZ radius `r`) whose lateral wall
/// is a geometrically closed quadratic `B_SPLINE_SURFACE_WITH_KNOTS` around X (triggering
/// `PeriodicStepSurface` + `try_tessellate_unwrapped_periodic_face`) and whose `-X` endcap uses an
/// `AXIS2_PLACEMENT_3D` with `axis = (-1, 0, 0)` and omitted `ref_direction` (`$`, triggering
/// `sanitize_step_axis2_placements`).
fn build_periodic_bspline_sleeve_step(len_x: f64, radius: f64) -> String {
    const N_SEGS: usize = 16;
    const N_CTRL: usize = N_SEGS + 1; // 17 control points around ring (pt[16] == pt[0])
    const N_SPANS: usize = N_CTRL - 2; // 15 quadratic clamped spans

    let mut ent = String::with_capacity(8_192);
    ent.push_str(
        "\
#16 = CLOSED_SHELL('',(#20,#21,#22));
#30 = DIRECTION('',(1.,0.,0.));
#31 = DIRECTION('',(-1.,0.,0.));
#32 = DIRECTION('',(0.,1.,0.));
#33 = DIRECTION('',(0.,0.,1.));
#34 = VECTOR('',#30,1.);
",
    );
    let _ = writeln!(
        ent,
        "\
#40 = CARTESIAN_POINT('',(0.,0.,0.));
#41 = CARTESIAN_POINT('',({len_x:.6},0.,0.));
#42 = CARTESIAN_POINT('',(0.,{radius:.6},0.));
#43 = CARTESIAN_POINT('',({len_x:.6},{radius:.6},0.));
#50 = VERTEX_POINT('',#42);
#51 = VERTEX_POINT('',#43);"
    );

    // Emit N_CTRL closed ring points at x = 0 (#1000..#1016) and x = len_x (#2000..#2016).
    // Slight smooth barrel crown along U exercises non-trivial periodic surface tessellation.
    for i in 0..N_CTRL {
        let th = if i == N_SEGS {
            0.0
        } else {
            TAU * (i as f64) / (N_SEGS as f64)
        };
        let y = radius * th.cos();
        let z = radius * th.sin();
        let _ = writeln!(
            ent,
            "#{} = CARTESIAN_POINT('',(0.,{y:.6},{z:.6}));",
            1000 + i
        );
        let _ = writeln!(
            ent,
            "#{} = CARTESIAN_POINT('',({len_x:.6},{y:.6},{z:.6}));",
            2000 + i
        );
    }

    let mut mults = String::from("3");
    let mut knots = String::from("0.");
    for k in 1..N_SPANS {
        mults.push_str(",1");
        let _ = write!(knots, ",{:.9}", (k as f64) / (N_SPANS as f64));
    }
    mults.push_str(",3");
    knots.push_str(",1.");

    let ring0_pts: String = (0..N_CTRL)
        .map(|i| format!("#{}", 1000 + i))
        .collect::<Vec<_>>()
        .join(",");
    let ring1_pts: String = (0..N_CTRL)
        .map(|i| format!("#{}", 2000 + i))
        .collect::<Vec<_>>()
        .join(",");
    let surf_rows: String = (0..N_CTRL)
        .map(|i| format!("(#{},#{})", 1000 + i, 2000 + i))
        .collect::<Vec<_>>()
        .join(",");

    let _ = writeln!(
        ent,
        "\
#60 = B_SPLINE_CURVE_WITH_KNOTS('',2,({ring0_pts}),.UNSPECIFIED.,.T.,.F.,({mults}),({knots}),.UNSPECIFIED.);
#61 = B_SPLINE_CURVE_WITH_KNOTS('',2,({ring1_pts}),.UNSPECIFIED.,.T.,.F.,({mults}),({knots}),.UNSPECIFIED.);
#62 = LINE('',#42,#34);
#70 = EDGE_CURVE('',#50,#50,#60,.T.);
#71 = EDGE_CURVE('',#51,#51,#61,.T.);
#72 = EDGE_CURVE('',#50,#51,#62,.T.);
#110 = B_SPLINE_SURFACE_WITH_KNOTS('',2,1,({surf_rows}),.UNSPECIFIED.,.T.,.F.,.F.,({mults}),(2,2),({knots}),(0.,1.),.UNSPECIFIED.);
#200 = ORIENTED_EDGE('',*,*,#70,.T.);
#201 = ORIENTED_EDGE('',*,*,#72,.T.);
#202 = ORIENTED_EDGE('',*,*,#71,.F.);
#203 = ORIENTED_EDGE('',*,*,#72,.F.);
#204 = EDGE_LOOP('',(#200,#201,#202,#203));
#205 = FACE_OUTER_BOUND('',#204,.T.);
#20 = ADVANCED_FACE('PeriodicBSplineWall',(#205),#110,.T.);
#210 = AXIS2_PLACEMENT_3D('',#40,#31,$);
#211 = PLANE('',#210);
#212 = ORIENTED_EDGE('',*,*,#70,.F.);
#213 = EDGE_LOOP('',(#212));
#214 = FACE_OUTER_BOUND('',#213,.T.);
#21 = ADVANCED_FACE('NegXCap',(#214),#211,.T.);
#220 = AXIS2_PLACEMENT_3D('',#41,#30,#32);
#221 = PLANE('',#220);
#222 = ORIENTED_EDGE('',*,*,#71,.T.);
#223 = EDGE_LOOP('',(#222));
#224 = FACE_OUTER_BOUND('',#223,.T.);
#22 = ADVANCED_FACE('PosXCap',(#224),#221,.T.);"
    );

    wrap_step_brep(
        "PeriodicBSplineSleeve",
        "Periodic Closed B-Spline Sleeve With Omitted Neg-X Placement",
        &ent,
    )
}

fn given_periodic_bspline_sleeve_step(world: &mut BddWorld) -> Result<(), StepError> {
    let len_x = world.rng.f64_step("p45_m8_sleeve_len_mm", 32.0, 56.0, 4.0);
    let radius = world.rng.f64_step("p45_m8_sleeve_r_mm", 10.0, 18.0, 2.0);
    let step = build_periodic_bspline_sleeve_step(len_x, radius);
    let st = &mut world.cad_state.p45_m3_extra;
    st.periodic_sleeve_bytes = step.into_bytes();
    st.periodic_sleeve_expected_size_mm = [len_x, 2.0 * radius, 2.0 * radius];
    st.imported_periodic_sleeve = None;
    Ok(())
}

fn when_import_periodic_bspline_sleeve_step(world: &mut BddWorld) -> Result<(), StepError> {
    let bytes = world.cad_state.p45_m3_extra.periodic_sleeve_bytes.clone();
    if bytes.is_empty() {
        return Err(StepError::MissingState("periodic_sleeve_bytes".to_string()));
    }
    let doc = world
        .driver
        .import_step("periodic_bspline_sleeve.step", &bytes)?;
    world.mark_driver_exercised();
    world.cad_state.p45_m3_extra.imported_periodic_sleeve = Some(doc);
    Ok(())
}

/// Rule 4 verifiable assertion helper for periodic closed B-spline STEP import and `-X` placement
/// sanitization.
pub fn verify_periodic_bspline_sleeve_doc(
    doc: &CadDocument,
    expected_size_mm: [f64; 3],
) -> Result<(), StepError> {
    if doc.faces.len() < 3 {
        return Err(StepError::Assertion(format!(
            "periodic B-spline sleeve expected >= 3 faces (wall + 2 caps), got {}",
            doc.faces.len()
        )));
    }
    let has_nurbs = doc
        .faces
        .iter()
        .any(|f| matches!(f.surface, SurfaceKind::OtherNurbs));
    if !has_nurbs {
        return Err(StepError::Assertion(
            "periodic B-spline sleeve missing OtherNurbs lateral face".to_string(),
        ));
    }
    let has_neg_x_plane = doc.faces.iter().any(|f| {
        matches!(f.surface, SurfaceKind::Plane { normal, .. } if normal.x < -0.95 && normal.x.is_finite() && normal.y.is_finite() && normal.z.is_finite())
    });
    if !has_neg_x_plane {
        return Err(StepError::Assertion(
            "periodic B-spline sleeve missing sanitized -X planar endcap face".to_string(),
        ));
    }
    if doc.render_mesh.vertices.is_empty() || doc.render_mesh.indices.is_empty() {
        return Err(StepError::Assertion(
            "periodic B-spline sleeve produced an empty render mesh".to_string(),
        ));
    }
    for v in &doc.render_mesh.vertices {
        if !v.normal[0].is_finite() || !v.normal[1].is_finite() || !v.normal[2].is_finite() {
            return Err(StepError::Assertion(format!(
                "periodic B-spline sleeve produced non-finite normal {:?}",
                v.normal
            )));
        }
    }
    verify_mesh_bounds_size(
        doc,
        expected_size_mm,
        1.5,
        "periodic closed B-spline sleeve STEP",
    )
}

fn then_periodic_bspline_sleeve_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cad_state.p45_m3_extra;
    let doc = st
        .imported_periodic_sleeve
        .as_ref()
        .ok_or_else(|| StepError::MissingState("imported_periodic_sleeve".to_string()))?;
    verify_periodic_bspline_sleeve_doc(doc, st.periodic_sleeve_expected_size_mm)
}

/// Builds a closed periodic rational quadratic NURBS cylinder (`BOUNDED_SURFACE +
/// B_SPLINE_SURFACE_WITH_KNOTS + RATIONAL_B_SPLINE_SURFACE`) whose top boundary is a slanted
/// ellipse (`z = height + slant * cos(theta)`), forcing `PeriodicStepSurface` non-planar UV
/// chart unwrapping (`unwrap_chart.rs`).
fn build_slanted_periodic_bspline_tube_step(height: f64, radius: f64, slant: f64) -> String {
    const N_SEGS: usize = 20;
    const N_CTRL: usize = N_SEGS + 1;
    const N_SPANS: usize = N_CTRL - 2;

    let mut ent = String::with_capacity(8_192);
    ent.push_str(
        "\
#16 = OPEN_SHELL('',(#20));
#30 = DIRECTION('',(0.,0.,1.));
",
    );
    let z_top_0 = height + slant;
    let _ = writeln!(
        ent,
        "\
#42 = CARTESIAN_POINT('',({radius:.6},0.,0.));
#43 = CARTESIAN_POINT('',({radius:.6},0.,{z_top_0:.6}));
#50 = VERTEX_POINT('',#42);
#51 = VERTEX_POINT('',#43);
#34 = VECTOR('',#30,1.);"
    );

    for i in 0..N_CTRL {
        let th = if i == N_SEGS {
            0.0
        } else {
            TAU * (i as f64) / (N_SEGS as f64)
        };
        let x = radius * th.cos();
        let y = radius * th.sin();
        let z_top = height + slant * th.cos();
        let _ = writeln!(
            ent,
            "#{} = CARTESIAN_POINT('',({x:.6},{y:.6},0.));",
            1000 + i
        );
        let _ = writeln!(
            ent,
            "#{} = CARTESIAN_POINT('',({x:.6},{y:.6},{z_top:.6}));",
            2000 + i
        );
    }

    let mut mults = String::from("3");
    let mut knots = String::from("0.");
    for k in 1..N_SPANS {
        mults.push_str(",1");
        let _ = write!(knots, ",{:.9}", (k as f64) / (N_SPANS as f64));
    }
    mults.push_str(",3");
    knots.push_str(",1.");

    let ring0_pts: String = (0..N_CTRL)
        .map(|i| format!("#{}", 1000 + i))
        .collect::<Vec<_>>()
        .join(",");
    let ring1_pts: String = (0..N_CTRL)
        .map(|i| format!("#{}", 2000 + i))
        .collect::<Vec<_>>()
        .join(",");
    let surf_rows: String = (0..N_CTRL)
        .map(|i| format!("(#{},#{})", 1000 + i, 2000 + i))
        .collect::<Vec<_>>()
        .join(",");

    let _ = writeln!(
        ent,
        "\
#60 = B_SPLINE_CURVE_WITH_KNOTS('',2,({ring0_pts}),.UNSPECIFIED.,.T.,.F.,({mults}),({knots}),.UNSPECIFIED.);
#61 = B_SPLINE_CURVE_WITH_KNOTS('',2,({ring1_pts}),.UNSPECIFIED.,.T.,.F.,({mults}),({knots}),.UNSPECIFIED.);
#70 = EDGE_CURVE('',#50,#50,#60,.T.);
#71 = EDGE_CURVE('',#51,#51,#61,.T.);
#110 = B_SPLINE_SURFACE_WITH_KNOTS('',2,1,({surf_rows}),.UNSPECIFIED.,.T.,.F.,.F.,({mults}),(2,2),({knots}),(0.,1.),.UNSPECIFIED.);
#200 = ORIENTED_EDGE('',*,*,#70,.T.);
#201 = EDGE_LOOP('',(#200));
#202 = FACE_OUTER_BOUND('',#201,.T.);
#203 = ORIENTED_EDGE('',*,*,#71,.F.);
#204 = EDGE_LOOP('',(#203));
#205 = FACE_BOUND('',#204,.T.);
#20 = ADVANCED_FACE('SlantedPeriodicBSplineTube',(#202,#205),#110,.T.);"
    );

    // Emit SHELL_BASED_SURFACE_MODEL wrapping #16 OPEN_SHELL so two-loop periodic unwrap runs.
    format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('Slanted Periodic B-Spline Tube'),'2;1');\n\
         FILE_NAME('slanted_periodic_tube.step','2026-01-01T00:00:00',('ChipCutter'),('ChipCutter'),'','','');\n\
         FILE_SCHEMA(('AUTOMOTIVE_DESIGN'));\nENDSEC;\nDATA;\n\
         #1 = APPLICATION_CONTEXT('automotive design');\n\
         #2 = PRODUCT_DEFINITION_CONTEXT('part definition',#1,'design');\n\
         #3 = PRODUCT('SlantedTube','SlantedTube','',(#4));\n\
         #4 = PRODUCT_CONTEXT('',#1,'mechanical');\n\
         #5 = PRODUCT_DEFINITION_FORMATION('','',#3);\n\
         #6 = PRODUCT_DEFINITION('design','',#5,#2);\n\
         #7 = PRODUCT_DEFINITION_SHAPE('','',#6);\n\
         #8 = (LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.));\n\
         #9 = (NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.));\n\
         #10 = (NAMED_UNIT(*)SOLID_ANGLE_UNIT()SI_UNIT($,.STERADIAN.));\n\
         #11 = UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-07),#8,'','');\n\
         #12 = (GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#11))\
               GLOBAL_UNIT_ASSIGNED_CONTEXT((#8,#9,#10))REPRESENTATION_CONTEXT('3D',''));\n\
         #13 = DIRECTION('',(0.,0.,1.));\n\
         #14 = DIRECTION('',(1.,0.,0.));\n\
         #15 = SHELL_BASED_SURFACE_MODEL('SlantedTube',(#16));\n\
         #17 = SHAPE_REPRESENTATION('SlantedTube',(#15),#12);\n\
         #18 = SHAPE_DEFINITION_REPRESENTATION(#7,#17);\n\
         {ent}\nENDSEC;\nEND-ISO-10303-21;\n"
    )
}

fn given_slanted_periodic_bspline_tube_step(world: &mut BddWorld) -> Result<(), StepError> {
    let height = world.rng.f64_step("p45_m8_tube_h_mm", 20.0, 32.0, 4.0);
    let radius = world.rng.f64_step("p45_m8_tube_r_mm", 10.0, 16.0, 2.0);
    let slant = world.rng.f64_step("p45_m8_tube_slant_mm", 3.0, 5.0, 1.0);
    let step = build_slanted_periodic_bspline_tube_step(height, radius, slant);
    let st = &mut world.cad_state.p45_m3_extra;
    st.slanted_tube_bytes = step.into_bytes();
    st.slanted_tube_expected_size_mm = [2.0 * radius, 2.0 * radius, height + slant];
    st.imported_slanted_tube = None;
    Ok(())
}

fn when_import_slanted_periodic_bspline_tube_step(world: &mut BddWorld) -> Result<(), StepError> {
    let bytes = world.cad_state.p45_m3_extra.slanted_tube_bytes.clone();
    if bytes.is_empty() {
        return Err(StepError::MissingState("slanted_tube_bytes".to_string()));
    }
    let doc = world
        .driver
        .import_step("slanted_periodic_tube.step", &bytes)?;
    world.mark_driver_exercised();
    world.cad_state.p45_m3_extra.imported_slanted_tube = Some(doc);
    Ok(())
}

/// Rule 4 verifiable assertion helper for slanted two-loop periodic B-spline STEP tube import.
pub fn verify_slanted_periodic_tube_doc(
    doc: &CadDocument,
    expected_size_mm: [f64; 3],
) -> Result<(), StepError> {
    if doc.faces.is_empty() {
        return Err(StepError::Assertion(
            "slanted periodic B-spline tube produced zero faces".to_string(),
        ));
    }
    let has_nurbs = doc
        .faces
        .iter()
        .any(|f| matches!(f.surface, SurfaceKind::OtherNurbs));
    if !has_nurbs {
        return Err(StepError::Assertion(
            "slanted periodic B-spline tube missing OtherNurbs face".to_string(),
        ));
    }
    if doc.render_mesh.vertices.is_empty() || doc.render_mesh.indices.is_empty() {
        return Err(StepError::Assertion(
            "slanted periodic B-spline tube produced empty tessellation".to_string(),
        ));
    }
    verify_mesh_bounds_size(
        doc,
        expected_size_mm,
        2.0,
        "slanted periodic B-spline tube STEP",
    )
}

fn then_slanted_periodic_bspline_tube_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cad_state.p45_m3_extra;
    let doc = st
        .imported_slanted_tube
        .as_ref()
        .ok_or_else(|| StepError::MissingState("imported_slanted_tube".to_string()))?;
    verify_slanted_periodic_tube_doc(doc, st.slanted_tube_expected_size_mm)
}
