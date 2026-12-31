//! [`CliDriver`] — real `chipcutter` CLI driver (`chip_cli::run_from_args`) over scoped temp
//! project workspaces on disk.
//!
//! Exercises the real `clap` argument parser, subcommand dispatcher, exit codes, JSON/text
//! stdout/stderr, and written `.chip.toml`/`.nc`/`.ngc`/`.stl`/`.chipz`/`.tools.toml` artifacts.

/// Builds a `Vec<String>` CLI argument list from mixed `&str`, `String`, and `Display` tokens
/// (accepts either comma-separated expressions or shell-style space-separated token trees).
macro_rules! cli_args {
    ($($arg:expr),* $(,)?) => {
        ::std::vec::Vec::from([$(::std::string::ToString::to_string(&$arg)),*])
    };
    ($($arg:tt)+) => {
        ::std::vec::Vec::from([$(::std::string::ToString::to_string(&$arg)),+])
    };
}

/// Appends mixed `&str`, `String`, and `Display` tokens onto an existing `Vec<String>`.
macro_rules! push_args {
    ($vec:expr; $($arg:tt)+) => {
        $vec.extend([$(::std::string::ToString::to_string(&$arg)),+])
    };
}

mod analysis_guards;
mod bundle_sketch_mesh_ops;
mod cad_topology_picking_ops;
mod cad_vector;
mod cam_config_commands_ops;
mod cam_ops;
mod command_coverage;
mod cross_surface_parity_ops;
mod human_surface;
mod json_dto;
mod lifecycle_commands_ops;
mod mcp_automation;
mod measurement_queries_ops;
mod mesh_features_vcarve_ops;
mod models_persistence_commands_ops;
mod nesting_patterns_ops;
mod orientation_workholding;
mod parity_surface;
mod part_placement_ops;
mod portable_profiles_ops;
mod presets_and_flags;
mod project_tools_sketch_commands_ops;
mod reports_and_options;
mod sim_post_bundle;
mod surface_command_parity_ops;
mod tapered_cutters_ops;
mod tier3_surface_edits;
mod workholding;
mod workholding_placement_commands_ops;

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use chip_cad::CadDocument;
use chip_cli::CliRunOutput;
use chip_machines::{MachineDefinition, export_machine_to_path};
use chip_project::{ProjectDocument, ToolpathCache};
use serde::de::DeserializeOwned;

use crate::{
    driver::{
        BddDriver, DriverKind, DriverReloadOutcome, TempWorkspacePool, not_applicable, unsupported,
    },
    registry::StepError,
};

/// Real CLI driver invoking `chip_cli::run_from_args` inside isolated temporary workspaces.
#[derive(Debug, Default)]
pub struct CliDriver {
    workspaces: TempWorkspacePool,
    pub(super) r2_seed_dir: Option<PathBuf>,
    pub(super) r2_seed_id: Option<String>,
    cached_sim_metrics: BTreeMap<String, chip_sim::SimulationMetricsReport>,
    cached_sim_meta: BTreeMap<String, json_dto::CliCachedSimMeta>,
}

