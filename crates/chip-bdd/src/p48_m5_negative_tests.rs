//! Deterministic negative-assertion unit tests for Milestone `p48-m5` (`behavior/gui/` behavioral
//! clarity, Scenario Outline matrices, Measure-tool pattern showcase, and standalone Undo/Redo).
//!
//! Proves that:
//! - Every new `StepParam` domain enum in `steps::params::gui_p48_m5` accepts every registered
//!   `kebab-case` token and rejects empty, PascalCase, snake_case, trailing-space, and unknown
//!   tokens.
//! - Every new or decomposed GUI `Then` verifier (Signature Showcase Measure-tool pattern
//!   verifiers, inspectors/modals splits, R3 inspector/setup/browser splits, and R4
//!   settings/gcode/simulation/wizard/sketch/import/shell/m8 splits) accepts valid observations
//!   and rejects defective, drifted, blank, or mismatched observations cleanly.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use chip_gui::panels::settings::SettingsSection;
use egui::{Pos2, Rect, vec2};

use crate::{
    builders::gui_harness::ModalStabilityReport,
    driver::{
        BrowserNonSetupMenusCapture, BrowserSetupOpsFixtureMenusCapture, GuiM8BackplotGcodeCapture,
        GuiM8PickingOrientationCapture, GuiM8SettingsPropsPostCapture, GuiM8SpecialtyCardsCapture,
        GuiM8ToolbarSamplesCapture, GuiM8ViewportOverlayCapture, GuiM8WizardsVectorCapture,
        GuiR4AsyncLoaderCapture, GuiR4DockPanesCapture, GuiR4ExtendedMcpCapture,
        GuiR4GcodePreviewCapture, GuiR4ImportModalsCapture, GuiR4MenusCommandsCapture,
        GuiR4SettingsCapture, GuiR4SimulationUiCapture, GuiR4SketchEditorCapture,
        GuiR4ViewportPickingCapture, GuiR4WorkholdingWizardCapture, GuiViewportRenderStats,
        OpPasses25dCapture, SetupFixturesCatalogCapture, SetupStockStepCapture,
        SetupWcsOriginStepCapture,
        p47_types::{
            P47MeasuredPairObs, P47PatternMeasureObs, P47PatternUndoObs, P47TabUndoIsolationObs,
        },
    },
    steps::{
        gui::{
            inspectors_modals::{
                MachinePostModalsCapture, SettingsAndPropsCapture, SketchAuthoringCapture,
                ToolLibraryModalCapture, WizardsAndImportsCapture, verify_import_dialog_corrupt,
                verify_import_dialog_valid, verify_machine_manager_modal,
                verify_post_profile_modal, verify_project_properties_modal_only,
                verify_settings_modal_only, verify_single_workholding_wizard,
                verify_sketch_construction_toggled, verify_sketch_entity_renamed,
                verify_sketch_snapped_authoring, verify_tool_library_clone_delete,
                verify_tool_library_create_edit_preset, verify_tool_library_embed_undo,
                verify_tool_library_fusion_and_embed,
            },
            inspectors_r3_p45::{
                operation_steps::verify_op_passes_25d_strategy,
                setup_steps::{
                    verify_fixture_catalog_family, verify_single_raw_stock_mode,
                    verify_single_wcs_origin_source, verify_stock_carryover_undo,
                },
                tool_browser_steps::{
                    verify_browser_fixture_delete_undo, verify_browser_non_setup_category,
                    verify_browser_setup_category,
                },
            },
            p47_tabs_and_nesting_ui::{
                verify_mirror_x_measure_symmetry, verify_pattern_instance_count,
                verify_pattern_undo_restored_pose, verify_polar_pattern_measure_radius,
                verify_rect_pattern_measure_gaps, verify_tab_undo_isolation,
            },
            shell_panels_r4_p45::{
                m8_steps::{
                    verify_m8_backplot_stock_modes, verify_m8_builtin_sample_loaders,
                    verify_m8_gcode_split_preview_export, verify_m8_modal_options,
                    verify_m8_picking_orientation_undo, verify_m8_post_profile_clone_and_tabs,
                    verify_m8_settings_mcp_and_custom_material, verify_m8_specialty_card,
                    verify_m8_toolbar_and_reload_banner,
                    verify_m8_viewport_gpu_heightfield_cutters_measure,
                    verify_m8_viewport_rotary_sector_and_gpu_cylinder,
                },
                settings_sim_vp::{
                    verify_r4_gcode_export_safety_gates,
                    verify_r4_gcode_preview_profile_and_backplot,
                    verify_r4_gcode_preview_split_and_inspector, verify_r4_machine_manager_applied,
                    verify_r4_machine_manager_cloned, verify_r4_machine_manager_cloned_absent,
                    verify_r4_machine_manager_count_decreased,
                    verify_r4_machine_manager_edited_tabs, verify_r4_machine_manager_search,
                    verify_r4_machine_manager_stability, verify_r4_settings_section_group,
                    verify_r4_simulation_at_end, verify_r4_simulation_gouge_tol_default,
                    verify_r4_simulation_metrology_cards, verify_r4_simulation_multi_setup_summary,
                    verify_r4_simulation_next_op_and_tool, verify_r4_simulation_paused,
                    verify_r4_simulation_playing, verify_r4_simulation_scrub_dist,
                    verify_r4_simulation_stepped_backward, verify_r4_simulation_stepped_forward,
                },
                shell_picking::{
                    verify_r4_async_corrupt_asset, verify_r4_async_valid_loaders,
                    verify_r4_backplot_workspace_panes, verify_r4_delete_operation_undo,
                    verify_r4_dock_panes_only, verify_r4_extended_mcp_controls_invalid,
                    verify_r4_extended_mcp_controls_positive,
                    verify_r4_operation_commands_and_properties,
                    verify_r4_top_menus_and_setup_actions,
                    verify_r4_viewport_picking_sketch_tabs_measure_gizmo,
                    verify_r4_viewport_picking_wcs_and_ops, verify_r4_workspace_in_backplot_mode,
                    verify_r4_workspace_in_cam_mode,
                },
                wizards_sketch::{
                    verify_r4_import_modal_single, verify_r4_sketch_editor_entities_and_controls,
                    verify_r4_sketch_editor_quick_primitives_and_ops,
                    verify_r4_workholding_wizard_apply, verify_r4_workholding_wizard_undo,
                },
            },
        },
        params::{
            AsyncCorruptAssetParam, BottomWorkspacePaneParam, BrowserCtxUndoAction,
            BrowserNodeMenuCategoryParam, BrowserSetupMenuCategoryParam, GizmoDragHandleParam,
            GuiWorkholdingWizard, ImportDialogFormatParam, InteractiveSketchShapeParam,
            M8ModalOptionsParam, MouseNavPresetParam, OpPasses25dStrategyParam, PartPatternUiMode,
            RawStockModeChoice, SettingsSectionGroupParam, SetupInspectorTabParam,
            SpecialtyInspectorCardParam, ViewportOverlayKindParam, WallFinishToggleParam,
            WaterlineStepdownModeParam, WcsOriginSourceChoice, WorkholdingFixtureCatalogParam,
            WorkholdingWizardParam,
        },
    },
    template::{StepParam, is_valid_kebab_case},
};

