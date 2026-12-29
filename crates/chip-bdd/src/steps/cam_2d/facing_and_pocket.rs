//! BDD steps for 2D Facing boundaries, 2D Pockets (enclosed, outside-boss, narrow,
//! wide inside-out), rectangular holding tabs, and 2D rest machining
//! (`facing_and_pocket_2d.feature`, `contour_tabs_and_rest.feature`).

use chip_cam::{DetectedEntryMode, TabProfileKind, ToolpathInspectionReport};
use chip_math::DVec2;

use crate::{
    context::OpTag,
    registry::{StepError, StepRegistry},
    steps::{
        measurement_toolpath_inspector::query_toolpath_inspection_ok, params::FacingBoundaryCase,
    },
    world::BddWorld,
};

#[cfg(test)]
pub use self::tests::{
    verify_enclosed_pocket_helical_entry, verify_facing_bounds_and_z,
    verify_rectangular_tab_vertical_retracts, verify_rest_cuts_restricted_to_corners,
};

pub(super) fn register(reg: &mut StepRegistry) {
    // File 3: facing_and_pocket_2d.feature assertions
    reg.then_param(
        "the facing toolpath machines the top allowance within the {case:FacingBoundaryCase} boundary envelope",
        then_facing_boundary_envelope_respected,
    );
    reg.then(
        "the enclosed pocket enters via a helical ramp inside the pocket walls",
        then_enclosed_pocket_uses_helical_entry,
    );
    reg.then(
        "the outside-boss pocket enters from open air outside the stock edge",
        then_outside_boss_pocket_enters_from_open_air,
    );
    reg.then(
        "the outside-boss pocket clears around the raised boss without gouging it",
        then_outside_boss_pocket_spares_boss,
    );

    // File 4: contour_tabs_and_rest.feature assertions
    reg.then(
        "the toolpath retracts vertically up and bridges horizontally across every generated rectangular tab location",
        then_toolpath_retracts_vertically_over_rectangular_tabs,
    );
    reg.then(
        "the rest machining toolpath cuts only the tight corner material left uncut by the larger roughing cutter",
        then_rest_machining_cuts_only_uncut_corners,
    );
}

// ── File 3: Facing & 2D Pocket Assertions ────────────────────────────────────────────────────────

fn verify_facing_report_bounds_and_z(
    rep: &ToolpathInspectionReport,
    max_allowed_hx: f64,
    max_allowed_hy: f64,
    expected_z: f64,
    label: &str,
) -> Result<(), StepError> {
    if rep.summary.cut_move_count + rep.summary.finish_cut_move_count == 0 {
        return Err(StepError::Assertion(format!(
            "{label}: produced zero cutting passes"
        )));
    }
    let min_z = rep.cutting_bounds_min_wcs[2];
    if (min_z - expected_z).abs() > 0.05 {
        return Err(StepError::Assertion(format!(
            "{label}: cut Z={min_z:.3} mm != expected top allowance Z={expected_z:.3} mm"
        )));
    }
    let tol = 0.25;
    if rep.cutting_bounds_min_wcs[0] < -max_allowed_hx - tol
        || rep.cutting_bounds_max_wcs[0] > max_allowed_hx + tol
        || rep.cutting_bounds_min_wcs[1] < -max_allowed_hy - tol
        || rep.cutting_bounds_max_wcs[1] > max_allowed_hy + tol
    {
        return Err(StepError::Assertion(format!(
            "{label}: cutting XY bounds [{:.2}..{:.2}] x [{:.2}..{:.2}] exceeded allowed ±{max_allowed_hx:.2} x ±{max_allowed_hy:.2}",
            rep.cutting_bounds_min_wcs[0],
            rep.cutting_bounds_max_wcs[0],
            rep.cutting_bounds_min_wcs[1],
            rep.cutting_bounds_max_wcs[1]
        )));
    }
    Ok(())
}

