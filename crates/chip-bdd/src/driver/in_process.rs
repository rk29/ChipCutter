//! [`InProcessDriver`] — direct Rust crate API driver covering all 161 behavioral scenarios.

use std::path::Path;

use chip_cad::{
    CadDocument, CadError, CadKernel, FaceId, MeasurementResult, MeshUnitKind, ModelTransform,
    MonstertruckKernel, TopologyGraph, load_model_bytes_cad_doc, load_model_entry_cad_doc,
    load_model_entry_cad_doc_transformed, measure_pair, measure_single,
    snap_brep_face_to_measure_target,
};
use chip_cam::{
    CamError, FixtureBody, FixtureKind, FixturePlateClamp, FixturePlatePin, FixturePlateSlotIssue,
    FixturePlateSlotIssueKind, GeometrySelectionItem, GridCoord, MachinabilityCheckKind,
    MachinabilityFix, MachinabilitySeverity, Operation, OperationKind, OperationStatus,
    PinWcsZDatum, ReachAnalysisResult, ResolvedSetup, WcsOriginMode, analyze_machinability_reach,
    apply_machinability_fix, extract_selection_features_with_sketches,
    resolve_setup_fixtures_parametric, validate_fixture_plate_slots,
};
use chip_cli::CliRunOutput;
use chip_gui::{app::ChipCutterApp, panels::project_properties::ProjectPropertiesActions};
use chip_machines::{
    CARVERA_MACHINE_ID, MachineDefinition, MachineStorageError, build_global_tool_catalog,
    builtin_carvera_machine, builtin_global_tool_ids, builtin_machine_definitions,
    clone_machine_definition, delete_user_machine_in, load_available_machines_in,
    save_user_machine_in,
};
use chip_math::{
    Aabb3, ArcPolyline2D, DEFAULT_TESS_CHORD_TOL_MM, DVec2, DVec3, DisplayUnit, ParamLength,
    RigidFrame3,
};
use chip_post::{
    PostOutputFile, PostProfile, clone_post_profile, delete_user_post_profile_in,
    load_available_post_profiles_in, save_user_post_profile_in,
};
use chip_project::{
    AllSetupsSimRequest, BundleError, FixturePlateWorkflowConfig, FlipJigConfig, ModelEntry,
    ProjectDocument, ProjectIoError, ProjectMachinabilityReport, ProjectValidationReport,
    SetupPostRequest, SetupSimRequest, SoftJawConfig, TempExtractGuard, ToolpathCache, UndoHistory,
    add_fixture_plate_in_setup, add_plate_clamp, add_plate_dowel_pin,
    analyze_project_machinability, apply_fixture_plate_workflow_plan, build_fixture_plate_workflow,
    build_soft_jaw_plan, build_two_sided_flip_jig, collect_ready_setup_operations,
    compute_sha256_hex, create_private_temp_extract_dir, export_chipz_bundle,
    generate_project_blocking, mark_ops_dirty_with_rest, post_process_project_setup,
    rebind_project_to_reloaded_cad, resolve_setup_kinematics, simulate_all_setups,
    simulate_project_setup, unpack_chipz_bundle, validate_project, validate_project_with_machine,
};
use chip_sim::{
    Axis3, HeightfieldStock, SetupSimulationInput, SetupSimulationResult, SimComputeBackendChoice,
    SimEngineKind, SimMeshOptions, SimOperationInput, SimResolution, SimStockColorMode,
    SimStockMesh, SimulatedStock, TriDexelStock, chip_stock::tridexel::spans_contain_coord,
    extract_tridexel_target_from_cad, run_setup_simulation, stock_shape_spec_from_cam,
};
use chip_sketch::{
    DxfImportOptions, DxfImportReport, PointPatternSpec, RectAnchorMode, SketchEntity,
    SketchEntityEntry, SketchLayer, SketchTextSpec, SvgImportOptions, SvgImportReport,
    VectorImportUnits, import_dxf_bytes, import_svg_bytes,
};
use chip_tools::{
    ALUMINUM_6061_T6_ID, ALUMINUM_6063_T5_ID, AUTO_MATERIAL_PRESET_ID, CoolantMode, CutterGeometry,
    CuttingPreset, FusionImportError, FusionImportReport, ProjectMaterialSelection,
    SpindleDirection, SurfaceSpeedPresetSpec, Tool, ToolId, ToolLibrary,
    compute_adaptive_thinning_feed, compute_radial_chip_thinning, derive_preset_for_material,
    evaluate_preset_match, import_fusion_library_bytes, load_user_global_tool_library_from,
    match_best_preset_for_material, resolve_workpiece_material, save_user_global_tool_library_to,
};

use crate::{
    driver::{
        BddDriver, DriverAdvisorFixOutcome, DriverBundleRoundtripOutcome, DriverFeedsCalcRequest,
        DriverFeedsCalcResult, DriverFixturePlateRequest, DriverFixturePlateSummary,
        DriverFlipJigOutcome, DriverGenerateOutcome, DriverGenerateRequest, DriverKind,
        DriverMachineGuardOutcome, DriverMaterialWorkflowOutcome, DriverParametricSketchSpec,
        DriverPlateFlipOutcome, DriverPostGuardOutcome, DriverPostRequest, DriverProbedPinDatum,
        DriverProjectOpenOutcome, DriverRayProbeResult, DriverRaySpan, DriverReloadOutcome,
        DriverSimResult, DriverSimSetupRequest, DriverSmoothPreviewSummary, DriverSoftJawOutcome,
        DriverTabCheck, DriverTabVerification, DriverUnsafeBundleError,
    },
    registry::StepError,
};

/// Direct in-process Rust library driver (default BDD execution driver).
#[derive(Debug, Default)]
pub struct InProcessDriver;

impl BddDriver for InProcessDriver {
    fn kind(&self) -> DriverKind {
        DriverKind::InProcess
    }

    fn require_gui(&mut self, _action: &str) -> Result<(), StepError> {
        Ok(())
    }

    fn require_in_process_only(&mut self, _action: &str) -> Result<(), StepError> {
        Ok(())
    }

    fn import_step(
        &mut self,
        file_name: &str,
        step_bytes: &[u8],
    ) -> Result<CadDocument, StepError> {
        MonstertruckKernel
            .load_step_bytes(file_name, step_bytes, DEFAULT_TESS_CHORD_TOL_MM)
            .map_err(|e| StepError::Execution(format!("STEP import failed: {e}")))
    }

    fn attempt_import_step_file(
        &mut self,
        path: &Path,
    ) -> Result<Result<CadDocument, CadError>, StepError> {
        Ok(load_model_entry_cad_doc(path, None))
    }

    fn reload_step(
        &mut self,
        project: &mut ProjectDocument,
        _v1_file_name: &str,
        _v1_step_bytes: &[u8],
        v2_file_name: &str,
        v2_step_bytes: &[u8],
        _expect_needs_repick: bool,
    ) -> Result<DriverReloadOutcome, StepError> {
        let doc_v2 = MonstertruckKernel
            .load_step_bytes(v2_file_name, v2_step_bytes, DEFAULT_TESS_CHORD_TOL_MM)
            .map_err(|e| StepError::Execution(format!("load Rev 2 STEP '{v2_file_name}': {e}")))?;
        let topo_v2 = TopologyGraph::build(&doc_v2);
        let sha_v2 = compute_sha256_hex(v2_step_bytes);
        let report = rebind_project_to_reloaded_cad(
            project,
            0,
            &doc_v2,
            &topo_v2,
            &sha_v2,
            Some(v2_file_name.to_string()),
        );
        Ok(DriverReloadOutcome {
            cad_doc: doc_v2,
            report,
        })
    }

    fn import_mesh(
        &mut self,
        file_name: &str,
        bytes: &[u8],
        unit_override: Option<MeshUnitKind>,
    ) -> Result<Result<CadDocument, CadError>, StepError> {
        Ok(load_model_bytes_cad_doc(file_name, bytes, unit_override))
    }

    fn transform_model(
        &mut self,
        model_path: &Path,
        xf: &ModelTransform,
    ) -> Result<Result<CadDocument, CadError>, StepError> {
        Ok(load_model_entry_cad_doc_transformed(model_path, None, xf))
    }

