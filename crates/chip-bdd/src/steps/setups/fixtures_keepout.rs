//! Workholding fixtures and reusable keep-out region BDD steps (Domain 3, Scenarios 7–9).

#[cfg(test)]
use chip_cam::{GeneratedToolpath, MotionRole, ResolvedSetup, SegmentMotion3D};
#[cfg(test)]
use chip_math::Aabb2;
use chip_math::{DVec2, ParamLength};
use chip_project::{ModelRole, TempExtractGuard, create_private_temp_extract_dir};

use super::helpers::verify_validation_report_has_error_matching;
use crate::{
    driver::DriverKind,
    registry::{StepError, StepRegistry},
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    // ── Workholding fixtures & reusable keep-out regions ───────────────────────────────────────
    reg.when(
        "I add workholding fixtures and a fixture-role model extending beyond the part",
        when_add_workholding_fixtures_and_fixture_model,
    );
    reg.then(
        "the resolved target part bounds match only the target part model without fixture pollution",
        then_target_part_bounds_unpolluted_by_fixtures,
    );
    reg.then(
        "project validation recognizes the fixture-role model as workholding rather than a target part",
        then_validation_recognizes_fixture_role_model,
    );

    reg.when(
        "I link the reusable keep-out region to both operations",
        when_link_reusable_keepout_to_both_ops,
    );
    reg.then(
        "cutting passes in every linked operation stay outside the keep-out region by at least the generated clearance margin",
        then_linked_ops_cutting_passes_stay_outside_keepout,
    );

    reg.when(
        "I configure a negative clearance margin on the keep-out region",
        when_set_negative_keepout_clearance,
    );
}

// ── Workholding Fixtures & Reusable Keep-Out Regions ─────────────────────────────────────────────

fn when_add_workholding_fixtures_and_fixture_model(world: &mut BddWorld) -> Result<(), StepError> {
    let clamp_x = world
        .rng
        .f64_step("fixture_clamp_extra_x_mm", 20.0, 45.0, 2.0);
    let clamp_y = world
        .rng
        .f64_step("fixture_clamp_extra_y_mm", 15.0, 35.0, 2.0);
    let fix_model_id = "fixture_tombstone_1".to_string();

    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    let _report = world.driver.add_workholding_fixtures(
        &mut project,
        doc,
        model_ref,
        DVec2::new(clamp_x, clamp_y),
        &fix_model_id,
    )?;
    world.mark_driver_exercised();

    // Under CLI and MCP drivers, materialize both part and fixture-role STEP files in a workspace
    // dir so the subsequent canonical `And I validate the project` step finds all referenced model files.
    if matches!(world.driver_kind, DriverKind::Cli | DriverKind::Mcp)
        && let Some((model_name, bytes)) = model_ref
    {
        let dir = create_private_temp_extract_dir("bdd_cli_workholding_val")
            .map_err(|e| StepError::Execution(format!("create validation dir: {e}")))?;
        let part_rel = project
            .primary_part_model()
            .map_or(model_name, |m| m.path.as_str());
        let part_path = dir.join(part_rel);
        if let Some(parent) = part_path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)
                .map_err(|e| StepError::Execution(format!("create model parent dir: {e}")))?;
        }
        std::fs::write(&part_path, bytes)
            .map_err(|e| StepError::Execution(format!("write part STEP: {e}")))?;
        std::fs::write(dir.join("tombstone_fixture.step"), bytes)
            .map_err(|e| StepError::Execution(format!("write fixture STEP: {e}")))?;
        world
            .project_state
            .temp_guards
            .push(TempExtractGuard::new(dir.clone()));
        world.project_state.active_validation_dir = Some(dir);
    }

    world.install_project(project);
    let resolved = world
        .query_with_driver(|drv, env| drv.query_setup_inspection(env, 0))?
        .map_err(|e| StepError::Execution(format!("inspect setup with fixtures: {e}")))?;
    world.setups_state.fixture_model_id = Some(fix_model_id);
    world.setups_state.resolved_setup = Some(resolved);
    Ok(())
}

/// Verifies `after.model_aabb_wcs` and `after.stock.aabb_wcs()` are unaffected by fixtures.
/// Exposed publicly for negative unit tests.
#[cfg(test)]
pub fn verify_part_bounds_unpolluted(
    before: &ResolvedSetup,
    after: &ResolvedSetup,
) -> Result<(), StepError> {
    let model_diff = (after.model_aabb_wcs.min - before.model_aabb_wcs.min)
        .abs()
        .max((after.model_aabb_wcs.max - before.model_aabb_wcs.max).abs())
        .max_element();
    if model_diff > 1e-5 {
        return Err(StepError::Assertion(format!(
            "target part bounds shifted by {model_diff:.6} mm after adding fixtures (before={:?}, after={:?})",
            before.model_aabb_wcs, after.model_aabb_wcs
        )));
    }
    let stock_before = before.stock.aabb_wcs();
    let stock_after = after.stock.aabb_wcs();
    let stock_diff = (stock_after.min - stock_before.min)
        .abs()
        .max((stock_after.max - stock_before.max).abs())
        .max_element();
    if stock_diff > 1e-5 {
        return Err(StepError::Assertion(format!(
            "stock bounds shifted by {stock_diff:.6} mm after adding fixtures (before={stock_before:?}, after={stock_after:?})"
        )));
    }
    Ok(())
}

