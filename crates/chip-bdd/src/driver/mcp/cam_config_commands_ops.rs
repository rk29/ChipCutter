//! `McpDriver` implementations exercising real JSON-RPC 2.0 `setup_set_stock`, `setup_set_wcs`,
//! `setup_set_rotary`, `setup_manage`, `keepout_manage`, `op_add`, `op_edit`, `op_select`,
//! `op_manage`, and `advisor_fix` tools on `McpServer<HeadlessMcpBackend>`.

use std::collections::BTreeMap;

use chip_project::ProjectDocument;
use serde_json::json;

use super::McpDriver;
use crate::{
    builders::tools::first_builtin_drill_id,
    driver::{
        DriverKind,
        cam_config_commands_types::{
            CamConfigCommandOutcome, CamConfigCommandRequest, OperationConfigSnapshot,
            SetupConfigSnapshot, snapshot_keepout_list,
        },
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

impl McpDriver {
    pub(super) fn p55_execute_impl(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        req: CamConfigCommandRequest,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        match req {
            CamConfigCommandRequest::Undo => Err(not_applicable(
                DriverKind::Mcp,
                "standalone headless MCP does not expose interactive Undo (Undo is provided by desktop GUI)",
            )),
            CamConfigCommandRequest::ConfigureRelativeCylindricalStock {
                setup_idx,
                radial_allowance_mm,
                axial_allowance_mm,
            } => {
                let sid = project.setups[setup_idx].id.clone();
                let _ = self.call_mcp_project_mutation(
                    "bdd_mcp_p55_cyl",
                    project,
                    model_files,
                    "setup_set_stock",
                    json!({
                        "setup": sid,
                        "mode": "relative_cylinder",
                        "radial_offset_mm": radial_allowance_mm,
                        "top_offset_mm": axial_allowance_mm,
                    }),
                )?;
                Ok(CamConfigCommandOutcome::SetupUpdated)
            }
            CamConfigCommandRequest::UpdateRelativeBoxTopAllowance {
                setup_idx,
                top_allowance_mm,
            } => {
                let sid = project.setups[setup_idx].id.clone();
                let _ = self.call_mcp_project_mutation(
                    "bdd_mcp_p55_top",
                    project,
                    model_files,
                    "setup_set_stock",
                    json!({ "setup": sid, "top_z": top_allowance_mm }),
                )?;
                Ok(CamConfigCommandOutcome::SetupUpdated)
            }
            CamConfigCommandRequest::ConfigureSimultaneous4AxisRotary {
                setup_idx,
                chuck_diameter_mm,
                clearance_offset_mm,
            } => {
                let sid = project.setups[setup_idx].id.clone();
                let _ = self.call_mcp_project_mutation(
                    "bdd_mcp_p55_rot",
                    project,
                    model_files,
                    "setup_set_rotary",
                    json!({
                        "setup": sid,
                        "mode": "simultaneous",
                        "chuck_diameter_mm": chuck_diameter_mm,
                        "chuck_length_mm": 25.0,
                        "clearance_radius_mm": clearance_offset_mm,
                    }),
                )?;
                Ok(CamConfigCommandOutcome::SetupUpdated)
            }
            CamConfigCommandRequest::ChangeUpstreamSetupConfig { setup_idx, change } => {
                let sid = project.setups[setup_idx].id.clone();
                let (tool, args) = match change {
                    SetupConfigChange::StockAllowance => {
                        ("setup_set_stock", json!({ "setup": sid, "top_z": 4.5 }))
                    }
                    SetupConfigChange::WorkOrigin => (
                        "setup_set_wcs",
                        json!({
                            "setup": sid,
                            "origin_mode": "stock_box_point",
                            "anchor": "top_front_left",
                            "offset_mm": [2.0, 0.0, 0.0],
                        }),
                    ),
                    SetupConfigChange::RotaryConfiguration => (
                        "setup_set_rotary",
                        json!({ "setup": sid, "mode": "indexed", "clearance_radius_mm": 8.0 }),
                    ),
                    SetupConfigChange::TargetBodies => (
                        "setup_manage",
                        json!({ "action": "set_target_bodies", "setup": sid, "target_bodies": [0] }),
                    ),
                };
                let _ = self.call_mcp_project_mutation(
                    "bdd_mcp_p55_up",
                    project,
                    model_files,
                    tool,
                    args,
                )?;
                Ok(CamConfigCommandOutcome::SetupUpdated)
            }
            CamConfigCommandRequest::AssignSetupPostProfile {
                setup_idx,
                post_profile,
            } => {
                let sid = project.setups[setup_idx].id.clone();
                let _ = self.call_mcp_project_mutation(
                    "bdd_mcp_p55_post",
                    project,
                    model_files,
                    "setup_manage",
                    json!({ "action": "set_post", "setup": sid, "post": post_profile }),
                )?;
                Ok(CamConfigCommandOutcome::SetupUpdated)
            }
            CamConfigCommandRequest::SubmitInvalidSetupConfigFault { setup_idx, fault } => {
                let before = SetupConfigSnapshot::from_setup(&project.setups[setup_idx]);
                let s0 = project.setups[setup_idx].id.clone();
                let s1 = project
                    .setups
                    .get(1)
                    .map_or_else(|| "setup_2".to_string(), |s| s.id.clone());
                let (tool, args) = match fault {
                    SetupConfigFault::SelfCarryoverLink => (
                        "setup_manage",
                        json!({ "action": "set_carryover", "setup": s0, "carryover_from_setup_id": s0 }),
                    ),
                    SetupConfigFault::CyclicCarryoverLink => (
                        "setup_manage",
                        json!({ "action": "set_carryover", "setup": s0, "carryover_from_setup_id": s1 }),
                    ),
                    SetupConfigFault::MissingFixturePinOrigin => (
                        "setup_set_wcs",
                        json!({
                            "setup": s0,
                            "origin_mode": "fixture_pin",
                            "fixture_id": "missing_plate",
                            "pin_id": "missing_pin",
                        }),
                    ),
                    SetupConfigFault::BlankPostProfile => (
                        "setup_manage",
                        json!({ "action": "set_post", "setup": s0, "post": "   " }),
                    ),
                    SetupConfigFault::NonFiniteStockTransform => (
                        "setup_set_stock",
                        json!({ "setup": s0, "stock_translate_mm": ["NaN", 0.0, 0.0] }),
                    ),
                };
                let (rejected, error_message) = self.call_mcp_project_fault_probe(
                    "bdd_mcp_p55_sflt",
                    project,
                    model_files,
                    tool,
                    args,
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
            CamConfigCommandRequest::CreateSharedKeepOut {
                name,
                sketch_id,
                radial_clearance_mm,
                axial_clearance_mm,
            } => {
                let resp = self.call_mcp_project_mutation(
                    "bdd_mcp_p55_kadd",
                    project,
                    model_files,
                    "keepout_manage",
                    json!({
                        "action": "add",
                        "name": name,
                        "sketch_entities": [sketch_id],
                        "radial_clearance_mm": radial_clearance_mm,
                        "axial_clearance_mm": axial_clearance_mm,
                    }),
                )?;
                Ok(CamConfigCommandOutcome::KeepOutCreated {
                    region_id: resp["id"].as_str().unwrap_or("").to_string(),
                })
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
                let args = match change {
                    KeepOutChange::ClearanceUpdate => {
                        json!({ "action": "edit", "id": region_id, "clearance_mm": 4.5 })
                    }
                    KeepOutChange::SuppressionToggle => {
                        json!({ "action": "edit", "id": region_id, "suppressed": true })
                    }
                    KeepOutChange::UnlinkFromOperation => {
                        json!({ "action": "unlink", "id": region_id, "setup": sid, "op": oid })
                    }
                    KeepOutChange::RemoveSharedRegion => {
                        json!({ "action": "remove", "id": region_id })
                    }
                };
                let _ = self.call_mcp_project_mutation(
                    "bdd_mcp_p55_kchg",
                    project,
                    model_files,
                    "keepout_manage",
                    args,
                )?;
                Ok(CamConfigCommandOutcome::KeepOutUpdated)
            }
            CamConfigCommandRequest::ApplySharedKeepOutToAllSetupOps {
                setup_idx,
                region_id,
            } => {
                let sid = project.setups[setup_idx].id.clone();
                let _ = self.call_mcp_project_mutation(
                    "bdd_mcp_p55_kall",
                    project,
                    model_files,
                    "keepout_manage",
                    json!({ "action": "apply_to_setup", "setup": sid, "id": region_id, "linked": true }),
                )?;
                Ok(CamConfigCommandOutcome::KeepOutUpdated)
            }
            CamConfigCommandRequest::PromoteLocalKeepOutToShared {
                setup_idx,
                op_idx,
                name,
            } => {
                let sid = project.setups[setup_idx].id.clone();
                let oid = project.setups[setup_idx].operations[op_idx].id.clone();
                let resp = self.call_mcp_project_mutation(
                    "bdd_mcp_p55_kprm",
                    project,
                    model_files,
                    "keepout_manage",
                    json!({ "action": "promote_local", "setup": sid, "op": oid, "name": name }),
                )?;
                Ok(CamConfigCommandOutcome::KeepOutPromoted {
                    region_id: resp["id"].as_str().unwrap_or("").to_string(),
                })
            }
            CamConfigCommandRequest::DetachSharedKeepOutToLocal {
                setup_idx,
                op_idx,
                region_id,
            } => {
                let sid = project.setups[setup_idx].id.clone();
                let oid = project.setups[setup_idx].operations[op_idx].id.clone();
                let _ = self.call_mcp_project_mutation(
                    "bdd_mcp_p55_kdet",
                    project,
                    model_files,
                    "keepout_manage",
                    json!({ "action": "detach_to_local", "setup": sid, "op": oid, "id": region_id }),
                )?;
                Ok(CamConfigCommandOutcome::KeepOutDetached)
            }
            CamConfigCommandRequest::RemoveSharedKeepOut { region_id } => {
                let _ = self.call_mcp_project_mutation(
                    "bdd_mcp_p55_krm",
                    project,
                    model_files,
                    "keepout_manage",
                    json!({ "action": "remove", "id": region_id }),
                )?;
                Ok(CamConfigCommandOutcome::KeepOutUpdated)
            }
            CamConfigCommandRequest::SubmitInvalidKeepOutFault {
                existing_region_id,
                fault,
            } => {
                let before = snapshot_keepout_list(project);
                let args = match fault {
                    KeepOutFault::DuplicateKeepOutId => json!({
                        "action": "add",
                        "id": existing_region_id,
                        "name": "Dup Keep-Out",
                    }),
                    KeepOutFault::UnknownKeepOutId => json!({
                        "action": "edit",
                        "id": "nonexistent_keepout_id",
                        "clearance_mm": 2.0,
                    }),
                    KeepOutFault::NegativeKeepOutClearance => json!({
                        "action": "edit",
                        "id": existing_region_id,
                        "clearance_mm": -2.5,
                    }),
                };
                let (rejected, error_message) = self.call_mcp_project_fault_probe(
                    "bdd_mcp_p55_kflt",
                    project,
                    model_files,
                    "keepout_manage",
                    args,
                )?;
                let after = snapshot_keepout_list(project);
                Ok(finish_keepout_fault_obs(
                    fault,
                    before,
                    after,
                    rejected,
                    error_message,
                ))
            }
            CamConfigCommandRequest::UpdateOpMaxStepdown {
                setup_idx,
                op_idx,
                stepdown_mm,
            } => {
                let sid = project.setups[setup_idx].id.clone();
                let oid = project.setups[setup_idx].operations[op_idx].id.clone();
                let _ = self.call_mcp_project_mutation(
                    "bdd_mcp_p55_sd",
                    project,
                    model_files,
                    "op_edit",
                    json!({ "setup": sid, "op": oid, "stepdown": stepdown_mm, "multiple_depths": true }),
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
                let _ = self.call_mcp_project_mutation(
                    "bdd_mcp_p55_so",
                    project,
                    model_files,
                    "op_edit",
                    json!({ "setup": sid, "op": oid, "stepover": stepover_mm }),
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
                let _ = self.call_mcp_project_mutation(
                    "bdd_mcp_p55_tool",
                    project,
                    model_files,
                    "op_edit",
                    json!({ "setup": sid, "op": oid, "tool": tool.id.0 }),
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
                let _ = self.call_mcp_project_mutation(
                    "bdd_mcp_p55_sel",
                    project,
                    model_files,
                    "op_select",
                    json!({ "setup": sid, "op": oid, "mode": "replace", "sketches": [sketch_id] }),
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
                let _ = self.call_mcp_project_mutation(
                    "bdd_mcp_p55_tab",
                    project,
                    model_files,
                    "op_edit",
                    json!({
                        "setup": sid,
                        "op": oid,
                        "tabs_enabled": true,
                        "manual_tabs": [{
                            "contour_index": 0,
                            "s_norm": s_norm,
                            "world_point_mm": world_point_mm,
                        }],
                    }),
                )?;
                Ok(CamConfigCommandOutcome::ManualTabPlaced)
            }
            CamConfigCommandRequest::ApplySafeMachinabilityFixes => {
                let resp = self.call_mcp_project_mutation(
                    "bdd_mcp_p55_adv",
                    project,
                    model_files,
                    "advisor_fix",
                    json!({ "all": true }),
                )?;
                Ok(CamConfigCommandOutcome::AdvisorFixesApplied {
                    applied_count: resp["applied_count"].as_u64().unwrap_or(0) as usize,
                })
            }
            CamConfigCommandRequest::SaveDerivedPresetForOp {
                setup_idx,
                op_idx,
                max_spindle_rpm,
            } => {
                let sid = project.setups[setup_idx].id.clone();
                let oid = project.setups[setup_idx].operations[op_idx].id.clone();
                let mut args = json!({
                    "action": "materialize_derived_preset",
                    "setup": sid,
                    "op": oid,
                });
                if let Some(rpm) = max_spindle_rpm {
                    args["max_spindle_rpm"] = json!(rpm);
                }
                let resp = self.call_mcp_project_mutation(
                    "bdd_mcp_p55_pre",
                    project,
                    model_files,
                    "op_manage",
                    args,
                )?;
                Ok(CamConfigCommandOutcome::DerivedPresetSaved {
                    preset_id: resp["preset_id"].as_str().unwrap_or("").to_string(),
                })
            }
            CamConfigCommandRequest::SubmitInvalidOpConfigFault {
                setup_idx,
                op_idx,
                fault,
            } => {
                let before_op = OperationConfigSnapshot::from_operation(
                    &project.setups[setup_idx].operations[op_idx],
                );
                let before_op_count = project.setups[setup_idx].operations.len();
                let sid = project.setups[setup_idx].id.clone();
                let oid = project.setups[setup_idx].operations[op_idx].id.clone();
                let drill_id = first_builtin_drill_id()?;
                let (tool, args) = match fault {
                    OpConfigFault::IncompatibleCutterKind => (
                        "op_edit",
                        json!({ "setup": sid, "op": oid, "tool": drill_id }),
                    ),
                    OpConfigFault::DuplicateOperationId => (
                        "op_add",
                        json!({ "setup": sid, "strategy": "pocket_2d", "id": oid }),
                    ),
                    OpConfigFault::OutOfRangeOperationIndex => (
                        "op_edit",
                        json!({ "setup": sid, "op": "99", "stepdown": 1.5 }),
                    ),
                    OpConfigFault::NonFiniteFeedrateOverride => {
                        ("op_edit", json!({ "setup": sid, "op": oid, "feed": "NaN" }))
                    }
                    OpConfigFault::BlankOperationName => {
                        ("op_edit", json!({ "setup": sid, "op": oid, "name": "   " }))
                    }
                };
                let (rejected, error_message) = self.call_mcp_project_fault_probe(
                    "bdd_mcp_p55_oflt",
                    project,
                    model_files,
                    tool,
                    args,
                )?;
                let after_op = OperationConfigSnapshot::from_operation(
                    &project.setups[setup_idx].operations[op_idx],
                );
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
    }
}
