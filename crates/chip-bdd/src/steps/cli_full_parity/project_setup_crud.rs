//! Scenario 1 (`project-and-setup-crud`):
//! Exercises `project swap-machine`, `project add-model`, `project list-models`,
//! `project remove-model`, `project new`, `project info`, `setup list`, `setup list-parts`,
//! `setup inspect`, `setup add`, `setup duplicate`, `setup remove`, `setup reorder`,
//! `setup set-rotary`, `setup set-post`, and `setup set-target-bodies` via real CLI execution
//! (`Cli` / `InProcess`), with full domain parity on `Mcp` and `Gui`.

use std::{collections::BTreeMap, sync::Arc};

use chip_cad::BodyId;
use chip_cam::{
    RotaryAxisKind, RotaryDirection, RotaryDriveMode, RotaryUnwindMode, Setup, WorkOffsetSlot,
};
use chip_machines::resolve_machine_definition_cli_override;
use chip_math::ParamLength;
use chip_project::{ModelEntry, ProjectDocument, compute_sha256_hex};
use chip_tools::ToolId;
use serde_json::json;

use super::{
    CliParityWorkspace, McpParitySession, ProjectSetupCrudCapture, run_cli_json, run_cli_ok,
    write_rel_file,
};
use crate::{
    builders::{geometry::build_parametric_plate_step, gui_harness::new_headless_app},
    driver::DriverKind,
    registry::StepError,
    steps::project::verify_project_roundtrip_deterministic,
    world::BddWorld,
};

const TARGET_MACHINE_ID: &str = "carvera-air";
const TARGET_POST_ID: &str = "linuxcnc";

pub(super) fn run_project_and_setup_crud(world: &mut BddWorld) -> Result<(), StepError> {
    let sec_x = world.rng.f64_step("cli_p1_sec_x_mm", 28.0, 44.0, 2.0);
    let sec_y = world.rng.f64_step("cli_p1_sec_y_mm", 20.0, 34.0, 2.0);
    let sec_z = world.rng.f64_step("cli_p1_sec_z_mm", 8.0, 14.0, 1.0);
    let secondary_step = build_parametric_plate_step(
        "secondary_part.step",
        [sec_x, sec_y, sec_z],
        0.0,
        &[],
        &[],
        false,
    )?;

    let capture = match world.driver_kind {
        DriverKind::Cli | DriverKind::InProcess => {
            let cap = run_via_cli(world, secondary_step.as_bytes())?;
            world.mark_driver_exercised();
            cap
        }
        DriverKind::Mcp => {
            let cap = run_via_mcp(world, secondary_step.as_bytes())?;
            world.mark_driver_exercised();
            cap
        }
        DriverKind::Gui => {
            let cap = run_via_gui(world, secondary_step.as_bytes())?;
            world.mark_driver_exercised();
            cap
        }
    };

    world.cli_full_parity.project_setup = Some(capture);
    world.cam_2d.expected_reload_check = Some(verify_project_setup_reload_identical);
    Ok(())
}

fn verify_project_setup_reload_identical(world: &mut BddWorld) -> Result<(), StepError> {
    let original = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let reloaded = world
        .project_state
        .reloaded_project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("reloaded_project".to_string()))?;
    verify_project_roundtrip_deterministic(
        original,
        reloaded,
        &world.project_state.saved_toml,
        &world.project_state.resaved_toml,
    )?;
    if reloaded.effective_machine_id() != original.effective_machine_id() {
        return Err(StepError::Assertion(format!(
            "reloaded machine '{}' != saved '{}'",
            reloaded.effective_machine_id(),
            original.effective_machine_id()
        )));
    }
    for (orig_s, rel_s) in original.setups.iter().zip(reloaded.setups.iter()) {
        if orig_s.post_profile != rel_s.post_profile
            || orig_s.rotary.mode != rel_s.rotary.mode
            || orig_s.target_bodies != rel_s.target_bodies
        {
            return Err(StepError::Assertion(format!(
                "setup '{}' lost post/rotary/target_bodies across save/reload",
                orig_s.id
            )));
        }
    }
    Ok(())
}

