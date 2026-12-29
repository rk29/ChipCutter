//! Phase 56 (`p56-m5`) `McpDriver` implementations exercising real JSON-RPC 2.0
//! `workholding_add`, `workholding_remove`, `workholding_wizard`, `setup_set_model_pose`,
//! `setup_set_part_pose`, `setup_arrange_parts`, `setup_align_parts`, `setup_pattern_parts`,
//! and `setup_nest_sheet` tools on `McpServer<HeadlessMcpBackend>`.

use std::collections::{BTreeMap, HashMap, HashSet};

use chip_cam::{FixtureKind, OperationStatus};
use chip_project::ProjectDocument;
use serde_json::{Value, json};

use super::McpDriver;
use crate::{
    driver::{
        DriverKind, not_applicable,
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

fn parse_vec3_json(val: &Value, key: &str) -> Option<[f64; 3]> {
    let arr = val.get(key)?.as_array()?;
    if arr.len() != 3 {
        return None;
    }
    Some([arr[0].as_f64()?, arr[1].as_f64()?, arr[2].as_f64()?])
}

fn collect_new_op_ids(before: &ProjectDocument, after: &ProjectDocument) -> Vec<String> {
    let prev_ids: HashSet<String> = before
        .setups
        .iter()
        .flat_map(|s| s.operations.iter().map(|o| o.id.clone()))
        .collect();
    after
        .setups
        .iter()
        .flat_map(|s| s.operations.iter().map(|o| o.id.clone()))
        .filter(|id| !prev_ids.contains(id))
        .collect()
}

impl McpDriver {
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
            } => self.p56_mcp_add_rotary(
                project,
                model_files,
                setup_idx,
                chuck_diameter_mm,
                chuck_length_mm,
            ),
            WorkholdingPlacementCommandRequest::AddCustomModelFixture {
                setup_idx,
                model_id,
                ..
            } => self.p56_mcp_add_model_fixture(project, model_files, setup_idx, &model_id),
            WorkholdingPlacementCommandRequest::RemoveFixture {
                setup_idx,
                fixture_idx,
            } => self.p56_mcp_remove_fixture(project, model_files, setup_idx, fixture_idx),
            WorkholdingPlacementCommandRequest::DuplicateFixture {
                setup_idx,
                fixture_idx,
            } => self.p56_mcp_duplicate_fixture(project, model_files, setup_idx, fixture_idx),
            WorkholdingPlacementCommandRequest::ReorderFixture {
                setup_idx,
                from_idx,
                to_slot,
            } => self.p56_mcp_reorder_fixture(project, model_files, setup_idx, from_idx, to_slot),
            WorkholdingPlacementCommandRequest::SubmitInvalidFixtureFault { setup_idx, fault } => {
                self.p56_mcp_fixture_fault(project, model_files, setup_idx, fault)
            }
            WorkholdingPlacementCommandRequest::AddPlateClamp {
                setup_idx,
                fixture_idx,
                bolt_diameter_mm,
                strap_height_mm,
            } => self.p56_mcp_add_plate_clamp(
                project,
                model_files,
                setup_idx,
                fixture_idx,
                bolt_diameter_mm,
                strap_height_mm,
            ),
            WorkholdingPlacementCommandRequest::MovePlateLocatingPin {
                setup_idx,
                fixture_idx,
                pin_idx,
                col,
                row,
            } => self.p56_mcp_move_plate_pin(
                project,
                model_files,
                setup_idx,
                fixture_idx,
                pin_idx,
                col,
                row,
            ),
            WorkholdingPlacementCommandRequest::RemovePlateHardware {
                setup_idx,
                fixture_idx,
                hardware_id,
            } => self.p56_mcp_remove_plate_hw(
                project,
                model_files,
                setup_idx,
                fixture_idx,
                &hardware_id,
            ),
            WorkholdingPlacementCommandRequest::RunWorkholdingWizard {
                setup_idx,
                wizard_kind,
            } => self.p56_mcp_run_wizard(project, model_files, setup_idx, wizard_kind),
            WorkholdingPlacementCommandRequest::SubmitInvalidPlateHardwareFault {
                setup_idx,
                fixture_idx,
                fault,
            } => self.p56_mcp_plate_fault(project, model_files, setup_idx, fixture_idx, fault),
            WorkholdingPlacementCommandRequest::SetMirroredPartPlacement {
                setup_idx,
                model_id,
                shift_x_mm,
                shift_y_mm,
            } => self.p56_mcp_mirrored_part_pose(
                project,
                model_files,
                setup_idx,
                &model_id,
                shift_x_mm,
                shift_y_mm,
            ),
            WorkholdingPlacementCommandRequest::SetSetupModelPoseTranslation {
                setup_idx,
                pose_x_mm,
                pose_y_mm,
            } => self.p56_mcp_model_pose(project, model_files, setup_idx, pose_x_mm, pose_y_mm),
            WorkholdingPlacementCommandRequest::ArrangePartsInGrid {
                setup_idx,
                gap_mm,
                max_row_width_mm,
            } => self.p56_mcp_arrange_parts(
                project,
                model_files,
                setup_idx,
                gap_mm,
                max_row_width_mm,
            ),
            WorkholdingPlacementCommandRequest::AlignPartsMinY { setup_idx } => {
                self.p56_mcp_align_parts(project, model_files, setup_idx)
            }
            WorkholdingPlacementCommandRequest::ApplyMirrorXyPattern {
                setup_idx,
                model_id,
                mirror_gap_mm,
            } => self.p56_mcp_mirror_xy(project, model_files, setup_idx, &model_id, mirror_gap_mm),
            WorkholdingPlacementCommandRequest::ClearPatternsAndSheetNest { setup_idx } => {
                self.p56_mcp_clear_patterns(project, model_files, setup_idx)
            }
            WorkholdingPlacementCommandRequest::NestSheetCopies {
                setup_idx,
                model_id,
                copy_count,
                gap_mm,
                sheet_width_mm,
                sheet_height_mm,
            } => self.p56_mcp_nest_sheet(
                project,
                model_files,
                setup_idx,
                &model_id,
                copy_count,
                gap_mm,
                sheet_width_mm,
                sheet_height_mm,
            ),
            WorkholdingPlacementCommandRequest::SubmitInvalidPlacementFault {
                setup_idx,
                model_id,
                fault,
            } => self.p56_mcp_placement_fault(project, model_files, setup_idx, &model_id, fault),
        }
    }

    fn p56_mcp_add_rotary(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        chuck_diameter_mm: f64,
        chuck_length_mm: f64,
    ) -> Result<WorkholdingPlacementCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let setup_id = project.setups[setup_idx].id.clone();
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p56_rot", project, None, Some(model_files))?;
        let resp = session.call_tool_ok(
            "workholding_add",
            json!({
                "setup": setup_id,
                "kind": "rotary",
                "rotary_preset": "custom",
                "chuck_diameter_mm": chuck_diameter_mm,
                "chuck_length_mm": chuck_length_mm,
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
        Ok(WorkholdingPlacementCommandOutcome::Done)
    }

    fn p56_mcp_add_model_fixture(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        model_id: &str,
    ) -> Result<WorkholdingPlacementCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let setup_id = project.setups[setup_idx].id.clone();
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p56_mod", project, None, Some(model_files))?;
        let resp = session.call_tool_ok(
            "workholding_add",
            json!({
                "setup": setup_id,
                "kind": "model",
                "model_id": model_id,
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
        Ok(WorkholdingPlacementCommandOutcome::Done)
    }

    fn p56_mcp_remove_fixture(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        fixture_idx: usize,
    ) -> Result<WorkholdingPlacementCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let setup_id = project.setups[setup_idx].id.clone();
        let fixture_id = project.setups[setup_idx].fixtures[fixture_idx].id.clone();
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p56_rm", project, None, Some(model_files))?;
        let resp = session.call_tool_ok(
            "workholding_remove",
            json!({
                "setup": setup_id,
                "fixture": fixture_id,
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
        Ok(WorkholdingPlacementCommandOutcome::Done)
    }

    fn p56_mcp_duplicate_fixture(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        fixture_idx: usize,
    ) -> Result<WorkholdingPlacementCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let setup_id = project.setups[setup_idx].id.clone();
        let fixture_id = project.setups[setup_idx].fixtures[fixture_idx].id.clone();
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p56_dup", project, None, Some(model_files))?;
        let resp = session.call_tool_ok(
            "workholding_add",
            json!({
                "setup": setup_id,
                "action": "duplicate",
                "fixture": fixture_id,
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
        *project = reloaded;
        Ok(WorkholdingPlacementCommandOutcome::FixtureDuplicated {
            new_idx,
            new_fixture_id,
        })
    }

    fn p56_mcp_reorder_fixture(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        from_idx: usize,
        to_slot: usize,
    ) -> Result<WorkholdingPlacementCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let setup_id = project.setups[setup_idx].id.clone();
        let fixture_id = project.setups[setup_idx].fixtures[from_idx].id.clone();
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p56_reord", project, None, Some(model_files))?;
        let _ = session.call_tool_ok(
            "workholding_add",
            json!({
                "setup": setup_id,
                "action": "reorder",
                "fixture": fixture_id,
                "to_slot": to_slot,
            }),
        )?;
        let _ = session.call_tool_ok("project_save", json!({}))?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project: {e}")))?;
        restore_unaffected_statuses(&mut reloaded, &prev, &HashSet::new(), &HashSet::new());
        *project = reloaded;
        Ok(WorkholdingPlacementCommandOutcome::Done)
    }

    fn p56_mcp_fixture_fault(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        fault: WorkholdingFixtureFault,
    ) -> Result<WorkholdingPlacementCommandOutcome, StepError> {
        let before = snapshot_setup_fixtures(project, setup_idx);
        let setup_id = project.setups[setup_idx].id.clone();
        let existing_id = project.setups[setup_idx]
            .fixtures
            .first()
            .map_or_else(|| "fix_1".to_string(), |f| f.id.clone());
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p56_fix_flt", project, None, Some(model_files))?;
        let (tool, args) = match fault {
            WorkholdingFixtureFault::OutOfRangeFixtureIndex => (
                "workholding_remove",
                json!({ "setup": setup_id, "fixture_index": 999 }),
            ),
            WorkholdingFixtureFault::DuplicateFixtureId => (
                "workholding_add",
                json!({ "setup": setup_id, "kind": "vise", "id": existing_id, "name": "Dup Vise" }),
            ),
            WorkholdingFixtureFault::OutOfRangeReorderSlot => (
                "workholding_add",
                json!({ "setup": setup_id, "action": "reorder", "fixture": existing_id, "to_slot": 999 }),
            ),
            WorkholdingFixtureFault::BlankFixtureName => (
                "workholding_add",
                json!({ "setup": setup_id, "kind": "vise", "name": "   " }),
            ),
        };
        let (rejected, error_message) = match session.call_tool_ok(tool, args) {
            Ok(v) => (false, format!("unexpectedly succeeded: {v}")),
            Err(e) => (true, e.to_string()),
        };
        let _ = session.call_tool_ok("project_save", json!({}))?;
        let reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project: {e}")))?;
        let after = snapshot_setup_fixtures(&reloaded, setup_idx);
        *project = reloaded;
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

    fn p56_mcp_add_plate_clamp(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        fixture_idx: usize,
        bolt_diameter_mm: f64,
        strap_height_mm: f64,
    ) -> Result<WorkholdingPlacementCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let setup_id = project.setups[setup_idx].id.clone();
        let fixture_id = project.setups[setup_idx].fixtures[fixture_idx].id.clone();
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p56_clamp", project, None, Some(model_files))?;
        let resp = session.call_tool_ok(
            "workholding_add",
            json!({
                "setup": setup_id,
                "kind": "plate_clamp",
                "fixture": fixture_id,
                "grid": [0, 0],
                "snap": true,
                "bolt_diameter_mm": bolt_diameter_mm,
                "strap_height_mm": strap_height_mm,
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
        Ok(WorkholdingPlacementCommandOutcome::Done)
    }

    #[allow(clippy::too_many_arguments)]
    fn p56_mcp_move_plate_pin(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        fixture_idx: usize,
        pin_idx: usize,
        col: i32,
        row: i32,
    ) -> Result<WorkholdingPlacementCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let setup_id = project.setups[setup_idx].id.clone();
        let fixture_id = project.setups[setup_idx].fixtures[fixture_idx].id.clone();
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p56_mvpin", project, None, Some(model_files))?;
        let resp = session.call_tool_ok(
            "workholding_add",
            json!({
                "setup": setup_id,
                "action": "update_pin",
                "fixture": fixture_id,
                "pin_idx": pin_idx,
                "grid": [col, row],
                "snap": false,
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
        Ok(WorkholdingPlacementCommandOutcome::Done)
    }

    fn p56_mcp_remove_plate_hw(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        fixture_idx: usize,
        hardware_id: &str,
    ) -> Result<WorkholdingPlacementCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let setup_id = project.setups[setup_idx].id.clone();
        let fixture_id = project.setups[setup_idx].fixtures[fixture_idx].id.clone();
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p56_rmhw", project, None, Some(model_files))?;
        let resp = session.call_tool_ok(
            "workholding_remove",
            json!({
                "setup": setup_id,
                "fixture": fixture_id,
                "hardware_id": hardware_id,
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
        Ok(WorkholdingPlacementCommandOutcome::Done)
    }

    fn p56_mcp_run_wizard(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        wizard_kind: WorkholdingWizardKind,
    ) -> Result<WorkholdingPlacementCommandOutcome, StepError> {
        let before_doc = project.clone();
        let setup_id = project.setups[setup_idx].id.clone();
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p56_wiz", project, None, Some(model_files))?;
        let args = match wizard_kind {
            WorkholdingWizardKind::FlipJig => {
                json!({ "setup": setup_id, "wizard": "flip_jig" })
            }
            WorkholdingWizardKind::SoftJaw => {
                json!({ "setup": setup_id, "wizard": "soft_jaws", "create_machining_setup": true })
            }
            WorkholdingWizardKind::FixturePlate => {
                json!({ "setup": setup_id, "wizard": "fixture_plate" })
            }
        };
        let _ = session.call_tool_ok("workholding_wizard", args)?;
        let _ = session.call_tool_ok("project_save", json!({}))?;
        let reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project: {e}")))?;
        let created_op_ids = collect_new_op_ids(&before_doc, &reloaded);
        *project = reloaded;
        Ok(WorkholdingPlacementCommandOutcome::WizardApplied { created_op_ids })
    }

    fn p56_mcp_plate_fault(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        fixture_idx: usize,
        fault: PlateHardwareFault,
    ) -> Result<WorkholdingPlacementCommandOutcome, StepError> {
        let before = PlateHardwareSnapshot::from_project(project, setup_idx, fixture_idx);
        let setup_id = project.setups[setup_idx].id.clone();
        let fixture_id = project.setups[setup_idx].fixtures[fixture_idx].id.clone();
        let existing_pin_id = match &project.setups[setup_idx].fixtures[fixture_idx].kind {
            FixtureKind::FixturePlate { pins, .. } => pins
                .first()
                .map_or_else(|| "pin_1".to_string(), |p| p.id.clone()),
            _ => "pin_1".to_string(),
        };
        let (_dir, proj_path, mut session) = self.open_session_for_project(
            "bdd_mcp_p56_pl_hw_flt",
            project,
            None,
            Some(model_files),
        )?;
        let (tool, args) = match fault {
            PlateHardwareFault::OutOfBoundsPlateSlot => (
                "workholding_add",
                json!({ "setup": setup_id, "kind": "pin", "fixture": fixture_id, "grid": [99, 99], "snap": false }),
            ),
            PlateHardwareFault::WrongPlateHoleKind => (
                "workholding_add",
                json!({ "setup": setup_id, "kind": "pin", "fixture": fixture_id, "grid": [2, 0], "snap": false }),
            ),
            PlateHardwareFault::DuplicateHardwareId => (
                "workholding_add",
                json!({ "setup": setup_id, "kind": "pin", "fixture": fixture_id, "pin_id": existing_pin_id, "grid": [1, 0], "snap": false }),
            ),
            PlateHardwareFault::UnknownHardwareId => (
                "workholding_remove",
                json!({ "setup": setup_id, "fixture": fixture_id, "hardware_id": "nonexistent_plate_hw_999" }),
            ),
        };
        let (rejected, error_message) = match session.call_tool_ok(tool, args) {
            Ok(v) => (false, format!("unexpectedly succeeded: {v}")),
            Err(e) => (true, e.to_string()),
        };
        let _ = session.call_tool_ok("project_save", json!({}))?;
        let reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project: {e}")))?;
        let after = PlateHardwareSnapshot::from_project(&reloaded, setup_idx, fixture_idx);
        *project = reloaded;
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

    fn p56_mcp_mirrored_part_pose(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        model_id: &str,
        shift_x_mm: f64,
        shift_y_mm: f64,
    ) -> Result<WorkholdingPlacementCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let setup_id = project.setups[setup_idx].id.clone();
        let (_dir, proj_path, mut session) = self.open_session_for_project(
            "bdd_mcp_p56_part_pose",
            project,
            None,
            Some(model_files),
        )?;
        let resp = session.call_tool_ok(
            "setup_set_part_pose",
            json!({
                "setup": setup_id,
                "part": model_id,
                "mirror_x": true,
                "translate_mm": [shift_x_mm, shift_y_mm, 0.0],
                "included": true,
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
        Ok(WorkholdingPlacementCommandOutcome::MirroredPartPlaced {
            posed_aabb_min_mm: parse_vec3_json(&resp, "posed_aabb_min_mm"),
            posed_aabb_max_mm: parse_vec3_json(&resp, "posed_aabb_max_mm"),
        })
    }

    fn p56_mcp_model_pose(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        pose_x_mm: f64,
        pose_y_mm: f64,
    ) -> Result<WorkholdingPlacementCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let setup_id = project.setups[setup_idx].id.clone();
        let (_dir, proj_path, mut session) = self.open_session_for_project(
            "bdd_mcp_p56_mod_pose",
            project,
            None,
            Some(model_files),
        )?;
        let resp = session.call_tool_ok(
            "setup_set_model_pose",
            json!({
                "setup": setup_id,
                "translate_mm": [pose_x_mm, pose_y_mm, 0.0],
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
        Ok(WorkholdingPlacementCommandOutcome::Done)
    }

    fn p56_mcp_arrange_parts(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        gap_mm: f64,
        max_row_width_mm: f64,
    ) -> Result<WorkholdingPlacementCommandOutcome, StepError> {
        let setup_id = project.setups[setup_idx].id.clone();
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p56_arr", project, None, Some(model_files))?;
        let _ = session.call_tool_ok(
            "setup_arrange_parts",
            json!({
                "setup": setup_id,
                "mode": "grid_xy",
                "gap_mm": gap_mm,
                "max_row_width_mm": max_row_width_mm,
                "ground_z": "zero",
            }),
        )?;
        let _ = session.call_tool_ok("project_save", json!({}))?;
        *project = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project: {e}")))?;
        Ok(WorkholdingPlacementCommandOutcome::Done)
    }

    fn p56_mcp_align_parts(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
    ) -> Result<WorkholdingPlacementCommandOutcome, StepError> {
        let setup_id = project.setups[setup_idx].id.clone();
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p56_align", project, None, Some(model_files))?;
        let _ = session.call_tool_ok(
            "setup_align_parts",
            json!({
                "setup": setup_id,
                "align": "center_y",
            }),
        )?;
        let _ = session.call_tool_ok("project_save", json!({}))?;
        *project = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project: {e}")))?;
        Ok(WorkholdingPlacementCommandOutcome::Done)
    }

    fn p56_mcp_mirror_xy(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        model_id: &str,
        mirror_gap_mm: f64,
    ) -> Result<WorkholdingPlacementCommandOutcome, StepError> {
        let setup_id = project.setups[setup_idx].id.clone();
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p56_mxy", project, None, Some(model_files))?;
        let _ = session.call_tool_ok(
            "setup_pattern_parts",
            json!({
                "setup": setup_id,
                "action": "apply",
                "mode": "mirror_xy",
                "source_part": model_id,
                "offset_mm": -0.5 * mirror_gap_mm,
                "keep_original": true,
            }),
        )?;
        let _ = session.call_tool_ok("project_save", json!({}))?;
        *project = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project: {e}")))?;
        Ok(WorkholdingPlacementCommandOutcome::Done)
    }

    fn p56_mcp_clear_patterns(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
    ) -> Result<WorkholdingPlacementCommandOutcome, StepError> {
        let setup_id = project.setups[setup_idx].id.clone();
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p56_clr", project, None, Some(model_files))?;
        let _ = session.call_tool_ok(
            "setup_pattern_parts",
            json!({
                "setup": setup_id,
                "action": "clear",
                "clear_sheet_nest": true,
            }),
        )?;
        let _ = session.call_tool_ok("project_save", json!({}))?;
        *project = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project: {e}")))?;
        Ok(WorkholdingPlacementCommandOutcome::Done)
    }

    #[allow(clippy::too_many_arguments)]
    fn p56_mcp_nest_sheet(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        model_id: &str,
        copy_count: u32,
        gap_mm: f64,
        sheet_width_mm: f64,
        sheet_height_mm: f64,
    ) -> Result<WorkholdingPlacementCommandOutcome, StepError> {
        let setup_id = project.setups[setup_idx].id.clone();
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p56_nest", project, None, Some(model_files))?;
        let _ = session.call_tool_ok(
            "setup_nest_sheet",
            json!({
                "setup": setup_id,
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
        let _ = session.call_tool_ok("project_save", json!({}))?;
        *project = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project: {e}")))?;
        Ok(WorkholdingPlacementCommandOutcome::Done)
    }

    fn p56_mcp_placement_fault(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        model_id: &str,
        fault: PlacementFault,
    ) -> Result<WorkholdingPlacementCommandOutcome, StepError> {
        let before = snapshot_setup_placements(project, setup_idx);
        let setup_id = project.setups[setup_idx].id.clone();
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p56_pl_flt", project, None, Some(model_files))?;
        let (tool, args) = match fault {
            PlacementFault::NonFinitePartPose => (
                "setup_set_part_pose",
                json!({ "setup": setup_id, "part": model_id, "translate_mm": ["NaN", 0.0, 0.0] }),
            ),
            PlacementFault::NegativeArrangeSpacing => (
                "setup_arrange_parts",
                json!({ "setup": setup_id, "mode": "grid_xy", "gap_mm": -5.0, "max_row_width_mm": 200.0 }),
            ),
            PlacementFault::UnknownPatternId => (
                "setup_pattern_parts",
                json!({ "setup": setup_id, "action": "remove", "pattern_id": "nonexistent_pattern_999" }),
            ),
            PlacementFault::OversizedSheetNestPart => (
                "setup_nest_sheet",
                json!({
                    "setup": setup_id,
                    "sheet_width_mm": 10.0,
                    "sheet_height_mm": 10.0,
                    "border_margin_mm": 2.0,
                    "part_spacing_mm": 2.0,
                    "quantities": [{ "part": model_id, "quantity": 1 }],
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
        let after = snapshot_setup_placements(&reloaded, setup_idx);
        *project = reloaded;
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
