//! `CliDriver` execution for all 18 new CLI completeness commands, cross-surface advisor fix
//! severity parity, canonical JSON report DTO verification, and typed machine setup library
//! commands / non-destructive drift reporting.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use chip_project::{MachineLibraryDriftReport, ProjectDocument};
use chip_tools::{ToolId, preset_store::with_config_dir_override};
use serde_json::Value;

use super::{CliDriver, cli_error_text, reload_project, run_cli, run_cli_json, run_cli_ok};
use crate::{
    driver::{
        DriverKind, not_applicable,
        surface_command_parity_types::{
            AdvisorFixScopeObs, CUSTOM_GLOBAL_TOOL_ID, CUSTOM_USER_MACHINE_ID, CUSTOM_USER_POST_ID,
            CanonicalDtoObs, CliCompletenessObs, MachineLibraryObs, SurfaceCommandParityOutcome,
            SurfaceCommandParityRequest, seed_isolated_drifted_project_on_disk,
        },
    },
    registry::StepError,
    steps::params::{
        AdvisorFixScope, CanonicalDtoReportKind, CliCompletenessFault,
        CliKeepoutCompletenessAction, CliSketchCompletenessAction,
        CliWorkholdingCompletenessAction, MachineSetupCatalogKind,
    },
};

impl CliDriver {
    pub(super) fn p60_execute_impl(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        req: SurfaceCommandParityRequest,
    ) -> Result<SurfaceCommandParityOutcome, StepError> {
        match req {
            SurfaceCommandParityRequest::McpUpdateViseClearance { .. }
            | SurfaceCommandParityRequest::McpAttachImportedFixtureDefaultClearance
            | SurfaceCommandParityRequest::McpBuildCarryoverWithCustomPost
            | SurfaceCommandParityRequest::McpAdvisorCheckFilteredSecondOp
            | SurfaceCommandParityRequest::McpUpdateMissingFixture => {
                Err(not_applicable(DriverKind::Cli, "mcp_automation_parity"))
            }
            SurfaceCommandParityRequest::DesktopBackplotPlungeCollision
            | SurfaceCommandParityRequest::DesktopValidateMultiPartTravel
            | SurfaceCommandParityRequest::DesktopBatchExportCriticalBlocked
            | SurfaceCommandParityRequest::DesktopBatchExportUnverifiedOverride
            | SurfaceCommandParityRequest::DesktopOpenDriftedAndResync { .. }
            | SurfaceCommandParityRequest::DesktopUndoAfterDriftResync
            | SurfaceCommandParityRequest::DesktopOpenDriftedAndKeep { .. } => {
                Err(not_applicable(DriverKind::Cli, "desktop_gui_only"))
            }
            SurfaceCommandParityRequest::CliWorkholding { action } => {
                self.cli_workholding_action(project, model_files, action)
            }
            SurfaceCommandParityRequest::CliOpSetTabs { tab_width_mm } => {
                self.cli_op_set_tabs(project, model_files, tab_width_mm)
            }
            SurfaceCommandParityRequest::CliOpMaterializePreset => {
                self.cli_op_materialize_preset(project, model_files)
            }
            SurfaceCommandParityRequest::CliKeepout { action } => {
                self.cli_keepout_action(project, model_files, action)
            }
            SurfaceCommandParityRequest::CliSketch { action } => {
                self.cli_sketch_action(project, model_files, action)
            }
            SurfaceCommandParityRequest::CliProjectEditModel => {
                self.cli_project_edit_model(project, model_files)
            }
            SurfaceCommandParityRequest::CliCompletenessFault { fault } => {
                self.cli_completeness_fault(project, model_files, fault)
            }
            SurfaceCommandParityRequest::RunAdvisorFixScope { scope } => {
                self.cli_advisor_fix_scope(project, model_files, scope)
            }
            SurfaceCommandParityRequest::EmitCanonicalDto { kind } => {
                self.cli_emit_canonical_dto(project, model_files, kind)
            }
            SurfaceCommandParityRequest::LibraryCreateCustom {
                config_dir,
                catalog,
            } => cli_library_create_custom(&config_dir, catalog),
            SurfaceCommandParityRequest::LibraryMutateBuiltin {
                config_dir,
                catalog,
            } => cli_library_mutate_builtin(&config_dir, catalog),
            SurfaceCommandParityRequest::LibraryDeleteCustom {
                config_dir,
                catalog,
            } => cli_library_delete_custom(&config_dir, catalog),
            SurfaceCommandParityRequest::LibrarySeedDriftedProject {
                config_dir,
                project_path,
                orig_dia_mm,
                updated_global_dia_mm,
            } => {
                seed_isolated_drifted_project_on_disk(
                    &config_dir,
                    &project_path,
                    orig_dia_mm,
                    updated_global_dia_mm,
                )?;
                Ok(SurfaceCommandParityOutcome::MachineLibrary(
                    MachineLibraryObs::default(),
                ))
            }
            SurfaceCommandParityRequest::LibraryUpdateGlobalToolDia {
                config_dir,
                project_path,
                new_dia_mm,
            } => cli_update_global_tool_and_reopen(&config_dir, &project_path, new_dia_mm),
            SurfaceCommandParityRequest::InspectDriftedProjectNonDestructive {
                config_dir,
                project_path,
            } => cli_inspect_drifted_non_destructive(&config_dir, &project_path),
        }
    }

