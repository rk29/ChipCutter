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

mod m8_extra_panels;
mod m8_panels;
mod m8_viewport_bridge;
mod settings_sim_vp;
mod shell_picking;
mod wizards_sketch;

use chip_gui::app::ChipCutterApp;
use egui::{Rect, Vec2};

use crate::{
    builders::gui_harness::{
        click_primary, collect_texts, find_exotic_glyph_violations, find_text_rect,
        find_text_rect_containing, pump_ui_frame,
    },
    driver::{GuiR4Outcome, GuiR4Request},
    registry::StepError,
};

pub(super) use super::{GuiWorkerPermit, HEADLESS_GUI_TIMEOUT};

pub(crate) const WORKSPACE_SCREEN: Vec2 = egui::vec2(1440.0, 960.0);
pub(crate) const MODAL_SCREEN: Vec2 = egui::vec2(1280.0, 900.0);
pub(crate) const STABILITY_FRAMES: usize = 10;

/// Single entry point invoked by [`super::GuiDriver::gui_r4_execute`] and
/// [`crate::driver::InProcessDriver::gui_r4_execute`].
pub(crate) fn execute(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    req: GuiR4Request,
) -> Result<GuiR4Outcome, StepError> {
    match req {
        GuiR4Request::TopMenusAndSetupActions => {
            shell_picking::run_top_menus_and_setup_actions(app, ctx)
        }
        GuiR4Request::OperationCommandsAndProperties => {
            shell_picking::run_operation_commands_and_properties(app, ctx)
        }
        GuiR4Request::DeleteSelectedOperationForUndo => {
            shell_picking::run_delete_selected_operation_for_undo(app, ctx)
        }
        GuiR4Request::DockPanesAndDiagnostics => {
            shell_picking::run_dock_panes_and_diagnostics(app, ctx)
        }
        GuiR4Request::BackplotWorkspacePanes => {
            shell_picking::run_backplot_workspace_panes(app, ctx)
        }
        GuiR4Request::AsyncValidLoaders => shell_picking::run_async_valid_loaders(app, ctx),
        GuiR4Request::AsyncCorruptAsset(kind) => {
            shell_picking::run_async_corrupt_asset(app, ctx, kind)
        }
        GuiR4Request::ViewportPickingWcsAndOps => {
            shell_picking::run_viewport_picking_wcs_and_ops(app, ctx)
        }
        GuiR4Request::ViewportPickingSketchTabsMeasureGizmo => {
            shell_picking::run_viewport_picking_sketch_tabs_measure_gizmo(app, ctx)
        }
        GuiR4Request::ExtendedMcpControlsPositive {
            session_id,
            auth_token,
        } => shell_picking::run_extended_mcp_controls_positive(
            app,
            ctx,
            &session_id,
            auth_token.as_deref(),
        ),
        GuiR4Request::ExitGcodeBackplotMode => shell_picking::run_exit_gcode_backplot_mode(app),
        GuiR4Request::ExtendedMcpControlsInvalid {
            session_id,
            auth_token,
        } => shell_picking::run_extended_mcp_controls_invalid(
            app,
            ctx,
            &session_id,
            auth_token.as_deref(),
        ),
        GuiR4Request::WelcomeAndSampleGallery => {
            shell_picking::run_welcome_and_sample_gallery(app, ctx)
        }
        GuiR4Request::WorkholdingWizardApply(kind) => {
            wizards_sketch::run_workholding_wizard_apply(app, ctx, kind)
        }
        GuiR4Request::SketchEditorEntitiesAndControls => {
            wizards_sketch::run_sketch_editor_entities_and_controls(app, ctx)
        }
        GuiR4Request::SketchEditorQuickPrimitivesAndOps => {
            wizards_sketch::run_sketch_editor_quick_primitives_and_ops(app, ctx)
        }
        GuiR4Request::ImportModalPreviewSingle(fmt) => {
            wizards_sketch::run_import_modal_preview_single(app, ctx, fmt)
        }
        GuiR4Request::SettingsSectionGroup(group) => {
            settings_sim_vp::run_settings_section_group(app, ctx, group)
        }
        GuiR4Request::MachineManagerClone => settings_sim_vp::run_machine_manager_clone(app, ctx),
        GuiR4Request::MachineManagerEditAndApply => {
            settings_sim_vp::run_machine_manager_edit_and_apply(app, ctx)
        }
        GuiR4Request::MachineManagerDeleteCustom => {
            settings_sim_vp::run_machine_manager_delete_custom(app, ctx)
        }
        GuiR4Request::GcodePreviewTabsAndProfile => {
            settings_sim_vp::run_gcode_preview_tabs_and_profile(app, ctx)
        }
        GuiR4Request::GcodeExportSafetyGates => {
            settings_sim_vp::run_gcode_export_safety_gates(app, ctx)
        }
        GuiR4Request::SimulationJumpEnd => settings_sim_vp::run_simulation_jump_end(app, ctx),
        GuiR4Request::SimulationStepForward => {
            settings_sim_vp::run_simulation_step_forward(app, ctx)
        }
        GuiR4Request::SimulationStepBackward => {
            settings_sim_vp::run_simulation_step_backward(app, ctx)
        }
        GuiR4Request::SimulationNextOpAndTool => {
            settings_sim_vp::run_simulation_next_op_and_tool(app, ctx)
        }
        GuiR4Request::SimulationPlay => settings_sim_vp::run_simulation_play(app, ctx),
        GuiR4Request::SimulationPause => settings_sim_vp::run_simulation_pause(app, ctx),
        GuiR4Request::SimulationScrubDist => settings_sim_vp::run_simulation_scrub_dist(app, ctx),
        GuiR4Request::SimulationScrubTime => settings_sim_vp::run_simulation_scrub_time(app, ctx),
        GuiR4Request::SimulationCustomizeGougeTolerance => {
            settings_sim_vp::run_simulation_customize_gouge_tolerance(app, ctx)
        }
        GuiR4Request::SimulationResetTolerances => {
            settings_sim_vp::run_simulation_reset_tolerances(app, ctx)
        }
        GuiR4Request::SimulationInspectMetrologyCards => {
            settings_sim_vp::run_simulation_inspect_metrology_cards(app, ctx)
        }
        GuiR4Request::SimHeatmapVisual(mode) => {
            settings_sim_vp::run_sim_heatmap_visual(app, ctx, mode)
        }
        GuiR4Request::ViewportExtendedModes => {
            settings_sim_vp::run_viewport_extended_modes(app, ctx)
        }
        GuiR4Request::M8ToolbarAndReloadBanner => {
            m8_panels::run_m8_toolbar_and_reload_banner(app, ctx)
        }
        GuiR4Request::M8BuiltInSampleLoaders => m8_panels::run_m8_builtin_sample_loaders(app, ctx),
        GuiR4Request::M8ViewportGpuHeightfieldCuttersMeasure => {
            m8_viewport_bridge::run_m8_viewport_gpu_heightfield_cutters_measure(app, ctx)
        }
        GuiR4Request::M8ViewportRotarySectorAndGpuCylinder => {
            m8_viewport_bridge::run_m8_viewport_rotary_sector_and_gpu_cylinder(app, ctx)
        }
        GuiR4Request::M8SpecialtyInspectorCard(card) => {
            m8_panels::run_m8_specialty_inspector_card(app, ctx, card)
        }
        GuiR4Request::M8BrowserModelsAndTools => {
            m8_panels::run_m8_browser_models_and_tools(app, ctx)
        }
        GuiR4Request::M8SettingsMcpAndCustomMaterial => {
            m8_panels::run_m8_settings_mcp_and_custom_material(app, ctx)
        }
        GuiR4Request::M8PostProfileCloneAndTabs => {
            m8_panels::run_m8_post_profile_clone_and_tabs(app, ctx)
        }
        GuiR4Request::M8BackplotStockModes => m8_panels::run_m8_backplot_stock_modes(app, ctx),
        GuiR4Request::M8GcodeSplitPreviewExport => {
            m8_panels::run_m8_gcode_split_preview_export(app, ctx)
        }
        GuiR4Request::M8BridgeFocusAndJobs => {
            m8_viewport_bridge::run_m8_bridge_focus_and_jobs(app, ctx)
        }
        GuiR4Request::M8PickingOrientationApply => {
            m8_extra_panels::run_m8_picking_orientation_apply(app, ctx)
        }
        GuiR4Request::M8CommandPaletteStatusDiagnostics => {
            m8_extra_panels::run_m8_palette_status_diagnostics(app, ctx)
        }
        GuiR4Request::M8ModalOptions(opt) => m8_extra_panels::run_m8_modal_options(app, ctx, opt),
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
