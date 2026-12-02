use monstertruck_modeling::*;

use super::SampleStepError;
use super::builder::{
    TIMESTAMP_STANDARD, attach_plane, chamfered_filleted_plate_wire_xy, circle_wire_xy_ccw,
    closed_polygon_wire, extrude_into_faces, rect_wire_xy_ccw, serialize_solid_step,
    solid_from_faces, subtract_annular_pocket_with_island, subtract_cylindrical_cavity,
};

/// Minimal Tutorial 01 (Facing) starter part: plain flat rectangular billet (`100 × 80 × 20 mm`,
/// 6 planar faces, zero holes/pockets/bosses).
pub fn tutorial_facing_billet_step() -> std::result::Result<String, SampleStepError> {
    let outer = rect_wire_xy_ccw(0.0, 0.0, 100.0, 80.0, 0.0);
    let base = attach_plane(vec![outer])?;
    let solid = builder::extrude(&base, Vector3::new(0.0, 0.0, 20.0));
    serialize_solid_step(solid, "01-facing-billet.step", TIMESTAMP_STANDARD)
}

/// Minimal Tutorial 02 (2D Contour & Holding Tabs) starter part: clean flat mounting plate
/// (`100 × 70 × 12 mm`) with one `R10 mm` rounded corner and one `10 × 10 mm` 45° chamfered corner
/// (zero pockets, holes, or bosses).
pub fn tutorial_contour_plate_step() -> std::result::Result<String, SampleStepError> {
    let outer = chamfered_filleted_plate_wire_xy(100.0, 70.0, 1.0)?;
    let base = attach_plane(vec![outer])?;
    let solid = builder::extrude(&base, Vector3::new(0.0, 0.0, 12.0));
    serialize_solid_step(solid, "02-contour-plate.step", TIMESTAMP_STANDARD)
}

/// Minimal Tutorial 03 (2D Pocket) starter part (`100 × 80 × 20 mm`) containing ONLY:
/// - Closed pocket `[12..56] × [16..64]` (`Z = 12..20 mm`) with one raised `Ø14 mm` island boss at `(34, 40)`,
/// - Open-shoulder step shelf `[74..100] × [0..80]` at `Z = 14 mm` (open on 3 air sides).
pub fn tutorial_pocket_block_step() -> std::result::Result<String, SampleStepError> {
    let base_outer_z0 = closed_polygon_wire(&[
        Point3::new(0.0, 0.0, 0.0),
        Point3::new(74.0, 0.0, 0.0),
        Point3::new(100.0, 0.0, 0.0),
        Point3::new(100.0, 80.0, 0.0),
        Point3::new(74.0, 80.0, 0.0),
        Point3::new(0.0, 80.0, 0.0),
    ]);

    let base_face_z0 = attach_plane(vec![base_outer_z0])?;
    let mut shell_faces =
        extrude_into_faces(&base_face_z0, Vector3::new(0.0, 0.0, 14.0), "pocket base")?;

    let old_z14_cap = shell_faces
        .pop()
        .ok_or_else(|| SampleStepError::Modeling("empty z14 shell".to_string()))?;
    let mut z14_wires = old_z14_cap.boundaries();
    let z14_outer: Vec<Edge> = z14_wires.remove(0).into_iter().collect();
    if z14_outer.len() != 6 {
        return Err(SampleStepError::Modeling(format!(
            "expected 6 outer edges on Z=14 cap, got {}",
            z14_outer.len()
        )));
    }
    let v_f74_z14 = z14_outer[0].back().clone();
    let v_b74_z14 = z14_outer[3].back().clone();
    let e_div_z14 = builder::line(&v_f74_z14, &v_b74_z14);

    // Right open-shoulder shelf at Z = 14 mm
    let step_outer_z14: Wire = vec![
        z14_outer[1].clone(),
        z14_outer[2].clone(),
        z14_outer[3].clone(),
        e_div_z14.inverse(),
    ]
    .into();
    shell_faces.push(attach_plane(vec![step_outer_z14])?);

    // Left main block extruded Z = 14 -> 20 mm
    let plateau_wire_z14: Wire = vec![
        z14_outer[0].clone(),
        e_div_z14,
        z14_outer[4].clone(),
        z14_outer[5].clone(),
    ]
    .into();
    let plateau_base_z14 = attach_plane(vec![plateau_wire_z14])?;
    let mut plateau_faces =
        extrude_into_faces(&plateau_base_z14, Vector3::new(0.0, 0.0, 6.0), "plateau")?;
    let plateau_top_z20 = plateau_faces
        .pop()
        .ok_or_else(|| SampleStepError::Modeling("empty plateau shell".to_string()))?;
    shell_faces.extend(plateau_faces.into_iter().skip(1));
    let mut top_z20_wires = plateau_top_z20.boundaries();

    // Closed pocket [12..56] x [16..64] at Z = 12..20 with raised Ø14 mm (R = 7 mm) island at (34, 40)
    let pkt_mouth = subtract_annular_pocket_with_island(
        &mut shell_faces,
        (12.0, 16.0, 56.0, 64.0),
        (34.0, 40.0, 7.0),
        12.0,
        8.0,
    )?;
    top_z20_wires.push(pkt_mouth);

    shell_faces.push(attach_plane(top_z20_wires)?);

    let solid = solid_from_faces(shell_faces, "tutorial pocket block")?;
    serialize_solid_step(solid, "03-pocket-block.step", TIMESTAMP_STANDARD)
}

