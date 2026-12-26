//! `Then` verification steps and pure `verify_*` helpers for `Pocket2D` and `2D Adaptive`
//! strategies, wall finishing, cavity entry modes, stepdown/retract policies, analytical
//! previous-tool rest machining, adaptive options, and invalid-input diagnostics
//! (`behavior/cam/pocket_2d_strategies.feature`).

use std::f64::consts::PI;

use chip_cam::{GeneratedToolpath, MotionRole, RestMachiningMode, SegmentMotion3D};
use chip_math::DVec2;

use crate::{
    context::OpTag,
    driver::{
        DriverRayProbeResult,
        p54_types::{StockCaliperProbe, StockCaliperReport, stock_ray_report_to_driver_probe},
    },
    registry::{StepError, StepRegistry},
    steps::{
        cam_2d::facing_and_pocket::verify_rest_cuts_restricted_to_corners,
        common::{cached_toolpath, is_cut_or_finish_motion},
        params::{CavityEntryMode, PocketAdaptiveOptionKind},
    },
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.then(
        "the open-channel pocket enters from free air outside raw stock and breaks past both open stock ends",
        then_open_channel_strategy_enters_free_air_and_breaks_ends,
    );
    reg.then(
        "simulated stock clears the open U-channel floor with zero leftover rim walls",
        then_simulated_stock_clears_u_channel_floor_without_rim_walls,
    );
    reg.then(
        "the zig-zag pocket orients its parallel roughing passes along its configured pass angle and cleans the perimeter",
        then_zig_zag_pocket_honors_angle_and_cleans_perimeter,
    );
    reg.then(
        "the wall-finished pocket emits a dedicated finishing pass with tangent lead-in, lead-out, and seam overlap",
        then_wall_finished_pocket_emits_leads_and_overlap,
    );
    reg.then(
        "the wall-finished pocket honors radial and axial stock-to-leave",
        then_wall_finished_pocket_honors_stock_to_leave,
    );
    reg.then(
        "the rough-only pocket omits the wall finishing pass and stays inside the pocket walls",
        then_rough_only_pocket_omits_wall_finish,
    );
    reg.then_param(
        "the enclosed 2D pocket generates its {entry:CavityEntryMode} entry strategy",
        then_cavity_entry_mode_verified,
    );
    reg.then(
        "the even-stepdown minimum-retract pocket divides cut depth into equal levels and links at retract height",
        then_even_stepdown_minimum_retract_verified,
    );
    reg.then(
        "the uneven-stepdown full-clearance pocket steps by maximum stepdown with a final remainder level and retracts to full clearance between regions",
        then_uneven_stepdown_full_clearance_verified,
    );
    reg.then(
        "the analytical previous-tool 2D rest pocket machines only tight corners unreachable by the larger reference cutter without an upstream operation",
        then_analytical_previous_tool_rest_verified,
    );
    reg.then_param(
        "the 2D Adaptive operation honors its {option:PocketAdaptiveOptionKind} configuration",
        then_adaptive_option_verified,
    );
}

// ── Scenario 1: Open-Channel U-Bracket ───────────────────────────────────────────────────────────

/// Verifies an open-channel pocket toolpath enters from free air outside raw stock XY extents,
/// breaks past both open Y stock ends by at least `tool_r`, and stays clear of both raised X walls.
pub fn verify_open_channel_free_air_and_breakout(
    tp: &GeneratedToolpath,
    stock_hx: f64,
    stock_hy: f64,
    channel_half_x: f64,
    tool_r: f64,
    label: &str,
) -> Result<(), StepError> {
    let mut first_descent_xy: Option<DVec2> = None;
    let mut min_cut_y = f64::INFINITY;
    let mut max_cut_y = f64::NEG_INFINITY;
    let mut cut_count = 0usize;
    let max_wall_x = channel_half_x - tool_r + 0.15;

    for seg in &tp.segments_wcs {
        if first_descent_xy.is_none()
            && matches!(
                seg.motion,
                SegmentMotion3D::Linear {
                    role: MotionRole::Plunge | MotionRole::Ramp,
                    ..
                } | SegmentMotion3D::Arc {
                    role: MotionRole::Ramp,
                    ..
                }
            )
            && seg.end_wcs.z < -0.5
        {
            first_descent_xy = Some(DVec2::new(seg.start_wcs.x, seg.start_wcs.y));
        }

        if is_cut_or_finish_motion(seg) {
            cut_count += 1;
            for pt in [seg.start_wcs, seg.sample_point(0.5), seg.end_wcs] {
                min_cut_y = min_cut_y.min(pt.y);
                max_cut_y = max_cut_y.max(pt.y);
                if pt.x.abs() > max_wall_x {
                    return Err(StepError::Assertion(format!(
                        "{label}: cutting move at ({:.2}, {:.2}) gouged raised U-channel wall (limit ±{max_wall_x:.2})",
                        pt.x, pt.y
                    )));
                }
            }
        }
    }

    if cut_count == 0 {
        return Err(StepError::Assertion(format!(
            "{label}: open-channel toolpath produced zero cutting segments"
        )));
    }
    let entry = first_descent_xy.ok_or_else(|| {
        StepError::Assertion(format!(
            "{label}: open-channel toolpath had no Z entry move reaching cut depth"
        ))
    })?;
    if entry.x.abs() < stock_hx - 0.1 && entry.y.abs() < stock_hy - 0.1 {
        return Err(StepError::Assertion(format!(
            "{label}: first descent at ({:.2}, {:.2}) fell inside raw stock ±({stock_hx:.2}, {stock_hy:.2}) instead of free air",
            entry.x, entry.y
        )));
    }

    let req_breakout_y = stock_hy + tool_r - 0.15;
    if min_cut_y > -req_breakout_y || max_cut_y < req_breakout_y {
        return Err(StepError::Assertion(format!(
            "{label}: cutting Y span [{min_cut_y:.2}, {max_cut_y:.2}] did not break past both open stock ends ±{req_breakout_y:.2} (stock_hy={stock_hy:.2}, tool_r={tool_r:.2})"
        )));
    }
    Ok(())
}

/// Verifies ray probes on simulated U-channel stock show full floor clearing across open ends
/// (zero leftover rim walls) while preserving both raised vertical side walls.
pub fn verify_u_channel_simulated_stock_probes(
    probes: &[DriverRayProbeResult],
    floor_z_wcs: f64,
) -> Result<(), StepError> {
    if probes.len() < 11 {
        return Err(StepError::Assertion(format!(
            "expected at least 11 U-channel stock ray probes, got {}",
            probes.len()
        )));
    }
    for (idx, probe) in probes.iter().take(9).enumerate() {
        let top_z = probe_max_z(probe).ok_or_else(|| {
            StepError::Assertion(format!(
                "U-channel floor/open-end probe #{idx} at ({:.2}, {:.2}) missed solid base stock completely",
                probe.origin_wcs[0], probe.origin_wcs[1]
            ))
        })?;
        if top_z > floor_z_wcs + 0.25 {
            return Err(StepError::Assertion(format!(
                "U-channel floor/open-end probe #{idx} at ({:.2}, {:.2}) left uncut rim material at Z={top_z:.3} mm (expected <= {:.3} mm)",
                probe.origin_wcs[0],
                probe.origin_wcs[1],
                floor_z_wcs + 0.25
            )));
        }
    }
    for (idx, probe) in probes.iter().skip(9).take(2).enumerate() {
        let top_z = probe_max_z(probe).ok_or_else(|| {
            StepError::Assertion(format!(
                "U-channel raised side-wall probe #{idx} missed solid wall stock"
            ))
        })?;
        if top_z < -0.25 {
            return Err(StepError::Assertion(format!(
                "U-channel raised side-wall probe #{idx} at ({:.2}, {:.2}) was over-cut to Z={top_z:.3} mm (expected >= -0.25 mm)",
                probe.origin_wcs[0], probe.origin_wcs[1]
            )));
        }
    }
    Ok(())
}

