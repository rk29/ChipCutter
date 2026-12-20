//! DTO request/response types for Wave 2.5 Remediation `p45-r3` GUI inspector, tool library, and
//! Project Browser context menu `BddDriver` routing.

use crate::{
    builders::gui_harness::ModalStabilityReport,
    steps::params::{
        BrowserNodeMenuCategoryParam, BrowserSetupMenuCategoryParam, OpPasses25dStrategyParam,
        RawStockModeChoice, ToolLibraryScopeChoice, WcsOriginSourceChoice,
        WorkholdingFixtureCatalogParam,
    },
};

/// Disjoint GUI action requests routed through [`crate::driver::BddDriver::drive_gui_r3`].
#[derive(Debug, Clone)]
pub enum GuiR3Request {
    // ── Feature 1: Setup Inspector ───────────────────────────────────────────────────────────────
    PrepareMultiSetupSolidWorkspace {
        suffix: u32,
    },
    SetupStockConfigureMode {
        mode: RawStockModeChoice,
    },
    SetupStockCarryoverAndPure2d,
    SetupStockEnableCarryoverOnly,

    PrepareMultiBodyPlateLegacyPoseWorkspace {
        suffix: u32,
    },
    SetupWcsBodiesAndLegacyPose,
    SetupWcsSlotAndModelXyz,
    SetupWcsSelectZxMode,
    SetupWcsSelectXyAndFineRot,
    SetupWcsSwitchOriginSource {
        source: WcsOriginSourceChoice,
    },

    PrepareSingleSolidSetupWorkspace {
        suffix: u32,
    },
    SetupFixturesCatalogFamily {
        fixture: WorkholdingFixtureCatalogParam,
    },
    SetupFixturesVisibilityAndCrud,
    SetupRotaryAndHeightsTabs,
    SetupFixturePlatePresetsAndGrid,
    SetupFixturePlatePinsAndClamps,

    PrepareMultiPartSetupWorkspace {
        suffix: u32,
    },
    SetupMultiPartInclusionAndArrange,
    SetupMultiPartGizmoAndPresets,

    // ── Feature 2: Operation Inspector ───────────────────────────────────────────────────────────
    PrepareOpToolLibraryWorkspace {
        suffix: u32,
    },
    OpToolTabIncompatAndAssign,
    OpToolTabPresetMaterialize,
    OpToolTabCoupledFeedsAndReset,

    PrepareOpGeometryBoundariesWorkspace {
        suffix: u32,
    },
    OpGeometry3dBoundaries,
    OpGeometryRotaryWindow,
    OpGeometryPocketContourAndPickModes,
    OpGeometrySharedAvoidRegions,

    PrepareOpPasses25dWorkspace {
        suffix: u32,
    },
    OpPasses25dSingleStrategy {
        strategy: OpPasses25dStrategyParam,
    },

    PrepareOpPasses3dRotaryHeightsLinkingWorkspace {
        suffix: u32,
    },
    OpPasses3dAndRotary,
    OpHeightsPlanesAndBanners,
    OpLinkingRetractEntryAndLeads,

    // ── Feature 3: Tool Library & Browser Context Menus ──────────────────────────────────────────
    ToolLibraryCustomAndAllProfiles,
    ToolLibraryUndercutTemplates,

    PrepareInUseCustomCutterWorkspace {
        suffix: u32,
    },
    ToolLibrarySwitchScope {
        scope: ToolLibraryScopeChoice,
    },
    ToolLibrarySearchAndMachineScope,
    ToolLibraryCloneAndPresets,
    ToolLibraryInUseDeleteGuard,

    PrepareFullBrowserHierarchyWorkspace {
        suffix: u32,
    },
    BrowserNonSetupMenuCategory {
        category: BrowserNodeMenuCategoryParam,
    },
    BrowserSetupMenuCategory {
        category: BrowserSetupMenuCategoryParam,
    },
    BrowserDeleteDuplicatedFixtureForUndo,
}

