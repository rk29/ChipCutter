//! Contextual `Given` templates for workholding fixture presets, keep-out regions, machine
//! profile classes, and simulation fault injection.

use crate::{
    builders::world_context::{add_fixture_to_active_setup, apply_fault_to_active_op},
    registry::{StepError, StepRegistry},
    steps::params::{FixturePreset, KeepoutPreset, MachineClass, SimFaultMode},
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.given_param("a {fixture:FixturePreset} fixture", given_fixture_preset);
    reg.given_param(
        "a {keepout:KeepoutPreset} keep-out region",
        given_keepout_preset,
    );
    reg.given_param(
        "a target machine of class {machine:MachineClass}",
        given_target_machine_class,
    );
    reg.given_param(
        "a configured {fault:SimFaultMode} fault",
        given_sim_fault_mode,
    );
}

fn given_fixture_preset(world: &mut BddWorld, fixture: FixturePreset) -> Result<(), StepError> {
    let spec = fixture.to_context();
    if super::passes_setups_post::try_apply_extended_fixture(world, spec)? {
        return Ok(());
    }
    let _idx = add_fixture_to_active_setup(world, spec)?;
    Ok(())
}

fn given_keepout_preset(world: &mut BddWorld, keepout: KeepoutPreset) -> Result<(), StepError> {
    super::passes_setups_post::apply_keepout_preset(world, keepout.to_context())
}

fn given_target_machine_class(
    world: &mut BddWorld,
    machine: MachineClass,
) -> Result<(), StepError> {
    super::passes_setups_post::apply_machine_class(world, machine.to_context())
}

fn given_sim_fault_mode(world: &mut BddWorld, fault: SimFaultMode) -> Result<(), StepError> {
    apply_fault_to_active_op(world, fault.to_context())
}
