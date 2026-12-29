use monstertruck_modeling::*;

use super::SampleStepError;
use super::builder::{
    TIMESTAMP_STANDARD, add_proud_boss_from_wire, attach_plane, circle_arc, closed_polygon_wire,
    extrude_into_faces, rect_wire_xy_ccw, rounded_rect_wire_xy_ccw, serialize_solid_step,
    serialize_solids_step, solid_from_faces, subtract_cylindrical_cavity,
    subtract_rect_pocket_cavity, subtract_wire_pocket_cavity,
};

/// Builds a watertight `80 × 50 mm` non-planar 3D test solid for Milestone 65 (`Deburr3D`):
/// - Left stepped shelf (`X ∈ [0..35]`, `Z = 14.0 mm`) running straight into a vertical stepped
///   boss wall at `X = 35.0 mm` (`Z = 14.0..19.0 mm`) to exercise automatic inside-corner wall
///   collision trimming,
/// - Right curved 3D circular-arc arch (`X ∈ [35..80]`, arching smoothly through `(57.5, Z = 23.0)`
///   down to `(80, Z = 15.0)`) producing exact non-planar 3D circular arcs along `Y = 0` & `Y = 50`.
pub fn sample_sloped_boss_stepped_pocket_step() -> std::result::Result<String, SampleStepError> {
    let v0 = builder::vertex(Point3::new(0.0, 0.0, 0.0));
    let v1 = builder::vertex(Point3::new(80.0, 0.0, 0.0));
    let v2 = builder::vertex(Point3::new(80.0, 0.0, 15.0));
    let v3 = builder::vertex(Point3::new(35.0, 0.0, 19.0));
    let v4 = builder::vertex(Point3::new(35.0, 0.0, 14.0));
    let v5 = builder::vertex(Point3::new(0.0, 0.0, 14.0));

    let arch_mid = Point3::new(57.5, 0.0, 23.0);
    let arch_edge = circle_arc(&v2, &v3, arch_mid)?;

    let profile_wire: Wire = vec![
        builder::line(&v0, &v1),
        builder::line(&v1, &v2),
        arch_edge,
        builder::line(&v3, &v4),
        builder::line(&v4, &v5),
        builder::line(&v5, &v0),
    ]
    .into();

    // Invert wire so `front_face` normal points `+Y` matching the `+Y` extrusion direction,
    // producing a properly outward-oriented manifold solid!
    let front_face = attach_plane(vec![profile_wire.inverse()])?;
    let solid = builder::extrude(&front_face, Vector3::new(0.0, 50.0, 0.0));
    serialize_solid_step(solid, "m65-curved-stepped-boss.step", TIMESTAMP_STANDARD)
}

/// Builds a watertight T-shaped stepped overhang flange (`80 × 50 × 18 mm` bounding envelope) for
/// Milestone 65 Lollipop underside back-chamfering verification:
/// - Lower stem: `X ∈ [20..60]`, `Y ∈ [0..50]`, `Z ∈ [0..12]`,
/// - Upper overhang flange: `X ∈ [8..72]`, `Y ∈ [0..50]`, `Z ∈ [12..18]` (`12 mm` wide underside
///   overhang rims along `X = 8` and `X = 72` at `Z = 12.0 mm`).
pub fn sample_overhang_flange_step() -> std::result::Result<String, SampleStepError> {
    let profile_wire = closed_polygon_wire(&[
        Point3::new(20.0, 0.0, 0.0),
        Point3::new(60.0, 0.0, 0.0),
        Point3::new(60.0, 0.0, 12.0),
        Point3::new(72.0, 0.0, 12.0),
        Point3::new(72.0, 0.0, 18.0),
        Point3::new(8.0, 0.0, 18.0),
        Point3::new(8.0, 0.0, 12.0),
        Point3::new(20.0, 0.0, 12.0),
    ]);
    let front_face = attach_plane(vec![profile_wire.inverse()])?;
    let solid = builder::extrude(&front_face, Vector3::new(0.0, 50.0, 0.0));
    serialize_solid_step(solid, "m65-overhang-flange.step", TIMESTAMP_STANDARD)
}

