//! `CliDriver` implementations exercising real `chipcutter` CLI commands (`project set-properties`,
//! `project swap-machine`, `tools add|edit|remove|prune-unused|sync-from-machine|preset add`,
//! `sketch create|import-2d|add-text|move-entity|transform|rebuild`) over scoped temp workspaces.

use std::collections::BTreeMap;

use chip_machines::builtin_generic_machine;
use chip_math::DisplayUnit;
use chip_project::ProjectDocument;

use super::CliDriver;
use crate::{
    driver::{
        DriverKind, not_applicable,
        project_tools_sketch_commands_types::{
            P57ProjectPropertyFaultObs, P57ProjectPropsSnapshot, P57SketchFaultObs,
            P57ToolLibraryFaultObs, ProjectToolsSketchCommandOutcome,
            ProjectToolsSketchCommandRequest,
        },
    },
    registry::StepError,
    steps::params::{ProjectPropertyFault, SketchAuthoringFault, ToolLibraryFault},
};

fn svec(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_string()).collect()
}

fn with_staged_file(
    model_files: &BTreeMap<String, Vec<u8>>,
    name: &str,
    bytes: &[u8],
) -> BTreeMap<String, Vec<u8>> {
    let mut files = model_files.clone();
    files.insert(name.to_string(), bytes.to_vec());
    files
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
            } => {
                let _ = self.run_cli_project_mutation(
                    "bdd_cli_p57_props",
                    project,
                    model_files,
                    "project set-properties",
                    |_, p| {
                        let mut args = svec(&["project", "set-properties", p, "--json"]);
                        if let Some(mid) = &machine_id {
                            args.extend(["--machine".into(), mid.clone()]);
                        }
                        if sync_setups {
                            args.push("--sync-setups".into());
                        }
                        if let Some(u) = display_units {
                            args.extend([
                                "--units".into(),
                                match u {
                                    DisplayUnit::Millimeter => "mm".into(),
                                    DisplayUnit::Inch => "in".into(),
                                },
                            ]);
                        }
                        args
                    },
                )?;
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::SwitchWorkpieceMaterialAndApplyPresets {
                material_id,
            } => {
                let _ = self.run_cli_project_mutation(
                    "bdd_cli_p57_mat",
                    project,
                    model_files,
                    "project set-properties --apply-presets",
                    |_, p| {
                        svec(&[
                            "project",
                            "set-properties",
                            p,
                            "--material",
                            &material_id,
                            "--apply-presets",
                            "--json",
                        ])
                    },
                )?;
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::SwapProjectMachine {
                target_machine_id,
                sync_setups,
                prune_unused,
            } => {
                let _ = self.run_cli_project_mutation(
                    "bdd_cli_p57_swap",
                    project,
                    model_files,
                    "project swap-machine",
                    |_, p| {
                        let mut args = svec(&[
                            "project",
                            "swap-machine",
                            p,
                            "--machine",
                            &target_machine_id,
                            "--json",
                        ]);
                        if !sync_setups {
                            args.push("--no-sync-setups".into());
                        }
                        if prune_unused {
                            args.push("--prune-unused".into());
                        }
                        args
                    },
                )?;
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::SubmitInvalidProjectPropertyFault { fault } => {
                if matches!(fault, ProjectPropertyFault::UnknownSwapReplacementCutter) {
                    return Err(not_applicable(
                        DriverKind::Cli,
                        "chipcutter project swap-machine auto-plans cutter replacements and does not accept explicit replacement cutter IDs",
                    ));
                }
                let before = P57ProjectPropsSnapshot::from_project(project);
                let (rejected, error_message) = self.run_cli_project_fault_probe(
                    "bdd_cli_p57_prop_fault",
                    project,
                    model_files,
                    |_, p| match fault {
                        ProjectPropertyFault::BlankProjectName => {
                            svec(&["project", "set-properties", p, "--name", "   "])
                        }
                        ProjectPropertyFault::UnknownMachineProfile => svec(&[
                            "project",
                            "set-properties",
                            p,
                            "--machine",
                            "nonexistent_machine_profile_p57",
                        ]),
                        ProjectPropertyFault::UnknownDisplayUnit => {
                            svec(&["project", "set-properties", p, "--units", "furlongs"])
                        }
                        ProjectPropertyFault::InvalidSwapTargetMachine => svec(&[
                            "project",
                            "swap-machine",
                            p,
                            "--machine",
                            "nonexistent_swap_machine_p57",
                        ]),
                        ProjectPropertyFault::UnknownSwapReplacementCutter => unreachable!(),
                    },
                )?;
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
                let dia = format!("{diameter_mm:.6}");
                let val = self.run_cli_project_mutation(
                    "bdd_cli_p57_add_tool",
                    project,
                    model_files,
                    "tools add",
                    |_, p| {
                        svec(&[
                            "tools",
                            "add",
                            "--project",
                            p,
                            "--type",
                            "flat",
                            "--diameter",
                            &dia,
                            "--json",
                        ])
                    },
                )?;
                let tool_id = val["tool"]["id"].as_str().unwrap_or("").to_string();
                Ok(ProjectToolsSketchCommandOutcome::ToolAdded { tool_id })
            }
            ProjectToolsSketchCommandRequest::UpdateProjectToolDiameter {
                tool_id,
                diameter_mm,
            } => {
                let dia = format!("{diameter_mm:.6}");
                let _ = self.run_cli_project_mutation(
                    "bdd_cli_p57_edit_tool",
                    project,
                    model_files,
                    "tools edit",
                    |_, p| {
                        svec(&[
                            "tools",
                            "edit",
                            &tool_id,
                            "--project",
                            p,
                            "--diameter",
                            &dia,
                            "--shank-diameter",
                            &dia,
                            "--json",
                        ])
                    },
                )?;
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::SyncProjectToolsFromGlobal {
                global_tool,
                overwrite_existing: _,
            } => {
                let mut custom_machine = builtin_generic_machine();
                custom_machine.id = "p57_sync_machine".to_string();
                custom_machine.tools = vec![*global_tool];
                let machine_toml = toml::to_string_pretty(&custom_machine)
                    .map_err(|e| StepError::Execution(format!("serialize sync machine: {e}")))?;
                let staged = with_staged_file(
                    model_files,
                    "p57_sync.machine.toml",
                    machine_toml.as_bytes(),
                );
                let _ = self.run_cli_project_mutation(
                    "bdd_cli_p57_sync_tool",
                    project,
                    &staged,
                    "tools sync-from-machine",
                    |dir, p| {
                        let m = dir
                            .join("p57_sync.machine.toml")
                            .to_string_lossy()
                            .to_string();
                        svec(&[
                            "tools",
                            "sync-from-machine",
                            "--project",
                            p,
                            "--machine",
                            &m,
                            "--json",
                        ])
                    },
                )?;
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::ForceRemoveProjectTool { tool_id } => {
                let _ = self.run_cli_project_mutation(
                    "bdd_cli_p57_rm_tool",
                    project,
                    model_files,
                    "tools remove --force",
                    |_, p| {
                        svec(&[
                            "tools",
                            "remove",
                            &tool_id,
                            "--project",
                            p,
                            "--force",
                            "--json",
                        ])
                    },
                )?;
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::PruneUnusedProjectTools => {
                let _ = self.run_cli_project_mutation(
                    "bdd_cli_p57_prune",
                    project,
                    model_files,
                    "tools prune-unused",
                    |_, p| svec(&["tools", "prune-unused", "--project", p, "--json"]),
                )?;
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::UpsertProjectToolPreset {
                tool_id,
                preset_id,
                material_id,
                rpm,
                feed_mm_min,
            } => {
                let (rpm_s, feed_s) = (format!("{rpm:.3}"), format!("{feed_mm_min:.3}"));
                let _ = self.run_cli_project_mutation(
                    "bdd_cli_p57_preset",
                    project,
                    model_files,
                    "tools preset add",
                    |_, p| {
                        svec(&[
                            "tools",
                            "preset",
                            "add",
                            "--project",
                            p,
                            "--tool",
                            &tool_id,
                            "--id",
                            &preset_id,
                            "--material-id",
                            &material_id,
                            "--rpm",
                            &rpm_s,
                            "--feed",
                            &feed_s,
                            "--json",
                        ])
                    },
                )?;
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::SubmitInvalidToolLibraryFault {
                primary_tool_id,
                clearing_tool_id,
                fault,
            } => {
                let before_tools = project.tools.clone();
                let (rejected, error_message) = self.run_cli_project_fault_probe(
                    "bdd_cli_p57_tool_fault",
                    project,
                    model_files,
                    |_, p| match fault {
                        ToolLibraryFault::DuplicateCutterId => svec(&[
                            "tools",
                            "add",
                            "--project",
                            p,
                            "--id",
                            &primary_tool_id,
                            "--diameter",
                            "6.0",
                        ]),
                        ToolLibraryFault::InvalidCutterGeometry => svec(&[
                            "tools",
                            "add",
                            "--project",
                            p,
                            "--id",
                            "p57_invalid_geom_tool",
                            "--diameter",
                            "0.0",
                        ]),
                        ToolLibraryFault::ReferencedPrimaryCutterWithoutForce => {
                            svec(&["tools", "remove", &primary_tool_id, "--project", p])
                        }
                        ToolLibraryFault::ReferencedVCarveClearingCutterWithoutForce => {
                            svec(&["tools", "remove", &clearing_tool_id, "--project", p])
                        }
                        ToolLibraryFault::UnknownCutterId => {
                            svec(&["tools", "remove", "nonexistent_cutter_p57", "--project", p])
                        }
                    },
                )?;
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
                let val = self.run_cli_project_mutation(
                    "bdd_cli_p57_add_sk",
                    project,
                    model_files,
                    "sketch create",
                    |_, p| {
                        svec(&[
                            "sketch", "create", p, "--name", &name, "--setup", &setup_id, "--json",
                        ])
                    },
                )?;
                let sketch_id = val["id"].as_str().unwrap_or("").to_string();
                let sketch_idx = project
                    .sketches
                    .iter()
                    .position(|s| s.id == sketch_id)
                    .unwrap_or_else(|| project.sketches.len().saturating_sub(1));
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
                let staged = with_staged_file(model_files, "p57_vector.dxf", &dxf_bytes);
                let sc = format!("{scale_factor:.6}");
                let val = self.run_cli_project_mutation(
                    "bdd_cli_p57_imp2d",
                    project,
                    &staged,
                    "sketch import-2d",
                    |dir, p| {
                        let dxf = dir.join("p57_vector.dxf").to_string_lossy().to_string();
                        svec(&[
                            "sketch",
                            "import-2d",
                            p,
                            "--input",
                            &dxf,
                            "--setup",
                            &setup_id,
                            "--units",
                            "mm",
                            "--scale",
                            &sc,
                            "--json",
                        ])
                    },
                )?;
                let sketch_id = val["sketch_id"].as_str().unwrap_or("").to_string();
                let sketch_idx = project
                    .sketches
                    .iter()
                    .position(|s| s.id == sketch_id)
                    .unwrap_or_else(|| project.sketches.len().saturating_sub(1));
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
                let sketch_id = project
                    .sketches
                    .get(sketch_idx)
                    .ok_or_else(|| StepError::MissingState(format!("sketch #{sketch_idx}")))?
                    .id
                    .clone();
                let staged = with_staged_file(model_files, &font_file_name, &font_bytes);
                let h = format!("{cap_height_mm:.4}");
                let _ = self.run_cli_project_mutation(
                    "bdd_cli_p57_font",
                    project,
                    &staged,
                    "sketch add-text",
                    |dir, p| {
                        let font_arg = format!("@{}", dir.join(&font_file_name).display());
                        svec(&[
                            "sketch", "add-text", p, "--sketch", &sketch_id, "--text", "CAM",
                            "--font", &font_arg, "--height", &h, "--json",
                        ])
                    },
                )?;
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::MoveSketchCircle {
                sketch_idx,
                entity_idx,
                dx_mm,
                dy_mm,
            } => {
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
                let (dx, dy) = (format!("{dx_mm:.6}"), format!("{dy_mm:.6}"));
                let _ = self.run_cli_project_mutation(
                    "bdd_cli_p57_move_ent",
                    project,
                    model_files,
                    "sketch move-entity",
                    |_, p| {
                        svec(&[
                            "sketch",
                            "move-entity",
                            p,
                            "--sketch",
                            &sketch_id,
                            "--entity",
                            &entity_id,
                            "--dx",
                            &dx,
                            "--dy",
                            &dy,
                            "--json",
                        ])
                    },
                )?;
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::TransformSketchLayer {
                sketch_idx,
                scale_factor,
                shift_x_mm,
            } => {
                let sketch_id = project
                    .sketches
                    .get(sketch_idx)
                    .ok_or_else(|| StepError::MissingState(format!("sketch #{sketch_idx}")))?
                    .id
                    .clone();
                let (sc, dx) = (format!("{scale_factor:.6}"), format!("{shift_x_mm:.6}"));
                let _ = self.run_cli_project_mutation(
                    "bdd_cli_p57_xform",
                    project,
                    model_files,
                    "sketch transform",
                    |_, p| {
                        svec(&[
                            "sketch",
                            "transform",
                            p,
                            "--sketch",
                            &sketch_id,
                            "--scale",
                            &sc,
                            "--dx",
                            &dx,
                            "--json",
                        ])
                    },
                )?;
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::RebuildAllSketches => {
                let _ = self.run_cli_project_mutation(
                    "bdd_cli_p57_rebuild",
                    project,
                    model_files,
                    "sketch rebuild",
                    |_, p| svec(&["sketch", "rebuild", p, "--json"]),
                )?;
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::SubmitInvalidSketchFault {
                sketch_idx,
                existing_entity_id,
                fault,
            } => {
                let before_sketches = project.sketches.clone();
                let setup_id = project
                    .setups
                    .first()
                    .map_or_else(|| "setup_1".to_string(), |s| s.id.clone());
                let sketch_id = project
                    .sketches
                    .get(sketch_idx)
                    .map_or_else(|| "sketch_1".to_string(), |s| s.id.clone());
                let oob_idx = (project.sketches.len() + 5).to_string();
                let (rejected, error_message) = self.run_cli_project_fault_probe(
                    "bdd_cli_p57_sk_fault",
                    project,
                    model_files,
                    |_, p| match fault {
                        SketchAuthoringFault::BlankSketchName => {
                            svec(&["sketch", "create", p, "--name", "   ", "--setup", &setup_id])
                        }
                        SketchAuthoringFault::DuplicateEntityId => svec(&[
                            "sketch",
                            "add-circle",
                            p,
                            "--sketch",
                            &sketch_id,
                            "--id",
                            &existing_entity_id,
                            "--diameter",
                            "10.0",
                        ]),
                        SketchAuthoringFault::NonFiniteMoveOffset => svec(&[
                            "sketch",
                            "move-entity",
                            p,
                            "--sketch",
                            &sketch_id,
                            "--entity",
                            &existing_entity_id,
                            "--dx",
                            "NaN",
                        ]),
                        SketchAuthoringFault::ZeroLayerScaleFactor => svec(&[
                            "sketch",
                            "transform",
                            p,
                            "--sketch",
                            &sketch_id,
                            "--scale",
                            "0.0",
                        ]),
                        SketchAuthoringFault::OutOfRangeSketchIndex => {
                            svec(&["sketch", "rebuild", p, "--sketch", &oob_idx])
                        }
                    },
                )?;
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
