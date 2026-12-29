//! `InProcessDriver` execution for cross-surface advisor severity scope parity, canonical JSON
//! report DTO round-trip checks, and typed machine setup library commands / drift detection.

use std::collections::BTreeMap;
use std::path::Path;

use chip_cad::CadDocument;
use chip_cam::{MachinabilitySeverity, OperationStatus};
use chip_machines::{
    MachineLibraryCommand, MachineLibraryError, MachineLibrarySession, build_global_tool_catalog,
    builtin_generic_machine, builtin_global_tool_ids, resolve_machine_definition_in,
};
use chip_post::{PostProfileCommand, PostProfileError, PostProfileSession};
use chip_project::{
    BackplotRequest, BackplotStockSpec, ProjectCommand, ProjectDocument, ProjectSession,
    QueryContext, SetupPostRequest, SetupSimRequest, ToolpathCache, analyze_project_machinability,
    detect_machine_library_drift, post_process_project_setup,
    reports::{
        AdvisorFixReportJson, AppliedFixRecordJson, BuildFileSummaryJson, BuildSummaryJson,
        ClExportBundle, ClExportOperation, ClExportSetup, GenerateOpSummaryJson,
        GenerateReportJson, ProjectSimReportJson, SetupSimReportJson, VerifyGcodeReportJson,
    },
    run_gcode_backplot, simulate_project_setup,
};
use chip_sim::{SimComputeBackendChoice, SimEngineKind, SimResolution};
use chip_tools::{ToolId, ToolLibraryCommand, ToolLibraryError, ToolLibrarySession};

use super::InProcessDriver;
use crate::{
    driver::{
        DriverKind, not_applicable,
        surface_command_parity_types::{
            AdvisorFixScopeObs, CUSTOM_GLOBAL_TOOL_ID, CUSTOM_USER_MACHINE_ID, CUSTOM_USER_POST_ID,
            CanonicalDtoObs, MachineLibraryObs, SurfaceCommandParityOutcome,
            SurfaceCommandParityRequest, build_custom_shop_tool,
            seed_isolated_drifted_project_on_disk,
        },
    },
    registry::StepError,
    steps::params::{AdvisorFixScope, CanonicalDtoReportKind, MachineSetupCatalogKind},
};

impl InProcessDriver {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn p60_execute_impl(
        &mut self,
        project: &mut ProjectDocument,
        _model_files: &BTreeMap<String, Vec<u8>>,
        cad_doc: Option<&CadDocument>,
        cad_revision: u64,
        cache: &mut ToolpathCache,
        req: SurfaceCommandParityRequest,
    ) -> Result<SurfaceCommandParityOutcome, StepError> {
        match req {
            SurfaceCommandParityRequest::CliWorkholding { .. }
            | SurfaceCommandParityRequest::CliOpSetTabs { .. }
            | SurfaceCommandParityRequest::CliOpMaterializePreset
            | SurfaceCommandParityRequest::CliKeepout { .. }
            | SurfaceCommandParityRequest::CliSketch { .. }
            | SurfaceCommandParityRequest::CliProjectEditModel
            | SurfaceCommandParityRequest::CliCompletenessFault { .. } => Err(not_applicable(
                DriverKind::InProcess,
                "cli_command_completeness",
            )),
            SurfaceCommandParityRequest::McpUpdateViseClearance { .. }
            | SurfaceCommandParityRequest::McpAttachImportedFixtureDefaultClearance
            | SurfaceCommandParityRequest::McpBuildCarryoverWithCustomPost
            | SurfaceCommandParityRequest::McpAdvisorCheckFilteredSecondOp
            | SurfaceCommandParityRequest::McpUpdateMissingFixture => Err(not_applicable(
                DriverKind::InProcess,
                "mcp_automation_parity",
            )),
            SurfaceCommandParityRequest::DesktopBackplotPlungeCollision
            | SurfaceCommandParityRequest::DesktopValidateMultiPartTravel
            | SurfaceCommandParityRequest::DesktopBatchExportCriticalBlocked
            | SurfaceCommandParityRequest::DesktopBatchExportUnverifiedOverride
            | SurfaceCommandParityRequest::DesktopOpenDriftedAndResync { .. }
            | SurfaceCommandParityRequest::DesktopUndoAfterDriftResync
            | SurfaceCommandParityRequest::DesktopOpenDriftedAndKeep { .. } => {
                Err(not_applicable(DriverKind::InProcess, "desktop_gui_only"))
            }
            SurfaceCommandParityRequest::RunAdvisorFixScope { scope } => {
                run_advisor_fix_scope_in_process(project, cad_doc, scope)
            }
            SurfaceCommandParityRequest::EmitCanonicalDto { kind } => {
                emit_canonical_dto_in_process(project, cad_doc, cad_revision, cache, kind)
            }
            SurfaceCommandParityRequest::LibraryCreateCustom {
                config_dir,
                catalog,
            } => library_create_custom(&config_dir, catalog),
            SurfaceCommandParityRequest::LibraryMutateBuiltin {
                config_dir,
                catalog,
            } => library_mutate_builtin(&config_dir, catalog),
            SurfaceCommandParityRequest::LibraryDeleteCustom {
                config_dir,
                catalog,
            } => library_delete_custom(&config_dir, catalog),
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
            } => library_update_global_tool_and_reopen(&config_dir, &project_path, new_dia_mm),
            SurfaceCommandParityRequest::InspectDriftedProjectNonDestructive {
                config_dir,
                project_path,
            } => inspect_drifted_non_destructive(&config_dir, &project_path),
        }
    }
}

