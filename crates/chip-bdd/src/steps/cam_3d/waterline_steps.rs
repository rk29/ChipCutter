//! `Then` verification steps and pure `verify_*` helpers for 3D Waterline / Z-Level Machining
//! (`behavior/cam/waterline_3d_machining.feature`):
//! - Adaptive cusp-limited stepdowns & exact horizontal flat-plateau detection
//! - Non-adaptive `even_stepdowns = true` vs. fixed `max_stepdown` with final remainder level
//! - Slope-angle filtering (`min_slope_deg`..`max_slope_deg`) & empty-band `EmptyToolpath` error
//! - `ByLevel` vs. `ByDepthRegion` ordering & `Climb` vs. `Conventional` external boss winding
//! - `ModelSilhouette` + `ToolInside`, radial & axial stock-to-leave, and contour-following ramps

use std::f64::consts::TAU;

use chip_cam::{GeneratedToolpath, MotionRole, SegmentMotion3D};
use chip_math::DVec2;

use crate::{
    context::OpTag,
    registry::{StepError, StepRegistry},
    steps::common::{cached_toolpath, is_cut_or_finish_motion},
    world::BddWorld,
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
        "the ramped 3D Waterline operation stays inside the model silhouette, preserves radial and axial stock-to-leave, and descends smoothly along contour-following ramps",
        then_waterline_boundary_stock_and_ramp_verified,
    );
}

// ── Scenario 1: Adaptive Cusp-Limited Stepdowns & Flat-Plateau Detection ─────────────────────────

/// Verifies adaptive cusp-limited + flat-detecting `Waterline3D` emits strictly more Z levels
/// than a uniform non-flat baseline, refines spacing on the shallow upper slope strictly below
/// `max_stepdown_mm`, and places an exact cutting Z level on `expected_flat_z_wcs` (`<= 0.05 mm`).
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

    let uniform_hit_flat = uniform_levels
        .iter()
        .any(|&z| (z - expected_flat_z_wcs).abs() <= 0.30);
    if uniform_hit_flat {
        return Err(StepError::Assertion(format!(
            "uniform non-flat baseline unexpectedly landed near flat shelf Z={expected_flat_z_wcs:.3} mm (levels={uniform_levels:?})"
        )));
    }

    if adaptive_levels.len() < uniform_levels.len() + 3 {
        return Err(StepError::Assertion(format!(
            "adaptive flat-detecting 3D Waterline did not emit enough refined Z levels vs uniform baseline: adaptive={} ({adaptive_levels:?}) vs uniform={} ({uniform_levels:?})",
            adaptive_levels.len(),
            uniform_levels.len(),
        )));
    }

    // Verify shallow upper slope above the flat plateau has subdivided gaps strictly < 0.6 * max_stepdown
    let upper_levels: Vec<f64> = adaptive_levels
        .iter()
        .copied()
        .filter(|&z| z > expected_flat_z_wcs + 0.10 && z < z_top_wcs - 1e-4)
        .collect();
    if upper_levels.len() < 3 {
        return Err(StepError::Assertion(format!(
            "adaptive 3D Waterline expected >= 3 refined Z levels on the shallow upper slope above Z={expected_flat_z_wcs:.2} mm, got {upper_levels:?}"
        )));
    }
    let min_upper_gap = upper_levels
        .windows(2)
        .map(|w| (w[0] - w[1]).abs())
        .fold(f64::INFINITY, f64::min);
    if min_upper_gap >= 0.60 * max_stepdown_mm {
        return Err(StepError::Assertion(format!(
            "adaptive 3D Waterline did not subdivide shallow slope spacing below 60% of max_stepdown ({max_stepdown_mm:.2} mm): min_gap={min_upper_gap:.3} mm (upper_levels={upper_levels:?})"
        )));
    }

    // Verify exact Z level hits the horizontal flat plateau within <= 0.05 mm
    let nearest_flat_err = adaptive_levels
        .iter()
        .map(|&z| (z - expected_flat_z_wcs).abs())
        .fold(f64::INFINITY, f64::min);
    if nearest_flat_err > 0.05 {
        return Err(StepError::Assertion(format!(
            "flat-detecting 3D Waterline missed horizontal flat plateau Z={expected_flat_z_wcs:.3} mm (nearest error={nearest_flat_err:.3} mm, levels={adaptive_levels:?})"
        )));
    }

    Ok(())
}

