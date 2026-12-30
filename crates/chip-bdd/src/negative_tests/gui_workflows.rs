//! Negative assertion unit tests for Phase 44 Milestone `p44-m6`:
//! modal 10-frame stability, exotic-Unicode-glyph verifiers, and all 15 GUI inspector/modal/
//! workspace/gizmo verifiers.

use chip_cam::{BoxAnchor27, OperationKind, OperationStatus, WcsOriginMode};
use chip_gui::panels::{OperationTab, SetupTab, settings::SettingsSection};
use egui::Rect;

use super::valid_stability;
use crate::{
    builders::gui_harness::{
        FORBIDDEN_EGUI_GLYPHS, find_exotic_glyph_violations, verify_modal_stability_report,
    },
    steps::gui::{inspectors_modals::*, workspace_gizmos::*},
};

#[test]
fn p44_m6_negative_modal_stability_and_exotic_glyph_guards() {
    let base = valid_stability("chipcutter_settings_modal");
    assert_rejects_mutations!(
        assertion: base,
        |s| verify_modal_stability_report("settings", s),
        [
            "too few frames" => |s| s.frame_count = 4,
            "width drift" => |s| s.max_width_drift_px = 1.5,
            "height drift" => |s| s.max_height_drift_px = 2.2,
            "empty rect" => |s| s.settled_rect = Rect::NOTHING,
            "exotic glyph" => |s| s.exotic_glyph_violations.push("`✓` (U+2713 CHECK MARK)".into()),
        ]
    );

    assert!(find_exotic_glyph_violations(&["Plain ASCII [x] + -".into()]).is_empty());
    for &(glyph, _) in FORBIDDEN_EGUI_GLYPHS {
        assert!(
            !find_exotic_glyph_violations(&[format!("Label with {glyph}")]).is_empty(),
            "must flag forbidden glyph {glyph}"
        );
    }
}

#[test]
fn p44_m6_negative_operation_and_setup_inspector_verifiers() {
    assert_rejects_mutations!(
        assertion: Passes25dCapture {
            rendered_kinds: vec![
                OperationKind::Facing,
                OperationKind::Pocket2D,
                OperationKind::Contour2D,
                OperationKind::DrillBore,
                OperationKind::ThreadMill,
                OperationKind::ChamferTrace,
                OperationKind::VCarve,
                OperationKind::SlotUndercut,
                OperationKind::Dovetail,
                OperationKind::Deburr3D,
            ],
            edited_op_idx: 1,
            stepdown_before_mm: 2.0,
            stepdown_after_edit_mm: 3.0,
            status_after_edit: OperationStatus::Dirty,
            stepdown_after_undo_mm: 2.0,
            status_after_undo: OperationStatus::Clean,
        },
        verify_passes_25d_capture,
        [
            "still clean" => |c| c.status_after_edit = OperationStatus::Clean,
            "missing dovetail" => |c| c.rendered_kinds.retain(|k| *k != OperationKind::Dovetail),
        ]
    );
    assert_rejects_mutations!(
        assertion: Passes3dRotaryCapture {
            rendered_kinds: vec![
                OperationKind::Adaptive3D,
                OperationKind::Waterline3D,
                OperationKind::Parallel3D,
                OperationKind::Scallop3D,
                OperationKind::Pencil3D,
                OperationKind::Undercut3D,
                OperationKind::Rotary2Linear,
                OperationKind::Rotary4AxisSim,
            ],
            edited_op_idx: 2,
            stepover_before_mm: 0.5,
            stepover_after_edit_mm: 0.85,
            stepover_after_undo_mm: 0.5,
        },
        verify_passes_3d_rotary_capture,
        ["unchanged stepover" => |c| c.stepover_after_edit_mm = c.stepover_before_mm]
    );
    assert_rejects_mutations!(
        assertion_fields: OpSharedAdvisorCapture {
            rendered_tabs: vec![
                OperationTab::Tool,
                OperationTab::Geometry,
                OperationTab::Heights,
                OperationTab::Passes,
                OperationTab::Linking,
            ],
            advisor_had_hazard_before: true,
            advisor_button_found: true,
            fix_applied_via_ui: true,
            hazard_cleared_after_fix: true,
            undo_recorded_for_fix: true,
        },
        verify_op_shared_advisor_capture,
        [hazard_cleared_after_fix = false]
    );
    assert_rejects_mutations!(
        assertion_fields: SetupAllTabsCapture {
            rendered_tabs: vec![
                SetupTab::Wcs,
                SetupTab::Stock,
                SetupTab::Heights,
                SetupTab::Fixtures,
                SetupTab::Rotary,
            ],
            stock_margin_updated: true,
            height_clearance_updated: true,
            fixture_plate_configured: true,
            rotary_axis_updated: true,
            part_placement_updated: true,
        },
        verify_setup_all_tabs_capture,
        [part_placement_updated = false]
    );
}

