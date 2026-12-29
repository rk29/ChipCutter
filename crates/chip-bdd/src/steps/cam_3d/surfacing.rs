//! BDD steps for 3-axis surfacing machining boundaries, rest finishing,
//! and overhang roof protection (`surface_3d_and_overhangs.feature`).

use chip_cam::ToolpathInspectionReport;

use crate::{
    registry::{StepError, StepRegistry},
    steps::measurement_toolpath_inspector::query_toolpath_inspection_ok,
    world::BddWorld,
};

#[cfg(test)]
pub use self::tests::{
    verify_finishing_overhang_protection, verify_rest_finishing_focuses_on_boss_and_skips_flats,
    verify_toolpath_inside_rect_boundary,
};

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

fn verify_report_inside_rect_boundary(
    rep: &ToolpathInspectionReport,
    boundary_half_x_mm: f64,
    boundary_half_y_mm: f64,
    tool_radius_mm: f64,
    tol_mm: f64,
) -> Result<(), StepError> {
    if rep.summary.cut_move_count + rep.summary.finish_cut_move_count == 0 {
        return Err(StepError::Assertion(
            "expected non-empty cutting passes inside machining boundary".to_string(),
        ));
    }
    let lim_x = boundary_half_x_mm - tool_radius_mm + tol_mm;
    let lim_y = boundary_half_y_mm - tool_radius_mm + tol_mm;
    if rep.cutting_bounds_min_wcs[0].abs() > lim_x
        || rep.cutting_bounds_max_wcs[0].abs() > lim_x
        || rep.cutting_bounds_min_wcs[1].abs() > lim_y
        || rep.cutting_bounds_max_wcs[1].abs() > lim_y
    {
        return Err(StepError::Assertion(format!(
            "cutting bounds [{:.3}..{:.3}]x[{:.3}..{:.3}] exceed configured machining boundary inset limit ±({lim_x:.3}, {lim_y:.3})",
            rep.cutting_bounds_min_wcs[0],
            rep.cutting_bounds_max_wcs[0],
            rep.cutting_bounds_min_wcs[1],
            rep.cutting_bounds_max_wcs[1]
        )));
    }
    Ok(())
}

