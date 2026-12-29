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

pub(super) fn then_sketch_primitives(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::SketchPrimitives(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.sketch_primitives".to_string(),
        ));
    };
    world.record_observation("sketch_entities", out.entity_count.to_string());
    world.record_observation("sketch_regions", out.region_count.to_string());
    world.record_observation("sketch_holes", out.hole_count.to_string());
    verify_r2_sketch_primitives(&out)
}

pub(super) fn then_sketch_moved(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::SketchEdit(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState("cli_r2.sketch_edit".to_string()));
    };
    if out.moved_entity_id != "e_rect_1" || !out.position_updated {
        return Err(StepError::Assertion(format!(
            "CLI sketch move-entity failed: {out:?}"
        )));
    }
    Ok(())
}

pub(super) fn then_sketch_construction_enabled(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::SketchEdit(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState("cli_r2.sketch_edit".to_string()));
    };
    if !out.construction_toggled {
        return Err(StepError::Assertion(format!(
            "CLI sketch set-construction failed: {out:?}"
        )));
    }
    Ok(())
}

pub(super) fn then_sketch_entity_removed(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::SketchEdit(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState("cli_r2.sketch_edit".to_string()));
    };
    world.record_observation("removed_entity_id", out.removed_entity_id.clone());
    if out.removed_entity_id != "e_rect_1" || !out.entity_absent {
        return Err(StepError::Assertion(format!(
            "CLI sketch remove-entity failed: {out:?}"
        )));
    }
    Ok(())
}

pub(super) fn then_sketch_extract(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::SketchExtract(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState("cli_r2.sketch_extract".to_string()));
    };
    world.record_observation(
        "extracted_features",
        out.extracted_feature_count.to_string(),
    );
    verify_r2_sketch_extract(&out)
}

pub(super) fn then_sketch_misaligned_nonzero(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::SketchMisaligned(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.sketch_misaligned".to_string(),
        ));
    };
    if !out.exited_nonzero || !out.human_failed {
        return Err(StepError::Assertion(format!(
            "CLI misaligned sketch extract did not exit non-zero: {out:?}"
        )));
    }
    Ok(())
}

pub(super) fn then_sketch_misaligned_kind(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::SketchMisaligned(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.sketch_misaligned".to_string(),
        ));
    };
    world.record_observation("error_kind", out.error_kind.clone());
    verify_r2_sketch_misaligned(&out)
}

pub(super) fn then_tools_project_contains_dovetail(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::ToolsProjectEdit(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.tools_project_edit".to_string(),
        ));
    };
    if !out.added_tool_ids.iter().any(|id| id == "t_dove_r2") {
        return Err(StepError::Assertion(format!(
            "CLI dovetail tool t_dove_r2 missing after add: {out:?}"
        )));
    }
    Ok(())
}

pub(super) fn then_tools_project_edit_flat(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let expected_dia = args.var_num("dia")?;
    let expected_flutes = args.var_int("flutes")? as u32;
    let Some(CliCommandCoverageOutcome::ToolsProjectEdit(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.tools_project_edit".to_string(),
        ));
    };
    world.record_observation("edited_tool_id", out.edited_tool_id.clone());
    world.record_observation(
        "persisted_diameter_mm",
        format!("{:.3}", out.persisted_diameter_mm),
    );
    world.record_observation("persisted_flutes", out.persisted_flutes.to_string());
    verify_r2_tools_project_edit_flat(&out, expected_dia, expected_flutes)
}

pub(super) fn then_tools_global_lists_cutter(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::ToolsGlobalCrud(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.tools_global_crud".to_string(),
        ));
    };
    if !out.human_output_non_empty {
        return Err(StepError::Assertion(format!(
            "CLI global tool list returned empty output: {out:?}"
        )));
    }
    verify_r2_tools_global_added(&out)
}

