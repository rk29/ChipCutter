use chip_cam::OperationKind;

use crate::{
    app::ChipCutterApp,
    layout::{WorkspacePane, focus_workspace_pane},
    theme::ThemeTokens,
    widgets::{IconKind, StatusBadgeKind, icon_button, primary_icon_button, status_badge_icon},
};

#[derive(Clone, Copy)]
enum OpMenuEntry {
    Adaptive2D,
    Standard(OperationKind),
}

impl OpMenuEntry {
    const fn label(self) -> &'static str {
        match self {
            Self::Adaptive2D => "2D Adaptive / Trochoidal Clearing",
            Self::Standard(kind) => kind.label(),
        }
    }

    const fn is_quick_toolbar_op(self) -> bool {
        matches!(
            self,
            Self::Adaptive2D | Self::Standard(OperationKind::Contour2D | OperationKind::VCarve)
        )
    }
}

const OP_CATALOG_GROUPS: &[(&str, &[OpMenuEntry])] = &[
    (
        "2D / 2.5D",
        &[
            OpMenuEntry::Adaptive2D,
            OpMenuEntry::Standard(OperationKind::Facing),
            OpMenuEntry::Standard(OperationKind::Contour2D),
            OpMenuEntry::Standard(OperationKind::Pocket2D),
            OpMenuEntry::Standard(OperationKind::DrillBore),
            OpMenuEntry::Standard(OperationKind::ThreadMill),
            OpMenuEntry::Standard(OperationKind::SlotUndercut),
            OpMenuEntry::Standard(OperationKind::Dovetail),
            OpMenuEntry::Standard(OperationKind::ChamferTrace),
            OpMenuEntry::Standard(OperationKind::VCarve),
        ],
    ),
    (
        "3D Surface",
        &[
            OpMenuEntry::Standard(OperationKind::Adaptive3D),
            OpMenuEntry::Standard(OperationKind::Waterline3D),
            OpMenuEntry::Standard(OperationKind::Parallel3D),
            OpMenuEntry::Standard(OperationKind::Scallop3D),
            OpMenuEntry::Standard(OperationKind::Pencil3D),
            OpMenuEntry::Standard(OperationKind::Deburr3D),
            OpMenuEntry::Standard(OperationKind::Undercut3D),
        ],
    ),
    (
        "4th-Axis Rotary",
        &[
            OpMenuEntry::Standard(OperationKind::Rotary2Linear),
            OpMenuEntry::Standard(OperationKind::Rotary4AxisSim),
        ],
    ),
];

impl ChipCutterApp {
    /// Cancels all in-flight background toolpath generation jobs and appends a formatted entry to
    /// the Activity Log.
    pub(crate) fn cancel_generation_with_log(&mut self) {
        let Some(tab) = self.tab_manager.active_tab_mut() else {
            return;
        };
        let elapsed = tab.workers.dispatcher.batch_elapsed();
        let n = tab.workers.dispatcher.cancel_all();
        if let Some(d) = elapsed {
            tab.logs.push(format!(
                "Cancelled {n} in-flight generation job(s) after {}.",
                chip_project::format_exec_duration(d)
            ));
        } else {
            tab.logs
                .push(format!("Cancelled {n} in-flight generation job(s)."));
        }
    }

    /// Renders the grouped CAM operation-creation menu items shared between the top toolbar `+ Op…`
    /// dropdown and the `Operations` menu bar dropdown.
    pub(crate) fn draw_add_operation_menu_items(
        &mut self,
        ui: &mut egui::Ui,
        include_quick_ops: bool,
    ) {
        for (group_idx, &(heading, entries)) in OP_CATALOG_GROUPS.iter().enumerate() {
            if group_idx > 0 {
                ui.separator();
            }
            ui.label(egui::RichText::new(heading).small().strong());
            for &entry in entries {
                if !include_quick_ops && entry.is_quick_toolbar_op() {
                    continue;
                }
                let label = entry.label();
                let btn_label = if include_quick_ops {
                    format!("+ {label}")
                } else {
                    label.to_string()
                };
                if ui
                    .button(btn_label)
                    .on_hover_text(format!("Add a new {label} operation to the active Setup"))
                    .clicked()
                {
                    match entry {
                        OpMenuEntry::Adaptive2D => self.create_new_adaptive_operation(),
                        OpMenuEntry::Standard(OperationKind::VCarve) => {
                            self.create_new_vcarve_operation();
                        }
                        OpMenuEntry::Standard(kind) => self.add_standard_operation(kind),
                    }
                    ui.close();
                }
            }
        }
    }

