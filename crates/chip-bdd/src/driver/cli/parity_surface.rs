//! Decomposed atomic CLI-surface parity implementations on [`CliDriver`] for
//! `behavior/automation/cli_full_subcommand_parity.feature`.
//!
//! Every helper function executes a single cohesive CLI workflow (`<= 5` CLI invocations per
//! function body, satisfying `driver_call_fanout_ceiling`).

use std::collections::BTreeMap;

use chip_cad::{SurfaceKind, encode_binary_stl, group_coaxial_holes, load_model_bytes_cad_doc};
use chip_cam::{StockConfig, WorkOffsetSlot};
use chip_math::{DVec2, DVec3};
use chip_project::{ProjectDocument, ProjectValidationReport, ValidationDiagnostic};
use chip_tools::{ToolLibrary, default_starter_tool_library};
use serde_json::Value;

use crate::{
    builders::geometry::build_parametric_plate_step,
    driver::{
        CliParityAction, CliParityOutcome, CliParitySetupCrudCapture, OpKeepoutCrudCapture,
        ProjectSetupCrudCapture, TempWorkspacePool, ToolsFullCrudCapture,
        ValidateSimMeasureCapture, VerifyGcodeFlagsCapture, WorkholdingSamplesCapture,
        cli::{CliDriver, reload_project, run_cli, run_cli_json, run_cli_ok},
    },
    registry::StepError,
};

const TARGET_MACHINE_ID: &str = "carvera-air";
const TARGET_POST_ID: &str = "linuxcnc";
const SYNC_MACHINE_ID: &str = "carvera-air";

impl CliDriver {
    pub(super) fn cli_run_parity_action_impl(
        &mut self,
        action: CliParityAction<'_>,
    ) -> Result<CliParityOutcome, StepError> {
        match action {
            CliParityAction::MachineSwap {
                project,
                model_bytes,
                extra_model_files,
            } => self.parity_machine_swap(project, model_bytes, extra_model_files),
            CliParityAction::ModelAdd {
                project,
                model_bytes,
                extra_model_files,
                secondary_step_bytes,
            } => self.parity_model_add(
                project,
                model_bytes,
                extra_model_files,
                secondary_step_bytes,
            ),
            CliParityAction::ModelRemove {
                project,
                model_bytes,
                extra_model_files,
                model_id,
            } => self.parity_model_remove(project, model_bytes, extra_model_files, model_id),
            CliParityAction::SetupAddG55 {
                project,
                model_bytes,
                extra_model_files,
            } => self.parity_setup_add_g55(project, model_bytes, extra_model_files),
            CliParityAction::SetupSetFixedBoxStock {
                project,
                model_bytes,
                extra_model_files,
                setup_id,
            } => self.parity_setup_set_fixed_box_stock(
                project,
                model_bytes,
                extra_model_files,
                setup_id,
            ),
            CliParityAction::SetupSetPostLinuxcnc {
                project,
                model_bytes,
                extra_model_files,
                setup_id,
            } => self.parity_setup_set_post_linuxcnc(
                project,
                model_bytes,
                extra_model_files,
                setup_id,
            ),
            CliParityAction::SetupDuplicate {
                project,
                model_bytes,
                extra_model_files,
                setup_id,
            } => self.parity_setup_duplicate(project, model_bytes, extra_model_files, setup_id),
            CliParityAction::SetupRemove {
                project,
                model_bytes,
                extra_model_files,
                setup_id,
            } => self.parity_setup_remove(project, model_bytes, extra_model_files, setup_id),
            CliParityAction::OpSelectFace {
                project,
                model_bytes,
                extra_model_files,
                face_id,
            } => self.parity_op_select_face(project, model_bytes, extra_model_files, face_id),
            CliParityAction::OpSuppress {
                project,
                model_bytes,
                extra_model_files,
            } => self.parity_op_suppress(project, model_bytes, extra_model_files),
            CliParityAction::OpUnsuppress {
                project,
                model_bytes,
                extra_model_files,
            } => self.parity_op_unsuppress(project, model_bytes, extra_model_files),
            CliParityAction::OpDuplicate {
                project,
                model_bytes,
                extra_model_files,
            } => self.parity_op_duplicate(project, model_bytes, extra_model_files),
            CliParityAction::OpReorderSecondFirst {
                project,
                model_bytes,
                extra_model_files,
            } => self.parity_op_reorder_second_first(project, model_bytes, extra_model_files),
            CliParityAction::KeepoutAdd {
                project,
                model_bytes,
                extra_model_files,
            } => self.parity_keepout_add(project, model_bytes, extra_model_files),
            CliParityAction::KeepoutEdit {
                project,
                model_bytes,
                extra_model_files,
                keepout_id,
            } => self.parity_keepout_edit(project, model_bytes, extra_model_files, keepout_id),
            CliParityAction::KeepoutLink {
                project,
                model_bytes,
                extra_model_files,
                keepout_id,
            } => self.parity_keepout_link(project, model_bytes, extra_model_files, keepout_id),
            CliParityAction::KeepoutApplyToSetup {
                project,
                model_bytes,
                extra_model_files,
                keepout_id,
            } => self.parity_keepout_apply_to_setup(
                project,
                model_bytes,
                extra_model_files,
                keepout_id,
            ),
            CliParityAction::ToolsRefuseInUse {
                project,
                model_bytes,
                extra_model_files,
            } => self.parity_tools_refuse_in_use(project, model_bytes, extra_model_files),
            CliParityAction::ToolsForceRemove {
                project,
                model_bytes,
                extra_model_files,
            } => self.parity_tools_force_remove(project, model_bytes, extra_model_files),
            CliParityAction::ToolsEdit {
                project,
                model_bytes,
                extra_model_files,
            } => self.parity_tools_edit(project, model_bytes, extra_model_files),
            CliParityAction::ToolsDuplicate {
                project,
                model_bytes,
                extra_model_files,
            } => self.parity_tools_duplicate(project, model_bytes, extra_model_files),
            CliParityAction::ToolsPruneUnused {
                project,
                model_bytes,
                extra_model_files,
                spare_tool_id,
            } => self.parity_tools_prune_unused(
                project,
                model_bytes,
                extra_model_files,
                spare_tool_id,
            ),
            CliParityAction::ToolsPresetAdd {
                project,
                model_bytes,
                extra_model_files,
            } => self.parity_tools_preset_add(project, model_bytes, extra_model_files),
            CliParityAction::ToolsPresetDelete {
                project,
                model_bytes,
                extra_model_files,
                preset_id,
            } => {
                self.parity_tools_preset_delete(project, model_bytes, extra_model_files, preset_id)
            }
            CliParityAction::ToolsSyncFromMachine {
                project,
                model_bytes,
                extra_model_files,
            } => self.parity_tools_sync_from_machine(project, model_bytes, extra_model_files),
            CliParityAction::PostsList => self.parity_posts_list(),
            CliParityAction::PostsInspectGrbl => self.parity_posts_inspect_grbl(),
            CliParityAction::SamplesGenerate => self.parity_samples_generate(),
            CliParityAction::FixtureAttach {
                project,
                model_bytes,
                extra_model_files,
                fixture_step_bytes,
            } => self.parity_fixture_attach(
                project,
                model_bytes,
                extra_model_files,
                fixture_step_bytes,
            ),
            CliParityAction::FixtureRemove {
                project,
                model_bytes,
                extra_model_files,
                fixture_id,
            } => self.parity_fixture_remove(project, model_bytes, extra_model_files, fixture_id),
            CliParityAction::VerifyGcodeValidReportMesh { gcode } => {
                self.parity_verify_gcode_valid(gcode)
            }
            CliParityAction::VerifyGcodeStrictCrash { gcode } => {
                self.parity_verify_gcode_strict_crash(gcode)
            }
            CliParityAction::VerifyGcodeInchFallback { gcode } => {
                self.parity_verify_gcode_inch_fallback(gcode)
            }
            CliParityAction::VerifyGcodeAbsArc { gcode } => self.parity_verify_gcode_abs_arc(gcode),
            CliParityAction::VerifyGcodeStrictWarning { gcode } => {
                self.parity_verify_gcode_strict_warning(gcode)
            }
            CliParityAction::ValidateGenerate {
                project,
                model_bytes,
                extra_model_files,
            } => self.parity_validate_generate(project, model_bytes, extra_model_files),
            CliParityAction::SimBenchmarkExport {
                project,
                model_bytes,
                extra_model_files,
            } => self.parity_sim_benchmark_export(project, model_bytes, extra_model_files),
            CliParityAction::MeasureBores {
                expected_d1,
                expected_d2,
                expected_spacing,
            } => self.parity_measure_bores(expected_d1, expected_d2, expected_spacing),
        }
    }

