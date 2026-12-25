//! Stateless post-simulation volumetric stock caliper & metrology probe kernels (`chip-stock`).
//!
//! Provides a single canonical implementation for `Point`, `Ray` (with multi-span solid intervals
//! and intermediate undercut air cavities), `GrooveSection`, and `RotaryUZones` probing across
//! [`HeightfieldStock`], [`TriDexelStock`], and [`CylindricalStock`].

use std::f64::consts::TAU;

use chip_math::{Aabb3, DVec3};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{
    backend::{SimulatedStock, StockModelKind},
    cylindrical::CylindricalStock,
    heightfield::HeightfieldStock,
    tridexel::{TriDexelStock, spans_contain_coord},
    types::{Axis3, RotaryStockSpec},
};

/// Errors produced by stock caliper probe validation or evaluation.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum StockCaliperError {
    #[error("invalid stock caliper probe geometry: {reason}")]
    InvalidProbeGeometry { reason: String },
    #[error("unsupported stock kind '{actual}' for this probe (expected {expected})")]
    UnsupportedStockKind {
        expected: &'static str,
        actual: &'static str,
    },
}

/// Stable lowercase slug identifying the volumetric stock model representation.
#[must_use]
pub const fn stock_kind_slug(kind: StockModelKind) -> &'static str {
    match kind {
        StockModelKind::Heightfield25D => "heightfield",
        StockModelKind::TriDexel3D => "tri_dexel",
        StockModelKind::Cylindrical4Axis(_) => "cylindrical",
    }
}

/// Result of a stateless post-simulation point probe on simulated stock.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StockPointProbeReport {
    pub query_point_wcs: [f64; 3],
    pub stock_kind: String,
    pub hit: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface_z_wcs: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bottom_z_wcs: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial_top_z_wcs: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remaining_thickness_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cut_depth_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_z_wcs: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_deviation_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotary_u_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotary_theta_deg: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotary_radius_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotary_initial_radius_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotary_target_radius_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotary_target_deviation_mm: Option<f64>,
}

/// Single contiguous solid interval intersected by a caliper ray along `origin + t * dir`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct StockRaySpan {
    pub t_enter: f64,
    pub t_exit: f64,
    pub length_mm: f64,
    pub entry_wcs: [f64; 3],
    pub exit_wcs: [f64; 3],
}

/// Intermediate air-gap cavity lying strictly between two consecutive solid spans along a ray
/// (for example, a T-slot or dovetail undercut slot between an overhanging roof and a floor).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct StockAirCavity {
    pub t_start: f64,
    pub t_end: f64,
    pub height_mm: f64,
    pub start_wcs: [f64; 3],
    pub end_wcs: [f64; 3],
}

/// Complete multi-span solid + undercut cavity report for a caliper ray cast through simulated stock.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StockRayProbeReport {
    pub origin_wcs: [f64; 3],
    pub dir_wcs: [f64; 3],
    pub hit: bool,
    pub span_count: usize,
    pub spans: Vec<StockRaySpan>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cavities: Vec<StockAirCavity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_cavity_height_mm: Option<f64>,
}

/// Cross-section groove width and depth measurement across a line in Setup WCS XY.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StockGrooveSectionReport {
    pub start_xy_wcs: [f64; 2],
    pub end_xy_wcs: [f64; 2],
    pub z_ref_wcs: f64,
    pub sample_count: usize,
    pub min_z_wcs: f64,
    pub max_z_wcs: f64,
    pub groove_depth_mm: f64,
    pub top_width_mm: f64,
    pub bottom_width_mm: f64,
}

/// Axial interval `[u_min_mm, u_max_mm]` along a 4th-axis rotary stock centerline.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RotaryUZoneSpec {
    pub u_min_mm: f64,
    pub u_max_mm: f64,
}

/// Remaining radius and target-deviation metrics within one rotary axial zone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RotaryUZoneSummary {
    pub u_min_mm: f64,
    pub u_max_mm: f64,
    pub sample_count: usize,
    pub min_radius_mm: f64,
    pub max_radius_mm: f64,
    pub mean_radius_mm: f64,
    pub target_sample_count: usize,
    pub rms_mm: f64,
    pub signed_bias_mm: f64,
    pub max_gouge_mm: f64,
    pub in_tol_pct: f64,
}

/// Aggregate and per-zone rotary axial caliper metrics across requested `[u_min, u_max]` intervals.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RotaryUZonesReport {
    pub zones: Vec<RotaryUZoneSummary>,
    pub sample_count: usize,
    pub rms_mm: f64,
    pub signed_bias_mm: f64,
    pub max_gouge_mm: f64,
    pub in_tol_pct: f64,
}

/// Stateless post-simulation point surface probe on `stock`.
pub fn probe_stock_point(
    stock: &SimulatedStock,
    target_tridexel: Option<&TriDexelStock>,
    point_wcs: DVec3,
) -> Result<StockPointProbeReport, StockCaliperError> {
    if !point_wcs.is_finite() {
        return Err(StockCaliperError::InvalidProbeGeometry {
            reason: "probe point coordinates must be finite".to_string(),
        });
    }
    let kind_slug = stock_kind_slug(stock.kind()).to_string();
    match stock {
        SimulatedStock::Heightfield(hf) => Ok(probe_heightfield_point(hf, point_wcs, kind_slug)),
        SimulatedStock::TriDexel(td) => Ok(probe_tridexel_point(
            td,
            target_tridexel,
            point_wcs,
            kind_slug,
        )),
        SimulatedStock::Cylindrical(cyl) => Ok(probe_cylindrical_point(cyl, point_wcs, kind_slug)),
    }
}

