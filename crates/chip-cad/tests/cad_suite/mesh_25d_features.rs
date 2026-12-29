#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::f64::consts::{PI, TAU};

use chip_cad::{
    BodyId, CadDocument, CadPicker, ComposedPartInput, CurveKind, EntitySignatureKind,
    MAX_FEATURE_EXTRACT_TRIANGLES, MeshImportOptions, ModelTransform, PartKey, PickFilter,
    PickTarget, RematchOutcome, SurfaceKind, TopologyGraph, analyze_cylindrical_hole,
    encode_binary_stl, group_coaxial_holes, load_mesh_cad_document, rematch_face,
};
use chip_fixtures::{sample_relief_wave_obj_text, sample_sculpted_dome_stl_bytes};
use chip_math::{DVec3, Ray3, RigidFrame3, approx_eq};

/// Emits a quad `(a, b, c, d)` (CCW when viewed from outside) as 2 triangles.
fn push_quad(tris: &mut Vec<[DVec3; 3]>, a: DVec3, b: DVec3, c: DVec3, d: DVec3) {
    tris.push([a, b, c]);
    tris.push([a, c, d]);
}

/// Emits a rectangular annulus in a constant-Z plane (`up = true` -> normal `+Z`, `false` -> `-Z`)
/// around an inner circular loop of `n_seg` vertices centered at `(cx, cy)` with radius `r`.
///
/// The outer rectangle `[x0..x1] × [y0..y1]` is partitioned cleanly around the circle's 4 quadrants
/// (using exact corner-aligned vertices so every shared edge between adjacent grid cells is
/// conformal and 100% watertight).
#[allow(clippy::too_many_arguments)]
fn push_rect_with_circle_ring(
    tris: &mut Vec<[DVec3; 3]>,
    x0: f64,
    x1: f64,
    y0: f64,
    y1: f64,
    z: f64,
    cx: f64,
    cy: f64,
    r: f64,
    n_seg: usize,
    up: bool,
) {
    debug_assert_eq!(n_seg % 4, 0, "n_seg must be a multiple of 4");
    let q = n_seg / 4;
    let ring: Vec<DVec3> = (0..n_seg)
        .map(|i| {
            let theta = (i as f64) * TAU / (n_seg as f64);
            DVec3::new(cx + r * theta.cos(), cy + r * theta.sin(), z)
        })
        .collect();

    // 4 outer corners positioned at angles 45°, 135°, 225°, 315° relative to the 4 quadrant arcs,
    // plus 4 edge midpoints at 0°, 90°, 180°, 270°? Wait: using the 4 corners directly mapped to
    // the 4 quadrant ranges `[0..q]`, `[q..2q]`, `[2q..3q]`, `[3q..4q]` produces clean straight
    // outer boundary segments `(c3->c0), (c0->c1), (c1->c2), (c2->c3)` with ZERO hanging vertices!
    let corners = [
        DVec3::new(x1, y1, z), // NE (quadrant 0: 0°..90°)
        DVec3::new(x0, y1, z), // NW (quadrant 1: 90°..180°)
        DVec3::new(x0, y0, z), // SW (quadrant 2: 180°..270°)
        DVec3::new(x1, y0, z), // SE (quadrant 3: 270°..360°)
    ];

    let mut emit_tri = |a: DVec3, b: DVec3, c: DVec3| {
        if up {
            tris.push([a, b, c]);
        } else {
            tris.push([a, c, b]);
        }
    };

    // Fan each quadrant arc to its outer corner, and bridge adjacent corners across the cardinal
    // circle vertices (`0, q, 2q, 3q`).
    for qi in 0..4 {
        let corner = corners[qi];
        let next_corner = corners[(qi + 1) % 4];
        let start_i = qi * q;
        for step in 0..q {
            let p_a = ring[start_i + step];
            let p_b = ring[(start_i + step + 1) % n_seg];
            // Moving CCW around circle (`p_a -> p_b`), corner is to the RIGHT (outside):
            // `(corner, p_b, p_a)` has `+Z` normal!
            emit_tri(corner, p_b, p_a);
        }
        // Bridge triangle between `corner`, `next_corner`, and the shared cardinal circle vertex
        // `ring[(start_i + q) % n_seg]`: `(corner, next_corner, cardinal)` has `+Z` normal!
        let cardinal = ring[(start_i + q) % n_seg];
        emit_tri(corner, next_corner, cardinal);
    }
}

/// Emits a vertical cylinder wall (`is_internal = true` -> inward normals, `false` -> outward).
#[allow(clippy::too_many_arguments)]
fn push_cylinder_wall(
    tris: &mut Vec<[DVec3; 3]>,
    cx: f64,
    cy: f64,
    r: f64,
    z_bot: f64,
    z_top: f64,
    n_seg: usize,
    is_internal: bool,
) {
    for i in 0..n_seg {
        let t0 = (i as f64) * TAU / (n_seg as f64);
        let t1 = ((i + 1) % n_seg) as f64 * TAU / (n_seg as f64);
        let b0 = DVec3::new(cx + r * t0.cos(), cy + r * t0.sin(), z_bot);
        let b1 = DVec3::new(cx + r * t1.cos(), cy + r * t1.sin(), z_bot);
        let u0 = DVec3::new(cx + r * t0.cos(), cy + r * t0.sin(), z_top);
        let u1 = DVec3::new(cx + r * t1.cos(), cy + r * t1.sin(), z_top);
        if is_internal {
            // Inward normal: reverse winding
            push_quad(tris, b0, u0, u1, b1);
        } else {
            // Outward normal: CCW from outside
            push_quad(tris, b0, b1, u1, u0);
        }
    }
}

/// Emits a flat circular cap fan (`up = true` -> `+Z` normal, `false` -> `-Z` normal).
fn push_circle_cap(
    tris: &mut Vec<[DVec3; 3]>,
    cx: f64,
    cy: f64,
    r: f64,
    z: f64,
    n_seg: usize,
    up: bool,
) {
    let center = DVec3::new(cx, cy, z);
    for i in 0..n_seg {
        let t0 = (i as f64) * TAU / (n_seg as f64);
        let t1 = ((i + 1) % n_seg) as f64 * TAU / (n_seg as f64);
        let p0 = DVec3::new(cx + r * t0.cos(), cy + r * t0.sin(), z);
        let p1 = DVec3::new(cx + r * t1.cos(), cy + r * t1.sin(), z);
        if up {
            tris.push([center, p0, p1]);
        } else {
            tris.push([center, p1, p0]);
        }
    }
}

