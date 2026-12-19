#![allow(clippy::unwrap_used, clippy::expect_used)]

use chip_cad::{
    BodyId, CadDocument, CadKernel, ComposedPartInput, MeshDiagnostics, MeshFormat, MeshTriangle,
    MeshUnitKind, MonstertruckKernel, PartKey, RematchOutcome, SurfaceKind, TriangleMeshBody,
    is_mesh_face_sentinel, mesh_face_sentinel_for_slot, mesh_slot_from_sentinel, rematch_edge,
    rematch_face, rematch_loop,
};
use chip_fixtures::sample_multi_feature_bracket_step;
use chip_math::{Aabb3, DEFAULT_TESS_CHORD_TOL_MM, DVec3, RigidFrame3, approx_eq};

/// Builds a synthetic ISO 10303-21 STEP assembly with `NEXT_ASSEMBLY_USAGE_OCCURRENCE` (`NAUO`),
/// `CONTEXT_DEPENDENT_SHAPE_REPRESENTATION`, and `ITEM_DEFINED_TRANSFORMATION` instantiating a
/// single shared 10x10x5 mm `CLOSED_SHELL` (`#200`) twice:
/// - Instance 1 (`Bolt_Left`): at origin `(0, 0, 0)` (identity)
/// - Instance 2 (`Bolt_Right`): translated `(+50, +10, 0)` mm and rotated `+90°` about `+Z`
fn synthetic_nauo_shared_shell_assembly_step() -> String {
    r#"ISO-10303-21;
HEADER;
FILE_DESCRIPTION(('NAUO Shared-Shell Assembly Fixture'),'2;1');
FILE_NAME('nauo_assembly.step','2026-12-13T00:00:00',(''),(''),'ChipCutter','ChipCutter','');
FILE_SCHEMA(('AUTOMOTIVE_DESIGN { 1 0 10303 214 1 1 1 1 }'));
ENDSEC;
DATA;
#1 = APPLICATION_PROTOCOL_DEFINITION('international standard','automotive_design',2000,#2);
#2 = APPLICATION_CONTEXT('core data for automotive mechanical design processes');
#3 = PRODUCT_CONTEXT('',#2,'mechanical');
#4 = PRODUCT_DEFINITION_CONTEXT('part definition',#2,'design');

/* Root Assembly Product */
#10 = PRODUCT('RootAssy','RootAssy','',(#3));
#11 = PRODUCT_DEFINITION_FORMATION('','',#10);
#12 = PRODUCT_DEFINITION('design','',#11,#4);
#13 = PRODUCT_DEFINITION_SHAPE('','',#12);
#14 = SHAPE_DEFINITION_REPRESENTATION(#13,#15);
#15 = SHAPE_REPRESENTATION('RootAssy',(#16,#17,#18),#900);
#16 = AXIS2_PLACEMENT_3D('root_origin',#20,#21,#22);
#17 = AXIS2_PLACEMENT_3D('inst1_target',#20,#21,#22);
#18 = AXIS2_PLACEMENT_3D('inst2_target',#23,#21,#24);
#20 = CARTESIAN_POINT('',(0.,0.,0.));
#21 = DIRECTION('',(0.,0.,1.));
#22 = DIRECTION('',(1.,0.,0.));
#23 = CARTESIAN_POINT('',(50.,10.,0.));
#24 = DIRECTION('',(0.,1.,0.));

/* Child Part Product (single shared CLOSED_SHELL #200: 10 x 6 x 5 mm block) */
#30 = PRODUCT('BlockPart','BlockPart','',(#3));
#31 = PRODUCT_DEFINITION_FORMATION('','',#30);
#32 = PRODUCT_DEFINITION('design','',#31,#4);
#33 = PRODUCT_DEFINITION_SHAPE('','',#32);
#34 = SHAPE_DEFINITION_REPRESENTATION(#33,#35);
#35 = ADVANCED_BREP_SHAPE_REPRESENTATION('BlockRep',(#36,#37),#900);
#36 = AXIS2_PLACEMENT_3D('part_origin',#20,#21,#22);
#37 = MANIFOLD_SOLID_BREP('BlockSolid',#200);

/* NAUO 1: RootAssy -> BlockPart at identity */
#40 = NEXT_ASSEMBLY_USAGE_OCCURRENCE('1','Bolt_Left','',#12,#32,$);
#41 = PRODUCT_DEFINITION_SHAPE('','',#40);
#42 = ITEM_DEFINED_TRANSFORMATION('','',#36,#17);
#43 = ( REPRESENTATION_RELATIONSHIP('','',#35,#15) REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#42) SHAPE_REPRESENTATION_RELATIONSHIP() );
#44 = CONTEXT_DEPENDENT_SHAPE_REPRESENTATION(#43,#41);

/* NAUO 2: RootAssy -> BlockPart at (+50, +10, 0) rotated +90 deg around +Z */
#50 = NEXT_ASSEMBLY_USAGE_OCCURRENCE('2','Bolt_Right','',#12,#32,$);
#51 = PRODUCT_DEFINITION_SHAPE('','',#50);
#52 = ITEM_DEFINED_TRANSFORMATION('','',#36,#18);
#53 = ( REPRESENTATION_RELATIONSHIP('','',#35,#15) REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#52) SHAPE_REPRESENTATION_RELATIONSHIP() );
#54 = CONTEXT_DEPENDENT_SHAPE_REPRESENTATION(#53,#51);

/* Directions & Vectors */
#101 = DIRECTION('',(0.,0.,-1.));
#102 = DIRECTION('',(-1.,0.,0.));
#103 = DIRECTION('',(0.,-1.,0.));
#104 = VECTOR('',#22,1.);
#105 = VECTOR('',#24,1.);
#106 = VECTOR('',#21,1.);
#107 = VECTOR('',#102,1.);
#108 = VECTOR('',#103,1.);
#109 = VECTOR('',#101,1.);

/* 8 Vertices of 10 x 6 x 5 mm Box: X in [0,10], Y in [0,6], Z in [0,5] */
#110 = CARTESIAN_POINT('',(0.,0.,0.));
#111 = CARTESIAN_POINT('',(10.,0.,0.));
#112 = CARTESIAN_POINT('',(10.,6.,0.));
#113 = CARTESIAN_POINT('',(0.,6.,0.));
#114 = CARTESIAN_POINT('',(0.,0.,5.));
#115 = CARTESIAN_POINT('',(10.,0.,5.));
#116 = CARTESIAN_POINT('',(10.,6.,5.));
#117 = CARTESIAN_POINT('',(0.,6.,5.));
#120 = VERTEX_POINT('',#110);
#121 = VERTEX_POINT('',#111);
#122 = VERTEX_POINT('',#112);
#123 = VERTEX_POINT('',#113);
#124 = VERTEX_POINT('',#114);
#125 = VERTEX_POINT('',#115);
#126 = VERTEX_POINT('',#116);
#127 = VERTEX_POINT('',#117);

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
#200 = CLOSED_SHELL('',(#201,#202,#203,#204,#205,#206));

/* Bottom Z=0, normal -Z */
#201 = ADVANCED_FACE('',(#211),#221,.T.);
#211 = FACE_OUTER_BOUND('',#231,.T.);
#231 = EDGE_LOOP('',(#241,#242,#243,#244));
#241 = ORIENTED_EDGE('',*,*,#140,.F.);
#242 = ORIENTED_EDGE('',*,*,#143,.F.);
#243 = ORIENTED_EDGE('',*,*,#142,.F.);
#244 = ORIENTED_EDGE('',*,*,#141,.F.);
#221 = PLANE('',#251);
#251 = AXIS2_PLACEMENT_3D('',#110,#101,#22);

/* Top Z=5, normal +Z */
#202 = ADVANCED_FACE('',(#212),#222,.T.);
#212 = FACE_OUTER_BOUND('',#232,.T.);
#232 = EDGE_LOOP('',(#245,#246,#247,#248));
#245 = ORIENTED_EDGE('',*,*,#144,.T.);
#246 = ORIENTED_EDGE('',*,*,#145,.T.);
#247 = ORIENTED_EDGE('',*,*,#146,.T.);
#248 = ORIENTED_EDGE('',*,*,#147,.T.);
#222 = PLANE('',#252);
#252 = AXIS2_PLACEMENT_3D('',#114,#21,#22);

/* Front Y=0, normal -Y */
#203 = ADVANCED_FACE('',(#213),#223,.T.);
#213 = FACE_OUTER_BOUND('',#233,.T.);
#233 = EDGE_LOOP('',(#249,#250,#261,#262));
#249 = ORIENTED_EDGE('',*,*,#140,.T.);
#250 = ORIENTED_EDGE('',*,*,#149,.T.);
#261 = ORIENTED_EDGE('',*,*,#144,.F.);
#262 = ORIENTED_EDGE('',*,*,#148,.F.);
#223 = PLANE('',#253);
#253 = AXIS2_PLACEMENT_3D('',#110,#103,#22);

/* Right X=10, normal +X */
#204 = ADVANCED_FACE('',(#214),#224,.T.);
#214 = FACE_OUTER_BOUND('',#234,.T.);
#234 = EDGE_LOOP('',(#263,#264,#265,#266));
#263 = ORIENTED_EDGE('',*,*,#141,.T.);
#264 = ORIENTED_EDGE('',*,*,#151,.T.);
#265 = ORIENTED_EDGE('',*,*,#145,.F.);
#266 = ORIENTED_EDGE('',*,*,#149,.F.);
#224 = PLANE('',#254);
#254 = AXIS2_PLACEMENT_3D('',#111,#22,#24);

/* Back Y=6, normal +Y */
#205 = ADVANCED_FACE('',(#215),#225,.T.);
#215 = FACE_OUTER_BOUND('',#235,.T.);
#235 = EDGE_LOOP('',(#267,#268,#269,#270));
#267 = ORIENTED_EDGE('',*,*,#142,.T.);
#268 = ORIENTED_EDGE('',*,*,#153,.T.);
#269 = ORIENTED_EDGE('',*,*,#146,.F.);
#270 = ORIENTED_EDGE('',*,*,#151,.F.);
#225 = PLANE('',#255);
#255 = AXIS2_PLACEMENT_3D('',#112,#24,#102);

/* Left X=0, normal -X */
#206 = ADVANCED_FACE('',(#216),#226,.T.);
#216 = FACE_OUTER_BOUND('',#236,.T.);
#236 = EDGE_LOOP('',(#271,#272,#273,#274));
#271 = ORIENTED_EDGE('',*,*,#143,.T.);
#272 = ORIENTED_EDGE('',*,*,#148,.T.);
#273 = ORIENTED_EDGE('',*,*,#147,.F.);
#274 = ORIENTED_EDGE('',*,*,#153,.F.);
#226 = PLANE('',#256);
#256 = AXIS2_PLACEMENT_3D('',#113,#102,#103);

#900 = ( GEOMETRIC_REPRESENTATION_CONTEXT(3) GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#904)) GLOBAL_UNIT_ASSIGNED_CONTEXT((#901,#902,#903)) REPRESENTATION_CONTEXT('Context #1','3D Context') );
#901 = ( LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.) );
#902 = ( NAMED_UNIT(*) PLANE_ANGLE_UNIT() SI_UNIT($,.RADIAN.) );
#903 = ( NAMED_UNIT(*) SI_UNIT($,.STERADIAN.) SOLID_ANGLE_UNIT() );
#904 = UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-07),#901,'distance_accuracy_value','accuracy');
ENDSEC;
END-ISO-10303-21;
"#
    .to_string()
}

