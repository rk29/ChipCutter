//! Wave 2.5 Remediation `p45-r4` GUI driver implementation (`GuiDriver` & `InProcessDriver`).
//!
//! Drives real rendered `egui` frames, synthetic pointer/keyboard inputs, async background
//! loaders, live loopback HTTP MCP controls, and offscreen `wgpu` viewport rendering across
//! `shell_picking`, `wizards_sketch`, `settings_sim_vp`, `toolbar_panels`, `viewport_bridge`,
//! and `extra_panels`.

mod extra_panels;
mod settings_sim_vp;
mod shell_picking;
mod toolbar_panels;
pub(crate) mod viewport_bridge;
mod wizards_sketch;

use chip_gui::app::ChipCutterApp;

use crate::{
    driver::{GuiShellPanelsOutcome, GuiShellPanelsRequest as R},
    registry::StepError,
};

pub(super) use super::ui_driver::{
    MODAL_SCREEN, STABILITY_FRAMES, WORKSPACE_SCREEN, check_modal_stability, click_modal_label,
    click_pane_label, click_rendered_label, pump_checked_frame, pump_modals_checked,
    pump_pane_checked,
};
pub(super) use super::{GuiWorkerPermit, HEADLESS_GUI_TIMEOUT};

/// Single entry point invoked by [`super::GuiDriver::gui_shell_panels_execute`] and
/// [`crate::driver::InProcessDriver::gui_shell_panels_execute`].
pub(crate) fn execute(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    req: R,
) -> Result<GuiShellPanelsOutcome, StepError> {
    macro_rules! dispatch {
        ($($pat:pat => $body:expr),* $(,)?) => { match req { $($pat => $body,)* } };
    }
    dispatch! {
        R::TopMenusAndSetupActions => shell_picking::run_top_menus_and_setup_actions(app, ctx),
        R::OperationCommandsAndProperties => shell_picking::run_operation_commands_and_properties(app, ctx),
        R::DeleteSelectedOperationForUndo => shell_picking::run_delete_selected_operation_for_undo(app, ctx),
        R::DockPanesAndDiagnostics => shell_picking::run_dock_panes_and_diagnostics(app, ctx),
        R::BackplotWorkspacePanes => shell_picking::run_backplot_workspace_panes(app, ctx),
        R::AsyncValidLoaders => shell_picking::run_async_valid_loaders(app, ctx),
        R::AsyncCorruptAsset(kind) => shell_picking::run_async_corrupt_asset(app, ctx, kind),
        R::ViewportPickingWcsAndOps => shell_picking::run_viewport_picking_wcs_and_ops(app, ctx),
        R::ViewportPickingSketchTabsMeasureGizmo => shell_picking::run_viewport_picking_sketch_tabs_measure_gizmo(app, ctx),
        R::ExtendedMcpControlsPositive { session_id, auth_token } => shell_picking::run_extended_mcp_controls_positive(app, ctx, &session_id, auth_token.as_deref()),
        R::ExitGcodeBackplotMode => shell_picking::run_exit_gcode_backplot_mode(app),
        R::ExtendedMcpControlsInvalid { session_id, auth_token } => shell_picking::run_extended_mcp_controls_invalid(app, ctx, &session_id, auth_token.as_deref()),
        R::WelcomeAndSampleGallery => shell_picking::run_welcome_and_sample_gallery(app, ctx),
        R::WorkholdingWizardApply(kind) => wizards_sketch::run_workholding_wizard_apply(app, ctx, kind),
        R::SketchEditorEntitiesAndControls => wizards_sketch::run_sketch_editor_entities_and_controls(app, ctx),
        R::SketchEditorQuickPrimitivesAndOps => wizards_sketch::run_sketch_editor_quick_primitives_and_ops(app, ctx),
        R::ImportModalPreviewSingle(fmt) => wizards_sketch::run_import_modal_preview_single(app, ctx, fmt),
        R::SettingsSectionGroup(group) => settings_sim_vp::run_settings_section_group(app, ctx, group),
        R::MachineManagerClone => settings_sim_vp::run_machine_manager_clone(app, ctx),
        R::MachineManagerEditAndApply => settings_sim_vp::run_machine_manager_edit_and_apply(app, ctx),
        R::MachineManagerDeleteCustom => settings_sim_vp::run_machine_manager_delete_custom(app, ctx),
        R::GcodePreviewTabsAndProfile => settings_sim_vp::run_gcode_preview_tabs_and_profile(app, ctx),
        R::GcodeExportSafetyGates => settings_sim_vp::run_gcode_export_safety_gates(app, ctx),
        R::SimulationJumpEnd => settings_sim_vp::run_simulation_jump_end(app, ctx),
        R::SimulationStepForward => settings_sim_vp::run_simulation_step_forward(app, ctx),
        R::SimulationStepBackward => settings_sim_vp::run_simulation_step_backward(app, ctx),
        R::SimulationNextOpAndTool => settings_sim_vp::run_simulation_next_op_and_tool(app, ctx),
        R::SimulationPlay => settings_sim_vp::run_simulation_play(app, ctx),
        R::SimulationPause => settings_sim_vp::run_simulation_pause(app, ctx),
        R::SimulationScrubDist => settings_sim_vp::run_simulation_scrub_dist(app, ctx),
        R::SimulationScrubTime => settings_sim_vp::run_simulation_scrub_time(app, ctx),
        R::SimulationCustomizeGougeTolerance => settings_sim_vp::run_simulation_customize_gouge_tolerance(app, ctx),
        R::SimulationResetTolerances => settings_sim_vp::run_simulation_reset_tolerances(app, ctx),
        R::SimulationInspectMetrologyCards => settings_sim_vp::run_simulation_inspect_metrology_cards(app, ctx),
        R::SimHeatmapVisual(mode) => settings_sim_vp::run_sim_heatmap_visual(app, ctx, mode),
        R::ViewportExtendedModes => settings_sim_vp::run_viewport_extended_modes(app, ctx),
        R::M8ToolbarAndReloadBanner => toolbar_panels::run_m8_toolbar_and_reload_banner(app, ctx),
        R::M8BuiltInSampleLoaders => toolbar_panels::run_m8_builtin_sample_loaders(app, ctx),
        R::M8ViewportGpuHeightfieldCuttersMeasure => viewport_bridge::run_m8_viewport_gpu_heightfield_cutters_measure(app, ctx),
        R::M8ViewportRotarySectorAndGpuCylinder => viewport_bridge::run_m8_viewport_rotary_sector_and_gpu_cylinder(app, ctx),
        R::M8SpecialtyInspectorCard(card) => toolbar_panels::run_m8_specialty_inspector_card(app, ctx, card),
        R::M8BrowserModelsAndTools => toolbar_panels::run_m8_browser_models_and_tools(app, ctx),
        R::M8SettingsMcpAndCustomMaterial => toolbar_panels::run_m8_settings_mcp_and_custom_material(app, ctx),
        R::M8PostProfileCloneAndTabs => toolbar_panels::run_m8_post_profile_clone_and_tabs(app, ctx),
        R::M8BackplotStockModes => toolbar_panels::run_m8_backplot_stock_modes(app, ctx),
        R::M8GcodeSplitPreviewExport => toolbar_panels::run_m8_gcode_split_preview_export(app, ctx),
        R::M8BridgeFocusAndJobs => viewport_bridge::run_m8_bridge_focus_and_jobs(app, ctx),
        R::M8PickingOrientationApply => extra_panels::run_m8_picking_orientation_apply(app, ctx),
        R::M8CommandPaletteStatusDiagnostics => extra_panels::run_m8_palette_status_diagnostics(app, ctx),
        R::M8ModalOptions(opt) => extra_panels::run_m8_modal_options(app, ctx, opt),
    }
}

/// Builds a compact temporary directory scoped to a single BDD action.
pub(crate) fn make_temp_dir(tag: &str) -> Result<std::path::PathBuf, StepError> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!(
        "chipcutter_p45_r4_{tag}_{}_{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir)
        .map_err(|e| StepError::Execution(format!("create temp dir '{}': {e}", dir.display())))?;
    Ok(dir)
}
