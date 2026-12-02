use monstertruck_modeling::*;

use super::SampleStepError;
use super::builder::{
    TIMESTAMP_PRISMATIC, TIMESTAMP_REVISION, TIMESTAMP_STANDARD, add_proud_boss_from_wire,
    attach_plane, chamfered_filleted_plate_wire_xy, circle_arc, circle_wire_xy_ccw,
    circle_wire_xy_ccw_scaled, extrude_into_faces, rect_wire_xy_ccw, serialize_solid_step,
    solid_from_faces, subtract_annular_pocket_with_island, subtract_cylindrical_cavity,
    subtract_rect_pocket_cavity,
};

/// Builds a deterministic CNC-style prismatic mounting plate (`80 × 60 × 16 mm`) with:
/// - A `45°` corner chamfer (`10 mm × 10 mm`),
/// - An outer corner fillet radius (`R = 10 mm`),
/// - Two through cylindrical mounting & bearing bores (`Ø 16 mm` and `Ø 8 mm`),
///
/// and serializes it as a standards-compliant ISO 10303-21 STEP file!
pub fn sample_machined_plate_step() -> std::result::Result<String, SampleStepError> {
    build_plate_step_with_scale(1.0, false)
}

/// Builds the exact same part authored in Imperial inches (`CONVERSION_BASED_UNIT('INCH'...)`)
/// for unit-normalization regression testing.
pub fn sample_machined_plate_step_inches() -> std::result::Result<String, SampleStepError> {
    build_plate_step_with_scale(1.0 / 25.4, true)
}

fn build_plate_step_with_scale(
    s: f64,
    rewrite_header_to_inch: bool,
) -> std::result::Result<String, SampleStepError> {
    // Outer XY profile (CCW) on Z = 0:
    // (0, 0) -> (70, 0) -> [45° chamfer] (80, 10) -> (80, 60) -> (10, 60)
    // -> [R10 convex corner arc centered at (10, 50) passing through (10 - 10/sqrt(2), 50 + 10/sqrt(2))]
    // -> (0, 50) -> (0, 0)
    let outer_wire = chamfered_filleted_plate_wire_xy(80.0, 60.0, s)?;

    // Inner bore #1: Ø16 mm bearing hole centered at (28, 30) (CW orientation for inner hole wire)
    let bore1_ccw = circle_wire_xy_ccw_scaled(28.0, 30.0, 0.0, 8.0, s);

    // Inner bore #2: Ø8 mm mounting hole centered at (60, 42)
    let bore2_ccw = circle_wire_xy_ccw_scaled(60.0, 42.0, 0.0, 4.0, s);

    let bottom_face = attach_plane(vec![outer_wire, bore1_ccw.inverse(), bore2_ccw.inverse()])?;
    let plate_solid = builder::extrude(&bottom_face, Vector3::new(0.0, 0.0, 16.0 * s));

    let mut step_text = serialize_solid_step(
        plate_solid,
        "sample_machined_plate.step",
        TIMESTAMP_PRISMATIC,
    )?;

    if rewrite_header_to_inch {
        step_text = step_text.replace(
            "#12 = ( LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.) );",
            "#12 = ( CONVERSION_BASED_UNIT('INCH', #1200) LENGTH_UNIT() NAMED_UNIT(#1201) );\n#1200 = LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE(25.4), #1202);\n#1201 = DIMENSIONAL_EXPONENTS(1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);\n#1202 = ( LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.) );",
        );
    }

    Ok(step_text)
}

