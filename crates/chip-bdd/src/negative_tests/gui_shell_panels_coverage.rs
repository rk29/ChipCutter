//! Negative assertion unit tests for Wave 2.5 Remediation `p45-r4` (`chip-gui` Part 2).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::{assert_step_param_hygiene, valid_render_stats, valid_stability};
use crate::{
    driver::{
        GuiR4AsyncLoaderCapture, GuiR4DockPanesCapture, GuiR4ExtendedMcpCapture,
        GuiR4GcodePreviewCapture, GuiR4ImportModalsCapture, GuiR4MachineManagerCapture,
        GuiR4MenusCommandsCapture, GuiR4SettingsCapture, GuiR4SimHeatmapCapture,
        GuiR4SimulationUiCapture, GuiR4SketchEditorCapture, GuiR4ViewportExtendedCapture,
        GuiR4ViewportPickingCapture, GuiR4WelcomeGalleryCapture, GuiR4WorkholdingWizardCapture,
    },
    steps::{
        gui::shell_panels_coverage::{
            settings_sim_vp::{
                verify_r4_gcode_preview_and_safety_gates, verify_r4_machine_manager_crud,
                verify_r4_settings_all_sections, verify_r4_sim_heatmap_visual,
                verify_r4_simulation_ui_controls, verify_r4_viewport_extended_modes,
            },
            shell_picking::{
                verify_r4_async_loader_and_errors, verify_r4_dock_panes_and_diagnostics,
                verify_r4_extended_mcp_controls, verify_r4_menus_and_commands,
                verify_r4_viewport_picking_and_gizmos, verify_r4_welcome_and_sample_gallery,
            },
            wizards_sketch::{
                verify_r4_import_modals, verify_r4_sketch_editor, verify_r4_workholding_wizard,
            },
        },
        params::{SimHeatmapVisualMode, WorkholdingWizardKind},
    },
};

#[test]
fn p45_r4_step_param_tokens_valid_kebab_and_reject_malformed() {
    assert_step_param_hygiene::<WorkholdingWizardKind>();
    assert_step_param_hygiene::<SimHeatmapVisualMode>();
}

