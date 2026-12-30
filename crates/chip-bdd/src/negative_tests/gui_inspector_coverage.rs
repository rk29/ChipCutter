//! Negative assertion unit tests for Wave 2.5 Remediation `p45-r3`
//! (Setup Inspector tabs & fixtures, Operation Inspector tabs & passes, Tool Library cutter
//! profiles & delete guard, and Project Browser context menus).

use super::valid_stability;
use crate::{
    driver::{
        BrowserNonSetupMenusCapture, BrowserSetupOpsFixtureMenusCapture, OpGeometryCapture,
        OpPasses3dHeightsLinkingCapture, OpPasses25dCapture, OpToolTabCapture,
        SetupFixturePlateCapture, SetupFixturesCatalogCapture, SetupMultiPartCapture,
        SetupStockStepCapture, SetupWcsOrientationCapture, SetupWcsOriginStepCapture,
        ToolLibraryFiltersAndGuardCapture, ToolLibraryProfilesCapture,
    },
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
    assert_rejects_mutations!(
        assertion: valid,
        verify_setup_stock_steps,
        [
            "missing fixed cylinder" => |v| { v.remove(2); },
            "carryover disabled" => |v| v[3].carryover_enabled_on_setup2 = false,
            "incomplete fixed-box Z alignment" => |v| v[0].fixed_box_z_alignments_switched = 1,
        ]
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
    let origin = |source, callout| SetupWcsOriginStepCapture {
        source,
        mode_matched: true,
        subcontrols_applied: true,
        probed_pin_callout_rendered: callout,
        frames_audited: 4,
    };
    let valid_origins = vec![
        origin(WcsOriginSourceChoice::StockBox, true),
        origin(WcsOriginSourceChoice::ModelBox, false),
        origin(WcsOriginSourceChoice::CadFeature, false),
        origin(WcsOriginSourceChoice::FixtureDatumPin, true),
    ];
    assert_rejects_mutations!(
        assertion_fields: valid_orient,
        |o| verify_setup_wcs_capture(o, &valid_origins),
        [legacy_pose_migrated = false]
    );
    assert_rejects_mutations!(
        assertion: valid_origins,
        |o| verify_setup_wcs_capture(&valid_orient, o),
        [
            "missing probed-pin callout" => |o| o[3].probed_pin_callout_rendered = false,
            "missing cad-feature origin" => |o| { o.remove(2); },
        ]
    );
}

#[test]
fn p45_r3_f1_s03_setup_fixtures_catalog_rejects_missing_hardware_editors() {
    assert_rejects_mutations!(
        assertion_fields: SetupFixturesCatalogCapture {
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
        },
        verify_setup_fixtures_catalog,
        [
            vblock_configured_with_readout = false,
            rotary_module_configured_with_readout = false,
        ]
    );
}

#[test]
fn p45_r3_f1_s04_setup_fixture_plate_rejects_missing_snap_or_delete() {
    assert_rejects_mutations!(
        assertion_fields: SetupFixturePlateCapture {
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
        },
        verify_setup_fixture_plate,
        [pin_snapped_to_valid_hole = false, presets_switched_count = 1]
    );
}

#[test]
fn p45_r3_f1_s05_setup_multipart_rejects_missing_arrange_or_gizmo() {
    assert_rejects_mutations!(
        assertion_fields: SetupMultiPartCapture {
            initial_part_count: 2,
            excluded_and_reincluded_part: true,
            arranged_parts_in_xy: true,
            gizmo_modes_cycled: 3,
            part_orientation_presets_applied: 4,
            part_placement_reset: true,
            frames_audited: 14,
            ..Default::default()
        },
        verify_setup_multipart_placements,
        [arranged_parts_in_xy = false, gizmo_modes_cycled = 1]
    );
}

// ── Feature 2: Operation Inspector ───────────────────────────────────────────────────────────────

#[test]
fn p45_r3_f2_s01_op_tool_tab_rejects_broken_coupling_or_reset() {
    assert_rejects_mutations!(
        assertion_fields: OpToolTabCapture {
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
        },
        verify_op_tool_tab,
        [rct_banner_rendered = false, all_overrides_reset = false]
    );
}

#[test]
fn p45_r3_f2_s02_op_geometry_rejects_missing_rotary_or_keepout() {
    assert_rejects_mutations!(
        assertion_fields: OpGeometryCapture {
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
        },
        verify_op_geometry_tab,
        [
            rotary_axial_modes_cycled = 1,
            shared_avoid_created_linked_edited_detached = false,
        ]
    );
}

#[test]
fn p45_r3_f2_s03_op_passes_25d_rejects_missing_strategy_edits() {
    assert_rejects_mutations!(
        assertion_fields: OpPasses25dCapture {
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
        },
        verify_op_passes_25d,
        [
            contour_passes_and_holding_tabs_updated = false,
            vcarve_depth_and_clearing_tool_updated = false,
        ]
    );
}

#[test]
fn p45_r3_f2_s04_op_passes_3d_heights_linking_rejects_missing_linking_or_heights() {
    assert_rejects_mutations!(
        assertion_fields: OpPasses3dHeightsLinkingCapture {
            surface_3d_strategies_updated: 5,
            deburr3d_and_undercut3d_updated: true,
            rotary_strategies_and_indexed_card_updated: true,
            heights_refs_and_z_planes_toggled: true,
            heights_contextual_and_error_banners_rendered: true,
            linking_retract_and_entry_modes_cycled: 4,
            linking_lead_in_and_independent_lead_out_toggled: true,
            frames_audited: 22,
        },
        verify_op_passes_3d_heights_linking,
        [
            surface_3d_strategies_updated = 2,
            linking_lead_in_and_independent_lead_out_toggled = false,
        ]
    );
}

// ── Feature 3: Tool Library & Browser Context Menus ──────────────────────────────────────────────

#[test]
fn p45_r3_f3_s01_tool_library_profiles_rejects_drift_or_missing_profiles() {
    assert_rejects_mutations!(
        assertion: ToolLibraryProfilesCapture {
            modal_stability: valid_stability("chipcutter_tool_library_modal"),
            custom_cutter_created: true,
            profiles_switched_count: 10,
            undercut_templates_created: 3,
            unit_and_spindle_dir_toggled: true,
            thread_mill_sync_clicked: true,
        },
        verify_tool_library_profiles,
        [
            "modal layout drifted" => |v| v.modal_stability.max_width_drift_px = 3.5,
            "not all 10 cutter profiles switched" => |v| v.profiles_switched_count = 6,
        ]
    );
}

#[test]
fn p45_r3_f3_s02_tool_library_filters_guard_rejects_missing_scope_or_delete_guard() {
    assert_rejects_mutations!(
        assertion: ToolLibraryFiltersAndGuardCapture {
            modal_stability: valid_stability("chipcutter_tool_library_modal"),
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
        },
        verify_tool_library_filters_and_guard,
        [
            "missing scope filter" => |v| { v.scopes_exercised.pop(); },
            "in-use delete guard failed" => |v| v.in_use_delete_guard_cancel_and_confirm_worked = false,
        ]
    );
}

#[test]
fn p45_r3_f3_s03_browser_non_setup_menus_rejects_failed_actions() {
    assert_rejects_mutations!(
        assertion_fields: BrowserNonSetupMenusCapture {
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
        },
        verify_browser_non_setup_menus,
        [
            sketch_entity_added_toggled_duplicated_deleted = false,
            tools_edited_and_unused_pruned = false,
        ]
    );
}

#[test]
fn p45_r3_f3_s04_browser_setup_ops_fixture_menus_rejects_missing_undo_or_categories() {
    assert_rejects_mutations!(
        assertion_fields: BrowserSetupOpsFixtureMenusCapture {
            setups_folder_added_setup: true,
            setup_activated_aligned_duplicated_reordered_deleted: true,
            setup_added_ops_across_categories: 4,
            setup_added_fixtures_plate_and_rotary: 3,
            operation_visibility_suppress_dup_reorder_delete_worked: true,
            fixture_suppress_dup_reorder_delete_worked: true,
            undo_restored_browser_mutation: true,
            frames_audited: 28,
            ..Default::default()
        },
        verify_browser_setup_ops_fixture_menus,
        [
            setup_added_ops_across_categories = 2,
            undo_restored_browser_mutation = false,
        ]
    );
}
