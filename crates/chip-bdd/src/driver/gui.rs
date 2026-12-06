//! [`GuiDriver`] — full headless `ChipCutterApp` GUI driver (`160 / 160` applicable scenarios).
//!
//! Drives a real headless [`ChipCutterApp::new_headless`] instance through its dialog-free
//! [`chip_gui::app::headless_api`] hooks, panel states (`VectorImportModalState`,
//! `ToolLibraryModalState`, `FlipJigWizardModalState`, `SoftJawWizardModalState`,
//! `MeasureToolState`, `SimulationPanelState`, `GCodePreviewPanelState`, `MachineManager`,
//! `PostProfileInspector`), and background worker pollers (`JobDispatcher`, `SimulationPanelState`)
//! while strictly isolating temporary files/config directories from `$HOME/.config/chipcutter`.

use std::{
    fmt,
    path::Path,
    sync::{Arc, Condvar, Mutex, OnceLock},
    time::Duration,
};

use chip_cad::{
    CadDocument, CadError, FaceId, MeasurementResult, MeshUnitKind, ModelTransform, is_mesh_path,
};
use chip_cam::{
    CamError, FixtureBody, FixtureKind, FixturePlateClamp, FixturePlatePin,
    FixturePlateSlotIssueKind, MachinabilityCheckKind, MachinabilityFix, MachinabilitySeverity,
    Operation, OperationKind, OperationStatus, PinWcsZDatum, ReachAnalysisResult, ResolvedSetup,
    grid_coord_to_xy_mm,
};
use chip_cli::CliRunOutput;
use chip_gui::{
    app::{
        ChipCutterApp,
        headless_api::{HeadlessFeedsEval, HeadlessSimOptions},
    },
    panels::project_properties::ProjectPropertiesActions,
};
use chip_machines::{
    CARVERA_MACHINE_ID, MachineDefinition, MachineStorageError, builtin_carvera_machine,
    builtin_machine_definitions,
};
use chip_math::{ArcPolyline2D, DVec2, DisplayUnit, ParamLength};
use chip_post::{PostOutputFile, PostProfile};
use chip_project::{
    BundleError, FixturePlateWorkflowConfig, FlipJigConfig, ModelEntry, ProjectDocument,
    ProjectIoError, ProjectMachinabilityReport, ProjectValidationReport, SoftJawConfig,
    ToolpathCache, compute_sha256_hex,
};
use chip_sim::{SimComputeBackendChoice, SimResolution};
use chip_sketch::{
    DxfImportOptions, DxfImportReport, PointPatternSpec, RectAnchorMode, SketchEntity,
    SketchEntityEntry, SketchLayer, SketchTextSpec, SvgImportOptions, SvgImportReport,
    VectorImportUnits,
};
use chip_tools::{
    ALUMINUM_6061_T6_ID, ALUMINUM_6063_T5_ID, AUTO_MATERIAL_PRESET_ID, CoolantMode, CutterGeometry,
    FusionImportError, FusionImportReport, ProjectMaterialSelection, SpindleDirection, Tool,
    ToolId, derive_preset_for_material, evaluate_preset_match, resolve_workpiece_material,
};

use crate::{
    driver::{
        BddDriver, DriverAdvisorFixOutcome, DriverBundleRoundtripOutcome, DriverFeedsCalcRequest,
        DriverFeedsCalcResult, DriverFixturePlateRequest, DriverFixturePlateSummary,
        DriverFlipJigOutcome, DriverGenerateOutcome, DriverGenerateRequest, DriverKind,
        DriverMachineGuardOutcome, DriverMaterialWorkflowOutcome, DriverParametricSketchSpec,
        DriverPlateFlipOutcome, DriverPostGuardOutcome, DriverPostRequest, DriverProbedPinDatum,
        DriverProjectOpenOutcome, DriverRayProbeResult, DriverReloadOutcome, DriverSimResult,
        DriverSimSetupRequest, DriverSmoothPreviewSummary, DriverSoftJawOutcome,
        DriverUnsafeBundleError, TempWorkspacePool,
        in_process::{
            build_fixture_plate_summary, extract_plate_pin_and_clamp_grids,
            extract_plate_slot_issues, in_process_count_non_flat_quads, in_process_probe_ray,
            in_process_verify_tabs,
        },
        not_applicable, unsupported,
    },
    registry::StepError,
};

const HEADLESS_GUI_TIMEOUT: Duration = Duration::from_secs(300);

/// Bounds how many parallel `cargo test` threads simultaneously dispatch `rayon::spawn` jobs
/// through headless `ChipCutterApp` workers so Rayon's global injector queue is never starved
/// by 16+ concurrent heavy `.par_iter()` workloads.
const MAX_CONCURRENT_GUI_WORKERS: usize = 4;

struct GuiWorkerPermit;

