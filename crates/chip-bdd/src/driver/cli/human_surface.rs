//! Honest CLI human-readable terminal output, negative error-exit, and custom fixture
//! persistence implementations on [`CliDriver`] for
//! `behavior/automation/cli_human_output_and_errors.feature` (`p45-m5`).

use std::{collections::BTreeMap, path::Path};

use chip_project::ProjectDocument;
use serde_json::Value;

use crate::{
    driver::{
        CliCustomFixtureLifecycleCapture, CliErrorExitRecord, CliHumanOutputRecord,
        TempWorkspacePool,
        cli::{CliDriver, reload_project, run_cli, run_cli_json, run_cli_ok},
    },
    registry::StepError,
    steps::params::{CliErrorCase, CliHumanCatalogCmd, CliHumanInspectCmd, CliHumanPipelineCmd},
};

impl CliDriver {
    pub(super) fn cli_run_human_inspect_cmd_impl(
        &mut self,
        cmd: CliHumanInspectCmd,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliHumanOutputRecord, StepError> {
        let (dir, proj_path) = self.write_project_and_models(
            "bdd_cli_human_inspect",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let proj_arg = proj_path.to_string_lossy().into_owned();

        let step_rel = project
            .primary_part_model()
            .map(|m| m.path.clone())
            .filter(|p| !p.trim().is_empty())
            .unwrap_or_else(|| "part.step".to_string());
        let step_path = dir.join(&step_rel);
        let step_arg = step_path.to_string_lossy().into_owned();

        let op_id = project
            .setups
            .first()
            .and_then(|s| s.operations.first())
            .map(|o| o.id.clone())
            .unwrap_or_else(|| "op_1".to_string());

        let (label, out) = match cmd {
            CliHumanInspectCmd::Inspect => (
                "inspect",
                run_cli_ok(&["inspect", &step_arg], "inspect (human)")?,
            ),
            CliHumanInspectCmd::SetupInspect => (
                "setup inspect",
                run_cli_ok(
                    &["setup", "inspect", &proj_arg, "--setup", "0"],
                    "setup inspect (human)",
                )?,
            ),
            CliHumanInspectCmd::OpInspect => (
                "op inspect",
                run_cli_ok(
                    &["op", "inspect", &proj_arg, "--op", &op_id],
                    "op inspect (human)",
                )?,
            ),
            CliHumanInspectCmd::Measure => {
                // Exercise human-readable entity listing plus bore/pair measurement on the STEP part.
                let ent_out = run_cli_ok(
                    &["measure", &step_arg, "--entities"],
                    "measure --entities (human)",
                )?;
                let mut combined = ent_out.stdout.clone();
                let ent_json: Value = run_cli_json(
                    &["measure", &step_arg, "--entities", "--json"],
                    "measure --entities --json (for face ids)",
                )?;
                if let Some(holes) = ent_json["logical_holes"].as_array()
                    && holes.len() >= 2
                    && let (Some(f1), Some(f2)) = (
                        holes[0]["representative_face_id"].as_u64(),
                        holes[1]["representative_face_id"].as_u64(),
                    )
                {
                    let f1_s = f1.to_string();
                    let bore_out = run_cli_ok(
                        &["measure", &step_arg, "--bore", &f1_s],
                        "measure --bore (human)",
                    )?;
                    combined.push('\n');
                    combined.push_str(&bore_out.stdout);

                    let pair_s = format!("{f1},{f2}");
                    let pair_out = run_cli_ok(
                        &["measure", &step_arg, "--bores", &pair_s],
                        "measure --bores (human)",
                    )?;
                    combined.push('\n');
                    combined.push_str(&pair_out.stdout);
                }
                return Ok(CliHumanOutputRecord {
                    command_label: "measure".to_string(),
                    exit_code: ent_out.exit_code,
                    stdout: combined,
                    stderr: ent_out.stderr,
                });
            }
            CliHumanInspectCmd::Validate => (
                "validate",
                run_cli_ok(&["validate", &proj_arg, "--physics"], "validate (human)")?,
            ),
        };

        Ok(CliHumanOutputRecord {
            command_label: label.to_string(),
            exit_code: out.exit_code,
            stdout: out.stdout,
            stderr: out.stderr,
        })
    }

    pub(super) fn cli_run_human_catalog_cmd_impl(
        &mut self,
        cmd: CliHumanCatalogCmd,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliHumanOutputRecord, StepError> {
        let (dir, proj_path) = self.write_project_and_models(
            "bdd_cli_human_catalog",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let cfg_dir = dir.join("_cfg");
        std::fs::create_dir_all(&cfg_dir)
            .map_err(|e| StepError::Execution(format!("create cfg_dir: {e}")))?;
        let proj_arg = proj_path.to_string_lossy().into_owned();
        let cfg_arg = cfg_dir.to_string_lossy().into_owned();

        match cmd {
            CliHumanCatalogCmd::Tools => {
                let proj_out = run_cli_ok(
                    &["tools", "list", "--project", &proj_arg],
                    "tools list --project (human)",
                )?;
                let global_out = run_cli_ok(
                    &["tools", "list", "--config-dir", &cfg_arg],
                    "tools list (global human)",
                )?;
                Ok(CliHumanOutputRecord {
                    command_label: "tools list".to_string(),
                    exit_code: proj_out.exit_code,
                    stdout: format!("{}\n{}", proj_out.stdout, global_out.stdout),
                    stderr: proj_out.stderr,
                })
            }
            CliHumanCatalogCmd::Machines => {
                let list_out = run_cli_ok(
                    &["machines", "list", "--config-dir", &cfg_arg],
                    "machines list (human)",
                )?;
                let insp_out = run_cli_ok(
                    &["machines", "inspect", "generic", "--config-dir", &cfg_arg],
                    "machines inspect (human)",
                )?;
                Ok(CliHumanOutputRecord {
                    command_label: "machines list".to_string(),
                    exit_code: list_out.exit_code,
                    stdout: format!("{}\n{}", list_out.stdout, insp_out.stdout),
                    stderr: list_out.stderr,
                })
            }
            CliHumanCatalogCmd::Posts => {
                let list_out = run_cli_ok(
                    &["posts", "list", "--config-dir", &cfg_arg],
                    "posts list (human)",
                )?;
                let insp_out = run_cli_ok(
                    &["posts", "inspect", "grbl", "--config-dir", &cfg_arg],
                    "posts inspect (human)",
                )?;
                Ok(CliHumanOutputRecord {
                    command_label: "posts list".to_string(),
                    exit_code: list_out.exit_code,
                    stdout: format!("{}\n{}", list_out.stdout, insp_out.stdout),
                    stderr: list_out.stderr,
                })
            }
            CliHumanCatalogCmd::Materials => {
                let out = run_cli_ok(&["tools", "materials"], "tools materials (human)")?;
                Ok(CliHumanOutputRecord {
                    command_label: "tools materials".to_string(),
                    exit_code: out.exit_code,
                    stdout: out.stdout,
                    stderr: out.stderr,
                })
            }
            CliHumanCatalogCmd::Samples => {
                let help_out = run_cli_ok(
                    &["generate-sample-step", "--help"],
                    "generate-sample-step --help",
                )?;
                let sample_out_path = dir.join("catalog_sample.step");
                let sample_proj_path = dir.join("catalog_sample.chip.toml");
                let sample_arg = sample_out_path.to_string_lossy().into_owned();
                let sample_proj_arg = sample_proj_path.to_string_lossy().into_owned();
                let gen_out = run_cli_ok(
                    &[
                        "generate-sample-step",
                        &sample_arg,
                        "--tutorial",
                        "01-facing",
                        "--project-out",
                        &sample_proj_arg,
                    ],
                    "generate-sample-step --tutorial 01-facing",
                )?;
                Ok(CliHumanOutputRecord {
                    command_label: "samples list".to_string(),
                    exit_code: help_out.exit_code,
                    stdout: format!("{}\n{}", help_out.stdout, gen_out.stdout),
                    stderr: help_out.stderr,
                })
            }
        }
    }

    pub(super) fn cli_run_human_pipeline_cmd_impl(
        &mut self,
        cmd: CliHumanPipelineCmd,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
        gcode_text: Option<&str>,
    ) -> Result<CliHumanOutputRecord, StepError> {
        let (dir, proj_path) = self.write_project_and_models(
            "bdd_cli_human_pipeline",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let proj_arg = proj_path.to_string_lossy().into_owned();

        let (label, out) = match cmd {
            CliHumanPipelineCmd::Generate => (
                "generate",
                run_cli_ok(&["generate", &proj_arg], "generate (human)")?,
            ),
            CliHumanPipelineCmd::Sim => (
                "simulate",
                run_cli_ok(
                    &["simulate", &proj_arg, "--backend", "cpu"],
                    "simulate (human)",
                )?,
            ),
            CliHumanPipelineCmd::Advisor => (
                "advisor check",
                run_cli_ok(&["advisor", "check", &proj_arg], "advisor check (human)")?,
            ),
            CliHumanPipelineCmd::VerifyGcode => {
                let gcode = gcode_text.ok_or_else(|| {
                    StepError::MissingState("external G-code program for verify-gcode".to_string())
                })?;
                let nc_path =
                    TempWorkspacePool::write_file(&dir, "human_valid.nc", gcode.as_bytes())?;
                let nc_arg = nc_path.to_string_lossy().into_owned();
                (
                    "verify-gcode",
                    run_cli_ok(&["verify-gcode", &nc_arg], "verify-gcode (human)")?,
                )
            }
            CliHumanPipelineCmd::Post => {
                let out_dir = dir.join("gcode_out");
                let out_arg = out_dir.to_string_lossy().into_owned();
                (
                    "build",
                    run_cli_ok(&["build", &proj_arg, "-o", &out_arg], "build (human)")?,
                )
            }
        };

        Ok(CliHumanOutputRecord {
            command_label: label.to_string(),
            exit_code: out.exit_code,
            stdout: out.stdout,
            stderr: out.stderr,
        })
    }

    pub(super) fn cli_run_error_case_impl(
        &mut self,
        case: CliErrorCase,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliErrorExitRecord, StepError> {
        let (dir, proj_path) = self.write_project_and_models(
            "bdd_cli_error_case",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let cfg_dir = dir.join("_cfg");
        std::fs::create_dir_all(&cfg_dir)
            .map_err(|e| StepError::Execution(format!("create cfg_dir: {e}")))?;
        let proj_arg = proj_path.to_string_lossy().into_owned();
        let cfg_arg = cfg_dir.to_string_lossy().into_owned();
        let missing_proj = dir.join("does_not_exist_job.chip.toml");
        let missing_arg = missing_proj.to_string_lossy().into_owned();

        let (label, out) = match case {
            CliErrorCase::MissingProjectFile => {
                ("validate <missing>", run_cli(&["validate", &missing_arg]))
            }
            CliErrorCase::UnknownSetupId => (
                "setup inspect --setup unknown",
                run_cli(&[
                    "setup",
                    "inspect",
                    &proj_arg,
                    "--setup",
                    "no_such_setup_999",
                ]),
            ),
            CliErrorCase::UnknownOperationId => (
                "op inspect --op unknown",
                run_cli(&["op", "inspect", &proj_arg, "--op", "no_such_op_999"]),
            ),
            CliErrorCase::UnknownToolId => (
                "tools inspect unknown",
                run_cli(&[
                    "tools",
                    "inspect",
                    "no_such_tool_999",
                    "--project",
                    &proj_arg,
                ]),
            ),
            CliErrorCase::UnknownMachineId => (
                "machines inspect unknown",
                run_cli(&[
                    "machines",
                    "inspect",
                    "no_such_machine_999",
                    "--config-dir",
                    &cfg_arg,
                ]),
            ),
            CliErrorCase::UnknownPostId => (
                "posts inspect unknown",
                run_cli(&[
                    "posts",
                    "inspect",
                    "no_such_post_999",
                    "--config-dir",
                    &cfg_arg,
                ]),
            ),
        };

        Ok(CliErrorExitRecord {
            command_label: label.to_string(),
            exit_code: out.exit_code,
            stdout: out.stdout,
            stderr: out.stderr,
        })
    }

    pub(super) fn cli_add_custom_fixture_model_impl(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
        fixture_path: &Path,
    ) -> Result<CliCustomFixtureLifecycleCapture, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_cli_custom_fixture_add",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let proj_arg = proj_path.to_string_lossy().into_owned();
        let fix_arg = fixture_path.to_string_lossy().into_owned();

        let add_out = run_cli_ok(
            &[
                "workholding",
                "add-model",
                &proj_arg,
                &fix_arg,
                "--setup",
                "0",
                "--name",
                "Custom Fixture Mesh",
                "--offset",
                "0,0,-8",
                "--clearance",
                "1.5",
            ],
            "workholding add-model (human)",
        )?;
        let after_add = reload_project(&proj_path, "after CLI workholding add-model")?;
        let added_fixture_id = after_add
            .setups
            .first()
            .and_then(|s| s.fixtures.last())
            .map(|f| f.id.clone())
            .unwrap_or_default();
        let persisted_after_add = !added_fixture_id.is_empty()
            && after_add
                .setups
                .first()
                .is_some_and(|s| s.fixtures.iter().any(|f| f.id == added_fixture_id))
            && after_add.models.iter().any(|m| !m.role.is_part());

        let list_out = run_cli_ok(
            &["workholding", "list", &proj_arg, "--setup", "0"],
            "workholding list (human)",
        )?;
        let listed_in_human_output =
            !added_fixture_id.is_empty() && list_out.stdout.contains(&added_fixture_id);

        *project = after_add;

        Ok(CliCustomFixtureLifecycleCapture {
            added_fixture_id,
            add_exit_zero: add_out.success(),
            add_stdout_human: add_out.stdout,
            persisted_after_add,
            listed_in_human_output,
            remove_exit_zero: false,
            remove_stdout_human: String::new(),
            cleared_after_remove: false,
        })
    }

    pub(super) fn cli_remove_workholding_fixture_impl(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
        capture: &mut CliCustomFixtureLifecycleCapture,
    ) -> Result<(), StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_cli_custom_fixture_rm",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let proj_arg = proj_path.to_string_lossy().into_owned();
        let fix_id = capture.added_fixture_id.clone();

        let rm_out = run_cli_ok(
            &[
                "workholding",
                "remove",
                &proj_arg,
                "--setup",
                "0",
                "--id",
                &fix_id,
            ],
            "workholding remove (human)",
        )?;
        let after_rm = reload_project(&proj_path, "after CLI workholding remove")?;
        capture.remove_exit_zero = rm_out.success();
        capture.remove_stdout_human = rm_out.stdout;
        capture.cleared_after_remove = after_rm
            .setups
            .first()
            .is_some_and(|s| s.fixtures.iter().all(|f| f.id != fix_id));
        *project = after_rm;
        Ok(())
    }
}
