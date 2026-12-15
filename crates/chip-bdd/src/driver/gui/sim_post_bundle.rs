//! Validation, project open, volumetric simulation, post-processing, and `.chipz` bundle
//! roundtrip headless GUI actions.

use std::path::Path;

use chip_cad::CadDocument;
use chip_cli::CliRunOutput;
use chip_gui::app::headless_api::HeadlessSimOptions;
use chip_machines::MachineDefinition;
use chip_post::PostOutputFile;
use chip_project::{
    BundleError, ProjectDocument, ProjectIoError, ProjectValidationReport, ToolpathCache,
};
use chip_sim::{SimComputeBackendChoice, SimResolution};

use crate::{
    driver::{
        DriverBundleErrorKind, DriverBundleRoundtripOutcome, DriverKind, DriverPostRequest,
        DriverProjectOpenOutcome, DriverRayProbeResult, DriverSimResult, DriverSimSetupRequest,
        DriverSmoothPreviewSummary, DriverUnsafeBundleError,
        gui::{GuiDriver, GuiWorkerPermit, HEADLESS_GUI_TIMEOUT},
        in_process::{
            encode_sim_stock_mesh_stl, in_process_count_non_flat_quads, in_process_probe_ray,
            in_process_verify_tabs,
        },
        not_applicable,
    },
    registry::StepError,
};

