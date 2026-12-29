//! D7 Embedded Project Tool Library & Cutting Preset command parity BDD steps
//! (`behavior/cam/project_tool_library_command_parity.feature`).

use chip_cam::{
    GeometrySelectionItem, OperationKind, OperationStatus, RestMachiningMode, StrategyParams,
    VCarveParams,
};
use chip_math::ParamLength;
use chip_project::{CommandOutcome, ProjectCommand, ProjectDocument};
use chip_sketch::{RectAnchorMode, SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::{ALUMINUM_6061_T6_ID, CutterGeometry, ToolId, default_starter_tool_library};

use crate::{
    driver::project_tools_sketch_commands_types::{
        P57ToolLibraryFaultObs, ProjectToolsSketchCommandOutcome, ProjectToolsSketchCommandRequest,
    },
    registry::{StepError, StepRegistry},
    steps::{
        params::ToolLibraryFault,
        project_tools_sketch_command_parity::project_properties::{
            starter_vbit_tool, sync_shared_op_cursors, verify_op_dirty,
            verify_tool_absent_from_project,
        },
    },
    template::StepArgs,
    world::BddWorld,
};

const TOL_MM: f64 = 1e-3;

/// Registers all D7 Embedded Project Tool Library & Cutting Preset parity steps.
pub fn register(reg: &mut StepRegistry) {
    // Given
    reg.given(
        "a V-Carve engraving operation sharing that larger flat-endmill as its flat clearing cutter",
        given_vcarve_sharing_larger_flat_as_clearing,
    );
    reg.given_template(
        "the global library copy of that cutter has flute length {flute_len:VarNum} mm",
        given_global_copy_has_flute_length,
    );
    reg.given(
        "the V-Carve flat clearing cutter has been force-removed from the project tool library",
        given_vcarve_clearing_cutter_force_removed,
    );

    // When
    reg.when_template(
        "I add a new flat-endmill cutter of diameter {dia:VarNum} mm to the project tool library",
        when_add_flat_endmill_to_project,
    );
    reg.when_template(
        "I update the embedded larger flat-endmill cutter diameter to {dia:VarNum} mm",
        when_update_larger_flat_diameter,
    );
    reg.when(
        "I synchronize embedded project cutters from the global library with overwrite enabled",
        when_sync_embedded_cutters_from_global,
    );
    reg.when(
        "I force-remove the V-Carve flat clearing cutter from the project tool library",
        when_force_remove_vcarve_clearing_cutter,
    );
    reg.when(
        "I prune unused cutters from the project tool library",
        when_prune_unused_project_cutters,
    );
    reg.when_template(
        "I upsert a workpiece material preset with {rpm:VarInt} RPM and {feed:VarNum} mm/min feedrate on the roughing cutter",
        when_upsert_material_preset_on_roughing_cutter,
    );
    reg.when_param(
        "I submit an invalid {fault:ToolLibraryFault} project tool library request",
        when_submit_invalid_tool_library_fault,
    );

    // Then
    reg.then_template(
        "the project tool library contains the added cutter with diameter {dia:VarNum} mm",
        then_project_contains_added_cutter_dia,
    );
    reg.then(
        "the project tool library is ordered deterministically by cutter identifier",
        then_project_tool_library_sorted,
    );
    reg.then(
        "the unrelated facing operation remains up to date",
        then_unrelated_facing_op_clean,
    );
    reg.then_template(
        "the embedded larger flat-endmill cutter diameter equals {dia:VarNum} mm",
        then_larger_flat_diameter_equals,
    );
    reg.then(
        "the V-Carve engraving operation is flagged out of date",
        then_vcarve_op_flagged_out_of_date,
    );
    reg.then_template(
        "the embedded larger flat-endmill cutter flute length equals {flute_len:VarNum} mm",
        then_larger_flat_flute_len_equals,
    );
    reg.then(
        "the project tool library no longer contains the removed clearing cutter",
        then_removed_clearing_cutter_absent,
    );
    reg.then(
        "the V-Carve engraving operation has no flat clearing cutter assigned",
        then_vcarve_has_no_clearing_cutter,
    );
    reg.then(
        "the project tool library no longer contains the unused ball-nose cutter",
        then_unused_ball_nose_absent,
    );
    reg.then(
        "the project tool library retains the V-Carve flat clearing cutter",
        then_project_retains_vcarve_clearing_cutter,
    );
    reg.then_template(
        "the embedded roughing cutter stores the preset at {rpm:VarInt} RPM and {feed:VarNum} mm/min feedrate",
        then_roughing_cutter_stores_preset,
    );
    reg.then_param(
        "the project tool library request is rejected with a {fault:ToolLibraryFault} error",
        then_tool_library_fault_rejected,
    );
    reg.then(
        "the project tool library remains unchanged",
        then_tool_library_unchanged,
    );
    reg.then(
        "the V-Carve engraving operation references the restored flat clearing cutter",
        then_vcarve_references_restored_clearing_cutter,
    );
}

fn find_roughing_tool_id(project: &ProjectDocument) -> Result<String, StepError> {
    let setup0 = project
        .setups
        .first()
        .ok_or_else(|| StepError::MissingState("setup 0".to_string()))?;
    setup0
        .operations
        .iter()
        .find(|o| {
            o.kind == OperationKind::Pocket2D
                && !matches!(
                    o.passes.rest_machining.mode,
                    RestMachiningMode::FromPrecedingOperations { .. }
                )
        })
        .or_else(|| setup0.operations.first())
        .and_then(|o| o.tool_id.as_ref())
        .map(|t| t.0.clone())
        .ok_or_else(|| StepError::MissingState("roughing cutter tool_id".to_string()))
}

// ── Given ────────────────────────────────────────────────────────────────────────────────────────

fn given_vcarve_sharing_larger_flat_as_clearing(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let (setup_id, shared_flat_id) = {
        let proj = world
            .project_doc()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let setup = proj
            .setups
            .get(setup_idx)
            .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx}")))?;
        let flat_id = find_roughing_tool_id(proj)?;
        (setup.id.clone(), flat_id)
    };

    let sketch_id = if let Some(existing) = world
        .project_doc()
        .and_then(|p| p.sketches.first())
        .map(|s| s.id.clone())
    {
        existing
    } else {
        let mut sk = SketchLayer::new("sk_vcarve_shared", "V-Carve Shared Sketch", setup_id);
        sk.entities.push(SketchEntityEntry {
            id: "ent_vcarve_shared".to_string(),
            name: "V-Carve Box".to_string(),
            sub_layer: None,
            is_construction: false,
            entity: SketchEntity::Rectangle {
                anchor: RectAnchorMode::Center,
                x: ParamLength::from_mm(0.0),
                y: ParamLength::from_mm(0.0),
                width: ParamLength::from_mm(20.0),
                height: ParamLength::from_mm(12.0),
                corner_radius: ParamLength::from_mm(0.0),
                rotation_deg: 0.0,
            },
        });
        let out = world.execute_project_command_with_context(ProjectCommand::AddSketch {
            sketch: Box::new(sk),
            initial_transform: None,
            undo_label: None,
        })?;
        match out {
            CommandOutcome::SketchAdded { sketch_id, .. } => sketch_id,
            other => {
                return Err(StepError::Execution(format!(
                    "unexpected AddSketch outcome: {other:?}"
                )));
            }
        }
    };

    let vbit = starter_vbit_tool()?;
    let has_vbit = world
        .project_doc()
        .is_some_and(|p| p.tool(&vbit.id).is_some());
    if !has_vbit {
        let _ = world.execute_project_command(ProjectCommand::AddProjectTool {
            tool: Box::new(vbit.clone()),
            undo_label: None,
        })?;
    }

    let out = world.execute_project_command(ProjectCommand::AddOperation {
        setup_idx,
        kind: OperationKind::VCarve,
        adaptive_2d: false,
        name: Some("V-Carve Shared Clearing".to_string()),
        tool_library: Some(default_starter_tool_library()),
        explicit_id: Some("op_vcarve_shared".to_string()),
        tool_id: Some(vbit.id.clone()),
    })?;
    let CommandOutcome::OperationAdded { op_idx, .. } = out else {
        return Err(StepError::Execution(format!(
            "unexpected AddOperation(VCarve) outcome: {out:?}"
        )));
    };
    let mut op = world
        .project_doc()
        .and_then(|p| p.setups.get(setup_idx))
        .and_then(|s| s.operations.get(op_idx))
        .cloned()
        .ok_or_else(|| StepError::MissingState("vcarve op".to_string()))?;
    op.tool_id = Some(vbit.id);
    op.strategy = Some(StrategyParams::VCarve(VCarveParams {
        flat_depth: Some(ParamLength::from_mm(2.0)),
        clearing_tool_id: Some(ToolId(shared_flat_id.clone())),
        clearing_preset_id: None,
        ..VCarveParams::default()
    }));
    op.selections = vec![GeometrySelectionItem::SketchLayerAll {
        sketch_id,
        sub_layer: None,
        reverse: false,
        side_flip: false,
    }];
    let _ = world.execute_project_command(ProjectCommand::UpdateOperationConfig {
        setup_idx,
        op_idx,
        operation: Box::new(op),
        undo_label: None,
        embed_tools: Vec::new(),
    })?;

    world.project_tools_sketch_commands.larger_flat_tool_id = Some(shared_flat_id.clone());
    world.project_tools_sketch_commands.vcarve_clearing_tool_id = Some(shared_flat_id);
    sync_shared_op_cursors(world);
    Ok(())
}

