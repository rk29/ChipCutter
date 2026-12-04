use chip_math::DVec3;
use serde::{Deserialize, Serialize};

use crate::{
    cylindrical::CylindricalStock,
    heightfield::HeightfieldStock,
    tridexel::{DexelSpan, TriDexelStock, spans_difference_length},
    types::Axis3,
};

/// Per-operation snapshot of remaining stock error volume and RMS deviation after completing one
/// operation—enabling apples-to-apples benchmarking of roughing, rest, and finishing strategies.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OperationErrorSnapshot {
    pub op_idx: usize,
    pub op_id: String,
    pub op_name: String,
    pub removed_volume_mm3: f64,
    pub excess_volume_mm3: f64,
    pub gouge_volume_mm3: f64,
    pub total_error_volume_mm3: f64,
    pub rms_error_mm: f64,
}

/// Minimum unmachined axial stub volume (`mm³`) outside a rotary target part's axial bounds
/// `[part_u_min, part_u_max]` required to report a distinct chuck/tailstock holding stub.
pub(crate) const HOLDING_STUB_MIN_VOL_MM3: f64 = 1.0;

/// Quantitative stock-vs-target metrology report computed from simulated machined stock
/// (`TriDexelStock`, `HeightfieldStock`, or 4th-axis `CylindricalStock`) compared against the target 3D solid.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StockErrorReport {
    pub tolerance_mm: f64,
    pub target_volume_mm3: f64,
    pub excess_volume_mm3: f64,
    pub gouge_volume_mm3: f64,
    pub total_error_volume_mm3: f64,
    pub error_volume_pct_of_target: f64,
    pub material_removal_efficiency_pct: f64,
    pub sample_count: usize,
    pub rms_error_mm: f64,
    pub excess_rms_mm: f64,
    pub gouge_rms_mm: f64,
    pub mean_abs_error_mm: f64,
    pub mean_signed_error_mm: f64,
    pub p95_abs_error_mm: f64,
    pub p99_abs_error_mm: f64,
    pub max_excess_mm: f64,
    pub max_excess_location_wcs: Option<DVec3>,
    pub max_gouge_mm: f64,
    pub max_gouge_location_wcs: Option<DVec3>,
    pub in_tolerance_surface_pct: f64,
    pub per_operation: Vec<OperationErrorSnapshot>,
    /// Unmachined chuck/tailstock holding-stub volume (`mm³`) lying outside the target part's
    /// axial bounds `[part_u_min, part_u_max]` on a rotary setup (`Some` only when `> 1.0 mm³`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holding_stub_volume_mm3: Option<f64>,
    /// Excess uncut stock volume (`mm³`) strictly inside the target part's axial bounds
    /// `[part_u_min, part_u_max]`, excluding the unmachined holding stub (`Some` when
    /// `holding_stub_volume_mm3` is `Some`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part_excess_volume_mm3: Option<f64>,
}

struct DeviationStatsAcc {
    abs_samples: Vec<f64>,
    sum_sq: f64,
    sum_abs: f64,
    sum_signed: f64,
    excess_sum_sq: f64,
    excess_count: usize,
    gouge_sum_sq: f64,
    gouge_count: usize,
    in_tol_count: usize,
    max_excess: f64,
    max_excess_loc: Option<DVec3>,
    max_gouge: f64,
    max_gouge_loc: Option<DVec3>,
    tolerance_mm: f64,
}

impl DeviationStatsAcc {
    fn new(tolerance_mm: f64, cap: usize) -> Self {
        Self {
            abs_samples: Vec::with_capacity(cap),
            sum_sq: 0.0,
            sum_abs: 0.0,
            sum_signed: 0.0,
            excess_sum_sq: 0.0,
            excess_count: 0,
            gouge_sum_sq: 0.0,
            gouge_count: 0,
            in_tol_count: 0,
            max_excess: 0.0,
            max_excess_loc: None,
            max_gouge: 0.0,
            max_gouge_loc: None,
            tolerance_mm: tolerance_mm.max(1e-6),
        }
    }

    #[inline]
    fn push(&mut self, signed_dev: f64, loc: DVec3) {
        if !signed_dev.is_finite() {
            return;
        }
        let abs_d = signed_dev.abs();
        self.abs_samples.push(abs_d);
        self.sum_sq += signed_dev * signed_dev;
        self.sum_abs += abs_d;
        self.sum_signed += signed_dev;
        if abs_d <= self.tolerance_mm {
            self.in_tol_count += 1;
        }
        if signed_dev > 1e-9 {
            self.excess_sum_sq += signed_dev * signed_dev;
            self.excess_count += 1;
            if signed_dev > self.max_excess {
                self.max_excess = signed_dev;
                self.max_excess_loc = Some(loc);
            }
        } else if signed_dev < -1e-9 {
            let g = -signed_dev;
            self.gouge_sum_sq += g * g;
            self.gouge_count += 1;
            if g > self.max_gouge {
                self.max_gouge = g;
                self.max_gouge_loc = Some(loc);
            }
        }
    }

