//! Simulation parity helpers for `chip-mcp`'s `simulate` tool:
//! - Stock kind classification (`heightfield` / `tri_dexel` / `cylindrical`)
//! - Ray probing against final Heightfield / Tri-Dexel / Cylindrical stock
//! - Crease-preserving smooth preview metrology-invariance evaluation
//! - Cylindrical rotary U-zone surface quality metrics
//! - Uncut holding-tab bridge verification
//! - Volumetric initial-stock-from-part simulation
//! - Workspace-scoped JSON CL-data bundle loading

use std::{collections::BTreeMap, path::Path, sync::Arc};

use chip_cad::{CadDocument, encode_binary_stl};
use chip_cam::{FixtureKind, GeneratedToolpath, resolve_setup_fixtures};
use chip_math::{Aabb3, DVec2, DVec3};
use chip_project::{
    ProjectDocument, ToolpathCache, collect_ready_setup_operations, compute_operation_input_hash,
    resolve_setup_kinematics,
};
use chip_sim::{
    SetupSimulationInput, SetupSimulationResult, SimComputeBackendChoice, SimEngineKind,
    SimMeshOptions, SimOperationInput, SimResolution, SimStockColorMode, SimStockMesh,
    SimulatedStock, StockModelKind, extract_tridexel_target_from_cad, run_setup_simulation,
    stock_shape_spec_from_cam,
};
use chip_stock::{Axis3, HeightfieldStock, TriDexelStock, spans_contain_coord};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::McpSessionContext;
use super::backplot::resolve_workspace_scoped_input_path;

