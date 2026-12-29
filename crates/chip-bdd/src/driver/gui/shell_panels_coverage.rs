//! Wave 2.5 Remediation `p45-r4` GUI driver implementation (`GuiDriver` & `InProcessDriver`).
//!
//! Drives real rendered `egui` frames, synthetic pointer/keyboard inputs, async background
//! loaders, live loopback HTTP MCP controls, and offscreen `wgpu` viewport rendering across:
//! - `shell_picking`: top menus, commands, dock panes, async loaders, 3D viewport picking,
//!   extended MCP bridge controls, Welcome & Sample Gallery modals.
//! - `wizards_sketch`: interactive Dowel Flip, Soft Jaw, and Fixture Plate wizards, 2D Sketch
//!   Inspector across all 7 primitive & typography editors, and Vector/Mesh import modals.
//! - `settings_sim_vp`: Application Settings (5 sections), Machine Manager CRUD, G-Code Preview &
//!   Safety Gates, Simulation Timeline controls & heatmaps, and extended offscreen viewport modes.

mod extra_panels;
mod settings_sim_vp;
mod shell_picking;
mod toolbar_panels;
mod viewport_bridge;
mod wizards_sketch;

use chip_gui::app::ChipCutterApp;
use egui::{Rect, Vec2};

use crate::{
    builders::gui_harness::{
        click_primary, collect_texts, find_exotic_glyph_violations, find_text_rect,
        find_text_rect_containing, pump_ui_frame,
    },
    driver::{GuiShellPanelsOutcome, GuiShellPanelsRequest},
    registry::StepError,
};

pub(super) use super::{GuiWorkerPermit, HEADLESS_GUI_TIMEOUT};

pub(crate) const WORKSPACE_SCREEN: Vec2 = egui::vec2(1440.0, 960.0);
pub(crate) const MODAL_SCREEN: Vec2 = egui::vec2(1280.0, 900.0);
pub(crate) const STABILITY_FRAMES: usize = 10;