fn then_facing_boundary_envelope_respected(
    world: &mut BddWorld,
    case: FacingBoundaryCase,
) -> Result<(), StepError> {
    let target_z = -world.cam_2d.facing_top_allow_mm;
    let part_x = world.cam_2d.facing_part_x_mm;
    let part_y = world.cam_2d.facing_part_y_mm;
    let side_allow = world.cam_2d.facing_side_allow_mm;
    let sel_w = world.cam_2d.facing_sel_w_mm;
    let sel_h = world.cam_2d.facing_sel_h_mm;
    let tool_r = world.cam_2d.facing_tool_r_mm;
    let setup_idx = world.active_setup_idx;

    let rep = query_toolpath_inspection_ok(world, setup_idx, 0, false)?;
    match case {
        FacingBoundaryCase::StockBoxToolOutside => {
            if rep.summary.cut_move_count + rep.summary.finish_cut_move_count == 0 {
                return Err(StepError::Assertion(
                    "StockBox facing produced zero cuts".to_string(),
                ));
            }
            let stock_z = rep.cutting_bounds_min_wcs[2];
            if (stock_z - target_z).abs() > 0.05 {
                return Err(StepError::Assertion(format!(
                    "StockBox facing cut Z={stock_z:.3} != {target_z:.3}"
                )));
            }
            let stock_hx = 0.5 * part_x + side_allow;
            if rep.cutting_bounds_max_wcs[0] < stock_hx {
                return Err(StepError::Assertion(format!(
                    "StockBox ToolOutsideBoundary facing max X {:.2} did not extend beyond stock edge {stock_hx:.2}",
                    rep.cutting_bounds_max_wcs[0]
                )));
            }
            Ok(())
        }
        FacingBoundaryCase::ModelSilhouetteToolCenter => verify_facing_report_bounds_and_z(
            &rep,
            0.5 * part_x,
            0.5 * part_y,
            target_z,
            "ModelSilhouette CenterOnBoundary",
        ),
        FacingBoundaryCase::SelectedRegionToolInside => verify_facing_report_bounds_and_z(
            &rep,
            0.5 * sel_w - tool_r,
            0.5 * sel_h - tool_r,
            target_z,
            "SelectedRegions ToolInsideBoundary",
        ),
    }
}

fn then_enclosed_pocket_uses_helical_entry(world: &mut BddWorld) -> Result<(), StepError> {
    if world
        .cursor
        .op_params_by_tag(crate::context::OpTag::PrimaryRough)
        .ok()
        .and_then(|p| p.island_half_mm)
        .is_some()
    {
        return crate::steps::cam_boundaries::verify_inside_out_island_helical_entry(world);
    }
    let half_w = 0.5 * world.cam_2d.pocket_enclosed_w_mm;
    let half_h = 0.5 * world.cam_2d.pocket_enclosed_h_mm;
    let tool_r = world.cam_2d.pocket_tool_r_mm;
    let setup_idx = world.active_setup_idx;

    let rep = query_toolpath_inspection_ok(world, setup_idx, 0, false)?;
    if !rep
        .detected_entry_modes
        .contains(&DetectedEntryMode::HelicalRamp)
    {
        return Err(StepError::Assertion(format!(
            "enclosed pocket toolpath missing HelicalRamp entry mode, got {:?}",
            rep.detected_entry_modes
        )));
    }
    let lim_x = half_w - tool_r + 0.15;
    let lim_y = half_h - tool_r + 0.15;
    if rep.cutting_bounds_min_wcs[0].abs() > lim_x
        || rep.cutting_bounds_max_wcs[0].abs() > lim_x
        || rep.cutting_bounds_min_wcs[1].abs() > lim_y
        || rep.cutting_bounds_max_wcs[1].abs() > lim_y
    {
        return Err(StepError::Assertion(format!(
            "enclosed pocket cuts [{:.2}..{:.2}]x[{:.2}..{:.2}] exceeded pocket wall clearance ±({lim_x:.2}, {lim_y:.2})",
            rep.cutting_bounds_min_wcs[0],
            rep.cutting_bounds_max_wcs[0],
            rep.cutting_bounds_min_wcs[1],
            rep.cutting_bounds_max_wcs[1]
        )));
    }
    if !rep.summary.warnings.is_empty() {
        return Err(StepError::Assertion(format!(
            "enclosed pocket helical entry emitted unexpected warnings: {:?}",
            rep.summary.warnings
        )));
    }
    Ok(())
}