fn probe_heightfield_point(
    hf: &HeightfieldStock,
    point_wcs: DVec3,
    stock_kind: String,
) -> StockPointProbeReport {
    let ix = ((point_wcs.x - hf.origin_wcs.x) / hf.dx_mm).floor() as isize;
    let iy = ((point_wcs.y - hf.origin_wcs.y) / hf.dy_mm).floor() as isize;
    let in_grid = ix >= 0 && iy >= 0 && (ix as usize) < hf.nx && (iy as usize) < hf.ny;
    let (surface_z_wcs, bottom_z_wcs, target_z_wcs) = if in_grid {
        let idx = (iy as usize) * hf.nx + (ix as usize);
        let z_top = hf.z_stock[idx];
        let z_bot = hf.z_bottom[idx];
        let z_tgt = hf.z_target[idx];
        (
            z_top
                .is_finite()
                .then_some(f64::from(z_top) + hf.origin_wcs.z),
            z_bot
                .is_finite()
                .then_some(f64::from(z_bot) + hf.origin_wcs.z),
            z_tgt
                .is_finite()
                .then_some(f64::from(z_tgt) + hf.origin_wcs.z),
        )
    } else {
        (None, None, None)
    };
    let initial_top = Some(hf.max_initial_top_z_mm);
    let remaining_thickness_mm = match (surface_z_wcs, bottom_z_wcs) {
        (Some(top), Some(bot)) => Some((top - bot).max(0.0)),
        _ => None,
    };
    let cut_depth_mm = surface_z_wcs.map(|top| (hf.max_initial_top_z_mm - top).max(0.0));
    let target_deviation_mm = match (surface_z_wcs, target_z_wcs) {
        (Some(sz), Some(tz)) => Some(sz - tz),
        _ => None,
    };
    StockPointProbeReport {
        query_point_wcs: [point_wcs.x, point_wcs.y, point_wcs.z],
        stock_kind,
        hit: surface_z_wcs.is_some(),
        surface_z_wcs,
        bottom_z_wcs,
        initial_top_z_wcs: initial_top,
        remaining_thickness_mm,
        cut_depth_mm,
        target_z_wcs,
        target_deviation_mm,
        rotary_u_mm: None,
        rotary_theta_deg: None,
        rotary_radius_mm: None,
        rotary_initial_radius_mm: None,
        rotary_target_radius_mm: None,
        rotary_target_deviation_mm: None,
    }
}

fn probe_tridexel_point(
    td: &TriDexelStock,
    target_tridexel: Option<&TriDexelStock>,
    point_wcs: DVec3,
    stock_kind: String,
) -> StockPointProbeReport {
    let aabb = td.aabb_wcs();
    let initial_top = aabb.is_valid().then_some(aabb.max.z);
    let ix = ((point_wcs.x - td.origin_wcs.x) / td.dx_mm()).floor() as isize;
    let iy = ((point_wcs.y - td.origin_wcs.y) / td.dy_mm()).floor() as isize;
    let in_grid = ix >= 0 && iy >= 0 && (ix as usize) < td.nx() && (iy as usize) < td.ny();
    let (surface_z_wcs, bottom_z_wcs, remaining_thickness_mm) = if in_grid {
        let spans = td.plane(Axis3::Z).ray_spans(ix as usize, iy as usize);
        if spans.is_empty() {
            (None, None, None)
        } else {
            let mut min_z = f64::INFINITY;
            let mut max_z = f64::NEG_INFINITY;
            let mut thick = 0.0;
            for sp in spans.iter() {
                min_z = min_z.min(sp.min_mm);
                max_z = max_z.max(sp.max_mm);
                thick += (sp.max_mm - sp.min_mm).max(0.0);
            }
            (Some(max_z), Some(min_z), Some(thick))
        }
    } else {
        (None, None, None)
    };
    let cut_depth_mm = match (initial_top, surface_z_wcs) {
        (Some(init), Some(top)) => Some((init - top).max(0.0)),
        _ => None,
    };
    let target_z_wcs = target_tridexel.and_then(|tgt| tgt.sample_top_z(point_wcs.x, point_wcs.y));
    let target_deviation_mm = match (surface_z_wcs, target_z_wcs) {
        (Some(sz), Some(tz)) => Some(sz - tz),
        _ => None,
    };
    StockPointProbeReport {
        query_point_wcs: [point_wcs.x, point_wcs.y, point_wcs.z],
        stock_kind,
        hit: surface_z_wcs.is_some(),
        surface_z_wcs,
        bottom_z_wcs,
        initial_top_z_wcs: initial_top,
        remaining_thickness_mm,
        cut_depth_mm,
        target_z_wcs,
        target_deviation_mm,
        rotary_u_mm: None,
        rotary_theta_deg: None,
        rotary_radius_mm: None,
        rotary_initial_radius_mm: None,
        rotary_target_radius_mm: None,
        rotary_target_deviation_mm: None,
    }
}