#[test]
fn p44_m6_negative_modals_and_sketch_verifiers() {
    assert_rejects_mutations!(
        assertion_fields: ToolLibraryModalCapture {
            stability: valid_stability("chipcutter_tool_library_modal"),
            created_cutter: true,
            edited_geometry: true,
            cloned_cutter: true,
            deleted_cutter: true,
            managed_presets: true,
            imported_fusion_tools: 1,
            project_tool_inspector_rendered: true,
            project_tools_before: 0,
            project_tools_after_embed: 1,
            project_tools_after_undo: 0,
            global_tools_before: 10,
            global_tools_after: 11,
            presets_before: 1,
            presets_after: 2,
        },
        verify_tool_library_modal_capture,
        [imported_fusion_tools = 0]
    );
    assert_rejects_mutations!(
        assertion_fields: MachinePostModalsCapture {
            machine_stability: Some(valid_stability("chipcutter_machine_manager_modal")),
            post_stability: Some(valid_stability("chipcutter_post_profile_inspector_modal")),
            builtin_machine_readonly: true,
            custom_machine_cloned_edited_deleted: true,
            builtin_post_readonly: true,
            custom_post_cloned_edited_deleted: true,
            machine_save_dir: None,
            post_save_dir: None,
            builtin_machine_id: String::new(),
            custom_machine_id: None,
            builtin_post_id: String::new(),
            custom_post_id: None,
        },
        verify_machine_post_modals_capture,
        [builtin_machine_readonly = false]
    );
    assert_rejects_mutations!(
        assertion_fields: SettingsAndPropsCapture {
            settings_stability: Some(valid_stability("chipcutter_application_settings_modal")),
            project_props_stability: Some(valid_stability("chipcutter_project_properties_modal")),
            rendered_settings_sections: SettingsSection::ALL.to_vec(),
            theme_switched_both_ways: true,
            display_units_switched: true,
            prefs_toggled: true,
            mcp_controls_rendered: true,
            project_name_updated: true,
            project_material_updated: true,
        },
        verify_settings_and_props_capture,
        [theme_switched_both_ways = false]
    );
    assert_rejects_mutations!(
        assertion_fields: WizardsAndImportsCapture {
            flip_jig_stability: Some(valid_stability("chipcutter_flip_jig_wizard_modal")),
            fixture_plate_stability: Some(valid_stability("chipcutter_fixture_plate_wizard_modal")),
            soft_jaw_stability: Some(valid_stability("chipcutter_soft_jaw_wizard_modal")),
            mesh_import_stability: Some(valid_stability("chipcutter_mesh_import_modal")),
            vector_import_stability: Some(valid_stability("chipcutter_vector_import_modal")),
            flip_jig_applied: true,
            fixture_plate_applied: true,
            soft_jaw_applied: true,
            mesh_invalid_rejected: true,
            mesh_valid_imported: true,
            vector_invalid_rejected: true,
            vector_valid_imported: true,
        },
        verify_wizards_and_imports_capture,
        [vector_invalid_rejected = false]
    );
    assert_rejects_mutations!(
        assertion_fields: SketchAuthoringCapture {
            initial_entity_count: 1,
            authored_entity_count: 7,
            snapped_coords_aligned: true,
            entity_property_edited: true,
            construction_toggled: true,
            inspector_rendered_cleanly: true,
        },
        verify_sketch_authoring_capture,
        [snapped_coords_aligned = false]
    );
}

