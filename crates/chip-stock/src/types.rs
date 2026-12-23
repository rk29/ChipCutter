use chip_math::{Aabb2, Aabb3, ArcPolyline2D, DVec2, DVec3, RigidFrame3};
use chip_tools::{
    AnalyticCutterEnvelope, CutterEnvelopeShape, HolderProfile, Tool, ToolAssemblyEnvelope,
};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::visual::SimStockColorMode;

/// Sentinel operation tag marking unmachined raw stock across Heightfield, Tri-Dexel, and
/// Cylindrical stock buffers (WGSL-compatible `u32`).
pub const UNCUT_OP_IDX: u32 = u32::MAX;

/// Principal Cartesian coordinate axis descriptor used to parameterize axis-symmetric
/// Tri-Dexel ray planes, cylinder stock specs, and rotary axes without X/Y/Z code duplication.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Axis3 {
    X = 0,
    Y = 1,
    #[default]
    Z = 2,
}

impl Axis3 {
    pub const ALL: [Self; 3] = [Self::X, Self::Y, Self::Z];

    #[inline]
    pub const fn index(self) -> usize {
        self as usize
    }

    /// First grid axis (`u`) of the orthogonal dexel plane whose rays march along `self`.
    /// - `X` -> `Y`
    /// - `Y` -> `X`
    /// - `Z` -> `X`
    #[inline]
    pub const fn u_axis(self) -> Self {
        match self {
            Self::X => Self::Y,
            Self::Y | Self::Z => Self::X,
        }
    }

    /// Second grid axis (`v`) of the orthogonal dexel plane whose rays march along `self`.
    /// - `X` -> `Z`
    /// - `Y` -> `Z`
    /// - `Z` -> `Y`
    #[inline]
    pub const fn v_axis(self) -> Self {
        match self {
            Self::X | Self::Y => Self::Z,
            Self::Z => Self::Y,
        }
    }

    /// Ray marching axis (`w`, equal to `self`).
    #[cfg(test)]
    #[inline]
    pub const fn w_axis(self) -> Self {
        self
    }

    /// The two coordinate axes orthogonal to `self` in canonical `(u_axis, v_axis)` order.
    #[inline]
    pub const fn ortho_axes(self) -> [Self; 2] {
        [self.u_axis(), self.v_axis()]
    }

    #[inline]
    pub const fn get(self, p: DVec3) -> f64 {
        match self {
            Self::X => p.x,
            Self::Y => p.y,
            Self::Z => p.z,
        }
    }

    #[inline]
    pub const fn get_usize(self, dims: [usize; 3]) -> usize {
        dims[self.index()]
    }

    /// Reconstructs a 3D point `(x, y, z)` from plane-local `(u, v, w)` coordinates.
    #[inline]
    pub const fn from_uvw(self, u: f64, v: f64, w: f64) -> DVec3 {
        match self {
            Self::X => DVec3::new(w, u, v),
            Self::Y => DVec3::new(u, w, v),
            Self::Z => DVec3::new(u, v, w),
        }
    }

    /// Reconstructs a 3D lattice index `[ix, iy, iz]` from plane-local `(iu, iv, iw)` indices.
    #[inline]
    pub const fn from_uvw_usize(self, u: usize, v: usize, w: usize) -> [usize; 3] {
        match self {
            Self::X => [w, u, v],
            Self::Y => [u, w, v],
            Self::Z => [u, v, w],
        }
    }

    /// Returns `p` shifted by `delta` along `self`.
    #[inline]
    pub fn add_scaled(self, mut p: DVec3, delta: f64) -> DVec3 {
        match self {
            Self::X => p.x += delta,
            Self::Y => p.y += delta,
            Self::Z => p.z += delta,
        }
        p
    }

    #[inline]
    pub const fn unit_vec(self) -> DVec3 {
        match self {
            Self::X => DVec3::X,
            Self::Y => DVec3::Y,
            Self::Z => DVec3::Z,
        }
    }

    #[inline]
    pub const fn unit_vec_f32(self) -> [f32; 3] {
        match self {
            Self::X => [1.0, 0.0, 0.0],
            Self::Y => [0.0, 1.0, 0.0],
            Self::Z => [0.0, 0.0, 1.0],
        }
    }

    /// Returns `true` for vertical wall axes (`X`, `Y`), `false` for top/bottom (`Z`).
    #[inline]
    pub const fn is_side_axis(self) -> bool {
        !matches!(self, Self::Z)
    }

    /// Corner `(du, dv)` winding offsets for a positive-`+w` outward quad on the dual lattice
    /// (compensating for `(X × Z) = -Y` handedness on the `Y` plane).
    #[inline]
    pub const fn quad_corner_offsets(self) -> [(usize, usize); 4] {
        match self {
            Self::X | Self::Z => [(0, 0), (1, 0), (1, 1), (0, 1)],
            Self::Y => [(0, 0), (0, 1), (1, 1), (1, 0)],
        }
    }
}

/// Pure geometric raw stock shape specification in Setup WCS millimeters (zero `chip-cam` dependency).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum StockShapeSpec {
    /// Axis-aligned box fast path (`stock_transform` has zero rotation).
    Box { aabb_wcs: Aabb3 },
    /// Arbitrarily oriented box (OBB) with exact rigid center/basis `frame_wcs` and positive
    /// local half-extents alongside its tight Setup-WCS `aabb_wcs`.
    OrientedBox {
        aabb_wcs: Aabb3,
        local_half_extents_mm: DVec3,
        frame_wcs: RigidFrame3,
    },
    /// Cardinal axis-aligned cylinder fast path (`stock_transform` has zero rotation).
    Cylinder {
        axis: Axis3,
        center_wcs: DVec3,
        radius_mm: f64,
        min_axial_mm: f64,
        max_axial_mm: f64,
        aabb_wcs: Aabb3,
    },
    /// Arbitrarily oriented cylinder centered at `center_wcs` with unit `axis_dir_wcs`,
    /// `radius_mm`, and `half_length_mm` alongside its exact analytic tight Setup-WCS `aabb_wcs`.
    OrientedCylinder {
        center_wcs: DVec3,
        axis_dir_wcs: DVec3,
        radius_mm: f64,
        half_length_mm: f64,
        aabb_wcs: Aabb3,
    },
}

