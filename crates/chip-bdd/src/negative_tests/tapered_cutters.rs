//! Deterministic negative-assertion unit tests for Phase 49 (`p49-m6`) `Then` verifiers and
//! `StepParam` enums (per `behavior/RULES.md`).
//!
//! Proves every new Phase 49 `Then` verification helper fails cleanly on missing, inverted,
//! mismatched, or out-of-tolerance state, and every new `StepParam` enum parses all declared
//! tokens while rejecting invalid/unknown tokens.

use std::collections::BTreeMap;

use chip_cam::{GeneratedToolpath, MotionRole, SegmentMotion3D, ToolpathSegment3D, ToolpathStats};
use chip_gcode::UnitsFallback;
use chip_math::{DVec2, DVec3, DisplayUnit};
use chip_project::{BackplotStockSource, BackplotToolSource};
use chip_tools::{
    CoolantMode, CutterGeometry, FusionImportReport, SpindleDirection, Tool, ToolId, ToolLibrary,
};

use crate::{
    builders::gui_harness::ModalStabilityReport,
    driver::{
        BackplotRunObservation, DriverRayProbeResult, DriverRaySpan, DriverSimResult,
        backplot_shared::BackplotResolvedToolDetail,
        tapered_cutters_types::{
            P49BackplotOverrideObs, P49ToolLibraryTaperObs, P49ToolRejectOutcome,
            P49VisualProfileParityObs, build_groove_metrology_tool,
        },
    },
    steps::{
        gui::tapered_cutters_ui::{
            verify_2d_schematic_profile_parity, verify_3d_mesh_profile_parity,
            verify_backplot_inspector_stability, verify_backplot_tapered_ball_override,
            verify_tool_library_stability, verify_tool_library_taper_and_upper_dia,
        },
        params::{
            FusionTaperedCutterKind, ImportedTaperedKind, TaperedBallFault, TaperedGrooveCutter,
            TaperedSimMode,
        },
        tapered_cutters::{
            measure_groove_top_width_from_probes, verify_3d_finishing_has_positive_passes,
            verify_backplot_resolved_taper_angle, verify_backplot_resolved_tapered_ball_tip,
            verify_backplot_zero_critical_errors, verify_gpu_vs_cpu_volume_parity,
            verify_groove_width_matches_theory, verify_imported_taper_half_angle,
            verify_imported_tapered_kind, verify_imported_tip_diameter,
            verify_preferred_catalog_has_5deg_tapered_ball,
            verify_preferred_catalog_has_20deg_engraving_bit,
            verify_rotary_positive_removal_zero_critical,
            verify_tapered_ball_derived_upper_diameter, verify_tapered_ball_fault_rejected,
            verify_tapered_ball_no_boss_wall_gouge, verify_tool_is_tapered_ball,
            verify_tool_taper_angle, verify_tool_tip_diameter,
        },
    },
    template::StepParam,
};

fn sample_tapered_ball(tip_mm: f64, taper_deg: f64, flute_mm: f64, shank_mm: f64) -> Tool {
    Tool {
        id: ToolId("tb_test".into()),
        tool_number: 1,
        length_offset_number: 1,
        diameter_offset_number: 1,
        name: "Test Tapered Ball".into(),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::Flood,
        stickout_length_mm: 24.0,
        geometry: CutterGeometry::TaperedBallEndmill {
            tip_diameter_mm: tip_mm,
            taper_angle_deg: taper_deg,
            flute_length_mm: flute_mm,
            overall_length_mm: 50.0,
            shank_diameter_mm: shank_mm,
            flutes: 2,
        },
        presets: Vec::new(),
    }
}

fn sample_flat_endmill(dia_mm: f64) -> Tool {
    Tool {
        id: ToolId("flat_test".into()),
        tool_number: 2,
        length_offset_number: 2,
        diameter_offset_number: 2,
        name: "Test Flat".into(),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::Flood,
        stickout_length_mm: 24.0,
        geometry: CutterGeometry::FlatEndmill {
            diameter_mm: dia_mm,
            flute_length_mm: 18.0,
            overall_length_mm: 50.0,
            shank_diameter_mm: dia_mm,
            flutes: 3,
        },
        presets: Vec::new(),
    }
}

