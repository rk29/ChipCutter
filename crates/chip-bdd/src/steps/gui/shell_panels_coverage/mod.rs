//! Wave 2.5 Remediation `p45-r4` GUI step bindings covering:
//! - `behavior/gui/app_shell_menus_and_picking.feature` (`shell_picking`)
//! - `behavior/gui/workholding_wizards_and_sketch_editor.feature` (`wizards_sketch`)
//! - `behavior/gui/settings_machine_gcode_and_simulation_ui.feature` (`settings_sim_vp`)
//! - `behavior/gui/desktop_toolbar_overlays_and_panels_p45.feature` (`toolbar_and_viewport_steps`)
//!
//! 100% routed through `world.driver.gui_shell_panels_execute(...)` with zero direct GUI state mutations,
//! zero secondary app creation, and public read-only verifiers for every `Then` step.

pub mod settings_sim_vp;
pub mod shell_picking;
pub mod toolbar_and_viewport_steps;
pub mod wizards_sketch;

use crate::{
    driver::{
        GuiM8BackplotGcodeCapture, GuiM8BridgeFocusJobsCapture, GuiM8BrowserSectionsCapture,
        GuiM8PaletteStatusDiagCapture, GuiM8PickingOrientationCapture,
        GuiM8SettingsPropsPostCapture, GuiM8SpecialtyCardsCapture, GuiM8ToolbarSamplesCapture,
        GuiM8ViewportOverlayCapture, GuiM8WizardsVectorCapture, GuiR4AsyncLoaderCapture,
        GuiR4DockPanesCapture, GuiR4ExtendedMcpCapture, GuiR4GcodePreviewCapture,
        GuiR4ImportModalsCapture, GuiR4MachineManagerCapture, GuiR4MenusCommandsCapture,
        GuiR4SettingsCapture, GuiR4SimHeatmapCapture, GuiR4SimulationUiCapture,
        GuiR4SketchEditorCapture, GuiR4ViewportExtendedCapture, GuiR4ViewportPickingCapture,
        GuiR4WelcomeGalleryCapture, GuiR4WorkholdingWizardCapture, GuiShellPanelsOutcome,
        GuiShellPanelsRequest,
    },
    registry::{StepError, StepRegistry},
    world::BddWorld,
};

/// Per-scenario observation state carried on [`super::GuiState`] for Wave 2.5 Remediation `p45-r4`.
#[derive(Debug, Default)]
pub struct ShellPanelsR4State {
    pub menus_commands: Option<GuiR4MenusCommandsCapture>,
    pub dock_panes: Option<GuiR4DockPanesCapture>,
    pub async_loader: Option<GuiR4AsyncLoaderCapture>,
    pub viewport_picking: Option<GuiR4ViewportPickingCapture>,
    pub extended_mcp: Option<GuiR4ExtendedMcpCapture>,
    pub welcome_gallery: Option<GuiR4WelcomeGalleryCapture>,
    pub workholding_wizard: Option<GuiR4WorkholdingWizardCapture>,
    pub sketch_editor: Option<GuiR4SketchEditorCapture>,
    pub import_modals: Option<GuiR4ImportModalsCapture>,
    pub settings: Option<GuiR4SettingsCapture>,
    pub machine_manager: Option<GuiR4MachineManagerCapture>,
    pub gcode_preview: Option<GuiR4GcodePreviewCapture>,
    pub simulation_ui: Option<GuiR4SimulationUiCapture>,
    pub sim_heatmap: Option<GuiR4SimHeatmapCapture>,
    pub viewport_extended: Option<GuiR4ViewportExtendedCapture>,
    pub m8_toolbar_samples: Option<GuiM8ToolbarSamplesCapture>,
    pub m8_viewport_overlays: Option<GuiM8ViewportOverlayCapture>,
    pub m8_specialty_cards: Option<GuiM8SpecialtyCardsCapture>,
    pub m8_browser_sections: Option<GuiM8BrowserSectionsCapture>,
    pub m8_settings_props_post: Option<GuiM8SettingsPropsPostCapture>,
    pub m8_backplot_gcode: Option<GuiM8BackplotGcodeCapture>,
    pub m8_bridge_focus_jobs: Option<GuiM8BridgeFocusJobsCapture>,
    pub m8_picking_orientation: Option<GuiM8PickingOrientationCapture>,
    pub m8_palette_status_diag: Option<GuiM8PaletteStatusDiagCapture>,
    pub m8_wizards_vector: Option<GuiM8WizardsVectorCapture>,
}