/// Builds a clean, watertight `100 × 80 × 28 mm` aluminum manifold/fixture block STEP solid for
/// Showcase solid combining all undercut and 3D deburr machining features simultaneously:
/// - **Through DIN 650 M8 T-Slot channel** along `X ∈ [0, 100]` centered at `Y = 20.0 mm`:
///   `8.5 mm` vertical throat (`Z = 20.0..28.0`) above a `14.5 mm × 6.0 mm` undercut head (`Z = 14.0..20.0`),
/// - **Through `60°` Dovetail guideway slot** along `X ∈ [0, 100]` centered at `Y = 52.0 mm`:
///   `8.5 mm` vertical throat (`Z = 19.0..28.0`) above a `5.0 mm`-deep `60°` angled dovetail
///   cavity (`Z = 14.0..19.0`, widening to `14.2735 mm` at the `Z = 14.0` floor),
/// - **Side-accessible `+Y` overhanging flange & concave `R = 3.0 mm` undercut groove** along `Y = 80.0`:
///   upper flange lip `Z = 23.2..28.0`, `17.35°` overhanging sloped underside wall from
///   `(Y = 80.0, Z = 23.2)` inward to `(Y = 79.0, Z = 20.0)` (100% reachable by Ø6 / neck Ø3 Lollipop),
///   and a tangent `R = 3.0 mm` concave circular-arc groove floor returning cleanly to `(Y = 80.0, Z = 16.754)`,
/// - **Sharp convex top perimeter, slot-throat, & underside overhang rims** for **3D Edge Deburring
///   & Lollipop Back-Chamfering** (`OperationKind::Deburr3D`).
pub fn sample_undercut_deburr_block_step() -> std::result::Result<String, SampleStepError> {
    // Exact 60° dovetail floor half-width: half_throat (4.25) + depth (5.0) / tan(60°)
    let dove_half_floor = 4.25 + 5.0 / 60.0_f64.to_radians().tan();
    let dove_y_lo = 52.0 - dove_half_floor;
    let dove_y_hi = 52.0 + dove_half_floor;

    // Exact tangent R = 3.0 mm circular arc connecting the +Y sloped overhang (79.0, 20.0) -> (80.0, 23.2)
    // back out to the lower vertical wall at Y = 80.0 so a Ø6.0 mm Lollipop sweeps it with zero gouge.
    let slope_len = 1.0_f64.hypot(3.2);
    let ny = 3.2 / slope_len;
    let nz = -1.0 / slope_len;
    let arc_r = 3.0_f64;
    let cy = 79.0 + arc_r * ny;
    let cz = 20.0 + arc_r * nz;
    let dy_exit = 80.0 - cy;
    let z_exit = cz - (arc_r * arc_r - dy_exit * dy_exit).max(0.0).sqrt();
    let ang_top = (20.0 - cz).atan2(79.0 - cy);
    let ang_bot_raw = (z_exit - cz).atan2(80.0 - cy);
    let ang_bot = if ang_bot_raw < ang_top {
        ang_bot_raw + std::f64::consts::TAU
    } else {
        ang_bot_raw
    };
    let ang_mid = 0.5 * (ang_top + ang_bot);
    let groove_arc_mid = Point3::new(0.0, cy + arc_r * ang_mid.cos(), cz + arc_r * ang_mid.sin());

    // Closed CCW 2D profile in the X = 0 (YZ) plane; extruding along +X by 100 mm with the
    // non-inverted wire gives outward-facing normals on every planar and cylindrical face.
    let v_bf = builder::vertex(Point3::new(0.0, 0.0, 0.0));
    let v_bb = builder::vertex(Point3::new(0.0, 80.0, 0.0));
    let v_g_bot = builder::vertex(Point3::new(0.0, 80.0, z_exit));
    let v_g_tan = builder::vertex(Point3::new(0.0, 79.0, 20.0));
    let v_g_lip = builder::vertex(Point3::new(0.0, 80.0, 23.2));
    let v_tb = builder::vertex(Point3::new(0.0, 80.0, 28.0));

    // 60° Dovetail guideway at Y = 52.0 (8.5 mm throat Z=19..28, 5.0 mm dovetail Z=14..19)
    let v_d_rt = builder::vertex(Point3::new(0.0, 56.25, 28.0));
    let v_d_rm = builder::vertex(Point3::new(0.0, 56.25, 19.0));
    let v_d_rb = builder::vertex(Point3::new(0.0, dove_y_hi, 14.0));
    let v_d_lb = builder::vertex(Point3::new(0.0, dove_y_lo, 14.0));
    let v_d_lm = builder::vertex(Point3::new(0.0, 47.75, 19.0));
    let v_d_lt = builder::vertex(Point3::new(0.0, 47.75, 28.0));

    // DIN 650 M8 T-Slot at Y = 20.0 (8.5 mm throat Z=20..28, 14.5 × 6.0 mm head Z=14..20)
    let v_t_rt = builder::vertex(Point3::new(0.0, 24.25, 28.0));
    let v_t_rm = builder::vertex(Point3::new(0.0, 24.25, 20.0));
    let v_t_rc = builder::vertex(Point3::new(0.0, 27.25, 20.0));
    let v_t_rb = builder::vertex(Point3::new(0.0, 27.25, 14.0));
    let v_t_lb = builder::vertex(Point3::new(0.0, 12.75, 14.0));
    let v_t_lc = builder::vertex(Point3::new(0.0, 12.75, 20.0));
    let v_t_lm = builder::vertex(Point3::new(0.0, 15.75, 20.0));
    let v_t_lt = builder::vertex(Point3::new(0.0, 15.75, 28.0));

    let v_tf = builder::vertex(Point3::new(0.0, 0.0, 28.0));

    let groove_arc = circle_arc(&v_g_bot, &v_g_tan, groove_arc_mid)?;

    let profile_wire: Wire = vec![
        builder::line(&v_bf, &v_bb),
        builder::line(&v_bb, &v_g_bot),
        groove_arc,
        builder::line(&v_g_tan, &v_g_lip),
        builder::line(&v_g_lip, &v_tb),
        builder::line(&v_tb, &v_d_rt),
        builder::line(&v_d_rt, &v_d_rm),
        builder::line(&v_d_rm, &v_d_rb),
        builder::line(&v_d_rb, &v_d_lb),
        builder::line(&v_d_lb, &v_d_lm),
        builder::line(&v_d_lm, &v_d_lt),
        builder::line(&v_d_lt, &v_t_rt),
        builder::line(&v_t_rt, &v_t_rm),
        builder::line(&v_t_rm, &v_t_rc),
        builder::line(&v_t_rc, &v_t_rb),
        builder::line(&v_t_rb, &v_t_lb),
        builder::line(&v_t_lb, &v_t_lc),
        builder::line(&v_t_lc, &v_t_lm),
        builder::line(&v_t_lm, &v_t_lt),
        builder::line(&v_t_lt, &v_tf),
        builder::line(&v_tf, &v_bf),
    ]
    .into();

    // In the X = 0 YZ plane, CCW (Y -> Z) has normal +X, matching the +X extrusion vector!
    let left_face = attach_plane(vec![profile_wire])?;
    let solid = builder::extrude(&left_face, Vector3::new(100.0, 0.0, 0.0));
    serialize_solid_step(
        solid,
        "sample_undercut_deburr_block.step",
        TIMESTAMP_STANDARD,
    )
}

