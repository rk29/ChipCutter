//! Pure parametric ISO 10303-21 STEP solid builders shared across workspace tests and BDD
//! scenarios (`chip-fixtures`).
//!
//! All `monstertruck-modeling` / `monstertruck-io` B-Rep construction for synthetic test fixtures
//! stays encapsulated inside `chip-fixtures` (keeping `chip-bdd` and other non-CAD crates free of
//! direct `monstertruck-*` dependencies).

use monstertruck_modeling::{Face, Point3, Rad, Solid, Vector3, Wire, builder};

use super::{
    SampleStepError,
    builder::{
        add_proud_boss_from_wire, attach_plane, circle_arc, circle_wire_xy_ccw,
        closed_polygon_wire, extrude_into_faces, rect_wire_xy_ccw, serialize_solid_step,
        solid_from_faces, subtract_cylindrical_cavity, subtract_rect_pocket_cavity,
    },
};

const TIMESTAMP_PARAMETRIC: &str = "2026-11-30T00:00:00";

/// Procedurally builds a manifold ISO 10303-21 STEP solid plate
/// `[0..size_xyz[0]] × [0..size_xyz[1]] × [z_base..z_base+size_xyz[2]]`
/// containing exact cylindrical through-holes `(cx, cy, r)` and stepped cylindrical counterbores
/// `(cx, cy, r_cb, r_pilot, cb_depth)`.
pub fn build_parametric_plate_step(
    file_name: &str,
    size_xyz: [f64; 3],
    z_base: f64,
    through_holes: &[(f64, f64, f64)],
    counterbores: &[(f64, f64, f64, f64, f64)],
    permute_shell_order: bool,
) -> Result<String, SampleStepError> {
    let [lx, ly, lz] = size_xyz;
    let z_top = z_base + lz;

    let outer_wire = rect_wire_xy_ccw(0.0, 0.0, lx, ly, z_base);
    let mut bottom_wires = vec![outer_wire];
    for &(cx, cy, r) in through_holes {
        bottom_wires.push(circle_wire_xy_ccw(cx, cy, z_base, r).inverse());
    }

    // Build stepped through-counterbore plugs separately so `base_solid` only extrudes outer +
    // through-hole walls (zero duplicate faces!), while bottom & top caps share exact half-edges
    // with the pilot and counterbore cavities.
    let mut cb_shell_faces: Vec<Face> = Vec::new();
    let mut cb_bottom_hole_wires: Vec<Wire> = Vec::new();
    let mut cb_top_mouth_wires: Vec<Wire> = Vec::new();

    for &(cx, cy, r_cb, r_pilot, cb_depth) in counterbores {
        let z_floor = z_top - cb_depth;

        // 1. Pilot through-bore cylinder from z_base -> z_floor
        let pilot_wire_bot = circle_wire_xy_ccw(cx, cy, z_base, r_pilot);
        let pilot_bot_cap = attach_plane(vec![pilot_wire_bot])?;
        let mut pilot_faces = extrude_into_faces(
            &pilot_bot_cap,
            Vector3::new(0.0, 0.0, z_floor - z_base),
            "pilot plug",
        )?;
        let pilot_top_cap = pilot_faces
            .pop()
            .ok_or_else(|| SampleStepError::Modeling("empty pilot plug".to_string()))?;
        let pilot_bot_face = pilot_faces.remove(0);

        let pilot_bot_wire = pilot_bot_face
            .boundaries()
            .into_iter()
            .next()
            .ok_or_else(|| SampleStepError::Modeling("missing pilot bottom wire".to_string()))?;
        cb_bottom_hole_wires.push(pilot_bot_wire.inverse());

        let pilot_top_wire = pilot_top_cap
            .boundaries()
            .into_iter()
            .next()
            .ok_or_else(|| SampleStepError::Modeling("missing pilot top wire".to_string()))?;
        for wall in pilot_faces {
            cb_shell_faces.push(wall.inverse());
        }

        // 2. Counterbore annular shelf at z_floor + upper counterbore wall z_floor -> z_top
        let cb_wire_floor = circle_wire_xy_ccw(cx, cy, z_floor, r_cb);
        let cb_annulus = attach_plane(vec![cb_wire_floor, pilot_top_wire.inverse()])?;
        let shared_cb_wire_floor = cb_annulus.boundaries()[0].clone();
        cb_shell_faces.push(cb_annulus);

        let cb_disk = attach_plane(vec![shared_cb_wire_floor])?;
        let mut cb_faces = extrude_into_faces(
            &cb_disk,
            Vector3::new(0.0, 0.0, cb_depth),
            "counterbore plug",
        )?;
        let cb_top_cap = cb_faces
            .pop()
            .ok_or_else(|| SampleStepError::Modeling("empty counterbore plug".to_string()))?;
        for wall in cb_faces.into_iter().skip(1) {
            cb_shell_faces.push(wall.inverse());
        }
        let cb_mouth =
            cb_top_cap.boundaries().into_iter().next().ok_or_else(|| {
                SampleStepError::Modeling("missing counterbore top wire".to_string())
            })?;
        cb_top_mouth_wires.push(cb_mouth.inverse());
    }

    let base_face = attach_plane(bottom_wires)?;
    let mut base_faces =
        extrude_into_faces(&base_face, Vector3::new(0.0, 0.0, lz), "parametric base")?;
    let old_top_face = base_faces
        .pop()
        .ok_or_else(|| SampleStepError::Modeling("empty extruded base shell".to_string()))?;
    let old_bottom_face = base_faces.remove(0);

    let new_bottom_face = if cb_bottom_hole_wires.is_empty() {
        old_bottom_face
    } else {
        let mut bot_wires = old_bottom_face.boundaries();
        bot_wires.extend(cb_bottom_hole_wires);
        attach_plane(bot_wires)?
    };

    let mut top_wires = old_top_face.boundaries();
    top_wires.extend(cb_top_mouth_wires);
    let new_top_face = attach_plane(top_wires)?;

    let mut all_faces = Vec::with_capacity(base_faces.len() + cb_shell_faces.len() + 2);
    if permute_shell_order {
        all_faces.push(new_top_face);
        all_faces.extend(cb_shell_faces);
        all_faces.extend(base_faces.into_iter().rev());
        all_faces.push(new_bottom_face);
    } else {
        all_faces.push(new_bottom_face);
        all_faces.extend(base_faces);
        all_faces.extend(cb_shell_faces);
        all_faces.push(new_top_face);
    }

    let solid = solid_from_faces(all_faces, "parametric plate solid")?;
    serialize_solid_step(solid, file_name, TIMESTAMP_PARAMETRIC)
}