pub(super) fn then_tools_global_preferred(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::ToolsGlobalCrud(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.tools_global_crud".to_string(),
        ));
    };
    world.record_observation("preferred_count", out.preferred_count.to_string());
    if out.preferred_count == 0 {
        return Err(StepError::Assertion(
            "CLI global preferred-only list reported 0 tools".to_string(),
        ));
    }
    Ok(())
}

pub(super) fn then_tools_global_duplicated(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::ToolsGlobalCrud(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.tools_global_crud".to_string(),
        ));
    };
    if !out.duplicate_succeeded || !out.tool_listed {
        return Err(StepError::Assertion(format!(
            "CLI global tool duplicate missing from library: {out:?}"
        )));
    }
    Ok(())
}

pub(super) fn then_tools_global_removed(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::ToolsGlobalCrud(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.tools_global_crud".to_string(),
        ));
    };
    verify_r2_tools_global_removed(&out)
}

pub(super) fn then_preset_manual_present(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::PresetsCrud(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState("cli_r2.presets_crud".to_string()));
    };
    if out.manual_preset_id != "al_manual_sfm" || !out.preset_present {
        return Err(StepError::Assertion(format!(
            "CLI manual preset al_manual_sfm missing: {out:?}"
        )));
    }
    Ok(())
}

pub(super) fn then_preset_derived_present(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::PresetsCrud(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState("cli_r2.presets_crud".to_string()));
    };
    if out.derived_preset_id != "al_derived_ovr" || !out.preset_present {
        return Err(StepError::Assertion(format!(
            "CLI derived preset al_derived_ovr missing: {out:?}"
        )));
    }
    Ok(())
}

pub(super) fn then_preset_overwritten_rpm(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let expected_rpm = args.var_int("rpm")? as f64;
    let Some(CliCommandCoverageOutcome::PresetsCrud(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState("cli_r2.presets_crud".to_string()));
    };
    world.record_observation("persisted_rpm", format!("{:.1}", out.persisted_rpm));
    verify_r2_preset_overwritten_rpm(&out, expected_rpm)
}

pub(super) fn then_preset_deleted_absent(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::PresetsCrud(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState("cli_r2.presets_crud".to_string()));
    };
    world.record_observation("deleted_preset_id", out.deleted_preset_id.clone());
    if out.deleted_preset_id != "al_derived_ovr" || !out.preset_absent {
        return Err(StepError::Assertion(format!(
            "CLI deleted preset still present: {out:?}"
        )));
    }
    Ok(())
}

pub(super) fn then_calc_narrow_boosted(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::CalcThinning(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState("cli_r2.calc_thinning".to_string()));
    };
    world.record_observation("narrow_multiplier", format!("{:.3}", out.narrow_multiplier));
    if out.narrow_rpm <= 9000.0
        || out.narrow_feed_mm_min <= 800.0
        || !out.narrow_thinning_active
        || out.narrow_multiplier <= 1.05
    {
        return Err(StepError::Assertion(format!(
            "CLI calc narrow chip thinning failed: {out:?}"
        )));
    }
    Ok(())
}

pub(super) fn then_calc_wide_unity(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::CalcThinning(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState("cli_r2.calc_thinning".to_string()));
    };
    verify_r2_calc_thinning(&out)
}

pub(super) fn then_match_preset_human(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::MatchPreset(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState("cli_r2.match_preset".to_string()));
    };
    if !out.human_match_non_empty {
        return Err(StepError::Assertion(
            "CLI match-preset returned empty human output".to_string(),
        ));
    }
    Ok(())
}

pub(super) fn then_match_preset_resolved(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::MatchPreset(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState("cli_r2.match_preset".to_string()));
    };
    verify_r2_match_preset(&out)
}

pub(super) fn then_fusion_import(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::FusionImport(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState("cli_r2.fusion_import".to_string()));
    };
    world.record_observation("imported_tools", out.imported_tool_count.to_string());
    verify_r2_fusion_import(&out)
}

