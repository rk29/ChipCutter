use monstertruck_io::step::save::{CompleteStepDisplay, StepHeaderDescriptor, StepModels};
use monstertruck_modeling::{builder::SweepAngle, *};

use super::SampleStepError;

pub(super) const TIMESTAMP_PRISMATIC: &str = "2026-11-17T00:00:00";
pub(super) const TIMESTAMP_REVISION: &str = "2026-11-18T00:00:00";
pub(super) const TIMESTAMP_STANDARD: &str = "2026-11-19T00:00:00";

/// Serializes a `monstertruck` B-Rep [`Solid`] into an ISO 10303-21 STEP string with deterministic
/// ChipCutter header metadata.
pub(super) fn serialize_solid_step(
    solid: Solid,
    file_name: &str,
    time_stamp: &str,
) -> std::result::Result<String, SampleStepError> {
    serialize_solids_step(&[solid], file_name, time_stamp)
}

/// Serializes one or more `monstertruck` B-Rep [`Solid`]s into a multi-body ISO 10303-21 STEP
/// string with deterministic ChipCutter header metadata.
pub(super) fn serialize_solids_step(
    solids: &[Solid],
    file_name: &str,
    time_stamp: &str,
) -> std::result::Result<String, SampleStepError> {
    let compressed: Vec<_> = solids.iter().map(Solid::compress).collect();
    let models: StepModels<'_, _, _, _> = compressed.iter().collect();
    let header = StepHeaderDescriptor {
        file_name: file_name.to_string(),
        time_stamp: time_stamp.to_string(),
        authors: vec!["ChipCutter".to_string()],
        organization: vec!["ChipCutter CAM".to_string()],
        organization_system: "monstertruck".to_string(),
        authorization: String::new(),
    };
    Ok(CompleteStepDisplay::new(models, header).to_string())
}

pub(super) fn attach_plane(wires: Vec<Wire>) -> std::result::Result<Face, SampleStepError> {
    builder::try_attach_plane(wires).map_err(|e| SampleStepError::Modeling(e.to_string()))
}

pub(super) fn circle_arc(
    v0: &Vertex,
    v1: &Vertex,
    mid: Point3,
) -> std::result::Result<Edge, SampleStepError> {
    builder::try_circle_arc(v0, v1, mid).map_err(|e| SampleStepError::Modeling(e.to_string()))
}

/// Extrudes `face` by `delta` and returns the ordered face vector of its outer shell.
pub(super) fn extrude_into_faces(
    face: &Face,
    delta: Vector3,
    label: &str,
) -> std::result::Result<Vec<Face>, SampleStepError> {
    let solid = builder::extrude(face, delta);
    let shell = solid
        .into_boundaries()
        .into_iter()
        .next()
        .ok_or_else(|| SampleStepError::Modeling(format!("missing {label} shell")))?;
    Ok(shell.into_iter().collect())
}

pub(super) fn solid_from_faces(
    faces: Vec<Face>,
    label: &str,
) -> std::result::Result<Solid, SampleStepError> {
    let shell: Shell = faces.into();
    Solid::try_new(vec![shell])
        .map_err(|e| SampleStepError::Modeling(format!("non-manifold {label}: {e}")))
}

/// Builds a closed CCW circular wire in the XY plane at height `z`.
pub(super) fn circle_wire_xy_ccw(cx: f64, cy: f64, z: f64, r: f64) -> Wire {
    circle_wire_xy_ccw_scaled(cx, cy, z, r, 1.0)
}

/// Builds a closed CCW circular wire in the XY plane at height `z`, scaled uniformly by `scale`.
pub(super) fn circle_wire_xy_ccw_scaled(cx: f64, cy: f64, z: f64, r: f64, scale: f64) -> Wire {
    let seed = builder::vertex(Point3::new((cx + r) * scale, cy * scale, z * scale));
    builder::revolve(
        &seed,
        Point3::new(cx * scale, cy * scale, z * scale),
        Vector3::unit_z(),
        SweepAngle::Closed,
        2,
    )
}

