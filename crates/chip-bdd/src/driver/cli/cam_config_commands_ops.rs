//! Phase 55 (`p55-m5`) `CliDriver` implementations exercising real `chipcutter` CLI commands
//! (`setup set-stock|set-wcs|set-rotary|set-post|set-target-bodies`,
//! `keepout add|edit|remove|unlink|apply-to-setup`, `op add|edit|select`, `tools add-preset`,
//! and `advisor fix`) over scoped temp workspaces.

use std::collections::{BTreeMap, HashMap, HashSet};

use chip_cam::OperationStatus;
use chip_project::{AdvisorFixReportJson, ProjectDocument};
use chip_tools::{CutterGeometry, Tool, default_starter_tool_library};
use serde::Deserialize;

use super::{CliDriver, parse_cli_json, run_cli, run_cli_ok};
use crate::{
    driver::{
        DriverKind,
        cam_config_commands_types::{
            CamConfigCommandOutcome, CamConfigCommandRequest, OperationConfigSnapshot,
            P55KeepOutFaultObs, P55OpFaultObs, P55SetupFaultObs, SetupConfigSnapshot,
            snapshot_keepout_list,
        },
        not_applicable,
    },
    registry::StepError,
    steps::params::{
        KeepOutChange, KeepOutFault, OpConfigFault, SetupConfigChange, SetupConfigFault,
    },
};