fn rotary_basis(rot: &RotaryStockSpec) -> (DVec3, DVec3, DVec3) {
    match rot.axis {
        Axis3::X => (DVec3::X, DVec3::Y, DVec3::Z),
        Axis3::Y => (DVec3::Y, DVec3::NEG_X, DVec3::Z),
        Axis3::Z => (DVec3::Z, DVec3::X, DVec3::Y),
    }
}

fn probe_cylindrical_point(
    cyl: &CylindricalStock,
    point_wcs: DVec3,
    stock_kind: String,
) -> StockPointProbeReport {
    let (e_u, e_v, e_w) = rotary_basis(&cyl.rotary);
    let rel = point_wcs - cyl.rotary.center_wcs;
    let u = rel.dot(e_u);
    let v = rel.dot(e_v);
    let w = rel.dot(e_w);
    let theta_rad = w.atan2(v).rem_euclid(TAU);
    let theta_deg = theta_rad.to_degrees();

    let iu = ((u - cyl.u_min) / cyl.du).floor() as isize;
    let in_range = iu >= 0 && (iu as usize) < cyl.nu && cyl.ntheta > 0;
    let (r_stock, r_init, r_target) = if in_range {
        let it = ((theta_rad / cyl.dtheta).round() as usize) % cyl.ntheta;
        let idx = (iu as usize) * cyl.ntheta + it;
        let rs = f64::from(cyl.r_stock[idx]).max(0.0);
        let ri = f64::from(cyl.r_init[idx]).max(0.0);
        let rt = f64::from(cyl.r_target[idx]);
        (Some(rs), Some(ri), (rt >= 0.0).then_some(rt))
    } else {
        (None, None, None)
    };
    let cut_depth_mm = match (r_init, r_stock) {
        (Some(ri), Some(rs)) => Some((ri - rs).max(0.0)),
        _ => None,
    };
    let radial_dev = match (r_stock, r_target) {
        (Some(rs), Some(rt)) => Some(rs - rt),
        _ => None,
    };
    StockPointProbeReport {
        query_point_wcs: [point_wcs.x, point_wcs.y, point_wcs.z],
        stock_kind,
        hit: r_stock.is_some_and(|r| r > 1e-6),
        surface_z_wcs: None,
        bottom_z_wcs: None,
        initial_top_z_wcs: None,
        remaining_thickness_mm: r_stock,
        cut_depth_mm,
        target_z_wcs: None,
        target_deviation_mm: radial_dev,
        rotary_u_mm: Some(u),
        rotary_theta_deg: Some(theta_deg),
        rotary_radius_mm: r_stock,
        rotary_initial_radius_mm: r_init,
        rotary_target_radius_mm: r_target,
        rotary_target_deviation_mm: radial_dev,
    }
}

fn ray_aabb_slab(origin: DVec3, dir: DVec3, aabb: Aabb3) -> Option<(f64, f64)> {
    let mut tmin = 0.0_f64;
    let mut tmax = f64::INFINITY;
    for axis in 0..3 {
        let (o, d, bmin, bmax) = match axis {
            0 => (origin.x, dir.x, aabb.min.x, aabb.max.x),
            1 => (origin.y, dir.y, aabb.min.y, aabb.max.y),
            _ => (origin.z, dir.z, aabb.min.z, aabb.max.z),
        };
        if d.abs() <= 1e-12 {
            if o < bmin || o > bmax {
                return None;
            }
        } else {
            let mut t1 = (bmin - o) / d;
            let mut t2 = (bmax - o) / d;
            if t1 > t2 {
                std::mem::swap(&mut t1, &mut t2);
            }
            tmin = tmin.max(t1);
            tmax = tmax.min(t2);
            if tmin > tmax {
                return None;
            }
        }
    }
    if tmax >= tmin && tmax >= 0.0 {
        Some((tmin, tmax))
    } else {
        None
    }
}

fn spans_from_axis_intervals(
    origin: DVec3,
    dir: DVec3,
    axis: Axis3,
    raw_spans: &[(f64, f64)],
) -> Vec<StockRaySpan> {
    let o_w = axis.get(origin);
    let d_w = axis.get(dir);
    if d_w.abs() <= 1e-12 {
        return Vec::new();
    }
    let mut intervals: Vec<(f64, f64)> = Vec::with_capacity(raw_spans.len());
    for &(lo, hi) in raw_spans {
        let mut t0 = (lo - o_w) / d_w;
        let mut t1 = (hi - o_w) / d_w;
        if t0 > t1 {
            std::mem::swap(&mut t0, &mut t1);
        }
        if t1 < 0.0 {
            continue;
        }
        let t_enter = t0.max(0.0);
        if t1 > t_enter + 1e-9 {
            intervals.push((t_enter, t1));
        }
    }
    intervals.sort_by(|a, b| a.0.total_cmp(&b.0));
    intervals
        .into_iter()
        .map(|(t_enter, t_exit)| {
            let p_enter = origin + dir * t_enter;
            let p_exit = origin + dir * t_exit;
            StockRaySpan {
                t_enter,
                t_exit,
                length_mm: t_exit - t_enter,
                entry_wcs: [p_enter.x, p_enter.y, p_enter.z],
                exit_wcs: [p_exit.x, p_exit.y, p_exit.z],
            }
        })
        .collect()
}

