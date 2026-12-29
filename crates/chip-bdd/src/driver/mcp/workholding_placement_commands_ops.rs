//! `McpDriver` implementations exercising real JSON-RPC 2.0 `workholding_add`,
//! `workholding_remove`, `workholding_wizard`, `setup_set_model_pose`, `setup_set_part_pose`,
//! `setup_arrange_parts`, `setup_align_parts`, `setup_pattern_parts`, and `setup_nest_sheet`
//! tools on `McpServer<HeadlessMcpBackend>`.

use std::collections::BTreeMap;

use chip_cam::FixtureKind;
use chip_project::ProjectDocument;
use serde_json::{Value, json};

use super::McpDriver;
use crate::{
    driver::{
        DriverKind,
        json_dto_shared::collect_new_op_ids,
        not_applicable,
        workholding_placement_commands_types::{
            P56FixtureFaultObs, P56PlacementFaultObs, P56PlateFaultObs, PlateHardwareSnapshot,
            WorkholdingPlacementCommandOutcome, WorkholdingPlacementCommandRequest,
            snapshot_setup_fixtures, snapshot_setup_placements,
        },
    },
    registry::StepError,
    steps::params::{
        PlacementFault, PlateHardwareFault, WorkholdingFixtureFault, WorkholdingWizardKind,
    },
};

fn parse_vec3_json(val: &Value, key: &str) -> Option<[f64; 3]> {
    let arr = val.get(key)?.as_array()?;
    if arr.len() != 3 {
        return None;
    }
    Some([arr[0].as_f64()?, arr[1].as_f64()?, arr[2].as_f64()?])
}

impl McpDriver {
    fn call_mcp_p56_reload(
        &mut self,
        prefix: &str,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        tool: &str,
        args: Value,
    ) -> Result<(), StepError> {
        let (_dir, proj_path, mut session) =
            self.open_session_for_project(prefix, project, None, Some(model_files))?;
        let _ = session.call_tool_ok(tool, args)?;
        let _ = session.call_tool_ok("project_save", json!({}))?;
        *project = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project ({tool}): {e}")))?;
        Ok(())
    }

