//! [`InProcessDriver`] — direct Rust crate API driver covering all 161 behavioral scenarios.

mod analysis_guards;
pub(crate) mod bundle_sketch_mesh_ops;
pub(crate) mod cad_topology_picking_ops;
mod cad_vector;
mod cam_config_commands_ops;
mod cam_ops;
pub(crate) mod cross_surface_parity_ops;
mod lifecycle_commands_ops;
mod mcp_automation;
mod measurement_queries_ops;
mod mesh_features_vcarve_ops;
pub(crate) mod models_persistence_commands_ops;
pub(crate) mod nesting_patterns_ops;
mod orientation_workholding;
pub(crate) mod part_placement_ops;
mod portable_profiles_ops;
pub(crate) mod project_tools_sketch_commands_ops;
pub(crate) mod sim_playback_ops;
mod sim_post_bundle;
pub(crate) mod surface_command_parity_ops;
pub(crate) mod tapered_cutters_ops;
pub(crate) mod tier3_cam_project_tools;
pub(crate) mod tier3_sketch_cad;
pub(crate) mod tier3_wave2_cam_project;
mod workholding;
pub(crate) mod workholding_placement_commands_ops;

use std::path::Path;

use chip_cad::CadDocument;
use chip_cli::CliRunOutput;
use chip_math::DVec2;
use chip_project::{
    CommandOutcome, ProjectCommand, ProjectDocument, ProjectSession, QueryContext, ToolpathCache,
    UndoHistory,
};

pub(crate) use sim_post_bundle::{encode_sim_stock_mesh_stl, in_process_count_non_flat_quads};
pub(crate) use workholding::{
    build_fixture_plate_summary, extract_plate_pin_and_clamp_grids, extract_plate_slot_issues,
};

use crate::{
    driver::{BddDriver, DriverKind, DriverReloadOutcome},
    registry::StepError,
};

#[derive(Debug, Clone, Copy)]
pub(super) enum SessionSlot {
    P53,
    P55,
    P56,
    P57,
    P58,
}

/// Direct in-process Rust library driver (default BDD execution driver).
#[derive(Debug, Default)]
pub struct InProcessDriver {
    pub(super) undo_history: UndoHistory,
    pub(super) p53_session: Option<ProjectSession>,
    pub(super) p54_session: Option<ProjectSession>,
    pub(super) p55_session: Option<ProjectSession>,
    pub(super) p56_session: Option<ProjectSession>,
    pub(super) p57_session: Option<ProjectSession>,
    pub(super) p58_session: Option<ProjectSession>,
    pub(super) p54_sim_results: std::collections::BTreeMap<String, chip_sim::SetupSimulationResult>,
}

