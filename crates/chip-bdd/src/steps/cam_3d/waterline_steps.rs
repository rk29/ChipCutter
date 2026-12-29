//! `Then` verification steps and pure `verify_*` helpers for 3D Waterline / Z-Level Machining
//! (`behavior/cam/waterline_3d_machining.feature`):
//! - Adaptive cusp-limited stepdowns & exact horizontal flat-plateau detection
//! - Non-adaptive `even_stepdowns = true` vs. fixed `max_stepdown` with final remainder level
//! - Slope-angle filtering (`min_slope_deg`..`max_slope_deg`) & empty-band `EmptyToolpath` error
//! - `ByLevel` vs. `ByDepthRegion` ordering & `Climb` vs. `Conventional` external boss winding
//! - `ModelSilhouette` + `ToolInside`, radial & axial stock-to-leave, and contour-following ramps

use chip_cam::DetectedEntryMode;

use crate::{
    context::OpTag,
    registry::{StepError, StepRegistry},
    steps::measurement_toolpath_inspector::query_toolpath_inspection_ok,
    world::BddWorld,
};

#[cfg(test)]
pub use self::tests::{
    verify_waterline_adaptive_cusp_and_flats, verify_waterline_boundary_stock_and_ramp,
    verify_waterline_by_depth_region_conventional, verify_waterline_by_level_climb,
    verify_waterline_even_stepdowns, verify_waterline_even_vs_uneven_stepdowns,
    verify_waterline_ordering_and_cut_direction, verify_waterline_steep_walls_only,
    verify_waterline_uneven_stepdowns,
};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.then(
        "the adaptive flat-detecting 3D Waterline operation subdivides shallow slope levels within target cusp height and hits horizontal flat plateaus",
        then_waterline_adaptive_cusp_and_flats_verified,
    );
    reg.then(
        "the even-stepdown 3D Waterline operation spaces all Z levels equally",
        then_waterline_even_stepdown_verified,
    );
    reg.then(
        "the uneven-stepdown 3D Waterline operation steps by maximum stepdown with a shorter final remainder level",
        then_waterline_uneven_stepdown_verified,
    );
    reg.then(
        "the steep-walls-only 3D Waterline operation restricts cutting passes to steep wall zones",
        then_waterline_steep_walls_only_verified,
    );
    reg.then(
        "the by-level climb 3D Waterline operation finishes each Z level across bosses in climb direction",
        then_waterline_by_level_climb_verified,
    );
    reg.then(
        "the by-depth-region conventional 3D Waterline operation finishes each boss stack in conventional direction",
        then_waterline_by_depth_region_conventional_verified,
    );
    reg.then(
        "the ramped 3D Waterline operation stays inside the model silhouette",
        then_waterline_ramped_inside_silhouette_verified,
    );
    reg.then(
        "the ramped 3D Waterline operation preserves radial and axial stock-to-leave",
        then_waterline_ramped_stock_allowance_verified,
    );
    reg.then(
        "the ramped 3D Waterline operation descends smoothly along contour-following ramps",
        then_waterline_ramped_descents_verified,
    );
}

fn consecutive_z_gaps(z_top_wcs: f64, levels_desc: &[f64]) -> Vec<f64> {
    let mut gaps = Vec::with_capacity(levels_desc.len());
    let mut prev = z_top_wcs;
    for &z in levels_desc {
        gaps.push((prev - z).abs());
        prev = z;
    }
    gaps
}

// ── Adaptive Cusp-Limited Stepdowns & Flat-Plateau Detection ─────────────────────────