/// Builds a rich multi-feature prismatic bracket (`90 × 70 × 20 mm`) for Milestone 2+ testing:
/// - Outer `90 × 70 × 20 mm` body with a `45°` chamfer (`10 × 10 mm`) and `R10` corner fillet,
/// - **4x `Ø6.0 mm` (`R = 3.0 mm`) mounting through-holes** (`Z = 0..20 mm`),
/// - **2x coplanar recessed pockets** whose floors sit at `Z = 12.0 mm` (`8 mm` deep from `Z = 20 mm`),
/// - **1x `Ø10.0 mm` (`R = 5.0 mm`) blind cylindrical bore** inside Pocket 1 (`Z = 5.0..12.0 mm`),
/// - Optional `tilted = true` rigid `30°` X-tilt + `25°` Z-rotation so WCS alignment and tight
///   oriented bounding-box math are exercised on non-axis-aligned STEP geometry.
pub fn sample_multi_feature_bracket_step(
    tilted: bool,
) -> std::result::Result<String, SampleStepError> {
    // 1. Outer base profile (CCW on Z = 0): 90 x 70 mm with chamfer + R10 fillet
    let outer_wire = chamfered_filleted_plate_wire_xy(90.0, 70.0, 1.0)?;

    // 4x Ø6.0 mm (R = 3.0 mm) through-holes
    let hole_centers = [(12.0, 12.0), (76.0, 16.0), (78.0, 58.0), (14.0, 56.0)];
    let mut bottom_wires = vec![outer_wire];
    for (cx, cy) in hole_centers {
        bottom_wires.push(circle_wire_xy_ccw(cx, cy, 0.0, 3.0).inverse());
    }

    let base_face_z0 = attach_plane(bottom_wires)?;
    let mut shell_faces =
        extrude_into_faces(&base_face_z0, Vector3::new(0.0, 0.0, 20.0), "extruded")?;

    // Pop top Z=20 cap to punch recessed cavities: Pocket A ([24..52] x [18..52]) and Pocket B ([58..72] x [24..46]).
    let old_top_face = shell_faces
        .pop()
        .ok_or_else(|| SampleStepError::Modeling("empty shell".to_string()))?;
    let mut top_wires: Vec<Wire> = old_top_face.boundaries();

    // Blind bore inside Pocket A: Ø10.0 mm (R = 5.0 mm) centered at (38, 35) from Z = 5.0 up to Z = 12.0
    let blind_hole_z12 =
        subtract_cylindrical_cavity(&mut shell_faces, (38.0, 35.0), 5.0, 5.0, 7.0)?;

    // Pocket A at Z = 12.0..20.0 (with inner blind bore hole on its Z=12 floor)
    let pkt_a_mouth = subtract_rect_pocket_cavity(
        &mut shell_faces,
        (24.0, 18.0, 52.0, 52.0),
        12.0,
        8.0,
        vec![blind_hole_z12],
    )?;
    top_wires.push(pkt_a_mouth);

    // Pocket B at Z = 12.0..20.0 (coplanar floor at Z = 12.0)
    let pkt_b_mouth = subtract_rect_pocket_cavity(
        &mut shell_faces,
        (58.0, 24.0, 72.0, 46.0),
        12.0,
        8.0,
        Vec::new(),
    )?;
    top_wires.push(pkt_b_mouth);

    // Attach new top Z=20 face with all 4 through-holes + both pocket openings
    shell_faces.push(attach_plane(top_wires)?);

    let mut solid = solid_from_faces(shell_faces, "bracket solid")?;

    if tilted {
        solid = builder::rotated(
            &solid,
            Point3::new(0.0, 0.0, 0.0),
            Vector3::unit_x(),
            Rad(30.0_f64.to_radians()),
        );
        solid = builder::rotated(
            &solid,
            Point3::new(0.0, 0.0, 0.0),
            Vector3::unit_z(),
            Rad(25.0_f64.to_radians()),
        );
    }

    let file_name = if tilted {
        "sample_multi_feature_tilted.step"
    } else {
        "sample_multi_feature_bracket.step"
    };
    serialize_solid_step(solid, file_name, TIMESTAMP_PRISMATIC)
}

