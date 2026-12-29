//! Phase 55 (`p55-m5`) Core CAM Editing Command Parity BDD steps across all 4 drivers
//! (`InProcess`, `CLI`, `GUI`, `MCP`):
//! - `behavior/setups/setup_configuration_command_parity.feature` (`D1`)
//! - `behavior/setups/keepout_region_command_parity.feature` (`D3`)
//! - `behavior/cam/operation_config_and_advisor_command_parity.feature` (`D2`)

pub mod keepout;
pub mod op_config;
pub mod setup_config;

use crate::registry::StepRegistry;

/// Registers all Phase 55 Core CAM Editing Command Parity step bindings.
pub fn register(reg: &mut StepRegistry) {
    setup_config::register(reg);
    keepout::register(reg);
    op_config::register(reg);
}
