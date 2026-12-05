use std::f64::consts::TAU;

use chip_bvh::TriMesh3D;
use chip_math::{Aabb3, DVec3};
use rayon::prelude::*;

use crate::types::{
    RotaryStockSpec, SimError, SimResolution, StockShapeSpec, UNCUT_OP_IDX, ray_intersect_obb,
    ray_intersect_oriented_cylinder,
};

/// Polar / cylindrical heightmap stock parameterized over `(u_axial, θ) -> r_stock(u, θ)`.
///
/// Stores stock-local radial `f32` fields relative to `origin_wcs` (`rotary.center_wcs`) and
/// WGSL-compatible `u32` operation tags.
#[derive(Debug, Clone)]
pub struct CylindricalStock {
    pub origin_wcs: DVec3,
    pub rotary: RotaryStockSpec,
    pub u_min: f64,
    pub u_max: f64,
    pub du: f64,
    pub dtheta: f64,
    pub nu: usize,
    pub ntheta: usize,
    /// Current machined outer radius (`mm`) from rotary centerline at cell `(iu, itheta)`.
    pub r_stock: Vec<f32>,
    /// Initial raw stock outer radius (`mm`) at cell `(iu, itheta)`.
    pub r_init: Vec<f32>,
    /// Polar-rasterized target CAD/mesh outermost radius (`mm`), or `-1.0` where no solid exists.
    pub r_target: Vec<f32>,
    /// Operation index that last machined cell `(iu, itheta)`, or [`UNCUT_OP_IDX`].
    pub last_op_idx: Vec<u32>,
}

impl CylindricalStock {
    /// Initializes a polar [`CylindricalStock`] from `stock` and `rotary`.
    pub fn from_stock_spec(
        stock: &StockShapeSpec,
        rotary: RotaryStockSpec,
        resolution: SimResolution,
    ) -> Result<Self, SimError> {
        let u_min = rotary.stock_u_min;
        let u_max = rotary.stock_u_max;
        let length = u_max - u_min;
        if !length.is_finite() || length <= 1e-3 || rotary.stock_outer_radius_mm <= 1e-3 {
            return Err(SimError::InvalidStockBounds);
        }

        let (nu, ntheta) = match resolution {
            SimResolution::Standard => (256usize, 360usize),
            SimResolution::Fine => (400usize, 540usize),
            SimResolution::Ultra => (512usize, 720usize),
        };
        let du = length / nu as f64;
        let dtheta = TAU / ntheta as f64;
        let total = nu * ntheta;

        let mut r_init = vec![0.0_f32; total];
        for iu in 0..nu {
            let u = u_min + (iu as f64 + 0.5) * du;
            for it in 0..ntheta {
                let theta = it as f64 * dtheta;
                let r = eval_initial_stock_radius(stock, &rotary, u, theta);
                r_init[iu * ntheta + it] = r.max(0.0) as f32;
            }
        }

        let r_stock = r_init.clone();
        let r_target = vec![-1.0_f32; total];
        let last_op_idx = vec![UNCUT_OP_IDX; total];

        Ok(Self {
            origin_wcs: rotary.center_wcs,
            rotary,
            u_min,
            u_max,
            du,
            dtheta,
            nu,
            ntheta,
            r_stock,
            r_init,
            r_target,
            last_op_idx,
        })
    }

    /// Computes total cylindrical volume (`mm³`) of the current `r_stock` polar field:
    /// `V = ∑ 0.5 * r(u, θ)² * dθ * du`.
    pub fn current_volume_mm3(&self) -> f64 {
        let factor = 0.5 * self.du * self.dtheta;
        self.r_stock
            .iter()
            .map(|&r| {
                let rf = f64::from(r.max(0.0));
                rf * rf * factor
            })
            .sum()
    }

