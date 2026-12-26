//! 2.5D Machining Boundary `Then` assertions (`machining_boundaries_25d_and_3d.feature` Scenarios 10–15):
//! L-shape Facing with raised boss, `Pocket2D` closed vs open outer boundary,
//! inside-out island pocket helical entry, `Adaptive2D` circular island rest machining,
//! and `Contour2D` open-chain extension & stock-bound clipping.

use chip_cam::{MotionRole, SegmentMotion3D};

use super::verify::verify_cut_x_span_within;
use crate::{
    context::OpTag,
    driver::p54_types::{StockCaliperProbe, StockCaliperReport},
    registry::{StepError, StepRegistry},
    steps::common::{cached_toolpath, seg_role},
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.then(
        "the facing toolpath avoids the raised boss and empty quadrant with a finishing pass",
        then_facing_l_shape_toolpath_avoids_boss_and_quadrant,
    );
    reg.then(
        "simulated stock clears the L-shaped deck to target depth",
        then_facing_l_shape_sim_clears_deck,
    );
    reg.then(
        "simulated stock leaves the raised boss and empty quadrant untouched",
        then_facing_l_shape_sim_leaves_boss_and_quadrant_untouched,
    );
    reg.then(
        "the closed 2D pocket stays strictly inside the pocket boundary",
        then_pocket2d_closed_stays_inside_boundary,
    );
    reg.then(
        "the open-boundary 2D pocket approaches from outside the boundary",
        then_pocket2d_open_approaches_outside_boundary,
    );
    reg.then(
        "every cutting pass stays clear of the central island",
        then_inside_out_island_pocket_passes_clear_of_island,
    );
    reg.then(
        "the rest-machined 2D Adaptive operation emits finishing arcs that remove the remaining radial stock around the circular island",
        then_adaptive2d_rest_finishes_circular_island,
    );
    reg.then(
        "the open-chain 2D contour cutting pass extends tangentially beyond both original endpoints by the generated extension distance",
        then_contour2d_extends_tangentially,
    );
    reg.then(
        "the clipped 2D contour cutting pass trims to the raw stock footprint without overtravel",
        then_contour2d_clips_to_stock_bounds,
    );
}

// ── Facing L-Shape with Raised Boss ──────────────────────────────────────────────────────────────

fn then_facing_l_shape_toolpath_avoids_boss_and_quadrant(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let features = world.cursor.require_model_features()?;
    let arm = features
        .l_arm_mm
        .ok_or_else(|| StepError::MissingState("ModelFeatures.l_arm_mm".to_string()))?;
    let boss_top_z = features
        .boss_top_z_mm
        .ok_or_else(|| StepError::MissingState("ModelFeatures.boss_top_z_mm".to_string()))?;
    let (boss_min, boss_max) = features
        .boss_bounds_xy
        .ok_or_else(|| StepError::MissingState("ModelFeatures.boss_bounds_xy".to_string()))?;

    let (s_idx, o_idx) = world.cursor.op_by_tag(OpTag::RestrictedRegion)?;
    let tool_r = world
        .cursor
        .op_params((s_idx, o_idx))
        .and_then(|p| p.tool_radius_mm)
        .ok_or_else(|| StepError::MissingState("RestrictedRegion tool_radius_mm".to_string()))?;
    let tp = cached_toolpath(world, s_idx, o_idx, "FacingLShape")?;

    if !tp
        .segments_wcs
        .iter()
        .any(|s| seg_role(s) == Some(MotionRole::FinishCut))
    {
        return Err(StepError::Assertion(
            "finishing_stepdown must emit FinishCut segments".to_string(),
        ));
    }

    let missing_lim = arm + tool_r + 4.5;
    for seg in &tp.segments_wcs {
        if matches!(seg.motion, SegmentMotion3D::Rapid) {
            continue;
        }
        if seg.start_wcs.z > boss_top_z - 0.1 && seg.end_wcs.z > boss_top_z - 0.1 {
            continue;
        }
        for k in 0..=16 {
            let p = seg.sample_point(f64::from(k) / 16.0);
            if p.x > missing_lim && p.y > missing_lim {
                return Err(StepError::Assertion(format!(
                    "Facing pass intruded into missing quadrant at ({:.2}, {:.2}, {:.2})",
                    p.x, p.y, p.z
                )));
            }
            let clamped_x = p.x.clamp(boss_min.x, boss_max.x);
            let clamped_y = p.y.clamp(boss_min.y, boss_max.y);
            let dist_to_boss = (p.x - clamped_x).hypot(p.y - clamped_y);
            if dist_to_boss < tool_r - 0.05 {
                return Err(StepError::Assertion(format!(
                    "Facing pass gouged raised boss keep-out at ({:.2}, {:.2}, {:.2}) (dist={dist_to_boss:.3} < tool_r={tool_r:.2})",
                    p.x, p.y, p.z
                )));
            }
        }
    }
    Ok(())
}

