#![allow(clippy::unwrap_used, clippy::expect_used)]

use chip_math::{Aabb3, DVec3};
use chip_stock::{SimResolution, StockShapeSpec, TriDexelStock};

fn box_triangles(min: DVec3, max: DVec3) -> Vec<[DVec3; 3]> {
    let v = [
        DVec3::new(min.x, min.y, min.z), // 0
        DVec3::new(max.x, min.y, min.z), // 1
        DVec3::new(max.x, max.y, min.z), // 2
        DVec3::new(min.x, max.y, min.z), // 3
        DVec3::new(min.x, min.y, max.z), // 4
        DVec3::new(max.x, min.y, max.z), // 5
        DVec3::new(max.x, max.y, max.z), // 6
        DVec3::new(min.x, max.y, max.z), // 7
    ];
    let idx: [[usize; 3]; 12] = [
        // Bottom (-Z)
        [0, 2, 1],
        [0, 3, 2],
        // Top (+Z)
        [4, 5, 6],
        [4, 6, 7],
        // Front (-Y)
        [0, 1, 5],
        [0, 5, 4],
        // Back (+Y)
        [3, 7, 6],
        [3, 6, 2],
        // Left (-X)
        [0, 4, 7],
        [0, 7, 3],
        // Right (+X)
        [1, 2, 6],
        [1, 6, 5],
    ];
    idx.into_iter()
        .map(|[a, b, c]| [v[a], v[b], v[c]])
        .collect()
}

fn make_template(min: DVec3, max: DVec3) -> TriDexelStock {
    let spec = StockShapeSpec::Box {
        aabb_wcs: Aabb3::new(min, max),
    };
    TriDexelStock::from_stock_spec(&spec, SimResolution::Standard).unwrap()
}

#[test]
fn tridexel_overlapping_two_box_union_has_exact_volume_and_zero_internal_void() {
    let template = make_template(DVec3::new(-2.0, -2.0, -2.0), DVec3::new(22.0, 12.0, 12.0));
    let mut tris = box_triangles(DVec3::new(0.0, 0.0, 0.0), DVec3::new(12.0, 10.0, 10.0));
    tris.extend(box_triangles(
        DVec3::new(8.0, 0.0, 0.0),
        DVec3::new(20.0, 10.0, 10.0),
    ));

    let union_td = TriDexelStock::from_target_geometry(&tris, &tris, &[], &template);
    let vol = union_td.compute_volume_mm3();
    let (vx, vy, vz) = union_td.per_axis_volumes_mm3();
    // Union of [0..12] and [8..20] in X, [0..10] Y, [0..10] Z = 20 * 10 * 10 = 2,000 mm^3!
    // Even-odd parity would erroneously punch a 4*10*10 = 400 mm^3 void (yielding 1,200 mm^3!).
    assert!(
        (vol - 2_000.0).abs() < 60.0,
        "overlapping multi-body union volume must be ~2,000 mm^3 (got {vol:.2})"
    );
    for (label, ax_vol) in [("X", vx), ("Y", vy), ("Z", vz)] {
        assert!(
            (ax_vol - 2_000.0).abs() < 60.0,
            "{label}-plane overlapping union volume must be ~2,000 mm^3 (got {ax_vol:.2})"
        );
    }

    // Center of overlap region `(10.0, 5.0, 5.0)` MUST be solid (top Z == 10.0 mm)!
    let top_z = union_td.sample_top_z(10.0, 5.0).unwrap();
    assert!(
        (top_z - 10.0).abs() < 0.25,
        "overlap center must be solid with top Z=10.0 (got {top_z})"
    );
}

