//! BDD steps for 3-axis surfacing machining boundaries, rest finishing,
//! and overhang roof protection (`surface_3d_and_overhangs.feature`).

use std::sync::atomic::AtomicBool;

use chip_cam::{
    GeneratedToolpath, MotionRole, RestMachiningMode, SegmentMotion3D,
    generate_operation_toolpath_with_rest,
};

use crate::{
    registry::{StepError, StepRegistry},
    steps::common::{cached_toolpath, cutting_path_length_mm, is_cut_or_finish_motion},
    world::BddWorld,
};

use super::state::OverhangProtectionState;

pub(super) fn register(reg: &mut StepRegistry) {
    // File 1: surface_3d_and_overhangs.feature assertions
    reg.then(
        "both the 3-axis roughing and finishing cutting passes stay strictly within the configured machining boundary",
        then_3axis_ops_stay_within_machining_boundary,
    );
    reg.then(
        "the rest-machined 3-axis finishing pass focuses on remaining stock around the boss and skips already cleared flat areas",
        then_rest_3axis_finishing_focuses_on_boss_and_skips_flats,
    );
    reg.then(
        "no 3-axis finishing cutting pass plunges vertically through the overhanging roof or dives steeply off the overhang cliff",
        then_no_vertical_plunge_through_overhang_roof,
    );
}

// ── 3-Axis Roughing/Finishing Boundaries & Rest Machining Assertions ─────────────────────────────

/// Verifies every cutting move in `tp` stays inside `[-hx + tool_r, +hx - tool_r] x [-hy + tool_r, +hy - tool_r]`
/// within `tol_mm`. Exposed publicly for negative unit testing.
pub fn verify_toolpath_inside_rect_boundary(
    tp: &GeneratedToolpath,
    boundary_half_x_mm: f64,
    boundary_half_y_mm: f64,
    tool_radius_mm: f64,
    tol_mm: f64,
) -> Result<(), StepError> {
    let lim_x = boundary_half_x_mm - tool_radius_mm + tol_mm;
    let lim_y = boundary_half_y_mm - tool_radius_mm + tol_mm;
    let mut cut_count = 0usize;
    for seg in &tp.segments_wcs {
        if !is_cut_or_finish_motion(seg) {
            continue;
        }
        cut_count += 1;
        for pt in [seg.start_wcs, seg.end_wcs] {
            if pt.x.abs() > lim_x || pt.y.abs() > lim_y {
                return Err(StepError::Assertion(format!(
                    "cutting move point ({:.3}, {:.3}) exceeds configured machining boundary inset limit (±{lim_x:.3}, ±{lim_y:.3})",
                    pt.x, pt.y
                )));
            }
        }
    }
    if cut_count == 0 {
        return Err(StepError::Assertion(
            "expected non-empty cutting passes inside machining boundary".to_string(),
        ));
    }
    Ok(())
}