fn probe_top_z_at_xy(world: &mut BddWorld, x: f64, y: f64, label: &str) -> Result<f64, StepError> {
    let setup_idx = world.active_setup_idx;
    let rep = world
        .query_with_driver(|drv, env| {
            drv.probe_simulated_stock(
                env,
                setup_idx,
                StockCaliperProbe::Ray {
                    origin_wcs: [x, y, -100.0],
                    dir_wcs: [0.0, 0.0, 1.0],
                },
            )
        })?
        .map_err(|e| StepError::Assertion(format!("{label} caliper probe failed: {e}")))?;
    let StockCaliperReport::Ray(ray) = rep else {
        return Err(StepError::Assertion(
            "expected StockCaliperReport::Ray".into(),
        ));
    };
    ray.spans
        .first()
        .map(|s| s.exit_wcs[2])
        .ok_or_else(|| StepError::Assertion(format!("{label} missing from stock")))
}

fn then_facing_l_shape_sim_clears_deck(world: &mut BddWorld) -> Result<(), StepError> {
    let features = world.cursor.require_model_features()?;
    let arm = features
        .l_arm_mm
        .ok_or_else(|| StepError::MissingState("ModelFeatures.l_arm_mm".to_string()))?;
    let deck_z = features
        .deck_z_mm
        .ok_or_else(|| StepError::MissingState("ModelFeatures.deck_z_mm".to_string()))?;

    let boss_c = 0.5 * arm;
    let far = 1.6 * arm;
    for (label, x, y) in [
        ("lower-right arm", far, boss_c),
        ("upper-left arm", boss_c, far),
        ("lower-left corner", 5.0, 5.0),
    ] {
        let z_deck = probe_top_z_at_xy(world, x, y, label)?;
        if (z_deck - deck_z).abs() > 0.15 {
            return Err(StepError::Assertion(format!(
                "L-shape {label} ({x:.1}, {y:.1}) expected cleared to {deck_z:.2}, got {z_deck:.3}"
            )));
        }
    }
    Ok(())
}

fn then_facing_l_shape_sim_leaves_boss_and_quadrant_untouched(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let features = world.cursor.require_model_features()?;
    let arm = features
        .l_arm_mm
        .ok_or_else(|| StepError::MissingState("ModelFeatures.l_arm_mm".to_string()))?;
    let boss_top_z = features
        .boss_top_z_mm
        .ok_or_else(|| StepError::MissingState("ModelFeatures.boss_top_z_mm".to_string()))?;

    let boss_c = 0.5 * arm;
    let z_boss = probe_top_z_at_xy(world, boss_c, boss_c, "boss center")?;
    if z_boss < boss_top_z - 0.1 {
        return Err(StepError::Assertion(format!(
            "Raised boss center gouged: expected >= {:.2}, got {z_boss:.3}",
            boss_top_z - 0.1
        )));
    }
    let far = 1.6 * arm;
    let z_missing = probe_top_z_at_xy(world, far, far, "missing quadrant probe")?;
    if z_missing < boss_top_z - 0.1 {
        return Err(StepError::Assertion(format!(
            "Missing quadrant ({far:.1}, {far:.1}) must stay untouched at {boss_top_z:.2}, got {z_missing:.3}"
        )));
    }
    Ok(())
}

// ── Pocket2D Closed vs Open Outer Boundary ───────────────────────────────────────────────────────

