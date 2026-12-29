//! `InProcessDriver` implementations for Project Properties, Material Presets, Machine Swap,
//! Embedded Project Tool Library, 2D Sketches, Typography, Vector Import, Layer Transforms, and
//! interactive Undo — routed strictly through `ProjectSession::execute_with_context`.

use std::{collections::BTreeMap, sync::Arc};

use chip_cad::{CadDocument, FaceId};
use chip_cam::cad_binding_to_sketch_face;
use chip_machines::{MachineDefinition, resolve_machine_definition_in};
use chip_math::ParamLength;
use chip_project::{
    CommandError, CommandOutcome, ProjectCommand, ProjectDocument, ProjectSession, QueryContext,
    SketchEntityInsert, SwapToolChoice, compute_sha256_hex,
};
use chip_sketch::{
    CustomFontMap, DxfImportOptions, FaceSketchOriginMode, SketchAnchor, SketchEntity,
    SketchEntityEntry, SketchFontSource, SketchLayer, SketchTextSpec, SketchTransform2D,
    SketchTransformAnchor, VectorImportUnits, import_dxf_bytes,
};
use chip_tools::{
    CutterGeometry, CuttingPreset, ProjectMaterialSelection, SurfaceSpeedPresetSpec, Tool, ToolId,
    ToolLibrary, default_starter_tool_library, resolve_workpiece_material,
};

use super::InProcessDriver;
use crate::{
    driver::{
        load_part_cads_from_files,
        project_tools_sketch_commands_types::{
            P57ProjectPropertyFaultObs, P57ProjectPropsSnapshot, P57SketchFaultObs,
            P57ToolLibraryFaultObs, ProjectToolsSketchCommandOutcome,
            ProjectToolsSketchCommandRequest,
        },
    },
    registry::StepError,
    steps::params::{ProjectPropertyFault, SketchAuthoringFault, ToolLibraryFault},
};

/// Resolves a built-in machine definition by ID.
pub(crate) fn resolve_builtin_machine(machine_id: &str) -> Result<MachineDefinition, StepError> {
    resolve_machine_definition_in(machine_id, None, None)
        .map_err(|e| StepError::Execution(format!("resolve machine '{machine_id}': {e}")))
}

/// Builds a valid flat-endmill [`Tool`] for D7 `AddProjectTool` parity tests.
pub(crate) fn build_p57_flat_endmill(project: &ProjectDocument, diameter_mm: f64) -> Tool {
    let next_num = project
        .tools
        .iter()
        .map(|t| t.tool_number)
        .max()
        .unwrap_or(0)
        + 1;
    let id = format!("p57_flat_t{next_num:02}");
    let flute_len = (diameter_mm * 3.0).max(10.0);
    Tool {
        id: ToolId(id),
        tool_number: next_num,
        length_offset_number: next_num,
        diameter_offset_number: next_num,
        name: format!("{diameter_mm:.2}mm Flat Endmill"),
        vendor: None,
        product_id: None,
        native_unit: chip_math::DisplayUnit::Millimeter,
        spindle_direction: chip_tools::SpindleDirection::Cw,
        default_coolant: chip_tools::CoolantMode::Flood,
        geometry: CutterGeometry::FlatEndmill {
            diameter_mm,
            flute_length_mm: flute_len,
            overall_length_mm: (flute_len * 2.5).max(50.0),
            shank_diameter_mm: diameter_mm,
            flutes: 3,
        },
        stickout_length_mm: flute_len + 4.0,
        presets: Vec::new(),
    }
}

