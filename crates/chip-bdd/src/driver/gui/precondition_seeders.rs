//! Legitimate `Given` / scene-fixture precondition seeders for headless [`ChipCutterApp`] GUI
//! panel, viewport, and inspector coverage scenarios.
//!
//! All `When`-action mutations in `crates/chip-bdd/src/driver/gui/` MUST drive real `egui`
//! widgets, panels, menus, toolbars, modals, or `ChipCutterApp` UI-interaction methods (enforced
//! by the permanent `zero_gui_driver_when_project_command_shortcuts` honesty guard). Only initial
//! precondition seeding before a `When` UI interaction lives in this isolated module.

use chip_cad::ModelTransform;
use chip_cam::{FixtureBody, Operation, TabPlacementMode};
use chip_gui::app::ChipCutterApp;
use chip_project::{ModelEntry, ProjectCommand};
use chip_tools::{ProjectMaterialSelection, Tool, ToolId};

/// Seeds a setup operation's initial configuration before exercising an inspector/viewport/panel
/// interaction.
pub(crate) fn seed_operation_config(
    app: &mut ChipCutterApp,
    setup_idx: usize,
    op_idx: usize,
    operation: Operation,
) {
    let _ = app.execute_project_command_headless(ProjectCommand::UpdateOperationConfig {
        setup_idx,
        op_idx,
        operation: Box::new(operation),
        undo_label: None,
        embed_tools: Vec::new(),
    });
}

/// Seeds a setup's active post-processor profile before opening the G-code preview or export panel.
pub(crate) fn seed_setup_post_profile(
    app: &mut ChipCutterApp,
    setup_idx: usize,
    post_profile: impl Into<String>,
) {
    let _ = app.execute_project_command_headless(ProjectCommand::SetSetupPostProfile {
        setup_idx,
        post_profile: post_profile.into(),
        post_profile_file: None,
    });
}

/// Seeds an initial workholding fixture in `setup_idx` so viewport/MCP focus actions have a
/// fixture entity to target.
pub(crate) fn seed_fixture(app: &mut ChipCutterApp, setup_idx: usize, fixture: FixtureBody) {
    let _ = app.execute_project_command_headless(ProjectCommand::AddFixture {
        setup_idx,
        fixture: Box::new(fixture),
        register_fixture_model: None,
        undo_label: None,
    });
}

/// Seeds sketch visibility metadata before exercising viewport picking or sketch authoring tools.
pub(crate) fn seed_sketch_visibility(app: &mut ChipCutterApp, sketch_idx: usize, visible: bool) {
    let _ = app.execute_project_command_headless(ProjectCommand::UpdateSketchMetadata {
        sketch_idx,
        name: None,
        visible: Some(visible),
        cut_depth_default: None,
        anchor: None,
        undo_label: None,
        undo_coalesce_key: None,
    });
}

/// Seeds manual holding-tab placement mode on an operation before clicking tab anchors in the 3D
/// viewport.
pub(crate) fn seed_manual_holding_tabs_mode(
    app: &mut ChipCutterApp,
    setup_idx: usize,
    op_idx: usize,
) {
    let _ = app.execute_project_command_headless(ProjectCommand::SetOperationHoldingTabs {
        setup_idx,
        op_idx,
        enabled: Some(true),
        placement: Some(TabPlacementMode::Manual),
        manual_anchors: None,
        undo_label: None,
    });
}

/// Seeds a cutter into the active project's tool library so specialty inspector cards and viewport
/// cutter previews have a matching tool available.
pub(crate) fn seed_project_tool(app: &mut ChipCutterApp, tool: Tool) {
    let _ = app.execute_project_command_headless(ProjectCommand::AddProjectTool {
        tool: Box::new(tool),
        undo_label: None,
    });
}

/// Removes an existing project tool during fixture-tool swapping for offscreen cutter rendering
/// sweeps.
pub(crate) fn seed_remove_project_tool(app: &mut ChipCutterApp, tool_id: ToolId) {
    let _ = app.execute_project_command_headless(ProjectCommand::RemoveProjectTool {
        tool_id,
        force: true,
    });
}

/// Seeds a non-identity model transform on `model_idx` so the CamBrowser `Xf` badge renders.
pub(crate) fn seed_model_transform(
    app: &mut ChipCutterApp,
    model_idx: usize,
    transform: ModelTransform,
) {
    let _ = app.execute_project_command_headless(ProjectCommand::TransformModel {
        model_idx,
        transform,
        undo_label: None,
    });
}

/// Seeds an auxiliary model entry (e.g., fixture-role model) so CamBrowser model badges render.
pub(crate) fn seed_model_entry(
    app: &mut ChipCutterApp,
    entry: ModelEntry,
    explicit_id: Option<String>,
) {
    let _ = app.execute_project_command_headless(ProjectCommand::AddModel {
        entry,
        explicit_id,
        insert_at: None,
        upsert: true,
        record_undo: true,
        undo_label: None,
    });
}

/// Seeds a custom workpiece material selection before rendering the Project Properties inspector.
pub(crate) fn seed_workpiece_material(
    app: &mut ChipCutterApp,
    workpiece_material: ProjectMaterialSelection,
) {
    let _ = app.execute_project_command_headless(ProjectCommand::UpdateProjectProperties {
        name: None,
        display_units: None,
        workpiece_material: Some(workpiece_material),
        machine_id: None,
        machine_file: None,
        machine_definition: None,
        sync_setups: false,
        apply_matching_presets: false,
        undo_label: None,
        undo_coalesce_key: None,
    });
}
