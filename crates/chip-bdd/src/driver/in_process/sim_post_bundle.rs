//! Validation, project open, volumetric simulation, post-processing, CLI build, and `.chipz`
//! bundle roundtrip in-process actions plus shared stock-mesh / ray-probe / tab-verification
//! helpers.

use std::path::Path;

use chip_cad::CadDocument;
use chip_cli::CliRunOutput;
use chip_machines::MachineDefinition;
use chip_math::DVec3;
use chip_post::PostOutputFile;
use chip_project::{
    AllSetupsSimRequest, BundleError, ProjectDocument, ProjectIoError, ProjectSession,
    ProjectValidationReport, SetupPostRequest, SetupSimRequest, export_chipz_bundle,
    load_project_part_cads, post_process_project_setup, resolve_setup_kinematics,
    simulate_all_setups, simulate_project_setup, simulate_project_setup_with_parts,
    unpack_chipz_bundle, validate_project, validate_project_with_machine,
    validate_project_with_machine_and_parts, validate_project_with_parts,
};
use chip_sim::{
    SetupSimulationResult, SimComputeBackendChoice, SimEngineKind, SimMeshOptions, SimResolution,
    SimStockColorMode, SimStockMesh,
};

use crate::{
    driver::{
        DriverAllSetupsSimRequest, DriverBundleErrorKind, DriverBundleRoundtripOutcome,
        DriverPostRequest, DriverProjectOpenOutcome, DriverSimResult, DriverSimSetupRequest,
        DriverSmoothPreviewSummary, DriverUnsafeBundleError, in_process::InProcessDriver,
    },
    registry::StepError,
};

