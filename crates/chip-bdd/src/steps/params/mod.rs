//! Closed-set [`StepParam`] domain enums for parameterized BDD step templates
//! (`equivalence-class value discipline` & `the reusable step-library rule`).
//!
//! Every enum implements [`StepParam`] explicitly with a finite, verified `VARIANTS` table so both
//! `StepRegistry::validate_templates()` and static tooling (`scripts/update_progression.py`) can
//! extract and validate every token deterministically.

mod cad_cam_post;
mod cam_strategies_and_cutters;
mod cli_mcp_surface;
mod command_parity_and_faults;
mod contextual;
mod gui_mcp;
mod gui_workspace_panels;
mod nesting_parity_and_queries;
mod setups_sim;
mod workholding_catalog;

use crate::registry::StepRegistry;

pub use cad_cam_post::*;
pub use cam_strategies_and_cutters::*;
pub use cli_mcp_surface::*;
pub use command_parity_and_faults::*;
pub use contextual::*;
pub use gui_mcp::*;
pub use gui_workspace_panels::*;
pub use nesting_parity_and_queries::*;
pub use setups_sim::*;
pub use workholding_catalog::*;

/// Registers every closed-set [`StepParam`] domain enum on `reg`.
pub fn register_all(reg: &mut StepRegistry) {
    cad_cam_post::register(reg);
    cam_strategies_and_cutters::register(reg);
    cli_mcp_surface::register(reg);
    command_parity_and_faults::register(reg);
    contextual::register(reg);
    gui_mcp::register(reg);
    gui_workspace_panels::register(reg);
    nesting_parity_and_queries::register(reg);
    setups_sim::register(reg);
    workholding_catalog::register(reg);
}
