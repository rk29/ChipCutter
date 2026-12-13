//! Rule 4 negative assertion unit tests for Phase 44 Milestone `p44-m6`:
//! proves every new GUI `StepParam` enum rejects invalid tokens, modal 10-frame stability and
//! exotic-Unicode-glyph verifiers reject regressions, and all 15 GUI inspector/modal/workspace/
//! gizmo verifiers deterministically reject defective outcomes with `StepError::Assertion`.

use chip_cam::{BoxAnchor27, OperationKind, OperationStatus, WcsOriginMode};
use chip_gui::panels::{OperationTab, SetupTab, settings::SettingsSection};
use egui::{Pos2, Rect};

use crate::{
    builders::gui_harness::{
        FORBIDDEN_EGUI_GLYPHS, ModalStabilityReport, find_exotic_glyph_violations,
        verify_modal_stability_report,
    },
    registry::StepError,
    steps::{
        gui::{
            inspectors_modals::{
                MachinePostModalsCapture, OpSharedAdvisorCapture, Passes3dRotaryCapture,
                Passes25dCapture, SettingsAndPropsCapture, SetupAllTabsCapture,
                SketchAuthoringCapture, ToolLibraryModalCapture, WizardsAndImportsCapture,
                verify_machine_post_modals_capture, verify_op_shared_advisor_capture,
                verify_passes_3d_rotary_capture, verify_passes_25d_capture,
                verify_settings_and_props_capture, verify_setup_all_tabs_capture,
                verify_sketch_authoring_capture, verify_tool_library_modal_capture,
                verify_wizards_and_imports_capture,
            },
            workspace_gizmos::{
                BackplotInspectorCapture, BottomPanesCapture, PartGizmoKeepoutCapture,
                ShortcutsPaletteCapture, ViewportOverlaysCapture, WelcomeModalCapture,
                verify_backplot_inspector_capture, verify_bottom_panes_capture,
                verify_part_gizmo_keepout_capture, verify_shortcuts_palette_capture,
                verify_viewport_overlays_capture, verify_welcome_modal_capture,
            },
        },
        params::{GuiModalKind, InspectorTabKind, InspectorTargetKind, WorkspaceShortcutKind},
    },
    template::{StepParam, is_valid_kebab_case},
};

fn ok_stability(window_id: &str) -> ModalStabilityReport {
    ModalStabilityReport {
        window_id: window_id.to_string(),
        frame_count: 10,
        settled_rect: Rect::from_min_size(Pos2::new(100.0, 100.0), egui::vec2(640.0, 480.0)),
        max_width_drift_px: 0.0,
        max_height_drift_px: 0.0,
        exotic_glyph_violations: Vec::new(),
        rendered_texts: vec!["OK".to_string()],
    }
}

#[test]
fn p44_m6_step_param_enums_validate_kebab_case_and_reject_invalid_tokens() {
    for tok in GuiModalKind::VARIANTS {
        assert!(is_valid_kebab_case(tok), "bad GuiModalKind token: {tok}");
        let Some(parsed) = GuiModalKind::parse(tok) else {
            panic!("GuiModalKind variant '{tok}' must parse");
        };
        assert!(!parsed.window_id().is_empty());
    }
    for tok in InspectorTabKind::VARIANTS {
        assert!(
            is_valid_kebab_case(tok),
            "bad InspectorTabKind token: {tok}"
        );
        assert!(InspectorTabKind::parse(tok).is_some());
    }
    for tok in InspectorTargetKind::VARIANTS {
        assert!(
            is_valid_kebab_case(tok),
            "bad InspectorTargetKind token: {tok}"
        );
        assert!(InspectorTargetKind::parse(tok).is_some());
    }
    for tok in WorkspaceShortcutKind::VARIANTS {
        assert!(
            is_valid_kebab_case(tok),
            "bad WorkspaceShortcutKind token: {tok}"
        );
        assert!(WorkspaceShortcutKind::parse(tok).is_some());
    }

    for bad in [
        "",
        "ToolLibrary",
        "tool_library",
        "settings-modal",
        "passes_25d",
        "unknown-tab",
        "unknown-target",
        "unknown-shortcut",
        "escape_cascade",
    ] {
        assert!(GuiModalKind::parse(bad).is_none(), "should reject {bad}");
        assert!(
            InspectorTabKind::parse(bad).is_none(),
            "should reject {bad}"
        );
        assert!(
            InspectorTargetKind::parse(bad).is_none(),
            "should reject {bad}"
        );
        assert!(
            WorkspaceShortcutKind::parse(bad).is_none(),
            "should reject {bad}"
        );
    }
}