/// Builds a closed polygonal wire by connecting consecutive points with straight edges.
pub(super) fn closed_polygon_wire(pts: &[Point3]) -> Wire {
    let verts: Vec<Vertex> = pts.iter().map(|&p| builder::vertex(p)).collect();
    let mut edges = Vec::with_capacity(verts.len());
    for i in 0..verts.len() {
        edges.push(builder::line(&verts[i], &verts[(i + 1) % verts.len()]));
    }
    edges.into()
}

/// Builds a closed CCW rectangular wire `[x0..x1] × [y0..y1]` in the XY plane at height `z`.
pub(super) fn rect_wire_xy_ccw(x0: f64, y0: f64, x1: f64, y1: f64, z: f64) -> Wire {
    closed_polygon_wire(&[
        Point3::new(x0, y0, z),
        Point3::new(x1, y0, z),
        Point3::new(x1, y1, z),
        Point3::new(x0, y1, z),
    ])
}

/// Builds a closed CCW rounded-rectangle wire `[x0..x1] × [y0..y1]` with exact circular-arc corner
/// fillets of radius `r` in the XY plane at height `z`.
pub(super) fn rounded_rect_wire_xy_ccw(
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    r: f64,
    z: f64,
) -> std::result::Result<Wire, SampleStepError> {
    let inv_s2 = std::f64::consts::FRAC_1_SQRT_2;
    let v0 = builder::vertex(Point3::new(x0 + r, y0, z));
    let v1 = builder::vertex(Point3::new(x1 - r, y0, z));
    let v2 = builder::vertex(Point3::new(x1, y0 + r, z));
    let v3 = builder::vertex(Point3::new(x1, y1 - r, z));
    let v4 = builder::vertex(Point3::new(x1 - r, y1, z));
    let v5 = builder::vertex(Point3::new(x0 + r, y1, z));
    let v6 = builder::vertex(Point3::new(x0, y1 - r, z));
    let v7 = builder::vertex(Point3::new(x0, y0 + r, z));

    let a_br = circle_arc(
        &v1,
        &v2,
        Point3::new(x1 - r + r * inv_s2, y0 + r - r * inv_s2, z),
    )?;
    let a_tr = circle_arc(
        &v3,
        &v4,
        Point3::new(x1 - r + r * inv_s2, y1 - r + r * inv_s2, z),
    )?;
    let a_tl = circle_arc(
        &v5,
        &v6,
        Point3::new(x0 + r - r * inv_s2, y1 - r + r * inv_s2, z),
    )?;
    let a_bl = circle_arc(
        &v7,
        &v0,
        Point3::new(x0 + r - r * inv_s2, y0 + r - r * inv_s2, z),
    )?;

    Ok(vec![
        builder::line(&v0, &v1),
        a_br,
        builder::line(&v2, &v3),
        a_tr,
        builder::line(&v4, &v5),
        a_tl,
        builder::line(&v6, &v7),
        a_bl,
    ]
    .into())
}

/// Subtracts a blind pocket cavity bounded by an arbitrary CCW planar wire at `z_floor` extruded
/// upward by `depth`, pushing the inverted floor and side wall faces into `shell_faces` and
/// returning the CW mouth wire at `z_floor + depth`.
pub(super) fn subtract_wire_pocket_cavity(
    shell_faces: &mut Vec<Face>,
    outer_wire_ccw: Wire,
    depth: f64,
    label: &str,
) -> std::result::Result<Wire, SampleStepError> {
    let floor_proto = attach_plane(vec![outer_wire_ccw])?;
    let mut plug_faces = extrude_into_faces(&floor_proto, Vector3::new(0.0, 0.0, depth), label)?;
    let top_cap = plug_faces
        .pop()
        .ok_or_else(|| SampleStepError::Modeling(format!("empty {label}")))?;
    for f in plug_faces {
        shell_faces.push(f.inverse());
    }
    let mouth_wire = top_cap
        .boundaries()
        .into_iter()
        .next()
        .ok_or_else(|| SampleStepError::Modeling(format!("missing {label} mouth wire")))?;
    Ok(mouth_wire.inverse())
}

