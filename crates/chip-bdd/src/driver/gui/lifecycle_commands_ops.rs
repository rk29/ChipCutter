//! Phase 53 (`p53-m5`) `GuiDriver` implementations driving real rendered `ChipCutterApp` UI panes
//! (`WorkspacePane::CamBrowser`, `WorkspacePane::Inspector`), typed GUI command execution, and
//! live `ProjectSession` Undo without bypassing the active tab's `doc_session`.

use std::sync::Arc;

use chip_cad::CadDocument;
use chip_gui::{WorkspacePane, panels::InspectorFocus};
use chip_project::{ProjectCommand, ProjectDocument, ToolpathCache};

use super::GuiDriver;
use crate::{
    builders::gui_harness::{
        click_primary, collect_texts, find_text_rect, find_text_rect_containing, key_press,
        pump_ui_frame,
    },
    driver::lifecycle_commands_types::{
        LifecycleCommandOutcome, LifecycleCommandRequest, P53FaultRejectionObs, snapshot_setup_list,
    },
    registry::StepError,
    steps::params::{OpLifecycleChange, SetupLifecycleFault},
};

const BROWSER_SCREEN: egui::Vec2 = egui::vec2(420.0, 1200.0);
const INSPECTOR_SCREEN: egui::Vec2 = egui::vec2(520.0, 1200.0);

fn click_secondary(pos: egui::Pos2) -> Vec<egui::Event> {
    vec![
        egui::Event::PointerMoved(pos),
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Secondary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        },
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Secondary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        },
    ]
}

fn shapes_texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<String> {
    let mut out = Vec::new();
    for cs in shapes {
        collect_texts(&cs.shape, &mut out);
    }
    out
}

fn find_setup_name_input_pos(
    shapes: &[egui::epaint::ClippedShape],
    current_name: &str,
) -> Result<egui::Pos2, StepError> {
    if let Some(rect) = find_text_rect(shapes, current_name) {
        return Ok(rect.center());
    }
    if let Some(lbl) = find_text_rect(shapes, "Setup Name") {
        return Ok(egui::pos2(lbl.right() + 70.0, lbl.center().y));
    }
    Err(StepError::Assertion(format!(
        "Setup Inspector missing 'Setup Name' editor for '{current_name}' (rendered: {:?})",
        shapes_texts(shapes)
    )))
}

impl GuiDriver {
    fn ensure_p53_scene_installed(
        &mut self,
        project: &ProjectDocument,
        cad_doc: Option<&CadDocument>,
        cad_revision: u64,
        cache: &ToolpathCache,
    ) {
        if self.dirty_live_gui_state {
            return;
        }
        if let Some(cad) = cad_doc {
            self.app.install_headless_scene(
                project.clone(),
                Arc::new(cad.clone()),
                cad_revision,
                cache.clone(),
                0,
            );
        } else {
            self.app
                .install_headless_project_only(project.clone(), None, 0);
        }
        self.dirty_live_gui_state = true;
    }

    fn pump_browser_context_action(
        &mut self,
        row_needle: &str,
        menu_item: &str,
    ) -> Result<(), StepError> {
        let mut t = 1.0_f64;
        let shapes = pump_ui_frame(&self.ctx, BROWSER_SCREEN, t, vec![], |ui| {
            self.app
                .render_headless_single_pane(ui, WorkspacePane::CamBrowser);
        });
        let row_rect = find_text_rect_containing(&shapes, row_needle).ok_or_else(|| {
            StepError::Assertion(format!(
                "Project Browser missing row '{row_needle}' (rendered: {:?})",
                shapes_texts(&shapes)
            ))
        })?;
        t += 0.05;
        let _ = pump_ui_frame(
            &self.ctx,
            BROWSER_SCREEN,
            t,
            click_secondary(row_rect.center()),
            |ui| {
                self.app
                    .render_headless_single_pane(ui, WorkspacePane::CamBrowser);
            },
        );
        t += 0.05;
        let menu_shapes = pump_ui_frame(&self.ctx, BROWSER_SCREEN, t, vec![], |ui| {
            self.app
                .render_headless_single_pane(ui, WorkspacePane::CamBrowser);
        });
        let item_rect = find_text_rect(&menu_shapes, menu_item).ok_or_else(|| {
            StepError::Assertion(format!(
                "Project Browser context menu missing '{menu_item}' for '{row_needle}' (rendered: {:?})",
                shapes_texts(&menu_shapes)
            ))
        })?;
        t += 0.05;
        let _ = pump_ui_frame(
            &self.ctx,
            BROWSER_SCREEN,
            t,
            click_primary(item_rect.center()),
            |ui| {
                self.app
                    .render_headless_single_pane(ui, WorkspacePane::CamBrowser);
            },
        );
        t += 0.05;
        let _ = pump_ui_frame(&self.ctx, BROWSER_SCREEN, t, vec![], |ui| {
            self.app
                .render_headless_single_pane(ui, WorkspacePane::CamBrowser);
        });
        Ok(())
    }

