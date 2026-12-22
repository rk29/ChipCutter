//! Backend-agnostic, `rayon`-accelerated surface cutting-speed & finish-estimate post-pass
//! (`chip-sim`).
//!
//! Evaluates per-vertex effective peripheral cutting speed `Vc_eff` (`m/min`), effective contact
//! diameter `D_eff(theta, dz)` across all 10 cutter envelope shapes, kinematics-limited combined
//! linear + 4th-axis rotary surface velocity, rubbing / dwell / speed-spike classification against
//! [`WorkpieceMaterialProfile`], and theoretical surface cusp/finish roughness without modifying
//! WGSL compute shaders, `StockErrorReport`, or 6-rule collision verification.

use chip_bvh::{BvhSegment, SegmentBvh};
use chip_cam::{MotionRole, SegmentMotion3D};
use chip_math::DVec3;
use chip_stock::{
    RAW_STOCK_SIDE_COLOR, RAW_STOCK_TOP_COLOR, RotaryStockSpec, SimMeshOptions, SimStockColorMode,
    SimStockMesh, SimulatedStock, SweepToolSpec, TriDexelStock, UNCUT_OP_IDX,
    cutting_speed_to_heatmap_rgba, finish_estimate_to_heatmap_rgba,
};
use chip_tools::{
    CutterEnvelopeShape, DEFAULT_WORKPIECE_MATERIAL_ID, SurfaceCutFlags, WorkpieceMaterialProfile,
    builtin_workpiece_material_by_id, builtin_workpiece_materials, classify_surface_cut,
    effective_chipload_mm_tooth, effective_cutting_speed_m_min, estimate_surface_finish,
};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::timeline::{OperationTimelineSummary, SimulationTimeline};

/// Per-operation surface cutting-speed, rubbing/dwell/spike, and finish-estimate summary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OperationSurfaceFinishSummary {
    pub op_idx: usize,
    pub op_id: String,
    pub op_name: String,
    pub tool_number: u32,
    pub tool_name: String,
    pub analyzed_vertex_count: usize,
    pub min_vc_m_min: f64,
    pub median_vc_m_min: f64,
    pub p95_vc_m_min: f64,
    pub max_vc_m_min: f64,
    pub min_surface_feed_mm_min: f64,
    pub median_surface_feed_mm_min: f64,
    pub max_surface_feed_mm_min: f64,
    pub rubbing_area_pct: f64,
    pub dwell_area_pct: f64,
    pub speed_spike_area_pct: f64,
    pub median_estimated_cusp_um: f64,
    pub p95_estimated_cusp_um: f64,
    pub estimated_finish_score: f64,
}

/// Quantitative Setup-wide surface cutting-speed and finish-estimate report aggregated across all
/// machined stock surface vertices.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SurfaceFinishReport {
    pub analyzed_vertex_count: usize,
    pub min_vc_m_min: f64,
    pub median_vc_m_min: f64,
    pub p95_vc_m_min: f64,
    pub max_vc_m_min: f64,
    pub min_surface_feed_mm_min: f64,
    pub median_surface_feed_mm_min: f64,
    pub max_surface_feed_mm_min: f64,
    pub rubbing_area_pct: f64,
    pub dwell_area_pct: f64,
    pub speed_spike_area_pct: f64,
    pub median_estimated_cusp_um: f64,
    pub p95_estimated_cusp_um: f64,
    pub estimated_finish_score: f64,
    pub material_recommended_vc_range_m_min: (f64, f64),
    pub per_operation: Vec<OperationSurfaceFinishSummary>,
}

impl SurfaceFinishReport {
    /// Constructs an empty (zero-vertex) deterministic report for `material`.
    pub fn empty(material: &WorkpieceMaterialProfile) -> Self {
        Self {
            analyzed_vertex_count: 0,
            min_vc_m_min: 0.0,
            median_vc_m_min: 0.0,
            p95_vc_m_min: 0.0,
            max_vc_m_min: 0.0,
            min_surface_feed_mm_min: 0.0,
            median_surface_feed_mm_min: 0.0,
            max_surface_feed_mm_min: 0.0,
            rubbing_area_pct: 0.0,
            dwell_area_pct: 0.0,
            speed_spike_area_pct: 0.0,
            median_estimated_cusp_um: 0.0,
            p95_estimated_cusp_um: 0.0,
            estimated_finish_score: 0.0,
            material_recommended_vc_range_m_min: material.recommended_sfm_range_m_min,
            per_operation: Vec::new(),
        }
    }
}

/// Returns the default fallback workpiece material profile (Aluminum 6061-T6) when a caller
/// enables surface-finish analysis without passing an explicit [`WorkpieceMaterialProfile`].
pub fn default_surface_finish_material() -> WorkpieceMaterialProfile {
    builtin_workpiece_material_by_id(DEFAULT_WORKPIECE_MATERIAL_ID)
        .or_else(|| builtin_workpiece_materials().into_iter().next())
        .unwrap_or_else(|| WorkpieceMaterialProfile {
            id: DEFAULT_WORKPIECE_MATERIAL_ID.to_string(),
            name: "Aluminum 6061-T6".to_string(),
            category: chip_tools::MaterialCategory::Aluminum,
            notes: String::new(),
            specific_cutting_energy_w_s_mm3: 0.70,
            specific_cutting_force_n_mm2: 700.0,
            radial_force_ratio: 0.35,
            min_chip_thickness_mm: 0.008,
            max_recommended_chipload_factor: 0.025,
            recommended_sfm_range_m_min: (150.0, 350.0),
            gummy_chip_weld_risk: false,
            preferred_coolant: chip_tools::CoolantMode::Mist,
            preset_match_keywords: &[],
        })
}