fn valid_stability(id: &str) -> ModalStabilityReport {
    ModalStabilityReport {
        window_id: id.to_string(),
        frame_count: 10,
        settled_rect: Rect::from_min_size(Pos2::new(80.0, 60.0), vec2(520.0, 440.0)),
        max_width_drift_px: 0.0,
        max_height_drift_px: 0.0,
        exotic_glyph_violations: Vec::new(),
        rendered_texts: vec!["OK".to_string()],
    }
}

fn valid_render_stats() -> GuiViewportRenderStats {
    GuiViewportRenderStats {
        width: 320,
        height: 240,
        png_byte_len: 8_192,
        decoded_width: 320,
        decoded_height: 240,
        total_pixels: 320 * 240,
        non_background_pixels: 12_000,
        distinct_quantized_colors: 20,
        diff_pixels_vs_baseline: 1_800,
        mean_abs_rgb_delta_vs_baseline: 4.5,
    }
}

fn assert_step_param_hygiene<T: StepParam>() {
    assert!(
        T::VARIANTS.len() >= 2,
        "{} must define at least 2 variants",
        T::TYPE_NAME
    );
    for &tok in T::VARIANTS {
        assert!(
            is_valid_kebab_case(tok),
            "{} token '{tok}' is not valid kebab-case",
            T::TYPE_NAME
        );
        assert!(
            T::parse(tok).is_some(),
            "{} failed to parse registered token '{tok}'",
            T::TYPE_NAME
        );
    }
    for bad in [
        "",
        "InvalidToken",
        "snake_case",
        " unknown",
        "nonexistent-x",
    ] {
        assert!(
            T::parse(bad).is_none(),
            "{} erroneously accepted malformed token '{bad}'",
            T::TYPE_NAME
        );
    }
}

#[test]
fn p48_m5_all_new_step_param_enums_validate_strictly() {
    assert_step_param_hygiene::<BrowserCtxUndoAction>();
    assert_step_param_hygiene::<MouseNavPresetParam>();
    assert_step_param_hygiene::<InteractiveSketchShapeParam>();
    assert_step_param_hygiene::<SetupInspectorTabParam>();
    assert_step_param_hygiene::<WorkholdingWizardParam>();
    assert_step_param_hygiene::<ImportDialogFormatParam>();
    assert_step_param_hygiene::<BottomWorkspacePaneParam>();
    assert_step_param_hygiene::<ViewportOverlayKindParam>();
    assert_step_param_hygiene::<OpPasses25dStrategyParam>();
    assert_step_param_hygiene::<WorkholdingFixtureCatalogParam>();
    assert_step_param_hygiene::<BrowserNodeMenuCategoryParam>();
    assert_step_param_hygiene::<BrowserSetupMenuCategoryParam>();
    assert_step_param_hygiene::<SettingsSectionGroupParam>();
    assert_step_param_hygiene::<AsyncCorruptAssetParam>();
    assert_step_param_hygiene::<SpecialtyInspectorCardParam>();
    assert_step_param_hygiene::<M8ModalOptionsParam>();
    assert_step_param_hygiene::<WaterlineStepdownModeParam>();
    assert_step_param_hygiene::<WallFinishToggleParam>();
    assert_step_param_hygiene::<GizmoDragHandleParam>();
}