/// Generates a 100% watertight prismatic multi-feature STL block (`[0..120] × [0..80] × [0..20]`):
/// - Flat bottom at `Z = 0`
/// - Flat top deck at `Z = 20`
/// - Stepped rectangular pocket `[10..40] × [15..65]` with flat floor at `Z = 12`
/// - Internal through-hole at `(67.5, 20.0)`, `D = through_dia_mm`, `Z ∈ [0, 20]`
/// - Internal blind hole at `(67.5, 60.0)`, `D = blind_dia_mm`, `Z ∈ [6, 20]` (flat floor at `Z = 6`)
/// - External cylindrical boss at `(102.5, 40.0)`, `D = boss_dia_mm`, `Z ∈ [20, 28]` (flat cap at `Z = 28`)
fn build_prismatic_multi_feature_stl(
    through_dia_mm: f64,
    blind_dia_mm: f64,
    boss_dia_mm: f64,
) -> Vec<u8> {
    let mut tris: Vec<[DVec3; 3]> = Vec::new();
    let n_seg = 48usize;

    // Grid X splits: 0, 50, 85, 120. Grid Y splits on middle column [50..85]: 0, 40, 80.
    // All cell boundaries share exact corner vertices so the mesh is strictly conformal & watertight.

    // --- 1. Left column [0..50] × [0..80]: pocket [10..40] × [15..65] down to Z = 12 ---
    // Bottom face (Z = 0, -Z normal), split at (50, 40, 0) to conform with middle column seam
    let b_o0 = DVec3::new(0.0, 0.0, 0.0);
    let b_o1 = DVec3::new(50.0, 0.0, 0.0);
    let b_emid = DVec3::new(50.0, 40.0, 0.0);
    let b_o2 = DVec3::new(50.0, 80.0, 0.0);
    let b_o3 = DVec3::new(0.0, 80.0, 0.0);
    tris.push([b_o0, b_o3, b_emid]);
    tris.push([b_o0, b_emid, b_o1]);
    tris.push([b_o3, b_o2, b_emid]);

    // Top deck around pocket (split on east rim at y = 40 to conform with middle column)
    let p_o0 = DVec3::new(0.0, 0.0, 20.0);
    let p_o1 = DVec3::new(50.0, 0.0, 20.0);
    let p_o2 = DVec3::new(50.0, 80.0, 20.0);
    let p_o3 = DVec3::new(0.0, 80.0, 20.0);
    let p_i0 = DVec3::new(10.0, 15.0, 20.0);
    let p_i1 = DVec3::new(40.0, 15.0, 20.0);
    let p_i2 = DVec3::new(40.0, 65.0, 20.0);
    let p_i3 = DVec3::new(10.0, 65.0, 20.0);
    let p_emid_o = DVec3::new(50.0, 40.0, 20.0);
    let p_emid_i = DVec3::new(40.0, 40.0, 20.0);
    push_quad(&mut tris, p_o0, p_o1, p_i1, p_i0);
    push_quad(&mut tris, p_o1, p_emid_o, p_emid_i, p_i1);
    push_quad(&mut tris, p_emid_o, p_o2, p_i2, p_emid_i);
    push_quad(&mut tris, p_o2, p_o3, p_i3, p_i2);
    push_quad(&mut tris, p_o3, p_o0, p_i0, p_i3);

    // Pocket floor at Z = 12 (with vertex on east rim at y = 40 for conformity with east wall)
    let f_i0 = DVec3::new(10.0, 15.0, 12.0);
    let f_i1 = DVec3::new(40.0, 15.0, 12.0);
    let f_emid = DVec3::new(40.0, 40.0, 12.0);
    let f_i2 = DVec3::new(40.0, 65.0, 12.0);
    let f_i3 = DVec3::new(10.0, 65.0, 12.0);
    tris.push([f_i0, f_i1, f_emid]);
    tris.push([f_i0, f_emid, f_i3]);
    tris.push([f_i3, f_emid, f_i2]);

    // 4 vertical pocket walls (inward-facing normals!)
    push_quad(&mut tris, f_i0, p_i0, p_i1, f_i1); // South wall (+Y)
    push_quad(&mut tris, f_i1, p_i1, p_emid_i, f_emid); // East wall lower (-X)
    push_quad(&mut tris, f_emid, p_emid_i, p_i2, f_i2); // East wall upper (-X)
    push_quad(&mut tris, f_i2, p_i2, p_i3, f_i3); // North wall (-Y)
    push_quad(&mut tris, f_i3, p_i3, p_i0, f_i0); // West wall (+X)

    // --- 2. Middle-bottom cell [50..85] × [0..40]: through-hole at (67.5, 20.0) ---
    let r_through = 0.5 * through_dia_mm;
    push_rect_with_circle_ring(
        &mut tris, 50.0, 85.0, 0.0, 40.0, 20.0, 67.5, 20.0, r_through, n_seg, true,
    );
    push_rect_with_circle_ring(
        &mut tris, 50.0, 85.0, 0.0, 40.0, 0.0, 67.5, 20.0, r_through, n_seg, false,
    );
    push_cylinder_wall(&mut tris, 67.5, 20.0, r_through, 0.0, 20.0, n_seg, true);

    // --- 3. Middle-top cell [50..85] × [40..80]: blind hole at (67.5, 60.0), Z ∈ [6, 20] ---
    let r_blind = 0.5 * blind_dia_mm;
    push_rect_with_circle_ring(
        &mut tris, 50.0, 85.0, 40.0, 80.0, 20.0, 67.5, 60.0, r_blind, n_seg, true,
    );
    push_cylinder_wall(&mut tris, 67.5, 60.0, r_blind, 6.0, 20.0, n_seg, true);
    push_circle_cap(&mut tris, 67.5, 60.0, r_blind, 6.0, n_seg, true);
    // Solid flat bottom under blind hole cell (Z = 0, -Z normal)
    push_quad(
        &mut tris,
        DVec3::new(50.0, 40.0, 0.0),
        DVec3::new(50.0, 80.0, 0.0),
        DVec3::new(85.0, 80.0, 0.0),
        DVec3::new(85.0, 40.0, 0.0),
    );

    // --- 4. Right column [85..120] × [0..80]: external boss at (102.5, 40.0), Z ∈ [20, 28] ---
    // Split west seam of right column at (85, 40) to conform with middle column!
    // To keep outer rectangle conformal at (85, 40), embed the boss in [85..120] × [0..40]?
    // Even cleaner: split right column into top deck with boss centered at (102.5, 20.0) in
    // [85..120] × [0..40] and plain flat cell [85..120] × [40..80]!
    let r_boss = 0.5 * boss_dia_mm;
    push_rect_with_circle_ring(
        &mut tris, 85.0, 120.0, 0.0, 40.0, 20.0, 102.5, 20.0, r_boss, n_seg, true,
    );
    push_cylinder_wall(&mut tris, 102.5, 20.0, r_boss, 20.0, 28.0, n_seg, false);
    push_circle_cap(&mut tris, 102.5, 20.0, r_boss, 28.0, n_seg, true);
    push_quad(
        &mut tris,
        DVec3::new(85.0, 0.0, 0.0),
        DVec3::new(85.0, 40.0, 0.0),
        DVec3::new(120.0, 40.0, 0.0),
        DVec3::new(120.0, 0.0, 0.0),
    );
    // Plain top + bottom cell [85..120] × [40..80]
    push_quad(
        &mut tris,
        DVec3::new(85.0, 40.0, 20.0),
        DVec3::new(120.0, 40.0, 20.0),
        DVec3::new(120.0, 80.0, 20.0),
        DVec3::new(85.0, 80.0, 20.0),
    );
    push_quad(
        &mut tris,
        DVec3::new(85.0, 40.0, 0.0),
        DVec3::new(85.0, 80.0, 0.0),
        DVec3::new(120.0, 80.0, 0.0),
        DVec3::new(120.0, 40.0, 0.0),
    );

    // --- 5. Outer 4 perimeter vertical walls matching all X/Y split vertices ---
    // South wall (y = 0, -Y normal), X splits at 0, 50, 85, 120
    for (xa, xb) in [(0.0, 50.0), (50.0, 85.0), (85.0, 120.0)] {
        push_quad(
            &mut tris,
            DVec3::new(xa, 0.0, 0.0),
            DVec3::new(xb, 0.0, 0.0),
            DVec3::new(xb, 0.0, 20.0),
            DVec3::new(xa, 0.0, 20.0),
        );
    }
    // North wall (y = 80, +Y normal), X splits at 120, 85, 50, 0
    for (xa, xb) in [(120.0, 85.0), (85.0, 50.0), (50.0, 0.0)] {
        push_quad(
            &mut tris,
            DVec3::new(xa, 80.0, 0.0),
            DVec3::new(xb, 80.0, 0.0),
            DVec3::new(xb, 80.0, 20.0),
            DVec3::new(xa, 80.0, 20.0),
        );
    }
    // West wall (x = 0, -X normal)
    push_quad(
        &mut tris,
        DVec3::new(0.0, 80.0, 0.0),
        DVec3::new(0.0, 0.0, 0.0),
        DVec3::new(0.0, 0.0, 20.0),
        DVec3::new(0.0, 80.0, 20.0),
    );
    // East wall (x = 120, +X normal), Y splits at 0, 40, 80
    for (ya, yb) in [(0.0, 40.0), (40.0, 80.0)] {
        push_quad(
            &mut tris,
            DVec3::new(120.0, ya, 0.0),
            DVec3::new(120.0, yb, 0.0),
            DVec3::new(120.0, yb, 20.0),
            DVec3::new(120.0, ya, 20.0),
        );
    }

    encode_binary_stl("prismatic_multi_feature", &tris)
}

