//! Measurement, reach analysis, machinability advisor, feeds & speeds, material presets,
//! post/machine profile guards, and global tool catalog headless GUI actions.

use std::path::Path;

use chip_cad::{CadDocument, FaceId, MeasurementResult};
use chip_cam::{MachinabilitySeverity, OperationKind, ReachAnalysisResult};
use chip_gui::{
    app::headless_api::HeadlessFeedsEval, panels::project_properties::ProjectPropertiesActions,
};
use chip_machines::{MachineDefinition, MachineStorageError};
use chip_post::{PostError, PostProfile};
use chip_project::{ProjectDocument, ProjectMachinabilityReport, ToolpathCache};
use chip_tools::{CutterGeometry, ProjectMaterialSelection, Tool, ToolId};

use crate::{
    builders::gui_harness::new_headless_app,
    driver::{
        DriverAdvisorFixOutcome, DriverFeedsCalcRequest, DriverFeedsCalcResult,
        DriverGlobalToolCatalogView, DriverGlobalToolEntry, DriverMachineProfileAction,
        DriverPostProfileAction, gui::GuiDriver,
    },
    registry::StepError,
};

impl GuiDriver {
    pub(super) fn analyze_machinability_impl(
        &mut self,
        project: &ProjectDocument,
        machine: &MachineDefinition,
        cad_doc: Option<&CadDocument>,
    ) -> Result<ProjectMachinabilityReport, StepError> {
        if let Some(doc) = cad_doc {
            self.install_scene_for_driver(project, doc, 1, &ToolpathCache::new(16), 0);
        } else {
            self.app
                .install_headless_project_only(project.clone(), None, 0);
        }
        Ok(self.app.analyze_machinability_headless(Some(machine)))
    }

    pub(super) fn measure_single_bore_impl(
        &mut self,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        face_id: FaceId,
    ) -> Result<MeasurementResult, StepError> {
        self.load_cad_for_measure(cad_doc, model_bytes)?;
        self.app
            .measure_brep_face_headless(face_id)
            .map_err(StepError::Execution)
    }

    pub(super) fn measure_bore_pair_impl(
        &mut self,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        face_a: FaceId,
        face_b: FaceId,
    ) -> Result<MeasurementResult, StepError> {
        self.measure_face_pair_impl(cad_doc, model_bytes, face_a, face_b)
    }

    pub(super) fn measure_face_pair_impl(
        &mut self,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        face_a: FaceId,
        face_b: FaceId,
    ) -> Result<MeasurementResult, StepError> {
        self.load_cad_for_measure(cad_doc, model_bytes)?;
        self.app
            .measure_brep_face_pair_headless(face_a, face_b)
            .map_err(StepError::Execution)
    }

    pub(super) fn analyze_tool_reach_impl(
        &mut self,
        project: &ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        _model_bytes: Option<(&str, &[u8])>,
        tool: &Tool,
    ) -> Result<ReachAnalysisResult, StepError> {
        self.install_scene_for_driver(project, cad_doc, 1, &ToolpathCache::new(16), setup_idx);
        self.app
            .run_reach_analysis_headless(setup_idx, tool)
            .map_err(|e| StepError::Execution(format!("GUI reach analysis failed: {e}")))
    }

