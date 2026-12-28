//! Domain 6B BDD steps: project persistence, deterministic round-trip, legacy schema migration,
//! corrupted/future-version error handling, CAD file disk verification, and portable `.chipz`
//! bundle packing, unpacking, and security rejection.

#[cfg(test)]
use std::path::Path;
use std::path::PathBuf;

use chip_cad::{CadKernel, MonstertruckKernel, TopologyGraph};
use chip_cam::{FixtureBody, FixtureKind, Operation, OperationKind, Setup, WorkOffsetSlot};
use chip_demos::{SampleBuildContext, SampleId};
use chip_machines::{
    builtin_machine_definitions, clone_machine_definition, resolve_machine_definition,
    save_user_machine_in,
};
use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, DVec2, ParamLength};
use chip_post::{
    builtin_post_profiles, clone_post_profile, resolve_post_profile, save_user_post_profile_in,
};
#[cfg(test)]
use chip_project::{BundleError, ProjectIoError};
use chip_project::{
    DiagnosticSeverity, ModelEntry, ModelRole, ProjectDocument, ProjectQuery, ProjectSession,
    ProjectValidationReport, QueryContext, QueryOutcome, TempExtractGuard, compute_sha256_hex,
    create_private_temp_extract_dir, is_builtin_asset_uri, is_builtin_sample_uri,
    load_primary_cad_for_project,
};
use chip_sketch::{RectAnchorMode, SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::default_starter_tool_library;

use crate::{
    builders::geometry::build_stored_zip_bytes,
    driver::{DriverBundleRoundtripOutcome, DriverProjectOpenOutcome, DriverUnsafeBundleError},
    registry::{StepError, StepRegistry},
    steps::{
        cad::build_parametric_plate_step,
        params::{
            InvalidProjectFileFault, PortableBundleErrorKind, PortableBundleFault,
            ProjectOpenErrorKind,
        },
    },
    world::BddWorld,
};

/// Project persistence and bundle state carried on [`BddWorld`].
#[derive(Default)]
pub struct ProjectState {
    pub temp_guards: Vec<TempExtractGuard>,

    // Save/reload round-trip
    pub saved_toml: String,
    pub reloaded_project: Option<ProjectDocument>,
    pub resaved_toml: String,

    // Legacy migration
    pub legacy_path: Option<PathBuf>,
    pub legacy_source_version: u32,
    pub legacy_expected_project: Option<ProjectDocument>,
    pub legacy_loaded_project: Option<ProjectDocument>,

    // Corrupted & future-version files
    pub corrupt_path: Option<PathBuf>,
    pub future_path: Option<PathBuf>,
    pub future_version_written: u32,
    pub corrupt_open_outcome: Option<DriverProjectOpenOutcome>,
    pub future_open_outcome: Option<DriverProjectOpenOutcome>,

    // CAD changed vs missing validation
    pub modified_cad_report: Option<ProjectValidationReport>,
    pub missing_cad_report: Option<ProjectValidationReport>,

    // Portable `.chipz` bundle round-trip
    pub bundle_src_dir: Option<PathBuf>,
    pub bundle_src_project: Option<ProjectDocument>,
    pub bundle_custom_post_id: String,
    pub bundle_custom_post_decimals: usize,
    pub bundle_custom_machine_id: String,
    pub bundle_custom_machine_x_travel_mm: f64,
    pub bundle_roundtrip: Option<DriverBundleRoundtripOutcome>,

    // Corrupted & path-traversal `.chipz` rejection
    pub corrupt_chipz_path: Option<PathBuf>,
    pub traversal_chipz_path: Option<PathBuf>,
    pub traversal_escape_filename: String,
    pub traversal_extract_dir: Option<PathBuf>,
    pub corrupt_unpack_err: Option<DriverUnsafeBundleError>,
    pub traversal_unpack_err: Option<DriverUnsafeBundleError>,

    // Built-in sample persistence & portable archive materialization
    pub builtin_sample_active: bool,
    pub reloaded_project_dir: Option<PathBuf>,
    pub active_validation_dir: Option<PathBuf>,

    // Legacy schema v1/v2 migration, Fusion JSON, bundle security matrix & sample catalog (`p44-m4`)
    pub p44_m4: super::project_p44::ProjectP44State,

    // Background dispatch, selective cache reuse, validation faults, backplot bindings & pure-2D (`p45-m3`)
    pub p45_m3: super::project_dispatch_cache_p45::ProjectDispatchCacheP45State,
    pub p45_m3_extra: super::project_coverage_p45::ProjectCoverageP45State,
}

impl ProjectState {
    /// Clones pure-data project state for [`crate::prefix_cache::PrefixSnapshot`], returning `None`
    /// if any RAII [`TempExtractGuard`] directory handle is currently held.
    #[must_use]
    pub fn clone_pure_snapshot(&self) -> Option<Self> {
        if !self.temp_guards.is_empty() {
            return None;
        }
        Some(Self {
            temp_guards: Vec::new(),
            saved_toml: self.saved_toml.clone(),
            reloaded_project: self.reloaded_project.clone(),
            resaved_toml: self.resaved_toml.clone(),
            legacy_path: self.legacy_path.clone(),
            legacy_source_version: self.legacy_source_version,
            legacy_expected_project: self.legacy_expected_project.clone(),
            legacy_loaded_project: self.legacy_loaded_project.clone(),
            corrupt_path: self.corrupt_path.clone(),
            future_path: self.future_path.clone(),
            future_version_written: self.future_version_written,
            corrupt_open_outcome: self.corrupt_open_outcome.clone(),
            future_open_outcome: self.future_open_outcome.clone(),
            modified_cad_report: self.modified_cad_report.clone(),
            missing_cad_report: self.missing_cad_report.clone(),
            bundle_src_dir: self.bundle_src_dir.clone(),
            bundle_src_project: self.bundle_src_project.clone(),
            bundle_custom_post_id: self.bundle_custom_post_id.clone(),
            bundle_custom_post_decimals: self.bundle_custom_post_decimals,
            bundle_custom_machine_id: self.bundle_custom_machine_id.clone(),
            bundle_custom_machine_x_travel_mm: self.bundle_custom_machine_x_travel_mm,
            bundle_roundtrip: self.bundle_roundtrip.clone(),
            corrupt_chipz_path: self.corrupt_chipz_path.clone(),
            traversal_chipz_path: self.traversal_chipz_path.clone(),
            traversal_escape_filename: self.traversal_escape_filename.clone(),
            traversal_extract_dir: self.traversal_extract_dir.clone(),
            corrupt_unpack_err: self.corrupt_unpack_err.clone(),
            traversal_unpack_err: self.traversal_unpack_err.clone(),
            builtin_sample_active: self.builtin_sample_active,
            reloaded_project_dir: self.reloaded_project_dir.clone(),
            active_validation_dir: self.active_validation_dir.clone(),
            p44_m4: self.p44_m4.clone_pure_snapshot()?,
            p45_m3: self.p45_m3.clone(),
            p45_m3_extra: self.p45_m3_extra.clone(),
        })
    }
}

pub fn register(reg: &mut StepRegistry) {
    // File 4: project_persistence_and_migration.feature
    reg.given(
        "a project containing models, sketches, setups, fixtures, and cutting tools",
        given_rich_project_for_persistence,
    );
    reg.when(
        "I save the project file to disk and reload it",
        when_save_and_reload_project,
    );

    reg.given(
        "a legacy project file written in an older project format version",
        given_legacy_project_file,
    );
    reg.when(
        "I open the legacy project file",
        when_open_legacy_project_file,
    );
    reg.then(
        "the project migrates automatically to the current format version with all setups, operations, and tools intact",
        then_verify_legacy_project_migrated,
    );

    reg.given_param(
        "an invalid {fault:InvalidProjectFileFault} project file on disk",
        given_invalid_project_file,
    );
    reg.when_param(
        "I attempt to open the invalid {fault:InvalidProjectFileFault} project file",
        when_attempt_open_single_invalid_project_file,
    );
    reg.then_param(
        "opening the project file fails with {err:ProjectOpenErrorKind}",
        then_opening_project_file_fails_with,
    );

    reg.given(
        "a saved project whose referenced CAD file was modified on disk",
        given_modified_cad_project,
    );
    reg.given(
        "a saved project whose referenced CAD file is missing on disk",
        given_missing_cad_project,
    );
    reg.then(
        "project validation reports a cad-checksum-mismatch warning",
        then_validation_warns_about_modified_cad_file,
    );
    reg.then(
        "project validation reports a missing-model-file error",
        then_validation_reports_error_for_missing_cad_file,
    );

    // File 5: portable_chipz_bundles.feature
    reg.given(
        "a saved project on disk with a CAD model, a sketch, a custom post-processor profile, and a custom machine profile",
        given_project_with_model_sketch_and_custom_profiles,
    );
    reg.when(
        "I pack the project into a portable .chipz bundle and unpack it into a new directory",
        when_pack_and_unpack_chipz_bundle,
    );
    reg.then(
        "the unpacked bundle preserves the CAD model, sketch, custom post-processor profile, and custom machine profile",
        then_verify_unpacked_chipz_bundle,
    );
    reg.given_param(
        "an invalid {fault:PortableBundleFault} archive on disk",
        given_invalid_chipz_bundle_fault,
    );
    reg.when_param(
        "I attempt to unpack the invalid {fault:PortableBundleFault} archive",
        when_attempt_unpack_single_chipz_bundle_fault,
    );
    reg.then_param(
        "unpacking the portable bundle fails with {err:PortableBundleErrorKind}",
        then_unpacking_portable_bundle_fails_with,
    );

    // Built-in sample persistence (`builtin_sample_persistence.feature`)
    reg.given(
        "a built-in sample project with synthetic part and fixture geometry",
        given_builtin_sample_project_with_part_and_fixture,
    );
    reg.given(
        "a reloaded built-in sample project with synthetic part and fixture geometry",
        given_reloaded_builtin_sample_project_with_part_and_fixture,
    );
    reg.then(
        "the reloaded project restores both the part and fixture geometry without missing file errors",
        then_reloaded_project_restores_part_and_fixture_geometry,
    );
    reg.then(
        "every setup operation produces a valid toolpath",
        then_every_setup_operation_produces_valid_toolpath,
    );
    reg.then(
        "the unpacked portable .chipz bundle contains concrete geometry files on disk for the part and fixtures",
        then_unpacked_chipz_contains_concrete_part_and_fixture_files,
    );
}

fn alloc_temp_dir(world: &mut BddWorld, prefix: &str) -> Result<PathBuf, StepError> {
    let dir = create_private_temp_extract_dir(prefix)
        .map_err(|e| StepError::Execution(format!("create temp dir '{prefix}': {e}")))?;
    world
        .project_state
        .temp_guards
        .push(TempExtractGuard::new(dir.clone()));
    Ok(dir)
}

// ── Save & Reload deterministic round-trip ───────────────────────────────────────────────────────

fn given_rich_project_for_persistence(world: &mut BddWorld) -> Result<(), StepError> {
    let suffix = world.rng.u32_range("persist_job_suffix", 100, 999);
    let sketch_count = world.rng.usize_range("persist_sketch_count", 1, 2);
    let setup_count = world.rng.usize_range("persist_setup_count", 1, 2);
    let circle_dia = world.rng.f64_step("persist_circle_dia_mm", 12.0, 32.0, 4.0);
    let clamp_x = world.rng.f64_step("persist_clamp_x_mm", -30.0, 30.0, 5.0);
    let use_vise = world.rng.bool_choice("persist_fixture_vise");

    let mut project = ProjectDocument::new(format!("Shop Persistence Job {suffix}"));
    project.models.push(ModelEntry::new(
        "model_primary",
        format!("parts/bracket_{suffix}.step"),
        compute_sha256_hex(format!("synthetic_model_{suffix}").as_bytes()),
    ));

    let starter = default_starter_tool_library();
    for tool in starter.tools.iter().take(3) {
        project.ensure_tool_embedded(tool);
    }

    for i in 0..sketch_count {
        let mut sk = SketchLayer::new(
            format!("sk_{i}"),
            format!("Layout Sketch {suffix}_{}", i + 1),
            "setup_1",
        );
        sk.entities.push(SketchEntityEntry {
            id: format!("ent_{i}"),
            name: format!("Bore Profile {}", i + 1),
            sub_layer: None,
            is_construction: false,
            entity: SketchEntity::new_circle(
                ParamLength::from_mm((i as f64) * 10.0),
                ParamLength::from_mm(0.0),
                ParamLength::from_mm(circle_dia),
            ),
        });
        sk.rebuild_regions(None);
        project.sketches.push(sk);
    }

    let mut setups = Vec::with_capacity(setup_count);
    for s_idx in 0..setup_count {
        let slot = if s_idx == 0 {
            WorkOffsetSlot::G54
        } else {
            WorkOffsetSlot::G55
        };
        let mut setup = Setup::new(
            format!("setup_{}", s_idx + 1),
            format!("Setup {} Job {suffix}", s_idx + 1),
            slot,
        );
        if s_idx == 0 {
            let fixture = if use_vise {
                FixtureBody::default_vise("fix_1", format!("Shop Vise {suffix}"))
            } else {
                FixtureBody::default_toe_clamp(
                    "fix_1",
                    format!("Toe Clamp {suffix}"),
                    DVec2::new(clamp_x, 12.0),
                    0.0,
                )
            };
            setup.fixtures.push(fixture);
        }
        let mut op = Operation::new(
            format!("op_{s_idx}_face"),
            format!("Face Pass {}", s_idx + 1),
            OperationKind::Facing,
        );
        op.tool_id = project.tools.first().map(|t| t.id.clone());
        setup.operations.push(op);
        setups.push(setup);
    }
    project.setups = setups;

    world.install_project(project);
    world.cam_2d.expected_reload_check = Some(then_verify_project_persistence_roundtrip);
    Ok(())
}

fn when_save_and_reload_project(world: &mut BddWorld) -> Result<(), StepError> {
    let dir = alloc_temp_dir(world, "bdd_proj_persist")?;
    let path = dir.join("job.chip.toml");

    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    project
        .save_to_path(&path)
        .map_err(|e| StepError::Execution(format!("save project: {e}")))?;
    let saved_toml = std::fs::read_to_string(&path)
        .map_err(|e| StepError::Execution(format!("read saved project TOML: {e}")))?;
    let reloaded = match world.driver.open_project_file(&path)? {
        DriverProjectOpenOutcome::Loaded(doc) => *doc,
        other => {
            return Err(StepError::Execution(format!(
                "reload saved project failed via driver: {other:?}"
            )));
        }
    };
    world.mark_driver_exercised();
    let resaved_toml = reloaded
        .to_toml_string()
        .map_err(|e| StepError::Execution(format!("re-serialize reloaded project: {e}")))?;

    world.project_state.saved_toml = saved_toml;
    world.project_state.reloaded_project = Some(reloaded.clone());
    world.project_state.reloaded_project_dir = Some(dir.clone());
    world.project_state.resaved_toml = resaved_toml;

    if world.project_state.builtin_sample_active {
        let reloaded_cad = load_primary_cad_for_project(&reloaded, Some(&dir))
            .map_err(|e| StepError::Execution(format!("reload primary built-in CAD: {e}")))?;
        world.install_project(reloaded);
        world.cad_doc = Some(reloaded_cad);
        world.cad_revision = world.cad_revision.saturating_add(1).max(1);
        world.primary_model_bytes = None;
        world.project_state.active_validation_dir = Some(dir);
    }
    Ok(())
}

/// Verifies deterministic save/reload round-trip equality across models, sketches, setups,
/// fixtures, tools, and serialized bytes. Exposed publicly for negative unit testing.
pub fn verify_project_roundtrip_deterministic(
    original: &ProjectDocument,
    reloaded: &ProjectDocument,
    saved_toml: &str,
    resaved_toml: &str,
) -> Result<(), StepError> {
    if saved_toml != resaved_toml {
        return Err(StepError::Assertion(
            "re-serialized project file differed from originally saved output (non-deterministic serialization)"
                .to_string(),
        ));
    }
    if original.project_name != reloaded.project_name {
        return Err(StepError::Assertion(format!(
            "project name mismatch: '{}' vs '{}'",
            original.project_name, reloaded.project_name
        )));
    }
    if original.models != reloaded.models {
        return Err(StepError::Assertion(
            "reloaded project models do not match saved models".to_string(),
        ));
    }
    if original.sketches.len() != reloaded.sketches.len() {
        return Err(StepError::Assertion(format!(
            "reloaded sketch count {} != saved {}",
            reloaded.sketches.len(),
            original.sketches.len()
        )));
    }
    if original.setups.len() != reloaded.setups.len() {
        return Err(StepError::Assertion(format!(
            "reloaded setup count {} != saved {}",
            reloaded.setups.len(),
            original.setups.len()
        )));
    }
    for (orig_s, rel_s) in original.setups.iter().zip(reloaded.setups.iter()) {
        if orig_s.fixtures.len() != rel_s.fixtures.len()
            || orig_s.operations.len() != rel_s.operations.len()
            || orig_s.wcs_slot != rel_s.wcs_slot
        {
            return Err(StepError::Assertion(format!(
                "setup '{}' lost fixtures/operations/WCS across save/reload",
                orig_s.name
            )));
        }
    }
    let mut orig_sorted = original.clone();
    orig_sorted.tools.sort_by(|a, b| {
        a.tool_number
            .cmp(&b.tool_number)
            .then_with(|| a.id.cmp(&b.id))
    });
    if orig_sorted.tools != reloaded.tools {
        return Err(StepError::Assertion(
            "reloaded project tools do not match saved tools".to_string(),
        ));
    }
    Ok(())
}

fn then_verify_project_persistence_roundtrip(world: &mut BddWorld) -> Result<(), StepError> {
    let original = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let reloaded = world
        .project_state
        .reloaded_project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("reloaded_project".to_string()))?;
    verify_project_roundtrip_deterministic(
        original,
        reloaded,
        &world.project_state.saved_toml,
        &world.project_state.resaved_toml,
    )
}