impl StockShapeSpec {
    #[inline]
    pub const fn aabb_wcs(&self) -> Aabb3 {
        match *self {
            Self::Box { aabb_wcs }
            | Self::OrientedBox { aabb_wcs, .. }
            | Self::Cylinder { aabb_wcs, .. }
            | Self::OrientedCylinder { aabb_wcs, .. } => aabb_wcs,
        }
    }

    /// Returns `true` when this stock uses an axis-aligned cardinal fast path (`Box` or `Cylinder`).
    #[inline]
    pub const fn is_axis_aligned(&self) -> bool {
        matches!(self, Self::Box { .. } | Self::Cylinder { .. })
    }

    /// Constructs an [`Self::OrientedBox`] from `frame_wcs` and `local_half_extents_mm`,
    /// computing its exact tight Setup-WCS `aabb_wcs` from the 8 OBB corners.
    pub fn oriented_box(frame_wcs: RigidFrame3, local_half_extents_mm: DVec3) -> Self {
        let h = local_half_extents_mm.max(DVec3::ZERO);
        let mut aabb_wcs = Aabb3::EMPTY;
        for sx in [-1.0, 1.0] {
            for sy in [-1.0, 1.0] {
                for sz in [-1.0, 1.0] {
                    aabb_wcs.extend_point(frame_wcs.local_to_world_point(DVec3::new(
                        sx * h.x,
                        sy * h.y,
                        sz * h.z,
                    )));
                }
            }
        }
        Self::OrientedBox {
            aabb_wcs,
            local_half_extents_mm: h,
            frame_wcs,
        }
    }

    /// Constructs an [`Self::OrientedCylinder`] centered at `center_wcs` with unit `axis_dir_wcs`,
    /// `radius_mm`, and `half_length_mm`, computing its exact analytic tight Setup-WCS `aabb_wcs`.
    pub fn oriented_cylinder(
        center_wcs: DVec3,
        axis_dir_wcs: DVec3,
        radius_mm: f64,
        half_length_mm: f64,
    ) -> Self {
        let u = if axis_dir_wcs.is_finite() && axis_dir_wcs.length_squared() > 1e-12 {
            axis_dir_wcs.normalize()
        } else {
            DVec3::Z
        };
        let r = radius_mm.max(0.0);
        let h = half_length_mm.max(0.0);
        let ex = h * u.x.abs() + r * (1.0 - u.x * u.x).max(0.0).sqrt();
        let ey = h * u.y.abs() + r * (1.0 - u.y * u.y).max(0.0).sqrt();
        let ez = h * u.z.abs() + r * (1.0 - u.z * u.z).max(0.0).sqrt();
        let ext = DVec3::new(ex, ey, ez);
        Self::OrientedCylinder {
            center_wcs,
            axis_dir_wcs: u,
            radius_mm: r,
            half_length_mm: h,
            aabb_wcs: Aabb3::new(center_wcs - ext, center_wcs + ext),
        }
    }
}

/// Exact pure-`f64` Kay-Kajiya slab intersection of ray `p(t) = ray_origin + t * ray_dir`
/// (`ray_dir` unit) against an oriented box `(frame_wcs, local_half_extents_mm)`.
///
/// Returns `Some((t_min, t_max))` (not clamped to `t >= 0`) when the line intersects the OBB.
#[inline]
pub fn ray_intersect_obb(
    ray_origin: DVec3,
    ray_dir: DVec3,
    frame_wcs: &RigidFrame3,
    local_half_extents_mm: DVec3,
) -> Option<(f64, f64)> {
    let h = local_half_extents_mm;
    if h.x <= 0.0 || h.y <= 0.0 || h.z <= 0.0 {
        return None;
    }
    let o = frame_wcs.world_to_local_point(ray_origin);
    let d = frame_wcs.world_to_local_dir(ray_dir);
    let mut t_min = f64::NEG_INFINITY;
    let mut t_max = f64::INFINITY;
    for (o_i, d_i, h_i) in [(o.x, d.x, h.x), (o.y, d.y, h.y), (o.z, d.z, h.z)] {
        if d_i.abs() < 1e-12 {
            if o_i < -h_i || o_i > h_i {
                return None;
            }
        } else {
            let inv = 1.0 / d_i;
            let mut t0 = (-h_i - o_i) * inv;
            let mut t1 = (h_i - o_i) * inv;
            if t0 > t1 {
                std::mem::swap(&mut t0, &mut t1);
            }
            t_min = t_min.max(t0);
            t_max = t_max.min(t1);
            if t_min > t_max {
                return None;
            }
        }
    }
    Some((t_min, t_max))
}

/// Exact pure-`f64` intersection of ray `p(t) = ray_origin + t * ray_dir` (`ray_dir` unit) against
/// a finite oriented cylinder `(center_wcs, unit axis_dir_wcs, radius_mm, half_length_mm)`.
///
/// Intersects the infinite cylinder quadratic `|m_perp + t * d_perp|^2 <= R^2` with the axial
/// slab `-half_length_mm <= (p(t) - center_wcs) · u <= half_length_mm`.
#[inline]
pub fn ray_intersect_oriented_cylinder(
    ray_origin: DVec3,
    ray_dir: DVec3,
    center_wcs: DVec3,
    axis_dir_wcs: DVec3,
    radius_mm: f64,
    half_length_mm: f64,
) -> Option<(f64, f64)> {
    if radius_mm <= 0.0 || half_length_mm <= 0.0 {
        return None;
    }
    let u = axis_dir_wcs.normalize_or_zero();
    if u.length_squared() < 0.5 {
        return None;
    }
    let m = ray_origin - center_wcs;
    let z0 = m.dot(u);
    let dz = ray_dir.dot(u);
    let (t_ax_min, t_ax_max) = if dz.abs() < 1e-12 {
        if z0 < -half_length_mm || z0 > half_length_mm {
            return None;
        }
        (f64::NEG_INFINITY, f64::INFINITY)
    } else {
        let inv = 1.0 / dz;
        let mut t0 = (-half_length_mm - z0) * inv;
        let mut t1 = (half_length_mm - z0) * inv;
        if t0 > t1 {
            std::mem::swap(&mut t0, &mut t1);
        }
        (t0, t1)
    };

    let m_perp = m - u * z0;
    let d_perp = ray_dir - u * dz;
    let a = d_perp.length_squared();
    let b = m_perp.dot(d_perp);
    let c = m_perp.length_squared() - radius_mm * radius_mm;
    let (t_rad_min, t_rad_max) = if a < 1e-18 {
        if c > 0.0 {
            return None;
        }
        (f64::NEG_INFINITY, f64::INFINITY)
    } else {
        let disc = b * b - a * c;
        if disc < 0.0 {
            return None;
        }
        let sq = disc.sqrt();
        ((-b - sq) / a, (-b + sq) / a)
    };

    let t_min = t_ax_min.max(t_rad_min);
    let t_max = t_ax_max.min(t_rad_max);
    (t_min <= t_max).then_some((t_min, t_max))
}