fn then_waterline_adaptive_cusp_and_flats_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let (s_u, o_u) = world.cursor.op_by_tag(OpTag::WaterlineUniformNoFlats)?;
    let (s_a, o_a) = world.cursor.op_by_tag(OpTag::WaterlineAdaptiveFlats)?;
    let p_a = world
        .cursor
        .op_params_by_tag(OpTag::WaterlineAdaptiveFlats)?;
    let flat_z = p_a
        .flat_shelf_z_wcs
        .ok_or_else(|| StepError::MissingState("flat_shelf_z_wcs".to_string()))?;
    let z_top = p_a.cut_z_top_wcs.unwrap_or(0.0);
    let max_step = p_a
        .max_stepdown_mm
        .ok_or_else(|| StepError::MissingState("max_stepdown_mm".to_string()))?;

    let tp_uniform = cached_toolpath(world, s_u, o_u, "uniform-stepdown-no-flats-waterline")?;
    let tp_adaptive = cached_toolpath(world, s_a, o_a, "adaptive-cusp-and-detect-flats-waterline")?;

    verify_waterline_adaptive_cusp_and_flats(&tp_uniform, &tp_adaptive, flat_z, z_top, max_step)
}

// ── Scenario 2: Uniform Even vs. Uneven Stepdowns ────────────────────────────────────────────────

/// Verifies `even_stepdowns = true` divides `[z_top_wcs, z_bottom_wcs]` into equal Z gaps
/// (`<= max_stepdown_mm`).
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
            "even-stepdown 3D Waterline expected {expected_level_count} Z levels, got {} ({even_levels:?})",
            even_levels.len()
        )));
    }
    let span = z_top_wcs - z_bottom_wcs;
    let expected_even_gap = span / expected_level_count as f64;
    let even_gaps = consecutive_z_gaps(z_top_wcs, &even_levels);
    for (idx, &g) in even_gaps.iter().enumerate() {
        if (g - expected_even_gap).abs() > 1e-3 || g > max_stepdown_mm + 1e-3 {
            return Err(StepError::Assertion(format!(
                "even-stepdown 3D Waterline gap[{idx}] = {g:.4} mm diverged from equal spacing {expected_even_gap:.4} mm (max_step={max_stepdown_mm:.3} mm, gaps={even_gaps:?})"
            )));
        }
    }
    Ok(())
}

/// Verifies `even_stepdowns = false` steps by `max_stepdown_mm` on every upper level with a
/// strictly shorter final remainder step `expected_remainder_mm`.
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
            "uneven-stepdown 3D Waterline expected {expected_level_count} Z levels, got {} ({uneven_levels:?})",
            uneven_levels.len()
        )));
    }
    let uneven_gaps = consecutive_z_gaps(z_top_wcs, &uneven_levels);
    let upper_count = uneven_gaps.len().saturating_sub(1);
    for (idx, &g) in uneven_gaps[..upper_count].iter().enumerate() {
        if (g - max_stepdown_mm).abs() > 1e-3 {
            return Err(StepError::Assertion(format!(
                "uneven-stepdown 3D Waterline upper gap[{idx}] = {g:.4} mm != max_stepdown {max_stepdown_mm:.4} mm (gaps={uneven_gaps:?})"
            )));
        }
    }
    let final_gap = *uneven_gaps
        .last()
        .ok_or_else(|| StepError::Assertion("missing final uneven Z gap".to_string()))?;
    if (final_gap - expected_remainder_mm).abs() > 1e-3 || final_gap >= max_stepdown_mm - 0.20 {
        return Err(StepError::Assertion(format!(
            "uneven-stepdown 3D Waterline final remainder gap = {final_gap:.4} mm != expected {expected_remainder_mm:.4} mm (must be strictly < max_step {max_stepdown_mm:.3} mm)"
        )));
    }
    Ok(())
}

