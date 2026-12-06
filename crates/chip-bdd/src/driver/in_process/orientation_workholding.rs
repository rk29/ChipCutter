//! In-process driver actions for orientation & workholding: rotary module fixtures, SMW plate
//! alias & opposing clamps, per-setup model pose carryover & undo, and oriented stock volumetric
//! simulation & roundtrip.

use chip_cam::{FixtureKind, FixturePlatePreset, RotaryChuckKind};
use chip_machines::resolve_machine_definition_in;
use chip_project::{
    AllSetupsSimRequest, ProjectDocument, SetupSimRequest, TempExtractGuard, ToolpathCache,
    UndoHistory, add_rotary_module_fixture_in_setup, apply_fixture_plate_workflow_plan,
    build_fixture_plate_workflow, create_private_temp_extract_dir, generate_project_blocking,
    resolve_setup_kinematics, simulate_all_setups, simulate_project_setup,
};
use chip_sim::{
    SetupSimulationResult, SimComputeBackendChoice, SimDiagnosticCounts, SimEngineKind,
    SimResolution, SimVerificationConfig,
};

use crate::{
    driver::{
        DriverOrientedStockOutcome, DriverOrientedStockRequest, DriverPerSetupModelPoseOutcome,
        DriverPerSetupModelPoseRequest, DriverRotaryFixtureOutcome, DriverRotaryFixtureRequest,
        DriverSimResult, DriverSmwAliasClampsOutcome, DriverSmwAliasClampsRequest,
        in_process::InProcessDriver,
        orientation_workholding_shared::{
            build_oriented_stock_project, build_rotary_fixture_project,
            build_smw_plate_flip_project, build_two_setup_model_pose_project,
            compute_per_setup_poses, inspect_plate_opposing_clamps,
            inspect_rotary_fixture_geometry,
        },
    },
    registry::StepError,
};