fn then_target_part_bounds_unpolluted_by_fixtures(world: &mut BddWorld) -> Result<(), StepError> {
    let before = world
        .setups_state
        .baseline_resolved_setup
        .as_ref()
        .ok_or_else(|| StepError::MissingState("baseline_resolved_setup".to_string()))?
        .clone();
    let insp = world
        .query_with_driver(|drv, env| drv.query_setup_inspection(env, 0))?
        .map_err(|e| StepError::Assertion(format!("fixture query_setup_inspection failed: {e}")))?;
    let m_min_before = chip_math::DVec3::from_array(before.model_aabb_min_wcs);
    let m_max_before = chip_math::DVec3::from_array(before.model_aabb_max_wcs);
    let s_min_before = chip_math::DVec3::from_array(before.stock_aabb_min_wcs);
    let s_max_before = chip_math::DVec3::from_array(before.stock_aabb_max_wcs);
    let m_min_after = chip_math::DVec3::from_array(insp.model_aabb_min_wcs);
    let m_max_after = chip_math::DVec3::from_array(insp.model_aabb_max_wcs);
    let s_min_after = chip_math::DVec3::from_array(insp.stock_aabb_min_wcs);
    let s_max_after = chip_math::DVec3::from_array(insp.stock_aabb_max_wcs);

    let model_diff = (m_min_before - m_min_after)
        .abs()
        .max((m_max_before - m_max_after).abs())
        .max_element();
    if model_diff > 1e-4 {
        return Err(StepError::Assertion(format!(
            "target part bounds shifted by {model_diff:.6} mm after adding fixtures"
        )));
    }
    let stock_diff = (s_min_before - s_min_after)
        .abs()
        .max((s_max_before - s_max_after).abs())
        .max_element();
    if stock_diff > 1e-4 {
        return Err(StepError::Assertion(format!(
            "stock bounds shifted by {stock_diff:.6} mm after adding fixtures"
        )));
    }
    Ok(())
}

fn then_validation_recognizes_fixture_role_model(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let fix_id = world
        .setups_state
        .fixture_model_id
        .as_deref()
        .ok_or_else(|| StepError::MissingState("fixture_model_id".to_string()))?;

    let primary = project
        .primary_part_model()
        .ok_or_else(|| StepError::Assertion("primary_part_model() returned None".to_string()))?;
    if primary.id == fix_id || primary.role != ModelRole::Part {
        return Err(StepError::Assertion(format!(
            "primary_part_model() unexpectedly returned fixture model {:?}",
            primary
        )));
    }
    if !project.fixture_models().any(|m| m.id == fix_id) {
        return Err(StepError::Assertion(format!(
            "fixture_models() did not include fixture-role model '{fix_id}'"
        )));
    }

    let report = world
        .cam_2d
        .validation_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("validation_report".to_string()))?;
    if !report.is_valid() {
        return Err(StepError::Assertion(format!(
            "expected valid project with fixture-role model, got errors: {:?}",
            report.diagnostics
        )));
    }
    let has_role_warning = report
        .diagnostics
        .iter()
        .any(|d| d.message.to_ascii_lowercase().contains("has role 'part'"));
    if has_role_warning {
        return Err(StepError::Assertion(format!(
            "validation unexpectedly warned that fixture-role model has role 'part': {:?}",
            report.diagnostics
        )));
    }
    Ok(())
}

fn when_link_reusable_keepout_to_both_ops(world: &mut BddWorld) -> Result<(), StepError> {
    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let shared_id = project
        .avoid_regions
        .first()
        .ok_or_else(|| StepError::MissingState("shared avoid_region".to_string()))?
        .id
        .clone();
    let op_ids: Vec<String> = project.setups[0]
        .operations
        .iter()
        .map(|op| op.id.clone())
        .collect();
    world
        .driver
        .link_shared_keepout(&mut project, 0, &shared_id, &op_ids, model_ref)?;
    world.mark_driver_exercised();
    world.install_project(project);
    Ok(())
}