pub(super) fn then_single_stock_mode(
    world: &mut BddWorld,
    mode: CliStockMode,
) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::StockMode(rec)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState("cli_r2.stock_mode".to_string()));
    };
    world.record_observation("stock_mode", rec.mode.clone());
    verify_r2_single_stock_mode(&rec, mode)
}

pub(super) fn then_wcs_probed_pin(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::WcsPinAlign(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState("cli_r2.wcs_pin_align".to_string()));
    };
    world.record_observation("setup_id", out.setup_id.clone());
    if out.setup_id.is_empty() || !out.probed_pin_datum_present {
        return Err(StepError::Assertion(format!(
            "CLI WCS probed pin missing: {out:?}"
        )));
    }
    Ok(())
}

pub(super) fn then_wcs_alignment_persisted(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::WcsPinAlign(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState("cli_r2.wcs_pin_align".to_string()));
    };
    verify_r2_wcs_pin_align(&out)
}

pub(super) fn then_carryover_linked(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::CarryoverLinkClear(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState("cli_r2.carryover".to_string()));
    };
    verify_r2_carryover_linked(&out)
}

pub(super) fn then_carryover_cleared(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::CarryoverLinkClear(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState("cli_r2.carryover".to_string()));
    };
    verify_r2_carryover_cleared(&out)
}

pub(super) fn then_rotary_indexed_enabled(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::RotaryPostBodies(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.rotary_post_bodies".to_string(),
        ));
    };
    if !out.rotary_indexed_enabled {
        return Err(StepError::Assertion(
            "setup 0 did not persist indexed rotary kinematics".to_string(),
        ));
    }
    Ok(())
}

pub(super) fn then_rotary_disabled(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::RotaryPostBodies(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.rotary_post_bodies".to_string(),
        ));
    };
    if !out.rotary_disabled {
        return Err(StepError::Assertion(
            "setup 0 did not disable rotary kinematics".to_string(),
        ));
    }
    Ok(())
}

pub(super) fn then_setup_post_grbl(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::RotaryPostBodies(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.rotary_post_bodies".to_string(),
        ));
    };
    if !out.set_post_human_and_json_ok {
        return Err(StepError::Assertion(
            "setup 0 did not persist post profile grbl".to_string(),
        ));
    }
    Ok(())
}

pub(super) fn then_target_bodies_restricted(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::RotaryPostBodies(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.rotary_post_bodies".to_string(),
        ));
    };
    if !out.target_bodies_restricted_to_0 {
        return Err(StepError::Assertion(
            "setup 0 did not restrict target bodies to index 0".to_string(),
        ));
    }
    Ok(())
}

pub(super) fn then_target_bodies_empty(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::RotaryPostBodies(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.rotary_post_bodies".to_string(),
        ));
    };
    if !out.target_bodies_empty {
        return Err(StepError::Assertion(
            "setup 0 did not clear target body restrictions".to_string(),
        ));
    }
    Ok(())
}

pub(super) fn then_single_transform_scope(
    world: &mut BddWorld,
    scope: CliTransformScope,
) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::TransformScope(rec)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.transform_scope".to_string(),
        ));
    };
    world.record_observation("transform_scope", rec.scope.clone());
    verify_r2_single_transform_scope(&rec, scope)
}

pub(super) fn then_op_family_added(
    world: &mut BddWorld,
    family: CliOpStrategyFamily,
) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::OpStrategyFamily(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.op_strategy_family".to_string(),
        ));
    };
    world.record_observation("op_id", out.op_id.clone());
    if out.family != family.as_str() || !out.strategy_added || out.op_id.is_empty() {
        return Err(StepError::Assertion(format!(
            "CLI op add for '{}' failed: {out:?}",
            family.as_str()
        )));
    }
    Ok(())
}

pub(super) fn then_op_family_edited(
    world: &mut BddWorld,
    family: CliOpStrategyFamily,
) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::OpStrategyFamily(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.op_strategy_family".to_string(),
        ));
    };
    world.record_observation("op_id", out.op_id.clone());
    verify_r2_op_family(&out, family)
}

