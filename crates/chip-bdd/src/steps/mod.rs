//! Shared composable BDD step library organized by ChipCutter domain (per the behavior testing
//! rules).

#[macro_use]
pub(crate) mod common;
pub mod cad;
pub mod cam;
pub mod cam_2d;
pub mod cam_3d;
pub mod cam_boundaries;
pub mod cam_config_command_parity;
pub mod cam_rotary;
pub mod cli_command_coverage;
pub mod cli_full_parity;
pub mod cli_human_errors;
pub mod cli_reports_and_options;
pub mod contextual;
pub mod cross_surface_parity;
pub mod fixture_plate;
pub mod global_tools_derived_presets;
pub mod gui;
pub mod keepout_reach;
pub mod materials;
pub mod mcp_authoring_and_resources;
pub mod mcp_automation;
pub mod mcp_edge_coverage;
pub mod mcp_full_surface;
pub mod mcp_http_sessions;
pub mod measurement_layout_clearances;
pub mod measurement_quant_stats;
pub mod measurement_sketch_tool_cad;
pub mod measurement_stock_caliper;
pub mod measurement_toolpath_inspector;
pub mod mesh_feature_recognition;
pub mod models_persistence_command_parity;
pub mod orientation_workholding;
pub mod params;
pub mod post;
pub mod project;
pub mod project_bundles_and_imports;
pub mod project_coverage;
pub mod project_dispatch_cache;
pub mod project_sample_extensions;
pub mod project_showcase_samples;
pub mod project_tools_sketch_command_parity;
pub mod setup_op_lifecycle_parity;
pub mod setups;
pub mod simulation;
pub mod sketches;
pub mod sketches_group_transforms;
pub mod sketches_hershey_snap;
pub mod sketches_vector_and_fonts;
pub mod surface_command_parity;
pub mod tapered_cutters;
pub mod vcarve_arcs;
pub mod vertical_face_pocket;
pub mod workholding_placement_command_parity;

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
    sketches_vector_and_fonts::register(&mut reg);
    sketches_hershey_snap::register(&mut reg);
    sketches_group_transforms::register(&mut reg);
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
    project_coverage::register(&mut reg);
    project_dispatch_cache::register(&mut reg);
    project_bundles_and_imports::register(&mut reg);
    project_sample_extensions::register(&mut reg);
    project_showcase_samples::register(&mut reg);
    gui::register(&mut reg);
    global_tools_derived_presets::register(&mut reg);
    orientation_workholding::register(&mut reg);
    mcp_automation::register(&mut reg);
    mcp_authoring_and_resources::register(&mut reg);
    mcp_http_sessions::register(&mut reg);
    mcp_edge_coverage::register(&mut reg);
    cli_full_parity::register(&mut reg);
    cli_human_errors::register(&mut reg);
    cli_reports_and_options::register(&mut reg);
    cli_command_coverage::register(&mut reg);
    tapered_cutters::register(&mut reg);
    cross_surface_parity::register(&mut reg);
    vcarve_arcs::register(&mut reg);
    vertical_face_pocket::register(&mut reg);
    mesh_feature_recognition::register(&mut reg);
    setup_op_lifecycle_parity::register(&mut reg);
    measurement_quant_stats::register(&mut reg);
    measurement_stock_caliper::register(&mut reg);
    measurement_toolpath_inspector::register(&mut reg);
    measurement_layout_clearances::register(&mut reg);
    measurement_sketch_tool_cad::register(&mut reg);
    cam_config_command_parity::register(&mut reg);
    workholding_placement_command_parity::register(&mut reg);
    project_tools_sketch_command_parity::register(&mut reg);
    models_persistence_command_parity::register(&mut reg);
    surface_command_parity::register(&mut reg);
    reg
}
