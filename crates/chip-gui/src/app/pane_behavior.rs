use std::path::Path;

use chip_cad::{CurveKind, FaceId, PickFilter, PickTarget, SurfaceKind, group_coaxial_holes};
use chip_cam::{WcsOriginMode, apply_machinability_fix};
use chip_math::DVec3;

use crate::{
    app::{ChipCutterApp, viewport_controller::SketchAuthorInteractionInput},
    layout::{WorkspacePane, focus_workspace_pane},
    panels::{
        InspectorFocus, OperationTab, SetupTab, ViewportPickMode,
        backplot_inspector::{BackplotInspectorAction, show_backplot_inspector},
        browser::{BrowserAction, CamBrowserCtx, show_cam_browser_with_machinability},
        diagnostics::{
            BackplotDiagnosticsAction, DiagnosticsPanelAction, show_backplot_diagnostics_panel,
            show_diagnostics_panel_with_cached_machinability,
        },
        gcode_preview::{
            BackplotGCodeUiAction, GCodePanelCtx, GCodeUiAction, show_backplot_gcode_preview_ui,
        },
        keepout_inspector::{KeepOutInspectorAction, KeepOutInspectorCtx, show_keepout_inspector},
        model_inspector::{ModelInspectorCtx, show_model_inspector},
        operation_inspector::{
            OperationInspectorAction, OperationInspectorCtx, avoid_card::mark_ops_dirty_with_rest,
            show_operation_inspector_with_machinability,
        },
        project_properties::{ProjectPropertiesCtx, show_project_inspector},
        project_tool_inspector::{
            ProjectToolInspectorAction, ProjectToolInspectorCtx, show_project_tool_inspector,
        },
        setup_inspector::{
            FixtureSafetySummary, SetupInspectorCtx, SetupMultiPartCtx, show_setup_inspector,
        },
        simulation::{SimPanelCtx, SimulationUiAction},
        sketch_inspector::{SketchInspectorAction, SketchInspectorCtx, show_sketch_inspector},
    },
    viewport::{
        GuidanceHudAction, MeasureCardAction, ViewportHudAction, Wcs27PtOverlayTarget,
        draw_measure_hover_label, draw_measure_readout_card, draw_part_gizmo_drag_hud,
        draw_probed_pin_callout_overlay, draw_reach_legend_overlay,
        draw_sim_heatmap_legend_overlay, draw_view_cube_overlay, draw_viewport_bottom_hud,
        draw_viewport_guidance_hud, draw_wcs_origin_27pt_overlay,
    },
};

pub(crate) struct PaneBehavior<'a> {
    pub app: &'a mut ChipCutterApp,
}

impl egui_tiles::Behavior<WorkspacePane> for PaneBehavior<'_> {
    fn tab_title_for_pane(&mut self, pane: &WorkspacePane) -> egui::WidgetText {
        pane.title().into()
    }

    fn pane_ui(
        &mut self,
        ui: &mut egui::Ui,
        _tile_id: egui_tiles::TileId,
        pane: &mut WorkspacePane,
    ) -> egui_tiles::UiResponse {
        match *pane {
            WorkspacePane::CamBrowser => self.ui_cam_browser(ui),
            WorkspacePane::Viewport3D => self.ui_viewport_3d(ui),
            WorkspacePane::Inspector => self.ui_inspector(ui),
            WorkspacePane::SimulationTimeline => self.ui_simulation(ui),
            WorkspacePane::GCodePreview => self.ui_gcode_preview(ui),
            WorkspacePane::DiagnosticsLog => self.ui_diagnostics(ui),
        }
        egui_tiles::UiResponse::None
    }
}