impl InProcessDriver {
    pub(super) fn exercise_rotary_module_fixture_impl(
        &mut self,
        req: &DriverRotaryFixtureRequest,
    ) -> Result<DriverRotaryFixtureOutcome, StepError> {
        let (mut enc_proj, cad_doc, _) = build_rotary_fixture_project(req, true)?;
        let f_idx = add_rotary_module_fixture_in_setup(&mut enc_proj, 0, req.preset)
            .ok_or_else(|| StepError::Execution("add rotary module fixture".to_string()))?;

        let (default_chuck_is_four_jaw, applied_chuck_kind, applied_jaw_orientation, has_tailstock) =
            if let FixtureKind::RotaryModule(rot) = &mut enc_proj.setups[0].fixtures[f_idx].kind {
                let def4 = rot.chuck_kind == RotaryChuckKind::FourJaw;
                rot.chuck_kind = req.chuck_kind;
                rot.jaw_orientation = req.jaw_orientation;
                rot.include_tailstock = req.include_tailstock;
                (
                    def4,
                    rot.chuck_kind,
                    rot.jaw_orientation,
                    rot.include_tailstock,
                )
            } else {
                return Err(StepError::Assertion(
                    "expected FixtureKind::RotaryModule".to_string(),
                ));
            };

        let (resolved_triangle_count, resolved_span_u_mm) =
            inspect_rotary_fixture_geometry(&enc_proj.setups[0], &cad_doc, enc_proj.display_units)?;

        let mut enc_cache = ToolpathCache::new(32);
        let enc_batch = generate_project_blocking(&mut enc_proj, &cad_doc, &mut enc_cache, 1);
        if !enc_batch.is_ok() {
            return Err(StepError::Execution(format!(
                "encroaching rotary op generation failed: {:?}",
                enc_batch.errors
            )));
        }
        let enc_sim = simulate_project_setup(&SetupSimRequest {
            project: &enc_proj,
            setup_idx: 0,
            cad_doc: &cad_doc,
            cad_revision: 1,
            cache: &enc_cache,
            project_dir: None,
            resolution: SimResolution::Standard,
            engine: SimEngineKind::Heightmap,
            backend_choice: SimComputeBackendChoice::Cpu,
            kinematics: resolve_setup_kinematics(&enc_proj, 0, None),
            verify_config: SimVerificationConfig::default(),
            cancel: None,
            progress: None,
        })
        .map_err(|e| StepError::Execution(format!("simulate encroaching rotary setup: {e}")))?;
        let encroaching_fixture_collisions = enc_sim.diagnostic_counts().fixture_collision;

        let (mut safe_proj, _, _) = build_rotary_fixture_project(req, false)?;
        let safe_f_idx = add_rotary_module_fixture_in_setup(&mut safe_proj, 0, req.preset)
            .ok_or_else(|| StepError::Execution("add safe rotary module fixture".to_string()))?;
        if let FixtureKind::RotaryModule(rot) = &mut safe_proj.setups[0].fixtures[safe_f_idx].kind {
            rot.chuck_kind = req.chuck_kind;
            rot.jaw_orientation = req.jaw_orientation;
            rot.include_tailstock = req.include_tailstock;
        }
        let mut safe_cache = ToolpathCache::new(32);
        let safe_batch = generate_project_blocking(&mut safe_proj, &cad_doc, &mut safe_cache, 1);
        if !safe_batch.is_ok() {
            return Err(StepError::Execution(format!(
                "safe rotary op generation failed: {:?}",
                safe_batch.errors
            )));
        }
        let safe_sim = simulate_project_setup(&SetupSimRequest {
            project: &safe_proj,
            setup_idx: 0,
            cad_doc: &cad_doc,
            cad_revision: 1,
            cache: &safe_cache,
            project_dir: None,
            resolution: SimResolution::Standard,
            engine: SimEngineKind::Heightmap,
            backend_choice: SimComputeBackendChoice::Cpu,
            kinematics: resolve_setup_kinematics(&safe_proj, 0, None),
            verify_config: SimVerificationConfig::default(),
            cancel: None,
            progress: None,
        })
        .map_err(|e| StepError::Execution(format!("simulate safe rotary setup: {e}")))?;
        let safe_fixture_collisions = safe_sim.diagnostic_counts().fixture_collision;

        Ok(DriverRotaryFixtureOutcome {
            default_chuck_is_four_jaw,
            applied_chuck_kind,
            applied_jaw_orientation,
            has_tailstock,
            resolved_triangle_count,
            resolved_span_u_mm,
            encroaching_fixture_collisions,
            safe_fixture_collisions,
        })
    }

