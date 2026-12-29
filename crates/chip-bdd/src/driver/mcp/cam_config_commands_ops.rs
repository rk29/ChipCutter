//! Phase 55 (`p55-m5`) `McpDriver` implementations exercising real JSON-RPC 2.0
//! `setup_set_stock`, `setup_set_wcs`, `setup_set_rotary`, `setup_manage`, `keepout_manage`,
//! `op_add`, `op_edit`, `op_select`, `op_manage`, and `advisor_fix` tools on
//! `McpServer<HeadlessMcpBackend>`.

use std::collections::{BTreeMap, HashMap, HashSet};

use chip_cam::OperationStatus;
use chip_project::{AdvisorFixReportJson, ProjectDocument};
use chip_tools::{CutterGeometry, Tool, default_starter_tool_library};
use serde_json::{Value, json};

use super::McpDriver;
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

fn snapshot_statuses(project: &ProjectDocument) -> HashMap<(String, String), OperationStatus> {
    let mut map = HashMap::new();
    for setup in &project.setups {
        for op in &setup.operations {
            map.insert((setup.id.clone(), op.id.clone()), op.runtime_status.clone());
        }
    }
    map
}

fn json_string_set(val: &Value, key: &str) -> HashSet<String> {
    val.get(key)
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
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
            } => self.p55_mcp_rel_cyl_stock(
                project,
                model_files,
                setup_idx,
                radial_allowance_mm,
                axial_allowance_mm,
            ),
            CamConfigCommandRequest::UpdateRelativeBoxTopAllowance {
                setup_idx,
                top_allowance_mm,
            } => self.p55_mcp_rel_box_top(project, model_files, setup_idx, top_allowance_mm),
            CamConfigCommandRequest::ConfigureSimultaneous4AxisRotary {
                setup_idx,
                chuck_diameter_mm,
                clearance_offset_mm,
            } => self.p55_mcp_sim_4axis(
                project,
                model_files,
                setup_idx,
                chuck_diameter_mm,
                clearance_offset_mm,
            ),
            CamConfigCommandRequest::ChangeUpstreamSetupConfig { setup_idx, change } => {
                self.p55_mcp_upstream_setup(project, model_files, setup_idx, change)
            }
            CamConfigCommandRequest::AssignSetupPostProfile {
                setup_idx,
                post_profile,
            } => self.p55_mcp_post_profile(project, model_files, setup_idx, &post_profile),
            CamConfigCommandRequest::SubmitInvalidSetupConfigFault { setup_idx, fault } => {
                self.p55_mcp_setup_fault(project, model_files, setup_idx, fault)
            }
            CamConfigCommandRequest::CreateSharedKeepOut {
                name,
                sketch_id,
                radial_clearance_mm,
                axial_clearance_mm,
            } => self.p55_mcp_create_keepout(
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
            } => self.p55_mcp_keepout_change(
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
            } => self.p55_mcp_keepout_all_ops(project, model_files, setup_idx, &region_id),
            CamConfigCommandRequest::PromoteLocalKeepOutToShared {
                setup_idx,
                op_idx,
                name,
            } => self.p55_mcp_promote_keepout(project, model_files, setup_idx, op_idx, &name),
            CamConfigCommandRequest::DetachSharedKeepOutToLocal {
                setup_idx,
                op_idx,
                region_id,
            } => self.p55_mcp_detach_keepout(project, model_files, setup_idx, op_idx, &region_id),
            CamConfigCommandRequest::RemoveSharedKeepOut { region_id } => {
                self.p55_mcp_remove_keepout(project, model_files, &region_id)
            }
            CamConfigCommandRequest::SubmitInvalidKeepOutFault {
                existing_region_id,
                fault,
            } => self.p55_mcp_keepout_fault(project, model_files, &existing_region_id, fault),
            CamConfigCommandRequest::UpdateOpMaxStepdown {
                setup_idx,
                op_idx,
                stepdown_mm,
            } => self.p55_mcp_op_stepdown(project, model_files, setup_idx, op_idx, stepdown_mm),
            CamConfigCommandRequest::UpdateOpStepover {
                setup_idx,
                op_idx,
                stepover_mm,
            } => self.p55_mcp_op_stepover(project, model_files, setup_idx, op_idx, stepover_mm),
            CamConfigCommandRequest::AssignCompatibleToolFromGlobalLibrary {
                setup_idx,
                op_idx,
                tool,
            } => self.p55_mcp_assign_tool(project, model_files, setup_idx, op_idx, &tool),
            CamConfigCommandRequest::ReplaceOpMachiningSelection {
                setup_idx,
                op_idx,
                sketch_id,
            } => {
                self.p55_mcp_replace_selection(project, model_files, setup_idx, op_idx, &sketch_id)
            }
            CamConfigCommandRequest::PlaceManualHoldingTab {
                setup_idx,
                op_idx,
                s_norm,
                world_point_mm,
            } => self.p55_mcp_place_manual_tab(
                project,
                model_files,
                setup_idx,
                op_idx,
                s_norm,
                world_point_mm,
            ),
            CamConfigCommandRequest::ApplySafeMachinabilityFixes => {
                self.p55_mcp_advisor_fixes(project, model_files)
            }
            CamConfigCommandRequest::SaveDerivedPresetForOp {
                setup_idx,
                op_idx,
                max_spindle_rpm,
            } => self.p55_mcp_save_derived_preset(
                project,
                model_files,
                setup_idx,
                op_idx,
                max_spindle_rpm,
            ),
            CamConfigCommandRequest::SubmitInvalidOpConfigFault {
                setup_idx,
                op_idx,
                fault,
            } => self.p55_mcp_op_fault(project, model_files, setup_idx, op_idx, fault),
        }
    }

    fn p55_mcp_rel_cyl_stock(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        radial_allowance_mm: f64,
        axial_allowance_mm: f64,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let setup_id = project.setups[setup_idx].id.clone();
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p55_cyl", project, None, Some(model_files))?;
        let resp = session.call_tool_ok(
            "setup_set_stock",
            json!({
                "setup": setup_id,
                "mode": "relative_cylinder",
                "radial_offset_mm": radial_allowance_mm,
                "top_offset_mm": axial_allowance_mm,
            }),
        )?;
        let _ = session.call_tool_ok("project_save", json!({}))?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project: {e}")))?;
        restore_unaffected_statuses(
            &mut reloaded,
            &prev,
            &json_string_set(&resp, "invalidated_setup_ids"),
            &json_string_set(&resp, "invalidated_op_ids"),
        );
        *project = reloaded;
        Ok(CamConfigCommandOutcome::SetupUpdated)
    }

    fn p55_mcp_rel_box_top(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        top_allowance_mm: f64,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let setup_id = project.setups[setup_idx].id.clone();
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p55_top", project, None, Some(model_files))?;
        let resp = session.call_tool_ok(
            "setup_set_stock",
            json!({
                "setup": setup_id,
                "top_z": top_allowance_mm,
            }),
        )?;
        let _ = session.call_tool_ok("project_save", json!({}))?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project: {e}")))?;
        restore_unaffected_statuses(
            &mut reloaded,
            &prev,
            &json_string_set(&resp, "invalidated_setup_ids"),
            &json_string_set(&resp, "invalidated_op_ids"),
        );
        *project = reloaded;
        Ok(CamConfigCommandOutcome::SetupUpdated)
    }

    fn p55_mcp_sim_4axis(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        chuck_diameter_mm: f64,
        clearance_offset_mm: f64,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let setup_id = project.setups[setup_idx].id.clone();
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p55_rot", project, None, Some(model_files))?;
        let resp = session.call_tool_ok(
            "setup_set_rotary",
            json!({
                "setup": setup_id,
                "mode": "simultaneous",
                "chuck_diameter_mm": chuck_diameter_mm,
                "chuck_length_mm": 25.0,
                "clearance_radius_mm": clearance_offset_mm,
            }),
        )?;
        let _ = session.call_tool_ok("project_save", json!({}))?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project: {e}")))?;
        restore_unaffected_statuses(
            &mut reloaded,
            &prev,
            &json_string_set(&resp, "invalidated_setup_ids"),
            &json_string_set(&resp, "invalidated_op_ids"),
        );
        *project = reloaded;
        Ok(CamConfigCommandOutcome::SetupUpdated)
    }

    fn p55_mcp_upstream_setup(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        change: SetupConfigChange,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let setup_id = project.setups[setup_idx].id.clone();
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p55_up", project, None, Some(model_files))?;
        let (tool, args) = match change {
            SetupConfigChange::StockAllowance => (
                "setup_set_stock",
                json!({ "setup": setup_id, "top_z": 4.5 }),
            ),
            SetupConfigChange::WorkOrigin => (
                "setup_set_wcs",
                json!({
                    "setup": setup_id,
                    "origin_mode": "stock_box_point",
                    "anchor": "top_front_left",
                    "offset_mm": [2.0, 0.0, 0.0],
                }),
            ),
            SetupConfigChange::RotaryConfiguration => (
                "setup_set_rotary",
                json!({
                    "setup": setup_id,
                    "mode": "indexed",
                    "clearance_radius_mm": 8.0,
                }),
            ),
            SetupConfigChange::TargetBodies => (
                "setup_manage",
                json!({
                    "action": "set_target_bodies",
                    "setup": setup_id,
                    "target_bodies": [0],
                }),
            ),
        };
        let resp = session.call_tool_ok(tool, args)?;
        let _ = session.call_tool_ok("project_save", json!({}))?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project: {e}")))?;
        restore_unaffected_statuses(
            &mut reloaded,
            &prev,
            &json_string_set(&resp, "invalidated_setup_ids"),
            &json_string_set(&resp, "invalidated_op_ids"),
        );
        *project = reloaded;
        Ok(CamConfigCommandOutcome::SetupUpdated)
    }

    fn p55_mcp_post_profile(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        post_profile: &str,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let setup_id = project.setups[setup_idx].id.clone();
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p55_post", project, None, Some(model_files))?;
        let _ = session.call_tool_ok(
            "setup_manage",
            json!({
                "action": "set_post",
                "setup": setup_id,
                "post": post_profile,
            }),
        )?;
        let _ = session.call_tool_ok("project_save", json!({}))?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project: {e}")))?;
        restore_unaffected_statuses(&mut reloaded, &prev, &HashSet::new(), &HashSet::new());
        *project = reloaded;
        Ok(CamConfigCommandOutcome::SetupUpdated)
    }

    fn p55_mcp_setup_fault(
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
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p55_sflt", project, None, Some(model_files))?;
        let (tool, args) = match fault {
            SetupConfigFault::SelfCarryoverLink => (
                "setup_manage",
                json!({
                    "action": "set_carryover",
                    "setup": s0_id,
                    "carryover_from_setup_id": s0_id,
                }),
            ),
            SetupConfigFault::CyclicCarryoverLink => (
                "setup_manage",
                json!({
                    "action": "set_carryover",
                    "setup": s0_id,
                    "carryover_from_setup_id": s1_id,
                }),
            ),
            SetupConfigFault::MissingFixturePinOrigin => (
                "setup_set_wcs",
                json!({
                    "setup": s0_id,
                    "origin_mode": "fixture_pin",
                    "fixture_id": "missing_plate",
                    "pin_id": "missing_pin",
                }),
            ),
            SetupConfigFault::BlankPostProfile => (
                "setup_manage",
                json!({
                    "action": "set_post",
                    "setup": s0_id,
                    "post": "   ",
                }),
            ),
            SetupConfigFault::NonFiniteStockTransform => (
                "setup_set_stock",
                json!({
                    "setup": s0_id,
                    "stock_translate_mm": ["NaN", 0.0, 0.0],
                }),
            ),
        };
        let (rejected, error_message) = match session.call_tool_ok(tool, args) {
            Ok(v) => (false, format!("unexpectedly succeeded: {v}")),
            Err(e) => (true, e.to_string()),
        };
        let _ = session.call_tool_ok("project_save", json!({}))?;
        let reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project: {e}")))?;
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

    fn p55_mcp_create_keepout(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        name: &str,
        sketch_id: &str,
        radial_clearance_mm: f64,
        axial_clearance_mm: f64,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p55_kadd", project, None, Some(model_files))?;
        let resp = session.call_tool_ok(
            "keepout_manage",
            json!({
                "action": "add",
                "name": name,
                "sketch_entities": [sketch_id],
                "radial_clearance_mm": radial_clearance_mm,
                "axial_clearance_mm": axial_clearance_mm,
            }),
        )?;
        let region_id = resp["id"].as_str().unwrap_or("").to_string();
        let _ = session.call_tool_ok("project_save", json!({}))?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project: {e}")))?;
        restore_unaffected_statuses(&mut reloaded, &prev, &HashSet::new(), &HashSet::new());
        *project = reloaded;
        Ok(CamConfigCommandOutcome::KeepOutCreated { region_id })
    }

    fn p55_mcp_keepout_change(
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
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p55_kchg", project, None, Some(model_files))?;
        let args = match change {
            KeepOutChange::ClearanceUpdate => json!({
                "action": "edit",
                "id": region_id,
                "clearance_mm": 4.5,
            }),
            KeepOutChange::SuppressionToggle => json!({
                "action": "edit",
                "id": region_id,
                "suppressed": true,
            }),
            KeepOutChange::UnlinkFromOperation => json!({
                "action": "unlink",
                "id": region_id,
                "setup": setup_id,
                "op": op_id,
            }),
            KeepOutChange::RemoveSharedRegion => json!({
                "action": "remove",
                "id": region_id,
            }),
        };
        let resp = session.call_tool_ok("keepout_manage", args)?;
        let _ = session.call_tool_ok("project_save", json!({}))?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project: {e}")))?;
        restore_unaffected_statuses(
            &mut reloaded,
            &prev,
            &HashSet::new(),
            &json_string_set(&resp, "invalidated_op_ids"),
        );
        *project = reloaded;
        Ok(CamConfigCommandOutcome::KeepOutUpdated)
    }

    fn p55_mcp_keepout_all_ops(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        region_id: &str,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let setup_id = project.setups[setup_idx].id.clone();
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p55_kall", project, None, Some(model_files))?;
        let resp = session.call_tool_ok(
            "keepout_manage",
            json!({
                "action": "apply_to_setup",
                "setup": setup_id,
                "id": region_id,
                "linked": true,
            }),
        )?;
        let _ = session.call_tool_ok("project_save", json!({}))?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project: {e}")))?;
        restore_unaffected_statuses(
            &mut reloaded,
            &prev,
            &HashSet::new(),
            &json_string_set(&resp, "invalidated_op_ids"),
        );
        *project = reloaded;
        Ok(CamConfigCommandOutcome::KeepOutUpdated)
    }

    fn p55_mcp_promote_keepout(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        op_idx: usize,
        name: &str,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let setup_id = project.setups[setup_idx].id.clone();
        let op_id = project.setups[setup_idx].operations[op_idx].id.clone();
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p55_kprm", project, None, Some(model_files))?;
        let resp = session.call_tool_ok(
            "keepout_manage",
            json!({
                "action": "promote_local",
                "setup": setup_id,
                "op": op_id,
                "name": name,
            }),
        )?;
        let region_id = resp["id"].as_str().unwrap_or("").to_string();
        let _ = session.call_tool_ok("project_save", json!({}))?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project: {e}")))?;
        restore_unaffected_statuses(
            &mut reloaded,
            &prev,
            &HashSet::new(),
            &json_string_set(&resp, "invalidated_op_ids"),
        );
        *project = reloaded;
        Ok(CamConfigCommandOutcome::KeepOutPromoted { region_id })
    }

    fn p55_mcp_detach_keepout(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        op_idx: usize,
        region_id: &str,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let setup_id = project.setups[setup_idx].id.clone();
        let op_id = project.setups[setup_idx].operations[op_idx].id.clone();
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p55_kdet", project, None, Some(model_files))?;
        let resp = session.call_tool_ok(
            "keepout_manage",
            json!({
                "action": "detach_to_local",
                "setup": setup_id,
                "op": op_id,
                "id": region_id,
            }),
        )?;
        let _ = session.call_tool_ok("project_save", json!({}))?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project: {e}")))?;
        restore_unaffected_statuses(
            &mut reloaded,
            &prev,
            &HashSet::new(),
            &json_string_set(&resp, "invalidated_op_ids"),
        );
        *project = reloaded;
        Ok(CamConfigCommandOutcome::KeepOutDetached)
    }

    fn p55_mcp_remove_keepout(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        region_id: &str,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p55_krm", project, None, Some(model_files))?;
        let resp = session.call_tool_ok(
            "keepout_manage",
            json!({ "action": "remove", "id": region_id }),
        )?;
        let _ = session.call_tool_ok("project_save", json!({}))?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project: {e}")))?;
        restore_unaffected_statuses(
            &mut reloaded,
            &prev,
            &HashSet::new(),
            &json_string_set(&resp, "invalidated_op_ids"),
        );
        *project = reloaded;
        Ok(CamConfigCommandOutcome::KeepOutUpdated)
    }

    fn p55_mcp_keepout_fault(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        existing_region_id: &str,
        fault: KeepOutFault,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let before = snapshot_keepout_list(project);
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p55_kflt", project, None, Some(model_files))?;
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
        let (rejected, error_message) = match session.call_tool_ok("keepout_manage", args) {
            Ok(v) => (false, format!("unexpectedly succeeded: {v}")),
            Err(e) => (true, e.to_string()),
        };
        let _ = session.call_tool_ok("project_save", json!({}))?;
        let reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project: {e}")))?;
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

    fn p55_mcp_op_stepdown(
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
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p55_sd", project, None, Some(model_files))?;
        let resp = session.call_tool_ok(
            "op_edit",
            json!({
                "setup": setup_id,
                "op": op_id,
                "stepdown": stepdown_mm,
                "multiple_depths": true,
            }),
        )?;
        let _ = session.call_tool_ok("project_save", json!({}))?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project: {e}")))?;
        restore_unaffected_statuses(
            &mut reloaded,
            &prev,
            &HashSet::new(),
            &json_string_set(&resp, "invalidated_op_ids"),
        );
        *project = reloaded;
        Ok(CamConfigCommandOutcome::OperationUpdated)
    }

    fn p55_mcp_op_stepover(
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
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p55_so", project, None, Some(model_files))?;
        let resp = session.call_tool_ok(
            "op_edit",
            json!({
                "setup": setup_id,
                "op": op_id,
                "stepover": stepover_mm,
            }),
        )?;
        let _ = session.call_tool_ok("project_save", json!({}))?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project: {e}")))?;
        restore_unaffected_statuses(
            &mut reloaded,
            &prev,
            &HashSet::new(),
            &json_string_set(&resp, "invalidated_op_ids"),
        );
        *project = reloaded;
        Ok(CamConfigCommandOutcome::OperationUpdated)
    }

    fn p55_mcp_assign_tool(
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
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p55_tool", project, None, Some(model_files))?;
        let resp = session.call_tool_ok(
            "op_edit",
            json!({
                "setup": setup_id,
                "op": op_id,
                "tool": tool.id.0,
            }),
        )?;
        let _ = session.call_tool_ok("project_save", json!({}))?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project: {e}")))?;
        restore_unaffected_statuses(
            &mut reloaded,
            &prev,
            &HashSet::new(),
            &json_string_set(&resp, "invalidated_op_ids"),
        );
        let preset_id = reloaded.setups[setup_idx].operations[op_idx]
            .preset_id
            .clone();
        *project = reloaded;
        Ok(CamConfigCommandOutcome::ToolAssigned {
            tool_id: tool.id.clone(),
            preset_id,
        })
    }

    fn p55_mcp_replace_selection(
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
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p55_sel", project, None, Some(model_files))?;
        let resp = session.call_tool_ok(
            "op_select",
            json!({
                "setup": setup_id,
                "op": op_id,
                "mode": "replace",
                "sketches": [sketch_id],
            }),
        )?;
        let _ = session.call_tool_ok("project_save", json!({}))?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project: {e}")))?;
        restore_unaffected_statuses(
            &mut reloaded,
            &prev,
            &HashSet::new(),
            &json_string_set(&resp, "invalidated_op_ids"),
        );
        let selections = reloaded.setups[setup_idx].operations[op_idx]
            .selections
            .clone();
        *project = reloaded;
        Ok(CamConfigCommandOutcome::SelectionReplaced { selections })
    }

    fn p55_mcp_place_manual_tab(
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
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p55_tab", project, None, Some(model_files))?;
        let resp = session.call_tool_ok(
            "op_edit",
            json!({
                "setup": setup_id,
                "op": op_id,
                "tabs_enabled": true,
                "manual_tabs": [{
                    "contour_index": 0,
                    "s_norm": s_norm,
                    "world_point_mm": world_point_mm,
                }],
            }),
        )?;
        let _ = session.call_tool_ok("project_save", json!({}))?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project: {e}")))?;
        restore_unaffected_statuses(
            &mut reloaded,
            &prev,
            &HashSet::new(),
            &json_string_set(&resp, "invalidated_op_ids"),
        );
        *project = reloaded;
        Ok(CamConfigCommandOutcome::ManualTabPlaced)
    }

    fn p55_mcp_advisor_fixes(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p55_adv", project, None, Some(model_files))?;
        let parsed: AdvisorFixReportJson =
            session.call_tool_typed("advisor_fix", json!({ "all": true }))?;
        let applied_count = parsed.applied_count;
        let _ = session.call_tool_ok("project_save", json!({}))?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project: {e}")))?;
        let dirty_ops: HashSet<String> = parsed.invalidated_op_ids.into_iter().collect();
        restore_unaffected_statuses(&mut reloaded, &prev, &HashSet::new(), &dirty_ops);
        *project = reloaded;
        Ok(CamConfigCommandOutcome::AdvisorFixesApplied { applied_count })
    }

    fn p55_mcp_save_derived_preset(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        op_idx: usize,
        max_spindle_rpm: Option<f64>,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let setup_id = project.setups[setup_idx].id.clone();
        let op_id = project.setups[setup_idx].operations[op_idx].id.clone();
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p55_pre", project, None, Some(model_files))?;
        let mut args = json!({
            "action": "materialize_derived_preset",
            "setup": setup_id,
            "op": op_id,
        });
        if let Some(rpm) = max_spindle_rpm {
            args["max_spindle_rpm"] = json!(rpm);
        }
        let resp = session.call_tool_ok("op_manage", args)?;
        let preset_id = resp["preset_id"].as_str().unwrap_or("").to_string();
        let _ = session.call_tool_ok("project_save", json!({}))?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project: {e}")))?;
        restore_unaffected_statuses(
            &mut reloaded,
            &prev,
            &HashSet::new(),
            &json_string_set(&resp, "invalidated_op_ids"),
        );
        *project = reloaded;
        Ok(CamConfigCommandOutcome::DerivedPresetSaved { preset_id })
    }

    fn p55_mcp_op_fault(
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
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p55_oflt", project, None, Some(model_files))?;
        let (tool, args) = match fault {
            OpConfigFault::IncompatibleCutterKind => (
                "op_edit",
                json!({ "setup": setup_id, "op": op_id, "tool": drill_id }),
            ),
            OpConfigFault::DuplicateOperationId => (
                "op_add",
                json!({ "setup": setup_id, "strategy": "pocket_2d", "id": op_id }),
            ),
            OpConfigFault::OutOfRangeOperationIndex => (
                "op_edit",
                json!({ "setup": setup_id, "op": "99", "stepdown": 1.5 }),
            ),
            OpConfigFault::NonFiniteFeedrateOverride => (
                "op_edit",
                json!({ "setup": setup_id, "op": op_id, "feed": "NaN" }),
            ),
            OpConfigFault::BlankOperationName => (
                "op_edit",
                json!({ "setup": setup_id, "op": op_id, "name": "   " }),
            ),
        };
        let (rejected, error_message) = match session.call_tool_ok(tool, args) {
            Ok(v) => (false, format!("unexpectedly succeeded: {v}")),
            Err(e) => (true, e.to_string()),
        };
        let _ = session.call_tool_ok("project_save", json!({}))?;
        let reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project: {e}")))?;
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