#[test]
fn p48_m5_showcase_pattern_measure_and_undo_verifiers_reject_defects() {
    let pair = |label: &str, dx: f64, dy: f64, dz: f64| P47MeasuredPairObs {
        label: label.to_string(),
        distance_3d_mm: (dx * dx + dy * dy + dz * dz).sqrt(),
        distance_xy_mm: dx.hypot(dy),
        delta_x_mm: dx,
        delta_y_mm: dy,
        delta_z_mm: dz,
    };

    let rect_obs = P47PatternMeasureObs {
        mode: PartPatternUiMode::RectangularArray,
        placement_count_before: 1,
        placement_count_after: 6,
        pre_pattern_translate_mm: [1.0, 2.0, 0.0],
        pre_pattern_rotate_deg: [0.0, 0.0, 15.0],
        instance_centers_wcs: Vec::new(),
        instance_angles_deg: Vec::new(),
        instance_rot_z_deg: Vec::new(),
        mirrored_flags: vec![false; 6],
        mirror_plane_x_mm: None,
        pairs: vec![
            pair("r1_c1_c2", 95.0, 0.0, 0.0),
            pair("r1_c2_c3", 95.0, 0.0, 0.0),
            pair("r2_c1_c2", 95.0, 0.0, 0.0),
            pair("r2_c2_c3", 95.0, 0.0, 0.0),
            pair("c1_r1_r2", 0.0, 72.0, 0.0),
        ],
    };
    assert!(verify_pattern_instance_count(&rect_obs, 6).is_ok());
    assert!(verify_pattern_instance_count(&rect_obs, 5).is_err());
    assert!(verify_rect_pattern_measure_gaps(&rect_obs, 95.0, 72.0).is_ok());
    assert!(verify_rect_pattern_measure_gaps(&rect_obs, 96.0, 72.0).is_err());
    let mut bad_rect = rect_obs.clone();
    bad_rect.pairs[4].delta_y_mm = 70.0;
    assert!(verify_rect_pattern_measure_gaps(&bad_rect, 95.0, 72.0).is_err());

    let polar_obs = P47PatternMeasureObs {
        mode: PartPatternUiMode::PolarArray,
        placement_count_before: 1,
        placement_count_after: 6,
        pre_pattern_translate_mm: [0.0; 3],
        pre_pattern_rotate_deg: [0.0; 3],
        instance_centers_wcs: Vec::new(),
        instance_angles_deg: vec![0.0, 60.0, 120.0, 180.0, 240.0, 300.0],
        instance_rot_z_deg: vec![0.0, 60.0, 120.0, 180.0, 240.0, 300.0],
        mirrored_flags: vec![false; 6],
        mirror_plane_x_mm: None,
        pairs: (0..6)
            .map(|i| pair(&format!("polar_{i}"), 80.0, 0.0, 0.0))
            .collect(),
    };
    assert!(verify_polar_pattern_measure_radius(&polar_obs, 6, 80.0).is_ok());
    assert!(verify_polar_pattern_measure_radius(&polar_obs, 6, 85.0).is_err());
    let mut bad_polar = polar_obs.clone();
    bad_polar.instance_rot_z_deg[2] = 90.0;
    assert!(verify_polar_pattern_measure_radius(&bad_polar, 6, 80.0).is_err());

    let mirror_obs = P47PatternMeasureObs {
        mode: PartPatternUiMode::Mirrored,
        placement_count_before: 1,
        placement_count_after: 2,
        pre_pattern_translate_mm: [0.0; 3],
        pre_pattern_rotate_deg: [0.0; 3],
        instance_centers_wcs: vec![[30.0, 10.0, 5.0], [110.0, 10.0, 5.0]],
        instance_angles_deg: Vec::new(),
        instance_rot_z_deg: Vec::new(),
        mirrored_flags: vec![false, true],
        mirror_plane_x_mm: Some(70.0),
        pairs: vec![
            pair("p1_to_axis", 40.0, 0.0, 0.0),
            pair("p2_to_axis", 40.0, 0.0, 0.0),
            pair("p1_to_p2", 80.0, 0.0, 0.0),
        ],
    };
    assert!(verify_mirror_x_measure_symmetry(&mirror_obs, 70.0).is_ok());
    assert!(verify_mirror_x_measure_symmetry(&mirror_obs, 75.0).is_err());
    let mut bad_mirror = mirror_obs.clone();
    bad_mirror.mirrored_flags[1] = false;
    assert!(verify_mirror_x_measure_symmetry(&bad_mirror, 70.0).is_err());

    let undo_ok = P47PatternUndoObs {
        undo_succeeded: true,
        placement_count_after_undo: 1,
        translate_after_undo: Some([1.0, 2.0, 0.0]),
        rotate_after_undo: Some([0.0, 0.0, 15.0]),
    };
    assert!(verify_pattern_undo_restored_pose(&rect_obs, &undo_ok).is_ok());
    let mut bad_undo = undo_ok.clone();
    bad_undo.translate_after_undo = Some([2.0, 2.0, 0.0]);
    assert!(verify_pattern_undo_restored_pose(&rect_obs, &bad_undo).is_err());

    let tab_iso = P47TabUndoIsolationObs {
        undo_succeeded: true,
        tab_a_name_after_undo: "OrigA".into(),
        expected_tab_a_original: "OrigA".into(),
        tab_b_name_after_undo: "EditedB".into(),
        expected_tab_b_edited: "EditedB".into(),
        tab_b_undo_len_after: 1,
    };
    assert!(verify_tab_undo_isolation(&tab_iso).is_ok());
    let mut bad_tab_iso = tab_iso.clone();
    bad_tab_iso.tab_b_undo_len_after = 0;
    assert!(verify_tab_undo_isolation(&bad_tab_iso).is_err());
}

