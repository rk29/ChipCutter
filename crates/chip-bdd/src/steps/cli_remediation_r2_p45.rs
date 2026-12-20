//! Honest CLI subcommand BDD step bindings for:
//! - `behavior/automation/cli_sketch_and_tool_commands.feature`
//! - `behavior/automation/cli_setup_op_workholding_commands.feature`
//! - `behavior/automation/cli_project_pipeline_and_profiles.feature`
//!
//! Routes 100% through `world.driver.cli_run_r2_action(...)` (`CliDriver` executes real
//! `chip_cli::run_from_args(...)`; `InProcess`, `Gui`, and `Mcp` return
//! `StepError::NotApplicableToDriver`).

use crate::{
    driver::remediation_r2_types::*,
    registry::{StepError, StepRegistry},
    steps::params::{
        CliFixtureKind, CliOpStrategyFamily, CliProfileDomain, CliStockMode, CliTransformScope,
        CliWorkholdingWizardKind,
    },
    world::BddWorld,
};

/// Mutable per-scenario state slot on [`BddWorld`] for command-line automation scenarios.
#[derive(Debug, Clone, Default)]
pub struct CliRemediationR2State {
    pub last_outcome: Option<CliR2Outcome>,
}

/// Registers all command-line sketch, tool, setup, op, workholding, profile, and pipeline steps.
pub fn register(reg: &mut StepRegistry) {
    // ── Feature 1: Sketches & Tools ──────────────────────────────────────────────────────────────
    reg.when(
        "I create a setup-anchored 2D sketch and add rectangle, circle, and bolt-circle entities via the command-line",
        |w| dispatch_store(w, CliR2Action::SketchCreateAndAuthorPrimitives),
    );
    reg.then(
        "the command-line sketch inspection reports at least 3 entities, 1 closed region, and 4 bolt holes",
        then_sketch_primitives,
    );

    reg.when(
        "I move, toggle construction state on, and remove an authored sketch entity via the command-line",
        |w| dispatch_store(w, CliR2Action::SketchEditToggleRemove),
    );
    reg.then(
        "the command-line sketch edit responses confirm the updated entity position, construction toggle, and removed entity ID",
        then_sketch_edit,
    );

    reg.when(
        "I extract 2D machining features from an aligned setup-anchored sketch via the command-line",
        |w| dispatch_store(w, CliR2Action::SketchExtractAlignedFeatures),
    );
    reg.then(
        "the command-line feature extraction JSON reports aligned true with at least 1 extracted feature",
        then_sketch_extract,
    );

    reg.when(
        "I submit invalid 2D sketch polygon and bolt-circle parameters via the command-line",
        |w| dispatch_store(w, CliR2Action::SketchRejectInvalidParams),
    );
    reg.then(
        "every invalid command-line sketch request exits non-zero with a non-empty diagnostic message",
        then_reject_batch_exact,
    );

    reg.when(
        "I extract features from a vertical side-face sketch via the command-line",
        |w| dispatch_store(w, CliR2Action::SketchRejectMisalignedSideFace),
    );
    reg.then(
        "the command-line feature extraction exits non-zero and reports error kind sketch_not_aligned_with_setup_z",
        then_sketch_misaligned,
    );

    reg.when(
        "I add and edit standard and specialty cutters in the project tool library via the command-line",
        |w| dispatch_store(w, CliR2Action::ToolsProjectAddAndEdit),
    );
    reg.then(
        "the command-line tool inspection confirms persisted cutter dimensions, flute count, and spindle settings",
        then_tools_project_edit,
    );

    reg.when(
        "I manage a global tool library via command-line add, list, and remove commands",
        |w| dispatch_store(w, CliR2Action::ToolsGlobalLibraryCrud),
    );
    reg.then(
        "the global tool library JSON reports preferred tools and removes the temporary cutter",
        then_tools_global_crud,
    );

    reg.when(
        "I submit an unknown cutter type and a duplicate tool ID via the command-line",
        |w| dispatch_store(w, CliR2Action::ToolsRejectInvalidAndDuplicate),
    );
    reg.then(
        "both invalid command-line tool requests exit non-zero with non-empty error messages",
        then_reject_batch_exact,
    );

    reg.when(
        "I add, overwrite, and delete manual and material-derived cutting presets via the command-line",
        |w| dispatch_store(w, CliR2Action::ToolsPresetsAuthorAndDelete),
    );
    reg.then(
        "the command-line preset JSON confirms saved manual and derived presets and the deleted preset ID",
        then_presets_crud,
    );

    reg.when(
        "I run command-line speeds-and-feeds calculations at narrow and wide radial engagements",
        |w| dispatch_store(w, CliR2Action::ToolsCalcRadialChipThinning),
    );
    reg.then(
        "the command-line calculator JSON reports a boosted chip-thinning multiplier at narrow engagement and unity at wide engagement",
        then_calc_thinning,
    );

    reg.when(
        "I run command-line speeds-and-feeds calculations with conflicting or zero cutting parameters",
        |w| dispatch_store(w, CliR2Action::ToolsCalcRejectInvalidParams),
    );
    reg.then(
        "every invalid command-line calculator request exits non-zero with a non-empty error message",
        then_reject_batch_exact,
    );

    reg.when(
        "I match tool cutting presets for project and exotic materials via the command-line",
        |w| dispatch_store(w, CliR2Action::ToolsMatchPresetMaterial),
    );
    reg.then(
        "command-line preset matching returns non-empty human output and a resolved or derived preset object",
        then_match_preset,
    );

    reg.when(
        "I import a Fusion JSON tool library via the command-line",
        |w| dispatch_store(w, CliR2Action::ToolsImportFusionLibrary),
    );
    reg.then(
        "the imported ChipCutter tool library persists 2 cutters and 2 cutting presets",
        then_fusion_import,
    );

    // ── Feature 2: Setup, Transforms, Operations, Workholding ────────────────────────────────────
    reg.when_param(
        "I configure {mode:CliStockMode} stock on the setup via the command-line",
        |w, mode: CliStockMode| dispatch_store(w, CliR2Action::SetupConfigureStock(mode)),
    );
    reg.then_param(
        "the reloaded project persists {mode:CliStockMode} stock and the command-line JSON echoes the setup ID",
        then_single_stock_mode,
    );

    reg.when(
        "I configure setup work coordinate slot, fixture datum pin, and face alignment via the command-line",
        |w| dispatch_store(w, CliR2Action::SetupConfigureWcsPinAndAlign),
    );
    reg.then(
        "the command-line setup WCS JSON reports a probed datum pin and persists the setup alignment",
        then_wcs_pin_align,
    );

    reg.when(
        "I add a second setup and link then clear stock carryover via the command-line",
        |w| dispatch_store(w, CliR2Action::SetupCarryoverLinkAndClear),
    );
    reg.then(
        "both command-line carryover updates exit zero and the reloaded project persists the unlinked downstream setup",
        then_carryover_link_clear,
    );

    reg.when(
        "I submit invalid setup stock and work coordinate flags via the command-line",
        |w| dispatch_store(w, CliR2Action::SetupRejectInvalidStockAndWcs),
    );
    reg.then(
        "every invalid command-line setup request exits non-zero with a non-empty diagnostic message",
        then_reject_batch_exact,
    );

    reg.when(
        "I configure 4th-axis rotary kinematics, post profile, and target bodies via the command-line",
        |w| dispatch_store(w, CliR2Action::SetupRotaryPostAndTargetBodies),
    );
    reg.then(
        "the command-line setup JSON confirms post profile grbl and cleared target bodies",
        then_rotary_post_bodies,
    );

    reg.when_param(
        "I apply command-line model transforms at {scope:CliTransformScope} scope",
        |w, scope: CliTransformScope| dispatch_store(w, CliR2Action::TransformAtScope(scope)),
    );
    reg.then_param(
        "the reloaded project persists the {scope:CliTransformScope} transform with non-empty command-line output",
        then_single_transform_scope,
    );

    reg.when(
        "I submit non-rigid scaling and mirroring on a setup-pose transform via the command-line",
        |w| dispatch_store(w, CliR2Action::TransformRejectNonRigidSetup),
    );
    reg.then(
        "both non-rigid command-line setup transform requests exit non-zero with non-empty error messages",
        then_reject_batch_exact,
    );

    reg.when_param(
        "I add and edit a {family:CliOpStrategyFamily} operation via the command-line",
        |w, family: CliOpStrategyFamily| {
            dispatch_store(w, CliR2Action::OpAuthorStrategyFamily(family))
        },
    );
    reg.then_param(
        "the command-line operation JSON confirms the persisted {family:CliOpStrategyFamily} operation ID and overrides",
        then_op_strategy_family,
    );

    reg.when(
        "I bind CAD geometry and a 2D sketch region to command-line operations",
        |w| dispatch_store(w, CliR2Action::OpSelectCadAndSketch),
    );
    reg.then(
        "the command-line operation selection outputs exit zero and persist the bound geometry",
        then_op_select,
    );

    reg.when(
        "I suppress, duplicate, and remove a command-line operation after reordering it",
        |w| dispatch_store(w, CliR2Action::OpLifecycleCommands),
    );
    reg.then(
        "the command-line operation lifecycle commands exit zero and leave the duplicate removed",
        then_op_lifecycle,
    );

    reg.when(
        "I submit an unknown operation strategy and invalid cutting overrides via the command-line",
        |w| dispatch_store(w, CliR2Action::OpRejectInvalidInputs),
    );
    reg.then(
        "every invalid command-line operation request exits non-zero with a non-empty diagnostic message",
        then_reject_batch_exact,
    );

    reg.when_param(
        "I add, list, and remove a parametric {fixture:CliFixtureKind} fixture via the command-line",
        |w, fixture: CliFixtureKind| dispatch_store(w, CliR2Action::WorkholdingParametricKind(fixture)),
    );
    reg.then_param(
        "the command-line workholding JSON confirms the {fixture:CliFixtureKind} fixture ID in the setup list and removal response",
        then_workholding_fixture_kind,
    );

    reg.when(
        "I add a modular fixture plate with snapped dowel pin and clamp via the command-line",
        |w| dispatch_store(w, CliR2Action::WorkholdingPlatePinAndClamp),
    );
    reg.then(
        "the command-line workholding JSON reports a fixture ID, pin ID, and clamp ID",
        then_workholding_plate,
    );

    reg.when_param(
        "I run the command-line {wizard:CliWorkholdingWizardKind} workholding wizard",
        |w, wizard: CliWorkholdingWizardKind| {
            dispatch_store(w, CliR2Action::WorkholdingRunWizard(wizard))
        },
    );
    reg.then_param(
        "the command-line {wizard:CliWorkholdingWizardKind} wizard JSON confirms generated multi-setup outputs",
        then_workholding_wizard,
    );

    reg.when(
        "I submit invalid workholding fixture presets and parameters via the command-line",
        |w| dispatch_store(w, CliR2Action::WorkholdingRejectInvalidInputs),
    );
    reg.then(
        "every invalid command-line workholding request exits non-zero with a non-empty diagnostic message",
        then_reject_batch_exact,
    );

    // ── Feature 3: Project, Keepout, Profiles, Pipeline ──────────────────────────────────────────
    reg.when(
        "I create a pure-2D project, update project properties, and run canonical save via the command-line",
        |w| dispatch_store(w, CliR2Action::ProjectCreatePropertiesAndSave),
    );
    reg.then(
        "the command-line project JSON reports pure_2d true, material aluminum-6061-t6, and schema version at least 1",
        then_project_lifecycle,
    );

    reg.when(
        "I preview and apply a command-line machine swap on the project",
        |w| dispatch_store(w, CliR2Action::ProjectMachineSwapPreviewAndApply),
    );
    reg.then(
        "the command-line dry-run prints human preview output and live swap JSON reports target machine generic",
        then_machine_swap,
    );

    reg.when(
        "I author, apply to setup, and remove a shared keep-out region via the command-line",
        |w| dispatch_store(w, CliR2Action::KeepoutAuthorApplyAndRemove),
    );
    reg.then(
        "the command-line keep-out JSON confirms the created keep-out ID, setup application, and removed ID",
        then_keepout_lifecycle,
    );

    reg.when_param(
        "I clone, edit, and round-trip a custom {domain:CliProfileDomain} profile via the command-line",
        |w, domain: CliProfileDomain| dispatch_store(w, CliR2Action::ProfileCustomRoundTrip(domain)),
    );
    reg.then_param(
        "the command-line {domain:CliProfileDomain} profile JSON reports clone, edit, export, delete, and import actions",
        then_profile_round_trip,
    );

    reg.when_param(
        "I attempt to edit and delete a built-in {domain:CliProfileDomain} profile via the command-line",
        |w, domain: CliProfileDomain| {
            dispatch_store(w, CliR2Action::ProfileRejectBuiltinMutation(domain))
        },
    );
    reg.then_param(
        "both command-line mutations on the built-in {domain:CliProfileDomain} profile exit non-zero with error messages",
        then_profile_builtin_reject,
    );

    reg.when(
        "I run filtered command-line toolpath generation with CL-data export",
        |w| dispatch_store(w, CliR2Action::PipelineFilteredGenerateClData),
    );
    reg.then(
        "the command-line generate JSON reports passed true and writes a schema version 1 CL-data bundle",
        then_filtered_generate_cl,
    );

    reg.when(
        "I inspect STEP, STL mesh, and SVG files via the command-line",
        |w| dispatch_store(w, CliR2Action::PipelineInspectStepMeshSvg),
    );
    reg.then(
        "the command-line inspect JSON reports kinds step, mesh, and vector_2d",
        then_inspect_formats,
    );

    reg.when(
        "I run strict advisor check and auto-fix on an aggressive operation via the command-line",
        |w| dispatch_store(w, CliR2Action::PipelineAdvisorCheckAndFix),
    );
    reg.then(
        "strict advisor check exits non-zero and advisor fix JSON reports at least 1 applied fix",
        then_advisor_fix,
    );

    reg.when(
        "I run command-line reach analysis for an operation and an oversized short tool",
        |w| dispatch_store(w, CliR2Action::PipelineReachAnalysis),
    );
    reg.then(
        "the command-line reach JSON reports a positive tool diameter and setup ID",
        then_reach_analysis,
    );

    reg.when(
        "I run standalone G-code verification across box bounds, cylindrical stock, and tool overrides via the command-line",
        |w| dispatch_store(w, CliR2Action::PipelineVerifyGcodeOptions),
    );
    reg.then(
        "the command-line verification reports passed true across stock shapes and exports a final stock STL",
        then_verify_gcode_positive,
    );

    reg.when(
        "I run strict standalone G-code verification on a program with a rapid plunge crash via the command-line",
        |w| dispatch_store(w, CliR2Action::PipelineVerifyGcodeStrictCrash),
    );
    reg.then(
        "the strict command-line G-code verification exits non-zero with a human-readable collision report",
        then_verify_gcode_crash,
    );

    reg.when(
        "I run command-line project validation with toolpath generation and cutting physics",
        |w| dispatch_store(w, CliR2Action::PipelineValidatePhysicsPass),
    );
    reg.then(
        "the command-line validation outputs report Validation PASSED and a JSON physics summary",
        then_validate_physics_pass,
    );

    reg.when(
        "I validate a project with a missing tool and an aggressive strict-physics cut via the command-line",
        |w| dispatch_store(w, CliR2Action::PipelineValidateRejectInvalidAndStrict),
    );
    reg.then(
        "both command-line validation checks exit non-zero with error diagnostics",
        then_reject_batch_exact,
    );

    reg.when(
        "I run command-line tri-dexel and heightmap simulations with ray probes and surface finish",
        |w| dispatch_store(w, CliR2Action::PipelineSimulateRayProbesAndFinish),
    );
    reg.then(
        "the command-line simulation reports hit ray probes, smooth preview metrics, and an exported stock STL",
        then_simulate_metrology,
    );

    reg.when(
        "I build multi-setup carryover G-code via the command-line",
        |w| dispatch_store(w, CliR2Action::PipelineBuildMultiSetupCarryover),
    );
    reg.then(
        "the command-line build prints Build SUCCEEDED and writes a build summary with at least 2 files",
        then_carryover_build,
    );

    reg.when(
        "I run in-place associative STEP reload via the command-line",
        |w| dispatch_store(w, CliR2Action::PipelineReloadStepInPlace),
    );
    reg.then(
        "the command-line reload output prints Associative STEP Reload and JSON passed true",
        then_reload_step,
    );

    reg.when(
        "I pack and unpack a portable chipz archive via the command-line",
        |w| dispatch_store(w, CliR2Action::PipelineBundlePackAndUnpack),
    );
    reg.then(
        "the unpacked project reloads with matching setup count and non-empty archive confirmation",
        then_bundle_round_trip,
    );
}