    fn finish(
        mut self,
        initial_stock_vol_mm3: f64,
        target_vol_mm3: f64,
        excess_vol_mm3: f64,
        gouge_vol_mm3: f64,
        holding_stub_vol_mm3: f64,
        per_operation: Vec<OperationErrorSnapshot>,
    ) -> StockErrorReport {
        let n = self.abs_samples.len();
        let (rms, mae, mean_signed, p95, p99, in_tol_pct) = if n > 0 {
            self.abs_samples.sort_by(f64::total_cmp);
            let pct_at = |q: f64| -> f64 {
                let idx = ((n as f64 - 1.0) * q).round() as usize;
                self.abs_samples[idx.min(n - 1)]
            };
            (
                (self.sum_sq / n as f64).sqrt(),
                self.sum_abs / n as f64,
                self.sum_signed / n as f64,
                pct_at(0.95),
                pct_at(0.99),
                100.0 * (self.in_tol_count as f64) / (n as f64),
            )
        } else {
            (0.0, 0.0, 0.0, 0.0, 0.0, 100.0)
        };

        let excess_rms = if self.excess_count > 0 {
            (self.excess_sum_sq / self.excess_count as f64).sqrt()
        } else {
            0.0
        };
        let gouge_rms = if self.gouge_count > 0 {
            (self.gouge_sum_sq / self.gouge_count as f64).sqrt()
        } else {
            0.0
        };

        let total_err_vol = excess_vol_mm3 + gouge_vol_mm3;
        let err_pct = if target_vol_mm3 > 1e-6 {
            100.0 * total_err_vol / target_vol_mm3
        } else {
            0.0
        };
        let intended_removable = (initial_stock_vol_mm3 - target_vol_mm3).max(0.0);
        let efficiency = if intended_removable > 1e-6 {
            (100.0 * (1.0 - (excess_vol_mm3 / intended_removable))).clamp(0.0, 100.0)
        } else {
            100.0
        };
        let clamped_stub = holding_stub_vol_mm3.min(excess_vol_mm3).max(0.0);
        let (holding_stub_volume_mm3, part_excess_volume_mm3) =
            if clamped_stub > HOLDING_STUB_MIN_VOL_MM3 {
                (
                    Some(clamped_stub),
                    Some((excess_vol_mm3 - clamped_stub).max(0.0)),
                )
            } else {
                (None, None)
            };

        StockErrorReport {
            tolerance_mm: self.tolerance_mm,
            target_volume_mm3: target_vol_mm3,
            excess_volume_mm3: excess_vol_mm3,
            gouge_volume_mm3: gouge_vol_mm3,
            total_error_volume_mm3: total_err_vol,
            error_volume_pct_of_target: err_pct,
            material_removal_efficiency_pct: efficiency,
            sample_count: n,
            rms_error_mm: rms,
            excess_rms_mm: excess_rms,
            gouge_rms_mm: gouge_rms,
            mean_abs_error_mm: mae,
            mean_signed_error_mm: mean_signed,
            p95_abs_error_mm: p95,
            p99_abs_error_mm: p99,
            max_excess_mm: self.max_excess,
            max_excess_location_wcs: self.max_excess_loc,
            max_gouge_mm: self.max_gouge,
            max_gouge_location_wcs: self.max_gouge_loc,
            in_tolerance_surface_pct: in_tol_pct,
            per_operation,
            holding_stub_volume_mm3,
            part_excess_volume_mm3,
        }
    }
}

#[inline]
pub(crate) fn signed_deviation_at_target_endpoint_clipped(
    machined_spans: &[DexelSpan],
    target_span: DexelSpan,
    upper_face: bool,
    clip_min_mm: f64,
    clip_max_mm: f64,
) -> f64 {
    if upper_face {
        let t_hi = target_span.max_mm;
        for ms in machined_spans {
            if t_hi >= ms.min_mm - 1e-9 && t_hi <= ms.max_mm + 1e-9 {
                return (ms.max_mm.min(clip_max_mm) - t_hi).max(0.0);
            }
        }
        let nearest_below = machined_spans
            .iter()
            .filter(|ms| ms.max_mm < t_hi)
            .map(|ms| ms.max_mm)
            .fold(target_span.min_mm, f64::max);
        -(t_hi - nearest_below).max(0.0)
    } else {
        let t_lo = target_span.min_mm;
        for ms in machined_spans {
            if t_lo >= ms.min_mm - 1e-9 && t_lo <= ms.max_mm + 1e-9 {
                return (t_lo - ms.min_mm.max(clip_min_mm)).max(0.0);
            }
        }
        let nearest_above = machined_spans
            .iter()
            .filter(|ms| ms.min_mm > t_lo)
            .map(|ms| ms.min_mm)
            .fold(target_span.max_mm, f64::min);
        -(nearest_above - t_lo).max(0.0)
    }
}

/// Returns the inclusive axial slice range `(part_iu_min, part_iu_max)` of a [`CylindricalStock`]
/// containing target solid (`r_target >= 0`), ONLY when raw stock extends axially beyond the
/// target part (`part_iu_min > 0 || part_iu_max + 1 < nu`). Returns `None` when stock matches the
/// part's full axial span or when no target is rasterized.
pub(crate) fn cylindrical_part_window_iu(
    nu: usize,
    ntheta: usize,
    r_target: &[f32],
) -> Option<(usize, usize)> {
    if nu == 0 || ntheta == 0 || r_target.len() < nu * ntheta {
        return None;
    }
    let mut iu_min = usize::MAX;
    let mut iu_max = 0usize;
    for iu in 0..nu {
        let row = &r_target[iu * ntheta..(iu + 1) * ntheta];
        if row.iter().any(|&rt| rt >= 0.0 && rt.is_finite()) {
            if iu < iu_min {
                iu_min = iu;
            }
            iu_max = iu;
        }
    }
    if iu_min <= iu_max && (iu_min > 0 || iu_max + 1 < nu) {
        Some((iu_min, iu_max))
    } else {
        None
    }
}

/// Returns `(rot_axis, part_u_min_wcs, part_u_max_wcs)` for a rotary [`TriDexelStock`] when raw
/// stock extends axially beyond the target solid along `rotary.axis` by more than half a dexel
/// pitch (e.g., an unmachined chuck/tailstock holding stub). Returns `None` for non-rotary setups
/// or rotary setups whose raw stock matches the target part's axial bounds.
pub(crate) fn tridexel_part_window(
    machined: &TriDexelStock,
    target: &TriDexelStock,
) -> Option<(Axis3, f64, f64)> {
    let rotary = machined.rotary?;
    let rot_axis = rotary.axis;
    let plane = target.plane(rot_axis);
    let mut u_min = f64::INFINITY;
    let mut u_max = f64::NEG_INFINITY;
    for r in 0..plane.ray_count() {
        let spans = plane.ray_spans_by_index(r);
        if let (Some(first), Some(last)) = (spans.first(), spans.last()) {
            u_min = u_min.min(first.min_mm);
            u_max = u_max.max(last.max_mm);
        }
    }
    if !u_min.is_finite() || !u_max.is_finite() || u_max <= u_min + 1e-6 {
        return None;
    }
    let half_pitch = 0.5 * machined.pitch(rot_axis);
    let has_stub_margin =
        (u_min - rotary.stock_u_min) > half_pitch || (rotary.stock_u_max - u_max) > half_pitch;
    if has_stub_margin {
        Some((rot_axis, u_min, u_max))
    } else {
        None
    }
}