/// Byte-vector convenience wrapper around [`sample_undercut_deburr_block_step`] returning
/// UTF-8 ISO 10303-21 STEP bytes for direct CAD loading and sample seeding.
pub fn sample_undercut_deburr_block_step_bytes() -> std::result::Result<Vec<u8>, SampleStepError> {
    sample_undercut_deburr_block_step().map(String::into_bytes)
}

/// Builds a watertight `80 × 50 × 23 mm` non-planar 3D solid combining the curved circular-arc
/// sloped arch and vertical stepped boss wall of [`sample_sloped_boss_stepped_pocket_step`] with
/// a `2.5 mm × 6.5 mm` side undercut relief groove along `+X` (`X = 77.5..80.0`, `Z = 3.0..9.5`)
/// creating a crisp `90°` underside overhang rim at `(X = 80.0, Z = 9.5)` for Milestone 68
/// (`curved-deburr-3d`) Lollipop back-chamfering alongside ChamferMill & BallEndmill 3D deburring.
pub fn sample_curved_deburr_overhang_step() -> std::result::Result<String, SampleStepError> {
    let v0 = builder::vertex(Point3::new(0.0, 0.0, 0.0));
    let v1 = builder::vertex(Point3::new(80.0, 0.0, 0.0));
    let v_g0 = builder::vertex(Point3::new(80.0, 0.0, 3.0));
    let v_g1 = builder::vertex(Point3::new(77.5, 0.0, 3.0));
    let v_g2 = builder::vertex(Point3::new(77.5, 0.0, 9.5));
    let v_g3 = builder::vertex(Point3::new(80.0, 0.0, 9.5));
    let v2 = builder::vertex(Point3::new(80.0, 0.0, 15.0));
    let v3 = builder::vertex(Point3::new(35.0, 0.0, 19.0));
    let v4 = builder::vertex(Point3::new(35.0, 0.0, 14.0));
    let v5 = builder::vertex(Point3::new(0.0, 0.0, 14.0));

    let arch_mid = Point3::new(57.5, 0.0, 23.0);
    let arch_edge = circle_arc(&v2, &v3, arch_mid)?;

    let profile_wire: Wire = vec![
        builder::line(&v0, &v1),
        builder::line(&v1, &v_g0),
        builder::line(&v_g0, &v_g1),
        builder::line(&v_g1, &v_g2),
        builder::line(&v_g2, &v_g3),
        builder::line(&v_g3, &v2),
        arch_edge,
        builder::line(&v3, &v4),
        builder::line(&v4, &v5),
        builder::line(&v5, &v0),
    ]
    .into();

    let front_face = attach_plane(vec![profile_wire.inverse()])?;
    let solid = builder::extrude(&front_face, Vector3::new(0.0, 50.0, 0.0));
    serialize_solid_step(
        solid,
        "sample_curved_deburr_overhang.step",
        TIMESTAMP_STANDARD,
    )
}

