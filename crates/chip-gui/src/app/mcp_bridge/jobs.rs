use std::{collections::BTreeMap, path::PathBuf};

use chip_cam::OperationStatus;
use chip_math::DVec3;
use chip_mcp::{CallToolResult, McpError, McpSessionExecutor};
use chip_sim::{SimComputeBackendChoice, SimEngineKind, SimResolution, SimSeverity};
use crossbeam_channel::{Receiver, Sender, bounded};
use serde_json::{Value, json};

use super::{
    GuiMcpResponse,
    helpers::{json_str, resolve_op_id_in_project, resolve_setup_idx, setup_matches},
};
use crate::app::ChipCutterApp;

/// Pending asynchronous MCP job parked across frames while background workers execute.
pub(crate) enum PendingMcpJob {
    Generate {
        reply_tx: Sender<GuiMcpResponse>,
        setup_filter: Option<String>,
        op_filter: Option<String>,
        emit_cl_path: Option<String>,
    },
    SimulateAfterGenerate {
        reply_tx: Sender<GuiMcpResponse>,
        setup_idx: usize,
        export_stock_stl: Option<String>,
        report_path: Option<String>,
    },
    Simulate {
        reply_tx: Sender<GuiMcpResponse>,
        setup_idx: usize,
        export_stock_stl: Option<String>,
        report_path: Option<String>,
    },
    BackgroundResult {
        reply_tx: Sender<GuiMcpResponse>,
        result_rx: Receiver<Result<CallToolResult, McpError>>,
    },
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
                    reply_tx,
                    setup_filter,
                    op_filter,
                    emit_cl_path,
                } => {
                    if self.workers.dispatcher.is_busy() {
                        still_pending.push(PendingMcpJob::Generate {
                            reply_tx,
                            setup_filter,
                            op_filter,
                            emit_cl_path,
                        });
                    } else {
                        self.sync_viewport_scene_state();
                        ctx.request_repaint();
                        let res = self.build_generate_mcp_response(
                            setup_filter.as_deref(),
                            op_filter.as_deref(),
                            emit_cl_path.as_deref(),
                        );
                        let _ = reply_tx.send(GuiMcpResponse::Tool(res));
                    }
                }
                PendingMcpJob::SimulateAfterGenerate {
                    reply_tx,
                    setup_idx,
                    export_stock_stl,
                    report_path,
                } => {
                    if self.workers.dispatcher.is_busy() {
                        still_pending.push(PendingMcpJob::SimulateAfterGenerate {
                            reply_tx,
                            setup_idx,
                            export_stock_stl,
                            report_path,
                        });
                    } else {
                        let gen_errors = self.collect_setup_op_errors(setup_idx);
                        if !gen_errors.is_empty() {
                            let _ = reply_tx.send(GuiMcpResponse::Tool(Ok(CallToolResult::error(
                                format!(
                                    "toolpath generation failed before simulation: {gen_errors:?}"
                                ),
                            ))));
                        } else {
                            self.selection.active_setup_idx = setup_idx;
                            self.trigger_active_setup_simulation(ctx);
                            still_pending.push(PendingMcpJob::Simulate {
                                reply_tx,
                                setup_idx,
                                export_stock_stl,
                                report_path,
                            });
                        }
                    }
                }
                PendingMcpJob::Simulate {
                    reply_tx,
                    setup_idx,
                    export_stock_stl,
                    report_path,
                } => {
                    if self.sim_panel.is_busy() {
                        still_pending.push(PendingMcpJob::Simulate {
                            reply_tx,
                            setup_idx,
                            export_stock_stl,
                            report_path,
                        });
                    } else {
                        self.sync_viewport_scene_state();
                        ctx.request_repaint();
                        let res = self.build_simulate_mcp_response(
                            setup_idx,
                            export_stock_stl.as_deref(),
                            report_path.as_deref(),
                        );
                        let _ = reply_tx.send(GuiMcpResponse::Tool(res));
                    }
                }
                PendingMcpJob::BackgroundResult {
                    reply_tx,
                    result_rx,
                } => match result_rx.try_recv() {
                    Ok(res) => {
                        let _ = reply_tx.send(GuiMcpResponse::Tool(res));
                    }
                    Err(crossbeam_channel::TryRecvError::Empty) => {
                        still_pending.push(PendingMcpJob::BackgroundResult {
                            reply_tx,
                            result_rx,
                        });
                    }
                    Err(crossbeam_channel::TryRecvError::Disconnected) => {
                        let _ = reply_tx.send(GuiMcpResponse::Tool(Err(McpError::Internal(
                            "background MCP worker terminated unexpectedly".to_string(),
                        ))));
                    }
                },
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
        if self.effective_cad_arc().is_none() {
            let _ = reply_tx.send(GuiMcpResponse::Tool(Ok(CallToolResult::error(
                "Cannot generate toolpaths: load a STEP model or 2D Sketch first.",
            ))));
            return;
        }

        let setup_filter = json_str(args, "setup").map(str::to_string);
        let op_filter = json_str(args, "op").map(str::to_string);
        let emit_cl_path = json_str(args, "emit_cl_path").map(str::to_string);

        let only_setup_idx = match setup_filter.as_deref() {
            Some(sf) => match resolve_setup_idx(&self.project, Some(sf)) {
                Ok(si) => Some(si),
                Err(e) => {
                    let _ = reply_tx.send(GuiMcpResponse::Tool(Ok(CallToolResult::error(e))));
                    return;
                }
            },
            None => None,
        };

        let resolved_op_id = if let Some(of) = op_filter.as_deref() {
            match resolve_op_id_in_project(&self.project, of, only_setup_idx) {
                Ok((si, op_id)) => Some((si, op_id)),
                Err(e) => {
                    let _ = reply_tx.send(GuiMcpResponse::Tool(Ok(CallToolResult::error(e))));
                    return;
                }
            }
        } else {
            None
        };

        self.overlay_prefs.auto_sim_after_gen = false;
        if let Some((si, op_id)) = resolved_op_id {
            self.trigger_generate_dirty(Some(si), Some(&op_id));
        } else {
            self.trigger_generate_dirty(only_setup_idx, None);
        }

        if self.workers.dispatcher.is_busy() {
            self.mcp.pending_jobs.push(PendingMcpJob::Generate {
                reply_tx,
                setup_filter,
                op_filter,
                emit_cl_path,
            });
            ctx.request_repaint();
        } else {
            self.sync_viewport_scene_state();
            let res = self.build_generate_mcp_response(
                setup_filter.as_deref(),
                op_filter.as_deref(),
                emit_cl_path.as_deref(),
            );
            let _ = reply_tx.send(GuiMcpResponse::Tool(res));
        }
    }

    fn build_generate_mcp_response(
        &self,
        setup_filter: Option<&str>,
        op_filter: Option<&str>,
        emit_cl_path: Option<&str>,
    ) -> Result<CallToolResult, McpError> {
        let Some((_, cad_rev)) = self.effective_cad_arc() else {
            return Ok(CallToolResult::error("no CAD model or sketch loaded"));
        };

        let mut ops_out = Vec::new();
        let mut cl_ops = BTreeMap::new();
        let mut errors = Vec::new();
        let mut generated_count = 0usize;
        let mut total_est_sec = 0.0_f64;

        for (si, setup) in self.project.setups.iter().enumerate() {
            if let Some(sf) = setup_filter
                && !setup_matches(setup, si, sf)
            {
                continue;
            }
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
                    errors.push(format!("{}/{}: {message}", setup.id, op.id));
                }
                if let Some((_, tp)) =
                    self.toolpath_cache
                        .get_for_operation(&self.project, si, oi, cad_rev)
                {
                    generated_count += 1;
                    total_est_sec += tp.stats.total_est_time_sec;
                    ops_out.push(json!({
                        "setup_id": setup.id,
                        "op_id": op.id,
                        "op_name": op.name,
                        "segment_count": tp.segments_wcs.len(),
                        "cutting_distance_mm": tp.stats.cutting_distance_mm,
                        "rapid_distance_mm": tp.stats.rapid_distance_mm,
                        "est_time_sec": tp.stats.total_est_time_sec,
                        "warnings": tp.warnings,
                    }));
                    if emit_cl_path.is_some() {
                        cl_ops.insert(
                            format!("{}/{}", setup.id, op.id),
                            json!({
                                "setup_id": setup.id,
                                "op_id": op.id,
                                "toolpath": tp.as_ref(),
                            }),
                        );
                    }
                }
            }
        }

        let emitted_cl = if let Some(emit_path) = emit_cl_path {
            let p = PathBuf::from(emit_path);
            if let Some(parent) = p.parent().filter(|d| !d.as_os_str().is_empty())
                && let Err(e) = std::fs::create_dir_all(parent)
            {
                return Ok(CallToolResult::error(format!(
                    "failed to create directory: {e}"
                )));
            }
            let bundle = json!({
                "schema_version": 1,
                "project_name": self.project.project_name,
                "operations": cl_ops,
            });
            let text = serde_json::to_string_pretty(&bundle)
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

        CallToolResult::json(&json!({
            "project_name": self.project.project_name,
            "passed": errors.is_empty(),
            "generated_count": generated_count,
            "error_count": errors.len(),
            "errors": errors,
            "total_est_time_sec": total_est_sec,
            "emitted_cl_path": emitted_cl,
            "operations": ops_out,
        }))
    }

    pub(super) fn dispatch_mcp_simulate(
        &mut self,
        ctx: &egui::Context,
        args: &Value,
        reply_tx: Sender<GuiMcpResponse>,
    ) {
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
        if all_setups {
            // Run multi-setup simulation on a dedicated background worker thread so the UI never freezes.
            let mut project_clone = self.project.clone();
            let mut assets_clone = self.snapshot_mcp_cad_assets();
            let mut cache_clone = self.toolpath_cache.clone();
            let mut mcp_ctx = self.build_mcp_session_context();
            let args_clone = args.clone();
            let egui_ctx = ctx.clone();
            let (res_tx, res_rx) = bounded(1);
            std::thread::spawn(move || {
                let mut guard = None;
                let res = McpSessionExecutor::execute_tool(
                    &mut project_clone,
                    &mut assets_clone,
                    &mut cache_clone,
                    &mut mcp_ctx,
                    &mut guard,
                    "simulate",
                    args_clone,
                );
                let _ = res_tx.send(res);
                egui_ctx.request_repaint();
            });
            self.mcp.pending_jobs.push(PendingMcpJob::BackgroundResult {
                reply_tx,
                result_rx: res_rx,
            });
            return;
        }

        let setup_idx = match resolve_setup_idx(&self.project, json_str(args, "setup")) {
            Ok(si) => si,
            Err(e) => {
                let _ = reply_tx.send(GuiMcpResponse::Tool(Ok(CallToolResult::error(e))));
                return;
            }
        };

        if let Some(eng) = json_str(args, "engine") {
            self.sim_panel.engine = match eng.to_ascii_lowercase().as_str() {
                "tri-dexel" | "tri_dexel" => SimEngineKind::TriDexel,
                _ => SimEngineKind::Heightmap,
            };
        }
        if let Some(res) = json_str(args, "resolution") {
            self.sim_panel.resolution = match res.to_ascii_lowercase().as_str() {
                "fine" => SimResolution::Fine,
                "ultra" => SimResolution::Ultra,
                _ => SimResolution::Standard,
            };
        }
        if let Some(bk) = json_str(args, "backend") {
            self.sim_panel.backend_choice = match bk.to_ascii_lowercase().as_str() {
                "auto" => SimComputeBackendChoice::Auto,
                "gpu" => SimComputeBackendChoice::Gpu,
                _ => SimComputeBackendChoice::Cpu,
            };
        }
        if let Some(gt) = args.get("gouge_tol_mm").and_then(Value::as_f64)
            && gt.is_finite()
        {
            self.sim_panel.verify_config.gouge_tol_mm = gt.max(1e-4);
        }

        let export_stock_stl = json_str(args, "export_stock_stl").map(str::to_string);
        let report_path = json_str(args, "report_path").map(str::to_string);

        // Ensure setup toolpaths are generated first via the non-blocking JobDispatcher.
        let needs_gen = self.project.setups[setup_idx]
            .operations
            .iter()
            .any(|o| !o.suppressed && !matches!(o.runtime_status, OperationStatus::Clean));
        self.overlay_prefs.auto_sim_after_gen = false;
        if needs_gen {
            self.trigger_generate_dirty(Some(setup_idx), None);
        }
        if self.workers.dispatcher.is_busy() {
            self.mcp
                .pending_jobs
                .push(PendingMcpJob::SimulateAfterGenerate {
                    reply_tx,
                    setup_idx,
                    export_stock_stl,
                    report_path,
                });
            ctx.request_repaint();
            return;
        }

        let gen_errors = self.collect_setup_op_errors(setup_idx);
        if !gen_errors.is_empty() {
            let _ = reply_tx.send(GuiMcpResponse::Tool(Ok(CallToolResult::error(format!(
                "toolpath generation failed before simulation: {gen_errors:?}"
            )))));
            return;
        }

        self.selection.active_setup_idx = setup_idx;
        self.trigger_active_setup_simulation(ctx);
        if self.sim_panel.is_busy() {
            self.mcp.pending_jobs.push(PendingMcpJob::Simulate {
                reply_tx,
                setup_idx,
                export_stock_stl,
                report_path,
            });
            ctx.request_repaint();
        } else {
            let res = self.build_simulate_mcp_response(
                setup_idx,
                export_stock_stl.as_deref(),
                report_path.as_deref(),
            );
            let _ = reply_tx.send(GuiMcpResponse::Tool(res));
        }
    }

    fn collect_setup_op_errors(&self, setup_idx: usize) -> Vec<String> {
        let Some(setup) = self.project.setups.get(setup_idx) else {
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
        setup_idx: usize,
        export_stock_stl: Option<&str>,
        report_path: Option<&str>,
    ) -> Result<CallToolResult, McpError> {
        if let Some(err) = &self.sim_panel.last_error {
            return Ok(CallToolResult::error(err.clone()));
        }
        let Some(res) = &self.sim_panel.active_result else {
            return Ok(CallToolResult::error(
                "simulation completed without producing a result",
            ));
        };
        let setup = self
            .project
            .setups
            .get(setup_idx)
            .ok_or_else(|| McpError::Internal(format!("invalid setup index {setup_idx}")))?;

        let crit = res
            .diagnostics
            .iter()
            .filter(|d| d.severity == SimSeverity::CriticalError)
            .count();
        let warns = res
            .diagnostics
            .iter()
            .filter(|d| d.severity == SimSeverity::Warning)
            .count();

        let exported_stl = if let Some(stl_path) = export_stock_stl {
            let p = PathBuf::from(stl_path);
            let mesh = res.extract_stock_mesh_with_options(
                &res.final_stock,
                chip_sim::SimMeshOptions::new(chip_sim::SimStockColorMode::Metallic, false),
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
            let stl_bytes = chip_cad::encode_binary_stl("chipcutter_sim_stock", &tris);
            if let Err(e) = std::fs::write(&p, stl_bytes) {
                return Ok(CallToolResult::error(format!(
                    "failed to write STL '{}': {e}",
                    p.display()
                )));
            }
            Some(p.display().to_string())
        } else {
            None
        };

        let report = json!({
            "project_name": self.project.project_name,
            "passed": crit == 0,
            "setups": [{
                "setup_id": setup.id,
                "setup_name": setup.name,
                "engine": self.sim_panel.engine,
                "total_time_sec": res.timeline.total_time_sec,
                "initial_stock_volume_mm3": res.initial_stock_volume_mm3,
                "remaining_stock_volume_mm3": res.remaining_stock_volume_mm3,
                "critical_error_count": crit,
                "warning_count": warns,
                "diagnostics": res.diagnostics,
                "exported_stock_stl": exported_stl,
            }],
        });

        if let Some(rp) = report_path {
            let p = PathBuf::from(rp);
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