#[derive(Debug, Clone, Copy)]
struct CuttingChordMeta {
    spindle_axis_loc: DVec3,
    linear_speed_mm_min: f64,
    omega_rad_s: f64,
    spindle_rpm: f64,
    local_seg_idx: usize,
}

struct OpCuttingIndex {
    op_idx: usize,
    bvh: SegmentBvh,
    chords: Vec<CuttingChordMeta>,
    nominal_feed_mm_min: f64,
    estimated_stepover_mm: f64,
    flutes: u32,
}

#[derive(Debug, Clone, Copy)]
struct VertexEval {
    op_idx: usize,
    area_mm2: f64,
    vc_eff_m_min: f64,
    surface_feed_mm_min: f64,
    estimated_cusp_um: f64,
    finish_score: f64,
    flags: SurfaceCutFlags,
}

fn quantile_sorted(sorted: &[f64], q: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    if sorted.len() == 1 {
        return sorted[0];
    }
    let pos = q.clamp(0.0, 1.0) * ((sorted.len() - 1) as f64);
    let lo = pos.floor() as usize;
    let hi = (lo + 1).min(sorted.len() - 1);
    let frac = pos - (lo as f64);
    sorted[lo] + (sorted[hi] - sorted[lo]) * frac
}

fn compute_vertex_areas(mesh: &SimStockMesh) -> Vec<f64> {
    let mut areas = vec![0.0_f64; mesh.vertices.len()];
    for tri in mesh.indices.as_chunks::<3>().0 {
        let i0 = tri[0] as usize;
        let i1 = tri[1] as usize;
        let i2 = tri[2] as usize;
        let (Some(v0), Some(v1), Some(v2)) = (
            mesh.vertices.get(i0),
            mesh.vertices.get(i1),
            mesh.vertices.get(i2),
        ) else {
            continue;
        };
        let p0 = DVec3::new(
            f64::from(v0.pos_mm[0]),
            f64::from(v0.pos_mm[1]),
            f64::from(v0.pos_mm[2]),
        );
        let p1 = DVec3::new(
            f64::from(v1.pos_mm[0]),
            f64::from(v1.pos_mm[1]),
            f64::from(v1.pos_mm[2]),
        );
        let p2 = DVec3::new(
            f64::from(v2.pos_mm[0]),
            f64::from(v2.pos_mm[1]),
            f64::from(v2.pos_mm[2]),
        );
        let tri_area = 0.5 * (p1 - p0).cross(p2 - p0).length();
        if tri_area.is_finite() && tri_area > 0.0 {
            let share = tri_area / 3.0;
            areas[i0] += share;
            areas[i1] += share;
            areas[i2] += share;
        }
    }
    areas
}

fn estimate_op_stepover_mm(
    bvh: &SegmentBvh,
    chords: &[CuttingChordMeta],
    cutter_diameter_mm: f64,
) -> f64 {
    let d = cutter_diameter_mm.max(0.1);
    let fallback = 0.15 * d;
    if bvh.is_empty() || chords.len() < 4 {
        return fallback;
    }

    let segs = bvh.segments();
    let sample_count = segs.len().min(32);
    let step = (segs.len() / sample_count).max(1);
    let search_r = (1.1 * d).max(1.0);
    let mut candidates = Vec::new();
    let mut spacings = Vec::with_capacity(sample_count);

    for i in (0..segs.len()).step_by(step).take(sample_count) {
        let seg = segs[i];
        let mid = 0.5 * (seg.a + seg.b);
        let seg_local = chords[seg.user_id as usize].local_seg_idx;
        let query_box =
            chip_math::Aabb3::new(mid - DVec3::splat(search_r), mid + DVec3::splat(search_r));
        bvh.query_aabb_into(&query_box, &mut candidates);

        let mut best_d = f64::INFINITY;
        for &cand_idx in &candidates {
            let cand = segs[cand_idx];
            let cand_local = chords[cand.user_id as usize].local_seg_idx;
            if cand_local.abs_diff(seg_local) < 3 {
                continue;
            }
            let (_, d2, _) = chip_bvh::closest_point_on_segment(mid, cand.a, cand.b);
            let dist = d2.sqrt();
            if dist > 1e-3 && dist < best_d {
                best_d = dist;
            }
        }
        if best_d.is_finite() {
            spacings.push(best_d);
        }
    }

    if spacings.is_empty() {
        return fallback;
    }
    spacings.sort_by(f64::total_cmp);
    quantile_sorted(&spacings, 0.5).clamp(0.02 * d, d)
}

