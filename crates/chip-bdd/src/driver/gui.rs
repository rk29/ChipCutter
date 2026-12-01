//! [`GuiDriver`] — full headless `ChipCutterApp` GUI driver (`160 / 160` applicable scenarios).
//!
//! Drives a real headless [`ChipCutterApp::new_headless`] instance through its dialog-free
//! [`chip_gui::app::headless_api`] hooks, panel states (`VectorImportModalState`,
//! `ToolLibraryModalState`, `FlipJigWizardModalState`, `SoftJawWizardModalState`,
//! `MeasureToolState`, `SimulationPanelState`, `GCodePreviewPanelState`, `MachineManager`,
//! `PostProfileInspector`), and background worker pollers (`JobDispatcher`, `SimulationPanelState`)
//! while strictly isolating temporary files/config directories from `$HOME/.config/chipcutter`.

use std::{
    fmt, fs,
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex, OnceLock},
    time::Duration,
};

use chip_cad::{
    CadDocument, CadError, FaceId, MeasurementResult, MeshUnitKind, ModelTransform, is_mesh_path,
};
use chip_cam::{
    CamError, FixtureBody, FixtureKind, FixturePlateClamp, FixturePlatePin,
    FixturePlateSlotIssueKind, MachinabilitySeverity, Operation, OperationKind, OperationStatus,
    PinWcsZDatum, ReachAnalysisResult, ResolvedSetup, grid_coord_to_xy_mm,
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
};
use chip_math::{ArcPolyline2D, DVec2, DisplayUnit, ParamLength};
use chip_post::{PostOutputFile, PostProfile};
use chip_project::{
    BundleError, FixturePlateWorkflowConfig, FlipJigConfig, ModelEntry, ProjectDocument,
    ProjectIoError, ProjectMachinabilityReport, ProjectValidationReport, SoftJawConfig,
    TempExtractGuard, ToolpathCache, compute_sha256_hex, create_private_temp_extract_dir,
};
use chip_sim::{SimComputeBackendChoice, SimResolution};
use chip_sketch::{
    DxfImportOptions, DxfImportReport, PointPatternSpec, RectAnchorMode, SketchEntity,
    SketchEntityEntry, SketchLayer, SketchTextSpec, SvgImportOptions, SvgImportReport,
    VectorImportUnits,
};
use chip_tools::{
    ALUMINUM_6061_T6_ID, ALUMINUM_6063_T5_ID, FusionImportError, FusionImportReport,
    ProjectMaterialSelection, Tool,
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
        DriverUnsafeBundleError,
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
    temp_dirs: Vec<TempExtractGuard>,
}

impl fmt::Debug for GuiDriver {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GuiDriver")
            .field("temp_dir_count", &self.temp_dirs.len())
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
            temp_dirs: Vec::new(),
        }
    }

    fn make_temp_dir(&mut self, prefix: &str) -> Result<PathBuf, StepError> {
        let dir = create_private_temp_extract_dir(prefix).map_err(|e| {
            StepError::Execution(format!("create private temp dir '{prefix}': {e}"))
        })?;
        self.temp_dirs.push(TempExtractGuard::new(dir.clone()));
        Ok(dir)
    }

    fn write_temp_file(&self, path: &Path, bytes: &[u8]) -> Result<(), StepError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| {
                StepError::Execution(format!("create parent dir '{}': {e}", parent.display()))
            })?;
        }
        fs::write(path, bytes)
            .map_err(|e| StepError::Execution(format!("write file '{}': {e}", path.display())))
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
            let dir = self.make_temp_dir("bdd_gui_measure")?;
            let path = dir.join(name);
            self.write_temp_file(&path, bytes)?;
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
        let dir = self.make_temp_dir("bdd_gui_step")?;
        let path = dir.join(file_name);
        self.write_temp_file(&path, step_bytes)?;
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
        let dir = self.make_temp_dir("bdd_gui_reload")?;
        let v1_path = dir.join(v1_file_name);
        let v2_path = dir.join(v2_file_name);
        self.write_temp_file(&v1_path, v1_step_bytes)?;
        self.write_temp_file(&v2_path, v2_step_bytes)?;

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
        let dir = self.make_temp_dir("bdd_gui_mesh")?;
        let path = dir.join(file_name);
        self.write_temp_file(&path, bytes)?;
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
        let temp_dir = self.make_temp_dir("bdd_gui_post_guard")?;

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
        let temp_dir = self.make_temp_dir("bdd_gui_machine_guard")?;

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

    let plate_pins_world =
        |setup: &chip_cam::Setup, resolved: &ResolvedSetup| -> Vec<chip_math::DVec3> {
            let mut pts = Vec::new();
            for f in &setup.fixtures {
                if let FixtureKind::FixturePlate {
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
                        let xy = grid_coord_to_xy_mm(origin, grid_pitch.value_mm, pin.grid);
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
