//! Domain 6B BDD steps: project persistence, deterministic round-trip, legacy schema migration,
//! corrupted/future-version error handling, CAD file disk verification, and portable `.chipz`
//! bundle packing, unpacking, and security rejection.

#[cfg(test)]
use std::path::Path;
use std::path::PathBuf;

use chip_cad::{CadKernel, MonstertruckKernel};
use chip_cam::{FixtureBody, Operation, OperationKind, Setup, WorkOffsetSlot};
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
    DiagnosticSeverity, ModelEntry, ProjectDocument, ProjectValidationReport, TempExtractGuard,
    compute_sha256_hex, create_private_temp_extract_dir, validate_project,
};
use chip_sketch::{RectAnchorMode, SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::default_starter_tool_library;

use crate::{
    driver::{DriverBundleRoundtripOutcome, DriverProjectOpenOutcome, DriverUnsafeBundleError},
    registry::{StepError, StepRegistry},
    steps::cad::build_parametric_plate_step,
    world::BddWorld,
};

/// Project persistence and bundle state carried on [`BddWorld`].
#[derive(Default)]
pub struct ProjectState {
    pub temp_guards: Vec<TempExtractGuard>,

    // Scenario 9: save/reload round-trip
    pub saved_toml: String,
    pub reloaded_project: Option<ProjectDocument>,
    pub resaved_toml: String,

    // Scenario 10: legacy migration
    pub legacy_path: Option<PathBuf>,
    pub legacy_source_version: u32,
    pub legacy_expected_project: Option<ProjectDocument>,
    pub legacy_loaded_project: Option<ProjectDocument>,

    // Scenario 11: corrupted & future-version files
    pub corrupt_path: Option<PathBuf>,
    pub future_path: Option<PathBuf>,
    pub future_version_written: u32,
    pub corrupt_open_outcome: Option<DriverProjectOpenOutcome>,
    pub future_open_outcome: Option<DriverProjectOpenOutcome>,

    // Scenario 12: CAD changed vs missing validation
    pub modified_cad_dir: Option<PathBuf>,
    pub modified_cad_project: Option<ProjectDocument>,
    pub missing_cad_dir: Option<PathBuf>,
    pub missing_cad_project: Option<ProjectDocument>,
    pub modified_cad_report: Option<ProjectValidationReport>,
    pub missing_cad_report: Option<ProjectValidationReport>,

    // Scenario 13: portable `.chipz` bundle round-trip
    pub bundle_src_dir: Option<PathBuf>,
    pub bundle_src_project: Option<ProjectDocument>,
    pub bundle_custom_post_id: String,
    pub bundle_custom_post_decimals: usize,
    pub bundle_custom_machine_id: String,
    pub bundle_custom_machine_x_travel_mm: f64,
    pub bundle_roundtrip: Option<DriverBundleRoundtripOutcome>,

    // Scenario 14: corrupted & path-traversal `.chipz` rejection
    pub corrupt_chipz_path: Option<PathBuf>,
    pub traversal_chipz_path: Option<PathBuf>,
    pub traversal_escape_filename: String,
    pub traversal_extract_dir: Option<PathBuf>,
    pub corrupt_unpack_err: Option<DriverUnsafeBundleError>,
    pub traversal_unpack_err: Option<DriverUnsafeBundleError>,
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
    reg.then(
        "the reloaded project preserves all models, sketches, setups, fixtures, and tools with identical deterministic output",
        then_verify_project_persistence_roundtrip,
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

    reg.given(
        "a corrupted project file and a project file from an unsupported future format version",
        given_corrupted_and_future_project_files,
    );
    reg.when(
        "I attempt to open both invalid project files",
        when_attempt_open_invalid_project_files,
    );
    reg.then(
        "opening the corrupted project file fails with a parse error and opening the future format version fails with an unsupported version error",
        then_verify_invalid_project_load_errors,
    );

    reg.given(
        "a saved project whose referenced CAD file was modified on disk and a saved project whose referenced CAD file is missing",
        given_modified_and_missing_cad_projects,
    );
    reg.when(
        "I validate both saved projects from disk",
        when_validate_modified_and_missing_cad_projects,
    );
    reg.then(
        "project validation warns about the modified CAD file and reports an error for the missing CAD file",
        then_verify_modified_and_missing_cad_diagnostics,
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
        "the unpacked bundle preserves the CAD model, sketch, custom post-processor profile, and custom machine profile and passes project validation",
        then_verify_unpacked_chipz_bundle,
    );

    reg.given(
        "a corrupted portable .chipz bundle and a portable .chipz bundle containing an unsafe path-traversal entry",
        given_corrupted_and_path_traversal_chipz_bundles,
    );
    reg.when(
        "I attempt to unpack both unsafe portable .chipz bundles",
        when_attempt_unpack_unsafe_chipz_bundles,
    );
    reg.then(
        "unpacking the corrupted bundle fails with an archive error and unpacking the path-traversal bundle is rejected without writing outside the extraction directory",
        then_verify_unsafe_chipz_rejections,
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

// ── Scenario 9: Save & Reload deterministic round-trip ──────────────────────────────────────────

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

    world.project = Some(project);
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
    world.project_state.reloaded_project = Some(reloaded);
    world.project_state.resaved_toml = resaved_toml;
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
    orig_sorted.sort_tools_deterministically();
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

// ── Scenario 10: Legacy project migration ───────────────────────────────────────────────────────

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

// ── Scenario 11: Corrupted & unsupported future project versions ────────────────────────────────

fn given_corrupted_and_future_project_files(world: &mut BddWorld) -> Result<(), StepError> {
    let future_delta = world.rng.u32_range("future_schema_delta", 1, 50);
    let future_ver = ProjectDocument::CURRENT_SCHEMA_VERSION + future_delta;
    let dir = alloc_temp_dir(world, "bdd_proj_invalid")?;

    let corrupt_path = dir.join("corrupted.chip.toml");
    std::fs::write(
        &corrupt_path,
        "schema_version = 3\nproject_name = \"Truncated\n[[setups]\n",
    )
    .map_err(|e| StepError::Execution(format!("write corrupt project: {e}")))?;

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

    world.project_state.corrupt_path = Some(corrupt_path);
    world.project_state.future_path = Some(future_path);
    world.project_state.future_version_written = future_ver;
    Ok(())
}

fn when_attempt_open_invalid_project_files(world: &mut BddWorld) -> Result<(), StepError> {
    let corrupt_path = world
        .project_state
        .corrupt_path
        .clone()
        .ok_or_else(|| StepError::MissingState("corrupt_path".to_string()))?;
    let future_path = world
        .project_state
        .future_path
        .clone()
        .ok_or_else(|| StepError::MissingState("future_path".to_string()))?;

    let corrupt_outcome = world.driver.open_project_file(&corrupt_path)?;
    let future_outcome = world.driver.open_project_file(&future_path)?;
    world.mark_driver_exercised();

    world.project_state.corrupt_open_outcome = Some(corrupt_outcome);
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

fn then_verify_invalid_project_load_errors(world: &mut BddWorld) -> Result<(), StepError> {
    match world.project_state.corrupt_open_outcome.as_ref() {
        Some(DriverProjectOpenOutcome::ParseError(msg)) if !msg.trim().is_empty() => {}
        other => {
            return Err(StepError::Assertion(format!(
                "corrupted project file must fail with parse error, got {other:?}"
            )));
        }
    }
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

// ── Scenario 12: CAD modified on disk (warning) vs missing on disk (error) ─────────────────────

fn given_modified_and_missing_cad_projects(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("cad_check_x_mm", 44.0, 68.0, 4.0);
    let ly = world.rng.f64_step("cad_check_y_mm", 32.0, 52.0, 4.0);
    let lz = world.rng.f64_step("cad_check_z_mm", 10.0, 16.0, 2.0);
    let delta_x = world.rng.f64_step("cad_check_delta_x_mm", 4.0, 12.0, 2.0);

    // Project A: CAD file modified on disk after saving project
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

    // Project B: CAD file missing on disk
    let dir_miss = alloc_temp_dir(world, "bdd_cad_missing")?;
    let mut proj_miss = ProjectDocument::new("Missing CAD Project");
    proj_miss
        .models
        .push(ModelEntry::new("model_b", "nonexistent_part.step", &sha_v1));
    proj_miss
        .save_to_path(&dir_miss.join("job_b.chip.toml"))
        .map_err(|e| StepError::Execution(format!("save missing CAD project: {e}")))?;

    world.project_state.modified_cad_dir = Some(dir_mod);
    world.project_state.modified_cad_project = Some(proj_mod);
    world.project_state.missing_cad_dir = Some(dir_miss);
    world.project_state.missing_cad_project = Some(proj_miss);
    Ok(())
}

fn when_validate_modified_and_missing_cad_projects(world: &mut BddWorld) -> Result<(), StepError> {
    let proj_mod = world
        .project_state
        .modified_cad_project
        .clone()
        .ok_or_else(|| StepError::MissingState("modified_cad_project".to_string()))?;
    let dir_mod = world
        .project_state
        .modified_cad_dir
        .clone()
        .ok_or_else(|| StepError::MissingState("modified_cad_dir".to_string()))?;
    let proj_miss = world
        .project_state
        .missing_cad_project
        .clone()
        .ok_or_else(|| StepError::MissingState("missing_cad_project".to_string()))?;
    let dir_miss = world
        .project_state
        .missing_cad_dir
        .clone()
        .ok_or_else(|| StepError::MissingState("missing_cad_dir".to_string()))?;

    let rep_mod = world
        .driver
        .validate_project(&proj_mod, Some(&dir_mod), None, None, None)?;
    let rep_miss = world
        .driver
        .validate_project(&proj_miss, Some(&dir_miss), None, None, None)?;
    world.mark_driver_exercised();

    world.project_state.modified_cad_report = Some(rep_mod);
    world.project_state.missing_cad_report = Some(rep_miss);
    Ok(())
}

/// Verifies modified CAD triggers a Warning (`changed on disk`) and missing CAD triggers an Error
/// (`cannot read model file`). Exposed publicly for negative unit testing.
pub fn verify_modified_and_missing_cad_diagnostics(
    mod_report: &ProjectValidationReport,
    miss_report: &ProjectValidationReport,
) -> Result<(), StepError> {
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

fn then_verify_modified_and_missing_cad_diagnostics(world: &mut BddWorld) -> Result<(), StepError> {
    let mod_rep = world
        .project_state
        .modified_cad_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("modified_cad_report".to_string()))?;
    let miss_rep = world
        .project_state
        .missing_cad_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("missing_cad_report".to_string()))?;
    verify_modified_and_missing_cad_diagnostics(mod_rep, miss_rep)
}

// ── Scenario 13: Portable `.chipz` pack & unpack ────────────────────────────────────────────────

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

    let val = validate_project(
        &roundtrip.unpacked_project,
        Some(&roundtrip.extract_dir),
        Some(&cad_doc),
    );
    if !val.is_valid() {
        return Err(StepError::Assertion(format!(
            "unpacked portable bundle failed project validation: {:?}",
            val.diagnostics
        )));
    }
    Ok(())
}

// ── Scenario 14: Corrupted & path-traversal `.chipz` rejection ──────────────────────────────────

fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFF_u32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// Builds a minimal valid uncompressed (STORED) ZIP archive from `(entry_name, bytes)` pairs.
/// Used strictly for Rule 7 external malformed/zip-slip archive security testing.
fn build_stored_zip_bytes(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central_dir = Vec::new();

    for &(name, data) in entries {
        let local_offset = out.len() as u32;
        let name_bytes = name.as_bytes();
        let crc = crc32_ieee(data);
        let size = data.len() as u32;

        // Local file header (30 bytes + filename + data)
        out.extend_from_slice(&0x0403_4b50_u32.to_le_bytes());
        out.extend_from_slice(&20_u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0_u16.to_le_bytes()); // flags
        out.extend_from_slice(&0_u16.to_le_bytes()); // method = STORED
        out.extend_from_slice(&0_u16.to_le_bytes()); // mod time
        out.extend_from_slice(&0_u16.to_le_bytes()); // mod date
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes()); // extra len
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        // Central directory header (46 bytes + filename)
        central_dir.extend_from_slice(&0x0201_4b50_u32.to_le_bytes());
        central_dir.extend_from_slice(&20_u16.to_le_bytes()); // version made by
        central_dir.extend_from_slice(&20_u16.to_le_bytes()); // version needed
        central_dir.extend_from_slice(&0_u16.to_le_bytes()); // flags
        central_dir.extend_from_slice(&0_u16.to_le_bytes()); // method = STORED
        central_dir.extend_from_slice(&0_u16.to_le_bytes()); // mod time
        central_dir.extend_from_slice(&0_u16.to_le_bytes()); // mod date
        central_dir.extend_from_slice(&crc.to_le_bytes());
        central_dir.extend_from_slice(&size.to_le_bytes());
        central_dir.extend_from_slice(&size.to_le_bytes());
        central_dir.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        central_dir.extend_from_slice(&0_u16.to_le_bytes()); // extra len
        central_dir.extend_from_slice(&0_u16.to_le_bytes()); // comment len
        central_dir.extend_from_slice(&0_u16.to_le_bytes()); // disk start
        central_dir.extend_from_slice(&0_u16.to_le_bytes()); // internal attrs
        central_dir.extend_from_slice(&0_u32.to_le_bytes()); // external attrs
        central_dir.extend_from_slice(&local_offset.to_le_bytes());
        central_dir.extend_from_slice(name_bytes);
    }

    let cd_offset = out.len() as u32;
    let cd_size = central_dir.len() as u32;
    out.extend_from_slice(&central_dir);

    // End of central directory record (22 bytes)
    let count = entries.len() as u16;
    out.extend_from_slice(&0x0605_4b50_u32.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes()); // disk number
    out.extend_from_slice(&0_u16.to_le_bytes()); // start disk
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes()); // comment len
    out
}

fn given_corrupted_and_path_traversal_chipz_bundles(world: &mut BddWorld) -> Result<(), StepError> {
    let suffix = world.rng.u32_range("zipslip_suffix", 100, 999);
    let dir = alloc_temp_dir(world, "bdd_chipz_unsafe")?;

    let corrupt_path = dir.join("corrupted.chipz");
    std::fs::write(&corrupt_path, b"NOT_A_VALID_CHIPZ_ARCHIVE_PAYLOAD")
        .map_err(|e| StepError::Execution(format!("write corrupt chipz: {e}")))?;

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

    world.project_state.corrupt_chipz_path = Some(corrupt_path);
    world.project_state.traversal_chipz_path = Some(traversal_path);
    world.project_state.traversal_escape_filename = escape_fname;
    Ok(())
}

fn when_attempt_unpack_unsafe_chipz_bundles(world: &mut BddWorld) -> Result<(), StepError> {
    let corrupt_path = world
        .project_state
        .corrupt_chipz_path
        .clone()
        .ok_or_else(|| StepError::MissingState("corrupt_chipz_path".to_string()))?;
    let traversal_path = world
        .project_state
        .traversal_chipz_path
        .clone()
        .ok_or_else(|| StepError::MissingState("traversal_chipz_path".to_string()))?;

    let corrupt_out = alloc_temp_dir(world, "bdd_chipz_corrupt_out")?;
    let traversal_parent = alloc_temp_dir(world, "bdd_chipz_trav_parent")?;
    let traversal_out = traversal_parent.join("sandbox_extract");

    let corrupt_err = world
        .driver
        .attempt_unpack_bundle(&corrupt_path, &corrupt_out)?
        .err();
    let traversal_err = world
        .driver
        .attempt_unpack_bundle(&traversal_path, &traversal_out)?
        .err();
    world.mark_driver_exercised();

    world.project_state.corrupt_unpack_err = corrupt_err;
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

fn then_verify_unsafe_chipz_rejections(world: &mut BddWorld) -> Result<(), StepError> {
    let extract_dir = world
        .project_state
        .traversal_extract_dir
        .as_deref()
        .ok_or_else(|| StepError::MissingState("traversal_extract_dir".to_string()))?;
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
