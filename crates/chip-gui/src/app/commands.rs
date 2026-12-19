use std::path::Path;

use chip_cam::{Operation, OperationKind, Setup, WorkOffsetSlot};
use chip_math::DisplayUnit;

use crate::{
    app::ChipCutterApp,
    layout::{WorkspacePane, create_default_workspace_tree, focus_workspace_pane},
    panels::{
        InspectorFocus, OperationTab, ViewportPickMode,
        browser::{
            create_default_operation_in_setup, default_pick_mode_for_op, delete_operation_in_setup,
            duplicate_operation_in_setup, move_operation_to_slot,
        },
        command_palette::CommandId,
        simulation::SimStockDisplayMode,
    },
};

impl ChipCutterApp {
    pub(crate) fn duplicate_focused_operation(&mut self) {
        let Some(tab) = self.tab_manager.active_tab_mut() else {
            return;
        };
        if let InspectorFocus::Operation { setup_idx, op_idx } = tab.selection.inspector_focus
            && setup_idx < tab.project.setups.len()
            && op_idx < tab.project.setups[setup_idx].operations.len()
        {
            tab.history
                .record_before_edit("Duplicate Operation", None, &tab.project);
            if let Some(new_idx) =
                duplicate_operation_in_setup(&mut tab.project.setups[setup_idx], op_idx)
            {
                tab.selection.inspector_focus = InspectorFocus::Operation {
                    setup_idx,
                    op_idx: new_idx,
                };
            }
        }
    }

    pub(crate) fn move_focused_operation(&mut self, delta: isize) {
        let Some(tab) = self.tab_manager.active_tab_mut() else {
            return;
        };
        if let InspectorFocus::Operation { setup_idx, op_idx } = tab.selection.inspector_focus
            && setup_idx < tab.project.setups.len()
        {
            let len = tab.project.setups[setup_idx].operations.len();
            let slot_opt = if delta < 0 && op_idx > 0 {
                Some(op_idx - 1)
            } else if delta > 0 && op_idx + 1 < len {
                Some(op_idx + 2)
            } else {
                None
            };
            if let Some(slot) = slot_opt {
                tab.history
                    .record_before_edit("Reorder Operation", None, &tab.project);
                if let Some(dst_idx) =
                    move_operation_to_slot(&mut tab.project.setups[setup_idx], op_idx, slot)
                {
                    tab.selection.inspector_focus = InspectorFocus::Operation {
                        setup_idx,
                        op_idx: dst_idx,
                    };
                }
            }
        }
    }

    pub(crate) fn delete_focused_item(&mut self) {
        let Some(tab) = self.tab_manager.active_tab_mut() else {
            return;
        };
        match tab.selection.inspector_focus {
            InspectorFocus::Operation { setup_idx, op_idx }
                if setup_idx < tab.project.setups.len()
                    && op_idx < tab.project.setups[setup_idx].operations.len() =>
            {
                tab.history
                    .record_before_edit("Delete Operation", None, &tab.project);
                if delete_operation_in_setup(&mut tab.project.setups[setup_idx], op_idx) {
                    let rem = tab.project.setups[setup_idx].operations.len();
                    tab.selection.inspector_focus = if rem > 0 {
                        InspectorFocus::Operation {
                            setup_idx,
                            op_idx: op_idx.min(rem - 1),
                        }
                    } else {
                        InspectorFocus::Setup { setup_idx }
                    };
                    tab.selection.pick_mode = ViewportPickMode::InspectEntity;
                }
            }
            InspectorFocus::Sketch { sketch_idx } if sketch_idx < tab.project.sketches.len() => {
                if let Some(e_idx) = tab.selection.selected_sketch_entity_idx
                    && e_idx < tab.project.sketches[sketch_idx].entities.len()
                {
                    tab.history
                        .record_before_edit("Delete Sketch Entity", None, &tab.project);
                    let eval_ctx = tab.eval_context();
                    let project_dir = tab.active_project_dir().map(Path::to_path_buf);
                    let font_map = tab.project.load_custom_fonts(project_dir.as_deref());
                    let fonts_opt = (!font_map.is_empty()).then_some(&font_map);
                    let sk = &mut tab.project.sketches[sketch_idx];
                    sk.entities.remove(e_idx);
                    sk.reevaluate(&eval_ctx);
                    sk.rebuild_regions(fonts_opt);
                    let rem = sk.entities.len();
                    tab.selection.selected_sketch_entity_idx = if rem > 0 {
                        Some(e_idx.min(rem - 1))
                    } else {
                        None
                    };
                    tab.workers.cached_frame_geo = None;
                }
            }
            _ => {}
        }
    }