    pub(super) fn apply_machinability_fixes_impl(
        &mut self,
        project: &mut ProjectDocument,
        machine: &MachineDefinition,
        cad_doc: Option<&CadDocument>,
        _model_bytes: Option<(&str, &[u8])>,
        apply_all: bool,
    ) -> Result<DriverAdvisorFixOutcome, StepError> {
        if let Some(doc) = cad_doc {
            self.install_scene_for_driver(project, doc, 1, &ToolpathCache::new(16), 0);
        } else {
            self.app
                .install_headless_project_only(project.clone(), None, 0);
        }

        let before = self.app.analyze_machinability_headless(Some(machine));
        let mut applied_count = 0usize;
        let mut current = before.clone();

        for _pass in 0..4 {
            let mut applied_in_pass = 0usize;
            for s_rep in &current.setups {
                let Some(setup_idx) = self
                    .app
                    .project()
                    .setups
                    .iter()
                    .position(|s| s.id == s_rep.setup_id)
                else {
                    continue;
                };
                for op_rep in &s_rep.operations {
                    if op_rep.suppressed {
                        continue;
                    }
                    let Some(op_idx) = self.app.project().setups[setup_idx]
                        .operations
                        .iter()
                        .position(|o| o.id == op_rep.op_id)
                    else {
                        continue;
                    };
                    if let Some(finding) = op_rep.findings.iter().find(|f| {
                        (apply_all || f.severity == MachinabilitySeverity::Critical)
                            && f.suggested_fix.is_some()
                    }) && let Some(ref fix) = finding.suggested_fix
                        && self
                            .app
                            .apply_machinability_fix_headless(setup_idx, op_idx, fix)
                            .is_ok()
                    {
                        applied_in_pass += 1;
                        applied_count += 1;
                    }
                }
            }
            if applied_in_pass == 0 {
                break;
            }
            current = self.app.analyze_machinability_headless(Some(machine));
        }

        *project = self.app.project().clone();
        Ok(DriverAdvisorFixOutcome {
            before,
            after: current,
            applied_count,
        })
    }

    pub(super) fn calculate_feeds_and_speeds_impl(
        &mut self,
        req: &DriverFeedsCalcRequest,
    ) -> Result<DriverFeedsCalcResult, StepError> {
        let HeadlessFeedsEval {
            preset_after_vc_lock,
            preset_after_vc_unlock,
            preset_after_rpm,
            preset_after_fz,
            preset_after_vf,
            thinning_hint,
            no_thinning_hint,
            adaptive_feed,
        } = self.app.evaluate_coupled_preset_headless(
            req.diameter_mm,
            req.flutes,
            req.vc_initial_m_min,
            req.fz_initial_mm_tooth,
            req.vc_updated_m_min,
            req.rpm_updated,
            req.fz_updated_mm_tooth,
            req.vf_updated_mm_min,
            req.stepover_mm,
        );
        Ok(DriverFeedsCalcResult {
            preset_after_vc_lock,
            preset_after_vc_unlock,
            preset_after_rpm,
            preset_after_fz,
            preset_after_vf,
            thinning_hint,
            no_thinning_hint,
            adaptive_feed,
        })
    }

    pub(super) fn match_material_preset_impl(
        &mut self,
        tool: &Tool,
        material_id: &str,
    ) -> Result<Option<String>, StepError> {
        Ok(self.app.match_tool_preset_headless(tool, material_id))
    }

    pub(super) fn run_post_profile_action_impl(
        &mut self,
        config_dir: &Path,
        action: DriverPostProfileAction<'_>,
    ) -> Result<Result<(), PostError>, StepError> {
        let res = match action {
            DriverPostProfileAction::Clone {
                source,
                target_id,
                target_name,
            } => self
                .app
                .clone_post_profile_headless(&source.id, target_id, target_name, config_dir)
                .and_then(|cloned| {
                    self.app
                        .save_post_profile_headless(&cloned, config_dir)
                        .map(|_| ())
                }),
            DriverPostProfileAction::EditCoordDecimals {
                profile,
                coord_decimals,
            } => {
                let mut edited = profile.clone();
                edited.coord_decimals = coord_decimals;
                self.app
                    .save_post_profile_headless(&edited, config_dir)
                    .map(|_| ())
            }
            DriverPostProfileAction::Delete { id } => {
                self.app.delete_post_profile_headless(id, config_dir)
            }
            DriverPostProfileAction::Export { id, dest } => {
                self.app.export_post_profile_headless(id, dest, config_dir)
            }
            DriverPostProfileAction::Import { src } => self
                .app
                .import_post_profile_headless(src, config_dir)
                .map(|_| ()),
        };
        Ok(res)
    }

    pub(super) fn list_post_profiles_impl(
        &mut self,
        config_dir: &Path,
    ) -> Result<Vec<PostProfile>, StepError> {
        Ok(self.app.load_available_post_profiles_headless(config_dir))
    }