/// Single entry point invoked by [`super::GuiDriver::gui_shell_panels_execute`] and
/// [`crate::driver::InProcessDriver::gui_shell_panels_execute`].
pub(crate) fn execute(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    req: GuiShellPanelsRequest,
) -> Result<GuiShellPanelsOutcome, StepError> {
    match req {
        GuiShellPanelsRequest::TopMenusAndSetupActions => {
            shell_picking::run_top_menus_and_setup_actions(app, ctx)
        }
        GuiShellPanelsRequest::OperationCommandsAndProperties => {
            shell_picking::run_operation_commands_and_properties(app, ctx)
        }
        GuiShellPanelsRequest::DeleteSelectedOperationForUndo => {
            shell_picking::run_delete_selected_operation_for_undo(app, ctx)
        }
        GuiShellPanelsRequest::DockPanesAndDiagnostics => {
            shell_picking::run_dock_panes_and_diagnostics(app, ctx)
        }
        GuiShellPanelsRequest::BackplotWorkspacePanes => {
            shell_picking::run_backplot_workspace_panes(app, ctx)
        }
        GuiShellPanelsRequest::AsyncValidLoaders => {
            shell_picking::run_async_valid_loaders(app, ctx)
        }
        GuiShellPanelsRequest::AsyncCorruptAsset(kind) => {
            shell_picking::run_async_corrupt_asset(app, ctx, kind)
        }
        GuiShellPanelsRequest::ViewportPickingWcsAndOps => {
            shell_picking::run_viewport_picking_wcs_and_ops(app, ctx)
        }
        GuiShellPanelsRequest::ViewportPickingSketchTabsMeasureGizmo => {
            shell_picking::run_viewport_picking_sketch_tabs_measure_gizmo(app, ctx)
        }
        GuiShellPanelsRequest::ExtendedMcpControlsPositive {
            session_id,
            auth_token,
        } => shell_picking::run_extended_mcp_controls_positive(
            app,
            ctx,
            &session_id,
            auth_token.as_deref(),
        ),
        GuiShellPanelsRequest::ExitGcodeBackplotMode => {
            shell_picking::run_exit_gcode_backplot_mode(app)
        }
        GuiShellPanelsRequest::ExtendedMcpControlsInvalid {
            session_id,
            auth_token,
        } => shell_picking::run_extended_mcp_controls_invalid(
            app,
            ctx,
            &session_id,
            auth_token.as_deref(),
        ),
        GuiShellPanelsRequest::WelcomeAndSampleGallery => {
            shell_picking::run_welcome_and_sample_gallery(app, ctx)
        }
        GuiShellPanelsRequest::WorkholdingWizardApply(kind) => {
            wizards_sketch::run_workholding_wizard_apply(app, ctx, kind)
        }
        GuiShellPanelsRequest::SketchEditorEntitiesAndControls => {
            wizards_sketch::run_sketch_editor_entities_and_controls(app, ctx)
        }
        GuiShellPanelsRequest::SketchEditorQuickPrimitivesAndOps => {
            wizards_sketch::run_sketch_editor_quick_primitives_and_ops(app, ctx)
        }
        GuiShellPanelsRequest::ImportModalPreviewSingle(fmt) => {
            wizards_sketch::run_import_modal_preview_single(app, ctx, fmt)
        }
        GuiShellPanelsRequest::SettingsSectionGroup(group) => {
            settings_sim_vp::run_settings_section_group(app, ctx, group)
        }
        GuiShellPanelsRequest::MachineManagerClone => {
            settings_sim_vp::run_machine_manager_clone(app, ctx)
        }
        GuiShellPanelsRequest::MachineManagerEditAndApply => {
            settings_sim_vp::run_machine_manager_edit_and_apply(app, ctx)
        }
        GuiShellPanelsRequest::MachineManagerDeleteCustom => {
            settings_sim_vp::run_machine_manager_delete_custom(app, ctx)
        }
        GuiShellPanelsRequest::GcodePreviewTabsAndProfile => {
            settings_sim_vp::run_gcode_preview_tabs_and_profile(app, ctx)
        }
        GuiShellPanelsRequest::GcodeExportSafetyGates => {
            settings_sim_vp::run_gcode_export_safety_gates(app, ctx)
        }
        GuiShellPanelsRequest::SimulationJumpEnd => {
            settings_sim_vp::run_simulation_jump_end(app, ctx)
        }
        GuiShellPanelsRequest::SimulationStepForward => {
            settings_sim_vp::run_simulation_step_forward(app, ctx)
        }
        GuiShellPanelsRequest::SimulationStepBackward => {
            settings_sim_vp::run_simulation_step_backward(app, ctx)
        }
        GuiShellPanelsRequest::SimulationNextOpAndTool => {
            settings_sim_vp::run_simulation_next_op_and_tool(app, ctx)
        }
        GuiShellPanelsRequest::SimulationPlay => settings_sim_vp::run_simulation_play(app, ctx),
        GuiShellPanelsRequest::SimulationPause => settings_sim_vp::run_simulation_pause(app, ctx),
        GuiShellPanelsRequest::SimulationScrubDist => {
            settings_sim_vp::run_simulation_scrub_dist(app, ctx)
        }
        GuiShellPanelsRequest::SimulationScrubTime => {
            settings_sim_vp::run_simulation_scrub_time(app, ctx)
        }
        GuiShellPanelsRequest::SimulationCustomizeGougeTolerance => {
            settings_sim_vp::run_simulation_customize_gouge_tolerance(app, ctx)
        }
        GuiShellPanelsRequest::SimulationResetTolerances => {
            settings_sim_vp::run_simulation_reset_tolerances(app, ctx)
        }
        GuiShellPanelsRequest::SimulationInspectMetrologyCards => {
            settings_sim_vp::run_simulation_inspect_metrology_cards(app, ctx)
        }
        GuiShellPanelsRequest::SimHeatmapVisual(mode) => {
            settings_sim_vp::run_sim_heatmap_visual(app, ctx, mode)
        }
        GuiShellPanelsRequest::ViewportExtendedModes => {
            settings_sim_vp::run_viewport_extended_modes(app, ctx)
        }
        GuiShellPanelsRequest::M8ToolbarAndReloadBanner => {
            toolbar_panels::run_m8_toolbar_and_reload_banner(app, ctx)
        }
        GuiShellPanelsRequest::M8BuiltInSampleLoaders => {
            toolbar_panels::run_m8_builtin_sample_loaders(app, ctx)
        }
        GuiShellPanelsRequest::M8ViewportGpuHeightfieldCuttersMeasure => {
            viewport_bridge::run_m8_viewport_gpu_heightfield_cutters_measure(app, ctx)
        }
        GuiShellPanelsRequest::M8ViewportRotarySectorAndGpuCylinder => {
            viewport_bridge::run_m8_viewport_rotary_sector_and_gpu_cylinder(app, ctx)
        }
        GuiShellPanelsRequest::M8SpecialtyInspectorCard(card) => {
            toolbar_panels::run_m8_specialty_inspector_card(app, ctx, card)
        }
        GuiShellPanelsRequest::M8BrowserModelsAndTools => {
            toolbar_panels::run_m8_browser_models_and_tools(app, ctx)
        }
        GuiShellPanelsRequest::M8SettingsMcpAndCustomMaterial => {
            toolbar_panels::run_m8_settings_mcp_and_custom_material(app, ctx)
        }
        GuiShellPanelsRequest::M8PostProfileCloneAndTabs => {
            toolbar_panels::run_m8_post_profile_clone_and_tabs(app, ctx)
        }
        GuiShellPanelsRequest::M8BackplotStockModes => {
            toolbar_panels::run_m8_backplot_stock_modes(app, ctx)
        }
        GuiShellPanelsRequest::M8GcodeSplitPreviewExport => {
            toolbar_panels::run_m8_gcode_split_preview_export(app, ctx)
        }
        GuiShellPanelsRequest::M8BridgeFocusAndJobs => {
            viewport_bridge::run_m8_bridge_focus_and_jobs(app, ctx)
        }
        GuiShellPanelsRequest::M8PickingOrientationApply => {
            extra_panels::run_m8_picking_orientation_apply(app, ctx)
        }
        GuiShellPanelsRequest::M8CommandPaletteStatusDiagnostics => {
            extra_panels::run_m8_palette_status_diagnostics(app, ctx)
        }
        GuiShellPanelsRequest::M8ModalOptions(opt) => {
            extra_panels::run_m8_modal_options(app, ctx, opt)
        }
    }
}

