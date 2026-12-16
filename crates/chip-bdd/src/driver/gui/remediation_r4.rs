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

pub(super) use super::HEADLESS_GUI_TIMEOUT;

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
        GuiR4Request::MenusAndCommands => shell_picking::run_menus_and_commands(app, ctx),
        GuiR4Request::DockPanesAndDiagnostics => {
            shell_picking::run_dock_panes_and_diagnostics(app, ctx)
        }
        GuiR4Request::AsyncLoaderAndErrors => shell_picking::run_async_loader_and_errors(app, ctx),
        GuiR4Request::ViewportPickingAndGizmos => {
            shell_picking::run_viewport_picking_and_gizmos(app, ctx)
        }
        GuiR4Request::ExtendedMcpControls {
            session_id,
            auth_token,
        } => shell_picking::run_extended_mcp_controls(app, ctx, &session_id, auth_token.as_deref()),
        GuiR4Request::WelcomeAndSampleGallery => {
            shell_picking::run_welcome_and_sample_gallery(app, ctx)
        }
        GuiR4Request::WorkholdingWizard(kind) => {
            wizards_sketch::run_workholding_wizard(app, ctx, kind)
        }
        GuiR4Request::SketchEditorAllEntities => {
            wizards_sketch::run_sketch_editor_all_entities(app, ctx)
        }
        GuiR4Request::ImportModalsPreview => wizards_sketch::run_import_modals_preview(app, ctx),
        GuiR4Request::SettingsAllSections => settings_sim_vp::run_settings_all_sections(app, ctx),
        GuiR4Request::MachineManagerCrud => settings_sim_vp::run_machine_manager_crud(app, ctx),
        GuiR4Request::GcodePreviewAndSafetyGates => {
            settings_sim_vp::run_gcode_preview_and_safety_gates(app, ctx)
        }
        GuiR4Request::SimulationUiControls => settings_sim_vp::run_simulation_ui_controls(app, ctx),
        GuiR4Request::SimHeatmapVisual(mode) => {
            settings_sim_vp::run_sim_heatmap_visual(app, ctx, mode)
        }
        GuiR4Request::ViewportExtendedModes => {
            settings_sim_vp::run_viewport_extended_modes(app, ctx)
        }
        GuiR4Request::M8ToolbarAndSampleLoaders => {
            m8_panels::run_m8_toolbar_and_sample_loaders(app, ctx)
        }
        GuiR4Request::M8ViewportRotaryGpuCuttersMeasure => {
            m8_viewport_bridge::run_m8_viewport_rotary_gpu_cutters_measure(app, ctx)
        }
        GuiR4Request::M8SpecialtyInspectorCards => {
            m8_panels::run_m8_specialty_inspector_cards(app, ctx)
        }
        GuiR4Request::M8BrowserModelsAndTools => {
            m8_panels::run_m8_browser_models_and_tools(app, ctx)
        }
        GuiR4Request::M8SettingsMcpPropsPostTabs => {
            m8_panels::run_m8_settings_mcp_props_post_tabs(app, ctx)
        }
        GuiR4Request::M8BackplotStockModesAndGcode => {
            m8_panels::run_m8_backplot_stock_modes_and_gcode(app, ctx)
        }
        GuiR4Request::M8BridgeFocusAndJobs => {
            m8_viewport_bridge::run_m8_bridge_focus_and_jobs(app, ctx)
        }
        GuiR4Request::M8PickingOrientation => m8_extra_panels::run_m8_picking_orientation(app, ctx),
        GuiR4Request::M8CommandPaletteStatusDiagnostics => {
            m8_extra_panels::run_m8_palette_status_diagnostics(app, ctx)
        }
        GuiR4Request::M8WizardsVectorOptions => {
            m8_extra_panels::run_m8_wizards_vector_options(app, ctx)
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