impl CliDriver {
    /// Creates a new `CliDriver` with an empty set of scoped temp directories.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub(super) fn alloc_workspace(&mut self, prefix: &str) -> Result<PathBuf, StepError> {
        self.workspaces.alloc_dir(prefix)
    }

    pub(crate) fn write_project_and_models(
        &mut self,
        prefix: &str,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: Option<&BTreeMap<String, Vec<u8>>>,
    ) -> Result<(PathBuf, PathBuf), StepError> {
        let dir = self.alloc_workspace(prefix)?;
        if let Some(files) = extra_model_files {
            for (rel_path, bytes) in files {
                if !chip_project::is_builtin_asset_uri(rel_path) {
                    TempWorkspacePool::write_file(&dir, rel_path, bytes)?;
                }
            }
        }
        if let Some((model_name, bytes)) = model_bytes {
            let model_rel = project
                .primary_part_model()
                .map_or(model_name, |m| m.path.as_str());
            if !chip_project::is_builtin_asset_uri(model_rel) {
                TempWorkspacePool::write_file(&dir, model_rel, bytes)?;
            }
        }
        let proj_path = dir.join("job.chip.toml");
        project
            .save_to_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("save temp CLI project: {e}")))?;
        Ok((dir, proj_path))
    }

    pub(super) fn alloc_config_dir(
        &mut self,
        prefix: &str,
    ) -> Result<(PathBuf, PathBuf, String), StepError> {
        let dir = self.alloc_workspace(prefix)?;
        let cfg_dir = dir.join("_cfg");
        std::fs::create_dir_all(&cfg_dir)
            .map_err(|e| StepError::Execution(format!("create cfg_dir: {e}")))?;
        let cfg_arg = cfg_dir.to_string_lossy().into_owned();
        Ok((dir, cfg_dir, cfg_arg))
    }

    /// Stages `project` + optional primary/extra models and returns `(dir, proj_path, proj_arg)`.
    pub(super) fn stage_project(
        &mut self,
        prefix: &str,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<(PathBuf, PathBuf, String), StepError> {
        let (dir, proj_path) =
            self.write_project_and_models(prefix, project, model_bytes, Some(extra_model_files))?;
        let proj_arg = proj_path.to_string_lossy().into_owned();
        Ok((dir, proj_path, proj_arg))
    }

    /// Stages `project` + optional models + isolated `_cfg` directory, returning
    /// `(dir, proj_path, proj_arg, cfg_arg)`.
    pub(super) fn stage_project_with_cfg(
        &mut self,
        prefix: &str,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<(PathBuf, PathBuf, String, String), StepError> {
        let (dir, proj_path, proj_arg) =
            self.stage_project(prefix, project, model_bytes, extra_model_files)?;
        let cfg_dir = dir.join("_cfg");
        std::fs::create_dir_all(&cfg_dir)
            .map_err(|e| StepError::Execution(format!("create cfg_dir: {e}")))?;
        let cfg_arg = cfg_dir.to_string_lossy().into_owned();
        Ok((dir, proj_path, proj_arg, cfg_arg))
    }

    pub(crate) fn write_project_and_optional_model(
        &mut self,
        prefix: &str,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<(PathBuf, PathBuf), StepError> {
        self.write_project_and_models(prefix, project, model_bytes, None)
    }

    /// Stages `project` + optional models into a temp workspace, runs `f(dir, proj_path, proj_arg)`,
    /// and returns its result.
    pub(super) fn with_project_workspace<T>(
        &mut self,
        prefix: &str,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: Option<&BTreeMap<String, Vec<u8>>>,
        f: impl FnOnce(&Path, &Path, &str) -> Result<T, StepError>,
    ) -> Result<T, StepError> {
        let (dir, proj_path) =
            self.write_project_and_models(prefix, project, model_bytes, extra_model_files)?;
        let proj_arg = proj_path.to_string_lossy().into_owned();
        f(&dir, &proj_path, &proj_arg)
    }

    /// Stages `project` + optional models into a temp workspace, runs `f(dir, proj_path, proj_arg)`,
    /// reloads `.chip.toml` into `*project`, and returns `f`'s result.
    pub(super) fn with_project_reload<T>(
        &mut self,
        prefix: &str,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: Option<&BTreeMap<String, Vec<u8>>>,
        reload_label: &str,
        f: impl FnOnce(&Path, &Path, &str) -> Result<T, StepError>,
    ) -> Result<T, StepError> {
        let (dir, proj_path) =
            self.write_project_and_models(prefix, project, model_bytes, extra_model_files)?;
        let proj_arg = proj_path.to_string_lossy().into_owned();
        let res = f(&dir, &proj_path, &proj_arg)?;
        *project = reload_project(&proj_path, reload_label)?;
        Ok(res)
    }

    /// Stages `project` + `model_files` in an isolated workspace, runs one `chipcutter ... --json`
    /// mutating CLI command, parses its JSON output (extracting `invalidated_setup_ids` /
    /// `invalidated_op_ids`), reloads the saved project while preserving unaffected op statuses,
    /// and returns the raw parsed JSON value.
    pub(super) fn run_cli_project_mutation(
        &mut self,
        prefix: &str,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        label: &str,
        build_args: impl FnOnce(&Path, &str) -> Vec<String>,
    ) -> Result<serde_json::Value, StepError> {
        let prev = crate::driver::json_dto_shared::snapshot_statuses(project);
        let (dir, proj_path) =
            self.write_project_and_models(prefix, project, None, Some(model_files))?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let owned = build_args(&dir, &proj_arg);
        let out = run_cli_ok(&owned, label)?;
        let val: serde_json::Value = parse_cli_json(&out, label)?;
        let mut reloaded = reload_project(&proj_path, label)?;
        let ds = crate::driver::json_dto_shared::json_string_set(&val, "invalidated_setup_ids");
        let do_ = crate::driver::json_dto_shared::json_string_set(&val, "invalidated_op_ids");
        crate::driver::json_dto_shared::restore_unaffected_statuses(
            &mut reloaded,
            &prev,
            &ds,
            &do_,
        );
        *project = reloaded;
        Ok(val)
    }

    /// Stages `project` + `model_files`, executes one CLI command expected to fail, reloads the
    /// on-disk project to confirm untouched state, and returns `(rejected, error_message)`.
    pub(super) fn run_cli_project_fault_probe(
        &mut self,
        prefix: &str,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        build_args: impl FnOnce(&Path, &str) -> Vec<String>,
    ) -> Result<(bool, String), StepError> {
        let (dir, proj_path) =
            self.write_project_and_models(prefix, project, None, Some(model_files))?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let owned = build_args(&dir, &proj_arg);
        let out = run_cli(&owned);
        let reloaded = reload_project(&proj_path, "fault probe reload")?;
        *project = reloaded;
        Ok((!out.success(), cli_error_text(&out)))
    }
}

/// Runs `chipcutter <args...>` in-process via `chip_cli::run_from_args`.
pub(super) fn run_cli<S: AsRef<str>>(args: &[S]) -> CliRunOutput {
    chip_cli::run_from_args(std::iter::once("chipcutter").chain(args.iter().map(AsRef::as_ref)))
}

/// Runs `chipcutter <args...>` and fails with a formatted execution error if exit status != 0.
pub(super) fn run_cli_ok<S: AsRef<str>>(
    args: &[S],
    label: &str,
) -> Result<CliRunOutput, StepError> {
    let out = run_cli(args);
    if !out.success() {
        return Err(StepError::Execution(format!(
            "`chipcutter {label}` failed (exit {}):\nstdout: {}\nstderr: {}",
            out.exit_code, out.stdout, out.stderr
        )));
    }
    Ok(out)
}

/// Deserializes JSON from `out.stdout` (used for both `run_cli_json` and commands that emit
/// structured JSON reports on non-zero exit codes, such as `validate --json` or `simulate --json`).
pub(super) fn parse_cli_json<T: DeserializeOwned>(
    out: &CliRunOutput,
    label: &str,
) -> Result<T, StepError> {
    serde_json::from_str(&out.stdout).map_err(|e| {
        StepError::Execution(format!(
            "parse `chipcutter {label}` JSON: {e}\nexit={}\nstdout:\n{}\nstderr:\n{}",
            out.exit_code, out.stdout, out.stderr
        ))
    })
}

/// Runs `chipcutter <args...>`, requires exit status 0, and deserializes stdout as `T`.
pub(super) fn run_cli_json<T: DeserializeOwned, S: AsRef<str>>(
    args: &[S],
    label: &str,
) -> Result<T, StepError> {
    let out = run_cli_ok(args, label)?;
    parse_cli_json(&out, label)
}

/// Extracts a concise error message from a failed CLI invocation (`stderr`, falling back to `stdout`).
pub(super) fn cli_error_text(out: &CliRunOutput) -> String {
    if out.stderr.trim().is_empty() {
        out.stdout.trim().to_string()
    } else {
        out.stderr.trim().to_string()
    }
}

/// Reloads a `.chip.toml` project modified on disk by a CLI command.
pub(super) fn reload_project(path: &Path, context: &str) -> Result<ProjectDocument, StepError> {
    ProjectDocument::load_from_path(path)
        .map_err(|e| StepError::Execution(format!("reload project ({context}): {e}")))
}

/// Resolves the setup ID at `setup_idx` or returns [`StepError::MissingState`].
pub(super) fn setup_id_at(
    project: &ProjectDocument,
    setup_idx: usize,
) -> Result<String, StepError> {
    project
        .setups
        .get(setup_idx)
        .map(|s| s.id.clone())
        .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx}")))
}

/// Requires raw CAD model bytes for disk-backed CLI commands that operate directly on a model file.
pub(super) fn require_model_bytes<'a>(
    model_bytes: Option<(&'a str, &'a [u8])>,
    action: &str,
) -> Result<(&'a str, &'a [u8]), StepError> {
    model_bytes
        .ok_or_else(|| unsupported(DriverKind::Cli, format!("{action} (missing model bytes)")))
}

