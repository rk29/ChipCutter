//! D2 Operation Configuration, Tool Assignment, Selections, Holding Tabs, Derived Presets, and
//! Machinability Advisor Fix command parity BDD steps
//! (`behavior/cam/operation_config_and_advisor_command_parity.feature`).

use chip_cam::{
    GeometrySelectionItem, HeightReference, HeightSpec, OperationKind, RestMachiningMode,
    StrategyParams, TabPlacementMode,
};
use chip_machines::{build_global_tool_catalog, builtin_machine_definitions};
use chip_math::ParamLength;
use chip_project::{ProjectCommand, ProjectDocument, SelectionEditMode, SelectionTarget};
use chip_tools::{
    AUTO_MATERIAL_PRESET_ID, CutterGeometry, ToolId, is_auto_material_preset_id,
    match_best_preset_for_material,
};

use crate::{
    builders::{
        geometry::make_rect_sketch,
        world_context::{ContextCutterClass, append_contextual_operation},
    },
    driver::cam_config_commands_types::{
        CamConfigCommandOutcome, CamConfigCommandRequest, OperationConfigSnapshot, P55OpFaultObs,
    },
    registry::{StepError, StepRegistry},
    steps::params::OpConfigFault,
    template::StepArgs,
    world::BddWorld,
};

const TOL: f64 = 1e-4;

/// Registers all D2 Operation Configuration & Advisor Fix parity steps.
pub fn register(reg: &mut StepRegistry) {
    // Given
    reg.given(
        "the facing operation stepover has been modified without regenerating toolpaths",
        given_facing_stepover_modified_dirty,
    );
    reg.given(
        "an active 2d-pocket operation with an aggressive cut triggering a machinability advisor warning",
        given_active_aggressive_pocket,
    );
    reg.given(
        "a suppressed 2d-contour operation with an aggressive cut triggering a machinability advisor warning",
        given_suppressed_aggressive_contour,
    );
    reg.given(
        "a 2d-pocket operation assigned a cutter using an auto-derived material preset with feed overrides",
        given_pocket_with_auto_preset_and_overrides,
    );
    reg.given_template(
        "a 2d-pocket operation with a flat-endmill cutter having {stepdown:VarNum} mm maximum stepdown",
        given_pocket_with_initial_stepdown,
    );
    reg.given_template(
        "the operation maximum stepdown has been updated to {stepdown:VarNum} mm",
        given_op_stepdown_updated,
    );

    // When
    reg.when_template(
        "I update the roughing pocket maximum stepdown to {stepdown:VarNum} mm",
        when_update_roughing_pocket_stepdown,
    );
    reg.when(
        "I assign a compatible alternate flat-endmill cutter from the global library to the roughing pocket operation",
        when_assign_compatible_alternate_cutter,
    );
    reg.when(
        "I replace the roughing pocket machining selection with an alternate pocket boundary",
        when_replace_roughing_pocket_selection,
    );
    reg.when_template(
        "I place a manual holding tab along the outer contour at normalized position {pos:VarNum}",
        when_place_manual_holding_tab,
    );
    reg.when(
        "I apply safe machinability advisor fixes to the project",
        when_apply_safe_advisor_fixes,
    );
    reg.when(
        "I save the auto-derived material preset onto the operation cutter",
        when_save_auto_derived_preset,
    );
    reg.when_param(
        "I submit an invalid {fault:OpConfigFault} operation configuration request",
        when_submit_invalid_op_config_fault,
    );

    // Then
    reg.then_template(
        "the roughing pocket maximum stepdown equals {stepdown:VarNum} mm",
        then_roughing_pocket_stepdown_equals,
    );
    reg.then(
        "the roughing pocket operation is flagged out of date",
        then_roughing_pocket_out_of_date,
    );
    reg.then(
        "the unrelated facing operation remains out of date",
        then_unrelated_facing_remains_out_of_date,
    );
    reg.then(
        "the roughing pocket operation uses the assigned cutter embedded in the project",
        then_roughing_uses_assigned_embedded_cutter,
    );
    reg.then(
        "the roughing pocket operation cutting preset matches the project workpiece material",
        then_roughing_preset_matches_material,
    );
    reg.then(
        "the roughing pocket operation holds the updated machining selection",
        then_roughing_holds_updated_selection,
    );
    reg.then_template(
        "the contour operation contains {count:usize} manual holding tab(s) at normalized position {pos:VarNum}",
        then_contour_has_manual_tab_at,
    );
    reg.then(
        "the contour operation is flagged out of date",
        then_contour_op_out_of_date,
    );
    reg.then(
        "the active roughing operation receives the safe machinability fix",
        then_active_roughing_received_fix,
    );
    reg.then(
        "the active roughing operation is flagged out of date",
        then_active_roughing_out_of_date,
    );
    reg.then(
        "the suppressed contour operation cutting parameters remain unchanged",
        then_suppressed_contour_unchanged,
    );
    reg.then(
        "the operation embedded cutter stores a concrete preset for the project workpiece material",
        then_cutter_stores_concrete_preset,
    );
    reg.then(
        "the operation selects the saved concrete material preset",
        then_op_selects_saved_concrete_preset,
    );
    reg.then(
        "the operation feed overrides are cleared",
        then_op_feed_overrides_cleared,
    );
    reg.then(
        "the operation is flagged out of date",
        then_active_op_out_of_date,
    );
    reg.then_param(
        "the operation configuration request is rejected with a {fault:OpConfigFault} error",
        then_op_config_rejected_with_fault,
    );
    reg.then(
        "the active operation configuration remains unchanged",
        then_active_op_config_unchanged,
    );
    reg.then_template(
        "the operation maximum stepdown equals {stepdown:VarNum} mm",
        then_op_stepdown_equals,
    );
}

