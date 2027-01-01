use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use chip_cam::{OperationStatus, summarize_toolpath};
use chip_math::DVec3;
use chip_mcp::{CallToolResult, McpError, McpSessionExecutor};
use chip_project::{
    ProjectDocument, ProjectQuery, ProjectSession, QueryOutcome, ToolpathCache,
    compute_operation_input_hash,
    reports::{
        ClExportBundle, ClExportOperation, ClExportSetup, GenerateErrorJson, GenerateOpSummaryJson,
        GenerateReportJson, ProjectSimReportJson, SetupSimReportJson,
    },
};
use chip_sim::{
    SimComputeBackendChoice, SimEngineKind, SimResolution, SimulationMetricsReport,
    StockCaliperProbe, StockCaliperReport, evaluate_smooth_preview,
};
use chip_stock::RotaryUZoneSpec;
use crossbeam_channel::{Receiver, Sender, bounded};
use serde_json::Value;

use super::{
    GuiMcpResponse,
    helpers::{json_str, resolve_op_id_in_project, resolve_setup_idx, setup_matches},
};
use crate::app::{ChipCutterApp, tabs::TabId};

const TAB_CLOSED_ERROR: &str = "Target project tab was closed before job completed";
const NO_TAB_OPEN_ERROR: &str =
    "No project tab is currently open (Welcome View is active). Open or create a project first.";

/// Post-simulation options forwarded through background GUI MCP `simulate` jobs (`all_setups=false`).
pub(crate) struct PendingSimulateOpts {
    pub(crate) verify_tabs: bool,
    pub(crate) probe_rays: Vec<(DVec3, DVec3)>,
    pub(crate) rotary_u_zones: Vec<RotaryUZoneSpec>,
    pub(crate) surface_finish: bool,
    pub(crate) smooth_preview: bool,
    pub(crate) tolerance_mm: f64,
    pub(crate) export_stock_stl: Option<String>,
    pub(crate) report_path: Option<String>,
}

/// Pending asynchronous MCP job parked across frames while background workers execute.
///
/// Project-scoped background jobs pin their originating `tab_id` so switching tabs mid-job
/// completes against the originating tab, and closing that tab before completion returns a clean
/// structured error instead of completing against a different tab.
pub(crate) enum PendingMcpJob {
    Generate {
        tab_id: TabId,
        reply_tx: Sender<GuiMcpResponse>,
        setup_filter: Option<String>,
        op_filter: Option<String>,
        emit_cl_path: Option<String>,
    },
    SimulateAfterGenerate {
        tab_id: TabId,
        reply_tx: Sender<GuiMcpResponse>,
        setup_idx: usize,
        opts: Box<PendingSimulateOpts>,
    },
    Simulate {
        tab_id: TabId,
        reply_tx: Sender<GuiMcpResponse>,
        setup_idx: usize,
        opts: Box<PendingSimulateOpts>,
    },
    BackgroundResult {
        tab_id: TabId,
        reply_tx: Sender<GuiMcpResponse>,
        result_rx: Receiver<Result<CallToolResult, McpError>>,
    },
}

fn parse_vec3_value(val: &Value, field: &str) -> Result<DVec3, String> {
    let arr = val
        .as_array()
        .ok_or_else(|| format!("'{field}' must be a 3-element number array [x, y, z]"))?;
    if arr.len() != 3 {
        return Err(format!("'{field}' must have exactly 3 elements"));
    }
    let mut out = [0.0_f64; 3];
    for (i, item) in arr.iter().enumerate() {
        let v = item
            .as_f64()
            .filter(|x| x.is_finite())
            .ok_or_else(|| format!("'{field}[{i}]' must be a finite number"))?;
        out[i] = v;
    }
    Ok(DVec3::new(out[0], out[1], out[2]))
}

fn parse_probe_rays_arg(args: &Value) -> Result<Vec<(DVec3, DVec3)>, String> {
    let Some(val) = args.get("probe_rays") else {
        return Ok(Vec::new());
    };
    let arr = val
        .as_array()
        .ok_or_else(|| "'probe_rays' must be an array of {origin, dir} objects".to_string())?;
    let mut out = Vec::with_capacity(arr.len());
    for (i, entry) in arr.iter().enumerate() {
        let origin_v = entry
            .get("origin")
            .or_else(|| entry.get("origin_wcs"))
            .ok_or_else(|| format!("probe_rays[{i}] missing 'origin'"))?;
        let dir_v = entry
            .get("dir")
            .or_else(|| entry.get("dir_wcs"))
            .ok_or_else(|| format!("probe_rays[{i}] missing 'dir'"))?;
        let origin = parse_vec3_value(origin_v, &format!("probe_rays[{i}].origin"))?;
        let dir = parse_vec3_value(dir_v, &format!("probe_rays[{i}].dir"))?;
        let len = dir.length();
        if len <= 1e-12 {
            return Err(format!(
                "[zero-length-ray] probe_rays[{i}].dir cannot be a zero vector"
            ));
        }
        out.push((origin, dir / len));
    }
    Ok(out)
}