fn make_box_mesh(name: &str, min: DVec3, max: DVec3) -> TriangleMeshBody {
    let vertices_mm = vec![
        DVec3::new(min.x, min.y, min.z),
        DVec3::new(max.x, min.y, min.z),
        DVec3::new(max.x, max.y, min.z),
        DVec3::new(min.x, max.y, min.z),
        DVec3::new(min.x, min.y, max.z),
        DVec3::new(max.x, min.y, max.z),
        DVec3::new(max.x, max.y, max.z),
        DVec3::new(min.x, max.y, max.z),
    ];
    let raw_tris: [[u32; 3]; 12] = [
        [0, 2, 1],
        [0, 3, 2],
        [4, 5, 6],
        [4, 6, 7],
        [0, 1, 5],
        [0, 5, 4],
        [3, 7, 6],
        [3, 6, 2],
        [0, 4, 7],
        [0, 7, 3],
        [1, 2, 6],
        [1, 6, 5],
    ];
    let triangles = raw_tris
        .into_iter()
        .map(|indices| {
            let v0 = vertices_mm[indices[0] as usize];
            let v1 = vertices_mm[indices[1] as usize];
            let v2 = vertices_mm[indices[2] as usize];
            MeshTriangle {
                indices,
                normal: (v1 - v0).cross(v2 - v0).normalize_or_zero(),
                aabb: Aabb3::from_points([v0, v1, v2]),
            }
        })
        .collect();
    let sz = max - min;
    TriangleMeshBody {
        id: BodyId(0),
        name: name.to_string(),
        format: MeshFormat::StlBinary,
        detected_unit: Some(MeshUnitKind::Millimeter),
        applied_unit: MeshUnitKind::Millimeter,
        vertices_mm,
        triangles,
        aabb_mm: Aabb3::new(min, max),
        diagnostics: MeshDiagnostics {
            raw_triangle_count: 12,
            valid_triangle_count: 12,
            degenerate_triangles_removed: 0,
            welded_vertex_count: 8,
            open_boundary_edges: 0,
            non_manifold_edges: 0,
            is_watertight: true,
            signed_volume_mm3: sz.x * sz.y * sz.z,
        },
    }
}