#[test]
fn p45_r4_negative_shell_picking_verifiers() {
    assert_rejects_mutations!(
        GuiR4MenusCommandsCapture {
            menus_opened_count: 8,
            setup_added_via_menu: true,
            sketch_added_via_menu: true,
            ops_added_via_commands: 19,
            op_duplicated_and_reordered: true,
            op_deleted_and_undone: true,
            validation_logged: true,
            view_toggles_applied: true,
            units_switched_to_inch_and_back: true,
            theme_toggled: true,
            project_properties_renamed: true,
            project_material_updated: true,
            unsaved_close_prompt_shown: true,
            workspace_frames_audited: 3,
            exotic_glyph_violations: Vec::new(),
            project_props_stability: Some(valid_stability("pp")),
        },
        verify_r4_menus_and_commands,
        [
            |v| v.menus_opened_count = 7,
            |v| v.exotic_glyph_violations.push("tofu ✓".into()),
        ]
    );
    assert_rejects_mutations!(
        fields: GuiR4DockPanesCapture {
            panes_rendered_count: 6,
            inspector_modes_rendered: 8,
            viewport_overlays_rendered: true,
            diagnostics_table_rendered: true,
            machinability_fix_applied: true,
            activity_log_has_entries: true,
            backplot_panes_rendered: true,
            workspace_frames_audited: 10,
            max_height_drift_px: 0.0,
            exotic_glyph_violations: Vec::new(),
        },
        verify_r4_dock_panes_and_diagnostics,
        [max_height_drift_px = 2.0]
    );
    assert_rejects_mutations!(
        fields: GuiR4AsyncLoaderCapture {
            step_disk_loaded: true,
            step_face_count: 14,
            second_part_added: true,
            mesh_bytes_loaded: true,
            mesh_unit_reloaded: true,
            project_saved_and_reloaded: true,
            chipz_bundle_unpacked: true,
            step_reloaded_associatively: true,
            missing_file_error_reported: true,
            corrupt_mesh_error_reported: true,
            malformed_project_error_logged: true,
            invalid_builtin_uri_error_reported: true,
        },
        verify_r4_async_loader_and_errors,
        [corrupt_mesh_error_reported = false]
    );
    assert_rejects_mutations!(
        fields: GuiR4ViewportPickingCapture {
            inspected_entity_selected: true,
            wcs_z_and_x_picked: true,
            wcs_xy_plane_and_edge_picked: true,
            wcs_origin_feature_picked: true,
            op_planar_face_toggled: true,
            op_closed_loop_toggled: true,
            op_open_chain_added: true,
            op_cylindrical_hole_toggled: true,
            sketch_host_face_created_and_rebound: true,
            keepout_geometry_picked: true,
            sketch_click_selected_region: true,
            manual_tab_placed_and_removed: true,
            measure_hover_and_pair_applied: true,
            gizmo_handle_hovered_and_dragged: true,
            exotic_glyph_violations: Vec::new(),
        },
        verify_r4_viewport_picking_and_gizmos,
        [manual_tab_placed_and_removed = false]
    );
    assert_rejects_mutations!(
        fields: GuiR4ExtendedMcpCapture {
            focus_kinds_succeeded: 8,
            visibility_heatmaps_toggled: true,
            camera_explicit_eye_and_ortho_ok: true,
            select_model_and_part_ok: true,
            backplot_opened_and_passed: true,
            invalid_tool_errors_rejected: 17,
            expected_invalid_tool_errors: 17,
            workspace_restored_to_cam_mode: true,
        },
        verify_r4_extended_mcp_controls,
        [invalid_tool_errors_rejected = 16]
    );
    assert_rejects_mutations!(
        fields: GuiR4WelcomeGalleryCapture {
            welcome_stability: Some(valid_stability("welcome")),
            gallery_stability: Some(valid_stability("gallery")),
            welcome_rendered_recent_file: true,
            gallery_categories_visited: 5,
            gallery_search_filtered_cards: true,
            sample_loaded_into_workspace: true,
            loaded_sample_setup_count: 1,
        },
        verify_r4_welcome_and_sample_gallery,
        [sample_loaded_into_workspace = false]
    );
}

#[test]
fn p45_r4_negative_wizards_and_sketch_verifiers() {
    let good_wiz = GuiR4WorkholdingWizardCapture {
        wizard: WorkholdingWizardKind::FlipJig,
        modal_stability: Some(valid_stability("flip_jig")),
        preview_banner_rendered: true,
        setups_before: 1,
        setups_after_apply: 3,
        setups_after_undo: 1,
        fixtures_or_sketches_added: true,
        modal_closed_on_apply: true,
    };
    assert!(verify_r4_workholding_wizard(&good_wiz, WorkholdingWizardKind::SoftJaw).is_err());
    assert_rejects_mutations!(
        fields: good_wiz,
        |w| verify_r4_workholding_wizard(w, WorkholdingWizardKind::FlipJig),
        [setups_after_undo = 2]
    );

    assert_rejects_mutations!(
        fields: GuiR4SketchEditorCapture {
            entity_kinds_rendered: 9,
            text_typography_modes_rendered: 2,
            snap_grid_toggled: true,
            construction_role_toggled: true,
            sub_layer_edited: true,
            quick_primitives_added: 6,
            quick_ops_created: 5,
            look_at_sketch_triggered: true,
            regions_rebuilt_non_empty: true,
            frames_audited: 9,
            exotic_glyph_violations: Vec::new(),
        },
        verify_r4_sketch_editor,
        [text_typography_modes_rendered = 1]
    );

    assert_rejects_mutations!(
        fields: GuiR4ImportModalsCapture {
            vector_modal_stability: Some(valid_stability("vec")),
            mesh_modal_stability: Some(valid_stability("mesh")),
            vector_layers_previewed: true,
            vector_imported_sketch_count: 1,
            mesh_units_and_up_axis_previewed: true,
            mesh_imported_triangle_count: 240,
        },
        verify_r4_import_modals,
        [mesh_imported_triangle_count = 0]
    );
}