    /// Computes initial raw stock volume (`mm³`) from `r_init`.
    pub fn initial_volume_mm3(&self) -> f64 {
        let factor = 0.5 * self.du * self.dtheta;
        self.r_init
            .iter()
            .map(|&r| {
                let rf = f64::from(r.max(0.0));
                rf * rf * factor
            })
            .sum()
    }

    /// Rasterizes a WCS-space [`TriMesh3D`] target solid into `self.r_target` via parallel inward raycasts.
    pub fn rasterize_target_mesh(&mut self, target_mesh: &TriMesh3D) {
        self.r_target.fill(-1.0_f32);
        if target_mesh.is_empty() {
            return;
        }
        let r_cast = self.rotary.stock_outer_radius_mm + 5.0;
        let nu = self.nu;
        let ntheta = self.ntheta;
        let u_min = self.u_min;
        let du = self.du;
        let dtheta = self.dtheta;
        let rotary = self.rotary;

        let target_rows: Vec<Vec<f32>> = (0..nu)
            .into_par_iter()
            .map(|iu| {
                // Deterministic sub-micron jitter avoids shared triangle-edge misses on aligned STL/STEP seams.
                let u = u_min + (iu as f64 + 0.5) * du + 1.371_91e-4 * du;
                let mut row = vec![-1.0_f32; ntheta];
                for (it, cell_r) in row.iter_mut().enumerate() {
                    let theta = it as f64 * dtheta + 2.718_28e-4 * dtheta;
                    let p_outer = rotary.cylindrical_to_wcs(u, theta, r_cast);
                    let p_axis = rotary.cylindrical_to_wcs(u, theta, 0.0);
                    let dir = (p_axis - p_outer).normalize_or_zero();
                    if let Some(hit) = target_mesh.raycast(p_outer, dir, r_cast) {
                        let r_hit = (r_cast - hit.t).max(0.0);
                        *cell_r = r_hit as f32;
                    }
                }
                row
            })
            .collect();

        for (iu, row) in target_rows.into_iter().enumerate() {
            let start = iu * ntheta;
            self.r_target[start..start + ntheta].copy_from_slice(&row);
        }
    }
}

/// Evaluates the exact raw stock outer radius (`mm`) from `rotary.center_wcs` at `(u, theta)`.
fn eval_initial_stock_radius(
    stock: &StockShapeSpec,
    rotary: &RotaryStockSpec,
    u: f64,
    theta: f64,
) -> f64 {
    let (e1, e2, u_vec) = rotary.basis();
    let pol = rotary.direction_sign;
    let d_rad = e1 * theta.cos() + e2 * (theta.sin() * pol);
    let u_center = rotary.center_wcs.dot(u_vec);
    let origin = rotary.center_wcs + u_vec * (u - u_center);

    match *stock {
        StockShapeSpec::Cylinder {
            axis,
            center_wcs,
            radius_mm,
            min_axial_mm,
            max_axial_mm,
            ..
        } if axis == rotary.axis => {
            if u < min_axial_mm - 1e-4 || u > max_axial_mm + 1e-4 {
                return 0.0;
            }
            let rel = origin - center_wcs;
            let perp_o = rel - u_vec * rel.dot(u_vec);
            let b = perp_o.dot(d_rad);
            let c = perp_o.length_squared() - radius_mm * radius_mm;
            let disc = b * b - c;
            if disc < 0.0 {
                0.0
            } else {
                (-b + disc.sqrt()).max(0.0)
            }
        }
        StockShapeSpec::Box { aabb_wcs } | StockShapeSpec::Cylinder { aabb_wcs, .. } => {
            ray_exit_aabb_distance(origin, d_rad, &aabb_wcs).unwrap_or(0.0)
        }
        StockShapeSpec::OrientedBox {
            local_half_extents_mm,
            frame_wcs,
            ..
        } => ray_intersect_obb(origin, d_rad, &frame_wcs, local_half_extents_mm)
            .map_or(0.0, |(_, t_max)| t_max.max(0.0)),
        StockShapeSpec::OrientedCylinder {
            center_wcs,
            axis_dir_wcs,
            radius_mm,
            half_length_mm,
            ..
        } => ray_intersect_oriented_cylinder(
            origin,
            d_rad,
            center_wcs,
            axis_dir_wcs,
            radius_mm,
            half_length_mm,
        )
        .map_or(0.0, |(_, t_max)| t_max.max(0.0)),
    }
}