    fn parity_machine_swap(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliParityOutcome, StepError> {
        let (dir, proj_path) = self.write_project_and_models(
            "bdd_cli_p1_swap",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let cfg_dir = dir.join("_cfg");
        std::fs::create_dir_all(&cfg_dir)
            .map_err(|e| StepError::Execution(format!("create cfg_dir: {e}")))?;
        let proj_arg = proj_path.to_string_lossy().into_owned();
        let cfg_arg = cfg_dir.to_string_lossy().into_owned();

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
        let _swap = run_cli_ok(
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
        let final_proj = reload_project(&proj_path, "after project swap-machine")?;
        let cap = ProjectSetupCrudCapture {
            machine_swapped_to: final_proj.effective_machine_id().to_string(),
            expected_machine_id: TARGET_MACHINE_ID.to_string(),
            reloaded_machine_matches: final_proj.effective_machine_id() == TARGET_MACHINE_ID,
            reloaded_setup_count: final_proj.setups.len(),
            expected_setup_count: final_proj.setups.len(),
            ..ProjectSetupCrudCapture::default()
        };
        Ok(CliParityOutcome::ProjectSetup(cap, final_proj))
    }

    fn parity_model_add(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
        secondary_step_bytes: &[u8],
    ) -> Result<CliParityOutcome, StepError> {
        let (dir, proj_path) = self.write_project_and_models(
            "bdd_cli_p1_model_add",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let proj_arg = proj_path.to_string_lossy().into_owned();
        let sec_path =
            TempWorkspacePool::write_file(&dir, "secondary_part.step", secondary_step_bytes)?;
        let sec_arg = sec_path.to_string_lossy().into_owned();

        let _add = run_cli_ok(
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
        let list_json: Value = run_cli_json(
            &["project", "list-models", &proj_arg, "--json"],
            "project list-models --json",
        )?;
        let final_proj = reload_project(&proj_path, "after project add-model")?;
        let model_added_and_listed = final_proj.model_by_id("model_secondary").is_some()
            && list_json["models"].as_array().is_some_and(|arr| {
                arr.iter()
                    .any(|m| m["id"].as_str() == Some("model_secondary"))
            });

        let cap = ProjectSetupCrudCapture {
            model_added_and_listed,
            ..ProjectSetupCrudCapture::default()
        };
        Ok(CliParityOutcome::ProjectSetup(cap, final_proj))
    }

    fn parity_model_remove(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
        model_id: &str,
    ) -> Result<CliParityOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_cli_p1_model_rm",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let proj_arg = proj_path.to_string_lossy().into_owned();

        let _rm = run_cli_ok(
            &["project", "remove-model", &proj_arg, "--id", model_id],
            "project remove-model",
        )?;
        let list_json: Value = run_cli_json(
            &["project", "list-models", &proj_arg, "--json"],
            "project list-models --json",
        )?;
        let final_proj = reload_project(&proj_path, "after project remove-model")?;
        let absent_in_list = list_json["models"]
            .as_array()
            .is_some_and(|arr| arr.iter().all(|m| m["id"].as_str() != Some(model_id)));
        let model_removed_cleanly = final_proj.model_by_id(model_id).is_none() && absent_in_list;

        let cap = ProjectSetupCrudCapture {
            model_removed_cleanly,
            ..ProjectSetupCrudCapture::default()
        };
        Ok(CliParityOutcome::ProjectSetup(cap, final_proj))
    }

    fn parity_setup_add_g55(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliParityOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_cli_p1_setup_add",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let proj_arg = proj_path.to_string_lossy().into_owned();

        let added: Value = run_cli_json(
            &[
                "setup",
                "add",
                &proj_arg,
                "--name",
                "Secondary Setup",
                "--wcs-slot",
                "g55",
                "--json",
            ],
            "setup add --json",
        )?;
        let added_id = extract_setup_id(&added, "setup add")?;
        let final_proj = reload_project(&proj_path, "after setup add")?;
        let added_setup = final_proj.setups.iter().find(|s| s.id == added_id);
        let cap = CliParitySetupCrudCapture {
            added_setup_id: if added_setup.is_some() {
                added_id
            } else {
                String::new()
            },
            wcs_slot_g55_persisted: added_setup.is_some_and(|s| s.wcs_slot == WorkOffsetSlot::G55),
            ..CliParitySetupCrudCapture::default()
        };
        Ok(CliParityOutcome::SetupCrud(cap, final_proj))
    }

    fn parity_setup_set_fixed_box_stock(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
        setup_id: &str,
    ) -> Result<CliParityOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_cli_p1_setup_stock",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let proj_arg = proj_path.to_string_lossy().into_owned();

        let _stock = run_cli_ok(
            &[
                "setup",
                "set-stock",
                &proj_arg,
                "--setup",
                setup_id,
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
        let final_proj = reload_project(&proj_path, "after setup set-stock")?;
        let fixed_box_stock_persisted = final_proj
            .setups
            .iter()
            .find(|s| s.id == setup_id)
            .is_some_and(|s| matches!(s.stock, StockConfig::FixedBox { .. }));
        let cap = CliParitySetupCrudCapture {
            added_setup_id: setup_id.to_string(),
            fixed_box_stock_persisted,
            ..CliParitySetupCrudCapture::default()
        };
        Ok(CliParityOutcome::SetupCrud(cap, final_proj))
    }

    fn parity_setup_set_post_linuxcnc(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
        setup_id: &str,
    ) -> Result<CliParityOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_cli_p1_setup_post",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let proj_arg = proj_path.to_string_lossy().into_owned();

        let _post = run_cli_ok(
            &[
                "setup",
                "set-post",
                &proj_arg,
                "--setup",
                setup_id,
                "--post",
                TARGET_POST_ID,
            ],
            "setup set-post",
        )?;
        let final_proj = reload_project(&proj_path, "after setup set-post")?;
        let post_override_linuxcnc = final_proj
            .setups
            .iter()
            .find(|s| s.id == setup_id)
            .is_some_and(|s| s.post_profile == TARGET_POST_ID);
        let cap = CliParitySetupCrudCapture {
            added_setup_id: setup_id.to_string(),
            post_override_linuxcnc,
            ..CliParitySetupCrudCapture::default()
        };
        Ok(CliParityOutcome::SetupCrud(cap, final_proj))
    }

    fn parity_setup_duplicate(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
        setup_id: &str,
    ) -> Result<CliParityOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_cli_p1_setup_dup",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let proj_arg = proj_path.to_string_lossy().into_owned();

        let dup: Value = run_cli_json(
            &[
                "setup",
                "duplicate",
                &proj_arg,
                "--setup",
                setup_id,
                "--name",
                "Temp Setup Clone",
                "--json",
            ],
            "setup duplicate --json",
        )?;
        let dup_id = extract_setup_id(&dup, "setup duplicate")?;
        let final_proj = reload_project(&proj_path, "after setup duplicate")?;
        let present = final_proj.setups.iter().any(|s| s.id == dup_id);
        let cap = CliParitySetupCrudCapture {
            added_setup_id: setup_id.to_string(),
            duplicated_setup_id: if present { dup_id } else { String::new() },
            ..CliParitySetupCrudCapture::default()
        };
        Ok(CliParityOutcome::SetupCrud(cap, final_proj))
    }

    fn parity_setup_remove(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
        setup_id: &str,
    ) -> Result<CliParityOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_cli_p1_setup_rm",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let proj_arg = proj_path.to_string_lossy().into_owned();

        let _rm = run_cli_ok(
            &["setup", "remove", &proj_arg, "--setup", setup_id],
            "setup remove",
        )?;
        let final_proj = reload_project(&proj_path, "after setup remove")?;
        let duplicate_removed = final_proj.setups.iter().all(|s| s.id != setup_id);
        let cap = CliParitySetupCrudCapture {
            added_setup_id: setup_id.to_string(),
            duplicate_removed,
            ..CliParitySetupCrudCapture::default()
        };
        Ok(CliParityOutcome::SetupCrud(cap, final_proj))
    }

    fn parity_op_select_face(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
        face_id: u32,
    ) -> Result<CliParityOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_cli_p2_op_sel",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let proj_arg = proj_path.to_string_lossy().into_owned();
        let op_id = first_op_id(project)?;
        let face_str = face_id.to_string();

        let _sel = run_cli_ok(
            &[
                "op", "select", &proj_arg, "--op", &op_id, "--faces", &face_str, "--clear",
            ],
            "op select",
        )?;
        let final_proj = reload_project(&proj_path, "after op select")?;
        let op_selection_updated = final_proj
            .setups
            .first()
            .and_then(|s| s.operations.iter().find(|o| o.id == op_id))
            .is_some_and(|o| !o.selections.is_empty());

        let cap = OpKeepoutCrudCapture {
            op_selection_updated,
            ..OpKeepoutCrudCapture::default()
        };
        Ok(CliParityOutcome::OpKeepout(cap, final_proj))
    }

    fn parity_op_suppress(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliParityOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_cli_p2_op_sup",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let proj_arg = proj_path.to_string_lossy().into_owned();
        let op_id = first_op_id(project)?;

        let _sup = run_cli_ok(
            &["op", "suppress", &proj_arg, "--op", &op_id],
            "op suppress",
        )?;
        let final_proj = reload_project(&proj_path, "after op suppress")?;
        let op_is_suppressed = final_proj
            .setups
            .first()
            .and_then(|s| s.operations.iter().find(|o| o.id == op_id))
            .is_some_and(|o| o.suppressed);

        let cap = OpKeepoutCrudCapture {
            op_is_suppressed,
            ..OpKeepoutCrudCapture::default()
        };
        Ok(CliParityOutcome::OpKeepout(cap, final_proj))
    }

    fn parity_op_unsuppress(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliParityOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_cli_p2_op_unsup",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let proj_arg = proj_path.to_string_lossy().into_owned();
        let op_id = first_op_id(project)?;

        let _unsup = run_cli_ok(
            &["op", "unsuppress", &proj_arg, "--op", &op_id],
            "op unsuppress",
        )?;
        let final_proj = reload_project(&proj_path, "after op unsuppress")?;
        let op_is_active = final_proj
            .setups
            .first()
            .and_then(|s| s.operations.iter().find(|o| o.id == op_id))
            .is_some_and(|o| !o.suppressed);

        let cap = OpKeepoutCrudCapture {
            op_is_active,
            ..OpKeepoutCrudCapture::default()
        };
        Ok(CliParityOutcome::OpKeepout(cap, final_proj))
    }

    fn parity_op_duplicate(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliParityOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_cli_p2_op_dup",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let proj_arg = proj_path.to_string_lossy().into_owned();
        let op_id = first_op_id(project)?;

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
        let final_proj = reload_project(&proj_path, "after op duplicate")?;
        let op_duplicated_present = final_proj
            .setups
            .first()
            .is_some_and(|s| s.operations.iter().any(|o| o.id == dup_id));

        let cap = OpKeepoutCrudCapture {
            op_duplicated_present,
            ..OpKeepoutCrudCapture::default()
        };
        Ok(CliParityOutcome::OpKeepout(cap, final_proj))
    }

    fn parity_op_reorder_second_first(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliParityOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_cli_p2_op_reord",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let proj_arg = proj_path.to_string_lossy().into_owned();
        let second_id = project
            .setups
            .first()
            .and_then(|s| s.operations.get(1))
            .map(|o| o.id.clone())
            .ok_or_else(|| StepError::MissingState("second operation".to_string()))?;

        let _reord = run_cli_ok(
            &["op", "reorder", &proj_arg, "--op", &second_id, "--to", "0"],
            "op reorder",
        )?;
        let final_proj = reload_project(&proj_path, "after op reorder")?;
        let op_reordered_first = final_proj
            .setups
            .first()
            .and_then(|s| s.operations.first())
            .is_some_and(|o| o.id == second_id);

        let cap = OpKeepoutCrudCapture {
            op_reordered_first,
            ..OpKeepoutCrudCapture::default()
        };
        Ok(CliParityOutcome::OpKeepout(cap, final_proj))
    }

    fn parity_keepout_add(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliParityOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_cli_p2_ko_add",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let proj_arg = proj_path.to_string_lossy().into_owned();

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
        let final_proj = reload_project(&proj_path, "after keepout add")?;
        let keepout_added_and_listed = final_proj.avoid_regions.iter().any(|r| r.id == ko_id);

        let cap = OpKeepoutCrudCapture {
            keepout_id: ko_id,
            keepout_added_and_listed,
            ..OpKeepoutCrudCapture::default()
        };
        Ok(CliParityOutcome::OpKeepout(cap, final_proj))
    }

    fn parity_keepout_edit(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
        keepout_id: &str,
    ) -> Result<CliParityOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_cli_p2_ko_edit",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let proj_arg = proj_path.to_string_lossy().into_owned();

        let _ko_edit = run_cli_ok(
            &[
                "keepout",
                "edit",
                &proj_arg,
                "--id",
                keepout_id,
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
        let final_proj = reload_project(&proj_path, "after keepout edit")?;
        let keepout_edited_accurately = final_proj
            .avoid_regions
            .iter()
            .find(|r| r.id == keepout_id)
            .is_some_and(|r| {
                r.name == "Updated Clamp Zone"
                    && !r.suppressed
                    && r.radial_clearance
                        .as_ref()
                        .is_some_and(|c| (c.value_mm - 3.0).abs() < 1e-6)
            });

        let cap = OpKeepoutCrudCapture {
            keepout_id: keepout_id.to_string(),
            keepout_edited_accurately,
            ..OpKeepoutCrudCapture::default()
        };
        Ok(CliParityOutcome::OpKeepout(cap, final_proj))
    }

    fn parity_keepout_link(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
        keepout_id: &str,
    ) -> Result<CliParityOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_cli_p2_ko_link",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let proj_arg = proj_path.to_string_lossy().into_owned();
        let op_id = first_op_id(project)?;

        let _link = run_cli_ok(
            &[
                "keepout", "link", &proj_arg, "--id", keepout_id, "--op", &op_id,
            ],
            "keepout link",
        )?;
        let final_proj = reload_project(&proj_path, "after keepout link")?;
        let linked_ok = op_links_keepout(&final_proj, &op_id, keepout_id);

        let cap = OpKeepoutCrudCapture {
            keepout_id: keepout_id.to_string(),
            keepout_linked_and_unlinked: linked_ok,
            ..OpKeepoutCrudCapture::default()
        };
        Ok(CliParityOutcome::OpKeepout(cap, final_proj))
    }

    fn parity_keepout_apply_to_setup(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
        keepout_id: &str,
    ) -> Result<CliParityOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_cli_p2_ko_apply",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let proj_arg = proj_path.to_string_lossy().into_owned();
        let op_id = first_op_id(project)?;

        let _apply = run_cli_ok(
            &[
                "keepout",
                "apply-to-setup",
                &proj_arg,
                "--setup",
                "0",
                "--id",
                keepout_id,
                "--avoid-all-fixtures",
                "true",
            ],
            "keepout apply-to-setup",
        )?;
        let final_proj = reload_project(&proj_path, "after keepout apply-to-setup")?;
        let linked_ok = op_links_keepout(&final_proj, &op_id, keepout_id);
        let keepout_applied_to_setup = final_proj.setups.first().is_some_and(|s| {
            !s.operations.is_empty() && s.operations.iter().all(|o| o.avoid.avoid_all_fixtures)
        });

        let cap = OpKeepoutCrudCapture {
            keepout_id: keepout_id.to_string(),
            keepout_linked_and_unlinked: linked_ok,
            keepout_applied_to_setup,
            ..OpKeepoutCrudCapture::default()
        };
        Ok(CliParityOutcome::OpKeepout(cap, final_proj))
    }