    pub(super) fn run_machine_profile_action_impl(
        &mut self,
        config_dir: &Path,
        action: DriverMachineProfileAction<'_>,
    ) -> Result<Result<(), String>, StepError> {
        let fmt_err = |err: MachineStorageError| match err {
            MachineStorageError::BuiltInReadOnly { id } => format!("BuiltInReadOnly:{id}"),
            other => format!("Unexpected:{other}"),
        };
        let res = match action {
            DriverMachineProfileAction::Clone {
                source,
                target_id,
                target_name,
            } => self
                .app
                .clone_machine_headless(&source.id, target_id, target_name, config_dir)
                .and_then(|cloned| {
                    self.app
                        .save_machine_headless(&cloned, config_dir)
                        .map(|_| ())
                })
                .map_err(fmt_err),
            DriverMachineProfileAction::EditXTravel {
                machine,
                x_travel_mm,
            } => {
                let mut edited = machine.clone();
                edited.travel_mm.x_mm = x_travel_mm;
                self.app
                    .save_machine_headless(&edited, config_dir)
                    .map(|_| ())
                    .map_err(fmt_err)
            }
            DriverMachineProfileAction::Delete { id } => self
                .app
                .delete_machine_headless(id, config_dir)
                .map_err(fmt_err),
            DriverMachineProfileAction::Export { id, dest } => self
                .app
                .export_machine_headless(id, dest, config_dir)
                .map_err(fmt_err),
            DriverMachineProfileAction::Import { src } => self
                .app
                .import_machine_headless(src, config_dir)
                .map(|_| ())
                .map_err(fmt_err),
        };
        Ok(res)
    }

    pub(super) fn list_machine_profiles_impl(
        &mut self,
        config_dir: &Path,
    ) -> Result<Vec<MachineDefinition>, StepError> {
        Ok(self.app.load_available_machines_headless(config_dir))
    }

    pub(super) fn create_project_and_add_ops_for_material_impl(
        &mut self,
        machine_id: &str,
        material_id: &str,
        op_kinds: &[OperationKind],
    ) -> Result<ProjectDocument, StepError> {
        let (_ctx, mut app) = new_headless_app();
        app.switch_active_machine(machine_id.to_string(), true);
        app.apply_project_properties(ProjectPropertiesActions {
            workpiece_material_changed: Some(ProjectMaterialSelection::builtin(material_id)),
            ..Default::default()
        });
        for &kind in op_kinds {
            if kind == OperationKind::Adaptive3D {
                app.add_adaptive_operation();
            } else {
                app.add_operation(kind);
            }
        }
        Ok(app.project().clone())
    }

    pub(super) fn apply_workpiece_material_presets_impl(
        &mut self,
        project: &mut ProjectDocument,
        material_id: &str,
        apply_matching_presets: bool,
    ) -> Result<usize, StepError> {
        self.app
            .install_headless_project_only(project.clone(), None, 0);
        let desired = ProjectMaterialSelection::builtin(material_id);
        if self.app.project().workpiece_material.as_ref() != Some(&desired) {
            self.app.apply_project_properties(ProjectPropertiesActions {
                workpiece_material_changed: Some(desired),
                ..Default::default()
            });
        }
        let updated_count = if apply_matching_presets {
            let before_needing = self
                .app
                .project()
                .preset_match_summary()
                .needing_update_count;
            self.app.apply_project_properties(ProjectPropertiesActions {
                apply_matching_presets_to_ops: true,
                ..Default::default()
            });
            let after_needing = self
                .app
                .project()
                .preset_match_summary()
                .needing_update_count;
            before_needing.saturating_sub(after_needing)
        } else {
            0
        };
        *project = self.app.project().clone();
        Ok(updated_count)
    }

    pub(super) fn undo_last_project_edit_impl(
        &mut self,
        project: &mut ProjectDocument,
        _fallback_snapshot: &ProjectDocument,
    ) -> Result<bool, StepError> {
        let undone = self.app.undo_headless();
        *project = self.app.project().clone();
        Ok(undone)
    }

