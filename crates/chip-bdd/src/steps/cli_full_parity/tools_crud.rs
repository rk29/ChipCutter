//! Scenario 3 (`tools-full-crud`):
//! Exercises `tools inspect`, `tools edit`, `tools duplicate`, `tools remove` (in-use refusal AND
//! `--force` override), `tools prune-unused`, `tools sync-from-machine`, `tools preset add`,
//! `tools add-preset`, `tools preset delete`, and `tools materials` via real CLI execution
//! (`Cli` / `InProcess`), with GUI parity on `Gui` and clean `NotApplicableToDriver` on `Mcp`
//! (whose `tools_manage` lacks CLI `--force` removal and preset deletion).

use std::sync::Arc;

use chip_machines::resolve_machine_definition_cli_override;
use chip_tools::{
    ToolId, builtin_workpiece_material_by_id, builtin_workpiece_materials,
    derive_preset_for_material,
};

use super::{
    CliParityWorkspace, ToolsFullCrudCapture, not_applicable_cli_only, run_cli, run_cli_json,
    run_cli_ok,
};
use crate::{
    builders::gui_harness::new_headless_app, driver::DriverKind, registry::StepError,
    world::BddWorld,
};

const SYNC_MACHINE_ID: &str = "carvera-air";

pub(super) fn run_tools_full_crud(world: &mut BddWorld) -> Result<(), StepError> {
    let capture = match world.driver_kind {
        DriverKind::Cli | DriverKind::InProcess => {
            let cap = run_via_cli(world)?;
            world.mark_driver_exercised();
            cap
        }
        DriverKind::Gui => {
            let cap = run_via_gui(world)?;
            world.mark_driver_exercised();
            cap
        }
        DriverKind::Mcp => {
            return Err(not_applicable_cli_only(
                world.driver_kind,
                "CLI-only `tools remove --force` and `tools preset delete` workflow",
            ));
        }
    };
    world.cli_full_parity.tools_crud = Some(capture);
    Ok(())
}

