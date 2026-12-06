//! [`GuiDriver`] — full headless `ChipCutterApp` GUI driver (`160 / 160` applicable scenarios).
//!
//! Drives a real headless [`ChipCutterApp::new_headless`] instance through its dialog-free
//! [`chip_gui::app::headless_api`] hooks, panel states (`VectorImportModalState`,
//! `ToolLibraryModalState`, `FlipJigWizardModalState`, `SoftJawWizardModalState`,
//! `MeasureToolState`, `SimulationPanelState`, `GCodePreviewPanelState`, `MachineManager`,
//! `PostProfileInspector`), and background worker pollers (`JobDispatcher`, `SimulationPanelState`)
//! while strictly isolating temporary files/config directories from `$HOME/.config/chipcutter`.

mod analysis_guards;
mod cad_vector;
mod cam_ops;
mod mcp_automation;
mod orientation_workholding;
mod sim_post_bundle;
mod workholding;

use std::{
    fmt,
    path::Path,
    sync::{Arc, Condvar, Mutex, OnceLock},
    time::Duration,
};

use chip_cad::{
    CadDocument, CadError, FaceId, MeasurementResult, MeshUnitKind, ModelTransform, is_mesh_path,
};
use chip_cam::{CamError, PinWcsZDatum, ReachAnalysisResult, ResolvedSetup};
use chip_cli::CliRunOutput;
use chip_gui::app::ChipCutterApp;
use chip_machines::MachineDefinition;
use chip_math::{ArcPolyline2D, DVec2};
use chip_post::{PostOutputFile, PostProfile};
use chip_project::{
    FixturePlateWorkflowConfig, FlipJigConfig, ProjectDocument, ProjectMachinabilityReport,
    ProjectValidationReport, SoftJawConfig, ToolpathCache,
};
use chip_sim::SimComputeBackendChoice;
use chip_sketch::{DxfImportReport, SketchTextSpec, SvgImportReport, VectorImportUnits};
use chip_tools::{FusionImportError, FusionImportReport, Tool};

use crate::{
    driver::{
        BddDriver, DriverAdvisorFixOutcome, DriverBundleRoundtripOutcome,
        DriverDerivedPresetMismatchOutcome, DriverDerivedPresetMismatchRequest,
        DriverFeedsCalcRequest, DriverFeedsCalcResult, DriverFixturePlateRequest,
        DriverFixturePlateSummary, DriverFlipJigOutcome, DriverGenerateOutcome,
        DriverGenerateRequest, DriverGlobalToolCatalogOutcome, DriverGlobalToolCatalogRequest,
        DriverGuiMcpViewportOutcome, DriverGuiMcpViewportRequest, DriverKind,
        DriverMachineGuardOutcome, DriverMaterialWorkflowOutcome, DriverMaterializePresetOutcome,
        DriverMaterializePresetRequest, DriverMcpSecurityUndoOutcome, DriverMcpSecurityUndoRequest,
        DriverMcpWorkflowOutcome, DriverMcpWorkflowRequest, DriverOrientedStockOutcome,
        DriverOrientedStockRequest, DriverParametricSketchSpec, DriverPerSetupModelPoseOutcome,
        DriverPerSetupModelPoseRequest, DriverPlateFlipOutcome, DriverPostGuardOutcome,
        DriverPostRequest, DriverProbedPinDatum, DriverProjectOpenOutcome, DriverReloadOutcome,
        DriverRotaryFixtureOutcome, DriverRotaryFixtureRequest, DriverSimResult,
        DriverSimSetupRequest, DriverSmwAliasClampsOutcome, DriverSmwAliasClampsRequest,
        DriverSoftJawOutcome, DriverUnsafeBundleError, TempWorkspacePool, unsupported,
    },
    registry::StepError,
};

pub(super) const HEADLESS_GUI_TIMEOUT: Duration = Duration::from_secs(300);

