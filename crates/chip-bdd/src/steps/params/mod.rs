//! Closed-set [`StepParam`] domain enums for parameterized BDD step templates
//! (`Rule 1` & `Rule 4`).
//!
//! Every enum implements [`StepParam`] explicitly with a finite, verified `VARIANTS` table so both
//! `StepRegistry::validate_templates()` and static tooling (`scripts/update_progression.py`) can
//! extract and validate every token deterministically.

mod cad_cam_post;
mod contextual;
mod gui_mcp;
mod setups_sim;

use crate::registry::StepRegistry;

pub use cad_cam_post::*;
pub use contextual::*;
pub use gui_mcp::*;
pub use setups_sim::*;

/// Registers every closed-set [`StepParam`] domain enum on `reg`.
pub fn register_all(reg: &mut StepRegistry) {
    gui_mcp::register(reg);
    setups_sim::register(reg);
    cad_cam_post::register(reg);
    contextual::register(reg);
}