#[test]
fn p44_m6_negative_workspace_panes_shortcuts_gizmo_and_overlays_verifiers() {
    assert_rejects_mutations!(
        assertion_fields: BottomPanesCapture {
            sim_pane_rendered: true,
            playback_scrubbed_progress: 0.75,
            metrology_rendered: true,
            gcode_pane_rendered: true,
            gcode_has_program_lines: true,
            diagnostics_pane_rendered: true,
            diagnostics_filtered_and_cleared: true,
        },
        verify_bottom_panes_capture,
        [gcode_has_program_lines = false]
    );
    assert_rejects_mutations!(
        assertion_fields: BackplotInspectorCapture {
            initial_project_name: "Untitled Job".into(),
            initial_project_dirty: false,
            inspector_rendered: true,
            tool_and_stock_overridden: true,
            reverified_cleanly: true,
            exited_to_cam_mode: true,
            project_unmodified_after_exit: true,
        },
        verify_backplot_inspector_capture,
        [project_unmodified_after_exit = false]
    );
    assert_rejects_mutations!(
        assertion_fields: ShortcutsPaletteCapture {
            command_palette_stability: Some(valid_stability("chipcutter_command_palette")),
            cheatsheet_stability: Some(valid_stability("chipcutter_shortcut_cheatsheet")),
            about_stability: Some(valid_stability("chipcutter_about_modal")),
            palette_command_executed: true,
            shortcuts_toggled_cleanly: true,
            top_menus_and_toolbar_rendered: true,
            escape_cascade_clean: true,
        },
        verify_shortcuts_palette_capture,
        [escape_cascade_clean = false]
    );
    assert_rejects_mutations!(
        assertion_fields: WelcomeModalCapture {
            stability: valid_stability("chipcutter_welcome_modal"),
            sample_loaded_cleanly: true,
            recent_project_tracked: true,
            camera_fitted_to_workspace: true,
        },
        verify_welcome_modal_capture,
        [camera_fitted_to_workspace = false]
    );
    assert_rejects_mutations!(
        assertion_fields: PartGizmoKeepoutCapture {
            initial_translate_x_mm: 0.0,
            initial_rotate_z_deg: 0.0,
            snapped_translate_x_mm: 10.0,
            bypass_translate_x_mm: 12.37,
            rotated_z_deg: 30.0,
            undo_len_before_drag: 1,
            undo_len_after_drag: 2,
            translate_x_after_undo_mm: 0.0,
            keepout_inspector_rendered: true,
            keepout_clearance_updated: true,
        },
        verify_part_gizmo_keepout_capture,
        [undo_len_after_drag = 4, snapped_translate_x_mm = 12.3]
    );
    assert_rejects_mutations!(
        assertion: ViewportOverlaysCapture {
            wcs_origin_before: WcsOriginMode::StockBoxPoint { anchor: BoxAnchor27::TOP_CENTER },
            wcs_origin_after: WcsOriginMode::StockBoxPoint { anchor: BoxAnchor27::TOP_FRONT_LEFT },
            viewcube_snapped_camera: true,
            reach_legend_rendered: true,
            manual_tabs_after_place: 1,
            manual_tabs_after_remove: 0,
        },
        verify_viewport_overlays_capture,
        ["unchanged WCS" => |c| c.wcs_origin_after = c.wcs_origin_before.clone()]
    );
}
