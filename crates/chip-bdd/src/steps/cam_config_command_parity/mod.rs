//! Phase 55 (`p55-m5`) Core CAM Editing Command Parity BDD steps across all 4 drivers
//! (`InProcess`, `CLI`, `GUI`, `MCP`):
//! - `behavior/setups/setup_configuration_command_parity.feature` (`D1`)
//! - `behavior/setups/keepout_region_command_parity.feature` (`D3`)
//! - `behavior/cam/operation_config_and_advisor_command_parity.feature` (`D2`)

pub mod keepout;
pub mod op_config;
pub mod setup_config;

use chip_cam::OperationKind;

use crate::{
    registry::{StepError, StepRegistry},
    steps::{
        models_persistence_command_parity::models_and_reload::verify_first_setup_facing_dirty,
        params::{ParityDirtyScope, ParityRollbackDomain},
        project_tools_sketch_command_parity::{
            project_properties::verify_project_props_unchanged,
            sketches::verify_sketches_unchanged, tool_library::verify_vcarve_op_dirty,
        },
        workholding_placement_command_parity::{
            placement_and_nesting::verify_placements_unchanged,
            plate_and_wizards::verify_plate_hardware_unchanged,
            workholding::verify_fixture_list_unchanged,
        },
    },
    world::BddWorld,
};

/// Registers all Phase 55 Core CAM Editing Command Parity step bindings plus shared
/// cross-domain dirty-invalidation and rollback templates.
pub fn register(reg: &mut StepRegistry) {
    setup_config::register(reg);
    keepout::register(reg);
    op_config::register(reg);

    reg.then_param(
        "the {scope:ParityDirtyScope} scope is flagged out of date",
        then_parity_scope_dirty,
    );
    reg.then_param(
        "the {domain:ParityRollbackDomain} state remains unchanged",
        then_parity_rollback_unchanged,
    );
}

fn then_parity_scope_dirty(world: &mut BddWorld, scope: ParityDirtyScope) -> Result<(), StepError> {
    let p = world.require_project()?;
    match scope {
        ParityDirtyScope::RoughingPocket => keepout::verify_op_dirty(
            p,
            world.active_setup_idx,
            world.cam_config_commands.rough_op_idx.unwrap_or(0),
            "roughing pocket",
        ),
        ParityDirtyScope::Facing => {
            if let Some(idx) = world.cam_config_commands.facing_op_idx {
                keepout::verify_op_dirty(p, world.active_setup_idx, idx, "facing")
            } else if p
                .setups
                .first()
                .is_some_and(|s| s.operations.iter().any(|o| o.kind == OperationKind::Facing))
            {
                verify_first_setup_facing_dirty(p)
            } else {
                keepout::verify_op_dirty(p, world.active_setup_idx, 0, "facing")
            }
        }
        ParityDirtyScope::Contour => keepout::verify_op_dirty(
            p,
            world.active_setup_idx,
            world.cam_config_commands.contour_op_idx.unwrap_or(0),
            "contour",
        ),
        ParityDirtyScope::VCarveEngraving => verify_vcarve_op_dirty(p, 0),
        ParityDirtyScope::ActiveSetup => {
            setup_config::verify_setup_ops_dirty(p, world.active_setup_idx, "active")
        }
        ParityDirtyScope::UpstreamSetup => setup_config::verify_setup_ops_dirty(p, 0, "upstream"),
        ParityDirtyScope::DownstreamCarryover => {
            setup_config::verify_setup_ops_dirty(p, 1, "downstream carryover")
        }
    }
}

fn then_parity_rollback_unchanged(
    world: &mut BddWorld,
    domain: ParityRollbackDomain,
) -> Result<(), StepError> {
    match domain {
        ParityRollbackDomain::SetupConfig => setup_config::verify_setup_config_unchanged(
            require_state!(world.cam_config_commands.setup_fault.as_ref()),
        ),
        ParityRollbackDomain::OperationConfig => op_config::verify_op_config_unchanged(
            require_state!(world.cam_config_commands.op_fault.as_ref(), "p55.op_fault"),
        ),
        ParityRollbackDomain::SharedKeepouts => keepout::verify_keepout_list_unchanged(
            require_state!(world.cam_config_commands.keepout_fault.as_ref()),
        ),
        ParityRollbackDomain::SetupFixtures => verify_fixture_list_unchanged(require_state!(
            world
                .workholding_placement_commands
                .last_fixture_fault
                .as_ref()
        )),
        ParityRollbackDomain::FixturePlateHardware => {
            verify_plate_hardware_unchanged(require_state!(
                world
                    .workholding_placement_commands
                    .last_plate_fault
                    .as_ref()
            ))
        }
        ParityRollbackDomain::PartPlacements => verify_placements_unchanged(require_state!(
            world
                .workholding_placement_commands
                .last_placement_fault
                .as_ref()
        )),
        ParityRollbackDomain::ProjectProperties => verify_project_props_unchanged(require_state!(
            world
                .project_tools_sketch_commands
                .last_project_property_fault
                .as_ref()
        )),
        ParityRollbackDomain::SketchLayers => verify_sketches_unchanged(require_state!(
            world
                .project_tools_sketch_commands
                .last_sketch_fault
                .as_ref()
        )),
    }
}
