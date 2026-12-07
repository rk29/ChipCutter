//! Workholding fixtures and reusable keep-out region BDD steps (Domain 3, Scenarios 7–9).

use chip_cam::{
    AdaptiveClearingParams, BoxAnchor27, GeneratedToolpath, GeometrySelectionItem, HeightReference,
    HeightSpec, MotionRole, Operation, OperationKind, PocketStrategyKind, ResolvedSetup,
    SegmentMotion3D, SharedAvoidRegion, StrategyParams, WcsOriginMode,
};
use chip_math::{Aabb2, DVec2, ParamLength};
use chip_project::{ModelRole, TempExtractGuard, create_private_temp_extract_dir};
use chip_sketch::{SketchAnchor, SketchEntity, SketchEntityEntry, SketchLayer, SketchPlaneRef};

use super::{
    helpers::verify_validation_report_has_error_matching, wcs::given_3d_part_in_raw_stock,
};
use crate::{
    builders::{
        geometry::rect_ccw_polyline,
        project::{build_plate_project_and_doc_named, relative_box_stock_with_sheet},
        tools::find_flat_endmill_id,
    },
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

    reg.given(
        "a setup with a 3D part model and two machining operations over the same face",
        given_setup_with_two_ops_over_same_face,
    );
    reg.given(
        "a reusable keep-out region placed inside the machining area with a positive clearance margin",
        given_reusable_keepout_region_inside_machining_area,
    );
    reg.when(
        "I link the reusable keep-out region to both operations",
        when_link_reusable_keepout_to_both_ops,
    );
    reg.then(
        "cutting passes in every linked operation stay outside the keep-out region by at least the generated clearance margin",
        then_linked_ops_cutting_passes_stay_outside_keepout,
    );

    reg.given(
        "a setup with a 3D part model and a reusable keep-out region",
        given_setup_with_part_and_reusable_keepout,
    );
    reg.when(
        "I configure a negative clearance margin on the keep-out region",
        when_set_negative_keepout_clearance,
    );
    reg.then(
        "project validation fails with a keep-out clearance margin error",
        then_validation_fails_with_keepout_clearance_error,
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
    let resolved = project.setups[0]
        .resolve_with_sketches(doc, &project.sketches, project.display_units)
        .map_err(|e| StepError::Execution(format!("resolve setup with fixtures: {e}")))?;
    world.mark_driver_exercised();

    // Under CLI driver, materialize both part and fixture-role STEP files in a workspace dir so
    // the subsequent canonical `And I validate the project` step finds all referenced model files.
    if world.driver_kind == DriverKind::Cli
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

    world.project = Some(project);
    world.setups_state.fixture_model_id = Some(fix_model_id);
    world.setups_state.resolved_setup = Some(resolved);
    Ok(())
}

/// Verifies `after.model_aabb_wcs` and `after.stock.aabb_wcs()` are unaffected by fixtures.
/// Exposed publicly for negative unit tests.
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
        .ok_or_else(|| StepError::MissingState("baseline_resolved_setup".to_string()))?;
    let after = world
        .setups_state
        .resolved_setup
        .as_ref()
        .ok_or_else(|| StepError::MissingState("resolved_setup".to_string()))?;
    verify_part_bounds_unpolluted(before, after)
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

fn given_setup_with_two_ops_over_same_face(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("keepout_part_x_mm", 76.0, 96.0, 2.0);
    let ly = world.rng.f64_step("keepout_part_y_mm", 64.0, 80.0, 2.0);
    let lz = world.rng.f64_step("keepout_part_z_mm", 12.0, 18.0, 1.0);

    let (mut project, doc, step_bytes) = build_plate_project_and_doc_named(
        "Shared Keep-Out Project",
        "bdd_keepout_part.step",
        lx,
        ly,
        lz,
    )?;
    world.set_primary_model_bytes("bdd_keepout_part.step", step_bytes);
    project.setups[0].wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    project.setups[0].stock = relative_box_stock_with_sheet(2.0, 2.0, 0.0, lz + 2.0);

    let tool_id = find_flat_endmill_id(&project)?;
    let tool = project
        .tool(&tool_id)
        .ok_or_else(|| StepError::Execution("flat endmill lookup failed".to_string()))?;
    let tool_r = 0.5 * tool.geometry.cutting_diameter_mm();
    let preset_id = tool.presets.first().map(|p| p.id.clone());

    // Build a machining pocket sketch centered on the top face
    let half_px = 0.42 * lx;
    let half_py = 0.42 * ly;
    let mut mach_sk = SketchLayer::new("sk_mach_area", "Machining Area", "setup_1");
    mach_sk.anchor = SketchAnchor::SetupXy {
        setup_id: "setup_1".to_string(),
        plane_ref: SketchPlaneRef::StockTop,
        z_offset: ParamLength::from_mm(0.0),
    };
    mach_sk.entities.push(SketchEntityEntry {
        id: "e_mach_rect".to_string(),
        name: "Pocket Boundary".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(rect_ccw_polyline(-half_px, -half_py, half_px, half_py)),
    });
    mach_sk.rebuild_regions(None);
    let mach_region_id = mach_sk
        .regions
        .first()
        .ok_or_else(|| {
            StepError::Execution("machining sketch produced no closed region".to_string())
        })?
        .id
        .clone();
    project.sketches.push(mach_sk);

    let sel = vec![GeometrySelectionItem::SketchRegion {
        sketch_id: "sk_mach_area".to_string(),
        region_id: mach_region_id,
    }];

    // Op 1: 2D Pocket (ContourParallel)
    let mut op1 = Operation::new("op1_pocket", "Pocket Pass 1", OperationKind::Pocket2D);
    op1.tool_id = Some(tool_id.clone());
    op1.preset_id = preset_id.clone();
    op1.selections = sel.clone();
    op1.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op1.heights.bottom = HeightSpec::new(HeightReference::StockTop, -2.0);
    op1.passes.multiple_depths = false;
    op1.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op1.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Pocket2D(p) = op1.strategy_mut() {
        p.strategy = PocketStrategyKind::ContourParallel;
    }

    // Op 2: 2D Adaptive Clearing (`Pocket2D` with `PocketStrategyKind::Adaptive`)
    let mut op2 = Operation::new_adaptive_2d("op2_adaptive", "Adaptive Pass 2");
    op2.tool_id = Some(tool_id);
    op2.preset_id = preset_id;
    op2.selections = sel;
    op2.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op2.heights.bottom = HeightSpec::new(HeightReference::StockTop, -2.0);
    op2.passes.multiple_depths = false;
    op2.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op2.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Pocket2D(p) = op2.strategy_mut() {
        p.strategy = PocketStrategyKind::Adaptive(AdaptiveClearingParams::default());
    }

    project.setups[0].operations = vec![op1, op2];

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.setups_state.part_size_xyz_mm = [lx, ly, lz];
    world.setups_state.keepout_tool_radius_mm = tool_r;
    Ok(())
}

fn given_reusable_keepout_region_inside_machining_area(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let keep_w = world.rng.f64_step("keepout_width_mm", 12.0, 18.0, 1.0);
    let keep_h = world.rng.f64_step("keepout_height_mm", 10.0, 16.0, 1.0);
    let cx = world.rng.f64_step("keepout_cx_mm", -5.0, 5.0, 1.0);
    let cy = world.rng.f64_step("keepout_cy_mm", -4.0, 4.0, 1.0);
    let clearance = world.rng.f64_step("keepout_clearance_mm", 1.0, 3.0, 0.5);

    let min_x = cx - 0.5 * keep_w;
    let max_x = cx + 0.5 * keep_w;
    let min_y = cy - 0.5 * keep_h;
    let max_y = cy + 0.5 * keep_h;

    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;

    let mut keep_sk = SketchLayer::new("sk_keepout", "Keep-Out Footprint", "setup_1");
    keep_sk.anchor = SketchAnchor::SetupXy {
        setup_id: "setup_1".to_string(),
        plane_ref: SketchPlaneRef::StockTop,
        z_offset: ParamLength::from_mm(0.0),
    };
    keep_sk.entities.push(SketchEntityEntry {
        id: "e_keepout_rect".to_string(),
        name: "Clamp Keep-Out".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(rect_ccw_polyline(min_x, min_y, max_x, max_y)),
    });
    keep_sk.rebuild_regions(None);
    let keep_region_id = keep_sk
        .regions
        .first()
        .ok_or_else(|| {
            StepError::Execution("keep-out sketch produced no closed region".to_string())
        })?
        .id
        .clone();
    project.sketches.push(keep_sk);

    let mut shared = SharedAvoidRegion::new("shared_keepout_1", "Reusable Clamp Keep-Out");
    shared.selections.push(GeometrySelectionItem::SketchRegion {
        sketch_id: "sk_keepout".to_string(),
        region_id: keep_region_id,
    });
    shared.radial_clearance = Some(ParamLength::from_mm(clearance));
    project.avoid_regions.push(shared);

    world.setups_state.keepout_box_aabb_wcs = Some(Aabb2 {
        min: DVec2::new(min_x, min_y),
        max: DVec2::new(max_x, max_y),
    });
    world.setups_state.keepout_clearance_mm = clearance;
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
    world.project = Some(project);
    Ok(())
}

/// Verifies every cutting sample in `tp` stays outside `keepout_box` by at least
/// `tool_radius_mm + clearance_margin_mm - tol`.
/// Exposed publicly for negative unit tests.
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
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let keepout_box = world
        .setups_state
        .keepout_box_aabb_wcs
        .ok_or_else(|| StepError::MissingState("keepout_box_aabb_wcs".to_string()))?;
    let clearance = world.setups_state.keepout_clearance_mm;
    let tool_r = world.setups_state.keepout_tool_radius_mm;

    let op_count = project.setups[0].operations.len();
    if op_count < 2 {
        return Err(StepError::Assertion(format!(
            "expected >= 2 linked operations, got {op_count}"
        )));
    }
    for op_idx in 0..op_count {
        let (_, tp) = world
            .toolpath_cache
            .get_for_operation(project, 0, op_idx, world.cad_revision)
            .ok_or_else(|| {
                StepError::MissingState(format!("cached toolpath for linked op #{op_idx}"))
            })?;
        verify_cutting_passes_outside_keepout_box(&tp, keepout_box, tool_r, clearance).map_err(
            |e| StepError::Assertion(format!("linked op #{op_idx} failed keep-out check: {e}")),
        )?;
    }
    Ok(())
}

fn given_setup_with_part_and_reusable_keepout(world: &mut BddWorld) -> Result<(), StepError> {
    given_3d_part_in_raw_stock(world)?;
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let shared = SharedAvoidRegion::new("shared_keepout_neg", "Keep-Out Negative Test");
    project.avoid_regions.push(shared);
    Ok(())
}

fn when_set_negative_keepout_clearance(world: &mut BddWorld) -> Result<(), StepError> {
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

fn then_validation_fails_with_keepout_clearance_error(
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