/// Builds a comprehensive Milestone 3 CAM verification block (`100 × 80 × 22 mm` max envelope):
/// - Base slab `[0..100] × [0..80]` (`Z = 0..14 mm`) with `R10` corner fillet,
/// - **Open-edge shoulder/step shelf** `[76..100] × [0..80]` at `Z = 14 mm` (open on 3 air edges,
///   bounded on `-X` by a `6 mm` vertical step wall rising to the `Z = 20 mm` main plateau),
/// - **4x `Ø6.0 mm` (`R = 3.0 mm`) mounting through-holes** (`Z = 0..14 mm`) on the right step shelf,
/// - **Closed pocket** `[12..46] × [16..64]` (`Z = 12..20 mm`) containing a **raised `Ø10.0 mm`
///   (`R = 5.0 mm`) central cylindrical island boss** at `(29, 40)` (`Z = 12..20 mm`),
/// - **Wide blind counterbore** `Ø18.0 mm` (`R = 9.0 mm`) at `(60, 22)` (`Z = 10..20 mm`),
/// - **Modeled `45° × 2.0 mm` beveled boss pad** `[50..70] × [44..72]` rising from `Z = 20 mm` to
///   `[52..68] × [46..70]` at `Z = 22 mm` with exact `45°` sloped planar chamfer walls.
pub fn sample_cam_torture_block_step() -> std::result::Result<String, SampleStepError> {
    // 1. Base Z = 0 outer wire with split vertices at X = 76 so the Z = 14 step and Z = 20 plateau
    //    share exact topological vertices and edges!
    let v0 = builder::vertex(Point3::new(0.0, 0.0, 0.0));
    let v_f76 = builder::vertex(Point3::new(76.0, 0.0, 0.0));
    let v1 = builder::vertex(Point3::new(100.0, 0.0, 0.0));
    let v2 = builder::vertex(Point3::new(100.0, 80.0, 0.0));
    let v_b76 = builder::vertex(Point3::new(76.0, 80.0, 0.0));
    let v3 = builder::vertex(Point3::new(10.0, 80.0, 0.0));
    let v4 = builder::vertex(Point3::new(0.0, 70.0, 0.0));

    let inv_sqrt2 = std::f64::consts::FRAC_1_SQRT_2;
    let fillet_mid = Point3::new(10.0 - 10.0 * inv_sqrt2, 70.0 + 10.0 * inv_sqrt2, 0.0);
    let fillet_edge = circle_arc(&v3, &v4, fillet_mid)?;

    let base_outer_z0: Wire = vec![
        builder::line(&v0, &v_f76), // [0] front-left (0..76, 0)
        builder::line(&v_f76, &v1), // [1] front-right step (76..100, 0)
        builder::line(&v1, &v2),    // [2] right step (100, 0..80)
        builder::line(&v2, &v_b76), // [3] back-right step (100..76, 80)
        builder::line(&v_b76, &v3), // [4] back-left (76..10, 80)
        fillet_edge,                // [5] R10 fillet (10,80 -> 0,70)
        builder::line(&v4, &v0),    // [6] left (0, 70..0)
    ]
    .into();

    // 4x Ø6.0 mm (R = 3.0 mm) through-holes on the right step shelf (X = 88)
    let step_holes = [(88.0, 14.0), (88.0, 32.0), (88.0, 48.0), (88.0, 66.0)];
    let mut base_wires_z0 = vec![base_outer_z0];
    for (cx, cy) in step_holes {
        base_wires_z0.push(circle_wire_xy_ccw(cx, cy, 0.0, 3.0).inverse());
    }

    let base_face_z0 = attach_plane(base_wires_z0)?;
    let mut shell_faces =
        extrude_into_faces(&base_face_z0, Vector3::new(0.0, 0.0, 14.0), "base z14")?;

    // Pop Z = 14 top cap and split along X = 76 into:
    //  (a) Right open-step floor face at Z = 14 ([76..100] x [0..80] with the 4 through-hole mouths)
    //  (b) Left plateau base wire ([0..76] x [0..80]) extruded up from Z = 14 -> Z = 20!
    let old_z14_cap = shell_faces
        .pop()
        .ok_or_else(|| SampleStepError::Modeling("empty z14 shell".to_string()))?;
    let mut z14_wires = old_z14_cap.boundaries();
    let z14_outer: Vec<Edge> = z14_wires.remove(0).into_iter().collect();
    if z14_outer.len() != 7 {
        return Err(SampleStepError::Modeling(format!(
            "expected 7 outer edges on Z=14 cap, got {}",
            z14_outer.len()
        )));
    }
    let v_f76_z14 = z14_outer[0].back().clone();
    let v_b76_z14 = z14_outer[3].back().clone();
    let e_div_z14 = builder::line(&v_f76_z14, &v_b76_z14);

    // (a) Right open-edge step shelf at Z = 14
    let step_outer_wire_z14: Wire = vec![
        z14_outer[1].clone(),
        z14_outer[2].clone(),
        z14_outer[3].clone(),
        e_div_z14.inverse(),
    ]
    .into();
    let mut step_wires_z14 = vec![step_outer_wire_z14];
    step_wires_z14.extend(z14_wires); // the 4 through-hole inner wires at Z = 14
    shell_faces.push(attach_plane(step_wires_z14)?);

    // (b) Extrude Left plateau ([0..76] x [0..80]) from Z = 14 -> Z = 20
    let plateau_wire_z14: Wire = vec![
        z14_outer[0].clone(),
        e_div_z14,
        z14_outer[4].clone(),
        z14_outer[5].clone(),
        z14_outer[6].clone(),
    ]
    .into();
    let plateau_base_z14 = attach_plane(vec![plateau_wire_z14])?;
    let mut plateau_faces =
        extrude_into_faces(&plateau_base_z14, Vector3::new(0.0, 0.0, 6.0), "plateau")?;
    let plateau_top_z20 = plateau_faces
        .pop()
        .ok_or_else(|| SampleStepError::Modeling("empty plateau shell".to_string()))?;
    // Skip `plateau_faces[0]` (its internal Z=14 bottom cap) and add its 5 vertical walls (including the X=76 step wall!)
    shell_faces.extend(plateau_faces.into_iter().skip(1));
    let mut top_z20_wires = plateau_top_z20.boundaries();

    // 2. Closed Pocket [12..46] x [16..64] at Z = 12..20 with Raised Ø10 mm (R = 5) Island Boss at (29, 40)
    let pkt_mouth = subtract_annular_pocket_with_island(
        &mut shell_faces,
        (12.0, 16.0, 46.0, 64.0),
        (29.0, 40.0, 5.0),
        12.0,
        8.0,
    )?;
    top_z20_wires.push(pkt_mouth);

    // 3. Wide Blind Counterbore Ø18.0 mm (R = 9.0 mm) at (60, 22), Z = 10..20
    let cb_mouth = subtract_cylindrical_cavity(&mut shell_faces, (60.0, 22.0), 9.0, 10.0, 10.0)?;
    top_z20_wires.push(cb_mouth);

    // 4. Modeled 45° x 2.0 mm Beveled Boss Pad:
    //    Base [50..70] x [44..72] at Z = 20 -> Top [52..68] x [46..70] at Z = 22
    let b0 = builder::vertex(Point3::new(50.0, 44.0, 20.0));
    let b1 = builder::vertex(Point3::new(70.0, 44.0, 20.0));
    let b2 = builder::vertex(Point3::new(70.0, 72.0, 20.0));
    let b3 = builder::vertex(Point3::new(50.0, 72.0, 20.0));

    let t0 = builder::vertex(Point3::new(52.0, 46.0, 22.0));
    let t1 = builder::vertex(Point3::new(68.0, 46.0, 22.0));
    let t2 = builder::vertex(Point3::new(68.0, 70.0, 22.0));
    let t3 = builder::vertex(Point3::new(52.0, 70.0, 22.0));

    let eb0 = builder::line(&b0, &b1);
    let eb1 = builder::line(&b1, &b2);
    let eb2 = builder::line(&b2, &b3);
    let eb3 = builder::line(&b3, &b0);

    let et0 = builder::line(&t0, &t1);
    let et1 = builder::line(&t1, &t2);
    let et2 = builder::line(&t2, &t3);
    let et3 = builder::line(&t3, &t0);

    let ed0 = builder::line(&b0, &t0);
    let ed1 = builder::line(&b1, &t1);
    let ed2 = builder::line(&b2, &t2);
    let ed3 = builder::line(&b3, &t3);

    // 4 planar 45° chamfer side faces (CCW from outside -> outward normals tilted 45° up!)
    let chamf_front = attach_plane(vec![
        vec![eb0.clone(), ed1.clone(), et0.inverse(), ed0.inverse()].into(),
    ])?;
    let chamf_right = attach_plane(vec![
        vec![eb1.clone(), ed2.clone(), et1.inverse(), ed1.inverse()].into(),
    ])?;
    let chamf_back = attach_plane(vec![
        vec![eb2.clone(), ed3.clone(), et2.inverse(), ed2.inverse()].into(),
    ])?;
    let chamf_left = attach_plane(vec![
        vec![eb3.clone(), ed0.clone(), et3.inverse(), ed3.inverse()].into(),
    ])?;
    let boss_top_z22 = attach_plane(vec![vec![et0, et1, et2, et3].into()])?;

    shell_faces.push(chamf_front);
    shell_faces.push(chamf_right);
    shell_faces.push(chamf_back);
    shell_faces.push(chamf_left);
    shell_faces.push(boss_top_z22);

    let boss_footprint_ccw: Wire = vec![eb0, eb1, eb2, eb3].into();
    top_z20_wires.push(boss_footprint_ccw.inverse());

    // Finalize main plateau Z = 20 top face
    shell_faces.push(attach_plane(top_z20_wires)?);

    let solid = solid_from_faces(shell_faces, "torture block")?;
    serialize_solid_step(solid, "sample_cam_torture_block.step", TIMESTAMP_PRISMATIC)
}