/// Bounds how many parallel `cargo test` threads simultaneously dispatch `rayon::spawn` jobs
/// through headless `ChipCutterApp` workers so Rayon's global injector queue is never starved
/// by 16+ concurrent heavy `.par_iter()` workloads.
const MAX_CONCURRENT_GUI_WORKERS: usize = 4;

pub(super) struct GuiWorkerPermit;

impl GuiWorkerPermit {
    pub(super) fn acquire() -> Self {
        let (lock, cv) = gui_worker_gate();
        let mut active = lock.lock().unwrap_or_else(|e| e.into_inner());
        while *active >= MAX_CONCURRENT_GUI_WORKERS {
            active = cv.wait(active).unwrap_or_else(|e| e.into_inner());
        }
        *active += 1;
        Self
    }
}

impl Drop for GuiWorkerPermit {
    fn drop(&mut self) {
        // Re-uses the same process-wide gate via `acquire`'s helper function.
        release_gui_worker_permit();
    }
}

fn gui_worker_gate() -> &'static (Mutex<usize>, Condvar) {
    static GATE: OnceLock<(Mutex<usize>, Condvar)> = OnceLock::new();
    GATE.get_or_init(|| (Mutex::new(0), Condvar::new()))
}

fn release_gui_worker_permit() {
    let (lock, cv) = gui_worker_gate();
    let mut active = lock.lock().unwrap_or_else(|e| e.into_inner());
    *active = active.saturating_sub(1);
    cv.notify_one();
}

/// Headless GUI driver backed by a real [`ChipCutterApp::new_headless`] instance and scoped temp
/// workspaces cleaned up on [`Drop`].
pub struct GuiDriver {
    pub(super) ctx: egui::Context,
    pub(super) app: ChipCutterApp,
    pub(super) workspaces: TempWorkspacePool,
}

impl fmt::Debug for GuiDriver {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GuiDriver")
            .field("temp_dir_count", &self.workspaces.len())
            .finish_non_exhaustive()
    }
}

impl Default for GuiDriver {
    fn default() -> Self {
        Self::new()
    }
}

impl GuiDriver {
    /// Creates a fresh headless [`GuiDriver`] owning an isolated [`egui::Context`] and
    /// [`ChipCutterApp::new_headless`] instance (`suppress_prefs_save == true`, CPU sim backend).
    #[must_use]
    pub fn new() -> Self {
        let ctx = egui::Context::default();
        let mut app = ChipCutterApp::new_headless(&ctx);
        app.sim_panel_mut().backend_choice = SimComputeBackendChoice::Cpu;
        Self {
            ctx,
            app,
            workspaces: TempWorkspacePool::default(),
        }
    }

    pub(super) fn install_scene_for_driver(
        &mut self,
        project: &ProjectDocument,
        cad_doc: &CadDocument,
        cad_revision: u64,
        cache: &ToolpathCache,
        setup_idx: usize,
    ) {
        self.app.install_headless_scene(
            project.clone(),
            Arc::new(cad_doc.clone()),
            cad_revision,
            cache.clone(),
            setup_idx,
        );
        self.app.sim_panel_mut().backend_choice = SimComputeBackendChoice::Cpu;
    }

    pub(super) fn load_cad_for_measure(
        &mut self,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<(), StepError> {
        if cad_doc.faces.is_empty()
            && let Some((name, bytes)) = model_bytes
        {
            let dir = self.workspaces.alloc_dir("bdd_gui_measure")?;
            let path = TempWorkspacePool::write_file(&dir, name, bytes)?;
            if is_mesh_path(&path) {
                self.app
                    .import_mesh_headless(&path, None)
                    .map_err(|e| StepError::Execution(format!("mesh import for measure: {e}")))?;
            } else {
                self.app
                    .import_step_headless(&path)
                    .map_err(|e| StepError::Execution(format!("STEP import for measure: {e}")))?;
            }
            return Ok(());
        }
        let proj = ProjectDocument::new("Measure Scene");
        self.app.install_headless_scene(
            proj,
            Arc::new(cad_doc.clone()),
            1,
            ToolpathCache::new(8),
            0,
        );
        Ok(())
    }
}

impl Drop for GuiDriver {
    fn drop(&mut self) {
        let _ = self.app.sim_panel_mut().cancel_in_flight();
    }
}

impl BddDriver for GuiDriver {
    fn kind(&self) -> DriverKind {
        DriverKind::Gui
    }

