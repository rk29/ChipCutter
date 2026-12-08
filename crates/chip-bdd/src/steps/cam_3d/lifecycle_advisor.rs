//! BDD steps for operation suppression & Rest DAG invalidation, engagement-aware feedrate
//! optimization, and Machinability Advisor critical hazard detection & fix resolution
//! (`operation_lifecycle_and_advisor.feature`).

use chip_cad::{CadDocument, SurfaceKind};
use chip_cam::{
    BoxAnchor27, ClEvent, DrillCycleKind, FeedOptimizationConfig, FixedBoxXyAlign, FixedBoxZAlign,
    GeneratedToolpath, GeometrySelectionItem, HeightReference, HeightSpec, HoleMachiningMode,
    MachinabilityCheckKind, MachinabilitySeverity, MotionRole, Operation, OperationKind,
    OperationMachinabilityReport, OperationStatus, PocketStrategyKind, RestMachiningMode, Setup,
    StockConfig, StrategyParams, WcsOriginMode, WorkOffsetSlot,
};
use chip_machines::{MachineDefinition, builtin_machine_definitions};
use chip_math::{ArcPolyline2D, ArcSegment2D, DVec2, DVec3, ParamLength};
#[cfg(test)]
use chip_project::BatchGenerationReport;
use chip_project::{ProjectDocument, generate_project_blocking};
use chip_sketch::{SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::{ALUMINUM_6061_T6_ID, MILD_STEEL_1018_ID, ProjectMaterialSelection};

use crate::{
    registry::{StepError, StepRegistry},
    steps::{
        cad::build_parametric_plate_step,
        common::{
            cached_toolpath, flat_endmill, project_with_model, rect_ccw_centered, twist_drill,
        },
        params::{AdvisorHazardOutcome, SuppressionOutput},
    },
    world::BddWorld,
};

use super::state::{FeedOptComparisonState, MachinabilityAdvisorState, OperationLifecycleState};

pub(super) fn register(reg: &mut StepRegistry) {
    // File 4: operation_lifecycle_and_advisor.feature
    reg.given(
        "a setup containing an upstream roughing operation, a downstream rest machining operation, and an additional milling operation with generated toolpaths",
        given_setup_with_rough_rest_and_extra_generated_ops,
    );
    reg.when(
        "I suppress the additional operation in the setup",
        when_suppress_extra_op,
    );
    reg.when(
        "I edit the upstream roughing operation parameters",
        when_edit_upstream_roughing_op,
    );
    reg.then_param(
        "the suppressed operation is excluded from the {artifact:SuppressionOutput}",
        then_suppressed_op_excluded_from_artifact,
    );
    reg.then(
        "both the edited roughing operation and the downstream rest machining operation are flagged out of date",
        then_edited_rough_and_downstream_rest_flagged_dirty,
    );

    reg.given(
        "a setup containing a pocket operation with sharp corners and tight concave arcs alongside a canned drill cycle operation",
        given_setup_with_corner_arc_pocket_and_canned_drill,
    );
    reg.when(
        "I enable engagement-aware feedrate optimization for the setup",
        when_enable_feed_optimization_for_setup,
    );
    reg.then(
        "cutting moves entering sharp corners and concave arcs slow down below the nominal feedrate",
        then_feed_opt_slows_corners_and_concave_arcs,
    );
    reg.then(
        "rapid moves, plunge moves, and canned drill cycles remain completely unaltered",
        then_feed_opt_preserves_rapids_plunges_and_drills,
    );

    reg.given(
        "a setup targeting a low-power desktop machine profile and a metal workpiece material with an overly aggressive cutting operation",
        given_setup_targeting_low_power_machine_with_aggressive_cut,
    );
    reg.when(
        "I run the Machinability Advisor on the setup",
        when_run_advisor_on_setup,
    );
    reg.when(
        "I apply the recommended Machinability Advisor fixes",
        when_apply_recommended_advisor_fix,
    );
    reg.then_param(
        "the Machinability Advisor reports {outcome:AdvisorHazardOutcome}",
        then_advisor_reports_hazard_outcome,
    );
}

fn then_advisor_reports_hazard_outcome(
    world: &mut BddWorld,
    outcome: AdvisorHazardOutcome,
) -> Result<(), StepError> {
    match outcome {
        AdvisorHazardOutcome::CriticalCuttingHazard => {
            then_initial_advisor_flags_critical_hazard_with_fix(world)
        }
        AdvisorHazardOutcome::ZeroCriticalHazards => {
            then_advisor_after_fix_resolves_critical_hazard(world)
        }
    }
}

// ── Operation Suppression & Upstream Rest Invalidation ───────────────────────────────────────────

fn given_setup_with_rough_rest_and_extra_generated_ops(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let lx = world.rng.f64_step("s9_plate_x_mm", 70.0, 90.0, 10.0);
    let ly = world.rng.f64_step("s9_plate_y_mm", 60.0, 80.0, 10.0);
    let lz = world.rng.f64_step("s9_plate_z_mm", 12.0, 18.0, 2.0);
    let pocket_w = world.rng.f64_step("s9_pocket_w_mm", 34.0, 44.0, 2.0);
    let pocket_h = world.rng.f64_step("s9_pocket_h_mm", 28.0, 36.0, 2.0);
    let rough_d = world.rng.f64_step("s9_rough_d_mm", 8.0, 10.0, 2.0);
    let rest_d = world.rng.f64_step("s9_rest_d_mm", 3.0, 4.0, 1.0);
    let extra_tnum = world.rng.u32_range("s9_extra_tnum", 7, 15);

    let step_text =
        build_parametric_plate_step("bdd_lifecycle.step", [lx, ly, lz], 0.0, &[], &[], false)?;
    let cad_doc = crate::steps::common::load_step_doc("bdd_lifecycle.step", step_text.as_bytes())?;

    let rough_tool = flat_endmill("bdd_s9_rough", 1, rough_d)
        .flute_length(20.0)
        .build();
    let rest_tool = flat_endmill("bdd_s9_rest", 2, rest_d)
        .flute_length(16.0)
        .build();
    let extra_tool = flat_endmill("bdd_s9_extra", extra_tnum, 6.0)
        .flute_length(18.0)
        .build();

    let mut setup = Setup::new("setup_1", "Setup 1 — Lifecycle", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = crate::steps::common::relative_box_stock_z(2.0, 1.0, 0.0, lz + 1.0);

    let mut sk = SketchLayer::new("sk_s9_pocket", "Pocket Boundary", &setup.id);
    sk.entities.push(SketchEntityEntry {
        id: "ent_s9_pkt".to_string(),
        name: "Pocket Rect".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(rect_ccw_centered(0.0, 0.0, pocket_w, pocket_h)),
    });
    sk.rebuild_regions(None);

    let pkt_sel = GeometrySelectionItem::SketchEntity {
        sketch_id: "sk_s9_pocket".to_string(),
        entity_id: "ent_s9_pkt".to_string(),
        reverse: false,
        side_flip: false,
    };

    // Op 0: Upstream pocket roughing
    let mut op_rough = Operation::new("op_s9_rough", "Pocket Roughing", OperationKind::Pocket2D);
    op_rough.tool_id = Some(rough_tool.id.clone());
    op_rough.preset_id = rough_tool.presets.first().map(|p| p.id.clone());
    op_rough.selections = vec![pkt_sel.clone()];
    op_rough.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op_rough.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -5.0);
    op_rough.passes.max_stepdown = ParamLength::from_mm(2.5);
    op_rough.passes.stock_to_leave_radial = ParamLength::from_mm(0.4);
    op_rough.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);

    // Op 1: Downstream rest machining referencing preceding roughing
    let mut op_rest = Operation::new("op_s9_rest", "Pocket Rest Cleanup", OperationKind::Pocket2D);
    op_rest.tool_id = Some(rest_tool.id.clone());
    op_rest.preset_id = rest_tool.presets.first().map(|p| p.id.clone());
    op_rest.selections = vec![pkt_sel];
    op_rest.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op_rest.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -5.0);
    op_rest.passes.max_stepdown = ParamLength::from_mm(2.5);
    op_rest.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op_rest.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    op_rest.passes.rest_machining.mode = RestMachiningMode::FromPrecedingOperations {
        source_op_ids: vec![op_rough.id.clone()],
    };

    // Op 2: Additional facing operation to be suppressed
    let extra_name = "Extra Top Facing Op".to_string();
    let mut op_extra = Operation::new("op_s9_extra", &extra_name, OperationKind::Facing);
    op_extra.tool_id = Some(extra_tool.id.clone());
    op_extra.preset_id = extra_tool.presets.first().map(|p| p.id.clone());
    op_extra.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_extra.heights.bottom = HeightSpec::new(HeightReference::ModelTop, 0.0);

    setup.operations = vec![op_rough, op_rest, op_extra];

    let mut project = project_with_model(
        world,
        "Operation Lifecycle & Rest Invalidation Project",
        "bdd_lifecycle.step",
        step_text.as_bytes(),
        setup,
    );
    project.ensure_tool_embedded(&rough_tool);
    project.ensure_tool_embedded(&rest_tool);
    project.ensure_tool_embedded(&extra_tool);
    project.sketches.push(sk);

    // Initial full generation so all 3 operations start clean & cached
    let init_batch = generate_project_blocking(
        &mut project,
        &cad_doc,
        &mut world.toolpath_cache,
        world.cad_revision,
    );
    if !init_batch.is_ok() {
        return Err(StepError::Execution(format!(
            "initial lifecycle generation errors: {:?}",
            init_batch.errors
        )));
    }

    world.project = Some(project);
    world.cad_doc = Some(cad_doc);
    world.active_setup_idx = 0;
    world.cam_3d.lifecycle = Some(OperationLifecycleState {
        suppressed_op_name: extra_name,
        suppressed_tool_number: extra_tnum,
        active_ops_generated_before_edit: false,
        suppressed_op_cached_before_edit: false,
    });
    Ok(())
}