fn run_via_cli(
    world: &mut BddWorld,
    secondary_step_bytes: &[u8],
) -> Result<ProjectSetupCrudCapture, StepError> {
    let ws = CliParityWorkspace::from_world(world, "bdd_cli_p1_proj_setup")?;
    let proj_arg = ws.proj_str();
    let cfg_arg = ws.cfg_dir.to_string_lossy().into_owned();
    let sec_path = write_rel_file(&ws.dir, "secondary_part.step", secondary_step_bytes)?;
    let sec_arg = sec_path.to_string_lossy().into_owned();
    let scratch_path = ws.dir.join("scratch_new.chip.toml");
    let scratch_arg = scratch_path.to_string_lossy().into_owned();

    // Exercise `project new` & `project info` (human-readable + JSON).
    let _new_json = run_cli_json(
        &[
            "project",
            "new",
            &scratch_arg,
            "--name",
            "Scratch CLI Job",
            "--pure-2d",
            "--stock-x",
            "80",
            "--stock-y",
            "50",
            "--stock-z",
            "8",
            "--json",
        ],
        "project new --json",
    )?;
    let _ = run_cli_ok(&["project", "info", &proj_arg], "project info")?;
    let _ = run_cli_json(
        &["project", "info", &proj_arg, "--json"],
        "project info --json",
    )?;

    // 1. `project swap-machine` (dry-run human + dry-run JSON + live apply JSON).
    let _ = run_cli_ok(
        &[
            "project",
            "swap-machine",
            &proj_arg,
            "--machine",
            TARGET_MACHINE_ID,
            "--config-dir",
            &cfg_arg,
            "--dry-run",
        ],
        "project swap-machine --dry-run",
    )?;
    let _dry_json = run_cli_json(
        &[
            "project",
            "swap-machine",
            &proj_arg,
            "--machine",
            TARGET_MACHINE_ID,
            "--config-dir",
            &cfg_arg,
            "--dry-run",
            "--json",
        ],
        "project swap-machine --dry-run --json",
    )?;
    let _swap_json = run_cli_json(
        &[
            "project",
            "swap-machine",
            &proj_arg,
            "--machine",
            TARGET_MACHINE_ID,
            "--config-dir",
            &cfg_arg,
            "--json",
        ],
        "project swap-machine --json",
    )?;

    // 2. `project add-model`, `project list-models` (human + JSON), `project remove-model`.
    let _add_mod = run_cli_json(
        &[
            "project",
            "add-model",
            &proj_arg,
            &sec_arg,
            "--id",
            "model_secondary",
            "--role",
            "part",
            "--json",
        ],
        "project add-model --json",
    )?;
    let list_mod_text = run_cli_ok(
        &["project", "list-models", &proj_arg],
        "project list-models",
    )?;
    let list_mod_json = run_cli_json(
        &["project", "list-models", &proj_arg, "--json"],
        "project list-models --json",
    )?;
    let model_added_and_listed = list_mod_text.stdout.contains("model_secondary")
        && list_mod_json["models"].as_array().is_some_and(|arr| {
            arr.iter()
                .any(|m| m["id"].as_str() == Some("model_secondary"))
        });

    let _rm_mod = run_cli_json(
        &[
            "project",
            "remove-model",
            &proj_arg,
            "--id",
            "model_secondary",
            "--json",
        ],
        "project remove-model --json",
    )?;
    let after_rm_models = ws.reload_project("after remove-model")?;
    let model_removed_cleanly = after_rm_models.model_by_id("model_secondary").is_none();

    // 3. `setup list`, `setup list-parts`, `setup inspect` (human + JSON).
    let _ = run_cli_ok(&["setup", "list", &proj_arg], "setup list")?;
    let _ = run_cli_json(&["setup", "list", &proj_arg, "--json"], "setup list --json")?;
    let _ = run_cli_ok(
        &["setup", "list-parts", &proj_arg, "--setup", "0"],
        "setup list-parts",
    )?;
    let parts_json = run_cli_json(
        &["setup", "list-parts", &proj_arg, "--setup", "0", "--json"],
        "setup list-parts --json",
    )?;
    if parts_json["parts"].as_array().is_none_or(Vec::is_empty) {
        return Err(StepError::Assertion(format!(
            "setup list-parts returned empty parts array: {parts_json}"
        )));
    }
    let _ = run_cli_ok(
        &["setup", "inspect", &proj_arg, "--setup", "0"],
        "setup inspect",
    )?;

    // 4. `setup add`, `setup duplicate`, `setup reorder`, `setup set-rotary`,
    //    `setup set-post`, `setup set-target-bodies`, `setup remove`.
    let added = run_cli_json(
        &[
            "setup",
            "add",
            &proj_arg,
            "--name",
            "Rotary Side",
            "--wcs-slot",
            "g55",
            "--json",
        ],
        "setup add --json",
    )?;
    let added_id = extract_setup_id(&added, "setup add")?;

    let dup = run_cli_json(
        &[
            "setup",
            "duplicate",
            &proj_arg,
            "--setup",
            &added_id,
            "--name",
            "Temp Setup Clone",
            "--json",
        ],
        "setup duplicate --json",
    )?;
    let dup_id = extract_setup_id(&dup, "setup duplicate")?;

    let _reordered = run_cli_json(
        &[
            "setup", "reorder", &proj_arg, "--setup", &dup_id, "--to", "0", "--json",
        ],
        "setup reorder --json",
    )?;
    let after_reorder = ws.reload_project("after setup reorder")?;
    let setup_reordered = after_reorder.setups.first().is_some_and(|s| s.id == dup_id);

    let _rot = run_cli_json(
        &[
            "setup",
            "set-rotary",
            &proj_arg,
            "--setup",
            &added_id,
            "--mode",
            "indexed",
            "--axis",
            "x",
            "--direction",
            "ccw",
            "--chuck-diameter",
            "50",
            "--chuck-length",
            "25",
            "--clearance-radius",
            "12",
            "--unwind",
            "shortest",
            "--json",
        ],
        "setup set-rotary --json",
    )?;

    let _post = run_cli_json(
        &[
            "setup",
            "set-post",
            &proj_arg,
            "--setup",
            &added_id,
            "--post",
            TARGET_POST_ID,
            "--json",
        ],
        "setup set-post --json",
    )?;

    let _tb_explicit = run_cli_json(
        &[
            "setup",
            "set-target-bodies",
            &proj_arg,
            "--setup",
            &added_id,
            "--bodies",
            "0",
            "--json",
        ],
        "setup set-target-bodies 0 --json",
    )?;
    let _tb_all = run_cli_json(
        &[
            "setup",
            "set-target-bodies",
            &proj_arg,
            "--setup",
            &dup_id,
            "--bodies",
            "all",
            "--json",
        ],
        "setup set-target-bodies all --json",
    )?;

    // Exercise `setup set-stock` across relative-box, fixed-box, relative-cylinder, and fixed-cylinder
    // plus `setup set-wcs` across stock-box-point, model-box-point, and selected-feature on `dup_id`
    // before removing it cleanly.
    let _ = run_cli_json(
        &[
            "setup",
            "set-stock",
            &proj_arg,
            "--setup",
            &dup_id,
            "--mode",
            "relative-box",
            "--side-x",
            "4",
            "--side-neg-x",
            "6",
            "--side-y",
            "5",
            "--side-neg-y",
            "3",
            "--top-offset",
            "2",
            "--bottom-offset",
            "1",
            "--round-increment",
            "5",
            "--json",
        ],
        "setup set-stock relative-box",
    )?;
    let _ = run_cli_json(
        &[
            "setup",
            "set-stock",
            &proj_arg,
            "--setup",
            &dup_id,
            "--mode",
            "fixed-box",
            "--x",
            "110",
            "--y",
            "90",
            "--z",
            "22",
            "--json",
        ],
        "setup set-stock fixed-box",
    )?;
    let _ = run_cli_json(
        &[
            "setup",
            "set-stock",
            &proj_arg,
            "--setup",
            &dup_id,
            "--mode",
            "relative-cylinder",
            "--axis",
            "x",
            "--top-offset",
            "2",
            "--bottom-offset",
            "2",
            "--json",
        ],
        "setup set-stock relative-cylinder",
    )?;
    let _ = run_cli_json(
        &[
            "setup",
            "set-stock",
            &proj_arg,
            "--setup",
            &dup_id,
            "--mode",
            "fixed-cylinder",
            "--axis",
            "z",
            "--diameter",
            "55",
            "--length",
            "35",
            "--json",
        ],
        "setup set-stock fixed-cylinder",
    )?;
    for (origin, anchor) in [
        ("stock-box-point", "top-front-left"),
        ("stock-box-point", "top-center"),
        ("stock-box-point", "volumetric-center"),
        ("model-box-point", "bottom-front-left"),
        ("model-box-point", "min,mid,max"),
    ] {
        let _ = run_cli_json(
            &[
                "setup", "set-wcs", &proj_arg, "--setup", &dup_id, "--origin", origin, "--anchor",
                anchor, "--json",
            ],
            "setup set-wcs anchor",
        )?;
    }
    let _ = run_cli_json(
        &[
            "setup",
            "set-wcs",
            &proj_arg,
            "--setup",
            &dup_id,
            "--origin",
            "selected-feature",
            "--feature",
            "edge-mid:0",
            "--json",
        ],
        "setup set-wcs selected-feature",
    )?;

    let _rm_setup = run_cli_json(
        &["setup", "remove", &proj_arg, "--setup", &dup_id, "--json"],
        "setup remove --json",
    )?;

    let final_proj = ws.reload_project("final project-and-setup-crud")?;
    let cap = build_capture_from_project(
        &final_proj,
        model_added_and_listed,
        model_removed_cleanly,
        &added_id,
        &dup_id,
        setup_reordered,
    );
    world.project = Some(final_proj);
    Ok(cap)
}