/// Builds a beveled STEP block whose top planar face (`+Z`) and beveled side face meet at
/// `acute_deg`.
pub fn build_beveled_block_step(
    base_x: f64,
    depth_y: f64,
    height_z: f64,
    acute_deg: f64,
) -> Result<String, SampleStepError> {
    let rad = acute_deg.to_radians();
    let bevel_len = 5.0;
    let bevel_run = bevel_len * rad.cos();
    let bevel_drop = bevel_len * rad.sin();

    // Closed pentagon in XZ plane (y = 0), extruded along +Y so top face has normal +Z
    // and beveled face has normal (+sin(rad), 0, +cos(rad)), giving dihedral angle == acute_deg.
    let wire = closed_polygon_wire(&[
        Point3::new(0.0, 0.0, 0.0),
        Point3::new(base_x, 0.0, 0.0),
        Point3::new(base_x, 0.0, height_z - bevel_drop),
        Point3::new(base_x - bevel_run, 0.0, height_z),
        Point3::new(0.0, 0.0, height_z),
    ]);
    let front_face = attach_plane(vec![wire])?;
    let solid: Solid = builder::extrude(&front_face, Vector3::new(0.0, depth_y, 0.0));
    serialize_solid_step(solid, "beveled_block.step", TIMESTAMP_PARAMETRIC)
}

/// Builds a manifold STEP plate `[0..lx] × [0..ly] × [0..lz]` with a centered rectangular pocket
/// inset by `pkt_margin` on all 4 sides to depth `pkt_depth`.
pub fn build_pocketed_plate_step(
    lx: f64,
    ly: f64,
    lz: f64,
    pkt_margin: f64,
    pkt_depth: f64,
) -> Result<String, SampleStepError> {
    let outer_wire = rect_wire_xy_ccw(0.0, 0.0, lx, ly, 0.0);
    let base_face = attach_plane(vec![outer_wire])?;
    let mut shell_faces =
        extrude_into_faces(&base_face, Vector3::new(0.0, 0.0, lz), "pocket plate")?;
    let old_top = shell_faces
        .pop()
        .ok_or_else(|| SampleStepError::Modeling("empty pocket plate shell".to_string()))?;
    let mut top_wires = old_top.boundaries();

    let pkt_mouth = subtract_rect_pocket_cavity(
        &mut shell_faces,
        (pkt_margin, pkt_margin, lx - pkt_margin, ly - pkt_margin),
        lz - pkt_depth,
        pkt_depth,
        Vec::new(),
    )?;
    top_wires.push(pkt_mouth);

    let new_top = attach_plane(top_wires)?;
    shell_faces.push(new_top);

    let solid = solid_from_faces(shell_faces, "pocketed plate")?;
    serialize_solid_step(solid, "bdd_pocketed_plate.step", TIMESTAMP_PARAMETRIC)
}