fn run_via_cli(world: &mut BddWorld) -> Result<ToolsFullCrudCapture, StepError> {
    let ws = CliParityWorkspace::from_world(world, "bdd_cli_p3_tools_crud")?;
    let proj_arg = ws.proj_str();
    let cfg_arg = ws.cfg_dir.to_string_lossy().into_owned();

    let initial_proj = ws.reload_project("initial tools-full-crud")?;
    let in_use_tool_id = initial_proj
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .and_then(|o| o.tool_id.as_ref())
        .map(|tid| tid.0.clone())
        .ok_or_else(|| StepError::MissingState("in-use facing operation tool_id".to_string()))?;

    // 1. `tools materials` (human-readable + JSON).
    let mats_text = run_cli_ok(&["tools", "materials"], "tools materials")?;
    let mats_json = run_cli_json(&["tools", "materials", "--json"], "tools materials --json")?;
    let materials_listed_count = mats_json
        .as_array()
        .or_else(|| mats_json["materials"].as_array())
        .map_or(0, Vec::len);
    if !mats_text.stdout.contains("aluminum-6061-t6") {
        return Err(StepError::Assertion(format!(
            "`tools materials` text output missing aluminum-6061-t6:\n{}",
            mats_text.stdout
        )));
    }

    // 2. `tools list` (human-readable + JSON) & `tools inspect` (human-readable + JSON).
    let _ = run_cli_ok(&["tools", "list", "--project", &proj_arg], "tools list")?;
    let _ = run_cli_json(
        &["tools", "list", "--project", &proj_arg, "--json"],
        "tools list --json",
    )?;
    let insp_text = run_cli_ok(
        &["tools", "inspect", &in_use_tool_id, "--project", &proj_arg],
        "tools inspect",
    )?;
    let insp_json = run_cli_json(
        &[
            "tools",
            "inspect",
            &in_use_tool_id,
            "--project",
            &proj_arg,
            "--json",
        ],
        "tools inspect --json",
    )?;
    let tool_inspected = insp_text.stdout.contains(&in_use_tool_id)
        && insp_json["id"].as_str() == Some(in_use_tool_id.as_str());

    // 3. `tools edit`.
    let _edit = run_cli_json(
        &[
            "tools",
            "edit",
            &in_use_tool_id,
            "--project",
            &proj_arg,
            "--name",
            "Edited Facing Flat Mill",
            "--stickout",
            "28.0",
            "--coolant",
            "flood",
            "--json",
        ],
        "tools edit --json",
    )?;
    let after_edit = ws.reload_project("after tools edit")?;
    let tool_edited = after_edit
        .tools
        .iter()
        .find(|t| t.id.0 == in_use_tool_id)
        .is_some_and(|t| {
            t.name == "Edited Facing Flat Mill" && (t.stickout_length_mm - 28.0).abs() < 1e-6
        });

    // 4. `tools duplicate`.
    let dup_json = run_cli_json(
        &[
            "tools",
            "duplicate",
            &in_use_tool_id,
            "--project",
            &proj_arg,
            "--name",
            "Duplicated Spare Mill",
            "--json",
        ],
        "tools duplicate --json",
    )?;
    let dup_id = dup_json["tool"]["id"]
        .as_str()
        .or_else(|| dup_json["duplicated_tool_id"].as_str())
        .or_else(|| dup_json["id"].as_str())
        .ok_or_else(|| {
            StepError::Assertion(format!("tools duplicate JSON missing id: {dup_json}"))
        })?
        .to_string();
    let after_dup = ws.reload_project("after tools duplicate")?;
    let tool_duplicated = after_dup.tools.iter().any(|t| t.id.0 == dup_id);

    // 5. `tools preset add`, `tools preset delete`, and `tools add-preset`.
    let _p_add = run_cli_json(
        &[
            "tools",
            "preset",
            "add",
            "--project",
            &proj_arg,
            "--tool",
            &dup_id,
            "--id",
            "cli_alu_preset",
            "--name",
            "Alu 6061 Derive",
            "--material-id",
            "aluminum-6061-t6",
            "--derive",
            "--json",
        ],
        "tools preset add --json",
    )?;
    let after_p_add = ws.reload_project("after tools preset add")?;
    let preset_present_after_add = after_p_add
        .tools
        .iter()
        .find(|t| t.id.0 == dup_id)
        .is_some_and(|t| t.presets.iter().any(|p| p.id == "cli_alu_preset"));

    let _p_del = run_cli_json(
        &[
            "tools",
            "preset",
            "delete",
            "--project",
            &proj_arg,
            "--tool",
            &dup_id,
            "--preset",
            "cli_alu_preset",
            "--json",
        ],
        "tools preset delete --json",
    )?;
    let after_p_del = ws.reload_project("after tools preset delete")?;
    let preset_absent_after_del = after_p_del
        .tools
        .iter()
        .find(|t| t.id.0 == dup_id)
        .is_some_and(|t| t.presets.iter().all(|p| p.id != "cli_alu_preset"));

    // Also exercise shorthand `tools add-preset` + delete.
    let _alias_add = run_cli_ok(
        &[
            "tools",
            "add-preset",
            "--project",
            &proj_arg,
            "--tool",
            &dup_id,
            "--id",
            "cli_brass_preset",
            "--material-id",
            "brass-c360",
            "--derive",
        ],
        "tools add-preset",
    )?;
    let _alias_del = run_cli_ok(
        &[
            "tools",
            "preset",
            "delete",
            "--project",
            &proj_arg,
            "--tool",
            &dup_id,
            "--preset",
            "cli_brass_preset",
        ],
        "tools preset delete (text)",
    )?;
    // Exercise `tools add` across all remaining cutter geometry kinds, then remove them cleanly.
    for (t_type, t_id) in [
        ("bull-nose", "cli_cov_bull"),
        ("ball", "cli_cov_ball"),
        ("chamfer", "cli_cov_chamfer"),
        ("drill", "cli_cov_drill"),
        ("face-mill", "cli_cov_face"),
        ("thread-mill", "cli_cov_thread"),
        ("lollipop", "cli_cov_lollipop"),
        ("slot-mill", "cli_cov_slot"),
        ("dovetail", "cli_cov_dovetail"),
    ] {
        let _ = run_cli_json(
            &[
                "tools",
                "add",
                "--project",
                &proj_arg,
                "--id",
                t_id,
                "--type",
                t_type,
                "--diameter",
                "8.0",
                "--json",
            ],
            "tools add geometry kind",
        )?;
        let _ = run_cli_json(
            &["tools", "remove", t_id, "--project", &proj_arg, "--json"],
            "tools remove geometry kind",
        )?;
    }
    let preset_added_and_deleted = preset_present_after_add && preset_absent_after_del;

    // 6. `tools remove` WITHOUT `--force` on in-use tool MUST FAIL and keep the tool intact.
    let refuse_out = run_cli(&["tools", "remove", &in_use_tool_id, "--project", &proj_arg]);
    let after_refuse = ws.reload_project("after refused tools remove")?;
    let in_use_remove_refused =
        !refuse_out.success() && after_refuse.tools.iter().any(|t| t.id.0 == in_use_tool_id);

    // 7. `tools sync-from-machine` -> `tools prune-unused`.
    let count_before_sync = after_refuse.tools.len();
    let _sync_json = run_cli_json(
        &[
            "tools",
            "sync-from-machine",
            "--project",
            &proj_arg,
            "--machine",
            SYNC_MACHINE_ID,
            "--config-dir",
            &cfg_arg,
            "--json",
        ],
        "tools sync-from-machine --json",
    )?;
    let after_sync = ws.reload_project("after tools sync-from-machine")?;
    let synced_from_machine = after_sync.tools.len() > count_before_sync;

    let prune_json = run_cli_json(
        &["tools", "prune-unused", "--project", &proj_arg, "--json"],
        "tools prune-unused --json",
    )?;
    let unused_pruned_count = prune_json["pruned_count"]
        .as_u64()
        .map_or(0, |n| n as usize);
    let after_prune = ws.reload_project("after tools prune-unused")?;
    if !after_prune.tools.iter().any(|t| t.id.0 == in_use_tool_id)
        || after_prune.tools.iter().any(|t| t.id.0 == dup_id)
    {
        return Err(StepError::Assertion(
            "`tools prune-unused` must keep in-use tool and remove unused duplicated tool"
                .to_string(),
        ));
    }

    // 8. `tools remove --force` on in-use tool MUST SUCCEED and detach op.tool_id.
    let _force_rm = run_cli_json(
        &[
            "tools",
            "remove",
            &in_use_tool_id,
            "--project",
            &proj_arg,
            "--force",
            "--json",
        ],
        "tools remove --force --json",
    )?;
    let final_proj = ws.reload_project("after tools remove --force")?;
    let forced_remove_succeeded = final_proj.tools.iter().all(|t| t.id.0 != in_use_tool_id);
    let forced_remove_detached_op = final_proj
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .is_some_and(|o| o.tool_id.is_none());

    world.project = Some(final_proj);

    Ok(ToolsFullCrudCapture {
        materials_listed_count,
        tool_inspected,
        tool_edited,
        tool_duplicated,
        preset_added_and_deleted,
        in_use_remove_refused,
        synced_from_machine,
        unused_pruned_count,
        forced_remove_succeeded,
        forced_remove_detached_op,
    })
}

