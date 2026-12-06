//! Measurement, reach analysis, machinability advisor, feeds & speeds, material presets,
//! post/machine profile guards, and global tool catalog in-process actions.

use chip_cad::{
    CadDocument, FaceId, MeasurementResult, TopologyGraph, measure_pair, measure_single,
    snap_brep_face_to_measure_target,
};
use chip_cam::{
    MachinabilityCheckKind, MachinabilityFix, MachinabilitySeverity, Operation, OperationKind,
    OperationStatus, ReachAnalysisResult, analyze_machinability_reach, apply_machinability_fix,
};
use chip_gui::{app::ChipCutterApp, panels::project_properties::ProjectPropertiesActions};
use chip_machines::{
    CARVERA_MACHINE_ID, MachineDefinition, MachineStorageError, build_global_tool_catalog,
    builtin_carvera_machine, builtin_global_tool_ids, builtin_machine_definitions,
    clone_machine_definition, delete_user_machine_in, load_available_machines_in,
    save_user_machine_in,
};
use chip_math::{DisplayUnit, RigidFrame3};
use chip_post::{
    PostProfile, clone_post_profile, delete_user_post_profile_in, load_available_post_profiles_in,
    save_user_post_profile_in,
};
use chip_project::{
    ProjectDocument, ProjectMachinabilityReport, TempExtractGuard, UndoHistory,
    analyze_project_machinability, create_private_temp_extract_dir,
};
use chip_tools::{
    ALUMINUM_6061_T6_ID, ALUMINUM_6063_T5_ID, AUTO_MATERIAL_PRESET_ID, CoolantMode, CutterGeometry,
    CuttingPreset, ProjectMaterialSelection, SpindleDirection, SurfaceSpeedPresetSpec, Tool,
    ToolId, ToolLibrary, compute_adaptive_thinning_feed, compute_radial_chip_thinning,
    derive_preset_for_material, evaluate_preset_match, load_user_global_tool_library_from,
    match_best_preset_for_material, resolve_workpiece_material, save_user_global_tool_library_to,
};

use crate::{
    driver::{
        DriverAdvisorFixOutcome, DriverDerivedPresetMismatchOutcome,
        DriverDerivedPresetMismatchRequest, DriverFeedsCalcRequest, DriverFeedsCalcResult,
        DriverGlobalToolCatalogOutcome, DriverGlobalToolCatalogRequest, DriverMachineGuardOutcome,
        DriverMaterialWorkflowOutcome, DriverMaterializePresetOutcome,
        DriverMaterializePresetRequest, DriverPostGuardOutcome, in_process::InProcessDriver,
    },
    registry::StepError,
};

impl InProcessDriver {
    pub(super) fn analyze_machinability_impl(
        &mut self,
        project: &ProjectDocument,
        machine: &MachineDefinition,
        cad_doc: Option<&CadDocument>,
    ) -> Result<ProjectMachinabilityReport, StepError> {
        Ok(analyze_project_machinability(project, machine, cad_doc))
    }

    pub(super) fn measure_single_bore_impl(
        &mut self,
        cad_doc: &CadDocument,
        _model_bytes: Option<(&str, &[u8])>,
        face_id: FaceId,
    ) -> Result<MeasurementResult, StepError> {
        let topo = TopologyGraph::build(cad_doc);
        let face = cad_doc
            .face(face_id)
            .ok_or_else(|| StepError::Execution(format!("missing face {face_id:?}")))?;
        let target = snap_brep_face_to_measure_target(
            cad_doc,
            &topo,
            &RigidFrame3::IDENTITY,
            face_id,
            face.signature.centroid_mm,
            0.0,
        )
        .ok_or_else(|| StepError::Execution("failed to snap bore face".to_string()))?;
        Ok(measure_single(&target))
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
        _model_bytes: Option<(&str, &[u8])>,
        face_a: FaceId,
        face_b: FaceId,
    ) -> Result<MeasurementResult, StepError> {
        let topo = TopologyGraph::build(cad_doc);
        let fa = cad_doc
            .face(face_a)
            .ok_or_else(|| StepError::Execution(format!("missing face {face_a:?}")))?;
        let fb = cad_doc
            .face(face_b)
            .ok_or_else(|| StepError::Execution(format!("missing face {face_b:?}")))?;
        let ta = snap_brep_face_to_measure_target(
            cad_doc,
            &topo,
            &RigidFrame3::IDENTITY,
            face_a,
            fa.signature.centroid_mm,
            0.0,
        )
        .ok_or_else(|| StepError::Execution("failed to snap face A".to_string()))?;
        let tb = snap_brep_face_to_measure_target(
            cad_doc,
            &topo,
            &RigidFrame3::IDENTITY,
            face_b,
            fb.signature.centroid_mm,
            0.0,
        )
        .ok_or_else(|| StepError::Execution("failed to snap face B".to_string()))?;
        Ok(measure_pair(&ta, &tb))
    }

