//! Phase 47 (`p47-m6`) `GuiDriver` implementations for cross-driver `nesting_patterns_execute` parity
//! (executed through a real headless `ChipCutterApp` instance + `egui` frames with zero
//! `in_process` delegation) and zero-tab Welcome View desktop session initialization.

use std::collections::BTreeMap;

use chip_cad::CadDocument;
use chip_gui::{app::ChipCutterApp, theme::apply_theme};
use chip_machines::{builtin_generic_machine, resolve_machine_definition};
use chip_project::{
    ProjectDocument, ToolpathCache, analyze_project_machinability, validate_project,
};
use chip_sim::SimComputeBackendChoice;

use super::GuiDriver;
use crate::{
    builders::gui_harness::pump_ui_frame,
    driver::{
        in_process::nesting_patterns_ops::{
            assemble_sample_audit_record, build_sheet_nest_outcome, find_setup_idx_p47,
            summarize_composed_setup_parts,
        },
        load_part_cads_from_files,
        nesting_patterns_types::{
            NestingPatternsOutcome, NestingPatternsRequest, P47ClearPatternOutcome,
            P47PatternOutcome, P47RejectedRequestOutcome,
        },
    },
    registry::StepError,
};

const SCREEN: egui::Vec2 = egui::vec2(1280.0, 800.0);

impl GuiDriver {
    pub(super) fn open_welcome_desktop_session_impl(
        &mut self,
        theme: Option<chip_gui::theme::AppTheme>,
    ) -> Result<(egui::Context, ChipCutterApp), StepError> {
        let ctx = egui::Context::default();
        let mut app = ChipCutterApp::new_headless_welcome(&ctx);
        if let Some(t) = theme {
            apply_theme(&ctx, t);
            app.set_theme(&ctx, t);
        }
        Ok((ctx, app))
    }

    fn install_p47_project_into_app(
        &mut self,
        project: &ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        active_setup_idx: usize,
        ft: &mut f64,
    ) -> Result<BTreeMap<String, CadDocument>, StepError> {
        let part_cads = if model_files.is_empty() {
            BTreeMap::new()
        } else {
            load_part_cads_from_files(project, model_files)?
        };
        if !part_cads.is_empty() {
            self.app.install_headless_multimodel_scene(
                project.clone(),
                part_cads.clone(),
                1,
                ToolpathCache::new(8),
                active_setup_idx,
            );
        } else {
            self.app
                .install_headless_project_only(project.clone(), None, active_setup_idx);
        }
        self.app.sim_panel_mut().backend_choice = SimComputeBackendChoice::Cpu;
        *ft += 0.016;
        let _ = pump_ui_frame(&self.ctx, SCREEN, *ft, vec![], |ui| {
            self.app.render_headless_workspace_frame(ui);
        });
        Ok(part_cads)
    }

