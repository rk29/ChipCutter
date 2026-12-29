//! Honest CLI subcommand BDD step bindings for:
//! - `behavior/automation/cli_sketch_and_tool_commands.feature`
//! - `behavior/automation/cli_setup_op_workholding_commands.feature`
//! - `behavior/automation/cli_project_pipeline_and_profiles.feature`
//!
//! Routes 100% through `world.driver.cli_run_command_coverage_action(...)` (`CliDriver` executes real
//! `chip_cli::run_from_args(...)`; `InProcess`, `Gui`, and `Mcp` return
//! `StepError::NotApplicableToDriver`).

mod then_steps;
mod verifiers;

use then_steps::*;
#[cfg(test)]
pub use verifiers::*;

use chip_cam::{
    Operation, OperationKind, RotaryDriveMode, Setup, SharedAvoidRegion, WorkOffsetSlot,
};
use chip_math::ParamLength;
use chip_sketch::{RectAnchorMode, SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::{CuttingPreset, ToolId};

use crate::{
    builders::tools::flat_endmill,
    driver::cli_command_coverage_types::*,
    registry::{StepError, StepRegistry},
    steps::params::{
        CliInspectFormatKind, CliOpStrategyFamily, CliProfileDomain, CliStockMode,
        CliTransformScope, WorkholdingFixtureKind, WorkholdingWizardKind,
    },
    template::StepArgs,
    world::BddWorld,
};

/// Mutable per-scenario state slot on [`BddWorld`] for command-line automation scenarios.
#[derive(Debug, Clone, Default)]
pub struct CliCommandCoverageState {
    pub last_outcome: Option<CliCommandCoverageOutcome>,
}

/// Registers all command-line sketch, tool, setup, op, workholding, profile, and pipeline steps.
pub fn register(reg: &mut StepRegistry) {
    // ── Prerequisite Given Fixtures ──────────────────────────────────────────────────────────────
    reg.given(
        "an editable setup-anchored 2D sketch with a rectangle entity exists",
        given_r2_sketch_sk_edit_exists,
    );
    reg.given(
        "a flat-endmill cutter exists in the project tool library",
        given_r2_flat_cutter_exists,
    );
    reg.given(
        "a custom flat-endmill cutter exists in the global tool library",
        |w| dispatch_store(w, CliCommandCoverageAction::ToolsGlobalSeedFlat),
    );
    reg.given(
        "a manual cutting preset exists on the project cutter",
        given_r2_manual_preset_exists,
    );
    reg.given(
        "a derived cutting preset exists on the project cutter",
        given_r2_derived_preset_exists,
    );
    reg.given(
        "a secondary carryover setup exists in the project",
        given_r2_second_setup_carry,
    );
    reg.given(
        "a secondary carryover setup linked to setup 0 carryover exists in the project",
        given_r2_second_setup_carry_linked,
    );
    reg.given(
        "setup 0 has indexed rotary kinematics enabled",
        given_r2_setup0_indexed_rotary,
    );
    reg.given(
        "setup 0 restricts target bodies to index 0",
        given_r2_setup0_target_bodies_0,
    );
    reg.given_param(
        "a {family:CliOpStrategyFamily} operation has been added to setup 0 via the command-line",
        |w, family: CliOpStrategyFamily| {
            dispatch_store(w, CliCommandCoverageAction::OpAddStrategyFamily(family))
        },
    );
    reg.given(
        "a primary facing operation exists in setup 0",
        given_r2_op_life_1_exists,
    );
    reg.given(
        "setup 0 contains primary and secondary facing operations",
        given_r2_ops_life_1_and_2_exist,
    );
    reg.given_param(
        "a parametric {fixture:WorkholdingFixtureKind} fixture has been added via the command-line",
        |w, fixture: WorkholdingFixtureKind| {
            dispatch_store(
                w,
                CliCommandCoverageAction::WorkholdingAddParametricKind(fixture),
            )
        },
    );
    reg.given(
        "a shared box keep-out region exists in the project",
        given_r2_keepout_ko_box_1_exists,
    );
    reg.given_param(
        "a custom {domain:CliProfileDomain} profile has been cloned via the command-line",
        |w, domain: CliProfileDomain| {
            dispatch_store(w, CliCommandCoverageAction::ProfileCustomSeedCloned(domain))
        },
    );
    reg.given_param(
        "an exported custom {domain:CliProfileDomain} profile file exists on disk",
        |w, domain: CliProfileDomain| {
            dispatch_store(
                w,
                CliCommandCoverageAction::ProfileCustomSeedExported(domain),
            )
        },
    );
    reg.given(
        "the facing operation has aggressive cutting parameters",
        given_r2_facing_op_aggressive,
    );
    reg.given(
        "the facing operation references a missing tool ID",
        given_r2_facing_op_missing_tool,
    );
    reg.given("a packed portable chipz archive exists on disk", |w| {
        dispatch_store(w, CliCommandCoverageAction::PipelineBundleSeedPacked)
    });

    // ── Feature 1: Sketches & Tools ──────────────────────────────────────────────────────────────
    reg.when(
        "I create a setup-anchored 2D sketch via the command-line",
        |w| dispatch_store(w, CliCommandCoverageAction::SketchCreateSetupXy),
    );
    reg.when(
        "I author geometric primitives in the setup-anchored sketch via the command-line",
        |w| dispatch_store(w, CliCommandCoverageAction::SketchAuthorPrimitives),
    );
    reg.then(
        "the command-line sketch inspection reports at least 3 entities, 1 closed region, and 4 bolt holes",
        then_sketch_primitives,
    );

    reg.when(
        "I move the rectangle sketch entity via the command-line",
        |w| dispatch_store(w, CliCommandCoverageAction::SketchMoveEntity),
    );
    reg.then(
        "the rectangle sketch entity persists its translated position",
        then_sketch_moved,
    );

    reg.when(
        "I enable construction state on the rectangle sketch entity via the command-line",
        |w| dispatch_store(w, CliCommandCoverageAction::SketchSetConstruction),
    );
    reg.then(
        "the rectangle sketch entity is marked as construction geometry",
        then_sketch_construction_enabled,
    );

    reg.when(
        "I remove the rectangle sketch entity via the command-line",
        |w| dispatch_store(w, CliCommandCoverageAction::SketchRemoveEntity),
    );
    reg.then(
        "the rectangle sketch entity is absent from the editable 2D sketch",
        then_sketch_entity_removed,
    );

    reg.when(
        "I extract 2D machining features from an aligned setup-anchored sketch via the command-line",
        |w| dispatch_store(w, CliCommandCoverageAction::SketchExtractAlignedFeatures),
    );
    reg.then(
        "the command-line feature extraction JSON reports aligned true with at least 1 extracted feature",
        then_sketch_extract,
    );

    reg.when(
        "I submit invalid 2D sketch polygon and bolt-circle parameters via the command-line",
        |w| dispatch_store(w, CliCommandCoverageAction::SketchRejectInvalidParams),
    );
    reg.then(
        "every invalid command-line sketch request exits non-zero with a non-empty diagnostic message",
        then_reject_batch_exact,
    );

    reg.when(
        "I extract features from a vertical side-face sketch via the command-line",
        |w| dispatch_store(w, CliCommandCoverageAction::SketchRejectMisalignedSideFace),
    );
    reg.then(
        "the command-line feature extraction exits non-zero",
        then_sketch_misaligned_nonzero,
    );
    reg.then(
        "the command-line feature extraction reports error kind sketch-not-aligned-with-setup-z",
        then_sketch_misaligned_kind,
    );

    reg.when(
        "I add a dovetail specialty cutter to the project tool library via the command-line",
        |w| dispatch_store(w, CliCommandCoverageAction::ToolsProjectAddDovetail),
    );
    reg.then(
        "the project tool library contains the added dovetail specialty cutter",
        then_tools_project_contains_dovetail,
    );

    reg.when_template(
        "I edit the project flat-endmill cutter to diameter {dia:VarNum} mm and {flutes:VarInt} flutes via the command-line",
        when_tools_project_edit_flat,
    );
    reg.then_template(
        "the project flat-endmill cutter persists diameter {dia:VarNum} mm and {flutes:VarInt} flutes",
        then_tools_project_edit_flat,
    );

    reg.when(
        "I add a custom flat-endmill cutter to the global tool library via the command-line",
        |w| dispatch_store(w, CliCommandCoverageAction::ToolsGlobalAdd),
    );
    reg.then(
        "the global tool library lists the custom flat-endmill cutter",
        then_tools_global_lists_cutter,
    );

    reg.when(
        "I list preferred global cutters for carvera-air via the command-line",
        |w| dispatch_store(w, CliCommandCoverageAction::ToolsGlobalListPreferred),
    );
    reg.then(
        "the global tool library JSON reports at least 1 preferred cutter",
        then_tools_global_preferred,
    );

    reg.when(
        "I duplicate the custom global flat-endmill cutter via the command-line",
        |w| dispatch_store(w, CliCommandCoverageAction::ToolsGlobalDuplicate),
    );
    reg.then(
        "the global tool library contains the duplicated cutter",
        then_tools_global_duplicated,
    );

    reg.when(
        "I remove the custom flat-endmill cutter from the global tool library via the command-line",
        |w| dispatch_store(w, CliCommandCoverageAction::ToolsGlobalRemove),
    );
    reg.then(
        "the custom flat-endmill cutter is absent from the global tool library",
        then_tools_global_removed,
    );

    reg.when(
        "I submit an unknown cutter type and a duplicate tool ID via the command-line",
        |w| dispatch_store(w, CliCommandCoverageAction::ToolsRejectInvalidAndDuplicate),
    );
    reg.then(
        "both invalid command-line tool requests exit non-zero with non-empty error messages",
        then_reject_batch_exact,
    );

    reg.when("I add a manual cutting preset via the command-line", |w| {
        dispatch_store(w, CliCommandCoverageAction::ToolsPresetAddManual)
    });
    reg.then(
        "the project cutter contains the manual cutting preset",
        then_preset_manual_present,
    );

    reg.when(
        "I derive a material cutting preset via the command-line",
        |w| dispatch_store(w, CliCommandCoverageAction::ToolsPresetAddDerived),
    );
    reg.then(
        "the project cutter contains the derived cutting preset",
        then_preset_derived_present,
    );

    reg.when_template(
        "I overwrite the manual cutting preset with {rpm:VarInt} RPM via the command-line",
        when_preset_overwrite_manual,
    );
    reg.then_template(
        "the manual cutting preset persists {rpm:VarInt} RPM",
        then_preset_overwritten_rpm,
    );

    reg.when(
        "I delete the derived cutting preset via the command-line",
        |w| dispatch_store(w, CliCommandCoverageAction::ToolsPresetDeleteDerived),
    );
    reg.then(
        "the derived cutting preset is absent from the project cutter",
        then_preset_deleted_absent,
    );

    reg.when(
        "I run command-line chip-thinning calculations at narrow and wide radial engagements",
        |w| dispatch_store(w, CliCommandCoverageAction::ToolsCalcRadialChipThinning),
    );
    reg.then(
        "the command-line calculator JSON reports a boosted chip-thinning multiplier at narrow engagement",
        then_calc_narrow_boosted,
    );
    reg.then(
        "the command-line calculator JSON reports unity multiplier at wide engagement",
        then_calc_wide_unity,
    );

    reg.when(
        "I run command-line speeds-and-feeds calculations with conflicting or zero cutting parameters",
        |w| dispatch_store(w, CliCommandCoverageAction::ToolsCalcRejectInvalidParams),
    );
    reg.then(
        "every invalid command-line calculator request exits non-zero with a non-empty error message",
        then_reject_batch_exact,
    );

    reg.when(
        "I match tool cutting presets for project and exotic materials via the command-line",
        |w| dispatch_store(w, CliCommandCoverageAction::ToolsMatchPresetMaterial),
    );
    reg.then(
        "command-line preset matching returns non-empty human output",
        then_match_preset_human,
    );
    reg.then(
        "command-line preset matching returns a resolved or derived preset object",
        then_match_preset_resolved,
    );

    reg.when(
        "I import a Fusion JSON tool library via the command-line",
        |w| dispatch_store(w, CliCommandCoverageAction::ToolsImportFusionLibrary),
    );
    reg.then(
        "the imported ChipCutter tool library persists 2 cutters and 2 cutting presets",
        then_fusion_import,
    );

    // ── Feature 2: Setup, Transforms, Operations, Workholding ────────────────────────────────────
    reg.when_param(
        "I configure {mode:CliStockMode} stock on the setup via the command-line",
        |w, mode: CliStockMode| {
            dispatch_store(w, CliCommandCoverageAction::SetupConfigureStock(mode))
        },
    );
    reg.then_param(
        "the reloaded project persists {mode:CliStockMode} stock and the command-line JSON echoes the setup ID",
        then_single_stock_mode,
    );

    reg.when(
        "I probe a fixture datum pin for the setup work coordinate system via the command-line",
        |w| dispatch_store(w, CliCommandCoverageAction::SetupProbeWcsDatumPin),
    );
    reg.when(
        "I align the setup work coordinate system to a model face via the command-line",
        when_setup_align_wcs_face,
    );
    reg.then(
        "the command-line setup WCS JSON reports a probed datum pin",
        then_wcs_probed_pin,
    );
    reg.then(
        "the command-line setup WCS alignment persists in the reloaded project",
        then_wcs_alignment_persisted,
    );

    reg.when(
        "I link stock carryover on the secondary carryover setup from setup 0 via the command-line",
        |w| dispatch_store(w, CliCommandCoverageAction::SetupCarryoverLink),
    );
    reg.then(
        "the secondary carryover setup persists carryover from setup 0",
        then_carryover_linked,
    );

    reg.when(
        "I clear stock carryover on the secondary carryover setup via the command-line",
        |w| dispatch_store(w, CliCommandCoverageAction::SetupCarryoverClear),
    );
    reg.then(
        "the secondary carryover setup has no stock carryover link",
        then_carryover_cleared,
    );

    reg.when(
        "I submit invalid setup stock and work coordinate flags via the command-line",
        |w| dispatch_store(w, CliCommandCoverageAction::SetupRejectInvalidStockAndWcs),
    );
    reg.then(
        "every invalid command-line setup request exits non-zero with a non-empty diagnostic message",
        then_reject_batch_exact,
    );

    reg.when(
        "I enable indexed 4th-axis rotary kinematics on setup 0 via the command-line",
        |w| dispatch_store(w, CliCommandCoverageAction::SetupEnableIndexedRotary),
    );
    reg.then(
        "setup 0 persists indexed rotary kinematics",
        then_rotary_indexed_enabled,
    );

    reg.when(
        "I disable rotary kinematics on setup 0 via the command-line",
        |w| dispatch_store(w, CliCommandCoverageAction::SetupDisableRotary),
    );
    reg.then(
        "setup 0 has rotary kinematics disabled",
        then_rotary_disabled,
    );

    reg.when(
        "I set setup 0 post profile to grbl via the command-line",
        |w| dispatch_store(w, CliCommandCoverageAction::SetupSetPostGrbl),
    );
    reg.then("setup 0 persists post profile grbl", then_setup_post_grbl);

    reg.when(
        "I restrict setup 0 target bodies to index 0 via the command-line",
        |w| dispatch_store(w, CliCommandCoverageAction::SetupRestrictTargetBodies),
    );
    reg.then(
        "setup 0 restricts target bodies to index 0",
        then_target_bodies_restricted,
    );

    reg.when(
        "I clear setup 0 target bodies back to all via the command-line",
        |w| dispatch_store(w, CliCommandCoverageAction::SetupClearTargetBodies),
    );
    reg.then(
        "setup 0 has empty target body restrictions",
        then_target_bodies_empty,
    );

    reg.when_param(
        "I apply command-line model transforms at {scope:CliTransformScope} scope",
        |w, scope: CliTransformScope| {
            dispatch_store(w, CliCommandCoverageAction::TransformAtScope(scope))
        },
    );
    reg.then_param(
        "the reloaded project persists the {scope:CliTransformScope} transform with non-empty command-line output",
        then_single_transform_scope,
    );

    reg.when(
        "I submit non-rigid scaling and mirroring on a setup-pose transform via the command-line",
        |w| dispatch_store(w, CliCommandCoverageAction::TransformRejectNonRigidSetup),
    );
    reg.then(
        "both non-rigid command-line setup transform requests exit non-zero with non-empty error messages",
        then_reject_batch_exact,
    );

    reg.when_param(
        "I add a {family:CliOpStrategyFamily} operation via the command-line",
        |w, family: CliOpStrategyFamily| {
            dispatch_store(w, CliCommandCoverageAction::OpAddStrategyFamily(family))
        },
    );
    reg.then_param(
        "the reloaded project contains the added {family:CliOpStrategyFamily} operation",
        then_op_family_added,
    );

    reg.when_param(
        "I edit the {family:CliOpStrategyFamily} operation via the command-line",
        |w, family: CliOpStrategyFamily| {
            dispatch_store(w, CliCommandCoverageAction::OpEditStrategyFamily(family))
        },
    );
    reg.then_param(
        "the command-line operation JSON confirms the persisted {family:CliOpStrategyFamily} operation ID",
        then_op_family_edited,
    );

    reg.when(
        "I bind CAD geometry and a 2D sketch region to command-line operations",
        |w| dispatch_store(w, CliCommandCoverageAction::OpSelectCadAndSketch),
    );
    reg.then(
        "the command-line operation selection outputs exit zero",
        then_op_select_exits_zero,
    );
    reg.then(
        "the reloaded project persists the bound operation geometry",
        then_op_select_persisted,
    );

    reg.when(
        "I suppress the primary facing operation via the command-line",
        |w| dispatch_store(w, CliCommandCoverageAction::OpSuppressSingle),
    );
    reg.then(
        "the primary facing operation is suppressed in setup 0",
        then_op_suppressed_in_setup0,
    );

    reg.when(
        "I duplicate the primary facing operation as Dup Op via the command-line",
        |w| dispatch_store(w, CliCommandCoverageAction::OpDuplicateSingle),
    );
    reg.then(
        "setup 0 contains the duplicated operation Dup Op",
        then_op_duplicated_in_setup0,
    );

    reg.when(
        "I reorder the secondary facing operation to index 0 via the command-line",
        |w| dispatch_store(w, CliCommandCoverageAction::OpReorderSingle),
    );
    reg.then(
        "the secondary facing operation appears first in setup 0",
        then_op_reordered_first_in_setup0,
    );

    reg.when(
        "I remove the secondary facing operation via the command-line",
        |w| dispatch_store(w, CliCommandCoverageAction::OpRemoveSingle),
    );
    reg.then(
        "the secondary facing operation is absent from setup 0",
        then_op_removed_from_setup0,
    );

    reg.when(
        "I submit an unknown operation strategy and invalid cutting overrides via the command-line",
        |w| dispatch_store(w, CliCommandCoverageAction::OpRejectInvalidInputs),
    );
    reg.then(
        "every invalid command-line operation request exits non-zero with a non-empty diagnostic message",
        then_reject_batch_exact,
    );

    reg.when_param(
        "I add a parametric {fixture:WorkholdingFixtureKind} fixture via the command-line",
        |w, fixture: WorkholdingFixtureKind| {
            dispatch_store(
                w,
                CliCommandCoverageAction::WorkholdingAddParametricKind(fixture),
            )
        },
    );
    reg.then_param(
        "the setup workholding list includes the added {fixture:WorkholdingFixtureKind} fixture ID",
        then_workholding_fixture_added,
    );

    reg.when_param(
        "I remove the parametric {fixture:WorkholdingFixtureKind} fixture via the command-line",
        |w, fixture: WorkholdingFixtureKind| {
            dispatch_store(
                w,
                CliCommandCoverageAction::WorkholdingRemoveParametricKind(fixture),
            )
        },
    );
    reg.then(
        "the setup workholding list has 0 fixtures",
        then_workholding_fixture_list_empty,
    );

    reg.when(
        "I add a modular fixture plate with snapped dowel pin and clamp via the command-line",
        |w| dispatch_store(w, CliCommandCoverageAction::WorkholdingPlatePinAndClamp),
    );
    reg.then(
        "the command-line workholding JSON reports a fixture ID, pin ID, and clamp ID",
        then_workholding_plate,
    );

    reg.when_param(
        "I run the command-line {wizard:WorkholdingWizardKind} workholding wizard",
        |w, wizard: WorkholdingWizardKind| {
            dispatch_store(w, CliCommandCoverageAction::WorkholdingRunWizard(wizard))
        },
    );
    reg.then_param(
        "the command-line {wizard:WorkholdingWizardKind} wizard JSON confirms generated multi-setup outputs",
        then_workholding_wizard,
    );

    reg.when(
        "I submit invalid workholding fixture presets and parameters via the command-line",
        |w| dispatch_store(w, CliCommandCoverageAction::WorkholdingRejectInvalidInputs),
    );
    reg.then(
        "every invalid command-line workholding request exits non-zero with a non-empty diagnostic message",
        then_reject_batch_exact,
    );

    // ── Feature 3: Project, Keepout, Profiles, Pipeline ──────────────────────────────────────────
    reg.when("I create a pure-2D project via the command-line", |w| {
        dispatch_store(w, CliCommandCoverageAction::ProjectNewPure2d)
    });
    reg.then(
        "the command-line project JSON reports pure-2D mode enabled",
        then_project_pure_2d,
    );

    reg.when(
        "I update the project material to aluminum-6061-t6 via the command-line",
        |w| dispatch_store(w, CliCommandCoverageAction::ProjectSetPropertiesMaterial),
    );
    reg.then(
        "the command-line project JSON reports material aluminum-6061-t6",
        then_project_material_alu,
    );

    reg.when("I run canonical project save via the command-line", |w| {
        dispatch_store(w, CliCommandCoverageAction::ProjectCanonicalSave)
    });
    reg.then(
        "the command-line save JSON reports schema version at least 1",
        then_project_schema_version,
    );

    reg.when(
        "I preview a command-line machine swap in dry-run mode",
        |w| dispatch_store(w, CliCommandCoverageAction::ProjectMachineSwapDryRun),
    );
    reg.then(
        "the command-line dry-run prints human preview output",
        then_machine_swap_dry_run,
    );

    reg.when("I apply a command-line machine swap to generic", |w| {
        dispatch_store(w, CliCommandCoverageAction::ProjectMachineSwapApply)
    });
    reg.then(
        "the command-line swap JSON reports target machine generic",
        then_machine_swap_applied,
    );

    reg.when(
        "I author a shared box keep-out region via the command-line",
        |w| dispatch_store(w, CliCommandCoverageAction::KeepoutAddBox),
    );
    reg.then(
        "the reloaded project contains the shared box keep-out region",
        then_keepout_ko_box_1_present,
    );

    reg.when_template(
        "I edit the shared box keep-out radial clearance to {radial:VarNum} mm via the command-line",
        when_keepout_edit_clearance,
    );
    reg.then_template(
        "the shared box keep-out region persists radial clearance {radial:VarNum} mm",
        then_keepout_ko_box_1_clearance,
    );

    reg.when(
        "I apply the shared box keep-out region to setup 0 via the command-line",
        |w| dispatch_store(w, CliCommandCoverageAction::KeepoutApplyToSetup),
    );
    reg.then(
        "the command-line keep-out JSON confirms setup application",
        then_keepout_applied_to_setup,
    );

    reg.when(
        "I remove the shared box keep-out region via the command-line",
        |w| dispatch_store(w, CliCommandCoverageAction::KeepoutRemoveBox),
    );
    reg.then(
        "the shared box keep-out region is absent from the reloaded project",
        then_keepout_ko_box_1_absent,
    );

    reg.when_param(
        "I clone a custom {domain:CliProfileDomain} profile via the command-line",
        |w, domain: CliProfileDomain| {
            dispatch_store(w, CliCommandCoverageAction::ProfileCustomClone(domain))
        },
    );
    reg.then_param(
        "the custom {domain:CliProfileDomain} profile is listed in the catalog",
        then_profile_custom_listed,
    );

    reg.when_param(
        "I edit the custom {domain:CliProfileDomain} profile via the command-line",
        |w, domain: CliProfileDomain| {
            dispatch_store(w, CliCommandCoverageAction::ProfileCustomEdit(domain))
        },
    );
    reg.then_param(
        "the command-line {domain:CliProfileDomain} profile JSON reports action edit",
        then_profile_custom_edited,
    );

    reg.when_param(
        "I export the custom {domain:CliProfileDomain} profile via the command-line",
        |w, domain: CliProfileDomain| {
            dispatch_store(w, CliCommandCoverageAction::ProfileCustomExport(domain))
        },
    );
    reg.then_param(
        "the exported {domain:CliProfileDomain} profile file exists on disk",
        then_profile_custom_exported,
    );

    reg.when_param(
        "I delete the custom {domain:CliProfileDomain} profile via the command-line",
        |w, domain: CliProfileDomain| {
            dispatch_store(w, CliCommandCoverageAction::ProfileCustomDelete(domain))
        },
    );
    reg.then_param(
        "the custom {domain:CliProfileDomain} profile is absent from the catalog",
        then_profile_custom_absent,
    );

    reg.when_param(
        "I import the custom {domain:CliProfileDomain} profile file via the command-line",
        |w, domain: CliProfileDomain| {
            dispatch_store(w, CliCommandCoverageAction::ProfileCustomImport(domain))
        },
    );

    reg.when_param(
        "I attempt to edit a built-in {domain:CliProfileDomain} profile via the command-line",
        |w, domain: CliProfileDomain| {
            dispatch_store(
                w,
                CliCommandCoverageAction::ProfileRejectBuiltinEdit(domain),
            )
        },
    );
    reg.when_param(
        "I attempt to delete a built-in {domain:CliProfileDomain} profile via the command-line",
        |w, domain: CliProfileDomain| {
            dispatch_store(
                w,
                CliCommandCoverageAction::ProfileRejectBuiltinDelete(domain),
            )
        },
    );
    reg.then_param(
        "the command-line mutation on the built-in {domain:CliProfileDomain} profile exits non-zero",
        then_profile_builtin_single_reject,
    );

    reg.when(
        "I run filtered command-line toolpath generation with CL-data export",
        |w| dispatch_store(w, CliCommandCoverageAction::PipelineFilteredGenerateClData),
    );
    reg.then(
        "the command-line generate JSON reports passed true",
        then_filtered_generate_passed,
    );
    reg.then(
        "the command-line generate writes a schema version 1 CL-data bundle",
        then_filtered_generate_cl_bundle,
    );

    reg.when_param(
        "I inspect a {format:CliInspectFormatKind} file via the command-line",
        |w, format: CliInspectFormatKind| {
            dispatch_store(w, CliCommandCoverageAction::PipelineInspectFormat(format))
        },
    );
    reg.then_param(
        "the command-line inspect JSON reports kind {format:CliInspectFormatKind}",
        then_inspect_single_format,
    );

    reg.when(
        "I run strict advisor check on the operation via the command-line",
        |w| dispatch_store(w, CliCommandCoverageAction::PipelineAdvisorStrictCheck),
    );
    reg.then(
        "the strict command-line advisor check exits non-zero",
        then_advisor_strict_failed,
    );

    reg.when(
        "I run advisor auto-fix on the project via the command-line",
        |w| dispatch_store(w, CliCommandCoverageAction::PipelineAdvisorAutoFix),
    );
    reg.then(
        "the command-line advisor fix JSON reports at least 1 applied fix",
        then_advisor_fix_applied,
    );

    reg.when(
        "I run command-line reach analysis for an operation and an oversized short tool",
        |w| dispatch_store(w, CliCommandCoverageAction::PipelineReachAnalysis),
    );
    reg.then(
        "the command-line reach JSON reports a positive tool diameter",
        then_reach_positive_diameter,
    );
    reg.then(
        "the command-line reach JSON reports a non-empty setup ID",
        then_reach_setup_id,
    );

    reg.when(
        "I run standalone G-code verification across box bounds, cylindrical stock, and tool overrides via the command-line",
        |w| dispatch_store(w, CliCommandCoverageAction::PipelineVerifyGcodeOptions),
    );
    reg.then(
        "the command-line verification reports passed true across stock shapes",
        then_verify_gcode_shapes_passed,
    );
    reg.then(
        "the command-line verification exports a final stock STL",
        then_verify_gcode_stl_exported,
    );

    reg.when(
        "I run strict standalone G-code verification on a program with a rapid plunge crash via the command-line",
        |w| dispatch_store(w, CliCommandCoverageAction::PipelineVerifyGcodeStrictCrash),
    );
    reg.then(
        "the strict command-line G-code verification exits non-zero with a human-readable collision report",
        then_verify_gcode_crash,
    );

    reg.when(
        "I run command-line project validation with toolpath generation and cutting physics",
        |w| dispatch_store(w, CliCommandCoverageAction::PipelineValidatePhysicsPass),
    );
    reg.then(
        "the command-line validation outputs report Validation PASSED",
        then_validate_banner_passed,
    );
    reg.then(
        "the command-line validation JSON includes a physics summary",
        then_validate_physics_json,
    );

    reg.when("I run command-line project validation", |w| {
        dispatch_store(
            w,
            CliCommandCoverageAction::PipelineValidateRejectMissingTool,
        )
    });
    reg.when(
        "I run strict-physics command-line project validation",
        |w| {
            dispatch_store(
                w,
                CliCommandCoverageAction::PipelineValidateRejectStrictPhysics,
            )
        },
    );
    reg.then(
        "the command-line validation exits non-zero with error diagnostics",
        then_reject_batch_exact,
    );

    reg.when(
        "I run command-line tri-dexel stock simulation with metrology reports",
        |w| dispatch_store(w, CliCommandCoverageAction::PipelineSimulateTriDexel),
    );
    reg.when(
        "I run command-line heightmap stock simulation with ray probes",
        |w| dispatch_store(w, CliCommandCoverageAction::PipelineSimulateHeightmap),
    );
    reg.then(
        "the command-line tri-dexel simulation reports hit ray probes",
        then_simulate_tridexel_probes,
    );
    reg.then(
        "the command-line tri-dexel simulation reports smooth preview metrics",
        then_simulate_smooth_preview,
    );
    reg.then(
        "the command-line tri-dexel simulation reports surface finish metrics",
        then_simulate_surface_finish,
    );
    reg.then(
        "the command-line heightmap simulation reports hit ray probes",
        then_simulate_heightmap_probes,
    );
    reg.then(
        "the command-line heightmap simulation reports smooth preview metrics",
        then_simulate_smooth_preview,
    );
    reg.then(
        "the command-line simulation exports a final stock STL",
        then_simulate_stock_stl,
    );

    reg.when(
        "I build multi-setup carryover G-code via the command-line",
        |w| {
            dispatch_store(
                w,
                CliCommandCoverageAction::PipelineBuildMultiSetupCarryover,
            )
        },
    );
    reg.then(
        "the command-line build prints Build SUCCEEDED",
        then_carryover_build_banner,
    );
    reg.then(
        "the command-line build writes a build summary with at least 2 files",
        then_carryover_build_files,
    );

    reg.when(
        "I run in-place associative STEP reload via the command-line",
        |w| dispatch_store(w, CliCommandCoverageAction::PipelineReloadStepInPlace),
    );
    reg.then(
        "the command-line reload prints Associative STEP Reload",
        then_reload_step_banner,
    );
    reg.then(
        "the command-line reload JSON reports passed true",
        then_reload_step_json,
    );

    reg.when(
        "I pack the project into a portable chipz archive via the command-line",
        |w| dispatch_store(w, CliCommandCoverageAction::PipelineBundlePack),
    );
    reg.then(
        "the portable chipz archive exists on disk",
        then_bundle_packed_exists,
    );

    reg.when(
        "I unpack the portable chipz archive via the command-line",
        |w| dispatch_store(w, CliCommandCoverageAction::PipelineBundleUnpack),
    );
    reg.then(
        "the unpacked project reloads with matching setup count",
        then_bundle_unpacked_setups,
    );
}

// ── Prerequisite Given Handlers ──────────────────────────────────────────────────────────────────

fn given_r2_sketch_sk_edit_exists(world: &mut BddWorld) -> Result<(), StepError> {
    let mut project = world.edit_project_doc()?;
    let setup_id = project.setups[0].id.clone();
    let mut sk = SketchLayer::new("sk_edit", "Edit Sketch", &setup_id);
    sk.entities.push(SketchEntityEntry {
        id: "e_rect_1".to_string(),
        name: "Rect 1".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            x: ParamLength::from_mm(0.0),
            y: ParamLength::from_mm(0.0),
            width: ParamLength::from_mm(20.0),
            height: ParamLength::from_mm(12.0),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
            anchor: RectAnchorMode::FrontLeft,
        },
    });
    sk.rebuild_regions(None);
    project.sketches.push(sk);
    Ok(())
}