// ── Legacy project migration ─────────────────────────────────────────────────────────────────────

fn given_legacy_project_file(world: &mut BddWorld) -> Result<(), StepError> {
    let legacy_ver = *world
        .rng
        .pick("legacy_schema_version", &[1u32, 2u32])
        .ok_or_else(|| StepError::Execution("pick legacy schema version".to_string()))?;
    let suffix = world.rng.u32_range("legacy_job_suffix", 100, 999);
    let dir = alloc_temp_dir(world, "bdd_proj_legacy")?;

    let mut project = ProjectDocument::new(format!("Legacy Job {suffix}"));
    let starter = default_starter_tool_library();
    if let Some(flat) = starter.tools.first() {
        project.ensure_tool_embedded(flat);
    }
    let mut setup = Setup::new(
        "setup_legacy",
        format!("Legacy Setup {suffix}"),
        WorkOffsetSlot::G55,
    );
    let mut op = Operation::new("op_legacy_1", "Legacy Facing", OperationKind::Facing);
    op.tool_id = project.tools.first().map(|t| t.id.clone());
    setup.operations.push(op);
    project.setups = vec![setup];

    let current_toml = project
        .to_toml_string()
        .map_err(|e| StepError::Execution(format!("serialize legacy template: {e}")))?;
    let needle = format!(
        "schema_version = {}",
        ProjectDocument::CURRENT_SCHEMA_VERSION
    );
    let replacement = format!("schema_version = {legacy_ver}");
    if !current_toml.contains(&needle) {
        return Err(StepError::Execution(format!(
            "expected '{needle}' in serialized project TOML"
        )));
    }
    let legacy_toml = current_toml.replacen(&needle, &replacement, 1);

    let legacy_path = dir.join("legacy.chip.toml");
    std::fs::write(&legacy_path, legacy_toml)
        .map_err(|e| StepError::Execution(format!("write legacy project file: {e}")))?;

    world.project_state.legacy_path = Some(legacy_path);
    world.project_state.legacy_source_version = legacy_ver;
    world.project_state.legacy_expected_project = Some(project);
    Ok(())
}

