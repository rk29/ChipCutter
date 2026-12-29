//! `McpDriver` execution for local automation fixture update, canonical imported-model clearance,
//! multi-setup volumetric carryover `build_gcode` with custom-post provenance warnings, filtered
//! `advisor_check`, cross-surface advisor fix scope parity, canonical JSON report DTOs, and
//! typed machine setup library commands / non-destructive drift reporting.

use std::{collections::BTreeMap, path::Path};

use chip_project::{MachineLibraryDriftReport, ProjectDocument};
use chip_tools::ToolId;
use serde_json::json;

use super::{McpDriver, McpSession, error_payload_text};
use crate::{
    driver::{
        DriverKind, not_applicable,
        surface_command_parity_types::{
            AdvisorFixScopeObs, CUSTOM_GLOBAL_TOOL_ID, CUSTOM_USER_MACHINE_ID, CUSTOM_USER_POST_ID,
            CanonicalDtoObs, MachineLibraryObs, McpParityObs, SurfaceCommandParityOutcome,
            SurfaceCommandParityRequest, seed_isolated_drifted_project_on_disk,
        },
    },
    registry::StepError,
    steps::params::{AdvisorFixScope, CanonicalDtoReportKind, MachineSetupCatalogKind},
};

impl McpDriver {
    pub(super) fn p60_execute_impl(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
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
                Err(not_applicable(DriverKind::Mcp, "cli_command_completeness"))
            }
            SurfaceCommandParityRequest::DesktopBackplotPlungeCollision
            | SurfaceCommandParityRequest::DesktopValidateMultiPartTravel
            | SurfaceCommandParityRequest::DesktopBatchExportCriticalBlocked
            | SurfaceCommandParityRequest::DesktopBatchExportUnverifiedOverride
            | SurfaceCommandParityRequest::DesktopOpenDriftedAndResync { .. }
            | SurfaceCommandParityRequest::DesktopUndoAfterDriftResync
            | SurfaceCommandParityRequest::DesktopOpenDriftedAndKeep { .. } => {
                Err(not_applicable(DriverKind::Mcp, "desktop_gui_only"))
            }
            SurfaceCommandParityRequest::McpUpdateViseClearance { new_clearance_mm } => {
                self.mcp_update_vise_clearance(project, model_files, new_clearance_mm)
            }
            SurfaceCommandParityRequest::McpAttachImportedFixtureDefaultClearance => {
                self.mcp_attach_imported_fixture_default(project, model_files)
            }
            SurfaceCommandParityRequest::McpBuildCarryoverWithCustomPost => {
                self.mcp_build_carryover_custom_post(project, model_files)
            }
            SurfaceCommandParityRequest::McpAdvisorCheckFilteredSecondOp => {
                self.mcp_advisor_check_filtered_second_op(project, model_files)
            }
            SurfaceCommandParityRequest::McpUpdateMissingFixture => {
                self.mcp_update_missing_fixture(project, model_files)
            }
            SurfaceCommandParityRequest::RunAdvisorFixScope { scope } => {
                self.mcp_advisor_fix_scope(project, model_files, scope)
            }
            SurfaceCommandParityRequest::EmitCanonicalDto { kind } => {
                self.mcp_emit_canonical_dto(project, model_files, kind)
            }
            SurfaceCommandParityRequest::LibraryCreateCustom {
                config_dir,
                catalog,
            } => mcp_library_create_custom(&config_dir, catalog),
            SurfaceCommandParityRequest::LibraryMutateBuiltin {
                config_dir,
                catalog,
            } => mcp_library_mutate_builtin(&config_dir, catalog),
            SurfaceCommandParityRequest::LibraryDeleteCustom {
                config_dir,
                catalog,
            } => mcp_library_delete_custom(&config_dir, catalog),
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
            } => mcp_update_global_tool_and_reopen(&config_dir, &project_path, new_dia_mm),
            SurfaceCommandParityRequest::InspectDriftedProjectNonDestructive {
                config_dir,
                project_path,
            } => mcp_inspect_drifted_non_destructive(&config_dir, &project_path),
        }
    }

    fn open_session_with_project(
        &mut self,
        prefix: &str,
        project: &ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<(std::path::PathBuf, McpSession), StepError> {
        let (dir, _proj_path, sess) =
            self.open_session_for_project(prefix, project, None, Some(model_files))?;
        Ok((dir, sess))
    }

    fn mcp_update_vise_clearance(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        new_clearance_mm: f64,
    ) -> Result<SurfaceCommandParityOutcome, StepError> {
        let (_dir, mut sess) =
            self.open_session_with_project("p60_mcp_vise", project, model_files)?;
        let fid = project.setups[0].fixtures[0].id.clone();
        let _ = sess.call_tool_ok(
            "workholding_add",
            json!({
                "action": "update",
                "fixture": fid,
                "margin_mm": new_clearance_mm,
            }),
        )?;
        let listed = sess.call_tool_ok("workholding_list", json!({}))?;
        let clearance = listed["setups"]
            .as_array()
            .and_then(|setups| setups.first())
            .and_then(|s| s["fixtures"].as_array())
            .or_else(|| listed["fixtures"].as_array())
            .and_then(|arr| arr.first())
            .and_then(|f| {
                f["collision_margin_mm"]
                    .as_f64()
                    .or_else(|| f["clearance_margin_mm"].as_f64())
            });
        *project = sess.read_project_manifest()?;
        Ok(SurfaceCommandParityOutcome::McpParity(McpParityObs {
            fixture_clearance_mm: clearance,
            ..Default::default()
        }))
    }

    fn mcp_attach_imported_fixture_default(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<SurfaceCommandParityOutcome, StepError> {
        let (dir, mut sess) =
            self.open_session_with_project("p60_mcp_impfix", project, model_files)?;
        let step_path = dir.join("fixture_jig.step");
        let step_text = chip_fixtures::sample_multi_feature_bracket_step(false)
            .map_err(|e| StepError::Execution(format!("build fixture step: {e}")))?;
        std::fs::write(&step_path, step_text.as_bytes())
            .map_err(|e| StepError::Execution(format!("write fixture step: {e}")))?;
        let added = sess.call_tool_ok(
            "project_models",
            json!({
                "action": "add",
                "path": step_path.display().to_string(),
                "role": "fixture",
            }),
        )?;
        let model_id = added["id"]
            .as_str()
            .or_else(|| added["model_id"].as_str())
            .ok_or_else(|| StepError::Execution("project_models add missing id".into()))?
            .to_string();
        let _ = sess.call_tool_ok(
            "workholding_add",
            json!({
                "kind": "model",
                "model_id": model_id,
                "id": "fix_default_clearance",
            }),
        )?;
        let doc = sess.read_project_manifest()?;
        let clearance = doc.setups[0]
            .fixtures
            .iter()
            .find(|f| f.id == "fix_default_clearance")
            .map(|f| f.clearance_margin.value_mm);
        *project = doc;
        Ok(SurfaceCommandParityOutcome::McpParity(McpParityObs {
            fixture_clearance_mm: clearance,
            ..Default::default()
        }))
    }

    fn mcp_build_carryover_custom_post(
        &mut self,
        project: &ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<SurfaceCommandParityOutcome, StepError> {
        let (dir, proj_path, cfg_dir) =
            self.write_project_and_models("p60_mcp_carry", project, None, Some(model_files))?;
        let posts_dir = dir.join("posts");
        std::fs::create_dir_all(&posts_dir)
            .map_err(|e| StepError::Execution(format!("mkdir posts: {e}")))?;
        let mut custom_post = chip_post::builtin_post_profiles()
            .into_iter()
            .find(|p| p.id == "grbl")
            .ok_or_else(|| StepError::Execution("missing grbl builtin".into()))?;
        custom_post.id = "custom_proj_grbl".to_string();
        custom_post.name = "Custom Project GRBL".to_string();
        let toml = custom_post
            .to_toml_string()
            .map_err(|e| StepError::Execution(format!("serialize custom post: {e}")))?;
        std::fs::write(posts_dir.join("custom_proj_grbl.post.toml"), toml)
            .map_err(|e| StepError::Execution(format!("write custom post: {e}")))?;

        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), true)?;
        let out_dir = dir.join("gcode_out");
        let build_val = sess.call_tool_ok(
            "build_gcode",
            json!({
                "output_dir": out_dir.display().to_string(),
                "resolution": "standard",
                "backend": "cpu",
                "allow_warnings": true,
            }),
        )?;
        let summary: chip_project::reports::BuildSummaryJson = serde_json::from_value(build_val)
            .map_err(|e| StepError::Execution(format!("parse BuildSummaryJson: {e}")))?;
        let simulated = !summary.simulation.is_empty();
        let all_sim_passed = simulated
            && summary
                .simulation
                .iter()
                .all(|s| s.passed && s.critical_error_count == 0);
        let setup_count = summary
            .files
            .iter()
            .map(|f| f.setup_id.as_str())
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        Ok(SurfaceCommandParityOutcome::McpParity(McpParityObs {
            carryover_setups_passed: if all_sim_passed { setup_count } else { 0 },
            carryover_used_tridexel: simulated,
            provenance_warnings: summary.warnings,
            ..Default::default()
        }))
    }

    fn mcp_advisor_check_filtered_second_op(
        &mut self,
        project: &ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<SurfaceCommandParityOutcome, StepError> {
        let (_dir, mut sess) =
            self.open_session_with_project("p60_mcp_adv_filter", project, model_files)?;
        let setup_id = project.setups[0].id.clone();
        let op2_id = project.setups[0].operations[1].id.clone();
        let val = sess.call_tool_ok(
            "advisor_check",
            json!({
                "setup": setup_id,
                "op": op2_id,
            }),
        )?;
        let op_count = val["report"]["setups"].as_array().map(|setups| {
            setups
                .iter()
                .filter_map(|s| s["operations"].as_array().map(Vec::len))
                .sum()
        });
        Ok(SurfaceCommandParityOutcome::McpParity(McpParityObs {
            filtered_op_count: op_count,
            ..Default::default()
        }))
    }

    fn mcp_update_missing_fixture(
        &mut self,
        project: &ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<SurfaceCommandParityOutcome, StepError> {
        let (_dir, mut sess) =
            self.open_session_with_project("p60_mcp_missing_fix", project, model_files)?;
        let (is_err, payload) = sess.call_tool(
            "workholding_add",
            json!({
                "action": "update",
                "fixture": "nonexistent_fixture_id",
                "margin_mm": 3.0,
            }),
        )?;
        Ok(SurfaceCommandParityOutcome::McpParity(McpParityObs {
            rejected: is_err,
            error_message: if is_err {
                error_payload_text(&payload)
            } else {
                String::new()
            },
            ..Default::default()
        }))
    }

    fn mcp_advisor_fix_scope(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        scope: AdvisorFixScope,
    ) -> Result<SurfaceCommandParityOutcome, StepError> {
        let (_dir, mut sess) =
            self.open_session_with_project("p60_mcp_advfix", project, model_files)?;
        let op_id = project.setups[0].operations[0].id.clone();
        let val = sess.call_tool_ok(
            "advisor_fix",
            json!({
                "op": op_id,
                "all": matches!(scope, AdvisorFixScope::AllSeverities),
            }),
        )?;
        let report: chip_project::reports::AdvisorFixReportJson = serde_json::from_value(val)
            .map_err(|e| StepError::Execution(format!("parse AdvisorFixReportJson: {e}")))?;
        *project = sess.read_project_manifest()?;
        Ok(SurfaceCommandParityOutcome::AdvisorFixScope(
            AdvisorFixScopeObs {
                applied_count: report.applied_count,
                remaining_warning_count: report.after_warning_count,
                remaining_critical_count: report.after_critical_count,
            },
        ))
    }

    fn mcp_emit_canonical_dto(
        &mut self,
        project: &ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        kind: CanonicalDtoReportKind,
    ) -> Result<SurfaceCommandParityOutcome, StepError> {
        let (dir, mut sess) =
            self.open_session_with_project("p60_mcp_dto", project, model_files)?;
        let (raw_json, adapter_name_present) = match kind {
            CanonicalDtoReportKind::GenerateReport
            | CanonicalDtoReportKind::ClExportBundle
            | CanonicalDtoReportKind::BuildSummary => {
                mcp_emit_gen_build_dto(&dir, &mut sess, kind)?
            }
            CanonicalDtoReportKind::AdvisorFixReport
            | CanonicalDtoReportKind::VerifyGcodeReport
            | CanonicalDtoReportKind::ProjectSimReport => {
                mcp_emit_advisor_verify_sim_dto(&mut sess, kind)?
            }
        };
        Ok(SurfaceCommandParityOutcome::CanonicalDto(CanonicalDtoObs {
            kind,
            raw_json,
            adapter_name_present,
        }))
    }
}

fn mcp_emit_gen_build_dto(
    dir: &Path,
    sess: &mut McpSession,
    kind: CanonicalDtoReportKind,
) -> Result<(String, bool), StepError> {
    match kind {
        CanonicalDtoReportKind::GenerateReport => {
            let val = sess.call_tool_ok("generate", json!({}))?;
            Ok((
                serde_json::to_string(&val)
                    .map_err(|e| StepError::Execution(format!("encode generate json: {e}")))?,
                false,
            ))
        }
        CanonicalDtoReportKind::ClExportBundle => {
            let cl_path = dir.join("cl_bundle.json");
            let _ = sess.call_tool_ok(
                "generate",
                json!({ "emit_cl_path": cl_path.display().to_string() }),
            )?;
            let raw = std::fs::read_to_string(&cl_path)
                .map_err(|e| StepError::Execution(format!("read cl_bundle.json: {e}")))?;
            Ok((raw, false))
        }
        CanonicalDtoReportKind::BuildSummary => {
            let out_dir = dir.join("build_out");
            let val = sess.call_tool_ok(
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
        _ => unreachable!(),
    }
}

fn mcp_emit_advisor_verify_sim_dto(
    sess: &mut McpSession,
    kind: CanonicalDtoReportKind,
) -> Result<(String, bool), StepError> {
    match kind {
        CanonicalDtoReportKind::AdvisorFixReport => {
            let val = sess.call_tool_ok("advisor_fix", json!({}))?;
            Ok((
                serde_json::to_string(&val)
                    .map_err(|e| StepError::Execution(format!("encode advisor json: {e}")))?,
                false,
            ))
        }
        CanonicalDtoReportKind::VerifyGcodeReport => {
            let val = sess.call_tool_ok(
                "verify_gcode",
                json!({
                    "gcode_text": "G21 G90 G54\nT1 M6\nS12000 M3\nG0 Z10\nG1 Z-1 F300\nM30\n",
                    "resolution": "standard",
                }),
            )?;
            Ok((
                serde_json::to_string(&val)
                    .map_err(|e| StepError::Execution(format!("encode verify_gcode json: {e}")))?,
                true,
            ))
        }
        CanonicalDtoReportKind::ProjectSimReport => {
            let _ = sess.call_tool_ok("generate", json!({}))?;
            let val = sess.call_tool_ok(
                "simulate",
                json!({
                    "engine": "heightmap",
                    "resolution": "standard",
                    "backend": "cpu",
                }),
            )?;
            Ok((
                serde_json::to_string(&val)
                    .map_err(|e| StepError::Execution(format!("encode simulate json: {e}")))?,
                true,
            ))
        }
        _ => unreachable!(),
    }
}

fn mcp_create_global_tool(sess: &mut McpSession) -> Result<(String, bool), StepError> {
    let _ = sess.call_tool_ok(
        "tools_manage",
        json!({
            "action": "add",
            "scope": "global",
            "id": CUSTOM_GLOBAL_TOOL_ID,
            "name": "Shop Custom 6mm Flat",
            "cutter_type": "flat",
            "diameter_mm": 6.0,
            "flute_length_mm": 16.0,
            "overall_length_mm": 50.0,
            "flutes": 3,
        }),
    )?;
    let list = sess.call_tool_ok("tools_list", json!({ "scope": "global" }))?;
    let present = list["tools"]
        .as_array()
        .is_some_and(|arr| arr.iter().any(|t| t["id"] == CUSTOM_GLOBAL_TOOL_ID));
    Ok((CUSTOM_GLOBAL_TOOL_ID.to_string(), present))
}

fn mcp_create_user_machine(sess: &mut McpSession) -> Result<(String, bool), StepError> {
    let _ = sess.call_tool_ok(
        "machines_manage",
        json!({
            "action": "clone",
            "id": "generic",
            "new_id": CUSTOM_USER_MACHINE_ID,
            "name": "Shop Custom Mill",
        }),
    )?;
    let list = sess.call_tool_ok("machines_manage", json!({ "action": "list" }))?;
    let present = list["machines"]
        .as_array()
        .is_some_and(|arr| arr.iter().any(|m| m["id"] == CUSTOM_USER_MACHINE_ID));
    Ok((CUSTOM_USER_MACHINE_ID.to_string(), present))
}

fn mcp_create_user_post(sess: &mut McpSession) -> Result<(String, bool), StepError> {
    let _ = sess.call_tool_ok(
        "posts_manage",
        json!({
            "action": "clone",
            "id": "grbl",
            "new_id": CUSTOM_USER_POST_ID,
            "name": "Shop Custom GRBL",
        }),
    )?;
    let list = sess.call_tool_ok("posts_manage", json!({ "action": "list" }))?;
    let present = list["posts"]
        .as_array()
        .is_some_and(|arr| arr.iter().any(|p| p["id"] == CUSTOM_USER_POST_ID));
    Ok((CUSTOM_USER_POST_ID.to_string(), present))
}

fn mcp_library_create_custom(
    config_dir: &Path,
    catalog: MachineSetupCatalogKind,
) -> Result<SurfaceCommandParityOutcome, StepError> {
    let mut sess = McpSession::start(None, Some(config_dir.to_path_buf()), true)?;
    let (entry_id, entry_present) = match catalog {
        MachineSetupCatalogKind::GlobalTool => mcp_create_global_tool(&mut sess)?,
        MachineSetupCatalogKind::UserMachine => mcp_create_user_machine(&mut sess)?,
        MachineSetupCatalogKind::UserPost => mcp_create_user_post(&mut sess)?,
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

fn mcp_library_mutate_builtin(
    config_dir: &Path,
    catalog: MachineSetupCatalogKind,
) -> Result<SurfaceCommandParityOutcome, StepError> {
    let mut sess = McpSession::start(None, Some(config_dir.to_path_buf()), true)?;
    let (is_err, payload) = match catalog {
        MachineSetupCatalogKind::GlobalTool => {
            let builtin_id = chip_tools::default_starter_tool_library().tools[0]
                .id
                .0
                .clone();
            sess.call_tool(
                "tools_manage",
                json!({
                    "action": "remove",
                    "scope": "global",
                    "tool": builtin_id,
                }),
            )?
        }
        MachineSetupCatalogKind::UserMachine => sess.call_tool(
            "machines_manage",
            json!({
                "action": "delete",
                "id": "generic",
            }),
        )?,
        MachineSetupCatalogKind::UserPost => sess.call_tool(
            "posts_manage",
            json!({
                "action": "delete",
                "id": "grbl",
            }),
        )?,
    };
    let err = if is_err {
        error_payload_text(&payload)
    } else {
        String::new()
    };
    let low = err.to_ascii_lowercase();
    let rejected_read_only = is_err && (low.contains("read-only") || low.contains("built-in"));
    Ok(SurfaceCommandParityOutcome::MachineLibrary(
        MachineLibraryObs {
            catalog_kind: Some(catalog),
            rejected_read_only,
            error_message: err,
            ..Default::default()
        },
    ))
}

fn mcp_delete_global_tool(sess: &mut McpSession) -> Result<(String, bool), StepError> {
    let _ = sess.call_tool_ok(
        "tools_manage",
        json!({
            "action": "remove",
            "scope": "global",
            "tool": CUSTOM_GLOBAL_TOOL_ID,
        }),
    )?;
    let list = sess.call_tool_ok("tools_list", json!({ "scope": "global" }))?;
    let present = list["tools"]
        .as_array()
        .is_some_and(|arr| arr.iter().any(|t| t["id"] == CUSTOM_GLOBAL_TOOL_ID));
    Ok((CUSTOM_GLOBAL_TOOL_ID.to_string(), present))
}

fn mcp_delete_user_machine(sess: &mut McpSession) -> Result<(String, bool), StepError> {
    let _ = sess.call_tool_ok(
        "machines_manage",
        json!({
            "action": "delete",
            "id": CUSTOM_USER_MACHINE_ID,
        }),
    )?;
    let list = sess.call_tool_ok("machines_manage", json!({ "action": "list" }))?;
    let present = list["machines"]
        .as_array()
        .is_some_and(|arr| arr.iter().any(|m| m["id"] == CUSTOM_USER_MACHINE_ID));
    Ok((CUSTOM_USER_MACHINE_ID.to_string(), present))
}

fn mcp_delete_user_post(sess: &mut McpSession) -> Result<(String, bool), StepError> {
    let _ = sess.call_tool_ok(
        "posts_manage",
        json!({
            "action": "delete",
            "id": CUSTOM_USER_POST_ID,
        }),
    )?;
    let list = sess.call_tool_ok("posts_manage", json!({ "action": "list" }))?;
    let present = list["posts"]
        .as_array()
        .is_some_and(|arr| arr.iter().any(|p| p["id"] == CUSTOM_USER_POST_ID));
    Ok((CUSTOM_USER_POST_ID.to_string(), present))
}

fn mcp_library_delete_custom(
    config_dir: &Path,
    catalog: MachineSetupCatalogKind,
) -> Result<SurfaceCommandParityOutcome, StepError> {
    let mut sess = McpSession::start(None, Some(config_dir.to_path_buf()), true)?;
    let (entry_id, entry_present) = match catalog {
        MachineSetupCatalogKind::GlobalTool => mcp_delete_global_tool(&mut sess)?,
        MachineSetupCatalogKind::UserMachine => mcp_delete_user_machine(&mut sess)?,
        MachineSetupCatalogKind::UserPost => mcp_delete_user_post(&mut sess)?,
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

fn mcp_update_global_tool_and_reopen(
    config_dir: &Path,
    project_path: &Path,
    new_dia_mm: f64,
) -> Result<SurfaceCommandParityOutcome, StepError> {
    let mut sess = McpSession::start(None, Some(config_dir.to_path_buf()), true)?;
    let _ = sess.call_tool_ok(
        "tools_manage",
        json!({
            "action": "edit",
            "scope": "global",
            "tool": CUSTOM_GLOBAL_TOOL_ID,
            "diameter_mm": new_dia_mm,
        }),
    )?;
    let _ = sess.call_tool_ok(
        "project_open",
        json!({ "path": project_path.display().to_string() }),
    )?;
    let doc = sess.read_project_manifest()?;
    let dia = doc
        .tool(&ToolId(CUSTOM_GLOBAL_TOOL_ID.to_string()))
        .map(|t| t.geometry.cutting_diameter_mm());
    Ok(SurfaceCommandParityOutcome::MachineLibrary(
        MachineLibraryObs {
            observed_project_tool_dia_mm: dia,
            ..Default::default()
        },
    ))
}

fn mcp_inspect_drifted_non_destructive(
    config_dir: &Path,
    project_path: &Path,
) -> Result<SurfaceCommandParityOutcome, StepError> {
    let mut sess = McpSession::start(None, Some(config_dir.to_path_buf()), true)?;
    let open_val = sess.call_tool_ok(
        "project_open",
        json!({ "path": project_path.display().to_string() }),
    )?;
    let drift_report: Option<MachineLibraryDriftReport> = open_val
        .get("machine_library_drift")
        .filter(|v| !v.is_null())
        .map(|v| serde_json::from_value(v.clone()))
        .transpose()
        .map_err(|e| StepError::Execution(format!("parse machine_library_drift: {e}")))?;
    let on_disk = ProjectDocument::load_from_path(project_path)
        .map_err(|e| StepError::Execution(format!("reload on disk: {e}")))?;
    let dia = on_disk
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