#[test]
fn p44_m6_negative_modal_stability_and_exotic_glyph_guards() {
    let base = ok_stability("chipcutter_settings_modal");
    assert!(verify_modal_stability_report("settings", &base).is_ok());

    let mut too_few_frames = base.clone();
    too_few_frames.frame_count = 4;
    assert!(matches!(
        verify_modal_stability_report("settings", &too_few_frames),
        Err(StepError::Assertion(_))
    ));

    let mut width_drift = base.clone();
    width_drift.max_width_drift_px = 1.5;
    assert!(matches!(
        verify_modal_stability_report("settings", &width_drift),
        Err(StepError::Assertion(_))
    ));

    let mut height_drift = base.clone();
    height_drift.max_height_drift_px = 2.2;
    assert!(matches!(
        verify_modal_stability_report("settings", &height_drift),
        Err(StepError::Assertion(_))
    ));

    let mut bad_rect = base.clone();
    bad_rect.settled_rect = Rect::NOTHING;
    assert!(matches!(
        verify_modal_stability_report("settings", &bad_rect),
        Err(StepError::Assertion(_))
    ));

    let mut bad_glyph = base;
    bad_glyph
        .exotic_glyph_violations
        .push("`✓` (U+2713 CHECK MARK)".to_string());
    assert!(matches!(
        verify_modal_stability_report("settings", &bad_glyph),
        Err(StepError::Assertion(_))
    ));

    assert!(find_exotic_glyph_violations(&["Plain ASCII [x] + -".to_string()]).is_empty());
    for &(glyph, _) in FORBIDDEN_EGUI_GLYPHS {
        let hits = find_exotic_glyph_violations(&[format!("Label with {glyph}")]);
        assert!(!hits.is_empty(), "must flag forbidden glyph {glyph}");
    }
}