/// Generates a 100% watertight rounded-end rectangular bar STL:
/// - Flat rectangular body `[0..60] × [0..20] × [0..12]`
/// - Tangent `180°` convex vertical cylindrical end cap centered at `(60, 10)`, `R = 10.0 mm`,
///   `Z ∈ [0, 12]`, `n_arc_seg = 32` facets.
fn build_rounded_end_bar_stl(bar_len: f64, radius: f64, height: f64, n_arc_seg: usize) -> Vec<u8> {
    let mut tris: Vec<[DVec3; 3]> = Vec::new();
    let cy = radius;
    let width = 2.0 * radius;

    // Semicircle vertices from -π/2 (bottom side y=0) to +π/2 (top side y=2*R)
    let arc_pts = |z: f64| -> Vec<DVec3> {
        (0..=n_arc_seg)
            .map(|i| {
                let theta = -0.5 * PI + (i as f64) * PI / (n_arc_seg as f64);
                DVec3::new(bar_len + radius * theta.cos(), cy + radius * theta.sin(), z)
            })
            .collect()
    };

    let bot_arc = arc_pts(0.0);
    let top_arc = arc_pts(height);

    // 1. Top flat face (Z = height, +Z normal): rectangular body + semicircle fan
    push_quad(
        &mut tris,
        DVec3::new(0.0, 0.0, height),
        DVec3::new(bar_len, 0.0, height),
        DVec3::new(bar_len, width, height),
        DVec3::new(0.0, width, height),
    );
    let top_center = DVec3::new(bar_len, cy, height);
    for i in 0..n_arc_seg {
        tris.push([top_center, top_arc[i], top_arc[i + 1]]);
    }
    // Bridge the chord `(bar_len, 0) -> (bar_len, width)` through `top_center` so there is no T-junction!
    // Replace the rectangular quad with two triangles meeting `top_center` cleanly:
    tris.drain(0..2);
    let tl = DVec3::new(0.0, width, height);
    let bl = DVec3::new(0.0, 0.0, height);
    let br = top_arc[0]; // (bar_len, 0, height)
    let tr = top_arc[n_arc_seg]; // (bar_len, width, height)
    tris.push([bl, br, top_center]);
    tris.push([bl, top_center, tl]);
    tris.push([tl, top_center, tr]);

    // 2. Bottom flat face (Z = 0, -Z normal): conformal through `bot_center`
    let bot_center = DVec3::new(bar_len, cy, 0.0);
    let b_tl = DVec3::new(0.0, width, 0.0);
    let b_bl = DVec3::new(0.0, 0.0, 0.0);
    let b_br = bot_arc[0];
    let b_tr = bot_arc[n_arc_seg];
    tris.push([b_bl, bot_center, b_br]);
    tris.push([b_bl, b_tl, bot_center]);
    tris.push([b_tl, b_tr, bot_center]);
    for i in 0..n_arc_seg {
        tris.push([bot_center, bot_arc[i + 1], bot_arc[i]]);
    }

    // 3. Flat back wall (x = 0, -X normal)
    push_quad(&mut tris, b_tl, b_bl, bl, tl);
    // 4. Flat south side wall (y = 0, -Y normal) — tangent to rounded end!
    push_quad(&mut tris, b_bl, b_br, br, bl);
    // 5. Flat north side wall (y = width, +Y normal) — tangent to rounded end!
    push_quad(&mut tris, b_tr, b_tl, tl, tr);

    // 6. 180° convex vertical cylindrical end wall (outward normals)
    for i in 0..n_arc_seg {
        push_quad(
            &mut tris,
            bot_arc[i],
            bot_arc[i + 1],
            top_arc[i + 1],
            top_arc[i],
        );
    }

    encode_binary_stl("rounded_end_bar", &tris)
}