/// Verifies `even_stepdowns = true` divides `[z_top_wcs, z_bottom_wcs]` into equal Z gaps
/// (`<= max_stepdown_mm`), while `even_stepdowns = false` steps by `max_stepdown_mm` on every
/// upper level with a strictly shorter final remainder step `expected_remainder_mm`.
#[cfg(test)]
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

fn then_waterline_even_stepdown_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let (s_e, o_e) = world.cursor.op_by_tag(OpTag::WaterlineUniformEven)?;
    let p_e = world.cursor.op_params_by_tag(OpTag::WaterlineUniformEven)?;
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
    let tp_even = cached_toolpath(world, s_e, o_e, "uniform-even-stepdown-waterline")?;
    verify_waterline_even_stepdowns(&tp_even, z_top, z_bottom, max_step, level_count)
}

fn then_waterline_uneven_stepdown_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let (s_u, o_u) = world.cursor.op_by_tag(OpTag::WaterlineUniformUneven)?;
    let p_u = world
        .cursor
        .op_params_by_tag(OpTag::WaterlineUniformUneven)?;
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
    let tp_uneven = cached_toolpath(world, s_u, o_u, "uniform-uneven-stepdown-waterline")?;
    verify_waterline_uneven_stepdowns(&tp_uneven, z_top, max_step, rem_step, level_count)
}

// ── Scenario 3: Slope-Angle Filtering & Empty-Band Error ─────────────────────────────────────────

/// Verifies `steep-walls-only-waterline` omits all shallow dome-crown Z levels above
/// `shallow_crown_z_limit_wcs` and cuts the steep vertical skirt below `flat_shelf_z_wcs`.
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

    let shallow_violations: Vec<f64> = levels
        .iter()
        .copied()
        .filter(|&z| z > shallow_crown_z_limit_wcs)
        .collect();
    if !shallow_violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "steep-walls-only 3D Waterline emitted shallow crown cutting pass(es) above Z={shallow_crown_z_limit_wcs:.2} mm: {shallow_violations:?}"
        )));
    }

    let steep_skirt_levels = levels
        .iter()
        .filter(|&&z| z < flat_shelf_z_wcs - 0.10)
        .count();
    if steep_skirt_levels < 2 {
        return Err(StepError::Assertion(format!(
            "steep-walls-only 3D Waterline expected >= 2 cutting Z levels on the steep vertical skirt below Z={flat_shelf_z_wcs:.2} mm, got {steep_skirt_levels} (levels={levels:?})"
        )));
    }

    Ok(())
}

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
    let p = world.cursor.op_params_by_tag(OpTag::WaterlineSteepOnly)?;
    let features = world.cursor.require_model_features()?;
    let [_r_base, r_mid, r_top, _shelf_h, slope_h] = features
        .stepped_dome_spec
        .ok_or_else(|| StepError::MissingState("ModelFeatures.stepped_dome_spec".to_string()))?;
    let min_slope_deg = p.min_slope_deg.unwrap_or(55.0);
    let flat_shelf_z = p.flat_shelf_z_wcs.unwrap_or(-slope_h);

    // Analytical slope cutoff on the quarter-ellipse dome with a conservative margin for ball contact.
    let dr = (r_mid - r_top).max(1.0);
    let tan_phi = (slope_h / dr) / min_slope_deg.to_radians().tan().max(0.1);
    let phi_crit = tan_phi.atan();
    let z_crit_wcs = -slope_h * (1.0 - phi_crit.sin());
    let shallow_crown_limit = (z_crit_wcs + 1.2).min(-1.5);

    let tp_steep = cached_toolpath(world, s_idx, o_idx, "steep-walls-only-waterline")?;
    verify_waterline_steep_walls_only(&tp_steep, shallow_crown_limit, flat_shelf_z)
}

// ── Scenario 4: ByLevel vs. ByDepthRegion Ordering & Climb vs. Conventional Winding ──────────────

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