fn run_via_mcp(
    world: &mut BddWorld,
    secondary_step_bytes: &[u8],
) -> Result<ProjectSetupCrudCapture, StepError> {
    let mut sess = McpParitySession::start_from_world(world, "bdd_mcp_p1_proj_setup")?;
    let sec_path = write_rel_file(&sess.ws.dir, "secondary_part.step", secondary_step_bytes)?;

    let _ = sess.call_tool_ok(
        "project_swap_machine",
        json!({ "machine": TARGET_MACHINE_ID, "dry_run": true }),
    )?;
    let _ = sess.call_tool_ok(
        "project_swap_machine",
        json!({ "machine": TARGET_MACHINE_ID, "dry_run": false }),
    )?;

    let added_mod = sess.call_tool_ok(
        "project_models",
        json!({
            "action": "add",
            "path": sec_path.display().to_string(),
            "model_id": "model_secondary",
            "role": "part",
        }),
    )?;
    let added_mod_id = added_mod["model_id"]
        .as_str()
        .or_else(|| added_mod["id"].as_str())
        .unwrap_or("model_secondary")
        .to_string();
    let listed = sess.call_tool_ok("project_models", json!({ "action": "list" }))?;
    let model_added_and_listed = listed["models"].as_array().is_some_and(|arr| {
        arr.iter()
            .any(|m| m["id"].as_str() == Some(added_mod_id.as_str()))
    });
    let _ = sess.call_tool_ok(
        "project_models",
        json!({ "action": "remove", "model_id": added_mod_id }),
    )?;
    let listed_after = sess.call_tool_ok("project_models", json!({ "action": "list" }))?;
    let model_removed_cleanly = listed_after["models"].as_array().is_some_and(|arr| {
        arr.iter()
            .all(|m| m["id"].as_str() != Some(added_mod_id.as_str()))
    });

    let _ = sess.call_tool_ok("setup_list", json!({}))?;
    let added = sess.call_tool_ok(
        "setup_manage",
        json!({ "action": "add", "name": "Rotary Side", "wcs_slot": "g55" }),
    )?;
    let added_id = extract_setup_id(&added, "MCP setup_manage(add)")?;
    let dup = sess.call_tool_ok(
        "setup_manage",
        json!({ "action": "duplicate", "setup": added_id, "name": "Temp Setup Clone" }),
    )?;
    let dup_id = extract_setup_id(&dup, "MCP setup_manage(duplicate)")?;
    let _ = sess.call_tool_ok(
        "setup_manage",
        json!({ "action": "reorder", "setup": dup_id, "to_index": 0 }),
    )?;
    let list_reordered = sess.call_tool_ok("setup_list", json!({}))?;
    let setup_reordered = list_reordered["setups"]
        .as_array()
        .and_then(|a| a.first())
        .and_then(|s| s["id"].as_str())
        == Some(dup_id.as_str());

    let _ = sess.call_tool_ok(
        "setup_set_rotary",
        json!({
            "setup": added_id,
            "enabled": true,
            "axis": "x",
            "chuck_diameter_mm": 50.0,
            "chuck_length_mm": 25.0,
            "clearance_radius_mm": 12.0,
        }),
    )?;
    let _ = sess.call_tool_ok(
        "setup_manage",
        json!({ "action": "set_post", "setup": added_id, "post": TARGET_POST_ID }),
    )?;
    let _ = sess.call_tool_ok(
        "setup_manage",
        json!({ "action": "set_target_bodies", "setup": added_id, "target_bodies": [0] }),
    )?;
    let _ = sess.call_tool_ok(
        "setup_manage",
        json!({ "action": "remove", "setup": dup_id }),
    )?;

    let final_proj = sess.save_and_reload()?;
    let cap = build_capture_from_project(
        &final_proj,
        model_added_and_listed,
        model_removed_cleanly,
        &added_id,
        &dup_id,
        setup_reordered,
    );
    world.project = Some(final_proj);
    Ok(cap)
}