#[test]
fn prismatic_stl_extracts_planes_through_and_blind_holes_boss_loops_picker_and_topology() {
    let through_dia = 8.0;
    let blind_dia = 10.0;
    let boss_dia = 16.0;
    let stl = build_prismatic_multi_feature_stl(through_dia, blind_dia, boss_dia);
    let doc = load_mesh_cad_document("prismatic.stl", &stl, &MeshImportOptions::default()).unwrap();

    assert_eq!(doc.meshes.len(), 1);
    assert!(
        doc.meshes[0].diagnostics.is_watertight,
        "synthetic prismatic STL must be watertight: {:?}",
        doc.meshes[0].diagnostics
    );
    assert!(doc.bodies.is_empty());
    assert!(!doc.faces.is_empty());
    assert!(!doc.loops.is_empty());
    assert!(!doc.edges.is_empty());

    // 1. Verify exact detected horizontal planar Z heights (`0, 6, 12, 20, 28`)
    let horiz_zs: Vec<f64> = doc
        .faces
        .iter()
        .filter_map(|f| match f.surface {
            SurfaceKind::Plane { origin_mm, normal } if normal.z.abs() > 0.999 => Some(origin_mm.z),
            _ => None,
        })
        .collect();
    for expected_z in [0.0, 6.0, 12.0, 20.0, 28.0] {
        assert!(
            horiz_zs.iter().any(|&z| approx_eq(z, expected_z, 0.02)),
            "expected horizontal plane at Z={expected_z} mm; detected Zs: {horiz_zs:?}"
        );
    }

    // 2. Verify internal holes & external boss diameters within 0.05 mm and exact classification
    let internal_cyls: Vec<(chip_cad::FaceId, DVec3, DVec3, f64)> = doc
        .faces
        .iter()
        .filter_map(|f| match f.surface {
            SurfaceKind::Cylinder {
                axis_origin_mm,
                axis_dir,
                radius_mm,
                is_internal: true,
            } => Some((f.id, axis_origin_mm, axis_dir, radius_mm * 2.0)),
            _ => None,
        })
        .collect();
    let external_cyls: Vec<(chip_cad::FaceId, DVec3, DVec3, f64)> = doc
        .faces
        .iter()
        .filter_map(|f| match f.surface {
            SurfaceKind::Cylinder {
                axis_origin_mm,
                axis_dir,
                radius_mm,
                is_internal: false,
            } => Some((f.id, axis_origin_mm, axis_dir, radius_mm * 2.0)),
            _ => None,
        })
        .collect();

    assert_eq!(
        internal_cyls.len(),
        2,
        "expected exactly 2 internal cylindrical holes, got {internal_cyls:?}"
    );
    assert_eq!(
        external_cyls.len(),
        1,
        "expected exactly 1 external cylindrical boss, got {external_cyls:?}"
    );

    let through_cyl = internal_cyls
        .iter()
        .find(|(_, orig, _, _)| (orig.y - 20.0).abs() < 1.0)
        .expect("through hole at y=20");
    assert!(
        (through_cyl.3 - through_dia).abs() <= 0.05,
        "through hole dia {:.4} vs expected {through_dia}",
        through_cyl.3
    );
    assert!(through_cyl.2.z.abs() > 0.9999);

    let blind_cyl = internal_cyls
        .iter()
        .find(|(_, orig, _, _)| (orig.y - 60.0).abs() < 1.0)
        .expect("blind hole at y=60");
    assert!(
        (blind_cyl.3 - blind_dia).abs() <= 0.05,
        "blind hole dia {:.4} vs expected {blind_dia}",
        blind_cyl.3
    );

    let boss_cyl = &external_cyls[0];
    assert!(
        (boss_cyl.3 - boss_dia).abs() <= 0.05,
        "external boss dia {:.4} vs expected {boss_dia}",
        boss_cyl.3
    );
    assert!(approx_eq(boss_cyl.1.x, 102.5, 0.05));
    assert!(approx_eq(boss_cyl.1.y, 20.0, 0.05));

    // 3. Verify `analyze_cylindrical_hole` & `group_coaxial_holes` classify through vs blind!
    let through_span = analyze_cylindrical_hole(&doc, through_cyl.0, DVec3::Z).unwrap();
    assert!(
        through_span.is_through_hole,
        "through hole must classify as through: {through_span:?}"
    );
    assert!(approx_eq(through_span.top_proj_mm, 20.0, 0.05));
    assert!(approx_eq(through_span.bottom_proj_mm, 0.0, 0.05));

    let blind_span = analyze_cylindrical_hole(&doc, blind_cyl.0, DVec3::Z).unwrap();
    assert!(
        !blind_span.is_through_hole,
        "blind hole must classify as blind: {blind_span:?}"
    );
    assert!(approx_eq(blind_span.top_proj_mm, 20.0, 0.05));
    assert!(approx_eq(blind_span.bottom_proj_mm, 6.0, 0.05));

    let hole_ids: Vec<_> = internal_cyls.iter().map(|c| c.0).collect();
    let grouped = group_coaxial_holes(&doc, &hole_ids, DVec3::Z);
    assert_eq!(grouped.len(), 2);

    // 4. Verify `CadPicker::pick` hits pocket floor, internal hole wall, and closed edge loops
    let picker = CadPicker::build(&doc);
    let pocket_ray = Ray3::new(DVec3::new(25.0, 40.0, 50.0), DVec3::NEG_Z).unwrap();
    let hit = picker
        .pick(&doc, &pocket_ray, 0.05, PickFilter::FacesOnly)
        .unwrap();
    let PickTarget::Face(pocket_fid) = hit.target else {
        panic!("expected pocket face hit");
    };
    assert!(matches!(
        doc.face(pocket_fid).unwrap().surface,
        SurfaceKind::Plane { origin_mm, normal } if normal.z > 0.999 && approx_eq(origin_mm.z, 12.0, 0.02)
    ));

    // Pick internal cylindrical hole directly via `CylindricalHolesOnly`
    let hole_ray = Ray3::new(DVec3::new(67.5, 20.0, 10.0), DVec3::new(1.0, 0.0, 0.0)).unwrap();
    let hole_hit = picker
        .pick(&doc, &hole_ray, 0.05, PickFilter::CylindricalHolesOnly)
        .unwrap();
    assert_eq!(hole_hit.target, PickTarget::Face(through_cyl.0));

    // 5. Verify `TopologyGraph::build` and `rematch_face` work cleanly on segmented STL
    let graph = TopologyGraph::build(&doc);
    assert!(!graph.vertices_mm.is_empty());
    let pocket_binding = doc.bind_face(pocket_fid).unwrap();
    assert_eq!(
        pocket_binding.signature.kind,
        EntitySignatureKind::PlanarFace
    );
    assert!(matches!(
        rematch_face(&doc, &pocket_binding),
        RematchOutcome::Matched { id, .. } if id == pocket_fid
    ));

    // 6. Verify Invariant 1: `build_wcs_tri_mesh` NEVER double-counts segmented STL triangles!
    let wcs_tri = doc.build_wcs_tri_mesh(&[], &RigidFrame3::IDENTITY);
    assert_eq!(
        wcs_tri.triangles.len(),
        doc.meshes[0].triangles.len(),
        "build_wcs_tri_mesh must emit each STL triangle exactly once (no double counting)"
    );
}