fn given_global_copy_has_flute_length(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let flute_len = args.var_num("flute_len")?;
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let tid = world
        .project_tools_sketch_commands
        .larger_flat_tool_id
        .clone()
        .unwrap_or_else(|| find_roughing_tool_id(proj).unwrap_or_default());
    let mut copy = proj
        .tool(&ToolId(tid.clone()))
        .cloned()
        .ok_or_else(|| StepError::MissingState(format!("embedded cutter '{tid}'")))?;
    if let CutterGeometry::FlatEndmill {
        ref mut flute_length_mm,
        ref mut overall_length_mm,
        ..
    } = copy.geometry
    {
        *flute_length_mm = flute_len;
        *overall_length_mm = (*overall_length_mm).max(flute_len * 2.5);
    }
    copy.stickout_length_mm = copy.stickout_length_mm.max(flute_len + 4.0);
    world.project_tools_sketch_commands.global_tool_override = Some(copy);
    Ok(())
}

fn given_vcarve_clearing_cutter_force_removed(world: &mut BddWorld) -> Result<(), StepError> {
    world.prefix_cache_eligible = false;
    let clearing_tid = world
        .project_tools_sketch_commands
        .vcarve_clearing_tool_id
        .clone()
        .ok_or_else(|| StepError::MissingState("vcarve_clearing_tool_id".to_string()))?;
    let _ = world.dispatch_project_tools_sketch_command(
        ProjectToolsSketchCommandRequest::ForceRemoveProjectTool {
            tool_id: clearing_tid,
        },
    )?;
    world.project_tools_sketch_commands.has_pending_undo = true;
    Ok(())
}