fn then_outside_boss_pocket_enters_from_open_air(world: &mut BddWorld) -> Result<(), StepError> {
    let stock_hx = 0.5 * world.cam_2d.pocket_stock_x_mm;
    let stock_hy = 0.5 * world.cam_2d.pocket_stock_y_mm;
    let (setup_idx, op_idx) = world.cursor.op_by_tag(OpTag::OutsideBoss)?;
    let rep = query_toolpath_inspection_ok(world, setup_idx, op_idx, false)?;

    if !rep
        .detected_entry_modes
        .contains(&DetectedEntryMode::OpenAir)
    {
        return Err(StepError::Assertion(format!(
            "outside-boss clearing did not detect OpenAir entry mode, got {:?}",
            rep.detected_entry_modes
        )));
    }
    let max_x = rep.summary.bounds_min_wcs[0]
        .abs()
        .max(rep.summary.bounds_max_wcs[0].abs());
    let max_y = rep.summary.bounds_min_wcs[1]
        .abs()
        .max(rep.summary.bounds_max_wcs[1].abs());
    if max_x < stock_hx - 0.1 && max_y < stock_hy - 0.1 {
        return Err(StepError::Assertion(format!(
            "outside-boss entry bounds ±({max_x:.2}, {max_y:.2}) stayed inside raw stock ±({stock_hx:.2}, {stock_hy:.2})"
        )));
    }
    Ok(())
}

fn then_outside_boss_pocket_spares_boss(world: &mut BddWorld) -> Result<(), StepError> {
    let boss_hx = 0.5 * world.cam_2d.pocket_boss_w_mm;
    let boss_hy = 0.5 * world.cam_2d.pocket_boss_h_mm;
    let tool_r = world.cam_2d.pocket_tool_r_mm;
    let (setup_idx, op_idx) = world.cursor.op_by_tag(OpTag::OutsideBoss)?;
    let rep = query_toolpath_inspection_ok(world, setup_idx, op_idx, true)?;

    let cut_count = rep.summary.cut_move_count + rep.summary.finish_cut_move_count;
    if cut_count == 0 {
        return Err(StepError::Assertion(
            "outside-boss clearing produced zero cutting segments".to_string(),
        ));
    }
    if rep.cutting_bounds_max_wcs[0] < boss_hx + tool_r - 0.5
        || rep.cutting_bounds_min_wcs[0] > -(boss_hx + tool_r - 0.5)
        || rep.cutting_bounds_max_wcs[1] < boss_hy + tool_r - 0.5
        || rep.cutting_bounds_min_wcs[1] > -(boss_hy + tool_r - 0.5)
    {
        return Err(StepError::Assertion(format!(
            "outside-boss clearing bounds [{:.2}..{:.2}]x[{:.2}..{:.2}] did not clear around raised boss ±({boss_hx:.2}, {boss_hy:.2}) + r={tool_r:.2}",
            rep.cutting_bounds_min_wcs[0],
            rep.cutting_bounds_max_wcs[0],
            rep.cutting_bounds_min_wcs[1],
            rep.cutting_bounds_max_wcs[1]
        )));
    }
    Ok(())
}

pub(crate) fn then_narrow_pocket_generation_fails(world: &mut BddWorld) -> Result<(), StepError> {
    let matched = world.cam_2d.last_gen_errors.iter().any(|(_, msg)| {
        let lower = msg.to_ascii_lowercase();
        lower.contains("cannot accommodate cutter")
            || lower.contains("narrow")
            || lower.contains("no collision-free interior offset")
    });
    if !matched {
        return Err(StepError::Assertion(format!(
            "expected PocketTooNarrowForTool error, got: {:?}",
            world.cam_2d.last_gen_errors
        )));
    }
    Ok(())
}

