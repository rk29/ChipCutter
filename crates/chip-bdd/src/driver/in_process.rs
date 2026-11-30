//! [`InProcessDriver`] — direct Rust crate API driver covering all 161 behavioral scenarios.

use std::path::Path;

use chip_cad::{
    CadDocument, CadError, CadKernel, MeshUnitKind, ModelTransform, MonstertruckKernel,
    TopologyGraph, load_model_bytes_cad_doc, load_model_entry_cad_doc,
    load_model_entry_cad_doc_transformed,
};
use chip_cam::FixtureBody;
use chip_cli::CliRunOutput;
use chip_machines::MachineDefinition;
use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, DVec2};
use chip_post::PostOutputFile;
use chip_project::{
    AllSetupsSimRequest, BundleError, FlipJigConfig, ModelEntry, ProjectDocument, ProjectIoError,
    ProjectMachinabilityReport, ProjectValidationReport, SetupPostRequest, SetupSimRequest,
    SoftJawConfig, ToolpathCache, analyze_project_machinability, build_soft_jaw_plan,
    build_two_sided_flip_jig, compute_sha256_hex, export_chipz_bundle, generate_project_blocking,
    post_process_project_setup, rebind_project_to_reloaded_cad, simulate_all_setups,
    simulate_project_setup, unpack_chipz_bundle, validate_project, validate_project_with_machine,
};
use chip_sim::{SimComputeBackendChoice, SimEngineKind, SimResolution};
use chip_sketch::{
    DxfImportOptions, DxfImportReport, SvgImportOptions, SvgImportReport, VectorImportUnits,
    import_dxf_bytes, import_svg_bytes,
};
use chip_tools::{FusionImportError, FusionImportReport, import_fusion_library_bytes};

use crate::{
    driver::{
        BddDriver, DriverBundleRoundtripOutcome, DriverFlipJigOutcome, DriverKind,
        DriverPostRequest, DriverProjectOpenOutcome, DriverReloadOutcome, DriverSimResult,
        DriverSimSetupRequest, DriverSoftJawOutcome, DriverUnsafeBundleError,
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

        let sim = simulate_project_setup(&sim_req)
            .map_err(|e| StepError::Execution(format!("simulate_project_setup failed: {e}")))?;
        Ok(DriverSimResult::from_in_process(sim))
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
}
