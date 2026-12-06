//! BDD steps for GUI controls/menus, session guards & viewport measurement, imperial STEP &
//! planar face measurement, workpiece material preset matching, tilted CAD WCS alignment &
//! pure-2D fixed-box stock stability, and helical thread-milling post-processing.

mod browser_controls;
mod browser_harness;
mod cad_units_measure;
mod material_presets;
mod session_and_viewport;
mod state;
#[cfg(test)]
mod tests;
mod thread_mill_post;
mod wcs_and_pure2d;

use crate::registry::StepRegistry;

pub use state::GuiDomainMigState;

/// Registers all migrated GUI, CAD, Material, WCS, and Thread-Post steps on `reg`.
pub fn register(reg: &mut StepRegistry) {
    browser_controls::register(reg);
    session_and_viewport::register(reg);
    cad_units_measure::register(reg);
    material_presets::register(reg);
    wcs_and_pure2d::register(reg);
    thread_mill_post::register(reg);
}