fn then_open_channel_strategy_enters_free_air_and_breaks_ends(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let mut found = false;
    for (tag, label) in [
        (OpTag::OpenChannelContour, "open-channel-contour-parallel"),
        (OpTag::OpenChannelZigZag, "open-channel-zig-zag"),
        (OpTag::OpenChannelAdaptive, "open-channel-adaptive"),
    ] {
        let Ok((setup_idx, op_idx)) = world.cursor.op_by_tag(tag) else {
            continue;
        };
        found = true;
        let params = world.cursor.op_params_by_tag(tag)?;
        let stock_half = params
            .stock_half_xy_mm
            .ok_or_else(|| StepError::MissingState(format!("{label}: stock_half_xy_mm")))?;
        let region_size = params
            .region_size_xy_mm
            .ok_or_else(|| StepError::MissingState(format!("{label}: region_size_xy_mm")))?;
        let tool_r = params
            .tool_radius_mm
            .ok_or_else(|| StepError::MissingState(format!("{label}: tool_radius_mm")))?;
        let tp = cached_toolpath(world, setup_idx, op_idx, label)?;
        verify_open_channel_free_air_and_breakout(
            &tp,
            stock_half.x,
            stock_half.y,
            0.5 * region_size.x,
            tool_r,
            label,
        )?;
    }
    if !found {
        return Err(StepError::MissingState(
            "open-channel pocket operation tag".to_string(),
        ));
    }
    Ok(())
}

fn then_simulated_stock_clears_u_channel_floor_without_rim_walls(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let features = world.cursor.require_model_features()?.clone();
    let [outer_half_x, channel_half_x, ly, _floor_z, total_z] = features
        .u_channel_spec
        .ok_or_else(|| StepError::MissingState("ModelFeatures.u_channel_spec".to_string()))?;
    let wall_t = outer_half_x - channel_half_x;
    let params = [
        OpTag::OpenChannelContour,
        OpTag::OpenChannelZigZag,
        OpTag::OpenChannelAdaptive,
    ]
    .into_iter()
    .find_map(|tag| world.cursor.op_params_by_tag(tag).ok().cloned())
    .ok_or_else(|| StepError::MissingState("open-channel op params".to_string()))?;
    let wall_h = params
        .pocket_depth_mm
        .ok_or_else(|| StepError::MissingState("open-channel pocket_depth_mm".to_string()))?;
    let stock_hy = params
        .stock_half_xy_mm
        .ok_or_else(|| StepError::MissingState("open-channel stock_half_xy_mm".to_string()))?
        .y;
    let tool_r = params
        .tool_radius_mm
        .ok_or_else(|| StepError::MissingState("open-channel tool_radius_mm".to_string()))?;

    let half_ly = 0.5 * ly;
    let stock_margin_y = (stock_hy - half_ly).max(1.0);
    let open_y = half_ly + 0.5 * stock_margin_y;
    let inner_x = (channel_half_x - tool_r - 1.0).max(2.0);
    let wall_cx = outer_half_x - 0.5 * wall_t;
    let z_origin = -(total_z + 5.0);
    let ray_origins = [
        [0.0, -open_y, z_origin],
        [0.0, -half_ly, z_origin],
        [0.0, 0.0, z_origin],
        [0.0, half_ly, z_origin],
        [0.0, open_y, z_origin],
        [-inner_x, -open_y, z_origin],
        [inner_x, -open_y, z_origin],
        [-inner_x, open_y, z_origin],
        [inner_x, open_y, z_origin],
        [-wall_cx, 0.0, z_origin],
        [wall_cx, 0.0, z_origin],
    ];

    let setup_idx = world.active_setup_idx;
    let mut probes = Vec::with_capacity(ray_origins.len());
    for origin_wcs in ray_origins {
        let rep = world
            .query_with_driver(|drv, env| {
                drv.probe_simulated_stock(
                    env,
                    setup_idx,
                    StockCaliperProbe::Ray {
                        origin_wcs,
                        dir_wcs: [0.0, 0.0, 1.0],
                    },
                )
            })?
            .map_err(|e| {
                StepError::Assertion(format!("U-channel stock caliper ray failed: {e}"))
            })?;
        let StockCaliperReport::Ray(ray) = rep else {
            return Err(StepError::Assertion(
                "expected StockCaliperReport::Ray".into(),
            ));
        };
        probes.push(stock_ray_report_to_driver_probe(&ray));
    }
    verify_u_channel_simulated_stock_probes(&probes, -wall_h)
}

// ── Scenario 2: Zig-Zag Raster Angles & Perimeter Cleanup ────────────────────────────────────────

/// Verifies a zig-zag pocket toolpath emits parallel roughing segments oriented along
/// `expected_angle_deg` (within `2.5°` modulo `180°`) and cleans all 4 eroded pocket walls.
pub fn verify_zigzag_angle_and_perimeter(
    tp: &GeneratedToolpath,
    pocket_w: f64,
    pocket_h: f64,
    tool_r: f64,
    expected_angle_deg: f64,
    label: &str,
) -> Result<(), StepError> {
    let lim_x = 0.5 * pocket_w - tool_r;
    let lim_y = 0.5 * pocket_h - tool_r;
    let target_rad = expected_angle_deg.to_radians();
    let target_dir = DVec2::new(target_rad.cos(), target_rad.sin());
    let cos_tol = (2.5_f64).to_radians().cos();

    let mut aligned_raster_count = 0usize;
    let mut aligned_raster_len = 0.0_f64;
    let mut perimeter_sides_hit = [false; 4]; // [-X, +X, -Y, +Y]
    let mut cut_count = 0usize;

    for seg in &tp.segments_wcs {
        if !is_cut_or_finish_motion(seg) {
            continue;
        }
        cut_count += 1;
        for pt in [seg.start_wcs, seg.sample_point(0.5), seg.end_wcs] {
            if pt.x.abs() > lim_x + 0.15 || pt.y.abs() > lim_y + 0.15 {
                return Err(StepError::Assertion(format!(
                    "{label}: cut point ({:.2}, {:.2}) exceeded eroded pocket bounds ±({lim_x:.2}, {lim_y:.2})",
                    pt.x, pt.y
                )));
            }
        }

        if let SegmentMotion3D::Linear { .. } = seg.motion {
            let d = DVec2::new(
                seg.end_wcs.x - seg.start_wcs.x,
                seg.end_wcs.y - seg.start_wcs.y,
            );
            let len = d.length();
            if len < 0.25 {
                continue;
            }
            let dir = d / len;
            let on_neg_x =
                (seg.start_wcs.x + lim_x).abs() < 0.12 && (seg.end_wcs.x + lim_x).abs() < 0.12;
            let on_pos_x =
                (seg.start_wcs.x - lim_x).abs() < 0.12 && (seg.end_wcs.x - lim_x).abs() < 0.12;
            let on_neg_y =
                (seg.start_wcs.y + lim_y).abs() < 0.12 && (seg.end_wcs.y + lim_y).abs() < 0.12;
            let on_pos_y =
                (seg.start_wcs.y - lim_y).abs() < 0.12 && (seg.end_wcs.y - lim_y).abs() < 0.12;

            if on_neg_x && len > 2.0 {
                perimeter_sides_hit[0] = true;
            }
            if on_pos_x && len > 2.0 {
                perimeter_sides_hit[1] = true;
            }
            if on_neg_y && len > 2.0 {
                perimeter_sides_hit[2] = true;
            }
            if on_pos_y && len > 2.0 {
                perimeter_sides_hit[3] = true;
            }

            let is_perimeter = on_neg_x || on_pos_x || on_neg_y || on_pos_y;
            if !is_perimeter && len >= 2.5 && dir.dot(target_dir).abs() >= cos_tol {
                aligned_raster_count += 1;
                aligned_raster_len += len;
            }
        }
    }

    if cut_count == 0 {
        return Err(StepError::Assertion(format!(
            "{label}: zig-zag pocket produced zero cutting segments"
        )));
    }
    if aligned_raster_count < 3 || aligned_raster_len < 15.0 {
        return Err(StepError::Assertion(format!(
            "{label}: expected >= 3 interior raster segments along {expected_angle_deg:.1}° (len >= 15 mm), got {aligned_raster_count} segments ({aligned_raster_len:.2} mm)"
        )));
    }
    if !perimeter_sides_hit.iter().all(|&h| h) {
        return Err(StepError::Assertion(format!(
            "{label}: zig-zag perimeter cleanup missed one or more eroded walls [-X,+X,-Y,+Y] = {perimeter_sides_hit:?}"
        )));
    }
    Ok(())
}