fn parse_rotary_u_zones_arg(args: &Value) -> Result<Vec<RotaryUZoneSpec>, String> {
    let Some(val) = args.get("rotary_u_zones") else {
        return Ok(Vec::new());
    };
    let arr = val.as_array().ok_or_else(|| {
        "'rotary_u_zones' must be an array of {u_min_mm, u_max_mm} objects".to_string()
    })?;
    let mut out = Vec::with_capacity(arr.len());
    for (i, entry) in arr.iter().enumerate() {
        let (u_min_mm, u_max_mm) = if let Some(pair) = entry.as_array() {
            if pair.len() != 2 {
                return Err(format!("rotary_u_zones[{i}] array must have 2 elements"));
            }
            let lo = pair[0]
                .as_f64()
                .ok_or_else(|| format!("rotary_u_zones[{i}][0] must be a number"))?;
            let hi = pair[1]
                .as_f64()
                .ok_or_else(|| format!("rotary_u_zones[{i}][1] must be a number"))?;
            (lo, hi)
        } else {
            let lo = entry
                .get("u_min_mm")
                .or_else(|| entry.get("u_min"))
                .and_then(Value::as_f64)
                .ok_or_else(|| format!("rotary_u_zones[{i}] missing finite 'u_min_mm'"))?;
            let hi = entry
                .get("u_max_mm")
                .or_else(|| entry.get("u_max"))
                .and_then(Value::as_f64)
                .ok_or_else(|| format!("rotary_u_zones[{i}] missing finite 'u_max_mm'"))?;
            (lo, hi)
        };
        if !u_min_mm.is_finite() || !u_max_mm.is_finite() || u_min_mm > u_max_mm {
            return Err(format!(
                "rotary_u_zones[{i}] requires finite u_min_mm <= u_max_mm (got {u_min_mm}, {u_max_mm})"
            ));
        }
        out.push(RotaryUZoneSpec { u_min_mm, u_max_mm });
    }
    Ok(out)
}

fn load_cl_bundle_into_tab_cache(
    project: &ProjectDocument,
    project_dir: Option<&Path>,
    raw_path: &str,
    cad_revision: u64,
    cache: &mut ToolpathCache,
) -> Result<(), String> {
    let path = {
        let candidate = PathBuf::from(raw_path);
        if candidate.is_relative() {
            project_dir.map_or(candidate.clone(), |dir| dir.join(&candidate))
        } else {
            candidate
        }
    };
    let raw_text = std::fs::read_to_string(&path)
        .map_err(|e| format!("failed to read CL bundle '{}': {e}", path.display()))?;
    let bundle: ClExportBundle = serde_json::from_str(&raw_text)
        .map_err(|e| format!("failed to parse CL bundle JSON '{}': {e}", path.display()))?;
    for (s_idx, setup) in project.setups.iter().enumerate() {
        for (o_idx, op) in setup.operations.iter().enumerate() {
            if let Some(entry) = bundle.find_operation(&setup.id, &op.id)
                && let Some(hash) =
                    compute_operation_input_hash(project, s_idx, o_idx, cad_revision)
            {
                cache.insert(op.id.clone(), hash, Arc::new(entry.toolpath.clone()));
            }
        }
    }
    Ok(())
}

// ─────────────────────────────────────────────────────────────────────────────
// Non-blocking `generate` and `simulate` MCP dispatch & polling
// ─────────────────────────────────────────────────────────────────────────────

impl ChipCutterApp {
    pub(super) fn poll_pending_mcp_jobs(&mut self, ctx: &egui::Context) {
        if self.mcp.pending_jobs.is_empty() {
            return;
        }
        let pending = std::mem::take(&mut self.mcp.pending_jobs);
        let mut still_pending = Vec::new();

        for job in pending {
            match job {
                PendingMcpJob::Generate {
                    tab_id,
                    reply_tx,
                    setup_filter,
                    op_filter,
                    emit_cl_path,
                } => {
                    let Some(tab) = self.tab_manager.tab_by_id(tab_id) else {
                        let _ = reply_tx.send(GuiMcpResponse::Tool(Err(McpError::Internal(
                            TAB_CLOSED_ERROR.to_string(),
                        ))));
                        continue;
                    };
                    if tab.workers.dispatcher.is_busy() {
                        still_pending.push(PendingMcpJob::Generate {
                            tab_id,
                            reply_tx,
                            setup_filter,
                            op_filter,
                            emit_cl_path,
                        });
                    } else {
                        if self.tab_manager.active_tab_id() == Some(tab_id) {
                            self.sync_viewport_scene_state();
                        }
                        ctx.request_repaint();
                        let res = self.build_generate_mcp_response(
                            tab_id,
                            setup_filter.as_deref(),
                            op_filter.as_deref(),
                            emit_cl_path.as_deref(),
                        );
                        let _ = reply_tx.send(GuiMcpResponse::Tool(res));
                    }
                }
                PendingMcpJob::SimulateAfterGenerate {
                    tab_id,
                    reply_tx,
                    setup_idx,
                    opts,
                } => {
                    let Some(tab) = self.tab_manager.tab_by_id(tab_id) else {
                        let _ = reply_tx.send(GuiMcpResponse::Tool(Err(McpError::Internal(
                            TAB_CLOSED_ERROR.to_string(),
                        ))));
                        continue;
                    };
                    if tab.workers.dispatcher.is_busy() {
                        still_pending.push(PendingMcpJob::SimulateAfterGenerate {
                            tab_id,
                            reply_tx,
                            setup_idx,
                            opts,
                        });
                    } else {
                        let gen_errors = self.collect_setup_op_errors(tab_id, setup_idx);
                        if !gen_errors.is_empty() {
                            let _ = reply_tx.send(GuiMcpResponse::Tool(Ok(CallToolResult::error(
                                format!(
                                    "toolpath generation failed before simulation: {gen_errors:?}"
                                ),
                            ))));
                        } else {
                            if let Some(tab) = self.tab_manager.tab_by_id_mut(tab_id) {
                                tab.selection.active_setup_idx = setup_idx;
                            }
                            self.trigger_simulation_for_tab_id(tab_id, ctx);
                            still_pending.push(PendingMcpJob::Simulate {
                                tab_id,
                                reply_tx,
                                setup_idx,
                                opts,
                            });
                        }
                    }
                }
                PendingMcpJob::Simulate {
                    tab_id,
                    reply_tx,
                    setup_idx,
                    opts,
                } => {
                    let Some(tab) = self.tab_manager.tab_by_id(tab_id) else {
                        let _ = reply_tx.send(GuiMcpResponse::Tool(Err(McpError::Internal(
                            TAB_CLOSED_ERROR.to_string(),
                        ))));
                        continue;
                    };
                    if tab.sim_panel.is_busy() {
                        still_pending.push(PendingMcpJob::Simulate {
                            tab_id,
                            reply_tx,
                            setup_idx,
                            opts,
                        });
                    } else {
                        if self.tab_manager.active_tab_id() == Some(tab_id) {
                            self.sync_viewport_scene_state();
                        }
                        ctx.request_repaint();
                        let res = self.build_simulate_mcp_response(tab_id, setup_idx, &opts);
                        let _ = reply_tx.send(GuiMcpResponse::Tool(res));
                    }
                }
                PendingMcpJob::BackgroundResult {
                    tab_id,
                    reply_tx,
                    result_rx,
                } => {
                    if self.tab_manager.tab_by_id(tab_id).is_none() {
                        let _ = reply_tx.send(GuiMcpResponse::Tool(Err(McpError::Internal(
                            TAB_CLOSED_ERROR.to_string(),
                        ))));
                        continue;
                    }
                    match result_rx.try_recv() {
                        Ok(res) => {
                            let _ = reply_tx.send(GuiMcpResponse::Tool(res));
                        }
                        Err(crossbeam_channel::TryRecvError::Empty) => {
                            still_pending.push(PendingMcpJob::BackgroundResult {
                                tab_id,
                                reply_tx,
                                result_rx,
                            });
                        }
                        Err(crossbeam_channel::TryRecvError::Disconnected) => {
                            let _ = reply_tx.send(GuiMcpResponse::Tool(Err(McpError::Internal(
                                "background MCP worker terminated unexpectedly".to_string(),
                            ))));
                        }
                    }
                }
            }
        }

        self.mcp.pending_jobs = still_pending;
        if !self.mcp.pending_jobs.is_empty() {
            ctx.request_repaint();
        }
    }