fn when_suppress_extra_op(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let model_ref = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let suppress_id = project.setups[world.active_setup_idx].operations[2]
        .id
        .clone();
    world
        .driver
        .suppress_operation(project, world.active_setup_idx, &suppress_id, model_ref)?;
    world.mark_driver_exercised();
    // Clear cache so the subsequent canonical generation cleanly records only active operations.
    world.toolpath_cache.clear();
    Ok(())
}

fn when_edit_upstream_roughing_op(world: &mut BddWorld) -> Result<(), StepError> {
    let new_stepdown = world.rng.f64_step("s9_edited_stepdown_mm", 1.2, 2.0, 0.2);
    let setup_idx = world.active_setup_idx;
    let cad_rev = world.cad_revision;
    let (active_cached, suppressed_cached) = {
        let project = world
            .project
            .as_ref()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let rough_ok = world
            .toolpath_cache
            .get_for_operation(project, setup_idx, 0, cad_rev)
            .is_some();
        let rest_ok = world
            .toolpath_cache
            .get_for_operation(project, setup_idx, 1, cad_rev)
            .is_some();
        let sup_present = world
            .toolpath_cache
            .get_for_operation(project, setup_idx, 2, cad_rev)
            .is_some();
        (rough_ok && rest_ok, sup_present)
    };
    if let Some(st) = world.cam_3d.lifecycle.as_mut() {
        st.active_ops_generated_before_edit = active_cached;
        st.suppressed_op_cached_before_edit = suppressed_cached;
    }

    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let model_ref = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let rough_id = project.setups[setup_idx].operations[0].id.clone();
    let _invalidated = world.driver.edit_operation_stepdown(
        project,
        setup_idx,
        &rough_id,
        new_stepdown,
        model_ref,
    )?;
    world.mark_driver_exercised();
    Ok(())
}