/// Evaluates the signed deviation (`+` = excess outside target, `-` = gouge inside target) of a
/// machined surface point `(coord, is_min_face)` on a single ray against `target_spans`.
#[inline]
pub(crate) fn signed_deviation_at_machined_endpoint(
    target_spans: &[DexelSpan],
    machined_coord: f64,
    is_min_face: bool,
) -> f64 {
    if target_spans.is_empty() {
        return 10.0;
    }
    for ts in target_spans {
        if machined_coord > ts.min_mm && machined_coord < ts.max_mm {
            let depth = if is_min_face {
                machined_coord - ts.min_mm
            } else {
                ts.max_mm - machined_coord
            };
            return -depth
                .min(machined_coord - ts.min_mm)
                .min(ts.max_mm - machined_coord);
        }
    }
    let mut min_dist = f64::INFINITY;
    for ts in target_spans {
        let d = if machined_coord <= ts.min_mm {
            ts.min_mm - machined_coord
        } else {
            machined_coord - ts.max_mm
        };
        if d < min_dist {
            min_dist = d;
        }
    }
    if min_dist.is_finite() { min_dist } else { 0.0 }
}

#[inline]
fn dist_to_air_1d(spans: &[DexelSpan], coord: f64) -> f64 {
    for s in spans {
        if coord < s.min_mm {
            return 0.0;
        }
        if coord <= s.max_mm {
            return (coord - s.min_mm).min(s.max_mm - coord);
        }
    }
    0.0
}

#[inline]
fn dist_to_solid_1d(spans: &[DexelSpan], coord: f64) -> f64 {
    if spans.is_empty() {
        return f64::INFINITY;
    }
    let mut best = f64::INFINITY;
    for s in spans {
        if coord >= s.min_mm && coord <= s.max_mm {
            return 0.0;
        }
        let d = if coord < s.min_mm {
            s.min_mm - coord
        } else {
            coord - s.max_mm
        };
        if d < best {
            best = d;
        }
    }
    best
}

#[inline]
fn clamp_grid_idx(coord: f64, origin: f64, step: f64, len: usize) -> usize {
    if len == 0 {
        return 0;
    }
    (((coord - origin) / step).floor() as isize).clamp(0, (len - 1) as isize) as usize
}

/// Axis-generic refinement of a 1D ray deviation `d_primary` at target boundary point `p` using
/// the two orthogonal machined dexel planes so rays grazing parallel to a vertical wall or flat
/// floor measure true 3D surface distance instead of wall height / span length.
#[inline]
fn refine_tridexel_signed_deviation(
    machined: &TriDexelStock,
    p: DVec3,
    axis: Axis3,
    upper_face: bool,
    ts: DexelSpan,
    d_primary: f64,
) -> f64 {
    let pitch = machined.mean_pitch_mm();
    if d_primary.abs() <= 0.5 * pitch {
        return d_primary;
    }

    let dir = if upper_face { 1.0 } else { -1.0 };
    let is_excess = d_primary > 0.0;
    let shift = if is_excess {
        0.25 * pitch
    } else {
        -(0.25 * pitch).min(0.45 * ts.len_mm())
    };
    let probe = axis.add_scaled(p, dir * shift);
    let idx_3d = [
        clamp_grid_idx(
            probe.x,
            machined.origin_wcs.x,
            machined.dx_mm(),
            machined.nx(),
        ),
        clamp_grid_idx(
            probe.y,
            machined.origin_wcs.y,
            machined.dy_mm(),
            machined.ny(),
        ),
        clamp_grid_idx(
            probe.z,
            machined.origin_wcs.z,
            machined.dz_mm(),
            machined.nz(),
        ),
    ];

    let [o_ax1, o_ax2] = axis.ortho_axes();
    let eval_ortho = |o_ax: Axis3| -> f64 {
        let iu = o_ax.u_axis().get_usize(idx_3d);
        let iv = o_ax.v_axis().get_usize(idx_3d);
        let spans = machined.plane(o_ax).ray_spans(iu, iv);
        let coord = o_ax.get(probe);
        if is_excess {
            dist_to_air_1d(&spans, coord)
        } else {
            dist_to_solid_1d(&spans, coord)
        }
    };

    let o1 = eval_ortho(o_ax1);
    let o2 = eval_ortho(o_ax2);
    if is_excess {
        d_primary.min(o1).min(o2)
    } else {
        -((-d_primary).min(o1).min(o2))
    }
}

/// Computes exact 3D volumetric & surface-deviation [`StockErrorReport`] comparing a machined
/// [`TriDexelStock`] against its aligned target [`TriDexelStock`].
pub fn compute_tridexel_error_report(
    machined: &TriDexelStock,
    target: &TriDexelStock,
    initial_stock_vol_mm3: f64,
    tolerance_mm: f64,
    per_operation: Vec<OperationErrorSnapshot>,
) -> StockErrorReport {
    let target_vol = target.compute_volume_mm3();
    let part_window = tridexel_part_window(machined, target);
    let (excess_vol, gouge_vol, holding_stub_vol) =
        compute_tridexel_error_volumes(machined, target, part_window);

    let [nx, ny, nz] = target.dims;
    let est_samples = (nx * ny + ny * nz + nx * nz) / 2;
    let mut acc = DeviationStatsAcc::new(tolerance_mm, est_samples);

    // Axis-generic sampling across all 3 orthogonal target dexel planes!
    for axis in [Axis3::Z, Axis3::X, Axis3::Y] {
        let (clip_lo, clip_hi) = match part_window {
            Some((rot_axis, u_lo, u_hi)) if axis == rot_axis => (u_lo, u_hi),
            _ => (f64::NEG_INFINITY, f64::INFINITY),
        };
        let t_plane = target.plane(axis);
        let m_plane = machined.plane(axis);
        for iv in 0..t_plane.nv {
            let pv = t_plane.center_v(iv);
            for iu in 0..t_plane.nu {
                let t_spans = t_plane.ray_spans(iu, iv);
                if t_spans.is_empty() {
                    continue;
                }
                let pu = t_plane.center_u(iu);
                let m_spans = m_plane.ray_spans(iu, iv);
                for &ts in t_spans.iter() {
                    let p_hi = axis.from_uvw(pu, pv, ts.max_mm);
                    let d_hi = refine_tridexel_signed_deviation(
                        machined,
                        p_hi,
                        axis,
                        true,
                        ts,
                        signed_deviation_at_target_endpoint_clipped(
                            &m_spans, ts, true, clip_lo, clip_hi,
                        ),
                    );
                    acc.push(d_hi, p_hi);

                    let p_lo = axis.from_uvw(pu, pv, ts.min_mm);
                    let d_lo = refine_tridexel_signed_deviation(
                        machined,
                        p_lo,
                        axis,
                        false,
                        ts,
                        signed_deviation_at_target_endpoint_clipped(
                            &m_spans, ts, false, clip_lo, clip_hi,
                        ),
                    );
                    acc.push(d_lo, p_lo);
                }
            }
        }
    }

    acc.finish(
        initial_stock_vol_mm3,
        target_vol,
        excess_vol,
        gouge_vol,
        holding_stub_vol,
        per_operation,
    )
}

