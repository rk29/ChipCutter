//! Multi-model placement, cutter defaults, stepover, and invalid-parameter parity BDD steps.

use chip_cam::{
    AdaptiveClearingParams, Contour2DParams, DovetailParams, Operation, OperationKind,
    Pencil3DParams, Pocket2DParams, PocketStrategyKind, Rotary2LinearParams, Rotary4AxisSimParams,
    RotaryAxisKind, RotaryDriveMode, SetupPartPlacement, SlotUndercutParams, StrategyParams,
};
#[cfg(test)]
use chip_tools::CutterGeometry;
use chip_tools::Tool;

use crate::{
    driver::cross_surface_parity_types::{
        CrossSurfaceParityOutcome, CrossSurfaceParityRequest, P50ParamRejectOutcome,
        P50SecondPartImportObs,
    },
    registry::StepError,
    steps::params::{DefaultCutterKind, InvalidCamParamKind, StepoverStrategyKind},
    template::StepArgs,
    world::BddWorld,
};

use super::{attach_plate_project, make_flat_tool_with_preset, sample_plate_bytes_and_doc};

// ════════════════════════════════════════════════════════════════════════════════════════════════
// Feature 3: Explicit Multi-Part Placements Exclusion Parity
// ════════════════════════════════════════════════════════════════════════════════════════════════

pub(super) fn given_multimodel_project_with_explicit_first_placement(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let first_id = attach_plate_project(world, "P50 Explicit Multi-Model")?;
    let active_setup_idx = world.active_setup_idx;
    let mut project = world.edit_project_doc()?;
    let setup = &mut project.setups[active_setup_idx];
    setup.part_placements = vec![SetupPartPlacement::new(first_id)];
    drop(project);
    world.cross_surface_parity.second_part_import = None;
    Ok(())
}

pub(super) fn when_import_second_part_model(world: &mut BddWorld) -> Result<(), StepError> {
    let (step_bytes, _) = sample_plate_bytes_and_doc()?;
    let outcome =
        world.dispatch_cross_surface_parity(CrossSurfaceParityRequest::ImportSecondPartModel {
            file_name: "p50_second_part.step".to_string(),
            step_bytes: step_bytes.clone(),
        })?;
    world.mark_driver_exercised();
    world.register_model_bytes("p50_second_part.step", step_bytes);
    match outcome {
        CrossSurfaceParityOutcome::SecondPartImported(obs) => {
            world.record_observation("second_model_id", &obs.second_model_id);
            world.record_observation(
                "second_model_effective_included",
                format!("{:?}", obs.effective_included),
            );
            world.record_observation(
                "second_model_list_included",
                format!("{:?}", obs.placement_list_included),
            );
            world.cross_surface_parity.second_part_import = Some(obs);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected CrossSurfaceParityOutcome for ImportSecondPartModel: {other:?}"
        ))),
    }
}

/// Verifies `effective_setup_part_placements` marks the newly imported second part model as excluded.
/// Exposed publicly for negative unit testing.
pub fn verify_second_part_effective_excluded(
    obs: &P50SecondPartImportObs,
) -> Result<(), StepError> {
    if obs.effective_included != Some(false) {
        return Err(StepError::Assertion(format!(
            "expected effective setup part resolution for '{}' to be Some(false) (excluded), got {:?}",
            obs.second_model_id, obs.effective_included
        )));
    }
    Ok(())
}

/// Verifies the setup part placement list shows the newly imported second part model as excluded.
/// Exposed publicly for negative unit testing.
pub fn verify_second_part_placement_list_excluded(
    obs: &P50SecondPartImportObs,
) -> Result<(), StepError> {
    if obs.placement_list_included != Some(false) {
        return Err(StepError::Assertion(format!(
            "expected setup part placement list for '{}' to show Some(false) (excluded), got {:?}",
            obs.second_model_id, obs.placement_list_included
        )));
    }
    Ok(())
}