fn tridexel_point_solid(td: &TriDexelStock, p: DVec3) -> bool {
    let mut votes = 0u8;
    for axis in Axis3::ALL {
        let u_ax = axis.u_axis();
        let v_ax = axis.v_axis();
        let iu = ((u_ax.get(p) - u_ax.get(td.origin_wcs)) / td.pitch(u_ax)).floor() as isize;
        let iv = ((v_ax.get(p) - v_ax.get(td.origin_wcs)) / td.pitch(v_ax)).floor() as isize;
        if iu < 0 || iv < 0 || (iu as usize) >= td.dim(u_ax) || (iv as usize) >= td.dim(v_ax) {
            return false;
        }
        let spans = td.plane(axis).ray_spans(iu as usize, iv as usize);
        if spans_contain_coord(&spans, axis.get(p)) {
            votes += 1;
        }
    }
    votes >= 2
}

fn probe_tridexel_ray(td: &TriDexelStock, origin: DVec3, dir: DVec3) -> Vec<StockRaySpan> {
    let aligned_axis = if dir.y.abs() <= 1e-6 && dir.z.abs() <= 1e-6 {
        Some(Axis3::X)
    } else if dir.x.abs() <= 1e-6 && dir.z.abs() <= 1e-6 {
        Some(Axis3::Y)
    } else if dir.x.abs() <= 1e-6 && dir.y.abs() <= 1e-6 {
        Some(Axis3::Z)
    } else {
        None
    };

    if let Some(axis) = aligned_axis {
        let u_ax = axis.u_axis();
        let v_ax = axis.v_axis();
        let iu = ((u_ax.get(origin) - u_ax.get(td.origin_wcs)) / td.pitch(u_ax)).floor() as isize;
        let iv = ((v_ax.get(origin) - v_ax.get(td.origin_wcs)) / td.pitch(v_ax)).floor() as isize;
        if iu < 0 || iv < 0 || (iu as usize) >= td.dim(u_ax) || (iv as usize) >= td.dim(v_ax) {
            return Vec::new();
        }
        let spans: Vec<(f64, f64)> = td
            .plane(axis)
            .ray_spans(iu as usize, iv as usize)
            .iter()
            .map(|s| (s.min_mm, s.max_mm))
            .collect();
        return spans_from_axis_intervals(origin, dir, axis, &spans);
    }

    let Some((t0, t1)) = ray_aabb_slab(origin, dir, td.aabb_wcs()) else {
        return Vec::new();
    };
    let step = (td.mean_pitch_mm() * 0.25).max(0.02);
    let n_steps = (((t1 - t0) / step).ceil() as usize).clamp(1, 200_000);
    let dt = (t1 - t0) / (n_steps as f64);

    march_ray_spans(origin, dir, t0, dt, n_steps, |p| {
        tridexel_point_solid(td, p)
    })
}

fn probe_heightfield_ray(hf: &HeightfieldStock, origin: DVec3, dir: DVec3) -> Vec<StockRaySpan> {
    if dir.x.abs() <= 1e-6 && dir.y.abs() <= 1e-6 {
        let Some(top_z) = hf.sample_stock_z(origin.x, origin.y) else {
            return Vec::new();
        };
        if top_z <= hf.min_bottom_z_mm + 1e-9 {
            return Vec::new();
        }
        return spans_from_axis_intervals(origin, dir, Axis3::Z, &[(hf.min_bottom_z_mm, top_z)]);
    }
    let aabb = Aabb3::new(
        DVec3::new(hf.origin_wcs.x, hf.origin_wcs.y, hf.min_bottom_z_mm),
        DVec3::new(
            hf.origin_wcs.x + (hf.nx as f64) * hf.dx_mm,
            hf.origin_wcs.y + (hf.ny as f64) * hf.dy_mm,
            hf.max_initial_top_z_mm,
        ),
    );
    let Some((t0, t1)) = ray_aabb_slab(origin, dir, aabb) else {
        return Vec::new();
    };
    let step = (hf.dx_mm.min(hf.dy_mm) * 0.25).max(0.02);
    let n_steps = (((t1 - t0) / step).ceil() as usize).clamp(1, 200_000);
    let dt = (t1 - t0) / (n_steps as f64);
    march_ray_spans(origin, dir, t0, dt, n_steps, |p| {
        p.z >= hf.min_bottom_z_mm
            && hf
                .sample_stock_z(p.x, p.y)
                .is_some_and(|top_z| p.z <= top_z)
    })
}

fn cylindrical_point_solid(cyl: &CylindricalStock, p: DVec3) -> bool {
    if cyl.nu == 0 || cyl.ntheta == 0 {
        return false;
    }
    let (e_u, e_v, e_w) = rotary_basis(&cyl.rotary);
    let rel = p - cyl.rotary.center_wcs;
    let u = rel.dot(e_u);
    let iu = ((u - cyl.u_min) / cyl.du).floor() as isize;
    if iu < 0 || (iu as usize) >= cyl.nu {
        return false;
    }
    let v = rel.dot(e_v);
    let w = rel.dot(e_w);
    let r = v.hypot(w);
    let theta_rad = w.atan2(v).rem_euclid(TAU);
    let it = ((theta_rad / cyl.dtheta).round() as usize) % cyl.ntheta;
    let rs = f64::from(cyl.r_stock[(iu as usize) * cyl.ntheta + it]);
    rs > 1e-6 && r <= rs
}