fn when_open_legacy_project_file(world: &mut BddWorld) -> Result<(), StepError> {
    let path = world
        .project_state
        .legacy_path
        .clone()
        .ok_or_else(|| StepError::MissingState("legacy_path".to_string()))?;
    let outcome = world.driver.open_project_file(&path)?;
    world.mark_driver_exercised();
    match outcome {
        DriverProjectOpenOutcome::Loaded(loaded) => {
            world.project_state.legacy_loaded_project = Some(*loaded);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "load legacy project failed: {other:?}"
        ))),
    }
}

fn then_verify_legacy_project_migrated(world: &mut BddWorld) -> Result<(), StepError> {
    let expected = world
        .project_state
        .legacy_expected_project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("legacy_expected_project".to_string()))?;
    let loaded = world
        .project_state
        .legacy_loaded_project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("legacy_loaded_project".to_string()))?;

    if loaded.schema_version != ProjectDocument::CURRENT_SCHEMA_VERSION {
        return Err(StepError::Assertion(format!(
            "migrated project schema_version {} != current {} (from legacy v{})",
            loaded.schema_version,
            ProjectDocument::CURRENT_SCHEMA_VERSION,
            world.project_state.legacy_source_version
        )));
    }
    if loaded.project_name != expected.project_name
        || loaded.setups.len() != expected.setups.len()
        || loaded.tools.len() != expected.tools.len()
        || loaded.setups[0].name != expected.setups[0].name
        || loaded.setups[0].wcs_slot != expected.setups[0].wcs_slot
        || loaded.setups[0].operations.len() != expected.setups[0].operations.len()
    {
        return Err(StepError::Assertion(
            "legacy project migration lost setup, operation, or tool data".to_string(),
        ));
    }
    Ok(())
}

// ── Corrupted & unsupported future project versions ──────────────────────────────────────────────

fn given_invalid_project_file(
    world: &mut BddWorld,
    fault: InvalidProjectFileFault,
) -> Result<(), StepError> {
    let dir = alloc_temp_dir(world, "bdd_proj_invalid")?;
    match fault {
        InvalidProjectFileFault::CorruptedProjectToml => {
            let corrupt_path = dir.join("corrupted.chip.toml");
            std::fs::write(
                &corrupt_path,
                "schema_version = 3\nproject_name = \"Truncated\n[[setups]\n",
            )
            .map_err(|e| StepError::Execution(format!("write corrupt project: {e}")))?;
            world.project_state.corrupt_path = Some(corrupt_path);
        }
        InvalidProjectFileFault::UnsupportedFutureSchema => {
            let future_delta = world.rng.u32_range("future_schema_delta", 1, 50);
            let future_ver = ProjectDocument::CURRENT_SCHEMA_VERSION + future_delta;
            let base = ProjectDocument::new("Future Schema Project");
            let toml = base
                .to_toml_string()
                .map_err(|e| StepError::Execution(format!("serialize future template: {e}")))?;
            let needle = format!(
                "schema_version = {}",
                ProjectDocument::CURRENT_SCHEMA_VERSION
            );
            let future_toml = toml.replacen(&needle, &format!("schema_version = {future_ver}"), 1);
            let future_path = dir.join("future.chip.toml");
            std::fs::write(&future_path, future_toml)
                .map_err(|e| StepError::Execution(format!("write future project: {e}")))?;
            world.project_state.future_path = Some(future_path);
            world.project_state.future_version_written = future_ver;
        }
    }
    Ok(())
}