#[test]
fn p48_m5_inspectors_modals_granular_verifiers_reject_defects() {
    let sk = SketchAuthoringCapture {
        initial_entity_count: 1,
        authored_entity_count: 7,
        snapped_coords_aligned: true,
        entity_property_edited: true,
        construction_toggled: true,
        inspector_rendered_cleanly: true,
    };
    assert!(verify_sketch_snapped_authoring(&sk).is_ok());
    assert!(verify_sketch_construction_toggled(&sk).is_ok());
    assert!(verify_sketch_entity_renamed(&sk).is_ok());
    let mut bad_sk = sk.clone();
    bad_sk.construction_toggled = false;
    assert!(verify_sketch_construction_toggled(&bad_sk).is_err());
    bad_sk.entity_property_edited = false;
    assert!(verify_sketch_entity_renamed(&bad_sk).is_err());
    bad_sk.snapped_coords_aligned = false;
    assert!(verify_sketch_snapped_authoring(&bad_sk).is_err());

    let tl = ToolLibraryModalCapture {
        stability: valid_stability("tl"),
        created_cutter: true,
        edited_geometry: true,
        cloned_cutter: true,
        deleted_cutter: true,
        managed_presets: true,
        imported_fusion_tools: 2,
        project_tool_inspector_rendered: true,
        project_tools_before: 1,
        project_tools_after_embed: 2,
        project_tools_after_undo: 1,
        global_tools_before: 10,
        global_tools_after: 11,
        presets_before: 1,
        presets_after: 2,
    };
    assert!(verify_tool_library_create_edit_preset(&tl).is_ok());
    assert!(verify_tool_library_clone_delete(&tl).is_ok());
    assert!(verify_tool_library_fusion_and_embed(&tl).is_ok());
    assert!(verify_tool_library_embed_undo(&tl).is_ok());
    let mut bad_tl = tl.clone();
    bad_tl.project_tools_after_undo = 2;
    assert!(verify_tool_library_embed_undo(&bad_tl).is_err());
    bad_tl.deleted_cutter = false;
    assert!(verify_tool_library_clone_delete(&bad_tl).is_err());
    bad_tl.managed_presets = false;
    assert!(verify_tool_library_create_edit_preset(&bad_tl).is_err());
    bad_tl.imported_fusion_tools = 0;
    assert!(verify_tool_library_fusion_and_embed(&bad_tl).is_err());

    let mp = MachinePostModalsCapture {
        machine_stability: Some(valid_stability("mm")),
        post_stability: Some(valid_stability("pp")),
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
    };
    assert!(verify_machine_manager_modal(&mp).is_ok());
    assert!(verify_post_profile_modal(&mp).is_ok());
    let mut bad_mp = mp.clone();
    bad_mp.custom_post_cloned_edited_deleted = false;
    assert!(verify_post_profile_modal(&bad_mp).is_err());
    bad_mp.builtin_machine_readonly = false;
    assert!(verify_machine_manager_modal(&bad_mp).is_err());

    let sp = SettingsAndPropsCapture {
        settings_stability: Some(valid_stability("set")),
        project_props_stability: Some(valid_stability("props")),
        rendered_settings_sections: vec![
            SettingsSection::General,
            SettingsSection::Viewport,
            SettingsSection::Simulation,
            SettingsSection::Machine,
            SettingsSection::McpServer,
        ],
        theme_switched_both_ways: true,
        display_units_switched: true,
        prefs_toggled: true,
        mcp_controls_rendered: true,
        project_name_updated: true,
        project_material_updated: true,
    };
    assert!(verify_settings_modal_only(&sp).is_ok());
    assert!(verify_project_properties_modal_only(&sp).is_ok());
    let mut bad_sp = sp.clone();
    bad_sp.display_units_switched = false;
    assert!(verify_settings_modal_only(&bad_sp).is_err());
    bad_sp.project_material_updated = false;
    assert!(verify_project_properties_modal_only(&bad_sp).is_err());

    let wiz = WizardsAndImportsCapture {
        flip_jig_stability: Some(valid_stability("fj")),
        fixture_plate_stability: Some(valid_stability("fp")),
        soft_jaw_stability: Some(valid_stability("sj")),
        mesh_import_stability: Some(valid_stability("mi")),
        vector_import_stability: Some(valid_stability("vi")),
        flip_jig_applied: true,
        fixture_plate_applied: true,
        soft_jaw_applied: true,
        mesh_invalid_rejected: true,
        mesh_valid_imported: true,
        vector_invalid_rejected: true,
        vector_valid_imported: true,
    };
    for kind in [
        WorkholdingWizardParam::FlipJig,
        WorkholdingWizardParam::FixturePlate,
        WorkholdingWizardParam::SoftJaw,
    ] {
        assert!(verify_single_workholding_wizard(&wiz, kind).is_ok());
    }
    let mut bad_wiz = wiz.clone();
    bad_wiz.soft_jaw_applied = false;
    assert!(verify_single_workholding_wizard(&bad_wiz, WorkholdingWizardParam::SoftJaw).is_err());

    assert!(verify_import_dialog_valid(&wiz, ImportDialogFormatParam::Mesh).is_ok());
    assert!(verify_import_dialog_corrupt(&wiz, ImportDialogFormatParam::Vector).is_ok());
    let mut bad_imp = wiz.clone();
    bad_imp.mesh_valid_imported = false;
    assert!(verify_import_dialog_valid(&bad_imp, ImportDialogFormatParam::Mesh).is_err());
    bad_imp.vector_invalid_rejected = false;
    assert!(verify_import_dialog_corrupt(&bad_imp, ImportDialogFormatParam::Vector).is_err());
}