pub(super) fn then_op_select_exits_zero(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::OpSelectBind(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState("cli_r2.op_select".to_string()));
    };
    if !out.cad_selection_succeeded || !out.sketch_selection_succeeded {
        return Err(StepError::Assertion(format!(
            "CLI op select outputs failed: {out:?}"
        )));
    }
    Ok(())
}

pub(super) fn then_op_select_persisted(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::OpSelectBind(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState("cli_r2.op_select".to_string()));
    };
    verify_r2_op_select(&out)
}

pub(super) fn then_op_suppressed_in_setup0(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::OpLifecycle(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState("cli_r2.op_lifecycle".to_string()));
    };
    if !out.suppress_succeeded || !out.op_suppressed_in_project {
        return Err(StepError::Assertion(format!(
            "CLI op suppress failed: {out:?}"
        )));
    }
    Ok(())
}

pub(super) fn then_op_duplicated_in_setup0(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::OpLifecycle(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState("cli_r2.op_lifecycle".to_string()));
    };
    if !out.duplicate_succeeded || !out.dup_present_in_project {
        return Err(StepError::Assertion(format!(
            "CLI op duplicate failed: {out:?}"
        )));
    }
    Ok(())
}

pub(super) fn then_op_reordered_first_in_setup0(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::OpLifecycle(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState("cli_r2.op_lifecycle".to_string()));
    };
    if !out.reorder_succeeded || !out.op_first_in_project {
        return Err(StepError::Assertion(format!(
            "CLI op reorder failed: {out:?}"
        )));
    }
    Ok(())
}

pub(super) fn then_op_removed_from_setup0(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::OpLifecycle(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState("cli_r2.op_lifecycle".to_string()));
    };
    if !out.remove_succeeded || !out.duplicate_removed_in_project {
        return Err(StepError::Assertion(format!(
            "CLI op remove failed: {out:?}"
        )));
    }
    Ok(())
}

pub(super) fn then_workholding_fixture_added(
    world: &mut BddWorld,
    fixture: WorkholdingFixtureKind,
) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::WorkholdingFixture(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.workholding_fixture".to_string(),
        ));
    };
    world.record_observation("fixture_id", out.fixture_id.clone());
    verify_r2_workholding_fixture_added(&out, fixture)
}

pub(super) fn then_workholding_fixture_list_empty(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::WorkholdingFixture(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.workholding_fixture".to_string(),
        ));
    };
    world.record_observation("removed_fixture_id", out.removed_id.clone());
    if out.removed_id != out.fixture_id {
        return Err(StepError::Assertion(format!(
            "CLI parametric workholding remove ID mismatch: {out:?}"
        )));
    }
    let kind = crate::StepParam::parse(&out.kind).unwrap_or(WorkholdingFixtureKind::Vise);
    verify_r2_workholding_fixture_removed(&out, kind)
}

pub(super) fn then_workholding_plate(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::WorkholdingPlate(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.workholding_plate".to_string(),
        ));
    };
    world.record_observation("plate_fixture_id", out.fixture_id.clone());
    verify_r2_workholding_plate(&out)
}

pub(super) fn then_workholding_wizard(
    world: &mut BddWorld,
    wizard: WorkholdingWizardKind,
) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::WorkholdingWizard(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.workholding_wizard".to_string(),
        ));
    };
    world.record_observation("wizard", out.wizard.clone());
    verify_r2_workholding_wizard(&out, wizard)
}

pub(super) fn then_project_pure_2d(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::ProjectLifecycle(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.project_lifecycle".to_string(),
        ));
    };
    if !out.pure_2d {
        return Err(StepError::Assertion(
            "CLI project new did not report pure_2d true".to_string(),
        ));
    }
    Ok(())
}

pub(super) fn then_project_material_alu(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::ProjectLifecycle(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.project_lifecycle".to_string(),
        ));
    };
    if out.material_id != "aluminum-6061-t6" {
        return Err(StepError::Assertion(format!(
            "CLI project set-properties material mismatch: '{}'",
            out.material_id
        )));
    }
    Ok(())
}

