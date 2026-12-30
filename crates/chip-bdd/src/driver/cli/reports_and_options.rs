//! `CliDriver` implementations for human-readable CLI terminal reports (without `--json`)
//! across project/model, machine/post profiles, tools, setup/workholding/keepout/sketch,
//! operations/CAM, and `measure` in metric/imperial display units.

use std::path::Path;

use crate::{
    driver::{
        TempWorkspacePool,
        cli::{CliDriver, run_cli_json, run_cli_ok},
        cli_mcp_authoring_types::{CliHumanReportTarget, CliTerminalReportObs, SurfaceProjectEnv},
    },
    registry::StepError,
    steps::params::{
        CliHumanOpCamReportCmd, CliHumanProfileReportCmd, CliHumanProjectReportCmd,
        CliHumanSetupSketchReportCmd, CliHumanToolReportCmd, CliMeasureDisplayUnit,
    },
};

fn into_report(
    label: &str,
    out: chip_cli::CliRunOutput,
    unit: Option<CliMeasureDisplayUnit>,
) -> CliTerminalReportObs {
    CliTerminalReportObs {
        command_label: label.to_string(),
        exit_code: out.exit_code,
        stdout: out.stdout,
        stderr: out.stderr,
        unit,
    }
}

fn step_file_arg(dir: &Path, env: &SurfaceProjectEnv<'_>) -> String {
    let rel = env
        .project
        .primary_part_model()
        .map(|m| m.path.clone())
        .filter(|p| !p.trim().is_empty())
        .unwrap_or_else(|| "part.step".to_string());
    dir.join(rel).to_string_lossy().into_owned()
}

fn run_project_human_report(
    cmd: CliHumanProjectReportCmd,
    dir: &Path,
    proj_arg: &str,
    env: &SurfaceProjectEnv<'_>,
) -> Result<CliTerminalReportObs, StepError> {
    let (label, args) = match cmd {
        CliHumanProjectReportCmd::ProjectInfo => {
            ("project info", cli_args!("project" "info" proj_arg))
        }
        CliHumanProjectReportCmd::ModelList => (
            "project list-models",
            cli_args!("project" "list-models" proj_arg),
        ),
        CliHumanProjectReportCmd::ModelReload => {
            let step_arg = step_file_arg(dir, env);
            (
                "reload-step",
                cli_args!("reload-step" proj_arg "--step" step_arg),
            )
        }
        CliHumanProjectReportCmd::BundlePack => {
            let archive = dir.join("job.chipz").to_string_lossy().into_owned();
            (
                "bundle pack",
                cli_args!("bundle" "pack" proj_arg "-o" archive),
            )
        }
        CliHumanProjectReportCmd::BundleUnpack => {
            let archive = dir.join("job.chipz").to_string_lossy().into_owned();
            let unpack_dir = dir.join("unpacked").to_string_lossy().into_owned();
            let _ = run_cli_ok(
                &cli_args!("bundle" "pack" proj_arg "-o" archive),
                "bundle pack (precondition)",
            )?;
            (
                "bundle unpack",
                cli_args!("bundle" "unpack" archive "-o" unpack_dir),
            )
        }
        CliHumanProjectReportCmd::ModelTransform => (
            "transform-model",
            cli_args!("transform-model" proj_arg "--rot-z" "90" "--center-xy"),
        ),
        CliHumanProjectReportCmd::SetupPoseTransform => (
            "transform-model --setup",
            cli_args!("transform-model" proj_arg "--setup" "0" "--rot-z" "90" "--move-x" "5" "--move-y" "-3"),
        ),
    };
    let out = run_cli_ok(&args, label)?;
    Ok(into_report(label, out, None))
}

fn run_profile_human_report(
    cmd: CliHumanProfileReportCmd,
    cfg_arg: &str,
) -> Result<CliTerminalReportObs, StepError> {
    match cmd {
        CliHumanProfileReportCmd::MachinesList => {
            let out = run_cli_ok(
                &cli_args!("machines" "list" "--config-dir" cfg_arg),
                "machines list (human)",
            )?;
            Ok(into_report("machines list", out, None))
        }
        CliHumanProfileReportCmd::MachinesInspect => {
            let out = run_cli_ok(
                &cli_args!("machines" "inspect" "generic" "--config-dir" cfg_arg),
                "machines inspect (human)",
            )?;
            Ok(into_report("machines inspect", out, None))
        }
        CliHumanProfileReportCmd::PostsList => {
            let out = run_cli_ok(
                &cli_args!("posts" "list" "--config-dir" cfg_arg),
                "posts list (human)",
            )?;
            Ok(into_report("posts list", out, None))
        }
        CliHumanProfileReportCmd::PostsInspect => {
            let out = run_cli_ok(
                &cli_args!("posts" "inspect" "grbl" "--config-dir" cfg_arg),
                "posts inspect (human)",
            )?;
            Ok(into_report("posts inspect", out, None))
        }
    }
}