fn probe_cylindrical_ray(cyl: &CylindricalStock, origin: DVec3, dir: DVec3) -> Vec<StockRaySpan> {
    let (e_u, e_v, e_w) = rotary_basis(&cyl.rotary);
    let r_max = cyl.rotary.stock_outer_radius_mm.max(1.0);
    let c = cyl.rotary.center_wcs;
    let mut aabb = Aabb3::EMPTY;
    for u in [cyl.u_min, cyl.u_max] {
        for sv in [-r_max, r_max] {
            for sw in [-r_max, r_max] {
                aabb.extend_point(c + e_u * u + e_v * sv + e_w * sw);
            }
        }
    }
    let Some((t0, t1)) = ray_aabb_slab(origin, dir, aabb) else {
        return Vec::new();
    };
    let step = (cyl.du.min(r_max * cyl.dtheta) * 0.35).max(0.02);
    let n_steps = (((t1 - t0) / step).ceil() as usize).clamp(1, 200_000);
    let dt = (t1 - t0) / (n_steps as f64);
    march_ray_spans(origin, dir, t0, dt, n_steps, |p| {
        cylindrical_point_solid(cyl, p)
    })
}

fn march_ray_spans<F>(
    origin: DVec3,
    dir: DVec3,
    t0: f64,
    dt: f64,
    n_steps: usize,
    mut is_solid: F,
) -> Vec<StockRaySpan>
where
    F: FnMut(DVec3) -> bool,
{
    let mut out = Vec::new();
    let mut in_solid = false;
    let mut span_start = t0;
    for k in 0..=n_steps {
        let t = t0 + (k as f64) * dt;
        let solid = k < n_steps && is_solid(origin + dir * (t + 0.5 * dt));
        if solid && !in_solid {
            span_start = t;
            in_solid = true;
        } else if !solid && in_solid {
            let p_enter = origin + dir * span_start;
            let p_exit = origin + dir * t;
            if t > span_start + 1e-9 {
                out.push(StockRaySpan {
                    t_enter: span_start,
                    t_exit: t,
                    length_mm: t - span_start,
                    entry_wcs: [p_enter.x, p_enter.y, p_enter.z],
                    exit_wcs: [p_exit.x, p_exit.y, p_exit.z],
                });
            }
            in_solid = false;
        }
    }
    out
}

/// Casts a caliper ray through `stock`, returning all solid entry/exit spans plus intermediate
/// air cavities (e.g., T-slot / dovetail undercut openings between roof and floor spans).
pub fn probe_stock_ray(
    stock: &SimulatedStock,
    origin_wcs: DVec3,
    dir_wcs: DVec3,
) -> Result<StockRayProbeReport, StockCaliperError> {
    if !origin_wcs.is_finite() || !dir_wcs.is_finite() {
        return Err(StockCaliperError::InvalidProbeGeometry {
            reason: "ray origin and direction must be finite".to_string(),
        });
    }
    let len = dir_wcs.length();
    if len <= 1e-12 {
        return Err(StockCaliperError::InvalidProbeGeometry {
            reason: "ray direction vector cannot be zero length".to_string(),
        });
    }
    let dir = dir_wcs / len;
    let spans = match stock {
        SimulatedStock::TriDexel(td) => probe_tridexel_ray(td, origin_wcs, dir),
        SimulatedStock::Heightfield(hf) => probe_heightfield_ray(hf, origin_wcs, dir),
        SimulatedStock::Cylindrical(cyl) => probe_cylindrical_ray(cyl, origin_wcs, dir),
    };
    let mut cavities = Vec::new();
    for pair in spans.windows(2) {
        let t_start = pair[0].t_exit;
        let t_end = pair[1].t_enter;
        let height_mm = t_end - t_start;
        if height_mm > 1e-6 {
            cavities.push(StockAirCavity {
                t_start,
                t_end,
                height_mm,
                start_wcs: pair[0].exit_wcs,
                end_wcs: pair[1].entry_wcs,
            });
        }
    }
    let max_cavity_height_mm = cavities
        .iter()
        .map(|c| c.height_mm)
        .fold(None, |acc: Option<f64>, h| {
            Some(acc.map_or(h, |prev| prev.max(h)))
        });

    Ok(StockRayProbeReport {
        origin_wcs: [origin_wcs.x, origin_wcs.y, origin_wcs.z],
        dir_wcs: [dir.x, dir.y, dir.z],
        hit: !spans.is_empty(),
        span_count: spans.len(),
        spans,
        cavities,
        max_cavity_height_mm,
    })
}