/// Requires raw CAD model bytes whenever `project` references one or more non-built-in 3D models.
pub(crate) fn require_project_model_bytes(
    project: &ProjectDocument,
    model_bytes: Option<(&str, &[u8])>,
    extra_model_files: Option<&BTreeMap<String, Vec<u8>>>,
    action: &str,
) -> Result<(), StepError> {
    let has_disk_models = project
        .models
        .iter()
        .any(|m| !chip_project::is_builtin_asset_uri(&m.path));
    let has_any_bytes = model_bytes.is_some()
        || extra_model_files.is_some_and(|files| {
            files
                .keys()
                .any(|rel| !chip_project::is_builtin_asset_uri(rel))
        });
    if has_disk_models && !has_any_bytes {
        return Err(unsupported(
            DriverKind::Cli,
            format!("{action} (missing model bytes for 3D project)"),
        ));
    }
    Ok(())
}

/// Returns the `--machine` CLI argument for `machine` (its built-in ID, or an exported `.machine.toml`
/// path inside `dir` for custom machine definitions).
pub(super) fn machine_cli_arg(
    dir: &Path,
    machine: &MachineDefinition,
    context: &str,
) -> Result<String, StepError> {
    if machine.is_builtin {
        Ok(machine.id.clone())
    } else {
        let path = dir.join(format!("{}.machine.toml", machine.id));
        export_machine_to_path(machine, &path)
            .map_err(|e| StepError::Execution(format!("export machine ({context}): {e}")))?;
        Ok(path.to_string_lossy().into_owned())
    }
}