fn build_op_cutting_indices(
    timeline: &SimulationTimeline,
    operation_profiles: &[SweepToolSpec],
    rotary: Option<RotaryStockSpec>,
    max_seg_idx: Option<usize>,
) -> Vec<Option<OpCuttingIndex>> {
    let op_count = timeline.operations.len().max(operation_profiles.len());
    let mut per_op_segs: Vec<Vec<BvhSegment>> = vec![Vec::new(); op_count];
    let mut per_op_chords: Vec<Vec<CuttingChordMeta>> = vec![Vec::new(); op_count];
    let mut per_op_primary_feeds: Vec<Vec<f64>> = vec![Vec::new(); op_count];
    let mut per_op_all_feeds: Vec<Vec<f64>> = vec![Vec::new(); op_count];

    let limit = max_seg_idx
        .unwrap_or(timeline.motion_spans.len())
        .min(timeline.motion_spans.len());

    for span in &timeline.motion_spans[..limit] {
        if span.op_idx >= op_count {
            continue;
        }
        let (feed_mm_min, role) = match span.segment.motion {
            SegmentMotion3D::Rapid => continue,
            SegmentMotion3D::Linear { feed_mm_min, role }
            | SegmentMotion3D::Arc {
                feed_mm_min, role, ..
            } => (feed_mm_min, role),
        };
        let dt_sec = span.t_end_sec - span.t_start_sec;
        if !dt_sec.is_finite() || dt_sec <= 1e-9 {
            continue;
        }

        if feed_mm_min.is_finite() && feed_mm_min > 0.0 {
            per_op_all_feeds[span.op_idx].push(feed_mm_min);
            if matches!(role, MotionRole::Cut | MotionRole::FinishCut) {
                per_op_primary_feeds[span.op_idx].push(feed_mm_min);
            }
        }

        let seg = &span.segment;
        let lin_len_mm = seg.length_mm();
        let d_deg = (seg.end_rotary_deg - seg.start_rotary_deg).abs();
        let linear_speed_mm_min = (lin_len_mm / dt_sec) * 60.0;
        let omega_rad_s = d_deg.to_radians() / dt_sec;

        // Subdivide curved arcs and simultaneous rotary moves into stock-local chords
        let arc_steps = match seg.motion {
            SegmentMotion3D::Arc {
                signed_sweep_rad, ..
            } => (signed_sweep_rad.abs() / 15.0_f64.to_radians()).ceil() as usize,
            _ => 1,
        };
        let rot_steps = if rotary.is_some() && d_deg > 1e-6 {
            (d_deg / 5.0).ceil() as usize
        } else {
            1
        };
        let n_sub = arc_steps.max(rot_steps).clamp(1, 72);

        for s in 0..n_sub {
            let u0 = (s as f64) / (n_sub as f64);
            let u1 = ((s + 1) as f64) / (n_sub as f64);
            let p0 = seg.sample_point(u0);
            let p1 = seg.sample_point(u1);
            let a0 = seg.sample_rotary_deg(u0);
            let a1 = seg.sample_rotary_deg(u1);

            let (a_loc, b_loc, spindle_axis_loc) = if let Some(rot) = rotary {
                let mid_deg = 0.5 * (a0 + a1);
                (
                    rot.rotate_point_wcs(p0, -a0),
                    rot.rotate_point_wcs(p1, -a1),
                    rot.rotate_vector_wcs(DVec3::Z, -mid_deg),
                )
            } else {
                (p0, p1, DVec3::Z)
            };

            if !a_loc.is_finite() || !b_loc.is_finite() {
                continue;
            }
            let chord_id = per_op_chords[span.op_idx].len() as u32;
            per_op_chords[span.op_idx].push(CuttingChordMeta {
                spindle_axis_loc,
                linear_speed_mm_min,
                omega_rad_s,
                spindle_rpm: span.spindle_rpm,
                local_seg_idx: span.local_seg_idx,
            });
            per_op_segs[span.op_idx].push(BvhSegment {
                a: a_loc,
                b: b_loc,
                user_id: chord_id,
            });
        }
    }

    (0..op_count)
        .map(|op_idx| {
            let segs = std::mem::take(&mut per_op_segs[op_idx]);
            let chords = std::mem::take(&mut per_op_chords[op_idx]);
            if segs.is_empty() {
                return None;
            }
            let bvh = SegmentBvh::build(segs);
            let mut feeds = if !per_op_primary_feeds[op_idx].is_empty() {
                std::mem::take(&mut per_op_primary_feeds[op_idx])
            } else {
                std::mem::take(&mut per_op_all_feeds[op_idx])
            };
            feeds.sort_by(f64::total_cmp);
            let nominal_feed_mm_min = quantile_sorted(&feeds, 0.5);

            let cutter_diameter_mm = operation_profiles
                .get(op_idx)
                .map_or(6.0, |p| 2.0 * p.profile.cutting_radius_mm);
            let estimated_stepover_mm = estimate_op_stepover_mm(&bvh, &chords, cutter_diameter_mm);
            let flutes = timeline
                .operations
                .get(op_idx)
                .map_or(2, |op| op.flutes.max(1));

            Some(OpCuttingIndex {
                op_idx,
                bvh,
                chords,
                nominal_feed_mm_min,
                estimated_stepover_mm,
                flutes,
            })
        })
        .collect()
}