impl InProcessDriver {
    /// Creates a new [`InProcessDriver`] with an empty Undo history.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn slot_mut(&mut self, slot: SessionSlot) -> &mut Option<ProjectSession> {
        match slot {
            SessionSlot::P53 => &mut self.p53_session,
            SessionSlot::P55 => &mut self.p55_session,
            SessionSlot::P56 => &mut self.p56_session,
            SessionSlot::P57 => &mut self.p57_session,
            SessionSlot::P58 => &mut self.p58_session,
        }
    }

    /// Reuses the cached [`ProjectSession`] in `slot` when its document matches `project`,
    /// otherwise opens a fresh session from `project`.
    pub(super) fn open_slot_session(
        &mut self,
        slot: SessionSlot,
        project: &ProjectDocument,
    ) -> ProjectSession {
        if let Some(existing) = self.slot_mut(slot).take()
            && existing.doc() == project
        {
            return existing;
        }
        ProjectSession::new(project.clone())
    }

    /// Writes `session`'s updated document back into `project` and stores `session` in `slot`.
    pub(super) fn finish_slot_session(
        &mut self,
        slot: SessionSlot,
        project: &mut ProjectDocument,
        session: ProjectSession,
    ) {
        *project = session.doc().clone();
        *self.slot_mut(slot) = Some(session);
    }

    /// Executes `cmd` on `slot`'s session (creating/reusing as needed) and syncs `*project`.
    pub(super) fn exec_session_cmd(
        &mut self,
        slot: SessionSlot,
        project: &mut ProjectDocument,
        label: &str,
        cmd: ProjectCommand,
    ) -> Result<CommandOutcome, StepError> {
        let mut session = self.open_slot_session(slot, project);
        let out = session
            .execute(cmd)
            .map_err(|e| StepError::Execution(format!("{label} failed: {e}")))?;
        self.finish_slot_session(slot, project, session);
        Ok(out)
    }

    /// Executes `cmd` with `QueryContext` on `slot`'s session and syncs `*project`.
    pub(super) fn exec_session_cmd_with_ctx(
        &mut self,
        slot: SessionSlot,
        project: &mut ProjectDocument,
        label: &str,
        cmd: ProjectCommand,
        ctx: &QueryContext<'_>,
    ) -> Result<CommandOutcome, StepError> {
        let mut session = self.open_slot_session(slot, project);
        let out = session
            .execute_with_context(cmd, ctx)
            .map_err(|e| StepError::Execution(format!("{label} failed: {e}")))?;
        self.finish_slot_session(slot, project, session);
        Ok(out)
    }

    /// Undoes the last command in `slot`'s session, requiring a non-empty Undo stack.
    pub(super) fn undo_slot_session(
        &mut self,
        slot: SessionSlot,
        project: &mut ProjectDocument,
        slot_name: &str,
    ) -> Result<Option<String>, StepError> {
        let mut session = self
            .slot_mut(slot)
            .take()
            .ok_or_else(|| StepError::MissingState(format!("{slot_name} for Undo")))?;
        let label = session.undo();
        if label.is_none() {
            *self.slot_mut(slot) = Some(session);
            return Err(StepError::Assertion(format!(
                "InProcess {slot_name}::undo() returned None"
            )));
        }
        self.finish_slot_session(slot, project, session);
        Ok(label)
    }

    /// Probes a single invalid command against an isolated `ProjectSession`, returning
    /// `(rejected, error_message, undo_len)` and verifying `*project` stays synced.
    pub(super) fn probe_session_fault(
        &mut self,
        project: &mut ProjectDocument,
        cmd: ProjectCommand,
        ctx: Option<&QueryContext<'_>>,
    ) -> (bool, String, usize) {
        let mut session = ProjectSession::new(project.clone());
        let res = match ctx {
            Some(c) => session.execute_with_context(cmd, c),
            None => session.execute(cmd),
        };
        let (rejected, msg) = match res {
            Ok(out) => (false, format!("unexpectedly succeeded: {out:?}")),
            Err(e) => (true, e.to_string()),
        };
        let undo_len = session.undo_len();
        *project = session.into_document();
        (rejected, msg, undo_len)
    }
}

impl BddDriver for InProcessDriver {
    crate::driver::delegates::delegate_bdd_driver_core!();
    crate::driver::delegates::delegate_bdd_driver_desktop_shared!();

    fn kind(&self) -> DriverKind {
        DriverKind::InProcess
    }

    fn require_gui(&mut self, _action: &str) -> Result<(), StepError> {
        Ok(())
    }

    fn require_in_process_only(&mut self, _action: &str) -> Result<(), StepError> {
        Ok(())
    }

    fn set_setup_part_pose(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        part_key: &chip_cad::PartKey,
        included: Option<bool>,
        transform: Option<chip_cam::SetupModelTransform>,
        model_files: &std::collections::BTreeMap<String, Vec<u8>>,
    ) -> Result<(), StepError> {
        let part_cads = crate::driver::load_part_cads_from_files(project, model_files)?;
        let ctx = chip_project::QueryContext::empty().with_cad_docs(&part_cads);
        let mut session = chip_project::ProjectSession::from_parts(
            std::mem::replace(project, ProjectDocument::new("")),
            std::mem::take(&mut self.undo_history),
        );
        let res = session.execute_with_context(
            chip_project::ProjectCommand::SetSetupPartPlacement {
                setup_idx,
                model_id: part_key.model_id.clone(),
                body_index: part_key.body_index,
                instance_id: None,
                transform,
                patch: None,
                mirror_x: None,
                mirror_y: None,
                included,
                z_ground: None,
                undo_label: None,
            },
            &ctx,
        );
        let (doc, history) = session.into_parts();
        *project = doc;
        self.undo_history = history;
        res.map_err(|e| StepError::Execution(format!("invalid part placement: {e}")))?;
        Ok(())
    }