fn then_zig_zag_pocket_honors_angle_and_cleans_perimeter(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let mut found = false;
    for (tag, label) in [
        (OpTag::ZigZagAxisAligned, "zig-zag-axis-aligned-pocket"),
        (OpTag::ZigZagAngled, "zig-zag-angled-pocket"),
    ] {
        let Ok((setup_idx, op_idx)) = world.cursor.op_by_tag(tag) else {
            continue;
        };
        found = true;
        let params = world.cursor.op_params_by_tag(tag)?;
        let size = params
            .region_size_xy_mm
            .ok_or_else(|| StepError::MissingState(format!("{label}: region_size_xy_mm")))?;
        let tool_r = params
            .tool_radius_mm
            .ok_or_else(|| StepError::MissingState(format!("{label}: tool_radius_mm")))?;
        let angle = params
            .pass_angle_deg
            .ok_or_else(|| StepError::MissingState(format!("{label}: pass_angle_deg")))?;
        let tp = cached_toolpath(world, setup_idx, op_idx, label)?;
        verify_zigzag_angle_and_perimeter(&tp, size.x, size.y, tool_r, angle, label)?;
    }
    if !found {
        return Err(StepError::MissingState(
            "zig-zag pocket operation tag".to_string(),
        ));
    }
    Ok(())
}

// ── Scenario 3: Wall-Finish Tangent Leads, Seam Overlap, & Stock-to-Leave ────────────────────────

/// Specification for [`verify_wall_finish_leads_overlap_and_allowance`].
#[derive(Debug, Clone, Copy)]
pub struct WallFinishExpectation {
    pub pocket_w_mm: f64,
    pub pocket_h_mm: f64,
    pub pocket_depth_mm: f64,
    pub tool_r_mm: f64,
    pub radial_stl_mm: f64,
    pub axial_stl_mm: f64,
    pub finish_stepover_mm: f64,
    pub seam_overlap_mm: f64,
}

/// Verifies a wall-finished pocket emits `FinishCut` segments preceded by tangent `LeadIn` and
/// followed by `LeadOut`, extends closed finish length by `seam_overlap_mm`, and honors both
/// radial and axial stock-to-leave allowances.
struct WallFinishMetrics {
    rough_max_x: f64,
    rough_count: usize,
    finish_max_x: f64,
    finish_max_y: f64,
    finish_len: f64,
    finish_count: usize,
    min_cut_z: f64,
    has_finish_lead_in: bool,
    has_finish_lead_out: bool,
}

fn measure_wall_finish_metrics(tp: &GeneratedToolpath) -> WallFinishMetrics {
    let mut m = WallFinishMetrics {
        rough_max_x: 0.0,
        rough_count: 0,
        finish_max_x: 0.0,
        finish_max_y: 0.0,
        finish_len: 0.0,
        finish_count: 0,
        min_cut_z: f64::INFINITY,
        has_finish_lead_in: false,
        has_finish_lead_out: false,
    };
    for (idx, seg) in tp.segments_wcs.iter().enumerate() {
        let role = match seg.motion {
            SegmentMotion3D::Rapid => None,
            SegmentMotion3D::Linear { role, .. } | SegmentMotion3D::Arc { role, .. } => Some(role),
        };
        match role {
            Some(MotionRole::Cut) => {
                m.rough_count += 1;
                for pt in [seg.start_wcs, seg.sample_point(0.5), seg.end_wcs] {
                    m.rough_max_x = m.rough_max_x.max(pt.x.abs());
                    m.min_cut_z = m.min_cut_z.min(pt.z);
                }
            }
            Some(MotionRole::FinishCut) => {
                m.finish_count += 1;
                m.finish_len += seg.length_mm();
                for pt in [seg.start_wcs, seg.sample_point(0.5), seg.end_wcs] {
                    m.finish_max_x = m.finish_max_x.max(pt.x.abs());
                    m.finish_max_y = m.finish_max_y.max(pt.y.abs());
                    m.min_cut_z = m.min_cut_z.min(pt.z);
                }
                if idx > 0
                    && matches!(
                        tp.segments_wcs[idx - 1].motion,
                        SegmentMotion3D::Linear {
                            role: MotionRole::LeadIn,
                            ..
                        } | SegmentMotion3D::Arc {
                            role: MotionRole::LeadIn,
                            ..
                        }
                    )
                {
                    m.has_finish_lead_in = true;
                }
                if idx + 1 < tp.segments_wcs.len()
                    && matches!(
                        tp.segments_wcs[idx + 1].motion,
                        SegmentMotion3D::Linear {
                            role: MotionRole::LeadOut,
                            ..
                        } | SegmentMotion3D::Arc {
                            role: MotionRole::LeadOut,
                            ..
                        }
                    )
                {
                    m.has_finish_lead_out = true;
                }
            }
            _ => {}
        }
    }
    m
}

pub fn verify_wall_finish_leads_and_overlap(
    tp: &GeneratedToolpath,
    exp: WallFinishExpectation,
) -> Result<(), StepError> {
    let expected_fin_hx = 0.5 * exp.pocket_w_mm - (exp.tool_r_mm + exp.radial_stl_mm);
    let expected_fin_hy = 0.5 * exp.pocket_h_mm - (exp.tool_r_mm + exp.radial_stl_mm);
    let expected_fin_perim = 2.0 * (2.0 * expected_fin_hx + 2.0 * expected_fin_hy);
    let m = measure_wall_finish_metrics(tp);

    if m.rough_count == 0 || m.finish_count == 0 {
        return Err(StepError::Assertion(format!(
            "expected both roughing Cut ({}) and wall FinishCut ({}) segments",
            m.rough_count, m.finish_count
        )));
    }
    if !m.has_finish_lead_in || !m.has_finish_lead_out {
        return Err(StepError::Assertion(format!(
            "wall finish pass missing tangent lead moves (lead_in={}, lead_out={})",
            m.has_finish_lead_in, m.has_finish_lead_out
        )));
    }
    let expected_total_fin = expected_fin_perim + exp.seam_overlap_mm;
    if (m.finish_len - expected_total_fin).abs() > 0.5
        || m.finish_len <= expected_fin_perim + 0.5 * exp.seam_overlap_mm
    {
        return Err(StepError::Assertion(format!(
            "finish pass length {:.3} mm did not match perimeter ({expected_fin_perim:.3}) + seam_overlap ({:.3}) = {expected_total_fin:.3} mm",
            m.finish_len, exp.seam_overlap_mm
        )));
    }
    Ok(())
}