    pub(super) fn analyze_tool_reach_impl(
        &mut self,
        project: &ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        _model_bytes: Option<(&str, &[u8])>,
        tool: &Tool,
    ) -> Result<ReachAnalysisResult, StepError> {
        let setup = project
            .setups
            .get(setup_idx)
            .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx}")))?;
        let resolved = setup
            .resolve_with_sketches(cad_doc, &project.sketches, project.display_units)
            .map_err(|e| StepError::Execution(format!("resolve reach setup: {e}")))?;
        Ok(analyze_machinability_reach(
            cad_doc,
            &project.sketches,
            setup,
            &resolved,
            tool,
        ))
    }

    pub(super) fn apply_machinability_fixes_impl(
        &mut self,
        project: &mut ProjectDocument,
        machine: &MachineDefinition,
        cad_doc: Option<&CadDocument>,
        _model_bytes: Option<(&str, &[u8])>,
        apply_all: bool,
    ) -> Result<DriverAdvisorFixOutcome, StepError> {
        let before = analyze_project_machinability(project, machine, cad_doc);
        let mut applied_count = 0usize;
        let mut current = before.clone();
        for _pass in 0..4 {
            let mut applied_in_pass = 0usize;
            for s_rep in &current.setups {
                let Some(setup_mut) = project.setups.iter_mut().find(|s| s.id == s_rep.setup_id)
                else {
                    continue;
                };
                for op_rep in &s_rep.operations {
                    if op_rep.suppressed {
                        continue;
                    }
                    let Some(op_mut) = setup_mut
                        .operations
                        .iter_mut()
                        .find(|o| o.id == op_rep.op_id)
                    else {
                        continue;
                    };
                    if let Some(finding) = op_rep.findings.iter().find(|f| {
                        (apply_all || f.severity == MachinabilitySeverity::Critical)
                            && f.suggested_fix.is_some()
                    }) && let Some(ref fix) = finding.suggested_fix
                        && apply_machinability_fix(op_mut, fix)
                    {
                        applied_in_pass += 1;
                        applied_count += 1;
                    }
                }
            }
            if applied_in_pass == 0 {
                break;
            }
            current = analyze_project_machinability(project, machine, cad_doc);
        }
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
        let base = CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "bdd_fs",
            name: "BDD Preset",
            material: "Aluminum 6061",
            diameter_mm: req.diameter_mm,
            flutes: req.flutes,
            surface_speed_m_min: req.vc_initial_m_min,
            chipload_mm_tooth: req.fz_initial_mm_tooth,
            default_stepdown_mm: req.diameter_mm * 0.5,
            default_stepover_mm: req.stepover_mm,
            coolant_override: None,
        });

        let mut p_vc_lock = base.clone();
        p_vc_lock.set_surface_speed_m_min(req.vc_updated_m_min, req.diameter_mm, req.flutes, true);

        let mut p_vc_unlock = base.clone();
        p_vc_unlock.set_surface_speed_m_min(
            req.vc_updated_m_min,
            req.diameter_mm,
            req.flutes,
            false,
        );

        let mut p_rpm = base.clone();
        p_rpm.set_spindle_rpm(req.rpm_updated, req.diameter_mm, req.flutes, true);

        let mut p_fz = base.clone();
        p_fz.set_chipload_mm_tooth(req.fz_updated_mm_tooth, req.flutes);

        let mut p_vf = base.clone();
        p_vf.set_cutting_feed_mm_min(req.vf_updated_mm_min, req.flutes);

        let thinning_hint = compute_radial_chip_thinning(
            req.diameter_mm,
            req.stepover_mm,
            base.chipload_mm_tooth,
            base.cutting_feed_mm_min,
        );
        let no_thinning_hint = compute_radial_chip_thinning(
            req.diameter_mm,
            req.diameter_mm * 0.55,
            base.chipload_mm_tooth,
            base.cutting_feed_mm_min,
        );
        let adaptive_feed = compute_adaptive_thinning_feed(
            req.diameter_mm,
            req.stepover_mm,
            base.cutting_feed_mm_min,
            2.5,
        );

        Ok(DriverFeedsCalcResult {
            preset_after_vc_lock: p_vc_lock,
            preset_after_vc_unlock: p_vc_unlock,
            preset_after_rpm: p_rpm,
            preset_after_fz: p_fz,
            preset_after_vf: p_vf,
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
        let mat = resolve_workpiece_material(Some(&ProjectMaterialSelection::builtin(material_id)));
        Ok(match_best_preset_for_material(tool, &mat).map(|p| p.id.clone()))
    }

    pub(super) fn exercise_material_preset_workflow_impl(
        &mut self,
        manual_rpm_override: f64,
        expected_doc_rpm: f64,
        expected_doc_feed: f64,
    ) -> Result<DriverMaterialWorkflowOutcome, StepError> {
        let ctx = egui::Context::default();
        let mut app = ChipCutterApp::new_headless(&ctx);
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
        let doc_unmatched_before = doc.count_operations_needing_preset_match();
        let doc_updated_count = doc.apply_matching_presets_for_material();
        let doc_unmatched_after = doc.count_operations_needing_preset_match();

        let doc_op0 = doc
            .setups
            .first()
            .and_then(|s| s.operations.first())
            .ok_or_else(|| StepError::Execution("doc op0 missing".to_string()))?;
        let doc_op1 = doc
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
        let temp_dir = create_private_temp_extract_dir("bdd_post_guard")
            .map_err(|e| StepError::Execution(format!("create temp dir: {e}")))?;
        let _guard = TempExtractGuard::new(temp_dir.clone());

        let save_builtin_err = save_user_post_profile_in(builtin, &temp_dir).err();
        let delete_builtin_err = delete_user_post_profile_in(&builtin.id, &temp_dir).err();
        let shadow_clone_err = clone_post_profile(builtin, &builtin.id, "Shadow Builtin").err();

        let mut cloned = clone_post_profile(builtin, custom_id, custom_name.to_string())
            .map_err(|e| StepError::Execution(format!("clone custom post failed: {e}")))?;
        cloned.coord_decimals = custom_decimals;
        save_user_post_profile_in(&cloned, &temp_dir)
            .map_err(|e| StepError::Execution(format!("save custom post failed: {e}")))?;

        let available = load_available_post_profiles_in(Some(&temp_dir), None);
        let reloaded_custom = available.into_iter().find(|p| p.id == custom_id);

        delete_user_post_profile_in(custom_id, &temp_dir)
            .map_err(|e| StepError::Execution(format!("delete custom post failed: {e}")))?;
        let after_del = load_available_post_profiles_in(Some(&temp_dir), None);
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
        let temp_dir = create_private_temp_extract_dir("bdd_machine_guard")
            .map_err(|e| StepError::Execution(format!("create machine temp dir: {e}")))?;
        let _guard = TempExtractGuard::new(temp_dir.clone());

        let save_builtin_err = match save_user_machine_in(builtin, &temp_dir) {
            Err(MachineStorageError::BuiltInReadOnly { id }) => {
                Some(format!("BuiltInReadOnly:{id}"))
            }
            Err(other) => Some(format!("Unexpected:{other}")),
            Ok(_) => None,
        };
        let delete_builtin_err = match delete_user_machine_in(&builtin.id, &temp_dir) {
            Err(MachineStorageError::BuiltInReadOnly { id }) => {
                Some(format!("BuiltInReadOnly:{id}"))
            }
            Err(other) => Some(format!("Unexpected:{other}")),
            Ok(_) => None,
        };
        let shadow_clone_err =
            match clone_machine_definition(builtin, &builtin.id, "Shadow Machine") {
                Err(MachineStorageError::BuiltInReadOnly { id }) => {
                    Some(format!("BuiltInReadOnly:{id}"))
                }
                Err(other) => Some(format!("Unexpected:{other}")),
                Ok(_) => None,
            };

        let mut cloned = clone_machine_definition(builtin, custom_id, custom_name.to_string())
            .map_err(|e| StepError::Execution(format!("clone custom machine failed: {e}")))?;
        cloned.travel_mm.x_mm = new_x_travel_mm;
        save_user_machine_in(&cloned, &temp_dir)
            .map_err(|e| StepError::Execution(format!("save custom machine failed: {e}")))?;

        let all = load_available_machines_in(Some(&temp_dir), None);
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
        let machines = builtin_machine_definitions();
        let machine = machines
            .iter()
            .find(|m| m.id.eq_ignore_ascii_case(&req.machine_id))
            .cloned()
            .ok_or_else(|| StepError::Execution(format!("unknown machine '{}'", req.machine_id)))?;
        let init_mat = resolve_workpiece_material(Some(&ProjectMaterialSelection::builtin(
            &req.initial_material_id,
        )));
        let uncovered_mat = resolve_workpiece_material(Some(&ProjectMaterialSelection::builtin(
            &req.uncovered_material_id,
        )));

        let mut cutter = Tool {
            id: ToolId("bdd_m127_cutter".to_string()),
            tool_number: 42,
            length_offset_number: 42,
            diameter_offset_number: 42,
            name: "BDD M127 Flat Endmill".to_string(),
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

        let mut project = ProjectDocument::new("M127 Derived Preset Mismatch");
        project.machine_id = Some(machine.id.clone());
        project.workpiece_material =
            Some(ProjectMaterialSelection::builtin(&req.initial_material_id));
        project.ensure_tool_embedded(&cutter);

        let mut op = Operation::new("op_pocket", "Pocket 1", OperationKind::Pocket2D);
        op.tool_id = Some(cutter.id.clone());
        op.preset_id = Some(initial_preset_id.clone());
        op.feed_overrides.spindle_rpm = Some(req.manual_rpm_override);
        if let Some(setup) = project.setups.first_mut() {
            setup.operations.push(op);
        }

        // Switch project material to uncovered material without applying presets yet
        project.workpiece_material = Some(ProjectMaterialSelection::builtin(
            &req.uncovered_material_id,
        ));
        let summary_before_apply = project.preset_match_summary();
        let advisor_before = analyze_project_machinability(&project, &machine, None);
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

        // Apply matching presets with Undo history
        let mut history = UndoHistory::new(32);
        history.record_before_edit("Apply Matching Presets", None, &project);
        let updated_count = project.apply_matching_presets_for_material();

        let summary_after_apply = project.preset_match_summary();
        let advisor_after = analyze_project_machinability(&project, &machine, None);
        let advisor_mismatch_warning_after = advisor_after.setups.iter().any(|s| {
            s.operations.iter().any(|o| {
                o.findings
                    .iter()
                    .any(|f| f.kind == MachinabilityCheckKind::PresetMaterialMismatch)
            })
        });

        let op_after = project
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

        // Undo restores the prior preset cleanly
        let _ = history.undo(&mut project);
        let preset_id_after_undo = project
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
        let machines = builtin_machine_definitions();
        let machine = machines
            .iter()
            .find(|m| m.id.eq_ignore_ascii_case(&req.machine_id))
            .cloned()
            .ok_or_else(|| StepError::Execution(format!("unknown machine '{}'", req.machine_id)))?;

        let cutter = Tool {
            id: ToolId("bdd_m127_no_preset_cutter".to_string()),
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

        let mut project = ProjectDocument::new("M127 Materialize Preset");
        project.machine_id = Some(machine.id.clone());
        project.workpiece_material = Some(ProjectMaterialSelection::builtin(&req.material_id));
        project.ensure_tool_embedded(&cutter);

        let mut op = Operation::new("op_mat", "Pocket 1", OperationKind::Pocket2D);
        op.tool_id = Some(cutter.id.clone());
        op.preset_id = Some(AUTO_MATERIAL_PRESET_ID.to_string());
        if let Some(setup) = project.setups.first_mut() {
            setup.operations.push(op);
        }

        let saved_preset_id = project
            .materialize_derived_preset_for_op(0, 0, Some(machine.spindle.max_rpm))
            .ok_or_else(|| {
                StepError::Execution("materialize_derived_preset_for_op returned None".to_string())
            })?;

        let temp_dir = create_private_temp_extract_dir("bdd_inproc_materialize")
            .map_err(|e| StepError::Execution(format!("create temp dir: {e}")))?;
        let _guard = TempExtractGuard::new(temp_dir.clone());
        let proj_path = temp_dir.join("materialized.chip.toml");
        project
            .save_to_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("save materialized project: {e}")))?;
        let reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload materialized project: {e}")))?;

        let reloaded_op_preset_id = reloaded
            .setups
            .first()
            .and_then(|s| s.operations.first())
            .and_then(|o| o.preset_id.clone());
        let reloaded_tool = reloaded
            .tool(&cutter.id)
            .ok_or_else(|| StepError::Assertion("reloaded tool missing".to_string()))?;
        let reloaded_preset = reloaded_tool
            .presets
            .iter()
            .find(|p| p.id == saved_preset_id)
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
        let machines = builtin_machine_definitions();
        let source_machine = machines
            .iter()
            .find(|m| m.id.eq_ignore_ascii_case(&req.source_machine_id))
            .cloned()
            .ok_or_else(|| {
                StepError::Execution(format!(
                    "unknown source machine '{}'",
                    req.source_machine_id
                ))
            })?;
        let target_machine = machines
            .iter()
            .find(|m| m.id.eq_ignore_ascii_case(&req.target_machine_id))
            .cloned()
            .ok_or_else(|| {
                StepError::Execution(format!(
                    "unknown target machine '{}'",
                    req.target_machine_id
                ))
            })?;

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

        // Persist user global tool to a private temp config file and reload
        let temp_dir = create_private_temp_extract_dir("bdd_inproc_global_tools")
            .map_err(|e| StepError::Execution(format!("create temp dir: {e}")))?;
        let _guard = TempExtractGuard::new(temp_dir.clone());
        let tools_path = temp_dir.join("default.tools.toml");
        let user_lib = ToolLibrary {
            schema_version: ToolLibrary::CURRENT_SCHEMA_VERSION,
            name: "BDD User Global Tools".to_string(),
            tools: vec![custom_tool.clone()],
        };
        let builtin_ids = builtin_global_tool_ids();
        save_user_global_tool_library_to(&user_lib, &tools_path, &builtin_ids)
            .map_err(|e| StepError::Execution(format!("save user global tools: {e}")))?;
        let reloaded_user_lib = load_user_global_tool_library_from(&tools_path)
            .map_err(|e| StepError::Execution(format!("load user global tools: {e}")))?;

        let source_cat = build_global_tool_catalog(
            Some(&reloaded_user_lib),
            &machines,
            Some(&source_machine.id),
        );
        let source_preferred_count = source_cat.preferred_tools().len();
        let source_total_count = source_cat.library.tools.len();
        let custom_tool_present_on_source = source_cat.library.tool(&custom_tool.id).is_some();
        let custom_tool_preferred_on_source = source_cat.is_preferred(&custom_tool.id);

        // Pick a built-in tool preferred by target_machine that is NOT preferred by source_machine
        let target_cat = build_global_tool_catalog(
            Some(&reloaded_user_lib),
            &machines,
            Some(&target_machine.id),
        );
        let foreign_tool = target_cat
            .preferred_tools()
            .into_iter()
            .find(|t| {
                matches!(t.geometry, CutterGeometry::FlatEndmill { .. })
                    && !source_cat.is_preferred(&t.id)
            })
            .cloned()
            .ok_or_else(|| {
                StepError::Execution(format!(
                    "no flat endmill preferred on '{}' but not on '{}'",
                    target_machine.id, source_machine.id
                ))
            })?;
        let foreign_builtin_present_on_source = source_cat.library.tool(&foreign_tool.id).is_some();
        let foreign_builtin_preferred_on_source = source_cat.is_preferred(&foreign_tool.id);

        // Assign both the foreign built-in tool and the custom global tool on source_machine
        let mut project = ProjectDocument::new("M127 Global Tool Library");
        project.machine_id = Some(source_machine.id.clone());
        let src_foreign = source_cat
            .library
            .tool(&foreign_tool.id)
            .cloned()
            .ok_or_else(|| StepError::Assertion("foreign tool missing on source".to_string()))?;
        let src_custom = source_cat
            .library
            .tool(&custom_tool.id)
            .cloned()
            .ok_or_else(|| StepError::Assertion("custom tool missing on source".to_string()))?;
        project.ensure_tool_embedded(&src_foreign);
        project.ensure_tool_embedded(&src_custom);

        let mut op_foreign =
            Operation::new("op_foreign", "Pocket Foreign", OperationKind::Pocket2D);
        op_foreign.tool_id = Some(src_foreign.id.clone());
        let mut op_custom = Operation::new("op_custom", "Contour Custom", OperationKind::Contour2D);
        op_custom.tool_id = Some(src_custom.id.clone());
        if let Some(setup) = project.setups.first_mut() {
            setup.operations.push(op_foreign);
            setup.operations.push(op_custom);
        }
        let assigned_foreign_tool_id_on_source = project.setups[0].operations[0]
            .tool_id
            .as_ref()
            .map(|id| id.0.clone());
        let assigned_custom_tool_id_on_source = project.setups[0].operations[1]
            .tool_id
            .as_ref()
            .map(|id| id.0.clone());

        // Switch project machine to target_machine and verify priority + cross-machine availability
        project.apply_machine_defaults(&target_machine, true);
        let target_preferred_count = target_cat.preferred_tools().len();
        let foreign_builtin_preferred_on_target = target_cat.is_preferred(&foreign_tool.id);
        let custom_tool_present_on_target = target_cat.library.tool(&custom_tool.id).is_some();

        let tgt_custom = target_cat
            .library
            .tool(&custom_tool.id)
            .cloned()
            .ok_or_else(|| StepError::Assertion("custom tool missing on target".to_string()))?;
        project.ensure_tool_embedded(&tgt_custom);
        let mut op_after_switch = Operation::new(
            "op_after_switch",
            "Post-Switch Pocket",
            OperationKind::Pocket2D,
        );
        op_after_switch.tool_id = Some(tgt_custom.id.clone());
        if let Some(setup) = project.setups.first_mut() {
            setup.operations.push(op_after_switch);
        }
        let assigned_custom_tool_id_after_switch = project.setups[0]
            .operations
            .last()
            .and_then(|o| o.tool_id.as_ref())
            .map(|id| id.0.clone());

        Ok(DriverGlobalToolCatalogOutcome {
            source_preferred_count,
            source_total_count,
            custom_tool_present_on_source,
            custom_tool_preferred_on_source,
            foreign_builtin_tool_id: foreign_tool.id.0,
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