/// Verifies that rest-machined 3D finishing produces non-empty cuts near the boss crease while
/// removing strictly less cutting path length than a full non-rest baseline and avoiding outer flat corners.
/// Exposed publicly for negative unit testing.
pub fn verify_rest_finishing_focuses_on_boss_and_skips_flats(
    tp_rest: &GeneratedToolpath,
    tp_full_baseline: &GeneratedToolpath,
    boss_radius_mm: f64,
    rough_tool_d_mm: f64,
    boundary_half_x_mm: f64,
    boundary_half_y_mm: f64,
) -> Result<(), StepError> {
    let rest_len = cutting_path_length_mm(tp_rest);
    let full_len = cutting_path_length_mm(tp_full_baseline);
    if rest_len <= 1.0 {
        return Err(StepError::Assertion(format!(
            "rest-machined 3D finishing pass emitted negligible cutting length ({rest_len:.3} mm)"
        )));
    }
    if full_len <= 1.0 {
        return Err(StepError::Assertion(
            "full non-rest baseline finishing toolpath has negligible cutting length".to_string(),
        ));
    }
    if rest_len >= 0.85 * full_len {
        return Err(StepError::Assertion(format!(
            "rest-machined 3D finishing cut length ({rest_len:.2} mm) did not substantially skip cleared flats compared to full finishing ({full_len:.2} mm)"
        )));
    }

    // Verify cutting passes actually engage the boss crease vicinity and skip the far flat outer margin
    let crease_outer_r = boss_radius_mm + 0.75 * rough_tool_d_mm + 2.0;
    let mut near_boss_pts = 0usize;
    let mut far_flat_pts = 0usize;
    let far_thresh_r = (boss_radius_mm + rough_tool_d_mm + 4.5)
        .min(boundary_half_x_mm.min(boundary_half_y_mm) - 1.0);

    for seg in &tp_rest.segments_wcs {
        if !matches!(
            seg.motion,
            SegmentMotion3D::Linear {
                role: MotionRole::FinishCut | MotionRole::Cut,
                ..
            }
        ) {
            continue;
        }
        let mid = seg.sample_point(0.5);
        let r = mid.x.hypot(mid.y);
        if r <= crease_outer_r {
            near_boss_pts += 1;
        }
        if r > far_thresh_r {
            far_flat_pts += 1;
        }
    }

    if near_boss_pts == 0 {
        return Err(StepError::Assertion(format!(
            "rest-machined 3D finishing emitted zero cutting passes near the boss crease (r <= {crease_outer_r:.2} mm)"
        )));
    }
    if far_flat_pts > 0 {
        return Err(StepError::Assertion(format!(
            "rest-machined 3D finishing emitted {far_flat_pts} cutting move(s) on already cleared outer flat area (r > {far_thresh_r:.2} mm)"
        )));
    }
    Ok(())
}

fn then_3axis_ops_stay_within_machining_boundary(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .surface_boundary_rest
        .as_ref()
        .ok_or_else(|| StepError::MissingState("surface_boundary_rest".to_string()))?;
    let tp_rough = cached_toolpath(world, world.active_setup_idx, 0, "3D roughing")?;
    let tp_finish = cached_toolpath(world, world.active_setup_idx, 1, "3D finishing")?;

    verify_toolpath_inside_rect_boundary(
        &tp_rough,
        st.boundary_half_x_mm,
        st.boundary_half_y_mm,
        0.5 * st.rough_tool_d_mm,
        0.35,
    )?;
    verify_toolpath_inside_rect_boundary(
        &tp_finish,
        st.boundary_half_x_mm,
        st.boundary_half_y_mm,
        0.5 * st.finish_tool_d_mm,
        0.35,
    )?;
    Ok(())
}

fn then_rest_3axis_finishing_focuses_on_boss_and_skips_flats(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .surface_boundary_rest
        .as_ref()
        .ok_or_else(|| StepError::MissingState("surface_boundary_rest".to_string()))?;
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let tp_rest = cached_toolpath(world, world.active_setup_idx, 1, "rest 3D finishing")?;

    // Build an identical non-rest baseline Parallel3D toolpath to quantify rest savings directly
    let setup = &project.setups[world.active_setup_idx];
    let resolved = setup
        .resolve_with_sketches(cad_doc, &project.sketches, project.display_units)
        .map_err(|e| StepError::Execution(format!("resolve setup for baseline: {e}")))?;
    let mut full_op = setup.operations[1].clone();
    full_op.passes.rest_machining.mode = RestMachiningMode::Disabled;
    let finish_tool_id = full_op
        .tool_id
        .as_ref()
        .ok_or_else(|| StepError::MissingState("finish tool_id".to_string()))?;
    let finish_tool = project
        .tool(finish_tool_id)
        .ok_or_else(|| StepError::MissingState("finish tool".to_string()))?;
    let cancel = AtomicBool::new(false);
    let tp_full = generate_operation_toolpath_with_rest(&chip_cam::OperationGenRequest {
        doc: cad_doc,
        sketches: &project.sketches,
        setup: &resolved,
        op: &full_op,
        tool: finish_tool,
        clearing_tool: None,
        display_unit: project.display_units,
        is_first_tool_in_setup: true,
        upstream_rest: &[],
        carryover_stock: None,
        fixtures: &[],
        shared_avoid_regions: &project.avoid_regions,
        cancel: &cancel,
    })
    .map_err(|e| StepError::Execution(format!("generate non-rest baseline: {e}")))?;

    verify_rest_finishing_focuses_on_boss_and_skips_flats(
        &tp_rest,
        &tp_full,
        st.boss_radius_mm,
        st.rough_tool_d_mm,
        st.boundary_half_x_mm,
        st.boundary_half_y_mm,
    )
}

