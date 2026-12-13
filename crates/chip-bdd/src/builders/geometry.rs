//! Shared geometry encoders, STEP/STL mesh builders, 2D polylines, rectangular sketches,
//! rotary shaft STL lofts, and stored-ZIP / IEEE CRC-32 helpers.

use std::f64::consts::{PI, TAU};
use std::fmt::Write as _;

use chip_cad::{CadDocument, CadKernel, MonstertruckKernel};
use chip_math::{
    ArcPolyline2D, ArcSegment2D, DEFAULT_TESS_CHORD_TOL_MM, DVec2, DVec3, ParamLength,
};
use chip_sketch::{RectAnchorMode, SketchEntity, SketchEntityEntry, SketchLayer};
use monstertruck_io::step::save::{CompleteStepDisplay, StepHeaderDescriptor, StepModels};
use monstertruck_modeling::{
    Face, Point3, Rad, Shell, Solid, Vector3, Wire,
    builder::{self, SweepAngle},
};

use crate::registry::StepError;

// ── 1. Parametric STEP Blocks ────────────────────────────────────────────────────────────────────

/// Builds a parametric STEP rectangular block (`lx × ly × lz`, `Z ∈ [0, lz]`) with a custom
/// filename plus its parsed [`CadDocument`].
pub fn build_block_step_and_doc_named(
    filename: &str,
    lx: f64,
    ly: f64,
    lz: f64,
) -> Result<(String, CadDocument), StepError> {
    let step_text = build_parametric_plate_step(filename, [lx, ly, lz], 0.0, &[], &[], false)?;
    let doc = MonstertruckKernel
        .load_step_bytes(filename, step_text.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| {
            StepError::Execution(format!("load parametric block STEP '{filename}': {e}"))
        })?;
    Ok((step_text, doc))
}

/// Builds a parametric STEP rectangular block (`lx × ly × lz`, `Z ∈ [0, lz]`, named `"part.step"`)
/// plus its parsed [`CadDocument`].
pub fn build_block_step_and_doc(
    lx: f64,
    ly: f64,
    lz: f64,
) -> Result<(String, CadDocument), StepError> {
    build_block_step_and_doc_named("part.step", lx, ly, lz)
}

/// Serializes a `monstertruck_modeling::Solid` to STEP AP203/AP214 ASCII text with a
/// deterministic header.
pub fn serialize_solid_step(solid: Solid, filename: &str) -> Result<String, StepError> {
    let compressed = solid.compress();
    let models = StepModels::from_iter([&compressed]);
    let header = StepHeaderDescriptor {
        file_name: filename.to_string(),
        time_stamp: "2026-11-30T00:00:00".to_string(),
        authors: vec!["ChipCutter BDD".to_string()],
        organization: vec!["ChipCutter".to_string()],
        organization_system: "monstertruck".to_string(),
        authorization: String::new(),
    };
    Ok(CompleteStepDisplay::new(models, header).to_string())
}

/// Serializes a `monstertruck_modeling::Solid` to STEP UTF-8 bytes.
pub fn serialize_solid_step_bytes(solid: Solid, filename: &str) -> Result<Vec<u8>, StepError> {
    serialize_solid_step(solid, filename).map(String::into_bytes)
}

/// Procedurally builds a manifold ISO 10303-21 STEP solid plate
/// `[0..size_xyz[0]] x [0..size_xyz[1]] x [z_base..z_base+size_xyz[2]]`
/// containing exact cylindrical through-holes and stepped cylindrical counterbores.
pub fn build_parametric_plate_step(
    file_name: &str,
    size_xyz: [f64; 3],
    z_base: f64,
    through_holes: &[(f64, f64, f64)],
    counterbores: &[(f64, f64, f64, f64, f64)],
    permute_shell_order: bool,
) -> Result<String, StepError> {
    let [lx, ly, lz] = size_xyz;
    let z_top = z_base + lz;

    let v0 = builder::vertex(Point3::new(0.0, 0.0, z_base));
    let v1 = builder::vertex(Point3::new(lx, 0.0, z_base));
    let v2 = builder::vertex(Point3::new(lx, ly, z_base));
    let v3 = builder::vertex(Point3::new(0.0, ly, z_base));
    let outer_wire: Wire = vec![
        builder::line(&v0, &v1),
        builder::line(&v1, &v2),
        builder::line(&v2, &v3),
        builder::line(&v3, &v0),
    ]
    .into();

    let mut bottom_wires = vec![outer_wire];
    for &(cx, cy, r) in through_holes {
        let seed = builder::vertex(Point3::new(cx + r, cy, z_base));
        let wire_ccw: Wire = builder::revolve(
            &seed,
            Point3::new(cx, cy, z_base),
            Vector3::unit_z(),
            SweepAngle::Closed,
            2,
        );
        bottom_wires.push(wire_ccw.inverse());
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
        let pilot_seed = builder::vertex(Point3::new(cx + r_pilot, cy, z_base));
        let pilot_wire_bot: Wire = builder::revolve(
            &pilot_seed,
            Point3::new(cx, cy, z_base),
            Vector3::unit_z(),
            SweepAngle::Closed,
            2,
        );
        let pilot_bot_cap = builder::try_attach_plane(vec![pilot_wire_bot])
            .map_err(|e| StepError::Execution(format!("pilot bottom plane: {e}")))?;
        let pilot_plug = builder::extrude(&pilot_bot_cap, Vector3::new(0.0, 0.0, z_floor - z_base));
        let mut pilot_faces: Vec<Face> = pilot_plug
            .into_boundaries()
            .into_iter()
            .next()
            .ok_or_else(|| StepError::Execution("missing pilot plug shell".to_string()))?
            .into_iter()
            .collect();
        let pilot_top_cap = pilot_faces
            .pop()
            .ok_or_else(|| StepError::Execution("empty pilot plug".to_string()))?;
        let pilot_bot_face = pilot_faces.remove(0);

        let pilot_bot_wire = pilot_bot_face
            .boundaries()
            .into_iter()
            .next()
            .ok_or_else(|| StepError::Execution("missing pilot bottom wire".to_string()))?;
        cb_bottom_hole_wires.push(pilot_bot_wire.inverse());

        let pilot_top_wire = pilot_top_cap
            .boundaries()
            .into_iter()
            .next()
            .ok_or_else(|| StepError::Execution("missing pilot top wire".to_string()))?;
        for wall in pilot_faces {
            cb_shell_faces.push(wall.inverse());
        }

        // 2. Counterbore annular shelf at z_floor + upper counterbore wall z_floor -> z_top
        let cb_seed = builder::vertex(Point3::new(cx + r_cb, cy, z_floor));
        let cb_wire_floor: Wire = builder::revolve(
            &cb_seed,
            Point3::new(cx, cy, z_floor),
            Vector3::unit_z(),
            SweepAngle::Closed,
            2,
        );
        let cb_annulus =
            builder::try_attach_plane(vec![cb_wire_floor, pilot_top_wire.inverse()])
                .map_err(|e| StepError::Execution(format!("counterbore annulus plane: {e}")))?;
        let shared_cb_wire_floor = cb_annulus.boundaries()[0].clone();
        cb_shell_faces.push(cb_annulus);

        let cb_disk = builder::try_attach_plane(vec![shared_cb_wire_floor])
            .map_err(|e| StepError::Execution(format!("counterbore disk plane: {e}")))?;
        let cb_plug = builder::extrude(&cb_disk, Vector3::new(0.0, 0.0, cb_depth));
        let mut cb_faces: Vec<Face> = cb_plug
            .into_boundaries()
            .into_iter()
            .next()
            .ok_or_else(|| StepError::Execution("missing counterbore plug shell".to_string()))?
            .into_iter()
            .collect();
        let cb_top_cap = cb_faces
            .pop()
            .ok_or_else(|| StepError::Execution("empty counterbore plug".to_string()))?;
        for wall in cb_faces.into_iter().skip(1) {
            cb_shell_faces.push(wall.inverse());
        }
        let cb_mouth = cb_top_cap
            .boundaries()
            .into_iter()
            .next()
            .ok_or_else(|| StepError::Execution("missing counterbore top wire".to_string()))?;
        cb_top_mouth_wires.push(cb_mouth.inverse());
    }

    let base_face = builder::try_attach_plane(bottom_wires)
        .map_err(|e| StepError::Execution(format!("base plate plane: {e}")))?;
    let base_solid = builder::extrude(&base_face, Vector3::new(0.0, 0.0, lz));
    let mut base_faces: Vec<Face> = base_solid
        .into_boundaries()
        .into_iter()
        .next()
        .ok_or_else(|| StepError::Execution("missing extruded base shell".to_string()))?
        .into_iter()
        .collect();
    let old_top_face = base_faces
        .pop()
        .ok_or_else(|| StepError::Execution("empty extruded base shell".to_string()))?;
    let old_bottom_face = base_faces.remove(0);

    let new_bottom_face = if cb_bottom_hole_wires.is_empty() {
        old_bottom_face
    } else {
        let mut bot_wires = old_bottom_face.boundaries();
        bot_wires.extend(cb_bottom_hole_wires);
        builder::try_attach_plane(bot_wires).map_err(|e| {
            StepError::Execution(format!("bottom plate plane with counterbores: {e}"))
        })?
    };

    let mut top_wires = old_top_face.boundaries();
    top_wires.extend(cb_top_mouth_wires);
    let new_top_face = builder::try_attach_plane(top_wires)
        .map_err(|e| StepError::Execution(format!("top plate plane: {e}")))?;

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

    let shell: Shell = all_faces.into();
    let solid = Solid::try_new(vec![shell])
        .map_err(|e| StepError::Execution(format!("non-manifold parametric plate solid: {e}")))?;
    serialize_solid_step(solid, file_name)
}