    fn import_dxf(
        &mut self,
        dxf_bytes: &[u8],
        units: VectorImportUnits,
        join_tol_mm: f64,
    ) -> Result<Result<DxfImportReport, String>, StepError> {
        Ok(import_dxf_bytes(
            dxf_bytes,
            &DxfImportOptions {
                sketch_id: "sk_dxf_1".to_string(),
                sketch_name: "Imported DXF".to_string(),
                setup_id: "setup_1".to_string(),
                units,
                join_tolerance_mm: join_tol_mm,
                ..DxfImportOptions::default()
            },
        )
        .map_err(|e| e.to_string()))
    }

    fn import_svg(
        &mut self,
        svg_bytes: &[u8],
        dpi: f64,
    ) -> Result<Result<SvgImportReport, String>, StepError> {
        Ok(import_svg_bytes(
            svg_bytes,
            &SvgImportOptions {
                sketch_id: "sk_svg_1".to_string(),
                sketch_name: "Imported SVG".to_string(),
                setup_id: "setup_1".to_string(),
                svg_dpi: dpi,
                ..SvgImportOptions::default()
            },
        )
        .map_err(|e| e.to_string()))
    }

    fn add_workholding_fixtures(
        &mut self,
        project: &mut ProjectDocument,
        cad_doc: &CadDocument,
        _part_step_bytes: Option<(&str, &[u8])>,
        clamp_xy: DVec2,
        fixture_model_id: &str,
    ) -> Result<ProjectValidationReport, StepError> {
        let fix_sha = compute_sha256_hex(b"fixture_tombstone_geometry_placeholder");
        project.models.push(ModelEntry::new_fixture(
            fixture_model_id,
            "tombstone_fixture.step",
            &fix_sha,
        ));

        let setup = &mut project.setups[0];
        setup
            .fixtures
            .push(FixtureBody::default_vise("fix_vise", "Shop Vise"));
        setup.fixtures.push(FixtureBody::default_toe_clamp(
            "fix_clamp",
            "Outer Toe Clamp",
            clamp_xy,
            0.0,
        ));
        setup.fixtures.push(FixtureBody::default_spoilboard(
            "fix_spoilboard",
            "Sacrificial Spoilboard",
        ));
        setup.fixtures.push(FixtureBody::default_imported_model(
            "fix_imported",
            "Imported Tombstone",
            fixture_model_id,
        ));

        Ok(validate_project(project, None, Some(cad_doc)))
    }

    fn run_flip_jig_wizard(
        &mut self,
        project: &ProjectDocument,
        cad_doc: &CadDocument,
        _part_step_bytes: Option<(&str, &[u8])>,
        config: &FlipJigConfig,
    ) -> Result<DriverFlipJigOutcome, StepError> {
        let plan = build_two_sided_flip_jig(
            cad_doc,
            &project.setups[0],
            &project.sketches,
            project.display_units,
            config,
        )
        .map_err(|e| StepError::Execution(format!("build_two_sided_flip_jig failed: {e}")))?;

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
        let plan = build_soft_jaw_plan(
            cad_doc,
            &project.setups[0],
            &project.sketches,
            project.display_units,
            config,
        )
        .map_err(|e| StepError::Execution(format!("build_soft_jaw_plan failed: {e}")))?;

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
        Ok(match machine_override {
            Some(m) => validate_project_with_machine(project, project_dir, cad_doc, Some(m)),
            None => validate_project(project, project_dir, cad_doc),
        })
    }

    fn analyze_machinability(
        &mut self,
        project: &ProjectDocument,
        machine: &MachineDefinition,
        cad_doc: Option<&CadDocument>,
    ) -> Result<ProjectMachinabilityReport, StepError> {
        Ok(analyze_project_machinability(project, machine, cad_doc))
    }

    fn open_project_file(&mut self, path: &Path) -> Result<DriverProjectOpenOutcome, StepError> {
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

    fn simulate_setup(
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
            let mut input = SetupSimulationInput::new(req.cad_doc, &resolved, &sim_ops);
            input.target_bodies = &setup.target_bodies;
            input.fixtures = &resolved_fixtures;
            input.resolution = req.resolution;
            input.engine = req.engine;
            input.backend_choice = SimComputeBackendChoice::Cpu;
            input.verify_config = req.verify_config;
            input.kinematics = resolve_setup_kinematics(req.project, req.setup_idx, None);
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
            let mut input = SetupSimulationInput::new(req.cad_doc, &resolved, &sim_ops);
            input.target_bodies = &setup.target_bodies;
            input.fixtures = &resolved_fixtures;
            input.resolution = req.resolution;
            input.engine = SimEngineKind::TriDexel;
            input.backend_choice = SimComputeBackendChoice::Cpu;
            input.verify_config = req.verify_config;
            input.kinematics = resolve_setup_kinematics(req.project, req.setup_idx, None);
            input.initial_stock = Some(&init_stock);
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
            sim_req.backend_choice = SimComputeBackendChoice::Cpu;
            sim_req.verify_config = req.verify_config;
            sim_req.kinematics = resolve_setup_kinematics(req.project, req.setup_idx, None);

            simulate_project_setup(&sim_req)
                .map_err(|e| StepError::Execution(format!("simulate_project_setup failed: {e}")))?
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
            cancel: None,
            progress: None,
        })
        .map_err(|e| StepError::Execution(format!("simulate_all_setups failed: {e}")))?;