    pub(crate) fn create_new_adaptive_operation(&mut self) {
        let preferred_tools: Vec<chip_tools::Tool> = self
            .global_tool_catalog
            .preferred_tools()
            .into_iter()
            .chain(self.global_tool_catalog.other_tools())
            .cloned()
            .collect();
        let Some(tab) = self.tab_manager.active_tab_mut() else {
            return;
        };
        if tab.selection.active_setup_idx >= tab.project.setups.len() {
            return;
        }
        tab.history
            .record_before_edit("Add 2D Adaptive Clearing", None, &tab.project);
        let s_idx = tab.selection.active_setup_idx;
        let n = tab.project.setups[s_idx].operations.len() + 1;
        let mut op = Operation::new_adaptive_2d(
            format!("op_{s_idx}_{n}_adaptive"),
            format!("2D Adaptive {n}"),
        );
        if let Some(t) = tab
            .project
            .tools
            .iter()
            .chain(preferred_tools.iter())
            .find(|t| OperationKind::Pocket2D.is_compatible_with_tool(t))
            .cloned()
        {
            let material = tab.project.effective_workpiece_material();
            tab.project.ensure_tool_embedded(&t);
            op.preset_id = match chip_tools::match_best_preset_with_quality(&t, &material) {
                Some(res)
                    if matches!(
                        res.quality,
                        chip_tools::PresetMatchQuality::Exact
                            | chip_tools::PresetMatchQuality::FamilyFallback
                    ) =>
                {
                    Some(res.preset.id.clone())
                }
                _ => Some(chip_tools::AUTO_MATERIAL_PRESET_ID.to_string()),
            };
            op.tool_id = Some(t.id);
        }
        tab.project.setups[s_idx].operations.push(op);
        let o_idx = tab.project.setups[s_idx].operations.len() - 1;
        tab.selection.inspector_focus = InspectorFocus::Operation {
            setup_idx: s_idx,
            op_idx: o_idx,
        };
        tab.selection.op_tab = OperationTab::Geometry;
        tab.selection.pick_mode =
            default_pick_mode_for_op(s_idx, o_idx, OperationKind::Pocket2D, tab.selection.op_tab);
    }

    pub(crate) fn add_standard_operation(&mut self, kind: OperationKind) {
        let ordered_tools = self.global_tools_preferred_first();
        let Some(tab) = self.tab_manager.active_tab_mut() else {
            return;
        };
        if tab.selection.active_setup_idx >= tab.project.setups.len() {
            return;
        }
        tab.history
            .record_before_edit(format!("Add {}", kind.label()), None, &tab.project);
        let s_idx = tab.selection.active_setup_idx;
        if let Some(o_idx) =
            create_default_operation_in_setup(&mut tab.project, &ordered_tools, s_idx, kind)
        {
            tab.selection.inspector_focus = InspectorFocus::Operation {
                setup_idx: s_idx,
                op_idx: o_idx,
            };
            tab.selection.op_tab = if kind == OperationKind::Facing || kind.is_3d_surface() {
                OperationTab::Passes
            } else {
                OperationTab::Geometry
            };
            tab.selection.pick_mode =
                default_pick_mode_for_op(s_idx, o_idx, kind, tab.selection.op_tab);
        }
    }