/// Builds a `"v1 -> v2"` revised STEP pair (`09-persistence-cli.md` §2 & `02-cad-selection.md` §CAD Reload)
/// specifically designed to verify `GeometricSignature` associative re-matching:
/// - **v1 (`90 × 70 × 20 mm`):**
///   - Blind rectangular pocket `[14..46] × [16..54]` at `Z = 12.0 mm`
///   - `Ø14.0 mm` (`R = 7.0 mm`) precision bore through-hole at `(68.0, 24.0)`
///   - `2x Ø6.0 mm` (`R = 3.0 mm`) mounting through-holes at `(68.0, 48.0)` and `(68.0, 60.0)`
/// - **v2 (`92 × 70 × 20 mm`, permuted face/edge topology order):**
///   - Pocket resized & deepened to `[12..48] × [15..55]` at `Z = 11.0 mm`
///   - `Ø14.0 mm` bore shifted to `(71.0, 26.0)`
///   - First `Ø6.0 mm` mounting hole shifted to `(70.0, 47.0)`
///   - Second `Ø6.0 mm` mounting hole at `(68.0, 60.0)` **deleted** (triggers `NeedsRepick`!)
pub fn sample_revised_part_pair_step() -> std::result::Result<(String, String), SampleStepError> {
    let v1 = build_revision_block_step(
        "revision_v1.step",
        90.0,
        (14.0, 16.0, 46.0, 54.0, 12.0),
        &[(68.0, 24.0, 7.0), (68.0, 48.0, 3.0), (68.0, 60.0, 3.0)],
        false,
    )?;
    let v2 = build_revision_block_step(
        "revision_v2.step",
        92.0,
        (12.0, 15.0, 48.0, 55.0, 11.0),
        &[(71.0, 26.0, 7.0), (70.0, 47.0, 3.0)],
        true,
    )?;
    Ok((v1, v2))
}