#[derive(Debug, Deserialize)]
struct CliInvalidationResp {
    #[serde(default)]
    invalidated_setup_ids: Vec<String>,
    #[serde(default)]
    invalidated_op_ids: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct CliKeepOutAddResp {
    keepout: CliKeepOutId,
}

#[derive(Debug, Deserialize)]
struct CliKeepOutId {
    id: String,
}

#[derive(Debug, Deserialize)]
struct CliToolsAddPresetResp {
    preset: CliPresetId,
}

#[derive(Debug, Deserialize)]
struct CliPresetId {
    id: String,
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

fn first_builtin_drill_id() -> Result<String, StepError> {
    default_starter_tool_library()
        .tools
        .into_iter()
        .find(|t| matches!(t.geometry, CutterGeometry::TwistDrill { .. }))
        .map(|t| t.id.0)
        .ok_or_else(|| StepError::Execution("starter library missing drill tool".to_string()))
}

impl CliDriver {
    pub(super) fn p55_execute_impl(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        req: CamConfigCommandRequest,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        match req {
            CamConfigCommandRequest::Undo => Err(not_applicable(
                DriverKind::Cli,
                "standalone CLI invocations are stateless and do not maintain an interactive Undo stack",
            )),
            CamConfigCommandRequest::PromoteLocalKeepOutToShared { .. } => Err(not_applicable(
                DriverKind::Cli,
                "chipcutter CLI does not expose interactive local-to-shared keep-out promotion",
            )),
            CamConfigCommandRequest::DetachSharedKeepOutToLocal { .. } => Err(not_applicable(
                DriverKind::Cli,
                "chipcutter CLI does not expose interactive shared-to-local keep-out detachment",
            )),
            CamConfigCommandRequest::ConfigureRelativeCylindricalStock {
                setup_idx,
                radial_allowance_mm,
                axial_allowance_mm,
            } => self.p55_cli_rel_cyl_stock(
                project,
                model_files,
                setup_idx,
                radial_allowance_mm,
                axial_allowance_mm,
            ),
            CamConfigCommandRequest::UpdateRelativeBoxTopAllowance {
                setup_idx,
                top_allowance_mm,
            } => self.p55_cli_rel_box_top(project, model_files, setup_idx, top_allowance_mm),
            CamConfigCommandRequest::ConfigureSimultaneous4AxisRotary {
                setup_idx,
                chuck_diameter_mm,
                clearance_offset_mm,
            } => self.p55_cli_sim_4axis(
                project,
                model_files,
                setup_idx,
                chuck_diameter_mm,
                clearance_offset_mm,
            ),
            CamConfigCommandRequest::ChangeUpstreamSetupConfig { setup_idx, change } => {
                self.p55_cli_upstream_setup(project, model_files, setup_idx, change)
            }
            CamConfigCommandRequest::AssignSetupPostProfile {
                setup_idx,
                post_profile,
            } => self.p55_cli_post_profile(project, model_files, setup_idx, &post_profile),
            CamConfigCommandRequest::SubmitInvalidSetupConfigFault { setup_idx, fault } => {
                self.p55_cli_setup_fault(project, model_files, setup_idx, fault)
            }
            CamConfigCommandRequest::CreateSharedKeepOut {
                name,
                sketch_id,
                radial_clearance_mm,
                axial_clearance_mm,
            } => self.p55_cli_create_keepout(
                project,
                model_files,
                &name,
                &sketch_id,
                radial_clearance_mm,
                axial_clearance_mm,
            ),
            CamConfigCommandRequest::ApplySharedKeepOutChange {
                setup_idx,
                rough_op_idx,
                region_id,
                change,
            } => self.p55_cli_keepout_change(
                project,
                model_files,
                setup_idx,
                rough_op_idx,
                &region_id,
                change,
            ),
            CamConfigCommandRequest::ApplySharedKeepOutToAllSetupOps {
                setup_idx,
                region_id,
            } => self.p55_cli_keepout_all_ops(project, model_files, setup_idx, &region_id),
            CamConfigCommandRequest::RemoveSharedKeepOut { region_id } => {
                self.p55_cli_remove_keepout(project, model_files, &region_id)
            }
            CamConfigCommandRequest::SubmitInvalidKeepOutFault {
                existing_region_id,
                fault,
            } => self.p55_cli_keepout_fault(project, model_files, &existing_region_id, fault),
            CamConfigCommandRequest::UpdateOpMaxStepdown {
                setup_idx,
                op_idx,
                stepdown_mm,
            } => self.p55_cli_op_stepdown(project, model_files, setup_idx, op_idx, stepdown_mm),
            CamConfigCommandRequest::UpdateOpStepover {
                setup_idx,
                op_idx,
                stepover_mm,
            } => self.p55_cli_op_stepover(project, model_files, setup_idx, op_idx, stepover_mm),
            CamConfigCommandRequest::AssignCompatibleToolFromGlobalLibrary {
                setup_idx,
                op_idx,
                tool,
            } => self.p55_cli_assign_tool(project, model_files, setup_idx, op_idx, &tool),
            CamConfigCommandRequest::ReplaceOpMachiningSelection {
                setup_idx,
                op_idx,
                sketch_id,
            } => {
                self.p55_cli_replace_selection(project, model_files, setup_idx, op_idx, &sketch_id)
            }
            CamConfigCommandRequest::PlaceManualHoldingTab {
                setup_idx,
                op_idx,
                s_norm,
                world_point_mm,
            } => self.p55_cli_place_manual_tab(
                project,
                model_files,
                setup_idx,
                op_idx,
                s_norm,
                world_point_mm,
            ),
            CamConfigCommandRequest::ApplySafeMachinabilityFixes => {
                self.p55_cli_advisor_fixes(project, model_files)
            }
            CamConfigCommandRequest::SaveDerivedPresetForOp {
                setup_idx, op_idx, ..
            } => self.p55_cli_save_derived_preset(project, model_files, setup_idx, op_idx),
            CamConfigCommandRequest::SubmitInvalidOpConfigFault {
                setup_idx,
                op_idx,
                fault,
            } => self.p55_cli_op_fault(project, model_files, setup_idx, op_idx, fault),
        }
    }

    fn p55_cli_rel_cyl_stock(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        radial_allowance_mm: f64,
        axial_allowance_mm: f64,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let setup_id = project.setups[setup_idx].id.clone();
        let (_dir, proj_path) =
            self.write_project_and_models("bdd_cli_p55_cyl", project, None, Some(model_files))?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let rad_s = format!("{radial_allowance_mm:.6}");
        let ax_s = format!("{axial_allowance_mm:.6}");
        let out = run_cli_ok(
            &[
                "setup",
                "set-stock",
                &proj_arg,
                "--setup",
                &setup_id,
                "--mode",
                "relative-cylinder",
                "--radial-offset",
                &rad_s,
                "--top-offset",
                &ax_s,
                "--json",
            ],
            "setup set-stock relative-cylinder",
        )?;
        let inv: CliInvalidationResp = parse_cli_json(&out, "setup set-stock --json")?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project: {e}")))?;
        let ds: HashSet<String> = inv.invalidated_setup_ids.into_iter().collect();
        let do_: HashSet<String> = inv.invalidated_op_ids.into_iter().collect();
        restore_unaffected_statuses(&mut reloaded, &prev, &ds, &do_);
        *project = reloaded;
        Ok(CamConfigCommandOutcome::SetupUpdated)
    }