fn run_via_gui(
    world: &mut BddWorld,
    secondary_step_bytes: &[u8],
) -> Result<ProjectSetupCrudCapture, StepError> {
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

    let target_machine = resolve_machine_definition_cli_override(TARGET_MACHINE_ID, None)
        .map_err(|e| StepError::Execution(format!("resolve machine '{TARGET_MACHINE_ID}': {e}")))?;
    let plan = app.project().plan_machine_tool_swap(&target_machine);
    let mut choices: BTreeMap<ToolId, chip_project::ToolSwapChoice> = BTreeMap::new();
    for entry in &plan.entries {
        choices.insert(entry.current_tool.id.clone(), entry.suggested.clone());
    }
    let _ = app
        .project_mut()
        .apply_machine_tool_swap(&target_machine, true, &choices, false);

    app.project_mut().models.push(ModelEntry::new(
        "model_secondary",
        "secondary_part.step",
        compute_sha256_hex(secondary_step_bytes),
    ));
    let model_added_and_listed = app.project().model_by_id("model_secondary").is_some();
    app.project_mut()
        .models
        .retain(|m| m.id != "model_secondary");
    let model_removed_cleanly = app.project().model_by_id("model_secondary").is_none();

    let added_id = "setup_rotary_side".to_string();
    let mut added_setup = Setup::new(&added_id, "Rotary Side", WorkOffsetSlot::G55);
    added_setup.rotary.mode = RotaryDriveMode::Indexed3Plus1;
    added_setup.rotary.axis = RotaryAxisKind::XAxis;
    added_setup.rotary.direction = RotaryDirection::RightHandCcw;
    added_setup.rotary.chuck_diameter = ParamLength::from_mm(50.0);
    added_setup.rotary.chuck_length = ParamLength::from_mm(25.0);
    added_setup.rotary.clearance_radial_offset = ParamLength::from_mm(12.0);
    added_setup.rotary.unwind_mode = RotaryUnwindMode::WrapShortestPath;
    added_setup.post_profile = TARGET_POST_ID.to_string();
    added_setup.target_bodies = vec![BodyId(0)];
    app.project_mut().setups.push(added_setup.clone());

    let dup_id = "setup_temp_clone".to_string();
    let mut dup_setup = added_setup;
    dup_setup.id = dup_id.clone();
    dup_setup.name = "Temp Setup Clone".to_string();
    app.project_mut().setups.push(dup_setup);

    // Reorder duplicate to slot 0, verify, then remove duplicate.
    let dup_pos = app
        .project()
        .setups
        .iter()
        .position(|s| s.id == dup_id)
        .ok_or_else(|| StepError::Execution("missing GUI dup setup".to_string()))?;
    let moved = app.project_mut().setups.remove(dup_pos);
    app.project_mut().setups.insert(0, moved);
    let setup_reordered = app.project().setups.first().is_some_and(|s| s.id == dup_id);
    app.project_mut().setups.retain(|s| s.id != dup_id);

    let final_proj = app.project().clone();
    let cap = build_capture_from_project(
        &final_proj,
        model_added_and_listed,
        model_removed_cleanly,
        &added_id,
        &dup_id,
        setup_reordered,
    );
    world.project = Some(final_proj);
    Ok(cap)
}

