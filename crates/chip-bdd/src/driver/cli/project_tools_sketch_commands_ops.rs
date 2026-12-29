//! `CliDriver` implementations exercising real `chipcutter` CLI commands (`project set-properties`,
//! `project swap-machine`, `tools add|edit|remove|prune-unused|sync-from-machine|preset add`,
//! `sketch create|import-2d|add-text|move-entity|transform|rebuild`) over scoped temp workspaces.

use std::collections::{BTreeMap, HashMap, HashSet};

use chip_cam::OperationStatus;
use chip_machines::builtin_generic_machine;
use chip_math::DisplayUnit;
use chip_project::ProjectDocument;
use chip_tools::Tool;
use serde::Deserialize;

use super::{CliDriver, parse_cli_json, run_cli, run_cli_ok};
use crate::{
    driver::{
        DriverKind, TempWorkspacePool, not_applicable,
        project_tools_sketch_commands_types::{
            P57ProjectPropertyFaultObs, P57ProjectPropsSnapshot, P57SketchFaultObs,
            P57ToolLibraryFaultObs, ProjectToolsSketchCommandOutcome,
            ProjectToolsSketchCommandRequest,
        },
    },
    registry::StepError,
    steps::params::{ProjectPropertyFault, SketchAuthoringFault, ToolLibraryFault},
};

#[derive(Debug, Deserialize)]
struct CliInvalidationResp {
    #[serde(default)]
    invalidated_setup_ids: Vec<String>,
    #[serde(default)]
    invalidated_op_ids: Vec<String>,
}

fn snapshot_statuses(project: &ProjectDocument) -> HashMap<(String, String), OperationStatus> {
    let mut map = HashMap::new();
    for setup in &project.setups {
        for op in &setup.operations {
            map.insert((setup.id.clone(), op.id.clone()), op.runtime_status.clone());
        }
    }
    map
}

fn restore_unaffected_statuses(
    reloaded: &mut ProjectDocument,
    prev: &HashMap<(String, String), OperationStatus>,
    dirty_setup_ids: &HashSet<String>,
    dirty_op_ids: &HashSet<String>,
) {
    for setup in &mut reloaded.setups {
        let whole_setup_dirty = dirty_setup_ids.contains(&setup.id);
        for op in &mut setup.operations {
            if whole_setup_dirty || dirty_op_ids.contains(&op.id) {
                op.runtime_status = OperationStatus::Dirty;
            } else if let Some(status) = prev.get(&(setup.id.clone(), op.id.clone())) {
                op.runtime_status = status.clone();
            } else {
                op.runtime_status = OperationStatus::Dirty;
            }
        }
    }
}

fn apply_cli_invalidation(
    project: &mut ProjectDocument,
    proj_path: &std::path::Path,
    prev: &HashMap<(String, String), OperationStatus>,
    out: &chip_cli::CliRunOutput,
    label: &str,
) -> Result<(), StepError> {
    let inv: CliInvalidationResp = parse_cli_json(out, label)?;
    let dirty_setups: HashSet<String> = inv.invalidated_setup_ids.into_iter().collect();
    let dirty_ops: HashSet<String> = inv.invalidated_op_ids.into_iter().collect();
    let mut reloaded = ProjectDocument::load_from_path(proj_path)
        .map_err(|e| StepError::Execution(format!("reload after {label}: {e}")))?;
    restore_unaffected_statuses(&mut reloaded, prev, &dirty_setups, &dirty_ops);
    *project = reloaded;
    Ok(())
}