/// Builds a manifold stepped plate rotated by `tilt_x_deg` around X then `tilt_z_deg` around Z,
/// with a top counterbore cavity so the uncut bottom face is strictly the largest planar face.
pub fn build_tilted_stepped_plate_step(
    size_xyz: [f64; 3],
    tilt_x_deg: f64,
    tilt_z_deg: f64,
) -> Result<String, SampleStepError> {
    let [lx, ly, lz] = size_xyz;
    let outer_wire = rect_wire_xy_ccw(0.0, 0.0, lx, ly, 0.0);

    let cx = 0.5 * lx;
    let cy = 0.5 * ly;
    let r_cb = 8.0_f64.min(0.2 * ly);
    let cb_depth = (0.3 * lz).clamp(2.0, lz - 2.0);
    let z_floor = lz - cb_depth;

    let bottom_face = attach_plane(vec![outer_wire])?;
    let mut all_faces =
        extrude_into_faces(&bottom_face, Vector3::new(0.0, 0.0, lz), "tilted base")?;
    let old_top = all_faces
        .pop()
        .ok_or_else(|| SampleStepError::Modeling("missing top face".to_string()))?;

    let cb_mouth = subtract_cylindrical_cavity(&mut all_faces, (cx, cy), r_cb, z_floor, cb_depth)?;
    let mut top_wires = old_top.into_boundaries();
    top_wires.push(cb_mouth);
    let new_top = attach_plane(top_wires)?;
    all_faces.push(new_top);

    let solid = solid_from_faces(all_faces, "tilted stepped plate")?;
    let solid = builder::rotated(
        &solid,
        Point3::new(0.0, 0.0, 0.0),
        Vector3::unit_x(),
        Rad(tilt_x_deg.to_radians()),
    );
    let solid = builder::rotated(
        &solid,
        Point3::new(0.0, 0.0, 0.0),
        Vector3::unit_z(),
        Rad(tilt_z_deg.to_radians()),
    );

    serialize_solid_step(solid, "tilted_part.step", TIMESTAMP_PARAMETRIC)
}

/// Builds a manifold STEP stepped-boss plate (`base_x × base_y × base_h`) with a centered proud
/// rectangular boss inset by `margin` on all 4 sides rising `boss_h` above `base_h`.
pub fn build_stepped_boss_step_named(
    file_name: &str,
    base_x: f64,
    base_y: f64,
    base_h: f64,
    margin: f64,
    boss_h: f64,
) -> Result<String, SampleStepError> {
    let outer_wire = rect_wire_xy_ccw(0.0, 0.0, base_x, base_y, 0.0);
    let base_face = attach_plane(vec![outer_wire])?;
    let mut shell_faces =
        extrude_into_faces(&base_face, Vector3::new(0.0, 0.0, base_h), "stepped base")?;
    let old_top = shell_faces
        .pop()
        .ok_or_else(|| SampleStepError::Modeling("empty base shell".to_string()))?;
    let mut step_wires = old_top.boundaries();

    let boss_wire = rect_wire_xy_ccw(margin, margin, base_x - margin, base_y - margin, base_h);
    let boss_footprint_cw = add_proud_boss_from_wire(&mut shell_faces, boss_wire, boss_h)?;
    step_wires.push(boss_footprint_cw);

    let step_face = attach_plane(step_wires)?;
    shell_faces.push(step_face);

    let solid = solid_from_faces(shell_faces, "stepped boss solid")?;
    serialize_solid_step(solid, file_name, TIMESTAMP_PARAMETRIC)
}

/// Extrudes a closed CCW planar profile in the `XZ` plane (`profile_xz`) over `Y ∈ [y0, y1]`
/// (`y1 > y0`) into a manifold ISO 10303-21 STEP solid.
pub fn build_extruded_xz_profile_step(
    file_name: &str,
    profile_xz: &[(f64, f64)],
    y0: f64,
    y1: f64,
) -> Result<String, SampleStepError> {
    let pts: Vec<Point3> = profile_xz
        .iter()
        .map(|&(x, z)| Point3::new(x, y0, z))
        .collect();
    let profile_wire = closed_polygon_wire(&pts);
    let front_face = attach_plane(vec![profile_wire.inverse()])?;
    let solid = builder::extrude(&front_face, Vector3::new(0.0, y1 - y0, 0.0));
    serialize_solid_step(solid, file_name, TIMESTAMP_PARAMETRIC)
}

