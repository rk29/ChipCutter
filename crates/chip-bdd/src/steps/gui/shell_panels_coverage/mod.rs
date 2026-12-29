//! Wave 2.5 Remediation `p45-r4` GUI step bindings covering:
//! - `behavior/gui/app_shell_menus_and_picking.feature` (`shell_picking`)
//! - `behavior/gui/workholding_wizards_and_sketch_editor.feature` (`wizards_sketch`)
//! - `behavior/gui/settings_machine_gcode_and_simulation_ui.feature` (`settings_sim_vp`)
//!
//! 100% routed through `world.driver.gui_shell_panels_execute(...)` with zero direct GUI state mutations,
//! zero secondary app creation, and strict the reusable step-library rule public verifiers for every `Then` step.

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

pub(super) fn dispatch_r4(
    world: &mut BddWorld,
    req: GuiShellPanelsRequest,
) -> Result<GuiShellPanelsOutcome, StepError> {
    let ctx = world
        .gui_state
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::MissingState("open desktop workspace ctx".to_string()))?;
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("open desktop workspace app".to_string()))?;
    let out = world.driver.gui_shell_panels_execute(app, &ctx, req)?;
    world.mark_driver_exercised();
    Ok(out)
}