/// Verifies every cutting sample in `tp` stays outside `keepout_box` by at least
/// `tool_radius_mm + clearance_margin_mm - tol`.
/// Exposed publicly for legacy negative unit tests.
#[cfg(test)]
pub fn verify_cutting_passes_outside_keepout_box(
    tp: &GeneratedToolpath,
    keepout_box: Aabb2,
    tool_radius_mm: f64,
    clearance_margin_mm: f64,
) -> Result<(), StepError> {
    let required_dist = tool_radius_mm + clearance_margin_mm;
    let tol = 0.20;
    let mut checked_cuts = 0usize;
    let mut worst_dist = f64::INFINITY;
    let mut worst_pt = DVec2::ZERO;

    for seg in &tp.segments_wcs {
        let role = match seg.motion {
            SegmentMotion3D::Linear { role, .. } | SegmentMotion3D::Arc { role, .. } => role,
            SegmentMotion3D::Rapid => continue,
        };
        if !matches!(
            role,
            MotionRole::Cut | MotionRole::LeadIn | MotionRole::LeadOut | MotionRole::Ramp
        ) {
            continue;
        }
        let len = seg.length_mm();
        let samples = ((len / 0.5).ceil() as usize).clamp(2, 64);
        for i in 0..=samples {
            let t = (i as f64) / (samples as f64);
            let p = seg.sample_point(t);
            let xy = DVec2::new(p.x, p.y);
            let dist = signed_dist_point_to_aabb2(xy, keepout_box);
            checked_cuts += 1;
            if dist < worst_dist {
                worst_dist = dist;
                worst_pt = xy;
            }
        }
    }

    if checked_cuts == 0 {
        return Err(StepError::Assertion(
            "operation produced zero cutting motion samples to verify".to_string(),
        ));
    }
    if worst_dist < required_dist - tol {
        return Err(StepError::Assertion(format!(
            "cutting pass at ({:.2}, {:.2}) intruded into keep-out box: dist={worst_dist:.3} mm < required tool_r+clearance={required_dist:.3} mm (tol={tol})",
            worst_pt.x, worst_pt.y
        )));
    }
    Ok(())
}

#[cfg(test)]
fn signed_dist_point_to_aabb2(p: DVec2, aabb: Aabb2) -> f64 {
    let dx = (aabb.min.x - p.x).max(0.0).max(p.x - aabb.max.x);
    let dy = (aabb.min.y - p.y).max(0.0).max(p.y - aabb.max.y);
    if dx > 0.0 || dy > 0.0 {
        dx.hypot(dy)
    } else {
        // Strictly inside the box: negative distance to nearest edge
        let d_left = p.x - aabb.min.x;
        let d_right = aabb.max.x - p.x;
        let d_bot = p.y - aabb.min.y;
        let d_top = aabb.max.y - p.y;
        -d_left.min(d_right).min(d_bot).min(d_top)
    }
}

fn then_linked_ops_cutting_passes_stay_outside_keepout(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let op_count = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?
        .setups[0]
        .operations
        .len();
    let clearance = world.setups_state.keepout_clearance_mm;

    if op_count < 2 {
        return Err(StepError::Assertion(format!(
            "expected >= 2 linked operations, got {op_count}"
        )));
    }
    for op_idx in 0..op_count {
        let rep = world
            .query_with_driver(|drv, env| drv.query_toolpath_inspection(env, 0, op_idx, true))?
            .map_err(|e| {
                StepError::Assertion(format!(
                    "linked op #{op_idx} toolpath inspection failed: {e}"
                ))
            })?;
        if rep.summary.segment_count == 0 {
            return Err(StepError::Assertion(format!(
                "linked op #{op_idx} produced zero toolpath segments"
            )));
        }
        let ko_clr = rep.min_keepout_clearance_xy_mm.ok_or_else(|| {
            StepError::Assertion(format!(
                "linked op #{op_idx} inspection reported no keep-out XY clearance"
            ))
        })?;
        if ko_clr < clearance - 0.25 {
            return Err(StepError::Assertion(format!(
                "linked op #{op_idx} intruded into keep-out box: min_keepout_clearance_xy_mm={ko_clr:.3} < clearance={clearance:.3} (tol=0.25)"
            )));
        }
    }
    Ok(())
}

fn when_set_negative_keepout_clearance(world: &mut BddWorld) -> Result<(), StepError> {
    world.cam_2d.expected_validation_error =
        Some(then_validation_fails_with_keepout_clearance_error);
    let neg_margin = -world
        .rng
        .f64_step("neg_keepout_clearance_mm", 0.25, 4.0, 0.25);
    let test_axial = world.rng.bool_choice("neg_keepout_test_axial");

    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;

    let shared = project
        .avoid_regions
        .first_mut()
        .ok_or_else(|| StepError::MissingState("shared avoid_region".to_string()))?;
    if test_axial {
        shared.axial_clearance = Some(ParamLength::from_mm(neg_margin));
    } else {
        shared.radial_clearance = Some(ParamLength::from_mm(neg_margin));
    }
    Ok(())
}

pub(super) fn then_validation_fails_with_keepout_clearance_error(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let report = world
        .cam_2d
        .validation_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("validation_report".to_string()))?;
    verify_validation_report_has_error_matching(
        report,
        &["clearance", "must be finite and >= 0"],
        "negative keep-out clearance margin",
    )
}