#[test]
fn p48_m5_r3_granular_verifiers_reject_defects() {
    let passes = OpPasses25dCapture {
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
        frames_audited: 2,
    };
    for strat in [
        OpPasses25dStrategyParam::Facing,
        OpPasses25dStrategyParam::Pocket2d,
        OpPasses25dStrategyParam::Contour2d,
        OpPasses25dStrategyParam::DrillBore,
        OpPasses25dStrategyParam::ThreadMill,
        OpPasses25dStrategyParam::ChamferTrace,
        OpPasses25dStrategyParam::VCarve,
        OpPasses25dStrategyParam::SlotUndercut,
        OpPasses25dStrategyParam::Dovetail,
    ] {
        assert!(verify_op_passes_25d_strategy(&passes, strat).is_ok());
    }
    let mut bad_passes = passes.clone();
    bad_passes.slot_undercut_and_dovetail_updated = false;
    assert!(
        verify_op_passes_25d_strategy(&bad_passes, OpPasses25dStrategyParam::Dovetail).is_err()
    );

    let stock_step = SetupStockStepCapture {
        mode: Some(RawStockModeChoice::FixedBox),
        fixed_box_x_alignments_switched: 3,
        fixed_box_y_alignments_switched: 3,
        fixed_box_z_alignments_switched: 3,
        fixed_box_allowances_rendered: true,
        cylinder_axes_switched: 3,
        cylinder_mode_active: true,
        asymmetric_xy_toggled: true,
        saw_rounding_toggled: true,
        stock_orientation_cleared_shift: true,
        carryover_enabled_on_setup2: true,
        pure_2d_stock_rendered: true,
        undo_restored_stock: true,
        frames_audited: 2,
        ..Default::default()
    };
    assert!(verify_single_raw_stock_mode(&stock_step, RawStockModeChoice::FixedBox).is_ok());
    assert!(verify_single_raw_stock_mode(&stock_step, RawStockModeChoice::RelativeBox).is_err());
    assert!(verify_stock_carryover_undo(&stock_step).is_ok());
    let mut bad_stock = stock_step.clone();
    bad_stock.undo_restored_stock = false;
    assert!(verify_stock_carryover_undo(&bad_stock).is_err());

    let origin_step = SetupWcsOriginStepCapture {
        source: WcsOriginSourceChoice::StockBox,
        mode_matched: true,
        subcontrols_applied: true,
        probed_pin_callout_rendered: true,
        frames_audited: 2,
    };
    assert!(verify_single_wcs_origin_source(&origin_step, WcsOriginSourceChoice::StockBox).is_ok());
    assert!(
        verify_single_wcs_origin_source(&origin_step, WcsOriginSourceChoice::ModelBox).is_err()
    );

    let fix_cat = SetupFixturesCatalogCapture {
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
        frames_audited: 2,
        ..Default::default()
    };
    assert!(verify_fixture_catalog_family(&fix_cat, WorkholdingFixtureCatalogParam::Vise).is_ok());
    let mut bad_fix = fix_cat.clone();
    bad_fix.vise_presets_and_capacity_exercised = false;
    assert!(verify_fixture_catalog_family(&bad_fix, WorkholdingFixtureCatalogParam::Vise).is_err());

    let mut non_setup = BrowserNonSetupMenusCapture {
        root_added_setup_sketch_keepout: true,
        root_opened_props_and_tools_modals: true,
        root_collapse_and_expand_worked: true,
        frames_audited: 2,
        ..Default::default()
    };
    assert!(
        verify_browser_non_setup_category(&non_setup, BrowserNodeMenuCategoryParam::ProjectRoot)
            .is_ok()
    );
    non_setup.root_collapse_and_expand_worked = false;
    assert!(
        verify_browser_non_setup_category(&non_setup, BrowserNodeMenuCategoryParam::ProjectRoot)
            .is_err()
    );

    let mut setup_cat = BrowserSetupOpsFixtureMenusCapture {
        fixture_suppress_dup_reorder_delete_worked: true,
        undo_restored_browser_mutation: true,
        frames_audited: 2,
        ..Default::default()
    };
    assert!(verify_browser_fixture_delete_undo(&setup_cat).is_ok());
    setup_cat.undo_restored_browser_mutation = false;
    assert!(verify_browser_fixture_delete_undo(&setup_cat).is_err());

    let mut op_cat = BrowserSetupOpsFixtureMenusCapture {
        operation_visibility_suppress_dup_reorder_delete_worked: true,
        frames_audited: 2,
        ..Default::default()
    };
    assert!(
        verify_browser_setup_category(&op_cat, BrowserSetupMenuCategoryParam::Operation).is_ok()
    );
    op_cat.operation_visibility_suppress_dup_reorder_delete_worked = false;
    assert!(
        verify_browser_setup_category(&op_cat, BrowserSetupMenuCategoryParam::Operation).is_err()
    );
}

