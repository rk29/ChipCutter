//! `CliDriver` implementations exercising real `chipcutter` CLI commands
//! (`setup set-stock|set-wcs|set-rotary|set-post|set-target-bodies`,
//! `keepout add|edit|remove|unlink|apply-to-setup`, `op add|edit|select`, `tools add-preset`,
//! and `advisor fix`) over scoped temp workspaces.

use std::collections::{BTreeMap, HashSet};

use chip_project::ProjectDocument;
use serde::Deserialize;

use super::{CliDriver, json_dto::OpEditCliJson, parse_cli_json, run_cli_ok};
use crate::{
    builders::tools::first_builtin_drill_id,
    driver::{
        DriverKind,
        cam_config_commands_types::{
            CamConfigCommandOutcome, CamConfigCommandRequest, OperationConfigSnapshot,
            SetupConfigSnapshot, snapshot_keepout_list,
        },
        json_dto_shared::{restore_unaffected_statuses, snapshot_statuses},
        not_applicable,
    },
    registry::StepError,
    steps::params::{
        KeepOutChange, KeepOutFault, OpConfigFault, SetupConfigChange, SetupConfigFault,
    },
    workflows::cam_config::{
        finish_keepout_fault_obs, finish_op_fault_obs, finish_setup_fault_obs,
    },
};

#[derive(Debug, Deserialize)]
struct CliToolsAddPresetResp {
    preset: CliPresetId,
}

#[derive(Debug, Deserialize)]
struct CliPresetId {
    id: String,
}