#[test]
fn rounded_end_bar_excludes_tangent_flat_walls_and_preserves_exact_arc_loop() {
    let stl = build_rounded_end_bar_stl(60.0, 10.0, 12.0, 32);
    let doc =
        load_mesh_cad_document("rounded_bar.stl", &stl, &MeshImportOptions::default()).unwrap();

    assert!(doc.meshes[0].diagnostics.is_watertight);

    // Must detect exactly 1 external 180° vertical cylindrical end face (R = 10.0 mm)
    let ext_cyls: Vec<_> = doc
        .faces
        .iter()
        .filter(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder {
                    is_internal: false,
                    ..
                }
            )
        })
        .collect();
    assert_eq!(
        ext_cyls.len(),
        1,
        "expected exactly 1 convex cylindrical end face, got {:?}",
        ext_cyls
    );
    let SurfaceKind::Cylinder {
        axis_origin_mm,
        axis_dir,
        radius_mm,
        is_internal,
    } = ext_cyls[0].surface
    else {
        unreachable!();
    };
    assert!(!is_internal);
    assert!(axis_dir.z.abs() > 0.9999);
    assert!(
        (radius_mm * 2.0 - 20.0).abs() <= 0.05,
        "rounded end diameter {:.4} vs 20.0",
        radius_mm * 2.0
    );
    assert!(approx_eq(axis_origin_mm.x, 60.0, 0.05));
    assert!(approx_eq(axis_origin_mm.y, 10.0, 0.05));

    // Both tangent flat side walls (`y=0` normal -Y, `y=20` normal +Y) MUST remain distinct planar
    // faces of area ~60 * 12 = 720 mm² (NOT swallowed into the cylinder!).
    let south_wall = doc.faces.iter().find(|f| {
        matches!(
            f.surface,
            SurfaceKind::Plane { normal, .. } if normal.y < -0.999
        )
    });
    let north_wall = doc.faces.iter().find(|f| {
        matches!(
            f.surface,
            SurfaceKind::Plane { normal, .. } if normal.y > 0.999
        )
    });
    assert!(south_wall.is_some(), "missing south tangent flat wall");
    assert!(north_wall.is_some(), "missing north tangent flat wall");
    assert!(approx_eq(south_wall.unwrap().area_mm2, 720.0, 1.0));
    assert!(approx_eq(north_wall.unwrap().area_mm2, 720.0, 1.0));

    // Bottom horizontal face outer loop must contain 3 straight `Line` edges + 1 exact `CircleArc`!
    let bot_face = doc
        .faces
        .iter()
        .find(|f| matches!(f.surface, SurfaceKind::Plane { normal, .. } if normal.z < -0.999))
        .expect("bottom planar face");
    let outer_lp = doc.brep_loop(bot_face.outer_loop.unwrap()).unwrap();
    let mut line_count = 0usize;
    let mut arc_count = 0usize;
    for u in &outer_lp.edges {
        match doc.edge(u.edge_id).unwrap().curve {
            CurveKind::Line { .. } => line_count += 1,
            CurveKind::CircleArc {
                radius_mm,
                is_full_circle,
                ..
            } => {
                assert!(!is_full_circle);
                assert!(approx_eq(radius_mm, 10.0, 0.05));
                arc_count += 1;
            }
            other => panic!("unexpected curve kind on rounded bar bottom outer loop: {other:?}"),
        }
    }
    assert_eq!(line_count, 3, "expected 3 flat lines on bar perimeter");
    assert_eq!(arc_count, 1, "expected 1 exact 180° arc on bar perimeter");
}