#[inline]
fn tip_curvature_radius_for_shape(
    shape: CutterEnvelopeShape,
    cos_theta: f64,
    dz_above_tip_mm: f64,
    effective_diameter_mm: f64,
    cutting_radius_mm: f64,
) -> f64 {
    match shape {
        CutterEnvelopeShape::Ball { radius_mm } => radius_mm.max(0.1),
        CutterEnvelopeShape::TaperedBall {
            flat_radius_mm,
            ball_radius_mm,
            upper_radius_mm,
            tan_taper_angle,
            z_tan_mm,
            r_tan_mm,
            ..
        } => {
            let dz = if dz_above_tip_mm.is_finite() {
                dz_above_tip_mm.max(0.0)
            } else {
                0.0
            };
            if dz <= z_tan_mm {
                ball_radius_mm.max(0.1)
            } else {
                let r_join = flat_radius_mm.max(0.0) + r_tan_mm.max(0.0);
                let r_flank = (r_join + (dz - z_tan_mm) * tan_taper_angle.max(0.0))
                    .clamp(r_join.min(upper_radius_mm), upper_radius_mm.max(r_join));
                r_flank.max(0.1)
            }
        }
        CutterEnvelopeShape::Lollipop {
            sphere_radius_mm, ..
        } => sphere_radius_mm.max(0.1),
        CutterEnvelopeShape::BullNose {
            corner_radius_mm, ..
        } => {
            if cos_theta > 0.99 {
                1000.0
            } else {
                corner_radius_mm.max(0.1)
            }
        }
        CutterEnvelopeShape::Flat { .. }
        | CutterEnvelopeShape::Face { .. }
        | CutterEnvelopeShape::SlotMill { .. } => {
            if cos_theta > 0.98 {
                1000.0
            } else {
                cutting_radius_mm.max(0.25)
            }
        }
        CutterEnvelopeShape::Conical { .. }
        | CutterEnvelopeShape::Dovetail { .. }
        | CutterEnvelopeShape::ThreadMill { .. } => (0.5 * effective_diameter_mm).max(0.25),
    }
}

struct AggregatedStats {
    count: usize,
    min_vc: f64,
    median_vc: f64,
    p95_vc: f64,
    max_vc: f64,
    min_feed: f64,
    median_feed: f64,
    max_feed: f64,
    rubbing_area_pct: f64,
    dwell_area_pct: f64,
    speed_spike_area_pct: f64,
    median_cusp_um: f64,
    p95_cusp_um: f64,
    finish_score: f64,
}

fn aggregate_evals<'a>(iter: impl Iterator<Item = &'a VertexEval>) -> AggregatedStats {
    let mut vcs = Vec::new();
    let mut feeds = Vec::new();
    let mut cusps = Vec::new();
    let mut total_area = 0.0_f64;
    let mut rub_area = 0.0_f64;
    let mut dwell_area = 0.0_f64;
    let mut spike_area = 0.0_f64;
    let mut score_area_sum = 0.0_f64;
    let mut rub_cnt = 0usize;
    let mut dwell_cnt = 0usize;
    let mut spike_cnt = 0usize;
    let mut score_sum = 0.0_f64;

    for ev in iter {
        vcs.push(ev.vc_eff_m_min);
        feeds.push(ev.surface_feed_mm_min);
        cusps.push(ev.estimated_cusp_um);
        let w = ev.area_mm2;
        total_area += w;
        score_area_sum += ev.finish_score * w;
        score_sum += ev.finish_score;
        if ev.flags.is_rubbing {
            rub_area += w;
            rub_cnt += 1;
        }
        if ev.flags.is_dwell {
            dwell_area += w;
            dwell_cnt += 1;
        }
        if ev.flags.is_speed_spike {
            spike_area += w;
            spike_cnt += 1;
        }
    }

    let count = vcs.len();
    if count == 0 {
        return AggregatedStats {
            count: 0,
            min_vc: 0.0,
            median_vc: 0.0,
            p95_vc: 0.0,
            max_vc: 0.0,
            min_feed: 0.0,
            median_feed: 0.0,
            max_feed: 0.0,
            rubbing_area_pct: 0.0,
            dwell_area_pct: 0.0,
            speed_spike_area_pct: 0.0,
            median_cusp_um: 0.0,
            p95_cusp_um: 0.0,
            finish_score: 0.0,
        };
    }

    vcs.sort_by(f64::total_cmp);
    feeds.sort_by(f64::total_cmp);
    cusps.sort_by(f64::total_cmp);

    let (rubbing_area_pct, dwell_area_pct, speed_spike_area_pct, finish_score) =
        if total_area > 1e-12 {
            (
                100.0 * rub_area / total_area,
                100.0 * dwell_area / total_area,
                100.0 * spike_area / total_area,
                (score_area_sum / total_area).clamp(0.0, 1.0),
            )
        } else {
            let denom = count as f64;
            (
                100.0 * (rub_cnt as f64) / denom,
                100.0 * (dwell_cnt as f64) / denom,
                100.0 * (spike_cnt as f64) / denom,
                (score_sum / denom).clamp(0.0, 1.0),
            )
        };

    AggregatedStats {
        count,
        min_vc: vcs[0],
        median_vc: quantile_sorted(&vcs, 0.5),
        p95_vc: quantile_sorted(&vcs, 0.95),
        max_vc: vcs[count - 1],
        min_feed: feeds[0],
        median_feed: quantile_sorted(&feeds, 0.5),
        max_feed: feeds[count - 1],
        rubbing_area_pct,
        dwell_area_pct,
        speed_spike_area_pct,
        median_cusp_um: quantile_sorted(&cusps, 0.5),
        p95_cusp_um: quantile_sorted(&cusps, 0.95),
        finish_score,
    }
}

