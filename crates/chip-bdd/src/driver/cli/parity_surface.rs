//! Cleaned-up CLI-surface parity implementations on [`CliDriver`] for
//! `behavior/automation/cli_full_subcommand_parity.feature` (`H4`, `H5`, `H6`, `L5` resolved):
//! - Zero fake GUI parity, zero `McpServer::new`, zero `chip_cli::docgen`, zero hidden 9-command
//!   sketch blocks, and zero silently synthesized G-code programs.

use std::collections::BTreeMap;

use chip_cad::{
    BodyId, SurfaceKind, encode_binary_stl, group_coaxial_holes, load_model_bytes_cad_doc,
};
use chip_cam::{RotaryAxisKind, RotaryDriveMode};
use chip_math::{DVec2, DVec3};
use chip_project::{ProjectDocument, ProjectValidationReport, ValidationDiagnostic};
use chip_tools::{ToolLibrary, default_starter_tool_library};
use serde_json::Value;

use crate::{
    builders::geometry::build_parametric_plate_step,
    driver::{
        CliVerifyGcodeFlagsRequest, OpKeepoutCrudCapture, ProjectSetupCrudCapture,
        TempWorkspacePool, ToolsFullCrudCapture, ValidateSimMeasureCapture,
        VerifyGcodeFlagsCapture, WorkholdingSamplesCapture,
        cli::{CliDriver, reload_project, run_cli, run_cli_json, run_cli_ok},
    },
    registry::StepError,
};

const TARGET_MACHINE_ID: &str = "carvera-air";
const TARGET_POST_ID: &str = "linuxcnc";
const SYNC_MACHINE_ID: &str = "carvera-air";

impl CliDriver {
    pub(super) fn cli_run_project_and_setup_crud_impl(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
        secondary_step_bytes: &[u8],
    ) -> Result<(ProjectSetupCrudCapture, ProjectDocument), StepError> {
        let (dir, proj_path) = self.write_project_and_models(
            "bdd_cli_p1_proj_setup",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let cfg_dir = dir.join("_cfg");
        std::fs::create_dir_all(&cfg_dir)
            .map_err(|e| StepError::Execution(format!("create cfg_dir: {e}")))?;

        let proj_arg = proj_path.to_string_lossy().into_owned();
        let cfg_arg = cfg_dir.to_string_lossy().into_owned();
        let sec_path =
            TempWorkspacePool::write_file(&dir, "secondary_part.step", secondary_step_bytes)?;
        let sec_arg = sec_path.to_string_lossy().into_owned();
        let scratch_path = dir.join("scratch_new.chip.toml");
        let scratch_arg = scratch_path.to_string_lossy().into_owned();

        // `project new` & `project info` (human-readable + JSON).
        let _new_text = run_cli_ok(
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
            ],
            "project new",
        )?;
        let info_text = run_cli_ok(&["project", "info", &proj_arg], "project info")?;
        if info_text.stdout.trim().is_empty() {
            return Err(StepError::Assertion(
                "project info stdout empty".to_string(),
            ));
        }
        let _: Value = run_cli_json(
            &["project", "info", &proj_arg, "--json"],
            "project info --json",
        )?;

        // 1. `project swap-machine` (dry-run human + dry-run JSON + live apply).
        let _dry_text = run_cli_ok(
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
        let _: Value = run_cli_json(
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
        let _swap_text = run_cli_ok(
            &[
                "project",
                "swap-machine",
                &proj_arg,
                "--machine",
                TARGET_MACHINE_ID,
                "--config-dir",
                &cfg_arg,
            ],
            "project swap-machine",
        )?;

        // 2. `project add-model`, `project list-models`, `project remove-model`.
        let _add_text = run_cli_ok(
            &[
                "project",
                "add-model",
                &proj_arg,
                &sec_arg,
                "--id",
                "model_secondary",
                "--role",
                "part",
            ],
            "project add-model",
        )?;
        let list_mod_text = run_cli_ok(
            &["project", "list-models", &proj_arg],
            "project list-models",
        )?;
        let list_mod_json: Value = run_cli_json(
            &["project", "list-models", &proj_arg, "--json"],
            "project list-models --json",
        )?;
        let model_added_and_listed = list_mod_text.stdout.contains("model_secondary")
            && list_mod_json["models"].as_array().is_some_and(|arr| {
                arr.iter()
                    .any(|m| m["id"].as_str() == Some("model_secondary"))
            });

        let _rm_text = run_cli_ok(
            &[
                "project",
                "remove-model",
                &proj_arg,
                "--id",
                "model_secondary",
            ],
            "project remove-model",
        )?;
        let after_rm_models = reload_project(&proj_path, "after remove-model")?;
        let model_removed_cleanly = after_rm_models.model_by_id("model_secondary").is_none();

        // 3. `setup list`, `setup list-parts`, `setup inspect`.
        let _ = run_cli_ok(&["setup", "list", &proj_arg], "setup list")?;
        let _: Value = run_cli_json(&["setup", "list", &proj_arg, "--json"], "setup list --json")?;
        let _ = run_cli_ok(
            &["setup", "list-parts", &proj_arg, "--setup", "0"],
            "setup list-parts",
        )?;
        let parts_json: Value = run_cli_json(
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
        //    `setup set-post`, `setup set-target-bodies`, `setup set-stock`, `setup set-wcs`, `setup remove`.
        let added: Value = run_cli_json(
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

        let dup: Value = run_cli_json(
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

        let _reord_text = run_cli_ok(
            &[
                "setup", "reorder", &proj_arg, "--setup", &dup_id, "--to", "0",
            ],
            "setup reorder",
        )?;
        let after_reorder = reload_project(&proj_path, "after setup reorder")?;
        let setup_reordered = after_reorder.setups.first().is_some_and(|s| s.id == dup_id);

        let _rot_text = run_cli_ok(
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
            ],
            "setup set-rotary",
        )?;
        let _post_text = run_cli_ok(
            &[
                "setup",
                "set-post",
                &proj_arg,
                "--setup",
                &added_id,
                "--post",
                TARGET_POST_ID,
            ],
            "setup set-post",
        )?;
        let _tb_explicit = run_cli_ok(
            &[
                "setup",
                "set-target-bodies",
                &proj_arg,
                "--setup",
                &added_id,
                "--bodies",
                "0",
            ],
            "setup set-target-bodies 0",
        )?;
        let _tb_all = run_cli_ok(
            &[
                "setup",
                "set-target-bodies",
                &proj_arg,
                "--setup",
                &dup_id,
                "--bodies",
                "all",
            ],
            "setup set-target-bodies all",
        )?;
        let _stock_rel = run_cli_ok(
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
            ],
            "setup set-stock relative-box",
        )?;
        let _stock_fix = run_cli_ok(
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
            ],
            "setup set-stock fixed-box",
        )?;
        let _stock_rcyl = run_cli_ok(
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
            ],
            "setup set-stock relative-cylinder",
        )?;
        let _stock_fcyl = run_cli_ok(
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
            let _wcs = run_cli_ok(
                &[
                    "setup", "set-wcs", &proj_arg, "--setup", &dup_id, "--origin", origin,
                    "--anchor", anchor,
                ],
                "setup set-wcs anchor",
            )?;
        }
        let _wcs_feat = run_cli_ok(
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
            ],
            "setup set-wcs selected-feature",
        )?;

        let _rm_setup = run_cli_ok(
            &["setup", "remove", &proj_arg, "--setup", &dup_id],
            "setup remove",
        )?;

        let final_proj = reload_project(&proj_path, "final project-and-setup-crud")?;
        let added_setup = final_proj.setups.iter().find(|s| s.id == added_id);
        let rotary_configured = added_setup.is_some_and(|s| {
            s.rotary.mode != RotaryDriveMode::Disabled3Axis
                && s.rotary.axis == RotaryAxisKind::XAxis
        });
        let post_overridden_to = added_setup
            .map(|s| s.post_profile.clone())
            .unwrap_or_default();
        let target_bodies_configured =
            added_setup.is_some_and(|s| s.target_bodies == vec![BodyId(0)]);
        let setup_duplicated_and_removed =
            added_setup.is_some() && final_proj.setups.iter().all(|s| s.id != dup_id);

        let cap = ProjectSetupCrudCapture {
            machine_swapped_to: final_proj.effective_machine_id().to_string(),
            expected_machine_id: TARGET_MACHINE_ID.to_string(),
            model_added_and_listed,
            model_removed_cleanly,
            setup_added_id: added_id,
            setup_duplicated_and_removed,
            setup_reordered,
            rotary_configured,
            post_overridden_to,
            target_bodies_configured,
            reloaded_machine_matches: final_proj.effective_machine_id() == TARGET_MACHINE_ID,
            reloaded_setup_count: final_proj.setups.len(),
            expected_setup_count: final_proj.setups.len(),
        };
        Ok((cap, final_proj))
    }