// ── When ─────────────────────────────────────────────────────────────────────────────────────────

fn when_add_flat_endmill_to_project(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let dia = args.var_num("dia")?;
    match world.dispatch_project_tools_sketch_command(
        ProjectToolsSketchCommandRequest::AddProjectFlatEndmill { diameter_mm: dia },
    )? {
        ProjectToolsSketchCommandOutcome::ToolAdded { tool_id } => {
            world.project_tools_sketch_commands.added_tool_id = Some(tool_id.clone());
            world.record_observation("added_tool_id", tool_id);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected AddProjectFlatEndmill outcome: {other:?}"
        ))),
    }
}

fn when_update_larger_flat_diameter(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    sync_shared_op_cursors(world);
    let dia = args.var_num("dia")?;
    let tid = world
        .project_tools_sketch_commands
        .larger_flat_tool_id
        .clone()
        .ok_or_else(|| StepError::MissingState("larger_flat_tool_id".to_string()))?;
    let _ = world.dispatch_project_tools_sketch_command(
        ProjectToolsSketchCommandRequest::UpdateProjectToolDiameter {
            tool_id: tid,
            diameter_mm: dia,
        },
    )?;
    Ok(())
}

fn when_sync_embedded_cutters_from_global(world: &mut BddWorld) -> Result<(), StepError> {
    sync_shared_op_cursors(world);
    let global_tool = world
        .project_tools_sketch_commands
        .global_tool_override
        .clone()
        .ok_or_else(|| StepError::MissingState("global_tool_override".to_string()))?;
    let _ = world.dispatch_project_tools_sketch_command(
        ProjectToolsSketchCommandRequest::SyncProjectToolsFromGlobal {
            global_tool: Box::new(global_tool),
            overwrite_existing: true,
        },
    )?;
    Ok(())
}