/// Pure geometric 4th-axis rotary coordinate frame & chuck keep-out specification for
/// [`crate::cylindrical::CylindricalStock`] (zero `chip-cam` dependency).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RotaryStockSpec {
    pub axis: Axis3,
    /// `+1.0` for standard ISO right-hand CCW, `-1.0` for inverted CW.
    pub direction_sign: f64,
    pub axis_letter: char,
    /// Point lying on the rotary centerline in Setup WCS (`mm`).
    pub center_wcs: DVec3,
    /// Axial span `[stock_u_min, stock_u_max]` along `axis.unit_vec()`.
    pub stock_u_min: f64,
    pub stock_u_max: f64,
    /// Maximum outer radius (`mm`) of raw stock relative to `center_wcs`.
    pub stock_outer_radius_mm: f64,
    pub chuck_u_min: f64,
    pub chuck_u_max: f64,
    pub chuck_radius_mm: f64,
}

impl RotaryStockSpec {
    /// Right-handed orthonormal basis `(e1, e2, u_axis)` such that `e1 × e2 = u_axis`.
    /// For `X` (`A`) and `Y` (`B`), `e1 = +Z` so `θ = 0°` points straight up toward the spindle.
    #[inline]
    pub const fn basis(&self) -> (DVec3, DVec3, DVec3) {
        match self.axis {
            Axis3::X => (
                DVec3::new(0.0, 0.0, 1.0),
                DVec3::new(0.0, -1.0, 0.0),
                DVec3::new(1.0, 0.0, 0.0),
            ),
            Axis3::Y => (
                DVec3::new(0.0, 0.0, 1.0),
                DVec3::new(1.0, 0.0, 0.0),
                DVec3::new(0.0, 1.0, 0.0),
            ),
            Axis3::Z => (
                DVec3::new(1.0, 0.0, 0.0),
                DVec3::new(0.0, 1.0, 0.0),
                DVec3::new(0.0, 0.0, 1.0),
            ),
        }
    }

    #[inline]
    pub const fn axis_unit(&self) -> DVec3 {
        self.basis().2
    }

    /// Rotates a WCS point around this rotary centerline by `angle_deg` honoring `direction_sign`.
    #[inline]
    pub fn rotate_point_wcs(&self, pt_wcs: DVec3, angle_deg: f64) -> DVec3 {
        let (e1, e2, u_vec) = self.basis();
        let rel = pt_wcs - self.center_wcs;
        let u = rel.dot(u_vec);
        let c1 = rel.dot(e1);
        let c2 = rel.dot(e2);
        let a = (angle_deg * self.direction_sign).to_radians();
        let (sin_a, cos_a) = a.sin_cos();
        let r1 = c1 * cos_a - c2 * sin_a;
        let r2 = c1 * sin_a + c2 * cos_a;
        self.center_wcs + u_vec * u + e1 * r1 + e2 * r2
    }

    /// Rotates a free direction vector around this rotary axis by `angle_deg` honoring `direction_sign`.
    #[inline]
    pub fn rotate_vector_wcs(&self, vec: DVec3, angle_deg: f64) -> DVec3 {
        let (e1, e2, u_vec) = self.basis();
        let u = vec.dot(u_vec);
        let c1 = vec.dot(e1);
        let c2 = vec.dot(e2);
        let a = (angle_deg * self.direction_sign).to_radians();
        let (sin_a, cos_a) = a.sin_cos();
        let r1 = c1 * cos_a - c2 * sin_a;
        let r2 = c1 * sin_a + c2 * cos_a;
        (u_vec * u + e1 * r1 + e2 * r2).normalize_or_zero()
    }

    /// Transforms a WCS point into cylindrical coordinates `(u_axial_mm, theta_rad, radius_mm)`.
    #[inline]
    pub fn wcs_to_cylindrical(&self, pt_wcs: DVec3) -> (f64, f64, f64) {
        let (e1, e2, u_vec) = self.basis();
        let u_axial = pt_wcs.dot(u_vec);
        let rel = pt_wcs - self.center_wcs;
        let c1 = rel.dot(e1);
        let c2 = rel.dot(e2) * self.direction_sign;
        let r = c1.hypot(c2);
        let theta_rad = c2.atan2(c1);
        (u_axial, theta_rad, r)
    }

    /// Converts cylindrical coordinates `(u_axial_mm, theta_rad, radius_mm)` back into Setup WCS.
    #[inline]
    pub fn cylindrical_to_wcs(&self, u_axial: f64, theta_rad: f64, radius_mm: f64) -> DVec3 {
        let (e1, e2, u_vec) = self.basis();
        let (sin_t, cos_t) = theta_rad.sin_cos();
        let c1 = radius_mm * cos_t;
        let c2 = radius_mm * sin_t * self.direction_sign;
        let u_center = self.center_wcs.dot(u_vec);
        self.center_wcs + u_vec * (u_axial - u_center) + e1 * c1 + e2 * c2
    }
}

