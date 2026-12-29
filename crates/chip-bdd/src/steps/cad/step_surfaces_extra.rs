//! Extended `chip-cad` STEP surface & transform BDD steps:
//! - High-knot (`> 64` knots) sculpted freeform B-spline STEP solid (`step_surfaces_picking_and_topology.feature`)
//! - Uniform fit-axis scaling, non-uniform scaling, and YZ-plane mirroring of a featured STEP plate
//! - Periodic closed B-spline sleeve with negative-X omitted-reference placement (`periodic_bspline_and_placement_step.feature`)
//! - Slanted-cap closed periodic B-spline tube

use std::{collections::BTreeMap, f64::consts::TAU, fmt::Write as _};

use chip_cad::{CadDocument, CadMeasureTargetSpec, ModelTransform};
#[cfg(test)]
use chip_cad::{
    CurveKind, SurfaceKind, TopologyGraph, snap_brep_edge_to_measure_target,
    snap_brep_face_to_measure_target,
};
#[cfg(test)]
use chip_math::RigidFrame3;

#[cfg(test)]
use super::mesh_formats::verify_mesh_bounds_size;
#[cfg(test)]
use super::step_topology::verify_mirrored_outward_orientation;
use super::{
    mesh_formats::cad_doc_to_binary_stl_bytes,
    state::{CAD_BOUND_TOL_MM, TempDiskFile},
    step_topology::wrap_step_brep,
};
use crate::{
    builders::geometry::build_parametric_plate_step,
    registry::{StepError, StepRegistry},
    steps::params::FeaturedStepTransformKind,
    template::StepArgs,
    world::BddWorld,
};

/// Scenario state for high-knot B-spline, featured STEP transforms, and periodic B-spline sleeves.
#[derive(Debug, Default)]
pub struct StepSurfacesExtraP45State {
    // High-knot sculpted B-spline solid
    pub high_knot_bytes: Vec<u8>,
    pub high_knot_expected_size_mm: [f64; 3],
    pub imported_high_knot: Option<CadDocument>,

    // Uniform fit-axis, non-uniform scale, and mirror transforms on featured STEP
    pub featured_step_file: Option<TempDiskFile>,
    pub featured_orig_size_mm: [f64; 3],
    pub featured_fit_target_x_mm: f64,
    pub featured_non_uniform_scale: [f64; 3],
    pub featured_uniform_doc: Option<CadDocument>,
    pub featured_non_uniform_doc: Option<CadDocument>,
    pub featured_mirrored_doc: Option<CadDocument>,

    // Periodic closed B-spline sleeve + negative-X omitted-ref placement
    pub periodic_sleeve_bytes: Vec<u8>,
    pub periodic_sleeve_expected_size_mm: [f64; 3],
    pub imported_periodic_sleeve: Option<CadDocument>,
    pub slanted_tube_bytes: Vec<u8>,
    pub slanted_tube_expected_size_mm: [f64; 3],
    pub imported_slanted_tube: Option<CadDocument>,
}

impl StepSurfacesExtraP45State {
    #[must_use]
    pub fn clone_pure_snapshot(&self) -> Option<Self> {
        if self.featured_step_file.is_some() {
            return None;
        }
        Some(Self {
            high_knot_bytes: self.high_knot_bytes.clone(),
            high_knot_expected_size_mm: self.high_knot_expected_size_mm,
            imported_high_knot: self.imported_high_knot.clone(),
            featured_step_file: None,
            featured_orig_size_mm: self.featured_orig_size_mm,
            featured_fit_target_x_mm: self.featured_fit_target_x_mm,
            featured_non_uniform_scale: self.featured_non_uniform_scale,
            featured_uniform_doc: self.featured_uniform_doc.clone(),
            featured_non_uniform_doc: self.featured_non_uniform_doc.clone(),
            featured_mirrored_doc: self.featured_mirrored_doc.clone(),
            periodic_sleeve_bytes: self.periodic_sleeve_bytes.clone(),
            periodic_sleeve_expected_size_mm: self.periodic_sleeve_expected_size_mm,
            imported_periodic_sleeve: self.imported_periodic_sleeve.clone(),
            slanted_tube_bytes: self.slanted_tube_bytes.clone(),
            slanted_tube_expected_size_mm: self.slanted_tube_expected_size_mm,
            imported_slanted_tube: self.imported_slanted_tube.clone(),
        })
    }
}