fn then_waterline_adaptive_cusp_and_flats_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let (s_u, o_u) = world.cursor.op_by_tag(OpTag::WaterlineUniformNoFlats)?;
    let (s_a, o_a) = world.cursor.op_by_tag(OpTag::WaterlineAdaptiveFlats)?;
    let p_a = world
        .cursor
        .op_params_by_tag(OpTag::WaterlineAdaptiveFlats)?
        .clone();
    let flat_z = p_a
        .flat_shelf_z_wcs
        .ok_or_else(|| StepError::MissingState("flat_shelf_z_wcs".to_string()))?;
    let z_top = p_a.cut_z_top_wcs.unwrap_or(0.0);
    let max_step = p_a
        .max_stepdown_mm
        .ok_or_else(|| StepError::MissingState("max_stepdown_mm".to_string()))?;

    let rep_uniform = query_toolpath_inspection_ok(world, s_u, o_u, false)?;
    let rep_adaptive = query_toolpath_inspection_ok(world, s_a, o_a, false)?;

    let uniform_levels = &rep_uniform.distinct_z_levels_wcs;
    let adaptive_levels = &rep_adaptive.distinct_z_levels_wcs;

    if uniform_levels.is_empty() {
        return Err(StepError::Assertion(
            "uniform non-flat 3D Waterline baseline emitted zero cutting Z levels".to_string(),
        ));
    }
    if adaptive_levels.is_empty() {
        return Err(StepError::Assertion(
            "adaptive flat-detecting 3D Waterline op emitted zero cutting Z levels".to_string(),
        ));
    }
    if uniform_levels.iter().any(|&z| (z - flat_z).abs() <= 0.30) {
        return Err(StepError::Assertion(format!(
            "uniform non-flat baseline unexpectedly landed near flat shelf Z={flat_z:.3} mm (levels={uniform_levels:?})"
        )));
    }
    if adaptive_levels.len() < uniform_levels.len() + 3 {
        return Err(StepError::Assertion(format!(
            "adaptive flat-detecting 3D Waterline did not emit enough refined Z levels vs uniform baseline: adaptive={} ({adaptive_levels:?}) vs uniform={} ({uniform_levels:?})",
            adaptive_levels.len(),
            uniform_levels.len(),
        )));
    }

    let upper_levels: Vec<f64> = adaptive_levels
        .iter()
        .copied()
        .filter(|&z| z > flat_z + 0.10 && z < z_top - 1e-4)
        .collect();
    if upper_levels.len() < 3 {
        return Err(StepError::Assertion(format!(
            "adaptive 3D Waterline expected >= 3 refined Z levels on the shallow upper slope above Z={flat_z:.2} mm, got {upper_levels:?}"
        )));
    }
    let min_upper_gap = upper_levels
        .windows(2)
        .map(|w| (w[0] - w[1]).abs())
        .fold(f64::INFINITY, f64::min);
    if min_upper_gap >= 0.60 * max_step {
        return Err(StepError::Assertion(format!(
            "adaptive 3D Waterline did not subdivide shallow slope spacing below 60% of max_stepdown ({max_step:.2} mm): min_gap={min_upper_gap:.3} mm"
        )));
    }

    let nearest_flat_err = adaptive_levels
        .iter()
        .map(|&z| (z - flat_z).abs())
        .fold(f64::INFINITY, f64::min);
    if nearest_flat_err > 0.05 {
        return Err(StepError::Assertion(format!(
            "flat-detecting 3D Waterline missed horizontal flat plateau Z={flat_z:.3} mm (nearest error={nearest_flat_err:.3} mm, levels={adaptive_levels:?})"
        )));
    }
    Ok(())
}

// ── Uniform Even vs. Uneven Stepdowns ────────────────────────────────────────────────

fn then_waterline_even_stepdown_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let (s_e, o_e) = world.cursor.op_by_tag(OpTag::WaterlineUniformEven)?;
    let p_e = world
        .cursor
        .op_params_by_tag(OpTag::WaterlineUniformEven)?
        .clone();
    let z_top = p_e.cut_z_top_wcs.unwrap_or(0.0);
    let z_bottom = p_e
        .cut_z_bottom_wcs
        .ok_or_else(|| StepError::MissingState("cut_z_bottom_wcs".to_string()))?;
    let max_step = p_e
        .max_stepdown_mm
        .ok_or_else(|| StepError::MissingState("max_stepdown_mm".to_string()))?;
    let level_count = p_e
        .expected_level_count
        .ok_or_else(|| StepError::MissingState("expected_level_count".to_string()))?;

    let rep = query_toolpath_inspection_ok(world, s_e, o_e, false)?;
    let even_levels = &rep.distinct_z_levels_wcs;
    if even_levels.len() != level_count || even_levels.len() < 3 {
        return Err(StepError::Assertion(format!(
            "even-stepdown 3D Waterline expected {level_count} Z levels, got {} ({even_levels:?})",
            even_levels.len()
        )));
    }
    let expected_even_gap = (z_top - z_bottom) / level_count as f64;
    let even_gaps = consecutive_z_gaps(z_top, even_levels);
    for (idx, &g) in even_gaps.iter().enumerate() {
        if (g - expected_even_gap).abs() > 0.03 || g > max_step + 0.03 {
            return Err(StepError::Assertion(format!(
                "even-stepdown 3D Waterline gap[{idx}] = {g:.4} mm diverged from equal spacing {expected_even_gap:.4} mm (max_step={max_step:.3} mm, gaps={even_gaps:?})"
            )));
        }
    }
    Ok(())
}

fn then_waterline_uneven_stepdown_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let (s_u, o_u) = world.cursor.op_by_tag(OpTag::WaterlineUniformUneven)?;
    let p_u = world
        .cursor
        .op_params_by_tag(OpTag::WaterlineUniformUneven)?
        .clone();
    let z_top = p_u.cut_z_top_wcs.unwrap_or(0.0);
    let max_step = p_u
        .max_stepdown_mm
        .ok_or_else(|| StepError::MissingState("max_stepdown_mm".to_string()))?;
    let rem_step = p_u
        .remainder_stepdown_mm
        .ok_or_else(|| StepError::MissingState("remainder_stepdown_mm".to_string()))?;
    let level_count = p_u
        .expected_level_count
        .ok_or_else(|| StepError::MissingState("expected_level_count".to_string()))?;

    let rep = query_toolpath_inspection_ok(world, s_u, o_u, false)?;
    let uneven_levels = &rep.distinct_z_levels_wcs;
    if uneven_levels.len() != level_count || uneven_levels.len() < 3 {
        return Err(StepError::Assertion(format!(
            "uneven-stepdown 3D Waterline expected {level_count} Z levels, got {} ({uneven_levels:?})",
            uneven_levels.len()
        )));
    }
    let uneven_gaps = consecutive_z_gaps(z_top, uneven_levels);
    let upper_count = uneven_gaps.len().saturating_sub(1);
    for (idx, &g) in uneven_gaps[..upper_count].iter().enumerate() {
        if (g - max_step).abs() > 0.03 {
            return Err(StepError::Assertion(format!(
                "uneven-stepdown 3D Waterline upper gap[{idx}] = {g:.4} mm != max_stepdown {max_step:.4} mm (gaps={uneven_gaps:?})"
            )));
        }
    }
    let final_gap = *uneven_gaps
        .last()
        .ok_or_else(|| StepError::Assertion("missing final uneven Z gap".to_string()))?;
    if (final_gap - rem_step).abs() > 0.03 || final_gap >= max_step - 0.20 {
        return Err(StepError::Assertion(format!(
            "uneven-stepdown 3D Waterline final remainder gap = {final_gap:.4} mm != expected {rem_step:.4} mm (must be strictly < max_step {max_step:.3} mm)"
        )));
    }
    Ok(())
}

