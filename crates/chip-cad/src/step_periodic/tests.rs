use std::f64::consts::PI;

use chip_fixtures::sample_periodic_helical_sweep_step;
use chip_math::DEFAULT_TESS_CHORD_TOL_MM;
use monstertruck_io::step::load::step_geometry::{
    BoundedCurve, BsplineCurve, BsplineSurface, Curve3D, KnotVector, MetricSpace, ParametricCurve,
    Point3, Surface,
};
use monstertruck_topology::compress::{CompressedEdge, CompressedTrimmedShell};

use super::periodic_surface::PeriodicStepSurface;
use super::trim_bounded_step_edges;
use crate::{CadKernel, MonstertruckKernel, SurfaceKind};

/// Wraps STEP B-rep geometry entities (`#16` and up) in a standard ISO-10303-21
/// AP214 millimeter header, boilerplate product/context `#1..#15`, and unit context `#900..#904`.
fn wrap_step_data(name: &str, desc: &str, entities: &str) -> String {
    let entities = entities.trim();
    format!(
        "\
ISO-10303-21;
HEADER;
FILE_DESCRIPTION(('{desc}'),'2;1');
FILE_NAME('{name}.step','2026-12-01T00:00:00',(''),(''),'ChipCutter','ChipCutter','');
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
#15 = MANIFOLD_SOLID_BREP('',#16);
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

#[test]
fn periodic_helical_sweep_step_trims_seam_edge_and_tessellates_full_watertight_solid() {
    let step = sample_periodic_helical_sweep_step();
    let doc = MonstertruckKernel
        .load_step_bytes(
            "helical_sweep.step",
            step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .expect("load periodic helical sweep STEP");

    assert_eq!(doc.bodies.len(), 1);
    assert_eq!(
        doc.faces.len(),
        3,
        "expected 1 helical wall + 2 planar end caps"
    );

    // Seam edge must be trimmed to Z ∈ [0, 40] (not protruding to untrimmed [-5, 45]).
    let seam_edge = doc
        .edges
        .iter()
        .find(|e| matches!(e.curve, crate::CurveKind::OtherNurbs))
        .expect("helical B-spline seam edge present");
    assert!(
        seam_edge.aabb_mm.min.z >= -0.05 && seam_edge.aabb_mm.max.z <= 40.05,
        "seam edge must be trimmed to Z ∈ [0, 40], got [{:.3}, {:.3}]",
        seam_edge.aabb_mm.min.z,
        seam_edge.aabb_mm.max.z
    );

    // Helical periodic NURBS face must cover the full Z ∈ [0, 40] span and full area
    // (arc length of helix centerline ≈ sqrt((12*π)² + 40²) ≈ 54.9 mm -> area ≈ 2π*4*54.9 ≈ 1380 mm²).
    let helix_face = doc
        .faces
        .iter()
        .find(|f| matches!(f.surface, SurfaceKind::OtherNurbs))
        .expect("helical NURBS face present");
    assert!(
        helix_face.area_mm2 > 1100.0 && helix_face.area_mm2 < 1700.0,
        "expected full helical tube area ~1380 mm², got {:.2} mm²",
        helix_face.area_mm2
    );
    assert!(
        helix_face.aabb_mm.min.z >= -0.1 && helix_face.aabb_mm.min.z <= 0.1,
        "helical face min Z should be ~0, got {:.3}",
        helix_face.aabb_mm.min.z
    );
    assert!(
        helix_face.aabb_mm.max.z >= 39.9 && helix_face.aabb_mm.max.z <= 40.1,
        "helical face max Z should be ~40, got {:.3}",
        helix_face.aabb_mm.max.z
    );

    // Divergence-theorem signed volume must be positive and match Cavalieri volume
    // π * r² * H = π * 16 * 40 ≈ 2010.62 mm³!
    let signed_vol_mm3: f64 = doc
        .render_mesh
        .pick_triangles
        .iter()
        .map(|t| t.v0_mm.dot(t.v1_mm.cross(t.v2_mm)) / 6.0)
        .sum();
    let expected_vol = PI * 16.0 * 40.0;
    let rel_err = (signed_vol_mm3 - expected_vol).abs() / expected_vol;
    assert!(
        rel_err < 0.03,
        "expected watertight signed volume ≈ {expected_vol:.2} mm³, got {signed_vol_mm3:.2} mm³ (rel_err={rel_err:.4})"
    );
}

#[test]
fn open_bspline_surface_is_not_classified_as_periodic() {
    let ku = KnotVector::bezier_knot(1);
    let kv = KnotVector::bezier_knot(1);
    let ctrl = vec![
        vec![Point3::new(0.0, 0.0, 0.0), Point3::new(0.0, 10.0, 0.0)],
        vec![Point3::new(10.0, 0.0, 0.0), Point3::new(10.0, 10.0, 2.0)],
    ];
    let bsp = BsplineSurface::new((ku, kv), ctrl);
    let surf = Surface::BsplineSurface(bsp);
    assert!(
        PeriodicStepSurface::try_from_surface(&surf).is_none(),
        "open B-spline patch must not be treated as periodic"
    );
}

#[test]
fn short_offset_origin_cylinder_stays_strictly_within_boundary_z_bounds() {
    // Reproduces the counterbore cylinder failure mode:
    // - R = 3.0 mm internal CYLINDRICAL_SURFACE with origin at Z = -0.25 (so placeholder
    //   v ∈ [0, 1] maps to Z ∈ [-0.25, +0.75]).
    // - ADVANCED_FACE same_sense = .F., FACE_BOUND orientation = .F.
    // - Single 5-edge seam-split wire bounded strictly to Z ∈ [0.0, 0.3], with two top
    //   semicircles at Z = 0.3, seam line traversed forward & backward at x = 7, and a
    //   closed full-circle bottom edge at Z = 0.0 shared with a planar bottom face.
    let step = wrap_step_data(
        "ShortCyl",
        "Short Offset-Origin Cylinder Regression",
        "\
#16 = CLOSED_SHELL('',(#20,#80));
#20 = ADVANCED_FACE('',(#21),#40,.F.);
#21 = FACE_BOUND('',#22,.F.);
#22 = EDGE_LOOP('',(#23,#24,#25,#26,#27));
#23 = ORIENTED_EDGE('',*,*,#30,.T.);
#24 = ORIENTED_EDGE('',*,*,#31,.F.);
#25 = ORIENTED_EDGE('',*,*,#32,.F.);
#26 = ORIENTED_EDGE('',*,*,#30,.F.);
#27 = ORIENTED_EDGE('',*,*,#33,.T.);
#30 = EDGE_CURVE('',#50,#51,#60,.T.);
#31 = EDGE_CURVE('',#52,#51,#61,.T.);
#32 = EDGE_CURVE('',#51,#52,#62,.T.);
#33 = EDGE_CURVE('',#50,#50,#63,.T.);
#40 = CYLINDRICAL_SURFACE('',#41,3.);
#41 = AXIS2_PLACEMENT_3D('',#42,#13,#14);
#42 = CARTESIAN_POINT('',(10.,10.,-0.25));
#50 = VERTEX_POINT('',#53);
#51 = VERTEX_POINT('',#54);
#52 = VERTEX_POINT('',#55);
#53 = CARTESIAN_POINT('',(7.,10.,0.));
#54 = CARTESIAN_POINT('',(7.,10.,0.3));
#55 = CARTESIAN_POINT('',(13.,10.,0.3));
#60 = LINE('',#64,#65);
#64 = CARTESIAN_POINT('',(7.,10.,-0.25));
#65 = VECTOR('',#13,1.);
#61 = CIRCLE('',#66,3.);
#66 = AXIS2_PLACEMENT_3D('',#67,#13,#14);
#67 = CARTESIAN_POINT('',(10.,10.,0.3));
#62 = CIRCLE('',#68,3.);
#68 = AXIS2_PLACEMENT_3D('',#67,#13,#14);
#63 = CIRCLE('',#69,3.);
#69 = AXIS2_PLACEMENT_3D('',#70,#13,#14);
#70 = CARTESIAN_POINT('',(10.,10.,0.));
#80 = ADVANCED_FACE('',(#81),#84,.F.);
#81 = FACE_BOUND('',#82,.F.);
#82 = EDGE_LOOP('',(#83));
#83 = ORIENTED_EDGE('',*,*,#33,.T.);
#84 = PLANE('',#69);",
    );

    let doc = MonstertruckKernel
        .load_step_bytes("short_cyl.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .expect("load short offset-origin cylinder STEP");

    assert!(
        doc.aabb_mm.min.z.abs() <= 1e-4,
        "document min Z must be 0.000 (no -0.250 placeholder overshoot), got {:.6}",
        doc.aabb_mm.min.z
    );
    assert!(
        (doc.aabb_mm.max.z - 0.3).abs() <= 1e-4,
        "document max Z must be 0.300 (no +0.750 placeholder overshoot), got {:.6}",
        doc.aabb_mm.max.z
    );

    let cyl_face = doc
        .faces
        .iter()
        .find(|f| matches!(f.surface, SurfaceKind::Cylinder { .. }))
        .expect("cylindrical face present");

    assert!(
        cyl_face.aabb_mm.min.z.abs() <= 1e-4 && (cyl_face.aabb_mm.max.z - 0.3).abs() <= 1e-4,
        "cylinder face Z bounds must stay strictly in [0.000, 0.300], got [{:.6}, {:.6}]",
        cyl_face.aabb_mm.min.z,
        cyl_face.aabb_mm.max.z
    );

    let expected_area = 2.0 * PI * 3.0 * 0.3;
    let rel_err = (cyl_face.area_mm2 - expected_area).abs() / expected_area;
    assert!(
        rel_err < 0.02,
        "expected cylinder area ≈ {expected_area:.3} mm², got {:.3} mm² (rel_err={rel_err:.4})",
        cyl_face.area_mm2
    );
}

#[test]
fn notched_split_cylinder_sleeve_tessellates_full_boundary_span_watertightly() {
    // Reproduces the notched hole sleeve failure mode:
    // - R = 1.55 mm internal CYLINDRICAL_SURFACE at (-10, -10, 5), axis (0, 0, -1),
    //   ref_dir (-1, 0, 0), same_sense = .F., FACE_BOUND orientation = .F.
    // - Single 7-edge seam-split loop spanning Z ∈ [1.75, 5.0]: a half-cylinder notch
    //   from Z = 4.4 to Z = 5.0 plus a full-circumference lower sleeve from Z = 1.75
    //   to Z = 4.4 with the seam edge at u = π traversed down and back up.
    let step = wrap_step_data(
        "NotchedCyl",
        "Notched Split Cylinder Sleeve Regression",
        "\
#16 = CLOSED_SHELL('',(#20,#80));
#20 = ADVANCED_FACE('',(#21),#40,.F.);
#21 = FACE_BOUND('',#22,.F.);
#22 = EDGE_LOOP('',(#23,#24,#25,#26,#27,#28,#29));
#23 = ORIENTED_EDGE('',*,*,#30,.T.);
#24 = ORIENTED_EDGE('',*,*,#31,.T.);
#25 = ORIENTED_EDGE('',*,*,#32,.F.);
#26 = ORIENTED_EDGE('',*,*,#31,.F.);
#27 = ORIENTED_EDGE('',*,*,#33,.T.);
#28 = ORIENTED_EDGE('',*,*,#34,.F.);
#29 = ORIENTED_EDGE('',*,*,#35,.F.);
#30 = EDGE_CURVE('',#50,#51,#60,.T.);
#31 = EDGE_CURVE('',#51,#52,#61,.T.);
#32 = EDGE_CURVE('',#52,#52,#62,.T.);
#33 = EDGE_CURVE('',#51,#53,#63,.T.);
#34 = EDGE_CURVE('',#54,#53,#64,.T.);
#35 = EDGE_CURVE('',#50,#54,#65,.T.);
#40 = CYLINDRICAL_SURFACE('',#41,1.55);
#41 = AXIS2_PLACEMENT_3D('',#42,#43,#44);
#42 = CARTESIAN_POINT('',(-10.,-10.,5.));
#43 = DIRECTION('',(0.,0.,-1.));
#44 = DIRECTION('',(-1.,0.,0.));
#50 = VERTEX_POINT('',#55);
#51 = VERTEX_POINT('',#56);
#52 = VERTEX_POINT('',#57);
#53 = VERTEX_POINT('',#58);
#54 = VERTEX_POINT('',#59);
#55 = CARTESIAN_POINT('',(-11.55,-10.,4.4));
#56 = CARTESIAN_POINT('',(-8.45,-10.,4.4));
#57 = CARTESIAN_POINT('',(-8.45,-10.,1.75));
#58 = CARTESIAN_POINT('',(-8.45,-10.,5.));
#59 = CARTESIAN_POINT('',(-11.55,-10.,5.));
#60 = CIRCLE('',#66,1.55);
#66 = AXIS2_PLACEMENT_3D('',#67,#43,#44);
#67 = CARTESIAN_POINT('',(-10.,-10.,4.4));
#61 = LINE('',#68,#69);
#68 = CARTESIAN_POINT('',(-8.45,-10.,5.));
#69 = VECTOR('',#43,1.);
#62 = CIRCLE('',#70,1.55);
#70 = AXIS2_PLACEMENT_3D('',#71,#43,#14);
#71 = CARTESIAN_POINT('',(-10.,-10.,1.75));
#63 = LINE('',#72,#73);
#72 = CARTESIAN_POINT('',(-8.45,-10.,0.8));
#73 = VECTOR('',#13,1.);
#64 = CIRCLE('',#74,1.55);
#74 = AXIS2_PLACEMENT_3D('',#42,#13,#14);
#65 = LINE('',#75,#73);
#75 = CARTESIAN_POINT('',(-11.55,-10.,0.8));
#80 = ADVANCED_FACE('',(#81),#84,.F.);
#81 = FACE_BOUND('',#82,.F.);
#82 = EDGE_LOOP('',(#83));
#83 = ORIENTED_EDGE('',*,*,#32,.T.);
#84 = PLANE('',#70);",
    );

    let doc = MonstertruckKernel
        .load_step_bytes(
            "notched_cyl.step",
            step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .expect("load notched split cylinder STEP");

    let cyl_face = doc
        .faces
        .iter()
        .find(|f| matches!(f.surface, SurfaceKind::Cylinder { .. }))
        .expect("cylindrical face present");

    assert!(
        (cyl_face.aabb_mm.min.z - 1.75).abs() <= 1e-4
            && (cyl_face.aabb_mm.max.z - 5.0).abs() <= 1e-4,
        "notched cylinder must cover full Z ∈ [1.750, 5.000], got [{:.6}, {:.6}]",
        cyl_face.aabb_mm.min.z,
        cyl_face.aabb_mm.max.z
    );

    let expected_area = 2.0 * PI * 1.55 * (4.4 - 1.75) + PI * 1.55 * (5.0 - 4.4);
    let rel_err = (cyl_face.area_mm2 - expected_area).abs() / expected_area;
    assert!(
        rel_err < 0.02,
        "expected notched cylinder area ≈ {expected_area:.3} mm², got {:.3} mm² (rel_err={rel_err:.4})",
        cyl_face.area_mm2
    );

    // Verify both the lower sleeve (Z < 4.4) and upper notch (Z > 4.4) have triangles.
    let lower_tris = doc
        .render_mesh
        .pick_triangles
        .iter()
        .filter(|t| t.face_id == cyl_face.id)
        .filter(|t| (t.v0_mm.z + t.v1_mm.z + t.v2_mm.z) / 3.0 < 4.4)
        .count();
    let upper_tris = doc
        .render_mesh
        .pick_triangles
        .iter()
        .filter(|t| t.face_id == cyl_face.id)
        .filter(|t| (t.v0_mm.z + t.v1_mm.z + t.v2_mm.z) / 3.0 > 4.4)
        .count();
    assert!(
        lower_tris > 100 && upper_tris > 20,
        "expected triangles in both lower sleeve ({lower_tris}) and upper notch ({upper_tris})"
    );
}

#[test]
fn axis2_placement_3d_neg_x_omitted_ref_direction_preserves_face_and_normal() {
    // Reproduces the `-X` plane drop bug: `AXIS2_PLACEMENT_3D` with `axis = (-1, 0, 0)`
    // and omitted `ref_direction = $` previously caused `monstertruck-io 0.4.2` to pick
    // `fallback = (+1, 0, 0)` and emit `NaN` basis vectors, dropping the face.
    let step = wrap_step_data(
        "NegXPlane",
        "Neg-X Axis2Placement3D Regression",
        "\
#16 = CLOSED_SHELL('',(#20));
#20 = ADVANCED_FACE('',(#21),#40,.T.);
#21 = FACE_BOUND('',#22,.T.);
#22 = EDGE_LOOP('',(#23,#24,#25,#26));
#23 = ORIENTED_EDGE('',*,*,#30,.T.);
#24 = ORIENTED_EDGE('',*,*,#31,.T.);
#25 = ORIENTED_EDGE('',*,*,#32,.T.);
#26 = ORIENTED_EDGE('',*,*,#33,.T.);
#30 = EDGE_CURVE('',#50,#51,#60,.T.);
#31 = EDGE_CURVE('',#51,#52,#61,.T.);
#32 = EDGE_CURVE('',#52,#53,#62,.T.);
#33 = EDGE_CURVE('',#53,#50,#63,.T.);
#40 = PLANE('',#41);
#41 = AXIS2_PLACEMENT_3D('',#42,#43,$);
#42 = CARTESIAN_POINT('',(-22.5,0.,-5.));
#43 = DIRECTION('',(-1.,0.,0.));
#50 = VERTEX_POINT('',#54);
#51 = VERTEX_POINT('',#55);
#52 = VERTEX_POINT('',#56);
#53 = VERTEX_POINT('',#57);
#54 = CARTESIAN_POINT('',(-22.5,-5.,-10.));
#55 = CARTESIAN_POINT('',(-22.5,-5.,0.));
#56 = CARTESIAN_POINT('',(-22.5,5.,0.));
#57 = CARTESIAN_POINT('',(-22.5,5.,-10.));
#60 = LINE('',#54,#64);
#64 = VECTOR('',#13,1.);
#61 = LINE('',#55,#65);
#65 = VECTOR('',#68,1.);
#62 = LINE('',#56,#66);
#66 = VECTOR('',#69,1.);
#63 = LINE('',#57,#67);
#67 = VECTOR('',#70,1.);
#68 = DIRECTION('',(0.,1.,0.));
#69 = DIRECTION('',(0.,0.,-1.));
#70 = DIRECTION('',(0.,-1.,0.));",
    );

    let doc = MonstertruckKernel
        .load_step_bytes(
            "neg_x_plane.step",
            step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .expect("load -X plane STEP with omitted ref_direction");

    assert_eq!(doc.faces.len(), 1);
    let face = &doc.faces[0];
    let tri_count = doc
        .render_mesh
        .pick_triangles
        .iter()
        .filter(|t| t.face_id == face.id)
        .count();
    assert!(
        tri_count >= 2,
        "expected tessellated -X plane, got {tri_count} tris"
    );
    assert!(
        (face.area_mm2 - 100.0).abs() < 0.05,
        "expected 10×10 = 100.0 mm² plane area, got {:.3}",
        face.area_mm2
    );
    assert!(
        (face.aabb_mm.min.x + 22.5).abs() < 1e-4 && (face.aabb_mm.max.x + 22.5).abs() < 1e-4,
        "expected plane at X = -22.5, got [{:.4}, {:.4}]",
        face.aabb_mm.min.x,
        face.aabb_mm.max.x
    );
    match face.surface {
        SurfaceKind::Plane { normal, .. } => {
            assert!(
                (normal.x + 1.0).abs() < 1e-5 && normal.y.abs() < 1e-5 && normal.z.abs() < 1e-5,
                "expected outward normal (-1, 0, 0), got {normal:?}"
            );
        }
        other => panic!("expected SurfaceKind::Plane, got {other:?}"),
    }
}

#[test]
fn closed_bspline_edge_with_v1_on_seam_and_seam_wrap_trims_forward_arc() {
    // Closed degree-1 B-spline polygon around the unit square in XY, t ∈ [0.0, 4.0]:
    // t=0: (1,0,0), t=1: (0,1,0), t=2: (-1,0,0), t=3: (0,-1,0), t=4: (1,0,0).
    let kv = KnotVector::from(vec![0.0, 0.0, 1.0, 2.0, 3.0, 4.0, 4.0]);
    let ctrl = vec![
        Point3::new(1.0, 0.0, 0.0),
        Point3::new(0.0, 1.0, 0.0),
        Point3::new(-1.0, 0.0, 0.0),
        Point3::new(0.0, -1.0, 0.0),
        Point3::new(1.0, 0.0, 0.0),
    ];
    let closed_curve = Curve3D::BsplineCurve(BsplineCurve::new(kv, ctrl));

    // Edge 0: v0 at t=3.0 (0,-1,0), v1 on closed seam t=0.0==4.0 (1,0,0).
    // Must trim forward [3.0 .. 4.0] (1 segment in quadrant IV), NOT reversed [0.0 .. 3.0].
    // Edge 1: v0 at t=3.0 (0,-1,0), v1 at t=1.0 (0,1,0) — wraps across seam t=4.0 -> 0.0.
    // Must concatenate [3.0 .. 4.0] + [0.0 .. 1.0] passing through (1,0,0), NOT (-1,0,0).
    let mut shell: CompressedTrimmedShell<Point3, Curve3D, Surface, ()> = CompressedTrimmedShell {
        vertices: vec![
            Point3::new(0.0, -1.0, 0.0),
            Point3::new(1.0, 0.0, 0.0),
            Point3::new(0.0, 1.0, 0.0),
        ],
        edges: vec![
            CompressedEdge {
                vertices: (0, 1),
                curve: closed_curve.clone(),
            },
            CompressedEdge {
                vertices: (0, 2),
                curve: closed_curve,
            },
        ],
        faces: Vec::new(),
    };

    trim_bounded_step_edges(&mut shell, 1.0);

    // Verify edge 0 (v1 on seam): starts at (0,-1,0), ends at (1,0,0), midpoint in quadrant IV.
    let e0 = &shell.edges[0].curve;
    assert!(
        e0.front().distance(Point3::new(0.0, -1.0, 0.0)) < 1e-6,
        "edge 0 front mismatch: {:?}",
        e0.front()
    );
    assert!(
        e0.back().distance(Point3::new(1.0, 0.0, 0.0)) < 1e-6,
        "edge 0 back mismatch: {:?}",
        e0.back()
    );
    let (a0, b0) = e0.range_tuple();
    let mid0 = e0.subs(0.5 * (a0 + b0));
    assert!(
        mid0.x > 0.4 && mid0.y < -0.4,
        "edge 0 midpoint must stay in quadrant IV (~(0.5, -0.5, 0)), got {mid0:?}"
    );

    // Verify edge 1 (wraps across seam): starts at (0,-1,0), passes through (1,0,0), ends at (0,1,0).
    let e1 = &shell.edges[1].curve;
    assert!(
        e1.front().distance(Point3::new(0.0, -1.0, 0.0)) < 1e-6,
        "edge 1 front mismatch: {:?}",
        e1.front()
    );
    assert!(
        e1.back().distance(Point3::new(0.0, 1.0, 0.0)) < 1e-6,
        "edge 1 back mismatch: {:?}",
        e1.back()
    );
    let (a1, b1) = e1.range_tuple();
    let mid1 = e1.subs(0.5 * (a1 + b1));
    assert!(
        mid1.distance(Point3::new(1.0, 0.0, 0.0)) < 1e-6,
        "seam-wrapping edge 1 midpoint must pass through seam (1,0,0), got {mid1:?}"
    );
}

#[test]
fn periodic_cylinder_with_non_planar_end_and_interior_hole_unwraps_cleanly() {
    // Internal R = 10 mm cylindrical bore with origin offset at Z = -5.0:
    // - Flat bottom circle at Z = 0.0
    // - Non-planar 360° stepped top loop (Z = 10.0 on Y >= 0 half, Z = 6.0 on Y <= 0 half)
    // - Local interior rectangular window cutout on the wall (θ ∈ [60°, 120°], Z ∈ [2.0, 5.0])
    // Expected net area = 2π·10·8 - (π/3·10)·3 = 150π ≈ 471.239 mm².
    let step = wrap_step_data(
        "SteppedHoledCyl",
        "Non-Planar Periodic Cylinder With Cutout Hole",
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
#40 = CYLINDRICAL_SURFACE('',#41,10.);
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
#200 = CARTESIAN_POINT('',(10.,0.,0.));
#201 = CARTESIAN_POINT('',(10.,0.,10.));
#202 = CARTESIAN_POINT('',(-10.,0.,10.));
#203 = CARTESIAN_POINT('',(-10.,0.,6.));
#204 = CARTESIAN_POINT('',(10.,0.,6.));
#205 = CARTESIAN_POINT('',(5.,8.660254037844387,2.));
#206 = CARTESIAN_POINT('',(-5.,8.660254037844387,2.));
#207 = CARTESIAN_POINT('',(-5.,8.660254037844387,5.));
#208 = CARTESIAN_POINT('',(5.,8.660254037844387,5.));
#60 = CIRCLE('',#210,10.);
#210 = AXIS2_PLACEMENT_3D('',#12,#13,#14);
#61 = CIRCLE('',#211,10.);
#211 = AXIS2_PLACEMENT_3D('',#212,#13,#14);
#212 = CARTESIAN_POINT('',(0.,0.,10.));
#62 = LINE('',#202,#213);
#213 = VECTOR('',#214,1.);
#214 = DIRECTION('',(0.,0.,-1.));
#63 = CIRCLE('',#215,10.);
#215 = AXIS2_PLACEMENT_3D('',#216,#13,#14);
#216 = CARTESIAN_POINT('',(0.,0.,6.));
#64 = LINE('',#204,#217);
#217 = VECTOR('',#13,1.);
#65 = CIRCLE('',#218,10.);
#218 = AXIS2_PLACEMENT_3D('',#219,#13,#14);
#219 = CARTESIAN_POINT('',(0.,0.,2.));
#66 = LINE('',#206,#217);
#67 = CIRCLE('',#220,10.);
#220 = AXIS2_PLACEMENT_3D('',#221,#13,#14);
#221 = CARTESIAN_POINT('',(0.,0.,5.));
#68 = LINE('',#205,#217);
#80 = ADVANCED_FACE('',(#81),#84,.F.);
#81 = FACE_BOUND('',#82,.T.);
#82 = EDGE_LOOP('',(#83));
#83 = ORIENTED_EDGE('',*,*,#30,.T.);
#84 = PLANE('',#210);",
    );

    let doc = MonstertruckKernel
        .load_step_bytes(
            "stepped_holed_cyl.step",
            step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .expect("load stepped holed periodic cylinder STEP");

    let cyl_face = doc
        .faces
        .iter()
        .find(|f| matches!(f.surface, SurfaceKind::Cylinder { .. }))
        .expect("cylindrical face present");

    assert!(
        cyl_face.aabb_mm.min.z.abs() <= 1e-4 && (cyl_face.aabb_mm.max.z - 10.0).abs() <= 1e-4,
        "cylinder Z bounds must stay strictly in [0.0, 10.0] (no -5.0 overshoot), got [{:.5}, {:.5}]",
        cyl_face.aabb_mm.min.z,
        cyl_face.aabb_mm.max.z
    );

    let expected_area = 150.0 * PI;
    let rel_err = (cyl_face.area_mm2 - expected_area).abs() / expected_area;
    assert!(
        rel_err < 0.02,
        "expected net cylinder area ≈ {expected_area:.3} mm², got {:.3} mm² (rel_err={rel_err:.4})",
        cyl_face.area_mm2
    );

    // Verify no triangles lie inside the interior cutout hole (θ ∈ (65°, 115°), Z ∈ (2.3, 4.7)).
    let hole_tris = doc
        .render_mesh
        .pick_triangles
        .iter()
        .filter(|t| t.face_id == cyl_face.id)
        .filter(|t| {
            let c = (t.v0_mm + t.v1_mm + t.v2_mm) / 3.0;
            let theta = c.y.atan2(c.x);
            c.z > 2.3
                && c.z < 4.7
                && theta > 65.0_f64.to_radians()
                && theta < 115.0_f64.to_radians()
        })
        .count();
    assert_eq!(
        hole_tris, 0,
        "interior cutout window must be empty, found {hole_tris} triangles inside"
    );

    // Verify internal bore classification and inward-pointing normals + consistent winding.
    match cyl_face.surface {
        SurfaceKind::Cylinder {
            radius_mm,
            is_internal,
            ..
        } => {
            assert!((radius_mm - 10.0).abs() < 1e-3);
            assert!(is_internal, "same_sense = .F. cylinder must be internal");
        }
        other => panic!("expected Cylinder, got {other:?}"),
    }
    let mut checked = 0usize;
    for chunk in doc.render_mesh.indices.as_chunks::<3>().0 {
        let v0 = &doc.render_mesh.vertices[chunk[0] as usize];
        if v0.face_id != cyl_face.id.0 {
            continue;
        }
        let v1 = &doc.render_mesh.vertices[chunk[1] as usize];
        let v2 = &doc.render_mesh.vertices[chunk[2] as usize];
        let p0 = chip_math::DVec3::new(
            v0.position_mm[0] as f64,
            v0.position_mm[1] as f64,
            v0.position_mm[2] as f64,
        );
        let p1 = chip_math::DVec3::new(
            v1.position_mm[0] as f64,
            v1.position_mm[1] as f64,
            v1.position_mm[2] as f64,
        );
        let p2 = chip_math::DVec3::new(
            v2.position_mm[0] as f64,
            v2.position_mm[1] as f64,
            v2.position_mm[2] as f64,
        );
        let n0 = chip_math::DVec3::new(
            v0.normal[0] as f64,
            v0.normal[1] as f64,
            v0.normal[2] as f64,
        );
        let radial = chip_math::DVec3::new(p0.x, p0.y, 0.0).normalize();
        assert!(
            n0.dot(radial) < -0.99,
            "internal bore normal must point inward toward axis, got n·r = {:.4}",
            n0.dot(radial)
        );
        let geo = (p1 - p0).cross(p2 - p0).normalize_or_zero();
        if geo.length_squared() > 0.5 {
            assert!(
                geo.dot(n0) > 0.9,
                "triangle winding must agree with vertex normal, got geo·n = {:.4}",
                geo.dot(n0)
            );
            checked += 1;
        }
    }
    assert!(
        checked > 100,
        "expected > 100 checked triangles, got {checked}"
    );
}

#[test]
fn periodic_surface_early_out_rejects_pinched_open_patch_and_accepts_closed_nurbs() {
    use monstertruck_io::step::load::step_geometry::{NurbsSurface, Vector4};

    // 1. Pinched open B-spline patch: closed at v = 0 (seam gap == 0), open at v = 0.5 & v = 1.0.
    //    Early-out probes s = 0.0, 0.5, 1.0 so it must still reject cleanly!
    let ku = KnotVector::bezier_knot(1);
    let kv = KnotVector::bezier_knot(1);
    let pinched = BsplineSurface::new(
        (ku.clone(), kv.clone()),
        vec![
            vec![Point3::new(0.0, 0.0, 0.0), Point3::new(0.0, 10.0, 0.0)],
            vec![Point3::new(0.0, 0.0, 0.0), Point3::new(10.0, 10.0, 0.0)],
        ],
    );
    assert!(
        PeriodicStepSurface::try_from_surface(&Surface::BsplineSurface(pinched)).is_none(),
        "pinched open surface must not be classified as periodic"
    );

    // 2. Degenerate zero-size patch must be rejected without panic.
    let degen = BsplineSurface::new(
        (ku, kv),
        vec![
            vec![Point3::new(1.0, 2.0, 3.0), Point3::new(1.0, 2.0, 3.0)],
            vec![Point3::new(1.0, 2.0, 3.0), Point3::new(1.0, 2.0, 3.0)],
        ],
    );
    assert!(PeriodicStepSurface::try_from_surface(&Surface::BsplineSurface(degen)).is_none());

    // 3. Closed rational quadratic NURBS cylinder (9 control points in U with standard circle weights,
    //    linear in V): must NOT be falsely rejected by the convex-hull early-out!
    let r = 6.0_f64;
    let w = std::f64::consts::FRAC_1_SQRT_2;
    let ring = [
        (r, 0.0, 1.0),
        (r, r, w),
        (0.0, r, 1.0),
        (-r, r, w),
        (-r, 0.0, 1.0),
        (-r, -r, w),
        (0.0, -r, 1.0),
        (r, -r, w),
        (r, 0.0, 1.0),
    ];
    let ku_circ = KnotVector::from(vec![
        0.0, 0.0, 0.0, 0.25, 0.25, 0.5, 0.5, 0.75, 0.75, 1.0, 1.0, 1.0,
    ]);
    let kv_lin = KnotVector::bezier_knot(1);
    let ctrl_nurbs: Vec<Vec<Vector4>> = ring
        .iter()
        .map(|&(x, y, wt)| {
            vec![
                Vector4::new(x * wt, y * wt, 0.0, wt),
                Vector4::new(x * wt, y * wt, 20.0 * wt, wt),
            ]
        })
        .collect();
    let nurbs = NurbsSurface::new(BsplineSurface::new((ku_circ, kv_lin), ctrl_nurbs));
    let periodic = PeriodicStepSurface::try_from_surface(&Surface::NurbsSurface(nurbs))
        .expect("closed rational NURBS cylinder must be recognized as periodic");
    assert!(
        monstertruck_io::step::load::step_geometry::ParametricSurface::period_u(&periodic)
            .is_some(),
        "NURBS cylinder must be periodic in U"
    );
    assert!(
        monstertruck_io::step::load::step_geometry::ParametricSurface::period_v(&periodic)
            .is_none(),
        "NURBS cylinder must be open in V"
    );
}

#[test]
fn planar_cap_3d_prefilter_skips_plain_cylinder_and_unwraps_holed_and_non_planar_cylinders() {
    use monstertruck_io::step::load::step_geometry::{
        ElementarySurface, Invertible, Line, Processor, RevolutionSurface, Vector3,
    };
    use monstertruck_meshing::prelude::PolylineCurve;
    use monstertruck_topology::compress::CompressedEdgeIndex;

    use super::periodic_surface::PeriodicStepCurve;
    use super::unwrap_chart::{
        is_planar_capped_two_loop_analytic, try_tessellate_unwrapped_periodic_face,
    };

    let r = 10.0_f64;
    let center = Point3::new(0.0, 0.0, 0.0);
    let axis = Vector3::new(0.0, 0.0, 1.0);
    let mut cyl = Processor::new(RevolutionSurface::by_revolution(
        Line(Point3::new(r, 0.0, 0.0), Point3::new(r, 0.0, 1.0)),
        center,
        axis,
    ));
    cyl.invert();
    let surface = Surface::ElementarySurface(ElementarySurface::CylindricalSurface(cyl));

    let sample_ring = |z_fn: &dyn Fn(f64) -> f64, n: usize| -> Vec<Point3> {
        (0..=n)
            .map(|i| {
                let theta = 2.0 * PI * (i as f64 / n as f64);
                Point3::new(r * theta.cos(), r * theta.sin(), z_fn(theta))
            })
            .collect()
    };

    let bottom_pts = sample_ring(&|_| 0.0, 48);
    let flat_top_pts = sample_ring(&|_| 12.0, 48);
    let slanted_top_pts = sample_ring(&|theta| 10.0 + 2.0 * theta.cos(), 48);

    // Interior cutout loop on the cylindrical wall: theta ∈ [60°, 120°], z ∈ [3.0, 8.0].
    let mut hole_pts = Vec::new();
    let th0 = 60.0_f64.to_radians();
    let th1 = 120.0_f64.to_radians();
    for i in 0..=8 {
        let th = th0 + (th1 - th0) * (i as f64 / 8.0);
        hole_pts.push(Point3::new(r * th.cos(), r * th.sin(), 3.0));
    }
    hole_pts.push(Point3::new(r * th1.cos(), r * th1.sin(), 8.0));
    for i in (0..=8).rev() {
        let th = th0 + (th1 - th0) * (i as f64 / 8.0);
        hole_pts.push(Point3::new(r * th.cos(), r * th.sin(), 8.0));
    }
    hole_pts.push(Point3::new(r * th0.cos(), r * th0.sin(), 3.0));

    let shared_edges = vec![
        CompressedEdge {
            vertices: (0, 0),
            curve: PeriodicStepCurve::PreMeshed(PolylineCurve(bottom_pts)),
        },
        CompressedEdge {
            vertices: (1, 1),
            curve: PeriodicStepCurve::PreMeshed(PolylineCurve(flat_top_pts)),
        },
        CompressedEdge {
            vertices: (2, 2),
            curve: PeriodicStepCurve::PreMeshed(PolylineCurve(hole_pts)),
        },
        CompressedEdge {
            vertices: (3, 3),
            curve: PeriodicStepCurve::PreMeshed(PolylineCurve(slanted_top_pts)),
        },
    ];

    let wire = |idx: usize| {
        vec![CompressedEdgeIndex {
            index: idx,
            orientation: true,
        }]
    };

    // 1. Ordinary planar-capped cylinder (2 constant-Z loops): pre-filter skips UV projection!
    let planar_bounds = vec![wire(0), wire(1)];
    assert!(
        is_planar_capped_two_loop_analytic(&surface, &planar_bounds, &shared_edges, 0.05),
        "standard planar-capped 2-loop cylinder must trigger the fast 3D pre-filter"
    );
    assert!(
        try_tessellate_unwrapped_periodic_face(&surface, &planar_bounds, &shared_edges, 0.05)
            .is_none(),
        "standard planar-capped 2-loop cylinder must return None from unwrapped chart"
    );

    // 2. Planar-capped cylinder with an interior hole (3 loops): must bypass pre-filter & unwrap!
    let holed_bounds = vec![wire(0), wire(1), wire(2)];
    assert!(
        !is_planar_capped_two_loop_analytic(&surface, &holed_bounds, &shared_edges, 0.05),
        "cylinder with interior cutout hole (> 2 loops) must not be pre-filtered"
    );
    let holed_mesh =
        try_tessellate_unwrapped_periodic_face(&surface, &holed_bounds, &shared_edges, 0.05)
            .expect("cylinder with interior cutout hole must unwrap cleanly");
    assert!(
        !holed_mesh.faces().is_empty(),
        "unwrapped holed cylinder must produce triangles"
    );

    // 3. Cylinder with a non-planar 360° slanted top end (2 loops): must bypass pre-filter & unwrap!
    let non_planar_bounds = vec![wire(0), wire(3)];
    assert!(
        !is_planar_capped_two_loop_analytic(&surface, &non_planar_bounds, &shared_edges, 0.05),
        "cylinder with non-planar 360° end must not be pre-filtered"
    );
    let non_planar_mesh =
        try_tessellate_unwrapped_periodic_face(&surface, &non_planar_bounds, &shared_edges, 0.05)
            .expect("cylinder with non-planar 360° end must unwrap cleanly");
    assert!(
        !non_planar_mesh.faces().is_empty(),
        "unwrapped non-planar cylinder must produce triangles"
    );
}

#[test]
fn perforated_12_hole_planar_step_faces_route_through_earcut_with_exact_area_and_normals() {
    // Builds a STEP shell containing two perforated planar faces (1 outer 100x80 rectangle +
    // 12 circular holes of radius 3.0 mm => 13 boundary loops > FAST_PLANAR_BOUNDARY_THRESHOLD = 8),
    // one with `same_sense = .T.` (+Z normal) and one with `same_sense = .F.` (-Z normal).
    let mut entities = String::new();
    let mut next_id = 100usize;
    let mut alloc = || {
        let id = next_id;
        next_id += 1;
        id
    };

    let build_face = |entities: &mut String,
                      alloc: &mut dyn FnMut() -> usize,
                      z: f64,
                      same_sense: &str|
     -> usize {
        let mut bound_ids = Vec::new();

        // Outer 100 x 80 rectangle at Z = z
        let corners = [(0.0_f64, 0.0_f64), (100.0, 0.0), (100.0, 80.0), (0.0, 80.0)];
        let mut vert_ids = Vec::new();
        for (x, y) in corners {
            let p_id = alloc();
            let v_id = alloc();
            entities.push_str(&format!(
                "#{p_id} = CARTESIAN_POINT('',({x}.,{y}.,{z}.));\n#{v_id} = VERTEX_POINT('',#{p_id});\n"
            ));
            vert_ids.push(v_id);
        }
        let mut oe_ids = Vec::new();
        for i in 0..4 {
            let (x0, y0) = corners[i];
            let (x1, y1) = corners[(i + 1) % 4];
            let dx = x1 - x0;
            let dy = y1 - y0;
            let len = dx.hypot(dy);
            let p_id = alloc();
            let d_id = alloc();
            let vec_id = alloc();
            let line_id = alloc();
            let ec_id = alloc();
            let oe_id = alloc();
            entities.push_str(&format!(
                "#{p_id} = CARTESIAN_POINT('',({x0}.,{y0}.,{z}.));\n\
                 #{d_id} = DIRECTION('',({:.9},{:.9},0.));\n\
                 #{vec_id} = VECTOR('',#{d_id},1.);\n\
                 #{line_id} = LINE('',#{p_id},#{vec_id});\n\
                 #{ec_id} = EDGE_CURVE('',#{},#{},#{line_id},.T.);\n\
                 #{oe_id} = ORIENTED_EDGE('',*,*,#{ec_id},.T.);\n",
                dx / len,
                dy / len,
                vert_ids[i],
                vert_ids[(i + 1) % 4]
            ));
            oe_ids.push(oe_id);
        }
        let loop_id = alloc();
        let fb_id = alloc();
        let oe_list: Vec<String> = oe_ids.iter().map(|id| format!("#{id}")).collect();
        entities.push_str(&format!(
            "#{loop_id} = EDGE_LOOP('',({}));\n#{fb_id} = FACE_OUTER_BOUND('',#{loop_id},.T.);\n",
            oe_list.join(",")
        ));
        bound_ids.push(fb_id);

        // 4 x 3 = 12 circular holes (R = 3.0 mm)
        for row in 0..3 {
            for col in 0..4 {
                let cx = 15.0 + (col as f64) * 22.0;
                let cy = 15.0 + (row as f64) * 24.0;
                let cp_id = alloc();
                let ax_id = alloc();
                let circ_id = alloc();
                let vp_pt = alloc();
                let vp_id = alloc();
                let ec_id = alloc();
                let oe_id = alloc();
                let hl_id = alloc();
                let hb_id = alloc();
                entities.push_str(&format!(
                    "#{cp_id} = CARTESIAN_POINT('',({cx}.,{cy}.,{z}.));\n\
                     #{ax_id} = AXIS2_PLACEMENT_3D('',#{cp_id},#13,#14);\n\
                     #{circ_id} = CIRCLE('',#{ax_id},3.);\n\
                     #{vp_pt} = CARTESIAN_POINT('',({}, {cy}., {z}.));\n\
                     #{vp_id} = VERTEX_POINT('',#{vp_pt});\n\
                     #{ec_id} = EDGE_CURVE('',#{vp_id},#{vp_id},#{circ_id},.T.);\n\
                     #{oe_id} = ORIENTED_EDGE('',*,*,#{ec_id},.F.);\n\
                     #{hl_id} = EDGE_LOOP('',(#{oe_id}));\n\
                     #{hb_id} = FACE_BOUND('',#{hl_id},.T.);\n",
                    cx + 3.0
                ));
                bound_ids.push(hb_id);
            }
        }

        let pl_pt = alloc();
        let pl_ax = alloc();
        let pl_id = alloc();
        let face_id = alloc();
        let b_list: Vec<String> = bound_ids.iter().map(|id| format!("#{id}")).collect();
        entities.push_str(&format!(
            "#{pl_pt} = CARTESIAN_POINT('',(0.,0.,{z}.));\n\
             #{pl_ax} = AXIS2_PLACEMENT_3D('',#{pl_pt},#13,#14);\n\
             #{pl_id} = PLANE('',#{pl_ax});\n\
             #{face_id} = ADVANCED_FACE('',({}),#{pl_id},{same_sense});\n",
            b_list.join(",")
        ));
        face_id
    };

    let f_top = build_face(&mut entities, &mut alloc, 10.0, ".T.");
    let f_bot = build_face(&mut entities, &mut alloc, 0.0, ".F.");
    entities.push_str(&format!("#16 = CLOSED_SHELL('',(#{f_top},#{f_bot}));\n"));

    let step = wrap_step_data(
        "PerforatedPlate12",
        "12-Hole Perforated Planar STEP Regression",
        &entities,
    );
    let doc = MonstertruckKernel
        .load_step_bytes("plate12.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .expect("load 12-hole perforated STEP");

    assert_eq!(doc.faces.len(), 2);
    let expected_area = 100.0 * 80.0 - 12.0 * PI * 9.0;
    assert!(
        (doc.faces[0].area_mm2 - doc.faces[1].area_mm2).abs() < 1e-6,
        "top and bottom perforated faces must have identical area ({:.6} vs {:.6})",
        doc.faces[0].area_mm2,
        doc.faces[1].area_mm2
    );

    for (face_idx, expected_nz) in [(0usize, 1.0_f64), (1usize, -1.0_f64)] {
        let face = &doc.faces[face_idx];
        // Inscribed circle polylines at 0.02 mm chord tolerance yield ~0.04% larger plate area.
        assert!(
            (face.area_mm2 - expected_area).abs() < 5.0,
            "face {face_idx}: expected area ~{expected_area:.2}, got {:.2}",
            face.area_mm2
        );
        match face.surface {
            SurfaceKind::Plane { normal, .. } => {
                assert!(
                    (normal.z - expected_nz).abs() < 1e-6,
                    "face {face_idx}: expected normal.z={expected_nz}, got {normal:?}"
                );
            }
            other => panic!("expected Plane surface, got {other:?}"),
        }
        // Verify triangle winding matches the face's outward normal!
        let mut tri_count = 0usize;
        for tri in doc
            .render_mesh
            .pick_triangles
            .iter()
            .filter(|t| t.face_id.0 == face_idx as u32)
        {
            tri_count += 1;
            let cross = (tri.v1_mm - tri.v0_mm).cross(tri.v2_mm - tri.v0_mm);
            let tri_n = cross.normalize();
            assert!(
                (tri_n.z - expected_nz).abs() < 1e-6,
                "face {face_idx}: triangle normal mismatch: got {tri_n:?}, expected z={expected_nz}"
            );
        }
        assert!(
            tri_count > 100,
            "expected full triangulated perforated face"
        );
    }
}

#[test]
fn downsample_divisions_to_budget_preserves_endpoints_monotonicity_and_caps_counts() {
    use super::bounded_surface::{
        MAX_AXIS_DIVS, MAX_TOTAL_GRID_POINTS, downsample_divisions_to_budget,
    };

    // 1. Pathological 4097 x 16385 grid is bounded to <= 65 per axis and <= 2500 total points.
    let mut udiv: Vec<f64> = (0..4097)
        .map(|i| -2.0 + 5.0 * (i as f64 / 4096.0))
        .collect();
    let mut vdiv: Vec<f64> = (0..16385)
        .map(|i| 10.0 + 20.0 * (i as f64 / 16384.0))
        .collect();
    let u_first = udiv[0];
    let u_last = *udiv.last().unwrap();
    let v_first = vdiv[0];
    let v_last = *vdiv.last().unwrap();

    downsample_divisions_to_budget(&mut udiv, &mut vdiv, MAX_AXIS_DIVS, MAX_TOTAL_GRID_POINTS);
    assert!(udiv.len() <= MAX_AXIS_DIVS);
    assert!(vdiv.len() <= MAX_AXIS_DIVS);
    assert!(udiv.len() * vdiv.len() <= MAX_TOTAL_GRID_POINTS);
    assert_eq!(udiv[0], u_first);
    assert_eq!(*udiv.last().unwrap(), u_last);
    assert_eq!(vdiv[0], v_first);
    assert_eq!(*vdiv.last().unwrap(), v_last);
    assert!(udiv.windows(2).all(|w| w[1] > w[0]));
    assert!(vdiv.windows(2).all(|w| w[1] > w[0]));

    // 2. Asymmetric 3 x 1000 grid preserves all 3 U divisions and caps V cleanly.
    let mut asym_u = vec![0.0, 0.5, 1.0];
    let mut asym_v: Vec<f64> = (0..1000).map(|i| i as f64 / 999.0).collect();
    downsample_divisions_to_budget(
        &mut asym_u,
        &mut asym_v,
        MAX_AXIS_DIVS,
        MAX_TOTAL_GRID_POINTS,
    );
    assert_eq!(asym_u, vec![0.0, 0.5, 1.0]);
    assert_eq!(asym_v.len(), MAX_AXIS_DIVS);
    assert_eq!(asym_v[0], 0.0);
    assert_eq!(*asym_v.last().unwrap(), 1.0);
    assert!(asym_v.windows(2).all(|w| w[1] > w[0]));

    // 3. Normal 33 x 33 grid (1089 <= 2500) is left completely untouched.
    let orig_u: Vec<f64> = (0..33).map(|i| i as f64 / 32.0).collect();
    let orig_v: Vec<f64> = (0..33).map(|i| i as f64 / 32.0).collect();
    let mut kept_u = orig_u.clone();
    let mut kept_v = orig_v.clone();
    downsample_divisions_to_budget(
        &mut kept_u,
        &mut kept_v,
        MAX_AXIS_DIVS,
        MAX_TOTAL_GRID_POINTS,
    );
    assert_eq!(kept_u, orig_u);
    assert_eq!(kept_v, orig_v);
}

#[test]
fn bounded_division_surface_clamps_astronomical_uv_ranges_and_finishes_fast() {
    use std::time::Instant;

    use monstertruck_io::step::load::step_geometry::{
        ElementarySurface, ParameterDivision2D, ParametricSurface, Plane,
    };

    use super::bounded_surface::{BoundedDivisionSurface, MAX_AXIS_DIVS, MAX_TOTAL_GRID_POINTS};

    // Build a curved B-spline surface over [0, 1] x [0, 1] with a high knot count (> 64)
    // to exercise both astronomical range clamping and direct bounded adaptive division.
    let n_u = 4usize;
    let n_v = 80usize;
    let deg_u = 3usize;
    let deg_v = 3usize;
    let knot_u = KnotVector::uniform_knot(deg_u, n_u - deg_u);
    let knot_v = KnotVector::uniform_knot(deg_v, n_v - deg_v);
    let ctrl: Vec<Vec<Point3>> = (0..n_u)
        .map(|iu| {
            let u = iu as f64 / (n_u - 1) as f64;
            (0..n_v)
                .map(|iv| {
                    let v = iv as f64 / (n_v - 1) as f64;
                    let z = 8.0 * (2.0 * PI * v).sin() + 3.0 * (PI * u).sin();
                    Point3::new(100.0 * u, 200.0 * v, z)
                })
                .collect()
        })
        .collect();

    let bsp = BsplineSurface::new((knot_u, knot_v), ctrl);
    let surface = Surface::BsplineSurface(bsp.clone());
    let bounded = BoundedDivisionSurface::new(surface);
    assert_eq!(bounded.finite_domain(), Some(((0.0, 1.0), (0.0, 1.0))));

    // Pathological astronomical ranges from shell_255583 (u_min=-1590.14) & shell_292125 (v_min=-3.967e16).
    let t0 = Instant::now();
    let (udiv, vdiv) = bounded.parameter_division(((-1590.14, 1.0), (-3.967e16, 1.0)), 0.02);
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;

    // Guard against astronomical runaway/hang (deterministic division caps are asserted below).
    // Allow generous wall-clock slack in unoptimized debug builds on shared CI runners.
    let budget_ms = if cfg!(debug_assertions) {
        2_000.0
    } else {
        250.0
    };
    assert!(
        elapsed_ms < budget_ms,
        "bounded division on astronomical range took {elapsed_ms:.2} ms (budget < {budget_ms:.0} ms)"
    );
    assert!(udiv.len() >= 2 && udiv.len() <= MAX_AXIS_DIVS);
    assert!(vdiv.len() >= 2 && vdiv.len() <= MAX_AXIS_DIVS);
    assert!(udiv.len() * vdiv.len() <= MAX_TOTAL_GRID_POINTS);
    assert!((udiv[0] - 0.0).abs() <= 1e-12);
    assert!((*udiv.last().unwrap() - 1.0).abs() <= 1e-12);
    assert!((vdiv[0] - 0.0).abs() <= 1e-12);
    assert!((*vdiv.last().unwrap() - 1.0).abs() <= 1e-12);
    assert!(udiv.windows(2).all(|w| w[1] > w[0]));
    assert!(vdiv.windows(2).all(|w| w[1] > w[0]));

    // NaN / Inf ranges also clamp safely to the finite domain.
    let (nan_u, nan_v) = bounded.parameter_division(((f64::NAN, 1.0), (0.0, f64::INFINITY)), 0.02);
    assert!(
        nan_u
            .iter()
            .all(|x| x.is_finite() && (0.0..=1.0).contains(x))
    );
    assert!(
        nan_v
            .iter()
            .all(|x| x.is_finite() && (0.0..=1.0).contains(x))
    );

    // In-domain evaluation matches inner B-spline bit-for-bit; astronomically diverged
    // evaluation returns NaN so `verified_footpoint` can never accept v = -3.967e16.
    assert_eq!(bounded.evaluate(0.5, 0.5), bsp.evaluate(0.5, 0.5));
    let diverged_pt = bounded.evaluate(0.5, -3.967e16);
    assert!(!diverged_pt.x.is_finite());

    // Infinite STEP Plane must NOT inherit a fake [0, 1] finite_domain clamp!
    let plane = Plane::new(
        Point3::new(0.0, 0.0, 0.0),
        Point3::new(1.0, 0.0, 0.0),
        Point3::new(0.0, 1.0, 0.0),
    );
    let bounded_plane =
        BoundedDivisionSurface::new(Surface::ElementarySurface(ElementarySurface::Plane(plane)));
    assert_eq!(bounded_plane.finite_domain(), None);
    let far_plane_pt = bounded_plane.evaluate(500.0, -300.0);
    assert!((far_plane_pt.x - 500.0).abs() < 1e-9);
    assert!((far_plane_pt.y + 300.0).abs() < 1e-9);
}

#[test]
fn sanitized_trim_curve_rejects_out_of_domain_nan_and_astronomical_uvs() {
    use monstertruck_io::step::load::step_geometry::Point2;
    use monstertruck_meshing::prelude::ExactTrimBoundary2D;

    use super::bounded_surface::SanitizedTrimCurve;

    #[derive(Clone)]
    struct MockTrim {
        boundary: Vec<Point2>,
        projected: Option<(f64, Point2)>,
    }

    impl ExactTrimBoundary2D for MockTrim {
        fn exact_trim_boundary_2d(&self, _tolerance: f64) -> Vec<Point2> {
            self.boundary.clone()
        }

        fn project_boundary_point(
            &self,
            _point: Point3,
            _hint: Option<f64>,
        ) -> Option<(f64, Point2)> {
            self.projected
        }
    }

    let unit_domain = Some(((0.0, 1.0), (0.0, 1.0)));
    let origin = Point3::new(0.0, 0.0, 0.0);

    // 1. Valid in-domain trim passes through untouched.
    let valid_pts = vec![
        Point2::new(0.0, 0.0),
        Point2::new(0.5, 0.5),
        Point2::new(1.0, 1.0),
    ];
    let valid_trim = SanitizedTrimCurve::new(
        MockTrim {
            boundary: valid_pts.clone(),
            projected: Some((0.5, Point2::new(0.5, 0.5))),
        },
        unit_domain,
    );
    assert_eq!(valid_trim.exact_trim_boundary_2d(0.02), valid_pts);
    assert_eq!(
        valid_trim.project_boundary_point(origin, None),
        Some((0.5, Point2::new(0.5, 0.5)))
    );

    // 2. Out-of-domain u = -1590.14 on [0, 1] is rejected cleanly.
    let ood_trim = SanitizedTrimCurve::new(
        MockTrim {
            boundary: vec![Point2::new(0.1, 0.2), Point2::new(-1590.14, 0.5)],
            projected: Some((0.2, Point2::new(-1590.14, 0.5))),
        },
        unit_domain,
    );
    assert!(ood_trim.exact_trim_boundary_2d(0.02).is_empty());
    assert_eq!(ood_trim.project_boundary_point(origin, None), None);

    // 3. Astronomical v = -3.967e16 is rejected cleanly.
    let astro_trim = SanitizedTrimCurve::new(
        MockTrim {
            boundary: vec![Point2::new(0.5, -3.967e16)],
            projected: Some((0.3, Point2::new(0.5, -3.967e16))),
        },
        unit_domain,
    );
    assert!(astro_trim.exact_trim_boundary_2d(0.02).is_empty());
    assert_eq!(astro_trim.project_boundary_point(origin, None), None);

    // 4. NaN UV is rejected cleanly.
    let nan_trim = SanitizedTrimCurve::new(
        MockTrim {
            boundary: vec![Point2::new(0.2, f64::NAN)],
            projected: Some((0.1, Point2::new(f64::NAN, 0.2))),
        },
        unit_domain,
    );
    assert!(nan_trim.exact_trim_boundary_2d(0.02).is_empty());
    assert_eq!(nan_trim.project_boundary_point(origin, None), None);

    // 5. Unbounded plane allows normal millimeter UVs (500.0) but rejects > MAX_SAFE_UV_COORD.
    let plane_ok = SanitizedTrimCurve::new(
        MockTrim {
            boundary: vec![Point2::new(500.0, -300.0)],
            projected: Some((0.0, Point2::new(500.0, -300.0))),
        },
        None,
    );
    assert_eq!(
        plane_ok.exact_trim_boundary_2d(0.02),
        vec![Point2::new(500.0, -300.0)]
    );
    assert_eq!(
        plane_ok.project_boundary_point(origin, None),
        Some((0.0, Point2::new(500.0, -300.0)))
    );

    let plane_astro = SanitizedTrimCurve::new(
        MockTrim {
            boundary: vec![Point2::new(2e6, 0.0)],
            projected: Some((0.0, Point2::new(2e6, 0.0))),
        },
        None,
    );
    assert!(plane_astro.exact_trim_boundary_2d(0.02).is_empty());
    assert_eq!(plane_astro.project_boundary_point(origin, None), None);
}