// ── File 4: Rectangular Holding Tabs & 2D Rest Machining ─────────────────────────────────────────

pub(crate) fn given_setup_with_outer_contour_rectangular_tabs(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let features = world.cursor.require_model_features()?.clone();
    let lz = features.size_mm.z;
    let half_x = 0.5 * features.size_mm.x;
    let half_y = 0.5 * features.size_mm.y;

    let tab_count = world.rng.u32_range("rtabs_count", 2, 4);
    let tab_width = world.rng.f64_step("rtabs_width_mm", 5.0, 8.0, 1.0);
    let tab_height = world
        .rng
        .f64_step("rtabs_height_mm", 2.0, (lz * 0.4).min(4.0), 0.5);
    let candidate_xy = vec![
        DVec2::new(-half_x, world.rng.f64_step("rtab_0_y", -4.0, 4.0, 1.0)),
        DVec2::new(half_x, world.rng.f64_step("rtab_1_y", -4.0, 4.0, 1.0)),
        DVec2::new(world.rng.f64_step("rtab_2_x", -14.0, -9.0, 1.0), half_y),
        DVec2::new(world.rng.f64_step("rtab_3_x", 9.0, 14.0, 1.0), -half_y),
    ];
    crate::steps::cam::attach_manual_holding_tabs(
        world,
        tab_count,
        tab_width,
        tab_height,
        TabProfileKind::Rectangular,
        candidate_xy,
    )
}

fn then_toolpath_retracts_vertically_over_rectangular_tabs(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let params = world.cursor.op_params_by_tag(OpTag::OuterContour)?.clone();
    let tab_count = params
        .tab_count
        .ok_or_else(|| StepError::MissingState("OpContextParams.tab_count".to_string()))?;
    let tab_height = params
        .tab_height_mm
        .ok_or_else(|| StepError::MissingState("OpContextParams.tab_height_mm".to_string()))?;
    let part_bottom_z = params
        .part_bottom_z_wcs
        .ok_or_else(|| StepError::MissingState("OpContextParams.part_bottom_z_wcs".to_string()))?;
    let setup_idx = world.active_setup_idx;
    let tool_r = {
        let project = world
            .project_doc()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let tool_id = project.setups[setup_idx].operations[0]
            .tool_id
            .as_ref()
            .ok_or_else(|| StepError::MissingState("rect tab tool_id".to_string()))?;
        let tool = project
            .tool(tool_id)
            .ok_or_else(|| StepError::MissingState("rect tab tool".to_string()))?;
        0.5 * tool.geometry.cutting_diameter_mm()
    };
    let tab_top_z = part_bottom_z + tab_height;

    let rep = query_toolpath_inspection_ok(world, setup_idx, 0, false)?;
    if rep.summary.tab_marker_count != tab_count as usize {
        return Err(StepError::Assertion(format!(
            "expected {tab_count} tab markers, got {}",
            rep.summary.tab_marker_count
        )));
    }
    if rep.summary.tab_markers_wcs.iter().any(|m| m.is_triangular) {
        return Err(StepError::Assertion(
            "rectangular tab markers were incorrectly marked triangular".to_string(),
        ));
    }
    if rep.summary.tab_ramp_move_count < tab_count as usize
        || rep.summary.plunge_move_count < tab_count as usize
    {
        return Err(StepError::Assertion(format!(
            "rectangular tabs missing vertical lifts/bridges/plunges: tab_ramps={}, plunges={}, expected >= {tab_count}",
            rep.summary.tab_ramp_move_count, rep.summary.plunge_move_count
        )));
    }
    let min_bridge_z = rep.min_tab_bridge_z_wcs.ok_or_else(|| {
        StepError::Assertion("missing min_tab_bridge_z_wcs for rectangular tabs".to_string())
    })?;
    if (min_bridge_z - tab_top_z).abs() > 0.1 {
        return Err(StepError::Assertion(format!(
            "rectangular tab bridge Z={min_bridge_z:.3} mm != expected tab_top_z={tab_top_z:.3} mm"
        )));
    }
    if let Some(err) = rep.tab_marker_vs_ramp_center_err_mm
        && err > tool_r + 2.5
    {
        return Err(StepError::Assertion(format!(
            "rectangular tab marker alignment error {err:.3} mm exceeded tolerance {:.2} mm",
            tool_r + 2.5
        )));
    }
    Ok(())
}