// ── Helpers ──────────────────────────────────────────────────────────────────────────────────────

fn locate_rough_and_rest(world: &mut BddWorld) -> Result<(usize, usize), StepError> {
    let setup_idx = world.active_setup_idx;
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let setup = proj
        .setups
        .get(setup_idx)
        .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx}")))?;
    let rough_idx = world
        .cam_config_commands
        .rough_op_idx
        .or_else(|| {
            setup.operations.iter().position(|o| {
                o.kind == OperationKind::Pocket2D
                    && !matches!(
                        o.passes.rest_machining.mode,
                        RestMachiningMode::FromPrecedingOperations { .. }
                    )
            })
        })
        .ok_or_else(|| StepError::MissingState("roughing 2d-pocket operation".to_string()))?;
    if let Some(rest_op) = setup.operations.iter().find(|o| {
        matches!(
            o.passes.rest_machining.mode,
            RestMachiningMode::FromPrecedingOperations { .. }
        )
    }) {
        world.lifecycle_commands.rest_op_id = Some(rest_op.id.clone());
    }
    world.cam_config_commands.rough_op_idx = Some(rough_idx);
    Ok((setup_idx, rough_idx))
}

fn configure_aggressive_cut_on_op(
    world: &mut BddWorld,
    setup_idx: usize,
    op_idx: usize,
) -> Result<(), StepError> {
    let mut draft = world
        .project_doc()
        .and_then(|p| p.setups.get(setup_idx))
        .and_then(|s| s.operations.get(op_idx))
        .cloned()
        .ok_or_else(|| StepError::MissingState(format!("op ({setup_idx},{op_idx})")))?;
    // Aggressive depth of cut + excessive RPM triggers a deterministic Critical/Warning finding
    // with a safe suggested_fix under Generic & all built-in machines.
    draft.passes.multiple_depths = true;
    draft.passes.max_stepdown = ParamLength::from_mm(25.0);
    draft.feed_overrides.spindle_rpm = Some(45_000.0);
    draft.feed_overrides.cutting_feed_mm_min = Some(8_000.0);
    let _ = world.execute_project_command(ProjectCommand::UpdateOperationConfig {
        setup_idx,
        op_idx,
        operation: Box::new(draft),
        undo_label: None,
        embed_tools: Vec::new(),
    })?;
    Ok(())
}

// ── Given ────────────────────────────────────────────────────────────────────────────────────────

fn given_facing_stepover_modified_dirty(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let facing_idx = world
        .project_doc()
        .and_then(|p| p.setups.get(setup_idx))
        .and_then(|s| {
            s.operations
                .iter()
                .position(|o| o.kind == OperationKind::Facing)
        })
        .ok_or_else(|| StepError::MissingState("facing operation".to_string()))?;
    world.cam_config_commands.facing_op_idx = Some(facing_idx);
    let _ = world.dispatch_cam_config_command(CamConfigCommandRequest::UpdateOpStepover {
        setup_idx,
        op_idx: facing_idx,
        stepover_mm: 2.25,
    })?;
    Ok(())
}

fn attach_default_pocket_sketch(
    world: &mut BddWorld,
    setup_idx: usize,
    op_idx: usize,
    sketch_id: &str,
) -> Result<(), StepError> {
    {
        let mut proj = world.edit_project_doc()?;
        if proj.sketch(sketch_id).is_none() {
            let setup_id = proj.setups[setup_idx].id.clone();
            let layer = make_rect_sketch(
                sketch_id,
                "Pocket Boundary",
                &setup_id,
                -15.0,
                -12.0,
                30.0,
                24.0,
            );
            proj.sketches.push(layer);
        }
    }
    let _ = world.execute_project_command(ProjectCommand::SetOperationSelections {
        setup_idx,
        op_idx,
        target: SelectionTarget::Machining,
        mode: SelectionEditMode::Replace,
        items: vec![GeometrySelectionItem::SketchLayerAll {
            sketch_id: sketch_id.to_string(),
            sub_layer: None,
            reverse: false,
            side_flip: false,
        }],
    })?;
    let mut draft = world
        .project_doc()
        .map(|p| p.setups[setup_idx].operations[op_idx].clone())
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    draft.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    draft.heights.bottom = HeightSpec::new(HeightReference::StockTop, -4.0);
    let _ = world.execute_project_command(ProjectCommand::UpdateOperationConfig {
        setup_idx,
        op_idx,
        operation: Box::new(draft),
        undo_label: None,
        embed_tools: Vec::new(),
    })?;
    Ok(())
}