/// Measures cross-section groove top width, bottom width, and depth across a line segment in Setup
/// WCS XY on a 3-axis Heightfield or Tri-Dexel simulated stock.
pub fn probe_stock_groove_section(
    stock: &SimulatedStock,
    start_xy_wcs: [f64; 2],
    end_xy_wcs: [f64; 2],
    z_ref_wcs: f64,
) -> Result<StockGrooveSectionReport, StockCaliperError> {
    if !start_xy_wcs[0].is_finite()
        || !start_xy_wcs[1].is_finite()
        || !end_xy_wcs[0].is_finite()
        || !end_xy_wcs[1].is_finite()
        || !z_ref_wcs.is_finite()
    {
        return Err(StockCaliperError::InvalidProbeGeometry {
            reason: "groove section endpoints and reference Z must be finite".to_string(),
        });
    }
    let dx = end_xy_wcs[0] - start_xy_wcs[0];
    let dy = end_xy_wcs[1] - start_xy_wcs[1];
    let seg_len = dx.hypot(dy);
    if seg_len <= 1e-6 {
        return Err(StockCaliperError::InvalidProbeGeometry {
            reason: "groove section endpoints must be distinct (non-zero length)".to_string(),
        });
    }
    let pitch = match stock {
        SimulatedStock::Heightfield(hf) => hf.dx_mm.min(hf.dy_mm),
        SimulatedStock::TriDexel(td) => td.mean_pitch_mm(),
        SimulatedStock::Cylindrical(_) => {
            return Err(StockCaliperError::UnsupportedStockKind {
                expected: "heightfield or tri_dexel",
                actual: "cylindrical",
            });
        }
    };
    let step = (pitch * 0.25).max(0.02);
    let n_steps = ((seg_len / step).ceil() as usize).clamp(32, 4096);
    let mut samples: Vec<(f64, f64)> = Vec::with_capacity(n_steps + 1);
    let mut min_z = f64::INFINITY;
    let mut max_z = f64::NEG_INFINITY;
    for k in 0..=n_steps {
        let u = (k as f64) / (n_steps as f64);
        let x = start_xy_wcs[0] + dx * u;
        let y = start_xy_wcs[1] + dy * u;
        if let Some(z) = stock.sample_stock_z(x, y) {
            let s = u * seg_len;
            samples.push((s, z));
            min_z = min_z.min(z);
            max_z = max_z.max(z);
        }
    }
    if samples.is_empty() || !min_z.is_finite() || !max_z.is_finite() {
        return Err(StockCaliperError::InvalidProbeGeometry {
            reason: "groove section line did not intersect simulated stock".to_string(),
        });
    }

    let ref_top_z = max_z.max(z_ref_wcs);
    let groove_depth_mm = (ref_top_z - min_z).max(0.0);
    let (top_width_mm, bottom_width_mm) = if groove_depth_mm <= 1e-4 {
        (0.0, 0.0)
    } else {
        let top_thresh = ref_top_z - (0.10 * groove_depth_mm).clamp(0.02, 0.25);
        let bot_thresh = min_z + (0.15 * groove_depth_mm).clamp(0.02, 0.25);
        (
            span_width_below_threshold(&samples, top_thresh),
            span_width_below_threshold(&samples, bot_thresh),
        )
    };

    Ok(StockGrooveSectionReport {
        start_xy_wcs,
        end_xy_wcs,
        z_ref_wcs: ref_top_z,
        sample_count: samples.len(),
        min_z_wcs: min_z,
        max_z_wcs: max_z,
        groove_depth_mm,
        top_width_mm,
        bottom_width_mm,
    })
}

fn span_width_below_threshold(samples: &[(f64, f64)], thresh: f64) -> f64 {
    let mut first_s: Option<f64> = None;
    let mut last_s: Option<f64> = None;

    for i in 0..samples.len() {
        let (s, z) = samples[i];
        if z <= thresh {
            if first_s.is_none() {
                let s_cross = if i > 0 && samples[i - 1].1 > thresh {
                    let (s0, z0) = samples[i - 1];
                    let t = ((thresh - z0) / (z - z0)).clamp(0.0, 1.0);
                    s0 + (s - s0) * t
                } else {
                    s
                };
                first_s = Some(s_cross);
            }
            let s_exit = if i + 1 < samples.len() && samples[i + 1].1 > thresh {
                let (s1, z1) = samples[i + 1];
                let t = ((thresh - z) / (z1 - z)).clamp(0.0, 1.0);
                s + (s1 - s) * t
            } else {
                s
            };
            last_s = Some(s_exit);
        }
    }

    match (first_s, last_s) {
        (Some(a), Some(b)) => (b - a).max(0.0),
        _ => 0.0,
    }
}