/// Typed capture returned by [`crate::driver::BddDriver::drive_gui_r3`].
#[derive(Debug, Clone)]
pub enum GuiR3Outcome {
    Prepared,
    SetupStockStep(SetupStockStepCapture),
    SetupWcsOrientation(SetupWcsOrientationCapture),
    SetupWcsOriginStep(SetupWcsOriginStepCapture),
    SetupFixturesCatalog(SetupFixturesCatalogCapture),
    SetupFixturePlate(SetupFixturePlateCapture),
    SetupMultiPart(SetupMultiPartCapture),
    OpToolTab(OpToolTabCapture),
    OpGeometry(OpGeometryCapture),
    OpPasses25d(OpPasses25dCapture),
    OpPasses3dHeightsLinking(OpPasses3dHeightsLinkingCapture),
    ToolLibraryProfiles(ToolLibraryProfilesCapture),
    ToolLibraryScopeSwitched(ToolLibraryScopeChoice),
    ToolLibraryFiltersAndGuard(ToolLibraryFiltersAndGuardCapture),
    BrowserNonSetupMenus(BrowserNonSetupMenusCapture),
    BrowserSetupOpsFixtureMenus(BrowserSetupOpsFixtureMenusCapture),
}

// ── Feature 1 Capture Structs ────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Default)]
pub struct SetupStockStepCapture {
    pub mode: Option<RawStockModeChoice>,
    pub fixed_box_x_alignments_switched: usize,
    pub fixed_box_y_alignments_switched: usize,
    pub fixed_box_z_alignments_switched: usize,
    pub fixed_box_allowances_rendered: bool,
    pub cylinder_axes_switched: usize,
    pub cylinder_mode_active: bool,
    pub asymmetric_xy_toggled: bool,
    pub saw_rounding_toggled: bool,
    pub stock_orientation_cleared_shift: bool,
    pub carryover_enabled_on_setup2: bool,
    pub pure_2d_stock_rendered: bool,
    pub undo_restored_stock: bool,
    pub frames_audited: usize,
}

#[derive(Debug, Clone, Default)]
pub struct SetupWcsOrientationCapture {
    pub target_bodies_filtered_and_reset: bool,
    pub legacy_pose_migrated: bool,
    pub legacy_pose_cleared_on_secondary: bool,
    pub model_pose_presets_applied: usize,
    pub wcs_slot_changed: bool,
    pub model_xyz_flipped_and_clocked: bool,
    pub select_zx_mode_configured: bool,
    pub select_xy_plane_configured: bool,
    pub fine_z_rot_reset: bool,
    pub undo_recorded: bool,
    pub frames_audited: usize,
}

#[derive(Debug, Clone)]
pub struct SetupWcsOriginStepCapture {
    pub source: WcsOriginSourceChoice,
    pub mode_matched: bool,
    pub subcontrols_applied: bool,
    pub probed_pin_callout_rendered: bool,
    pub frames_audited: usize,
}

#[derive(Debug, Clone, Default)]
pub struct SetupFixturesCatalogCapture {
    pub visibility_and_rapid_avoid_toggled: bool,
    pub vise_presets_and_capacity_exercised: bool,
    pub vblock_configured_with_readout: bool,
    pub parallels_configured_with_readout: bool,
    pub block123_orientations_and_layouts_exercised: bool,
    pub toe_clamp_spoilboard_keepouts_added: bool,
    pub rotary_module_configured_with_readout: bool,
    pub imported_model_fixture_rendered: bool,
    pub duplicate_toggle_and_delete_worked: bool,
    pub rotary_and_heights_tabs_exercised: bool,
    pub frames_audited: usize,
}

#[derive(Debug, Clone, Default)]
pub struct SetupFixturePlateCapture {
    pub plate_added_via_menu: bool,
    pub presets_switched_count: usize,
    pub hole_pattern_and_zref_switched: bool,
    pub pins_added_count: usize,
    pub ref_datum_pin_switched: bool,
    pub slot_error_banner_rendered: bool,
    pub pin_snapped_to_valid_hole: bool,
    pub pin_deleted: bool,
    pub clamps_added_count: usize,
    pub clamp_snapped_and_rotated: bool,
    pub clamp_deleted: bool,
    pub frames_audited: usize,
}

#[derive(Debug, Clone, Default)]
pub struct SetupMultiPartCapture {
    pub initial_part_count: usize,
    pub excluded_and_reincluded_part: bool,
    pub arranged_parts_in_xy: bool,
    pub gizmo_modes_cycled: usize,
    pub part_orientation_presets_applied: usize,
    pub part_placement_reset: bool,
    pub frames_audited: usize,
}

