//! Read-only Then step handlers for CLI remediation R2 scenarios.

use super::verifiers::*;
use crate::{
    driver::cli_command_coverage_types::*,
    registry::StepError,
    steps::params::{
        CliCustomProfileAction, CliGlobalToolAction, CliInspectFormatKind, CliOpLifecycleAction,
        CliOpStrategyFamily, CliPipelineCommandAction, CliPresetCrudAction, CliProfileDomain,
        CliProjectKeepoutAction, CliSetupConfigAction, CliSimEngineKind, CliSketchEntityAction,
        CliStockMode, CliTransformScope, WorkholdingFixtureKind, WorkholdingWizardKind,
    },
    template::StepArgs,
    world::BddWorld,
};

macro_rules! require_r2_outcome {
    ($world:expr, $variant:ident, $label:literal) => {
        match $world.cli_command_coverage.last_outcome.clone() {
            Some(CliCommandCoverageOutcome::$variant(out)) => out,
            _ => return Err(StepError::MissingState($label.to_string())),
        }
    };
}

macro_rules! define_r2_then {
    ($($fn_name:ident ($variant:ident, $label:literal) $(obs: [$($k:literal => |$ow:ident| $ov:expr),+ $(,)?])? => verify: $vfn:path ;)*) => {
        $(
            pub(super) fn $fn_name(world: &mut BddWorld) -> Result<(), StepError> {
                let out = require_r2_outcome!(world, $variant, $label);
                $( $( let $ow = &out; world.record_observation($k, $ov); )+ )?
                $vfn(&out)
            }
        )*
    };
}

macro_rules! define_r2_then_check {
    ($($fn_name:ident ($variant:ident, $label:literal) $(obs: [$($k:literal => |$ow:ident| $ov:expr),+ $(,)?])? => |$out:ident| $cond:expr, $fmt:literal $(, $arg:expr)* ;)*) => {
        $(
            pub(super) fn $fn_name(world: &mut BddWorld) -> Result<(), StepError> {
                let $out = require_r2_outcome!(world, $variant, $label);
                $( $( let $ow = &$out; world.record_observation($k, $ov); )+ )?
                ensure_step!($cond, $fmt $(, $arg)*);
                Ok(())
            }
        )*
    };
}

macro_rules! define_r2_then_param {
    ($($fn_name:ident ($variant:ident, $label:literal, $p:ident : $pty:ty) $(obs: $k:literal => |$ow:ident| $ov:expr,)? => $vfn:path ;)*) => {
        $(
            pub(super) fn $fn_name(world: &mut BddWorld, $p: $pty) -> Result<(), StepError> {
                let out = require_r2_outcome!(world, $variant, $label);
                $( let $ow = &out; world.record_observation($k, $ov); )?
                $vfn(&out, $p)
            }
        )*
    };
}

pub(super) fn then_reject_batch_exact(world: &mut BddWorld) -> Result<(), StepError> {
    let out = match world.cli_command_coverage.last_outcome.as_ref() {
        Some(
            CliCommandCoverageOutcome::SketchInvalidParams(o)
            | CliCommandCoverageOutcome::ToolsRejectInvalid(o)
            | CliCommandCoverageOutcome::CalcRejectInvalid(o)
            | CliCommandCoverageOutcome::SetupRejectInvalid(o)
            | CliCommandCoverageOutcome::TransformNonRigidReject(o)
            | CliCommandCoverageOutcome::OpRejectInvalid(o)
            | CliCommandCoverageOutcome::WorkholdingRejectInvalid(o)
            | CliCommandCoverageOutcome::ValidateRejections(o),
        ) => o.clone(),
        _ => return Err(StepError::MissingState("cli_r2.reject_batch".to_string())),
    };
    world.record_observation("rejected_count", out.rejected_count.to_string());
    verify_r2_reject_batch(&out)
}

