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
        GuiR3Request::PreparePure2dStockWorkspace { suffix } => {
            setup_inspector::prepare_pure2d_stock_workspace(app, suffix)?;
            Ok(GuiR3Outcome::Prepared)
        }
        GuiR3Request::SetupStockConfigureMode { mode } => Ok(GuiR3Outcome::SetupStockStep(
            setup_inspector::configure_raw_stock_mode(app, ctx, mode)?,
        )),
        GuiR3Request::SetupStockEnableCarryoverOnly => Ok(GuiR3Outcome::SetupStockStep(
            setup_inspector::enable_setup2_stock_carryover_only(app, ctx)?,
        )),
        GuiR3Request::SetupStockInspectPure2d => Ok(GuiR3Outcome::SetupStockStep(
            setup_inspector::inspect_pure2d_stock_views(app, ctx)?,
        )),
        GuiR3Request::PrepareMultiBodyPlateLegacyPoseWorkspace { suffix } => {
            setup_inspector::prepare_multibody_plate_legacy_workspace(app, suffix)?;
            Ok(GuiR3Outcome::Prepared)
        }
        GuiR3Request::SetupWcsResetTargetBodies => Ok(GuiR3Outcome::SetupWcsOrientation(
            setup_inspector::reset_wcs_target_bodies(app, ctx)?,
        )),
        GuiR3Request::SetupWcsMigrateLegacyPose => Ok(GuiR3Outcome::SetupWcsOrientation(
            setup_inspector::migrate_wcs_legacy_pose(app, ctx)?,
        )),
        GuiR3Request::SetupWcsClearLegacyPose => Ok(GuiR3Outcome::SetupWcsOrientation(
            setup_inspector::clear_wcs_legacy_pose(app, ctx)?,
        )),
        GuiR3Request::SetupWcsApplyQuickPosePresets => Ok(GuiR3Outcome::SetupWcsOrientation(
            setup_inspector::apply_wcs_quick_pose_presets(app, ctx)?,
        )),
        GuiR3Request::SetupWcsSlotAndModelXyz => Ok(GuiR3Outcome::SetupWcsOrientation(
            setup_inspector::configure_wcs_slot_and_model_xyz(app, ctx)?,
        )),
        GuiR3Request::SetupWcsSelectZxMode => Ok(GuiR3Outcome::SetupWcsOrientation(
            setup_inspector::configure_wcs_select_zx_mode(app, ctx)?,
        )),
        GuiR3Request::SetupWcsSelectXyAndSetFineRot => Ok(GuiR3Outcome::SetupWcsOrientation(
            setup_inspector::configure_wcs_select_xy_and_set_fine_rot(app, ctx)?,
        )),
        GuiR3Request::SetupWcsResetFineRot => Ok(GuiR3Outcome::SetupWcsOrientation(
            setup_inspector::reset_wcs_fine_rot(app, ctx)?,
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
        GuiR3Request::SetupFixturesToggleDisplayAndAvoidance => {
            Ok(GuiR3Outcome::SetupFixturesCatalog(
                setup_inspector::toggle_fixtures_display_and_avoidance(app, ctx)?,
            ))
        }
        GuiR3Request::SetupFixturesSeedStandard => {
            setup_inspector::seed_standard_fixtures(app, ctx)?;
            Ok(GuiR3Outcome::Prepared)
        }
        GuiR3Request::SetupFixturesDuplicateRow => Ok(GuiR3Outcome::SetupFixturesCatalog(
            setup_inspector::duplicate_fixture_row(app, ctx)?,
        )),
        GuiR3Request::SetupFixturesDeleteDuplicatedRow => Ok(GuiR3Outcome::SetupFixturesCatalog(
            setup_inspector::delete_duplicated_fixture_row(app, ctx)?,
        )),
        GuiR3Request::SetupRotaryAlignControls => Ok(GuiR3Outcome::SetupFixturesCatalog(
            setup_inspector::align_setup_rotary_tab(app, ctx)?,
        )),
        GuiR3Request::SetupHeightsInspectTab => Ok(GuiR3Outcome::SetupFixturesCatalog(
            setup_inspector::inspect_setup_heights_tab(app, ctx)?,
        )),
        GuiR3Request::SetupFixturePlatePresetsAndGrid => Ok(GuiR3Outcome::SetupFixturePlate(
            setup_inspector::configure_fixture_plate_presets_and_grid(app, ctx)?,
        )),
        GuiR3Request::SetupFixturePlateAddSmw => {
            setup_inspector::add_smw_fixture_plate_precondition(app, ctx)?;
            Ok(GuiR3Outcome::Prepared)
        }
        GuiR3Request::SetupFixturePlateMountPinsAndRefDatum => Ok(GuiR3Outcome::SetupFixturePlate(
            setup_inspector::mount_fixture_plate_pins_and_ref_datum(app, ctx)?,
        )),
        GuiR3Request::SetupFixturePlateSeedInvalidPin => {
            setup_inspector::seed_invalid_fixture_plate_pin(app, ctx)?;
            Ok(GuiR3Outcome::Prepared)
        }
        GuiR3Request::SetupFixturePlateSnapInvalidPin => Ok(GuiR3Outcome::SetupFixturePlate(
            setup_inspector::snap_invalid_fixture_plate_pin(app, ctx)?,
        )),
        GuiR3Request::SetupFixturePlateDeletePin2 => Ok(GuiR3Outcome::SetupFixturePlate(
            setup_inspector::delete_fixture_plate_pin2(app, ctx)?,
        )),
        GuiR3Request::SetupFixturePlateMountRotateSnapClamps => {
            Ok(GuiR3Outcome::SetupFixturePlate(
                setup_inspector::mount_rotate_snap_fixture_plate_clamps(app, ctx)?,
            ))
        }
        GuiR3Request::SetupFixturePlateDeleteClamp2 => Ok(GuiR3Outcome::SetupFixturePlate(
            setup_inspector::delete_fixture_plate_clamp2(app, ctx)?,
        )),
        GuiR3Request::PrepareMultiPartSetupWorkspace { suffix } => {
            setup_inspector::prepare_multipart_setup_workspace(app, suffix)?;
            Ok(GuiR3Outcome::Prepared)
        }
        GuiR3Request::SetupMultiPartExcludeBeta => Ok(GuiR3Outcome::SetupMultiPart(
            setup_inspector::exclude_multipart_beta(app, ctx)?,
        )),
        GuiR3Request::SetupMultiPartReincludeBeta => Ok(GuiR3Outcome::SetupMultiPart(
            setup_inspector::reinclude_multipart_beta(app, ctx)?,
        )),
        GuiR3Request::SetupMultiPartArrangeXy => Ok(GuiR3Outcome::SetupMultiPart(
            setup_inspector::arrange_multipart_xy(app, ctx)?,
        )),
        GuiR3Request::SetupMultiPartGizmoMove => Ok(GuiR3Outcome::SetupMultiPart(
            setup_inspector::activate_multipart_gizmo_move(app, ctx)?,
        )),
        GuiR3Request::SetupMultiPartGizmoRotate => Ok(GuiR3Outcome::SetupMultiPart(
            setup_inspector::activate_multipart_gizmo_rotate(app, ctx)?,
        )),
        GuiR3Request::SetupMultiPartGizmoOff => Ok(GuiR3Outcome::SetupMultiPart(
            setup_inspector::disable_multipart_gizmo(app, ctx)?,
        )),
        GuiR3Request::SetupMultiPartApplyPresets => Ok(GuiR3Outcome::SetupMultiPart(
            setup_inspector::apply_multipart_orientation_presets(app, ctx)?,
        )),
        GuiR3Request::SetupMultiPartResetPlacement => Ok(GuiR3Outcome::SetupMultiPart(
            setup_inspector::reset_multipart_placement(app, ctx)?,
        )),

        // ── Feature 2: Operation Inspector ───────────────────────────────────────────────────────
        GuiR3Request::PrepareOpToolLibraryWorkspace { suffix } => {
            operation_inspector::prepare_op_tool_library_workspace(app, suffix)?;
            Ok(GuiR3Outcome::Prepared)
        }
        GuiR3Request::OpToolTabInspectEmpty => Ok(GuiR3Outcome::OpToolTab(
            operation_inspector::drive_op_tool_inspect_empty(app, ctx)?,
        )),
        GuiR3Request::OpToolTabSelectIncompatible => Ok(GuiR3Outcome::OpToolTab(
            operation_inspector::drive_op_tool_select_incompatible(app, ctx)?,
        )),
        GuiR3Request::OpToolTabAssignCompatible => Ok(GuiR3Outcome::OpToolTab(
            operation_inspector::drive_op_tool_assign_compatible(app, ctx)?,
        )),
        GuiR3Request::OpToolTabSelectMismatchedPreset => Ok(GuiR3Outcome::OpToolTab(
            operation_inspector::drive_op_tool_select_mismatched_preset(app, ctx)?,
        )),
        GuiR3Request::OpToolTabUseDerivedPreset => Ok(GuiR3Outcome::OpToolTab(
            operation_inspector::drive_op_tool_use_derived_preset(app, ctx)?,
        )),
        GuiR3Request::OpToolTabSaveDerivedPreset => Ok(GuiR3Outcome::OpToolTab(
            operation_inspector::drive_op_tool_save_derived_preset(app, ctx)?,
        )),
        GuiR3Request::OpToolTabEditCoupledFeeds => Ok(GuiR3Outcome::OpToolTab(
            operation_inspector::drive_op_tool_edit_coupled_feeds(app, ctx)?,
        )),
        GuiR3Request::OpToolTabResetOverrides => Ok(GuiR3Outcome::OpToolTab(
            operation_inspector::drive_op_tool_reset_overrides(app, ctx)?,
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
        GuiR3Request::OpGeometryPocketContourAndQuickAdd => Ok(GuiR3Outcome::OpGeometry(
            operation_inspector::drive_op_geometry_pocket_contour_and_quick_add(app, ctx)?,
        )),
        GuiR3Request::OpGeometryClearSelections => Ok(GuiR3Outcome::OpGeometry(
            operation_inspector::drive_op_geometry_clear_selections(app, ctx)?,
        )),
        GuiR3Request::OpGeometryCreateSharedAvoid => Ok(GuiR3Outcome::OpGeometry(
            operation_inspector::drive_op_geometry_create_shared_avoid(app, ctx)?,
        )),
        GuiR3Request::OpGeometryEnableAvoidAllFixtures => Ok(GuiR3Outcome::OpGeometry(
            operation_inspector::drive_op_geometry_enable_avoid_all_fixtures(app, ctx)?,
        )),
        GuiR3Request::OpGeometryDetachSharedAvoid => Ok(GuiR3Outcome::OpGeometry(
            operation_inspector::drive_op_geometry_detach_shared_avoid(app, ctx)?,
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
        GuiR3Request::ToolLibrarySearchUnmatched => Ok(GuiR3Outcome::ToolLibraryFiltersAndGuard(
            tool_library_browser::drive_tool_library_search_unmatched(app, ctx)?,
        )),
        GuiR3Request::ToolLibraryClearSearchFilter => Ok(GuiR3Outcome::ToolLibraryFiltersAndGuard(
            tool_library_browser::drive_tool_library_clear_search_filter(app, ctx)?,
        )),
        GuiR3Request::ToolLibrarySwitchMachineScope => {
            Ok(GuiR3Outcome::ToolLibraryFiltersAndGuard(
                tool_library_browser::drive_tool_library_switch_machine_scope(app, ctx)?,
            ))
        }
        GuiR3Request::ToolLibraryCloneBuiltin => Ok(GuiR3Outcome::ToolLibraryFiltersAndGuard(
            tool_library_browser::drive_tool_library_clone_builtin(app, ctx)?,
        )),
        GuiR3Request::ToolLibraryDuplicateSelected => Ok(GuiR3Outcome::ToolLibraryFiltersAndGuard(
            tool_library_browser::drive_tool_library_duplicate_selected(app, ctx)?,
        )),
        GuiR3Request::ToolLibraryAddGenerateEditPresets => {
            Ok(GuiR3Outcome::ToolLibraryFiltersAndGuard(
                tool_library_browser::drive_tool_library_add_generate_edit_presets(app, ctx)?,
            ))
        }
        GuiR3Request::ToolLibraryDeletePreset => Ok(GuiR3Outcome::ToolLibraryFiltersAndGuard(
            tool_library_browser::drive_tool_library_delete_preset(app, ctx)?,
        )),
        GuiR3Request::ToolLibraryPrepareSyncedInUseCutter => {
            tool_library_browser::prepare_synced_in_use_cutter_precondition(app, ctx)?;
            Ok(GuiR3Outcome::Prepared)
        }
        GuiR3Request::ToolLibraryCancelInUseDelete => Ok(GuiR3Outcome::ToolLibraryFiltersAndGuard(
            tool_library_browser::drive_tool_library_cancel_in_use_delete(app, ctx)?,
        )),
        GuiR3Request::ToolLibraryConfirmInUseDelete => {
            Ok(GuiR3Outcome::ToolLibraryFiltersAndGuard(
                tool_library_browser::drive_tool_library_confirm_in_use_delete(app, ctx)?,
            ))
        }
        GuiR3Request::PrepareFullBrowserHierarchyWorkspace { suffix } => {
            tool_library_browser::prepare_full_browser_hierarchy_workspace(app, suffix)?;
            Ok(GuiR3Outcome::Prepared)
        }
        GuiR3Request::BrowserNonSetupMenuCategory { category } => {
            Ok(GuiR3Outcome::BrowserNonSetupMenus(
                tool_library_browser::drive_browser_non_setup_category(app, ctx, category)?,
            ))
        }
        GuiR3Request::BrowserDeleteSketchEntity => Ok(GuiR3Outcome::BrowserNonSetupMenus(
            tool_library_browser::drive_browser_delete_sketch_entity(app, ctx)?,
        )),
        GuiR3Request::BrowserHideSketch => Ok(GuiR3Outcome::BrowserNonSetupMenus(
            tool_library_browser::drive_browser_hide_sketch(app, ctx)?,
        )),
        GuiR3Request::BrowserShowSketch => Ok(GuiR3Outcome::BrowserNonSetupMenus(
            tool_library_browser::drive_browser_show_sketch(app, ctx)?,
        )),
        GuiR3Request::BrowserDuplicateSketch => Ok(GuiR3Outcome::BrowserNonSetupMenus(
            tool_library_browser::drive_browser_duplicate_sketch(app, ctx)?,
        )),
        GuiR3Request::BrowserDeleteDuplicatedSketch => Ok(GuiR3Outcome::BrowserNonSetupMenus(
            tool_library_browser::drive_browser_delete_duplicated_sketch(app, ctx)?,
        )),
        GuiR3Request::BrowserSuppressKeepout => Ok(GuiR3Outcome::BrowserNonSetupMenus(
            tool_library_browser::drive_browser_suppress_keepout(app, ctx)?,
        )),
        GuiR3Request::BrowserUnsuppressKeepout => Ok(GuiR3Outcome::BrowserNonSetupMenus(
            tool_library_browser::drive_browser_unsuppress_keepout(app, ctx)?,
        )),
        GuiR3Request::BrowserDuplicateKeepout => Ok(GuiR3Outcome::BrowserNonSetupMenus(
            tool_library_browser::drive_browser_duplicate_keepout(app, ctx)?,
        )),
        GuiR3Request::BrowserDeleteDuplicatedKeepout => Ok(GuiR3Outcome::BrowserNonSetupMenus(
            tool_library_browser::drive_browser_delete_duplicated_keepout(app, ctx)?,
        )),
        GuiR3Request::BrowserSetupMenuCategory { category } => {
            Ok(GuiR3Outcome::BrowserSetupOpsFixtureMenus(
                tool_library_browser::drive_browser_setup_category(app, ctx, category)?,
            ))
        }
        GuiR3Request::BrowserDuplicateSetup => Ok(GuiR3Outcome::BrowserSetupOpsFixtureMenus(
            tool_library_browser::drive_browser_duplicate_setup(app, ctx)?,
        )),
        GuiR3Request::BrowserDeleteDuplicatedSetup => {
            Ok(GuiR3Outcome::BrowserSetupOpsFixtureMenus(
                tool_library_browser::drive_browser_delete_duplicated_setup(app, ctx)?,
            ))
        }
        GuiR3Request::BrowserHideAndSuppressOperation => {
            Ok(GuiR3Outcome::BrowserSetupOpsFixtureMenus(
                tool_library_browser::drive_browser_hide_and_suppress_operation(app, ctx)?,
            ))
        }
        GuiR3Request::BrowserShowAndUnsuppressOperation => {
            Ok(GuiR3Outcome::BrowserSetupOpsFixtureMenus(
                tool_library_browser::drive_browser_show_and_unsuppress_operation(app, ctx)?,
            ))
        }
        GuiR3Request::BrowserDuplicateOperation => Ok(GuiR3Outcome::BrowserSetupOpsFixtureMenus(
            tool_library_browser::drive_browser_duplicate_operation(app, ctx)?,
        )),
        GuiR3Request::BrowserDeleteDuplicatedOperation => {
            Ok(GuiR3Outcome::BrowserSetupOpsFixtureMenus(
                tool_library_browser::drive_browser_delete_duplicated_operation(app, ctx)?,
            ))
        }
        GuiR3Request::BrowserSuppressFixture => Ok(GuiR3Outcome::BrowserSetupOpsFixtureMenus(
            tool_library_browser::drive_browser_suppress_fixture(app, ctx)?,
        )),
        GuiR3Request::BrowserUnsuppressFixture => Ok(GuiR3Outcome::BrowserSetupOpsFixtureMenus(
            tool_library_browser::drive_browser_unsuppress_fixture(app, ctx)?,
        )),
        GuiR3Request::BrowserDuplicateFixture => Ok(GuiR3Outcome::BrowserSetupOpsFixtureMenus(
            tool_library_browser::drive_browser_duplicate_fixture(app, ctx)?,
        )),
        GuiR3Request::BrowserDeleteDuplicatedFixture => {
            Ok(GuiR3Outcome::BrowserSetupOpsFixtureMenus(
                tool_library_browser::drive_browser_delete_duplicated_fixture(app, ctx)?,
            ))
        }
        GuiR3Request::BrowserDeleteDuplicatedFixtureForUndo => {
            Ok(GuiR3Outcome::BrowserSetupOpsFixtureMenus(
                tool_library_browser::drive_browser_delete_duplicated_fixture_for_undo(app, ctx)?,
            ))
        }
    }
}