    fn require_gui(&mut self, _action: &str) -> Result<(), StepError> {
        Ok(())
    }

    fn require_in_process_only(&mut self, action: &str) -> Result<(), StepError> {
        Err(unsupported(DriverKind::Gui, action))
    }

    fn import_step(
        &mut self,
        file_name: &str,
        step_bytes: &[u8],
    ) -> Result<CadDocument, StepError> {
        self.import_step_impl(file_name, step_bytes)
    }

    fn attempt_import_step_file(
        &mut self,
        path: &Path,
    ) -> Result<Result<CadDocument, CadError>, StepError> {
        self.attempt_import_step_file_impl(path)
    }

    fn reload_step(
        &mut self,
        project: &mut ProjectDocument,
        v1_file_name: &str,
        v1_step_bytes: &[u8],
        v2_file_name: &str,
        v2_step_bytes: &[u8],
        expect_needs_repick: bool,
    ) -> Result<DriverReloadOutcome, StepError> {
        self.reload_step_impl(
            project,
            v1_file_name,
            v1_step_bytes,
            v2_file_name,
            v2_step_bytes,
            expect_needs_repick,
        )
    }

    fn import_mesh(
        &mut self,
        file_name: &str,
        bytes: &[u8],
        unit_override: Option<MeshUnitKind>,
    ) -> Result<Result<CadDocument, CadError>, StepError> {
        self.import_mesh_impl(file_name, bytes, unit_override)
    }

    fn transform_model(
        &mut self,
        model_path: &Path,
        xf: &ModelTransform,
    ) -> Result<Result<CadDocument, CadError>, StepError> {
        self.transform_model_impl(model_path, xf)
    }

    fn import_dxf(
        &mut self,
        dxf_bytes: &[u8],
        units: VectorImportUnits,
        join_tol_mm: f64,
    ) -> Result<Result<DxfImportReport, String>, StepError> {
        self.import_dxf_impl(dxf_bytes, units, join_tol_mm)
    }

    fn import_svg(
        &mut self,
        svg_bytes: &[u8],
        dpi: f64,
    ) -> Result<Result<SvgImportReport, String>, StepError> {
        self.import_svg_impl(svg_bytes, dpi)
    }

    fn add_workholding_fixtures(
        &mut self,
        project: &mut ProjectDocument,
        cad_doc: &CadDocument,
        part_step_bytes: Option<(&str, &[u8])>,
        clamp_xy: DVec2,
        fixture_model_id: &str,
    ) -> Result<ProjectValidationReport, StepError> {
        self.add_workholding_fixtures_impl(
            project,
            cad_doc,
            part_step_bytes,
            clamp_xy,
            fixture_model_id,
        )
    }

    fn run_flip_jig_wizard(
        &mut self,
        project: &ProjectDocument,
        cad_doc: &CadDocument,
        part_step_bytes: Option<(&str, &[u8])>,
        config: &FlipJigConfig,
    ) -> Result<DriverFlipJigOutcome, StepError> {
        self.run_flip_jig_wizard_impl(project, cad_doc, part_step_bytes, config)
    }

    fn run_soft_jaw_wizard(
        &mut self,
        project: &ProjectDocument,
        cad_doc: &CadDocument,
        part_step_bytes: Option<(&str, &[u8])>,
        config: &SoftJawConfig,
    ) -> Result<DriverSoftJawOutcome, StepError> {
        self.run_soft_jaw_wizard_impl(project, cad_doc, part_step_bytes, config)
    }