fn then_pocket2d_closed_stays_inside_boundary(world: &mut BddWorld) -> Result<(), StepError> {
    let (s_idx, o_idx) = world.cursor.op_by_tag(OpTag::ClosedPocket)?;
    let params = world.cursor.op_params_by_tag(OpTag::ClosedPocket)?;
    let center = params
        .region_center_xy_mm
        .ok_or_else(|| StepError::MissingState("ClosedPocket region_center_xy_mm".to_string()))?;
    let size = params
        .region_size_xy_mm
        .ok_or_else(|| StepError::MissingState("ClosedPocket region_size_xy_mm".to_string()))?;
    let r = params
        .tool_radius_mm
        .ok_or_else(|| StepError::MissingState("ClosedPocket tool_radius_mm".to_string()))?;
    let min_x = center.x - 0.5 * size.x;
    let max_x = center.x + 0.5 * size.x;
    let min_y = center.y - 0.5 * size.y;
    let max_y = center.y + 0.5 * size.y;

    let tp_closed = cached_toolpath(world, s_idx, o_idx, "ClosedPocket")?;
    for seg in &tp_closed.segments_wcs {
        if matches!(seg.motion, SegmentMotion3D::Rapid) {
            continue;
        }
        for p in [seg.start_wcs, seg.end_wcs] {
            if p.x < min_x + r - 0.1
                || p.x > max_x - r + 0.1
                || p.y < min_y + r - 0.1
                || p.y > max_y - r + 0.1
            {
                return Err(StepError::Assertion(format!(
                    "Closed pocket escaped inset boundary at ({:.2}, {:.2})",
                    p.x, p.y
                )));
            }
        }
    }
    Ok(())
}

fn then_pocket2d_open_approaches_outside_boundary(world: &mut BddWorld) -> Result<(), StepError> {
    let mut found = false;
    for (tag, label) in [
        (OpTag::OpenPocket, "ContourParallel open"),
        (OpTag::OpenPocketAdaptive, "Adaptive2D open"),
    ] {
        let Ok((s_idx, o_idx)) = world.cursor.op_by_tag(tag) else {
            continue;
        };
        found = true;
        let params = world.cursor.op_params_by_tag(tag)?;
        let center = params
            .region_center_xy_mm
            .ok_or_else(|| StepError::MissingState(format!("{label} region_center_xy_mm")))?;
        let size = params
            .region_size_xy_mm
            .ok_or_else(|| StepError::MissingState(format!("{label} region_size_xy_mm")))?;
        let min_x = center.x - 0.5 * size.x;
        let max_x = center.x + 0.5 * size.x;
        let min_y = center.y - 0.5 * size.y;
        let max_y = center.y + 0.5 * size.y;

        let tp_open = cached_toolpath(world, s_idx, o_idx, label)?;
        let entered_outside = tp_open.segments_wcs.iter().any(|seg| {
            !matches!(seg.motion, SegmentMotion3D::Rapid)
                && (seg.start_wcs.x < min_x - 0.5
                    || seg.start_wcs.x > max_x + 0.5
                    || seg.start_wcs.y < min_y - 0.5
                    || seg.start_wcs.y > max_y + 0.5)
        });
        if !entered_outside {
            return Err(StepError::Assertion(format!(
                "{label} must approach from outside the pocket boundary"
            )));
        }
    }
    if !found {
        return Err(StepError::MissingState(
            "open-boundary 2D pocket op tag".to_string(),
        ));
    }
    Ok(())
}

// ── Inside-Out Island Pocket Helical Entry ───────────────────────────────────────────────────────

pub(super) fn then_inside_out_island_pocket_enters_via_helical_ramp(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let (s_idx, o_idx) = world.cursor.op_by_tag(OpTag::PrimaryRough)?;
    let tp = cached_toolpath(world, s_idx, o_idx, "InsideOutIsland")?;

    let helical_arcs = tp
        .segments_wcs
        .iter()
        .filter(|s| {
            matches!(
                s.motion,
                SegmentMotion3D::Arc {
                    role: MotionRole::Ramp,
                    ..
                }
            ) && s.end_wcs.z < s.start_wcs.z - 1e-4
        })
        .count();
    if helical_arcs < 2 {
        return Err(StepError::Assertion(format!(
            "expected >= 2 helical ramp entry arcs in wide annular island pocket, got {helical_arcs}"
        )));
    }
    Ok(())
}

fn then_inside_out_island_pocket_passes_clear_of_island(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let (s_idx, o_idx) = world.cursor.op_by_tag(OpTag::PrimaryRough)?;
    let params = world.cursor.op_params_by_tag(OpTag::PrimaryRough)?;
    let island_half = params
        .island_half_mm
        .ok_or_else(|| StepError::MissingState("PrimaryRough island_half_mm".to_string()))?;
    let tool_r = params
        .tool_radius_mm
        .ok_or_else(|| StepError::MissingState("PrimaryRough tool_radius_mm".to_string()))?;
    let tp = cached_toolpath(world, s_idx, o_idx, "InsideOutIsland")?;

    for seg in &tp.segments_wcs {
        if matches!(seg.motion, SegmentMotion3D::Rapid)
            || seg.start_wcs.z.min(seg.end_wcs.z) >= -0.05
        {
            continue;
        }
        let steps = ((seg.length_mm() / 0.5).ceil() as usize).clamp(2, 32);
        for k in 0..=steps {
            let pt = seg.sample_point(k as f64 / steps as f64);
            let dx = (pt.x.abs() - island_half).max(0.0);
            let dy = (pt.y.abs() - island_half).max(0.0);
            let dist = (dx * dx + dy * dy).sqrt();
            if dist < tool_r - 0.05 {
                return Err(StepError::Assertion(format!(
                    "island pocket segment gouged central island at ({:.2}, {:.2}, {:.2}): dist={dist:.3} < tool_r={tool_r:.2}",
                    pt.x, pt.y, pt.z
                )));
            }
        }
    }
    Ok(())
}