/// Verifies a 2D rest machining [`ToolpathInspectionReport`] reaches all four tight pocket corners
/// and cuts strictly less distance than a full pocket sweep.
pub(crate) fn verify_rest_report_corners(
    rep: &ToolpathInspectionReport,
    pocket_w: f64,
    pocket_h: f64,
    rough_r: f64,
) -> Result<(), StepError> {
    let cut_count = rep.summary.cut_move_count + rep.summary.finish_cut_move_count;
    if cut_count == 0 || rep.summary.cutting_distance_mm <= 0.0 {
        return Err(StepError::Assertion(
            "2D rest machining produced zero cutting passes".to_string(),
        ));
    }
    let hx = 0.5 * pocket_w;
    let hy = 0.5 * pocket_h;
    let min_reach_x = (hx - rough_r * 1.8).max(1.0);
    let min_reach_y = (hy - rough_r * 1.8).max(1.0);
    if rep.cutting_bounds_min_wcs[0] > -min_reach_x
        || rep.cutting_bounds_max_wcs[0] < min_reach_x
        || rep.cutting_bounds_min_wcs[1] > -min_reach_y
        || rep.cutting_bounds_max_wcs[1] < min_reach_y
    {
        return Err(StepError::Assertion(format!(
            "2D rest machining bounds [{:.2}..{:.2}]x[{:.2}..{:.2}] did not reach all 4 corners ±({min_reach_x:.2}, {min_reach_y:.2})",
            rep.cutting_bounds_min_wcs[0],
            rep.cutting_bounds_max_wcs[0],
            rep.cutting_bounds_min_wcs[1],
            rep.cutting_bounds_max_wcs[1]
        )));
    }
    Ok(())
}