        Ok(sims
            .into_iter()
            .map(DriverSimResult::from_in_process)
            .collect())
    }

    fn post_project_setup(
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

    fn run_cli_build_on_disk(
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

    fn pack_and_unpack_bundle(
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

    fn attempt_unpack_bundle(
        &mut self,
        archive_path: &Path,
        extract_dir: &Path,
    ) -> Result<Result<(), DriverUnsafeBundleError>, StepError> {
        match unpack_chipz_bundle(archive_path, extract_dir) {
            Ok(_) => Ok(Ok(())),
            Err(err) => Ok(Err(DriverUnsafeBundleError {
                is_unsafe_path: matches!(err, BundleError::UnsafeEntryPath { .. }),
                message: err.to_string(),
            })),
        }
    }

    fn import_fusion_tools(
        &mut self,
        _file_ext: &str,
        raw_bytes: &[u8],
        lib_name: &str,
    ) -> Result<Result<FusionImportReport, FusionImportError>, StepError> {
        Ok(import_fusion_library_bytes(raw_bytes, lib_name))
    }

    fn generate_project(
        &mut self,
        req: DriverGenerateRequest<'_>,
    ) -> Result<DriverGenerateOutcome, StepError> {
        let orig_suppressed: Vec<Vec<bool>> = req
            .project
            .setups
            .iter()
            .map(|s| s.operations.iter().map(|o| o.suppressed).collect())
            .collect();
        let has_filter = req.setup_filter.is_some() || req.op_filter.is_some();
        if has_filter {
            for (s_idx, setup) in req.project.setups.iter_mut().enumerate() {
                let s_match = req.setup_filter.is_none_or(|sf| {
                    sf.eq_ignore_ascii_case(&setup.id)
                        || sf.eq_ignore_ascii_case(&setup.name)
                        || sf.parse::<usize>().is_ok_and(|i| i == s_idx)
                });
                for op in &mut setup.operations {
                    let o_match = s_match
                        && req.op_filter.is_none_or(|of| {
                            of.eq_ignore_ascii_case(&op.id) || of.eq_ignore_ascii_case(&op.name)
                        });
                    if !o_match {
                        op.suppressed = true;
                    }
                }
            }
        }

        let batch =
            generate_project_blocking(req.project, req.cad_doc, req.cache, req.cad_revision);

        if has_filter {
            for (s_idx, setup) in req.project.setups.iter_mut().enumerate() {
                for (o_idx, op) in setup.operations.iter_mut().enumerate() {
                    op.suppressed = orig_suppressed[s_idx][o_idx];
                }
            }
        }

        Ok(DriverGenerateOutcome {
            generated: batch.generated,
            errors: batch.errors,
        })
    }

    fn suppress_operation(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        op_id: &str,
        _model_bytes: Option<(&str, &[u8])>,
    ) -> Result<(), StepError> {
        let setup = project
            .setups
            .get_mut(setup_idx)
            .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx}")))?;
        let op = setup
            .operations
            .iter_mut()
            .find(|o| o.id == op_id)
            .ok_or_else(|| StepError::MissingState(format!("op '{op_id}'")))?;
        op.suppressed = true;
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
        let setup = project
            .setups
            .get_mut(setup_idx)
            .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx}")))?;
        let op_idx = setup
            .operations
            .iter()
            .position(|o| o.id == op_id)
            .ok_or_else(|| StepError::MissingState(format!("op '{op_id}'")))?;
        setup.operations[op_idx].passes.max_stepdown = ParamLength::from_mm(stepdown_mm);
        mark_ops_dirty_with_rest(setup, &[op_idx]);
        let dirty_ids = setup
            .operations
            .iter()
            .filter(|o| o.runtime_status == OperationStatus::Dirty)
            .map(|o| o.id.clone())
            .collect();
        Ok(dirty_ids)
    }

    fn measure_single_bore(
        &mut self,
        cad_doc: &CadDocument,
        _model_bytes: Option<(&str, &[u8])>,
        face_id: FaceId,
    ) -> Result<MeasurementResult, StepError> {
        let topo = TopologyGraph::build(cad_doc);
        let face = cad_doc
            .face(face_id)
            .ok_or_else(|| StepError::Execution(format!("missing face {face_id:?}")))?;
        let target = snap_brep_face_to_measure_target(
            cad_doc,
            &topo,
            &RigidFrame3::IDENTITY,
            face_id,
            face.signature.centroid_mm,
            0.0,
        )
        .ok_or_else(|| StepError::Execution("failed to snap bore face".to_string()))?;
        Ok(measure_single(&target))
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
        _model_bytes: Option<(&str, &[u8])>,
        face_a: FaceId,
        face_b: FaceId,
    ) -> Result<MeasurementResult, StepError> {
        let topo = TopologyGraph::build(cad_doc);
        let fa = cad_doc
            .face(face_a)
            .ok_or_else(|| StepError::Execution(format!("missing face {face_a:?}")))?;
        let fb = cad_doc
            .face(face_b)
            .ok_or_else(|| StepError::Execution(format!("missing face {face_b:?}")))?;
        let ta = snap_brep_face_to_measure_target(
            cad_doc,
            &topo,
            &RigidFrame3::IDENTITY,
            face_a,
            fa.signature.centroid_mm,
            0.0,
        )
        .ok_or_else(|| StepError::Execution("failed to snap face A".to_string()))?;
        let tb = snap_brep_face_to_measure_target(
            cad_doc,
            &topo,
            &RigidFrame3::IDENTITY,
            face_b,
            fb.signature.centroid_mm,
            0.0,
        )
        .ok_or_else(|| StepError::Execution("failed to snap face B".to_string()))?;
        Ok(measure_pair(&ta, &tb))
    }

    fn analyze_tool_reach(
        &mut self,
        project: &ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        _model_bytes: Option<(&str, &[u8])>,
        tool: &Tool,
    ) -> Result<ReachAnalysisResult, StepError> {
        let setup = project
            .setups
            .get(setup_idx)
            .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx}")))?;
        let resolved = setup
            .resolve_with_sketches(cad_doc, &project.sketches, project.display_units)
            .map_err(|e| StepError::Execution(format!("resolve reach setup: {e}")))?;
        Ok(analyze_machinability_reach(
            cad_doc,
            &project.sketches,
            setup,
            &resolved,
            tool,
        ))
    }

    fn apply_machinability_fixes(
        &mut self,
        project: &mut ProjectDocument,
        machine: &MachineDefinition,
        cad_doc: Option<&CadDocument>,
        _model_bytes: Option<(&str, &[u8])>,
        apply_all: bool,
    ) -> Result<DriverAdvisorFixOutcome, StepError> {
        let before = analyze_project_machinability(project, machine, cad_doc);
        let mut applied_count = 0usize;
        let mut current = before.clone();
        for _pass in 0..4 {
            let mut applied_in_pass = 0usize;
            for s_rep in &current.setups {
                let Some(setup_mut) = project.setups.iter_mut().find(|s| s.id == s_rep.setup_id)
                else {
                    continue;
                };
                for op_rep in &s_rep.operations {
                    if op_rep.suppressed {
                        continue;
                    }
                    let Some(op_mut) = setup_mut
                        .operations
                        .iter_mut()
                        .find(|o| o.id == op_rep.op_id)
                    else {
                        continue;
                    };
                    if let Some(finding) = op_rep.findings.iter().find(|f| {
                        (apply_all || f.severity == MachinabilitySeverity::Critical)
                            && f.suggested_fix.is_some()
                    }) && let Some(ref fix) = finding.suggested_fix
                        && apply_machinability_fix(op_mut, fix)
                    {
                        applied_in_pass += 1;
                        applied_count += 1;
                    }
                }
            }
            if applied_in_pass == 0 {
                break;
            }
            current = analyze_project_machinability(project, machine, cad_doc);
        }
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
        let base = CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "bdd_fs",
            name: "BDD Preset",
            material: "Aluminum 6061",
            diameter_mm: req.diameter_mm,
            flutes: req.flutes,
            surface_speed_m_min: req.vc_initial_m_min,
            chipload_mm_tooth: req.fz_initial_mm_tooth,
            default_stepdown_mm: req.diameter_mm * 0.5,
            default_stepover_mm: req.stepover_mm,
            coolant_override: None,
        });

        let mut p_vc_lock = base.clone();
        p_vc_lock.set_surface_speed_m_min(req.vc_updated_m_min, req.diameter_mm, req.flutes, true);

        let mut p_vc_unlock = base.clone();
        p_vc_unlock.set_surface_speed_m_min(
            req.vc_updated_m_min,
            req.diameter_mm,
            req.flutes,
            false,
        );

        let mut p_rpm = base.clone();
        p_rpm.set_spindle_rpm(req.rpm_updated, req.diameter_mm, req.flutes, true);

        let mut p_fz = base.clone();
        p_fz.set_chipload_mm_tooth(req.fz_updated_mm_tooth, req.flutes);

        let mut p_vf = base.clone();
        p_vf.set_cutting_feed_mm_min(req.vf_updated_mm_min, req.flutes);

        let thinning_hint = compute_radial_chip_thinning(
            req.diameter_mm,
            req.stepover_mm,
            base.chipload_mm_tooth,
            base.cutting_feed_mm_min,
        );
        let no_thinning_hint = compute_radial_chip_thinning(
            req.diameter_mm,
            req.diameter_mm * 0.55,
            base.chipload_mm_tooth,
            base.cutting_feed_mm_min,
        );
        let adaptive_feed = compute_adaptive_thinning_feed(
            req.diameter_mm,
            req.stepover_mm,
            base.cutting_feed_mm_min,
            2.5,
        );

        Ok(DriverFeedsCalcResult {
            preset_after_vc_lock: p_vc_lock,
            preset_after_vc_unlock: p_vc_unlock,
            preset_after_rpm: p_rpm,
            preset_after_fz: p_fz,
            preset_after_vf: p_vf,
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
        let mat = resolve_workpiece_material(Some(&ProjectMaterialSelection::builtin(material_id)));
        Ok(match_best_preset_for_material(tool, &mat).map(|p| p.id.clone()))
    }

    fn exercise_material_preset_workflow(
        &mut self,
        manual_rpm_override: f64,
        expected_doc_rpm: f64,
        expected_doc_feed: f64,
    ) -> Result<DriverMaterialWorkflowOutcome, StepError> {
        let ctx = egui::Context::default();
        let mut app = ChipCutterApp::new_headless(&ctx);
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
        let doc_unmatched_before = doc.count_operations_needing_preset_match();
        let doc_updated_count = doc.apply_matching_presets_for_material();
        let doc_unmatched_after = doc.count_operations_needing_preset_match();

        let doc_op0 = doc
            .setups
            .first()
            .and_then(|s| s.operations.first())
            .ok_or_else(|| StepError::Execution("doc op0 missing".to_string()))?;
        let doc_op1 = doc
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
        let temp_dir = create_private_temp_extract_dir("bdd_post_guard")
            .map_err(|e| StepError::Execution(format!("create temp dir: {e}")))?;
        let _guard = TempExtractGuard::new(temp_dir.clone());

        let save_builtin_err = save_user_post_profile_in(builtin, &temp_dir).err();
        let delete_builtin_err = delete_user_post_profile_in(&builtin.id, &temp_dir).err();
        let shadow_clone_err = clone_post_profile(builtin, &builtin.id, "Shadow Builtin").err();

        let mut cloned = clone_post_profile(builtin, custom_id, custom_name.to_string())
            .map_err(|e| StepError::Execution(format!("clone custom post failed: {e}")))?;
        cloned.coord_decimals = custom_decimals;
        save_user_post_profile_in(&cloned, &temp_dir)
            .map_err(|e| StepError::Execution(format!("save custom post failed: {e}")))?;

        let available = load_available_post_profiles_in(Some(&temp_dir), None);
        let reloaded_custom = available.into_iter().find(|p| p.id == custom_id);

        delete_user_post_profile_in(custom_id, &temp_dir)
            .map_err(|e| StepError::Execution(format!("delete custom post failed: {e}")))?;
        let after_del = load_available_post_profiles_in(Some(&temp_dir), None);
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
        let temp_dir = create_private_temp_extract_dir("bdd_machine_guard")
            .map_err(|e| StepError::Execution(format!("create machine temp dir: {e}")))?;
        let _guard = TempExtractGuard::new(temp_dir.clone());

        let save_builtin_err = match save_user_machine_in(builtin, &temp_dir) {
            Err(MachineStorageError::BuiltInReadOnly { id }) => {
                Some(format!("BuiltInReadOnly:{id}"))
            }
            Err(other) => Some(format!("Unexpected:{other}")),
            Ok(_) => None,
        };
        let delete_builtin_err = match delete_user_machine_in(&builtin.id, &temp_dir) {
            Err(MachineStorageError::BuiltInReadOnly { id }) => {
                Some(format!("BuiltInReadOnly:{id}"))
            }
            Err(other) => Some(format!("Unexpected:{other}")),
            Ok(_) => None,
        };
        let shadow_clone_err =
            match clone_machine_definition(builtin, &builtin.id, "Shadow Machine") {
                Err(MachineStorageError::BuiltInReadOnly { id }) => {
                    Some(format!("BuiltInReadOnly:{id}"))
                }
                Err(other) => Some(format!("Unexpected:{other}")),
                Ok(_) => None,
            };

        let mut cloned = clone_machine_definition(builtin, custom_id, custom_name.to_string())
            .map_err(|e| StepError::Execution(format!("clone custom machine failed: {e}")))?;
        cloned.travel_mm.x_mm = new_x_travel_mm;
        save_user_machine_in(&cloned, &temp_dir)
            .map_err(|e| StepError::Execution(format!("save custom machine failed: {e}")))?;

        let all = load_available_machines_in(Some(&temp_dir), None);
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
        let setup = project
            .setups
            .get(setup_idx)
            .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx}")))?;
        setup
            .resolve_with_sketches(cad_doc, &project.sketches, project.display_units)
            .map_err(|e| StepError::Execution(format!("resolve_setup failed: {e}")))
    }

    fn author_parametric_sketch(
        &mut self,
        project: &mut ProjectDocument,
        spec: &DriverParametricSketchSpec,
    ) -> Result<(), StepError> {
        let setup = project
            .setups
            .iter()
            .find(|s| s.id == spec.setup_id)
            .ok_or_else(|| StepError::MissingState(spec.setup_id.clone()))?;
        let empty = CadDocument::empty();
        let resolved = setup
            .resolve_immutable(&empty, DisplayUnit::Millimeter)
            .map_err(|e| StepError::Execution(format!("resolve pure-2D setup: {e}")))?;
        let eval_ctx = resolved.eval_context(DisplayUnit::Millimeter);
        let parse_len = |expr: &str| -> Result<ParamLength, StepError> {
            ParamLength::parse(expr, &eval_ctx)
                .map_err(|e| StepError::Execution(format!("parse formula '{expr}': {e}")))
        };

        let mut sketch = SketchLayer::new(&spec.sketch_id, &spec.sketch_name, &spec.setup_id);
        sketch.entities.push(SketchEntityEntry {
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
        });
        sketch.entities.push(SketchEntityEntry {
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
        });
        sketch.reevaluate(&eval_ctx);
        sketch.rebuild_regions(None);
        project.sketches.push(sketch);
        Ok(())
    }

    fn set_sketch_entity_construction(
        &mut self,
        project: &mut ProjectDocument,
        sketch_id: &str,
        entity_id: &str,
        is_construction: bool,
    ) -> Result<(), StepError> {
        let sk = project
            .sketches
            .iter_mut()
            .find(|s| s.id == sketch_id)
            .ok_or_else(|| StepError::MissingState(sketch_id.to_string()))?;
        let ent = sk
            .entities
            .iter_mut()
            .find(|e| e.id == entity_id)
            .ok_or_else(|| StepError::MissingState(entity_id.to_string()))?;
        ent.is_construction = is_construction;
        sk.rebuild_regions(None);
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
        let setup = project
            .setups
            .get(setup_idx)
            .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx}")))?;
        let resolved = setup
            .resolve_with_sketches(cad_doc, &project.sketches, project.display_units)
            .map_err(|e| StepError::Execution(format!("resolve setup for sketch extract: {e}")))?;
        let sel = GeometrySelectionItem::SketchRegion {
            sketch_id: sketch_id.to_string(),
            region_id: region_id.to_string(),
        };
        match extract_selection_features_with_sketches(
            cad_doc,
            &project.sketches,
            &resolved,
            &[sel],
        ) {
            Ok(_) => Ok(Ok(())),
            Err(err) => Ok(Err(err)),
        }
    }

    fn add_typography_sketch(
        &mut self,
        project: &mut ProjectDocument,
        sketch_id: &str,
        spec: &SketchTextSpec,
    ) -> Result<Vec<ArcPolyline2D>, StepError> {
        let sk = project
            .sketches
            .iter_mut()
            .find(|s| s.id == sketch_id)
            .ok_or_else(|| StepError::MissingState(sketch_id.to_string()))?;
        let strokes = spec.evaluate_polylines(None);
        sk.entities.push(SketchEntityEntry {
            id: format!("ent_text_{}", sk.entities.len() + 1),
            name: "Typography".to_string(),
            sub_layer: None,
            is_construction: false,
            entity: SketchEntity::Text(spec.clone()),
        });
        sk.rebuild_regions(None);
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
        let setup = project
            .setups
            .get_mut(setup_idx)
            .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx}")))?;
        for op_id in op_ids {
            if let Some(op) = setup.operations.iter_mut().find(|o| &o.id == op_id)
                && !op.avoid.shared_region_ids.iter().any(|id| id == keepout_id)
            {
                op.avoid.shared_region_ids.push(keepout_id.to_string());
            }
        }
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
        let f_idx =
            add_fixture_plate_in_setup(project, setup_idx, req.preset).ok_or_else(|| {
                StepError::Execution(format!("failed to add fixture plate to setup {setup_idx}"))
            })?;

        // Test incompatible slot rejection on an isolated scratch clone without polluting `project`
        let invalid_pin_rejected = if let Some(bad_grid) = req.invalid_pin_grid {
            let mut scratch = project.clone();
            let _ = add_plate_dowel_pin(
                &mut scratch,
                setup_idx,
                f_idx,
                FixturePlatePin::new("", "Invalid Slot Pin", bad_grid, 6.0, 6.0, false),
                false,
            );
            let issues = extract_plate_slot_issues(&scratch, setup_idx, f_idx);
            let val = validate_project(&scratch, None, Some(cad_doc));
            issues
                .iter()
                .any(|i| i.kind == FixturePlateSlotIssueKind::PinOnNonReamedHole)
                && val.error_count() > 0
        } else {
            false
        };

        let invalid_clamp_rejected = if let Some(bad_grid) = req.invalid_clamp_grid {
            let mut scratch = project.clone();
            let _ = add_plate_clamp(
                &mut scratch,
                setup_idx,
                f_idx,
                FixturePlateClamp::default_at("", "Invalid Slot Clamp", bad_grid, 0.0, 6.0),
                false,
            );
            let issues = extract_plate_slot_issues(&scratch, setup_idx, f_idx);
            let val = validate_project(&scratch, None, Some(cad_doc));
            issues
                .iter()
                .any(|i| i.kind == FixturePlateSlotIssueKind::ClampOnNonThreadedHole)
                && val.error_count() > 0
        } else {
            false
        };

        for pin in &req.pins {
            add_plate_dowel_pin(
                project,
                setup_idx,
                f_idx,
                pin.clone(),
                req.snap_to_nearest_valid,
            )
            .ok_or_else(|| {
                StepError::Execution(format!("failed to add dowel pin '{}'", pin.name))
            })?;
        }
        for clamp in &req.clamps {
            add_plate_clamp(
                project,
                setup_idx,
                f_idx,
                clamp.clone(),
                req.snap_to_nearest_valid,
            )
            .ok_or_else(|| {
                StepError::Execution(format!("failed to add plate clamp '{}'", clamp.name))
            })?;
        }

        let validation_report = validate_project(project, None, Some(cad_doc));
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
        let setup = project
            .setups
            .get_mut(setup_idx)
            .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx}")))?;
        if let Some((fixture_id, pin_id, z_datum)) = anchor_to_pin {
            setup.wcs.origin = WcsOriginMode::FixtureDatumPin {
                fixture_id: fixture_id.to_string(),
                pin_id: pin_id.to_string(),
                z_datum,
            };
            for op in &mut setup.operations {
                op.mark_dirty();
            }
        }
        setup.emit_probe_datum_macro = emit_probe_datum_macro;

        let resolved = project.setups[setup_idx]
            .resolve_with_sketches(cad_doc, &project.sketches, project.display_units)
            .map_err(|e| StepError::Execution(format!("resolve setup #{setup_idx}: {e}")))?;
        let datum = resolved.probed_pin_datum.clone().ok_or_else(|| {
            StepError::Assertion("resolved setup missing probed_pin_datum summary".to_string())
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
        let setup = project
            .setups
            .get(setup_idx)
            .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx}")))?;
        let plan = build_fixture_plate_workflow(
            cad_doc,
            setup,
            &project.sketches,
            &project.tools,
            project.display_units,
            config,
        )
        .map_err(|e| StepError::Execution(format!("build_fixture_plate_workflow failed: {e}")))?;
        let grid_pitch_mm = plan.grid_pitch_mm;
        let pin_spacing_mm = plan.pin_spacing_mm;
        let max_flip_alignment_error_mm = plan.max_flip_alignment_error_mm;
        let pin_grid_coords = plan.pin_grid_coords.clone();
        let setup2_pin_grid_coords = plan.setup2_pin_grid_coords.clone();
        let clamp_grid_coords = plan.clamp_grid_coords.clone();
        let report = apply_fixture_plate_workflow_plan(project, setup_idx, plan)
            .map_err(|e| StepError::Execution(format!("apply_fixture_plate_workflow_plan: {e}")))?;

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
        let machines = builtin_machine_definitions();
        let machine = machines
            .iter()
            .find(|m| m.id.eq_ignore_ascii_case(&req.machine_id))
            .cloned()
            .ok_or_else(|| StepError::Execution(format!("unknown machine '{}'", req.machine_id)))?;
        let init_mat = resolve_workpiece_material(Some(&ProjectMaterialSelection::builtin(
            &req.initial_material_id,
        )));
        let uncovered_mat = resolve_workpiece_material(Some(&ProjectMaterialSelection::builtin(
            &req.uncovered_material_id,
        )));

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

        let mut project = ProjectDocument::new("M127 Derived Preset Mismatch");
        project.machine_id = Some(machine.id.clone());
        project.workpiece_material =
            Some(ProjectMaterialSelection::builtin(&req.initial_material_id));
        project.ensure_tool_embedded(&cutter);

        let mut op = Operation::new("op_pocket", "Pocket 1", OperationKind::Pocket2D);
        op.tool_id = Some(cutter.id.clone());
        op.preset_id = Some(initial_preset_id.clone());
        op.feed_overrides.spindle_rpm = Some(req.manual_rpm_override);
        if let Some(setup) = project.setups.first_mut() {
            setup.operations.push(op);
        }

        // Switch project material to uncovered material without applying presets yet
        project.workpiece_material = Some(ProjectMaterialSelection::builtin(
            &req.uncovered_material_id,
        ));
        let summary_before_apply = project.preset_match_summary();
        let advisor_before = analyze_project_machinability(&project, &machine, None);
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

        // Apply matching presets with Undo history
        let mut history = UndoHistory::new(32);
        history.record_before_edit("Apply Matching Presets", None, &project);
        let updated_count = project.apply_matching_presets_for_material();

        let summary_after_apply = project.preset_match_summary();
        let advisor_after = analyze_project_machinability(&project, &machine, None);
        let advisor_mismatch_warning_after = advisor_after.setups.iter().any(|s| {
            s.operations.iter().any(|o| {
                o.findings
                    .iter()
                    .any(|f| f.kind == MachinabilityCheckKind::PresetMaterialMismatch)
            })
        });

        let op_after = project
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

        // Undo restores the prior preset cleanly
        let _ = history.undo(&mut project);
        let preset_id_after_undo = project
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
        let machines = builtin_machine_definitions();
        let machine = machines
            .iter()
            .find(|m| m.id.eq_ignore_ascii_case(&req.machine_id))
            .cloned()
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

        let mut project = ProjectDocument::new("M127 Materialize Preset");
        project.machine_id = Some(machine.id.clone());
        project.workpiece_material = Some(ProjectMaterialSelection::builtin(&req.material_id));
        project.ensure_tool_embedded(&cutter);

        let mut op = Operation::new("op_mat", "Pocket 1", OperationKind::Pocket2D);
        op.tool_id = Some(cutter.id.clone());
        op.preset_id = Some(AUTO_MATERIAL_PRESET_ID.to_string());
        if let Some(setup) = project.setups.first_mut() {
            setup.operations.push(op);
        }

        let saved_preset_id = project
            .materialize_derived_preset_for_op(0, 0, Some(machine.spindle.max_rpm))
            .ok_or_else(|| {
                StepError::Execution("materialize_derived_preset_for_op returned None".to_string())
            })?;

        let temp_dir = create_private_temp_extract_dir("bdd_inproc_materialize")
            .map_err(|e| StepError::Execution(format!("create temp dir: {e}")))?;
        let _guard = TempExtractGuard::new(temp_dir.clone());
        let proj_path = temp_dir.join("materialized.chip.toml");
        project
            .save_to_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("save materialized project: {e}")))?;
        let reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload materialized project: {e}")))?;

        let reloaded_op_preset_id = reloaded
            .setups
            .first()
            .and_then(|s| s.operations.first())
            .and_then(|o| o.preset_id.clone());
        let reloaded_tool = reloaded
            .tool(&cutter.id)
            .ok_or_else(|| StepError::Assertion("reloaded tool missing".to_string()))?;
        let reloaded_preset = reloaded_tool
            .presets
            .iter()
            .find(|p| p.id == saved_preset_id)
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
        let machines = builtin_machine_definitions();
        let source_machine = machines
            .iter()
            .find(|m| m.id.eq_ignore_ascii_case(&req.source_machine_id))
            .cloned()
            .ok_or_else(|| {
                StepError::Execution(format!(
                    "unknown source machine '{}'",
                    req.source_machine_id
                ))
            })?;
        let target_machine = machines
            .iter()
            .find(|m| m.id.eq_ignore_ascii_case(&req.target_machine_id))
            .cloned()
            .ok_or_else(|| {
                StepError::Execution(format!(
                    "unknown target machine '{}'",
                    req.target_machine_id
                ))
            })?;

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

        // Persist user global tool to a private temp config file and reload
        let temp_dir = create_private_temp_extract_dir("bdd_inproc_global_tools")
            .map_err(|e| StepError::Execution(format!("create temp dir: {e}")))?;
        let _guard = TempExtractGuard::new(temp_dir.clone());
        let tools_path = temp_dir.join("default.tools.toml");
        let user_lib = ToolLibrary {
            schema_version: ToolLibrary::CURRENT_SCHEMA_VERSION,
            name: "BDD User Global Tools".to_string(),
            tools: vec![custom_tool.clone()],
        };
        let builtin_ids = builtin_global_tool_ids();
        save_user_global_tool_library_to(&user_lib, &tools_path, &builtin_ids)
            .map_err(|e| StepError::Execution(format!("save user global tools: {e}")))?;
        let reloaded_user_lib = load_user_global_tool_library_from(&tools_path)
            .map_err(|e| StepError::Execution(format!("load user global tools: {e}")))?;

        let source_cat = build_global_tool_catalog(
            Some(&reloaded_user_lib),
            &machines,
            Some(&source_machine.id),
        );
        let source_preferred_count = source_cat.preferred_tools().len();
        let source_total_count = source_cat.library.tools.len();
        let custom_tool_present_on_source = source_cat.library.tool(&custom_tool.id).is_some();
        let custom_tool_preferred_on_source = source_cat.is_preferred(&custom_tool.id);

        // Pick a built-in tool preferred by target_machine that is NOT preferred by source_machine
        let target_cat = build_global_tool_catalog(
            Some(&reloaded_user_lib),
            &machines,
            Some(&target_machine.id),
        );
        let foreign_tool = target_cat
            .preferred_tools()
            .into_iter()
            .find(|t| {
                matches!(t.geometry, CutterGeometry::FlatEndmill { .. })
                    && !source_cat.is_preferred(&t.id)
            })
            .cloned()
            .ok_or_else(|| {
                StepError::Execution(format!(
                    "no flat endmill preferred on '{}' but not on '{}'",
                    target_machine.id, source_machine.id
                ))
            })?;
        let foreign_builtin_present_on_source = source_cat.library.tool(&foreign_tool.id).is_some();
        let foreign_builtin_preferred_on_source = source_cat.is_preferred(&foreign_tool.id);

        // Assign both the foreign built-in tool and the custom global tool on source_machine
        let mut project = ProjectDocument::new("M127 Global Tool Library");
        project.machine_id = Some(source_machine.id.clone());
        let src_foreign = source_cat
            .library
            .tool(&foreign_tool.id)
            .cloned()
            .ok_or_else(|| StepError::Assertion("foreign tool missing on source".to_string()))?;
        let src_custom = source_cat
            .library
            .tool(&custom_tool.id)
            .cloned()
            .ok_or_else(|| StepError::Assertion("custom tool missing on source".to_string()))?;
        project.ensure_tool_embedded(&src_foreign);
        project.ensure_tool_embedded(&src_custom);

        let mut op_foreign =
            Operation::new("op_foreign", "Pocket Foreign", OperationKind::Pocket2D);
        op_foreign.tool_id = Some(src_foreign.id.clone());
        let mut op_custom = Operation::new("op_custom", "Contour Custom", OperationKind::Contour2D);
        op_custom.tool_id = Some(src_custom.id.clone());
        if let Some(setup) = project.setups.first_mut() {
            setup.operations.push(op_foreign);
            setup.operations.push(op_custom);
        }
        let assigned_foreign_tool_id_on_source = project.setups[0].operations[0]
            .tool_id
            .as_ref()
            .map(|id| id.0.clone());
        let assigned_custom_tool_id_on_source = project.setups[0].operations[1]
            .tool_id
            .as_ref()
            .map(|id| id.0.clone());

        // Switch project machine to target_machine and verify priority + cross-machine availability
        project.apply_machine_defaults(&target_machine, true);
        let target_preferred_count = target_cat.preferred_tools().len();
        let foreign_builtin_preferred_on_target = target_cat.is_preferred(&foreign_tool.id);
        let custom_tool_present_on_target = target_cat.library.tool(&custom_tool.id).is_some();

        let tgt_custom = target_cat
            .library
            .tool(&custom_tool.id)
            .cloned()
            .ok_or_else(|| StepError::Assertion("custom tool missing on target".to_string()))?;
        project.ensure_tool_embedded(&tgt_custom);
        let mut op_after_switch = Operation::new(
            "op_after_switch",
            "Post-Switch Pocket",
            OperationKind::Pocket2D,
        );
        op_after_switch.tool_id = Some(tgt_custom.id.clone());
        if let Some(setup) = project.setups.first_mut() {
            setup.operations.push(op_after_switch);
        }
        let assigned_custom_tool_id_after_switch = project.setups[0]
            .operations
            .last()
            .and_then(|o| o.tool_id.as_ref())
            .map(|id| id.0.clone());

        Ok(super::DriverGlobalToolCatalogOutcome {
            source_preferred_count,
            source_total_count,
            custom_tool_present_on_source,
            custom_tool_preferred_on_source,
            foreign_builtin_tool_id: foreign_tool.id.0,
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
        use chip_project::add_rotary_module_fixture_in_setup;
        use chip_sim::SimVerificationConfig;

        use super::phase34_shared::{
            build_rotary_fixture_project, count_fixture_collisions, inspect_rotary_fixture_geometry,
        };

        let (mut enc_proj, cad_doc, _) = build_rotary_fixture_project(req, true)?;
        let f_idx = add_rotary_module_fixture_in_setup(&mut enc_proj, 0, req.preset)
            .ok_or_else(|| StepError::Execution("add rotary module fixture".to_string()))?;

        let (default_chuck_is_four_jaw, applied_chuck_kind, applied_jaw_orientation, has_tailstock) =
            if let FixtureKind::RotaryModule(rot) = &mut enc_proj.setups[0].fixtures[f_idx].kind {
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
                    "expected FixtureKind::RotaryModule".to_string(),
                ));
            };

        let (resolved_triangle_count, resolved_span_u_mm) =
            inspect_rotary_fixture_geometry(&enc_proj.setups[0], &cad_doc, enc_proj.display_units)?;

        let mut enc_cache = ToolpathCache::new(32);
        let enc_batch = generate_project_blocking(&mut enc_proj, &cad_doc, &mut enc_cache, 1);
        if !enc_batch.is_ok() {
            return Err(StepError::Execution(format!(
                "encroaching rotary op generation failed: {:?}",
                enc_batch.errors
            )));
        }
        let enc_sim = simulate_project_setup(&SetupSimRequest {
            project: &enc_proj,
            setup_idx: 0,
            cad_doc: &cad_doc,
            cad_revision: 1,
            cache: &enc_cache,
            project_dir: None,
            resolution: SimResolution::Standard,
            engine: SimEngineKind::Heightmap,
            backend_choice: SimComputeBackendChoice::Cpu,
            kinematics: resolve_setup_kinematics(&enc_proj, 0, None),
            verify_config: SimVerificationConfig::default(),
            cancel: None,
            progress: None,
        })
        .map_err(|e| StepError::Execution(format!("simulate encroaching rotary setup: {e}")))?;
        let encroaching_fixture_collisions = count_fixture_collisions(&enc_sim.diagnostics);

        let (mut safe_proj, _, _) = build_rotary_fixture_project(req, false)?;
        let safe_f_idx = add_rotary_module_fixture_in_setup(&mut safe_proj, 0, req.preset)
            .ok_or_else(|| StepError::Execution("add safe rotary module fixture".to_string()))?;
        if let FixtureKind::RotaryModule(rot) = &mut safe_proj.setups[0].fixtures[safe_f_idx].kind {
            rot.chuck_kind = req.chuck_kind;
            rot.jaw_orientation = req.jaw_orientation;
            rot.include_tailstock = req.include_tailstock;
        }
        let mut safe_cache = ToolpathCache::new(32);
        let safe_batch = generate_project_blocking(&mut safe_proj, &cad_doc, &mut safe_cache, 1);
        if !safe_batch.is_ok() {
            return Err(StepError::Execution(format!(
                "safe rotary op generation failed: {:?}",
                safe_batch.errors
            )));
        }
        let safe_sim = simulate_project_setup(&SetupSimRequest {
            project: &safe_proj,
            setup_idx: 0,
            cad_doc: &cad_doc,
            cad_revision: 1,
            cache: &safe_cache,
            project_dir: None,
            resolution: SimResolution::Standard,
            engine: SimEngineKind::Heightmap,
            backend_choice: SimComputeBackendChoice::Cpu,
            kinematics: resolve_setup_kinematics(&safe_proj, 0, None),
            verify_config: SimVerificationConfig::default(),
            cancel: None,
            progress: None,
        })
        .map_err(|e| StepError::Execution(format!("simulate safe rotary setup: {e}")))?;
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
        use chip_sim::SimVerificationConfig;

        use super::phase34_shared::{
            build_smw_plate_flip_project, count_fixture_collisions, count_rapid_crashes,
            inspect_plate_opposing_clamps,
        };

        let smw_default_pattern = FixturePlatePreset::SmwMetric20mm.default_pattern();
        let cfg_dir = create_private_temp_extract_dir("bdd_ip_makera_z1")
            .map_err(|e| StepError::Execution(format!("temp dir: {e}")))?;
        let _guard = TempExtractGuard::new(cfg_dir.clone());
        let resolved_m =
            resolve_machine_definition_in("makera-z1", Some(&cfg_dir), None).map_err(|e| {
                StepError::Assertion(format!("failed to resolve 'makera-z1' alias: {e}"))
            })?;

        let (mut project, cad_doc, _, cfg) =
            build_smw_plate_flip_project(req.part_size_xyz_mm, req.flip_axis)?;
        let plan = build_fixture_plate_workflow(
            &cad_doc,
            &project.setups[0],
            &project.sketches,
            &project.tools,
            project.display_units,
            &cfg,
        )
        .map_err(|e| StepError::Execution(format!("plan SMW plate flip: {e}")))?;
        let applied = apply_fixture_plate_workflow_plan(&mut project, 0, plan)
            .map_err(|e| StepError::Execution(format!("apply SMW plate flip: {e}")))?;
        let (clamp_count, clamp_inward_dot) =
            inspect_plate_opposing_clamps(&project.setups[applied.setup1_idx])?;

        let mut cache = ToolpathCache::new(64);
        let batch = generate_project_blocking(&mut project, &cad_doc, &mut cache, 1);
        if !batch.is_ok() {
            return Err(StepError::Execution(format!(
                "generate SMW plate flip ops: {:?}",
                batch.errors
            )));
        }
        let sims = simulate_all_setups(&AllSetupsSimRequest {
            project: &project,
            cad_doc: &cad_doc,
            cad_revision: 1,
            cache: &cache,
            project_dir: None,
            resolution: SimResolution::Standard,
            engine: SimEngineKind::TriDexel,
            backend_choice: SimComputeBackendChoice::Cpu,
            verify_config: SimVerificationConfig::default(),
            cancel: None,
            progress: None,
        })
        .map_err(|e| StepError::Execution(format!("simulate SMW plate flip setups: {e}")))?;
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
        use chip_sim::SimVerificationConfig;

        use super::phase34_shared::{build_two_setup_model_pose_project, compute_per_setup_poses};

        let (mut project, cad_doc, _) = build_two_setup_model_pose_project(req)?;
        let (pose1, pose2) = compute_per_setup_poses(req, &cad_doc)?;

        let mut history = UndoHistory::default();
        history.record_before_edit("Set Setup 1 Model Pose", None, &project);
        project.apply_setup_model_transform(0, pose1);
        let setup1_pose_before_s2 = project.setups[0].model_transform;

        history.record_before_edit("Set Setup 2 Model Pose", None, &project);
        project.apply_setup_model_transform(1, pose2);
        let setup1_pose_unchanged_after_setup2_edit =
            project.setups[0].model_transform == setup1_pose_before_s2;

        let rs1 = project.setups[0]
            .resolve_with_sketches(&cad_doc, &project.sketches, project.display_units)
            .map_err(|e| StepError::Execution(format!("resolve setup 1: {e}")))?;
        let rs2 = project.setups[1]
            .resolve_with_sketches(&cad_doc, &project.sketches, project.display_units)
            .map_err(|e| StepError::Execution(format!("resolve setup 2: {e}")))?;
        let s1_sz = rs1.model_aabb_wcs.size();
        let s2_sz = rs2.model_aabb_wcs.size();

        let mut cache = ToolpathCache::new(64);
        let batch = generate_project_blocking(&mut project, &cad_doc, &mut cache, 1);
        if !batch.is_ok() {
            return Err(StepError::Execution(format!(
                "generate two-setup posed ops: {:?}",
                batch.errors
            )));
        }
        let sims = simulate_all_setups(&AllSetupsSimRequest {
            project: &project,
            cad_doc: &cad_doc,
            cad_revision: 1,
            cache: &cache,
            project_dir: None,
            resolution: SimResolution::Standard,
            engine: SimEngineKind::TriDexel,
            backend_choice: SimComputeBackendChoice::Cpu,
            verify_config: SimVerificationConfig::default(),
            cancel: None,
            progress: None,
        })
        .map_err(|e| StepError::Execution(format!("simulate two-setup carryover: {e}")))?;
        if sims.len() < 2 {
            return Err(StepError::Assertion(
                "expected 2 setup simulation results".to_string(),
            ));
        }
        let sim1 = DriverSimResult::from_in_process(sims[0].clone());
        let sim2 = DriverSimResult::from_in_process(sims[1].clone());
        let total_critical_errors = sim1.critical_error_count + sim2.critical_error_count;

        let setup1_pose_applied = project.setups[0].model_transform;
        let setup2_pose_applied = project.setups[1].model_transform;
        let _ = history.undo(&mut project);
        let pose_restored_after_undo = project.setups[1].model_transform.is_identity()
            && project.setups[0].model_transform == setup1_pose_applied;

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
        use chip_sim::SimVerificationConfig;

        use super::phase34_shared::build_oriented_stock_project;

        let (mut project, cad_doc, _, stock_xf) = build_oriented_stock_project(req)?;
        project.apply_setup_stock_transform(0, stock_xf);
        let requires_volumetric_sim = project.setups[0].requires_volumetric_sim(&project.tools);

        let toml_text = project
            .to_toml_string()
            .map_err(|e| StepError::Execution(format!("serialize oriented stock project: {e}")))?;
        let reloaded = ProjectDocument::from_toml_str(&toml_text)
            .map_err(|e| StepError::Execution(format!("reload oriented stock project: {e}")))?;
        let reloaded_stock_transform = reloaded.setups[0].stock_transform;

        let mut cache = ToolpathCache::new(64);
        let batch = generate_project_blocking(&mut project, &cad_doc, &mut cache, 1);
        if !batch.is_ok() {
            return Err(StepError::Execution(format!(
                "generate oriented stock ops: {:?}",
                batch.errors
            )));
        }
        let facing_and_roughing_generated = batch.generated.len() >= 2
            && batch
                .generated
                .iter()
                .all(|(_, _, tp)| !tp.events.is_empty());

        // Request Heightfield to prove Setup::requires_volumetric_sim() auto-promotes to TriDexel.
        let sim = simulate_project_setup(&SetupSimRequest {
            project: &project,
            setup_idx: 0,
            cad_doc: &cad_doc,
            cad_revision: 1,
            cache: &cache,
            project_dir: None,
            resolution: SimResolution::Standard,
            engine: SimEngineKind::Heightmap,
            backend_choice: SimComputeBackendChoice::Cpu,
            kinematics: resolve_setup_kinematics(&project, 0, None),
            verify_config: SimVerificationConfig::default(),
            cancel: None,
            progress: None,
        })
        .map_err(|e| StepError::Execution(format!("simulate oriented stock: {e}")))?;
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
        let mut pool = super::TempWorkspacePool::default();
        let dir = pool.alloc_dir("inproc_p36_mcp_wf")?;
        let cfg_dir = dir.join("cfg");
        let out_dir = dir.join("gcode_out");
        let proj_path = dir.join("inproc_plate.chip.toml");
        std::fs::create_dir_all(&cfg_dir)
            .map_err(|e| StepError::Execution(format!("create cfg_dir: {e}")))?;

        let (readonly_allowed_reads, readonly_blocked_writes, readonly_guided_allow_write) =
            super::phase36_shared::check_standalone_readonly_gate(Some(cfg_dir.clone()))?;

        let backend = chip_mcp::HeadlessMcpBackend::new(chip_mcp::HeadlessMcpConfig {
            initial_project: None,
            config_dir: Some(cfg_dir),
            allow_write: true,
        })
        .map_err(|e| StepError::Execution(format!("init rw HeadlessMcpBackend: {e}")))?;
        let mut server = chip_mcp::McpServer::new(backend);

        let call_tool = |server: &mut chip_mcp::McpServer<chip_mcp::HeadlessMcpBackend>,
                         id: i64,
                         name: &str,
                         arguments: serde_json::Value|
         -> Result<serde_json::Value, StepError> {
            let raw = serde_json::json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": "tools/call",
                "params": { "name": name, "arguments": arguments }
            })
            .to_string();
            let chip_mcp::McpDispatchOutcome::Response(resp) = server.handle_raw_message(&raw)
            else {
                return Err(StepError::Execution(format!(
                    "expected response for tool '{name}'"
                )));
            };
            if let Some(err) = resp.error {
                return Err(StepError::Execution(format!(
                    "RPC error for '{name}': {}",
                    err.message
                )));
            }
            let res = resp
                .result
                .ok_or_else(|| StepError::Execution(format!("missing result for '{name}'")))?;
            if res.get("isError").and_then(serde_json::Value::as_bool) == Some(true) {
                return Err(StepError::Execution(format!("tool '{name}' failed: {res}")));
            }
            let txt = res["content"][0]["text"]
                .as_str()
                .ok_or_else(|| StepError::Execution(format!("missing text for '{name}'")))?;
            Ok(serde_json::from_str::<serde_json::Value>(txt)
                .unwrap_or_else(|_| serde_json::Value::String(txt.to_string())))
        };

        let mut id = 1i64;
        for (tool, args) in super::phase36_shared::build_workflow_tool_calls(req, &proj_path) {
            let _ = call_tool(&mut server, id, tool, args)?;
            id += 1;
        }
        let val_payload = call_tool(
            &mut server,
            id,
            "validate",
            serde_json::json!({ "generate": true, "physics": true, "strict_physics": true }),
        )?;
        id += 1;
        let sim_payload = call_tool(
            &mut server,
            id,
            "simulate",
            serde_json::json!({ "engine": "heightmap", "backend": "cpu" }),
        )?;
        id += 1;
        let _ = call_tool(
            &mut server,
            id,
            "build_gcode",
            serde_json::json!({ "output_dir": out_dir.display().to_string() }),
        )?;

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
        let ctx = egui::Context::default();
        let mut app = ChipCutterApp::new_headless(&ctx);

        // 1. Non-loopback 0.0.0.0 bind without bearer token MUST be refused
        let no_tok_err = app.start_embedded_mcp_server(
            &ctx,
            chip_mcp::HttpServerConfig {
                host: "0.0.0.0".to_string(),
                port: 0,
                auth_token: None,
                ..chip_mcp::HttpServerConfig::default()
            },
        );
        let unauthenticated_network_bind_refused = no_tok_err.is_err();

        // 2. Start authenticated 0.0.0.0 embedded GUI MCP server
        let bound = app
            .start_embedded_mcp_server(
                &ctx,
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
            super::phase36_shared::run_with_gui_mcp_pump(&mut app, &ctx, {
                let h = host.clone();
                let p = edit_req.clone();
                move || super::phase36_shared::post_mcp_json(connect_addr, &h, None, &p)
            })?;
        let (wrong_token_status, _) =
            super::phase36_shared::run_with_gui_mcp_pump(&mut app, &ctx, {
                let h = host.clone();
                let p = edit_req.clone();
                move || {
                    super::phase36_shared::post_mcp_json(connect_addr, &h, Some("wrong-token"), &p)
                }
            })?;
        let (cross_origin_status, _, _) =
            super::phase36_shared::run_with_gui_mcp_pump(&mut app, &ctx, {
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

        // 3. Authorized edit applies cleanly and gui_undo_redo restores exact prior ProjectDocument
        let (ok_status, ok_body) = super::phase36_shared::run_with_gui_mcp_pump(&mut app, &ctx, {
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
        let (undo_status, _) = super::phase36_shared::run_with_gui_mcp_pump(&mut app, &ctx, {
            let h = host;
            let tok = req.bearer_token.clone();
            move || super::phase36_shared::post_mcp_json(connect_addr, &h, Some(&tok), &undo_req)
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
        let ctx = egui::Context::default();
        let mut app = ChipCutterApp::new_headless(&ctx);
        super::phase36_shared::run_gui_mcp_viewport_inspection_on_app(&mut app, &ctx, req)
    }
}

pub(crate) fn extract_plate_slot_issues(
    project: &ProjectDocument,
    setup_idx: usize,
    fixture_idx: usize,
) -> Vec<FixturePlateSlotIssue> {
    let Some(fixture) = project
        .setups
        .get(setup_idx)
        .and_then(|s| s.fixtures.get(fixture_idx))
    else {
        return Vec::new();
    };
    let FixtureKind::FixturePlate {
        hole_pattern,
        grid_pitch,
        plate_width_x,
        plate_depth_y,
        threaded_hole_dia,
        dowel_hole_dia,
        pins,
        clamps,
        ..
    } = &fixture.kind
    else {
        return Vec::new();
    };
    validate_fixture_plate_slots(
        grid_pitch.value_mm,
        *hole_pattern,
        plate_width_x.value_mm,
        plate_depth_y.value_mm,
        threaded_hole_dia.value_mm,
        dowel_hole_dia.value_mm,
        pins,
        clamps,
    )
}

pub(crate) fn build_fixture_plate_summary(
    project: &ProjectDocument,
    setup_idx: usize,
    fixture_idx: usize,
    invalid_pin_rejected: bool,
    invalid_clamp_rejected: bool,
    validation_report: ProjectValidationReport,
) -> Result<DriverFixturePlateSummary, StepError> {
    let fixture = project
        .setups
        .get(setup_idx)
        .and_then(|s| s.fixtures.get(fixture_idx))
        .ok_or_else(|| {
            StepError::MissingState(format!("fixture #{fixture_idx} on setup #{setup_idx}"))
        })?;
    let FixtureKind::FixturePlate {
        preset,
        grid_pitch,
        pins,
        clamps,
        ..
    } = &fixture.kind
    else {
        return Err(StepError::Assertion(format!(
            "fixture '{}' is not a FixturePlate",
            fixture.id
        )));
    };
    let slot_issues = extract_plate_slot_issues(project, setup_idx, fixture_idx);
    Ok(DriverFixturePlateSummary {
        fixture_id: fixture.id.clone(),
        fixture_idx,
        preset: *preset,
        grid_pitch_mm: grid_pitch.value_mm,
        pin_ids: pins.iter().map(|p| p.id.clone()).collect(),
        pin_grids: pins.iter().map(|p| p.grid).collect(),
        clamp_grids: clamps.iter().map(|c| c.bolt_grid).collect(),
        invalid_pin_rejected,
        invalid_clamp_rejected,
        slot_issues,
        validation_report,
    })
}

pub(crate) fn extract_plate_pin_and_clamp_grids(
    project: &ProjectDocument,
    setup_idx: usize,
) -> (Vec<GridCoord>, Vec<GridCoord>, f64) {
    let Some(setup) = project.setups.get(setup_idx) else {
        return (Vec::new(), Vec::new(), 0.0);
    };
    for f in &setup.fixtures {
        if let FixtureKind::FixturePlate {
            grid_pitch,
            pins,
            clamps,
            ..
        } = &f.kind
        {
            return (
                pins.iter().map(|p| p.grid).collect(),
                clamps.iter().map(|c| c.bolt_grid).collect(),
                grid_pitch.value_mm,
            );
        }
    }
    (Vec::new(), Vec::new(), 0.0)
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
            let n_left = DVec2::new(-tan.y, tan.x);
            let n_right = -n_left;
            let kerf_left = center_xy + n_left * tool_r;
            let kerf_right = center_xy + n_right * tool_r;
            let shift = tan * (tab.width_mm + tool_r + 2.0);
            let away_left_z = sim
                .final_stock
                .sample_stock_z(kerf_left.x + shift.x, kerf_left.y + shift.y)
                .unwrap_or(part_bottom_z);
            let away_right_z = sim
                .final_stock
                .sample_stock_z(kerf_right.x + shift.x, kerf_right.y + shift.y)
                .unwrap_or(part_bottom_z);
            let (kerf_pt, away_z) = if away_left_z <= away_right_z {
                (kerf_left, away_left_z)
            } else {
                (kerf_right, away_right_z)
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