/// Builds a beveled STEP block whose top planar face (`+Z`) and beveled side face meet at
/// `acute_deg`.
pub fn build_beveled_block_step(
    base_x: f64,
    depth_y: f64,
    height_z: f64,
    acute_deg: f64,
) -> Result<String, StepError> {
    let rad = acute_deg.to_radians();
    let bevel_len = 5.0;
    let bevel_run = bevel_len * rad.cos();
    let bevel_drop = bevel_len * rad.sin();

    // Closed pentagon in XZ plane (y = 0), extruded along +Y so top face has normal +Z
    // and beveled face has normal (+sin(rad), 0, +cos(rad)), giving dihedral angle == acute_deg.
    let p0 = builder::vertex(Point3::new(0.0, 0.0, 0.0));
    let p1 = builder::vertex(Point3::new(base_x, 0.0, 0.0));
    let p2 = builder::vertex(Point3::new(base_x, 0.0, height_z - bevel_drop));
    let p3 = builder::vertex(Point3::new(base_x - bevel_run, 0.0, height_z));
    let p4 = builder::vertex(Point3::new(0.0, 0.0, height_z));
    let wire: Wire = vec![
        builder::line(&p0, &p1),
        builder::line(&p1, &p2),
        builder::line(&p2, &p3),
        builder::line(&p3, &p4),
        builder::line(&p4, &p0),
    ]
    .into();
    let front_face: Face = builder::try_attach_plane(vec![wire])
        .map_err(|e| StepError::Execution(format!("beveled front face: {e}")))?;
    let solid: Solid = builder::extrude(&front_face, Vector3::new(0.0, depth_y, 0.0));
    serialize_solid_step(solid, "beveled_block.step")
}

/// Builds a manifold STEP plate `[0..lx] × [0..ly] × [0..lz]` with a centered rectangular pocket
/// inset by `pkt_margin` on all 4 sides to depth `pkt_depth`.
pub fn build_pocketed_plate_step(
    lx: f64,
    ly: f64,
    lz: f64,
    pkt_margin: f64,
    pkt_depth: f64,
) -> Result<String, StepError> {
    let v0 = builder::vertex(Point3::new(0.0, 0.0, 0.0));
    let v1 = builder::vertex(Point3::new(lx, 0.0, 0.0));
    let v2 = builder::vertex(Point3::new(lx, ly, 0.0));
    let v3 = builder::vertex(Point3::new(0.0, ly, 0.0));
    let outer_wire: Wire = vec![
        builder::line(&v0, &v1),
        builder::line(&v1, &v2),
        builder::line(&v2, &v3),
        builder::line(&v3, &v0),
    ]
    .into();
    let base_face = builder::try_attach_plane(vec![outer_wire])
        .map_err(|e| StepError::Execution(format!("pocket plate base: {e}")))?;
    let base_solid = builder::extrude(&base_face, Vector3::new(0.0, 0.0, lz));
    let mut shell_faces: Vec<Face> = base_solid
        .into_boundaries()
        .into_iter()
        .next()
        .ok_or_else(|| StepError::Execution("missing pocket plate shell".to_string()))?
        .into_iter()
        .collect();
    let old_top = shell_faces
        .pop()
        .ok_or_else(|| StepError::Execution("empty pocket plate shell".to_string()))?;
    let mut top_wires = old_top.boundaries();

    let z_floor = lz - pkt_depth;
    let p0 = builder::vertex(Point3::new(pkt_margin, pkt_margin, z_floor));
    let p1 = builder::vertex(Point3::new(lx - pkt_margin, pkt_margin, z_floor));
    let p2 = builder::vertex(Point3::new(lx - pkt_margin, ly - pkt_margin, z_floor));
    let p3 = builder::vertex(Point3::new(pkt_margin, ly - pkt_margin, z_floor));
    let pkt_wire: Wire = vec![
        builder::line(&p0, &p1),
        builder::line(&p1, &p2),
        builder::line(&p2, &p3),
        builder::line(&p3, &p0),
    ]
    .into();
    let pkt_floor = builder::try_attach_plane(vec![pkt_wire])
        .map_err(|e| StepError::Execution(format!("pocket floor plane: {e}")))?;
    let pkt_plug = builder::extrude(&pkt_floor, Vector3::new(0.0, 0.0, pkt_depth));
    let mut pkt_faces: Vec<Face> = pkt_plug
        .into_boundaries()
        .into_iter()
        .next()
        .ok_or_else(|| StepError::Execution("missing pocket plug".to_string()))?
        .into_iter()
        .collect();
    let pkt_top = pkt_faces
        .pop()
        .ok_or_else(|| StepError::Execution("empty pocket plug".to_string()))?;
    for f in pkt_faces {
        shell_faces.push(f.inverse());
    }
    let pkt_mouth = pkt_top
        .boundaries()
        .into_iter()
        .next()
        .ok_or_else(|| StepError::Execution("missing pocket mouth wire".to_string()))?;
    top_wires.push(pkt_mouth.inverse());

    let new_top = builder::try_attach_plane(top_wires)
        .map_err(|e| StepError::Execution(format!("pocket top face: {e}")))?;
    shell_faces.push(new_top);

    let shell: Shell = shell_faces.into();
    let solid = Solid::try_new(vec![shell])
        .map_err(|e| StepError::Execution(format!("non-manifold pocketed plate: {e}")))?;
    serialize_solid_step(solid, "bdd_pocketed_plate.step")
}

/// Builds a manifold stepped plate rotated by `tilt_x_deg` around X then `tilt_z_deg` around Z,
/// with a top counterbore cavity so the uncut bottom face is strictly the largest planar face.
pub fn build_tilted_stepped_plate_step(
    size_xyz: [f64; 3],
    tilt_x_deg: f64,
    tilt_z_deg: f64,
) -> Result<String, StepError> {
    let [lx, ly, lz] = size_xyz;
    let v0 = builder::vertex(Point3::new(0.0, 0.0, 0.0));
    let v1 = builder::vertex(Point3::new(lx, 0.0, 0.0));
    let v2 = builder::vertex(Point3::new(lx, ly, 0.0));
    let v3 = builder::vertex(Point3::new(0.0, ly, 0.0));
    let outer_wire: Wire = vec![
        builder::line(&v0, &v1),
        builder::line(&v1, &v2),
        builder::line(&v2, &v3),
        builder::line(&v3, &v0),
    ]
    .into();

    let cx = 0.5 * lx;
    let cy = 0.5 * ly;
    let r_cb = 8.0_f64.min(0.2 * ly);
    let cb_depth = (0.3 * lz).clamp(2.0, lz - 2.0);
    let z_floor = lz - cb_depth;

    let bottom_face: Face = builder::try_attach_plane(vec![outer_wire])
        .map_err(|e| StepError::Execution(format!("tilted bottom face: {e}")))?;
    let base_solid: Solid = builder::extrude(&bottom_face, Vector3::new(0.0, 0.0, lz));
    let mut base_faces: Vec<Face> = base_solid
        .into_boundaries()
        .into_iter()
        .next()
        .ok_or_else(|| StepError::Execution("missing base shell".to_string()))?
        .into_iter()
        .collect();
    let old_top = base_faces
        .pop()
        .ok_or_else(|| StepError::Execution("missing top face".to_string()))?;

    let cb_seed = builder::vertex(Point3::new(cx + r_cb, cy, z_floor));
    let cb_floor_wire: Wire = builder::revolve(
        &cb_seed,
        Point3::new(cx, cy, z_floor),
        Vector3::unit_z(),
        SweepAngle::Closed,
        2,
    );
    let cb_floor_cap = builder::try_attach_plane(vec![cb_floor_wire])
        .map_err(|e| StepError::Execution(format!("cb floor plane: {e}")))?;
    let cb_plug = builder::extrude(&cb_floor_cap, Vector3::new(0.0, 0.0, cb_depth));
    let mut cb_faces: Vec<Face> = cb_plug
        .into_boundaries()
        .into_iter()
        .next()
        .ok_or_else(|| StepError::Execution("missing cb shell".to_string()))?
        .into_iter()
        .collect();
    let cb_top_cap = cb_faces
        .pop()
        .ok_or_else(|| StepError::Execution("missing cb top cap".to_string()))?;
    let cb_mouth_wire = cb_top_cap
        .boundaries()
        .into_iter()
        .next()
        .ok_or_else(|| StepError::Execution("missing cb mouth wire".to_string()))?;

    let mut top_wires = old_top.into_boundaries();
    top_wires.push(cb_mouth_wire.inverse());
    let new_top = builder::try_attach_plane(top_wires)
        .map_err(|e| StepError::Execution(format!("tilted top face with pocket: {e}")))?;

    let mut all_faces = base_faces;
    all_faces.push(new_top);
    for f in cb_faces {
        all_faces.push(f.inverse());
    }
    let shell: Shell = all_faces.into();
    let solid = Solid::try_new(vec![shell])
        .map_err(|e| StepError::Execution(format!("tilted solid non-manifold: {e}")))?;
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

    serialize_solid_step(solid, "tilted_part.step")
}

