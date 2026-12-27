use std::{path::PathBuf, sync::Arc};

use chip_cad::{CadPicker, TopologyGraph};
use chip_mcp::{
    CallToolResult, LoadedCadAssets, McpError, McpSessionContext, McpSessionExecutor,
    ResourceContent, tool_requires_write,
};
use crossbeam_channel::Sender;
use serde_json::Value;

use super::{GuiMcpEnvelope, GuiMcpRequest, GuiMcpResponse, URI_GUI_STATE};
use crate::{
    app::{ChipCutterApp, LoadedModelState, tabs::TabManager},
    panels::InspectorFocus,
};

const NO_TAB_OPEN_MCP_ERROR: &str =
    "No project tab is currently open (Welcome View is active). Open or create a project first.";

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
        let Some(tab) = self.tab_manager.active_tab() else {
            return Err(McpError::ResourceNotFound(
                NO_TAB_OPEN_MCP_ERROR.to_string(),
            ));
        };
        let assets = self.snapshot_mcp_cad_assets();
        let mcp_ctx = self.build_mcp_session_context();
        McpSessionExecutor::read_resource(tab.project(), &assets, &mcp_ctx, uri)
    }

    fn handle_mcp_tool_on_ui_thread(
        &mut self,
        ctx: &egui::Context,
        name: &str,
        args: Value,
        reply_tx: Sender<GuiMcpResponse>,
    ) {
        let is_simulate_query_only = name == "simulate"
            && args
                .get("query_only")
                .and_then(Value::as_bool)
                .unwrap_or(false);
        if self.session.prefs.mcp_read_only
            && (matches!(
                name,
                "gui_undo_redo" | "gui_open_gcode_backplot" | "generate"
            ) || (name == "simulate" && !is_simulate_query_only))
        {
            let _ = reply_tx.send(GuiMcpResponse::Tool(Ok(CallToolResult::error(format!(
                "Read-only mode: tool '{name}' modifies workspace or project state and is disabled while the desktop MCP server is in read-only mode. Disable Read-Only Mode in Application Settings -> MCP Server to enable modifying requests."
            )))));
            return;
        }

        // 1. Live Desktop GUI Extension Tools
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
            "simulate" if !is_simulate_query_only => {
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
        let is_cad_import_2d_new_project = name == "cad_import_2d"
            && args
                .get("new_project")
                .and_then(Value::as_bool)
                .unwrap_or(false);
        let is_project_replacement = matches!(name, "project_new" | "project_open")
            || is_cad_import_2d_new_project
            || (name == "samples_manage"
                && args
                    .get("action")
                    .and_then(Value::as_str)
                    .is_some_and(|a| a.trim().eq_ignore_ascii_case("load")));

        if self.tab_manager.is_welcome_view() {
            if is_project_replacement {
                self.open_new_blank_tab("Untitled Job");
            } else {
                return Ok(CallToolResult::error(NO_TAB_OPEN_MCP_ERROR));
            }
        }

        let might_mutate = is_project_replacement || tool_requires_write(name, &args);
        let is_session_command_tool = might_mutate
            && !is_project_replacement
            && matches!(
                name,
                "project_set_properties"
                    | "project_swap_machine"
                    | "tools_manage"
                    | "sketch_manage"
                    | "cad_import_2d"
                    | "setup_manage"
                    | "setup_set_stock"
                    | "setup_set_wcs"
                    | "setup_set_rotary"
                    | "keepout_manage"
                    | "op_add"
                    | "op_edit"
                    | "op_select"
                    | "op_manage"
                    | "advisor_fix"
                    | "workholding_add"
                    | "workholding_remove"
                    | "workholding_wizard"
                    | "setup_set_model_pose"
                    | "setup_set_part_pose"
                    | "setup_arrange_parts"
                    | "setup_align_parts"
                    | "setup_pattern_parts"
                    | "setup_nest_sheet"
            );
        let before_snapshot = if might_mutate && !is_session_command_tool {
            self.tab_manager.active_tab().map(|t| t.project().clone())
        } else {
            None
        };

        let mut assets = self.snapshot_mcp_cad_assets();
        let mut sim_results = self.snapshot_mcp_sim_results();
        let before_cad_rev = assets.cad_revision;
        let before_fixture_keys: Vec<String> = assets.fixture_cads.keys().cloned().collect();
        let mut mcp_ctx = self.build_mcp_session_context();

        let result = {
            let Some(tab) = self.tab_manager.active_tab_mut() else {
                return Ok(CallToolResult::error(NO_TAB_OPEN_MCP_ERROR));
            };
            McpSessionExecutor::execute_tool_in_session_with_sim(
                &mut tab.doc_session,
                &mut assets,
                &mut tab.toolpath_cache,
                &mut sim_results,
                &mut mcp_ctx,
                &mut self.mcp.temp_extract_guard,
                name,
                args,
            )?
        };

        if result.is_error {
            if let (Some(before), Some(tab)) = (before_snapshot, self.tab_manager.active_tab_mut())
            {
                *tab.legacy_doc_mut() = before;
            }
            return Ok(result);
        }

        let project_changed = if is_session_command_tool {
            true
        } else {
            before_snapshot
                .as_ref()
                .zip(self.tab_manager.active_tab())
                .is_some_and(|(before, tab)| before != tab.project())
        };

        if is_project_replacement {
            self.clear_bundle_extract_dir();
            if let Some(tab) = self.tab_manager.active_tab_mut() {
                tab.session.canonical_source_path = mcp_ctx
                    .project_path
                    .as_deref()
                    .map(TabManager::canonicalize_path);
                tab.session.project_file_path = mcp_ctx.project_path;
                tab.doc_session.clear_history();
                tab.session.clean_undo_len = Some(0);
                tab.selection.active_setup_idx = 0;
                tab.selection.inspector_focus = if tab.project().setups.is_empty() {
                    InspectorFocus::Project
                } else {
                    InspectorFocus::Setup { setup_idx: 0 }
                };
                tab.sim_panel.cancel_in_flight();
                tab.sim_panel.active_result = None;
            }
            self.install_mcp_cad_assets(assets, true);
            self.sync_active_machine_tools();
            self.invalidate_headless_preview_caches();
            self.refresh_dependent_expressions();
            self.reset_and_fit_isometric_workspace_camera();
            self.sync_viewport_scene_state();
            ctx.request_repaint();
            return Ok(result);
        }

        if name == "project_save" {
            if let Some(tab) = self.tab_manager.active_tab_mut() {
                if let Some(p) = mcp_ctx.project_path {
                    tab.session.canonical_source_path = Some(TabManager::canonicalize_path(&p));
                    tab.session.project_file_path = Some(p);
                }
                tab.session.clean_undo_len = Some(tab.undo_len());
            }
            return Ok(result);
        }

        if project_changed {
            if !is_session_command_tool
                && let (Some(before), Some(tab)) =
                    (before_snapshot, self.tab_manager.active_tab_mut())
            {
                tab.doc_session.legacy_history_mut().record_before_edit(
                    format!("MCP: {name}"),
                    None,
                    &before,
                );
            }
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
        let Some(tab) = self.tab_manager.active_tab_mut() else {
            return;
        };
        if let Some((_, cad_rev)) = tab.effective_cad_arc() {
            tab.workers
                .dispatcher
                .cancel_stale_jobs(tab.doc_session.doc(), cad_rev);
            let inflight = tab.workers.dispatcher.in_flight_ids();
            tab.toolpath_cache.reconcile_project_statuses(
                tab.doc_session.legacy_doc_mut(),
                cad_rev,
                &inflight,
            );
        }
        if tool_name == "project_models" {
            for setup in &mut tab.legacy_doc_mut().setups {
                for op in &mut setup.operations {
                    op.mark_dirty();
                }
            }
        }
    }

    pub(crate) fn clamp_selection_bounds(&mut self) {
        let Some(tab) = self.tab_manager.active_tab_mut() else {
            return;
        };
        if tab.project().setups.is_empty() {
            tab.selection.active_setup_idx = 0;
            tab.selection.inspector_focus = InspectorFocus::Project;
            return;
        }
        if tab.selection.active_setup_idx >= tab.project().setups.len() {
            tab.selection.active_setup_idx = tab.project().setups.len() - 1;
        }
        match tab.selection.inspector_focus {
            InspectorFocus::Setup { setup_idx } if setup_idx >= tab.project().setups.len() => {
                tab.selection.inspector_focus = InspectorFocus::Setup {
                    setup_idx: tab.selection.active_setup_idx,
                };
            }
            InspectorFocus::Operation { setup_idx, op_idx } => {
                let valid = tab
                    .project()
                    .setups
                    .get(setup_idx)
                    .is_some_and(|s| op_idx < s.operations.len());
                if !valid {
                    tab.selection.inspector_focus = InspectorFocus::Setup {
                        setup_idx: tab.selection.active_setup_idx,
                    };
                }
            }
            InspectorFocus::Sketch { sketch_idx } if sketch_idx >= tab.project().sketches.len() => {
                tab.selection.inspector_focus = InspectorFocus::Setup {
                    setup_idx: tab.selection.active_setup_idx,
                };
            }
            InspectorFocus::Model { model_idx } if model_idx >= tab.project().models.len() => {
                tab.selection.inspector_focus = InspectorFocus::Setup {
                    setup_idx: tab.selection.active_setup_idx,
                };
            }
            InspectorFocus::KeepOutRegion { region_idx }
                if region_idx >= tab.project().avoid_regions.len() =>
            {
                tab.selection.inspector_focus = InspectorFocus::Setup {
                    setup_idx: tab.selection.active_setup_idx,
                };
            }
            InspectorFocus::ProjectTool { tool_idx } if tool_idx >= tab.project().tools.len() => {
                tab.selection.inspector_focus = InspectorFocus::Setup {
                    setup_idx: tab.selection.active_setup_idx,
                };
            }
            _ => {}
        }
    }

    pub(super) fn snapshot_mcp_cad_assets(&self) -> LoadedCadAssets {
        let mut out = LoadedCadAssets::default();
        let Some(tab) = self.tab_manager.active_tab() else {
            return out;
        };
        if !tab.assets.part_cads.is_empty() {
            for (id, loaded) in &tab.assets.part_cads {
                out.part_cads.insert(id.clone(), (*loaded.doc).clone());
            }
            out.primary_model_id = tab.project().primary_part_model().map(|m| m.id.clone());
            out.cad_revision = tab
                .assets
                .model
                .as_ref()
                .map_or_else(|| tab.assets.alloc_revision(), |m| m.revision);
        } else if let Some(m) = &tab.assets.model {
            let pid = tab
                .project()
                .primary_part_model()
                .map_or_else(|| "model_1".to_string(), |e| e.id.clone());
            out.primary_model_id = Some(pid.clone());
            out.part_cads.insert(pid, (*m.doc).clone());
            out.cad_revision = m.revision;
        }
        out.fixture_cads = tab
            .assets
            .fixture_models
            .iter()
            .map(|(k, v)| (k.clone(), (**v).clone()))
            .collect();
        out
    }

    fn install_mcp_cad_assets(&mut self, assets: LoadedCadAssets, clear_if_empty: bool) {
        let Some(tab) = self.tab_manager.active_tab_mut() else {
            return;
        };
        if !assets.part_cads.is_empty() {
            tab.assets.clear_parts();
            for (id, doc) in assets.part_cads {
                let has_geom =
                    !doc.bodies.is_empty() || !doc.meshes.is_empty() || !doc.faces.is_empty();
                if !has_geom {
                    continue;
                }
                let doc_arc = Arc::new(doc);
                let picker = Arc::new(CadPicker::build(&doc_arc));
                let topo = Arc::new(TopologyGraph::build(&doc_arc));
                let rev = tab.assets.alloc_revision();
                let model_meta = tab.project().model_by_id(&id);
                let applied_transform = model_meta
                    .map(|m| m.transform)
                    .unwrap_or(chip_cad::ModelTransform::IDENTITY);
                let applied_unit_override = model_meta.and_then(|m| m.unit_override);
                tab.assets.insert_part(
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
            tab.assets.sync_active_setup_composed_model(
                tab.doc_session.doc(),
                tab.selection.active_setup_idx,
            );
        } else if clear_if_empty {
            tab.assets.clear_parts();
        }

        tab.assets.fixture_models.clear();
        for (id, doc) in assets.fixture_cads {
            tab.assets.fixture_models.insert(id, Arc::new(doc));
        }
        tab.assets.fixture_models_revision = tab.assets.alloc_revision();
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
            project_path: self
                .tab_manager
                .active_tab()
                .and_then(|t| t.session.project_file_path.clone()),
            project_dir,
            config_dir: None,
            allow_write: !self.session.prefs.mcp_read_only,
        }
    }

    /// Snapshots all per-setup [`chip_sim::SetupSimulationResult`]s from the active project tab
    /// keyed by `setup.id` so live desktop MCP bridges can forward post-simulation volumetric
    /// stocks into `McpSessionExecutor` and `ProjectSession::query`.
    #[must_use]
    pub fn snapshot_mcp_sim_results(
        &self,
    ) -> std::collections::BTreeMap<String, chip_sim::SetupSimulationResult> {
        self.tab_manager
            .active_tab()
            .map_or_else(std::collections::BTreeMap::new, |tab| {
                tab.active_sim_results_map()
            })
    }
}