/// Byte-vector convenience wrapper around [`sample_curved_deburr_overhang_step`].
pub fn sample_curved_deburr_overhang_step_bytes() -> std::result::Result<Vec<u8>, SampleStepError> {
    sample_curved_deburr_overhang_step().map(String::into_bytes)
}

/// Builds a watertight `90 × 50 × 22 mm` aluminum dovetail slide block STEP solid for Milestone 68
/// (`dovetail-rail-keyway`) featuring:
/// - **External `60°` male dovetail rail flanks** along both `-Y` and `+Y` sides (`Z = 17.0..22.0`,
///   `5.0 mm` vertical dovetail height tapering inward by `5.0 / tan(60°) ≈ 2.8868 mm` above a
///   `50.0 mm` wide base pedestal `Z = 0..17.0`), and
/// - **Blind top keyway** (`[19..71] × [20..30]`, `10.0 mm` wide × `6.0 mm` deep, floor at `Z = 16.0`)
///   terminating at a **pre-drilled `Ø8.0 mm` (`R = 4.0 mm`) cylindrical entry bore** centered at
///   `(24.0, 25.0)` (`Z = 14.0..16.0`) for `SlotUndercutMode::Keyway` + `UndercutEntryMode::EntryBoreCenter`.
pub fn sample_dovetail_rail_keyway_step() -> std::result::Result<String, SampleStepError> {
    let run = 5.0 / 60.0_f64.to_radians().tan();

    // 1. Extrude the external 60° dovetail rail YZ profile at X = 0 along +X by 90.0 mm.
    //    CCW in YZ (Y -> Z) yields outward normal +X matching the +X extrusion vector.
    let profile_wire = closed_polygon_wire(&[
        Point3::new(0.0, 0.0, 0.0),
        Point3::new(0.0, 50.0, 0.0),
        Point3::new(0.0, 50.0, 17.0),
        Point3::new(0.0, 50.0 - run, 17.0),
        Point3::new(0.0, 50.0, 22.0),
        Point3::new(0.0, 0.0, 22.0),
        Point3::new(0.0, run, 17.0),
        Point3::new(0.0, 0.0, 17.0),
    ]);

    let left_face = attach_plane(vec![profile_wire])?;
    let mut shell_faces =
        extrude_into_faces(&left_face, Vector3::new(90.0, 0.0, 0.0), "dovetail base")?;

    // Locate and remove the planar top face at Z = 22.0 so we can pierce it with the blind keyway!
    let top_idx = shell_faces
        .iter()
        .position(|f| {
            let mut all_z22 = true;
            let mut count = 0usize;
            for b in f.boundaries() {
                for v in b.vertex_iter() {
                    count += 1;
                    if (v.point().z - 22.0).abs() > 1e-4 {
                        all_z22 = false;
                        break;
                    }
                }
                if !all_z22 {
                    break;
                }
            }
            count >= 4 && all_z22
        })
        .ok_or_else(|| {
            SampleStepError::Modeling("missing top Z=22 face on dovetail rail".to_string())
        })?;
    let old_top_face = shell_faces.remove(top_idx);
    let mut top_wires = old_top_face.boundaries();

    // 2. Pre-drilled Ø8.0 mm (R = 4.0 mm) cylindrical entry bore at (24.0, 25.0), Z = 14.0..16.0
    let bore_hole_z16 =
        subtract_cylindrical_cavity(&mut shell_faces, (24.0, 25.0), 4.0, 14.0, 2.0)?;

    // 3. Blind top keyway cavity [19..71] x [20..30] at Z = 16.0..22.0 with entry bore hole on floor
    let kw_mouth_z22 = subtract_rect_pocket_cavity(
        &mut shell_faces,
        (19.0, 20.0, 71.0, 30.0),
        16.0,
        6.0,
        vec![bore_hole_z16],
    )?;
    top_wires.push(kw_mouth_z22);

    shell_faces.push(attach_plane(top_wires)?);

    let solid = solid_from_faces(shell_faces, "dovetail rail keyway solid")?;
    serialize_solid_step(
        solid,
        "sample_dovetail_rail_keyway.step",
        TIMESTAMP_STANDARD,
    )
}