/// Computes the exit distance `t_max >= 0` of ray `origin + t * dir` leaving `aabb`.
fn ray_exit_aabb_distance(origin: DVec3, dir: DVec3, aabb: &Aabb3) -> Option<f64> {
    let mut t_min = f64::NEG_INFINITY;
    let mut t_max = f64::INFINITY;
    for axis in 0..3 {
        let (o, d, bmin, bmax) = match axis {
            0 => (origin.x, dir.x, aabb.min.x, aabb.max.x),
            1 => (origin.y, dir.y, aabb.min.y, aabb.max.y),
            _ => (origin.z, dir.z, aabb.min.z, aabb.max.z),
        };
        if d.abs() < 1e-12 {
            if o < bmin - 1e-6 || o > bmax + 1e-6 {
                return None;
            }
        } else {
            let inv = 1.0 / d;
            let mut t0 = (bmin - o) * inv;
            let mut t1 = (bmax - o) * inv;
            if t0 > t1 {
                std::mem::swap(&mut t0, &mut t1);
            }
            t_min = t_min.max(t0);
            t_max = t_max.min(t1);
            if t_min > t_max + 1e-9 {
                return None;
            }
        }
    }
    if t_max >= 0.0 { Some(t_max) } else { None }
}

/// Detects whether a 4th-axis rotary target solid has off-axis geometry that leaves the rotary
/// centerline (`(e1=0, e2=0)`) open / void across a meaningful fraction of its axial span.
///
/// Polar cylindrical heightfields `r(u, θ)` assume every axial cross-section is star-shaped around
/// the rotary centerline; when an eccentric part (such as a multi-throw crankshaft's crankpin)
/// sits entirely off-axis, inward polar raycasts fill the under-axis void with phantom target
/// solid and hide under-axis uncut stock. Returns `true` when polar simulation cannot faithfully
/// represent the target and `TriDexel` (3D Volumetric) simulation should be recommended.
pub fn target_mesh_has_rotary_centerline_void(
    target_mesh: &TriMesh3D,
    rotary: &RotaryStockSpec,
) -> bool {
    if target_mesh.is_empty() {
        return false;
    }
    let bounds = target_mesh.bounds();
    if !bounds.is_valid() {
        return false;
    }
    let u_min = rotary.axis.get(bounds.min);
    let u_max = rotary.axis.get(bounds.max);
    let u_span = u_max - u_min;
    if !u_min.is_finite() || !u_max.is_finite() || u_span <= 1e-3 {
        return false;
    }

    let max_corner_dist = [bounds.min, bounds.max]
        .into_iter()
        .map(|pt| (pt - rotary.center_wcs).length())
        .fold(0.0_f64, f64::max);
    let r_cast = rotary.stock_outer_radius_mm.max(max_corner_dist) + 10.0;
    if !r_cast.is_finite() || r_cast <= 1e-3 {
        return false;
    }

    const N_U: usize = 48;
    const N_THETA: usize = 24;
    const MIN_GAP_MM: f64 = 0.25;
    const HIT_DEDUP_EPS: f64 = 1e-5;

    let du = u_span / N_U as f64;
    let dtheta = TAU / N_THETA as f64;
    let mut hits = Vec::with_capacity(8);
    let mut active_slices = 0usize;
    let mut void_slices = 0usize;

    for iu in 0..N_U {
        // Interior axial slice with tiny deterministic jitter to avoid hitting aligned face seams.
        let u = u_min + (iu as f64 + 0.5) * du + 1.371_91e-4 * du;
        let p_axis = rotary.cylindrical_to_wcs(u, 0.0, 0.0);

        let mut inside_votes = 0usize;
        let mut outside_votes = 0usize;
        let mut off_axis_gap_rays = 0usize;
        let mut slice_has_hit = false;

        for it in 0..N_THETA {
            let theta = (it as f64 + 0.271_828) * dtheta;
            let dir = (rotary.cylindrical_to_wcs(u, theta, 1.0) - p_axis).normalize_or_zero();
            if dir.length_squared() < 0.5 {
                continue;
            }
            target_mesh.raycast_all_hits(p_axis, dir, r_cast, &mut hits);

            // Deduplicate coincident shared-edge/vertex triangle hits along this ray.
            let mut unique_count = 0usize;
            let mut first_t = f64::INFINITY;
            let mut prev_t = f64::NEG_INFINITY;
            for h in &hits {
                if h.t >= 0.0 && (h.t - prev_t) > HIT_DEDUP_EPS {
                    if unique_count == 0 {
                        first_t = h.t;
                    }
                    unique_count += 1;
                    prev_t = h.t;
                }
            }

            if unique_count > 0 {
                slice_has_hit = true;
            }
            if unique_count % 2 == 1 {
                inside_votes += 1;
            } else {
                outside_votes += 1;
                if unique_count >= 2 && first_t > MIN_GAP_MM {
                    off_axis_gap_rays += 1;
                }
            }
        }

        if slice_has_hit {
            active_slices += 1;
            // Majority (>= 2/3) of radial rays agree the rotary centerline is in air while at
            // least one radial ray pierces off-axis solid separated from the axis by > 0.25 mm.
            if outside_votes * 3 >= N_THETA * 2
                && outside_votes > inside_votes
                && off_axis_gap_rays >= 1
            {
                void_slices += 1;
            }
        }
    }

    active_slices > 0 && void_slices >= 2 && (void_slices as f64 / active_slices as f64) >= 0.04
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use chip_math::DVec3;

    use crate::types::Axis3;

    use super::*;

    fn make_x_cylinder_mesh(
        x_min: f64,
        x_max: f64,
        cy: f64,
        cz: f64,
        radius: f64,
        segs: usize,
    ) -> TriMesh3D {
        let mut tris = Vec::new();
        let c0 = DVec3::new(x_min, cy, cz);
        let c1 = DVec3::new(x_max, cy, cz);
        for i in 0..segs {
            let a0 = TAU * (i as f64) / (segs as f64);
            let a1 = TAU * ((i + 1) % segs) as f64 / (segs as f64);
            let p00 = DVec3::new(x_min, cy + radius * a0.cos(), cz + radius * a0.sin());
            let p01 = DVec3::new(x_min, cy + radius * a1.cos(), cz + radius * a1.sin());
            let p10 = DVec3::new(x_max, cy + radius * a0.cos(), cz + radius * a0.sin());
            let p11 = DVec3::new(x_max, cy + radius * a1.cos(), cz + radius * a1.sin());
            // Outer wall
            tris.push([p00, p10, p11]);
            tris.push([p00, p11, p01]);
            // End caps
            tris.push([c0, p01, p00]);
            tris.push([c1, p10, p11]);
        }
        TriMesh3D::from_raw_triangles(&tris)
    }

    fn test_rotary(u_min: f64, u_max: f64, r_outer: f64) -> RotaryStockSpec {
        RotaryStockSpec {
            axis: Axis3::X,
            direction_sign: 1.0,
            axis_letter: 'A',
            center_wcs: DVec3::ZERO,
            stock_u_min: u_min,
            stock_u_max: u_max,
            stock_outer_radius_mm: r_outer,
            chuck_u_min: 0.0,
            chuck_u_max: 0.0,
            chuck_radius_mm: 0.0,
        }
    }

    #[test]
    fn centerline_void_false_on_centered_shaft_and_enclosing_cam() {
        let rotary = test_rotary(0.0, 60.0, 28.5);
        let centered_shaft = make_x_cylinder_mesh(8.0, 60.0, 0.0, 0.0, 12.0, 36);
        assert!(
            !target_mesh_has_rotary_centerline_void(&centered_shaft, &rotary),
            "centered cylindrical shaft encloses rotary axis"
        );

        // Eccentric cam whose offset (4 mm) < radius (12 mm) still encloses the centerline
        let enclosing_cam = make_x_cylinder_mesh(8.0, 60.0, 4.0, 0.0, 12.0, 36);
        assert!(
            !target_mesh_has_rotary_centerline_void(&enclosing_cam, &rotary),
            "eccentric cam enclosing rotary centerline is star-shaped"
        );
    }

    #[test]
    fn centerline_void_true_on_off_axis_crankpin_and_crankshaft() {
        let rotary = test_rotary(0.0, 60.0, 28.5);

        // Pure off-axis crankpin (offset 10 mm, radius 5 mm -> 5 mm centerline gap)
        let off_axis_pin = make_x_cylinder_mesh(20.0, 40.0, 10.0, 0.0, 5.0, 36);
        assert!(
            target_mesh_has_rotary_centerline_void(&off_axis_pin, &rotary),
            "off-axis crankpin leaves rotary centerline open"
        );

        // Composite crankshaft: centered main journals + off-axis crankpin (X:[24..40])
        let mut tris = Vec::new();
        for &(xmin, xmax, cy, r) in &[
            (8.0, 22.0, 0.0, 8.0),   // front main journal
            (22.0, 26.0, 5.0, 11.0), // front web enclosing axis
            (26.0, 40.0, 10.0, 5.0), // eccentric crankpin leaving centerline open!
            (40.0, 44.0, 5.0, 11.0), // rear web enclosing axis
            (44.0, 60.0, 0.0, 8.0),  // rear main journal
        ] {
            let m = make_x_cylinder_mesh(xmin, xmax, cy, 0.0, r, 36);
            for t in &m.triangles {
                tris.push([
                    m.vertices[t.indices[0] as usize],
                    m.vertices[t.indices[1] as usize],
                    m.vertices[t.indices[2] as usize],
                ]);
            }
        }
        let crankshaft = TriMesh3D::from_raw_triangles(&tris);
        assert!(
            target_mesh_has_rotary_centerline_void(&crankshaft, &rotary),
            "multi-section crankshaft with eccentric crankpin must be flagged"
        );
    }

    #[test]
    fn m130_cylindrical_stock_from_oriented_box_matches_exact_volume() {
        use chip_math::{DMat3, RigidFrame3};

        // 60 x 30 x 20 mm rectangular bar rotated 30 deg about X rotary centerline
        let r = DMat3::from_rotation_x(30.0_f64.to_radians());
        let frame = RigidFrame3 {
            origin_mm: DVec3::new(30.0, 0.0, 0.0),
            x_axis: r.x_axis,
            y_axis: r.y_axis,
            z_axis: r.z_axis,
        };
        let spec = StockShapeSpec::oriented_box(frame, DVec3::new(30.0, 15.0, 10.0));
        let rotary = test_rotary(0.0, 60.0, 15.0_f64.hypot(10.0));
        let cyl =
            CylindricalStock::from_stock_spec(&spec, rotary, SimResolution::Standard).unwrap();

        let exact_vol = 60.0 * 30.0 * 20.0;
        let vol = cyl.initial_volume_mm3();
        let rel_err = (vol - exact_vol).abs() / exact_vol;
        assert!(
            rel_err < 0.015,
            "oriented box CylindricalStock volume {vol:.1} mm^3 diverged from exact {exact_vol:.1} mm^3 by {:.2}%",
            rel_err * 100.0
        );
    }
}