    fn drive_setup_inspector_rename(
        &mut self,
        setup_idx: usize,
        typed_name: &str,
    ) -> Result<Vec<String>, StepError> {
        let current_name = self
            .app
            .project()
            .setups
            .get(setup_idx)
            .map(|s| s.name.clone())
            .ok_or_else(|| StepError::MissingState(format!("GUI setup #{setup_idx}")))?;
        self.app.set_active_setup_idx(setup_idx);
        self.app
            .set_inspector_focus(InspectorFocus::Setup { setup_idx });

        let mut t = 2.0_f64;
        let shapes = pump_ui_frame(&self.ctx, INSPECTOR_SCREEN, t, vec![], |ui| {
            self.app
                .render_headless_single_pane(ui, WorkspacePane::Inspector);
        });
        let input_pos = find_setup_name_input_pos(&shapes, &current_name)?;

        t += 0.05;
        let _ = pump_ui_frame(
            &self.ctx,
            INSPECTOR_SCREEN,
            t,
            click_primary(input_pos),
            |ui| {
                self.app
                    .render_headless_single_pane(ui, WorkspacePane::Inspector);
            },
        );
        t += 0.05;
        let mut events = vec![
            key_press(egui::Key::A, egui::Modifiers::COMMAND),
            key_press(egui::Key::Backspace, egui::Modifiers::NONE),
        ];
        if !typed_name.is_empty() {
            events.push(egui::Event::Text(typed_name.to_string()));
        }
        events.push(key_press(egui::Key::Enter, egui::Modifiers::NONE));
        let _ = pump_ui_frame(&self.ctx, INSPECTOR_SCREEN, t, events, |ui| {
            self.app
                .render_headless_single_pane(ui, WorkspacePane::Inspector);
        });
        t += 0.05;
        let after = pump_ui_frame(&self.ctx, INSPECTOR_SCREEN, t, vec![], |ui| {
            self.app
                .render_headless_single_pane(ui, WorkspacePane::Inspector);
        });
        Ok(shapes_texts(&after))
    }

    pub(super) fn p53_execute_impl(
        &mut self,
        project: &mut ProjectDocument,
        cad_doc: Option<&CadDocument>,
        cad_revision: u64,
        cache: &ToolpathCache,
        req: LifecycleCommandRequest,
    ) -> Result<LifecycleCommandOutcome, StepError> {
        match req {
            LifecycleCommandRequest::Undo => self.p53_gui_undo(project),
            LifecycleCommandRequest::AddSetup => {
                self.ensure_p53_scene_installed(project, cad_doc, cad_revision, cache);
                self.p53_gui_add_setup(project)
            }
            LifecycleCommandRequest::DuplicateSetup { setup_idx } => {
                self.ensure_p53_scene_installed(project, cad_doc, cad_revision, cache);
                self.p53_gui_duplicate_setup(project, setup_idx)
            }
            LifecycleCommandRequest::RemoveSetup { setup_idx } => {
                self.ensure_p53_scene_installed(project, cad_doc, cad_revision, cache);
                self.p53_gui_remove_setup(project, setup_idx)
            }
            LifecycleCommandRequest::RenameSetup {
                setup_idx,
                new_name,
            } => {
                self.ensure_p53_scene_installed(project, cad_doc, cad_revision, cache);
                self.p53_gui_rename_setup(project, setup_idx, &new_name)
            }
            LifecycleCommandRequest::ApplyUpstreamOpLifecycle {
                setup_idx,
                upstream_op_idx,
                rest_op_idx,
                change,
            } => {
                self.ensure_p53_scene_installed(project, cad_doc, cad_revision, cache);
                self.p53_gui_upstream_op_lifecycle(
                    project,
                    setup_idx,
                    upstream_op_idx,
                    rest_op_idx,
                    change,
                )
            }
            LifecycleCommandRequest::SubmitInvalidSetupFault { fault } => {
                self.ensure_p53_scene_installed(project, cad_doc, cad_revision, cache);
                self.p53_gui_invalid_fault(project, fault)
            }
        }
    }

