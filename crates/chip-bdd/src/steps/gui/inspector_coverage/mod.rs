//! Wave 2.5 Remediation `p45-r3` desktop GUI BDD steps covering:
//! - `behavior/gui/setup_inspector_tabs_and_fixtures.feature` (`setup_steps`)
//! - `behavior/gui/operation_inspector_tabs_and_passes.feature` (`operation_steps`)
//! - `behavior/gui/tool_library_and_browser_context_menus.feature` (`tool_browser_steps`)
//!
//! 100% routed through `world.driver.drive_gui_r3(...)` (`GuiDriver` & `InProcessDriver` drive
//! real rendered `egui` frames/widgets; `CliDriver` & `McpDriver` return `NotApplicableToDriver`).
//! Zero direct internal GUI state mutations, secondary apps, result discards, or side-channel
//! interceptors appear anywhere in this module.

pub mod operation_steps;
pub mod setup_steps;
pub mod tool_browser_steps;

use crate::{
    driver::{
        BrowserNonSetupMenusCapture, BrowserSetupOpsFixtureMenusCapture,
        GuiInspectorCoverageOutcome, GuiInspectorCoverageRequest, OpGeometryCapture,
        OpPasses3dHeightsLinkingCapture, OpPasses25dCapture, OpToolTabCapture,
        SetupFixturePlateCapture, SetupFixturesCatalogCapture, SetupMultiPartCapture,
        SetupStockStepCapture, SetupWcsOrientationCapture, SetupWcsOriginStepCapture,
        ToolLibraryFiltersAndGuardCapture, ToolLibraryProfilesCapture,
    },
    registry::{StepError, StepRegistry},
    world::BddWorld,
};

/// Per-scenario captured observations carried on [`super::GuiState`] for `p45-r3`.
#[derive(Debug, Default)]
pub struct InspectorsR3P45State {
    pub stock_steps: Vec<SetupStockStepCapture>,
    pub wcs_orientation: Option<SetupWcsOrientationCapture>,
    pub wcs_origin_steps: Vec<SetupWcsOriginStepCapture>,
    pub fixtures_catalog: Option<SetupFixturesCatalogCapture>,
    pub fixture_plate: Option<SetupFixturePlateCapture>,
    pub multi_part: Option<SetupMultiPartCapture>,
    pub op_tool_tab: Option<OpToolTabCapture>,
    pub op_geometry: Option<OpGeometryCapture>,
    pub op_passes_25d: Option<OpPasses25dCapture>,
    pub op_passes_3d_heights_linking: Option<OpPasses3dHeightsLinkingCapture>,
    pub tool_library_profiles: Option<ToolLibraryProfilesCapture>,
    pub tool_library_scopes_switched: Vec<crate::steps::params::ToolLibraryScopeChoice>,
    pub tool_library_filters_guard: Option<ToolLibraryFiltersAndGuardCapture>,
    pub browser_non_setup_menus: Option<BrowserNonSetupMenusCapture>,
    pub browser_setup_ops_fixture_menus: Option<BrowserSetupOpsFixtureMenusCapture>,
}

/// Registers all Wave 2.5 Remediation `p45-r3` GUI BDD step bindings on `reg`.
pub fn register(reg: &mut StepRegistry) {
    setup_steps::register(reg);
    operation_steps::register(reg);
    tool_browser_steps::register(reg);
}

/// Executes a `GuiInspectorCoverageRequest` strictly through the active `world.driver` against the open desktop
/// session and marks `world.driver_invoked = true`.
pub(super) fn invoke_r3(
    world: &mut BddWorld,
    req: GuiInspectorCoverageRequest,
) -> Result<GuiInspectorCoverageOutcome, StepError> {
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
    let out = world.driver.drive_gui_r3(app, &ctx, req)?;
    world.mark_driver_exercised();
    Ok(out)
}
