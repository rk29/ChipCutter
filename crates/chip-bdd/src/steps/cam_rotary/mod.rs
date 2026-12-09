//! BDD step bindings, state, and negative assertion tests for 4th-axis rotary machining
//! strategies, surface quality, metrology, and hardening.
//!
//! Covers `behavior/cam/rotary_4axis_strategies.feature`.

mod open_pocket_stubs;
mod rotary_core;
mod rotary_hardening;
mod rotary_quality;
mod state;
mod verify;

#[cfg(test)]
pub use open_pocket_stubs::{
    verify_indexed_open_pocket_cross_and_axial_bounds, verify_rotary_chuck_and_tailstock_guards,
    verify_rotary_holding_stub_probes,
};
pub(crate) use rotary_core::when_run_rotary_stock_simulation_for_setup;
pub use state::*;

use crate::{
    registry::{StepError, StepRegistry},
    world::BddWorld,
};

/// Registers all 4th-axis rotary machining step definitions.
pub fn register(reg: &mut StepRegistry) {
    rotary_core::register(reg);
    rotary_quality::register(reg);
    rotary_hardening::register(reg);
    open_pocket_stubs::register(reg);
}

/// Dispatches canonical `When I generate toolpaths for the setup` when a multi-setup or
/// multi-project rotary scenario state is active.
pub(crate) fn try_generate_rotary_toolpaths(world: &mut BddWorld) -> Option<Result<(), StepError>> {
    if world.cam_rotary.rotary_2lin_axes.is_some() {
        return Some(rotary_core::when_gen_rotary_2linear_axes(world));
    }
    if world.cam_rotary.rotary_4ax_helical.is_some() {
        return Some(rotary_core::when_gen_rotary_4axis_helical(world));
    }
    if world.cam_rotary.stepped_ceiling.is_some() {
        return Some(rotary_quality::when_gen_stepped_ceiling(world));
    }
    if world.cam_rotary.rotary_cusp_quality.is_some() {
        return Some(rotary_quality::when_gen_rotary_cusp_finishing(world));
    }
    if world.cam_rotary.rotary_box_stock.is_some() {
        return Some(rotary_hardening::when_gen_box_stock_rotary(world));
    }
    None
}

/// Dispatches canonical `When I attempt to generate toolpaths for the setup` for rotary chuck guard cases.
pub(crate) fn try_attempt_generate_rotary_toolpaths(
    world: &mut BddWorld,
) -> Option<Result<(), StepError>> {
    if world.cam_rotary.chuck_guard_cases.is_some() {
        return Some(rotary_quality::when_attempt_gen_chuck_intruding(world));
    }
    None
}

/// Dispatches canonical `When I run 4th-axis rotary stock simulation for the setup` when a custom
/// rotary scenario state is active.
pub(crate) fn try_run_rotary_sim(world: &mut BddWorld) -> Option<Result<(), StepError>> {
    if world.cam_rotary.rotary_2lin_axes.is_some() {
        return Some(rotary_core::when_sim_rotary_2linear_axes(world));
    }
    if world.cam_rotary.rotary_4ax_helical.is_some() {
        return Some(rotary_core::when_sim_rotary_4axis_helical(world));
    }
    if world.cam_rotary.stepped_ceiling.is_some() {
        return Some(rotary_quality::when_sim_stepped_ceiling(world));
    }
    if world.cam_rotary.rotary_cusp_quality.is_some() {
        return Some(rotary_quality::when_sim_rotary_cusp_finishing(world));
    }
    if world.cam_rotary.rotary_offaxis_metrology.is_some() {
        return Some(rotary_hardening::when_run_polar_rotary_sims(world));
    }
    None
}

/// Dispatches canonical `When I run volumetric 3D stock simulation for the setup` when a volumetric
/// rotary scenario state is active.
pub(crate) fn try_run_volumetric_rotary_sim(world: &mut BddWorld) -> Option<Result<(), StepError>> {
    if world.cam_rotary.rotary_metrology.is_some() {
        return Some(rotary_quality::when_run_rotary_metrology_sim(world));
    }
    if world.cam_rotary.rotary_box_stock.is_some() {
        return Some(rotary_hardening::when_sim_box_stock_rotary(world));
    }
    if world.cam_rotary.rotary_offaxis_reach.is_some() {
        return Some(rotary_hardening::when_sim_offaxis_eccentric(world));
    }
    if world.cam_rotary.rotary_offaxis_metrology.is_some() {
        return Some(rotary_hardening::when_run_volumetric_rotary_sims(world));
    }
    None
}

pub(crate) fn try_run_rotary_advisor(world: &mut BddWorld) -> Option<Result<(), StepError>> {
    if world.cam_rotary.rotary_advisor_parity.is_some() {
        return Some(rotary_hardening::when_eval_rotary_advisor_preceded(world));
    }
    None
}

pub(crate) fn try_apply_rotary_advisor_fixes(
    world: &mut BddWorld,
) -> Option<Result<(), StepError>> {
    if world.cam_rotary.rotary_advisor_parity.is_some() {
        return Some(rotary_hardening::when_fix_rotary_advisor_unroughed(world));
    }
    None
}

pub(crate) fn try_verify_rotary_advisor_zero_critical(
    world: &mut BddWorld,
) -> Option<Result<(), StepError>> {
    if world.cam_rotary.rotary_advisor_parity.is_some() {
        return Some(rotary_hardening::then_rotary_advisor_preceded_zero_critical(world));
    }
    None
}

pub(crate) fn try_verify_rotary_gen_error(world: &mut BddWorld) -> Option<Result<(), StepError>> {
    if world.cam_rotary.chuck_guard_cases.is_some() {
        return Some(rotary_quality::then_chuck_intruding_rejected(world));
    }
    if world
        .project
        .as_ref()
        .is_some_and(|p| p.setups.first().is_some_and(|s| s.id == "s_2lin_reject"))
    {
        return Some(rotary_core::then_rotary_reject_invalid_setup(world));
    }
    None
}

pub(crate) fn try_verify_rotary_gen_warning(world: &mut BddWorld) -> Option<Result<(), StepError>> {
    if world
        .project
        .as_ref()
        .is_some_and(|p| p.project_name == "Over 360 Wrap")
    {
        return Some(rotary_quality::then_wrap_over_360_warns(world));
    }
    None
}
