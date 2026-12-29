//! Phase 54 (`p54-m5`) `McpDriver` implementations executing real JSON-RPC 2.0 `tools/call`
//! requests (`cad_inspect`, `measure`, `setup_inspect`, `generate`, `simulate`,
//! `toolpath_inspect`, `sketch_inspect`, `tools_inspect`, `op_edit`) against stateful
//! `McpServer<HeadlessMcpBackend>` sessions.

use chip_cad::CadDocument;
use chip_cam::{HeightReference, HeightSpec};
use chip_project::{CommandError, CommandOutcome, ProjectDocument, QueryError, ToolpathCache};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::{McpDriver, McpSession, error_payload_text};
use crate::{
    driver::{
        DriverKind, TempWorkspacePool,
        measurement_queries_types::{
            CadMeasureTargetSpec, CadMeasurementReport, CadModelInspectionReport, DriverQueryEnv,
            SetOperationBottomHeightRequest, SetupClearanceReport, SetupInspectionReport,
            SetupToolpathSummaryReport, SimulationMetricsReport, SketchInspectionReport,
            StockCaliperProbe, StockCaliperReport, ToolProfileReport, ToolpathInspectionReport,
            parse_query_error_code,
        },
        not_applicable,
    },
    registry::StepError,
};

fn parse_mcp_query_error(payload: &Value) -> QueryError {
    let text = error_payload_text(payload);
    parse_query_error_code(&text, &text)
}

fn call_tool_or_query_err<T: DeserializeOwned>(
    session: &mut McpSession,
    tool_name: &str,
    args: Value,
) -> Result<Result<T, QueryError>, StepError> {
    let (is_err, payload) = session.call_tool(tool_name, args)?;
    if is_err {
        return Ok(Err(parse_mcp_query_error(&payload)));
    }
    let parsed = serde_json::from_value(payload.clone()).map_err(|e| {
        StepError::Execution(format!(
            "deserialize MCP `{tool_name}` response: {e}\npayload: {payload}"
        ))
    })?;
    Ok(Ok(parsed))
}

impl McpDriver {
    fn open_session_for_env(
        &mut self,
        prefix: &str,
        env: &DriverQueryEnv<'_>,
    ) -> Result<McpSession, StepError> {
        let project = env
            .project
            .ok_or_else(|| StepError::MissingState("project".into()))?;
        let extra = (!env.model_files.is_empty()).then_some(env.model_files);
        let (_dir, _proj_path, session) =
            self.open_session_for_project(prefix, project, env.primary_model_bytes, extra)?;
        Ok(session)
    }

    pub(super) fn query_cad_inspection_impl(
        &mut self,
        env: &DriverQueryEnv<'_>,
        model_key: Option<&str>,
        include_topology: bool,
        expansion_seed_face: Option<u32>,
    ) -> Result<Result<CadModelInspectionReport, QueryError>, StepError> {
        let mut args = json!({ "include_topology": include_topology });
        if let Some(seed) = expansion_seed_face {
            args["expand_face"] = json!(seed);
        }

        let mut session = if let Some(key) = model_key {
            if env.project.is_some() {
                args["model_id"] = json!(key);
                self.open_session_for_env("bdd_mcp_p54_cad_id", env)?
            } else {
                return Ok(Err(QueryError::ModelNotFound {
                    model_key: Some(key.to_string()),
                }));
            }
        } else if env.project.is_some() {
            self.open_session_for_env("bdd_mcp_p54_cad", env)?
        } else if let Some((fname, bytes)) = env.primary_model_bytes {
            let dir = self.alloc_workspace("bdd_mcp_p54_cad_raw")?;
            let path = TempWorkspacePool::write_file(&dir, fname, bytes)?;
            args["path"] = json!(path.display().to_string());
            McpSession::start(None, None, false)?
        } else {
            return Ok(Err(QueryError::ModelNotFound { model_key: None }));
        };

        call_tool_or_query_err(&mut session, "cad_inspect", args)
    }

