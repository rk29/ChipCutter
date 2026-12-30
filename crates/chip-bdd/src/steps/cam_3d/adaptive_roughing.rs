//! `Then` verification steps and pure `verify_*` helpers for 3D Adaptive Roughing
//! (`behavior/cam/adaptive_3d_roughing.feature`):
//! - Fine step-up slope terrace passes & exact horizontal flat-plateau detection
//! - Enclosed 3D cavity helical ramp entry & `FullClearance` inter-region retracts
//! - Same-setup `FromPrecedingOperations` 3D Adaptive rest roughing
//! - Analytical `FromPreviousTool` 3D Adaptive rest roughing without upstream ops
//! - Pure-2D `EmptyCadDocument` error reporting

use chip_cam::{DetectedEntryMode, RestMachiningMode};

use crate::{
    context::OpTag,
    registry::{StepError, StepRegistry},
    steps::measurement_toolpath_inspector::query_toolpath_inspection_ok,
    world::BddWorld,
};

#[cfg(test)]
pub use self::tests::{
    verify_adaptive3d_analytical_previous_tool_rest,
    verify_adaptive3d_enclosed_cavity_helical_and_full_clearance,
    verify_adaptive3d_fine_stepup_and_flat_detection, verify_adaptive3d_preceding_op_rest,
};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.then(
        "the fine step-up 3D Adaptive operation inserts intermediate terrace passes",
        then_fine_stepup_terrace_passes_verified,
    );
    reg.then(
        "the flat-detecting 3D Adaptive operation lands on exact flat-plateau levels",
        then_flat_detecting_plateau_levels_verified,
    );
    reg.then(
        "the enclosed 3D cavity rougher enters via a helical ramp inside the cavity and retracts to full clearance between regions",
        then_enclosed_cavity_helical_and_full_clearance_verified,
    );
    reg.then(
        "the preceding-operation 3D Adaptive rest rougher restricts passes to regions left uncut by the larger rougher",
        then_preceding_op_adaptive3d_rest_verified,
    );
    reg.then(
        "the analytical previous-tool 3D Adaptive rest rougher skips wide open stock and cuts only tight cavity corners unreachable by the larger reference cutter",
        then_analytical_previous_tool_adaptive3d_rest_verified,
    );
}

// ── Fine Step-Ups & Flat-Plateau Detection ───────────────────────────────────────────

/// Verifies fine step-up 3D Adaptive inserts >= 2 more intermediate terrace Z levels than coarse.
pub fn verify_adaptive3d_intermediate_terrace_levels(
    coarse_levels: &[f64],
    fine_levels: &[f64],
    z_top: f64,
    z_bottom: f64,
) -> Result<(), StepError> {
    ensure_step!(
        !coarse_levels.is_empty(),
        "coarse-only 3D Adaptive baseline produced zero cutting Z levels"
    );
    ensure_step!(
        !fine_levels.is_empty(),
        "fine step-up 3D Adaptive op produced zero cutting Z levels"
    );
    let is_intermediate = |&z: &f64| z > z_bottom + 0.15 && z < z_top - 0.15;
    let coarse_inter = coarse_levels
        .iter()
        .copied()
        .filter(is_intermediate)
        .count();
    let fine_inter = fine_levels.iter().copied().filter(is_intermediate).count();
    ensure_step!(
        fine_inter >= coarse_inter + 2,
        "fine step-up 3D Adaptive did not insert enough intermediate terrace Z levels in ({z_bottom:.2}, {z_top:.2}): fine={fine_inter} ({fine_levels:?}) vs coarse={coarse_inter} ({coarse_levels:?})"
    );
    Ok(())
}

