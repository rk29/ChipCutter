#![allow(clippy::unwrap_used, clippy::expect_used)]

use chip_cam::{
    PushCutterField, SurfaceCutterProfile, SurfaceMesh3D, ToolAssemblyPart, drop_cutter_z,
    drop_cutter_z_detailed_with_scratch,
};
use chip_math::DVec2;
use chip_tools::Tool;

use super::common::push_box_tris;

fn make_reduced_flute_flat_tool(
    id: &str,
    tool_number: u32,
    cutting_d: f64,
    flute_len: f64,
    shank_d: f64,
    stickout: f64,
) -> Tool {
    super::common::make_flat_tool(
        id,
        tool_number,
        cutting_d,
        flute_len,
        shank_d,
        stickout,
        (stickout + 25.0).max(50.0),
        180.0,
        0.025,
        2.0,
        1.5,
    )
}

#[test]
fn drop_cutter_and_push_cutter_enforce_exact_shank_and_holder_tiers() {
    let mut tris = Vec::new();
    push_box_tris(&mut tris, -4.0, -4.0, 0.0, 4.0, 4.0, 10.0);
    push_box_tris(&mut tris, -12.0, -8.0, 10.0, 12.0, 8.0, 20.0);
    let surface = SurfaceMesh3D::from_raw_triangles(&tris);

    // Reduced-flute wider-shank cutter: cutting_d=4 (r=2), flute_length=8, shank_d=8 (r=4), stickout=18
    // holder_nut_r = max(4 * 2.2, 12.0, 4 + 4) = 12.0, holder_clearance = 0.5 -> r_nut_eff = 12.5
    let tool = make_reduced_flute_flat_tool("t_m72", 1, 4.0, 8.0, 8.0, 18.0);
    let prof_asm = SurfaceCutterProfile::from_tool(&tool, 0.0, 0.0, 0.5);
    let prof_flute = SurfaceCutterProfile::from_tool_geometry(&tool.geometry, 0.0, 0.0);

    // 1. At x = 15.0 (3.0 mm outside roof edge x=12): outside flute (r=2), INSIDE wider shank (r=4)!
    // Flute-only misses completely (None); full-assembly lifts to `20.0 - 8.0 = 12.0` (Shank)!
    assert!(drop_cutter_z(&surface, &prof_flute, 15.0, 0.0, 0.0).is_none());
    let mut scratch = Vec::new();
    let det_shank =
        drop_cutter_z_detailed_with_scratch(&surface, &prof_asm, 15.0, 0.0, 0.0, &mut scratch)
            .unwrap();
    assert_eq!(det_shank.limiting_part, ToolAssemblyPart::Shank);
    assert!(
        (det_shank.z_tip_wcs - 12.0).abs() < 1e-6,
        "Expected wider shank lift z_tip=12.0, got {}",
        det_shank.z_tip_wcs
    );

    // 2. At x = 19.0 (7.0 mm outside roof edge x=12): outside shank (r=4), INSIDE collet nut (r_eff=12.5)!
    // Collet nut starts at stickout=18.0 with 0.5 mm axial clearance -> `z_tip = 20.0 - 18.0 + 0.5 = 2.5`!
    let det_holder =
        drop_cutter_z_detailed_with_scratch(&surface, &prof_asm, 19.0, 0.0, 0.0, &mut scratch)
            .unwrap();
    assert_eq!(det_holder.limiting_part, ToolAssemblyPart::Holder);
    assert!(
        (det_holder.z_tip_wcs - 2.5).abs() < 1e-6,
        "Expected collet nut lift z_tip=2.5, got {}",
        det_holder.z_tip_wcs
    );

    // 3. Fast path parity: standard tool (`shank_d == cutting_d`) with stickout >= part height
    // produces bit-identical `drop_cutter_z` between `from_tool` and `from_tool_geometry`!
    let std_tool = make_reduced_flute_flat_tool("t_std", 2, 6.0, 18.0, 6.0, 30.0);
    let std_asm = SurfaceCutterProfile::from_tool(&std_tool, 0.2, 0.1, 0.5);
    let std_flute = SurfaceCutterProfile::from_tool_geometry(&std_tool.geometry, 0.2, 0.1);
    for &(x, y) in &[(0.0, 0.0), (10.0, 4.0), (14.5, 0.0), (18.0, 0.0)] {
        assert_eq!(
            drop_cutter_z(&surface, &std_asm, x, y, 0.0),
            drop_cutter_z(&surface, &std_flute, x, y, 0.0),
            "Standard tool with adequate stickout must take fast path identically at ({x}, {y})"
        );
    }

    // 4. PushCutterField monotonicity & full-assembly avoidance regions
    let field = PushCutterField::build_with_z_min(&surface, prof_asm, 0.0);
    let avoid_hi = field.avoidance_region_z(13.0);
    let avoid_mid = field.avoidance_region_z(6.0);
    let avoid_lo = field.avoidance_region_z(1.0);

    // At z=13.0, shank starts at z=21.0 > 20.0 -> x=15.0 is CLEAR!
    assert!(!avoid_hi.contains_point(DVec2::new(15.0, 0.0)));
    // At z=6.0, shank spans [14..24] -> x=15.0 is AVOIDED (shank shadow), x=19.0 is CLEAR!
    assert!(avoid_mid.contains_point(DVec2::new(15.0, 0.0)));
    assert!(!avoid_mid.contains_point(DVec2::new(19.0, 0.0)));
    // At z=1.0, collet nut starts at 19.0 < 20.0 -> BOTH x=15.0 and x=19.0 are AVOIDED!
    assert!(avoid_lo.contains_point(DVec2::new(15.0, 0.0)));
    assert!(avoid_lo.contains_point(DVec2::new(19.0, 0.0)));

    // Strict monotonicity across descending Z levels
    assert!(avoid_hi.difference(&avoid_mid).total_area_mm2() <= 1e-3);
    assert!(avoid_mid.difference(&avoid_lo).total_area_mm2() <= 1e-3);
}