impl InProcessDriver {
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
            && let Ok(part_cads) = load_project_part_cads(project, Some(dir))
        {
            return Ok(match machine_override {
                Some(m) => validate_project_with_machine_and_parts(
                    project,
                    Some(dir),
                    Some(&part_cads),
                    Some(m),
                ),
                None => validate_project_with_parts(project, Some(dir), Some(&part_cads)),
            });
        }
        Ok(match machine_override {
            Some(m) => validate_project_with_machine(project, project_dir, cad_doc, Some(m)),
            None => validate_project(project, project_dir, cad_doc),
        })
    }

    pub(super) fn open_project_file_impl(
        &mut self,
        path: &Path,
    ) -> Result<DriverProjectOpenOutcome, StepError> {
        match ProjectDocument::load_from_path(path) {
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
        let engine = req.engine.unwrap_or_else(|| {
            if req.initial_stock_from_part
                || chip_project::setup_requires_volumetric_sim(req.project, req.setup_idx)
            {
                SimEngineKind::TriDexel
            } else {
                SimEngineKind::Heightmap
            }
        });
        let resolution = req.resolution.unwrap_or(SimResolution::Standard);
        let backend_choice = req.backend_choice.unwrap_or(SimComputeBackendChoice::Auto);

        let mut sim = if req.cl_override.is_some() || req.initial_stock_from_part {
            let mut ov = chip_project::SetupSimOverrideRequest::new(req.setup_idx);
            ov.resolution = resolution;
            ov.engine = engine;
            ov.backend_choice = backend_choice;
            ov.verify_config = req.verify_config;
            ov.evaluate_surface_finish = req.surface_finish;
            ov.cl_override = req.cl_override;
            ov.initial_stock_from_part = req.initial_stock_from_part;
            let qctx = chip_project::QueryContext::empty()
                .with_primary_cad(req.cad_doc)
                .with_toolpath_cache(req.cache, req.cad_revision);
            chip_project::ProjectSession::new(req.project.clone())
                .simulate_setup_with_overrides(&ov, &qctx)
                .map_err(StepError::Execution)?
        } else {
            let mut sim_req = SetupSimRequest::new(
                req.project,
                req.setup_idx,
                req.cad_doc,
                req.cad_revision,
                req.cache,
            );
            sim_req.resolution = resolution;
            sim_req.engine = engine;
            sim_req.backend_choice = backend_choice;
            sim_req.verify_config = req.verify_config;
            sim_req.evaluate_surface_finish = req.surface_finish;
            sim_req.kinematics = resolve_setup_kinematics(req.project, req.setup_idx, None);

            if crate::driver::project_uses_multimodel_composition(req.project)
                && let Some(files) = req.extra_model_files
            {
                let part_cads = crate::driver::load_part_cads_from_files(req.project, files)?;
                simulate_project_setup_with_parts(&sim_req, &part_cads).map_err(|e| {
                    StepError::Execution(format!("simulate_project_setup_with_parts failed: {e}"))
                })?
            } else {
                simulate_project_setup(&sim_req).map_err(|e| {
                    StepError::Execution(format!("simulate_project_setup failed: {e}"))
                })?
            }
        };

        let tol_mm = req.tolerance_mm.unwrap_or(req.verify_config.gouge_tol_mm);
        if let Some(tol) = req.tolerance_mm
            && let Some(recomputed) = sim.compute_error_report_at_tolerance(tol)
        {
            sim.error_report = Some(recomputed);
        }

        let smooth_preview = if req.smooth_preview {
            Some(in_process_smooth_preview(&sim, tol_mm))
        } else {
            None
        };

        let exported_stock_stl_bytes = if req.export_stock_stl {
            let mesh =
                sim.extract_stock_mesh_with_options(&sim.final_stock, SimMeshOptions::default());
            Some(encode_sim_stock_mesh_stl("sim_stock", &mesh))
        } else {
            None
        };

        if let Some(setup) = req.project.setups.get(req.setup_idx) {
            self.p54_sim_results.insert(setup.id.clone(), sim.clone());
        }
        let mut out = DriverSimResult::from_in_process(sim);
        out.smooth_preview = smooth_preview;
        out.exported_stock_stl_bytes = exported_stock_stl_bytes;
        Ok(out)
    }

    pub(super) fn simulate_all_setups_impl(
        &mut self,
        req: DriverAllSetupsSimRequest<'_>,
    ) -> Result<Vec<DriverSimResult>, StepError> {
        let multi_part_cads = if crate::driver::project_uses_multimodel_composition(req.project)
            && let Some(files) = req.extra_model_files
        {
            Some(crate::driver::load_part_cads_from_files(
                req.project,
                files,
            )?)
        } else {
            None
        };

        let mut session =
            ProjectSession::new(std::mem::replace(req.project, ProjectDocument::new("")));
        let batch = if let Some(ref part_cads) = multi_part_cads {
            session.generate_blocking_with_parts(part_cads, None, req.cache, req.cad_revision)
        } else {
            session.generate_blocking(req.cad_doc, None, req.cache, req.cad_revision)
        };
        *req.project = session.into_document();
        if !batch.is_ok() {
            return Err(StepError::Execution(format!(
                "toolpath generation errors before multi-setup sim: {:?}",
                batch.errors
            )));
        }

        let needs_volumetric = req.project.setups.iter().enumerate().any(|(idx, s)| {
            s.carryover_from_setup_id.is_some()
                || chip_project::setup_requires_volumetric_sim(req.project, idx)
        });
        let engine = req.engine.unwrap_or(if needs_volumetric {
            SimEngineKind::TriDexel
        } else {
            SimEngineKind::Heightmap
        });
        let resolution = req.resolution.unwrap_or(SimResolution::Standard);
        let backend_choice = req.backend_choice.unwrap_or(SimComputeBackendChoice::Auto);

        let all_req = AllSetupsSimRequest {
            project: req.project,
            cad_doc: req.cad_doc,
            cad_revision: req.cad_revision,
            cache: req.cache,
            project_dir: None,
            resolution,
            engine,
            backend_choice,
            verify_config: req.verify_config,
            evaluate_surface_finish: false,
            cancel: None,
            progress: None,
        };
        let sims = if let Some(ref part_cads) = multi_part_cads {
            chip_project::simulate_all_setups_with_parts(&all_req, part_cads).map_err(|e| {
                StepError::Execution(format!("simulate_all_setups_with_parts failed: {e}"))
            })?
        } else {
            simulate_all_setups(&all_req)
                .map_err(|e| StepError::Execution(format!("simulate_all_setups failed: {e}")))?
        };

        for (idx, sim) in sims.iter().enumerate() {
            if let Some(setup) = req.project.setups.get(idx) {
                self.p54_sim_results.insert(setup.id.clone(), sim.clone());
            }
        }
        Ok(sims
            .into_iter()
            .map(DriverSimResult::from_in_process)
            .collect())
    }

    pub(super) fn post_project_setup_impl(
        &mut self,
        req: DriverPostRequest<'_>,
    ) -> Result<Result<Vec<PostOutputFile>, String>, StepError> {
        Ok(post_process_project_setup(&SetupPostRequest {
            project: req.project,
            setup_idx: req.setup_idx,
            cad_doc: req.cad_doc,
            cad_revision: req.cad_revision,
            cache: req.cache,
            post_profile: req.post_profile,
            project_label: &req.project.project_name,
            program_stem: req.program_stem,
        }))
    }

    pub(super) fn run_cli_build_on_disk_impl(
        &mut self,
        project_path: &Path,
        output_dir: &Path,
    ) -> Result<CliRunOutput, StepError> {
        Ok(chip_cli::run_from_args([
            "chipcutter",
            "build",
            &project_path.to_string_lossy(),
            "-o",
            &output_dir.to_string_lossy(),
        ]))
    }

    pub(super) fn pack_and_unpack_bundle_impl(
        &mut self,
        project: &ProjectDocument,
        src_dir: &Path,
        archive_path: &Path,
        extract_dir: &Path,
    ) -> Result<DriverBundleRoundtripOutcome, StepError> {
        let summary = export_chipz_bundle(project, Some(src_dir), &[], &[], archive_path)
            .map_err(|e| StepError::Execution(format!("export_chipz_bundle failed: {e}")))?;
        let unpacked = unpack_chipz_bundle(archive_path, extract_dir)
            .map_err(|e| StepError::Execution(format!("unpack_chipz_bundle failed: {e}")))?;
        Ok(DriverBundleRoundtripOutcome {
            model_count: summary.model_files.len(),
            custom_post_count: summary.custom_post_files.len(),
            custom_machine_count: summary.custom_machine_files.len(),
            unpacked_project: unpacked.project,
            extract_dir: unpacked.extract_dir,
        })
    }

    pub(super) fn attempt_unpack_bundle_impl(
        &mut self,
        archive_path: &Path,
        extract_dir: &Path,
    ) -> Result<Result<(), DriverUnsafeBundleError>, StepError> {
        match unpack_chipz_bundle(archive_path, extract_dir) {
            Ok(_) => Ok(Ok(())),
            Err(err) => Ok(Err(DriverUnsafeBundleError {
                is_unsafe_path: matches!(err, BundleError::UnsafeEntryPath { .. }),
                kind: DriverBundleErrorKind::from_bundle_error(&err),
                message: err.to_string(),
            })),
        }
    }
}

