//! Composable contextual BDD `Given` step templates driven by [`crate::context::WorldCursor`]
//! and [`crate::context::ModelFeatures`] (contextual composition, per the behavior testing rules).
//!
//! Zero `unsafe`, zero `.unwrap()`, zero `.expect()` across all step implementations.

mod boundaries_and_passes;
mod fixtures_and_faults;
mod passes_2d;
mod passes_3d;
mod passes_pocket2d;
mod passes_reach;
mod passes_rotary;
mod passes_setups_post;
pub(crate) mod setup_and_ops;

use crate::registry::StepRegistry;

/// Registers all reusable contextual `Given` step templates on `reg`.
pub fn register(reg: &mut StepRegistry) {
    setup_and_ops::register(reg);
    boundaries_and_passes::register(reg);
    fixtures_and_faults::register(reg);
}