// ── 2. Binary STL, Box Meshes & Rotary Shaft Lofts ───────────────────────────────────────────────

/// Encodes triangles given in double-precision [`DVec3`] coordinates into binary STL bytes.
#[must_use]
pub fn encode_binary_stl(tris: &[[DVec3; 3]]) -> Vec<u8> {
    let mut out = Vec::with_capacity(84 + tris.len() * 50);
    out.extend_from_slice(&[0u8; 80]);
    out.extend_from_slice(&(tris.len() as u32).to_le_bytes());
    for &[a, b, c] in tris {
        let n = (b - a).cross(c - a).normalize_or_zero();
        for v in [n, a, b, c] {
            out.extend_from_slice(&(v.x as f32).to_le_bytes());
            out.extend_from_slice(&(v.y as f32).to_le_bytes());
            out.extend_from_slice(&(v.z as f32).to_le_bytes());
        }
        out.extend_from_slice(&0u16.to_le_bytes());
    }
    out
}

/// Encodes triangles given in single-precision `[f32; 3]` coordinates into binary STL bytes.
#[must_use]
pub fn encode_binary_stl_f32(tris: &[[[f32; 3]; 3]]) -> Vec<u8> {
    let mut out = Vec::with_capacity(84 + tris.len() * 50);
    out.extend_from_slice(&[0u8; 80]);
    out.extend_from_slice(&(tris.len() as u32).to_le_bytes());
    for &[a, b, c] in tris {
        let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let ac = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let nx = ab[1] * ac[2] - ab[2] * ac[1];
        let ny = ab[2] * ac[0] - ab[0] * ac[2];
        let nz = ab[0] * ac[1] - ab[1] * ac[0];
        let len = (nx * nx + ny * ny + nz * nz).sqrt().max(1e-12);
        for v in [nx / len, ny / len, nz / len] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for pt in [a, b, c] {
            for v in pt {
                out.extend_from_slice(&v.to_le_bytes());
            }
        }
        out.extend_from_slice(&0u16.to_le_bytes());
    }
    out
}

/// Appends 12 outward-wound triangles for the axis-aligned box `[x0..x1] × [y0..y1] × [z0..z1]`.
pub fn push_box_tris(
    tris: &mut Vec<[DVec3; 3]>,
    x0: f64,
    y0: f64,
    z0: f64,
    x1: f64,
    y1: f64,
    z1: f64,
) {
    let v = [
        DVec3::new(x0, y0, z0),
        DVec3::new(x1, y0, z0),
        DVec3::new(x1, y1, z0),
        DVec3::new(x0, y1, z0),
        DVec3::new(x0, y0, z1),
        DVec3::new(x1, y0, z1),
        DVec3::new(x1, y1, z1),
        DVec3::new(x0, y1, z1),
    ];
    let quads = [
        [0, 3, 2, 1], // -Z
        [4, 5, 6, 7], // +Z
        [0, 1, 5, 4], // -Y
        [2, 3, 7, 6], // +Y
        [0, 4, 7, 3], // -X
        [1, 2, 6, 5], // +X
    ];
    tris.reserve(12);
    for [a, b, c, d] in quads {
        tris.push([v[a], v[b], v[c]]);
        tris.push([v[a], v[c], v[d]]);
    }
}

/// Builds 12 outward-wound triangles for an axis-aligned box `[0..sx] × [0..sy] × [0..sz]`.
#[must_use]
pub fn box_triangles(size: [f64; 3]) -> Vec<[DVec3; 3]> {
    let mut tris = Vec::with_capacity(12);
    push_box_tris(&mut tris, 0.0, 0.0, 0.0, size[0], size[1], size[2]);
    tris
}

/// Builds watertight binary STL bytes for the axis-aligned box `[x0..x1] × [y0..y1] × [z0..z1]`.
#[must_use]
pub fn box_stl_bytes(x0: f64, y0: f64, z0: f64, x1: f64, y1: f64, z1: f64) -> Vec<u8> {
    let mut tris = Vec::with_capacity(12);
    push_box_tris(&mut tris, x0, y0, z0, x1, y1, z1);
    encode_binary_stl(&tris)
}

/// Lofts a watertight binary STL of an X-axis rotary solid spanning `[x0, x1]` whose radial
/// profile is defined by `radius_at(x, theta)`.
#[must_use]
pub fn build_rotary_surface_stl_bytes(
    x0: f64,
    x1: f64,
    n_u: usize,
    n_th: usize,
    radius_at: impl Fn(f64, f64) -> f64,
) -> Vec<u8> {
    let dx = (x1 - x0) / n_u as f64;
    let dth = std::f64::consts::TAU / n_th as f64;
    let pt = |x: f64, th: f64| -> DVec3 {
        let r = radius_at(x, th);
        DVec3::new(x, r * th.cos(), r * th.sin())
    };

    let mut tris: Vec<[DVec3; 3]> = Vec::with_capacity(n_u * n_th * 2 + n_th * 2);
    for iu in 0..n_u {
        let u0 = x0 + iu as f64 * dx;
        let u1 = x0 + (iu + 1) as f64 * dx;
        for ith in 0..n_th {
            let th0 = ith as f64 * dth;
            let th1 = ((ith + 1) % n_th) as f64 * dth;
            let p00 = pt(u0, th0);
            let p10 = pt(u1, th0);
            let p11 = pt(u1, th1);
            let p01 = pt(u0, th1);
            tris.push([p00, p10, p11]);
            tris.push([p00, p11, p01]);
        }
    }

    let c_neg = DVec3::new(x0, 0.0, 0.0);
    let c_pos = DVec3::new(x1, 0.0, 0.0);
    for ith in 0..n_th {
        let th0 = ith as f64 * dth;
        let th1 = ((ith + 1) % n_th) as f64 * dth;
        tris.push([c_neg, pt(x0, th1), pt(x0, th0)]);
        tris.push([c_pos, pt(x1, th0), pt(x1, th1)]);
    }

    encode_binary_stl(&tris)
}

/// Builds a watertight binary STL of a lobed/tapered rotary shaft centered along the X axis
/// (`X ∈ [-len/2, +len/2]`, radial envelope `<= base_r + lobe_amp`).
#[must_use]
pub fn build_rotary_shaft_stl(
    len_mm: f64,
    base_r_mm: f64,
    lobe_amp_mm: f64,
    n_u: usize,
    n_th: usize,
) -> Vec<u8> {
    let half_l = 0.5 * len_mm;
    build_rotary_surface_stl_bytes(-half_l, half_l, n_u, n_th, |u, th| {
        let u_norm = (u / half_l).clamp(-1.0, 1.0);
        let axial_env = 0.5 * (1.0 + (std::f64::consts::PI * u_norm).cos());
        let lobe = 0.5 * (1.0 + (2.0 * th).cos());
        base_r_mm + lobe_amp_mm * axial_env * lobe
    })
}