pub(crate) fn encode_sim_stock_mesh_stl(label: &str, mesh: &SimStockMesh) -> Vec<u8> {
    let mut tris = Vec::with_capacity(mesh.indices.len() / 3);
    for tri in mesh.indices.as_chunks::<3>().0 {
        let (Some(a), Some(b), Some(c)) = (
            mesh.vertices.get(tri[0] as usize),
            mesh.vertices.get(tri[1] as usize),
            mesh.vertices.get(tri[2] as usize),
        ) else {
            continue;
        };
        tris.push([
            DVec3::new(
                f64::from(a.pos_mm[0]),
                f64::from(a.pos_mm[1]),
                f64::from(a.pos_mm[2]),
            ),
            DVec3::new(
                f64::from(b.pos_mm[0]),
                f64::from(b.pos_mm[1]),
                f64::from(b.pos_mm[2]),
            ),
            DVec3::new(
                f64::from(c.pos_mm[0]),
                f64::from(c.pos_mm[1]),
                f64::from(c.pos_mm[2]),
            ),
        ]);
    }
    chip_cad::encode_binary_stl(label, &tris)
}

pub(crate) fn in_process_count_non_flat_quads(mesh: &SimStockMesh) -> usize {
    if mesh.vertices.len() < 4 || !mesh.vertices.len().is_multiple_of(4) {
        return 0;
    }
    let mut non_flat = 0usize;
    for vs in mesh.vertices.as_chunks::<4>().0 {
        let mut max_angle_deg = 0.0_f64;
        for (a, va) in vs.iter().enumerate() {
            let na = DVec3::new(
                f64::from(va.normal[0]),
                f64::from(va.normal[1]),
                f64::from(va.normal[2]),
            );
            for vb in &vs[(a + 1)..] {
                let nb = DVec3::new(
                    f64::from(vb.normal[0]),
                    f64::from(vb.normal[1]),
                    f64::from(vb.normal[2]),
                );
                let ang = na.cross(nb).length().atan2(na.dot(nb)).to_degrees();
                if ang > max_angle_deg {
                    max_angle_deg = ang;
                }
            }
        }
        if max_angle_deg > 0.1 {
            non_flat += 1;
        }
    }
    non_flat
}

