use std::{path::PathBuf, sync::Arc};

use chip_cad::{CadPicker, TopologyGraph};
use chip_mcp::{
    CallToolResult, LoadedCadAssets, McpError, McpSessionContext, McpSessionExecutor,
    ResourceContent, tool_requires_write,
};
use chip_project::mark_ops_dirty_with_rest;
use crossbeam_channel::Sender;
use serde_json::Value;

use super::{GuiMcpEnvelope, GuiMcpRequest, GuiMcpResponse, URI_GUI_STATE};
use crate::{
    app::{ChipCutterApp, LoadedModelState},
    panels::InspectorFocus,
};

// ─────────────────────────────────────────────────────────────────────────────
// Main-Thread MCP Request Pump & Core CAM Tool Dispatch
// ─────────────────────────────────────────────────────────────────────────────

impl ChipCutterApp {
    /// Main-thread MCP pump invoked on every `eframe::App::ui()` frame.
    ///
    /// Drains pending background MCP jobs (`generate`, `simulate`) and services any inbound
    /// [`GuiMcpEnvelope`] requests strictly on the UI thread.
    pub fn poll_mcp_requests(&mut self, ctx: &egui::Context) {
        // 1. Progress any in-flight non-blocking MCP jobs and backplot workers first.
        self.poll_backplot_worker(ctx);
        self.poll_pending_mcp_jobs(ctx);

        // 2. Drain inbound envelopes from the HTTP worker thread without holding a borrow on `self.mcp.handle`.
        let envelopes: Vec<GuiMcpEnvelope> = if let Some(handle) = &self.mcp.handle {
            let mut batch = Vec::new();
            while let Ok(env) = handle.req_rx.try_recv() {
                batch.push(env);
            }
            batch
        } else {
            return;
        };

        for env in envelopes {
            match env.request {
                GuiMcpRequest::CallTool { name, args } => {
                    self.handle_mcp_tool_on_ui_thread(ctx, &name, args, env.reply_tx);
                }
                GuiMcpRequest::ReadResource { uri } => {
                    let resp = self.handle_mcp_resource_on_ui_thread(&uri);
                    let _ = env.reply_tx.send(GuiMcpResponse::Resource(resp));
                }
            }
        }
    }

    fn handle_mcp_resource_on_ui_thread(&mut self, uri: &str) -> Result<ResourceContent, McpError> {
        if uri == URI_GUI_STATE {
            let state = self.build_gui_session_state_json();
            return ResourceContent::json(URI_GUI_STATE, &state);
        }
        let assets = self.snapshot_mcp_cad_assets();
        let mcp_ctx = self.build_mcp_session_context();
        McpSessionExecutor::read_resource(&self.project, &assets, &mcp_ctx, uri)
    }