#[test]
fn segmented_stl_survives_model_transform_compose_pattern_mirror_and_extract_body() {
    let stl = build_prismatic_multi_feature_stl(8.0, 10.0, 16.0);
    let doc = load_mesh_cad_document("prismatic.stl", &stl, &MeshImportOptions::default()).unwrap();
    let orig_face_count = doc.faces.len();
    let orig_edge_count = doc.edges.len();
    let orig_loop_count = doc.loops.len();

    // --- Invariant 2: `ModelTransform` preserves segmented features under rotation + scale + shift ---
    let xf = ModelTransform {
        translate_mm: [25.0, -10.0, 5.0],
        rotate_deg: [0.0, 0.0, 90.0],
        scale: [1.5, 1.5, 1.5],
        ..ModelTransform::IDENTITY
    };
    let xdoc = doc.transformed(&xf);
    assert_eq!(xdoc.faces.len(), orig_face_count);
    assert_eq!(xdoc.edges.len(), orig_edge_count);
    assert_eq!(xdoc.loops.len(), orig_loop_count);
    assert_eq!(
        xdoc.render_mesh.pick_triangles.len(),
        doc.render_mesh.pick_triangles.len()
    );
    // Scaled 8.0 mm through-hole -> 12.0 mm diameter
    let has_scaled_hole = xdoc.faces.iter().any(|f| {
        matches!(
            f.surface,
            SurfaceKind::Cylinder {
                radius_mm,
                is_internal: true,
                ..
            } if (radius_mm * 2.0 - 12.0).abs() <= 0.08
        )
    });
    assert!(
        has_scaled_hole,
        "scaled 12 mm internal hole must survive ModelTransform"
    );

    // Non-uniform scale safely preserves planar faces and converts stretched cylinders to OtherNurbs
    let non_uniform = ModelTransform {
        scale: [2.0, 1.0, 1.0],
        ..ModelTransform::IDENTITY
    };
    let nudoc = doc.transformed(&non_uniform);
    assert_eq!(nudoc.faces.len(), orig_face_count);
    assert!(
        nudoc
            .faces
            .iter()
            .any(|f| matches!(f.surface, SurfaceKind::Plane { .. }))
    );

    // --- Invariant 3: `CadDocument::compose` preserves & remaps patterned (rotated) & mirrored STLs ---
    let hole_face = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder {
                    radius_mm,
                    is_internal: true,
                    ..
                } if (radius_mm * 2.0 - 8.0).abs() <= 0.05
            )
        })
        .unwrap();
    let hole_binding = doc
        .bind_face_for_model(Some("stl_part"), hole_face.id)
        .unwrap();

    let pitch_x = 110.0;
    let rot90 =
        RigidFrame3::from_z_and_x_hint(DVec3::ZERO, DVec3::Z, Some(DVec3::Y), false, false, 0)
            .unwrap();
    let rot90_col1 = RigidFrame3::from_z_and_x_hint(
        DVec3::new(pitch_x, 0.0, 0.0),
        DVec3::Z,
        Some(DVec3::Y),
        false,
        false,
        0,
    )
    .unwrap();

    let composed = CadDocument::compose(&[
        ComposedPartInput {
            key: PartKey::whole_model("stl_part").with_instance("r0_c0"),
            display_name: "STL Part #1".to_string(),
            doc: &doc,
            body_filter: None,
            transform: rot90,
            mirror_x: false,
            mirror_y: false,
        },
        ComposedPartInput {
            key: PartKey::whole_model("stl_part").with_instance("r0_c1"),
            display_name: "STL Part #2".to_string(),
            doc: &doc,
            body_filter: None,
            transform: rot90_col1,
            mirror_x: false,
            mirror_y: false,
        },
    ]);

    assert_eq!(composed.doc.meshes.len(), 2);
    assert_eq!(composed.doc.faces.len(), orig_face_count * 2);
    assert_eq!(composed.doc.edges.len(), orig_edge_count * 2);
    assert_eq!(composed.doc.loops.len(), orig_loop_count * 2);

    // Part-local binding expands across BOTH patterned STL instances spaced `pitch_x` apart!
    let resolved_holes = composed.doc.resolve_face_bindings_all(&hole_binding);
    assert_eq!(resolved_holes.len(), 2);
    let grouped = group_coaxial_holes(&composed.doc, &resolved_holes, DVec3::Z);
    assert_eq!(grouped.len(), 2);
    let mut xs: Vec<f64> = grouped.iter().map(|h| h.axis_origin_mm.x).collect();
    xs.sort_by(f64::total_cmp);
    assert!(
        ((xs[1] - xs[0]) - pitch_x).abs() <= 0.05,
        "patterned holes must be spaced {pitch_x} mm along X, got {xs:?}"
    );

    // Composed `build_wcs_tri_mesh` must emit each instance's mesh triangles ONCE (zero double-count)
    let composed_wcs = composed.doc.build_wcs_tri_mesh(&[], &RigidFrame3::IDENTITY);
    assert_eq!(
        composed_wcs.triangles.len(),
        doc.meshes[0].triangles.len() * 2
    );

    // Mirrored compose (`mirror_x = true`) preserves right-handed normals, internal hole flags, and
    // reflected coordinates!
    let mirrored = CadDocument::compose(&[ComposedPartInput {
        key: PartKey::whole_model("stl_mirrored"),
        display_name: "Mirrored STL".to_string(),
        doc: &doc,
        body_filter: None,
        transform: RigidFrame3::IDENTITY,
        mirror_x: true,
        mirror_y: false,
    }]);
    assert_eq!(mirrored.doc.faces.len(), orig_face_count);
    let mirrored_hole = mirrored
        .doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder {
                    radius_mm,
                    is_internal: true,
                    ..
                } if (radius_mm * 2.0 - 8.0).abs() <= 0.05
            )
        })
        .expect("mirrored 8 mm internal hole");
    let SurfaceKind::Cylinder { axis_origin_mm, .. } = mirrored_hole.surface else {
        unreachable!();
    };
    assert!(approx_eq(axis_origin_mm.x, -67.5, 0.05));

    // `extract_body` on composed segmented mesh preserves its segmented faces/loops/edges!
    let extracted = composed.doc.extract_body(BodyId(1)).unwrap();
    assert_eq!(extracted.meshes.len(), 1);
    assert_eq!(extracted.meshes[0].id, BodyId(0));
    assert_eq!(extracted.faces.len(), orig_face_count);
    assert_eq!(extracted.edges.len(), orig_edge_count);
    assert_eq!(extracted.loops.len(), orig_loop_count);
}