fn sample_sim_result(
    initial: f64,
    remaining: f64,
    removed: f64,
    critical: usize,
    probes: Vec<DriverRayProbeResult>,
) -> DriverSimResult {
    DriverSimResult {
        carried_over_from_setup: None,
        stock_kind: "heightfield".into(),
        initial_stock_volume_mm3: initial,
        starting_stock_volume_mm3: initial,
        remaining_stock_volume_mm3: remaining,
        removed_volume_mm3: removed,
        total_time_sec: 10.0,
        critical_error_count: critical,
        warning_count: 0,
        diagnostics: Vec::new(),
        error_report: None,
        surface_finish_report: None,
        smooth_preview: None,
        ray_probes: probes,
        tab_verification: None,
        rotary_zone_metrics: None,
        full_result: None,
        backend_is_gpu: false,
        exported_stock_stl_bytes: None,
    }
}

fn sample_backplot_obs(
    detail: Option<BackplotResolvedToolDetail>,
    crit: usize,
) -> BackplotRunObservation {
    let mut details = BTreeMap::new();
    if let Some(d) = detail {
        details.insert(1, d);
    }
    BackplotRunObservation {
        label: "p49_neg.nc".into(),
        passed: crit == 0,
        initial_units: UnitsFallback::Millimeters,
        detected_rotary_axis: None,
        total_segments: 6,
        section_count: 1,
        tool_numbers_used: vec![1],
        stock_source: BackplotStockSource::AutoFitFromToolpath,
        stock_kind: "box".into(),
        stock_size_mm: [40.0, 20.0, 8.0],
        stock_rotary_axis: None,
        header_tool_numbers: vec![1],
        header_tool_diameters_mm: BTreeMap::new(),
        header_wcs_origin_hint: None,
        header_safe_clearance_z_mm: None,
        header_safe_retract_z_mm: None,
        resolved_tools: BTreeMap::new(),
        resolved_tool_details: details,
        total_time_sec: 5.0,
        cutting_distance_mm: 24.0,
        rapid_distance_mm: 10.0,
        removed_volume_mm3: 15.0,
        critical_error_count: crit,
        warning_count: 0,
        machine_warnings: Vec::new(),
        parse_diagnostics: Vec::new(),
        sim_diagnostics: Vec::new(),
    }
}

fn make_probe(y: f64, top_z: f64) -> DriverRayProbeResult {
    DriverRayProbeResult {
        origin_wcs: [10.0, y, 5.0],
        dir_wcs: [0.0, 0.0, -1.0],
        hit: true,
        span_count: 1,
        spans: vec![DriverRaySpan {
            t_enter: 5.0 - top_z,
            t_exit: 11.0,
            length_mm: 6.0 + top_z,
            entry_wcs: [10.0, y, top_z],
            exit_wcs: [10.0, y, -6.0],
        }],
    }
}

fn stable_modal_report(drift_px: f32, frames: usize, exotic: Vec<String>) -> ModalStabilityReport {
    ModalStabilityReport {
        window_id: "chipcutter_tool_library_modal".into(),
        frame_count: frames,
        settled_rect: egui::Rect::from_min_size(egui::pos2(10.0, 10.0), egui::vec2(900.0, 640.0)),
        max_width_drift_px: drift_px,
        max_height_drift_px: drift_px,
        exotic_glyph_violations: exotic,
        rendered_texts: vec!["Upper Dia (Derived)".into(), "Taper Angle".into()],
    }
}