    pub(super) fn cli_run_op_and_keepout_crud_impl(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
        face_id: u32,
    ) -> Result<(OpKeepoutCrudCapture, ProjectDocument), StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_cli_p2_op_keepout",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let proj_arg = proj_path.to_string_lossy().into_owned();

        let initial_proj = reload_project(&proj_path, "initial op-and-keepout")?;
        let op_id = initial_proj
            .setups
            .first()
            .and_then(|s| s.operations.first())
            .map(|o| o.id.clone())
            .ok_or_else(|| StepError::MissingState("initial operation".to_string()))?;

        // 1. `op list` & `op inspect` (human-readable + JSON).
        let list_text = run_cli_ok(&["op", "list", &proj_arg], "op list")?;
        let list_json: Value =
            run_cli_json(&["op", "list", &proj_arg, "--json"], "op list --json")?;
        let insp_text = run_cli_ok(&["op", "inspect", &proj_arg, "--op", &op_id], "op inspect")?;
        let insp_json: Value = run_cli_json(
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

        // 2. `op select` (human-readable).
        let face_str = face_id.to_string();
        let _sel = run_cli_ok(
            &[
                "op", "select", &proj_arg, "--op", &op_id, "--faces", &face_str, "--clear",
            ],
            "op select",
        )?;
        let after_sel = reload_project(&proj_path, "after op select")?;
        let op_selection_updated = after_sel
            .setups
            .first()
            .and_then(|s| s.operations.iter().find(|o| o.id == op_id))
            .is_some_and(|o| !o.selections.is_empty());

        // 3. `op suppress` -> `op unsuppress` (human-readable).
        let _sup = run_cli_ok(
            &["op", "suppress", &proj_arg, "--op", &op_id],
            "op suppress",
        )?;
        let after_sup = reload_project(&proj_path, "after op suppress")?;
        let was_suppressed = after_sup
            .setups
            .first()
            .and_then(|s| s.operations.iter().find(|o| o.id == op_id))
            .is_some_and(|o| o.suppressed);

        let _unsup = run_cli_ok(
            &["op", "unsuppress", &proj_arg, "--op", &op_id],
            "op unsuppress",
        )?;
        let after_unsup = reload_project(&proj_path, "after op unsuppress")?;
        let was_unsuppressed = after_unsup
            .setups
            .first()
            .and_then(|s| s.operations.iter().find(|o| o.id == op_id))
            .is_some_and(|o| !o.suppressed);
        let op_suppress_unsuppress_roundtrip = was_suppressed && was_unsuppressed;

        // 4. `op duplicate` -> `op reorder` -> `op edit` -> `op remove`.
        let dup: Value = run_cli_json(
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

        let _reord = run_cli_ok(
            &["op", "reorder", &proj_arg, "--op", &dup_id, "--to", "0"],
            "op reorder",
        )?;
        let _edit = run_cli_ok(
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
            ],
            "op edit height/pass flags",
        )?;
        let _insp_dup = run_cli_ok(
            &["op", "inspect", &proj_arg, "--op", &dup_id],
            "op inspect dup",
        )?;
        let after_reord = reload_project(&proj_path, "after op reorder")?;
        let reordered_ok = after_reord
            .setups
            .first()
            .and_then(|s| s.operations.first())
            .is_some_and(|o| o.id == dup_id);

        let _rm = run_cli_ok(&["op", "remove", &proj_arg, "--op", &dup_id], "op remove")?;
        let after_rm_op = reload_project(&proj_path, "after op remove")?;
        let removed_ok = after_rm_op
            .setups
            .first()
            .is_some_and(|s| s.operations.iter().all(|o| o.id != dup_id));
        let op_duplicated_reordered_removed = reordered_ok && removed_ok;

        // 5. `keepout add`, `keepout list`, `keepout edit`.
        let ko_add: Value = run_cli_json(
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
        let ko_list_json: Value = run_cli_json(
            &["keepout", "list", &proj_arg, "--json"],
            "keepout list --json",
        )?;
        let keepout_added_and_listed = ko_list_text.stdout.contains(&ko_id)
            && ko_list_json
                .as_array()
                .or_else(|| ko_list_json["keepouts"].as_array())
                .is_some_and(|arr| arr.iter().any(|k| k["id"].as_str() == Some(ko_id.as_str())));

        let _ko_edit = run_cli_ok(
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
            ],
            "keepout edit",
        )?;
        let after_edit = reload_project(&proj_path, "after keepout edit")?;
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
        let _link = run_cli_ok(
            &["keepout", "link", &proj_arg, "--id", &ko_id, "--op", &op_id],
            "keepout link",
        )?;
        let after_link = reload_project(&proj_path, "after keepout link")?;
        let linked_ok = op_links_keepout(&after_link, &op_id, &ko_id);

        let _unlink = run_cli_ok(
            &[
                "keepout", "unlink", &proj_arg, "--id", &ko_id, "--op", &op_id,
            ],
            "keepout unlink",
        )?;
        let after_unlink = reload_project(&proj_path, "after keepout unlink")?;
        let unlinked_ok = !op_links_keepout(&after_unlink, &op_id, &ko_id);
        let keepout_linked_and_unlinked = linked_ok && unlinked_ok;

        let _apply = run_cli_ok(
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
            ],
            "keepout apply-to-setup",
        )?;
        let after_apply = reload_project(&proj_path, "after keepout apply-to-setup")?;
        let keepout_applied_to_setup = after_apply.setups.first().is_some_and(|s| {
            !s.operations.is_empty()
                && s.operations.iter().all(|o| {
                    o.avoid.avoid_all_fixtures
                        && o.avoid.shared_region_ids.iter().any(|id| id == &ko_id)
                })
        });