/// Errors raised during stock grid construction or simulation.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum SimError {
    #[error("simulation cancelled")]
    Cancelled,
    #[error("resolved stock bounding box is invalid or degenerate")]
    InvalidStockBounds,
}

/// Selectable compute backend preference for volumetric stock simulation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SimComputeBackendChoice {
    /// Automatically prefer `WgpuComputeBackend` when compiled with `gpu-compute` and an adapter
    /// is available, transparently falling back to `CpuExactBackend` otherwise.
    #[default]
    Auto,
    /// Prefer `WgpuComputeBackend` (falling back cleanly to `CpuExactBackend` if unavailable).
    Gpu,
    /// Force exact CPU + Rayon volumetric simulation (`CpuExactBackend`).
    Cpu,
}

impl SimComputeBackendChoice {
    pub const ALL: [Self; 3] = [Self::Auto, Self::Gpu, Self::Cpu];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto (GPU / CPU)",
            Self::Gpu => "GPU Compute (wgpu)",
            Self::Cpu => "CPU Exact (Rayon)",
        }
    }

    /// Parses a CLI/config backend token (`auto`, `gpu`/`wgpu`, `cpu`/`exact`) case-insensitively.
    pub fn from_str_loose(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "auto" => Ok(Self::Auto),
            "gpu" | "wgpu" => Ok(Self::Gpu),
            "cpu" | "exact" => Ok(Self::Cpu),
            other => Err(format!(
                "unknown simulation backend '{other}'; expected 'auto', 'gpu', or 'cpu'"
            )),
        }
    }
}

impl std::str::FromStr for SimComputeBackendChoice {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::from_str_loose(s)
    }
}

/// Metadata identifying which concrete simulation backend executed a simulation run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveSimBackendInfo {
    pub is_gpu: bool,
    pub adapter_name: String,
    pub backend_api: String,
}

impl ActiveSimBackendInfo {
    pub fn cpu() -> Self {
        Self {
            is_gpu: false,
            adapter_name: "CPU Exact (Rayon)".to_string(),
            backend_api: "CPU".to_string(),
        }
    }
}

impl Default for ActiveSimBackendInfo {
    fn default() -> Self {
        Self::cpu()
    }
}

/// Selectable volumetric stock simulation engine (`Phase 11`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SimEngineKind {
    /// Fast 2.5D Z-Dexel heightmap (or polar cylindrical grid on 4th-axis setups).
    #[default]
    Heightmap,
    /// Full 3D 3-axis orthogonal Tri-Dexel volumetric solid (accurate vertical walls & undercuts).
    TriDexel,
}

impl SimEngineKind {
    pub const ALL: [Self; 2] = [Self::Heightmap, Self::TriDexel];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Heightmap => "Heightmap (Fast)",
            Self::TriDexel => "Tri-Dexel (Volumetric 3D)",
        }
    }

    pub const fn short_slug(self) -> &'static str {
        match self {
            Self::Heightmap => "heightmap",
            Self::TriDexel => "tri-dexel",
        }
    }

    /// Parses a CLI/config engine token (`heightmap`/`2.5d`/`z-dexel`/`zdexel`,
    /// `tri-dexel`/`tridexel`/`tri_dexel`/`3d`) case-insensitively.
    pub fn from_str_loose(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "heightmap" | "2.5d" | "z-dexel" | "zdexel" => Ok(Self::Heightmap),
            "tri-dexel" | "tridexel" | "tri_dexel" | "3d" => Ok(Self::TriDexel),
            other => Err(format!(
                "unknown simulation engine '{other}'; expected 'heightmap' or 'tri-dexel'"
            )),
        }
    }
}

impl std::str::FromStr for SimEngineKind {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::from_str_loose(s)
    }
}

/// Configurable volumetric grid resolution (`06-simulation.md` §3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SimResolution {
    /// `~512 × 512` heightfield / `160³` Tri-Dexel (instant interactive updates).
    #[default]
    Standard,
    /// `~1024 × 1024` heightfield / `288³` Tri-Dexel (high-precision verification).
    Fine,
    /// `~2048 × 2048` heightfield / `448³` Tri-Dexel (ultra-fine inspection).
    Ultra,
}

impl SimResolution {
    pub const ALL: [Self; 3] = [Self::Standard, Self::Fine, Self::Ultra];

    pub const fn max_grid_dim(self) -> usize {
        match self {
            Self::Standard => 512,
            Self::Fine => 1024,
            Self::Ultra => 2048,
        }
    }

    /// Baseline grid cells along the longest stock axis for `engine` (for `TriDexel`, this is
    /// the cubic-equivalent dimension defining the `B³` voxel and `3 * B²` ray budget; thin,
    /// flat, or elongated stock adaptively refines beyond `B` within that budget).
    pub const fn max_grid_dim_for_engine(self, engine: SimEngineKind) -> usize {
        match (engine, self) {
            (SimEngineKind::Heightmap, Self::Standard) => 512,
            (SimEngineKind::Heightmap, Self::Fine) => 1024,
            (SimEngineKind::Heightmap, Self::Ultra) => 2048,
            (SimEngineKind::TriDexel, Self::Standard) => 160,
            (SimEngineKind::TriDexel, Self::Fine) => 288,
            (SimEngineKind::TriDexel, Self::Ultra) => 448,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Standard => "Standard (512)",
            Self::Fine => "Fine (1024)",
            Self::Ultra => "Ultra (2048)",
        }
    }

    /// Parses a CLI/config resolution token (`standard`/`512`/`160`, `fine`/`1024`/`288`,
    /// `ultra`/`2048`/`448`) case-insensitively.
    pub fn from_str_loose(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "standard" | "512" | "160" => Ok(Self::Standard),
            "fine" | "1024" | "288" => Ok(Self::Fine),
            "ultra" | "2048" | "448" => Ok(Self::Ultra),
            other => Err(format!(
                "unknown simulation resolution '{other}'; expected 'standard', 'fine', or 'ultra'"
            )),
        }
    }
}

impl std::str::FromStr for SimResolution {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::from_str_loose(s)
    }
}

