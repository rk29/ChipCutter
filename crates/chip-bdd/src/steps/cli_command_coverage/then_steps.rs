//! Read-only Then step handlers for CLI remediation R2 scenarios.

use super::verifiers::*;
use crate::{
    driver::cli_command_coverage_types::*,
    registry::StepError,
    steps::params::{
        CliInspectFormatKind, CliOpStrategyFamily, CliProfileDomain, CliStockMode,
        CliTransformScope, WorkholdingFixtureKind, WorkholdingWizardKind,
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
    // Simple verifier call (optional observations).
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

// ── Then Steps (strictly read-only, recording trace observations) ────────────────────────────────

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
    then_tools_global_removed(ToolsGlobalCrud, "cli_r2.tools_global_crud")
        => verify: verify_r2_tools_global_removed;
    then_calc_wide_unity(CalcThinning, "cli_r2.calc_thinning")
        => verify: verify_r2_calc_thinning;
    then_match_preset_resolved(MatchPreset, "cli_r2.match_preset")
        => verify: verify_r2_match_preset;
    then_fusion_import(FusionImport, "cli_r2.fusion_import")
        obs: ["imported_tools" => |o| o.imported_tool_count.to_string()]
        => verify: verify_r2_fusion_import;
    then_wcs_alignment_persisted(WcsPinAlign, "cli_r2.wcs_pin_align")
        => verify: verify_r2_wcs_pin_align;
    then_carryover_linked(CarryoverLinkClear, "cli_r2.carryover")
        => verify: verify_r2_carryover_linked;
    then_carryover_cleared(CarryoverLinkClear, "cli_r2.carryover")
        => verify: verify_r2_carryover_cleared;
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
    then_verify_gcode_crash(VerifyGcodeCrash, "cli_r2.verify_gcode_crash")
        => verify: verify_r2_verify_gcode_crash;
    then_validate_physics_json(ValidatePhysicsPass, "cli_r2.validate_physics_pass")
        => verify: verify_r2_validate_pass;
    then_simulate_tridexel_probes(SimulateMetrology, "cli_r2.simulate_metrology")
        obs: ["tridexel_ray_hits" => |o| o.tridexel_ray_hits.to_string()]
        => verify: verify_r2_sim_tridexel_probes;
    then_simulate_heightmap_probes(SimulateMetrology, "cli_r2.simulate_metrology")
        obs: ["heightmap_ray_hits" => |o| o.heightmap_ray_hits.to_string()]
        => verify: verify_r2_sim_heightmap_probes;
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
    then_sketch_moved(SketchEdit, "cli_r2.sketch_edit") =>
        |out| out.moved_entity_id == "e_rect_1" && out.position_updated,
        "CLI sketch move-entity failed: {out:?}";
    then_sketch_construction_enabled(SketchEdit, "cli_r2.sketch_edit") =>
        |out| out.construction_toggled,
        "CLI sketch set-construction failed: {out:?}";
    then_sketch_entity_removed(SketchEdit, "cli_r2.sketch_edit")
        obs: ["removed_entity_id" => |o| o.removed_entity_id.clone()] =>
        |out| out.removed_entity_id == "e_rect_1" && out.entity_absent,
        "CLI sketch remove-entity failed: {out:?}";
    then_sketch_misaligned_nonzero(SketchMisaligned, "cli_r2.sketch_misaligned") =>
        |out| out.exited_nonzero && out.human_failed,
        "CLI misaligned sketch extract did not exit non-zero: {out:?}";
    then_tools_project_contains_dovetail(ToolsProjectEdit, "cli_r2.tools_project_edit") =>
        |out| out.added_tool_ids.iter().any(|id| id == "t_dove_r2"),
        "CLI dovetail tool t_dove_r2 missing after add: {out:?}";
    then_tools_global_preferred(ToolsGlobalCrud, "cli_r2.tools_global_crud")
        obs: ["preferred_count" => |o| o.preferred_count.to_string()] =>
        |out| out.preferred_count != 0,
        "CLI global preferred-only list reported 0 tools";
    then_tools_global_duplicated(ToolsGlobalCrud, "cli_r2.tools_global_crud") =>
        |out| out.duplicate_succeeded && out.tool_listed,
        "CLI global tool duplicate missing from library: {out:?}";
    then_preset_manual_present(PresetsCrud, "cli_r2.presets_crud") =>
        |out| out.manual_preset_id == "al_manual_sfm" && out.preset_present,
        "CLI manual preset al_manual_sfm missing: {out:?}";
    then_preset_derived_present(PresetsCrud, "cli_r2.presets_crud") =>
        |out| out.derived_preset_id == "al_derived_ovr" && out.preset_present,
        "CLI derived preset al_derived_ovr missing: {out:?}";
    then_preset_deleted_absent(PresetsCrud, "cli_r2.presets_crud")
        obs: ["deleted_preset_id" => |o| o.deleted_preset_id.clone()] =>
        |out| out.deleted_preset_id == "al_derived_ovr" && out.preset_absent,
        "CLI deleted preset still present: {out:?}";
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
    then_rotary_indexed_enabled(RotaryPostBodies, "cli_r2.rotary_post_bodies") =>
        |out| out.rotary_indexed_enabled,
        "setup 0 did not persist indexed rotary kinematics";
    then_rotary_disabled(RotaryPostBodies, "cli_r2.rotary_post_bodies") =>
        |out| out.rotary_disabled,
        "setup 0 did not disable rotary kinematics";
    then_setup_post_grbl(RotaryPostBodies, "cli_r2.rotary_post_bodies") =>
        |out| out.set_post_human_and_json_ok,
        "setup 0 did not persist post profile grbl";
    then_target_bodies_restricted(RotaryPostBodies, "cli_r2.rotary_post_bodies") =>
        |out| out.target_bodies_restricted_to_0,
        "setup 0 did not restrict target bodies to index 0";
    then_target_bodies_empty(RotaryPostBodies, "cli_r2.rotary_post_bodies") =>
        |out| out.target_bodies_empty,
        "setup 0 did not clear target body restrictions";
    then_op_select_exits_zero(OpSelectBind, "cli_r2.op_select") =>
        |out| out.cad_selection_succeeded && out.sketch_selection_succeeded,
        "CLI op select outputs failed: {out:?}";
    then_op_suppressed_in_setup0(OpLifecycle, "cli_r2.op_lifecycle") =>
        |out| out.suppress_succeeded && out.op_suppressed_in_project,
        "CLI op suppress failed: {out:?}";
    then_op_duplicated_in_setup0(OpLifecycle, "cli_r2.op_lifecycle") =>
        |out| out.duplicate_succeeded && out.dup_present_in_project,
        "CLI op duplicate failed: {out:?}";
    then_op_reordered_first_in_setup0(OpLifecycle, "cli_r2.op_lifecycle") =>
        |out| out.reorder_succeeded && out.op_first_in_project,
        "CLI op reorder failed: {out:?}";
    then_op_removed_from_setup0(OpLifecycle, "cli_r2.op_lifecycle") =>
        |out| out.remove_succeeded && out.duplicate_removed_in_project,
        "CLI op remove failed: {out:?}";
    then_project_pure_2d(ProjectLifecycle, "cli_r2.project_lifecycle") =>
        |out| out.pure_2d,
        "CLI project new did not report pure_2d true";
    then_project_material_alu(ProjectLifecycle, "cli_r2.project_lifecycle") =>
        |out| out.material_id == "aluminum-6061-t6",
        "CLI project set-properties material mismatch: '{}'", out.material_id;
    then_project_schema_version(ProjectLifecycle, "cli_r2.project_lifecycle")
        obs: ["schema_version" => |o| o.schema_version.to_string()] =>
        |out| out.schema_version >= 1,
        "CLI project save schema_version < 1: {}", out.schema_version;
    then_machine_swap_dry_run(MachineSwap, "cli_r2.machine_swap") =>
        |out| out.dry_run_human_non_empty,
        "CLI machine swap dry-run output was empty";
    then_machine_swap_applied(MachineSwap, "cli_r2.machine_swap")
        obs: ["target_machine_id" => |o| o.target_machine_id.clone()] =>
        |out| out.target_machine_id == "generic",
        "CLI machine swap target mismatch: '{}'", out.target_machine_id;
    then_keepout_ko_box_1_present(KeepoutLifecycle, "cli_r2.keepout_lifecycle")
        obs: ["keepout_id" => |o| o.created_keepout_id.clone()] =>
        |out| out.created_keepout_id == "ko_box_1" && out.keepout_present,
        "CLI keepout ko_box_1 missing after add: {out:?}";
    then_keepout_applied_to_setup(KeepoutLifecycle, "cli_r2.keepout_lifecycle") =>
        |out| !out.applied_setup_id.is_empty(),
        "CLI keepout apply-to-setup missing setup_id";
    then_keepout_ko_box_1_absent(KeepoutLifecycle, "cli_r2.keepout_lifecycle") =>
        |out| out.removed_keepout_id == "ko_box_1" && out.keepout_absent,
        "CLI keepout ko_box_1 still present after remove: {out:?}";
    then_filtered_generate_passed(FilteredGenerateCl, "cli_r2.filtered_generate_cl") =>
        |out| out.passed,
        "CLI filtered generate did not report passed true";
    then_advisor_strict_failed(AdvisorFix, "cli_r2.advisor_fix") =>
        |out| out.strict_check_failed && out.strict_human_non_empty,
        "CLI strict advisor check did not fail cleanly: {out:?}";
    then_advisor_fix_applied(AdvisorFix, "cli_r2.advisor_fix")
        obs: ["applied_fix_count" => |o| o.applied_fix_count.to_string()] =>
        |out| out.applied_fix_count != 0,
        "CLI advisor fix applied 0 fixes";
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
    then_bundle_packed_exists(BundleRoundTrip, "cli_r2.bundle_round_trip") =>
        |out| out.pack_banner_present,
        "CLI bundle pack did not produce chipz archive";
    then_bundle_unpacked_setups(BundleRoundTrip, "cli_r2.bundle_round_trip")
        obs: ["unpacked_setups" => |o| o.unpacked_setup_count.to_string()] =>
        |out| out.unpack_banner_present && out.expected_setup_count != 0 && out.unpacked_setup_count == out.expected_setup_count,
        "CLI bundle unpack setup count mismatch: {out:?}";
}

define_r2_then_param! {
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
    then_profile_custom_listed(ProfileRoundTrip, "cli_r2.profile_round_trip", domain: CliProfileDomain)
        obs: "profile_domain" => |o| o.domain.clone(),
        => verify_r2_profile_listed;
    then_inspect_single_format(InspectFormats, "cli_r2.inspect_formats", format: CliInspectFormatKind)
        obs: "inspected_kind" => |o| o.inspected_kind.clone(),
        => verify_r2_inspect_single_format;
}

pub(super) fn then_tools_project_edit_flat(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let expected_dia = args.var_num("dia")?;
    let expected_flutes = args.var_int("flutes")? as u32;
    let out = require_r2_outcome!(world, ToolsProjectEdit, "cli_r2.tools_project_edit");
    world.record_observation("edited_tool_id", out.edited_tool_id.clone());
    world.record_observation(
        "persisted_diameter_mm",
        format!("{:.3}", out.persisted_diameter_mm),
    );
    world.record_observation("persisted_flutes", out.persisted_flutes.to_string());
    verify_r2_tools_project_edit_flat(&out, expected_dia, expected_flutes)
}

pub(super) fn then_tools_global_lists_cutter(world: &mut BddWorld) -> Result<(), StepError> {
    let out = require_r2_outcome!(world, ToolsGlobalCrud, "cli_r2.tools_global_crud");
    ensure_step!(
        out.human_output_non_empty,
        "CLI global tool list returned empty output: {out:?}"
    );
    verify_r2_tools_global_added(&out)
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

pub(super) fn then_profile_custom_edited(
    world: &mut BddWorld,
    domain: CliProfileDomain,
) -> Result<(), StepError> {
    let out = require_r2_outcome!(world, ProfileRoundTrip, "cli_r2.profile_round_trip");
    ensure_step!(
        out.domain == domain.as_str() && out.edit_action == "edit",
        "CLI custom '{}' profile edit failed: {out:?}",
        domain.as_str()
    );
    Ok(())
}

pub(super) fn then_profile_custom_exported(
    world: &mut BddWorld,
    domain: CliProfileDomain,
) -> Result<(), StepError> {
    let out = require_r2_outcome!(world, ProfileRoundTrip, "cli_r2.profile_round_trip");
    ensure_step!(
        out.domain == domain.as_str() && out.export_action == "export" && out.exported_file_exists,
        "CLI custom '{}' profile export failed: {out:?}",
        domain.as_str()
    );
    Ok(())
}

pub(super) fn then_profile_custom_absent(
    world: &mut BddWorld,
    domain: CliProfileDomain,
) -> Result<(), StepError> {
    let out = require_r2_outcome!(world, ProfileRoundTrip, "cli_r2.profile_round_trip");
    ensure_step!(
        out.delete_action == "delete",
        "CLI custom '{}' profile delete action mismatch: {out:?}",
        domain.as_str()
    );
    verify_r2_profile_absent(&out, domain)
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
