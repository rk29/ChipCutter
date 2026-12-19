//! Validation, project open, volumetric simulation, post-processing, CLI build, and `.chipz`
//! bundle roundtrip in-process actions plus shared stock-mesh / ray-probe / tab-verification
//! helpers.

use std::path::Path;

use chip_cad::CadDocument;
use chip_cam::resolve_setup_fixtures_parametric;
use chip_cli::CliRunOutput;
use chip_machines::MachineDefinition;
use chip_math::{Aabb3, DVec2, DVec3};
use chip_post::PostOutputFile;
use chip_project::{
    AllSetupsSimRequest, BundleError, ProjectDocument, ProjectIoError, ProjectValidationReport,
    SetupPostRequest, SetupSimRequest, ToolpathCache, collect_ready_setup_operations,
    export_chipz_bundle, generate_project_blocking, load_project_part_cads,
    post_process_project_setup, resolve_setup_kinematics, simulate_all_setups,
    simulate_project_setup, simulate_project_setup_with_parts, unpack_chipz_bundle,
    validate_project, validate_project_with_machine, validate_project_with_machine_and_parts,
    validate_project_with_parts,
};
use chip_sim::{
    Axis3, HeightfieldStock, SetupSimulationInput, SetupSimulationResult, SimComputeBackendChoice,
    SimEngineKind, SimMeshOptions, SimOperationInput, SimResolution, SimStockColorMode,
    SimStockMesh, SimulatedStock, TriDexelStock, chip_stock::tridexel::spans_contain_coord,
    extract_tridexel_target_from_cad, run_setup_simulation, stock_shape_spec_from_cam,
};

