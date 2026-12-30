//! Contextual `Given` templates for workholding fixture presets, keep-out regions, machine
//! profile classes, and simulation fault injection.

use crate::{
    builders::world_context::{add_fixture_to_active_setup, apply_fault_to_active_op},
    registry::StepRegistry,
    steps::params::{FixturePreset, KeepoutPreset, MachineClass, SimFaultMode},
};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.given_param(
        "a {fixture:FixturePreset} fixture",
        |world, fixture: FixturePreset| {
            let spec = fixture.to_context();
            if super::passes_setups_post::try_apply_extended_fixture(world, spec)? {
                return Ok(());
            }
            let _idx = add_fixture_to_active_setup(world, spec)?;
            Ok(())
        },
    );
    reg.given_param(
        "a {keepout:KeepoutPreset} keep-out region",
        |world, keepout: KeepoutPreset| {
            super::passes_setups_post::apply_keepout_preset(world, keepout.to_context())
        },
    );
    reg.given_param(
        "a target machine of class {machine:MachineClass}",
        |world, machine: MachineClass| {
            super::passes_setups_post::apply_machine_class(world, machine.to_context())
        },
    );
    reg.given_param(
        "a configured {fault:SimFaultMode} fault",
        |world, fault: SimFaultMode| apply_fault_to_active_op(world, fault.to_context()),
    );
}
