#![allow(clippy::unwrap_used, clippy::expect_used)]

use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, DVec3, Ray3, approx_eq};

use chip_cad::{
    CadKernel, CadPicker, MonstertruckKernel, PickFilter, PickTarget, StepUnitKind, SurfaceKind,
};
use chip_fixtures::*;

#[test]
fn roundtrips_sample_step_and_recognizes_planes_holes_and_arcs() {
    let step_mm = sample_machined_plate_step().unwrap();
    let kernel = MonstertruckKernel;
    let doc = kernel
        .load_step_bytes("sample.step", step_mm.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .unwrap();

    assert_eq!(doc.detected_unit, StepUnitKind::Millimeter);
    assert_eq!(doc.bodies.len(), 1);

    let size = doc.aabb_mm.size();
    assert!(approx_eq(size.x, 80.0, 0.05));
    assert!(approx_eq(size.y, 60.0, 0.05));
    assert!(approx_eq(size.z, 16.0, 0.05));

    let planar_count = doc
        .faces
        .iter()
        .filter(|f| matches!(f.surface, SurfaceKind::Plane { .. }))
        .count();
    assert!(
        planar_count >= 7,
        "expected >= 7 planar faces, got {planar_count}"
    );

    let internal_holes: Vec<f64> = doc
        .faces
        .iter()
        .filter_map(|f| match f.surface {
            SurfaceKind::Cylinder {
                radius_mm,
                is_internal: true,
                ..
            } => Some(radius_mm),
            _ => None,
        })
        .collect();
    assert!(
        internal_holes.iter().any(|&r| approx_eq(r, 8.0, 1e-3)),
        "expected R=8mm (Ø16mm) internal bore, got {internal_holes:?}"
    );
    assert!(
        internal_holes.iter().any(|&r| approx_eq(r, 4.0, 1e-3)),
        "expected R=4mm (Ø8mm) internal bore, got {internal_holes:?}"
    );

    let external_fillets: Vec<f64> = doc
        .faces
        .iter()
        .filter_map(|f| match f.surface {
            SurfaceKind::Cylinder {
                radius_mm,
                is_internal: false,
                ..
            } => Some(radius_mm),
            _ => None,
        })
        .collect();
    assert!(
        external_fillets.iter().any(|&r| approx_eq(r, 10.0, 1e-3)),
        "expected R=10mm external corner fillet, got {external_fillets:?}"
    );
}

#[test]
fn spatial_picker_prioritizes_top_edges_and_picks_planar_and_hole_faces() {
    let step_mm = sample_machined_plate_step().unwrap();
    let doc = MonstertruckKernel
        .load_step_bytes("sample.step", step_mm.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .unwrap();
    let picker = CadPicker::build(&doc);

    // 1. Ray straight down onto top planar face at (50, 20)
    let face_ray = Ray3::new(DVec3::new(50.0, 20.0, 50.0), DVec3::NEG_Z).unwrap();
    let hit_face = picker.pick(&doc, &face_ray, 0.2, PickFilter::Any).unwrap();
    match hit_face.target {
        PickTarget::Face(fid) => {
            let face = doc.face(fid).unwrap();
            assert!(matches!(face.surface, SurfaceKind::Plane { normal, .. } if normal.z > 0.99));
            assert!(approx_eq(hit_face.point_mm.z, 16.0, 1e-3));
        }
        other => panic!("expected Face hit, got {other:?}"),
    }

    // 2. Ray within 0.4 mm of front top edge `(35, 0.4, 16)` should prioritize the Edge over the top Face!
    let edge_ray = Ray3::new(DVec3::new(35.0, 0.4, 50.0), DVec3::NEG_Z).unwrap();
    let hit_edge = picker.pick(&doc, &edge_ray, 0.2, PickFilter::Any).unwrap();
    assert!(matches!(hit_edge.target, PickTarget::Edge(_)));

    // 3. EdgeLoops filter expands the picked edge to its full closed wire!
    let hit_loop = picker
        .pick(&doc, &edge_ray, 0.2, PickFilter::EdgeLoops)
        .unwrap();
    match hit_loop.target {
        PickTarget::Loop { edges, .. } => assert!(edges.len() >= 4),
        other => panic!("expected Loop hit, got {other:?}"),
    }
}

#[test]
fn multi_feature_fixture_supports_same_diameter_coplanar_blind_hole_and_open_chains() {
    use chip_cad::topology::{
        TopologyGraph, analyze_cylindrical_hole, find_coplanar_faces, find_same_diameter_holes,
        group_coaxial_holes,
    };

    let step = sample_multi_feature_bracket_step(false).unwrap();
    let doc = MonstertruckKernel
        .load_step_bytes(
            "multi_bracket.step",
            step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .unwrap();

    // 1. Verify 4x Ø6mm (R=3mm) through-holes (8 half-cylinder faces -> 4 logical holes!)
    let r3_seed = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder {
                    radius_mm,
                    is_internal: true,
                    ..
                } if approx_eq(radius_mm, 3.0, 1e-3)
            )
        })
        .unwrap()
        .id;

    let same_r3_faces = find_same_diameter_holes(&doc, r3_seed, 1e-3, 1e-3);
    let logical_r3 = group_coaxial_holes(&doc, &same_r3_faces, DVec3::Z);
    assert_eq!(
        logical_r3.len(),
        4,
        "expected 4 distinct logical Ø6mm mounting holes"
    );
    for hole in &logical_r3 {
        assert_eq!(
            hole.faces.len(),
            2,
            "each revolved STEP hole has 2 half-cylinder faces"
        );
        assert!(approx_eq(hole.span.top_proj_mm, 20.0, 0.05));
        assert!(approx_eq(hole.span.bottom_proj_mm, 0.0, 0.05));
        assert!(
            hole.span.is_through_hole,
            "mounting hole {:?} should be through",
            hole.primary_face
        );
    }

    // 2. Verify Ø10mm (R=5mm) blind hole is classified as blind with Z = 5..12 mm!
    let r5_blind = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder {
                    radius_mm,
                    is_internal: true,
                    ..
                } if approx_eq(radius_mm, 5.0, 1e-3)
            )
        })
        .unwrap()
        .id;
    let blind_span = analyze_cylindrical_hole(&doc, r5_blind, DVec3::Z).unwrap();
    assert!(approx_eq(blind_span.top_proj_mm, 12.0, 0.05));
    assert!(approx_eq(blind_span.bottom_proj_mm, 5.0, 0.05));
    assert!(
        !blind_span.is_through_hole,
        "recessed bore should be classified as a blind hole"
    );

    // 3. Verify coplanar pocket floors at Z = 12.0 mm and adjacent wall top Z = 20.0 mm
    let z12_floor = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { origin_mm, normal }
                if normal.z > 0.99 && approx_eq(origin_mm.z, 12.0, 1e-2)
            )
        })
        .unwrap()
        .id;
    let coplanar_z12 = find_coplanar_faces(&doc, z12_floor, 1e-3, 1e-2);
    assert_eq!(
        coplanar_z12.len(),
        2,
        "expected Pocket A and Pocket B floors at Z=12mm to match"
    );

    // 4. Verify TopologyGraph open-chain pathfinding along top outer edges across the R10 fillet
    let topo = TopologyGraph::build(&doc);
    let top_back_edge = doc
        .edges
        .iter()
        .find(|e| {
            approx_eq(e.aabb_mm.min.z, 20.0, 1e-2)
                && approx_eq(e.aabb_mm.max.y, 70.0, 1e-2)
                && approx_eq(e.aabb_mm.min.y, 70.0, 1e-2)
        })
        .unwrap()
        .id;
    let top_left_edge = doc
        .edges
        .iter()
        .find(|e| {
            approx_eq(e.aabb_mm.min.z, 20.0, 1e-2)
                && approx_eq(e.aabb_mm.max.x, 0.0, 1e-2)
                && approx_eq(e.aabb_mm.min.x, 0.0, 1e-2)
        })
        .unwrap()
        .id;
    let chain = topo
        .find_open_edge_chain(&doc, top_back_edge, top_left_edge)
        .unwrap();
    assert_eq!(
        chain.len(),
        3,
        "expected [top_back_edge -> R10 fillet arc -> top_left_edge], got {chain:?}"
    );

    // 5. Verify tilted STEP fixture exports & loads cleanly as 1 manifold solid
    let tilted_step = sample_multi_feature_bracket_step(true).unwrap();
    let tilted_doc = MonstertruckKernel
        .load_step_bytes(
            "tilted.step",
            tilted_step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .unwrap();
    assert_eq!(tilted_doc.bodies.len(), 1);
}