fn given_r2_flat_cutter_exists(world: &mut BddWorld) -> Result<(), StepError> {
    let mut project = world.edit_project_doc()?;
    let tool = flat_endmill("t_flat_r2", 1, 6.0).build();
    project.ensure_tool_embedded(&tool);
    Ok(())
}

fn make_r2_preset(id: &str, rpm: f64) -> CuttingPreset {
    CuttingPreset {
        id: id.to_string(),
        name: format!("Seeded {id}"),
        material: "Aluminum 6061-T6".to_string(),
        material_id: Some("aluminum-6061-t6".to_string()),
        spindle_rpm: rpm,
        surface_speed_m_min: 180.0,
        chipload_mm_tooth: 0.035,
        cutting_feed_mm_min: 1100.0,
        lead_feed_mm_min: 800.0,
        ramp_feed_mm_min: 400.0,
        plunge_feed_mm_min: 300.0,
        default_stepdown_mm: 2.0,
        default_stepover_mm: 2.4,
        optimal_load_mm: None,
        coolant_override: None,
    }
}

fn given_r2_manual_preset_exists(world: &mut BddWorld) -> Result<(), StepError> {
    let mut project = world.edit_project_doc()?;
    let tool = project
        .tools
        .first_mut()
        .ok_or_else(|| StepError::MissingState("project tool".to_string()))?;
    tool.presets.push(make_r2_preset("al_manual_sfm", 12000.0));
    Ok(())
}