    pub(crate) fn draw_top_bars(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.sync_window_title(&ctx);
        self.handle_global_shortcuts(&ctx);
        self.draw_menu_bar(ui, &ctx);
        self.draw_quick_toolbar(ui, &ctx);
        self.draw_project_tab_bar(ui, &ctx);
        self.draw_status_banners(ui, &ctx);
    }

    fn draw_quick_toolbar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if self.tab_manager.active_backplot_tab().is_some() {
            self.draw_backplot_toolbar(ui, ctx);
            return;
        }
        let tok = ThemeTokens::for_theme(self.theme);
        let has_any_tab = !self.tab_manager.is_welcome_view();
        let has_tab = self.tab_manager.active_tab().is_some();
        let (
            has_model,
            can_undo,
            can_redo,
            active_setup_idx,
            active_setup_name,
            gen_busy,
            sim_busy,
            job_progress,
        ) = if let Some(tab) = self.tab_manager.active_tab() {
            (
                tab.assets.model.is_some(),
                tab.doc_session.can_undo(),
                tab.doc_session.can_redo(),
                tab.selection.active_setup_idx,
                tab.project()
                    .setups
                    .get(tab.selection.active_setup_idx)
                    .map_or("Active Setup", |s| s.name.as_str())
                    .to_string(),
                tab.workers.dispatcher.is_busy(),
                tab.sim_panel.is_busy(),
                resolve_toolbar_job_progress(
                    tab.workers.dispatcher.batch_progress(),
                    tab.sim_panel.in_flight_progress(),
                ),
            )
        } else if let Some(mt) = self.tab_manager.active_machine_tab() {
            (
                false,
                mt.can_undo(),
                mt.can_redo(),
                0,
                "Machine Definition".to_string(),
                false,
                false,
                None,
            )
        } else if let Some(pt) = self.tab_manager.active_post_tab() {
            (
                false,
                pt.can_undo(),
                pt.can_redo(),
                0,
                "Post-Processor".to_string(),
                false,
                false,
                None,
            )
        } else {
            (
                false,
                false,
                false,
                0,
                "Active Setup".to_string(),
                false,
                false,
                None,
            )
        };