fn given_active_aggressive_pocket(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = append_contextual_operation(
        world,
        OperationKind::Pocket2D,
        "Aggressive Roughing Pocket",
        Some(ContextCutterClass::LargerFlatEndmill),
        None,
    )?;
    attach_default_pocket_sketch(world, setup_idx, op_idx, "sk_advisor_pocket")?;
    configure_aggressive_cut_on_op(world, setup_idx, op_idx)?;
    world.cam_config_commands.rough_op_idx = Some(op_idx);
    Ok(())
}

fn given_suppressed_aggressive_contour(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = append_contextual_operation(
        world,
        OperationKind::Contour2D,
        "Suppressed Aggressive Contour",
        Some(ContextCutterClass::FlatEndmill),
        None,
    )?;
    let _ = world.execute_project_command(ProjectCommand::SetOperationSelections {
        setup_idx,
        op_idx,
        target: SelectionTarget::Machining,
        mode: SelectionEditMode::Replace,
        items: vec![GeometrySelectionItem::PartOuterSilhouettes {
            part_keys: Vec::new(),
        }],
    })?;
    configure_aggressive_cut_on_op(world, setup_idx, op_idx)?;
    let _ = world.execute_project_command(ProjectCommand::SetOperationSuppressed {
        setup_idx,
        op_idx,
        suppressed: true,
    })?;
    world.cam_config_commands.contour_op_idx = Some(op_idx);
    Ok(())
}

fn given_pocket_with_auto_preset_and_overrides(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = append_contextual_operation(
        world,
        OperationKind::Pocket2D,
        "Auto Preset Pocket",
        Some(ContextCutterClass::FlatEndmill),
        None,
    )?;
    attach_default_pocket_sketch(world, setup_idx, op_idx, "sk_auto_preset_pocket")?;
    // Clear existing presets on the assigned cutter so materialization creates a fresh concrete
    // preset for the project workpiece material, then assign AUTO_MATERIAL_PRESET_ID + overrides.
    world.with_project_setup(|proj| {
        if let Some(tid) = proj.setups[setup_idx].operations[op_idx].tool_id.clone()
            && let Some(tool) = proj.tools.iter_mut().find(|t| t.id == tid)
        {
            tool.presets.clear();
        }
    });
    let mut draft = world
        .project_doc()
        .map(|p| p.setups[setup_idx].operations[op_idx].clone())
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    draft.preset_id = Some(AUTO_MATERIAL_PRESET_ID.to_string());
    draft.feed_overrides.spindle_rpm = Some(14_000.0);
    draft.feed_overrides.cutting_feed_mm_min = Some(900.0);
    draft.feed_overrides.plunge_feed_mm_min = Some(250.0);
    let _ = world.execute_project_command(ProjectCommand::UpdateOperationConfig {
        setup_idx,
        op_idx,
        operation: Box::new(draft),
        undo_label: None,
        embed_tools: Vec::new(),
    })?;
    world.cam_config_commands.rough_op_idx = Some(op_idx);
    Ok(())
}

fn given_pocket_with_initial_stepdown(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let stepdown = args.var_num("stepdown")?;
    let (setup_idx, op_idx) = append_contextual_operation(
        world,
        OperationKind::Pocket2D,
        "Stepdown Undo Pocket",
        Some(ContextCutterClass::FlatEndmill),
        None,
    )?;
    let mut draft = world
        .project_doc()
        .map(|p| p.setups[setup_idx].operations[op_idx].clone())
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    draft.passes.multiple_depths = true;
    draft.passes.max_stepdown = ParamLength::from_mm(stepdown);
    let _ = world.execute_project_command(ProjectCommand::UpdateOperationConfig {
        setup_idx,
        op_idx,
        operation: Box::new(draft),
        undo_label: None,
        embed_tools: Vec::new(),
    })?;
    world.cam_config_commands.rough_op_idx = Some(op_idx);
    world.record_observation("initial_stepdown_mm", format!("{stepdown:.3}"));
    Ok(())
}

fn given_op_stepdown_updated(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    world.prefix_cache_eligible = false;
    let stepdown = args.var_num("stepdown")?;
    let setup_idx = world.active_setup_idx;
    let op_idx = world.cam_config_commands.rough_op_idx.unwrap_or(0);
    let _ = world.dispatch_cam_config_command(CamConfigCommandRequest::UpdateOpMaxStepdown {
        setup_idx,
        op_idx,
        stepdown_mm: stepdown,
    })?;
    world.cam_config_commands.has_pending_undo = true;
    world.record_observation("updated_stepdown_mm", format!("{stepdown:.3}"));
    Ok(())
}

// ── When ─────────────────────────────────────────────────────────────────────────────────────────

