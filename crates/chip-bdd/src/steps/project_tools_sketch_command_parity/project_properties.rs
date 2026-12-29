//! D7 Project Properties, Material Presets, and Machine Swap command parity BDD steps
//! (`behavior/project/project_properties_and_machine_swap_command_parity.feature`).

use chip_cam::{
    GeometrySelectionItem, OperationKind, OperationStatus, RestMachiningMode, StrategyParams,
    VCarveParams,
};
use chip_machines::{CARVERA_MACHINE_ID, resolve_machine_definition_in};
use chip_math::{DisplayUnit, EvalContext, ParamLength};
use chip_project::{CommandOutcome, ProjectCommand, ProjectDocument};
use chip_sketch::{RectAnchorMode, SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::{ALUMINUM_6061_T6_ID, CutterGeometry, Tool, ToolId, default_starter_tool_library};

use crate::{
    driver::project_tools_sketch_commands_types::{
        P57ProjectPropertyFaultObs, ProjectToolsSketchCommandOutcome,
        ProjectToolsSketchCommandRequest,
    },
    registry::{StepError, StepRegistry},
    steps::{common::fixed_box_stock, params::ProjectPropertyFault},
    world::BddWorld,
};

const TOL_MM: f64 = 1e-3;
const CUSTOM_POST_OVERRIDE_ID: &str = "linuxcnc";
const MILO_2_0_ID: &str = "milo-2.0";

/// Registers all D7 Project Properties, Material Presets, & Machine Swap parity steps.
pub fn register(reg: &mut StepRegistry) {
    // Given
    reg.given(
        "the setup uses a custom post-processor profile override",
        given_setup_uses_custom_post_override,
    );
    reg.given(
        "a pure-2D project with a parametric sketch driven by unit-aware expressions",
        given_pure2d_parametric_unit_expr_sketch,
    );
    reg.given(
        "a 2d-contour operation cutting the parametric sketch",
        given_contour_op_cutting_parametric_sketch,
    );
    reg.given(
        "a V-Carve engraving operation with a V-bit cutter and flat clearing cutter",
        given_vcarve_with_vbit_and_flat_clearing,
    );
    reg.given(
        "an unused ball-nose cutter in the project tool library",
        given_unused_ball_nose_cutter_in_project,
    );
    reg.given(
        "the project machine has been swapped to an alternate target machine",
        given_project_machine_swapped_to_alternate,
    );

    // When
    reg.when(
        "I update project properties to a rotary-capable machine with setup synchronization enabled",
        when_update_props_to_rotary_machine_sync_enabled,
    );
    reg.when(
        "I update project properties to an alternate machine with setup synchronization disabled",
        when_update_props_to_alternate_machine_sync_disabled,
    );
    reg.when(
        "I switch the project display units from millimeter to inch",
        when_switch_display_units_mm_to_inch,
    );
    reg.when(
        "I switch the workpiece material to aluminum-6061 and apply matching material presets",
        when_switch_material_al6061_and_apply_presets,
    );
    reg.when(
        "I swap the project machine to an alternate target machine with unused cutter pruning enabled",
        when_swap_machine_to_alternate_with_prune,
    );
    reg.when_param(
        "I submit an invalid {fault:ProjectPropertyFault} project property or machine swap request",
        when_submit_invalid_project_property_fault,
    );

    // Then
    reg.then(
        "the active project uses the updated rotary-capable machine profile",
        then_project_uses_target_machine,
    );
    reg.then(
        "the 4th-axis rotary setup retains a 4th-axis rotary post-processor profile",
        then_rotary_setup_retains_4axis_post,
    );
    reg.then(
        "the 4th-axis rotary setup chuck dimensions match the updated machine profile",
        then_rotary_setup_chuck_matches_machine,
    );
    reg.then(
        "the active project uses the updated alternate machine profile",
        then_project_uses_target_machine,
    );
    reg.then(
        "the setup retains its custom post-processor profile override",
        then_setup_retains_custom_post_override,
    );
    reg.then(
        "the project display units equal inch",
        then_project_display_units_inch,
    );
    reg.then(
        "the parametric sketch expressions evaluate consistently under inch display units",
        then_parametric_sketch_evaluates_under_inch,
    );
    reg.then(
        "the project workpiece material equals aluminum-6061",
        then_project_material_is_al6061,
    );
    reg.then(
        "the roughing pocket operation uses an aluminum-6061 cutting preset",
        then_roughing_pocket_uses_al6061_preset,
    );
    reg.then(
        "the V-Carve clearing cutter uses an aluminum-6061 cutting preset",
        then_vcarve_clearing_uses_al6061_preset,
    );
    reg.then(
        "the active project uses the alternate target machine profile",
        then_project_uses_target_machine,
    );
    reg.then(
        "the roughing pocket and V-Carve clearing cutters reference the target machine cutters",
        then_roughing_and_clearing_use_target_machine_cutters,
    );
    reg.then(
        "the unused ball-nose cutter is removed from the project tool library",
        then_unused_ball_nose_removed,
    );
    reg.then_param(
        "the project property or machine swap request is rejected with a {fault:ProjectPropertyFault} error",
        then_project_property_fault_rejected,
    );
    reg.then(
        "the project properties and machine profile remain unchanged",
        then_project_props_unchanged,
    );
    reg.then(
        "the active project uses the original machine profile",
        then_project_uses_original_machine,
    );
    reg.then(
        "the pocket operation uses its original embedded cutter",
        then_pocket_op_uses_original_cutter,
    );
}

/// Synchronizes `world.lifecycle_commands.rest_op_id`, `world.cam_config_commands.rough_op_idx`, and `world.cam_config_commands.contour_op_idx`
/// from `project` so shared `Then` verifiers target the exact setup 0 operations.
pub(crate) fn sync_shared_op_cursors(world: &mut BddWorld) {
    let (rough_idx, rest_id, contour_idx) = {
        let Some(proj) = world.project_doc() else {
            return;
        };
        let Some(setup0) = proj.setups.first() else {
            return;
        };
        let rough = setup0.operations.iter().position(|o| {
            o.kind == OperationKind::Pocket2D
                && !matches!(
                    o.passes.rest_machining.mode,
                    RestMachiningMode::FromPrecedingOperations { .. }
                )
        });
        let rest = setup0
            .operations
            .iter()
            .find(|o| {
                matches!(
                    o.passes.rest_machining.mode,
                    RestMachiningMode::FromPrecedingOperations { .. }
                )
            })
            .map(|o| o.id.clone());
        let contour = setup0
            .operations
            .iter()
            .position(|o| o.kind == OperationKind::Contour2D);
        (rough, rest, contour)
    };
    if let Some(rough_idx) = rough_idx {
        world.cam_config_commands.rough_op_idx = Some(rough_idx);
        world.active_setup_idx = 0;
    }
    if let Some(rest_id) = rest_id {
        world.lifecycle_commands.rest_op_id = Some(rest_id);
    }
    if let Some(contour_idx) = contour_idx {
        world.cam_config_commands.contour_op_idx = Some(contour_idx);
    }
}

/// Picks a built-in V-bit / chamfer cutter from the starter library.
pub(crate) fn starter_vbit_tool() -> Result<Tool, StepError> {
    default_starter_tool_library()
        .tools
        .into_iter()
        .find(|t| matches!(t.geometry, CutterGeometry::ChamferMill { .. }))
        .ok_or_else(|| StepError::Execution("starter chamfer/V-bit tool missing".to_string()))
}

/// Picks a built-in flat endmill cutter from the starter library with distinct ID from `exclude_id`.
pub(crate) fn starter_flat_tool(exclude_id: Option<&str>) -> Result<Tool, StepError> {
    let lib = default_starter_tool_library();
    lib.tools
        .iter()
        .find(|t| {
            matches!(t.geometry, CutterGeometry::FlatEndmill { .. })
                && exclude_id.is_none_or(|ex| t.id.0 != ex)
        })
        .or_else(|| {
            lib.tools
                .iter()
                .find(|t| matches!(t.geometry, CutterGeometry::FlatEndmill { .. }))
        })
        .cloned()
        .ok_or_else(|| StepError::Execution("starter flat endmill tool missing".to_string()))
}

/// Picks an unused ball-nose cutter with a distinct ID not yet present in `project`.
pub(crate) fn build_unused_ball_nose_tool(project: &ProjectDocument) -> Tool {
    let mut base = default_starter_tool_library()
        .tools
        .into_iter()
        .find(|t| matches!(t.geometry, CutterGeometry::BallEndmill { .. }))
        .unwrap_or_else(|| {
            crate::driver::in_process::project_tools_sketch_commands_ops::build_p57_flat_endmill(
                project, 4.0,
            )
        });
    base.id = ToolId("p57_unused_ball_4mm".to_string());
    base.name = "Unused 4mm Ball Nose".to_string();
    base.tool_number = project
        .tools
        .iter()
        .map(|t| t.tool_number)
        .max()
        .unwrap_or(10)
        + 5;
    base.length_offset_number = base.tool_number;
    base.diameter_offset_number = base.tool_number;
    base
}

// ── Given ────────────────────────────────────────────────────────────────────────────────────────

fn given_setup_uses_custom_post_override(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let _ = world.execute_project_command(ProjectCommand::SetSetupPostProfile {
        setup_idx,
        post_profile: CUSTOM_POST_OVERRIDE_ID.to_string(),
    })?;
    world.project_tools_sketch_commands.custom_post_profile_id =
        Some(CUSTOM_POST_OVERRIDE_ID.to_string());
    Ok(())
}

fn given_pure2d_parametric_unit_expr_sketch(world: &mut BddWorld) -> Result<(), StepError> {
    world.reset_contextual_project();
    let mut project = ProjectDocument::new("P57 Unit Expression Pure-2D");
    let mut setup = chip_cam::Setup::new("setup_1", "Pure-2D Setup", chip_cam::WorkOffsetSlot::G54);
    setup.stock = fixed_box_stock(120.0, 90.0, 12.0);
    project.setups = vec![setup];
    project.display_units = DisplayUnit::Millimeter;
    world.install_project(project);
    world.cad_doc = Some(chip_cad::CadDocument::empty());
    world.set_active_setup(0);

    let mut sk = SketchLayer::new("sketch_unit_expr", "Unit Expression Sketch", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "ent_unit_rect".to_string(),
        name: "Unit-Aware Rect".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::Center,
            x: ParamLength::from_mm(0.0),
            y: ParamLength::from_mm(0.0),
            // Bare numeric expression "2" evaluates to 2 mm under Millimeter and 2 in (50.8 mm) under Inch!
            width: ParamLength {
                value_mm: 2.0,
                expr: Some("2".to_string()),
            },
            height: ParamLength {
                value_mm: 1.0,
                expr: Some("1".to_string()),
            },
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
        },
    });
    let _ = world.execute_project_command_with_context(ProjectCommand::AddSketch {
        sketch: Box::new(sk),
        initial_transform: None,
        undo_label: None,
    })?;
    Ok(())
}