impl PaneBehavior<'_> {
    fn ui_cam_browser(&mut self, ui: &mut egui::Ui) {
        let Some(tab_idx) = self.app.tab_manager.active_tab_idx else {
            return;
        };
        let ctx = ui.ctx().clone();
        let active_machine = self.app.active_machine().cloned();
        let resolved_active_setup = self.app.tab_manager.tabs[tab_idx]
            .workers
            .cached_frame_geo
            .as_ref()
            .and_then(|fg| fg.resolved_setup.as_ref())
            .and_then(|r| r.as_ref().ok())
            .cloned();
        egui::Frame::NONE.inner_margin(8.0).show(ui, |ui| {
            let eff_cad = self.app.tab_manager.tabs[tab_idx].effective_cad_arc();
            let cad_rev = eff_cad.as_ref().map_or(0, |(_, r)| *r);
            let setup_count = self.app.tab_manager.tabs[tab_idx].project().setups.len();
            let cached_setup_machinability: Vec<
                Option<std::sync::Arc<chip_cam::SetupMachinabilityReport>>,
            > = {
                let tab = &mut self.app.tab_manager.tabs[tab_idx];
                (0..setup_count)
                    .map(|s_idx| {
                        tab.ensure_setup_machinability_cached(
                            s_idx,
                            &self.app.global_tools,
                            active_machine.as_ref(),
                        )
                        .map(|(rep, _)| rep)
                    })
                    .collect()
            };
            let action = {
                let tab = &mut self.app.tab_manager.tabs[tab_idx];
                let cad_ref = tab.assets.model.as_ref().map(|m| m.doc.as_ref());
                let part_cad_arcs: std::collections::BTreeMap<
                    String,
                    std::sync::Arc<chip_cad::CadDocument>,
                > = tab
                    .assets
                    .part_cads
                    .iter()
                    .map(|(k, v)| (k.clone(), std::sync::Arc::clone(&v.doc)))
                    .collect();
                show_cam_browser_with_machinability(
                    ui,
                    CamBrowserCtx {
                        doc_session: &mut tab.doc_session,
                        global_tools: &self.app.global_tools,
                        active_machine: active_machine.as_ref(),
                        resolved_active_setup: resolved_active_setup.as_ref(),
                        toolpath_cache: &tab.toolpath_cache,
                        cad_doc: cad_ref,
                        part_cads: &part_cad_arcs,
                        cad_revision: cad_rev,
                        active_setup_idx: &mut tab.selection.active_setup_idx,
                        focus: &mut tab.selection.inspector_focus,
                        setup_tab: &mut tab.selection.setup_tab,
                        op_tab: &mut tab.selection.op_tab,
                        pick_mode: &mut tab.selection.pick_mode,
                        hidden_operation_ids: &mut tab.overlay_prefs.hidden_operation_ids,
                        editing_shared_avoid_id: &mut tab.selection.editing_shared_avoid_id,
                        selected_sketch_entity_idx: &mut tab.selection.selected_sketch_entity_idx,
                        selected_fixture_idx: &mut tab.selection.selected_fixture_idx,
                        selected_setup_part: &mut tab.selection.selected_setup_part,
                    },
                    &cached_setup_machinability,
                )
            };

            if let Some(act) = action {
                match act {
                    BrowserAction::OpenProjectProperties => {
                        let project_name = self.app.tab_manager.tabs[tab_idx]
                            .project()
                            .project_name
                            .clone();
                        self.app
                            .modals
                            .project_properties
                            .open_for_project(&project_name);
                    }
                    BrowserAction::OpenToolLibrary { select_tool_id } => {
                        self.app.open_tool_library_for_tool(select_tool_id.as_ref());
                    }
                    BrowserAction::OpenStepDialog => self.app.open_step_dialog(&ctx),
                    BrowserAction::AddPartModelDialog => self.app.open_add_model_dialog(&ctx),
                    BrowserAction::OpenMeshImportModal { browse_file } => {
                        if browse_file {
                            self.app.modals.mesh_import.open_with_file_picker();
                        } else {
                            self.app.modals.mesh_import.open = true;
                        }
                    }
                    BrowserAction::OpenVectorImportModal { browse_file } => {
                        if browse_file {
                            self.app.modals.vector_import.open_with_file_picker();
                        } else {
                            self.app.modals.vector_import.open = true;
                        }
                    }
                    BrowserAction::ReloadStepModel => self.app.reload_active_step_model(&ctx),
                    BrowserAction::ReplaceStepDialog => self.app.replace_step_dialog(&ctx),
                    BrowserAction::ReloadModelById(mid) => {
                        self.app.reload_part_model_by_id_dialog(mid, false, &ctx);
                    }
                    BrowserAction::ReplaceModelById(mid) => {
                        self.app.reload_part_model_by_id_dialog(mid, true, &ctx);
                    }
                    BrowserAction::RemoveModel(m_idx) => {
                        self.app.remove_project_model(m_idx);
                    }
                    BrowserAction::OpenSampleGallery => {
                        self.app.modals.sample_gallery.open = true;
                    }
                    BrowserAction::NewSetupXySketch => {
                        self.app.create_new_setup_xy_sketch();
                    }
                    BrowserAction::StartPickSketchHostFace => {
                        if let Some(tab) = self.app.tab_manager.active_tab_mut() {
                            tab.selection.pick_mode = ViewportPickMode::PickSketchHostFace {
                                setup_idx: tab.selection.active_setup_idx,
                            };
                        }
                    }
                    BrowserAction::LookAtSketch(sk_idx) => {
                        self.app.align_camera_to_sketch(sk_idx);
                    }
                    BrowserAction::AlignCameraToActiveSetup => {
                        self.app.align_camera_to_active_setup();
                    }
                    BrowserAction::OpenFlipJigWizard(s_idx) => {
                        self.app.modals.flip_jig_wizard.open_for_setup(s_idx);
                    }
                    BrowserAction::OpenFixturePlateWizard(s_idx) => {
                        self.app.modals.fixture_plate_wizard.open_for_setup(s_idx);
                    }
                    BrowserAction::OpenSoftJawWizard(s_idx) => {
                        self.app.modals.soft_jaw_wizard.open_for_setup(s_idx);
                    }
                    BrowserAction::GenerateSetup(s_idx) => {
                        self.app.trigger_generate_dirty(Some(s_idx), None);
                    }
                    BrowserAction::GenerateSingleOp { setup_idx, op_id } => {
                        self.app
                            .trigger_generate_dirty(Some(setup_idx), Some(&op_id));
                    }
                    BrowserAction::InvalidateFrameCache => {
                        if let Some(tab) = self.app.tab_manager.active_tab_mut() {
                            tab.workers.cached_frame_geo = None;
                        }
                    }
                    BrowserAction::Log(msg) => {
                        self.app.push_log(msg);
                    }
                }
            }
        });
    }

    fn ui_viewport_3d(&mut self, ui: &mut egui::Ui) {
        let Some(tab_idx) = self.app.tab_manager.active_tab_idx else {
            return;
        };
        let avail = ui.available_rect_before_wrap();
        let response = ui.allocate_rect(avail, egui::Sense::click_and_drag());

        let gizmo_owned = self
            .app
            .handle_part_gizmo_viewport_interaction(ui, &response, avail);
        let camera_navigating = if gizmo_owned {
            false
        } else {
            self.app.tab_manager.tabs[tab_idx]
                .camera
                .handle_viewport_input(ui, &response)
        };
        let skip_hover_pick = gizmo_owned
            || (camera_navigating
                && !response.clicked_by(egui::PointerButton::Primary)
                && !response.clicked_by(egui::PointerButton::Secondary));
        {
            let tab = &mut self.app.tab_manager.tabs[tab_idx];
            tab.highlight.preview_tab_marker_wcs = None;
            tab.highlight.sketch_preview_polys.clear();
            tab.highlight.sketch_snap_marker = None;
        }

        let pick_mode = self.app.tab_manager.tabs[tab_idx].selection.pick_mode;
        if skip_hover_pick {
            // Skip CPU hover raycasting and sketch hit-testing during active orbit, pan, or zoom
            // so camera motion stays fluid and GPU highlight buffers remain cached.
        } else if let ViewportPickMode::Measure = pick_mode {
            let ray_info = response.hover_pos().and_then(|cursor_pos| {
                let cam = &self.app.tab_manager.tabs[tab_idx].camera;
                cam.screen_ray(cursor_pos, avail)
                    .map(|ray| (ray, cam.mm_per_pixel(avail.height())))
            });
            if let Some((ray, mm_per_px)) = ray_info {
                let primary_click = response.clicked_by(egui::PointerButton::Primary);
                let right_click = response.clicked_by(egui::PointerButton::Secondary);
                self.app.handle_measure_viewport_interaction(
                    &ray,
                    mm_per_px,
                    primary_click,
                    right_click,
                );
            } else {
                let tab = &mut self.app.tab_manager.tabs[tab_idx];
                tab.selection.measure_state.hovered_snap = None;
                tab.highlight.measure_state = Some(tab.selection.measure_state.clone());
            }
        } else if let ViewportPickMode::PlaceContourTab { setup_idx, op_idx } = pick_mode {
            let ray_info = response.hover_pos().and_then(|cursor_pos| {
                let cam = &self.app.tab_manager.tabs[tab_idx].camera;
                cam.screen_ray(cursor_pos, avail)
                    .map(|ray| (ray, cam.mm_per_pixel(avail.height())))
            });
            if let Some((ray, mm_per_px)) = ray_info {
                let primary_click = response.clicked_by(egui::PointerButton::Primary);
                let right_click = response.clicked_by(egui::PointerButton::Secondary);
                self.app.handle_manual_tab_viewport_interaction(
                    setup_idx,
                    op_idx,
                    &ray,
                    mm_per_px,
                    primary_click,
                    right_click,
                );
            }
        } else if let ViewportPickMode::SketchAuthor { sketch_idx, tool } = pick_mode {
            let ray_info = response.hover_pos().and_then(|cursor_pos| {
                let cam = &self.app.tab_manager.tabs[tab_idx].camera;
                cam.screen_ray(cursor_pos, avail)
                    .map(|ray| (ray, cam.mm_per_pixel(avail.height())))
            });
            if let Some((ray, mm_per_px)) = ray_info {
                let primary_click = response.clicked_by(egui::PointerButton::Primary);
                let right_click = response.clicked_by(egui::PointerButton::Secondary);
                self.app
                    .handle_sketch_author_viewport_interaction(SketchAuthorInteractionInput {
                        sketch_idx,
                        tool,
                        ray,
                        mm_per_px,
                        primary_click,
                        right_click,
                    });
                if primary_click || right_click {
                    self.app.sync_viewport_scene_state();
                }
            }
        } else if let ViewportPickMode::PlaceFixtureClamp { setup_idx, kind } = pick_mode {
            let ray_opt = response.hover_pos().and_then(|cursor_pos| {
                self.app.tab_manager.tabs[tab_idx]
                    .camera
                    .screen_ray(cursor_pos, avail)
            });
            if let Some(ray) = ray_opt {
                let primary_click = response.clicked_by(egui::PointerButton::Primary);
                let right_click = response.clicked_by(egui::PointerButton::Secondary);
                self.app.handle_fixture_place_viewport_interaction(
                    setup_idx,
                    kind,
                    &ray,
                    primary_click,
                    right_click,
                );
                if primary_click || right_click {
                    self.app.sync_viewport_scene_state();
                }
            }
        } else if let ViewportPickMode::PickSetupLayFlatFace { setup_idx } = pick_mode {
            let ray_info = response.hover_pos().and_then(|cursor_pos| {
                let cam = &self.app.tab_manager.tabs[tab_idx].camera;
                cam.screen_ray(cursor_pos, avail)
                    .map(|ray| (ray, cam.mm_per_pixel(avail.height())))
            });
            if let Some((ray, mm_per_px)) = ray_info {
                let clicked_normal = {
                    let tab = &mut self.app.tab_manager.tabs[tab_idx];
                    if let Some(m) = &tab.assets.model {
                        let pick_ray = tab.highlight.world_ray_to_cad_model_space(&ray);
                        let hit =
                            m.picker
                                .pick(&m.doc, &pick_ray, mm_per_px, PickFilter::FacesOnly);
                        tab.highlight.hovered = hit.map(|h| h.target);
                        if response.clicked_by(egui::PointerButton::Primary) {
                            m.picker
                                .pick_surface_normal(&m.doc, &pick_ray)
                                .map(|(_, n)| n)
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                };
                if let Some(normal_cad) = clicked_normal {
                    self.app
                        .apply_setup_lay_flat_face_normal(setup_idx, normal_cad);
                }
            }
        } else if let ViewportPickMode::PickStockAlignFace { setup_idx } = pick_mode {
            let ray_info = response.hover_pos().and_then(|cursor_pos| {
                let cam = &self.app.tab_manager.tabs[tab_idx].camera;
                cam.screen_ray(cursor_pos, avail)
                    .map(|ray| (ray, cam.mm_per_pixel(avail.height())))
            });
            if let Some((ray, mm_per_px)) = ray_info {
                let clicked_normal = {
                    let tab = &mut self.app.tab_manager.tabs[tab_idx];
                    if let Some(m) = &tab.assets.model {
                        let pick_ray = tab.highlight.world_ray_to_cad_model_space(&ray);
                        let hit =
                            m.picker
                                .pick(&m.doc, &pick_ray, mm_per_px, PickFilter::FacesOnly);
                        tab.highlight.hovered = hit.map(|h| h.target);
                        if response.clicked_by(egui::PointerButton::Primary) {
                            m.picker
                                .pick_surface_normal(&m.doc, &pick_ray)
                                .map(|(_, n)| n)
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                };
                if let Some(normal_cad) = clicked_normal {
                    self.app
                        .apply_stock_align_face_normal(setup_idx, normal_cad);
                }
            }
        } else {
            let filter = self.app.effective_pick_filter();
            let picking_3d_host_face = matches!(
                pick_mode,
                ViewportPickMode::PickSketchHostFace { .. }
                    | ViewportPickMode::RebindSketchHostFace { .. }
            );
            let mut clicked_target = None;
            let mut clicked_sketch = None;
            let mut was_primary_click = false;

            let ray_info = response.hover_pos().and_then(|cursor_pos| {
                let cam = &self.app.tab_manager.tabs[tab_idx].camera;
                cam.screen_ray(cursor_pos, avail)
                    .map(|ray| (ray, cam.mm_per_pixel(avail.height())))
            });
            if let Some((ray, mm_per_px)) = ray_info {
                let sketch_hit = if picking_3d_host_face {
                    None
                } else {
                    self.app.pick_sketch_in_viewport(&ray, mm_per_px)
                };
                let tab = &mut self.app.tab_manager.tabs[tab_idx];
                tab.highlight.hovered_sketch = sketch_hit;

                if let Some(m) = &tab.assets.model {
                    let pick_ray = tab.highlight.world_ray_to_cad_model_space(&ray);
                    let hit = m.picker.pick(&m.doc, &pick_ray, mm_per_px, filter);
                    tab.highlight.hovered = hit.map(|h| h.target);
                } else {
                    tab.highlight.hovered = None;
                }
            }

            if response.clicked_by(egui::PointerButton::Primary) {
                was_primary_click = true;
                let tab = &self.app.tab_manager.tabs[tab_idx];
                clicked_sketch = tab.highlight.hovered_sketch.clone();
                clicked_target = tab.highlight.hovered.clone();
            }

            if was_primary_click {
                if let Some(sk_hit) = clicked_sketch {
                    self.app.handle_viewport_sketch_click(sk_hit);
                } else if self.app.tab_manager.tabs[tab_idx].assets.model.is_some() {
                    self.app.handle_viewport_pick_click(clicked_target);
                } else if self.app.tab_manager.tabs[tab_idx].selection.pick_mode
                    == ViewportPickMode::InspectEntity
                {
                    self.app.tab_manager.tabs[tab_idx].highlight.selected_sketch = None;
                }
                self.app.sync_viewport_scene_state();
            }
        }

        let ppp = ui.ctx().pixels_per_point();
        let width_px = ((avail.width() * ppp).round() as u32).max(2);
        let height_px = ((avail.height() * ppp).round() as u32).max(2);

        if let (Some(vp), Some(rs)) = (
            self.app.viewport_renderer.as_mut(),
            self.app.wgpu_render_state.as_ref(),
        ) {
            let tab = &self.app.tab_manager.tabs[tab_idx];
            let doc_ref = tab
                .assets
                .model
                .as_ref()
                .map(|m| (m.doc.as_ref(), m.revision));
            let tex_id = vp.render_for_egui(
                rs,
                [width_px, height_px],
                &tab.camera,
                doc_ref,
                &tab.highlight,
                tab.project().display_units,
            );
            ui.painter().image(
                tex_id,
                avail,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                egui::Color32::WHITE,
            );
        }

        if self.app.tab_manager.tabs[tab_idx]
            .overlay_prefs
            .show_27pt_dots
            && let InspectorFocus::Setup { setup_idx } =
                self.app.tab_manager.tabs[tab_idx].selection.inspector_focus
            && self.app.tab_manager.tabs[tab_idx].selection.setup_tab == SetupTab::Wcs
            && setup_idx
                == self.app.tab_manager.tabs[tab_idx]
                    .selection
                    .active_setup_idx
            && let Some(Ok(rs)) = self.app.active_resolved_setup()
        {
            let tab = &mut self.app.tab_manager.tabs[tab_idx];
            if let Some(setup) = tab.project().setups.get(setup_idx) {
                let target_and_anchor = match setup.wcs.origin {
                    WcsOriginMode::StockBoxPoint { anchor } => {
                        Some((Wcs27PtOverlayTarget::Stock(&rs.stock), anchor, true))
                    }
                    WcsOriginMode::ModelBoxPoint { anchor } => Some((
                        Wcs27PtOverlayTarget::ModelAabb(&rs.model_aabb_wcs),
                        anchor,
                        false,
                    )),
                    WcsOriginMode::SelectedCadFeature { .. }
                    | WcsOriginMode::FixtureDatumPin { .. } => None,
                };
                if let Some((target, active_anc, is_stock)) = target_and_anchor
                    && let Some(new_anchor) = draw_wcs_origin_27pt_overlay(
                        ui,
                        avail,
                        &tab.camera,
                        &tab.highlight.wcs_frame,
                        target,
                        active_anc,
                    )
                {
                    let (project, history) = tab.legacy_doc_and_history_mut();
                    history.record_before_edit(
                        format!("Set WCS Origin to {}", new_anchor.label()),
                        None,
                        project,
                    );
                    project.setups[setup_idx].wcs.origin = if is_stock {
                        WcsOriginMode::StockBoxPoint { anchor: new_anchor }
                    } else {
                        WcsOriginMode::ModelBoxPoint { anchor: new_anchor }
                    };
                }
            }
        }

        draw_view_cube_overlay(ui, avail, &mut self.app.tab_manager.tabs[tab_idx].camera);

        {
            let tab = &self.app.tab_manager.tabs[tab_idx];
            if tab.highlight.show_fixtures
                && let Some(ref datum) = tab.highlight.probed_pin_datum
            {
                draw_probed_pin_callout_overlay(
                    ui,
                    avail,
                    &tab.camera,
                    &tab.highlight.wcs_frame,
                    datum,
                    tab.project().display_units,
                );
            }

            let tok = crate::theme::ThemeTokens::from_ui(ui);
            if let Some((snap_world, badge, xy_mm)) = tab.highlight.sketch_snap_marker
                && let Some(screen_pt) = tab.camera.project_world_to_screen(snap_world, avail)
            {
                let u = tab.project().display_units;
                let lbl = format!(
                    "[{badge}] X={} Y={}",
                    u.format_length(xy_mm.x),
                    u.format_length(xy_mm.y)
                );
                ui.painter().text(
                    egui::pos2(screen_pt.x + 12.0, screen_pt.y - 12.0),
                    egui::Align2::LEFT_BOTTOM,
                    lbl,
                    egui::FontId::monospace(12.0),
                    tok.snap_badge_fg,
                );
            }
        }

        let (avoid_target_label, guidance_badge, cur_pick_mode) = {
            let tab = &self.app.tab_manager.tabs[tab_idx];
            let is_op_geom_pick = matches!(
                tab.selection.pick_mode,
                ViewportPickMode::OpPlanarFaces { .. }
                    | ViewportPickMode::OpClosedLoops { .. }
                    | ViewportPickMode::OpOpenChain { .. }
                    | ViewportPickMode::OpCylindricalHoles { .. }
            );
            let avoid_target_label: Option<String> =
                if let ViewportPickMode::PickKeepOutGeometry { region_idx } =
                    tab.selection.pick_mode
                {
                    tab.project()
                        .avoid_regions
                        .get(region_idx)
                        .map(|sr| format!("Avoid: {}", sr.name))
                } else if is_op_geom_pick {
                    if let Some(eid) = tab.selection.editing_shared_avoid_id.as_deref() {
                        tab.project()
                            .avoid_region(eid)
                            .map(|sr| format!("Avoid: {}", sr.name))
                    } else if tab.selection.geometry_pick_target
                        == crate::panels::GeometryPickTarget::AvoidKeepOut
                    {
                        Some("Avoid / Keep-Out".to_string())
                    } else {
                        None
                    }
                } else {
                    None
                };
            let guidance_badge = match tab.selection.pick_mode {
                ViewportPickMode::PickKeepOutGeometry { region_idx } => tab
                    .project()
                    .avoid_regions
                    .get(region_idx)
                    .map(|sr| format!("{} avoid", sr.selections.len())),
                ViewportPickMode::OpPlanarFaces { setup_idx, op_idx }
                | ViewportPickMode::OpClosedLoops { setup_idx, op_idx }
                | ViewportPickMode::OpOpenChain {
                    setup_idx, op_idx, ..
                }
                | ViewportPickMode::OpCylindricalHoles { setup_idx, op_idx } => {
                    if let Some(eid) = tab.selection.editing_shared_avoid_id.as_deref()
                        && let Some(sr) = tab.project().avoid_region(eid)
                    {
                        Some(format!("{} avoid", sr.selections.len()))
                    } else if tab.selection.geometry_pick_target
                        == crate::panels::GeometryPickTarget::AvoidKeepOut
                    {
                        tab.project()
                            .setups
                            .get(setup_idx)
                            .and_then(|s| s.operations.get(op_idx))
                            .map(|op| format!("{} avoid", op.avoid.selections.len()))
                    } else {
                        tab.project()
                            .setups
                            .get(setup_idx)
                            .and_then(|s| s.operations.get(op_idx))
                            .map(|op| format!("{} selected", op.selections.len()))
                    }
                }
                ViewportPickMode::PlaceContourTab { setup_idx, op_idx } => tab
                    .project()
                    .setups
                    .get(setup_idx)
                    .and_then(|s| s.operations.get(op_idx))
                    .and_then(|op| match &op.strategy {
                        Some(chip_cam::StrategyParams::Contour2D(p)) => {
                            Some(format!("{} tab(s)", p.tabs.manual_anchors.len()))
                        }
                        _ => None,
                    }),
                ViewportPickMode::SketchAuthor { .. } => {
                    if tab.selection.sketch_author_start_xy.is_some() {
                        Some("1st point set".to_string())
                    } else {
                        tab.selection
                            .sketch_snap_grid_mm
                            .map(|g| format!("Grid: {g} mm"))
                    }
                }
                ViewportPickMode::PlaceFixtureClamp { setup_idx, .. } => tab
                    .project()
                    .setups
                    .get(setup_idx)
                    .map(|s| format!("{} fixture(s)", s.fixtures.len())),
                ViewportPickMode::Measure => {
                    if tab.selection.measure_state.anchor2.is_some() {
                        Some("2 picks".to_string())
                    } else if tab.selection.measure_state.anchor1.is_some() {
                        Some("1st set - click 2nd".to_string())
                    } else {
                        Some("Ready".to_string())
                    }
                }
                _ => None,
            };
            (avoid_target_label, guidance_badge, tab.selection.pick_mode)
        };
        if let Some(g_act) = draw_viewport_guidance_hud(
            ui,
            avail,
            cur_pick_mode,
            guidance_badge.as_deref(),
            avoid_target_label.as_deref(),
        ) {
            let tab = &mut self.app.tab_manager.tabs[tab_idx];
            match g_act {
                GuidanceHudAction::Done | GuidanceHudAction::Cancel => {
                    tab.selection.sketch_author_start_xy = None;
                    tab.selection.measure_state.reset_all();
                    tab.highlight.measure_state = None;
                    tab.selection.pick_mode = ViewportPickMode::InspectEntity;
                    tab.selection.geometry_pick_target =
                        crate::panels::GeometryPickTarget::CuttingArea;
                    tab.selection.editing_shared_avoid_id = None;
                    tab.highlight.preview_tab_marker_wcs = None;
                }
                GuidanceHudAction::ResetChainStart => {
                    if let ViewportPickMode::OpOpenChain {
                        setup_idx, op_idx, ..
                    } = tab.selection.pick_mode
                    {
                        tab.selection.pick_mode = ViewportPickMode::OpOpenChain {
                            setup_idx,
                            op_idx,
                            start_edge: None,
                        };
                    }
                }
            }
        }
        {
            let tab = &self.app.tab_manager.tabs[tab_idx];
            if let Some(drag_delta) = tab.selection.part_gizmo.active_drag_delta() {
                let _ =
                    draw_part_gizmo_drag_hud(ui, avail, &drag_delta, tab.project().display_units);
            }
        }

        let (setup_lbl, focused_op_name) = {
            let tab = &self.app.tab_manager.tabs[tab_idx];
            let sim_active = tab.highlight.is_sim_active();
            let focused_active_op = match tab.selection.inspector_focus {
                InspectorFocus::Operation { setup_idx, op_idx }
                    if setup_idx == tab.selection.active_setup_idx =>
                {
                    tab.project()
                        .setups
                        .get(setup_idx)
                        .and_then(|s| s.operations.get(op_idx))
                }
                _ => None,
            };
            let (_, indexed_badge) =
                crate::app::viewport_controller::resolve_effective_viewport_rotary(
                    sim_active,
                    tab.highlight.sim_rotary_deg,
                    self.app.session.prefs.auto_rotate_indexed_op,
                    focused_active_op,
                    tab.highlight.rotary,
                );
            let setup_lbl = tab
                .project()
                .setups
                .get(tab.selection.active_setup_idx)
                .map(|s| {
                    let code = s.wcs_slot.short_code();
                    let idx_str = indexed_badge
                        .map(|(axis_letter, angle_deg)| {
                            format!(" — Indexed {axis_letter} = {angle_deg:.1}°")
                        })
                        .unwrap_or_default();
                    if s.name.contains(code) {
                        format!(
                            "{}{} · {}",
                            s.name,
                            idx_str,
                            tab.project().display_units.suffix()
                        )
                    } else {
                        format!(
                            "{}{} [{}] · {}",
                            s.name,
                            idx_str,
                            code,
                            tab.project().display_units.suffix()
                        )
                    }
                })
                .unwrap_or_else(|| "No Setup".to_string());
            (setup_lbl, focused_active_op.map(|op| op.name.clone()))
        };

        // Floating Measure hover snap label + Readout Card
        if self.app.tab_manager.tabs[tab_idx].selection.pick_mode == ViewportPickMode::Measure {
            let m_act = {
                let tab = &self.app.tab_manager.tabs[tab_idx];
                if let Some(hov) = &tab.selection.measure_state.hovered_snap {
                    draw_measure_hover_label(
                        ui,
                        avail,
                        &tab.camera,
                        &tab.highlight.wcs_frame,
                        hov,
                        tab.project().display_units,
                    );
                }
                draw_measure_readout_card(
                    ui,
                    avail,
                    &tab.selection.measure_state,
                    tab.project().display_units,
                    focused_op_name.as_deref(),
                )
            };
            if let Some(m_act) = m_act {
                match m_act {
                    MeasureCardAction::CopyText(txt) => {
                        ui.ctx().copy_text(txt.clone());
                        self.app.push_log(format!("Copied measurement: {txt}"));
                    }
                    MeasureCardAction::Clear => {
                        let tab = &mut self.app.tab_manager.tabs[tab_idx];
                        tab.selection.measure_state.clear_measurement();
                        tab.highlight.measure_state = Some(tab.selection.measure_state.clone());
                    }
                    MeasureCardAction::SetOperationBottomZ(z_wcs) => {
                        self.app.apply_measure_bottom_z_to_focused_op(z_wcs);
                        self.app.sync_viewport_scene_state();
                    }
                }
            }
        }

        // Compact Reach / Min-R Legend Pill below top-right ViewCube
        {
            let tab = &self.app.tab_manager.tabs[tab_idx];
            if tab.highlight.show_reach_heatmap {
                draw_reach_legend_overlay(
                    ui,
                    avail,
                    tab.workers.reach_result.as_deref(),
                    tab.workers.reach_in_flight_key.is_some(),
                    tab.project().display_units,
                );
            }
        }

        // Compact bottom-left Stock Heatmap Legend Pill (Error / Cutting Speed / Finish Estimate)
        if let Some(legend) = self.app.active_sim_heatmap_legend() {
            let tab = &self.app.tab_manager.tabs[tab_idx];
            let measure_card_offset = if tab.selection.pick_mode == ViewportPickMode::Measure
                && tab.selection.measure_state.result.is_some()
            {
                172.0
            } else {
                0.0
            };
            let _ = draw_sim_heatmap_legend_overlay(ui, avail, &legend, measure_card_offset);
        }

        let hud_act = {
            let tab = &mut self.app.tab_manager.tabs[tab_idx];
            draw_viewport_bottom_hud(
                ui,
                avail,
                &mut tab.camera,
                &mut tab.highlight,
                tab.selection.pick_mode,
                &setup_lbl,
            )
        };
        if let Some(hud_act) = hud_act {
            match hud_act {
                ViewportHudAction::FitToViewport => self.app.fit_scene_to_viewport(),
                ViewportHudAction::AlignToSetupTop => self.app.align_camera_to_active_setup(),
                ViewportHudAction::ToggleMeasureMode => self.app.toggle_measure_mode(),
            }
        }
    }

    fn ui_inspector(&mut self, ui: &mut egui::Ui) {
        let Some(tab_idx) = self.app.tab_manager.active_tab_idx else {
            return;
        };
        if self.app.tab_manager.tabs[tab_idx].workspace_mode
            == crate::app::WorkspaceMode::GCodeBackplot
        {
            let ctx = ui.ctx().clone();
            let mut bp_action: Option<BackplotInspectorAction> = None;
            egui::Frame::NONE.inner_margin(8.0).show(ui, |ui| {
                bp_action = show_backplot_inspector(
                    ui,
                    &mut self.app.tab_manager.tabs[tab_idx].backplot,
                    &self.app.global_tools,
                    &self.app.machines,
                );
            });
            if let Some(act) = bp_action {
                match act {
                    BackplotInspectorAction::ReVerify => {
                        self.app.trigger_backplot_reverify(&ctx);
                    }
                    BackplotInspectorAction::CancelVerify => {
                        self.app.tab_manager.tabs[tab_idx]
                            .backplot
                            .cancel_in_flight();
                    }
                    BackplotInspectorAction::LoadTargetCad(path) => {
                        match self.app.load_backplot_target_cad_file(&path) {
                            Ok(()) => self.app.trigger_backplot_reverify(&ctx),
                            Err(err) => {
                                let tab = &mut self.app.tab_manager.tabs[tab_idx];
                                tab.backplot.last_error = Some(err.clone());
                                tab.logs.push(format!("Backplot target CAD error: {err}"));
                            }
                        }
                    }
                    BackplotInspectorAction::ClearTargetCad => {
                        self.app.clear_backplot_target_cad();
                        self.app.trigger_backplot_reverify(&ctx);
                    }
                    BackplotInspectorAction::ReturnToProject => {
                        self.app.exit_gcode_backplot_mode();
                    }
                }
            }
            return;
        }
        let _ = self.app.ensure_frame_geo_cached();
        // Temporarily take `cached_frame_geo` out of the active tab so we can borrow its pre-computed
        // `ResolvedSetup` & `ExtractedSelectionSummary` alongside `&mut tab.project` with zero clones!
        let mut frame_geo = self.app.tab_manager.tabs[tab_idx]
            .workers
            .cached_frame_geo
            .take();

        let focus = self.app.tab_manager.tabs[tab_idx].selection.inspector_focus;
        egui::Frame::NONE.inner_margin(8.0).show(ui, |ui| {
            match focus {
                InspectorFocus::Setup { setup_idx } => {
                    let eff_cad = self.app.tab_manager.tabs[tab_idx].effective_cad_arc();
                    let mut open_machine_manager = false;
                    let mut open_post_inspector: Option<String> = None;
                    let mut machine_changed = false;
                    let mut switch_machine_id: Option<String> = None;
                    let mut import_fixture_requested = false;
                    let mut open_flip_jig_wizard = false;
                    let mut open_fixture_plate_wizard = false;
                    let mut open_soft_jaw_wizard = false;
                    let (setup_res, pre_model_pose, pre_stock_pose, post_model_pose, post_stock_pose) = {
                        let tab = &mut self.app.tab_manager.tabs[tab_idx];
                        let cad_ref = tab.assets.model.as_ref().map(|m| m.doc.as_ref());
                        let resolved_ref = frame_geo
                            .as_ref()
                            .and_then(|fg| fg.resolved_setup.as_ref())
                            .map(|r| r.as_ref().map_err(String::as_str));
                        let resolved_fixtures_ref: &[chip_cam::ResolvedFixtureSolid] = frame_geo
                            .as_ref()
                            .map_or(&[], |fg| fg.resolved_fixtures.as_slice());
                        let fixture_safety = {
                            let mut lifts = 0usize;
                            let mut max_z = f64::NEG_INFINITY;
                            if let Some((_, cad_rev)) = eff_cad.as_ref()
                                && let Some(setup) = tab.project().setups.get(setup_idx)
                            {
                                let hash_snap =
                                    tab.toolpath_cache.snapshot_hashes(tab.project(), *cad_rev);
                                for (o_idx, op) in setup.operations.iter().enumerate() {
                                    if op.suppressed {
                                        continue;
                                    }
                                    if let Some((_, tp)) =
                                        tab.toolpath_cache.get_for_operation_with_snapshot(
                                            &hash_snap,
                                            tab.project(),
                                            setup_idx,
                                            o_idx,
                                        )
                                        && tp.rapid_lifts_inserted > 0
                                    {
                                        lifts += tp.rapid_lifts_inserted;
                                        max_z = max_z.max(tp.max_lifted_z_wcs);
                                    }
                                }
                            }
                            let colliding_ids: std::collections::HashSet<&str> = tab
                                .sim_panel
                                .active_result
                                .as_ref()
                                .filter(|_| tab.sim_panel.active_setup_idx == setup_idx)
                                .map(|res| res.colliding_fixture_ids().collect())
                                .unwrap_or_default();
                            FixtureSafetySummary {
                                rapid_lifts_inserted: lifts,
                                max_lifted_z_wcs: if max_z.is_finite() { max_z } else { 0.0 },
                                colliding_fixture_count: colliding_ids.len(),
                            }
                        };
                        let project_dir = tab
                            .session
                            .project_file_path
                            .as_deref()
                            .and_then(std::path::Path::parent);
                        let pre_model_pose = tab
                            .project()
                            .setups
                            .get(setup_idx)
                            .map(|s| s.model_transform);
                        let pre_stock_pose = tab
                            .project()
                            .setups
                            .get(setup_idx)
                            .map(|s| s.stock_transform);
                        let part_cad_arcs: std::collections::BTreeMap<
                            String,
                            std::sync::Arc<chip_cad::CadDocument>,
                        > = tab
                            .assets
                            .part_cads
                            .iter()
                            .map(|(k, v)| (k.clone(), std::sync::Arc::clone(&v.doc)))
                            .collect();
                        let setup_res = show_setup_inspector(
                            ui,
                            SetupInspectorCtx {
                                doc_session: &mut tab.doc_session,
                                setup_idx,
                                project_dir,
                                cad_doc: cad_ref,
                                resolved: resolved_ref,
                                resolved_fixtures: resolved_fixtures_ref,
                                fixture_safety,
                                tab: &mut tab.selection.setup_tab,
                                pick_mode: &mut tab.selection.pick_mode,
                                selected_fixture_idx: &mut tab.selection.selected_fixture_idx,
                                show_fixtures: &mut tab.highlight.show_fixtures,
                                show_27pt_dots: &mut tab.overlay_prefs.show_27pt_dots,
                                show_z_planes: &mut tab.overlay_prefs.show_z_planes,
                                machines: &self.app.machines,
                                open_machine_manager: &mut open_machine_manager,
                                open_post_inspector: &mut open_post_inspector,
                                machine_changed: &mut machine_changed,
                                switch_machine_id: &mut switch_machine_id,
                                import_fixture_requested: &mut import_fixture_requested,
                                open_flip_jig_wizard: &mut open_flip_jig_wizard,
                                open_fixture_plate_wizard: &mut open_fixture_plate_wizard,
                                open_soft_jaw_wizard: &mut open_soft_jaw_wizard,
                                multi_part: Some(SetupMultiPartCtx {
                                    part_cads: &part_cad_arcs,
                                    selected_setup_part: &mut tab.selection.selected_setup_part,
                                    part_gizmo: &mut tab.selection.part_gizmo,
                                    nesting_ui: Some(&mut tab.selection.nesting_ui),
                                }),
                            },
                        );
                        let post_model_pose = tab
                            .project()
                            .setups
                            .get(setup_idx)
                            .map(|s| s.model_transform);
                        let post_stock_pose = tab
                            .project()
                            .setups
                            .get(setup_idx)
                            .map(|s| s.stock_transform);
                        (
                            setup_res,
                            pre_model_pose,
                            pre_stock_pose,
                            post_model_pose,
                            post_stock_pose,
                        )
                    };
                    if setup_res.model_transform_changed {
                        self.app.sync_loaded_model_transform();
                        frame_geo = None;
                        self.app.tab_manager.tabs[tab_idx].workers.cached_frame_geo = None;
                        self.app.sync_viewport_scene_state();
                    } else if setup_res.part_placements_changed {
                        let tab = &mut self.app.tab_manager.tabs[tab_idx];
                        tab.assets.invalidate_composed_cache();
                        tab.assets
                            .sync_active_setup_composed_model(tab.doc_session.doc(), setup_idx);
                        frame_geo = None;
                        tab.workers.cached_frame_geo = None;
                        self.app.sync_viewport_scene_state();
                    } else if post_model_pose != pre_model_pose || post_stock_pose != pre_stock_pose
                    {
                        frame_geo = None;
                        self.app.tab_manager.tabs[tab_idx].workers.cached_frame_geo = None;
                        self.app.sync_viewport_scene_state();
                    }
                    if import_fixture_requested {
                        self.app.import_fixture_model_dialog(setup_idx);
                        frame_geo = None;
                    }
                    if open_flip_jig_wizard {
                        self.app.modals.flip_jig_wizard.open_for_setup(setup_idx);
                    }
                    if open_fixture_plate_wizard {
                        self.app
                            .modals
                            .fixture_plate_wizard
                            .open_for_setup(setup_idx);
                    }
                    if open_soft_jaw_wizard {
                        self.app.modals.soft_jaw_wizard.open_for_setup(setup_idx);
                    }
                    if let Some(new_mid) = switch_machine_id {
                        self.app.request_machine_switch(new_mid, false);
                    } else if machine_changed {
                        self.app.sync_active_machine_tools();
                    }
                    if open_machine_manager {
                        let active_mid = self.app.tab_manager.tabs[tab_idx]
                            .project()
                            .effective_machine_id()
                            .to_string();
                        self.app
                            .modals
                            .machine_manager
                            .open_selecting(&self.app.machines, &active_mid);
                    }
                    if let Some(pid) = open_post_inspector {
                        self.app.open_post_profile_inspector(Some(&pid));
                    }
                    if setup_res.fit_camera_requested {
                        self.app.tab_manager.tabs[tab_idx].workers.cached_frame_geo =
                            frame_geo.take();
                        self.app.fit_scene_to_viewport();
                    }
                    if setup_res.align_camera_requested {
                        self.app.tab_manager.tabs[tab_idx].workers.cached_frame_geo =
                            frame_geo.take();
                        self.app.align_camera_to_active_setup();
                    }
                }
                InspectorFocus::Operation { setup_idx, op_idx } => {
                    let active_machine = self.app.active_machine().cloned();
                    let force_expand_machinability = self
                        .app
                        .self_test
                        .as_ref()
                        .is_some_and(|st| st.capture.expand_machinability);
                    let op_action = {
                        let tab = &mut self.app.tab_manager.tabs[tab_idx];
                        let cad_ref = tab.assets.model.as_ref().map(|m| m.doc.as_ref());
                        let resolved_opt = frame_geo
                            .as_ref()
                            .and_then(|fg| fg.resolved_setup.as_ref())
                            .and_then(|r| r.as_ref().ok());
                        let extracted_ref = frame_geo
                            .as_ref()
                            .and_then(|fg| fg.focused_extracted.as_ref())
                            .map(|r| r.as_ref().map_err(String::as_str));
                        let selected_face_normal_wcs =
                            match (&tab.highlight.selected, cad_ref, resolved_opt) {
                                (Some(chip_cad::PickTarget::Face(fid)), Some(doc), Some(rs)) => {
                                    doc.face(*fid).and_then(|f| match f.surface {
                                        chip_cad::SurfaceKind::Plane { normal, .. } => Some(
                                            rs.frame.world_to_local_dir(normal).normalize_or_zero(),
                                        ),
                                        _ => None,
                                    })
                                }
                                _ => None,
                            };
                        let sim_active = tab.highlight.is_sim_active();
                        let eff_resolved = resolved_opt.map(|rs| {
                            if setup_idx == tab.selection.active_setup_idx
                                && let Some(op) = tab
                                    .project()
                                    .setups
                                    .get(setup_idx)
                                    .and_then(|s| s.operations.get(op_idx))
                            {
                                crate::app::viewport_controller::effective_setup_for_indexed_preview(
                                    rs,
                                    self.app.session.prefs.auto_rotate_indexed_op,
                                    sim_active,
                                    op,
                                )
                            } else {
                                std::borrow::Cow::Borrowed(rs)
                            }
                        });
                        let uses_indexed_virtual_setup =
                            matches!(eff_resolved.as_ref(), Some(std::borrow::Cow::Owned(_)));
                        let cached_op_machinability = if matches!(
                            tab.selection.op_tab,
                            OperationTab::Tool | OperationTab::Passes
                        ) {
                            tab.ensure_operation_machinability_cached(
                                setup_idx,
                                op_idx,
                                &self.app.global_tools,
                                active_machine.as_ref(),
                                eff_resolved.as_deref(),
                                uses_indexed_virtual_setup,
                            )
                        } else {
                            None
                        };
                        let cad_ref = tab.assets.model.as_ref().map(|m| m.doc.as_ref());
                        let (project, history) = tab.doc_session.legacy_doc_and_history_mut();
                        show_operation_inspector_with_machinability(
                            ui,
                            OperationInspectorCtx {
                                project,
                                setup_idx,
                                op_idx,
                                global_tools: &self.app.global_tools,
                                active_machine: active_machine.as_ref(),
                                history,
                                cad_doc: cad_ref,
                                resolved_setup: eff_resolved.as_deref(),
                                surface_mesh: tab.workers.boundary_preview_cache.cached_surface(),
                                boundary_preview: tab.highlight.boundary_preview.as_deref(),
                                selected_face_normal_wcs,
                                extracted: extracted_ref,
                                tab: &mut tab.selection.op_tab,
                                pick_mode: &mut tab.selection.pick_mode,
                                pick_target: &mut tab.selection.geometry_pick_target,
                                editing_shared_avoid_id: &mut tab.selection.editing_shared_avoid_id,
                                lock_chipload: &mut tab.overlay_prefs.lock_chipload,
                                show_z_planes: &mut tab.overlay_prefs.show_z_planes,
                                show_reach_heatmap: &mut tab.highlight.show_reach_heatmap,
                                force_expand_machinability,
                                auto_rotate_indexed_op: &mut self
                                    .app
                                    .session
                                    .prefs
                                    .auto_rotate_indexed_op,
                                open_tool_manager: &mut self.app.modals.tool_library.open,
                                sim_engine: tab.sim_panel.engine,
                            },
                            cached_op_machinability.as_ref(),
                        )
                    };
                    match op_action {
                        Some(OperationInspectorAction::CreateSketch) => {
                            self.app.create_new_setup_xy_sketch();
                            frame_geo = None;
                        }
                        Some(OperationInspectorAction::OpenProjectMaterial) => {
                            self.app.tab_manager.tabs[tab_idx].selection.inspector_focus =
                                InspectorFocus::Project;
                            frame_geo = None;
                        }
                        None => {}
                    }
                }
                InspectorFocus::CadEntity => {
                    self.ui_cad_entity_inspector(ui);
                }
                InspectorFocus::Model { model_idx } => {
                    let res = {
                        let tab = &mut self.app.tab_manager.tabs[tab_idx];
                        let cad_ref = tab.assets.model.as_ref().map(|m| m.doc.as_ref());
                        let (project, history) = tab.doc_session.legacy_doc_and_history_mut();
                        show_model_inspector(
                            ui,
                            ModelInspectorCtx {
                                project,
                                model_idx,
                                history,
                                cad_doc: cad_ref,
                                lock_uniform_scale: &mut tab.overlay_prefs.lock_model_uniform_scale,
                                pick_mode: &mut tab.selection.pick_mode,
                                focus: &mut tab.selection.inspector_focus,
                            },
                        )
                    };
                    if res.role_changed {
                        self.app.reload_fixture_models_from_disk();
                        let tab = &mut self.app.tab_manager.tabs[tab_idx];
                        tab.sim_panel.cancel_in_flight();
                        tab.sim_panel.active_result = None;
                        tab.gcode_panel.invalidate_preview();
                        frame_geo = None;
                    }
                    if res.mesh_reload_requested {
                        let egui_ctx = ui.ctx().clone();
                        self.app.reload_active_mesh_unit_override(&egui_ctx);
                        frame_geo = None;
                    }
                    if res.transform_changed {
                        self.app.sync_loaded_model_transform();
                        frame_geo = None;
                    }
                    if res.open_active_setup_requested {
                        let tab = &mut self.app.tab_manager.tabs[tab_idx];
                        if !tab.project().setups.is_empty() {
                            let target_setup = tab
                                .selection
                                .active_setup_idx
                                .min(tab.project().setups.len().saturating_sub(1));
                            tab.selection.active_setup_idx = target_setup;
                            tab.selection.inspector_focus = InspectorFocus::Setup {
                                setup_idx: target_setup,
                            };
                            tab.selection.setup_tab = SetupTab::Wcs;
                            frame_geo = None;
                        }
                    }
                    if res.fit_camera_requested {
                        self.app.fit_scene_to_viewport();
                    }
                }
                InspectorFocus::Project => {
                    let pp_actions = {
                        let tab = &self.app.tab_manager.tabs[tab_idx];
                        show_project_inspector(
                            ui,
                            ProjectPropertiesCtx {
                                project: tab.project(),
                                project_file_path: tab.session.project_file_path.as_deref(),
                                machines: &self.app.machines,
                            },
                        )
                    };
                    self.app.apply_project_properties_actions(pp_actions);
                }
                InspectorFocus::KeepOutRegion { region_idx } => {
                    let eval_ctx = self.app.tab_manager.tabs[tab_idx].eval_context();
                    let act = {
                        let tab = &mut self.app.tab_manager.tabs[tab_idx];
                        let (project, history) = tab.doc_session.legacy_doc_and_history_mut();
                        show_keepout_inspector(
                            ui,
                            KeepOutInspectorCtx {
                                project,
                                region_idx,
                                active_setup_idx: tab.selection.active_setup_idx,
                                history,
                                eval_ctx: &eval_ctx,
                                pick_mode: &mut tab.selection.pick_mode,
                                editing_shared_avoid_id: &mut tab.selection.editing_shared_avoid_id,
                                focus: &mut tab.selection.inspector_focus,
                            },
                        )
                    };
                    if let Some(action) = act {
                        match action {
                            KeepOutInspectorAction::InvalidateFrameCache => {
                                frame_geo = None;
                            }
                            KeepOutInspectorAction::Log(msg) => {
                                self.app.push_log(msg);
                                frame_geo = None;
                            }
                        }
                    }
                }
                InspectorFocus::ProjectTool { tool_idx } => {
                    let act = {
                        let tab = &self.app.tab_manager.tabs[tab_idx];
                        show_project_tool_inspector(
                            ui,
                            ProjectToolInspectorCtx {
                                project: tab.project(),
                                global_tools: &self.app.global_tools,
                                tool_idx,
                            },
                        )
                    };
                    if let Some(action) = act {
                        match action {
                            ProjectToolInspectorAction::EditInToolLibrary(tid) => {
                                self.app.open_tool_library_for_tool(Some(&tid));
                            }
                            ProjectToolInspectorAction::SyncFromMachineLibrary(tid) => {
                                if let Some(gt) = self.app.global_tools.tool(&tid).cloned() {
                                    let tab = &mut self.app.tab_manager.tabs[tab_idx];
                                    let lbl = gt.summary_label();
                                    {
                                        let (project, history) = tab.legacy_doc_and_history_mut();
                                        history.record_before_edit(
                                            "Sync Tool from Machine Library",
                                            None,
                                            project,
                                        );
                                        project.sync_tool_from_global(&gt);
                                    }
                                    tab.logs
                                        .push(format!("Synced project tool from machine: {lbl}."));
                                    frame_geo = None;
                                }
                            }
                            ProjectToolInspectorAction::RemoveFromProject(tid) => {
                                let tab = &mut self.app.tab_manager.tabs[tab_idx];
                                let removed = {
                                    let (project, history) = tab.legacy_doc_and_history_mut();
                                    history.record_before_edit(
                                        "Remove Project Tool",
                                        None,
                                        project,
                                    );
                                    project.remove_tool_if_unused(&tid)
                                };
                                if removed {
                                    tab.logs.push(format!(
                                        "Removed unused tool '{}' from project.",
                                        tid.0
                                    ));
                                    tab.selection.inspector_focus =
                                        if !tab.project().tools.is_empty() {
                                            InspectorFocus::ProjectTool {
                                                tool_idx: tool_idx
                                                    .min(tab.project().tools.len() - 1),
                                            }
                                        } else {
                                            InspectorFocus::Project
                                        };
                                    frame_geo = None;
                                }
                            }
                            ProjectToolInspectorAction::FocusOperation { setup_idx, op_idx } => {
                                let tab = &mut self.app.tab_manager.tabs[tab_idx];
                                tab.selection.active_setup_idx = setup_idx;
                                tab.selection.inspector_focus =
                                    InspectorFocus::Operation { setup_idx, op_idx };
                                tab.selection.op_tab = OperationTab::Tool;
                                tab.selection.pick_mode = ViewportPickMode::InspectEntity;
                                frame_geo = None;
                            }
                        }
                    }
                }
                InspectorFocus::Sketch { sketch_idx } => {
                    let invalidated = self.ui_sketch_inspector(ui, sketch_idx);
                    if invalidated {
                        frame_geo = None;
                    }
                }
            }
        });

        if let Some(tab) = self.app.tab_manager.tabs.get_mut(tab_idx)
            && tab.workers.cached_frame_geo.is_none()
        {
            tab.workers.cached_frame_geo = frame_geo;
        }
    }

    fn ui_cad_entity_inspector(&mut self, ui: &mut egui::Ui) {
        let Some(tab_idx) = self.app.tab_manager.active_tab_idx else {
            return;
        };
        let tab = &mut self.app.tab_manager.tabs[tab_idx];
        let u = tab.project().display_units;
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.heading("B-Rep Entity Inspector");
                egui::ComboBox::from_id_salt("cad_pick_filter")
                    .selected_text(tab.selection.pick_filter.label())
                    .show_ui(ui, |ui| {
                        for f in PickFilter::ALL {
                            ui.selectable_value(&mut tab.selection.pick_filter, f, f.label())
                                .on_hover_text(format!("Restrict 3D inspection picking to {}", f.label()));
                        }
                    })
                    .response
                    .on_hover_text("Filter which B-Rep entity types are highlighted and picked in inspection mode");
            });
            ui.separator();

            if let Some(m) = &tab.assets.model
                && !m.doc.meshes.is_empty()
                && m.doc.bodies.is_empty()
            {
                for mesh in &m.doc.meshes {
                    let sz = mesh.aabb_mm.size();
                    let d = &mesh.diagnostics;
                    ui.strong(format!("{} ({})", mesh.name, mesh.format.label()));
                    ui.add_space(4.0);
                    egui::Grid::new(format!("mesh_props_grid_{}", mesh.id.0))
                        .num_columns(2)
                        .spacing([12.0, 4.0])
                        .show(ui, |ui| {
                            ui.label("Applied Unit:");
                            ui.monospace(mesh.applied_unit.label());
                            ui.end_row();
                            ui.label("Dimensions:");
                            ui.monospace(format!(
                                "{} × {} × {}",
                                u.format_length(sz.x),
                                u.format_length(sz.y),
                                u.format_length(sz.z)
                            ));
                            ui.end_row();
                            ui.label("Triangles:");
                            ui.monospace(format!(
                                "{} ({} degenerate removed)",
                                d.valid_triangle_count, d.degenerate_triangles_removed
                            ));
                            ui.end_row();
                            ui.label("Welded Vertices:");
                            ui.monospace(format!("{}", d.welded_vertex_count));
                            ui.end_row();
                            ui.label("Manifold Check:");
                            ui.monospace(if d.is_watertight {
                                "Watertight (0 open, 0 non-manifold)".to_string()
                            } else {
                                format!(
                                    "{} open, {} non-manifold edges",
                                    d.open_boundary_edges, d.non_manifold_edges
                                )
                            });
                            ui.end_row();
                            ui.label("Signed Volume:");
                            ui.monospace(format!("{:.2} cm³", d.signed_volume_mm3 / 1000.0));
                            ui.end_row();
                        });
                }

                if m.doc.faces.is_empty() && m.doc.edges.is_empty() {
                    return;
                }

                let mut planar_faces = 0usize;
                let mut horiz_planar = 0usize;
                let mut vert_planar = 0usize;
                let mut hole_face_ids: Vec<FaceId> = Vec::new();
                let mut ext_cyl_dias: Vec<f64> = Vec::new();
                for face in &m.doc.faces {
                    match face.surface {
                        SurfaceKind::Plane { normal, .. } => {
                            planar_faces += 1;
                            if normal.z.abs() >= 0.99 {
                                horiz_planar += 1;
                            } else if normal.z.abs() <= 0.01 {
                                vert_planar += 1;
                            }
                        }
                        SurfaceKind::Cylinder {
                            is_internal: true, ..
                        } => hole_face_ids.push(face.id),
                        SurfaceKind::Cylinder {
                            radius_mm,
                            is_internal: false,
                            ..
                        } => ext_cyl_dias.push(radius_mm * 2.0),
                        _ => {}
                    }
                }
                let logical_holes = group_coaxial_holes(&m.doc, &hole_face_ids, DVec3::Z);
                let mut hole_dias: Vec<f64> =
                    logical_holes.iter().map(|h| h.radius_mm * 2.0).collect();
                hole_dias.sort_by(|a, b| a.total_cmp(b));
                ext_cyl_dias.sort_by(|a, b| a.total_cmp(b));
                let line_edges = m
                    .doc
                    .edges
                    .iter()
                    .filter(|e| matches!(e.curve, CurveKind::Line { .. }))
                    .count();
                let arc_edges = m
                    .doc
                    .edges
                    .iter()
                    .filter(|e| matches!(e.curve, CurveKind::CircleArc { .. }))
                    .count();

                ui.add_space(6.0);
                ui.strong("Extracted 2.5D Features");
                ui.add_space(2.0);
                egui::Grid::new("mesh_extracted_features_grid")
                    .num_columns(2)
                    .spacing([12.0, 4.0])
                    .show(ui, |ui| {
                        ui.label("Planar Faces:");
                        ui.monospace(format!(
                            "{planar_faces} ({horiz_planar} horiz, {vert_planar} vert)"
                        ));
                        ui.end_row();

                        ui.label("Internal Holes:");
                        let hole_text = if hole_dias.is_empty() {
                            "0".to_string()
                        } else {
                            let list = hole_dias
                                .iter()
                                .take(4)
                                .map(|d| u.format_length(*d))
                                .collect::<Vec<_>>()
                                .join(", ");
                            let suffix = if hole_dias.len() > 4 { ", ..." } else { "" };
                            format!("{} (D: {list}{suffix})", hole_dias.len())
                        };
                        ui.monospace(hole_text);
                        ui.end_row();

                        ui.label("External Bosses:");
                        let boss_text = if ext_cyl_dias.is_empty() {
                            "0".to_string()
                        } else {
                            let list = ext_cyl_dias
                                .iter()
                                .take(4)
                                .map(|d| u.format_length(*d))
                                .collect::<Vec<_>>()
                                .join(", ");
                            let suffix = if ext_cyl_dias.len() > 4 { ", ..." } else { "" };
                            format!("{} (D: {list}{suffix})", ext_cyl_dias.len())
                        };
                        ui.monospace(boss_text);
                        ui.end_row();

                        ui.label("Selectable Edges:");
                        ui.monospace(format!(
                            "{} ({line_edges} lines, {arc_edges} arcs)",
                            m.doc.edges.len()
                        ));
                        ui.end_row();
                    });
                ui.add_space(6.0);
                ui.separator();
            }

            match (&tab.assets.model, &tab.highlight.selected) {
                (Some(m), Some(PickTarget::Face(fid))) => {
                    if let Some(face) = m.doc.face(*fid) {
                        ui.strong(format!("Face #{} — {}", fid.0, face.surface.short_label()));
                        ui.add_space(4.0);
                        egui::Grid::new("face_props_grid")
                            .num_columns(2)
                            .spacing([12.0, 4.0])
                            .show(ui, |ui| {
                                match face.surface {
                                    SurfaceKind::Plane { origin_mm, normal } => {
                                        ui.label("Normal:");
                                        ui.monospace(format!(
                                            "({:+.4}, {:+.4}, {:+.4})",
                                            normal.x, normal.y, normal.z
                                        ));
                                        ui.end_row();
                                        ui.label("World Z:");
                                        ui.monospace(u.format_length(origin_mm.z));
                                        ui.end_row();
                                    }
                                    SurfaceKind::Cylinder {
                                        axis_origin_mm,
                                        axis_dir,
                                        radius_mm,
                                        is_internal,
                                    } => {
                                        ui.label(if is_internal {
                                            "Hole Diameter (Ø):"
                                        } else {
                                            "Cylinder Diameter (Ø):"
                                        });
                                        ui.monospace(u.format_length(radius_mm * 2.0));
                                        ui.end_row();
                                        ui.label("Center XY:");
                                        ui.monospace(format!(
                                            "({}, {})",
                                            u.format_length(axis_origin_mm.x),
                                            u.format_length(axis_origin_mm.y)
                                        ));
                                        ui.end_row();
                                        ui.label("Axis:");
                                        ui.monospace(format!(
                                            "({:+.3}, {:+.3}, {:+.3})",
                                            axis_dir.x, axis_dir.y, axis_dir.z
                                        ));
                                        ui.end_row();
                                    }
                                    _ => {}
                                }
                                ui.label("Surface Area:");
                                ui.monospace(format!(
                                    "{:.2} {}²",
                                    u.area_from_mm2(face.area_mm2),
                                    u.suffix()
                                ));
                                ui.end_row();
                            });
                    }
                }
                (Some(m), Some(PickTarget::Edge(eid))) => {
                    if let Some(edge) = m.doc.edge(*eid) {
                        ui.strong(format!("Edge #{} — {}", eid.0, edge.curve.short_label()));
                        ui.label(format!("Length: {}", u.format_length(edge.length_mm)));
                        if let CurveKind::CircleArc { radius_mm, .. } = edge.curve {
                            ui.label(format!(
                                "Arc R {} / Ø {}",
                                u.format_length(radius_mm),
                                u.format_length(radius_mm * 2.0)
                            ));
                        }
                    }
                }
                (Some(m), Some(PickTarget::Loop { loop_id, edges, .. })) => {
                    ui.strong(format!(
                        "Edge Loop #{} ({} chained edges)",
                        loop_id.0,
                        edges.len()
                    ));
                    if let Some(lp) = m.doc.brep_loop(*loop_id) {
                        ui.label(format!(
                            "Perimeter: {}",
                            u.format_length(lp.signature.characteristic_measure)
                        ));
                    }
                }
                _ => {
                    ui.weak(
                        "Click any B-Rep face, edge, loop, or cylindrical bore in the 3D viewport.",
                    );
                }
            }

            ui.add_space(14.0);
            ui.heading("Parametric Expression Scratchpad");
            ui.separator();

            let mut ctx = tab.eval_context();
            ui.label("Tool Diameter (`tool_d`):");
            if tab.workbench.wb_tool_dia.show(ui, "wb_tool_dia", &ctx) {
                tab.refresh_dependent_expressions();
                ctx = tab.eval_context();
            }
            ui.add_space(4.0);
            ui.label("Stepover (`ae`):");
            let _ = tab.workbench.wb_stepover.show(ui, "wb_stepover", &ctx);
            ui.add_space(4.0);
            ui.label("Clearance Height (`Z`):");
            let _ = tab.workbench.wb_clearance_z.show(ui, "wb_clearance_z", &ctx);
        });
    }

    fn ui_sketch_inspector(&mut self, ui: &mut egui::Ui, sketch_idx: usize) -> bool {
        let Some(tab_idx) = self.app.tab_manager.active_tab_idx else {
            return false;
        };
        let eval_ctx = self.app.tab_manager.tabs[tab_idx].eval_context();
        let has_cad_model = self.app.tab_manager.tabs[tab_idx].assets.model.is_some();
        let proj_path = self.app.tab_manager.tabs[tab_idx].virtual_project_file_path();
        let act = {
            let tab = &mut self.app.tab_manager.tabs[tab_idx];
            let (project, history) = tab.doc_session.legacy_doc_and_history_mut();
            show_sketch_inspector(
                ui,
                SketchInspectorCtx {
                    project,
                    sketch_idx,
                    active_setup_idx: tab.selection.active_setup_idx,
                    selected_entity_idx: &mut tab.selection.selected_sketch_entity_idx,
                    snap_grid_mm: &mut tab.selection.sketch_snap_grid_mm,
                    author_start_xy: &mut tab.selection.sketch_author_start_xy,
                    history,
                    pick_mode: &mut tab.selection.pick_mode,
                    eval_ctx: &eval_ctx,
                    has_cad_model,
                    project_file: proj_path.as_deref(),
                },
            )
        };
        let mut invalidated = false;
        if let Some(action) = act {
            match action {
                SketchInspectorAction::LookAtSketch(idx) => {
                    self.app.tab_manager.tabs[tab_idx].workers.cached_frame_geo = None;
                    invalidated = true;
                    self.app.align_camera_to_sketch(idx);
                }
                SketchInspectorAction::InvalidateFrameCache => {
                    self.app.tab_manager.tabs[tab_idx].workers.cached_frame_geo = None;
                    invalidated = true;
                }
                SketchInspectorAction::FocusOperation { setup_idx, op_idx } => {
                    let tab = &mut self.app.tab_manager.tabs[tab_idx];
                    tab.workers.cached_frame_geo = None;
                    invalidated = true;
                    tab.selection.inspector_focus = InspectorFocus::Operation { setup_idx, op_idx };
                    tab.selection.op_tab = OperationTab::Geometry;
                }
            }
        }
        invalidated
    }

    fn ui_simulation(&mut self, ui: &mut egui::Ui) {
        let Some(tab_idx) = self.app.tab_manager.active_tab_idx else {
            return;
        };
        if self.app.tab_manager.tabs[tab_idx].workspace_mode
            == crate::app::WorkspaceMode::GCodeBackplot
        {
            egui::Frame::NONE.inner_margin(6.0).show(ui, |ui| {
                let bp = &mut self.app.tab_manager.tabs[tab_idx].backplot;
                let total_sec = bp
                    .sim_panel
                    .active_result
                    .as_ref()
                    .map_or(0.0, |r| r.timeline.total_time_sec);
                ui.horizontal_wrapped(|ui| {
                    let play_lbl = if bp.sim_panel.is_playing {
                        "Pause"
                    } else {
                        "Play"
                    };
                    if ui
                        .add_enabled(
                            bp.sim_panel.active_result.is_some(),
                            egui::Button::new(play_lbl),
                        )
                        .clicked()
                    {
                        bp.sim_panel.is_playing = !bp.sim_panel.is_playing;
                        if bp.sim_panel.is_playing
                            && bp.sim_panel.current_time_sec >= total_sec - 1e-4
                        {
                            bp.sim_panel.current_time_sec = 0.0;
                        }
                    }
                    if ui
                        .add_enabled(
                            bp.sim_panel.active_result.is_some(),
                            egui::Button::new("Start"),
                        )
                        .clicked()
                    {
                        bp.sim_panel.jump_to_time(0.0);
                        bp.sync_active_line_from_scrubber();
                    }
                    if ui
                        .add_enabled(
                            bp.sim_panel.active_result.is_some(),
                            egui::Button::new("Final"),
                        )
                        .clicked()
                    {
                        bp.sim_panel.jump_to_time(total_sec);
                        bp.sync_active_line_from_scrubber();
                    }
                    ui.checkbox(&mut bp.sim_panel.show_machined_stock, "Stock");
                    ui.checkbox(&mut bp.sim_panel.show_cutter_assembly, "Cutter");
                    if let Some(ln) = bp.active_line {
                        ui.monospace(format!("Line {ln}"));
                    }
                    ui.monospace(format!(
                        "{:.1}s / {:.1}s",
                        bp.sim_panel.current_time_sec, total_sec
                    ));
                });
                if total_sec > 1e-6 {
                    let resp = ui.add(
                        egui::Slider::new(&mut bp.sim_panel.current_time_sec, 0.0..=total_sec)
                            .show_value(false),
                    );
                    if resp.changed() {
                        bp.sim_panel.is_playing = false;
                        bp.sync_active_line_from_scrubber();
                    }
                } else if bp.worker_in_flight {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Simulating external G-code...");
                    });
                } else {
                    ui.weak("No simulated motion spans in this G-code program.");
                }
            });
            return;
        }
        let mut pending_action: Option<SimulationUiAction> = None;
        egui::Frame::NONE.inner_margin(6.0).show(ui, |ui| {
            let eff_cad = self.app.tab_manager.tabs[tab_idx].effective_cad_arc();
            let cad_doc = eff_cad.as_ref().map(|(d, _)| d);
            let cad_rev = eff_cad.as_ref().map_or(0, |(_, r)| *r);
            let tab = &mut self.app.tab_manager.tabs[tab_idx];
            let proj_dir = tab
                .session
                .project_file_path
                .as_deref()
                .and_then(Path::parent)
                .or(tab.session.bundle_extract_dir.as_deref());
            pending_action = tab.sim_panel.show_ui(
                ui,
                SimPanelCtx {
                    project: tab.doc_session.doc(),
                    setup_idx: tab.selection.active_setup_idx,
                    cad_doc,
                    cad_revision: cad_rev,
                    cache: &tab.toolpath_cache,
                    project_dir: proj_dir,
                    preloaded_fixture_models: Some(&tab.assets.fixture_models),
                    logs: &mut tab.logs,
                },
            );
        });
        if let Some(act) = pending_action {
            match act {
                SimulationUiAction::FocusDiagnosticsTab => {
                    focus_workspace_pane(&mut self.app.tree, WorkspacePane::DiagnosticsLog);
                }
                SimulationUiAction::CenterCameraWcs(pt_wcs) => {
                    if let Some(Ok(rs)) = self.app.active_resolved_setup() {
                        self.app.tab_manager.tabs[tab_idx].camera.target_mm =
                            rs.frame.local_to_world_point(pt_wcs);
                    }
                }
                SimulationUiAction::OpenSimulationSettings => {
                    self.app
                        .modals
                        .settings
                        .open_section(crate::panels::settings::SettingsSection::Simulation);
                }
            }
        }
    }

    fn ui_gcode_preview(&mut self, ui: &mut egui::Ui) {
        let Some(tab_idx) = self.app.tab_manager.active_tab_idx else {
            return;
        };
        if self.app.tab_manager.tabs[tab_idx].workspace_mode
            == crate::app::WorkspaceMode::GCodeBackplot
        {
            let mut bp_act: Option<BackplotGCodeUiAction> = None;
            egui::Frame::NONE.inner_margin(6.0).show(ui, |ui| {
                bp_act = show_backplot_gcode_preview_ui(
                    ui,
                    &mut self.app.tab_manager.tabs[tab_idx].backplot,
                );
            });
            if let Some(BackplotGCodeUiAction::SelectLine(ln)) = bp_act {
                self.app.jump_to_backplot_line(ln);
            }
            return;
        }
        let ctx = ui.ctx().clone();
        let mut pending_action: Option<GCodeUiAction> = None;
        egui::Frame::NONE.inner_margin(6.0).show(ui, |ui| {
            let eff_cad = self.app.tab_manager.tabs[tab_idx].effective_cad_arc();
            let cad_doc = eff_cad.as_ref().map(|(d, _)| d);
            let cad_rev = eff_cad.as_ref().map_or(0, |(_, r)| *r);
            let virtual_proj_path = self.app.tab_manager.tabs[tab_idx].virtual_project_file_path();
            let tab = &mut self.app.tab_manager.tabs[tab_idx];
            let (project, history) = tab.doc_session.legacy_doc_and_history_mut();
            pending_action = tab.gcode_panel.show_ui(
                ui,
                GCodePanelCtx {
                    project,
                    history,
                    setup_idx: tab.selection.active_setup_idx,
                    cad_doc,
                    cad_revision: cad_rev,
                    cache: &tab.toolpath_cache,
                    project_file_path: virtual_proj_path.as_deref(),
                    sim_state: &tab.sim_panel,
                    logs: &mut tab.logs,
                },
            );
        });
        if let Some(act) = pending_action {
            match act {
                GCodeUiAction::RunSimulationFirst => {
                    focus_workspace_pane(&mut self.app.tree, WorkspacePane::SimulationTimeline);
                    self.app.trigger_active_setup_simulation(&ctx);
                }
                GCodeUiAction::JumpToCrash(diag) => {
                    self.app.jump_to_sim_diagnostic(&diag);
                }
                GCodeUiAction::OpenPostProfileInspector(post_id) => {
                    self.app.open_post_profile_inspector(Some(&post_id));
                }
            }
        }
    }

    fn ui_diagnostics(&mut self, ui: &mut egui::Ui) {
        let Some(tab_idx) = self.app.tab_manager.active_tab_idx else {
            return;
        };
        if self.app.tab_manager.tabs[tab_idx].workspace_mode
            == crate::app::WorkspaceMode::GCodeBackplot
        {
            let mut bp_act: Option<BackplotDiagnosticsAction> = None;
            egui::Frame::NONE.inner_margin(6.0).show(ui, |ui| {
                let tab = &self.app.tab_manager.tabs[tab_idx];
                bp_act = show_backplot_diagnostics_panel(ui, &tab.backplot, &tab.logs);
            });
            if let Some(act) = bp_act {
                match act {
                    BackplotDiagnosticsAction::JumpToSimDiagnostic(diag) => {
                        self.app.jump_to_backplot_diagnostic(&diag);
                    }
                    BackplotDiagnosticsAction::JumpToGCodeLine(ln) => {
                        self.app.jump_to_backplot_line(ln);
                        focus_workspace_pane(&mut self.app.tree, WorkspacePane::GCodePreview);
                    }
                }
            }
            return;
        }
        let mut diag_action: Option<DiagnosticsPanelAction> = None;
        let active_machine = self.app.active_machine().cloned();
        egui::Frame::NONE.inner_margin(6.0).show(ui, |ui| {
            let active_setup_idx = self.app.tab_manager.tabs[tab_idx]
                .selection
                .active_setup_idx;
            let cached_mach = self.app.tab_manager.tabs[tab_idx].ensure_setup_machinability_cached(
                active_setup_idx,
                &self.app.global_tools,
                active_machine.as_ref(),
            );
            let tab = &self.app.tab_manager.tabs[tab_idx];
            let loaded_cad = tab.assets.model.as_ref().map(|m| m.doc.as_ref());
            let cad_rev = tab.effective_cad_arc().map_or(0, |(_, r)| r);
            diag_action = show_diagnostics_panel_with_cached_machinability(
                ui,
                tab.project(),
                tab.selection.active_setup_idx,
                &self.app.global_tools,
                &tab.toolpath_cache,
                cad_rev,
                tab.sim_panel.active_result.as_deref(),
                active_machine.as_ref(),
                loaded_cad,
                &tab.logs,
                cached_mach
                    .as_ref()
                    .map(|(rep, warn)| (rep.as_ref(), warn.as_slice())),
            );
        });
        if let Some(action) = diag_action {
            match action {
                DiagnosticsPanelAction::JumpToSimDiagnostic(diag) => {
                    self.app.jump_to_sim_diagnostic(&diag);
                }
                DiagnosticsPanelAction::FocusOperation { setup_idx, op_idx } => {
                    let tab = &mut self.app.tab_manager.tabs[tab_idx];
                    tab.selection.active_setup_idx = setup_idx;
                    tab.selection.inspector_focus = InspectorFocus::Operation { setup_idx, op_idx };
                    tab.selection.op_tab = OperationTab::Tool;
                    tab.selection.pick_mode = ViewportPickMode::InspectEntity;
                    tab.workers.cached_frame_geo = None;
                }
                DiagnosticsPanelAction::ApplyMachinabilityFix {
                    setup_idx,
                    op_idx,
                    fix,
                } => {
                    let tab = &mut self.app.tab_manager.tabs[tab_idx];
                    if let Some(setup) = tab.project().setups.get(setup_idx)
                        && op_idx < setup.operations.len()
                    {
                        let op_name = setup.operations[op_idx].name.clone();
                        let fix_desc = fix.label();
                        let pre_doc = tab.project().clone();
                        let applied = {
                            let (project, history) = tab.legacy_doc_and_history_mut();
                            if apply_machinability_fix(
                                &mut project.setups[setup_idx].operations[op_idx],
                                &fix,
                            ) {
                                history.record_before_edit(
                                    "Apply Safe Machinability Fix",
                                    None,
                                    &pre_doc,
                                );
                                mark_ops_dirty_with_rest(&mut project.setups[setup_idx], &[op_idx]);
                                true
                            } else {
                                false
                            }
                        };
                        if applied {
                            tab.logs
                                .push(format!("Applied safe fix to '{op_name}': {fix_desc}."));
                            tab.workers.cached_frame_geo = None;
                        }
                    }
                }
            }
        }
    }
}