#[test]
fn tutorial_minimal_step_fixtures_roundtrip_with_exact_minimal_features() {
    let kernel = MonstertruckKernel;

    // 01 Facing Billet: 100 x 80 x 20 mm plain box (6 planar faces, zero holes)
    let facing_step = tutorial_facing_billet_step().unwrap();
    let facing_doc = kernel
        .load_step_bytes(
            "01-facing-billet.step",
            facing_step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .unwrap();
    assert!(approx_eq(facing_doc.aabb_mm.size().x, 100.0, 1e-2));
    assert!(approx_eq(facing_doc.aabb_mm.size().y, 80.0, 1e-2));
    assert!(approx_eq(facing_doc.aabb_mm.size().z, 20.0, 1e-2));
    assert_eq!(facing_doc.faces.len(), 6);

    // 02 Contour Plate: 100 x 70 x 12 mm with 1 external R10 fillet & 1 45° chamfer (zero holes)
    let contour_step = tutorial_contour_plate_step().unwrap();
    let contour_doc = kernel
        .load_step_bytes(
            "02-contour-plate.step",
            contour_step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .unwrap();
    assert!(approx_eq(contour_doc.aabb_mm.size().x, 100.0, 1e-2));
    assert!(approx_eq(contour_doc.aabb_mm.size().y, 70.0, 1e-2));
    assert!(approx_eq(contour_doc.aabb_mm.size().z, 12.0, 1e-2));
    assert_eq!(
        contour_doc
            .faces
            .iter()
            .filter(|f| matches!(
                f.surface,
                SurfaceKind::Cylinder {
                    is_internal: true,
                    ..
                }
            ))
            .count(),
        0
    );

    // 03 Pocket Block: 100 x 80 x 20 mm with 1 closed island pocket (Z=12) + 1 open step (Z=14)
    let pocket_step = tutorial_pocket_block_step().unwrap();
    let pocket_doc = kernel
        .load_step_bytes(
            "03-pocket-block.step",
            pocket_step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .unwrap();
    assert!(approx_eq(pocket_doc.aabb_mm.size().x, 100.0, 1e-2));
    assert!(approx_eq(pocket_doc.aabb_mm.size().y, 80.0, 1e-2));
    assert!(approx_eq(pocket_doc.aabb_mm.size().z, 20.0, 1e-2));
    let pkt_floor = pocket_doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { origin_mm, normal }
                if normal.z > 0.99 && approx_eq(origin_mm.z, 12.0, 1e-2)
            )
        })
        .unwrap();
    assert_eq!(pkt_floor.inner_loops.len(), 1);
    assert!(pocket_doc.faces.iter().any(|f| matches!(
        f.surface,
        SurfaceKind::Plane { origin_mm, normal }
        if normal.z > 0.99 && approx_eq(origin_mm.z, 14.0, 1e-2)
    )));

    // 04 Drill & Bore Plate: 100 x 70 x 16 mm with 4x Ø6mm through-holes + 1x Ø18mm blind bore
    let drill_step = tutorial_drill_bore_plate_step().unwrap();
    let drill_doc = kernel
        .load_step_bytes(
            "04-drill-bore-plate.step",
            drill_step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .unwrap();
    assert!(approx_eq(drill_doc.aabb_mm.size().x, 100.0, 1e-2));
    assert!(approx_eq(drill_doc.aabb_mm.size().y, 70.0, 1e-2));
    assert!(approx_eq(drill_doc.aabb_mm.size().z, 16.0, 1e-2));
    let r3_faces: Vec<_> = drill_doc
        .faces
        .iter()
        .filter(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder {
                    radius_mm,
                    is_internal: true,
                    ..
                } if approx_eq(radius_mm, 3.0, 1e-2)
            )
        })
        .collect();
    assert!(!r3_faces.is_empty());
    let r9_faces: Vec<_> = drill_doc
        .faces
        .iter()
        .filter(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder {
                    radius_mm,
                    is_internal: true,
                    ..
                } if approx_eq(radius_mm, 9.0, 1e-2)
            )
        })
        .collect();
    assert!(!r9_faces.is_empty());

    // 05 Adaptive Pocket Block: 100 x 80 x 20 mm with 1 deep Z=10mm island pocket
    let adp_step = tutorial_adaptive_pocket_step().unwrap();
    let adp_doc = kernel
        .load_step_bytes(
            "05-adaptive-pocket.step",
            adp_step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .unwrap();
    assert!(approx_eq(adp_doc.aabb_mm.size().x, 100.0, 1e-2));
    assert!(approx_eq(adp_doc.aabb_mm.size().y, 80.0, 1e-2));
    assert!(approx_eq(adp_doc.aabb_mm.size().z, 20.0, 1e-2));
    let adp_floor = adp_doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { origin_mm, normal }
                if normal.z > 0.99 && approx_eq(origin_mm.z, 10.0, 1e-2)
            )
        })
        .unwrap();
    assert_eq!(adp_floor.inner_loops.len(), 1);

    // 06 Chamfer & Engrave Block: 100 x 70 x 18 mm with 1 modeled 45° x 1.5 mm front bevel
    let ch_step = tutorial_chamfer_engrave_block_step().unwrap();
    let ch_doc = kernel
        .load_step_bytes(
            "06-chamfer-engrave-block.step",
            ch_step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .unwrap();
    assert!(approx_eq(ch_doc.aabb_mm.size().x, 100.0, 1e-2));
    assert!(approx_eq(ch_doc.aabb_mm.size().y, 70.0, 1e-2));
    assert!(approx_eq(ch_doc.aabb_mm.size().z, 18.0, 1e-2));
    assert!(ch_doc.faces.iter().any(|f| matches!(
        f.surface,
        SurfaceKind::Plane { normal, .. }
        if normal.z > 0.65 && normal.z < 0.76
    )));
}

