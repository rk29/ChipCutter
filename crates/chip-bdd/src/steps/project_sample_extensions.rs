//! Built-in Welcome Gallery sample extensions, empty starter mode, alias/invalid slug handling,
//! and `builtin://sample/...` URI security rejection BDD steps:
//! - `behavior/project/builtin_sample_gallery_extensions.feature`
//! - `behavior/project/builtin_sample_uri_security.feature`

use std::{fs, path::PathBuf};

use chip_demos::SampleId;
use chip_project::{
    ModelEntry, ProjectDocument, ProjectValidationReport, TempExtractGuard,
    create_private_temp_extract_dir,
};

use crate::{
    driver::{DriverBuiltinUriLoadOutcome, DriverLoadedSample},
    registry::{StepError, StepRegistry},
    steps::params::{BuiltinUriFault, ExtendedGallerySample},
    world::BddWorld,
};

/// Scenario state for extended gallery samples and `builtin://` URI security scenarios.
#[derive(Default)]
pub struct SampleExtensionsState {
    pub temp_guards: Vec<TempExtractGuard>,
    pub empty_starter_sample: Option<DriverLoadedSample>,
    pub alias_loaded_sample: Option<(SampleId, DriverLoadedSample)>,
    pub invalid_slug_error: Option<String>,
    pub builtin_uri_proj_path: Option<PathBuf>,
    pub builtin_uri_load_outcome: Option<DriverBuiltinUriLoadOutcome>,
}

impl SampleExtensionsState {
    #[must_use]
    pub fn clone_pure_snapshot(&self) -> Option<Self> {
        if !self.temp_guards.is_empty() {
            return None;
        }
        Some(Self {
            temp_guards: Vec::new(),
            empty_starter_sample: self.empty_starter_sample.clone(),
            alias_loaded_sample: self.alias_loaded_sample.clone(),
            invalid_slug_error: self.invalid_slug_error.clone(),
            builtin_uri_proj_path: self.builtin_uri_proj_path.clone(),
            builtin_uri_load_outcome: self.builtin_uri_load_outcome.clone(),
        })
    }
}

fn sample_id_for_gallery_param(sample: ExtendedGallerySample) -> SampleId {
    match sample {
        ExtendedGallerySample::SheetNestingSharedTabs => SampleId::SheetNestingSharedTabs,
        ExtendedGallerySample::MirroredPairBrackets => SampleId::MirroredPairBrackets,
        ExtendedGallerySample::BatchRectangularArray => SampleId::BatchRectangularArray,
        ExtendedGallerySample::PolarRadialArray => SampleId::PolarRadialArray,
        ExtendedGallerySample::VerticalWallBarRounding => SampleId::VerticalWallBarRounding,
        ExtendedGallerySample::StlPrismatic25d => SampleId::StlPrismatic25d,
        ExtendedGallerySample::MultiFeatureBracketTilted => SampleId::MultiFeatureBracketTilted,
    }
}

fn unsafe_uri_for_fault(fault: BuiltinUriFault) -> &'static str {
    match fault {
        BuiltinUriFault::Malformed => "builtin://other/foo/bar.step",
        BuiltinUriFault::PathTraversal => "builtin://sample/../secret.step",
        BuiltinUriFault::MultiSlash => {
            "builtin://sample/cam-torture/sub/sample_cam_torture_block.step"
        }
        BuiltinUriFault::UnregisteredSample => "builtin://sample/unknown-slug/part.step",
    }
}