pub(super) fn then_effective_resolution_marks_second_excluded(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let obs = world
        .cross_surface_parity
        .second_part_import
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p50.second_part_import".to_string()))?;
    verify_second_part_effective_excluded(obs)
}

pub(super) fn then_placement_list_shows_second_excluded(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let obs = world
        .cross_surface_parity
        .second_part_import
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p50.second_part_import".to_string()))?;
    verify_second_part_placement_list_excluded(obs)
}

// ════════════════════════════════════════════════════════════════════════════════════════════════
// Feature 4: Canonical Cutter Defaults & Unified CLI/MCP Domain Parsers
// ════════════════════════════════════════════════════════════════════════════════════════════════

pub(super) fn when_add_default_cutter(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let cutter: DefaultCutterKind = args.param("cutter")?;
    let dia = args.var_num("dia")?;
    let outcome =
        world.dispatch_cross_surface_parity(CrossSurfaceParityRequest::AddDefaultCutter {
            cutter,
            diameter_mm: dia,
        })?;
    world.mark_driver_exercised();
    match outcome {
        CrossSurfaceParityOutcome::DefaultCutterAdded(tool) => {
            world.record_observation("added_default_tool_kind", tool.geometry.kind_label());
            world.record_observation(
                "added_default_tool_dia_mm",
                format!("{:.4}", tool.geometry.cutting_diameter_mm()),
            );
            world.cross_surface_parity.added_default_tool = Some(tool);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected CrossSurfaceParityOutcome for AddDefaultCutter: {other:?}"
        ))),
    }
}

/// Verifies `tool` has cutter kind matching `expected`. Exposed publicly for negative unit testing.
#[cfg(test)]
pub fn verify_added_tool_cutter_kind(
    tool: &Tool,
    expected: DefaultCutterKind,
) -> Result<(), StepError> {
    let expected_label = expected.to_cutter_kind().label();
    let actual_label = tool.geometry.kind_label();
    if actual_label != expected_label {
        return Err(StepError::Assertion(format!(
            "expected added project tool cutter kind '{expected_label}', got '{actual_label}'"
        )));
    }
    Ok(())
}

/// Verifies `tool` cutting diameter matches `expected_dia_mm` within `0.01 mm`.
/// Exposed publicly for negative unit testing.
#[cfg(test)]
pub fn verify_added_tool_diameter(tool: &Tool, expected_dia_mm: f64) -> Result<(), StepError> {
    let actual = tool.geometry.cutting_diameter_mm();
    if !actual.is_finite() || (actual - expected_dia_mm).abs() > 0.01 {
        return Err(StepError::Assertion(format!(
            "added tool diameter {actual:.4} mm deviates from expected {expected_dia_mm:.4} mm (> 0.01 mm)"
        )));
    }
    Ok(())
}

/// Verifies `tool.validate()` passes with zero errors. Exposed publicly for negative unit testing.
pub fn verify_tool_validates_cleanly(tool: &Tool) -> Result<(), StepError> {
    tool.validate()
        .map_err(|e| StepError::Assertion(format!("tool validation rejected '{}': {e}", tool.name)))
}

/// Verifies `tool` is a `BullNoseEndmill` whose `corner_radius_mm` is strictly `< 0.5 * micro_dia_mm`.
/// Exposed publicly for negative unit testing.
#[cfg(test)]
pub fn verify_micro_bull_nose_corner_radius(
    tool: &Tool,
    micro_dia_mm: f64,
) -> Result<(), StepError> {
    let cr = match tool.geometry {
        CutterGeometry::BullNoseEndmill {
            corner_radius_mm, ..
        } => corner_radius_mm,
        ref other => {
            return Err(StepError::Assertion(format!(
                "expected BullNoseEndmill, got {}",
                other.kind_label()
            )));
        }
    };
    let half = 0.5 * micro_dia_mm;
    if !cr.is_finite() || cr <= 0.0 || cr >= half {
        return Err(StepError::Assertion(format!(
            "micro bull-nose corner radius {cr:.4} mm must be strictly in (0, {half:.4}) mm"
        )));
    }
    Ok(())
}

