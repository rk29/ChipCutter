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
        GuiR3Request::SetupStockConfigureMode { mode } => Ok(GuiR3Outcome::SetupStockStep(
            setup_inspector::configure_raw_stock_mode(app, ctx, mode)?,
        )),
        GuiR3Request::SetupStockCarryoverAndPure2d => Ok(GuiR3Outcome::SetupStockStep(
            setup_inspector::configure_stock_carryover_and_pure2d(app, ctx)?,
        )),
        GuiR3Request::SetupStockEnableCarryoverOnly => Ok(GuiR3Outcome::SetupStockStep(
            setup_inspector::enable_setup2_stock_carryover_only(app, ctx)?,
        )),
        GuiR3Request::PrepareMultiBodyPlateLegacyPoseWorkspace { suffix } => {
            setup_inspector::prepare_multibody_plate_legacy_workspace(app, suffix)?;
            Ok(GuiR3Outcome::Prepared)
        }
        GuiR3Request::SetupWcsBodiesAndLegacyPose => Ok(GuiR3Outcome::SetupWcsOrientation(
            setup_inspector::configure_wcs_bodies_and_legacy_pose(app, ctx)?,
        )),
        GuiR3Request::SetupWcsSlotAndModelXyz => Ok(GuiR3Outcome::SetupWcsOrientation(
            setup_inspector::configure_wcs_slot_and_model_xyz(app, ctx)?,
        )),
        GuiR3Request::SetupWcsSelectZxMode => Ok(GuiR3Outcome::SetupWcsOrientation(
            setup_inspector::configure_wcs_select_zx_mode(app, ctx)?,
        )),
        GuiR3Request::SetupWcsSelectXyAndFineRot => Ok(GuiR3Outcome::SetupWcsOrientation(
            setup_inspector::configure_wcs_select_xy_and_fine_rot(app, ctx)?,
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
        GuiR3Request::SetupFixturesCatalogFamily { fixture } => {
            Ok(GuiR3Outcome::SetupFixturesCatalog(
                setup_inspector::configure_fixture_catalog_family(app, ctx, fixture)?,
            ))
        }
        GuiR3Request::SetupFixturesVisibilityAndCrud => Ok(GuiR3Outcome::SetupFixturesCatalog(
            setup_inspector::configure_fixtures_visibility_and_crud(app, ctx)?,
        )),
        GuiR3Request::SetupRotaryAndHeightsTabs => Ok(GuiR3Outcome::SetupFixturesCatalog(
            setup_inspector::configure_setup_rotary_and_heights_tabs(app, ctx)?,
        )),
        GuiR3Request::SetupFixturePlatePresetsAndGrid => Ok(GuiR3Outcome::SetupFixturePlate(
            setup_inspector::configure_fixture_plate_presets_and_grid(app, ctx)?,
        )),
        GuiR3Request::SetupFixturePlatePinsAndClamps => Ok(GuiR3Outcome::SetupFixturePlate(
            setup_inspector::configure_fixture_plate_pins_and_clamps(app, ctx)?,
        )),
        GuiR3Request::PrepareMultiPartSetupWorkspace { suffix } => {
            setup_inspector::prepare_multipart_setup_workspace(app, suffix)?;
            Ok(GuiR3Outcome::Prepared)
        }
        GuiR3Request::SetupMultiPartInclusionAndArrange => Ok(GuiR3Outcome::SetupMultiPart(
            setup_inspector::configure_multipart_inclusion_and_arrange(app, ctx)?,
        )),
        GuiR3Request::SetupMultiPartGizmoAndPresets => Ok(GuiR3Outcome::SetupMultiPart(
            setup_inspector::configure_multipart_gizmo_and_presets(app, ctx)?,
        )),

        // ── Feature 2: Operation Inspector ───────────────────────────────────────────────────────
        GuiR3Request::PrepareOpToolLibraryWorkspace { suffix } => {
            operation_inspector::prepare_op_tool_library_workspace(app, suffix)?;
            Ok(GuiR3Outcome::Prepared)
        }
        GuiR3Request::OpToolTabIncompatAndAssign => Ok(GuiR3Outcome::OpToolTab(
            operation_inspector::drive_op_tool_incompat_and_assign(app, ctx)?,
        )),
        GuiR3Request::OpToolTabPresetMaterialize => Ok(GuiR3Outcome::OpToolTab(
            operation_inspector::drive_op_tool_preset_materialize(app, ctx)?,
        )),
        GuiR3Request::OpToolTabCoupledFeedsAndReset => Ok(GuiR3Outcome::OpToolTab(
            operation_inspector::drive_op_tool_coupled_feeds_and_reset(app, ctx)?,
        )),
        GuiR3Request::PrepareOpGeometryBoundariesWorkspace { suffix } => {
            operation_inspector::prepare_op_geometry_boundaries_workspace(app, suffix)?;
            Ok(GuiR3Outcome::Prepared)
        }
        GuiR3Request::OpGeometry3dBoundaries => Ok(GuiR3Outcome::OpGeometry(
            operation_inspector::drive_op_geometry_3d_boundaries(app, ctx)?,
        )),
        GuiR3Request::OpGeometryRotaryWindow => Ok(GuiR3Outcome::OpGeometry(
            operation_inspector::drive_op_geometry_rotary_window(app, ctx)?,
        )),
        GuiR3Request::OpGeometryPocketContourAndPickModes => Ok(GuiR3Outcome::OpGeometry(
            operation_inspector::drive_op_geometry_pocket_contour_and_picks(app, ctx)?,
        )),
        GuiR3Request::OpGeometrySharedAvoidRegions => Ok(GuiR3Outcome::OpGeometry(
            operation_inspector::drive_op_geometry_shared_avoid(app, ctx)?,
        )),
        GuiR3Request::PrepareOpPasses25dWorkspace { suffix } => {
            operation_inspector::prepare_op_passes_25d_workspace(app, suffix)?;
            Ok(GuiR3Outcome::Prepared)
        }
        GuiR3Request::OpPasses25dSingleStrategy { strategy } => Ok(GuiR3Outcome::OpPasses25d(
            operation_inspector::drive_op_passes_25d_strategy(app, ctx, strategy)?,
        )),
        GuiR3Request::PrepareOpPasses3dRotaryHeightsLinkingWorkspace { suffix } => {
            operation_inspector::prepare_op_passes_3d_rotary_workspace(app, suffix)?;
            Ok(GuiR3Outcome::Prepared)
        }
        GuiR3Request::OpPasses3dAndRotary => Ok(GuiR3Outcome::OpPasses3dHeightsLinking(
            operation_inspector::drive_op_passes_3d_and_rotary(app, ctx)?,
        )),
        GuiR3Request::OpHeightsPlanesAndBanners => Ok(GuiR3Outcome::OpPasses3dHeightsLinking(
            operation_inspector::drive_op_heights_planes_and_banners(app, ctx)?,
        )),
        GuiR3Request::OpLinkingRetractEntryAndLeads => Ok(GuiR3Outcome::OpPasses3dHeightsLinking(
            operation_inspector::drive_op_linking_retract_entry_and_leads(app, ctx)?,
        )),

        // ── Feature 3: Tool Library & Browser Context Menus ──────────────────────────────────────
        GuiR3Request::ToolLibraryCustomAndAllProfiles => Ok(GuiR3Outcome::ToolLibraryProfiles(
            tool_library_browser::drive_tool_library_custom_and_profiles(app, ctx)?,
        )),
        GuiR3Request::ToolLibraryUndercutTemplates => Ok(GuiR3Outcome::ToolLibraryProfiles(
            tool_library_browser::drive_tool_library_undercut_templates(app, ctx)?,
        )),
        GuiR3Request::PrepareInUseCustomCutterWorkspace { suffix } => {
            tool_library_browser::prepare_in_use_custom_cutter_workspace(app, suffix)?;
            Ok(GuiR3Outcome::Prepared)
        }
        GuiR3Request::ToolLibrarySwitchScope { scope } => {
            Ok(GuiR3Outcome::ToolLibraryScopeSwitched(
                tool_library_browser::drive_tool_library_switch_scope(app, ctx, scope)?,
            ))
        }
        GuiR3Request::ToolLibrarySearchAndMachineScope => {
            Ok(GuiR3Outcome::ToolLibraryFiltersAndGuard(
                tool_library_browser::drive_tool_library_search_and_machine_scope(app, ctx)?,
            ))
        }
        GuiR3Request::ToolLibraryCloneAndPresets => Ok(GuiR3Outcome::ToolLibraryFiltersAndGuard(
            tool_library_browser::drive_tool_library_clone_and_presets(app, ctx)?,
        )),
        GuiR3Request::ToolLibraryInUseDeleteGuard => Ok(GuiR3Outcome::ToolLibraryFiltersAndGuard(
            tool_library_browser::drive_tool_library_in_use_delete_guard(app, ctx)?,
        )),
        GuiR3Request::PrepareFullBrowserHierarchyWorkspace { suffix } => {
            tool_library_browser::prepare_full_browser_hierarchy_workspace(app, suffix)?;
            Ok(GuiR3Outcome::Prepared)
        }
        GuiR3Request::BrowserNonSetupMenuCategory { category } => {
            Ok(GuiR3Outcome::BrowserNonSetupMenus(
                tool_library_browser::drive_browser_non_setup_category(app, ctx, category)?,
            ))
        }
        GuiR3Request::BrowserSetupMenuCategory { category } => {
            Ok(GuiR3Outcome::BrowserSetupOpsFixtureMenus(
                tool_library_browser::drive_browser_setup_category(app, ctx, category)?,
            ))
        }
        GuiR3Request::BrowserDeleteDuplicatedFixtureForUndo => {
            Ok(GuiR3Outcome::BrowserSetupOpsFixtureMenus(
                tool_library_browser::drive_browser_delete_duplicated_fixture_for_undo(app, ctx)?,
            ))
        }
    }
}