// ── 2D Adaptive Rest Around Circular Island ──────────────────────────────────────────────────────

fn then_adaptive2d_rest_finishes_circular_island(world: &mut BddWorld) -> Result<(), StepError> {
    let island_r = world
        .cursor
        .require_model_features()?
        .island_radius_mm
        .ok_or_else(|| StepError::MissingState("ModelFeatures.island_radius_mm".to_string()))?;
    let (rest_s, rest_o) = world.cursor.op_by_tag(OpTag::RestFinish)?;
    let tool_r = world
        .cursor
        .op_params((rest_s, rest_o))
        .and_then(|p| p.tool_radius_mm)
        .ok_or_else(|| StepError::MissingState("RestFinish tool_radius_mm".to_string()))?;
    let expected_arc_r = island_r + tool_r;

    let tp2 = cached_toolpath(world, rest_s, rest_o, "RestFinish")?;
    let island_fin_segs = tp2
        .segments_wcs
        .iter()
        .filter(|s| {
            matches!(
                s.motion,
                SegmentMotion3D::Arc {
                    radius_mm,
                    role: MotionRole::FinishCut,
                    ..
                } if (radius_mm - expected_arc_r).abs() < 0.05
            )
        })
        .count();
    if island_fin_segs < 4 {
        return Err(StepError::Assertion(format!(
            "Rest finish pass must emit >= 4 finishing arcs around circular island (expected r={expected_arc_r:.2}), got {island_fin_segs}"
        )));
    }
    Ok(())
}

// ── Contour2D Open-Chain Extension & Clip to Stock Bounds ────────────────────────────────────────

fn then_contour2d_extends_tangentially(world: &mut BddWorld) -> Result<(), StepError> {
    let (s_idx, o_idx) = world.cursor.op_by_tag(OpTag::PrimaryRough)?;
    let params = world.cursor.op_params_by_tag(OpTag::PrimaryRough)?;
    let (x0, x1) = params
        .open_line_x_span_mm
        .ok_or_else(|| StepError::MissingState("PrimaryRough open_line_x_span_mm".to_string()))?;
    let ext = params
        .extension_mm
        .ok_or_else(|| StepError::MissingState("PrimaryRough extension_mm".to_string()))?;

    let tp = cached_toolpath(world, s_idx, o_idx, "OpenChainContour")?;
    let expected_min = x0 - ext;
    let expected_max = x1 + ext;
    let (obs_min, obs_max) = verify_cut_x_span_within(
        &tp,
        expected_min - 1e-2,
        expected_max + 1e-2,
        "Contour2D open-chain extension",
    )?;
    if (obs_min - expected_min).abs() > 1e-3 || (obs_max - expected_max).abs() > 1e-3 {
        return Err(StepError::Assertion(format!(
            "open-chain extension expected [{expected_min:.3}, {expected_max:.3}], got [{obs_min:.3}, {obs_max:.3}]"
        )));
    }
    Ok(())
}

fn then_contour2d_clips_to_stock_bounds(world: &mut BddWorld) -> Result<(), StepError> {
    let (s_idx, o_idx) = world.cursor.op_by_tag(OpTag::PrimaryRough)?;
    let lx = world.cursor.require_model_features()?.size_mm.x;
    let tp = cached_toolpath(world, s_idx, o_idx, "ClippedContour")?;
    let (obs_min, obs_max) =
        verify_cut_x_span_within(&tp, -1e-3, lx + 1e-3, "Contour2D clip_to_stock_bounds")?;
    if ((obs_max - obs_min) - lx).abs() > 1e-2 {
        return Err(StepError::Assertion(format!(
            "clip_to_stock_bounds expected span [0..{lx:.2}], got [{obs_min:.4}..{obs_max:.4}]"
        )));
    }
    Ok(())
}