fn given_r2_derived_preset_exists(world: &mut BddWorld) -> Result<(), StepError> {
    let mut project = world.edit_project_doc()?;
    let tool = project
        .tools
        .first_mut()
        .ok_or_else(|| StepError::MissingState("project tool".to_string()))?;
    tool.presets.push(make_r2_preset("al_derived_ovr", 11000.0));
    Ok(())
}

fn given_r2_second_setup_carry(world: &mut BddWorld) -> Result<(), StepError> {
    let mut project = world.edit_project_doc()?;
    project
        .setups
        .push(Setup::new("s_carry", "Op 2 Carry", WorkOffsetSlot::G55));
    Ok(())
}

fn given_r2_second_setup_carry_linked(world: &mut BddWorld) -> Result<(), StepError> {
    let mut project = world.edit_project_doc()?;
    let s0_id = project.setups[0].id.clone();
    let mut s2 = Setup::new("s_carry", "Op 2 Carry", WorkOffsetSlot::G55);
    s2.carryover_from_setup_id = Some(s0_id);
    project.setups.push(s2);
    Ok(())
}

fn given_r2_setup0_indexed_rotary(world: &mut BddWorld) -> Result<(), StepError> {
    let mut project = world.edit_project_doc()?;
    project.setups[0].rotary.mode = RotaryDriveMode::Indexed3Plus1;
    Ok(())
}