define_r2_then! {
    then_sketch_primitives(SketchPrimitives, "cli_r2.sketch_primitives")
        obs: ["sketch_entities" => |o| o.entity_count.to_string(),
              "sketch_regions" => |o| o.region_count.to_string(),
              "sketch_holes" => |o| o.hole_count.to_string()]
        => verify: verify_r2_sketch_primitives;
    then_sketch_extract(SketchExtract, "cli_r2.sketch_extract")
        obs: ["extracted_features" => |o| o.extracted_feature_count.to_string()]
        => verify: verify_r2_sketch_extract;
    then_sketch_misaligned_kind(SketchMisaligned, "cli_r2.sketch_misaligned")
        obs: ["error_kind" => |o| o.error_kind.clone()]
        => verify: verify_r2_sketch_misaligned;
    then_calc_wide_unity(CalcThinning, "cli_r2.calc_thinning")
        => verify: verify_r2_calc_thinning;
    then_match_preset_resolved(MatchPreset, "cli_r2.match_preset")
        => verify: verify_r2_match_preset;
    then_fusion_import(FusionImport, "cli_r2.fusion_import")
        obs: ["imported_tools" => |o| o.imported_tool_count.to_string()]
        => verify: verify_r2_fusion_import;
    then_wcs_alignment_persisted(WcsPinAlign, "cli_r2.wcs_pin_align")
        => verify: verify_r2_wcs_pin_align;
    then_op_select_persisted(OpSelectBind, "cli_r2.op_select")
        => verify: verify_r2_op_select;
    then_workholding_plate(WorkholdingPlate, "cli_r2.workholding_plate")
        obs: ["plate_fixture_id" => |o| o.fixture_id.clone()]
        => verify: verify_r2_workholding_plate;
    then_filtered_generate_cl_bundle(FilteredGenerateCl, "cli_r2.filtered_generate_cl")
        obs: ["cl_operation_count" => |o| o.cl_operation_count.to_string()]
        => verify: verify_r2_filtered_generate_cl;
    then_reach_setup_id(ReachAnalysis, "cli_r2.reach_analysis")
        => verify: verify_r2_reach;
    then_verify_gcode_stl_exported(VerifyGcodePositive, "cli_r2.verify_gcode_positive")
        => verify: verify_r2_verify_gcode_positive;
    then_validate_physics_json(ValidatePhysicsPass, "cli_r2.validate_physics_pass")
        => verify: verify_r2_validate_pass;
    then_simulate_smooth_preview(SimulateMetrology, "cli_r2.simulate_metrology")
        => verify: verify_r2_sim_smooth_preview;
    then_simulate_surface_finish(SimulateMetrology, "cli_r2.simulate_metrology")
        => verify: verify_r2_sim_surface_finish;
    then_simulate_stock_stl(SimulateMetrology, "cli_r2.simulate_metrology")
        => verify: verify_r2_sim_stock_stl;
    then_carryover_build_files(CarryoverBuild, "cli_r2.carryover_build")
        obs: ["summary_file_count" => |o| o.summary_file_count.to_string()]
        => verify: verify_r2_carryover_build;
    then_reload_step_json(ReloadStep, "cli_r2.reload_step")
        => verify: verify_r2_reload_step;
}