// ── Feature 2 Capture Structs ────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Default)]
pub struct OpToolTabCapture {
    pub empty_tool_banner_rendered: bool,
    pub incompatible_tool_warning_rendered: bool,
    pub compatible_tool_assigned: bool,
    pub mismatched_preset_badge_rendered: bool,
    pub switched_to_derived_preset: bool,
    pub derived_preset_materialized: bool,
    pub rpm_coupled_feed_updated: bool,
    pub surface_speed_updated_rpm: bool,
    pub chipload_and_feed_edited: bool,
    pub coolant_changed_and_reset: bool,
    pub rct_banner_rendered: bool,
    pub all_overrides_reset: bool,
    pub frames_audited: usize,
}

#[derive(Debug, Clone, Default)]
pub struct OpGeometryCapture {
    pub machining_boundary_modes_cycled: usize,
    pub tool_containment_modes_cycled: usize,
    pub silhouette_fill_holes_toggled: bool,
    pub rotary_axial_modes_cycled: usize,
    pub rotary_angular_presets_cycled: usize,
    pub rotary_readout_rendered: bool,
    pub pocket_area_modes_toggled: bool,
    pub contour_stock_clip_toggled: bool,
    pub pick_targets_and_modes_cycled: usize,
    pub auto_expand_and_sketch_quick_add_worked: bool,
    pub shared_avoid_created_linked_edited_detached: bool,
    pub frames_audited: usize,
}

#[derive(Debug, Clone, Default)]
pub struct OpPasses25dCapture {
    pub facing_controls_updated: bool,
    pub pocket_modes_and_adaptive_card_updated: bool,
    pub contour_passes_and_holding_tabs_updated: bool,
    pub manual_tab_footer_and_removal_worked: bool,
    pub drill_modes_and_cycles_updated: bool,
    pub thread_mill_standard_and_spec_updated: bool,
    pub chamfer_modes_updated: bool,
    pub vcarve_depth_and_clearing_tool_updated: bool,
    pub slot_undercut_and_dovetail_updated: bool,
    pub rest_and_feed_opt_cards_toggled: bool,
    pub frames_audited: usize,
}

#[derive(Debug, Clone, Default)]
pub struct OpPasses3dHeightsLinkingCapture {
    pub surface_3d_strategies_updated: usize,
    pub deburr3d_and_undercut3d_updated: bool,
    pub rotary_strategies_and_indexed_card_updated: bool,
    pub heights_refs_and_z_planes_toggled: bool,
    pub heights_contextual_and_error_banners_rendered: bool,
    pub linking_retract_and_entry_modes_cycled: usize,
    pub linking_lead_in_and_independent_lead_out_toggled: bool,
    pub frames_audited: usize,
}

// ── Feature 3 Capture Structs ────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub struct ToolLibraryProfilesCapture {
    pub modal_stability: ModalStabilityReport,
    pub custom_cutter_created: bool,
    pub profiles_switched_count: usize,
    pub undercut_templates_created: usize,
    pub unit_and_spindle_dir_toggled: bool,
    pub thread_mill_sync_clicked: bool,
}

#[derive(Debug, Clone)]
pub struct ToolLibraryFiltersAndGuardCapture {
    pub modal_stability: ModalStabilityReport,
    pub scopes_exercised: Vec<ToolLibraryScopeChoice>,
    pub search_and_clear_filter_worked: bool,
    pub machine_scope_switched: bool,
    pub builtin_cloned_and_duplicated: bool,
    pub presets_generated_edited_and_deleted: bool,
    pub synced_into_project: bool,
    pub in_use_delete_guard_cancel_and_confirm_worked: bool,
}

#[derive(Debug, Clone, Default)]
pub struct BrowserNonSetupMenusCapture {
    pub root_added_setup_sketch_keepout: bool,
    pub root_opened_props_and_tools_modals: bool,
    pub root_collapse_and_expand_worked: bool,
    pub model_properties_focused: bool,
    pub sketch_entity_added_toggled_duplicated_deleted: bool,
    pub sketch_visibility_duplicated_deleted: bool,
    pub keepout_suppressed_applied_duplicated_deleted: bool,
    pub tools_edited_and_unused_pruned: bool,
    pub frames_audited: usize,
}

#[derive(Debug, Clone, Default)]
pub struct BrowserSetupOpsFixtureMenusCapture {
    pub setups_folder_added_setup: bool,
    pub setup_activated_aligned_duplicated_reordered_deleted: bool,
    pub setup_added_ops_across_categories: usize,
    pub setup_added_fixtures_plate_and_rotary: usize,
    pub operation_visibility_suppress_dup_reorder_delete_worked: bool,
    pub fixture_suppress_dup_reorder_delete_worked: bool,
    pub undo_restored_browser_mutation: bool,
    pub frames_audited: usize,
}