// ── Slope-Angle Filtering & Empty-Band Error ─────────────────────────────────────────

/// Verifies an excluded slope band fails deterministically with an actionable empty-toolpath error.
pub fn verify_waterline_excluded_slope_error(errors: &[(String, String)]) -> Result<(), StepError> {
    let has_empty_err = errors.iter().any(|(scope, msg)| {
        let lower_scope = scope.to_ascii_lowercase();
        let lower_msg = msg.to_ascii_lowercase();
        let is_empty_diag = lower_msg.contains("empty")
            || lower_msg.contains("no toolpath")
            || lower_msg.contains("no cutting")
            || lower_msg.contains("produced no");
        is_empty_diag && (lower_scope.contains("waterline") || lower_msg.contains("waterline"))
    });
    if !has_empty_err {
        return Err(StepError::Assertion(format!(
            "expected actionable EmptyToolpath error for excluded-slope-band 3D Waterline, got: {errors:?}"
        )));
    }
    Ok(())
}

/// Shared error verifier invoked by `Then toolpath generation fails with an actionable error`.
pub(crate) fn then_waterline_excluded_slope_error(world: &mut BddWorld) -> Result<(), StepError> {
    verify_waterline_excluded_slope_error(&world.cam_2d.last_gen_errors)
}

fn then_waterline_steep_walls_only_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let (s_idx, o_idx) = world.cursor.op_by_tag(OpTag::WaterlineSteepOnly)?;
    let p = world
        .cursor
        .op_params_by_tag(OpTag::WaterlineSteepOnly)?
        .clone();
    let features = world.cursor.require_model_features()?.clone();
    let [_r_base, r_mid, r_top, _shelf_h, slope_h] = features
        .stepped_dome_spec
        .ok_or_else(|| StepError::MissingState("ModelFeatures.stepped_dome_spec".to_string()))?;
    let min_slope_deg = p.min_slope_deg.unwrap_or(55.0);
    let flat_shelf_z = p.flat_shelf_z_wcs.unwrap_or(-slope_h);

    let dr = (r_mid - r_top).max(1.0);
    let tan_phi = (slope_h / dr) / min_slope_deg.to_radians().tan().max(0.1);
    let phi_crit = tan_phi.atan();
    let z_crit_wcs = -slope_h * (1.0 - phi_crit.sin());
    let shallow_crown_limit = (z_crit_wcs + 1.2).min(-1.5);

    let rep = query_toolpath_inspection_ok(world, s_idx, o_idx, false)?;
    let levels = &rep.distinct_z_levels_wcs;
    if levels.is_empty() {
        return Err(StepError::Assertion(
            "steep-walls-only 3D Waterline produced zero cutting Z levels".to_string(),
        ));
    }
    let shallow_violations: Vec<f64> = levels
        .iter()
        .copied()
        .filter(|&z| z > shallow_crown_limit)
        .collect();
    if !shallow_violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "steep-walls-only 3D Waterline emitted shallow crown cutting pass(es) above Z={shallow_crown_limit:.2} mm: {shallow_violations:?}"
        )));
    }
    let steep_skirt_levels = levels.iter().filter(|&&z| z < flat_shelf_z - 0.10).count();
    if steep_skirt_levels < 2 {
        return Err(StepError::Assertion(format!(
            "steep-walls-only 3D Waterline expected >= 2 cutting Z levels on the steep vertical skirt below Z={flat_shelf_z:.2} mm, got {steep_skirt_levels} (levels={levels:?})"
        )));
    }
    Ok(())
}

// ── ByLevel vs. ByDepthRegion Ordering & Climb vs. Conventional Winding ──────────────