fn given_r2_setup0_target_bodies_0(world: &mut BddWorld) -> Result<(), StepError> {
    let mut project = world.edit_project_doc()?;
    project.setups[0].target_bodies = vec![chip_cad::BodyId(0)];
    Ok(())
}

fn given_r2_op_life_1_exists(world: &mut BddWorld) -> Result<(), StepError> {
    let mut project = world.edit_project_doc()?;
    project.setups[0].operations.push(Operation::new(
        "op_life_1",
        "Life Op 1",
        OperationKind::Facing,
    ));
    Ok(())
}

fn given_r2_ops_life_1_and_2_exist(world: &mut BddWorld) -> Result<(), StepError> {
    let mut project = world.edit_project_doc()?;
    project.setups[0].operations.push(Operation::new(
        "op_life_1",
        "Life Op 1",
        OperationKind::Facing,
    ));
    project.setups[0].operations.push(Operation::new(
        "op_life_2",
        "Life Op 2",
        OperationKind::Facing,
    ));
    Ok(())
}

fn given_r2_keepout_ko_box_1_exists(world: &mut BddWorld) -> Result<(), StepError> {
    let mut project = world.edit_project_doc()?;
    project.avoid_regions.push(SharedAvoidRegion {
        id: "ko_box_1".to_string(),
        name: "Clamp Zone".to_string(),
        suppressed: false,
        selections: Vec::new(),
        fixture_ids: Vec::new(),
        radial_clearance: Some(ParamLength::from_mm(2.0)),
        axial_clearance: None,
    });
    Ok(())
}

