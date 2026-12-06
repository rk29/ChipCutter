//! Headless GUI driver actions for orientation & workholding: rotary module fixtures, SMW plate
//! alias & opposing clamps, per-setup model pose carryover & undo, and oriented stock volumetric
//! simulation & roundtrip.

use chip_cam::{FixtureKind, FixturePlatePreset, OperationStatus, RotaryChuckKind};
use chip_machines::resolve_machine_definition_in;
use chip_project::{ProjectDocument, ToolpathCache};
use chip_sim::{
    SetupSimulationResult, SimDiagnosticCounts, SimEngineKind, SimResolution, SimVerificationConfig,
};

use crate::{
    driver::{
        DriverOrientedStockOutcome, DriverOrientedStockRequest, DriverPerSetupModelPoseOutcome,
        DriverPerSetupModelPoseRequest, DriverRotaryFixtureOutcome, DriverRotaryFixtureRequest,
        DriverSimResult, DriverSmwAliasClampsOutcome, DriverSmwAliasClampsRequest,
        gui::{GuiDriver, GuiWorkerPermit, HEADLESS_GUI_TIMEOUT},
        orientation_workholding_shared::{
            build_oriented_stock_project, build_rotary_fixture_project,
            build_smw_plate_flip_project, build_two_setup_model_pose_project,
            compute_per_setup_poses, inspect_plate_opposing_clamps,
            inspect_rotary_fixture_geometry,
        },
    },
    registry::StepError,
};