fn then_suppressed_op_excluded_from_artifact(
    world: &mut BddWorld,
    artifact: SuppressionOutput,
) -> Result<(), StepError> {
    match artifact {
        SuppressionOutput::GeneratedToolpaths => {
            then_suppressed_op_excluded_from_generated_toolpaths(world)
        }
        SuppressionOutput::PostedGcode => then_suppressed_op_excluded_from_posted_gcode(world),
    }
}

/// Verifies that the suppressed operation was excluded from `posted_files`.
fn verify_suppressed_excluded_from_posted_files(
    posted_files: &[chip_post::PostOutputFile],
    suppressed_op_name: &str,
    suppressed_tool_number: u32,
) -> Result<(), StepError> {
    if posted_files.is_empty() {
        return Err(StepError::Assertion(
            "posting produced zero G-code output files".to_string(),
        ));
    }
    for f in posted_files {
        if f.operation_names.iter().any(|n| n == suppressed_op_name) {
            return Err(StepError::Assertion(format!(
                "suppressed operation '{suppressed_op_name}' appeared in posted file '{}' operation_names: {:?}",
                f.filename, f.operation_names
            )));
        }
        if f.tool_numbers.contains(&suppressed_tool_number) {
            return Err(StepError::Assertion(format!(
                "suppressed operation tool T{suppressed_tool_number} appeared in posted file '{}' tool_numbers: {:?}",
                f.filename, f.tool_numbers
            )));
        }
        if f.content.contains(suppressed_op_name) {
            return Err(StepError::Assertion(format!(
                "suppressed operation '{suppressed_op_name}' leaked into posted G-code content of '{}'",
                f.filename
            )));
        }
    }
    Ok(())
}

/// Verifies that the suppressed operation was excluded from both `regen_batch` and `posted_files`.
/// Exposed publicly for negative unit testing.
#[cfg(test)]
pub fn verify_suppressed_excluded_from_gen_and_post(
    regen_batch: &BatchGenerationReport,
    posted_files: &[chip_post::PostOutputFile],
    suppressed_op_name: &str,
    suppressed_tool_number: u32,
) -> Result<(), StepError> {
    if regen_batch.generated.is_empty() {
        return Err(StepError::Assertion(
            "regeneration produced zero toolpaths for active operations".to_string(),
        ));
    }
    if regen_batch.generated.iter().any(|(scope, op_id, _)| {
        scope.contains(suppressed_op_name) || op_id.contains(suppressed_op_name)
    }) {
        return Err(StepError::Assertion(format!(
            "suppressed operation '{suppressed_op_name}' appeared in regenerated batch"
        )));
    }
    verify_suppressed_excluded_from_posted_files(
        posted_files,
        suppressed_op_name,
        suppressed_tool_number,
    )
}

/// Verifies that editing the upstream roughing op flagged both itself and the downstream rest op
/// `OperationStatus::Dirty` AND invalidated cached entries for both operations.
/// Exposed publicly for negative unit testing.
pub fn verify_upstream_edit_flags_downstream_rest_dirty(
    project: &ProjectDocument,
    setup_idx: usize,
    rough_idx: usize,
    rest_idx: usize,
    cache: &chip_project::ToolpathCache,
    cad_revision: u64,
) -> Result<(), StepError> {
    let setup = project
        .setups
        .get(setup_idx)
        .ok_or_else(|| StepError::MissingState("setup".to_string()))?;
    let rough_op = setup
        .operations
        .get(rough_idx)
        .ok_or_else(|| StepError::MissingState("rough op".to_string()))?;
    let rest_op = setup
        .operations
        .get(rest_idx)
        .ok_or_else(|| StepError::MissingState("rest op".to_string()))?;

    if rough_op.runtime_status != OperationStatus::Dirty {
        return Err(StepError::Assertion(format!(
            "edited upstream roughing op '{}' status is {:?}, expected Dirty",
            rough_op.name, rough_op.runtime_status
        )));
    }
    if rest_op.runtime_status != OperationStatus::Dirty {
        return Err(StepError::Assertion(format!(
            "downstream rest op '{}' status is {:?}, expected Dirty after upstream edit",
            rest_op.name, rest_op.runtime_status
        )));
    }
    if cache
        .get_for_operation(project, setup_idx, rough_idx, cad_revision)
        .is_some()
    {
        return Err(StepError::Assertion(
            "edited upstream roughing op unexpectedly remained valid in ToolpathCache".to_string(),
        ));
    }
    if cache
        .get_for_operation(project, setup_idx, rest_idx, cad_revision)
        .is_some()
    {
        return Err(StepError::Assertion(
            "downstream rest op unexpectedly remained valid in ToolpathCache after upstream edit"
                .to_string(),
        ));
    }
    Ok(())
}