fn run_advisor_fix_scope_in_process(
    project: &mut ProjectDocument,
    cad_doc: Option<&CadDocument>,
    scope: AdvisorFixScope,
) -> Result<SurfaceCommandParityOutcome, StepError> {
    let machine = builtin_generic_machine();
    let before = analyze_project_machinability(project, &machine, cad_doc);
    let mut session = ProjectSession::new(project.clone());
    let mut applied = 0usize;
    let include_non_critical = matches!(scope, AdvisorFixScope::AllSeverities);

    for (setup_idx, setup_rep) in before.setups.iter().enumerate() {
        for (op_idx, op_rep) in setup_rep.operations.iter().enumerate() {
            for finding in &op_rep.findings {
                if !include_non_critical && finding.severity != MachinabilitySeverity::Critical {
                    continue;
                }
                if let Some(fix) = &finding.suggested_fix {
                    let res = session.execute(ProjectCommand::ApplyMachinabilityFix {
                        setup_idx,
                        op_idx,
                        fix: fix.clone(),
                    });
                    if res.is_ok() {
                        applied += 1;
                    }
                }
            }
        }
    }
    *project = session.into_document();
    let after = analyze_project_machinability(project, &machine, cad_doc);
    Ok(SurfaceCommandParityOutcome::AdvisorFixScope(
        AdvisorFixScopeObs {
            applied_count: applied,
            remaining_warning_count: after.warning_count,
            remaining_critical_count: after.critical_count,
        },
    ))
}

