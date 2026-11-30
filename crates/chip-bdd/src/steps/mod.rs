//! Shared composable BDD step library organized by ChipCutter domain (`Rule 4`).

pub mod cad;
pub mod cam;
pub mod gui;
pub mod post;
pub mod setups;
pub mod sim;

use crate::registry::StepRegistry;

/// Builds the canonical [`StepRegistry`] binding all ChipCutter behavioral steps.
#[must_use]
pub fn build_default_registry() -> StepRegistry {
    let mut reg = StepRegistry::new();
    cad::register(&mut reg);
    setups::register(&mut reg);
    cam::register(&mut reg);
    sim::register(&mut reg);
    post::register(&mut reg);
    gui::register(&mut reg);
    reg
}