    pub(super) fn query_cad_measure_impl(
        &mut self,
        env: &DriverQueryEnv<'_>,
        setup_idx: Option<usize>,
        target_a: CadMeasureTargetSpec,
        target_b: Option<CadMeasureTargetSpec>,
    ) -> Result<Result<CadMeasurementReport, QueryError>, StepError> {
        let mut args = json!({
            "source": "cad",
            "mode": "targets",
            "target_a": target_a,
        });
        if let Some(tb) = target_b {
            args["target_b"] = serde_json::to_value(tb)
                .map_err(|e| StepError::Execution(format!("serialize target_b: {e}")))?;
        }
        if let Some(si) = setup_idx {
            args["setup"] = json!(si.to_string());
        }

        let mut session = if env.project.is_some() {
            self.open_session_for_env("bdd_mcp_p54_meas", env)?
        } else if let Some((fname, bytes)) = env.primary_model_bytes {
            let dir = self.alloc_workspace("bdd_mcp_p54_meas_raw")?;
            let path = TempWorkspacePool::write_file(&dir, fname, bytes)?;
            args["path"] = json!(path.display().to_string());
            McpSession::start(None, None, false)?
        } else {
            return Ok(Err(QueryError::ModelNotFound { model_key: None }));
        };

        call_tool_or_query_err(&mut session, "measure", args)
    }

    pub(super) fn query_setup_inspection_impl(
        &mut self,
        env: &DriverQueryEnv<'_>,
        setup_idx: usize,
    ) -> Result<Result<SetupInspectionReport, QueryError>, StepError> {
        let mut session = self.open_session_for_env("bdd_mcp_p54_setup", env)?;
        let (is_err, payload) =
            session.call_tool("setup_inspect", json!({ "setup": setup_idx.to_string() }))?;
        if is_err {
            return Ok(Err(parse_mcp_query_error(&payload)));
        }
        let Some(insp_val) = payload.get("setup_inspection").filter(|v| !v.is_null()) else {
            return Ok(Err(QueryError::SetupResolutionFailed {
                setup_id: setup_idx.to_string(),
                reason: "MCP setup_inspect returned null setup_inspection".into(),
            }));
        };
        let rep = serde_json::from_value(insp_val.clone())
            .map_err(|e| StepError::Execution(format!("deserialize MCP setup_inspection: {e}")))?;
        Ok(Ok(rep))
    }

    pub(super) fn query_toolpath_summary_impl(
        &mut self,
        env: &DriverQueryEnv<'_>,
        setup_idx: usize,
        op_idx: Option<usize>,
    ) -> Result<Result<SetupToolpathSummaryReport, QueryError>, StepError> {
        let project = env
            .project
            .ok_or_else(|| StepError::MissingState("project".into()))?;
        let Some(setup) = project.setups.get(setup_idx) else {
            return Ok(Err(QueryError::SetupOutOfRange {
                setup_idx,
                setup_count: project.setups.len(),
            }));
        };
        if let Some(oi) = op_idx
            && oi >= setup.operations.len()
        {
            return Ok(Err(QueryError::OperationOutOfRange {
                setup_idx,
                op_idx: oi,
                op_count: setup.operations.len(),
            }));
        }

        let mut session = self.open_session_for_env("bdd_mcp_p54_tpsum", env)?;
        let mut args = json!({ "setup": setup.id });
        if let Some(oi) = op_idx {
            args["op"] = json!(setup.operations[oi].id);
        }
        let (is_err, payload) = session.call_tool("generate", args)?;
        if is_err {
            return Ok(Err(parse_mcp_query_error(&payload)));
        }
        let summaries: Vec<SetupToolpathSummaryReport> = payload
            .get("setup_summaries")
            .cloned()
            .ok_or_else(|| StepError::Execution("MCP `generate` missing `setup_summaries`".into()))
            .and_then(|v| {
                serde_json::from_value(v)
                    .map_err(|e| StepError::Execution(format!("parse setup_summaries: {e}")))
            })?;
        let mut summary = summaries.into_iter().next().ok_or_else(|| {
            StepError::Execution("MCP `generate` returned empty `setup_summaries`".into())
        })?;
        if let Some(oi) = op_idx {
            let target_id = &setup.operations[oi].id;
            summary.operations.retain(|o| &o.op_id == target_id);
        }
        Ok(Ok(summary))
    }