fn then_rest_machining_cuts_only_uncut_corners(world: &mut BddWorld) -> Result<(), StepError> {
    let pocket_w = world.cam_2d.rest_pocket_w_mm;
    let pocket_h = world.cam_2d.rest_pocket_h_mm;
    let rough_r = 0.5 * world.cam_2d.rest_rough_d_mm;
    let setup_idx = world.active_setup_idx;

    let rep_rough = query_toolpath_inspection_ok(world, setup_idx, 0, false)?;
    let rep_rest = query_toolpath_inspection_ok(world, setup_idx, 1, false)?;
    verify_rest_report_corners(&rep_rest, pocket_w, pocket_h, rough_r)?;
    if rep_rest.summary.cutting_distance_mm >= rep_rough.summary.cutting_distance_mm {
        return Err(StepError::Assertion(format!(
            "2D rest cutting distance ({:.2} mm) was not reduced below full roughing distance ({:.2} mm)",
            rep_rest.summary.cutting_distance_mm, rep_rough.summary.cutting_distance_mm
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use chip_cam::{GeneratedToolpath, MotionRole, SegmentMotion3D};
    use chip_math::DVec2;

    use crate::{
        registry::StepError,
        steps::common::{cutting_xy_aabb, is_cut_or_finish_motion},
    };

    pub fn verify_facing_bounds_and_z(
        tp: &GeneratedToolpath,
        max_allowed_hx: f64,
        max_allowed_hy: f64,
        expected_z: f64,
        label: &str,
    ) -> Result<(), StepError> {
        let (aabb, min_z) = cutting_xy_aabb(tp).ok_or_else(|| {
            StepError::Assertion(format!("{label}: produced zero cutting passes"))
        })?;
        if (min_z - expected_z).abs() > 0.05 {
            return Err(StepError::Assertion(format!(
                "{label}: cut Z={min_z:.3} mm != expected top allowance Z={expected_z:.3} mm"
            )));
        }
        let tol = 0.25;
        if aabb.min.x < -max_allowed_hx - tol
            || aabb.max.x > max_allowed_hx + tol
            || aabb.min.y < -max_allowed_hy - tol
            || aabb.max.y > max_allowed_hy + tol
        {
            return Err(StepError::Assertion(format!(
                "{label}: cutting XY bounds [{:.2}..{:.2}] x [{:.2}..{:.2}] exceeded allowed ±{max_allowed_hx:.2} x ±{max_allowed_hy:.2}",
                aabb.min.x, aabb.max.x, aabb.min.y, aabb.max.y
            )));
        }
        Ok(())
    }

    pub fn verify_enclosed_pocket_helical_entry(
        tp: &GeneratedToolpath,
        half_w: f64,
        half_h: f64,
        tool_r: f64,
    ) -> Result<(), StepError> {
        let mut helical_ramps = 0usize;
        let lim_x = half_w - tool_r + 0.15;
        let lim_y = half_h - tool_r + 0.15;
        for seg in &tp.segments_wcs {
            if let SegmentMotion3D::Arc {
                role: MotionRole::Ramp,
                ..
            } = seg.motion
                && seg.end_wcs.z < seg.start_wcs.z - 1e-4
            {
                helical_ramps += 1;
            }
            let is_in_cut = matches!(
                seg.motion,
                SegmentMotion3D::Linear {
                    role: MotionRole::Cut | MotionRole::FinishCut | MotionRole::Ramp,
                    ..
                } | SegmentMotion3D::Arc {
                    role: MotionRole::Cut | MotionRole::FinishCut | MotionRole::Ramp,
                    ..
                }
            );
            if is_in_cut {
                for pt in [seg.start_wcs, seg.sample_point(0.5), seg.end_wcs] {
                    if pt.x.abs() > lim_x || pt.y.abs() > lim_y {
                        return Err(StepError::Assertion(format!(
                            "enclosed pocket cut ({:.2}, {:.2}) exceeded pocket wall clearance ±({lim_x:.2}, {lim_y:.2})",
                            pt.x, pt.y
                        )));
                    }
                }
            }
        }
        if helical_ramps == 0 {
            return Err(StepError::Assertion(
                "enclosed pocket toolpath contained zero descending helical Ramp arcs".to_string(),
            ));
        }
        if !tp.warnings.is_empty() {
            return Err(StepError::Assertion(format!(
                "enclosed pocket helical entry emitted unexpected warnings: {:?}",
                tp.warnings
            )));
        }
        Ok(())
    }

    pub fn verify_rectangular_tab_vertical_retracts(
        tp: &GeneratedToolpath,
        expected_tab_count: u32,
        tab_top_z_wcs: f64,
        tool_r: f64,
    ) -> Result<(), StepError> {
        if tp.tab_markers_wcs.len() != expected_tab_count as usize {
            return Err(StepError::Assertion(format!(
                "expected {expected_tab_count} tab markers, got {}",
                tp.tab_markers_wcs.len()
            )));
        }
        if tp.tab_markers_wcs.iter().any(|m| m.is_triangular) {
            return Err(StepError::Assertion(
                "rectangular tab markers were incorrectly marked triangular".to_string(),
            ));
        }

        let mut lifts: Vec<DVec2> = Vec::new();
        let mut bridges: Vec<DVec2> = Vec::new();
        let mut plunges: Vec<DVec2> = Vec::new();
        for seg in &tp.segments_wcs {
            let xy_len = DVec2::new(
                seg.end_wcs.x - seg.start_wcs.x,
                seg.end_wcs.y - seg.start_wcs.y,
            )
            .length();
            let dz = seg.end_wcs.z - seg.start_wcs.z;
            match seg.motion {
                SegmentMotion3D::Linear {
                    role: MotionRole::TabRamp,
                    ..
                } => {
                    if xy_len < 1e-4 && dz > 0.1 && (seg.end_wcs.z - tab_top_z_wcs).abs() < 0.08 {
                        lifts.push(DVec2::new(seg.start_wcs.x, seg.start_wcs.y));
                    } else if xy_len > 0.2
                        && (seg.start_wcs.z - tab_top_z_wcs).abs() < 0.08
                        && (seg.end_wcs.z - tab_top_z_wcs).abs() < 0.08
                    {
                        let mid = seg.sample_point(0.5);
                        bridges.push(DVec2::new(mid.x, mid.y));
                    }
                }
                SegmentMotion3D::Linear {
                    role: MotionRole::Plunge,
                    ..
                } if xy_len < 1e-4
                    && dz < -0.1
                    && (seg.start_wcs.z - tab_top_z_wcs).abs() < 0.08 =>
                {
                    plunges.push(DVec2::new(seg.start_wcs.x, seg.start_wcs.y));
                }
                _ => {}
            }
        }

        for (idx, tab) in tp.tab_markers_wcs.iter().enumerate() {
            let c = DVec2::new(tab.center_wcs.x, tab.center_wcs.y);
            let max_dist = 0.5 * tab.width_mm + tool_r + 2.5;
            let has_lift = lifts.iter().any(|p| p.distance(c) <= max_dist);
            let has_bridge = bridges.iter().any(|p| p.distance(c) <= tool_r + 2.0);
            let has_plunge = plunges.iter().any(|p| p.distance(c) <= max_dist);
            if !has_lift || !has_bridge || !has_plunge {
                return Err(StepError::Assertion(format!(
                    "rectangular tab #{idx} at ({:.2}, {:.2}) missing vertical retract pattern (lift={has_lift}, bridge={has_bridge}, plunge={has_plunge})",
                    c.x, c.y
                )));
            }
        }
        Ok(())
    }

    pub fn verify_rest_cuts_restricted_to_corners(
        tp: &GeneratedToolpath,
        pocket_w: f64,
        pocket_h: f64,
        rough_r: f64,
    ) -> Result<(), StepError> {
        let hx = 0.5 * pocket_w;
        let hy = 0.5 * pocket_h;
        let core_hx = (hx - rough_r - 2.0).max(2.0);
        let core_hy = (hy - rough_r - 2.0).max(2.0);

        let corners = [
            DVec2::new(-hx, -hy),
            DVec2::new(hx, -hy),
            DVec2::new(hx, hy),
            DVec2::new(-hx, hy),
        ];
        let mut corner_hit = [false; 4];
        let mut cut_segs = 0usize;

        for seg in &tp.segments_wcs {
            if !is_cut_or_finish_motion(seg) {
                continue;
            }
            cut_segs += 1;
            for t in [0.0, 0.5, 1.0] {
                let p3 = seg.sample_point(t);
                let p2 = DVec2::new(p3.x, p3.y);
                if p2.x.abs() < core_hx && p2.y.abs() < core_hy {
                    return Err(StepError::Assertion(format!(
                        "rest machining cut inside already-cleared central core at ({:.2}, {:.2}) (core ±{core_hx:.2} x ±{core_hy:.2})",
                        p2.x, p2.y
                    )));
                }
                for (ci, &corner) in corners.iter().enumerate() {
                    if p2.distance(corner) <= rough_r * 1.8 {
                        corner_hit[ci] = true;
                    }
                }
            }
        }

        if cut_segs == 0 {
            return Err(StepError::Assertion(
                "2D rest machining produced zero cutting passes".to_string(),
            ));
        }
        if !corner_hit.iter().all(|&h| h) {
            return Err(StepError::Assertion(format!(
                "2D rest machining missed one or more uncut corners: {corner_hit:?}"
            )));
        }
        Ok(())
    }
}