#[test]
fn p49_step_param_enums_reject_unknown_and_parse_all_variants() {
    for &tok in TaperedBallFault::VARIANTS {
        assert!(TaperedBallFault::parse(tok).is_some());
    }
    assert!(TaperedBallFault::parse("unknown-fault").is_none());

    for &tok in FusionTaperedCutterKind::VARIANTS {
        assert!(FusionTaperedCutterKind::parse(tok).is_some());
    }
    assert!(FusionTaperedCutterKind::parse("flat-endmill").is_none());

    for &tok in ImportedTaperedKind::VARIANTS {
        assert!(ImportedTaperedKind::parse(tok).is_some());
    }
    assert!(ImportedTaperedKind::parse("twist-drill").is_none());

    for &tok in TaperedGrooveCutter::VARIANTS {
        assert!(TaperedGrooveCutter::parse(tok).is_some());
    }
    assert!(TaperedGrooveCutter::parse("ball-nose").is_none());

    for &tok in TaperedSimMode::VARIANTS {
        assert!(TaperedSimMode::parse(tok).is_some());
    }
    assert!(TaperedSimMode::parse("rotary-only").is_none());
}

#[test]
fn negative_tapered_ball_authoring_verifiers_reject_wrong_kind_tip_angle_and_upper() {
    let valid = sample_tapered_ball(1.0, 5.0, 15.0, 6.0);
    let flat = sample_flat_endmill(1.0);

    assert!(verify_tool_is_tapered_ball(&valid).is_ok());
    assert!(verify_tool_is_tapered_ball(&flat).is_err());

    assert!(verify_tool_tip_diameter(&valid, 1.0).is_ok());
    assert!(verify_tool_tip_diameter(&valid, 1.5).is_err());

    assert!(verify_tool_taper_angle(&valid, 5.0).is_ok());
    assert!(verify_tool_taper_angle(&valid, 8.0).is_err());
    assert!(verify_tool_taper_angle(&flat, 5.0).is_err());

    assert!(verify_tapered_ball_derived_upper_diameter(&valid, 1.0).is_ok());
    // Degenerate cutter whose upper cutting diameter does not exceed tip diameter
    let degenerate = sample_tapered_ball(6.0, 5.0, 15.0, 6.0);
    assert!(verify_tapered_ball_derived_upper_diameter(&degenerate, 6.0).is_err());
}

#[test]
fn negative_tapered_ball_fault_rejection_verifier_rejects_accepted_or_mutated_or_wrong_reason() {
    let good = P49ToolRejectOutcome {
        rejected: true,
        error_message: "taper angle (50°) must satisfy 0° < angle < 45°".into(),
        tool_count_unchanged: true,
    };
    assert!(
        verify_tapered_ball_fault_rejected(&good, TaperedBallFault::TaperAngleOutOfRange).is_ok()
    );

    let accepted = P49ToolRejectOutcome {
        rejected: false,
        error_message: String::new(),
        tool_count_unchanged: true,
    };
    assert!(
        verify_tapered_ball_fault_rejected(&accepted, TaperedBallFault::ZeroTipDiameter).is_err()
    );

    let mutated = P49ToolRejectOutcome {
        rejected: true,
        error_message: "invalid diameter".into(),
        tool_count_unchanged: false,
    };
    assert!(
        verify_tapered_ball_fault_rejected(&mutated, TaperedBallFault::ZeroTipDiameter).is_err()
    );

    let wrong_msg = P49ToolRejectOutcome {
        rejected: true,
        error_message: "unrelated I/O failure".into(),
        tool_count_unchanged: true,
    };
    assert!(
        verify_tapered_ball_fault_rejected(&wrong_msg, TaperedBallFault::TipWiderThanShank)
            .is_err()
    );
}

