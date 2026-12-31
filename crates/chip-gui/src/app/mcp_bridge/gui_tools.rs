use std::path::PathBuf;

use chip_math::DVec3;
use chip_mcp::{CallToolResult, McpError, parse_backplot_stock_json, parse_backplot_tools_json};
use chip_sim::{SimComputeBackendChoice, SimEngineKind, SimResolution};
use crossbeam_channel::Sender;
use serde_json::{Value, json};

use super::{
    GuiMcpResponse,
    helpers::{
        format_inspector_focus, format_op_tab, format_setup_tab, json_bool_any, json_str,
        json_str_or_usize, parse_op_tab_str, parse_opt_vec3, parse_setup_tab_str,
        resolve_op_idx_in_setup, resolve_setup_idx, resolve_sketch_idx,
    },
};
use crate::{
    app::{ChipCutterApp, WorkspaceMode, backplot::PendingBackplotMcpReply},
    camera::OrbitMode,
    capture::CaptureView,
    panels::{InspectorFocus, SetupTab, simulation::SimStockDisplayMode},
    viewport::{
        encode_rgba_to_png, render_offscreen_rgba_headless, render_offscreen_rgba_on_device,
    },
};

const NO_TAB_OPEN_ERR: &str =
    "No project tab is currently open (Welcome View is active). Open or create a project first.";

// ─────────────────────────────────────────────────────────────────────────────
// Live Desktop GUI Extension Tools
// ─────────────────────────────────────────────────────────────────────────────