/// Verifies flat-detecting 3D Adaptive lands within 0.05 mm of the horizontal flat target while coarse misses it.
pub fn verify_adaptive3d_flat_plateau_levels(
    coarse_levels: &[f64],
    fine_levels: &[f64],
    expected_flat_target_z_wcs: f64,
) -> Result<(), StepError> {
    let coarse_hit_flat = coarse_levels
        .iter()
        .any(|&z| (z - expected_flat_target_z_wcs).abs() <= 0.30);
    ensure_step!(
        !coarse_hit_flat,
        "coarse-only baseline unexpectedly landed near flat target Z={expected_flat_target_z_wcs:.3} mm (levels={coarse_levels:?})"
    );
    let nearest_flat_err = fine_levels
        .iter()
        .map(|&z| (z - expected_flat_target_z_wcs).abs())
        .fold(f64::INFINITY, f64::min);
    ensure_step!(
        nearest_flat_err <= 0.05,
        "flat-detecting 3D Adaptive missed horizontal flat target Z={expected_flat_target_z_wcs:.3} mm (nearest error={nearest_flat_err:.3} mm, levels={fine_levels:?})"
    );
    Ok(())
}

fn then_fine_stepup_terrace_passes_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let (s_c, o_c) = world.cursor.op_by_tag(OpTag::Adaptive3DCoarseNoFlats)?;
    let (s_f, o_f) = world.cursor.op_by_tag(OpTag::Adaptive3DFineDetectFlats)?;
    let p_f = world
        .cursor
        .op_params_by_tag(OpTag::Adaptive3DFineDetectFlats)?
        .clone();
    let z_top = require_state!(p_f.cut_z_top_wcs, "cut_z_top_wcs");
    let z_bottom = require_state!(p_f.cut_z_bottom_wcs, "cut_z_bottom_wcs");

    let rep_coarse = query_toolpath_inspection_ok(world, s_c, o_c, false)?;
    let rep_fine = query_toolpath_inspection_ok(world, s_f, o_f, false)?;
    verify_adaptive3d_intermediate_terrace_levels(
        &rep_coarse.distinct_z_levels_wcs,
        &rep_fine.distinct_z_levels_wcs,
        z_top,
        z_bottom,
    )
}

fn then_flat_detecting_plateau_levels_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let (s_c, o_c) = world.cursor.op_by_tag(OpTag::Adaptive3DCoarseNoFlats)?;
    let (s_f, o_f) = world.cursor.op_by_tag(OpTag::Adaptive3DFineDetectFlats)?;
    let p_f = world
        .cursor
        .op_params_by_tag(OpTag::Adaptive3DFineDetectFlats)?
        .clone();
    let shelf_z = require_state!(p_f.flat_shelf_z_wcs, "flat_shelf_z_wcs");
    let axial_stl = p_f.stock_to_leave_axial_mm.unwrap_or(0.0);
    let expected_flat_target_z_wcs = shelf_z + axial_stl;

    let rep_coarse = query_toolpath_inspection_ok(world, s_c, o_c, false)?;
    let rep_fine = query_toolpath_inspection_ok(world, s_f, o_f, false)?;
    verify_adaptive3d_flat_plateau_levels(
        &rep_coarse.distinct_z_levels_wcs,
        &rep_fine.distinct_z_levels_wcs,
        expected_flat_target_z_wcs,
    )
}

// ── Enclosed 3D Cavity Helical Entry & Full-Clearance Retracts ───────────────────────