pub(super) fn register(reg: &mut StepRegistry) {
    // High-knot sculpted B-spline solid
    reg.given(
        "a high-knot sculpted freeform B-spline STEP file on disk with generated dimensions",
        given_high_knot_bspline_step_file,
    );
    reg.then(
        "the sculpted freeform STEP model preserves its non-planar NURBS surface area",
        then_sculpted_freeform_preserves_nurbs_area,
    );

    // Featured STEP plate transforms (single-transform outline)
    reg.given(
        "a featured STEP plate file on disk with cylindrical bores, corner fillets, and generated dimensions",
        given_featured_step_plate_for_transforms,
    );
    reg.when_param(
        "I apply the {transform:FeaturedStepTransformKind} transform to the featured STEP model",
        when_apply_featured_step_transform,
    );
    reg.then_param(
        "the {transform:FeaturedStepTransformKind} featured STEP model preserves its expected bounds and outward surface orientation",
        then_featured_step_transform_verified,
    );

    // Periodic closed B-spline sleeve + negative-X omitted-ref placement
    reg.given_template(
        "a periodic closed B-spline STEP sleeve file of length {len_x:VarNum} mm and radius {radius:VarNum} mm with a negative-X omitted-reference placement on disk",
        given_periodic_bspline_sleeve_step,
    );
    reg.when(
        "I import the periodic B-spline STEP file",
        when_import_periodic_bspline_sleeve_step,
    );
    reg.then_template(
        "the periodic B-spline STEP sleeve has bounding dimensions {lx:VarNum} by {ly:VarNum} by {lz:VarNum} mm with outward surface normals and a closed periodic seam",
        then_periodic_bspline_sleeve_verified,
    );
    reg.given_template(
        "a slanted-cap periodic closed B-spline STEP tube file of height {height:VarNum} mm and radius {radius:VarNum} mm on disk",
        given_slanted_periodic_bspline_tube_step,
    );
    reg.when(
        "I import the slanted-cap periodic B-spline STEP tube file",
        when_import_slanted_periodic_bspline_tube_step,
    );
    reg.then_template(
        "the slanted-cap periodic B-spline STEP tube has radial span {dia:VarNum} mm, finite height above {height:VarNum} mm, and non-planar periodic tessellation",
        then_slanted_periodic_bspline_tube_verified,
    );
}