    pub(super) fn dispatch_mcp_generate(
        &mut self,
        ctx: &egui::Context,
        args: &Value,
        reply_tx: Sender<GuiMcpResponse>,
    ) {
        let Some(tab_id) = self.tab_manager.active_tab_id() else {
            let _ = reply_tx.send(GuiMcpResponse::Tool(Ok(CallToolResult::error(
                NO_TAB_OPEN_ERROR,
            ))));
            return;
        };
        if self.effective_cad_arc().is_none() {
            let _ = reply_tx.send(GuiMcpResponse::Tool(Ok(CallToolResult::error(
                "Cannot generate toolpaths: load a STEP model or 2D Sketch first.",
            ))));
            return;
        }

        let setup_filter = json_str(args, "setup")
            .or_else(|| json_str(args, "setup_id"))
            .map(str::to_string);
        let op_filter = json_str(args, "op")
            .or_else(|| json_str(args, "op_id"))
            .map(str::to_string);
        let emit_cl_path = json_str(args, "emit_cl_path").map(str::to_string);

        let (only_setup_idx, resolved_op_id) = {
            let Some(tab) = self.tab_manager.tab_by_id(tab_id) else {
                let _ = reply_tx.send(GuiMcpResponse::Tool(Err(McpError::Internal(
                    TAB_CLOSED_ERROR.to_string(),
                ))));
                return;
            };
            let only_setup_idx = match setup_filter.as_deref() {
                Some(sf) => match resolve_setup_idx(tab.project(), Some(sf)) {
                    Ok(si) => Some(si),
                    Err(e) => {
                        let _ = reply_tx.send(GuiMcpResponse::Tool(Ok(CallToolResult::error(e))));
                        return;
                    }
                },
                None => None,
            };
            let resolved_op_id = if let Some(of) = op_filter.as_deref() {
                match resolve_op_id_in_project(tab.project(), of, only_setup_idx) {
                    Ok((si, op_id)) => Some((si, op_id)),
                    Err(e) => {
                        let _ = reply_tx.send(GuiMcpResponse::Tool(Ok(CallToolResult::error(e))));
                        return;
                    }
                }
            } else {
                None
            };
            (only_setup_idx, resolved_op_id)
        };

        if let Some(tab) = self.tab_manager.tab_by_id_mut(tab_id) {
            tab.overlay_prefs.auto_sim_after_gen = false;
        }
        if let Some((si, op_id)) = resolved_op_id {
            self.trigger_generate_dirty(Some(si), Some(&op_id));
        } else {
            self.trigger_generate_dirty(only_setup_idx, None);
        }

        let is_busy = self
            .tab_manager
            .tab_by_id(tab_id)
            .is_some_and(|t| t.workers.dispatcher.is_busy());
        if is_busy {
            self.mcp.pending_jobs.push(PendingMcpJob::Generate {
                tab_id,
                reply_tx,
                setup_filter,
                op_filter,
                emit_cl_path,
            });
            ctx.request_repaint();
        } else {
            self.sync_viewport_scene_state();
            let res = self.build_generate_mcp_response(
                tab_id,
                setup_filter.as_deref(),
                op_filter.as_deref(),
                emit_cl_path.as_deref(),
            );
            let _ = reply_tx.send(GuiMcpResponse::Tool(res));
        }
    }