    fn reload_project_model(
        &mut self,
        project: &mut ProjectDocument,
        model_id: &str,
        v2_file_name: &str,
        v2_bytes: &[u8],
        _model_files: &std::collections::BTreeMap<String, Vec<u8>>,
    ) -> Result<DriverReloadOutcome, StepError> {
        let model_idx = project
            .models
            .iter()
            .position(|m| m.id == model_id)
            .ok_or_else(|| StepError::MissingState(format!("model '{model_id}'")))?;
        let unit_override = project.models[model_idx].unit_override;
        let doc = chip_cad::load_model_bytes_cad_doc(v2_file_name, v2_bytes, unit_override)
            .map_err(|e| StepError::Execution(format!("parse v2 model '{v2_file_name}': {e}")))?;
        let topo = chip_cad::TopologyGraph::build(&doc);
        let sha = chip_project::compute_sha256_hex(v2_bytes);
        let mut session = chip_project::ProjectSession::from_parts(
            std::mem::replace(project, ProjectDocument::new("")),
            std::mem::take(&mut self.undo_history),
        );
        let mut qctx = chip_project::QueryContext::empty();
        qctx.primary_cad = Some(&doc);
        qctx.reload_topo = Some(&topo);
        let res = session.execute_with_context(
            chip_project::ProjectCommand::ReloadModelCad {
                model_idx,
                new_sha256: sha,
                new_stored_path: Some(v2_file_name.to_string()),
                allow_needs_repick: true,
                undo_label: Some("Reload Project Model".to_string()),
            },
            &qctx,
        );
        let (updated_doc, history) = session.into_parts();
        *project = updated_doc;
        self.undo_history = history;
        let report = match res {
            Ok(chip_project::CommandOutcome::ModelCadReloaded { report, .. }) => report,
            Ok(other) => {
                return Err(StepError::Execution(format!(
                    "unexpected ReloadModelCad outcome: {other:?}"
                )));
            }
            Err(e) => {
                return Err(StepError::Execution(format!("ReloadModelCad failed: {e}")));
            }
        };
        Ok(DriverReloadOutcome {
            cad_doc: doc,
            report,
        })
    }

    fn snap_sketch_point_2d(
        &mut self,
        sketch: &chip_sketch::SketchLayer,
        query_xy: DVec2,
        stock_xy_bounds: Option<chip_math::Aabb2>,
        projected_cad_points: &[DVec2],
        snap_radius_mm: f64,
        grid_step_mm: Option<f64>,
    ) -> Result<chip_sketch::SketchSnapResult, StepError> {
        let ctx = chip_sketch::SketchSnapContext {
            sketch,
            stock_xy_bounds,
            projected_cad_points,
            snap_radius_mm,
            grid_step_mm,
        };
        Ok(chip_sketch::snap_sketch_point_2d(query_xy, &ctx))
    }

    fn pick_sketch_entity_2d(
        &mut self,
        sketch: &chip_sketch::SketchLayer,
        query_xy: DVec2,
        edge_tol_mm: f64,
        prefer_regions: bool,
    ) -> Result<Option<chip_sketch::SketchPickHit>, StepError> {
        Ok(chip_sketch::pick_sketch_layer_2d(
            sketch,
            query_xy,
            edge_tol_mm,
            prefer_regions,
        ))
    }

    fn export_all_setups_gcode(
        &mut self,
        project: &mut ProjectDocument,
        cad_doc: &CadDocument,
        cad_revision: u64,
        cache: &mut ToolpathCache,
        _model_bytes: Option<(&str, &[u8])>,
        output_dir: &Path,
    ) -> Result<crate::driver::DriverBatchExportOutcome, StepError> {
        self.export_all_setups_gcode_impl(project, cad_doc, cad_revision, cache, output_dir)
    }

