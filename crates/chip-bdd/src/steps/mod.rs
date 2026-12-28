//! Shared composable BDD step library organized by ChipCutter domain (per the behavior testing
//! rules).

pub mod cad;
pub mod cam;
pub mod cam_2d;
pub mod cam_3d;
pub mod cam_boundaries;
pub mod cam_rotary;
pub mod cli_full_parity;
pub mod cli_human_errors_p45;
pub mod cli_remediation_r2_p45;
pub(crate) mod common;
pub mod contextual;
pub mod fixture_plate;
pub mod global_tools_derived_presets;
pub mod gui;
pub mod keepout_reach;
pub mod materials;
pub mod mcp_automation;
pub mod mcp_full_surface;
pub mod mcp_http_sessions_p45;
pub mod mcp_remediation_r1_p45;
pub mod orientation_workholding;
pub mod p49_tapered_cutters;
pub mod p50_ssot_parity;
pub mod p52_mesh_features;
pub mod p52_vcarve_arcs;
pub mod p52_vertical_pocket;
pub mod p53_lifecycle_parity;
pub mod p54_layout_clearances;
pub mod p54_quant_stats;
pub mod p54_sketch_tool_cad;
pub mod p54_stock_caliper;
pub mod p54_toolpath_inspector;
pub mod p55_command_parity;
pub mod p56_command_parity;
pub mod p57_command_parity;
pub mod p58_command_parity;
pub mod params;
pub mod post;
pub mod project;
pub mod project_coverage_p45;
pub mod project_dispatch_cache_p45;
pub mod project_p44;
pub mod project_p47_samples;
pub mod setups;
pub mod simulation;
pub mod sketches;
pub mod sketches_hershey_snap_p45;
pub mod sketches_p44;
pub mod sketches_p46;

use crate::registry::StepRegistry;

/// Builds the canonical [`StepRegistry`] binding all ChipCutter behavioral steps.
#[must_use]
pub fn build_default_registry() -> StepRegistry {
    let mut reg = StepRegistry::new();
    crate::vars::register(&mut reg);
    params::register_all(&mut reg);
    contextual::register(&mut reg);
    cad::register(&mut reg);
    sketches::register(&mut reg);
    sketches_p44::register(&mut reg);
    sketches_hershey_snap_p45::register(&mut reg);
    sketches_p46::register(&mut reg);
    setups::register(&mut reg);
    fixture_plate::register(&mut reg);
    cam::register(&mut reg);
    cam_2d::register(&mut reg);
    cam_3d::register(&mut reg);
    cam_boundaries::register(&mut reg);
    cam_rotary::register(&mut reg);
    keepout_reach::register(&mut reg);
    materials::register(&mut reg);
    simulation::register(&mut reg);
    post::register(&mut reg);
    project::register(&mut reg);
    project_coverage_p45::register(&mut reg);
    project_dispatch_cache_p45::register(&mut reg);
    project_p44::register(&mut reg);
    project_p47_samples::register(&mut reg);
    gui::register(&mut reg);
    global_tools_derived_presets::register(&mut reg);
    orientation_workholding::register(&mut reg);
    mcp_automation::register(&mut reg);
    mcp_http_sessions_p45::register(&mut reg);
    mcp_remediation_r1_p45::register(&mut reg);
    cli_full_parity::register(&mut reg);
    cli_human_errors_p45::register(&mut reg);
    cli_remediation_r2_p45::register(&mut reg);
    p49_tapered_cutters::register(&mut reg);
    p50_ssot_parity::register(&mut reg);
    p52_vcarve_arcs::register(&mut reg);
    p52_vertical_pocket::register(&mut reg);
    p52_mesh_features::register(&mut reg);
    p53_lifecycle_parity::register(&mut reg);
    p54_quant_stats::register(&mut reg);
    p54_stock_caliper::register(&mut reg);
    p54_toolpath_inspector::register(&mut reg);
    p54_layout_clearances::register(&mut reg);
    p54_sketch_tool_cad::register(&mut reg);
    p55_command_parity::register(&mut reg);
    p56_command_parity::register(&mut reg);
    p57_command_parity::register(&mut reg);
    p58_command_parity::register(&mut reg);
    reg
}