    pub(super) fn query_toolpath_inspection_impl(
        &mut self,
        env: &DriverQueryEnv<'_>,
        setup_idx: usize,
        op_idx: usize,
        include_clearances: bool,
    ) -> Result<Result<ToolpathInspectionReport, QueryError>, StepError> {
        let project = env
            .project
            .ok_or_else(|| StepError::MissingState("project".into()))?;
        let mut session = self.open_session_for_env("bdd_mcp_p54_tpinsp", env)?;
        let already_generated = project.setups.get(setup_idx).is_some_and(|s| {
            op_idx < s.operations.len()
                && env
                    .toolpath_cache
                    .get_for_operation(project, setup_idx, op_idx, env.cad_revision)
                    .is_some()
        });
        if already_generated {
            let _ = session.call_tool_ok(
                "generate",
                json!({
                    "setup": project.setups[setup_idx].id,
                    "op": project.setups[setup_idx].operations[op_idx].id,
                }),
            )?;
        }
        call_tool_or_query_err(
            &mut session,
            "toolpath_inspect",
            json!({
                "setup": setup_idx.to_string(),
                "op": op_idx.to_string(),
                "include_clearances": include_clearances,
            }),
        )
    }

    pub(super) fn query_simulation_metrics_impl(
        &mut self,
        env: &DriverQueryEnv<'_>,
        setup_idx: Option<usize>,
        include_multi_setup: bool,
        include_surface_finish: bool,
    ) -> Result<Result<SimulationMetricsReport, QueryError>, StepError> {
        let mut args = json!({
            "query_only": true,
            "all_setups": include_multi_setup,
            "surface_finish": include_surface_finish,
        });
        if let Some(si) = setup_idx {
            args["setup"] = json!(si.to_string());
        }

        let (is_err, payload) = if let Some(session) = self.last_sim_session.as_mut() {
            session.call_tool("simulate", args)?
        } else {
            let mut session = self.open_session_for_env("bdd_mcp_p54_sim_q", env)?;
            session.call_tool("simulate", args)?
        };
        if is_err {
            return Ok(Err(parse_mcp_query_error(&payload)));
        }
        let metrics_val = payload.get("metrics").ok_or_else(|| {
            StepError::Execution(format!(
                "MCP `simulate(query_only=true)` missing `metrics`: {payload}"
            ))
        })?;
        let metrics: SimulationMetricsReport = serde_json::from_value(metrics_val.clone())
            .map_err(|e| {
                StepError::Execution(format!("deserialize MCP SimulationMetricsReport: {e}"))
            })?;
        Ok(Ok(metrics))
    }

    pub(super) fn probe_simulated_stock_impl(
        &mut self,
        env: &DriverQueryEnv<'_>,
        setup_idx: usize,
        probe: StockCaliperProbe,
    ) -> Result<Result<StockCaliperReport, QueryError>, StepError> {
        let mut args = json!({
            "source": "simulated_stock",
            "setup": setup_idx.to_string(),
        });
        match &probe {
            StockCaliperProbe::Point { point_wcs } => {
                args["probe_kind"] = json!("point");
                args["point_wcs"] = json!(point_wcs);
            }
            StockCaliperProbe::Ray {
                origin_wcs,
                dir_wcs,
            } => {
                args["probe_kind"] = json!("ray");
                args["origin_wcs"] = json!(origin_wcs);
                args["dir_wcs"] = json!(dir_wcs);
            }
            StockCaliperProbe::VerifyTabs => {
                args["probe_kind"] = json!("verify_tabs");
            }
            StockCaliperProbe::GrooveSection {
                start_xy_wcs,
                end_xy_wcs,
                z_ref_wcs,
            } => {
                args["probe_kind"] = json!("groove_section");
                args["start_xy_wcs"] = json!(start_xy_wcs);
                args["end_xy_wcs"] = json!(end_xy_wcs);
                args["z_ref_wcs"] = json!(z_ref_wcs);
            }
            StockCaliperProbe::RotaryUZones {
                zones,
                tolerance_mm,
            } => {
                args["probe_kind"] = json!("rotary_u_zones");
                args["zones"] = serde_json::to_value(zones)
                    .map_err(|e| StepError::Execution(format!("serialize rotary zones: {e}")))?;
                args["tolerance_mm"] = json!(tolerance_mm);
            }
        }

        if let Some(session) = self.last_sim_session.as_mut() {
            call_tool_or_query_err(session, "measure", args)
        } else {
            let mut session = self.open_session_for_env("bdd_mcp_p54_probe", env)?;
            call_tool_or_query_err(&mut session, "measure", args)
        }
    }

