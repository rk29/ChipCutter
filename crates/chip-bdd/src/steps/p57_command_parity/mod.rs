//! Project Properties, Material Presets, Machine Swap (`D7`), Embedded Project Tool Library
//! (`D7`), and 2D Sketch Authoring / Typography / Vector Import / Transform (`D6`) 4-Driver
//! Command Parity BDD Steps.

pub mod project_properties;
pub mod sketches;
pub mod tool_library;

use crate::registry::StepRegistry;

/// Registers all Project/Tool and 2D Sketch command parity steps.
pub fn register(reg: &mut StepRegistry) {
    project_properties::register(reg);
    tool_library::register(reg);
    sketches::register(reg);
}