fn then_suppressed_op_excluded_from_generated_toolpaths(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .lifecycle
        .as_ref()
        .ok_or_else(|| StepError::MissingState("lifecycle".to_string()))?;
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let setup_idx = world.active_setup_idx;
    let sup_op = &project.setups[setup_idx].operations[2];
    if !sup_op.suppressed {
        return Err(StepError::Assertion(format!(
            "expected operation '{}' to be marked suppressed",
            st.suppressed_op_name
        )));
    }
    if !st.active_ops_generated_before_edit {
        return Err(StepError::Assertion(
            "regeneration did not produce toolpaths for active operations".to_string(),
        ));
    }
    if st.suppressed_op_cached_before_edit
        || world
            .toolpath_cache
            .get_for_operation(project, setup_idx, 2, world.cad_revision)
            .is_some()
    {
        return Err(StepError::Assertion(format!(
            "suppressed operation '{}' unexpectedly appeared in generated toolpaths",
            st.suppressed_op_name
        )));
    }
    Ok(())
}

fn then_suppressed_op_excluded_from_posted_gcode(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .lifecycle
        .as_ref()
        .ok_or_else(|| StepError::MissingState("lifecycle".to_string()))?;
    verify_suppressed_excluded_from_posted_files(
        &world.posted_files,
        &st.suppressed_op_name,
        st.suppressed_tool_number,
    )
}

fn then_edited_rough_and_downstream_rest_flagged_dirty(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_upstream_edit_flags_downstream_rest_dirty(
        project,
        world.active_setup_idx,
        0,
        1,
        &world.toolpath_cache,
        world.cad_revision,
    )
}

// ── Engagement-Aware Feedrate Optimization ───────────────────────────────────────────────────────