impl GuiDriver {
    pub(super) fn exercise_rotary_module_fixture_impl(
        &mut self,
        req: &DriverRotaryFixtureRequest,
    ) -> Result<DriverRotaryFixtureOutcome, StepError> {
        let _permit = GuiWorkerPermit::acquire();

        // 1. Encroaching rotary setup through ChipCutterApp headless API.
        let (enc_proj, cad_doc, _) = build_rotary_fixture_project(req, true)?;
        self.install_scene_for_driver(&enc_proj, &cad_doc, 1, &ToolpathCache::new(8), 0);
        let f_idx = self
            .app
            .add_rotary_module_fixture_headless(0, req.preset, req.include_tailstock)
            .map_err(StepError::Execution)?;

        let (default_chuck_is_four_jaw, applied_chuck_kind, applied_jaw_orientation, has_tailstock) =
            if let FixtureKind::RotaryModule(rot) =
                &mut self.app.project_mut().setups[0].fixtures[f_idx].kind
            {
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
                    "expected FixtureKind::RotaryModule on headless GUI setup".to_string(),
                ));
            };

        let (resolved_triangle_count, resolved_span_u_mm) = inspect_rotary_fixture_geometry(
            &self.app.project().setups[0],
            &cad_doc,
            self.app.project().display_units,
        )?;
        self.app
            .generate_filtered_and_wait_headless(&self.ctx, None, None, HEADLESS_GUI_TIMEOUT)
            .map_err(StepError::Execution)?;
        let enc_sim = self
            .app
            .simulate_setup_and_wait_headless(
                &self.ctx,
                0,
                SimEngineKind::Heightmap,
                SimResolution::Standard,
                SimVerificationConfig::default(),
                HEADLESS_GUI_TIMEOUT,
            )
            .map_err(StepError::Execution)?;
        let encroaching_fixture_collisions = enc_sim.diagnostic_counts().fixture_collision;

        // 2. Safe-clearance rotary setup through ChipCutterApp headless API.
        let (safe_proj, _, _) = build_rotary_fixture_project(req, false)?;
        self.install_scene_for_driver(&safe_proj, &cad_doc, 2, &ToolpathCache::new(8), 0);
        let safe_f_idx = self
            .app
            .add_rotary_module_fixture_headless(0, req.preset, req.include_tailstock)
            .map_err(StepError::Execution)?;
        if let FixtureKind::RotaryModule(rot) =
            &mut self.app.project_mut().setups[0].fixtures[safe_f_idx].kind
        {
            rot.chuck_kind = req.chuck_kind;
            rot.jaw_orientation = req.jaw_orientation;
            rot.include_tailstock = req.include_tailstock;
        }
        self.app
            .generate_filtered_and_wait_headless(&self.ctx, None, None, HEADLESS_GUI_TIMEOUT)
            .map_err(StepError::Execution)?;
        let safe_sim = self
            .app
            .simulate_setup_and_wait_headless(
                &self.ctx,
                0,
                SimEngineKind::Heightmap,
                SimResolution::Standard,
                SimVerificationConfig::default(),
                HEADLESS_GUI_TIMEOUT,
            )
            .map_err(StepError::Execution)?;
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
        let _permit = GuiWorkerPermit::acquire();
        let cfg_dir = self.workspaces.alloc_dir("bdd_gui_makera_cfg")?;
        let resolved_m =
            resolve_machine_definition_in("makera-z1", Some(&cfg_dir), None).map_err(|e| {
                StepError::Assertion(format!("failed to resolve 'makera-z1' alias: {e}"))
            })?;

        // 1. Add SMW 20mm plate via headless GUI hook and verify default StaggeredCombined pattern.
        let (plate_proj, cad_doc, _, cfg) =
            build_smw_plate_flip_project(req.part_size_xyz_mm, req.flip_axis)?;
        self.install_scene_for_driver(&plate_proj, &cad_doc, 1, &ToolpathCache::new(8), 0);
        let p_idx = self
            .app
            .add_fixture_plate_headless(0, FixturePlatePreset::SmwMetric20mm)
            .map_err(StepError::Execution)?;
        let smw_default_pattern = match &self.app.project().setups[0].fixtures[p_idx].kind {
            FixtureKind::FixturePlate { hole_pattern, .. } => *hole_pattern,
            _ => {
                return Err(StepError::Assertion(
                    "expected FixtureKind::FixturePlate".to_string(),
                ));
            }
        };

        // 2. Run modular plate flip wizard headlessly with 2 clamps & simulate all setups.
        self.install_scene_for_driver(&plate_proj, &cad_doc, 2, &ToolpathCache::new(8), 0);
        let report = self
            .app
            .run_fixture_plate_wizard_headless(cfg)
            .map_err(StepError::Execution)?;
        let (clamp_count, clamp_inward_dot) =
            inspect_plate_opposing_clamps(&self.app.project().setups[report.setup1_idx])?;

        self.app.sim_panel_mut().resolution = SimResolution::Standard;
        self.app
            .generate_filtered_and_wait_headless(&self.ctx, None, None, HEADLESS_GUI_TIMEOUT)
            .map_err(StepError::Execution)?;
        let sims = self
            .app
            .simulate_all_setups_and_wait_headless(&self.ctx, HEADLESS_GUI_TIMEOUT)
            .map_err(StepError::Execution)?;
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
        let _permit = GuiWorkerPermit::acquire();
        let (project, cad_doc, _) = build_two_setup_model_pose_project(req)?;
        let (pose1, pose2) = compute_per_setup_poses(req, &cad_doc)?;

        self.install_scene_for_driver(&project, &cad_doc, 1, &ToolpathCache::new(8), 0);
        self.app
            .set_setup_model_transform_headless(0, pose1)
            .map_err(StepError::Execution)?;
        let setup1_pose_before_s2 = self.app.project().setups[0].model_transform;

        self.app
            .set_setup_model_transform_headless(1, pose2)
            .map_err(StepError::Execution)?;
        let setup1_pose_applied = self.app.project().setups[0].model_transform;
        let setup2_pose_applied = self.app.project().setups[1].model_transform;
        let setup1_pose_unchanged_after_setup2_edit = setup1_pose_applied == setup1_pose_before_s2;

        let rs1 = self.app.project().setups[0]
            .resolve_with_sketches(
                &cad_doc,
                &self.app.project().sketches,
                self.app.project().display_units,
            )
            .map_err(|e| StepError::Execution(format!("resolve setup 1: {e}")))?;
        let rs2 = self.app.project().setups[1]
            .resolve_with_sketches(
                &cad_doc,
                &self.app.project().sketches,
                self.app.project().display_units,
            )
            .map_err(|e| StepError::Execution(format!("resolve setup 2: {e}")))?;
        let s1_sz = rs1.model_aabb_wcs.size();
        let s2_sz = rs2.model_aabb_wcs.size();

        self.app.sim_panel_mut().resolution = SimResolution::Standard;
        self.app
            .generate_filtered_and_wait_headless(&self.ctx, None, None, HEADLESS_GUI_TIMEOUT)
            .map_err(StepError::Execution)?;
        let sims = self
            .app
            .simulate_all_setups_and_wait_headless(&self.ctx, HEADLESS_GUI_TIMEOUT)
            .map_err(StepError::Execution)?;
        if sims.len() < 2 {
            return Err(StepError::Assertion(
                "expected 2 setup simulation results from GUI driver".to_string(),
            ));
        }
        let sim1 = DriverSimResult::from_in_process(sims[0].clone());
        let sim2 = DriverSimResult::from_in_process(sims[1].clone());
        let total_critical_errors = sim1.critical_error_count + sim2.critical_error_count;

        let undone = self.app.undo_headless();
        let pose_restored_after_undo = undone
            && self.app.project().setups[1].model_transform.is_identity()
            && self.app.project().setups[0].model_transform == setup1_pose_applied;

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
        let _permit = GuiWorkerPermit::acquire();
        let (project, cad_doc, _, stock_xf) = build_oriented_stock_project(req)?;
        self.install_scene_for_driver(&project, &cad_doc, 1, &ToolpathCache::new(8), 0);
        self.app
            .set_setup_stock_transform_headless(0, stock_xf)
            .map_err(StepError::Execution)?;
        let requires_volumetric_sim =
            self.app.project().setups[0].requires_volumetric_sim(&self.app.project().tools);

        let dir = self.workspaces.alloc_dir("bdd_gui_oriented_stock")?;
        let proj_path = dir.join("job.chip.toml");
        self.app
            .project()
            .save_to_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("save GUI oriented stock project: {e}")))?;
        let reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload GUI oriented stock project: {e}")))?;
        let reloaded_stock_transform = reloaded.setups[0].stock_transform;

        self.app
            .generate_filtered_and_wait_headless(&self.ctx, None, None, HEADLESS_GUI_TIMEOUT)
            .map_err(StepError::Execution)?;
        let facing_and_roughing_generated = self.app.project().setups[0]
            .operations
            .iter()
            .all(|op| op.runtime_status == OperationStatus::Clean);

        // Pass SimEngineKind::Heightfield to prove automatic Tri-Dexel promotion in GUI simulation.
        let sim = self
            .app
            .simulate_setup_and_wait_headless(
                &self.ctx,
                0,
                SimEngineKind::Heightmap,
                SimResolution::Standard,
                SimVerificationConfig::default(),
                HEADLESS_GUI_TIMEOUT,
            )
            .map_err(StepError::Execution)?;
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