/// Byte-vector convenience wrapper around [`sample_dovetail_rail_keyway_step`].
pub fn sample_dovetail_rail_keyway_step_bytes() -> std::result::Result<Vec<u8>, SampleStepError> {
    sample_dovetail_rail_keyway_step().map(String::into_bytes)
}

/// Builds a watertight `70 × 30 × 30 mm` 4-sided sculpted prismatic bar STEP solid centered on the
/// `X` (`A`) rotary axis (`X ∈ [-35, +35]`, `Y ∈ [-15, +15]`, `Z ∈ [-15, +15]`) for indexed 4-sided bar showcase
/// (`indexed-model-bounds`), featuring unmistakable distinct geometry on every cardinal side:
/// - **`0°` (`+Z` face):** Raised `10 mm` central longitudinal rib (`Z = +15`) flanked by stepped
///   shoulders (`Z = +11`),
/// - **`90°` (`+Y` face):** Asymmetric stepped terrace (`Y = +15` → `Y = +11`) joined by a `45°`
///   longitudinal bevel,
/// - **`180°` (`-Z` face):** Twin outer rails (`Z = -15`) flanking a `14 mm`-wide recessed U-channel
///   (`Z = -11`),
/// - **`270°` (`-Y` face):** Smooth convex circular-arc dome ridge (`R = 12.125 mm`, peaking at
///   `Y = -15`) flanked by flat lands (`Y = -11`) for 3D Parallel finishing.
pub fn sample_indexed_4sided_bar_step() -> std::result::Result<String, SampleStepError> {
    // YZ cross-section at X = -35.0 oriented CCW viewed from +X (normal +X aligned with +70 X extrusion)
    let v_b0 = builder::vertex(Point3::new(-35.0, -13.0, -15.0));
    let v_b1 = builder::vertex(Point3::new(-35.0, -7.0, -15.0));
    let v_b2 = builder::vertex(Point3::new(-35.0, -7.0, -11.0));
    let v_b3 = builder::vertex(Point3::new(-35.0, 7.0, -11.0));
    let v_b4 = builder::vertex(Point3::new(-35.0, 7.0, -15.0));
    let v_b5 = builder::vertex(Point3::new(-35.0, 15.0, -15.0));

    // +Y (90°): lower land at Y = +15, 45° bevel to Y = +11, upper terrace at Y = +11
    let v_r1 = builder::vertex(Point3::new(-35.0, 15.0, -3.0));
    let v_r2 = builder::vertex(Point3::new(-35.0, 11.0, 1.0));
    let v_r3 = builder::vertex(Point3::new(-35.0, 11.0, 11.0));

    // +Z (0°): stepped shoulders at Z = +11 flanking central rib at Z = +15
    let v_t1 = builder::vertex(Point3::new(-35.0, 5.0, 11.0));
    let v_t2 = builder::vertex(Point3::new(-35.0, 5.0, 15.0));
    let v_t3 = builder::vertex(Point3::new(-35.0, -5.0, 15.0));
    let v_t4 = builder::vertex(Point3::new(-35.0, -5.0, 11.0));
    let v_t5 = builder::vertex(Point3::new(-35.0, -11.0, 11.0));

    // -Y (270°): smooth convex circular-arc dome ridge peaking at (-35, -15, 0)
    let v_l1 = builder::vertex(Point3::new(-35.0, -11.0, 9.0));
    let v_l2 = builder::vertex(Point3::new(-35.0, -11.0, -9.0));
    let v_l3 = builder::vertex(Point3::new(-35.0, -11.0, -13.0));
    let dome_arc = circle_arc(&v_l1, &v_l2, Point3::new(-35.0, -15.0, 0.0))?;

    let profile_x_neg: Wire = vec![
        builder::line(&v_b0, &v_b1),
        builder::line(&v_b1, &v_b2),
        builder::line(&v_b2, &v_b3),
        builder::line(&v_b3, &v_b4),
        builder::line(&v_b4, &v_b5),
        builder::line(&v_b5, &v_r1),
        builder::line(&v_r1, &v_r2),
        builder::line(&v_r2, &v_r3),
        builder::line(&v_r3, &v_t1),
        builder::line(&v_t1, &v_t2),
        builder::line(&v_t2, &v_t3),
        builder::line(&v_t3, &v_t4),
        builder::line(&v_t4, &v_t5),
        builder::line(&v_t5, &v_l1),
        dome_arc,
        builder::line(&v_l2, &v_l3),
        builder::line(&v_l3, &v_b0),
    ]
    .into();

    let end_face_x_neg = attach_plane(vec![profile_x_neg])?;
    let solid = builder::extrude(&end_face_x_neg, Vector3::new(70.0, 0.0, 0.0));
    serialize_solid_step(solid, "sample_indexed_4sided_bar.step", TIMESTAMP_STANDARD)
}