pub fn register(reg: &mut StepRegistry) {
    // ── builtin_sample_gallery_extensions.feature ─────────────────────────────────────────────
    reg.when_param(
        "I open the {sample:ExtendedGallerySample} built-in gallery sample project",
        |world, sample: ExtendedGallerySample| {
            let sample_id = sample_id_for_gallery_param(sample);
            let loaded = world.driver.load_builtin_sample(sample_id)?;
            world.mark_driver_exercised();
            world
                .project_state
                .p44_m4
                .opened_samples
                .push((sample_id, loaded));
            Ok(())
        },
    );
    reg.when_param(
        "I open the {sample:ExtendedGallerySample} built-in gallery sample in empty starter mode",
        |world, sample: ExtendedGallerySample| {
            let sample_id = sample_id_for_gallery_param(sample);
            let loaded = world
                .driver
                .load_builtin_sample_by_slug(sample_id.canonical_slug(), true)?
                .map_err(|e| {
                    StepError::Execution(format!(
                        "opening empty starter sample '{}' failed: {e}",
                        sample_id.canonical_slug()
                    ))
                })?;
            world.mark_driver_exercised();
            world.project_state.sample_ext.empty_starter_sample = Some(loaded.clone());
            world
                .project_state
                .p44_m4
                .opened_samples
                .push((sample_id, loaded));
            Ok(())
        },
    );
    reg.when_param(
        "I open the {sample:ExtendedGallerySample} built-in gallery sample by its documented alias",
        |world, sample: ExtendedGallerySample| {
            let sample_id = sample_id_for_gallery_param(sample);
            let alias = require_exec!(
                sample_id.spec().aliases.first().copied(),
                "sample '{}' has no documented alias",
                sample_id.canonical_slug()
            );
            world.record_observation("sample_alias_used", alias.to_string());
            let loaded = world
                .driver
                .load_builtin_sample_by_slug(alias, false)?
                .map_err(|e| {
                    StepError::Execution(format!("opening sample alias '{alias}' failed: {e}"))
                })?;
            world.mark_driver_exercised();
            world.project_state.sample_ext.alias_loaded_sample = Some((sample_id, loaded));
            Ok(())
        },
    );
    reg.when(
        "I attempt to open a built-in sample with an invalid slug",
        |world| {
            let res = world
                .driver
                .load_builtin_sample_by_slug("nonexistent-gallery-sample-slug", false)?;
            world.mark_driver_exercised();
            world.project_state.sample_ext.invalid_slug_error = res.err();
            Ok(())
        },
    );
    reg.then(
        "the opened built-in gallery sample validates with zero errors and zero warnings",
        then_opened_gallery_sample_validates_zero_errors_warnings,
    );
    reg.then(
        "the opened empty starter sample preserves its setup and stock with zero operations",
        then_slot!(project_state.sample_ext.empty_starter_sample => verify_empty_starter_sample_zero_ops),
    );
    reg.then_param(
        "the opened alias sample matches the canonical {sample:ExtendedGallerySample} catalog entry",
        |world, sample: ExtendedGallerySample| {
            let expected_id = sample_id_for_gallery_param(sample);
            let (actual_id, loaded) =
                require_state!(world.project_state.sample_ext.alias_loaded_sample.as_ref());
            verify_alias_sample_matches_canonical(*actual_id, loaded, expected_id)
        },
    );
    reg.then(
        "opening the invalid sample slug reports an unrecognized sample error",
        |world| {
            verify_invalid_sample_slug_rejected(
                world.project_state.sample_ext.invalid_slug_error.as_deref(),
            )
        },
    );

    // ── builtin_sample_uri_security.feature ───────────────────────────────────────────────────
    reg.given_param(
        "a project file on disk referencing a {fault:BuiltinUriFault} built-in sample URI",
        given_project_referencing_unsafe_builtin_uri,
    );
    reg.when(
        "I attempt to load the built-in sample URI project",
        |world| {
            let path = require_state!(world.project_state.sample_ext.builtin_uri_proj_path.clone());
            let outcome = world.driver.probe_builtin_uri_project_load(&path)?;
            world.mark_driver_exercised();
            world.project_state.sample_ext.builtin_uri_load_outcome = Some(outcome);
            Ok(())
        },
    );
    reg.then_param(
        "loading the built-in sample URI project rejects with a {fault:BuiltinUriFault} error",
        |world, fault: BuiltinUriFault| {
            let outcome = require_state!(
                world
                    .project_state
                    .sample_ext
                    .builtin_uri_load_outcome
                    .as_ref()
            );
            verify_builtin_uri_rejected(outcome, fault)
        },
    );
    reg.then(
        "the rejected built-in sample URI project has zero loaded models",
        then_slot!(project_state.sample_ext.builtin_uri_load_outcome => verify_builtin_uri_zero_loaded_models),
    );
}

fn given_project_referencing_unsafe_builtin_uri(
    world: &mut BddWorld,
    fault: BuiltinUriFault,
) -> Result<(), StepError> {
    let dir = create_private_temp_extract_dir("bdd_builtin_uri_sec")
        .map_err(|e| StepError::Execution(format!("create builtin URI temp dir: {e}")))?;
    world
        .project_state
        .sample_ext
        .temp_guards
        .push(TempExtractGuard::new(dir.clone()));

    let uri = unsafe_uri_for_fault(fault);
    let mut proj = ProjectDocument::new("Unsafe Builtin URI Probe");
    proj.models.push(ModelEntry::new("model_unsafe", uri, ""));
    let proj_path = dir.join("unsafe_builtin_uri.chip.toml");
    let toml_text = proj
        .to_toml_string()
        .map_err(|e| StepError::Execution(format!("serialize builtin URI project: {e}")))?;
    fs::write(&proj_path, toml_text)
        .map_err(|e| StepError::Execution(format!("write builtin URI project: {e}")))?;

    world.record_observation("unsafe_builtin_uri", uri.to_string());
    world.project_state.sample_ext.builtin_uri_proj_path = Some(proj_path);
    world.project_state.sample_ext.builtin_uri_load_outcome = None;
    Ok(())
}

fn then_opened_gallery_sample_validates_zero_errors_warnings(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let (slug, project, proj_dir, cad_doc, model_bytes) = {
        let (sid, loaded) = require_state!(
            world.project_state.p44_m4.opened_samples.last(),
            "opened built-in gallery sample"
        );
        (
            sid.canonical_slug().to_string(),
            loaded.project.clone(),
            loaded.project_dir.clone(),
            loaded.cad_doc.clone(),
            loaded.model_bytes.clone(),
        )
    };
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let cad_opt = cad_doc.has_3d_geometry().then_some(&cad_doc);
    let report =
        world
            .driver
            .validate_project(&project, proj_dir.as_deref(), cad_opt, model_ref, None)?;
    world.mark_driver_exercised();
    verify_gallery_sample_zero_errors_and_warnings(&slug, &report)
}