/// Builds a closed watertight binary STL buffer for a smooth sculpted cosine dome centered at
/// `(0, 0)` spanning `[-lx/2..lx/2] × [-ly/2..ly/2]` rising from `base_h` to `base_h + amp`.
#[must_use]
pub fn build_curved_dome_stl(lx: f64, ly: f64, base_h: f64, amp: f64, grid_n: usize) -> Vec<u8> {
    let half_x = 0.5 * lx;
    let half_y = 0.5 * ly;
    let dx = lx / grid_n as f64;
    let dy = ly / grid_n as f64;
    let top_z = |x: f64, y: f64| -> f64 {
        let nx = (x / half_x).clamp(-1.0, 1.0);
        let ny = (y / half_y).clamp(-1.0, 1.0);
        let cx = 0.5 * (1.0 + (PI * nx).cos());
        let cy = 0.5 * (1.0 + (PI * ny).cos());
        base_h + amp * cx * cy
    };

    let mut tris: Vec<[DVec3; 3]> = Vec::new();
    for iy in 0..grid_n {
        let y0 = -half_y + iy as f64 * dy;
        let y1 = y0 + dy;
        for ix in 0..grid_n {
            let x0 = -half_x + ix as f64 * dx;
            let x1 = x0 + dx;
            let p00 = DVec3::new(x0, y0, top_z(x0, y0));
            let p10 = DVec3::new(x1, y0, top_z(x1, y0));
            let p11 = DVec3::new(x1, y1, top_z(x1, y1));
            let p01 = DVec3::new(x0, y1, top_z(x0, y1));
            tris.push([p00, p10, p11]);
            tris.push([p00, p11, p01]);
        }
    }

    // Bottom face (Z = 0, outward -Z)
    let b00 = DVec3::new(-half_x, -half_y, 0.0);
    let b10 = DVec3::new(half_x, -half_y, 0.0);
    let b11 = DVec3::new(half_x, half_y, 0.0);
    let b01 = DVec3::new(-half_x, half_y, 0.0);
    tris.push([b00, b11, b10]);
    tris.push([b00, b01, b11]);

    // 4 vertical perimeter walls
    for i in 0..grid_n {
        let x0 = -half_x + i as f64 * dx;
        let x1 = x0 + dx;
        // Front (y = -half_y)
        tris.push([
            DVec3::new(x0, -half_y, 0.0),
            DVec3::new(x1, -half_y, 0.0),
            DVec3::new(x1, -half_y, top_z(x1, -half_y)),
        ]);
        tris.push([
            DVec3::new(x0, -half_y, 0.0),
            DVec3::new(x1, -half_y, top_z(x1, -half_y)),
            DVec3::new(x0, -half_y, top_z(x0, -half_y)),
        ]);
        // Back (y = +half_y)
        tris.push([
            DVec3::new(x1, half_y, 0.0),
            DVec3::new(x0, half_y, 0.0),
            DVec3::new(x0, half_y, top_z(x0, half_y)),
        ]);
        tris.push([
            DVec3::new(x1, half_y, 0.0),
            DVec3::new(x0, half_y, top_z(x0, half_y)),
            DVec3::new(x1, half_y, top_z(x1, half_y)),
        ]);

        let y0 = -half_y + i as f64 * dy;
        let y1 = y0 + dy;
        // Left (x = -half_x)
        tris.push([
            DVec3::new(-half_x, y1, 0.0),
            DVec3::new(-half_x, y0, 0.0),
            DVec3::new(-half_x, y0, top_z(-half_x, y0)),
        ]);
        tris.push([
            DVec3::new(-half_x, y1, 0.0),
            DVec3::new(-half_x, y0, top_z(-half_x, y0)),
            DVec3::new(-half_x, y1, top_z(-half_x, y1)),
        ]);
        // Right (x = +half_x)
        tris.push([
            DVec3::new(half_x, y0, 0.0),
            DVec3::new(half_x, y1, 0.0),
            DVec3::new(half_x, y1, top_z(half_x, y1)),
        ]);
        tris.push([
            DVec3::new(half_x, y0, 0.0),
            DVec3::new(half_x, y1, top_z(half_x, y1)),
            DVec3::new(half_x, y0, top_z(half_x, y0)),
        ]);
    }

    encode_binary_stl(&tris)
}

/// Lofts a sequence of equal-length closed rings along X, seals both endcaps around `(c0, c1)`,
/// and encodes the resulting watertight mesh to binary STL bytes.
#[must_use]
pub fn loft_x_rings_stl_bytes(rings: &[Vec<DVec3>], c0: DVec3, c1: DVec3) -> Vec<u8> {
    if rings.len() < 2 || rings[0].is_empty() {
        return encode_binary_stl(&[]);
    }
    let n_seg = rings[0].len();
    let mut tris = Vec::with_capacity((rings.len() - 1) * n_seg * 2 + n_seg * 2);
    for s in 0..(rings.len() - 1) {
        let ra = &rings[s];
        let rb = &rings[s + 1];
        for i in 0..n_seg {
            let j = (i + 1) % n_seg;
            tris.push([ra[i], ra[j], rb[j]]);
            tris.push([ra[i], rb[j], rb[i]]);
        }
    }
    let last_ring = &rings[rings.len() - 1];
    for i in 0..n_seg {
        let j = (i + 1) % n_seg;
        tris.push([c0, rings[0][j], rings[0][i]]);
        tris.push([c1, last_ring[i], last_ring[j]]);
    }
    encode_binary_stl(&tris)
}

fn circle_ring_x(x: f64, cy: f64, cz: f64, r: f64, n_seg: usize) -> Vec<DVec3> {
    (0..n_seg)
        .map(|i| {
            let ang = TAU * (i as f64) / (n_seg as f64);
            DVec3::new(x, cy + r * ang.cos(), cz + r * ang.sin())
        })
        .collect()
}

fn stadium_ring_x(x: f64, z_half_span: f64, r: f64, n_seg: usize) -> Vec<DVec3> {
    let half = n_seg / 2;
    let mut pts = Vec::with_capacity(n_seg);
    for i in 0..n_seg {
        if i < half {
            let ang = ((i as f64) / (half as f64)) * PI;
            pts.push(DVec3::new(x, r * ang.cos(), z_half_span + r * ang.sin()));
        } else {
            let ang = PI + (((i - half) as f64) / ((n_seg - half) as f64)) * PI;
            pts.push(DVec3::new(x, r * ang.cos(), -z_half_span + r * ang.sin()));
        }
    }
    pts
}

/// Builds a watertight binary STL of a stepped 2-throw rotary crankshaft (`X ∈ [-26, 26]`).
#[must_use]
pub fn build_box_crankshaft_stl() -> Vec<u8> {
    let profile: &[(f64, f64, f64, f64)] = &[
        (-26.0, 0.0, 0.0, 8.0),
        (-18.0, 0.0, 0.0, 8.0),
        (-18.0, 0.0, 2.0, 16.0),
        (-12.0, 0.0, 2.0, 16.0),
        (-12.0, 0.0, 9.0, 5.0),
        (-2.0, 0.0, 9.0, 5.0),
        (-2.0, 0.0, 0.0, 16.0),
        (2.0, 0.0, 0.0, 16.0),
        (2.0, 0.0, -9.0, 5.0),
        (12.0, 0.0, -9.0, 5.0),
        (12.0, 0.0, -2.0, 16.0),
        (18.0, 0.0, -2.0, 16.0),
        (18.0, 0.0, 0.0, 8.0),
        (26.0, 0.0, 0.0, 8.0),
    ];
    let n_seg = 48usize;
    let rings: Vec<Vec<DVec3>> = profile
        .iter()
        .map(|&(x, cy, cz, r)| circle_ring_x(x, cy, cz, r, n_seg))
        .collect();
    let first = profile[0];
    let last = profile[profile.len() - 1];
    loft_x_rings_stl_bytes(
        &rings,
        DVec3::new(first.0, first.1, first.2),
        DVec3::new(last.0, last.1, last.2),
    )
}

/// Builds a watertight binary STL of an eccentric-throw rotary crankshaft with stadium counterweights
/// (`X ∈ [8, 60]`).
#[must_use]
pub fn build_eccentric_throw_crankshaft_stl() -> Vec<u8> {
    let n_seg = 64usize;
    let rings: Vec<Vec<DVec3>> = vec![
        circle_ring_x(8.0, 0.0, -10.0, 7.5, n_seg),
        circle_ring_x(18.0, 0.0, -10.0, 7.5, n_seg),
        stadium_ring_x(18.0, 10.0, 8.0, n_seg),
        stadium_ring_x(24.0, 10.0, 8.0, n_seg),
        circle_ring_x(24.0, 0.0, 10.0, 7.5, n_seg),
        circle_ring_x(44.0, 0.0, 10.0, 7.5, n_seg),
        stadium_ring_x(44.0, 10.0, 8.0, n_seg),
        stadium_ring_x(50.0, 10.0, 8.0, n_seg),
        circle_ring_x(50.0, 0.0, -10.0, 7.5, n_seg),
        circle_ring_x(60.0, 0.0, -10.0, 7.5, n_seg),
    ];
    loft_x_rings_stl_bytes(
        &rings,
        DVec3::new(8.0, 0.0, -10.0),
        DVec3::new(60.0, 0.0, -10.0),
    )
}