fn run_tool_human_report(
    cmd: CliHumanToolReportCmd,
    proj_arg: &str,
    env: &SurfaceProjectEnv<'_>,
) -> Result<CliTerminalReportObs, StepError> {
    let first_tool_id = env
        .project
        .tools
        .first()
        .map(|t| t.id.0.clone())
        .unwrap_or_else(|| "1".to_string());
    let spare_tool_id = env
        .project
        .tools
        .last()
        .map(|t| t.id.0.clone())
        .unwrap_or_else(|| first_tool_id.clone());
    let (label, args) = match cmd {
        CliHumanToolReportCmd::List => {
            ("tools list", cli_args!("tools" "list" "--project" proj_arg))
        }
        CliHumanToolReportCmd::Inspect => (
            "tools inspect",
            cli_args!("tools" "inspect" proj_arg "--tool" first_tool_id "--at-z" "2.0"),
        ),
        CliHumanToolReportCmd::Calc => (
            "tools calc",
            cli_args!("tools" "calc" "--diameter" "6" "--flutes" "3" "--sfm" "180" "--chipload" "0.03" "--ae" "1.2"),
        ),
        CliHumanToolReportCmd::Match => (
            "tools match-preset",
            cli_args!("tools" "match-preset" "--project" proj_arg "--tool" first_tool_id "--material" "aluminum-6061-t6" "--derive-if-mismatch"),
        ),
        CliHumanToolReportCmd::Add => (
            "tools add",
            cli_args!("tools" "add" "--project" proj_arg "--type" "flat" "--diameter" "8" "--flutes" "3" "--name" "Shop 8mm Endmill"),
        ),
        CliHumanToolReportCmd::Remove => (
            "tools remove",
            cli_args!("tools" "remove" spare_tool_id "--project" proj_arg),
        ),
    };
    let out = run_cli_ok(&args, label)?;
    Ok(into_report(label, out, None))
}

fn run_setup_sketch_human_report(
    cmd: CliHumanSetupSketchReportCmd,
    proj_arg: &str,
    env: &SurfaceProjectEnv<'_>,
) -> Result<CliTerminalReportObs, StepError> {
    let sketch_id = env
        .project
        .sketches
        .first()
        .map(|s| s.id.clone())
        .unwrap_or_else(|| "0".to_string());
    let (label, args) = match cmd {
        CliHumanSetupSketchReportCmd::SetupList => {
            ("setup list", cli_args!("setup" "list" proj_arg))
        }
        CliHumanSetupSketchReportCmd::WorkholdingList => (
            "workholding list",
            cli_args!("workholding" "list" proj_arg "--setup" "0"),
        ),
        CliHumanSetupSketchReportCmd::KeepoutList => {
            ("keepout list", cli_args!("keepout" "list" proj_arg))
        }
        CliHumanSetupSketchReportCmd::SketchList => {
            ("sketch list", cli_args!("sketch" "list" proj_arg))
        }
        CliHumanSetupSketchReportCmd::SketchInspect => (
            "sketch inspect",
            cli_args!("sketch" "inspect" proj_arg "--sketch" sketch_id "--setup" "0"),
        ),
        CliHumanSetupSketchReportCmd::SketchExtract => (
            "sketch extract-features",
            cli_args!("sketch" "extract-features" proj_arg "--sketch" sketch_id "--setup" "0"),
        ),
    };
    let out = run_cli_ok(&args, label)?;
    Ok(into_report(label, out, None))
}