/// UI-agnostic 3D lit vertex (`pos_mm`, `normal`, `color_rgba`, 40 bytes) ready for zero-copy
/// `bytemuck::cast_slice` GPU upload.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SimColoredVertex {
    pub pos_mm: [f32; 3],
    pub normal: [f32; 3],
    pub color_rgba: [f32; 4],
}

/// Visual-only mesh extraction & GPU rendering options for simulated 3D stock display.
///
/// Strictly decoupled from volumetric stock geometry, sweep math, crash verification,
/// and quantitative metrology (`StockErrorReport`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SimMeshOptions {
    pub color_mode: SimStockColorMode,
    pub mesh_skinning: bool,
    /// When `true`, meshers populate parallel [`SimStockMesh::vertex_op_idx`] tags
    /// (`UNCUT_OP_IDX` for uncut raw stock faces, else cutting operation index) for
    /// backend-agnostic surface-speed & finish post-passes.
    pub include_vertex_op_idx: bool,
}

impl SimMeshOptions {
    #[inline]
    pub const fn new(color_mode: SimStockColorMode, mesh_skinning: bool) -> Self {
        Self {
            color_mode,
            mesh_skinning,
            include_vertex_op_idx: color_mode.is_surface_analysis_heatmap(),
        }
    }

    #[inline]
    pub const fn with_vertex_op_idx(mut self, include_vertex_op_idx: bool) -> Self {
        self.include_vertex_op_idx = include_vertex_op_idx;
        self
    }
}

impl From<SimStockColorMode> for SimMeshOptions {
    #[inline]
    fn from(color_mode: SimStockColorMode) -> Self {
        Self::new(color_mode, false)
    }
}

/// Triangulated 3D machined stock mesh (`pos_mm`, `normal`, `color_rgba` in Setup WCS).
#[derive(Debug, Clone, Default)]
pub struct SimStockMesh {
    pub vertices: Vec<SimColoredVertex>,
    pub indices: Vec<u32>,
    /// Optional parallel per-vertex cutting operation index (`UNCUT_OP_IDX` for uncut stock).
    /// Empty when [`SimMeshOptions::include_vertex_op_idx`] was `false`.
    pub vertex_op_idx: Vec<u32>,
}

/// Tracks the exact timeline position `(seg_idx, seg_u)` of an incrementally synchronized
/// [`crate::SimulatedStock`]: all segments `0..seg_idx` are fully swept, plus the prefix
/// `[0.0 .. seg_u]` of segment `seg_idx`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StockPlaybackCursor {
    pub seg_idx: usize,
    pub seg_u: f64,
}

/// Exact `f64` radial profile `P(r)` and shank/holder envelope of a [`Tool`] (`06-simulation.md`),
/// delegating all analytic cutter profile math to [`AnalyticCutterEnvelope`].
#[derive(Debug, Clone, Copy)]
pub struct RadialCutterProfile {
    pub cutting_radius_mm: f64,
    pub shank_radius_mm: f64,
    pub holder: HolderProfile,
    pub flute_length_mm: f64,
    pub stickout_length_mm: f64,
    pub overall_length_mm: f64,
    pub is_center_cutting: bool,
    pub max_safe_plunge_depth_mm: f64,
    /// Relieved neck radius (`mm`) for [`CutterGeometry::ThreadMill`] (`< cutting_radius_mm`).
    /// Equals `cutting_radius_mm` for standard monotonic cutters.
    pub neck_radius_mm: f64,
    /// Usable relieved-neck reach (`mm`) above the tip before the full-diameter shank begins.
    /// Equals `flute_length_mm` for standard monotonic cutters.
    pub neck_length_mm: f64,
    /// Axial tooth pitch (`mm`) for [`CutterGeometry::ThreadMill`] (`0.0` for other cutters).
    pub thread_pitch_mm: f64,
    /// Active V-tooth ring count (`1` = single-point, `>1` = multi-form; `0` for other cutters).
    pub teeth_count: u32,
    /// Included thread flank angle in degrees (typically `60°`; `0.0` for other cutters).
    pub thread_angle_deg: f64,
    /// `true` when constructed from [`CutterGeometry::ThreadMill`] (periodic V-tooth band).
    pub is_thread_mill: bool,
    /// `true` for any relieved-neck undercut cutter (`ThreadMill`, `LollipopEndmill`,
    /// `SlotMill`, `DovetailCutter`).
    pub has_relieved_neck: bool,
    /// `true` for bounded-head undercut cutters (`LollipopEndmill`, `SlotMill`, `DovetailCutter`).
    pub has_bounded_undercut_head: bool,
    assembly: ToolAssemblyEnvelope,
}

impl RadialCutterProfile {
    /// Builds the exact radial height function `P(r)` and holder clearance envelope for `tool`
    /// from canonical [`ToolAssemblyEnvelope::from_tool`].
    pub fn from_tool(tool: &Tool) -> Self {
        let assembly = ToolAssemblyEnvelope::from_tool(tool);
        let (thread_pitch_mm, teeth_count, thread_angle_deg) = match assembly.envelope.shape() {
            CutterEnvelopeShape::ThreadMill {
                pitch_mm,
                teeth_count,
                thread_angle_deg,
                ..
            } => (pitch_mm, teeth_count, thread_angle_deg),
            _ => (0.0, 0, 0.0),
        };

        Self {
            cutting_radius_mm: assembly.cutting_radius_mm(),
            shank_radius_mm: assembly.shank_radius_mm(),
            holder: assembly.holder,
            flute_length_mm: assembly.flute_length_mm(),
            stickout_length_mm: assembly.stickout_length_mm,
            overall_length_mm: assembly.overall_length_mm(),
            is_center_cutting: assembly.is_center_cutting,
            max_safe_plunge_depth_mm: assembly.max_safe_plunge_depth_mm,
            neck_radius_mm: assembly.neck_radius_mm(),
            neck_length_mm: assembly.neck_length_mm(),
            thread_pitch_mm,
            teeth_count,
            thread_angle_deg,
            is_thread_mill: assembly.is_thread_mill(),
            has_relieved_neck: assembly.has_relieved_neck(),
            has_bounded_undercut_head: assembly.has_bounded_undercut_head(),
            assembly,
        }
    }