/// Builds a watertight STEP solid `[0..lx] × [0..ly] × [0..(h_base + h_amp)]` whose top face is a
/// smooth quadratic `B_SPLINE_SURFACE_WITH_KNOTS` with `66` control points (`69` clamped knots >
/// `HIGH_KNOT_COUNT_THRESHOLD = 64`) forming a sinusoidal sculpted wave along X.
fn build_high_knot_bspline_solid_step(lx: f64, ly: f64, h_base: f64, h_amp: f64) -> String {
    const N_CTRL: usize = 66;
    const N_SPANS: usize = N_CTRL - 2;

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

fn inspect_step_bytes_with_topology(
    world: &mut BddWorld,
    file_name: &str,
    bytes: &[u8],
    doc: &CadDocument,
) -> Result<crate::driver::measurement_queries_types::CadModelInspectionReport, StepError> {
    let files = BTreeMap::new();
    let env = crate::driver::measurement_queries_types::DriverQueryEnv {
        project: None,
        cad_doc: Some(doc),
        primary_model_bytes: Some((file_name, bytes)),
        model_files: &files,
        cad_revision: world.cad_revision,
        toolpath_cache: &world.toolpath_cache,
        sim_results: &[],
        tool_library: None,
        project_dir: None,
        has_simulated_setup: false,
    };
    let rep = world
        .driver
        .query_cad_inspection(&env, None, true, None)?
        .map_err(|e| {
            StepError::Assertion(format!("query_cad_inspection('{file_name}') failed: {e}"))
        })?;
    world.mark_driver_exercised();
    Ok(rep)
}

fn then_high_knot_bounds_match(world: &mut BddWorld) -> Result<(), StepError> {
    let (bytes, doc, expected) = {
        let st = &world.cad_state.p45_m3_extra;
        (
            st.high_knot_bytes.clone(),
            st.imported_high_knot
                .clone()
                .ok_or_else(|| StepError::MissingState("imported_high_knot".to_string()))?,
            st.high_knot_expected_size_mm,
        )
    };
    let rep = inspect_step_bytes_with_topology(world, "high_knot_bspline_wave.step", &bytes, &doc)?;
    let sz = rep.size_mm;
    if (sz[0] - expected[0]).abs() > 0.25
        || (sz[1] - expected[1]).abs() > 0.25
        || (sz[2] - expected[2]).abs() > 0.25
    {
        return Err(StepError::Assertion(format!(
            "high-knot B-spline wave STEP: bounds ({:.3}, {:.3}, {:.3}) mm differ from expected ({:.3}, {:.3}, {:.3}) mm",
            sz[0], sz[1], sz[2], expected[0], expected[1], expected[2]
        )));
    }
    Ok(())
}

/// Verifies the imported high-knot sculpted B-spline solid has a non-planar `OtherNurbs` face
/// whose surface area strictly exceeds its flat `lx * ly` footprint projection.
#[cfg(test)]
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
    let (bytes, doc, expected_size) = {
        let st = &world.cad_state.p45_m3_extra;
        (
            st.high_knot_bytes.clone(),
            st.imported_high_knot
                .clone()
                .ok_or_else(|| StepError::MissingState("imported_high_knot".to_string()))?,
            st.high_knot_expected_size_mm,
        )
    };
    let rep = inspect_step_bytes_with_topology(world, "high_knot_bspline_wave.step", &bytes, &doc)?;
    let flat_area = expected_size[0] * expected_size[1];
    let topo = rep.faces_topology.as_ref().ok_or_else(|| {
        StepError::Assertion("high-knot sculpted STEP missing faces_topology".to_string())
    })?;
    let nurbs_face = topo
        .iter()
        .find(|f| f.surface_kind == "nurbs")
        .ok_or_else(|| {
            StepError::Assertion("high-knot sculpted STEP missing nurbs face".to_string())
        })?;
    world.record_observation(
        "high_knot.nurbs_area_mm2",
        format!("{:.2}", nurbs_face.area_mm2),
    );
    if nurbs_face.area_mm2 <= flat_area * 1.005 {
        return Err(StepError::Assertion(format!(
            "sculpted NURBS wave area {:.2} mm^2 did not exceed flat footprint {flat_area:.2} mm^2",
            nurbs_face.area_mm2
        )));
    }
    let empty_files = BTreeMap::new();
    let env = crate::driver::measurement_queries_types::DriverQueryEnv {
        project: None,
        cad_doc: Some(&doc),
        primary_model_bytes: Some(("high_knot_bspline_wave.step", &bytes)),
        model_files: &empty_files,
        cad_revision: world.cad_revision,
        toolpath_cache: &world.toolpath_cache,
        sim_results: &[],
        tool_library: None,
        project_dir: None,
        has_simulated_setup: false,
    };
    let _meas = world
        .driver
        .query_cad_measure(
            &env,
            None,
            CadMeasureTargetSpec::Face {
                face_id: nurbs_face.face_id,
            },
            None,
        )?
        .map_err(|e| StepError::Assertion(format!("NURBS face query_cad_measure failed: {e}")))?;
    world.mark_driver_exercised();
    Ok(())
}

// ── Featured STEP plate transforms (single-transform outline) ────────────────────────────────────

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