#[test]
fn tutorial_indexed_4side_block_step_roundtrips_with_exact_face_normals_and_angles() {
    let step = tutorial_indexed_4side_block_step().unwrap();
    let doc = MonstertruckKernel
        .load_step_bytes(
            "11-indexed-multiface-block.step",
            step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .unwrap();

    assert_eq!(doc.bodies.len(), 1);
    let size = doc.aabb_mm.size();
    assert!(approx_eq(size.x, 70.0, 1e-2));
    assert!(approx_eq(size.y, 32.0, 1e-2));
    assert!(approx_eq(size.z, 32.0, 1e-2));
    assert!(approx_eq(doc.aabb_mm.min.x, -35.0, 1e-2));
    assert!(approx_eq(doc.aabb_mm.max.x, 35.0, 1e-2));
    assert!(approx_eq(doc.aabb_mm.min.y, -16.0, 1e-2));
    assert!(approx_eq(doc.aabb_mm.max.y, 16.0, 1e-2));
    assert!(approx_eq(doc.aabb_mm.min.z, -16.0, 1e-2));
    assert!(approx_eq(doc.aabb_mm.max.z, 16.0, 1e-2));

    // Verify exact right-hand X/A index angles for all 5 radial planar faces: 0°, 45°, 90°, 180°, 270°
    // (For XAxis RightHandCcw: e1 = +Z, e2 = -Y -> angle = (-atan2(-n.y, n.z)).rem_euclid(360))
    let mut radial_angles: Vec<f64> = doc
        .faces
        .iter()
        .filter_map(|f| match f.surface {
            SurfaceKind::Plane { normal, .. } if normal.x.abs() < 1e-3 => {
                let c1 = normal.z;
                let c2 = -normal.y;
                if c1.hypot(c2) > 0.5 {
                    let a = (-c2.atan2(c1).to_degrees()).rem_euclid(360.0);
                    Some(if (a - 360.0).abs() < 1e-6 { 0.0 } else { a })
                } else {
                    None
                }
            }
            _ => None,
        })
        .collect();
    radial_angles.sort_by(f64::total_cmp);

    for expected_deg in [0.0_f64, 45.0, 90.0, 180.0, 270.0] {
        assert!(
            radial_angles
                .iter()
                .any(|&a| approx_eq(a, expected_deg, 1e-2)),
            "expected planar face at index angle {expected_deg}°, found angles: {radial_angles:?}"
        );
    }
    assert_eq!(doc.faces.len(), 7, "expected clean 7-face chamfered prism");
}

#[test]
fn sample_threaded_manifold_step_roundtrips_with_pilot_holes_and_proud_boss() {
    use chip_cad::topology::{find_same_diameter_holes, group_coaxial_holes};

    let step = sample_threaded_manifold_step().unwrap();
    let doc = MonstertruckKernel
        .load_step_bytes(
            "18-threaded-manifold.step",
            step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .unwrap();

    assert_eq!(doc.bodies.len(), 1);
    let size = doc.aabb_mm.size();
    assert!(approx_eq(size.x, 80.0, 1e-2));
    assert!(approx_eq(size.y, 60.0, 1e-2));
    assert!(approx_eq(size.z, 20.0, 1e-2));

    // 2× Ø6.80 mm (R = 3.40 mm) M8 pilot holes
    let m8_seed = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder {
                    radius_mm,
                    is_internal: true,
                    ..
                } if approx_eq(radius_mm, 3.40, 1e-2)
            )
        })
        .unwrap()
        .id;
    let m8_holes = group_coaxial_holes(
        &doc,
        &find_same_diameter_holes(&doc, m8_seed, 1e-3, 1e-3),
        DVec3::Z,
    );
    assert_eq!(m8_holes.len(), 2);
    for h in &m8_holes {
        assert!(h.span.is_through_hole);
        assert!(approx_eq(h.span.top_proj_mm, 12.0, 0.05));
        assert!(approx_eq(h.span.bottom_proj_mm, 0.0, 0.05));
    }

    // 2× Ø5.11 mm (R = 2.555 mm) 1/4-20 UNC pilot holes
    let unc_seed = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder {
                    radius_mm,
                    is_internal: true,
                    ..
                } if approx_eq(radius_mm, 2.555, 1e-2)
            )
        })
        .unwrap()
        .id;
    let unc_holes = group_coaxial_holes(
        &doc,
        &find_same_diameter_holes(&doc, unc_seed, 1e-3, 1e-3),
        DVec3::Z,
    );
    assert_eq!(unc_holes.len(), 2);

    // 1× proud Ø12.0 mm (R = 6.0 mm) external circular boss (`Z = 12..20 mm`)
    let boss_cyl_count = doc
        .faces
        .iter()
        .filter(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder {
                    radius_mm,
                    is_internal: false,
                    ..
                } if approx_eq(radius_mm, 6.0, 1e-2)
            )
        })
        .count();
    assert_eq!(
        boss_cyl_count, 2,
        "revolved Ø12 mm boss has 2 half-cylinders"
    );

    let boss_top = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { origin_mm, normal }
                if normal.z > 0.99 && approx_eq(origin_mm.z, 20.0, 1e-2)
            )
        })
        .expect("expected circular boss top face at Z = 20 mm");
    assert!(approx_eq(
        boss_top.area_mm2,
        std::f64::consts::PI * 36.0,
        0.5
    ));
}

#[test]
fn sample_undercut_deburr_block_step_bytes_roundtrips_with_tslot_dovetail_and_overhang() {
    let bytes = sample_undercut_deburr_block_step_bytes().unwrap();
    let doc = MonstertruckKernel
        .load_step_bytes(
            "sample_undercut_deburr_block.step",
            &bytes,
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .unwrap();

    assert_eq!(doc.bodies.len(), 1);
    let size = doc.aabb_mm.size();
    assert!(approx_eq(size.x, 100.0, 1e-2));
    assert!(approx_eq(size.y, 80.0, 1e-2));
    assert!(approx_eq(size.z, 28.0, 1e-2));

    // Verify both M8 T-slot floor (Y=20, Z=14) and 60° dovetail floor (Y=52, Z=14) have +Z outward normals
    let slot_floors: Vec<_> = doc
        .faces
        .iter()
        .filter(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { origin_mm, normal }
                if normal.z > 0.99 && approx_eq(origin_mm.z, 14.0, 0.05)
            )
        })
        .collect();
    assert_eq!(
        slot_floors.len(),
        2,
        "expected exactly 2 slot floor faces at Z=14 (T-slot & 60° dovetail), got {}",
        slot_floors.len()
    );

    // Verify T-slot overhanging ceiling faces (`normal.z < -0.99` at `Z = 20.0`)
    let tslot_ceilings = doc
        .faces
        .iter()
        .filter(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { origin_mm, normal }
                if normal.z < -0.99 && approx_eq(origin_mm.z, 20.0, 0.05)
            )
        })
        .count();
    assert_eq!(tslot_ceilings, 2, "expected 2 T-slot ceiling lips at Z=20");

    // Verify 2x 60° dovetail overhanging flank faces (`normal.z ≈ -0.5, |normal.y| ≈ 0.866`)
    let dovetail_flanks = doc
        .faces
        .iter()
        .filter(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { normal, .. }
                if approx_eq(normal.z, -0.5, 1e-2) && approx_eq(normal.y.abs(), 0.8660254, 1e-2)
            )
        })
        .count();
    assert_eq!(dovetail_flanks, 2, "expected 2x 60° dovetail flanks");

    // Verify +Y sloped overhang wall (`normal.y > 0.9, normal.z ≈ -0.298`) & tangent R=3 concave cylinder
    let overhang_wall = doc.faces.iter().any(|f| {
        matches!(
            f.surface,
            SurfaceKind::Plane { normal, .. }
            if normal.y > 0.9 && normal.z < -0.25 && normal.z > -0.35
        )
    });
    assert!(overhang_wall, "expected +Y sloped overhang wall");
    let groove_cyl = doc.faces.iter().any(|f| {
        matches!(
            f.surface,
            SurfaceKind::Cylinder { radius_mm, .. } if approx_eq(radius_mm, 3.0, 0.05)
        )
    });
    assert!(groove_cyl, "expected tangent R=3.0 mm concave groove arc");
}