fn when_attempt_open_single_invalid_project_file(
    world: &mut BddWorld,
    fault: InvalidProjectFileFault,
) -> Result<(), StepError> {
    match fault {
        InvalidProjectFileFault::CorruptedProjectToml => {
            when_attempt_open_corrupted_project_file(world)
        }
        InvalidProjectFileFault::UnsupportedFutureSchema => {
            when_attempt_open_future_project_file(world)
        }
    }
}

fn then_opening_project_file_fails_with(
    world: &mut BddWorld,
    err: ProjectOpenErrorKind,
) -> Result<(), StepError> {
    match err {
        ProjectOpenErrorKind::TomlParseError => {
            then_corrupted_project_fails_with_parse_error(world)
        }
        ProjectOpenErrorKind::UnsupportedSchemaVersion => {
            then_future_project_fails_with_unsupported_version_error(world)
        }
    }
}

fn when_attempt_open_corrupted_project_file(world: &mut BddWorld) -> Result<(), StepError> {
    let corrupt_path = world
        .project_state
        .corrupt_path
        .clone()
        .ok_or_else(|| StepError::MissingState("corrupt_path".to_string()))?;

    let corrupt_outcome = world.driver.open_project_file(&corrupt_path)?;
    world.mark_driver_exercised();
    world.project_state.corrupt_open_outcome = Some(corrupt_outcome);
    Ok(())
}

fn when_attempt_open_future_project_file(world: &mut BddWorld) -> Result<(), StepError> {
    let future_path = world
        .project_state
        .future_path
        .clone()
        .ok_or_else(|| StepError::MissingState("future_path".to_string()))?;

    let future_outcome = world.driver.open_project_file(&future_path)?;
    world.mark_driver_exercised();
    world.project_state.future_open_outcome = Some(future_outcome);
    Ok(())
}

/// Verifies corrupted project files return `TomlParse` and future format versions return
/// `UnsupportedSchema { found, supported }`. Exposed publicly for negative unit testing.
#[cfg(test)]
pub fn verify_invalid_project_load_errors(
    corrupt_err: Option<&ProjectIoError>,
    future_err: Option<&ProjectIoError>,
    expected_future_version: u32,
) -> Result<(), StepError> {
    if !matches!(corrupt_err, Some(ProjectIoError::TomlParse(_))) {
        return Err(StepError::Assertion(format!(
            "corrupted project file must fail with TomlParse, got {corrupt_err:?}"
        )));
    }
    match future_err {
        Some(ProjectIoError::UnsupportedSchema { found, supported })
            if *found == expected_future_version
                && *supported == ProjectDocument::CURRENT_SCHEMA_VERSION =>
        {
            Ok(())
        }
        other => Err(StepError::Assertion(format!(
            "future schema file must fail with UnsupportedSchema(found={expected_future_version}, supported={}), got {other:?}",
            ProjectDocument::CURRENT_SCHEMA_VERSION
        ))),
    }
}

pub(crate) fn then_corrupted_project_fails_with_parse_error(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    match world.project_state.corrupt_open_outcome.as_ref() {
        Some(DriverProjectOpenOutcome::ParseError(msg)) if !msg.trim().is_empty() => Ok(()),
        other => Err(StepError::Assertion(format!(
            "corrupted project file must fail with parse error, got {other:?}"
        ))),
    }
}

pub(crate) fn then_future_project_fails_with_unsupported_version_error(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let expected = world.project_state.future_version_written;
    match world.project_state.future_open_outcome.as_ref() {
        Some(DriverProjectOpenOutcome::UnsupportedVersion { found, message })
            if !message.trim().is_empty() && found.is_none_or(|v| v == expected) =>
        {
            Ok(())
        }
        other => Err(StepError::Assertion(format!(
            "future schema file must fail with unsupported version error (expected {expected}), got {other:?}"
        ))),
    }
}

// ── CAD modified on disk (warning) vs missing on disk (error) ────────────────────────────────────

fn given_modified_cad_project(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("cad_check_x_mm", 44.0, 68.0, 4.0);
    let ly = world.rng.f64_step("cad_check_y_mm", 32.0, 52.0, 4.0);
    let lz = world.rng.f64_step("cad_check_z_mm", 10.0, 16.0, 2.0);
    let delta_x = world.rng.f64_step("cad_check_delta_x_mm", 4.0, 12.0, 2.0);

    let dir_mod = alloc_temp_dir(world, "bdd_cad_modified")?;
    let step_v1 = build_parametric_plate_step("part_a.step", [lx, ly, lz], 0.0, &[], &[], false)?;
    let sha_v1 = compute_sha256_hex(step_v1.as_bytes());
    let step_v2 =
        build_parametric_plate_step("part_a.step", [lx + delta_x, ly, lz], 0.0, &[], &[], false)?;
    std::fs::write(dir_mod.join("part_a.step"), step_v2.as_bytes())
        .map_err(|e| StepError::Execution(format!("write modified STEP: {e}")))?;

    let mut proj_mod = ProjectDocument::new("Modified CAD Project");
    proj_mod
        .models
        .push(ModelEntry::new("model_a", "part_a.step", &sha_v1));
    proj_mod
        .save_to_path(&dir_mod.join("job_a.chip.toml"))
        .map_err(|e| StepError::Execution(format!("save modified CAD project: {e}")))?;

    world.install_project(proj_mod);
    world.cad_doc = None;
    world.primary_model_bytes = None;
    world.project_state.active_validation_dir = Some(dir_mod);
    Ok(())
}

fn given_missing_cad_project(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("cad_check_x_mm", 44.0, 68.0, 4.0);
    let ly = world.rng.f64_step("cad_check_y_mm", 32.0, 52.0, 4.0);
    let lz = world.rng.f64_step("cad_check_z_mm", 10.0, 16.0, 2.0);

    let dir_miss = alloc_temp_dir(world, "bdd_cad_missing")?;
    let step_v1 = build_parametric_plate_step("part_a.step", [lx, ly, lz], 0.0, &[], &[], false)?;
    let sha_v1 = compute_sha256_hex(step_v1.as_bytes());

    let mut proj_miss = ProjectDocument::new("Missing CAD Project");
    proj_miss
        .models
        .push(ModelEntry::new("model_b", "nonexistent_part.step", &sha_v1));
    proj_miss
        .save_to_path(&dir_miss.join("job_b.chip.toml"))
        .map_err(|e| StepError::Execution(format!("save missing CAD project: {e}")))?;

    world.install_project(proj_miss);
    world.cad_doc = None;
    world.primary_model_bytes = None;
    world.project_state.active_validation_dir = Some(dir_miss);
    Ok(())
}

/// Verifies modified CAD triggers a Warning (`changed on disk`) without failing validation.
pub fn verify_modified_cad_warning(mod_report: &ProjectValidationReport) -> Result<(), StepError> {
    let has_mod_warn = mod_report.diagnostics.iter().any(|d| {
        d.severity == DiagnosticSeverity::Warning && d.message.contains("changed on disk")
    });
    if !has_mod_warn {
        return Err(StepError::Assertion(format!(
            "modified CAD file must trigger a 'changed on disk' warning; got {:?}",
            mod_report.diagnostics
        )));
    }
    if !mod_report.is_valid() {
        return Err(StepError::Assertion(format!(
            "modified CAD file should warn without failing validation; got {} error(s)",
            mod_report.error_count()
        )));
    }
    Ok(())
}