    pub(crate) fn execute_palette_command(&mut self, cmd: CommandId, ctx: &egui::Context) {
        if let Some(sample_id) = cmd.as_sample() {
            self.load_sample_project(sample_id, ctx);
            return;
        }
        match cmd {
            CommandId::NewProject | CommandId::NewTab => {
                self.open_new_blank_tab("Untitled Job");
            }
            CommandId::CloseTab => {
                if let Some(id) = self.tab_manager.active_tab_id() {
                    self.request_close_tab(id);
                }
            }
            CommandId::CloseAllTabs => {
                self.request_close_all_tabs();
            }
            CommandId::OpenProject => self.open_project_dialog(ctx),
            CommandId::SaveProject => {
                if !self.tab_manager.is_welcome_view() {
                    let _ = self.save_project_dialog();
                }
            }
            CommandId::OpenProjectProperties => {
                if let Some(tab) = self.tab_manager.active_tab() {
                    self.modals
                        .project_properties
                        .open_for_project(&tab.project.project_name);
                }
            }
            CommandId::ExportChipzBundle => {
                if !self.tab_manager.is_welcome_view() {
                    self.export_chipz_dialog();
                }
            }
            CommandId::ImportStepModel => self.open_step_dialog(ctx),
            CommandId::AddPartModel => {
                if !self.tab_manager.is_welcome_view() {
                    self.open_add_model_dialog(ctx);
                }
            }
            CommandId::ImportMesh3D => self.modals.mesh_import.open_with_file_picker(),
            CommandId::ReloadStepModel => {
                if !self.tab_manager.is_welcome_view() {
                    self.reload_active_step_model(ctx);
                }
            }
            CommandId::ImportVector2D => self.modals.vector_import.open_with_file_picker(),
            CommandId::OpenSampleGallery => self.modals.sample_gallery.open = true,
            CommandId::NewSetup => {
                if let Some(tab) = self.tab_manager.active_tab_mut() {
                    tab.history
                        .record_before_edit("Add Setup", None, &tab.project);
                    let n = tab.project.setups.len() + 1;
                    tab.project.setups.push(Setup::new(
                        format!("setup_{n}"),
                        format!("Setup {n} - Op {n}"),
                        WorkOffsetSlot::G55,
                    ));
                    tab.selection.active_setup_idx = tab.project.setups.len() - 1;
                    tab.selection.inspector_focus = InspectorFocus::Setup {
                        setup_idx: tab.selection.active_setup_idx,
                    };
                }
            }
            CommandId::OpenFlipJigWizard => {
                if let Some(tab) = self.tab_manager.active_tab() {
                    self.modals
                        .flip_jig_wizard
                        .open_for_setup(tab.selection.active_setup_idx);
                }
            }
            CommandId::OpenFixturePlateWizard => {
                if let Some(tab) = self.tab_manager.active_tab() {
                    self.modals
                        .fixture_plate_wizard
                        .open_for_setup(tab.selection.active_setup_idx);
                }
            }
            CommandId::OpenSoftJawWizard => {
                if let Some(tab) = self.tab_manager.active_tab() {
                    self.modals
                        .soft_jaw_wizard
                        .open_for_setup(tab.selection.active_setup_idx);
                }
            }
            CommandId::NewSketchSetupXy => self.create_new_setup_xy_sketch(),
            CommandId::NewSketchOn3dFace => {
                if let Some(tab) = self.tab_manager.active_tab_mut()
                    && tab.assets.model.is_some()
                {
                    tab.selection.pick_mode = ViewportPickMode::PickSketchHostFace {
                        setup_idx: tab.selection.active_setup_idx,
                    };
                }
            }
            CommandId::AddOpAdaptive2D => self.create_new_adaptive_operation(),
            CommandId::AddOpFacing => self.add_standard_operation(OperationKind::Facing),
            CommandId::AddOpContour2D => self.add_standard_operation(OperationKind::Contour2D),
            CommandId::AddOpPocket2D => self.add_standard_operation(OperationKind::Pocket2D),
            CommandId::AddOpDrillBore => self.add_standard_operation(OperationKind::DrillBore),
            CommandId::AddOpThreadMill => self.add_standard_operation(OperationKind::ThreadMill),
            CommandId::AddOpSlotUndercut => {
                self.add_standard_operation(OperationKind::SlotUndercut);
            }
            CommandId::AddOpDovetail => self.add_standard_operation(OperationKind::Dovetail),
            CommandId::AddOpChamferTrace => {
                self.add_standard_operation(OperationKind::ChamferTrace)
            }
            CommandId::AddOpVCarve => self.create_new_vcarve_operation(),
            CommandId::AddOpAdaptive3D => self.add_standard_operation(OperationKind::Adaptive3D),
            CommandId::AddOpWaterline3D => self.add_standard_operation(OperationKind::Waterline3D),
            CommandId::AddOpParallel3D => self.add_standard_operation(OperationKind::Parallel3D),
            CommandId::AddOpScallop3D => self.add_standard_operation(OperationKind::Scallop3D),
            CommandId::AddOpPencil3D => self.add_standard_operation(OperationKind::Pencil3D),
            CommandId::AddOpDeburr3D => self.add_standard_operation(OperationKind::Deburr3D),
            CommandId::AddOpUndercut3D => self.add_standard_operation(OperationKind::Undercut3D),
            CommandId::AddOpRotary2Linear => {
                self.add_standard_operation(OperationKind::Rotary2Linear);
            }
            CommandId::AddOpRotary4AxisSim => {
                self.add_standard_operation(OperationKind::Rotary4AxisSim);
            }
            CommandId::DuplicateOperation => self.duplicate_focused_operation(),
            CommandId::MoveOperationUp => self.move_focused_operation(-1),
            CommandId::MoveOperationDown => self.move_focused_operation(1),
            CommandId::DeleteSelected => self.delete_focused_item(),
            CommandId::Undo => self.perform_undo(),
            CommandId::Redo => self.perform_redo(),
            CommandId::GenerateActiveSetup => {
                if let Some(si) = self
                    .tab_manager
                    .active_tab()
                    .map(|t| t.selection.active_setup_idx)
                {
                    self.trigger_generate_dirty(Some(si), None);
                }
            }
            CommandId::GenerateAllSetups => {
                if !self.tab_manager.is_welcome_view() {
                    self.trigger_generate_dirty(None, None);
                }
            }
            CommandId::RunSimulation => {
                if !self.tab_manager.is_welcome_view() {
                    focus_workspace_pane(&mut self.tree, WorkspacePane::SimulationTimeline);
                    self.trigger_active_setup_simulation(ctx);
                }
            }
            CommandId::OpenGCodeBackplot => {
                self.open_gcode_backplot_dialog(ctx);
            }
            CommandId::ToggleCuttingSpeedHeatmap => {
                if let Some(tab) = self.tab_manager.active_tab_mut() {
                    if tab.sim_panel.effective_stock_display_mode()
                        == SimStockDisplayMode::CuttingSpeedHeatmap
                    {
                        let fallback = tab.sim_panel.non_heatmap_fallback_mode();
                        tab.sim_panel.set_stock_display_mode(fallback);
                    } else {
                        tab.sim_panel.show_simulation = true;
                        tab.sim_panel.show_machined_stock = true;
                        tab.sim_panel
                            .set_stock_display_mode(SimStockDisplayMode::CuttingSpeedHeatmap);
                    }
                    self.sync_viewport_scene_state();
                }
            }
            CommandId::ToggleFinishEstimateHeatmap => {
                if let Some(tab) = self.tab_manager.active_tab_mut() {
                    if tab.sim_panel.effective_stock_display_mode()
                        == SimStockDisplayMode::FinishEstimateHeatmap
                    {
                        let fallback = tab.sim_panel.non_heatmap_fallback_mode();
                        tab.sim_panel.set_stock_display_mode(fallback);
                    } else {
                        tab.sim_panel.show_simulation = true;
                        tab.sim_panel.show_machined_stock = true;
                        tab.sim_panel
                            .set_stock_display_mode(SimStockDisplayMode::FinishEstimateHeatmap);
                    }
                    self.sync_viewport_scene_state();
                }
            }
            CommandId::OpenGCodePreview => {
                if !self.tab_manager.is_welcome_view() {
                    focus_workspace_pane(&mut self.tree, WorkspacePane::GCodePreview);
                }
            }
            CommandId::ExportGCode => {
                if !self.tab_manager.is_welcome_view() {
                    self.trigger_gcode_export_from_menu();
                }
            }
            CommandId::OpenToolLibrary => self.modals.tool_library.open = true,
            CommandId::OpenMachineManager => {
                let active_mid = self.active_machine_id_string();
                self.modals
                    .machine_manager
                    .open_selecting(&self.machines, &active_mid);
            }
            CommandId::OpenDiagnosticsLog => {
                if !self.tab_manager.is_welcome_view() {
                    focus_workspace_pane(&mut self.tree, WorkspacePane::DiagnosticsLog);
                }
            }
            CommandId::ToggleMeasureTool => {
                if !self.tab_manager.is_welcome_view() {
                    self.toggle_measure_mode();
                }
            }
            CommandId::ToggleReachHeatmap => {
                if let Some(tab) = self.tab_manager.active_tab_mut() {
                    tab.highlight.show_reach_heatmap = !tab.highlight.show_reach_heatmap;
                }
            }
            CommandId::FitToViewport => self.fit_scene_to_viewport(),
            CommandId::ToggleOrthoPerspective => {
                if let Some(tab) = self.tab_manager.active_tab_mut() {
                    tab.camera.toggle_projection();
                }
            }
            CommandId::AlignViewSetupTop => self.align_camera_to_active_setup(),
            CommandId::ResetWorkspaceLayout => {
                self.tree = create_default_workspace_tree();
                self.session.prefs.layout_shares = Default::default();
            }
            CommandId::ToggleThemeDarkLight => self.set_theme(ctx, self.theme.toggled()),
            CommandId::SwitchUnitsMillimeter => {
                self.session.prefs.default_units = DisplayUnit::Millimeter;
                if let Some(tab) = self.tab_manager.active_tab_mut()
                    && tab.project.display_units != DisplayUnit::Millimeter
                {
                    tab.history
                        .record_before_edit("Set Units to mm", None, &tab.project);
                    tab.project.display_units = DisplayUnit::Millimeter;
                    tab.refresh_dependent_expressions();
                }
            }
            CommandId::SwitchUnitsInch => {
                self.session.prefs.default_units = DisplayUnit::Inch;
                if let Some(tab) = self.tab_manager.active_tab_mut()
                    && tab.project.display_units != DisplayUnit::Inch
                {
                    tab.history
                        .record_before_edit("Set Units to in", None, &tab.project);
                    tab.project.display_units = DisplayUnit::Inch;
                    tab.refresh_dependent_expressions();
                }
            }
            CommandId::OpenShortcutCheatsheet => self.modals.shortcut_cheatsheet.open = true,
            CommandId::OpenSettings => self.modals.settings.open = true,
            CommandId::OpenMcpSettings => self
                .modals
                .settings
                .open_section(crate::panels::settings::SettingsSection::McpServer),
            CommandId::OpenAboutModal => self.modals.about.open = true,
            CommandId::SampleCamTorture
            | CommandId::SampleAdaptiveRest
            | CommandId::SampleVCarveInlay
            | CommandId::SampleEngravedNameplate
            | CommandId::SamplePure2dPanel
            | CommandId::SampleSculptedMeshDome
            | CommandId::SampleReliefWaveMesh
            | CommandId::SampleRotaryIndexedShaft
            | CommandId::SampleRotaryWrappedEngraving
            | CommandId::SampleRotaryHelicalFlute
            | CommandId::SampleThreadMillManifold
            | CommandId::SampleTwoSidedVise
            | CommandId::SampleRevisionReloadV2 => {}
        }
    }

