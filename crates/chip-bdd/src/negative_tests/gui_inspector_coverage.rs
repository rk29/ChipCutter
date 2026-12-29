//! Negative assertion unit tests for Wave 2.5 Remediation `p45-r3`
//! (Setup Inspector tabs & fixtures, Operation Inspector tabs & passes, Tool Library cutter
//! profiles & delete guard, and Project Browser context menus).
//!
//! Proves that every pure `Then` verifier accepts genuine passing evidence and returns
//! `Err(StepError::Assertion(_))` on missing, inverted, drifted, or defective observations.

use egui::{Pos2, Rect};

use crate::{
    builders::gui_harness::ModalStabilityReport,
    driver::{
        BrowserNonSetupMenusCapture, BrowserSetupOpsFixtureMenusCapture, OpGeometryCapture,
        OpPasses3dHeightsLinkingCapture, OpPasses25dCapture, OpToolTabCapture,
        SetupFixturePlateCapture, SetupFixturesCatalogCapture, SetupMultiPartCapture,
        SetupStockStepCapture, SetupWcsOrientationCapture, SetupWcsOriginStepCapture,
        ToolLibraryFiltersAndGuardCapture, ToolLibraryProfilesCapture,
    },
    registry::StepError,
    steps::{
        gui::inspector_coverage::{
            operation_steps::{
                verify_op_geometry_tab, verify_op_passes_3d_heights_linking, verify_op_passes_25d,
                verify_op_tool_tab,
            },
            setup_steps::{
                verify_setup_fixture_plate, verify_setup_fixtures_catalog,
                verify_setup_multipart_placements, verify_setup_stock_steps,
                verify_setup_wcs_capture,
            },
            tool_browser_steps::{
                verify_browser_non_setup_menus, verify_browser_setup_ops_fixture_menus,
                verify_tool_library_filters_and_guard, verify_tool_library_profiles,
            },
        },
        params::{RawStockModeChoice, ToolLibraryScopeChoice, WcsOriginSourceChoice},
    },
};

fn assert_assertion_err(res: Result<(), StepError>, label: &str) {
    match res {
        Err(StepError::Assertion(_)) => {}
        other => panic!("{label}: expected Err(StepError::Assertion(_)), got {other:?}"),
    }
}

fn clean_modal_stability(window_id: &str) -> ModalStabilityReport {
    ModalStabilityReport {
        window_id: window_id.to_string(),
        frame_count: 10,
        settled_rect: Rect::from_min_size(Pos2::new(40.0, 40.0), egui::vec2(940.0, 680.0)),
        max_width_drift_px: 0.0,
        max_height_drift_px: 0.0,
        exotic_glyph_violations: Vec::new(),
        rendered_texts: vec!["Tool Library".to_string()],
    }
}

// ── Feature 1: Setup Inspector ───────────────────────────────────────────────────────────────────

#[test]
fn p45_r3_f1_s01_setup_stock_rejects_missing_modes_or_carryover_failure() {
    let valid = vec![
        SetupStockStepCapture {
            mode: Some(RawStockModeChoice::FixedBox),
            fixed_box_x_alignments_switched: 3,
            fixed_box_y_alignments_switched: 3,
            fixed_box_z_alignments_switched: 3,
            fixed_box_allowances_rendered: true,
            frames_audited: 5,
            ..Default::default()
        },
        SetupStockStepCapture {
            mode: Some(RawStockModeChoice::RelativeCylinder),
            cylinder_axes_switched: 2,
            cylinder_mode_active: true,
            frames_audited: 3,
            ..Default::default()
        },
        SetupStockStepCapture {
            mode: Some(RawStockModeChoice::FixedCylinder),
            cylinder_axes_switched: 2,
            cylinder_mode_active: true,
            frames_audited: 3,
            ..Default::default()
        },
        SetupStockStepCapture {
            mode: Some(RawStockModeChoice::RelativeBox),
            asymmetric_xy_toggled: true,
            saw_rounding_toggled: true,
            stock_orientation_cleared_shift: true,
            carryover_enabled_on_setup2: true,
            pure_2d_stock_rendered: true,
            undo_restored_stock: true,
            frames_audited: 5,
            ..Default::default()
        },
    ];
    assert!(verify_setup_stock_steps(&valid).is_ok());

    let mut missing_cyl = valid.clone();
    missing_cyl.remove(2);
    assert_assertion_err(
        verify_setup_stock_steps(&missing_cyl),
        "missing fixed cylinder",
    );

    let mut bad_carryover = valid.clone();
    bad_carryover[3].carryover_enabled_on_setup2 = false;
    assert_assertion_err(
        verify_setup_stock_steps(&bad_carryover),
        "carryover disabled",
    );

    let mut bad_align = valid;
    bad_align[0].fixed_box_z_alignments_switched = 1;
    assert_assertion_err(
        verify_setup_stock_steps(&bad_align),
        "incomplete fixed-box Z alignment",
    );
}