impl CliDriver {
    pub(super) fn p57_execute_impl(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        req: ProjectToolsSketchCommandRequest,
    ) -> Result<ProjectToolsSketchCommandOutcome, StepError> {
        match req {
            ProjectToolsSketchCommandRequest::Undo => Err(not_applicable(
                DriverKind::Cli,
                "standalone CLI invocations are stateless and do not maintain an interactive Undo stack",
            )),
            ProjectToolsSketchCommandRequest::RebindSketchPlanarFace { .. } => Err(not_applicable(
                DriverKind::Cli,
                "chipcutter sketch CLI does not expose an in-place planar-face rebind subcommand",
            )),
            ProjectToolsSketchCommandRequest::SetSketchVisibility { .. } => Err(not_applicable(
                DriverKind::Cli,
                "chipcutter sketch CLI does not expose a sketch visibility toggle subcommand",
            )),
            ProjectToolsSketchCommandRequest::UpdateProjectProperties {
                machine_id,
                sync_setups,
                display_units,
            } => self.p57_cli_update_props(
                project,
                model_files,
                machine_id.as_deref(),
                sync_setups,
                display_units,
            ),
            ProjectToolsSketchCommandRequest::SwitchWorkpieceMaterialAndApplyPresets {
                material_id,
            } => self.p57_cli_apply_material(project, model_files, &material_id),
            ProjectToolsSketchCommandRequest::SwapProjectMachine {
                target_machine_id,
                sync_setups,
                prune_unused,
            } => self.p57_cli_swap_machine(
                project,
                model_files,
                &target_machine_id,
                sync_setups,
                prune_unused,
            ),
            ProjectToolsSketchCommandRequest::SubmitInvalidProjectPropertyFault { fault } => {
                self.p57_cli_project_property_fault(project, model_files, fault)
            }
            ProjectToolsSketchCommandRequest::AddProjectFlatEndmill { diameter_mm } => {
                self.p57_cli_add_tool(project, model_files, diameter_mm)
            }
            ProjectToolsSketchCommandRequest::UpdateProjectToolDiameter {
                tool_id,
                diameter_mm,
            } => self.p57_cli_update_tool_dia(project, model_files, &tool_id, diameter_mm),
            ProjectToolsSketchCommandRequest::SyncProjectToolsFromGlobal {
                global_tool,
                overwrite_existing: _,
            } => self.p57_cli_sync_from_global(project, model_files, &global_tool),
            ProjectToolsSketchCommandRequest::ForceRemoveProjectTool { tool_id } => {
                self.p57_cli_force_remove_tool(project, model_files, &tool_id)
            }
            ProjectToolsSketchCommandRequest::PruneUnusedProjectTools => {
                self.p57_cli_prune_unused(project, model_files)
            }
            ProjectToolsSketchCommandRequest::UpsertProjectToolPreset {
                tool_id,
                preset_id,
                material_id,
                rpm,
                feed_mm_min,
            } => self.p57_cli_upsert_preset(
                project,
                model_files,
                &tool_id,
                &preset_id,
                &material_id,
                rpm,
                feed_mm_min,
            ),
            ProjectToolsSketchCommandRequest::SubmitInvalidToolLibraryFault {
                primary_tool_id,
                clearing_tool_id,
                fault,
            } => self.p57_cli_tool_fault(
                project,
                model_files,
                &primary_tool_id,
                &clearing_tool_id,
                fault,
            ),
            ProjectToolsSketchCommandRequest::AddEmptySketch { setup_id, name } => {
                self.p57_cli_add_sketch(project, model_files, &setup_id, &name)
            }
            ProjectToolsSketchCommandRequest::Import2dVectorScaled {
                setup_id,
                dxf_bytes,
                scale_factor,
            } => self.p57_cli_import_2d(project, model_files, &setup_id, &dxf_bytes, scale_factor),
            ProjectToolsSketchCommandRequest::AddCustomFontText {
                sketch_idx,
                font_file_name,
                font_bytes,
                cap_height_mm,
            } => self.p57_cli_add_custom_font_text(
                project,
                model_files,
                sketch_idx,
                &font_file_name,
                &font_bytes,
                cap_height_mm,
            ),
            ProjectToolsSketchCommandRequest::MoveSketchCircle {
                sketch_idx,
                entity_idx,
                dx_mm,
                dy_mm,
            } => {
                self.p57_cli_move_entity(project, model_files, sketch_idx, entity_idx, dx_mm, dy_mm)
            }
            ProjectToolsSketchCommandRequest::TransformSketchLayer {
                sketch_idx,
                scale_factor,
                shift_x_mm,
            } => self.p57_cli_transform_sketch(
                project,
                model_files,
                sketch_idx,
                scale_factor,
                shift_x_mm,
            ),
            ProjectToolsSketchCommandRequest::RebuildAllSketches => {
                self.p57_cli_rebuild_all(project, model_files)
            }
            ProjectToolsSketchCommandRequest::SubmitInvalidSketchFault {
                sketch_idx,
                existing_entity_id,
                fault,
            } => self.p57_cli_sketch_fault(
                project,
                model_files,
                sketch_idx,
                &existing_entity_id,
                fault,
            ),
        }
    }