    /// Underlying shared [`ToolAssemblyEnvelope`] from `chip-tools`.
    #[inline]
    pub const fn assembly(&self) -> &ToolAssemblyEnvelope {
        &self.assembly
    }

    /// Underlying shared [`AnalyticCutterEnvelope`] from `chip-tools`.
    #[inline]
    pub const fn envelope(&self) -> &AnalyticCutterEnvelope {
        &self.assembly.envelope
    }

    /// Maximum usable reach above the cutter tip before the non-cutting shank begins:
    /// `neck_length_mm` for relieved-neck thread mills, `flute_length_mm` for all other cutters.
    #[inline]
    pub fn effective_reach_mm(&self) -> f64 {
        self.assembly.envelope.effective_reach_mm()
    }

    /// Returns `(z_start, tooth_step, n_teeth, tan_half_angle)` describing the periodic V-tooth
    /// cutting band of a [`chip_tools::CutterGeometry::ThreadMill`] within `z ∈ [0, flute_length_mm]`.
    #[inline]
    pub fn thread_mill_tooth_band_params(&self) -> (f64, f64, u32, f64) {
        self.assembly.envelope.thread_mill_tooth_band_params()
    }

    /// Evaluates the V-tooth radial envelope `R_tooth(z_local)` inside `[0, flute_length_mm]`
    /// for a [`chip_tools::CutterGeometry::ThreadMill`], clamped to `[neck_radius_mm, cutting_radius_mm]`.
    #[inline]
    pub fn thread_mill_tooth_radius_at_z(&self, z_local: f64) -> f64 {
        self.assembly
            .envelope
            .thread_mill_tooth_radius_at_z(z_local)
    }

    /// Evaluates the height-dependent cutter radius `R(z_local)` at axial height `z_local` above
    /// the tool tip (`0 <= z_local <= stickout_length_mm`), supporting non-monotonic undercut
    /// profiles such as relieved-neck thread mills.
    #[inline]
    pub fn cutter_radius_at_z(&self, z_local: f64) -> Option<f64> {
        let max_z = self.stickout_length_mm.max(self.effective_reach_mm());
        self.assembly
            .envelope
            .cutter_radius_at_z_within(z_local, max_z)
    }

    /// Pushes exact local axial intervals `(dz_lo, dz_hi)` where a [`chip_tools::CutterGeometry::ThreadMill`]
    /// occupies radial distance `r_mm` from the spindle axis.
    #[inline]
    pub fn thread_mill_axial_intervals_at_radius(&self, r_mm: f64, out: &mut Vec<(f64, f64)>) {
        self.assembly
            .envelope
            .push_thread_mill_axial_intervals_at_radius(r_mm, out);
    }

    /// Returns `cot(θ) = 1 / tan(θ)` when the cutter has a conical flute envelope (`Chamfer` / `V-Bit` / `Drill`).
    #[inline]
    pub fn conical_slope_cot_theta(&self) -> Option<f64> {
        self.assembly.envelope.conical_slope_cot()
    }

    /// Evaluates axial offset `dz >= 0` from the cutter tip `(0, 0, 0)` to the lower cutting
    /// envelope at radial distance `r_mm` from the spindle axis (`None` if `r_mm > cutting_radius_mm`).
    #[inline]
    pub fn tip_to_envelope_dz(&self, r_mm: f64) -> Option<f64> {
        self.assembly.envelope.profile_dz_at_radius(r_mm)
    }

    /// Evaluates the exact bounded axial cutting interval `(dz_lo, dz_hi)` above the cutter tip
    /// at radial distance `r_mm` (`None` if `r_mm > cutting_radius_mm`).
    #[inline]
    pub fn cutting_z_interval_at_radius(&self, r_mm: f64) -> Option<(f64, f64)> {
        self.assembly.envelope.cutting_z_interval_at_radius(r_mm)
    }

    /// Evaluates the exact cutting-head horizontal radius `r(dz)` strictly within `[0, flute_length_mm]`.
    #[inline]
    pub fn cutting_radius_at_dz(&self, dz_mm: f64) -> Option<f64> {
        self.assembly.envelope.cutting_radius_at_dz(dz_mm)
    }

    /// Axial height above the cutter tip swept on X/Y horizontal dexel planes (`effective_reach_mm`
    /// for `ThreadMill`, `flute_length_mm` for monotonic and bounded undercut cutters).
    #[inline]
    pub fn horizontal_cut_max_height_mm(&self) -> f64 {
        if self.is_thread_mill {
            self.effective_reach_mm()
        } else {
            self.flute_length_mm
        }
    }

    /// Evaluates the exact cutting envelope radius `r(dz) >= 0` at axial height `dz_mm >= 0` above
    /// the cutter tip `(0, 0, 0)` (exact inverse of [`Self::tip_to_envelope_dz`]).
    #[inline]
    pub fn radius_at_height_dz(&self, dz_mm: f64) -> Option<f64> {
        self.assembly.envelope.radius_at_dz(dz_mm)
    }

    /// Evaluates the exact holder radius (`mm`) at axial height `dz` above the cutter tip
    /// (`None` below `stickout_length_mm`, collet nut, linear cone, and `1.25×` upper body to `+∞`).
    #[inline]
    pub fn holder_radius_at_dz(&self, dz: f64) -> Option<f64> {
        self.assembly.holder.radius_at_dz(dz)
    }

    /// Exact inverse of [`Self::holder_radius_at_dz`]: returns the lowest axial height
    /// `dz >= stickout_length_mm` where the holder reaches radial distance `r_eff`, or `None`
    /// if `r_eff > holder.body_radius_mm`.
    #[inline]
    pub fn holder_min_dz_for_radius(&self, r_eff: f64) -> Option<f64> {
        self.assembly.holder.min_dz_for_radius(r_eff)
    }