#[test]
fn negative_fusion_tapered_import_verifiers_reject_empty_wrong_kind_tip_and_half_angle() {
    let empty_rep = FusionImportReport {
        library: ToolLibrary {
            schema_version: 1,
            name: "empty".into(),
            tools: Vec::new(),
        },
        imported_tool_count: 0,
        imported_preset_count: 0,
        warnings: Vec::new(),
    };
    assert!(
        verify_imported_tapered_kind(&empty_rep, ImportedTaperedKind::TaperedBallNose).is_err()
    );
    assert!(verify_imported_tip_diameter(&empty_rep, 0.4).is_err());
    assert!(verify_imported_taper_half_angle(&empty_rep, 10.0).is_err());

    let tb_rep = FusionImportReport {
        library: ToolLibrary {
            schema_version: 1,
            name: "tb".into(),
            tools: vec![sample_tapered_ball(0.4, 7.5, 15.0, 6.0)],
        },
        imported_tool_count: 1,
        imported_preset_count: 0,
        warnings: Vec::new(),
    };
    assert!(verify_imported_tapered_kind(&tb_rep, ImportedTaperedKind::TaperedBallNose).is_ok());
    assert!(verify_imported_tapered_kind(&tb_rep, ImportedTaperedKind::ChamferMill).is_err());
    assert!(verify_imported_tip_diameter(&tb_rep, 0.4).is_ok());
    assert!(verify_imported_tip_diameter(&tb_rep, 0.9).is_err());
    assert!(verify_imported_taper_half_angle(&tb_rep, 7.5).is_ok());
    assert!(verify_imported_taper_half_angle(&tb_rep, 12.0).is_err());
}

#[test]
fn negative_steep_wall_protection_verifiers_reject_empty_and_gouging_toolpaths() {
    let empty_tp = GeneratedToolpath {
        op_id: "op_empty".into(),
        events: Vec::new(),
        segments_wcs: Vec::new(),
        stats: ToolpathStats::default(),
        tab_markers_wcs: Vec::new(),
        warnings: Vec::new(),
        clearing_stage: None,
        rapid_lifts_inserted: 0,
        max_lifted_z_wcs: 0.0,
    };
    assert!(verify_3d_finishing_has_positive_passes(&empty_tp).is_err());

    let tool = sample_tapered_ball(2.0, 10.0, 16.0, 10.0);
    // Cutting pass deep alongside a vertical boss wall whose upper cone penetrates the wall.
    let gouging_tp = GeneratedToolpath {
        op_id: "op_gouge".into(),
        events: Vec::new(),
        segments_wcs: vec![ToolpathSegment3D {
            start_wcs: DVec3::new(9.2, 20.0, 6.0),
            end_wcs: DVec3::new(9.2, 30.0, 6.0),
            motion: SegmentMotion3D::Linear {
                feed_mm_min: 500.0,
                role: MotionRole::Cut,
            },
            start_rotary_deg: 0.0,
            end_rotary_deg: 0.0,
        }],
        stats: ToolpathStats {
            cutting_distance_mm: 10.0,
            ..ToolpathStats::default()
        },
        tab_markers_wcs: Vec::new(),
        warnings: Vec::new(),
        clearing_stage: None,
        rapid_lifts_inserted: 0,
        max_lifted_z_wcs: 0.0,
    };
    assert!(verify_3d_finishing_has_positive_passes(&gouging_tp).is_ok());
    assert!(
        verify_tapered_ball_no_boss_wall_gouge(
            &gouging_tp,
            &tool,
            DVec2::new(10.0, 10.0),
            DVec2::new(40.0, 40.0),
            6.0,
            16.0,
            0.15,
        )
        .is_err()
    );
}

#[test]
fn negative_preferred_catalog_verifiers_reject_missing_carvera_tools() {
    let empty: Vec<Tool> = Vec::new();
    assert!(verify_preferred_catalog_has_20deg_engraving_bit(&empty).is_err());
    assert!(verify_preferred_catalog_has_5deg_tapered_ball(&empty).is_err());

    let wrong = vec![
        sample_flat_endmill(3.175),
        sample_tapered_ball(1.0, 10.0, 15.0, 6.0),
    ];
    assert!(verify_preferred_catalog_has_20deg_engraving_bit(&wrong).is_err());
    assert!(verify_preferred_catalog_has_5deg_tapered_ball(&wrong).is_err());

    let good = vec![
        build_groove_metrology_tool(TaperedGrooveCutter::NarrowVBit),
        build_groove_metrology_tool(TaperedGrooveCutter::TaperedBallNose),
    ];
    assert!(verify_preferred_catalog_has_20deg_engraving_bit(&good).is_ok());
    assert!(verify_preferred_catalog_has_5deg_tapered_ball(&good).is_ok());
}

