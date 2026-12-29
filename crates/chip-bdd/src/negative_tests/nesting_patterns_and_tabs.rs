#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Deterministic negative assertion unit tests for every Phase 47 (`p47-m6`) `Then`
//! verifier helper, proving every verifier fails deterministically when presented with missing,
//! inverted, or violated state.

use chip_cam::{
    GeneratedToolpath, MotionRole, PartSelector, SegmentMotion3D, SetupModelTransform,
    SetupPartPlacement, SheetNestOverflow, SheetNestPlacementRecord, SheetNestReport, TabMarker3D,
    ToolpathSegment3D, ToolpathStats,
};
use chip_math::{DVec2, DVec3};

use crate::{
    driver::{
        DriverSimResult, DriverTabCheck, DriverTabVerification,
        nesting_patterns_types::{
            P47ClearPatternOutcome, P47CloseAllTabsObs, P47ComposedPartSummary,
            P47DirtyCloseChoice, P47InspectorNestingObs, P47InspectorPatternObs,
            P47InspectorStabilityObs, P47OpenedTabObs, P47PatternOutcome,
            P47RejectedRequestOutcome, P47SampleAuditRecord, P47SharedTabsUiObs,
            P47SheetNestOutcome, P47TabBarThemeObs, P47TabCloseObs, P47TabIsolationObs,
            P47ZeroTabWelcomeObs,
        },
    },
    steps::{
        gui::tabs_and_nesting_ui::{
            verify_clean_tab_closed_immediately, verify_close_all_tabs_outcome,
            verify_dirty_tab_close_outcomes, verify_distinct_workspace_tabs,
            verify_duplicate_open_focuses_existing, verify_final_tab_close_returns_welcome,
            verify_first_workspace_tab_opened, verify_inspector_nesting_feedback,
            verify_inspector_patterns_and_undo, verify_inspector_ui_stability,
            verify_shared_tabs_ui_enabled, verify_tab_bar_theme_stability, verify_tab_isolation,
            verify_zero_tab_welcome_screen,
        },
        params::{GrainRotationMode, PartPatternUiMode},
        project_showcase_samples::{
            verify_hardwood_sign_materials, verify_samples_zero_machinability_warnings,
            verify_samples_zero_material_mismatches, verify_samples_zero_validation_warnings,
        },
        setups::nesting_patterns::{
            verify_cleared_part_pattern, verify_contour_lifts_over_shared_bridges,
            verify_grain_rotation_outcomes, verify_mirrored_instance_geometry,
            verify_nested_margin_and_clearance, verify_no_derived_pattern_instances,
            verify_overflow_placed_subset, verify_overflow_reported_clearly,
            verify_polar_array_outcome, verify_preserved_source_part_placement,
            verify_rectangular_array_instances, verify_rejected_request_clean,
            verify_shared_bridges_intact_in_sim, verify_stock_matches_sheet,
            verify_toolpaths_cover_instance_bounds,
        },
    },
};

fn empty_toolpath() -> GeneratedToolpath {
    GeneratedToolpath {
        op_id: "op_test".into(),
        events: Vec::new(),
        segments_wcs: Vec::new(),
        stats: ToolpathStats::default(),
        tab_markers_wcs: Vec::new(),
        warnings: Vec::new(),
        clearing_stage: None,
        rapid_lifts_inserted: 0,
        max_lifted_z_wcs: 0.0,
    }
}

fn dummy_sim_result(critical_errors: usize) -> DriverSimResult {
    DriverSimResult {
        carried_over_from_setup: None,
        stock_kind: "heightfield".to_string(),
        initial_stock_volume_mm3: 1000.0,
        starting_stock_volume_mm3: 1000.0,
        remaining_stock_volume_mm3: 800.0,
        removed_volume_mm3: 200.0,
        total_time_sec: 10.0,
        critical_error_count: critical_errors,
        warning_count: 0,
        diagnostics: Vec::new(),
        error_report: None,
        surface_finish_report: None,
        smooth_preview: None,
        ray_probes: Vec::new(),
        tab_verification: None,
        rotary_zone_metrics: None,
        full_result: None,
        backend_is_gpu: false,
        exported_stock_stl_bytes: None,
    }
}