fn when_update_roughing_pocket_stepdown(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let stepdown = args.var_num("stepdown")?;
    let (setup_idx, rough_idx) = locate_rough_and_rest(world)?;
    let _ = world.dispatch_cam_config_command(CamConfigCommandRequest::UpdateOpMaxStepdown {
        setup_idx,
        op_idx: rough_idx,
        stepdown_mm: stepdown,
    })?;
    world.record_observation("rough_stepdown_mm", format!("{stepdown:.3}"));
    Ok(())
}

fn when_assign_compatible_alternate_cutter(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, rough_idx) = locate_rough_and_rest(world)?;
    let (existing_tool_ids, machine_id) = {
        let proj = world
            .project_doc()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let ids: Vec<ToolId> = proj.tools.iter().map(|t| t.id.clone()).collect();
        (ids, proj.machine_id.clone())
    };
    let machines = builtin_machine_definitions();
    let catalog = build_global_tool_catalog(None, &machines, machine_id.as_deref());
    let alt_tool = catalog
        .library
        .tools
        .into_iter()
        .find(|t| {
            matches!(t.geometry, CutterGeometry::FlatEndmill { .. })
                && OperationKind::Pocket2D.is_compatible_with_tool(t)
                && !existing_tool_ids.contains(&t.id)
        })
        .ok_or_else(|| {
            StepError::Execution("no unembedded compatible flat-endmill in global library".into())
        })?;
    match world.dispatch_cam_config_command(
        CamConfigCommandRequest::AssignCompatibleToolFromGlobalLibrary {
            setup_idx,
            op_idx: rough_idx,
            tool: alt_tool,
        },
    )? {
        CamConfigCommandOutcome::ToolAssigned { tool_id, preset_id } => {
            world.cam_config_commands.assigned_tool_id = Some(tool_id.clone());
            world.record_observation(
                "assigned_tool",
                format!("{} (preset={preset_id:?})", tool_id.0),
            );
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected AssignOperationTool outcome: {other:?}"
        ))),
    }
}

fn when_replace_roughing_pocket_selection(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, rough_idx) = locate_rough_and_rest(world)?;
    let alt_sketch_id = "sk_alt_pocket_boundary".to_string();
    {
        let mut proj = world.edit_project_doc()?;
        if proj.sketch(&alt_sketch_id).is_none() {
            let setup_id = proj.setups[setup_idx].id.clone();
            let layer = make_rect_sketch(
                &alt_sketch_id,
                "Alternate Pocket Boundary",
                &setup_id,
                -12.0,
                -9.0,
                24.0,
                18.0,
            );
            proj.sketches.push(layer);
        }
    }
    let _ = world.dispatch_cam_config_command(
        CamConfigCommandRequest::ReplaceOpMachiningSelection {
            setup_idx,
            op_idx: rough_idx,
            sketch_id: alt_sketch_id.clone(),
        },
    )?;
    world.cam_config_commands.alternate_pocket_sketch_id = Some(alt_sketch_id.clone());
    world.record_observation("alternate_pocket_sketch_id", alt_sketch_id);
    Ok(())
}

fn when_place_manual_holding_tab(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let pos = args.var_num("pos")?;
    let setup_idx = world.active_setup_idx;
    let contour_idx = world
        .project_doc()
        .and_then(|p| p.setups.get(setup_idx))
        .and_then(|s| {
            s.operations
                .iter()
                .position(|o| o.kind == OperationKind::Contour2D)
        })
        .ok_or_else(|| StepError::MissingState("2d-contour operation".to_string()))?;
    world.cam_config_commands.contour_op_idx = Some(contour_idx);
    let _ = world.dispatch_cam_config_command(CamConfigCommandRequest::PlaceManualHoldingTab {
        setup_idx,
        op_idx: contour_idx,
        s_norm: pos,
        world_point_mm: [10.0, 0.0, -2.0],
    })?;
    world.record_observation("manual_tab_s_norm", format!("{pos:.4}"));
    Ok(())
}

fn when_apply_safe_advisor_fixes(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, rough_idx) = locate_rough_and_rest(world)?;
    let contour_idx = world.cam_config_commands.contour_op_idx.unwrap_or(2);
    if let Some((rough_snap, contour_snap)) = world.project_doc().map(|proj| {
        (
            OperationConfigSnapshot::from_operation(&proj.setups[setup_idx].operations[rough_idx]),
            OperationConfigSnapshot::from_operation(
                &proj.setups[setup_idx].operations[contour_idx],
            ),
        )
    }) {
        world.cam_config_commands.active_rough_before_fix = Some(rough_snap);
        world.cam_config_commands.suppressed_contour_before_fix = Some(contour_snap);
    }
    match world.dispatch_cam_config_command(CamConfigCommandRequest::ApplySafeMachinabilityFixes)? {
        CamConfigCommandOutcome::AdvisorFixesApplied { applied_count } => {
            world.cam_config_commands.advisor_applied_count = Some(applied_count);
            world.record_observation("advisor_fixes_applied", applied_count.to_string());
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected ApplySafeMachinabilityFixes outcome: {other:?}"
        ))),
    }
}