// ── 3-Axis Finishing Overhang Roof Protection Assertions ─────────────────────────────────────────

/// Verifies that 3-axis finishing covers both the overhanging roof and exposed lower floor,
/// NEVER plunges through the overhanging roof footprint below `roof_top_z_wcs`, and NEVER dives
/// steeply (`> 70°` downward with drop > `max_drop_mm`) on a `FinishCut` move off the overhang cliff.
/// Exposed publicly for negative unit testing.
pub fn verify_finishing_overhang_protection(
    tp: &GeneratedToolpath,
    st: &OverhangProtectionState,
) -> Result<(), StepError> {
    const TAN_70_DEG: f64 = 2.747_477_419_454_622;
    let tool_r = 0.5 * st.finish_tool_d_mm;
    let max_drop_mm = (0.5 * st.finish_tool_d_mm).max(1.5);
    let roof_inner_x = (st.roof_half_x_mm - tool_r - 0.35).max(0.5 * st.stem_half_x_mm);
    let roof_inner_y = 0.5 * st.part_ly_mm - tool_r - 0.35;

    let mut roof_cut_count = 0usize;
    let mut lower_floor_cut_count = 0usize;

    for seg in &tp.segments_wcs {
        let is_non_rapid = !matches!(seg.motion, SegmentMotion3D::Rapid);
        let is_finish_cut = matches!(
            seg.motion,
            SegmentMotion3D::Linear {
                role: MotionRole::FinishCut | MotionRole::Cut,
                ..
            }
        );

        if is_finish_cut {
            let dz_drop = seg.start_wcs.z - seg.end_wcs.z;
            let dxy = (seg.end_wcs.x - seg.start_wcs.x).hypot(seg.end_wcs.y - seg.start_wcs.y);
            if dz_drop > max_drop_mm && dz_drop > TAN_70_DEG * dxy {
                return Err(StepError::Assertion(format!(
                    "3-axis finishing emitted an unprotected steep downward FinishCut dive off overhang cliff: {:?} -> {:?} (dz_drop={dz_drop:.3} mm, dxy={dxy:.3} mm)",
                    seg.start_wcs, seg.end_wcs
                )));
            }
            let mid = seg.sample_point(0.5);
            if mid.x.abs() <= roof_inner_x && mid.z >= st.roof_top_z_wcs - 0.5 {
                roof_cut_count += 1;
            }
            if mid.x.abs() >= st.roof_half_x_mm + tool_r + 0.5 && mid.z <= st.base_top_z_wcs + 0.5 {
                lower_floor_cut_count += 1;
            }
        }

        if is_non_rapid {
            // Sample points along segment: inside the overhanging roof interior footprint,
            // tool tip MUST NEVER drop below the roof top surface (would plunge through roof!).
            for k in 0..=4 {
                let pt = seg.sample_point(k as f64 / 4.0);
                if pt.x.abs() < roof_inner_x
                    && pt.y.abs() < roof_inner_y
                    && pt.z < st.roof_top_z_wcs - 0.25
                {
                    return Err(StepError::Assertion(format!(
                        "3-axis finishing move penetrated beneath overhanging roof at ({:.2}, {:.2}, {:.2}) (roof top Z={:.2} mm, roof bottom Z={:.2} mm)",
                        pt.x, pt.y, pt.z, st.roof_top_z_wcs, st.roof_bottom_z_wcs
                    )));
                }
            }
        }
    }

    if roof_cut_count == 0 {
        return Err(StepError::Assertion(
            "3-axis finishing emitted zero cutting passes across the overhanging roof".to_string(),
        ));
    }
    if lower_floor_cut_count == 0 {
        return Err(StepError::Assertion(
            "3-axis finishing emitted zero cutting passes across the exposed lower floor"
                .to_string(),
        ));
    }
    Ok(())
}

fn then_no_vertical_plunge_through_overhang_roof(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .overhang_protection
        .as_ref()
        .ok_or_else(|| StepError::MissingState("overhang_protection".to_string()))?;
    let tp = cached_toolpath(world, world.active_setup_idx, 0, "overhang finishing")?;
    verify_finishing_overhang_protection(&tp, st)
}