/// Appends outward-wound triangles for an X-axis cylinder spanning `[x_min, x_max]` centered at
/// `(cy, cz)` with radius `radius` and `segs` radial facets (including both endcaps).
pub fn push_x_cylinder_tris(
    tris: &mut Vec<[DVec3; 3]>,
    x_min: f64,
    x_max: f64,
    cy: f64,
    cz: f64,
    radius: f64,
    segs: usize,
) {
    let c0 = DVec3::new(x_min, cy, cz);
    let c1 = DVec3::new(x_max, cy, cz);
    for i in 0..segs {
        let a0 = TAU * (i as f64) / (segs as f64);
        let a1 = TAU * ((i + 1) % segs) as f64 / (segs as f64);
        let p00 = DVec3::new(x_min, cy + radius * a0.cos(), cz + radius * a0.sin());
        let p01 = DVec3::new(x_min, cy + radius * a1.cos(), cz + radius * a1.sin());
        let p10 = DVec3::new(x_max, cy + radius * a0.cos(), cz + radius * a0.sin());
        let p11 = DVec3::new(x_max, cy + radius * a1.cos(), cz + radius * a1.sin());
        tris.push([p00, p10, p11]);
        tris.push([p00, p11, p01]);
        tris.push([c0, p01, p00]);
        tris.push([c1, p10, p11]);
    }
}

/// Builds a minimal ASCII DXF document with:
/// - `$INSUNITS = 4` (mm) so an explicit inch override can be verified,
/// - `ARTWORK` outer rectangle `[0..outer_w_in] × [0..outer_h_in]` with endpoint gap `gap_in`,
/// - `ARTWORK` centered inner island rectangle `island_w_in × island_h_in`,
/// - `DEFPOINTS` non-printing oversized border outside the artwork bounds.
#[must_use]
pub fn build_synthetic_dxf_bytes(
    outer_w_in: f64,
    outer_h_in: f64,
    island_w_in: f64,
    island_h_in: f64,
    gap_in: f64,
) -> Vec<u8> {
    let mut s = String::new();
    s.push_str("0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n");
    s.push_str("0\nSECTION\n2\nENTITIES\n");

    let push_line = |buf: &mut String, layer: &str, x0: f64, y0: f64, x1: f64, y1: f64| {
        let _ = write!(
            buf,
            "0\nLINE\n8\n{layer}\n10\n{x0:.8}\n20\n{y0:.8}\n30\n0.0\n11\n{x1:.8}\n21\n{y1:.8}\n31\n0.0\n"
        );
    };

    // Outer rectangle with deliberate small endpoint gap at (0, 0) -> (0, gap_in)
    push_line(&mut s, "ARTWORK", 0.0, 0.0, outer_w_in, 0.0);
    push_line(&mut s, "ARTWORK", outer_w_in, 0.0, outer_w_in, outer_h_in);
    push_line(&mut s, "ARTWORK", outer_w_in, outer_h_in, 0.0, outer_h_in);
    push_line(&mut s, "ARTWORK", 0.0, outer_h_in, 0.0, gap_in);

    // Centered closed inner island on ARTWORK
    let ix0 = 0.5 * (outer_w_in - island_w_in);
    let iy0 = 0.5 * (outer_h_in - island_h_in);
    let ix1 = ix0 + island_w_in;
    let iy1 = iy0 + island_h_in;
    push_line(&mut s, "ARTWORK", ix0, iy0, ix1, iy0);
    push_line(&mut s, "ARTWORK", ix1, iy0, ix1, iy1);
    push_line(&mut s, "ARTWORK", ix1, iy1, ix0, iy1);
    push_line(&mut s, "ARTWORK", ix0, iy1, ix0, iy0);

    // Oversized non-printing helper frame on DEFPOINTS (must be omitted)
    let pad = 25.0;
    push_line(&mut s, "DEFPOINTS", -pad, -pad, outer_w_in + pad, -pad);
    push_line(
        &mut s,
        "DEFPOINTS",
        outer_w_in + pad,
        -pad,
        outer_w_in + pad,
        outer_h_in + pad,
    );
    push_line(
        &mut s,
        "DEFPOINTS",
        outer_w_in + pad,
        outer_h_in + pad,
        -pad,
        outer_h_in + pad,
    );
    push_line(&mut s, "DEFPOINTS", -pad, outer_h_in + pad, -pad, -pad);

    s.push_str("0\nENDSEC\n0\nEOF\n");
    s.into_bytes()
}

// ── 3. 2D Polylines & Rectangular Sketches ───────────────────────────────────────────────────────

/// Builds a closed polygonal [`ArcPolyline2D`] connecting `verts` in order and closing back to `verts[0]`.
#[must_use]
pub fn closed_polygon_polyline(verts: &[DVec2]) -> ArcPolyline2D {
    let n = verts.len();
    if n < 2 {
        return ArcPolyline2D {
            segments: Vec::new(),
            closed: true,
        };
    }
    let mut segs = Vec::with_capacity(n);
    for i in 0..n {
        segs.push(ArcSegment2D::Line {
            start: verts[i],
            end: verts[(i + 1) % n],
        });
    }
    ArcPolyline2D {
        segments: segs,
        closed: true,
    }
}

/// Builds an open [`ArcPolyline2D`] connecting consecutive vertices in `verts`.
#[must_use]
pub fn open_polyline(verts: &[DVec2]) -> ArcPolyline2D {
    let mut segs = Vec::with_capacity(verts.len().saturating_sub(1));
    for pair in verts.windows(2) {
        segs.push(ArcSegment2D::Line {
            start: pair[0],
            end: pair[1],
        });
    }
    ArcPolyline2D {
        segments: segs,
        closed: false,
    }
}

/// Builds a closed counter-clockwise rectangular [`ArcPolyline2D`] for `[x0..x1] × [y0..y1]`.
#[must_use]
pub fn rect_ccw_polyline(x0: f64, y0: f64, x1: f64, y1: f64) -> ArcPolyline2D {
    closed_polygon_polyline(&[
        DVec2::new(x0, y0),
        DVec2::new(x1, y0),
        DVec2::new(x1, y1),
        DVec2::new(x0, y1),
    ])
}

/// Builds a closed counter-clockwise rectangular [`ArcPolyline2D`] centered at `(cx, cy)`
/// with dimensions `width × height`.
#[must_use]
pub fn rect_ccw_centered(cx: f64, cy: f64, width: f64, height: f64) -> ArcPolyline2D {
    let hx = 0.5 * width;
    let hy = 0.5 * height;
    rect_ccw_polyline(cx - hx, cy - hy, cx + hx, cy + hy)
}

/// Builds a [`SketchLayer`] containing a single front-left anchored rectangle entity (`id = "rect_1"`)
/// spanning `[x_min .. x_min + width] × [y_min .. y_min + height]` with regions rebuilt.
#[must_use]
pub fn make_rect_sketch(
    id: &str,
    name: &str,
    setup_id: &str,
    x_min: f64,
    y_min: f64,
    width: f64,
    height: f64,
) -> SketchLayer {
    let mut sk = SketchLayer::new(id, name, setup_id);
    sk.entities.push(SketchEntityEntry {
        id: "rect_1".to_string(),
        name: name.to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::FrontLeft,
            x: ParamLength::from_mm(x_min),
            y: ParamLength::from_mm(y_min),
            width: ParamLength::from_mm(width),
            height: ParamLength::from_mm(height),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
        },
    });
    sk.rebuild_regions(None);
    sk
}

/// Builds a [`SketchLayer`] containing a single center-anchored rectangle entity (`id = "rect_1"`)
/// centered at `(cx, cy)` with dimensions `width × height` and regions rebuilt.
#[must_use]
pub fn make_centered_rect_sketch(
    id: &str,
    name: &str,
    setup_id: &str,
    cx: f64,
    cy: f64,
    width: f64,
    height: f64,
) -> SketchLayer {
    let mut sk = SketchLayer::new(id, name, setup_id);
    sk.entities.push(SketchEntityEntry {
        id: "rect_1".to_string(),
        name: name.to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::Center,
            x: ParamLength::from_mm(cx),
            y: ParamLength::from_mm(cy),
            width: ParamLength::from_mm(width),
            height: ParamLength::from_mm(height),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
        },
    });
    sk.rebuild_regions(None);
    sk
}

// ── 4. Stored ZIP & IEEE CRC-32 ──────────────────────────────────────────────────────────────────