    fn validate_project(
        &mut self,
        project: &ProjectDocument,
        project_dir: Option<&Path>,
        cad_doc: Option<&CadDocument>,
        model_bytes: Option<(&str, &[u8])>,
        machine_override: Option<&MachineDefinition>,
    ) -> Result<ProjectValidationReport, StepError> {
        self.validate_project_impl(project, project_dir, cad_doc, model_bytes, machine_override)
    }

    fn analyze_machinability(
        &mut self,
        project: &ProjectDocument,
        machine: &MachineDefinition,
        cad_doc: Option<&CadDocument>,
    ) -> Result<ProjectMachinabilityReport, StepError> {
        self.analyze_machinability_impl(project, machine, cad_doc)
    }

    fn open_project_file(&mut self, path: &Path) -> Result<DriverProjectOpenOutcome, StepError> {
        self.open_project_file_impl(path)
    }

    fn simulate_setup(
        &mut self,
        req: DriverSimSetupRequest<'_>,
    ) -> Result<DriverSimResult, StepError> {
        self.simulate_setup_impl(req)
    }

    fn simulate_all_setups(
        &mut self,
        project: &mut ProjectDocument,
        cad_doc: &CadDocument,
        cad_revision: u64,
        cache: &mut ToolpathCache,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<Vec<DriverSimResult>, StepError> {
        self.simulate_all_setups_impl(project, cad_doc, cad_revision, cache, model_bytes)
    }

    fn post_project_setup(
        &mut self,
        req: DriverPostRequest<'_>,
    ) -> Result<Result<Vec<PostOutputFile>, String>, StepError> {
        self.post_project_setup_impl(req)
    }

    fn run_cli_build_on_disk(
        &mut self,
        project_path: &Path,
        output_dir: &Path,
    ) -> Result<CliRunOutput, StepError> {
        self.run_cli_build_on_disk_impl(project_path, output_dir)
    }

    fn pack_and_unpack_bundle(
        &mut self,
        project: &ProjectDocument,
        src_dir: &Path,
        archive_path: &Path,
        extract_dir: &Path,
    ) -> Result<DriverBundleRoundtripOutcome, StepError> {
        self.pack_and_unpack_bundle_impl(project, src_dir, archive_path, extract_dir)
    }

    fn attempt_unpack_bundle(
        &mut self,
        archive_path: &Path,
        extract_dir: &Path,
    ) -> Result<Result<(), DriverUnsafeBundleError>, StepError> {
        self.attempt_unpack_bundle_impl(archive_path, extract_dir)
    }

    fn import_fusion_tools(
        &mut self,
        file_ext: &str,
        raw_bytes: &[u8],
        lib_name: &str,
    ) -> Result<Result<FusionImportReport, FusionImportError>, StepError> {
        self.import_fusion_tools_impl(file_ext, raw_bytes, lib_name)
    }

    fn generate_project(
        &mut self,
        req: DriverGenerateRequest<'_>,
    ) -> Result<DriverGenerateOutcome, StepError> {
        self.generate_project_impl(req)
    }

    fn suppress_operation(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        op_id: &str,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<(), StepError> {
        self.suppress_operation_impl(project, setup_idx, op_id, model_bytes)
    }

    fn edit_operation_stepdown(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        op_id: &str,
        stepdown_mm: f64,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<Vec<String>, StepError> {
        self.edit_operation_stepdown_impl(project, setup_idx, op_id, stepdown_mm, model_bytes)
    }

    fn measure_single_bore(
        &mut self,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        face_id: FaceId,
    ) -> Result<MeasurementResult, StepError> {
        self.measure_single_bore_impl(cad_doc, model_bytes, face_id)
    }

    fn measure_bore_pair(
        &mut self,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        face_a: FaceId,
        face_b: FaceId,
    ) -> Result<MeasurementResult, StepError> {
        self.measure_bore_pair_impl(cad_doc, model_bytes, face_a, face_b)
    }

    fn measure_face_pair(
        &mut self,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        face_a: FaceId,
        face_b: FaceId,
    ) -> Result<MeasurementResult, StepError> {
        self.measure_face_pair_impl(cad_doc, model_bytes, face_a, face_b)
    }

    fn analyze_tool_reach(
        &mut self,
        project: &ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        tool: &Tool,
    ) -> Result<ReachAnalysisResult, StepError> {
        self.analyze_tool_reach_impl(project, setup_idx, cad_doc, model_bytes, tool)
    }

    fn apply_machinability_fixes(
        &mut self,
        project: &mut ProjectDocument,
        machine: &MachineDefinition,
        cad_doc: Option<&CadDocument>,
        model_bytes: Option<(&str, &[u8])>,
        apply_all: bool,
    ) -> Result<DriverAdvisorFixOutcome, StepError> {
        self.apply_machinability_fixes_impl(project, machine, cad_doc, model_bytes, apply_all)
    }

    fn calculate_feeds_and_speeds(
        &mut self,
        req: &DriverFeedsCalcRequest,
    ) -> Result<DriverFeedsCalcResult, StepError> {
        self.calculate_feeds_and_speeds_impl(req)
    }

    fn match_material_preset(
        &mut self,
        tool: &Tool,
        material_id: &str,
    ) -> Result<Option<String>, StepError> {
        self.match_material_preset_impl(tool, material_id)
    }

    fn exercise_material_preset_workflow(
        &mut self,
        manual_rpm_override: f64,
        expected_doc_rpm: f64,
        expected_doc_feed: f64,
    ) -> Result<DriverMaterialWorkflowOutcome, StepError> {
        self.exercise_material_preset_workflow_impl(
            manual_rpm_override,
            expected_doc_rpm,
            expected_doc_feed,
        )
    }

    fn exercise_post_profile_guards_and_clone(
        &mut self,
        builtin: &PostProfile,
        custom_id: &str,
        custom_name: &str,
        custom_decimals: usize,
    ) -> Result<DriverPostGuardOutcome, StepError> {
        self.exercise_post_profile_guards_and_clone_impl(
            builtin,
            custom_id,
            custom_name,
            custom_decimals,
        )
    }

    fn exercise_machine_profile_guards_and_clone(
        &mut self,
        builtin: &MachineDefinition,
        custom_id: &str,
        custom_name: &str,
        new_x_travel_mm: f64,
    ) -> Result<DriverMachineGuardOutcome, StepError> {
        self.exercise_machine_profile_guards_and_clone_impl(
            builtin,
            custom_id,
            custom_name,
            new_x_travel_mm,
        )
    }

    fn resolve_setup(
        &mut self,
        project: &ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<ResolvedSetup, StepError> {
        self.resolve_setup_impl(project, setup_idx, cad_doc, model_bytes)
    }

    fn author_parametric_sketch(
        &mut self,
        project: &mut ProjectDocument,
        spec: &DriverParametricSketchSpec,
    ) -> Result<(), StepError> {
        self.author_parametric_sketch_impl(project, spec)
    }

    fn set_sketch_entity_construction(
        &mut self,
        project: &mut ProjectDocument,
        sketch_id: &str,
        entity_id: &str,
        is_construction: bool,
    ) -> Result<(), StepError> {
        self.set_sketch_entity_construction_impl(project, sketch_id, entity_id, is_construction)
    }

    fn extract_sketch_features(
        &mut self,
        project: &ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        sketch_id: &str,
        region_id: &str,
    ) -> Result<Result<(), CamError>, StepError> {
        self.extract_sketch_features_impl(
            project,
            setup_idx,
            cad_doc,
            model_bytes,
            sketch_id,
            region_id,
        )
    }

    fn add_typography_sketch(
        &mut self,
        project: &mut ProjectDocument,
        sketch_id: &str,
        spec: &SketchTextSpec,
    ) -> Result<Vec<ArcPolyline2D>, StepError> {
        self.add_typography_sketch_impl(project, sketch_id, spec)
    }

    fn link_shared_keepout(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        keepout_id: &str,
        op_ids: &[String],
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<(), StepError> {
        self.link_shared_keepout_impl(project, setup_idx, keepout_id, op_ids, model_bytes)
    }

    fn add_fixture_plate_with_hardware(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        req: &DriverFixturePlateRequest,
    ) -> Result<DriverFixturePlateSummary, StepError> {
        self.add_fixture_plate_with_hardware_impl(project, setup_idx, cad_doc, model_bytes, req)
    }

    fn set_probed_pin_wcs(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        anchor_to_pin: Option<(&str, &str, PinWcsZDatum)>,
        emit_probe_datum_macro: bool,
    ) -> Result<DriverProbedPinDatum, StepError> {
        self.set_probed_pin_wcs_impl(
            project,
            setup_idx,
            cad_doc,
            model_bytes,
            anchor_to_pin,
            emit_probe_datum_macro,
        )
    }

    fn run_fixture_plate_flip_wizard(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        config: &FixturePlateWorkflowConfig,
    ) -> Result<DriverPlateFlipOutcome, StepError> {
        self.run_fixture_plate_flip_wizard_impl(project, setup_idx, cad_doc, model_bytes, config)
    }

    fn exercise_derived_preset_mismatch_upgrade(
        &mut self,
        req: &DriverDerivedPresetMismatchRequest,
    ) -> Result<DriverDerivedPresetMismatchOutcome, StepError> {
        self.exercise_derived_preset_mismatch_upgrade_impl(req)
    }

    fn exercise_materialize_derived_preset_persistence(
        &mut self,
        req: &DriverMaterializePresetRequest,
    ) -> Result<DriverMaterializePresetOutcome, StepError> {
        self.exercise_materialize_derived_preset_persistence_impl(req)
    }

    fn exercise_global_tool_cross_machine_availability(
        &mut self,
        req: &DriverGlobalToolCatalogRequest,
    ) -> Result<DriverGlobalToolCatalogOutcome, StepError> {
        self.exercise_global_tool_cross_machine_availability_impl(req)
    }

    fn exercise_rotary_module_fixture(
        &mut self,
        req: &DriverRotaryFixtureRequest,
    ) -> Result<DriverRotaryFixtureOutcome, StepError> {
        self.exercise_rotary_module_fixture_impl(req)
    }

    fn exercise_smw_plate_alias_and_opposing_clamps(
        &mut self,
        req: &DriverSmwAliasClampsRequest,
    ) -> Result<DriverSmwAliasClampsOutcome, StepError> {
        self.exercise_smw_plate_alias_and_opposing_clamps_impl(req)
    }

    fn exercise_per_setup_model_pose_carryover_and_undo(
        &mut self,
        req: &DriverPerSetupModelPoseRequest,
    ) -> Result<DriverPerSetupModelPoseOutcome, StepError> {
        self.exercise_per_setup_model_pose_carryover_and_undo_impl(req)
    }

    fn exercise_oriented_stock_volumetric_sim_and_roundtrip(
        &mut self,
        req: &DriverOrientedStockRequest,
    ) -> Result<DriverOrientedStockOutcome, StepError> {
        self.exercise_oriented_stock_volumetric_sim_and_roundtrip_impl(req)
    }

    fn exercise_mcp_project_build_workflow(
        &mut self,
        req: &DriverMcpWorkflowRequest,
    ) -> Result<DriverMcpWorkflowOutcome, StepError> {
        self.exercise_mcp_project_build_workflow_impl(req)
    }

    fn exercise_mcp_security_and_undo(
        &mut self,
        req: &DriverMcpSecurityUndoRequest,
    ) -> Result<DriverMcpSecurityUndoOutcome, StepError> {
        self.exercise_mcp_security_and_undo_impl(req)
    }

    fn exercise_gui_mcp_viewport_inspection(
        &mut self,
        req: &DriverGuiMcpViewportRequest,
    ) -> Result<DriverGuiMcpViewportOutcome, StepError> {
        self.exercise_gui_mcp_viewport_inspection_impl(req)
    }
}
