//! Contextual `Given` templates for workholding fixture presets and simulation fault injection.

use crate::{
    builders::world_context::{add_fixture_to_active_setup, apply_fault_to_active_op},
    registry::{StepError, StepRegistry},
    steps::params::{FixturePreset, SimFaultMode},
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.given_param("a {fixture:FixturePreset} fixture", given_fixture_preset);
    reg.given_param(
        "a configured {fault:SimFaultMode} fault",
        given_sim_fault_mode,
    );
}

fn given_fixture_preset(world: &mut BddWorld, fixture: FixturePreset) -> Result<(), StepError> {
    let _idx = add_fixture_to_active_setup(world, fixture.to_context())?;
    Ok(())
}

fn given_sim_fault_mode(world: &mut BddWorld, fault: SimFaultMode) -> Result<(), StepError> {
    apply_fault_to_active_op(world, fault.to_context())
}