fn sample_nest_report(placed: usize, requested: usize) -> SheetNestReport {
    SheetNestReport {
        setup_id: "setup_1".to_string(),
        sheet_width_mm: 200.0,
        sheet_height_mm: 120.0,
        border_margin_mm: 6.0,
        effective_spacing_mm: 6.0,
        requested_count: requested,
        placed_count: placed,
        placed_instances: vec![SheetNestPlacementRecord {
            part_key: "part_a#nest_1".to_string(),
            source_part: PartSelector::whole_model("part_a"),
            instance_id: "nest_1".to_string(),
            translate_xy_mm: [10.0, 10.0],
            rotate_z_deg: 0.0,
            mirror_x: false,
            bounds_min_xy_mm: [10.0, 10.0],
            bounds_max_xy_mm: [50.0, 40.0],
            area_mm2: 1200.0,
        }],
        unplaced_overflow: Vec::new(),
        utilization_pct: 25.0,
        used_bounds_xy_mm: Some([[10.0, 10.0], [50.0, 40.0]]),
        stock_synced: true,
        shared_tab_pairs: Vec::new(),
    }
}

#[test]
fn neg_rectangular_and_polar_and_clear_pattern_verifiers() {
    let mut rect = P47PatternOutcome {
        pattern_id: "pat_1".into(),
        placements: vec![
            SetupPartPlacement::new("m1"),
            SetupPartPlacement {
                model_id: "m1".into(),
                transform: SetupModelTransform::with_euler_deg([0.0; 3], [50.0, 0.0, 0.0]),
                ..SetupPartPlacement::default()
            },
        ],
        composed_parts: vec![
            P47ComposedPartSummary {
                part_key: "m1".into(),
                min_mm: [0.0, 0.0, 0.0],
                max_mm: [40.0, 30.0, 10.0],
                triangle_count: 12,
                signed_volume_mm3: 12000.0,
                outward_normals_valid: true,
            },
            P47ComposedPartSummary {
                part_key: "m1#r1".into(),
                min_mm: [50.0, 0.0, 0.0],
                max_mm: [90.0, 30.0, 10.0],
                triangle_count: 12,
                signed_volume_mm3: 12000.0,
                outward_normals_valid: true,
            },
        ],
        all_outward_normals_valid: true,
    };
    assert!(verify_rectangular_array_instances(&rect, 2, 1, 50.0, 40.0).is_ok());
    // Wrong spacing must fail.
    assert!(verify_rectangular_array_instances(&rect, 2, 1, 80.0, 40.0).is_err());
    // Missing instance must fail.
    rect.placements.pop();
    assert!(verify_rectangular_array_instances(&rect, 2, 1, 50.0, 40.0).is_err());

    // 2x2 grid with distinct X and Y spacings: swapping X and Y spacings MUST fail!
    let rect_2x2 = P47PatternOutcome {
        pattern_id: "pat_2x2".into(),
        placements: vec![
            SetupPartPlacement::new("m1"),
            SetupPartPlacement {
                model_id: "m1".into(),
                transform: SetupModelTransform::with_euler_deg([0.0; 3], [51.0, 0.0, 0.0]),
                ..SetupPartPlacement::default()
            },
            SetupPartPlacement {
                model_id: "m1".into(),
                transform: SetupModelTransform::with_euler_deg([0.0; 3], [0.0, 45.0, 0.0]),
                ..SetupPartPlacement::default()
            },
            SetupPartPlacement {
                model_id: "m1".into(),
                transform: SetupModelTransform::with_euler_deg([0.0; 3], [51.0, 45.0, 0.0]),
                ..SetupPartPlacement::default()
            },
        ],
        composed_parts: (0..4)
            .map(|i| P47ComposedPartSummary {
                part_key: format!("m1#r{i}"),
                min_mm: [0.0, 0.0, 0.0],
                max_mm: [40.0, 30.0, 10.0],
                triangle_count: 12,
                signed_volume_mm3: 12000.0,
                outward_normals_valid: true,
            })
            .collect(),
        all_outward_normals_valid: true,
    };
    assert!(verify_rectangular_array_instances(&rect_2x2, 2, 2, 51.0, 45.0).is_ok());
    // Swapped X/Y gaps (40 + 15 = 55 vs 30 + 11 = 41) or swapped pitches (45 vs 51) MUST fail.
    assert!(verify_rectangular_array_instances(&rect_2x2, 2, 2, 45.0, 51.0).is_err());
    assert!(verify_rectangular_array_instances(&rect_2x2, 2, 2, 55.0, 41.0).is_err());

    // Polar angle verification
    let mut polar = P47PatternOutcome {
        pattern_id: "pol".into(),
        placements: [0.0, 90.0, 180.0, 270.0]
            .into_iter()
            .map(|deg| SetupPartPlacement {
                model_id: "m1".into(),
                transform: SetupModelTransform::with_euler_deg([0.0, 0.0, deg], [0.0; 3]),
                ..SetupPartPlacement::default()
            })
            .collect(),
        composed_parts: Vec::new(),
        all_outward_normals_valid: true,
    };
    assert!(verify_polar_array_outcome(&polar, 4, 360.0, "polar").is_ok());
    polar.placements[2].transform.rotate_deg[2] = 145.0;
    assert!(verify_polar_array_outcome(&polar, 4, 360.0, "polar").is_err());

    // Clear pattern verification (both atomic halves + combined verifier)
    let mut clr = P47ClearPatternOutcome {
        removed_instance_count: 3,
        remaining_placements: vec![SetupPartPlacement::new("m1")],
    };
    let expected_origin = SetupModelTransform::default();
    assert!(verify_no_derived_pattern_instances(&clr, 3).is_ok());
    assert!(verify_preserved_source_part_placement(&clr, &expected_origin).is_ok());
    assert!(verify_cleared_part_pattern(&clr, 3).is_ok());
    clr.remaining_placements[0].pattern_id = Some("stale_pat".into());
    assert!(verify_no_derived_pattern_instances(&clr, 3).is_err());
    assert!(verify_cleared_part_pattern(&clr, 3).is_err());
    clr.remaining_placements[0].pattern_id = None;
    clr.remaining_placements[0].transform.translate_mm[0] = 5.0;
    assert!(verify_preserved_source_part_placement(&clr, &expected_origin).is_err());
}

