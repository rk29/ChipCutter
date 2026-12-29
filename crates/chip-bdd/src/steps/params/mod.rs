//! Closed-set [`StepParam`] domain enums for parameterized BDD step templates
//! (`equivalence-class value discipline` & `the reusable step-library rule`).
//!
//! Every enum implements [`StepParam`] explicitly with a finite, verified `VARIANTS` table so both
//! `StepRegistry::validate_templates()` and static tooling (`scripts/update_progression.py`) can
//! extract and validate every token deterministically.

mod cad_cam_post;
mod cam_p48;
mod cli_mcp_p45;
mod contextual;
mod gui_bridge_viewport_p45;
mod gui_mcp;
mod gui_p48_m5;
mod p47_params;
mod p49_params;
mod p50_params;
mod p52_params;
mod p53_params;
mod p54_params;
mod p55_params;
mod p56_params;
mod p57_params;
mod p58_params;
mod p60_params;
mod remediation_r1_p45;
mod remediation_r2_p45;
mod remediation_r3_p45;
mod remediation_r4_p45;
mod setups_sim;

use crate::registry::StepRegistry;

pub use cad_cam_post::*;
pub use cam_p48::*;
pub use cli_mcp_p45::*;
pub use contextual::*;
pub use gui_bridge_viewport_p45::*;
pub use gui_mcp::*;
pub use gui_p48_m5::*;
pub use p47_params::*;
pub use p49_params::*;
pub use p50_params::*;
pub use p52_params::*;
pub use p53_params::*;
pub use p54_params::*;
pub use p55_params::*;
pub use p56_params::*;
pub use p57_params::*;
pub use p58_params::*;
pub use p60_params::*;
pub use remediation_r1_p45::*;
pub use remediation_r2_p45::*;
pub use remediation_r3_p45::*;
pub use remediation_r4_p45::*;
pub use setups_sim::*;

/// Registers every closed-set [`StepParam`] domain enum on `reg`.
pub fn register_all(reg: &mut StepRegistry) {
    gui_mcp::register(reg);
    gui_p48_m5::register(reg);
    gui_bridge_viewport_p45::register(reg);
    remediation_r3_p45::register(reg);
    remediation_r4_p45::register(reg);
    cli_mcp_p45::register(reg);
    remediation_r1_p45::register(reg);
    remediation_r2_p45::register(reg);
    setups_sim::register(reg);
    cad_cam_post::register(reg);
    cam_p48::register(reg);
    contextual::register(reg);
    p47_params::register(reg);
    p49_params::register(reg);
    p50_params::register(reg);
    p52_params::register(reg);
    p53_params::register(reg);
    p54_params::register(reg);
    p55_params::register(reg);
    p56_params::register(reg);
    p57_params::register(reg);
    p58_params::register(reg);
    p60_params::register(reg);
}
