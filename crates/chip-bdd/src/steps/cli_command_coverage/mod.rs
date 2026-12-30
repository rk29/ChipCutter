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
        CliBuiltinProfileMutation, CliCustomProfileAction, CliGlobalToolAction,
        CliInspectFormatKind, CliOpLifecycleAction, CliOpStrategyFamily, CliPipelineCommandAction,
        CliPresetCrudAction, CliProfileDomain, CliProjectKeepoutAction, CliRejectDomain,
        CliSetupConfigAction, CliSimEngineKind, CliSketchEntityAction, CliStockMode,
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
        |world| {
            let mut project = world.edit_project_doc()?;
            let tool = flat_endmill("t_flat_r2", 1, 6.0).build();
            project.ensure_tool_embedded(&tool);
            Ok(())
        },
    );
    reg.given(
        "a custom flat-endmill cutter exists in the global tool library",
        |w| dispatch_store(w, CliCommandCoverageAction::ToolsGlobalSeedFlat),
    );
    reg.given(
        "a manual cutting preset exists on the project cutter",
        |world| {
            let mut project = world.edit_project_doc()?;
            let tool = require_state!(project.tools.first_mut(), "project tool");
            tool.presets.push(make_r2_preset("al_manual_sfm", 12000.0));
            Ok(())
        },
    );
    reg.given(
        "a derived cutting preset exists on the project cutter",
        |world| {
            let mut project = world.edit_project_doc()?;
            let tool = require_state!(project.tools.first_mut(), "project tool");
            tool.presets.push(make_r2_preset("al_derived_ovr", 11000.0));
            Ok(())
        },
    );
    reg.given(
        "a secondary carryover setup exists in the project",
        given_r2_second_setup_carry,
    );
    reg.given(
        "a secondary carryover setup linked to setup 0 carryover exists in the project",
        given_r2_second_setup_carry_linked,
    );
    reg.given("setup 0 has indexed rotary kinematics enabled", |world| {
        let mut project = world.edit_project_doc()?;
        project.setups[0].rotary.mode = RotaryDriveMode::Indexed3Plus1;
        Ok(())
    });
    reg.given("setup 0 restricts target bodies to index 0", |world| {
        let mut project = world.edit_project_doc()?;
        project.setups[0].target_bodies = vec![chip_cad::BodyId(0)];
        Ok(())
    });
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

    // ── Shared Rejection Template ────────────────────────────────────────────────────────────────
    reg.when_param(
        "I submit invalid {domain:CliRejectDomain} command-line parameters",
        |w, domain: CliRejectDomain| {
            let act = match domain {
                CliRejectDomain::Sketch => CliCommandCoverageAction::SketchRejectInvalidParams,
                CliRejectDomain::Tools => CliCommandCoverageAction::ToolsRejectInvalidAndDuplicate,
                CliRejectDomain::Calculator => {
                    CliCommandCoverageAction::ToolsCalcRejectInvalidParams
                }
                CliRejectDomain::Setup => CliCommandCoverageAction::SetupRejectInvalidStockAndWcs,
                CliRejectDomain::NonRigidTransform => {
                    CliCommandCoverageAction::TransformRejectNonRigidSetup
                }
                CliRejectDomain::Operation => CliCommandCoverageAction::OpRejectInvalidInputs,
                CliRejectDomain::Workholding => {
                    CliCommandCoverageAction::WorkholdingRejectInvalidInputs
                }
            };
            dispatch_store(w, act)
        },
    );
    reg.then_param(
        "every invalid {domain:CliRejectDomain} command-line request exits non-zero with a diagnostic message",
        |w, _domain: CliRejectDomain| then_reject_batch_exact(w),
    );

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
    reg.when_param(
        "I perform {action:CliSketchEntityAction} on the rectangle sketch entity via the command-line",
        |w, action: CliSketchEntityAction| {
            let act = match action {
                CliSketchEntityAction::Move => CliCommandCoverageAction::SketchMoveEntity,
                CliSketchEntityAction::SetConstruction => {
                    CliCommandCoverageAction::SketchSetConstruction
                }
                CliSketchEntityAction::Remove => CliCommandCoverageAction::SketchRemoveEntity,
            };
            dispatch_store(w, act)
        },
    );
    reg.then_param(
        "the command-line sketch {action:CliSketchEntityAction} change persists on the rectangle entity",
        then_sketch_entity_action,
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
    reg.when_param(
        "I run global tool library {action:CliGlobalToolAction} via the command-line",
        |w, action: CliGlobalToolAction| {
            let act = match action {
                CliGlobalToolAction::Add => CliCommandCoverageAction::ToolsGlobalAdd,
                CliGlobalToolAction::ListPreferred => {
                    CliCommandCoverageAction::ToolsGlobalListPreferred
                }
                CliGlobalToolAction::Duplicate => CliCommandCoverageAction::ToolsGlobalDuplicate,
                CliGlobalToolAction::Remove => CliCommandCoverageAction::ToolsGlobalRemove,
            };
            dispatch_store(w, act)
        },
    );
    reg.then_param(
        "the command-line global tool library confirms {action:CliGlobalToolAction}",
        then_global_tool_action,
    );
    reg.when_param(
        "I run cutting preset {action:CliPresetCrudAction} via the command-line",
        |w, action: CliPresetCrudAction| {
            let act = match action {
                CliPresetCrudAction::AddManual => CliCommandCoverageAction::ToolsPresetAddManual,
                CliPresetCrudAction::DeriveMaterial => {
                    CliCommandCoverageAction::ToolsPresetAddDerived
                }
                CliPresetCrudAction::DeleteDerived => {
                    CliCommandCoverageAction::ToolsPresetDeleteDerived
                }
            };
            dispatch_store(w, act)
        },
    );
    reg.then_param(
        "the project cutter confirms cutting preset {action:CliPresetCrudAction}",
        then_preset_crud_action,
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
    reg.when_param(
        "I apply setup configuration {action:CliSetupConfigAction} via the command-line",
        |w, action: CliSetupConfigAction| {
            let act = match action {
                CliSetupConfigAction::LinkCarryover => CliCommandCoverageAction::SetupCarryoverLink,
                CliSetupConfigAction::ClearCarryover => {
                    CliCommandCoverageAction::SetupCarryoverClear
                }
                CliSetupConfigAction::EnableIndexedRotary => {
                    CliCommandCoverageAction::SetupEnableIndexedRotary
                }
                CliSetupConfigAction::DisableRotary => CliCommandCoverageAction::SetupDisableRotary,
                CliSetupConfigAction::SetPostGrbl => CliCommandCoverageAction::SetupSetPostGrbl,
                CliSetupConfigAction::RestrictTargetBodies => {
                    CliCommandCoverageAction::SetupRestrictTargetBodies
                }
                CliSetupConfigAction::ClearTargetBodies => {
                    CliCommandCoverageAction::SetupClearTargetBodies
                }
            };
            dispatch_store(w, act)
        },
    );
    reg.then_param(
        "the reloaded project persists setup configuration {action:CliSetupConfigAction}",
        then_setup_config_action,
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
    reg.when_param(
        "I run operation lifecycle {action:CliOpLifecycleAction} on setup 0 via the command-line",
        |w, action: CliOpLifecycleAction| {
            let act = match action {
                CliOpLifecycleAction::Suppress => CliCommandCoverageAction::OpSuppressSingle,
                CliOpLifecycleAction::Duplicate => CliCommandCoverageAction::OpDuplicateSingle,
                CliOpLifecycleAction::ReorderFirst => CliCommandCoverageAction::OpReorderSingle,
                CliOpLifecycleAction::Remove => CliCommandCoverageAction::OpRemoveSingle,
            };
            dispatch_store(w, act)
        },
    );
    reg.then_param(
        "setup 0 persists operation lifecycle {action:CliOpLifecycleAction}",
        then_op_lifecycle_action,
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

    // ── Feature 3: Project, Keepout, Profiles, Pipeline ──────────────────────────────────────────
    reg.when_param(
        "I run project command {action:CliProjectKeepoutAction} via the command-line",
        |w, action: CliProjectKeepoutAction| {
            let act = match action {
                CliProjectKeepoutAction::NewPure2d => CliCommandCoverageAction::ProjectNewPure2d,
                CliProjectKeepoutAction::SetMaterialAl6061 => {
                    CliCommandCoverageAction::ProjectSetPropertiesMaterial
                }
                CliProjectKeepoutAction::CanonicalSave => {
                    CliCommandCoverageAction::ProjectCanonicalSave
                }
                CliProjectKeepoutAction::MachineSwapDryRun => {
                    CliCommandCoverageAction::ProjectMachineSwapDryRun
                }
                CliProjectKeepoutAction::MachineSwapApply => {
                    CliCommandCoverageAction::ProjectMachineSwapApply
                }
                CliProjectKeepoutAction::KeepoutAddBox => CliCommandCoverageAction::KeepoutAddBox,
                CliProjectKeepoutAction::KeepoutApplySetup => {
                    CliCommandCoverageAction::KeepoutApplyToSetup
                }
                CliProjectKeepoutAction::KeepoutRemoveBox => {
                    CliCommandCoverageAction::KeepoutRemoveBox
                }
            };
            dispatch_store(w, act)
        },
    );
    reg.then_param(
        "the command-line confirms project command {action:CliProjectKeepoutAction}",
        then_project_keepout_action,
    );
    reg.when_template(
        "I edit the shared box keep-out radial clearance to {radial:VarNum} mm via the command-line",
        when_keepout_edit_clearance,
    );
    reg.then_template(
        "the shared box keep-out region persists radial clearance {radial:VarNum} mm",
        then_keepout_ko_box_1_clearance,
    );
    reg.when_template(
        "I run custom {domain:CliProfileDomain} profile {action:CliCustomProfileAction} via the command-line",
        |w: &mut BddWorld, args: &StepArgs| {
            let domain: CliProfileDomain = args.param("domain")?;
            let action: CliCustomProfileAction = args.param("action")?;
            let act = match action {
                CliCustomProfileAction::Clone => {
                    CliCommandCoverageAction::ProfileCustomClone(domain)
                }
                CliCustomProfileAction::Edit => CliCommandCoverageAction::ProfileCustomEdit(domain),
                CliCustomProfileAction::Export => {
                    CliCommandCoverageAction::ProfileCustomExport(domain)
                }
                CliCustomProfileAction::Delete => {
                    CliCommandCoverageAction::ProfileCustomDelete(domain)
                }
                CliCustomProfileAction::Import => {
                    CliCommandCoverageAction::ProfileCustomImport(domain)
                }
            };
            dispatch_store(w, act)
        },
    );
    reg.then_template(
        "the command-line confirms custom {domain:CliProfileDomain} profile {action:CliCustomProfileAction}",
        then_custom_profile_action,
    );
    reg.when_template(
        "I attempt built-in {domain:CliProfileDomain} profile {mutation:CliBuiltinProfileMutation} via the command-line",
        |w: &mut BddWorld, args: &StepArgs| {
            let domain: CliProfileDomain = args.param("domain")?;
            let mutation: CliBuiltinProfileMutation = args.param("mutation")?;
            let act = match mutation {
                CliBuiltinProfileMutation::Edit => {
                    CliCommandCoverageAction::ProfileRejectBuiltinEdit(domain)
                }
                CliBuiltinProfileMutation::Delete => {
                    CliCommandCoverageAction::ProfileRejectBuiltinDelete(domain)
                }
            };
            dispatch_store(w, act)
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
    reg.when_param(
        "I run pipeline command {action:CliPipelineCommandAction} via the command-line",
        |w, action: CliPipelineCommandAction| {
            let act = match action {
                CliPipelineCommandAction::AdvisorStrictCheck => {
                    CliCommandCoverageAction::PipelineAdvisorStrictCheck
                }
                CliPipelineCommandAction::AdvisorAutoFix => {
                    CliCommandCoverageAction::PipelineAdvisorAutoFix
                }
                CliPipelineCommandAction::VerifyGcodeStrictCrash => {
                    CliCommandCoverageAction::PipelineVerifyGcodeStrictCrash
                }
                CliPipelineCommandAction::ValidateMissingTool => {
                    CliCommandCoverageAction::PipelineValidateRejectMissingTool
                }
                CliPipelineCommandAction::ValidateStrictPhysics => {
                    CliCommandCoverageAction::PipelineValidateRejectStrictPhysics
                }
                CliPipelineCommandAction::BundlePack => {
                    CliCommandCoverageAction::PipelineBundlePack
                }
                CliPipelineCommandAction::BundleUnpack => {
                    CliCommandCoverageAction::PipelineBundleUnpack
                }
            };
            dispatch_store(w, act)
        },
    );
    reg.then_param(
        "the command-line confirms pipeline command {action:CliPipelineCommandAction}",
        then_pipeline_command_action,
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
    reg.when_param(
        "I run command-line {engine:CliSimEngineKind} stock simulation with metrology probes",
        |w, engine: CliSimEngineKind| {
            let act = match engine {
                CliSimEngineKind::TriDexel => CliCommandCoverageAction::PipelineSimulateTriDexel,
                CliSimEngineKind::Heightmap => CliCommandCoverageAction::PipelineSimulateHeightmap,
            };
            dispatch_store(w, act)
        },
    );
    reg.then_param(
        "the command-line {engine:CliSimEngineKind} simulation reports hit ray probes",
        then_simulate_engine_probes,
    );
    reg.then(
        "the command-line simulation reports smooth preview metrics",
        then_simulate_smooth_preview,
    );
    reg.then(
        "the command-line tri-dexel simulation reports surface finish metrics",
        then_simulate_surface_finish,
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
    let op = require_state!(
        project
            .setups
            .first_mut()
            .and_then(|s| s.operations.first_mut())
    );
    op.feed_overrides.spindle_rpm = Some(45_000.0);
    op.feed_overrides.cutting_feed_mm_min = Some(6_000.0);
    op.passes.max_stepdown = ParamLength::from_mm(10.0);
    Ok(())
}

fn given_r2_facing_op_missing_tool(world: &mut BddWorld) -> Result<(), StepError> {
    let mut project = world.edit_project_doc()?;
    let op = require_state!(
        project
            .setups
            .first_mut()
            .and_then(|s| s.operations.first_mut())
    );
    op.tool_id = Some(ToolId("missing_tool_r2".to_string()));
    Ok(())
}

// ── Parameterized & Merged When Handlers ─────────────────────────────────────────────────────────

fn when_tools_project_edit_flat(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    dispatch_store(
        world,
        CliCommandCoverageAction::ToolsProjectEditFlat {
            diameter_mm: args.var_num("dia")?,
            flutes: args.var_int("flutes")? as u32,
        },
    )
}

fn when_preset_overwrite_manual(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    dispatch_store(
        world,
        CliCommandCoverageAction::ToolsPresetOverwriteManual {
            rpm: args.var_int("rpm")? as u32,
        },
    )
}

fn when_keepout_edit_clearance(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    dispatch_store(
        world,
        CliCommandCoverageAction::KeepoutEditClearance {
            radial_clearance_mm: args.var_num("radial")?,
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
    let mut project = require_state!(world.project_doc().cloned(), "project");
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