    fn handle_mcp_tool_on_ui_thread(
        &mut self,
        ctx: &egui::Context,
        name: &str,
        args: Value,
        reply_tx: Sender<GuiMcpResponse>,
    ) {
        if self.session.prefs.mcp_read_only
            && matches!(
                name,
                "gui_undo_redo" | "gui_open_gcode_backplot" | "generate" | "simulate"
            )
        {
            let _ = reply_tx.send(GuiMcpResponse::Tool(Ok(CallToolResult::error(format!(
                "Read-only mode: tool '{name}' modifies workspace or project state and is disabled while the desktop MCP server is in read-only mode. Disable Read-Only Mode in Application Settings -> MCP Server to enable modifying requests."
            )))));
            return;
        }

        // 1. Live Desktop GUI Extension Tools (7 tools)
        match name {
            "gui_get_session_state" => {
                let payload = self.build_gui_session_state_json();
                let _ = reply_tx.send(GuiMcpResponse::Tool(CallToolResult::json(&payload)));
                return;
            }
            "gui_set_camera" => {
                let res = self.exec_gui_set_camera(ctx, &args);
                let _ = reply_tx.send(GuiMcpResponse::Tool(res));
                return;
            }
            "gui_set_visibility" => {
                let res = self.exec_gui_set_visibility(ctx, &args);
                let _ = reply_tx.send(GuiMcpResponse::Tool(res));
                return;
            }
            "gui_focus_item" => {
                let res = self.exec_gui_focus_item(ctx, &args);
                let _ = reply_tx.send(GuiMcpResponse::Tool(res));
                return;
            }
            "gui_capture_viewport" => {
                let res = self.exec_gui_capture_viewport(&args);
                let _ = reply_tx.send(GuiMcpResponse::Tool(res));
                return;
            }
            "gui_undo_redo" => {
                let res = self.exec_gui_undo_redo(ctx, &args);
                let _ = reply_tx.send(GuiMcpResponse::Tool(res));
                return;
            }
            "gui_open_gcode_backplot" => {
                self.dispatch_gui_open_gcode_backplot(ctx, &args, reply_tx);
                return;
            }
            "gui_select_model" => {
                let res = self.exec_gui_select_model(ctx, &args);
                let _ = reply_tx.send(GuiMcpResponse::Tool(res));
                return;
            }
            "gui_focus_setup_part" => {
                let res = self.exec_gui_focus_setup_part(ctx, &args);
                let _ = reply_tx.send(GuiMcpResponse::Tool(res));
                return;
            }
            // 2. Non-blocking heavy pipeline tools (`generate` & `simulate`)
            "generate" => {
                self.dispatch_mcp_generate(ctx, &args, reply_tx);
                return;
            }
            "simulate" => {
                self.dispatch_mcp_simulate(ctx, &args, reply_tx);
                return;
            }
            _ => {}
        }

        // 3. Shared Core CAM Tools (delegated to `chip_mcp::McpSessionExecutor`)
        let res = self.exec_core_cam_tool(ctx, name, args);
        let _ = reply_tx.send(GuiMcpResponse::Tool(res));
    }

    fn exec_core_cam_tool(
        &mut self,
        ctx: &egui::Context,
        name: &str,
        args: Value,
    ) -> Result<CallToolResult, McpError> {
        let is_project_replacement = matches!(name, "project_new" | "project_open")
            || (name == "samples_manage"
                && args
                    .get("action")
                    .and_then(Value::as_str)
                    .is_some_and(|a| a.trim().eq_ignore_ascii_case("load")));
        let might_mutate = is_project_replacement || tool_requires_write(name, &args);
        let before_snapshot = might_mutate.then(|| self.project.clone());

        let mut assets = self.snapshot_mcp_cad_assets();
        let before_cad_rev = assets.cad_revision;
        let before_fixture_keys: Vec<String> = assets.fixture_cads.keys().cloned().collect();
        let mut mcp_ctx = self.build_mcp_session_context();

        let result = McpSessionExecutor::execute_tool(
            &mut self.project,
            &mut assets,
            &mut self.toolpath_cache,
            &mut mcp_ctx,
            &mut self.mcp.temp_extract_guard,
            name,
            args,
        )?;

        if result.is_error {
            // Roll back any partial in-memory edits if the core executor reported an error.
            if let Some(before) = before_snapshot {
                self.project = before;
            }
            return Ok(result);
        }

        let project_changed = before_snapshot
            .as_ref()
            .is_some_and(|before| *before != self.project);

        if is_project_replacement {
            self.clear_bundle_extract_dir();
            self.session.project_file_path = mcp_ctx.project_path;
            self.history.clear();
            self.session.clean_undo_len = Some(0);
            self.install_mcp_cad_assets(assets, true);
            self.selection.active_setup_idx = 0;
            self.selection.inspector_focus = if self.project.setups.is_empty() {
                InspectorFocus::Project
            } else {
                InspectorFocus::Setup { setup_idx: 0 }
            };
            self.sim_panel.cancel_in_flight();
            self.sim_panel.active_result = None;
            self.sync_active_machine_tools();
            self.invalidate_headless_preview_caches();
            self.refresh_dependent_expressions();
            self.reset_and_fit_isometric_workspace_camera();
            self.sync_viewport_scene_state();
            ctx.request_repaint();
            return Ok(result);
        }

        if name == "project_save" {
            if mcp_ctx.project_path.is_some() {
                self.session.project_file_path = mcp_ctx.project_path;
            }
            self.session.clean_undo_len = Some(self.history.undo_len());
            return Ok(result);
        }

        if project_changed {
            if let Some(before) = before_snapshot {
                self.history
                    .record_before_edit(format!("MCP: {name}"), None, &before);
            }
            // Propagate Dirty flags to any affected & downstream Rest Machining operations.
            self.propagate_dirty_after_mcp_mutation(name);
            let cad_changed = assets.cad_revision != before_cad_rev
                || assets.fixture_cads.keys().cloned().collect::<Vec<_>>() != before_fixture_keys;
            if cad_changed {
                self.install_mcp_cad_assets(assets, false);
            }
            self.clamp_selection_bounds();
            self.sync_active_machine_tools();
            self.sync_loaded_model_transform();
            self.invalidate_headless_preview_caches();
            self.refresh_dependent_expressions();
            self.sync_viewport_scene_state();
            ctx.request_repaint();
        } else if assets.cad_revision != before_cad_rev {
            self.install_mcp_cad_assets(assets, false);
            self.invalidate_headless_preview_caches();
            self.sync_viewport_scene_state();
            ctx.request_repaint();
        }

        Ok(result)
    }