#[test]
fn tridexel_touching_coplanar_and_disjoint_boxes_rasterize_cleanly() {
    let template = make_template(DVec3::new(-2.0, -2.0, -2.0), DVec3::new(28.0, 12.0, 12.0));

    // 1. Face-touching coplanar boxes: [0..10] and [10..20] sharing plane X = 10.0
    let mut touching = box_triangles(DVec3::new(0.0, 0.0, 0.0), DVec3::new(10.0, 10.0, 10.0));
    touching.extend(box_triangles(
        DVec3::new(10.0, 0.0, 0.0),
        DVec3::new(20.0, 10.0, 10.0),
    ));
    let touch_td = TriDexelStock::from_target_geometry(&touching, &touching, &[], &template);
    let touch_vol = touch_td.compute_volume_mm3();
    assert!(
        (touch_vol - 2_000.0).abs() < 60.0,
        "face-touching boxes union volume must be ~2,000 mm^3 (got {touch_vol:.2})"
    );
    // Exterior point X=24 must remain empty (no exterior inversion!)
    assert!(touch_td.sample_top_z(24.0, 5.0).is_none());

    // 2. Disjoint boxes: [0..10] and [15..25] -> 2,000 mm^3 with air gap at X=12.5
    let mut disjoint = box_triangles(DVec3::new(0.0, 0.0, 0.0), DVec3::new(10.0, 10.0, 10.0));
    disjoint.extend(box_triangles(
        DVec3::new(15.0, 0.0, 0.0),
        DVec3::new(25.0, 10.0, 10.0),
    ));
    let disj_td = TriDexelStock::from_target_geometry(&disjoint, &disjoint, &[], &template);
    let disj_vol = disj_td.compute_volume_mm3();
    assert!(
        (disj_vol - 2_000.0).abs() < 60.0,
        "disjoint two-box volume must be ~2,000 mm^3 (got {disj_vol:.2})"
    );
    assert!(disj_td.sample_top_z(12.5, 5.0).is_none());
    assert!((disj_td.sample_top_z(5.0, 5.0).unwrap() - 10.0).abs() < 0.25);
    assert!((disj_td.sample_top_z(20.0, 5.0).unwrap() - 10.0).abs() < 0.25);

    // 3. Single watertight box baseline remains exact
    let single = box_triangles(DVec3::new(0.0, 0.0, 0.0), DVec3::new(10.0, 10.0, 10.0));
    let single_td = TriDexelStock::from_target_geometry(&single, &single, &[], &template);
    let single_vol = single_td.compute_volume_mm3();
    assert!(
        (single_vol - 1_000.0).abs() < 40.0,
        "single box baseline volume must be ~1,000 mm^3 (got {single_vol:.2})"
    );
}

/// Builds an inward-facing box cavity (normals pointing inward) representing an internal void
/// inside an enclosing outer solid.
fn inward_box_triangles(min: DVec3, max: DVec3) -> Vec<[DVec3; 3]> {
    box_triangles(min, max)
        .into_iter()
        .map(|[a, b, c]| [a, c, b])
        .collect()
}

#[test]
fn tridexel_concave_hollow_shell_preserves_internal_cavity_and_union_with_overlapping_boss() {
    let template = make_template(DVec3::new(-2.0, -2.0, -2.0), DVec3::new(22.0, 22.0, 14.0));
    // Outer box 20x20x10 = 4,000 mm^3 with internal cavity [5..15]x[5..15]x[2..8] = 600 mm^3 -> 3,400 mm^3.
    let mut hollow = box_triangles(DVec3::new(0.0, 0.0, 0.0), DVec3::new(20.0, 20.0, 10.0));
    hollow.extend(inward_box_triangles(
        DVec3::new(5.0, 5.0, 2.0),
        DVec3::new(15.0, 15.0, 8.0),
    ));

    let td = TriDexelStock::from_target_geometry(&hollow, &hollow, &[], &template);
    let vol = td.compute_volume_mm3();
    assert!(
        (vol - 3_400.0).abs() < 90.0,
        "hollow box volume must be ~3,400 mm^3 (got {vol:.2})"
    );
    // Center voxel (10, 10, 5) must be AIR (internal cavity preserved by signed winding).
    let ci = ((10.0 - td.origin_wcs.x) / td.dx_mm()).floor() as usize;
    let cj = ((10.0 - td.origin_wcs.y) / td.dy_mm()).floor() as usize;
    let ck = ((5.0 - td.origin_wcs.z) / td.dz_mm()).floor() as usize;
    assert!(
        !td.is_voxel_solid(ci, cj, ck),
        "internal cavity center must remain air"
    );
    // Wall voxel (2, 10, 5) must remain SOLID.
    let wi = ((2.0 - td.origin_wcs.x) / td.dx_mm()).floor() as usize;
    assert!(
        td.is_voxel_solid(wi, cj, ck),
        "outer wall voxel must remain solid"
    );
}
