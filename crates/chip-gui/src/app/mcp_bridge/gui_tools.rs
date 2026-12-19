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

// ─────────────────────────────────────────────────────────────────────────────
// 6 Live Desktop GUI Extension Tools
// ─────────────────────────────────────────────────────────────────────────────

impl ChipCutterApp {
    pub(crate) fn build_gui_session_state_json(&self) -> Value {
        let active_setup = self.project.setups.get(self.selection.active_setup_idx);
        let (eye, _, _, _) = self.camera.basis();
        let total_sim_sec = self
            .sim_panel
            .active_result
            .as_ref()
            .map_or(0.0, |r| r.timeline.total_time_sec);
        let progress = if total_sim_sec > 1e-9 {
            (self.sim_panel.current_time_sec / total_sim_sec).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let diag_count = self
            .sim_panel
            .active_result
            .as_ref()
            .map_or(0, |r| r.diagnostics.len());
        let active_stock_mode = self.sim_panel.effective_stock_display_mode();

        let backplot_file = if self.workspace_mode == WorkspaceMode::GCodeBackplot {
            self.backplot
                .file_path
                .as_ref()
                .map(|p| p.display().to_string())
                .or_else(|| {
                    (!self.backplot.source_label.is_empty())
                        .then(|| self.backplot.source_label.clone())
                })
        } else {
            None
        };
        let active_gcode_line = if self.workspace_mode == WorkspaceMode::GCodeBackplot {
            self.backplot.active_line
        } else {
            None
        };
        let backplot_passed = if self.workspace_mode == WorkspaceMode::GCodeBackplot {
            self.backplot.passed()
        } else {
            None
        };

        let part_model_ids: Vec<&str> = self
            .project
            .models
            .iter()
            .filter(|m| m.role.is_part())
            .map(|m| m.id.as_str())
            .collect();
        let selected_setup_part = self.selection.selected_setup_part.as_ref().map(|pk| {
            json!({
                "model_id": pk.model_id,
                "body_index": pk.body_index,
            })
        });

        json!({
            "workspace_mode": self.workspace_mode.as_slug(),
            "backplot_file": backplot_file,
            "active_gcode_line": active_gcode_line,
            "backplot_passed": backplot_passed,
            "project_path": self.session.project_file_path.as_ref().map(|p| p.display().to_string()),
            "project_name": self.project.project_name,
            "part_model_ids": part_model_ids,
            "selected_setup_part": selected_setup_part,
            "is_dirty": self.is_project_dirty(),
            "active_setup_idx": self.selection.active_setup_idx,
            "active_setup_id": active_setup.map(|s| s.id.as_str()),
            "inspector_focus": format_inspector_focus(&self.project, self.selection.inspector_focus),
            "setup_tab": format_setup_tab(self.selection.setup_tab),
            "op_tab": format_op_tab(self.selection.op_tab),
            "camera": {
                "eye_mm": [eye.x, eye.y, eye.z],
                "target_mm": [self.camera.target_mm.x, self.camera.target_mm.y, self.camera.target_mm.z],
                "distance_mm": self.camera.distance_mm,
                "yaw_rad": self.camera.yaw_rad,
                "pitch_rad": self.camera.pitch_rad,
                "orthographic": self.camera.projection.is_orthographic(),
            },
            "visibility": {
                "toolpaths": self.highlight.show_toolpaths,
                "rapids": self.highlight.show_rapids,
                "stock": self.highlight.show_stock,
                "fixtures": self.highlight.show_fixtures,
                "ghost_part": self.highlight.ghost_part,
                "sim_stock": self.sim_panel.show_machined_stock,
                "sim_cutter": self.sim_panel.show_cutter_assembly,
                "sim_heatmap": active_stock_mode == SimStockDisplayMode::ErrorHeatmap,
                "cutting_speed_heatmap": active_stock_mode == SimStockDisplayMode::CuttingSpeedHeatmap,
                "finish_heatmap": active_stock_mode == SimStockDisplayMode::FinishEstimateHeatmap,
                "reach_heatmap": self.highlight.show_reach_heatmap,
                "z_planes": self.overlay_prefs.show_z_planes,
                "grid": self.highlight.show_grid,
            },
            "sim": {
                "engine": self.sim_panel.engine,
                "resolution": self.sim_panel.resolution,
                "show_simulation": self.sim_panel.show_simulation,
                "stock_display_mode": active_stock_mode.as_slug(),
                "current_time_sec": self.sim_panel.current_time_sec,
                "total_time_sec": total_sim_sec,
                "progress": progress,
                "is_busy": self.sim_panel.is_busy(),
                "diagnostics_count": diag_count,
            },
            "history": {
                "undo_len": self.history.undo_len(),
                "redo_len": self.history.redo_len(),
            },
        })
    }

    pub(super) fn exec_gui_set_camera(
        &mut self,
        ctx: &egui::Context,
        args: &Value,
    ) -> Result<CallToolResult, McpError> {
        if let Some(ortho) = args.get("orthographic").and_then(Value::as_bool)
            && ortho != self.camera.projection.is_orthographic()
        {
            self.camera.toggle_projection();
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
                    CaptureView::Standard(sv) => self.camera.set_standard_view(sv),
                    CaptureView::SetupTop => self.align_camera_to_active_setup(),
                    CaptureView::ActiveSketch => {
                        let sk_idx = match self.selection.inspector_focus {
                            InspectorFocus::Sketch { sketch_idx } => sketch_idx,
                            _ => 0,
                        };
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

        if let Some(t) = explicit_target {
            self.camera.target_mm = DVec3::new(t[0], t[1], t[2]);
        }
        if let Some(e) = explicit_eye {
            let eye = DVec3::new(e[0], e[1], e[2]);
            let offset = eye - self.camera.target_mm;
            let dist = offset.length();
            if !dist.is_finite() || dist < 1e-4 {
                return Ok(CallToolResult::error(
                    "eye_mm must be distinct from target_mm (distance > 1e-4 mm)",
                ));
            }
            let dir_local = self
                .camera
                .turntable_frame
                .world_to_local_dir(offset / dist)
                .normalize_or_zero();
            let prev_mode = self.camera.orbit_mode;
            self.camera.set_orbit_mode(OrbitMode::TurntableZUp);
            self.camera.distance_mm = dist.clamp(5.0, 1e6);
            self.camera.pitch_rad = dir_local.z.clamp(-1.0, 1.0).asin();
            self.camera.yaw_rad = dir_local.y.atan2(dir_local.x);
            if prev_mode == OrbitMode::FreeTrackball {
                self.camera.set_orbit_mode(OrbitMode::FreeTrackball);
            }
        }
        if let Some(dist) = args.get("distance_mm").and_then(Value::as_f64) {
            if !dist.is_finite() || dist <= 0.0 {
                return Ok(CallToolResult::error(
                    "distance_mm must be a positive finite number",
                ));
            }
            self.camera.distance_mm = dist.clamp(5.0, 1e6);
        }
        if args.get("fit").and_then(Value::as_bool).unwrap_or(false) {
            self.fit_scene_to_viewport();
        }

        self.sync_viewport_scene_state();
        ctx.request_repaint();

        let (eye, _, _, _) = self.camera.basis();
        CallToolResult::json(&json!({
            "camera": {
                "eye_mm": [eye.x, eye.y, eye.z],
                "target_mm": [self.camera.target_mm.x, self.camera.target_mm.y, self.camera.target_mm.z],
                "distance_mm": self.camera.distance_mm,
                "yaw_rad": self.camera.yaw_rad,
                "pitch_rad": self.camera.pitch_rad,
                "orthographic": self.camera.projection.is_orthographic(),
            }
        }))
    }

    pub(super) fn exec_gui_set_visibility(
        &mut self,
        ctx: &egui::Context,
        args: &Value,
    ) -> Result<CallToolResult, McpError> {
        if let Some(v) = json_bool_any(args, &["toolpaths", "paths"]) {
            self.highlight.show_toolpaths = v;
            self.session.prefs.show_toolpaths = v;
        }
        if let Some(v) = json_bool_any(args, &["rapids"]) {
            self.highlight.show_rapids = v;
            self.session.prefs.show_rapids = v;
        }
        if let Some(v) = json_bool_any(args, &["stock"]) {
            self.highlight.show_stock = v;
            self.session.prefs.show_stock = v;
        }
        if let Some(v) = json_bool_any(args, &["fixtures"]) {
            self.highlight.show_fixtures = v;
            self.session.prefs.show_fixtures = v;
        }
        if let Some(v) = json_bool_any(args, &["ghost_part", "ghost"]) {
            self.highlight.ghost_part = v;
            self.session.prefs.ghost_part = v;
        }
        if let Some(v) = json_bool_any(args, &["sim"]) {
            self.sim_panel.show_simulation = v;
            self.sim_panel.show_machined_stock = v;
        }
        if let Some(v) = json_bool_any(args, &["sim_stock"]) {
            self.sim_panel.show_machined_stock = v;
        }
        if let Some(v) = json_bool_any(args, &["sim_cutter"]) {
            self.sim_panel.show_cutter_assembly = v;
        }
        if let Some(v) = json_bool_any(args, &["sim_heatmap", "heatmap"]) {
            if v {
                self.sim_panel
                    .set_stock_display_mode(SimStockDisplayMode::ErrorHeatmap);
            } else if self.sim_panel.effective_stock_display_mode()
                == SimStockDisplayMode::ErrorHeatmap
            {
                let fallback = self.sim_panel.non_heatmap_fallback_mode();
                self.sim_panel.set_stock_display_mode(fallback);
            }
        }
        if let Some(v) = json_bool_any(args, &["cutting_speed_heatmap"]) {
            if v {
                self.sim_panel
                    .set_stock_display_mode(SimStockDisplayMode::CuttingSpeedHeatmap);
            } else if self.sim_panel.effective_stock_display_mode()
                == SimStockDisplayMode::CuttingSpeedHeatmap
            {
                let fallback = self.sim_panel.non_heatmap_fallback_mode();
                self.sim_panel.set_stock_display_mode(fallback);
            }
        }
        if let Some(v) = json_bool_any(args, &["finish_heatmap"]) {
            if v {
                self.sim_panel
                    .set_stock_display_mode(SimStockDisplayMode::FinishEstimateHeatmap);
            } else if self.sim_panel.effective_stock_display_mode()
                == SimStockDisplayMode::FinishEstimateHeatmap
            {
                let fallback = self.sim_panel.non_heatmap_fallback_mode();
                self.sim_panel.set_stock_display_mode(fallback);
            }
        }
        if let Some(v) = json_bool_any(args, &["reach_heatmap"]) {
            self.highlight.show_reach_heatmap = v;
        }
        if let Some(v) = json_bool_any(args, &["z_planes"]) {
            self.overlay_prefs.show_z_planes = v;
        }
        if let Some(v) = json_bool_any(args, &["grid"]) {
            self.highlight.show_grid = v;
        }

        self.sync_viewport_scene_state();
        ctx.request_repaint();

        let active_stock_mode = self.sim_panel.effective_stock_display_mode();
        CallToolResult::json(&json!({
            "visibility": {
                "toolpaths": self.highlight.show_toolpaths,
                "rapids": self.highlight.show_rapids,
                "stock": self.highlight.show_stock,
                "fixtures": self.highlight.show_fixtures,
                "ghost_part": self.highlight.ghost_part,
                "sim_stock": self.sim_panel.show_machined_stock,
                "sim_cutter": self.sim_panel.show_cutter_assembly,
                "sim_heatmap": active_stock_mode == SimStockDisplayMode::ErrorHeatmap,
                "cutting_speed_heatmap": active_stock_mode == SimStockDisplayMode::CuttingSpeedHeatmap,
                "finish_heatmap": active_stock_mode == SimStockDisplayMode::FinishEstimateHeatmap,
                "reach_heatmap": self.highlight.show_reach_heatmap,
                "z_planes": self.overlay_prefs.show_z_planes,
                "grid": self.highlight.show_grid,
            }
        }))
    }

    pub(super) fn exec_gui_focus_item(
        &mut self,
        ctx: &egui::Context,
        args: &Value,
    ) -> Result<CallToolResult, McpError> {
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

        let prev_setup = self.selection.active_setup_idx;
        match kind.to_ascii_lowercase().as_str() {
            "project" => {
                self.selection.inspector_focus = InspectorFocus::Project;
            }
            "setup" => {
                let si = if let Some(idx) = explicit_idx {
                    if idx >= self.project.setups.len() {
                        return Ok(CallToolResult::error(format!(
                            "setup index {idx} out of range (count = {})",
                            self.project.setups.len()
                        )));
                    }
                    idx
                } else {
                    let sel = item_selector.as_deref().or(setup_selector.as_deref());
                    match resolve_setup_idx(&self.project, sel) {
                        Ok(si) => si,
                        Err(e) => return Ok(CallToolResult::error(e)),
                    }
                };
                self.selection.active_setup_idx = si;
                self.selection.inspector_focus = InspectorFocus::Setup { setup_idx: si };
                if let Some(tab) = tab_raw {
                    match parse_setup_tab_str(tab) {
                        Ok(t) => self.selection.setup_tab = t,
                        Err(e) => return Ok(CallToolResult::error(e)),
                    }
                }
            }
            "operation" | "op" => {
                let si = if let Some(sf) = setup_selector.as_deref() {
                    match resolve_setup_idx(&self.project, Some(sf)) {
                        Ok(si) => si,
                        Err(e) => return Ok(CallToolResult::error(e)),
                    }
                } else {
                    self.selection
                        .active_setup_idx
                        .min(self.project.setups.len().saturating_sub(1))
                };
                let Some(setup) = self.project.setups.get(si) else {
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
                self.selection.active_setup_idx = si;
                self.selection.inspector_focus = InspectorFocus::Operation {
                    setup_idx: si,
                    op_idx: oi,
                };
                if let Some(tab) = tab_raw {
                    match parse_op_tab_str(tab) {
                        Ok(t) => self.selection.op_tab = t,
                        Err(e) => return Ok(CallToolResult::error(e)),
                    }
                }
            }
            "sketch" => {
                let idx = if let Some(i) = explicit_idx {
                    if i >= self.project.sketches.len() {
                        return Ok(CallToolResult::error(format!(
                            "sketch index {i} out of range (count = {})",
                            self.project.sketches.len()
                        )));
                    }
                    i
                } else if let Some(sel) = item_selector.as_deref() {
                    match resolve_sketch_idx(&self.project, sel) {
                        Ok(i) => i,
                        Err(e) => return Ok(CallToolResult::error(e)),
                    }
                } else if !self.project.sketches.is_empty() {
                    0
                } else {
                    return Ok(CallToolResult::error("project contains no sketches"));
                };
                self.selection.inspector_focus = InspectorFocus::Sketch { sketch_idx: idx };
                self.selection.selected_sketch_entity_idx = None;
            }
            "model" => {
                let idx = if let Some(i) = explicit_idx {
                    if i >= self.project.models.len() {
                        return Ok(CallToolResult::error(format!(
                            "model index {i} out of range (count = {})",
                            self.project.models.len()
                        )));
                    }
                    i
                } else if let Some(sel) = item_selector.as_deref() {
                    match self.project.models.iter().position(|m| {
                        m.id.eq_ignore_ascii_case(sel) || m.path.eq_ignore_ascii_case(sel)
                    }) {
                        Some(i) => i,
                        None => match sel.parse::<usize>() {
                            Ok(i) if i < self.project.models.len() => i,
                            _ => {
                                return Ok(CallToolResult::error(format!(
                                    "model '{sel}' not found"
                                )));
                            }
                        },
                    }
                } else if !self.project.models.is_empty() {
                    0
                } else {
                    return Ok(CallToolResult::error("project contains no models"));
                };
                self.selection.inspector_focus = InspectorFocus::Model { model_idx: idx };
            }
            "fixture" => {
                let si = if let Some(sf) = setup_selector.as_deref() {
                    match resolve_setup_idx(&self.project, Some(sf)) {
                        Ok(si) => si,
                        Err(e) => return Ok(CallToolResult::error(e)),
                    }
                } else {
                    self.selection
                        .active_setup_idx
                        .min(self.project.setups.len().saturating_sub(1))
                };
                let Some(setup) = self.project.setups.get(si) else {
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
                self.selection.active_setup_idx = si;
                self.selection.inspector_focus = InspectorFocus::Setup { setup_idx: si };
                self.selection.setup_tab = SetupTab::Fixtures;
                self.selection.selected_fixture_idx = Some(fi);
            }
            "keepout" => {
                let idx = if let Some(i) = explicit_idx {
                    if i >= self.project.avoid_regions.len() {
                        return Ok(CallToolResult::error(format!(
                            "keep-out region index {i} out of range (count = {})",
                            self.project.avoid_regions.len()
                        )));
                    }
                    i
                } else if let Some(sel) = item_selector.as_deref() {
                    match self.project.avoid_regions.iter().position(|r| {
                        r.id.eq_ignore_ascii_case(sel) || r.name.eq_ignore_ascii_case(sel)
                    }) {
                        Some(i) => i,
                        None => match sel.parse::<usize>() {
                            Ok(i) if i < self.project.avoid_regions.len() => i,
                            _ => {
                                return Ok(CallToolResult::error(format!(
                                    "keep-out region '{sel}' not found"
                                )));
                            }
                        },
                    }
                } else if !self.project.avoid_regions.is_empty() {
                    0
                } else {
                    return Ok(CallToolResult::error(
                        "project contains no keep-out regions",
                    ));
                };
                self.selection.inspector_focus = InspectorFocus::KeepOutRegion { region_idx: idx };
            }
            "tool" => {
                let idx = if let Some(i) = explicit_idx {
                    if i >= self.project.tools.len() {
                        return Ok(CallToolResult::error(format!(
                            "tool index {i} out of range (count = {})",
                            self.project.tools.len()
                        )));
                    }
                    i
                } else if let Some(sel) = item_selector.as_deref() {
                    let num_str = sel
                        .strip_prefix('T')
                        .or_else(|| sel.strip_prefix('t'))
                        .unwrap_or(sel);
                    match self.project.tools.iter().position(|t| {
                        t.id.0.eq_ignore_ascii_case(sel)
                            || t.name.eq_ignore_ascii_case(sel)
                            || num_str.parse::<u32>().is_ok_and(|n| t.tool_number == n)
                    }) {
                        Some(i) => i,
                        None => match sel.parse::<usize>() {
                            Ok(i) if i < self.project.tools.len() => i,
                            _ => {
                                return Ok(CallToolResult::error(format!(
                                    "project tool '{sel}' not found"
                                )));
                            }
                        },
                    }
                } else if !self.project.tools.is_empty() {
                    0
                } else {
                    return Ok(CallToolResult::error("project contains no embedded tools"));
                };
                self.selection.inspector_focus = InspectorFocus::ProjectTool { tool_idx: idx };
            }
            other => {
                return Ok(CallToolResult::error(format!(
                    "unknown gui_focus_item kind '{other}'; expected project, setup, operation, sketch, model, fixture, keepout, or tool"
                )));
            }
        }

        if self.selection.active_setup_idx != prev_setup {
            self.workers.cached_frame_geo = None;
        }
        self.sync_viewport_scene_state();
        ctx.request_repaint();

        CallToolResult::json(&json!({
            "active_setup_idx": self.selection.active_setup_idx,
            "inspector_focus": format_inspector_focus(&self.project, self.selection.inspector_focus),
            "setup_tab": format_setup_tab(self.selection.setup_tab),
            "op_tab": format_op_tab(self.selection.op_tab),
            "selected_fixture_idx": self.selection.selected_fixture_idx,
        }))
    }

    /// Renders the active live 3D CAD/CAM viewport offscreen via `wgpu` (reusing `wgpu_render_state`
    /// or `sim_panel`'s shared `GpuSimContext` device when present so zero-readback `GpuGrid`
    /// handles stay on their owning device, otherwise falling back to a headless `wgpu` device)
    /// and returns `(rgba_pixels, png_bytes)`.
    pub fn capture_viewport_offscreen_headless(
        &mut self,
        width: u32,
        height: u32,
    ) -> Result<(Vec<u8>, Vec<u8>), String> {
        let width = width.clamp(64, 1920);
        let height = height.clamp(64, 1080);

        self.sync_viewport_scene_state();
        if self.workspace_mode == WorkspaceMode::CamProject
            && self.sim_panel.show_simulation
            && self.sim_panel.active_result.is_some()
        {
            let vis = self
                .sim_panel
                .resolve_viewport_visuals_sync(&self.project, self.selection.active_setup_idx);
            self.highlight.sim_active = vis.sim_active;
            self.highlight.sim_stock_source = vis.stock;
            self.highlight.sim_tool_mesh = vis.cutter;
            self.highlight.sim_trail_limit = vis.trail_limit;
            self.highlight.sim_rotary_deg = vis.rotary_deg;
        }
        let doc_opt = self.assets.model.as_ref().map(|m| m.doc.as_ref());

        let pixels = if let Some(rs) = &self.wgpu_render_state {
            render_offscreen_rgba_on_device(
                &rs.device,
                &rs.queue,
                doc_opt,
                &self.camera,
                &self.highlight,
                width,
                height,
            )?
        } else {
            #[cfg(feature = "gpu-compute")]
            let shared_gpu = self.sim_panel.gpu_context().cloned();
            #[cfg(feature = "gpu-compute")]
            if let Some(gpu_ctx) = shared_gpu {
                render_offscreen_rgba_on_device(
                    gpu_ctx.device(),
                    gpu_ctx.queue(),
                    doc_opt,
                    &self.camera,
                    &self.highlight,
                    width,
                    height,
                )?
            } else {
                render_offscreen_rgba_headless(
                    doc_opt,
                    &self.camera,
                    &self.highlight,
                    width,
                    height,
                )?
            }
            #[cfg(not(feature = "gpu-compute"))]
            {
                render_offscreen_rgba_headless(
                    doc_opt,
                    &self.camera,
                    &self.highlight,
                    width,
                    height,
                )?
            }
        };

        let png_bytes = encode_rgba_to_png(&pixels, width, height)?;
        Ok((pixels, png_bytes))
    }

    pub(super) fn exec_gui_capture_viewport(
        &mut self,
        args: &Value,
    ) -> Result<CallToolResult, McpError> {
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

        let (eye, _, _, _) = self.camera.basis();
        let meta = serde_json::to_string_pretty(&json!({
            "width": width,
            "height": height,
            "png_bytes": png_bytes.len(),
            "camera": {
                "eye_mm": [eye.x, eye.y, eye.z],
                "target_mm": [self.camera.target_mm.x, self.camera.target_mm.y, self.camera.target_mm.z],
                "orthographic": self.camera.projection.is_orthographic(),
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
        let Some(action) = json_str(args, "action") else {
            return Ok(CallToolResult::error(
                "gui_undo_redo requires 'action' ('undo' or 'redo')",
            ));
        };
        let before_undo = self.history.undo_len();
        let before_redo = self.history.redo_len();
        let norm = action.to_ascii_lowercase();
        let applied = match norm.as_str() {
            "undo" => {
                self.perform_undo();
                self.history.undo_len() != before_undo
            }
            "redo" => {
                self.perform_redo();
                self.history.redo_len() != before_redo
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

        CallToolResult::json(&json!({
            "action": norm,
            "applied": applied,
            "undo_len": self.history.undo_len(),
            "redo_len": self.history.redo_len(),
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

        self.backplot.tool_overrides = tool_overrides;
        self.backplot.stock_spec = stock_spec;
        self.backplot.engine = engine;
        self.backplot.resolution = resolution;
        self.backplot.backend_choice = backend_choice;
        self.open_gcode_backplot_text(source_label.clone(), file_path.clone(), gcode_text, ctx);

        if wait_for_completion {
            self.backplot
                .pending_mcp_replies
                .push(PendingBackplotMcpReply {
                    generation: self.backplot.job_generation,
                    strict,
                    engine,
                    resolution,
                    reply_tx,
                });
        } else {
            let _ = reply_tx.send(GuiMcpResponse::Tool(CallToolResult::json(&json!({
                "workspace_mode": self.workspace_mode.as_slug(),
                "backplot_file": file_path.as_ref().map(|p| p.display().to_string()).unwrap_or(source_label),
                "in_flight": self.backplot.worker_in_flight,
                "generation": self.backplot.job_generation,
            }))));
        }
        ctx.request_repaint();
    }

    pub(super) fn exec_gui_select_model(
        &mut self,
        ctx: &egui::Context,
        args: &Value,
    ) -> Result<CallToolResult, McpError> {
        let model_id = json_str(args, "model_id")
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let Some(mid) = model_id else {
            return Ok(CallToolResult::error(
                "gui_select_model requires 'model_id'",
            ));
        };
        let Some(model_idx) = self
            .project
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
        self.workspace_mode = WorkspaceMode::CamProject;
        self.selection.inspector_focus = InspectorFocus::Model { model_idx };
        if let Some(bi) = body_index {
            self.selection.selected_setup_part = Some(chip_cad::PartKey::model_body(
                self.project.models[model_idx].id.clone(),
                bi,
            ));
        } else if self.project.models[model_idx].role.is_part() {
            self.selection.selected_setup_part = Some(chip_cad::PartKey::whole_model(
                self.project.models[model_idx].id.clone(),
            ));
        }
        ctx.request_repaint();
        CallToolResult::json(&json!({
            "model_idx": model_idx,
            "model_id": self.project.models[model_idx].id,
            "body_index": body_index,
        }))
    }

    pub(super) fn exec_gui_focus_setup_part(
        &mut self,
        ctx: &egui::Context,
        args: &Value,
    ) -> Result<CallToolResult, McpError> {
        let setup_idx = if let Some(s_sel) = json_str_or_usize(args, "setup") {
            match resolve_setup_idx(&self.project, Some(&s_sel)) {
                Ok(idx) => idx,
                Err(e) => return Ok(CallToolResult::error(e)),
            }
        } else {
            self.selection.active_setup_idx
        };
        if setup_idx >= self.project.setups.len() {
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
        self.workspace_mode = WorkspaceMode::CamProject;
        self.selection.active_setup_idx = setup_idx;
        self.selection.inspector_focus = InspectorFocus::Setup { setup_idx };
        self.selection.setup_tab = SetupTab::Wcs;
        self.selection.selected_setup_part = Some(chip_cad::PartKey {
            model_id: mid.to_string(),
            body_index,
            instance_id: None,
        });
        if let Some(enable_gizmo) = args.get("enable_gizmo").and_then(Value::as_bool) {
            self.selection.part_gizmo.enabled = enable_gizmo;
        }
        self.assets
            .sync_active_setup_composed_model(&self.project, setup_idx);
        self.workers.cached_frame_geo = None;
        ctx.request_repaint();
        CallToolResult::json(&json!({
            "setup_idx": setup_idx,
            "setup_id": self.project.setups[setup_idx].id,
            "model_id": mid,
            "body_index": body_index,
            "gizmo_enabled": self.selection.part_gizmo.enabled,
        }))
    }
}