/// Builds a revised STEP variant where `v1`'s single `Ø14.0 mm` bore at `(68.0, 24.0)` is replaced
/// by two symmetric twin `Ø14.0 mm` bores equidistant at `(68.0, 16.0)` and `(68.0, 32.0)` to test
/// deterministic ambiguity detection (`RematchOutcome::Ambiguous`).
pub fn sample_ambiguous_twin_hole_step() -> std::result::Result<String, SampleStepError> {
    build_revision_block_step(
        "revision_ambiguous_twins.step",
        90.0,
        (14.0, 16.0, 46.0, 54.0, 12.0),
        &[
            (68.0, 16.0, 7.0),
            (68.0, 32.0, 7.0),
            (68.0, 48.0, 3.0),
            (68.0, 60.0, 3.0),
        ],
        true,
    )
}

fn build_revision_block_step(
    file_name: &str,
    width_x: f64,
    pocket_x0_y0_x1_y1_z: (f64, f64, f64, f64, f64),
    through_holes_xyr: &[(f64, f64, f64)],
    permute_shell_order: bool,
) -> std::result::Result<String, SampleStepError> {
    let outer_wire = chamfered_filleted_plate_wire_xy(width_x, 70.0, 1.0)?;

    let mut bottom_wires = vec![outer_wire];
    for &(cx, cy, r) in through_holes_xyr {
        bottom_wires.push(circle_wire_xy_ccw(cx, cy, 0.0, r).inverse());
    }

    let base_face_z0 = attach_plane(bottom_wires)?;
    let mut base_faces =
        extrude_into_faces(&base_face_z0, Vector3::new(0.0, 0.0, 20.0), "extruded")?;

    let old_top_face = base_faces
        .pop()
        .ok_or_else(|| SampleStepError::Modeling("empty shell".to_string()))?;
    let mut top_wires: Vec<Wire> = old_top_face.boundaries();

    let (px0, py0, px1, py1, pz) = pocket_x0_y0_x1_y1_z;
    let mut pkt_cavity_faces = Vec::new();
    let pkt_mouth = subtract_rect_pocket_cavity(
        &mut pkt_cavity_faces,
        (px0, py0, px1, py1),
        pz,
        20.0 - pz,
        Vec::new(),
    )?;
    top_wires.push(pkt_mouth);

    let new_top_face = attach_plane(top_wires)?;

    let mut all_faces: Vec<Face> = Vec::new();
    if permute_shell_order {
        // Deliberately emit pocket cavity faces & top face BEFORE base walls so every FaceId/LoopId/EdgeId shifts!
        all_faces.push(new_top_face);
        all_faces.extend(pkt_cavity_faces);
        all_faces.extend(base_faces);
    } else {
        all_faces.extend(base_faces);
        all_faces.extend(pkt_cavity_faces);
        all_faces.push(new_top_face);
    }

    let solid = solid_from_faces(all_faces, "revision block")?;
    serialize_solid_step(solid, file_name, TIMESTAMP_REVISION)
}

