//! Driver-agnostic CAM configuration, setup/keep-out/operation editing, and multi-setup
//! generation workflows shared across all 4 [`BddDriver`] implementations.

use std::collections::BTreeMap;

use chip_cad::CadDocument;
use chip_cam::{
    BoxAnchor27, GeometrySelectionItem, MachinabilityFix, MachinabilitySeverity, ManualTabAnchor,
    Operation, RotaryConfig, RotaryDriveMode, SharedAvoidRegion, StockAxis, StockConfig,
    StrategyParams, WcsConfig, WcsOriginMode,
};
use chip_math::{DVec3, ParamLength};
use chip_project::{ProjectDocument, ProjectMachinabilityReport, ToolpathCache};

use crate::{
    driver::{
        BddDriver, DriverGenerateOutcome, DriverGenerateRequest,
        cam_config_commands_types::{
            CamConfigCommandOutcome, OperationConfigSnapshot, P55KeepOutFaultObs, P55OpFaultObs,
            P55SetupFaultObs, SetupConfigSnapshot,
        },
    },
    registry::StepError,
    steps::params::{KeepOutFault, OpConfigFault, SetupConfigFault},
};

/// Generates toolpaths for all setups in `project` via the driver's atomic `generate_project`
/// primitive, updating `cache` and operation statuses cleanly.
#[allow(clippy::too_many_arguments)]
pub(crate) fn generate_project_all_setups(
    driver: &mut dyn BddDriver,
    project: &mut ProjectDocument,
    cad_doc: &CadDocument,
    cache: &mut ToolpathCache,
    cad_revision: u64,
    model_bytes: Option<(&str, &[u8])>,
    extra_model_files: Option<&BTreeMap<String, Vec<u8>>>,
) -> Result<DriverGenerateOutcome, StepError> {
    driver.generate_project(DriverGenerateRequest {
        project,
        cad_doc,
        cad_revision,
        cache,
        model_bytes,
        extra_model_files,
        setup_filter: None,
        op_filter: None,
    })
}

/// Builds a [`StockConfig::RelativeCylinder`] preserving the setup's rotary axis when cylindrical.
#[must_use]
pub(crate) fn build_relative_cylinder_stock(
    project: &ProjectDocument,
    setup_idx: usize,
    radial_allowance_mm: f64,
    axial_allowance_mm: f64,
) -> StockConfig {
    let axis = match &project.setups[setup_idx].stock {
        StockConfig::RelativeCylinder { axis, .. } | StockConfig::FixedCylinder { axis, .. } => {
            *axis
        }
        _ => StockAxis::X,
    };
    StockConfig::RelativeCylinder {
        axis,
        radial_offset: ParamLength::from_mm(radial_allowance_mm),
        top_offset: ParamLength::from_mm(axial_allowance_mm),
        bottom_offset: ParamLength::from_mm(0.0),
    }
}

/// Builds an updated [`StockConfig::RelativeBox`] with `top_allowance_mm`.
pub(crate) fn build_relative_box_top_stock(
    project: &ProjectDocument,
    setup_idx: usize,
    top_allowance_mm: f64,
) -> Result<StockConfig, StepError> {
    let mut stock = project.setups[setup_idx].stock.clone();
    if let StockConfig::RelativeBox {
        ref mut top_offset_z,
        ..
    } = stock
    {
        *top_offset_z = ParamLength::from_mm(top_allowance_mm);
        Ok(stock)
    } else {
        Err(StepError::Execution(
            "expected RelativeBox stock on setup".to_string(),
        ))
    }
}

/// Builds a simultaneous 4-axis [`RotaryConfig`] with chuck diameter & clearance offset.
#[must_use]
pub(crate) fn build_simultaneous_4axis_rotary(
    project: &ProjectDocument,
    setup_idx: usize,
    chuck_diameter_mm: f64,
    clearance_offset_mm: f64,
) -> RotaryConfig {
    let mut rotary = project.setups[setup_idx].rotary.clone();
    rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    rotary.chuck_diameter = ParamLength::from_mm(chuck_diameter_mm);
    if rotary.chuck_length.value_mm <= 0.0 {
        rotary.chuck_length = ParamLength::from_mm(25.0);
    }
    rotary.clearance_radial_offset = ParamLength::from_mm(clearance_offset_mm);
    rotary
}

/// Builds an updated [`WcsConfig`] anchored at `TOP_FRONT_LEFT` with a +2 mm X shift.
#[must_use]
pub(crate) fn build_shifted_top_front_left_wcs(
    project: &ProjectDocument,
    setup_idx: usize,
) -> WcsConfig {
    let mut wcs = project.setups[setup_idx].wcs.clone();
    wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_FRONT_LEFT,
    };
    wcs.additional_offset_wcs[0] =
        ParamLength::from_mm(wcs.additional_offset_wcs[0].value_mm + 2.0);
    wcs
}

/// Builds a [`GeometrySelectionItem::SketchLayerAll`] targeting `sketch_id`.
#[must_use]
pub(crate) fn sketch_layer_all_selection(sketch_id: String) -> GeometrySelectionItem {
    GeometrySelectionItem::SketchLayerAll {
        sketch_id,
        sub_layer: None,
        reverse: false,
        side_flip: false,
    }
}