fn given_r2_facing_op_aggressive(world: &mut BddWorld) -> Result<(), StepError> {
    let mut project = world.edit_project_doc()?;
    let op = project
        .setups
        .first_mut()
        .and_then(|s| s.operations.first_mut())
        .ok_or_else(|| StepError::MissingState("facing operation".to_string()))?;
    op.feed_overrides.spindle_rpm = Some(45_000.0);
    op.feed_overrides.cutting_feed_mm_min = Some(6_000.0);
    op.passes.max_stepdown = ParamLength::from_mm(10.0);
    Ok(())
}

fn given_r2_facing_op_missing_tool(world: &mut BddWorld) -> Result<(), StepError> {
    let mut project = world.edit_project_doc()?;
    let op = project
        .setups
        .first_mut()
        .and_then(|s| s.operations.first_mut())
        .ok_or_else(|| StepError::MissingState("facing operation".to_string()))?;
    op.tool_id = Some(ToolId("missing_tool_r2".to_string()));
    Ok(())
}

// ── Parameterized & Merged When Handlers ─────────────────────────────────────────────────────────

fn when_tools_project_edit_flat(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let diameter_mm = args.var_num("dia")?;
    let flutes = args.var_int("flutes")? as u32;
    dispatch_store(
        world,
        CliCommandCoverageAction::ToolsProjectEditFlat {
            diameter_mm,
            flutes,
        },
    )
}