    /// Maximum radial extent of the holder assembly (`1.25×` upper holder body radius, `mm`).
    #[inline]
    pub const fn holder_max_radius_mm(&self) -> f64 {
        self.assembly.holder.body_radius_mm
    }

    /// Maximum envelope radius among cutting flutes, shank, and full collet/holder body.
    #[inline]
    pub fn max_assembly_radius_mm(&self) -> f64 {
        self.assembly.max_assembly_radius_mm()
    }
}

/// Per-operation cutter descriptor passed to [`crate::SimStockBackend::sweep_batch`].
#[derive(Debug, Clone, Copy)]
pub struct SweepToolSpec {
    pub profile: RadialCutterProfile,
    pub is_flat_endmill: bool,
}

/// Verification tolerances governing Rules 1–4 inside a volumetric stock sweep.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct StockVerifyTolerances {
    pub gouge_tol_mm: f64,
    pub rapid_crash_tol_mm: f64,
    pub radial_wall_skin_mm: f64,
}

impl Default for StockVerifyTolerances {
    fn default() -> Self {
        Self {
            gouge_tol_mm: 0.02,
            rapid_crash_tol_mm: 0.02,
            radial_wall_skin_mm: 0.018,
        }
    }
}

/// Pure geometric sweep primitive consumed by all three stock engines (zero `chip-cam` dependency).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SweepMotion {
    /// Linear 3D chord (`p0 -> p1`) with optional simultaneous 4th-axis rotary interpolation.
    Linear {
        p0: DVec3,
        p1: DVec3,
        rotary_deg_0: f64,
        rotary_deg_1: f64,
    },
    /// Planar constant-Z circular arc in XY (exact closed-form distance in Heightfield;
    /// arc-sampled in Tri-Dexel and Cylindrical).
    PlanarArcXY {
        start: DVec3,
        end: DVec3,
        center_xy: DVec2,
        radius_mm: f64,
        a0_rad: f64,
        signed_sweep_rad: f64,
        rotary_deg_0: f64,
        rotary_deg_1: f64,
    },
}

impl SweepMotion {
    #[inline]
    pub fn length_mm(&self) -> f64 {
        match *self {
            Self::Linear { p0, p1, .. } => (p1 - p0).length(),
            Self::PlanarArcXY {
                radius_mm,
                signed_sweep_rad,
                ..
            } => radius_mm.abs() * signed_sweep_rad.abs(),
        }
    }

    #[inline]
    pub fn rotary_delta_deg(&self) -> f64 {
        match *self {
            Self::Linear {
                rotary_deg_0,
                rotary_deg_1,
                ..
            }
            | Self::PlanarArcXY {
                rotary_deg_0,
                rotary_deg_1,
                ..
            } => (rotary_deg_1 - rotary_deg_0).abs(),
        }
    }

    #[inline]
    pub fn sample_point(&self, t: f64) -> DVec3 {
        let u = t.clamp(0.0, 1.0);
        match *self {
            Self::Linear { p0, p1, .. } => p0.lerp(p1, u),
            Self::PlanarArcXY {
                start,
                end,
                center_xy,
                radius_mm,
                a0_rad,
                signed_sweep_rad,
                ..
            } => {
                if u <= 0.0 {
                    start
                } else if u >= 1.0 {
                    end
                } else {
                    let ang = a0_rad + signed_sweep_rad * u;
                    let (sin_a, cos_a) = ang.sin_cos();
                    DVec3::new(
                        center_xy.x + radius_mm * cos_a,
                        center_xy.y + radius_mm * sin_a,
                        start.z + (end.z - start.z) * u,
                    )
                }
            }
        }
    }

    #[inline]
    pub fn sample_rotary_deg(&self, t: f64) -> f64 {
        let u = t.clamp(0.0, 1.0);
        match *self {
            Self::Linear {
                rotary_deg_0,
                rotary_deg_1,
                ..
            }
            | Self::PlanarArcXY {
                rotary_deg_0,
                rotary_deg_1,
                ..
            } => rotary_deg_0 + (rotary_deg_1 - rotary_deg_0) * u,
        }
    }
}

/// One motion chord inside a batch submitted to [`crate::SimStockBackend::sweep_batch`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SweepChord {
    pub motion: SweepMotion,
    pub op_idx: u32,
    pub is_rapid: bool,
    pub profile_idx: usize,
    pub verify_tol: StockVerifyTolerances,
}

/// Per-span / per-row worst-case Rule 1–4 violation accumulator shared by all 3 stock engines.
#[derive(Debug, Default, Clone, Copy)]
pub struct SpanRuleViolations {
    pub rapid: Option<(f64, DVec3)>,
    pub gouge: Option<(f64, DVec3)>,
    pub flute: Option<(f64, DVec3)>,
    pub neck: Option<(f64, DVec3)>,
    pub holder: Option<(f64, DVec3)>,
    /// Input batch chord index (`0..chords.len()`) corresponding to each winning violation slot
    /// (`[rapid, gouge, flute, neck, holder]`) so batched GPU sweeps attribute diagnostics to the
    /// exact offending motion segment.
    pub chord_indices: [u32; 5],
}