/// Verifies missing CAD triggers an Error (`cannot read model file`) and fails validation.
pub fn verify_missing_cad_error(miss_report: &ProjectValidationReport) -> Result<(), StepError> {
    let has_miss_err = miss_report.diagnostics.iter().any(|d| {
        d.severity == DiagnosticSeverity::Error && d.message.contains("cannot read model file")
    });
    if !has_miss_err || miss_report.is_valid() {
        return Err(StepError::Assertion(format!(
            "missing CAD file must fail validation with 'cannot read model file' error; got {:?}",
            miss_report.diagnostics
        )));
    }
    Ok(())
}

/// Verifies modified CAD triggers a Warning (`changed on disk`) and missing CAD triggers an Error
/// (`cannot read model file`). Exposed publicly for negative unit testing.
#[cfg(test)]
pub fn verify_modified_and_missing_cad_diagnostics(
    mod_report: &ProjectValidationReport,
    miss_report: &ProjectValidationReport,
) -> Result<(), StepError> {
    verify_modified_cad_warning(mod_report)?;
    verify_missing_cad_error(miss_report)
}

fn then_validation_warns_about_modified_cad_file(world: &mut BddWorld) -> Result<(), StepError> {
    let mod_rep = world
        .cam_2d
        .validation_report
        .as_ref()
        .or(world.project_state.modified_cad_report.as_ref())
        .ok_or_else(|| StepError::MissingState("validation_report".to_string()))?;
    verify_modified_cad_warning(mod_rep)
}

fn then_validation_reports_error_for_missing_cad_file(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let miss_rep = world
        .cam_2d
        .validation_report
        .as_ref()
        .or(world.project_state.missing_cad_report.as_ref())
        .ok_or_else(|| StepError::MissingState("validation_report".to_string()))?;
    verify_missing_cad_error(miss_rep)
}

// ── Portable `.chipz` pack & unpack ──────────────────────────────────────────────────────────────

fn given_project_with_model_sketch_and_custom_profiles(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let suffix = world.rng.u32_range("bundle_suffix", 100, 999);
    let lx = world.rng.f64_step("bundle_part_x_mm", 48.0, 72.0, 4.0);
    let ly = world.rng.f64_step("bundle_part_y_mm", 36.0, 56.0, 4.0);
    let lz = world.rng.f64_step("bundle_part_z_mm", 10.0, 16.0, 2.0);
    let custom_decimals = world.rng.usize_range("bundle_post_decimals", 2, 5);
    let extra_x = world
        .rng
        .f64_step("bundle_machine_extra_x_mm", 30.0, 90.0, 15.0);

    let src_dir = alloc_temp_dir(world, "bdd_chipz_src")?;
    let posts_dir = src_dir.join("posts");
    let machines_dir = src_dir.join("machines");
    std::fs::create_dir_all(&posts_dir)
        .map_err(|e| StepError::Execution(format!("create posts dir: {e}")))?;
    std::fs::create_dir_all(&machines_dir)
        .map_err(|e| StepError::Execution(format!("create machines dir: {e}")))?;

    let step = build_parametric_plate_step("bundle_part.step", [lx, ly, lz], 0.0, &[], &[], false)?;
    let sha = compute_sha256_hex(step.as_bytes());
    std::fs::write(src_dir.join("bundle_part.step"), step.as_bytes())
        .map_err(|e| StepError::Execution(format!("write bundle STEP: {e}")))?;

    // Create custom post profile in project_dir/posts/
    let base_post = builtin_post_profiles()
        .into_iter()
        .next()
        .ok_or_else(|| StepError::Execution("no built-in post profiles".to_string()))?;
    let custom_post_id = format!("bundle_post_{suffix}");
    let mut custom_post = clone_post_profile(
        &base_post,
        &custom_post_id,
        format!("Bundle Custom Post {suffix}"),
    )
    .map_err(|e| StepError::Execution(format!("clone bundle post: {e}")))?;
    custom_post.coord_decimals = custom_decimals;
    save_user_post_profile_in(&custom_post, &posts_dir)
        .map_err(|e| StepError::Execution(format!("save bundle custom post: {e}")))?;

    // Create custom machine profile in project_dir/machines/
    let base_machine = builtin_machine_definitions()
        .into_iter()
        .next()
        .ok_or_else(|| StepError::Execution("no built-in machines".to_string()))?;
    let custom_machine_id = format!("bundle-mill-{suffix}");
    let mut custom_machine = clone_machine_definition(
        &base_machine,
        &custom_machine_id,
        format!("Bundle Custom Mill {suffix}"),
    )
    .map_err(|e| StepError::Execution(format!("clone bundle machine: {e}")))?;
    let custom_x_travel = base_machine.travel_mm.x_mm + extra_x;
    custom_machine.travel_mm.x_mm = custom_x_travel;
    save_user_machine_in(&custom_machine, &machines_dir)
        .map_err(|e| StepError::Execution(format!("save bundle custom machine: {e}")))?;

    let mut project = ProjectDocument::new(format!("Portable Bundle Job {suffix}"));
    project.machine_id = Some(custom_machine_id.clone());
    project
        .models
        .push(ModelEntry::new("model_1", "bundle_part.step", &sha));
    if let Some(tool) = custom_machine.tools.first() {
        project.ensure_tool_embedded(tool);
    }

    let mut sk = SketchLayer::new("sk_bundle", format!("Pocket Guide {suffix}"), "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "ent_rect".to_string(),
        name: "Guide Profile".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::Center,
            x: ParamLength::from_mm(0.0),
            y: ParamLength::from_mm(0.0),
            width: ParamLength::from_mm(lx * 0.5),
            height: ParamLength::from_mm(ly * 0.5),
            corner_radius: ParamLength::from_mm(2.0),
            rotation_deg: 0.0,
        },
    });
    sk.rebuild_regions(None);
    project.sketches.push(sk);

    let mut setup = Setup::new("setup_1", "Setup 1 — Portable", WorkOffsetSlot::G54);
    setup.post_profile = custom_post_id.clone();
    project.setups = vec![setup];

    project
        .save_to_path(&src_dir.join("job.chip.toml"))
        .map_err(|e| StepError::Execution(format!("save bundle source project: {e}")))?;

    world.project_state.bundle_src_dir = Some(src_dir);
    world.project_state.bundle_src_project = Some(project);
    world.project_state.bundle_custom_post_id = custom_post_id;
    world.project_state.bundle_custom_post_decimals = custom_decimals;
    world.project_state.bundle_custom_machine_id = custom_machine_id;
    world.project_state.bundle_custom_machine_x_travel_mm = custom_x_travel;
    Ok(())
}

fn when_pack_and_unpack_chipz_bundle(world: &mut BddWorld) -> Result<(), StepError> {
    let src_dir = world
        .project_state
        .bundle_src_dir
        .clone()
        .ok_or_else(|| StepError::MissingState("bundle_src_dir".to_string()))?;
    let project = world
        .project_state
        .bundle_src_project
        .clone()
        .ok_or_else(|| StepError::MissingState("bundle_src_project".to_string()))?;

    let archive_dir = alloc_temp_dir(world, "bdd_chipz_arc")?;
    let chipz_path = archive_dir.join("portable_job.chipz");
    let extract_dir = alloc_temp_dir(world, "bdd_chipz_out")?;

    let roundtrip =
        world
            .driver
            .pack_and_unpack_bundle(&project, &src_dir, &chipz_path, &extract_dir)?;
    world.mark_driver_exercised();

    let unpacked_cad =
        load_primary_cad_for_project(&roundtrip.unpacked_project, Some(&roundtrip.extract_dir))
            .map_err(|e| {
                StepError::Execution(format!("load primary CAD from unpacked bundle: {e}"))
            })?;
    world.install_project(roundtrip.unpacked_project.clone());
    world.cad_doc = Some(unpacked_cad);
    world.cad_revision = world.cad_revision.saturating_add(1).max(1);
    world.primary_model_bytes = None;
    world.project_state.active_validation_dir = Some(roundtrip.extract_dir.clone());
    world.project_state.bundle_roundtrip = Some(roundtrip);
    Ok(())
}