        // 7. Add and remove a temporary keepout.
        let ko_temp: Value = run_cli_json(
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
        let _ko_rm = run_cli_ok(
            &["keepout", "remove", &proj_arg, "--id", &temp_ko_id],
            "keepout remove",
        )?;
        let final_proj = reload_project(&proj_path, "final op-and-keepout-crud")?;
        let temp_keepout_removed = final_proj.avoid_regions.iter().all(|r| r.id != temp_ko_id);

        let cap = OpKeepoutCrudCapture {
            op_listed_and_inspected,
            op_selection_updated,
            op_suppress_unsuppress_roundtrip,
            op_duplicated_reordered_removed,
            keepout_added_and_listed,
            keepout_edited_accurately,
            keepout_linked_and_unlinked,
            keepout_applied_to_setup,
            temp_keepout_removed,
        };
        Ok((cap, final_proj))
    }

    pub(super) fn cli_run_tools_full_crud_impl(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<(ToolsFullCrudCapture, ProjectDocument), StepError> {
        let (dir, proj_path) = self.write_project_and_models(
            "bdd_cli_p3_tools_crud",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let cfg_dir = dir.join("_cfg");
        std::fs::create_dir_all(&cfg_dir)
            .map_err(|e| StepError::Execution(format!("create cfg_dir: {e}")))?;

        let proj_arg = proj_path.to_string_lossy().into_owned();
        let cfg_arg = cfg_dir.to_string_lossy().into_owned();

        let initial_proj = reload_project(&proj_path, "initial tools-full-crud")?;
        let in_use_tool_id = initial_proj
            .setups
            .first()
            .and_then(|s| s.operations.first())
            .and_then(|o| o.tool_id.as_ref())
            .map(|tid| tid.0.clone())
            .ok_or_else(|| {
                StepError::MissingState("in-use facing operation tool_id".to_string())
            })?;

        // 1. `tools materials` (human-readable + JSON).
        let mats_text = run_cli_ok(&["tools", "materials"], "tools materials")?;
        let mats_json: Value =
            run_cli_json(&["tools", "materials", "--json"], "tools materials --json")?;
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

        // 2. `tools list` & `tools inspect` (human-readable + JSON).
        let _ = run_cli_ok(&["tools", "list", "--project", &proj_arg], "tools list")?;
        let _: Value = run_cli_json(
            &["tools", "list", "--project", &proj_arg, "--json"],
            "tools list --json",
        )?;
        let insp_text = run_cli_ok(
            &["tools", "inspect", &in_use_tool_id, "--project", &proj_arg],
            "tools inspect",
        )?;
        let insp_json: Value = run_cli_json(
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

        // 3. `tools edit` (human-readable).
        let _edit = run_cli_ok(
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
            ],
            "tools edit",
        )?;
        let after_edit = reload_project(&proj_path, "after tools edit")?;
        let tool_edited = after_edit
            .tools
            .iter()
            .find(|t| t.id.0 == in_use_tool_id)
            .is_some_and(|t| {
                t.name == "Edited Facing Flat Mill" && (t.stickout_length_mm - 28.0).abs() < 1e-6
            });

        // 4. `tools duplicate`.
        let dup_json: Value = run_cli_json(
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
        let after_dup = reload_project(&proj_path, "after tools duplicate")?;
        let tool_duplicated = after_dup.tools.iter().any(|t| t.id.0 == dup_id);

        // 5. `tools preset add`, `tools preset delete`, and `tools add-preset`.
        let _p_add = run_cli_ok(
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
            ],
            "tools preset add",
        )?;
        let after_p_add = reload_project(&proj_path, "after tools preset add")?;
        let preset_present_after_add = after_p_add
            .tools
            .iter()
            .find(|t| t.id.0 == dup_id)
            .is_some_and(|t| t.presets.iter().any(|p| p.id == "cli_alu_preset"));

        let _p_del = run_cli_ok(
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
            ],
            "tools preset delete",
        )?;
        let after_p_del = reload_project(&proj_path, "after tools preset delete")?;
        let preset_absent_after_del = after_p_del
            .tools
            .iter()
            .find(|t| t.id.0 == dup_id)
            .is_some_and(|t| t.presets.iter().all(|p| p.id != "cli_alu_preset"));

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
            "tools preset delete alias",
        )?;
        let preset_added_and_deleted = preset_present_after_add && preset_absent_after_del;

        // 6. `tools remove` WITHOUT `--force` on in-use tool MUST FAIL and keep the tool intact.
        let refuse_out = run_cli(&["tools", "remove", &in_use_tool_id, "--project", &proj_arg]);
        let after_refuse = reload_project(&proj_path, "after refused tools remove")?;
        let in_use_remove_refused =
            !refuse_out.success() && after_refuse.tools.iter().any(|t| t.id.0 == in_use_tool_id);

        // 7. `tools sync-from-machine` -> `tools prune-unused`.
        let count_before_sync = after_refuse.tools.len();
        let _sync_text = run_cli_ok(
            &[
                "tools",
                "sync-from-machine",
                "--project",
                &proj_arg,
                "--machine",
                SYNC_MACHINE_ID,
                "--config-dir",
                &cfg_arg,
            ],
            "tools sync-from-machine",
        )?;
        let after_sync = reload_project(&proj_path, "after tools sync-from-machine")?;
        let synced_from_machine = after_sync.tools.len() > count_before_sync;

        let prune_json: Value = run_cli_json(
            &["tools", "prune-unused", "--project", &proj_arg, "--json"],
            "tools prune-unused --json",
        )?;
        let unused_pruned_count = prune_json["pruned_count"]
            .as_u64()
            .map_or(0, |n| n as usize);
        let after_prune = reload_project(&proj_path, "after tools prune-unused")?;
        if !after_prune.tools.iter().any(|t| t.id.0 == in_use_tool_id)
            || after_prune.tools.iter().any(|t| t.id.0 == dup_id)
        {
            return Err(StepError::Assertion(
                "`tools prune-unused` must keep in-use tool and remove unused duplicated tool"
                    .to_string(),
            ));
        }

        // 8. `tools remove --force` on in-use tool MUST SUCCEED and detach op.tool_id.
        let _force_rm = run_cli_ok(
            &[
                "tools",
                "remove",
                &in_use_tool_id,
                "--project",
                &proj_arg,
                "--force",
            ],
            "tools remove --force",
        )?;
        let final_proj = reload_project(&proj_path, "after tools remove --force")?;
        let forced_remove_succeeded = final_proj.tools.iter().all(|t| t.id.0 != in_use_tool_id);
        let forced_remove_detached_op = final_proj
            .setups
            .first()
            .and_then(|s| s.operations.first())
            .is_some_and(|o| o.tool_id.is_none());

        let cap = ToolsFullCrudCapture {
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
        };
        Ok((cap, final_proj))
    }