fn when_apply_featured_step_transform(
    world: &mut BddWorld,
    transform: FeaturedStepTransformKind,
) -> Result<(), StepError> {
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

    match transform {
        FeaturedStepTransformKind::FitAxisScale => {
            let xf_uni = ModelTransform::IDENTITY.scaled_uniformly_to_fit_axis(orig_aabb, 0, fit_x);
            let doc_uni = world
                .driver
                .transform_model(&model_path, &xf_uni)?
                .map_err(|e| {
                    StepError::Execution(format!("uniform fit-axis transform failed: {e}"))
                })?;
            world.mark_driver_exercised();
            world.cad_state.p45_m3_extra.featured_uniform_doc = Some(doc_uni);
        }
        FeaturedStepTransformKind::NonUniformScale => {
            let xf_non_uni = ModelTransform {
                scale: non_uni_scale,
                ..ModelTransform::IDENTITY
            };
            let doc_non_uni = world
                .driver
                .transform_model(&model_path, &xf_non_uni)?
                .map_err(|e| {
                    StepError::Execution(format!("non-uniform scale transform failed: {e}"))
                })?;
            world.mark_driver_exercised();
            world.cad_state.p45_m3_extra.featured_non_uniform_doc = Some(doc_non_uni);
        }
        FeaturedStepTransformKind::YzMirror => {
            let xf_mir = ModelTransform::mirror_across_yz();
            let doc_mir = world
                .driver
                .transform_model(&model_path, &xf_mir)?
                .map_err(|e| StepError::Execution(format!("featured STEP mirror failed: {e}")))?;
            world.mark_driver_exercised();
            world.cad_state.p45_m3_extra.featured_mirrored_doc = Some(doc_mir);
        }
    }
    Ok(())
}

/// Verifies a single featured STEP transform (`fit-axis-scale`, `non-uniform-scale`, or `yz-mirror`)
/// preserves exact expected bounds and outward surface orientation.
#[cfg(test)]
pub fn verify_single_featured_step_transform(
    transform: FeaturedStepTransformKind,
    doc: &CadDocument,
    orig_size: [f64; 3],
    fit_target_x: f64,
    non_uni_scale: [f64; 3],
    tol_mm: f64,
) -> Result<(), StepError> {
    match transform {
        FeaturedStepTransformKind::FitAxisScale => {
            let ratio = fit_target_x / orig_size[0].max(1e-6);
            verify_mesh_bounds_size(
                doc,
                [fit_target_x, orig_size[1] * ratio, orig_size[2] * ratio],
                tol_mm,
                "uniform fit-axis featured STEP",
            )?;
            verify_mirrored_outward_orientation(doc)
        }
        FeaturedStepTransformKind::NonUniformScale => {
            verify_mesh_bounds_size(
                doc,
                [
                    orig_size[0] * non_uni_scale[0],
                    orig_size[1] * non_uni_scale[1],
                    orig_size[2] * non_uni_scale[2],
                ],
                tol_mm,
                "non-uniformly scaled featured STEP",
            )?;
            verify_mirrored_outward_orientation(doc)
        }
        FeaturedStepTransformKind::YzMirror => {
            verify_mesh_bounds_size(doc, orig_size, tol_mm, "mirrored featured STEP")?;
            verify_mirrored_outward_orientation(doc)
        }
    }
}

/// Legacy multi-document featured STEP transform verifier retained for unit test coverage.
#[cfg(test)]
pub fn verify_featured_step_transforms(
    uni_doc: &CadDocument,
    non_uni_doc: &CadDocument,
    mir_doc: &CadDocument,
    orig_size: [f64; 3],
    fit_target_x: f64,
    non_uni_scale: [f64; 3],
    tol_mm: f64,
) -> Result<(), StepError> {
    verify_single_featured_step_transform(
        FeaturedStepTransformKind::FitAxisScale,
        uni_doc,
        orig_size,
        fit_target_x,
        non_uni_scale,
        tol_mm,
    )?;
    verify_single_featured_step_transform(
        FeaturedStepTransformKind::NonUniformScale,
        non_uni_doc,
        orig_size,
        fit_target_x,
        non_uni_scale,
        tol_mm,
    )?;
    verify_single_featured_step_transform(
        FeaturedStepTransformKind::YzMirror,
        mir_doc,
        orig_size,
        fit_target_x,
        non_uni_scale,
        tol_mm,
    )
}

