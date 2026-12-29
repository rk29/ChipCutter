use monstertruck_modeling::*;

use super::SampleStepError;
use super::builder::{
    TIMESTAMP_STANDARD, attach_plane, closed_polygon_wire, extrude_into_faces,
    rounded_rect_wire_xy_ccw, serialize_solid_step, solid_from_faces, subtract_rect_pocket_cavity,
};

/// Builds a smooth 8-arc CCW circular wire in the XY plane at height `z` so STEP tessellation
/// closely follows the exact analytic hole diameter without coarse 4-chord faceting.
fn circle_wire_xy_ccw_8seg(cx: f64, cy: f64, z: f64, r: f64) -> Wire {
    let seed = builder::vertex(Point3::new(cx + r, cy, z));
    builder::revolve(
        &seed,
        Point3::new(cx, cy, z),
        Vector3::unit_z(),
        builder::SweepAngle::Closed,
        8,
    )
}

/// Nesting showcase (`sheet-nesting-shared-tabs`, primary part):
/// Asymmetric structural L-gusset (`96 × 76 × 12 mm`, Baltic Birch plywood sheet part) with:
/// - A concave L-profile (`(0,0)-(96,0)-(96,30)-(34,30)-(28,76)-(0,76)`) whose true-shape area
///   (`4,306 mm²`) is only `~59%` of its bounding box (`7,296 mm²`), letting tapered ribs and
///   `180°`-flipped gussets visibly interlock during 2D sheet nesting,
/// - **2× `Ø6.0 mm` (`R = 3.0 mm`) mounting through-holes** at `(14, 15)` and `(14, 62)`,
/// - **1× blind lightening pocket** (`[34..78] × [7..23]`, `6.0 mm` deep, floor at `Z = 6.0 mm`).
pub fn sample_nested_l_gusset_step() -> std::result::Result<String, SampleStepError> {
    let outer_wire = closed_polygon_wire(&[
        Point3::new(0.0, 0.0, 0.0),
        Point3::new(96.0, 0.0, 0.0),
        Point3::new(96.0, 30.0, 0.0),
        Point3::new(34.0, 30.0, 0.0),
        Point3::new(28.0, 76.0, 0.0),
        Point3::new(0.0, 76.0, 0.0),
    ]);

    let hole_centers = [(14.0, 15.0), (14.0, 62.0)];
    let mut bottom_wires = vec![outer_wire];
    for (cx, cy) in hole_centers {
        bottom_wires.push(circle_wire_xy_ccw_8seg(cx, cy, 0.0, 3.15).inverse());
    }

    let base_face = attach_plane(bottom_wires)?;
    let mut shell_faces = extrude_into_faces(&base_face, Vector3::new(0.0, 0.0, 12.0), "l_gusset")?;

    let old_top = shell_faces
        .pop()
        .ok_or_else(|| SampleStepError::Modeling("empty l_gusset shell".to_string()))?;
    let mut top_wires = old_top.boundaries();

    let pkt_mouth = subtract_rect_pocket_cavity(
        &mut shell_faces,
        (34.0, 7.0, 78.0, 23.0),
        6.0,
        6.0,
        Vec::new(),
    )?;
    top_wires.push(pkt_mouth);
    shell_faces.push(attach_plane(top_wires)?);

    let solid = solid_from_faces(shell_faces, "nested l_gusset")?;
    serialize_solid_step(solid, "sheet_l_gusset.step", TIMESTAMP_STANDARD)
}

/// Byte wrapper around [`sample_nested_l_gusset_step`].
pub fn sample_nested_l_gusset_step_bytes() -> std::result::Result<Vec<u8>, SampleStepError> {
    Ok(sample_nested_l_gusset_step()?.into_bytes())
}

/// Nesting showcase (`sheet-nesting-shared-tabs`, companion part):
/// Asymmetric tapered rib/spacer (`56 × 26 × 12 mm`, Baltic Birch plywood sheet part) with:
/// - Tapered quadrilateral outline `(0,0)-(56,3)-(56,17)-(0,26)` that interlocks head-to-tail under
///   `GrainParallel0Or180` (`0° / 180°`) and tucks cleanly into the L-gusset's open notch,
/// - **2× `Ø6.0 mm` (`R = 3.0 mm`) mounting through-holes** at `(12, 13)` and `(44, 10)`.
pub fn sample_nested_tapered_rib_step() -> std::result::Result<String, SampleStepError> {
    let outer_wire = closed_polygon_wire(&[
        Point3::new(0.0, 0.0, 0.0),
        Point3::new(56.0, 3.0, 0.0),
        Point3::new(56.0, 17.0, 0.0),
        Point3::new(0.0, 26.0, 0.0),
    ]);

    let hole_centers = [(12.0, 13.0), (44.0, 10.0)];
    let mut bottom_wires = vec![outer_wire];
    for (cx, cy) in hole_centers {
        bottom_wires.push(circle_wire_xy_ccw_8seg(cx, cy, 0.0, 3.15).inverse());
    }

    let base_face = attach_plane(bottom_wires)?;
    let solid = builder::extrude(&base_face, Vector3::new(0.0, 0.0, 12.0));
    serialize_solid_step(solid, "sheet_tapered_rib.step", TIMESTAMP_STANDARD)
}