fn when_save_auto_derived_preset(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let op_idx = world.cam_config_commands.rough_op_idx.unwrap_or(0);
    match world.dispatch_cam_config_command(CamConfigCommandRequest::SaveDerivedPresetForOp {
        setup_idx,
        op_idx,
        max_spindle_rpm: Some(24_000.0),
    })? {
        CamConfigCommandOutcome::DerivedPresetSaved { preset_id } => {
            world.cam_config_commands.derived_preset_id = Some(preset_id.clone());
            world.record_observation("saved_derived_preset_id", preset_id);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected SaveDerivedPresetForOp outcome: {other:?}"
        ))),
    }
}

fn when_submit_invalid_op_config_fault(
    world: &mut BddWorld,
    fault: OpConfigFault,
) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let op_idx = world.cam_config_commands.rough_op_idx.unwrap_or(0);
    match world.dispatch_cam_config_command(
        CamConfigCommandRequest::SubmitInvalidOpConfigFault {
            setup_idx,
            op_idx,
            fault,
        },
    )? {
        CamConfigCommandOutcome::OpFaultRejected(obs) => {
            world.record_observation("op_fault_error", obs.error_message.clone());
            world.cam_config_commands.op_fault = Some(*obs);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected op config fault outcome: {other:?}"
        ))),
    }
}

// ── Verifiers (public for deterministic negative unit tests) ─────────────────────────────────────

/// Verifies `op.passes.max_stepdown` equals `expected_mm`.
pub fn verify_op_stepdown(
    project: &ProjectDocument,
    setup_idx: usize,
    op_idx: usize,
    expected_mm: f64,
) -> Result<(), StepError> {
    let op = project
        .setups
        .get(setup_idx)
        .and_then(|s| s.operations.get(op_idx))
        .ok_or_else(|| StepError::Assertion(format!("missing op ({setup_idx},{op_idx})")))?;
    let actual = op.passes.max_stepdown.value_mm;
    if (actual - expected_mm).abs() > TOL {
        return Err(StepError::Assertion(format!(
            "op '{}' max_stepdown={actual:.4} mm != expected {expected_mm:.4} mm",
            op.id
        )));
    }
    Ok(())
}

/// Verifies the operation uses `expected_tool_id` and that cutter is embedded in `project.tools`.
pub fn verify_op_uses_embedded_tool(
    project: &ProjectDocument,
    setup_idx: usize,
    op_idx: usize,
    expected_tool_id: &ToolId,
) -> Result<(), StepError> {
    let op = project
        .setups
        .get(setup_idx)
        .and_then(|s| s.operations.get(op_idx))
        .ok_or_else(|| StepError::Assertion(format!("missing op ({setup_idx},{op_idx})")))?;
    if op.tool_id.as_ref() != Some(expected_tool_id) {
        return Err(StepError::Assertion(format!(
            "op '{}' tool_id={:?} != expected {}",
            op.id, op.tool_id, expected_tool_id.0
        )));
    }
    if project.tool(expected_tool_id).is_none() {
        return Err(StepError::Assertion(format!(
            "assigned cutter '{}' is not embedded in project.tools",
            expected_tool_id.0
        )));
    }
    Ok(())
}

/// Verifies the operation's `preset_id` matches the project workpiece material (exact/family match
/// or `AUTO_MATERIAL_PRESET_ID` when the tool has no preset for the workpiece material).
pub fn verify_op_preset_matches_material(
    project: &ProjectDocument,
    setup_idx: usize,
    op_idx: usize,
) -> Result<(), StepError> {
    let op = project
        .setups
        .get(setup_idx)
        .and_then(|s| s.operations.get(op_idx))
        .ok_or_else(|| StepError::Assertion(format!("missing op ({setup_idx},{op_idx})")))?;
    let tid = op
        .tool_id
        .as_ref()
        .ok_or_else(|| StepError::Assertion(format!("op '{}' has no tool_id", op.id)))?;
    let tool = project
        .tool(tid)
        .ok_or_else(|| StepError::Assertion(format!("tool '{}' missing from project", tid.0)))?;
    let material = project.effective_workpiece_material();
    let expected = match_best_preset_for_material(tool, &material)
        .map(|p| p.id.clone())
        .unwrap_or_else(|| AUTO_MATERIAL_PRESET_ID.to_string());
    if op.preset_id.as_deref() != Some(expected.as_str()) {
        return Err(StepError::Assertion(format!(
            "op '{}' preset_id={:?} != expected material preset '{expected}'",
            op.id, op.preset_id
        )));
    }
    Ok(())
}