/// Builds a validated [`CuttingPreset`] matching `rpm` and `feed_mm_min` on `tool`.
pub(crate) fn build_p57_cutting_preset(
    tool: &Tool,
    preset_id: &str,
    material_id: &str,
    rpm: f64,
    feed_mm_min: f64,
) -> CuttingPreset {
    let dia = tool.geometry.cutting_diameter_mm().max(1.0);
    let flutes = tool.geometry.flutes().max(1);
    let vc_m_min = (std::f64::consts::PI * dia * rpm) / 1000.0;
    let chipload = feed_mm_min / (rpm * f64::from(flutes));
    let mat_sel = ProjectMaterialSelection::builtin(material_id);
    let mat_label = resolve_workpiece_material(Some(&mat_sel)).name.to_string();
    let mut preset = CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
        id: preset_id,
        name: &format!("{mat_label} Preset"),
        material: &mat_label,
        diameter_mm: dia,
        flutes,
        surface_speed_m_min: vc_m_min,
        chipload_mm_tooth: chipload,
        default_stepdown_mm: (dia * 0.5).clamp(0.5, 4.0),
        default_stepover_mm: (dia * 0.4).clamp(0.5, 4.0),
        coolant_override: None,
    });
    preset.material_id = Some(material_id.to_string());
    preset.spindle_rpm = rpm;
    preset.cutting_feed_mm_min = feed_mm_min;
    preset
}

/// Builds the [`ProjectCommand::SwapProjectMachine`] payload for swapping `project` to
/// `target_machine_id` using the canonical tool swap planner.
pub(crate) fn build_p57_swap_machine_cmd(
    project: &ProjectDocument,
    target_machine_id: &str,
    sync_setups: bool,
    prune_unused: bool,
) -> Result<ProjectCommand, StepError> {
    let target_machine = resolve_builtin_machine(target_machine_id)?;
    let plan = project.plan_machine_tool_swap(&target_machine);
    let choices: BTreeMap<ToolId, SwapToolChoice> = plan
        .entries
        .into_iter()
        .map(|e| (e.current_tool.id, SwapToolChoice::from(e.suggested)))
        .collect();
    Ok(ProjectCommand::SwapProjectMachine {
        target_machine_id: target_machine.id.clone(),
        target_machine_definition: Some(Box::new(target_machine)),
        sync_setups,
        choices,
        prune_unused,
        undo_label: Some("Swap Target Machine".to_string()),
    })
}

/// Builds the invalid single-fault D7 project property or machine swap command.
pub(crate) fn build_p57_project_property_fault_cmd(
    project: &ProjectDocument,
    fault: ProjectPropertyFault,
) -> Result<ProjectCommand, String> {
    match fault {
        ProjectPropertyFault::BlankProjectName => Ok(ProjectCommand::UpdateProjectProperties {
            name: Some("   ".to_string()),
            display_units: None,
            workpiece_material: None,
            machine_id: None,
            machine_definition: None,
            sync_setups: false,
            apply_matching_presets: false,
            undo_label: None,
            undo_coalesce_key: None,
        }),
        ProjectPropertyFault::UnknownMachineProfile => {
            Ok(ProjectCommand::UpdateProjectProperties {
                name: None,
                display_units: None,
                workpiece_material: None,
                machine_id: Some("nonexistent_machine_profile_p57".to_string()),
                machine_definition: None,
                sync_setups: false,
                apply_matching_presets: false,
                undo_label: None,
                undo_coalesce_key: None,
            })
        }
        ProjectPropertyFault::UnknownDisplayUnit => {
            let bad_payload = serde_json::json!({
                "cmd": "update_project_properties",
                "display_units": "furlongs"
            });
            serde_json::from_value::<ProjectCommand>(bad_payload)
                .map_err(|e| format!("unknown display unit 'furlongs': {e}"))
        }
        ProjectPropertyFault::InvalidSwapTargetMachine => Ok(ProjectCommand::SwapProjectMachine {
            target_machine_id: "nonexistent_swap_machine_p57".to_string(),
            target_machine_definition: None,
            sync_setups: true,
            choices: BTreeMap::new(),
            prune_unused: false,
            undo_label: None,
        }),
        ProjectPropertyFault::UnknownSwapReplacementCutter => {
            let src_tid = project
                .tools
                .first()
                .map(|t| t.id.clone())
                .unwrap_or_else(|| ToolId("flat_6mm".to_string()));
            let mut choices = BTreeMap::new();
            choices.insert(
                src_tid,
                SwapToolChoice::ReplaceWithId {
                    replacement_tool_id: ToolId("nonexistent_swap_cutter_p57".to_string()),
                },
            );
            Ok(ProjectCommand::SwapProjectMachine {
                target_machine_id: chip_machines::CARVERA_MACHINE_ID.to_string(),
                target_machine_definition: None,
                sync_setups: true,
                choices,
                prune_unused: false,
                undo_label: None,
            })
        }
    }
}