    fn p53_gui_add_setup(
        &mut self,
        project: &mut ProjectDocument,
    ) -> Result<LifecycleCommandOutcome, StepError> {
        self.app
            .execute_project_command_headless(ProjectCommand::AddSetup {
                name: None,
                work_offset: None,
                explicit_id: None,
                post_profile: None,
            })
            .map_err(|e| StepError::Execution(format!("GUI AddSetup failed: {e}")))?;
        let new_idx = self.app.project().setups.len().saturating_sub(1);
        let s = &self.app.project().setups[new_idx];
        let outcome = LifecycleCommandOutcome::SetupAdded {
            setup_idx: new_idx,
            setup_id: s.id.clone(),
            wcs_slot: s.wcs_slot,
        };
        *project = self.app.project().clone();
        Ok(outcome)
    }

    fn p53_gui_duplicate_setup(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
    ) -> Result<LifecycleCommandOutcome, StepError> {
        let setup_name = self
            .app
            .project()
            .setups
            .get(setup_idx)
            .map(|s| s.name.clone())
            .ok_or_else(|| StepError::MissingState(format!("GUI setup #{setup_idx}")))?;
        self.pump_browser_context_action(&setup_name, "Duplicate Setup")?;
        let new_idx = setup_idx + 1;
        let s = self.app.project().setups.get(new_idx).ok_or_else(|| {
            StepError::Assertion("GUI Duplicate Setup did not insert setup".into())
        })?;
        let outcome = LifecycleCommandOutcome::SetupDuplicated {
            source_idx: setup_idx,
            setup_idx: new_idx,
            setup_id: s.id.clone(),
            wcs_slot: s.wcs_slot,
        };
        *project = self.app.project().clone();
        Ok(outcome)
    }

    fn p53_gui_remove_setup(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
    ) -> Result<LifecycleCommandOutcome, StepError> {
        let (removed_id, setup_name) = self
            .app
            .project()
            .setups
            .get(setup_idx)
            .map(|s| (s.id.clone(), s.name.clone()))
            .ok_or_else(|| StepError::MissingState(format!("GUI setup #{setup_idx}")))?;
        self.pump_browser_context_action(&setup_name, "Delete Setup")?;
        let remaining_setups = self.app.project().setups.len();
        *project = self.app.project().clone();
        Ok(LifecycleCommandOutcome::SetupRemoved {
            removed_id,
            remaining_setups,
        })
    }

    fn p53_gui_rename_setup(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        new_name: &str,
    ) -> Result<LifecycleCommandOutcome, StepError> {
        let _texts = self.drive_setup_inspector_rename(setup_idx, new_name)?;
        let actual_name = self
            .app
            .project()
            .setups
            .get(setup_idx)
            .map(|s| s.name.clone())
            .ok_or_else(|| StepError::MissingState(format!("GUI setup #{setup_idx}")))?;
        *project = self.app.project().clone();
        Ok(LifecycleCommandOutcome::SetupRenamed {
            setup_idx,
            new_name: actual_name,
        })
    }

