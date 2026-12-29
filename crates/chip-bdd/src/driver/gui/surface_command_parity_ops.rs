//! `GuiDriver` execution for cross-surface advisor severity scope parity, Embedded GUI MCP
//! canonical JSON report DTOs (including `simulate(all_setups=false)` full metrics &
//! `adapter_name`), desktop backplot error tally, active-machine multi-part invariant validation,
//! `Export All Setups…` simulation safety gates, typed machine setup library commands, and
//! interactive `ModalShell` load-time drift prompt (`Re-Sync from Machine Setup` / `Keep Project
//! Values` / standalone Undo).

use std::{collections::BTreeMap, path::Path, time::Duration};

use chip_cad::CadDocument;
use chip_cam::{MachinabilitySeverity, OperationStatus};
use chip_gui::panels::gcode_preview::ExportSafetyGateVerdict;
use chip_project::{
    ProjectDocument, ToolpathCache, create_private_temp_extract_dir, reports::ProjectSimReportJson,
};
use chip_sim::{SimComputeBackendChoice, SimEngineKind, SimResolution, SimVerificationConfig};
use chip_tools::{
    ToolId, ToolLibraryCommand, ToolLibraryError, preset_store::with_config_dir_override,
};
use serde_json::{Value, json};

use super::GuiDriver;
use crate::{
    builders::gui_harness::new_headless_app,
    driver::{
        DriverKind, mcp_shared, not_applicable,
        surface_command_parity_types::{
            AdvisorFixScopeObs, CUSTOM_GLOBAL_TOOL_ID, CUSTOM_USER_MACHINE_ID, CUSTOM_USER_POST_ID,
            CanonicalDtoObs, DesktopSafetyGateObs, MachineLibraryObs, SurfaceCommandParityOutcome,
            SurfaceCommandParityRequest, build_custom_shop_tool,
            seed_isolated_drifted_project_on_disk,
        },
    },
    registry::StepError,
    steps::params::{AdvisorFixScope, CanonicalDtoReportKind, MachineSetupCatalogKind},
};