fn emit_canonical_dto_in_process(
    project: &mut ProjectDocument,
    cad_doc: Option<&CadDocument>,
    cad_revision: u64,
    cache: &mut ToolpathCache,
    kind: CanonicalDtoReportKind,
) -> Result<SurfaceCommandParityOutcome, StepError> {
    let cad = cad_doc.ok_or_else(|| StepError::Execution("missing CAD doc".into()))?;
    let mut session = ProjectSession::new(project.clone());
    let mut part_cads = BTreeMap::new();
    if let Some(primary) = session.doc().primary_part_model() {
        part_cads.insert(primary.id.clone(), cad.clone());
    }
    let batch = session.generate_blocking_with_parts(&part_cads, None, cache, cad_revision);
    *project = session.into_document();
    let machine = builtin_generic_machine();

    let (raw_json, adapter_name_present) = match kind {
        CanonicalDtoReportKind::GenerateReport => {
            let ops = project.setups[0]
                .operations
                .iter()
                .map(|op| {
                    GenerateOpSummaryJson::empty_with_status(
                        &project.setups[0].id,
                        &project.setups[0].name,
                        &op.id,
                        &op.name,
                        op.kind,
                        match op.runtime_status {
                            OperationStatus::Clean => "clean",
                            OperationStatus::Dirty => "dirty",
                            OperationStatus::Error { .. } => "error",
                            _ => "other",
                        },
                        None,
                    )
                })
                .collect();
            let dto = GenerateReportJson {
                project_name: project.project_name.clone(),
                passed: batch.errors.is_empty(),
                generated_count: batch.generated.len(),
                cached_count: 0,
                error_count: batch.errors.len(),
                warning_count: 0,
                total_est_time_sec: 5.0,
                emitted_cl_path: None,
                operations: ops,
                setup_summaries: Vec::new(),
                executed_op_ids: project.setups[0]
                    .operations
                    .iter()
                    .map(|o| o.id.clone())
                    .collect(),
                errors: Vec::new(),
            };
            (
                serde_json::to_string(&dto).map_err(|e| {
                    StepError::Execution(format!("serialize GenerateReportJson: {e}"))
                })?,
                false,
            )
        }
        CanonicalDtoReportKind::ClExportBundle => {
            let mut dto = ClExportBundle::new(&project.project_name);
            let setup = &project.setups[0];
            let op = &setup.operations[0];
            dto.push_setup(ClExportSetup {
                setup_id: setup.id.clone(),
                setup_name: setup.name.clone(),
                operation_ids: vec![op.id.clone()],
            });
            dto.insert_operation(ClExportOperation {
                setup_id: setup.id.clone(),
                setup_name: setup.name.clone(),
                op_id: op.id.clone(),
                op_name: op.name.clone(),
                op_kind: op.kind.label().to_string(),
                toolpath: (*batch.generated[0].2).clone(),
            });
            (
                serde_json::to_string(&dto)
                    .map_err(|e| StepError::Execution(format!("serialize ClExportBundle: {e}")))?,
                false,
            )
        }
        CanonicalDtoReportKind::BuildSummary => {
            let post_profile =
                chip_post::resolve_post_profile(&project.setups[0].post_profile, None).map_err(
                    |e| {
                        StepError::Execution(format!(
                            "missing post profile '{}': {e}",
                            project.setups[0].post_profile
                        ))
                    },
                )?;
            let post_res = post_process_project_setup(&SetupPostRequest {
                project,
                setup_idx: 0,
                cad_doc: cad,
                cad_revision,
                cache,
                post_profile: &post_profile,
                project_label: &project.project_name,
                program_stem: "p60_dto",
            })
            .map_err(|e| StepError::Execution(format!("post setup: {e}")))?;
            let files = post_res
                .iter()
                .map(|f| BuildFileSummaryJson {
                    setup_id: project.setups[0].id.clone(),
                    setup_name: project.setups[0].name.clone(),
                    post_profile_id: project.setups[0].post_profile.clone(),
                    filename: f.filename.clone(),
                    path: f.filename.clone(),
                    line_count: f.line_count,
                    byte_count: f.content.len(),
                    max_line_chars: f.max_line_chars,
                    tool_numbers: f.tool_numbers.clone(),
                    operation_names: f.operation_names.clone(),
                    est_time_sec: f.est_time_sec,
                    warnings: Vec::new(),
                })
                .collect();
            let dto =
                BuildSummaryJson::new(&project.project_name, "out", files, Vec::new(), Vec::new());
            (
                serde_json::to_string(&dto).map_err(|e| {
                    StepError::Execution(format!("serialize BuildSummaryJson: {e}"))
                })?,
                false,
            )
        }
        CanonicalDtoReportKind::AdvisorFixReport => {
            let rep = analyze_project_machinability(project, &machine, Some(cad));
            let dto = AdvisorFixReportJson {
                project_name: project.project_name.clone(),
                output_path: None,
                applied_count: 0,
                skipped_count: 0,
                before_critical_count: rep.critical_count,
                after_critical_count: rep.critical_count,
                before_warning_count: rep.warning_count,
                after_warning_count: rep.warning_count,
                applied_fixes: Vec::<AppliedFixRecordJson>::new(),
                invalidated_op_ids: Vec::new(),
                before_report: Some(rep.clone()),
                after_report: Some(rep),
            };
            (
                serde_json::to_string(&dto).map_err(|e| {
                    StepError::Execution(format!("serialize AdvisorFixReportJson: {e}"))
                })?,
                false,
            )
        }
        CanonicalDtoReportKind::VerifyGcodeReport => {
            let bp = run_gcode_backplot(&BackplotRequest {
                gcode_text: "G21 G90 G54\nT1 M6\nS12000 M3\nG0 Z10\nG1 Z-1 F300\nM30\n".to_string(),
                source_name: Some("inline.nc".to_string()),
                parse_options: chip_gcode::ParseOptions::default(),
                tool_overrides: BTreeMap::new(),
                tool_library: Some(chip_tools::ToolLibrary {
                    tools: project.tools.clone(),
                    ..Default::default()
                }),
                stock: BackplotStockSpec::AutoFit {
                    margin_xy_mm: 5.0,
                    margin_z_top_mm: 1.0,
                    margin_z_bottom_mm: 2.0,
                },
                target_cad: None,
                target_bodies: Vec::new(),
                fixtures: Vec::new(),
                machine: Some(machine),
                engine: SimEngineKind::Heightmap,
                backend_choice: SimComputeBackendChoice::Cpu,
                resolution: SimResolution::Standard,
                verify_config: chip_sim::SimVerificationConfig::default(),
                cancel: None,
            })
            .map_err(|e| StepError::Execution(format!("run backplot: {e}")))?;
            let dto = VerifyGcodeReportJson::from_report(&bp, false);
            let adapter_ok = dto
                .backend
                .as_ref()
                .is_some_and(|b| !b.adapter_name.trim().is_empty());
            (
                serde_json::to_string(&dto).map_err(|e| {
                    StepError::Execution(format!("serialize VerifyGcodeReportJson: {e}"))
                })?,
                adapter_ok,
            )
        }
        CanonicalDtoReportKind::ProjectSimReport => {
            let kinematics = chip_project::resolve_setup_kinematics(project, 0, None);
            let sim = simulate_project_setup(&SetupSimRequest {
                project,
                setup_idx: 0,
                cad_doc: cad,
                cad_revision,
                cache,
                project_dir: None,
                kinematics,
                resolution: SimResolution::Standard,
                engine: SimEngineKind::Heightmap,
                backend_choice: SimComputeBackendChoice::Cpu,
                verify_config: chip_sim::SimVerificationConfig::default(),
                evaluate_surface_finish: false,
                cancel: None,
                progress: None,
            })
            .map_err(|e| StepError::Execution(format!("simulate setup: {e}")))?;
            let setup_rep = SetupSimReportJson::from_setup_result(
                &project.setups[0].id,
                &project.setups[0].name,
                &sim,
                false,
            );
            let adapter_ok = !setup_rep.backend.adapter_name.trim().is_empty();
            let dto = ProjectSimReportJson::from_setups(
                &project.project_name,
                vec![setup_rep],
                false,
                None,
            );
            (
                serde_json::to_string(&dto).map_err(|e| {
                    StepError::Execution(format!("serialize ProjectSimReportJson: {e}"))
                })?,
                adapter_ok,
            )
        }
    };

    Ok(SurfaceCommandParityOutcome::CanonicalDto(CanonicalDtoObs {
        kind,
        raw_json,
        adapter_name_present,
    }))
}