#[test]
fn neg_mirror_geometry_toolpath_coverage_and_rejection_verifiers() {
    let mut mir = P47PatternOutcome {
        pattern_id: "mir_1".into(),
        placements: vec![
            SetupPartPlacement::new("asym"),
            SetupPartPlacement {
                model_id: "asym".into(),
                mirror_x: true,
                ..SetupPartPlacement::default()
            },
        ],
        composed_parts: vec![
            P47ComposedPartSummary {
                part_key: "asym".into(),
                min_mm: [12.0, 0.0, 0.0],
                max_mm: [52.0, 30.0, 10.0],
                triangle_count: 12,
                signed_volume_mm3: 12000.0,
                outward_normals_valid: true,
            },
            P47ComposedPartSummary {
                part_key: "asym#mir".into(),
                min_mm: [-52.0, 0.0, 0.0],
                max_mm: [-12.0, 30.0, 10.0],
                triangle_count: 12,
                signed_volume_mm3: 12000.0,
                outward_normals_valid: true,
            },
        ],
        all_outward_normals_valid: true,
    };
    assert!(
        verify_mirrored_instance_geometry(&mir, ([12.0, 0.0, 0.0], [52.0, 30.0, 10.0]), 0.0)
            .is_ok()
    );
    // Inverted normals must fail!
    mir.composed_parts[1].outward_normals_valid = false;
    mir.all_outward_normals_valid = false;
    assert!(
        verify_mirrored_instance_geometry(&mir, ([12.0, 0.0, 0.0], [52.0, 30.0, 10.0]), 0.0)
            .is_err()
    );

    // Toolpath coverage verifier
    let empty_tp = empty_toolpath();
    assert!(
        verify_toolpaths_cover_instance_bounds(&[&empty_tp], &[([0.0, 0.0], [40.0, 30.0])], "tp")
            .is_err()
    );
    assert!(
        verify_toolpaths_cover_instance_bounds(&[], &[([0.0, 0.0], [40.0, 30.0])], "tp").is_err()
    );

    // Rejected request verifier
    let mut rej = P47RejectedRequestOutcome {
        rejected: true,
        error_message: "count_x must be >= 1".into(),
        placements_unchanged: true,
    };
    assert!(verify_rejected_request_clean(&rej, "bad pattern").is_ok());
    rej.placements_unchanged = false;
    assert!(verify_rejected_request_clean(&rej, "bad pattern").is_err());
    rej.placements_unchanged = true;
    rej.rejected = false;
    assert!(verify_rejected_request_clean(&rej, "bad pattern").is_err());
}