// ── Shared Dispatch Helper ───────────────────────────────────────────────────────────────────────

fn dispatch_store(world: &mut BddWorld, action: CliR2Action) -> Result<(), StepError> {
    let mut project = world
        .project
        .clone()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let model_bytes = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let outcome =
        world
            .driver
            .cli_run_r2_action(action, &mut project, model_bytes, &world.model_files)?;
    world.mark_driver_exercised();
    world.project = Some(project);
    world.cli_r2.last_outcome = Some(outcome);
    Ok(())
}

// ── Pure Read-Only Single-Scenario Verifiers (public for negative tests) ─────────────────────────

pub fn verify_r2_reject_batch(out: &CliR2RejectBatchOutcome) -> Result<(), StepError> {
    if out.expected_count == 0
        || out.rejected_count != out.expected_count
        || !out.all_messages_non_empty
    {
        return Err(StepError::Assertion(format!(
            "CLI rejection batch failed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_sketch_primitives(out: &CliR2SketchPrimitivesOutcome) -> Result<(), StepError> {
    if out.sketch_id.is_empty()
        || !out.json_valid
        || out.entity_count < 3
        || out.region_count < 1
        || out.hole_count < 4
    {
        return Err(StepError::Assertion(format!(
            "CLI sketch primitives check failed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_sketch_edit(out: &CliR2SketchEditOutcome) -> Result<(), StepError> {
    if out.moved_entity_id != "e_rect_1"
        || !out.construction_toggled
        || out.removed_entity_id != "e_rect_1"
        || !out.human_output_non_empty
    {
        return Err(StepError::Assertion(format!(
            "CLI sketch edit check failed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_sketch_extract(out: &CliR2SketchExtractOutcome) -> Result<(), StepError> {
    if !out.aligned || out.extracted_feature_count == 0 || !out.human_output_non_empty {
        return Err(StepError::Assertion(format!(
            "CLI sketch extract check failed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_sketch_misaligned(out: &CliR2SketchMisalignedOutcome) -> Result<(), StepError> {
    if !out.exited_nonzero
        || out.aligned_flag != Some(false)
        || out.error_kind != "sketch_not_aligned_with_setup_z"
        || !out.human_failed
    {
        return Err(StepError::Assertion(format!(
            "CLI sketch misaligned check failed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_tools_project_edit(out: &CliR2ToolsProjectEditOutcome) -> Result<(), StepError> {
    if out.added_tool_ids.len() < 2
        || out.edited_tool_id != "t_flat_r2"
        || (out.persisted_diameter_mm - 7.5).abs() > 1e-6
        || out.persisted_flutes != 4
        || !out.inspect_human_non_empty
    {
        return Err(StepError::Assertion(format!(
            "CLI tools project edit check failed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_tools_global_crud(out: &CliR2ToolsGlobalCrudOutcome) -> Result<(), StepError> {
    if out.preferred_count == 0
        || !out.duplicate_succeeded
        || !out.remove_succeeded
        || !out.human_output_non_empty
    {
        return Err(StepError::Assertion(format!(
            "CLI tools global CRUD check failed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_presets_crud(out: &CliR2PresetsCrudOutcome) -> Result<(), StepError> {
    if out.manual_preset_id != "al_manual_sfm"
        || out.derived_preset_id != "al_derived_ovr"
        || !out.overwrite_succeeded
        || out.deleted_preset_id != "al_derived_ovr"
    {
        return Err(StepError::Assertion(format!(
            "CLI presets CRUD check failed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_calc_thinning(out: &CliR2CalcThinningOutcome) -> Result<(), StepError> {
    if out.narrow_rpm <= 9000.0
        || out.narrow_feed_mm_min <= 800.0
        || !out.narrow_thinning_active
        || out.narrow_multiplier <= 1.05
        || out.wide_thinning_active
        || (out.wide_multiplier - 1.0).abs() > 1e-6
    {
        return Err(StepError::Assertion(format!(
            "CLI calc radial chip thinning check failed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_match_preset(out: &CliR2MatchPresetOutcome) -> Result<(), StepError> {
    if !out.human_match_non_empty || !out.resolved_preset_present {
        return Err(StepError::Assertion(format!(
            "CLI match-preset check failed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_fusion_import(out: &CliR2FusionImportOutcome) -> Result<(), StepError> {
    if out.imported_tool_count != 2 || out.imported_preset_count != 2 || !out.human_output_non_empty
    {
        return Err(StepError::Assertion(format!(
            "CLI Fusion import check failed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_single_stock_mode(
    rec: &CliR2StockModeRecord,
    mode: CliStockMode,
) -> Result<(), StepError> {
    if rec.mode != mode.as_str()
        || !rec.configured_ok
        || !rec.persisted_kind_matches
        || !rec.human_and_json_ok
    {
        return Err(StepError::Assertion(format!(
            "CLI stock mode '{}' check failed: {rec:?}",
            mode.as_str()
        )));
    }
    Ok(())
}

pub fn verify_r2_wcs_pin_align(out: &CliR2WcsPinAlignOutcome) -> Result<(), StepError> {
    if out.setup_id.is_empty()
        || !out.probed_pin_datum_present
        || !out.alignment_updated
        || !out.human_output_non_empty
    {
        return Err(StepError::Assertion(format!(
            "CLI WCS pin/align check failed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_carryover(out: &CliR2CarryoverOutcome) -> Result<(), StepError> {
    if !out.link_succeeded || !out.clear_succeeded || !out.carryover_cleared_in_project {
        return Err(StepError::Assertion(format!(
            "CLI carryover link/clear check failed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_rotary_post_bodies(out: &CliR2RotaryBodiesPart) -> Result<(), StepError> {
    if out.rotary_modes_verified < 2
        || !out.set_post_human_and_json_ok
        || !out.target_bodies_set_and_cleared_ok
    {
        return Err(StepError::Assertion(format!(
            "CLI rotary/post/target-bodies check failed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_single_transform_scope(
    rec: &CliR2TransformScopeRecord,
    scope: CliTransformScope,
) -> Result<(), StepError> {
    if rec.scope != scope.as_str()
        || !rec.applied_ok
        || !rec.persisted_matches
        || !rec.human_or_json_ok
    {
        return Err(StepError::Assertion(format!(
            "CLI transform scope '{}' check failed: {rec:?}",
            scope.as_str()
        )));
    }
    Ok(())
}

pub fn verify_r2_op_family(
    out: &CliR2OpFamilyOutcome,
    family: CliOpStrategyFamily,
) -> Result<(), StepError> {
    if out.family != family.as_str()
        || !out.strategy_added
        || out.op_id.is_empty()
        || out.edit_json_id != out.op_id
    {
        return Err(StepError::Assertion(format!(
            "CLI operation strategy family '{}' check failed: {out:?}",
            family.as_str()
        )));
    }
    Ok(())
}

pub fn verify_r2_op_select(out: &CliR2OpSelectOutcome) -> Result<(), StepError> {
    if !out.cad_selection_succeeded || !out.sketch_selection_succeeded || !out.selection_persisted {
        return Err(StepError::Assertion(format!(
            "CLI operation select check failed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_op_lifecycle(out: &CliR2OpLifecycleOutcome) -> Result<(), StepError> {
    if !out.suppress_succeeded
        || !out.duplicate_succeeded
        || !out.reorder_succeeded
        || !out.remove_succeeded
        || !out.duplicate_removed_in_project
    {
        return Err(StepError::Assertion(format!(
            "CLI operation lifecycle check failed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_workholding_fixture(
    out: &CliR2FixtureKindOutcome,
    fixture: CliFixtureKind,
) -> Result<(), StepError> {
    if out.kind != fixture.as_str()
        || out.fixture_id.is_empty()
        || !out.listed_in_setup
        || out.removed_id != out.fixture_id
    {
        return Err(StepError::Assertion(format!(
            "CLI parametric workholding '{}' check failed: {out:?}",
            fixture.as_str()
        )));
    }
    Ok(())
}

pub fn verify_r2_workholding_plate(out: &CliR2PlateAssemblyOutcome) -> Result<(), StepError> {
    if out.fixture_id.is_empty() || out.pin_id.is_empty() || out.clamp_id.is_empty() {
        return Err(StepError::Assertion(format!(
            "CLI fixture plate assembly check failed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_workholding_wizard(
    out: &CliR2WizardOutcome,
    wizard: CliWorkholdingWizardKind,
) -> Result<(), StepError> {
    if out.wizard != wizard.as_str() {
        return Err(StepError::Assertion(format!(
            "CLI workholding wizard mismatch: expected {}, got {}",
            wizard.as_str(),
            out.wizard
        )));
    }
    match wizard {
        CliWorkholdingWizardKind::FlipJig => {
            if out.pin_count != 4 {
                return Err(StepError::Assertion(format!(
                    "CLI flip-jig expected 4 pins: {out:?}"
                )));
            }
        }
        CliWorkholdingWizardKind::PlateFlip => {
            if out.setup2_id.is_empty() {
                return Err(StepError::Assertion(format!(
                    "CLI plate-flip missing setup2_id: {out:?}"
                )));
            }
        }
        CliWorkholdingWizardKind::SoftJaws => {
            if out.fixed_jaw_triangles == 0 || !out.stl_files_exist {
                return Err(StepError::Assertion(format!(
                    "CLI soft-jaws missing jaw STL output: {out:?}"
                )));
            }
        }
    }
    Ok(())
}

pub fn verify_r2_project_lifecycle(out: &CliR2ProjectLifecycleOutcome) -> Result<(), StepError> {
    if !out.pure_2d || out.material_id != "aluminum-6061-t6" || out.schema_version < 1 {
        return Err(StepError::Assertion(format!(
            "CLI project lifecycle check failed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_machine_swap(out: &CliR2MachineSwapOutcome) -> Result<(), StepError> {
    if !out.dry_run_human_non_empty || out.target_machine_id != "generic" {
        return Err(StepError::Assertion(format!(
            "CLI machine swap check failed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_keepout_lifecycle(out: &CliR2KeepoutLifecycleOutcome) -> Result<(), StepError> {
    if out.created_keepout_id != "ko_box_1"
        || out.applied_setup_id.is_empty()
        || out.removed_keepout_id != "ko_box_1"
    {
        return Err(StepError::Assertion(format!(
            "CLI keep-out lifecycle check failed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_profile_round_trip(
    out: &CliR2ProfileRoundTripOutcome,
    domain: CliProfileDomain,
) -> Result<(), StepError> {
    if out.domain != domain.as_str()
        || out.clone_action != "clone"
        || out.edit_action != "edit"
        || out.export_action != "export"
        || out.delete_action != "delete"
        || out.import_action != "import"
    {
        return Err(StepError::Assertion(format!(
            "CLI profile round-trip '{}' check failed: {out:?}",
            domain.as_str()
        )));
    }
    Ok(())
}

pub fn verify_r2_profile_builtin_reject(
    out: &CliR2ProfileBuiltinRejectOutcome,
    domain: CliProfileDomain,
) -> Result<(), StepError> {
    if out.domain != domain.as_str() || !out.edit_rejected || !out.delete_rejected {
        return Err(StepError::Assertion(format!(
            "CLI built-in profile protection '{}' check failed: {out:?}",
            domain.as_str()
        )));
    }
    Ok(())
}

pub fn verify_r2_filtered_generate_cl(out: &CliR2FilteredGenerateOutcome) -> Result<(), StepError> {
    if !out.passed || out.cl_schema_version != 1 || out.cl_operation_count == 0 {
        return Err(StepError::Assertion(format!(
            "CLI filtered generate CL-data check failed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_inspect_formats(out: &CliR2InspectFormatsOutcome) -> Result<(), StepError> {
    if out.step_kind != "step"
        || out.mesh_kind != "mesh"
        || out.vector_kind != "vector_2d"
        || !out.imperial_human_non_empty
    {
        return Err(StepError::Assertion(format!(
            "CLI inspect formats check failed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_advisor_fix(out: &CliR2AdvisorFixOutcome) -> Result<(), StepError> {
    if !out.strict_check_failed || !out.strict_human_non_empty || out.applied_fix_count == 0 {
        return Err(StepError::Assertion(format!(
            "CLI advisor check/fix failed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_reach(out: &CliR2ReachOutcome) -> Result<(), StepError> {
    if out.setup_id.is_empty() || out.tool_diameter_mm <= 0.0 || !out.oversized_tool_human_non_empty
    {
        return Err(StepError::Assertion(format!(
            "CLI reach analysis check failed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_verify_gcode_positive(
    out: &CliR2VerifyGcodePositiveOutcome,
) -> Result<(), StepError> {
    if !out.bounds_passed || !out.cyl_passed || !out.stl_exported {
        return Err(StepError::Assertion(format!(
            "CLI verify-gcode positive check failed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_verify_gcode_crash(out: &CliR2VerifyGcodeCrashOutcome) -> Result<(), StepError> {
    if !out.exited_nonzero || !out.human_output_non_empty {
        return Err(StepError::Assertion(format!(
            "CLI verify-gcode strict crash check failed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_validate_pass(out: &CliR2ValidatePassOutcome) -> Result<(), StepError> {
    if !out.human_passed_banner
        || !out.human_physics_section
        || !out.json_passed
        || !out.json_physics_present
    {
        return Err(StepError::Assertion(format!(
            "CLI validate physics pass check failed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_simulate_metrology(out: &CliR2SimulateMetrologyOutcome) -> Result<(), StepError> {
    if out.tridexel_ray_hits == 0
        || out.heightmap_ray_hits == 0
        || !out.smooth_preview_present
        || !out.surface_finish_present
        || !out.stock_stl_exists
    {
        return Err(StepError::Assertion(format!(
            "CLI simulate metrology check failed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_carryover_build(out: &CliR2CarryoverBuildOutcome) -> Result<(), StepError> {
    if !out.build_succeeded_banner || out.summary_file_count < 2 {
        return Err(StepError::Assertion(format!(
            "CLI carryover build check failed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_reload_step(out: &CliR2ReloadStepOutcome) -> Result<(), StepError> {
    if !out.human_banner_present || !out.json_passed {
        return Err(StepError::Assertion(format!(
            "CLI reload-step check failed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_bundle_round_trip(out: &CliR2BundleRoundTripOutcome) -> Result<(), StepError> {
    if !out.pack_banner_present
        || !out.unpack_banner_present
        || out.expected_setup_count == 0
        || out.unpacked_setup_count != out.expected_setup_count
    {
        return Err(StepError::Assertion(format!(
            "CLI bundle round-trip check failed: {out:?}"
        )));
    }
    Ok(())
}

// ── Then Steps (strictly read-only, recording trace observations) ────────────────────────────────

fn then_reject_batch_exact(world: &mut BddWorld) -> Result<(), StepError> {
    let out = match world.cli_r2.last_outcome.as_ref() {
        Some(
            CliR2Outcome::SketchInvalidParams(o)
            | CliR2Outcome::ToolsRejectInvalid(o)
            | CliR2Outcome::CalcRejectInvalid(o)
            | CliR2Outcome::SetupRejectInvalid(o)
            | CliR2Outcome::TransformNonRigidReject(o)
            | CliR2Outcome::OpRejectInvalid(o)
            | CliR2Outcome::WorkholdingRejectInvalid(o)
            | CliR2Outcome::ValidateRejections(o),
        ) => o.clone(),
        _ => return Err(StepError::MissingState("cli_r2.reject_batch".to_string())),
    };
    world.record_observation("rejected_count", out.rejected_count.to_string());
    verify_r2_reject_batch(&out)
}

fn then_sketch_primitives(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliR2Outcome::SketchPrimitives(out)) = world.cli_r2.last_outcome.clone() else {
        return Err(StepError::MissingState(
            "cli_r2.sketch_primitives".to_string(),
        ));
    };
    world.record_observation("sketch_entities", out.entity_count.to_string());
    world.record_observation("sketch_regions", out.region_count.to_string());
    world.record_observation("sketch_holes", out.hole_count.to_string());
    verify_r2_sketch_primitives(&out)
}

fn then_sketch_edit(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliR2Outcome::SketchEdit(out)) = world.cli_r2.last_outcome.clone() else {
        return Err(StepError::MissingState("cli_r2.sketch_edit".to_string()));
    };
    world.record_observation("removed_entity_id", out.removed_entity_id.clone());
    verify_r2_sketch_edit(&out)
}

fn then_sketch_extract(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliR2Outcome::SketchExtract(out)) = world.cli_r2.last_outcome.clone() else {
        return Err(StepError::MissingState("cli_r2.sketch_extract".to_string()));
    };
    world.record_observation(
        "extracted_features",
        out.extracted_feature_count.to_string(),
    );
    verify_r2_sketch_extract(&out)
}

fn then_sketch_misaligned(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliR2Outcome::SketchMisaligned(out)) = world.cli_r2.last_outcome.clone() else {
        return Err(StepError::MissingState(
            "cli_r2.sketch_misaligned".to_string(),
        ));
    };
    world.record_observation("error_kind", out.error_kind.clone());
    verify_r2_sketch_misaligned(&out)
}

fn then_tools_project_edit(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliR2Outcome::ToolsProjectEdit(out)) = world.cli_r2.last_outcome.clone() else {
        return Err(StepError::MissingState(
            "cli_r2.tools_project_edit".to_string(),
        ));
    };
    world.record_observation("edited_tool_id", out.edited_tool_id.clone());
    verify_r2_tools_project_edit(&out)
}

fn then_tools_global_crud(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliR2Outcome::ToolsGlobalCrud(out)) = world.cli_r2.last_outcome.clone() else {
        return Err(StepError::MissingState(
            "cli_r2.tools_global_crud".to_string(),
        ));
    };
    world.record_observation("preferred_count", out.preferred_count.to_string());
    verify_r2_tools_global_crud(&out)
}

fn then_presets_crud(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliR2Outcome::PresetsCrud(out)) = world.cli_r2.last_outcome.clone() else {
        return Err(StepError::MissingState("cli_r2.presets_crud".to_string()));
    };
    world.record_observation("deleted_preset_id", out.deleted_preset_id.clone());
    verify_r2_presets_crud(&out)
}

fn then_calc_thinning(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliR2Outcome::CalcThinning(out)) = world.cli_r2.last_outcome.clone() else {
        return Err(StepError::MissingState("cli_r2.calc_thinning".to_string()));
    };
    world.record_observation("narrow_multiplier", format!("{:.3}", out.narrow_multiplier));
    verify_r2_calc_thinning(&out)
}

fn then_match_preset(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliR2Outcome::MatchPreset(out)) = world.cli_r2.last_outcome.clone() else {
        return Err(StepError::MissingState("cli_r2.match_preset".to_string()));
    };
    verify_r2_match_preset(&out)
}

fn then_fusion_import(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliR2Outcome::FusionImport(out)) = world.cli_r2.last_outcome.clone() else {
        return Err(StepError::MissingState("cli_r2.fusion_import".to_string()));
    };
    world.record_observation("imported_tools", out.imported_tool_count.to_string());
    verify_r2_fusion_import(&out)
}

fn then_single_stock_mode(world: &mut BddWorld, mode: CliStockMode) -> Result<(), StepError> {
    let Some(CliR2Outcome::StockMode(rec)) = world.cli_r2.last_outcome.clone() else {
        return Err(StepError::MissingState("cli_r2.stock_mode".to_string()));
    };
    world.record_observation("stock_mode", rec.mode.clone());
    verify_r2_single_stock_mode(&rec, mode)
}

fn then_wcs_pin_align(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliR2Outcome::WcsPinAlign(out)) = world.cli_r2.last_outcome.clone() else {
        return Err(StepError::MissingState("cli_r2.wcs_pin_align".to_string()));
    };
    world.record_observation("setup_id", out.setup_id.clone());
    verify_r2_wcs_pin_align(&out)
}

fn then_carryover_link_clear(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliR2Outcome::CarryoverLinkClear(out)) = world.cli_r2.last_outcome.clone() else {
        return Err(StepError::MissingState("cli_r2.carryover".to_string()));
    };
    verify_r2_carryover(&out)
}

fn then_rotary_post_bodies(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliR2Outcome::RotaryPostBodies(out)) = world.cli_r2.last_outcome.clone() else {
        return Err(StepError::MissingState(
            "cli_r2.rotary_post_bodies".to_string(),
        ));
    };
    verify_r2_rotary_post_bodies(&out)
}

fn then_single_transform_scope(
    world: &mut BddWorld,
    scope: CliTransformScope,
) -> Result<(), StepError> {
    let Some(CliR2Outcome::TransformScope(rec)) = world.cli_r2.last_outcome.clone() else {
        return Err(StepError::MissingState(
            "cli_r2.transform_scope".to_string(),
        ));
    };
    world.record_observation("transform_scope", rec.scope.clone());
    verify_r2_single_transform_scope(&rec, scope)
}

fn then_op_strategy_family(
    world: &mut BddWorld,
    family: CliOpStrategyFamily,
) -> Result<(), StepError> {
    let Some(CliR2Outcome::OpStrategyFamily(out)) = world.cli_r2.last_outcome.clone() else {
        return Err(StepError::MissingState(
            "cli_r2.op_strategy_family".to_string(),
        ));
    };
    world.record_observation("op_id", out.op_id.clone());
    verify_r2_op_family(&out, family)
}

fn then_op_select(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliR2Outcome::OpSelectBind(out)) = world.cli_r2.last_outcome.clone() else {
        return Err(StepError::MissingState("cli_r2.op_select".to_string()));
    };
    verify_r2_op_select(&out)
}

fn then_op_lifecycle(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliR2Outcome::OpLifecycle(out)) = world.cli_r2.last_outcome.clone() else {
        return Err(StepError::MissingState("cli_r2.op_lifecycle".to_string()));
    };
    verify_r2_op_lifecycle(&out)
}

fn then_workholding_fixture_kind(
    world: &mut BddWorld,
    fixture: CliFixtureKind,
) -> Result<(), StepError> {
    let Some(CliR2Outcome::WorkholdingFixture(out)) = world.cli_r2.last_outcome.clone() else {
        return Err(StepError::MissingState(
            "cli_r2.workholding_fixture".to_string(),
        ));
    };
    world.record_observation("fixture_id", out.fixture_id.clone());
    verify_r2_workholding_fixture(&out, fixture)
}

fn then_workholding_plate(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliR2Outcome::WorkholdingPlate(out)) = world.cli_r2.last_outcome.clone() else {
        return Err(StepError::MissingState(
            "cli_r2.workholding_plate".to_string(),
        ));
    };
    world.record_observation("plate_fixture_id", out.fixture_id.clone());
    verify_r2_workholding_plate(&out)
}

fn then_workholding_wizard(
    world: &mut BddWorld,
    wizard: CliWorkholdingWizardKind,
) -> Result<(), StepError> {
    let Some(CliR2Outcome::WorkholdingWizard(out)) = world.cli_r2.last_outcome.clone() else {
        return Err(StepError::MissingState(
            "cli_r2.workholding_wizard".to_string(),
        ));
    };
    world.record_observation("wizard", out.wizard.clone());
    verify_r2_workholding_wizard(&out, wizard)
}

fn then_project_lifecycle(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliR2Outcome::ProjectLifecycle(out)) = world.cli_r2.last_outcome.clone() else {
        return Err(StepError::MissingState(
            "cli_r2.project_lifecycle".to_string(),
        ));
    };
    world.record_observation("schema_version", out.schema_version.to_string());
    verify_r2_project_lifecycle(&out)
}

fn then_machine_swap(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliR2Outcome::MachineSwap(out)) = world.cli_r2.last_outcome.clone() else {
        return Err(StepError::MissingState("cli_r2.machine_swap".to_string()));
    };
    world.record_observation("target_machine_id", out.target_machine_id.clone());
    verify_r2_machine_swap(&out)
}

fn then_keepout_lifecycle(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliR2Outcome::KeepoutLifecycle(out)) = world.cli_r2.last_outcome.clone() else {
        return Err(StepError::MissingState(
            "cli_r2.keepout_lifecycle".to_string(),
        ));
    };
    world.record_observation("keepout_id", out.created_keepout_id.clone());
    verify_r2_keepout_lifecycle(&out)
}

fn then_profile_round_trip(
    world: &mut BddWorld,
    domain: CliProfileDomain,
) -> Result<(), StepError> {
    let Some(CliR2Outcome::ProfileRoundTrip(out)) = world.cli_r2.last_outcome.clone() else {
        return Err(StepError::MissingState(
            "cli_r2.profile_round_trip".to_string(),
        ));
    };
    world.record_observation("profile_domain", out.domain.clone());
    verify_r2_profile_round_trip(&out, domain)
}

fn then_profile_builtin_reject(
    world: &mut BddWorld,
    domain: CliProfileDomain,
) -> Result<(), StepError> {
    let Some(CliR2Outcome::ProfileBuiltinReject(out)) = world.cli_r2.last_outcome.clone() else {
        return Err(StepError::MissingState(
            "cli_r2.profile_builtin_reject".to_string(),
        ));
    };
    verify_r2_profile_builtin_reject(&out, domain)
}

fn then_filtered_generate_cl(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliR2Outcome::FilteredGenerateCl(out)) = world.cli_r2.last_outcome.clone() else {
        return Err(StepError::MissingState(
            "cli_r2.filtered_generate_cl".to_string(),
        ));
    };
    world.record_observation("cl_operation_count", out.cl_operation_count.to_string());
    verify_r2_filtered_generate_cl(&out)
}

fn then_inspect_formats(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliR2Outcome::InspectFormats(out)) = world.cli_r2.last_outcome.clone() else {
        return Err(StepError::MissingState(
            "cli_r2.inspect_formats".to_string(),
        ));
    };
    verify_r2_inspect_formats(&out)
}

fn then_advisor_fix(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliR2Outcome::AdvisorFix(out)) = world.cli_r2.last_outcome.clone() else {
        return Err(StepError::MissingState("cli_r2.advisor_fix".to_string()));
    };
    world.record_observation("applied_fix_count", out.applied_fix_count.to_string());
    verify_r2_advisor_fix(&out)
}

fn then_reach_analysis(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliR2Outcome::ReachAnalysis(out)) = world.cli_r2.last_outcome.clone() else {
        return Err(StepError::MissingState("cli_r2.reach_analysis".to_string()));
    };
    world.record_observation("tool_diameter_mm", format!("{:.2}", out.tool_diameter_mm));
    verify_r2_reach(&out)
}

fn then_verify_gcode_positive(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliR2Outcome::VerifyGcodePositive(out)) = world.cli_r2.last_outcome.clone() else {
        return Err(StepError::MissingState(
            "cli_r2.verify_gcode_positive".to_string(),
        ));
    };
    verify_r2_verify_gcode_positive(&out)
}

fn then_verify_gcode_crash(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliR2Outcome::VerifyGcodeCrash(out)) = world.cli_r2.last_outcome.clone() else {
        return Err(StepError::MissingState(
            "cli_r2.verify_gcode_crash".to_string(),
        ));
    };
    verify_r2_verify_gcode_crash(&out)
}

fn then_validate_physics_pass(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliR2Outcome::ValidatePhysicsPass(out)) = world.cli_r2.last_outcome.clone() else {
        return Err(StepError::MissingState(
            "cli_r2.validate_physics_pass".to_string(),
        ));
    };
    verify_r2_validate_pass(&out)
}

fn then_simulate_metrology(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliR2Outcome::SimulateMetrology(out)) = world.cli_r2.last_outcome.clone() else {
        return Err(StepError::MissingState(
            "cli_r2.simulate_metrology".to_string(),
        ));
    };
    world.record_observation("tridexel_ray_hits", out.tridexel_ray_hits.to_string());
    verify_r2_simulate_metrology(&out)
}

fn then_carryover_build(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliR2Outcome::CarryoverBuild(out)) = world.cli_r2.last_outcome.clone() else {
        return Err(StepError::MissingState(
            "cli_r2.carryover_build".to_string(),
        ));
    };
    world.record_observation("summary_file_count", out.summary_file_count.to_string());
    verify_r2_carryover_build(&out)
}

fn then_reload_step(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliR2Outcome::ReloadStep(out)) = world.cli_r2.last_outcome.clone() else {
        return Err(StepError::MissingState("cli_r2.reload_step".to_string()));
    };
    verify_r2_reload_step(&out)
}

fn then_bundle_round_trip(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliR2Outcome::BundleRoundTrip(out)) = world.cli_r2.last_outcome.clone() else {
        return Err(StepError::MissingState(
            "cli_r2.bundle_round_trip".to_string(),
        ));
    };
    world.record_observation("unpacked_setups", out.unpacked_setup_count.to_string());
    verify_r2_bundle_round_trip(&out)
}

// ── Legacy Aggregate Verifiers (retained for p45_r2_negative_tests compatibility) ────────────────

#[cfg(test)]
pub use legacy_verifiers::*;

#[cfg(test)]
mod legacy_verifiers {
    use super::*;

    pub fn verify_r2_sketch_authoring(cap: &CliR2SketchAuthoringCapture) -> Result<(), StepError> {
        let layers = cap.layers.as_ref().ok_or_else(|| {
            StepError::Assertion("missing sketch layer creation capture".to_string())
        })?;
        if layers.setup_xy_sketch_id.is_empty()
            || layers.planar_face_sketch_id.is_empty()
            || layers.plane_refs_created < 4
            || !layers.human_output_non_empty
            || !layers.json_output_valid
        {
            return Err(StepError::Assertion(format!(
                "sketch layer creation incomplete: {layers:?}"
            )));
        }
        let ents = cap
            .entities
            .as_ref()
            .ok_or_else(|| StepError::Assertion("missing sketch entities capture".to_string()))?;
        for required in [
            "rectangle",
            "circle",
            "slot",
            "polygon",
            "polyline",
            "bolt-circle",
            "text",
        ] {
            if !ents.added_entity_kinds.contains(required) {
                return Err(StepError::Assertion(format!(
                    "missing authored sketch entity kind '{required}'"
                )));
            }
        }
        if ents.entity_count < 7
            || ents.region_count == 0
            || ents.hole_count == 0
            || !ents.human_and_json_ok
        {
            return Err(StepError::Assertion(format!(
                "sketch entities did not rebuild expected regions/holes: {ents:?}"
            )));
        }
        let edit = cap.edit_extract.as_ref().ok_or_else(|| {
            StepError::Assertion("missing sketch edit/inspect/extract capture".to_string())
        })?;
        if edit.moved_entity_kinds < 6
            || !edit.reordered_entity_ok
            || !edit.construction_toggled_ok
            || !edit.removed_entity_ok
            || !edit.rebuilt_single_and_all_ok
            || !edit.list_human_and_json_ok
            || !edit.inspect_human_and_json_ok
            || edit.extracted_feature_count == 0
            || !edit.extract_human_and_json_ok
        {
            return Err(StepError::Assertion(format!(
                "sketch edit/inspect/extract incomplete: {edit:?}"
            )));
        }
        Ok(())
    }

    pub fn verify_r2_sketch_errors(cap: &CliR2SketchErrorsCapture) -> Result<(), StepError> {
        if cap.expected_error_cases < 8
            || cap.rejected_error_cases < cap.expected_error_cases
            || !cap.misaligned_json_flagged
            || !cap.misaligned_human_failed
            || !cap.all_messages_non_empty
        {
            return Err(StepError::Assertion(format!(
                "sketch validation/misalignment verification failed: {cap:?}"
            )));
        }
        Ok(())
    }

    pub fn verify_r2_tool_geometries(cap: &CliR2ToolGeometriesCapture) -> Result<(), StepError> {
        for kind in [
            "flat",
            "bull-nose",
            "ball",
            "chamfer",
            "drill",
            "face-mill",
            "thread-mill",
            "lollipop",
            "slot-mill",
            "dovetail",
        ] {
            if !cap.added_geometry_types.contains(kind) {
                return Err(StepError::Assertion(format!(
                    "missing cutter geometry type '{kind}' in CLI tool library test"
                )));
            }
        }
        if cap.edited_geometry_groups < 6
            || !cap.global_library_crud_ok
            || !cap.preferred_filter_ok
            || !cap.human_and_json_outputs_ok
            || !cap.invalid_type_rejected
            || !cap.duplicate_id_rejected
        {
            return Err(StepError::Assertion(format!(
                "tool geometry/global library check failed: {cap:?}"
            )));
        }
        Ok(())
    }

    pub fn verify_r2_presets_calc_fusion(
        cap: &CliR2PresetsCalcFusionCapture,
    ) -> Result<(), StepError> {
        let presets = cap
            .presets
            .as_ref()
            .ok_or_else(|| StepError::Assertion("missing presets capture".to_string()))?;
        if presets.manual_presets_saved < 2
            || presets.derived_presets_saved < 2
            || !presets.preset_overwritten_ok
            || !presets.preset_deleted_ok
            || !presets.human_and_json_ok
            || presets.rejected_invalid_cases < 6
        {
            return Err(StepError::Assertion(format!(
                "cutting preset workflow failed: {presets:?}"
            )));
        }
        let cmf = cap
            .calc_match_fusion
            .as_ref()
            .ok_or_else(|| StepError::Assertion("missing calc/match/fusion capture".to_string()))?;
        if !cmf.calc_sfm_chipload_ok
            || !cmf.calc_rpm_feed_ok
            || !cmf.calc_thinning_active_boosted
            || !cmf.calc_thinning_inactive_unity
            || !cmf.calc_human_and_json_ok
            || cmf.calc_errors_rejected < 5
            || !cmf.match_preset_project_and_global_ok
            || !cmf.match_preset_derived_fallback_ok
            || cmf.fusion_imported_tool_count == 0
            || cmf.fusion_imported_preset_count == 0
        {
            return Err(StepError::Assertion(format!(
                "speeds/feeds calc, match-preset, or Fusion import failed: {cmf:?}"
            )));
        }
        Ok(())
    }

    pub fn verify_r2_stock_wcs(cap: &CliR2StockWcsCapture) -> Result<(), StepError> {
        for expected in [
            "relative-box",
            "fixed-box",
            "relative-cylinder",
            "fixed-cylinder",
        ] {
            let rec = cap
                .stock_modes
                .iter()
                .find(|r| r.mode == expected)
                .ok_or_else(|| StepError::Assertion(format!("missing stock mode '{expected}'")))?;
            if !rec.configured_ok
                || !rec.persisted_kind_matches
                || !rec.human_and_json_ok
                || !rec.stock_transform_applied
            {
                return Err(StepError::Assertion(format!(
                    "stock mode '{expected}' check failed: {rec:?}"
                )));
            }
        }
        let wcs = cap
            .wcs_carryover
            .as_ref()
            .ok_or_else(|| StepError::Assertion("missing WCS/carryover capture".to_string()))?;
        if wcs.wcs_slots_verified < 6
            || wcs.box_anchors_verified < 6
            || wcs.feature_origins_verified < 5
            || !wcs.fixture_pin_origin_verified
            || wcs.orientation_modes_verified < 3
            || !wcs.carryover_set_and_cleared_ok
            || wcs.invalid_inputs_rejected < 5
            || !wcs.human_and_json_ok
        {
            return Err(StepError::Assertion(format!(
                "WCS/carryover verification failed: {wcs:?}"
            )));
        }
        Ok(())
    }

    pub fn verify_r2_rotary_pose_transform(
        cap: &CliR2RotaryPoseTransformCapture,
    ) -> Result<(), StepError> {
        let rb = cap.rotary_bodies.as_ref().ok_or_else(|| {
            StepError::Assertion("missing rotary/target-bodies capture".to_string())
        })?;
        if rb.rotary_modes_verified < 4
            || !rb.rotary_axes_and_unwinds_ok
            || !rb.set_post_human_and_json_ok
            || !rb.target_bodies_set_and_cleared_ok
            || rb.rotary_invalid_inputs_rejected < 5
        {
            return Err(StepError::Assertion(format!(
                "rotary/target-bodies check failed: {rb:?}"
            )));
        }
        for scope in ["project-model", "setup-pose", "part-placement"] {
            let rec = cap
                .transforms
                .iter()
                .find(|r| r.scope == scope)
                .ok_or_else(|| {
                    StepError::Assertion(format!("missing transform scope '{scope}'"))
                })?;
            if !rec.applied_ok || !rec.persisted_matches || !rec.human_or_json_ok {
                return Err(StepError::Assertion(format!(
                    "transform scope '{scope}' failed: {rec:?}"
                )));
            }
            if scope == "setup-pose" && !rec.non_rigid_setup_rejected {
                return Err(StepError::Assertion(
                    "non-rigid scaling on --setup transform-model was not rejected".to_string(),
                ));
            }
        }
        Ok(())
    }

    pub fn verify_r2_operations(cap: &CliR2OperationsCapture) -> Result<(), StepError> {
        let strats = cap
            .strategies
            .as_ref()
            .ok_or_else(|| StepError::Assertion("missing op strategies capture".to_string()))?;
        if strats.added_strategy_count < 19
            || !strats.heights_and_passes_verified
            || !strats.boundaries_and_tabs_verified
            || !strats.rest_and_feed_opt_verified
            || !strats.rotary_op_modes_verified
            || !strats.json_patches_and_overrides_cleared
            || strats.invalid_op_inputs_rejected < 6
        {
            return Err(StepError::Assertion(format!(
                "operation strategies check failed: {strats:?}"
            )));
        }
        let sel = cap.select_lifecycle.as_ref().ok_or_else(|| {
            StepError::Assertion("missing op select/lifecycle capture".to_string())
        })?;
        if !sel.cad_face_edge_hole_bound
            || sel.sketch_specs_bound < 5
            || !sel.list_and_inspect_human_json_ok
            || !sel.suppress_duplicate_reorder_remove_ok
            || sel.invalid_selection_inputs_rejected < 4
        {
            return Err(StepError::Assertion(format!(
                "operation select/lifecycle check failed: {sel:?}"
            )));
        }
        Ok(())
    }

    pub fn verify_r2_workholding_wizards(
        cap: &CliR2WorkholdingWizardsCapture,
    ) -> Result<(), StepError> {
        let param = cap.parametric.as_ref().ok_or_else(|| {
            StepError::Assertion("missing parametric workholding capture".to_string())
        })?;
        for kind in [
            "vise",
            "clamp",
            "spoilboard",
            "vblock",
            "parallels",
            "block-123",
            "rotary",
        ] {
            if !param.fixture_kinds_added.contains(kind) {
                return Err(StepError::Assertion(format!(
                    "missing parametric fixture kind '{kind}'"
                )));
            }
        }
        if !param.list_human_and_json_ok
            || !param.remove_human_and_json_ok
            || param.invalid_workholding_inputs_rejected < 6
        {
            return Err(StepError::Assertion(format!(
                "parametric workholding check failed: {param:?}"
            )));
        }
        let pw = cap
            .plate_wizards
            .as_ref()
            .ok_or_else(|| StepError::Assertion("missing plate/wizards capture".to_string()))?;
        if pw.plate_presets_verified < 5
            || !pw.pin_and_clamp_snapped_ok
            || !pw.flip_jig_wizard_ok
            || !pw.plate_flip_wizard_ok
            || !pw.soft_jaws_setup_and_stl_ok
            || !pw.human_and_json_ok
            || pw.invalid_plate_inputs_rejected < 5
        {
            return Err(StepError::Assertion(format!(
                "fixture plate / wizards check failed: {pw:?}"
            )));
        }
        Ok(())
    }

    pub fn verify_r2_project_keepout(cap: &CliR2ProjectKeepoutCapture) -> Result<(), StepError> {
        let proj = cap.project.as_ref().ok_or_else(|| {
            StepError::Assertion("missing project management capture".to_string())
        })?;
        if !proj.created_3d_and_pure_2d_ok
            || !proj.info_human_and_json_ok
            || !proj.set_properties_ok
            || !proj.swap_machine_dry_run_and_apply_ok
            || !proj.model_add_list_remove_ok
            || !proj.canonical_save_ok
            || proj.invalid_project_inputs_rejected < 4
        {
            return Err(StepError::Assertion(format!(
                "project management check failed: {proj:?}"
            )));
        }
        let ko = cap
            .keepout
            .as_ref()
            .ok_or_else(|| StepError::Assertion("missing keep-out capture".to_string()))?;
        if !ko.added_box_and_geom_keepouts
            || !ko.edited_and_cleared_ok
            || !ko.linked_unlinked_applied_ok
            || !ko.list_and_remove_human_json_ok
            || ko.invalid_keepout_inputs_rejected < 4
        {
            return Err(StepError::Assertion(format!(
                "keep-out management check failed: {ko:?}"
            )));
        }
        Ok(())
    }

    pub fn verify_r2_profiles(cap: &CliR2ProfilesCapture) -> Result<(), StepError> {
        for domain in ["post-processor", "machine-definition"] {
            let rec = cap
                .records
                .iter()
                .find(|r| r.domain == domain)
                .ok_or_else(|| {
                    StepError::Assertion(format!("missing profile record '{domain}'"))
                })?;
            if !rec.list_and_inspect_human_json_ok
                || !rec.cloned_ok
                || !rec.edited_all_fields_ok
                || !rec.exported_and_imported_ok
                || !rec.deleted_ok
                || !rec.builtin_edit_and_delete_rejected
                || rec.invalid_flag_inputs_rejected < 3
            {
                return Err(StepError::Assertion(format!(
                    "profile management check failed for '{domain}': {rec:?}"
                )));
            }
        }
        Ok(())
    }

    pub fn verify_r2_pipeline_verify(cap: &CliR2PipelineVerifyCapture) -> Result<(), StepError> {
        let gi = cap
            .gen_inspect
            .as_ref()
            .ok_or_else(|| StepError::Assertion("missing generate/inspect capture".to_string()))?;
        if !gi.filtered_generate_passed
            || !gi.emitted_cl_bundle_valid
            || !gi.suppressed_op_reported
            || gi.generate_filter_errors_rejected < 3
            || !gi.inspect_step_mesh_vector_ok
            || !gi.measure_faces_and_units_ok
        {
            return Err(StepError::Assertion(format!(
                "generate/inspect/measure check failed: {gi:?}"
            )));
        }
        let arv = cap.advisor_reach_verify.as_ref().ok_or_else(|| {
            StepError::Assertion("missing advisor/reach/verify-gcode capture".to_string())
        })?;
        if !arv.advisor_check_strict_failed_on_aggressive
            || arv.advisor_fix_applied_count == 0
            || !arv.advisor_fix_human_and_json_ok
            || !arv.reach_tool_op_default_ok
            || !arv.reach_human_and_json_ok
            || !arv.verify_gcode_box_bounds_cyl_ok
            || !arv.verify_gcode_tool_specs_and_lib_ok
            || !arv.verify_gcode_human_warnings_and_errors_ok
            || arv.invalid_pipeline_inputs_rejected < 6
        {
            return Err(StepError::Assertion(format!(
                "advisor/reach/verify-gcode check failed: {arv:?}"
            )));
        }
        Ok(())
    }

    pub fn verify_r2_validate_sim_bundle(
        cap: &CliR2ValidateSimBundleCapture,
    ) -> Result<(), StepError> {
        let vp = cap
            .validate_physics
            .as_ref()
            .ok_or_else(|| StepError::Assertion("missing validate/physics capture".to_string()))?;
        if !vp.human_generate_physics_ok
            || !vp.json_physics_ok
            || !vp.strict_physics_rejected_aggressive
            || !vp.invalid_project_validation_failed
        {
            return Err(StepError::Assertion(format!(
                "validate/physics check failed: {vp:?}"
            )));
        }
        let sb = cap.sim_build_reload_bundle.as_ref().ok_or_else(|| {
            StepError::Assertion("missing simulate/build/reload/bundle capture".to_string())
        })?;
        if !sb.tridexel_oblique_probe_and_human_metrics_ok
            || !sb.heightmap_oblique_probe_and_json_ok
            || !sb.initial_stock_from_part_ok
            || !sb.all_setups_carryover_human_ok
            || !sb.filtered_and_carryover_builds_ok
            || !sb.reload_step_inplace_human_and_json_ok
            || !sb.bundle_pack_and_unpack_ok
            || sb.invalid_sim_and_build_inputs_rejected < 6
        {
            return Err(StepError::Assertion(format!(
                "simulate/build/reload/bundle check failed: {sb:?}"
            )));
        }
        Ok(())
    }
}