/// Verifies `ByLevel` + `Climb` finishes each descending Z level across both bosses with CW
/// external winding (`signed_swept_angle < 0`).
pub fn verify_waterline_by_level_climb(
    tp_by_level_climb: &GeneratedToolpath,
    boss_sep_half_mm: f64,
) -> Result<(), StepError> {
    let level_passes = extract_dual_boss_passes(tp_by_level_climb, boss_sep_half_mm)?;
    let level_zs = distinct_pass_zs(&level_passes);
    if level_zs.len() < 3 || level_passes.len() < 6 {
        return Err(StepError::Assertion(format!(
            "ByLevel Climb 3D Waterline expected >= 3 Z levels and >= 6 boss passes, got {} levels / {} passes",
            level_zs.len(),
            level_passes.len()
        )));
    }
    for (idx, w) in level_passes.windows(2).enumerate() {
        if w[1].z_wcs > w[0].z_wcs + 1e-3 {
            return Err(StepError::Assertion(format!(
                "ByLevel 3D Waterline climbed back up in Z at pass transition {idx}: {:.3} -> {:.3} mm",
                w[0].z_wcs, w[1].z_wcs
            )));
        }
    }
    let level_switches = count_boss_switches(&level_passes);
    if level_switches < level_zs.len() {
        return Err(StepError::Assertion(format!(
            "ByLevel 3D Waterline expected >= {} boss switches across {} Z levels, got {level_switches} (sequence={:?})",
            level_zs.len(),
            level_zs.len(),
            level_passes
                .iter()
                .map(|p| (p.side, p.z_wcs))
                .collect::<Vec<_>>()
        )));
    }
    for (idx, pass) in level_passes.iter().enumerate() {
        if pass.signed_swept_angle_rad > -0.95 * TAU {
            return Err(StepError::Assertion(format!(
                "ByLevel Climb boss pass[{idx}] (side={:?}, Z={:.2}) did not wind CW (Climb): swept_angle={:.2} rad",
                pass.side, pass.z_wcs, pass.signed_swept_angle_rad
            )));
        }
    }
    Ok(())
}

/// Verifies `ByDepthRegion` + `Conventional` completes one boss's full Z stack before retracting
/// up to the second boss with CCW external winding (`signed_swept_angle > 0`).
pub fn verify_waterline_by_depth_region_conventional(
    tp_by_depth_conv: &GeneratedToolpath,
    boss_sep_half_mm: f64,
) -> Result<(), StepError> {
    let depth_passes = extract_dual_boss_passes(tp_by_depth_conv, boss_sep_half_mm)?;
    let depth_zs = distinct_pass_zs(&depth_passes);
    if depth_zs.len() < 3 || depth_passes.len() < 6 {
        return Err(StepError::Assertion(format!(
            "ByDepthRegion Conventional 3D Waterline expected >= 3 Z levels and >= 6 boss passes, got {} levels / {} passes",
            depth_zs.len(),
            depth_passes.len()
        )));
    }
    let depth_switches = count_boss_switches(&depth_passes);
    if depth_switches != 1 {
        return Err(StepError::Assertion(format!(
            "ByDepthRegion 3D Waterline expected exactly 1 boss switch (finish boss A stack then boss B stack), got {depth_switches} (sequence={:?})",
            depth_passes
                .iter()
                .map(|p| (p.side, p.z_wcs))
                .collect::<Vec<_>>()
        )));
    }
    let switch_idx = depth_passes
        .windows(2)
        .position(|w| w[0].side != w[1].side)
        .ok_or_else(|| {
            StepError::Assertion("ByDepthRegion missing transition between bosses".to_string())
        })?;
    let first_stack = &depth_passes[..=switch_idx];
    let second_stack = &depth_passes[switch_idx + 1..];
    if first_stack.len() < 3 || second_stack.len() < 3 {
        return Err(StepError::Assertion(format!(
            "ByDepthRegion expected >= 3 descending passes per boss stack, got first={}, second={}",
            first_stack.len(),
            second_stack.len()
        )));
    }
    if second_stack[0].z_wcs <= first_stack[switch_idx].z_wcs + 1.0 {
        return Err(StepError::Assertion(format!(
            "ByDepthRegion did not reset back to top Z level on second boss: {:.3} -> {:.3} mm",
            first_stack[switch_idx].z_wcs, second_stack[0].z_wcs
        )));
    }
    for stack in [first_stack, second_stack] {
        for w in stack.windows(2) {
            if w[1].z_wcs >= w[0].z_wcs - 1e-3 {
                return Err(StepError::Assertion(format!(
                    "ByDepthRegion boss stack did not descend monotonically: {:.3} -> {:.3} mm",
                    w[0].z_wcs, w[1].z_wcs
                )));
            }
        }
    }
    for (idx, pass) in depth_passes.iter().enumerate() {
        if pass.signed_swept_angle_rad < 0.95 * TAU {
            return Err(StepError::Assertion(format!(
                "ByDepthRegion Conventional boss pass[{idx}] (side={:?}, Z={:.2}) did not wind CCW (Conventional): swept_angle={:.2} rad",
                pass.side, pass.z_wcs, pass.signed_swept_angle_rad
            )));
        }
    }
    Ok(())
}