    fn p55_cli_rel_box_top(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        top_allowance_mm: f64,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let setup_id = project.setups[setup_idx].id.clone();
        let (_dir, proj_path) =
            self.write_project_and_models("bdd_cli_p55_top", project, None, Some(model_files))?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let top_s = format!("{top_allowance_mm:.6}");
        let out = run_cli_ok(
            &[
                "setup",
                "set-stock",
                &proj_arg,
                "--setup",
                &setup_id,
                "--top-offset",
                &top_s,
                "--json",
            ],
            "setup set-stock --top-offset",
        )?;
        let inv: CliInvalidationResp = parse_cli_json(&out, "setup set-stock --json")?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project: {e}")))?;
        let ds: HashSet<String> = inv.invalidated_setup_ids.into_iter().collect();
        let do_: HashSet<String> = inv.invalidated_op_ids.into_iter().collect();
        restore_unaffected_statuses(&mut reloaded, &prev, &ds, &do_);
        *project = reloaded;
        Ok(CamConfigCommandOutcome::SetupUpdated)
    }

    fn p55_cli_sim_4axis(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        chuck_diameter_mm: f64,
        clearance_offset_mm: f64,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let setup_id = project.setups[setup_idx].id.clone();
        let (_dir, proj_path) =
            self.write_project_and_models("bdd_cli_p55_rot", project, None, Some(model_files))?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let cd_s = format!("{chuck_diameter_mm:.6}");
        let cl_s = format!("{clearance_offset_mm:.6}");
        let out = run_cli_ok(
            &[
                "setup",
                "set-rotary",
                &proj_arg,
                "--setup",
                &setup_id,
                "--mode",
                "simultaneous",
                "--chuck-diameter",
                &cd_s,
                "--chuck-length",
                "25",
                "--clearance-radius",
                &cl_s,
                "--json",
            ],
            "setup set-rotary simultaneous",
        )?;
        let inv: CliInvalidationResp = parse_cli_json(&out, "setup set-rotary --json")?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project: {e}")))?;
        let ds: HashSet<String> = inv.invalidated_setup_ids.into_iter().collect();
        let do_: HashSet<String> = inv.invalidated_op_ids.into_iter().collect();
        restore_unaffected_statuses(&mut reloaded, &prev, &ds, &do_);
        *project = reloaded;
        Ok(CamConfigCommandOutcome::SetupUpdated)
    }

