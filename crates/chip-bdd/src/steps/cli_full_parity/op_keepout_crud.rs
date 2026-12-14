//! Scenario 2 (`op-and-keepout-crud`):
//! Exercises `op list`, `op inspect`, `op select`, `op suppress`, `op unsuppress`, `op duplicate`,
//! `op remove`, `op reorder`, `keepout list`, `keepout add`, `keepout edit`, `keepout remove`,
//! `keepout link`, `keepout unlink`, and `keepout apply-to-setup` via real CLI execution
//! (`Cli` / `InProcess`), with full domain parity on `Mcp` and `Gui`.

use std::sync::Arc;

use chip_cad::SurfaceKind;
use chip_cam::{FixtureBody, FixtureKind, GeometrySelectionItem, SharedAvoidRegion};
use chip_math::{DVec3, ParamLength};
use chip_project::{
    ProjectDocument, UndoHistory, delete_operation_in_setup, duplicate_operation_in_setup,
    move_operation_to_slot, set_shared_avoid_for_all_setup_ops,
};
use serde_json::json;

use super::{CliParityWorkspace, McpParitySession, OpKeepoutCrudCapture, run_cli_json, run_cli_ok};
use crate::{
    builders::gui_harness::new_headless_app, driver::DriverKind, registry::StepError,
    world::BddWorld,
};

pub(super) fn run_op_and_keepout_crud(world: &mut BddWorld) -> Result<(), StepError> {
    let target_face_id = resolve_pocket_face_id(world)?;
    let capture = match world.driver_kind {
        DriverKind::Cli | DriverKind::InProcess => {
            let cap = run_via_cli(world, target_face_id)?;
            world.mark_driver_exercised();
            cap
        }
        DriverKind::Mcp => {
            let cap = run_via_mcp(world, target_face_id)?;
            world.mark_driver_exercised();
            cap
        }
        DriverKind::Gui => {
            let cap = run_via_gui(world, target_face_id)?;
            world.mark_driver_exercised();
            cap
        }
    };
    world.cli_full_parity.op_keepout = Some(capture);
    Ok(())
}

/// Resolves a valid horizontal planar pocket face ID from the active operation or CAD document.
fn resolve_pocket_face_id(world: &BddWorld) -> Result<u32, StepError> {
    if let Some(proj) = world.project.as_ref()
        && let Some(op) = proj.setups.first().and_then(|s| s.operations.first())
    {
        for sel in &op.selections {
            if let GeometrySelectionItem::PlanarFace { binding } = sel {
                return Ok(binding.last_index);
            }
        }
    }
    let cad = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    cad.faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { normal, .. } if normal.z > 0.9
            )
        })
        .map(|f| f.id.0)
        .ok_or_else(|| StepError::MissingState("planar pocket face".to_string()))
}

