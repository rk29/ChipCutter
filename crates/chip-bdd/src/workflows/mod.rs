//! Driver-agnostic multi-step BDD workflows composing atomic [`crate::driver::BddDriver`]
//! primitives and [`crate::builders`] ONCE across `InProcessDriver`, `CliDriver`, and `GuiDriver`.

pub(crate) mod cam_config;
pub(crate) mod mcp_automation;
pub(crate) mod mcp_bridge;
pub(crate) mod models_persistence;
pub(crate) mod orientation_workholding;
pub(crate) mod profile_guards;
pub(crate) mod project_tools_sketches;
pub(crate) mod surface_coverage;
pub(crate) mod tools_and_presets;
pub(crate) mod workholding_placement;