/// Byte wrapper around [`sample_nested_tapered_rib_step`].
pub fn sample_nested_tapered_rib_step_bytes() -> std::result::Result<Vec<u8>, SampleStepError> {
    Ok(sample_nested_tapered_rib_step()?.into_bytes())
}

/// Pattern showcase (`mirrored-pair-brackets`):
/// Handed asymmetric L-mounting bracket (`64 × 48 × 12 mm`) designed for YZ-plane (`X`) mirroring:
/// - Straight `48 mm` vertical spine along `X = 0` so mirroring across `x = -3.5 mm` produces a
///   symmetric left/right pair separated by an exact `7.0 mm` channel for shared bridge tabs,
/// - Tapered upper ear (`Y = 26..48`) and extended right foot (`X = 0..64, Y = 0..26`) making
///   left- vs. right-handedness immediately obvious,
/// - **2× `Ø6.0 mm` (`R = 3.0 mm`) mounting through-holes** at `(13, 38)` and `(54, 13)`,
/// - **1× blind lightening pocket** (`[10..44] × [5..21]`, `5.0 mm` deep, floor at `Z = 7.0 mm`).
pub fn sample_handed_mounting_bracket_step() -> std::result::Result<String, SampleStepError> {
    let outer_wire = closed_polygon_wire(&[
        Point3::new(0.0, 0.0, 0.0),
        Point3::new(64.0, 0.0, 0.0),
        Point3::new(64.0, 26.0, 0.0),
        Point3::new(34.0, 26.0, 0.0),
        Point3::new(26.0, 48.0, 0.0),
        Point3::new(0.0, 48.0, 0.0),
    ]);

    let hole_centers = [(13.0, 38.0), (54.0, 13.0)];
    let mut bottom_wires = vec![outer_wire];
    for (cx, cy) in hole_centers {
        bottom_wires.push(circle_wire_xy_ccw_8seg(cx, cy, 0.0, 3.15).inverse());
    }

    let base_face = attach_plane(bottom_wires)?;
    let mut shell_faces =
        extrude_into_faces(&base_face, Vector3::new(0.0, 0.0, 12.0), "handed_bracket")?;

    let old_top = shell_faces
        .pop()
        .ok_or_else(|| SampleStepError::Modeling("empty handed_bracket shell".to_string()))?;
    let mut top_wires = old_top.boundaries();

    let pkt_mouth = subtract_rect_pocket_cavity(
        &mut shell_faces,
        (10.0, 5.0, 44.0, 21.0),
        7.0,
        5.0,
        Vec::new(),
    )?;
    top_wires.push(pkt_mouth);
    shell_faces.push(attach_plane(top_wires)?);

    let solid = solid_from_faces(shell_faces, "handed mounting bracket")?;
    serialize_solid_step(solid, "handed_mounting_bracket.step", TIMESTAMP_STANDARD)
}

/// Byte wrapper around [`sample_handed_mounting_bracket_step`].
pub fn sample_handed_mounting_bracket_step_bytes() -> std::result::Result<Vec<u8>, SampleStepError>
{
    Ok(sample_handed_mounting_bracket_step()?.into_bytes())
}

/// Pattern showcase (`batch-rectangular-array`):
/// Compact machined clamp plate (`44 × 32 × 10 mm`, `R4` filleted outer corners) with:
/// - **2× `Ø6.0 mm` (`R = 3.0 mm`) mounting through-holes** at `(6.5, 16.0)` and `(37.5, 16.0)`,
/// - **1× center blind pocket** (`[13..31] × [8..24]`, `4.5 mm` deep, floor at `Z = 5.5 mm`).
pub fn sample_batch_clamp_plate_step() -> std::result::Result<String, SampleStepError> {
    let outer_wire = rounded_rect_wire_xy_ccw(0.0, 0.0, 44.0, 32.0, 4.0, 0.0)?;

    let hole_centers = [(6.5, 16.0), (37.5, 16.0)];
    let mut bottom_wires = vec![outer_wire];
    for (cx, cy) in hole_centers {
        bottom_wires.push(circle_wire_xy_ccw_8seg(cx, cy, 0.0, 3.15).inverse());
    }

    let base_face = attach_plane(bottom_wires)?;
    let mut shell_faces =
        extrude_into_faces(&base_face, Vector3::new(0.0, 0.0, 10.0), "batch_clamp")?;

    let old_top = shell_faces
        .pop()
        .ok_or_else(|| SampleStepError::Modeling("empty batch_clamp shell".to_string()))?;
    let mut top_wires = old_top.boundaries();

    let pkt_mouth = subtract_rect_pocket_cavity(
        &mut shell_faces,
        (13.0, 8.0, 31.0, 24.0),
        5.5,
        4.5,
        Vec::new(),
    )?;
    top_wires.push(pkt_mouth);
    shell_faces.push(attach_plane(top_wires)?);

    let solid = solid_from_faces(shell_faces, "batch clamp plate")?;
    serialize_solid_step(solid, "batch_clamp_plate.step", TIMESTAMP_STANDARD)
}