fn given_setup_with_corner_arc_pocket_and_canned_drill(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let tool_d = world.rng.f64_step("s10_mill_d_mm", 4.0, 6.0, 2.0);
    let tool_r = 0.5 * tool_d;
    let drill_d = world.rng.f64_step("s10_drill_d_mm", 4.0, 6.0, 1.0);
    let nom_feed = world
        .rng
        .f64_step("s10_nom_feed_mm_min", 700.0, 1100.0, 100.0);
    let plunge_feed = world
        .rng
        .f64_step("s10_plunge_feed_mm_min", 200.0, 320.0, 40.0);
    let min_frac = world.rng.f64_step("s10_min_feed_frac", 0.35, 0.50, 0.05);
    // Fillet radius on one corner sized strictly inside `(1.5 * tool_r, 3.0 * tool_r)` so the offset
    // toolpath arc radius `R_arc = fillet_r - tool_r` is strictly in `(tool_r, 4 * tool_r)`? Wait:
    // internal_arc_feed_scale triggers for `tool_r < R_arc < 4.0 * tool_r`!
    // So if contour corner fillet radius is `R_wall = 2.6 * tool_r`, offset interior path arc radius
    // is `R_arc = R_wall - tool_r = 1.6 * tool_r`, which is strictly in `(tool_r, 4 * tool_r)`!
    let fillet_r = (2.6 * tool_r).max(tool_r + 2.5);

    let lx = 80.0;
    let ly = 70.0;
    let lz = 16.0;
    let hole_x = world.rng.f64_step("s10_hole_x_mm", 22.0, 30.0, 2.0);
    let hole_y = world.rng.f64_step("s10_hole_y_mm", 18.0, 24.0, 2.0);
    let step_text = build_parametric_plate_step(
        "bdd_feedopt_plate.step",
        [lx, ly, lz],
        0.0,
        &[(0.5 * lx + hole_x, 0.5 * ly + hole_y, 0.5 * drill_d)],
        &[],
        false,
    )?;
    let cad_doc =
        crate::steps::common::load_step_doc("bdd_feedopt_plate.step", step_text.as_bytes())?;

    let hole_face = cad_doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder {
                    is_internal: true,
                    ..
                }
            )
        })
        .ok_or_else(|| StepError::Execution("missing cylindrical hole face".to_string()))?;
    let hole_binding = cad_doc
        .bind_face(hole_face.id)
        .ok_or_else(|| StepError::Execution("failed to bind cylindrical hole face".to_string()))?;

    let mill = flat_endmill("bdd_s10_mill", 1, tool_d)
        .flute_length(18.0)
        .build();
    let drill = twist_drill("bdd_s10_drill", 2, drill_d)
        .flute_length(24.0)
        .stickout(30.0)
        .overall_length(58.0)
        .build();

    let mut setup = Setup::new("setup_1", "Setup 1 — Feed Opt", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = crate::steps::common::relative_box_stock_z(0.0, 0.0, 0.0, lz);

    // Closed CCW pocket contour with 3 sharp 90° corners AND 1 concave fillet arc of radius `fillet_r`
    // centered at `(hx - fillet_r, hy - fillet_r)`!
    let hx = 18.0;
    let hy = 15.0;
    let r = fillet_r;
    let arc_center = DVec2::new(hx - r, hy - r);
    let poly = ArcPolyline2D {
        segments: vec![
            // Bottom edge: (-hx, -hy) -> (hx, -hy) (sharp 90° corners at both ends)
            ArcSegment2D::Line {
                start: DVec2::new(-hx, -hy),
                end: DVec2::new(hx, -hy),
            },
            // Right edge: (hx, -hy) -> (hx, hy - r)
            ArcSegment2D::Line {
                start: DVec2::new(hx, -hy),
                end: DVec2::new(hx, hy - r),
            },
            // Concave top-right fillet arc (CCW)
            ArcSegment2D::Arc {
                start: DVec2::new(hx, hy - r),
                end: DVec2::new(hx - r, hy),
                center: arc_center,
                radius: r,
                ccw: true,
            },
            // Top edge: (hx - r, hy) -> (-hx, hy)
            ArcSegment2D::Line {
                start: DVec2::new(hx - r, hy),
                end: DVec2::new(-hx, hy),
            },
            // Left edge: (-hx, hy) -> (-hx, -hy)
            ArcSegment2D::Line {
                start: DVec2::new(-hx, hy),
                end: DVec2::new(-hx, -hy),
            },
        ],
        closed: true,
    };
    let mut sk = SketchLayer::new("sk_s10", "Corner & Arc Pocket", &setup.id);
    sk.entities.push(SketchEntityEntry {
        id: "ent_s10_pkt".to_string(),
        name: "Mixed Corner Arc Loop".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(poly),
    });
    sk.rebuild_regions(None);

    // Op 0: Contour-parallel pocket pass offsetting INWARD so all 90° interior corners stay sharp
    // and the concave top-right fillet arc stays an internal G17 arc of radius `fillet_r - tool_r`!
    let mut op_pkt = Operation::new("op_s10_pkt", "Corner & Arc Pocket", OperationKind::Pocket2D);
    op_pkt.tool_id = Some(mill.id.clone());
    op_pkt.preset_id = mill.presets.first().map(|p| p.id.clone());
    op_pkt.feed_overrides.cutting_feed_mm_min = Some(nom_feed);
    op_pkt.feed_overrides.plunge_feed_mm_min = Some(plunge_feed);
    op_pkt.selections = vec![GeometrySelectionItem::SketchEntity {
        sketch_id: "sk_s10".to_string(),
        entity_id: "ent_s10_pkt".to_string(),
        reverse: false,
        side_flip: false,
    }];
    op_pkt.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_pkt.heights.bottom = HeightSpec::new(HeightReference::StockTop, -3.0);
    op_pkt.passes.multiple_depths = false;
    op_pkt.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op_pkt.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    op_pkt.passes.feed_optimization = FeedOptimizationConfig::default();
    op_pkt.linking.lead_in.enabled = false;
    op_pkt.linking.lead_out.enabled = false;
    op_pkt.linking.entry_mode = chip_cam::EntryStrategy::Plunge;
    if let StrategyParams::Pocket2D(p) = op_pkt.strategy_mut() {
        p.strategy = PocketStrategyKind::ContourParallel;
        p.stepover = ParamLength::from_mm(0.55 * tool_d);
    }

    // Op 1: Canned drill cycle operation
    let mut op_drill = Operation::new(
        "op_s10_drill",
        "Canned Peck Drill",
        OperationKind::DrillBore,
    );
    op_drill.tool_id = Some(drill.id.clone());
    op_drill.preset_id = drill.presets.first().map(|p| p.id.clone());
    op_drill.feed_overrides.plunge_feed_mm_min = Some(plunge_feed);
    op_drill.selections = vec![GeometrySelectionItem::CylindricalHole {
        binding: hole_binding,
    }];
    op_drill.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_drill.heights.bottom = HeightSpec::new(HeightReference::StockTop, -10.0);
    op_drill.passes.feed_optimization = FeedOptimizationConfig::default();
    if let StrategyParams::DrillBore(p) = op_drill.strategy_mut() {
        p.mode = HoleMachiningMode::Drill;
        p.cycle_kind = DrillCycleKind::DeepPeck;
        p.peck_depth = ParamLength::from_mm(3.0);
    }

    setup.operations = vec![op_pkt, op_drill];

    let mut project = project_with_model(
        world,
        "Feedrate Optimization Project",
        "bdd_feedopt_plate.step",
        step_text.as_bytes(),
        setup,
    );
    project.ensure_tool_embedded(&mill);
    project.ensure_tool_embedded(&drill);
    project.sketches.push(sk);

    world.project = Some(project);
    world.cad_doc = Some(cad_doc);
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.cam_3d.feed_opt = Some(FeedOptComparisonState {
        nominal_cut_feed_mm_min: nom_feed,
        min_feed_fraction: min_frac,
        tool_radius_mm: tool_r,
        baseline_pocket: None,
        baseline_drill: None,
    });
    Ok(())
}

fn when_enable_feed_optimization_for_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let base_pkt = cached_toolpath(world, setup_idx, 0, "baseline pocket")?;
    let base_drill = cached_toolpath(world, setup_idx, 1, "baseline drill")?;
    let min_frac = {
        let st = world
            .cam_3d
            .feed_opt
            .as_mut()
            .ok_or_else(|| StepError::MissingState("feed_opt".to_string()))?;
        st.baseline_pocket = Some(base_pkt);
        st.baseline_drill = Some(base_drill);
        st.min_feed_fraction
    };

    // Enable corner slowdown + internal arc scaling on BOTH ops, then clear cache for next canonical generation.
    let opt_cfg = FeedOptimizationConfig {
        enabled: true,
        corner_slowdown: true,
        min_feed_fraction: min_frac,
        corner_angle_threshold_deg: 25.0,
        slowdown_distance: ParamLength::from_mm(4.0),
        internal_arc_scaling: true,
        chip_thinning_boost: false,
        max_thinning_multiplier: 1.5,
    };
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    for op in &mut project.setups[setup_idx].operations {
        op.passes.feed_optimization = opt_cfg.clone();
    }
    world.toolpath_cache.clear();
    Ok(())
}