    pub(super) fn p56_execute_impl(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        req: WorkholdingPlacementCommandRequest,
    ) -> Result<WorkholdingPlacementCommandOutcome, StepError> {
        match req {
            WorkholdingPlacementCommandRequest::Undo => Err(not_applicable(
                DriverKind::Mcp,
                "standalone headless MCP does not expose interactive Undo (Undo is provided by desktop GUI)",
            )),
            WorkholdingPlacementCommandRequest::AddRotaryChuckFixture {
                setup_idx,
                chuck_diameter_mm,
                chuck_length_mm,
            } => {
                let sid = project.setups[setup_idx].id.clone();
                let _ = self.call_mcp_project_mutation(
                    "bdd_mcp_p56_rot",
                    project,
                    model_files,
                    "workholding_add",
                    json!({
                        "setup": sid,
                        "kind": "rotary",
                        "rotary_preset": "custom",
                        "chuck_diameter_mm": chuck_diameter_mm,
                        "chuck_length_mm": chuck_length_mm,
                    }),
                )?;
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::AddCustomModelFixture {
                setup_idx,
                model_id,
                ..
            } => {
                let sid = project.setups[setup_idx].id.clone();
                let _ = self.call_mcp_project_mutation(
                    "bdd_mcp_p56_mod",
                    project,
                    model_files,
                    "workholding_add",
                    json!({ "setup": sid, "kind": "model", "model_id": model_id }),
                )?;
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::RemoveFixture {
                setup_idx,
                fixture_idx,
            } => {
                let sid = project.setups[setup_idx].id.clone();
                let fid = project.setups[setup_idx].fixtures[fixture_idx].id.clone();
                let _ = self.call_mcp_project_mutation(
                    "bdd_mcp_p56_rm",
                    project,
                    model_files,
                    "workholding_remove",
                    json!({ "setup": sid, "fixture": fid }),
                )?;
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::DuplicateFixture {
                setup_idx,
                fixture_idx,
            } => {
                let sid = project.setups[setup_idx].id.clone();
                let fid = project.setups[setup_idx].fixtures[fixture_idx].id.clone();
                let resp = self.call_mcp_project_mutation(
                    "bdd_mcp_p56_dup",
                    project,
                    model_files,
                    "workholding_add",
                    json!({ "setup": sid, "action": "duplicate", "fixture": fid }),
                )?;
                let new_idx = resp
                    .get("fixture_idx")
                    .and_then(Value::as_u64)
                    .and_then(|v| usize::try_from(v).ok())
                    .unwrap_or(fixture_idx + 1);
                let new_fixture_id = resp
                    .get("fixture_id")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                Ok(WorkholdingPlacementCommandOutcome::FixtureDuplicated {
                    new_idx,
                    new_fixture_id,
                })
            }
            WorkholdingPlacementCommandRequest::ReorderFixture {
                setup_idx,
                from_idx,
                to_slot,
            } => {
                let sid = project.setups[setup_idx].id.clone();
                let fid = project.setups[setup_idx].fixtures[from_idx].id.clone();
                let _ = self.call_mcp_project_mutation(
                    "bdd_mcp_p56_reord",
                    project,
                    model_files,
                    "workholding_add",
                    json!({ "setup": sid, "action": "reorder", "fixture": fid, "to_slot": to_slot }),
                )?;
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::SubmitInvalidFixtureFault { setup_idx, fault } => {
                let before = snapshot_setup_fixtures(project, setup_idx);
                let sid = project.setups[setup_idx].id.clone();
                let existing_id = project.setups[setup_idx]
                    .fixtures
                    .first()
                    .map_or_else(|| "fix_1".to_string(), |f| f.id.clone());
                let (tool, args) = match fault {
                    WorkholdingFixtureFault::OutOfRangeFixtureIndex => (
                        "workholding_remove",
                        json!({ "setup": sid, "fixture_index": 999 }),
                    ),
                    WorkholdingFixtureFault::DuplicateFixtureId => (
                        "workholding_add",
                        json!({ "setup": sid, "kind": "vise", "id": existing_id, "name": "Dup Vise" }),
                    ),
                    WorkholdingFixtureFault::OutOfRangeReorderSlot => (
                        "workholding_add",
                        json!({ "setup": sid, "action": "reorder", "fixture": existing_id, "to_slot": 999 }),
                    ),
                    WorkholdingFixtureFault::BlankFixtureName => (
                        "workholding_add",
                        json!({ "setup": sid, "kind": "vise", "name": "   " }),
                    ),
                };
                let (rejected, error_message) = self.call_mcp_project_fault_probe(
                    "bdd_mcp_p56_fix_flt",
                    project,
                    model_files,
                    tool,
                    args,
                )?;
                let after = snapshot_setup_fixtures(project, setup_idx);
                Ok(WorkholdingPlacementCommandOutcome::FixtureFault(
                    P56FixtureFaultObs {
                        fault,
                        rejected,
                        error_message,
                        before,
                        after,
                    },
                ))
            }
            WorkholdingPlacementCommandRequest::AddPlateClamp {
                setup_idx,
                fixture_idx,
                bolt_diameter_mm,
                strap_height_mm,
            } => {
                let sid = project.setups[setup_idx].id.clone();
                let fid = project.setups[setup_idx].fixtures[fixture_idx].id.clone();
                let _ = self.call_mcp_project_mutation(
                    "bdd_mcp_p56_clamp",
                    project,
                    model_files,
                    "workholding_add",
                    json!({
                        "setup": sid,
                        "kind": "plate_clamp",
                        "fixture": fid,
                        "grid": [0, 0],
                        "snap": true,
                        "bolt_diameter_mm": bolt_diameter_mm,
                        "strap_height_mm": strap_height_mm,
                    }),
                )?;
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::MovePlateLocatingPin {
                setup_idx,
                fixture_idx,
                pin_idx,
                col,
                row,
            } => {
                let sid = project.setups[setup_idx].id.clone();
                let fid = project.setups[setup_idx].fixtures[fixture_idx].id.clone();
                let _ = self.call_mcp_project_mutation(
                    "bdd_mcp_p56_mvpin",
                    project,
                    model_files,
                    "workholding_add",
                    json!({
                        "setup": sid,
                        "action": "update_pin",
                        "fixture": fid,
                        "pin_idx": pin_idx,
                        "grid": [col, row],
                        "snap": false,
                    }),
                )?;
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::RemovePlateHardware {
                setup_idx,
                fixture_idx,
                hardware_id,
            } => {
                let sid = project.setups[setup_idx].id.clone();
                let fid = project.setups[setup_idx].fixtures[fixture_idx].id.clone();
                let _ = self.call_mcp_project_mutation(
                    "bdd_mcp_p56_rmhw",
                    project,
                    model_files,
                    "workholding_remove",
                    json!({ "setup": sid, "fixture": fid, "hardware_id": hardware_id }),
                )?;
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::RunWorkholdingWizard {
                setup_idx,
                wizard_kind,
            } => {
                let before_doc = project.clone();
                let sid = project.setups[setup_idx].id.clone();
                let args = match wizard_kind {
                    WorkholdingWizardKind::FlipJig => {
                        json!({ "setup": sid, "wizard": "flip_jig" })
                    }
                    WorkholdingWizardKind::SoftJaw => {
                        json!({ "setup": sid, "wizard": "soft_jaws", "create_machining_setup": true })
                    }
                    WorkholdingWizardKind::FixturePlate => {
                        json!({ "setup": sid, "wizard": "fixture_plate" })
                    }
                };
                self.call_mcp_p56_reload(
                    "bdd_mcp_p56_wiz",
                    project,
                    model_files,
                    "workholding_wizard",
                    args,
                )?;
                let created_op_ids = collect_new_op_ids(&before_doc, project);
                Ok(WorkholdingPlacementCommandOutcome::WizardApplied { created_op_ids })
            }
            WorkholdingPlacementCommandRequest::SubmitInvalidPlateHardwareFault {
                setup_idx,
                fixture_idx,
                fault,
            } => {
                let before = PlateHardwareSnapshot::from_project(project, setup_idx, fixture_idx);
                let sid = project.setups[setup_idx].id.clone();
                let fid = project.setups[setup_idx].fixtures[fixture_idx].id.clone();
                let existing_pin_id = match &project.setups[setup_idx].fixtures[fixture_idx].kind {
                    FixtureKind::FixturePlate { pins, .. } => pins
                        .first()
                        .map_or_else(|| "pin_1".to_string(), |p| p.id.clone()),
                    _ => "pin_1".to_string(),
                };
                let (tool, args) = match fault {
                    PlateHardwareFault::OutOfBoundsPlateSlot => (
                        "workholding_add",
                        json!({ "setup": sid, "kind": "pin", "fixture": fid, "grid": [99, 99], "snap": false }),
                    ),
                    PlateHardwareFault::WrongPlateHoleKind => (
                        "workholding_add",
                        json!({ "setup": sid, "kind": "pin", "fixture": fid, "grid": [2, 0], "snap": false }),
                    ),
                    PlateHardwareFault::DuplicateHardwareId => (
                        "workholding_add",
                        json!({ "setup": sid, "kind": "pin", "fixture": fid, "pin_id": existing_pin_id, "grid": [1, 0], "snap": false }),
                    ),
                    PlateHardwareFault::UnknownHardwareId => (
                        "workholding_remove",
                        json!({ "setup": sid, "fixture": fid, "hardware_id": "nonexistent_plate_hw_999" }),
                    ),
                };
                let (rejected, error_message) = self.call_mcp_project_fault_probe(
                    "bdd_mcp_p56_pl_hw_flt",
                    project,
                    model_files,
                    tool,
                    args,
                )?;
                let after = PlateHardwareSnapshot::from_project(project, setup_idx, fixture_idx);
                Ok(WorkholdingPlacementCommandOutcome::PlateFault(
                    P56PlateFaultObs {
                        fault,
                        rejected,
                        error_message,
                        before,
                        after,
                    },
                ))
            }
            WorkholdingPlacementCommandRequest::SetMirroredPartPlacement {
                setup_idx,
                model_id,
                shift_x_mm,
                shift_y_mm,
            } => {
                let sid = project.setups[setup_idx].id.clone();
                let resp = self.call_mcp_project_mutation(
                    "bdd_mcp_p56_part_pose",
                    project,
                    model_files,
                    "setup_set_part_pose",
                    json!({
                        "setup": sid,
                        "part": model_id,
                        "mirror_x": true,
                        "translate_mm": [shift_x_mm, shift_y_mm, 0.0],
                        "included": true,
                    }),
                )?;
                Ok(WorkholdingPlacementCommandOutcome::MirroredPartPlaced {
                    posed_aabb_min_mm: parse_vec3_json(&resp, "posed_aabb_min_mm"),
                    posed_aabb_max_mm: parse_vec3_json(&resp, "posed_aabb_max_mm"),
                })
            }
            WorkholdingPlacementCommandRequest::SetSetupModelPoseTranslation {
                setup_idx,
                pose_x_mm,
                pose_y_mm,
            } => {
                let sid = project.setups[setup_idx].id.clone();
                let _ = self.call_mcp_project_mutation(
                    "bdd_mcp_p56_mod_pose",
                    project,
                    model_files,
                    "setup_set_model_pose",
                    json!({ "setup": sid, "translate_mm": [pose_x_mm, pose_y_mm, 0.0] }),
                )?;
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::ArrangePartsInGrid {
                setup_idx,
                gap_mm,
                max_row_width_mm,
            } => {
                let sid = project.setups[setup_idx].id.clone();
                self.call_mcp_p56_reload(
                    "bdd_mcp_p56_arr",
                    project,
                    model_files,
                    "setup_arrange_parts",
                    json!({
                        "setup": sid,
                        "mode": "grid_xy",
                        "gap_mm": gap_mm,
                        "max_row_width_mm": max_row_width_mm,
                        "ground_z": "zero",
                    }),
                )?;
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::AlignPartsMinY { setup_idx } => {
                let sid = project.setups[setup_idx].id.clone();
                self.call_mcp_p56_reload(
                    "bdd_mcp_p56_align",
                    project,
                    model_files,
                    "setup_align_parts",
                    json!({ "setup": sid, "align": "center_y" }),
                )?;
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::ApplyMirrorXyPattern {
                setup_idx,
                model_id,
                mirror_gap_mm,
            } => {
                let sid = project.setups[setup_idx].id.clone();
                self.call_mcp_p56_reload(
                    "bdd_mcp_p56_mxy",
                    project,
                    model_files,
                    "setup_pattern_parts",
                    json!({
                        "setup": sid,
                        "action": "apply",
                        "mode": "mirror_xy",
                        "source_part": model_id,
                        "offset_mm": -0.5 * mirror_gap_mm,
                        "keep_original": true,
                    }),
                )?;
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::ClearPatternsAndSheetNest { setup_idx } => {
                let sid = project.setups[setup_idx].id.clone();
                self.call_mcp_p56_reload(
                    "bdd_mcp_p56_clr",
                    project,
                    model_files,
                    "setup_pattern_parts",
                    json!({ "setup": sid, "action": "clear", "clear_sheet_nest": true }),
                )?;
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::NestSheetCopies {
                setup_idx,
                model_id,
                copy_count,
                gap_mm,
                sheet_width_mm,
                sheet_height_mm,
            } => {
                let sid = project.setups[setup_idx].id.clone();
                self.call_mcp_p56_reload(
                    "bdd_mcp_p56_nest",
                    project,
                    model_files,
                    "setup_nest_sheet",
                    json!({
                        "setup": sid,
                        "sheet_width_mm": sheet_width_mm,
                        "sheet_height_mm": sheet_height_mm,
                        "border_margin_mm": 5.0,
                        "part_spacing_mm": gap_mm,
                        "grain_rule": "locked",
                        "allow_mirror": false,
                        "sync_stock": true,
                        "quantities": [{ "part": model_id, "quantity": copy_count }],
                    }),
                )?;
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::SubmitInvalidPlacementFault {
                setup_idx,
                model_id,
                fault,
            } => {
                let before = snapshot_setup_placements(project, setup_idx);
                let sid = project.setups[setup_idx].id.clone();
                let (tool, args) = match fault {
                    PlacementFault::NonFinitePartPose => (
                        "setup_set_part_pose",
                        json!({ "setup": sid, "part": model_id, "translate_mm": ["NaN", 0.0, 0.0] }),
                    ),
                    PlacementFault::NegativeArrangeSpacing => (
                        "setup_arrange_parts",
                        json!({ "setup": sid, "mode": "grid_xy", "gap_mm": -5.0, "max_row_width_mm": 200.0 }),
                    ),
                    PlacementFault::UnknownPatternId => (
                        "setup_pattern_parts",
                        json!({ "setup": sid, "action": "remove", "pattern_id": "nonexistent_pattern_999" }),
                    ),
                    PlacementFault::OversizedSheetNestPart => (
                        "setup_nest_sheet",
                        json!({
                            "setup": sid,
                            "sheet_width_mm": 10.0,
                            "sheet_height_mm": 10.0,
                            "border_margin_mm": 2.0,
                            "part_spacing_mm": 2.0,
                            "quantities": [{ "part": model_id, "quantity": 1 }],
                        }),
                    ),
                };
                let (rejected, error_message) = self.call_mcp_project_fault_probe(
                    "bdd_mcp_p56_pl_flt",
                    project,
                    model_files,
                    tool,
                    args,
                )?;
                let after = snapshot_setup_placements(project, setup_idx);
                Ok(WorkholdingPlacementCommandOutcome::PlacementFault(
                    P56PlacementFaultObs {
                        fault,
                        rejected,
                        error_message,
                        before,
                        after,
                    },
                ))
            }
        }
    }
}
