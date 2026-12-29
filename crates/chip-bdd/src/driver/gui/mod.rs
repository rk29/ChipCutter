//! [`GuiDriver`] — full headless `ChipCutterApp` GUI driver (`160 / 160` applicable scenarios).
//!
//! Drives a real headless [`ChipCutterApp::new_headless`] instance through its dialog-free
//! [`chip_gui::app::headless_api`] hooks, panel states (`VectorImportModalState`,
//! `ToolLibraryModalState`, `FlipJigWizardModalState`, `SoftJawWizardModalState`,
//! `MeasureToolState`, `SimulationPanelState`, `GCodePreviewPanelState`, `MachineManager`,
//! `PostProfileInspector`), and background worker pollers (`JobDispatcher`, `SimulationPanelState`)
//! while strictly isolating temporary files/config directories from `$HOME/.config/chipcutter`.

mod analysis_guards;
mod bundle_sketch_mesh_ops;
mod cad_topology_picking_ops;
mod cad_vector;
mod cam_config_commands_ops;
mod cam_ops;
mod cross_surface_parity_ops;
pub(crate) mod inspector_coverage;
mod lifecycle_commands_ops;
mod mcp_automation;
pub(crate) mod mcp_bridge_viewport;
mod measurement_queries_ops;
mod mesh_features_vcarve_ops;
mod models_persistence_commands_ops;
mod nesting_patterns_ops;
mod orientation_workholding;
mod part_placement_ops;
mod project_tools_sketch_commands_ops;
pub(crate) mod shell_panels_coverage;
mod sim_post_bundle;
mod surface_command_parity_ops;
mod tabs_and_nesting_ui;
mod tapered_cutters_ops;
mod workholding;
mod workholding_placement_commands_ops;

use std::{
    collections::BTreeMap,
    fmt,
    path::Path,
    sync::{Arc, Condvar, Mutex, OnceLock},
    time::Duration,
};

use chip_cad::{
    CadDocument, CadError, FaceId, MeasurementResult, MeshUnitKind, ModelTransform, is_mesh_path,
};
use chip_cam::{
    CamError, InceptionJawMode, OperationKind, ParallelsSpec, PinWcsZDatum, ReachAnalysisResult,
    RotaryChuckKind, RotaryFixturePreset, RotaryJawOrientation, SetupBlock123Spec, StockTransform,
    VBlockSpec, VisePreset,
};
use chip_cli::CliRunOutput;
use chip_gui::app::ChipCutterApp;
use chip_machines::MachineDefinition;
use chip_math::{ArcPolyline2D, DVec2};
use chip_post::{PostError, PostOutputFile, PostProfile};
use chip_project::{
    FixturePlateWorkflowConfig, FlipJigConfig, ProjectDocument, ProjectMachinabilityReport,
    ProjectValidationReport, SoftJawConfig, ToolpathCache,
};
use chip_sim::SimComputeBackendChoice;
use chip_sketch::{DxfImportReport, SketchTextSpec, SvgImportReport, VectorImportUnits};
use chip_tools::{FusionImportError, FusionImportReport, Tool};