pub(super) fn then_added_tool_has_cutter_kind(
    world: &mut BddWorld,
    cutter: DefaultCutterKind,
) -> Result<(), StepError> {
    let tid = world
        .cross_surface_parity
        .added_default_tool
        .as_ref()
        .map(|t| t.id.0.clone())
        .ok_or_else(|| StepError::MissingState("p50.added_default_tool".into()))?;
    let rep = world
        .query_with_driver(|drv, env| drv.query_tool_profile(env, &tid, &[]))?
        .map_err(|e| StepError::Assertion(format!("query_tool_profile('{tid}') failed: {e}")))?;
    world.record_observation("p50.tool_kind", rep.cutter_kind.label());
    if rep.cutter_kind != cutter.to_cutter_kind() {
        return Err(StepError::Assertion(format!(
            "expected cutter kind '{}', got '{}'",
            cutter.to_cutter_kind().label(),
            rep.cutter_kind.label()
        )));
    }
    Ok(())
}

pub(super) fn then_added_tool_has_diameter(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let dia = args.var_num("dia")?;
    let tid = world
        .cross_surface_parity
        .added_default_tool
        .as_ref()
        .map(|t| t.id.0.clone())
        .ok_or_else(|| StepError::MissingState("p50.added_default_tool".into()))?;
    let rep = world
        .query_with_driver(|drv, env| drv.query_tool_profile(env, &tid, &[]))?
        .map_err(|e| StepError::Assertion(format!("query_tool_profile('{tid}') failed: {e}")))?;
    world.record_observation("p50.tool_dia_mm", format!("{:.4}", rep.cutting_diameter_mm));
    if !rep.cutting_diameter_mm.is_finite() || (rep.cutting_diameter_mm - dia).abs() > 0.01 {
        return Err(StepError::Assertion(format!(
            "added tool diameter {:.4} mm deviates from expected {dia:.4} mm (> 0.01 mm)",
            rep.cutting_diameter_mm
        )));
    }
    Ok(())
}

pub(super) fn then_tool_validation_accepts_added_tool(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let tool = world
        .cross_surface_parity
        .added_default_tool
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p50.added_default_tool".to_string()))?;
    verify_tool_validates_cleanly(tool)
}

pub(super) fn then_added_micro_bull_nose_corner_radius_valid(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let micro_dia = args.var_num("micro_dia")?;
    let tid = world
        .cross_surface_parity
        .added_default_tool
        .as_ref()
        .map(|t| t.id.0.clone())
        .ok_or_else(|| StepError::MissingState("p50.added_default_tool".into()))?;
    let rep = world
        .query_with_driver(|drv, env| drv.query_tool_profile(env, &tid, &[]))?
        .map_err(|e| StepError::Assertion(format!("query_tool_profile('{tid}') failed: {e}")))?;
    let cr = rep.corner_radius_mm.ok_or_else(|| {
        StepError::Assertion(format!(
            "expected BullNoseEndmill corner_radius_mm, got {}",
            rep.cutter_kind.label()
        ))
    })?;
    world.record_observation("p50.micro_bull_corner_r_mm", format!("{cr:.4}"));
    if !cr.is_finite() || cr <= 0.0 || cr >= 0.5 * micro_dia {
        return Err(StepError::Assertion(format!(
            "micro bull-nose corner radius {cr:.4} mm must be strictly in (0, {:.4}) mm",
            0.5 * micro_dia
        )));
    }
    Ok(())
}

