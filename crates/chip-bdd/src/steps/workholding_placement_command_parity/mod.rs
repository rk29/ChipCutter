//! Phase 56 (`p56-m5`) Workholding, Fixture Plate Hardware, Wizards, Part Placements, Patterns,
//! and Sheet Nesting Command Parity BDD steps across all 4 drivers (`InProcess`, `CLI`, `GUI`,
//! `MCP`):
//! - `behavior/setups/workholding_fixture_command_parity.feature` (`D4` Fixtures)
//! - `behavior/setups/fixture_plate_and_wizard_command_parity.feature` (`D4` Plates & Wizards)
//! - `behavior/setups/part_placement_and_nesting_command_parity.feature` (`D5` Placement & Nesting)

pub mod placement_and_nesting;
pub mod plate_and_wizards;
pub mod workholding;

use crate::registry::StepRegistry;

/// Registers all Phase 56 Workholding & Placement command parity step bindings.
pub fn register(reg: &mut StepRegistry) {
    workholding::register(reg);
    plate_and_wizards::register(reg);
    placement_and_nesting::register(reg);
}