/// Verifies `op.selections` holds the updated machining selection referencing `expected_sketch_id`.
pub fn verify_op_holds_sketch_selection(
    project: &ProjectDocument,
    setup_idx: usize,
    op_idx: usize,
    expected_sketch_id: &str,
) -> Result<(), StepError> {
    let op = project
        .setups
        .get(setup_idx)
        .and_then(|s| s.operations.get(op_idx))
        .ok_or_else(|| StepError::Assertion(format!("missing op ({setup_idx},{op_idx})")))?;
    let has_expected = op.selections.iter().any(|item| match item {
        GeometrySelectionItem::SketchLayerAll { sketch_id, .. }
        | GeometrySelectionItem::SketchRegion { sketch_id, .. }
        | GeometrySelectionItem::SketchEntity { sketch_id, .. } => sketch_id == expected_sketch_id,
        _ => false,
    });
    if !has_expected || op.selections.len() != 1 {
        return Err(StepError::Assertion(format!(
            "op '{}' selections={:?} did not replace with sketch '{expected_sketch_id}'",
            op.id, op.selections
        )));
    }
    Ok(())
}

/// Verifies a `Contour2D` operation has `expected_count` manual holding tabs with a tab at
/// normalized position `expected_pos`.
pub fn verify_manual_holding_tab(
    project: &ProjectDocument,
    setup_idx: usize,
    op_idx: usize,
    expected_count: usize,
    expected_pos: f64,
) -> Result<(), StepError> {
    let op = project
        .setups
        .get(setup_idx)
        .and_then(|s| s.operations.get(op_idx))
        .ok_or_else(|| StepError::Assertion(format!("missing op ({setup_idx},{op_idx})")))?;
    let Some(StrategyParams::Contour2D(c)) = &op.strategy else {
        return Err(StepError::Assertion(format!(
            "op '{}' is not Contour2D",
            op.id
        )));
    };
    if !c.tabs.enabled || !matches!(c.tabs.placement, TabPlacementMode::Manual) {
        return Err(StepError::Assertion(format!(
            "op '{}' tabs not enabled in Manual mode (enabled={}, placement={:?})",
            op.id, c.tabs.enabled, c.tabs.placement
        )));
    }
    if c.tabs.manual_anchors.len() != expected_count {
        return Err(StepError::Assertion(format!(
            "op '{}' has {} manual tab(s), expected {expected_count}",
            op.id,
            c.tabs.manual_anchors.len()
        )));
    }
    let matches_pos = c
        .tabs
        .manual_anchors
        .iter()
        .any(|a| (a.s_norm - expected_pos).abs() <= TOL);
    if !matches_pos {
        return Err(StepError::Assertion(format!(
            "op '{}' manual tabs {:?} missing expected s_norm={expected_pos:.4}",
            op.id, c.tabs.manual_anchors
        )));
    }
    Ok(())
}

/// Verifies the active roughing operation received a machinability fix (`applied_count > 0` and
/// cutting parameters changed relative to `before`).
pub fn verify_active_op_received_advisor_fix(
    project: &ProjectDocument,
    setup_idx: usize,
    op_idx: usize,
    before: &OperationConfigSnapshot,
    applied_count: usize,
) -> Result<(), StepError> {
    if applied_count == 0 {
        return Err(StepError::Assertion(
            "expected >= 1 safe machinability advisor fix applied, got 0".to_string(),
        ));
    }
    let after =
        OperationConfigSnapshot::from_operation(&project.setups[setup_idx].operations[op_idx]);
    if after == *before {
        return Err(StepError::Assertion(format!(
            "active operation '{}' parameters did not change after advisor fix",
            after.id
        )));
    }
    Ok(())
}

/// Verifies the suppressed contour operation's cutting parameters remained completely unchanged.
pub fn verify_suppressed_op_unchanged(
    project: &ProjectDocument,
    setup_idx: usize,
    op_idx: usize,
    before: &OperationConfigSnapshot,
) -> Result<(), StepError> {
    let op = project
        .setups
        .get(setup_idx)
        .and_then(|s| s.operations.get(op_idx))
        .ok_or_else(|| StepError::Assertion(format!("missing op ({setup_idx},{op_idx})")))?;
    if !op.suppressed {
        return Err(StepError::Assertion(format!(
            "expected op '{}' to remain suppressed",
            op.id
        )));
    }
    let after = OperationConfigSnapshot::from_operation(op);
    if after != *before {
        return Err(StepError::Assertion(format!(
            "suppressed op '{}' cutting parameters were mutated by advisor fix",
            op.id
        )));
    }
    Ok(())
}