fn in_process_smooth_preview(
    sim: &SetupSimulationResult,
    tol_mm: f64,
) -> DriverSmoothPreviewSummary {
    let volume_before_mm3 = sim.final_stock.compute_volume_mm3();
    let err_before = sim.compute_error_report_at_tolerance(tol_mm);
    let raw_mesh = sim.extract_stock_mesh_with_options(
        &sim.final_stock,
        SimMeshOptions::new(SimStockColorMode::ByOperation, false),
    );
    let smooth_mesh = sim.extract_stock_mesh_with_options(
        &sim.final_stock,
        SimMeshOptions::new(SimStockColorMode::ByOperation, true),
    );
    let volume_after_mm3 = sim.final_stock.compute_volume_mm3();
    let volume_delta_mm3 = (volume_after_mm3 - volume_before_mm3).abs();
    let err_after = sim.compute_error_report_at_tolerance(tol_mm);
    let error_identical = err_before == err_after;
    DriverSmoothPreviewSummary {
        raw_vertex_count: raw_mesh.vertices.len(),
        raw_triangle_count: raw_mesh.indices.len() / 3,
        raw_non_flat_quad_count: in_process_count_non_flat_quads(&raw_mesh),
        smoothed_vertex_count: smooth_mesh.vertices.len(),
        smoothed_triangle_count: smooth_mesh.indices.len() / 3,
        smoothed_non_flat_quad_count: in_process_count_non_flat_quads(&smooth_mesh),
        volume_before_mm3,
        volume_after_mm3,
        volume_delta_mm3,
        metrology_invariant: volume_delta_mm3 <= 1e-9 && error_identical,
    }
}

impl InProcessDriver {
    pub(super) fn run_standalone_backplot_impl(
        &mut self,
        req: &crate::driver::DriverBackplotRequest<'_>,
    ) -> Result<crate::driver::BackplotRunObservation, StepError> {
        let mut bp_req = chip_project::BackplotRequest::new(req.gcode_text.to_string());
        bp_req.source_name = Some(req.label.to_string());
        bp_req.tool_overrides = req.tool_overrides.clone();
        bp_req.tool_library = req.tool_library.cloned();
        bp_req.stock = req.stock;
        if let Some(mid) = req.machine_id {
            let machine = chip_machines::resolve_machine_definition(mid, None).map_err(|e| {
                StepError::Execution(format!("resolve backplot machine '{mid}': {e}"))
            })?;
            bp_req.machine = Some(machine);
        }
        bp_req.engine = req.engine;
        bp_req.backend_choice = req.backend_choice;
        bp_req.resolution = req.resolution;
        if let Some(bytes) = req.target_stl_bytes {
            let doc = chip_cad::load_model_bytes_cad_doc("ref_target.stl", bytes, None)
                .map_err(|e| StepError::Execution(format!("load ref STL: {e}")))?;
            bp_req.target_cad = Some(std::sync::Arc::new(doc));
        }
        let rep = chip_project::run_gcode_backplot(&bp_req)
            .map_err(|e| StepError::Execution(format!("in-process backplot failed: {e}")))?;
        Ok(crate::driver::backplot_shared::observe_backplot_report(
            req.label, &rep,
        ))
    }

    pub(super) fn attempt_open_invalid_gcode_file_impl(
        &mut self,
        path: &Path,
    ) -> Result<Option<String>, StepError> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| StepError::Execution(format!("read invalid gcode: {e}")))?;
        let req = chip_project::BackplotRequest::new(text);
        match chip_project::run_gcode_backplot(&req) {
            Ok(_) => Ok(None),
            Err(err) => Ok(Some(err.to_string())),
        }
    }
}