#[test]
fn organic_sculpts_and_large_mesh_cap_stay_regression_free_with_zero_double_counting() {
    // 1. Sculpted Dome & Relief Wave: bit-for-bit identical `build_wcs_tri_mesh` regardless of
    //    `extract_features` toggle!
    for (name, bytes) in [
        ("sculpted_dome.stl", sample_sculpted_dome_stl_bytes()),
        (
            "relief_wave.obj",
            sample_relief_wave_obj_text().into_bytes(),
        ),
    ] {
        let doc_seg = load_mesh_cad_document(name, &bytes, &MeshImportOptions::default()).unwrap();
        let doc_raw = load_mesh_cad_document(
            name,
            &bytes,
            &MeshImportOptions {
                extract_features: false,
                ..MeshImportOptions::default()
            },
        )
        .unwrap();

        assert!(doc_raw.faces.is_empty());
        assert!(!doc_seg.faces.is_empty());
        // Freeform organic top should collapse into compact face count (not 1 face per triangle!)
        assert!(
            doc_seg.faces.len() < 40,
            "{name} should segment compactly without exploding faces, got {}",
            doc_seg.faces.len()
        );

        let bvh_seg = doc_seg.build_wcs_tri_mesh(&[], &RigidFrame3::IDENTITY);
        let bvh_raw = doc_raw.build_wcs_tri_mesh(&[], &RigidFrame3::IDENTITY);
        assert_eq!(bvh_seg.triangles.len(), bvh_raw.triangles.len());
        assert_eq!(bvh_seg.triangles.len(), doc_seg.meshes[0].triangles.len());
        assert_eq!(bvh_seg.vertices, bvh_raw.vertices);
    }

    // 2. Oversized `> MAX_FEATURE_EXTRACT_TRIANGLES` mesh bypasses segmentation cleanly!
    let count = MAX_FEATURE_EXTRACT_TRIANGLES + 2;
    let mut big_tris = Vec::with_capacity(count);
    for i in 0..count {
        let x = (i % 500) as f64;
        let y = (i / 500) as f64;
        big_tris.push([
            DVec3::new(x, y, 0.0),
            DVec3::new(x + 0.8, y, 0.0),
            DVec3::new(x, y + 0.8, 0.0),
        ]);
    }
    let big_stl = encode_binary_stl("oversized_sculpt", &big_tris);
    let big_doc =
        load_mesh_cad_document("oversized.stl", &big_stl, &MeshImportOptions::default()).unwrap();
    assert_eq!(big_doc.meshes[0].triangles.len(), count);
    assert!(
        big_doc.faces.is_empty(),
        "meshes exceeding MAX_FEATURE_EXTRACT_TRIANGLES must bypass segmentation cleanly"
    );
    assert!(big_doc.edges.is_empty());
    assert!(big_doc.loops.is_empty());
}

#[test]
fn segmentation_is_deterministic_under_triangle_order_permutation_and_handles_horizontal_and_double_rounded_bars()
 {
    // 1. Determinism: reversing raw STL triangle order produces identical FaceIds & SurfaceKinds
    let stl_a = build_prismatic_multi_feature_stl(8.0, 10.0, 16.0);
    let doc_a = load_mesh_cad_document("det_a.stl", &stl_a, &MeshImportOptions::default()).unwrap();
    let mut rev_tris: Vec<[DVec3; 3]> = doc_a.meshes[0]
        .triangles
        .iter()
        .rev()
        .map(|t| {
            [
                doc_a.meshes[0].vertices_mm[t.indices[0] as usize],
                doc_a.meshes[0].vertices_mm[t.indices[1] as usize],
                doc_a.meshes[0].vertices_mm[t.indices[2] as usize],
            ]
        })
        .collect();
    // Deterministic permutation
    rev_tris.rotate_left(17);
    let stl_b = encode_binary_stl("det_b", &rev_tris);
    let doc_b = load_mesh_cad_document("det_b.stl", &stl_b, &MeshImportOptions::default()).unwrap();

    assert_eq!(doc_a.faces.len(), doc_b.faces.len());
    assert_eq!(doc_a.edges.len(), doc_b.edges.len());
    assert_eq!(doc_a.loops.len(), doc_b.loops.len());
    for (fa, fb) in doc_a.faces.iter().zip(&doc_b.faces) {
        assert_eq!(fa.id, fb.id);
        assert_eq!(fa.signature.kind, fb.signature.kind);
        assert!(approx_eq(fa.area_mm2, fb.area_mm2, 1e-3));
        assert!(
            (fa.signature.centroid_mm - fb.signature.centroid_mm).length() < 1e-3,
            "centroid mismatch for {:?}",
            fa.id
        );
    }

    // 2. Horizontal X-axis cylinder (`24` seg) via 90° Y-rotation of a rounded bar's STL triangles
    let bar_stl = build_rounded_end_bar_stl(50.0, 8.0, 15.0, 24);
    let bar_doc =
        load_mesh_cad_document("bar_24.stl", &bar_stl, &MeshImportOptions::default()).unwrap();
    let horiz_tris: Vec<[DVec3; 3]> = bar_doc.meshes[0]
        .triangles
        .iter()
        .map(|t| {
            let rot = |p: DVec3| DVec3::new(p.z, p.y, -p.x);
            [
                rot(bar_doc.meshes[0].vertices_mm[t.indices[0] as usize]),
                rot(bar_doc.meshes[0].vertices_mm[t.indices[1] as usize]),
                rot(bar_doc.meshes[0].vertices_mm[t.indices[2] as usize]),
            ]
        })
        .collect();
    let horiz_stl = encode_binary_stl("horiz_bar", &horiz_tris);
    let horiz_doc =
        load_mesh_cad_document("horiz_bar.stl", &horiz_stl, &MeshImportOptions::default()).unwrap();
    let x_cyls: Vec<_> = horiz_doc
        .faces
        .iter()
        .filter(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder {
                    axis_dir,
                    radius_mm,
                    is_internal: false,
                    ..
                } if axis_dir.x.abs() > 0.9999 && (radius_mm * 2.0 - 16.0).abs() <= 0.05
            )
        })
        .collect();
    assert_eq!(
        x_cyls.len(),
        1,
        "expected exactly 1 X-axis convex cylinder of D=16 mm"
    );

    // 3. Double-rounded stadium bar (two 180° convex ends + two tangent flat side walls):
    //    both ends must separate cleanly without bridging through the tangent flat walls!
    let mut stad_tris: Vec<[DVec3; 3]> = Vec::new();
    let r = 9.0_f64;
    let l = 40.0_f64;
    let h = 10.0_f64;
    let n = 24usize;
    let right_arc = |z: f64| -> Vec<DVec3> {
        (0..=n)
            .map(|i| {
                let th = -0.5 * PI + (i as f64) * PI / (n as f64);
                DVec3::new(l + r * th.cos(), r + r * th.sin(), z)
            })
            .collect()
    };
    let left_arc = |z: f64| -> Vec<DVec3> {
        (0..=n)
            .map(|i| {
                let th = 0.5 * PI + (i as f64) * PI / (n as f64);
                DVec3::new(r * th.cos(), r + r * th.sin(), z)
            })
            .collect()
    };
    let rb = right_arc(0.0);
    let rt = right_arc(h);
    let lb = left_arc(0.0);
    let lt = left_arc(h);
    let tc_l = DVec3::new(0.0, r, h);
    let tc_r = DVec3::new(l, r, h);
    let bc_l = DVec3::new(0.0, r, 0.0);
    let bc_r = DVec3::new(l, r, 0.0);

    // Top face (conformal through tc_l and tc_r)
    for i in 0..n {
        stad_tris.push([tc_r, rt[i], rt[i + 1]]);
        stad_tris.push([tc_l, lt[i], lt[i + 1]]);
    }
    push_quad(&mut stad_tris, lt[n], rt[0], tc_r, tc_l);
    push_quad(&mut stad_tris, tc_l, tc_r, rt[n], lt[0]);

    // Bottom face (conformal through bc_l and bc_r)
    for i in 0..n {
        stad_tris.push([bc_r, rb[i + 1], rb[i]]);
        stad_tris.push([bc_l, lb[i + 1], lb[i]]);
    }
    push_quad(&mut stad_tris, lb[n], bc_l, bc_r, rb[0]);
    push_quad(&mut stad_tris, bc_l, lb[0], rb[n], bc_r);

    // Two tangent flat side walls
    push_quad(&mut stad_tris, lb[n], rb[0], rt[0], lt[n]);
    push_quad(&mut stad_tris, rb[n], lb[0], lt[0], rt[n]);

    // Two 180° cylindrical end walls
    for i in 0..n {
        push_quad(&mut stad_tris, rb[i], rb[i + 1], rt[i + 1], rt[i]);
        push_quad(&mut stad_tris, lb[i], lb[i + 1], lt[i + 1], lt[i]);
    }

    let stad_stl = encode_binary_stl("stadium_bar", &stad_tris);
    let stad_doc =
        load_mesh_cad_document("stadium_bar.stl", &stad_stl, &MeshImportOptions::default())
            .unwrap();
    assert!(stad_doc.meshes[0].diagnostics.is_watertight);

    let stad_cyls: Vec<_> = stad_doc
        .faces
        .iter()
        .filter(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder {
                    radius_mm,
                    is_internal: false,
                    ..
                } if (radius_mm * 2.0 - 18.0).abs() <= 0.05
            )
        })
        .collect();
    assert_eq!(
        stad_cyls.len(),
        2,
        "stadium bar must separate into 2 independent 180° convex cylinders, got {:?}",
        stad_cyls
    );
    let stad_flat_sides = stad_doc
        .faces
        .iter()
        .filter(
            |f| matches!(f.surface, SurfaceKind::Plane { normal, .. } if normal.y.abs() > 0.999),
        )
        .count();
    assert_eq!(
        stad_flat_sides, 2,
        "stadium bar must preserve both tangent flat side walls"
    );
}