    fn p53_gui_upstream_op_lifecycle(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        upstream_op_idx: usize,
        rest_op_idx: usize,
        change: OpLifecycleChange,
    ) -> Result<LifecycleCommandOutcome, StepError> {
        let (up_id, up_name, rest_op_id) =
            {
                let setup =
                    self.app.project().setups.get(setup_idx).ok_or_else(|| {
                        StepError::MissingState(format!("GUI setup #{setup_idx}"))
                    })?;
                let up = setup
                    .operations
                    .get(upstream_op_idx)
                    .ok_or_else(|| StepError::MissingState(format!("GUI op #{upstream_op_idx}")))?;
                let rest = setup.operations.get(rest_op_idx).ok_or_else(|| {
                    StepError::MissingState(format!("GUI rest op #{rest_op_idx}"))
                })?;
                (up.id.clone(), up.name.clone(), rest.id.clone())
            };

        match change {
            OpLifecycleChange::ReorderAfterRest => {
                self.app
                    .execute_project_command_headless(ProjectCommand::ReorderOperation {
                        setup_idx,
                        from_idx: upstream_op_idx,
                        to_slot: rest_op_idx + 1,
                    })
                    .map_err(|e| {
                        StepError::Execution(format!("GUI ReorderOperation failed: {e}"))
                    })?;
            }
            OpLifecycleChange::SuppressOperation => {
                self.app
                    .suppress_operation_headless(setup_idx, &up_id)
                    .map_err(|e| StepError::Execution(format!("GUI suppress op failed: {e}")))?;
            }
            OpLifecycleChange::DuplicateOperation => {
                let row_label = format!("{}. {up_name}", upstream_op_idx + 1);
                self.pump_browser_context_action(&row_label, "Duplicate (Ctrl+D)")?;
            }
            OpLifecycleChange::RemoveOperation => {
                let row_label = format!("{}. {up_name}", upstream_op_idx + 1);
                self.pump_browser_context_action(&row_label, "Delete (Del)")?;
            }
        }

        *project = self.app.project().clone();
        Ok(LifecycleCommandOutcome::UpstreamOpChanged { change, rest_op_id })
    }

    fn p53_gui_invalid_fault(
        &mut self,
        project: &mut ProjectDocument,
        fault: SetupLifecycleFault,
    ) -> Result<LifecycleCommandOutcome, StepError> {
        let setups_before = snapshot_setup_list(self.app.project());
        let (rejected, error_message) = match fault {
            SetupLifecycleFault::BlankSetupName => {
                let texts = self.drive_setup_inspector_rename(0, "   ")?;
                let err_banner = texts
                    .iter()
                    .find(|t| t.to_ascii_lowercase().contains("empty"))
                    .cloned();
                match err_banner {
                    Some(msg) => (true, msg),
                    None => (
                        false,
                        format!(
                            "Setup Inspector did not render empty-name error (rendered: {texts:?})"
                        ),
                    ),
                }
            }
            SetupLifecycleFault::OutOfRangeSetupIndex => {
                match self
                    .app
                    .execute_project_command_headless(ProjectCommand::RenameSetup {
                        setup_idx: self.app.project().setups.len() + 5,
                        name: "Out Of Range Setup".to_string(),
                    }) {
                    Ok(out) => (false, format!("unexpectedly succeeded: {out:?}")),
                    Err(e) => (true, e.to_string()),
                }
            }
            SetupLifecycleFault::RemovingLastSetup => {
                match self
                    .app
                    .execute_project_command_headless(ProjectCommand::RemoveSetup { setup_idx: 0 })
                {
                    Ok(out) => (false, format!("unexpectedly succeeded: {out:?}")),
                    Err(e) => (true, e.to_string()),
                }
            }
        };
        *project = self.app.project().clone();
        let setups_after = snapshot_setup_list(project);
        Ok(LifecycleCommandOutcome::InvalidSetupRejected(
            P53FaultRejectionObs {
                fault,
                rejected,
                error_message,
                setups_before,
                setups_after,
            },
        ))
    }

    fn p53_gui_undo(
        &mut self,
        project: &mut ProjectDocument,
    ) -> Result<LifecycleCommandOutcome, StepError> {
        let undone = self.app.undo_headless();
        if !undone {
            return Err(StepError::Assertion(
                "GUI Undo stack was unexpectedly empty".to_string(),
            ));
        }
        *project = self.app.project().clone();
        Ok(LifecycleCommandOutcome::Undone {
            label: Some("GUI Undo".to_string()),
        })
    }
}