fn library_create_custom(
    config_dir: &Path,
    catalog: MachineSetupCatalogKind,
) -> Result<SurfaceCommandParityOutcome, StepError> {
    let (entry_id, entry_present) = match catalog {
        MachineSetupCatalogKind::GlobalTool => {
            let path = config_dir.join("default.tools.toml");
            let mut sess =
                ToolLibrarySession::load_or_empty(path.clone(), builtin_global_tool_ids())
                    .map_err(|e| StepError::Execution(e.to_string()))?;
            let tool = build_custom_shop_tool(CUSTOM_GLOBAL_TOOL_ID, 6.0);
            let _ = sess
                .execute(ToolLibraryCommand::UpsertTool {
                    tool: Box::new(tool),
                })
                .map_err(|e| StepError::Execution(e.to_string()))?;
            let reloaded = ToolLibrarySession::load_or_empty(path, builtin_global_tool_ids())
                .map_err(|e| StepError::Execution(e.to_string()))?;
            (
                CUSTOM_GLOBAL_TOOL_ID.to_string(),
                reloaded
                    .library()
                    .tool(&ToolId(CUSTOM_GLOBAL_TOOL_ID.to_string()))
                    .is_some(),
            )
        }
        MachineSetupCatalogKind::UserMachine => {
            let dir = config_dir.join("machines");
            let mut sess = MachineLibrarySession::load(Some(dir.clone()), None);
            let _ = sess
                .execute(MachineLibraryCommand::CloneMachine {
                    source_id: "generic".to_string(),
                    new_id: Some(CUSTOM_USER_MACHINE_ID.to_string()),
                    new_name: Some("Shop Custom Mill".to_string()),
                })
                .map_err(|e| StepError::Execution(e.to_string()))?;
            let reloaded = MachineLibrarySession::load(Some(dir), None);
            (
                CUSTOM_USER_MACHINE_ID.to_string(),
                reloaded.find(CUSTOM_USER_MACHINE_ID).is_some(),
            )
        }
        MachineSetupCatalogKind::UserPost => {
            let dir = config_dir.join("posts");
            let mut sess = PostProfileSession::load(Some(dir.clone()), None);
            let _ = sess
                .execute(PostProfileCommand::ClonePostProfile {
                    source_id: "grbl".to_string(),
                    new_id: Some(CUSTOM_USER_POST_ID.to_string()),
                    new_name: Some("Shop Custom GRBL".to_string()),
                })
                .map_err(|e| StepError::Execution(e.to_string()))?;
            let reloaded = PostProfileSession::load(Some(dir), None);
            (
                CUSTOM_USER_POST_ID.to_string(),
                reloaded.find(CUSTOM_USER_POST_ID).is_some(),
            )
        }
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

fn library_mutate_builtin(
    config_dir: &Path,
    catalog: MachineSetupCatalogKind,
) -> Result<SurfaceCommandParityOutcome, StepError> {
    let (rejected_read_only, error_message) = match catalog {
        MachineSetupCatalogKind::GlobalTool => {
            let path = config_dir.join("default.tools.toml");
            let mut sess = ToolLibrarySession::load_or_empty(path, builtin_global_tool_ids())
                .map_err(|e| StepError::Execution(e.to_string()))?;
            let builtin_id = chip_tools::default_starter_tool_library().tools[0]
                .id
                .clone();
            match sess.execute(ToolLibraryCommand::DeleteTool {
                tool_id: builtin_id,
            }) {
                Err(ToolLibraryError::BuiltInReadOnly { tool_id }) => {
                    (true, format!("built-in tool '{tool_id}' is read-only"))
                }
                Err(other) => (false, other.to_string()),
                Ok(_) => (false, "unexpectedly succeeded".to_string()),
            }
        }
        MachineSetupCatalogKind::UserMachine => {
            let dir = config_dir.join("machines");
            let mut sess = MachineLibrarySession::load(Some(dir), None);
            match sess.execute(MachineLibraryCommand::DeleteUserMachine {
                id: "generic".to_string(),
            }) {
                Err(MachineLibraryError::BuiltInReadOnly { id }) => {
                    (true, format!("built-in machine '{id}' is read-only"))
                }
                Err(other) => (false, other.to_string()),
                Ok(_) => (false, "unexpectedly succeeded".to_string()),
            }
        }
        MachineSetupCatalogKind::UserPost => {
            let dir = config_dir.join("posts");
            let mut sess = PostProfileSession::load(Some(dir), None);
            match sess.execute(PostProfileCommand::DeleteUserPostProfile {
                id: "grbl".to_string(),
            }) {
                Err(PostProfileError::BuiltInReadOnly { id }) => {
                    (true, format!("built-in post '{id}' is read-only"))
                }
                Err(other) => (false, other.to_string()),
                Ok(_) => (false, "unexpectedly succeeded".to_string()),
            }
        }
    };
    Ok(SurfaceCommandParityOutcome::MachineLibrary(
        MachineLibraryObs {
            catalog_kind: Some(catalog),
            rejected_read_only,
            error_message,
            ..Default::default()
        },
    ))
}

fn library_delete_custom(
    config_dir: &Path,
    catalog: MachineSetupCatalogKind,
) -> Result<SurfaceCommandParityOutcome, StepError> {
    let (entry_id, entry_present) = match catalog {
        MachineSetupCatalogKind::GlobalTool => {
            let path = config_dir.join("default.tools.toml");
            let mut sess =
                ToolLibrarySession::load_or_empty(path.clone(), builtin_global_tool_ids())
                    .map_err(|e| StepError::Execution(e.to_string()))?;
            let _ = sess
                .execute(ToolLibraryCommand::DeleteTool {
                    tool_id: ToolId(CUSTOM_GLOBAL_TOOL_ID.to_string()),
                })
                .map_err(|e| StepError::Execution(e.to_string()))?;
            let reloaded = ToolLibrarySession::load_or_empty(path, builtin_global_tool_ids())
                .map_err(|e| StepError::Execution(e.to_string()))?;
            (
                CUSTOM_GLOBAL_TOOL_ID.to_string(),
                reloaded
                    .library()
                    .tool(&ToolId(CUSTOM_GLOBAL_TOOL_ID.to_string()))
                    .is_some(),
            )
        }
        MachineSetupCatalogKind::UserMachine => {
            let dir = config_dir.join("machines");
            let mut sess = MachineLibrarySession::load(Some(dir.clone()), None);
            let _ = sess
                .execute(MachineLibraryCommand::DeleteUserMachine {
                    id: CUSTOM_USER_MACHINE_ID.to_string(),
                })
                .map_err(|e| StepError::Execution(e.to_string()))?;
            let reloaded = MachineLibrarySession::load(Some(dir), None);
            (
                CUSTOM_USER_MACHINE_ID.to_string(),
                reloaded.find(CUSTOM_USER_MACHINE_ID).is_some(),
            )
        }
        MachineSetupCatalogKind::UserPost => {
            let dir = config_dir.join("posts");
            let mut sess = PostProfileSession::load(Some(dir.clone()), None);
            let _ = sess
                .execute(PostProfileCommand::DeleteUserPostProfile {
                    id: CUSTOM_USER_POST_ID.to_string(),
                })
                .map_err(|e| StepError::Execution(e.to_string()))?;
            let reloaded = PostProfileSession::load(Some(dir), None);
            (
                CUSTOM_USER_POST_ID.to_string(),
                reloaded.find(CUSTOM_USER_POST_ID).is_some(),
            )
        }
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

fn library_update_global_tool_and_reopen(
    config_dir: &Path,
    project_path: &Path,
    new_dia_mm: f64,
) -> Result<SurfaceCommandParityOutcome, StepError> {
    let path = config_dir.join("default.tools.toml");
    let mut sess = ToolLibrarySession::load_or_empty(path, builtin_global_tool_ids())
        .map_err(|e| StepError::Execution(e.to_string()))?;
    let updated = build_custom_shop_tool(CUSTOM_GLOBAL_TOOL_ID, new_dia_mm);
    let _ = sess
        .execute(ToolLibraryCommand::UpsertTool {
            tool: Box::new(updated),
        })
        .map_err(|e| StepError::Execution(e.to_string()))?;
    let reopened = ProjectDocument::load_from_path(project_path)
        .map_err(|e| StepError::Execution(format!("reopen project: {e}")))?;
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

fn inspect_drifted_non_destructive(
    config_dir: &Path,
    project_path: &Path,
) -> Result<SurfaceCommandParityOutcome, StepError> {
    let doc = ProjectDocument::load_from_path(project_path)
        .map_err(|e| StepError::Execution(format!("load drifted project: {e}")))?;
    let user_tools = ToolLibrarySession::load_or_empty(
        config_dir.join("default.tools.toml"),
        builtin_global_tool_ids(),
    )
    .map_err(|e| StepError::Execution(e.to_string()))?;
    let machines_dir = config_dir.join("machines");
    let machines = chip_machines::load_available_machines_in(Some(&machines_dir), None);
    let catalog = build_global_tool_catalog(
        Some(user_tools.library()),
        &machines,
        Some(doc.effective_machine_id()),
    );
    let active_machine =
        resolve_machine_definition_in(doc.effective_machine_id(), Some(&machines_dir), None).ok();
    let drift = detect_machine_library_drift(&doc, &catalog.library, active_machine.as_ref());
    let reloaded = ProjectDocument::load_from_path(project_path)
        .map_err(|e| StepError::Execution(format!("reload project: {e}")))?;
    let dia = reloaded
        .tool(&ToolId(CUSTOM_GLOBAL_TOOL_ID.to_string()))
        .map(|t| t.geometry.cutting_diameter_mm());
    let _qctx = QueryContext::empty();
    Ok(SurfaceCommandParityOutcome::MachineLibrary(
        MachineLibraryObs {
            observed_project_tool_dia_mm: dia,
            drift_report: (!drift.is_empty()).then_some(drift),
            ..Default::default()
        },
    ))
}