/// Builds the standard CCW `width × height` outer profile on `Z = 0` with a `10 × 10` `45°`
/// bottom-right corner chamfer and a `R10` top-left corner fillet, scaled uniformly by `scale`.
pub(super) fn chamfered_filleted_plate_wire_xy(
    width: f64,
    height: f64,
    scale: f64,
) -> std::result::Result<Wire, SampleStepError> {
    let v0 = builder::vertex(Point3::new(0.0 * scale, 0.0 * scale, 0.0));
    let v1 = builder::vertex(Point3::new((width - 10.0) * scale, 0.0 * scale, 0.0));
    let v2 = builder::vertex(Point3::new(width * scale, 10.0 * scale, 0.0));
    let v3 = builder::vertex(Point3::new(width * scale, height * scale, 0.0));
    let v4 = builder::vertex(Point3::new(10.0 * scale, height * scale, 0.0));
    let v5 = builder::vertex(Point3::new(0.0 * scale, (height - 10.0) * scale, 0.0));

    let inv_sqrt2 = std::f64::consts::FRAC_1_SQRT_2;
    let fillet_mid = Point3::new(
        (10.0 - 10.0 * inv_sqrt2) * scale,
        ((height - 10.0) + 10.0 * inv_sqrt2) * scale,
        0.0,
    );
    let fillet_edge = circle_arc(&v4, &v5, fillet_mid)?;

    Ok(vec![
        builder::line(&v0, &v1),
        builder::line(&v1, &v2),
        builder::line(&v2, &v3),
        builder::line(&v3, &v4),
        fillet_edge,
        builder::line(&v5, &v0),
    ]
    .into())
}

/// Subtracts a blind cylindrical cavity from a top/floor face at `z_bottom + depth`, pushing the
/// inverted floor and cylindrical wall faces into `shell_faces` and returning the CW mouth wire
/// to append to the enclosing face's boundary wires.
pub(super) fn subtract_cylindrical_cavity(
    shell_faces: &mut Vec<Face>,
    center_xy: (f64, f64),
    radius: f64,
    z_bottom: f64,
    depth: f64,
) -> std::result::Result<Wire, SampleStepError> {
    let (cx, cy) = center_xy;
    let wire = circle_wire_xy_ccw(cx, cy, z_bottom, radius);
    let floor = attach_plane(vec![wire])?;
    let mut faces = extrude_into_faces(&floor, Vector3::new(0.0, 0.0, depth), "cylindrical plug")?;
    let top_cap = faces
        .pop()
        .ok_or_else(|| SampleStepError::Modeling("empty cylindrical plug".to_string()))?;
    let mouth_wire =
        top_cap.boundaries().into_iter().next().ok_or_else(|| {
            SampleStepError::Modeling("missing cylindrical mouth wire".to_string())
        })?;
    for f in faces {
        shell_faces.push(f.inverse());
    }
    Ok(mouth_wire.inverse())
}

/// Subtracts a rectangular pocket cavity (`rect_xy = (x0, y0, x1, y1)`) from `z_floor` up by
/// `depth`, optionally piercing its floor with `floor_holes` (CW inner wires). Pushes the floor
/// and inverted vertical side walls into `shell_faces` and returns the CW mouth wire at
/// `z_floor + depth`.
pub(super) fn subtract_rect_pocket_cavity(
    shell_faces: &mut Vec<Face>,
    rect_xy: (f64, f64, f64, f64),
    z_floor: f64,
    depth: f64,
    floor_holes: Vec<Wire>,
) -> std::result::Result<Wire, SampleStepError> {
    let (x0, y0, x1, y1) = rect_xy;
    let outer_wire = rect_wire_xy_ccw(x0, y0, x1, y1, z_floor);

    if floor_holes.is_empty() {
        let floor_proto = attach_plane(vec![outer_wire])?;
        let mut plug_faces =
            extrude_into_faces(&floor_proto, Vector3::new(0.0, 0.0, depth), "pocket plug")?;
        let top_cap = plug_faces
            .pop()
            .ok_or_else(|| SampleStepError::Modeling("empty pocket plug".to_string()))?;
        for f in plug_faces {
            shell_faces.push(f.inverse());
        }
        let mouth_wire = top_cap
            .boundaries()
            .into_iter()
            .next()
            .ok_or_else(|| SampleStepError::Modeling("missing pocket top wire".to_string()))?;
        return Ok(mouth_wire.inverse());
    }

    let mut floor_wires = Vec::with_capacity(1 + floor_holes.len());
    floor_wires.push(outer_wire);
    floor_wires.extend(floor_holes);
    let floor_proto = attach_plane(floor_wires)?;
    let shared_outer_wire = floor_proto.boundaries()[0].clone();
    shell_faces.push(floor_proto);

    let cap_only = attach_plane(vec![shared_outer_wire])?;
    let mut plug_faces =
        extrude_into_faces(&cap_only, Vector3::new(0.0, 0.0, depth), "pocket plug")?;
    let top_cap = plug_faces
        .pop()
        .ok_or_else(|| SampleStepError::Modeling("empty pocket plug".to_string()))?;
    for wall_f in plug_faces.into_iter().skip(1) {
        shell_faces.push(wall_f.inverse());
    }
    let mouth_wire = top_cap
        .boundaries()
        .into_iter()
        .next()
        .ok_or_else(|| SampleStepError::Modeling("missing pocket top wire".to_string()))?;
    Ok(mouth_wire.inverse())
}