    crate::driver::delegates::delegate_fns! {
        fn run_cli_build_on_disk => run_cli_build_on_disk_impl(project_path: &Path, output_dir: &Path) -> Result<CliRunOutput, StepError>;
        fn promote_local_keepout_to_shared => promote_local_keepout_to_shared_impl(project: &mut ProjectDocument, setup_idx: usize, op_idx: usize) -> Result<String, StepError>;
        fn detach_shared_keepout_to_local => detach_shared_keepout_to_local_impl(project: &mut ProjectDocument, setup_idx: usize, op_idx: usize, shared_id: &str) -> Result<bool, StepError>;
        fn update_fixture_plate_hardware => update_fixture_plate_hardware_impl(project: &mut ProjectDocument, setup_idx: usize, fixture_idx: usize, updated_pin: chip_cam::FixturePlatePin, updated_clamp: chip_cam::FixturePlateClamp) -> Result<(bool, bool), StepError>;
        fn remove_fixture_plate_hardware => remove_fixture_plate_hardware_impl(project: &mut ProjectDocument, setup_idx: usize, fixture_idx: usize, remove_hardware_id: &str) -> Result<bool, StepError>;
        fn models_persistence_command_execute => p58_execute_impl(project: &mut ProjectDocument, model_files: &std::collections::BTreeMap<String, Vec<u8>>, cad_doc: Option<&CadDocument>, cad_revision: u64, cache: &mut ToolpathCache, req: crate::driver::models_persistence_commands_types::ModelsPersistenceCommandRequest) -> Result<crate::driver::models_persistence_commands_types::ModelsPersistenceCommandOutcome, StepError>;
        fn surface_command_parity_execute => p60_execute_impl(project: &mut ProjectDocument, model_files: &std::collections::BTreeMap<String, Vec<u8>>, cad_doc: Option<&CadDocument>, cad_revision: u64, cache: &mut ToolpathCache, req: crate::driver::surface_command_parity_types::SurfaceCommandParityRequest) -> Result<crate::driver::surface_command_parity_types::SurfaceCommandParityOutcome, StepError>;
        fn tier3_apply_advisor_fix => tier3_apply_advisor_fix_impl(project: &mut ProjectDocument, setup_idx: usize, op_idx: usize, machine: &chip_machines::MachineDefinition, fix: chip_cam::MachinabilityFix) -> Result<crate::driver::tier3_types::AdvisorFixObservation, StepError>;
        fn tier3_analyze_drill_or_substrates => tier3_analyze_drill_or_substrates_impl(project: &ProjectDocument, setup_idx: usize, op_idx: usize, machine: &chip_machines::MachineDefinition, compare_substrates: bool) -> Result<(Option<crate::driver::tier3_types::DrillMachinabilityObs>, Option<crate::driver::tier3_types::SubstratePhysicsComparison>), StepError>;
        fn tier3_run_cam_engineering => tier3_run_cam_engineering_impl(mode: crate::steps::params::CamFeedRotaryStockMode) -> Result<crate::driver::tier3_types::CamEngineeringObs, StepError>;
        fn tier3_detect_library_drift => tier3_detect_library_drift_impl(project: &ProjectDocument, global_lib: &chip_tools::ToolLibrary, machine: Option<&chip_machines::MachineDefinition>) -> Result<crate::driver::tier3_types::LibraryDriftObs, StepError>;
        fn tier3_validate_or_convert_tool => tier3_validate_or_convert_tool_impl(tool: &chip_tools::Tool, convert_target: Option<crate::steps::params::CutterConversionTarget>) -> Result<crate::driver::tier3_types::ToolValidationAndConvertObs, StepError>;
        fn tier3_derive_material_or_thread => tier3_derive_material_or_thread_impl(tool: &chip_tools::Tool, material: Option<crate::steps::params::WorkpieceMaterialFamily>, thread_case: Option<crate::steps::params::ThreadStandardCase>) -> Result<crate::driver::tier3_types::MaterialAndThreadObs, StepError>;
        fn tier3_sketch_transform_or_import => tier3_sketch_transform_or_import_impl(layer: Option<&chip_sketch::SketchLayer>, non_uniform_xy: Option<(f64, f64)>, pivot: Option<crate::steps::params::SketchPivotMode>, fault: Option<crate::steps::params::SketchTransformFault>, dxf_fixture: Option<crate::steps::params::DxfExtendedFixtureKind>, typo_kind: Option<crate::steps::params::SketchTypographyAndPrimitiveKind>) -> Result<crate::driver::tier3_types::SketchExtendedObs, StepError>;
        fn tier3_cad_topology_or_measure => tier3_cad_topology_or_measure_impl(rich_shape: Option<crate::steps::params::StepRichTopologyShape>, measure_pair: Option<crate::steps::params::CadExtendedMeasurePair>, measure_fault: Option<crate::steps::params::CadMeasureFaultKind>, transform_mode: Option<crate::steps::params::CadModelTransformMode>) -> Result<crate::driver::tier3_types::CadExtendedObs, StepError>;
    }

    fn lifecycle_command_execute(
        &mut self,
        project: &mut ProjectDocument,
        _model_files: &std::collections::BTreeMap<String, Vec<u8>>,
        _cad_doc: Option<&CadDocument>,
        _cad_revision: u64,
        _cache: &mut ToolpathCache,
        req: crate::driver::lifecycle_commands_types::LifecycleCommandRequest,
    ) -> Result<crate::driver::lifecycle_commands_types::LifecycleCommandOutcome, StepError> {
        self.p53_execute_impl(project, req)
    }