#[test]
fn neg_sheet_nesting_grain_overflow_and_shared_tab_verifiers() {
    let mut out = P47SheetNestOutcome {
        report: sample_nest_report(4, 4),
        placements: Vec::new(),
        stock_box_dims_mm: Some([200.0, 120.0, 10.0]),
        placed_2d_aabbs: Vec::new(),
        min_inter_part_clearance_mm: Some(6.5),
        all_within_border_margin: true,
    };
    assert!(verify_nested_margin_and_clearance(&out, 4, 6.0).is_ok());
    assert!(verify_stock_matches_sheet(&out, 200.0, 120.0).is_ok());
    // Tight clearance violation must fail.
    out.min_inter_part_clearance_mm = Some(2.0);
    assert!(verify_nested_margin_and_clearance(&out, 4, 6.0).is_err());
    // Stock mismatch must fail.
    out.stock_box_dims_mm = Some([150.0, 120.0, 10.0]);
    assert!(verify_stock_matches_sheet(&out, 200.0, 120.0).is_err());

    // Grain rotation verifier: 45 deg is illegal under Locked0.
    let mut bad_grain = out.clone();
    bad_grain.report.placed_instances[0].rotate_z_deg = 45.0;
    let grain_list = vec![
        (GrainRotationMode::Locked, 30.0, bad_grain.clone()),
        (GrainRotationMode::GrainParallel, 30.0, out.clone()),
        (GrainRotationMode::Orthogonal, 30.0, out.clone()),
        (GrainRotationMode::AngleStep, 30.0, out.clone()),
    ];
    assert!(verify_grain_rotation_outcomes(&grain_list).is_err());

    // Overflow verifiers
    let mut ovf = out.clone();
    ovf.report.placed_count = 3;
    ovf.report.requested_count = 8;
    ovf.report.unplaced_overflow = vec![SheetNestOverflow {
        part: PartSelector::whole_model("part_a"),
        unplaced_count: 5,
        reason: "sheet capacity exceeded".into(),
    }];
    assert!(verify_overflow_placed_subset(&ovf).is_ok());
    assert!(verify_overflow_reported_clearly(&ovf).is_ok());
    // Missing overflow count must fail accounting check.
    ovf.report.unplaced_overflow[0].unplaced_count = 2;
    assert!(verify_overflow_reported_clearly(&ovf).is_err());
    ovf.report.placed_count = 0;
    assert!(verify_overflow_placed_subset(&ovf).is_err());

    // Shared holding tab toolpath & sim verifiers
    let mut tp = empty_toolpath();
    assert!(verify_contour_lifts_over_shared_bridges(&tp).is_err());
    tp.tab_markers_wcs.push(TabMarker3D {
        center_wcs: DVec3::new(44.5, 20.0, -8.0),
        tangent_xy: DVec2::new(0.0, 1.0),
        width_mm: 6.0,
        height_mm: 2.5,
        is_triangular: false,
        contour_index: 0,
        s_norm: 0.5,
        is_shared_bridge: true,
    });
    tp.segments_wcs.push(ToolpathSegment3D {
        start_wcs: DVec3::new(44.5, 16.0, -8.0),
        end_wcs: DVec3::new(44.5, 20.0, -5.5),
        motion: SegmentMotion3D::Linear {
            feed_mm_min: 1000.0,
            role: MotionRole::TabRamp,
        },
        start_rotary_deg: 0.0,
        end_rotary_deg: 0.0,
    });
    assert!(verify_contour_lifts_over_shared_bridges(&tp).is_ok());
    // Flat non-lifted pass must fail!
    tp.segments_wcs[0].end_wcs = DVec3::new(44.5, 20.0, -8.0);
    assert!(verify_contour_lifts_over_shared_bridges(&tp).is_err());

    let sim_ok = dummy_sim_result(0);
    let tv_ok = DriverTabVerification {
        total_tabs: 2,
        intact_tabs: 2,
        failed_tabs: 0,
        passed: true,
        checks: vec![DriverTabCheck {
            op_id: "op1".into(),
            op_name: "Contour".into(),
            tab_index: 0,
            expected_min_bridge_z_wcs: -6.5,
            actual_bridge_z_wcs: -5.5,
            adjacent_kerf_z_wcs: -8.0,
            intact: true,
            detail: None,
        }],
    };
    assert!(verify_shared_bridges_intact_in_sim(&sim_ok, Some(&tv_ok)).is_ok());
    let mut tv_severed = tv_ok.clone();
    tv_severed.failed_tabs = 1;
    tv_severed.intact_tabs = 1;
    tv_severed.passed = false;
    assert!(verify_shared_bridges_intact_in_sim(&sim_ok, Some(&tv_severed)).is_err());
    assert!(verify_shared_bridges_intact_in_sim(&dummy_sim_result(1), Some(&tv_ok)).is_err());
}