/// Fast per-operation snapshot helper returning `(excess_vol, gouge_vol, rms_mm)` for Tri-Dexel.
pub fn compute_tridexel_quick_error_summary(
    machined: &TriDexelStock,
    target: &TriDexelStock,
) -> (f64, f64, f64) {
    let report = compute_tridexel_error_report(machined, target, 0.0, 0.05, Vec::new());
    (
        report.excess_volume_mm3,
        report.gouge_volume_mm3,
        report.rms_error_mm,
    )
}

fn compute_tridexel_error_volumes(
    machined: &TriDexelStock,
    target: &TriDexelStock,
    part_window: Option<(Axis3, f64, f64)>,
) -> (f64, f64, f64) {
    let mut ex_sum = 0.0;
    let mut g_sum = 0.0;
    let mut stub_sum = 0.0;
    for axis in Axis3::ALL {
        let m = machined.plane(axis);
        let t = target.plane(axis);
        let area = m.du_mm * m.dv_mm;
        let ray_count = m.ray_count().min(t.ray_count());
        let mut ex_len = 0.0;
        let mut g_len = 0.0;
        let mut stub_len = 0.0;
        for r in 0..ray_count {
            let mr = m.ray_spans_by_index(r);
            let tr = t.ray_spans_by_index(r);
            ex_len += spans_difference_length(&mr, &tr);
            g_len += spans_difference_length(&tr, &mr);

            if let Some((rot_axis, u_lo, u_hi)) = part_window
                && !mr.is_empty()
            {
                if axis == rot_axis {
                    for s in mr.iter() {
                        stub_len += (s.max_mm.min(u_lo) - s.min_mm).max(0.0);
                        stub_len += (s.max_mm - s.min_mm.max(u_hi)).max(0.0);
                    }
                } else {
                    let iu = r % m.nu;
                    let iv = r / m.nu;
                    let u_coord = if rot_axis == axis.u_axis() {
                        m.center_u(iu)
                    } else {
                        m.center_v(iv)
                    };
                    if u_coord < u_lo || u_coord > u_hi {
                        for s in mr.iter() {
                            stub_len += (s.max_mm - s.min_mm).max(0.0);
                        }
                    }
                }
            }
        }
        ex_sum += ex_len * area;
        g_sum += g_len * area;
        stub_sum += stub_len * area;
    }
    (ex_sum / 3.0, g_sum / 3.0, stub_sum / 3.0)
}

/// Computes top-projected 2.5D [`StockErrorReport`] from a [`HeightfieldStock`] whose `z_target`
/// has been rasterized against the target B-Rep/mesh solid.
pub fn compute_heightmap_error_report(
    stock: &HeightfieldStock,
    initial_stock_vol_mm3: f64,
    tolerance_mm: f64,
    per_operation: Vec<OperationErrorSnapshot>,
) -> Option<StockErrorReport> {
    let cell_area = stock.dx_mm * stock.dy_mm;
    let mut target_vol = 0.0;
    let mut excess_vol = 0.0;
    let mut gouge_vol = 0.0;
    let mut acc = DeviationStatsAcc::new(tolerance_mm, stock.nx * stock.ny / 2);

    for j in 0..stock.ny {
        let py = stock.origin_wcs.y + (j as f64 + 0.5) * stock.dy_mm;
        let row = j * stock.nx;
        for i in 0..stock.nx {
            let idx = row + i;
            let zb_f = stock.z_bottom[idx];
            if !zb_f.is_finite() {
                continue;
            }
            let zb = f64::from(zb_f);
            let zm = if stock.z_stock[idx] > zb_f {
                f64::from(stock.z_stock[idx])
            } else {
                zb
            };
            let zt_f = stock.z_target[idx];
            if zt_f.is_finite() && f64::from(zt_f) > zb + 1e-6 {
                let zt = f64::from(zt_f);
                let px = stock.origin_wcs.x + (i as f64 + 0.5) * stock.dx_mm;
                target_vol += (zt - zb) * cell_area;
                let dev = zm - zt;
                if dev > 0.0 {
                    excess_vol += dev * cell_area;
                } else {
                    gouge_vol += (-dev) * cell_area;
                }
                acc.push(dev, DVec3::new(px, py, stock.origin_wcs.z + zt));
            } else if zm > zb + 1e-6 {
                excess_vol += (zm - zb) * cell_area;
            }
        }
    }

    if acc.abs_samples.is_empty() {
        return None;
    }

    Some(acc.finish(
        initial_stock_vol_mm3,
        target_vol,
        excess_vol,
        gouge_vol,
        0.0,
        per_operation,
    ))
}

/// Fast per-operation heightmap summary `(excess_vol, gouge_vol, rms_mm)` for `per_operation` table.
pub fn compute_heightmap_quick_error_summary(stock: &HeightfieldStock) -> Option<(f64, f64, f64)> {
    let cell_area = stock.dx_mm * stock.dy_mm;
    let mut excess_vol = 0.0;
    let mut gouge_vol = 0.0;
    let mut sum_sq = 0.0;
    let mut cnt = 0usize;

    for idx in 0..stock.z_bottom.len() {
        let zb_f = stock.z_bottom[idx];
        if !zb_f.is_finite() {
            continue;
        }
        let zb = f64::from(zb_f);
        let zm = if stock.z_stock[idx] > zb_f {
            f64::from(stock.z_stock[idx])
        } else {
            zb
        };
        let zt_f = stock.z_target[idx];
        if zt_f.is_finite() && f64::from(zt_f) > zb + 1e-6 {
            let dev = zm - f64::from(zt_f);
            if dev > 0.0 {
                excess_vol += dev * cell_area;
            } else {
                gouge_vol += (-dev) * cell_area;
            }
            sum_sq += dev * dev;
            cnt += 1;
        } else if zm > zb + 1e-6 {
            excess_vol += (zm - zb) * cell_area;
        }
    }
    if cnt == 0 {
        None
    } else {
        Some((excess_vol, gouge_vol, (sum_sq / cnt as f64).sqrt()))
    }
}