/// Evaluates per-zone remaining radius and target-deviation metrics across user-specified
/// `[u_min_mm, u_max_mm]` axial intervals on a 4th-axis [`CylindricalStock`].
pub fn probe_rotary_u_zones(
    stock: &SimulatedStock,
    zones: &[RotaryUZoneSpec],
    tolerance_mm: f64,
) -> Result<RotaryUZonesReport, StockCaliperError> {
    if zones.is_empty() {
        return Err(StockCaliperError::InvalidProbeGeometry {
            reason: "rotary_u_zones must contain at least one [u_min_mm, u_max_mm] zone"
                .to_string(),
        });
    }
    for (idx, z) in zones.iter().enumerate() {
        if !z.u_min_mm.is_finite() || !z.u_max_mm.is_finite() || z.u_min_mm > z.u_max_mm {
            return Err(StockCaliperError::InvalidProbeGeometry {
                reason: format!(
                    "rotary zone #{idx} requires finite u_min_mm <= u_max_mm (got {}, {})",
                    z.u_min_mm, z.u_max_mm
                ),
            });
        }
    }
    let tol = if tolerance_mm.is_finite() && tolerance_mm > 0.0 {
        tolerance_mm
    } else {
        0.05
    };
    let SimulatedStock::Cylindrical(cyl) = stock else {
        return Err(StockCaliperError::UnsupportedStockKind {
            expected: "cylindrical",
            actual: stock_kind_slug(stock.kind()),
        });
    };

    let mut zone_summaries = Vec::with_capacity(zones.len());
    for z in zones {
        let mut min_r = f64::INFINITY;
        let mut max_r = f64::NEG_INFINITY;
        let mut sum_r = 0.0_f64;
        let mut sample_count = 0usize;

        let mut sum_sq = 0.0_f64;
        let mut sum_signed = 0.0_f64;
        let mut max_gouge = 0.0_f64;
        let mut in_tol = 0usize;
        let mut target_count = 0usize;

        for iu in 0..cyl.nu {
            let u = cyl.u_min + (iu as f64 + 0.5) * cyl.du;
            if !(z.u_min_mm..=z.u_max_mm).contains(&u) {
                continue;
            }
            for it in 0..cyl.ntheta {
                let idx = iu * cyl.ntheta + it;
                let rs = f64::from(cyl.r_stock[idx]).max(0.0);
                min_r = min_r.min(rs);
                max_r = max_r.max(rs);
                sum_r += rs;
                sample_count += 1;

                let rt = f64::from(cyl.r_target[idx]);
                if rt >= 0.0 {
                    let dev = rs - rt;
                    sum_sq += dev * dev;
                    sum_signed += dev;
                    if dev < 0.0 {
                        max_gouge = max_gouge.max(-dev);
                    }
                    if dev.abs() <= tol {
                        in_tol += 1;
                    }
                    target_count += 1;
                }
            }
        }
        let t_denom = target_count.max(1) as f64;
        zone_summaries.push(RotaryUZoneSummary {
            u_min_mm: z.u_min_mm,
            u_max_mm: z.u_max_mm,
            sample_count,
            min_radius_mm: if sample_count > 0 { min_r } else { 0.0 },
            max_radius_mm: if sample_count > 0 { max_r } else { 0.0 },
            mean_radius_mm: if sample_count > 0 {
                sum_r / (sample_count as f64)
            } else {
                0.0
            },
            target_sample_count: target_count,
            rms_mm: if target_count > 0 {
                (sum_sq / t_denom).sqrt()
            } else {
                0.0
            },
            signed_bias_mm: if target_count > 0 {
                sum_signed / t_denom
            } else {
                0.0
            },
            max_gouge_mm: max_gouge,
            in_tol_pct: if target_count > 0 {
                100.0 * (in_tol as f64) / t_denom
            } else {
                100.0
            },
        });
    }

    // Aggregate union across all zones (deduplicating overlapping intervals per cell, matching
    // legacy CLI & MCP `evaluate_rotary_u_zones` semantics identically).
    let mut agg_sum_sq = 0.0_f64;
    let mut agg_sum_signed = 0.0_f64;
    let mut agg_max_gouge = 0.0_f64;
    let mut agg_in_tol = 0usize;
    let mut agg_total = 0usize;
    for iu in 0..cyl.nu {
        let u = cyl.u_min + (iu as f64 + 0.5) * cyl.du;
        if !zones.iter().any(|z| (z.u_min_mm..=z.u_max_mm).contains(&u)) {
            continue;
        }
        for it in 0..cyl.ntheta {
            let idx = iu * cyl.ntheta + it;
            let rt = f64::from(cyl.r_target[idx]);
            if rt < 0.0 {
                continue;
            }
            let dev = f64::from(cyl.r_stock[idx]) - rt;
            agg_sum_sq += dev * dev;
            agg_sum_signed += dev;
            if dev < 0.0 {
                agg_max_gouge = agg_max_gouge.max(-dev);
            }
            if dev.abs() <= tol {
                agg_in_tol += 1;
            }
            agg_total += 1;
        }
    }
    let denom = agg_total.max(1) as f64;
    Ok(RotaryUZonesReport {
        zones: zone_summaries,
        sample_count: agg_total,
        rms_mm: if agg_total > 0 {
            (agg_sum_sq / denom).sqrt()
        } else {
            0.0
        },
        signed_bias_mm: if agg_total > 0 {
            agg_sum_signed / denom
        } else {
            0.0
        },
        max_gouge_mm: agg_max_gouge,
        in_tol_pct: if agg_total > 0 {
            100.0 * (agg_in_tol as f64) / denom
        } else {
            100.0
        },
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use chip_math::{Aabb3, DVec3};

    use super::*;
    use crate::types::{RotaryStockSpec, SimResolution, StockShapeSpec};

    #[test]
    fn tridexel_ray_probe_detects_undercut_cavity_height_and_rejects_zero_dir() {
        let aabb = Aabb3::new(DVec3::new(0.0, 0.0, -20.0), DVec3::new(40.0, 40.0, 0.0));
        let mut td = TriDexelStock::from_stock_spec(
            &StockShapeSpec::Box { aabb_wcs: aabb },
            SimResolution::Standard,
        )
        .unwrap();
        // Carve a 4.0 mm tall undercut slot in Z ∈ [-12.0, -8.0] across the center
        for j in 0..td.ny() {
            let py = td.z_plane().center_v(j);
            if !(10.0..=30.0).contains(&py) {
                continue;
            }
            for i in 0..td.nx() {
                let px = td.z_plane().center_u(i);
                if !(10.0..=30.0).contains(&px) {
                    continue;
                }
                td.plane_mut(Axis3::Z)
                    .subtract_ray_interval(i, j, -12.0, -8.0, 0);
            }
        }
        let stock = SimulatedStock::TriDexel(Box::new(td));

        let rep = probe_stock_ray(&stock, DVec3::new(20.0, 20.0, 10.0), DVec3::NEG_Z).unwrap();
        assert!(rep.hit);
        assert_eq!(rep.span_count, 2);
        assert_eq!(rep.cavities.len(), 1);
        assert!((rep.max_cavity_height_mm.unwrap() - 4.0).abs() < 1e-3);

        let err = probe_stock_ray(&stock, DVec3::ZERO, DVec3::ZERO).unwrap_err();
        assert!(matches!(
            err,
            StockCaliperError::InvalidProbeGeometry { .. }
        ));
    }

    #[test]
    fn heightfield_point_and_v_groove_section_measure_depth_and_taper_widths() {
        let aabb = Aabb3::new(DVec3::new(-20.0, -20.0, -10.0), DVec3::new(20.0, 20.0, 0.0));
        let mut hf = HeightfieldStock::from_stock_spec(
            &StockShapeSpec::Box { aabb_wcs: aabb },
            SimResolution::Fine,
        )
        .unwrap();
        // Carve a 90° V-groove along Y (centered at X = 0), depth = 3.0 mm -> top width = 6.0 mm
        for j in 0..hf.ny {
            for i in 0..hf.nx {
                let x = hf.origin_wcs.x + (i as f64 + 0.5) * hf.dx_mm;
                let depth = (3.0 - x.abs()).max(0.0);
                if depth > 0.0 {
                    let idx = j * hf.nx + i;
                    hf.z_stock[idx] = ((0.0 - depth) - hf.origin_wcs.z) as f32;
                    hf.z_target[idx] = hf.z_stock[idx];
                }
            }
        }
        let stock = SimulatedStock::Heightfield(hf);

        let pt = probe_stock_point(&stock, None, DVec3::new(0.0, 0.0, 0.0)).unwrap();
        assert!(pt.hit);
        assert!((pt.cut_depth_mm.unwrap() - 3.0).abs() < 0.15);
        assert!(pt.target_deviation_mm.unwrap().abs() < 1e-5);

        let sec = probe_stock_groove_section(&stock, [-8.0, 0.0], [8.0, 0.0], 0.0).unwrap();
        assert!((sec.groove_depth_mm - 3.0).abs() < 0.15);
        assert!(
            sec.top_width_mm > sec.bottom_width_mm + 2.0,
            "expected V-groove top width ({:.3}) > bottom width ({:.3})",
            sec.top_width_mm,
            sec.bottom_width_mm
        );
    }

    #[test]
    fn rotary_u_zones_compares_stub_vs_machined_radius_and_rejects_inverted_zone() {
        let rot = RotaryStockSpec {
            axis: Axis3::X,
            axis_letter: 'A',
            center_wcs: DVec3::ZERO,
            direction_sign: 1.0,
            stock_outer_radius_mm: 20.0,
            stock_u_min: 0.0,
            stock_u_max: 100.0,
            chuck_u_min: -30.0,
            chuck_u_max: 0.0,
            chuck_radius_mm: 25.0,
        };
        let aabb = Aabb3::new(DVec3::new(0.0, -20.0, -20.0), DVec3::new(100.0, 20.0, 20.0));
        let mut cyl = CylindricalStock::from_stock_spec(
            &StockShapeSpec::Cylinder {
                axis: Axis3::X,
                center_wcs: DVec3::ZERO,
                radius_mm: 20.0,
                min_axial_mm: 0.0,
                max_axial_mm: 100.0,
                aabb_wcs: aabb,
            },
            rot,
            SimResolution::Standard,
        )
        .unwrap();
        // Machine barrel U in [20, 80] down to R = 14 mm, leaving stubs at R = 20 mm
        for iu in 0..cyl.nu {
            let u = cyl.u_min + (iu as f64 + 0.5) * cyl.du;
            let r = if (20.0..=80.0).contains(&u) {
                14.0_f32
            } else {
                20.0_f32
            };
            for it in 0..cyl.ntheta {
                let idx = iu * cyl.ntheta + it;
                cyl.r_stock[idx] = r;
                cyl.r_target[idx] = r;
            }
        }
        let stock = SimulatedStock::Cylindrical(cyl);
        let rep = probe_rotary_u_zones(
            &stock,
            &[
                RotaryUZoneSpec {
                    u_min_mm: 0.0,
                    u_max_mm: 15.0,
                },
                RotaryUZoneSpec {
                    u_min_mm: 25.0,
                    u_max_mm: 75.0,
                },
            ],
            0.05,
        )
        .unwrap();
        assert_eq!(rep.zones.len(), 2);
        assert!(rep.zones[0].min_radius_mm > rep.zones[1].max_radius_mm);
        assert!((rep.zones[0].min_radius_mm - 20.0).abs() < 1e-3);
        assert!((rep.zones[1].max_radius_mm - 14.0).abs() < 1e-3);
        assert!((rep.in_tol_pct - 100.0).abs() < 1e-6);

        let err = probe_rotary_u_zones(
            &stock,
            &[RotaryUZoneSpec {
                u_min_mm: 50.0,
                u_max_mm: 10.0,
            }],
            0.05,
        )
        .unwrap_err();
        assert!(matches!(
            err,
            StockCaliperError::InvalidProbeGeometry { .. }
        ));
    }
}