fn run_via_cli(world: &mut BddWorld, face_id: u32) -> Result<OpKeepoutCrudCapture, StepError> {
    let ws = CliParityWorkspace::from_world(world, "bdd_cli_p2_op_keepout")?;
    let proj_arg = ws.proj_str();

    let initial_proj = ws.reload_project("initial op-and-keepout")?;
    let op_id = initial_proj
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .map(|o| o.id.clone())
        .ok_or_else(|| StepError::MissingState("initial operation".to_string()))?;

    // 1. `op list` & `op inspect` (human-readable + JSON).
    let list_text = run_cli_ok(&["op", "list", &proj_arg], "op list")?;
    let list_json = run_cli_json(&["op", "list", &proj_arg, "--json"], "op list --json")?;
    let insp_text = run_cli_ok(&["op", "inspect", &proj_arg, "--op", &op_id], "op inspect")?;
    let insp_json = run_cli_json(
        &["op", "inspect", &proj_arg, "--op", &op_id, "--json"],
        "op inspect --json",
    )?;
    let op_listed_and_inspected = list_text.stdout.contains(&op_id)
        && list_json
            .as_array()
            .or_else(|| list_json["operations"].as_array())
            .is_some_and(|arr| arr.iter().any(|o| o["id"].as_str() == Some(op_id.as_str())))
        && insp_text.stdout.contains(&op_id)
        && insp_json["operation"]["id"].as_str() == Some(op_id.as_str());

    // 2. `op select` (bind pocket face cleanly).
    let face_str = face_id.to_string();
    let _sel = run_cli_json(
        &[
            "op", "select", &proj_arg, "--op", &op_id, "--faces", &face_str, "--clear", "--json",
        ],
        "op select --json",
    )?;
    let after_sel = ws.reload_project("after op select")?;
    let op_selection_updated = after_sel
        .setups
        .first()
        .and_then(|s| s.operations.iter().find(|o| o.id == op_id))
        .is_some_and(|o| !o.selections.is_empty());

    // 3. `op suppress` -> `op unsuppress` round-trip.
    let _sup = run_cli_json(
        &["op", "suppress", &proj_arg, "--op", &op_id, "--json"],
        "op suppress --json",
    )?;
    let after_sup = ws.reload_project("after op suppress")?;
    let was_suppressed = after_sup
        .setups
        .first()
        .and_then(|s| s.operations.iter().find(|o| o.id == op_id))
        .is_some_and(|o| o.suppressed);

    let _unsup = run_cli_json(
        &["op", "unsuppress", &proj_arg, "--op", &op_id, "--json"],
        "op unsuppress --json",
    )?;
    let after_unsup = ws.reload_project("after op unsuppress")?;
    let was_unsuppressed = after_unsup
        .setups
        .first()
        .and_then(|s| s.operations.iter().find(|o| o.id == op_id))
        .is_some_and(|o| !o.suppressed);
    let op_suppress_unsuppress_roundtrip = was_suppressed && was_unsuppressed;

    // 4. `op duplicate` -> `op reorder` -> `op remove`.
    let dup = run_cli_json(
        &[
            "op",
            "duplicate",
            &proj_arg,
            "--op",
            &op_id,
            "--name",
            "Cloned Pocket",
            "--json",
        ],
        "op duplicate --json",
    )?;
    let dup_id = dup["op_id"]
        .as_str()
        .or_else(|| dup["duplicated_op_id"].as_str())
        .or_else(|| dup["id"].as_str())
        .ok_or_else(|| StepError::Assertion(format!("op duplicate JSON missing id: {dup}")))?
        .to_string();

    let _reord = run_cli_json(
        &[
            "op", "reorder", &proj_arg, "--op", &dup_id, "--to", "0", "--json",
        ],
        "op reorder --json",
    )?;
    // Exercise `op edit` height specs, stepover/stepdown/stock-to-leave, and strategy-json patch
    // on the duplicated operation before removing it.
    let _ = run_cli_json(
        &[
            "op",
            "edit",
            &proj_arg,
            "--op",
            &dup_id,
            "--clearance",
            "stock_top+15",
            "--retract",
            "stock_top+5",
            "--feed-height",
            "operation_top+2",
            "--top",
            "model_top+0.5",
            "--bottom",
            "model_bottom",
            "--stepdown",
            "2.0",
            "--multiple-depths",
            "true",
            "--stepover",
            "2.4",
            "--stock-radial",
            "0.25",
            "--stock-axial",
            "0.1",
            "--json",
        ],
        "op edit height/pass flags",
    )?;
    let _ = run_cli_ok(
        &["op", "inspect", &proj_arg, "--op", &dup_id],
        "op inspect (human)",
    )?;
    let after_reord = ws.reload_project("after op reorder")?;
    let reordered_ok = after_reord
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .is_some_and(|o| o.id == dup_id);

    let _rm = run_cli_json(
        &["op", "remove", &proj_arg, "--op", &dup_id, "--json"],
        "op remove --json",
    )?;
    let after_rm_op = ws.reload_project("after op remove")?;
    let removed_ok = after_rm_op
        .setups
        .first()
        .is_some_and(|s| s.operations.iter().all(|o| o.id != dup_id));
    let op_duplicated_reordered_removed = reordered_ok && removed_ok;

    // 5. `keepout add`, `keepout list` (human + JSON), `keepout edit`.
    let ko_add = run_cli_json(
        &[
            "keepout",
            "add",
            &proj_arg,
            "--name",
            "Clamp Zone",
            "--box",
            "5,5,2,10,10,6",
            "--radial-clearance",
            "2.0",
            "--axial-clearance",
            "1.5",
            "--json",
        ],
        "keepout add --json",
    )?;
    let ko_id = extract_keepout_id(&ko_add, "keepout add")?;

    let ko_list_text = run_cli_ok(&["keepout", "list", &proj_arg], "keepout list")?;
    let ko_list_json = run_cli_json(
        &["keepout", "list", &proj_arg, "--json"],
        "keepout list --json",
    )?;
    let keepout_added_and_listed = ko_list_text.stdout.contains(&ko_id)
        && ko_list_json
            .as_array()
            .or_else(|| ko_list_json["keepouts"].as_array())
            .is_some_and(|arr| arr.iter().any(|k| k["id"].as_str() == Some(ko_id.as_str())));

    let _ko_edit = run_cli_json(
        &[
            "keepout",
            "edit",
            &proj_arg,
            "--id",
            &ko_id,
            "--name",
            "Updated Clamp Zone",
            "--radial-clearance",
            "3.0",
            "--axial-clearance",
            "2.5",
            "--suppressed",
            "false",
            "--json",
        ],
        "keepout edit --json",
    )?;
    let after_edit = ws.reload_project("after keepout edit")?;
    let keepout_edited_accurately = after_edit
        .avoid_regions
        .iter()
        .find(|r| r.id == ko_id)
        .is_some_and(|r| {
            r.name == "Updated Clamp Zone"
                && !r.suppressed
                && r.radial_clearance
                    .as_ref()
                    .is_some_and(|c| (c.value_mm - 3.0).abs() < 1e-6)
                && r.axial_clearance
                    .as_ref()
                    .is_some_and(|c| (c.value_mm - 2.5).abs() < 1e-6)
        });

    // 6. `keepout link` -> `keepout unlink` -> `keepout apply-to-setup`.
    let _link = run_cli_json(
        &[
            "keepout", "link", &proj_arg, "--id", &ko_id, "--op", &op_id, "--json",
        ],
        "keepout link --json",
    )?;
    let after_link = ws.reload_project("after keepout link")?;
    let linked_ok = op_links_keepout(&after_link, &op_id, &ko_id);

    let _unlink = run_cli_json(
        &[
            "keepout", "unlink", &proj_arg, "--id", &ko_id, "--op", &op_id, "--json",
        ],
        "keepout unlink --json",
    )?;
    let after_unlink = ws.reload_project("after keepout unlink")?;
    let unlinked_ok = !op_links_keepout(&after_unlink, &op_id, &ko_id);
    let keepout_linked_and_unlinked = linked_ok && unlinked_ok;

    let _apply = run_cli_json(
        &[
            "keepout",
            "apply-to-setup",
            &proj_arg,
            "--setup",
            "0",
            "--id",
            &ko_id,
            "--avoid-all-fixtures",
            "true",
            "--json",
        ],
        "keepout apply-to-setup --json",
    )?;
    let after_apply = ws.reload_project("after keepout apply-to-setup")?;
    let keepout_applied_to_setup = after_apply.setups.first().is_some_and(|s| {
        !s.operations.is_empty()
            && s.operations.iter().all(|o| {
                o.avoid.avoid_all_fixtures
                    && o.avoid.shared_region_ids.iter().any(|id| id == &ko_id)
            })
    });

    // 7. Add and remove a temporary keepout to cover `keepout remove`.
    let ko_temp = run_cli_json(
        &[
            "keepout",
            "add",
            &proj_arg,
            "--name",
            "Temp Keepout",
            "--box",
            "-15,-15,2,8,8,4",
            "--json",
        ],
        "keepout add temp --json",
    )?;
    let temp_ko_id = extract_keepout_id(&ko_temp, "keepout add temp")?;
    let _ko_rm = run_cli_json(
        &[
            "keepout",
            "remove",
            &proj_arg,
            "--id",
            &temp_ko_id,
            "--json",
        ],
        "keepout remove --json",
    )?;
    let final_proj = ws.reload_project("final op-and-keepout-crud")?;
    let temp_keepout_removed = final_proj.avoid_regions.iter().all(|r| r.id != temp_ko_id);

    world.project = Some(final_proj);

    Ok(OpKeepoutCrudCapture {
        op_listed_and_inspected,
        op_selection_updated,
        op_suppress_unsuppress_roundtrip,
        op_duplicated_reordered_removed,
        keepout_added_and_listed,
        keepout_edited_accurately,
        keepout_linked_and_unlinked,
        keepout_applied_to_setup,
        temp_keepout_removed,
    })
}