#[test]
fn p45_r3_f1_s02_setup_wcs_rejects_missing_origin_or_legacy_migration_failure() {
    let valid_orient = SetupWcsOrientationCapture {
        target_bodies_filtered_and_reset: true,
        legacy_pose_migrated: true,
        legacy_pose_cleared_on_secondary: true,
        model_pose_presets_applied: 5,
        wcs_slot_changed: true,
        model_xyz_flipped_and_clocked: true,
        select_zx_mode_configured: true,
        select_xy_plane_configured: true,
        fine_z_rot_reset: true,
        undo_recorded: true,
        frames_audited: 14,
        ..Default::default()
    };
    let valid_origins = vec![
        SetupWcsOriginStepCapture {
            source: WcsOriginSourceChoice::StockBox,
            mode_matched: true,
            subcontrols_applied: true,
            probed_pin_callout_rendered: true,
            frames_audited: 4,
        },
        SetupWcsOriginStepCapture {
            source: WcsOriginSourceChoice::ModelBox,
            mode_matched: true,
            subcontrols_applied: true,
            probed_pin_callout_rendered: false,
            frames_audited: 4,
        },
        SetupWcsOriginStepCapture {
            source: WcsOriginSourceChoice::CadFeature,
            mode_matched: true,
            subcontrols_applied: true,
            probed_pin_callout_rendered: false,
            frames_audited: 4,
        },
        SetupWcsOriginStepCapture {
            source: WcsOriginSourceChoice::FixtureDatumPin,
            mode_matched: true,
            subcontrols_applied: true,
            probed_pin_callout_rendered: true,
            frames_audited: 4,
        },
    ];
    assert!(verify_setup_wcs_capture(&valid_orient, &valid_origins).is_ok());

    let mut no_migrate = valid_orient.clone();
    no_migrate.legacy_pose_migrated = false;
    assert_assertion_err(
        verify_setup_wcs_capture(&no_migrate, &valid_origins),
        "legacy pose not migrated",
    );

    let mut missing_pin_callout = valid_origins.clone();
    missing_pin_callout[3].probed_pin_callout_rendered = false;
    assert_assertion_err(
        verify_setup_wcs_capture(&valid_orient, &missing_pin_callout),
        "missing probed-pin callout",
    );

    let mut missing_cad = valid_origins;
    missing_cad.remove(2);
    assert_assertion_err(
        verify_setup_wcs_capture(&valid_orient, &missing_cad),
        "missing cad-feature origin",
    );
}

#[test]
fn p45_r3_f1_s03_setup_fixtures_catalog_rejects_missing_hardware_editors() {
    let valid = SetupFixturesCatalogCapture {
        visibility_and_rapid_avoid_toggled: true,
        vise_presets_and_capacity_exercised: true,
        vblock_configured_with_readout: true,
        parallels_configured_with_readout: true,
        block123_orientations_and_layouts_exercised: true,
        toe_clamp_spoilboard_keepouts_added: true,
        rotary_module_configured_with_readout: true,
        imported_model_fixture_rendered: true,
        duplicate_toggle_and_delete_worked: true,
        rotary_and_heights_tabs_exercised: true,
        frames_audited: 20,
        ..Default::default()
    };
    assert!(verify_setup_fixtures_catalog(&valid).is_ok());

    let mut no_vblock = valid.clone();
    no_vblock.vblock_configured_with_readout = false;
    assert_assertion_err(verify_setup_fixtures_catalog(&no_vblock), "missing V-block");

    let mut no_rotary = valid;
    no_rotary.rotary_module_configured_with_readout = false;
    assert_assertion_err(
        verify_setup_fixtures_catalog(&no_rotary),
        "missing rotary module",
    );
}