pub(super) fn given_setup_containing_stepover_strategy(
    world: &mut BddWorld,
    strategy: StepoverStrategyKind,
) -> Result<(), StepError> {
    let _ = attach_plate_project(world, "P50 Stepover Persistence")?;
    let tool = make_flat_tool_with_preset("p50_so_flat6", 1, 6.0, 24.0);
    let active_setup_idx = world.active_setup_idx;
    let mut project = world.edit_project_doc()?;
    project.ensure_tool_embedded(&tool);

    let setup = &mut project.setups[active_setup_idx];
    if matches!(
        strategy,
        StepoverStrategyKind::Rotary2Linear | StepoverStrategyKind::Rotary4AxisSim
    ) {
        setup.rotary.mode = RotaryDriveMode::TwoLinearPlusRotary;
        setup.rotary.axis = RotaryAxisKind::XAxis;
    }

    let mut op = Operation::new("op_p50_so", "Stepover Target Op", strategy.operation_kind());
    op.tool_id = Some(tool.id.clone());
    op.strategy = Some(match strategy {
        StepoverStrategyKind::Adaptive2D => StrategyParams::Pocket2D(Pocket2DParams {
            strategy: PocketStrategyKind::Adaptive(AdaptiveClearingParams::default()),
            ..Pocket2DParams::default()
        }),
        StepoverStrategyKind::Contour2D => StrategyParams::Contour2D(Contour2DParams {
            roughing_passes: 2,
            ..Contour2DParams::default()
        }),
        StepoverStrategyKind::Pencil3D => StrategyParams::Pencil3D(Pencil3DParams {
            num_offset_passes: 2,
            ..Pencil3DParams::default()
        }),
        StepoverStrategyKind::Rotary2Linear => StrategyParams::Rotary2Linear(Rotary2LinearParams {
            use_cusp_height: false,
            ..Rotary2LinearParams::default()
        }),
        StepoverStrategyKind::Rotary4AxisSim => {
            StrategyParams::Rotary4AxisSim(Rotary4AxisSimParams {
                use_cusp_height: false,
                ..Rotary4AxisSimParams::default()
            })
        }
        StepoverStrategyKind::SlotUndercut => {
            StrategyParams::SlotUndercut(SlotUndercutParams::default())
        }
        StepoverStrategyKind::Dovetail => StrategyParams::Dovetail(DovetailParams::default()),
    });
    setup.operations.push(op);
    drop(project);
    world.cross_surface_parity.stepover_strategy = Some(strategy);
    world.cross_surface_parity.observed_stepover_mm = None;
    Ok(())
}

pub(super) fn when_set_operation_stepover(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let stepover = args.var_num("stepover")?;
    let strategy = world
        .cross_surface_parity
        .stepover_strategy
        .ok_or_else(|| StepError::MissingState("p50.stepover_strategy".to_string()))?;
    let setup_idx = world.active_setup_idx;
    let outcome =
        world.dispatch_cross_surface_parity(CrossSurfaceParityRequest::SetOperationStepover {
            setup_idx,
            op_idx: 0,
            strategy,
            stepover_mm: stepover,
        })?;
    world.mark_driver_exercised();
    match outcome {
        CrossSurfaceParityOutcome::OperationStepoverUpdated {
            effective_stepover_mm,
        } => {
            world.record_observation(
                "effective_stepover_mm",
                format!("{effective_stepover_mm:.4}"),
            );
            world.cross_surface_parity.observed_stepover_mm = Some(effective_stepover_mm);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected CrossSurfaceParityOutcome for SetOperationStepover: {other:?}"
        ))),
    }
}

/// Verifies `observed_mm` matches `expected_mm` within `0.01 mm`. Exposed publicly for negative tests.
pub fn verify_effective_stepover_persisted(
    observed_mm: Option<f64>,
    expected_mm: f64,
    strategy: StepoverStrategyKind,
) -> Result<(), StepError> {
    let actual = observed_mm.ok_or_else(|| {
        StepError::Assertion(format!(
            "{strategy:?} operation did not record an effective stepover value"
        ))
    })?;
    if !actual.is_finite() || (actual - expected_mm).abs() > 0.01 {
        return Err(StepError::Assertion(format!(
            "{strategy:?} effective stepover {actual:.4} mm does not match requested {expected_mm:.4} mm"
        )));
    }
    Ok(())
}