    pub(super) fn check_machinability_advisor_impl(
        &mut self,
        project: &ProjectDocument,
        machine: &MachineDefinition,
    ) -> Result<ProjectMachinabilityReport, StepError> {
        self.app
            .install_headless_project_only(project.clone(), None, 0);
        Ok(self.app.analyze_machinability_headless(Some(machine)))
    }

    pub(super) fn materialize_derived_preset_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        op_idx: usize,
        _machine_max_rpm: Option<f64>,
    ) -> Result<String, StepError> {
        self.app
            .install_headless_project_only(project.clone(), None, setup_idx);
        let saved_id = self
            .app
            .materialize_derived_preset_for_op_headless(setup_idx, op_idx)
            .ok_or_else(|| {
                StepError::Execution(
                    "materialize_derived_preset_for_op_headless returned None".to_string(),
                )
            })?;
        *project = self.app.project().clone();
        Ok(saved_id)
    }

    pub(super) fn register_and_list_global_tools_impl(
        &mut self,
        _config_dir: &Path,
        custom_tool: &Tool,
        machine_ids: &[&str],
    ) -> Result<Vec<DriverGlobalToolCatalogView>, StepError> {
        let mut views = Vec::with_capacity(machine_ids.len());
        for &machine_id in machine_ids {
            let (_ctx, mut app) = new_headless_app();
            app.add_user_global_tool_headless(custom_tool.clone())
                .map_err(StepError::Execution)?;
            app.switch_active_machine(machine_id.to_string(), true);
            let _ = app.confirm_pending_machine_switch_keep_tools_headless();
            let cat = app.global_tool_catalog();
            let preferred_count = cat.preferred_tools().len();
            let entries = cat
                .library
                .tools
                .iter()
                .map(|t| DriverGlobalToolEntry {
                    id: t.id.0.clone(),
                    is_flat_endmill: matches!(t.geometry, CutterGeometry::FlatEndmill { .. }),
                    is_user: !cat.is_builtin(&t.id),
                    is_preferred: cat.is_preferred(&t.id),
                })
                .collect();
            views.push(DriverGlobalToolCatalogView {
                preferred_count,
                entries,
            });
        }
        Ok(views)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn assign_global_tool_to_new_op_impl(
        &mut self,
        project: &mut ProjectDocument,
        _config_dir: &Path,
        custom_tool: &Tool,
        switch_machine_id: Option<&str>,
        op_kind: OperationKind,
        op_id: &str,
        tool_id: &str,
    ) -> Result<Option<String>, StepError> {
        self.app
            .install_headless_project_only(project.clone(), None, 0);
        self.app
            .add_user_global_tool_headless(custom_tool.clone())
            .map_err(StepError::Execution)?;
        if let Some(target_id) = switch_machine_id {
            self.app.switch_active_machine(target_id.to_string(), true);
            let _ = self
                .app
                .confirm_pending_machine_switch_keep_tools_headless();
        }
        let out = self
            .app
            .execute_project_command_headless(chip_project::ProjectCommand::AddOperation {
                setup_idx: 0,
                kind: op_kind,
                adaptive_2d: false,
                name: None,
                tool_library: None,
                explicit_id: Some(op_id.to_string()),
                tool_id: None,
            })
            .map_err(|e| StepError::Execution(format!("AddOperation failed: {e}")))?;
        let new_op_idx = match out {
            chip_project::CommandOutcome::OperationAdded { op_idx, .. } => op_idx,
            _ => self.app.project().setups[0]
                .operations
                .len()
                .saturating_sub(1),
        };
        self.app
            .assign_global_tool_to_op_headless(0, new_op_idx, &ToolId(tool_id.to_string()))
            .map_err(StepError::Execution)?;
        *project = self.app.project().clone();
        Ok(project.setups[0]
            .operations
            .get(new_op_idx)
            .and_then(|o| o.tool_id.as_ref())
            .map(|id| id.0.clone()))
    }
}