/// Builds the invalid single-fault D7 project tool library command.
pub(crate) fn build_p57_tool_fault_cmd(
    project: &ProjectDocument,
    primary_tool_id: &str,
    clearing_tool_id: &str,
    fault: ToolLibraryFault,
) -> ProjectCommand {
    match fault {
        ToolLibraryFault::DuplicateCutterId => {
            let mut dup = build_p57_flat_endmill(project, 6.0);
            dup.id = ToolId(primary_tool_id.to_string());
            ProjectCommand::AddProjectTool {
                tool: Box::new(dup),
                undo_label: None,
            }
        }
        ToolLibraryFault::InvalidCutterGeometry => {
            let mut bad = build_p57_flat_endmill(project, 6.0);
            bad.id = ToolId("p57_invalid_geom_tool".to_string());
            if let CutterGeometry::FlatEndmill {
                ref mut diameter_mm,
                ..
            } = bad.geometry
            {
                *diameter_mm = 0.0;
            }
            ProjectCommand::AddProjectTool {
                tool: Box::new(bad),
                undo_label: None,
            }
        }
        ToolLibraryFault::ReferencedPrimaryCutterWithoutForce => {
            ProjectCommand::RemoveProjectTool {
                tool_id: ToolId(primary_tool_id.to_string()),
                force: false,
            }
        }
        ToolLibraryFault::ReferencedVCarveClearingCutterWithoutForce => {
            ProjectCommand::RemoveProjectTool {
                tool_id: ToolId(clearing_tool_id.to_string()),
                force: false,
            }
        }
        ToolLibraryFault::UnknownCutterId => ProjectCommand::RemoveProjectTool {
            tool_id: ToolId("nonexistent_cutter_p57".to_string()),
            force: false,
        },
    }
}

/// Builds the invalid single-fault D6 2D sketch authoring command.
pub(crate) fn build_p57_sketch_fault_cmd(
    project: &ProjectDocument,
    sketch_idx: usize,
    existing_entity_id: &str,
    fault: SketchAuthoringFault,
) -> ProjectCommand {
    let setup_id = project
        .setups
        .first()
        .map_or_else(|| "setup_1".to_string(), |s| s.id.clone());
    match fault {
        SketchAuthoringFault::BlankSketchName => ProjectCommand::AddSketch {
            sketch: Box::new(SketchLayer::new(String::new(), "   ", setup_id)),
            initial_transform: None,
            undo_label: None,
        },
        SketchAuthoringFault::DuplicateEntityId => ProjectCommand::AddSketchEntity {
            sketch_idx,
            entity: SketchEntityInsert::Entry {
                entry: Box::new(SketchEntityEntry {
                    id: existing_entity_id.to_string(),
                    name: "Duplicate Circle".to_string(),
                    sub_layer: None,
                    is_construction: false,
                    entity: SketchEntity::Circle {
                        center_x: ParamLength::from_mm(0.0),
                        center_y: ParamLength::from_mm(0.0),
                        center_xy: None,
                        diameter: ParamLength::from_mm(10.0),
                    },
                }),
            },
            undo_label: None,
        },
        SketchAuthoringFault::NonFiniteMoveOffset => ProjectCommand::MoveSketchEntity {
            sketch_idx,
            entity_idx: 0,
            dx: f64::NAN,
            dy: 0.0,
            undo_label: None,
            undo_coalesce_key: None,
        },
        SketchAuthoringFault::ZeroLayerScaleFactor => ProjectCommand::TransformSketchLayer {
            sketch_idx,
            transform: SketchTransform2D {
                scale_xy: (0.0, 0.0),
                fit_width_mm: None,
                fit_height_mm: None,
                rotation_deg: 0.0,
                translate_mm: (0.0, 0.0),
                center_at_origin: false,
                anchor: SketchTransformAnchor::GroupCenter,
            },
            undo_label: None,
        },
        SketchAuthoringFault::OutOfRangeSketchIndex => ProjectCommand::RebuildSketches {
            sketch_idx: Some(project.sketches.len().saturating_add(5)),
            undo_label: None,
        },
    }
}