    fn p57_cli_update_props(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        machine_id: Option<&str>,
        sync_setups: bool,
        display_units: Option<DisplayUnit>,
    ) -> Result<ProjectToolsSketchCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let (_dir, proj_path) =
            self.write_project_and_models("bdd_cli_p57_props", project, None, Some(model_files))?;
        let proj_str = proj_path.to_string_lossy().into_owned();
        let mut args: Vec<String> = vec![
            "project".into(),
            "set-properties".into(),
            proj_str,
            "--json".into(),
        ];
        if let Some(mid) = machine_id {
            args.push("--machine".into());
            args.push(mid.to_string());
        }
        if sync_setups {
            args.push("--sync-setups".into());
        }
        if let Some(u) = display_units {
            args.push("--units".into());
            args.push(match u {
                DisplayUnit::Millimeter => "mm".into(),
                DisplayUnit::Inch => "in".into(),
            });
        }
        let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let out = run_cli_ok(&arg_refs, "project set-properties")?;
        apply_cli_invalidation(project, &proj_path, &prev, &out, "project set-properties")?;
        Ok(ProjectToolsSketchCommandOutcome::Done)
    }

    fn p57_cli_apply_material(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        material_id: &str,
    ) -> Result<ProjectToolsSketchCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let (_dir, proj_path) =
            self.write_project_and_models("bdd_cli_p57_mat", project, None, Some(model_files))?;
        let proj_str = proj_path.to_string_lossy().into_owned();
        let out = run_cli_ok(
            &[
                "project",
                "set-properties",
                &proj_str,
                "--material",
                material_id,
                "--apply-presets",
                "--json",
            ],
            "project set-properties --apply-presets",
        )?;
        apply_cli_invalidation(
            project,
            &proj_path,
            &prev,
            &out,
            "project set-properties --apply-presets",
        )?;
        Ok(ProjectToolsSketchCommandOutcome::Done)
    }

    fn p57_cli_swap_machine(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        target_machine_id: &str,
        sync_setups: bool,
        prune_unused: bool,
    ) -> Result<ProjectToolsSketchCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let (_dir, proj_path) =
            self.write_project_and_models("bdd_cli_p57_swap", project, None, Some(model_files))?;
        let proj_str = proj_path.to_string_lossy().into_owned();
        let mut args: Vec<String> = vec![
            "project".into(),
            "swap-machine".into(),
            proj_str,
            "--machine".into(),
            target_machine_id.to_string(),
            "--json".into(),
        ];
        if !sync_setups {
            args.push("--no-sync-setups".into());
        }
        if prune_unused {
            args.push("--prune-unused".into());
        }
        let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let out = run_cli_ok(&arg_refs, "project swap-machine")?;
        apply_cli_invalidation(project, &proj_path, &prev, &out, "project swap-machine")?;
        Ok(ProjectToolsSketchCommandOutcome::Done)
    }

    fn p57_cli_project_property_fault(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        fault: ProjectPropertyFault,
    ) -> Result<ProjectToolsSketchCommandOutcome, StepError> {
        if matches!(fault, ProjectPropertyFault::UnknownSwapReplacementCutter) {
            return Err(not_applicable(
                DriverKind::Cli,
                "chipcutter project swap-machine auto-plans cutter replacements and does not accept explicit replacement cutter IDs",
            ));
        }
        let before = P57ProjectPropsSnapshot::from_project(project);
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_cli_p57_prop_fault",
            project,
            None,
            Some(model_files),
        )?;
        let proj_str = proj_path.to_string_lossy().into_owned();
        let args: Vec<&str> = match fault {
            ProjectPropertyFault::BlankProjectName => {
                vec!["project", "set-properties", &proj_str, "--name", "   "]
            }
            ProjectPropertyFault::UnknownMachineProfile => vec![
                "project",
                "set-properties",
                &proj_str,
                "--machine",
                "nonexistent_machine_profile_p57",
            ],
            ProjectPropertyFault::UnknownDisplayUnit => {
                vec![
                    "project",
                    "set-properties",
                    &proj_str,
                    "--units",
                    "furlongs",
                ]
            }
            ProjectPropertyFault::InvalidSwapTargetMachine => vec![
                "project",
                "swap-machine",
                &proj_str,
                "--machine",
                "nonexistent_swap_machine_p57",
            ],
            ProjectPropertyFault::UnknownSwapReplacementCutter => unreachable!(),
        };
        let out = run_cli(&args);
        let reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload after prop fault: {e}")))?;
        let after = P57ProjectPropsSnapshot::from_project(&reloaded);
        *project = reloaded;
        Ok(ProjectToolsSketchCommandOutcome::ProjectPropertyFault(
            Box::new(P57ProjectPropertyFaultObs {
                fault,
                rejected: out.exit_code != 0,
                error_message: format!("{}{}", out.stderr, out.stdout),
                before,
                after,
            }),
        ))
    }

    fn p57_cli_add_tool(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        diameter_mm: f64,
    ) -> Result<ProjectToolsSketchCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_cli_p57_add_tool",
            project,
            None,
            Some(model_files),
        )?;
        let proj_str = proj_path.to_string_lossy().into_owned();
        let dia_str = format!("{diameter_mm:.6}");
        let out = run_cli_ok(
            &[
                "tools",
                "add",
                "--project",
                &proj_str,
                "--type",
                "flat",
                "--diameter",
                &dia_str,
                "--json",
            ],
            "tools add",
        )?;
        #[derive(Deserialize)]
        struct ToolAddResp {
            tool: Tool,
        }
        let parsed: ToolAddResp = parse_cli_json(&out, "tools add")?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload after tools add: {e}")))?;
        restore_unaffected_statuses(&mut reloaded, &prev, &HashSet::new(), &HashSet::new());
        *project = reloaded;
        Ok(ProjectToolsSketchCommandOutcome::ToolAdded {
            tool_id: parsed.tool.id.0,
        })
    }

    fn p57_cli_update_tool_dia(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        tool_id: &str,
        diameter_mm: f64,
    ) -> Result<ProjectToolsSketchCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_cli_p57_edit_tool",
            project,
            None,
            Some(model_files),
        )?;
        let proj_str = proj_path.to_string_lossy().into_owned();
        let dia_str = format!("{diameter_mm:.6}");
        let out = run_cli_ok(
            &[
                "tools",
                "edit",
                tool_id,
                "--project",
                &proj_str,
                "--diameter",
                &dia_str,
                "--shank-diameter",
                &dia_str,
                "--json",
            ],
            "tools edit",
        )?;
        apply_cli_invalidation(project, &proj_path, &prev, &out, "tools edit")?;
        Ok(ProjectToolsSketchCommandOutcome::Done)
    }

    fn p57_cli_sync_from_global(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        global_tool: &Tool,
    ) -> Result<ProjectToolsSketchCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let (dir, proj_path) = self.write_project_and_models(
            "bdd_cli_p57_sync_tool",
            project,
            None,
            Some(model_files),
        )?;
        let mut custom_machine = builtin_generic_machine();
        custom_machine.id = "p57_sync_machine".to_string();
        custom_machine.tools = vec![global_tool.clone()];
        let machine_toml = toml::to_string_pretty(&custom_machine)
            .map_err(|e| StepError::Execution(format!("serialize sync machine: {e}")))?;
        let machine_path =
            TempWorkspacePool::write_file(&dir, "p57_sync.machine.toml", machine_toml.as_bytes())?;
        let proj_str = proj_path.to_string_lossy().into_owned();
        let machine_str = machine_path.to_string_lossy().into_owned();
        let out = run_cli_ok(
            &[
                "tools",
                "sync-from-machine",
                "--project",
                &proj_str,
                "--machine",
                &machine_str,
                "--json",
            ],
            "tools sync-from-machine",
        )?;
        apply_cli_invalidation(project, &proj_path, &prev, &out, "tools sync-from-machine")?;
        Ok(ProjectToolsSketchCommandOutcome::Done)
    }

    fn p57_cli_force_remove_tool(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        tool_id: &str,
    ) -> Result<ProjectToolsSketchCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let (_dir, proj_path) =
            self.write_project_and_models("bdd_cli_p57_rm_tool", project, None, Some(model_files))?;
        let proj_str = proj_path.to_string_lossy().into_owned();
        let out = run_cli_ok(
            &[
                "tools",
                "remove",
                tool_id,
                "--project",
                &proj_str,
                "--force",
                "--json",
            ],
            "tools remove --force",
        )?;
        apply_cli_invalidation(project, &proj_path, &prev, &out, "tools remove --force")?;
        Ok(ProjectToolsSketchCommandOutcome::Done)
    }

    fn p57_cli_prune_unused(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<ProjectToolsSketchCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let (_dir, proj_path) =
            self.write_project_and_models("bdd_cli_p57_prune", project, None, Some(model_files))?;
        let proj_str = proj_path.to_string_lossy().into_owned();
        let _ = run_cli_ok(
            &["tools", "prune-unused", "--project", &proj_str, "--json"],
            "tools prune-unused",
        )?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload after prune-unused: {e}")))?;
        restore_unaffected_statuses(&mut reloaded, &prev, &HashSet::new(), &HashSet::new());
        *project = reloaded;
        Ok(ProjectToolsSketchCommandOutcome::Done)
    }

    #[allow(clippy::too_many_arguments)]
    fn p57_cli_upsert_preset(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        tool_id: &str,
        preset_id: &str,
        material_id: &str,
        rpm: f64,
        feed_mm_min: f64,
    ) -> Result<ProjectToolsSketchCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let (_dir, proj_path) =
            self.write_project_and_models("bdd_cli_p57_preset", project, None, Some(model_files))?;
        let proj_str = proj_path.to_string_lossy().into_owned();
        let rpm_str = format!("{rpm:.3}");
        let feed_str = format!("{feed_mm_min:.3}");
        let out = run_cli_ok(
            &[
                "tools",
                "preset",
                "add",
                "--project",
                &proj_str,
                "--tool",
                tool_id,
                "--id",
                preset_id,
                "--material-id",
                material_id,
                "--rpm",
                &rpm_str,
                "--feed",
                &feed_str,
                "--json",
            ],
            "tools preset add",
        )?;
        apply_cli_invalidation(project, &proj_path, &prev, &out, "tools preset add")?;
        Ok(ProjectToolsSketchCommandOutcome::Done)
    }

    fn p57_cli_tool_fault(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        primary_tool_id: &str,
        clearing_tool_id: &str,
        fault: ToolLibraryFault,
    ) -> Result<ProjectToolsSketchCommandOutcome, StepError> {
        let before_tools = project.tools.clone();
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_cli_p57_tool_fault",
            project,
            None,
            Some(model_files),
        )?;
        let proj_str = proj_path.to_string_lossy().into_owned();
        let args: Vec<&str> = match fault {
            ToolLibraryFault::DuplicateCutterId => vec![
                "tools",
                "add",
                "--project",
                &proj_str,
                "--id",
                primary_tool_id,
                "--diameter",
                "6.0",
            ],
            ToolLibraryFault::InvalidCutterGeometry => vec![
                "tools",
                "add",
                "--project",
                &proj_str,
                "--id",
                "p57_invalid_geom_tool",
                "--diameter",
                "0.0",
            ],
            ToolLibraryFault::ReferencedPrimaryCutterWithoutForce => {
                vec!["tools", "remove", primary_tool_id, "--project", &proj_str]
            }
            ToolLibraryFault::ReferencedVCarveClearingCutterWithoutForce => {
                vec!["tools", "remove", clearing_tool_id, "--project", &proj_str]
            }
            ToolLibraryFault::UnknownCutterId => {
                vec![
                    "tools",
                    "remove",
                    "nonexistent_cutter_p57",
                    "--project",
                    &proj_str,
                ]
            }
        };
        let out = run_cli(&args);
        let reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload after tool fault: {e}")))?;
        let after_tools = reloaded.tools.clone();
        *project = reloaded;
        Ok(ProjectToolsSketchCommandOutcome::ToolLibraryFault(
            P57ToolLibraryFaultObs {
                fault,
                rejected: out.exit_code != 0,
                error_message: format!("{}{}", out.stderr, out.stdout),
                before_tools,
                after_tools,
            },
        ))
    }

    fn p57_cli_add_sketch(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_id: &str,
        name: &str,
    ) -> Result<ProjectToolsSketchCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let (_dir, proj_path) =
            self.write_project_and_models("bdd_cli_p57_add_sk", project, None, Some(model_files))?;
        let proj_str = proj_path.to_string_lossy().into_owned();
        let out = run_cli_ok(
            &[
                "sketch", "create", &proj_str, "--name", name, "--setup", setup_id, "--json",
            ],
            "sketch create",
        )?;
        #[derive(Deserialize)]
        struct CreateResp {
            id: String,
        }
        let parsed: CreateResp = parse_cli_json(&out, "sketch create")?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload after sketch create: {e}")))?;
        restore_unaffected_statuses(&mut reloaded, &prev, &HashSet::new(), &HashSet::new());
        let sketch_idx = reloaded
            .sketches
            .iter()
            .position(|s| s.id == parsed.id)
            .unwrap_or_else(|| reloaded.sketches.len().saturating_sub(1));
        *project = reloaded;
        Ok(ProjectToolsSketchCommandOutcome::SketchAdded {
            sketch_idx,
            sketch_id: parsed.id,
        })
    }

    fn p57_cli_import_2d(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_id: &str,
        dxf_bytes: &[u8],
        scale_factor: f64,
    ) -> Result<ProjectToolsSketchCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let (dir, proj_path) =
            self.write_project_and_models("bdd_cli_p57_imp2d", project, None, Some(model_files))?;
        let dxf_path = TempWorkspacePool::write_file(&dir, "p57_vector.dxf", dxf_bytes)?;
        let proj_str = proj_path.to_string_lossy().into_owned();
        let dxf_str = dxf_path.to_string_lossy().into_owned();
        let scale_str = format!("{scale_factor:.6}");
        let out = run_cli_ok(
            &[
                "sketch",
                "import-2d",
                &proj_str,
                "--input",
                &dxf_str,
                "--setup",
                setup_id,
                "--units",
                "mm",
                "--scale",
                &scale_str,
                "--json",
            ],
            "sketch import-2d",
        )?;
        #[derive(Deserialize)]
        struct ImportResp {
            sketch_id: String,
        }
        let parsed: ImportResp = parse_cli_json(&out, "sketch import-2d")?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload after sketch import-2d: {e}")))?;
        restore_unaffected_statuses(&mut reloaded, &prev, &HashSet::new(), &HashSet::new());
        let sketch_idx = reloaded
            .sketches
            .iter()
            .position(|s| s.id == parsed.sketch_id)
            .unwrap_or_else(|| reloaded.sketches.len().saturating_sub(1));
        *project = reloaded;
        Ok(ProjectToolsSketchCommandOutcome::SketchAdded {
            sketch_idx,
            sketch_id: parsed.sketch_id,
        })
    }

    fn p57_cli_add_custom_font_text(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        sketch_idx: usize,
        font_file_name: &str,
        font_bytes: &[u8],
        cap_height_mm: f64,
    ) -> Result<ProjectToolsSketchCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let sketch_id = project
            .sketches
            .get(sketch_idx)
            .ok_or_else(|| StepError::MissingState(format!("sketch #{sketch_idx}")))?
            .id
            .clone();
        let (dir, proj_path) =
            self.write_project_and_models("bdd_cli_p57_font", project, None, Some(model_files))?;
        let font_path = TempWorkspacePool::write_file(&dir, font_file_name, font_bytes)?;
        let proj_str = proj_path.to_string_lossy().into_owned();
        let font_arg = format!("@{}", font_path.display());
        let h_str = format!("{cap_height_mm:.4}");
        let out = run_cli_ok(
            &[
                "sketch", "add-text", &proj_str, "--sketch", &sketch_id, "--text", "CAM", "--font",
                &font_arg, "--height", &h_str, "--json",
            ],
            "sketch add-text",
        )?;
        apply_cli_invalidation(project, &proj_path, &prev, &out, "sketch add-text")?;
        Ok(ProjectToolsSketchCommandOutcome::Done)
    }

    fn p57_cli_move_entity(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        sketch_idx: usize,
        entity_idx: usize,
        dx_mm: f64,
        dy_mm: f64,
    ) -> Result<ProjectToolsSketchCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let sk = project
            .sketches
            .get(sketch_idx)
            .ok_or_else(|| StepError::MissingState(format!("sketch #{sketch_idx}")))?;
        let sketch_id = sk.id.clone();
        let entity_id = sk
            .entities
            .get(entity_idx)
            .ok_or_else(|| StepError::MissingState(format!("entity #{entity_idx}")))?
            .id
            .clone();
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_cli_p57_move_ent",
            project,
            None,
            Some(model_files),
        )?;
        let proj_str = proj_path.to_string_lossy().into_owned();
        let dx_str = format!("{dx_mm:.6}");
        let dy_str = format!("{dy_mm:.6}");
        let out = run_cli_ok(
            &[
                "sketch",
                "move-entity",
                &proj_str,
                "--sketch",
                &sketch_id,
                "--entity",
                &entity_id,
                "--dx",
                &dx_str,
                "--dy",
                &dy_str,
                "--json",
            ],
            "sketch move-entity",
        )?;
        apply_cli_invalidation(project, &proj_path, &prev, &out, "sketch move-entity")?;
        Ok(ProjectToolsSketchCommandOutcome::Done)
    }

    fn p57_cli_transform_sketch(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        sketch_idx: usize,
        scale_factor: f64,
        shift_x_mm: f64,
    ) -> Result<ProjectToolsSketchCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let sketch_id = project
            .sketches
            .get(sketch_idx)
            .ok_or_else(|| StepError::MissingState(format!("sketch #{sketch_idx}")))?
            .id
            .clone();
        let (_dir, proj_path) =
            self.write_project_and_models("bdd_cli_p57_xform", project, None, Some(model_files))?;
        let proj_str = proj_path.to_string_lossy().into_owned();
        let scale_str = format!("{scale_factor:.6}");
        let dx_str = format!("{shift_x_mm:.6}");
        let out = run_cli_ok(
            &[
                "sketch",
                "transform",
                &proj_str,
                "--sketch",
                &sketch_id,
                "--scale",
                &scale_str,
                "--dx",
                &dx_str,
                "--json",
            ],
            "sketch transform",
        )?;
        apply_cli_invalidation(project, &proj_path, &prev, &out, "sketch transform")?;
        Ok(ProjectToolsSketchCommandOutcome::Done)
    }

    fn p57_cli_rebuild_all(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<ProjectToolsSketchCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let (_dir, proj_path) =
            self.write_project_and_models("bdd_cli_p57_rebuild", project, None, Some(model_files))?;
        let proj_str = proj_path.to_string_lossy().into_owned();
        let out = run_cli_ok(
            &["sketch", "rebuild", &proj_str, "--json"],
            "sketch rebuild",
        )?;
        apply_cli_invalidation(project, &proj_path, &prev, &out, "sketch rebuild")?;
        Ok(ProjectToolsSketchCommandOutcome::Done)
    }

    fn p57_cli_sketch_fault(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        sketch_idx: usize,
        existing_entity_id: &str,
        fault: SketchAuthoringFault,
    ) -> Result<ProjectToolsSketchCommandOutcome, StepError> {
        let before_sketches = project.sketches.clone();
        let setup_id = project
            .setups
            .first()
            .map_or_else(|| "setup_1".to_string(), |s| s.id.clone());
        let sketch_id = project
            .sketches
            .get(sketch_idx)
            .map_or_else(|| "sketch_1".to_string(), |s| s.id.clone());
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_cli_p57_sk_fault",
            project,
            None,
            Some(model_files),
        )?;
        let proj_str = proj_path.to_string_lossy().into_owned();
        let oob_idx = (project.sketches.len() + 5).to_string();
        let args: Vec<&str> = match fault {
            SketchAuthoringFault::BlankSketchName => vec![
                "sketch", "create", &proj_str, "--name", "   ", "--setup", &setup_id,
            ],
            SketchAuthoringFault::DuplicateEntityId => vec![
                "sketch",
                "add-circle",
                &proj_str,
                "--sketch",
                &sketch_id,
                "--id",
                existing_entity_id,
                "--diameter",
                "10.0",
            ],
            SketchAuthoringFault::NonFiniteMoveOffset => vec![
                "sketch",
                "move-entity",
                &proj_str,
                "--sketch",
                &sketch_id,
                "--entity",
                existing_entity_id,
                "--dx",
                "NaN",
            ],
            SketchAuthoringFault::ZeroLayerScaleFactor => vec![
                "sketch",
                "transform",
                &proj_str,
                "--sketch",
                &sketch_id,
                "--scale",
                "0.0",
            ],
            SketchAuthoringFault::OutOfRangeSketchIndex => {
                vec!["sketch", "rebuild", &proj_str, "--sketch", &oob_idx]
            }
        };
        let out = run_cli(&args);
        let reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload after sketch fault: {e}")))?;
        let after_sketches = reloaded.sketches.clone();
        *project = reloaded;
        Ok(ProjectToolsSketchCommandOutcome::SketchFault(
            P57SketchFaultObs {
                fault,
                rejected: out.exit_code != 0,
                error_message: format!("{}{}", out.stderr, out.stdout),
                before_sketches,
                after_sketches,
            },
        ))
    }
}