/// Verifies `ByLevel` + `Climb` and `ByDepthRegion` + `Conventional`.
#[cfg(test)]
pub fn verify_waterline_ordering_and_cut_direction(
    tp_by_level_climb: &GeneratedToolpath,
    tp_by_depth_conv: &GeneratedToolpath,
    boss_sep_half_mm: f64,
) -> Result<(), StepError> {
    verify_waterline_by_level_climb(tp_by_level_climb, boss_sep_half_mm)?;
    verify_waterline_by_depth_region_conventional(tp_by_depth_conv, boss_sep_half_mm)
}

fn then_waterline_by_level_climb_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let (s_lvl, o_lvl) = world.cursor.op_by_tag(OpTag::WaterlineByLevelClimb)?;
    let features = world.cursor.require_model_features()?;
    let [_px, _py, sep_half, _bhx, _bhy, _base_h, _boss_h] = features
        .dual_boss_spec
        .ok_or_else(|| StepError::MissingState("ModelFeatures.dual_boss_spec".to_string()))?;
    let tp_level = cached_toolpath(world, s_lvl, o_lvl, "by-level-climb-waterline")?;
    verify_waterline_by_level_climb(&tp_level, sep_half)
}

fn then_waterline_by_depth_region_conventional_verified(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let (s_dep, o_dep) = world
        .cursor
        .op_by_tag(OpTag::WaterlineByDepthRegionConventional)?;
    let features = world.cursor.require_model_features()?;
    let [_px, _py, sep_half, _bhx, _bhy, _base_h, _boss_h] = features
        .dual_boss_spec
        .ok_or_else(|| StepError::MissingState("ModelFeatures.dual_boss_spec".to_string()))?;
    let tp_depth = cached_toolpath(
        world,
        s_dep,
        o_dep,
        "by-depth-region-conventional-waterline",
    )?;
    verify_waterline_by_depth_region_conventional(&tp_depth, sep_half)
}

// ── Scenario 5: Boundary, Radial & Axial Stock-to-Leave, & Contour-Following Ramping ─────────────