#[test]
fn sample_dovetail_rail_keyway_and_curved_deburr_and_3mf_and_svg_fixtures_roundtrip() {
    use chip_cad::{MeshImportOptions, MeshUnitKind, load_mesh_bytes};
    use chip_fixtures::sample_sculpted_mount_3mf_bytes;

    // 1. Dovetail rail + blind keyway + Ø8 mm entry bore STEP
    let dove_bytes = sample_dovetail_rail_keyway_step_bytes().unwrap();
    let dove_doc = MonstertruckKernel
        .load_step_bytes(
            "sample_dovetail_rail_keyway.step",
            &dove_bytes,
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .unwrap();
    assert_eq!(dove_doc.bodies.len(), 1);
    let dsz = dove_doc.aabb_mm.size();
    assert!(approx_eq(dsz.x, 90.0, 1e-2));
    assert!(approx_eq(dsz.y, 50.0, 1e-2));
    assert!(approx_eq(dsz.z, 22.0, 1e-2));

    // 2x external 60° overhanging dovetail flanks (`normal.z ≈ -0.5, |normal.y| ≈ 0.866`)
    let ext_flanks = dove_doc
        .faces
        .iter()
        .filter(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { normal, .. }
                if approx_eq(normal.z, -0.5, 1e-2) && approx_eq(normal.y.abs(), 0.8660254, 1e-2)
            )
        })
        .count();
    assert_eq!(ext_flanks, 2, "expected 2 external 60° dovetail flanks");

    // Blind top keyway floor at Z = 16.0 and Ø8.0 mm (R = 4.0) entry bore
    assert!(dove_doc.faces.iter().any(|f| {
        matches!(
            f.surface,
            SurfaceKind::Plane { origin_mm, normal }
            if normal.z > 0.99 && approx_eq(origin_mm.z, 16.0, 0.05)
        )
    }));
    assert!(dove_doc.faces.iter().any(|f| {
        matches!(
            f.surface,
            SurfaceKind::Cylinder {
                radius_mm,
                is_internal: true,
                ..
            } if approx_eq(radius_mm, 4.0, 0.05)
        )
    }));

    // 2. Curved sloped boss + underside overhang combo STEP
    let curv_bytes = sample_curved_deburr_overhang_step_bytes().unwrap();
    let curv_doc = MonstertruckKernel
        .load_step_bytes(
            "sample_curved_deburr_overhang.step",
            &curv_bytes,
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .unwrap();
    assert_eq!(curv_doc.bodies.len(), 1);
    let csz = curv_doc.aabb_mm.size();
    assert!(approx_eq(csz.x, 80.0, 1e-2));
    assert!(approx_eq(csz.y, 50.0, 1e-2));
    assert!(
        (23.0..=23.5).contains(&csz.z),
        "expected curved arch Z height in [23.0, 23.5], got {}",
        csz.z
    );
    assert!(curv_doc.faces.iter().any(|f| {
        matches!(
            f.surface,
            SurfaceKind::Plane { origin_mm, normal }
            if normal.z < -0.99 && approx_eq(origin_mm.z, 9.5, 0.05)
        )
    }));

    // 3. Watertight unit-aware millimeter 3MF sculpted mount bracket
    let mf_bytes = sample_sculpted_mount_3mf_bytes();
    let mesh = load_mesh_bytes("08-bracket.3mf", &mf_bytes, &MeshImportOptions::default()).unwrap();
    assert_eq!(mesh.applied_unit, MeshUnitKind::Millimeter);
    assert!(mesh.diagnostics.is_watertight);
    assert_eq!(mesh.diagnostics.open_boundary_edges, 0);
    assert_eq!(mesh.diagnostics.non_manifold_edges, 0);
    assert!(mesh.diagnostics.signed_volume_mm3 > 0.0);
    let msz = mesh.aabb_mm.size();
    assert!(approx_eq(msz.x, 80.0, 0.05));
    assert!(approx_eq(msz.y, 56.0, 0.05));
    assert!(approx_eq(msz.z, 20.0, 0.05));

    // 4. Clean 96 DPI SVG badge bytes containing cubic Béziers & layers
    let svg_bytes = sample_svg_badge_bytes();
    let svg_str = std::str::from_utf8(&svg_bytes).unwrap();
    assert!(svg_str.contains("id=\"OUTLINE\""));
    assert!(svg_str.contains("id=\"EMBLEM_POCKET\""));
    assert!(svg_str.contains("id=\"VCARVE_ACCENT\""));
    assert!(svg_str.contains(" C "));
}