impl BddDriver for CliDriver {
    crate::driver::delegates::delegate_bdd_driver_core!();

    fn kind(&self) -> DriverKind {
        DriverKind::Cli
    }

    fn require_gui(&mut self, action: &str) -> Result<(), StepError> {
        Err(not_applicable(DriverKind::Cli, action))
    }

    fn require_in_process_only(&mut self, action: &str) -> Result<(), StepError> {
        Err(unsupported(DriverKind::Cli, action))
    }

    fn set_setup_part_pose(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        part_key: &chip_cad::PartKey,
        included: Option<bool>,
        transform: Option<chip_cam::SetupModelTransform>,
        model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<(), StepError> {
        let setup_id = setup_id_at(project, setup_idx)?;
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_cli_set_part_pose",
            project,
            None,
            Some(model_files),
        )?;
        let part_arg = match part_key.body_index {
            Some(bi) => format!("{}:{bi}", part_key.model_id),
            None => part_key.model_id.clone(),
        };
        let proj_arg = proj_path.to_string_lossy().into_owned();
        let mut owned_args = vec![
            "setup".to_string(),
            "set-part-pose".to_string(),
            proj_arg.clone(),
            "--setup".to_string(),
            setup_id,
            "--part".to_string(),
            part_arg,
            "-o".to_string(),
            proj_arg,
            "--json".to_string(),
        ];
        match included {
            Some(true) => owned_args.push("--include".to_string()),
            Some(false) => owned_args.push("--exclude".to_string()),
            None => {}
        }
        if let Some(xf) = transform {
            owned_args.push("--translate".to_string());
            owned_args.push(format!(
                "{},{},{}",
                xf.translate_mm[0], xf.translate_mm[1], xf.translate_mm[2]
            ));
            owned_args.push("--rotate".to_string());
            owned_args.push(format!(
                "{},{},{}",
                xf.rotate_deg[0], xf.rotate_deg[1], xf.rotate_deg[2]
            ));
        }
        let arg_refs: Vec<&str> = owned_args.iter().map(String::as_str).collect();
        let out = run_cli_ok(&arg_refs, "setup set-part-pose")?;
        let _parsed: serde_json::Value = parse_cli_json(&out, "setup set-part-pose --json")?;
        *project = reload_project(&proj_path, "setup set-part-pose")?;
        Ok(())
    }