impl GuiWorkerPermit {
    fn acquire() -> Self {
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
    ctx: egui::Context,
    app: ChipCutterApp,
    workspaces: TempWorkspacePool,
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

    fn install_scene_for_driver(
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

    fn load_cad_for_measure(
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
        let dir = self.workspaces.alloc_dir("bdd_gui_step")?;
        let path = TempWorkspacePool::write_file(&dir, file_name, step_bytes)?;
        self.app
            .import_step_headless(&path)
            .map_err(|e| StepError::Execution(format!("GUI STEP import failed: {e}")))
    }

    fn attempt_import_step_file(
        &mut self,
        path: &Path,
    ) -> Result<Result<CadDocument, CadError>, StepError> {
        Ok(self.app.import_step_headless(path))
    }

    fn reload_step(
        &mut self,
        project: &mut ProjectDocument,
        v1_file_name: &str,
        v1_step_bytes: &[u8],
        v2_file_name: &str,
        v2_step_bytes: &[u8],
        _expect_needs_repick: bool,
    ) -> Result<DriverReloadOutcome, StepError> {
        let dir = self.workspaces.alloc_dir("bdd_gui_reload")?;
        let v1_path = TempWorkspacePool::write_file(&dir, v1_file_name, v1_step_bytes)?;
        let v2_path = TempWorkspacePool::write_file(&dir, v2_file_name, v2_step_bytes)?;

        self.app.import_step_headless(&v1_path).map_err(|e| {
            StepError::Execution(format!("GUI load Rev 1 STEP '{v1_file_name}': {e}"))
        })?;
        *self.app.project_mut() = project.clone();
        self.app.set_project_dir_headless(Some(&dir));

        let _permit = GuiWorkerPermit::acquire();
        let report = self
            .app
            .replace_step_with_rebind_headless(&v2_path)
            .map_err(|e| {
                StepError::Execution(format!("GUI reload Rev 2 STEP '{v2_file_name}': {e}"))
            })?;
        *project = self.app.project().clone();
        let cad_doc = self
            .app
            .effective_cad_doc_and_rev()
            .map(|(doc, _)| doc.clone())
            .ok_or_else(|| {
                StepError::Execution("GUI reload completed with no loaded CAD model".to_string())
            })?;
        Ok(DriverReloadOutcome { cad_doc, report })
    }

    fn import_mesh(
        &mut self,
        file_name: &str,
        bytes: &[u8],
        unit_override: Option<MeshUnitKind>,
    ) -> Result<Result<CadDocument, CadError>, StepError> {
        let dir = self.workspaces.alloc_dir("bdd_gui_mesh")?;
        let path = TempWorkspacePool::write_file(&dir, file_name, bytes)?;
        Ok(self.app.import_mesh_headless(&path, unit_override))
    }

    fn transform_model(
        &mut self,
        model_path: &Path,
        xf: &ModelTransform,
    ) -> Result<Result<CadDocument, CadError>, StepError> {
        if let Err(err) = xf.validate() {
            return Ok(Err(err));
        }
        let load_res = if is_mesh_path(model_path) {
            self.app.import_mesh_headless(model_path, None)
        } else {
            self.app.import_step_headless(model_path)
        };
        if let Err(err) = load_res {
            return Ok(Err(err));
        }
        Ok(self.app.apply_model_transform_headless(0, *xf))
    }

    fn import_dxf(
        &mut self,
        dxf_bytes: &[u8],
        units: VectorImportUnits,
        join_tol_mm: f64,
    ) -> Result<Result<DxfImportReport, String>, StepError> {
        let opts = DxfImportOptions {
            sketch_id: "sk_dxf_1".to_string(),
            sketch_name: "Imported DXF".to_string(),
            setup_id: "setup_1".to_string(),
            units,
            join_tolerance_mm: join_tol_mm,
            ..DxfImportOptions::default()
        };
        Ok(self.app.import_dxf_headless(dxf_bytes, opts))
    }

    fn import_svg(
        &mut self,
        svg_bytes: &[u8],
        dpi: f64,
    ) -> Result<Result<SvgImportReport, String>, StepError> {
        let opts = SvgImportOptions {
            sketch_id: "sk_svg_1".to_string(),
            sketch_name: "Imported SVG".to_string(),
            setup_id: "setup_1".to_string(),
            svg_dpi: dpi,
            ..SvgImportOptions::default()
        };
        Ok(self.app.import_svg_headless(svg_bytes, opts))
    }

    fn add_workholding_fixtures(
        &mut self,
        project: &mut ProjectDocument,
        cad_doc: &CadDocument,
        _part_step_bytes: Option<(&str, &[u8])>,
        clamp_xy: DVec2,
        fixture_model_id: &str,
    ) -> Result<ProjectValidationReport, StepError> {
        self.install_scene_for_driver(project, cad_doc, 1, &ToolpathCache::new(16), 0);

        let fix_sha = compute_sha256_hex(b"fixture_tombstone_geometry_placeholder");
        self.app
            .add_fixture_model_headless(ModelEntry::new_fixture(
                fixture_model_id,
                "tombstone_fixture.step",
                &fix_sha,
            ))
            .map_err(StepError::Execution)?;

        for fixture in [
            FixtureBody::default_vise("fix_vise", "Shop Vise"),
            FixtureBody::default_toe_clamp("fix_clamp", "Outer Toe Clamp", clamp_xy, 0.0),
            FixtureBody::default_spoilboard("fix_spoilboard", "Sacrificial Spoilboard"),
            FixtureBody::default_imported_model(
                "fix_imported",
                "Imported Tombstone",
                fixture_model_id,
            ),
        ] {
            self.app
                .add_fixture_headless(0, fixture)
                .map_err(StepError::Execution)?;
        }

        *project = self.app.project().clone();
        Ok(self.app.validate_active_project_headless(None, None))
    }

    fn run_flip_jig_wizard(
        &mut self,
        project: &ProjectDocument,
        cad_doc: &CadDocument,
        _part_step_bytes: Option<(&str, &[u8])>,
        config: &FlipJigConfig,
    ) -> Result<DriverFlipJigOutcome, StepError> {
        self.install_scene_for_driver(project, cad_doc, 1, &ToolpathCache::new(16), 0);
        let plan = self
            .app
            .run_flip_jig_wizard_headless(config.clone())
            .map_err(|e| StepError::Execution(format!("GUI flip-jig wizard failed: {e}")))?;

        Ok(DriverFlipJigOutcome {
            pin_centers_setup1_wcs: plan.pin_centers_setup1_wcs.clone(),
            flip_axis: plan.flip_axis,
            flip_centerline_mm: plan.flip_centerline_mm,
            min_part_clearance_mm: plan.min_part_clearance_mm,
            max_symmetry_error_mm: plan.max_symmetry_error_mm,
            pin_sketch_entity_count: plan.pin_sketch.entities.len(),
            setup2_flip: plan.setup2_flip.clone(),
            plan: Some(plan),
        })
    }

    fn run_soft_jaw_wizard(
        &mut self,
        project: &ProjectDocument,
        cad_doc: &CadDocument,
        _part_step_bytes: Option<(&str, &[u8])>,
        config: &SoftJawConfig,
    ) -> Result<DriverSoftJawOutcome, StepError> {
        self.install_scene_for_driver(project, cad_doc, 1, &ToolpathCache::new(16), 0);
        let plan = self
            .app
            .run_soft_jaw_wizard_headless(config.clone())
            .map_err(|e| StepError::Execution(format!("GUI soft-jaw wizard failed: {e}")))?;

        Ok(DriverSoftJawOutcome {
            machining_setup: plan.machining_setup.clone(),
            pocket_sketch: plan.pocket_sketch.clone(),
            has_both_pockets: !plan.fixed_pocket_2d.is_empty()
                && !plan.movable_pocket_2d.is_empty(),
            fixed_jaw_stl: plan.fixed_jaw_stl.clone(),
            movable_jaw_stl: plan.movable_jaw_stl.clone(),
            fixed_jaw_triangle_count: plan.fixed_jaw_triangle_count,
            movable_jaw_triangle_count: plan.movable_jaw_triangle_count,
            plan: Some(plan),
        })
    }

    fn validate_project(
        &mut self,
        project: &ProjectDocument,
        project_dir: Option<&Path>,
        cad_doc: Option<&CadDocument>,
        _model_bytes: Option<(&str, &[u8])>,
        machine_override: Option<&MachineDefinition>,
    ) -> Result<ProjectValidationReport, StepError> {
        if let Some(doc) = cad_doc {
            self.install_scene_for_driver(project, doc, 1, &ToolpathCache::new(16), 0);
            self.app.set_project_dir_headless(project_dir);
        } else {
            self.app
                .install_headless_project_only(project.clone(), project_dir, 0);
        }
        Ok(self
            .app
            .validate_active_project_headless(project_dir, machine_override))
    }

    fn analyze_machinability(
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

    fn open_project_file(&mut self, path: &Path) -> Result<DriverProjectOpenOutcome, StepError> {
        match self.app.open_project_headless(path) {
            Ok(doc) => Ok(DriverProjectOpenOutcome::Loaded(Box::new(doc))),
            Err(ProjectIoError::TomlParse(e)) => {
                Ok(DriverProjectOpenOutcome::ParseError(e.to_string()))
            }
            Err(ProjectIoError::UnsupportedSchema { found, supported }) => {
                Ok(DriverProjectOpenOutcome::UnsupportedVersion {
                    found: Some(found),
                    message: format!(
                        "unsupported `.chip.toml` schema version {found} (max supported: {supported})"
                    ),
                })
            }
            Err(other) => Ok(DriverProjectOpenOutcome::OtherError(other.to_string())),
        }
    }

    fn simulate_setup(
        &mut self,
        req: DriverSimSetupRequest<'_>,
    ) -> Result<DriverSimResult, StepError> {
        self.install_scene_for_driver(
            req.project,
            req.cad_doc,
            req.cad_revision,
            req.cache,
            req.setup_idx,
        );

        let opts = HeadlessSimOptions {
            engine: req.engine,
            resolution: req.resolution,
            backend_choice: SimComputeBackendChoice::Cpu,
            verify_config: req.verify_config,
            initial_stock_from_part: req.initial_stock_from_part,
            tolerance_mm: req.tolerance_mm,
            cl_override: req.cl_override,
            auto_generate_if_needed: true,
        };
        let _permit = GuiWorkerPermit::acquire();
        let sim = self
            .app
            .simulate_setup_with_options_headless(
                &self.ctx,
                req.setup_idx,
                &opts,
                HEADLESS_GUI_TIMEOUT,
            )
            .map_err(|e| StepError::Execution(format!("GUI simulate_setup failed: {e}")))?;

        let tol_mm = req.tolerance_mm.unwrap_or(req.verify_config.gouge_tol_mm);
        let smooth_preview = if req.smooth_preview {
            let volume_before_mm3 = sim.final_stock.compute_volume_mm3();
            let err_before = sim.compute_error_report_at_tolerance(tol_mm);
            let raw_mesh = self
                .app
                .extract_preview_stock_mesh_headless(false)
                .map_err(|e| StepError::Execution(format!("GUI raw preview mesh: {e}")))?;
            let smooth_mesh = self
                .app
                .extract_preview_stock_mesh_headless(true)
                .map_err(|e| StepError::Execution(format!("GUI smooth preview mesh: {e}")))?;
            let volume_after_mm3 = sim.final_stock.compute_volume_mm3();
            let volume_delta_mm3 = (volume_after_mm3 - volume_before_mm3).abs();
            let err_after = sim.compute_error_report_at_tolerance(tol_mm);
            Some(DriverSmoothPreviewSummary {
                raw_vertex_count: raw_mesh.vertices.len(),
                raw_triangle_count: raw_mesh.indices.len() / 3,
                raw_non_flat_quad_count: in_process_count_non_flat_quads(&raw_mesh),
                smoothed_vertex_count: smooth_mesh.vertices.len(),
                smoothed_triangle_count: smooth_mesh.indices.len() / 3,
                smoothed_non_flat_quad_count: in_process_count_non_flat_quads(&smooth_mesh),
                volume_before_mm3,
                volume_after_mm3,
                volume_delta_mm3,
                metrology_invariant: volume_delta_mm3 <= 1e-9 && err_before == err_after,
            })
        } else {
            None
        };

        let ray_probes: Vec<DriverRayProbeResult> = req
            .probe_rays
            .iter()
            .map(|&(origin, dir)| {
                let d = dir.normalize_or_zero();
                in_process_probe_ray(&sim.final_stock, origin, d)
            })
            .collect();

        let tab_verification = if req.verify_tabs {
            Some(in_process_verify_tabs(
                self.app.project(),
                req.setup_idx,
                self.app.toolpath_cache(),
                req.cad_revision,
                &sim,
            ))
        } else {
            None
        };

        let mut out = DriverSimResult::from_in_process(sim);
        out.smooth_preview = smooth_preview;
        out.ray_probes = ray_probes;
        out.tab_verification = tab_verification;
        Ok(out)
    }

    fn simulate_all_setups(
        &mut self,
        project: &mut ProjectDocument,
        cad_doc: &CadDocument,
        cad_revision: u64,
        cache: &mut ToolpathCache,
        _model_bytes: Option<(&str, &[u8])>,
    ) -> Result<Vec<DriverSimResult>, StepError> {
        self.install_scene_for_driver(project, cad_doc, cad_revision, cache, 0);
        self.app.sim_panel_mut().resolution = SimResolution::Standard;
        self.app.sim_panel_mut().backend_choice = SimComputeBackendChoice::Cpu;

        let _permit = GuiWorkerPermit::acquire();
        let gen_out = self
            .app
            .generate_filtered_and_wait_headless(&self.ctx, None, None, HEADLESS_GUI_TIMEOUT)
            .map_err(|e| {
                StepError::Execution(format!("GUI generate before multi-setup sim failed: {e}"))
            })?;
        if !gen_out.errors.is_empty() {
            return Err(StepError::Execution(format!(
                "GUI toolpath generation errors before multi-setup sim: {:?}",
                gen_out.errors
            )));
        }
        *project = self.app.project().clone();
        *cache = self.app.toolpath_cache().clone();

        let sims = self
            .app
            .simulate_all_setups_and_wait_headless(&self.ctx, HEADLESS_GUI_TIMEOUT)
            .map_err(|e| StepError::Execution(format!("GUI simulate_all_setups failed: {e}")))?;

        Ok(sims
            .into_iter()
            .map(DriverSimResult::from_in_process)
            .collect())
    }

    fn post_project_setup(
        &mut self,
        req: DriverPostRequest<'_>,
    ) -> Result<Result<Vec<PostOutputFile>, String>, StepError> {
        self.install_scene_for_driver(
            req.project,
            req.cad_doc,
            req.cad_revision,
            req.cache,
            req.setup_idx,
        );
        Ok(self
            .app
            .post_setup_headless(req.setup_idx, Some(req.post_profile), req.program_stem)
            .map_err(|e| e.to_string()))
    }

    fn run_cli_build_on_disk(
        &mut self,
        _project_path: &Path,
        _output_dir: &Path,
    ) -> Result<CliRunOutput, StepError> {
        Err(not_applicable(DriverKind::Gui, "run_cli_build_on_disk"))
    }

    fn pack_and_unpack_bundle(
        &mut self,
        project: &ProjectDocument,
        src_dir: &Path,
        archive_path: &Path,
        extract_dir: &Path,
    ) -> Result<DriverBundleRoundtripOutcome, StepError> {
        self.app
            .install_headless_project_only(project.clone(), Some(src_dir), 0);
        let summary = self
            .app
            .export_chipz_summary_headless(archive_path, false)
            .map_err(|e| StepError::Execution(format!("GUI export_chipz failed: {e}")))?;
        let unpacked_project = self
            .app
            .open_chipz_headless(archive_path, extract_dir)
            .map_err(|e| StepError::Execution(format!("GUI open_chipz failed: {e}")))?;
        Ok(DriverBundleRoundtripOutcome {
            model_count: summary.model_files.len(),
            custom_post_count: summary.custom_post_files.len(),
            custom_machine_count: summary.custom_machine_files.len(),
            unpacked_project,
            extract_dir: extract_dir.to_path_buf(),
        })
    }

    fn attempt_unpack_bundle(
        &mut self,
        archive_path: &Path,
        extract_dir: &Path,
    ) -> Result<Result<(), DriverUnsafeBundleError>, StepError> {
        match self.app.open_chipz_headless(archive_path, extract_dir) {
            Ok(_) => Ok(Ok(())),
            Err(err) => Ok(Err(DriverUnsafeBundleError {
                is_unsafe_path: matches!(err, BundleError::UnsafeEntryPath { .. }),
                message: err.to_string(),
            })),
        }
    }

    fn import_fusion_tools(
        &mut self,
        file_ext: &str,
        raw_bytes: &[u8],
        lib_name: &str,
    ) -> Result<Result<FusionImportReport, FusionImportError>, StepError> {
        Ok(self
            .app
            .import_fusion_tools_headless(file_ext, raw_bytes, lib_name))
    }

    fn generate_project(
        &mut self,
        req: DriverGenerateRequest<'_>,
    ) -> Result<DriverGenerateOutcome, StepError> {
        self.install_scene_for_driver(req.project, req.cad_doc, req.cad_revision, req.cache, 0);
        let _permit = GuiWorkerPermit::acquire();
        let out = self
            .app
            .generate_filtered_and_wait_headless(
                &self.ctx,
                req.setup_filter,
                req.op_filter,
                HEADLESS_GUI_TIMEOUT,
            )
            .map_err(|e| StepError::Execution(format!("GUI generate_project failed: {e}")))?;
        *req.project = self.app.project().clone();
        *req.cache = self.app.toolpath_cache().clone();
        Ok(DriverGenerateOutcome {
            generated: out.generated,
            errors: out.errors,
        })
    }

    fn suppress_operation(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        op_id: &str,
        _model_bytes: Option<(&str, &[u8])>,
    ) -> Result<(), StepError> {
        self.app
            .install_headless_project_only(project.clone(), None, setup_idx);
        self.app
            .suppress_operation_headless(setup_idx, op_id)
            .map_err(StepError::Execution)?;
        *project = self.app.project().clone();
        Ok(())
    }

    fn edit_operation_stepdown(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        op_id: &str,
        stepdown_mm: f64,
        _model_bytes: Option<(&str, &[u8])>,
    ) -> Result<Vec<String>, StepError> {
        self.app
            .install_headless_project_only(project.clone(), None, setup_idx);
        let dirty_ids = self
            .app
            .edit_operation_stepdown_headless(setup_idx, op_id, stepdown_mm)
            .map_err(StepError::Execution)?;
        *project = self.app.project().clone();
        Ok(dirty_ids)
    }

    fn measure_single_bore(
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

    fn measure_bore_pair(
        &mut self,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        face_a: FaceId,
        face_b: FaceId,
    ) -> Result<MeasurementResult, StepError> {
        self.measure_face_pair(cad_doc, model_bytes, face_a, face_b)
    }

    fn measure_face_pair(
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

    fn analyze_tool_reach(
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

    fn apply_machinability_fixes(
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

    fn calculate_feeds_and_speeds(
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

    fn match_material_preset(
        &mut self,
        tool: &Tool,
        material_id: &str,
    ) -> Result<Option<String>, StepError> {
        Ok(self.app.match_tool_preset_headless(tool, material_id))
    }

    fn exercise_material_preset_workflow(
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

    fn exercise_post_profile_guards_and_clone(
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

    fn exercise_machine_profile_guards_and_clone(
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

    fn resolve_setup(
        &mut self,
        project: &ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        _model_bytes: Option<(&str, &[u8])>,
    ) -> Result<ResolvedSetup, StepError> {
        self.install_scene_for_driver(project, cad_doc, 1, &ToolpathCache::new(16), setup_idx);
        self.app
            .resolve_active_setup_headless()
            .map_err(|e| StepError::Execution(format!("GUI resolve_setup failed: {e}")))
    }

    fn author_parametric_sketch(
        &mut self,
        project: &mut ProjectDocument,
        spec: &DriverParametricSketchSpec,
    ) -> Result<(), StepError> {
        let setup_idx = project
            .setups
            .iter()
            .position(|s| s.id == spec.setup_id)
            .ok_or_else(|| StepError::MissingState(spec.setup_id.clone()))?;
        self.install_scene_for_driver(
            project,
            &CadDocument::empty(),
            0,
            &ToolpathCache::new(16),
            setup_idx,
        );
        let resolved = self
            .app
            .resolve_active_setup_headless()
            .map_err(|e| StepError::Execution(format!("GUI resolve pure-2D setup: {e}")))?;
        let eval_ctx = resolved.eval_context(DisplayUnit::Millimeter);
        let parse_len = |expr: &str| -> Result<ParamLength, StepError> {
            ParamLength::parse(expr, &eval_ctx)
                .map_err(|e| StepError::Execution(format!("parse formula '{expr}': {e}")))
        };

        let sketch = SketchLayer::new(&spec.sketch_id, &spec.sketch_name, &spec.setup_id);
        let sk_idx = self.app.add_sketch_headless(sketch);

        self.app
            .add_sketch_entity_headless(
                sk_idx,
                SketchEntityEntry {
                    id: spec.rect_entity_id.clone(),
                    name: "Stock-Linked Perimeter".to_string(),
                    sub_layer: Some("PERIMETER".to_string()),
                    is_construction: false,
                    entity: SketchEntity::Rectangle {
                        anchor: RectAnchorMode::Center,
                        x: parse_len("stock_x / 2")?,
                        y: parse_len("stock_y / 2")?,
                        width: parse_len(&format!("stock_x - {}", spec.margin_mm))?,
                        height: parse_len(&format!("stock_y - {}", spec.margin_mm))?,
                        corner_radius: ParamLength::from_mm(spec.corner_radius_mm),
                        rotation_deg: 0.0,
                    },
                },
            )
            .map_err(StepError::Execution)?;

        self.app
            .add_sketch_entity_headless(
                sk_idx,
                SketchEntityEntry {
                    id: spec.pattern_entity_id.clone(),
                    name: "Bolt Circle".to_string(),
                    sub_layer: Some("HOLES".to_string()),
                    is_construction: false,
                    entity: SketchEntity::PointPattern(PointPatternSpec::BoltCircle {
                        center_x: parse_len("stock_x / 2")?,
                        center_y: parse_len("stock_y / 2")?,
                        bolt_circle_diameter: ParamLength::from_mm(spec.bolt_circle_dia_mm),
                        hole_diameter: ParamLength::from_mm(spec.hole_dia_mm),
                        count: spec.hole_count,
                        start_angle_deg: spec.start_angle_deg,
                    }),
                },
            )
            .map_err(StepError::Execution)?;

        *project = self.app.project().clone();
        Ok(())
    }

    fn set_sketch_entity_construction(
        &mut self,
        project: &mut ProjectDocument,
        sketch_id: &str,
        entity_id: &str,
        is_construction: bool,
    ) -> Result<(), StepError> {
        self.app
            .install_headless_project_only(project.clone(), None, 0);
        let sk_idx = self
            .app
            .project()
            .sketches
            .iter()
            .position(|s| s.id == sketch_id)
            .ok_or_else(|| StepError::MissingState(sketch_id.to_string()))?;
        let ent_idx = self.app.project().sketches[sk_idx]
            .entities
            .iter()
            .position(|e| e.id == entity_id)
            .ok_or_else(|| StepError::MissingState(entity_id.to_string()))?;
        self.app
            .set_sketch_entity_construction_headless(sk_idx, ent_idx, is_construction)
            .map_err(StepError::Execution)?;
        *project = self.app.project().clone();
        Ok(())
    }

    fn extract_sketch_features(
        &mut self,
        project: &ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        _model_bytes: Option<(&str, &[u8])>,
        sketch_id: &str,
        region_id: &str,
    ) -> Result<Result<(), CamError>, StepError> {
        self.install_scene_for_driver(project, cad_doc, 1, &ToolpathCache::new(16), setup_idx);
        Ok(self
            .app
            .extract_sketch_features_headless(setup_idx, sketch_id, region_id))
    }

    fn add_typography_sketch(
        &mut self,
        project: &mut ProjectDocument,
        sketch_id: &str,
        spec: &SketchTextSpec,
    ) -> Result<Vec<ArcPolyline2D>, StepError> {
        self.app
            .install_headless_project_only(project.clone(), None, 0);
        let strokes = self
            .app
            .add_typography_to_sketch_headless(sketch_id, spec.clone())
            .map_err(StepError::Execution)?;
        *project = self.app.project().clone();
        Ok(strokes)
    }

    fn link_shared_keepout(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        keepout_id: &str,
        op_ids: &[String],
        _model_bytes: Option<(&str, &[u8])>,
    ) -> Result<(), StepError> {
        self.app
            .install_headless_project_only(project.clone(), None, setup_idx);
        for op_id in op_ids {
            if let Some(op_idx) = self
                .app
                .project()
                .setups
                .get(setup_idx)
                .and_then(|s| s.operations.iter().position(|o| &o.id == op_id))
            {
                self.app
                    .link_shared_keepout_headless(setup_idx, op_idx, keepout_id)
                    .map_err(StepError::Execution)?;
            }
        }
        *project = self.app.project().clone();
        Ok(())
    }

    fn add_fixture_plate_with_hardware(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        _model_bytes: Option<(&str, &[u8])>,
        req: &DriverFixturePlateRequest,
    ) -> Result<DriverFixturePlateSummary, StepError> {
        self.install_scene_for_driver(project, cad_doc, 1, &ToolpathCache::new(16), setup_idx);
        let f_idx = self
            .app
            .add_fixture_plate_headless(setup_idx, req.preset)
            .map_err(StepError::Execution)?;

        let invalid_pin_rejected = if let Some(bad_grid) = req.invalid_pin_grid {
            self.app
                .add_plate_pin_headless(
                    setup_idx,
                    f_idx,
                    FixturePlatePin::new("", "Invalid Slot Pin", bad_grid, 6.0, 6.0, false),
                    false,
                )
                .map_err(StepError::Execution)?;
            let issues = extract_plate_slot_issues(self.app.project(), setup_idx, f_idx);
            let val = self.app.validate_active_project_headless(None, None);
            let rejected = issues
                .iter()
                .any(|i| i.kind == FixturePlateSlotIssueKind::PinOnNonReamedHole)
                && val.error_count() > 0;
            let _ = self.app.undo_headless();
            rejected
        } else {
            false
        };

        let invalid_clamp_rejected = if let Some(bad_grid) = req.invalid_clamp_grid {
            self.app
                .add_plate_clamp_headless(
                    setup_idx,
                    f_idx,
                    FixturePlateClamp::default_at("", "Invalid Slot Clamp", bad_grid, 0.0, 6.0),
                    false,
                )
                .map_err(StepError::Execution)?;
            let issues = extract_plate_slot_issues(self.app.project(), setup_idx, f_idx);
            let val = self.app.validate_active_project_headless(None, None);
            let rejected = issues
                .iter()
                .any(|i| i.kind == FixturePlateSlotIssueKind::ClampOnNonThreadedHole)
                && val.error_count() > 0;
            let _ = self.app.undo_headless();
            rejected
        } else {
            false
        };

        for pin in &req.pins {
            self.app
                .add_plate_pin_headless(setup_idx, f_idx, pin.clone(), req.snap_to_nearest_valid)
                .map_err(StepError::Execution)?;
        }
        for clamp in &req.clamps {
            self.app
                .add_plate_clamp_headless(
                    setup_idx,
                    f_idx,
                    clamp.clone(),
                    req.snap_to_nearest_valid,
                )
                .map_err(StepError::Execution)?;
        }

        let validation_report = self.app.validate_active_project_headless(None, None);
        *project = self.app.project().clone();
        build_fixture_plate_summary(
            project,
            setup_idx,
            f_idx,
            invalid_pin_rejected,
            invalid_clamp_rejected,
            validation_report,
        )
    }

    fn set_probed_pin_wcs(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        _model_bytes: Option<(&str, &[u8])>,
        anchor_to_pin: Option<(&str, &str, PinWcsZDatum)>,
        emit_probe_datum_macro: bool,
    ) -> Result<DriverProbedPinDatum, StepError> {
        self.install_scene_for_driver(project, cad_doc, 1, &ToolpathCache::new(16), setup_idx);
        if let Some((fixture_id, pin_id, z_datum)) = anchor_to_pin {
            self.app
                .set_probed_pin_wcs_headless(
                    setup_idx,
                    fixture_id,
                    pin_id,
                    z_datum,
                    emit_probe_datum_macro,
                )
                .map_err(StepError::Execution)?;
        } else {
            self.app
                .set_emit_probe_datum_macro_headless(setup_idx, emit_probe_datum_macro)
                .map_err(StepError::Execution)?;
        }
        let resolved = self
            .app
            .resolve_active_setup_headless()
            .map_err(|e| StepError::Execution(format!("GUI resolve setup #{setup_idx}: {e}")))?;
        *project = self.app.project().clone();
        let datum = resolved.probed_pin_datum.clone().ok_or_else(|| {
            StepError::Assertion("GUI resolved setup missing probed_pin_datum summary".to_string())
        })?;
        Ok(DriverProbedPinDatum {
            resolved_setup: resolved,
            datum,
            emit_probe_datum_macro: project.setups[setup_idx].emit_probe_datum_macro,
        })
    }

    fn run_fixture_plate_flip_wizard(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        _model_bytes: Option<(&str, &[u8])>,
        config: &FixturePlateWorkflowConfig,
    ) -> Result<DriverPlateFlipOutcome, StepError> {
        self.install_scene_for_driver(project, cad_doc, 1, &ToolpathCache::new(16), setup_idx);
        let report = self
            .app
            .run_fixture_plate_wizard_headless(config.clone())
            .map_err(|e| {
                StepError::Execution(format!("GUI fixture-plate flip wizard failed: {e}"))
            })?;
        *project = self.app.project().clone();

        let (pin_grid_coords, clamp_grid_coords, grid_pitch_mm) =
            extract_plate_pin_and_clamp_grids(project, report.setup1_idx);
        let (setup2_pin_grid_coords, _, _) =
            extract_plate_pin_and_clamp_grids(project, report.setup2_idx);
        let pin_spacing_mm =
            compute_flip_axis_pin_spacing_mm(&pin_grid_coords, config.flip_axis, grid_pitch_mm);

        // Compute actual world-space alignment residual between Setup 1 and Setup 2 dowel pins
        let max_flip_alignment_error_mm = compute_setup_pair_pin_alignment_error_mm(
            project,
            cad_doc,
            report.setup1_idx,
            report.setup2_idx,
        )?;

        Ok(DriverPlateFlipOutcome {
            preset: config.plate_preset,
            grid_pitch_mm,
            pin_spacing_mm,
            max_flip_alignment_error_mm,
            pin_grid_coords,
            setup2_pin_grid_coords,
            clamp_grid_coords,
            vise_prep_setup_idx: report.vise_prep_setup_idx,
            setup1_idx: report.setup1_idx,
            setup2_idx: report.setup2_idx,
            probed_pin_wcs: config.anchor_wcs_to_reference_pin,
            emit_probe_macro: config.emit_probe_datum_macro,
        })
    }

    fn exercise_derived_preset_mismatch_upgrade(
        &mut self,
        req: &super::DriverDerivedPresetMismatchRequest,
    ) -> Result<super::DriverDerivedPresetMismatchOutcome, StepError> {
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

        Ok(super::DriverDerivedPresetMismatchOutcome {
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

    fn exercise_materialize_derived_preset_persistence(
        &mut self,
        req: &super::DriverMaterializePresetRequest,
    ) -> Result<super::DriverMaterializePresetOutcome, StepError> {
        let machine = builtin_machine_definitions()
            .into_iter()
            .find(|m| m.id.eq_ignore_ascii_case(&req.machine_id))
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

        let dir = self.workspaces.alloc_dir("bdd_gui_m127_materialize")?;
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

        Ok(super::DriverMaterializePresetOutcome {
            machine_max_rpm: machine.spindle.max_rpm,
            saved_preset_id,
            reloaded_op_preset_id,
            reloaded_preset,
            match_quality_after_reload,
            summary_after_reload,
        })
    }

    fn exercise_global_tool_cross_machine_availability(
        &mut self,
        req: &super::DriverGlobalToolCatalogRequest,
    ) -> Result<super::DriverGlobalToolCatalogOutcome, StepError> {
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

        Ok(super::DriverGlobalToolCatalogOutcome {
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

    fn exercise_rotary_module_fixture(
        &mut self,
        req: &super::DriverRotaryFixtureRequest,
    ) -> Result<super::DriverRotaryFixtureOutcome, StepError> {
        use chip_cam::RotaryChuckKind;
        use chip_sim::{SimEngineKind, SimVerificationConfig};

        use super::phase34_shared::{
            build_rotary_fixture_project, count_fixture_collisions, inspect_rotary_fixture_geometry,
        };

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
        let encroaching_fixture_collisions = count_fixture_collisions(&enc_sim.diagnostics);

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
        let safe_fixture_collisions = count_fixture_collisions(&safe_sim.diagnostics);

        Ok(super::DriverRotaryFixtureOutcome {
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

    fn exercise_smw_plate_alias_and_opposing_clamps(
        &mut self,
        req: &super::DriverSmwAliasClampsRequest,
    ) -> Result<super::DriverSmwAliasClampsOutcome, StepError> {
        use chip_cam::FixturePlatePreset;
        use chip_machines::resolve_machine_definition_in;

        use super::phase34_shared::{
            build_smw_plate_flip_project, count_fixture_collisions, count_rapid_crashes,
            inspect_plate_opposing_clamps,
        };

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
        let sim_fixture_collisions: usize = sims
            .iter()
            .map(|s| count_fixture_collisions(&s.diagnostics))
            .sum();
        let sim_rapid_crashes: usize = sims
            .iter()
            .map(|s| count_rapid_crashes(&s.diagnostics))
            .sum();

        Ok(super::DriverSmwAliasClampsOutcome {
            smw_default_pattern,
            alias_resolved_id: resolved_m.id,
            alias_resolved_name: resolved_m.name,
            clamp_count,
            clamp_inward_dot,
            sim_fixture_collisions,
            sim_rapid_crashes,
        })
    }

    fn exercise_per_setup_model_pose_carryover_and_undo(
        &mut self,
        req: &super::DriverPerSetupModelPoseRequest,
    ) -> Result<super::DriverPerSetupModelPoseOutcome, StepError> {
        use super::phase34_shared::{build_two_setup_model_pose_project, compute_per_setup_poses};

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

        Ok(super::DriverPerSetupModelPoseOutcome {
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

    fn exercise_oriented_stock_volumetric_sim_and_roundtrip(
        &mut self,
        req: &super::DriverOrientedStockRequest,
    ) -> Result<super::DriverOrientedStockOutcome, StepError> {
        use chip_sim::{SimEngineKind, SimVerificationConfig};

        use super::phase34_shared::build_oriented_stock_project;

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

        Ok(super::DriverOrientedStockOutcome {
            requires_volumetric_sim,
            sim_stock_kind: sim_res.stock_kind,
            facing_and_roughing_generated,
            removed_volume_mm3: sim_res.removed_volume_mm3,
            critical_error_count: sim_res.critical_error_count,
            reloaded_stock_transform,
        })
    }

    fn exercise_mcp_project_build_workflow(
        &mut self,
        req: &super::DriverMcpWorkflowRequest,
    ) -> Result<super::DriverMcpWorkflowOutcome, StepError> {
        let dir = self.workspaces.alloc_dir("gui_p36_mcp_wf")?;
        let cfg_dir = dir.join("cfg");
        let out_dir = dir.join("gcode_out");
        let proj_path = dir.join("gui_mcp_plate.chip.toml");
        std::fs::create_dir_all(&cfg_dir)
            .map_err(|e| StepError::Execution(format!("create cfg_dir: {e}")))?;

        // 1. Standalone read-only default guard check
        let (readonly_allowed_reads, readonly_blocked_writes, readonly_guided_allow_write) =
            super::phase36_shared::check_standalone_readonly_gate(Some(cfg_dir))?;

        // 2. Drive full CAM authoring -> validate -> non-blocking generate -> non-blocking simulate -> build_gcode
        //    through the live embedded GUI MCP HTTP server!
        let mut app = ChipCutterApp::new_headless(&self.ctx);
        let addr = app
            .start_embedded_mcp_server(&self.ctx, chip_mcp::HttpServerConfig::loopback(0))
            .map_err(|e| StepError::Execution(format!("start GUI MCP server: {e}")))?;
        let host = format!("127.0.0.1:{}", addr.port());

        let call_gui_tool = |app: &mut ChipCutterApp,
                             ctx: &egui::Context,
                             id: i64,
                             name: &str,
                             arguments: serde_json::Value|
         -> Result<serde_json::Value, StepError> {
            let h = host.clone();
            let tool_name = name.to_string();
            let (is_err, payload) =
                super::phase36_shared::run_with_gui_mcp_pump(app, ctx, move || {
                    super::phase36_shared::http_call_tool(addr, &h, None, id, &tool_name, arguments)
                })?;
            if is_err {
                return Err(StepError::Execution(format!(
                    "GUI MCP tool '{name}' failed: {payload}"
                )));
            }
            Ok(payload)
        };

        let mut id = 1i64;
        for (tool, args) in super::phase36_shared::build_workflow_tool_calls(req, &proj_path) {
            let _ = call_gui_tool(&mut app, &self.ctx, id, tool, args)?;
            id += 1;
        }
        let val_payload = call_gui_tool(
            &mut app,
            &self.ctx,
            id,
            "validate",
            serde_json::json!({ "generate": true, "physics": true, "strict_physics": true }),
        )?;
        id += 1;
        let _ = call_gui_tool(&mut app, &self.ctx, id, "generate", serde_json::json!({}))?;
        id += 1;
        let sim_payload = call_gui_tool(
            &mut app,
            &self.ctx,
            id,
            "simulate",
            serde_json::json!({ "engine": "heightmap", "backend": "cpu" }),
        )?;
        id += 1;
        let _ = call_gui_tool(
            &mut app,
            &self.ctx,
            id,
            "build_gcode",
            serde_json::json!({ "output_dir": out_dir.display().to_string() }),
        )?;

        app.stop_embedded_mcp_server();

        super::phase36_shared::assemble_workflow_outcome(
            readonly_allowed_reads,
            readonly_blocked_writes,
            readonly_guided_allow_write,
            &val_payload,
            &sim_payload,
            &out_dir,
        )
    }

    fn exercise_mcp_security_and_undo(
        &mut self,
        req: &super::DriverMcpSecurityUndoRequest,
    ) -> Result<super::DriverMcpSecurityUndoOutcome, StepError> {
        let mut app = ChipCutterApp::new_headless(&self.ctx);

        let no_tok_err = app.start_embedded_mcp_server(
            &self.ctx,
            chip_mcp::HttpServerConfig {
                host: "0.0.0.0".to_string(),
                port: 0,
                auth_token: None,
                ..chip_mcp::HttpServerConfig::default()
            },
        );
        let unauthenticated_network_bind_refused = no_tok_err.is_err();

        let bound = app
            .start_embedded_mcp_server(
                &self.ctx,
                chip_mcp::HttpServerConfig {
                    host: "0.0.0.0".to_string(),
                    port: 0,
                    auth_token: Some(req.bearer_token.clone()),
                    ..chip_mcp::HttpServerConfig::default()
                },
            )
            .map_err(|e| {
                StepError::Execution(format!("start authenticated 0.0.0.0 GUI MCP: {e}"))
            })?;
        let connect_addr = std::net::SocketAddr::from(([127, 0, 0, 1], bound.port()));
        let host = format!("127.0.0.1:{}", bound.port());
        let prior_project = app.project().clone();
        let edit_req = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": "op_add",
                "arguments": { "strategy": "contour_2d", "name": req.authorized_op_name }
            }
        });

        let (missing_token_status, _) =
            super::phase36_shared::run_with_gui_mcp_pump(&mut app, &self.ctx, {
                let h = host.clone();
                let p = edit_req.clone();
                move || super::phase36_shared::post_mcp_json(connect_addr, &h, None, &p)
            })?;
        let (wrong_token_status, _) =
            super::phase36_shared::run_with_gui_mcp_pump(&mut app, &self.ctx, {
                let h = host.clone();
                let p = edit_req.clone();
                move || {
                    super::phase36_shared::post_mcp_json(connect_addr, &h, Some("wrong-token"), &p)
                }
            })?;
        let (cross_origin_status, _, _) =
            super::phase36_shared::run_with_gui_mcp_pump(&mut app, &self.ctx, {
                let h = host.clone();
                let tok = req.bearer_token.clone();
                let body = edit_req.to_string();
                move || {
                    let auth = format!("Bearer {tok}");
                    super::phase36_shared::send_http_raw(
                        connect_addr,
                        "POST",
                        "/mcp",
                        &h,
                        &[
                            ("Content-Type", "application/json"),
                            ("Origin", "https://attacker.example"),
                            ("Authorization", auth.as_str()),
                        ],
                        &body,
                    )
                }
            })?;

        let project_untouched_after_rejections = app.project() == &prior_project;

        let (ok_status, ok_body) =
            super::phase36_shared::run_with_gui_mcp_pump(&mut app, &self.ctx, {
                let h = host.clone();
                let tok = req.bearer_token.clone();
                let p = edit_req.clone();
                move || super::phase36_shared::post_mcp_json(connect_addr, &h, Some(&tok), &p)
            })?;
        let authorized_edit_applied = ok_status == 200
            && ok_body["result"]["isError"] != serde_json::Value::Bool(true)
            && app.project().setups[0].operations.len()
                == prior_project.setups[0].operations.len() + 1;

        let undo_req = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": { "name": "gui_undo_redo", "arguments": { "action": "undo" } }
        });
        let (undo_status, _) =
            super::phase36_shared::run_with_gui_mcp_pump(&mut app, &self.ctx, {
                let h = host;
                let tok = req.bearer_token.clone();
                move || {
                    super::phase36_shared::post_mcp_json(connect_addr, &h, Some(&tok), &undo_req)
                }
            })?;
        let undo_restored_prior_state = undo_status == 200 && app.project() == &prior_project;

        app.stop_embedded_mcp_server();

        Ok(super::DriverMcpSecurityUndoOutcome {
            unauthenticated_network_bind_refused,
            missing_token_status,
            wrong_token_status,
            cross_origin_status,
            project_untouched_after_rejections,
            authorized_edit_applied,
            undo_restored_prior_state,
        })
    }

    fn exercise_gui_mcp_viewport_inspection(
        &mut self,
        req: &super::DriverGuiMcpViewportRequest,
    ) -> Result<super::DriverGuiMcpViewportOutcome, StepError> {
        let mut app = ChipCutterApp::new_headless(&self.ctx);
        super::phase36_shared::run_gui_mcp_viewport_inspection_on_app(&mut app, &self.ctx, req)
    }
}

fn compute_flip_axis_pin_spacing_mm(
    coords: &[chip_cam::GridCoord],
    flip_axis: chip_project::FlipAxis,
    pitch_mm: f64,
) -> f64 {
    if coords.len() < 2 {
        return 0.0;
    }
    let vals = coords.iter().map(|c| match flip_axis {
        chip_project::FlipAxis::XAxis => c.col,
        chip_project::FlipAxis::YAxis => c.row,
    });
    let min_v = vals.clone().min().unwrap_or(0);
    let max_v = vals.max().unwrap_or(0);
    ((max_v - min_v) as f64) * pitch_mm
}

fn compute_setup_pair_pin_alignment_error_mm(
    project: &ProjectDocument,
    cad_doc: &CadDocument,
    setup1_idx: usize,
    setup2_idx: usize,
) -> Result<f64, StepError> {
    let s1 = &project.setups[setup1_idx];
    let s2 = &project.setups[setup2_idx];
    let r1 = s1
        .resolve_with_sketches(cad_doc, &project.sketches, project.display_units)
        .map_err(|e| StepError::Execution(format!("resolve setup1 for alignment check: {e}")))?;
    let r2 = s2
        .resolve_with_sketches(cad_doc, &project.sketches, project.display_units)
        .map_err(|e| StepError::Execution(format!("resolve setup2 for alignment check: {e}")))?;

    let plate_pins_world = |setup: &chip_cam::Setup,
                            resolved: &ResolvedSetup|
     -> Vec<chip_math::DVec3> {
        let mut pts = Vec::new();
        for f in &setup.fixtures {
            if let FixtureKind::FixturePlate {
                hole_pattern,
                grid_pitch,
                origin_xy_wcs,
                pins,
                ..
            } = &f.kind
            {
                let origin = DVec2::new(
                    origin_xy_wcs[0].value_mm + resolved.fixture_plate_wcs_shift_xy_mm.x,
                    origin_xy_wcs[1].value_mm + resolved.fixture_plate_wcs_shift_xy_mm.y,
                );
                for pin in pins {
                    let xy =
                        grid_coord_to_xy_mm(origin, grid_pitch.value_mm, *hole_pattern, pin.grid);
                    pts.push(
                        resolved
                            .frame
                            .local_to_world_point(chip_math::DVec3::new(xy.x, xy.y, 0.0)),
                    );
                }
            }
        }
        pts
    };

    let w1 = plate_pins_world(s1, &r1);
    let w2 = plate_pins_world(s2, &r2);
    if w1.is_empty() || w1.len() != w2.len() {
        return Err(StepError::Assertion(format!(
            "pin count mismatch between Setup 1 ({}) and Setup 2 ({})",
            w1.len(),
            w2.len()
        )));
    }
    let mut max_err = 0.0_f64;
    for p1 in &w1 {
        // Compare XY projection in Setup 1's WCS frame against nearest Setup 2 pin world point
        let p1_l = r1.frame.world_to_local_point(*p1);
        let best = w2
            .iter()
            .map(|p2| {
                let p2_l = r1.frame.world_to_local_point(*p2);
                ((p1_l.x - p2_l.x).powi(2) + (p1_l.y - p2_l.y).powi(2)).sqrt()
            })
            .fold(f64::INFINITY, f64::min);
        max_err = max_err.max(best);
    }
    Ok(max_err)
}