#[test]
fn p45_r3_f1_s04_setup_fixture_plate_rejects_missing_snap_or_delete() {
    let valid = SetupFixturePlateCapture {
        plate_added_via_menu: true,
        presets_switched_count: 3,
        hole_pattern_and_zref_switched: true,
        pins_added_count: 2,
        ref_datum_pin_switched: true,
        slot_error_banner_rendered: true,
        pin_snapped_to_valid_hole: true,
        pin_deleted: true,
        clamps_added_count: 2,
        clamp_snapped_and_rotated: true,
        clamp_deleted: true,
        frames_audited: 18,
        ..Default::default()
    };
    assert!(verify_setup_fixture_plate(&valid).is_ok());

    let mut no_snap = valid.clone();
    no_snap.pin_snapped_to_valid_hole = false;
    assert_assertion_err(verify_setup_fixture_plate(&no_snap), "pin not snapped");

    let mut few_presets = valid;
    few_presets.presets_switched_count = 1;
    assert_assertion_err(verify_setup_fixture_plate(&few_presets), "too few presets");
}

#[test]
fn p45_r3_f1_s05_setup_multipart_rejects_missing_arrange_or_gizmo() {
    let valid = SetupMultiPartCapture {
        initial_part_count: 2,
        excluded_and_reincluded_part: true,
        arranged_parts_in_xy: true,
        gizmo_modes_cycled: 3,
        part_orientation_presets_applied: 4,
        part_placement_reset: true,
        frames_audited: 14,
        ..Default::default()
    };
    assert!(verify_setup_multipart_placements(&valid).is_ok());

    let mut no_arrange = valid.clone();
    no_arrange.arranged_parts_in_xy = false;
    assert_assertion_err(
        verify_setup_multipart_placements(&no_arrange),
        "arrange failed",
    );

    let mut few_gizmo = valid;
    few_gizmo.gizmo_modes_cycled = 1;
    assert_assertion_err(
        verify_setup_multipart_placements(&few_gizmo),
        "gizmo modes incomplete",
    );
}

// ── Feature 2: Operation Inspector ───────────────────────────────────────────────────────────────

#[test]
fn p45_r3_f2_s01_op_tool_tab_rejects_broken_coupling_or_reset() {
    let valid = OpToolTabCapture {
        empty_tool_banner_rendered: true,
        incompatible_tool_warning_rendered: true,
        compatible_tool_assigned: true,
        mismatched_preset_badge_rendered: true,
        switched_to_derived_preset: true,
        derived_preset_materialized: true,
        rpm_coupled_feed_updated: true,
        surface_speed_updated_rpm: true,
        chipload_and_feed_edited: true,
        coolant_changed_and_reset: true,
        rct_banner_rendered: true,
        all_overrides_reset: true,
        frames_audited: 18,
        ..Default::default()
    };
    assert!(verify_op_tool_tab(&valid).is_ok());

    let mut no_rct = valid.clone();
    no_rct.rct_banner_rendered = false;
    assert_assertion_err(verify_op_tool_tab(&no_rct), "missing RCT banner");

    let mut no_reset = valid;
    no_reset.all_overrides_reset = false;
    assert_assertion_err(verify_op_tool_tab(&no_reset), "overrides not reset");
}

