//! Step bindings and pure read-only verifiers for command-line completeness, automation fixture
//! & carryover parity, canonical report DTO & advisor parity, desktop safety gates, and machine
//! setup library commands / load-time drift re-sync.

pub mod cli_completeness;
pub mod dto_advisor_gui;
pub mod machine_library_resync;
pub mod mcp_parity;

use crate::{
    driver::surface_command_parity_types::{
        CliCompletenessRequest, DesktopSafetyDriftRequest, McpParityRequest,
        SurfaceCommandParityOutcome, SurfaceCommandParityRequest,
    },
    registry::{StepError, StepRegistry},
    world::BddWorld,
};

/// Registers all command-completeness, DTO/advisor parity, desktop safety gate, and machine
/// setup library / drift re-sync BDD steps.
pub fn register(reg: &mut StepRegistry) {
    cli_completeness::register(reg);
    mcp_parity::register(reg);
    dto_advisor_gui::register(reg);
    machine_library_resync::register(reg);
}

fn record_outcome(world: &mut BddWorld, out: SurfaceCommandParityOutcome) {
    let st = &mut world.surface_command_parity;
    match out {
        SurfaceCommandParityOutcome::CliCompleteness(obs) => st.cli_obs = Some(*obs),
        SurfaceCommandParityOutcome::McpParity(obs) => st.mcp_obs = Some(obs),
        SurfaceCommandParityOutcome::AdvisorFixScope(obs) => st.advisor_obs = Some(obs),
        SurfaceCommandParityOutcome::CanonicalDto(obs) => st.dto_obs = Some(obs),
        SurfaceCommandParityOutcome::DesktopSafetyGate(obs) => st.gui_gate_obs = Some(obs),
        SurfaceCommandParityOutcome::MachineLibrary(obs) => st.lib_obs = Some(obs),
    }
}

pub(super) fn dispatch_p60(
    world: &mut BddWorld,
    req: SurfaceCommandParityRequest,
) -> Result<(), StepError> {
    let out = world.dispatch_surface_command_parity(req)?;
    record_outcome(world, out);
    Ok(())
}

pub(super) fn dispatch_cli_completeness(
    world: &mut BddWorld,
    req: CliCompletenessRequest,
) -> Result<(), StepError> {
    let obs = world.dispatch_cli_completeness(req)?;
    world.surface_command_parity.cli_obs = Some(obs);
    Ok(())
}

pub(super) fn dispatch_mcp_parity(
    world: &mut BddWorld,
    req: McpParityRequest,
) -> Result<(), StepError> {
    let obs = world.dispatch_mcp_parity(req)?;
    world.surface_command_parity.mcp_obs = Some(obs);
    Ok(())
}

pub(super) fn dispatch_desktop_safety_drift(
    world: &mut BddWorld,
    req: DesktopSafetyDriftRequest,
) -> Result<(), StepError> {
    let out = world.dispatch_desktop_safety_drift(req)?;
    record_outcome(world, out);
    Ok(())
}