/// Verifies a ramped `Waterline3D` operation on `CircularDome` with `ModelSilhouette` +
/// `ToolInsideBoundary` keeps all cutting/ramp motion strictly inside `dome_radius_mm - tool_r_mm`,
/// preserves both `radial_stl_mm` and `axial_stl_mm` relative to the nominal hemisphere, and
/// descends smoothly via contour-following `MotionRole::Ramp` segments rather than direct plunges.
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
                // 1. ModelSilhouette + ToolInsideBoundary containment
                if r_xy > max_inside_r + 0.15 {
                    return Err(StepError::Assertion(format!(
                        "3D Waterline cutting/ramp point ({:.2}, {:.2}, {:.2}) exceeded ModelSilhouette ToolInside radius {max_inside_r:.2} mm (r={r_xy:.2} mm)",
                        pt.x, pt.y, pt.z
                    )));
                }
                // 2. Radial & axial stock-to-leave clearance against the nominal circular dome hemisphere
                let eff_r = (r_xy - radial_stl_mm).max(0.0);
                let eff_dz = (pt.z + tool_r_mm - axial_stl_mm) - dome_center_z_wcs;
                if eff_dz >= 0.0 {
                    let eff_dist = eff_r.hypot(eff_dz);
                    if eff_dist < nominal_contact_r - 0.18 {
                        return Err(StepError::Assertion(format!(
                            "3D Waterline point ({:.2}, {:.2}, {:.2}) breached radial/axial stock-to-leave ({radial_stl_mm:.2} / {axial_stl_mm:.2} mm): effective clearance dist={eff_dist:.3} < nominal {nominal_contact_r:.3} mm",
                            pt.x, pt.y, pt.z
                        )));
                    }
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
                    return Err(StepError::Assertion(format!(
                        "3D Waterline ramp segment slope {slope_deg:.2}° exceeded configured ramp_angle_deg={ramp_angle_deg:.2}° (+4° tol)"
                    )));
                }
            }
        }
    }

    if cut_count == 0 || cut_z_levels.len() < 2 {
        return Err(StepError::Assertion(format!(
            "ramped 3D Waterline expected >= 2 cutting Z levels inside silhouette, got cut_count={cut_count}, levels={cut_z_levels:?}"
        )));
    }
    if ramp_count < 3 || total_ramp_xy_mm < 4.0 {
        return Err(StepError::Assertion(format!(
            "ramped 3D Waterline expected smooth contour-following ramp descents (count >= 3, xy_len >= 4 mm), got count={ramp_count}, xy_len={total_ramp_xy_mm:.2} mm"
        )));
    }

    // Verify no raw vertical Plunge lands directly onto any cutting Z level
    for seg in &tp.segments_wcs {
        if matches!(
            seg.motion,
            SegmentMotion3D::Linear {
                role: MotionRole::Plunge,
                ..
            }
        ) {
            let dxy = DVec2::new(
                seg.end_wcs.x - seg.start_wcs.x,
                seg.end_wcs.y - seg.start_wcs.y,
            )
            .length();
            if dxy < 1e-3
                && cut_z_levels
                    .iter()
                    .any(|&cz| (seg.end_wcs.z - cz).abs() < 0.05)
            {
                return Err(StepError::Assertion(format!(
                    "3D Waterline performed a direct vertical Plunge directly onto cutting Z={:.3} mm instead of ramping along the contour",
                    seg.end_wcs.z
                )));
            }
        }
    }

    Ok(())
}

fn then_waterline_boundary_stock_and_ramp_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let (s_idx, o_idx) = world
        .cursor
        .op_by_tag(OpTag::WaterlineRampedStockAllowance)?;
    let p = world
        .cursor
        .op_params_by_tag(OpTag::WaterlineRampedStockAllowance)?;
    let features = world.cursor.require_model_features()?;
    let dome_r = features
        .outer_radius_mm
        .ok_or_else(|| StepError::MissingState("ModelFeatures.outer_radius_mm".to_string()))?;
    let dome_center_z = p
        .dome_center_z_wcs
        .ok_or_else(|| StepError::MissingState("dome_center_z_wcs".to_string()))?;
    let tool_r = p.tool_radius_mm.unwrap_or(3.0);
    let radial_stl = p
        .rough_stock_to_leave_mm
        .ok_or_else(|| StepError::MissingState("rough_stock_to_leave_mm".to_string()))?;
    let axial_stl = p
        .stock_to_leave_axial_mm
        .ok_or_else(|| StepError::MissingState("stock_to_leave_axial_mm".to_string()))?;
    let ramp_angle = p
        .ramp_angle_deg
        .ok_or_else(|| StepError::MissingState("ramp_angle_deg".to_string()))?;

    let tp = cached_toolpath(world, s_idx, o_idx, "waterline-ramped-with-stock-allowance")?;
    verify_waterline_boundary_stock_and_ramp(
        &tp,
        dome_r,
        dome_center_z,
        tool_r,
        radial_stl,
        axial_stl,
        ramp_angle,
    )
}

// ── Geometry & Z-Level Helpers ───────────────────────────────────────────────────────────────────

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

fn consecutive_z_gaps(z_top_wcs: f64, levels_desc: &[f64]) -> Vec<f64> {
    let mut gaps = Vec::with_capacity(levels_desc.len());
    let mut prev = z_top_wcs;
    for &z in levels_desc {
        gaps.push((prev - z).abs());
        prev = z;
    }
    gaps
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
                "dual-boss waterline pass centroid ({:.2}, {:.2}) at Z={z_wcs:.2} was not clearly associated with left (-{boss_sep_half_mm:.1}) or right (+{boss_sep_half_mm:.1}) boss",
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
