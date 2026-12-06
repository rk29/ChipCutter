//! Measurement, reach analysis, machinability advisor, feeds & speeds, material presets,
//! post/machine profile guards, and global tool catalog headless GUI actions.

use chip_cad::{CadDocument, FaceId, MeasurementResult};
use chip_cam::{
    MachinabilityCheckKind, MachinabilityFix, MachinabilitySeverity, Operation, OperationKind,
    OperationStatus, ReachAnalysisResult,
};
use chip_gui::{
    app::{ChipCutterApp, headless_api::HeadlessFeedsEval},
    panels::project_properties::ProjectPropertiesActions,
};
use chip_machines::{
    CARVERA_MACHINE_ID, MachineDefinition, MachineStorageError, builtin_carvera_machine,
    builtin_machine_definitions,
};
use chip_math::DisplayUnit;
use chip_post::PostProfile;
use chip_project::{ProjectDocument, ProjectMachinabilityReport, ToolpathCache};
use chip_tools::{
    ALUMINUM_6061_T6_ID, ALUMINUM_6063_T5_ID, AUTO_MATERIAL_PRESET_ID, CoolantMode, CutterGeometry,
    ProjectMaterialSelection, SpindleDirection, Tool, ToolId, derive_preset_for_material,
    evaluate_preset_match, resolve_workpiece_material,
};