pub(super) fn then_project_schema_version(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::ProjectLifecycle(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.project_lifecycle".to_string(),
        ));
    };
    world.record_observation("schema_version", out.schema_version.to_string());
    if out.schema_version < 1 {
        return Err(StepError::Assertion(format!(
            "CLI project save schema_version < 1: {}",
            out.schema_version
        )));
    }
    Ok(())
}

pub(super) fn then_machine_swap_dry_run(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::MachineSwap(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState("cli_r2.machine_swap".to_string()));
    };
    if !out.dry_run_human_non_empty {
        return Err(StepError::Assertion(
            "CLI machine swap dry-run output was empty".to_string(),
        ));
    }
    Ok(())
}

pub(super) fn then_machine_swap_applied(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::MachineSwap(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState("cli_r2.machine_swap".to_string()));
    };
    world.record_observation("target_machine_id", out.target_machine_id.clone());
    if out.target_machine_id != "generic" {
        return Err(StepError::Assertion(format!(
            "CLI machine swap target mismatch: '{}'",
            out.target_machine_id
        )));
    }
    Ok(())
}

pub(super) fn then_keepout_ko_box_1_present(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::KeepoutLifecycle(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.keepout_lifecycle".to_string(),
        ));
    };
    world.record_observation("keepout_id", out.created_keepout_id.clone());
    if out.created_keepout_id != "ko_box_1" || !out.keepout_present {
        return Err(StepError::Assertion(format!(
            "CLI keepout ko_box_1 missing after add: {out:?}"
        )));
    }
    Ok(())
}

pub(super) fn then_keepout_ko_box_1_clearance(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let expected_radial = args.var_num("radial")?;
    let Some(CliCommandCoverageOutcome::KeepoutLifecycle(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.keepout_lifecycle".to_string(),
        ));
    };
    world.record_observation(
        "radial_clearance_mm",
        format!("{:.3}", out.radial_clearance_mm),
    );
    verify_r2_keepout_clearance(&out, expected_radial)
}

pub(super) fn then_keepout_applied_to_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::KeepoutLifecycle(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.keepout_lifecycle".to_string(),
        ));
    };
    if out.applied_setup_id.is_empty() {
        return Err(StepError::Assertion(
            "CLI keepout apply-to-setup missing setup_id".to_string(),
        ));
    }
    Ok(())
}

pub(super) fn then_keepout_ko_box_1_absent(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::KeepoutLifecycle(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.keepout_lifecycle".to_string(),
        ));
    };
    if out.removed_keepout_id != "ko_box_1" || !out.keepout_absent {
        return Err(StepError::Assertion(format!(
            "CLI keepout ko_box_1 still present after remove: {out:?}"
        )));
    }
    Ok(())
}

pub(super) fn then_profile_custom_listed(
    world: &mut BddWorld,
    domain: CliProfileDomain,
) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::ProfileRoundTrip(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.profile_round_trip".to_string(),
        ));
    };
    world.record_observation("profile_domain", out.domain.clone());
    verify_r2_profile_listed(&out, domain)
}

pub(super) fn then_profile_custom_edited(
    world: &mut BddWorld,
    domain: CliProfileDomain,
) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::ProfileRoundTrip(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.profile_round_trip".to_string(),
        ));
    };
    if out.domain != domain.as_str() || out.edit_action != "edit" {
        return Err(StepError::Assertion(format!(
            "CLI custom '{}' profile edit failed: {out:?}",
            domain.as_str()
        )));
    }
    Ok(())
}

pub(super) fn then_profile_custom_exported(
    world: &mut BddWorld,
    domain: CliProfileDomain,
) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::ProfileRoundTrip(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.profile_round_trip".to_string(),
        ));
    };
    if out.domain != domain.as_str() || out.export_action != "export" || !out.exported_file_exists {
        return Err(StepError::Assertion(format!(
            "CLI custom '{}' profile export failed: {out:?}",
            domain.as_str()
        )));
    }
    Ok(())
}