/// Builds STEP UTF-8 bytes for an extruded `40 × 40 × pocket_depth_mm` L-shaped plate containing
/// an internal concave quarter-circle corner fillet of radius `fillet_r_mm` at `(20, 20)`.
pub fn build_filleted_l_plate_step_bytes(
    file_name: &str,
    fillet_r_mm: f64,
    pocket_depth_mm: f64,
) -> Result<Vec<u8>, SampleStepError> {
    let r = fillet_r_mm;
    let inv_sqrt2 = std::f64::consts::FRAC_1_SQRT_2;
    let p0 = builder::vertex(Point3::new(0.0, 0.0, 0.0));
    let p1 = builder::vertex(Point3::new(40.0, 0.0, 0.0));
    let p2 = builder::vertex(Point3::new(40.0, 20.0, 0.0));
    let p3 = builder::vertex(Point3::new(20.0 + r, 20.0, 0.0));
    let p4 = builder::vertex(Point3::new(20.0, 20.0 + r, 0.0));
    let p5 = builder::vertex(Point3::new(20.0, 40.0, 0.0));
    let p6 = builder::vertex(Point3::new(0.0, 40.0, 0.0));

    let arc_mid = Point3::new(
        20.0 + r * (1.0 - inv_sqrt2),
        20.0 + r * (1.0 - inv_sqrt2),
        0.0,
    );
    let fillet_arc = circle_arc(&p3, &p4, arc_mid)?;
    let wire: Wire = vec![
        builder::line(&p0, &p1),
        builder::line(&p1, &p2),
        builder::line(&p2, &p3),
        fillet_arc,
        builder::line(&p4, &p5),
        builder::line(&p5, &p6),
        builder::line(&p6, &p0),
    ]
    .into();
    let bottom_face = attach_plane(vec![wire])?;
    let solid: Solid = builder::extrude(&bottom_face, Vector3::new(0.0, 0.0, pocket_depth_mm));
    serialize_solid_step(solid, file_name, TIMESTAMP_PARAMETRIC).map(String::into_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_valid_step_envelope(text: &str, label: &str) {
        assert!(
            text.contains("ISO-10303-21;") && text.contains("END-ISO-10303-21;"),
            "{label} missing ISO-10303-21 envelope"
        );
        assert!(
            text.contains("MANIFOLD_SOLID_BREP"),
            "{label} missing MANIFOLD_SOLID_BREP"
        );
    }

    #[test]
    fn all_parametric_step_builders_emit_valid_step_solids() {
        let plate = build_parametric_plate_step(
            "plate.step",
            [80.0, 60.0, 12.0],
            0.0,
            &[(20.0, 20.0, 4.0)],
            &[(55.0, 35.0, 6.0, 3.0, 4.0)],
            true,
        )
        .unwrap_or_else(|e| panic!("parametric plate failed: {e}"));
        assert_valid_step_envelope(&plate, "parametric plate");

        let bevel = build_beveled_block_step(40.0, 30.0, 15.0, 35.0)
            .unwrap_or_else(|e| panic!("beveled block failed: {e}"));
        assert_valid_step_envelope(&bevel, "beveled block");

        let pocket = build_pocketed_plate_step(80.0, 60.0, 12.0, 10.0, 5.0)
            .unwrap_or_else(|e| panic!("pocketed plate failed: {e}"));
        assert_valid_step_envelope(&pocket, "pocketed plate");

        let tilted = build_tilted_stepped_plate_step([60.0, 40.0, 12.0], 25.0, 15.0)
            .unwrap_or_else(|e| panic!("tilted stepped plate failed: {e}"));
        assert_valid_step_envelope(&tilted, "tilted stepped plate");

        let boss = build_stepped_boss_step_named("boss.step", 80.0, 60.0, 8.0, 12.0, 6.0)
            .unwrap_or_else(|e| panic!("stepped boss failed: {e}"));
        assert_valid_step_envelope(&boss, "stepped boss");

        let xz = build_extruded_xz_profile_step(
            "step_block.step",
            &[
                (0.0, 0.0),
                (30.0, 0.0),
                (30.0, 10.0),
                (20.0, 10.0),
                (20.0, 20.0),
                (0.0, 20.0),
            ],
            -20.0,
            20.0,
        )
        .unwrap_or_else(|e| panic!("extruded xz profile failed: {e}"));
        assert_valid_step_envelope(&xz, "extruded xz profile");

        let l_bytes = build_filleted_l_plate_step_bytes("filleted_l.step", 5.0, 10.0)
            .unwrap_or_else(|e| panic!("filleted L plate failed: {e}"));
        let l_text = String::from_utf8(l_bytes)
            .unwrap_or_else(|e| panic!("filleted L plate utf-8 failed: {e}"));
        assert_valid_step_envelope(&l_text, "filleted L plate");
    }
}