use crate::{
    driver::{
        DriverAdvisorFixOutcome, DriverDerivedPresetMismatchOutcome,
        DriverDerivedPresetMismatchRequest, DriverFeedsCalcRequest, DriverFeedsCalcResult,
        DriverGlobalToolCatalogOutcome, DriverGlobalToolCatalogRequest, DriverMachineGuardOutcome,
        DriverMaterialWorkflowOutcome, DriverMaterializePresetOutcome,
        DriverMaterializePresetRequest, DriverPostGuardOutcome, gui::GuiDriver,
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

    pub(super) fn exercise_material_preset_workflow_impl(
        &mut self,
        manual_rpm_override: f64,
        expected_doc_rpm: f64,
        expected_doc_feed: f64,
    ) -> Result<DriverMaterialWorkflowOutcome, StepError> {
        let mut app = ChipCutterApp::new_headless(&self.ctx);
        app.switch_active_machine(CARVERA_MACHINE_ID.to_string(), true);
        app.apply_project_properties(ProjectPropertiesActions {
            workpiece_material_changed: Some(ProjectMaterialSelection::builtin(
                ALUMINUM_6063_T5_ID,
            )),
            ..Default::default()
        });
        let effective_initial_material_id = app.project().effective_workpiece_material().id.clone();

        app.add_operation(OperationKind::Pocket2D);
        app.add_adaptive_operation();
        let op0_initial_preset = app
            .project()
            .setups
            .first()
            .and_then(|s| s.operations.first())
            .and_then(|o| o.preset_id.clone());
        let op1_initial_preset = app
            .project()
            .setups
            .first()
            .and_then(|s| s.operations.get(1))
            .and_then(|o| o.preset_id.clone());

        if let Some(op0) = app
            .project_mut()
            .setups
            .first_mut()
            .and_then(|s| s.operations.first_mut())
        {
            op0.feed_overrides.spindle_rpm = Some(manual_rpm_override);
        }

        app.apply_project_properties(ProjectPropertiesActions {
            workpiece_material_changed: Some(ProjectMaterialSelection::builtin(
                ALUMINUM_6061_T6_ID,
            )),
            ..Default::default()
        });
        app.apply_project_properties(ProjectPropertiesActions {
            apply_matching_presets_to_ops: true,
            ..Default::default()
        });
        let op0_preset_after_apply = app
            .project()
            .setups
            .first()
            .and_then(|s| s.operations.first())
            .and_then(|o| o.preset_id.clone());
        let op0_rpm_after_apply = app
            .project()
            .setups
            .first()
            .and_then(|s| s.operations.first())
            .and_then(|o| o.feed_overrides.spindle_rpm);

        app.undo();
        let op0_preset_after_undo = app
            .project()
            .setups
            .first()
            .and_then(|s| s.operations.first())
            .and_then(|o| o.preset_id.clone());

        let mut doc = ProjectDocument::new("6063 Extrusion Bracket");
        doc.workpiece_material = Some(ProjectMaterialSelection::builtin(ALUMINUM_6063_T5_ID));
        let carvera = builtin_carvera_machine();
        let t1 = carvera
            .tools
            .iter()
            .find(|t| t.tool_number == 1)
            .ok_or_else(|| StepError::Execution("carvera T1 missing".to_string()))?;
        let t2 = carvera
            .tools
            .iter()
            .find(|t| t.tool_number == 2)
            .ok_or_else(|| StepError::Execution("carvera T2 missing".to_string()))?;
        doc.ensure_tool_embedded(t1);
        doc.ensure_tool_embedded(t2);

        let mut dop1 = Operation::new("op1", "Pocket 1", OperationKind::Pocket2D);
        dop1.tool_id = Some(t1.id.clone());
        dop1.preset_id = Some("carvera_atc_al6061".to_string());
        dop1.feed_overrides.spindle_rpm = Some(expected_doc_rpm);
        dop1.feed_overrides.cutting_feed_mm_min = Some(expected_doc_feed);
        dop1.runtime_status = OperationStatus::Clean;

        let mut dop2 = Operation::new("op2", "Contour 1", OperationKind::Contour2D);
        dop2.tool_id = Some(t2.id.clone());
        dop2.preset_id = Some("carvera_atc_al6063_deep".to_string());
        dop2.runtime_status = OperationStatus::Clean;

        if let Some(setup) = doc.setups.first_mut() {
            setup.operations = vec![dop1, dop2];
        }

        let mut app_doc = ChipCutterApp::new_headless(&self.ctx);
        app_doc.install_headless_project_only(doc, None, 0);
        let doc_unmatched_before = app_doc.project().count_operations_needing_preset_match();
        app_doc.apply_project_properties(ProjectPropertiesActions {
            apply_matching_presets_to_ops: true,
            ..Default::default()
        });
        let doc_unmatched_after = app_doc.project().count_operations_needing_preset_match();
        let doc_updated_count = doc_unmatched_before.0.saturating_sub(doc_unmatched_after.0);

        let doc_op0 = app_doc
            .project()
            .setups
            .first()
            .and_then(|s| s.operations.first())
            .ok_or_else(|| StepError::Execution("doc op0 missing".to_string()))?;
        let doc_op1 = app_doc
            .project()
            .setups
            .first()
            .and_then(|s| s.operations.get(1))
            .ok_or_else(|| StepError::Execution("doc op1 missing".to_string()))?;

        Ok(DriverMaterialWorkflowOutcome {
            effective_initial_material_id,
            op0_initial_preset,
            op1_initial_preset,
            op0_preset_after_apply,
            op0_rpm_after_apply,
            op0_preset_after_undo,
            doc_unmatched_before,
            doc_updated_count,
            doc_op0_preset_after: doc_op0.preset_id.clone(),
            doc_op0_rpm_after: doc_op0.feed_overrides.spindle_rpm,
            doc_op0_feed_after: doc_op0.feed_overrides.cutting_feed_mm_min,
            doc_op0_status_after: doc_op0.runtime_status.clone(),
            doc_op1_status_after: doc_op1.runtime_status.clone(),
            doc_unmatched_after,
        })
    }

    pub(super) fn exercise_post_profile_guards_and_clone_impl(
        &mut self,
        builtin: &PostProfile,
        custom_id: &str,
        custom_name: &str,
        custom_decimals: usize,
    ) -> Result<DriverPostGuardOutcome, StepError> {
        let temp_dir = self.workspaces.alloc_dir("bdd_gui_post_guard")?;

        let save_builtin_err = self
            .app
            .save_post_profile_headless(builtin, &temp_dir)
            .err();
        let delete_builtin_err = self
            .app
            .delete_post_profile_headless(&builtin.id, &temp_dir)
            .err();
        let shadow_clone_err = self
            .app
            .clone_post_profile_headless(&builtin.id, &builtin.id, "Shadow Builtin", &temp_dir)
            .err();

        let mut cloned = self
            .app
            .clone_post_profile_headless(&builtin.id, custom_id, custom_name, &temp_dir)
            .map_err(|e| StepError::Execution(format!("GUI clone custom post failed: {e}")))?;
        cloned.coord_decimals = custom_decimals;
        self.app
            .save_post_profile_headless(&cloned, &temp_dir)
            .map_err(|e| StepError::Execution(format!("GUI save custom post failed: {e}")))?;

        let available = self.app.load_available_post_profiles_headless(&temp_dir);
        let reloaded_custom = available.into_iter().find(|p| p.id == custom_id);

        self.app
            .delete_post_profile_headless(custom_id, &temp_dir)
            .map_err(|e| StepError::Execution(format!("GUI delete custom post failed: {e}")))?;
        let after_del = self.app.load_available_post_profiles_headless(&temp_dir);
        let custom_deleted = !after_del.iter().any(|p| p.id == custom_id);

        Ok(DriverPostGuardOutcome {
            save_builtin_err,
            delete_builtin_err,
            shadow_clone_err,
            reloaded_custom,
            custom_deleted,
        })
    }

    pub(super) fn exercise_machine_profile_guards_and_clone_impl(
        &mut self,
        builtin: &MachineDefinition,
        custom_id: &str,
        custom_name: &str,
        new_x_travel_mm: f64,
    ) -> Result<DriverMachineGuardOutcome, StepError> {
        let temp_dir = self.workspaces.alloc_dir("bdd_gui_machine_guard")?;

        let fmt_err = |err: Option<MachineStorageError>| match err {
            Some(MachineStorageError::BuiltInReadOnly { id }) => {
                Some(format!("BuiltInReadOnly:{id}"))
            }
            Some(other) => Some(format!("Unexpected:{other}")),
            None => None,
        };

        let save_builtin_err = fmt_err(self.app.save_machine_headless(builtin, &temp_dir).err());
        let delete_builtin_err = fmt_err(
            self.app
                .delete_machine_headless(&builtin.id, &temp_dir)
                .err(),
        );
        let shadow_clone_err = fmt_err(
            self.app
                .clone_machine_headless(&builtin.id, &builtin.id, "Shadow Machine", &temp_dir)
                .err(),
        );

        let mut cloned = self
            .app
            .clone_machine_headless(&builtin.id, custom_id, custom_name, &temp_dir)
            .map_err(|e| StepError::Execution(format!("GUI clone custom machine failed: {e}")))?;
        cloned.travel_mm.x_mm = new_x_travel_mm;
        self.app
            .save_machine_headless(&cloned, &temp_dir)
            .map_err(|e| StepError::Execution(format!("GUI save custom machine failed: {e}")))?;

        let all = self.app.load_available_machines_headless(&temp_dir);
        let builtin_still_readonly = all.iter().any(|m| m.id == builtin.id && m.is_builtin);
        let reloaded_custom = all.into_iter().find(|m| m.id == custom_id);

        Ok(DriverMachineGuardOutcome {
            save_builtin_err,
            delete_builtin_err,
            shadow_clone_err,
            reloaded_custom,
            builtin_still_readonly,
        })
    }

    pub(super) fn exercise_derived_preset_mismatch_upgrade_impl(
        &mut self,
        req: &DriverDerivedPresetMismatchRequest,
    ) -> Result<DriverDerivedPresetMismatchOutcome, StepError> {
        let machine = builtin_machine_definitions()
            .into_iter()
            .find(|m| m.id.eq_ignore_ascii_case(&req.machine_id))
            .ok_or_else(|| StepError::Execution(format!("unknown machine '{}'", req.machine_id)))?;
        let init_mat = resolve_workpiece_material(Some(&ProjectMaterialSelection::builtin(
            &req.initial_material_id,
        )));
        let uncovered_mat = resolve_workpiece_material(Some(&ProjectMaterialSelection::builtin(
            &req.uncovered_material_id,
        )));

        let mut app = ChipCutterApp::new_headless(&self.ctx);
        app.switch_active_machine(machine.id.clone(), true);
        app.apply_project_properties(ProjectPropertiesActions {
            workpiece_material_changed: Some(ProjectMaterialSelection::builtin(
                &req.initial_material_id,
            )),
            ..Default::default()
        });

        let mut cutter = Tool {
            id: ToolId("bdd_custom_cutter".to_string()),
            tool_number: 42,
            length_offset_number: 42,
            diameter_offset_number: 42,
            name: "BDD Custom Flat Endmill".to_string(),
            vendor: None,
            product_id: None,
            native_unit: DisplayUnit::Millimeter,
            spindle_direction: SpindleDirection::Cw,
            default_coolant: CoolantMode::AirBlast,
            stickout_length_mm: req.stickout_mm,
            geometry: CutterGeometry::FlatEndmill {
                diameter_mm: req.cutter_diameter_mm,
                flute_length_mm: (req.stickout_mm - 4.0).max(8.0),
                overall_length_mm: req.stickout_mm + 24.0,
                shank_diameter_mm: req.cutter_diameter_mm,
                flutes: req.cutter_flutes,
            },
            presets: Vec::new(),
        };
        let mut init_preset =
            derive_preset_for_material(&cutter, &init_mat, Some(machine.spindle.max_rpm));
        let initial_preset_id = "bdd_init_preset".to_string();
        init_preset.id = initial_preset_id.clone();
        cutter.presets.push(init_preset);

        app.project_mut().ensure_tool_embedded(&cutter);
        app.add_operation(OperationKind::Pocket2D);
        if let Some(op) = app
            .project_mut()
            .setups
            .first_mut()
            .and_then(|s| s.operations.first_mut())
        {
            op.tool_id = Some(cutter.id.clone());
            op.preset_id = Some(initial_preset_id.clone());
            op.feed_overrides.spindle_rpm = Some(req.manual_rpm_override);
        }

        // Switch project material to uncovered material via Project Properties
        app.apply_project_properties(ProjectPropertiesActions {
            workpiece_material_changed: Some(ProjectMaterialSelection::builtin(
                &req.uncovered_material_id,
            )),
            ..Default::default()
        });
        let summary_before_apply = app.project().preset_match_summary();
        let advisor_before = app.analyze_machinability_headless(Some(&machine));
        let mismatch_finding = advisor_before
            .setups
            .first()
            .and_then(|s| s.operations.first())
            .and_then(|o| {
                o.findings
                    .iter()
                    .find(|f| f.kind == MachinabilityCheckKind::PresetMaterialMismatch)
            });
        let advisor_mismatch_warning_before =
            mismatch_finding.is_some_and(|f| f.severity == MachinabilitySeverity::Warning);
        let advisor_suggested_preset_id =
            mismatch_finding.and_then(|f| match f.suggested_fix.as_ref() {
                Some(MachinabilityFix::SetPresetId { preset_id, .. }) => Some(preset_id.clone()),
                _ => None,
            });

        // Apply Matching Presets via Project Properties (atomic Undo)
        let before_needing = summary_before_apply.needing_update_count;
        app.apply_project_properties(ProjectPropertiesActions {
            apply_matching_presets_to_ops: true,
            ..Default::default()
        });
        let summary_after_apply = app.project().preset_match_summary();
        let updated_count = before_needing.saturating_sub(summary_after_apply.needing_update_count);
        let advisor_after = app.analyze_machinability_headless(Some(&machine));
        let advisor_mismatch_warning_after = advisor_after.setups.iter().any(|s| {
            s.operations.iter().any(|o| {
                o.findings
                    .iter()
                    .any(|f| f.kind == MachinabilityCheckKind::PresetMaterialMismatch)
            })
        });

        let op_after = app
            .project()
            .setups
            .first()
            .and_then(|s| s.operations.first())
            .ok_or_else(|| StepError::MissingState("op_after".to_string()))?;
        let preset_id_after_apply = op_after.preset_id.clone();
        let manual_rpm_override_preserved = op_after.feed_overrides.spindle_rpm;
        let effective_params_with_override = op_after.effective_cutting_params_with_material(
            &cutter,
            &uncovered_mat,
            Some(machine.spindle.max_rpm),
        );
        let derived_preset_for_uncovered =
            derive_preset_for_material(&cutter, &uncovered_mat, Some(machine.spindle.max_rpm));

        // Undo reverts the applied derived preset cleanly
        app.undo();
        let preset_id_after_undo = app
            .project()
            .setups
            .first()
            .and_then(|s| s.operations.first())
            .and_then(|o| o.preset_id.clone());

        Ok(DriverDerivedPresetMismatchOutcome {
            initial_preset_id,
            machine_max_rpm: machine.spindle.max_rpm,
            summary_before_apply,
            advisor_mismatch_warning_before,
            advisor_suggested_preset_id,
            updated_count,
            preset_id_after_apply,
            summary_after_apply,
            advisor_mismatch_warning_after,
            manual_rpm_override_preserved,
            effective_params_with_override,
            derived_preset_for_uncovered,
            preset_id_after_undo,
        })
    }

    pub(super) fn exercise_materialize_derived_preset_persistence_impl(
        &mut self,
        req: &DriverMaterializePresetRequest,
    ) -> Result<DriverMaterializePresetOutcome, StepError> {
        let machine = builtin_machine_definitions()
            .into_iter()
            .find(|m| m.id.eq_ignore_ascii_case(&req.machine_id))
            .ok_or_else(|| StepError::Execution(format!("unknown machine '{}'", req.machine_id)))?;

        let cutter = Tool {
            id: ToolId("bdd_custom_no_preset_cutter".to_string()),
            tool_number: 55,
            length_offset_number: 55,
            diameter_offset_number: 55,
            name: "BDD Presetless Endmill".to_string(),
            vendor: None,
            product_id: None,
            native_unit: DisplayUnit::Millimeter,
            spindle_direction: SpindleDirection::Cw,
            default_coolant: CoolantMode::AirBlast,
            stickout_length_mm: req.stickout_mm,
            geometry: CutterGeometry::FlatEndmill {
                diameter_mm: req.cutter_diameter_mm,
                flute_length_mm: (req.stickout_mm - 4.0).max(8.0),
                overall_length_mm: req.stickout_mm + 24.0,
                shank_diameter_mm: req.cutter_diameter_mm,
                flutes: req.cutter_flutes,
            },
            presets: Vec::new(),
        };

        let mut app = ChipCutterApp::new_headless(&self.ctx);
        app.switch_active_machine(machine.id.clone(), true);
        app.apply_project_properties(ProjectPropertiesActions {
            workpiece_material_changed: Some(ProjectMaterialSelection::builtin(&req.material_id)),
            ..Default::default()
        });
        app.project_mut().ensure_tool_embedded(&cutter);
        app.add_operation(OperationKind::Pocket2D);
        if let Some(op) = app
            .project_mut()
            .setups
            .first_mut()
            .and_then(|s| s.operations.first_mut())
        {
            op.tool_id = Some(cutter.id.clone());
            op.preset_id = Some(AUTO_MATERIAL_PRESET_ID.to_string());
        }

        let saved_preset_id = app
            .materialize_derived_preset_for_op_headless(0, 0)
            .ok_or_else(|| {
                StepError::Execution(
                    "materialize_derived_preset_for_op_headless returned None".to_string(),
                )
            })?;

        let dir = self
            .workspaces
            .alloc_dir("bdd_gui_derived_preset_materialize")?;
        let proj_path = dir.join("materialized.chip.toml");
        app.save_project_file(&proj_path);

        let mut reloaded_app = ChipCutterApp::new_headless(&self.ctx);
        reloaded_app
            .open_project_headless(&proj_path)
            .map_err(|e| StepError::Execution(format!("open_project_headless: {e}")))?;

        let reloaded = reloaded_app.project();
        let reloaded_op_preset_id = reloaded
            .setups
            .first()
            .and_then(|s| s.operations.first())
            .and_then(|o| o.preset_id.clone());
        let reloaded_preset = reloaded
            .tool(&cutter.id)
            .and_then(|t| t.presets.iter().find(|p| p.id == saved_preset_id))
            .cloned()
            .ok_or_else(|| {
                StepError::Assertion(format!(
                    "reloaded tool missing materialized preset '{saved_preset_id}'"
                ))
            })?;
        let mat = reloaded.effective_workpiece_material();
        let match_quality_after_reload = evaluate_preset_match(&reloaded_preset, &mat);
        let summary_after_reload = reloaded.preset_match_summary();

        Ok(DriverMaterializePresetOutcome {
            machine_max_rpm: machine.spindle.max_rpm,
            saved_preset_id,
            reloaded_op_preset_id,
            reloaded_preset,
            match_quality_after_reload,
            summary_after_reload,
        })
    }

    pub(super) fn exercise_global_tool_cross_machine_availability_impl(
        &mut self,
        req: &DriverGlobalToolCatalogRequest,
    ) -> Result<DriverGlobalToolCatalogOutcome, StepError> {
        let mut app = ChipCutterApp::new_headless(&self.ctx);
        let custom_tool = Tool {
            id: ToolId(req.custom_tool_id.clone()),
            tool_number: req.custom_tool_number,
            length_offset_number: req.custom_tool_number,
            diameter_offset_number: req.custom_tool_number,
            name: format!("Custom Global Flat {}", req.custom_tool_number),
            vendor: Some("Shop Custom".to_string()),
            product_id: None,
            native_unit: DisplayUnit::Millimeter,
            spindle_direction: SpindleDirection::Cw,
            default_coolant: CoolantMode::AirBlast,
            stickout_length_mm: 20.0,
            geometry: CutterGeometry::FlatEndmill {
                diameter_mm: req.custom_tool_diameter_mm,
                flute_length_mm: 14.0,
                overall_length_mm: 50.0,
                shank_diameter_mm: req.custom_tool_diameter_mm,
                flutes: req.custom_tool_flutes,
            },
            presets: Vec::new(),
        };
        app.add_user_global_tool_headless(custom_tool.clone())
            .map_err(StepError::Execution)?;

        // Inspect target machine first in a fresh headless probe to find a flat endmill
        // preferred on target_machine but NOT preferred on source_machine.
        app.switch_active_machine(req.source_machine_id.clone(), true);
        let source_preferred_count = app.global_tool_catalog().preferred_tools().len();
        let source_total_count = app.global_tool_catalog().library.tools.len();
        let custom_tool_present_on_source = app
            .global_tool_catalog()
            .library
            .tool(&custom_tool.id)
            .is_some();
        let custom_tool_preferred_on_source =
            app.global_tool_catalog().is_preferred(&custom_tool.id);

        let mut probe_target = ChipCutterApp::new_headless(&self.ctx);
        probe_target.switch_active_machine(req.target_machine_id.clone(), true);
        let foreign_tool_id = probe_target
            .global_tool_catalog()
            .preferred_tools()
            .into_iter()
            .find(|t| {
                matches!(t.geometry, CutterGeometry::FlatEndmill { .. })
                    && !app.global_tool_catalog().is_preferred(&t.id)
            })
            .map(|t| t.id.clone())
            .ok_or_else(|| {
                StepError::Execution(format!(
                    "no flat endmill preferred on '{}' but not on '{}'",
                    req.target_machine_id, req.source_machine_id
                ))
            })?;

        let foreign_builtin_present_on_source = app
            .global_tool_catalog()
            .library
            .tool(&foreign_tool_id)
            .is_some();
        let foreign_builtin_preferred_on_source =
            app.global_tool_catalog().is_preferred(&foreign_tool_id);

        // Assign both the foreign built-in tool and the custom global tool on source_machine
        app.add_operation(OperationKind::Pocket2D);
        app.assign_global_tool_to_op_headless(0, 0, &foreign_tool_id)
            .map_err(StepError::Execution)?;
        app.add_operation(OperationKind::Contour2D);
        app.assign_global_tool_to_op_headless(0, 1, &custom_tool.id)
            .map_err(StepError::Execution)?;

        let assigned_foreign_tool_id_on_source = app.project().setups[0].operations[0]
            .tool_id
            .as_ref()
            .map(|id| id.0.clone());
        let assigned_custom_tool_id_on_source = app.project().setups[0].operations[1]
            .tool_id
            .as_ref()
            .map(|id| id.0.clone());

        // Switch active machine to target_machine (confirming the tool-swap prompt while keeping
        // existing global tools) and verify priority + cross-machine availability
        app.switch_active_machine(req.target_machine_id.clone(), true);
        let _ = app.confirm_pending_machine_switch_keep_tools_headless();
        let target_preferred_count = app.global_tool_catalog().preferred_tools().len();
        let foreign_builtin_preferred_on_target =
            app.global_tool_catalog().is_preferred(&foreign_tool_id);
        let custom_tool_present_on_target = app
            .global_tool_catalog()
            .library
            .tool(&custom_tool.id)
            .is_some();

        app.add_operation(OperationKind::Pocket2D);
        let new_op_idx = app.project().setups[0].operations.len().saturating_sub(1);
        app.assign_global_tool_to_op_headless(0, new_op_idx, &custom_tool.id)
            .map_err(StepError::Execution)?;
        let assigned_custom_tool_id_after_switch = app.project().setups[0]
            .operations
            .get(new_op_idx)
            .and_then(|o| o.tool_id.as_ref())
            .map(|id| id.0.clone());

        Ok(DriverGlobalToolCatalogOutcome {
            source_preferred_count,
            source_total_count,
            custom_tool_present_on_source,
            custom_tool_preferred_on_source,
            foreign_builtin_tool_id: foreign_tool_id.0,
            foreign_builtin_present_on_source,
            foreign_builtin_preferred_on_source,
            assigned_foreign_tool_id_on_source,
            assigned_custom_tool_id_on_source,
            target_preferred_count,
            foreign_builtin_preferred_on_target,
            custom_tool_present_on_target,
            assigned_custom_tool_id_after_switch,
        })
    }
}