    fn propagate_dirty_after_mcp_mutation(&mut self, tool_name: &str) {
        if let Some((_, cad_rev)) = self.effective_cad_arc() {
            self.workers
                .dispatcher
                .cancel_stale_jobs(&self.project, cad_rev);
            let inflight = self.workers.dispatcher.in_flight_ids();
            self.toolpath_cache
                .reconcile_project_statuses(&mut self.project, cad_rev, &inflight);
        }
        // Setup/workholding/sketch/model changes mark all operations in affected setups dirty + downstream Rest ops.
        if matches!(
            tool_name,
            "setup_set_wcs"
                | "setup_set_stock"
                | "setup_set_model_pose"
                | "setup_set_rotary"
                | "workholding_add"
                | "workholding_remove"
                | "workholding_wizard"
                | "keepout_manage"
                | "sketch_manage"
                | "project_models"
                | "project_swap_machine"
                | "tools_manage"
        ) {
            for setup in &mut self.project.setups {
                let indices: Vec<usize> = (0..setup.operations.len()).collect();
                mark_ops_dirty_with_rest(setup, &indices);
            }
        }
    }

    pub(super) fn clamp_selection_bounds(&mut self) {
        if self.project.setups.is_empty() {
            self.selection.active_setup_idx = 0;
            self.selection.inspector_focus = InspectorFocus::Project;
            return;
        }
        if self.selection.active_setup_idx >= self.project.setups.len() {
            self.selection.active_setup_idx = self.project.setups.len() - 1;
        }
        match self.selection.inspector_focus {
            InspectorFocus::Setup { setup_idx } if setup_idx >= self.project.setups.len() => {
                self.selection.inspector_focus = InspectorFocus::Setup {
                    setup_idx: self.selection.active_setup_idx,
                };
            }
            InspectorFocus::Operation { setup_idx, op_idx } => {
                let valid = self
                    .project
                    .setups
                    .get(setup_idx)
                    .is_some_and(|s| op_idx < s.operations.len());
                if !valid {
                    self.selection.inspector_focus = InspectorFocus::Setup {
                        setup_idx: self.selection.active_setup_idx,
                    };
                }
            }
            InspectorFocus::Sketch { sketch_idx } if sketch_idx >= self.project.sketches.len() => {
                self.selection.inspector_focus = InspectorFocus::Setup {
                    setup_idx: self.selection.active_setup_idx,
                };
            }
            InspectorFocus::Model { model_idx } if model_idx >= self.project.models.len() => {
                self.selection.inspector_focus = InspectorFocus::Setup {
                    setup_idx: self.selection.active_setup_idx,
                };
            }
            InspectorFocus::KeepOutRegion { region_idx }
                if region_idx >= self.project.avoid_regions.len() =>
            {
                self.selection.inspector_focus = InspectorFocus::Setup {
                    setup_idx: self.selection.active_setup_idx,
                };
            }
            InspectorFocus::ProjectTool { tool_idx } if tool_idx >= self.project.tools.len() => {
                self.selection.inspector_focus = InspectorFocus::Setup {
                    setup_idx: self.selection.active_setup_idx,
                };
            }
            _ => {}
        }
    }