/// Pumps one frame and returns `(shapes, all_texts, exotic_glyph_violations)`.
pub(crate) fn pump_checked_frame(
    ctx: &egui::Context,
    screen_size: Vec2,
    frame_time: &mut f64,
    events: Vec<egui::Event>,
    ui_fn: impl FnMut(&mut egui::Ui),
) -> (Vec<egui::epaint::ClippedShape>, Vec<String>, Vec<String>) {
    *frame_time += 0.016;
    let shapes = pump_ui_frame(ctx, screen_size, *frame_time, events, ui_fn);
    let mut texts = Vec::new();
    for cs in &shapes {
        collect_texts(&cs.shape, &mut texts);
    }
    let violations = find_exotic_glyph_violations(&texts);
    (shapes, texts, violations)
}

/// Finds a button/label matching `needle` (exact first, then substring) and sends a primary click
/// on its center across a freshly pumped frame. Returns `true` if the target was found and clicked.
pub(crate) fn click_rendered_label(
    ctx: &egui::Context,
    screen_size: Vec2,
    frame_time: &mut f64,
    needle: &str,
    mut render_fn: impl FnMut(&mut egui::Ui),
    violations_out: &mut Vec<String>,
) -> bool {
    let (shapes, _, v1) =
        pump_checked_frame(ctx, screen_size, frame_time, Vec::new(), &mut render_fn);
    violations_out.extend(v1);
    let rect: Option<Rect> =
        find_text_rect(&shapes, needle).or_else(|| find_text_rect_containing(&shapes, needle));
    let Some(r) = rect else {
        return false;
    };
    let (_, _, v2) = pump_checked_frame(
        ctx,
        screen_size,
        frame_time,
        click_primary(r.center()),
        &mut render_fn,
    );
    violations_out.extend(v2);
    let (_, _, v3) = pump_checked_frame(ctx, screen_size, frame_time, Vec::new(), &mut render_fn);
    violations_out.extend(v3);
    true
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