    pub(super) fn query_setup_clearances_impl(
        &mut self,
        env: &DriverQueryEnv<'_>,
        setup_idx: usize,
    ) -> Result<Result<SetupClearanceReport, QueryError>, StepError> {
        let mut session = self.open_session_for_env("bdd_mcp_p54_clr", env)?;
        call_tool_or_query_err(
            &mut session,
            "measure",
            json!({
                "source": "cad",
                "mode": "layout_clearances",
                "setup": setup_idx.to_string(),
            }),
        )
    }

    pub(super) fn query_sketch_inspection_impl(
        &mut self,
        env: &DriverQueryEnv<'_>,
        sketch_id: &str,
        measure_pair: Option<(usize, usize)>,
        setup_idx: Option<usize>,
    ) -> Result<Result<SketchInspectionReport, QueryError>, StepError> {
        let mut session = self.open_session_for_env("bdd_mcp_p54_sketch", env)?;
        let mut args = json!({ "sketch": sketch_id });
        if let Some((a, b)) = measure_pair {
            args["measure_pair"] = json!([a, b]);
        }
        if let Some(si) = setup_idx {
            args["setup"] = json!(si.to_string());
        }
        call_tool_or_query_err(&mut session, "sketch_inspect", args)
    }

    pub(super) fn query_tool_profile_impl(
        &mut self,
        env: &DriverQueryEnv<'_>,
        tool_id: &str,
        probe_dz_mm: &[f64],
    ) -> Result<Result<ToolProfileReport, QueryError>, StepError> {
        let mut session = if env.project.is_some() {
            self.open_session_for_env("bdd_mcp_p54_tool", env)?
        } else {
            McpSession::start(None, None, false)?
        };
        call_tool_or_query_err(
            &mut session,
            "tools_inspect",
            json!({
                "tool": tool_id,
                "probe_dz_mm": probe_dz_mm,
            }),
        )
    }

    pub(super) fn apply_measured_operation_bottom_height_impl(
        &mut self,
        project: &mut ProjectDocument,
        _cad_doc: Option<&CadDocument>,
        _cad_revision: u64,
        _cache: &ToolpathCache,
        req: SetOperationBottomHeightRequest,
    ) -> Result<Result<CommandOutcome, CommandError>, StepError> {
        if !req.z_wcs.is_finite() {
            return Ok(Err(CommandError::NonFiniteCoordinate { field: "z_wcs" }));
        }
        let Some(setup) = project.setups.get(req.setup_idx) else {
            return Ok(Err(CommandError::SetupOutOfRange {
                setup_idx: req.setup_idx,
                setup_count: project.setups.len(),
            }));
        };
        let Some(op) = setup.operations.get(req.op_idx) else {
            return Ok(Err(CommandError::OperationOutOfRange {
                setup_idx: req.setup_idx,
                op_idx: req.op_idx,
                op_count: setup.operations.len(),
            }));
        };
        let old_bottom_height = op.heights.bottom.clone();
        let setup_id = setup.id.clone();
        let op_id = op.id.clone();

        let (_dir, _proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p54_botz", project, None, None)?;
        let _ = session.call_tool_ok(
            "op_edit",
            json!({
                "setup": setup_id,
                "op": op_id,
                "bottom": format!("wcs:{}", req.z_wcs),
            }),
        )?;
        let updated = session.read_project_manifest()?;
        let new_bottom_height = HeightSpec::new(HeightReference::WcsOrigin, req.z_wcs);
        let changed = old_bottom_height != new_bottom_height;
        *project = updated;
        Ok(Ok(CommandOutcome::OperationBottomHeightUpdated {
            setup_idx: req.setup_idx,
            op_idx: req.op_idx,
            op_id,
            old_bottom_height,
            new_bottom_height,
            changed,
            invalidated_op_ids: Vec::new(),
        }))
    }

    pub(super) fn undo_measured_operation_bottom_height_impl(
        &mut self,
        _project: &mut ProjectDocument,
    ) -> Result<Option<String>, StepError> {
        Err(not_applicable(
            DriverKind::Mcp,
            "standalone headless MCP does not expose interactive Undo (Undo is provided by desktop GUI)",
        ))
    }
}