fn given_contour_op_cutting_parametric_sketch(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let sketch_id = world
        .project_doc()
        .and_then(|p| p.sketches.first())
        .map(|s| s.id.clone())
        .ok_or_else(|| StepError::MissingState("parametric sketch".to_string()))?;
    let starter = default_starter_tool_library();
    let out = world.execute_project_command(ProjectCommand::AddOperation {
        setup_idx,
        kind: OperationKind::Contour2D,
        adaptive_2d: false,
        name: Some("Parametric Contour".to_string()),
        tool_library: Some(starter),
        explicit_id: Some("op_contour_param".to_string()),
        tool_id: None,
    })?;
    let CommandOutcome::OperationAdded { op_idx, .. } = out else {
        return Err(StepError::Execution(format!(
            "unexpected AddOperation outcome: {out:?}"
        )));
    };
    let _ = world.execute_project_command(ProjectCommand::SetOperationSelections {
        setup_idx,
        op_idx,
        target: chip_project::SelectionTarget::Machining,
        mode: chip_project::SelectionEditMode::Replace,
        items: vec![GeometrySelectionItem::SketchLayerAll {
            sketch_id,
            sub_layer: None,
            reverse: false,
            side_flip: false,
        }],
    })?;
    world.cam_config_commands.contour_op_idx = Some(op_idx);
    world.cursor.active_op_idx = Some(op_idx);
    Ok(())
}