fn when_force_remove_vcarve_clearing_cutter(world: &mut BddWorld) -> Result<(), StepError> {
    sync_shared_op_cursors(world);
    let clearing_tid = world
        .project_tools_sketch_commands
        .vcarve_clearing_tool_id
        .clone()
        .ok_or_else(|| StepError::MissingState("vcarve_clearing_tool_id".to_string()))?;
    let _ = world.dispatch_project_tools_sketch_command(
        ProjectToolsSketchCommandRequest::ForceRemoveProjectTool {
            tool_id: clearing_tid,
        },
    )?;
    Ok(())
}

fn when_prune_unused_project_cutters(world: &mut BddWorld) -> Result<(), StepError> {
    let _ = world.dispatch_project_tools_sketch_command(
        ProjectToolsSketchCommandRequest::PruneUnusedProjectTools,
    )?;
    Ok(())
}

fn when_upsert_material_preset_on_roughing_cutter(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    sync_shared_op_cursors(world);
    let rpm = args.var_int("rpm")? as f64;
    let feed = args.var_num("feed")?;
    let (tool_id, preset_id) = {
        let proj = world
            .project_doc()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let tid = find_roughing_tool_id(proj)?;
        let pid = proj
            .setups
            .first()
            .and_then(|s| s.operations.first())
            .and_then(|o| o.preset_id.clone())
            .filter(|id| !id.trim().is_empty() && id != chip_tools::AUTO_MATERIAL_PRESET_ID)
            .unwrap_or_else(|| "p57_rough_al6061".to_string());
        (tid, pid)
    };
    // Ensure roughing operation explicitly references `preset_id` so upsert invalidates it and
    // downstream Rest ops deterministically across all 4 drivers.
    let setup0_op0 = world
        .project_doc()
        .and_then(|p| p.setups.first())
        .and_then(|s| s.operations.first())
        .cloned();
    if let Some(mut op0) = setup0_op0
        && op0.preset_id.as_deref() != Some(preset_id.as_str())
    {
        let prev_status = op0.runtime_status.clone();
        op0.preset_id = Some(preset_id.clone());
        let _ = world.execute_project_command(ProjectCommand::UpdateOperationConfig {
            setup_idx: 0,
            op_idx: 0,
            operation: Box::new(op0),
            undo_label: None,
            embed_tools: Vec::new(),
        })?;
        // Preserve baseline generated Clean state before the `When` upsert runs.
        if let Some(mut proj) = world.take_project_doc() {
            for op in &mut proj.setups[0].operations {
                op.runtime_status = prev_status.clone();
            }
            world.install_project(proj);
        }
    }
    world.project_tools_sketch_commands.larger_flat_tool_id = Some(tool_id.clone());
    world.project_tools_sketch_commands.upserted_preset_id = Some(preset_id.clone());
    let _ = world.dispatch_project_tools_sketch_command(
        ProjectToolsSketchCommandRequest::UpsertProjectToolPreset {
            tool_id,
            preset_id,
            material_id: ALUMINUM_6061_T6_ID.to_string(),
            rpm,
            feed_mm_min: feed,
        },
    )?;
    Ok(())
}

fn when_submit_invalid_tool_library_fault(
    world: &mut BddWorld,
    fault: ToolLibraryFault,
) -> Result<(), StepError> {
    let primary_tool_id = {
        let proj = world
            .project_doc()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        find_roughing_tool_id(proj)?
    };
    let clearing_tool_id = world
        .project_tools_sketch_commands
        .vcarve_clearing_tool_id
        .clone()
        .unwrap_or_else(|| primary_tool_id.clone());
    match world.dispatch_project_tools_sketch_command(
        ProjectToolsSketchCommandRequest::SubmitInvalidToolLibraryFault {
            primary_tool_id,
            clearing_tool_id,
            fault,
        },
    )? {
        ProjectToolsSketchCommandOutcome::ToolLibraryFault(obs) => {
            world.record_observation("p57_tool_fault_rejected", obs.rejected.to_string());
            world.record_observation("p57_tool_fault_msg", obs.error_message.clone());
            world.project_tools_sketch_commands.last_tool_library_fault = Some(obs);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected SubmitInvalidToolLibraryFault outcome: {other:?}"
        ))),
    }
}

