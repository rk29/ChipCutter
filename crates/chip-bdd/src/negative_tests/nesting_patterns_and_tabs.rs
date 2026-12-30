#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Deterministic negative assertion unit tests for every Phase 47 (`p47-m6`) `Then`
//! verifier helper, proving every verifier fails deterministically when presented with missing,
//! inverted, or violated state.

use chip_cam::{
    MotionRole, PartSelector, SegmentMotion3D, SetupModelTransform, SetupPartPlacement,
    SheetNestOverflow, SheetNestPlacementRecord, SheetNestReport, TabMarker3D, ToolpathSegment3D,
};
use chip_math::{DVec2, DVec3};

use super::{empty_tp, make_driver_sim};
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

fn dummy_sim_result(critical_errors: usize) -> DriverSimResult {
    DriverSimResult {
        stock_kind: "heightfield".into(),
        remaining_stock_volume_mm3: 800.0,
        removed_volume_mm3: 200.0,
        total_time_sec: 10.0,
        critical_error_count: critical_errors,
        ..make_driver_sim(Vec::new())
    }
}

fn sample_nest_report(placed: usize, requested: usize) -> SheetNestReport {
    SheetNestReport {
        setup_id: "setup_1".into(),
        sheet_width_mm: 200.0,
        sheet_height_mm: 120.0,
        border_margin_mm: 6.0,
        effective_spacing_mm: 6.0,
        requested_count: requested,
        placed_count: placed,
        placed_instances: vec![SheetNestPlacementRecord {
            part_key: "part_a#nest_1".into(),
            source_part: PartSelector::whole_model("part_a"),
            instance_id: "nest_1".into(),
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

fn composed_part(key: &str, min_mm: [f64; 3], max_mm: [f64; 3]) -> P47ComposedPartSummary {
    P47ComposedPartSummary {
        part_key: key.into(),
        min_mm,
        max_mm,
        triangle_count: 12,
        signed_volume_mm3: 12000.0,
        outward_normals_valid: true,
    }
}

#[test]
fn neg_rectangular_and_polar_and_clear_pattern_verifiers() {
    let translated = |tx, ty| SetupPartPlacement {
        model_id: "m1".into(),
        transform: SetupModelTransform::with_euler_deg([0.0; 3], [tx, ty, 0.0]),
        ..SetupPartPlacement::default()
    };
    let rect = P47PatternOutcome {
        pattern_id: "pat_1".into(),
        placements: vec![SetupPartPlacement::new("m1"), translated(50.0, 0.0)],
        composed_parts: vec![
            composed_part("m1", [0.0; 3], [40.0, 30.0, 10.0]),
            composed_part("m1#r1", [50.0, 0.0, 0.0], [90.0, 30.0, 10.0]),
        ],
        all_outward_normals_valid: true,
    };
    assert!(verify_rectangular_array_instances(&rect, 2, 1, 80.0, 40.0).is_err());
    assert_rejects_mutations!(
        rect,
        |r| verify_rectangular_array_instances(r, 2, 1, 50.0, 40.0),
        [|r| {
            r.placements.pop();
        }]
    );

    let rect_2x2 = P47PatternOutcome {
        pattern_id: "pat_2x2".into(),
        placements: vec![
            SetupPartPlacement::new("m1"),
            translated(51.0, 0.0),
            translated(0.0, 45.0),
            translated(51.0, 45.0),
        ],
        composed_parts: (0..4)
            .map(|i| composed_part(&format!("m1#r{i}"), [0.0; 3], [40.0, 30.0, 10.0]))
            .collect(),
        all_outward_normals_valid: true,
    };
    assert!(verify_rectangular_array_instances(&rect_2x2, 2, 2, 51.0, 45.0).is_ok());
    assert!(verify_rectangular_array_instances(&rect_2x2, 2, 2, 45.0, 51.0).is_err());
    assert!(verify_rectangular_array_instances(&rect_2x2, 2, 2, 55.0, 41.0).is_err());

    let polar = P47PatternOutcome {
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
    assert_rejects_mutations!(
        polar,
        |p| verify_polar_array_outcome(p, 4, 360.0, "polar"),
        [|p| p.placements[2].transform.rotate_deg[2] = 145.0]
    );

    let clr = P47ClearPatternOutcome {
        removed_instance_count: 3,
        remaining_placements: vec![SetupPartPlacement::new("m1")],
    };
    let expected_origin = SetupModelTransform::default();
    assert_rejects_mutations!(
        clr,
        |c| verify_no_derived_pattern_instances(c, 3),
        [|c| c.remaining_placements[0].pattern_id = Some("stale_pat".into())]
    );
    assert_rejects_mutations!(
        clr,
        |c| verify_cleared_part_pattern(c, 3),
        [|c| c.remaining_placements[0].pattern_id = Some("stale_pat".into())]
    );
    assert_rejects_mutations!(
        clr,
        |c| verify_preserved_source_part_placement(c, &expected_origin),
        [|c| c.remaining_placements[0].transform.translate_mm[0] = 5.0]
    );
}

#[test]
fn neg_mirror_geometry_toolpath_coverage_and_rejection_verifiers() {
    let mir = P47PatternOutcome {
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
            composed_part("asym", [12.0, 0.0, 0.0], [52.0, 30.0, 10.0]),
            composed_part("asym#mir", [-52.0, 0.0, 0.0], [-12.0, 30.0, 10.0]),
        ],
        all_outward_normals_valid: true,
    };
    assert_rejects_mutations!(
        mir,
        |m| verify_mirrored_instance_geometry(m, ([12.0, 0.0, 0.0], [52.0, 30.0, 10.0]), 0.0),
        [|m| {
            m.composed_parts[1].outward_normals_valid = false;
            m.all_outward_normals_valid = false;
        }]
    );

    let tp = empty_tp();
    assert!(
        verify_toolpaths_cover_instance_bounds(&[&tp], &[([0.0, 0.0], [40.0, 30.0])], "tp")
            .is_err()
    );
    assert!(
        verify_toolpaths_cover_instance_bounds(&[], &[([0.0, 0.0], [40.0, 30.0])], "tp").is_err()
    );

    assert_rejects_mutations!(
        fields: P47RejectedRequestOutcome {
            rejected: true,
            error_message: "count_x must be >= 1".into(),
            placements_unchanged: true,
        },
        |r| verify_rejected_request_clean(r, "bad pattern"),
        [placements_unchanged = false, rejected = false]
    );
}

#[test]
fn neg_sheet_nesting_grain_overflow_and_shared_tab_verifiers() {
    let out = P47SheetNestOutcome {
        report: sample_nest_report(4, 4),
        placements: Vec::new(),
        stock_box_dims_mm: Some([200.0, 120.0, 10.0]),
        placed_2d_aabbs: Vec::new(),
        min_inter_part_clearance_mm: Some(6.5),
        all_within_border_margin: true,
    };
    assert_rejects_mutations!(fields: out, |o| verify_nested_margin_and_clearance(o, 4, 6.0), [min_inter_part_clearance_mm = Some(2.0)]);
    assert_rejects_mutations!(fields: out, |o| verify_stock_matches_sheet(o, 200.0, 120.0), [stock_box_dims_mm = Some([150.0, 120.0, 10.0])]);

    let mut bad_grain = out.clone();
    bad_grain.report.placed_instances[0].rotate_z_deg = 45.0;
    assert!(
        verify_grain_rotation_outcomes(&[
            (GrainRotationMode::Locked, 30.0, bad_grain),
            (GrainRotationMode::GrainParallel, 30.0, out.clone()),
            (GrainRotationMode::Orthogonal, 30.0, out.clone()),
            (GrainRotationMode::AngleStep, 30.0, out.clone()),
        ])
        .is_err()
    );

    let mut ovf = out;
    ovf.report.placed_count = 3;
    ovf.report.requested_count = 8;
    ovf.report.unplaced_overflow = vec![SheetNestOverflow {
        part: PartSelector::whole_model("part_a"),
        unplaced_count: 5,
        reason: "sheet capacity exceeded".into(),
    }];
    assert_rejects_mutations!(
        ovf,
        verify_overflow_reported_clearly,
        [|o| o.report.unplaced_overflow[0].unplaced_count = 2]
    );
    assert_rejects_mutations!(
        ovf,
        verify_overflow_placed_subset,
        [|o| o.report.placed_count = 0]
    );

    let mut tp = empty_tp();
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
    assert_rejects_mutations!(
        tp,
        verify_contour_lifts_over_shared_bridges,
        [|t| t.segments_wcs[0].end_wcs = DVec3::new(44.5, 20.0, -8.0)]
    );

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
    assert_rejects_mutations!(
        tv_ok,
        |t| verify_shared_bridges_intact_in_sim(&sim_ok, Some(t)),
        [|t| {
            t.failed_tabs = 1;
            t.intact_tabs = 1;
            t.passed = false;
        }]
    );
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
    assert_rejects_mutations!(
        base,
        |b| verify_hardwood_sign_materials(std::slice::from_ref(b)),
        [|b| {
            b.workpiece_material_id = "aluminum_6061".into();
            b.workpiece_material_name = "Aluminum 6061".into();
        }]
    );
    assert_rejects_mutations!(
        base,
        |b| verify_samples_zero_validation_warnings(std::slice::from_ref(b)),
        [|b| b.validation_warnings.push("bad height".into())]
    );
    assert_rejects_mutations!(fields: base, |b| verify_samples_zero_material_mismatches(std::slice::from_ref(b)), [preset_mismatched_count = 1]);
    assert_rejects_mutations!(
        base,
        |b| verify_samples_zero_machinability_warnings(std::slice::from_ref(b)),
        [|b| b.machinability_warnings.push("deflection warning".into())]
    );
}

#[test]
fn neg_tabbed_workspace_and_nesting_ui_verifiers() {
    assert_rejects_mutations!(
        fields: P47ZeroTabWelcomeObs {
            is_welcome_view: true,
            tab_count: 0,
            welcome_actions_rendered: true,
            no_floating_welcome_modal: true,
            tab_bar_hidden: true,
            exotic_glyph_violations: Vec::new(),
        },
        verify_zero_tab_welcome_screen,
        [no_floating_welcome_modal = false]
    );
    assert_rejects_mutations!(
        fields: P47OpenedTabObs {
            tab_count: 1,
            active_tab_id: Some(1),
            is_welcome_view: false,
            active_project_name: "Alpha".into(),
            tab_titles: vec!["Alpha".into()],
        },
        verify_first_workspace_tab_opened,
        [tab_count = 0]
    );

    let iso = P47TabIsolationObs {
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
    assert_rejects_mutations!(
        iso,
        verify_tab_isolation,
        [|i| i.tab_a_cad_rev = i.tab_b_cad_rev]
    );
    assert_rejects_mutations!(
        iso,
        verify_distinct_workspace_tabs,
        [|i| i.tab_a_name = i.tab_b_name.clone()]
    );

    let dup_ok = P47OpenedTabObs {
        tab_count: 2,
        active_tab_id: Some(1),
        is_welcome_view: false,
        active_project_name: "Alpha".into(),
        tab_titles: vec!["Alpha".into(), "Beta".into()],
    };
    assert!(verify_duplicate_open_focuses_existing(1, 2, &dup_ok).is_ok());
    assert!(verify_duplicate_open_focuses_existing(1, 3, &dup_ok).is_err());

    let mk_close = |choice, prompted, still_open, count, welcome, saved| P47TabCloseObs {
        choice,
        prompted_unsaved: prompted,
        tab_still_open: still_open,
        tab_count: count,
        is_welcome_view: welcome,
        saved_to_disk_ok: saved,
    };
    assert_rejects_mutations!(
        fields: mk_close(P47DirtyCloseChoice::CleanImmediate, false, false, 2, false, false),
        verify_clean_tab_closed_immediately,
        [prompted_unsaved = true]
    );
    let cancel_ok = mk_close(P47DirtyCloseChoice::Cancel, true, true, 2, false, false);
    let discard_ok = mk_close(P47DirtyCloseChoice::Discard, true, false, 1, false, false);
    let save_ok = mk_close(P47DirtyCloseChoice::Save, true, false, 0, true, true);
    assert_rejects_mutations!(fields: save_ok, verify_final_tab_close_returns_welcome, [is_welcome_view = false]);
    assert_rejects_mutations!(fields: save_ok, |s| verify_dirty_tab_close_outcomes(&cancel_ok, &discard_ok, s), [saved_to_disk_ok = false]);

    let theme = |label: &str| P47TabBarThemeObs {
        theme_label: label.into(),
        heights_px: vec![80.0; 10],
        max_drift_px: 0.0,
        exotic_glyph_violations: Vec::new(),
        tab_bar_rendered: true,
    };
    assert_rejects_mutations!(
        vec![theme("light"), theme("dark")],
        verify_tab_bar_theme_stability,
        [|t| t[1].max_drift_px = 3.5]
    );

    assert_rejects_mutations!(
        fields: P47CloseAllTabsObs {
            prompted_unsaved: true,
            final_tab_count: 0,
            returned_to_welcome: true,
            tab_bar_hidden: true,
        },
        verify_close_all_tabs_outcome,
        [final_tab_count = 1]
    );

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

    assert_rejects_mutations!(
        fields: P47InspectorNestingObs {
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
        },
        verify_inspector_nesting_feedback,
        [rendered_overflow_text = false]
    );

    assert_rejects_mutations!(
        fields: P47SharedTabsUiObs {
            tabs_enabled: true,
            shared_tabs_enabled: true,
            silhouettes_selected: true,
            contour_passes_max_drift_px: 0.0,
            exotic_glyph_violations: Vec::new(),
            frames_checked: 10,
        },
        verify_shared_tabs_ui_enabled,
        [shared_tabs_enabled = false]
    );
    assert_rejects_mutations!(
        P47InspectorStabilityObs {
            setup_pattern_max_drift_px: 0.0,
            setup_nesting_max_drift_px: 0.0,
            contour_passes_max_drift_px: 0.0,
            exotic_glyph_violations: Vec::new(),
            frames_checked: 10,
        },
        verify_inspector_ui_stability,
        [|s| s.exotic_glyph_violations.push("tofu".into())]
    );
}