/// Computes standard IEEE 802.3 CRC-32 (polynomial `0xEDB8_8320`, reflected).
#[must_use]
pub fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFF_u32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// Builds a minimal valid uncompressed (Store, method 0) ZIP archive in memory from
/// `(entry_name, bytes)` pairs with zero extra crate dependencies.
#[must_use]
pub fn build_stored_zip_bytes(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central_dir = Vec::new();

    for &(name, data) in entries {
        let local_offset = out.len() as u32;
        let name_bytes = name.as_bytes();
        let name_len = name_bytes.len() as u16;
        let crc = crc32_ieee(data);
        let size = data.len() as u32;

        // Local file header (30 bytes + filename + data)
        out.extend_from_slice(&0x0403_4B50_u32.to_le_bytes());
        out.extend_from_slice(&20_u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0_u16.to_le_bytes()); // flags
        out.extend_from_slice(&0_u16.to_le_bytes()); // method = STORED
        out.extend_from_slice(&0_u16.to_le_bytes()); // mod time
        out.extend_from_slice(&0_u16.to_le_bytes()); // mod date
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes()); // extra len
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        // Central directory header (46 bytes + filename)
        central_dir.extend_from_slice(&0x0201_4B50_u32.to_le_bytes());
        central_dir.extend_from_slice(&20_u16.to_le_bytes()); // version made by
        central_dir.extend_from_slice(&20_u16.to_le_bytes()); // version needed
        central_dir.extend_from_slice(&0_u16.to_le_bytes()); // flags
        central_dir.extend_from_slice(&0_u16.to_le_bytes()); // method = STORED
        central_dir.extend_from_slice(&0_u16.to_le_bytes()); // mod time
        central_dir.extend_from_slice(&0_u16.to_le_bytes()); // mod date
        central_dir.extend_from_slice(&crc.to_le_bytes());
        central_dir.extend_from_slice(&size.to_le_bytes());
        central_dir.extend_from_slice(&size.to_le_bytes());
        central_dir.extend_from_slice(&name_len.to_le_bytes());
        central_dir.extend_from_slice(&0_u16.to_le_bytes()); // extra len
        central_dir.extend_from_slice(&0_u16.to_le_bytes()); // comment len
        central_dir.extend_from_slice(&0_u16.to_le_bytes()); // disk start
        central_dir.extend_from_slice(&0_u16.to_le_bytes()); // internal attrs
        central_dir.extend_from_slice(&0_u32.to_le_bytes()); // external attrs
        central_dir.extend_from_slice(&local_offset.to_le_bytes());
        central_dir.extend_from_slice(name_bytes);
    }

    let cd_offset = out.len() as u32;
    let cd_size = central_dir.len() as u32;
    let count = entries.len() as u16;
    out.extend_from_slice(&central_dir);

    // End of central directory record (22 bytes)
    out.extend_from_slice(&0x0605_4B50_u32.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes()); // disk number
    out.extend_from_slice(&0_u16.to_le_bytes()); // start disk
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes()); // comment len
    out
}

/// Helper emitting a closed 6-face axis-aligned rectangular `CLOSED_SHELL` in STEP AP214 syntax
/// with all entity IDs offset by `base` (consumes `base..base+160`) and returns the `CLOSED_SHELL`
/// entity ID (`base + 100`). Requires directions/vectors `#21..#24` and `#101..#109` to be defined.
fn emit_step_box_closed_shell(
    out: &mut String,
    base: u32,
    origin: [f64; 3],
    size: [f64; 3],
) -> u32 {
    use std::fmt::Write as _;
    let [x0, y0, z0] = origin;
    let [lx, ly, lz] = size;
    let x1 = x0 + lx;
    let y1 = y0 + ly;
    let z1 = z0 + lz;

    let p = base;
    let v = base + 10;
    let ln = base + 20;
    let ec = base + 40;
    let sh = base + 100;
    let af = base + 101;
    let fb = base + 111;
    let pl = base + 121;
    let el = base + 131;
    let oe = base + 141;
    let ax = base + 171;

    let _ = writeln!(
        out,
        "#{} = CARTESIAN_POINT('',({x0:.6},{y0:.6},{z0:.6}));",
        p
    );
    let _ = writeln!(
        out,
        "#{} = CARTESIAN_POINT('',({x1:.6},{y0:.6},{z0:.6}));",
        p + 1
    );
    let _ = writeln!(
        out,
        "#{} = CARTESIAN_POINT('',({x1:.6},{y1:.6},{z0:.6}));",
        p + 2
    );
    let _ = writeln!(
        out,
        "#{} = CARTESIAN_POINT('',({x0:.6},{y1:.6},{z0:.6}));",
        p + 3
    );
    let _ = writeln!(
        out,
        "#{} = CARTESIAN_POINT('',({x0:.6},{y0:.6},{z1:.6}));",
        p + 4
    );
    let _ = writeln!(
        out,
        "#{} = CARTESIAN_POINT('',({x1:.6},{y0:.6},{z1:.6}));",
        p + 5
    );
    let _ = writeln!(
        out,
        "#{} = CARTESIAN_POINT('',({x1:.6},{y1:.6},{z1:.6}));",
        p + 6
    );
    let _ = writeln!(
        out,
        "#{} = CARTESIAN_POINT('',({x0:.6},{y1:.6},{z1:.6}));",
        p + 7
    );
    for i in 0..8 {
        let _ = writeln!(out, "#{} = VERTEX_POINT('',#{});", v + i, p + i);
    }

    // 12 edges
    let edges: [(u32, u32, u32, u32); 12] = [
        (0, 1, 0, 104),
        (1, 2, 1, 105),
        (2, 3, 2, 107),
        (3, 0, 3, 108),
        (4, 5, 4, 104),
        (5, 6, 5, 105),
        (6, 7, 6, 107),
        (7, 4, 7, 108),
        (0, 4, 0, 106),
        (1, 5, 1, 106),
        (2, 6, 2, 106),
        (3, 7, 3, 106),
    ];
    for (i, &(va, vb, pt_i, vec_id)) in edges.iter().enumerate() {
        let idx = i as u32;
        let _ = writeln!(out, "#{} = LINE('',#{},#{vec_id});", ln + idx, p + pt_i);
        let _ = writeln!(
            out,
            "#{} = EDGE_CURVE('',#{},#{},#{},.T.);",
            ec + idx,
            v + va,
            v + vb,
            ln + idx
        );
    }

    let _ = writeln!(
        out,
        "#{sh} = CLOSED_SHELL('',(#{},#{},#{},#{},#{},#{}));",
        af,
        af + 1,
        af + 2,
        af + 3,
        af + 4,
        af + 5
    );

    // 6 planar faces: (edge_indices_and_same_sense[4], origin_pt_i, normal_dir, ref_dir)
    type StepBoxFace = ([(u32, bool); 4], u32, u32, u32);
    let faces: [StepBoxFace; 6] = [
        ([(0, false), (3, false), (2, false), (1, false)], 0, 101, 22), // Bottom -Z
        ([(4, true), (5, true), (6, true), (7, true)], 4, 21, 22),      // Top +Z
        ([(0, true), (9, true), (4, false), (8, false)], 0, 103, 22),   // Front -Y
        ([(1, true), (10, true), (5, false), (9, false)], 1, 22, 24),   // Right +X
        ([(2, true), (11, true), (6, false), (10, false)], 2, 24, 102), // Back +Y
        ([(3, true), (8, true), (7, false), (11, false)], 3, 102, 103), // Left -X
    ];
    for (fi, &(oes, pt_i, norm_id, ref_id)) in faces.iter().enumerate() {
        let f = fi as u32;
        let oe0 = oe + f * 4;
        let _ = writeln!(
            out,
            "#{} = ADVANCED_FACE('',(#{}),#{},.T.);",
            af + f,
            fb + f,
            pl + f
        );
        let _ = writeln!(out, "#{} = FACE_OUTER_BOUND('',#{},.T.);", fb + f, el + f);
        let _ = writeln!(
            out,
            "#{} = EDGE_LOOP('',(#{},#{},#{},#{}));",
            el + f,
            oe0,
            oe0 + 1,
            oe0 + 2,
            oe0 + 3
        );
        for (oi, &(ei, sense)) in oes.iter().enumerate() {
            let s = if sense { ".T." } else { ".F." };
            let _ = writeln!(
                out,
                "#{} = ORIENTED_EDGE('',*,*,#{},{s});",
                oe0 + oi as u32,
                ec + ei
            );
        }
        let _ = writeln!(out, "#{} = PLANE('',#{});", pl + f, ax + f);
        let _ = writeln!(
            out,
            "#{} = AXIS2_PLACEMENT_3D('',#{},#{norm_id},#{ref_id});",
            ax + f,
            p + pt_i
        );
    }
    sh
}