#[test]
fn negative_groove_width_and_gpu_parity_verifiers_reject_uncut_wrong_width_and_mismatch() {
    let ys: Vec<f64> = (0..11).map(|i| 5.0 + (i as f64) * 0.2).collect();
    let uncut_probes: Vec<DriverRayProbeResult> = ys.iter().map(|&y| make_probe(y, 0.0)).collect();
    assert!(measure_groove_top_width_from_probes(&uncut_probes, &ys, 0.0).is_err());

    // Simulate a groove ~1.6 mm wide where a 20 deg V-bit at 1.0 mm depth should be ~0.453 mm wide.
    let wide_probes: Vec<DriverRayProbeResult> = ys
        .iter()
        .map(|&y| make_probe(y, if (y - 6.0).abs() <= 0.8 { -1.0 } else { 0.0 }))
        .collect();
    let bad_sim = sample_sim_result(1440.0, 1400.0, 40.0, 0, wide_probes);
    assert!(
        verify_groove_width_matches_theory(
            &bad_sim,
            &ys,
            0.0,
            TaperedGrooveCutter::NarrowVBit,
            1.0,
            0.24,
        )
        .is_err()
    );

    let cpu = sample_sim_result(1440.0, 1400.0, 40.0, 0, Vec::new());
    let gpu_mismatch = sample_sim_result(1440.0, 1200.0, 240.0, 0, Vec::new());
    assert!(verify_gpu_vs_cpu_volume_parity(&cpu, &gpu_mismatch, "volumetric-3d").is_err());

    let gpu_zero = sample_sim_result(1440.0, 1440.0, 0.0, 0, Vec::new());
    assert!(verify_rotary_positive_removal_zero_critical(&cpu, &gpu_zero).is_err());

    let gpu_crit = sample_sim_result(1440.0, 1400.0, 40.0, 1, Vec::new());
    assert!(verify_rotary_positive_removal_zero_critical(&cpu, &gpu_crit).is_err());
}

#[test]
fn negative_backplot_tapered_verifiers_reject_wrong_kind_tip_angle_and_critical_errors() {
    let good_detail = BackplotResolvedToolDetail {
        source: BackplotToolSource::HeaderComment,
        kind: "Tapered Ball Endmill".into(),
        diameter_mm: 0.8,
        tip_diameter_mm: Some(0.8),
        included_angle_deg: None,
        taper_angle_deg: Some(7.0),
    };
    let good_obs = sample_backplot_obs(Some(good_detail), 0);
    assert!(verify_backplot_resolved_tapered_ball_tip(&good_obs, 0.8).is_ok());
    assert!(verify_backplot_resolved_taper_angle(&good_obs, 7.0).is_ok());
    assert!(verify_backplot_zero_critical_errors(&good_obs).is_ok());

    assert!(verify_backplot_resolved_tapered_ball_tip(&good_obs, 1.2).is_err());
    assert!(verify_backplot_resolved_taper_angle(&good_obs, 3.0).is_err());

    let missing_obs = sample_backplot_obs(None, 0);
    assert!(verify_backplot_resolved_tapered_ball_tip(&missing_obs, 0.8).is_err());
    assert!(verify_backplot_resolved_taper_angle(&missing_obs, 7.0).is_err());

    let flat_detail = BackplotResolvedToolDetail {
        source: BackplotToolSource::FallbackDefault,
        kind: "Flat Endmill".into(),
        diameter_mm: 0.8,
        tip_diameter_mm: None,
        included_angle_deg: None,
        taper_angle_deg: None,
    };
    let flat_obs = sample_backplot_obs(Some(flat_detail), 2);
    assert!(verify_backplot_resolved_tapered_ball_tip(&flat_obs, 0.8).is_err());
    assert!(verify_backplot_resolved_taper_angle(&flat_obs, 7.0).is_err());
    assert!(verify_backplot_zero_critical_errors(&flat_obs).is_err());
}