fn then_3axis_ops_stay_within_machining_boundary(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .surface_boundary_rest
        .as_ref()
        .ok_or_else(|| StepError::MissingState("surface_boundary_rest".to_string()))?
        .clone();
    let setup_idx = world.active_setup_idx;
    let rep_rough = query_toolpath_inspection_ok(world, setup_idx, 0, false)?;
    let rep_finish = query_toolpath_inspection_ok(world, setup_idx, 1, false)?;

    verify_report_inside_rect_boundary(
        &rep_rough,
        st.boundary_half_x_mm,
        st.boundary_half_y_mm,
        0.5 * st.rough_tool_d_mm,
        0.35,
    )?;
    verify_report_inside_rect_boundary(
        &rep_finish,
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
        .ok_or_else(|| StepError::MissingState("surface_boundary_rest".to_string()))?
        .clone();
    let setup_idx = world.active_setup_idx;
    let rep_rest = query_toolpath_inspection_ok(world, setup_idx, 1, false)?;

    if rep_rest.summary.cutting_distance_mm <= 1.0
        || rep_rest.summary.cut_move_count + rep_rest.summary.finish_cut_move_count == 0
    {
        return Err(StepError::Assertion(format!(
            "rest-machined 3D finishing pass emitted negligible cutting length ({:.3} mm)",
            rep_rest.summary.cutting_distance_mm
        )));
    }
    let far_thresh_r = (st.boss_radius_mm + st.rough_tool_d_mm + 4.5)
        .min(st.boundary_half_x_mm.min(st.boundary_half_y_mm) - 1.0);
    let max_x = rep_rest.cutting_bounds_min_wcs[0]
        .abs()
        .max(rep_rest.cutting_bounds_max_wcs[0].abs());
    let max_y = rep_rest.cutting_bounds_min_wcs[1]
        .abs()
        .max(rep_rest.cutting_bounds_max_wcs[1].abs());
    if max_x > far_thresh_r || max_y > far_thresh_r {
        return Err(StepError::Assertion(format!(
            "rest-machined 3D finishing extended onto already cleared outer flat area (max XY=({max_x:.2}, {max_y:.2}) > {far_thresh_r:.2} mm)"
        )));
    }
    let crease_outer_r = st.boss_radius_mm + 0.75 * st.rough_tool_d_mm + 2.0;
    if rep_rest.cutting_bounds_min_wcs[0] > crease_outer_r
        || rep_rest.cutting_bounds_max_wcs[0] < -crease_outer_r
    {
        return Err(StepError::Assertion(format!(
            "rest-machined 3D finishing did not engage boss crease vicinity (r <= {crease_outer_r:.2} mm)"
        )));
    }
    Ok(())
}

// ── 3-Axis Finishing Overhang Roof Protection Assertions ─────────────────────────────────────────

fn then_no_vertical_plunge_through_overhang_roof(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .overhang_protection
        .as_ref()
        .ok_or_else(|| StepError::MissingState("overhang_protection".to_string()))?
        .clone();
    let setup_idx = world.active_setup_idx;
    let rep = query_toolpath_inspection_ok(world, setup_idx, 0, false)?;

    let cut_count = rep.summary.cut_move_count + rep.summary.finish_cut_move_count;
    if cut_count == 0 {
        return Err(StepError::Assertion(
            "3-axis overhang finishing emitted zero cutting passes".to_string(),
        ));
    }
    if rep.cutting_bounds_max_wcs[2] < st.roof_top_z_wcs - 0.5 {
        return Err(StepError::Assertion(format!(
            "3-axis finishing max Z ({:.2} mm) did not machine overhanging roof top ({:.2} mm)",
            rep.cutting_bounds_max_wcs[2], st.roof_top_z_wcs
        )));
    }
    if rep.cutting_bounds_min_wcs[2] > st.base_top_z_wcs + 0.5 {
        return Err(StepError::Assertion(format!(
            "3-axis finishing min Z ({:.2} mm) did not machine exposed lower floor ({:.2} mm)",
            rep.cutting_bounds_min_wcs[2], st.base_top_z_wcs
        )));
    }
    let tool_r = 0.5 * st.finish_tool_d_mm;
    let max_x = rep.cutting_bounds_min_wcs[0]
        .abs()
        .max(rep.cutting_bounds_max_wcs[0].abs());
    if max_x < st.roof_half_x_mm + tool_r {
        return Err(StepError::Assertion(format!(
            "3-axis finishing max |X| ({max_x:.2} mm) did not extend onto exposed lower floor beyond roof overhang {:.2} mm",
            st.roof_half_x_mm + tool_r
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use chip_cam::{GeneratedToolpath, MotionRole, SegmentMotion3D};

    use super::super::state::OverhangProtectionState;
    use crate::{
        registry::StepError,
        steps::common::{cutting_path_length_mm, is_cut_or_finish_motion},
    };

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
                "full non-rest baseline finishing toolpath has negligible cutting length"
                    .to_string(),
            ));
        }
        if rest_len >= 0.85 * full_len {
            return Err(StepError::Assertion(format!(
                "rest-machined 3D finishing cut length ({rest_len:.2} mm) did not substantially skip cleared flats compared to full finishing ({full_len:.2} mm)"
            )));
        }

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
                        "3-axis finishing emitted an unprotected steep downward FinishCut dive off overhang cliff: {:?} -> {:?}",
                        seg.start_wcs, seg.end_wcs
                    )));
                }
                let mid = seg.sample_point(0.5);
                if mid.x.abs() <= roof_inner_x && mid.z >= st.roof_top_z_wcs - 0.5 {
                    roof_cut_count += 1;
                }
                if mid.x.abs() >= st.roof_half_x_mm + tool_r + 0.5
                    && mid.z <= st.base_top_z_wcs + 0.5
                {
                    lower_floor_cut_count += 1;
                }
            }

            if is_non_rapid {
                for k in 0..=4 {
                    let pt = seg.sample_point(k as f64 / 4.0);
                    if pt.x.abs() < roof_inner_x
                        && pt.y.abs() < roof_inner_y
                        && pt.z < st.roof_top_z_wcs - 0.25
                    {
                        return Err(StepError::Assertion(format!(
                            "3-axis finishing move penetrated beneath overhanging roof at ({:.2}, {:.2}, {:.2})",
                            pt.x, pt.y, pt.z
                        )));
                    }
                }
            }
        }

        if roof_cut_count == 0 {
            return Err(StepError::Assertion(
                "3-axis finishing emitted zero cutting passes across the overhanging roof"
                    .to_string(),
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
}
