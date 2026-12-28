//! Measurement, reach analysis, machinability advisor, feeds & speeds, material presets,
//! post/machine profile guards, and global tool catalog in-process actions.

use std::path::Path;

use chip_cad::{
    CadDocument, FaceId, MeasurementResult, TopologyGraph, measure_pair, measure_single,
    snap_brep_face_to_measure_target,
};
use chip_cam::{
    MachinabilitySeverity, Operation, OperationKind, ReachAnalysisResult,
    analyze_machinability_reach, apply_machinability_fix,
};
use chip_gui::panels::project_properties::ProjectPropertiesActions;
use chip_machines::{
    MachineDefinition, MachineStorageError, build_global_tool_catalog, builtin_global_tool_ids,
    builtin_machine_definitions, clone_machine_definition, delete_user_machine_in,
    export_machine_to_path, import_machine_from_path_in, load_available_machines_in,
    save_user_machine_in,
};
use chip_math::RigidFrame3;
use chip_post::{
    PostError, PostProfile, clone_post_profile, delete_user_post_profile_in,
    export_post_profile_to_path, import_post_profile_from_path_in, load_available_post_profiles_in,
    save_user_post_profile_in,
};
use chip_project::{
    CommandOutcome, ProjectCommand, ProjectDocument, ProjectMachinabilityReport, ProjectSession,
    analyze_project_machinability,
};
use chip_tools::{
    CutterGeometry, CuttingPreset, ProjectMaterialSelection, SurfaceSpeedPresetSpec, Tool, ToolId,
    ToolLibrary, compute_adaptive_thinning_feed, compute_radial_chip_thinning,
    load_user_global_tool_library_from, match_best_preset_for_material, resolve_workpiece_material,
    save_user_global_tool_library_to,
};