fn then_verify_unpacked_chipz_bundle(world: &mut BddWorld) -> Result<(), StepError> {
    let roundtrip = world
        .project_state
        .bundle_roundtrip
        .as_ref()
        .ok_or_else(|| StepError::MissingState("bundle_roundtrip".to_string()))?;
    let src_proj = world
        .project_state
        .bundle_src_project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("bundle_src_project".to_string()))?;

    if roundtrip.model_count != 1
        || roundtrip.custom_post_count != 1
        || roundtrip.custom_machine_count != 1
    {
        return Err(StepError::Assertion(format!(
            "expected 1 model, 1 custom post, and 1 custom machine in bundle; got models={}, posts={}, machines={}",
            roundtrip.model_count, roundtrip.custom_post_count, roundtrip.custom_machine_count
        )));
    }
    if roundtrip.unpacked_project.sketches.len() != src_proj.sketches.len()
        || roundtrip.unpacked_project.sketches[0].name != src_proj.sketches[0].name
        || roundtrip.unpacked_project.sketches[0].entities.len()
            != src_proj.sketches[0].entities.len()
    {
        return Err(StepError::Assertion(
            "unpacked bundle did not preserve sketch layer and entities".to_string(),
        ));
    }

    // Load unpacked CAD model directly from the extracted bundle directory
    let model_rel = roundtrip
        .unpacked_project
        .models
        .first()
        .map(|m| m.path.as_str())
        .ok_or_else(|| StepError::Assertion("unpacked project missing model entry".to_string()))?;
    let model_bytes = std::fs::read(roundtrip.extract_dir.join(model_rel))
        .map_err(|e| StepError::Assertion(format!("read unpacked CAD model '{model_rel}': {e}")))?;
    let cad_doc = MonstertruckKernel
        .load_step_bytes(model_rel, &model_bytes, DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Assertion(format!("load unpacked STEP model: {e}")))?;
    if !cad_doc.has_3d_geometry() {
        return Err(StepError::Assertion(
            "unpacked CAD model has no 3D geometry".to_string(),
        ));
    }

    // Resolve custom post & custom machine strictly from unpacked bundle directory
    let post = resolve_post_profile(
        &world.project_state.bundle_custom_post_id,
        Some(&roundtrip.extract_dir),
    )
    .map_err(|e| StepError::Assertion(format!("resolve unpacked custom post: {e}")))?;
    if post.coord_decimals != world.project_state.bundle_custom_post_decimals {
        return Err(StepError::Assertion(format!(
            "unpacked custom post coord_decimals {} != expected {}",
            post.coord_decimals, world.project_state.bundle_custom_post_decimals
        )));
    }

    let machine = resolve_machine_definition(
        &world.project_state.bundle_custom_machine_id,
        Some(&roundtrip.extract_dir),
    )
    .map_err(|e| StepError::Assertion(format!("resolve unpacked custom machine: {e}")))?;
    if (machine.travel_mm.x_mm - world.project_state.bundle_custom_machine_x_travel_mm).abs() > 1e-6
    {
        return Err(StepError::Assertion(format!(
            "unpacked custom machine X travel {:.2} != expected {:.2}",
            machine.travel_mm.x_mm, world.project_state.bundle_custom_machine_x_travel_mm
        )));
    }
    Ok(())
}

// ── Corrupted & path-traversal `.chipz` rejection ────────────────────────────────────────────────

fn given_invalid_chipz_bundle_fault(
    world: &mut BddWorld,
    fault: PortableBundleFault,
) -> Result<(), StepError> {
    let dir = alloc_temp_dir(world, "bdd_chipz_unsafe")?;
    match fault {
        PortableBundleFault::CorruptedChipzBundle => {
            let corrupt_path = dir.join("corrupted.chipz");
            std::fs::write(&corrupt_path, b"NOT_A_VALID_CHIPZ_ARCHIVE_PAYLOAD")
                .map_err(|e| StepError::Execution(format!("write corrupt chipz: {e}")))?;
            world.project_state.corrupt_chipz_path = Some(corrupt_path);
        }
        PortableBundleFault::PathTraversalChipzBundle => {
            let suffix = world.rng.u32_range("zipslip_suffix", 100, 999);
            let escape_fname = format!("escaped_payload_{suffix}.txt");
            let traversal_entry = format!("../{escape_fname}");
            let dummy_proj = ProjectDocument::new("Traversal Test")
                .to_toml_string()
                .map_err(|e| StepError::Execution(format!("serialize dummy project: {e}")))?;
            let zip_bytes = build_stored_zip_bytes(&[
                ("project.chip.toml", dummy_proj.as_bytes()),
                (&traversal_entry, b"malicious payload"),
            ]);
            let traversal_path = dir.join("traversal.chipz");
            std::fs::write(&traversal_path, zip_bytes)
                .map_err(|e| StepError::Execution(format!("write traversal chipz: {e}")))?;
            world.project_state.traversal_chipz_path = Some(traversal_path);
            world.project_state.traversal_escape_filename = escape_fname;
        }
    }
    Ok(())
}

fn when_attempt_unpack_single_chipz_bundle_fault(
    world: &mut BddWorld,
    fault: PortableBundleFault,
) -> Result<(), StepError> {
    match fault {
        PortableBundleFault::CorruptedChipzBundle => {
            when_attempt_unpack_corrupted_chipz_bundle(world)
        }
        PortableBundleFault::PathTraversalChipzBundle => {
            when_attempt_unpack_traversal_chipz_bundle(world)
        }
    }
}

fn then_unpacking_portable_bundle_fails_with(
    world: &mut BddWorld,
    err: PortableBundleErrorKind,
) -> Result<(), StepError> {
    match err {
        PortableBundleErrorKind::ArchiveCorrupt => {
            then_corrupted_bundle_fails_with_archive_error(world)
        }
        PortableBundleErrorKind::UnsafeArchivePath => {
            then_traversal_bundle_rejected_without_escape(world)
        }
    }
}

fn when_attempt_unpack_corrupted_chipz_bundle(world: &mut BddWorld) -> Result<(), StepError> {
    let corrupt_path = world
        .project_state
        .corrupt_chipz_path
        .clone()
        .ok_or_else(|| StepError::MissingState("corrupt_chipz_path".to_string()))?;
    let corrupt_out = alloc_temp_dir(world, "bdd_chipz_corrupt_out")?;

    let corrupt_err = world
        .driver
        .attempt_unpack_bundle(&corrupt_path, &corrupt_out)?
        .err();
    world.mark_driver_exercised();
    world.project_state.corrupt_unpack_err = corrupt_err;
    Ok(())
}

fn when_attempt_unpack_traversal_chipz_bundle(world: &mut BddWorld) -> Result<(), StepError> {
    let traversal_path = world
        .project_state
        .traversal_chipz_path
        .clone()
        .ok_or_else(|| StepError::MissingState("traversal_chipz_path".to_string()))?;
    let traversal_parent = alloc_temp_dir(world, "bdd_chipz_trav_parent")?;
    let traversal_out = traversal_parent.join("sandbox_extract");

    let traversal_err = world
        .driver
        .attempt_unpack_bundle(&traversal_path, &traversal_out)?
        .err();
    world.mark_driver_exercised();
    world.project_state.traversal_unpack_err = traversal_err;
    world.project_state.traversal_extract_dir = Some(traversal_out);
    Ok(())
}