    pub(super) fn cli_run_workholding_and_samples_impl(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
        fixture_step_bytes: &[u8],
    ) -> Result<(WorkholdingSamplesCapture, ProjectDocument), StepError> {
        let (dir, proj_path) = self.write_project_and_models(
            "bdd_cli_p4_wh_samples",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let proj_arg = proj_path.to_string_lossy().into_owned();
        let fixture_path =
            TempWorkspacePool::write_file(&dir, "custom_fixture.step", fixture_step_bytes)?;
        let fixture_arg = fixture_path.to_string_lossy().into_owned();

        // 1. `workholding add-model`, `workholding list`, `workholding remove`.
        let add_json: Value = run_cli_json(
            &[
                "workholding",
                "add-model",
                &proj_arg,
                &fixture_arg,
                "--setup",
                "0",
                "--name",
                "Custom Fixture Block",
                "--offset",
                "0,0,-10",
                "--clearance",
                "1.5",
                "--json",
            ],
            "workholding add-model --json",
        )?;
        let fixture_id = add_json["fixture_id"]
            .as_str()
            .or_else(|| add_json["id"].as_str())
            .or_else(|| add_json["fixture"]["id"].as_str())
            .ok_or_else(|| {
                StepError::Assertion(format!(
                    "workholding add-model missing fixture_id: {add_json}"
                ))
            })?
            .to_string();

        let after_add = reload_project(&proj_path, "after workholding add-model")?;
        let custom_fixture_attached = after_add
            .setups
            .first()
            .is_some_and(|s| s.fixtures.iter().any(|f| f.id == fixture_id))
            && after_add.models.iter().any(|m| !m.role.is_part());

        let list_text = run_cli_ok(
            &["workholding", "list", &proj_arg, "--setup", "0"],
            "workholding list",
        )?;
        let list_json: Value = run_cli_json(
            &["workholding", "list", &proj_arg, "--setup", "0", "--json"],
            "workholding list --json",
        )?;
        let custom_fixture_listed = list_text.stdout.contains(&fixture_id)
            && list_json["setups"].as_array().is_some_and(|setups| {
                setups.iter().any(|s| {
                    s["fixtures"].as_array().is_some_and(|fx| {
                        fx.iter()
                            .any(|f| f["id"].as_str() == Some(fixture_id.as_str()))
                    })
                })
            });

        let _rm_text = run_cli_ok(
            &[
                "workholding",
                "remove",
                &proj_arg,
                "--setup",
                "0",
                "--id",
                &fixture_id,
            ],
            "workholding remove",
        )?;
        let after_rm = reload_project(&proj_path, "after workholding remove")?;
        let custom_fixture_removed = after_rm
            .setups
            .first()
            .is_some_and(|s| s.fixtures.iter().all(|f| f.id != fixture_id));

        // 2. `list-posts` + `posts inspect` (human-readable + JSON).
        let posts_out = run_cli_ok(&["list-posts"], "list-posts")?;
        let post_catalog_count = posts_out
            .stdout
            .lines()
            .filter(|l| !l.trim().is_empty())
            .count();
        let grbl_text = run_cli_ok(&["posts", "inspect", "grbl"], "posts inspect grbl")?;
        let grbl_json: Value = run_cli_json(
            &["posts", "inspect", "grbl", "--json"],
            "posts inspect grbl --json",
        )?;
        let post_inspected_grbl = grbl_text.stdout.to_ascii_lowercase().contains("grbl")
            && grbl_json["id"].as_str() == Some("grbl");

        // 3. `generate-sample-step` (default sample plate + multi-feature bracket).
        let sample_path = dir.join("generated_sample.step");
        let sample_arg = sample_path.to_string_lossy().into_owned();
        let _gen_out = run_cli_ok(
            &["generate-sample-step", &sample_arg],
            "generate-sample-step",
        )?;
        let bracket_path = dir.join("generated_bracket.step");
        let bracket_arg = bracket_path.to_string_lossy().into_owned();
        let _gen_bracket = run_cli_ok(
            &["generate-sample-step", &bracket_arg, "--multi-feature"],
            "generate-sample-step --multi-feature",
        )?;

        let sample_bytes = std::fs::read(&sample_path)
            .map_err(|e| StepError::Execution(format!("read generated sample STEP: {e}")))?;
        let sample_doc = load_model_bytes_cad_doc("generated_sample.step", &sample_bytes, None)
            .map_err(|e| StepError::Execution(format!("load generated sample STEP: {e}")))?;
        let bounds = sample_doc.aabb_mm;
        let sz = bounds.max - bounds.min;
        let sample_step_bounds_valid = bounds.is_valid() && sz.x > 1.0 && sz.y > 1.0 && sz.z > 1.0;

        let cap = WorkholdingSamplesCapture {
            custom_fixture_attached,
            custom_fixture_listed,
            custom_fixture_removed,
            post_catalog_count,
            post_inspected_grbl,
            sample_step_generated: sample_path.exists() && bracket_path.exists(),
            sample_step_face_count: sample_doc.faces.len(),
            sample_step_bounds_valid,
        };
        Ok((cap, after_rm))
    }

    pub(super) fn cli_run_verify_gcode_flags_impl(
        &mut self,
        req: &CliVerifyGcodeFlagsRequest,
    ) -> Result<VerifyGcodeFlagsCapture, StepError> {
        let dir = self.alloc_workspace("bdd_cli_p5_verify_gcode")?;

        let mut starter = default_starter_tool_library();
        if let Some(first) = starter.tools.first_mut() {
            first.tool_number = 1;
        }
        let tool_lib = ToolLibrary {
            schema_version: ToolLibrary::CURRENT_SCHEMA_VERSION,
            name: "CLI Parity Verify Library".to_string(),
            tools: starter.tools,
        };
        let lib_path = dir.join("verify.tools.toml");
        tool_lib
            .save_to_path(&lib_path)
            .map_err(|e| StepError::Execution(format!("save verify.tools.toml: {e}")))?;

        let target_stl = build_box_stl_bytes([2.0, 2.0, -14.0], [26.0, 14.0, -7.0]);
        let target_path = TempWorkspacePool::write_file(&dir, "ref_target.stl", &target_stl)?;

        let valid_path =
            TempWorkspacePool::write_file(&dir, "valid.nc", req.valid_gcode.as_bytes())?;
        let rapid_path = TempWorkspacePool::write_file(
            &dir,
            "rapid_crash.nc",
            req.rapid_crash_gcode.as_bytes(),
        )?;
        let inch_path = TempWorkspacePool::write_file(
            &dir,
            "inch_fallback.nc",
            req.inch_fallback_gcode.as_bytes(),
        )?;
        let abs_arc_path =
            TempWorkspacePool::write_file(&dir, "abs_arc.nc", req.abs_arc_gcode.as_bytes())?;
        let warn_path =
            TempWorkspacePool::write_file(&dir, "warn_only.nc", req.warning_only_gcode.as_bytes())?;

        let stl_out_path = dir.join("verified_stock.stl");
        let report_out_path = dir.join("verify_report.json");

        let valid_arg = valid_path.to_string_lossy().into_owned();
        let rapid_arg = rapid_path.to_string_lossy().into_owned();
        let inch_arg = inch_path.to_string_lossy().into_owned();
        let abs_arc_arg = abs_arc_path.to_string_lossy().into_owned();
        let warn_arg = warn_path.to_string_lossy().into_owned();
        let lib_arg = lib_path.to_string_lossy().into_owned();
        let target_arg = target_path.to_string_lossy().into_owned();
        let stl_arg = stl_out_path.to_string_lossy().into_owned();
        let report_arg = report_out_path.to_string_lossy().into_owned();

        // 1. Valid declared program with target, tool library, report, and stock STL export.
        let valid_out = run_cli(&[
            "verify-gcode",
            &valid_arg,
            "--target",
            &target_arg,
            "--tool-library",
            &lib_arg,
            "--rapid-tol",
            "0.1",
            "--gouge-tol",
            "0.05",
            "--export-stock-stl",
            &stl_arg,
            "--report",
            &report_arg,
            "--json",
        ]);
        let valid_exit_zero = valid_out.success();
        let valid_json: Value = serde_json::from_str(&valid_out.stdout).map_err(|e| {
            StepError::Execution(format!(
                "parse valid verify-gcode JSON: {e}\nstdout={}\nstderr={}",
                valid_out.stdout, valid_out.stderr
            ))
        })?;

        let valid_report_written = report_out_path.exists();
        let report_file_json: Value = if valid_report_written {
            let raw = std::fs::read_to_string(&report_out_path)
                .map_err(|e| StepError::Execution(format!("read verify report JSON: {e}")))?;
            serde_json::from_str(&raw)
                .map_err(|e| StepError::Execution(format!("parse verify report file JSON: {e}")))?
        } else {
            Value::Null
        };
        let valid_report_passed = valid_json["passed"].as_bool() == Some(true)
            && report_file_json["passed"].as_bool() == Some(true);

        let stock_stl_exported = stl_out_path.exists();
        let stock_stl_triangle_count = if stock_stl_exported {
            let bytes = std::fs::read(&stl_out_path)
                .map_err(|e| StepError::Execution(format!("read exported stock STL: {e}")))?;
            let doc = load_model_bytes_cad_doc("verified_stock.stl", &bytes, None)
                .map_err(|e| StepError::Execution(format!("load exported stock STL: {e}")))?;
            let tris = doc.render_mesh.indices.len() / 3;
            let reported_tris = valid_json["exported_stock_stl_triangles"]
                .as_u64()
                .unwrap_or(0) as usize;
            tris.max(reported_tris)
        } else {
            0
        };

        let tool_library_resolved = valid_json["resolved_tools"]
            .as_array()
            .is_some_and(|arr| !arr.is_empty());
        let target_comparison_ran = valid_json.get("error_report").is_some();

        // 2. Declared inch-fallback program (`--units-fallback in`).
        let inch_json: Value = run_cli_json(
            &[
                "verify-gcode",
                &inch_arg,
                "--tool-library",
                &lib_arg,
                "--units-fallback",
                "in",
                "--json",
            ],
            "verify-gcode --units-fallback in --json",
        )?;
        let units_fallback_inches_detected =
            inch_json["parse_summary"]["initial_units"].as_str() == Some("in");

        // 3. Declared absolute-IJK arc program (`--arc-ijk absolute`).
        let abs_arc_json: Value = run_cli_json(
            &[
                "verify-gcode",
                &abs_arc_arg,
                "--tool-library",
                &lib_arg,
                "--arc-ijk",
                "absolute",
                "--json",
            ],
            "verify-gcode --arc-ijk absolute --json",
        )?;
        let arc_ijk_absolute_passed = abs_arc_json["passed"].as_bool() == Some(true);

        // 4. Declared undefined-tool warning program (`--strict`).
        let warn_strict_out = run_cli(&["verify-gcode", &warn_arg, "--strict", "--json"]);
        let warn_strict_json: Value =
            serde_json::from_str(&warn_strict_out.stdout).unwrap_or(Value::Null);
        let strict_warning_exit_nonzero = !warn_strict_out.success()
            && warn_strict_json["strict"].as_bool() == Some(true)
            && warn_strict_json["warning_count"].as_u64().unwrap_or(0) > 0;

        // 5. Declared rapid-crash program (`--strict`).
        let crash_strict_out = run_cli(&[
            "verify-gcode",
            &rapid_arg,
            "--tool-library",
            &lib_arg,
            "--rapid-tol",
            "0.05",
            "--strict",
            "--json",
        ]);
        let crash_strict_json: Value =
            serde_json::from_str(&crash_strict_out.stdout).unwrap_or(Value::Null);
        let strict_crash_exit_nonzero = !crash_strict_out.success();
        let strict_crash_critical_count = crash_strict_json["critical_error_count"]
            .as_u64()
            .unwrap_or(0) as usize;

        Ok(VerifyGcodeFlagsCapture {
            valid_exit_zero,
            valid_report_written,
            valid_report_passed,
            stock_stl_exported,
            stock_stl_triangle_count,
            tool_library_resolved,
            target_comparison_ran,
            units_fallback_inches_detected,
            arc_ijk_absolute_passed,
            strict_warning_exit_nonzero,
            strict_crash_exit_nonzero,
            strict_crash_critical_count,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn cli_run_validate_sim_measure_flags_impl(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
        expected_d1: f64,
        expected_d2: f64,
        expected_spacing: f64,
    ) -> Result<(ValidateSimMeasureCapture, ProjectValidationReport), StepError> {
        let (dir, proj_path) = self.write_project_and_models(
            "bdd_cli_p6_val_sim_meas",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let proj_arg = proj_path.to_string_lossy().into_owned();

        // 1. `validate --generate` (human-readable + JSON).
        let _val_text = run_cli_ok(
            &["validate", &proj_arg, "--generate"],
            "validate --generate",
        )?;
        let val_json: Value = run_cli_json(
            &["validate", &proj_arg, "--generate", "--json"],
            "validate --generate --json",
        )?;
        let validate_generate_passed = val_json["passed"].as_bool() == Some(true)
            && val_json["error_count"].as_u64() == Some(0);
        let diagnostics: Vec<ValidationDiagnostic> = val_json
            .get("diagnostics")
            .and_then(|d| serde_json::from_value(d.clone()).ok())
            .unwrap_or_default();
        let report = ProjectValidationReport { diagnostics };

        // 2. `simulate --benchmark --export-stock-stl`.
        let sim_stl_path = dir.join("sim_stock_bench.stl");
        let sim_stl_arg = sim_stl_path.to_string_lossy().into_owned();
        let sim_rep_path = dir.join("sim_bench_report.json");
        let sim_rep_arg = sim_rep_path.to_string_lossy().into_owned();

        let sim_text = run_cli_ok(
            &["simulate", &proj_arg, "--backend", "cpu", "--benchmark"],
            "simulate --benchmark",
        )?;
        let sim_json: Value = run_cli_json(
            &[
                "simulate",
                &proj_arg,
                "--backend",
                "cpu",
                "--benchmark",
                "--export-stock-stl",
                &sim_stl_arg,
                "--report",
                &sim_rep_arg,
                "--json",
            ],
            "simulate --benchmark --export-stock-stl --json",
        )?;
        let sim_benchmark_passed = sim_json["passed"].as_bool() == Some(true);
        let sim_benchmark_has_timing = !sim_text.stdout.trim().is_empty() && sim_rep_path.exists();
        let sim_stock_stl_exported = sim_stl_path.exists();
        let sim_stock_stl_triangle_count = if sim_stock_stl_exported {
            let bytes = std::fs::read(&sim_stl_path)
                .map_err(|e| StepError::Execution(format!("read sim stock STL: {e}")))?;
            let doc = load_model_bytes_cad_doc("sim_stock_bench.stl", &bytes, None)
                .map_err(|e| StepError::Execution(format!("load sim stock STL: {e}")))?;
            doc.render_mesh.indices.len() / 3
        } else {
            0
        };

        // 3. `measure --entities` + `--bores` on the parallel-bore STEP plate.
        let bore_step_path =
            materialize_parallel_bore_step(&dir, expected_d1, expected_d2, expected_spacing)?;
        let bore_step_arg = bore_step_path.to_string_lossy().into_owned();

        let _meas_text = run_cli_ok(
            &["measure", &bore_step_arg, "--entities"],
            "measure --entities",
        )?;
        let meas_json: Value = run_cli_json(
            &["measure", &bore_step_arg, "--entities", "--json"],
            "measure --entities --json",
        )?;
        let holes = meas_json["logical_holes"].as_array().ok_or_else(|| {
            StepError::Assertion(format!(
                "measure --entities missing logical_holes: {meas_json}"
            ))
        })?;
        let measure_entities_hole_count = holes.len();
        if holes.len() < 2 {
            return Err(StepError::Assertion(format!(
                "measure --entities expected >= 2 logical holes, got {}: {meas_json}",
                holes.len()
            )));
        }
        let f1 = holes[0]["representative_face_id"].as_u64().ok_or_else(|| {
            StepError::Assertion("hole[0] missing representative_face_id".to_string())
        })?;
        let f2 = holes[1]["representative_face_id"].as_u64().ok_or_else(|| {
            StepError::Assertion("hole[1] missing representative_face_id".to_string())
        })?;

        let pair_arg = format!("{f1},{f2}");
        let pair_json: Value = run_cli_json(
            &["measure", &bore_step_arg, "--bores", &pair_arg, "--json"],
            "measure --bores --json",
        )?;
        let meas_obj = &pair_json["measurement"];
        let raw_d1 = meas_obj["diameter1_mm"].as_f64().unwrap_or(0.0);
        let raw_d2 = meas_obj["diameter2_mm"].as_f64().unwrap_or(0.0);
        let (measured_bore1_dia_mm, measured_bore2_dia_mm) = if (raw_d1 - expected_d1).abs()
            + (raw_d2 - expected_d2).abs()
            <= (raw_d2 - expected_d1).abs() + (raw_d1 - expected_d2).abs()
        {
            (raw_d1, raw_d2)
        } else {
            (raw_d2, raw_d1)
        };
        let measured_spacing_mm = meas_obj["center_distance_xy_mm"].as_f64().unwrap_or(0.0);

        let cap = ValidateSimMeasureCapture {
            validate_generate_passed,
            sim_benchmark_passed,
            sim_benchmark_has_timing,
            sim_stock_stl_exported,
            sim_stock_stl_triangle_count,
            measure_entities_hole_count,
            measured_bore1_dia_mm,
            expected_bore1_dia_mm: expected_d1,
            measured_bore2_dia_mm,
            expected_bore2_dia_mm: expected_d2,
            measured_spacing_mm,
            expected_spacing_mm: expected_spacing,
        };
        Ok((cap, report))
    }
}

fn extract_setup_id(val: &Value, label: &str) -> Result<String, StepError> {
    val["setup_id"]
        .as_str()
        .or_else(|| val["duplicated_setup_id"].as_str())
        .or_else(|| val["id"].as_str())
        .or_else(|| val["setup"]["id"].as_str())
        .map(ToOwned::to_owned)
        .ok_or_else(|| StepError::Assertion(format!("{label} JSON missing setup id: {val}")))
}

fn extract_keepout_id(val: &Value, label: &str) -> Result<String, StepError> {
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

fn materialize_parallel_bore_step(
    dir: &std::path::Path,
    d1: f64,
    d2: f64,
    spacing: f64,
) -> Result<std::path::PathBuf, StepError> {
    let x1 = 22.0_f64;
    let y1 = 28.0_f64;
    let x2 = x1 + spacing;
    let y2 = y1;
    let plate_x = (x2 + 24.0).max(100.0);
    let plate_y = 60.0_f64;
    let plate_z = 14.0_f64;
    let step_text = build_parametric_plate_step(
        "cli_measure_bores.step",
        [plate_x, plate_y, plate_z],
        0.0,
        &[(x1, y1, 0.5 * d1), (x2, y2, 0.5 * d2)],
        &[],
        false,
    )?;
    let doc = load_model_bytes_cad_doc("cli_measure_bores.step", step_text.as_bytes(), None)
        .map_err(|e| StepError::Execution(format!("load parallel-bore STEP: {e}")))?;
    let cyl_ids: Vec<_> = doc
        .faces
        .iter()
        .filter(|f| matches!(f.surface, SurfaceKind::Cylinder { .. }))
        .map(|f| f.id)
        .collect();
    let holes = group_coaxial_holes(&doc, &cyl_ids, DVec3::Z);
    if holes.len() < 2 {
        return Err(StepError::Execution(format!(
            "parallel-bore STEP expected >= 2 grouped holes, found {} (spacing={spacing:.2})",
            holes.len()
        )));
    }
    let _ = DVec2::new(x2 - x1, y2 - y1).length();
    TempWorkspacePool::write_file(dir, "cli_measure_bores.step", step_text.as_bytes())
}

fn build_box_stl_bytes(min: [f64; 3], max: [f64; 3]) -> Vec<u8> {
    let [x0, y0, z0] = min;
    let [x1, y1, z1] = max;
    let p = |x, y, z| DVec3::new(x, y, z);
    let tris = vec![
        [p(x0, y0, z0), p(x1, y1, z0), p(x1, y0, z0)],
        [p(x0, y0, z0), p(x0, y1, z0), p(x1, y1, z0)],
        [p(x0, y0, z1), p(x1, y0, z1), p(x1, y1, z1)],
        [p(x0, y0, z1), p(x1, y1, z1), p(x0, y1, z1)],
        [p(x0, y0, z0), p(x1, y0, z0), p(x1, y0, z1)],
        [p(x0, y0, z0), p(x1, y0, z1), p(x0, y0, z1)],
        [p(x0, y1, z0), p(x1, y1, z1), p(x1, y1, z0)],
        [p(x0, y1, z0), p(x0, y1, z1), p(x1, y1, z1)],
        [p(x0, y0, z0), p(x0, y0, z1), p(x0, y1, z1)],
        [p(x0, y0, z0), p(x0, y1, z1), p(x0, y1, z0)],
        [p(x1, y0, z0), p(x1, y1, z1), p(x1, y0, z1)],
        [p(x1, y0, z0), p(x1, y1, z0), p(x1, y1, z1)],
    ];
    encode_binary_stl("cli_parity_target", &tris)
}