#[test]
fn p45_r3_f2_s02_op_geometry_rejects_missing_rotary_or_keepout() {
    let valid = OpGeometryCapture {
        machining_boundary_modes_cycled: 4,
        tool_containment_modes_cycled: 3,
        silhouette_fill_holes_toggled: true,
        rotary_axial_modes_cycled: 4,
        rotary_angular_presets_cycled: 3,
        rotary_readout_rendered: true,
        pocket_area_modes_toggled: true,
        contour_stock_clip_toggled: true,
        pick_targets_and_modes_cycled: 6,
        auto_expand_and_sketch_quick_add_worked: true,
        shared_avoid_created_linked_edited_detached: true,
        frames_audited: 24,
        ..Default::default()
    };
    assert!(verify_op_geometry_tab(&valid).is_ok());

    let mut no_rotary = valid.clone();
    no_rotary.rotary_axial_modes_cycled = 1;
    assert_assertion_err(
        verify_op_geometry_tab(&no_rotary),
        "incomplete rotary axial modes",
    );

    let mut no_avoid = valid;
    no_avoid.shared_avoid_created_linked_edited_detached = false;
    assert_assertion_err(
        verify_op_geometry_tab(&no_avoid),
        "shared avoid workflow failed",
    );
}

#[test]
fn p45_r3_f2_s03_op_passes_25d_rejects_missing_strategy_edits() {
    let valid = OpPasses25dCapture {
        facing_controls_updated: true,
        pocket_modes_and_adaptive_card_updated: true,
        contour_passes_and_holding_tabs_updated: true,
        manual_tab_footer_and_removal_worked: true,
        drill_modes_and_cycles_updated: true,
        thread_mill_standard_and_spec_updated: true,
        chamfer_modes_updated: true,
        vcarve_depth_and_clearing_tool_updated: true,
        slot_undercut_and_dovetail_updated: true,
        rest_and_feed_opt_cards_toggled: true,
        frames_audited: 20,
    };
    assert!(verify_op_passes_25d(&valid).is_ok());

    let mut no_tabs = valid.clone();
    no_tabs.contour_passes_and_holding_tabs_updated = false;
    assert_assertion_err(verify_op_passes_25d(&no_tabs), "holding tabs not updated");

    let mut no_vcarve = valid;
    no_vcarve.vcarve_depth_and_clearing_tool_updated = false;
    assert_assertion_err(verify_op_passes_25d(&no_vcarve), "vcarve not updated");
}

#[test]
fn p45_r3_f2_s04_op_passes_3d_heights_linking_rejects_missing_linking_or_heights() {
    let valid = OpPasses3dHeightsLinkingCapture {
        surface_3d_strategies_updated: 5,
        deburr3d_and_undercut3d_updated: true,
        rotary_strategies_and_indexed_card_updated: true,
        heights_refs_and_z_planes_toggled: true,
        heights_contextual_and_error_banners_rendered: true,
        linking_retract_and_entry_modes_cycled: 4,
        linking_lead_in_and_independent_lead_out_toggled: true,
        frames_audited: 22,
    };
    assert!(verify_op_passes_3d_heights_linking(&valid).is_ok());

    let mut few_3d = valid.clone();
    few_3d.surface_3d_strategies_updated = 2;
    assert_assertion_err(
        verify_op_passes_3d_heights_linking(&few_3d),
        "incomplete 3D strategies",
    );

    let mut no_lead_out = valid;
    no_lead_out.linking_lead_in_and_independent_lead_out_toggled = false;
    assert_assertion_err(
        verify_op_passes_3d_heights_linking(&no_lead_out),
        "lead-out not toggled",
    );
}

// ── Feature 3: Tool Library & Browser Context Menus ──────────────────────────────────────────────

#[test]
fn p45_r3_f3_s01_tool_library_profiles_rejects_drift_or_missing_profiles() {
    let valid = ToolLibraryProfilesCapture {
        modal_stability: clean_modal_stability("chipcutter_tool_library_modal"),
        custom_cutter_created: true,
        profiles_switched_count: 10,
        undercut_templates_created: 3,
        unit_and_spindle_dir_toggled: true,
        thread_mill_sync_clicked: true,
    };
    assert!(verify_tool_library_profiles(&valid).is_ok());

    let mut drifted = valid.clone();
    drifted.modal_stability.max_width_drift_px = 3.5;
    assert_assertion_err(
        verify_tool_library_profiles(&drifted),
        "modal layout drifted",
    );

    let mut missing_profiles = valid;
    missing_profiles.profiles_switched_count = 6;
    assert_assertion_err(
        verify_tool_library_profiles(&missing_profiles),
        "not all 10 cutter profiles switched",
    );
}

