use std::path::Path;

use chip_project::{CommandOutcome, ProjectCommand, validate_project_with_machine_and_parts};

use crate::{
    app::ChipCutterApp,
    layout::{WorkspacePane, create_default_workspace_tree, focus_workspace_pane},
    panels::{
        InspectorFocus, ViewportPickMode, settings::SettingsSection,
        simulation::SimStockDisplayMode,
    },
    theme::ThemeTokens,
};

impl ChipCutterApp {
    pub(crate) fn draw_menu_bar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let tok = ThemeTokens::for_theme(self.theme);
        let is_backplot_tab = self.tab_manager.active_backplot_tab().is_some();
        egui::Panel::top("chip_menu_bar")
            .frame(
                egui::Frame::NONE
                    .fill(tok.menubar_bg)
                    .stroke(egui::Stroke::new(1.0, tok.border))
                    .inner_margin(egui::Margin::symmetric(8, 3)),
            )
            .show(ui, |ui| {
                egui::MenuBar::new().ui(ui, |ui| {
                    if is_backplot_tab {
                        self.draw_backplot_file_menu(ui, ctx);
                        self.draw_backplot_view_menu(ui);
                        self.draw_help_menu(ui);
                    } else {
                        self.draw_file_menu(ui, ctx);
                        self.draw_edit_menu(ui);
                        self.draw_setup_menu(ui);
                        self.draw_operations_menu(ui);
                        self.draw_simulate_menu(ui, ctx);
                        self.draw_post_menu(ui);
                        self.draw_view_menu(ui, ctx);
                        self.draw_help_menu(ui);
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if let Some(bp_tab) = self.tab_manager.active_backplot_tab() {
                            if bp_tab.session.worker_in_flight {
                                ui.label("Verifying G-Code...");
                                ui.spinner();
                            } else {
                                ui.weak(format!(
                                    "Backplot | {} | {} lines",
                                    bp_tab.display_title(),
                                    bp_tab.session.raw_lines.len()
                                ));
                            }
                        } else if let Some(tab) = self.tab_manager.active_tab() {
                            if tab.workers.loading_in_flight {
                                ui.label("Loading 3D Model...");
                                ui.spinner();
                            } else if let Some(m) = &tab.assets.model {
                                if let Some(mesh) = m.doc.meshes.first() {
                                    ui.weak(format!(
                                        "{} | {} tris | {}",
                                        m.doc.source_name,
                                        mesh.diagnostics.valid_triangle_count,
                                        if mesh.diagnostics.is_watertight {
                                            "Watertight"
                                        } else {
                                            "Open edges"
                                        }
                                    ));
                                } else {
                                    ui.weak(format!(
                                        "{} | {} faces | {} edges",
                                        m.doc.source_name,
                                        m.doc.faces.len(),
                                        m.doc.edges.len()
                                    ));
                                }
                            } else if !tab.project().sketches.is_empty() {
                                ui.weak(format!(
                                    "Pure-2D Job | {} sketch layer(s)",
                                    tab.project().sketches.len()
                                ));
                            }
                        } else if let Some(mt) = self.tab_manager.active_machine_tab() {
                            let path_lbl = mt.file_path.as_ref().map_or_else(
                                || {
                                    if mt.is_builtin_readonly_view {
                                        "Built-in Preset".to_string()
                                    } else {
                                        "Unsaved".to_string()
                                    }
                                },
                                |p| p.display().to_string(),
                            );
                            ui.weak(format!(
                                "Machine Definition | {} | {path_lbl}",
                                mt.machine.id
                            ));
                        } else if let Some(pt) = self.tab_manager.active_post_tab() {
                            let path_lbl = pt.file_path.as_ref().map_or_else(
                                || {
                                    if pt.is_builtin_readonly_view {
                                        "Built-in Preset".to_string()
                                    } else {
                                        "Unsaved".to_string()
                                    }
                                },
                                |p| p.display().to_string(),
                            );
                            ui.weak(format!("Post-Processor | {} | {path_lbl}", pt.profile.id));
                        } else {
                            ui.weak("Welcome");
                        }
                    });
                });
            });
    }

    fn draw_backplot_file_menu(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let has_file_path = self
            .tab_manager
            .active_backplot_tab()
            .is_some_and(|t| t.session.file_path.is_some());
        let has_report = self
            .tab_manager
            .active_backplot_tab()
            .is_some_and(|t| t.session.last_report.is_some());

        ui.menu_button("File", |ui| {
            if ui
                .button("Open G-Code for Backplot & Verification...")
                .on_hover_text(
                    "Open an external .nc/.ngc/.tap/.gcode/.cnc file in a dedicated [NC] Backplot tab",
                )
                .clicked()
            {
                ui.close();
                self.open_gcode_backplot_dialog(ctx);
            }
            if ui
                .button("Open Project / Profile / G-Code... (Ctrl+O)")
                .on_hover_text(
                    "Open a ChipCutter project, .chipz archive, .machine.toml, .post.toml, or G-code file in its own tab",
                )
                .clicked()
            {
                ui.close();
                self.open_project_dialog(ctx);
            }
            ui.menu_button("Open Recent", |ui| {
                if self.session.prefs.recent_files.is_empty() {
                    ui.weak("No recent files.");
                } else {
                    let recents = self.session.prefs.recent_files.clone();
                    for p in recents {
                        let exists = p.exists();
                        let lbl = p.display().to_string();
                        if ui
                            .add_enabled(exists, egui::Button::new(lbl))
                            .on_hover_text("Reopen this recently used project, profile, or G-code file")
                            .on_disabled_hover_text("File could not be found at its last saved location")
                            .clicked()
                        {
                            ui.close();
                            self.open_any_path(&p, ctx.clone());
                        }
                    }
                    ui.separator();
                    if ui
                        .button("Clear Recent Files")
                        .on_hover_text("Remove all entries from the Open Recent menu")
                        .clicked()
                    {
                        self.session.prefs.clear_recent_files();
                        ui.close();
                    }
                }
            });
            ui.separator();
            if ui
                .add_enabled(
                    has_file_path,
                    egui::Button::new("Reload from Disk (Ctrl+R)"),
                )
                .on_hover_text("Re-read the external G-code file from disk and re-verify")
                .on_disabled_hover_text("Inline G-code tabs have no file path on disk")
                .clicked()
            {
                ui.close();
                if let Err(err) = self.reload_active_backplot_from_disk(ctx) {
                    self.push_log(format!("Backplot reload error: {err}"));
                }
            }
            if ui
                .add_enabled(
                    has_report,
                    egui::Button::new("Export Verification JSON..."),
                )
                .on_hover_text("Save the active backplot verification report as structured JSON")
                .on_disabled_hover_text("Wait for verification to complete before exporting")
                .clicked()
            {
                ui.close();
                self.export_backplot_report_json_dialog();
            }
            ui.separator();
            if ui
                .button("Close Tab (Ctrl+W)")
                .on_hover_text("Close the active dedicated Backplot tab immediately")
                .clicked()
            {
                ui.close();
                if let Some(id) = self.tab_manager.active_tab_id() {
                    self.request_close_tab(id);
                }
            }
            if ui
                .button("Close All Tabs")
                .on_hover_text("Close all open workspace tabs and return to the Welcome View")
                .clicked()
            {
                ui.close();
                self.request_close_all_tabs();
            }
            ui.separator();
            if ui
                .button("New Project (Ctrl+T)")
                .on_hover_text("Open a new blank CAM project tab alongside this backplot")
                .clicked()
            {
                self.open_new_blank_tab("Untitled Job");
                ui.close();
            }
            ui.separator();
            if ui
                .button("Quit (Ctrl+Q)")
                .on_hover_text("Exit ChipCutter")
                .clicked()
            {
                ui.close();
                self.request_app_close(ctx);
            }
        });
    }

    fn draw_backplot_view_menu(&mut self, ui: &mut egui::Ui) {
        ui.menu_button("View", |ui| {
            if ui
                .button("Reset Layout")
                .on_hover_text("Restore default Backplot workspace pane splits")
                .clicked()
            {
                if let Some(bp_tab) = self.tab_manager.active_backplot_tab_mut() {
                    bp_tab.reset_layout();
                }
                ui.close();
            }
            if let Some(bp_tab) = self.tab_manager.active_backplot_tab_mut() {
                ui.separator();
                ui.checkbox(&mut bp_tab.highlight.show_toolpaths, "Show 3D Toolpaths");
                ui.checkbox(&mut bp_tab.highlight.show_rapids, "Show Rapid Moves (G0)");
                ui.checkbox(&mut bp_tab.highlight.show_stock, "Show Raw Stock Envelope");
                ui.checkbox(
                    &mut bp_tab.session.sim_panel.show_machined_stock,
                    "Show Remaining 3D Stock",
                );
                ui.checkbox(
                    &mut bp_tab.session.sim_panel.show_cutter_assembly,
                    "Show 3D Cutter & Holder",
                );
                let mut err_hm = bp_tab.session.sim_panel.stock_display_mode
                    == SimStockDisplayMode::ErrorHeatmap;
                if ui
                    .checkbox(&mut err_hm, "Error Deviation Heatmap")
                    .changed()
                {
                    bp_tab.session.sim_panel.stock_display_mode = if err_hm {
                        SimStockDisplayMode::ErrorHeatmap
                    } else {
                        SimStockDisplayMode::ByOperation
                    };
                }
                ui.separator();
                if ui.button("Toggle Orthographic / Perspective (P)").clicked() {
                    bp_tab.camera.toggle_projection();
                    ui.close();
                }
            }
            if ui.button("Fit Backplot to Viewport (F)").clicked() {
                self.fit_active_backplot_camera();
                ui.close();
            }
            ui.separator();
            if ui.button("Appearance & Navigation Settings...").clicked() {
                self.modals.settings.open_section(SettingsSection::Viewport);
                ui.close();
            }
        });
    }

    fn draw_file_menu(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let has_tab = !self.tab_manager.is_welcome_view();
        let has_cam_tab = self.tab_manager.active_tab().is_some();
        let has_model = self
            .tab_manager
            .active_tab()
            .is_some_and(|t| t.assets.model.is_some());
        let has_primary_model = self.tab_manager.active_tab().is_some_and(|t| {
            t.assets.model.is_some() || t.project().primary_part_model().is_some()
        });

        ui.menu_button("File", |ui| {
            if ui
                .button("New Project (Ctrl+T)")
                .on_hover_text("Open a fresh blank CAM project tab with your default machine settings")
                .clicked()
            {
                self.open_new_blank_tab("Untitled Job");
                ui.close();
            }
            if ui
                .button("New Machine Definition")
                .on_hover_text("Create a new custom CNC machine definition (.machine.toml) in its own document tab")
                .clicked()
            {
                self.open_new_machine_editor_tab();
                ui.close();
            }
            if ui
                .button("New Post-Processor")
                .on_hover_text("Create a new custom post-processor profile (.post.toml) in its own document tab")
                .clicked()
            {
                self.open_new_post_editor_tab();
                ui.close();
            }
            if ui
                .button("New Tool Library")
                .on_hover_text("Create a new custom tool library (.tools.toml) in its own document tab")
                .clicked()
            {
                let _ = self.open_new_tool_library_tab();
                ui.close();
            }
            if ui
                .button("Open Project / Profile (.chip.toml, .chipz, .machine.toml, .post.toml, .tools.toml)... (Ctrl+O)")
                .on_hover_text("Open an existing ChipCutter project, .chipz archive, .machine.toml, .post.toml, or .tools.toml in a new tab")
                .clicked()
            {
                ui.close();
                self.open_project_dialog(ctx);
            }
            if ui
                .button("Open G-Code for Backplot & Verification...")
                .on_hover_text(
                    "Open an external .nc/.ngc/.tap/.gcode/.cnc file in isolated Backplot Mode without modifying the active project",
                )
                .clicked()
            {
                ui.close();
                self.open_gcode_backplot_dialog(ctx);
            }
            ui.menu_button("Open Recent", |ui| {
                if self.session.prefs.recent_files.is_empty() {
                    ui.weak("No recent projects.");
                } else {
                    let recents = self.session.prefs.recent_files.clone();
                    for p in recents {
                        let exists = p.exists();
                        let lbl = p.display().to_string();
                        if ui
                            .add_enabled(exists, egui::Button::new(lbl))
                            .on_hover_text("Reopen this recently used project or model file")
                            .on_disabled_hover_text("File could not be found at its last saved location")
                            .clicked()
                        {
                            ui.close();
                            self.open_any_path(&p, ctx.clone());
                        }
                    }
                    ui.separator();
                    if ui
                        .button("Clear Recent Files")
                        .on_hover_text("Remove all entries from the Open Recent menu")
                        .clicked()
                    {
                        self.session.prefs.clear_recent_files();
                        ui.close();
                    }
                }
            });
            ui.separator();
            if ui
                .add_enabled(has_tab, egui::Button::new("Close Tab (Ctrl+W)"))
                .on_hover_text("Close the active project tab (prompts to save if modified)")
                .on_disabled_hover_text("No open project tab to close")
                .clicked()
            {
                ui.close();
                if let Some(id) = self.tab_manager.active_tab_id() {
                    self.request_close_tab(id);
                }
            }
            if ui
                .add_enabled(has_tab, egui::Button::new("Close All Tabs"))
                .on_hover_text("Close all open project tabs and return to the Welcome View")
                .on_disabled_hover_text("No open project tabs to close")
                .clicked()
            {
                ui.close();
                self.request_close_all_tabs();
            }
            ui.separator();
            if ui
                .add_enabled(has_tab, egui::Button::new("Save (Ctrl+S)"))
                .on_hover_text("Save the active document tab to disk (opens Save As if untitled)")
                .on_disabled_hover_text("Open or create a document tab first")
                .clicked()
            {
                ui.close();
                let _ = self.save_active_document_dialog();
            }
            if ui
                .add_enabled(has_tab, egui::Button::new("Save As... (Ctrl+Shift+S)"))
                .on_hover_text("Save the active document tab to a new file path")
                .on_disabled_hover_text("Open or create a document tab first")
                .clicked()
            {
                ui.close();
                let _ = self.save_active_document_as_dialog();
            }
            if ui
                .add_enabled(
                    has_cam_tab,
                    egui::Button::new("Export Portable Bundle (.chipz)..."),
                )
                .on_hover_text(
                    "Pack project.chip.toml + STEP models + custom .post.toml into a deterministic self-contained .chipz archive",
                )
                .on_disabled_hover_text("Open or create a project first")
                .clicked()
            {
                ui.close();
                self.export_chipz_dialog();
            }
            if ui
                .add_enabled(has_tab, egui::Button::new("Export G-Code (.nc / .ngc)..."))
                .on_hover_text("Post-process the active Setup and save CNC G-code to disk")
                .on_disabled_hover_text("Open or create a project first")
                .clicked()
            {
                ui.close();
                self.trigger_gcode_export_from_menu();
            }
            if ui
                .add_enabled(has_tab, egui::Button::new("Export All Setups..."))
                .on_hover_text("Choose an output directory and batch-export sanitized G-code files for every Setup in this project")
                .on_disabled_hover_text("Open or create a project first")
                .clicked()
            {
                ui.close();
                self.trigger_export_all_setups_from_menu();
            }
            ui.separator();
            if ui
                .button("Import STEP Model...")
                .on_hover_text("Import an ISO 10303 STEP AP214/AP203 B-Rep 3D CAD solid")
                .clicked()
            {
                ui.close();
                self.open_step_dialog(ctx);
            }
            if ui
                .add_enabled(has_tab, egui::Button::new("Add Model to Project..."))
                .on_hover_text(
                    "Append an additional 3D STEP or mesh part model alongside existing project models",
                )
                .on_disabled_hover_text("Open or create a project first")
                .clicked()
            {
                ui.close();
                self.open_add_model_dialog(ctx);
            }
            if ui
                .button("Import 3D Mesh (.stl / .obj / .3mf)...")
                .on_hover_text(
                    "Import a sculpted 3D triangle mesh with live physical unit & manifold preview",
                )
                .clicked()
            {
                ui.close();
                self.modals.mesh_import.open_with_file_picker();
            }
            if ui
                .button("Import 2D Vector (.dxf / .svg)...")
                .on_hover_text(
                    "Import AutoCAD DXF or W3C SVG 2D vector artwork into a Sketch Layer or Pure-2D CNC job",
                )
                .clicked()
            {
                ui.close();
                self.modals.vector_import.open_with_file_picker();
            }
            if ui
                .add_enabled(
                    has_model,
                    egui::Button::new("Reload STEP Model (Ctrl+R)"),
                )
                .on_hover_text("Re-read the active STEP model from disk and associatively re-bind CAM selections")
                .on_disabled_hover_text("Import a 3D STEP model first to enable associative reload")
                .clicked()
            {
                ui.close();
                self.reload_active_step_model(ctx);
            }
            if ui
                .add_enabled(
                    has_primary_model,
                    egui::Button::new("Replace STEP Model (Associative Re-Bind)..."),
                )
                .on_hover_text("Swap or locate the active project's STEP file while preserving CAM operations and geometry bindings")
                .on_disabled_hover_text("Import a 3D STEP model or open a 3D project first to replace or locate its model")
                .clicked()
            {
                ui.close();
                self.replace_step_dialog(ctx);
            }
            ui.separator();
            if ui
                .button("Sample Projects Gallery...")
                .on_hover_text("Browse and load built-in 2D, 3D, V-Carve, mesh, and 4th-axis sample projects")
                .clicked()
            {
                self.modals.sample_gallery.open = true;
                ui.close();
            }
            ui.separator();
            if ui
                .button("Quit (Ctrl+Q)")
                .on_hover_text("Exit ChipCutter (prompts to save if there are unsaved changes)")
                .clicked()
            {
                ui.close();
                self.request_app_close(ctx);
            }
        });
    }

    fn draw_edit_menu(&mut self, ui: &mut egui::Ui) {
        let has_tab = self.tab_manager.active_tab().is_some();
        let (undo_lbl, can_undo, redo_lbl, can_redo, focused_op, can_delete, can_move_down) =
            if let Some(mt) = self.tab_manager.active_machine_tab() {
                let undo_lbl = match mt.peek_undo_label() {
                    Some(l) => format!("Undo {l} (Ctrl+Z)"),
                    None => "Undo (Ctrl+Z)".to_string(),
                };
                let redo_lbl = match mt.peek_redo_label() {
                    Some(l) => format!("Redo {l} (Ctrl+Y)"),
                    None => "Redo (Ctrl+Y)".to_string(),
                };
                (
                    undo_lbl,
                    mt.can_undo(),
                    redo_lbl,
                    mt.can_redo(),
                    None,
                    false,
                    false,
                )
            } else if let Some(pt) = self.tab_manager.active_post_tab() {
                let undo_lbl = match pt.peek_undo_label() {
                    Some(l) => format!("Undo {l} (Ctrl+Z)"),
                    None => "Undo (Ctrl+Z)".to_string(),
                };
                let redo_lbl = match pt.peek_redo_label() {
                    Some(l) => format!("Redo {l} (Ctrl+Y)"),
                    None => "Redo (Ctrl+Y)".to_string(),
                };
                (
                    undo_lbl,
                    pt.can_undo(),
                    redo_lbl,
                    pt.can_redo(),
                    None,
                    false,
                    false,
                )
            } else if let Some(tl) = self.tab_manager.active_tool_library_tab() {
                let undo_lbl = match tl.peek_undo_label() {
                    Some(l) => format!("Undo {l} (Ctrl+Z)"),
                    None => "Undo (Ctrl+Z)".to_string(),
                };
                let redo_lbl = match tl.peek_redo_label() {
                    Some(l) => format!("Redo {l} (Ctrl+Y)"),
                    None => "Redo (Ctrl+Y)".to_string(),
                };
                (
                    undo_lbl,
                    tl.can_undo(),
                    redo_lbl,
                    tl.can_redo(),
                    None,
                    false,
                    false,
                )
            } else if let Some(tab) = self.tab_manager.active_tab() {
                let undo_lbl = match tab.doc_session.peek_undo_label() {
                    Some(l) => format!("Undo {l} (Ctrl+Z)"),
                    None => "Undo (Ctrl+Z)".to_string(),
                };
                let redo_lbl = match tab.doc_session.peek_redo_label() {
                    Some(l) => format!("Redo {l} (Ctrl+Y)"),
                    None => "Redo (Ctrl+Y)".to_string(),
                };
                let focused_op = match tab.selection.inspector_focus {
                    InspectorFocus::Operation { setup_idx, op_idx }
                        if setup_idx < tab.project().setups.len()
                            && op_idx < tab.project().setups[setup_idx].operations.len() =>
                    {
                        Some((setup_idx, op_idx))
                    }
                    _ => None,
                };
                let can_delete = focused_op.is_some()
                    || matches!(
                        (
                            tab.selection.inspector_focus,
                            tab.selection.selected_sketch_entity_idx
                        ),
                        (InspectorFocus::Sketch { sketch_idx }, Some(e_idx))
                            if sketch_idx < tab.project().sketches.len()
                                && e_idx < tab.project().sketches[sketch_idx].entities.len()
                    );
                let can_move_down = focused_op
                    .is_some_and(|(s, o)| o + 1 < tab.project().setups[s].operations.len());
                (
                    undo_lbl,
                    tab.doc_session.can_undo(),
                    redo_lbl,
                    tab.doc_session.can_redo(),
                    focused_op,
                    can_delete,
                    can_move_down,
                )
            } else {
                (
                    "Undo (Ctrl+Z)".to_string(),
                    false,
                    "Redo (Ctrl+Y)".to_string(),
                    false,
                    None,
                    false,
                    false,
                )
            };

        ui.menu_button("Edit", |ui| {
            if ui
                .add_enabled(can_undo, egui::Button::new(undo_lbl))
                .on_hover_text("Revert the most recent project edit")
                .on_disabled_hover_text("Nothing to undo")
                .clicked()
            {
                self.perform_undo();
                ui.close();
            }
            if ui
                .add_enabled(can_redo, egui::Button::new(redo_lbl))
                .on_hover_text("Re-apply the most recently undone edit")
                .on_disabled_hover_text("Nothing to redo")
                .clicked()
            {
                self.perform_redo();
                ui.close();
            }

            ui.separator();
            if ui
                .add_enabled(
                    focused_op.is_some(),
                    egui::Button::new("Duplicate Operation (Ctrl+D)"),
                )
                .on_hover_text("Clone the selected CAM operation directly beneath it in the Setup")
                .on_disabled_hover_text("Select a CAM operation first to duplicate it")
                .clicked()
            {
                self.duplicate_focused_operation();
                ui.close();
            }
            if ui
                .add_enabled(
                    focused_op.is_some_and(|(_, o)| o > 0),
                    egui::Button::new("Move Operation Up (Ctrl+Up)"),
                )
                .on_hover_text("Run the selected operation earlier in the Setup sequence")
                .on_disabled_hover_text("Select an operation below the first slot to move it up")
                .clicked()
            {
                self.move_focused_operation(-1);
                ui.close();
            }
            if ui
                .add_enabled(
                    can_move_down,
                    egui::Button::new("Move Operation Down (Ctrl+Down)"),
                )
                .on_hover_text("Run the selected operation later in the Setup sequence")
                .on_disabled_hover_text("Select an operation above the last slot to move it down")
                .clicked()
            {
                self.move_focused_operation(1);
                ui.close();
            }
            if ui
                .add_enabled(can_delete, egui::Button::new("Delete Selected (Del)"))
                .on_hover_text("Delete the currently selected operation or 2D sketch entity")
                .on_disabled_hover_text("Select an operation or 2D sketch entity to delete")
                .clicked()
            {
                self.delete_focused_item();
                ui.close();
            }
            ui.separator();
            if ui
                .add_enabled(has_tab, egui::Button::new("Project Properties..."))
                .on_hover_text(
                    "Edit project name, display units, target CNC machine, and inspect project summary",
                )
                .on_disabled_hover_text("Open or create a project first")
                .clicked()
            {
                if let Some(tab) = self.tab_manager.active_tab() {
                    self.modals
                        .project_properties
                        .open_for_project(&tab.project().project_name);
                }
                ui.close();
            }
            ui.menu_button("Tool Library", |ui| {
                let has_project = self
                    .tab_manager
                    .active_tab()
                    .or_else(|| self.tab_manager.iter_project_tabs().last())
                    .is_some();
                if ui
                    .add_enabled(has_project, egui::Button::new("Project Tools"))
                    .on_hover_text("Open the active project's embedded/linked tools in a [T] document tab")
                    .on_disabled_hover_text("Open or create a CAM project first")
                    .clicked()
                {
                    let _ = self.open_project_tools_tab();
                    ui.close();
                }
                if ui
                    .button("Global User Tools")
                    .on_hover_text("Open the Global User Tool Library & Cutting Presets in a [T] document tab")
                    .clicked()
                {
                    let _ = self.open_global_tool_library_tab(None);
                    ui.close();
                }
                if ui
                    .button("Built-In Starter Tools")
                    .on_hover_text("Open the read-only built-in starter tool catalog (edits auto-fork a custom copy)")
                    .clicked()
                {
                    let _ = self.open_builtin_starter_tool_library_tab();
                    ui.close();
                }
                ui.separator();
                if ui
                    .button("Load Tool Library File (.tools.toml)...")
                    .on_hover_text("Open a portable .tools.toml file in a [T] Tool Library document tab")
                    .clicked()
                {
                    ui.close();
                    self.open_tool_library_file_dialog();
                }
                if ui
                    .button("New Tool Library")
                    .on_hover_text("Create a fresh empty portable tool library in a [T] document tab")
                    .clicked()
                {
                    let _ = self.open_new_tool_library_tab();
                    ui.close();
                }
            });
            ui.separator();
            if ui
                .button("Application Settings... (Ctrl+,)")
                .on_hover_text(
                    "Configure application-level theme, units, mouse navigation, simulation engine/detail/skinning, and default machine",
                )
                .clicked()
            {
                self.modals.settings.open = true;
                ui.close();
            }
        });
    }

    fn draw_setup_menu(&mut self, ui: &mut egui::Ui) {
        let has_tab = !self.tab_manager.is_welcome_view();
        let has_model = self
            .tab_manager
            .active_tab()
            .is_some_and(|t| t.assets.model.is_some());

        ui.menu_button("Setup", |ui| {
            if ui
                .add_enabled(has_tab, egui::Button::new("New Setup"))
                .on_hover_text("Create a new machining Setup with its own WCS origin, stock, and work offset (G54-G59)")
                .on_disabled_hover_text("Open or create a project first")
                .clicked()
            {
                if let Some(tab) = self.tab_manager.active_tab_mut()
                    && let Ok(CommandOutcome::SetupAdded { setup_idx, .. }) =
                        tab.execute_command(ProjectCommand::AddSetup {
                            name: None,
                            work_offset: None,
                            explicit_id: None,
                            post_profile: None,
                            post_profile_file: None,
                        })
                {
                    tab.selection.active_setup_idx = setup_idx;
                    tab.selection.inspector_focus = InspectorFocus::Setup { setup_idx };
                }
                ui.close();
            }
            if ui
                .add_enabled(has_tab, egui::Button::new("+ New 2D Sketch (Setup XY)"))
                .on_hover_text("Add a new 2D vector sketch layer on the active Setup's XY plane")
                .on_disabled_hover_text("Open or create a project first")
                .clicked()
            {
                self.create_new_setup_xy_sketch();
                ui.close();
            }
            if ui
                .add_enabled(
                    has_model,
                    egui::Button::new("+ New 2D Sketch on 3D Face..."),
                )
                .on_hover_text("Pick a planar 3D CAD face in the viewport to host a new 2D sketch plane")
                .on_disabled_hover_text("Import a 3D STEP model first to attach a sketch to a 3D face")
                .clicked()
            {
                if let Some(tab) = self.tab_manager.active_tab_mut() {
                    tab.selection.pick_mode = ViewportPickMode::PickSketchHostFace {
                        setup_idx: tab.selection.active_setup_idx,
                    };
                }
                ui.close();
            }
            if ui
                .add_enabled(has_tab, egui::Button::new("Align View to Active Setup Top"))
                .on_hover_text("Rotate the 3D viewport camera to look straight down the active Setup's +Z spindle axis")
                .on_disabled_hover_text("Open or create a project first")
                .clicked()
            {
                self.align_camera_to_active_setup();
                ui.close();
            }
            ui.separator();
            ui.add_enabled_ui(has_tab, |ui| {
                ui.menu_button("Workholding", |ui| {
                    let active_setup_idx = self
                        .tab_manager
                        .active_tab()
                        .map_or(0, |t| t.selection.active_setup_idx);
                    if ui
                        .button("Vise-to-Fixture-Plate Dowel Flip Wizard...")
                        .on_hover_text(
                            "Automate rough-stock vise dowel prep (Setup 0), SMW/custom modular fixture plate + pins/clamps + probed-pin WCS (Setup 1), and 180-deg flipped Setup 2",
                        )
                        .clicked()
                    {
                        self.modals
                            .fixture_plate_wizard
                            .open_for_setup(active_setup_idx);
                        ui.close();
                    }
                    if ui
                        .button("Flip-Jig Wizard...")
                        .on_hover_text("Generate symmetric two-sided dowel-pin registration holes, Op-1 pin drilling, and a paired 180-deg Op-2 flip Setup")
                        .clicked()
                    {
                        self.modals
                            .flip_jig_wizard
                            .open_for_setup(active_setup_idx);
                        ui.close();
                    }
                    if ui
                        .button("Auto Soft-Jaw Wizard...")
                        .on_hover_text("Generate contoured CNC aluminum soft-jaw machining ops and/or watertight 3D-printable .stl soft jaws")
                        .clicked()
                    {
                        self.modals
                            .soft_jaw_wizard
                            .open_for_setup(active_setup_idx);
                        ui.close();
                    }
                });
            });
            ui.separator();
            ui.menu_button("Machine Manager", |ui| {
                let active_mid = self
                    .tab_manager
                    .active_tab()
                    .or_else(|| self.tab_manager.iter_project_tabs().last())
                    .map_or_else(
                        || self.session.prefs.default_machine_id.clone(),
                        |t| t.project().effective_machine_id().to_string(),
                    );
                let active_mname = self
                    .machines
                    .iter()
                    .find(|m| m.id.eq_ignore_ascii_case(&active_mid))
                    .map_or_else(|| active_mid.clone(), |m| m.name.clone());
                if ui
                    .button(format!("Current Machine ({active_mname})"))
                    .on_hover_text(
                        "Open or focus the Machine Definition tab for the active project's CNC machine",
                    )
                    .clicked()
                {
                    let _ = self.open_machine_editor_tab(Some(&active_mid));
                    ui.close();
                }
                ui.separator();
                let machines_list: Vec<(String, String, bool)> = self
                    .machines
                    .iter()
                    .map(|m| (m.id.clone(), m.name.clone(), m.is_builtin))
                    .collect();
                egui::ScrollArea::vertical()
                    .id_salt("setup_machine_manager_submenu_scroll")
                    .max_height(320.0)
                    .show(ui, |ui| {
                        for (mid, mname, is_builtin) in machines_list {
                            let tag = if is_builtin { "[Built-In]" } else { "[Custom]" };
                            let is_cur = mid.eq_ignore_ascii_case(&active_mid);
                            if ui
                                .selectable_label(is_cur, format!("{mname} {tag}"))
                                .on_hover_text(format!(
                                    "Open or focus the Machine Definition tab for '{mname}'"
                                ))
                                .clicked()
                            {
                                let _ = self.open_machine_editor_tab(Some(&mid));
                                ui.close();
                            }
                        }
                    });
                ui.separator();
                if ui
                    .button("Load Machine File (.machine.toml)...")
                    .on_hover_text(
                        "Open an external portable .machine.toml file in a Machine Definition document tab",
                    )
                    .clicked()
                {
                    ui.close();
                    self.open_machine_file_dialog();
                }
            });
            if ui
                .add_enabled(has_tab, egui::Button::new("Validate Project Invariants"))
                .on_hover_text("Run safety and configuration checks on tools, WCS frames, clearances, and selections")
                .on_disabled_hover_text("Open or create a project first")
                .clicked()
            {
                let active_machine = self.active_machine().cloned();
                if let Some(tab) = self.tab_manager.active_tab_mut() {
                    let proj_dir = tab.active_project_dir().map(Path::to_path_buf);
                    let parts = tab.assets.part_cad_docs(tab.project());
                    let rep = validate_project_with_machine_and_parts(
                        tab.project(),
                        proj_dir.as_deref(),
                        (!parts.is_empty()).then_some(&parts),
                        active_machine.as_ref(),
                    );
                    tab.logs.push(format!(
                        "Validation check: {} error(s), {} warning(s).",
                        rep.error_count(),
                        rep.warning_count()
                    ));
                    for d in rep.diagnostics {
                        tab.logs
                            .push(format!("  [{:?}] {}: {}", d.severity, d.scope, d.message));
                    }
                }
                ui.close();
            }
        });
    }

    fn draw_operations_menu(&mut self, ui: &mut egui::Ui) {
        let has_tab = !self.tab_manager.is_welcome_view();
        let (active_setup_idx, gen_busy) = self.tab_manager.active_tab().map_or((0, false), |t| {
            (t.selection.active_setup_idx, t.workers.dispatcher.is_busy())
        });

        ui.menu_button("Operations", |ui| {
            if ui
                .add_enabled(
                    has_tab,
                    egui::Button::new("Generate Dirty in Active Setup (Ctrl+G)"),
                )
                .on_hover_text("Compute or refresh all out-of-date toolpaths in the active Setup")
                .on_disabled_hover_text("Open or create a project first")
                .clicked()
            {
                self.trigger_generate_dirty(Some(active_setup_idx), None);
                ui.close();
            }
            if ui
                .add_enabled(has_tab, egui::Button::new("Generate All Setups"))
                .on_hover_text("Compute or refresh all out-of-date toolpaths across every Setup in the project")
                .on_disabled_hover_text("Open or create a project first")
                .clicked()
            {
                self.trigger_generate_dirty(None, None);
                ui.close();
            }
            if gen_busy
                && ui
                    .button("Cancel Generation (Esc)")
                    .on_hover_text("Abort all currently running background toolpath calculations")
                    .clicked()
            {
                self.cancel_generation_with_log();
                ui.close();
            }
            ui.separator();
            ui.add_enabled_ui(has_tab, |ui| {
                self.draw_add_operation_menu_items(ui, true);
            });
        });
    }

    fn draw_simulate_menu(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let has_tab = !self.tab_manager.is_welcome_view();

        ui.menu_button("Simulate", |ui| {
            if ui
                .add_enabled(has_tab, egui::Button::new("Run / Refresh Simulation"))
                .on_hover_text("Run material removal simulation and 5-rule crash verification for the active Setup")
                .on_disabled_hover_text("Open or create a project first")
                .clicked()
            {
                focus_workspace_pane(&mut self.tree, WorkspacePane::SimulationTimeline);
                self.trigger_active_setup_simulation(ctx);
                ui.close();
            }
            if ui
                .button("Verify External G-Code...")
                .on_hover_text(
                    "Open an external G-code file in isolated Backplot & Tri-Dexel Verification Mode",
                )
                .clicked()
            {
                ui.close();
                self.open_gcode_backplot_dialog(ctx);
            }
            if let Some(tab) = self.tab_manager.active_tab_mut() {
                let play_lbl = if tab.sim_panel.is_playing {
                    "Pause Scrubbing (Space)"
                } else {
                    "Play Scrubbing (Space)"
                };
                if ui
                    .add_enabled(
                        tab.sim_panel.active_result.is_some(),
                        egui::Button::new(play_lbl),
                    )
                    .on_hover_text("Play or pause live cutter and stock-removal playback along the timeline")
                    .on_disabled_hover_text("Run a simulation first to scrub or play back stock removal")
                    .clicked()
                {
                    tab.sim_panel.is_playing = !tab.sim_panel.is_playing;
                    if tab.sim_panel.is_playing {
                        tab.sim_panel.show_simulation = true;
                    }
                    ui.close();
                }
                if ui
                    .add_enabled(
                        tab.sim_panel.active_result.is_some(),
                        egui::Button::new("Jump to Final Machined Stock"),
                    )
                    .on_hover_text("Scrub directly to the end of the simulated Setup to inspect the finished part")
                    .on_disabled_hover_text("Run a simulation first to inspect the final machined stock")
                    .clicked()
                {
                    if let Some(res) = &tab.sim_panel.active_result {
                        tab.sim_panel.current_time_sec = res.timeline.total_time_sec;
                        tab.sim_panel.is_playing = false;
                        tab.sim_panel.show_simulation = true;
                    }
                    ui.close();
                }
            }
            ui.separator();
            if ui
                .button("Simulation Settings...")
                .on_hover_text("Configure Simulation Engine, Detail Level, Compute Backend, and Mesh Skinning")
                .clicked()
            {
                self.modals
                    .settings
                    .open_section(SettingsSection::Simulation);
                ui.close();
            }
            if let Some(tab) = self.tab_manager.active_tab_mut() {
                ui.separator();
                ui.checkbox(
                    &mut tab.sim_panel.show_simulation,
                    "Show Simulation in Viewport",
                )
                .on_hover_text(
                    "Show or hide all simulation visuals in the 3D viewport (stock, cutter, progressive trail, and simulated rotary angle)",
                );
                ui.add_enabled(
                    tab.sim_panel.show_simulation,
                    egui::Checkbox::new(
                        &mut tab.sim_panel.show_machined_stock,
                        "Show Remaining 3D Stock",
                    ),
                )
                .on_hover_text(
                    "Display the simulated remaining carved stock solid while keeping cutter and simulated rotary orientation active",
                );
                let active_stock_mode = tab.sim_panel.effective_stock_display_mode();
                let mut by_op = active_stock_mode == SimStockDisplayMode::ByOperation;
                if ui
                    .add_enabled(
                        tab.sim_panel.show_simulation && tab.sim_panel.show_machined_stock,
                        egui::Checkbox::new(&mut by_op, "Color Cuts by Operation"),
                    )
                    .on_hover_text("Tint carved stock faces by the operation that last cut them")
                    .changed()
                {
                    tab.sim_panel.set_stock_display_mode(if by_op {
                        SimStockDisplayMode::ByOperation
                    } else {
                        SimStockDisplayMode::Metallic
                    });
                }
                let mut err_hm = active_stock_mode == SimStockDisplayMode::ErrorHeatmap;
                if ui
                    .add_enabled(
                        tab.sim_panel.show_simulation && tab.sim_panel.show_machined_stock,
                        egui::Checkbox::new(&mut err_hm, "Error Deviation Heatmap"),
                    )
                    .on_hover_text("Color machined stock by signed error against the CAD model (red = gouge, green = in-tolerance, blue = rest stock). Uncheck for faster playback.")
                    .changed()
                {
                    let fallback = tab.sim_panel.non_heatmap_fallback_mode();
                    tab.sim_panel.set_stock_display_mode(if err_hm {
                        SimStockDisplayMode::ErrorHeatmap
                    } else {
                        fallback
                    });
                }
                let mut speed_hm = active_stock_mode == SimStockDisplayMode::CuttingSpeedHeatmap;
                if ui
                    .add_enabled(
                        tab.sim_panel.show_simulation && tab.sim_panel.show_machined_stock,
                        egui::Checkbox::new(&mut speed_hm, "Cutting-Speed Heatmap"),
                    )
                    .on_hover_text("Color machined stock by effective peripheral cutting speed (violet = rubbing, amber = under-speed, green = optimal SFM, red = speed spike)")
                    .changed()
                {
                    let fallback = tab.sim_panel.non_heatmap_fallback_mode();
                    tab.sim_panel.set_stock_display_mode(if speed_hm {
                        SimStockDisplayMode::CuttingSpeedHeatmap
                    } else {
                        fallback
                    });
                }
                let mut finish_hm = active_stock_mode == SimStockDisplayMode::FinishEstimateHeatmap;
                if ui
                    .add_enabled(
                        tab.sim_panel.show_simulation && tab.sim_panel.show_machined_stock,
                        egui::Checkbox::new(&mut finish_hm, "Finish-Estimate Heatmap"),
                    )
                    .on_hover_text("Color machined stock by predicted surface finish / cusp height (teal/green = smooth, yellow = moderate, coral/red = rough, rubbing, or dwell)")
                    .changed()
                {
                    let fallback = tab.sim_panel.non_heatmap_fallback_mode();
                    tab.sim_panel.set_stock_display_mode(if finish_hm {
                        SimStockDisplayMode::FinishEstimateHeatmap
                    } else {
                        fallback
                    });
                }
                ui.add_enabled(
                    tab.sim_panel.show_simulation,
                    egui::Checkbox::new(
                        &mut tab.sim_panel.show_cutter_assembly,
                        "Show 3D Cutter & Holder",
                    ),
                )
                .on_hover_text("Render the spinning cutter, shank, and tool holder at the active timeline position");
            }
        });
    }

    fn draw_post_menu(&mut self, ui: &mut egui::Ui) {
        let has_tab = !self.tab_manager.is_welcome_view();

        ui.menu_button("Post", |ui| {
            if ui
                .add_enabled(has_tab, egui::Button::new("Open G-Code Preview Tab"))
                .on_hover_text("Focus the G-Code Preview & Export pane in the lower dock")
                .on_disabled_hover_text("Open or create a project first")
                .clicked()
            {
                focus_workspace_pane(&mut self.tree, WorkspacePane::GCodePreview);
                ui.close();
            }
            if ui
                .add_enabled(has_tab, egui::Button::new("Export G-Code (.nc / .ngc)..."))
                .on_hover_text(
                    "Run safety-gated G-code post-processing and save the program to disk",
                )
                .on_disabled_hover_text("Open or create a project first")
                .clicked()
            {
                ui.close();
                self.trigger_gcode_export_from_menu();
            }
            if ui
                .add_enabled(has_tab, egui::Button::new("Export All Setups..."))
                .on_hover_text(
                    "Choose an output directory and batch-export sanitized G-code files for every Setup in this project",
                )
                .on_disabled_hover_text("Open or create a project first")
                .clicked()
            {
                ui.close();
                self.trigger_export_all_setups_from_menu();
            }
            ui.menu_button("Post-Processor", |ui| {
                let active_pid = self
                    .tab_manager
                    .active_tab()
                    .or_else(|| self.tab_manager.iter_project_tabs().last())
                    .and_then(|t| t.project().setups.get(t.selection.active_setup_idx))
                    .map(|s| s.post_profile.clone())
                    .filter(|id| !id.is_empty())
                    .unwrap_or_else(|| "grbl".to_string());
                let profiles = self.available_post_profiles_snapshot();
                let active_pname = profiles
                    .iter()
                    .find(|p| p.id.eq_ignore_ascii_case(&active_pid))
                    .map_or_else(|| active_pid.clone(), |p| p.name.clone());
                if ui
                    .button(format!("Current Post ({active_pname})"))
                    .on_hover_text(
                        "Open or focus the Post-Processor document tab for the active Setup's post profile",
                    )
                    .clicked()
                {
                    let _ = self.open_post_editor_tab(Some(&active_pid));
                    ui.close();
                }
                ui.separator();
                egui::ScrollArea::vertical()
                    .id_salt("post_processor_submenu_scroll")
                    .max_height(320.0)
                    .show(ui, |ui| {
                        for p in &profiles {
                            let tag = if p.is_builtin { "[Built-In]" } else { "[Custom]" };
                            let is_cur = p.id.eq_ignore_ascii_case(&active_pid);
                            if ui
                                .selectable_label(is_cur, format!("{} {tag}", p.name))
                                .on_hover_text(format!(
                                    "Open or focus the Post-Processor document tab for '{}'",
                                    p.name
                                ))
                                .clicked()
                            {
                                let _ = self.open_post_editor_tab(Some(&p.id));
                                ui.close();
                            }
                        }
                    });
                ui.separator();
                if ui
                    .button("Load Post File (.post.toml)...")
                    .on_hover_text(
                        "Open an external portable .post.toml file in a Post-Processor document tab",
                    )
                    .clicked()
                {
                    ui.close();
                    self.open_post_file_dialog();
                }
            });
            if let Some(tab) = self.tab_manager.active_tab_mut() {
                ui.separator();
                let proj_dir = tab.active_project_dir().map(Path::to_path_buf);
                tab.gcode_panel.ensure_profiles_loaded(proj_dir.as_deref());
                if tab.selection.active_setup_idx < tab.project().setups.len() {
                    ui.label("Active Setup Post Profile:");
                    let cur_id = tab.project().setups[tab.selection.active_setup_idx]
                        .post_profile
                        .clone();
                    let profiles: Vec<(String, String)> = tab
                        .gcode_panel
                        .available_profiles()
                        .iter()
                        .map(|p| (p.id.clone(), p.name.clone()))
                        .collect();
                    for (pid, pname) in profiles {
                        let is_sel = cur_id.eq_ignore_ascii_case(&pid);
                        if ui
                            .selectable_label(is_sel, &pname)
                            .on_hover_text(format!(
                                "Assign '{pname}' as the G-code post-processor for the active Setup"
                            ))
                            .clicked()
                            && !is_sel
                        {
                            let s_idx = tab.selection.active_setup_idx;
                            if tab
                                .execute_command(ProjectCommand::SetSetupPostProfile {
                                    setup_idx: s_idx,
                                    post_profile: pid,
                                    post_profile_file: None,
                                })
                                .is_ok()
                            {
                                tab.gcode_panel.invalidate_preview();
                            }
                            ui.close();
                        }
                    }
                }
            }
        });
    }

    fn draw_view_menu(&mut self, ui: &mut egui::Ui, _ctx: &egui::Context) {
        let has_tab = !self.tab_manager.is_welcome_view();

        ui.menu_button("View", |ui| {
            if ui
                .button("Reset Default Workspace Layout")
                .on_hover_text("Restore default panel docking sizes and tab positions")
                .clicked()
            {
                self.tree = create_default_workspace_tree();
                ui.close();
            }
            if let Some(tab) = self.tab_manager.active_tab_mut() {
                ui.separator();
                ui.checkbox(
                    &mut tab.highlight.show_toolpaths,
                    "Show 3D Generated Toolpaths",
                )
                .on_hover_text("Toggle visibility of all generated cutting toolpaths in the 3D viewport");
                ui.checkbox(&mut tab.highlight.show_rapids, "Show Rapid Moves (G0)")
                    .on_hover_text("Toggle dashed yellow rapid transit lines (G0) between cuts");
                ui.checkbox(
                    &mut tab.overlay_prefs.show_all_setup_toolpaths,
                    "Show All Operations in Active Setup",
                )
                .on_hover_text("When checked, display toolpaths for every visible operation in the Setup; when unchecked, show only the selected operation");
                ui.separator();
                ui.checkbox(
                    &mut tab.highlight.show_grid,
                    "Show Active Setup WCS XY Grid",
                )
                .on_hover_text("Display the reference coordinate grid on the active Setup's Z = 0 plane");
                ui.checkbox(&mut tab.highlight.show_stock, "Show Translucent Stock")
                    .on_hover_text("Overlay the translucent raw stock bounding block around the part");
                ui.checkbox(&mut tab.highlight.ghost_part, "Ghost Part Translucency")
                    .on_hover_text("Render the 3D CAD solid semi-transparent so internal pockets, holes, and toolpaths remain visible");
                ui.checkbox(
                    &mut tab.overlay_prefs.show_z_planes,
                    "Show Z-Height Planes in Heights Tab",
                )
                .on_hover_text("Render color-coded Clearance, Retract, Top, and Bottom Z planes when editing Heights");
                ui.checkbox(
                    &mut tab.highlight.show_reach_heatmap,
                    "Show Reach / Min-R Heatmap",
                )
                .on_hover_text("Highlight tight internal fillets, blocked narrow slots, and deep pockets exceeding flute or stickout reach");
            }
            if has_tab {
                let mut measure_on = self
                    .tab_manager
                    .active_tab()
                    .is_some_and(|t| t.selection.pick_mode == ViewportPickMode::Measure);
                if ui
                    .checkbox(&mut measure_on, "Measure Tool (M)")
                    .on_hover_text("Click-to-Measure distances, hole diameters, Z depths, and dihedral angles in active Setup WCS")
                    .changed()
                {
                    self.toggle_measure_mode();
                    ui.close();
                }
                ui.separator();
                if ui
                    .button("Toggle Orthographic / Perspective (P)")
                    .on_hover_text("Switch the 3D camera between parallel orthographic and perspective projection")
                    .clicked()
                {
                    if let Some(tab) = self.tab_manager.active_tab_mut() {
                        tab.camera.toggle_projection();
                    }
                    ui.close();
                }
                if ui
                    .button("Fit Model to Viewport (F)")
                    .on_hover_text("Frame the entire CAD model, stock, and sketches cleanly inside the viewport")
                    .clicked()
                {
                    self.fit_scene_to_viewport();
                    ui.close();
                }
                if ui
                    .button("Align View to Active Setup Top (+Z)")
                    .on_hover_text("Orient the camera straight down the active Setup's +Z spindle axis")
                    .clicked()
                {
                    self.align_camera_to_active_setup();
                    ui.close();
                }
            }
            ui.separator();
            if ui
                .button("Appearance & Navigation Settings...")
                .on_hover_text("Configure workspace theme, mouse navigation preset, and orbit mode")
                .clicked()
            {
                self.modals
                    .settings
                    .open_section(SettingsSection::Viewport);
                ui.close();
            }
        });
    }

    fn draw_help_menu(&mut self, ui: &mut egui::Ui) {
        ui.menu_button("Help", |ui| {
            if ui
                .button("Command Palette... (Ctrl+K)")
                .on_hover_text("Search and invoke any ChipCutter action, sample project, or setting by keyboard")
                .clicked()
            {
                self.modals.command_palette.open_fresh();
                ui.close();
            }
            if ui
                .button("Keyboard Shortcuts (F1 / ?)")
                .on_hover_text("View the complete reference of viewport, editing, and simulation hotkeys")
                .clicked()
            {
                self.modals.shortcut_cheatsheet.open = true;
                ui.close();
            }
            ui.separator();
            if ui
                .button("Sample Projects Gallery...")
                .on_hover_text("Browse and load built-in 2D, 3D, V-Carve, mesh, and 4th-axis sample projects")
                .clicked()
            {
                self.modals.sample_gallery.open = true;
                ui.close();
            }
            ui.separator();
            if ui
                .button("About ChipCutter...")
                .on_hover_text("Show ChipCutter version, graphics backend, and open-source licensing details")
                .clicked()
            {
                self.modals.about.open = true;
                ui.close();
            }
        });
    }
}