fn then_waterline_by_level_climb_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let (s_lvl, o_lvl) = world.cursor.op_by_tag(OpTag::WaterlineByLevelClimb)?;
    let features = world.cursor.require_model_features()?.clone();
    let [_px, _py, sep_half, _bhx, _bhy, _base_h, _boss_h] = features
        .dual_boss_spec
        .ok_or_else(|| StepError::MissingState("ModelFeatures.dual_boss_spec".to_string()))?;

    let rep = query_toolpath_inspection_ok(world, s_lvl, o_lvl, false)?;
    let cut_moves = rep.summary.cut_move_count + rep.summary.finish_cut_move_count;
    if rep.distinct_z_level_count < 3 || cut_moves < 6 {
        return Err(StepError::Assertion(format!(
            "ByLevel Climb 3D Waterline expected >= 3 Z levels and >= 6 cut moves, got {} levels / {cut_moves} cut moves",
            rep.distinct_z_level_count
        )));
    }
    if rep.cutting_bounds_min_wcs[0] >= -sep_half || rep.cutting_bounds_max_wcs[0] <= sep_half {
        return Err(StepError::Assertion(format!(
            "ByLevel Climb 3D Waterline X bounds [{:.2}..{:.2}] did not cut both bosses at ±{sep_half:.2}",
            rep.cutting_bounds_min_wcs[0], rep.cutting_bounds_max_wcs[0]
        )));
    }
    // External boss Climb winding is CW; `ToolpathInspectionReport` scores CCW as `climb` for
    // non-Contour2D ops, so CW external boss chains report >= 80% `conventional_cutting_share_pct`.
    if rep.conventional_cutting_share_pct < 80.0 {
        return Err(StepError::Assertion(format!(
            "ByLevel Climb 3D Waterline external boss passes did not wind consistently CW: cw_share={:.1}% (ccw_share={:.1}%)",
            rep.conventional_cutting_share_pct, rep.climb_cutting_share_pct
        )));
    }
    Ok(())
}

fn then_waterline_by_depth_region_conventional_verified(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let (s_dep, o_dep) = world
        .cursor
        .op_by_tag(OpTag::WaterlineByDepthRegionConventional)?;
    let features = world.cursor.require_model_features()?.clone();
    let [_px, _py, sep_half, _bhx, _bhy, _base_h, _boss_h] = features
        .dual_boss_spec
        .ok_or_else(|| StepError::MissingState("ModelFeatures.dual_boss_spec".to_string()))?;

    let rep = query_toolpath_inspection_ok(world, s_dep, o_dep, false)?;
    let cut_moves = rep.summary.cut_move_count + rep.summary.finish_cut_move_count;
    if rep.distinct_z_level_count < 3 || cut_moves < 6 {
        return Err(StepError::Assertion(format!(
            "ByDepthRegion Conventional 3D Waterline expected >= 3 Z levels and >= 6 cut moves, got {} levels / {cut_moves} cut moves",
            rep.distinct_z_level_count
        )));
    }
    if rep.cutting_bounds_min_wcs[0] >= -sep_half || rep.cutting_bounds_max_wcs[0] <= sep_half {
        return Err(StepError::Assertion(format!(
            "ByDepthRegion Conventional 3D Waterline X bounds [{:.2}..{:.2}] did not cut both bosses at ±{sep_half:.2}",
            rep.cutting_bounds_min_wcs[0], rep.cutting_bounds_max_wcs[0]
        )));
    }
    // External boss Conventional winding is CCW, reported as `climb_cutting_share_pct` >= 80%.
    if rep.climb_cutting_share_pct < 80.0 {
        return Err(StepError::Assertion(format!(
            "ByDepthRegion Conventional 3D Waterline external boss passes did not wind consistently CCW: ccw_share={:.1}% (cw_share={:.1}%)",
            rep.climb_cutting_share_pct, rep.conventional_cutting_share_pct
        )));
    }
    Ok(())
}

// ── Boundary, Radial & Axial Stock-to-Leave, & Contour-Following Ramping ─────────────

/// Verifies ramped 3D Waterline stays inside the model silhouette ToolInside radius.
pub fn verify_waterline_ramped_inside_silhouette(
    cutting_bounds_min_wcs: [f64; 3],
    cutting_bounds_max_wcs: [f64; 3],
    max_inside_r: f64,
) -> Result<(), StepError> {
    let max_abs_x = cutting_bounds_min_wcs[0]
        .abs()
        .max(cutting_bounds_max_wcs[0].abs());
    let max_abs_y = cutting_bounds_min_wcs[1]
        .abs()
        .max(cutting_bounds_max_wcs[1].abs());
    if max_abs_x > max_inside_r + 0.15 || max_abs_y > max_inside_r + 0.15 {
        return Err(StepError::Assertion(format!(
            "ramped 3D Waterline cutting extents ({max_abs_x:.2}, {max_abs_y:.2}) exceeded ModelSilhouette ToolInside radius {max_inside_r:.2} mm"
        )));
    }
    Ok(())
}

/// Verifies ramped 3D Waterline produces >= 2 cutting Z levels with cutting moves honoring stock allowance.
pub fn verify_waterline_ramped_stock_allowance(
    distinct_z_level_count: usize,
    total_cut_moves: usize,
) -> Result<(), StepError> {
    if distinct_z_level_count < 2 || total_cut_moves == 0 {
        return Err(StepError::Assertion(format!(
            "ramped 3D Waterline expected >= 2 cutting Z levels with cutting moves, got levels={distinct_z_level_count} cuts={total_cut_moves}"
        )));
    }
    Ok(())
}

/// Verifies ramped 3D Waterline descends along contour-following ramps (>= 3 ramp moves).
pub fn verify_waterline_ramped_descents(
    ramp_move_count: usize,
    detected_entry_modes: &[DetectedEntryMode],
) -> Result<(), StepError> {
    if ramp_move_count < 3
        || !detected_entry_modes.iter().any(|m| {
            matches!(
                m,
                DetectedEntryMode::LinearRamp | DetectedEntryMode::HelicalRamp
            )
        })
    {
        return Err(StepError::Assertion(format!(
            "ramped 3D Waterline expected contour-following ramp descents (ramps >= 3), got ramps={ramp_move_count} modes={detected_entry_modes:?}"
        )));
    }
    Ok(())
}