impl GuiDriver {
    pub(super) fn validate_project_impl(
        &mut self,
        project: &ProjectDocument,
        project_dir: Option<&Path>,
        cad_doc: Option<&CadDocument>,
        _model_bytes: Option<(&str, &[u8])>,
        machine_override: Option<&MachineDefinition>,
    ) -> Result<ProjectValidationReport, StepError> {
        if crate::driver::project_uses_multimodel_composition(project)
            && let Some(dir) = project_dir
            && let Ok(part_cads) = chip_project::load_project_part_cads(project, Some(dir))
        {
            self.app.install_headless_multimodel_scene(
                project.clone(),
                part_cads,
                1,
                ToolpathCache::new(16),
                0,
            );
            self.app.set_project_dir_headless(Some(dir));
        } else if let Some(doc) = cad_doc {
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

    pub(super) fn open_project_file_impl(
        &mut self,
        path: &Path,
    ) -> Result<DriverProjectOpenOutcome, StepError> {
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

    pub(super) fn simulate_setup_impl(
        &mut self,
        req: DriverSimSetupRequest<'_>,
    ) -> Result<DriverSimResult, StepError> {
        self.install_scene_or_multimodel_for_driver(
            req.project,
            req.cad_doc,
            req.cad_revision,
            req.cache,
            req.setup_idx,
            req.extra_model_files,
        )?;

        let opts = HeadlessSimOptions {
            engine: req.engine,
            resolution: req.resolution,
            backend_choice: req.backend_choice,
            verify_config: req.verify_config,
            initial_stock_from_part: req.initial_stock_from_part,
            tolerance_mm: req.tolerance_mm,
            cl_override: req.cl_override,
            auto_generate_if_needed: true,
        };
        let _permit = GuiWorkerPermit::acquire();
        let mut sim = self
            .app
            .simulate_setup_with_options_headless(
                &self.ctx,
                req.setup_idx,
                &opts,
                HEADLESS_GUI_TIMEOUT,
            )
            .map_err(|e| StepError::Execution(format!("GUI simulate_setup failed: {e}")))?;

        if req.surface_finish {
            let material = self.app.project().effective_workpiece_material();
            sim.surface_finish_report =
                Some(sim.evaluate_surface_finish(&sim.final_stock, &material, None));
        }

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

        let exported_stock_stl_bytes = if req.export_stock_stl {
            let mesh = self
                .app
                .extract_preview_stock_mesh_headless(req.smooth_preview)
                .map_err(|e| StepError::Execution(format!("GUI stock STL export mesh: {e}")))?;
            Some(encode_sim_stock_mesh_stl("gui_sim_stock", &mesh))
        } else {
            None
        };

        let mut out = DriverSimResult::from_in_process(sim);
        out.smooth_preview = smooth_preview;
        out.ray_probes = ray_probes;
        out.tab_verification = tab_verification;
        out.exported_stock_stl_bytes = exported_stock_stl_bytes;
        Ok(out)
    }

    pub(super) fn simulate_all_setups_impl(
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

    pub(super) fn post_project_setup_impl(
        &mut self,
        req: DriverPostRequest<'_>,
    ) -> Result<Result<Vec<PostOutputFile>, String>, StepError> {
        self.install_scene_or_multimodel_for_driver(
            req.project,
            req.cad_doc,
            req.cad_revision,
            req.cache,
            req.setup_idx,
            req.extra_model_files,
        )?;
        Ok(self
            .app
            .post_setup_headless(req.setup_idx, Some(req.post_profile), req.program_stem)
            .map_err(|e| e.to_string()))
    }

    pub(super) fn run_cli_build_on_disk_impl(
        &mut self,
        _project_path: &Path,
        _output_dir: &Path,
    ) -> Result<CliRunOutput, StepError> {
        Err(not_applicable(DriverKind::Gui, "run_cli_build_on_disk"))
    }

    pub(super) fn pack_and_unpack_bundle_impl(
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

    pub(super) fn attempt_unpack_bundle_impl(
        &mut self,
        archive_path: &Path,
        extract_dir: &Path,
    ) -> Result<Result<(), DriverUnsafeBundleError>, StepError> {
        match self.app.open_chipz_headless(archive_path, extract_dir) {
            Ok(_) => Ok(Ok(())),
            Err(err) => Ok(Err(DriverUnsafeBundleError {
                is_unsafe_path: matches!(err, BundleError::UnsafeEntryPath { .. }),
                kind: DriverBundleErrorKind::from_bundle_error(&err),
                message: err.to_string(),
            })),
        }
    }

    pub(super) fn run_standalone_backplot_impl(
        &mut self,
        req: &crate::driver::DriverBackplotRequest<'_>,
    ) -> Result<crate::driver::BackplotRunObservation, StepError> {
        let tmp = crate::driver::backplot_shared::ScopedBackplotTempDir::new("gui")?;
        let nc_path = tmp.0.join(format!("{}.nc", req.label.replace(' ', "_")));
        std::fs::write(&nc_path, req.gcode_text)
            .map_err(|e| StepError::Execution(format!("write temp G-code: {e}")))?;

        let ctx = egui::Context::default();
        let mut app = chip_gui::app::ChipCutterApp::new_headless(&ctx);
        let initial_name = app.project().project_name.clone();
        let initial_dirty = app.is_project_dirty();

        app.backplot_mut().engine = req.engine;
        app.backplot_mut().backend_choice = req.backend_choice;
        app.backplot_mut().resolution = req.resolution;
        if let Some(lib) = req.tool_library {
            *app.global_tools_mut() = lib.clone();
        }
        app.open_gcode_backplot_file(&nc_path, &ctx)
            .map_err(StepError::Execution)?;

        let has_explicit_stock =
            !matches!(req.stock, chip_project::BackplotStockSpec::AutoFit { .. });
        if !req.tool_overrides.is_empty()
            || req.target_stl_bytes.is_some()
            || has_explicit_stock
            || req.machine_id.is_some()
        {
            app.backplot_mut().stock_spec = req.stock;
            app.backplot_mut().selected_machine_id = req.machine_id.map(str::to_string);
            app.backplot_mut().tool_overrides = req.tool_overrides.clone();
            if let Some(bytes) = req.target_stl_bytes {
                let stl_p = tmp.0.join("ref_target.stl");
                std::fs::write(&stl_p, bytes)
                    .map_err(|e| StepError::Execution(format!("write temp STL: {e}")))?;
                app.load_backplot_target_cad_file(&stl_p)
                    .map_err(StepError::Execution)?;
            }
            app.trigger_backplot_reverify(&ctx);
        }

        if !app.wait_for_backplot_idle(&ctx, std::time::Duration::from_secs(30)) {
            return Err(StepError::Execution(
                "GUI backplot worker timed out".to_string(),
            ));
        }
        if app.workspace_mode() != chip_gui::app::WorkspaceMode::GCodeBackplot {
            return Err(StepError::Assertion(
                "GUI must be in WorkspaceMode::GCodeBackplot".to_string(),
            ));
        }
        if app.project().project_name != initial_name || app.is_project_dirty() != initial_dirty {
            return Err(StepError::Assertion(
                "GUI backplot mode must never mutate or dirty the active CAM project".to_string(),
            ));
        }
        let rep = app.backplot().last_report.as_ref().ok_or_else(|| {
            StepError::Execution("GUI backplot produced no BackplotReport".to_string())
        })?;
        Ok(crate::driver::backplot_shared::observe_backplot_report(
            req.label, rep,
        ))
    }

    pub(super) fn attempt_open_invalid_gcode_file_impl(
        &mut self,
        path: &Path,
    ) -> Result<Option<String>, StepError> {
        let ctx = egui::Context::default();
        let mut app = chip_gui::app::ChipCutterApp::new_headless(&ctx);
        match app.open_gcode_backplot_file(path, &ctx) {
            Err(err) => Ok(Some(err)),
            Ok(()) => {
                if !app.wait_for_backplot_idle(&ctx, std::time::Duration::from_secs(30)) {
                    return Err(StepError::Execution(
                        "GUI invalid backplot worker timed out".to_string(),
                    ));
                }
                Ok(app.backplot().last_error.clone())
            }
        }
    }
}
