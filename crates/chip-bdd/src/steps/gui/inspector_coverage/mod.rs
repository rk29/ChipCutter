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

/// Executes a `GuiInspectorCoverageRequest` strictly through the active `world.driver` against the
/// open desktop session, marks `world.driver_invoked = true`, and stores the resulting observation
/// into the corresponding [`InspectorsR3P45State`] slot.
pub(super) fn dispatch_r3(
    world: &mut BddWorld,
    req: GuiInspectorCoverageRequest,
) -> Result<(), StepError> {
    let ctx = require_state!(world.gui_state.app_ctx.clone());
    let app = require_state!(world.gui_state.app.as_mut(), "open desktop workspace app");
    let out = world.driver.drive_gui_r3(app, &ctx, req)?;
    world.mark_driver_exercised();
    let st = &mut world.gui_state.inspector_coverage;
    match out {
        GuiInspectorCoverageOutcome::Prepared => {}
        GuiInspectorCoverageOutcome::SetupStockStep(cap) => st.stock_steps.push(cap),
        GuiInspectorCoverageOutcome::SetupWcsOrientation(cap) => st.wcs_orientation = Some(cap),
        GuiInspectorCoverageOutcome::SetupWcsOriginStep(cap) => st.wcs_origin_steps.push(cap),
        GuiInspectorCoverageOutcome::SetupFixturesCatalog(cap) => st.fixtures_catalog = Some(cap),
        GuiInspectorCoverageOutcome::SetupFixturePlate(cap) => st.fixture_plate = Some(cap),
        GuiInspectorCoverageOutcome::SetupMultiPart(cap) => st.multi_part = Some(cap),
        GuiInspectorCoverageOutcome::OpToolTab(cap) => st.op_tool_tab = Some(cap),
        GuiInspectorCoverageOutcome::OpGeometry(cap) => st.op_geometry = Some(cap),
        GuiInspectorCoverageOutcome::OpPasses25d(cap) => st.op_passes_25d = Some(cap),
        GuiInspectorCoverageOutcome::OpPasses3dHeightsLinking(cap) => {
            st.op_passes_3d_heights_linking = Some(cap);
        }
        GuiInspectorCoverageOutcome::ToolLibraryProfiles(cap) => {
            st.tool_library_profiles = Some(cap);
        }
        GuiInspectorCoverageOutcome::ToolLibraryScopeSwitched(actual) => {
            st.tool_library_scopes_switched.push(actual);
        }
        GuiInspectorCoverageOutcome::ToolLibraryFiltersAndGuard(mut cap) => {
            cap.scopes_exercised = st.tool_library_scopes_switched.clone();
            st.tool_library_filters_guard = Some(cap);
        }
        GuiInspectorCoverageOutcome::BrowserNonSetupMenus(cap) => {
            st.browser_non_setup_menus = Some(cap);
        }
        GuiInspectorCoverageOutcome::BrowserSetupOpsFixtureMenus(cap) => {
            st.browser_setup_ops_fixture_menus = Some(cap);
        }
    }
    Ok(())
}
