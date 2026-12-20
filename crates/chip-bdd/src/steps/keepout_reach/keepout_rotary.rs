//! Rotary and indexed 3+1 fixture/keep-out avoidance BDD steps:
//! scenarios K5–K6 (rotary axial keep-out band with safe radial retracts, and
//! indexed 3+1 orientation-aware fixture avoidance).

use chip_cam::{
    AvoidRegionConfig, FacingParams, HeightReference, HeightSpec, MachiningBoundaryMode, Operation,
    OperationKind, OperationRotaryMode, StrategyParams, ToolContainmentMode,
};
use chip_math::ParamLength;

use crate::{
    builders::{tools::flat_endmill, world_context::active_setup_mut},
    registry::{StepError, StepRegistry},
    steps::{common::cached_toolpath, params::RotaryKeepoutOpKind},
    template::StepArgs,
    world::BddWorld,
};

use super::{
    fixtures::count_cutting_samples_within_rect_clearance,
    verify::{verify_no_cuts_inside_keepout_rect, verify_rotary_axial_keepout_band},
};

pub(super) fn register(reg: &mut StepRegistry) {
    // K5
    reg.then_param(
        "the {op:RotaryKeepoutOpKind} passes machine both sides of the axial keep-out band with safe radial retracts",
        then_single_rotary_axial_keepout_splits_with_safe_retracts,
    );

    // K6
    reg.given_template(
        "an indexed 3+1 facing operation at {angle:usize} degrees with avoid-all-fixtures enabled",
        given_indexed_facing_op_at_angle_with_fixture_avoidance,
    );
    reg.then(
        "the active-face indexed pass excludes the top-side fixture",
        then_indexed_active_face_excludes_fixture,
    );
    reg.then(
        "the opposite-face indexed pass machines across the center unobstructed",
        then_indexed_opposite_face_unobstructed,
    );
}

// ── Scenario K5: Rotary axial keep-out splits passes with safe radial retracts ───────────────────

fn then_single_rotary_axial_keepout_splits_with_safe_retracts(
    world: &mut BddWorld,
    op: RotaryKeepoutOpKind,
) -> Result<(), StepError> {
    let st = world
        .keepout_reach
        .rotary_axial_keepout
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rotary_axial_keepout".to_string()))?;

    let label = match op {
        RotaryKeepoutOpKind::Rotary2Linear => "Rotary2Linear",
        RotaryKeepoutOpKind::Rotary4AxisSim => "Rotary4AxisSim",
    };
    let tp = cached_toolpath(world, 0, 0, &format!("{label} toolpath"))?;
    verify_rotary_axial_keepout_band(label, &tp, st.excluded_half_x_mm, st.safe_retract_z_min_mm)?;

    if world.driver_sim_results.len() < 2 {
        return Err(StepError::Assertion(
            "expected both cylindrical and volumetric rotary simulation results".to_string(),
        ));
    }
    Ok(())
}

// ── Scenario K6: Indexed 3+1 fixture avoidance orientation awareness ─────────────────────────────

fn given_indexed_facing_op_at_angle_with_fixture_avoidance(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let angle_deg = args.usize("angle")? as f64;
    let radial_clr = world.rng.f64_step("radial_clearance_mm", 0.4, 0.8, 0.2);
    let cut_depth = world.rng.f64_step("face_cut_depth_mm", 1.5, 2.5, 0.5);

    let tool = flat_endmill("flat_6_idx", 1, 6.0)
        .flute_length(20.0)
        .stickout(40.0)
        .build();
    let tool_id = tool.id.clone();
    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.ensure_tool_embedded(&tool);
    }

    let mut face_p = FacingParams::default();
    face_p.boundary.boundary_mode = MachiningBoundaryMode::ModelBoundingBox;
    face_p.boundary.tool_containment = ToolContainmentMode::ToolInsideBoundary;
    face_p.boundary.model_bounds_offset_x_neg = ParamLength::from_mm(-2.0);

    let mut op = Operation::new(
        format!("op_a{}", angle_deg as u32),
        format!("Face A{}", angle_deg as u32),
        OperationKind::Facing,
    );
    op.tool_id = Some(tool_id);
    op.rotary = OperationRotaryMode::Indexed3Plus1 { angle_deg };
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -cut_depth);
    op.strategy = Some(StrategyParams::Facing(face_p));
    op.avoid = AvoidRegionConfig {
        avoid_all_fixtures: true,
        radial_clearance: ParamLength::from_mm(radial_clr),
        axial_clearance: ParamLength::from_mm(0.5),
        ..AvoidRegionConfig::default()
    };

    let setup = active_setup_mut(world)?;
    setup.operations.push(op);
    world.cursor.active_op_idx = Some(setup.operations.len().saturating_sub(1));
    if let Some(st) = world.keepout_reach.indexed_fixture_avoid.as_mut() {
        st.min_clearance_mm = 3.0 + radial_clr - 0.15;
    }
    Ok(())
}

fn then_indexed_active_face_excludes_fixture(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .keepout_reach
        .indexed_fixture_avoid
        .as_ref()
        .ok_or_else(|| StepError::MissingState("indexed_fixture_avoid".to_string()))?;

    let tp_0 = cached_toolpath(world, 0, 0, "op_a0 toolpath")?;
    let h = st.clamp_half_xy_mm;
    verify_no_cuts_inside_keepout_rect("Indexed A=0°", &tp_0, [-h, -h, h, h], st.min_clearance_mm)
}

fn then_indexed_opposite_face_unobstructed(world: &mut BddWorld) -> Result<(), StepError> {
    let tp_180 = cached_toolpath(world, 0, 0, "op_a180 toolpath")?;
    let hits_a180 =
        count_cutting_samples_within_rect_clearance(&tp_180, [-3.0, -3.0, 3.0, 3.0], 1e-6);
    if hits_a180 == 0 {
        return Err(StepError::Assertion(
            "Indexed A=180° rotated top fixture underneath workpiece, so center should be machined!"
                .to_string(),
        ));
    }
    Ok(())
}