/// Builds the deterministic Milestone 47 **Threaded Manifold Block** STEP fixture (`80 × 60 × 20 mm`):
/// - `80 × 60 × 12 mm` aluminum manifold base (`Z = 0.0 .. 12.0 mm`),
/// - **2× `Ø6.80 mm` (`R = 3.40 mm`) through pilot holes** at `(16.0, 18.0)` and `(16.0, 42.0)`
///   matching the ISO `M8 × 1.25` recommended tap-drill diameter,
/// - **2× `Ø5.11 mm` (`R = 2.555 mm`) through pilot holes** at `(36.0, 18.0)` and `(36.0, 42.0)`
///   matching the Unified `1/4-20 UNC` (`#7`, `0.2010 in`) recommended tap-drill diameter,
/// - **1× proud `Ø12.0 mm` (`R = 6.0 mm`) circular boss** at `(60.0, 30.0)` rising from `Z = 12.0 mm`
///   to `Z = 20.0 mm` (`8.0 mm` proud height) for external `M12 × 1.75` thread milling.
pub fn sample_threaded_manifold_step() -> std::result::Result<String, SampleStepError> {
    let outer_wire = rect_wire_xy_ccw(0.0, 0.0, 80.0, 60.0, 0.0);

    // 2× Ø6.80 mm (M8 x 1.25 pilot) + 2× Ø5.11 mm (1/4-20 UNC pilot) through-holes
    let pilot_holes: [(f64, f64, f64); 4] = [
        (16.0, 18.0, 3.40),
        (16.0, 42.0, 3.40),
        (36.0, 18.0, 2.555),
        (36.0, 42.0, 2.555),
    ];
    let mut bottom_wires = vec![outer_wire];
    for (cx, cy, r) in pilot_holes {
        bottom_wires.push(circle_wire_xy_ccw(cx, cy, 0.0, r).inverse());
    }

    let base_face_z0 = attach_plane(bottom_wires)?;
    let mut shell_faces =
        extrude_into_faces(&base_face_z0, Vector3::new(0.0, 0.0, 12.0), "manifold base")?;

    // Pop Z = 12.0 deck cap so we can punch the shared Ø12.0 mm boss footprint wire into it
    let old_deck_z12 = shell_faces
        .pop()
        .ok_or_else(|| SampleStepError::Modeling("empty manifold base shell".to_string()))?;
    let mut deck_wires: Vec<Wire> = old_deck_z12.boundaries();

    // Proud Ø12.0 mm (R = 6.0 mm) circular boss at (60.0, 30.0) rising Z = 12.0 -> 20.0 mm
    let boss_wire_z12_ccw = circle_wire_xy_ccw(60.0, 30.0, 12.0, 6.0);
    let boss_footprint_cw = add_proud_boss_from_wire(&mut shell_faces, boss_wire_z12_ccw, 8.0)?;
    deck_wires.push(boss_footprint_cw);

    shell_faces.push(attach_plane(deck_wires)?);

    let solid = solid_from_faces(shell_faces, "threaded manifold")?;
    serialize_solid_step(solid, "18-threaded-manifold.step", TIMESTAMP_STANDARD)
}