/// Verifies corrupted `.chipz` archives fail with `BundleError::Zip` and path-traversal archives
/// fail with `BundleError::UnsafeEntryPath` without writing outside `extract_dir`.
/// Exposed publicly for negative unit testing.
#[cfg(test)]
pub fn verify_unsafe_chipz_rejections(
    corrupt_err: Option<&BundleError>,
    traversal_err: Option<&BundleError>,
    extract_dir: &Path,
    escaped_filename: &str,
) -> Result<(), StepError> {
    if !matches!(corrupt_err, Some(BundleError::Zip(_))) {
        return Err(StepError::Assertion(format!(
            "corrupted .chipz archive must fail with BundleError::Zip, got {corrupt_err:?}"
        )));
    }
    if !matches!(traversal_err, Some(BundleError::UnsafeEntryPath { .. })) {
        return Err(StepError::Assertion(format!(
            "path-traversal .chipz archive must fail with BundleError::UnsafeEntryPath, got {traversal_err:?}"
        )));
    }
    if let Some(parent) = extract_dir.parent()
        && parent.join(escaped_filename).exists()
    {
        return Err(StepError::Assertion(format!(
            "path-traversal bundle wrote escaped file '{}' outside extraction directory",
            parent.join(escaped_filename).display()
        )));
    }
    Ok(())
}

pub(crate) fn then_corrupted_bundle_fails_with_archive_error(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let corrupt_err = world
        .project_state
        .corrupt_unpack_err
        .as_ref()
        .ok_or_else(|| {
            StepError::Assertion("corrupted .chipz archive must fail to unpack".to_string())
        })?;
    if corrupt_err.is_unsafe_path || corrupt_err.message.trim().is_empty() {
        return Err(StepError::Assertion(format!(
            "corrupted .chipz archive returned unexpected error: {corrupt_err:?}"
        )));
    }
    Ok(())
}

pub(crate) fn then_traversal_bundle_rejected_without_escape(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let extract_dir = world
        .project_state
        .traversal_extract_dir
        .as_deref()
        .ok_or_else(|| StepError::MissingState("traversal_extract_dir".to_string()))?;
    let traversal_err = world
        .project_state
        .traversal_unpack_err
        .as_ref()
        .ok_or_else(|| {
            StepError::Assertion("path-traversal .chipz archive must fail to unpack".to_string())
        })?;
    if !traversal_err.is_unsafe_path {
        return Err(StepError::Assertion(format!(
            "path-traversal .chipz archive must fail with unsafe-path rejection, got: {traversal_err:?}"
        )));
    }
    if let Some(parent) = extract_dir.parent()
        && parent
            .join(&world.project_state.traversal_escape_filename)
            .exists()
    {
        return Err(StepError::Assertion(format!(
            "path-traversal bundle wrote escaped file '{}' outside extraction directory",
            parent
                .join(&world.project_state.traversal_escape_filename)
                .display()
        )));
    }
    Ok(())
}

// ── Built-In Sample Project Persistence & Portable Archiving ─────────────────────────────────────

fn given_builtin_sample_project_with_part_and_fixture(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let suffix = world.rng.u32_range("builtin_sample_suffix", 100, 999);
    let sample_id = SampleId::ReachMeasureBosses;
    let raw_bytes = sample_id
        .generate_asset_bytes()
        .map_err(|e| StepError::Execution(format!("generate built-in sample STEP: {e}")))?
        .ok_or_else(|| StepError::Execution("ReachMeasureBosses missing STEP bytes".to_string()))?;
    let sha = compute_sha256_hex(&raw_bytes);
    let doc = crate::steps::common::load_step_doc(sample_id.spec().default_filename, &raw_bytes)?;
    let topo = TopologyGraph::build(&doc);
    let starter = default_starter_tool_library();

    let mut project = sample_id
        .build_project(&SampleBuildContext {
            doc: Some(&doc),
            topo: Some(&topo),
            asset_path: None,
            sha256_hex: &sha,
            available_tools: &starter.tools,
            empty_project: false,
        })
        .map_err(|e| StepError::Execution(format!("build built-in sample project: {e}")))?;
    project.project_name = format!("Built-In Reach & Stop Block {suffix}");

    // Save ONLY the standalone `.chip.toml` manifest into a clean directory with zero sidecar CAD files.
    let src_dir = alloc_temp_dir(world, "bdd_builtin_sample_src")?;
    project
        .save_to_path(&src_dir.join("job.chip.toml"))
        .map_err(|e| StepError::Execution(format!("save built-in sample source manifest: {e}")))?;

    world.install_project(project.clone());
    world.cad_doc = Some(doc);
    world.cad_revision = 1;
    world.primary_model_bytes = None;
    world.project_state.builtin_sample_active = true;
    world.project_state.bundle_src_dir = Some(src_dir);
    world.project_state.bundle_src_project = Some(project);
    world.project_state.active_validation_dir = None;
    Ok(())
}

fn given_reloaded_builtin_sample_project_with_part_and_fixture(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    given_builtin_sample_project_with_part_and_fixture(world)?;
    when_save_and_reload_project(world)
}

fn then_reloaded_project_restores_part_and_fixture_geometry(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let reloaded = world
        .project_state
        .reloaded_project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("reloaded_project".to_string()))?;
    let reloaded_dir = world
        .project_state
        .reloaded_project_dir
        .as_deref()
        .ok_or_else(|| StepError::MissingState("reloaded_project_dir".to_string()))?;

    let part_models: Vec<&ModelEntry> = reloaded
        .models
        .iter()
        .filter(|m| m.role == ModelRole::Part)
        .collect();
    let fixture_models: Vec<&ModelEntry> = reloaded
        .models
        .iter()
        .filter(|m| m.role == ModelRole::Fixture)
        .collect();
    if part_models.is_empty() || fixture_models.is_empty() {
        return Err(StepError::Assertion(format!(
            "reloaded built-in sample must contain both part ({}) and fixture ({}) model entries",
            part_models.len(),
            fixture_models.len()
        )));
    }
    for m in &reloaded.models {
        if !is_builtin_sample_uri(&m.path) {
            return Err(StepError::Assertion(format!(
                "expected builtin://sample/... URI on reloaded model '{}', got '{}'",
                m.id, m.path
            )));
        }
    }

    // Confirm no loose CAD/mesh files were written alongside the saved `.chip.toml`.
    let sidecar_files: Vec<PathBuf> = std::fs::read_dir(reloaded_dir)
        .map_err(|e| StepError::Execution(format!("read reloaded dir: {e}")))?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .and_then(|s| s.to_str())
                .is_some_and(|ext| matches!(ext, "step" | "stp" | "stl" | "obj" | "3mf"))
        })
        .collect();
    if !sidecar_files.is_empty() {
        return Err(StepError::Assertion(format!(
            "standalone saved .chip.toml directory should not require sidecar CAD files, found: {sidecar_files:?}"
        )));
    }

    let part_doc = load_primary_cad_for_project(reloaded, Some(reloaded_dir))
        .map_err(|e| StepError::Assertion(format!("reloaded part geometry failed to load: {e}")))?;
    if !part_doc.has_3d_geometry() {
        return Err(StepError::Assertion(
            "reloaded built-in sample part CAD has no 3D geometry".to_string(),
        ));
    }

    let fixture_docs = reloaded.load_fixture_cad_documents(Some(reloaded_dir));
    for fm in &fixture_models {
        let Some(fdoc) = fixture_docs.get(&fm.id) else {
            return Err(StepError::Assertion(format!(
                "reloaded built-in fixture '{}' ('{}') did not restore CAD geometry",
                fm.id, fm.path
            )));
        };
        if !fdoc.has_3d_geometry() {
            return Err(StepError::Assertion(format!(
                "reloaded built-in fixture '{}' has no 3D geometry",
                fm.id
            )));
        }
    }

    // Also verify every Setup ImportedModel fixture resolves cleanly via `ProjectQuery::InspectSetup`.
    let session = ProjectSession::new(reloaded.clone());
    let qctx = QueryContext::empty().with_primary_cad(&part_doc);
    for (setup_idx, setup) in reloaded.setups.iter().enumerate() {
        let outcome = session
            .query(ProjectQuery::InspectSetup { setup_idx }, &qctx)
            .map_err(|e| StepError::Assertion(format!("inspect setup '{}': {e}", setup.name)))?;
        let QueryOutcome::SetupInspection(insp) = outcome else {
            return Err(StepError::Assertion(
                "unexpected query outcome for InspectSetup".to_string(),
            ));
        };
        let imported_count = setup
            .fixtures
            .iter()
            .filter(|f| f.enabled && matches!(f.kind, FixtureKind::ImportedModel { .. }))
            .count();
        if imported_count == 0 || insp.enabled_fixture_count < imported_count {
            return Err(StepError::Assertion(format!(
                "setup '{}' expected >= {imported_count} resolved imported fixture(s), got {}",
                setup.name, insp.enabled_fixture_count
            )));
        }
    }
    Ok(())
}