// ── Then ─────────────────────────────────────────────────────────────────────────────────────────

fn then_project_contains_added_cutter_dia(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let expected_dia = args.var_num("dia")?;
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let tid = world
        .project_tools_sketch_commands
        .added_tool_id
        .as_deref()
        .ok_or_else(|| StepError::MissingState("added_tool_id".to_string()))?;
    verify_project_tool_diameter(proj, tid, expected_dia)
}

fn then_project_tool_library_sorted(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_project_tools_sorted(proj)
}

fn then_unrelated_facing_op_clean(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_facing_op_up_to_date(proj, 0)
}

fn then_larger_flat_diameter_equals(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let expected_dia = args.var_num("dia")?;
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let tid = world
        .project_tools_sketch_commands
        .larger_flat_tool_id
        .as_deref()
        .ok_or_else(|| StepError::MissingState("larger_flat_tool_id".to_string()))?;
    verify_project_tool_diameter(proj, tid, expected_dia)
}

fn then_vcarve_op_flagged_out_of_date(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_vcarve_op_dirty(proj, 0)
}

fn then_larger_flat_flute_len_equals(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let expected_flute = args.var_num("flute_len")?;
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let tid = world
        .project_tools_sketch_commands
        .larger_flat_tool_id
        .as_deref()
        .ok_or_else(|| StepError::MissingState("larger_flat_tool_id".to_string()))?;
    verify_project_tool_flute_length(proj, tid, expected_flute)
}

fn then_removed_clearing_cutter_absent(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let tid = world
        .project_tools_sketch_commands
        .vcarve_clearing_tool_id
        .as_deref()
        .ok_or_else(|| StepError::MissingState("vcarve_clearing_tool_id".to_string()))?;
    verify_tool_absent_from_project(proj, tid)
}

fn then_vcarve_has_no_clearing_cutter(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_vcarve_clearing_tool_is(proj, 0, None)
}

fn then_unused_ball_nose_absent(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let tid = world
        .project_tools_sketch_commands
        .unused_ball_tool_id
        .as_deref()
        .ok_or_else(|| StepError::MissingState("unused_ball_tool_id".to_string()))?;
    verify_tool_absent_from_project(proj, tid)
}

fn then_project_retains_vcarve_clearing_cutter(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let tid = world
        .project_tools_sketch_commands
        .vcarve_clearing_tool_id
        .as_deref()
        .ok_or_else(|| StepError::MissingState("vcarve_clearing_tool_id".to_string()))?;
    verify_tool_present_in_project(proj, tid)
}

fn then_roughing_cutter_stores_preset(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let expected_rpm = args.var_int("rpm")? as f64;
    let expected_feed = args.var_num("feed")?;
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let tid = world
        .project_tools_sketch_commands
        .larger_flat_tool_id
        .as_deref()
        .ok_or_else(|| StepError::MissingState("larger_flat_tool_id".to_string()))?;
    let pid = world
        .project_tools_sketch_commands
        .upserted_preset_id
        .as_deref()
        .ok_or_else(|| StepError::MissingState("upserted_preset_id".to_string()))?;
    verify_tool_preset_rpm_and_feed(proj, tid, pid, expected_rpm, expected_feed)
}

fn then_tool_library_fault_rejected(
    world: &mut BddWorld,
    fault: ToolLibraryFault,
) -> Result<(), StepError> {
    let obs = world
        .project_tools_sketch_commands
        .last_tool_library_fault
        .as_ref()
        .ok_or_else(|| StepError::MissingState("last_tool_library_fault".to_string()))?;
    verify_tool_library_fault_rejected(obs, fault)
}

fn then_tool_library_unchanged(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .project_tools_sketch_commands
        .last_tool_library_fault
        .as_ref()
        .ok_or_else(|| StepError::MissingState("last_tool_library_fault".to_string()))?;
    verify_tool_library_unchanged(obs)
}

fn then_vcarve_references_restored_clearing_cutter(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let tid = world
        .project_tools_sketch_commands
        .vcarve_clearing_tool_id
        .as_deref()
        .ok_or_else(|| StepError::MissingState("vcarve_clearing_tool_id".to_string()))?;
    verify_vcarve_clearing_tool_is(proj, 0, Some(tid))
}