#[test]
fn p45_r3_f3_s02_tool_library_filters_guard_rejects_missing_scope_or_delete_guard() {
    let valid = ToolLibraryFiltersAndGuardCapture {
        modal_stability: clean_modal_stability("chipcutter_tool_library_modal"),
        scopes_exercised: vec![
            ToolLibraryScopeChoice::Preferred,
            ToolLibraryScopeChoice::Custom,
            ToolLibraryScopeChoice::All,
        ],
        search_and_clear_filter_worked: true,
        no_matching_tools_displayed: true,
        search_query_currently_empty: true,
        machine_scope_switched: true,
        builtin_cloned_and_duplicated: true,
        global_tool_count_before: 10,
        global_tool_count_after: 11,
        presets_generated_edited_and_deleted: true,
        preset_count_before: 1,
        preset_count_after: 3,
        preset_mist_and_optimal_load_enabled: true,
        synced_into_project: true,
        in_use_delete_guard_cancel_and_confirm_worked: true,
        in_use_confirm_prompt_displayed: true,
        target_tool_in_global_library: false,
        target_tool_in_project_library: true,
    };
    assert!(verify_tool_library_filters_and_guard(&valid).is_ok());

    let mut few_scopes = valid.clone();
    few_scopes.scopes_exercised.pop();
    assert_assertion_err(
        verify_tool_library_filters_and_guard(&few_scopes),
        "missing scope filter",
    );

    let mut no_guard = valid;
    no_guard.in_use_delete_guard_cancel_and_confirm_worked = false;
    assert_assertion_err(
        verify_tool_library_filters_and_guard(&no_guard),
        "in-use delete guard failed",
    );
}

#[test]
fn p45_r3_f3_s03_browser_non_setup_menus_rejects_failed_actions() {
    let valid = BrowserNonSetupMenusCapture {
        root_added_setup_sketch_keepout: true,
        root_opened_props_and_tools_modals: true,
        root_collapse_and_expand_worked: true,
        model_properties_focused: true,
        sketch_entity_added_toggled_duplicated_deleted: true,
        sketch_visibility_duplicated_deleted: true,
        keepout_suppressed_applied_duplicated_deleted: true,
        tools_edited_and_unused_pruned: true,
        frames_audited: 24,
        ..Default::default()
    };
    assert!(verify_browser_non_setup_menus(&valid).is_ok());

    let mut no_sketch = valid.clone();
    no_sketch.sketch_entity_added_toggled_duplicated_deleted = false;
    assert_assertion_err(
        verify_browser_non_setup_menus(&no_sketch),
        "sketch entity menu failed",
    );

    let mut no_prune = valid;
    no_prune.tools_edited_and_unused_pruned = false;
    assert_assertion_err(
        verify_browser_non_setup_menus(&no_prune),
        "tools menu failed",
    );
}

#[test]
fn p45_r3_f3_s04_browser_setup_ops_fixture_menus_rejects_missing_undo_or_categories() {
    let valid = BrowserSetupOpsFixtureMenusCapture {
        setups_folder_added_setup: true,
        setup_activated_aligned_duplicated_reordered_deleted: true,
        setup_added_ops_across_categories: 4,
        setup_added_fixtures_plate_and_rotary: 3,
        operation_visibility_suppress_dup_reorder_delete_worked: true,
        fixture_suppress_dup_reorder_delete_worked: true,
        undo_restored_browser_mutation: true,
        frames_audited: 28,
        ..Default::default()
    };
    assert!(verify_browser_setup_ops_fixture_menus(&valid).is_ok());

    let mut few_cats = valid.clone();
    few_cats.setup_added_ops_across_categories = 2;
    assert_assertion_err(
        verify_browser_setup_ops_fixture_menus(&few_cats),
        "missing op categories",
    );

    let mut no_undo = valid;
    no_undo.undo_restored_browser_mutation = false;
    assert_assertion_err(
        verify_browser_setup_ops_fixture_menus(&no_undo),
        "undo did not restore",
    );
}
