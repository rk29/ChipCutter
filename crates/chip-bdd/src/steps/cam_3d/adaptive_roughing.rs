//! `Then` verification steps and pure `verify_*` helpers for 3D Adaptive Roughing
//! (`behavior/cam/adaptive_3d_roughing.feature`):
//! - Fine step-up slope terrace passes & exact horizontal flat-plateau detection
//! - Enclosed 3D cavity helical ramp entry & `FullClearance` inter-region retracts
//! - Same-setup `FromPrecedingOperations` 3D Adaptive rest roughing
//! - Analytical `FromPreviousTool` 3D Adaptive rest roughing without upstream ops
//! - Pure-2D `EmptyCadDocument` error reporting

use std::sync::atomic::AtomicBool;

use chip_cam::{
    GeneratedToolpath, MotionRole, RestMachiningMode, SegmentMotion3D,
    generate_operation_toolpath_with_rest,
};
use chip_math::DVec2;

use crate::{
    context::OpTag,
    registry::{StepError, StepRegistry},
    steps::common::{cached_toolpath, cutting_path_length_mm, is_cut_or_finish_motion},
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.then(
        "the fine step-up and flat-detecting 3D Adaptive operation inserts intermediate terrace passes and exact flat-plateau levels",
        then_fine_stepup_and_flat_detection_verified,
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

// ── Scenario 1: Fine Step-Ups & Flat-Plateau Detection ───────────────────────────────────────────

/// Verifies that enabling `fine_stepdown` and `detect_flats` inserts strictly more intermediate
/// cutting Z levels in `(z_bottom_wcs, z_top_wcs)` than a coarse-only baseline and lands cleanly
/// on `expected_flat_target_z_wcs` within `<= 0.05 mm`.
pub fn verify_adaptive3d_fine_stepup_and_flat_detection(
    tp_coarse: &GeneratedToolpath,
    tp_fine: &GeneratedToolpath,
    expected_flat_target_z_wcs: f64,
    z_top_wcs: f64,
    z_bottom_wcs: f64,
) -> Result<(), StepError> {
    let coarse_levels = collect_cut_z_levels_desc(tp_coarse);
    let fine_levels = collect_cut_z_levels_desc(tp_fine);

    if coarse_levels.is_empty() {
        return Err(StepError::Assertion(
            "coarse-only 3D Adaptive baseline produced zero cutting Z levels".to_string(),
        ));
    }
    if fine_levels.is_empty() {
        return Err(StepError::Assertion(
            "fine step-up & flat-detecting 3D Adaptive op produced zero cutting Z levels"
                .to_string(),
        ));
    }

    let coarse_hit_flat = coarse_levels
        .iter()
        .any(|&z| (z - expected_flat_target_z_wcs).abs() <= 0.30);
    if coarse_hit_flat {
        return Err(StepError::Assertion(format!(
            "coarse-only baseline unexpectedly landed near flat target Z={expected_flat_target_z_wcs:.3} mm (levels={coarse_levels:?})"
        )));
    }

    let is_intermediate = |&z: &f64| z > z_bottom_wcs + 0.15 && z < z_top_wcs - 0.15;
    let coarse_inter = coarse_levels
        .iter()
        .copied()
        .filter(is_intermediate)
        .count();
    let fine_inter = fine_levels.iter().copied().filter(is_intermediate).count();
    if fine_inter < coarse_inter + 2 {
        return Err(StepError::Assertion(format!(
            "fine step-up 3D Adaptive did not insert enough intermediate terrace Z levels in ({z_bottom_wcs:.2}, {z_top_wcs:.2}): fine={fine_inter} ({fine_levels:?}) vs coarse={coarse_inter} ({coarse_levels:?})"
        )));
    }

    let nearest_flat_err = fine_levels
        .iter()
        .map(|&z| (z - expected_flat_target_z_wcs).abs())
        .fold(f64::INFINITY, f64::min);
    if nearest_flat_err > 0.05 {
        return Err(StepError::Assertion(format!(
            "flat-detecting 3D Adaptive missed horizontal flat target Z={expected_flat_target_z_wcs:.3} mm (nearest error={nearest_flat_err:.3} mm, levels={fine_levels:?})"
        )));
    }

    Ok(())
}

fn then_fine_stepup_and_flat_detection_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let (s_c, o_c) = world.cursor.op_by_tag(OpTag::Adaptive3DCoarseNoFlats)?;
    let (s_f, o_f) = world.cursor.op_by_tag(OpTag::Adaptive3DFineDetectFlats)?;
    let p_f = world
        .cursor
        .op_params_by_tag(OpTag::Adaptive3DFineDetectFlats)?;
    let shelf_z = p_f
        .flat_shelf_z_wcs
        .ok_or_else(|| StepError::MissingState("flat_shelf_z_wcs".to_string()))?;
    let axial_stl = p_f.stock_to_leave_axial_mm.unwrap_or(0.0);
    let z_top = p_f
        .cut_z_top_wcs
        .ok_or_else(|| StepError::MissingState("cut_z_top_wcs".to_string()))?;
    let z_bottom = p_f
        .cut_z_bottom_wcs
        .ok_or_else(|| StepError::MissingState("cut_z_bottom_wcs".to_string()))?;

    let tp_coarse = cached_toolpath(world, s_c, o_c, "coarse-only-no-flats-adaptive-3d")?;
    let tp_fine = cached_toolpath(world, s_f, o_f, "fine-stepup-and-detect-flats-adaptive-3d")?;

    verify_adaptive3d_fine_stepup_and_flat_detection(
        &tp_coarse,
        &tp_fine,
        shelf_z + axial_stl,
        z_top,
        z_bottom,
    )
}

// ── Scenario 2: Enclosed 3D Cavity Helical Entry & Full-Clearance Retracts ───────────────────────

/// Verifies an enclosed two-lobe 3D cavity `Adaptive3D` rougher enters via descending helical arc
/// ramps strictly inside the cavity walls (zero entry/cut moves outside the cavity rim) and links
/// between regions at `clearance_z_wcs` (strictly above `retract_z_wcs`).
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
                    if !in_lobe_xy(pt.x, pt.y, 0.25) {
                        return Err(StepError::Assertion(format!(
                            "helical ramp point ({:.2}, {:.2}, {:.2}) fell outside enclosed cavity lobe walls (|x| in [{:.2}, {:.2}], |y| <= {:.2})",
                            pt.x,
                            pt.y,
                            pt.z,
                            div_hx + tool_r,
                            inner_hx - tool_r,
                            inner_hy - tool_r,
                        )));
                    }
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
                if !in_lobe_xy(pt.x, pt.y, 0.30) {
                    return Err(StepError::Assertion(format!(
                        "cutting move at ({:.2}, {:.2}, {:.2}) breached enclosed cavity walls/divider",
                        pt.x, pt.y, pt.z
                    )));
                }
            }
        }
    }

    if cut_count == 0 {
        return Err(StepError::Assertion(
            "enclosed 3D cavity rougher emitted zero cutting segments".to_string(),
        ));
    }
    if helical_ramps < 2 || !left_lobe_helix || !right_lobe_helix {
        return Err(StepError::Assertion(format!(
            "enclosed 3D cavity rougher expected descending helical ramp entries inside BOTH enclosed lobes, got count={helical_ramps} (left={left_lobe_helix}, right={right_lobe_helix})"
        )));
    }

    let linking_zs = collect_inter_cut_horizontal_rapid_zs(tp);
    if linking_zs.is_empty() {
        return Err(StepError::Assertion(
            "enclosed 3D cavity rougher emitted zero inter-region horizontal rapid retracts"
                .to_string(),
        ));
    }
    for &z in &linking_zs {
        if (z - clearance_z_wcs).abs() > 0.05 || z <= retract_z_wcs + 1.0 {
            return Err(StepError::Assertion(format!(
                "FullClearance inter-region rapid linked at Z={z:.3} mm instead of clearance height {clearance_z_wcs:.3} mm (retract={retract_z_wcs:.3} mm)"
            )));
        }
    }

    Ok(())
}