// ── Public Falsifiable Verifiers (tested by `p57_negative_tests.rs`) ─────────────────────────────

/// Verifies `project.tools` contains `tool_id` with cutting diameter equal to `expected_dia_mm`.
pub fn verify_project_tool_diameter(
    project: &ProjectDocument,
    tool_id: &str,
    expected_dia_mm: f64,
) -> Result<(), StepError> {
    let tool = project
        .tool(&ToolId(tool_id.to_string()))
        .ok_or_else(|| StepError::Assertion(format!("tool '{tool_id}' missing from project")))?;
    let actual = tool.geometry.cutting_diameter_mm();
    if (actual - expected_dia_mm).abs() > TOL_MM {
        return Err(StepError::Assertion(format!(
            "tool '{tool_id}' diameter {actual:.4} mm != expected {expected_dia_mm:.4} mm"
        )));
    }
    Ok(())
}

/// Verifies `project.tools` contains `tool_id` with flute length equal to `expected_flute_mm`.
pub fn verify_project_tool_flute_length(
    project: &ProjectDocument,
    tool_id: &str,
    expected_flute_mm: f64,
) -> Result<(), StepError> {
    let tool = project
        .tool(&ToolId(tool_id.to_string()))
        .ok_or_else(|| StepError::Assertion(format!("tool '{tool_id}' missing from project")))?;
    let actual = tool.geometry.flute_length_mm();
    if (actual - expected_flute_mm).abs() > TOL_MM {
        return Err(StepError::Assertion(format!(
            "tool '{tool_id}' flute length {actual:.4} mm != expected {expected_flute_mm:.4} mm"
        )));
    }
    Ok(())
}

/// Verifies `project.tools` is strictly sorted by `(tool_number, id)` deterministic order.
pub fn verify_project_tools_sorted(project: &ProjectDocument) -> Result<(), StepError> {
    for win in project.tools.windows(2) {
        let a = (&win[0].tool_number, &win[0].id);
        let b = (&win[1].tool_number, &win[1].id);
        if a > b {
            return Err(StepError::Assertion(format!(
                "project tool library is out of deterministic sorted order: (T{}, '{}') precedes (T{}, '{}')",
                win[0].tool_number, win[0].id.0, win[1].tool_number, win[1].id.0
            )));
        }
    }
    Ok(())
}

/// Verifies the facing operation in `setup_idx` remains `OperationStatus::Clean`.
pub fn verify_facing_op_up_to_date(
    project: &ProjectDocument,
    setup_idx: usize,
) -> Result<(), StepError> {
    let op = project
        .setups
        .get(setup_idx)
        .and_then(|s| {
            s.operations
                .iter()
                .find(|o| o.kind == OperationKind::Facing)
        })
        .ok_or_else(|| StepError::Assertion(format!("facing op missing in setup #{setup_idx}")))?;
    if !matches!(op.runtime_status, OperationStatus::Clean) {
        return Err(StepError::Assertion(format!(
            "unrelated facing op '{}' expected Clean (up to date), found {:?}",
            op.id, op.runtime_status
        )));
    }
    Ok(())
}

/// Verifies the V-Carve operation in `setup_idx` is flagged `OperationStatus::Dirty`.
pub fn verify_vcarve_op_dirty(
    project: &ProjectDocument,
    setup_idx: usize,
) -> Result<(), StepError> {
    let op_idx = project
        .setups
        .get(setup_idx)
        .and_then(|s| {
            s.operations
                .iter()
                .position(|o| o.kind == OperationKind::VCarve)
        })
        .ok_or_else(|| StepError::Assertion(format!("V-Carve op missing in setup #{setup_idx}")))?;
    verify_op_dirty(project, setup_idx, op_idx, "V-Carve")
}

/// Verifies `tool_id` is present in `project.tools`.
pub fn verify_tool_present_in_project(
    project: &ProjectDocument,
    tool_id: &str,
) -> Result<(), StepError> {
    if project.tool(&ToolId(tool_id.to_string())).is_none() {
        return Err(StepError::Assertion(format!(
            "expected tool '{tool_id}' to remain in project tool library, but it is absent"
        )));
    }
    Ok(())
}