#[test]
fn p45_r4_negative_settings_machine_gcode_sim_and_viewport_verifiers() {
    assert_rejects_mutations!(
        fields: GuiR4SettingsCapture {
            modal_stability: Some(valid_stability("settings")),
            sections_visited: 5,
            theme_switched: true,
            units_switched: true,
            mouse_preset_and_projection_switched: true,
            sim_engine_and_skinning_switched: true,
            default_machine_switched: true,
            mcp_scopes_and_token_rendered: true,
            mcp_save_settings_triggered: true,
        },
        verify_r4_settings_all_sections,
        [mcp_scopes_and_token_rendered = false]
    );
    assert_rejects_mutations!(
        fields: GuiR4MachineManagerCapture {
            modal_stability: Some(valid_stability("mm")),
            tabs_visited: 3,
            search_filtered_machines: true,
            cloned_custom_machine_id: Some("custom_1".into()),
            edited_travel_and_spindle: true,
            edited_rotary_and_tools_tab: true,
            applied_as_project_and_default: true,
            deleted_custom_machine: true,
            machine_count_restored: true,
            ..Default::default()
        },
        verify_r4_machine_manager_crud,
        [deleted_custom_machine = false]
    );
    assert_rejects_mutations!(
        fields: GuiR4GcodePreviewCapture {
            pane_frames_audited: 3,
            split_file_count: 2,
            file_tab_switched: true,
            post_profile_switched: true,
            unverified_safety_gate_stability: Some(valid_stability("gate1")),
            crash_safety_gate_stability: Some(valid_stability("gate2")),
            post_inspector_action_emitted: true,
            backplot_gcode_viewer_rendered: true,
            exotic_glyph_violations: Vec::new(),
        },
        verify_r4_gcode_preview_and_safety_gates,
        [crash_safety_gate_stability = None]
    );
    assert_rejects_mutations!(
        fields: GuiR4SimulationUiCapture {
            pane_frames_audited: 7,
            transport_start_and_end_worked: true,
            transport_step_forward_back_worked: true,
            transport_next_op_and_tool_worked: true,
            play_pause_advanced_time: true,
            speed_multiplier_changed: true,
            scrub_distance_mode_toggled: true,
            tolerances_customized_and_reset: true,
            metrology_and_finish_cards_rendered: true,
            multi_setup_summary_rendered: true,
            exotic_glyph_violations: Vec::new(),
            ..Default::default()
        },
        verify_r4_simulation_ui_controls,
        [tolerances_customized_and_reset = false]
    );

    let good_hm = GuiR4SimHeatmapCapture {
        mode: SimHeatmapVisualMode::CuttingSpeed,
        legend_rendered_title: "Cutting-Speed Heatmap".into(),
        legend_summary_line: "Optimal 120-250 m/min".into(),
        offscreen_stats: valid_render_stats(),
        pane_frames_audited: 2,
        exotic_glyph_violations: Vec::new(),
    };
    assert!(verify_r4_sim_heatmap_visual(&good_hm, SimHeatmapVisualMode::SurfaceFinish).is_err());
    assert_rejects_mutations!(
        good_hm,
        |h| verify_r4_sim_heatmap_visual(h, SimHeatmapVisualMode::CuttingSpeed),
        [|h| h.offscreen_stats.diff_pixels_vs_baseline = 0]
    );

    assert_rejects_mutations!(
        fields: GuiR4ViewportExtendedCapture {
            daylight_ghost_stats: valid_render_stats(),
            fixture_plate_grid_stats: valid_render_stats(),
            rotary_sector_stats: valid_render_stats(),
            gizmo_hover_drag_sketch_stats: valid_render_stats(),
            probed_pin_callout_rendered: true,
            sketch_snap_badge_rendered: true,
            exotic_glyph_violations: Vec::new(),
        },
        verify_r4_viewport_extended_modes,
        [probed_pin_callout_rendered = false]
    );
}