impl ChipCutterApp {
    pub(crate) fn build_gui_session_state_json(&self) -> Value {
        let tabs_json: Vec<Value> = self
            .tab_manager
            .summaries()
            .into_iter()
            .map(|t| {
                json!({
                    "tab_id": t.tab_id,
                    "title": t.title,
                    "path": t.path,
                    "dirty": t.dirty,
                    "active": t.active,
                })
            })
            .collect();
        let active_tab_id = self.tab_manager.active_tab_id().map(|id| id.0);
        let welcome_view = self.tab_manager.is_welcome_view();

        if let Some(bp_tab) = self.tab_manager.active_backplot_tab() {
            let (eye, _, _, _) = bp_tab.camera.basis();
            let backplot_file = bp_tab
                .session
                .file_path
                .as_ref()
                .map(|p| p.display().to_string())
                .or_else(|| {
                    (!bp_tab.session.source_label.is_empty())
                        .then(|| bp_tab.session.source_label.clone())
                });
            return json!({
                "welcome_view": welcome_view,
                "active_tab_id": active_tab_id,
                "tabs": tabs_json,
                "workspace_mode": WorkspaceMode::GCodeBackplot.as_slug(),
                "backplot_file": backplot_file,
                "active_gcode_line": bp_tab.session.active_line,
                "backplot_passed": bp_tab.session.passed(),
                "project_path": Value::Null,
                "project_name": Value::Null,
                "part_model_ids": [],
                "selected_setup_part": Value::Null,
                "is_dirty": false,
                "active_setup_idx": Value::Null,
                "active_setup_id": Value::Null,
                "camera": {
                    "eye_mm": [eye.x, eye.y, eye.z],
                    "target_mm": [bp_tab.camera.target_mm.x, bp_tab.camera.target_mm.y, bp_tab.camera.target_mm.z],
                    "distance_mm": bp_tab.camera.distance_mm,
                    "yaw_rad": bp_tab.camera.yaw_rad,
                    "pitch_rad": bp_tab.camera.pitch_rad,
                    "orthographic": bp_tab.camera.projection.is_orthographic(),
                },
            });
        }

        let Some(tab) = self.tab_manager.active_tab() else {
            return json!({
                "welcome_view": welcome_view,
                "active_tab_id": active_tab_id,
                "tabs": tabs_json,
                "workspace_mode": "welcome",
                "backplot_file": Value::Null,
                "active_gcode_line": Value::Null,
                "backplot_passed": Value::Null,
                "project_path": Value::Null,
                "project_name": Value::Null,
                "part_model_ids": [],
                "selected_setup_part": Value::Null,
                "is_dirty": false,
                "active_setup_idx": Value::Null,
                "active_setup_id": Value::Null,
            });
        };

        let active_setup = tab.project().setups.get(tab.selection.active_setup_idx);
        let (eye, _, _, _) = tab.camera.basis();
        let total_sim_sec = tab
            .sim_panel
            .active_result
            .as_ref()
            .map_or(0.0, |r| r.timeline.total_time_sec);
        let progress = if total_sim_sec > 1e-9 {
            (tab.sim_panel.current_time_sec / total_sim_sec).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let diag_count = tab
            .sim_panel
            .active_result
            .as_ref()
            .map_or(0, |r| r.diagnostics.len());
        let active_stock_mode = tab.sim_panel.effective_stock_display_mode();

        let part_model_ids: Vec<&str> = tab
            .project()
            .models
            .iter()
            .filter(|m| m.role.is_part())
            .map(|m| m.id.as_str())
            .collect();
        let selected_setup_part = tab.selection.selected_setup_part.as_ref().map(|pk| {
            json!({
                "model_id": pk.model_id,
                "body_index": pk.body_index,
            })
        });

        json!({
            "welcome_view": welcome_view,
            "active_tab_id": active_tab_id,
            "tabs": tabs_json,
            "workspace_mode": WorkspaceMode::CamProject.as_slug(),
            "backplot_file": Value::Null,
            "active_gcode_line": Value::Null,
            "backplot_passed": Value::Null,
            "project_path": tab.session.project_file_path.as_ref().map(|p| p.display().to_string()),
            "project_name": tab.project().project_name,
            "part_model_ids": part_model_ids,
            "selected_setup_part": selected_setup_part,
            "is_dirty": tab.is_dirty(),
            "active_setup_idx": tab.selection.active_setup_idx,
            "active_setup_id": active_setup.map(|s| s.id.as_str()),
            "inspector_focus": format_inspector_focus(tab.project(), tab.selection.inspector_focus),
            "setup_tab": format_setup_tab(tab.selection.setup_tab),
            "op_tab": format_op_tab(tab.selection.op_tab),
            "camera": {
                "eye_mm": [eye.x, eye.y, eye.z],
                "target_mm": [tab.camera.target_mm.x, tab.camera.target_mm.y, tab.camera.target_mm.z],
                "distance_mm": tab.camera.distance_mm,
                "yaw_rad": tab.camera.yaw_rad,
                "pitch_rad": tab.camera.pitch_rad,
                "orthographic": tab.camera.projection.is_orthographic(),
            },
            "visibility": {
                "toolpaths": tab.highlight.show_toolpaths,
                "rapids": tab.highlight.show_rapids,
                "stock": tab.highlight.show_stock,
                "fixtures": tab.highlight.show_fixtures,
                "ghost_part": tab.highlight.ghost_part,
                "sim_stock": tab.sim_panel.show_machined_stock,
                "sim_cutter": tab.sim_panel.show_cutter_assembly,
                "sim_heatmap": active_stock_mode == SimStockDisplayMode::ErrorHeatmap,
                "cutting_speed_heatmap": active_stock_mode == SimStockDisplayMode::CuttingSpeedHeatmap,
                "finish_heatmap": active_stock_mode == SimStockDisplayMode::FinishEstimateHeatmap,
                "reach_heatmap": tab.highlight.show_reach_heatmap,
                "z_planes": tab.overlay_prefs.show_z_planes,
                "grid": tab.highlight.show_grid,
            },
            "sim": {
                "engine": tab.sim_panel.engine,
                "resolution": tab.sim_panel.resolution,
                "show_simulation": tab.sim_panel.show_simulation,
                "stock_display_mode": active_stock_mode.as_slug(),
                "current_time_sec": tab.sim_panel.current_time_sec,
                "total_time_sec": total_sim_sec,
                "progress": progress,
                "is_busy": tab.sim_panel.is_busy(),
                "diagnostics_count": diag_count,
            },
            "history": {
                "undo_len": tab.undo_len(),
                "redo_len": tab.redo_len(),
            },
        })
    }

    pub(super) fn exec_gui_set_camera(
        &mut self,
        ctx: &egui::Context,
        args: &Value,
    ) -> Result<CallToolResult, McpError> {
        if self.tab_manager.is_welcome_view() {
            return Ok(CallToolResult::error(NO_TAB_OPEN_ERR));
        }
        if let Some(ortho) = args.get("orthographic").and_then(Value::as_bool) {
            if let Some(tab) = self.tab_manager.active_tab_mut()
                && ortho != tab.camera.projection.is_orthographic()
            {
                tab.camera.toggle_projection();
            }
            self.session.prefs.orthographic = ortho;
        }

        if let Some(view_raw) = json_str(args, "view") {
            let norm = view_raw.trim().to_ascii_lowercase();
            if norm == "fit" {
                self.fit_scene_to_viewport();
            } else {
                let parsed = match CaptureView::parse(&norm) {
                    Ok(v) => v,
                    Err(e) => return Ok(CallToolResult::error(e)),
                };
                match parsed {
                    CaptureView::Standard(sv) => {
                        if let Some(tab) = self.tab_manager.active_tab_mut() {
                            tab.camera.set_standard_view(sv);
                        }
                    }
                    CaptureView::SetupTop => self.align_camera_to_active_setup(),
                    CaptureView::ActiveSketch => {
                        let sk_idx = self.tab_manager.active_tab().map_or(0, |t| {
                            match t.selection.inspector_focus {
                                InspectorFocus::Sketch { sketch_idx } => sketch_idx,
                                _ => 0,
                            }
                        });
                        self.align_camera_to_sketch(sk_idx);
                    }
                }
            }
        }

        let explicit_target = match parse_opt_vec3(args, "target_mm").and_then(|v| {
            if v.is_some() {
                Ok(v)
            } else {
                parse_opt_vec3(args, "target")
            }
        }) {
            Ok(v) => v,
            Err(e) => return Ok(CallToolResult::error(e)),
        };
        let explicit_eye = match parse_opt_vec3(args, "eye_mm").and_then(|v| {
            if v.is_some() {
                Ok(v)
            } else {
                parse_opt_vec3(args, "eye")
            }
        }) {
            Ok(v) => v,
            Err(e) => return Ok(CallToolResult::error(e)),
        };

        if let Some(tab) = self.tab_manager.active_tab_mut() {
            if let Some(t) = explicit_target {
                tab.camera.target_mm = DVec3::new(t[0], t[1], t[2]);
            }
            if let Some(e) = explicit_eye {
                let eye = DVec3::new(e[0], e[1], e[2]);
                let offset = eye - tab.camera.target_mm;
                let dist = offset.length();
                if !dist.is_finite() || dist < 1e-4 {
                    return Ok(CallToolResult::error(
                        "eye_mm must be distinct from target_mm (distance > 1e-4 mm)",
                    ));
                }
                let dir_local = tab
                    .camera
                    .turntable_frame
                    .world_to_local_dir(offset / dist)
                    .normalize_or_zero();
                let prev_mode = tab.camera.orbit_mode;
                tab.camera.set_orbit_mode(OrbitMode::TurntableZUp);
                tab.camera.distance_mm = dist.clamp(5.0, 1e6);
                tab.camera.pitch_rad = dir_local.z.clamp(-1.0, 1.0).asin();
                tab.camera.yaw_rad = dir_local.y.atan2(dir_local.x);
                if prev_mode == OrbitMode::FreeTrackball {
                    tab.camera.set_orbit_mode(OrbitMode::FreeTrackball);
                }
            }
            if let Some(dist) = args.get("distance_mm").and_then(Value::as_f64) {
                if !dist.is_finite() || dist <= 0.0 {
                    return Ok(CallToolResult::error(
                        "distance_mm must be a positive finite number",
                    ));
                }
                tab.camera.distance_mm = dist.clamp(5.0, 1e6);
            }
        }
        if args.get("fit").and_then(Value::as_bool).unwrap_or(false) {
            self.fit_scene_to_viewport();
        }

        self.sync_viewport_scene_state();
        ctx.request_repaint();

        let Some(tab) = self.tab_manager.active_tab() else {
            return Ok(CallToolResult::error(NO_TAB_OPEN_ERR));
        };
        let (eye, _, _, _) = tab.camera.basis();
        CallToolResult::json(&json!({
            "camera": {
                "eye_mm": [eye.x, eye.y, eye.z],
                "target_mm": [tab.camera.target_mm.x, tab.camera.target_mm.y, tab.camera.target_mm.z],
                "distance_mm": tab.camera.distance_mm,
                "yaw_rad": tab.camera.yaw_rad,
                "pitch_rad": tab.camera.pitch_rad,
                "orthographic": tab.camera.projection.is_orthographic(),
            }
        }))
    }

    pub(super) fn exec_gui_set_visibility(
        &mut self,
        ctx: &egui::Context,
        args: &Value,
    ) -> Result<CallToolResult, McpError> {
        let Some(tab) = self.tab_manager.active_tab_mut() else {
            return Ok(CallToolResult::error(NO_TAB_OPEN_ERR));
        };
        if let Some(v) = json_bool_any(args, &["toolpaths", "paths"]) {
            tab.highlight.show_toolpaths = v;
            self.session.prefs.show_toolpaths = v;
        }
        if let Some(v) = json_bool_any(args, &["rapids"]) {
            tab.highlight.show_rapids = v;
            self.session.prefs.show_rapids = v;
        }
        if let Some(v) = json_bool_any(args, &["stock"]) {
            tab.highlight.show_stock = v;
            self.session.prefs.show_stock = v;
        }
        if let Some(v) = json_bool_any(args, &["fixtures"]) {
            tab.highlight.show_fixtures = v;
            self.session.prefs.show_fixtures = v;
        }
        if let Some(v) = json_bool_any(args, &["ghost_part", "ghost"]) {
            tab.highlight.ghost_part = v;
            self.session.prefs.ghost_part = v;
        }
        if let Some(v) = json_bool_any(args, &["sim"]) {
            tab.sim_panel.show_simulation = v;
            tab.sim_panel.show_machined_stock = v;
        }
        if let Some(v) = json_bool_any(args, &["sim_stock"]) {
            tab.sim_panel.show_machined_stock = v;
        }
        if let Some(v) = json_bool_any(args, &["sim_cutter"]) {
            tab.sim_panel.show_cutter_assembly = v;
        }
        if let Some(v) = json_bool_any(args, &["sim_heatmap", "heatmap"]) {
            if v {
                tab.sim_panel
                    .set_stock_display_mode(SimStockDisplayMode::ErrorHeatmap);
            } else if tab.sim_panel.effective_stock_display_mode()
                == SimStockDisplayMode::ErrorHeatmap
            {
                let fallback = tab.sim_panel.non_heatmap_fallback_mode();
                tab.sim_panel.set_stock_display_mode(fallback);
            }
        }
        if let Some(v) = json_bool_any(args, &["cutting_speed_heatmap"]) {
            if v {
                tab.sim_panel
                    .set_stock_display_mode(SimStockDisplayMode::CuttingSpeedHeatmap);
            } else if tab.sim_panel.effective_stock_display_mode()
                == SimStockDisplayMode::CuttingSpeedHeatmap
            {
                let fallback = tab.sim_panel.non_heatmap_fallback_mode();
                tab.sim_panel.set_stock_display_mode(fallback);
            }
        }
        if let Some(v) = json_bool_any(args, &["finish_heatmap"]) {
            if v {
                tab.sim_panel
                    .set_stock_display_mode(SimStockDisplayMode::FinishEstimateHeatmap);
            } else if tab.sim_panel.effective_stock_display_mode()
                == SimStockDisplayMode::FinishEstimateHeatmap
            {
                let fallback = tab.sim_panel.non_heatmap_fallback_mode();
                tab.sim_panel.set_stock_display_mode(fallback);
            }
        }
        if let Some(v) = json_bool_any(args, &["reach_heatmap"]) {
            tab.highlight.show_reach_heatmap = v;
        }
        if let Some(v) = json_bool_any(args, &["z_planes"]) {
            tab.overlay_prefs.show_z_planes = v;
        }
        if let Some(v) = json_bool_any(args, &["grid"]) {
            tab.highlight.show_grid = v;
        }

        self.sync_viewport_scene_state();
        ctx.request_repaint();

        let Some(tab) = self.tab_manager.active_tab() else {
            return Ok(CallToolResult::error(NO_TAB_OPEN_ERR));
        };
        let active_stock_mode = tab.sim_panel.effective_stock_display_mode();
        CallToolResult::json(&json!({
            "visibility": {
                "toolpaths": tab.highlight.show_toolpaths,
                "rapids": tab.highlight.show_rapids,
                "stock": tab.highlight.show_stock,
                "fixtures": tab.highlight.show_fixtures,
                "ghost_part": tab.highlight.ghost_part,
                "sim_stock": tab.sim_panel.show_machined_stock,
                "sim_cutter": tab.sim_panel.show_cutter_assembly,
                "sim_heatmap": active_stock_mode == SimStockDisplayMode::ErrorHeatmap,
                "cutting_speed_heatmap": active_stock_mode == SimStockDisplayMode::CuttingSpeedHeatmap,
                "finish_heatmap": active_stock_mode == SimStockDisplayMode::FinishEstimateHeatmap,
                "reach_heatmap": tab.highlight.show_reach_heatmap,
                "z_planes": tab.overlay_prefs.show_z_planes,
                "grid": tab.highlight.show_grid,
            }
        }))
    }

    pub(super) fn exec_gui_focus_item(
        &mut self,
        ctx: &egui::Context,
        args: &Value,
    ) -> Result<CallToolResult, McpError> {
        let Some(tab) = self.tab_manager.active_tab_mut() else {
            return Ok(CallToolResult::error(NO_TAB_OPEN_ERR));
        };
        let Some(kind) = json_str(args, "kind") else {
            return Ok(CallToolResult::error(
                "gui_focus_item requires a non-empty 'kind' argument",
            ));
        };
        let setup_selector = json_str_or_usize(args, "setup");
        let item_selector = json_str_or_usize(args, "id");
        let explicit_idx = args
            .get("index")
            .and_then(Value::as_u64)
            .and_then(|v| usize::try_from(v).ok());
        let tab_raw = json_str(args, "tab");

        let prev_setup = tab.selection.active_setup_idx;
        match kind.to_ascii_lowercase().as_str() {
            "project" => {
                tab.selection.inspector_focus = InspectorFocus::Project;
            }
            "setup" => {
                let si = if let Some(idx) = explicit_idx {
                    if idx >= tab.project().setups.len() {
                        return Ok(CallToolResult::error(format!(
                            "setup index {idx} out of range (count = {})",
                            tab.project().setups.len()
                        )));
                    }
                    idx
                } else {
                    let sel = item_selector.as_deref().or(setup_selector.as_deref());
                    match resolve_setup_idx(tab.project(), sel) {
                        Ok(si) => si,
                        Err(e) => return Ok(CallToolResult::error(e)),
                    }
                };
                tab.selection.active_setup_idx = si;
                tab.selection.inspector_focus = InspectorFocus::Setup { setup_idx: si };
                if let Some(t_str) = tab_raw {
                    match parse_setup_tab_str(t_str) {
                        Ok(t) => tab.selection.setup_tab = t,
                        Err(e) => return Ok(CallToolResult::error(e)),
                    }
                }
            }
            "operation" | "op" => {
                let si = if let Some(sf) = setup_selector.as_deref() {
                    match resolve_setup_idx(tab.project(), Some(sf)) {
                        Ok(si) => si,
                        Err(e) => return Ok(CallToolResult::error(e)),
                    }
                } else {
                    tab.selection
                        .active_setup_idx
                        .min(tab.project().setups.len().saturating_sub(1))
                };
                let Some(setup) = tab.project().setups.get(si) else {
                    return Ok(CallToolResult::error("project contains no setups"));
                };
                let oi = if let Some(idx) = explicit_idx {
                    if idx >= setup.operations.len() {
                        return Ok(CallToolResult::error(format!(
                            "operation index {idx} out of range in setup '{}'",
                            setup.id
                        )));
                    }
                    idx
                } else if let Some(sel) = item_selector.as_deref() {
                    match resolve_op_idx_in_setup(setup, sel) {
                        Ok(oi) => oi,
                        Err(e) => return Ok(CallToolResult::error(e)),
                    }
                } else if !setup.operations.is_empty() {
                    0
                } else {
                    return Ok(CallToolResult::error(format!(
                        "setup '{}' contains no operations",
                        setup.id
                    )));
                };
                tab.selection.active_setup_idx = si;
                tab.selection.inspector_focus = InspectorFocus::Operation {
                    setup_idx: si,
                    op_idx: oi,
                };
                if let Some(t_str) = tab_raw {
                    match parse_op_tab_str(t_str) {
                        Ok(t) => tab.selection.op_tab = t,
                        Err(e) => return Ok(CallToolResult::error(e)),
                    }
                }
            }
            "sketch" => {
                let idx = if let Some(i) = explicit_idx {
                    if i >= tab.project().sketches.len() {
                        return Ok(CallToolResult::error(format!(
                            "sketch index {i} out of range (count = {})",
                            tab.project().sketches.len()
                        )));
                    }
                    i
                } else if let Some(sel) = item_selector.as_deref() {
                    match resolve_sketch_idx(tab.project(), sel) {
                        Ok(i) => i,
                        Err(e) => return Ok(CallToolResult::error(e)),
                    }
                } else if !tab.project().sketches.is_empty() {
                    0
                } else {
                    return Ok(CallToolResult::error("project contains no sketches"));
                };
                tab.selection.inspector_focus = InspectorFocus::Sketch { sketch_idx: idx };
                tab.selection.selected_sketch_entity_idx = None;
            }
            "model" => {
                let idx = if let Some(i) = explicit_idx {
                    if i >= tab.project().models.len() {
                        return Ok(CallToolResult::error(format!(
                            "model index {i} out of range (count = {})",
                            tab.project().models.len()
                        )));
                    }
                    i
                } else if let Some(sel) = item_selector.as_deref() {
                    match tab.project().models.iter().position(|m| {
                        m.id.eq_ignore_ascii_case(sel) || m.path.eq_ignore_ascii_case(sel)
                    }) {
                        Some(i) => i,
                        None => match sel.parse::<usize>() {
                            Ok(i) if i < tab.project().models.len() => i,
                            _ => {
                                return Ok(CallToolResult::error(format!(
                                    "model '{sel}' not found"
                                )));
                            }
                        },
                    }
                } else if !tab.project().models.is_empty() {
                    0
                } else {
                    return Ok(CallToolResult::error("project contains no models"));
                };
                tab.selection.inspector_focus = InspectorFocus::Model { model_idx: idx };
            }
            "fixture" => {
                let si = if let Some(sf) = setup_selector.as_deref() {
                    match resolve_setup_idx(tab.project(), Some(sf)) {
                        Ok(si) => si,
                        Err(e) => return Ok(CallToolResult::error(e)),
                    }
                } else {
                    tab.selection
                        .active_setup_idx
                        .min(tab.project().setups.len().saturating_sub(1))
                };
                let Some(setup) = tab.project().setups.get(si) else {
                    return Ok(CallToolResult::error("project contains no setups"));
                };
                let fi = if let Some(i) = explicit_idx {
                    if i >= setup.fixtures.len() {
                        return Ok(CallToolResult::error(format!(
                            "fixture index {i} out of range in setup '{}'",
                            setup.id
                        )));
                    }
                    i
                } else if let Some(sel) = item_selector.as_deref() {
                    match setup.fixtures.iter().position(|f| {
                        f.id.eq_ignore_ascii_case(sel) || f.name.eq_ignore_ascii_case(sel)
                    }) {
                        Some(i) => i,
                        None => match sel.parse::<usize>() {
                            Ok(i) if i < setup.fixtures.len() => i,
                            _ => {
                                return Ok(CallToolResult::error(format!(
                                    "fixture '{sel}' not found in setup '{}'",
                                    setup.id
                                )));
                            }
                        },
                    }
                } else if !setup.fixtures.is_empty() {
                    0
                } else {
                    return Ok(CallToolResult::error(format!(
                        "setup '{}' contains no fixtures",
                        setup.id
                    )));
                };
                tab.selection.active_setup_idx = si;
                tab.selection.inspector_focus = InspectorFocus::Setup { setup_idx: si };
                tab.selection.setup_tab = SetupTab::Fixtures;
                tab.selection.selected_fixture_idx = Some(fi);
            }
            "keepout" => {
                let idx = if let Some(i) = explicit_idx {
                    if i >= tab.project().avoid_regions.len() {
                        return Ok(CallToolResult::error(format!(
                            "keep-out region index {i} out of range (count = {})",
                            tab.project().avoid_regions.len()
                        )));
                    }
                    i
                } else if let Some(sel) = item_selector.as_deref() {
                    match tab.project().avoid_regions.iter().position(|r| {
                        r.id.eq_ignore_ascii_case(sel) || r.name.eq_ignore_ascii_case(sel)
                    }) {
                        Some(i) => i,
                        None => match sel.parse::<usize>() {
                            Ok(i) if i < tab.project().avoid_regions.len() => i,
                            _ => {
                                return Ok(CallToolResult::error(format!(
                                    "keep-out region '{sel}' not found"
                                )));
                            }
                        },
                    }
                } else if !tab.project().avoid_regions.is_empty() {
                    0
                } else {
                    return Ok(CallToolResult::error(
                        "project contains no keep-out regions",
                    ));
                };
                tab.selection.inspector_focus = InspectorFocus::KeepOutRegion { region_idx: idx };
            }
            "tool" => {
                let idx = if let Some(i) = explicit_idx {
                    if i >= tab.project().tools.len() {
                        return Ok(CallToolResult::error(format!(
                            "tool index {i} out of range (count = {})",
                            tab.project().tools.len()
                        )));
                    }
                    i
                } else if let Some(sel) = item_selector.as_deref() {
                    let num_str = sel
                        .strip_prefix('T')
                        .or_else(|| sel.strip_prefix('t'))
                        .unwrap_or(sel);
                    match tab.project().tools.iter().position(|t| {
                        t.id.0.eq_ignore_ascii_case(sel)
                            || t.name.eq_ignore_ascii_case(sel)
                            || num_str.parse::<u32>().is_ok_and(|n| t.tool_number == n)
                    }) {
                        Some(i) => i,
                        None => match sel.parse::<usize>() {
                            Ok(i) if i < tab.project().tools.len() => i,
                            _ => {
                                return Ok(CallToolResult::error(format!(
                                    "project tool '{sel}' not found"
                                )));
                            }
                        },
                    }
                } else if !tab.project().tools.is_empty() {
                    0
                } else {
                    return Ok(CallToolResult::error("project contains no embedded tools"));
                };
                tab.selection.inspector_focus = InspectorFocus::ProjectTool { tool_idx: idx };
            }
            other => {
                return Ok(CallToolResult::error(format!(
                    "unknown gui_focus_item kind '{other}'; expected project, setup, operation, sketch, model, fixture, keepout, or tool"
                )));
            }
        }

        if tab.selection.active_setup_idx != prev_setup {
            tab.workers.cached_frame_geo = None;
        }
        self.sync_viewport_scene_state();
        ctx.request_repaint();

        let Some(tab) = self.tab_manager.active_tab() else {
            return Ok(CallToolResult::error(NO_TAB_OPEN_ERR));
        };
        CallToolResult::json(&json!({
            "active_setup_idx": tab.selection.active_setup_idx,
            "inspector_focus": format_inspector_focus(tab.project(), tab.selection.inspector_focus),
            "setup_tab": format_setup_tab(tab.selection.setup_tab),
            "op_tab": format_op_tab(tab.selection.op_tab),
            "selected_fixture_idx": tab.selection.selected_fixture_idx,
        }))
    }

    /// Renders the active live 3D CAD/CAM viewport offscreen via `wgpu` and returns `(rgba, png)`.
    pub fn capture_viewport_offscreen_headless(
        &mut self,
        width: u32,
        height: u32,
    ) -> Result<(Vec<u8>, Vec<u8>), String> {
        if self.tab_manager.is_welcome_view() {
            return Err(NO_TAB_OPEN_ERR.to_string());
        }
        let width = width.clamp(64, 1920);
        let height = height.clamp(64, 1080);

        self.sync_viewport_scene_state();
        if let Some(tab) = self.tab_manager.active_tab_mut()
            && tab.sim_panel.show_simulation
            && tab.sim_panel.active_result.is_some()
        {
            let vis = tab.sim_panel.resolve_viewport_visuals_sync(
                tab.doc_session.doc(),
                tab.selection.active_setup_idx,
            );
            tab.highlight.sim_active = vis.sim_active;
            tab.highlight.sim_stock_source = vis.stock;
            tab.highlight.sim_tool_mesh = vis.cutter;
            tab.highlight.sim_trail_limit = vis.trail_limit;
            tab.highlight.sim_rotary_deg = vis.rotary_deg;
        }
        let Some(tab) = self.tab_manager.active_tab() else {
            return Err(NO_TAB_OPEN_ERR.to_string());
        };
        let doc_opt = tab.assets.model.as_ref().map(|m| m.doc.as_ref());

        let pixels = if let Some(rs) = &self.wgpu_render_state {
            render_offscreen_rgba_on_device(
                &rs.device,
                &rs.queue,
                doc_opt,
                &tab.camera,
                &tab.highlight,
                width,
                height,
            )?
        } else {
            #[cfg(feature = "gpu-compute")]
            let shared_gpu = tab.sim_panel.gpu_context().cloned();
            #[cfg(feature = "gpu-compute")]
            if let Some(gpu_ctx) = shared_gpu {
                render_offscreen_rgba_on_device(
                    gpu_ctx.device(),
                    gpu_ctx.queue(),
                    doc_opt,
                    &tab.camera,
                    &tab.highlight,
                    width,
                    height,
                )?
            } else {
                render_offscreen_rgba_headless(doc_opt, &tab.camera, &tab.highlight, width, height)?
            }
            #[cfg(not(feature = "gpu-compute"))]
            {
                render_offscreen_rgba_headless(doc_opt, &tab.camera, &tab.highlight, width, height)?
            }
        };

        let png_bytes = encode_rgba_to_png(&pixels, width, height)?;
        Ok((pixels, png_bytes))
    }

    pub(super) fn exec_gui_capture_viewport(
        &mut self,
        args: &Value,
    ) -> Result<CallToolResult, McpError> {
        if self.tab_manager.is_welcome_view() {
            return Ok(CallToolResult::error(NO_TAB_OPEN_ERR));
        }
        let width = args
            .get("width")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or(800)
            .clamp(64, 1920);
        let height = args
            .get("height")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or(600)
            .clamp(64, 1080);

        let (_pixels, png_bytes) = match self.capture_viewport_offscreen_headless(width, height) {
            Ok(out) => out,
            Err(err) => {
                return Ok(CallToolResult::error(format!(
                    "viewport offscreen capture failed: {err}"
                )));
            }
        };

        let Some(tab) = self.tab_manager.active_tab() else {
            return Ok(CallToolResult::error(NO_TAB_OPEN_ERR));
        };
        let (eye, _, _, _) = tab.camera.basis();
        let meta = serde_json::to_string_pretty(&json!({
            "width": width,
            "height": height,
            "png_bytes": png_bytes.len(),
            "camera": {
                "eye_mm": [eye.x, eye.y, eye.z],
                "target_mm": [tab.camera.target_mm.x, tab.camera.target_mm.y, tab.camera.target_mm.z],
                "orthographic": tab.camera.projection.is_orthographic(),
            }
        }))
        .ok();

        Ok(CallToolResult::png_image(&png_bytes, meta))
    }

    pub(super) fn exec_gui_undo_redo(
        &mut self,
        ctx: &egui::Context,
        args: &Value,
    ) -> Result<CallToolResult, McpError> {
        let Some(tab) = self.tab_manager.active_tab() else {
            return Ok(CallToolResult::error(NO_TAB_OPEN_ERR));
        };
        let Some(action) = json_str(args, "action") else {
            return Ok(CallToolResult::error(
                "gui_undo_redo requires 'action' ('undo' or 'redo')",
            ));
        };
        let before_undo = tab.undo_len();
        let before_redo = tab.redo_len();
        let norm = action.to_ascii_lowercase();
        let applied = match norm.as_str() {
            "undo" => {
                self.perform_undo();
                self.tab_manager
                    .active_tab()
                    .is_some_and(|t| t.undo_len() != before_undo)
            }
            "redo" => {
                self.perform_redo();
                self.tab_manager
                    .active_tab()
                    .is_some_and(|t| t.redo_len() != before_redo)
            }
            other => {
                return Ok(CallToolResult::error(format!(
                    "invalid gui_undo_redo action '{other}'; expected 'undo' or 'redo'"
                )));
            }
        };

        self.clamp_selection_bounds();
        self.sync_viewport_scene_state();
        ctx.request_repaint();

        let (undo_len, redo_len) = self
            .tab_manager
            .active_tab()
            .map_or((0, 0), |t| (t.undo_len(), t.redo_len()));
        CallToolResult::json(&json!({
            "action": norm,
            "applied": applied,
            "undo_len": undo_len,
            "redo_len": redo_len,
            "is_dirty": self.is_project_dirty(),
        }))
    }

    pub(super) fn dispatch_gui_open_gcode_backplot(
        &mut self,
        ctx: &egui::Context,
        args: &Value,
        reply_tx: Sender<GuiMcpResponse>,
    ) {
        let gcode_path_arg = json_str(args, "gcode_path")
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let gcode_text_arg = args.get("gcode_text").and_then(Value::as_str);

        let (source_label, file_path, gcode_text) = match (gcode_path_arg, gcode_text_arg) {
            (Some(_), Some(_)) => {
                let _ = reply_tx.send(GuiMcpResponse::Tool(Ok(CallToolResult::error(
                    "'gcode_path' and 'gcode_text' are mutually exclusive; provide exactly one",
                ))));
                return;
            }
            (None, None) => {
                let _ = reply_tx.send(GuiMcpResponse::Tool(Ok(CallToolResult::error(
                    "gui_open_gcode_backplot requires either 'gcode_path' or 'gcode_text'",
                ))));
                return;
            }
            (Some(raw_path), None) => {
                let p = PathBuf::from(raw_path);
                let text = match std::fs::read_to_string(&p) {
                    Ok(t) => t,
                    Err(e) => {
                        let _ = reply_tx.send(GuiMcpResponse::Tool(Ok(CallToolResult::error(
                            format!("failed to read '{}': {e}", p.display()),
                        ))));
                        return;
                    }
                };
                let label = p
                    .file_name()
                    .and_then(|s| s.to_str())
                    .map(str::to_string)
                    .unwrap_or_else(|| p.display().to_string());
                (label, Some(p), text)
            }
            (None, Some(text)) => ("<inline>".to_string(), None, text.to_string()),
        };

        let tool_overrides = match parse_backplot_tools_json(args.get("tools")) {
            Ok(t) => t,
            Err(e) => {
                let _ = reply_tx.send(GuiMcpResponse::Tool(Ok(CallToolResult::error(e))));
                return;
            }
        };
        let stock_spec = match parse_backplot_stock_json(args.get("stock")) {
            Ok(s) => s,
            Err(e) => {
                let _ = reply_tx.send(GuiMcpResponse::Tool(Ok(CallToolResult::error(e))));
                return;
            }
        };
        let engine = match json_str(args, "engine") {
            Some(raw) => match SimEngineKind::from_str_loose(raw) {
                Ok(e) => e,
                Err(e) => {
                    let _ = reply_tx.send(GuiMcpResponse::Tool(Ok(CallToolResult::error(e))));
                    return;
                }
            },
            None => SimEngineKind::TriDexel,
        };
        let resolution = match json_str(args, "resolution") {
            Some(raw) => match SimResolution::from_str_loose(raw) {
                Ok(r) => r,
                Err(e) => {
                    let _ = reply_tx.send(GuiMcpResponse::Tool(Ok(CallToolResult::error(e))));
                    return;
                }
            },
            None => SimResolution::Standard,
        };
        let backend_choice = match json_str(args, "backend") {
            Some(raw) => match SimComputeBackendChoice::from_str_loose(raw) {
                Ok(b) => b,
                Err(e) => {
                    let _ = reply_tx.send(GuiMcpResponse::Tool(Ok(CallToolResult::error(e))));
                    return;
                }
            },
            None => SimComputeBackendChoice::Auto,
        };
        let strict = args.get("strict").and_then(Value::as_bool).unwrap_or(false);
        let wait_for_completion = args
            .get("wait_for_completion")
            .and_then(Value::as_bool)
            .unwrap_or(true);

        if let Some(ref p) = file_path {
            self.record_recent_file(p);
        }
        self.open_gcode_backplot_text(source_label.clone(), file_path.clone(), gcode_text, ctx);

        if let Some(target_raw) = json_str(args, "target_path")
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if let Err(e) = self.load_backplot_target_cad_file(&PathBuf::from(target_raw)) {
                let _ = reply_tx.send(GuiMcpResponse::Tool(Ok(CallToolResult::error(e))));
                return;
            }
        } else {
            self.clear_backplot_target_cad();
        }

        if let Some(bp_tab) = self.tab_manager.active_backplot_tab_mut() {
            bp_tab.session.tool_overrides = tool_overrides;
            bp_tab.session.stock_spec = stock_spec;
            bp_tab.session.engine = engine;
            bp_tab.session.resolution = resolution;
            bp_tab.session.backend_choice = backend_choice;
        }
        self.trigger_backplot_reverify(ctx);

        if let Some(bp_tab) = self.tab_manager.active_backplot_tab_mut() {
            let tab_id = bp_tab.id.0;
            if wait_for_completion {
                let job_gen = bp_tab.session.job_generation;
                bp_tab
                    .session
                    .pending_mcp_replies
                    .push(PendingBackplotMcpReply {
                        generation: job_gen,
                        strict,
                        reply_tx,
                    });
            } else {
                let _ = reply_tx.send(GuiMcpResponse::Tool(CallToolResult::json(&json!({
                    "tab_id": tab_id,
                    "workspace_mode": WorkspaceMode::GCodeBackplot.as_slug(),
                    "backplot_file": file_path.as_ref().map(|p| p.display().to_string()).unwrap_or(source_label),
                    "in_flight": bp_tab.session.worker_in_flight,
                    "generation": bp_tab.session.job_generation,
                }))));
            }
        }
        ctx.request_repaint();
    }