/// Builds a `SketchAnchor::PlanarFace` anchored to `target_face_id` on `cad_doc`.
pub(crate) fn build_planar_face_anchor(
    setup_id: &str,
    cad_doc: &CadDocument,
    target_face_id: u32,
) -> Result<SketchAnchor, StepError> {
    let binding = cad_doc.bind_face(FaceId(target_face_id)).ok_or_else(|| {
        StepError::Execution(format!("planar face #{target_face_id} not found in CAD"))
    })?;
    Ok(SketchAnchor::PlanarFace {
        setup_id: setup_id.to_string(),
        face_binding: cad_binding_to_sketch_face(&binding),
        origin_mode: FaceSketchOriginMode::FaceCentroid,
        x_axis_clock_deg: 0.0,
        z_offset: ParamLength::from_mm(0.0),
    })
}

/// Imports DXF bytes into a fresh `SketchLayer` and returns an `AddSketch` command with initial scale.
pub(crate) fn build_scaled_dxf_add_sketch_cmd(
    setup_id: &str,
    dxf_bytes: &[u8],
    scale_factor: f64,
) -> Result<ProjectCommand, StepError> {
    let rep = import_dxf_bytes(
        dxf_bytes,
        &DxfImportOptions {
            sketch_id: String::new(),
            setup_id: setup_id.to_string(),
            units: VectorImportUnits::Millimeters,
            ..DxfImportOptions::default()
        },
    )
    .map_err(|e| StepError::Execution(format!("import DXF bytes: {e}")))?;
    let mut sketch = rep.sketch;
    sketch.id.clear();
    if sketch.name.trim().is_empty() {
        sketch.name = "Imported 2D Vector".to_string();
    }
    let transform = SketchTransform2D {
        scale_xy: (scale_factor, scale_factor),
        fit_width_mm: None,
        fit_height_mm: None,
        rotation_deg: 0.0,
        translate_mm: (0.0, 0.0),
        center_at_origin: false,
        anchor: SketchTransformAnchor::GroupCenter,
    };
    Ok(ProjectCommand::AddSketch {
        sketch: Box::new(sketch),
        initial_transform: Some(transform),
        undo_label: Some("Import 2D Vector".to_string()),
    })
}

/// Builds a custom-font outline text [`SketchEntityEntry`] referencing `font_path`.
pub(crate) fn build_custom_font_text_entry(
    font_path: String,
    font_bytes: &[u8],
    cap_height_mm: f64,
) -> SketchEntityEntry {
    let sha256 = compute_sha256_hex(font_bytes);
    let spec = SketchTextSpec {
        content: "CAM".to_string(),
        font: SketchFontSource::CustomFile {
            path: font_path,
            sha256,
            face_index: 0,
        },
        cap_height: ParamLength::from_mm(cap_height_mm),
        x: ParamLength::from_mm(0.0),
        y: ParamLength::from_mm(0.0),
        ..SketchTextSpec::default()
    };
    SketchEntityEntry {
        id: String::new(),
        name: "Custom Font Text".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Text(spec),
    }
}

impl InProcessDriver {
    fn execute_p57_session_cmd(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        cad_doc: Option<&CadDocument>,
        extra_fonts: Option<&CustomFontMap>,
        extra_tools: Option<&ToolLibrary>,
        cmd: ProjectCommand,
    ) -> Result<CommandOutcome, CommandError> {
        let part_cads = if !model_files.is_empty() {
            load_part_cads_from_files(project, model_files).unwrap_or_default()
        } else {
            BTreeMap::new()
        };
        let default_lib = default_starter_tool_library();
        let tool_lib = extra_tools.unwrap_or(&default_lib);
        let mut custom_fonts = project.load_custom_fonts(None);
        if let Some(extra) = extra_fonts {
            for (k, v) in extra {
                custom_fonts.insert(k.clone(), Arc::clone(v));
            }
        }
        let mut qctx = QueryContext::empty()
            .with_cad_docs(&part_cads)
            .with_tool_library(tool_lib);
        if let Some(primary) = cad_doc {
            qctx = qctx.with_primary_cad(primary);
        }
        if !custom_fonts.is_empty() {
            qctx = qctx.with_custom_fonts(&custom_fonts);
        }

        let session = self
            .p57_session
            .get_or_insert_with(|| ProjectSession::new(project.clone()));
        let res = session.execute_with_context(cmd, &qctx);
        *project = session.doc().clone();
        res
    }