use crate::{
    builders::gui_harness::{new_headless_app, new_headless_app_with_theme},
    driver::{
        BddDriver, DriverAdvisorFixOutcome, DriverAllSetupsSimRequest,
        DriverBundleRoundtripOutcome, DriverFeedsCalcRequest, DriverFeedsCalcResult,
        DriverFixturePlateRequest, DriverFixturePlateSummary, DriverFlipJigOutcome,
        DriverGenerateOutcome, DriverGenerateRequest, DriverGlobalToolCatalogView, DriverKind,
        DriverMachineProfileAction, DriverMcpAuthorizedUndoOutcome,
        DriverMcpSecurityRejectionOutcome, DriverModelPoseSpec, DriverParametricSketchSpec,
        DriverPlateFlipOutcome, DriverPostProfileAction, DriverPostRequest, DriverProbedPinDatum,
        DriverProjectOpenOutcome, DriverReloadOutcome, DriverSimResult, DriverSimSetupRequest,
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
    pub(super) dirty_live_gui_state: bool,
    pub(super) has_live_sim_state: bool,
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
        let (ctx, mut app) = new_headless_app();
        app.sim_panel_mut().backend_choice = SimComputeBackendChoice::Cpu;
        Self {
            ctx,
            app,
            workspaces: TempWorkspacePool::default(),
            dirty_live_gui_state: false,
            has_live_sim_state: false,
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

    pub(super) fn install_scene_or_multimodel_for_driver(
        &mut self,
        project: &ProjectDocument,
        cad_doc: &CadDocument,
        cad_revision: u64,
        cache: &ToolpathCache,
        setup_idx: usize,
        extra_model_files: Option<&std::collections::BTreeMap<String, Vec<u8>>>,
    ) -> Result<(), StepError> {
        if crate::driver::project_uses_multimodel_composition(project)
            && let Some(files) = extra_model_files
        {
            let part_cads = crate::driver::load_part_cads_from_files(project, files)?;
            self.app.install_headless_multimodel_scene(
                project.clone(),
                part_cads,
                cad_revision,
                cache.clone(),
                setup_idx,
            );
            if project.fixture_models().next().is_some() {
                let fixture_cads = crate::driver::load_fixture_cads_from_files(project, files)?;
                if !fixture_cads.is_empty() {
                    self.app.install_headless_fixture_models(fixture_cads);
                }
            }
            self.app.sim_panel_mut().backend_choice = SimComputeBackendChoice::Cpu;
            return Ok(());
        }
        self.install_scene_for_driver(project, cad_doc, cad_revision, cache, setup_idx);
        if project.fixture_models().next().is_some()
            && let Some(files) = extra_model_files
        {
            let fixture_cads = crate::driver::load_fixture_cads_from_files(project, files)?;
            if !fixture_cads.is_empty() {
                self.app.install_headless_fixture_models(fixture_cads);
            }
        }
        Ok(())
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

    fn open_desktop_session(
        &mut self,
        theme: Option<chip_gui::theme::AppTheme>,
    ) -> Result<(egui::Context, chip_gui::app::ChipCutterApp), StepError> {
        self.dirty_live_gui_state = true;
        let (ctx, mut app) = match theme {
            Some(t) => new_headless_app_with_theme(t),
            None => new_headless_app(),
        };
        app.sim_panel_mut().backend_choice = SimComputeBackendChoice::Cpu;
        Ok((ctx, app))
    }

    fn open_welcome_desktop_session(
        &mut self,
        theme: Option<chip_gui::theme::AppTheme>,
    ) -> Result<(egui::Context, chip_gui::app::ChipCutterApp), StepError> {
        self.dirty_live_gui_state = true;
        self.open_welcome_desktop_session_impl(theme)
    }

    fn export_catalog_sample_project_file(
        &mut self,
        sample_id: chip_demos::SampleId,
        dest: &Path,
    ) -> Result<(), StepError> {
        let (ctx, mut app) = new_headless_app();
        app.load_catalog_sample_headless(&ctx, sample_id)
            .map_err(StepError::Execution)?;
        app.save_project_headless(dest)
            .map_err(|e| StepError::Execution(format!("save sample project file: {e}")))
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
        req: DriverAllSetupsSimRequest<'_>,
    ) -> Result<Vec<DriverSimResult>, StepError> {
        self.simulate_all_setups_impl(req)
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

    fn run_post_profile_action(
        &mut self,
        config_dir: &Path,
        action: DriverPostProfileAction<'_>,
    ) -> Result<Result<(), PostError>, StepError> {
        self.run_post_profile_action_impl(config_dir, action)
    }

    fn list_post_profiles(&mut self, config_dir: &Path) -> Result<Vec<PostProfile>, StepError> {
        self.list_post_profiles_impl(config_dir)
    }

    fn run_machine_profile_action(
        &mut self,
        config_dir: &Path,
        action: DriverMachineProfileAction<'_>,
    ) -> Result<Result<(), String>, StepError> {
        self.run_machine_profile_action_impl(config_dir, action)
    }

    fn list_machine_profiles(
        &mut self,
        config_dir: &Path,
    ) -> Result<Vec<MachineDefinition>, StepError> {
        self.list_machine_profiles_impl(config_dir)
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

    fn add_rotary_module_fixture(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        preset: RotaryFixturePreset,
        chuck_override: Option<RotaryChuckKind>,
        jaw_override: Option<RotaryJawOrientation>,
        include_tailstock: bool,
    ) -> Result<usize, StepError> {
        self.add_rotary_module_fixture_impl(
            project,
            setup_idx,
            cad_doc,
            model_bytes,
            preset,
            chuck_override,
            jaw_override,
            include_tailstock,
        )
    }

    fn add_vise_preset(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        preset: VisePreset,
        jaw_mode: InceptionJawMode,
    ) -> Result<usize, StepError> {
        self.add_vise_preset_impl(project, setup_idx, cad_doc, model_bytes, preset, jaw_mode)
    }

    fn add_vblock_fixture(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        spec: &VBlockSpec,
    ) -> Result<usize, StepError> {
        self.add_vblock_fixture_impl(project, setup_idx, cad_doc, model_bytes, spec)
    }

    fn add_parallels_fixture(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        spec: &ParallelsSpec,
    ) -> Result<usize, StepError> {
        self.add_parallels_fixture_impl(project, setup_idx, cad_doc, model_bytes, spec)
    }

    fn add_block123_fixture(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        spec: &SetupBlock123Spec,
    ) -> Result<usize, StepError> {
        self.add_block123_fixture_impl(project, setup_idx, cad_doc, model_bytes, spec)
    }

    fn resolve_machine_profile(
        &mut self,
        id_or_alias: &str,
    ) -> Result<MachineDefinition, StepError> {
        self.resolve_machine_profile_impl(id_or_alias)
    }

    fn set_setup_model_pose(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        spec: &DriverModelPoseSpec,
    ) -> Result<(), StepError> {
        self.set_setup_model_pose_impl(project, setup_idx, cad_doc, model_bytes, spec)
    }

    fn revert_setup_model_pose(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<bool, StepError> {
        self.revert_setup_model_pose_impl(project, setup_idx, cad_doc, model_bytes)
    }

    fn set_setup_stock_transform(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        transform: StockTransform,
    ) -> Result<(), StepError> {
        self.set_setup_stock_transform_impl(project, setup_idx, cad_doc, model_bytes, transform)
    }

    fn save_and_reload_project(
        &mut self,
        project: &ProjectDocument,
    ) -> Result<ProjectDocument, StepError> {
        self.save_and_reload_project_impl(project)
    }

    fn create_project_and_add_ops_for_material(
        &mut self,
        machine_id: &str,
        material_id: &str,
        op_kinds: &[OperationKind],
    ) -> Result<ProjectDocument, StepError> {
        self.create_project_and_add_ops_for_material_impl(machine_id, material_id, op_kinds)
    }

    fn apply_workpiece_material_presets(
        &mut self,
        project: &mut ProjectDocument,
        material_id: &str,
        apply_matching_presets: bool,
    ) -> Result<usize, StepError> {
        self.dirty_live_gui_state = true;
        self.apply_workpiece_material_presets_impl(project, material_id, apply_matching_presets)
    }

    fn undo_last_project_edit(
        &mut self,
        project: &mut ProjectDocument,
        fallback_snapshot: &ProjectDocument,
    ) -> Result<bool, StepError> {
        self.undo_last_project_edit_impl(project, fallback_snapshot)
    }

    fn check_machinability_advisor(
        &mut self,
        project: &ProjectDocument,
        machine: &MachineDefinition,
    ) -> Result<ProjectMachinabilityReport, StepError> {
        self.check_machinability_advisor_impl(project, machine)
    }

    fn materialize_derived_preset(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        op_idx: usize,
        machine_max_rpm: Option<f64>,
    ) -> Result<String, StepError> {
        self.dirty_live_gui_state = true;
        self.materialize_derived_preset_impl(project, setup_idx, op_idx, machine_max_rpm)
    }

    fn register_and_list_global_tools(
        &mut self,
        config_dir: &Path,
        custom_tool: &Tool,
        machine_ids: &[&str],
    ) -> Result<Vec<DriverGlobalToolCatalogView>, StepError> {
        self.register_and_list_global_tools_impl(config_dir, custom_tool, machine_ids)
    }

    fn assign_global_tool_to_new_op(
        &mut self,
        project: &mut ProjectDocument,
        config_dir: &Path,
        custom_tool: &Tool,
        switch_machine_id: Option<&str>,
        op_kind: OperationKind,
        op_id: &str,
        tool_id: &str,
    ) -> Result<Option<String>, StepError> {
        self.assign_global_tool_to_new_op_impl(
            project,
            config_dir,
            custom_tool,
            switch_machine_id,
            op_kind,
            op_id,
            tool_id,
        )
    }

    fn run_mcp_tool_sequence(
        &mut self,
        config_dir: &Path,
        calls: &[(&str, serde_json::Value)],
        validate_project_path: Option<&Path>,
    ) -> Result<Vec<serde_json::Value>, StepError> {
        self.run_mcp_tool_sequence_impl(config_dir, calls, validate_project_path)
    }

    fn probe_mcp_security_rejections(
        &mut self,
        bearer_token: &str,
        authorized_op_name: &str,
    ) -> Result<DriverMcpSecurityRejectionOutcome, StepError> {
        self.probe_mcp_security_rejections_impl(bearer_token, authorized_op_name)
    }

    fn apply_authorized_mcp_edit_and_undo(
        &mut self,
        bearer_token: &str,
        authorized_op_name: &str,
    ) -> Result<DriverMcpAuthorizedUndoOutcome, StepError> {
        self.apply_authorized_mcp_edit_and_undo_impl(bearer_token, authorized_op_name)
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
        self.app.install_headless_multimodel_scene(
            project.clone(),
            part_cads,
            1,
            ToolpathCache::new(16),
            setup_idx,
        );
        self.app
            .set_setup_part_pose_headless(
                setup_idx,
                &part_key.model_id,
                part_key.body_index,
                included,
                transform,
            )
            .map_err(|e| StepError::Execution(format!("GUI set_setup_part_pose_headless: {e}")))?;
        *project = self.app.project().clone();
        Ok(())
    }

    fn reload_project_model(
        &mut self,
        project: &mut ProjectDocument,
        model_id: &str,
        v2_file_name: &str,
        v2_bytes: &[u8],
        model_files: &std::collections::BTreeMap<String, Vec<u8>>,
    ) -> Result<DriverReloadOutcome, StepError> {
        let part_cads = crate::driver::load_part_cads_from_files(project, model_files)?;
        self.app.install_headless_multimodel_scene(
            project.clone(),
            part_cads,
            1,
            ToolpathCache::new(16),
            0,
        );
        let dir = self.workspaces.alloc_dir("bdd_gui_reload_model")?;
        let v2_path = TempWorkspacePool::write_file(&dir, v2_file_name, v2_bytes)?;
        let report = self
            .app
            .reload_part_model_headless(model_id, &v2_path)
            .map_err(|e| StepError::Execution(format!("GUI reload_part_model_headless: {e}")))?;
        *project = self.app.project().clone();
        let doc = self
            .app
            .part_model_doc_headless(model_id)
            .cloned()
            .ok_or_else(|| {
                StepError::Execution(format!(
                    "GUI reload_part_model_headless did not populate part_cads['{model_id}']"
                ))
            })?;
        Ok(DriverReloadOutcome {
            cad_doc: doc,
            report,
        })
    }

    fn attempt_pack_bundle(
        &mut self,
        project_path: &Path,
        archive_path: &Path,
        allow_external_assets: bool,
    ) -> Result<Result<(), DriverUnsafeBundleError>, StepError> {
        self.attempt_pack_bundle_impl(project_path, archive_path, allow_external_assets)
    }

    fn author_sketch_entity(
        &mut self,
        project: &mut ProjectDocument,
        sketch_id: &str,
        entry: &chip_sketch::SketchEntityEntry,
    ) -> Result<(), StepError> {
        self.author_sketch_entity_impl(project, sketch_id, entry)
    }

    fn move_sketch_entity(
        &mut self,
        project: &mut ProjectDocument,
        sketch_id: &str,
        entity_id: &str,
        dx_mm: f64,
        dy_mm: f64,
    ) -> Result<(), StepError> {
        self.move_sketch_entity_impl(project, sketch_id, entity_id, dx_mm, dy_mm)
    }

    fn remove_sketch_entity(
        &mut self,
        project: &mut ProjectDocument,
        sketch_id: &str,
        entity_id: &str,
    ) -> Result<(), StepError> {
        self.remove_sketch_entity_impl(project, sketch_id, entity_id)
    }

    fn attempt_add_typography_sketch(
        &mut self,
        project: &mut ProjectDocument,
        sketch_id: &str,
        spec: &SketchTextSpec,
    ) -> Result<Result<Vec<ArcPolyline2D>, String>, StepError> {
        self.attempt_add_typography_sketch_impl(project, sketch_id, spec)
    }

    fn load_builtin_sample(
        &mut self,
        sample_id: chip_demos::SampleId,
    ) -> Result<crate::driver::DriverLoadedSample, StepError> {
        self.load_builtin_sample_impl(sample_id)
    }

    fn measure_entity_targets(
        &mut self,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        edge_id: chip_cad::EdgeId,
        bore_face_id: FaceId,
        plane_face_id: FaceId,
        mesh_p1: chip_math::DVec3,
        mesh_p2: chip_math::DVec3,
    ) -> Result<crate::driver::DriverExtendedMeasurements, StepError> {
        self.measure_entity_targets_impl(
            cad_doc,
            model_bytes,
            edge_id,
            bore_face_id,
            plane_face_id,
            mesh_p1,
            mesh_p2,
        )
    }

    fn scrub_simulation_timeline(
        &mut self,
        req: DriverSimSetupRequest<'_>,
        scrub_fractions: &[(&str, f64)],
        scrub_crash_timestamp: bool,
    ) -> Result<crate::driver::DriverTimelineScrubReport, StepError> {
        self.scrub_simulation_timeline_impl(req, scrub_fractions, scrub_crash_timestamp)
    }

    fn run_standalone_backplot(
        &mut self,
        req: &crate::driver::DriverBackplotRequest<'_>,
    ) -> Result<crate::driver::BackplotRunObservation, StepError> {
        self.run_standalone_backplot_impl(req)
    }

    fn attempt_open_invalid_gcode_file(
        &mut self,
        path: &Path,
    ) -> Result<Option<String>, StepError> {
        self.attempt_open_invalid_gcode_file_impl(path)
    }

    fn probe_standalone_mcp_readonly_mode(
        &mut self,
        config_dir: &Path,
    ) -> Result<crate::driver::DriverMcpReadonlyProbeOutcome, StepError> {
        self.probe_standalone_mcp_readonly_mode_impl(config_dir)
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
        let mut proj = ProjectDocument::new("GUI 2D Sketch Snap");
        proj.sketches.push(sketch.clone());
        self.app.install_headless_project_only(proj, None, 0);
        let live_sketch =
            self.app.project().sketches.first().ok_or_else(|| {
                StepError::Execution("GUI sketch missing after install".to_string())
            })?;
        let ctx = chip_sketch::SketchSnapContext {
            sketch: live_sketch,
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
        let mut proj = ProjectDocument::new("GUI 2D Sketch Pick");
        proj.sketches.push(sketch.clone());
        self.app.install_headless_project_only(proj, None, 0);
        let live_sketch =
            self.app.project().sketches.first().ok_or_else(|| {
                StepError::Execution("GUI sketch missing after install".to_string())
            })?;
        Ok(chip_sketch::pick_sketch_layer_2d(
            live_sketch,
            query_xy,
            edge_tol_mm,
            prefer_regions,
        ))
    }

    fn gui_mcp_seed_model_setup_and_op(
        &mut self,
        app: &mut ChipCutterApp,
        ctx: &egui::Context,
    ) -> Result<(), StepError> {
        mcp_bridge_viewport::gui_mcp_seed_model_setup_and_op_impl(app, ctx)
    }

    fn gui_mcp_query_live_state_and_project(
        &mut self,
        app: &mut ChipCutterApp,
        ctx: &egui::Context,
        session_id: &str,
        auth_token: Option<&str>,
    ) -> Result<crate::driver::GuiMcpInspectionCapture, StepError> {
        mcp_bridge_viewport::gui_mcp_query_live_state_and_project_impl(
            app, ctx, session_id, auth_token,
        )
    }

    fn gui_mcp_add_op_fixture_keepout(
        &mut self,
        app: &mut ChipCutterApp,
        ctx: &egui::Context,
        session_id: &str,
        auth_token: Option<&str>,
    ) -> Result<crate::driver::GuiMcpAuthorUndoCapture, StepError> {
        mcp_bridge_viewport::gui_mcp_add_op_fixture_keepout_impl(app, ctx, session_id, auth_token)
    }

    fn gui_mcp_invoke_undo(
        &mut self,
        app: &mut ChipCutterApp,
        ctx: &egui::Context,
        session_id: &str,
        auth_token: Option<&str>,
        cap: &mut crate::driver::GuiMcpAuthorUndoCapture,
    ) -> Result<(), StepError> {
        mcp_bridge_viewport::gui_mcp_invoke_undo_impl(app, ctx, session_id, auth_token, cap)
    }

    fn gui_mcp_invoke_redo(
        &mut self,
        app: &mut ChipCutterApp,
        ctx: &egui::Context,
        session_id: &str,
        auth_token: Option<&str>,
        cap: &mut crate::driver::GuiMcpAuthorUndoCapture,
    ) -> Result<(), StepError> {
        mcp_bridge_viewport::gui_mcp_invoke_redo_impl(app, ctx, session_id, auth_token, cap)
    }

    fn gui_mcp_run_live_generate_and_simulate(
        &mut self,
        app: &mut ChipCutterApp,
        ctx: &egui::Context,
        session_id: &str,
        auth_token: Option<&str>,
    ) -> Result<crate::driver::GuiMcpAsyncPipelineCapture, StepError> {
        mcp_bridge_viewport::gui_mcp_run_live_generate_and_simulate_impl(
            app, ctx, session_id, auth_token,
        )
    }

    fn gui_mcp_probe_read_only_guard(
        &mut self,
        app: &mut ChipCutterApp,
        ctx: &egui::Context,
        session_id: &str,
        auth_token: Option<&str>,
    ) -> Result<crate::driver::GuiMcpReadOnlyGuardCapture, StepError> {
        mcp_bridge_viewport::gui_mcp_probe_read_only_guard_impl(app, ctx, session_id, auth_token)
    }

    fn gui_viewport_prepare_scene(
        &mut self,
        app: &mut ChipCutterApp,
        ctx: &egui::Context,
        scene: crate::steps::params::ViewportCaptureScene,
    ) -> Result<(), StepError> {
        mcp_bridge_viewport::gui_viewport_prepare_scene_impl(app, ctx, scene)
    }

    fn gui_viewport_capture_scene(
        &mut self,
        app: &mut ChipCutterApp,
        ctx: &egui::Context,
        scene: crate::steps::params::ViewportCaptureScene,
    ) -> Result<crate::driver::GuiViewportCaptureAudit, StepError> {
        mcp_bridge_viewport::gui_viewport_capture_scene_impl(app, ctx, scene)
    }

    fn pick_cad_entity(
        &mut self,
        cad_doc: &CadDocument,
        ray: chip_math::Ray3,
        mm_per_pixel: f64,
        filter: chip_cad::PickFilter,
    ) -> Result<crate::driver::DriverCadPickOutcome, StepError> {
        self.pick_cad_entity_impl(cad_doc, ray, mm_per_pixel, filter)
    }

    fn expand_cad_topology(
        &mut self,
        cad_doc: &CadDocument,
        req: &crate::driver::DriverTopologyExpandRequest,
    ) -> Result<crate::driver::DriverTopologyExpandOutcome, StepError> {
        self.expand_cad_topology_impl(cad_doc, req)
    }

    fn measure_extended_pair_targets(
        &mut self,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        v1_edge: chip_cad::EdgeId,
        v1_hint: chip_math::DVec3,
        v2_edge: chip_cad::EdgeId,
        v2_hint: chip_math::DVec3,
        plane_face: FaceId,
        coax_bore_1: FaceId,
        coax_bore_2: FaceId,
    ) -> Result<crate::driver::DriverExtendedPairMeasureOutcome, StepError> {
        self.measure_extended_pair_targets_impl(
            cad_doc,
            model_bytes,
            v1_edge,
            v1_hint,
            v2_edge,
            v2_hint,
            plane_face,
            coax_bore_1,
            coax_bore_2,
        )
    }

    fn run_background_generation(
        &mut self,
        project: &mut ProjectDocument,
        cad_doc: &CadDocument,
        cad_revision: u64,
        cache: &mut ToolpathCache,
        setup_filter: Option<usize>,
    ) -> Result<crate::driver::DriverBackgroundGenOutcome, StepError> {
        self.run_background_generation_impl(project, cad_doc, cad_revision, cache, setup_filter)
    }

    fn start_and_cancel_background_generation(
        &mut self,
        project: &mut ProjectDocument,
        cad_doc: &CadDocument,
        cad_revision: u64,
        cache: &mut ToolpathCache,
        setup_idx: usize,
    ) -> Result<crate::driver::DriverBackgroundCancelOutcome, StepError> {
        self.start_and_cancel_background_generation_impl(
            project,
            cad_doc,
            cad_revision,
            cache,
            setup_idx,
        )
    }

    fn reorder_project_sketches_and_ops(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        sketch_from: usize,
        sketch_to: usize,
        op_from: usize,
        op_to: usize,
    ) -> Result<(), StepError> {
        self.reorder_project_sketches_and_ops_impl(
            project,
            setup_idx,
            sketch_from,
            sketch_to,
            op_from,
            op_to,
        )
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

    fn drive_gui_r3(
        &mut self,
        app: &mut chip_gui::app::ChipCutterApp,
        ctx: &egui::Context,
        req: crate::driver::GuiInspectorCoverageRequest,
    ) -> Result<crate::driver::GuiInspectorCoverageOutcome, StepError> {
        inspector_coverage::drive_gui_r3_impl(app, ctx, req)
    }

    fn gui_shell_panels_execute(
        &mut self,
        app: &mut chip_gui::app::ChipCutterApp,
        ctx: &egui::Context,
        req: crate::driver::GuiShellPanelsRequest,
    ) -> Result<crate::driver::GuiShellPanelsOutcome, StepError> {
        shell_panels_coverage::execute(app, ctx, req)
    }

    fn part_placement_execute(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        req: crate::driver::part_placement_types::PartPlacementRequest,
    ) -> Result<crate::driver::part_placement_types::PartPlacementOutcome, StepError> {
        self.p46_execute_impl(project, model_files, req)
    }

    fn part_placement_gui_execute(
        &mut self,
        app: &mut chip_gui::app::ChipCutterApp,
        ctx: &egui::Context,
        req: crate::driver::part_placement_types::PartPlacementGuiRequest,
    ) -> Result<crate::driver::part_placement_types::PartPlacementGuiOutcome, StepError> {
        self.p46_gui_execute_impl(app, ctx, req)
    }

    fn nesting_patterns_execute(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        req: crate::driver::nesting_patterns_types::NestingPatternsRequest,
    ) -> Result<crate::driver::nesting_patterns_types::NestingPatternsOutcome, StepError> {
        self.p47_execute_impl(project, model_files, req)
    }

    fn nesting_patterns_gui_execute(
        &mut self,
        app: &mut chip_gui::app::ChipCutterApp,
        ctx: &egui::Context,
        req: crate::driver::nesting_patterns_types::NestingPatternsGuiRequest,
    ) -> Result<crate::driver::nesting_patterns_types::NestingPatternsGuiOutcome, StepError> {
        self.dirty_live_gui_state = true;
        self.p47_gui_execute_impl(app, ctx, req)
    }

    fn tapered_cutters_execute(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        req: crate::driver::tapered_cutters_types::TaperedCuttersRequest,
    ) -> Result<crate::driver::tapered_cutters_types::TaperedCuttersOutcome, StepError> {
        self.dirty_live_gui_state = true;
        self.p49_execute_impl(project, model_files, req)
    }

    fn tapered_cutters_gui_execute(
        &mut self,
        app: &mut chip_gui::app::ChipCutterApp,
        ctx: &egui::Context,
        req: crate::driver::tapered_cutters_types::TaperedCuttersGuiRequest,
    ) -> Result<crate::driver::tapered_cutters_types::TaperedCuttersGuiOutcome, StepError> {
        self.dirty_live_gui_state = true;
        self.p49_gui_execute_impl(app, ctx, req)
    }

    fn cross_surface_parity_execute(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        req: crate::driver::cross_surface_parity_types::CrossSurfaceParityRequest,
    ) -> Result<crate::driver::cross_surface_parity_types::CrossSurfaceParityOutcome, StepError>
    {
        self.dirty_live_gui_state = true;
        self.p50_execute_impl(project, model_files, req)
    }

    fn cross_surface_parity_gui_execute(
        &mut self,
        app: &mut chip_gui::app::ChipCutterApp,
        ctx: &egui::Context,
        req: crate::driver::cross_surface_parity_types::CrossSurfaceParityGuiRequest,
    ) -> Result<crate::driver::cross_surface_parity_types::CrossSurfaceParityGuiOutcome, StepError>
    {
        self.dirty_live_gui_state = true;
        self.p50_gui_execute_impl(app, ctx, req)
    }

    fn mesh_features_vcarve_execute(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        req: crate::driver::mesh_features_vcarve_types::MeshFeaturesVcarveRequest,
    ) -> Result<crate::driver::mesh_features_vcarve_types::MeshFeaturesVcarveOutcome, StepError>
    {
        self.dirty_live_gui_state = true;
        self.p52_execute_impl(project, model_files, req)
    }

    fn lifecycle_command_execute(
        &mut self,
        project: &mut ProjectDocument,
        _model_files: &BTreeMap<String, Vec<u8>>,
        cad_doc: Option<&CadDocument>,
        cad_revision: u64,
        cache: &mut ToolpathCache,
        req: crate::driver::lifecycle_commands_types::LifecycleCommandRequest,
    ) -> Result<crate::driver::lifecycle_commands_types::LifecycleCommandOutcome, StepError> {
        self.p53_execute_impl(project, cad_doc, cad_revision, cache, req)
    }

    fn query_cad_inspection(
        &mut self,
        env: &crate::driver::measurement_queries_types::DriverQueryEnv<'_>,
        model_key: Option<&str>,
        include_topology: bool,
        expansion_seed_face: Option<u32>,
    ) -> Result<
        Result<
            crate::driver::measurement_queries_types::CadModelInspectionReport,
            crate::driver::measurement_queries_types::QueryError,
        >,
        StepError,
    > {
        self.query_cad_inspection_impl(env, model_key, include_topology, expansion_seed_face)
    }

    fn query_cad_measure(
        &mut self,
        env: &crate::driver::measurement_queries_types::DriverQueryEnv<'_>,
        setup_idx: Option<usize>,
        target_a: crate::driver::measurement_queries_types::CadMeasureTargetSpec,
        target_b: Option<crate::driver::measurement_queries_types::CadMeasureTargetSpec>,
    ) -> Result<
        Result<
            crate::driver::measurement_queries_types::CadMeasurementReport,
            crate::driver::measurement_queries_types::QueryError,
        >,
        StepError,
    > {
        self.query_cad_measure_impl(env, setup_idx, target_a, target_b)
    }

    fn query_setup_inspection(
        &mut self,
        env: &crate::driver::measurement_queries_types::DriverQueryEnv<'_>,
        setup_idx: usize,
    ) -> Result<
        Result<
            crate::driver::measurement_queries_types::SetupInspectionReport,
            crate::driver::measurement_queries_types::QueryError,
        >,
        StepError,
    > {
        self.query_setup_inspection_impl(env, setup_idx)
    }

    fn query_toolpath_summary(
        &mut self,
        env: &crate::driver::measurement_queries_types::DriverQueryEnv<'_>,
        setup_idx: usize,
        op_idx: Option<usize>,
    ) -> Result<
        Result<
            crate::driver::measurement_queries_types::SetupToolpathSummaryReport,
            crate::driver::measurement_queries_types::QueryError,
        >,
        StepError,
    > {
        self.query_toolpath_summary_impl(env, setup_idx, op_idx)
    }

    fn query_toolpath_inspection(
        &mut self,
        env: &crate::driver::measurement_queries_types::DriverQueryEnv<'_>,
        setup_idx: usize,
        op_idx: usize,
        include_clearances: bool,
    ) -> Result<
        Result<
            crate::driver::measurement_queries_types::ToolpathInspectionReport,
            crate::driver::measurement_queries_types::QueryError,
        >,
        StepError,
    > {
        self.query_toolpath_inspection_impl(env, setup_idx, op_idx, include_clearances)
    }

    fn query_simulation_metrics(
        &mut self,
        env: &crate::driver::measurement_queries_types::DriverQueryEnv<'_>,
        setup_idx: Option<usize>,
        include_multi_setup: bool,
        include_surface_finish: bool,
    ) -> Result<
        Result<
            crate::driver::measurement_queries_types::SimulationMetricsReport,
            crate::driver::measurement_queries_types::QueryError,
        >,
        StepError,
    > {
        self.query_simulation_metrics_impl(
            env,
            setup_idx,
            include_multi_setup,
            include_surface_finish,
        )
    }

    fn probe_simulated_stock(
        &mut self,
        env: &crate::driver::measurement_queries_types::DriverQueryEnv<'_>,
        setup_idx: usize,
        probe: crate::driver::measurement_queries_types::StockCaliperProbe,
    ) -> Result<
        Result<
            crate::driver::measurement_queries_types::StockCaliperReport,
            crate::driver::measurement_queries_types::QueryError,
        >,
        StepError,
    > {
        self.probe_simulated_stock_impl(env, setup_idx, probe)
    }

    fn query_setup_clearances(
        &mut self,
        env: &crate::driver::measurement_queries_types::DriverQueryEnv<'_>,
        setup_idx: usize,
    ) -> Result<
        Result<
            crate::driver::measurement_queries_types::SetupClearanceReport,
            crate::driver::measurement_queries_types::QueryError,
        >,
        StepError,
    > {
        self.query_setup_clearances_impl(env, setup_idx)
    }

    fn query_sketch_inspection(
        &mut self,
        env: &crate::driver::measurement_queries_types::DriverQueryEnv<'_>,
        sketch_id: &str,
        measure_pair: Option<(usize, usize)>,
        setup_idx: Option<usize>,
    ) -> Result<
        Result<
            crate::driver::measurement_queries_types::SketchInspectionReport,
            crate::driver::measurement_queries_types::QueryError,
        >,
        StepError,
    > {
        self.query_sketch_inspection_impl(env, sketch_id, measure_pair, setup_idx)
    }

    fn query_tool_profile(
        &mut self,
        env: &crate::driver::measurement_queries_types::DriverQueryEnv<'_>,
        tool_id: &str,
        probe_dz_mm: &[f64],
    ) -> Result<
        Result<
            crate::driver::measurement_queries_types::ToolProfileReport,
            crate::driver::measurement_queries_types::QueryError,
        >,
        StepError,
    > {
        self.query_tool_profile_impl(env, tool_id, probe_dz_mm)
    }

    fn apply_measured_operation_bottom_height(
        &mut self,
        project: &mut ProjectDocument,
        cad_doc: Option<&CadDocument>,
        cad_revision: u64,
        cache: &ToolpathCache,
        req: crate::driver::measurement_queries_types::SetOperationBottomHeightRequest,
    ) -> Result<
        Result<
            crate::driver::measurement_queries_types::CommandOutcome,
            crate::driver::measurement_queries_types::CommandError,
        >,
        StepError,
    > {
        self.apply_measured_operation_bottom_height_impl(project, cad_doc, cad_revision, cache, req)
    }

    fn undo_measured_operation_bottom_height(
        &mut self,
        project: &mut ProjectDocument,
    ) -> Result<Option<String>, StepError> {
        self.undo_measured_operation_bottom_height_impl(project)
    }

    fn cam_config_command_execute(
        &mut self,
        project: &mut ProjectDocument,
        _model_files: &std::collections::BTreeMap<String, Vec<u8>>,
        cad_doc: Option<&CadDocument>,
        cad_revision: u64,
        cache: &mut ToolpathCache,
        req: crate::driver::cam_config_commands_types::CamConfigCommandRequest,
    ) -> Result<crate::driver::cam_config_commands_types::CamConfigCommandOutcome, StepError> {
        self.p55_execute_impl(project, cad_doc, cad_revision, cache, req)
    }

    fn workholding_placement_command_execute(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &std::collections::BTreeMap<String, Vec<u8>>,
        cad_doc: Option<&CadDocument>,
        cad_revision: u64,
        cache: &mut ToolpathCache,
        req: crate::driver::workholding_placement_commands_types::WorkholdingPlacementCommandRequest,
    ) -> Result<
        crate::driver::workholding_placement_commands_types::WorkholdingPlacementCommandOutcome,
        StepError,
    > {
        self.p56_execute_impl(project, model_files, cad_doc, cad_revision, cache, req)
    }

    fn project_tools_sketch_command_execute(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &std::collections::BTreeMap<String, Vec<u8>>,
        cad_doc: Option<&CadDocument>,
        cad_revision: u64,
        cache: &mut ToolpathCache,
        req: crate::driver::project_tools_sketch_commands_types::ProjectToolsSketchCommandRequest,
    ) -> Result<
        crate::driver::project_tools_sketch_commands_types::ProjectToolsSketchCommandOutcome,
        StepError,
    > {
        self.p57_execute_impl(project, model_files, cad_doc, cad_revision, cache, req)
    }

    fn models_persistence_command_execute(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &std::collections::BTreeMap<String, Vec<u8>>,
        cad_doc: Option<&CadDocument>,
        cad_revision: u64,
        cache: &mut ToolpathCache,
        req: crate::driver::models_persistence_commands_types::ModelsPersistenceCommandRequest,
    ) -> Result<
        crate::driver::models_persistence_commands_types::ModelsPersistenceCommandOutcome,
        StepError,
    > {
        self.p58_execute_impl(project, model_files, cad_doc, cad_revision, cache, req)
    }

    fn surface_command_parity_execute(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &std::collections::BTreeMap<String, Vec<u8>>,
        cad_doc: Option<&CadDocument>,
        cad_revision: u64,
        cache: &mut ToolpathCache,
        req: crate::driver::surface_command_parity_types::SurfaceCommandParityRequest,
    ) -> Result<crate::driver::surface_command_parity_types::SurfaceCommandParityOutcome, StepError>
    {
        self.p60_execute_impl(project, model_files, cad_doc, cad_revision, cache, req)
    }

    fn is_prefix_snapshot_eligible(&self) -> bool {
        !self.dirty_live_gui_state
    }

    fn restore_prefix_state(
        &mut self,
        _state: Option<&crate::prefix_cache::DriverPrefixState>,
        project: Option<&ProjectDocument>,
        cad_doc: Option<&Arc<CadDocument>>,
        cad_revision: u64,
        toolpath_cache: &ToolpathCache,
        active_setup_idx: usize,
        model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<(), StepError> {
        // Hybrid Scene-Snapshot Re-Install: NEVER clone `ChipCutterApp`, `egui::Context`,
        // `JobDispatcher`, or `wgpu` handles — fast-install pure-data scene into our fresh app.
        if let (Some(project), Some(cad_doc)) = (project, cad_doc) {
            if crate::driver::project_uses_multimodel_composition(project)
                && !model_files.is_empty()
            {
                let part_cads = crate::driver::load_part_cads_from_files(project, model_files)?;
                self.app.install_headless_multimodel_scene(
                    project.clone(),
                    part_cads,
                    cad_revision,
                    toolpath_cache.clone(),
                    active_setup_idx,
                );
            } else {
                self.app.install_headless_scene(
                    project.clone(),
                    Arc::clone(cad_doc),
                    cad_revision,
                    toolpath_cache.clone(),
                    active_setup_idx,
                );
            }
            self.app.sim_panel_mut().backend_choice = SimComputeBackendChoice::Cpu;
        }
        Ok(())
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
            InvalidSimConfigFault::UnknownSimulationEngine => self
                .app
                .apply_sim_settings_str_headless(Some("bogus-engine"), None, None),
            InvalidSimConfigFault::UnknownComputeBackend => self
                .app
                .apply_sim_settings_str_headless(None, Some("bogus-backend"), None),
            InvalidSimConfigFault::UnknownResolutionTier => self
                .app
                .apply_sim_settings_str_headless(None, None, Some("bogus-resolution")),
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
}