fn then_enclosed_cavity_helical_and_full_clearance_verified(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.op_by_tag(OpTag::Adaptive3DEnclosedHelical)?;
    let p = world
        .cursor
        .op_params_by_tag(OpTag::Adaptive3DEnclosedHelical)?
        .clone();
    let features = world.cursor.require_model_features()?.clone();
    let [_, _, inner_hx, inner_hy, div_hx, _, _] = require_state!(features.closed_cavity_spec);
    let tool_r = require_state!(p.tool_radius_mm, "tool_radius_mm");
    let retract_z = require_state!(p.retract_z_wcs, "retract_z_wcs");
    let clearance_z = require_state!(p.clearance_z_wcs, "clearance_z_wcs");

    let rep = query_toolpath_inspection_ok(world, setup_idx, op_idx, false)?;
    ensure_step!(
        rep.summary.cut_move_count + rep.summary.finish_cut_move_count != 0,
        "enclosed 3D cavity rougher emitted zero cutting segments"
    );
    ensure_step!(
        rep.detected_entry_modes
            .contains(&DetectedEntryMode::HelicalRamp)
            && rep.summary.ramp_move_count >= 2,
        "enclosed 3D cavity rougher expected descending helical ramp entries inside cavity lobes, got modes={:?} ramps={}",
        rep.detected_entry_modes,
        rep.summary.ramp_move_count
    );

    let lim_x = inner_hx - tool_r + 0.30;
    let lim_y = inner_hy - tool_r + 0.30;
    ensure_step!(
        rep.cutting_bounds_min_wcs[0] >= -lim_x
            && rep.cutting_bounds_max_wcs[0] <= lim_x
            && rep.cutting_bounds_min_wcs[1] >= -lim_y
            && rep.cutting_bounds_max_wcs[1] <= lim_y,
        "enclosed 3D cavity cutting bounds [{:.2}..{:.2}]x[{:.2}..{:.2}] breached cavity walls ±({lim_x:.2}, {lim_y:.2})",
        rep.cutting_bounds_min_wcs[0],
        rep.cutting_bounds_max_wcs[0],
        rep.cutting_bounds_min_wcs[1],
        rep.cutting_bounds_max_wcs[1]
    );
    ensure_step!(
        rep.cutting_bounds_min_wcs[0] < -div_hx && rep.cutting_bounds_max_wcs[0] > div_hx,
        "enclosed 3D cavity cutting X [{:.2}..{:.2}] did not machine both left and right lobes across divider ±{div_hx:.2}",
        rep.cutting_bounds_min_wcs[0],
        rep.cutting_bounds_max_wcs[0]
    );

    let min_rap = require_step!(
        rep.min_rapid_z_wcs,
        "enclosed 3D cavity rougher emitted zero inter-region horizontal rapid retracts"
    );
    ensure_step!(
        (min_rap - clearance_z).abs() <= 0.05 && min_rap > retract_z + 1.0,
        "FullClearance inter-region rapid linked at min_rapid_z={min_rap:.3} mm instead of clearance height {clearance_z:.3} mm (retract={retract_z:.3} mm)"
    );
    Ok(())
}

// ── Same-Setup FromPrecedingOperations 3D Adaptive Rest Roughing ─────────────────────

fn then_preceding_op_adaptive3d_rest_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let (s_r, o_r) = world.cursor.op_by_tag(OpTag::PrimaryRough)?;
    let (s_f, o_f) = world.cursor.op_by_tag(OpTag::RestFinish)?;
    let features = world.cursor.require_model_features()?.clone();
    let part_outer_r = require_state!(features.outer_radius_mm, "ModelFeatures.outer_radius_mm");
    let rough_stl = world
        .cursor
        .op_params_by_tag(OpTag::PrimaryRough)?
        .rough_stock_to_leave_mm
        .unwrap_or(0.75);
    let small_tool_r = world
        .cursor
        .op_params_by_tag(OpTag::RestFinish)?
        .tool_radius_mm
        .unwrap_or(1.5);

    let rep_rough = query_toolpath_inspection_ok(world, s_r, o_r, false)?;
    let rep_rest = query_toolpath_inspection_ok(world, s_f, o_f, false)?;

    let large_len = rep_rough.summary.cutting_distance_mm;
    let rest_len = rep_rest.summary.cutting_distance_mm;
    ensure_step!(
        large_len > 10.0,
        "upstream larger 3D Adaptive rougher emitted negligible cutting length ({large_len:.2} mm)"
    );
    ensure_step!(
        rest_len > 5.0,
        "preceding-operation 3D Adaptive rest rougher emitted negligible cutting length ({rest_len:.2} mm)"
    );

    let far_r = part_outer_r + rough_stl + small_tool_r + 4.5;
    let rest_max_x = rep_rest.cutting_bounds_min_wcs[0]
        .abs()
        .max(rep_rest.cutting_bounds_max_wcs[0].abs());
    let rest_max_y = rep_rest.cutting_bounds_min_wcs[1]
        .abs()
        .max(rep_rest.cutting_bounds_max_wcs[1].abs());
    let rough_max_x = rep_rough.cutting_bounds_min_wcs[0]
        .abs()
        .max(rep_rough.cutting_bounds_max_wcs[0].abs());
    ensure_step!(
        !(rest_max_x > far_r && rest_max_x >= rough_max_x - 0.5 && rest_max_y > far_r),
        "preceding-operation 3D Adaptive rest rougher re-cut already-cleared outer stock: rest max XY ({rest_max_x:.2}, {rest_max_y:.2}) > far_r {far_r:.2}"
    );
    world.record_observation(
        "adaptive3d.rest_lengths",
        format!("rough={large_len:.1}mm rest={rest_len:.1}mm rest_max_xy=({rest_max_x:.2},{rest_max_y:.2})"),
    );
    Ok(())
}

