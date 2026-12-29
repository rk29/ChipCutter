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
    driver::{GuiInspectorCoverageOutcome, GuiInspectorCoverageRequest},
    registry::StepError,
};

/// Dispatches a Wave 2.5 Remediation `p45-r3` GUI request against the active headless
/// [`ChipCutterApp`] and [`egui::Context`].
pub(crate) fn drive_gui_r3_impl(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    req: GuiInspectorCoverageRequest,
) -> Result<GuiInspectorCoverageOutcome, StepError> {
    match req {
        // ── Feature 1: Setup Inspector ───────────────────────────────────────────────────────────
        GuiInspectorCoverageRequest::PrepareMultiSetupSolidWorkspace { suffix } => {
            setup_inspector::prepare_multi_setup_solid_workspace(app, suffix)?;
            Ok(GuiInspectorCoverageOutcome::Prepared)
        }
        GuiInspectorCoverageRequest::PreparePure2dStockWorkspace { suffix } => {
            setup_inspector::prepare_pure2d_stock_workspace(app, suffix)?;
            Ok(GuiInspectorCoverageOutcome::Prepared)
        }
        GuiInspectorCoverageRequest::SetupStockConfigureMode { mode } => {
            Ok(GuiInspectorCoverageOutcome::SetupStockStep(
                setup_inspector::configure_raw_stock_mode(app, ctx, mode)?,
            ))
        }
        GuiInspectorCoverageRequest::SetupStockEnableCarryoverOnly => {
            Ok(GuiInspectorCoverageOutcome::SetupStockStep(
                setup_inspector::enable_setup2_stock_carryover_only(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::SetupStockInspectPure2d => {
            Ok(GuiInspectorCoverageOutcome::SetupStockStep(
                setup_inspector::inspect_pure2d_stock_views(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::PrepareMultiBodyPlateLegacyPoseWorkspace { suffix } => {
            setup_inspector::prepare_multibody_plate_legacy_workspace(app, suffix)?;
            Ok(GuiInspectorCoverageOutcome::Prepared)
        }
        GuiInspectorCoverageRequest::SetupWcsResetTargetBodies => {
            Ok(GuiInspectorCoverageOutcome::SetupWcsOrientation(
                setup_inspector::reset_wcs_target_bodies(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::SetupWcsMigrateLegacyPose => {
            Ok(GuiInspectorCoverageOutcome::SetupWcsOrientation(
                setup_inspector::migrate_wcs_legacy_pose(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::SetupWcsClearLegacyPose => {
            Ok(GuiInspectorCoverageOutcome::SetupWcsOrientation(
                setup_inspector::clear_wcs_legacy_pose(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::SetupWcsApplyQuickPosePresets => {
            Ok(GuiInspectorCoverageOutcome::SetupWcsOrientation(
                setup_inspector::apply_wcs_quick_pose_presets(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::SetupWcsSlotAndModelXyz => {
            Ok(GuiInspectorCoverageOutcome::SetupWcsOrientation(
                setup_inspector::configure_wcs_slot_and_model_xyz(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::SetupWcsSelectZxMode => {
            Ok(GuiInspectorCoverageOutcome::SetupWcsOrientation(
                setup_inspector::configure_wcs_select_zx_mode(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::SetupWcsSelectXyAndSetFineRot => {
            Ok(GuiInspectorCoverageOutcome::SetupWcsOrientation(
                setup_inspector::configure_wcs_select_xy_and_set_fine_rot(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::SetupWcsResetFineRot => {
            Ok(GuiInspectorCoverageOutcome::SetupWcsOrientation(
                setup_inspector::reset_wcs_fine_rot(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::SetupWcsSwitchOriginSource { source } => {
            Ok(GuiInspectorCoverageOutcome::SetupWcsOriginStep(
                setup_inspector::configure_wcs_origin_source(app, ctx, source)?,
            ))
        }
        GuiInspectorCoverageRequest::PrepareSingleSolidSetupWorkspace { suffix } => {
            setup_inspector::prepare_single_solid_setup_workspace(app, suffix)?;
            Ok(GuiInspectorCoverageOutcome::Prepared)
        }
        GuiInspectorCoverageRequest::SetupFixturesCatalogFamily { fixture } => {
            Ok(GuiInspectorCoverageOutcome::SetupFixturesCatalog(
                setup_inspector::configure_fixture_catalog_family(app, ctx, fixture)?,
            ))
        }
        GuiInspectorCoverageRequest::SetupFixturesToggleDisplayAndAvoidance => {
            Ok(GuiInspectorCoverageOutcome::SetupFixturesCatalog(
                setup_inspector::toggle_fixtures_display_and_avoidance(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::SetupFixturesSeedStandard => {
            setup_inspector::seed_standard_fixtures(app, ctx)?;
            Ok(GuiInspectorCoverageOutcome::Prepared)
        }
        GuiInspectorCoverageRequest::SetupFixturesDuplicateRow => {
            Ok(GuiInspectorCoverageOutcome::SetupFixturesCatalog(
                setup_inspector::duplicate_fixture_row(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::SetupFixturesDeleteDuplicatedRow => {
            Ok(GuiInspectorCoverageOutcome::SetupFixturesCatalog(
                setup_inspector::delete_duplicated_fixture_row(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::SetupRotaryAlignControls => {
            Ok(GuiInspectorCoverageOutcome::SetupFixturesCatalog(
                setup_inspector::align_setup_rotary_tab(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::SetupHeightsInspectTab => {
            Ok(GuiInspectorCoverageOutcome::SetupFixturesCatalog(
                setup_inspector::inspect_setup_heights_tab(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::SetupFixturePlatePresetsAndGrid => {
            Ok(GuiInspectorCoverageOutcome::SetupFixturePlate(
                setup_inspector::configure_fixture_plate_presets_and_grid(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::SetupFixturePlateAddSmw => {
            setup_inspector::add_smw_fixture_plate_precondition(app, ctx)?;
            Ok(GuiInspectorCoverageOutcome::Prepared)
        }
        GuiInspectorCoverageRequest::SetupFixturePlateMountPinsAndRefDatum => {
            Ok(GuiInspectorCoverageOutcome::SetupFixturePlate(
                setup_inspector::mount_fixture_plate_pins_and_ref_datum(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::SetupFixturePlateSeedInvalidPin => {
            setup_inspector::seed_invalid_fixture_plate_pin(app, ctx)?;
            Ok(GuiInspectorCoverageOutcome::Prepared)
        }
        GuiInspectorCoverageRequest::SetupFixturePlateSnapInvalidPin => {
            Ok(GuiInspectorCoverageOutcome::SetupFixturePlate(
                setup_inspector::snap_invalid_fixture_plate_pin(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::SetupFixturePlateDeletePin2 => {
            Ok(GuiInspectorCoverageOutcome::SetupFixturePlate(
                setup_inspector::delete_fixture_plate_pin2(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::SetupFixturePlateMountRotateSnapClamps => {
            Ok(GuiInspectorCoverageOutcome::SetupFixturePlate(
                setup_inspector::mount_rotate_snap_fixture_plate_clamps(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::SetupFixturePlateDeleteClamp2 => {
            Ok(GuiInspectorCoverageOutcome::SetupFixturePlate(
                setup_inspector::delete_fixture_plate_clamp2(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::PrepareMultiPartSetupWorkspace { suffix } => {
            setup_inspector::prepare_multipart_setup_workspace(app, suffix)?;
            Ok(GuiInspectorCoverageOutcome::Prepared)
        }
        GuiInspectorCoverageRequest::SetupMultiPartExcludeBeta => {
            Ok(GuiInspectorCoverageOutcome::SetupMultiPart(
                setup_inspector::exclude_multipart_beta(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::SetupMultiPartReincludeBeta => {
            Ok(GuiInspectorCoverageOutcome::SetupMultiPart(
                setup_inspector::reinclude_multipart_beta(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::SetupMultiPartArrangeXy => {
            Ok(GuiInspectorCoverageOutcome::SetupMultiPart(
                setup_inspector::arrange_multipart_xy(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::SetupMultiPartGizmoMove => {
            Ok(GuiInspectorCoverageOutcome::SetupMultiPart(
                setup_inspector::activate_multipart_gizmo_move(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::SetupMultiPartGizmoRotate => {
            Ok(GuiInspectorCoverageOutcome::SetupMultiPart(
                setup_inspector::activate_multipart_gizmo_rotate(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::SetupMultiPartGizmoOff => {
            Ok(GuiInspectorCoverageOutcome::SetupMultiPart(
                setup_inspector::disable_multipart_gizmo(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::SetupMultiPartApplyPresets => {
            Ok(GuiInspectorCoverageOutcome::SetupMultiPart(
                setup_inspector::apply_multipart_orientation_presets(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::SetupMultiPartResetPlacement => {
            Ok(GuiInspectorCoverageOutcome::SetupMultiPart(
                setup_inspector::reset_multipart_placement(app, ctx)?,
            ))
        }

        // ── Feature 2: Operation Inspector ───────────────────────────────────────────────────────
        GuiInspectorCoverageRequest::PrepareOpToolLibraryWorkspace { suffix } => {
            operation_inspector::prepare_op_tool_library_workspace(app, suffix)?;
            Ok(GuiInspectorCoverageOutcome::Prepared)
        }
        GuiInspectorCoverageRequest::OpToolTabInspectEmpty => {
            Ok(GuiInspectorCoverageOutcome::OpToolTab(
                operation_inspector::drive_op_tool_inspect_empty(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::OpToolTabSelectIncompatible => {
            Ok(GuiInspectorCoverageOutcome::OpToolTab(
                operation_inspector::drive_op_tool_select_incompatible(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::OpToolTabAssignCompatible => {
            Ok(GuiInspectorCoverageOutcome::OpToolTab(
                operation_inspector::drive_op_tool_assign_compatible(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::OpToolTabSelectMismatchedPreset => {
            Ok(GuiInspectorCoverageOutcome::OpToolTab(
                operation_inspector::drive_op_tool_select_mismatched_preset(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::OpToolTabUseDerivedPreset => {
            Ok(GuiInspectorCoverageOutcome::OpToolTab(
                operation_inspector::drive_op_tool_use_derived_preset(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::OpToolTabSaveDerivedPreset => {
            Ok(GuiInspectorCoverageOutcome::OpToolTab(
                operation_inspector::drive_op_tool_save_derived_preset(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::OpToolTabEditCoupledFeeds => {
            Ok(GuiInspectorCoverageOutcome::OpToolTab(
                operation_inspector::drive_op_tool_edit_coupled_feeds(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::OpToolTabResetOverrides => {
            Ok(GuiInspectorCoverageOutcome::OpToolTab(
                operation_inspector::drive_op_tool_reset_overrides(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::PrepareOpGeometryBoundariesWorkspace { suffix } => {
            operation_inspector::prepare_op_geometry_boundaries_workspace(app, suffix)?;
            Ok(GuiInspectorCoverageOutcome::Prepared)
        }
        GuiInspectorCoverageRequest::OpGeometry3dBoundaries => {
            Ok(GuiInspectorCoverageOutcome::OpGeometry(
                operation_inspector::drive_op_geometry_3d_boundaries(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::OpGeometryRotaryWindow => {
            Ok(GuiInspectorCoverageOutcome::OpGeometry(
                operation_inspector::drive_op_geometry_rotary_window(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::OpGeometryPocketContourAndQuickAdd => {
            Ok(GuiInspectorCoverageOutcome::OpGeometry(
                operation_inspector::drive_op_geometry_pocket_contour_and_quick_add(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::OpGeometryClearSelections => {
            Ok(GuiInspectorCoverageOutcome::OpGeometry(
                operation_inspector::drive_op_geometry_clear_selections(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::OpGeometryCreateSharedAvoid => {
            Ok(GuiInspectorCoverageOutcome::OpGeometry(
                operation_inspector::drive_op_geometry_create_shared_avoid(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::OpGeometryEnableAvoidAllFixtures => {
            Ok(GuiInspectorCoverageOutcome::OpGeometry(
                operation_inspector::drive_op_geometry_enable_avoid_all_fixtures(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::OpGeometryDetachSharedAvoid => {
            Ok(GuiInspectorCoverageOutcome::OpGeometry(
                operation_inspector::drive_op_geometry_detach_shared_avoid(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::PrepareOpPasses25dWorkspace { suffix } => {
            operation_inspector::prepare_op_passes_25d_workspace(app, suffix)?;
            Ok(GuiInspectorCoverageOutcome::Prepared)
        }
        GuiInspectorCoverageRequest::OpPasses25dSingleStrategy { strategy } => {
            Ok(GuiInspectorCoverageOutcome::OpPasses25d(
                operation_inspector::drive_op_passes_25d_strategy(app, ctx, strategy)?,
            ))
        }
        GuiInspectorCoverageRequest::PrepareOpPasses3dRotaryHeightsLinkingWorkspace { suffix } => {
            operation_inspector::prepare_op_passes_3d_rotary_workspace(app, suffix)?;
            Ok(GuiInspectorCoverageOutcome::Prepared)
        }
        GuiInspectorCoverageRequest::OpPasses3dAndRotary => {
            Ok(GuiInspectorCoverageOutcome::OpPasses3dHeightsLinking(
                operation_inspector::drive_op_passes_3d_and_rotary(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::OpHeightsPlanesAndBanners => {
            Ok(GuiInspectorCoverageOutcome::OpPasses3dHeightsLinking(
                operation_inspector::drive_op_heights_planes_and_banners(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::OpLinkingRetractEntryAndLeads => {
            Ok(GuiInspectorCoverageOutcome::OpPasses3dHeightsLinking(
                operation_inspector::drive_op_linking_retract_entry_and_leads(app, ctx)?,
            ))
        }

        // ── Feature 3: Tool Library & Browser Context Menus ──────────────────────────────────────
        GuiInspectorCoverageRequest::ToolLibraryCustomAndAllProfiles => {
            Ok(GuiInspectorCoverageOutcome::ToolLibraryProfiles(
                tool_library_browser::drive_tool_library_custom_and_profiles(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::ToolLibraryUndercutTemplates => {
            Ok(GuiInspectorCoverageOutcome::ToolLibraryProfiles(
                tool_library_browser::drive_tool_library_undercut_templates(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::PrepareInUseCustomCutterWorkspace { suffix } => {
            tool_library_browser::prepare_in_use_custom_cutter_workspace(app, suffix)?;
            Ok(GuiInspectorCoverageOutcome::Prepared)
        }
        GuiInspectorCoverageRequest::ToolLibrarySwitchScope { scope } => {
            Ok(GuiInspectorCoverageOutcome::ToolLibraryScopeSwitched(
                tool_library_browser::drive_tool_library_switch_scope(app, ctx, scope)?,
            ))
        }
        GuiInspectorCoverageRequest::ToolLibrarySearchUnmatched => {
            Ok(GuiInspectorCoverageOutcome::ToolLibraryFiltersAndGuard(
                tool_library_browser::drive_tool_library_search_unmatched(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::ToolLibraryClearSearchFilter => {
            Ok(GuiInspectorCoverageOutcome::ToolLibraryFiltersAndGuard(
                tool_library_browser::drive_tool_library_clear_search_filter(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::ToolLibrarySwitchMachineScope => {
            Ok(GuiInspectorCoverageOutcome::ToolLibraryFiltersAndGuard(
                tool_library_browser::drive_tool_library_switch_machine_scope(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::ToolLibraryCloneBuiltin => {
            Ok(GuiInspectorCoverageOutcome::ToolLibraryFiltersAndGuard(
                tool_library_browser::drive_tool_library_clone_builtin(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::ToolLibraryDuplicateSelected => {
            Ok(GuiInspectorCoverageOutcome::ToolLibraryFiltersAndGuard(
                tool_library_browser::drive_tool_library_duplicate_selected(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::ToolLibraryAddGenerateEditPresets => {
            Ok(GuiInspectorCoverageOutcome::ToolLibraryFiltersAndGuard(
                tool_library_browser::drive_tool_library_add_generate_edit_presets(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::ToolLibraryDeletePreset => {
            Ok(GuiInspectorCoverageOutcome::ToolLibraryFiltersAndGuard(
                tool_library_browser::drive_tool_library_delete_preset(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::ToolLibraryPrepareSyncedInUseCutter => {
            tool_library_browser::prepare_synced_in_use_cutter_precondition(app, ctx)?;
            Ok(GuiInspectorCoverageOutcome::Prepared)
        }
        GuiInspectorCoverageRequest::ToolLibraryCancelInUseDelete => {
            Ok(GuiInspectorCoverageOutcome::ToolLibraryFiltersAndGuard(
                tool_library_browser::drive_tool_library_cancel_in_use_delete(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::ToolLibraryConfirmInUseDelete => {
            Ok(GuiInspectorCoverageOutcome::ToolLibraryFiltersAndGuard(
                tool_library_browser::drive_tool_library_confirm_in_use_delete(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::PrepareFullBrowserHierarchyWorkspace { suffix } => {
            tool_library_browser::prepare_full_browser_hierarchy_workspace(app, suffix)?;
            Ok(GuiInspectorCoverageOutcome::Prepared)
        }
        GuiInspectorCoverageRequest::BrowserNonSetupMenuCategory { category } => {
            Ok(GuiInspectorCoverageOutcome::BrowserNonSetupMenus(
                tool_library_browser::drive_browser_non_setup_category(app, ctx, category)?,
            ))
        }
        GuiInspectorCoverageRequest::BrowserDeleteSketchEntity => {
            Ok(GuiInspectorCoverageOutcome::BrowserNonSetupMenus(
                tool_library_browser::drive_browser_delete_sketch_entity(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::BrowserHideSketch => {
            Ok(GuiInspectorCoverageOutcome::BrowserNonSetupMenus(
                tool_library_browser::drive_browser_hide_sketch(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::BrowserShowSketch => {
            Ok(GuiInspectorCoverageOutcome::BrowserNonSetupMenus(
                tool_library_browser::drive_browser_show_sketch(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::BrowserDuplicateSketch => {
            Ok(GuiInspectorCoverageOutcome::BrowserNonSetupMenus(
                tool_library_browser::drive_browser_duplicate_sketch(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::BrowserDeleteDuplicatedSketch => {
            Ok(GuiInspectorCoverageOutcome::BrowserNonSetupMenus(
                tool_library_browser::drive_browser_delete_duplicated_sketch(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::BrowserSuppressKeepout => {
            Ok(GuiInspectorCoverageOutcome::BrowserNonSetupMenus(
                tool_library_browser::drive_browser_suppress_keepout(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::BrowserUnsuppressKeepout => {
            Ok(GuiInspectorCoverageOutcome::BrowserNonSetupMenus(
                tool_library_browser::drive_browser_unsuppress_keepout(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::BrowserDuplicateKeepout => {
            Ok(GuiInspectorCoverageOutcome::BrowserNonSetupMenus(
                tool_library_browser::drive_browser_duplicate_keepout(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::BrowserDeleteDuplicatedKeepout => {
            Ok(GuiInspectorCoverageOutcome::BrowserNonSetupMenus(
                tool_library_browser::drive_browser_delete_duplicated_keepout(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::BrowserSetupMenuCategory { category } => {
            Ok(GuiInspectorCoverageOutcome::BrowserSetupOpsFixtureMenus(
                tool_library_browser::drive_browser_setup_category(app, ctx, category)?,
            ))
        }
        GuiInspectorCoverageRequest::BrowserDuplicateSetup => {
            Ok(GuiInspectorCoverageOutcome::BrowserSetupOpsFixtureMenus(
                tool_library_browser::drive_browser_duplicate_setup(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::BrowserDeleteDuplicatedSetup => {
            Ok(GuiInspectorCoverageOutcome::BrowserSetupOpsFixtureMenus(
                tool_library_browser::drive_browser_delete_duplicated_setup(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::BrowserHideAndSuppressOperation => {
            Ok(GuiInspectorCoverageOutcome::BrowserSetupOpsFixtureMenus(
                tool_library_browser::drive_browser_hide_and_suppress_operation(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::BrowserShowAndUnsuppressOperation => {
            Ok(GuiInspectorCoverageOutcome::BrowserSetupOpsFixtureMenus(
                tool_library_browser::drive_browser_show_and_unsuppress_operation(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::BrowserDuplicateOperation => {
            Ok(GuiInspectorCoverageOutcome::BrowserSetupOpsFixtureMenus(
                tool_library_browser::drive_browser_duplicate_operation(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::BrowserDeleteDuplicatedOperation => {
            Ok(GuiInspectorCoverageOutcome::BrowserSetupOpsFixtureMenus(
                tool_library_browser::drive_browser_delete_duplicated_operation(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::BrowserSuppressFixture => {
            Ok(GuiInspectorCoverageOutcome::BrowserSetupOpsFixtureMenus(
                tool_library_browser::drive_browser_suppress_fixture(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::BrowserUnsuppressFixture => {
            Ok(GuiInspectorCoverageOutcome::BrowserSetupOpsFixtureMenus(
                tool_library_browser::drive_browser_unsuppress_fixture(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::BrowserDuplicateFixture => {
            Ok(GuiInspectorCoverageOutcome::BrowserSetupOpsFixtureMenus(
                tool_library_browser::drive_browser_duplicate_fixture(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::BrowserDeleteDuplicatedFixture => {
            Ok(GuiInspectorCoverageOutcome::BrowserSetupOpsFixtureMenus(
                tool_library_browser::drive_browser_delete_duplicated_fixture(app, ctx)?,
            ))
        }
        GuiInspectorCoverageRequest::BrowserDeleteDuplicatedFixtureForUndo => {
            Ok(GuiInspectorCoverageOutcome::BrowserSetupOpsFixtureMenus(
                tool_library_browser::drive_browser_delete_duplicated_fixture_for_undo(app, ctx)?,
            ))
        }
    }
}