fn then_featured_step_transform_verified(
    world: &mut BddWorld,
    transform: FeaturedStepTransformKind,
) -> Result<(), StepError> {
    let (doc, orig_size, fit_target_x, non_uni_scale) = {
        let st = &world.cad_state.p45_m3_extra;
        let doc = match transform {
            FeaturedStepTransformKind::FitAxisScale => st
                .featured_uniform_doc
                .clone()
                .ok_or_else(|| StepError::MissingState("featured_uniform_doc".to_string()))?,
            FeaturedStepTransformKind::NonUniformScale => st
                .featured_non_uniform_doc
                .clone()
                .ok_or_else(|| StepError::MissingState("featured_non_uniform_doc".to_string()))?,
            FeaturedStepTransformKind::YzMirror => st
                .featured_mirrored_doc
                .clone()
                .ok_or_else(|| StepError::MissingState("featured_mirrored_doc".to_string()))?,
        };
        (
            doc,
            st.featured_orig_size_mm,
            st.featured_fit_target_x_mm,
            st.featured_non_uniform_scale,
        )
    };
    let stl_bytes = cad_doc_to_binary_stl_bytes(&doc);
    let rep =
        inspect_step_bytes_with_topology(world, "featured_transform_plate.stl", &stl_bytes, &doc)?;
    let expected = match transform {
        FeaturedStepTransformKind::FitAxisScale => {
            let ratio = fit_target_x / orig_size[0].max(1e-6);
            [fit_target_x, orig_size[1] * ratio, orig_size[2] * ratio]
        }
        FeaturedStepTransformKind::NonUniformScale => [
            orig_size[0] * non_uni_scale[0],
            orig_size[1] * non_uni_scale[1],
            orig_size[2] * non_uni_scale[2],
        ],
        FeaturedStepTransformKind::YzMirror => orig_size,
    };
    let tol = CAD_BOUND_TOL_MM * 4.0;
    let sz = rep.size_mm;
    world.record_observation(
        "featured_transform.size_mm",
        format!("{:.3} x {:.3} x {:.3}", sz[0], sz[1], sz[2]),
    );
    world.record_observation(
        "featured_transform.all_normals_outward",
        rep.all_face_normals_outward.to_string(),
    );
    if (sz[0] - expected[0]).abs() > tol
        || (sz[1] - expected[1]).abs() > tol
        || (sz[2] - expected[2]).abs() > tol
    {
        return Err(StepError::Assertion(format!(
            "{transform:?} featured STEP bounds ({:.3}, {:.3}, {:.3}) mm differ from expected ({:.3}, {:.3}, {:.3}) mm (tol {tol})",
            sz[0], sz[1], sz[2], expected[0], expected[1], expected[2]
        )));
    }
    if !rep.all_face_normals_outward
        || rep
            .mesh_summary
            .as_ref()
            .is_some_and(|ms| ms.signed_volume_mm3 <= 1.0)
    {
        return Err(StepError::Assertion(format!(
            "{transform:?} featured STEP reported inverted face normals"
        )));
    }
    Ok(())
}

// ── Periodic closed B-spline sleeve + negative-X omitted-reference placement ─────────────────────