/// Subtracts a closed rectangular pocket (`rect_xy = (x0, y0, x1, y1)`) containing a flush-top
/// cylindrical island boss (`island_xyr = (cx, cy, r)`) from `z_floor` up by `depth`. Pushes the
/// inverted annular floor, pocket walls, island walls, and the `+Z` island top cap into
/// `shell_faces`, and returns the CW pocket mouth wire at `z_floor + depth`.
pub(super) fn subtract_annular_pocket_with_island(
    shell_faces: &mut Vec<Face>,
    rect_xy: (f64, f64, f64, f64),
    island_xyr: (f64, f64, f64),
    z_floor: f64,
    depth: f64,
) -> std::result::Result<Wire, SampleStepError> {
    let (x0, y0, x1, y1) = rect_xy;
    let (cx, cy, r) = island_xyr;
    let pkt_outer = rect_wire_xy_ccw(x0, y0, x1, y1, z_floor);
    let island_wire = circle_wire_xy_ccw(cx, cy, z_floor, r);
    let annular_floor = attach_plane(vec![pkt_outer, island_wire.inverse()])?;
    let mut annular_faces = extrude_into_faces(
        &annular_floor,
        Vector3::new(0.0, 0.0, depth),
        "annular pocket plug",
    )?;
    let annular_top = annular_faces
        .pop()
        .ok_or_else(|| SampleStepError::Modeling("empty annular plug".to_string()))?;
    let mut annular_top_wires = annular_top.boundaries();
    if annular_top_wires.len() != 2 {
        return Err(SampleStepError::Modeling(
            "expected outer + island wire on annular pocket plug".to_string(),
        ));
    }
    let pkt_mouth = annular_top_wires.remove(0);
    let island_top_cw = annular_top_wires.remove(0);
    for f in annular_faces {
        shell_faces.push(f.inverse());
    }
    let island_top_cap = attach_plane(vec![island_top_cw.inverse()])?;
    shell_faces.push(island_top_cap);
    Ok(pkt_mouth.inverse())
}

/// Extrudes a proud boss upward by `height` from a CCW footprint wire, appends its side walls and
/// top cap to `shell_faces`, and returns its CW footprint wire to punch into the supporting deck.
pub(super) fn add_proud_boss_from_wire(
    shell_faces: &mut Vec<Face>,
    boss_wire_ccw: Wire,
    height: f64,
) -> std::result::Result<Wire, SampleStepError> {
    let boss_base = attach_plane(vec![boss_wire_ccw])?;
    let mut boss_faces =
        extrude_into_faces(&boss_base, Vector3::new(0.0, 0.0, height), "proud boss")?;
    if boss_faces.len() < 3 {
        return Err(SampleStepError::Modeling(
            "expected bottom cap, walls, and top cap on extruded boss".to_string(),
        ));
    }
    let boss_bottom_cap = boss_faces.remove(0);
    let boss_footprint_cw = boss_bottom_cap
        .boundaries()
        .into_iter()
        .next()
        .ok_or_else(|| SampleStepError::Modeling("missing boss footprint wire".to_string()))?;
    shell_faces.extend(boss_faces);
    Ok(boss_footprint_cw)
}