/// Verifies the embedded cutter for `(setup_idx, op_idx)` stores a concrete preset matching
/// `saved_preset_id` and the project's workpiece material.
pub fn verify_embedded_cutter_stores_concrete_preset(
    project: &ProjectDocument,
    setup_idx: usize,
    op_idx: usize,
    saved_preset_id: &str,
) -> Result<(), StepError> {
    if saved_preset_id.trim().is_empty() || is_auto_material_preset_id(Some(saved_preset_id)) {
        return Err(StepError::Assertion(format!(
            "saved preset ID '{saved_preset_id}' is not a concrete preset"
        )));
    }
    let op = &project.setups[setup_idx].operations[op_idx];
    let tid = op
        .tool_id
        .as_ref()
        .ok_or_else(|| StepError::Assertion("op missing tool_id".to_string()))?;
    let tool = project
        .tool(tid)
        .ok_or_else(|| StepError::Assertion(format!("embedded tool '{}' missing", tid.0)))?;
    let preset = tool
        .presets
        .iter()
        .find(|p| p.id == saved_preset_id)
        .ok_or_else(|| {
            StepError::Assertion(format!(
                "embedded tool '{}' does not contain preset '{saved_preset_id}'",
                tid.0
            ))
        })?;
    let material = project.effective_workpiece_material();
    let mat_match = preset.material_id.as_deref() == Some(material.id.as_str())
        || preset
            .material
            .to_ascii_lowercase()
            .contains(&material.name.to_ascii_lowercase())
        || material
            .name
            .to_ascii_lowercase()
            .contains(&preset.material.to_ascii_lowercase());
    if !mat_match {
        return Err(StepError::Assertion(format!(
            "saved preset '{}' (material='{}', material_id={:?}) does not match workpiece material '{}'",
            preset.id, preset.material, preset.material_id, material.name
        )));
    }
    Ok(())
}

/// Verifies `op.preset_id == Some(saved_preset_id)` (concrete, non-auto).
pub fn verify_op_selects_saved_preset(
    project: &ProjectDocument,
    setup_idx: usize,
    op_idx: usize,
    saved_preset_id: &str,
) -> Result<(), StepError> {
    let op = &project.setups[setup_idx].operations[op_idx];
    if op.preset_id.as_deref() != Some(saved_preset_id)
        || is_auto_material_preset_id(Some(saved_preset_id))
    {
        return Err(StepError::Assertion(format!(
            "op '{}' preset_id={:?} != expected concrete '{saved_preset_id}'",
            op.id, op.preset_id
        )));
    }
    Ok(())
}

/// Verifies `op.feed_overrides` are completely cleared.
pub fn verify_op_feed_overrides_cleared(
    project: &ProjectDocument,
    setup_idx: usize,
    op_idx: usize,
) -> Result<(), StepError> {
    let op = &project.setups[setup_idx].operations[op_idx];
    if op.feed_overrides.spindle_rpm.is_some()
        || op.feed_overrides.cutting_feed_mm_min.is_some()
        || op.feed_overrides.plunge_feed_mm_min.is_some()
    {
        return Err(StepError::Assertion(format!(
            "op '{}' feed_overrides were not cleared: {:?}",
            op.id, op.feed_overrides
        )));
    }
    Ok(())
}

/// Verifies an invalid D2 operation configuration fault was rejected with a matching error reason.
pub fn verify_op_fault_rejected(
    obs: &P55OpFaultObs,
    expected_fault: OpConfigFault,
) -> Result<(), StepError> {
    if obs.fault != expected_fault {
        return Err(StepError::Assertion(format!(
            "recorded fault {:?} != expected {:?}",
            obs.fault, expected_fault
        )));
    }
    if !obs.rejected {
        return Err(StepError::Assertion(format!(
            "invalid {expected_fault:?} request was NOT rejected ({})",
            obs.error_message
        )));
    }
    let lower = obs.error_message.to_ascii_lowercase();
    let ok = match expected_fault {
        OpConfigFault::IncompatibleCutterKind => {
            lower.contains("incompatible")
                || lower.contains("not compatible")
                || lower.contains("cutter")
        }
        OpConfigFault::DuplicateOperationId => {
            lower.contains("duplicate") || lower.contains("already exists")
        }
        OpConfigFault::OutOfRangeOperationIndex => {
            lower.contains("out of range")
                || lower.contains("not found")
                || lower.contains("no operation")
        }
        OpConfigFault::NonFiniteFeedrateOverride => {
            lower.contains("finite")
                || lower.contains("nan")
                || lower.contains("feed")
                || lower.contains("override")
        }
        OpConfigFault::BlankOperationName => {
            lower.contains("empty") || lower.contains("blank") || lower.contains("name")
        }
    };
    if !ok {
        return Err(StepError::Assertion(format!(
            "error '{}' did not describe expected fault {:?}",
            obs.error_message, expected_fault
        )));
    }
    Ok(())
}

/// Verifies a rejected D2 operation config request left the active op and op count unchanged.
pub fn verify_op_config_unchanged(obs: &P55OpFaultObs) -> Result<(), StepError> {
    if obs.before_op != obs.after_op || obs.before_op_count != obs.after_op_count {
        return Err(StepError::Assertion(format!(
            "operation state mutated after rejected {:?} request (ops {} -> {})",
            obs.fault, obs.before_op_count, obs.after_op_count
        )));
    }
    Ok(())
}

// ── Then ─────────────────────────────────────────────────────────────────────────────────────────

fn then_roughing_pocket_stepdown_equals(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let stepdown = args.var_num("stepdown")?;
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_op_stepdown(
        proj,
        world.active_setup_idx,
        world.cam_config_commands.rough_op_idx.unwrap_or(0),
        stepdown,
    )
}

fn then_roughing_pocket_out_of_date(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    super::keepout::verify_op_dirty(
        proj,
        world.active_setup_idx,
        world.cam_config_commands.rough_op_idx.unwrap_or(0),
        "roughing pocket",
    )
}