    pub(super) fn p47_execute_impl(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        req: NestingPatternsRequest,
    ) -> Result<NestingPatternsOutcome, StepError> {
        let mut ft = self.ctx.input(|i| i.time).max(1.0) + 0.016;
        match req {
            NestingPatternsRequest::ApplyPartPattern { setup_id, spec } => {
                let setup_idx = find_setup_idx_p47(project, &setup_id)?;
                let part_cads =
                    self.install_p47_project_into_app(project, model_files, setup_idx, &mut ft)?;
                let rep = self
                    .app
                    .apply_part_pattern_headless(setup_idx, spec)
                    .map_err(|e| StepError::Execution(format!("GUI ApplyPartPattern: {e}")))?;
                ft += 0.016;
                let _ = pump_ui_frame(&self.ctx, SCREEN, ft, vec![], |ui| {
                    self.app.render_headless_workspace_frame(ui);
                });
                *project = self.app.project().clone();
                let (composed_parts, all_outward_normals_valid) =
                    summarize_composed_setup_parts(project, setup_idx, &part_cads)?;
                Ok(NestingPatternsOutcome::PatternApplied(P47PatternOutcome {
                    pattern_id: rep.pattern_id,
                    placements: rep.placements,
                    composed_parts,
                    all_outward_normals_valid,
                }))
            }
            NestingPatternsRequest::ClearPartPattern {
                setup_id,
                pattern_id,
            } => {
                let setup_idx = find_setup_idx_p47(project, &setup_id)?;
                let _ =
                    self.install_p47_project_into_app(project, model_files, setup_idx, &mut ft)?;
                let rep = self
                    .app
                    .remove_part_pattern_headless(setup_idx, pattern_id.as_deref())
                    .map_err(|e| StepError::Execution(format!("GUI RemovePartPattern: {e}")))?;
                ft += 0.016;
                let _ = pump_ui_frame(&self.ctx, SCREEN, ft, vec![], |ui| {
                    self.app.render_headless_workspace_frame(ui);
                });
                *project = self.app.project().clone();
                Ok(NestingPatternsOutcome::PatternCleared(
                    P47ClearPatternOutcome {
                        removed_instance_count: rep.removed_instance_count,
                        remaining_placements: project.setups[setup_idx].part_placements.clone(),
                    },
                ))
            }
            NestingPatternsRequest::AttemptInvalidPartPattern { setup_id, spec } => {
                let setup_idx = find_setup_idx_p47(project, &setup_id)?;
                let _ =
                    self.install_p47_project_into_app(project, model_files, setup_idx, &mut ft)?;
                let before = self.app.setup_part_placements_snapshot(setup_idx);
                let res = self.app.apply_part_pattern_headless(setup_idx, spec);
                let after = self.app.setup_part_placements_snapshot(setup_idx);
                match res {
                    Ok(_) => Ok(NestingPatternsOutcome::Rejected(
                        P47RejectedRequestOutcome {
                            rejected: false,
                            error_message: String::new(),
                            placements_unchanged: before == after,
                        },
                    )),
                    Err(e) => Ok(NestingPatternsOutcome::Rejected(
                        P47RejectedRequestOutcome {
                            rejected: true,
                            error_message: e,
                            placements_unchanged: before == after,
                        },
                    )),
                }
            }
            NestingPatternsRequest::NestSheet { setup_id, spec } => {
                let setup_idx = find_setup_idx_p47(project, &setup_id)?;
                let part_cads =
                    self.install_p47_project_into_app(project, model_files, setup_idx, &mut ft)?;
                let report = self
                    .app
                    .nest_setup_sheet_headless(setup_idx, &spec)
                    .map_err(|e| StepError::Execution(format!("GUI NestSetupSheet: {e}")))?;
                ft += 0.016;
                let _ = pump_ui_frame(&self.ctx, SCREEN, ft, vec![], |ui| {
                    self.app.render_headless_workspace_frame(ui);
                });
                *project = self.app.project().clone();
                Ok(NestingPatternsOutcome::SheetNested(
                    build_sheet_nest_outcome(project, setup_idx, &part_cads, report),
                ))
            }
            NestingPatternsRequest::AttemptInvalidSheetNest { setup_id, spec } => {
                let setup_idx = find_setup_idx_p47(project, &setup_id)?;
                let _ =
                    self.install_p47_project_into_app(project, model_files, setup_idx, &mut ft)?;
                let before = self.app.setup_part_placements_snapshot(setup_idx);
                let res = self.app.nest_setup_sheet_headless(setup_idx, &spec);
                let after = self.app.setup_part_placements_snapshot(setup_idx);
                match res {
                    Ok(_) => Ok(NestingPatternsOutcome::Rejected(
                        P47RejectedRequestOutcome {
                            rejected: false,
                            error_message: String::new(),
                            placements_unchanged: before == after,
                        },
                    )),
                    Err(e) => Ok(NestingPatternsOutcome::Rejected(
                        P47RejectedRequestOutcome {
                            rejected: true,
                            error_message: e,
                            placements_unchanged: before == after,
                        },
                    )),
                }
            }
            NestingPatternsRequest::AuditSample { slug, project_dir } => {
                let part_cads =
                    self.install_p47_project_into_app(project, model_files, 0, &mut ft)?;
                let app_proj = self.app.project();
                let primary_cad = app_proj
                    .primary_part_model()
                    .and_then(|m| part_cads.get(&m.id));
                let machine = resolve_machine_definition(app_proj.effective_machine_id(), None)
                    .unwrap_or_else(|_| builtin_generic_machine());
                let val_report = validate_project(app_proj, project_dir.as_deref(), primary_cad);
                let mach_report = analyze_project_machinability(app_proj, &machine, primary_cad);
                Ok(NestingPatternsOutcome::SampleAudited(
                    assemble_sample_audit_record(
                        &slug,
                        app_proj,
                        &val_report,
                        &mach_report,
                        primary_cad,
                    ),
                ))
            }
        }
    }
}