fn given_vcarve_with_vbit_and_flat_clearing(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let setup_id = world
        .project_doc()
        .and_then(|p| p.setups.get(setup_idx))
        .map(|s| s.id.clone())
        .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx}")))?;

    // Ensure a closed sketch exists for V-Carve baseline toolpath generation.
    let sketch_id = if let Some(existing) = world
        .project_doc()
        .and_then(|p| p.sketches.first())
        .map(|s| s.id.clone())
    {
        existing
    } else {
        let mut sk = SketchLayer::new("sk_vcarve", "V-Carve Lettering", setup_id);
        sk.entities.push(SketchEntityEntry {
            id: "ent_vcarve_rect".to_string(),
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
    let primary_existing = world
        .project_doc()
        .and_then(|p| p.setups.get(setup_idx))
        .and_then(|s| s.operations.first())
        .and_then(|o| o.tool_id.as_ref())
        .map(|t| t.0.clone());
    let mut clearing_flat = starter_flat_tool(primary_existing.as_deref())?;
    // Ensure clearing flat has a distinct ID from any existing primary cutter when standalone.
    if primary_existing.as_deref() == Some(clearing_flat.id.0.as_str()) {
        clearing_flat.id = ToolId("p57_vcarve_clearing_flat".to_string());
        clearing_flat.tool_number += 10;
        clearing_flat.length_offset_number = clearing_flat.tool_number;
        clearing_flat.diameter_offset_number = clearing_flat.tool_number;
    }

    // Embed both cutters via AddProjectTool when not already present.
    let has_vbit = world
        .project_doc()
        .is_some_and(|p| p.tool(&vbit.id).is_some());
    if !has_vbit {
        let _ = world.execute_project_command(ProjectCommand::AddProjectTool {
            tool: Box::new(vbit.clone()),
            undo_label: None,
        })?;
    }
    let has_clearing = world
        .project_doc()
        .is_some_and(|p| p.tool(&clearing_flat.id).is_some());
    if !has_clearing {
        let _ = world.execute_project_command(ProjectCommand::AddProjectTool {
            tool: Box::new(clearing_flat.clone()),
            undo_label: None,
        })?;
    }

    let out = world.execute_project_command(ProjectCommand::AddOperation {
        setup_idx,
        kind: OperationKind::VCarve,
        adaptive_2d: false,
        name: Some("V-Carve Engraving".to_string()),
        tool_library: Some(default_starter_tool_library()),
        explicit_id: Some("op_vcarve_1".to_string()),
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
        .ok_or_else(|| StepError::MissingState("vcarve operation".to_string()))?;
    op.tool_id = Some(vbit.id.clone());
    op.preset_id = vbit
        .presets
        .iter()
        .find(|p| p.material_id.as_deref() != Some(ALUMINUM_6061_T6_ID))
        .or_else(|| vbit.presets.first())
        .map(|p| p.id.clone());
    let is_non_alum = |p: &chip_tools::CuttingPreset| {
        p.material_id.as_deref() != Some(ALUMINUM_6061_T6_ID)
            && !p.material.to_ascii_lowercase().contains("alum")
            && !p.id.to_ascii_lowercase().contains("6061")
    };
    let non_al6061_clearing_preset = clearing_flat
        .presets
        .iter()
        .find(|p| is_non_alum(p))
        .map(|p| p.id.clone())
        .or_else(|| Some(chip_tools::AUTO_MATERIAL_PRESET_ID.to_string()));
    op.strategy = Some(StrategyParams::VCarve(VCarveParams {
        flat_depth: Some(ParamLength::from_mm(2.0)),
        clearing_tool_id: Some(clearing_flat.id.clone()),
        clearing_preset_id: non_al6061_clearing_preset,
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

    // Start on a non-Al6061 material (Mild Steel 1018) so switching to aluminum-6061 transitions
    // BOTH explicit presets and auto-derived presets deterministically.
    if world.project_doc().is_some_and(|p| {
        p.workpiece_material
            .as_ref()
            .is_none_or(|m| m.material_id.eq_ignore_ascii_case(ALUMINUM_6061_T6_ID))
    }) {
        let _ = world.execute_project_command(ProjectCommand::UpdateProjectProperties {
            name: None,
            display_units: None,
            workpiece_material: Some(chip_tools::ProjectMaterialSelection::builtin(
                chip_tools::MILD_STEEL_1018_ID,
            )),
            machine_id: None,
            machine_definition: None,
            sync_setups: false,
            apply_matching_presets: false,
            undo_label: None,
            undo_coalesce_key: None,
        })?;
    }

    // Set initial non-Al6061 material preset on any roughing pocket op so switching to Al-6061
    // causes a real preset transition.
    if let Some(rough_idx) = world
        .project_doc()
        .and_then(|p| p.setups.get(setup_idx))
        .and_then(|s| {
            s.operations.iter().position(|o| {
                o.kind == OperationKind::Pocket2D
                    && !matches!(
                        o.passes.rest_machining.mode,
                        RestMachiningMode::FromPrecedingOperations { .. }
                    )
            })
        })
        && let Some(mut rough_op) = world
            .project_doc()
            .and_then(|p| p.setups.get(setup_idx))
            .and_then(|s| s.operations.get(rough_idx))
            .cloned()
    {
        let non_al6061 = rough_op
            .tool_id
            .as_ref()
            .and_then(|tid| world.project_doc().and_then(|p| p.tool(tid)))
            .and_then(|t| {
                t.presets
                    .iter()
                    .find(|p| is_non_alum(p))
                    .map(|p| p.id.clone())
            })
            .unwrap_or_else(|| chip_tools::AUTO_MATERIAL_PRESET_ID.to_string());
        rough_op.preset_id = Some(non_al6061);
        let _ = world.execute_project_command(ProjectCommand::UpdateOperationConfig {
            setup_idx,
            op_idx: rough_idx,
            operation: Box::new(rough_op),
            undo_label: None,
            embed_tools: Vec::new(),
        })?;
    }

    world.project_tools_sketch_commands.vcarve_clearing_tool_id = Some(clearing_flat.id.0);
    sync_shared_op_cursors(world);
    Ok(())
}

fn given_unused_ball_nose_cutter_in_project(world: &mut BddWorld) -> Result<(), StepError> {
    let tool = {
        let proj = world
            .project_doc()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        build_unused_ball_nose_tool(proj)
    };
    let tid = tool.id.0.clone();
    let _ = world.execute_project_command(ProjectCommand::AddProjectTool {
        tool: Box::new(tool),
        undo_label: None,
    })?;
    world.project_tools_sketch_commands.unused_ball_tool_id = Some(tid);
    Ok(())
}

fn given_project_machine_swapped_to_alternate(world: &mut BddWorld) -> Result<(), StepError> {
    world.prefix_cache_eligible = false;
    let orig_machine = world
        .project_doc()
        .map(|p| p.effective_machine_id().to_string())
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let orig_tool = world
        .project_doc()
        .and_then(|p| p.setups.first())
        .and_then(|s| s.operations.first())
        .and_then(|o| o.tool_id.as_ref())
        .map(|t| t.0.clone())
        .ok_or_else(|| StepError::MissingState("pocket operation tool".to_string()))?;
    let target = if orig_machine == CARVERA_MACHINE_ID {
        MILO_2_0_ID.to_string()
    } else {
        CARVERA_MACHINE_ID.to_string()
    };
    world.project_tools_sketch_commands.original_machine_id = Some(orig_machine);
    world.project_tools_sketch_commands.original_pocket_tool_id = Some(orig_tool);
    world.project_tools_sketch_commands.target_machine_id = Some(target.clone());
    let _ = world.dispatch_project_tools_sketch_command(
        ProjectToolsSketchCommandRequest::SwapProjectMachine {
            target_machine_id: target,
            sync_setups: true,
            prune_unused: false,
        },
    )?;
    world.project_tools_sketch_commands.has_pending_undo = true;
    Ok(())
}

// ── When ─────────────────────────────────────────────────────────────────────────────────────────

fn when_update_props_to_rotary_machine_sync_enabled(world: &mut BddWorld) -> Result<(), StepError> {
    let target = CARVERA_MACHINE_ID.to_string();
    world.project_tools_sketch_commands.target_machine_id = Some(target.clone());
    let _ = world.dispatch_project_tools_sketch_command(
        ProjectToolsSketchCommandRequest::UpdateProjectProperties {
            machine_id: Some(target),
            sync_setups: true,
            display_units: None,
        },
    )?;
    Ok(())
}

fn when_update_props_to_alternate_machine_sync_disabled(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let target = CARVERA_MACHINE_ID.to_string();
    world.project_tools_sketch_commands.target_machine_id = Some(target.clone());
    let _ = world.dispatch_project_tools_sketch_command(
        ProjectToolsSketchCommandRequest::UpdateProjectProperties {
            machine_id: Some(target),
            sync_setups: false,
            display_units: None,
        },
    )?;
    Ok(())
}

fn when_switch_display_units_mm_to_inch(world: &mut BddWorld) -> Result<(), StepError> {
    sync_shared_op_cursors(world);
    let _ = world.dispatch_project_tools_sketch_command(
        ProjectToolsSketchCommandRequest::UpdateProjectProperties {
            machine_id: None,
            sync_setups: false,
            display_units: Some(DisplayUnit::Inch),
        },
    )?;
    Ok(())
}

fn when_switch_material_al6061_and_apply_presets(world: &mut BddWorld) -> Result<(), StepError> {
    sync_shared_op_cursors(world);
    let _ = world.dispatch_project_tools_sketch_command(
        ProjectToolsSketchCommandRequest::SwitchWorkpieceMaterialAndApplyPresets {
            material_id: ALUMINUM_6061_T6_ID.to_string(),
        },
    )?;
    Ok(())
}

fn when_swap_machine_to_alternate_with_prune(world: &mut BddWorld) -> Result<(), StepError> {
    sync_shared_op_cursors(world);
    let target = CARVERA_MACHINE_ID.to_string();
    world.project_tools_sketch_commands.target_machine_id = Some(target.clone());
    let _ = world.dispatch_project_tools_sketch_command(
        ProjectToolsSketchCommandRequest::SwapProjectMachine {
            target_machine_id: target,
            sync_setups: true,
            prune_unused: true,
        },
    )?;
    Ok(())
}

fn when_submit_invalid_project_property_fault(
    world: &mut BddWorld,
    fault: ProjectPropertyFault,
) -> Result<(), StepError> {
    match world.dispatch_project_tools_sketch_command(
        ProjectToolsSketchCommandRequest::SubmitInvalidProjectPropertyFault { fault },
    )? {
        ProjectToolsSketchCommandOutcome::ProjectPropertyFault(obs) => {
            world.record_observation("p57_prop_fault_rejected", obs.rejected.to_string());
            world.record_observation("p57_prop_fault_msg", obs.error_message.clone());
            world
                .project_tools_sketch_commands
                .last_project_property_fault = Some(*obs);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected SubmitInvalidProjectPropertyFault outcome: {other:?}"
        ))),
    }
}

// ── Then ─────────────────────────────────────────────────────────────────────────────────────────

fn then_project_uses_target_machine(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let expected = world
        .project_tools_sketch_commands
        .target_machine_id
        .as_deref()
        .ok_or_else(|| StepError::MissingState("target_machine_id".to_string()))?;
    verify_project_machine_id(proj, expected)
}

fn then_rotary_setup_retains_4axis_post(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_rotary_setup_post_is_4axis(proj, 0)
}

fn then_rotary_setup_chuck_matches_machine(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let target = world
        .project_tools_sketch_commands
        .target_machine_id
        .as_deref()
        .ok_or_else(|| StepError::MissingState("target_machine_id".to_string()))?;
    verify_rotary_setup_chuck_matches_machine(proj, 0, target)
}

fn then_setup_retains_custom_post_override(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let expected = world
        .project_tools_sketch_commands
        .custom_post_profile_id
        .as_deref()
        .unwrap_or(CUSTOM_POST_OVERRIDE_ID);
    verify_setup_post_profile(proj, 0, expected)
}

fn then_project_display_units_inch(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_display_units(proj, DisplayUnit::Inch)
}

fn then_parametric_sketch_evaluates_under_inch(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_parametric_sketch_evaluated_in_inches(proj, 0)
}

fn then_project_material_is_al6061(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_workpiece_material(proj, ALUMINUM_6061_T6_ID)
}

fn then_roughing_pocket_uses_al6061_preset(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_roughing_pocket_uses_material_preset(proj, 0, ALUMINUM_6061_T6_ID)
}

fn then_vcarve_clearing_uses_al6061_preset(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_vcarve_clearing_uses_material_preset(proj, 0, ALUMINUM_6061_T6_ID)
}

fn then_roughing_and_clearing_use_target_machine_cutters(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let target = world
        .project_tools_sketch_commands
        .target_machine_id
        .as_deref()
        .ok_or_else(|| StepError::MissingState("target_machine_id".to_string()))?;
    verify_ops_reference_target_machine_cutters(proj, 0, target)
}

fn then_unused_ball_nose_removed(world: &mut BddWorld) -> Result<(), StepError> {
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

fn then_project_property_fault_rejected(
    world: &mut BddWorld,
    fault: ProjectPropertyFault,
) -> Result<(), StepError> {
    let obs = world
        .project_tools_sketch_commands
        .last_project_property_fault
        .as_ref()
        .ok_or_else(|| StepError::MissingState("last_project_property_fault".to_string()))?;
    verify_project_property_fault_rejected(obs, fault)
}

fn then_project_props_unchanged(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .project_tools_sketch_commands
        .last_project_property_fault
        .as_ref()
        .ok_or_else(|| StepError::MissingState("last_project_property_fault".to_string()))?;
    verify_project_props_unchanged(obs)
}

fn then_project_uses_original_machine(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let orig = world
        .project_tools_sketch_commands
        .original_machine_id
        .as_deref()
        .ok_or_else(|| StepError::MissingState("original_machine_id".to_string()))?;
    verify_project_machine_id(proj, orig)
}

fn then_pocket_op_uses_original_cutter(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let orig = world
        .project_tools_sketch_commands
        .original_pocket_tool_id
        .as_deref()
        .ok_or_else(|| StepError::MissingState("original_pocket_tool_id".to_string()))?;
    verify_op_tool_id(proj, 0, 0, orig)
}

// ── Public Falsifiable Verifiers (tested by `p57_negative_tests.rs`) ─────────────────────────────

/// Verifies the active project's effective machine profile equals `expected_machine_id`.
pub fn verify_project_machine_id(
    project: &ProjectDocument,
    expected_machine_id: &str,
) -> Result<(), StepError> {
    let actual = project.effective_machine_id();
    if !actual.eq_ignore_ascii_case(expected_machine_id) {
        return Err(StepError::Assertion(format!(
            "expected project machine '{expected_machine_id}', found '{actual}'"
        )));
    }
    Ok(())
}

/// Verifies `project.setups[setup_idx]` retains a 4th-axis rotary post-processor profile.
pub fn verify_rotary_setup_post_is_4axis(
    project: &ProjectDocument,
    setup_idx: usize,
) -> Result<(), StepError> {
    let setup = project
        .setups
        .get(setup_idx)
        .ok_or_else(|| StepError::Assertion(format!("missing setup #{setup_idx}")))?;
    if !setup.rotary.is_enabled() {
        return Err(StepError::Assertion(format!(
            "setup '{}' is not a 4-axis rotary setup",
            setup.id
        )));
    }
    if !setup.post_profile.to_ascii_lowercase().contains("4axis") {
        return Err(StepError::Assertion(format!(
            "4-axis rotary setup '{}' post profile '{}' is not a 4-axis rotary post profile",
            setup.id, setup.post_profile
        )));
    }
    Ok(())
}

/// Verifies `project.setups[setup_idx].rotary` chuck diameter & length match the machine profile.
pub fn verify_rotary_setup_chuck_matches_machine(
    project: &ProjectDocument,
    setup_idx: usize,
    machine_id: &str,
) -> Result<(), StepError> {
    let setup = project
        .setups
        .get(setup_idx)
        .ok_or_else(|| StepError::Assertion(format!("missing setup #{setup_idx}")))?;
    let machine = resolve_machine_definition_in(machine_id, None, None)
        .map_err(|e| StepError::Assertion(format!("resolve machine '{machine_id}': {e}")))?;
    let rotary_defaults = machine.rotary.as_ref().ok_or_else(|| {
        StepError::Assertion(format!("machine '{machine_id}' has no rotary defaults"))
    })?;
    let dia_err = (setup.rotary.chuck_diameter.value_mm - rotary_defaults.chuck_diameter_mm).abs();
    let len_err = (setup.rotary.chuck_length.value_mm - rotary_defaults.chuck_length_mm).abs();
    if dia_err > TOL_MM || len_err > TOL_MM {
        return Err(StepError::Assertion(format!(
            "rotary setup '{}' chuck ({:.3} x {:.3} mm) does not match machine '{}' ({:.3} x {:.3} mm)",
            setup.id,
            setup.rotary.chuck_diameter.value_mm,
            setup.rotary.chuck_length.value_mm,
            machine_id,
            rotary_defaults.chuck_diameter_mm,
            rotary_defaults.chuck_length_mm
        )));
    }
    Ok(())
}

/// Verifies `project.setups[setup_idx].post_profile == expected_post`.
pub fn verify_setup_post_profile(
    project: &ProjectDocument,
    setup_idx: usize,
    expected_post: &str,
) -> Result<(), StepError> {
    let setup = project
        .setups
        .get(setup_idx)
        .ok_or_else(|| StepError::Assertion(format!("missing setup #{setup_idx}")))?;
    if setup.post_profile != expected_post {
        return Err(StepError::Assertion(format!(
            "setup '{}' post profile '{}' != expected '{expected_post}'",
            setup.id, setup.post_profile
        )));
    }
    Ok(())
}

/// Verifies `project.display_units == expected`.
pub fn verify_display_units(
    project: &ProjectDocument,
    expected: DisplayUnit,
) -> Result<(), StepError> {
    if project.display_units != expected {
        return Err(StepError::Assertion(format!(
            "expected display units {:?}, found {:?}",
            expected, project.display_units
        )));
    }
    Ok(())
}

/// Verifies the parametric rectangle expression in `project.sketches[sketch_idx]` evaluated under
/// inch display units (`"2"` -> `50.8 mm`, `"1"` -> `25.4 mm`) and produced a matching region.
pub fn verify_parametric_sketch_evaluated_in_inches(
    project: &ProjectDocument,
    sketch_idx: usize,
) -> Result<(), StepError> {
    let sk = project
        .sketches
        .get(sketch_idx)
        .ok_or_else(|| StepError::Assertion(format!("missing sketch #{sketch_idx}")))?;
    let ent = sk
        .entities
        .first()
        .ok_or_else(|| StepError::Assertion("parametric sketch has 0 entities".to_string()))?;
    let SketchEntity::Rectangle { width, height, .. } = &ent.entity else {
        return Err(StepError::Assertion(
            "expected parametric Rectangle entity".to_string(),
        ));
    };
    let eval_ctx = EvalContext::new(DisplayUnit::Inch);
    let expected_w = width
        .expr
        .as_deref()
        .and_then(|ex| chip_math::evaluate_length_mm(ex, &eval_ctx).ok())
        .unwrap_or(50.8);
    let expected_h = height
        .expr
        .as_deref()
        .and_then(|ex| chip_math::evaluate_length_mm(ex, &eval_ctx).ok())
        .unwrap_or(25.4);
    if (width.value_mm - expected_w).abs() > 0.05 || (height.value_mm - expected_h).abs() > 0.05 {
        return Err(StepError::Assertion(format!(
            "parametric sketch dimensions ({:.3} x {:.3} mm) did not re-evaluate under Inch ({:.3} x {:.3} mm)",
            width.value_mm, height.value_mm, expected_w, expected_h
        )));
    }
    if sk.regions.is_empty() {
        return Err(StepError::Assertion(
            "parametric sketch has 0 evaluated closed regions".to_string(),
        ));
    }
    Ok(())
}

/// Verifies `project.workpiece_material` matches `expected_material_id`.
pub fn verify_workpiece_material(
    project: &ProjectDocument,
    expected_material_id: &str,
) -> Result<(), StepError> {
    let actual = project
        .workpiece_material
        .as_ref()
        .map(|m| m.material_id.as_str())
        .unwrap_or("");
    if !actual.eq_ignore_ascii_case(expected_material_id) {
        return Err(StepError::Assertion(format!(
            "expected workpiece material '{expected_material_id}', found '{actual}'"
        )));
    }
    Ok(())
}

fn preset_matches_material(
    project: &ProjectDocument,
    tool_id: Option<&ToolId>,
    preset_id: Option<&str>,
    material_id: &str,
) -> bool {
    let Some(pid) = preset_id else {
        return false;
    };
    if pid == chip_tools::AUTO_MATERIAL_PRESET_ID {
        return project
            .workpiece_material
            .as_ref()
            .is_some_and(|m| m.material_id.eq_ignore_ascii_case(material_id));
    }
    let Some(tid) = tool_id else {
        return false;
    };
    let Some(tool) = project.tool(tid) else {
        return false;
    };
    tool.presets.iter().any(|p| {
        p.id == pid
            && (p
                .material_id
                .as_deref()
                .is_some_and(|m| m.eq_ignore_ascii_case(material_id))
                || p.material.to_ascii_lowercase().contains("6061")
                || p.id.to_ascii_lowercase().contains("6061"))
    })
}

/// Verifies the roughing 2D pocket operation in `setup_idx` uses a preset matching `material_id`.
pub fn verify_roughing_pocket_uses_material_preset(
    project: &ProjectDocument,
    setup_idx: usize,
    material_id: &str,
) -> Result<(), StepError> {
    let setup = project
        .setups
        .get(setup_idx)
        .ok_or_else(|| StepError::Assertion(format!("missing setup #{setup_idx}")))?;
    let op = setup
        .operations
        .iter()
        .find(|o| {
            o.kind == OperationKind::Pocket2D
                && !matches!(
                    o.passes.rest_machining.mode,
                    RestMachiningMode::FromPrecedingOperations { .. }
                )
        })
        .ok_or_else(|| StepError::Assertion("roughing pocket operation not found".to_string()))?;
    if !preset_matches_material(
        project,
        op.tool_id.as_ref(),
        op.preset_id.as_deref(),
        material_id,
    ) {
        return Err(StepError::Assertion(format!(
            "roughing pocket '{}' preset {:?} (tool {:?}) does not match material '{material_id}'",
            op.id, op.preset_id, op.tool_id
        )));
    }
    Ok(())
}

/// Verifies the V-Carve clearing cutter preset in `setup_idx` matches `material_id`.
pub fn verify_vcarve_clearing_uses_material_preset(
    project: &ProjectDocument,
    setup_idx: usize,
    material_id: &str,
) -> Result<(), StepError> {
    let setup = project
        .setups
        .get(setup_idx)
        .ok_or_else(|| StepError::Assertion(format!("missing setup #{setup_idx}")))?;
    let op = setup
        .operations
        .iter()
        .find(|o| o.kind == OperationKind::VCarve)
        .ok_or_else(|| StepError::Assertion("V-Carve operation not found".to_string()))?;
    let Some(StrategyParams::VCarve(vp)) = &op.strategy else {
        return Err(StepError::Assertion(
            "V-Carve operation missing VCarveParams".to_string(),
        ));
    };
    if !preset_matches_material(
        project,
        vp.clearing_tool_id.as_ref(),
        vp.clearing_preset_id.as_deref(),
        material_id,
    ) {
        return Err(StepError::Assertion(format!(
            "V-Carve '{}' clearing preset {:?} (tool {:?}) does not match material '{material_id}'",
            op.id, vp.clearing_preset_id, vp.clearing_tool_id
        )));
    }
    Ok(())
}

/// Verifies roughing pocket primary cutter and V-Carve clearing cutter belong to `target_machine_id`.
pub fn verify_ops_reference_target_machine_cutters(
    project: &ProjectDocument,
    setup_idx: usize,
    target_machine_id: &str,
) -> Result<(), StepError> {
    let machine = resolve_machine_definition_in(target_machine_id, None, None)
        .map_err(|e| StepError::Assertion(format!("resolve machine '{target_machine_id}': {e}")))?;
    let target_ids: std::collections::HashSet<&str> =
        machine.tools.iter().map(|t| t.id.0.as_str()).collect();
    let setup = project
        .setups
        .get(setup_idx)
        .ok_or_else(|| StepError::Assertion(format!("missing setup #{setup_idx}")))?;
    let rough = setup
        .operations
        .iter()
        .find(|o| {
            o.kind == OperationKind::Pocket2D
                && !matches!(
                    o.passes.rest_machining.mode,
                    RestMachiningMode::FromPrecedingOperations { .. }
                )
        })
        .ok_or_else(|| StepError::Assertion("roughing pocket not found".to_string()))?;
    let rough_tid = rough.tool_id.as_ref().map(|t| t.0.as_str()).unwrap_or("");
    if !target_ids.contains(rough_tid) {
        return Err(StepError::Assertion(format!(
            "roughing pocket cutter '{rough_tid}' is not in target machine '{target_machine_id}' tool set"
        )));
    }
    let vcarve = setup
        .operations
        .iter()
        .find(|o| o.kind == OperationKind::VCarve)
        .ok_or_else(|| StepError::Assertion("V-Carve op not found".to_string()))?;
    let clearing_tid = vcarve
        .clearing_tool_id()
        .map(|t| t.0.as_str())
        .unwrap_or("");
    if !target_ids.contains(clearing_tid) {
        return Err(StepError::Assertion(format!(
            "V-Carve clearing cutter '{clearing_tid}' is not in target machine '{target_machine_id}' tool set"
        )));
    }
    Ok(())
}

/// Verifies `tool_id` is absent from `project.tools`.
pub fn verify_tool_absent_from_project(
    project: &ProjectDocument,
    tool_id: &str,
) -> Result<(), StepError> {
    if project.tools.iter().any(|t| t.id.0 == tool_id) {
        return Err(StepError::Assertion(format!(
            "expected tool '{tool_id}' to be removed from project tool library, but it is still present"
        )));
    }
    Ok(())
}

/// Verifies an invalid project property or machine swap fault was rejected with a matching reason.
pub fn verify_project_property_fault_rejected(
    obs: &P57ProjectPropertyFaultObs,
    expected: ProjectPropertyFault,
) -> Result<(), StepError> {
    if obs.fault != expected {
        return Err(StepError::Assertion(format!(
            "recorded fault {:?} != expected {expected:?}",
            obs.fault
        )));
    }
    if !obs.rejected {
        return Err(StepError::Assertion(format!(
            "invalid {expected:?} request was NOT rejected: {}",
            obs.error_message
        )));
    }
    let lower = obs.error_message.to_ascii_lowercase();
    let ok = match expected {
        ProjectPropertyFault::BlankProjectName => {
            lower.contains("empty") || lower.contains("blank") || lower.contains("name")
        }
        ProjectPropertyFault::UnknownMachineProfile => {
            lower.contains("machine") || lower.contains("not found") || lower.contains("unknown")
        }
        ProjectPropertyFault::UnknownDisplayUnit => {
            lower.contains("unit") || lower.contains("furlongs") || lower.contains("invalid")
        }
        ProjectPropertyFault::InvalidSwapTargetMachine => {
            lower.contains("machine") || lower.contains("not found") || lower.contains("unknown")
        }
        ProjectPropertyFault::UnknownSwapReplacementCutter => {
            lower.contains("tool")
                || lower.contains("cutter")
                || lower.contains("not found")
                || lower.contains("replacement")
        }
    };
    if !ok {
        return Err(StepError::Assertion(format!(
            "rejection message '{}' did not match expected fault {expected:?}",
            obs.error_message
        )));
    }
    Ok(())
}

/// Verifies `obs.before == obs.after` after a rejected project property / machine swap fault.
pub fn verify_project_props_unchanged(obs: &P57ProjectPropertyFaultObs) -> Result<(), StepError> {
    if obs.before != obs.after {
        return Err(StepError::Assertion(format!(
            "project properties mutated after rejected {:?} fault: before={:?}, after={:?}",
            obs.fault, obs.before, obs.after
        )));
    }
    Ok(())
}

/// Verifies `project.setups[setup_idx].operations[op_idx].tool_id == Some(expected_tool_id)`.
pub fn verify_op_tool_id(
    project: &ProjectDocument,
    setup_idx: usize,
    op_idx: usize,
    expected_tool_id: &str,
) -> Result<(), StepError> {
    let op = project
        .setups
        .get(setup_idx)
        .and_then(|s| s.operations.get(op_idx))
        .ok_or_else(|| StepError::Assertion(format!("missing op ({setup_idx}, {op_idx})")))?;
    let actual = op.tool_id.as_ref().map(|t| t.0.as_str()).unwrap_or("");
    if actual != expected_tool_id {
        return Err(StepError::Assertion(format!(
            "op '{}' tool_id '{actual}' != expected '{expected_tool_id}'",
            op.id
        )));
    }
    Ok(())
}

/// Verifies `project.setups[setup_idx].operations[op_idx].runtime_status == OperationStatus::Dirty`.
pub fn verify_op_dirty(
    project: &ProjectDocument,
    setup_idx: usize,
    op_idx: usize,
    label: &str,
) -> Result<(), StepError> {
    let op = project
        .setups
        .get(setup_idx)
        .and_then(|s| s.operations.get(op_idx))
        .ok_or_else(|| {
            StepError::Assertion(format!("missing {label} op ({setup_idx}, {op_idx})"))
        })?;
    if !matches!(op.runtime_status, OperationStatus::Dirty) {
        return Err(StepError::Assertion(format!(
            "{label} operation '{}' expected Dirty (out of date), found {:?}",
            op.id, op.runtime_status
        )));
    }
    Ok(())
}