fn then_unrelated_facing_remains_out_of_date(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    super::keepout::verify_op_dirty(
        proj,
        world.active_setup_idx,
        world.cam_config_commands.facing_op_idx.unwrap_or(0),
        "unrelated facing",
    )
}

fn then_roughing_uses_assigned_embedded_cutter(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let tid = world
        .cam_config_commands
        .assigned_tool_id
        .as_ref()
        .ok_or_else(|| StepError::MissingState("assigned_tool_id".to_string()))?;
    verify_op_uses_embedded_tool(
        proj,
        world.active_setup_idx,
        world.cam_config_commands.rough_op_idx.unwrap_or(0),
        tid,
    )
}

fn then_roughing_preset_matches_material(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_op_preset_matches_material(
        proj,
        world.active_setup_idx,
        world.cam_config_commands.rough_op_idx.unwrap_or(0),
    )
}

fn then_roughing_holds_updated_selection(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let sk = world
        .cam_config_commands
        .alternate_pocket_sketch_id
        .as_deref()
        .ok_or_else(|| StepError::MissingState("alternate_pocket_sketch_id".to_string()))?;
    verify_op_holds_sketch_selection(
        proj,
        world.active_setup_idx,
        world.cam_config_commands.rough_op_idx.unwrap_or(0),
        sk,
    )
}

fn then_contour_has_manual_tab_at(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let count = args.usize("count")?;
    let pos = args.var_num("pos")?;
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_manual_holding_tab(
        proj,
        world.active_setup_idx,
        world.cam_config_commands.contour_op_idx.unwrap_or(0),
        count,
        pos,
    )
}

fn then_contour_op_out_of_date(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    super::keepout::verify_op_dirty(
        proj,
        world.active_setup_idx,
        world.cam_config_commands.contour_op_idx.unwrap_or(0),
        "contour",
    )
}

fn then_active_roughing_received_fix(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let before = world
        .cam_config_commands
        .active_rough_before_fix
        .as_ref()
        .ok_or_else(|| StepError::MissingState("active_rough_before_fix".to_string()))?;
    let count = world.cam_config_commands.advisor_applied_count.unwrap_or(0);
    verify_active_op_received_advisor_fix(
        proj,
        world.active_setup_idx,
        world.cam_config_commands.rough_op_idx.unwrap_or(0),
        before,
        count,
    )
}

fn then_active_roughing_out_of_date(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    super::keepout::verify_op_dirty(
        proj,
        world.active_setup_idx,
        world.cam_config_commands.rough_op_idx.unwrap_or(0),
        "active roughing",
    )
}

fn then_suppressed_contour_unchanged(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let before = world
        .cam_config_commands
        .suppressed_contour_before_fix
        .as_ref()
        .ok_or_else(|| StepError::MissingState("suppressed_contour_before_fix".to_string()))?;
    verify_suppressed_op_unchanged(
        proj,
        world.active_setup_idx,
        world.cam_config_commands.contour_op_idx.unwrap_or(2),
        before,
    )
}

fn then_cutter_stores_concrete_preset(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let pid = world
        .cam_config_commands
        .derived_preset_id
        .as_deref()
        .ok_or_else(|| StepError::MissingState("derived_preset_id".to_string()))?;
    verify_embedded_cutter_stores_concrete_preset(
        proj,
        world.active_setup_idx,
        world.cam_config_commands.rough_op_idx.unwrap_or(0),
        pid,
    )
}

fn then_op_selects_saved_concrete_preset(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let pid = world
        .cam_config_commands
        .derived_preset_id
        .as_deref()
        .ok_or_else(|| StepError::MissingState("derived_preset_id".to_string()))?;
    verify_op_selects_saved_preset(
        proj,
        world.active_setup_idx,
        world.cam_config_commands.rough_op_idx.unwrap_or(0),
        pid,
    )
}

fn then_op_feed_overrides_cleared(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_op_feed_overrides_cleared(
        proj,
        world.active_setup_idx,
        world.cam_config_commands.rough_op_idx.unwrap_or(0),
    )
}

fn then_active_op_out_of_date(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    super::keepout::verify_op_dirty(
        proj,
        world.active_setup_idx,
        world.cam_config_commands.rough_op_idx.unwrap_or(0),
        "operation",
    )
}

fn then_op_config_rejected_with_fault(
    world: &mut BddWorld,
    fault: OpConfigFault,
) -> Result<(), StepError> {
    let obs = world
        .cam_config_commands
        .op_fault
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p55.op_fault".to_string()))?;
    verify_op_fault_rejected(obs, fault)
}

fn then_active_op_config_unchanged(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .cam_config_commands
        .op_fault
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p55.op_fault".to_string()))?;
    verify_op_config_unchanged(obs)
}

fn then_op_stepdown_equals(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let stepdown = args.var_num("stepdown")?;
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_op_stepdown(
        proj,
        world.active_setup_idx,
        world.cam_config_commands.rough_op_idx.unwrap_or(0),
        stepdown,
    )
}