/// Verifies the V-Carve operation's `clearing_tool_id` equals `expected_clearing_id`.
pub fn verify_vcarve_clearing_tool_is(
    project: &ProjectDocument,
    setup_idx: usize,
    expected_clearing_id: Option<&str>,
) -> Result<(), StepError> {
    let op = project
        .setups
        .get(setup_idx)
        .and_then(|s| {
            s.operations
                .iter()
                .find(|o| o.kind == OperationKind::VCarve)
        })
        .ok_or_else(|| StepError::Assertion(format!("V-Carve op missing in setup #{setup_idx}")))?;
    let actual = op.clearing_tool_id().map(|t| t.0.as_str());
    if actual != expected_clearing_id {
        return Err(StepError::Assertion(format!(
            "V-Carve '{}' clearing_tool_id {actual:?} != expected {expected_clearing_id:?}",
            op.id
        )));
    }
    Ok(())
}

/// Verifies `project.tool(tool_id)` stores `preset_id` with matching `rpm` and `feed_mm_min`.
pub fn verify_tool_preset_rpm_and_feed(
    project: &ProjectDocument,
    tool_id: &str,
    preset_id: &str,
    expected_rpm: f64,
    expected_feed_mm_min: f64,
) -> Result<(), StepError> {
    let tool = project
        .tool(&ToolId(tool_id.to_string()))
        .ok_or_else(|| StepError::Assertion(format!("tool '{tool_id}' missing from project")))?;
    let preset = tool
        .presets
        .iter()
        .find(|p| p.id == preset_id)
        .ok_or_else(|| {
            StepError::Assertion(format!("preset '{preset_id}' missing on tool '{tool_id}'"))
        })?;
    if (preset.spindle_rpm - expected_rpm).abs() > 1.0
        || (preset.cutting_feed_mm_min - expected_feed_mm_min).abs() > 1.0
    {
        return Err(StepError::Assertion(format!(
            "preset '{preset_id}' on '{tool_id}' has ({:.1} RPM, {:.1} mm/min) != expected ({expected_rpm:.1} RPM, {expected_feed_mm_min:.1} mm/min)",
            preset.spindle_rpm, preset.cutting_feed_mm_min
        )));
    }
    Ok(())
}

/// Verifies an invalid project tool library request was rejected with a matching reason.
pub fn verify_tool_library_fault_rejected(
    obs: &P57ToolLibraryFaultObs,
    expected: ToolLibraryFault,
) -> Result<(), StepError> {
    if obs.fault != expected {
        return Err(StepError::Assertion(format!(
            "recorded fault {:?} != expected {expected:?}",
            obs.fault
        )));
    }
    if !obs.rejected {
        return Err(StepError::Assertion(format!(
            "invalid {expected:?} tool library request was NOT rejected: {}",
            obs.error_message
        )));
    }
    let lower = obs.error_message.to_ascii_lowercase();
    let ok = match expected {
        ToolLibraryFault::DuplicateCutterId => {
            lower.contains("duplicate") || lower.contains("already exists")
        }
        ToolLibraryFault::InvalidCutterGeometry => {
            lower.contains("diameter") || lower.contains("geometry") || lower.contains("positive")
        }
        ToolLibraryFault::ReferencedPrimaryCutterWithoutForce
        | ToolLibraryFault::ReferencedVCarveClearingCutterWithoutForce => {
            lower.contains("in use") || lower.contains("referenced") || lower.contains("force")
        }
        ToolLibraryFault::UnknownCutterId => {
            lower.contains("not found")
                || lower.contains("unknown")
                || lower.contains("no tool matched")
        }
    };
    if !ok {
        return Err(StepError::Assertion(format!(
            "tool fault rejection message '{}' did not match expected {expected:?}",
            obs.error_message
        )));
    }
    Ok(())
}

/// Verifies `obs.before_tools == obs.after_tools` after a rejected tool library fault.
pub fn verify_tool_library_unchanged(obs: &P57ToolLibraryFaultObs) -> Result<(), StepError> {
    if obs.before_tools != obs.after_tools {
        return Err(StepError::Assertion(format!(
            "project tool library mutated after rejected {:?} fault ({} -> {} tools)",
            obs.fault,
            obs.before_tools.len(),
            obs.after_tools.len()
        )));
    }
    Ok(())
}