/// Builds a [`ManualTabAnchor`] on contour 0 at `(s_norm, world_point_mm)`.
#[must_use]
pub(crate) fn manual_tab_anchor(s_norm: f64, world_point_mm: [f64; 3]) -> ManualTabAnchor {
    ManualTabAnchor {
        contour_index: 0,
        s_norm,
        world_point_mm: DVec3::from_array(world_point_mm),
    }
}

/// Clones `project.setups[setup_idx].operations[op_idx]` with updated max stepdown (`multiple_depths = true`).
#[must_use]
pub(crate) fn draft_op_with_stepdown(
    project: &ProjectDocument,
    setup_idx: usize,
    op_idx: usize,
    stepdown_mm: f64,
) -> Operation {
    let mut draft = project.setups[setup_idx].operations[op_idx].clone();
    draft.passes.max_stepdown = ParamLength::from_mm(stepdown_mm);
    draft.passes.multiple_depths = true;
    draft
}

/// Clones `project.setups[setup_idx].operations[op_idx]` with updated strategy stepover.
pub(crate) fn draft_op_with_stepover(
    project: &ProjectDocument,
    setup_idx: usize,
    op_idx: usize,
    stepover_mm: f64,
) -> Result<Operation, StepError> {
    let mut draft = project.setups[setup_idx].operations[op_idx].clone();
    let mut strat = draft
        .strategy
        .take()
        .unwrap_or_else(|| StrategyParams::default_for_kind(draft.kind));
    strat
        .set_stepover(ParamLength::from_mm(stepover_mm))
        .map_err(|e| StepError::Execution(format!("set_stepover failed: {e}")))?;
    draft.strategy = Some(strat);
    Ok(draft)
}

/// Runs up to 4 iterative machinability-advisor fix passes using driver-supplied `analyze` and
/// `apply_fix` callbacks, skipping suppressed operations and stopping when a pass applies 0 fixes.
pub(crate) fn apply_advisor_fixes_with<S>(
    state: &mut S,
    project_of: impl Fn(&S) -> &ProjectDocument,
    mut analyze: impl FnMut(&mut S) -> ProjectMachinabilityReport,
    mut apply_fix: impl FnMut(&mut S, usize, usize, MachinabilityFix) -> Result<bool, StepError>,
) -> Result<usize, StepError> {
    let mut applied_count = 0usize;
    for _pass in 0..4 {
        let report = analyze(state);
        let mut applied_this_pass = 0usize;
        for setup_rep in &report.setups {
            let Some(si) = project_of(state)
                .setups
                .iter()
                .position(|s| s.id == setup_rep.setup_id)
            else {
                continue;
            };
            for op_rep in &setup_rep.operations {
                if op_rep.suppressed {
                    continue;
                }
                let Some(oi) = project_of(state).setups[si]
                    .operations
                    .iter()
                    .position(|o| o.id == op_rep.op_id)
                else {
                    continue;
                };
                if let Some(fix) = op_rep.findings.iter().find_map(|f| {
                    if matches!(
                        f.severity,
                        MachinabilitySeverity::Critical | MachinabilitySeverity::Warning
                    ) {
                        f.suggested_fix.clone()
                    } else {
                        None
                    }
                }) && apply_fix(state, si, oi, fix)?
                {
                    applied_this_pass += 1;
                    applied_count += 1;
                }
            }
        }
        if applied_this_pass == 0 {
            break;
        }
    }
    Ok(applied_count)
}

/// Wraps a setup-config fault probe outcome with before/after setup snapshots.
#[must_use]
pub(crate) fn finish_setup_fault_obs(
    fault: SetupConfigFault,
    before: SetupConfigSnapshot,
    after: SetupConfigSnapshot,
    rejected: bool,
    error_message: String,
) -> CamConfigCommandOutcome {
    CamConfigCommandOutcome::SetupFaultRejected(Box::new(P55SetupFaultObs {
        fault,
        rejected,
        error_message,
        before,
        after,
    }))
}

/// Wraps a keep-out fault probe outcome with before/after keep-out snapshots.
#[must_use]
pub(crate) fn finish_keepout_fault_obs(
    fault: KeepOutFault,
    before: Vec<SharedAvoidRegion>,
    after: Vec<SharedAvoidRegion>,
    rejected: bool,
    error_message: String,
) -> CamConfigCommandOutcome {
    CamConfigCommandOutcome::KeepOutFaultRejected(P55KeepOutFaultObs {
        fault,
        rejected,
        error_message,
        before,
        after,
    })
}

/// Wraps an operation-config fault probe outcome with before/after operation snapshots.
#[must_use]
pub(crate) fn finish_op_fault_obs(
    fault: OpConfigFault,
    before_op: OperationConfigSnapshot,
    after_op: OperationConfigSnapshot,
    before_op_count: usize,
    after_op_count: usize,
    rejected: bool,
    error_message: String,
) -> CamConfigCommandOutcome {
    CamConfigCommandOutcome::OpFaultRejected(Box::new(P55OpFaultObs {
        fault,
        rejected,
        error_message,
        before_op,
        after_op,
        before_op_count,
        after_op_count,
    }))
}