// ── Analytical FromPreviousTool 3D Adaptive Rest Roughing ────────────────────────────

fn then_analytical_previous_tool_adaptive3d_rest_verified(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let (s_full, o_full) = world.cursor.op_by_tag(OpTag::Adaptive3DFullClearing)?;
    let (s_rest, o_rest) = world.cursor.op_by_tag(OpTag::Adaptive3DAnalyticalRest)?;
    let p_rest = world
        .cursor
        .op_params_by_tag(OpTag::Adaptive3DAnalyticalRest)?
        .clone();
    let prev_d = require_state!(p_rest.prev_tool_diameter_mm, "prev_tool_diameter_mm");
    let features = world.cursor.require_model_features()?.clone();
    let [_, _, inner_hx, inner_hy, div_hx, _, _] = require_state!(features.closed_cavity_spec);

    {
        let project = world.require_project()?;
        let rest_op = require_state!(
            project
                .setups
                .get(s_rest)
                .and_then(|s| s.operations.get(o_rest))
        );
        ensure_step!(
            matches!(
                rest_op.passes.rest_machining.mode,
                RestMachiningMode::FromPreviousTool { .. }
            ),
            "expected RestMachiningMode::FromPreviousTool on analytical rest Adaptive3D op"
        );
    }

    let rep_full = query_toolpath_inspection_ok(world, s_full, o_full, false)?;
    let rep_rest = query_toolpath_inspection_ok(world, s_rest, o_rest, false)?;

    let full_len = rep_full.summary.cutting_distance_mm;
    let rest_len = rep_rest.summary.cutting_distance_mm;
    ensure_step!(
        full_len > 20.0,
        "full-clearing 3D Adaptive baseline emitted negligible cutting length ({full_len:.2} mm)"
    );
    ensure_step!(
        rest_len > 5.0,
        "analytical previous-tool 3D Adaptive rest rougher emitted negligible cutting length ({rest_len:.2} mm)"
    );
    ensure_step!(
        rest_len < 0.50 * full_len,
        "analytical previous-tool 3D Adaptive rest length ({rest_len:.1} mm) did not substantially skip wide open stock vs full clearing ({full_len:.1} mm)"
    );

    let prev_r = 0.5 * prev_d;
    let lobe_cx_abs = 0.5 * (div_hx + inner_hx);
    let lobe_hx = 0.5 * (inner_hx - div_hx);
    let corner_x_thresh = lobe_hx - prev_r * 0.85;
    let corner_y_thresh = inner_hy - prev_r * 0.85;
    ensure_step!(
        rep_rest.cutting_bounds_min_wcs[0] <= -(lobe_cx_abs + corner_x_thresh)
            && rep_rest.cutting_bounds_max_wcs[0] >= (lobe_cx_abs + corner_x_thresh)
            && rep_rest.cutting_bounds_min_wcs[1] <= -corner_y_thresh
            && rep_rest.cutting_bounds_max_wcs[1] >= corner_y_thresh,
        "analytical previous-tool 3D Adaptive rest rougher bounds [{:.2}..{:.2}]x[{:.2}..{:.2}] did not reach outer tight cavity corners",
        rep_rest.cutting_bounds_min_wcs[0],
        rep_rest.cutting_bounds_max_wcs[0],
        rep_rest.cutting_bounds_min_wcs[1],
        rep_rest.cutting_bounds_max_wcs[1]
    );
    Ok(())
}

// ── Pure-2D EmptyCadDocument Error Path ──────────────────────────────────────────────