/// Verifies that engagement-aware feedrate optimization slowed BOTH linear cutting moves approaching
/// sharp corners AND concave `G17` cutting arc moves below `nominal_cut_feed_mm_min` (while respecting
/// `min_feed_fraction`). Exposed publicly for negative unit testing.
pub fn verify_feed_opt_slows_corners_and_concave_arcs(
    baseline: &GeneratedToolpath,
    optimized: &GeneratedToolpath,
    nominal_cut_feed_mm_min: f64,
    min_feed_fraction: f64,
) -> Result<(), StepError> {
    let min_allowed_feed = nominal_cut_feed_mm_min * min_feed_fraction - 0.5;
    let base_min_linear = baseline
        .events
        .iter()
        .filter_map(|ev| match *ev {
            ClEvent::LinearMove {
                feed_mm_min,
                role: MotionRole::Cut | MotionRole::FinishCut,
                ..
            } => Some(feed_mm_min),
            _ => None,
        })
        .fold(f64::INFINITY, f64::min);

    let mut opt_slowed_linear = 0usize;
    let mut opt_slowed_arc = 0usize;
    let mut opt_total_arc = 0usize;

    for ev in &optimized.events {
        match *ev {
            ClEvent::LinearMove {
                feed_mm_min,
                role: MotionRole::Cut | MotionRole::FinishCut,
                ..
            } => {
                if feed_mm_min < min_allowed_feed {
                    return Err(StepError::Assertion(format!(
                        "optimized linear cut feed {feed_mm_min:.2} dropped below min floor {min_allowed_feed:.2}"
                    )));
                }
                if feed_mm_min < base_min_linear - 1.0 {
                    opt_slowed_linear += 1;
                }
            }
            ClEvent::ArcMove {
                feed_mm_min,
                role: MotionRole::Cut | MotionRole::FinishCut,
                ..
            } => {
                opt_total_arc += 1;
                if feed_mm_min < min_allowed_feed {
                    return Err(StepError::Assertion(format!(
                        "optimized arc cut feed {feed_mm_min:.2} dropped below min floor {min_allowed_feed:.2}"
                    )));
                }
                if feed_mm_min < nominal_cut_feed_mm_min - 1.0 {
                    opt_slowed_arc += 1;
                }
            }
            _ => {}
        }
    }

    if opt_slowed_linear == 0 {
        return Err(StepError::Assertion(format!(
            "expected corner slowdown to reduce linear cutting feed below baseline {base_min_linear:.2} mm/min"
        )));
    }
    if opt_total_arc == 0 || opt_slowed_arc == 0 {
        return Err(StepError::Assertion(format!(
            "expected internal concave arc scaling to slow arc cutting feed below {nominal_cut_feed_mm_min:.2} mm/min (arcs={opt_total_arc}, slowed={opt_slowed_arc})"
        )));
    }
    Ok(())
}

/// Verifies rapid moves, plunge moves, and canned drill cycles are 100% unaltered by feed optimization.
/// Exposed publicly for negative unit testing.
pub fn verify_feed_opt_preserves_rapids_plunges_and_drills(
    baseline_pkt: &GeneratedToolpath,
    optimized_pkt: &GeneratedToolpath,
    baseline_drill: &GeneratedToolpath,
    optimized_drill: &GeneratedToolpath,
) -> Result<(), StepError> {
    let extract_rapids = |tp: &GeneratedToolpath| -> Vec<DVec3> {
        tp.events
            .iter()
            .filter_map(|ev| match *ev {
                ClEvent::RapidMove { end_wcs } => Some(end_wcs),
                _ => None,
            })
            .collect()
    };
    let extract_plunges = |tp: &GeneratedToolpath| -> Vec<(DVec3, f64)> {
        tp.events
            .iter()
            .filter_map(|ev| match *ev {
                ClEvent::LinearMove {
                    end_wcs,
                    feed_mm_min,
                    role: MotionRole::Plunge,
                } => Some((end_wcs, feed_mm_min)),
                _ => None,
            })
            .collect()
    };

    let base_rapids = extract_rapids(baseline_pkt);
    let opt_rapids = extract_rapids(optimized_pkt);
    if base_rapids.is_empty() || base_rapids != opt_rapids {
        return Err(StepError::Assertion(format!(
            "rapid moves altered by feedrate optimization (base={}, opt={})",
            base_rapids.len(),
            opt_rapids.len()
        )));
    }

    let base_plunges = extract_plunges(baseline_pkt);
    let opt_plunges = extract_plunges(optimized_pkt);
    if base_plunges.is_empty() || base_plunges != opt_plunges {
        return Err(StepError::Assertion(format!(
            "plunge moves altered by feedrate optimization (base={base_plunges:?}, opt={opt_plunges:?})"
        )));
    }

    let has_drill_cycle = baseline_drill
        .events
        .iter()
        .any(|ev| matches!(ev, ClEvent::DrillCycle { .. }));
    if !has_drill_cycle {
        return Err(StepError::Assertion(
            "baseline drill operation emitted zero canned DrillCycle events".to_string(),
        ));
    }
    if baseline_drill.events != optimized_drill.events {
        return Err(StepError::Assertion(
            "canned drill cycle operation was altered by feedrate optimization".to_string(),
        ));
    }
    Ok(())
}