fn then_enclosed_cavity_helical_and_full_clearance_verified(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.op_by_tag(OpTag::Adaptive3DEnclosedHelical)?;
    let p = world
        .cursor
        .op_params_by_tag(OpTag::Adaptive3DEnclosedHelical)?;
    let features = world.cursor.require_model_features()?;
    let [_, _, inner_hx, inner_hy, div_hx, _, _] = features
        .closed_cavity_spec
        .ok_or_else(|| StepError::MissingState("ModelFeatures.closed_cavity_spec".to_string()))?;
    let tool_r = p
        .tool_radius_mm
        .ok_or_else(|| StepError::MissingState("tool_radius_mm".to_string()))?;
    let retract_z = p
        .retract_z_wcs
        .ok_or_else(|| StepError::MissingState("retract_z_wcs".to_string()))?;
    let clearance_z = p
        .clearance_z_wcs
        .ok_or_else(|| StepError::MissingState("clearance_z_wcs".to_string()))?;

    let tp = cached_toolpath(
        world,
        setup_idx,
        op_idx,
        "enclosed-cavity-helical-full-clearance",
    )?;
    verify_adaptive3d_enclosed_cavity_helical_and_full_clearance(
        &tp,
        inner_hx,
        inner_hy,
        div_hx,
        tool_r,
        retract_z,
        clearance_z,
    )
}