    fn cam_config_command_execute(
        &mut self,
        project: &mut ProjectDocument,
        _model_files: &std::collections::BTreeMap<String, Vec<u8>>,
        _cad_doc: Option<&CadDocument>,
        _cad_revision: u64,
        _cache: &mut ToolpathCache,
        req: crate::driver::cam_config_commands_types::CamConfigCommandRequest,
    ) -> Result<crate::driver::cam_config_commands_types::CamConfigCommandOutcome, StepError> {
        self.p55_execute_impl(project, req)
    }

    fn workholding_placement_command_execute(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &std::collections::BTreeMap<String, Vec<u8>>,
        cad_doc: Option<&CadDocument>,
        _cad_revision: u64,
        _cache: &mut ToolpathCache,
        req: crate::driver::workholding_placement_commands_types::WorkholdingPlacementCommandRequest,
    ) -> Result<
        crate::driver::workholding_placement_commands_types::WorkholdingPlacementCommandOutcome,
        StepError,
    > {
        self.p56_execute_impl(project, model_files, cad_doc, req)
    }

    fn project_tools_sketch_command_execute(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &std::collections::BTreeMap<String, Vec<u8>>,
        cad_doc: Option<&CadDocument>,
        _cad_revision: u64,
        _cache: &mut ToolpathCache,
        req: crate::driver::project_tools_sketch_commands_types::ProjectToolsSketchCommandRequest,
    ) -> Result<
        crate::driver::project_tools_sketch_commands_types::ProjectToolsSketchCommandOutcome,
        StepError,
    > {
        self.p57_execute_impl(project, model_files, cad_doc, req)
    }

    fn is_prefix_snapshot_eligible(&self) -> bool {
        self.p53_session.is_none()
            && self.p54_session.is_none()
            && self.p55_session.is_none()
            && self.p56_session.is_none()
            && self.p57_session.is_none()
            && self.p58_session.is_none()
    }

    fn apply_invalid_sim_config(
        &mut self,
        _project: &ProjectDocument,
        _setup_idx: usize,
        _model_bytes: Option<(&str, &[u8])>,
        _extra_model_files: Option<&std::collections::BTreeMap<String, Vec<u8>>>,
        fault: crate::steps::params::InvalidSimConfigFault,
    ) -> Result<Result<(), (String, String)>, StepError> {
        use crate::steps::params::InvalidSimConfigFault;
        let res = match fault {
            InvalidSimConfigFault::UnknownSimulationEngine => {
                chip_sim::SimEngineKind::from_str_loose("bogus-engine").map(|_| ())
            }
            InvalidSimConfigFault::UnknownComputeBackend => {
                chip_sim::SimComputeBackendChoice::from_str_loose("bogus-backend").map(|_| ())
            }
            InvalidSimConfigFault::UnknownResolutionTier => {
                chip_sim::SimResolution::from_str_loose("bogus-resolution").map(|_| ())
            }
        };
        Ok(res.map_err(|msg| {
            (
                crate::steps::simulation::engine_routing_and_preconditions::classify_sim_config_error(
                    &msg,
                ),
                msg,
            )
        }))
    }

    fn tier3_run_cam_kernel_workflow(
        &mut self,
        req: crate::driver::tier3_types::CamKernelWorkflowRequest,
    ) -> Result<crate::driver::tier3_types::CamEngineeringObs, StepError> {
        self.tier3_run_cam_kernel_workflow_impl(req)
    }

    fn snapshot_driver_state(&self) -> Option<crate::prefix_cache::DriverPrefixState> {
        Some(crate::prefix_cache::DriverPrefixState::InProcessUndo(
            self.undo_history.clone(),
        ))
    }

    fn restore_prefix_state(
        &mut self,
        state: Option<&crate::prefix_cache::DriverPrefixState>,
        _project: Option<&ProjectDocument>,
        _cad_doc: Option<&std::sync::Arc<CadDocument>>,
        _cad_revision: u64,
        _toolpath_cache: &ToolpathCache,
        _active_setup_idx: usize,
        _model_files: &std::collections::BTreeMap<String, Vec<u8>>,
    ) -> Result<(), StepError> {
        if let Some(crate::prefix_cache::DriverPrefixState::InProcessUndo(history)) = state {
            self.undo_history = history.clone();
        }
        Ok(())
    }
}