#[test]
fn p48_m5_r4_settings_sim_wizards_and_shell_verifiers_reject_defects() {
    let mut set_cap = GuiR4SettingsCapture {
        modal_stability: Some(valid_stability("set")),
        sections_visited: 2,
        theme_switched: true,
        units_switched: true,
        mouse_preset_and_projection_switched: true,
        ..Default::default()
    };
    assert!(
        verify_r4_settings_section_group(&set_cap, SettingsSectionGroupParam::GeneralAndViewport)
            .is_ok()
    );
    set_cap.units_switched = false;
    assert!(
        verify_r4_settings_section_group(&set_cap, SettingsSectionGroupParam::GeneralAndViewport)
            .is_err()
    );

    let mut gc_cap = GuiR4GcodePreviewCapture {
        pane_frames_audited: 3,
        split_file_count: 2,
        file_tab_switched: true,
        post_profile_switched: true,
        unverified_safety_gate_stability: Some(valid_stability("unv")),
        crash_safety_gate_stability: Some(valid_stability("crash")),
        post_inspector_action_emitted: true,
        backplot_gcode_viewer_rendered: true,
        exotic_glyph_violations: Vec::new(),
    };
    assert!(verify_r4_gcode_preview_split_and_inspector(&gc_cap).is_ok());
    assert!(verify_r4_gcode_preview_profile_and_backplot(&gc_cap).is_ok());
    assert!(verify_r4_gcode_export_safety_gates(&gc_cap).is_ok());
    gc_cap.backplot_gcode_viewer_rendered = false;
    assert!(verify_r4_gcode_preview_profile_and_backplot(&gc_cap).is_err());
    gc_cap.split_file_count = 0;
    assert!(verify_r4_gcode_preview_split_and_inspector(&gc_cap).is_err());
    gc_cap.crash_safety_gate_stability = None;
    assert!(verify_r4_gcode_export_safety_gates(&gc_cap).is_err());

    let mut mm_cap = crate::driver::GuiR4MachineManagerCapture {
        modal_stability: Some(valid_stability("mm")),
        tabs_visited: 3,
        search_filtered_machines: true,
        machine_count_before: 5,
        machine_count_after: 6,
        cloned_custom_machine_id: Some("custom_1".to_string()),
        cloned_machine_still_present: true,
        edited_travel_and_spindle: true,
        edited_rotary_and_tools_tab: true,
        applied_as_project_and_default: true,
        deleted_custom_machine: false,
        machine_count_restored: false,
    };
    assert!(verify_r4_machine_manager_stability(&mm_cap).is_ok());
    assert!(verify_r4_machine_manager_search(&mm_cap).is_ok());
    assert!(verify_r4_machine_manager_cloned(&mm_cap).is_ok());
    assert!(verify_r4_machine_manager_edited_tabs(&mm_cap).is_ok());
    assert!(verify_r4_machine_manager_applied(&mm_cap).is_ok());
    mm_cap.machine_count_before = 6;
    mm_cap.machine_count_after = 5;
    mm_cap.cloned_machine_still_present = false;
    mm_cap.deleted_custom_machine = true;
    assert!(verify_r4_machine_manager_count_decreased(&mm_cap).is_ok());
    assert!(verify_r4_machine_manager_cloned_absent(&mm_cap).is_ok());
    mm_cap.cloned_machine_still_present = true;
    assert!(verify_r4_machine_manager_cloned_absent(&mm_cap).is_err());

    let mut sim_cap = GuiR4SimulationUiCapture {
        pane_frames_audited: 4,
        total_time_sec: 12.0,
        time_before_sec: 3.0,
        current_time_sec: 12.0,
        is_playing_now: true,
        scrub_by_distance_now: true,
        gouge_tol_matches_default: true,
        speed_multiplier_changed: true,
        metrology_and_finish_cards_rendered: true,
        multi_setup_summary_rendered: true,
        exotic_glyph_violations: Vec::new(),
        ..Default::default()
    };
    assert!(verify_r4_simulation_at_end(&sim_cap).is_ok());
    assert!(verify_r4_simulation_stepped_forward(&sim_cap).is_ok());
    assert!(verify_r4_simulation_next_op_and_tool(&sim_cap).is_ok());
    assert!(verify_r4_simulation_playing(&sim_cap).is_ok());
    assert!(verify_r4_simulation_scrub_dist(&sim_cap, true).is_ok());
    assert!(verify_r4_simulation_gouge_tol_default(&sim_cap).is_ok());
    assert!(verify_r4_simulation_metrology_cards(&sim_cap).is_ok());
    assert!(verify_r4_simulation_multi_setup_summary(&sim_cap).is_ok());
    sim_cap.current_time_sec = 2.5;
    assert!(verify_r4_simulation_stepped_backward(&sim_cap).is_ok());
    sim_cap.is_playing_now = false;
    assert!(verify_r4_simulation_paused(&sim_cap).is_ok());
    assert!(verify_r4_simulation_playing(&sim_cap).is_err());
    sim_cap.scrub_by_distance_now = false;
    assert!(verify_r4_simulation_scrub_dist(&sim_cap, false).is_ok());
    assert!(verify_r4_simulation_scrub_dist(&sim_cap, true).is_err());
    sim_cap.gouge_tol_matches_default = false;
    assert!(verify_r4_simulation_gouge_tol_default(&sim_cap).is_err());

    let mut ww = GuiR4WorkholdingWizardCapture {
        wizard: GuiWorkholdingWizard::SoftJaw,
        modal_stability: Some(valid_stability("sj")),
        preview_banner_rendered: true,
        setups_before: 1,
        setups_after_apply: 2,
        setups_after_undo: 1,
        fixtures_or_sketches_added: true,
        modal_closed_on_apply: true,
    };
    assert!(verify_r4_workholding_wizard_apply(&ww, GuiWorkholdingWizard::SoftJaw).is_ok());
    assert!(verify_r4_workholding_wizard_undo(&ww, GuiWorkholdingWizard::SoftJaw).is_ok());
    ww.setups_after_undo = 2;
    assert!(verify_r4_workholding_wizard_undo(&ww, GuiWorkholdingWizard::SoftJaw).is_err());
    ww.preview_banner_rendered = false;
    assert!(verify_r4_workholding_wizard_apply(&ww, GuiWorkholdingWizard::SoftJaw).is_err());

    let mut sk = GuiR4SketchEditorCapture {
        entity_kinds_rendered: 9,
        text_typography_modes_rendered: 2,
        snap_grid_toggled: true,
        construction_role_toggled: true,
        sub_layer_edited: true,
        quick_primitives_added: 6,
        quick_ops_created: 5,
        look_at_sketch_triggered: true,
        regions_rebuilt_non_empty: true,
        frames_audited: 11,
        exotic_glyph_violations: Vec::new(),
    };
    assert!(verify_r4_sketch_editor_entities_and_controls(&sk).is_ok());
    assert!(verify_r4_sketch_editor_quick_primitives_and_ops(&sk).is_ok());
    sk.entity_kinds_rendered = 8;
    assert!(verify_r4_sketch_editor_entities_and_controls(&sk).is_err());
    sk.regions_rebuilt_non_empty = false;
    assert!(verify_r4_sketch_editor_quick_primitives_and_ops(&sk).is_err());

    let mut imp = GuiR4ImportModalsCapture {
        vector_modal_stability: Some(valid_stability("vec")),
        mesh_modal_stability: Some(valid_stability("mesh")),
        vector_layers_previewed: true,
        vector_imported_sketch_count: 1,
        mesh_units_and_up_axis_previewed: true,
        mesh_imported_triangle_count: 12,
    };
    assert!(verify_r4_import_modal_single(&imp, ImportDialogFormatParam::Vector).is_ok());
    assert!(verify_r4_import_modal_single(&imp, ImportDialogFormatParam::Mesh).is_ok());
    imp.mesh_imported_triangle_count = 0;
    assert!(verify_r4_import_modal_single(&imp, ImportDialogFormatParam::Mesh).is_err());

    let mut mc = GuiR4MenusCommandsCapture {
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
    };
    assert!(verify_r4_top_menus_and_setup_actions(&mc).is_ok());
    assert!(verify_r4_operation_commands_and_properties(&mc).is_ok());
    assert!(verify_r4_delete_operation_undo(&mc).is_ok());
    mc.op_deleted_and_undone = false;
    assert!(verify_r4_delete_operation_undo(&mc).is_err());
    mc.menus_opened_count = 7;
    assert!(verify_r4_top_menus_and_setup_actions(&mc).is_err());
    mc.unsaved_close_prompt_shown = false;
    assert!(verify_r4_operation_commands_and_properties(&mc).is_err());

    let mut dp = GuiR4DockPanesCapture {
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
    };
    assert!(verify_r4_dock_panes_only(&dp).is_ok());
    assert!(verify_r4_backplot_workspace_panes(&dp).is_ok());
    dp.max_height_drift_px = 1.5;
    assert!(verify_r4_dock_panes_only(&dp).is_err());
    dp.backplot_panes_rendered = false;
    assert!(verify_r4_backplot_workspace_panes(&dp).is_err());

    let mut al = GuiR4AsyncLoaderCapture {
        step_disk_loaded: true,
        step_face_count: 6,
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
    };
    assert!(verify_r4_async_valid_loaders(&al).is_ok());
    assert!(verify_r4_async_corrupt_asset(&al, AsyncCorruptAssetParam::MissingStep).is_ok());
    al.missing_file_error_reported = false;
    assert!(verify_r4_async_corrupt_asset(&al, AsyncCorruptAssetParam::MissingStep).is_err());
    al.chipz_bundle_unpacked = false;
    assert!(verify_r4_async_valid_loaders(&al).is_err());

    let mut vp = GuiR4ViewportPickingCapture {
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
    };
    assert!(verify_r4_viewport_picking_wcs_and_ops(&vp).is_ok());
    assert!(verify_r4_viewport_picking_sketch_tabs_measure_gizmo(&vp).is_ok());
    vp.op_open_chain_added = false;
    assert!(verify_r4_viewport_picking_wcs_and_ops(&vp).is_err());
    vp.gizmo_handle_hovered_and_dragged = false;
    assert!(verify_r4_viewport_picking_sketch_tabs_measure_gizmo(&vp).is_err());

    let mut mcp = GuiR4ExtendedMcpCapture {
        focus_kinds_succeeded: 8,
        visibility_heatmaps_toggled: true,
        camera_explicit_eye_and_ortho_ok: true,
        select_model_and_part_ok: true,
        backplot_opened_and_passed: true,
        invalid_tool_errors_rejected: 17,
        expected_invalid_tool_errors: 17,
        workspace_restored_to_cam_mode: true,
    };
    assert!(verify_r4_extended_mcp_controls_positive(&mcp).is_ok());
    assert!(verify_r4_workspace_in_backplot_mode(&mcp).is_ok());
    assert!(verify_r4_workspace_in_cam_mode(&mcp).is_ok());
    assert!(verify_r4_extended_mcp_controls_invalid(&mcp).is_ok());
    mcp.backplot_opened_and_passed = false;
    assert!(verify_r4_workspace_in_backplot_mode(&mcp).is_err());
    mcp.workspace_restored_to_cam_mode = false;
    assert!(verify_r4_workspace_in_cam_mode(&mcp).is_err());
    mcp.invalid_tool_errors_rejected = 16;
    assert!(verify_r4_extended_mcp_controls_invalid(&mcp).is_err());
    mcp.focus_kinds_succeeded = 7;
    assert!(verify_r4_extended_mcp_controls_positive(&mcp).is_err());
}

