//! Driver-agnostic multi-step BDD workflows composing atomic [`crate::driver::BddDriver`]
//! primitives and [`crate::builders`] ONCE across `InProcessDriver`, `CliDriver`, and `GuiDriver`.

pub(crate) mod mcp_automation;
pub(crate) mod orientation_workholding;
pub(crate) mod profile_guards;
pub(crate) mod tools_and_presets;