#[derive(Debug, Clone, Serialize)]
pub(crate) struct RaySpanJson {
    pub t_enter: f64,
    pub t_exit: f64,
    pub length_mm: f64,
    pub entry_wcs: [f64; 3],
    pub exit_wcs: [f64; 3],
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct RayProbeResultJson {
    pub origin_wcs: [f64; 3],
    pub dir_wcs: [f64; 3],
    pub hit: bool,
    pub span_count: usize,
    pub spans: Vec<RaySpanJson>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct SmoothPreviewJson {
    pub raw_vertex_count: usize,
    pub raw_triangle_count: usize,
    pub raw_non_flat_quad_count: usize,
    pub smoothed_vertex_count: usize,
    pub smoothed_triangle_count: usize,
    pub smoothed_non_flat_quad_count: usize,
    pub volume_before_mm3: f64,
    pub volume_after_mm3: f64,
    pub volume_delta_mm3: f64,
    pub metrology_invariant: bool,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct TabCheckJson {
    pub op_id: String,
    pub op_name: String,
    pub tab_index: usize,
    pub contour_index: usize,
    pub center_wcs: [f64; 3],
    pub kerf_point_xy: [f64; 2],
    pub width_mm: f64,
    pub height_mm: f64,
    pub is_triangular: bool,
    pub expected_min_bridge_z_wcs: f64,
    pub actual_bridge_z_wcs: f64,
    pub adjacent_kerf_z_wcs: f64,
    pub intact: bool,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct TabVerificationJson {
    pub total_tabs: usize,
    pub intact_tabs: usize,
    pub failed_tabs: usize,
    pub passed: bool,
    pub checks: Vec<TabCheckJson>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct RotaryZoneMetricsJson {
    pub sample_count: usize,
    pub rms_mm: f64,
    pub signed_bias_mm: f64,
    pub max_gouge_mm: f64,
    pub in_tol_pct: f64,
}

#[must_use]
pub(crate) fn stock_kind_slug(kind: StockModelKind) -> &'static str {
    match kind {
        StockModelKind::Heightfield25D => "heightfield",
        StockModelKind::TriDexel3D => "tri_dexel",
        StockModelKind::Cylindrical4Axis(_) => "cylindrical",
    }
}

fn parse_vec3_value(val: &Value, field: &str) -> Result<DVec3, String> {
    let arr = val
        .as_array()
        .ok_or_else(|| format!("'{field}' must be a 3-element number array [x, y, z]"))?;
    if arr.len() != 3 {
        return Err(format!("'{field}' must have exactly 3 elements"));
    }
    let mut out = [0.0_f64; 3];
    for (i, item) in arr.iter().enumerate() {
        let v = item
            .as_f64()
            .filter(|x| x.is_finite())
            .ok_or_else(|| format!("'{field}[{i}]' must be a finite number"))?;
        out[i] = v;
    }
    Ok(DVec3::new(out[0], out[1], out[2]))
}

pub(crate) fn parse_probe_rays_arg(args: &Value) -> Result<Vec<(DVec3, DVec3)>, String> {
    let Some(val) = args.get("probe_rays") else {
        return Ok(Vec::new());
    };
    let arr = val
        .as_array()
        .ok_or_else(|| "'probe_rays' must be an array of {origin, dir} objects".to_string())?;
    let mut out = Vec::with_capacity(arr.len());
    for (i, entry) in arr.iter().enumerate() {
        let origin_v = entry
            .get("origin")
            .or_else(|| entry.get("origin_wcs"))
            .ok_or_else(|| format!("probe_rays[{i}] missing 'origin'"))?;
        let dir_v = entry
            .get("dir")
            .or_else(|| entry.get("dir_wcs"))
            .ok_or_else(|| format!("probe_rays[{i}] missing 'dir'"))?;
        let origin = parse_vec3_value(origin_v, &format!("probe_rays[{i}].origin"))?;
        let dir = parse_vec3_value(dir_v, &format!("probe_rays[{i}].dir"))?;
        let len = dir.length();
        if len <= 1e-12 {
            return Err(format!("probe_rays[{i}].dir cannot be a zero vector"));
        }
        out.push((origin, dir / len));
    }
    Ok(out)
}

pub(crate) fn parse_rotary_u_zones_arg(args: &Value) -> Result<Vec<(f64, f64)>, String> {
    let Some(val) = args.get("rotary_u_zones") else {
        return Ok(Vec::new());
    };
    let arr = val.as_array().ok_or_else(|| {
        "'rotary_u_zones' must be an array of {u_min_mm, u_max_mm} objects".to_string()
    })?;
    let mut out = Vec::with_capacity(arr.len());
    for (i, entry) in arr.iter().enumerate() {
        let (u_min, u_max) = if let Some(pair) = entry.as_array() {
            if pair.len() != 2 {
                return Err(format!("rotary_u_zones[{i}] array must have 2 elements"));
            }
            let lo = pair[0]
                .as_f64()
                .ok_or_else(|| format!("rotary_u_zones[{i}][0] must be a number"))?;
            let hi = pair[1]
                .as_f64()
                .ok_or_else(|| format!("rotary_u_zones[{i}][1] must be a number"))?;
            (lo, hi)
        } else {
            let lo = entry
                .get("u_min_mm")
                .or_else(|| entry.get("u_min"))
                .and_then(Value::as_f64)
                .ok_or_else(|| format!("rotary_u_zones[{i}] missing finite 'u_min_mm'"))?;
            let hi = entry
                .get("u_max_mm")
                .or_else(|| entry.get("u_max"))
                .and_then(Value::as_f64)
                .ok_or_else(|| format!("rotary_u_zones[{i}] missing finite 'u_max_mm'"))?;
            (lo, hi)
        };
        if !u_min.is_finite() || !u_max.is_finite() || u_min > u_max {
            return Err(format!(
                "rotary_u_zones[{i}] requires finite u_min_mm <= u_max_mm (got {u_min}, {u_max})"
            ));
        }
        out.push((u_min, u_max));
    }
    Ok(out)
}

pub(crate) fn evaluate_rotary_u_zones(
    sim: &SetupSimulationResult,
    zones: &[(f64, f64)],
) -> Option<RotaryZoneMetricsJson> {
    let cyl = sim.as_cylindrical()?;
    let mut sum_sq = 0.0_f64;
    let mut sum_signed = 0.0_f64;
    let mut max_gouge = 0.0_f64;
    let mut in_tol = 0usize;
    let mut total = 0usize;
    for iu in 0..cyl.nu {
        let u = cyl.u_min + (iu as f64 + 0.5) * cyl.du;
        if !zones.iter().any(|&(lo, hi)| (lo..=hi).contains(&u)) {
            continue;
        }
        for it in 0..cyl.ntheta {
            let idx = iu * cyl.ntheta + it;
            let rt = f64::from(cyl.r_target[idx]);
            if rt < 0.0 {
                continue;
            }
            let dev = f64::from(cyl.r_stock[idx]) - rt;
            sum_sq += dev * dev;
            sum_signed += dev;
            if dev < 0.0 {
                max_gouge = max_gouge.max(-dev);
            }
            if dev.abs() <= 0.05 {
                in_tol += 1;
            }
            total += 1;
        }
    }
    let denom = total.max(1) as f64;
    Some(RotaryZoneMetricsJson {
        sample_count: total,
        rms_mm: (sum_sq / denom).sqrt(),
        signed_bias_mm: sum_signed / denom,
        max_gouge_mm: max_gouge,
        in_tol_pct: 100.0 * (in_tol as f64) / denom,
    })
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
) -> Vec<RaySpanJson> {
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
            RaySpanJson {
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

fn probe_tridexel_ray(td: &TriDexelStock, origin: DVec3, dir: DVec3) -> Vec<RaySpanJson> {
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

    let mut out = Vec::new();
    let mut in_solid = false;
    let mut span_start = t0;
    for k in 0..=n_steps {
        let t = t0 + (k as f64) * dt;
        let solid = k < n_steps && tridexel_point_solid(td, origin + dir * (t + 0.5 * dt));
        if solid && !in_solid {
            span_start = t;
            in_solid = true;
        } else if !solid && in_solid {
            let p_enter = origin + dir * span_start;
            let p_exit = origin + dir * t;
            if t > span_start + 1e-9 {
                out.push(RaySpanJson {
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

fn probe_heightfield_ray(hf: &HeightfieldStock, origin: DVec3, dir: DVec3) -> Vec<RaySpanJson> {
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
    let mut out = Vec::new();
    let mut in_solid = false;
    let mut span_start = t0;
    for k in 0..=n_steps {
        let t = t0 + (k as f64) * dt;
        let p = origin + dir * (t + 0.5 * dt);
        let solid = k < n_steps
            && p.z >= hf.min_bottom_z_mm
            && hf
                .sample_stock_z(p.x, p.y)
                .is_some_and(|top_z| p.z <= top_z);
        if solid && !in_solid {
            span_start = t;
            in_solid = true;
        } else if !solid && in_solid {
            let p_enter = origin + dir * span_start;
            let p_exit = origin + dir * t;
            if t > span_start + 1e-9 {
                out.push(RaySpanJson {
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

pub(crate) fn probe_stock_ray(
    stock: &SimulatedStock,
    origin: DVec3,
    dir: DVec3,
) -> RayProbeResultJson {
    let spans = match stock {
        SimulatedStock::TriDexel(td) => probe_tridexel_ray(td, origin, dir),
        SimulatedStock::Heightfield(hf) => probe_heightfield_ray(hf, origin, dir),
        SimulatedStock::Cylindrical(cyl) => {
            if dir.x.abs() <= 1e-6 && dir.y.abs() <= 1e-6 {
                if let Some(top_z) = stock.sample_stock_z(origin.x, origin.y) {
                    let bottom_z = cyl.rotary.center_wcs.z - cyl.rotary.stock_outer_radius_mm;
                    if top_z > bottom_z + 1e-9 {
                        spans_from_axis_intervals(origin, dir, Axis3::Z, &[(bottom_z, top_z)])
                    } else {
                        Vec::new()
                    }
                } else {
                    Vec::new()
                }
            } else {
                Vec::new()
            }
        }
    };
    RayProbeResultJson {
        origin_wcs: [origin.x, origin.y, origin.z],
        dir_wcs: [dir.x, dir.y, dir.z],
        hit: !spans.is_empty(),
        span_count: spans.len(),
        spans,
    }
}

fn count_non_flat_quads(mesh: &SimStockMesh) -> usize {
    if mesh.vertices.len() < 4 || !mesh.vertices.len().is_multiple_of(4) {
        return 0;
    }
    let mut non_flat = 0usize;
    for vs in mesh.vertices.as_chunks::<4>().0 {
        let mut max_angle_deg = 0.0_f64;
        for (a, va) in vs.iter().enumerate() {
            let na = DVec3::new(
                f64::from(va.normal[0]),
                f64::from(va.normal[1]),
                f64::from(va.normal[2]),
            );
            for vb in &vs[(a + 1)..] {
                let nb = DVec3::new(
                    f64::from(vb.normal[0]),
                    f64::from(vb.normal[1]),
                    f64::from(vb.normal[2]),
                );
                let ang = na.cross(nb).length().atan2(na.dot(nb)).to_degrees();
                if ang > max_angle_deg {
                    max_angle_deg = ang;
                }
            }
        }
        if max_angle_deg > 0.1 {
            non_flat += 1;
        }
    }
    non_flat
}

pub(crate) fn evaluate_smooth_preview(
    sim: &SetupSimulationResult,
    tolerance_mm: f64,
) -> SmoothPreviewJson {
    let volume_before_mm3 = sim.final_stock.compute_volume_mm3();
    let err_before = sim.error_report.clone();

    let raw_mesh = sim.extract_stock_mesh_with_options(
        &sim.final_stock,
        SimMeshOptions::new(SimStockColorMode::ByOperation, false),
    );
    let smooth_mesh = sim.extract_stock_mesh_with_options(
        &sim.final_stock,
        SimMeshOptions::new(SimStockColorMode::ByOperation, true),
    );

    let volume_after_mm3 = sim.final_stock.compute_volume_mm3();
    let volume_delta_mm3 = (volume_after_mm3 - volume_before_mm3).abs();
    let err_after = sim.compute_error_report_at_tolerance(tolerance_mm);
    let error_identical = match (&err_before, &err_after) {
        (Some(a), Some(b)) => {
            (a.total_error_volume_mm3 - b.total_error_volume_mm3).abs() <= 1e-6
                && (a.rms_error_mm - b.rms_error_mm).abs() <= 1e-6
                && (a.max_gouge_mm - b.max_gouge_mm).abs() <= 1e-6
        }
        (None, None) => true,
        _ => false,
    };

    SmoothPreviewJson {
        raw_vertex_count: raw_mesh.vertices.len(),
        raw_triangle_count: raw_mesh.indices.len() / 3,
        raw_non_flat_quad_count: count_non_flat_quads(&raw_mesh),
        smoothed_vertex_count: smooth_mesh.vertices.len(),
        smoothed_triangle_count: smooth_mesh.indices.len() / 3,
        smoothed_non_flat_quad_count: count_non_flat_quads(&smooth_mesh),
        volume_before_mm3,
        volume_after_mm3,
        volume_delta_mm3,
        metrology_invariant: volume_delta_mm3 <= 1e-9 && error_identical,
    }
}

pub(crate) fn verify_setup_tabs(
    proj_doc: &ProjectDocument,
    setup_idx: usize,
    cache: &ToolpathCache,
    cad_revision: u64,
    sim: &SetupSimulationResult,
) -> TabVerificationJson {
    let ready = collect_ready_setup_operations(proj_doc, setup_idx, cache, cad_revision);
    let mut checks = Vec::new();
    let mut intact_tabs = 0usize;
    let mut failed_tabs = 0usize;

    for item in ready {
        if item.toolpath.tab_markers_wcs.is_empty() {
            continue;
        }
        let tool_radius_mm = 0.5 * item.tool.geometry.cutting_diameter_mm().max(1e-6);
        for (tab_idx, tab) in item.toolpath.tab_markers_wcs.iter().enumerate() {
            let part_bottom_z = tab.center_wcs.z;
            let min_bridge_z = part_bottom_z + (tab.height_mm * 0.45).max(0.35);
            let center_xy = DVec2::new(tab.center_wcs.x, tab.center_wcs.y);
            let tan = tab.tangent_xy.normalize_or_zero();
            let shift = tan * (tab.width_mm + tool_radius_mm + 2.0);
            let (kerf_pt, away_z) = if tab.is_shared_bridge {
                let away_pos_z = sim
                    .final_stock
                    .sample_stock_z(center_xy.x + shift.x, center_xy.y + shift.y)
                    .unwrap_or(part_bottom_z);
                let away_neg_z = sim
                    .final_stock
                    .sample_stock_z(center_xy.x - shift.x, center_xy.y - shift.y)
                    .unwrap_or(part_bottom_z);
                (center_xy, away_pos_z.min(away_neg_z))
            } else {
                let n_left = DVec2::new(-tan.y, tan.x);
                let n_right = -n_left;
                let kerf_left = center_xy + n_left * tool_radius_mm;
                let kerf_right = center_xy + n_right * tool_radius_mm;
                let away_left_z = sim
                    .final_stock
                    .sample_stock_z(kerf_left.x + shift.x, kerf_left.y + shift.y)
                    .unwrap_or(part_bottom_z);
                let away_right_z = sim
                    .final_stock
                    .sample_stock_z(kerf_right.x + shift.x, kerf_right.y + shift.y)
                    .unwrap_or(part_bottom_z);
                if away_left_z <= away_right_z {
                    (kerf_left, away_left_z)
                } else {
                    (kerf_right, away_right_z)
                }
            };
            let bridge_z = sim
                .final_stock
                .sample_stock_z(kerf_pt.x, kerf_pt.y)
                .unwrap_or(part_bottom_z);

            let (intact, detail) = if bridge_z < min_bridge_z {
                (
                    false,
                    Some(format!(
                        "kerf Z={bridge_z:.3} mm < min_bridge_z={min_bridge_z:.3} mm (adjacent kerf Z={away_z:.3} mm)"
                    )),
                )
            } else if bridge_z <= away_z + 0.35 {
                (
                    false,
                    Some(format!(
                        "bridge Z={bridge_z:.3} mm is not raised above surrounding cut kerf Z={away_z:.3} mm"
                    )),
                )
            } else {
                (true, None)
            };
            if intact {
                intact_tabs += 1;
            } else {
                failed_tabs += 1;
            }
            checks.push(TabCheckJson {
                op_id: item.op.id.clone(),
                op_name: item.op.name.clone(),
                tab_index: tab_idx,
                contour_index: tab.contour_index,
                center_wcs: [tab.center_wcs.x, tab.center_wcs.y, tab.center_wcs.z],
                kerf_point_xy: [kerf_pt.x, kerf_pt.y],
                width_mm: tab.width_mm,
                height_mm: tab.height_mm,
                is_triangular: tab.is_triangular,
                expected_min_bridge_z_wcs: min_bridge_z,
                actual_bridge_z_wcs: bridge_z,
                adjacent_kerf_z_wcs: away_z,
                intact,
                detail,
            });
        }
    }

    let total_tabs = checks.len();
    TabVerificationJson {
        total_tabs,
        intact_tabs,
        failed_tabs,
        passed: failed_tabs == 0,
        checks,
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn simulate_setup_from_part_solid(
    proj_doc: &ProjectDocument,
    setup_idx: usize,
    cad_doc: &CadDocument,
    proj_dir: Option<&Path>,
    cache: &ToolpathCache,
    cad_revision: u64,
    resolution: SimResolution,
    backend_choice: SimComputeBackendChoice,
    verify_config: chip_sim::SimVerificationConfig,
    surface_finish: bool,
) -> Result<SetupSimulationResult, String> {
    let setup = proj_doc
        .setups
        .get(setup_idx)
        .ok_or_else(|| format!("invalid setup index {setup_idx}"))?;
    let resolved = setup
        .resolve_with_sketches(cad_doc, &proj_doc.sketches, proj_doc.display_units)
        .map_err(|e| format!("failed to resolve setup '{}': {e}", setup.name))?;
    let template =
        TriDexelStock::from_stock_spec(&stock_shape_spec_from_cam(&resolved.stock), resolution)
            .map_err(|e| format!("failed to allocate TriDexel template stock: {e}"))?;
    let init_stock =
        extract_tridexel_target_from_cad(cad_doc, &resolved, &setup.target_bodies, &template)
            .ok_or_else(|| {
                "cannot initialize stock from part: no valid 3D target part solid found".to_string()
            })?;
    let ready = collect_ready_setup_operations(proj_doc, setup_idx, cache, cad_revision);
    let sim_ops: Vec<SimOperationInput<'_>> = ready
        .iter()
        .map(|item| SimOperationInput::from_operation(item.op, item.tool, item.toolpath.as_ref()))
        .collect();

    let resolved_fixtures = if setup.fixtures.iter().any(|f| f.enabled) {
        let needs_imported = setup
            .fixtures
            .iter()
            .any(|f| f.enabled && matches!(f.kind, FixtureKind::ImportedModel { .. }));
        let fixture_docs: BTreeMap<String, CadDocument> = if needs_imported {
            proj_doc.load_fixture_cad_documents(proj_dir)
        } else {
            BTreeMap::new()
        };
        resolve_setup_fixtures(setup, &resolved, proj_doc.display_units, |id| {
            fixture_docs.get(id)
        })
        .map_err(|e| format!("failed to resolve fixtures: {e}"))?
    } else {
        Vec::new()
    };

    let material = proj_doc.effective_workpiece_material();
    let mut input = SetupSimulationInput::new(cad_doc, &resolved, &sim_ops);
    input.target_bodies = &setup.target_bodies;
    input.fixtures = &resolved_fixtures;
    input.resolution = resolution;
    input.engine = SimEngineKind::TriDexel;
    input.backend_choice = backend_choice;
    input.verify_config = verify_config;
    input.kinematics = resolve_setup_kinematics(proj_doc, setup_idx, proj_dir);
    input.initial_stock = Some(&init_stock);
    input.evaluate_surface_finish = surface_finish;
    input.workpiece_material = Some(&material);

    run_setup_simulation(&input).map_err(|e| format!("simulation from part solid failed: {e}"))
}

#[derive(Debug, Deserialize)]
struct ClBundleOpEntry {
    #[serde(default)]
    op_id: String,
    toolpath: GeneratedToolpath,
}

#[derive(Debug, Deserialize)]
struct ClBundleFile {
    operations: BTreeMap<String, ClBundleOpEntry>,
}

pub(crate) fn load_cl_bundle_into_cache(
    project: &ProjectDocument,
    ctx: &McpSessionContext,
    raw_path: &str,
    cad_revision: u64,
    cache: &mut ToolpathCache,
) -> Result<(), String> {
    let scoped = resolve_workspace_scoped_input_path(ctx, raw_path, "cl_bundle_path")?;
    let raw_text = std::fs::read_to_string(&scoped)
        .map_err(|e| format!("failed to read CL bundle '{}': {e}", scoped.display()))?;
    let bundle: ClBundleFile = serde_json::from_str(&raw_text)
        .map_err(|e| format!("failed to parse CL bundle JSON '{}': {e}", scoped.display()))?;
    for (s_idx, setup) in project.setups.iter().enumerate() {
        for (o_idx, op) in setup.operations.iter().enumerate() {
            let entry = bundle
                .operations
                .get(&op.id)
                .or_else(|| bundle.operations.get(&format!("{}/{}", setup.id, op.id)))
                .or_else(|| bundle.operations.values().find(|v| v.op_id == op.id));
            if let Some(entry) = entry
                && let Some(hash) =
                    compute_operation_input_hash(project, s_idx, o_idx, cad_revision)
            {
                cache.insert(op.id.clone(), hash, Arc::new(entry.toolpath.clone()));
            }
        }
    }
    Ok(())
}

pub(crate) fn write_stock_mesh_stl(
    sim: &SetupSimulationResult,
    smooth: bool,
    out_path: &Path,
) -> Result<usize, String> {
    let mesh = sim.extract_stock_mesh_with_options(
        &sim.final_stock,
        SimMeshOptions::new(SimStockColorMode::Metallic, smooth),
    );
    let mut tris = Vec::with_capacity(mesh.indices.len() / 3);
    for tri in mesh.indices.as_chunks::<3>().0 {
        let (Some(v0), Some(v1), Some(v2)) = (
            mesh.vertices.get(tri[0] as usize),
            mesh.vertices.get(tri[1] as usize),
            mesh.vertices.get(tri[2] as usize),
        ) else {
            continue;
        };
        tris.push([
            DVec3::new(
                f64::from(v0.pos_mm[0]),
                f64::from(v0.pos_mm[1]),
                f64::from(v0.pos_mm[2]),
            ),
            DVec3::new(
                f64::from(v1.pos_mm[0]),
                f64::from(v1.pos_mm[1]),
                f64::from(v1.pos_mm[2]),
            ),
            DVec3::new(
                f64::from(v2.pos_mm[0]),
                f64::from(v2.pos_mm[1]),
                f64::from(v2.pos_mm[2]),
            ),
        ]);
    }
    if let Some(parent) = out_path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create dir '{}': {e}", parent.display()))?;
    }
    let stl_bytes = encode_binary_stl("chipcutter_sim_stock", &tris);
    std::fs::write(out_path, stl_bytes)
        .map_err(|e| format!("failed to write STL '{}': {e}", out_path.display()))?;
    Ok(tris.len())
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_setup_sim_json(
    setup_id: &str,
    setup_name: &str,
    res: &SetupSimulationResult,
    smooth_preview: Option<&SmoothPreviewJson>,
    ray_probes: &[RayProbeResultJson],
    tab_verification: Option<&TabVerificationJson>,
    rotary_zone_metrics: Option<&RotaryZoneMetricsJson>,
    exported_stl: Option<&str>,
    exported_stl_triangles: Option<usize>,
) -> Value {
    let counts = res.diagnostic_counts();
    let starting_stock_volume_mm3 = res.reconstruct_stock_at_time(0.0).compute_volume_mm3();
    let tab_ok = tab_verification.is_none_or(|tv| tv.passed);
    let mut obj = json!({
        "setup_id": setup_id,
        "setup_name": setup_name,
        "engine": res.engine,
        "backend": res.active_backend,
        "stock_kind": stock_kind_slug(res.stock_kind()),
        "carried_over_from_setup": res.carried_over_from_setup,
        "passed": counts.passed() && tab_ok,
        "total_time_sec": res.timeline.total_time_sec,
        "initial_stock_volume_mm3": res.initial_stock_volume_mm3,
        "starting_stock_volume_mm3": starting_stock_volume_mm3,
        "remaining_stock_volume_mm3": res.remaining_stock_volume_mm3,
        "removed_volume_mm3": res.removed_volume_mm3,
        "critical_error_count": counts.critical_errors,
        "warning_count": counts.warnings,
        "diagnostic_count": counts.total,
        "issue_counts": counts,
        "diagnostics": res.diagnostics,
        "ray_probes": ray_probes,
    });
    if let Some(map) = obj.as_object_mut() {
        if let Some(err_rep) = &res.error_report {
            map.insert("error_report".to_string(), json!(err_rep));
        }
        if let Some(sf) = &res.surface_finish_report {
            map.insert("surface_finish_report".to_string(), json!(sf));
        }
        if let Some(sp) = smooth_preview {
            map.insert("smooth_preview".to_string(), json!(sp));
        }
        if let Some(tv) = tab_verification {
            map.insert("tab_verification".to_string(), json!(tv));
        }
        if let Some(rz) = rotary_zone_metrics {
            map.insert("rotary_zone_metrics".to_string(), json!(rz));
        }
        if let Some(stl) = exported_stl {
            map.insert("exported_stock_stl".to_string(), json!(stl));
        }
        if let Some(tris) = exported_stl_triangles {
            map.insert("exported_stock_stl_triangles".to_string(), json!(tris));
        }
    }
    obj
}