pub(super) fn then_operation_records_effective_stepover(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let strategy: StepoverStrategyKind = args.param("strategy")?;
    let stepover = args.var_num("stepover")?;
    verify_effective_stepover_persisted(
        world.cross_surface_parity.observed_stepover_mm,
        stepover,
        strategy,
    )
}

pub(super) fn given_setup_with_2d_pocket_op(world: &mut BddWorld) -> Result<(), StepError> {
    let _ = attach_plate_project(world, "P50 Invalid Param Rejection")?;
    let tool = make_flat_tool_with_preset("p50_badp_flat6", 1, 6.0, 24.0);
    let active_setup_idx = world.active_setup_idx;
    let mut project = world.edit_project_doc()?;
    project.ensure_tool_embedded(&tool);
    let mut op = Operation::new("op_p50_badp", "Pocket Target", OperationKind::Pocket2D);
    op.tool_id = Some(tool.id.clone());
    op.strategy = Some(StrategyParams::Pocket2D(Pocket2DParams::default()));
    project.setups[active_setup_idx].operations.push(op);
    drop(project);
    world.cross_surface_parity.invalid_param_reject = None;
    Ok(())
}

pub(super) fn when_submit_invalid_param(
    world: &mut BddWorld,
    kind: InvalidCamParamKind,
) -> Result<(), StepError> {
    let outcome = world
        .dispatch_cross_surface_parity(CrossSurfaceParityRequest::SubmitInvalidParam { kind })?;
    world.mark_driver_exercised();
    match outcome {
        CrossSurfaceParityOutcome::InvalidParamRejected(rej) => {
            world.record_observation("invalid_param_rejected", rej.rejected.to_string());
            world.record_observation("invalid_param_error", &rej.error_message);
            world.cross_surface_parity.invalid_param_reject = Some(rej);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected CrossSurfaceParityOutcome for SubmitInvalidParam: {other:?}"
        ))),
    }
}

/// Verifies invalid domain parameter input was rejected with a specific parse error matching `kind`.
/// Exposed publicly for negative unit testing.
pub fn verify_invalid_param_rejected(
    rej: &P50ParamRejectOutcome,
    expected_kind: InvalidCamParamKind,
) -> Result<(), StepError> {
    if !rej.rejected {
        return Err(StepError::Assertion(format!(
            "invalid {expected_kind:?} parameter was unexpectedly accepted"
        )));
    }
    if rej.kind != expected_kind {
        return Err(StepError::Assertion(format!(
            "expected rejection for {expected_kind:?}, got {:?}",
            rej.kind
        )));
    }
    let low = rej.error_message.to_ascii_lowercase();
    let matches_reason = match expected_kind {
        InvalidCamParamKind::StockAnchor => {
            low.contains("anchor") || low.contains("box") || low.contains("invalid")
        }
        InvalidCamParamKind::HeightExpression => {
            low.contains("height") || low.contains("reference") || low.contains("invalid")
        }
        InvalidCamParamKind::CutterKind => {
            low.contains("cutter")
                || low.contains("type")
                || low.contains("tool")
                || low.contains("unknown")
        }
        InvalidCamParamKind::NonPositiveRpm => {
            low.contains("rpm") || low.contains("spindle") || low.contains("positive")
        }
    };
    if !matches_reason {
        return Err(StepError::Assertion(format!(
            "rejection error for {expected_kind:?} did not identify the parse error: '{}'",
            rej.error_message
        )));
    }
    Ok(())
}

pub(super) fn then_param_validation_rejects_parse_error(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let input_kind: InvalidCamParamKind = args.param("input_kind")?;
    let error_kind: InvalidCamParamKind = args.param("error_kind")?;
    if input_kind != error_kind {
        return Err(StepError::InvalidParameter(format!(
            "mismatched input_kind ({input_kind:?}) vs error_kind ({error_kind:?})"
        )));
    }
    let rej = world
        .cross_surface_parity
        .invalid_param_reject
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p50.invalid_param_reject".to_string()))?;
    verify_invalid_param_rejected(rej, error_kind)
}