pub(super) fn then_profile_custom_absent(
    world: &mut BddWorld,
    domain: CliProfileDomain,
) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::ProfileRoundTrip(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.profile_round_trip".to_string(),
        ));
    };
    if out.delete_action != "delete" {
        return Err(StepError::Assertion(format!(
            "CLI custom '{}' profile delete action mismatch: {out:?}",
            domain.as_str()
        )));
    }
    verify_r2_profile_absent(&out, domain)
}

pub(super) fn then_profile_builtin_single_reject(
    world: &mut BddWorld,
    domain: CliProfileDomain,
) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::ProfileBuiltinReject(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.profile_builtin_reject".to_string(),
        ));
    };
    if out.domain != domain.as_str() || (!out.edit_rejected && !out.delete_rejected) {
        return Err(StepError::Assertion(format!(
            "CLI built-in '{}' profile mutation was not rejected: {out:?}",
            domain.as_str()
        )));
    }
    Ok(())
}

pub(super) fn then_filtered_generate_passed(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::FilteredGenerateCl(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.filtered_generate_cl".to_string(),
        ));
    };
    if !out.passed {
        return Err(StepError::Assertion(
            "CLI filtered generate did not report passed true".to_string(),
        ));
    }
    Ok(())
}

pub(super) fn then_filtered_generate_cl_bundle(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::FilteredGenerateCl(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.filtered_generate_cl".to_string(),
        ));
    };
    world.record_observation("cl_operation_count", out.cl_operation_count.to_string());
    verify_r2_filtered_generate_cl(&out)
}

pub(super) fn then_inspect_single_format(
    world: &mut BddWorld,
    format: CliInspectFormatKind,
) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::InspectFormats(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.inspect_formats".to_string(),
        ));
    };
    world.record_observation("inspected_kind", out.inspected_kind.clone());
    verify_r2_inspect_single_format(&out, format)
}

pub(super) fn then_advisor_strict_failed(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::AdvisorFix(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState("cli_r2.advisor_fix".to_string()));
    };
    if !out.strict_check_failed || !out.strict_human_non_empty {
        return Err(StepError::Assertion(format!(
            "CLI strict advisor check did not fail cleanly: {out:?}"
        )));
    }
    Ok(())
}

pub(super) fn then_advisor_fix_applied(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::AdvisorFix(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState("cli_r2.advisor_fix".to_string()));
    };
    world.record_observation("applied_fix_count", out.applied_fix_count.to_string());
    if out.applied_fix_count == 0 {
        return Err(StepError::Assertion(
            "CLI advisor fix applied 0 fixes".to_string(),
        ));
    }
    Ok(())
}

pub(super) fn then_reach_positive_diameter(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::ReachAnalysis(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState("cli_r2.reach_analysis".to_string()));
    };
    world.record_observation("tool_diameter_mm", format!("{:.2}", out.tool_diameter_mm));
    if out.tool_diameter_mm <= 0.0 || !out.oversized_tool_human_non_empty {
        return Err(StepError::Assertion(format!(
            "CLI reach analysis diameter invalid: {out:?}"
        )));
    }
    Ok(())
}

pub(super) fn then_reach_setup_id(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::ReachAnalysis(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState("cli_r2.reach_analysis".to_string()));
    };
    verify_r2_reach(&out)
}

pub(super) fn then_verify_gcode_shapes_passed(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::VerifyGcodePositive(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.verify_gcode_positive".to_string(),
        ));
    };
    if !out.bounds_passed || !out.cyl_passed {
        return Err(StepError::Assertion(format!(
            "CLI verify-gcode stock shapes failed: {out:?}"
        )));
    }
    Ok(())
}

pub(super) fn then_verify_gcode_stl_exported(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::VerifyGcodePositive(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.verify_gcode_positive".to_string(),
        ));
    };
    verify_r2_verify_gcode_positive(&out)
}