fn run_via_gui(world: &mut BddWorld) -> Result<ToolsFullCrudCapture, StepError> {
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
    let (_ctx, mut app) = new_headless_app();
    app.install_headless_scene(
        project,
        Arc::new(cad_doc),
        world.cad_revision,
        world.toolpath_cache.clone(),
        world.active_setup_idx,
    );

    let materials_listed_count = builtin_workpiece_materials().len();
    let in_use_tid = app
        .project()
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .and_then(|o| o.tool_id.clone())
        .ok_or_else(|| StepError::MissingState("GUI in-use tool_id".to_string()))?;

    let tool_inspected = app.project().tool(&in_use_tid).is_some();

    if let Some(t) = app
        .project_mut()
        .tools
        .iter_mut()
        .find(|t| t.id == in_use_tid)
    {
        t.name = "Edited Facing Flat Mill".to_string();
        t.stickout_length_mm = 28.0;
    }
    let tool_edited = app
        .project()
        .tool(&in_use_tid)
        .is_some_and(|t| t.name == "Edited Facing Flat Mill");

    let mut dup_tool = app
        .project()
        .tool(&in_use_tid)
        .cloned()
        .ok_or_else(|| StepError::MissingState("GUI tool to duplicate".to_string()))?;
    let dup_tid = ToolId(format!("{}_copy", in_use_tid.0));
    dup_tool.id = dup_tid.clone();
    dup_tool.tool_number = app
        .project()
        .tools
        .iter()
        .map(|t| t.tool_number)
        .max()
        .unwrap_or(0)
        + 1;
    dup_tool.name = "Duplicated Spare Mill".to_string();
    app.project_mut().tools.push(dup_tool);
    let tool_duplicated = app.project().tool(&dup_tid).is_some();

    // Add and delete derived preset on duplicated tool.
    let mat = builtin_workpiece_material_by_id("aluminum-6061-t6")
        .ok_or_else(|| StepError::Execution("missing aluminum-6061-t6 material".to_string()))?;
    let derived = {
        let t = app
            .project()
            .tool(&dup_tid)
            .ok_or_else(|| StepError::MissingState("GUI dup tool".to_string()))?;
        let mut p = derive_preset_for_material(t, &mat, None);
        p.id = "gui_alu_preset".to_string();
        p
    };
    if let Some(t) = app.project_mut().tools.iter_mut().find(|t| t.id == dup_tid) {
        t.presets.push(derived);
    }
    let added_p = app
        .project()
        .tool(&dup_tid)
        .is_some_and(|t| t.presets.iter().any(|p| p.id == "gui_alu_preset"));
    if let Some(t) = app.project_mut().tools.iter_mut().find(|t| t.id == dup_tid) {
        t.presets.retain(|p| p.id != "gui_alu_preset");
    }
    let deleted_p = app
        .project()
        .tool(&dup_tid)
        .is_some_and(|t| t.presets.iter().all(|p| p.id != "gui_alu_preset"));

    // In-use removal refusal.
    let removed_without_force = app.project_mut().remove_tool_if_unused(&in_use_tid);
    let in_use_remove_refused = !removed_without_force && app.project().tool(&in_use_tid).is_some();

    // Sync from machine + prune unused.
    let before_sync = app.project().tools.len();
    let machine = resolve_machine_definition_cli_override(SYNC_MACHINE_ID, None)
        .map_err(|e| StepError::Execution(format!("resolve machine: {e}")))?;
    for mt in &machine.tools {
        app.project_mut().ensure_tool_embedded(mt);
    }
    let synced_from_machine = app.project().tools.len() > before_sync;
    let unused_pruned_count = app.project_mut().prune_unused_tools();

    // Force remove (detach op + remove tool).
    for setup in &mut app.project_mut().setups {
        for op in &mut setup.operations {
            if op.tool_id.as_ref() == Some(&in_use_tid) {
                op.tool_id = None;
                op.preset_id = None;
                op.mark_dirty();
            }
        }
    }
    app.project_mut().tools.retain(|t| t.id != in_use_tid);
    let forced_remove_succeeded = app.project().tool(&in_use_tid).is_none();
    let forced_remove_detached_op = app.project().setups[0].operations[0].tool_id.is_none();

    world.project = Some(app.project().clone());

    Ok(ToolsFullCrudCapture {
        materials_listed_count,
        tool_inspected,
        tool_edited,
        tool_duplicated,
        preset_added_and_deleted: added_p && deleted_p,
        in_use_remove_refused,
        synced_from_machine,
        unused_pruned_count,
        forced_remove_succeeded,
        forced_remove_detached_op,
    })
}