    fn materialize_project_workspace(
        &mut self,
        prefix: &str,
        project: &ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<(PathBuf, PathBuf), StepError> {
        let dir = self.alloc_workspace(prefix)?;
        for (rel, bytes) in model_files {
            let full = dir.join(rel);
            if let Some(parent) = full.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| StepError::Execution(format!("mkdir model dir: {e}")))?;
            }
            std::fs::write(&full, bytes)
                .map_err(|e| StepError::Execution(format!("write model '{rel}': {e}")))?;
        }
        let proj_path = dir.join("job.chip.toml");
        project
            .save_to_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("save workspace project: {e}")))?;
        Ok((dir, proj_path))
    }

    fn cli_workholding_action(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        action: CliWorkholdingCompletenessAction,
    ) -> Result<SurfaceCommandParityOutcome, StepError> {
        let (_dir, proj_path) =
            self.materialize_project_workspace("p60_wh", project, model_files)?;
        let p = proj_path.to_string_lossy().to_string();
        let (json_output, detail_id) = match action {
            CliWorkholdingCompletenessAction::EditFixture
            | CliWorkholdingCompletenessAction::DuplicateFixture
            | CliWorkholdingCompletenessAction::ReorderFixture
            | CliWorkholdingCompletenessAction::SetAutoAvoid => {
                cli_workholding_basic_action(project, &p, action)?
            }
            CliWorkholdingCompletenessAction::RemovePlateHardware
            | CliWorkholdingCompletenessAction::EditPlatePin
            | CliWorkholdingCompletenessAction::EditPlateClamp => {
                cli_workholding_plate_action(project, &p, action)?
            }
        };
        let reloaded = reload_project(&proj_path, "workholding action")?;
        *project = reloaded.clone();
        Ok(SurfaceCommandParityOutcome::CliCompleteness(Box::new(
            CliCompletenessObs {
                reloaded_project: reloaded,
                json_output,
                detail_id,
                exit_code: 0,
                stderr: String::new(),
            },
        )))
    }

    fn cli_op_set_tabs(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        tab_width_mm: f64,
    ) -> Result<SurfaceCommandParityOutcome, StepError> {
        let (_dir, proj_path) =
            self.materialize_project_workspace("p60_tabs", project, model_files)?;
        let p = proj_path.to_string_lossy().to_string();
        let op_id = project.setups[0].operations[0].id.clone();
        let s_str = format!("{tab_width_mm:.3}");
        let val: Value = run_cli_json(
            &[
                "op",
                "set-tabs",
                &p,
                "--op",
                &op_id,
                "--enabled",
                "true",
                "--spacing",
                &s_str,
                "--json",
            ],
            "op set-tabs",
        )?;
        let reloaded = reload_project(&proj_path, "op set-tabs")?;
        *project = reloaded.clone();
        Ok(SurfaceCommandParityOutcome::CliCompleteness(Box::new(
            CliCompletenessObs {
                reloaded_project: reloaded,
                json_output: val,
                detail_id: op_id,
                exit_code: 0,
                stderr: String::new(),
            },
        )))
    }

    fn cli_op_materialize_preset(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<SurfaceCommandParityOutcome, StepError> {
        let (dir, proj_path) =
            self.materialize_project_workspace("p60_mat_preset", project, model_files)?;
        let cfg = dir.join("cfg");
        std::fs::create_dir_all(&cfg)
            .map_err(|e| StepError::Execution(format!("mkdir cfg: {e}")))?;
        let p = proj_path.to_string_lossy().to_string();
        let c = cfg.to_string_lossy().to_string();
        let op_id = project.setups[0].operations[0].id.clone();
        let val: Value = run_cli_json(
            &[
                "op",
                "materialize-preset",
                &p,
                "--op",
                &op_id,
                "--max-spindle-rpm",
                "18000",
                "--config-dir",
                &c,
                "--json",
            ],
            "op materialize-preset",
        )?;
        let preset_id = val["preset_id"].as_str().unwrap_or_default().to_string();
        let reloaded = reload_project(&proj_path, "op materialize-preset")?;
        *project = reloaded.clone();
        Ok(SurfaceCommandParityOutcome::CliCompleteness(Box::new(
            CliCompletenessObs {
                reloaded_project: reloaded,
                json_output: val,
                detail_id: preset_id,
                exit_code: 0,
                stderr: String::new(),
            },
        )))
    }

    fn cli_keepout_action(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        action: CliKeepoutCompletenessAction,
    ) -> Result<SurfaceCommandParityOutcome, StepError> {
        let (_dir, proj_path) =
            self.materialize_project_workspace("p60_ko", project, model_files)?;
        let p = proj_path.to_string_lossy().to_string();
        let op_id = project.setups[0].operations[0].id.clone();
        let (val, detail_id) = match action {
            CliKeepoutCompletenessAction::PromoteToShared => {
                let val: Value = run_cli_json(
                    &[
                        "keepout",
                        "promote",
                        &p,
                        "--op",
                        &op_id,
                        "--name",
                        "Promoted Shared Zone",
                        "--json",
                    ],
                    "keepout promote",
                )?;
                let kid = val["keepout_id"].as_str().unwrap_or_default().to_string();
                (val, kid)
            }
            CliKeepoutCompletenessAction::DetachToLocal => {
                let kid = project.avoid_regions[0].id.clone();
                let val: Value = run_cli_json(
                    &[
                        "keepout", "detach", &p, "--id", &kid, "--op", &op_id, "--json",
                    ],
                    "keepout detach",
                )?;
                (val, kid)
            }
            CliKeepoutCompletenessAction::ReorderShared => {
                let second_kid = project.avoid_regions[1].id.clone();
                let val: Value = run_cli_json(
                    &[
                        "keepout",
                        "reorder",
                        &p,
                        "--id",
                        &second_kid,
                        "--to",
                        "0",
                        "--json",
                    ],
                    "keepout reorder",
                )?;
                (val, second_kid)
            }
        };
        let reloaded = reload_project(&proj_path, "keepout action")?;
        *project = reloaded.clone();
        Ok(SurfaceCommandParityOutcome::CliCompleteness(Box::new(
            CliCompletenessObs {
                reloaded_project: reloaded,
                json_output: val,
                detail_id,
                exit_code: 0,
                stderr: String::new(),
            },
        )))
    }

    fn cli_sketch_action(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        action: CliSketchCompletenessAction,
    ) -> Result<SurfaceCommandParityOutcome, StepError> {
        let (_dir, proj_path) =
            self.materialize_project_workspace("p60_sk", project, model_files)?;
        let p = proj_path.to_string_lossy().to_string();
        let (val, detail_id) = match action {
            CliSketchCompletenessAction::RemoveSketch => {
                let sk_id = project.sketches[0].id.clone();
                let val: Value = run_cli_json(
                    &["sketch", "remove", &p, "--sketch", &sk_id, "--json"],
                    "sketch remove",
                )?;
                (val, sk_id)
            }
            CliSketchCompletenessAction::DuplicateSketch => {
                let sk_id = project.sketches[0].id.clone();
                let val: Value = run_cli_json(
                    &["sketch", "duplicate", &p, "--sketch", &sk_id, "--json"],
                    "sketch duplicate",
                )?;
                let new_id = val["sketch_id"].as_str().unwrap_or_default().to_string();
                (val, new_id)
            }
            CliSketchCompletenessAction::ReorderSketch => {
                let second_id = project.sketches[1].id.clone();
                let val: Value = run_cli_json(
                    &[
                        "sketch", "reorder", &p, "--sketch", &second_id, "--to", "0", "--json",
                    ],
                    "sketch reorder",
                )?;
                (val, second_id)
            }
            CliSketchCompletenessAction::EditSketch => {
                let sk_id = project.sketches[0].id.clone();
                let val: Value = run_cli_json(
                    &[
                        "sketch",
                        "edit",
                        &p,
                        "--sketch",
                        &sk_id,
                        "--name",
                        "Edited Sketch Title",
                        "--cut-depth",
                        "4.5",
                        "--json",
                    ],
                    "sketch edit",
                )?;
                (val, sk_id)
            }
            CliSketchCompletenessAction::DuplicateEntity => {
                let sk_id = project.sketches[0].id.clone();
                let ent_id = project.sketches[0].entities[0].id.clone();
                let val: Value = run_cli_json(
                    &[
                        "sketch",
                        "duplicate-entity",
                        &p,
                        "--sketch",
                        &sk_id,
                        "--entity",
                        &ent_id,
                        "--json",
                    ],
                    "sketch duplicate-entity",
                )?;
                (val, ent_id)
            }
        };
        let reloaded = reload_project(&proj_path, "sketch action")?;
        *project = reloaded.clone();
        Ok(SurfaceCommandParityOutcome::CliCompleteness(Box::new(
            CliCompletenessObs {
                reloaded_project: reloaded,
                json_output: val,
                detail_id,
                exit_code: 0,
                stderr: String::new(),
            },
        )))
    }

    fn cli_project_edit_model(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<SurfaceCommandParityOutcome, StepError> {
        let (_dir, proj_path) =
            self.materialize_project_workspace("p60_edit_model", project, model_files)?;
        let p = proj_path.to_string_lossy().to_string();
        let mid = project.models[0].id.clone();
        let val: Value = run_cli_json(
            &[
                "project",
                "edit-model",
                &p,
                "--id",
                &mid,
                "--mesh-units",
                "in",
                "--json",
            ],
            "project edit-model",
        )?;
        let reloaded = reload_project(&proj_path, "project edit-model")?;
        *project = reloaded.clone();
        Ok(SurfaceCommandParityOutcome::CliCompleteness(Box::new(
            CliCompletenessObs {
                reloaded_project: reloaded,
                json_output: val,
                detail_id: mid,
                exit_code: 0,
                stderr: String::new(),
            },
        )))
    }

    fn cli_completeness_fault(
        &mut self,
        project: &ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        fault: CliCompletenessFault,
    ) -> Result<SurfaceCommandParityOutcome, StepError> {
        let (_dir, proj_path) =
            self.materialize_project_workspace("p60_fault", project, model_files)?;
        let p = proj_path.to_string_lossy().to_string();
        let op_id = project.setups[0]
            .operations
            .first()
            .map_or_else(|| "op_1".to_string(), |o| o.id.clone());
        let out = match fault {
            CliCompletenessFault::UnknownFixtureEdit => {
                run_cli(&["workholding", "edit", &p, "--id", "missing_fixture_xyz"])
            }
            CliCompletenessFault::OutOfRangeSketchReorder => run_cli(&[
                "sketch",
                "reorder",
                &p,
                "--sketch",
                "missing_sk",
                "--to",
                "99",
            ]),
            CliCompletenessFault::NonPositiveTabWidth => run_cli(&[
                "op",
                "set-tabs",
                &p,
                "--op",
                &op_id,
                "--enabled",
                "true",
                "--spacing",
                "0",
            ]),
            CliCompletenessFault::UnknownModelEdit => run_cli(&[
                "project",
                "edit-model",
                &p,
                "--id",
                "missing_model_xyz",
                "--role",
                "part",
            ]),
        };
        Ok(SurfaceCommandParityOutcome::CliCompleteness(Box::new(
            CliCompletenessObs {
                reloaded_project: project.clone(),
                json_output: Value::Null,
                detail_id: String::new(),
                exit_code: i32::from(out.exit_code),
                stderr: cli_error_text(&out),
            },
        )))
    }

    fn cli_advisor_fix_scope(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        scope: AdvisorFixScope,
    ) -> Result<SurfaceCommandParityOutcome, StepError> {
        let (_dir, proj_path) =
            self.materialize_project_workspace("p60_adv", project, model_files)?;
        let p = proj_path.to_string_lossy().to_string();
        let op_id = project.setups[0].operations[0].id.clone();
        let mut args = vec!["advisor", "fix", &p, "--op", &op_id, "--json"];
        if matches!(scope, AdvisorFixScope::AllSeverities) {
            args.push("--all");
        }
        let report: chip_project::reports::AdvisorFixReportJson =
            run_cli_json(&args, "advisor fix")?;
        *project = reload_project(&proj_path, "advisor fix")?;
        Ok(SurfaceCommandParityOutcome::AdvisorFixScope(
            AdvisorFixScopeObs {
                applied_count: report.applied_count,
                remaining_warning_count: report.after_warning_count,
                remaining_critical_count: report.after_critical_count,
            },
        ))
    }

    fn cli_emit_canonical_dto(
        &mut self,
        project: &ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        kind: CanonicalDtoReportKind,
    ) -> Result<SurfaceCommandParityOutcome, StepError> {
        let (dir, proj_path) =
            self.materialize_project_workspace("p60_dto", project, model_files)?;
        let p = proj_path.to_string_lossy().to_string();
        let (raw_json, adapter_name_present) = match kind {
            CanonicalDtoReportKind::GenerateReport
            | CanonicalDtoReportKind::ClExportBundle
            | CanonicalDtoReportKind::BuildSummary => cli_emit_gen_build_dto(&dir, &p, kind)?,
            CanonicalDtoReportKind::AdvisorFixReport
            | CanonicalDtoReportKind::VerifyGcodeReport
            | CanonicalDtoReportKind::ProjectSimReport => {
                cli_emit_advisor_verify_sim_dto(&dir, &p, kind)?
            }
        };
        Ok(SurfaceCommandParityOutcome::CanonicalDto(CanonicalDtoObs {
            kind,
            raw_json,
            adapter_name_present,
        }))
    }
}

fn cli_workholding_basic_action(
    project: &ProjectDocument,
    p: &str,
    action: CliWorkholdingCompletenessAction,
) -> Result<(Value, String), StepError> {
    match action {
        CliWorkholdingCompletenessAction::EditFixture => {
            let fid = project.setups[0].fixtures[0].id.clone();
            let val: Value = run_cli_json(
                &[
                    "workholding",
                    "edit",
                    p,
                    "--id",
                    &fid,
                    "--name",
                    "Updated Clamp",
                    "--clearance",
                    "3.25",
                    "--json",
                ],
                "workholding edit",
            )?;
            Ok((val, fid))
        }
        CliWorkholdingCompletenessAction::DuplicateFixture => {
            let fid = project.setups[0].fixtures[0].id.clone();
            let val: Value = run_cli_json(
                &["workholding", "duplicate", p, "--id", &fid, "--json"],
                "workholding duplicate",
            )?;
            let dup_id = val["fixture_id"].as_str().unwrap_or_default().to_string();
            Ok((val, dup_id))
        }
        CliWorkholdingCompletenessAction::ReorderFixture => {
            let second_id = project.setups[0].fixtures[1].id.clone();
            let val: Value = run_cli_json(
                &[
                    "workholding",
                    "reorder",
                    p,
                    "--id",
                    &second_id,
                    "--to",
                    "0",
                    "--json",
                ],
                "workholding reorder",
            )?;
            Ok((val, second_id))
        }
        CliWorkholdingCompletenessAction::SetAutoAvoid => {
            let val: Value = run_cli_json(
                &[
                    "workholding",
                    "set-auto-avoid",
                    p,
                    "--enabled",
                    "false",
                    "--json",
                ],
                "workholding set-auto-avoid",
            )?;
            Ok((val, "auto_avoid".to_string()))
        }
        _ => unreachable!(),
    }
}

fn cli_workholding_plate_action(
    project: &ProjectDocument,
    p: &str,
    action: CliWorkholdingCompletenessAction,
) -> Result<(Value, String), StepError> {
    let plate_id = project.setups[0].fixtures[0].id.clone();
    match action {
        CliWorkholdingCompletenessAction::RemovePlateHardware => {
            let pin_id = match &project.setups[0].fixtures[0].kind {
                chip_cam::FixtureKind::FixturePlate { pins, .. } => pins[0].id.clone(),
                _ => return Err(StepError::Execution("expected FixturePlate".into())),
            };
            let val: Value = run_cli_json(
                &[
                    "workholding",
                    "remove",
                    p,
                    "--id",
                    &plate_id,
                    "--hardware-id",
                    &pin_id,
                    "--json",
                ],
                "workholding remove --hardware-id",
            )?;
            Ok((val, pin_id))
        }
        CliWorkholdingCompletenessAction::EditPlatePin => {
            let pin_id = match &project.setups[0].fixtures[0].kind {
                chip_cam::FixtureKind::FixturePlate { pins, .. } => pins[0].id.clone(),
                _ => return Err(StepError::Execution("expected FixturePlate".into())),
            };
            let val: Value = run_cli_json(
                &[
                    "workholding",
                    "edit-pin",
                    p,
                    "--fixture",
                    &plate_id,
                    "--pin",
                    &pin_id,
                    "--protrusion",
                    "9.5",
                    "--name",
                    "Datum Pin Edited",
                    "--json",
                ],
                "workholding edit-pin",
            )?;
            Ok((val, pin_id))
        }
        CliWorkholdingCompletenessAction::EditPlateClamp => {
            let clamp_id = match &project.setups[0].fixtures[0].kind {
                chip_cam::FixtureKind::FixturePlate { clamps, .. } => clamps[0].id.clone(),
                _ => return Err(StepError::Execution("expected FixturePlate".into())),
            };
            let val: Value = run_cli_json(
                &[
                    "workholding",
                    "edit-plate-clamp",
                    p,
                    "--fixture",
                    &plate_id,
                    "--clamp",
                    &clamp_id,
                    "--yaw",
                    "180",
                    "--nose",
                    "7.5",
                    "--name",
                    "Edited Plate Clamp",
                    "--json",
                ],
                "workholding edit-plate-clamp",
            )?;
            Ok((val, clamp_id))
        }
        _ => unreachable!(),
    }
}

fn cli_emit_gen_build_dto(
    dir: &Path,
    p: &str,
    kind: CanonicalDtoReportKind,
) -> Result<(String, bool), StepError> {
    match kind {
        CanonicalDtoReportKind::GenerateReport => {
            let out = run_cli_ok(&["generate", p, "--json"], "generate --json")?;
            Ok((out.stdout, false))
        }
        CanonicalDtoReportKind::ClExportBundle => {
            let cl_path = dir.join("cl_bundle.json");
            let cl_s = cl_path.to_string_lossy().to_string();
            let _ = run_cli_ok(&["generate", p, "--emit-cl", &cl_s], "generate --emit-cl")?;
            let raw = std::fs::read_to_string(&cl_path)
                .map_err(|e| StepError::Execution(format!("read CL bundle: {e}")))?;
            Ok((raw, false))
        }
        CanonicalDtoReportKind::BuildSummary => {
            let out_dir = dir.join("build_out");
            let out_s = out_dir.to_string_lossy().to_string();
            let _ = run_cli_ok(
                &[
                    "build",
                    p,
                    "--output-dir",
                    &out_s,
                    "--backend",
                    "cpu",
                    "--allow-warnings",
                ],
                "build",
            )?;
            let raw = std::fs::read_to_string(out_dir.join("build_summary.json"))
                .map_err(|e| StepError::Execution(format!("read build_summary.json: {e}")))?;
            Ok((raw, false))
        }
        _ => unreachable!(),
    }
}

fn cli_emit_advisor_verify_sim_dto(
    dir: &Path,
    p: &str,
    kind: CanonicalDtoReportKind,
) -> Result<(String, bool), StepError> {
    match kind {
        CanonicalDtoReportKind::AdvisorFixReport => {
            let out = run_cli_ok(&["advisor", "fix", p, "--json"], "advisor fix --json")?;
            Ok((out.stdout, false))
        }
        CanonicalDtoReportKind::VerifyGcodeReport => {
            let nc_path = dir.join("verify.nc");
            std::fs::write(
                &nc_path,
                "G21 G90 G54\nT1 M6\nS12000 M3\nG0 Z10\nG1 Z-1 F300\nM30\n",
            )
            .map_err(|e| StepError::Execution(format!("write verify.nc: {e}")))?;
            let nc_s = nc_path.to_string_lossy().to_string();
            let out = run_cli_ok(
                &["verify-gcode", &nc_s, "--resolution", "standard", "--json"],
                "verify-gcode --json",
            )?;
            Ok((out.stdout, true))
        }
        CanonicalDtoReportKind::ProjectSimReport => {
            let out = run_cli_ok(
                &[
                    "simulate",
                    p,
                    "--engine",
                    "heightmap",
                    "--resolution",
                    "standard",
                    "--backend",
                    "cpu",
                    "--json",
                ],
                "simulate --json",
            )?;
            Ok((out.stdout, true))
        }
        _ => unreachable!(),
    }
}

fn cli_create_global_tool(cfg: &str) -> Result<(String, bool), StepError> {
    let _ = run_cli_ok(
        &[
            "tools",
            "add",
            "--config-dir",
            cfg,
            "--id",
            CUSTOM_GLOBAL_TOOL_ID,
            "--name",
            "Shop Custom 6mm Flat",
            "--type",
            "flat",
            "--diameter",
            "6.0",
            "--flute-length",
            "16.0",
            "--overall-length",
            "50.0",
            "--flutes",
            "3",
            "--json",
        ],
        "cli tools add global",
    )?;
    let list: Value = run_cli_json(
        &["tools", "list", "--config-dir", cfg, "--json"],
        "tools list",
    )?;
    let present = list["tools"]
        .as_array()
        .is_some_and(|arr| arr.iter().any(|t| t["id"] == CUSTOM_GLOBAL_TOOL_ID));
    Ok((CUSTOM_GLOBAL_TOOL_ID.to_string(), present))
}

fn cli_create_user_machine(cfg: &str) -> Result<(String, bool), StepError> {
    let _ = run_cli_ok(
        &[
            "machines",
            "clone",
            "generic",
            CUSTOM_USER_MACHINE_ID,
            "--name",
            "Shop Custom Mill",
            "--config-dir",
            cfg,
            "--json",
        ],
        "cli machines clone",
    )?;
    let list: Value = run_cli_json(
        &["machines", "list", "--config-dir", cfg, "--json"],
        "machines list",
    )?;
    let present = list
        .as_array()
        .or_else(|| list["machines"].as_array())
        .is_some_and(|arr| arr.iter().any(|m| m["id"] == CUSTOM_USER_MACHINE_ID));
    Ok((CUSTOM_USER_MACHINE_ID.to_string(), present))
}

fn cli_create_user_post(cfg: &str) -> Result<(String, bool), StepError> {
    let _ = run_cli_ok(
        &[
            "posts",
            "clone",
            "grbl",
            CUSTOM_USER_POST_ID,
            "--name",
            "Shop Custom GRBL",
            "--config-dir",
            cfg,
            "--json",
        ],
        "cli posts clone",
    )?;
    let list: Value = run_cli_json(
        &["posts", "list", "--config-dir", cfg, "--json"],
        "posts list",
    )?;
    let present = list
        .as_array()
        .or_else(|| list["profiles"].as_array())
        .or_else(|| list["posts"].as_array())
        .is_some_and(|arr| arr.iter().any(|p| p["id"] == CUSTOM_USER_POST_ID));
    Ok((CUSTOM_USER_POST_ID.to_string(), present))
}

fn cli_library_create_custom(
    config_dir: &Path,
    catalog: MachineSetupCatalogKind,
) -> Result<SurfaceCommandParityOutcome, StepError> {
    let cfg = config_dir.to_string_lossy().to_string();
    let (entry_id, entry_present) = match catalog {
        MachineSetupCatalogKind::GlobalTool => cli_create_global_tool(&cfg)?,
        MachineSetupCatalogKind::UserMachine => cli_create_user_machine(&cfg)?,
        MachineSetupCatalogKind::UserPost => cli_create_user_post(&cfg)?,
    };
    Ok(SurfaceCommandParityOutcome::MachineLibrary(
        MachineLibraryObs {
            catalog_kind: Some(catalog),
            entry_id,
            entry_present,
            ..Default::default()
        },
    ))
}

fn cli_library_mutate_builtin(
    config_dir: &Path,
    catalog: MachineSetupCatalogKind,
) -> Result<SurfaceCommandParityOutcome, StepError> {
    let cfg = config_dir.to_string_lossy().to_string();
    let out = match catalog {
        MachineSetupCatalogKind::GlobalTool => {
            let builtin_id = chip_tools::default_starter_tool_library().tools[0]
                .id
                .0
                .clone();
            run_cli(&["tools", "remove", &builtin_id, "--config-dir", &cfg])
        }
        MachineSetupCatalogKind::UserMachine => {
            run_cli(&["machines", "delete", "generic", "--config-dir", &cfg])
        }
        MachineSetupCatalogKind::UserPost => {
            run_cli(&["posts", "delete", "grbl", "--config-dir", &cfg])
        }
    };
    let err = cli_error_text(&out);
    let low = err.to_ascii_lowercase();
    let rejected_read_only =
        !out.success() && (low.contains("read-only") || low.contains("built-in"));
    Ok(SurfaceCommandParityOutcome::MachineLibrary(
        MachineLibraryObs {
            catalog_kind: Some(catalog),
            rejected_read_only,
            error_message: err,
            ..Default::default()
        },
    ))
}

fn cli_delete_global_tool(cfg: &str) -> Result<(String, bool), StepError> {
    let _ = run_cli_ok(
        &[
            "tools",
            "remove",
            CUSTOM_GLOBAL_TOOL_ID,
            "--config-dir",
            cfg,
            "--json",
        ],
        "cli tools remove global",
    )?;
    let list: Value = run_cli_json(
        &["tools", "list", "--config-dir", cfg, "--json"],
        "tools list",
    )?;
    let present = list["tools"]
        .as_array()
        .is_some_and(|arr| arr.iter().any(|t| t["id"] == CUSTOM_GLOBAL_TOOL_ID));
    Ok((CUSTOM_GLOBAL_TOOL_ID.to_string(), present))
}

fn cli_delete_user_machine(cfg: &str) -> Result<(String, bool), StepError> {
    let _ = run_cli_ok(
        &[
            "machines",
            "delete",
            CUSTOM_USER_MACHINE_ID,
            "--config-dir",
            cfg,
            "--json",
        ],
        "cli machines delete",
    )?;
    let list: Value = run_cli_json(
        &["machines", "list", "--config-dir", cfg, "--json"],
        "machines list",
    )?;
    let present = list
        .as_array()
        .or_else(|| list["machines"].as_array())
        .is_some_and(|arr| arr.iter().any(|m| m["id"] == CUSTOM_USER_MACHINE_ID));
    Ok((CUSTOM_USER_MACHINE_ID.to_string(), present))
}

fn cli_delete_user_post(cfg: &str) -> Result<(String, bool), StepError> {
    let _ = run_cli_ok(
        &[
            "posts",
            "delete",
            CUSTOM_USER_POST_ID,
            "--config-dir",
            cfg,
            "--json",
        ],
        "cli posts delete",
    )?;
    let list: Value = run_cli_json(
        &["posts", "list", "--config-dir", cfg, "--json"],
        "posts list",
    )?;
    let present = list
        .as_array()
        .or_else(|| list["profiles"].as_array())
        .or_else(|| list["posts"].as_array())
        .is_some_and(|arr| arr.iter().any(|p| p["id"] == CUSTOM_USER_POST_ID));
    Ok((CUSTOM_USER_POST_ID.to_string(), present))
}

fn cli_library_delete_custom(
    config_dir: &Path,
    catalog: MachineSetupCatalogKind,
) -> Result<SurfaceCommandParityOutcome, StepError> {
    let cfg = config_dir.to_string_lossy().to_string();
    let (entry_id, entry_present) = match catalog {
        MachineSetupCatalogKind::GlobalTool => cli_delete_global_tool(&cfg)?,
        MachineSetupCatalogKind::UserMachine => cli_delete_user_machine(&cfg)?,
        MachineSetupCatalogKind::UserPost => cli_delete_user_post(&cfg)?,
    };
    Ok(SurfaceCommandParityOutcome::MachineLibrary(
        MachineLibraryObs {
            catalog_kind: Some(catalog),
            entry_id,
            entry_present,
            ..Default::default()
        },
    ))
}

fn cli_update_global_tool_and_reopen(
    config_dir: &Path,
    project_path: &Path,
    new_dia_mm: f64,
) -> Result<SurfaceCommandParityOutcome, StepError> {
    let cfg = config_dir.to_string_lossy().to_string();
    let d_str = format!("{new_dia_mm:.4}");
    let _ = run_cli_ok(
        &[
            "tools",
            "edit",
            CUSTOM_GLOBAL_TOOL_ID,
            "--config-dir",
            &cfg,
            "--diameter",
            &d_str,
            "--json",
        ],
        "cli tools edit global",
    )?;
    let reopened = reload_project(project_path, "reopen after global tool edit")?;
    let dia = reopened
        .tool(&ToolId(CUSTOM_GLOBAL_TOOL_ID.to_string()))
        .map(|t| t.geometry.cutting_diameter_mm());
    Ok(SurfaceCommandParityOutcome::MachineLibrary(
        MachineLibraryObs {
            observed_project_tool_dia_mm: dia,
            ..Default::default()
        },
    ))
}

fn cli_inspect_drifted_non_destructive(
    config_dir: &Path,
    project_path: &Path,
) -> Result<SurfaceCommandParityOutcome, StepError> {
    let p = project_path.to_string_lossy().to_string();
    let val: Value = with_config_dir_override(config_dir, || {
        run_cli_json(&["project", "info", &p, "--json"], "project info --json")
    })?;
    let drift_report: Option<MachineLibraryDriftReport> = val
        .get("machine_library_drift")
        .filter(|v| !v.is_null())
        .map(|v| serde_json::from_value(v.clone()))
        .transpose()
        .map_err(|e| StepError::Execution(format!("parse machine_library_drift: {e}")))?;
    let reloaded = reload_project(project_path, "reload after non-destructive info")?;
    let dia = reloaded
        .tool(&ToolId(CUSTOM_GLOBAL_TOOL_ID.to_string()))
        .map(|t| t.geometry.cutting_diameter_mm());
    Ok(SurfaceCommandParityOutcome::MachineLibrary(
        MachineLibraryObs {
            observed_project_tool_dia_mm: dia,
            drift_report,
            ..Default::default()
        },
    ))
}