/// Computes polar/cylindrical 4th-axis [`StockErrorReport`] from a [`CylindricalStock`] whose
/// `r_target` has been rasterized against the target B-Rep/mesh solid.
pub fn compute_cylindrical_error_report(
    stock: &CylindricalStock,
    initial_stock_vol_mm3: f64,
    tolerance_mm: f64,
    per_operation: Vec<OperationErrorSnapshot>,
) -> Option<StockErrorReport> {
    let factor = 0.5 * stock.du * stock.dtheta;
    let part_window = cylindrical_part_window_iu(stock.nu, stock.ntheta, &stock.r_target);
    let mut has_target = false;
    let mut target_vol = 0.0;
    let mut excess_vol = 0.0;
    let mut gouge_vol = 0.0;
    let mut holding_stub_vol = 0.0;
    let mut acc = DeviationStatsAcc::new(tolerance_mm, stock.nu * stock.ntheta);

    for iu in 0..stock.nu {
        let u = stock.u_min + (iu as f64 + 0.5) * stock.du;
        let in_part_window = part_window.is_none_or(|(lo, hi)| iu >= lo && iu <= hi);
        let row = iu * stock.ntheta;
        for it in 0..stock.ntheta {
            let idx = row + it;
            let rm = f64::from(stock.r_stock[idx]).max(0.0);
            if !in_part_window {
                if rm > 1e-6 {
                    let v = factor * rm * rm;
                    excess_vol += v;
                    holding_stub_vol += v;
                }
                continue;
            }
            let rt_f = stock.r_target[idx];
            if rt_f >= 0.0 && rt_f.is_finite() {
                has_target = true;
                let rt = f64::from(rt_f);
                target_vol += factor * rt * rt;
                let dev = rm - rt;
                if dev > 0.0 {
                    excess_vol += factor * (rm * rm - rt * rt);
                } else {
                    gouge_vol += factor * (rt * rt - rm * rm);
                }
                let theta = it as f64 * stock.dtheta;
                let loc = stock.rotary.cylindrical_to_wcs(u, theta, rt);
                acc.push(dev, loc);
            } else if rm > 1e-6 {
                excess_vol += factor * rm * rm;
                let theta = it as f64 * stock.dtheta;
                let loc = stock.rotary.cylindrical_to_wcs(u, theta, rm);
                acc.push(rm, loc);
            }
        }
    }

    if !has_target || acc.abs_samples.is_empty() {
        return None;
    }

    Some(acc.finish(
        initial_stock_vol_mm3,
        target_vol,
        excess_vol,
        gouge_vol,
        holding_stub_vol,
        per_operation,
    ))
}