pub(super) fn then_verify_gcode_crash(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::VerifyGcodeCrash(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.verify_gcode_crash".to_string(),
        ));
    };
    verify_r2_verify_gcode_crash(&out)
}

pub(super) fn then_validate_banner_passed(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::ValidatePhysicsPass(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.validate_physics_pass".to_string(),
        ));
    };
    if !out.human_passed_banner || !out.json_passed {
        return Err(StepError::Assertion(format!(
            "CLI validate did not report PASSED: {out:?}"
        )));
    }
    Ok(())
}

pub(super) fn then_validate_physics_json(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::ValidatePhysicsPass(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.validate_physics_pass".to_string(),
        ));
    };
    verify_r2_validate_pass(&out)
}

pub(super) fn then_simulate_tridexel_probes(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::SimulateMetrology(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.simulate_metrology".to_string(),
        ));
    };
    world.record_observation("tridexel_ray_hits", out.tridexel_ray_hits.to_string());
    verify_r2_sim_tridexel_probes(&out)
}

pub(super) fn then_simulate_heightmap_probes(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::SimulateMetrology(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.simulate_metrology".to_string(),
        ));
    };
    world.record_observation("heightmap_ray_hits", out.heightmap_ray_hits.to_string());
    verify_r2_sim_heightmap_probes(&out)
}

pub(super) fn then_simulate_smooth_preview(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::SimulateMetrology(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.simulate_metrology".to_string(),
        ));
    };
    verify_r2_sim_smooth_preview(&out)
}

pub(super) fn then_simulate_surface_finish(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::SimulateMetrology(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.simulate_metrology".to_string(),
        ));
    };
    verify_r2_sim_surface_finish(&out)
}

pub(super) fn then_simulate_stock_stl(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::SimulateMetrology(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.simulate_metrology".to_string(),
        ));
    };
    verify_r2_sim_stock_stl(&out)
}

pub(super) fn then_carryover_build_banner(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::CarryoverBuild(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.carryover_build".to_string(),
        ));
    };
    if !out.build_succeeded_banner {
        return Err(StepError::Assertion(
            "CLI build did not print Build SUCCEEDED".to_string(),
        ));
    }
    Ok(())
}

pub(super) fn then_carryover_build_files(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::CarryoverBuild(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.carryover_build".to_string(),
        ));
    };
    world.record_observation("summary_file_count", out.summary_file_count.to_string());
    verify_r2_carryover_build(&out)
}

pub(super) fn then_reload_step_banner(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::ReloadStep(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState("cli_r2.reload_step".to_string()));
    };
    if !out.human_banner_present {
        return Err(StepError::Assertion(
            "CLI reload-step missing Associative STEP Reload banner".to_string(),
        ));
    }
    Ok(())
}

pub(super) fn then_reload_step_json(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::ReloadStep(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState("cli_r2.reload_step".to_string()));
    };
    verify_r2_reload_step(&out)
}

pub(super) fn then_bundle_packed_exists(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::BundleRoundTrip(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.bundle_round_trip".to_string(),
        ));
    };
    if !out.pack_banner_present {
        return Err(StepError::Assertion(
            "CLI bundle pack did not produce chipz archive".to_string(),
        ));
    }
    Ok(())
}

pub(super) fn then_bundle_unpacked_setups(world: &mut BddWorld) -> Result<(), StepError> {
    let Some(CliCommandCoverageOutcome::BundleRoundTrip(out)) =
        world.cli_command_coverage.last_outcome.clone()
    else {
        return Err(StepError::MissingState(
            "cli_r2.bundle_round_trip".to_string(),
        ));
    };
    world.record_observation("unpacked_setups", out.unpacked_setup_count.to_string());
    if !out.unpack_banner_present
        || out.expected_setup_count == 0
        || out.unpacked_setup_count != out.expected_setup_count
    {
        return Err(StepError::Assertion(format!(
            "CLI bundle unpack setup count mismatch: {out:?}"
        )));
    }
    Ok(())
}