        egui::Panel::top("chip_toolbar")
            .frame(
                egui::Frame::NONE
                    .fill(tok.toolbar_bg)
                    .stroke(egui::Stroke::new(1.0, tok.border))
                    .inner_margin(egui::Margin::symmetric(8, 5)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 3.0;

                    if icon_button(
                        ui,
                        IconKind::FolderOpen,
                        Some("Open"),
                        "Open .chip.toml Project or .chipz Bundle (Ctrl+O)",
                    )
                    .clicked()
                    {
                        self.open_project_dialog(ctx);
                    }
                    ui.add_enabled_ui(has_any_tab, |ui| {
                        if icon_button(
                            ui,
                            IconKind::Save,
                            Some("Save"),
                            "Save Active Document (Ctrl+S)",
                        )
                        .clicked()
                        {
                            self.save_active_document_dialog();
                        }
                    });
                    ui.add_enabled_ui(has_tab, |ui| {
                        if icon_button(
                            ui,
                            IconKind::BundleZip,
                            Some(".chipz"),
                            "Export Self-Contained Portable Bundle (.chipz)",
                        )
                        .clicked()
                        {
                            self.export_chipz_dialog();
                        }
                    });
                    if icon_button(
                        ui,
                        IconKind::VectorImport,
                        Some("DXF/SVG"),
                        "Import 2D Vector Drawing (.dxf / .svg) or Start Pure-2D Job",
                    )
                    .clicked()
                    {
                        self.modals.vector_import.open = true;
                    }
                    if has_model
                        && icon_button(
                            ui,
                            IconKind::Reload,
                            None,
                            "Associatively Reload Active STEP Model (Ctrl+R)",
                        )
                        .clicked()
                    {
                        self.reload_active_step_model(ctx);
                    }

                    ui.add_enabled_ui(can_undo, |ui| {
                        if icon_button(ui, IconKind::Undo, None, "Undo (Ctrl+Z)").clicked() {
                            self.perform_undo();
                        }
                    });
                    ui.add_enabled_ui(can_redo, |ui| {
                        if icon_button(ui, IconKind::Redo, None, "Redo (Ctrl+Y)").clicked() {
                            self.perform_redo();
                        }
                    });

                    ui.separator();

                    ui.add_enabled_ui(has_tab, |ui| {
                        if icon_button(
                            ui,
                            IconKind::Sketch2D,
                            Some("+ Sketch"),
                            &format!("Create a New 2D Sketch Layer on {active_setup_name} XY"),
                        )
                        .clicked()
                        {
                            self.create_new_setup_xy_sketch();
                        }
                        if icon_button(
                            ui,
                            IconKind::Adaptive2D,
                            Some("+ Adaptive"),
                            &format!(
                                "Add 2D Adaptive / Trochoidal Clearing to {active_setup_name}"
                            ),
                        )
                        .clicked()
                        {
                            self.create_new_adaptive_operation();
                        }
                        if icon_button(
                            ui,
                            IconKind::Contour2D,
                            Some("+ Contour"),
                            &format!("Add 2D Contour / Profile operation to {active_setup_name}"),
                        )
                        .clicked()
                        {
                            self.add_standard_operation(OperationKind::Contour2D);
                        }
                        if icon_button(
                            ui,
                            IconKind::VCarve,
                            Some("+ V-Carve"),
                            &format!(
                                "Add 3D Medial-Axis V-Carve / Inlay operation to {active_setup_name}"
                            ),
                        )
                        .clicked()
                        {
                            self.create_new_vcarve_operation();
                        }
                        ui.menu_button("+ Op...", |ui| {
                            ui.label(
                                egui::RichText::new(format!("Add to {active_setup_name}"))
                                    .small()
                                    .strong()
                                    .color(tok.text_muted),
                            );
                            ui.separator();
                            self.draw_add_operation_menu_items(ui, false);
                        })
                        .response
                        .on_hover_text(format!(
                            "Add another 2.5D, 3D surfacing, or 4th-axis operation to {active_setup_name}"
                        ));
                    });

                    ui.separator();

                    ui.add_enabled_ui(has_tab, |ui| {
                        if gen_busy {
                            if icon_button(
                                ui,
                                IconKind::CancelStop,
                                Some("Cancel"),
                                "Cancel In-Flight Toolpath Generation (Esc)",
                            )
                            .clicked()
                            {
                                self.cancel_generation_with_log();
                            }
                        } else if primary_icon_button(
                            ui,
                            IconKind::Generate,
                            "Generate",
                            "Generate Dirty Toolpaths in Active Setup (Ctrl+G)",
                        )
                        .clicked()
                        {
                            self.trigger_generate_dirty(Some(active_setup_idx), None);
                        }

                        if sim_busy {
                            if icon_button(
                                ui,
                                IconKind::CancelStop,
                                Some("Cancel"),
                                "Cancel In-Flight Simulation (Esc)",
                            )
                            .clicked()
                                && let Some(tab) = self.tab_manager.active_tab_mut()
                            {
                                if let Some(d) = tab.sim_panel.cancel_in_flight() {
                                    tab.logs.push(format!(
                                        "Cancelled in-flight simulation after {}.",
                                        chip_project::format_exec_duration(d)
                                    ));
                                } else {
                                    tab.logs
                                        .push("Cancelled in-flight simulation.".to_string());
                                }
                            }
                        } else if icon_button(
                            ui,
                            IconKind::Simulate,
                            Some("Simulate"),
                            "Run Stock Removal Simulation & 6-Rule Crash/Gouge/Fixture Verification",
                        )
                        .clicked()
                        {
                            focus_workspace_pane(&mut self.tree, WorkspacePane::SimulationTimeline);
                            self.trigger_active_setup_simulation(ctx);
                        }
                        if icon_button(
                            ui,
                            IconKind::PostGCode,
                            Some("Post"),
                            "Open G-Code Preview & Safety-Gated Export",
                        )
                        .clicked()
                        {
                            focus_workspace_pane(&mut self.tree, WorkspacePane::GCodePreview);
                        }

                        if toolbar_progress_bar(ui, job_progress.as_ref()).clicked() && sim_busy {
                            focus_workspace_pane(&mut self.tree, WorkspacePane::SimulationTimeline);
                        }
                    });

                    ui.separator();

                    if icon_button(
                        ui,
                        IconKind::Tool,
                        Some("Tools"),
                        "Open Tool Library & Machine Tools Manager",
                    )
                    .clicked()
                    {
                        let _ = self.open_global_tool_library_tab(None);
                    }

                    // Right-aligned Utility controls (Command Palette & Application Settings)
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        if icon_button(
                            ui,
                            IconKind::Settings,
                            None,
                            "Application Settings (Ctrl+,)",
                        )
                        .clicked()
                        {
                            self.modals.settings.open = true;
                        }

                        ui.separator();

                        if icon_button(
                            ui,
                            IconKind::Search,
                            None,
                            "Open Fuzzy Command Palette (Ctrl+K)",
                        )
                        .clicked()
                        {
                            self.modals.command_palette.open_fresh();
                        }
                    });
                });
            });
    }

    fn draw_backplot_toolbar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let tok = ThemeTokens::for_theme(self.theme);
        let (has_file_path, has_report, in_flight, backend_lbl) =
            if let Some(bp_tab) = self.tab_manager.active_backplot_tab() {
                let backend_str = if let Some(sim) = bp_tab
                    .session
                    .last_report
                    .as_ref()
                    .and_then(|r| r.sim_result.as_ref())
                {
                    if sim.active_backend.is_gpu {
                        "GPU"
                    } else {
                        "CPU"
                    }
                } else {
                    match bp_tab.session.backend_choice {
                        chip_sim::SimComputeBackendChoice::Auto => "Auto",
                        chip_sim::SimComputeBackendChoice::Cpu => "CPU",
                        chip_sim::SimComputeBackendChoice::Gpu => "GPU",
                    }
                };
                (
                    bp_tab.session.file_path.is_some(),
                    bp_tab.session.last_report.is_some(),
                    bp_tab.session.worker_in_flight,
                    backend_str,
                )
            } else {
                (false, false, false, "Auto")
            };

        egui::Panel::top("chip_toolbar")
            .frame(
                egui::Frame::NONE
                    .fill(tok.toolbar_bg)
                    .stroke(egui::Stroke::new(1.0, tok.border))
                    .inner_margin(egui::Margin::symmetric(8, 5)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;

                    if icon_button(
                        ui,
                        IconKind::FolderOpen,
                        Some("Open"),
                        "Open External G-Code File for Backplot",
                    )
                    .clicked()
                    {
                        self.open_gcode_backplot_dialog(ctx);
                    }
                    ui.add_enabled_ui(has_file_path, |ui| {
                        if icon_button(
                            ui,
                            IconKind::Reload,
                            Some("Reload from Disk"),
                            "Reload External G-Code File from Disk (Ctrl+R)",
                        )
                        .clicked()
                            && let Err(err) = self.reload_active_backplot_from_disk(ctx)
                        {
                            self.push_log(format!("Backplot reload error: {err}"));
                        }
                    });

                    ui.separator();

                    if in_flight {
                        if icon_button(
                            ui,
                            IconKind::CancelStop,
                            Some("Cancel"),
                            "Cancel In-Flight Backplot Verification (Esc)",
                        )
                        .clicked()
                            && let Some(bp_tab) = self.tab_manager.active_backplot_tab_mut()
                        {
                            bp_tab.session.cancel_in_flight();
                        }
                    } else if primary_icon_button(
                        ui,
                        IconKind::Simulate,
                        "Re-Verify",
                        "Re-Run External G-Code Backplot & 6-Rule Verification",
                    )
                    .clicked()
                    {
                        self.trigger_backplot_reverify(ctx);
                    }

                    ui.add_enabled_ui(has_report, |ui| {
                        if icon_button(
                            ui,
                            IconKind::Save,
                            Some("Export Report JSON"),
                            "Export Structured Verification Report JSON",
                        )
                        .clicked()
                        {
                            self.export_backplot_report_json_dialog();
                        }
                    });

                    ui.separator();

                    if icon_button(
                        ui,
                        IconKind::FitView,
                        Some("Camera Fit"),
                        "Fit Backplot Stock to Viewport (F)",
                    )
                    .clicked()
                    {
                        self.fit_active_backplot_camera();
                    }

                    crate::widgets::badge_pill(
                        ui,
                        &format!("Engine: {backend_lbl}"),
                        crate::widgets::BadgeTone::Neutral,
                    );

                    ui.separator();

                    if ui
                        .button("Close")
                        .on_hover_text("Close Active Backplot Tab (Ctrl+W)")
                        .clicked()
                    {
                        self.exit_gcode_backplot_mode();
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        if icon_button(
                            ui,
                            IconKind::Settings,
                            None,
                            "Application Settings (Ctrl+,)",
                        )
                        .clicked()
                        {
                            self.modals.settings.open = true;
                        }
                        ui.separator();
                        if icon_button(
                            ui,
                            IconKind::Search,
                            None,
                            "Open Fuzzy Command Palette (Ctrl+K)",
                        )
                        .clicked()
                        {
                            self.modals.command_palette.open_fresh();
                        }
                    });
                });
            });
    }

    fn draw_status_banners(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let Some(tab) = self.tab_manager.active_tab() else {
            return;
        };
        let external_step_modified = tab.session.external_step_modified;
        let reload_banner = tab.session.last_reload_banner.clone();

        let tok = ThemeTokens::for_theme(self.theme);
        if external_step_modified {
            egui::Panel::top("chip_external_step_banner")
                .frame(
                    egui::Frame::NONE
                        .fill(tok.dirty_bg)
                        .stroke(egui::Stroke::new(1.0, tok.dirty_border))
                        .inner_margin(egui::Margin::symmetric(10, 4)),
                )
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        status_badge_icon(ui, StatusBadgeKind::Dirty, None);
                        ui.colored_label(
                            tok.dirty_fg,
                            "External STEP file updated on disk - CAD revision change detected.",
                        );
                        if ui
                            .small_button("Reload & Re-Match (Ctrl+R)")
                            .on_hover_text("Reload the modified STEP model from disk and associatively re-bind CAM faces and edges")
                            .clicked()
                        {
                            self.reload_active_step_model(ctx);
                        }
                        if ui
                            .small_button("Dismiss")
                            .on_hover_text("Hide this file-change notification without reloading")
                            .clicked()
                            && let Some(tab) = self.tab_manager.active_tab_mut()
                        {
                            tab.session.external_step_modified = false;
                        }
                    });
                });
        }

        if let Some((msg, has_warn)) = reload_banner {
            let (bg, border, fg, badge) = if has_warn {
                (
                    tok.warn_bg,
                    tok.warn_border,
                    tok.warn_fg,
                    StatusBadgeKind::NeedsRepick,
                )
            } else {
                (
                    tok.clean_bg,
                    tok.clean_border,
                    tok.clean_fg,
                    StatusBadgeKind::Clean,
                )
            };
            egui::Panel::top("chip_reload_summary_banner")
                .frame(
                    egui::Frame::NONE
                        .fill(bg)
                        .stroke(egui::Stroke::new(1.0, border))
                        .inner_margin(egui::Margin::symmetric(10, 4)),
                )
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        status_badge_icon(ui, badge, None);
                        ui.colored_label(fg, &msg);
                        if ui
                            .small_button("Regenerate Dirty (Ctrl+G)")
                            .on_hover_text("Recompute all toolpaths invalidated by the CAD reload and refresh simulation")
                            .clicked()
                        {
                            if let Some(tab) = self.tab_manager.active_tab_mut() {
                                tab.overlay_prefs.auto_sim_after_gen = true;
                            }
                            self.trigger_generate_dirty(None, None);
                        }
                        if ui
                            .small_button("Dismiss")
                            .on_hover_text("Close this reload summary banner")
                            .clicked()
                            && let Some(tab) = self.tab_manager.active_tab_mut()
                        {
                            tab.session.last_reload_banner = None;
                        }
                    });
                });
        }
    }
}