define_r2_then_check! {
    then_sketch_misaligned_nonzero(SketchMisaligned, "cli_r2.sketch_misaligned") =>
        |out| out.exited_nonzero && out.human_failed,
        "CLI misaligned sketch extract did not exit non-zero: {out:?}";
    then_tools_project_contains_dovetail(ToolsProjectEdit, "cli_r2.tools_project_edit") =>
        |out| out.added_tool_ids.iter().any(|id| id == "t_dove_r2"),
        "CLI dovetail tool t_dove_r2 missing after add: {out:?}";
    then_calc_narrow_boosted(CalcThinning, "cli_r2.calc_thinning")
        obs: ["narrow_multiplier" => |o| format!("{:.3}", o.narrow_multiplier)] =>
        |out| out.narrow_rpm > 9000.0 && out.narrow_feed_mm_min > 800.0 && out.narrow_thinning_active && out.narrow_multiplier > 1.05,
        "CLI calc narrow chip thinning failed: {out:?}";
    then_match_preset_human(MatchPreset, "cli_r2.match_preset") =>
        |out| out.human_match_non_empty,
        "CLI match-preset returned empty human output";
    then_wcs_probed_pin(WcsPinAlign, "cli_r2.wcs_pin_align")
        obs: ["setup_id" => |o| o.setup_id.clone()] =>
        |out| !out.setup_id.is_empty() && out.probed_pin_datum_present,
        "CLI WCS probed pin missing: {out:?}";
    then_op_select_exits_zero(OpSelectBind, "cli_r2.op_select") =>
        |out| out.cad_selection_succeeded && out.sketch_selection_succeeded,
        "CLI op select outputs failed: {out:?}";
    then_filtered_generate_passed(FilteredGenerateCl, "cli_r2.filtered_generate_cl") =>
        |out| out.passed,
        "CLI filtered generate did not report passed true";
    then_reach_positive_diameter(ReachAnalysis, "cli_r2.reach_analysis")
        obs: ["tool_diameter_mm" => |o| format!("{:.2}", o.tool_diameter_mm)] =>
        |out| out.tool_diameter_mm > 0.0 && out.oversized_tool_human_non_empty,
        "CLI reach analysis diameter invalid: {out:?}";
    then_verify_gcode_shapes_passed(VerifyGcodePositive, "cli_r2.verify_gcode_positive") =>
        |out| out.bounds_passed && out.cyl_passed,
        "CLI verify-gcode stock shapes failed: {out:?}";
    then_validate_banner_passed(ValidatePhysicsPass, "cli_r2.validate_physics_pass") =>
        |out| out.human_passed_banner && out.json_passed,
        "CLI validate did not report PASSED: {out:?}";
    then_carryover_build_banner(CarryoverBuild, "cli_r2.carryover_build") =>
        |out| out.build_succeeded_banner,
        "CLI build did not print Build SUCCEEDED";
    then_reload_step_banner(ReloadStep, "cli_r2.reload_step") =>
        |out| out.human_banner_present,
        "CLI reload-step missing Associative STEP Reload banner";
}

define_r2_then_param! {
    then_sketch_entity_action(SketchEdit, "cli_r2.sketch_edit", action: CliSketchEntityAction)
        => verify_r2_sketch_entity_action;
    then_global_tool_action(ToolsGlobalCrud, "cli_r2.tools_global_crud", action: CliGlobalToolAction)
        => verify_r2_global_tool_action;
    then_preset_crud_action(PresetsCrud, "cli_r2.presets_crud", action: CliPresetCrudAction)
        => verify_r2_preset_crud_action;
    then_op_lifecycle_action(OpLifecycle, "cli_r2.op_lifecycle", action: CliOpLifecycleAction)
        => verify_r2_op_lifecycle_action;
    then_single_stock_mode(StockMode, "cli_r2.stock_mode", mode: CliStockMode)
        obs: "stock_mode" => |r| r.mode.clone(),
        => verify_r2_single_stock_mode;
    then_single_transform_scope(TransformScope, "cli_r2.transform_scope", scope: CliTransformScope)
        obs: "transform_scope" => |r| r.scope.clone(),
        => verify_r2_single_transform_scope;
    then_op_family_edited(OpStrategyFamily, "cli_r2.op_strategy_family", family: CliOpStrategyFamily)
        obs: "op_id" => |o| o.op_id.clone(),
        => verify_r2_op_family;
    then_workholding_fixture_added(WorkholdingFixture, "cli_r2.workholding_fixture", fixture: WorkholdingFixtureKind)
        obs: "fixture_id" => |o| o.fixture_id.clone(),
        => verify_r2_workholding_fixture_added;
    then_workholding_wizard(WorkholdingWizard, "cli_r2.workholding_wizard", wizard: WorkholdingWizardKind)
        obs: "wizard" => |o| o.wizard.clone(),
        => verify_r2_workholding_wizard;
    then_inspect_single_format(InspectFormats, "cli_r2.inspect_formats", format: CliInspectFormatKind)
        obs: "inspected_kind" => |o| o.inspected_kind.clone(),
        => verify_r2_inspect_single_format;
    then_simulate_engine_probes(SimulateMetrology, "cli_r2.simulate_metrology", engine: CliSimEngineKind)
        => verify_r2_sim_engine_probes;
}

