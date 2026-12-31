use crate::{
    app::ChipCutterApp,
    panels::{ViewportPickMode, about::APP_VERSION},
};

impl ChipCutterApp {
    pub(crate) fn sync_window_title(&mut self, ctx: &egui::Context) {
        let desired_title = if let Some(tab) = self.tab_manager.active_workspace_tab() {
            if tab.kind() == crate::app::TabKind::GCodeBackplot {
                crate::panels::about::format_window_title(
                    &format!("Backplot — {}", tab.display_title()),
                    false,
                )
            } else {
                crate::panels::about::format_window_title(&tab.display_title(), tab.is_dirty())
            }
        } else {
            format!("ChipCutter v{APP_VERSION}")
        };
        if desired_title != self.session.last_window_title {
            self.session.last_window_title = desired_title.clone();
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(desired_title));
        }
    }

    pub(crate) fn handle_global_shortcuts(&mut self, ctx: &egui::Context) {
        let (
            palette_shortcut,
            settings_shortcut,
            f1_shortcut,
            new_tab_shortcut,
            close_tab_shortcut,
            next_tab_shortcut,
            prev_tab_shortcut,
            gen_shortcut,
            reload_shortcut,
            undo_shortcut,
            redo_shortcut,
            save_shortcut,
            save_as_shortcut,
            open_shortcut,
            quit_shortcut,
            esc_key,
        ) = ctx.input(|i| {
            let cmd = i.modifiers.command || i.modifiers.ctrl;
            (
                cmd && i.key_pressed(egui::Key::K),
                cmd && i.key_pressed(egui::Key::Comma),
                i.key_pressed(egui::Key::F1),
                cmd && !i.modifiers.shift && i.key_pressed(egui::Key::T),
                cmd && !i.modifiers.shift && i.key_pressed(egui::Key::W),
                cmd && !i.modifiers.shift && i.key_pressed(egui::Key::Tab),
                cmd && i.modifiers.shift && i.key_pressed(egui::Key::Tab),
                cmd && i.key_pressed(egui::Key::G),
                cmd && i.key_pressed(egui::Key::R),
                cmd && !i.modifiers.shift && i.key_pressed(egui::Key::Z),
                (cmd && i.key_pressed(egui::Key::Y))
                    || (cmd && i.modifiers.shift && i.key_pressed(egui::Key::Z)),
                cmd && !i.modifiers.shift && i.key_pressed(egui::Key::S),
                cmd && i.modifiers.shift && i.key_pressed(egui::Key::S),
                cmd && i.key_pressed(egui::Key::O),
                cmd && i.key_pressed(egui::Key::Q),
                i.key_pressed(egui::Key::Escape),
            )
        });

        if quit_shortcut {
            self.request_app_close(ctx);
            return;
        }

        if settings_shortcut {
            self.modals.settings.open = !self.modals.settings.open;
            return;
        }

        if palette_shortcut {
            if self.modals.command_palette.open {
                self.modals.command_palette.open = false;
            } else {
                self.modals.command_palette.open_fresh();
            }
            return;
        }
        if f1_shortcut {
            self.modals.shortcut_cheatsheet.open = !self.modals.shortcut_cheatsheet.open;
            return;
        }
        if self.modals.command_palette.open {
            return;
        }

        if open_shortcut {
            self.open_project_dialog(ctx);
        }
        if new_tab_shortcut {
            self.open_new_blank_tab("Untitled Job");
            return;
        }
        if close_tab_shortcut {
            if let Some(id) = self.tab_manager.active_tab_id() {
                self.request_close_tab(id);
            }
            return;
        }
        if next_tab_shortcut {
            let _ = self.cycle_active_tab(1);
            return;
        }
        if prev_tab_shortcut {
            let _ = self.cycle_active_tab(-1);
            return;
        }

        // Everything below operates on the active project tab (no-op in zero-tab Welcome View).
        if self.tab_manager.is_welcome_view() {
            if !ctx.egui_wants_keyboard_input() {
                let typed_question = ctx.input(|i| {
                    i.events
                        .iter()
                        .any(|ev| matches!(ev, egui::Event::Text(t) if t == "?"))
                });
                if typed_question {
                    self.modals.shortcut_cheatsheet.open = !self.modals.shortcut_cheatsheet.open;
                }
            }
            return;
        }

        // Dedicated Backplot Tab shortcuts (suppress CAM-only editing/generation shortcuts)
        if self.tab_manager.active_backplot_tab().is_some() {
            if reload_shortcut {
                let _ = self.reload_active_backplot_from_disk(ctx);
            }
            if esc_key && let Some(bp_tab) = self.tab_manager.active_backplot_tab_mut() {
                if bp_tab.session.worker_in_flight {
                    bp_tab.session.cancel_in_flight();
                    bp_tab
                        .logs
                        .push("Cancelled in-flight backplot verification.".to_string());
                } else if !bp_tab.session.search_query.is_empty() || bp_tab.session.search_has_focus
                {
                    bp_tab.session.clear_search();
                } else if bp_tab.session.active_line.is_some() {
                    bp_tab.session.active_line = None;
                }
            }
            if !ctx.egui_wants_keyboard_input() {
                if ctx.input(|i| !i.modifiers.any() && i.key_pressed(egui::Key::P))
                    && let Some(bp_tab) = self.tab_manager.active_backplot_tab_mut()
                {
                    bp_tab.camera.toggle_projection();
                }
                if ctx.input(|i| !i.modifiers.any() && i.key_pressed(egui::Key::F)) {
                    self.fit_active_backplot_camera();
                }
                let typed_question = ctx.input(|i| {
                    i.events
                        .iter()
                        .any(|ev| matches!(ev, egui::Event::Text(t) if t == "?"))
                });
                if typed_question {
                    self.modals.shortcut_cheatsheet.open = !self.modals.shortcut_cheatsheet.open;
                }
            }
            return;
        }

        if gen_shortcut
            && let Some(setup_idx) = self
                .tab_manager
                .active_tab()
                .map(|t| t.selection.active_setup_idx)
        {
            self.trigger_generate_dirty(Some(setup_idx), None);
        }
        if reload_shortcut {
            self.reload_active_step_model(ctx);
        }
        if undo_shortcut && !ctx.egui_wants_keyboard_input() {
            self.perform_undo();
        }
        if redo_shortcut && !ctx.egui_wants_keyboard_input() {
            self.perform_redo();
        }
        if save_as_shortcut {
            let _ = self.save_active_document_as_dialog();
        } else if save_shortcut {
            let _ = self.save_active_document_dialog();
        }
        if esc_key {
            let mut needs_viewport_sync = false;
            if let Some(tab) = self.tab_manager.active_tab_mut() {
                if tab.selection.sketch_author_start_xy.take().is_some() {
                    // Cancelled first rubber-band click while staying in SketchAuthor tool
                } else if tab.selection.pick_mode != ViewportPickMode::InspectEntity {
                    if tab.selection.pick_mode == ViewportPickMode::Measure {
                        tab.selection.measure_state.reset_all();
                    }
                    tab.selection.pick_mode = ViewportPickMode::InspectEntity;
                    tab.selection.geometry_pick_target =
                        crate::panels::GeometryPickTarget::CuttingArea;
                    tab.selection.editing_shared_avoid_id = None;
                    tab.highlight.preview_tab_marker_wcs = None;
                } else if tab.selection.part_gizmo.active_drag.is_some() {
                    tab.selection.part_gizmo.active_drag = None;
                    tab.selection.part_gizmo.hovered_handle = None;
                    needs_viewport_sync = true;
                } else if tab.selection.part_gizmo.enabled {
                    tab.selection.part_gizmo.enabled = false;
                    tab.selection.part_gizmo.hovered_handle = None;
                    needs_viewport_sync = true;
                } else if tab.workers.dispatcher.is_busy() {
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
                } else if tab.sim_panel.is_busy() {
                    if let Some(d) = tab.sim_panel.cancel_in_flight() {
                        tab.logs.push(format!(
                            "Cancelled in-flight simulation after {}.",
                            chip_project::format_exec_duration(d)
                        ));
                    } else {
                        tab.logs.push("Cancelled in-flight simulation.".to_string());
                    }
                }
            }
            if needs_viewport_sync {
                self.sync_viewport_scene_state();
            }
        }

        if !ctx.egui_wants_keyboard_input() {
            let pick_inspect_ready = self.tab_manager.active_tab().is_some_and(|t| {
                t.selection.pick_mode == ViewportPickMode::InspectEntity
                    && t.selection.sketch_author_start_xy.is_none()
            });
            let (dup_op, move_up, move_down, delete_key) = ctx.input(|i| {
                let cmd = i.modifiers.command || i.modifiers.ctrl;
                (
                    cmd && i.key_pressed(egui::Key::D),
                    cmd && i.key_pressed(egui::Key::ArrowUp),
                    cmd && i.key_pressed(egui::Key::ArrowDown),
                    !cmd && (i.key_pressed(egui::Key::Delete)
                        || (i.key_pressed(egui::Key::Backspace) && pick_inspect_ready)),
                )
            });
            if dup_op {
                self.duplicate_focused_operation();
            }
            if move_up {
                self.move_focused_operation(-1);
            }
            if move_down {
                self.move_focused_operation(1);
            }
            if delete_key {
                self.delete_focused_item();
            }
            if ctx.input(|i| !i.modifiers.any() && i.key_pressed(egui::Key::M)) {
                self.toggle_measure_mode();
            }
            if ctx.input(|i| !i.modifiers.any() && i.key_pressed(egui::Key::P))
                && let Some(tab) = self.tab_manager.active_tab_mut()
            {
                tab.camera.toggle_projection();
            }
            if ctx.input(|i| !i.modifiers.any() && i.key_pressed(egui::Key::F)) {
                self.fit_scene_to_viewport();
            }
            let is_cam_mode = self.tab_manager.active_tab().is_some();
            if is_cam_mode {
                if ctx.input(|i| !i.modifiers.any() && i.key_pressed(egui::Key::G))
                    && self.ensure_gizmo_part_selected()
                {
                    if let Some(tab) = self.tab_manager.active_tab_mut() {
                        tab.selection.part_gizmo.enabled = true;
                        tab.selection.part_gizmo.mode =
                            crate::viewport::gizmos::PartGizmoMode::Translate;
                    }
                    self.sync_viewport_scene_state();
                }
                if ctx.input(|i| !i.modifiers.any() && i.key_pressed(egui::Key::R))
                    && self.ensure_gizmo_part_selected()
                {
                    if let Some(tab) = self.tab_manager.active_tab_mut() {
                        tab.selection.part_gizmo.enabled = true;
                        tab.selection.part_gizmo.mode =
                            crate::viewport::gizmos::PartGizmoMode::Rotate;
                    }
                    self.sync_viewport_scene_state();
                }
            }
            let typed_question = ctx.input(|i| {
                i.events
                    .iter()
                    .any(|ev| matches!(ev, egui::Event::Text(t) if t == "?"))
            });
            if typed_question {
                self.modals.shortcut_cheatsheet.open = !self.modals.shortcut_cheatsheet.open;
            }
        }
    }
}