/// Byte wrapper around [`sample_batch_clamp_plate_step`].
pub fn sample_batch_clamp_plate_step_bytes() -> std::result::Result<Vec<u8>, SampleStepError> {
    Ok(sample_batch_clamp_plate_step()?.into_bytes())
}

/// Pattern showcase (`polar-radial-array`):
/// Compact tapered radial clamp lug (`X = 26..56`, `Y = -12..12`, `Z = 0..10 mm`) authored along
/// `+X` around the polar origin `(0, 0)` with:
/// - Flared chamfered-nose radial sector silhouette `(26,-8)-(50,-12)-(56,-6)-(56,6)-(50,12)-(26,8)`
///   so `6×` polar instancing (`60°` increments, `rotate_instances = true`) produces an unmistakably
///   radial ring with `>= 10 mm` inter-lug cutter clearance,
/// - **1× `Ø6.0 mm` (`R = 3.0 mm`) mounting through-hole** at `(44.0, 0.0)`, forming a `Ø88 mm`
///   bolt circle across the 6 radial lugs.
pub fn sample_radial_clamp_lug_step() -> std::result::Result<String, SampleStepError> {
    let outer_wire = closed_polygon_wire(&[
        Point3::new(26.0, -8.0, 0.0),
        Point3::new(50.0, -12.0, 0.0),
        Point3::new(56.0, -6.0, 0.0),
        Point3::new(56.0, 6.0, 0.0),
        Point3::new(50.0, 12.0, 0.0),
        Point3::new(26.0, 8.0, 0.0),
    ]);

    let hole_wire = circle_wire_xy_ccw_8seg(44.0, 0.0, 0.0, 3.15).inverse();
    let base_face = attach_plane(vec![outer_wire, hole_wire])?;
    let solid = builder::extrude(&base_face, Vector3::new(0.0, 0.0, 10.0));
    serialize_solid_step(solid, "radial_clamp_lug.step", TIMESTAMP_STANDARD)
}

/// Byte wrapper around [`sample_radial_clamp_lug_step`].
pub fn sample_radial_clamp_lug_step_bytes() -> std::result::Result<Vec<u8>, SampleStepError> {
    Ok(sample_radial_clamp_lug_step()?.into_bytes())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use monstertruck_io::step::load::Table;

    use super::*;

    fn assert_valid_single_solid_step(step_text: &str, label: &str, min_faces: usize) {
        assert!(
            step_text.contains("ISO-10303-21;"),
            "{label}: missing ISO-10303-21 header"
        );
        let exchange = monstertruck_io::step::load::ruststep::parser::parse(step_text)
            .unwrap_or_else(|e| panic!("{label}: STEP parse failed: {e}"));
        let table = Table::from_data_section(&exchange.data[0]);
        let solids: Vec<_> = table
            .shell
            .values()
            .filter_map(|s| table.to_compressed_shell(s).ok())
            .collect();
        assert_eq!(
            solids.len(),
            1,
            "{label}: expected exactly 1 closed shell, got {}",
            solids.len()
        );
        assert!(
            solids[0].faces.len() >= min_faces,
            "{label}: expected >= {min_faces} faces, got {}",
            solids[0].faces.len()
        );
    }

    #[test]
    fn phase47_nesting_and_pattern_step_fixtures_are_valid_watertight_solids() {
        let gusset = sample_nested_l_gusset_step().unwrap();
        assert_valid_single_solid_step(&gusset, "sheet_l_gusset", 12);

        let rib = sample_nested_tapered_rib_step().unwrap();
        assert_valid_single_solid_step(&rib, "sheet_tapered_rib", 8);

        let bracket = sample_handed_mounting_bracket_step().unwrap();
        assert_valid_single_solid_step(&bracket, "handed_mounting_bracket", 12);

        let clamp = sample_batch_clamp_plate_step().unwrap();
        assert_valid_single_solid_step(&clamp, "batch_clamp_plate", 14);

        let lug = sample_radial_clamp_lug_step().unwrap();
        assert_valid_single_solid_step(&lug, "radial_clamp_lug", 9);
    }
}