    pub(super) fn exercise_smw_plate_alias_and_opposing_clamps_impl(
        &mut self,
        req: &DriverSmwAliasClampsRequest,
    ) -> Result<DriverSmwAliasClampsOutcome, StepError> {
        let smw_default_pattern = FixturePlatePreset::SmwMetric20mm.default_pattern();
        let cfg_dir = create_private_temp_extract_dir("bdd_ip_makera_z1")
            .map_err(|e| StepError::Execution(format!("temp dir: {e}")))?;
        let _guard = TempExtractGuard::new(cfg_dir.clone());
        let resolved_m =
            resolve_machine_definition_in("makera-z1", Some(&cfg_dir), None).map_err(|e| {
                StepError::Assertion(format!("failed to resolve 'makera-z1' alias: {e}"))
            })?;

        let (mut project, cad_doc, _, cfg) =
            build_smw_plate_flip_project(req.part_size_xyz_mm, req.flip_axis)?;
        let plan = build_fixture_plate_workflow(
            &cad_doc,
            &project.setups[0],
            &project.sketches,
            &project.tools,
            project.display_units,
            &cfg,
        )
        .map_err(|e| StepError::Execution(format!("plan SMW plate flip: {e}")))?;
        let applied = apply_fixture_plate_workflow_plan(&mut project, 0, plan)
            .map_err(|e| StepError::Execution(format!("apply SMW plate flip: {e}")))?;
        let (clamp_count, clamp_inward_dot) =
            inspect_plate_opposing_clamps(&project.setups[applied.setup1_idx])?;

        let mut cache = ToolpathCache::new(64);
        let batch = generate_project_blocking(&mut project, &cad_doc, &mut cache, 1);
        if !batch.is_ok() {
            return Err(StepError::Execution(format!(
                "generate SMW plate flip ops: {:?}",
                batch.errors
            )));
        }
        let sims = simulate_all_setups(&AllSetupsSimRequest {
            project: &project,
            cad_doc: &cad_doc,
            cad_revision: 1,
            cache: &cache,
            project_dir: None,
            resolution: SimResolution::Standard,
            engine: SimEngineKind::TriDexel,
            backend_choice: SimComputeBackendChoice::Cpu,
            verify_config: SimVerificationConfig::default(),
            cancel: None,
            progress: None,
        })
        .map_err(|e| StepError::Execution(format!("simulate SMW plate flip setups: {e}")))?;
        let sim_counts: SimDiagnosticCounts = sims
            .iter()
            .map(SetupSimulationResult::diagnostic_counts)
            .sum();
        let sim_fixture_collisions = sim_counts.fixture_collision;
        let sim_rapid_crashes = sim_counts.rapid_into_stock;

        Ok(DriverSmwAliasClampsOutcome {
            smw_default_pattern,
            alias_resolved_id: resolved_m.id,
            alias_resolved_name: resolved_m.name,
            clamp_count,
            clamp_inward_dot,
            sim_fixture_collisions,
            sim_rapid_crashes,
        })
    }

    pub(super) fn exercise_per_setup_model_pose_carryover_and_undo_impl(
        &mut self,
        req: &DriverPerSetupModelPoseRequest,
    ) -> Result<DriverPerSetupModelPoseOutcome, StepError> {
        let (mut project, cad_doc, _) = build_two_setup_model_pose_project(req)?;
        let (pose1, pose2) = compute_per_setup_poses(req, &cad_doc)?;

        let mut history = UndoHistory::default();
        history.record_before_edit("Set Setup 1 Model Pose", None, &project);
        project.apply_setup_model_transform(0, pose1);
        let setup1_pose_before_s2 = project.setups[0].model_transform;

        history.record_before_edit("Set Setup 2 Model Pose", None, &project);
        project.apply_setup_model_transform(1, pose2);
        let setup1_pose_unchanged_after_setup2_edit =
            project.setups[0].model_transform == setup1_pose_before_s2;

        let rs1 = project.setups[0]
            .resolve_with_sketches(&cad_doc, &project.sketches, project.display_units)
            .map_err(|e| StepError::Execution(format!("resolve setup 1: {e}")))?;
        let rs2 = project.setups[1]
            .resolve_with_sketches(&cad_doc, &project.sketches, project.display_units)
            .map_err(|e| StepError::Execution(format!("resolve setup 2: {e}")))?;
        let s1_sz = rs1.model_aabb_wcs.size();
        let s2_sz = rs2.model_aabb_wcs.size();

        let mut cache = ToolpathCache::new(64);
        let batch = generate_project_blocking(&mut project, &cad_doc, &mut cache, 1);
        if !batch.is_ok() {
            return Err(StepError::Execution(format!(
                "generate two-setup posed ops: {:?}",
                batch.errors
            )));
        }
        let sims = simulate_all_setups(&AllSetupsSimRequest {
            project: &project,
            cad_doc: &cad_doc,
            cad_revision: 1,
            cache: &cache,
            project_dir: None,
            resolution: SimResolution::Standard,
            engine: SimEngineKind::TriDexel,
            backend_choice: SimComputeBackendChoice::Cpu,
            verify_config: SimVerificationConfig::default(),
            cancel: None,
            progress: None,
        })
        .map_err(|e| StepError::Execution(format!("simulate two-setup carryover: {e}")))?;
        if sims.len() < 2 {
            return Err(StepError::Assertion(
                "expected 2 setup simulation results".to_string(),
            ));
        }
        let sim1 = DriverSimResult::from_in_process(sims[0].clone());
        let sim2 = DriverSimResult::from_in_process(sims[1].clone());
        let total_critical_errors = sim1.critical_error_count + sim2.critical_error_count;

        let setup1_pose_applied = project.setups[0].model_transform;
        let setup2_pose_applied = project.setups[1].model_transform;
        let _ = history.undo(&mut project);
        let pose_restored_after_undo = project.setups[1].model_transform.is_identity()
            && project.setups[0].model_transform == setup1_pose_applied;

        Ok(DriverPerSetupModelPoseOutcome {
            setup1_model_aabb_size: [s1_sz.x, s1_sz.y, s1_sz.z],
            setup2_model_aabb_size: [s2_sz.x, s2_sz.y, s2_sz.z],
            setup1_pose_unchanged_after_setup2_edit,
            setup1_pose_applied,
            setup2_pose_applied,
            carryover_from_setup1: sim2.carried_over_from_setup,
            setup1_removed_volume_mm3: sim1.removed_volume_mm3,
            setup2_starting_volume_mm3: sim2.starting_stock_volume_mm3,
            setup2_initial_volume_mm3: sim2.initial_stock_volume_mm3,
            total_critical_errors,
            pose_restored_after_undo,
        })
    }

