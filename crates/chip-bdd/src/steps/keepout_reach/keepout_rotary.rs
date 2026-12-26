//! Rotary and indexed 3+1 fixture/keep-out avoidance BDD steps:
//! scenarios K5–K6 (rotary axial keep-out band with safe radial retracts, and
//! indexed 3+1 orientation-aware fixture avoidance).

use chip_cam::{
    AvoidRegionConfig, FacingParams, HeightReference, HeightSpec, MachiningBoundaryMode, Operation,
    OperationKind, OperationRotaryMode, StrategyParams, ToolContainmentMode,
    ToolpathInspectionReport,
};
use chip_math::ParamLength;

use crate::{
    builders::{tools::flat_endmill, world_context::active_setup_mut},
    registry::{StepError, StepRegistry},
    steps::params::RotaryKeepoutOpKind,
    template::StepArgs,
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    // `keepout_reach/verify.rs` is owned by `p54-m6` in Wave 4; retain a zero-cost
    // function-pointer reference so `chip-bdd` compiles with `-D dead-code` in isolation.
    let _legacy_ref: fn(&str, &chip_cam::GeneratedToolpath, f64, f64) -> Result<(), StepError> =
        super::verify::verify_rotary_axial_keepout_band;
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

/// Verifies a rotary toolpath report machines both sides of the central axial keep-out band
/// (`[-excluded_half_x_mm, +excluded_half_x_mm]`) with safe radial retracts above
/// `safe_retract_z_min_mm`.
pub fn verify_rotary_axial_keepout_band_report(
    label: &str,
    rep: &ToolpathInspectionReport,
    excluded_half_x_mm: f64,
    safe_retract_z_min_mm: f64,
) -> Result<(), StepError> {
    if rep.summary.cut_move_count + rep.summary.finish_cut_move_count == 0 {
        return Err(StepError::Assertion(format!(
            "{label}: emitted zero cutting segments"
        )));
    }
    let min_x = rep.cutting_bounds_min_wcs[0];
    let max_x = rep.cutting_bounds_max_wcs[0];
    let tol_x = excluded_half_x_mm - 0.05;
    if min_x > -tol_x || max_x < tol_x {
        return Err(StepError::Assertion(format!(
            "{label}: expected cuts on both sides of keep-out band ±{excluded_half_x_mm:.2}, got cutting X [{min_x:.2}, {max_x:.2}]"
        )));
    }
    if rep.summary.rapid_move_count == 0 {
        return Err(StepError::Assertion(format!(
            "{label}: expected safe radial rapid retracts across excluded axial band, got 0 rapid moves"
        )));
    }
    if rep.rapid_bounds_max_wcs[2] < safe_retract_z_min_mm {
        return Err(StepError::Assertion(format!(
            "{label}: rapid radial retract max Z ({:.2} mm) fell below safe retract Z {safe_retract_z_min_mm:.2} mm",
            rep.rapid_bounds_max_wcs[2]
        )));
    }
    if let Some(min_ko) = rep.min_keepout_clearance_xy_mm
        && min_ko < -0.05
    {
        return Err(StepError::Assertion(format!(
            "{label}: cutting moves intruded into keep-out band (min_keepout_clearance_xy_mm={min_ko:.3} mm)"
        )));
    }
    Ok(())
}

fn then_single_rotary_axial_keepout_splits_with_safe_retracts(
    world: &mut BddWorld,
    op: RotaryKeepoutOpKind,
) -> Result<(), StepError> {
    let (excluded_half_x_mm, safe_retract_z_min_mm) = {
        let st = world
            .keepout_reach
            .rotary_axial_keepout
            .as_ref()
            .ok_or_else(|| StepError::MissingState("rotary_axial_keepout".to_string()))?;
        (st.excluded_half_x_mm, st.safe_retract_z_min_mm)
    };

    let label = match op {
        RotaryKeepoutOpKind::Rotary2Linear => "Rotary2Linear",
        RotaryKeepoutOpKind::Rotary4AxisSim => "Rotary4AxisSim",
    };
    let rep = world
        .query_with_driver(|drv, env| drv.query_toolpath_inspection(env, 0, 0, true))?
        .map_err(|e| StepError::Assertion(format!("{label} toolpath inspect failed: {e}")))?;
    world.record_observation(
        format!("{label}.keepout_cut_x_and_rapid_z"),
        format!(
            "X=[{:.2}, {:.2}] mm, rapid_max_z={:.2} mm, min_ko={:?}",
            rep.cutting_bounds_min_wcs[0],
            rep.cutting_bounds_max_wcs[0],
            rep.rapid_bounds_max_wcs[2],
            rep.min_keepout_clearance_xy_mm
        ),
    );
    verify_rotary_axial_keepout_band_report(
        label,
        &rep,
        excluded_half_x_mm,
        safe_retract_z_min_mm,
    )?;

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
    let min_clearance_mm = world
        .keepout_reach
        .indexed_fixture_avoid
        .as_ref()
        .ok_or_else(|| StepError::MissingState("indexed_fixture_avoid".to_string()))?
        .min_clearance_mm;

    let rep = world
        .query_with_driver(|drv, env| drv.query_toolpath_inspection(env, 0, 0, true))?
        .map_err(|e| StepError::Assertion(format!("Indexed A=0° toolpath inspect failed: {e}")))?;
    if rep.summary.cut_move_count + rep.summary.finish_cut_move_count == 0 {
        return Err(StepError::Assertion(
            "Indexed A=0° emitted zero cutting segments".to_string(),
        ));
    }
    let min_fix_xy = rep.min_fixture_clearance_xy_mm.ok_or_else(|| {
        StepError::Assertion(
            "Indexed A=0° missing min_fixture_clearance_xy_mm for top-side fixture".to_string(),
        )
    })?;
    // `min_fixture_clearance_xy_mm` already subtracts tool_radius_mm (3.0 mm for 6 mm endmill).
    let expected_edge_clr = (min_clearance_mm - 3.0).max(0.0);
    world.record_observation(
        "indexed_a0.min_fixture_clearance_xy_mm",
        format!("{min_fix_xy:.3} (expected >= {expected_edge_clr:.3})"),
    );
    if min_fix_xy < expected_edge_clr {
        return Err(StepError::Assertion(format!(
            "Indexed A=0° fixture XY clearance {min_fix_xy:.3} mm fell below required {expected_edge_clr:.3} mm"
        )));
    }
    Ok(())
}

fn then_indexed_opposite_face_unobstructed(world: &mut BddWorld) -> Result<(), StepError> {
    let rep = world
        .query_with_driver(|drv, env| drv.query_toolpath_inspection(env, 0, 0, true))?
        .map_err(|e| {
            StepError::Assertion(format!("Indexed A=180° toolpath inspect failed: {e}"))
        })?;
    if rep.summary.cut_move_count + rep.summary.finish_cut_move_count == 0 {
        return Err(StepError::Assertion(
            "Indexed A=180° emitted zero cutting segments".to_string(),
        ));
    }
    let cmin = rep.cutting_bounds_min_wcs;
    let cmax = rep.cutting_bounds_max_wcs;
    world.record_observation(
        "indexed_a180.cut_xy_and_fix_clr",
        format!(
            "X=[{:.2}, {:.2}], Y=[{:.2}, {:.2}], min_fix_xy={:?}, min_fix_z={:?}",
            cmin[0],
            cmax[0],
            cmin[1],
            cmax[1],
            rep.min_fixture_clearance_xy_mm,
            rep.min_fixture_clearance_z_mm
        ),
    );
    if cmin[0] > -3.0 || cmax[0] < 3.0 || cmin[1] > -3.0 || cmax[1] < 3.0 {
        return Err(StepError::Assertion(format!(
            "Indexed A=180° rotated top fixture underneath workpiece, so center should be machined (got X=[{:.2}, {:.2}], Y=[{:.2}, {:.2}])",
            cmin[0], cmax[0], cmin[1], cmax[1]
        )));
    }
    Ok(())
}

#[cfg(test)]
mod p54_m7_tests {
    use chip_cam::{ToolpathBuilder, ToolpathInspectContext, inspect_toolpath};
    use chip_math::DisplayUnit;

    use super::*;

    #[test]
    fn negative_rotary_keepout_band_report_verifier_rejects_empty_report() {
        let op = Operation::new("op_ko", "KO", OperationKind::Rotary2Linear);
        let rep = inspect_toolpath(&ToolpathInspectContext {
            op: &op,
            toolpath: &ToolpathBuilder::new("op_ko").finish(),
            resolved_setup: None,
            tool: None,
            doc: None,
            sketches: &[],
            shared_avoid_regions: &[],
            fixtures: &[],
            display_unit: DisplayUnit::Millimeter,
            include_clearances: false,
        });
        assert!(verify_rotary_axial_keepout_band_report("TestRotKo", &rep, 8.0, 25.0).is_err());
    }
}