/// Builds a synthetic 3-shell ISO 10303-21 STEP assembly with deliberately out-of-order
/// shell entity IDs (`#300`, `#100`, `#200`) containing:
/// - `#100`: planar-capped cylinder (exercises the 3D planar-cap pre-filter + periodic bucket)
/// - `#200`: 6-face rectangular prism (exercises planar extraction + global offset merging)
/// - `#300`: cylinder with non-planar 360° top loop + interior cutout window (exercises unwrapped chart)
fn synthetic_multi_shell_step() -> String {
    "\
ISO-10303-21;
HEADER;
FILE_DESCRIPTION(('Multi-Shell Determinism Fixture'),'2;1');
FILE_NAME('multi_shell.step','2026-12-02T00:00:00',(''),(''),'ChipCutter','ChipCutter','');
FILE_SCHEMA(('AUTOMOTIVE_DESIGN { 1 0 10303 214 1 1 1 1 }'));
ENDSEC;
DATA;
#1 = APPLICATION_PROTOCOL_DEFINITION('international standard','automotive_design',2000,#2);
#2 = APPLICATION_CONTEXT('core data for automotive mechanical design processes');
#3 = SHAPE_DEFINITION_REPRESENTATION(#4,#10);
#4 = PRODUCT_DEFINITION_SHAPE('','',#5);
#5 = PRODUCT_DEFINITION('design','',#6,#9);
#6 = PRODUCT_DEFINITION_FORMATION('','',#7);
#7 = PRODUCT('MultiShell','MultiShell','',(#8));
#8 = PRODUCT_CONTEXT('',#2,'mechanical');
#9 = PRODUCT_DEFINITION_CONTEXT('part definition',#2,'design');
#10 = ADVANCED_BREP_SHAPE_REPRESENTATION('',(#11,#15,#16,#17),#900);
#11 = AXIS2_PLACEMENT_3D('',#12,#13,#14);
#12 = CARTESIAN_POINT('',(0.,0.,0.));
#13 = DIRECTION('',(0.,0.,1.));
#14 = DIRECTION('',(1.,0.,0.));
#15 = MANIFOLD_SOLID_BREP('SteppedCyl',#300);
#16 = MANIFOLD_SOLID_BREP('PlainCyl',#100);
#17 = MANIFOLD_SOLID_BREP('Box',#200);
#18 = DIRECTION('',(0.,1.,0.));
#19 = DIRECTION('',(0.,0.,-1.));
#20 = DIRECTION('',(-1.,0.,0.));
#21 = DIRECTION('',(0.,-1.,0.));
#22 = VECTOR('',#13,1.);
#23 = VECTOR('',#19,1.);
#24 = VECTOR('',#14,1.);
#25 = VECTOR('',#20,1.);
#26 = VECTOR('',#18,1.);
#27 = VECTOR('',#21,1.);

/* --- Shell #300 (declared first, must sort last -> BodyId(2)): stepped + holed cylinder at X=50 --- */
#300 = CLOSED_SHELL('',(#301,#302));
#301 = ADVANCED_FACE('',(#303,#304,#305),#340,.F.);
#303 = FACE_BOUND('',#306,.T.);
#304 = FACE_BOUND('',#307,.T.);
#305 = FACE_BOUND('',#308,.T.);
#306 = EDGE_LOOP('',(#310));
#307 = EDGE_LOOP('',(#311,#312,#313,#314));
#308 = EDGE_LOOP('',(#315,#316,#317,#318));
#310 = ORIENTED_EDGE('',*,*,#320,.T.);
#311 = ORIENTED_EDGE('',*,*,#321,.T.);
#312 = ORIENTED_EDGE('',*,*,#322,.T.);
#313 = ORIENTED_EDGE('',*,*,#323,.T.);
#314 = ORIENTED_EDGE('',*,*,#324,.T.);
#315 = ORIENTED_EDGE('',*,*,#325,.T.);
#316 = ORIENTED_EDGE('',*,*,#326,.T.);
#317 = ORIENTED_EDGE('',*,*,#327,.F.);
#318 = ORIENTED_EDGE('',*,*,#328,.F.);
#320 = EDGE_CURVE('',#350,#350,#360,.T.);
#321 = EDGE_CURVE('',#351,#352,#361,.T.);
#322 = EDGE_CURVE('',#352,#353,#362,.T.);
#323 = EDGE_CURVE('',#353,#354,#363,.T.);
#324 = EDGE_CURVE('',#354,#351,#364,.T.);
#325 = EDGE_CURVE('',#355,#356,#365,.T.);
#326 = EDGE_CURVE('',#356,#357,#366,.T.);
#327 = EDGE_CURVE('',#358,#357,#367,.T.);
#328 = EDGE_CURVE('',#355,#358,#368,.T.);
#340 = CYLINDRICAL_SURFACE('',#341,10.);
#341 = AXIS2_PLACEMENT_3D('',#342,#13,#14);
#342 = CARTESIAN_POINT('',(50.,0.,-5.));
#350 = VERTEX_POINT('',#370);
#351 = VERTEX_POINT('',#371);
#352 = VERTEX_POINT('',#372);
#353 = VERTEX_POINT('',#373);
#354 = VERTEX_POINT('',#374);
#355 = VERTEX_POINT('',#375);
#356 = VERTEX_POINT('',#376);
#357 = VERTEX_POINT('',#377);
#358 = VERTEX_POINT('',#378);
#370 = CARTESIAN_POINT('',(60.,0.,0.));
#371 = CARTESIAN_POINT('',(60.,0.,10.));
#372 = CARTESIAN_POINT('',(40.,0.,10.));
#373 = CARTESIAN_POINT('',(40.,0.,6.));
#374 = CARTESIAN_POINT('',(60.,0.,6.));
#375 = CARTESIAN_POINT('',(55.,8.660254037844387,2.));
#376 = CARTESIAN_POINT('',(45.,8.660254037844387,2.));
#377 = CARTESIAN_POINT('',(45.,8.660254037844387,5.));
#378 = CARTESIAN_POINT('',(55.,8.660254037844387,5.));
#360 = CIRCLE('',#380,10.);
#380 = AXIS2_PLACEMENT_3D('',#381,#13,#14);
#381 = CARTESIAN_POINT('',(50.,0.,0.));
#361 = CIRCLE('',#382,10.);
#382 = AXIS2_PLACEMENT_3D('',#383,#13,#14);
#383 = CARTESIAN_POINT('',(50.,0.,10.));
#362 = LINE('',#372,#23);
#363 = CIRCLE('',#384,10.);
#384 = AXIS2_PLACEMENT_3D('',#385,#13,#14);
#385 = CARTESIAN_POINT('',(50.,0.,6.));
#364 = LINE('',#374,#22);
#365 = CIRCLE('',#386,10.);
#386 = AXIS2_PLACEMENT_3D('',#387,#13,#14);
#387 = CARTESIAN_POINT('',(50.,0.,2.));
#366 = LINE('',#376,#22);
#367 = CIRCLE('',#388,10.);
#388 = AXIS2_PLACEMENT_3D('',#389,#13,#14);
#389 = CARTESIAN_POINT('',(50.,0.,5.));
#368 = LINE('',#375,#22);
#302 = ADVANCED_FACE('',(#390),#393,.F.);
#390 = FACE_BOUND('',#391,.T.);
#391 = EDGE_LOOP('',(#392));
#392 = ORIENTED_EDGE('',*,*,#320,.T.);
#393 = PLANE('',#380);

/* --- Shell #100 (must sort first -> BodyId(0)): planar-capped cylinder R=6, H=15 at origin --- */
#100 = CLOSED_SHELL('',(#101,#102,#103));
#101 = ADVANCED_FACE('',(#110,#111),#130,.T.);
#110 = FACE_BOUND('',#112,.T.);
#111 = FACE_BOUND('',#113,.T.);
#112 = EDGE_LOOP('',(#114));
#113 = EDGE_LOOP('',(#115));
#114 = ORIENTED_EDGE('',*,*,#120,.T.);
#115 = ORIENTED_EDGE('',*,*,#121,.F.);
#120 = EDGE_CURVE('',#140,#140,#150,.T.);
#121 = EDGE_CURVE('',#141,#141,#151,.T.);
#130 = CYLINDRICAL_SURFACE('',#11,6.);
#140 = VERTEX_POINT('',#142);
#141 = VERTEX_POINT('',#143);
#142 = CARTESIAN_POINT('',(6.,0.,0.));
#143 = CARTESIAN_POINT('',(6.,0.,15.));
#150 = CIRCLE('',#11,6.);
#151 = CIRCLE('',#152,6.);
#152 = AXIS2_PLACEMENT_3D('',#153,#13,#14);
#153 = CARTESIAN_POINT('',(0.,0.,15.));
#102 = ADVANCED_FACE('',(#160),#163,.F.);
#160 = FACE_BOUND('',#161,.T.);
#161 = EDGE_LOOP('',(#162));
#162 = ORIENTED_EDGE('',*,*,#120,.T.);
#163 = PLANE('',#11);
#103 = ADVANCED_FACE('',(#170),#173,.T.);
#170 = FACE_BOUND('',#171,.T.);
#171 = EDGE_LOOP('',(#172));
#172 = ORIENTED_EDGE('',*,*,#121,.T.);
#173 = PLANE('',#152);

/* --- Shell #200 (must sort second -> BodyId(1)): 10x10x10 cube at [20..30, 0..10, 0..10] --- */
#200 = CLOSED_SHELL('',(#201,#202,#203,#204,#205,#206));
#210 = VERTEX_POINT('',#220);
#211 = VERTEX_POINT('',#221);
#212 = VERTEX_POINT('',#222);
#213 = VERTEX_POINT('',#223);
#214 = VERTEX_POINT('',#224);
#215 = VERTEX_POINT('',#225);
#216 = VERTEX_POINT('',#226);
#217 = VERTEX_POINT('',#227);
#220 = CARTESIAN_POINT('',(20.,0.,0.));
#221 = CARTESIAN_POINT('',(30.,0.,0.));
#222 = CARTESIAN_POINT('',(30.,10.,0.));
#223 = CARTESIAN_POINT('',(20.,10.,0.));
#224 = CARTESIAN_POINT('',(20.,0.,10.));
#225 = CARTESIAN_POINT('',(30.,0.,10.));
#226 = CARTESIAN_POINT('',(30.,10.,10.));
#227 = CARTESIAN_POINT('',(20.,10.,10.));
#230 = EDGE_CURVE('',#210,#211,#240,.T.);
#231 = EDGE_CURVE('',#211,#212,#241,.T.);
#232 = EDGE_CURVE('',#212,#213,#242,.T.);
#233 = EDGE_CURVE('',#213,#210,#243,.T.);
#234 = EDGE_CURVE('',#214,#215,#244,.T.);
#235 = EDGE_CURVE('',#215,#216,#245,.T.);
#236 = EDGE_CURVE('',#216,#217,#246,.T.);
#237 = EDGE_CURVE('',#217,#214,#247,.T.);
#238 = EDGE_CURVE('',#210,#214,#248,.T.);
#239 = EDGE_CURVE('',#211,#215,#249,.T.);
#250 = EDGE_CURVE('',#212,#216,#252,.T.);
#251 = EDGE_CURVE('',#213,#217,#253,.T.);
#240 = LINE('',#220,#24);
#241 = LINE('',#221,#26);
#242 = LINE('',#222,#25);
#243 = LINE('',#223,#27);
#244 = LINE('',#224,#24);
#245 = LINE('',#225,#26);
#246 = LINE('',#226,#25);
#247 = LINE('',#227,#27);
#248 = LINE('',#220,#22);
#249 = LINE('',#221,#22);
#252 = LINE('',#222,#22);
#253 = LINE('',#223,#22);
#201 = ADVANCED_FACE('',(#260),#280,.F.);
#260 = FACE_BOUND('',#261,.T.);
#261 = EDGE_LOOP('',(#400,#401,#402,#403));
#400 = ORIENTED_EDGE('',*,*,#230,.T.);
#401 = ORIENTED_EDGE('',*,*,#231,.T.);
#402 = ORIENTED_EDGE('',*,*,#232,.T.);
#403 = ORIENTED_EDGE('',*,*,#233,.T.);
#280 = PLANE('',#290);
#290 = AXIS2_PLACEMENT_3D('',#220,#13,#14);
#202 = ADVANCED_FACE('',(#262),#281,.T.);
#262 = FACE_BOUND('',#263,.T.);
#263 = EDGE_LOOP('',(#404,#405,#406,#407));
#404 = ORIENTED_EDGE('',*,*,#234,.T.);
#405 = ORIENTED_EDGE('',*,*,#235,.T.);
#406 = ORIENTED_EDGE('',*,*,#236,.T.);
#407 = ORIENTED_EDGE('',*,*,#237,.T.);
#281 = PLANE('',#291);
#291 = AXIS2_PLACEMENT_3D('',#224,#13,#14);
#203 = ADVANCED_FACE('',(#264),#282,.T.);
#264 = FACE_BOUND('',#265,.T.);
#265 = EDGE_LOOP('',(#408,#409,#410,#411));
#408 = ORIENTED_EDGE('',*,*,#230,.T.);
#409 = ORIENTED_EDGE('',*,*,#239,.T.);
#410 = ORIENTED_EDGE('',*,*,#234,.F.);
#411 = ORIENTED_EDGE('',*,*,#238,.F.);
#282 = PLANE('',#292);
#292 = AXIS2_PLACEMENT_3D('',#220,#21,#14);
#204 = ADVANCED_FACE('',(#266),#283,.T.);
#266 = FACE_BOUND('',#267,.T.);
#267 = EDGE_LOOP('',(#412,#413,#414,#415));
#412 = ORIENTED_EDGE('',*,*,#231,.T.);
#413 = ORIENTED_EDGE('',*,*,#250,.T.);
#414 = ORIENTED_EDGE('',*,*,#235,.F.);
#415 = ORIENTED_EDGE('',*,*,#239,.F.);
#283 = PLANE('',#293);
#293 = AXIS2_PLACEMENT_3D('',#221,#14,#18);
#205 = ADVANCED_FACE('',(#268),#284,.T.);
#268 = FACE_BOUND('',#269,.T.);
#269 = EDGE_LOOP('',(#416,#417,#418,#419));
#416 = ORIENTED_EDGE('',*,*,#232,.T.);
#417 = ORIENTED_EDGE('',*,*,#251,.T.);
#418 = ORIENTED_EDGE('',*,*,#236,.F.);
#419 = ORIENTED_EDGE('',*,*,#250,.F.);
#284 = PLANE('',#294);
#294 = AXIS2_PLACEMENT_3D('',#222,#18,#20);
#206 = ADVANCED_FACE('',(#270),#285,.T.);
#270 = FACE_BOUND('',#271,.T.);
#271 = EDGE_LOOP('',(#420,#421,#422,#423));
#420 = ORIENTED_EDGE('',*,*,#233,.T.);
#421 = ORIENTED_EDGE('',*,*,#238,.T.);
#422 = ORIENTED_EDGE('',*,*,#237,.F.);
#423 = ORIENTED_EDGE('',*,*,#251,.F.);
#285 = PLANE('',#295);
#295 = AXIS2_PLACEMENT_3D('',#223,#20,#21);

#900 = ( GEOMETRIC_REPRESENTATION_CONTEXT(3) GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#904)) GLOBAL_UNIT_ASSIGNED_CONTEXT((#901,#902,#903)) REPRESENTATION_CONTEXT('Context #1','3D Context') );
#901 = ( LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.) );
#902 = ( NAMED_UNIT(*) PLANE_ANGLE_UNIT() SI_UNIT($,.RADIAN.) );
#903 = ( NAMED_UNIT(*) SI_UNIT($,.STERADIAN.) SOLID_ANGLE_UNIT() );
#904 = UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-07),#901,'distance_accuracy_value','accuracy');
ENDSEC;
END-ISO-10303-21;
"
    .to_string()
}