use crate::{
    driver::{
        DriverBundleErrorKind, DriverBundleRoundtripOutcome, DriverPostRequest,
        DriverProjectOpenOutcome, DriverRayProbeResult, DriverRaySpan, DriverSimResult,
        DriverSimSetupRequest, DriverSmoothPreviewSummary, DriverTabCheck, DriverTabVerification,
        DriverUnsafeBundleError, in_process::InProcessDriver,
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
        let mut sim = if let Some(cl_ops) = req.cl_override {
            let setup = req
                .project
                .setups
                .get(req.setup_idx)
                .ok_or_else(|| StepError::MissingState(format!("setup #{}", req.setup_idx)))?;
            let resolved = setup
                .resolve_with_sketches(
                    req.cad_doc,
                    &req.project.sketches,
                    req.project.display_units,
                )
                .map_err(|e| StepError::Execution(format!("resolve setup for cl sim: {e}")))?;
            let resolved_fixtures = if setup.fixtures.iter().any(|f| f.enabled) {
                resolve_setup_fixtures_parametric(setup, &resolved, req.project.display_units)
                    .map_err(|e| StepError::Execution(format!("resolve fixtures: {e}")))?
            } else {
                Vec::new()
            };
            let mut sim_ops = Vec::with_capacity(cl_ops.len());
            for (op_id, tp) in cl_ops {
                let op = setup
                    .operations
                    .iter()
                    .find(|o| &o.id == op_id)
                    .ok_or_else(|| StepError::MissingState(format!("op '{op_id}'")))?;
                let tid = op
                    .tool_id
                    .as_ref()
                    .ok_or_else(|| StepError::MissingState(format!("op '{op_id}' tool_id")))?;
                let tool = req
                    .project
                    .tool(tid)
                    .ok_or_else(|| StepError::MissingState(format!("tool '{}'", tid.0)))?;
                sim_ops.push(SimOperationInput::from_operation(op, tool, tp));
            }
            let material = req.project.effective_workpiece_material();
            let mut input = SetupSimulationInput::new(req.cad_doc, &resolved, &sim_ops);
            input.target_bodies = &setup.target_bodies;
            input.fixtures = &resolved_fixtures;
            input.resolution = req.resolution;
            input.engine = req.engine;
            input.backend_choice = req.backend_choice;
            input.verify_config = req.verify_config;
            input.kinematics = resolve_setup_kinematics(req.project, req.setup_idx, None);
            input.evaluate_surface_finish = req.surface_finish;
            input.workpiece_material = Some(&material);
            run_setup_simulation(&input)
                .map_err(|e| StepError::Execution(format!("cl override sim failed: {e}")))?
        } else if req.initial_stock_from_part {
            let setup = req
                .project
                .setups
                .get(req.setup_idx)
                .ok_or_else(|| StepError::MissingState(format!("setup #{}", req.setup_idx)))?;
            let resolved = setup
                .resolve_with_sketches(
                    req.cad_doc,
                    &req.project.sketches,
                    req.project.display_units,
                )
                .map_err(|e| StepError::Execution(format!("resolve setup for part sim: {e}")))?;
            let template = TriDexelStock::from_stock_spec(
                &stock_shape_spec_from_cam(&resolved.stock),
                req.resolution,
            )
            .map_err(|e| StepError::Execution(format!("build TriDexel template: {e}")))?;
            let init_stock = extract_tridexel_target_from_cad(
                req.cad_doc,
                &resolved,
                &setup.target_bodies,
                &template,
            )
            .ok_or_else(|| {
                StepError::Execution("extract machined part stock failed".to_string())
            })?;
            let ready = collect_ready_setup_operations(
                req.project,
                req.setup_idx,
                req.cache,
                req.cad_revision,
            );
            let sim_ops: Vec<SimOperationInput<'_>> = ready
                .iter()
                .map(|item| {
                    SimOperationInput::from_operation(item.op, item.tool, item.toolpath.as_ref())
                })
                .collect();
            let resolved_fixtures = if setup.fixtures.iter().any(|f| f.enabled) {
                resolve_setup_fixtures_parametric(setup, &resolved, req.project.display_units)
                    .map_err(|e| StepError::Execution(format!("resolve fixtures: {e}")))?
            } else {
                Vec::new()
            };
            let material = req.project.effective_workpiece_material();
            let mut input = SetupSimulationInput::new(req.cad_doc, &resolved, &sim_ops);
            input.target_bodies = &setup.target_bodies;
            input.fixtures = &resolved_fixtures;
            input.resolution = req.resolution;
            input.engine = SimEngineKind::TriDexel;
            input.backend_choice = req.backend_choice;
            input.verify_config = req.verify_config;
            input.kinematics = resolve_setup_kinematics(req.project, req.setup_idx, None);
            input.initial_stock = Some(&init_stock);
            input.evaluate_surface_finish = req.surface_finish;
            input.workpiece_material = Some(&material);
            run_setup_simulation(&input)
                .map_err(|e| StepError::Execution(format!("machined-part sim failed: {e}")))?
        } else {
            let mut sim_req = SetupSimRequest::new(
                req.project,
                req.setup_idx,
                req.cad_doc,
                req.cad_revision,
                req.cache,
            );
            sim_req.resolution = req.resolution;
            sim_req.engine = req.engine;
            sim_req.backend_choice = req.backend_choice;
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
                req.project,
                req.setup_idx,
                req.cache,
                req.cad_revision,
                &sim,
            ))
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
        let batch = generate_project_blocking(project, cad_doc, cache, cad_revision);
        if !batch.is_ok() {
            return Err(StepError::Execution(format!(
                "toolpath generation errors before multi-setup sim: {:?}",
                batch.errors
            )));
        }

        let sims = simulate_all_setups(&AllSetupsSimRequest {
            project,
            cad_doc,
            cad_revision,
            cache,
            project_dir: None,
            resolution: SimResolution::Standard,
            engine: SimEngineKind::TriDexel,
            backend_choice: SimComputeBackendChoice::Cpu,
            verify_config: Default::default(),
            evaluate_surface_finish: false,
            cancel: None,
            progress: None,
        })
        .map_err(|e| StepError::Execution(format!("simulate_all_setups failed: {e}")))?;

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

fn in_process_ray_spans_from_axis(
    origin: DVec3,
    dir: DVec3,
    axis: Axis3,
    raw_spans: &[(f64, f64)],
) -> Vec<DriverRaySpan> {
    let o_w = axis.get(origin);
    let d_w = axis.get(dir);
    if d_w.abs() <= 1e-12 {
        return Vec::new();
    }
    let mut intervals: Vec<(f64, f64)> = Vec::with_capacity(raw_spans.len());
    for &(lo, hi) in raw_spans {
        let mut t0 = (lo - o_w) / d_w;
        let mut t1 = (hi - o_w) / d_w;
        if t0 > t1 {
            std::mem::swap(&mut t0, &mut t1);
        }
        if t1 < 0.0 {
            continue;
        }
        let t_enter = t0.max(0.0);
        if t1 > t_enter + 1e-9 {
            intervals.push((t_enter, t1));
        }
    }
    intervals.sort_by(|a, b| a.0.total_cmp(&b.0));
    intervals
        .into_iter()
        .map(|(t_enter, t_exit)| {
            let pe = origin + dir * t_enter;
            let px = origin + dir * t_exit;
            DriverRaySpan {
                t_enter,
                t_exit,
                length_mm: t_exit - t_enter,
                entry_wcs: [pe.x, pe.y, pe.z],
                exit_wcs: [px.x, px.y, px.z],
            }
        })
        .collect()
}

pub(crate) fn in_process_probe_ray(
    stock: &SimulatedStock,
    origin: DVec3,
    dir: DVec3,
) -> DriverRayProbeResult {
    let spans = match stock {
        SimulatedStock::TriDexel(td) => {
            let aligned_axis = if dir.y.abs() <= 1e-6 && dir.z.abs() <= 1e-6 {
                Some(Axis3::X)
            } else if dir.x.abs() <= 1e-6 && dir.z.abs() <= 1e-6 {
                Some(Axis3::Y)
            } else if dir.x.abs() <= 1e-6 && dir.y.abs() <= 1e-6 {
                Some(Axis3::Z)
            } else {
                None
            };
            if let Some(axis) = aligned_axis {
                let u_ax = axis.u_axis();
                let v_ax = axis.v_axis();
                let iu = ((u_ax.get(origin) - u_ax.get(td.origin_wcs)) / td.pitch(u_ax)).floor()
                    as isize;
                let iv = ((v_ax.get(origin) - v_ax.get(td.origin_wcs)) / td.pitch(v_ax)).floor()
                    as isize;
                if iu >= 0
                    && iv >= 0
                    && (iu as usize) < td.dim(u_ax)
                    && (iv as usize) < td.dim(v_ax)
                {
                    let raw: Vec<(f64, f64)> = td
                        .plane(axis)
                        .ray_spans(iu as usize, iv as usize)
                        .iter()
                        .map(|s| (s.min_mm, s.max_mm))
                        .collect();
                    in_process_ray_spans_from_axis(origin, dir, axis, &raw)
                } else {
                    Vec::new()
                }
            } else {
                // Majority-vote fallback along oblique rays
                let aabb = td.aabb_wcs();
                if let Some((t0, t1)) = ray_aabb_interval(origin, dir, aabb) {
                    let step = (td.mean_pitch_mm() * 0.25).max(0.02);
                    let n = (((t1 - t0) / step).ceil() as usize).clamp(1, 200_000);
                    let dt = (t1 - t0) / (n as f64);
                    let mut out = Vec::new();
                    let mut inside = false;
                    let mut s0 = t0;
                    for k in 0..=n {
                        let t = t0 + (k as f64) * dt;
                        let p = origin + dir * (t + 0.5 * dt);
                        let solid = k < n && {
                            let mut votes = 0u8;
                            for ax in Axis3::ALL {
                                let ua = ax.u_axis();
                                let va = ax.v_axis();
                                let iu = ((ua.get(p) - ua.get(td.origin_wcs)) / td.pitch(ua))
                                    .floor() as isize;
                                let iv = ((va.get(p) - va.get(td.origin_wcs)) / td.pitch(va))
                                    .floor() as isize;
                                if iu >= 0
                                    && iv >= 0
                                    && (iu as usize) < td.dim(ua)
                                    && (iv as usize) < td.dim(va)
                                    && spans_contain_coord(
                                        &td.plane(ax).ray_spans(iu as usize, iv as usize),
                                        ax.get(p),
                                    )
                                {
                                    votes += 1;
                                }
                            }
                            votes >= 2
                        };
                        if solid && !inside {
                            s0 = t;
                            inside = true;
                        } else if !solid && inside {
                            if t > s0 + 1e-9 {
                                let pe = origin + dir * s0;
                                let px = origin + dir * t;
                                out.push(DriverRaySpan {
                                    t_enter: s0,
                                    t_exit: t,
                                    length_mm: t - s0,
                                    entry_wcs: [pe.x, pe.y, pe.z],
                                    exit_wcs: [px.x, px.y, px.z],
                                });
                            }
                            inside = false;
                        }
                    }
                    out
                } else {
                    Vec::new()
                }
            }
        }
        SimulatedStock::Heightfield(hf) => in_process_probe_hf(hf, origin, dir),
        SimulatedStock::Cylindrical(_) => Vec::new(),
    };
    DriverRayProbeResult {
        origin_wcs: [origin.x, origin.y, origin.z],
        dir_wcs: [dir.x, dir.y, dir.z],
        hit: !spans.is_empty(),
        span_count: spans.len(),
        spans,
    }
}

fn in_process_probe_hf(hf: &HeightfieldStock, origin: DVec3, dir: DVec3) -> Vec<DriverRaySpan> {
    if dir.x.abs() <= 1e-6 && dir.y.abs() <= 1e-6 {
        let Some(top_z) = hf.sample_stock_z(origin.x, origin.y) else {
            return Vec::new();
        };
        if top_z <= hf.min_bottom_z_mm + 1e-9 {
            return Vec::new();
        }
        return in_process_ray_spans_from_axis(
            origin,
            dir,
            Axis3::Z,
            &[(hf.min_bottom_z_mm, top_z)],
        );
    }
    Vec::new()
}

fn ray_aabb_interval(origin: DVec3, dir: DVec3, aabb: Aabb3) -> Option<(f64, f64)> {
    let mut tmin = 0.0_f64;
    let mut tmax = f64::INFINITY;
    for axis in 0..3 {
        let (o, d, bmin, bmax) = match axis {
            0 => (origin.x, dir.x, aabb.min.x, aabb.max.x),
            1 => (origin.y, dir.y, aabb.min.y, aabb.max.y),
            _ => (origin.z, dir.z, aabb.min.z, aabb.max.z),
        };
        if d.abs() <= 1e-12 {
            if o < bmin || o > bmax {
                return None;
            }
        } else {
            let mut t1 = (bmin - o) / d;
            let mut t2 = (bmax - o) / d;
            if t1 > t2 {
                std::mem::swap(&mut t1, &mut t2);
            }
            tmin = tmin.max(t1);
            tmax = tmax.min(t2);
            if tmin > tmax {
                return None;
            }
        }
    }
    (tmax >= tmin && tmax >= 0.0).then_some((tmin, tmax))
}

pub(crate) fn in_process_verify_tabs(
    proj_doc: &ProjectDocument,
    setup_idx: usize,
    cache: &ToolpathCache,
    cad_revision: u64,
    sim: &SetupSimulationResult,
) -> DriverTabVerification {
    let ready = collect_ready_setup_operations(proj_doc, setup_idx, cache, cad_revision);
    let mut checks = Vec::new();
    let mut intact_tabs = 0usize;
    let mut failed_tabs = 0usize;
    for item in ready {
        if item.toolpath.tab_markers_wcs.is_empty() {
            continue;
        }
        let tool_r = 0.5 * item.tool.geometry.cutting_diameter_mm().max(1e-6);
        for (tab_idx, tab) in item.toolpath.tab_markers_wcs.iter().enumerate() {
            let part_bottom_z = tab.center_wcs.z;
            let min_bridge_z = part_bottom_z + (tab.height_mm * 0.45).max(0.35);
            let center_xy = DVec2::new(tab.center_wcs.x, tab.center_wcs.y);
            let tan = tab.tangent_xy.normalize_or_zero();
            let shift = tan * (tab.width_mm + tool_r + 2.0);
            let (kerf_pt, away_z) = if tab.is_shared_bridge {
                let away_pos_z = sim
                    .final_stock
                    .sample_stock_z(center_xy.x + shift.x, center_xy.y + shift.y)
                    .unwrap_or(part_bottom_z);
                let away_neg_z = sim
                    .final_stock
                    .sample_stock_z(center_xy.x - shift.x, center_xy.y - shift.y)
                    .unwrap_or(part_bottom_z);
                (center_xy, away_pos_z.min(away_neg_z))
            } else {
                let n_left = DVec2::new(-tan.y, tan.x);
                let n_right = -n_left;
                let kerf_left = center_xy + n_left * tool_r;
                let kerf_right = center_xy + n_right * tool_r;
                let away_left_z = sim
                    .final_stock
                    .sample_stock_z(kerf_left.x + shift.x, kerf_left.y + shift.y)
                    .unwrap_or(part_bottom_z);
                let away_right_z = sim
                    .final_stock
                    .sample_stock_z(kerf_right.x + shift.x, kerf_right.y + shift.y)
                    .unwrap_or(part_bottom_z);
                if away_left_z <= away_right_z {
                    (kerf_left, away_left_z)
                } else {
                    (kerf_right, away_right_z)
                }
            };
            let bridge_z = sim
                .final_stock
                .sample_stock_z(kerf_pt.x, kerf_pt.y)
                .unwrap_or(part_bottom_z);
            let (intact, detail) = if bridge_z < min_bridge_z {
                (
                    false,
                    Some(format!(
                        "kerf Z={bridge_z:.3} < min_bridge_z={min_bridge_z:.3}"
                    )),
                )
            } else if bridge_z <= away_z + 0.35 {
                (
                    false,
                    Some(format!(
                        "bridge Z={bridge_z:.3} not raised above adjacent kerf Z={away_z:.3}"
                    )),
                )
            } else {
                (true, None)
            };
            if intact {
                intact_tabs += 1;
            } else {
                failed_tabs += 1;
            }
            checks.push(DriverTabCheck {
                op_id: item.op.id.clone(),
                op_name: item.op.name.clone(),
                tab_index: tab_idx,
                expected_min_bridge_z_wcs: min_bridge_z,
                actual_bridge_z_wcs: bridge_z,
                adjacent_kerf_z_wcs: away_z,
                intact,
                detail,
            });
        }
    }
    let total_tabs = checks.len();
    DriverTabVerification {
        total_tabs,
        intact_tabs,
        failed_tabs,
        passed: failed_tabs == 0 && total_tabs > 0,
        checks,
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