    fn build_generate_mcp_response(
        &self,
        tab_id: TabId,
        setup_filter: Option<&str>,
        op_filter: Option<&str>,
        emit_cl_path: Option<&str>,
    ) -> Result<CallToolResult, McpError> {
        let Some(tab) = self.tab_manager.tab_by_id(tab_id) else {
            return Err(McpError::Internal(TAB_CLOSED_ERROR.to_string()));
        };
        let Some((_, cad_rev)) = tab.effective_cad_arc() else {
            return Ok(CallToolResult::error("no CAD model or sketch loaded"));
        };

        let mut ops_out = Vec::new();
        let mut setup_summaries = Vec::new();
        let mut executed_op_ids = Vec::new();
        let mut errors = Vec::new();
        let mut cl_bundle = ClExportBundle::new(&tab.project().project_name);
        let mut cl_setups = Vec::new();
        let mut generated_count = 0usize;
        let mut warning_count = 0usize;
        let mut total_est_sec = 0.0_f64;

        for (si, setup) in tab.project().setups.iter().enumerate() {
            if let Some(sf) = setup_filter
                && !setup_matches(setup, si, sf)
            {
                continue;
            }
            let setup_summary = match tab.query_project(
                ProjectQuery::InspectToolpathSummary {
                    setup_idx: si,
                    op_idx: None,
                },
                Some(&self.global_tools),
            ) {
                Ok(QueryOutcome::ToolpathSummary(rep)) => Some(rep),
                _ => None,
            };
            let mut setup_cl_op_ids = Vec::new();
            for (oi, op) in setup.operations.iter().enumerate() {
                if let Some(of) = op_filter
                    && !op.id.eq_ignore_ascii_case(of)
                    && !op.name.eq_ignore_ascii_case(of)
                {
                    continue;
                }
                if op.suppressed {
                    continue;
                }
                if let OperationStatus::Error { message } = &op.runtime_status {
                    errors.push(GenerateErrorJson::new(
                        Some(setup.id.clone()),
                        Some(op.id.clone()),
                        format!("{}/{}", setup.id, op.id),
                        message.clone(),
                    ));
                }
                if let Some((_, tp)) =
                    tab.toolpath_cache
                        .get_for_operation(tab.project(), si, oi, cad_rev)
                {
                    generated_count += 1;
                    executed_op_ids.push(op.id.clone());
                    let op_summary = setup_summary
                        .as_ref()
                        .and_then(|s| s.operations.iter().find(|r| r.op_id == op.id))
                        .cloned()
                        .unwrap_or_else(|| summarize_toolpath(op, tp.as_ref()));
                    total_est_sec += op_summary.total_est_time_sec;
                    warning_count += op_summary.warnings.len();
                    ops_out.push(GenerateOpSummaryJson::from_toolpath_summary(
                        &setup.id,
                        &setup.name,
                        "clean",
                        op_summary,
                        Some(tp.as_ref()),
                    ));
                    if emit_cl_path.is_some() {
                        setup_cl_op_ids.push(op.id.clone());
                        cl_bundle.insert_operation(ClExportOperation {
                            setup_id: setup.id.clone(),
                            setup_name: setup.name.clone(),
                            op_id: op.id.clone(),
                            op_name: op.name.clone(),
                            op_kind: op.kind.label().to_string(),
                            toolpath: (*tp).clone(),
                        });
                    }
                } else if let OperationStatus::Error { message } = &op.runtime_status {
                    ops_out.push(GenerateOpSummaryJson::empty_with_status(
                        &setup.id,
                        &setup.name,
                        &op.id,
                        &op.name,
                        op.kind,
                        "error",
                        Some(message.clone()),
                    ));
                }
            }
            if emit_cl_path.is_some() && !setup_cl_op_ids.is_empty() {
                cl_setups.push(ClExportSetup {
                    setup_id: setup.id.clone(),
                    setup_name: setup.name.clone(),
                    operation_ids: setup_cl_op_ids,
                });
            }
            if let Some(summary) = setup_summary {
                setup_summaries.push(summary);
            }
        }
        cl_bundle.setups = cl_setups;

        let emitted_cl = if let Some(emit_path) = emit_cl_path {
            let p = PathBuf::from(emit_path);
            if let Some(parent) = p.parent().filter(|d| !d.as_os_str().is_empty())
                && let Err(e) = std::fs::create_dir_all(parent)
            {
                return Ok(CallToolResult::error(format!(
                    "failed to create directory: {e}"
                )));
            }
            let text = serde_json::to_string_pretty(&cl_bundle)
                .map_err(|e| McpError::Internal(e.to_string()))?;
            if let Err(e) = std::fs::write(&p, text) {
                return Ok(CallToolResult::error(format!(
                    "failed to write CL bundle '{}': {e}",
                    p.display()
                )));
            }
            Some(p.display().to_string())
        } else {
            None
        };

        let report = GenerateReportJson {
            project_name: tab.project().project_name.clone(),
            passed: errors.is_empty(),
            generated_count,
            cached_count: 0,
            error_count: errors.len(),
            warning_count,
            total_est_time_sec: total_est_sec,
            emitted_cl_path: emitted_cl,
            operations: ops_out,
            setup_summaries,
            executed_op_ids,
            errors,
        };
        CallToolResult::json(&report)
    }