#[test]
fn p44_m6_negative_operation_and_setup_inspector_verifiers() {
    // 1. Passes 2.5D & specialty
    let base_25d = Passes25dCapture {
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
    };
    assert!(verify_passes_25d_capture(&base_25d).is_ok());

    let mut still_clean = base_25d.clone();
    still_clean.status_after_edit = OperationStatus::Clean;
    assert!(matches!(
        verify_passes_25d_capture(&still_clean),
        Err(StepError::Assertion(_))
    ));

    let mut missing_dovetail = base_25d;
    missing_dovetail
        .rendered_kinds
        .retain(|k| *k != OperationKind::Dovetail);
    assert!(matches!(
        verify_passes_25d_capture(&missing_dovetail),
        Err(StepError::Assertion(_))
    ));

    // 2. Passes 3D & rotary
    let base_3d = Passes3dRotaryCapture {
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
    };
    assert!(verify_passes_3d_rotary_capture(&base_3d).is_ok());
    let mut unchanged_3d = base_3d;
    unchanged_3d.stepover_after_edit_mm = unchanged_3d.stepover_before_mm;
    assert!(matches!(
        verify_passes_3d_rotary_capture(&unchanged_3d),
        Err(StepError::Assertion(_))
    ));

    // 3. Shared op tabs + advisor
    let base_adv = OpSharedAdvisorCapture {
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
    };
    assert!(verify_op_shared_advisor_capture(&base_adv).is_ok());
    let mut uncleared = base_adv;
    uncleared.hazard_cleared_after_fix = false;
    assert!(matches!(
        verify_op_shared_advisor_capture(&uncleared),
        Err(StepError::Assertion(_))
    ));

    // 4. Setup all tabs
    let base_setup = SetupAllTabsCapture {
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
    };
    assert!(verify_setup_all_tabs_capture(&base_setup).is_ok());
    let mut bad_setup = base_setup;
    bad_setup.part_placement_updated = false;
    assert!(matches!(
        verify_setup_all_tabs_capture(&bad_setup),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn p44_m6_negative_modals_and_sketch_verifiers() {
    // 5. Tool library
    let base_tl = ToolLibraryModalCapture {
        stability: ok_stability("chipcutter_tool_library_modal"),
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
    };
    assert!(verify_tool_library_modal_capture(&base_tl).is_ok());
    let mut bad_tl = base_tl;
    bad_tl.imported_fusion_tools = 0;
    assert!(matches!(
        verify_tool_library_modal_capture(&bad_tl),
        Err(StepError::Assertion(_))
    ));

    // 6. Machine & post modals
    let base_mp = MachinePostModalsCapture {
        machine_stability: Some(ok_stability("chipcutter_machine_manager_modal")),
        post_stability: Some(ok_stability("chipcutter_post_profile_inspector_modal")),
        builtin_machine_readonly: true,
        custom_machine_cloned_edited_deleted: true,
        builtin_post_readonly: true,
        custom_post_cloned_edited_deleted: true,
    };
    assert!(verify_machine_post_modals_capture(&base_mp).is_ok());
    let mut bad_mp = base_mp;
    bad_mp.builtin_machine_readonly = false;
    assert!(matches!(
        verify_machine_post_modals_capture(&bad_mp),
        Err(StepError::Assertion(_))
    ));

    // 7. Settings & project properties
    let base_sp = SettingsAndPropsCapture {
        settings_stability: Some(ok_stability("chipcutter_application_settings_modal")),
        project_props_stability: Some(ok_stability("chipcutter_project_properties_modal")),
        rendered_settings_sections: SettingsSection::ALL.to_vec(),
        theme_switched_both_ways: true,
        display_units_switched: true,
        prefs_toggled: true,
        mcp_controls_rendered: true,
        project_name_updated: true,
        project_material_updated: true,
    };
    assert!(verify_settings_and_props_capture(&base_sp).is_ok());
    let mut bad_sp = base_sp;
    bad_sp.theme_switched_both_ways = false;
    assert!(matches!(
        verify_settings_and_props_capture(&bad_sp),
        Err(StepError::Assertion(_))
    ));

    // 8. Workholding wizards & mesh/vector imports
    let base_wi = WizardsAndImportsCapture {
        flip_jig_stability: Some(ok_stability("chipcutter_flip_jig_wizard_modal")),
        fixture_plate_stability: Some(ok_stability("chipcutter_fixture_plate_wizard_modal")),
        soft_jaw_stability: Some(ok_stability("chipcutter_soft_jaw_wizard_modal")),
        mesh_import_stability: Some(ok_stability("chipcutter_mesh_import_modal")),
        vector_import_stability: Some(ok_stability("chipcutter_vector_import_modal")),
        flip_jig_applied: true,
        fixture_plate_applied: true,
        soft_jaw_applied: true,
        mesh_invalid_rejected: true,
        mesh_valid_imported: true,
        vector_invalid_rejected: true,
        vector_valid_imported: true,
    };
    assert!(verify_wizards_and_imports_capture(&base_wi).is_ok());
    let mut bad_wi = base_wi;
    bad_wi.vector_invalid_rejected = false;
    assert!(matches!(
        verify_wizards_and_imports_capture(&bad_wi),
        Err(StepError::Assertion(_))
    ));

    // 9. Sketch authoring
    let base_sk = SketchAuthoringCapture {
        initial_entity_count: 1,
        authored_entity_count: 7,
        snapped_coords_aligned: true,
        entity_property_edited: true,
        construction_toggled: true,
        inspector_rendered_cleanly: true,
    };
    assert!(verify_sketch_authoring_capture(&base_sk).is_ok());
    let mut bad_sk = base_sk;
    bad_sk.snapped_coords_aligned = false;
    assert!(matches!(
        verify_sketch_authoring_capture(&bad_sk),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn p44_m6_negative_workspace_panes_shortcuts_gizmo_and_overlays_verifiers() {
    // 10. Bottom panes
    let base_bp = BottomPanesCapture {
        sim_pane_rendered: true,
        playback_scrubbed_progress: 0.75,
        metrology_rendered: true,
        gcode_pane_rendered: true,
        gcode_has_program_lines: true,
        diagnostics_pane_rendered: true,
        diagnostics_filtered_and_cleared: true,
    };
    assert!(verify_bottom_panes_capture(&base_bp).is_ok());
    let mut bad_bp = base_bp;
    bad_bp.gcode_has_program_lines = false;
    assert!(matches!(
        verify_bottom_panes_capture(&bad_bp),
        Err(StepError::Assertion(_))
    ));

    // 11. Backplot inspector
    let base_backplot = BackplotInspectorCapture {
        initial_project_name: "Untitled Job".to_string(),
        initial_project_dirty: false,
        inspector_rendered: true,
        tool_and_stock_overridden: true,
        reverified_cleanly: true,
        exited_to_cam_mode: true,
        project_unmodified_after_exit: true,
    };
    assert!(verify_backplot_inspector_capture(&base_backplot).is_ok());
    let mut bad_backplot = base_backplot;
    bad_backplot.project_unmodified_after_exit = false;
    assert!(matches!(
        verify_backplot_inspector_capture(&bad_backplot),
        Err(StepError::Assertion(_))
    ));

    // 12. Shortcuts & command palette
    let base_sc = ShortcutsPaletteCapture {
        command_palette_stability: Some(ok_stability("chipcutter_command_palette")),
        cheatsheet_stability: Some(ok_stability("chipcutter_shortcut_cheatsheet")),
        about_stability: Some(ok_stability("chipcutter_about_modal")),
        palette_command_executed: true,
        shortcuts_toggled_cleanly: true,
        top_menus_and_toolbar_rendered: true,
        escape_cascade_clean: true,
    };
    assert!(verify_shortcuts_palette_capture(&base_sc).is_ok());
    let mut bad_sc = base_sc;
    bad_sc.escape_cascade_clean = false;
    assert!(matches!(
        verify_shortcuts_palette_capture(&bad_sc),
        Err(StepError::Assertion(_))
    ));

    // 13. Welcome modal
    let base_wel = WelcomeModalCapture {
        stability: ok_stability("chipcutter_welcome_modal"),
        sample_loaded_cleanly: true,
        recent_project_tracked: true,
        camera_fitted_to_workspace: true,
    };
    assert!(verify_welcome_modal_capture(&base_wel).is_ok());
    let mut bad_wel = base_wel;
    bad_wel.camera_fitted_to_workspace = false;
    assert!(matches!(
        verify_welcome_modal_capture(&bad_wel),
        Err(StepError::Assertion(_))
    ));

    // 14. Part transform gizmo + keep-out inspector
    let base_gz = PartGizmoKeepoutCapture {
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
    };
    assert!(verify_part_gizmo_keepout_capture(&base_gz).is_ok());
    let mut bad_gz_undo = base_gz.clone();
    bad_gz_undo.undo_len_after_drag = 4;
    assert!(matches!(
        verify_part_gizmo_keepout_capture(&bad_gz_undo),
        Err(StepError::Assertion(_))
    ));
    let mut bad_gz_snap = base_gz;
    bad_gz_snap.snapped_translate_x_mm = 12.3;
    assert!(matches!(
        verify_part_gizmo_keepout_capture(&bad_gz_snap),
        Err(StepError::Assertion(_))
    ));

    // 15. Viewport overlays
    let base_ov = ViewportOverlaysCapture {
        wcs_origin_before: WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27::TOP_CENTER,
        },
        wcs_origin_after: WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27::TOP_FRONT_LEFT,
        },
        viewcube_snapped_camera: true,
        reach_legend_rendered: true,
        manual_tabs_after_place: 1,
        manual_tabs_after_remove: 0,
    };
    assert!(verify_viewport_overlays_capture(&base_ov).is_ok());
    let mut bad_ov = base_ov;
    bad_ov.wcs_origin_after = bad_ov.wcs_origin_before.clone();
    assert!(matches!(
        verify_viewport_overlays_capture(&bad_ov),
        Err(StepError::Assertion(_))
    ));
}
