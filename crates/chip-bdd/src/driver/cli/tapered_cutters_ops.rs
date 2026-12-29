//! Phase 49 (`p49-m6`) `CliDriver` implementations exercising real `chipcutter` CLI subcommands
//! (`tools add --type tapered-ball`, `tools list --machine ... --preferred-only`, `tools inspect`).

use std::collections::BTreeMap;

use chip_project::ProjectDocument;
use chip_tools::Tool;
use serde::Deserialize;

use super::{CliDriver, TempWorkspacePool, parse_cli_json, run_cli, run_cli_ok};
use crate::{
    driver::tapered_cutters_types::{
        P49ToolRejectOutcome, TaperedCuttersOutcome, TaperedCuttersRequest,
    },
    registry::StepError,
};

#[derive(Debug, Deserialize)]
struct CliToolAddResp {
    tool: Tool,
}

#[derive(Debug, Deserialize)]
struct CliToolListRow {
    id: String,
    kind: String,
    preferred: bool,
}

#[derive(Debug, Deserialize)]
struct CliToolListResp {
    tools: Vec<CliToolListRow>,
}

fn materialize_p49_project(
    pool: &mut TempWorkspacePool,
    prefix: &str,
    project: &ProjectDocument,
) -> Result<(std::path::PathBuf, std::path::PathBuf), StepError> {
    let dir = pool.alloc_dir(prefix)?;
    let proj_path = dir.join("project.chip.toml");
    project
        .save_to_path(&proj_path)
        .map_err(|e| StepError::Execution(format!("save CLI project: {e}")))?;
    Ok((dir, proj_path))
}

fn build_tapered_ball_cli_args(
    proj_arg: &str,
    tip_diameter_mm: f64,
    taper_angle_deg: f64,
    flute_length_mm: f64,
    shank_diameter_mm: f64,
    overall_length_mm: f64,
) -> Vec<String> {
    vec![
        "tools".into(),
        "add".into(),
        "--project".into(),
        proj_arg.into(),
        "--type".into(),
        "tapered-ball".into(),
        "--tip-diameter".into(),
        format!("{tip_diameter_mm}"),
        "--taper-angle".into(),
        format!("{taper_angle_deg}"),
        "--flute-length".into(),
        format!("{flute_length_mm}"),
        "--shank-diameter".into(),
        format!("{shank_diameter_mm}"),
        "--overall-length".into(),
        format!("{overall_length_mm}"),
        "--flutes".into(),
        "2".into(),
        "--json".into(),
    ]
}

impl CliDriver {
    pub(super) fn p49_execute_impl(
        &mut self,
        project: &mut ProjectDocument,
        _model_files: &BTreeMap<String, Vec<u8>>,
        req: TaperedCuttersRequest,
    ) -> Result<TaperedCuttersOutcome, StepError> {
        match req {
            TaperedCuttersRequest::AddTaperedBallTool {
                tip_diameter_mm,
                taper_angle_deg,
                flute_length_mm,
                shank_diameter_mm,
                overall_length_mm,
            } => self.cli_add_tapered_ball(
                project,
                tip_diameter_mm,
                taper_angle_deg,
                flute_length_mm,
                shank_diameter_mm,
                overall_length_mm,
            ),
            TaperedCuttersRequest::AttemptInvalidTaperedBallTool {
                tip_diameter_mm,
                taper_angle_deg,
                flute_length_mm,
                shank_diameter_mm,
                overall_length_mm,
            } => self.cli_attempt_invalid_tapered_ball(
                project,
                tip_diameter_mm,
                taper_angle_deg,
                flute_length_mm,
                shank_diameter_mm,
                overall_length_mm,
            ),
            TaperedCuttersRequest::InspectMachinePreferredTools { machine_id } => {
                self.cli_inspect_machine_preferred_tools(&machine_id)
            }
        }
    }

    fn cli_add_tapered_ball(
        &mut self,
        project: &mut ProjectDocument,
        tip_diameter_mm: f64,
        taper_angle_deg: f64,
        flute_length_mm: f64,
        shank_diameter_mm: f64,
        overall_length_mm: f64,
    ) -> Result<TaperedCuttersOutcome, StepError> {
        let (_dir, proj_path) =
            materialize_p49_project(&mut self.workspaces, "bdd_cli_p49_add", project)?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let owned = build_tapered_ball_cli_args(
            &proj_arg,
            tip_diameter_mm,
            taper_angle_deg,
            flute_length_mm,
            shank_diameter_mm,
            overall_length_mm,
        );
        let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
        let out = run_cli_ok(&refs, "tools add --type tapered-ball")?;
        let resp: CliToolAddResp = parse_cli_json(&out, "tools add --type tapered-ball --json")?;
        *project = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project: {e}")))?;
        Ok(TaperedCuttersOutcome::ToolAdded(resp.tool))
    }

    fn cli_attempt_invalid_tapered_ball(
        &mut self,
        project: &mut ProjectDocument,
        tip_diameter_mm: f64,
        taper_angle_deg: f64,
        flute_length_mm: f64,
        shank_diameter_mm: f64,
        overall_length_mm: f64,
    ) -> Result<TaperedCuttersOutcome, StepError> {
        let before_len = project.tools.len();
        let (_dir, proj_path) =
            materialize_p49_project(&mut self.workspaces, "bdd_cli_p49_bad", project)?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let owned = build_tapered_ball_cli_args(
            &proj_arg,
            tip_diameter_mm,
            taper_angle_deg,
            flute_length_mm,
            shank_diameter_mm,
            overall_length_mm,
        );
        let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
        let out = run_cli(&refs);
        let reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project: {e}")))?;
        Ok(TaperedCuttersOutcome::ToolRejected(P49ToolRejectOutcome {
            rejected: !out.success(),
            error_message: format!("{}{}", out.stderr, out.stdout),
            tool_count_unchanged: reloaded.tools.len() == before_len,
        }))
    }

    fn cli_inspect_machine_preferred_tools(
        &mut self,
        machine_id: &str,
    ) -> Result<TaperedCuttersOutcome, StepError> {
        let cfg_dir = self.workspaces.alloc_dir("bdd_cli_p49_pref")?;
        let cfg_arg = cfg_dir.to_string_lossy().to_string();
        let list_out = run_cli_ok(
            &[
                "tools",
                "list",
                "--machine",
                machine_id,
                "--preferred-only",
                "--config-dir",
                &cfg_arg,
                "--json",
            ],
            "tools list --preferred-only",
        )?;
        let list: CliToolListResp =
            parse_cli_json(&list_out, "tools list --preferred-only --json")?;
        let mut detailed = Vec::new();
        for row in list.tools.into_iter().filter(|r| {
            r.preferred
                && (r.kind.to_ascii_lowercase().contains("chamfer")
                    || r.kind.to_ascii_lowercase().contains("tapered"))
        }) {
            let insp_out = run_cli_ok(
                &[
                    "tools",
                    "inspect",
                    &row.id,
                    "--machine",
                    machine_id,
                    "--config-dir",
                    &cfg_arg,
                    "--json",
                ],
                "tools inspect --machine",
            )?;
            let tool: Tool = parse_cli_json(&insp_out, "tools inspect --json")?;
            detailed.push(tool);
        }
        Ok(TaperedCuttersOutcome::PreferredTools(detailed))
    }
}
