//! Shared composable BDD step library organized by ChipCutter domain (`Rule 4`).

pub mod cad;
pub mod cad_ext;
pub mod cam;
pub mod cam_2d;
pub mod cam_3d;
pub mod cam_bounds_mig;
pub(crate) mod common;
pub mod fixture_plate;
pub mod global_tools_derived_presets;
pub mod gui;
pub mod gui_domain_mig;
pub mod gui_ext;
pub mod phase34_orientation_workholding;
pub mod phase36_mcp_automation;
pub mod post;
pub mod post_ext;
pub mod project;
pub mod rotary_keepout_mig;
pub mod setups;
pub mod setups_ext;
pub mod sim;
pub mod sim_ext;
pub mod sketches;

use crate::registry::StepRegistry;

/// Builds the canonical [`StepRegistry`] binding all ChipCutter behavioral steps.
#[must_use]
pub fn build_default_registry() -> StepRegistry {
    let mut reg = StepRegistry::new();
    cad::register(&mut reg);
    cad_ext::register(&mut reg);
    sketches::register(&mut reg);
    setups::register(&mut reg);
    setups_ext::register(&mut reg);
    fixture_plate::register(&mut reg);
    cam::register(&mut reg);
    cam_2d::register(&mut reg);
    cam_3d::register(&mut reg);
    cam_bounds_mig::register(&mut reg);
    sim::register(&mut reg);
    sim_ext::register(&mut reg);
    post::register(&mut reg);
    post_ext::register(&mut reg);
    project::register(&mut reg);
    gui::register(&mut reg);
    gui_ext::register(&mut reg);
    gui_domain_mig::register(&mut reg);
    global_tools_derived_presets::register(&mut reg);
    phase34_orientation_workholding::register(&mut reg);
    phase36_mcp_automation::register(&mut reg);
    rotary_keepout_mig::register(&mut reg);
    reg
}