/// Consolidated progress state rendered in the single small toolbar progress bar next to
/// `[Generate]`, `[Simulate]`, and `[Post]`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ToolbarJobProgress {
    pub fraction: f32,
    pub percent: u8,
    pub tooltip: String,
}

/// Selects the active progress snapshot to display in the single toolbar progress bar.
pub(crate) fn resolve_toolbar_job_progress(
    gen_prog: Option<chip_project::GenerationProgressSnapshot>,
    sim_prog: Option<chip_sim::SimProgressSnapshot>,
) -> Option<ToolbarJobProgress> {
    if let Some(prog) = sim_prog {
        let pct = prog.percent_rounded();
        Some(ToolbarJobProgress {
            fraction: prog.fraction.clamp(0.0, 1.0),
            percent: pct,
            tooltip: format!("Simulation running: {pct}% ({})", prog.stage.label()),
        })
    } else if let Some(prog) = gen_prog {
        let pct = prog.percent_rounded();
        let tooltip = if prog.total > 0 {
            format!(
                "Generating toolpaths: {}/{} ({pct}%)",
                prog.completed, prog.total
            )
        } else {
            format!("Generating toolpaths: {pct}%")
        };
        Some(ToolbarJobProgress {
            fraction: prog.fraction.clamp(0.0, 1.0),
            percent: pct,
            tooltip,
        })
    } else {
        None
    }
}