fn then_feed_opt_slows_corners_and_concave_arcs(world: &mut BddWorld) -> Result<(), StepError> {
    let opt_pkt = cached_toolpath(world, world.active_setup_idx, 0, "optimized pocket")?;
    let st = world
        .cam_3d
        .feed_opt
        .as_ref()
        .ok_or_else(|| StepError::MissingState("feed_opt".to_string()))?;
    let base_pkt = st
        .baseline_pocket
        .as_ref()
        .ok_or_else(|| StepError::MissingState("baseline_pocket".to_string()))?;
    verify_feed_opt_slows_corners_and_concave_arcs(
        base_pkt,
        &opt_pkt,
        st.nominal_cut_feed_mm_min,
        st.min_feed_fraction,
    )
}

fn then_feed_opt_preserves_rapids_plunges_and_drills(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let opt_pkt = cached_toolpath(world, world.active_setup_idx, 0, "optimized pocket")?;
    let opt_drill = cached_toolpath(world, world.active_setup_idx, 1, "optimized drill")?;
    let st = world
        .cam_3d
        .feed_opt
        .as_ref()
        .ok_or_else(|| StepError::MissingState("feed_opt".to_string()))?;
    let base_pkt = st
        .baseline_pocket
        .as_ref()
        .ok_or_else(|| StepError::MissingState("baseline_pocket".to_string()))?;
    let base_drill = st
        .baseline_drill
        .as_ref()
        .ok_or_else(|| StepError::MissingState("baseline_drill".to_string()))?;
    verify_feed_opt_preserves_rapids_plunges_and_drills(base_pkt, &opt_pkt, base_drill, &opt_drill)
}

// ── Machinability Advisor Critical Hazard Detection & Fix ────────────────────────────────────────

fn given_setup_targeting_low_power_machine_with_aggressive_cut(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let low_power_machines: Vec<MachineDefinition> = builtin_machine_definitions()
        .into_iter()
        .filter(|m| m.spindle.power_watts.is_some_and(|w| w <= 350.0))
        .collect();
    let machine = world
        .rng
        .pick("s11_low_power_machine", &low_power_machines)
        .cloned()
        .ok_or_else(|| {
            StepError::Execution("no built-in low-power machine profile found".to_string())
        })?;

    let material_id = world
        .rng
        .pick(
            "s11_workpiece_material",
            &[ALUMINUM_6061_T6_ID, MILD_STEEL_1018_ID],
        )
        .copied()
        .unwrap_or(ALUMINUM_6061_T6_ID);

    let tool_d = world.rng.f64_step("s11_tool_d_mm", 5.0, 6.0, 1.0);
    let aggressive_stepdown = world.rng.f64_step("s11_stepdown_mm", 3.0, 4.5, 0.5);
    let aggressive_feed = world.rng.f64_step("s11_feed_mm_min", 900.0, 1200.0, 100.0);
    let rpm =
        (machine.spindle.max_rpm * 0.7).clamp(machine.spindle.min_rpm, machine.spindle.max_rpm);
    world.rng.record_param("s11_rpm", format!("{rpm:.1}"));

    let mut project = ProjectDocument::new("Machinability Advisor Hazard Project");
    project.machine_id = Some(machine.id.clone());
    project.workpiece_material = Some(ProjectMaterialSelection::builtin(material_id));

    let tool = flat_endmill("bdd_s11_flat", 1, tool_d)
        .flute_length(16.0)
        .build();
    project.ensure_tool_embedded(&tool);

    let mut setup = Setup::new("setup_1", "Setup 1 — Machinability", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(80.0),
        depth_y: ParamLength::from_mm(80.0),
        height_z: ParamLength::from_mm(20.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::CenterZ,
    };

    let mut op = Operation::new(
        "op_s11_heavy",
        "Aggressive Heavy Slot",
        OperationKind::Contour2D,
    );
    op.tool_id = Some(tool.id.clone());
    op.feed_overrides.spindle_rpm = Some(rpm);
    op.feed_overrides.cutting_feed_mm_min = Some(aggressive_feed);
    op.feed_overrides.plunge_feed_mm_min = Some(300.0);
    op.passes.multiple_depths = true;
    op.passes.max_stepdown = ParamLength::from_mm(aggressive_stepdown);
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -10.0);

    setup.operations = vec![op];
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(CadDocument::empty());
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.cam_3d.advisor = Some(MachinabilityAdvisorState {
        machine,
        initial_report: None,
        applied_fix_kind: None,
        applied_fix: None,
        after_fix_report: None,
    });
    Ok(())
}

fn when_run_advisor_on_setup(world: &mut BddWorld) -> Result<(), StepError> {
    if let Some(res) = crate::steps::keepout_reach::try_run_advisor(world) {
        return res;
    }
    if let Some(res) = crate::steps::cam_rotary::try_run_rotary_advisor(world) {
        return res;
    }
    let has_initial = world
        .cam_3d
        .advisor
        .as_ref()
        .is_some_and(|st| st.initial_report.is_some());
    if has_initial {
        return when_rerun_advisor_on_setup(world);
    }

    let machine = world
        .cam_3d
        .advisor
        .as_ref()
        .ok_or_else(|| StepError::MissingState("advisor".to_string()))?
        .machine
        .clone();
    let report = {
        let project = world
            .project
            .as_ref()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        world
            .driver
            .check_machinability_advisor(project, &machine)?
    };
    world.mark_driver_exercised();

    let initial = report
        .setups
        .get(world.active_setup_idx)
        .and_then(|s| s.operations.first())
        .cloned()
        .ok_or_else(|| {
            StepError::Execution("initial machinability report missing op 0".to_string())
        })?;
    let primary_fix = initial
        .findings
        .iter()
        .find(|f| f.severity == MachinabilitySeverity::Critical && f.suggested_fix.is_some());
    let applied_kind = primary_fix.map(|f| f.kind);
    let applied_fix = primary_fix.and_then(|f| f.suggested_fix.clone());

    let st = world
        .cam_3d
        .advisor
        .as_mut()
        .ok_or_else(|| StepError::MissingState("advisor".to_string()))?;
    st.initial_report = Some(initial);
    st.applied_fix_kind = applied_kind;
    st.applied_fix = applied_fix;
    Ok(())
}