#[test]
fn neg_sample_zero_warning_verifiers() {
    let base = P47SampleAuditRecord {
        slug: "vcarve-sign".into(),
        workpiece_material_id: "hardwood_plywood".into(),
        workpiece_material_name: "Hardwood / Plywood".into(),
        validation_errors: Vec::new(),
        validation_warnings: Vec::new(),
        preset_mismatched_count: 0,
        preset_needing_update_count: 0,
        machine_limit_warnings: Vec::new(),
        material_mismatch_findings: Vec::new(),
        machinability_warnings: Vec::new(),
        machinability_criticals: Vec::new(),
    };
    assert!(verify_hardwood_sign_materials(std::slice::from_ref(&base)).is_ok());
    assert!(verify_samples_zero_validation_warnings(std::slice::from_ref(&base)).is_ok());
    assert!(verify_samples_zero_material_mismatches(std::slice::from_ref(&base)).is_ok());
    assert!(verify_samples_zero_machinability_warnings(std::slice::from_ref(&base)).is_ok());

    let mut wrong_mat = base.clone();
    wrong_mat.workpiece_material_id = "aluminum_6061".into();
    wrong_mat.workpiece_material_name = "Aluminum 6061".into();
    assert!(verify_hardwood_sign_materials(&[wrong_mat]).is_err());

    let mut val_warn = base.clone();
    val_warn.validation_warnings.push("bad height".into());
    assert!(verify_samples_zero_validation_warnings(&[val_warn]).is_err());

    let mut mat_mm = base.clone();
    mat_mm.preset_mismatched_count = 1;
    assert!(verify_samples_zero_material_mismatches(&[mat_mm]).is_err());

    let mut mach_w = base;
    mach_w
        .machinability_warnings
        .push("deflection warning".into());
    assert!(verify_samples_zero_machinability_warnings(&[mach_w]).is_err());
}