/// Verifies attempting `Adaptive3D` generation in a pure-2D setup without a 3D model fails
/// deterministically with an actionable `EmptyCadDocument` error diagnostic.
pub fn verify_adaptive3d_empty_cad_error(errors: &[(String, String)]) -> Result<(), StepError> {
    let has_empty_cad = errors.iter().any(|(_, msg)| {
        let lower = msg.to_ascii_lowercase();
        lower.contains("no solid")
            || lower.contains("empty cad")
            || lower.contains("emptycaddocument")
            || (lower.contains("cad document") && lower.contains("no "))
    });
    ensure_step!(
        has_empty_cad,
        "expected actionable EmptyCadDocument error for Adaptive3D in pure-2D setup, got: {errors:?}"
    );
    Ok(())
}

/// Shared error verifier invoked by `Then toolpath generation fails with an actionable error`.
pub(crate) fn then_adaptive3d_empty_cad_error(world: &mut BddWorld) -> Result<(), StepError> {
    verify_adaptive3d_empty_cad_error(&world.cam_2d.last_gen_errors)
}

#[cfg(test)]
mod tests {
    use chip_cam::{GeneratedToolpath, MotionRole, SegmentMotion3D};
    use chip_math::DVec2;

    use crate::{
        registry::StepError,
        steps::common::{cutting_path_length_mm, is_cut_or_finish_motion},
    };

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

    pub fn verify_adaptive3d_fine_stepup_and_flat_detection(
        tp_coarse: &GeneratedToolpath,
        tp_fine: &GeneratedToolpath,
        expected_flat_target_z_wcs: f64,
        z_top_wcs: f64,
        z_bottom_wcs: f64,
    ) -> Result<(), StepError> {
        let coarse_levels = collect_cut_z_levels_desc(tp_coarse);
        let fine_levels = collect_cut_z_levels_desc(tp_fine);

        ensure_step!(
            !coarse_levels.is_empty(),
            "coarse-only 3D Adaptive baseline produced zero cutting Z levels"
        );
        ensure_step!(
            !fine_levels.is_empty(),
            "fine step-up & flat-detecting 3D Adaptive op produced zero cutting Z levels"
        );

        let coarse_hit_flat = coarse_levels
            .iter()
            .any(|&z| (z - expected_flat_target_z_wcs).abs() <= 0.30);
        ensure_step!(
            !coarse_hit_flat,
            "coarse-only baseline unexpectedly landed near flat target Z={expected_flat_target_z_wcs:.3} mm (levels={coarse_levels:?})"
        );

        let is_intermediate = |&z: &f64| z > z_bottom_wcs + 0.15 && z < z_top_wcs - 0.15;
        let coarse_inter = coarse_levels
            .iter()
            .copied()
            .filter(is_intermediate)
            .count();
        let fine_inter = fine_levels.iter().copied().filter(is_intermediate).count();
        ensure_step!(
            fine_inter >= coarse_inter + 2,
            "fine step-up 3D Adaptive did not insert enough intermediate terrace Z levels in ({z_bottom_wcs:.2}, {z_top_wcs:.2}): fine={fine_inter} ({fine_levels:?}) vs coarse={coarse_inter} ({coarse_levels:?})"
        );

        let nearest_flat_err = fine_levels
            .iter()
            .map(|&z| (z - expected_flat_target_z_wcs).abs())
            .fold(f64::INFINITY, f64::min);
        ensure_step!(
            nearest_flat_err <= 0.05,
            "flat-detecting 3D Adaptive missed horizontal flat target Z={expected_flat_target_z_wcs:.3} mm (nearest error={nearest_flat_err:.3} mm, levels={fine_levels:?})"
        );

        Ok(())
    }