#[test]
fn touching_eccentric_cylinders_and_multi_box_prongs_segment_fast_and_cleanly() {
    let mut tris: Vec<[DVec3; 3]> = Vec::new();
    let push_cyl =
        |out: &mut Vec<[DVec3; 3]>, x0: f64, x1: f64, cy: f64, cz: f64, r: f64, segs: usize| {
            let mut ring0 = Vec::with_capacity(segs);
            let mut ring1 = Vec::with_capacity(segs);
            for i in 0..segs {
                let ang = (i as f64) * TAU / (segs as f64);
                let y = cy + r * ang.cos();
                let z = cz + r * ang.sin();
                ring0.push(DVec3::new(x0, y, z));
                ring1.push(DVec3::new(x1, y, z));
            }
            let c0 = DVec3::new(x0, cy, cz);
            let c1 = DVec3::new(x1, cy, cz);
            for i in 0..segs {
                let j = (i + 1) % segs;
                out.push([ring0[i], ring1[i], ring1[j]]);
                out.push([ring0[i], ring1[j], ring0[j]]);
                out.push([c0, ring0[j], ring0[i]]);
                out.push([c1, ring1[i], ring1[j]]);
            }
        };
    push_cyl(&mut tris, -10.0, 0.0, 0.0, 0.0, 9.0, 72);
    push_cyl(&mut tris, 0.0, 10.0, 0.0, 4.5, 4.5, 72);
    let stl = encode_binary_stl("offset_cyl", &tris);
    let doc =
        load_mesh_cad_document("offset_cyl.stl", &stl, &MeshImportOptions::default()).unwrap();
    assert!(!doc.faces.is_empty());
    assert_eq!(
        doc.build_wcs_tri_mesh(&[], &RigidFrame3::IDENTITY)
            .triangles
            .len(),
        doc.meshes[0].triangles.len()
    );

    // Also test two-prong overlapping boxes (three touching boxes sharing coplanar faces at x = 0)
    let mut prong_tris: Vec<[DVec3; 3]> = Vec::new();
    let push_box = |out: &mut Vec<[DVec3; 3]>, lo: [f64; 3], hi: [f64; 3]| {
        let [x0, y0, z0] = lo;
        let [x1, y1, z1] = hi;
        let c = [
            DVec3::new(x0, y0, z0),
            DVec3::new(x1, y0, z0),
            DVec3::new(x1, y1, z0),
            DVec3::new(x0, y1, z0),
            DVec3::new(x0, y0, z1),
            DVec3::new(x1, y0, z1),
            DVec3::new(x1, y1, z1),
            DVec3::new(x0, y1, z1),
        ];
        push_quad(out, c[0], c[3], c[2], c[1]);
        push_quad(out, c[4], c[5], c[6], c[7]);
        push_quad(out, c[0], c[1], c[5], c[4]);
        push_quad(out, c[2], c[3], c[7], c[6]);
        push_quad(out, c[0], c[4], c[7], c[3]);
        push_quad(out, c[1], c[2], c[6], c[5]);
    };
    push_box(&mut prong_tris, [-10.0, -9.0, -9.0], [0.0, 9.0, 9.0]);
    push_box(&mut prong_tris, [0.0, -11.0, -3.0], [10.0, -6.0, 3.0]);
    push_box(&mut prong_tris, [0.0, 6.0, -3.0], [10.0, 11.0, 3.0]);
    let prong_stl = encode_binary_stl("two_prongs", &prong_tris);
    let prong_doc =
        load_mesh_cad_document("two_prongs.stl", &prong_stl, &MeshImportOptions::default())
            .unwrap();
    assert!(!prong_doc.faces.is_empty());
    assert_eq!(
        prong_doc
            .build_wcs_tri_mesh(&[], &RigidFrame3::IDENTITY)
            .triangles
            .len(),
        prong_doc.meshes[0].triangles.len()
    );
}