/// Evaluates surface cutting speed and finish quality across `mesh` (whose [`SimStockMesh::vertex_op_idx`]
/// sidecar tags each machined vertex with its final cutting `op_idx`, or `UNCUT_OP_IDX` for uncut stock).
///
/// When `color_mode` is `Some(SimStockColorMode::CuttingSpeedHeatmap { .. })` or
/// `Some(SimStockColorMode::FinishEstimateHeatmap { .. })`, writes perceptual heatmap vertex colors
/// directly into `mesh.vertices[i].color_rgba` (leaving uncut faces in neutral muted raw-stock shading).
pub fn evaluate_mesh_surface_finish(
    mesh: &mut SimStockMesh,
    rotary: Option<RotaryStockSpec>,
    timeline: &SimulationTimeline,
    operation_profiles: &[SweepToolSpec],
    material: &WorkpieceMaterialProfile,
    color_mode: Option<SimStockColorMode>,
    max_seg_idx: Option<usize>,
) -> SurfaceFinishReport {
    if mesh.vertices.is_empty() || mesh.vertex_op_idx.len() != mesh.vertices.len() {
        return SurfaceFinishReport::empty(material);
    }

    let op_indices = build_op_cutting_indices(timeline, operation_profiles, rotary, max_seg_idx);
    let areas = compute_vertex_areas(mesh);
    let paint_mode = color_mode.filter(|m| m.is_surface_analysis_heatmap());

    let evals: Vec<Option<VertexEval>> = mesh
        .vertices
        .par_iter_mut()
        .enumerate()
        .map(|(v_idx, vert)| {
            let op_tag = mesh.vertex_op_idx[v_idx];
            if op_tag == UNCUT_OP_IDX {
                if paint_mode.is_some() {
                    let is_top = vert.normal[2].abs() > 0.70;
                    vert.color_rgba = if is_top {
                        RAW_STOCK_TOP_COLOR
                    } else {
                        RAW_STOCK_SIDE_COLOR
                    };
                }
                return None;
            }

            let op_idx = op_tag as usize;
            let op_index = op_indices.get(op_idx).and_then(Option::as_ref)?;
            let tool_spec = operation_profiles.get(op_idx)?;

            let v_pos = DVec3::new(
                f64::from(vert.pos_mm[0]),
                f64::from(vert.pos_mm[1]),
                f64::from(vert.pos_mm[2]),
            );
            let hit = op_index.bvh.closest_point(v_pos)?;
            let chord = op_index.chords.get(hit.user_id as usize)?;

            let n_vert = DVec3::new(
                f64::from(vert.normal[0]),
                f64::from(vert.normal[1]),
                f64::from(vert.normal[2]),
            )
            .normalize_or_zero();
            let spindle_axis = chord.spindle_axis_loc;
            let cos_theta = if n_vert.length_squared() > 0.25 {
                n_vert.dot(spindle_axis).abs().clamp(0.0, 1.0)
            } else {
                1.0
            };
            let dz_above_tip = (v_pos - hit.point).dot(spindle_axis).max(0.0);

            let envelope = tool_spec.profile.envelope();
            let d_eff = envelope.effective_contact_diameter_mm(cos_theta, dz_above_tip);
            let vc_eff = effective_cutting_speed_m_min(d_eff, chord.spindle_rpm);

            let surface_feed_mm_min = if let Some(rot) = rotary
                && chord.omega_rad_s > 1e-9
            {
                let (_, _, r_vert) = rot.wcs_to_cylindrical(v_pos);
                let v_rot = r_vert.max(0.0) * chord.omega_rad_s * 60.0;
                chord.linear_speed_mm_min.hypot(v_rot)
            } else {
                chord.linear_speed_mm_min
            };

            let chipload = effective_chipload_mm_tooth(
                surface_feed_mm_min,
                chord.spindle_rpm,
                op_index.flutes,
            );
            let flags = classify_surface_cut(
                vc_eff,
                chipload,
                surface_feed_mm_min,
                op_index.nominal_feed_mm_min,
                material,
            );
            let tip_r = tip_curvature_radius_for_shape(
                envelope.shape(),
                cos_theta,
                dz_above_tip,
                d_eff,
                tool_spec.profile.cutting_radius_mm,
            );
            let finish =
                estimate_surface_finish(tip_r, op_index.estimated_stepover_mm, chipload, flags);

            if let Some(mode) = paint_mode {
                vert.color_rgba = match mode {
                    SimStockColorMode::CuttingSpeedHeatmap {
                        min_m_min,
                        target_m_min,
                        max_m_min,
                    } => cutting_speed_to_heatmap_rgba(vc_eff, min_m_min, target_m_min, max_m_min),
                    SimStockColorMode::FinishEstimateHeatmap {
                        target_cusp_um,
                        max_cusp_um,
                    } => finish_estimate_to_heatmap_rgba(
                        finish.estimated_cusp_um,
                        target_cusp_um,
                        max_cusp_um,
                    ),
                    _ => vert.color_rgba,
                };
            }

            Some(VertexEval {
                op_idx: op_index.op_idx,
                area_mm2: areas[v_idx],
                vc_eff_m_min: vc_eff,
                surface_feed_mm_min,
                estimated_cusp_um: finish.estimated_cusp_um,
                finish_score: finish.finish_score,
                flags,
            })
        })
        .collect();

    let global = aggregate_evals(evals.iter().flatten());

    let mut per_op_buckets: Vec<Vec<&VertexEval>> = vec![Vec::new(); op_indices.len()];
    for ev in evals.iter().flatten() {
        if let Some(bucket) = per_op_buckets.get_mut(ev.op_idx) {
            bucket.push(ev);
        }
    }

    let mut per_operation = Vec::with_capacity(op_indices.len());
    for (op_idx, bucket) in per_op_buckets.into_iter().enumerate() {
        let op_meta: Option<&OperationTimelineSummary> = timeline.operations.get(op_idx);
        if bucket.is_empty() && op_meta.is_none() {
            continue;
        }
        let st = aggregate_evals(bucket.into_iter());
        per_operation.push(OperationSurfaceFinishSummary {
            op_idx,
            op_id: op_meta.map_or_else(|| format!("op_{op_idx}"), |m| m.op_id.clone()),
            op_name: op_meta.map_or_else(
                || format!("Operation {}", op_idx + 1),
                |m| m.op_name.clone(),
            ),
            tool_number: op_meta.map_or(0, |m| m.tool_number),
            tool_name: op_meta.map_or_else(String::new, |m| m.tool_name.clone()),
            analyzed_vertex_count: st.count,
            min_vc_m_min: st.min_vc,
            median_vc_m_min: st.median_vc,
            p95_vc_m_min: st.p95_vc,
            max_vc_m_min: st.max_vc,
            min_surface_feed_mm_min: st.min_feed,
            median_surface_feed_mm_min: st.median_feed,
            max_surface_feed_mm_min: st.max_feed,
            rubbing_area_pct: st.rubbing_area_pct,
            dwell_area_pct: st.dwell_area_pct,
            speed_spike_area_pct: st.speed_spike_area_pct,
            median_estimated_cusp_um: st.median_cusp_um,
            p95_estimated_cusp_um: st.p95_cusp_um,
            estimated_finish_score: st.finish_score,
        });
    }

    SurfaceFinishReport {
        analyzed_vertex_count: global.count,
        min_vc_m_min: global.min_vc,
        median_vc_m_min: global.median_vc,
        p95_vc_m_min: global.p95_vc,
        max_vc_m_min: global.max_vc,
        min_surface_feed_mm_min: global.min_feed,
        median_surface_feed_mm_min: global.median_feed,
        max_surface_feed_mm_min: global.max_feed,
        rubbing_area_pct: global.rubbing_area_pct,
        dwell_area_pct: global.dwell_area_pct,
        speed_spike_area_pct: global.speed_spike_area_pct,
        median_estimated_cusp_um: global.median_cusp_um,
        p95_estimated_cusp_um: global.p95_cusp_um,
        estimated_finish_score: global.finish_score,
        material_recommended_vc_range_m_min: material.recommended_sfm_range_m_min,
        per_operation,
    }
}