/// Minimal Tutorial 04 (Drilling & Helical Bore) starter part (`100 × 70 × 16 mm`) containing ONLY:
/// - 4x `Ø6.0 mm` corner mounting through-holes (`Z = 0..16 mm`),
/// - 1x `Ø18.0 mm` central blind counterbore (`Z = 6..16 mm`).
pub fn tutorial_drill_bore_plate_step() -> std::result::Result<String, SampleStepError> {
    let outer_z0 = rect_wire_xy_ccw(0.0, 0.0, 100.0, 70.0, 0.0);

    let hole_centers = [(14.0, 14.0), (86.0, 14.0), (86.0, 56.0), (14.0, 56.0)];
    let mut bottom_wires = vec![outer_z0];
    for (cx, cy) in hole_centers {
        bottom_wires.push(circle_wire_xy_ccw(cx, cy, 0.0, 3.0).inverse());
    }

    let base_face_z0 = attach_plane(bottom_wires)?;
    let mut shell_faces =
        extrude_into_faces(&base_face_z0, Vector3::new(0.0, 0.0, 16.0), "drill plate")?;
    let old_top_z16 = shell_faces
        .pop()
        .ok_or_else(|| SampleStepError::Modeling("empty drill plate shell".to_string()))?;
    let mut top_wires = old_top_z16.boundaries();

    // Central Ø18.0 mm (R = 9.0 mm) blind counterbore at (50, 35), Z = 6..16 mm
    let cb_mouth = subtract_cylindrical_cavity(&mut shell_faces, (50.0, 35.0), 9.0, 6.0, 10.0)?;
    top_wires.push(cb_mouth);

    shell_faces.push(attach_plane(top_wires)?);

    let solid = solid_from_faces(shell_faces, "tutorial drill bore plate")?;
    serialize_solid_step(solid, "04-drill-bore-plate.step", TIMESTAMP_STANDARD)
}

/// Minimal Tutorial 05 (2D Adaptive Clearing & 2.5D Rest Machining) starter part (`100 × 80 × 20 mm`)
/// containing ONLY one deep `10 mm` closed sharp-corner pocket `[14..86] × [14..66]` (`Z = 10..20 mm`)
/// with a raised `Ø16 mm` central boss at `(50, 40)`—ideal for `Ø10 mm` full-depth Adaptive roughing
/// followed by `Ø3 mm` Rest Machining in the 4 sharp corners.
pub fn tutorial_adaptive_pocket_step() -> std::result::Result<String, SampleStepError> {
    let outer_z0 = rect_wire_xy_ccw(0.0, 0.0, 100.0, 80.0, 0.0);
    let base_face_z0 = attach_plane(vec![outer_z0])?;
    let mut shell_faces = extrude_into_faces(
        &base_face_z0,
        Vector3::new(0.0, 0.0, 20.0),
        "adaptive block",
    )?;
    let old_top_z20 = shell_faces
        .pop()
        .ok_or_else(|| SampleStepError::Modeling("empty adaptive block shell".to_string()))?;
    let mut top_wires = old_top_z20.boundaries();

    // Closed sharp-corner pocket [14..86] x [14..66] at Z = 10..20 with raised Ø16 mm (R = 8 mm) island at (50, 40)
    let pkt_mouth = subtract_annular_pocket_with_island(
        &mut shell_faces,
        (14.0, 14.0, 86.0, 66.0),
        (50.0, 40.0, 8.0),
        10.0,
        10.0,
    )?;
    top_wires.push(pkt_mouth);

    shell_faces.push(attach_plane(top_wires)?);

    let solid = solid_from_faces(shell_faces, "tutorial adaptive pocket")?;
    serialize_solid_step(solid, "05-adaptive-pocket.step", TIMESTAMP_STANDARD)
}