    pub fn verify_adaptive3d_enclosed_cavity_helical_and_full_clearance(
        tp: &GeneratedToolpath,
        inner_hx: f64,
        inner_hy: f64,
        div_hx: f64,
        tool_r: f64,
        retract_z_wcs: f64,
        clearance_z_wcs: f64,
    ) -> Result<(), StepError> {
        let in_lobe_xy = |x: f64, y: f64, tol: f64| -> bool {
            let ax = x.abs();
            let ay = y.abs();
            ax >= div_hx + tool_r - tol
                && ax <= inner_hx - tool_r + tol
                && ay <= inner_hy - tool_r + tol
        };

        let mut helical_ramps = 0usize;
        let mut left_lobe_helix = false;
        let mut right_lobe_helix = false;
        let mut cut_count = 0usize;

        for seg in &tp.segments_wcs {
            match seg.motion {
                SegmentMotion3D::Arc {
                    role: MotionRole::Ramp,
                    radius_mm,
                    ..
                } if radius_mm > 0.1 && seg.end_wcs.z < seg.start_wcs.z - 1e-4 => {
                    helical_ramps += 1;
                    for pt in [seg.start_wcs, seg.sample_point(0.5), seg.end_wcs] {
                        ensure_step!(
                            in_lobe_xy(pt.x, pt.y, 0.25),
                            "helical ramp point ({:.2}, {:.2}, {:.2}) fell outside enclosed cavity lobe walls",
                            pt.x,
                            pt.y,
                            pt.z
                        );
                    }
                    if seg.start_wcs.x < 0.0 {
                        left_lobe_helix = true;
                    } else {
                        right_lobe_helix = true;
                    }
                }
                SegmentMotion3D::Linear {
                    role: MotionRole::Plunge,
                    ..
                } if seg.end_wcs.z < -0.5 && !in_lobe_xy(seg.end_wcs.x, seg.end_wcs.y, 0.25) => {
                    return Err(StepError::Assertion(format!(
                        "plunge move at ({:.2}, {:.2}, {:.2}) fell outside enclosed cavity rim",
                        seg.end_wcs.x, seg.end_wcs.y, seg.end_wcs.z
                    )));
                }
                _ => {}
            }

            if is_cut_or_finish_motion(seg) {
                cut_count += 1;
                for pt in [seg.start_wcs, seg.sample_point(0.5), seg.end_wcs] {
                    ensure_step!(
                        in_lobe_xy(pt.x, pt.y, 0.30),
                        "cutting move at ({:.2}, {:.2}, {:.2}) breached enclosed cavity walls/divider",
                        pt.x,
                        pt.y,
                        pt.z
                    );
                }
            }
        }

        ensure_step!(
            cut_count != 0,
            "enclosed 3D cavity rougher emitted zero cutting segments"
        );
        ensure_step!(
            helical_ramps >= 2 && left_lobe_helix && right_lobe_helix,
            "enclosed 3D cavity rougher expected descending helical ramp entries inside BOTH enclosed lobes, got count={helical_ramps} (left={left_lobe_helix}, right={right_lobe_helix})"
        );

        let linking_zs = collect_inter_cut_horizontal_rapid_zs(tp);
        ensure_step!(
            !linking_zs.is_empty(),
            "enclosed 3D cavity rougher emitted zero inter-region horizontal rapid retracts"
        );
        for &z in &linking_zs {
            ensure_step!(
                (z - clearance_z_wcs).abs() <= 0.05 && z > retract_z_wcs + 1.0,
                "FullClearance inter-region rapid linked at Z={z:.3} mm instead of clearance height {clearance_z_wcs:.3} mm (retract={retract_z_wcs:.3} mm)"
            );
        }

        Ok(())
    }

    pub fn verify_adaptive3d_preceding_op_rest(
        tp_rough_large: &GeneratedToolpath,
        tp_rest_small: &GeneratedToolpath,
        tp_full_small_baseline: &GeneratedToolpath,
        part_outer_r_mm: f64,
        rough_radial_stl_mm: f64,
        small_tool_r_mm: f64,
    ) -> Result<(), StepError> {
        let large_len = cutting_path_length_mm(tp_rough_large);
        let rest_len = cutting_path_length_mm(tp_rest_small);
        let full_len = cutting_path_length_mm(tp_full_small_baseline);

        ensure_step!(
            large_len > 10.0,
            "upstream larger 3D Adaptive rougher emitted negligible cutting length ({large_len:.2} mm)"
        );
        ensure_step!(
            rest_len > 5.0,
            "preceding-operation 3D Adaptive rest rougher emitted negligible cutting length ({rest_len:.2} mm)"
        );
        ensure_step!(
            full_len > 20.0,
            "full non-rest 3D Adaptive baseline emitted negligible cutting length ({full_len:.2} mm)"
        );
        ensure_step!(
            rest_len < 0.75 * full_len,
            "preceding-operation 3D Adaptive rest length ({rest_len:.1} mm) did not substantially reduce cutting vs full clearing ({full_len:.1} mm)"
        );

        let far_r = part_outer_r_mm + rough_radial_stl_mm + small_tool_r_mm + 4.5;
        let measure_far_cut_len = |tp: &GeneratedToolpath| -> f64 {
            tp.segments_wcs
                .iter()
                .filter(|seg| is_cut_or_finish_motion(seg))
                .filter(|seg| {
                    let mid = seg.sample_point(0.5);
                    mid.x.hypot(mid.y) > far_r
                })
                .map(|seg| seg.length_mm())
                .sum()
        };
        let far_full = measure_far_cut_len(tp_full_small_baseline);
        let far_rest = measure_far_cut_len(tp_rest_small);
        ensure_step!(
            !(far_full > 10.0 && far_rest > 0.15 * far_full),
            "preceding-operation 3D Adaptive rest rougher re-cut already-cleared outer stock (r > {far_r:.2} mm): rest={far_rest:.1} mm vs full={far_full:.1} mm"
        );
        Ok(())
    }