#[test]
fn neg_tabbed_workspace_and_nesting_ui_verifiers() {
    let mut wel = P47ZeroTabWelcomeObs {
        is_welcome_view: true,
        tab_count: 0,
        welcome_actions_rendered: true,
        no_floating_welcome_modal: true,
        tab_bar_hidden: true,
        exotic_glyph_violations: Vec::new(),
    };
    assert!(verify_zero_tab_welcome_screen(&wel).is_ok());
    wel.no_floating_welcome_modal = false;
    assert!(verify_zero_tab_welcome_screen(&wel).is_err());

    let mut open1 = P47OpenedTabObs {
        tab_count: 1,
        active_tab_id: Some(1),
        is_welcome_view: false,
        active_project_name: "Alpha".into(),
        tab_titles: vec!["Alpha".into()],
    };
    assert!(verify_first_workspace_tab_opened(&open1).is_ok());
    open1.tab_count = 0;
    assert!(verify_first_workspace_tab_opened(&open1).is_err());

    let mut iso = P47TabIsolationObs {
        tab_count: 2,
        tab_a_name: "Alpha".into(),
        tab_b_name: "Beta".into(),
        tab_a_undo_len: 1,
        tab_b_undo_len: 1,
        tab_a_cad_rev: 2,
        tab_b_cad_rev: 3,
        tab_a_focus_isolated: true,
        tab_b_focus_isolated: true,
        tab_a_undo_isolated: true,
        tab_titles: vec!["Alpha".into(), "Beta".into()],
    };
    assert!(verify_distinct_workspace_tabs(&iso).is_ok());
    assert!(verify_tab_isolation(&iso).is_ok());
    iso.tab_a_cad_rev = iso.tab_b_cad_rev;
    assert!(verify_tab_isolation(&iso).is_err());
    iso.tab_a_name = iso.tab_b_name.clone();
    assert!(verify_distinct_workspace_tabs(&iso).is_err());

    let dup_ok = P47OpenedTabObs {
        tab_count: 2,
        active_tab_id: Some(1),
        is_welcome_view: false,
        active_project_name: "Alpha".into(),
        tab_titles: vec!["Alpha".into(), "Beta".into()],
    };
    assert!(verify_duplicate_open_focuses_existing(1, 2, &dup_ok).is_ok());
    assert!(verify_duplicate_open_focuses_existing(1, 3, &dup_ok).is_err());

    let clean_ok = P47TabCloseObs {
        choice: P47DirtyCloseChoice::CleanImmediate,
        prompted_unsaved: false,
        tab_still_open: false,
        tab_count: 2,
        is_welcome_view: false,
        saved_to_disk_ok: false,
    };
    assert!(verify_clean_tab_closed_immediately(&clean_ok).is_ok());
    let mut clean_bad = clean_ok;
    clean_bad.prompted_unsaved = true;
    assert!(verify_clean_tab_closed_immediately(&clean_bad).is_err());

    let cancel_ok = P47TabCloseObs {
        choice: P47DirtyCloseChoice::Cancel,
        prompted_unsaved: true,
        tab_still_open: true,
        tab_count: 2,
        is_welcome_view: false,
        saved_to_disk_ok: false,
    };
    let discard_ok = P47TabCloseObs {
        choice: P47DirtyCloseChoice::Discard,
        prompted_unsaved: true,
        tab_still_open: false,
        tab_count: 1,
        is_welcome_view: false,
        saved_to_disk_ok: false,
    };
    let mut save_ok = P47TabCloseObs {
        choice: P47DirtyCloseChoice::Save,
        prompted_unsaved: true,
        tab_still_open: false,
        tab_count: 0,
        is_welcome_view: true,
        saved_to_disk_ok: true,
    };
    assert!(verify_dirty_tab_close_outcomes(&cancel_ok, &discard_ok, &save_ok).is_ok());
    assert!(verify_final_tab_close_returns_welcome(&save_ok).is_ok());
    save_ok.is_welcome_view = false;
    assert!(verify_final_tab_close_returns_welcome(&save_ok).is_err());
    save_ok.saved_to_disk_ok = false;
    assert!(verify_dirty_tab_close_outcomes(&cancel_ok, &discard_ok, &save_ok).is_err());

    let light = P47TabBarThemeObs {
        theme_label: "light".into(),
        heights_px: vec![80.0; 10],
        max_drift_px: 0.0,
        exotic_glyph_violations: Vec::new(),
        tab_bar_rendered: true,
    };
    let mut dark = P47TabBarThemeObs {
        theme_label: "dark".into(),
        heights_px: vec![80.0; 10],
        max_drift_px: 0.0,
        exotic_glyph_violations: Vec::new(),
        tab_bar_rendered: true,
    };
    assert!(verify_tab_bar_theme_stability(&[light.clone(), dark.clone()]).is_ok());
    dark.max_drift_px = 3.5;
    assert!(verify_tab_bar_theme_stability(&[light, dark]).is_err());

    let mut close_all = P47CloseAllTabsObs {
        prompted_unsaved: true,
        final_tab_count: 0,
        returned_to_welcome: true,
        tab_bar_hidden: true,
    };
    assert!(verify_close_all_tabs_outcome(&close_all).is_ok());
    close_all.final_tab_count = 1;
    assert!(verify_close_all_tabs_outcome(&close_all).is_err());

    // Setup Inspector patterns + undo
    let runs = vec![
        P47InspectorPatternObs {
            mode: PartPatternUiMode::RectangularArray,
            placement_count_before: 1,
            placement_count_after: 4,
            has_mirrored_placement: false,
            undo_len_after: 1,
        },
        P47InspectorPatternObs {
            mode: PartPatternUiMode::PolarArray,
            placement_count_before: 4,
            placement_count_after: 8,
            has_mirrored_placement: false,
            undo_len_after: 2,
        },
        P47InspectorPatternObs {
            mode: PartPatternUiMode::Mirrored,
            placement_count_before: 8,
            placement_count_after: 9,
            has_mirrored_placement: true,
            undo_len_after: 3,
        },
    ];
    assert!(verify_inspector_patterns_and_undo(&runs, true, Some(8)).is_ok());
    assert!(verify_inspector_patterns_and_undo(&runs, true, Some(9)).is_err());

    // Inspector nesting feedback
    let mut nest_ui = P47InspectorNestingObs {
        report: Some(SheetNestReport {
            unplaced_overflow: vec![SheetNestOverflow {
                part: PartSelector::whole_model("part_a"),
                unplaced_count: 2,
                reason: "overflow".into(),
            }],
            ..sample_nest_report(2, 4)
        }),
        status_text: Some("Nested 2/4 parts | Sheet utilization: 25.0% | Overflow: 2".into()),
        rendered_utilization_text: true,
        rendered_overflow_text: true,
        placement_count: 2,
        sheet_width_mm: 110.0,
        sheet_height_mm: 85.0,
        requested_total: 4,
        placed_within_sheet_bounds: true,
    };
    assert!(verify_inspector_nesting_feedback(&nest_ui).is_ok());
    nest_ui.rendered_overflow_text = false;
    assert!(verify_inspector_nesting_feedback(&nest_ui).is_err());

    // Shared tabs UI + stability
    let mut st_ui = P47SharedTabsUiObs {
        tabs_enabled: true,
        shared_tabs_enabled: true,
        silhouettes_selected: true,
        contour_passes_max_drift_px: 0.0,
        exotic_glyph_violations: Vec::new(),
        frames_checked: 10,
    };
    assert!(verify_shared_tabs_ui_enabled(&st_ui).is_ok());
    st_ui.shared_tabs_enabled = false;
    assert!(verify_shared_tabs_ui_enabled(&st_ui).is_err());

    let mut stab = P47InspectorStabilityObs {
        setup_pattern_max_drift_px: 0.0,
        setup_nesting_max_drift_px: 0.0,
        contour_passes_max_drift_px: 0.0,
        exotic_glyph_violations: Vec::new(),
        frames_checked: 10,
    };
    assert!(verify_inspector_ui_stability(&stab).is_ok());
    stab.exotic_glyph_violations.push("tofu".into());
    assert!(verify_inspector_ui_stability(&stab).is_err());
}