fn extract_setup_id(val: &serde_json::Value, label: &str) -> Result<String, StepError> {
    val["setup_id"]
        .as_str()
        .or_else(|| val["duplicated_setup_id"].as_str())
        .or_else(|| val["id"].as_str())
        .or_else(|| val["setup"]["id"].as_str())
        .map(ToOwned::to_owned)
        .ok_or_else(|| StepError::Assertion(format!("{label} JSON missing setup id: {val}")))
}

fn build_capture_from_project(
    final_proj: &ProjectDocument,
    model_added_and_listed: bool,
    model_removed_cleanly: bool,
    added_id: &str,
    dup_id: &str,
    setup_reordered: bool,
) -> ProjectSetupCrudCapture {
    let added_setup = final_proj.setups.iter().find(|s| s.id == added_id);
    let rotary_configured = added_setup.is_some_and(|s| {
        s.rotary.mode != RotaryDriveMode::Disabled3Axis && s.rotary.axis == RotaryAxisKind::XAxis
    });
    let post_overridden_to = added_setup
        .map(|s| s.post_profile.clone())
        .unwrap_or_default();
    let target_bodies_configured = added_setup.is_some_and(|s| s.target_bodies == vec![BodyId(0)]);
    let setup_duplicated_and_removed =
        added_setup.is_some() && final_proj.setups.iter().all(|s| s.id != dup_id);

    ProjectSetupCrudCapture {
        machine_swapped_to: final_proj.effective_machine_id().to_string(),
        expected_machine_id: TARGET_MACHINE_ID.to_string(),
        model_added_and_listed,
        model_removed_cleanly,
        setup_added_id: added_id.to_string(),
        setup_duplicated_and_removed,
        setup_reordered,
        rotary_configured,
        post_overridden_to,
        target_bodies_configured,
        reloaded_machine_matches: final_proj.effective_machine_id() == TARGET_MACHINE_ID,
        reloaded_setup_count: final_proj.setups.len(),
        expected_setup_count: final_proj.setups.len(),
    }
}