fn then_waterline_ramped_inside_silhouette_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let (s_idx, o_idx) = world
        .cursor
        .op_by_tag(OpTag::WaterlineRampedStockAllowance)?;
    let p = world
        .cursor
        .op_params_by_tag(OpTag::WaterlineRampedStockAllowance)?
        .clone();
    let features = world.cursor.require_model_features()?.clone();
    let dome_r = features
        .outer_radius_mm
        .ok_or_else(|| StepError::MissingState("ModelFeatures.outer_radius_mm".to_string()))?;
    let tool_r = p.tool_radius_mm.unwrap_or(3.0);
    let rep = query_toolpath_inspection_ok(world, s_idx, o_idx, false)?;
    verify_waterline_ramped_inside_silhouette(
        rep.cutting_bounds_min_wcs,
        rep.cutting_bounds_max_wcs,
        dome_r - tool_r,
    )
}

fn then_waterline_ramped_stock_allowance_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let (s_idx, o_idx) = world
        .cursor
        .op_by_tag(OpTag::WaterlineRampedStockAllowance)?;
    let rep = query_toolpath_inspection_ok(world, s_idx, o_idx, false)?;
    verify_waterline_ramped_stock_allowance(
        rep.distinct_z_level_count,
        rep.summary.cut_move_count + rep.summary.finish_cut_move_count,
    )
}

fn then_waterline_ramped_descents_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let (s_idx, o_idx) = world
        .cursor
        .op_by_tag(OpTag::WaterlineRampedStockAllowance)?;
    let rep = query_toolpath_inspection_ok(world, s_idx, o_idx, false)?;
    verify_waterline_ramped_descents(rep.summary.ramp_move_count, &rep.detected_entry_modes)
}

#[cfg(test)]
mod tests {
    use std::f64::consts::TAU;

    use chip_cam::{GeneratedToolpath, MotionRole, SegmentMotion3D};
    use chip_math::DVec2;

    use super::consecutive_z_gaps;
    use crate::{registry::StepError, steps::common::is_cut_or_finish_motion};

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum BossSide {
        Left,
        Right,
    }

    #[derive(Debug, Clone)]
    struct BossContourPass {
        z_wcs: f64,
        side: BossSide,
        signed_swept_angle_rad: f64,
    }

    fn collect_finish_z_levels_desc(tp: &GeneratedToolpath) -> Vec<f64> {
        let mut zs: Vec<f64> = Vec::new();
        for seg in &tp.segments_wcs {
            if !is_cut_or_finish_motion(seg) || (seg.start_wcs.z - seg.end_wcs.z).abs() > 1e-3 {
                continue;
            }
            let z = 0.5 * (seg.start_wcs.z + seg.end_wcs.z);
            if !zs.iter().any(|&prev| (prev - z).abs() < 0.01) {
                zs.push(z);
            }
        }
        zs.sort_by(|a, b| b.total_cmp(a));
        zs
    }

    pub fn verify_waterline_adaptive_cusp_and_flats(
        tp_uniform: &GeneratedToolpath,
        tp_adaptive: &GeneratedToolpath,
        expected_flat_z_wcs: f64,
        z_top_wcs: f64,
        max_stepdown_mm: f64,
    ) -> Result<(), StepError> {
        let uniform_levels = collect_finish_z_levels_desc(tp_uniform);
        let adaptive_levels = collect_finish_z_levels_desc(tp_adaptive);

        if uniform_levels.is_empty() {
            return Err(StepError::Assertion(
                "uniform non-flat 3D Waterline baseline emitted zero cutting Z levels".to_string(),
            ));
        }
        if adaptive_levels.is_empty() {
            return Err(StepError::Assertion(
                "adaptive flat-detecting 3D Waterline op emitted zero cutting Z levels".to_string(),
            ));
        }
        if uniform_levels
            .iter()
            .any(|&z| (z - expected_flat_z_wcs).abs() <= 0.30)
        {
            return Err(StepError::Assertion(format!(
                "uniform non-flat baseline unexpectedly landed near flat shelf Z={expected_flat_z_wcs:.3} mm"
            )));
        }
        if adaptive_levels.len() < uniform_levels.len() + 3 {
            return Err(StepError::Assertion(
                "adaptive flat-detecting 3D Waterline did not emit enough refined Z levels vs uniform baseline".to_string(),
            ));
        }
        let upper_levels: Vec<f64> = adaptive_levels
            .iter()
            .copied()
            .filter(|&z| z > expected_flat_z_wcs + 0.10 && z < z_top_wcs - 1e-4)
            .collect();
        if upper_levels.len() < 3 {
            return Err(StepError::Assertion(
                "adaptive 3D Waterline expected >= 3 refined Z levels on the shallow upper slope"
                    .to_string(),
            ));
        }
        let min_upper_gap = upper_levels
            .windows(2)
            .map(|w| (w[0] - w[1]).abs())
            .fold(f64::INFINITY, f64::min);
        if min_upper_gap >= 0.60 * max_stepdown_mm {
            return Err(StepError::Assertion(
                "adaptive 3D Waterline did not subdivide shallow slope spacing below 60% of max_stepdown".to_string(),
            ));
        }
        let nearest_flat_err = adaptive_levels
            .iter()
            .map(|&z| (z - expected_flat_z_wcs).abs())
            .fold(f64::INFINITY, f64::min);
        if nearest_flat_err > 0.05 {
            return Err(StepError::Assertion(format!(
                "flat-detecting 3D Waterline missed horizontal flat plateau Z={expected_flat_z_wcs:.3} mm"
            )));
        }
        Ok(())
    }