    pub(crate) fn create_new_vcarve_operation(&mut self) {
        let preferred_tools: Vec<chip_tools::Tool> = self
            .global_tool_catalog
            .preferred_tools()
            .into_iter()
            .chain(self.global_tool_catalog.other_tools())
            .cloned()
            .collect();
        let Some(tab) = self.tab_manager.active_tab_mut() else {
            return;
        };
        if tab.selection.active_setup_idx >= tab.project.setups.len() {
            return;
        }
        tab.history
            .record_before_edit("Add V-Carve", None, &tab.project);
        let s_idx = tab.selection.active_setup_idx;
        let n = tab.project.setups[s_idx].operations.len() + 1;
        let mut op = Operation::new(
            format!("op_{s_idx}_{n}_vcarve"),
            format!("V-Carve {n}"),
            OperationKind::VCarve,
        );
        if let Some(t) = tab
            .project
            .tools
            .iter()
            .chain(preferred_tools.iter())
            .find(|t| OperationKind::VCarve.is_compatible_with_tool(t))
            .cloned()
        {
            let material = tab.project.effective_workpiece_material();
            tab.project.ensure_tool_embedded(&t);
            op.preset_id = match chip_tools::match_best_preset_with_quality(&t, &material) {
                Some(res)
                    if matches!(
                        res.quality,
                        chip_tools::PresetMatchQuality::Exact
                            | chip_tools::PresetMatchQuality::FamilyFallback
                    ) =>
                {
                    Some(res.preset.id.clone())
                }
                _ => Some(chip_tools::AUTO_MATERIAL_PRESET_ID.to_string()),
            };
            op.tool_id = Some(t.id);
        }
        tab.project.setups[s_idx].operations.push(op);
        let o_idx = tab.project.setups[s_idx].operations.len() - 1;
        tab.selection.inspector_focus = InspectorFocus::Operation {
            setup_idx: s_idx,
            op_idx: o_idx,
        };
        tab.selection.op_tab = OperationTab::Geometry;
        tab.selection.pick_mode =
            default_pick_mode_for_op(s_idx, o_idx, OperationKind::VCarve, tab.selection.op_tab);
    }