/// Builds a parametric multi-body ISO 10303-21 STEP file containing distinct `MANIFOLD_SOLID_BREP`
/// solid blocks at arbitrary generated `(name, origin_mm, size_mm)` offsets.
pub fn build_parametric_multi_body_step(
    file_name: &str,
    boxes: &[(&str, [f64; 3], [f64; 3])],
) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(boxes.len() * 4096 + 2048);
    let _ = writeln!(out, "ISO-10303-21;");
    let _ = writeln!(out, "HEADER;");
    let _ = writeln!(
        out,
        "FILE_DESCRIPTION(('Parametric Multi-Body STEP'),'2;1');"
    );
    let _ = writeln!(
        out,
        "FILE_NAME('{file_name}','2026-12-13T00:00:00',(''),(''),'ChipCutter','ChipCutter','');"
    );
    let _ = writeln!(
        out,
        "FILE_SCHEMA(('AUTOMOTIVE_DESIGN {{ 1 0 10303 214 1 1 1 1 }}'));"
    );
    let _ = writeln!(out, "ENDSEC;");
    let _ = writeln!(out, "DATA;");
    let _ = writeln!(
        out,
        "#1 = APPLICATION_PROTOCOL_DEFINITION('international standard','automotive_design',2000,#2);"
    );
    let _ = writeln!(
        out,
        "#2 = APPLICATION_CONTEXT('core data for automotive mechanical design processes');"
    );
    let _ = writeln!(out, "#3 = PRODUCT_CONTEXT('',#2,'mechanical');");
    let _ = writeln!(
        out,
        "#4 = PRODUCT_DEFINITION_CONTEXT('part definition',#2,'design');"
    );
    let _ = writeln!(
        out,
        "#10 = PRODUCT('MultiBodyPart','MultiBodyPart','',(#3));"
    );
    let _ = writeln!(out, "#11 = PRODUCT_DEFINITION_FORMATION('','',#10);");
    let _ = writeln!(out, "#12 = PRODUCT_DEFINITION('design','',#11,#4);");
    let _ = writeln!(out, "#13 = PRODUCT_DEFINITION_SHAPE('','',#12);");
    let _ = writeln!(out, "#14 = SHAPE_DEFINITION_REPRESENTATION(#13,#15);");
    let _ = writeln!(out, "#20 = CARTESIAN_POINT('',(0.,0.,0.));");
    let _ = writeln!(out, "#21 = DIRECTION('',(0.,0.,1.));");
    let _ = writeln!(out, "#22 = DIRECTION('',(1.,0.,0.));");
    let _ = writeln!(out, "#24 = DIRECTION('',(0.,1.,0.));");
    let _ = writeln!(out, "#25 = AXIS2_PLACEMENT_3D('origin',#20,#21,#22);");
    let _ = writeln!(out, "#101 = DIRECTION('',(0.,0.,-1.));");
    let _ = writeln!(out, "#102 = DIRECTION('',(-1.,0.,0.));");
    let _ = writeln!(out, "#103 = DIRECTION('',(0.,-1.,0.));");
    let _ = writeln!(out, "#104 = VECTOR('',#22,1.);");
    let _ = writeln!(out, "#105 = VECTOR('',#24,1.);");
    let _ = writeln!(out, "#106 = VECTOR('',#21,1.);");
    let _ = writeln!(out, "#107 = VECTOR('',#102,1.);");
    let _ = writeln!(out, "#108 = VECTOR('',#103,1.);");
    let _ = writeln!(out, "#109 = VECTOR('',#101,1.);");

    let mut solid_ids = Vec::with_capacity(boxes.len());
    for (idx, &(name, origin, size)) in boxes.iter().enumerate() {
        let base = 1000 + (idx as u32) * 300;
        let shell_id = emit_step_box_closed_shell(&mut out, base, origin, size);
        let solid_id = base + 250;
        let _ = writeln!(
            out,
            "#{solid_id} = MANIFOLD_SOLID_BREP('{name}',#{shell_id});"
        );
        solid_ids.push(solid_id);
    }

    let mut items = vec!["#25".to_string()];
    for sid in &solid_ids {
        items.push(format!("#{sid}"));
    }
    let _ = writeln!(
        out,
        "#15 = ADVANCED_BREP_SHAPE_REPRESENTATION('MultiBodyRep',({}),#900);",
        items.join(",")
    );
    let _ = writeln!(
        out,
        "#900 = ( GEOMETRIC_REPRESENTATION_CONTEXT(3) GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#904)) GLOBAL_UNIT_ASSIGNED_CONTEXT((#901,#902,#903)) REPRESENTATION_CONTEXT('Context #1','3D Context') );"
    );
    let _ = writeln!(
        out,
        "#901 = ( LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.) );"
    );
    let _ = writeln!(
        out,
        "#902 = ( NAMED_UNIT(*) PLANE_ANGLE_UNIT() SI_UNIT($,.RADIAN.) );"
    );
    let _ = writeln!(
        out,
        "#903 = ( NAMED_UNIT(*) SI_UNIT($,.STERADIAN.) SOLID_ANGLE_UNIT() );"
    );
    let _ = writeln!(
        out,
        "#904 = UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-07),#901,'distance_accuracy_value','accuracy');"
    );
    let _ = writeln!(out, "ENDSEC;");
    let _ = writeln!(out, "END-ISO-10303-21;");
    out
}