/// Builds a watertight `100 × 70 × 18 mm` machined aluminum plate STEP solid for Phase 23
/// (`keepout-clamps`) featuring:
/// - **Outer flange (`100 × 70 × 10 mm`, `Z = 0..10 mm`)** with four `R = 8 mm` filleted corners
///   for smooth `G2`/`G3` outer contouring while two toe clamps overhang the `-X` and `+X` edges,
/// - **Raised central rectangular boss (`30 × 26 × 8 mm`, `X ∈ [35, 65]`, `Y ∈ [22, 48]`,
///   `Z = 10..18 mm`)** protected by a 2D keep-out sketch bundled into a shared Avoid region.
pub fn sample_keepout_clamp_plate_step() -> std::result::Result<String, SampleStepError> {
    let r = 8.0_f64;
    let d = r * std::f64::consts::FRAC_1_SQRT_2;

    // 1. Outer 100 x 70 mm flange profile with 4x R8 rounded corners (CCW on Z = 0)
    let v0 = builder::vertex(Point3::new(r, 0.0, 0.0));
    let v1 = builder::vertex(Point3::new(100.0 - r, 0.0, 0.0));
    let v2 = builder::vertex(Point3::new(100.0, r, 0.0));
    let v3 = builder::vertex(Point3::new(100.0, 70.0 - r, 0.0));
    let v4 = builder::vertex(Point3::new(100.0 - r, 70.0, 0.0));
    let v5 = builder::vertex(Point3::new(r, 70.0, 0.0));
    let v6 = builder::vertex(Point3::new(0.0, 70.0 - r, 0.0));
    let v7 = builder::vertex(Point3::new(0.0, r, 0.0));

    let arc_br = circle_arc(&v1, &v2, Point3::new(100.0 - r + d, r - d, 0.0))?;
    let arc_tr = circle_arc(&v3, &v4, Point3::new(100.0 - r + d, 70.0 - r + d, 0.0))?;
    let arc_tl = circle_arc(&v5, &v6, Point3::new(r - d, 70.0 - r + d, 0.0))?;
    let arc_bl = circle_arc(&v7, &v0, Point3::new(r - d, r - d, 0.0))?;

    let outer_wire: Wire = vec![
        builder::line(&v0, &v1),
        arc_br,
        builder::line(&v2, &v3),
        arc_tr,
        builder::line(&v4, &v5),
        arc_tl,
        builder::line(&v6, &v7),
        arc_bl,
    ]
    .into();

    let base_face_z0 = attach_plane(vec![outer_wire])?;
    let mut shell_faces = extrude_into_faces(
        &base_face_z0,
        Vector3::new(0.0, 0.0, 10.0),
        "clamp plate base",
    )?;

    let old_deck_z10 = shell_faces
        .pop()
        .ok_or_else(|| SampleStepError::Modeling("empty clamp plate base shell".to_string()))?;
    let mut deck_wires: Vec<Wire> = old_deck_z10.boundaries();

    // 2. Raised central rectangular boss (X ∈ [35, 65], Y ∈ [22, 48], Z = 10..18 mm)
    let boss_wire_z10_ccw = rect_wire_xy_ccw(35.0, 22.0, 65.0, 48.0, 10.0);
    let boss_footprint_cw = add_proud_boss_from_wire(&mut shell_faces, boss_wire_z10_ccw, 8.0)?;
    deck_wires.push(boss_footprint_cw);

    shell_faces.push(attach_plane(deck_wires)?);

    let solid = solid_from_faces(shell_faces, "clamp plate solid")?;
    serialize_solid_step(solid, "sample_keepout_clamp_plate.step", TIMESTAMP_STANDARD)
}

/// Byte-vector convenience wrapper around [`sample_keepout_clamp_plate_step`].
pub fn sample_keepout_clamp_plate_step_bytes() -> std::result::Result<Vec<u8>, SampleStepError> {
    sample_keepout_clamp_plate_step().map(String::into_bytes)
}