impl GuiDriver {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn p60_execute_impl(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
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
            | SurfaceCommandParityRequest::CliCompletenessFault { .. } => {
                Err(not_applicable(DriverKind::Gui, "cli_command_completeness"))
            }
            SurfaceCommandParityRequest::McpUpdateViseClearance { .. }
            | SurfaceCommandParityRequest::McpAttachImportedFixtureDefaultClearance
            | SurfaceCommandParityRequest::McpBuildCarryoverWithCustomPost
            | SurfaceCommandParityRequest::McpAdvisorCheckFilteredSecondOp
            | SurfaceCommandParityRequest::McpUpdateMissingFixture => {
                Err(not_applicable(DriverKind::Gui, "mcp_automation_parity"))
            }
            SurfaceCommandParityRequest::InspectDriftedProjectNonDestructive { .. } => Err(
                not_applicable(DriverKind::Gui, "cli_mcp_non_destructive_drift"),
            ),
            SurfaceCommandParityRequest::RunAdvisorFixScope { scope } => self
                .gui_advisor_fix_scope(project, model_files, cad_doc, cad_revision, cache, scope),
            SurfaceCommandParityRequest::EmitCanonicalDto { kind } => self.gui_emit_canonical_dto(
                project,
                model_files,
                cad_doc,
                cad_revision,
                cache,
                kind,
            ),
            SurfaceCommandParityRequest::DesktopBackplotPlungeCollision => {
                self.gui_backplot_plunge_collision()
            }
            SurfaceCommandParityRequest::DesktopValidateMultiPartTravel => self
                .gui_validate_multipart_travel(project, model_files, cad_doc, cad_revision, cache),
            SurfaceCommandParityRequest::DesktopBatchExportCriticalBlocked => self
                .gui_batch_export_critical_blocked(
                    project,
                    model_files,
                    cad_doc,
                    cad_revision,
                    cache,
                ),
            SurfaceCommandParityRequest::DesktopBatchExportUnverifiedOverride => self
                .gui_batch_export_unverified_override(
                    project,
                    model_files,
                    cad_doc,
                    cad_revision,
                    cache,
                ),
            SurfaceCommandParityRequest::LibraryCreateCustom {
                config_dir,
                catalog,
            } => self.gui_library_create_custom(&config_dir, catalog),
            SurfaceCommandParityRequest::LibraryMutateBuiltin {
                config_dir,
                catalog,
            } => self.gui_library_mutate_builtin(&config_dir, catalog),
            SurfaceCommandParityRequest::LibraryDeleteCustom {
                config_dir,
                catalog,
            } => self.gui_library_delete_custom(&config_dir, catalog),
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
            } => self.gui_update_global_tool_and_reopen(&config_dir, &project_path, new_dia_mm),
            SurfaceCommandParityRequest::DesktopOpenDriftedAndResync {
                config_dir,
                project_path,
            } => self.gui_open_drifted_and_resync(&config_dir, &project_path),
            SurfaceCommandParityRequest::DesktopUndoAfterDriftResync => {
                self.gui_undo_after_drift_resync()
            }
            SurfaceCommandParityRequest::DesktopOpenDriftedAndKeep {
                config_dir,
                project_path,
            } => self.gui_open_drifted_and_keep(&config_dir, &project_path),
        }
    }

    fn install_scene_for_p60(
        &mut self,
        project: &ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        cad_doc: Option<&CadDocument>,
        cad_revision: u64,
        cache: &ToolpathCache,
    ) -> Result<(), StepError> {
        let empty = CadDocument::empty();
        let cad = cad_doc.unwrap_or(&empty);
        let extra = (!model_files.is_empty()).then_some(model_files);
        self.install_scene_or_multimodel_for_driver(project, cad, cad_revision, cache, 0, extra)
    }

    fn gui_advisor_fix_scope(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        cad_doc: Option<&CadDocument>,
        cad_revision: u64,
        cache: &ToolpathCache,
        scope: AdvisorFixScope,
    ) -> Result<SurfaceCommandParityOutcome, StepError> {
        self.install_scene_for_p60(project, model_files, cad_doc, cad_revision, cache)?;
        let before = self.app.analyze_machinability_headless(None);
        let include_non_critical = matches!(scope, AdvisorFixScope::AllSeverities);
        let mut applied = 0usize;
        for (setup_idx, setup_rep) in before.setups.iter().enumerate() {
            for (op_idx, op_rep) in setup_rep.operations.iter().enumerate() {
                for finding in &op_rep.findings {
                    if !include_non_critical && finding.severity != MachinabilitySeverity::Critical
                    {
                        continue;
                    }
                    if let Some(fix) = &finding.suggested_fix
                        && self
                            .app
                            .apply_machinability_fix_headless(setup_idx, op_idx, fix)
                            .is_ok()
                    {
                        applied += 1;
                    }
                }
            }
        }
        let after = self.app.analyze_machinability_headless(None);
        *project = self.app.project().clone();
        Ok(SurfaceCommandParityOutcome::AdvisorFixScope(
            AdvisorFixScopeObs {
                applied_count: applied,
                remaining_warning_count: after.warning_count,
                remaining_critical_count: after.critical_count,
            },
        ))
    }

    fn gui_emit_canonical_dto(
        &mut self,
        project: &ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        cad_doc: Option<&CadDocument>,
        cad_revision: u64,
        cache: &ToolpathCache,
        kind: CanonicalDtoReportKind,
    ) -> Result<SurfaceCommandParityOutcome, StepError> {
        self.install_scene_for_p60(project, model_files, cad_doc, cad_revision, cache)?;
        let ctx = self.ctx.clone();
        let addr = self
            .app
            .start_embedded_mcp_server(&ctx, chip_mcp::HttpServerConfig::loopback(0))
            .map_err(|e| StepError::Execution(format!("start GUI MCP server: {e}")))?;
        let host = format!("127.0.0.1:{}", addr.port());
        let tmp_dir = create_private_temp_extract_dir("chipcutter_bdd_gui_dto")
            .map_err(|e| StepError::Execution(format!("temp dir: {e}")))?;

        let result = gui_call_canonical_dto(&mut self.app, &ctx, addr, &host, &tmp_dir, kind);
        self.app.stop_embedded_mcp_server();
        let _ = std::fs::remove_dir_all(&tmp_dir);
        let (raw_json, adapter_name_present) = result?;
        Ok(SurfaceCommandParityOutcome::CanonicalDto(CanonicalDtoObs {
            kind,
            raw_json,
            adapter_name_present,
        }))
    }

    fn gui_backplot_plunge_collision(&mut self) -> Result<SurfaceCommandParityOutcome, StepError> {
        let (ctx, mut app) = new_headless_app();
        let bad_gcode =
            "G21 G90 G54\nT1 M6\nS12000 M3\nG0 X0 Y0 Z10\nG0 Z-5\nG1 X20 F500\nG0 Z10\nM30\n";
        app.backplot_mut().engine = SimEngineKind::Heightmap;
        app.backplot_mut().resolution = SimResolution::Standard;
        app.backplot_mut().backend_choice = SimComputeBackendChoice::Cpu;
        app.open_gcode_backplot_text_headless(
            "plunge_crash.nc".to_string(),
            bad_gcode.to_string(),
            &ctx,
        );
        app.wait_for_backplot_settled(&ctx, Duration::from_secs(20))
            .map_err(StepError::Execution)?;
        let report = app
            .backplot()
            .last_report
            .as_ref()
            .ok_or_else(|| StepError::Execution("missing backplot report".into()))?;
        let err_count = report
            .sim_result
            .as_ref()
            .map_or(0, |r| r.critical_error_count());
        Ok(SurfaceCommandParityOutcome::DesktopSafetyGate(
            DesktopSafetyGateObs {
                backplot_sim_error_count: err_count,
                ..Default::default()
            },
        ))
    }

    fn gui_validate_multipart_travel(
        &mut self,
        project: &ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        cad_doc: Option<&CadDocument>,
        cad_revision: u64,
        cache: &ToolpathCache,
    ) -> Result<SurfaceCommandParityOutcome, StepError> {
        self.install_scene_for_p60(project, model_files, cad_doc, cad_revision, cache)?;
        let rep = self.app.validate_active_project_headless(None, None);
        let messages: Vec<String> = rep
            .diagnostics
            .iter()
            .map(|d| format!("{}: {}", d.scope, d.message))
            .collect();
        Ok(SurfaceCommandParityOutcome::DesktopSafetyGate(
            DesktopSafetyGateObs {
                validation_messages: messages,
                ..Default::default()
            },
        ))
    }

    fn gui_batch_export_critical_blocked(
        &mut self,
        project: &ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        cad_doc: Option<&CadDocument>,
        cad_revision: u64,
        cache: &ToolpathCache,
    ) -> Result<SurfaceCommandParityOutcome, StepError> {
        self.install_scene_for_p60(project, model_files, cad_doc, cad_revision, cache)?;
        let ctx = self.ctx.clone();
        self.app
            .generate_filtered_and_wait_headless(&ctx, None, None, Duration::from_secs(20))
            .map_err(StepError::Execution)?;
        let _ = self
            .app
            .simulate_setup_and_wait_headless(
                &ctx,
                0,
                SimEngineKind::Heightmap,
                SimResolution::Standard,
                SimVerificationConfig::default(),
                Duration::from_secs(20),
            )
            .map_err(StepError::Execution)?;
        let verdict = self
            .app
            .gate_batch_export_headless()
            .map_err(StepError::Execution)?;
        let blocked = matches!(verdict, ExportSafetyGateVerdict::BlockCriticalErrors { .. });
        Ok(SurfaceCommandParityOutcome::DesktopSafetyGate(
            DesktopSafetyGateObs {
                export_blocked: blocked,
                ..Default::default()
            },
        ))
    }

    fn gui_batch_export_unverified_override(
        &mut self,
        project: &ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        cad_doc: Option<&CadDocument>,
        cad_revision: u64,
        cache: &ToolpathCache,
    ) -> Result<SurfaceCommandParityOutcome, StepError> {
        self.install_scene_for_p60(project, model_files, cad_doc, cad_revision, cache)?;
        let ctx = self.ctx.clone();
        self.app
            .generate_filtered_and_wait_headless(&ctx, None, None, Duration::from_secs(20))
            .map_err(StepError::Execution)?;
        let tmp_dir = create_private_temp_extract_dir("chipcutter_bdd_gui_batch")
            .map_err(|e| StepError::Execution(format!("temp dir: {e}")))?;
        let verdict = self
            .app
            .gate_batch_export_headless()
            .map_err(StepError::Execution)?;
        let warned = matches!(verdict, ExportSafetyGateVerdict::WarnUnverified { .. });
        let summary = self
            .app
            .override_batch_export_all_setups_headless(&tmp_dir)
            .map_err(StepError::Execution)?;
        let file_count = summary.total_files_written;
        let _ = std::fs::remove_dir_all(&tmp_dir);
        Ok(SurfaceCommandParityOutcome::DesktopSafetyGate(
            DesktopSafetyGateObs {
                export_unverified_warning_recorded: warned,
                exported_file_count: file_count,
                ..Default::default()
            },
        ))
    }

    fn gui_library_create_custom(
        &mut self,
        config_dir: &Path,
        catalog: MachineSetupCatalogKind,
    ) -> Result<SurfaceCommandParityOutcome, StepError> {
        let (entry_id, entry_present) = match catalog {
            MachineSetupCatalogKind::GlobalTool => {
                let tool = build_custom_shop_tool(CUSTOM_GLOBAL_TOOL_ID, 6.0);
                self.app
                    .execute_tool_library_command(ToolLibraryCommand::UpsertTool {
                        tool: Box::new(tool),
                    })
                    .map_err(|e| StepError::Execution(e.to_string()))?;
                let present = self
                    .app
                    .global_tools()
                    .tool(&ToolId(CUSTOM_GLOBAL_TOOL_ID.to_string()))
                    .is_some();
                (CUSTOM_GLOBAL_TOOL_ID.to_string(), present)
            }
            MachineSetupCatalogKind::UserMachine => {
                let m_dir = config_dir.join("machines");
                let _ = self
                    .app
                    .clone_machine_headless(
                        "generic",
                        CUSTOM_USER_MACHINE_ID,
                        "Shop Custom Mill",
                        &m_dir,
                    )
                    .map_err(|e| StepError::Execution(e.to_string()))?;
                let present = self
                    .app
                    .load_available_machines_headless(&m_dir)
                    .iter()
                    .any(|m| m.id == CUSTOM_USER_MACHINE_ID);
                (CUSTOM_USER_MACHINE_ID.to_string(), present)
            }
            MachineSetupCatalogKind::UserPost => {
                let p_dir = config_dir.join("posts");
                let _ = self
                    .app
                    .clone_post_profile_headless(
                        "grbl",
                        CUSTOM_USER_POST_ID,
                        "Shop Custom GRBL",
                        &p_dir,
                    )
                    .map_err(|e| StepError::Execution(e.to_string()))?;
                let present = self
                    .app
                    .load_available_post_profiles_headless(&p_dir)
                    .iter()
                    .any(|p| p.id == CUSTOM_USER_POST_ID);
                (CUSTOM_USER_POST_ID.to_string(), present)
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

    fn gui_library_mutate_builtin(
        &mut self,
        config_dir: &Path,
        catalog: MachineSetupCatalogKind,
    ) -> Result<SurfaceCommandParityOutcome, StepError> {
        let (rejected_read_only, error_message) = match catalog {
            MachineSetupCatalogKind::GlobalTool => {
                let builtin_id = chip_tools::default_starter_tool_library().tools[0]
                    .id
                    .clone();
                match self
                    .app
                    .execute_tool_library_command(ToolLibraryCommand::DeleteTool {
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
                let m_dir = config_dir.join("machines");
                match self.app.delete_machine_headless("generic", &m_dir) {
                    Err(chip_machines::MachineStorageError::BuiltInReadOnly { id }) => {
                        (true, format!("built-in machine '{id}' is read-only"))
                    }
                    Err(other) => (false, other.to_string()),
                    Ok(()) => (false, "unexpectedly succeeded".to_string()),
                }
            }
            MachineSetupCatalogKind::UserPost => {
                let p_dir = config_dir.join("posts");
                match self.app.delete_post_profile_headless("grbl", &p_dir) {
                    Err(chip_post::PostError::BuiltInReadOnly { id }) => {
                        (true, format!("built-in post '{id}' is read-only"))
                    }
                    Err(other) => (false, other.to_string()),
                    Ok(()) => (false, "unexpectedly succeeded".to_string()),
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

    fn gui_library_delete_custom(
        &mut self,
        config_dir: &Path,
        catalog: MachineSetupCatalogKind,
    ) -> Result<SurfaceCommandParityOutcome, StepError> {
        let (entry_id, entry_present) = match catalog {
            MachineSetupCatalogKind::GlobalTool => {
                self.app
                    .execute_tool_library_command(ToolLibraryCommand::DeleteTool {
                        tool_id: ToolId(CUSTOM_GLOBAL_TOOL_ID.to_string()),
                    })
                    .map_err(|e| StepError::Execution(e.to_string()))?;
                let present = self
                    .app
                    .global_tools()
                    .tool(&ToolId(CUSTOM_GLOBAL_TOOL_ID.to_string()))
                    .is_some();
                (CUSTOM_GLOBAL_TOOL_ID.to_string(), present)
            }
            MachineSetupCatalogKind::UserMachine => {
                let m_dir = config_dir.join("machines");
                self.app
                    .delete_machine_headless(CUSTOM_USER_MACHINE_ID, &m_dir)
                    .map_err(|e| StepError::Execution(e.to_string()))?;
                let present = self
                    .app
                    .load_available_machines_headless(&m_dir)
                    .iter()
                    .any(|m| m.id == CUSTOM_USER_MACHINE_ID);
                (CUSTOM_USER_MACHINE_ID.to_string(), present)
            }
            MachineSetupCatalogKind::UserPost => {
                let p_dir = config_dir.join("posts");
                self.app
                    .delete_post_profile_headless(CUSTOM_USER_POST_ID, &p_dir)
                    .map_err(|e| StepError::Execution(e.to_string()))?;
                let present = self
                    .app
                    .load_available_post_profiles_headless(&p_dir)
                    .iter()
                    .any(|p| p.id == CUSTOM_USER_POST_ID);
                (CUSTOM_USER_POST_ID.to_string(), present)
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

    fn gui_update_global_tool_and_reopen(
        &mut self,
        _config_dir: &Path,
        project_path: &Path,
        new_dia_mm: f64,
    ) -> Result<SurfaceCommandParityOutcome, StepError> {
        let updated = build_custom_shop_tool(CUSTOM_GLOBAL_TOOL_ID, new_dia_mm);
        self.app
            .execute_tool_library_command(ToolLibraryCommand::UpsertTool {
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

    fn load_updated_global_tools_into_app(&mut self, config_dir: &Path) -> Result<(), StepError> {
        let lib =
            chip_tools::load_user_global_tool_library_from(&config_dir.join("default.tools.toml"))
                .map_err(|e| StepError::Execution(format!("load updated global tools: {e}")))?;
        self.app
            .execute_tool_library_command(ToolLibraryCommand::ImportTools {
                tools: lib.tools,
                overwrite_existing: true,
            })
            .map_err(|e| StepError::Execution(e.to_string()))?;
        Ok(())
    }

    fn gui_open_drifted_and_resync(
        &mut self,
        config_dir: &Path,
        project_path: &Path,
    ) -> Result<SurfaceCommandParityOutcome, StepError> {
        let (ctx, app) = new_headless_app();
        self.ctx = ctx.clone();
        self.app = app;
        self.load_updated_global_tools_into_app(config_dir)?;
        with_config_dir_override(config_dir, || {
            self.app.open_project_file(project_path, ctx.clone());
        });
        let prompt_shown = self.app.pending_machine_drift_prompt().is_some();
        let confirmed = self.app.confirm_machine_drift_resync(&ctx);
        if !prompt_shown || !confirmed {
            return Err(StepError::Execution(format!(
                "drift prompt did not open or confirm (shown={prompt_shown}, confirmed={confirmed})"
            )));
        }
        let dia = self
            .app
            .project()
            .tool(&ToolId(CUSTOM_GLOBAL_TOOL_ID.to_string()))
            .map(|t| t.geometry.cutting_diameter_mm());
        let op_dirty = self
            .app
            .project()
            .setups
            .first()
            .and_then(|s| s.operations.first())
            .is_some_and(|op| op.runtime_status == OperationStatus::Dirty);
        Ok(SurfaceCommandParityOutcome::MachineLibrary(
            MachineLibraryObs {
                observed_project_tool_dia_mm: dia,
                dependent_op_dirty: op_dirty,
                pending_edit_history_len: self.app.undo_len(),
                drift_prompt_shown: prompt_shown,
                ..Default::default()
            },
        ))
    }

    fn gui_undo_after_drift_resync(&mut self) -> Result<SurfaceCommandParityOutcome, StepError> {
        self.app.undo();
        let dia = self
            .app
            .project()
            .tool(&ToolId(CUSTOM_GLOBAL_TOOL_ID.to_string()))
            .map(|t| t.geometry.cutting_diameter_mm());
        Ok(SurfaceCommandParityOutcome::MachineLibrary(
            MachineLibraryObs {
                observed_project_tool_dia_mm: dia,
                pending_edit_history_len: self.app.undo_len(),
                ..Default::default()
            },
        ))
    }

    fn gui_open_drifted_and_keep(
        &mut self,
        config_dir: &Path,
        project_path: &Path,
    ) -> Result<SurfaceCommandParityOutcome, StepError> {
        let (ctx, app) = new_headless_app();
        self.ctx = ctx.clone();
        self.app = app;
        self.load_updated_global_tools_into_app(config_dir)?;
        with_config_dir_override(config_dir, || {
            self.app.open_project_file(project_path, ctx.clone());
        });
        let prompt_shown = self.app.pending_machine_drift_prompt().is_some();
        let kept = self.app.keep_project_values_on_drift(&ctx);
        if !prompt_shown || !kept {
            return Err(StepError::Execution(format!(
                "drift prompt did not open or dismiss (shown={prompt_shown}, kept={kept})"
            )));
        }
        let dia = self
            .app
            .project()
            .tool(&ToolId(CUSTOM_GLOBAL_TOOL_ID.to_string()))
            .map(|t| t.geometry.cutting_diameter_mm());
        Ok(SurfaceCommandParityOutcome::MachineLibrary(
            MachineLibraryObs {
                observed_project_tool_dia_mm: dia,
                pending_edit_history_len: self.app.undo_len(),
                drift_prompt_shown: prompt_shown,
                ..Default::default()
            },
        ))
    }
}

fn gui_http_tool_ok(
    app: &mut chip_gui::app::ChipCutterApp,
    ctx: &egui::Context,
    addr: std::net::SocketAddr,
    host: &str,
    id: i64,
    tool_name: &str,
    args: Value,
) -> Result<Value, StepError> {
    let h = host.to_string();
    let tn = tool_name.to_string();
    let res = mcp_shared::run_with_gui_mcp_pump(app, ctx, move || {
        mcp_shared::http_call_tool(addr, &h, None, id, &tn, args)
    })?;
    match res {
        (false, payload) => Ok(payload),
        (true, payload) => Err(StepError::Execution(format!(
            "GUI MCP '{tool_name}' returned error: {payload}"
        ))),
    }
}

fn gui_call_canonical_dto(
    app: &mut chip_gui::app::ChipCutterApp,
    ctx: &egui::Context,
    addr: std::net::SocketAddr,
    host: &str,
    tmp_dir: &Path,
    kind: CanonicalDtoReportKind,
) -> Result<(String, bool), StepError> {
    match kind {
        CanonicalDtoReportKind::GenerateReport => {
            let val = gui_http_tool_ok(app, ctx, addr, host, 1, "generate", json!({}))?;
            Ok((
                serde_json::to_string(&val)
                    .map_err(|e| StepError::Execution(format!("encode generate json: {e}")))?,
                false,
            ))
        }
        CanonicalDtoReportKind::ClExportBundle => {
            let cl_path = tmp_dir.join("bundle.cl.json");
            let _ = gui_http_tool_ok(
                app,
                ctx,
                addr,
                host,
                2,
                "generate",
                json!({ "emit_cl_path": cl_path.display().to_string() }),
            )?;
            let raw = std::fs::read_to_string(&cl_path)
                .map_err(|e| StepError::Execution(format!("read cl bundle: {e}")))?;
            Ok((raw, false))
        }
        CanonicalDtoReportKind::BuildSummary => {
            let out_dir = tmp_dir.join("build_out");
            let val = gui_http_tool_ok(
                app,
                ctx,
                addr,
                host,
                3,
                "build_gcode",
                json!({
                    "output_dir": out_dir.display().to_string(),
                    "skip_sim": true,
                }),
            )?;
            Ok((
                serde_json::to_string(&val)
                    .map_err(|e| StepError::Execution(format!("encode build json: {e}")))?,
                false,
            ))
        }
        CanonicalDtoReportKind::AdvisorFixReport => {
            let val = gui_http_tool_ok(app, ctx, addr, host, 4, "advisor_fix", json!({}))?;
            Ok((
                serde_json::to_string(&val)
                    .map_err(|e| StepError::Execution(format!("encode advisor json: {e}")))?,
                false,
            ))
        }
        CanonicalDtoReportKind::VerifyGcodeReport => {
            let val = gui_http_tool_ok(
                app,
                ctx,
                addr,
                host,
                5,
                "verify_gcode",
                json!({
                    "gcode_text": "G21 G90 G54\nT1 M6\nS12000 M3\nG0 Z10\nG1 Z-1 F300\nM30\n",
                    "resolution": "standard",
                }),
            )?;
            Ok((
                serde_json::to_string(&val)
                    .map_err(|e| StepError::Execution(format!("encode verify json: {e}")))?,
                true,
            ))
        }
        CanonicalDtoReportKind::ProjectSimReport => {
            let _ = gui_http_tool_ok(app, ctx, addr, host, 6, "generate", json!({}))?;
            let val = gui_http_tool_ok(
                app,
                ctx,
                addr,
                host,
                7,
                "simulate",
                json!({
                    "all_setups": false,
                    "engine": "heightmap",
                    "resolution": "standard",
                    "backend": "cpu",
                }),
            )?;
            let parsed: ProjectSimReportJson =
                serde_json::from_value(val.clone()).map_err(|e| {
                    StepError::Execution(format!("parse GUI ProjectSimReportJson: {e}"))
                })?;
            let adapter_ok = parsed
                .setups
                .first()
                .is_some_and(|s| !s.backend.adapter_name.trim().is_empty());
            Ok((
                serde_json::to_string(&val)
                    .map_err(|e| StepError::Execution(format!("encode sim json: {e}")))?,
                adapter_ok,
            ))
        }
    }
}