fn run_op_cam_human_report(
    cmd: CliHumanOpCamReportCmd,
    dir: &Path,
    proj_arg: &str,
    env: &SurfaceProjectEnv<'_>,
) -> Result<CliTerminalReportObs, StepError> {
    let op_id = env
        .project
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .map(|o| o.id.clone())
        .unwrap_or_else(|| "0".to_string());
    let tool_id = env
        .project
        .tools
        .first()
        .map(|t| t.id.0.clone())
        .unwrap_or_else(|| "1".to_string());
    let (label, args) = match cmd {
        CliHumanOpCamReportCmd::OpList => ("op list", cli_args!("op" "list" proj_arg)),
        CliHumanOpCamReportCmd::OpInspectToolpath => (
            "op inspect-toolpath",
            cli_args!("op" "inspect-toolpath" proj_arg "--op" op_id "--clearances"),
        ),
        CliHumanOpCamReportCmd::Reach => (
            "reach",
            cli_args!("reach" proj_arg "--setup" "0" "--tool" tool_id),
        ),
        CliHumanOpCamReportCmd::AdvisorCheck => {
            ("advisor check", cli_args!("advisor" "check" proj_arg))
        }
        CliHumanOpCamReportCmd::Build => {
            let gcode_out = dir.join("nc_out").to_string_lossy().into_owned();
            ("build", cli_args!("build" proj_arg "-o" gcode_out))
        }
        CliHumanOpCamReportCmd::MeasureClearances => (
            "measure --setup-clearances",
            cli_args!("measure" proj_arg "--setup" "0" "--setup-clearances"),
        ),
        CliHumanOpCamReportCmd::MeasureStockCaliper => (
            "measure --simulated-stock",
            cli_args!("measure" proj_arg "--setup" "0" "--simulated-stock" "--stock-ray" "0,0,25,0,0,-1"),
        ),
        CliHumanOpCamReportCmd::MeasureSketchPair => {
            let _ = run_cli_ok(
                &cli_args!("sketch" "create" proj_arg "--name" "Pair Sketch" "--id" "sk_mpair" "--setup" "0"),
                "sketch create pair",
            )?;
            let _ = run_cli_ok(
                &cli_args!("sketch" "add-circle" proj_arg "--sketch" "sk_mpair" "--x" "-10" "--y" "0" "--diameter" "6"),
                "sketch add-circle A",
            )?;
            let _ = run_cli_ok(
                &cli_args!("sketch" "add-circle" proj_arg "--sketch" "sk_mpair" "--x" "10" "--y" "0" "--diameter" "6"),
                "sketch add-circle B",
            )?;
            (
                "measure --sketch-pair",
                cli_args!("measure" proj_arg "--setup" "0" "--sketch-pair" "sk_mpair:0,1"),
            )
        }
    };
    let out = run_cli_ok(&args, label)?;
    Ok(into_report(label, out, None))
}

fn run_measure_unit_human_report(
    unit: CliMeasureDisplayUnit,
    dir: &Path,
    env: &SurfaceProjectEnv<'_>,
) -> Result<CliTerminalReportObs, StepError> {
    let step_arg = step_file_arg(dir, env);
    let ent_json: serde_json::Value = run_cli_json(
        &cli_args!("measure" step_arg "--entities" "--json"),
        "measure --entities --json",
    )?;
    let bore_id = ent_json["logical_holes"]
        .as_array()
        .and_then(|arr| arr.first())
        .and_then(|h| h["representative_face_id"].as_u64())
        .ok_or_else(|| StepError::Execution("missing logical hole face_id for measure".into()))?;
    let unit_str = unit.as_str();
    let bore_str = bore_id.to_string();
    let out = run_cli_ok(
        &cli_args!("measure" step_arg "--bore" bore_str "--units" unit_str),
        "measure --bore (human units)",
    )?;
    Ok(into_report("measure", out, Some(unit)))
}

impl CliDriver {
    pub(super) fn cli_run_human_terminal_report_impl(
        &mut self,
        env: &SurfaceProjectEnv<'_>,
        target: CliHumanReportTarget,
    ) -> Result<CliTerminalReportObs, StepError> {
        let (dir, _proj_path, proj_arg, cfg_arg) = self.stage_project_with_cfg(
            "bdd_cli_human_report",
            env.project,
            env.model_bytes,
            env.extra_model_files,
        )?;
        // Ensure a fallback STEP file exists on disk if model_bytes was None for reload/measure
        if env.model_bytes.is_none()
            && let Some(m) = env.project.primary_part_model()
            && !chip_project::is_builtin_asset_uri(&m.path)
            && !dir.join(&m.path).exists()
        {
            let fallback = chip_fixtures::sample_machined_plate_step()
                .map_err(|e| StepError::Execution(format!("fallback STEP: {e}")))?;
            let _ = TempWorkspacePool::write_file(&dir, &m.path, fallback.as_bytes())?;
        }

        match target {
            CliHumanReportTarget::Project(cmd) => {
                run_project_human_report(cmd, &dir, &proj_arg, env)
            }
            CliHumanReportTarget::Profile(cmd) => run_profile_human_report(cmd, &cfg_arg),
            CliHumanReportTarget::Tool(cmd) => run_tool_human_report(cmd, &proj_arg, env),
            CliHumanReportTarget::SetupSketch(cmd) => {
                run_setup_sketch_human_report(cmd, &proj_arg, env)
            }
            CliHumanReportTarget::OpCam(cmd) => run_op_cam_human_report(cmd, &dir, &proj_arg, env),
            CliHumanReportTarget::MeasureUnit(unit) => {
                run_measure_unit_human_report(unit, &dir, env)
            }
        }
    }
}