#[test]
fn step_nauo_shared_shell_instancing_preserves_names_keys_exact_transforms_and_extract_body() {
    let step = synthetic_nauo_shared_shell_assembly_step();
    let doc = MonstertruckKernel
        .load_step_bytes("nauo.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .unwrap();

    assert_eq!(
        doc.bodies.len(),
        2,
        "shared CLOSED_SHELL referenced by 2 NAUO occurrences must materialize 2 SolidBodies"
    );
    assert_eq!(doc.faces.len(), 12);
    assert_eq!(doc.edges.len(), 24);

    let b0 = &doc.bodies[0];
    let b1 = &doc.bodies[1];
    assert!(b0.name.contains("Bolt_Left"), "got '{}'", b0.name);
    assert!(b1.name.contains("Bolt_Right"), "got '{}'", b1.name);
    assert_eq!(b0.step_entity_id, Some(37));
    assert_eq!(b1.step_entity_id, Some(37));
    assert!(b0.occurrence_key.is_some());
    assert!(b1.occurrence_key.is_some());
    assert_ne!(b0.occurrence_key, b1.occurrence_key);

    // Instance 1: X in [0, 10], Y in [0, 6], Z in [0, 5]
    assert!(approx_eq(b0.aabb_mm.min.x, 0.0, 1e-4));
    assert!(approx_eq(b0.aabb_mm.max.x, 10.0, 1e-4));
    assert!(approx_eq(b0.aabb_mm.min.y, 0.0, 1e-4));
    assert!(approx_eq(b0.aabb_mm.max.y, 6.0, 1e-4));

    // Instance 2: rotated +90 deg about +Z (so local X=[0..10] -> +Y=[0..10], local Y=[0..6] -> -X=[-6..0])
    // then translated by (+50, +10, 0) => X in [44, 50], Y in [10, 20], Z in [0, 5]
    assert!(
        approx_eq(b1.aabb_mm.min.x, 44.0, 1e-4),
        "b1={:?}",
        b1.aabb_mm
    );
    assert!(
        approx_eq(b1.aabb_mm.max.x, 50.0, 1e-4),
        "b1={:?}",
        b1.aabb_mm
    );
    assert!(
        approx_eq(b1.aabb_mm.min.y, 10.0, 1e-4),
        "b1={:?}",
        b1.aabb_mm
    );
    assert!(
        approx_eq(b1.aabb_mm.max.y, 20.0, 1e-4),
        "b1={:?}",
        b1.aabb_mm
    );
    assert!(approx_eq(b1.aabb_mm.max.z, 5.0, 1e-4));

    // Independent extract_body preserves exact geometry with dense 0-based IDs
    let extracted1 = doc.extract_body(b1.id).unwrap();
    assert_eq!(extracted1.bodies.len(), 1);
    assert_eq!(extracted1.bodies[0].id, BodyId(0));
    assert_eq!(extracted1.faces.len(), 6);
    assert_eq!(extracted1.edges.len(), 12);
    assert!(approx_eq(extracted1.aabb_mm.min.x, 44.0, 1e-4));
    assert!(approx_eq(extracted1.aabb_mm.max.y, 20.0, 1e-4));
    assert_eq!(extracted1.bodies[0].occurrence_key, b1.occurrence_key);

    // Multi-body rematch scoping: binding on Body 0 stays on Body 0 and preserves model_id!
    let top_face_b0 = b0
        .faces
        .iter()
        .copied()
        .find(|&fid| {
            matches!(
                doc.face(fid).unwrap().surface,
                SurfaceKind::Plane { normal, .. } if normal.z > 0.99
            )
        })
        .unwrap();
    let bind0 = doc
        .bind_face_for_model(Some("assy_model"), top_face_b0)
        .unwrap();
    let RematchOutcome::Matched {
        id: matched_fid,
        updated_binding,
        ..
    } = rematch_face(&doc, &bind0)
    else {
        panic!("expected Body 0 top face to rematch cleanly");
    };
    assert_eq!(matched_fid, top_face_b0);
    assert_eq!(updated_binding.model_id.as_deref(), Some("assy_model"));
    assert_eq!(updated_binding.body_id, BodyId(0));

    // Loop & edge rematch also preserve model_id
    let lp_id = doc.face(top_face_b0).unwrap().outer_loop.unwrap();
    let lp_bind = doc.bind_loop_for_model(Some("assy_model"), lp_id).unwrap();
    let RematchOutcome::Matched {
        updated_binding: lp_upd,
        ..
    } = rematch_loop(&doc, &lp_bind)
    else {
        panic!("expected loop rematch");
    };
    assert_eq!(lp_upd.model_id.as_deref(), Some("assy_model"));

    let edge_id = b0.edges[0];
    let edge_bind = doc
        .bind_edge_for_model(Some("assy_model"), edge_id)
        .unwrap();
    let RematchOutcome::Matched {
        updated_binding: e_upd,
        ..
    } = rematch_edge(&doc, &edge_bind)
    else {
        panic!("expected edge rematch");
    };
    assert_eq!(e_upd.model_id.as_deref(), Some("assy_model"));
}

#[test]
fn compose_mixes_step_solid_and_two_meshes_with_disjoint_body_ids_sentinels_and_provenance() {
    let step = sample_multi_feature_bracket_step(false).unwrap();
    let step_doc = MonstertruckKernel
        .load_step_bytes("bracket.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .unwrap();
    let stl_a = CadDocument::from_mesh(
        "mesh_a.stl".to_string(),
        make_box_mesh(
            "Mesh A",
            DVec3::new(0.0, 0.0, 0.0),
            DVec3::new(20.0, 20.0, 10.0),
        ),
    );
    let stl_b = CadDocument::from_mesh(
        "mesh_b.stl".to_string(),
        make_box_mesh(
            "Mesh B",
            DVec3::new(0.0, 0.0, 0.0),
            DVec3::new(15.0, 15.0, 8.0),
        ),
    );

    let shift_a = RigidFrame3::IDENTITY.with_origin(DVec3::new(120.0, 0.0, 0.0));
    let shift_b = RigidFrame3::IDENTITY.with_origin(DVec3::new(160.0, 0.0, 0.0));

    let composed = CadDocument::compose(&[
        ComposedPartInput {
            key: PartKey::whole_model("step_1"),
            display_name: "Bracket".to_string(),
            doc: &step_doc,
            body_filter: None,
            transform: RigidFrame3::IDENTITY,
            mirror_x: false,
            mirror_y: false,
        },
        ComposedPartInput {
            key: PartKey::whole_model("stl_a"),
            display_name: "Mesh A".to_string(),
            doc: &stl_a,
            body_filter: None,
            transform: shift_a,
            mirror_x: false,
            mirror_y: false,
        },
        ComposedPartInput {
            key: PartKey::whole_model("stl_b"),
            display_name: "Mesh B".to_string(),
            doc: &stl_b,
            body_filter: None,
            transform: shift_b,
            mirror_x: false,
            mirror_y: false,
        },
    ]);

    let doc = &composed.doc;
    let prov = &composed.provenance;

    // 1. Globally unique sequential BodyIds across BOTH `doc.bodies` and `doc.meshes`!
    assert_eq!(doc.bodies.len(), 1);
    assert_eq!(doc.meshes.len(), 2);
    assert_eq!(doc.bodies[0].id, BodyId(0));
    assert_eq!(doc.meshes[0].id, BodyId(1));
    assert_eq!(doc.meshes[1].id, BodyId(2));

    // 2. Distinct non-colliding per-mesh pick sentinel FaceIds!
    let s0 = mesh_face_sentinel_for_slot(0);
    let s1 = mesh_face_sentinel_for_slot(1);
    assert_ne!(s0, s1);
    assert!(is_mesh_face_sentinel(s0));
    assert!(is_mesh_face_sentinel(s1));
    assert_eq!(mesh_slot_from_sentinel(s0), Some(0));
    assert_eq!(mesh_slot_from_sentinel(s1), Some(1));
    assert_eq!(
        prov.mesh_sentinel_to_part.get(&s0),
        Some(&PartKey::whole_model("stl_a"))
    );
    assert_eq!(
        prov.mesh_sentinel_to_part.get(&s1),
        Some(&PartKey::whole_model("stl_b"))
    );
    assert_eq!(prov.part_display_name_for_mesh_sentinel(s0), Some("Mesh A"));
    assert_eq!(prov.part_display_name_for_mesh_sentinel(s1), Some("Mesh B"));

    // 3. Exact composed union AABB covers bracket [0..90] + Mesh A [120..140] + Mesh B [160..175]
    assert!(approx_eq(doc.aabb_mm.min.x, step_doc.aabb_mm.min.x, 1e-4));
    assert!(approx_eq(doc.aabb_mm.max.x, 175.0, 1e-4));

    // 4. Lossless bidirectional provenance lookup for STEP faces, edges, and loops
    let local_fid = step_doc.faces[0].id;
    let bind = step_doc
        .bind_face_for_model(Some("step_1"), local_fid)
        .unwrap();
    let composed_fid = doc.resolve_face_binding(&bind).unwrap();
    assert_eq!(
        prov.face_to_local.get(&composed_fid),
        Some(&(PartKey::whole_model("step_1"), local_fid))
    );
    assert_eq!(
        prov.local_to_face
            .get(&(PartKey::whole_model("step_1"), local_fid)),
        Some(&composed_fid)
    );
    // Excluded/missing model returns None (never accidentally resolves to another part!)
    let bad_bind = step_doc
        .bind_face_for_model(Some("nonexistent_model"), local_fid)
        .unwrap();
    assert!(doc.resolve_face_binding(&bad_bind).is_none());
}

fn signed_volume_pick_triangles(doc: &CadDocument, body_id: BodyId) -> f64 {
    let mut vol6 = 0.0_f64;
    for tri in &doc.render_mesh.pick_triangles {
        let Some(f) = doc.face(tri.face_id) else {
            continue;
        };
        if f.body_id != body_id {
            continue;
        }
        vol6 += tri.v0_mm.dot(tri.v1_mm.cross(tri.v2_mm));
    }
    vol6 / 6.0
}

fn signed_volume_mesh_body(mesh: &TriangleMeshBody) -> f64 {
    let mut vol6 = 0.0_f64;
    for tri in &mesh.triangles {
        let v0 = mesh.vertices_mm[tri.indices[0] as usize];
        let v1 = mesh.vertices_mm[tri.indices[1] as usize];
        let v2 = mesh.vertices_mm[tri.indices[2] as usize];
        vol6 += v0.dot(v1.cross(v2));
    }
    vol6 / 6.0
}

#[test]
fn compose_mirrored_step_brep_preserves_right_handed_solid_loops_arcs_and_provenance() {
    let step = chip_fixtures::sample_multi_feature_bracket_step(false).unwrap();
    let step_doc = MonstertruckKernel
        .load_step_bytes("bracket.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .unwrap();

    let src_vol = signed_volume_pick_triangles(&step_doc, BodyId(0));
    assert!(
        src_vol > 100.0,
        "source STEP bracket must have positive signed volume, got {src_vol}"
    );

    let key_orig = PartKey::whole_model("bracket");
    let key_mx = PartKey::whole_model("bracket").with_instance("mirror_x");
    let key_mxy = PartKey::whole_model("bracket").with_instance("mirror_xy");

    let composed = CadDocument::compose(&[
        ComposedPartInput {
            key: key_orig.clone(),
            display_name: "Bracket".to_string(),
            doc: &step_doc,
            body_filter: None,
            transform: RigidFrame3::IDENTITY,
            mirror_x: false,
            mirror_y: false,
        },
        ComposedPartInput {
            key: key_mx.clone(),
            display_name: "Bracket #mirror_x".to_string(),
            doc: &step_doc,
            body_filter: None,
            transform: RigidFrame3::IDENTITY.with_origin(DVec3::new(200.0, 0.0, 0.0)),
            mirror_x: true,
            mirror_y: false,
        },
        ComposedPartInput {
            key: key_mxy.clone(),
            display_name: "Bracket #mirror_xy".to_string(),
            doc: &step_doc,
            body_filter: None,
            transform: RigidFrame3::IDENTITY.with_origin(DVec3::new(0.0, 200.0, 0.0)),
            mirror_x: true,
            mirror_y: true,
        },
    ]);

    let doc = &composed.doc;
    let prov = &composed.provenance;
    assert_eq!(doc.bodies.len(), 3);

    // 1. Positive signed volume preserved under both single (det = -1) and double (det = +1) reflection!
    let vol_orig = signed_volume_pick_triangles(doc, BodyId(0));
    let vol_mx = signed_volume_pick_triangles(doc, BodyId(1));
    let vol_mxy = signed_volume_pick_triangles(doc, BodyId(2));
    assert!(
        approx_eq(vol_mx, vol_orig, vol_orig * 1e-4),
        "single-mirror B-Rep signed volume must stay positive and match source: orig={vol_orig}, mx={vol_mx}"
    );
    assert!(
        approx_eq(vol_mxy, vol_orig, vol_orig * 1e-4),
        "double-mirror B-Rep signed volume must stay positive and match source: orig={vol_orig}, mxy={vol_mxy}"
    );

    // 2. RenderMesh triangle geometric normals agree with vertex normals on mirrored body!
    let mx_body = &doc.bodies[1];
    let mut checked_tris = 0usize;
    for tri in doc.render_mesh.indices.as_chunks::<3>().0 {
        let v0 = doc.render_mesh.vertices[tri[0] as usize];
        if !mx_body.faces.contains(&chip_cad::FaceId(v0.face_id)) {
            continue;
        }
        let v1 = doc.render_mesh.vertices[tri[1] as usize];
        let v2 = doc.render_mesh.vertices[tri[2] as usize];
        let p0 = DVec3::new(
            v0.position_mm[0] as f64,
            v0.position_mm[1] as f64,
            v0.position_mm[2] as f64,
        );
        let p1 = DVec3::new(
            v1.position_mm[0] as f64,
            v1.position_mm[1] as f64,
            v1.position_mm[2] as f64,
        );
        let p2 = DVec3::new(
            v2.position_mm[0] as f64,
            v2.position_mm[1] as f64,
            v2.position_mm[2] as f64,
        );
        let geo_n = (p1 - p0).cross(p2 - p0).normalize_or_zero();
        let avg_n = DVec3::new(
            (v0.normal[0] + v1.normal[0] + v2.normal[0]) as f64,
            (v0.normal[1] + v1.normal[1] + v2.normal[1]) as f64,
            (v0.normal[2] + v1.normal[2] + v2.normal[2]) as f64,
        )
        .normalize_or_zero();
        if geo_n.length() > 1e-6 && avg_n.length() > 1e-6 {
            assert!(
                geo_n.dot(avg_n) > 0.5,
                "mirrored RenderMesh triangle winding disagrees with outward vertex normal: dot={}",
                geo_n.dot(avg_n)
            );
            checked_tris += 1;
        }
    }
    assert!(checked_tris > 10);

    // 3. Exact mirrored AABB: x' = 200 - x => [200 - max_x, 200 - min_x]
    let expected_min_x = 200.0 - step_doc.aabb_mm.max.x;
    let expected_max_x = 200.0 - step_doc.aabb_mm.min.x;
    assert!(approx_eq(mx_body.aabb_mm.min.x, expected_min_x, 1e-3));
    assert!(approx_eq(mx_body.aabb_mm.max.x, expected_max_x, 1e-3));

    // 4. BRepLoop edge order reversed & forward flipped on mirrored body, and CircleArc normal negated
    let orig_loop = &step_doc.loops[0];
    let mx_lid = prov
        .resolve_composed_loop_for_key(&key_mx, orig_loop.id)
        .unwrap();
    let mx_loop = doc.brep_loop(mx_lid).unwrap();
    assert_eq!(mx_loop.edges.len(), orig_loop.edges.len());
    for (idx, orig_eu) in orig_loop.edges.iter().enumerate() {
        let rev_eu = mx_loop.edges[mx_loop.edges.len() - 1 - idx];
        assert_eq!(rev_eu.forward, !orig_eu.forward);
    }

    let mut checked_arcs = 0usize;
    for src_e in &step_doc.edges {
        if let chip_cad::CurveKind::CircleArc { normal: src_n, .. } = src_e.curve {
            let mx_eid = prov
                .resolve_composed_edge_for_key(&key_mx, src_e.id)
                .unwrap();
            let mx_e = doc.edge(mx_eid).unwrap();
            let chip_cad::CurveKind::CircleArc { normal: mx_n, .. } = mx_e.curve else {
                panic!("expected CircleArc on mirrored edge");
            };
            let expected = DVec3::new(-src_n.x, src_n.y, src_n.z).normalize_or_zero();
            // Odd reflection negates transformed CircleArc normal so arc travel sense matches!
            assert!(
                mx_n.distance(-expected) < 1e-6,
                "expected negated reflected CircleArc normal {:?}, got {:?}",
                -expected,
                mx_n
            );
            checked_arcs += 1;
        }
    }
    assert!(
        checked_arcs > 0,
        "bracket STEP must contain CircleArc edges"
    );

    // 5. Unique provenance per instance_id!
    assert_eq!(
        prov.resolve_composed_body_for_key(&key_orig, BodyId(0)),
        Some(BodyId(0))
    );
    assert_eq!(
        prov.resolve_composed_body_for_key(&key_mx, BodyId(0)),
        Some(BodyId(1))
    );
    assert_eq!(
        prov.resolve_composed_body_for_key(&key_mxy, BodyId(0)),
        Some(BodyId(2))
    );
    assert_eq!(key_mx.selector_string(), "bracket#mirror_x");
}

#[test]
fn compose_mirrored_stl_mesh_preserves_positive_volume_and_outward_normals() {
    let raw_mesh = make_box_mesh(
        "AsymBox",
        DVec3::new(10.0, 5.0, 0.0),
        DVec3::new(40.0, 25.0, 12.0),
    );
    let src_vol = signed_volume_mesh_body(&raw_mesh);
    assert!(
        approx_eq(src_vol, 30.0 * 20.0 * 12.0, 1e-3),
        "source STL box volume should be 7200 mm^3, got {src_vol}"
    );
    let mesh_doc = CadDocument::from_mesh("asym.stl".to_string(), raw_mesh);

    let composed = CadDocument::compose(&[
        ComposedPartInput {
            key: PartKey::whole_model("stl_1"),
            display_name: "AsymBox".to_string(),
            doc: &mesh_doc,
            body_filter: None,
            transform: RigidFrame3::IDENTITY,
            mirror_x: false,
            mirror_y: false,
        },
        ComposedPartInput {
            key: PartKey::whole_model("stl_1").with_instance("mirror_y"),
            display_name: "AsymBox #mirror_y".to_string(),
            doc: &mesh_doc,
            body_filter: None,
            transform: RigidFrame3::IDENTITY.with_origin(DVec3::new(0.0, 60.0, 0.0)),
            mirror_x: false,
            mirror_y: true,
        },
    ]);

    assert_eq!(composed.doc.meshes.len(), 2);
    let mirrored = &composed.doc.meshes[1];
    let mirrored_vol = signed_volume_mesh_body(mirrored);
    assert!(
        approx_eq(mirrored_vol, src_vol, 1e-3),
        "mirrored STL signed volume must stay positive (+7200), got {mirrored_vol}"
    );
    for tri in &mirrored.triangles {
        let v0 = mirrored.vertices_mm[tri.indices[0] as usize];
        let v1 = mirrored.vertices_mm[tri.indices[1] as usize];
        let v2 = mirrored.vertices_mm[tri.indices[2] as usize];
        let geo_n = (v1 - v0).cross(v2 - v0).normalize_or_zero();
        assert!(
            geo_n.dot(tri.normal) > 0.99,
            "mirrored STL triangle winding disagrees with outward normal: geo={geo_n:?} stored={:?}",
            tri.normal
        );
    }
    // y' = 60 - y => [60 - 25, 60 - 5] = [35, 55]
    assert!(approx_eq(mirrored.aabb_mm.min.y, 35.0, 1e-6));
    assert!(approx_eq(mirrored.aabb_mm.max.y, 55.0, 1e-6));
}