// ── Pure Read-Only Verifiers (backed by deterministic negative unit tests) ───────────────────────

/// Verifies an opened built-in gallery sample passes validation with zero errors and zero warnings.
pub fn verify_gallery_sample_zero_errors_and_warnings(
    slug: &str,
    report: &ProjectValidationReport,
) -> Result<(), StepError> {
    ensure_step!(
        report.error_count() == 0,
        "built-in gallery sample '{slug}' failed validation with {} error(s): {:?}",
        report.error_count(),
        report.diagnostics
    );
    ensure_step!(
        report.warning_count() == 0,
        "built-in gallery sample '{slug}' emitted {} validation warning(s): {:?}",
        report.warning_count(),
        report.diagnostics
    );
    Ok(())
}

/// Verifies an empty starter sample preserves at least one setup, valid stock/CAD geometry, and
/// strictly zero operations across all setups.
pub fn verify_empty_starter_sample_zero_ops(loaded: &DriverLoadedSample) -> Result<(), StepError> {
    ensure_step!(
        !loaded.project.setups.is_empty(),
        "empty starter sample lost its default setup"
    );
    let total_ops: usize = loaded
        .project
        .setups
        .iter()
        .map(|s| s.operations.len())
        .sum();
    ensure_step!(
        total_ops == 0,
        "empty starter sample expected 0 operations, got {total_ops}"
    );
    ensure_step!(
        !loaded.project.models.is_empty() && loaded.cad_doc.has_3d_geometry(),
        "empty starter sample expected loaded 3D model geometry, got models={}, has_3d={}",
        loaded.project.models.len(),
        loaded.cad_doc.has_3d_geometry()
    );
    Ok(())
}

/// Verifies a sample opened via a documented alias resolves to `expected_id` with its setups,
/// operations, and expected 3D asset filename intact.
pub fn verify_alias_sample_matches_canonical(
    actual_id: SampleId,
    loaded: &DriverLoadedSample,
    expected_id: SampleId,
) -> Result<(), StepError> {
    ensure_step!(
        actual_id == expected_id,
        "alias resolved to {:?}, expected {:?}",
        actual_id,
        expected_id
    );
    ensure_step!(
        !loaded.project.setups.is_empty(),
        "alias-loaded sample '{}' has zero setups",
        expected_id.canonical_slug()
    );
    let total_ops: usize = loaded
        .project
        .setups
        .iter()
        .map(|s| s.operations.len())
        .sum();
    ensure_step!(
        total_ops > 0,
        "alias-loaded sample '{}' expected >= 1 operation, got 0",
        expected_id.canonical_slug()
    );
    let expected_fname = expected_id.spec().default_filename;
    let matches_asset = loaded
        .project
        .models
        .iter()
        .any(|m| m.path.ends_with(expected_fname));
    ensure_step!(
        matches_asset,
        "alias-loaded sample '{}' missing canonical asset '{expected_fname}' in {:?}",
        expected_id.canonical_slug(),
        loaded
            .project
            .models
            .iter()
            .map(|m| m.path.as_str())
            .collect::<Vec<_>>()
    );
    Ok(())
}

/// Verifies attempting to open an invalid sample slug returned a descriptive unknown/invalid slug error.
pub fn verify_invalid_sample_slug_rejected(err: Option<&str>) -> Result<(), StepError> {
    let msg = require_step!(
        err,
        "expected unrecognized sample slug to be rejected, but opening succeeded"
    );
    let low = msg.to_ascii_lowercase();
    ensure_step!(
        low.contains("unknown") || low.contains("invalid") || low.contains("unrecognized"),
        "invalid sample slug error lacks clear rejection reason: '{msg}'"
    );
    Ok(())
}

/// Verifies loading a project with an unsafe `builtin://` URI reported a specific URI rejection error.
pub fn verify_builtin_uri_rejected(
    outcome: &DriverBuiltinUriLoadOutcome,
    fault: BuiltinUriFault,
) -> Result<(), StepError> {
    let msg = require_step!(
        outcome.rejected_error.as_deref(),
        "expected {fault:?} built-in URI project load to fail, but it reported no error"
    );
    let low = msg.to_ascii_lowercase();
    let expected_uri = unsafe_uri_for_fault(fault).to_ascii_lowercase();
    let has_uri_reason = low.contains("builtin://")
        || low.contains("built-in")
        || low.contains("unregistered")
        || low.contains("invalid")
        || low.contains(&expected_uri);
    ensure_step!(
        has_uri_reason,
        "{fault:?} built-in URI rejection lacks URI security detail: '{msg}'"
    );
    Ok(())
}

define_capture_verifiers! {
    /// Verifies a rejected `builtin://` URI project loaded zero CAD models.
    pub fn verify_builtin_uri_zero_loaded_models(outcome: &DriverBuiltinUriLoadOutcome) =>
        outcome.loaded_model_count == 0,
        "expected 0 loaded models for rejected built-in URI project, got {}",
        outcome.loaded_model_count;
}