/// Fast per-operation polar/cylindrical summary `(excess_vol, gouge_vol, rms_mm)` for `per_operation` table.
pub fn compute_cylindrical_quick_error_summary(
    stock: &CylindricalStock,
) -> Option<(f64, f64, f64)> {
    let factor = 0.5 * stock.du * stock.dtheta;
    let part_window = cylindrical_part_window_iu(stock.nu, stock.ntheta, &stock.r_target);
    let mut has_target = false;
    let mut excess_vol = 0.0;
    let mut gouge_vol = 0.0;
    let mut sum_sq = 0.0;
    let mut cnt = 0usize;

    for iu in 0..stock.nu {
        let in_part_window = part_window.is_none_or(|(lo, hi)| iu >= lo && iu <= hi);
        let row = iu * stock.ntheta;
        for it in 0..stock.ntheta {
            let idx = row + it;
            let rm = f64::from(stock.r_stock[idx]).max(0.0);
            if !in_part_window {
                if rm > 1e-6 {
                    excess_vol += factor * rm * rm;
                }
                continue;
            }
            let rt_f = stock.r_target[idx];
            if rt_f >= 0.0 && rt_f.is_finite() {
                has_target = true;
                let rt = f64::from(rt_f);
                let dev = rm - rt;
                if dev > 0.0 {
                    excess_vol += factor * (rm * rm - rt * rt);
                } else {
                    gouge_vol += factor * (rt * rt - rm * rm);
                }
                sum_sq += dev * dev;
                cnt += 1;
            } else if rm > 1e-6 {
                excess_vol += factor * rm * rm;
                sum_sq += rm * rm;
                cnt += 1;
            }
        }
    }
    if !has_target || cnt == 0 {
        None
    } else {
        Some((excess_vol, gouge_vol, (sum_sq / cnt as f64).sqrt()))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::f64::consts::PI;

    use chip_math::Aabb3;

    use crate::types::{RotaryStockSpec, SimResolution, StockShapeSpec, UNCUT_OP_IDX};

    use super::*;

    #[test]
    fn analytical_uniform_offset_and_deliberate_gouge_error_metrics_are_exact() {
        let stock_aabb = Aabb3::new(DVec3::ZERO, DVec3::new(42.0, 32.0, 12.0));
        let target_aabb = Aabb3::new(DVec3::splat(1.0), DVec3::new(41.0, 31.0, 11.0));
        let stock_geom = StockShapeSpec::Box {
            aabb_wcs: stock_aabb,
        };
        let machined =
            TriDexelStock::from_stock_spec(&stock_geom, SimResolution::Standard).unwrap();

        let mut target = TriDexelStock::empty_like(&machined);
        for axis in Axis3::ALL {
            let u_ax = axis.u_axis();
            let v_ax = axis.v_axis();
            let plane = target.plane_mut(axis);
            let nu = plane.nu;
            let nv = plane.nv;
            let span = DexelSpan::new(
                axis.get(target_aabb.min),
                axis.get(target_aabb.max),
                UNCUT_OP_IDX,
                UNCUT_OP_IDX,
            );
            for iv in 0..nv {
                let pv = plane.center_v(iv);
                if pv < v_ax.get(target_aabb.min) || pv > v_ax.get(target_aabb.max) {
                    continue;
                }
                for iu in 0..nu {
                    let pu = plane.center_u(iu);
                    if pu >= u_ax.get(target_aabb.min) && pu <= u_ax.get(target_aabb.max) {
                        plane.set_ray_spans(iu, iv, &[span]);
                    }
                }
            }
        }

        let initial_vol = machined.compute_volume_mm3();
        let rep = compute_tridexel_error_report(&machined, &target, initial_vol, 0.05, Vec::new());

        assert!(
            (rep.rms_error_mm - 1.0).abs() < 1e-4,
            "rms={}",
            rep.rms_error_mm
        );
        assert!((rep.mean_abs_error_mm - 1.0).abs() < 1e-4);
        assert!((rep.mean_signed_error_mm - 1.0).abs() < 1e-4);
        assert!((rep.p95_abs_error_mm - 1.0).abs() < 1e-4);
        assert!((rep.max_excess_mm - 1.0).abs() < 1e-4);
        assert!(rep.gouge_volume_mm3 < 1e-6);
        assert!(rep.max_gouge_mm < 1e-6);
        assert!(rep.in_tolerance_surface_pct < 1e-6);
        assert!(
            (rep.excess_volume_mm3 - (42.0 * 32.0 * 12.0 - 40.0 * 30.0 * 10.0)).abs() < 150.0,
            "excess_vol={}",
            rep.excess_volume_mm3
        );

        // Inject a deliberate 0.5 mm overcut across the top face (`z ∈ [10.5, 12.0]`) of `target`
        let mut gouged = target.clone();
        let (nx, ny, nz) = (gouged.nx(), gouged.ny(), gouged.nz());
        for j in 0..ny {
            for i in 0..nx {
                gouged
                    .plane_mut(Axis3::Z)
                    .subtract_ray_interval(i, j, 10.5, 12.0, 0);
            }
        }
        for k in 0..nz {
            if gouged.x_plane().center_v(k) > 10.5 {
                for j in 0..ny {
                    gouged.plane_mut(Axis3::X).clear_ray(j, k);
                }
                for i in 0..nx {
                    gouged.plane_mut(Axis3::Y).clear_ray(i, k);
                }
            }
        }
        let rep_g = compute_tridexel_error_report(&gouged, &target, initial_vol, 0.05, Vec::new());
        assert!(
            rep_g.gouge_volume_mm3 > 100.0,
            "gouge_vol={}",
            rep_g.gouge_volume_mm3
        );
        assert!(
            (rep_g.max_gouge_mm - 0.5).abs() < 1e-4,
            "max_gouge={}",
            rep_g.max_gouge_mm
        );
        assert!(rep_g.mean_signed_error_mm < 0.0);
        assert!(rep_g.max_gouge_location_wcs.is_some());
    }

    #[test]
    fn cylindrical_error_report_matches_analytical_excess_and_gouge_shells() {
        let rotary = RotaryStockSpec {
            axis: Axis3::X,
            direction_sign: 1.0,
            axis_letter: 'A',
            center_wcs: DVec3::ZERO,
            stock_u_min: -40.0,
            stock_u_max: 40.0,
            stock_outer_radius_mm: 21.0,
            chuck_u_min: 0.0,
            chuck_u_max: 0.0,
            chuck_radius_mm: 0.0,
        };
        let stock_spec = StockShapeSpec::Cylinder {
            axis: Axis3::X,
            center_wcs: DVec3::ZERO,
            radius_mm: 21.0,
            min_axial_mm: -40.0,
            max_axial_mm: 40.0,
            aabb_wcs: Aabb3::new(
                DVec3::new(-40.0, -21.0, -21.0),
                DVec3::new(40.0, 21.0, 21.0),
            ),
        };
        let mut stock =
            CylindricalStock::from_stock_spec(&stock_spec, rotary, SimResolution::Standard)
                .unwrap();
        let initial_vol = stock.initial_volume_mm3();

        assert!(compute_cylindrical_error_report(&stock, initial_vol, 0.05, Vec::new()).is_none());

        stock.r_target.fill(20.0_f32);
        let rep = compute_cylindrical_error_report(&stock, initial_vol, 0.05, Vec::new())
            .expect("error report must be populated when target exists");
        let exact_excess_vol = PI * (21.0_f64.powi(2) - 20.0_f64.powi(2)) * 80.0;
        assert!((rep.rms_error_mm - 1.0).abs() < 1e-4);
        assert!((rep.mean_abs_error_mm - 1.0).abs() < 1e-4);
        assert!((rep.mean_signed_error_mm - 1.0).abs() < 1e-4);
        assert!((rep.max_excess_mm - 1.0).abs() < 1e-4);
        assert!(rep.max_gouge_mm < 1e-6);
        assert!(rep.gouge_volume_mm3 < 1e-6);
        assert!(rep.in_tolerance_surface_pct < 1e-6);
        assert!((rep.excess_volume_mm3 - exact_excess_vol).abs() < 1.0);
        assert!(
            rep.holding_stub_volume_mm3.is_none() && rep.part_excess_volume_mm3.is_none(),
            "full-length rotary target with no stub must leave holding_stub_volume_mm3 = None"
        );

        stock.r_stock.fill(20.0_f32);
        let gouge_iu = stock.nu / 2;
        for it in 0..stock.ntheta {
            stock.r_stock[gouge_iu * stock.ntheta + it] = 19.5_f32;
        }
        let rep_g = compute_cylindrical_error_report(&stock, initial_vol, 0.05, Vec::new())
            .expect("gouged cylindrical error report");
        assert!((rep_g.max_gouge_mm - 0.5).abs() < 1e-4);
        assert!(rep_g.gouge_volume_mm3 > 10.0);
        assert!(rep_g.max_gouge_location_wcs.is_some());
        assert!(rep_g.in_tolerance_surface_pct > 99.0);
        assert!(rep_g.mean_signed_error_mm < 0.0);

        let rep_wide = compute_cylindrical_error_report(&stock, initial_vol, 0.6, Vec::new())
            .expect("wide-tol report");
        assert!((rep_wide.in_tolerance_surface_pct - 100.0).abs() < 1e-6);

        // Partial-length target (like `11-indexed-step` or an eccentric crankshaft with a chuck
        // holding stub): machined middle half matches `r_target = 16.0` exact, while outer ends
        // are unmachined holding stubs (`r_target = -1.0`, `r_stock = 21.0`).
        // Holding stub volume is reported separately and excluded from part surface deviation!
        stock.r_stock.fill(21.0_f32);
        stock.r_target.fill(-1.0_f32);
        let q1 = stock.nu / 4;
        let q3 = 3 * stock.nu / 4;
        for iu in q1..q3 {
            for it in 0..stock.ntheta {
                let idx = iu * stock.ntheta + it;
                stock.r_target[idx] = 16.0_f32;
                stock.r_stock[idx] = 16.0_f32;
            }
        }
        let rep_partial = compute_cylindrical_error_report(&stock, initial_vol, 0.05, Vec::new())
            .expect("partial-length cylindrical target report");
        let exact_stub_vol = PI * 21.0_f64.powi(2) * 40.0;
        assert!(rep_partial.excess_volume_mm3 > 10_000.0);
        let stub_v = rep_partial
            .holding_stub_volume_mm3
            .expect("holding stub volume must be populated");
        let part_ex_v = rep_partial
            .part_excess_volume_mm3
            .expect("part excess volume must be populated");
        assert!(
            (stub_v - exact_stub_vol).abs() < 10.0,
            "stub_v={stub_v:.2}, expected={exact_stub_vol:.2}"
        );
        assert!(part_ex_v < 1e-6, "part_ex_v={part_ex_v}");
        assert!(
            rep_partial.rms_error_mm < 1e-6,
            "part-window RMS must ignore untouched holding stub, got {}",
            rep_partial.rms_error_mm
        );
        assert!(
            rep_partial.max_excess_mm < 1e-6,
            "max_excess must ignore untouched holding stub, got {}",
            rep_partial.max_excess_mm
        );
        assert!(
            (rep_partial.in_tolerance_surface_pct - 100.0).abs() < 1e-6,
            "expected 100% in-tol inside machined part window, got {:.2}%",
            rep_partial.in_tolerance_surface_pct
        );
    }

    #[test]
    fn tridexel_rotary_holding_stub_separates_stub_volume_and_scopes_part_surface_stats() {
        // 60 x 40 x 40 mm box blank (`X:[0..60]`) with an 8 mm unmachined chuck holding stub
        // (`X:[0..8]`) and a finished 20 x 20 mm prismatic part spanning `X:[8..60]`.
        let stock_aabb = Aabb3::new(DVec3::new(0.0, -20.0, -20.0), DVec3::new(60.0, 20.0, 20.0));
        let part_aabb = Aabb3::new(DVec3::new(8.0, -10.0, -10.0), DVec3::new(60.0, 10.0, 10.0));
        let rotary = RotaryStockSpec {
            axis: Axis3::X,
            direction_sign: 1.0,
            axis_letter: 'A',
            center_wcs: DVec3::ZERO,
            stock_u_min: 0.0,
            stock_u_max: 60.0,
            stock_outer_radius_mm: 20.0_f64.hypot(20.0),
            chuck_u_min: -20.0,
            chuck_u_max: 0.0,
            chuck_radius_mm: 32.5,
        };
        let stock_geom = StockShapeSpec::Box {
            aabb_wcs: stock_aabb,
        };
        let mut machined =
            TriDexelStock::from_stock_spec(&stock_geom, SimResolution::Standard).unwrap();
        machined.rotary = Some(rotary);
        let initial_vol = machined.compute_volume_mm3();

        // Build exact target spanning `X:[8..60], Y:[-10..10], Z:[-10..10]` and machined solid
        // equal to target union unmachined chuck stub `X:[0..8], Y:[-20..20], Z:[-20..20]`.
        let mut target = TriDexelStock::empty_like(&machined);
        let mut m_clean = TriDexelStock::empty_like(&machined);
        m_clean.rotary = Some(rotary);
        for axis in Axis3::ALL {
            let u_ax = axis.u_axis();
            let v_ax = axis.v_axis();
            let (nu, nv) = {
                let p = target.plane(axis);
                (p.nu, p.nv)
            };
            for iv in 0..nv {
                let pv = target.plane(axis).center_v(iv);
                for iu in 0..nu {
                    let pu = target.plane(axis).center_u(iu);
                    let in_part_uv = pu >= u_ax.get(part_aabb.min)
                        && pu <= u_ax.get(part_aabb.max)
                        && pv >= v_ax.get(part_aabb.min)
                        && pv <= v_ax.get(part_aabb.max);
                    if in_part_uv {
                        let ts = DexelSpan::new(
                            axis.get(part_aabb.min),
                            axis.get(part_aabb.max),
                            UNCUT_OP_IDX,
                            UNCUT_OP_IDX,
                        );
                        target.plane_mut(axis).set_ray_spans(iu, iv, &[ts]);
                    }
                    // Machined solid = stub `X:[0..8]` (full 40x40) union part `X:[8..60]` (20x20)
                    match axis {
                        Axis3::X => {
                            let max_x = if in_part_uv { 60.0 } else { 8.0 };
                            m_clean.plane_mut(axis).set_ray_spans(
                                iu,
                                iv,
                                &[DexelSpan::new(0.0, max_x, UNCUT_OP_IDX, UNCUT_OP_IDX)],
                            );
                        }
                        Axis3::Y | Axis3::Z => {
                            // `u_axis` for both Y and Z planes is X
                            if pu < 8.0 {
                                m_clean.plane_mut(axis).set_ray_spans(
                                    iu,
                                    iv,
                                    &[DexelSpan::new(-20.0, 20.0, UNCUT_OP_IDX, UNCUT_OP_IDX)],
                                );
                            } else if in_part_uv {
                                m_clean.plane_mut(axis).set_ray_spans(
                                    iu,
                                    iv,
                                    &[DexelSpan::new(-10.0, 10.0, UNCUT_OP_IDX, UNCUT_OP_IDX)],
                                );
                            }
                        }
                    }
                }
            }
        }

        let rep = compute_tridexel_error_report(&m_clean, &target, initial_vol, 0.05, Vec::new());
        let expected_stub = 8.0 * 40.0 * 40.0; // 12,800 mm^3
        let stub_v = rep
            .holding_stub_volume_mm3
            .expect("Tri-Dexel rotary stub volume must be populated");
        let part_ex_v = rep
            .part_excess_volume_mm3
            .expect("Tri-Dexel part excess volume must be populated");
        assert!(
            (stub_v - expected_stub).abs() < 400.0,
            "stub_v={stub_v:.1}, expected≈{expected_stub:.1}"
        );
        assert!(
            part_ex_v < 250.0,
            "part_ex_v={part_ex_v:.1} should exclude the 12,800 mm^3 stub"
        );
        assert!(
            rep.max_excess_mm < 0.05,
            "chuck-attached end face must not emit +8.0 mm stub excess, got {:.4}",
            rep.max_excess_mm
        );
        assert!(
            rep.rms_error_mm < 0.05,
            "part-window RMS must be near zero, got {:.4}",
            rep.rms_error_mm
        );
        assert!(
            rep.in_tolerance_surface_pct > 99.0,
            "expected >99% in-tol on machined part, got {:.2}%",
            rep.in_tolerance_surface_pct
        );

        // Verify non-rotary (`rotary = None`) leaves stub fields `None`
        let mut non_rotary = m_clean.clone();
        non_rotary.rotary = None;
        let rep_3ax =
            compute_tridexel_error_report(&non_rotary, &target, initial_vol, 0.05, Vec::new());
        assert!(rep_3ax.holding_stub_volume_mm3.is_none());
        assert!(rep_3ax.part_excess_volume_mm3.is_none());

        // Verify CPU vs GPU parity for Tri-Dexel holding-stub metrology when a GPU adapter exists
        #[cfg(feature = "gpu-compute")]
        if let Some(ctx) = crate::gpu::GpuSimContext::shared_headless() {
            use crate::backend::{SimStockBackend as _, SimulatedStock};
            use crate::gpu::WgpuComputeBackend;

            let gpu = WgpuComputeBackend::new(
                ctx,
                SimulatedStock::TriDexel(Box::new(m_clean.clone())),
                Some(target.clone()),
            );
            let rep_gpu = gpu
                .compute_error_report(initial_vol, 0.05, Vec::new())
                .expect("GPU Tri-Dexel holding-stub error report");
            let gpu_stub = rep_gpu
                .holding_stub_volume_mm3
                .expect("GPU must populate holding_stub_volume_mm3");
            let gpu_part_ex = rep_gpu
                .part_excess_volume_mm3
                .expect("GPU must populate part_excess_volume_mm3");
            assert!(
                (gpu_stub - stub_v).abs() < 5.0,
                "Tri-Dexel stub CPU={stub_v:.2} GPU={gpu_stub:.2}"
            );
            assert!(
                (gpu_part_ex - part_ex_v).abs() < 5.0,
                "Tri-Dexel part_excess CPU={part_ex_v:.2} GPU={gpu_part_ex:.2}"
            );
            assert!(
                (rep_gpu.rms_error_mm - rep.rms_error_mm).abs() < 0.005,
                "Tri-Dexel RMS CPU={:.4} GPU={:.4}",
                rep.rms_error_mm,
                rep_gpu.rms_error_mm
            );
            assert!(
                (rep_gpu.max_excess_mm - rep.max_excess_mm).abs() < 0.005,
                "Tri-Dexel MaxExcess CPU={:.4} GPU={:.4}",
                rep.max_excess_mm,
                rep_gpu.max_excess_mm
            );
            assert!(
                (rep_gpu.in_tolerance_surface_pct - rep.in_tolerance_surface_pct).abs() < 0.2,
                "Tri-Dexel In-Tol CPU={:.2}% GPU={:.2}%",
                rep.in_tolerance_surface_pct,
                rep_gpu.in_tolerance_surface_pct
            );
        }
    }

    #[cfg(feature = "gpu-compute")]
    #[test]
    fn cylindrical_holding_stub_cpu_vs_gpu_parity() {
        let Some(ctx) = crate::gpu::GpuSimContext::shared_headless() else {
            return;
        };
        use crate::backend::{SimStockBackend as _, SimulatedStock};
        use crate::gpu::WgpuComputeBackend;

        let rotary = RotaryStockSpec {
            axis: Axis3::X,
            direction_sign: 1.0,
            axis_letter: 'A',
            center_wcs: DVec3::ZERO,
            stock_u_min: 0.0,
            stock_u_max: 60.0,
            stock_outer_radius_mm: 20.0,
            chuck_u_min: -20.0,
            chuck_u_max: 0.0,
            chuck_radius_mm: 32.5,
        };
        let stock_spec = StockShapeSpec::Cylinder {
            axis: Axis3::X,
            center_wcs: DVec3::ZERO,
            radius_mm: 20.0,
            min_axial_mm: 0.0,
            max_axial_mm: 60.0,
            aabb_wcs: Aabb3::new(DVec3::new(0.0, -20.0, -20.0), DVec3::new(60.0, 20.0, 20.0)),
        };
        let mut stock =
            CylindricalStock::from_stock_spec(&stock_spec, rotary, SimResolution::Standard)
                .unwrap();
        let initial_vol = stock.initial_volume_mm3();
        stock.r_target.fill(-1.0_f32);
        // 8 mm unmachined chuck stub at X:[0..8], machined shaft R=12.0 + 0.2 mm uniform excess at X:[8..60]
        for iu in 0..stock.nu {
            let u = stock.u_min + (iu as f64 + 0.5) * stock.du;
            if u >= 8.0 {
                for it in 0..stock.ntheta {
                    let idx = iu * stock.ntheta + it;
                    stock.r_target[idx] = 12.0_f32;
                    stock.r_stock[idx] = 12.2_f32;
                }
            }
        }

        let rep_cpu = compute_cylindrical_error_report(&stock, initial_vol, 0.05, Vec::new())
            .expect("CPU cylindrical stub report");
        let gpu = WgpuComputeBackend::new(ctx, SimulatedStock::Cylindrical(stock), None);
        let rep_gpu = gpu
            .compute_error_report(initial_vol, 0.05, Vec::new())
            .expect("GPU cylindrical stub report");

        let cpu_stub = rep_cpu.holding_stub_volume_mm3.unwrap();
        let gpu_stub = rep_gpu.holding_stub_volume_mm3.unwrap();
        let cpu_part_ex = rep_cpu.part_excess_volume_mm3.unwrap();
        let gpu_part_ex = rep_gpu.part_excess_volume_mm3.unwrap();
        assert!(
            (cpu_stub - gpu_stub).abs() < 2.0,
            "stub cpu={cpu_stub} gpu={gpu_stub}"
        );
        assert!(
            (cpu_part_ex - gpu_part_ex).abs() < 2.0,
            "part_ex cpu={cpu_part_ex} gpu={gpu_part_ex}"
        );
        assert!((rep_cpu.rms_error_mm - 0.2).abs() < 1e-3);
        assert!((rep_gpu.rms_error_mm - rep_cpu.rms_error_mm).abs() < 1e-3);
        assert!((rep_cpu.max_excess_mm - 0.2).abs() < 1e-3);
        assert!((rep_gpu.max_excess_mm - rep_cpu.max_excess_mm).abs() < 1e-3);
    }
}