/// Byte-vector convenience wrapper around [`sample_indexed_4sided_bar_step`].
pub fn sample_indexed_4sided_bar_step_bytes() -> std::result::Result<Vec<u8>, SampleStepError> {
    sample_indexed_4sided_bar_step().map(String::into_bytes)
}

/// Builds a deterministic 2-body ISO 10303-21 STEP assembly (`BodyId(0)` + `BodyId(1)`) for
/// Showcase (`multi-setup-oriented-stock`):
/// - **`BodyId(0)` (Target Housing Block):** `70 × 50 × 20 mm` (`X ∈ [0, 70], Y ∈ [0, 50], Z ∈ [0, 20]`)
///   with a centered `42 × 30 × 8 mm` rectangular pocket (`X ∈ [14, 56], Y ∈ [10, 40], Z_floor = 12`).
/// - **`BodyId(1)` (Companion Spacer):** `22 × 22 × 12 mm` (`X ∈ [86, 108], Y ∈ [14, 36], Z ∈ [0, 12]`)
///   with a central `Ø8 mm × 8 mm` blind bore, deliberately offset along `+X` so `Setup.target_bodies`
///   selection of `[BodyId(0)]` visibly isolates the housing block from the assembly.
pub fn sample_multibody_oriented_part_step() -> std::result::Result<String, SampleStepError> {
    // Body 0: 70 x 50 x 20 mm housing with 42 x 30 x 8 mm pocket on Z = 20 top face
    let b0_base = attach_plane(vec![rect_wire_xy_ccw(0.0, 0.0, 70.0, 50.0, 0.0)])?;
    let mut b0_faces = extrude_into_faces(&b0_base, Vector3::new(0.0, 0.0, 20.0), "body0 block")?;
    let b0_top = b0_faces
        .pop()
        .ok_or_else(|| SampleStepError::Modeling("missing body0 top face".to_string()))?;
    let b0_top_outer = b0_top
        .boundaries()
        .into_iter()
        .next()
        .ok_or_else(|| SampleStepError::Modeling("missing body0 top outer wire".to_string()))?;
    let b0_pkt_mouth = subtract_rect_pocket_cavity(
        &mut b0_faces,
        (14.0, 10.0, 56.0, 40.0),
        12.0,
        8.0,
        Vec::new(),
    )?;
    b0_faces.push(attach_plane(vec![b0_top_outer, b0_pkt_mouth])?);
    let body0 = solid_from_faces(b0_faces, "multibody housing body0")?;

    // Body 1: 22 x 22 x 12 mm companion spacer offset at X in [86, 108]
    let b1_base = attach_plane(vec![rect_wire_xy_ccw(86.0, 14.0, 108.0, 36.0, 0.0)])?;
    let mut b1_faces = extrude_into_faces(&b1_base, Vector3::new(0.0, 0.0, 12.0), "body1 spacer")?;
    let b1_top = b1_faces
        .pop()
        .ok_or_else(|| SampleStepError::Modeling("missing body1 top face".to_string()))?;
    let b1_top_outer = b1_top
        .boundaries()
        .into_iter()
        .next()
        .ok_or_else(|| SampleStepError::Modeling("missing body1 top outer wire".to_string()))?;
    let b1_bore_mouth = subtract_cylindrical_cavity(&mut b1_faces, (97.0, 25.0), 4.0, 4.0, 8.0)?;
    b1_faces.push(attach_plane(vec![b1_top_outer, b1_bore_mouth])?);
    let body1 = solid_from_faces(b1_faces, "multibody spacer body1")?;

    serialize_solids_step(
        &[body0, body1],
        "28-multibody-oriented-block.step",
        TIMESTAMP_STANDARD,
    )
}