    pub(crate) fn trigger_gcode_export_from_menu(&mut self) {
        if self.tab_manager.is_welcome_view() {
            return;
        }
        focus_workspace_pane(&mut self.tree, WorkspacePane::GCodePreview);
        let Some(tab) = self.tab_manager.active_tab_mut() else {
            return;
        };
        let eff = tab.effective_cad_arc();
        let cad_doc = eff.as_ref().map(|(d, _)| d);
        let cad_rev = eff.as_ref().map_or(0, |(_, r)| *r);
        let virtual_proj_path = tab.virtual_project_file_path();
        let proj_dir = virtual_proj_path.as_deref().and_then(Path::parent);
        tab.gcode_panel.ensure_profiles_loaded(proj_dir);
        tab.gcode_panel.rebuild_preview_if_needed(
            &tab.project,
            tab.selection.active_setup_idx,
            cad_doc,
            cad_rev,
            &tab.toolpath_cache,
            virtual_proj_path.as_deref(),
        );
        tab.gcode_panel.trigger_export_action(
            &tab.project,
            tab.selection.active_setup_idx,
            &tab.toolpath_cache,
            cad_rev,
            &tab.sim_panel,
            &mut tab.logs,
        );
    }

    pub(crate) fn trigger_export_all_setups_from_menu(&mut self) {
        if self.tab_manager.is_welcome_view() {
            return;
        }
        focus_workspace_pane(&mut self.tree, WorkspacePane::GCodePreview);
        let Some(tab) = self.tab_manager.active_tab_mut() else {
            return;
        };
        let eff = tab.effective_cad_arc();
        let Some((cad_doc, cad_rev)) = eff else {
            tab.logs
                .push("Cannot batch-export: load a model or 2D Sketch first.".to_string());
            return;
        };
        let virtual_proj_path = tab.virtual_project_file_path();
        let proj_dir = virtual_proj_path.as_deref().and_then(Path::parent);
        tab.gcode_panel.ensure_profiles_loaded(proj_dir);
        tab.gcode_panel.export_all_setups_with_dialog(
            &tab.project,
            cad_doc.as_ref(),
            cad_rev,
            &tab.toolpath_cache,
            virtual_proj_path.as_deref(),
            &mut tab.logs,
        );
    }

    pub(crate) fn open_post_profile_inspector(&mut self, post_id: Option<&str>) {
        let Some(tab) = self.tab_manager.active_tab_mut() else {
            return;
        };
        let proj_dir = tab.active_project_dir().map(std::path::Path::to_path_buf);
        tab.gcode_panel.refresh_profiles(proj_dir.as_deref());
        let target_id = post_id.map(str::to_string).unwrap_or_else(|| {
            tab.project
                .setups
                .get(tab.selection.active_setup_idx)
                .map_or_else(|| "grbl".to_string(), |s| s.post_profile.clone())
        });
        self.modals
            .post_profile_inspector
            .open_selecting(tab.gcode_panel.available_profiles(), &target_id);
    }
}
