//! Domain-specific 3D mesh/STEP geometry builders reusing [`crate::builders`].

use monstertruck_modeling::{Point3, Vector3, Wire, builder};

use crate::{
    builders::geometry::{encode_binary_stl_f32, serialize_solid_step},
    registry::StepError,
};

/// Builds a watertight binary STL of a flat plate `[-lx/2..lx/2] x [-ly/2..ly/2]` at height `base_h`
/// topped by a centered raised cylindrical boss of radius `boss_r` and height `boss_h`, creating a
/// crisp concave corner crease around `r = boss_r` surrounded by a wide flat plateau.
pub(super) fn build_bossed_plate_stl(
    lx: f64,
    ly: f64,
    base_h: f64,
    boss_r: f64,
    boss_h: f64,
    grid_n: usize,
) -> Vec<u8> {
    let half_x = 0.5 * lx;
    let half_y = 0.5 * ly;
    let dx = lx / grid_n as f64;
    let dy = ly / grid_n as f64;
    let top_z = |x: f64, y: f64| -> f64 {
        let r = x.hypot(y);
        if r <= boss_r {
            // Smooth crown on top of a steep cylindrical shoulder so there is a sharp concave valley at r = boss_r
            let u = (r / boss_r).clamp(0.0, 1.0);
            base_h + boss_h * (0.75 + 0.25 * (1.0 - u * u))
        } else {
            base_h
        }
    };

    let mut tris: Vec<[[f32; 3]; 3]> = Vec::with_capacity(grid_n * grid_n * 2 + grid_n * 8 + 2);
    for iy in 0..grid_n {
        let y0 = -half_y + iy as f64 * dy;
        let y1 = -half_y + (iy + 1) as f64 * dy;
        for ix in 0..grid_n {
            let x0 = -half_x + ix as f64 * dx;
            let x1 = -half_x + (ix + 1) as f64 * dx;
            let p00 = [x0 as f32, y0 as f32, top_z(x0, y0) as f32];
            let p10 = [x1 as f32, y0 as f32, top_z(x1, y0) as f32];
            let p11 = [x1 as f32, y1 as f32, top_z(x1, y1) as f32];
            let p01 = [x0 as f32, y1 as f32, top_z(x0, y1) as f32];
            tris.push([p00, p10, p11]);
            tris.push([p00, p11, p01]);
        }
    }

    // Bottom face (Z = 0)
    let b00 = [-half_x as f32, -half_y as f32, 0.0];
    let b10 = [half_x as f32, -half_y as f32, 0.0];
    let b11 = [half_x as f32, half_y as f32, 0.0];
    let b01 = [-half_x as f32, half_y as f32, 0.0];
    tris.push([b00, b11, b10]);
    tris.push([b00, b01, b11]);

    // Perimeter side walls
    for ix in 0..grid_n {
        let x0 = -half_x + ix as f64 * dx;
        let x1 = -half_x + (ix + 1) as f64 * dx;
        // Front wall (-Y)
        let f0 = [x0 as f32, -half_y as f32, 0.0];
        let f1 = [x1 as f32, -half_y as f32, 0.0];
        let f2 = [x1 as f32, -half_y as f32, top_z(x1, -half_y) as f32];
        let f3 = [x0 as f32, -half_y as f32, top_z(x0, -half_y) as f32];
        tris.push([f0, f2, f1]);
        tris.push([f0, f3, f2]);
        // Back wall (+Y)
        let k0 = [x0 as f32, half_y as f32, 0.0];
        let k1 = [x1 as f32, half_y as f32, 0.0];
        let k2 = [x1 as f32, half_y as f32, top_z(x1, half_y) as f32];
        let k3 = [x0 as f32, half_y as f32, top_z(x0, half_y) as f32];
        tris.push([k0, k1, k2]);
        tris.push([k0, k2, k3]);
    }
    for iy in 0..grid_n {
        let y0 = -half_y + iy as f64 * dy;
        let y1 = -half_y + (iy + 1) as f64 * dy;
        // Left wall (-X)
        let l0 = [-half_x as f32, y0 as f32, 0.0];
        let l1 = [-half_x as f32, y1 as f32, 0.0];
        let l2 = [-half_x as f32, y1 as f32, top_z(-half_x, y1) as f32];
        let l3 = [-half_x as f32, y0 as f32, top_z(-half_x, y0) as f32];
        tris.push([l0, l1, l2]);
        tris.push([l0, l2, l3]);
        // Right wall (+X)
        let r0 = [half_x as f32, y0 as f32, 0.0];
        let r1 = [half_x as f32, y1 as f32, 0.0];
        let r2 = [half_x as f32, y1 as f32, top_z(half_x, y1) as f32];
        let r3 = [half_x as f32, y0 as f32, top_z(half_x, y0) as f32];
        tris.push([r0, r2, r1]);
        tris.push([r0, r3, r2]);
    }

    encode_binary_stl_f32(&tris)
}

/// Extrudes a closed XZ polygon (ordered CCW in XZ viewed from -Y, extruded along +Y by `ly`).
pub(super) fn build_extruded_xz_profile_step(
    xz_pts: &[(f64, f64)],
    ly: f64,
    filename: &str,
) -> Result<String, StepError> {
    let verts: Vec<_> = xz_pts
        .iter()
        .map(|&(x, z)| builder::vertex(Point3::new(x, 0.0, z)))
        .collect();
    let mut edges = Vec::with_capacity(verts.len());
    for i in 0..verts.len() {
        edges.push(builder::line(&verts[i], &verts[(i + 1) % verts.len()]));
    }
    let profile_wire: Wire = edges.into();
    let front_face = builder::try_attach_plane(vec![profile_wire.inverse()])
        .map_err(|e| StepError::Execution(format!("attach extruded XZ profile plane: {e}")))?;
    let solid = builder::extrude(&front_face, Vector3::new(0.0, ly, 0.0));
    serialize_solid_step(solid, filename)
}