fn when_preset_overwrite_manual(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let rpm = args.var_int("rpm")? as u32;
    dispatch_store(
        world,
        CliCommandCoverageAction::ToolsPresetOverwriteManual { rpm },
    )
}

fn when_keepout_edit_clearance(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let radial_clearance_mm = args.var_num("radial")?;
    dispatch_store(
        world,
        CliCommandCoverageAction::KeepoutEditClearance {
            radial_clearance_mm,
        },
    )
}

fn when_setup_align_wcs_face(world: &mut BddWorld) -> Result<(), StepError> {
    let prev_probed = matches!(
        world.cli_command_coverage.last_outcome,
        Some(CliCommandCoverageOutcome::WcsPinAlign(ref prev)) if prev.probed_pin_datum_present
    );
    dispatch_store(world, CliCommandCoverageAction::SetupAlignWcsToModelFace)?;
    if let Some(CliCommandCoverageOutcome::WcsPinAlign(ref mut cur)) =
        world.cli_command_coverage.last_outcome
    {
        cur.probed_pin_datum_present |= prev_probed;
    }
    Ok(())
}

// ── Shared Dispatch Helper ───────────────────────────────────────────────────────────────────────

fn dispatch_store(world: &mut BddWorld, action: CliCommandCoverageAction) -> Result<(), StepError> {
    let mut project = world
        .project_doc()
        .cloned()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let model_bytes = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let outcome = world.driver.cli_run_command_coverage_action(
        action,
        &mut project,
        model_bytes,
        &world.model_files,
    )?;
    world.mark_driver_exercised();
    world.install_project(project);
    world.cli_command_coverage.last_outcome = Some(outcome);
    Ok(())
}