    pub(super) fn exec_gui_select_model(
        &mut self,
        ctx: &egui::Context,
        args: &Value,
    ) -> Result<CallToolResult, McpError> {
        let Some(tab) = self.tab_manager.active_tab_mut() else {
            return Ok(CallToolResult::error(NO_TAB_OPEN_ERR));
        };
        let model_id = json_str(args, "model_id")
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let Some(mid) = model_id else {
            return Ok(CallToolResult::error(
                "gui_select_model requires 'model_id'",
            ));
        };
        let Some(model_idx) = tab
            .project()
            .models
            .iter()
            .position(|m| m.id.eq_ignore_ascii_case(mid))
        else {
            return Ok(CallToolResult::error(format!(
                "model '{mid}' not found in project"
            )));
        };
        let body_index = args
            .get("body_index")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok());
        tab.selection.inspector_focus = InspectorFocus::Model { model_idx };
        if let Some(bi) = body_index {
            tab.selection.selected_setup_part = Some(chip_cad::PartKey::model_body(
                tab.project().models[model_idx].id.clone(),
                bi,
            ));
        } else if tab.project().models[model_idx].role.is_part() {
            tab.selection.selected_setup_part = Some(chip_cad::PartKey::whole_model(
                tab.project().models[model_idx].id.clone(),
            ));
        }
        ctx.request_repaint();
        CallToolResult::json(&json!({
            "model_idx": model_idx,
            "model_id": tab.project().models[model_idx].id,
            "body_index": body_index,
        }))
    }

    pub(super) fn exec_gui_focus_setup_part(
        &mut self,
        ctx: &egui::Context,
        args: &Value,
    ) -> Result<CallToolResult, McpError> {
        let Some(tab) = self.tab_manager.active_tab_mut() else {
            return Ok(CallToolResult::error(NO_TAB_OPEN_ERR));
        };
        let setup_idx = if let Some(s_sel) = json_str_or_usize(args, "setup") {
            match resolve_setup_idx(tab.project(), Some(&s_sel)) {
                Ok(idx) => idx,
                Err(e) => return Ok(CallToolResult::error(e)),
            }
        } else {
            tab.selection.active_setup_idx
        };
        if setup_idx >= tab.project().setups.len() {
            return Ok(CallToolResult::error(format!(
                "invalid setup index {setup_idx}"
            )));
        }
        let Some(mid) = json_str(args, "model_id")
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return Ok(CallToolResult::error(
                "gui_focus_setup_part requires 'model_id'",
            ));
        };
        let body_index = args
            .get("body_index")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok());
        tab.selection.active_setup_idx = setup_idx;
        tab.selection.inspector_focus = InspectorFocus::Setup { setup_idx };
        tab.selection.setup_tab = SetupTab::Wcs;
        tab.selection.selected_setup_part = Some(chip_cad::PartKey {
            model_id: mid.to_string(),
            body_index,
            instance_id: None,
        });
        if let Some(enable_gizmo) = args.get("enable_gizmo").and_then(Value::as_bool) {
            tab.selection.part_gizmo.enabled = enable_gizmo;
        }
        tab.assets
            .sync_active_setup_composed_model(tab.doc_session.doc(), setup_idx);
        tab.workers.cached_frame_geo = None;
        ctx.request_repaint();
        CallToolResult::json(&json!({
            "setup_idx": setup_idx,
            "setup_id": tab.project().setups[setup_idx].id,
            "model_id": mid,
            "body_index": body_index,
            "gizmo_enabled": tab.selection.part_gizmo.enabled,
        }))
    }
}