/// Minimal Tutorial 06 (Edge Chamfering & 2D Curve Trace / Engraving) starter part (`100 × 70 × 18 mm`)
/// with pre-squared `Z = 18 mm` top surface containing ONLY:
/// - A modeled `45° × 1.5 mm` sloped bevel face along the front top edge (`Y = 0..1.5`, `Z = 16.5..18`),
/// - A crisp sharp `90°` unmodeled back top edge (`Y = 70, Z = 18`) for sharp-edge deburring, and
/// - A clean flat `Z = 18 mm` top face ready for associative single-line Hershey text engraving.
pub fn tutorial_chamfer_engrave_block_step() -> std::result::Result<String, SampleStepError> {
    // Extrude the YZ cross-section (a 70 × 18 mm rectangle with its top-front corner beveled 45° × 1.5 mm)
    // along +X from X = 0 to X = 100!
    let profile_x0 = closed_polygon_wire(&[
        Point3::new(0.0, 0.0, 0.0),
        Point3::new(0.0, 0.0, 16.5),
        Point3::new(0.0, 1.5, 18.0),
        Point3::new(0.0, 70.0, 18.0),
        Point3::new(0.0, 70.0, 0.0),
    ]);
    // In `monstertruck`, `profile_x0` above is CW viewed from +X (normal -X); inverting it gives
    // normal (+1, 0, 0) aligned with the (+100, 0, 0) extrusion vector so all solid normals point outward!
    let end_face_x0 = attach_plane(vec![profile_x0.inverse()])?;
    let solid = builder::extrude(&end_face_x0, Vector3::new(100.0, 0.0, 0.0));
    serialize_solid_step(solid, "06-chamfer-engrave-block.step", TIMESTAMP_STANDARD)
}

/// Minimal Tutorial 11 (**Indexed `3+1` Multi-Face Milling**) prismatic STEP part aligned along
/// WCS `X` (`70 × 32 × 32 mm`, `X ∈ [-35, +35]`, `Y ∈ [-16, +16]`, `Z ∈ [-16, +16]`) containing:
/// - **4 cardinal planar faces**: `+Z` (`0°`), `+Y` (`90°`), `-Z` (`180°`), and `-Y` (`270°`), and
/// - **1 generous `45°` beveled mounting facet** along the `(+Y, +Z)` corner (`Y + Z = 22`,
///   `14.14 × 70 mm`, outward normal `(0, +1/√2, +1/√2)` -> exact `45.0°` `A`-axis index angle),
///
/// allowing machinists to click any planar face in 3D and click **Align to Selected 3D Face** to
/// compute exact `0°`, `45°`, `90°`, `180°`, and `270°` rotary index angles in a single chucking.
pub fn tutorial_indexed_4side_block_step() -> std::result::Result<String, SampleStepError> {
    // YZ cross-section at X = -35 mm oriented CCW viewed from +X (normal +X, aligned with +70 X extrusion):
    //   (-16, -16) -> (+16, -16) -> (+16, +6) -> [45° bevel] (+6, +16) -> (-16, +16) -> (-16, -16)
    let profile_x_neg = closed_polygon_wire(&[
        Point3::new(-35.0, -16.0, -16.0),
        Point3::new(-35.0, 16.0, -16.0),
        Point3::new(-35.0, 16.0, 6.0),
        Point3::new(-35.0, 6.0, 16.0),
        Point3::new(-35.0, -16.0, 16.0),
    ]);
    let end_face_x_neg = attach_plane(vec![profile_x_neg])?;
    let solid = builder::extrude(&end_face_x_neg, Vector3::new(70.0, 0.0, 0.0));
    serialize_solid_step(solid, "11-indexed-multiface-block.step", TIMESTAMP_STANDARD)
}