    pub(super) fn snapshot_mcp_cad_assets(&self) -> LoadedCadAssets {
        let mut out = LoadedCadAssets::default();
        if !self.assets.part_cads.is_empty() {
            for (id, loaded) in &self.assets.part_cads {
                out.part_cads.insert(id.clone(), (*loaded.doc).clone());
            }
            out.primary_model_id = self.project.primary_part_model().map(|m| m.id.clone());
            out.cad_revision = self
                .assets
                .model
                .as_ref()
                .map_or(self.assets.next_revision, |m| m.revision);
        } else if let Some(m) = &self.assets.model {
            let pid = self
                .project
                .primary_part_model()
                .map_or_else(|| "model_1".to_string(), |e| e.id.clone());
            out.primary_model_id = Some(pid.clone());
            out.part_cads.insert(pid, (*m.doc).clone());
            out.cad_revision = m.revision;
        }
        out.fixture_cads = self
            .assets
            .fixture_models
            .iter()
            .map(|(k, v)| (k.clone(), (**v).clone()))
            .collect();
        out
    }

    fn install_mcp_cad_assets(&mut self, assets: LoadedCadAssets, clear_if_empty: bool) {
        if !assets.part_cads.is_empty() {
            self.assets.clear_parts();
            for (id, doc) in assets.part_cads {
                let has_geom =
                    !doc.bodies.is_empty() || !doc.meshes.is_empty() || !doc.faces.is_empty();
                if !has_geom {
                    continue;
                }
                let doc_arc = Arc::new(doc);
                let picker = Arc::new(CadPicker::build(&doc_arc));
                let topo = Arc::new(TopologyGraph::build(&doc_arc));
                let rev = self.assets.next_revision;
                self.assets.next_revision = self.assets.next_revision.saturating_add(1);
                let model_meta = self.project.model_by_id(&id);
                let applied_transform = model_meta
                    .map(|m| m.transform)
                    .unwrap_or(chip_cad::ModelTransform::IDENTITY);
                let applied_unit_override = model_meta.and_then(|m| m.unit_override);
                self.assets.insert_part(
                    id,
                    LoadedModelState {
                        raw_doc: Arc::clone(&doc_arc),
                        applied_transform,
                        applied_unit_override,
                        doc: doc_arc,
                        picker,
                        topo,
                        raw_step_bytes: Vec::new(),
                        source_path: None,
                        revision: rev,
                    },
                );
            }
            self.assets
                .sync_active_setup_composed_model(&self.project, self.selection.active_setup_idx);
        } else if clear_if_empty {
            self.assets.clear_parts();
        }

        self.assets.fixture_models.clear();
        for (id, doc) in assets.fixture_cads {
            self.assets.fixture_models.insert(id, Arc::new(doc));
        }
        self.assets.fixture_models_revision = self.assets.fixture_models_revision.wrapping_add(1);
    }

    pub(super) fn build_mcp_session_context(&self) -> McpSessionContext {
        let project_dir = self.active_project_dir().map(|p| {
            if p.as_os_str().is_empty() {
                PathBuf::from(".")
            } else {
                p.to_path_buf()
            }
        });
        McpSessionContext {
            project_path: self.session.project_file_path.clone(),
            project_dir,
            config_dir: None,
            allow_write: !self.session.prefs.mcp_read_only,
        }
    }
}