/// Builds a parametric ISO 10303-21 STEP assembly (`NAUO` + `ITEM_DEFINED_TRANSFORMATION`)
/// instantiating a single shared `CLOSED_SHELL` block of `size_mm = [lx, ly, lz]` at every
/// `(instance_name, translate_mm, rot_z_deg)` placement.
pub fn build_parametric_nauo_assembly_step(
    file_name: &str,
    size_mm: [f64; 3],
    instances: &[(&str, [f64; 3], f64)],
) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(4096 + instances.len() * 512);
    let _ = writeln!(out, "ISO-10303-21;");
    let _ = writeln!(out, "HEADER;");
    let _ = writeln!(
        out,
        "FILE_DESCRIPTION(('Parametric NAUO STEP Assembly'),'2;1');"
    );
    let _ = writeln!(
        out,
        "FILE_NAME('{file_name}','2026-12-13T00:00:00',(''),(''),'ChipCutter','ChipCutter','');"
    );
    let _ = writeln!(
        out,
        "FILE_SCHEMA(('AUTOMOTIVE_DESIGN {{ 1 0 10303 214 1 1 1 1 }}'));"
    );
    let _ = writeln!(out, "ENDSEC;");
    let _ = writeln!(out, "DATA;");
    let _ = writeln!(
        out,
        "#1 = APPLICATION_PROTOCOL_DEFINITION('international standard','automotive_design',2000,#2);"
    );
    let _ = writeln!(
        out,
        "#2 = APPLICATION_CONTEXT('core data for automotive mechanical design processes');"
    );
    let _ = writeln!(out, "#3 = PRODUCT_CONTEXT('',#2,'mechanical');");
    let _ = writeln!(
        out,
        "#4 = PRODUCT_DEFINITION_CONTEXT('part definition',#2,'design');"
    );

    let _ = writeln!(out, "#10 = PRODUCT('RootAssy','RootAssy','',(#3));");
    let _ = writeln!(out, "#11 = PRODUCT_DEFINITION_FORMATION('','',#10);");
    let _ = writeln!(out, "#12 = PRODUCT_DEFINITION('design','',#11,#4);");
    let _ = writeln!(out, "#13 = PRODUCT_DEFINITION_SHAPE('','',#12);");
    let _ = writeln!(out, "#14 = SHAPE_DEFINITION_REPRESENTATION(#13,#15);");
    let _ = writeln!(out, "#16 = AXIS2_PLACEMENT_3D('root_origin',#20,#21,#22);");

    let _ = writeln!(out, "#20 = CARTESIAN_POINT('',(0.,0.,0.));");
    let _ = writeln!(out, "#21 = DIRECTION('',(0.,0.,1.));");
    let _ = writeln!(out, "#22 = DIRECTION('',(1.,0.,0.));");
    let _ = writeln!(out, "#24 = DIRECTION('',(0.,1.,0.));");
    let _ = writeln!(out, "#101 = DIRECTION('',(0.,0.,-1.));");
    let _ = writeln!(out, "#102 = DIRECTION('',(-1.,0.,0.));");
    let _ = writeln!(out, "#103 = DIRECTION('',(0.,-1.,0.));");
    let _ = writeln!(out, "#104 = VECTOR('',#22,1.);");
    let _ = writeln!(out, "#105 = VECTOR('',#24,1.);");
    let _ = writeln!(out, "#106 = VECTOR('',#21,1.);");
    let _ = writeln!(out, "#107 = VECTOR('',#102,1.);");
    let _ = writeln!(out, "#108 = VECTOR('',#103,1.);");
    let _ = writeln!(out, "#109 = VECTOR('',#101,1.);");

    let shell_id = emit_step_box_closed_shell(&mut out, 1000, [0.0, 0.0, 0.0], size_mm);
    let _ = writeln!(out, "#30 = PRODUCT('SharedBlock','SharedBlock','',(#3));");
    let _ = writeln!(out, "#31 = PRODUCT_DEFINITION_FORMATION('','',#30);");
    let _ = writeln!(out, "#32 = PRODUCT_DEFINITION('design','',#31,#4);");
    let _ = writeln!(out, "#33 = PRODUCT_DEFINITION_SHAPE('','',#32);");
    let _ = writeln!(out, "#34 = SHAPE_DEFINITION_REPRESENTATION(#33,#35);");
    let _ = writeln!(
        out,
        "#35 = ADVANCED_BREP_SHAPE_REPRESENTATION('SharedRep',(#36,#37),#900);"
    );
    let _ = writeln!(out, "#36 = AXIS2_PLACEMENT_3D('part_origin',#20,#21,#22);");
    let _ = writeln!(out, "#37 = MANIFOLD_SOLID_BREP('SharedSolid',#{shell_id});");

    let mut root_items = vec!["#16".to_string()];
    for (idx, &(inst_name, trans, rot_z_deg)) in instances.iter().enumerate() {
        let base = 2000 + (idx as u32) * 20;
        let rad = rot_z_deg.to_radians();
        let (rx, ry) = (rad.cos(), rad.sin());
        let pt_id = base;
        let dir_id = base + 1;
        let ax_id = base + 2;
        let nauo_id = base + 3;
        let pds_id = base + 4;
        let idt_id = base + 5;
        let rel_id = base + 6;
        let cdsr_id = base + 7;
        let _ = writeln!(
            out,
            "#{pt_id} = CARTESIAN_POINT('',({:.6},{:.6},{:.6}));",
            trans[0], trans[1], trans[2]
        );
        let _ = writeln!(out, "#{dir_id} = DIRECTION('',({rx:.8},{ry:.8},0.));");
        let _ = writeln!(
            out,
            "#{ax_id} = AXIS2_PLACEMENT_3D('inst_{idx}_target',#{pt_id},#21,#{dir_id});"
        );
        let _ = writeln!(
            out,
            "#{nauo_id} = NEXT_ASSEMBLY_USAGE_OCCURRENCE('{}','{inst_name}','',#12,#32,$);",
            idx + 1
        );
        let _ = writeln!(
            out,
            "#{pds_id} = PRODUCT_DEFINITION_SHAPE('','',#{nauo_id});"
        );
        let _ = writeln!(
            out,
            "#{idt_id} = ITEM_DEFINED_TRANSFORMATION('','',#36,#{ax_id});"
        );
        let _ = writeln!(
            out,
            "#{rel_id} = ( REPRESENTATION_RELATIONSHIP('','',#35,#15) REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#{idt_id}) SHAPE_REPRESENTATION_RELATIONSHIP() );"
        );
        let _ = writeln!(
            out,
            "#{cdsr_id} = CONTEXT_DEPENDENT_SHAPE_REPRESENTATION(#{rel_id},#{pds_id});"
        );
        root_items.push(format!("#{ax_id}"));
    }

    let _ = writeln!(
        out,
        "#15 = SHAPE_REPRESENTATION('RootAssy',({}),#900);",
        root_items.join(",")
    );
    let _ = writeln!(
        out,
        "#900 = ( GEOMETRIC_REPRESENTATION_CONTEXT(3) GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#904)) GLOBAL_UNIT_ASSIGNED_CONTEXT((#901,#902,#903)) REPRESENTATION_CONTEXT('Context #1','3D Context') );"
    );
    let _ = writeln!(
        out,
        "#901 = ( LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.) );"
    );
    let _ = writeln!(
        out,
        "#902 = ( NAMED_UNIT(*) PLANE_ANGLE_UNIT() SI_UNIT($,.RADIAN.) );"
    );
    let _ = writeln!(
        out,
        "#903 = ( NAMED_UNIT(*) SI_UNIT($,.STERADIAN.) SOLID_ANGLE_UNIT() );"
    );
    let _ = writeln!(
        out,
        "#904 = UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-07),#901,'distance_accuracy_value','accuracy');"
    );
    let _ = writeln!(out, "ENDSEC;");
    let _ = writeln!(out, "END-ISO-10303-21;");
    out
}

#[cfg(test)]
mod tests {
    use chip_cad::{MeshImportOptions, load_mesh_cad_document};

    use super::*;

    #[test]
    fn crc32_ieee_matches_standard_test_vectors() {
        assert_eq!(crc32_ieee(b""), 0x0000_0000);
        assert_eq!(crc32_ieee(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn build_stored_zip_bytes_emits_valid_headers_and_payloads() {
        let payload_a = b"hello chipcutter";
        let payload_b = b"{\"ok\":true}";
        let zip = build_stored_zip_bytes(&[("a.txt", payload_a), ("sub/b.json", payload_b)]);

        assert_eq!(&zip[0..4], &0x0403_4B50_u32.to_le_bytes());
        assert_eq!(&zip[14..18], &crc32_ieee(payload_a).to_le_bytes());
        let eocd = &zip[zip.len() - 22..];
        assert_eq!(&eocd[0..4], &0x0605_4B50_u32.to_le_bytes());
        assert_eq!(u16::from_le_bytes([eocd[8], eocd[9]]), 2);
        assert_eq!(u16::from_le_bytes([eocd[10], eocd[11]]), 2);

        let cd_offset = u32::from_le_bytes([eocd[16], eocd[17], eocd[18], eocd[19]]) as usize;
        assert_eq!(
            &zip[cd_offset..cd_offset + 4],
            &0x0201_4B50_u32.to_le_bytes()
        );
    }

    #[test]
    fn box_stl_bytes_produces_watertight_12_triangle_box_matching_aabb() {
        let stl = box_stl_bytes(-10.0, -5.0, 0.0, 30.0, 15.0, 12.0);
        assert_eq!(stl.len(), 84 + 12 * 50);
        let tri_count = u32::from_le_bytes([stl[80], stl[81], stl[82], stl[83]]);
        assert_eq!(tri_count, 12);

        let doc = load_mesh_cad_document("unit_box.stl", &stl, &MeshImportOptions::default());
        assert!(doc.is_ok(), "box_stl_bytes must parse as a valid mesh STL");
        if let Ok(doc) = doc {
            assert!((doc.aabb_mm.min.x - (-10.0)).abs() < 1e-4);
            assert!((doc.aabb_mm.min.y - (-5.0)).abs() < 1e-4);
            assert!((doc.aabb_mm.min.z - 0.0).abs() < 1e-4);
            assert!((doc.aabb_mm.max.x - 30.0).abs() < 1e-4);
            assert!((doc.aabb_mm.max.y - 15.0).abs() < 1e-4);
            assert!((doc.aabb_mm.max.z - 12.0).abs() < 1e-4);
        }
    }

    #[test]
    fn rect_ccw_polyline_and_centered_variant_have_ccw_winding_and_exact_corners() {
        let poly = rect_ccw_polyline(-4.0, 2.0, 6.0, 10.0);
        assert!(poly.closed);
        assert_eq!(poly.segments.len(), 4);

        let mut signed_area2 = 0.0;
        let expected_starts = [
            DVec2::new(-4.0, 2.0),
            DVec2::new(6.0, 2.0),
            DVec2::new(6.0, 10.0),
            DVec2::new(-4.0, 10.0),
        ];
        for (i, seg) in poly.segments.iter().enumerate() {
            match *seg {
                ArcSegment2D::Line { start, end } => {
                    assert!((start - expected_starts[i]).length() < 1e-12);
                    assert!((end - expected_starts[(i + 1) % 4]).length() < 1e-12);
                    signed_area2 += start.x * end.y - end.x * start.y;
                }
                ArcSegment2D::Arc { .. } => panic!("expected straight line segment"),
            }
        }
        assert!((signed_area2 - 160.0).abs() < 1e-9);

        let centered = rect_ccw_centered(1.0, 6.0, 10.0, 8.0);
        assert_eq!(centered.segments.len(), 4);
        assert!(centered.closed);
        for (i, seg) in centered.segments.iter().enumerate() {
            match *seg {
                ArcSegment2D::Line { start, end } => {
                    assert!((start - expected_starts[i]).length() < 1e-12);
                    assert!((end - expected_starts[(i + 1) % 4]).length() < 1e-12);
                }
                ArcSegment2D::Arc { .. } => panic!("expected straight line segment"),
            }
        }
    }
}
