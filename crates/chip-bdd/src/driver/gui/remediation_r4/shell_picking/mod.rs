//! Feature 1 (`app_shell_menus_and_picking.feature`) GUI driver implementations, decomposed into
//! cohesive submodules:
//! - `menus_and_dock`: top menus, operation commands, project properties, dock panes, backplot
//! - `async_loaders`: positive async STEP/project/bundle/mesh loaders and negative error inputs
//! - `viewport_picking`: interactive 3D viewport hover/click picking, tabs, measure, gizmos
//! - `mcp_and_welcome`: live loopback GUI-MCP controls (positive & invalid) and Welcome/Gallery

mod async_loaders;
mod mcp_and_welcome;
mod menus_and_dock;
mod viewport_picking;

pub(super) use async_loaders::{run_async_corrupt_asset, run_async_valid_loaders};
pub(super) use mcp_and_welcome::{
    run_exit_gcode_backplot_mode, run_extended_mcp_controls_invalid,
    run_extended_mcp_controls_positive, run_welcome_and_sample_gallery,
};
pub(super) use menus_and_dock::{
    run_backplot_workspace_panes, run_delete_selected_operation_for_undo,
    run_dock_panes_and_diagnostics, run_operation_commands_and_properties,
    run_top_menus_and_setup_actions,
};
pub(super) use viewport_picking::{
    run_viewport_picking_sketch_tabs_measure_gizmo, run_viewport_picking_wcs_and_ops,
};