    fn p55_cli_upstream_setup(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        change: SetupConfigChange,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let setup_id = project.setups[setup_idx].id.clone();
        let (_dir, proj_path) =
            self.write_project_and_models("bdd_cli_p55_up", project, None, Some(model_files))?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let args: Vec<String> = match change {
            SetupConfigChange::StockAllowance => vec![
                "setup",
                "set-stock",
                &proj_arg,
                "--setup",
                &setup_id,
                "--top-offset",
                "4.5",
                "--json",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
            SetupConfigChange::WorkOrigin => vec![
                "setup",
                "set-wcs",
                &proj_arg,
                "--setup",
                &setup_id,
                "--origin",
                "stock-box-point",
                "--anchor",
                "top-front-left",
                "--offset",
                "2,0,0",
                "--json",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
            SetupConfigChange::RotaryConfiguration => vec![
                "setup",
                "set-rotary",
                &proj_arg,
                "--setup",
                &setup_id,
                "--mode",
                "indexed",
                "--clearance-radius",
                "8",
                "--json",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
            SetupConfigChange::TargetBodies => vec![
                "setup",
                "set-target-bodies",
                &proj_arg,
                "--setup",
                &setup_id,
                "--bodies",
                "0",
                "--json",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
        };
        let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let out = run_cli_ok(&arg_refs, "upstream setup config change")?;
        let inv: CliInvalidationResp = parse_cli_json(&out, "upstream setup --json")?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project: {e}")))?;
        let ds: HashSet<String> = inv.invalidated_setup_ids.into_iter().collect();
        let do_: HashSet<String> = inv.invalidated_op_ids.into_iter().collect();
        restore_unaffected_statuses(&mut reloaded, &prev, &ds, &do_);
        *project = reloaded;
        Ok(CamConfigCommandOutcome::SetupUpdated)
    }

    fn p55_cli_post_profile(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        post_profile: &str,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let setup_id = project.setups[setup_idx].id.clone();
        let (_dir, proj_path) =
            self.write_project_and_models("bdd_cli_p55_post", project, None, Some(model_files))?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let _ = run_cli_ok(
            &[
                "setup",
                "set-post",
                &proj_arg,
                "--setup",
                &setup_id,
                "--post",
                post_profile,
                "--json",
            ],
            "setup set-post",
        )?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project: {e}")))?;
        restore_unaffected_statuses(&mut reloaded, &prev, &HashSet::new(), &HashSet::new());
        *project = reloaded;
        Ok(CamConfigCommandOutcome::SetupUpdated)
    }

    fn p55_cli_setup_fault(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        fault: SetupConfigFault,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let before = SetupConfigSnapshot::from_setup(&project.setups[setup_idx]);
        let s0_id = project.setups[setup_idx].id.clone();
        let s1_id = project
            .setups
            .get(1)
            .map(|s| s.id.clone())
            .unwrap_or_else(|| "setup_2".to_string());
        let (_dir, proj_path) =
            self.write_project_and_models("bdd_cli_p55_sfault", project, None, Some(model_files))?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let args: Vec<String> = match fault {
            SetupConfigFault::SelfCarryoverLink => vec![
                "setup",
                "set-stock",
                &proj_arg,
                "--setup",
                &s0_id,
                "--carryover-from",
                &s0_id,
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
            SetupConfigFault::CyclicCarryoverLink => vec![
                "setup",
                "set-stock",
                &proj_arg,
                "--setup",
                &s0_id,
                "--carryover-from",
                &s1_id,
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
            SetupConfigFault::MissingFixturePinOrigin => vec![
                "setup",
                "set-wcs",
                &proj_arg,
                "--setup",
                &s0_id,
                "--origin",
                "fixture-pin",
                "--fixture",
                "missing_plate",
                "--pin",
                "missing_pin",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
            SetupConfigFault::BlankPostProfile => vec![
                "setup", "set-post", &proj_arg, "--setup", &s0_id, "--post", "   ",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
            SetupConfigFault::NonFiniteStockTransform => vec![
                "setup",
                "set-stock",
                &proj_arg,
                "--setup",
                &s0_id,
                "--move-x",
                "NaN",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
        };
        let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let out = run_cli(&arg_refs);
        let rejected = !out.success();
        let error_message = if rejected {
            format!("{}{}", out.stderr, out.stdout).trim().to_string()
        } else {
            format!("unexpectedly succeeded: {}", out.stdout)
        };
        let reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project: {e}")))?;
        let after = SetupConfigSnapshot::from_setup(&reloaded.setups[setup_idx]);
        *project = reloaded;
        Ok(CamConfigCommandOutcome::SetupFaultRejected(Box::new(
            P55SetupFaultObs {
                fault,
                rejected,
                error_message,
                before,
                after,
            },
        )))
    }

    fn p55_cli_create_keepout(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        name: &str,
        sketch_id: &str,
        radial_clearance_mm: f64,
        axial_clearance_mm: f64,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let (_dir, proj_path) =
            self.write_project_and_models("bdd_cli_p55_kadd", project, None, Some(model_files))?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let rc_s = format!("{radial_clearance_mm:.6}");
        let ac_s = format!("{axial_clearance_mm:.6}");
        let out = run_cli_ok(
            &[
                "keepout",
                "add",
                &proj_arg,
                "--name",
                name,
                "--sketches",
                sketch_id,
                "--radial-clearance",
                &rc_s,
                "--axial-clearance",
                &ac_s,
                "--json",
            ],
            "keepout add",
        )?;
        let parsed: CliKeepOutAddResp = parse_cli_json(&out, "keepout add --json")?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project: {e}")))?;
        restore_unaffected_statuses(&mut reloaded, &prev, &HashSet::new(), &HashSet::new());
        *project = reloaded;
        Ok(CamConfigCommandOutcome::KeepOutCreated {
            region_id: parsed.keepout.id,
        })
    }

    fn p55_cli_keepout_change(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        rough_op_idx: usize,
        region_id: &str,
        change: KeepOutChange,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let setup_id = project.setups[setup_idx].id.clone();
        let op_id = project.setups[setup_idx].operations[rough_op_idx]
            .id
            .clone();
        let (_dir, proj_path) =
            self.write_project_and_models("bdd_cli_p55_kchg", project, None, Some(model_files))?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let args: Vec<String> = match change {
            KeepOutChange::ClearanceUpdate => vec![
                "keepout",
                "edit",
                &proj_arg,
                "--id",
                region_id,
                "--radial-clearance",
                "4.5",
                "--json",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
            KeepOutChange::SuppressionToggle => vec![
                "keepout",
                "edit",
                &proj_arg,
                "--id",
                region_id,
                "--suppressed",
                "true",
                "--json",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
            KeepOutChange::UnlinkFromOperation => vec![
                "keepout", "unlink", &proj_arg, "--id", region_id, "--setup", &setup_id, "--op",
                &op_id, "--json",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
            KeepOutChange::RemoveSharedRegion => {
                vec!["keepout", "remove", &proj_arg, "--id", region_id, "--json"]
                    .into_iter()
                    .map(str::to_string)
                    .collect()
            }
        };
        let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let out = run_cli_ok(&arg_refs, "keepout change")?;
        let inv: CliInvalidationResp = parse_cli_json(&out, "keepout change --json")?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project: {e}")))?;
        let do_: HashSet<String> = inv.invalidated_op_ids.into_iter().collect();
        restore_unaffected_statuses(&mut reloaded, &prev, &HashSet::new(), &do_);
        *project = reloaded;
        Ok(CamConfigCommandOutcome::KeepOutUpdated)
    }

    fn p55_cli_keepout_all_ops(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        region_id: &str,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let setup_id = project.setups[setup_idx].id.clone();
        let (_dir, proj_path) =
            self.write_project_and_models("bdd_cli_p55_kall", project, None, Some(model_files))?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let out = run_cli_ok(
            &[
                "keepout",
                "apply-to-setup",
                &proj_arg,
                "--setup",
                &setup_id,
                "--id",
                region_id,
                "--json",
            ],
            "keepout apply-to-setup",
        )?;
        let inv: CliInvalidationResp = parse_cli_json(&out, "keepout apply-to-setup --json")?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project: {e}")))?;
        let do_: HashSet<String> = inv.invalidated_op_ids.into_iter().collect();
        restore_unaffected_statuses(&mut reloaded, &prev, &HashSet::new(), &do_);
        *project = reloaded;
        Ok(CamConfigCommandOutcome::KeepOutUpdated)
    }

    fn p55_cli_remove_keepout(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        region_id: &str,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let (_dir, proj_path) =
            self.write_project_and_models("bdd_cli_p55_krm", project, None, Some(model_files))?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let out = run_cli_ok(
            &["keepout", "remove", &proj_arg, "--id", region_id, "--json"],
            "keepout remove",
        )?;
        let inv: CliInvalidationResp = parse_cli_json(&out, "keepout remove --json")?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project: {e}")))?;
        let do_: HashSet<String> = inv.invalidated_op_ids.into_iter().collect();
        restore_unaffected_statuses(&mut reloaded, &prev, &HashSet::new(), &do_);
        *project = reloaded;
        Ok(CamConfigCommandOutcome::KeepOutUpdated)
    }

    fn p55_cli_keepout_fault(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        existing_region_id: &str,
        fault: KeepOutFault,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let before = snapshot_keepout_list(project);
        let (_dir, proj_path) =
            self.write_project_and_models("bdd_cli_p55_kflt", project, None, Some(model_files))?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let args: Vec<String> = match fault {
            KeepOutFault::DuplicateKeepOutId => vec![
                "keepout",
                "add",
                &proj_arg,
                "--id",
                existing_region_id,
                "--name",
                "Dup Keep-Out",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
            KeepOutFault::UnknownKeepOutId => vec![
                "keepout",
                "edit",
                &proj_arg,
                "--id",
                "nonexistent_keepout_id",
                "--radial-clearance",
                "2.0",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
            KeepOutFault::NegativeKeepOutClearance => vec![
                "keepout",
                "edit",
                &proj_arg,
                "--id",
                existing_region_id,
                "--radial-clearance=-2.5",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
        };
        let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let out = run_cli(&arg_refs);
        let rejected = !out.success();
        let error_message = if rejected {
            format!("{}{}", out.stderr, out.stdout).trim().to_string()
        } else {
            format!("unexpectedly succeeded: {}", out.stdout)
        };
        let reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project: {e}")))?;
        let after = snapshot_keepout_list(&reloaded);
        *project = reloaded;
        Ok(CamConfigCommandOutcome::KeepOutFaultRejected(
            P55KeepOutFaultObs {
                fault,
                rejected,
                error_message,
                before,
                after,
            },
        ))
    }

    fn p55_cli_op_stepdown(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        op_idx: usize,
        stepdown_mm: f64,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let setup_id = project.setups[setup_idx].id.clone();
        let op_id = project.setups[setup_idx].operations[op_idx].id.clone();
        let (_dir, proj_path) =
            self.write_project_and_models("bdd_cli_p55_sd", project, None, Some(model_files))?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let sd_s = format!("{stepdown_mm:.6}");
        let out = run_cli_ok(
            &[
                "op",
                "edit",
                &proj_arg,
                "--setup",
                &setup_id,
                "--op",
                &op_id,
                "--stepdown",
                &sd_s,
                "--multiple-depths",
                "true",
                "--json",
            ],
            "op edit --stepdown",
        )?;
        let inv: CliInvalidationResp = parse_cli_json(&out, "op edit --json")?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project: {e}")))?;
        let do_: HashSet<String> = inv.invalidated_op_ids.into_iter().collect();
        restore_unaffected_statuses(&mut reloaded, &prev, &HashSet::new(), &do_);
        *project = reloaded;
        Ok(CamConfigCommandOutcome::OperationUpdated)
    }

    fn p55_cli_op_stepover(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        op_idx: usize,
        stepover_mm: f64,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let setup_id = project.setups[setup_idx].id.clone();
        let op_id = project.setups[setup_idx].operations[op_idx].id.clone();
        let (_dir, proj_path) =
            self.write_project_and_models("bdd_cli_p55_so", project, None, Some(model_files))?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let so_s = format!("{stepover_mm:.6}");
        let out = run_cli_ok(
            &[
                "op",
                "edit",
                &proj_arg,
                "--setup",
                &setup_id,
                "--op",
                &op_id,
                "--stepover",
                &so_s,
                "--json",
            ],
            "op edit --stepover",
        )?;
        let inv: CliInvalidationResp = parse_cli_json(&out, "op edit --json")?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project: {e}")))?;
        let do_: HashSet<String> = inv.invalidated_op_ids.into_iter().collect();
        restore_unaffected_statuses(&mut reloaded, &prev, &HashSet::new(), &do_);
        *project = reloaded;
        Ok(CamConfigCommandOutcome::OperationUpdated)
    }

    fn p55_cli_assign_tool(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        op_idx: usize,
        tool: &Tool,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let setup_id = project.setups[setup_idx].id.clone();
        let op_id = project.setups[setup_idx].operations[op_idx].id.clone();
        let (_dir, proj_path) =
            self.write_project_and_models("bdd_cli_p55_tool", project, None, Some(model_files))?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let out = run_cli_ok(
            &[
                "op", "edit", &proj_arg, "--setup", &setup_id, "--op", &op_id, "--tool",
                &tool.id.0, "--json",
            ],
            "op edit --tool",
        )?;
        let inv: CliInvalidationResp = parse_cli_json(&out, "op edit --tool --json")?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project: {e}")))?;
        let do_: HashSet<String> = inv.invalidated_op_ids.into_iter().collect();
        restore_unaffected_statuses(&mut reloaded, &prev, &HashSet::new(), &do_);
        let preset_id = reloaded.setups[setup_idx].operations[op_idx]
            .preset_id
            .clone();
        *project = reloaded;
        Ok(CamConfigCommandOutcome::ToolAssigned {
            tool_id: tool.id.clone(),
            preset_id,
        })
    }

    fn p55_cli_replace_selection(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        op_idx: usize,
        sketch_id: &str,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let setup_id = project.setups[setup_idx].id.clone();
        let op_id = project.setups[setup_idx].operations[op_idx].id.clone();
        let (_dir, proj_path) =
            self.write_project_and_models("bdd_cli_p55_sel", project, None, Some(model_files))?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let out = run_cli_ok(
            &[
                "op",
                "select",
                &proj_arg,
                "--setup",
                &setup_id,
                "--op",
                &op_id,
                "--clear",
                "--sketches",
                sketch_id,
                "--json",
            ],
            "op select --clear --sketches",
        )?;
        let inv: CliInvalidationResp = parse_cli_json(&out, "op select --json")?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project: {e}")))?;
        let do_: HashSet<String> = inv.invalidated_op_ids.into_iter().collect();
        restore_unaffected_statuses(&mut reloaded, &prev, &HashSet::new(), &do_);
        let selections = reloaded.setups[setup_idx].operations[op_idx]
            .selections
            .clone();
        *project = reloaded;
        Ok(CamConfigCommandOutcome::SelectionReplaced { selections })
    }

    fn p55_cli_place_manual_tab(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        op_idx: usize,
        s_norm: f64,
        world_point_mm: [f64; 3],
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let setup_id = project.setups[setup_idx].id.clone();
        let op_id = project.setups[setup_idx].operations[op_idx].id.clone();
        let (_dir, proj_path) =
            self.write_project_and_models("bdd_cli_p55_tab", project, None, Some(model_files))?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let patch = serde_json::json!({
            "tabs": {
                "enabled": true,
                "placement": { "mode": "manual" },
                "manual_anchors": [{
                    "contour_index": 0,
                    "s_norm": s_norm,
                    "world_point_mm": world_point_mm,
                }]
            }
        })
        .to_string();
        let out = run_cli_ok(
            &[
                "op",
                "edit",
                &proj_arg,
                "--setup",
                &setup_id,
                "--op",
                &op_id,
                "--params-json",
                &patch,
                "--json",
            ],
            "op edit --params-json manual tab",
        )?;
        let inv: CliInvalidationResp = parse_cli_json(&out, "op edit --params-json --json")?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project: {e}")))?;
        let do_: HashSet<String> = inv.invalidated_op_ids.into_iter().collect();
        restore_unaffected_statuses(&mut reloaded, &prev, &HashSet::new(), &do_);
        *project = reloaded;
        Ok(CamConfigCommandOutcome::ManualTabPlaced)
    }

    fn p55_cli_advisor_fixes(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let (_dir, proj_path) =
            self.write_project_and_models("bdd_cli_p55_adv", project, None, Some(model_files))?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let out = run_cli_ok(
            &["advisor", "fix", &proj_arg, "--all", "--json"],
            "advisor fix --all",
        )?;
        let parsed: AdvisorFixReportJson = parse_cli_json(&out, "advisor fix --json")?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project: {e}")))?;
        let do_: HashSet<String> = parsed.invalidated_op_ids.into_iter().collect();
        restore_unaffected_statuses(&mut reloaded, &prev, &HashSet::new(), &do_);
        *project = reloaded;
        Ok(CamConfigCommandOutcome::AdvisorFixesApplied {
            applied_count: parsed.applied_count,
        })
    }

    fn p55_cli_save_derived_preset(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        op_idx: usize,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let setup_id = project.setups[setup_idx].id.clone();
        let op = &project.setups[setup_idx].operations[op_idx];
        let op_id = op.id.clone();
        let tool_id = op
            .tool_id
            .as_ref()
            .ok_or_else(|| StepError::MissingState("op.tool_id".to_string()))?
            .0
            .clone();
        let material_id = project.effective_workpiece_material().id.clone();
        let (_dir, proj_path) =
            self.write_project_and_models("bdd_cli_p55_pre", project, None, Some(model_files))?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let add_out = run_cli_ok(
            &[
                "tools",
                "add-preset",
                "--project",
                &proj_arg,
                "--tool",
                &tool_id,
                "--material-id",
                &material_id,
                "--derive",
                "--json",
            ],
            "tools add-preset --derive",
        )?;
        let added: CliToolsAddPresetResp = parse_cli_json(&add_out, "tools add-preset --json")?;
        let preset_id = added.preset.id;
        let edit_out = run_cli_ok(
            &[
                "op",
                "edit",
                &proj_arg,
                "--setup",
                &setup_id,
                "--op",
                &op_id,
                "--preset",
                &preset_id,
                "--clear-overrides",
                "--json",
            ],
            "op edit --preset --clear-overrides",
        )?;
        let inv: CliInvalidationResp = parse_cli_json(&edit_out, "op edit --preset --json")?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project: {e}")))?;
        let do_: HashSet<String> = inv.invalidated_op_ids.into_iter().collect();
        restore_unaffected_statuses(&mut reloaded, &prev, &HashSet::new(), &do_);
        *project = reloaded;
        Ok(CamConfigCommandOutcome::DerivedPresetSaved { preset_id })
    }

    fn p55_cli_op_fault(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        op_idx: usize,
        fault: OpConfigFault,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let before_op =
            OperationConfigSnapshot::from_operation(&project.setups[setup_idx].operations[op_idx]);
        let before_op_count = project.setups[setup_idx].operations.len();
        let setup_id = project.setups[setup_idx].id.clone();
        let op_id = project.setups[setup_idx].operations[op_idx].id.clone();
        let (_dir, proj_path) =
            self.write_project_and_models("bdd_cli_p55_oflt", project, None, Some(model_files))?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let drill_id = first_builtin_drill_id()?;
        let args: Vec<String> = match fault {
            OpConfigFault::IncompatibleCutterKind => vec![
                "op", "edit", &proj_arg, "--setup", &setup_id, "--op", &op_id, "--tool", &drill_id,
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
            OpConfigFault::DuplicateOperationId => vec![
                "op",
                "add",
                &proj_arg,
                "--setup",
                &setup_id,
                "--strategy",
                "pocket-2d",
                "--id",
                &op_id,
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
            OpConfigFault::OutOfRangeOperationIndex => vec![
                "op",
                "edit",
                &proj_arg,
                "--setup",
                &setup_id,
                "--op",
                "99",
                "--stepdown",
                "1.5",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
            OpConfigFault::NonFiniteFeedrateOverride => vec![
                "op", "edit", &proj_arg, "--setup", &setup_id, "--op", &op_id, "--feed", "NaN",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
            OpConfigFault::BlankOperationName => vec![
                "op", "edit", &proj_arg, "--setup", &setup_id, "--op", &op_id, "--name", "   ",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
        };
        let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let out = run_cli(&arg_refs);
        let rejected = !out.success();
        let error_message = if rejected {
            format!("{}{}", out.stderr, out.stdout).trim().to_string()
        } else {
            format!("unexpectedly succeeded: {}", out.stdout)
        };
        let reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project: {e}")))?;
        let after_op =
            OperationConfigSnapshot::from_operation(&reloaded.setups[setup_idx].operations[op_idx]);
        let after_op_count = reloaded.setups[setup_idx].operations.len();
        *project = reloaded;
        Ok(CamConfigCommandOutcome::OpFaultRejected(Box::new(
            P55OpFaultObs {
                fault,
                rejected,
                error_message,
                before_op,
                after_op,
                before_op_count,
                after_op_count,
            },
        )))
    }
}