impl SpanRuleViolations {
    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.rapid.is_none()
            && self.gouge.is_none()
            && self.flute.is_none()
            && self.neck.is_none()
            && self.holder.is_none()
    }

    #[inline]
    pub fn update_slot(slot: &mut Option<(f64, DVec3)>, depth_mm: f64, loc_wcs: DVec3) -> bool {
        if slot.is_none_or(|(cur, _)| depth_mm > cur) {
            *slot = Some((depth_mm, loc_wcs));
            true
        } else {
            false
        }
    }

    #[inline]
    pub fn record_rapid(&mut self, depth_mm: f64, loc_wcs: DVec3) {
        self.record_rapid_at(depth_mm, loc_wcs, 0);
    }

    #[inline]
    pub fn record_rapid_at(&mut self, depth_mm: f64, loc_wcs: DVec3, chord_idx: u32) {
        let had = self.rapid.is_some();
        Self::update_slot(&mut self.rapid, depth_mm, loc_wcs);
        self.chord_indices[0] = if had {
            self.chord_indices[0].min(chord_idx)
        } else {
            chord_idx
        };
    }

    #[inline]
    pub fn record_gouge(&mut self, depth_mm: f64, loc_wcs: DVec3) {
        self.record_gouge_at(depth_mm, loc_wcs, 0);
    }

    #[inline]
    pub fn record_gouge_at(&mut self, depth_mm: f64, loc_wcs: DVec3, chord_idx: u32) {
        let had = self.gouge.is_some();
        Self::update_slot(&mut self.gouge, depth_mm, loc_wcs);
        self.chord_indices[1] = if had {
            self.chord_indices[1].min(chord_idx)
        } else {
            chord_idx
        };
    }

    #[inline]
    pub fn record_flute(&mut self, depth_mm: f64, loc_wcs: DVec3) {
        self.record_flute_at(depth_mm, loc_wcs, 0);
    }

    #[inline]
    pub fn record_flute_at(&mut self, depth_mm: f64, loc_wcs: DVec3, chord_idx: u32) {
        let had = self.flute.is_some();
        Self::update_slot(&mut self.flute, depth_mm, loc_wcs);
        self.chord_indices[2] = if had {
            self.chord_indices[2].min(chord_idx)
        } else {
            chord_idx
        };
    }

    #[inline]
    pub fn record_neck(&mut self, depth_mm: f64, loc_wcs: DVec3) {
        self.record_neck_at(depth_mm, loc_wcs, 0);
    }

    #[inline]
    pub fn record_neck_at(&mut self, depth_mm: f64, loc_wcs: DVec3, chord_idx: u32) {
        let had = self.neck.is_some();
        Self::update_slot(&mut self.neck, depth_mm, loc_wcs);
        self.chord_indices[3] = if had {
            self.chord_indices[3].min(chord_idx)
        } else {
            chord_idx
        };
    }

    #[inline]
    pub fn record_holder(&mut self, depth_mm: f64, loc_wcs: DVec3) {
        self.record_holder_at(depth_mm, loc_wcs, 0);
    }

    #[inline]
    pub fn record_holder_at(&mut self, depth_mm: f64, loc_wcs: DVec3, chord_idx: u32) {
        let had = self.holder.is_some();
        Self::update_slot(&mut self.holder, depth_mm, loc_wcs);
        self.chord_indices[4] = if had {
            self.chord_indices[4].min(chord_idx)
        } else {
            chord_idx
        };
    }

    #[inline]
    pub fn merge(&mut self, other: Self) {
        if let Some((d, p)) = other.rapid {
            self.record_rapid_at(d, p, other.chord_indices[0]);
        }
        if let Some((d, p)) = other.gouge {
            self.record_gouge_at(d, p, other.chord_indices[1]);
        }
        if let Some((d, p)) = other.flute {
            self.record_flute_at(d, p, other.chord_indices[2]);
        }
        if let Some((d, p)) = other.neck {
            self.record_neck_at(d, p, other.chord_indices[3]);
        }
        if let Some((d, p)) = other.holder {
            self.record_holder_at(d, p, other.chord_indices[4]);
        }
    }
}

/// Output returned by [`crate::SimStockBackend::sweep_batch`].
#[derive(Debug, Default, Clone, Copy)]
pub struct BatchSweepOutput {
    pub mutated: bool,
    pub violations: SpanRuleViolations,
}

/// Exact analytic horizontal planar B-Rep face (`±Z`) used by Heightfield and Tri-Dexel target
/// rasterizers so circular holes, counterbores, and bosses suffer zero polygonal chord sag.
#[derive(Debug, Clone)]
pub struct AnalyticHorizFace {
    pub outer: ArcPolyline2D,
    pub inners: Vec<ArcPolyline2D>,
    pub aabb: Aabb2,
    pub z_wcs: f64,
    /// `+1` for downward-facing (`n_wcs.z < 0`, entering solid along `+Z`),
    /// `-1` for upward-facing (`n_wcs.z > 0`, exiting solid along `+Z`).
    pub dir_sign: i8,
}

/// Target surface triangle in Setup WCS with optional exact analytic plane `(origin_wcs, normal_wcs)`
/// for sloped planar/chamfer B-Rep faces.
#[derive(Debug, Clone, Copy)]
pub struct TargetTriangle {
    pub v: [DVec3; 3],
    pub analytic_plane: Option<(DVec3, DVec3)>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sim_colored_vertex_has_exact_40_byte_pod_gpu_layout() {
        assert_eq!(std::mem::size_of::<SimColoredVertex>(), 40);
        assert_eq!(std::mem::align_of::<SimColoredVertex>(), 4);
        assert_eq!(std::mem::offset_of!(SimColoredVertex, pos_mm), 0);
        assert_eq!(std::mem::offset_of!(SimColoredVertex, normal), 12);
        assert_eq!(std::mem::offset_of!(SimColoredVertex, color_rgba), 24);

        let verts = [
            SimColoredVertex {
                pos_mm: [1.0, 2.0, 3.0],
                normal: [0.0, 0.0, 1.0],
                color_rgba: [0.5, 0.6, 0.7, 1.0],
            },
            bytemuck::Zeroable::zeroed(),
        ];
        let bytes: &[u8] = bytemuck::cast_slice(&verts);
        assert_eq!(bytes.len(), 80);
        let roundtrip: &[SimColoredVertex] = bytemuck::cast_slice(bytes);
        assert_eq!(roundtrip, &verts);
    }

    #[test]
    fn axis3_coordinate_permutations_are_self_consistent() {
        let p = DVec3::new(11.0, 22.0, 33.0);
        for axis in Axis3::ALL {
            let u = axis.u_axis().get(p);
            let v = axis.v_axis().get(p);
            let w = axis.w_axis().get(p);
            assert_eq!(axis.from_uvw(u, v, w), p);
            let dims = [10usize, 20, 30];
            assert_eq!(
                axis.from_uvw_usize(
                    axis.u_axis().get_usize(dims),
                    axis.v_axis().get_usize(dims),
                    axis.w_axis().get_usize(dims),
                ),
                dims
            );
        }
    }
}
