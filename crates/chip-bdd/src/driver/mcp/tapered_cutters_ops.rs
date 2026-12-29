//! Phase 49 (`p49-m6`) `McpDriver` implementations exercising real `chip-mcp` JSON-RPC tools
//! (`tools_manage(action="add"|"inspect")`, `tools_list(scope="global")`).

use std::collections::BTreeMap;

use chip_project::ProjectDocument;
use chip_tools::Tool;
use serde_json::json;

use super::McpDriver;
use crate::{
    driver::tapered_cutters_types::{
        P49ToolRejectOutcome, TaperedCuttersOutcome, TaperedCuttersRequest,
    },
    registry::StepError,
};

impl McpDriver {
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
            } => self.mcp_add_tapered_ball(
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
            } => self.mcp_attempt_invalid_tapered_ball(
                project,
                tip_diameter_mm,
                taper_angle_deg,
                flute_length_mm,
                shank_diameter_mm,
                overall_length_mm,
            ),
            TaperedCuttersRequest::InspectMachinePreferredTools { machine_id } => {
                self.mcp_inspect_machine_preferred_tools(project, &machine_id)
            }
        }
    }

    fn mcp_add_tapered_ball(
        &mut self,
        project: &mut ProjectDocument,
        tip_diameter_mm: f64,
        taper_angle_deg: f64,
        flute_length_mm: f64,
        shank_diameter_mm: f64,
        overall_length_mm: f64,
    ) -> Result<TaperedCuttersOutcome, StepError> {
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p49_add", project, None, None)?;
        let resp = session.call_tool_ok(
            "tools_manage",
            json!({
                "action": "add",
                "scope": "project",
                "cutter_type": "tapered_ball",
                "tip_diameter_mm": tip_diameter_mm,
                "taper_angle_deg": taper_angle_deg,
                "flute_length_mm": flute_length_mm,
                "shank_diameter_mm": shank_diameter_mm,
                "overall_length_mm": overall_length_mm,
                "flutes": 2,
            }),
        )?;
        let added_id = resp["added_tool_id"]
            .as_str()
            .ok_or_else(|| StepError::Assertion("MCP tools_manage missing added_tool_id".into()))?;
        let _ = session.call_tool_ok("project_save", json!({}))?;
        *project = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project: {e}")))?;
        let tool = project
            .tools
            .iter()
            .find(|t| t.id.0 == added_id)
            .cloned()
            .ok_or_else(|| {
                StepError::Assertion(format!(
                    "added tapered ball tool '{added_id}' missing from reloaded MCP project"
                ))
            })?;
        Ok(TaperedCuttersOutcome::ToolAdded(tool))
    }

    fn mcp_attempt_invalid_tapered_ball(
        &mut self,
        project: &mut ProjectDocument,
        tip_diameter_mm: f64,
        taper_angle_deg: f64,
        flute_length_mm: f64,
        shank_diameter_mm: f64,
        overall_length_mm: f64,
    ) -> Result<TaperedCuttersOutcome, StepError> {
        let before_len = project.tools.len();
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p49_bad", project, None, None)?;
        let res = session.call_tool_ok(
            "tools_manage",
            json!({
                "action": "add",
                "scope": "project",
                "cutter_type": "tapered_ball",
                "tip_diameter_mm": tip_diameter_mm,
                "taper_angle_deg": taper_angle_deg,
                "flute_length_mm": flute_length_mm,
                "shank_diameter_mm": shank_diameter_mm,
                "overall_length_mm": overall_length_mm,
                "flutes": 2,
            }),
        );
        let _ = session.call_tool_ok("project_save", json!({}))?;
        let reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project: {e}")))?;
        match res {
            Ok(_) => Ok(TaperedCuttersOutcome::ToolRejected(P49ToolRejectOutcome {
                rejected: false,
                error_message: String::new(),
                tool_count_unchanged: reloaded.tools.len() == before_len,
            })),
            Err(e) => Ok(TaperedCuttersOutcome::ToolRejected(P49ToolRejectOutcome {
                rejected: true,
                error_message: e.to_string(),
                tool_count_unchanged: reloaded.tools.len() == before_len,
            })),
        }
    }

    fn mcp_inspect_machine_preferred_tools(
        &mut self,
        project: &ProjectDocument,
        machine_id: &str,
    ) -> Result<TaperedCuttersOutcome, StepError> {
        let mut proj = project.clone();
        proj.machine_id = Some(machine_id.to_string());
        let (_dir, _proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p49_pref", &proj, None, None)?;
        let list = session.call_tool_ok(
            "tools_list",
            json!({ "scope": "global", "machine": machine_id }),
        )?;
        let arr = list["tools"].as_array().ok_or_else(|| {
            StepError::Assertion("MCP tools_list(global) missing tools array".into())
        })?;
        let mut detailed = Vec::new();
        for entry in arr {
            let is_pref = entry["is_preferred"].as_bool().unwrap_or(false);
            let is_flat = entry["is_flat_endmill"].as_bool().unwrap_or(true);
            let id = entry["id"].as_str().unwrap_or_default();
            if is_pref
                && !is_flat
                && (id.contains("v20")
                    || id.contains("tapered")
                    || id.contains("engraving")
                    || id.contains("t27")
                    || id.contains("t28"))
            {
                let tool_val = session.call_tool_ok(
                    "tools_manage",
                    json!({
                        "action": "inspect",
                        "scope": "global",
                        "machine": machine_id,
                        "tool": id,
                    }),
                )?;
                let tool: Tool = serde_json::from_value(tool_val).map_err(|e| {
                    StepError::Assertion(format!("parse MCP inspected tool '{id}': {e}"))
                })?;
                detailed.push(tool);
            }
        }
        Ok(TaperedCuttersOutcome::PreferredTools(detailed))
    }
}