    pub fn verify_adaptive3d_analytical_previous_tool_rest(
        tp_full: &GeneratedToolpath,
        tp_rest: &GeneratedToolpath,
        inner_hx: f64,
        inner_hy: f64,
        div_hx: f64,
        prev_tool_d_mm: f64,
    ) -> Result<(), StepError> {
        let full_len = cutting_path_length_mm(tp_full);
        let rest_len = cutting_path_length_mm(tp_rest);

        ensure_step!(
            full_len > 20.0,
            "full-clearing 3D Adaptive baseline emitted negligible cutting length ({full_len:.2} mm)"
        );
        ensure_step!(
            rest_len > 5.0,
            "analytical previous-tool 3D Adaptive rest rougher emitted negligible cutting length ({rest_len:.2} mm)"
        );
        ensure_step!(
            rest_len < 0.50 * full_len,
            "analytical previous-tool 3D Adaptive rest length ({rest_len:.1} mm) did not substantially skip wide open stock vs full clearing ({full_len:.1} mm)"
        );

        let prev_r = 0.5 * prev_tool_d_mm;
        let lobe_cx_abs = 0.5 * (div_hx + inner_hx);
        let lobe_hx = 0.5 * (inner_hx - div_hx);
        let center_margin_x = (lobe_hx - prev_r - 1.5).max(1.5);
        let center_margin_y = (inner_hy - prev_r - 1.5).max(3.0);

        let mut center_cuts = 0usize;
        let mut corners_hit = [false; 8];
        let corner_x_thresh = lobe_hx - prev_r * 0.85;
        let corner_y_thresh = inner_hy - prev_r * 0.85;

        for seg in &tp_rest.segments_wcs {
            if !is_cut_or_finish_motion(seg) {
                continue;
            }
            let mid = seg.sample_point(0.5);
            let dx_lobe = (mid.x.abs() - lobe_cx_abs).abs();
            if dx_lobe < center_margin_x && mid.y.abs() < center_margin_y {
                center_cuts += 1;
            }

            for pt in [seg.start_wcs, mid, seg.end_wcs] {
                let lobe_idx = usize::from(pt.x > 0.0);
                let lobe_cx = if lobe_idx == 0 {
                    -lobe_cx_abs
                } else {
                    lobe_cx_abs
                };
                let lx = pt.x - lobe_cx;
                let ly = pt.y;
                if lx.abs() > corner_x_thresh && ly.abs() > corner_y_thresh {
                    let quad = usize::from(lx > 0.0) + 2 * usize::from(ly > 0.0);
                    corners_hit[lobe_idx * 4 + quad] = true;
                }
            }
        }

        ensure_step!(
            center_cuts == 0,
            "analytical previous-tool 3D Adaptive rest rougher emitted {center_cuts} cutting segment(s) inside already-cleared cavity lobe center"
        );
        ensure_step!(
            corners_hit.iter().all(|&h| h),
            "analytical previous-tool 3D Adaptive rest rougher did not reach all 8 tight cavity corners, hit={corners_hit:?}"
        );
        Ok(())
    }
}