use crate::{
    builders::gui_harness::new_headless_app,
    driver::{
        DriverAdvisorFixOutcome, DriverFeedsCalcRequest, DriverFeedsCalcResult,
        DriverGlobalToolCatalogView, DriverGlobalToolEntry, DriverMachineProfileAction,
        DriverPostProfileAction, in_process::InProcessDriver,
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
            } => clone_post_profile(source, target_id, target_name.to_string())
                .and_then(|cloned| save_user_post_profile_in(&cloned, config_dir).map(|_| ())),
            DriverPostProfileAction::EditCoordDecimals {
                profile,
                coord_decimals,
            } => {
                let mut edited = profile.clone();
                edited.coord_decimals = coord_decimals;
                save_user_post_profile_in(&edited, config_dir).map(|_| ())
            }
            DriverPostProfileAction::Delete { id } => delete_user_post_profile_in(id, config_dir),
            DriverPostProfileAction::Export { id, dest } => {
                let found = load_available_post_profiles_in(Some(config_dir), None)
                    .into_iter()
                    .find(|p| p.id.eq_ignore_ascii_case(id));
                match found {
                    Some(prof) => export_post_profile_to_path(&prof, dest),
                    None => Err(PostError::UnknownProfile {
                        id_or_path: id.to_string(),
                    }),
                }
            }
            DriverPostProfileAction::Import { src } => {
                let existing: Vec<String> = load_available_post_profiles_in(Some(config_dir), None)
                    .into_iter()
                    .map(|p| p.id)
                    .collect();
                import_post_profile_from_path_in(src, config_dir, &existing).map(|_| ())
            }
        };
        Ok(res)
    }

    pub(super) fn list_post_profiles_impl(
        &mut self,
        config_dir: &Path,
    ) -> Result<Vec<PostProfile>, StepError> {
        Ok(load_available_post_profiles_in(Some(config_dir), None))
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
            } => clone_machine_definition(source, target_id, target_name.to_string())
                .and_then(|cloned| save_user_machine_in(&cloned, config_dir).map(|_| ()))
                .map_err(fmt_err),
            DriverMachineProfileAction::EditXTravel {
                machine,
                x_travel_mm,
            } => {
                let mut edited = machine.clone();
                edited.travel_mm.x_mm = x_travel_mm;
                save_user_machine_in(&edited, config_dir)
                    .map(|_| ())
                    .map_err(fmt_err)
            }
            DriverMachineProfileAction::Delete { id } => {
                delete_user_machine_in(id, config_dir).map_err(fmt_err)
            }
            DriverMachineProfileAction::Export { id, dest } => {
                let found = load_available_machines_in(Some(config_dir), None)
                    .into_iter()
                    .find(|m| m.id.eq_ignore_ascii_case(id));
                match found {
                    Some(m) => export_machine_to_path(&m, dest).map_err(fmt_err),
                    None => Err(fmt_err(MachineStorageError::UnknownMachine {
                        id_or_path: id.to_string(),
                    })),
                }
            }
            DriverMachineProfileAction::Import { src } => {
                let existing: Vec<String> = load_available_machines_in(Some(config_dir), None)
                    .into_iter()
                    .map(|m| m.id)
                    .collect();
                import_machine_from_path_in(src, config_dir, &existing, None)
                    .map(|_| ())
                    .map_err(fmt_err)
            }
        };
        Ok(res)
    }

    pub(super) fn list_machine_profiles_impl(
        &mut self,
        config_dir: &Path,
    ) -> Result<Vec<MachineDefinition>, StepError> {
        Ok(load_available_machines_in(Some(config_dir), None))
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
        let mut session = ProjectSession::from_parts(
            std::mem::replace(project, ProjectDocument::new("")),
            std::mem::take(&mut self.undo_history),
        );
        let cmd = if apply_matching_presets {
            ProjectCommand::ApplyMatchingMaterialPresets {
                workpiece_material: Some(ProjectMaterialSelection::builtin(material_id)),
                undo_label: Some("Apply Workpiece Material Presets".to_string()),
            }
        } else {
            ProjectCommand::UpdateProjectProperties {
                name: None,
                display_units: None,
                workpiece_material: Some(ProjectMaterialSelection::builtin(material_id)),
                machine_id: None,
                machine_definition: None,
                sync_setups: false,
                apply_matching_presets: false,
                undo_label: Some("Update Workpiece Material".to_string()),
                undo_coalesce_key: None,
            }
        };
        let res = session.execute(cmd);
        let (doc, history) = session.into_parts();
        *project = doc;
        self.undo_history = history;
        match res {
            Ok(CommandOutcome::MaterialPresetsApplied {
                updated_op_count, ..
            }) => Ok(updated_op_count),
            Ok(CommandOutcome::ProjectPropertiesUpdated {
                presets_updated, ..
            }) => Ok(presets_updated),
            Ok(other) => Err(StepError::Execution(format!(
                "unexpected outcome applying workpiece material: {other:?}"
            ))),
            Err(e) => Err(StepError::Execution(format!(
                "apply workpiece material presets failed: {e}"
            ))),
        }
    }

    pub(super) fn undo_last_project_edit_impl(
        &mut self,
        project: &mut ProjectDocument,
        _fallback_snapshot: &ProjectDocument,
    ) -> Result<bool, StepError> {
        Ok(self.undo_history.undo(project).is_some())
    }

    pub(super) fn check_machinability_advisor_impl(
        &mut self,
        project: &ProjectDocument,
        machine: &MachineDefinition,
    ) -> Result<ProjectMachinabilityReport, StepError> {
        Ok(analyze_project_machinability(project, machine, None))
    }

    pub(super) fn materialize_derived_preset_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        op_idx: usize,
        machine_max_rpm: Option<f64>,
    ) -> Result<String, StepError> {
        let mut session = ProjectSession::from_parts(
            std::mem::replace(project, ProjectDocument::new("")),
            std::mem::take(&mut self.undo_history),
        );
        let res = session.execute(ProjectCommand::MaterializeOperationDerivedPreset {
            setup_idx,
            op_idx,
            tool_fallback: None,
            max_spindle_rpm: machine_max_rpm,
        });
        let (doc, history) = session.into_parts();
        *project = doc;
        self.undo_history = history;
        match res {
            Ok(CommandOutcome::OperationDerivedPresetMaterialized { preset_id, .. }) => {
                Ok(preset_id)
            }
            Ok(other) => Err(StepError::Execution(format!(
                "unexpected outcome from MaterializeOperationDerivedPreset: {other:?}"
            ))),
            Err(e) => Err(StepError::Execution(format!(
                "MaterializeOperationDerivedPreset failed: {e}"
            ))),
        }
    }

    pub(super) fn register_and_list_global_tools_impl(
        &mut self,
        config_dir: &Path,
        custom_tool: &Tool,
        machine_ids: &[&str],
    ) -> Result<Vec<DriverGlobalToolCatalogView>, StepError> {
        let machines = builtin_machine_definitions();
        let tools_path = config_dir.join("default.tools.toml");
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

        let mut views = Vec::with_capacity(machine_ids.len());
        for &machine_id in machine_ids {
            let cat =
                build_global_tool_catalog(Some(&reloaded_user_lib), &machines, Some(machine_id));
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
        config_dir: &Path,
        _custom_tool: &Tool,
        switch_machine_id: Option<&str>,
        op_kind: OperationKind,
        op_id: &str,
        tool_id: &str,
    ) -> Result<Option<String>, StepError> {
        let machines = builtin_machine_definitions();
        if let Some(target_id) = switch_machine_id {
            let target_machine = machines
                .iter()
                .find(|m| m.id.eq_ignore_ascii_case(target_id))
                .ok_or_else(|| {
                    StepError::Execution(format!("unknown target machine '{target_id}'"))
                })?;
            let mut session = ProjectSession::from_parts(
                std::mem::replace(project, ProjectDocument::new("")),
                std::mem::take(&mut self.undo_history),
            );
            let res = session.execute(ProjectCommand::UpdateProjectProperties {
                name: None,
                display_units: None,
                workpiece_material: None,
                machine_id: Some(target_machine.id.clone()),
                machine_definition: Some(Box::new(target_machine.clone())),
                sync_setups: true,
                apply_matching_presets: false,
                undo_label: None,
                undo_coalesce_key: None,
            });
            let (doc, history) = session.into_parts();
            *project = doc;
            self.undo_history = history;
            res.map_err(|e| StepError::Execution(format!("apply machine defaults: {e}")))?;
        }

        let tools_path = config_dir.join("default.tools.toml");
        let user_lib = load_user_global_tool_library_from(&tools_path)
            .map_err(|e| StepError::Execution(format!("load user global tools: {e}")))?;
        let cat =
            build_global_tool_catalog(Some(&user_lib), &machines, project.machine_id.as_deref());
        let tid = ToolId(tool_id.to_string());
        let tool = cat
            .library
            .tool(&tid)
            .cloned()
            .ok_or_else(|| StepError::Assertion(format!("global tool '{tool_id}' missing")))?;
        project.ensure_tool_embedded(&tool);

        let mut op = Operation::new(op_id, format!("Global Tool Op {op_id}"), op_kind);
        op.tool_id = Some(tool.id.clone());
        let setup = project
            .setups
            .first_mut()
            .ok_or_else(|| StepError::MissingState("setup 0".to_string()))?;
        setup.operations.push(op);
        Ok(setup
            .operations
            .last()
            .and_then(|o| o.tool_id.as_ref())
            .map(|id| id.0.clone()))
    }
}