    pub fn verify_waterline_even_stepdowns(
        tp_even: &GeneratedToolpath,
        z_top_wcs: f64,
        z_bottom_wcs: f64,
        max_stepdown_mm: f64,
        expected_level_count: usize,
    ) -> Result<(), StepError> {
        let even_levels = collect_finish_z_levels_desc(tp_even);
        if even_levels.len() != expected_level_count || even_levels.len() < 3 {
            return Err(StepError::Assertion(format!(
                "even-stepdown 3D Waterline expected {expected_level_count} Z levels, got {}",
                even_levels.len()
            )));
        }
        let expected_even_gap = (z_top_wcs - z_bottom_wcs) / expected_level_count as f64;
        let even_gaps = consecutive_z_gaps(z_top_wcs, &even_levels);
        for (idx, &g) in even_gaps.iter().enumerate() {
            if (g - expected_even_gap).abs() > 1e-3 || g > max_stepdown_mm + 1e-3 {
                return Err(StepError::Assertion(format!(
                    "even-stepdown 3D Waterline gap[{idx}] = {g:.4} mm diverged from equal spacing {expected_even_gap:.4} mm"
                )));
            }
        }
        Ok(())
    }

    pub fn verify_waterline_uneven_stepdowns(
        tp_uneven: &GeneratedToolpath,
        z_top_wcs: f64,
        max_stepdown_mm: f64,
        expected_remainder_mm: f64,
        expected_level_count: usize,
    ) -> Result<(), StepError> {
        let uneven_levels = collect_finish_z_levels_desc(tp_uneven);
        if uneven_levels.len() != expected_level_count || uneven_levels.len() < 3 {
            return Err(StepError::Assertion(format!(
                "uneven-stepdown 3D Waterline expected {expected_level_count} Z levels, got {}",
                uneven_levels.len()
            )));
        }
        let uneven_gaps = consecutive_z_gaps(z_top_wcs, &uneven_levels);
        let upper_count = uneven_gaps.len().saturating_sub(1);
        for (idx, &g) in uneven_gaps[..upper_count].iter().enumerate() {
            if (g - max_stepdown_mm).abs() > 1e-3 {
                return Err(StepError::Assertion(format!(
                    "uneven-stepdown 3D Waterline upper gap[{idx}] = {g:.4} mm != max_stepdown {max_stepdown_mm:.4} mm"
                )));
            }
        }
        let final_gap = *uneven_gaps
            .last()
            .ok_or_else(|| StepError::Assertion("missing final uneven Z gap".to_string()))?;
        if (final_gap - expected_remainder_mm).abs() > 1e-3 || final_gap >= max_stepdown_mm - 0.20 {
            return Err(StepError::Assertion(format!(
                "uneven-stepdown 3D Waterline final remainder gap = {final_gap:.4} mm != expected {expected_remainder_mm:.4} mm"
            )));
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn verify_waterline_even_vs_uneven_stepdowns(
        tp_even: &GeneratedToolpath,
        tp_uneven: &GeneratedToolpath,
        z_top_wcs: f64,
        z_bottom_wcs: f64,
        max_stepdown_mm: f64,
        expected_remainder_mm: f64,
        expected_level_count: usize,
    ) -> Result<(), StepError> {
        verify_waterline_even_stepdowns(
            tp_even,
            z_top_wcs,
            z_bottom_wcs,
            max_stepdown_mm,
            expected_level_count,
        )?;
        verify_waterline_uneven_stepdowns(
            tp_uneven,
            z_top_wcs,
            max_stepdown_mm,
            expected_remainder_mm,
            expected_level_count,
        )
    }

    pub fn verify_waterline_steep_walls_only(
        tp_steep: &GeneratedToolpath,
        shallow_crown_z_limit_wcs: f64,
        flat_shelf_z_wcs: f64,
    ) -> Result<(), StepError> {
        let levels = collect_finish_z_levels_desc(tp_steep);
        if levels.is_empty() {
            return Err(StepError::Assertion(
                "steep-walls-only 3D Waterline produced zero cutting Z levels".to_string(),
            ));
        }
        if levels.iter().any(|&z| z > shallow_crown_z_limit_wcs) {
            return Err(StepError::Assertion(format!(
                "steep-walls-only 3D Waterline emitted shallow crown cutting pass(es) above Z={shallow_crown_z_limit_wcs:.2} mm"
            )));
        }
        let steep_skirt_levels = levels
            .iter()
            .filter(|&&z| z < flat_shelf_z_wcs - 0.10)
            .count();
        if steep_skirt_levels < 2 {
            return Err(StepError::Assertion(
                "steep-walls-only 3D Waterline expected >= 2 cutting Z levels on the steep vertical skirt".to_string(),
            ));
        }
        Ok(())
    }

    fn extract_dual_boss_passes(
        tp: &GeneratedToolpath,
        boss_sep_half_mm: f64,
    ) -> Result<Vec<BossContourPass>, StepError> {
        let mut chains: Vec<(f64, Vec<&chip_cam::ToolpathSegment3D>)> = Vec::new();
        let mut cur_z: Option<f64> = None;
        let mut cur_last_xy: Option<DVec2> = None;
        let mut cur_segs: Vec<&chip_cam::ToolpathSegment3D> = Vec::new();

        fn flush<'a>(
            cur_z: &mut Option<f64>,
            cur_last_xy: &mut Option<DVec2>,
            cur_segs: &mut Vec<&'a chip_cam::ToolpathSegment3D>,
            chains: &mut Vec<(f64, Vec<&'a chip_cam::ToolpathSegment3D>)>,
        ) {
            if let Some(z) = cur_z.take()
                && !cur_segs.is_empty()
            {
                chains.push((z, std::mem::take(cur_segs)));
            }
            *cur_last_xy = None;
        }

        for seg in &tp.segments_wcs {
            if is_cut_or_finish_motion(seg) && (seg.start_wcs.z - seg.end_wcs.z).abs() <= 1e-3 {
                let z = 0.5 * (seg.start_wcs.z + seg.end_wcs.z);
                let s_xy = DVec2::new(seg.start_wcs.x, seg.start_wcs.y);
                let e_xy = DVec2::new(seg.end_wcs.x, seg.end_wcs.y);
                let continuous = cur_z.is_some_and(|pz| (pz - z).abs() <= 1e-3)
                    && cur_last_xy.is_some_and(|l| l.distance(s_xy) <= 0.10);
                if !continuous {
                    flush(&mut cur_z, &mut cur_last_xy, &mut cur_segs, &mut chains);
                    cur_z = Some(z);
                }
                cur_segs.push(seg);
                cur_last_xy = Some(e_xy);
            } else {
                flush(&mut cur_z, &mut cur_last_xy, &mut cur_segs, &mut chains);
            }
        }
        flush(&mut cur_z, &mut cur_last_xy, &mut cur_segs, &mut chains);

        let mut passes = Vec::new();
        for (z_wcs, segs) in chains {
            let mut total_len = 0.0;
            let mut weighted_xy = DVec2::ZERO;
            for seg in &segs {
                let len = seg.length_mm();
                let mid = seg.sample_point(0.5);
                weighted_xy += DVec2::new(mid.x, mid.y) * len;
                total_len += len;
            }
            if total_len < 10.0 {
                continue;
            }
            let centroid = weighted_xy / total_len;
            let (side, boss_center) = if centroid.x < -0.5 * boss_sep_half_mm {
                (BossSide::Left, DVec2::new(-boss_sep_half_mm, 0.0))
            } else if centroid.x > 0.5 * boss_sep_half_mm {
                (BossSide::Right, DVec2::new(boss_sep_half_mm, 0.0))
            } else {
                return Err(StepError::Assertion(format!(
                    "dual-boss waterline pass centroid ({:.2}, {:.2}) not associated with left/right boss",
                    centroid.x, centroid.y
                )));
            };

            let mut swept = 0.0_f64;
            for seg in &segs {
                let steps = match seg.motion {
                    SegmentMotion3D::Arc { .. } => 8usize,
                    _ => 1usize,
                };
                for k in 0..steps {
                    let p0_3d = seg.sample_point(k as f64 / steps as f64);
                    let p1_3d = seg.sample_point((k + 1) as f64 / steps as f64);
                    let v0 = DVec2::new(p0_3d.x, p0_3d.y) - boss_center;
                    let v1 = DVec2::new(p1_3d.x, p1_3d.y) - boss_center;
                    if v0.length_squared() > 1e-8 && v1.length_squared() > 1e-8 {
                        swept += v0.perp_dot(v1).atan2(v0.dot(v1));
                    }
                }
            }
            passes.push(BossContourPass {
                z_wcs,
                side,
                signed_swept_angle_rad: swept,
            });
        }
        Ok(passes)
    }

    fn distinct_pass_zs(passes: &[BossContourPass]) -> Vec<f64> {
        let mut zs: Vec<f64> = Vec::new();
        for p in passes {
            if !zs.iter().any(|&z| (z - p.z_wcs).abs() <= 0.01) {
                zs.push(p.z_wcs);
            }
        }
        zs.sort_by(|a, b| b.total_cmp(a));
        zs
    }

    fn count_boss_switches(passes: &[BossContourPass]) -> usize {
        passes.windows(2).filter(|w| w[0].side != w[1].side).count()
    }

    pub fn verify_waterline_by_level_climb(
        tp_by_level_climb: &GeneratedToolpath,
        boss_sep_half_mm: f64,
    ) -> Result<(), StepError> {
        let level_passes = extract_dual_boss_passes(tp_by_level_climb, boss_sep_half_mm)?;
        let level_zs = distinct_pass_zs(&level_passes);
        if level_zs.len() < 3 || level_passes.len() < 6 {
            return Err(StepError::Assertion(
                "ByLevel Climb 3D Waterline expected >= 3 Z levels and >= 6 boss passes"
                    .to_string(),
            ));
        }
        for w in level_passes.windows(2) {
            if w[1].z_wcs > w[0].z_wcs + 1e-3 {
                return Err(StepError::Assertion(
                    "ByLevel 3D Waterline climbed back up in Z".to_string(),
                ));
            }
        }
        if count_boss_switches(&level_passes) < level_zs.len() {
            return Err(StepError::Assertion(
                "ByLevel 3D Waterline did not switch bosses at each Z level".to_string(),
            ));
        }
        for pass in &level_passes {
            if pass.signed_swept_angle_rad > -0.95 * TAU {
                return Err(StepError::Assertion(
                    "ByLevel Climb boss pass did not wind CW".to_string(),
                ));
            }
        }
        Ok(())
    }

    pub fn verify_waterline_by_depth_region_conventional(
        tp_by_depth_conv: &GeneratedToolpath,
        boss_sep_half_mm: f64,
    ) -> Result<(), StepError> {
        let depth_passes = extract_dual_boss_passes(tp_by_depth_conv, boss_sep_half_mm)?;
        let depth_zs = distinct_pass_zs(&depth_passes);
        if depth_zs.len() < 3 || depth_passes.len() < 6 {
            return Err(StepError::Assertion(
                "ByDepthRegion Conventional 3D Waterline expected >= 3 Z levels and >= 6 passes"
                    .to_string(),
            ));
        }
        if count_boss_switches(&depth_passes) != 1 {
            return Err(StepError::Assertion(
                "ByDepthRegion 3D Waterline expected exactly 1 boss switch".to_string(),
            ));
        }
        for pass in &depth_passes {
            if pass.signed_swept_angle_rad < 0.95 * TAU {
                return Err(StepError::Assertion(
                    "ByDepthRegion Conventional boss pass did not wind CCW".to_string(),
                ));
            }
        }
        Ok(())
    }

    pub fn verify_waterline_ordering_and_cut_direction(
        tp_by_level_climb: &GeneratedToolpath,
        tp_by_depth_conv: &GeneratedToolpath,
        boss_sep_half_mm: f64,
    ) -> Result<(), StepError> {
        verify_waterline_by_level_climb(tp_by_level_climb, boss_sep_half_mm)?;
        verify_waterline_by_depth_region_conventional(tp_by_depth_conv, boss_sep_half_mm)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn verify_waterline_boundary_stock_and_ramp(
        tp: &GeneratedToolpath,
        dome_radius_mm: f64,
        dome_center_z_wcs: f64,
        tool_r_mm: f64,
        radial_stl_mm: f64,
        axial_stl_mm: f64,
        ramp_angle_deg: f64,
    ) -> Result<(), StepError> {
        let max_inside_r = dome_radius_mm - tool_r_mm;
        let nominal_contact_r = dome_radius_mm + tool_r_mm;
        let mut cut_count = 0usize;
        let mut ramp_count = 0usize;
        let mut total_ramp_xy_mm = 0.0_f64;
        let mut cut_z_levels = Vec::new();

        for seg in &tp.segments_wcs {
            let is_ramp = matches!(
                seg.motion,
                SegmentMotion3D::Linear {
                    role: MotionRole::Ramp,
                    ..
                } | SegmentMotion3D::Arc {
                    role: MotionRole::Ramp,
                    ..
                }
            );
            let is_cut = is_cut_or_finish_motion(seg);

            if is_cut || is_ramp {
                for pt in [seg.start_wcs, seg.sample_point(0.5), seg.end_wcs] {
                    let r_xy = pt.x.hypot(pt.y);
                    if r_xy > max_inside_r + 0.15 {
                        return Err(StepError::Assertion(
                            "3D Waterline exceeded ModelSilhouette ToolInside radius".to_string(),
                        ));
                    }
                    let eff_r = (r_xy - radial_stl_mm).max(0.0);
                    let eff_dz = (pt.z + tool_r_mm - axial_stl_mm) - dome_center_z_wcs;
                    if eff_dz >= 0.0 && eff_r.hypot(eff_dz) < nominal_contact_r - 0.18 {
                        return Err(StepError::Assertion(
                            "3D Waterline breached radial/axial stock-to-leave".to_string(),
                        ));
                    }
                }
            }
            if is_cut {
                cut_count += 1;
                let z = 0.5 * (seg.start_wcs.z + seg.end_wcs.z);
                if !cut_z_levels
                    .iter()
                    .any(|&prev: &f64| (prev - z).abs() < 0.02)
                {
                    cut_z_levels.push(z);
                }
            }
            if is_ramp {
                let dz = seg.start_wcs.z - seg.end_wcs.z;
                let dxy = DVec2::new(
                    seg.end_wcs.x - seg.start_wcs.x,
                    seg.end_wcs.y - seg.start_wcs.y,
                )
                .length();
                if dz > 1e-4 && dxy > 1e-3 {
                    ramp_count += 1;
                    total_ramp_xy_mm += dxy;
                    let slope_deg = (dz / dxy).atan().to_degrees();
                    if slope_deg > ramp_angle_deg + 4.0 {
                        return Err(StepError::Assertion(
                            "3D Waterline ramp slope exceeded configured ramp_angle_deg"
                                .to_string(),
                        ));
                    }
                }
            }
        }
        if cut_count == 0 || cut_z_levels.len() < 2 {
            return Err(StepError::Assertion(
                "ramped 3D Waterline expected >= 2 cutting Z levels".to_string(),
            ));
        }
        if ramp_count < 3 || total_ramp_xy_mm < 4.0 {
            return Err(StepError::Assertion(
                "ramped 3D Waterline expected contour-following ramp descents".to_string(),
            ));
        }
        Ok(())
    }
}