    pub(super) fn dispatch_mcp_simulate(
        &mut self,
        ctx: &egui::Context,
        args: &Value,
        reply_tx: Sender<GuiMcpResponse>,
    ) {
        let Some(tab_id) = self.tab_manager.active_tab_id() else {
            let _ = reply_tx.send(GuiMcpResponse::Tool(Ok(CallToolResult::error(
                NO_TAB_OPEN_ERROR,
            ))));
            return;
        };
        if self.effective_cad_arc().is_none() {
            let _ = reply_tx.send(GuiMcpResponse::Tool(Ok(CallToolResult::error(
                "Cannot simulate: load a STEP model or 2D Sketch first.",
            ))));
            return;
        }

        let all_setups = args
            .get("all_setups")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let initial_stock_from_part = args
            .get("initial_stock_from_part")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if all_setups || initial_stock_from_part {
            self.dispatch_mcp_background_tool_for_tab(
                ctx,
                tab_id,
                "simulate",
                args.clone(),
                reply_tx,
            );
            return;
        }

        // Parse & validate all simulation arguments strictly before mutating panel state.
        let parsed_engine = match json_str(args, "engine") {
            Some(raw) => match SimEngineKind::from_str_loose(raw) {
                Ok(e) => Some(e),
                Err(e) => {
                    let _ = reply_tx.send(GuiMcpResponse::Tool(Ok(CallToolResult::error(e))));
                    return;
                }
            },
            None => None,
        };
        let parsed_resolution = match json_str(args, "resolution") {
            Some(raw) => match SimResolution::from_str_loose(raw) {
                Ok(r) => r,
                Err(e) => {
                    let _ = reply_tx.send(GuiMcpResponse::Tool(Ok(CallToolResult::error(e))));
                    return;
                }
            },
            None => SimResolution::Standard,
        };
        let parsed_backend = match json_str(args, "backend") {
            Some(raw) => match SimComputeBackendChoice::from_str_loose(raw) {
                Ok(b) => b,
                Err(e) => {
                    let _ = reply_tx.send(GuiMcpResponse::Tool(Ok(CallToolResult::error(e))));
                    return;
                }
            },
            None => SimComputeBackendChoice::Auto,
        };
        let probe_rays = match parse_probe_rays_arg(args) {
            Ok(r) => r,
            Err(e) => {
                let _ = reply_tx.send(GuiMcpResponse::Tool(Ok(CallToolResult::error(e))));
                return;
            }
        };
        let rotary_u_zones = match parse_rotary_u_zones_arg(args) {
            Ok(z) => z,
            Err(e) => {
                let _ = reply_tx.send(GuiMcpResponse::Tool(Ok(CallToolResult::error(e))));
                return;
            }
        };
        let verify_tabs = args
            .get("verify_tabs")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let surface_finish = args
            .get("surface_finish")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let smooth_preview = args
            .get("smooth_preview")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let tolerance_mm = args
            .get("tolerance_mm")
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite())
            .unwrap_or(0.05)
            .abs()
            .max(1e-4);
        let cl_bundle_path = json_str(args, "cl_bundle_path")
            .or_else(|| json_str(args, "from_cl_bundle"))
            .map(str::to_string);

        let (setup_idx, needs_gen) = {
            let Some(tab) = self.tab_manager.tab_by_id_mut(tab_id) else {
                let _ = reply_tx.send(GuiMcpResponse::Tool(Err(McpError::Internal(
                    TAB_CLOSED_ERROR.to_string(),
                ))));
                return;
            };
            let setup_idx = match resolve_setup_idx(tab.project(), json_str(args, "setup")) {
                Ok(si) => si,
                Err(e) => {
                    let _ = reply_tx.send(GuiMcpResponse::Tool(Ok(CallToolResult::error(e))));
                    return;
                }
            };

            if let Some(eng) = parsed_engine {
                tab.sim_panel.engine = eng;
                tab.sim_panel.engine_explicit = true;
            } else {
                tab.sim_panel.engine = SimEngineKind::Heightmap;
                tab.sim_panel.engine_explicit = false;
            }
            tab.sim_panel.resolution = parsed_resolution;
            tab.sim_panel.backend_choice = parsed_backend;
            if let Some(gt) = args.get("gouge_tol_mm").and_then(Value::as_f64)
                && gt.is_finite()
            {
                tab.sim_panel.verify_config.gouge_tol_mm = gt.abs().max(1e-4);
            }

            let needs_gen = if let Some(ref cl_path) = cl_bundle_path {
                let cad_rev = tab.effective_cad_arc().map_or(0, |(_, r)| r);
                let proj_dir = tab.active_project_dir().map(Path::to_path_buf);
                let project_clone = tab.project().clone();
                if let Err(e) = load_cl_bundle_into_tab_cache(
                    &project_clone,
                    proj_dir.as_deref(),
                    cl_path,
                    cad_rev,
                    &mut tab.toolpath_cache,
                ) {
                    let _ = reply_tx.send(GuiMcpResponse::Tool(Ok(CallToolResult::error(e))));
                    return;
                }
                let inflight = tab.workers.dispatcher.in_flight_ids();
                tab.doc_session
                    .reconcile_runtime_statuses(&tab.toolpath_cache, cad_rev, &inflight);
                false
            } else {
                tab.project().setups[setup_idx]
                    .operations
                    .iter()
                    .any(|o| !o.suppressed && !matches!(o.runtime_status, OperationStatus::Clean))
            };
            tab.overlay_prefs.auto_sim_after_gen = false;
            (setup_idx, needs_gen)
        };

        let opts = Box::new(PendingSimulateOpts {
            verify_tabs,
            probe_rays,
            rotary_u_zones,
            surface_finish,
            smooth_preview,
            tolerance_mm,
            export_stock_stl: json_str(args, "export_stock_stl").map(str::to_string),
            report_path: json_str(args, "report_path").map(str::to_string),
        });