pub(super) fn then_setup_config_action(
    world: &mut BddWorld,
    action: CliSetupConfigAction,
) -> Result<(), StepError> {
    let outcome = require_state!(
        world.cli_command_coverage.last_outcome.as_ref(),
        "cli_r2.setup_config"
    );
    verify_r2_setup_config_action(outcome, action)
}

pub(super) fn then_project_keepout_action(
    world: &mut BddWorld,
    action: CliProjectKeepoutAction,
) -> Result<(), StepError> {
    let outcome = require_state!(
        world.cli_command_coverage.last_outcome.as_ref(),
        "cli_r2.project_keepout"
    );
    verify_r2_project_keepout_action(outcome, action)
}

pub(super) fn then_custom_profile_action(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let domain: CliProfileDomain = args.param("domain")?;
    let action: CliCustomProfileAction = args.param("action")?;
    let out = require_r2_outcome!(world, ProfileRoundTrip, "cli_r2.profile_round_trip");
    world.record_observation("profile_domain", out.domain.clone());
    verify_r2_custom_profile_action(&out, domain, action)
}

pub(super) fn then_pipeline_command_action(
    world: &mut BddWorld,
    action: CliPipelineCommandAction,
) -> Result<(), StepError> {
    let outcome = require_state!(
        world.cli_command_coverage.last_outcome.as_ref(),
        "cli_r2.pipeline_command"
    );
    verify_r2_pipeline_command_action(outcome, action)
}

pub(super) fn then_tools_project_edit_flat(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let expected_dia = args.var_num("dia")?;
    let expected_flutes = args.var_int("flutes")? as u32;
    let out = require_r2_outcome!(world, ToolsProjectEdit, "cli_r2.tools_project_edit");
    world.record_observation("edited_tool_id", out.edited_tool_id.clone());
    verify_r2_tools_project_edit_flat(&out, expected_dia, expected_flutes)
}

pub(super) fn then_preset_overwritten_rpm(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let expected_rpm = args.var_int("rpm")? as f64;
    let out = require_r2_outcome!(world, PresetsCrud, "cli_r2.presets_crud");
    world.record_observation("persisted_rpm", format!("{:.1}", out.persisted_rpm));
    verify_r2_preset_overwritten_rpm(&out, expected_rpm)
}

pub(super) fn then_op_family_added(
    world: &mut BddWorld,
    family: CliOpStrategyFamily,
) -> Result<(), StepError> {
    let out = require_r2_outcome!(world, OpStrategyFamily, "cli_r2.op_strategy_family");
    world.record_observation("op_id", out.op_id.clone());
    ensure_step!(
        out.family == family.as_str() && out.strategy_added && !out.op_id.is_empty(),
        "CLI op add for '{}' failed: {out:?}",
        family.as_str()
    );
    Ok(())
}

pub(super) fn then_workholding_fixture_list_empty(world: &mut BddWorld) -> Result<(), StepError> {
    let out = require_r2_outcome!(world, WorkholdingFixture, "cli_r2.workholding_fixture");
    world.record_observation("removed_fixture_id", out.removed_id.clone());
    ensure_step!(
        out.removed_id == out.fixture_id,
        "CLI parametric workholding remove ID mismatch: {out:?}"
    );
    let kind = crate::StepParam::parse(&out.kind).unwrap_or(WorkholdingFixtureKind::Vise);
    verify_r2_workholding_fixture_removed(&out, kind)
}

pub(super) fn then_keepout_ko_box_1_clearance(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let expected_radial = args.var_num("radial")?;
    let out = require_r2_outcome!(world, KeepoutLifecycle, "cli_r2.keepout_lifecycle");
    world.record_observation(
        "radial_clearance_mm",
        format!("{:.3}", out.radial_clearance_mm),
    );
    verify_r2_keepout_clearance(&out, expected_radial)
}

pub(super) fn then_profile_builtin_single_reject(
    world: &mut BddWorld,
    domain: CliProfileDomain,
) -> Result<(), StepError> {
    let out = require_r2_outcome!(world, ProfileBuiltinReject, "cli_r2.profile_builtin_reject");
    ensure_step!(
        out.domain == domain.as_str() && (out.edit_rejected || out.delete_rejected),
        "CLI built-in '{}' profile mutation was not rejected: {out:?}",
        domain.as_str()
    );
    Ok(())
}