#[test]
fn p48_m5_m8_granular_verifiers_reject_defects() {
    let mut tb = GuiM8ToolbarSamplesCapture {
        toolbar_ops_created: 3,
        sketch_created_from_toolbar: true,
        pure2d_samples_loaded: 6,
        catalog_3d_samples_loaded: 2,
        revision_v2_rebind_completed: true,
        reload_banner_rendered: true,
        cancel_generation_logged: true,
        exotic_glyph_violations: Vec::new(),
    };
    assert!(verify_m8_toolbar_and_reload_banner(&tb).is_ok());
    assert!(verify_m8_builtin_sample_loaders(&tb).is_ok());
    tb.reload_banner_rendered = false;
    assert!(verify_m8_toolbar_and_reload_banner(&tb).is_err());
    tb.pure2d_samples_loaded = 4;
    assert!(verify_m8_builtin_sample_loaders(&tb).is_err());

    let mut ov = GuiM8ViewportOverlayCapture {
        rotary_sector_stats: valid_render_stats(),
        gpu_heightfield_stats: valid_render_stats(),
        gpu_cylindrical_stats: valid_render_stats(),
        specialty_cutters_rendered: 10,
        measure_cards_rendered: 6,
        exotic_glyph_violations: Vec::new(),
    };
    assert!(verify_m8_viewport_gpu_heightfield_cutters_measure(&ov).is_ok());
    assert!(verify_m8_viewport_rotary_sector_and_gpu_cylinder(&ov).is_ok());
    ov.measure_cards_rendered = 5;
    assert!(verify_m8_viewport_gpu_heightfield_cutters_measure(&ov).is_err());
    ov.rotary_sector_stats.diff_pixels_vs_baseline = 0;
    assert!(verify_m8_viewport_rotary_sector_and_gpu_cylinder(&ov).is_err());

    let mut sc = GuiM8SpecialtyCardsCapture {
        indexed_rotary_card_rendered: true,
        feed_optimization_controls_rendered: true,
        slot_undercut_card_rendered: true,
        dovetail_card_rendered: true,
        deburr3d_card_rendered: true,
        avoid_card_rendered: true,
        exotic_glyph_violations: Vec::new(),
    };
    assert!(verify_m8_specialty_card(&sc, SpecialtyInspectorCardParam::Deburr3d).is_ok());
    sc.deburr3d_card_rendered = false;
    assert!(verify_m8_specialty_card(&sc, SpecialtyInspectorCardParam::Deburr3d).is_err());

    let mut sp = GuiM8SettingsPropsPostCapture {
        mcp_section_guides_rendered: true,
        mcp_token_generated: true,
        custom_material_rendered: true,
        post_tabs_visited: 4,
        post_profile_cloned: true,
        settings_stability: Some(valid_stability("s")),
        post_stability: Some(valid_stability("p")),
        exotic_glyph_violations: Vec::new(),
    };
    assert!(verify_m8_settings_mcp_and_custom_material(&sp).is_ok());
    assert!(verify_m8_post_profile_clone_and_tabs(&sp).is_ok());
    sp.mcp_token_generated = false;
    assert!(verify_m8_settings_mcp_and_custom_material(&sp).is_err());
    sp.post_tabs_visited = 3;
    assert!(verify_m8_post_profile_clone_and_tabs(&sp).is_err());

    let mut bp = GuiM8BackplotGcodeCapture {
        backplot_stock_modes_rendered: 4,
        backplot_banner_rendered: true,
        gcode_preview_split_tabs_rendered: true,
        gcode_export_gate_triggered: true,
        exotic_glyph_violations: Vec::new(),
    };
    assert!(verify_m8_backplot_stock_modes(&bp).is_ok());
    assert!(verify_m8_gcode_split_preview_export(&bp).is_ok());
    bp.backplot_stock_modes_rendered = 3;
    assert!(verify_m8_backplot_stock_modes(&bp).is_err());
    bp.gcode_export_gate_triggered = false;
    assert!(verify_m8_gcode_split_preview_export(&bp).is_err());

    let mut po = GuiM8PickingOrientationCapture {
        single_part_lay_flat_applied: true,
        single_part_align_edge_applied: true,
        multi_part_lay_flat_applied: true,
        multi_part_align_edge_applied: true,
        undo_count_after_picks: 3,
        exotic_glyph_violations: Vec::new(),
    };
    assert!(verify_m8_picking_orientation_undo(&po).is_ok());
    po.multi_part_align_edge_applied = false;
    assert!(verify_m8_picking_orientation_undo(&po).is_err());

    let mut mo = GuiM8WizardsVectorCapture {
        soft_jaw_options_rendered: true,
        fixture_plate_options_rendered: true,
        vector_import_options_rendered: true,
        soft_jaw_stability: Some(valid_stability("sj")),
        fixture_plate_stability: Some(valid_stability("fp")),
        exotic_glyph_violations: Vec::new(),
    };
    for m in [
        M8ModalOptionsParam::SoftJaw,
        M8ModalOptionsParam::FixturePlate,
        M8ModalOptionsParam::VectorImport,
    ] {
        assert!(verify_m8_modal_options(&mo, m).is_ok());
    }
    mo.vector_import_options_rendered = false;
    assert!(verify_m8_modal_options(&mo, M8ModalOptionsParam::VectorImport).is_err());
}