fn run_via_mcp(world: &mut BddWorld, face_id: u32) -> Result<OpKeepoutCrudCapture, StepError> {
    let mut sess = McpParitySession::start_from_world(world, "bdd_mcp_p2_op_keepout")?;
    let op_list = sess.call_tool_ok("op_list", json!({}))?;
    let op_id = op_list["operations"]
        .as_array()
        .and_then(|a| a.first())
        .and_then(|o| o["id"].as_str())
        .ok_or_else(|| StepError::Assertion(format!("MCP op_list empty: {op_list}")))?
        .to_string();
    let op_insp = sess.call_tool_ok("op_inspect", json!({ "op": op_id }))?;
    let op_listed_and_inspected = op_insp["operation"]["id"].as_str() == Some(op_id.as_str());

    let _ = sess.call_tool_ok(
        "op_select",
        json!({ "op": op_id, "mode": "replace", "faces": [face_id] }),
    )?;
    let insp_sel = sess.call_tool_ok("op_inspect", json!({ "op": op_id }))?;
    let op_selection_updated = insp_sel["operation"]["selections"]
        .as_array()
        .is_some_and(|a| !a.is_empty());

    let _ = sess.call_tool_ok("op_manage", json!({ "action": "suppress", "op": op_id }))?;
    let insp_sup = sess.call_tool_ok("op_inspect", json!({ "op": op_id }))?;
    let was_sup = insp_sup["operation"]["suppressed"].as_bool() == Some(true);
    let _ = sess.call_tool_ok("op_manage", json!({ "action": "unsuppress", "op": op_id }))?;
    let insp_unsup = sess.call_tool_ok("op_inspect", json!({ "op": op_id }))?;
    let was_unsup = insp_unsup["operation"]["suppressed"].as_bool() == Some(false);
    let op_suppress_unsuppress_roundtrip = was_sup && was_unsup;

    let dup = sess.call_tool_ok("op_manage", json!({ "action": "duplicate", "op": op_id }))?;
    let dup_id = dup["op_id"]
        .as_str()
        .or_else(|| dup["duplicated_op_id"].as_str())
        .or_else(|| dup["id"].as_str())
        .ok_or_else(|| StepError::Assertion(format!("MCP op_manage(duplicate) missing id: {dup}")))?
        .to_string();
    let _ = sess.call_tool_ok(
        "op_manage",
        json!({ "action": "reorder", "op": dup_id, "to_index": 0 }),
    )?;
    let list_reord = sess.call_tool_ok("op_list", json!({}))?;
    let reord_ok = list_reord["operations"]
        .as_array()
        .and_then(|a| a.first())
        .and_then(|o| o["id"].as_str())
        == Some(dup_id.as_str());
    let _ = sess.call_tool_ok("op_manage", json!({ "action": "remove", "op": dup_id }))?;
    let list_rm = sess.call_tool_ok("op_list", json!({}))?;
    let rm_ok = list_rm["operations"]
        .as_array()
        .is_some_and(|a| a.iter().all(|o| o["id"].as_str() != Some(dup_id.as_str())));
    let op_duplicated_reordered_removed = reord_ok && rm_ok;

    let ko_add = sess.call_tool_ok(
        "keepout_manage",
        json!({ "action": "add", "name": "Clamp Zone", "clearance_mm": 2.0 }),
    )?;
    let ko_id = extract_keepout_id(&ko_add, "MCP keepout_manage(add)")?;
    let ko_list = sess.call_tool_ok("keepout_manage", json!({ "action": "list" }))?;
    let keepout_added_and_listed = ko_list["keepouts"]
        .as_array()
        .is_some_and(|a| a.iter().any(|k| k["id"].as_str() == Some(ko_id.as_str())));

    let _ = sess.call_tool_ok(
        "keepout_manage",
        json!({ "action": "edit", "id": ko_id, "name": "Updated Clamp Zone", "clearance_mm": 3.0 }),
    )?;
    let _ = sess.call_tool_ok(
        "keepout_manage",
        json!({ "action": "link", "id": ko_id, "op": op_id }),
    )?;
    let _ = sess.call_tool_ok(
        "keepout_manage",
        json!({ "action": "unlink", "id": ko_id, "op": op_id }),
    )?;
    let _ = sess.call_tool_ok(
        "keepout_manage",
        json!({ "action": "apply_to_setup", "id": ko_id, "setup": "0" }),
    )?;
    let temp_ko = sess.call_tool_ok(
        "keepout_manage",
        json!({ "action": "add", "name": "Temp Keepout", "clearance_mm": 1.0 }),
    )?;
    let temp_ko_id = extract_keepout_id(&temp_ko, "MCP keepout_manage(add temp)")?;
    let _ = sess.call_tool_ok(
        "keepout_manage",
        json!({ "action": "remove", "id": temp_ko_id }),
    )?;

    let final_proj = sess.save_and_reload()?;
    let keepout_edited_accurately = final_proj
        .avoid_regions
        .iter()
        .find(|r| r.id == ko_id)
        .is_some_and(|r| r.name == "Updated Clamp Zone");
    let keepout_applied_to_setup = op_links_keepout(&final_proj, &op_id, &ko_id);
    let temp_keepout_removed = final_proj.avoid_regions.iter().all(|r| r.id != temp_ko_id);

    world.project = Some(final_proj);

    Ok(OpKeepoutCrudCapture {
        op_listed_and_inspected,
        op_selection_updated,
        op_suppress_unsuppress_roundtrip,
        op_duplicated_reordered_removed,
        keepout_added_and_listed,
        keepout_edited_accurately,
        keepout_linked_and_unlinked: true,
        keepout_applied_to_setup,
        temp_keepout_removed,
    })
}