pub(crate) fn then_project_validation_succeeds_with_zero_errors(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let report = world
        .cam_2d
        .validation_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("validation_report".to_string()))?;
    if !report.is_valid() {
        return Err(StepError::Assertion(format!(
            "expected project validation to succeed with 0 errors, got {} error(s): {:?}",
            report.error_count(),
            report.diagnostics
        )));
    }
    Ok(())
}

fn then_every_setup_operation_produces_valid_toolpath(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let active_ops: Vec<(usize, String, String)> = {
        let project = world
            .project
            .as_ref()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let setup = project
            .setups
            .get(setup_idx)
            .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx}")))?;
        setup
            .operations
            .iter()
            .enumerate()
            .filter(|(_, op)| !op.suppressed)
            .map(|(idx, op)| (idx, op.name.clone(), op.id.clone()))
            .collect()
    };
    if active_ops.is_empty() {
        return Err(StepError::Assertion(
            "expected at least one non-suppressed operation in setup".to_string(),
        ));
    }
    for (op_idx, op_name, op_id) in active_ops {
        let rep = world
            .query_with_driver(|drv, env| drv.query_toolpath_summary(env, setup_idx, Some(op_idx)))?
            .map_err(|e| {
                StepError::Assertion(format!(
                    "operation '{op_name}' ({op_id}) did not produce a valid toolpath: {e}"
                ))
            })?;
        if rep.operations.first().is_none_or(|o| o.segment_count == 0) {
            return Err(StepError::Assertion(format!(
                "operation '{op_name}' ({op_id}) produced an empty toolpath"
            )));
        }
    }
    Ok(())
}

fn then_unpacked_chipz_contains_concrete_part_and_fixture_files(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let roundtrip = world
        .project_state
        .bundle_roundtrip
        .as_ref()
        .ok_or_else(|| StepError::MissingState("bundle_roundtrip".to_string()))?;
    let unpacked = &roundtrip.unpacked_project;
    let part_models: Vec<&ModelEntry> = unpacked
        .models
        .iter()
        .filter(|m| m.role == ModelRole::Part)
        .collect();
    let fixture_models: Vec<&ModelEntry> = unpacked
        .models
        .iter()
        .filter(|m| m.role == ModelRole::Fixture)
        .collect();
    if part_models.is_empty() || fixture_models.is_empty() {
        return Err(StepError::Assertion(format!(
            "unpacked .chipz bundle must preserve part ({}) and fixture ({}) model entries",
            part_models.len(),
            fixture_models.len()
        )));
    }
    if roundtrip.model_count < unpacked.models.len() {
        return Err(StepError::Assertion(format!(
            "expected >= {} concrete model files in unpacked bundle, got {}",
            unpacked.models.len(),
            roundtrip.model_count
        )));
    }
    for m in &unpacked.models {
        if is_builtin_asset_uri(&m.path) {
            return Err(StepError::Assertion(format!(
                "unpacked .chipz model '{}' still references builtin URI '{}' instead of concrete file",
                m.id, m.path
            )));
        }
        let concrete_path = roundtrip.extract_dir.join(&m.path);
        let meta = std::fs::metadata(&concrete_path).map_err(|e| {
            StepError::Assertion(format!(
                "expected concrete geometry file '{}' on disk in unpacked bundle: {e}",
                concrete_path.display()
            ))
        })?;
        if !meta.is_file() || meta.len() == 0 {
            return Err(StepError::Assertion(format!(
                "concrete geometry file '{}' in unpacked bundle is empty",
                concrete_path.display()
            )));
        }
    }
    let part_doc = load_primary_cad_for_project(unpacked, Some(&roundtrip.extract_dir))
        .map_err(|e| StepError::Assertion(format!("load unpacked part geometry: {e}")))?;
    if !part_doc.has_3d_geometry() {
        return Err(StepError::Assertion(
            "unpacked part geometry has no 3D geometry".to_string(),
        ));
    }
    let fix_docs = unpacked.load_fixture_cad_documents(Some(&roundtrip.extract_dir));
    for fm in &fixture_models {
        if !fix_docs.get(&fm.id).is_some_and(|d| d.has_3d_geometry()) {
            return Err(StepError::Assertion(format!(
                "unpacked fixture '{}' failed to load concrete 3D geometry from disk",
                fm.id
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn negative_persistence_and_invalid_load_assertions_reject_drift_and_wrong_errors() {
        let orig = ProjectDocument::new("Original");
        let mut altered = orig.clone();
        altered.project_name = "Changed".to_string();

        assert!(matches!(
            verify_project_roundtrip_deterministic(&orig, &altered, "a", "a"),
            Err(StepError::Assertion(_))
        ));
        assert!(matches!(
            verify_project_roundtrip_deterministic(&orig, &orig, "toml_v1", "toml_v2"),
            Err(StepError::Assertion(_))
        ));

        let wrong_schema = ProjectIoError::UnsupportedSchema {
            found: 99,
            supported: ProjectDocument::CURRENT_SCHEMA_VERSION,
        };
        assert!(matches!(
            verify_invalid_project_load_errors(None, Some(&wrong_schema), 99),
            Err(StepError::Assertion(_))
        ));
        assert!(matches!(
            verify_invalid_project_load_errors(Some(&wrong_schema), Some(&wrong_schema), 99),
            Err(StepError::Assertion(_))
        ));
    }

    #[test]
    fn negative_cad_diagnostics_and_chipz_security_assertions_reject_missing_checks() {
        let empty = ProjectValidationReport::default();
        assert!(matches!(
            verify_modified_and_missing_cad_diagnostics(&empty, &empty),
            Err(StepError::Assertion(_))
        ));

        let unsafe_err = BundleError::UnsafeEntryPath {
            entry_path: "../evil.txt".to_string(),
        };
        assert!(matches!(
            verify_unsafe_chipz_rejections(
                None,
                Some(&unsafe_err),
                Path::new("/tmp/nonexistent"),
                "evil.txt"
            ),
            Err(StepError::Assertion(_))
        ));
        assert!(matches!(
            verify_unsafe_chipz_rejections(
                Some(&unsafe_err),
                None,
                Path::new("/tmp/nonexistent"),
                "evil.txt"
            ),
            Err(StepError::Assertion(_))
        ));
    }
}