/// Renders a single compact progress bar next to `[Generate] [Simulate] [Post]` on the top bar.
fn toolbar_progress_bar(
    ui: &mut egui::Ui,
    progress: Option<&ToolbarJobProgress>,
) -> egui::Response {
    let tok = ThemeTokens::from_ui(ui);
    let size = egui::Vec2::new(56.0, 20.0);
    let sense = if progress.is_some() {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(size, sense);

    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let radius = egui::CornerRadius::same(4);
        painter.rect(
            rect,
            radius,
            tok.card_bg,
            egui::Stroke::new(1.0, tok.border),
            egui::StrokeKind::Inside,
        );

        if let Some(prog) = progress {
            let frac = prog.fraction.clamp(0.0, 1.0);
            let inner = rect.shrink(1.0);
            let fill_w = (inner.width() * frac).clamp(0.0, inner.width());
            let fill_rect =
                egui::Rect::from_min_size(inner.min, egui::Vec2::new(fill_w, inner.height()));
            if fill_w > 0.5 {
                painter.rect_filled(fill_rect, egui::CornerRadius::same(3), tok.accent);
            }

            let label = format!("{}%", prog.percent);
            let font = egui::FontId::proportional(11.5);
            let unfilled_rect = egui::Rect::from_min_max(
                egui::Pos2::new(fill_rect.right(), inner.top()),
                inner.max,
            );
            if unfilled_rect.width() > 0.5 {
                painter.with_clip_rect(unfilled_rect).text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    &label,
                    font.clone(),
                    tok.text_primary,
                );
            }
            if fill_rect.width() > 0.5 {
                painter.with_clip_rect(fill_rect).text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    &label,
                    font,
                    tok.accent_on_fg,
                );
            }
        }
    }

    let tip = progress.map_or("Progress for Generate, Simulate, and Post", |p| {
        p.tooltip.as_str()
    });
    resp.on_hover_text(tip)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use chip_project::GenerationProgressSnapshot;
    use chip_sim::{SimProgressSnapshot, SimProgressStage};

    use super::{resolve_toolbar_job_progress, toolbar_progress_bar};

    #[test]
    fn resolve_toolbar_job_progress_handles_idle_generation_and_simulation() {
        assert!(resolve_toolbar_job_progress(None, None).is_none());

        let gen_snap = GenerationProgressSnapshot {
            completed: 2,
            total: 4,
            fraction: 0.5,
        };
        let gen_prog = resolve_toolbar_job_progress(Some(gen_snap), None).expect("gen progress");
        assert_eq!(gen_prog.percent, 50);
        assert!((gen_prog.fraction - 0.5).abs() < 1e-6);
        assert!(gen_prog.tooltip.contains("2/4"));
        assert!(gen_prog.tooltip.contains("50%"));

        let sim_snap = SimProgressSnapshot {
            fraction: 0.73,
            percent: 73.0,
            stage: SimProgressStage::Sweeping,
        };
        let sim_prog = resolve_toolbar_job_progress(None, Some(sim_snap)).expect("sim progress");
        assert_eq!(sim_prog.percent, 73);
        assert!((sim_prog.fraction - 0.73).abs() < 1e-6);
        assert!(sim_prog.tooltip.contains("73%"));
        assert!(
            sim_prog
                .tooltip
                .contains(SimProgressStage::Sweeping.label())
        );
    }

    #[test]
    fn toolbar_progress_bar_renders_idle_and_active_states_without_panic() {
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::Vec2::new(320.0, 100.0),
            )),
            ..Default::default()
        };
        let active = resolve_toolbar_job_progress(
            None,
            Some(SimProgressSnapshot {
                fraction: 0.42,
                percent: 42.0,
                stage: SimProgressStage::Sweeping,
            }),
        );
        let mut out = ctx.run_ui(input, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.horizontal(|ui| {
                    let _ = toolbar_progress_bar(ui, None);
                    let _ = toolbar_progress_bar(ui, active.as_ref());
                });
            });
        });
        out.textures_delta.clear();
        assert!(
            !out.shapes.is_empty(),
            "expected toolbar progress bar to paint track, fill, and percentage text"
        );
    }
}