    fn reload_project_model(
        &mut self,
        project: &mut ProjectDocument,
        model_id: &str,
        v2_file_name: &str,
        v2_bytes: &[u8],
        model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<DriverReloadOutcome, StepError> {
        let prior_statuses: BTreeMap<(String, String), chip_cam::OperationStatus> = project
            .setups
            .iter()
            .flat_map(|s| {
                s.operations
                    .iter()
                    .map(move |o| ((s.id.clone(), o.id.clone()), o.runtime_status.clone()))
            })
            .collect();
        let (dir, proj_path) = self.write_project_and_models(
            "bdd_cli_reload_model",
            project,
            None,
            Some(model_files),
        )?;
        let v2_path = TempWorkspacePool::write_file(&dir, v2_file_name, v2_bytes)?;
        let proj_out = dir.join("reloaded.chip.toml");
        let proj_arg = proj_path.to_string_lossy();
        let v2_arg = v2_path.to_string_lossy();
        let out_arg = proj_out.to_string_lossy();
        let out = run_cli_ok(
            &[
                "reload-step",
                proj_arg.as_ref(),
                "--step",
                v2_arg.as_ref(),
                "--model",
                model_id,
                "-o",
                out_arg.as_ref(),
            ],
            "reload-step --model",
        )?;
        let mut reloaded_proj = reload_project(&proj_out, "reload-step --model")?;

        // Reconstruct `CadReloadReport` and transient `OperationStatus` directly from CLI stdout:
        // only operations reported as `[REBOUND ]` or `[REPICK! ]` were invalidated by `reload-step`.
        let mut report = chip_project::CadReloadReport {
            model_id: model_id.to_string(),
            new_sha256: chip_project::compute_sha256_hex(v2_bytes),
            ..chip_project::CadReloadReport::default()
        };
        let mut rebound_op_ids = std::collections::BTreeSet::new();
        let mut repick_reasons: BTreeMap<String, String> = BTreeMap::new();
        for line in out.stdout.lines() {
            let trimmed = line.trim();
            if let Some(rest) = trimmed.strip_prefix("[REBOUND ]") {
                let rest = rest.trim();
                let (setup_name, op_part) = rest.split_once("->").unwrap_or(("", rest));
                let op_name = op_part.split('(').next().unwrap_or(op_part).trim();
                if let Some(op) = reloaded_proj
                    .setups
                    .iter()
                    .flat_map(|s| s.operations.iter())
                    .find(|o| o.name == op_name)
                {
                    rebound_op_ids.insert(op.id.clone());
                    report.rebound_dirty_count += 1;
                    report.operation_outcomes.push(
                        chip_project::OperationReloadOutcome::ReboundDirty {
                            setup_name: setup_name.trim().to_string(),
                            op_id: op.id.clone(),
                            op_name: op.name.clone(),
                            updated_indices: 1,
                        },
                    );
                }
            } else if let Some(rest) = trimmed.strip_prefix("[REPICK! ]") {
                let rest = rest.trim();
                let (setup_name, op_and_reason) = rest.split_once("->").unwrap_or(("", rest));
                let (op_name, reason) = op_and_reason
                    .split_once(':')
                    .unwrap_or((op_and_reason, "needs repick"));
                let op_name = op_name.trim();
                if let Some(op) = reloaded_proj
                    .setups
                    .iter()
                    .flat_map(|s| s.operations.iter())
                    .find(|o| o.name == op_name)
                {
                    repick_reasons.insert(op.id.clone(), reason.trim().to_string());
                    report.needs_repick_count += 1;
                    report.operation_outcomes.push(
                        chip_project::OperationReloadOutcome::NeedsRepick {
                            setup_name: setup_name.trim().to_string(),
                            op_id: op.id.clone(),
                            op_name: op.name.clone(),
                            reason: reason.trim().to_string(),
                        },
                    );
                }
            }
        }
        for setup in &mut reloaded_proj.setups {
            for op in &mut setup.operations {
                if let Some(reason) = repick_reasons.get(&op.id) {
                    op.runtime_status = chip_cam::OperationStatus::NeedsRepick {
                        message: reason.clone(),
                    };
                } else if rebound_op_ids.contains(&op.id) {
                    op.runtime_status = chip_cam::OperationStatus::Dirty;
                } else if let Some(prev) = prior_statuses.get(&(setup.id.clone(), op.id.clone())) {
                    op.runtime_status = prev.clone();
                }
            }
        }

        *project = reloaded_proj;
        let unit_override = project.model_by_id(model_id).and_then(|m| m.unit_override);
        let doc = chip_cad::load_model_bytes_cad_doc(v2_file_name, v2_bytes, unit_override)
            .map_err(|e| {
                StepError::Execution(format!("load reloaded model '{v2_file_name}': {e}"))
            })?;
        Ok(DriverReloadOutcome {
            cad_doc: doc,
            report,
        })
    }

    crate::driver::delegates::delegate_fns! {
        fn run_cli_build_on_disk => run_cli_build_on_disk_impl(project_path: &Path, output_dir: &Path) -> Result<CliRunOutput, StepError>;
        fn cli_run_parity_action => cli_run_parity_action_impl(action: crate::driver::CliParityAction<'_>) -> Result<crate::driver::CliParityOutcome, StepError>;
        fn cli_run_human_inspect_cmd => cli_run_human_inspect_cmd_impl(cmd: crate::steps::params::CliHumanInspectCmd, project: &ProjectDocument, model_bytes: Option<(&str, &[u8])>, extra_model_files: &BTreeMap<String, Vec<u8>>) -> Result<crate::driver::CliHumanOutputRecord, StepError>;
        fn cli_run_human_catalog_cmd => cli_run_human_catalog_cmd_impl(cmd: crate::steps::params::CliHumanCatalogCmd, project: &ProjectDocument, model_bytes: Option<(&str, &[u8])>, extra_model_files: &BTreeMap<String, Vec<u8>>) -> Result<crate::driver::CliHumanOutputRecord, StepError>;
        fn cli_run_human_pipeline_cmd => cli_run_human_pipeline_cmd_impl(cmd: crate::steps::params::CliHumanPipelineCmd, project: &ProjectDocument, model_bytes: Option<(&str, &[u8])>, extra_model_files: &BTreeMap<String, Vec<u8>>, gcode_text: Option<&str>) -> Result<crate::driver::CliHumanOutputRecord, StepError>;
        fn cli_run_error_case => cli_run_error_case_impl(case: crate::steps::params::CliErrorCase, project: &ProjectDocument, model_bytes: Option<(&str, &[u8])>, extra_model_files: &BTreeMap<String, Vec<u8>>) -> Result<crate::driver::CliErrorExitRecord, StepError>;
        fn cli_add_custom_fixture_model => cli_add_custom_fixture_model_impl(project: &mut ProjectDocument, model_bytes: Option<(&str, &[u8])>, extra_model_files: &BTreeMap<String, Vec<u8>>, fixture_path: &Path) -> Result<crate::driver::CliCustomFixtureLifecycleCapture, StepError>;
        fn cli_remove_workholding_fixture => cli_remove_workholding_fixture_impl(project: &mut ProjectDocument, model_bytes: Option<(&str, &[u8])>, extra_model_files: &BTreeMap<String, Vec<u8>>, capture: &mut crate::driver::CliCustomFixtureLifecycleCapture) -> Result<(), StepError>;
        fn export_all_setups_gcode => export_all_setups_gcode_impl(project: &mut ProjectDocument, cad_doc: &CadDocument, cad_revision: u64, cache: &mut ToolpathCache, model_bytes: Option<(&str, &[u8])>, output_dir: &Path) -> Result<crate::driver::DriverBatchExportOutcome, StepError>;
        fn cli_run_command_coverage_action => cli_run_r2_action_impl(action: crate::driver::cli_command_coverage_types::CliCommandCoverageAction, project: &mut ProjectDocument, model_bytes: Option<(&str, &[u8])>, extra_model_files: &BTreeMap<String, Vec<u8>>) -> Result<crate::driver::cli_command_coverage_types::CliCommandCoverageOutcome, StepError>;
        fn cli_command_completeness_execute => cli_command_completeness_execute_impl(project: &mut ProjectDocument, model_files: &BTreeMap<String, Vec<u8>>, req: crate::driver::surface_command_parity_types::CliCompletenessRequest) -> Result<crate::driver::surface_command_parity_types::CliCompletenessObs, StepError>;
        fn cli_run_human_terminal_report => cli_run_human_terminal_report_impl(env: &crate::driver::cli_mcp_authoring_types::SurfaceProjectEnv<'_>, target: crate::driver::cli_mcp_authoring_types::CliHumanReportTarget) -> Result<crate::driver::cli_mcp_authoring_types::CliTerminalReportObs, StepError>;
        fn cli_run_preset_add => cli_run_preset_add_impl(env: &crate::driver::cli_mcp_authoring_types::SurfaceProjectEnv<'_>, scope: crate::steps::params::CliPresetLibraryScope) -> Result<crate::driver::cli_mcp_authoring_types::CliPresetMutationObs, StepError>;
        fn cli_run_preset_delete => cli_run_preset_delete_impl(env: &crate::driver::cli_mcp_authoring_types::SurfaceProjectEnv<'_>, scope: crate::steps::params::CliPresetLibraryScope) -> Result<crate::driver::cli_mcp_authoring_types::CliPresetMutationObs, StepError>;
        fn cli_probe_invalid_preset => cli_probe_invalid_preset_impl(env: &crate::driver::cli_mcp_authoring_types::SurfaceProjectEnv<'_>, fault: crate::steps::params::CliInvalidPresetFault) -> Result<crate::driver::cli_mcp_authoring_types::CliPresetFaultObs, StepError>;
        fn cli_set_op_suppressed => cli_set_op_suppressed_impl(env: &crate::driver::cli_mcp_authoring_types::SurfaceProjectEnv<'_>, suppressed: bool) -> Result<crate::driver::cli_mcp_authoring_types::CliOpSuppressedObs, StepError>;
        fn cli_edit_op_flag_group => cli_edit_op_flag_group_impl(env: &crate::driver::cli_mcp_authoring_types::SurfaceProjectEnv<'_>, flag_group: crate::steps::params::CliOpEditFlagKind) -> Result<crate::driver::cli_mcp_authoring_types::CliOpEditFlagsObs, StepError>;
        fn cli_inspect_expand_mode => cli_inspect_expand_mode_impl(env: &crate::driver::cli_mcp_authoring_types::SurfaceProjectEnv<'_>, mode: crate::steps::params::CliInspectExpandMode) -> Result<crate::driver::cli_mcp_authoring_types::CliInspectExpandObs, StepError>;
        fn cli_add_specialty_cutter => cli_add_specialty_cutter_impl(env: &crate::driver::cli_mcp_authoring_types::SurfaceProjectEnv<'_>, cutter: crate::steps::params::CliSpecialtyCutterKind) -> Result<crate::driver::cli_mcp_authoring_types::CliSpecialtyCutterObs, StepError>;
        fn cli_edit_specialty_cutter => cli_edit_specialty_cutter_impl(env: &crate::driver::cli_mcp_authoring_types::SurfaceProjectEnv<'_>, cutter: crate::steps::params::CliSpecialtyEditKind) -> Result<crate::driver::cli_mcp_authoring_types::CliSpecialtyEditObs, StepError>;
        fn cli_edit_machine_from_file => cli_edit_machine_from_file_impl(max_rpm: f64) -> Result<crate::driver::cli_mcp_authoring_types::CliMachineEditObs, StepError>;
        fn cli_edit_post_from_file => cli_edit_post_from_file_impl(max_line_length: usize) -> Result<crate::driver::cli_mcp_authoring_types::CliPostEditObs, StepError>;
        fn cli_run_workholding_flag_option => cli_run_workholding_flag_option_impl(env: &crate::driver::cli_mcp_authoring_types::SurfaceProjectEnv<'_>, option: crate::steps::params::CliWorkholdingFlagOption) -> Result<crate::driver::cli_mcp_authoring_types::CliWorkholdingFlagObs, StepError>;
        fn cli_clear_keepout_geometry => cli_clear_keepout_geometry_impl(env: &crate::driver::cli_mcp_authoring_types::SurfaceProjectEnv<'_>) -> Result<crate::driver::cli_mcp_authoring_types::CliKeepoutFlagObs, StepError>;
        fn cli_unlink_keepout_setup => cli_unlink_keepout_setup_impl(env: &crate::driver::cli_mcp_authoring_types::SurfaceProjectEnv<'_>) -> Result<crate::driver::cli_mcp_authoring_types::CliKeepoutFlagObs, StepError>;
        fn cli_author_sketch_option => cli_author_sketch_option_impl(env: &crate::driver::cli_mcp_authoring_types::SurfaceProjectEnv<'_>, option: crate::steps::params::CliSketchCreationOption) -> Result<crate::driver::cli_mcp_authoring_types::CliSketchOptionObs, StepError>;
        fn cli_configure_setup_wcs_flags => cli_configure_setup_wcs_flags_impl(env: &crate::driver::cli_mcp_authoring_types::SurfaceProjectEnv<'_>) -> Result<crate::driver::cli_mcp_authoring_types::CliSetupWcsEditObs, StepError>;
    }

    fn lifecycle_command_execute(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        _cad_doc: Option<&CadDocument>,
        _cad_revision: u64,
        _cache: &mut ToolpathCache,
        req: crate::driver::lifecycle_commands_types::LifecycleCommandRequest,
    ) -> Result<crate::driver::lifecycle_commands_types::LifecycleCommandOutcome, StepError> {
        self.p53_execute_impl(project, model_files, req)
    }

    fn cam_config_command_execute(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &std::collections::BTreeMap<String, Vec<u8>>,
        _cad_doc: Option<&CadDocument>,
        _cad_revision: u64,
        _cache: &mut ToolpathCache,
        req: crate::driver::cam_config_commands_types::CamConfigCommandRequest,
    ) -> Result<crate::driver::cam_config_commands_types::CamConfigCommandOutcome, StepError> {
        self.p55_execute_impl(project, model_files, req)
    }

    fn workholding_placement_command_execute(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &std::collections::BTreeMap<String, Vec<u8>>,
        _cad_doc: Option<&CadDocument>,
        _cad_revision: u64,
        _cache: &mut ToolpathCache,
        req: crate::driver::workholding_placement_commands_types::WorkholdingPlacementCommandRequest,
    ) -> Result<
        crate::driver::workholding_placement_commands_types::WorkholdingPlacementCommandOutcome,
        StepError,
    > {
        self.p56_execute_impl(project, model_files, req)
    }

    fn project_tools_sketch_command_execute(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &std::collections::BTreeMap<String, Vec<u8>>,
        _cad_doc: Option<&CadDocument>,
        _cad_revision: u64,
        _cache: &mut ToolpathCache,
        req: crate::driver::project_tools_sketch_commands_types::ProjectToolsSketchCommandRequest,
    ) -> Result<
        crate::driver::project_tools_sketch_commands_types::ProjectToolsSketchCommandOutcome,
        StepError,
    > {
        self.p57_execute_impl(project, model_files, req)
    }

    fn models_persistence_command_execute(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &std::collections::BTreeMap<String, Vec<u8>>,
        _cad_doc: Option<&CadDocument>,
        _cad_revision: u64,
        _cache: &mut ToolpathCache,
        req: crate::driver::models_persistence_commands_types::ModelsPersistenceCommandRequest,
    ) -> Result<
        crate::driver::models_persistence_commands_types::ModelsPersistenceCommandOutcome,
        StepError,
    > {
        self.p58_execute_impl(project, model_files, req)
    }

    fn surface_command_parity_execute(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &std::collections::BTreeMap<String, Vec<u8>>,
        _cad_doc: Option<&CadDocument>,
        _cad_revision: u64,
        _cache: &mut ToolpathCache,
        req: crate::driver::surface_command_parity_types::SurfaceCommandParityRequest,
    ) -> Result<crate::driver::surface_command_parity_types::SurfaceCommandParityOutcome, StepError>
    {
        self.p60_execute_impl(project, model_files, req)
    }

    fn apply_invalid_sim_config(
        &mut self,
        project: &ProjectDocument,
        setup_idx: usize,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: Option<&std::collections::BTreeMap<String, Vec<u8>>>,
        fault: crate::steps::params::InvalidSimConfigFault,
    ) -> Result<Result<(), (String, String)>, StepError> {
        use crate::steps::params::InvalidSimConfigFault;
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_cli_invalid_sim_cfg",
            project,
            model_bytes,
            extra_model_files,
        )?;
        let setup_id = setup_id_at(project, setup_idx)?;
        let mut owned_args = vec![
            "simulate".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--setup".to_string(),
            setup_id,
        ];
        match fault {
            InvalidSimConfigFault::UnknownSimulationEngine => {
                push_args!(owned_args; "--engine" "bogus-engine");
            }
            InvalidSimConfigFault::UnknownComputeBackend => {
                push_args!(owned_args; "--backend" "bogus-backend");
            }
            InvalidSimConfigFault::UnknownResolutionTier => {
                push_args!(owned_args; "--resolution" "bogus-resolution");
            }
        }
        owned_args.push("--json".to_string());
        let arg_refs: Vec<&str> = owned_args.iter().map(String::as_str).collect();
        let out = run_cli(&arg_refs);
        if out.success() {
            return Ok(Ok(()));
        }
        let msg = cli_error_text(&out);
        let code =
            crate::steps::simulation::engine_routing_and_preconditions::classify_sim_config_error(
                &msg,
            );
        Ok(Err((code, msg)))
    }

    fn tier3_run_surface_edit(
        &mut self,
        req: crate::driver::tier3_types::SurfaceEditRequest,
    ) -> Result<crate::driver::tier3_types::CamEngineeringObs, StepError> {
        self.tier3_run_surface_edit_impl(req)
    }

    fn is_prefix_snapshot_eligible(&self) -> bool {
        self.r2_seed_dir.is_none()
            && self.r2_seed_id.is_none()
            && self.cached_sim_metrics.is_empty()
    }
}