    pub(super) fn exercise_oriented_stock_volumetric_sim_and_roundtrip_impl(
        &mut self,
        req: &DriverOrientedStockRequest,
    ) -> Result<DriverOrientedStockOutcome, StepError> {
        let (mut project, cad_doc, _, stock_xf) = build_oriented_stock_project(req)?;
        project.apply_setup_stock_transform(0, stock_xf);
        let requires_volumetric_sim = project.setups[0].requires_volumetric_sim(&project.tools);

        let toml_text = project
            .to_toml_string()
            .map_err(|e| StepError::Execution(format!("serialize oriented stock project: {e}")))?;
        let reloaded = ProjectDocument::from_toml_str(&toml_text)
            .map_err(|e| StepError::Execution(format!("reload oriented stock project: {e}")))?;
        let reloaded_stock_transform = reloaded.setups[0].stock_transform;

        let mut cache = ToolpathCache::new(64);
        let batch = generate_project_blocking(&mut project, &cad_doc, &mut cache, 1);
        if !batch.is_ok() {
            return Err(StepError::Execution(format!(
                "generate oriented stock ops: {:?}",
                batch.errors
            )));
        }
        let facing_and_roughing_generated = batch.generated.len() >= 2
            && batch
                .generated
                .iter()
                .all(|(_, _, tp)| !tp.events.is_empty());

        // Request Heightfield to prove Setup::requires_volumetric_sim() auto-promotes to TriDexel.
        let sim = simulate_project_setup(&SetupSimRequest {
            project: &project,
            setup_idx: 0,
            cad_doc: &cad_doc,
            cad_revision: 1,
            cache: &cache,
            project_dir: None,
            resolution: SimResolution::Standard,
            engine: SimEngineKind::Heightmap,
            backend_choice: SimComputeBackendChoice::Cpu,
            kinematics: resolve_setup_kinematics(&project, 0, None),
            verify_config: SimVerificationConfig::default(),
            cancel: None,
            progress: None,
        })
        .map_err(|e| StepError::Execution(format!("simulate oriented stock: {e}")))?;
        let sim_res = DriverSimResult::from_in_process(sim);

        Ok(DriverOrientedStockOutcome {
            requires_volumetric_sim,
            sim_stock_kind: sim_res.stock_kind,
            facing_and_roughing_generated,
            removed_volume_mm3: sim_res.removed_volume_mm3,
            critical_error_count: sim_res.critical_error_count,
            reloaded_stock_transform,
        })
    }
}