pub fn verify_wall_finish_stock_to_leave(
    tp: &GeneratedToolpath,
    exp: WallFinishExpectation,
) -> Result<(), StepError> {
    let expected_fin_hx = 0.5 * exp.pocket_w_mm - (exp.tool_r_mm + exp.radial_stl_mm);
    let expected_fin_hy = 0.5 * exp.pocket_h_mm - (exp.tool_r_mm + exp.radial_stl_mm);
    let expected_z = -(exp.pocket_depth_mm - exp.axial_stl_mm);
    let m = measure_wall_finish_metrics(tp);

    if (m.finish_max_x - expected_fin_hx).abs() > 0.15
        || (m.finish_max_y - expected_fin_hy).abs() > 0.15
    {
        return Err(StepError::Assertion(format!(
            "radial stock-to-leave not honored: finish max XY ({:.3}, {:.3}) != expected ({expected_fin_hx:.3}, {expected_fin_hy:.3})",
            m.finish_max_x, m.finish_max_y
        )));
    }
    if (m.min_cut_z - expected_z).abs() > 0.05 {
        return Err(StepError::Assertion(format!(
            "axial stock-to-leave not honored: min cut Z={:.3} != expected {expected_z:.3}",
            m.min_cut_z
        )));
    }
    if m.finish_max_x < m.rough_max_x + 0.5 * exp.finish_stepover_mm {
        return Err(StepError::Assertion(format!(
            "roughing max X ({:.3}) was not inset from finish max X ({:.3}) by finish_stepover ({:.3})",
            m.rough_max_x, m.finish_max_x, exp.finish_stepover_mm
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_wall_finish_leads_overlap_and_allowance(
    tp: &GeneratedToolpath,
    exp: WallFinishExpectation,
) -> Result<(), StepError> {
    verify_wall_finish_leads_and_overlap(tp, exp)?;
    verify_wall_finish_stock_to_leave(tp, exp)
}

/// Verifies a rough-only pocket emits zero `FinishCut` segments and stays within pocket walls.
pub fn verify_rough_only_pocket_omits_finish(
    tp: &GeneratedToolpath,
    pocket_w: f64,
    pocket_h: f64,
    tool_r: f64,
) -> Result<(), StepError> {
    let lim_x = 0.5 * pocket_w - tool_r + 0.15;
    let lim_y = 0.5 * pocket_h - tool_r + 0.15;
    let mut cut_count = 0usize;
    let mut finish_count = 0usize;

    for seg in &tp.segments_wcs {
        match seg.motion {
            SegmentMotion3D::Linear {
                role: MotionRole::FinishCut,
                ..
            }
            | SegmentMotion3D::Arc {
                role: MotionRole::FinishCut,
                ..
            } => {
                finish_count += 1;
            }
            SegmentMotion3D::Linear {
                role: MotionRole::Cut,
                ..
            }
            | SegmentMotion3D::Arc {
                role: MotionRole::Cut,
                ..
            } => {
                cut_count += 1;
                for pt in [seg.start_wcs, seg.sample_point(0.5), seg.end_wcs] {
                    if pt.x.abs() > lim_x || pt.y.abs() > lim_y {
                        return Err(StepError::Assertion(format!(
                            "rough-only pocket cut ({:.2}, {:.2}) exceeded pocket wall bounds ±({lim_x:.2}, {lim_y:.2})",
                            pt.x, pt.y
                        )));
                    }
                }
            }
            _ => {}
        }
    }

    if cut_count == 0 {
        return Err(StepError::Assertion(
            "rough-only pocket produced zero Cut segments".to_string(),
        ));
    }
    if finish_count > 0 {
        return Err(StepError::Assertion(format!(
            "rough-only pocket unexpectedly emitted {finish_count} FinishCut segments"
        )));
    }
    Ok(())
}

fn load_wall_finish_context(
    world: &BddWorld,
) -> Result<(std::sync::Arc<GeneratedToolpath>, WallFinishExpectation), StepError> {
    let (setup_idx, op_idx) = world.cursor.op_by_tag(OpTag::WallFinishPocket)?;
    let p = world.cursor.op_params_by_tag(OpTag::WallFinishPocket)?;
    let size = p
        .region_size_xy_mm
        .ok_or_else(|| StepError::MissingState("wall-finish region_size_xy_mm".to_string()))?;
    let tp = cached_toolpath(world, setup_idx, op_idx, "wall-finished pocket")?;
    let exp = WallFinishExpectation {
        pocket_w_mm: size.x,
        pocket_h_mm: size.y,
        pocket_depth_mm: p
            .pocket_depth_mm
            .ok_or_else(|| StepError::MissingState("pocket_depth_mm".to_string()))?,
        tool_r_mm: p
            .tool_radius_mm
            .ok_or_else(|| StepError::MissingState("tool_radius_mm".to_string()))?,
        radial_stl_mm: p
            .rough_stock_to_leave_mm
            .ok_or_else(|| StepError::MissingState("rough_stock_to_leave_mm".to_string()))?,
        axial_stl_mm: p
            .stock_to_leave_axial_mm
            .ok_or_else(|| StepError::MissingState("stock_to_leave_axial_mm".to_string()))?,
        finish_stepover_mm: p
            .finish_stepover_mm
            .ok_or_else(|| StepError::MissingState("finish_stepover_mm".to_string()))?,
        seam_overlap_mm: p
            .seam_overlap_mm
            .ok_or_else(|| StepError::MissingState("seam_overlap_mm".to_string()))?,
    };
    Ok((tp, exp))
}

fn then_wall_finished_pocket_emits_leads_and_overlap(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let (tp, exp) = load_wall_finish_context(world)?;
    verify_wall_finish_leads_and_overlap(&tp, exp)
}

fn then_wall_finished_pocket_honors_stock_to_leave(world: &mut BddWorld) -> Result<(), StepError> {
    let (tp, exp) = load_wall_finish_context(world)?;
    verify_wall_finish_stock_to_leave(&tp, exp)
}

fn then_rough_only_pocket_omits_wall_finish(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.op_by_tag(OpTag::RoughOnlyPocket)?;
    let p = world.cursor.op_params_by_tag(OpTag::RoughOnlyPocket)?;
    let size = p
        .region_size_xy_mm
        .ok_or_else(|| StepError::MissingState("rough-only region_size_xy_mm".to_string()))?;
    let tool_r = p
        .tool_radius_mm
        .ok_or_else(|| StepError::MissingState("rough-only tool_radius_mm".to_string()))?;
    let tp = cached_toolpath(world, setup_idx, op_idx, "rough-only pocket")?;
    verify_rough_only_pocket_omits_finish(&tp, size.x, size.y, tool_r)
}

// ── Scenario 4: Cavity Entry Modes & Narrow-Slot Helical Fallback ────────────────────────────────

/// Verifies `LinearRamp` entry emits descending linear `Ramp` segments and zero helical arc ramps.
pub fn verify_linear_ramp_entry(
    tp: &GeneratedToolpath,
    expect_fallback_warning: bool,
    label: &str,
) -> Result<(), StepError> {
    let mut linear_ramps = 0usize;
    let mut arc_ramps = 0usize;
    for seg in &tp.segments_wcs {
        let xy_len = DVec2::new(
            seg.end_wcs.x - seg.start_wcs.x,
            seg.end_wcs.y - seg.start_wcs.y,
        )
        .length();
        match seg.motion {
            SegmentMotion3D::Linear {
                role: MotionRole::Ramp,
                ..
            } if xy_len > 0.1 && seg.end_wcs.z < seg.start_wcs.z - 1e-4 => {
                linear_ramps += 1;
            }
            SegmentMotion3D::Arc {
                role: MotionRole::Ramp,
                ..
            } if seg.end_wcs.z < seg.start_wcs.z - 1e-4 => {
                arc_ramps += 1;
            }
            _ => {}
        }
    }
    if linear_ramps == 0 {
        return Err(StepError::Assertion(format!(
            "{label}: expected at least one descending linear Ramp segment, got 0"
        )));
    }
    if arc_ramps > 0 {
        return Err(StepError::Assertion(format!(
            "{label}: expected 0 helical arc Ramp segments, got {arc_ramps}"
        )));
    }
    if expect_fallback_warning {
        let has_warn = tp.warnings.iter().any(|w| {
            let l = w.to_ascii_lowercase();
            l.contains("narrower than min helix diameter") || l.contains("linear profile ramp")
        });
        if !has_warn {
            return Err(StepError::Assertion(format!(
                "{label}: expected narrow-slot helical fallback warning, got {:?}",
                tp.warnings
            )));
        }
    } else if !tp.warnings.is_empty() {
        return Err(StepError::Assertion(format!(
            "{label}: unexpected warnings on linear ramp entry: {:?}",
            tp.warnings
        )));
    }
    Ok(())
}

/// Verifies `DirectPlunge` entry descends vertically to `z_cut` with zero `Ramp` segments.
pub fn verify_direct_plunge_entry(tp: &GeneratedToolpath, z_cut: f64) -> Result<(), StepError> {
    let mut plunges_to_cut = 0usize;
    let mut ramp_count = 0usize;
    for seg in &tp.segments_wcs {
        let xy_len = DVec2::new(
            seg.end_wcs.x - seg.start_wcs.x,
            seg.end_wcs.y - seg.start_wcs.y,
        )
        .length();
        match seg.motion {
            SegmentMotion3D::Linear {
                role: MotionRole::Plunge,
                ..
            } if xy_len < 1e-4
                && seg.end_wcs.z < seg.start_wcs.z - 0.1
                && (seg.end_wcs.z - z_cut).abs() < 0.05 =>
            {
                plunges_to_cut += 1;
            }
            SegmentMotion3D::Linear {
                role: MotionRole::Ramp,
                ..
            }
            | SegmentMotion3D::Arc {
                role: MotionRole::Ramp,
                ..
            } => {
                ramp_count += 1;
            }
            _ => {}
        }
    }
    if plunges_to_cut == 0 {
        return Err(StepError::Assertion(format!(
            "direct-plunge entry produced zero vertical Plunge segments reaching Z={z_cut:.3}"
        )));
    }
    if ramp_count > 0 {
        return Err(StepError::Assertion(format!(
            "direct-plunge entry unexpectedly emitted {ramp_count} Ramp segments"
        )));
    }
    Ok(())
}

/// Verifies `PreDrilled` entry plunges vertically at `pilot_xy` to `z_cut` and leads into the cut.
pub fn verify_pre_drilled_pilot_entry(
    tp: &GeneratedToolpath,
    pilot_xy: DVec2,
    z_cut: f64,
) -> Result<(), StepError> {
    let mut matched_pilot_plunge = false;
    let mut has_lead_in = false;
    let mut ramp_count = 0usize;

    for seg in &tp.segments_wcs {
        let xy_len = DVec2::new(
            seg.end_wcs.x - seg.start_wcs.x,
            seg.end_wcs.y - seg.start_wcs.y,
        )
        .length();
        match seg.motion {
            SegmentMotion3D::Linear {
                role: MotionRole::Plunge,
                ..
            } if xy_len < 1e-4 && (seg.end_wcs.z - z_cut).abs() < 0.05 => {
                let p = DVec2::new(seg.end_wcs.x, seg.end_wcs.y);
                if p.distance(pilot_xy) < 0.05 {
                    matched_pilot_plunge = true;
                }
            }
            SegmentMotion3D::Linear {
                role: MotionRole::LeadIn,
                ..
            }
            | SegmentMotion3D::Arc {
                role: MotionRole::LeadIn,
                ..
            } => {
                has_lead_in = true;
            }
            SegmentMotion3D::Linear {
                role: MotionRole::Ramp,
                ..
            }
            | SegmentMotion3D::Arc {
                role: MotionRole::Ramp,
                ..
            } => {
                ramp_count += 1;
            }
            _ => {}
        }
    }

    if !matched_pilot_plunge {
        return Err(StepError::Assertion(format!(
            "pre-drilled entry did not plunge vertically at pilot ({:.2}, {:.2}) to Z={z_cut:.3}",
            pilot_xy.x, pilot_xy.y
        )));
    }
    if !has_lead_in {
        return Err(StepError::Assertion(
            "pre-drilled entry missing LeadIn transition from pilot point into pocket pass"
                .to_string(),
        ));
    }
    if ramp_count > 0 {
        return Err(StepError::Assertion(format!(
            "pre-drilled entry unexpectedly emitted {ramp_count} Ramp segments"
        )));
    }
    Ok(())
}

fn then_cavity_entry_mode_verified(
    world: &mut BddWorld,
    entry: CavityEntryMode,
) -> Result<(), StepError> {
    match entry {
        CavityEntryMode::LinearRamp => {
            let (s_lin, o_lin) = world.cursor.op_by_tag(OpTag::EntryLinearRamp)?;
            let tp_lin = cached_toolpath(world, s_lin, o_lin, "linear-ramp")?;
            verify_linear_ramp_entry(&tp_lin, false, "linear-ramp")
        }
        CavityEntryMode::DirectPlunge => {
            let (s_plg, o_plg) = world.cursor.op_by_tag(OpTag::EntryDirectPlunge)?;
            let depth_plg = world
                .cursor
                .op_params_by_tag(OpTag::EntryDirectPlunge)?
                .pocket_depth_mm
                .ok_or_else(|| {
                    StepError::MissingState("direct-plunge pocket_depth_mm".to_string())
                })?;
            let tp_plg = cached_toolpath(world, s_plg, o_plg, "direct-plunge")?;
            verify_direct_plunge_entry(&tp_plg, -depth_plg)
        }
        CavityEntryMode::PreDrilled => {
            let (s_pre, o_pre) = world.cursor.op_by_tag(OpTag::EntryPreDrilled)?;
            let p_pre = world.cursor.op_params_by_tag(OpTag::EntryPreDrilled)?;
            let pilot_xy = p_pre
                .pilot_xy_mm
                .ok_or_else(|| StepError::MissingState("pre-drilled pilot_xy_mm".to_string()))?;
            let depth_pre = p_pre.pocket_depth_mm.ok_or_else(|| {
                StepError::MissingState("pre-drilled pocket_depth_mm".to_string())
            })?;
            let tp_pre = cached_toolpath(world, s_pre, o_pre, "pre-drilled")?;
            verify_pre_drilled_pilot_entry(&tp_pre, pilot_xy, -depth_pre)
        }
        CavityEntryMode::NarrowSlotHelicalFallback => {
            let (s_nar, o_nar) = world.cursor.op_by_tag(OpTag::EntryNarrowSlotFallback)?;
            let tp_nar = cached_toolpath(world, s_nar, o_nar, "narrow-slot-helical-fallback")?;
            verify_linear_ramp_entry(&tp_nar, true, "narrow-slot-helical-fallback")
        }
    }
}

/// Shared warning verifier invoked by `Then toolpath generation emits a diagnostic warning`.
pub(crate) fn then_narrow_slot_helical_fallback_warns(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let (s_nar, o_nar) = world.cursor.op_by_tag(OpTag::EntryNarrowSlotFallback)?;
    let tp = cached_toolpath(world, s_nar, o_nar, "narrow-slot-helical-fallback")?;
    verify_linear_ramp_entry(&tp, true, "narrow-slot-helical-fallback")
}

// ── Scenario 5: Multi-Depth Stepdowns & Retract Policies ─────────────────────────────────────────

/// Verifies even-stepdown equal Z increments and `MinimumRetract` linking at `retract_z`.
pub fn verify_even_stepdown_minimum_retract(
    tp: &GeneratedToolpath,
    total_depth_mm: f64,
    expected_levels: usize,
    retract_z_wcs: f64,
    clearance_z_wcs: f64,
) -> Result<(), StepError> {
    let levels = collect_cut_z_levels_desc(tp);
    if levels.len() != expected_levels {
        return Err(StepError::Assertion(format!(
            "even-stepdown expected {expected_levels} Z levels, got {} ({levels:?})",
            levels.len()
        )));
    }
    let expected_step = total_depth_mm / (expected_levels as f64);
    let mut prev_z = 0.0_f64;
    for (idx, &z) in levels.iter().enumerate() {
        let step = prev_z - z;
        if (step - expected_step).abs() > 0.03 {
            return Err(StepError::Assertion(format!(
                "even-stepdown level #{idx} step={step:.3} mm != equal increment {expected_step:.3} mm (levels={levels:?})"
            )));
        }
        prev_z = z;
    }

    let linking_z = collect_inter_cut_horizontal_rapid_zs(tp);
    if linking_z.is_empty() {
        return Err(StepError::Assertion(
            "even-stepdown minimum-retract pocket had zero inter-region rapid linking moves"
                .to_string(),
        ));
    }
    for &z in &linking_z {
        if (z - retract_z_wcs).abs() > 0.05 || z >= clearance_z_wcs - 1.0 {
            return Err(StepError::Assertion(format!(
                "MinimumRetract linked at Z={z:.3} mm instead of retract height {retract_z_wcs:.3} mm (clearance={clearance_z_wcs:.3} mm)"
            )));
        }
    }
    Ok(())
}

/// Verifies uneven-stepdown full `max_stepdown` levels with smaller final remainder and
/// `FullClearance` linking at `clearance_z`.
pub fn verify_uneven_stepdown_full_clearance(
    tp: &GeneratedToolpath,
    max_stepdown_mm: f64,
    expected_remainder_mm: f64,
    expected_levels: usize,
    retract_z_wcs: f64,
    clearance_z_wcs: f64,
) -> Result<(), StepError> {
    let levels = collect_cut_z_levels_desc(tp);
    if levels.len() != expected_levels {
        return Err(StepError::Assertion(format!(
            "uneven-stepdown expected {expected_levels} Z levels, got {} ({levels:?})",
            levels.len()
        )));
    }
    let mut prev_z = 0.0_f64;
    for (idx, &z) in levels.iter().enumerate() {
        let step = prev_z - z;
        if idx + 1 < expected_levels {
            if (step - max_stepdown_mm).abs() > 0.03 {
                return Err(StepError::Assertion(format!(
                    "uneven-stepdown level #{idx} step={step:.3} mm != max_stepdown {max_stepdown_mm:.3} mm (levels={levels:?})"
                )));
            }
        } else if (step - expected_remainder_mm).abs() > 0.03 || step >= max_stepdown_mm - 0.1 {
            return Err(StepError::Assertion(format!(
                "uneven-stepdown final remainder step={step:.3} mm != expected {expected_remainder_mm:.3} mm (< max_stepdown {max_stepdown_mm:.3} mm)"
            )));
        }
        prev_z = z;
    }

    let linking_z = collect_inter_cut_horizontal_rapid_zs(tp);
    if linking_z.is_empty() {
        return Err(StepError::Assertion(
            "uneven-stepdown full-clearance pocket had zero inter-region rapid linking moves"
                .to_string(),
        ));
    }
    for &z in &linking_z {
        if (z - clearance_z_wcs).abs() > 0.05 || z <= retract_z_wcs + 1.0 {
            return Err(StepError::Assertion(format!(
                "FullClearance linked at Z={z:.3} mm instead of full clearance {clearance_z_wcs:.3} mm (retract={retract_z_wcs:.3} mm)"
            )));
        }
    }
    Ok(())
}

fn then_even_stepdown_minimum_retract_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.op_by_tag(OpTag::EvenStepdownMinRetract)?;
    let p = world
        .cursor
        .op_params_by_tag(OpTag::EvenStepdownMinRetract)?;
    let tp = cached_toolpath(world, setup_idx, op_idx, "even-stepdown")?;
    verify_even_stepdown_minimum_retract(
        &tp,
        p.pocket_depth_mm
            .ok_or_else(|| StepError::MissingState("pocket_depth_mm".to_string()))?,
        p.expected_level_count
            .ok_or_else(|| StepError::MissingState("expected_level_count".to_string()))?,
        p.retract_z_wcs
            .ok_or_else(|| StepError::MissingState("retract_z_wcs".to_string()))?,
        p.clearance_z_wcs
            .ok_or_else(|| StepError::MissingState("clearance_z_wcs".to_string()))?,
    )
}

fn then_uneven_stepdown_full_clearance_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.op_by_tag(OpTag::UnevenStepdownFullClearance)?;
    let p = world
        .cursor
        .op_params_by_tag(OpTag::UnevenStepdownFullClearance)?;
    let tp = cached_toolpath(world, setup_idx, op_idx, "uneven-stepdown")?;
    verify_uneven_stepdown_full_clearance(
        &tp,
        p.max_stepdown_mm
            .ok_or_else(|| StepError::MissingState("max_stepdown_mm".to_string()))?,
        p.remainder_stepdown_mm
            .ok_or_else(|| StepError::MissingState("remainder_stepdown_mm".to_string()))?,
        p.expected_level_count
            .ok_or_else(|| StepError::MissingState("expected_level_count".to_string()))?,
        p.retract_z_wcs
            .ok_or_else(|| StepError::MissingState("retract_z_wcs".to_string()))?,
        p.clearance_z_wcs
            .ok_or_else(|| StepError::MissingState("clearance_z_wcs".to_string()))?,
    )
}

// ── Scenario 6: Analytical Previous-Tool 2D Rest Pocket ──────────────────────────────────────────

fn then_analytical_previous_tool_rest_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.op_by_tag(OpTag::AnalyticalRestPocket)?;
    let p = world.cursor.op_params_by_tag(OpTag::AnalyticalRestPocket)?;
    let size = p
        .region_size_xy_mm
        .ok_or_else(|| StepError::MissingState("analytical-rest region_size_xy_mm".to_string()))?;
    let prev_d = p
        .prev_tool_diameter_mm
        .ok_or_else(|| StepError::MissingState("prev_tool_diameter_mm".to_string()))?;

    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let setup = project
        .setups
        .get(setup_idx)
        .ok_or_else(|| StepError::MissingState(format!("setup {setup_idx}")))?;
    if setup.operations.len() != 1 {
        return Err(StepError::Assertion(format!(
            "analytical previous-tool rest scenario must have exactly 1 operation (no upstream op), found {}",
            setup.operations.len()
        )));
    }
    if !matches!(
        setup.operations[op_idx].passes.rest_machining.mode,
        RestMachiningMode::FromPreviousTool { .. }
    ) {
        return Err(StepError::Assertion(
            "operation rest_machining.mode is not RestMachiningMode::FromPreviousTool".to_string(),
        ));
    }

    let tp = cached_toolpath(world, setup_idx, op_idx, "analytical-rest")?;
    verify_rest_cuts_restricted_to_corners(&tp, size.x, size.y, 0.5 * prev_d)
}

// ── Scenario 7: 2D Adaptive Cut Direction, Radial Chip-Thinning, & Micro-Lift ────────────────────

/// Verifies Climb 2D Adaptive winds predominantly CCW with chip-thinning feed boost (> 15%).
pub fn verify_adaptive_climb_thinned(
    tp: &GeneratedToolpath,
    nominal_feed_mm_min: f64,
) -> Result<(), StepError> {
    let (ccw, cw, avg_feed) = measure_winding_and_cut_feed(tp, DVec2::ZERO);
    let tot = ccw + cw;
    if tot < 10.0 || ccw / tot < 0.80 {
        return Err(StepError::Assertion(format!(
            "Climb 2D Adaptive must wind predominantly CCW around pocket center: ccw={ccw:.2}, cw={cw:.2}"
        )));
    }
    if avg_feed <= nominal_feed_mm_min * 1.15 {
        return Err(StepError::Assertion(format!(
            "Climb auto_chip_thinning cut feed ({avg_feed:.1} mm/min) was not boosted >15% above nominal ({nominal_feed_mm_min:.1} mm/min)"
        )));
    }
    Ok(())
}

/// Verifies Conventional 2D Adaptive without chip-thinning winds predominantly CW at nominal feed.
pub fn verify_adaptive_conventional_nominal(
    tp: &GeneratedToolpath,
    nominal_feed_mm_min: f64,
) -> Result<(), StepError> {
    let (ccw, cw, avg_feed) = measure_winding_and_cut_feed(tp, DVec2::ZERO);
    let tot = ccw + cw;
    if tot < 10.0 || cw / tot < 0.80 {
        return Err(StepError::Assertion(format!(
            "Conventional 2D Adaptive must wind predominantly CW around pocket center: ccw={ccw:.2}, cw={cw:.2}"
        )));
    }
    if (avg_feed - nominal_feed_mm_min).abs() > nominal_feed_mm_min * 0.03 {
        return Err(StepError::Assertion(format!(
            "Conventional without chip-thinning cut feed ({avg_feed:.1} mm/min) diverged from nominal ({nominal_feed_mm_min:.1} mm/min)"
        )));
    }
    Ok(())
}

/// Verifies BothWays 2D Adaptive cuts substantially in both CCW and CW with stay-down micro-lift Z.
pub fn verify_adaptive_both_ways_micro_lift(
    tp: &GeneratedToolpath,
    z_cut_wcs: f64,
    micro_lift_z_mm: f64,
    retract_z_wcs: f64,
) -> Result<(), StepError> {
    let (ccw, cw, _) = measure_winding_and_cut_feed(tp, DVec2::ZERO);
    let tot = ccw + cw;
    if tot < 10.0 || ccw / tot < 0.20 || cw / tot < 0.20 {
        return Err(StepError::Assertion(format!(
            "BothWays 2D Adaptive must cut substantially in both CCW and CW directions: ccw={ccw:.2}, cw={cw:.2}"
        )));
    }
    let expected_lift_z = (z_cut_wcs + micro_lift_z_mm).min(retract_z_wcs);
    let mut micro_lift_links = 0usize;
    for seg in &tp.segments_wcs {
        if let SegmentMotion3D::Linear {
            role: MotionRole::LinkTransition,
            ..
        } = seg.motion
        {
            let xy_len = DVec2::new(
                seg.end_wcs.x - seg.start_wcs.x,
                seg.end_wcs.y - seg.start_wcs.y,
            )
            .length();
            if xy_len > 0.5
                && (seg.start_wcs.z - expected_lift_z).abs() < 0.04
                && (seg.end_wcs.z - expected_lift_z).abs() < 0.04
                && seg.start_wcs.z > z_cut_wcs + 0.1
                && seg.start_wcs.z < retract_z_wcs - 0.1
            {
                micro_lift_links += 1;
            }
        }
    }
    if micro_lift_links == 0 {
        return Err(StepError::Assertion(format!(
            "BothWays 2D Adaptive emitted zero stay-down LinkTransition moves at micro-lift Z={expected_lift_z:.3} mm (z_cut={z_cut_wcs:.3}, lift={micro_lift_z_mm:.3}, retract={retract_z_wcs:.3})"
        )));
    }
    Ok(())
}

/// Verifies the three 2D Adaptive operations honor `Climb` vs `Conventional` vs `BothWays`.
#[cfg(test)]
pub fn verify_adaptive_options_trio(
    tp_climb_thinned: &GeneratedToolpath,
    tp_conv_nominal: &GeneratedToolpath,
    tp_both_micro: &GeneratedToolpath,
    nominal_feed_mm_min: f64,
    z_cut_wcs: f64,
    micro_lift_z_mm: f64,
    retract_z_wcs: f64,
) -> Result<(), StepError> {
    verify_adaptive_climb_thinned(tp_climb_thinned, nominal_feed_mm_min)?;
    verify_adaptive_conventional_nominal(tp_conv_nominal, nominal_feed_mm_min)?;
    verify_adaptive_both_ways_micro_lift(tp_both_micro, z_cut_wcs, micro_lift_z_mm, retract_z_wcs)
}

fn then_adaptive_option_verified(
    world: &mut BddWorld,
    option: PocketAdaptiveOptionKind,
) -> Result<(), StepError> {
    match option {
        PocketAdaptiveOptionKind::ClimbWithChipThinning => {
            let (s1, o1) = world.cursor.op_by_tag(OpTag::AdaptiveClimbThinned)?;
            let p = world.cursor.op_params_by_tag(OpTag::AdaptiveClimbThinned)?;
            let nominal_feed = p
                .nominal_cut_feed_mm_min
                .ok_or_else(|| StepError::MissingState("nominal_cut_feed_mm_min".to_string()))?;
            let tp = cached_toolpath(world, s1, o1, "adaptive-climb-thinned")?;
            verify_adaptive_climb_thinned(&tp, nominal_feed)
        }
        PocketAdaptiveOptionKind::ConventionalWithoutChipThinning => {
            let (s2, o2) = world.cursor.op_by_tag(OpTag::AdaptiveConventionalNominal)?;
            let p = world
                .cursor
                .op_params_by_tag(OpTag::AdaptiveConventionalNominal)?;
            let nominal_feed = p
                .nominal_cut_feed_mm_min
                .ok_or_else(|| StepError::MissingState("nominal_cut_feed_mm_min".to_string()))?;
            let tp = cached_toolpath(world, s2, o2, "adaptive-conventional-nominal")?;
            verify_adaptive_conventional_nominal(&tp, nominal_feed)
        }
        PocketAdaptiveOptionKind::BothWaysWithMicroLift => {
            let (s3, o3) = world.cursor.op_by_tag(OpTag::AdaptiveBothWaysMicroLift)?;
            let p = world
                .cursor
                .op_params_by_tag(OpTag::AdaptiveBothWaysMicroLift)?;
            let depth = p
                .pocket_depth_mm
                .ok_or_else(|| StepError::MissingState("adaptive pocket_depth_mm".to_string()))?;
            let micro_lift = p
                .micro_lift_z_mm
                .ok_or_else(|| StepError::MissingState("micro_lift_z_mm".to_string()))?;
            let retract_z = p
                .retract_z_wcs
                .ok_or_else(|| StepError::MissingState("retract_z_wcs".to_string()))?;
            let tp = cached_toolpath(world, s3, o3, "adaptive-both-ways-micro-lift")?;
            verify_adaptive_both_ways_micro_lift(&tp, -depth, micro_lift, retract_z)
        }
    }
}

// ── Scenario 8: Invalid Pocket Inputs (EmptySelection & Oversized Stepover) ──────────────────────

/// Verifies empty-selection 2D pocket fails with an EmptySelection error.
pub fn verify_empty_selection_pocket_error(errors: &[(String, String)]) -> Result<(), StepError> {
    let has_empty_sel = errors.iter().any(|(_, msg)| {
        let l = msg.to_ascii_lowercase();
        l.contains("empty") || l.contains("no geometry") || l.contains("selection")
    });
    if !has_empty_sel {
        return Err(StepError::Assertion(format!(
            "expected EmptySelection error for empty-selection 2D pocket, got: {errors:?}"
        )));
    }
    Ok(())
}

/// Verifies oversized-stepover 2D pocket fails with a stepover parameter error.
pub fn verify_oversized_stepover_pocket_error(
    errors: &[(String, String)],
) -> Result<(), StepError> {
    let has_bad_stepover = errors.iter().any(|(_, msg)| {
        let l = msg.to_ascii_lowercase();
        l.contains("stepover") || l.contains("tool diameter") || l.contains("invalid parameter")
    });
    if !has_bad_stepover {
        return Err(StepError::Assertion(format!(
            "expected oversized-stepover error for 2D pocket, got: {errors:?}"
        )));
    }
    Ok(())
}

/// Verifies both empty-selection and oversized-stepover 2D pocket operations fail with actionable
/// error diagnostics.
#[cfg(test)]
pub fn verify_invalid_pocket_ops_errors(errors: &[(String, String)]) -> Result<(), StepError> {
    verify_empty_selection_pocket_error(errors)?;
    verify_oversized_stepover_pocket_error(errors)
}

pub(crate) fn then_empty_selection_pocket_fails(world: &mut BddWorld) -> Result<(), StepError> {
    verify_empty_selection_pocket_error(&world.cam_2d.last_gen_errors)
}

pub(crate) fn then_oversized_stepover_pocket_fails(world: &mut BddWorld) -> Result<(), StepError> {
    verify_oversized_stepover_pocket_error(&world.cam_2d.last_gen_errors)
}

pub(crate) fn then_invalid_pocket_ops_fail(world: &mut BddWorld) -> Result<(), StepError> {
    then_empty_selection_pocket_fails(world)
        .or_else(|_| then_oversized_stepover_pocket_fails(world))
}

// ── Geometry & Telemetry Helpers ─────────────────────────────────────────────────────────────────

fn probe_max_z(probe: &DriverRayProbeResult) -> Option<f64> {
    probe
        .spans
        .iter()
        .map(|s| s.entry_wcs[2].max(s.exit_wcs[2]))
        .fold(None, |acc: Option<f64>, z| {
            Some(acc.map_or(z, |cur| cur.max(z)))
        })
}

fn collect_cut_z_levels_desc(tp: &GeneratedToolpath) -> Vec<f64> {
    let mut zs: Vec<f64> = Vec::new();
    for seg in &tp.segments_wcs {
        if !is_cut_or_finish_motion(seg) {
            continue;
        }
        let z = 0.5 * (seg.start_wcs.z + seg.end_wcs.z);
        if !zs.iter().any(|&prev| (prev - z).abs() < 0.02) {
            zs.push(z);
        }
    }
    zs.sort_by(|a, b| b.total_cmp(a));
    zs
}

fn collect_inter_cut_horizontal_rapid_zs(tp: &GeneratedToolpath) -> Vec<f64> {
    let first_cut = tp.segments_wcs.iter().position(is_cut_or_finish_motion);
    let last_cut = tp.segments_wcs.iter().rposition(is_cut_or_finish_motion);
    let (Some(first), Some(last)) = (first_cut, last_cut) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for seg in &tp.segments_wcs[first..last] {
        if !matches!(seg.motion, SegmentMotion3D::Rapid) {
            continue;
        }
        let xy_len = DVec2::new(
            seg.end_wcs.x - seg.start_wcs.x,
            seg.end_wcs.y - seg.start_wcs.y,
        )
        .length();
        if xy_len > 2.0 && (seg.end_wcs.z - seg.start_wcs.z).abs() < 0.05 {
            out.push(0.5 * (seg.start_wcs.z + seg.end_wcs.z));
        }
    }
    out
}

fn measure_winding_and_cut_feed(tp: &GeneratedToolpath, center: DVec2) -> (f64, f64, f64) {
    let mut ccw_len = 0.0_f64;
    let mut cw_len = 0.0_f64;
    let mut feed_weighted = 0.0_f64;
    let mut total_len = 0.0_f64;

    for seg in &tp.segments_wcs {
        let feed = match seg.motion {
            SegmentMotion3D::Linear {
                role: MotionRole::Cut,
                feed_mm_min,
            }
            | SegmentMotion3D::Arc {
                role: MotionRole::Cut,
                feed_mm_min,
                ..
            } => feed_mm_min,
            _ => continue,
        };
        let len = seg.length_mm();
        if len < 1e-4 {
            continue;
        }
        feed_weighted += feed * len;
        total_len += len;

        // Sample chords along the segment to compute signed angular winding around `center`.
        let steps = match seg.motion {
            SegmentMotion3D::Arc { .. } => 6usize,
            _ => 1usize,
        };
        for i in 0..steps {
            let t0 = (i as f64) / (steps as f64);
            let t1 = ((i + 1) as f64) / (steps as f64);
            let p0 = seg.sample_point(t0);
            let p1 = seg.sample_point(t1);
            let a = DVec2::new(p0.x, p0.y) - center;
            let b = DVec2::new(p1.x, p1.y) - center;
            let sub_len = a.distance(b);
            let cross = a.x * b.y - a.y * b.x;
            let _ = PI;
            if cross > 1e-6 {
                ccw_len += sub_len;
            } else if cross < -1e-6 {
                cw_len += sub_len;
            }
        }
    }

    let avg_feed = if total_len > 1e-6 {
        feed_weighted / total_len
    } else {
        0.0
    };
    (ccw_len, cw_len, avg_feed)
}