        if needs_gen {
            self.trigger_generate_dirty(Some(setup_idx), None);
        }
        let gen_busy = self
            .tab_manager
            .tab_by_id(tab_id)
            .is_some_and(|t| t.workers.dispatcher.is_busy());
        if gen_busy {
            self.mcp
                .pending_jobs
                .push(PendingMcpJob::SimulateAfterGenerate {
                    tab_id,
                    reply_tx,
                    setup_idx,
                    opts,
                });
            ctx.request_repaint();
            return;
        }

        let gen_errors = self.collect_setup_op_errors(tab_id, setup_idx);
        if !gen_errors.is_empty() {
            let _ = reply_tx.send(GuiMcpResponse::Tool(Ok(CallToolResult::error(format!(
                "toolpath generation failed before simulation: {gen_errors:?}"
            )))));
            return;
        }

        if let Some(tab) = self.tab_manager.tab_by_id_mut(tab_id) {
            tab.selection.active_setup_idx = setup_idx;
        }
        self.trigger_simulation_for_tab_id(tab_id, ctx);
        let sim_busy = self
            .tab_manager
            .tab_by_id(tab_id)
            .is_some_and(|t| t.sim_panel.is_busy());
        if sim_busy {
            self.mcp.pending_jobs.push(PendingMcpJob::Simulate {
                tab_id,
                reply_tx,
                setup_idx,
                opts,
            });
            ctx.request_repaint();
        } else {
            let res = self.build_simulate_mcp_response(tab_id, setup_idx, &opts);
            let _ = reply_tx.send(GuiMcpResponse::Tool(res));
        }
    }

    /// Dispatches a heavy, non-document-mutating core MCP pipeline tool (`build_gcode`,
    /// `verify_gcode`, multi-setup `simulate`) onto a dedicated background OS thread so the
    /// `egui` UI thread stays non-blocking and responsive while generation/simulation/posting run.
    pub(super) fn dispatch_mcp_background_tool(
        &mut self,
        ctx: &egui::Context,
        name: &str,
        args: Value,
        reply_tx: Sender<GuiMcpResponse>,
    ) {
        let Some(tab_id) = self.tab_manager.active_tab_id() else {
            let _ = reply_tx.send(GuiMcpResponse::Tool(Ok(CallToolResult::error(
                NO_TAB_OPEN_ERROR,
            ))));
            return;
        };
        self.dispatch_mcp_background_tool_for_tab(ctx, tab_id, name, args, reply_tx);
    }

    fn dispatch_mcp_background_tool_for_tab(
        &mut self,
        ctx: &egui::Context,
        tab_id: TabId,
        name: &str,
        args: Value,
        reply_tx: Sender<GuiMcpResponse>,
    ) {
        let Some(tab) = self.tab_manager.tab_by_id(tab_id) else {
            let _ = reply_tx.send(GuiMcpResponse::Tool(Err(McpError::Internal(
                TAB_CLOSED_ERROR.to_string(),
            ))));
            return;
        };
        let mut session_clone = ProjectSession::new(tab.project().clone());
        let mut assets_clone = self.snapshot_mcp_cad_assets();
        let mut cache_clone = tab.toolpath_cache.clone();
        let mut sim_results_clone = self.snapshot_mcp_sim_results();
        let mut mcp_ctx = self.build_mcp_session_context();
        let tool_name = name.to_string();
        let egui_ctx = ctx.clone();
        let (res_tx, res_rx) = bounded(1);
        let run_tool = move || {
            let mut guard = None;
            let res = McpSessionExecutor::execute_tool_in_session_with_sim(
                &mut session_clone,
                &mut assets_clone,
                &mut cache_clone,
                &mut sim_results_clone,
                &mut mcp_ctx,
                &mut guard,
                &tool_name,
                args,
            );
            let _ = res_tx.send(res);
            egui_ctx.request_repaint();
        };
        let spawned = std::thread::Builder::new()
            .name(format!("chip-mcp-{name}"))
            .spawn(run_tool);
        if let Err(err) = spawned {
            let _ = reply_tx.send(GuiMcpResponse::Tool(Err(McpError::Internal(format!(
                "failed to spawn background MCP worker thread for '{name}': {err}"
            )))));
            return;
        }
        self.mcp.pending_jobs.push(PendingMcpJob::BackgroundResult {
            tab_id,
            reply_tx,
            result_rx: res_rx,
        });
        ctx.request_repaint();
    }

    fn collect_setup_op_errors(&self, tab_id: TabId, setup_idx: usize) -> Vec<String> {
        let Some(tab) = self.tab_manager.tab_by_id(tab_id) else {
            return Vec::new();
        };
        let Some(setup) = tab.project().setups.get(setup_idx) else {
            return Vec::new();
        };
        setup
            .operations
            .iter()
            .filter_map(|op| match &op.runtime_status {
                OperationStatus::Error { message } if !op.suppressed => {
                    Some(format!("{}/{}: {message}", setup.id, op.id))
                }
                _ => None,
            })
            .collect()
    }

    fn build_simulate_mcp_response(
        &self,
        tab_id: TabId,
        setup_idx: usize,
        opts: &PendingSimulateOpts,
    ) -> Result<CallToolResult, McpError> {
        let Some(tab) = self.tab_manager.tab_by_id(tab_id) else {
            return Err(McpError::Internal(TAB_CLOSED_ERROR.to_string()));
        };
        if let Some(err) = &tab.sim_panel.last_error {
            return Ok(CallToolResult::error(err.clone()));
        }
        let Some(res) = &tab.sim_panel.active_result else {
            return Ok(CallToolResult::error(
                "simulation completed without producing a result",
            ));
        };
        let setup = tab
            .project()
            .setups
            .get(setup_idx)
            .ok_or_else(|| McpError::Internal(format!("invalid setup index {setup_idx}")))?;

        let mut metrics = SimulationMetricsReport::from_setup_result(
            &setup.id,
            &setup.name,
            res,
            opts.surface_finish,
        );
        if (opts.tolerance_mm - 0.05).abs() > 1e-6
            && let Some(recomputed) = res.compute_error_report_at_tolerance(opts.tolerance_mm)
        {
            metrics.error_report = Some(recomputed);
        }
        if opts.surface_finish && metrics.surface_finish_report.is_none() {
            let material = tab.project().effective_workpiece_material();
            metrics.surface_finish_report =
                Some(res.evaluate_surface_finish(&res.final_stock, &material, None));
        }

        let smooth_preview = opts
            .smooth_preview
            .then(|| evaluate_smooth_preview(res, opts.tolerance_mm));

        let mut ray_probes = Vec::with_capacity(opts.probe_rays.len());
        for &(origin, dir) in &opts.probe_rays {
            match tab.query_project(
                ProjectQuery::ProbeSimulatedStock {
                    setup_idx,
                    probe: StockCaliperProbe::Ray {
                        origin_wcs: [origin.x, origin.y, origin.z],
                        dir_wcs: [dir.x, dir.y, dir.z],
                    },
                },
                Some(&self.global_tools),
            ) {
                Ok(QueryOutcome::StockCaliper(StockCaliperReport::Ray(ray_rep))) => {
                    ray_probes.push(ray_rep);
                }
                Ok(_) => {
                    return Ok(CallToolResult::error(
                        "unexpected query outcome for Ray probe",
                    ));
                }
                Err(e) => {
                    return Ok(CallToolResult::error(format!("ray probe failed: {e}")));
                }
            }
        }

        let tab_verification = if opts.verify_tabs {
            match tab.query_project(
                ProjectQuery::ProbeSimulatedStock {
                    setup_idx,
                    probe: StockCaliperProbe::VerifyTabs,
                },
                Some(&self.global_tools),
            ) {
                Ok(QueryOutcome::StockCaliper(StockCaliperReport::VerifyTabs(tab_rep))) => {
                    Some(tab_rep)
                }
                Ok(_) => {
                    return Ok(CallToolResult::error(
                        "unexpected query outcome for VerifyTabs probe",
                    ));
                }
                Err(e) => {
                    return Ok(CallToolResult::error(format!(
                        "tab verification failed: {e}"
                    )));
                }
            }
        } else {
            None
        };

        let rotary_zone_metrics = if opts.rotary_u_zones.is_empty() {
            None
        } else {
            match tab.query_project(
                ProjectQuery::ProbeSimulatedStock {
                    setup_idx,
                    probe: StockCaliperProbe::RotaryUZones {
                        zones: opts.rotary_u_zones.clone(),
                        tolerance_mm: opts.tolerance_mm,
                    },
                },
                Some(&self.global_tools),
            ) {
                Ok(QueryOutcome::StockCaliper(StockCaliperReport::RotaryUZones(rot_rep))) => {
                    Some(rot_rep)
                }
                // Match standalone MCP: non-cylindrical setups omit rotary_zone_metrics.
                Ok(_) | Err(_) => None,
            }
        };

        let (exported_stl, exported_stl_triangles) =
            if let Some(stl_path) = opts.export_stock_stl.as_deref() {
                let p = PathBuf::from(stl_path);
                let mesh = res.extract_stock_mesh_with_options(
                    &res.final_stock,
                    chip_sim::SimMeshOptions::new(
                        chip_sim::SimStockColorMode::Metallic,
                        opts.smooth_preview,
                    ),
                );
                let mut tris = Vec::with_capacity(mesh.indices.len() / 3);
                for tri in mesh.indices.as_chunks::<3>().0 {
                    let (Some(v0), Some(v1), Some(v2)) = (
                        mesh.vertices.get(tri[0] as usize),
                        mesh.vertices.get(tri[1] as usize),
                        mesh.vertices.get(tri[2] as usize),
                    ) else {
                        continue;
                    };
                    tris.push([
                        DVec3::new(
                            f64::from(v0.pos_mm[0]),
                            f64::from(v0.pos_mm[1]),
                            f64::from(v0.pos_mm[2]),
                        ),
                        DVec3::new(
                            f64::from(v1.pos_mm[0]),
                            f64::from(v1.pos_mm[1]),
                            f64::from(v1.pos_mm[2]),
                        ),
                        DVec3::new(
                            f64::from(v2.pos_mm[0]),
                            f64::from(v2.pos_mm[1]),
                            f64::from(v2.pos_mm[2]),
                        ),
                    ]);
                }
                if let Some(parent) = p.parent().filter(|d| !d.as_os_str().is_empty())
                    && let Err(e) = std::fs::create_dir_all(parent)
                {
                    return Ok(CallToolResult::error(format!(
                        "failed to create directory '{}': {e}",
                        parent.display()
                    )));
                }
                let stl_bytes = chip_cad::encode_binary_stl("chipcutter_sim_stock", &tris);
                if let Err(e) = std::fs::write(&p, stl_bytes) {
                    return Ok(CallToolResult::error(format!(
                        "failed to write STL '{}': {e}",
                        p.display()
                    )));
                }
                (Some(p.display().to_string()), Some(tris.len()))
            } else {
                (None, None)
            };

        let zero_tabs_fail = opts.verify_tabs
            && tab_verification
                .as_ref()
                .is_none_or(|tv| tv.total_tabs == 0);
        let mut setup_report =
            SetupSimReportJson::from_metrics(metrics, res.resolution, res.timing)
                .with_smooth_preview(smooth_preview)
                .with_ray_probes(ray_probes)
                .with_tab_verification(tab_verification)
                .with_rotary_zone_metrics(rotary_zone_metrics)
                .with_exported_stock_stl(exported_stl, exported_stl_triangles);
        if zero_tabs_fail {
            setup_report.passed = false;
        }

        let report = ProjectSimReportJson::from_setups(
            &tab.project().project_name,
            vec![setup_report],
            false,
            None,
        );

        if let Some(rp) = opts.report_path.as_deref() {
            let p = PathBuf::from(rp);
            if let Some(parent) = p.parent().filter(|d| !d.as_os_str().is_empty())
                && let Err(e) = std::fs::create_dir_all(parent)
            {
                return Ok(CallToolResult::error(format!(
                    "failed to create directory '{}': {e}",
                    parent.display()
                )));
            }
            let text = serde_json::to_string_pretty(&report)
                .map_err(|e| McpError::Internal(e.to_string()))?;
            if let Err(e) = std::fs::write(&p, text) {
                return Ok(CallToolResult::error(format!(
                    "failed to write simulation report '{}': {e}",
                    p.display()
                )));
            }
        }

        CallToolResult::json(&report)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tab_job_tests {
    use super::*;
    use crate::app::tabs::TabId;

    fn empty_sim_opts() -> Box<PendingSimulateOpts> {
        Box::new(PendingSimulateOpts {
            verify_tabs: false,
            probe_rays: Vec::new(),
            rotary_u_zones: Vec::new(),
            surface_finish: false,
            smooth_preview: false,
            tolerance_mm: 0.05,
            export_stock_stl: None,
            report_path: None,
        })
    }

    #[test]
    fn pending_mcp_job_returns_error_if_pinned_tab_was_closed() {
        let ctx = egui::Context::default();
        let mut app = ChipCutterApp::new_headless_welcome(&ctx);
        let tab_a = app.open_new_blank_tab("Tab A");
        let _tab_b = app.open_new_blank_tab("Tab B");

        let (tx, rx) = crossbeam_channel::bounded(1);
        app.mcp.pending_jobs.push(PendingMcpJob::Generate {
            tab_id: tab_a,
            reply_tx: tx,
            setup_filter: None,
            op_filter: None,
            emit_cl_path: None,
        });

        // Close Tab A while Tab B remains active — job MUST error instead of targeting Tab B!
        app.request_close_tab(tab_a);
        assert_eq!(app.tab_count(), 1);
        assert_ne!(app.active_tab_id(), Some(tab_a));

        app.poll_pending_mcp_jobs(&ctx);

        let reply = rx.try_recv().expect("expected closed-tab MCP reply");
        match reply {
            GuiMcpResponse::Tool(Err(McpError::Internal(msg))) => {
                assert!(
                    msg.contains("closed before job completed"),
                    "unexpected error message: {msg}"
                );
            }
            _ => panic!("expected Internal closed-tab error"),
        }

        // Also test a completely bogus tab ID when zero tabs are open.
        app.clear_all_tabs_headless();
        let (tx2, rx2) = crossbeam_channel::bounded(1);
        app.mcp.pending_jobs.push(PendingMcpJob::Simulate {
            tab_id: TabId(9999),
            reply_tx: tx2,
            setup_idx: 0,
            opts: empty_sim_opts(),
        });
        app.poll_pending_mcp_jobs(&ctx);
        let reply2 = rx2.try_recv().expect("expected closed-tab sim reply");
        assert!(matches!(
            reply2,
            GuiMcpResponse::Tool(Err(McpError::Internal(ref m))) if m.contains("closed")
        ));
    }

    #[test]
    fn background_mcp_dispatch_runs_verify_gcode_off_ui_thread_and_delivers_reply() {
        let ctx = egui::Context::default();
        let mut app = ChipCutterApp::new_headless(&ctx);
        let (tx, rx) = crossbeam_channel::bounded(1);
        app.dispatch_mcp_background_tool(
            &ctx,
            "verify_gcode",
            serde_json::json!({
                "gcode_text": "G21 G90 G54\nT1 M6\nS12000 M3\nG0 X0 Y0 Z10\nG1 Z-1 F300\nG1 X10 F600\nG0 Z10\nM30\n",
                "backend": "cpu",
                "resolution": "standard"
            }),
            tx,
        );
        assert_eq!(
            app.mcp.pending_jobs.len(),
            1,
            "verify_gcode must park as a non-blocking PendingMcpJob::BackgroundResult"
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        let reply = loop {
            app.poll_pending_mcp_jobs(&ctx);
            if let Ok(resp) = rx.try_recv() {
                break resp;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "timed out waiting for background verify_gcode job"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        match reply {
            GuiMcpResponse::Tool(Ok(res)) => {
                assert!(
                    !res.is_error,
                    "expected passing verify_gcode result, got: {res:?}"
                );
            }
            GuiMcpResponse::Tool(Err(err)) => {
                panic!("expected Ok tool reply for verify_gcode, got Err: {err}");
            }
            GuiMcpResponse::Resource(_) => {
                panic!("expected Tool reply for verify_gcode, got Resource");
            }
        }
    }
}