pub(super) fn register(reg: &mut StepRegistry) {
    shell_picking::register(reg);
    wizards_sketch::register(reg);
    settings_sim_vp::register(reg);
    toolbar_and_viewport_steps::register(reg);
}

/// Executes a `GuiShellPanelsRequest` through the active driver and stores the returned
/// capture into the matching [`ShellPanelsR4State`] slot.
pub(super) fn dispatch_r4(
    world: &mut BddWorld,
    req: GuiShellPanelsRequest,
) -> Result<(), StepError> {
    let ctx = require_state!(world.gui_state.app_ctx.clone());
    let app = require_state!(world.gui_state.app.as_mut(), "open desktop workspace app");
    let out = world.driver.gui_shell_panels_execute(app, &ctx, req)?;
    world.mark_driver_exercised();
    let st = &mut world.gui_state.shell_panels_r4;
    match out {
        GuiShellPanelsOutcome::MenusAndCommands(c) => st.menus_commands = Some(c),
        GuiShellPanelsOutcome::DockPanesAndDiagnostics(c) => st.dock_panes = Some(c),
        GuiShellPanelsOutcome::AsyncLoaderAndErrors(c) => st.async_loader = Some(c),
        GuiShellPanelsOutcome::ViewportPickingAndGizmos(c) => st.viewport_picking = Some(c),
        GuiShellPanelsOutcome::ExtendedMcpControls(c) => st.extended_mcp = Some(c),
        GuiShellPanelsOutcome::WelcomeAndSampleGallery(c) => st.welcome_gallery = Some(c),
        GuiShellPanelsOutcome::WorkholdingWizard(c) => st.workholding_wizard = Some(c),
        GuiShellPanelsOutcome::SketchEditorAllEntities(c) => st.sketch_editor = Some(c),
        GuiShellPanelsOutcome::ImportModalsPreview(c) => st.import_modals = Some(c),
        GuiShellPanelsOutcome::SettingsAllSections(c) => st.settings = Some(c),
        GuiShellPanelsOutcome::MachineManagerCrud(c) => st.machine_manager = Some(c),
        GuiShellPanelsOutcome::GcodePreviewAndSafetyGates(c) => st.gcode_preview = Some(c),
        GuiShellPanelsOutcome::SimulationUiControls(c) => st.simulation_ui = Some(c),
        GuiShellPanelsOutcome::SimHeatmapVisual(c) => st.sim_heatmap = Some(c),
        GuiShellPanelsOutcome::ViewportExtendedModes(c) => st.viewport_extended = Some(c),
        GuiShellPanelsOutcome::M8ToolbarAndSampleLoaders(c) => st.m8_toolbar_samples = Some(c),
        GuiShellPanelsOutcome::M8ViewportRotaryGpuCuttersMeasure(c) => {
            st.m8_viewport_overlays = Some(c);
        }
        GuiShellPanelsOutcome::M8SpecialtyInspectorCards(c) => st.m8_specialty_cards = Some(c),
        GuiShellPanelsOutcome::M8BrowserModelsAndTools(c) => st.m8_browser_sections = Some(c),
        GuiShellPanelsOutcome::M8SettingsMcpPropsPostTabs(c) => {
            st.m8_settings_props_post = Some(c);
        }
        GuiShellPanelsOutcome::M8BackplotStockModesAndGcode(c) => st.m8_backplot_gcode = Some(c),
        GuiShellPanelsOutcome::M8BridgeFocusAndJobs(c) => st.m8_bridge_focus_jobs = Some(c),
        GuiShellPanelsOutcome::M8PickingOrientation(c) => st.m8_picking_orientation = Some(c),
        GuiShellPanelsOutcome::M8CommandPaletteStatusDiagnostics(c) => {
            st.m8_palette_status_diag = Some(c);
        }
        GuiShellPanelsOutcome::M8WizardsVectorOptions(c) => st.m8_wizards_vector = Some(c),
    }
    Ok(())
}