/// Extracts a tagged mesh from `stock` and runs the surface cutting-speed & finish-estimate
/// post-pass, returning the aggregated [`SurfaceFinishReport`].
pub fn evaluate_stock_surface_finish(
    stock: &SimulatedStock,
    target_tridexel: Option<&TriDexelStock>,
    timeline: &SimulationTimeline,
    operation_profiles: &[SweepToolSpec],
    material: &WorkpieceMaterialProfile,
    max_seg_idx: Option<usize>,
) -> SurfaceFinishReport {
    let (vc_min, vc_max) = material.recommended_sfm_range_m_min;
    let mode = SimStockColorMode::CuttingSpeedHeatmap {
        min_m_min: vc_min,
        target_m_min: 0.5 * (vc_min + vc_max),
        max_m_min: vc_max,
    };
    let mut mesh = stock.extract_stock_mesh_with_options(
        target_tridexel,
        SimMeshOptions::new(mode, false).with_vertex_op_idx(true),
    );
    evaluate_mesh_surface_finish(
        &mut mesh,
        stock.rotary_spec(),
        timeline,
        operation_profiles,
        material,
        None,
        max_seg_idx,
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use chip_cam::{MotionRole, ToolpathBuilder};
    use chip_math::{Aabb3, DVec3};
    use chip_stock::{
        Axis3, CylindricalStock, HeightfieldStock, RadialCutterProfile, RotaryStockSpec,
        SimResolution, StockShapeSpec, StockVerifyTolerances, SweepChord,
    };
    use chip_tools::{CutterGeometry, Tool, ToolId};

    use crate::{
        timeline::{MachineKinematicsConfig, SimOperationInput, SimulationTimeline},
        verify_common::push_segment_sweep_chords,
    };

    use super::*;

    fn make_ball_tool(diameter_mm: f64) -> Tool {
        Tool {
            id: ToolId("t_ball".to_string()),
            tool_number: 1,
            length_offset_number: 1,
            diameter_offset_number: 1,
            name: format!("Ball Ø{diameter_mm}"),
            vendor: None,
            product_id: None,
            native_unit: chip_math::DisplayUnit::Millimeter,
            spindle_direction: chip_tools::SpindleDirection::Cw,
            default_coolant: chip_tools::CoolantMode::Mist,
            stickout_length_mm: 30.0,
            geometry: CutterGeometry::BallEndmill {
                diameter_mm,
                flute_length_mm: 20.0,
                overall_length_mm: 60.0,
                shank_diameter_mm: diameter_mm,
                flutes: 2,
            },
            presets: Vec::new(),
        }
    }

    #[test]
    fn ball_nose_flat_vs_steep_surface_flags_center_tip_rubbing_and_colors_heatmap() {
        let material = default_surface_finish_material();
        let tool = make_ball_tool(6.0);
        let mut b = ToolpathBuilder::new("op_ball");
        b.rapid_to(DVec3::new(2.0, 4.0, 5.0));
        b.linear_to(DVec3::new(2.0, 4.0, -2.0), 400.0, MotionRole::Plunge);
        for row in 0..8 {
            let y = 4.0 + (row as f64) * 1.0;
            b.linear_to(DVec3::new(2.0, y, -2.0), 1200.0, MotionRole::FinishCut);
            b.linear_to(DVec3::new(18.0, y, -2.0), 1200.0, MotionRole::FinishCut);
        }
        let tp = b.finish();

        let op_in = [SimOperationInput {
            op_id: "op_ball",
            op_name: "Ball Finish",
            tool: &tool,
            fallback_spindle_rpm: 12_000.0,
            intentional_edge_break_mm: 0.0,
            toolpath: &tp,
            source_provenance: None,
        }];
        let timeline =
            SimulationTimeline::from_operations(&op_in, MachineKinematicsConfig::default());
        let profiles = vec![SweepToolSpec {
            profile: RadialCutterProfile::from_tool(&tool),
            is_flat_endmill: false,
        }];

        let mut hf = HeightfieldStock::from_stock_spec(
            &StockShapeSpec::Box {
                aabb_wcs: Aabb3::new(DVec3::new(0.0, 0.0, -10.0), DVec3::new(20.0, 20.0, 0.0)),
            },
            SimResolution::Standard,
        )
        .unwrap();
        let mut chords: Vec<SweepChord> = Vec::new();
        for span in &timeline.motion_spans {
            push_segment_sweep_chords(
                &span.segment,
                span.op_idx as u32,
                span.op_idx,
                StockVerifyTolerances::default(),
                &mut chords,
            );
        }
        hf.sweep_chords(&chords, &profiles, false);

        let stock = SimulatedStock::Heightfield(hf);
        let (vc_min, vc_max) = material.recommended_sfm_range_m_min;
        let speed_mode = SimStockColorMode::CuttingSpeedHeatmap {
            min_m_min: vc_min,
            target_m_min: 0.5 * (vc_min + vc_max),
            max_m_min: vc_max,
        };
        let mut mesh =
            stock.extract_stock_mesh_with_options(None, SimMeshOptions::new(speed_mode, false));
        let report = evaluate_mesh_surface_finish(
            &mut mesh,
            None,
            &timeline,
            &profiles,
            &material,
            Some(speed_mode),
            None,
        );

        assert!(report.analyzed_vertex_count > 100);
        assert!(
            report.min_vc_m_min <= 1.0,
            "flat center-tip contact should approach 0 m/min, got {}",
            report.min_vc_m_min
        );
        assert!(
            report.rubbing_area_pct > 25.0,
            "flat ball-nose floor should flag rubbing, got {}%",
            report.rubbing_area_pct
        );
        assert!(
            report.median_estimated_cusp_um.is_finite() && report.median_estimated_cusp_um > 0.0
        );
        assert!((0.0..=1.0).contains(&report.estimated_finish_score));
        assert_eq!(report.per_operation.len(), 1);
        assert_eq!(report.per_operation[0].op_id, "op_ball");
    }

    #[test]
    fn rotary_4axis_post_pass_computes_combined_linear_and_rotary_velocity() {
        let material = default_surface_finish_material();
        let tool = make_ball_tool(6.0);
        let rot = RotaryStockSpec {
            axis: Axis3::X,
            direction_sign: 1.0,
            axis_letter: 'A',
            center_wcs: DVec3::ZERO,
            stock_u_min: -15.0,
            stock_u_max: 15.0,
            stock_outer_radius_mm: 15.0,
            chuck_u_min: -35.0,
            chuck_u_max: -15.0,
            chuck_radius_mm: 25.0,
        };
        let mut cyl = CylindricalStock::from_stock_spec(
            &StockShapeSpec::Cylinder {
                axis: Axis3::X,
                center_wcs: DVec3::ZERO,
                radius_mm: 15.0,
                min_axial_mm: -15.0,
                max_axial_mm: 15.0,
                aabb_wcs: Aabb3::new(
                    DVec3::new(-15.0, -15.0, -15.0),
                    DVec3::new(15.0, 15.0, 15.0),
                ),
            },
            rot,
            SimResolution::Standard,
        )
        .unwrap();

        let mut b = ToolpathBuilder::new("op_rot");
        b.rotary_rapid_to(DVec3::new(-10.0, 0.0, 18.0), 0.0);
        b.rotary_linear_to(
            DVec3::new(-10.0, 0.0, 12.0),
            0.0,
            300.0,
            12.0,
            MotionRole::Plunge,
        );
        // Simultaneous helical rotary cut around 360° with an explicit feed spike segment
        for i in 1..=18 {
            let deg = (i as f64) * 20.0;
            let x = -10.0 + (i as f64) * 1.0;
            let feed = if i == 9 { 1800.0 } else { 800.0 };
            b.rotary_linear_to(
                DVec3::new(x, 0.0, 12.0),
                deg,
                feed,
                12.0,
                MotionRole::FinishCut,
            );
        }
        let tp = b.finish();

        let op_in = [SimOperationInput {
            op_id: "op_rot",
            op_name: "Rotary 4-Axis Finish",
            tool: &tool,
            fallback_spindle_rpm: 12_000.0,
            intentional_edge_break_mm: 0.0,
            toolpath: &tp,
            source_provenance: None,
        }];
        let timeline =
            SimulationTimeline::from_operations(&op_in, MachineKinematicsConfig::default());
        let profiles = vec![SweepToolSpec {
            profile: RadialCutterProfile::from_tool(&tool),
            is_flat_endmill: false,
        }];
        let mut chords = Vec::new();
        for span in &timeline.motion_spans {
            push_segment_sweep_chords(
                &span.segment,
                span.op_idx as u32,
                span.op_idx,
                StockVerifyTolerances::default(),
                &mut chords,
            );
        }
        cyl.sweep_chords(&chords, &profiles, false);

        let stock = SimulatedStock::Cylindrical(cyl);
        let report =
            evaluate_stock_surface_finish(&stock, None, &timeline, &profiles, &material, None);
        assert!(report.analyzed_vertex_count > 50);
        assert!(report.median_surface_feed_mm_min > 50.0);
        assert!(report.max_surface_feed_mm_min > report.min_surface_feed_mm_min);
        assert!(
            report.dwell_area_pct.is_finite() && (0.0..=100.0).contains(&report.dwell_area_pct)
        );
        assert!(
            report.speed_spike_area_pct.is_finite()
                && (0.0..=100.0).contains(&report.speed_spike_area_pct)
        );
    }

    #[test]
    fn tapered_ball_surface_finish_distinguishes_sphere_tip_from_conical_flank() {
        let geom = CutterGeometry::TaperedBallEndmill {
            tip_diameter_mm: 1.0,
            taper_angle_deg: 5.0,
            flute_length_mm: 15.0,
            overall_length_mm: 50.0,
            shank_diameter_mm: 3.175,
            flutes: 2,
        };
        let env = chip_tools::AnalyticCutterEnvelope::from_geometry(&geom);
        let a = 5.0_f64.to_radians();
        let z_tan = 0.5 * (1.0 - a.sin());
        let r_tan = 0.5 * a.cos();

        // Below tangent height: spherical tip curvature radius (R = 0.5 mm)
        let r_below = tip_curvature_radius_for_shape(
            env.shape(),
            0.9,
            0.2,
            env.effective_contact_diameter_mm(0.9, 0.2),
            env.cutting_radius_mm(),
        );
        assert!(
            (r_below - 0.5).abs() < 1e-9,
            "expected R=0.5 below tangent, got {r_below}"
        );

        // Above tangent height (dz = 6.0 mm): exact conical flank contact radius
        let dz_flank = 6.0;
        let expected_r_flank = r_tan + (dz_flank - z_tan) * a.tan();
        let d_eff_flank = env.effective_contact_diameter_mm(0.1, dz_flank);
        let r_above = tip_curvature_radius_for_shape(
            env.shape(),
            0.1,
            dz_flank,
            d_eff_flank,
            env.cutting_radius_mm(),
        );
        assert!(
            (r_above - expected_r_flank).abs() < 1e-6,
            "expected flank contact radius {expected_r_flank:.6}, got {r_above:.6}"
        );
        assert!(
            r_above > 0.95,
            "tapered flank radius at dz=6mm should exceed 0.95mm (vs 0.5mm straight ball), got {r_above:.6}"
        );
        assert!(
            (d_eff_flank - 2.0 * expected_r_flank).abs() < 1e-6,
            "effective contact diameter on flank should be 2*r_flank"
        );
    }
}
