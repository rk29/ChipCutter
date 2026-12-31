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
pub(crate) mod ui_helpers;

use chip_gui::app::ChipCutterApp;

use crate::{
    driver::{GuiInspectorCoverageOutcome as O, GuiInspectorCoverageRequest as R},
    registry::StepError,
};

macro_rules! dispatch_r3 {
    ($app:expr, $ctx:expr, $req:expr; {
        $( $pat:pat => $body:expr, )*
    }) => {
        match $req {
            $( $pat => $body, )*
        }
    };
}

/// Dispatches a Wave 2.5 Remediation `p45-r3` GUI request against the active headless
/// [`ChipCutterApp`] and [`egui::Context`].
pub(crate) fn drive_gui_r3_impl(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    req: R,
) -> Result<O, StepError> {
    use operation_inspector as op;
    use setup_inspector as setup;
    use tool_library_browser as tlb;
    dispatch_r3!(app, ctx, req; {
        // ── Feature 1: Setup Inspector ───────────────────────────────────────────────────────
        R::PrepareMultiSetupSolidWorkspace { suffix } => { setup::prepare_multi_setup_solid_workspace(app, suffix)?; Ok(O::Prepared) },
        R::PreparePure2dStockWorkspace { suffix } => { setup::prepare_pure2d_stock_workspace(app, suffix)?; Ok(O::Prepared) },
        R::SetupStockConfigureMode { mode } => Ok(O::SetupStockStep(setup::configure_raw_stock_mode(app, ctx, mode)?)),
        R::SetupStockEnableCarryoverOnly => Ok(O::SetupStockStep(setup::enable_setup2_stock_carryover_only(app, ctx)?)),
        R::SetupStockInspectPure2d => Ok(O::SetupStockStep(setup::inspect_pure2d_stock_views(app, ctx)?)),
        R::PrepareMultiBodyPlateLegacyPoseWorkspace { suffix } => { setup::prepare_multibody_plate_legacy_workspace(app, suffix)?; Ok(O::Prepared) },
        R::SetupWcsResetTargetBodies => Ok(O::SetupWcsOrientation(setup::reset_wcs_target_bodies(app, ctx)?)),
        R::SetupWcsMigrateLegacyPose => Ok(O::SetupWcsOrientation(setup::migrate_wcs_legacy_pose(app, ctx)?)),
        R::SetupWcsClearLegacyPose => Ok(O::SetupWcsOrientation(setup::clear_wcs_legacy_pose(app, ctx)?)),
        R::SetupWcsApplyQuickPosePresets => Ok(O::SetupWcsOrientation(setup::apply_wcs_quick_pose_presets(app, ctx)?)),
        R::SetupWcsSlotAndModelXyz => Ok(O::SetupWcsOrientation(setup::configure_wcs_slot_and_model_xyz(app, ctx)?)),
        R::SetupWcsSelectZxMode => Ok(O::SetupWcsOrientation(setup::configure_wcs_select_zx_mode(app, ctx)?)),
        R::SetupWcsSelectXyAndSetFineRot => Ok(O::SetupWcsOrientation(setup::configure_wcs_select_xy_and_set_fine_rot(app, ctx)?)),
        R::SetupWcsResetFineRot => Ok(O::SetupWcsOrientation(setup::reset_wcs_fine_rot(app, ctx)?)),
        R::SetupWcsSwitchOriginSource { source } => Ok(O::SetupWcsOriginStep(setup::configure_wcs_origin_source(app, ctx, source)?)),
        R::PrepareSingleSolidSetupWorkspace { suffix } => { setup::prepare_single_solid_setup_workspace(app, suffix)?; Ok(O::Prepared) },
        R::SetupFixturesCatalogFamily { fixture } => Ok(O::SetupFixturesCatalog(setup::configure_fixture_catalog_family(app, ctx, fixture)?)),
        R::SetupFixturesToggleDisplayAndAvoidance => Ok(O::SetupFixturesCatalog(setup::toggle_fixtures_display_and_avoidance(app, ctx)?)),
        R::SetupFixturesSeedStandard => { setup::seed_standard_fixtures(app, ctx)?; Ok(O::Prepared) },
        R::SetupFixturesDuplicateRow => Ok(O::SetupFixturesCatalog(setup::duplicate_fixture_row(app, ctx)?)),
        R::SetupFixturesDeleteDuplicatedRow => Ok(O::SetupFixturesCatalog(setup::delete_duplicated_fixture_row(app, ctx)?)),
        R::SetupRotaryAlignControls => Ok(O::SetupFixturesCatalog(setup::align_setup_rotary_tab(app, ctx)?)),
        R::SetupHeightsInspectTab => Ok(O::SetupFixturesCatalog(setup::inspect_setup_heights_tab(app, ctx)?)),
        R::SetupFixturePlatePresetsAndGrid => Ok(O::SetupFixturePlate(setup::configure_fixture_plate_presets_and_grid(app, ctx)?)),
        R::SetupFixturePlateAddSmw => { setup::add_smw_fixture_plate_precondition(app, ctx)?; Ok(O::Prepared) },
        R::SetupFixturePlateMountPinsAndRefDatum => Ok(O::SetupFixturePlate(setup::mount_fixture_plate_pins_and_ref_datum(app, ctx)?)),
        R::SetupFixturePlateSeedInvalidPin => { setup::seed_invalid_fixture_plate_pin(app, ctx)?; Ok(O::Prepared) },
        R::SetupFixturePlateSnapInvalidPin => Ok(O::SetupFixturePlate(setup::snap_invalid_fixture_plate_pin(app, ctx)?)),
        R::SetupFixturePlateDeletePin2 => Ok(O::SetupFixturePlate(setup::delete_fixture_plate_pin2(app, ctx)?)),
        R::SetupFixturePlateMountRotateSnapClamps => Ok(O::SetupFixturePlate(setup::mount_rotate_snap_fixture_plate_clamps(app, ctx)?)),
        R::SetupFixturePlateDeleteClamp2 => Ok(O::SetupFixturePlate(setup::delete_fixture_plate_clamp2(app, ctx)?)),
        R::PrepareMultiPartSetupWorkspace { suffix } => { setup::prepare_multipart_setup_workspace(app, suffix)?; Ok(O::Prepared) },
        R::SetupMultiPartExcludeBeta => Ok(O::SetupMultiPart(setup::exclude_multipart_beta(app, ctx)?)),
        R::SetupMultiPartReincludeBeta => Ok(O::SetupMultiPart(setup::reinclude_multipart_beta(app, ctx)?)),
        R::SetupMultiPartArrangeXy => Ok(O::SetupMultiPart(setup::arrange_multipart_xy(app, ctx)?)),
        R::SetupMultiPartGizmoMove => Ok(O::SetupMultiPart(setup::activate_multipart_gizmo_move(app, ctx)?)),
        R::SetupMultiPartGizmoRotate => Ok(O::SetupMultiPart(setup::activate_multipart_gizmo_rotate(app, ctx)?)),
        R::SetupMultiPartGizmoOff => Ok(O::SetupMultiPart(setup::disable_multipart_gizmo(app, ctx)?)),
        R::SetupMultiPartApplyPresets => Ok(O::SetupMultiPart(setup::apply_multipart_orientation_presets(app, ctx)?)),
        R::SetupMultiPartResetPlacement => Ok(O::SetupMultiPart(setup::reset_multipart_placement(app, ctx)?)),
        // ── Feature 2: Operation Inspector ───────────────────────────────────────────────────
        R::PrepareOpToolLibraryWorkspace { suffix } => { op::prepare_op_tool_library_workspace(app, suffix)?; Ok(O::Prepared) },
        R::OpToolTabInspectEmpty => Ok(O::OpToolTab(op::drive_op_tool_inspect_empty(app, ctx)?)),
        R::OpToolTabSelectIncompatible => Ok(O::OpToolTab(op::drive_op_tool_select_incompatible(app, ctx)?)),
        R::OpToolTabAssignCompatible => Ok(O::OpToolTab(op::drive_op_tool_assign_compatible(app, ctx)?)),
        R::OpToolTabSelectMismatchedPreset => Ok(O::OpToolTab(op::drive_op_tool_select_mismatched_preset(app, ctx)?)),
        R::OpToolTabUseDerivedPreset => Ok(O::OpToolTab(op::drive_op_tool_use_derived_preset(app, ctx)?)),
        R::OpToolTabSaveDerivedPreset => Ok(O::OpToolTab(op::drive_op_tool_save_derived_preset(app, ctx)?)),
        R::OpToolTabEditCoupledFeeds => Ok(O::OpToolTab(op::drive_op_tool_edit_coupled_feeds(app, ctx)?)),
        R::OpToolTabResetOverrides => Ok(O::OpToolTab(op::drive_op_tool_reset_overrides(app, ctx)?)),
        R::PrepareOpGeometryBoundariesWorkspace { suffix } => { op::prepare_op_geometry_boundaries_workspace(app, suffix)?; Ok(O::Prepared) },
        R::OpGeometry3dBoundaries => Ok(O::OpGeometry(op::drive_op_geometry_3d_boundaries(app, ctx)?)),
        R::OpGeometryRotaryWindow => Ok(O::OpGeometry(op::drive_op_geometry_rotary_window(app, ctx)?)),
        R::OpGeometryPocketContourAndQuickAdd => Ok(O::OpGeometry(op::drive_op_geometry_pocket_contour_and_quick_add(app, ctx)?)),
        R::OpGeometryClearSelections => Ok(O::OpGeometry(op::drive_op_geometry_clear_selections(app, ctx)?)),
        R::OpGeometryCreateSharedAvoid => Ok(O::OpGeometry(op::drive_op_geometry_create_shared_avoid(app, ctx)?)),
        R::OpGeometryEnableAvoidAllFixtures => Ok(O::OpGeometry(op::drive_op_geometry_enable_avoid_all_fixtures(app, ctx)?)),
        R::OpGeometryDetachSharedAvoid => Ok(O::OpGeometry(op::drive_op_geometry_detach_shared_avoid(app, ctx)?)),
        R::PrepareOpPasses25dWorkspace { suffix } => { op::prepare_op_passes_25d_workspace(app, suffix)?; Ok(O::Prepared) },
        R::OpPasses25dSingleStrategy { strategy } => Ok(O::OpPasses25d(op::drive_op_passes_25d_strategy(app, ctx, strategy)?)),
        R::PrepareOpPasses3dRotaryHeightsLinkingWorkspace { suffix } => { op::prepare_op_passes_3d_rotary_workspace(app, suffix)?; Ok(O::Prepared) },
        R::OpPasses3dAndRotary => Ok(O::OpPasses3dHeightsLinking(op::drive_op_passes_3d_and_rotary(app, ctx)?)),
        R::OpHeightsPlanesAndBanners => Ok(O::OpPasses3dHeightsLinking(op::drive_op_heights_planes_and_banners(app, ctx)?)),
        R::OpLinkingRetractEntryAndLeads => Ok(O::OpPasses3dHeightsLinking(op::drive_op_linking_retract_entry_and_leads(app, ctx)?)),
        // ── Feature 3: Tool Library & Browser Context Menus ──────────────────────────────────
        R::ToolLibraryCustomAndAllProfiles => Ok(O::ToolLibraryProfiles(tlb::drive_tool_library_custom_and_profiles(app, ctx)?)),
        R::ToolLibraryUndercutTemplates => Ok(O::ToolLibraryProfiles(tlb::drive_tool_library_undercut_templates(app, ctx)?)),
        R::PrepareInUseCustomCutterWorkspace { suffix } => { tlb::prepare_in_use_custom_cutter_workspace(app, suffix)?; Ok(O::Prepared) },
        R::ToolLibrarySwitchScope { scope } => Ok(O::ToolLibraryScopeSwitched(tlb::drive_tool_library_switch_scope(app, ctx, scope)?)),
        R::ToolLibrarySearchUnmatched => Ok(O::ToolLibraryFiltersAndGuard(tlb::drive_tool_library_search_unmatched(app, ctx)?)),
        R::ToolLibraryClearSearchFilter => Ok(O::ToolLibraryFiltersAndGuard(tlb::drive_tool_library_clear_search_filter(app, ctx)?)),
        R::ToolLibrarySwitchMachineScope => Ok(O::ToolLibraryFiltersAndGuard(tlb::drive_tool_library_switch_machine_scope(app, ctx)?)),
        R::ToolLibraryCloneBuiltin => Ok(O::ToolLibraryFiltersAndGuard(tlb::drive_tool_library_clone_builtin(app, ctx)?)),
        R::ToolLibraryDuplicateSelected => Ok(O::ToolLibraryFiltersAndGuard(tlb::drive_tool_library_duplicate_selected(app, ctx)?)),
        R::ToolLibraryAddGenerateEditPresets => Ok(O::ToolLibraryFiltersAndGuard(tlb::drive_tool_library_add_generate_edit_presets(app, ctx)?)),
        R::ToolLibraryDeletePreset => Ok(O::ToolLibraryFiltersAndGuard(tlb::drive_tool_library_delete_preset(app, ctx)?)),
        R::ToolLibraryPrepareSyncedInUseCutter => { tlb::prepare_synced_in_use_cutter_precondition(app, ctx)?; Ok(O::Prepared) },
        R::ToolLibraryCancelInUseDelete => Ok(O::ToolLibraryFiltersAndGuard(tlb::drive_tool_library_cancel_in_use_delete(app, ctx)?)),
        R::ToolLibraryConfirmInUseDelete => Ok(O::ToolLibraryFiltersAndGuard(tlb::drive_tool_library_confirm_in_use_delete(app, ctx)?)),
        R::PrepareFullBrowserHierarchyWorkspace { suffix } => { tlb::prepare_full_browser_hierarchy_workspace(app, suffix)?; Ok(O::Prepared) },
        R::BrowserNonSetupMenuCategory { category } => Ok(O::BrowserNonSetupMenus(tlb::drive_browser_non_setup_category(app, ctx, category)?)),
        R::BrowserDeleteSketchEntity => Ok(O::BrowserNonSetupMenus(tlb::browser_non_setup_action(app, ctx, "browser_del_entity", "HoleCircB", "Delete", Some(|p| p.sketches[0].entities.len()))?)),
        R::BrowserHideSketch => Ok(O::BrowserNonSetupMenus(tlb::browser_non_setup_action(app, ctx, "browser_hide_sketch", "LayoutSketchA", "Hide", None)?)),
        R::BrowserShowSketch => Ok(O::BrowserNonSetupMenus(tlb::browser_non_setup_action(app, ctx, "browser_show_sketch", "LayoutSketchA", "Show", None)?)),
        R::BrowserDuplicateSketch => Ok(O::BrowserNonSetupMenus(tlb::browser_non_setup_action(app, ctx, "browser_dup_sketch", "LayoutSketchA", "Duplicate", Some(|p| p.sketches.len()))?)),
        R::BrowserDeleteDuplicatedSketch => Ok(O::BrowserNonSetupMenus(tlb::browser_non_setup_action(app, ctx, "browser_del_sketch", "LayoutSketchA (Copy)", "Delete", Some(|p| p.sketches.len()))?)),
        R::BrowserSuppressKeepout => Ok(O::BrowserNonSetupMenus(tlb::browser_non_setup_action(app, ctx, "browser_sup_ko", "ClampKeepOutA", "Suppress", None)?)),
        R::BrowserUnsuppressKeepout => Ok(O::BrowserNonSetupMenus(tlb::browser_non_setup_action(app, ctx, "browser_unsup_ko", "ClampKeepOutA", "Unsuppress", None)?)),
        R::BrowserDuplicateKeepout => Ok(O::BrowserNonSetupMenus(tlb::browser_non_setup_action(app, ctx, "browser_dup_ko", "ClampKeepOutA", "Duplicate", Some(|p| p.avoid_regions.len()))?)),
        R::BrowserDeleteDuplicatedKeepout => Ok(O::BrowserNonSetupMenus(tlb::browser_non_setup_action(app, ctx, "browser_del_ko", "ClampKeepOutA (Copy)", "Delete", Some(|p| p.avoid_regions.len()))?)),
        R::BrowserSetupMenuCategory { category } => Ok(O::BrowserSetupOpsFixtureMenus(tlb::drive_browser_setup_category(app, ctx, category)?)),
        R::BrowserDuplicateSetup => Ok(O::BrowserSetupOpsFixtureMenus(tlb::browser_setup_ops_action(app, ctx, "browser_dup_setup", &[("SetupAlpha", "Duplicate Setup")], Some(|p| p.setups.len()))?)),
        R::BrowserDeleteDuplicatedSetup => Ok(O::BrowserSetupOpsFixtureMenus(tlb::browser_setup_ops_action(app, ctx, "browser_del_setup", &[("SetupAlpha (Copy)", "Delete Setup")], Some(|p| p.setups.len()))?)),
        R::BrowserHideAndSuppressOperation => Ok(O::BrowserSetupOpsFixtureMenus(tlb::browser_setup_ops_action(app, ctx, "browser_sup_op", &[("FaceOpAlpha", "Hide Path"), ("FaceOpAlpha", "Suppress")], None)?)),
        R::BrowserShowAndUnsuppressOperation => Ok(O::BrowserSetupOpsFixtureMenus(tlb::browser_setup_ops_action(app, ctx, "browser_unsup_op", &[("FaceOpAlpha", "Show Path"), ("FaceOpAlpha", "Unsuppress")], None)?)),
        R::BrowserDuplicateOperation => Ok(O::BrowserSetupOpsFixtureMenus(tlb::browser_setup_ops_action(app, ctx, "browser_dup_op", &[("FaceOpAlpha", "Duplicate (Ctrl+D)")], Some(|p| p.setups[0].operations.len()))?)),
        R::BrowserDeleteDuplicatedOperation => Ok(O::BrowserSetupOpsFixtureMenus(tlb::browser_setup_ops_action(app, ctx, "browser_del_op", &[("FaceOpAlpha (Copy)", "Delete (Del)")], Some(|p| p.setups[0].operations.len()))?)),
        R::BrowserSuppressFixture => Ok(O::BrowserSetupOpsFixtureMenus(tlb::browser_setup_ops_action(app, ctx, "browser_sup_fix", &[("ToeClampAlpha", "Suppress")], None)?)),
        R::BrowserUnsuppressFixture => Ok(O::BrowserSetupOpsFixtureMenus(tlb::browser_setup_ops_action(app, ctx, "browser_unsup_fix", &[("ToeClampAlpha", "Unsuppress")], None)?)),
        R::BrowserDuplicateFixture => Ok(O::BrowserSetupOpsFixtureMenus(tlb::browser_setup_ops_action(app, ctx, "browser_dup_fix", &[("ToeClampAlpha", "Duplicate")], Some(|p| p.setups[0].fixtures.len()))?)),
        R::BrowserDeleteDuplicatedFixture => Ok(O::BrowserSetupOpsFixtureMenus(tlb::browser_setup_ops_action(app, ctx, "browser_del_fix", &[("ToeClampAlpha (Copy)", "Delete")], Some(|p| p.setups[0].fixtures.len()))?)),
        R::BrowserDeleteDuplicatedFixtureForUndo => Ok(O::BrowserSetupOpsFixtureMenus(tlb::drive_browser_delete_duplicated_fixture_for_undo(app, ctx)?)),
    })
}