pub(crate) fn build_periodic_bspline_sleeve_step(len_x: f64, radius: f64) -> String {
    const N_SEGS: usize = 16;
    const N_CTRL: usize = N_SEGS + 1;
    const N_SPANS: usize = N_CTRL - 2;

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

fn given_periodic_bspline_sleeve_step(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let len_x = args.var_num("len_x")?;
    let radius = args.var_num("radius")?;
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

#[cfg(test)]
fn quantize_pt(p: chip_math::DVec3) -> [i64; 3] {
    [
        (p.x * 100.0).round() as i64,
        (p.y * 100.0).round() as i64,
        (p.z * 100.0).round() as i64,
    ]
}

/// Verifies periodic closed B-spline STEP import, `-X` placement sanitization, outward-pointing
/// surface normals (positive signed volume + outward radial dot products on lateral NURBS wall),
/// and closed periodic seam continuity (0 open seam boundary edges along the lateral wall).
#[cfg(test)]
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
    let nurbs_face = doc
        .faces
        .iter()
        .find(|f| matches!(f.surface, SurfaceKind::OtherNurbs))
        .ok_or_else(|| {
            StepError::Assertion(
                "periodic B-spline sleeve missing OtherNurbs lateral face".to_string(),
            )
        })?;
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

    // 1. Outward-pointing normals: verify positive closed divergence-theorem signed volume AND
    //    outward radial dot products on lateral NURBS wall triangles.
    let mut signed_vol = 0.0_f64;
    let mut lateral_tris = 0usize;
    let mut inward_lateral_tris = 0usize;
    let mut lateral_edge_counts: BTreeMap<([i64; 3], [i64; 3]), usize> = BTreeMap::new();
    let x_min = doc.aabb_mm.min.x;
    let x_max = doc.aabb_mm.max.x;

    for t in &doc.render_mesh.pick_triangles {
        signed_vol += t.v0_mm.dot(t.v1_mm.cross(t.v2_mm)) / 6.0;
        if t.face_id == nurbs_face.id {
            lateral_tris += 1;
            let centroid = (t.v0_mm + t.v1_mm + t.v2_mm) / 3.0;
            let tri_n = (t.v1_mm - t.v0_mm)
                .cross(t.v2_mm - t.v0_mm)
                .normalize_or_zero();
            let radial = chip_math::DVec3::new(0.0, centroid.y, centroid.z);
            if radial.length() > 1e-3 && tri_n.dot(radial) <= 0.0 {
                inward_lateral_tris += 1;
            }
            for (a, b) in [(t.v0_mm, t.v1_mm), (t.v1_mm, t.v2_mm), (t.v2_mm, t.v0_mm)] {
                let qa = quantize_pt(a);
                let qb = quantize_pt(b);
                let key = if qa <= qb { (qa, qb) } else { (qb, qa) };
                *lateral_edge_counts.entry(key).or_insert(0) += 1;
            }
        }
    }

    if lateral_tris == 0 {
        return Err(StepError::Assertion(
            "periodic B-spline lateral wall produced zero pick triangles".to_string(),
        ));
    }
    if signed_vol <= 1.0 {
        return Err(StepError::Assertion(format!(
            "periodic B-spline sleeve has non-positive signed volume ({signed_vol:.3} mm^3); surface normals point inward"
        )));
    }
    if inward_lateral_tris > 0 {
        return Err(StepError::Assertion(format!(
            "periodic B-spline lateral wall has {inward_lateral_tris}/{lateral_tris} inward-facing triangles"
        )));
    }

    // 2. Closed periodic seam check: any open boundary edge on the lateral wall must lie strictly
    //    on one of the two end-cap rings (x ≈ x_min or x ≈ x_max), NOT along an interior seam!
    let mut open_seam_edges = 0usize;
    for ((qa, qb), count) in lateral_edge_counts {
        if count == 1 {
            let ax = (qa[0] as f64) / 100.0;
            let bx = (qb[0] as f64) / 100.0;
            let on_cap_lo = (ax - x_min).abs() < 0.25 && (bx - x_min).abs() < 0.25;
            let on_cap_hi = (ax - x_max).abs() < 0.25 && (bx - x_max).abs() < 0.25;
            if !on_cap_lo && !on_cap_hi {
                open_seam_edges += 1;
            }
        }
    }
    if open_seam_edges > 0 {
        return Err(StepError::Assertion(format!(
            "periodic B-spline sleeve has {open_seam_edges} open periodic seam boundary edge(s)"
        )));
    }

    verify_mesh_bounds_size(
        doc,
        expected_size_mm,
        1.5,
        "periodic closed B-spline sleeve STEP",
    )
}

fn then_periodic_bspline_sleeve_verified(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let expected = [
        args.var_num("lx")?,
        args.var_num("ly")?,
        args.var_num("lz")?,
    ];
    let (bytes, doc) = {
        let st = &world.cad_state.p45_m3_extra;
        (
            st.periodic_sleeve_bytes.clone(),
            st.imported_periodic_sleeve
                .clone()
                .ok_or_else(|| StepError::MissingState("imported_periodic_sleeve".to_string()))?,
        )
    };
    let rep =
        inspect_step_bytes_with_topology(world, "periodic_bspline_sleeve.step", &bytes, &doc)?;
    let topo = rep.faces_topology.as_ref().ok_or_else(|| {
        StepError::Assertion("periodic B-spline sleeve missing faces_topology".to_string())
    })?;
    world.record_observation(
        "periodic_sleeve_bounds_mm",
        format!(
            "{:.3} x {:.3} x {:.3}",
            rep.size_mm[0], rep.size_mm[1], rep.size_mm[2]
        ),
    );
    world.record_observation(
        "periodic_sleeve.all_normals_outward",
        rep.all_face_normals_outward.to_string(),
    );
    if rep.face_count < 3 || rep.freeform_face_count < 1 {
        return Err(StepError::Assertion(format!(
            "periodic B-spline sleeve expected >= 3 faces with >= 1 nurbs wall, got {} faces ({} nurbs)",
            rep.face_count, rep.freeform_face_count
        )));
    }
    let has_neg_x_cap = topo.iter().any(|f| {
        f.surface_kind == "plane"
            && f.normal_or_axis[0] < -0.95
            && f.normal_or_axis.iter().all(|c| c.is_finite())
    });
    if !has_neg_x_cap {
        return Err(StepError::Assertion(
            "periodic B-spline sleeve missing sanitized -X planar endcap face".to_string(),
        ));
    }
    if !rep.all_face_normals_outward {
        return Err(StepError::Assertion(
            "periodic B-spline sleeve reported inward-facing surface normals".to_string(),
        ));
    }
    let nurbs_periodic = topo.iter().find(|f| f.surface_kind == "nurbs");
    if nurbs_periodic.is_none_or(|f| !f.outward_normal_ok || f.area_mm2 <= 1.0) {
        return Err(StepError::Assertion(format!(
            "periodic B-spline sleeve lateral wall failed outward/area check: {nurbs_periodic:?}"
        )));
    }
    if topo
        .iter()
        .any(|f| f.is_periodic_surface && !f.periodic_seam_closed)
    {
        return Err(StepError::Assertion(
            "periodic B-spline sleeve reported an open periodic seam".to_string(),
        ));
    }
    let sz = rep.size_mm;
    if (sz[0] - expected[0]).abs() > 1.5
        || (sz[1] - expected[1]).abs() > 1.5
        || (sz[2] - expected[2]).abs() > 1.5
    {
        return Err(StepError::Assertion(format!(
            "periodic B-spline sleeve bounds ({:.3}, {:.3}, {:.3}) mm differ from expected ({:.3}, {:.3}, {:.3}) mm",
            sz[0], sz[1], sz[2], expected[0], expected[1], expected[2]
        )));
    }
    Ok(())
}

/// Builds a closed periodic rational quadratic NURBS cylinder whose top boundary is a slanted
/// ellipse (`z = height + slant * cos(theta)`), forcing non-planar UV chart unwrapping.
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

fn given_slanted_periodic_bspline_tube_step(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let height = args.var_num("height")?;
    let radius = args.var_num("radius")?;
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

/// Verifiable assertion helper for slanted two-loop periodic B-spline STEP tube import.
#[cfg(test)]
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

fn then_slanted_periodic_bspline_tube_verified(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let expected_dia = args.var_num("dia")?;
    let base_height = args.var_num("height")?;
    let (bytes, doc, expected_z) = {
        let st = &world.cad_state.p45_m3_extra;
        (
            st.slanted_tube_bytes.clone(),
            st.imported_slanted_tube
                .clone()
                .ok_or_else(|| StepError::MissingState("imported_slanted_tube".to_string()))?,
            st.slanted_tube_expected_size_mm[2],
        )
    };
    let rep = inspect_step_bytes_with_topology(world, "slanted_periodic_tube.step", &bytes, &doc)?;
    let sz = rep.size_mm;
    world.record_observation(
        "slanted_tube_bounds_mm",
        format!("{:.3} x {:.3} x {:.3}", sz[0], sz[1], sz[2]),
    );
    if rep.face_count == 0 || rep.freeform_face_count == 0 {
        return Err(StepError::Assertion(format!(
            "slanted periodic B-spline tube missing nurbs face (faces={}, nurbs={})",
            rep.face_count, rep.freeform_face_count
        )));
    }
    if !sz[2].is_finite() || sz[2] <= base_height {
        return Err(StepError::Assertion(format!(
            "slanted periodic tube Z span {:.3} mm must strictly exceed base height {base_height:.3} mm",
            sz[2]
        )));
    }
    if (sz[0] - expected_dia).abs() > 2.0
        || (sz[1] - expected_dia).abs() > 2.0
        || (sz[2] - expected_z).abs() > 2.0
    {
        return Err(StepError::Assertion(format!(
            "slanted periodic B-spline tube bounds ({:.3}, {:.3}, {:.3}) mm differ from expected ({expected_dia:.3}, {expected_dia:.3}, {expected_z:.3}) mm",
            sz[0], sz[1], sz[2]
        )));
    }
    Ok(())
}