fn assert_docs_bit_identical(expected: &chip_cad::CadDocument, actual: &chip_cad::CadDocument) {
    assert_eq!(actual.detected_unit, expected.detected_unit);
    assert_eq!(actual.aabb_mm, expected.aabb_mm);
    assert_eq!(actual.bodies, expected.bodies);
    assert_eq!(actual.faces, expected.faces);
    assert_eq!(actual.loops, expected.loops);
    assert_eq!(actual.edges, expected.edges);
    assert_eq!(actual.render_mesh.vertices, expected.render_mesh.vertices);
    assert_eq!(actual.render_mesh.indices, expected.render_mesh.indices);
    assert_eq!(
        actual.render_mesh.pick_triangles,
        expected.render_mesh.pick_triangles
    );
    assert_eq!(
        actual.render_mesh.edge_polylines,
        expected.render_mesh.edge_polylines
    );
    assert_eq!(actual.load_diagnostics, expected.load_diagnostics);
}

#[test]
fn parallel_multi_shell_step_load_is_deterministic_and_matches_single_thread_exactly() {
    let multi_step = synthetic_multi_shell_step();
    let single_pool = rayon::ThreadPoolBuilder::new()
        .num_threads(1)
        .build()
        .unwrap();

    let single_doc = single_pool.install(|| {
        MonstertruckKernel
            .load_step_bytes(
                "multi_shell.step",
                multi_step.as_bytes(),
                DEFAULT_TESS_CHORD_TOL_MM,
            )
            .unwrap()
    });

    assert_eq!(single_doc.bodies.len(), 3);
    assert!(single_doc.bodies[0].name.contains("#100"));
    assert!(single_doc.bodies[1].name.contains("#200"));
    assert!(single_doc.bodies[2].name.contains("#300"));
    assert_eq!(single_doc.faces.len(), 3 + 6 + 2);

    // Verify global ID invariants across merged bodies.
    for (idx, face) in single_doc.faces.iter().enumerate() {
        assert_eq!(face.id.0 as usize, idx);
        if let Some(outer_id) = face.outer_loop {
            assert_eq!(single_doc.brep_loop(outer_id).unwrap().face_id, face.id);
        }
        for &inner_id in &face.inner_loops {
            assert_eq!(single_doc.brep_loop(inner_id).unwrap().face_id, face.id);
        }
    }
    for (idx, edge) in single_doc.edges.iter().enumerate() {
        assert_eq!(edge.id.0 as usize, idx);
        for &fid in &edge.adjacent_faces {
            assert_eq!(single_doc.face(fid).unwrap().body_id, edge.body_id);
        }
        for &lid in &edge.loops {
            let lp = single_doc.brep_loop(lid).unwrap();
            assert_eq!(single_doc.face(lp.face_id).unwrap().body_id, edge.body_id);
        }
    }
    for &idx in &single_doc.render_mesh.indices {
        assert!((idx as usize) < single_doc.render_mesh.vertices.len());
    }
    for v in &single_doc.render_mesh.vertices {
        assert!((v.face_id as usize) < single_doc.faces.len());
    }

    // Repeated multi-threaded runs on the default pool must be bit-for-bit identical to single-threaded.
    for _ in 0..4 {
        let parallel_doc = MonstertruckKernel
            .load_step_bytes(
                "multi_shell.step",
                multi_step.as_bytes(),
                DEFAULT_TESS_CHORD_TOL_MM,
            )
            .unwrap();
        assert_docs_bit_identical(&single_doc, &parallel_doc);
    }

    // Also verify single-thread vs multi-thread exact parity on complex single-shell fixtures.
    for (name, step) in [
        (
            "multi_bracket.step",
            sample_multi_feature_bracket_step(false).unwrap(),
        ),
        ("helical_sweep.step", sample_periodic_helical_sweep_step()),
    ] {
        let st_doc = single_pool.install(|| {
            MonstertruckKernel
                .load_step_bytes(name, step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
                .unwrap()
        });
        let mt_doc = MonstertruckKernel
            .load_step_bytes(name, step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
            .unwrap();
        assert_docs_bit_identical(&st_doc, &mt_doc);
    }
}

/// Builds a synthetic STEP assembly containing `shell_count` independent 10x10x10 mm box shells
/// emitted in descending entity-ID order to test deterministic sorting and multi-batch chunked
/// parallel extraction (`shell_count > SHELL_BATCH_SIZE`).
fn synthetic_batched_box_shells_step(shell_count: usize) -> String {
    use std::fmt::Write;

    let mut out = String::from(
        "ISO-10303-21;
HEADER;
FILE_DESCRIPTION(('Batched Multi-Shell Parity Fixture'),'2;1');
FILE_NAME('batched_shells.step','2026-01-01T00:00:00',('ChipCutter'),('ChipCutter'),'','','');
FILE_SCHEMA(('AUTOMOTIVE_DESIGN'));
ENDSEC;
DATA;
#1 = APPLICATION_PROTOCOL_DEFINITION('international standard','automotive_design',2000,#2);
#2 = APPLICATION_CONTEXT('core data for automotive mechanical design processes');
#3 = SHAPE_DEFINITION_REPRESENTATION(#4,#10);
#4 = PRODUCT_DEFINITION_SHAPE('','',#5);
#5 = PRODUCT_DEFINITION('design','',#6,#9);
#6 = PRODUCT_DEFINITION_FORMATION('','',#7);
#7 = PRODUCT('BatchedShells','BatchedShells','',(#8));
#8 = PRODUCT_CONTEXT('',#2,'mechanical');
#9 = PRODUCT_DEFINITION_CONTEXT('part definition',#2,'design');
#11 = AXIS2_PLACEMENT_3D('',#12,#13,#14);
#12 = CARTESIAN_POINT('',(0.,0.,0.));
#13 = DIRECTION('',(0.,0.,1.));
#14 = DIRECTION('',(1.,0.,0.));
#18 = DIRECTION('',(0.,1.,0.));
#19 = DIRECTION('',(0.,0.,-1.));
#20 = DIRECTION('',(-1.,0.,0.));
#21 = DIRECTION('',(0.,-1.,0.));
#22 = VECTOR('',#13,1.);
#24 = VECTOR('',#14,1.);
#25 = VECTOR('',#20,1.);
#26 = VECTOR('',#18,1.);
#27 = VECTOR('',#21,1.);
#900 = ( GEOMETRIC_REPRESENTATION_CONTEXT(3) GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#904)) GLOBAL_UNIT_ASSIGNED_CONTEXT((#901,#902,#903)) REPRESENTATION_CONTEXT('Context #1','3D Context') );
#901 = ( LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.) );
#902 = ( NAMED_UNIT(*) PLANE_ANGLE_UNIT() SI_UNIT($,.RADIAN.) );
#903 = ( NAMED_UNIT(*) SI_UNIT($,.STERADIAN.) SOLID_ANGLE_UNIT() );
#904 = UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-07),#901,'distance_accuracy_value','accuracy');
",
    );

    let mut shape_items = String::from("#11");
    for i in 0..shell_count {
        // Reverse entity ID blocks so sorting by STEP shell entity ID is also exercised.
        let b = 1000 + (shell_count - i) * 100;
        let _ = write!(shape_items, ",#{}", b + 99);
    }
    let _ = writeln!(
        out,
        "#10 = ADVANCED_BREP_SHAPE_REPRESENTATION('',({shape_items}),#900);"
    );

    for i in 0..shell_count {
        let b = 1000 + (shell_count - i) * 100;
        let x0 = (i as f64) * 15.0;
        let x1 = x0 + 10.0;
        let _ = writeln!(
            out,
            "#{ms} = MANIFOLD_SOLID_BREP('Box{i}',#{sh});
#{sh} = CLOSED_SHELL('',(#{f1},#{f2},#{f3},#{f4},#{f5},#{f6}));
#{v0} = VERTEX_POINT('',#{p0});
#{v1} = VERTEX_POINT('',#{p1});
#{v2} = VERTEX_POINT('',#{p2});
#{v3} = VERTEX_POINT('',#{p3});
#{v4} = VERTEX_POINT('',#{p4});
#{v5} = VERTEX_POINT('',#{p5});
#{v6} = VERTEX_POINT('',#{p6});
#{v7} = VERTEX_POINT('',#{p7});
#{p0} = CARTESIAN_POINT('',({x0:.1},0.,0.));
#{p1} = CARTESIAN_POINT('',({x1:.1},0.,0.));
#{p2} = CARTESIAN_POINT('',({x1:.1},10.,0.));
#{p3} = CARTESIAN_POINT('',({x0:.1},10.,0.));
#{p4} = CARTESIAN_POINT('',({x0:.1},0.,10.));
#{p5} = CARTESIAN_POINT('',({x1:.1},0.,10.));
#{p6} = CARTESIAN_POINT('',({x1:.1},10.,10.));
#{p7} = CARTESIAN_POINT('',({x0:.1},10.,10.));
#{e0} = EDGE_CURVE('',#{v0},#{v1},#{l0},.T.);
#{e1} = EDGE_CURVE('',#{v1},#{v2},#{l1},.T.);
#{e2} = EDGE_CURVE('',#{v2},#{v3},#{l2},.T.);
#{e3} = EDGE_CURVE('',#{v3},#{v0},#{l3},.T.);
#{e4} = EDGE_CURVE('',#{v4},#{v5},#{l4},.T.);
#{e5} = EDGE_CURVE('',#{v5},#{v6},#{l5},.T.);
#{e6} = EDGE_CURVE('',#{v6},#{v7},#{l6},.T.);
#{e7} = EDGE_CURVE('',#{v7},#{v4},#{l7},.T.);
#{e8} = EDGE_CURVE('',#{v0},#{v4},#{l8},.T.);
#{e9} = EDGE_CURVE('',#{v1},#{v5},#{l9},.T.);
#{e10} = EDGE_CURVE('',#{v2},#{v6},#{l10},.T.);
#{e11} = EDGE_CURVE('',#{v3},#{v7},#{l11},.T.);
#{l0} = LINE('',#{p0},#24);
#{l1} = LINE('',#{p1},#26);
#{l2} = LINE('',#{p2},#25);
#{l3} = LINE('',#{p3},#27);
#{l4} = LINE('',#{p4},#24);
#{l5} = LINE('',#{p5},#26);
#{l6} = LINE('',#{p6},#25);
#{l7} = LINE('',#{p7},#27);
#{l8} = LINE('',#{p0},#22);
#{l9} = LINE('',#{p1},#22);
#{l10} = LINE('',#{p2},#22);
#{l11} = LINE('',#{p3},#22);
#{f1} = ADVANCED_FACE('',(#{fb1}),#{pl1},.F.);
#{fb1} = FACE_BOUND('',#{el1},.T.);
#{el1} = EDGE_LOOP('',(#{oe0},#{oe1},#{oe2},#{oe3}));
#{oe0} = ORIENTED_EDGE('',*,*,#{e0},.T.);
#{oe1} = ORIENTED_EDGE('',*,*,#{e1},.T.);
#{oe2} = ORIENTED_EDGE('',*,*,#{e2},.T.);
#{oe3} = ORIENTED_EDGE('',*,*,#{e3},.T.);
#{pl1} = PLANE('',#{ax1});
#{ax1} = AXIS2_PLACEMENT_3D('',#{p0},#13,#14);
#{f2} = ADVANCED_FACE('',(#{fb2}),#{pl2},.T.);
#{fb2} = FACE_BOUND('',#{el2},.T.);
#{el2} = EDGE_LOOP('',(#{oe4},#{oe5},#{oe6},#{oe7}));
#{oe4} = ORIENTED_EDGE('',*,*,#{e4},.T.);
#{oe5} = ORIENTED_EDGE('',*,*,#{e5},.T.);
#{oe6} = ORIENTED_EDGE('',*,*,#{e6},.T.);
#{oe7} = ORIENTED_EDGE('',*,*,#{e7},.T.);
#{pl2} = PLANE('',#{ax2});
#{ax2} = AXIS2_PLACEMENT_3D('',#{p4},#13,#14);
#{f3} = ADVANCED_FACE('',(#{fb3}),#{pl3},.T.);
#{fb3} = FACE_BOUND('',#{el3},.T.);
#{el3} = EDGE_LOOP('',(#{oe8},#{oe9},#{oe10},#{oe11}));
#{oe8} = ORIENTED_EDGE('',*,*,#{e0},.T.);
#{oe9} = ORIENTED_EDGE('',*,*,#{e9},.T.);
#{oe10} = ORIENTED_EDGE('',*,*,#{e4},.F.);
#{oe11} = ORIENTED_EDGE('',*,*,#{e8},.F.);
#{pl3} = PLANE('',#{ax3});
#{ax3} = AXIS2_PLACEMENT_3D('',#{p0},#21,#14);
#{f4} = ADVANCED_FACE('',(#{fb4}),#{pl4},.T.);
#{fb4} = FACE_BOUND('',#{el4},.T.);
#{el4} = EDGE_LOOP('',(#{oe12},#{oe13},#{oe14},#{oe15}));
#{oe12} = ORIENTED_EDGE('',*,*,#{e1},.T.);
#{oe13} = ORIENTED_EDGE('',*,*,#{e10},.T.);
#{oe14} = ORIENTED_EDGE('',*,*,#{e5},.F.);
#{oe15} = ORIENTED_EDGE('',*,*,#{e9},.F.);
#{pl4} = PLANE('',#{ax4});
#{ax4} = AXIS2_PLACEMENT_3D('',#{p1},#14,#18);
#{f5} = ADVANCED_FACE('',(#{fb5}),#{pl5},.T.);
#{fb5} = FACE_BOUND('',#{el5},.T.);
#{el5} = EDGE_LOOP('',(#{oe16},#{oe17},#{oe18},#{oe19}));
#{oe16} = ORIENTED_EDGE('',*,*,#{e2},.T.);
#{oe17} = ORIENTED_EDGE('',*,*,#{e11},.T.);
#{oe18} = ORIENTED_EDGE('',*,*,#{e6},.F.);
#{oe19} = ORIENTED_EDGE('',*,*,#{e10},.F.);
#{pl5} = PLANE('',#{ax5});
#{ax5} = AXIS2_PLACEMENT_3D('',#{p2},#18,#20);
#{f6} = ADVANCED_FACE('',(#{fb6}),#{pl6},.T.);
#{fb6} = FACE_BOUND('',#{el6},.T.);
#{el6} = EDGE_LOOP('',(#{oe20},#{oe21},#{oe22},#{oe23}));
#{oe20} = ORIENTED_EDGE('',*,*,#{e3},.T.);
#{oe21} = ORIENTED_EDGE('',*,*,#{e8},.T.);
#{oe22} = ORIENTED_EDGE('',*,*,#{e7},.F.);
#{oe23} = ORIENTED_EDGE('',*,*,#{e11},.F.);
#{pl6} = PLANE('',#{ax6});
#{ax6} = AXIS2_PLACEMENT_3D('',#{p3},#20,#21);",
            ms = b + 99,
            sh = b,
            f1 = b + 1,
            f2 = b + 2,
            f3 = b + 3,
            f4 = b + 4,
            f5 = b + 5,
            f6 = b + 6,
            v0 = b + 7,
            v1 = b + 8,
            v2 = b + 9,
            v3 = b + 10,
            v4 = b + 11,
            v5 = b + 12,
            v6 = b + 13,
            v7 = b + 14,
            p0 = b + 15,
            p1 = b + 16,
            p2 = b + 17,
            p3 = b + 18,
            p4 = b + 19,
            p5 = b + 20,
            p6 = b + 21,
            p7 = b + 22,
            e0 = b + 23,
            e1 = b + 24,
            e2 = b + 25,
            e3 = b + 26,
            e4 = b + 27,
            e5 = b + 28,
            e6 = b + 29,
            e7 = b + 30,
            e8 = b + 31,
            e9 = b + 32,
            e10 = b + 33,
            e11 = b + 34,
            l0 = b + 35,
            l1 = b + 36,
            l2 = b + 37,
            l3 = b + 38,
            l4 = b + 39,
            l5 = b + 40,
            l6 = b + 41,
            l7 = b + 42,
            l8 = b + 43,
            l9 = b + 44,
            l10 = b + 45,
            l11 = b + 46,
            fb1 = b + 47,
            el1 = b + 48,
            pl1 = b + 49,
            ax1 = b + 50,
            fb2 = b + 51,
            el2 = b + 52,
            pl2 = b + 53,
            ax2 = b + 54,
            fb3 = b + 55,
            el3 = b + 56,
            pl3 = b + 57,
            ax3 = b + 58,
            fb4 = b + 59,
            el4 = b + 60,
            pl4 = b + 61,
            ax4 = b + 62,
            fb5 = b + 63,
            el5 = b + 64,
            pl5 = b + 65,
            ax5 = b + 66,
            fb6 = b + 67,
            el6 = b + 68,
            pl6 = b + 69,
            ax6 = b + 70,
            oe0 = b + 71,
            oe1 = b + 72,
            oe2 = b + 73,
            oe3 = b + 74,
            oe4 = b + 75,
            oe5 = b + 76,
            oe6 = b + 77,
            oe7 = b + 78,
            oe8 = b + 79,
            oe9 = b + 80,
            oe10 = b + 81,
            oe11 = b + 82,
            oe12 = b + 83,
            oe13 = b + 84,
            oe14 = b + 85,
            oe15 = b + 86,
            oe16 = b + 87,
            oe17 = b + 88,
            oe18 = b + 89,
            oe19 = b + 90,
            oe20 = b + 91,
            oe21 = b + 92,
            oe22 = b + 93,
            oe23 = b + 94,
        );
    }

    out.push_str("ENDSEC;\nEND-ISO-10303-21;\n");
    out
}

#[test]
fn chunked_multi_batch_shell_extraction_is_bit_identical_between_single_and_multi_thread() {
    // 36 shells spans 3 bounded parallel batches (16 + 16 + 4).
    const SHELL_COUNT: usize = 36;
    let step = synthetic_batched_box_shells_step(SHELL_COUNT);
    let single_pool = rayon::ThreadPoolBuilder::new()
        .num_threads(1)
        .build()
        .unwrap();

    let st_doc = single_pool.install(|| {
        MonstertruckKernel
            .load_step_bytes(
                "batched_36_shells.step",
                step.as_bytes(),
                DEFAULT_TESS_CHORD_TOL_MM,
            )
            .unwrap()
    });

    assert_eq!(st_doc.bodies.len(), SHELL_COUNT);
    assert_eq!(st_doc.faces.len(), SHELL_COUNT * 6);
    assert_eq!(st_doc.edges.len(), SHELL_COUNT * 12);
    // Ascending sorted shell ID order (#1100, #1200, ..., #4600)
    assert!(st_doc.bodies[0].name.contains("#1100"));
    assert!(st_doc.bodies[SHELL_COUNT - 1].name.contains("#4600"));

    let diag = st_doc.load_diagnostics.as_ref().unwrap();
    assert_eq!(diag.total_step_faces, SHELL_COUNT * 6);
    assert_eq!(diag.requested_chord_tol_mm, DEFAULT_TESS_CHORD_TOL_MM);
    assert_eq!(diag.effective_chord_tol_mm, DEFAULT_TESS_CHORD_TOL_MM);
    assert_eq!(diag.refused_step_entities, 0);
    assert_eq!(diag.topology_loss_count, 0);
    assert_eq!(diag.dropped_tessellation_faces, 0);

    // Verify all global offset invariants across batch boundaries.
    for (idx, face) in st_doc.faces.iter().enumerate() {
        assert_eq!(face.id.0 as usize, idx);
    }
    for (idx, edge) in st_doc.edges.iter().enumerate() {
        assert_eq!(edge.id.0 as usize, idx);
    }
    for &v_idx in &st_doc.render_mesh.indices {
        assert!((v_idx as usize) < st_doc.render_mesh.vertices.len());
    }
    for v in &st_doc.render_mesh.vertices {
        assert!((v.face_id as usize) < st_doc.faces.len());
    }

    for _ in 0..3 {
        let mt_doc = MonstertruckKernel
            .load_step_bytes(
                "batched_36_shells.step",
                step.as_bytes(),
                DEFAULT_TESS_CHORD_TOL_MM,
            )
            .unwrap();
        assert_docs_bit_identical(&st_doc, &mt_doc);
    }
}