// ── Scenario 3: Same-Setup FromPrecedingOperations 3D Adaptive Rest Roughing ─────────────────────

/// Verifies same-setup `FromPrecedingOperations` 3D Adaptive rest roughing emits non-empty cuts
/// with strictly shorter total cutting path length than full clearing with the same smaller cutter,
/// while skipping outer stock zones already swept clean by the upstream larger rougher.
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

    if large_len <= 10.0 {
        return Err(StepError::Assertion(format!(
            "upstream larger 3D Adaptive rougher emitted negligible cutting length ({large_len:.2} mm)"
        )));
    }
    if rest_len <= 5.0 {
        return Err(StepError::Assertion(format!(
            "preceding-operation 3D Adaptive rest rougher emitted negligible cutting length ({rest_len:.2} mm)"
        )));
    }
    if full_len <= 20.0 {
        return Err(StepError::Assertion(format!(
            "full non-rest 3D Adaptive baseline emitted negligible cutting length ({full_len:.2} mm)"
        )));
    }
    if rest_len >= 0.75 * full_len {
        return Err(StepError::Assertion(format!(
            "preceding-operation 3D Adaptive rest length ({rest_len:.1} mm) did not substantially reduce cutting vs full clearing ({full_len:.1} mm)"
        )));
    }

    // Verify outer stock cleared by the larger rougher is skipped by the rest rougher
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
    if far_full > 10.0 && far_rest > 0.15 * far_full {
        return Err(StepError::Assertion(format!(
            "preceding-operation 3D Adaptive rest rougher re-cut already-cleared outer stock (r > {far_r:.2} mm): rest={far_rest:.1} mm vs full={far_full:.1} mm"
        )));
    }

    Ok(())
}

fn then_preceding_op_adaptive3d_rest_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let (s_r, o_r) = world.cursor.op_by_tag(OpTag::PrimaryRough)?;
    let (s_f, o_f) = world.cursor.op_by_tag(OpTag::RestFinish)?;
    let features = world.cursor.require_model_features()?;
    let part_outer_r = features
        .outer_radius_mm
        .ok_or_else(|| StepError::MissingState("ModelFeatures.outer_radius_mm".to_string()))?;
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

    let tp_rough = cached_toolpath(world, s_r, o_r, "large 3D Adaptive rougher")?;
    let tp_rest = cached_toolpath(world, s_f, o_f, "preceding-op 3D Adaptive rest")?;

    // Generate an apples-to-apples non-rest baseline clone of the smaller Adaptive3D operation
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let setup = project
        .setups
        .get(s_f)
        .ok_or_else(|| StepError::MissingState(format!("setup {s_f}")))?;
    let resolved = setup
        .resolve_with_sketches(cad_doc, &project.sketches, project.display_units)
        .map_err(|e| StepError::Execution(format!("resolve setup for Adaptive3D baseline: {e}")))?;
    let mut full_op = setup
        .operations
        .get(o_f)
        .ok_or_else(|| StepError::MissingState(format!("op {o_f}")))?
        .clone();
    full_op.passes.rest_machining.mode = RestMachiningMode::Disabled;
    let small_tool_id = full_op
        .tool_id
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rest op tool_id".to_string()))?;
    let small_tool = project
        .tool(small_tool_id)
        .ok_or_else(|| StepError::MissingState("rest op tool".to_string()))?;
    let cancel = AtomicBool::new(false);
    let tp_full_small = generate_operation_toolpath_with_rest(&chip_cam::OperationGenRequest {
        doc: cad_doc,
        sketches: &project.sketches,
        setup: &resolved,
        op: &full_op,
        tool: small_tool,
        clearing_tool: None,
        display_unit: project.display_units,
        is_first_tool_in_setup: true,
        upstream_rest: &[],
        carryover_stock: None,
        fixtures: &[],
        shared_avoid_regions: &project.avoid_regions,
        cancel: &cancel,
    })
    .map_err(|e| StepError::Execution(format!("generate non-rest Adaptive3D baseline: {e}")))?;

    verify_adaptive3d_preceding_op_rest(
        &tp_rough,
        &tp_rest,
        &tp_full_small,
        part_outer_r,
        rough_stl,
        small_tool_r,
    )
}

// ── Scenario 4: Analytical FromPreviousTool 3D Adaptive Rest Roughing ────────────────────────────