    pub(super) fn p57_execute_impl(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        cad_doc: Option<&CadDocument>,
        req: ProjectToolsSketchCommandRequest,
    ) -> Result<ProjectToolsSketchCommandOutcome, StepError> {
        match req {
            ProjectToolsSketchCommandRequest::Undo => {
                let session = self.p57_session.as_mut().ok_or_else(|| {
                    StepError::MissingState("p57_session for InProcess Undo".to_string())
                })?;
                let label = session.undo();
                *project = session.doc().clone();
                Ok(ProjectToolsSketchCommandOutcome::Undone { label })
            }
            ProjectToolsSketchCommandRequest::UpdateProjectProperties {
                machine_id,
                sync_setups,
                display_units,
            } => {
                let machine_definition = machine_id
                    .as_deref()
                    .map(resolve_builtin_machine)
                    .transpose()?
                    .map(Box::new);
                let cmd = ProjectCommand::UpdateProjectProperties {
                    name: None,
                    display_units,
                    workpiece_material: None,
                    machine_id,
                    machine_definition,
                    sync_setups,
                    apply_matching_presets: false,
                    undo_label: Some("Update Project Properties".to_string()),
                    undo_coalesce_key: None,
                };
                self.execute_p57_session_cmd(project, model_files, cad_doc, None, None, cmd)
                    .map_err(|e| StepError::Execution(format!("UpdateProjectProperties: {e}")))?;
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::SwitchWorkpieceMaterialAndApplyPresets {
                material_id,
            } => {
                let cmd = ProjectCommand::ApplyMatchingMaterialPresets {
                    workpiece_material: Some(ProjectMaterialSelection::builtin(&material_id)),
                    undo_label: Some("Apply Matching Material Presets".to_string()),
                };
                self.execute_p57_session_cmd(project, model_files, cad_doc, None, None, cmd)
                    .map_err(|e| {
                        StepError::Execution(format!("ApplyMatchingMaterialPresets: {e}"))
                    })?;
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::SwapProjectMachine {
                target_machine_id,
                sync_setups,
                prune_unused,
            } => {
                let cmd = build_p57_swap_machine_cmd(
                    project,
                    &target_machine_id,
                    sync_setups,
                    prune_unused,
                )?;
                self.execute_p57_session_cmd(project, model_files, cad_doc, None, None, cmd)
                    .map_err(|e| StepError::Execution(format!("SwapProjectMachine: {e}")))?;
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::SubmitInvalidProjectPropertyFault { fault } => {
                let before = P57ProjectPropsSnapshot::from_project(project);
                let (rejected, error_message) =
                    match build_p57_project_property_fault_cmd(project, fault) {
                        Err(msg) => (true, msg),
                        Ok(cmd) => match self.execute_p57_session_cmd(
                            project,
                            model_files,
                            cad_doc,
                            None,
                            None,
                            cmd,
                        ) {
                            Ok(out) => (false, format!("unexpectedly succeeded: {out:?}")),
                            Err(err) => (true, err.to_string()),
                        },
                    };
                let after = P57ProjectPropsSnapshot::from_project(project);
                Ok(ProjectToolsSketchCommandOutcome::ProjectPropertyFault(
                    Box::new(P57ProjectPropertyFaultObs {
                        fault,
                        rejected,
                        error_message,
                        before,
                        after,
                    }),
                ))
            }
            ProjectToolsSketchCommandRequest::AddProjectFlatEndmill { diameter_mm } => {
                let tool = build_p57_flat_endmill(project, diameter_mm);
                let out = self
                    .execute_p57_session_cmd(
                        project,
                        model_files,
                        cad_doc,
                        None,
                        None,
                        ProjectCommand::AddProjectTool {
                            tool: Box::new(tool),
                            undo_label: Some("Add Project Tool".to_string()),
                        },
                    )
                    .map_err(|e| StepError::Execution(format!("AddProjectTool: {e}")))?;
                let CommandOutcome::ProjectToolAdded { tool_id, .. } = out else {
                    return Err(StepError::Execution(format!(
                        "unexpected AddProjectTool outcome: {out:?}"
                    )));
                };
                Ok(ProjectToolsSketchCommandOutcome::ToolAdded { tool_id: tool_id.0 })
            }
            ProjectToolsSketchCommandRequest::UpdateProjectToolDiameter {
                tool_id,
                diameter_mm,
            } => {
                let tid = ToolId(tool_id.clone());
                let mut updated = project
                    .tool(&tid)
                    .cloned()
                    .ok_or_else(|| StepError::MissingState(format!("project tool '{tool_id}'")))?;
                if let CutterGeometry::FlatEndmill {
                    diameter_mm: ref mut d,
                    ref mut shank_diameter_mm,
                    ..
                } = updated.geometry
                {
                    *d = diameter_mm;
                    *shank_diameter_mm = diameter_mm;
                }
                self.execute_p57_session_cmd(
                    project,
                    model_files,
                    cad_doc,
                    None,
                    None,
                    ProjectCommand::UpdateProjectTool {
                        tool_id: tid,
                        tool: Box::new(updated),
                        undo_label: Some("Update Project Tool".to_string()),
                        undo_coalesce_key: None,
                    },
                )
                .map_err(|e| StepError::Execution(format!("UpdateProjectTool: {e}")))?;
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::SyncProjectToolsFromGlobal {
                global_tool,
                overwrite_existing,
            } => {
                let mut lib = default_starter_tool_library();
                lib.tools.retain(|t| t.id != global_tool.id);
                lib.tools.push((*global_tool).clone());
                self.execute_p57_session_cmd(
                    project,
                    model_files,
                    cad_doc,
                    None,
                    Some(&lib),
                    ProjectCommand::SyncProjectTools {
                        tools: vec![*global_tool],
                        overwrite_existing,
                        prune_unused: false,
                        undo_label: Some("Sync Project Tools".to_string()),
                    },
                )
                .map_err(|e| StepError::Execution(format!("SyncProjectTools: {e}")))?;
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::ForceRemoveProjectTool { tool_id } => {
                self.execute_p57_session_cmd(
                    project,
                    model_files,
                    cad_doc,
                    None,
                    None,
                    ProjectCommand::RemoveProjectTool {
                        tool_id: ToolId(tool_id),
                        force: true,
                    },
                )
                .map_err(|e| StepError::Execution(format!("RemoveProjectTool(force): {e}")))?;
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::PruneUnusedProjectTools => {
                self.execute_p57_session_cmd(
                    project,
                    model_files,
                    cad_doc,
                    None,
                    None,
                    ProjectCommand::PruneUnusedProjectTools {
                        undo_label: Some("Prune Unused Tools".to_string()),
                    },
                )
                .map_err(|e| StepError::Execution(format!("PruneUnusedProjectTools: {e}")))?;
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::UpsertProjectToolPreset {
                tool_id,
                preset_id,
                material_id,
                rpm,
                feed_mm_min,
            } => {
                let tid = ToolId(tool_id.clone());
                let tool = project
                    .tool(&tid)
                    .ok_or_else(|| StepError::MissingState(format!("project tool '{tool_id}'")))?;
                let preset =
                    build_p57_cutting_preset(tool, &preset_id, &material_id, rpm, feed_mm_min);
                self.execute_p57_session_cmd(
                    project,
                    model_files,
                    cad_doc,
                    None,
                    None,
                    ProjectCommand::UpsertProjectToolPreset {
                        tool_id: tid,
                        preset: Box::new(preset),
                        undo_label: Some("Upsert Cutting Preset".to_string()),
                    },
                )
                .map_err(|e| StepError::Execution(format!("UpsertProjectToolPreset: {e}")))?;
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::SubmitInvalidToolLibraryFault {
                primary_tool_id,
                clearing_tool_id,
                fault,
            } => {
                let before_tools = project.tools.clone();
                let cmd =
                    build_p57_tool_fault_cmd(project, &primary_tool_id, &clearing_tool_id, fault);
                let (rejected, error_message) = match self.execute_p57_session_cmd(
                    project,
                    model_files,
                    cad_doc,
                    None,
                    None,
                    cmd,
                ) {
                    Ok(out) => (false, format!("unexpectedly succeeded: {out:?}")),
                    Err(err) => (true, err.to_string()),
                };
                let after_tools = project.tools.clone();
                Ok(ProjectToolsSketchCommandOutcome::ToolLibraryFault(
                    P57ToolLibraryFaultObs {
                        fault,
                        rejected,
                        error_message,
                        before_tools,
                        after_tools,
                    },
                ))
            }
            ProjectToolsSketchCommandRequest::AddEmptySketch { setup_id, name } => {
                let out = self
                    .execute_p57_session_cmd(
                        project,
                        model_files,
                        cad_doc,
                        None,
                        None,
                        ProjectCommand::AddSketch {
                            sketch: Box::new(SketchLayer::new(String::new(), name, setup_id)),
                            initial_transform: None,
                            undo_label: Some("Add Sketch".to_string()),
                        },
                    )
                    .map_err(|e| StepError::Execution(format!("AddSketch: {e}")))?;
                let CommandOutcome::SketchAdded {
                    sketch_idx,
                    sketch_id,
                    ..
                } = out
                else {
                    return Err(StepError::Execution(format!(
                        "unexpected AddSketch outcome: {out:?}"
                    )));
                };
                Ok(ProjectToolsSketchCommandOutcome::SketchAdded {
                    sketch_idx,
                    sketch_id,
                })
            }
            ProjectToolsSketchCommandRequest::Import2dVectorScaled {
                setup_id,
                dxf_bytes,
                scale_factor,
            } => {
                let cmd = build_scaled_dxf_add_sketch_cmd(&setup_id, &dxf_bytes, scale_factor)?;
                let out = self
                    .execute_p57_session_cmd(project, model_files, cad_doc, None, None, cmd)
                    .map_err(|e| StepError::Execution(format!("AddSketch(import2d): {e}")))?;
                let CommandOutcome::SketchAdded {
                    sketch_idx,
                    sketch_id,
                    ..
                } = out
                else {
                    return Err(StepError::Execution(format!(
                        "unexpected AddSketch(import2d) outcome: {out:?}"
                    )));
                };
                Ok(ProjectToolsSketchCommandOutcome::SketchAdded {
                    sketch_idx,
                    sketch_id,
                })
            }
            ProjectToolsSketchCommandRequest::AddCustomFontText {
                sketch_idx,
                font_file_name,
                font_bytes,
                cap_height_mm,
            } => {
                let sha256 = compute_sha256_hex(&font_bytes);
                let mut fonts = CustomFontMap::new();
                let arc_bytes = Arc::new(font_bytes.clone());
                fonts.insert(font_file_name.clone(), Arc::clone(&arc_bytes));
                fonts.insert(sha256, arc_bytes);
                let entry =
                    build_custom_font_text_entry(font_file_name, &font_bytes, cap_height_mm);
                self.execute_p57_session_cmd(
                    project,
                    model_files,
                    cad_doc,
                    Some(&fonts),
                    None,
                    ProjectCommand::AddSketchEntity {
                        sketch_idx,
                        entity: SketchEntityInsert::Entry {
                            entry: Box::new(entry),
                        },
                        undo_label: Some("Add Custom Font Text".to_string()),
                    },
                )
                .map_err(|e| StepError::Execution(format!("AddSketchEntity(text): {e}")))?;
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::MoveSketchCircle {
                sketch_idx,
                entity_idx,
                dx_mm,
                dy_mm,
            } => {
                self.execute_p57_session_cmd(
                    project,
                    model_files,
                    cad_doc,
                    None,
                    None,
                    ProjectCommand::MoveSketchEntity {
                        sketch_idx,
                        entity_idx,
                        dx: dx_mm,
                        dy: dy_mm,
                        undo_label: Some("Move Sketch Circle".to_string()),
                        undo_coalesce_key: None,
                    },
                )
                .map_err(|e| StepError::Execution(format!("MoveSketchEntity: {e}")))?;
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::RebindSketchPlanarFace {
                sketch_idx,
                target_face_id,
            } => {
                let cad = cad_doc.ok_or_else(|| {
                    StepError::MissingState("cad_doc for RebindSketchPlanarFace".to_string())
                })?;
                let setup_id = project.sketches[sketch_idx].anchor.setup_id().to_string();
                let anchor = build_planar_face_anchor(&setup_id, cad, target_face_id)?;
                self.execute_p57_session_cmd(
                    project,
                    model_files,
                    cad_doc,
                    None,
                    None,
                    ProjectCommand::UpdateSketchMetadata {
                        sketch_idx,
                        name: None,
                        visible: None,
                        cut_depth_default: None,
                        anchor: Some(anchor),
                        undo_label: Some("Rebind Sketch Face".to_string()),
                        undo_coalesce_key: None,
                    },
                )
                .map_err(|e| StepError::Execution(format!("UpdateSketchMetadata(rebind): {e}")))?;
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::SetSketchVisibility {
                sketch_idx,
                visible,
            } => {
                self.execute_p57_session_cmd(
                    project,
                    model_files,
                    cad_doc,
                    None,
                    None,
                    ProjectCommand::UpdateSketchMetadata {
                        sketch_idx,
                        name: None,
                        visible: Some(visible),
                        cut_depth_default: None,
                        anchor: None,
                        undo_label: Some("Toggle Sketch Visibility".to_string()),
                        undo_coalesce_key: None,
                    },
                )
                .map_err(|e| StepError::Execution(format!("UpdateSketchMetadata(vis): {e}")))?;
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::TransformSketchLayer {
                sketch_idx,
                scale_factor,
                shift_x_mm,
            } => {
                let transform = SketchTransform2D {
                    scale_xy: (scale_factor, scale_factor),
                    fit_width_mm: None,
                    fit_height_mm: None,
                    rotation_deg: 0.0,
                    translate_mm: (shift_x_mm, 0.0),
                    center_at_origin: false,
                    anchor: SketchTransformAnchor::GroupCenter,
                };
                self.execute_p57_session_cmd(
                    project,
                    model_files,
                    cad_doc,
                    None,
                    None,
                    ProjectCommand::TransformSketchLayer {
                        sketch_idx,
                        transform,
                        undo_label: Some("Transform Sketch Layer".to_string()),
                    },
                )
                .map_err(|e| StepError::Execution(format!("TransformSketchLayer: {e}")))?;
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::RebuildAllSketches => {
                self.execute_p57_session_cmd(
                    project,
                    model_files,
                    cad_doc,
                    None,
                    None,
                    ProjectCommand::RebuildSketches {
                        sketch_idx: None,
                        undo_label: Some("Rebuild All Sketches".to_string()),
                    },
                )
                .map_err(|e| StepError::Execution(format!("RebuildSketches: {e}")))?;
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::SubmitInvalidSketchFault {
                sketch_idx,
                existing_entity_id,
                fault,
            } => {
                let before_sketches = project.sketches.clone();
                let cmd =
                    build_p57_sketch_fault_cmd(project, sketch_idx, &existing_entity_id, fault);
                let (rejected, error_message) = match self.execute_p57_session_cmd(
                    project,
                    model_files,
                    cad_doc,
                    None,
                    None,
                    cmd,
                ) {
                    Ok(out) => (false, format!("unexpectedly succeeded: {out:?}")),
                    Err(err) => (true, err.to_string()),
                };
                let after_sketches = project.sketches.clone();
                Ok(ProjectToolsSketchCommandOutcome::SketchFault(
                    P57SketchFaultObs {
                        fault,
                        rejected,
                        error_message,
                        before_sketches,
                        after_sketches,
                    },
                ))
            }
        }
    }
}