#[test]
fn negative_gui_tool_library_visual_parity_and_backplot_verifiers_reject_defective_state() {
    let good_tool = sample_tapered_ball(1.0, 6.5, 15.0, 6.0);

    let drifted_tl = P49ToolLibraryTaperObs {
        stability: stable_modal_report(2.5, 10, Vec::new()),
        selected_tool: Some(good_tool.clone()),
        rendered_texts: vec!["Upper Dia (Derived)".into()],
        displayed_upper_diameter_mm: Some(3.6),
    };
    assert!(verify_tool_library_stability(&drifted_tl).is_err());

    let wrong_angle_tl = P49ToolLibraryTaperObs {
        stability: stable_modal_report(0.0, 10, Vec::new()),
        selected_tool: Some(good_tool.clone()),
        rendered_texts: vec!["Upper Dia (Derived)".into()],
        displayed_upper_diameter_mm: Some(3.6),
    };
    assert!(verify_tool_library_stability(&wrong_angle_tl).is_ok());
    assert!(verify_tool_library_taper_and_upper_dia(&wrong_angle_tl, 6.5).is_ok());
    assert!(verify_tool_library_taper_and_upper_dia(&wrong_angle_tl, 9.0).is_err());

    let missing_upper_tl = P49ToolLibraryTaperObs {
        stability: stable_modal_report(0.0, 10, Vec::new()),
        selected_tool: Some(good_tool.clone()),
        rendered_texts: vec!["Taper Angle".into()],
        displayed_upper_diameter_mm: None,
    };
    assert!(verify_tool_library_taper_and_upper_dia(&missing_upper_tl, 6.5).is_err());

    let bad_vis = P49VisualProfileParityObs {
        selected_tool: Some(good_tool.clone()),
        schematic_station_count: 12,
        max_schematic_deviation_mm: 0.05,
        mesh_vertex_count: 200,
        mesh_triangle_count: 360,
        max_mesh_deviation_mm: 0.05,
    };
    assert!(verify_2d_schematic_profile_parity(&bad_vis).is_err());
    assert!(verify_3d_mesh_profile_parity(&bad_vis).is_err());

    let good_vis = P49VisualProfileParityObs {
        selected_tool: Some(good_tool.clone()),
        schematic_station_count: 12,
        max_schematic_deviation_mm: 0.001,
        mesh_vertex_count: 200,
        mesh_triangle_count: 360,
        max_mesh_deviation_mm: 0.002,
    };
    assert!(verify_2d_schematic_profile_parity(&good_vis).is_ok());
    assert!(verify_3d_mesh_profile_parity(&good_vis).is_ok());

    let bad_bp = P49BackplotOverrideObs {
        frames_checked: 10,
        max_height_drift_px: 2.0,
        max_width_drift_px: 0.0,
        exotic_glyph_violations: Vec::new(),
        override_tool: Some(sample_flat_endmill(6.0)),
        effective_tool: Some(sample_flat_endmill(6.0)),
        rendered_texts: vec!["Tapered Ball".into()],
    };
    assert!(verify_backplot_tapered_ball_override(&bad_bp, 6.5).is_err());
    assert!(verify_backplot_inspector_stability(&bad_bp).is_err());

    let good_bp = P49BackplotOverrideObs {
        frames_checked: 10,
        max_height_drift_px: 0.0,
        max_width_drift_px: 0.0,
        exotic_glyph_violations: Vec::new(),
        override_tool: Some(good_tool.clone()),
        effective_tool: Some(good_tool),
        rendered_texts: vec!["Tapered Ball".into(), "Taper (deg):".into()],
    };
    assert!(verify_backplot_tapered_ball_override(&good_bp, 6.5).is_ok());
    assert!(verify_backplot_tapered_ball_override(&good_bp, 3.0).is_err());
    assert!(verify_backplot_inspector_stability(&good_bp).is_ok());
}