/// Verifies analytical `FromPreviousTool` 3D Adaptive rest roughing emits non-empty cuts with
/// strictly shorter total path length than full clearing, skips the wide already-cleared center
/// of both cavity lobes, and reaches all 8 tight internal cavity corners.
#[allow(clippy::too_many_arguments)]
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

    if full_len <= 20.0 {
        return Err(StepError::Assertion(format!(
            "full-clearing 3D Adaptive baseline emitted negligible cutting length ({full_len:.2} mm)"
        )));
    }
    if rest_len <= 5.0 {
        return Err(StepError::Assertion(format!(
            "analytical previous-tool 3D Adaptive rest rougher emitted negligible cutting length ({rest_len:.2} mm)"
        )));
    }
    if rest_len >= 0.50 * full_len {
        return Err(StepError::Assertion(format!(
            "analytical previous-tool 3D Adaptive rest length ({rest_len:.1} mm) did not substantially skip wide open stock vs full clearing ({full_len:.1} mm)"
        )));
    }

    let prev_r = 0.5 * prev_tool_d_mm;
    let lobe_cx_abs = 0.5 * (div_hx + inner_hx);
    let lobe_hx = 0.5 * (inner_hx - div_hx);
    let center_margin_x = (lobe_hx - prev_r - 1.5).max(1.5);
    let center_margin_y = (inner_hy - prev_r - 1.5).max(3.0);

    let mut center_cuts = 0usize;
    // 8 tight internal corners: lobe_idx (0=left, 1=right) * 4 + corner_quadrant (0..4)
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

    if center_cuts > 0 {
        return Err(StepError::Assertion(format!(
            "analytical previous-tool 3D Adaptive rest rougher emitted {center_cuts} cutting segment(s) inside already-cleared cavity lobe center (|dx| < {center_margin_x:.2}, |y| < {center_margin_y:.2})"
        )));
    }
    if !corners_hit.iter().all(|&h| h) {
        return Err(StepError::Assertion(format!(
            "analytical previous-tool 3D Adaptive rest rougher did not reach all 8 tight cavity corners, hit={corners_hit:?}"
        )));
    }

    Ok(())
}

fn then_analytical_previous_tool_adaptive3d_rest_verified(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let (s_full, o_full) = world.cursor.op_by_tag(OpTag::Adaptive3DFullClearing)?;
    let (s_rest, o_rest) = world.cursor.op_by_tag(OpTag::Adaptive3DAnalyticalRest)?;
    let p_rest = world
        .cursor
        .op_params_by_tag(OpTag::Adaptive3DAnalyticalRest)?;
    let prev_d = p_rest
        .prev_tool_diameter_mm
        .ok_or_else(|| StepError::MissingState("prev_tool_diameter_mm".to_string()))?;
    let features = world.cursor.require_model_features()?;
    let [_, _, inner_hx, inner_hy, div_hx, _, _] = features
        .closed_cavity_spec
        .ok_or_else(|| StepError::MissingState("ModelFeatures.closed_cavity_spec".to_string()))?;

    // Confirm the rest operation uses RestMachiningMode::FromPreviousTool (no upstream op dependency)
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let rest_op = project
        .setups
        .get(s_rest)
        .and_then(|s| s.operations.get(o_rest))
        .ok_or_else(|| StepError::MissingState("analytical rest op".to_string()))?;
    if !matches!(
        rest_op.passes.rest_machining.mode,
        RestMachiningMode::FromPreviousTool { .. }
    ) {
        return Err(StepError::Assertion(
            "expected RestMachiningMode::FromPreviousTool on analytical rest Adaptive3D op"
                .to_string(),
        ));
    }

    let tp_full = cached_toolpath(world, s_full, o_full, "full-clearing-adaptive-3d")?;
    let tp_rest = cached_toolpath(
        world,
        s_rest,
        o_rest,
        "analytical-previous-tool-rest-adaptive-3d",
    )?;
    verify_adaptive3d_analytical_previous_tool_rest(
        &tp_full, &tp_rest, inner_hx, inner_hy, div_hx, prev_d,
    )
}

// ── Scenario 5: Pure-2D EmptyCadDocument Error Path ──────────────────────────────────────────────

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
    if !has_empty_cad {
        return Err(StepError::Assertion(format!(
            "expected actionable EmptyCadDocument error for Adaptive3D in pure-2D setup, got: {errors:?}"
        )));
    }
    Ok(())
}

/// Shared error verifier invoked by `Then toolpath generation fails with an actionable error`.
pub(crate) fn then_adaptive3d_empty_cad_error(world: &mut BddWorld) -> Result<(), StepError> {
    verify_adaptive3d_empty_cad_error(&world.cam_2d.last_gen_errors)
}

// ── Geometry & Z-Level Helpers ───────────────────────────────────────────────────────────────────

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