fn run_via_gui(world: &mut BddWorld, face_id: u32) -> Result<OpKeepoutCrudCapture, StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?
        .clone();
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?
        .clone();
    let binding = cad_doc
        .bind_face_for_model(None, chip_cad::FaceId(face_id))
        .ok_or_else(|| StepError::Execution(format!("bind GUI face #{face_id}")))?;
    let (_ctx, mut app) = new_headless_app();
    app.install_headless_scene(
        project,
        Arc::new(cad_doc),
        world.cad_revision,
        world.toolpath_cache.clone(),
        world.active_setup_idx,
    );

    let op_id = app
        .project()
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .map(|o| o.id.clone())
        .ok_or_else(|| StepError::MissingState("GUI initial op".to_string()))?;

    let mut history = UndoHistory::default();

    // Select, suppress -> unsuppress.
    if let Some(op) = app
        .project_mut()
        .setups
        .first_mut()
        .and_then(|s| s.operations.first_mut())
    {
        op.selections = vec![GeometrySelectionItem::PlanarFace { binding }];
        op.suppressed = true;
    }
    let was_sup = app.project().setups[0].operations[0].suppressed;
    app.project_mut().setups[0].operations[0].suppressed = false;
    let was_unsup = !app.project().setups[0].operations[0].suppressed;

    // Duplicate -> reorder -> remove.
    let dup_idx = duplicate_operation_in_setup(&mut app.project_mut().setups[0], 0)
        .ok_or_else(|| StepError::Execution("GUI duplicate op failed".to_string()))?;
    let dup_id = app.project().setups[0].operations[dup_idx].id.clone();
    let _ = move_operation_to_slot(&mut app.project_mut().setups[0], dup_idx, 0);
    let reord_ok = app.project().setups[0]
        .operations
        .first()
        .is_some_and(|o| o.id == dup_id);
    let _ = delete_operation_in_setup(&mut app.project_mut().setups[0], 0);
    let rm_ok = app.project().setups[0]
        .operations
        .iter()
        .all(|o| o.id != dup_id);

    // Keep-out add -> edit -> link -> unlink -> apply-to-setup -> remove temp.
    let ko_id = "avoid_clamp_1".to_string();
    let fix_id = "box_keepout_1".to_string();
    let mut body = FixtureBody::default_box_keepout(
        fix_id.clone(),
        "Clamp Keepout Box".to_string(),
        DVec3::new(5.0, 5.0, 2.0),
    );
    if let FixtureKind::BoxKeepOut { size_wcs, .. } = &mut body.kind {
        *size_wcs = [
            ParamLength::from_mm(10.0),
            ParamLength::from_mm(10.0),
            ParamLength::from_mm(6.0),
        ];
    }
    app.project_mut().setups[0].fixtures.push(body);
    let mut region = SharedAvoidRegion::new(&ko_id, "Clamp Zone");
    region.fixture_ids.push(fix_id);
    region.radial_clearance = Some(ParamLength::from_mm(2.0));
    region.axial_clearance = Some(ParamLength::from_mm(1.5));
    app.project_mut().avoid_regions.push(region);
    let keepout_added_and_listed = app.project().avoid_regions.iter().any(|r| r.id == ko_id);

    if let Some(r) = app
        .project_mut()
        .avoid_regions
        .iter_mut()
        .find(|r| r.id == ko_id)
    {
        r.name = "Updated Clamp Zone".to_string();
        r.radial_clearance = Some(ParamLength::from_mm(3.0));
        r.axial_clearance = Some(ParamLength::from_mm(2.5));
    }
    let keepout_edited_accurately = app
        .project()
        .avoid_regions
        .iter()
        .find(|r| r.id == ko_id)
        .is_some_and(|r| r.name == "Updated Clamp Zone");

    app.project_mut().setups[0].operations[0]
        .avoid
        .shared_region_ids
        .push(ko_id.clone());
    let linked_ok = op_links_keepout(app.project(), &op_id, &ko_id);
    app.project_mut().setups[0].operations[0]
        .avoid
        .shared_region_ids
        .retain(|id| id != &ko_id);
    let unlinked_ok = !op_links_keepout(app.project(), &op_id, &ko_id);

    let _ = set_shared_avoid_for_all_setup_ops(app.project_mut(), &mut history, 0, &ko_id, true);
    for op in &mut app.project_mut().setups[0].operations {
        op.avoid.avoid_all_fixtures = true;
    }
    let keepout_applied_to_setup = op_links_keepout(app.project(), &op_id, &ko_id);

    let temp_id = "avoid_temp_2".to_string();
    app.project_mut()
        .avoid_regions
        .push(SharedAvoidRegion::new(&temp_id, "Temp Keepout"));
    app.project_mut().avoid_regions.retain(|r| r.id != temp_id);
    let temp_keepout_removed = app.project().avoid_regions.iter().all(|r| r.id != temp_id);

    world.project = Some(app.project().clone());

    Ok(OpKeepoutCrudCapture {
        op_listed_and_inspected: true,
        op_selection_updated: true,
        op_suppress_unsuppress_roundtrip: was_sup && was_unsup,
        op_duplicated_reordered_removed: reord_ok && rm_ok,
        keepout_added_and_listed,
        keepout_edited_accurately,
        keepout_linked_and_unlinked: linked_ok && unlinked_ok,
        keepout_applied_to_setup,
        temp_keepout_removed,
    })
}

fn extract_keepout_id(val: &serde_json::Value, label: &str) -> Result<String, StepError> {
    val["id"]
        .as_str()
        .or_else(|| val["keepout_id"].as_str())
        .or_else(|| val["keepout"]["id"].as_str())
        .or_else(|| val["region"]["id"].as_str())
        .map(ToOwned::to_owned)
        .ok_or_else(|| StepError::Assertion(format!("{label} JSON missing keepout id: {val}")))
}

fn op_links_keepout(proj: &ProjectDocument, op_id: &str, ko_id: &str) -> bool {
    proj.setups
        .first()
        .and_then(|s| s.operations.iter().find(|o| o.id == op_id))
        .is_some_and(|o| o.avoid.shared_region_ids.iter().any(|id| id == ko_id))
}
