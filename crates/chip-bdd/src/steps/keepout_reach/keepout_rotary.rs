//! Rotary and indexed 3+1 fixture/keep-out avoidance BDD steps:
//! scenarios K5–K6 (rotary axial keep-out band with safe radial retracts, and
//! indexed 3+1 orientation-aware fixture avoidance).

use crate::{
    registry::{StepError, StepRegistry},
    steps::common::cached_toolpath,
    world::BddWorld,
};

use super::{
    fixtures::count_cutting_samples_within_rect_clearance,
    verify::{verify_no_cuts_inside_keepout_rect, verify_rotary_axial_keepout_band},
};

pub(super) fn register(reg: &mut StepRegistry) {
    // K5
    reg.then(
        "rotary passes machine both sides of the axial keep-out band with safe radial retracts across the obstruction",
        then_rotary_axial_keepout_splits_with_safe_retracts,
    );

    // K6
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

fn then_rotary_axial_keepout_splits_with_safe_retracts(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let st = world
        .keepout_reach
        .rotary_axial_keepout
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rotary_axial_keepout".to_string()))?;

    for (o_idx, label) in [(0, "Rotary2Linear"), (1, "Rotary4AxisSim")] {
        let tp = cached_toolpath(world, 0, o_idx, &format!("{label} toolpath"))?;
        verify_rotary_axial_keepout_band(
            label,
            &tp,
            st.excluded_half_x_mm,
            st.safe_retract_z_min_mm,
        )?;
    }

    if world.driver_sim_results.len() < 2 {
        return Err(StepError::Assertion(
            "expected both cylindrical and volumetric rotary simulation results".to_string(),
        ));
    }
    Ok(())
}

// ── Scenario K6: Indexed 3+1 fixture avoidance orientation awareness ─────────────────────────────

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
    let tp_180 = cached_toolpath(world, 0, 1, "op_a180 toolpath")?;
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