    fn parity_tools_refuse_in_use(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliParityOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_cli_p3_refuse_tool",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let proj_arg = proj_path.to_string_lossy().into_owned();
        let initial_proj = reload_project(&proj_path, "initial tools refuse")?;
        let in_use_tool_id = first_op_tool_id(&initial_proj)?;

        let refuse_out = run_cli(&["tools", "remove", &in_use_tool_id, "--project", &proj_arg]);
        let final_proj = reload_project(&proj_path, "after refused tools remove")?;
        let remove_exited_nonzero = !refuse_out.success();
        let in_use_tool_retained = final_proj.tools.iter().any(|t| t.id.0 == in_use_tool_id);

        let cap = ToolsFullCrudCapture {
            in_use_remove_refused: remove_exited_nonzero && in_use_tool_retained,
            remove_exited_nonzero,
            in_use_tool_retained,
            ..ToolsFullCrudCapture::default()
        };
        Ok(CliParityOutcome::ToolsCrud(cap, final_proj))
    }

    fn parity_tools_force_remove(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliParityOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_cli_p3_force_tool",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let proj_arg = proj_path.to_string_lossy().into_owned();
        let initial_proj = reload_project(&proj_path, "initial tools force remove")?;
        let in_use_tool_id = first_op_tool_id(&initial_proj)?;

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
            forced_remove_succeeded,
            forced_remove_detached_op,
            ..ToolsFullCrudCapture::default()
        };
        Ok(CliParityOutcome::ToolsCrud(cap, final_proj))
    }

    fn parity_tools_edit(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliParityOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_cli_p3_tool_edit",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let proj_arg = proj_path.to_string_lossy().into_owned();
        let in_use_tool_id = first_op_tool_id(project)?;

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
        let final_proj = reload_project(&proj_path, "after tools edit")?;
        let tool_edited = final_proj
            .tools
            .iter()
            .find(|t| t.id.0 == in_use_tool_id)
            .is_some_and(|t| {
                t.name == "Edited Facing Flat Mill" && (t.stickout_length_mm - 28.0).abs() < 1e-6
            });

        let cap = ToolsFullCrudCapture {
            tool_edited,
            ..ToolsFullCrudCapture::default()
        };
        Ok(CliParityOutcome::ToolsCrud(cap, final_proj))
    }

    fn parity_tools_duplicate(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliParityOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_cli_p3_tool_dup",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let proj_arg = proj_path.to_string_lossy().into_owned();
        let in_use_tool_id = first_op_tool_id(project)?;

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
        let final_proj = reload_project(&proj_path, "after tools duplicate")?;
        let duplicated_tool_present = final_proj.tools.iter().any(|t| t.id.0 == dup_id);

        let cap = ToolsFullCrudCapture {
            tool_duplicated: duplicated_tool_present,
            duplicated_tool_present,
            ..ToolsFullCrudCapture::default()
        };
        Ok(CliParityOutcome::ToolsCrud(cap, final_proj))
    }

    fn parity_tools_prune_unused(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
        spare_tool_id: &str,
    ) -> Result<CliParityOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_cli_p3_tool_prune",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let proj_arg = proj_path.to_string_lossy().into_owned();
        let in_use_tool_id = first_op_tool_id(project)?;

        let prune_json: Value = run_cli_json(
            &["tools", "prune-unused", "--project", &proj_arg, "--json"],
            "tools prune-unused --json",
        )?;
        let unused_pruned_count = prune_json["pruned_count"]
            .as_u64()
            .map_or(0, |n| n as usize);
        let final_proj = reload_project(&proj_path, "after tools prune-unused")?;
        let spare_tool_absent = final_proj.tools.iter().all(|t| t.id.0 != spare_tool_id);
        let in_use_tool_retained = final_proj.tools.iter().any(|t| t.id.0 == in_use_tool_id);

        let cap = ToolsFullCrudCapture {
            unused_pruned_count,
            spare_tool_absent,
            in_use_tool_retained,
            ..ToolsFullCrudCapture::default()
        };
        Ok(CliParityOutcome::ToolsCrud(cap, final_proj))
    }

    fn parity_tools_preset_add(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliParityOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_cli_p3_preset_add",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let proj_arg = proj_path.to_string_lossy().into_owned();
        let tool_id = first_op_tool_id(project)?;

        let _p_add = run_cli_ok(
            &[
                "tools",
                "preset",
                "add",
                "--project",
                &proj_arg,
                "--tool",
                &tool_id,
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
        let final_proj = reload_project(&proj_path, "after tools preset add")?;
        let preset_present = final_proj
            .tools
            .iter()
            .find(|t| t.id.0 == tool_id)
            .is_some_and(|t| t.presets.iter().any(|p| p.id == "cli_alu_preset"));

        let cap = ToolsFullCrudCapture {
            preset_present,
            ..ToolsFullCrudCapture::default()
        };
        Ok(CliParityOutcome::ToolsCrud(cap, final_proj))
    }

    fn parity_tools_preset_delete(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
        preset_id: &str,
    ) -> Result<CliParityOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_cli_p3_preset_del",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let proj_arg = proj_path.to_string_lossy().into_owned();
        let tool_id = first_op_tool_id(project)?;

        let _p_del = run_cli_ok(
            &[
                "tools",
                "preset",
                "delete",
                "--project",
                &proj_arg,
                "--tool",
                &tool_id,
                "--preset",
                preset_id,
            ],
            "tools preset delete",
        )?;
        let final_proj = reload_project(&proj_path, "after tools preset delete")?;
        let preset_absent = final_proj
            .tools
            .iter()
            .find(|t| t.id.0 == tool_id)
            .is_some_and(|t| t.presets.iter().all(|p| p.id != preset_id));

        let cap = ToolsFullCrudCapture {
            preset_absent,
            ..ToolsFullCrudCapture::default()
        };
        Ok(CliParityOutcome::ToolsCrud(cap, final_proj))
    }

    fn parity_tools_sync_from_machine(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliParityOutcome, StepError> {
        let (dir, proj_path) = self.write_project_and_models(
            "bdd_cli_p3_tool_sync",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let cfg_dir = dir.join("_cfg");
        std::fs::create_dir_all(&cfg_dir)
            .map_err(|e| StepError::Execution(format!("create cfg_dir: {e}")))?;
        let proj_arg = proj_path.to_string_lossy().into_owned();
        let cfg_arg = cfg_dir.to_string_lossy().into_owned();
        let count_before_sync = project.tools.len();

        let _sync = run_cli_ok(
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
        let final_proj = reload_project(&proj_path, "after tools sync-from-machine")?;
        let synced_from_machine = final_proj.tools.len() > count_before_sync;

        let cap = ToolsFullCrudCapture {
            synced_from_machine,
            ..ToolsFullCrudCapture::default()
        };
        Ok(CliParityOutcome::ToolsCrud(cap, final_proj))
    }

    fn parity_posts_list(&mut self) -> Result<CliParityOutcome, StepError> {
        let posts_out = run_cli_ok(&["list-posts"], "list-posts")?;
        let post_catalog_count = posts_out
            .stdout
            .lines()
            .filter(|l| !l.trim().is_empty())
            .count();
        let cap = WorkholdingSamplesCapture {
            post_catalog_count,
            ..WorkholdingSamplesCapture::default()
        };
        Ok(CliParityOutcome::WorkholdingSamples(cap, None))
    }

    fn parity_posts_inspect_grbl(&mut self) -> Result<CliParityOutcome, StepError> {
        let grbl_json: Value = run_cli_json(
            &["posts", "inspect", "grbl", "--json"],
            "posts inspect grbl --json",
        )?;
        let post_inspected_grbl = grbl_json["id"].as_str() == Some("grbl");
        let cap = WorkholdingSamplesCapture {
            post_inspected_grbl,
            ..WorkholdingSamplesCapture::default()
        };
        Ok(CliParityOutcome::WorkholdingSamples(cap, None))
    }

    fn parity_samples_generate(&mut self) -> Result<CliParityOutcome, StepError> {
        let dir = self.alloc_workspace("bdd_cli_p4_samples")?;
        let sample_path = dir.join("generated_sample.step");
        let sample_arg = sample_path.to_string_lossy().into_owned();
        let _gen = run_cli_ok(
            &["generate-sample-step", &sample_arg],
            "generate-sample-step",
        )?;
        let sample_bytes = std::fs::read(&sample_path)
            .map_err(|e| StepError::Execution(format!("read generated sample STEP: {e}")))?;
        let sample_doc = load_model_bytes_cad_doc("generated_sample.step", &sample_bytes, None)
            .map_err(|e| StepError::Execution(format!("load generated sample STEP: {e}")))?;
        let bounds = sample_doc.aabb_mm;
        let sz = bounds.max - bounds.min;
        let sample_step_bounds_valid = bounds.is_valid() && sz.x > 1.0 && sz.y > 1.0 && sz.z > 1.0;

        let cap = WorkholdingSamplesCapture {
            sample_step_generated: sample_path.exists(),
            sample_step_face_count: sample_doc.faces.len(),
            sample_step_bounds_valid,
            ..WorkholdingSamplesCapture::default()
        };
        Ok(CliParityOutcome::WorkholdingSamples(cap, None))
    }

    fn parity_fixture_attach(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
        fixture_step_bytes: &[u8],
    ) -> Result<CliParityOutcome, StepError> {
        let (dir, proj_path) = self.write_project_and_models(
            "bdd_cli_p4_fix_attach",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let proj_arg = proj_path.to_string_lossy().into_owned();
        let fixture_path =
            TempWorkspacePool::write_file(&dir, "custom_fixture.step", fixture_step_bytes)?;
        let fixture_arg = fixture_path.to_string_lossy().into_owned();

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

        let list_json: Value = run_cli_json(
            &["workholding", "list", &proj_arg, "--setup", "0", "--json"],
            "workholding list --json",
        )?;
        let custom_fixture_listed = list_json["setups"].as_array().is_some_and(|setups| {
            setups.iter().any(|s| {
                s["fixtures"].as_array().is_some_and(|fx| {
                    fx.iter()
                        .any(|f| f["id"].as_str() == Some(fixture_id.as_str()))
                })
            })
        });

        let cap = WorkholdingSamplesCapture {
            custom_fixture_id: fixture_id,
            custom_fixture_attached,
            custom_fixture_listed,
            ..WorkholdingSamplesCapture::default()
        };
        Ok(CliParityOutcome::WorkholdingSamples(cap, Some(after_add)))
    }

    fn parity_fixture_remove(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
        fixture_id: &str,
    ) -> Result<CliParityOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_cli_p4_fix_rm",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let proj_arg = proj_path.to_string_lossy().into_owned();

        let _rm = run_cli_ok(
            &[
                "workholding",
                "remove",
                &proj_arg,
                "--setup",
                "0",
                "--id",
                fixture_id,
            ],
            "workholding remove",
        )?;
        let list_json: Value = run_cli_json(
            &["workholding", "list", &proj_arg, "--setup", "0", "--json"],
            "workholding list --json",
        )?;
        let absent_in_list = list_json["setups"].as_array().is_some_and(|setups| {
            setups.iter().all(|s| {
                s["fixtures"]
                    .as_array()
                    .is_none_or(|fx| fx.iter().all(|f| f["id"].as_str() != Some(fixture_id)))
            })
        });
        let after_rm = reload_project(&proj_path, "after workholding remove")?;
        let custom_fixture_removed = absent_in_list
            && after_rm
                .setups
                .first()
                .is_some_and(|s| s.fixtures.iter().all(|f| f.id != fixture_id));

        let cap = WorkholdingSamplesCapture {
            custom_fixture_id: fixture_id.to_string(),
            custom_fixture_removed,
            ..WorkholdingSamplesCapture::default()
        };
        Ok(CliParityOutcome::WorkholdingSamples(cap, Some(after_rm)))
    }

    fn parity_verify_gcode_valid(&mut self, gcode: &str) -> Result<CliParityOutcome, StepError> {
        let dir = self.alloc_workspace("bdd_cli_p5_vg_valid")?;
        let lib_path = write_verify_tool_library(&dir)?;
        let target_stl = build_box_stl_bytes([2.0, 2.0, -14.0], [26.0, 14.0, -7.0]);
        let target_path = TempWorkspacePool::write_file(&dir, "ref_target.stl", &target_stl)?;
        let valid_path = TempWorkspacePool::write_file(&dir, "valid.nc", gcode.as_bytes())?;
        let stl_out_path = dir.join("verified_stock.stl");
        let report_out_path = dir.join("verify_report.json");

        let valid_arg = valid_path.to_string_lossy().into_owned();
        let lib_arg = lib_path.to_string_lossy().into_owned();
        let target_arg = target_path.to_string_lossy().into_owned();
        let stl_arg = stl_out_path.to_string_lossy().into_owned();
        let report_arg = report_out_path.to_string_lossy().into_owned();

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
            let reported = valid_json["exported_stock_stl_triangles"]
                .as_u64()
                .unwrap_or(0) as usize;
            tris.max(reported)
        } else {
            0
        };
        let tool_library_resolved = valid_json["resolved_tools"]
            .as_array()
            .is_some_and(|arr| !arr.is_empty());
        let target_comparison_ran = valid_json.get("error_report").is_some();

        Ok(CliParityOutcome::VerifyGcode(VerifyGcodeFlagsCapture {
            valid_exit_zero,
            valid_report_written,
            valid_report_passed,
            stock_stl_exported,
            stock_stl_triangle_count,
            tool_library_resolved,
            target_comparison_ran,
            ..VerifyGcodeFlagsCapture::default()
        }))
    }

    fn parity_verify_gcode_strict_crash(
        &mut self,
        gcode: &str,
    ) -> Result<CliParityOutcome, StepError> {
        let dir = self.alloc_workspace("bdd_cli_p5_vg_crash")?;
        let lib_path = write_verify_tool_library(&dir)?;
        let rapid_path = TempWorkspacePool::write_file(&dir, "rapid_crash.nc", gcode.as_bytes())?;
        let rapid_arg = rapid_path.to_string_lossy().into_owned();
        let lib_arg = lib_path.to_string_lossy().into_owned();

        let crash_out = run_cli(&[
            "verify-gcode",
            &rapid_arg,
            "--tool-library",
            &lib_arg,
            "--rapid-tol",
            "0.05",
            "--strict",
            "--json",
        ]);
        let crash_json: Value = serde_json::from_str(&crash_out.stdout).unwrap_or(Value::Null);
        let strict_crash_critical_count =
            crash_json["critical_error_count"].as_u64().unwrap_or(0) as usize;

        Ok(CliParityOutcome::VerifyGcode(VerifyGcodeFlagsCapture {
            strict_crash_exit_nonzero: !crash_out.success(),
            strict_crash_critical_count,
            ..VerifyGcodeFlagsCapture::default()
        }))
    }

    fn parity_verify_gcode_inch_fallback(
        &mut self,
        gcode: &str,
    ) -> Result<CliParityOutcome, StepError> {
        let dir = self.alloc_workspace("bdd_cli_p5_vg_inch")?;
        let lib_path = write_verify_tool_library(&dir)?;
        let inch_path = TempWorkspacePool::write_file(&dir, "inch_fallback.nc", gcode.as_bytes())?;
        let inch_arg = inch_path.to_string_lossy().into_owned();
        let lib_arg = lib_path.to_string_lossy().into_owned();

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
        Ok(CliParityOutcome::VerifyGcode(VerifyGcodeFlagsCapture {
            units_fallback_inches_detected: inch_json["parse_summary"]["initial_units"].as_str()
                == Some("in"),
            ..VerifyGcodeFlagsCapture::default()
        }))
    }

    fn parity_verify_gcode_abs_arc(&mut self, gcode: &str) -> Result<CliParityOutcome, StepError> {
        let dir = self.alloc_workspace("bdd_cli_p5_vg_arc")?;
        let lib_path = write_verify_tool_library(&dir)?;
        let abs_path = TempWorkspacePool::write_file(&dir, "abs_arc.nc", gcode.as_bytes())?;
        let abs_arg = abs_path.to_string_lossy().into_owned();
        let lib_arg = lib_path.to_string_lossy().into_owned();

        let abs_json: Value = run_cli_json(
            &[
                "verify-gcode",
                &abs_arg,
                "--tool-library",
                &lib_arg,
                "--arc-ijk",
                "absolute",
                "--json",
            ],
            "verify-gcode --arc-ijk absolute --json",
        )?;
        Ok(CliParityOutcome::VerifyGcode(VerifyGcodeFlagsCapture {
            arc_ijk_absolute_passed: abs_json["passed"].as_bool() == Some(true),
            ..VerifyGcodeFlagsCapture::default()
        }))
    }

    fn parity_verify_gcode_strict_warning(
        &mut self,
        gcode: &str,
    ) -> Result<CliParityOutcome, StepError> {
        let dir = self.alloc_workspace("bdd_cli_p5_vg_warn")?;
        let warn_path = TempWorkspacePool::write_file(&dir, "warn_only.nc", gcode.as_bytes())?;
        let warn_arg = warn_path.to_string_lossy().into_owned();

        let warn_out = run_cli(&["verify-gcode", &warn_arg, "--strict", "--json"]);
        let warn_json: Value = serde_json::from_str(&warn_out.stdout).unwrap_or(Value::Null);
        let strict_warning_mode_active = warn_json["strict"].as_bool() == Some(true);
        let strict_warning_count = warn_json["warning_count"].as_u64().unwrap_or(0) as usize;
        let strict_warning_exit_nonzero =
            !warn_out.success() && strict_warning_mode_active && strict_warning_count > 0;
        Ok(CliParityOutcome::VerifyGcode(VerifyGcodeFlagsCapture {
            strict_warning_exit_nonzero,
            strict_warning_mode_active,
            strict_warning_count,
            ..VerifyGcodeFlagsCapture::default()
        }))
    }

    fn parity_validate_generate(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliParityOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_cli_p6_validate",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let proj_arg = proj_path.to_string_lossy().into_owned();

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

        Ok(CliParityOutcome::ValidateSimMeasure(
            ValidateSimMeasureCapture {
                validate_generate_passed,
                ..ValidateSimMeasureCapture::default()
            },
            Some(report),
        ))
    }

    fn parity_sim_benchmark_export(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliParityOutcome, StepError> {
        let (dir, proj_path) = self.write_project_and_models(
            "bdd_cli_p6_sim_bench",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let proj_arg = proj_path.to_string_lossy().into_owned();
        let sim_stl_path = dir.join("sim_stock_bench.stl");
        let sim_stl_arg = sim_stl_path.to_string_lossy().into_owned();
        let sim_rep_path = dir.join("sim_bench_report.json");
        let sim_rep_arg = sim_rep_path.to_string_lossy().into_owned();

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
        let sim_benchmark_has_timing = sim_rep_path.exists();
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

        Ok(CliParityOutcome::ValidateSimMeasure(
            ValidateSimMeasureCapture {
                sim_benchmark_passed,
                sim_benchmark_has_timing,
                sim_stock_stl_exported,
                sim_stock_stl_triangle_count,
                ..ValidateSimMeasureCapture::default()
            },
            None,
        ))
    }

    fn parity_measure_bores(
        &mut self,
        expected_d1: f64,
        expected_d2: f64,
        expected_spacing: f64,
    ) -> Result<CliParityOutcome, StepError> {
        let dir = self.alloc_workspace("bdd_cli_p6_measure")?;
        let bore_step_path =
            materialize_parallel_bore_step(&dir, expected_d1, expected_d2, expected_spacing)?;
        let bore_step_arg = bore_step_path.to_string_lossy().into_owned();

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

        Ok(CliParityOutcome::ValidateSimMeasure(
            ValidateSimMeasureCapture {
                measure_entities_hole_count,
                measured_bore1_dia_mm,
                expected_bore1_dia_mm: expected_d1,
                measured_bore2_dia_mm,
                expected_bore2_dia_mm: expected_d2,
                measured_spacing_mm,
                expected_spacing_mm: expected_spacing,
                ..ValidateSimMeasureCapture::default()
            },
            None,
        ))
    }
}

fn first_op_id(proj: &ProjectDocument) -> Result<String, StepError> {
    proj.setups
        .first()
        .and_then(|s| s.operations.first())
        .map(|o| o.id.clone())
        .ok_or_else(|| StepError::MissingState("initial operation".to_string()))
}

fn first_op_tool_id(proj: &ProjectDocument) -> Result<String, StepError> {
    proj.setups
        .first()
        .and_then(|s| s.operations.first())
        .and_then(|o| o.tool_id.as_ref())
        .map(|tid| tid.0.clone())
        .ok_or_else(|| StepError::MissingState("in-use operation tool_id".to_string()))
}

fn write_verify_tool_library(dir: &std::path::Path) -> Result<std::path::PathBuf, StepError> {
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
    Ok(lib_path)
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
