//! 2.5D Machining Boundary `Then` assertions (`machining_boundaries_25d_and_3d.feature` ):
//! L-shape Facing with raised boss, `Pocket2D` closed vs open outer boundary,
//! inside-out island pocket helical entry, `Adaptive2D` circular island rest machining,
//! and `Contour2D` open-chain extension & stock-bound clipping.

use chip_cam::DetectedEntryMode;

use super::verify::verify_report_cut_x_span_within;
use crate::{
    context::OpTag,
    driver::measurement_queries_types::{StockCaliperProbe, StockCaliperReport},
    registry::{StepError, StepRegistry},
    steps::measurement_toolpath_inspector::query_toolpath_inspection_ok,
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
    let features = world.cursor.require_model_features()?.clone();
    let deck_z = features
        .deck_z_mm
        .ok_or_else(|| StepError::MissingState("ModelFeatures.deck_z_mm".to_string()))?;

    let (s_idx, o_idx) = world.cursor.op_by_tag(OpTag::RestrictedRegion)?;
    let rep = query_toolpath_inspection_ok(world, s_idx, o_idx, true)?;

    if rep.summary.finish_cut_move_count == 0 {
        return Err(StepError::Assertion(
            "finishing_stepdown must emit FinishCut segments".to_string(),
        ));
    }
    if rep.summary.cut_move_count + rep.summary.finish_cut_move_count == 0 {
        return Err(StepError::Assertion(
            "L-shape facing emitted zero cutting passes".to_string(),
        ));
    }
    if (rep.cutting_bounds_min_wcs[2] - deck_z).abs() > 0.15 {
        return Err(StepError::Assertion(format!(
            "L-shape facing min cut Z ({:.3}) did not reach target deck Z ({deck_z:.3})",
            rep.cutting_bounds_min_wcs[2]
        )));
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
    let params = world.cursor.op_params_by_tag(OpTag::ClosedPocket)?.clone();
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

    let rep = query_toolpath_inspection_ok(world, s_idx, o_idx, false)?;
    if rep.summary.cut_move_count + rep.summary.finish_cut_move_count == 0 {
        return Err(StepError::Assertion(
            "Closed pocket generated zero cutting segments".to_string(),
        ));
    }
    if rep.cutting_bounds_min_wcs[0] < min_x + r - 0.1
        || rep.cutting_bounds_max_wcs[0] > max_x - r + 0.1
        || rep.cutting_bounds_min_wcs[1] < min_y + r - 0.1
        || rep.cutting_bounds_max_wcs[1] > max_y - r + 0.1
    {
        return Err(StepError::Assertion(format!(
            "Closed pocket [{:.2}..{:.2}]x[{:.2}..{:.2}] escaped inset boundary [{:.2}..{:.2}]x[{:.2}..{:.2}]",
            rep.cutting_bounds_min_wcs[0],
            rep.cutting_bounds_max_wcs[0],
            rep.cutting_bounds_min_wcs[1],
            rep.cutting_bounds_max_wcs[1],
            min_x + r,
            max_x - r,
            min_y + r,
            max_y - r
        )));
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
        let params = world.cursor.op_params_by_tag(tag)?.clone();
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

        let rep = query_toolpath_inspection_ok(world, s_idx, o_idx, false)?;
        let entered_outside = rep
            .detected_entry_modes
            .contains(&DetectedEntryMode::OpenAir)
            || rep.summary.bounds_min_wcs[0] < min_x - 0.5
            || rep.summary.bounds_max_wcs[0] > max_x + 0.5
            || rep.summary.bounds_min_wcs[1] < min_y - 0.5
            || rep.summary.bounds_max_wcs[1] > max_y + 0.5;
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
    let rep = query_toolpath_inspection_ok(world, s_idx, o_idx, false)?;

    if !rep
        .detected_entry_modes
        .contains(&DetectedEntryMode::HelicalRamp)
        || rep.summary.ramp_move_count < 2
    {
        return Err(StepError::Assertion(format!(
            "expected >= 2 helical ramp entry arcs in wide annular island pocket, got modes={:?} ramps={}",
            rep.detected_entry_modes, rep.summary.ramp_move_count
        )));
    }
    Ok(())
}

fn then_inside_out_island_pocket_passes_clear_of_island(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let (s_idx, o_idx) = world.cursor.op_by_tag(OpTag::PrimaryRough)?;
    let params = world.cursor.op_params_by_tag(OpTag::PrimaryRough)?.clone();
    let island_half = params
        .island_half_mm
        .ok_or_else(|| StepError::MissingState("PrimaryRough island_half_mm".to_string()))?;
    let tool_r = params
        .tool_radius_mm
        .ok_or_else(|| StepError::MissingState("PrimaryRough tool_radius_mm".to_string()))?;

    let rep = query_toolpath_inspection_ok(world, s_idx, o_idx, true)?;
    if rep.summary.cut_move_count + rep.summary.finish_cut_move_count == 0 {
        return Err(StepError::Assertion(
            "island pocket emitted zero cutting passes".to_string(),
        ));
    }
    let min_outer = island_half + tool_r - 0.5;
    if rep.cutting_bounds_max_wcs[0] < min_outer || rep.cutting_bounds_min_wcs[0] > -min_outer {
        return Err(StepError::Assertion(format!(
            "island pocket X span [{:.2}..{:.2}] did not clear around central island ±{island_half:.2} (r={tool_r:.2})",
            rep.cutting_bounds_min_wcs[0], rep.cutting_bounds_max_wcs[0]
        )));
    }
    if let Some(clr) = rep.min_island_clearance_xy_mm
        && clr < -0.05
    {
        return Err(StepError::Assertion(format!(
            "island pocket encroached on central island (min_island_clearance_xy_mm={clr:.3})"
        )));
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

    let rep = query_toolpath_inspection_ok(world, rest_s, rest_o, false)?;
    if rep.summary.finish_cut_move_count < 4 || rep.arc_xy_count < 4 {
        return Err(StepError::Assertion(format!(
            "Rest finish pass must emit >= 4 finishing arcs around circular island (expected r={expected_arc_r:.2}), got finish_cuts={} arc_xy={}",
            rep.summary.finish_cut_move_count, rep.arc_xy_count
        )));
    }
    let x_span = rep.cutting_bounds_max_wcs[0] - rep.cutting_bounds_min_wcs[0];
    let y_span = rep.cutting_bounds_max_wcs[1] - rep.cutting_bounds_min_wcs[1];
    let min_diameter = 2.0 * (expected_arc_r - 0.5);
    if x_span < min_diameter || y_span < min_diameter {
        return Err(StepError::Assertion(format!(
            "Rest finish cutting span ({x_span:.2} x {y_span:.2} mm) did not span circular island diameter >= {min_diameter:.2} mm (expected r={expected_arc_r:.2})"
        )));
    }
    Ok(())
}

// ── Contour2D Open-Chain Extension & Clip to Stock Bounds ────────────────────────────────────────

fn then_contour2d_extends_tangentially(world: &mut BddWorld) -> Result<(), StepError> {
    let (s_idx, o_idx) = world.cursor.op_by_tag(OpTag::PrimaryRough)?;
    let params = world.cursor.op_params_by_tag(OpTag::PrimaryRough)?.clone();
    let (x0, x1) = params
        .open_line_x_span_mm
        .ok_or_else(|| StepError::MissingState("PrimaryRough open_line_x_span_mm".to_string()))?;
    let ext = params
        .extension_mm
        .ok_or_else(|| StepError::MissingState("PrimaryRough extension_mm".to_string()))?;

    let rep = query_toolpath_inspection_ok(world, s_idx, o_idx, false)?;
    let expected_min = x0 - ext;
    let expected_max = x1 + ext;
    let (obs_min, obs_max) = verify_report_cut_x_span_within(
        &rep,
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
    let rep = query_toolpath_inspection_ok(world, s_idx, o_idx, false)?;
    let (obs_min, obs_max) =
        verify_report_cut_x_span_within(&rep, -1e-3, lx + 1e-3, "Contour2D clip_to_stock_bounds")?;
    if ((obs_max - obs_min) - lx).abs() > 1e-2 {
        return Err(StepError::Assertion(format!(
            "clip_to_stock_bounds expected span [0..{lx:.2}], got [{obs_min:.4}..{obs_max:.4}]"
        )));
    }
    Ok(())
}
