//! Wave 2.5 Remediation `p45-r3` headless `egui` GUI driver implementations covering:
//! 1. `panels/setup_inspector/*` (`setup_inspector.rs`)
//! 2. `panels/operation_inspector/*` (`operation_inspector.rs`)
//! 3. `panels/tool_library/*` & `panels/browser/*` (`tool_library_browser.rs`)
//!
//! Every interaction renders real `egui` frames through [`ChipCutterApp`] panes and modals,
//! dispatches synthetic pointer/keyboard events onto painted widgets, and enforces zero exotic
//! Unicode glyphs plus 10-frame layout stability (`<= 1.0 px` drift) on modals.

mod operation_inspector;
mod setup_inspector;
mod tool_library_browser;
mod ui_helpers;

use chip_gui::app::ChipCutterApp;

use crate::{
    driver::{GuiR3Outcome, GuiR3Request},
    registry::StepError,
};

/// Dispatches a Wave 2.5 Remediation `p45-r3` GUI request against the active headless
/// [`ChipCutterApp`] and [`egui::Context`].
pub(crate) fn drive_gui_r3_impl(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    req: GuiR3Request,
) -> Result<GuiR3Outcome, StepError> {
    match req {
        // ── Feature 1: Setup Inspector ───────────────────────────────────────────────────────────
        GuiR3Request::PrepareMultiSetupSolidWorkspace { suffix } => {
            setup_inspector::prepare_multi_setup_solid_workspace(app, suffix)?;
            Ok(GuiR3Outcome::Prepared)
        }
        GuiR3Request::SetupStockConfigureFixedBox => Ok(GuiR3Outcome::SetupStockStep(
            setup_inspector::configure_fixed_box_stock(app, ctx)?,
        )),
        GuiR3Request::SetupStockConfigureCylinder { mode } => Ok(GuiR3Outcome::SetupStockStep(
            setup_inspector::configure_cylinder_stock(app, ctx, mode)?,
        )),
        GuiR3Request::SetupStockConfigureRelativeAndCarryover => Ok(GuiR3Outcome::SetupStockStep(
            setup_inspector::configure_relative_stock_and_carryover(app, ctx)?,
        )),
        GuiR3Request::PrepareMultiBodyPlateLegacyPoseWorkspace { suffix } => {
            setup_inspector::prepare_multibody_plate_legacy_workspace(app, suffix)?;
            Ok(GuiR3Outcome::Prepared)
        }
        GuiR3Request::SetupWcsBodiesPoseAndOrientation => Ok(GuiR3Outcome::SetupWcsOrientation(
            setup_inspector::configure_wcs_bodies_pose_and_orientation(app, ctx)?,
        )),
        GuiR3Request::SetupWcsSwitchOriginSource { source } => {
            Ok(GuiR3Outcome::SetupWcsOriginStep(
                setup_inspector::configure_wcs_origin_source(app, ctx, source)?,
            ))
        }
        GuiR3Request::PrepareSingleSolidSetupWorkspace { suffix } => {
            setup_inspector::prepare_single_solid_setup_workspace(app, suffix)?;
            Ok(GuiR3Outcome::Prepared)
        }
        GuiR3Request::SetupFixturesStandardAndCatalogCrud => {
            Ok(GuiR3Outcome::SetupFixturesCatalog(
                setup_inspector::configure_standard_and_catalog_fixtures(app, ctx)?,
            ))
        }
        GuiR3Request::SetupFixturePlateHardwareAndSnapping => Ok(GuiR3Outcome::SetupFixturePlate(
            setup_inspector::configure_fixture_plate_hardware(app, ctx)?,
        )),
        GuiR3Request::PrepareMultiPartSetupWorkspace { suffix } => {
            setup_inspector::prepare_multipart_setup_workspace(app, suffix)?;
            Ok(GuiR3Outcome::Prepared)
        }
        GuiR3Request::SetupMultiPartPlacementsAndGizmo => Ok(GuiR3Outcome::SetupMultiPart(
            setup_inspector::configure_multipart_placements(app, ctx)?,
        )),

        // ── Feature 2: Operation Inspector ───────────────────────────────────────────────────────
        GuiR3Request::PrepareOpToolLibraryWorkspace { suffix } => {
            operation_inspector::prepare_op_tool_library_workspace(app, suffix)?;
            Ok(GuiR3Outcome::Prepared)
        }
        GuiR3Request::OpToolTabPresetsCouplingAndReset => Ok(GuiR3Outcome::OpToolTab(
            operation_inspector::drive_op_tool_tab(app, ctx)?,
        )),
        GuiR3Request::PrepareOpGeometryBoundariesWorkspace { suffix } => {
            operation_inspector::prepare_op_geometry_boundaries_workspace(app, suffix)?;
            Ok(GuiR3Outcome::Prepared)
        }
        GuiR3Request::OpGeometryCuttingAreasAndKeepOuts => Ok(GuiR3Outcome::OpGeometry(
            operation_inspector::drive_op_geometry_tab(app, ctx)?,
        )),
        GuiR3Request::PrepareOpPasses25dWorkspace { suffix } => {
            operation_inspector::prepare_op_passes_25d_workspace(app, suffix)?;
            Ok(GuiR3Outcome::Prepared)
        }
        GuiR3Request::OpPasses25dAndSpecialtyEdit => Ok(GuiR3Outcome::OpPasses25d(
            operation_inspector::drive_op_passes_25d(app, ctx)?,
        )),
        GuiR3Request::PrepareOpPasses3dRotaryHeightsLinkingWorkspace { suffix } => {
            operation_inspector::prepare_op_passes_3d_rotary_workspace(app, suffix)?;
            Ok(GuiR3Outcome::Prepared)
        }
        GuiR3Request::OpPasses3dRotaryHeightsAndLinkingEdit => {
            Ok(GuiR3Outcome::OpPasses3dHeightsLinking(
                operation_inspector::drive_op_passes_3d_heights_linking(app, ctx)?,
            ))
        }

        // ── Feature 3: Tool Library & Browser Context Menus ──────────────────────────────────────
        GuiR3Request::ToolLibraryAllCutterProfilesAndSchematics => {
            Ok(GuiR3Outcome::ToolLibraryProfiles(
                tool_library_browser::drive_tool_library_all_profiles(app, ctx)?,
            ))
        }
        GuiR3Request::PrepareInUseCustomCutterWorkspace { suffix } => {
            tool_library_browser::prepare_in_use_custom_cutter_workspace(app, suffix)?;
            Ok(GuiR3Outcome::Prepared)
        }
        GuiR3Request::ToolLibrarySwitchScope { scope } => {
            Ok(GuiR3Outcome::ToolLibraryScopeSwitched(
                tool_library_browser::drive_tool_library_switch_scope(app, ctx, scope)?,
            ))
        }
        GuiR3Request::ToolLibraryPresetsSyncAndDeleteGuard => {
            Ok(GuiR3Outcome::ToolLibraryFiltersAndGuard(
                tool_library_browser::drive_tool_library_filters_and_guard(app, ctx)?,
            ))
        }
        GuiR3Request::PrepareFullBrowserHierarchyWorkspace { suffix } => {
            tool_library_browser::prepare_full_browser_hierarchy_workspace(app, suffix)?;
            Ok(GuiR3Outcome::Prepared)
        }
        GuiR3Request::BrowserContextMenusRootModelsSketchesKeepOutsTools => {
            Ok(GuiR3Outcome::BrowserNonSetupMenus(
                tool_library_browser::drive_browser_non_setup_context_menus(app, ctx)?,
            ))
        }
        GuiR3Request::BrowserContextMenusSetupsOpsFixtures => {
            Ok(GuiR3Outcome::BrowserSetupOpsFixtureMenus(
                tool_library_browser::drive_browser_setup_ops_fixture_menus(app, ctx)?,
            ))
        }
    }
}