/// Byte-vector convenience wrapper around [`sample_multibody_oriented_part_step`].
pub fn sample_multibody_oriented_part_step_bytes() -> std::result::Result<Vec<u8>, SampleStepError>
{
    sample_multibody_oriented_part_step().map(String::into_bytes)
}

/// Builds a deterministic `90 × 65 × 22 mm` prismatic STEP inspection & machining block for
/// Showcase (`reach-measure-bosses`):
/// - Outer `90 × 65 × 16 mm` deck with a `30°` angled reference chamfer corner (`(78, 0) -> (90, 6.928)`)
///   for `Measure (M)` dihedral-angle checks.
/// - Proud central top boss (`30 × 22 × 6 mm`, `X ∈ [28, 58], Y ∈ [22, 44], Z ∈ [16, 22]`) for
///   `Pocket2D` `ClearOutsideSelectedToStock` boss clearing, leaving a generous front planar deck
///   at `Z = 16` for anchoring an associative `SketchAnchor::PlanarFace` 2D sketch.
/// - Main left pocket (`18 × 45 × 7 mm`, `X ∈ [6, 24], Y ∈ [10, 55], Z_floor = 9`) with exact
///   `R1.5 mm` internal corner fillets (`r < R_tool` for `Ø6 mm` roughers, clean for `Ø3 mm`).
/// - Narrow `3.5 mm` side slot (`X ∈ [64, 67.5], Y ∈ [12, 40], depth = 6 mm, Z_floor = 10`)
///   highlighting tight-slot reachability in `Reach / Min-R`.
/// - Deep upper-right pocket (`13 × 16 × 14 mm`, `X ∈ [72, 85], Y ∈ [42, 58], Z_floor = 2`)
///   triggering flute/stickout reach depth analysis.
/// - Twin cylindrical bores (`Ø8 mm` at `(75, 16)` and `Ø10 mm` at `(75, 32)`, `16.0 mm` pitch,
///   depth `10 mm`) for `Measure (M)` bore-to-bore pitch & wall-thickness checks.
pub fn sample_reach_measure_bosses_step() -> std::result::Result<String, SampleStepError> {
    let chamfer_y = 12.0 * 30.0_f64.to_radians().tan(); // 6.928203230275509 mm -> exact 30 deg angle
    let outer_base_wire = closed_polygon_wire(&[
        Point3::new(0.0, 0.0, 0.0),
        Point3::new(78.0, 0.0, 0.0),
        Point3::new(90.0, chamfer_y, 0.0),
        Point3::new(90.0, 65.0, 0.0),
        Point3::new(0.0, 65.0, 0.0),
    ]);
    let base_face = attach_plane(vec![outer_base_wire])?;
    let mut shell_faces =
        extrude_into_faces(&base_face, Vector3::new(0.0, 0.0, 16.0), "reach block base")?;
    let deck_cap = shell_faces
        .pop()
        .ok_or_else(|| SampleStepError::Modeling("missing reach block deck cap".to_string()))?;
    let deck_outer =
        deck_cap.boundaries().into_iter().next().ok_or_else(|| {
            SampleStepError::Modeling("missing reach block deck wire".to_string())
        })?;

    // Proud top central boss: 30 x 22 x 6 mm (Z = 16..22)
    let boss_wire = rect_wire_xy_ccw(28.0, 22.0, 58.0, 44.0, 16.0);
    let boss_footprint_cw = add_proud_boss_from_wire(&mut shell_faces, boss_wire, 6.0)?;

    // Main left pocket with exact R1.5 mm fillets (Z_floor = 9, depth = 7)
    let left_pkt_wire = rounded_rect_wire_xy_ccw(6.0, 10.0, 24.0, 55.0, 1.5, 9.0)?;
    let left_pkt_mouth =
        subtract_wire_pocket_cavity(&mut shell_faces, left_pkt_wire, 7.0, "left R1.5 pocket")?;

    // Narrow 3.5 mm side slot (Z_floor = 9, depth = 7 — matches left pocket floor for single-depth Ø3 cleanup)
    let slot_mouth = subtract_rect_pocket_cavity(
        &mut shell_faces,
        (64.0, 12.0, 67.5, 40.0),
        9.0,
        7.0,
        Vec::new(),
    )?;

    // Deep upper-right pocket (Z_floor = 2, depth = 14)
    let deep_pkt_mouth = subtract_rect_pocket_cavity(
        &mut shell_faces,
        (72.0, 42.0, 85.0, 58.0),
        2.0,
        14.0,
        Vec::new(),
    )?;

    // Twin cylindrical bores: Ø8 mm at (75, 16) and Ø10 mm at (75, 32), depth 10 mm (Z_floor = 6)
    let bore_8_mouth = subtract_cylindrical_cavity(&mut shell_faces, (75.0, 16.0), 4.0, 6.0, 10.0)?;
    let bore_10_mouth =
        subtract_cylindrical_cavity(&mut shell_faces, (75.0, 32.0), 5.0, 6.0, 10.0)?;

    let deck_face = attach_plane(vec![
        deck_outer,
        boss_footprint_cw,
        left_pkt_mouth,
        slot_mouth,
        deep_pkt_mouth,
        bore_8_mouth,
        bore_10_mouth,
    ])?;
    shell_faces.push(deck_face);

    let solid = solid_from_faces(shell_faces, "reach_measure_bosses")?;
    serialize_solid_step(solid, "31-reach-measure-bosses.step", TIMESTAMP_STANDARD)
}

/// Byte-vector convenience wrapper around [`sample_reach_measure_bosses_step`].
pub fn sample_reach_measure_bosses_step_bytes() -> std::result::Result<Vec<u8>, SampleStepError> {
    sample_reach_measure_bosses_step().map(String::into_bytes)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn phase35_step_fixtures_serialize_deterministically() {
        let mb_a = sample_multibody_oriented_part_step().unwrap();
        let mb_b = sample_multibody_oriented_part_step().unwrap();
        assert_eq!(mb_a, mb_b);
        assert!(mb_a.contains("ISO-10303-21;"));
        assert!(
            mb_a.matches("CLOSED_SHELL(").count() >= 2,
            "expected >= 2 CLOSED_SHELL bodies in multibody STEP"
        );

        let rm_a = sample_reach_measure_bosses_step().unwrap();
        let rm_b = sample_reach_measure_bosses_step().unwrap();
        assert_eq!(rm_a, rm_b);
        assert!(rm_a.contains("ISO-10303-21;"));
        assert!(rm_a.contains("CLOSED_SHELL("));
        assert!(rm_a.contains("B_SPLINE_CURVE_WITH_KNOTS("));
    }
}