fn when_apply_recommended_advisor_fix(world: &mut BddWorld) -> Result<(), StepError> {
    if let Some(res) = crate::steps::keepout_reach::try_apply_advisor_fixes(world) {
        return res;
    }
    if let Some(res) = crate::steps::cam_rotary::try_apply_rotary_advisor_fixes(world) {
        return res;
    }

    let machine = world
        .cam_3d
        .advisor
        .as_ref()
        .ok_or_else(|| StepError::MissingState("advisor".to_string()))?
        .machine
        .clone();
    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let cad_doc = world.cad_doc.as_ref();
        let model_ref = world
            .primary_model_bytes
            .as_ref()
            .map(|(n, b)| (n.as_str(), b.as_slice()));
        let _outcome = world
            .driver
            .apply_machinability_fixes(project, &machine, cad_doc, model_ref, false)?;
    }
    world.mark_driver_exercised();
    Ok(())
}

fn when_rerun_advisor_on_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let machine = world
        .cam_3d
        .advisor
        .as_ref()
        .ok_or_else(|| StepError::MissingState("advisor".to_string()))?
        .machine
        .clone();
    let report = {
        let project = world
            .project
            .as_ref()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        world
            .driver
            .check_machinability_advisor(project, &machine)?
    };
    world.mark_driver_exercised();

    let after = report
        .setups
        .get(world.active_setup_idx)
        .and_then(|s| s.operations.first())
        .cloned()
        .ok_or_else(|| {
            StepError::Execution("after-fix machinability report missing op 0".to_string())
        })?;
    let st = world
        .cam_3d
        .advisor
        .as_mut()
        .ok_or_else(|| StepError::MissingState("advisor".to_string()))?;
    st.after_fix_report = Some(after);
    Ok(())
}

/// Verifies `initial_report` flags at least one `Critical` cutting hazard carrying a recommended fix.
/// Exposed publicly for negative unit testing.
pub fn verify_initial_advisor_critical_hazard(
    initial_report: &OperationMachinabilityReport,
) -> Result<MachinabilityCheckKind, StepError> {
    if initial_report.severity != MachinabilitySeverity::Critical {
        return Err(StepError::Assertion(format!(
            "expected Critical machinability severity for aggressive cut, got {:?} (findings: {:?})",
            initial_report.severity, initial_report.findings
        )));
    }
    let crit = initial_report
        .findings
        .iter()
        .find(|f| f.severity == MachinabilitySeverity::Critical && f.suggested_fix.is_some())
        .ok_or_else(|| {
            StepError::Assertion(format!(
                "critical machinability report lacked a recommended fix: {:?}",
                initial_report.findings
            ))
        })?;
    Ok(crit.kind)
}

/// Verifies re-running the Machinability Advisor after applying the fix resolved `target_kind`
/// from `Critical` severity. Exposed publicly for negative unit testing.
pub fn verify_advisor_fix_resolved_critical_hazard(
    after_report: &OperationMachinabilityReport,
    target_kind: MachinabilityCheckKind,
) -> Result<(), StepError> {
    let still_critical = after_report
        .findings
        .iter()
        .any(|f| f.kind == target_kind && f.severity == MachinabilitySeverity::Critical);
    if still_critical {
        return Err(StepError::Assertion(format!(
            "critical hazard {target_kind:?} remained Critical even after applying its recommended fix: {:?}",
            after_report.findings
        )));
    }
    Ok(())
}

fn then_initial_advisor_flags_critical_hazard_with_fix(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    if let Some(res) = crate::steps::keepout_reach::try_verify_advisor_flags_critical(world) {
        return res;
    }
    let st = world
        .cam_3d
        .advisor
        .as_ref()
        .ok_or_else(|| StepError::MissingState("advisor".to_string()))?;
    let initial = st
        .initial_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("initial_report".to_string()))?;
    let _ = verify_initial_advisor_critical_hazard(initial)?;
    Ok(())
}

fn then_advisor_after_fix_resolves_critical_hazard(world: &mut BddWorld) -> Result<(), StepError> {
    if let Some(res) = crate::steps::keepout_reach::try_verify_advisor_zero_critical(world) {
        return res;
    }
    if let Some(res) = crate::steps::cam_rotary::try_verify_rotary_advisor_zero_critical(world) {
        return res;
    }
    let st = world
        .cam_3d
        .advisor
        .as_ref()
        .ok_or_else(|| StepError::MissingState("advisor".to_string()))?;
    let target_kind = st
        .applied_fix_kind
        .ok_or_else(|| StepError::MissingState("applied_fix_kind".to_string()))?;
    let after = st
        .after_fix_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("after_fix_report".to_string()))?;
    verify_advisor_fix_resolved_critical_hazard(after, target_kind)
}
