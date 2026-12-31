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
mod portable_profiles_ops;
pub(crate) mod precondition_seeders;
mod project_tools_sketch_commands_ops;
pub(crate) mod shell_panels_coverage;
mod sim_playback_ops;
mod sim_post_bundle;
mod surface_command_parity_ops;
mod tabs_and_nesting_ui;
mod tapered_cutters_ops;
mod tier3_gui_ops;
mod tier3_wave2_gui_ops;
pub(crate) mod ui_driver;
mod workholding;
mod workholding_placement_commands_ops;

use std::{
    collections::BTreeMap,
    fmt,
    path::Path,
    sync::{Arc, Condvar, Mutex, OnceLock},
    time::Duration,
};

use chip_cad::{CadDocument, is_mesh_path};
use chip_cli::CliRunOutput;
use chip_gui::app::ChipCutterApp;
use chip_math::DVec2;
use chip_project::{ProjectDocument, ToolpathCache};
use chip_sim::SimComputeBackendChoice;

use crate::{
    builders::gui_harness::new_headless_app,
    driver::{BddDriver, DriverKind, DriverReloadOutcome, TempWorkspacePool, unsupported},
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

    /// Lazily installs a single-CAD (or project-only) scene when `dirty_live_gui_state` is false,
    /// marking `dirty_live_gui_state = true`. Consolidates the 5 duplicated `ensure_p5*_scene_installed`
    /// helpers across `driver/gui/`.
    pub(super) fn ensure_scene_installed(
        &mut self,
        project: &ProjectDocument,
        cad_doc: Option<&CadDocument>,
        cad_revision: u64,
        cache: &ToolpathCache,
    ) {
        if self.dirty_live_gui_state {
            return;
        }
        if let Some(cad) = cad_doc {
            self.app.install_headless_scene(
                project.clone(),
                Arc::new(cad.clone()),
                cad_revision,
                cache.clone(),
                0,
            );
        } else {
            self.app
                .install_headless_project_only(project.clone(), None, 0);
        }
        self.dirty_live_gui_state = true;
    }

    /// Lazily installs a multi-model (when `model_files` loads >1 part CAD), single-CAD, or
    /// project-only scene when `dirty_live_gui_state` is false.
    pub(super) fn ensure_multimodel_scene_installed(
        &mut self,
        project: &ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        cad_doc: Option<&CadDocument>,
        cad_revision: u64,
        cache: &ToolpathCache,
    ) {
        if self.dirty_live_gui_state {
            return;
        }
        let part_cads = if !model_files.is_empty() {
            crate::driver::load_part_cads_from_files(project, model_files).unwrap_or_default()
        } else {
            BTreeMap::new()
        };
        if part_cads.len() > 1 || (cad_doc.is_none() && !part_cads.is_empty()) {
            self.app.install_headless_multimodel_scene(
                project.clone(),
                part_cads,
                cad_revision,
                cache.clone(),
                0,
            );
            self.dirty_live_gui_state = true;
        } else {
            self.ensure_scene_installed(project, cad_doc, cad_revision, cache);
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
    crate::driver::delegates::delegate_bdd_driver_core!();
    crate::driver::delegates::delegate_bdd_driver_desktop_shared!();

    fn kind(&self) -> DriverKind {
        DriverKind::Gui
    }

    fn require_gui(&mut self, _action: &str) -> Result<(), StepError> {
        Ok(())
    }

    fn open_welcome_desktop_session(
        &mut self,
        theme: Option<chip_gui::theme::AppTheme>,
    ) -> Result<(egui::Context, chip_gui::app::ChipCutterApp), StepError> {
        self.dirty_live_gui_state = true;
        self.open_welcome_desktop_session_impl(theme)
    }

    fn require_in_process_only(&mut self, action: &str) -> Result<(), StepError> {
        Err(unsupported(DriverKind::Gui, action))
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

    fn nesting_patterns_gui_execute(
        &mut self,
        app: &mut chip_gui::app::ChipCutterApp,
        ctx: &egui::Context,
        req: crate::driver::nesting_patterns_types::NestingPatternsGuiRequest,
    ) -> Result<crate::driver::nesting_patterns_types::NestingPatternsGuiOutcome, StepError> {
        self.dirty_live_gui_state = true;
        self.p47_gui_execute_impl(app, ctx, req)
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

    crate::driver::delegates::delegate_fns! {
        fn run_cli_build_on_disk => run_cli_build_on_disk_impl(project_path: &Path, output_dir: &Path) -> Result<CliRunOutput, StepError>;
        fn part_placement_gui_execute => p46_gui_execute_impl(app: &mut chip_gui::app::ChipCutterApp, ctx: &egui::Context, req: crate::driver::part_placement_types::PartPlacementGuiRequest) -> Result<crate::driver::part_placement_types::PartPlacementGuiOutcome, StepError>;
        fn workholding_placement_command_execute => p56_execute_impl(project: &mut ProjectDocument, model_files: &BTreeMap<String, Vec<u8>>, cad_doc: Option<&CadDocument>, cad_revision: u64, cache: &mut ToolpathCache, req: crate::driver::workholding_placement_commands_types::WorkholdingPlacementCommandRequest) -> Result<crate::driver::workholding_placement_commands_types::WorkholdingPlacementCommandOutcome, StepError>;
        fn project_tools_sketch_command_execute => p57_execute_impl(project: &mut ProjectDocument, model_files: &BTreeMap<String, Vec<u8>>, cad_doc: Option<&CadDocument>, cad_revision: u64, cache: &mut ToolpathCache, req: crate::driver::project_tools_sketch_commands_types::ProjectToolsSketchCommandRequest) -> Result<crate::driver::project_tools_sketch_commands_types::ProjectToolsSketchCommandOutcome, StepError>;
        fn models_persistence_command_execute => p58_execute_impl(project: &mut ProjectDocument, model_files: &BTreeMap<String, Vec<u8>>, cad_doc: Option<&CadDocument>, cad_revision: u64, cache: &mut ToolpathCache, req: crate::driver::models_persistence_commands_types::ModelsPersistenceCommandRequest) -> Result<crate::driver::models_persistence_commands_types::ModelsPersistenceCommandOutcome, StepError>;
        fn gui_desktop_safety_drift_execute => gui_desktop_safety_drift_execute_impl(project: &mut ProjectDocument, model_files: &BTreeMap<String, Vec<u8>>, cad_doc: Option<&CadDocument>, cad_revision: u64, cache: &mut ToolpathCache, req: crate::driver::surface_command_parity_types::DesktopSafetyDriftRequest) -> Result<crate::driver::surface_command_parity_types::SurfaceCommandParityOutcome, StepError>;
        fn surface_command_parity_execute => p60_execute_impl(project: &mut ProjectDocument, model_files: &BTreeMap<String, Vec<u8>>, cad_doc: Option<&CadDocument>, cad_revision: u64, cache: &mut ToolpathCache, req: crate::driver::surface_command_parity_types::SurfaceCommandParityRequest) -> Result<crate::driver::surface_command_parity_types::SurfaceCommandParityOutcome, StepError>;
        fn tier3_gui_viewport_pick => tier3_gui_viewport_pick_impl(scenario: crate::steps::params::GuiViewportPickScenario) -> Result<crate::driver::tier3_types::GuiInteractiveObs, StepError>;
        fn tier3_gui_global_shortcut => tier3_gui_global_shortcut_impl(action: crate::steps::params::GuiGlobalShortcutAction) -> Result<crate::driver::tier3_types::GuiInteractiveObs, StepError>;
        fn tier3_gui_viewport_hotkey => tier3_gui_viewport_hotkey_impl(hotkey: crate::steps::params::GuiViewportHotkeyAction) -> Result<crate::driver::tier3_types::GuiInteractiveObs, StepError>;
        fn tier3_gui_escape_cascade => tier3_gui_escape_cascade_impl(layer: crate::steps::params::GuiEscapeCascadeLayer) -> Result<crate::driver::tier3_types::GuiInteractiveObs, StepError>;
        fn tier3_gui_redo_ctrl_shift_z => tier3_gui_redo_ctrl_shift_z_impl() -> Result<crate::driver::tier3_types::GuiInteractiveObs, StepError>;
        fn tier3_gui_sim_display_toggle => tier3_gui_sim_display_toggle_impl(toggle: crate::steps::params::GuiSimDisplayToggle) -> Result<crate::driver::tier3_types::GuiInteractiveObs, StepError>;
        fn tier3_gui_sim_speed_and_collision_jump => tier3_gui_sim_speed_and_collision_jump_impl() -> Result<crate::driver::tier3_types::GuiInteractiveObs, StepError>;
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

    fn tier3_gui_desktop_workflow(
        &mut self,
        req: crate::driver::tier3_types::GuiDesktopWorkflowRequest,
    ) -> Result<crate::driver::tier3_types::GuiInteractiveObs, StepError> {
        self.tier3_gui_desktop_workflow_impl(req)
    }
}