fn svec(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_string()).collect()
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
            } => {
                let sid = project.setups[setup_idx].id.clone();
                let (rad, ax) = (
                    format!("{radial_allowance_mm:.6}"),
                    format!("{axial_allowance_mm:.6}"),
                );
                let _ = self.run_cli_project_mutation(
                    "bdd_cli_p55_cyl",
                    project,
                    model_files,
                    "setup set-stock relative-cylinder",
                    |_, p| {
                        svec(&[
                            "setup",
                            "set-stock",
                            p,
                            "--setup",
                            &sid,
                            "--mode",
                            "relative-cylinder",
                            "--radial-offset",
                            &rad,
                            "--top-offset",
                            &ax,
                            "--json",
                        ])
                    },
                )?;
                Ok(CamConfigCommandOutcome::SetupUpdated)
            }
            CamConfigCommandRequest::UpdateRelativeBoxTopAllowance {
                setup_idx,
                top_allowance_mm,
            } => {
                let sid = project.setups[setup_idx].id.clone();
                let top = format!("{top_allowance_mm:.6}");
                let _ = self.run_cli_project_mutation(
                    "bdd_cli_p55_top",
                    project,
                    model_files,
                    "setup set-stock --top-offset",
                    |_, p| {
                        svec(&[
                            "setup",
                            "set-stock",
                            p,
                            "--setup",
                            &sid,
                            "--top-offset",
                            &top,
                            "--json",
                        ])
                    },
                )?;
                Ok(CamConfigCommandOutcome::SetupUpdated)
            }
            CamConfigCommandRequest::ConfigureSimultaneous4AxisRotary {
                setup_idx,
                chuck_diameter_mm,
                clearance_offset_mm,
            } => {
                let sid = project.setups[setup_idx].id.clone();
                let (cd, cl) = (
                    format!("{chuck_diameter_mm:.6}"),
                    format!("{clearance_offset_mm:.6}"),
                );
                let _ = self.run_cli_project_mutation(
                    "bdd_cli_p55_rot",
                    project,
                    model_files,
                    "setup set-rotary simultaneous",
                    |_, p| {
                        svec(&[
                            "setup",
                            "set-rotary",
                            p,
                            "--setup",
                            &sid,
                            "--mode",
                            "simultaneous",
                            "--chuck-diameter",
                            &cd,
                            "--chuck-length",
                            "25",
                            "--clearance-radius",
                            &cl,
                            "--json",
                        ])
                    },
                )?;
                Ok(CamConfigCommandOutcome::SetupUpdated)
            }
            CamConfigCommandRequest::ChangeUpstreamSetupConfig { setup_idx, change } => {
                let sid = project.setups[setup_idx].id.clone();
                let _ = self.run_cli_project_mutation(
                    "bdd_cli_p55_up",
                    project,
                    model_files,
                    "upstream setup config change",
                    |_, p| match change {
                        SetupConfigChange::StockAllowance => svec(&[
                            "setup",
                            "set-stock",
                            p,
                            "--setup",
                            &sid,
                            "--top-offset",
                            "4.5",
                            "--json",
                        ]),
                        SetupConfigChange::WorkOrigin => svec(&[
                            "setup",
                            "set-wcs",
                            p,
                            "--setup",
                            &sid,
                            "--origin",
                            "stock-box-point",
                            "--anchor",
                            "top-front-left",
                            "--offset",
                            "2,0,0",
                            "--json",
                        ]),
                        SetupConfigChange::RotaryConfiguration => svec(&[
                            "setup",
                            "set-rotary",
                            p,
                            "--setup",
                            &sid,
                            "--mode",
                            "indexed",
                            "--clearance-radius",
                            "8",
                            "--json",
                        ]),
                        SetupConfigChange::TargetBodies => svec(&[
                            "setup",
                            "set-target-bodies",
                            p,
                            "--setup",
                            &sid,
                            "--bodies",
                            "0",
                            "--json",
                        ]),
                    },
                )?;
                Ok(CamConfigCommandOutcome::SetupUpdated)
            }
            CamConfigCommandRequest::AssignSetupPostProfile {
                setup_idx,
                post_profile,
            } => {
                let sid = project.setups[setup_idx].id.clone();
                let _ = self.run_cli_project_mutation(
                    "bdd_cli_p55_post",
                    project,
                    model_files,
                    "setup set-post",
                    |_, p| {
                        svec(&[
                            "setup",
                            "set-post",
                            p,
                            "--setup",
                            &sid,
                            "--post",
                            &post_profile,
                            "--json",
                        ])
                    },
                )?;
                Ok(CamConfigCommandOutcome::SetupUpdated)
            }
            CamConfigCommandRequest::SubmitInvalidSetupConfigFault { setup_idx, fault } => {
                self.p55_cli_setup_fault(project, model_files, setup_idx, fault)
            }
            CamConfigCommandRequest::CreateSharedKeepOut {
                name,
                sketch_id,
                radial_clearance_mm,
                axial_clearance_mm,
            } => {
                let (rc, ac) = (
                    format!("{radial_clearance_mm:.6}"),
                    format!("{axial_clearance_mm:.6}"),
                );
                let val = self.run_cli_project_mutation(
                    "bdd_cli_p55_kadd",
                    project,
                    model_files,
                    "keepout add",
                    |_, p| {
                        svec(&[
                            "keepout",
                            "add",
                            p,
                            "--name",
                            &name,
                            "--sketches",
                            &sketch_id,
                            "--radial-clearance",
                            &rc,
                            "--axial-clearance",
                            &ac,
                            "--json",
                        ])
                    },
                )?;
                let region_id = val["keepout"]["id"].as_str().unwrap_or("").to_string();
                Ok(CamConfigCommandOutcome::KeepOutCreated { region_id })
            }
            CamConfigCommandRequest::ApplySharedKeepOutChange {
                setup_idx,
                rough_op_idx,
                region_id,
                change,
            } => {
                let sid = project.setups[setup_idx].id.clone();
                let oid = project.setups[setup_idx].operations[rough_op_idx]
                    .id
                    .clone();
                let _ = self.run_cli_project_mutation(
                    "bdd_cli_p55_kchg",
                    project,
                    model_files,
                    "keepout change",
                    |_, p| match change {
                        KeepOutChange::ClearanceUpdate => svec(&[
                            "keepout",
                            "edit",
                            p,
                            "--id",
                            &region_id,
                            "--radial-clearance",
                            "4.5",
                            "--json",
                        ]),
                        KeepOutChange::SuppressionToggle => svec(&[
                            "keepout",
                            "edit",
                            p,
                            "--id",
                            &region_id,
                            "--suppressed",
                            "true",
                            "--json",
                        ]),
                        KeepOutChange::UnlinkFromOperation => svec(&[
                            "keepout", "unlink", p, "--id", &region_id, "--setup", &sid, "--op",
                            &oid, "--json",
                        ]),
                        KeepOutChange::RemoveSharedRegion => {
                            svec(&["keepout", "remove", p, "--id", &region_id, "--json"])
                        }
                    },
                )?;
                Ok(CamConfigCommandOutcome::KeepOutUpdated)
            }
            CamConfigCommandRequest::ApplySharedKeepOutToAllSetupOps {
                setup_idx,
                region_id,
            } => {
                let sid = project.setups[setup_idx].id.clone();
                let _ = self.run_cli_project_mutation(
                    "bdd_cli_p55_kall",
                    project,
                    model_files,
                    "keepout apply-to-setup",
                    |_, p| {
                        svec(&[
                            "keepout",
                            "apply-to-setup",
                            p,
                            "--setup",
                            &sid,
                            "--id",
                            &region_id,
                            "--json",
                        ])
                    },
                )?;
                Ok(CamConfigCommandOutcome::KeepOutUpdated)
            }
            CamConfigCommandRequest::RemoveSharedKeepOut { region_id } => {
                let _ = self.run_cli_project_mutation(
                    "bdd_cli_p55_krm",
                    project,
                    model_files,
                    "keepout remove",
                    |_, p| svec(&["keepout", "remove", p, "--id", &region_id, "--json"]),
                )?;
                Ok(CamConfigCommandOutcome::KeepOutUpdated)
            }
            CamConfigCommandRequest::SubmitInvalidKeepOutFault {
                existing_region_id,
                fault,
            } => self.p55_cli_keepout_fault(project, model_files, &existing_region_id, fault),
            CamConfigCommandRequest::UpdateOpMaxStepdown {
                setup_idx,
                op_idx,
                stepdown_mm,
            } => {
                let sid = project.setups[setup_idx].id.clone();
                let oid = project.setups[setup_idx].operations[op_idx].id.clone();
                let sd = format!("{stepdown_mm:.6}");
                let _ = self.run_cli_project_mutation(
                    "bdd_cli_p55_sd",
                    project,
                    model_files,
                    "op edit --stepdown",
                    |_, p| {
                        svec(&[
                            "op",
                            "edit",
                            p,
                            "--setup",
                            &sid,
                            "--op",
                            &oid,
                            "--stepdown",
                            &sd,
                            "--multiple-depths",
                            "true",
                            "--json",
                        ])
                    },
                )?;
                Ok(CamConfigCommandOutcome::OperationUpdated)
            }
            CamConfigCommandRequest::UpdateOpStepover {
                setup_idx,
                op_idx,
                stepover_mm,
            } => {
                let sid = project.setups[setup_idx].id.clone();
                let oid = project.setups[setup_idx].operations[op_idx].id.clone();
                let so = format!("{stepover_mm:.6}");
                let _ = self.run_cli_project_mutation(
                    "bdd_cli_p55_so",
                    project,
                    model_files,
                    "op edit --stepover",
                    |_, p| {
                        svec(&[
                            "op",
                            "edit",
                            p,
                            "--setup",
                            &sid,
                            "--op",
                            &oid,
                            "--stepover",
                            &so,
                            "--json",
                        ])
                    },
                )?;
                Ok(CamConfigCommandOutcome::OperationUpdated)
            }
            CamConfigCommandRequest::AssignCompatibleToolFromGlobalLibrary {
                setup_idx,
                op_idx,
                tool,
            } => {
                let sid = project.setups[setup_idx].id.clone();
                let oid = project.setups[setup_idx].operations[op_idx].id.clone();
                let _ = self.run_cli_project_mutation(
                    "bdd_cli_p55_tool",
                    project,
                    model_files,
                    "op edit --tool",
                    |_, p| {
                        svec(&[
                            "op", "edit", p, "--setup", &sid, "--op", &oid, "--tool", &tool.id.0,
                            "--json",
                        ])
                    },
                )?;
                let preset_id = project.setups[setup_idx].operations[op_idx]
                    .preset_id
                    .clone();
                Ok(CamConfigCommandOutcome::ToolAssigned {
                    tool_id: tool.id,
                    preset_id,
                })
            }
            CamConfigCommandRequest::ReplaceOpMachiningSelection {
                setup_idx,
                op_idx,
                sketch_id,
            } => {
                let sid = project.setups[setup_idx].id.clone();
                let oid = project.setups[setup_idx].operations[op_idx].id.clone();
                let _ = self.run_cli_project_mutation(
                    "bdd_cli_p55_sel",
                    project,
                    model_files,
                    "op select --clear --sketches",
                    |_, p| {
                        svec(&[
                            "op",
                            "select",
                            p,
                            "--setup",
                            &sid,
                            "--op",
                            &oid,
                            "--clear",
                            "--sketches",
                            &sketch_id,
                            "--json",
                        ])
                    },
                )?;
                let selections = project.setups[setup_idx].operations[op_idx]
                    .selections
                    .clone();
                Ok(CamConfigCommandOutcome::SelectionReplaced { selections })
            }
            CamConfigCommandRequest::PlaceManualHoldingTab {
                setup_idx,
                op_idx,
                s_norm,
                world_point_mm,
            } => {
                let sid = project.setups[setup_idx].id.clone();
                let oid = project.setups[setup_idx].operations[op_idx].id.clone();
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
                let _ = self.run_cli_project_mutation(
                    "bdd_cli_p55_tab",
                    project,
                    model_files,
                    "op edit --params-json manual tab",
                    |_, p| {
                        svec(&[
                            "op",
                            "edit",
                            p,
                            "--setup",
                            &sid,
                            "--op",
                            &oid,
                            "--params-json",
                            &patch,
                            "--json",
                        ])
                    },
                )?;
                Ok(CamConfigCommandOutcome::ManualTabPlaced)
            }
            CamConfigCommandRequest::ApplySafeMachinabilityFixes => {
                let val = self.run_cli_project_mutation(
                    "bdd_cli_p55_adv",
                    project,
                    model_files,
                    "advisor fix --all",
                    |_, p| svec(&["advisor", "fix", p, "--all", "--json"]),
                )?;
                Ok(CamConfigCommandOutcome::AdvisorFixesApplied {
                    applied_count: val["applied_count"].as_u64().unwrap_or(0) as usize,
                })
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
            .map_or_else(|| "setup_2".to_string(), |s| s.id.clone());
        let (rejected, error_message) = self.run_cli_project_fault_probe(
            "bdd_cli_p55_sfault",
            project,
            model_files,
            |_, p| match fault {
                SetupConfigFault::SelfCarryoverLink => svec(&[
                    "setup",
                    "set-stock",
                    p,
                    "--setup",
                    &s0_id,
                    "--carryover-from",
                    &s0_id,
                ]),
                SetupConfigFault::CyclicCarryoverLink => svec(&[
                    "setup",
                    "set-stock",
                    p,
                    "--setup",
                    &s0_id,
                    "--carryover-from",
                    &s1_id,
                ]),
                SetupConfigFault::MissingFixturePinOrigin => svec(&[
                    "setup",
                    "set-wcs",
                    p,
                    "--setup",
                    &s0_id,
                    "--origin",
                    "fixture-pin",
                    "--fixture",
                    "missing_plate",
                    "--pin",
                    "missing_pin",
                ]),
                SetupConfigFault::BlankPostProfile => {
                    svec(&["setup", "set-post", p, "--setup", &s0_id, "--post", "   "])
                }
                SetupConfigFault::NonFiniteStockTransform => svec(&[
                    "setup",
                    "set-stock",
                    p,
                    "--setup",
                    &s0_id,
                    "--move-x",
                    "NaN",
                ]),
            },
        )?;
        let after = SetupConfigSnapshot::from_setup(&project.setups[setup_idx]);
        Ok(finish_setup_fault_obs(
            fault,
            before,
            after,
            rejected,
            error_message,
        ))
    }

    fn p55_cli_keepout_fault(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        existing_region_id: &str,
        fault: KeepOutFault,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let before = snapshot_keepout_list(project);
        let (rejected, error_message) =
            self.run_cli_project_fault_probe("bdd_cli_p55_kflt", project, model_files, |_, p| {
                match fault {
                    KeepOutFault::DuplicateKeepOutId => svec(&[
                        "keepout",
                        "add",
                        p,
                        "--id",
                        existing_region_id,
                        "--name",
                        "Dup Keep-Out",
                    ]),
                    KeepOutFault::UnknownKeepOutId => svec(&[
                        "keepout",
                        "edit",
                        p,
                        "--id",
                        "nonexistent_keepout_id",
                        "--radial-clearance",
                        "2.0",
                    ]),
                    KeepOutFault::NegativeKeepOutClearance => svec(&[
                        "keepout",
                        "edit",
                        p,
                        "--id",
                        existing_region_id,
                        "--radial-clearance=-2.5",
                    ]),
                }
            })?;
        let after = snapshot_keepout_list(project);
        Ok(finish_keepout_fault_obs(
            fault,
            before,
            after,
            rejected,
            error_message,
        ))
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
        let inv: OpEditCliJson = parse_cli_json(&edit_out, "op edit --preset --json")?;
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
        let drill_id = first_builtin_drill_id()?;
        let (rejected, error_message) =
            self.run_cli_project_fault_probe("bdd_cli_p55_oflt", project, model_files, |_, p| {
                match fault {
                    OpConfigFault::IncompatibleCutterKind => svec(&[
                        "op", "edit", p, "--setup", &setup_id, "--op", &op_id, "--tool", &drill_id,
                    ]),
                    OpConfigFault::DuplicateOperationId => svec(&[
                        "op",
                        "add",
                        p,
                        "--setup",
                        &setup_id,
                        "--strategy",
                        "pocket-2d",
                        "--id",
                        &op_id,
                    ]),
                    OpConfigFault::OutOfRangeOperationIndex => svec(&[
                        "op",
                        "edit",
                        p,
                        "--setup",
                        &setup_id,
                        "--op",
                        "99",
                        "--stepdown",
                        "1.5",
                    ]),
                    OpConfigFault::NonFiniteFeedrateOverride => svec(&[
                        "op", "edit", p, "--setup", &setup_id, "--op", &op_id, "--feed", "NaN",
                    ]),
                    OpConfigFault::BlankOperationName => svec(&[
                        "op", "edit", p, "--setup", &setup_id, "--op", &op_id, "--name", "   ",
                    ]),
                }
            })?;
        let after_op =
            OperationConfigSnapshot::from_operation(&project.setups[setup_idx].operations[op_idx]);
        let after_op_count = project.setups[setup_idx].operations.len();
        Ok(finish_op_fault_obs(
            fault,
            before_op,
            after_op,
            before_op_count,
            after_op_count,
            rejected,
            error_message,
        ))
    }
}
