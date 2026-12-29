//! Deterministic negative-assertion unit tests for Phase 50 (`p50-m6`) `Then` verifiers and
//! `StepParam` enums (per `behavior/RULES.md`).
//!
//! Proves every new Phase 50 `Then` verification helper fails deterministically on missing,
//! inverted, double-scaled, misclassified, or out-of-tolerance state, and every new `StepParam`
//! enum parses all declared tokens while rejecting unknown tokens.

use std::collections::BTreeMap;

use chip_gcode::UnitsFallback;
use chip_math::{Aabb3, DVec3, DisplayUnit, MM_PER_INCH};
use chip_post::PostOutputFile;
use chip_project::{
    BackplotStockSource, BackplotToolSource, DiagnosticSeverity, ProjectValidationReport,
    ValidationDiagnostic,
};
use chip_sim::{SimDiagnostic, SimDiagnosticCounts, SimIssueKind, SimSeverity};
use chip_tools::{CoolantMode, CutterGeometry, CutterKind, SpindleDirection, Tool, ToolId};

use crate::{
    builders::gui_harness::ModalStabilityReport,
    driver::{
        BackplotRunObservation, DriverSimResult,
        backplot_shared::BackplotResolvedToolDetail,
        p50_types::{
            P50Block123DupObs, P50MirroredPartObs, P50ParamRejectOutcome, P50RotaryHeightsObs,
            P50SampleCatalogObs, P50SecondPartImportObs, P50ToolHolderVisualObs,
        },
    },
    steps::{
        gui::p50_ssot_ui::{
            verify_2d_holder_schematic_parity, verify_3d_holder_mesh_parity,
            verify_mirrored_gizmo_pivot_parity, verify_mirrored_picker_bounds_parity,
            verify_operation_inspector_stability, verify_rotary_heights_circumscribed_radius,
            verify_tool_library_holder_stability,
        },
        p50_ssot_parity::{
            verify_added_tool_cutter_kind, verify_added_tool_diameter,
            verify_backplot_cutter_diameter, verify_backplot_cutter_kind,
            verify_backplot_inch_safe_z, verify_backplot_inch_stock_dims,
            verify_backplot_preserves_datum_pin_wcs, verify_backplot_travel_and_rpm_warnings,
            verify_block123_duplicate_offset_clear, verify_effective_stepover_persisted,
            verify_invalid_param_rejected, verify_micro_bull_nose_corner_radius,
            verify_project_validation_travel_and_rpm_warnings,
            verify_sample_catalog_zero_slug_drift, verify_second_part_effective_excluded,
            verify_second_part_placement_list_excluded,
            verify_sim_reports_critical_holder_collision, verify_single_wcs_zero_header_line,
            verify_tool_validates_cleanly, verify_two_block123_fixtures,
            verify_validation_clamp_overhang_error,
        },
        params::{
            P50DefaultCutter, P50HolderBaseSimMode, P50HolderSimMode, P50InvalidParamKind,
            P50SpecialtyCutter, P50StepoverStrategy,
        },
    },
    template::StepParam,
};

fn make_tool(kind: CutterKind, dia_mm: f64) -> Tool {
    let geometry = CutterGeometry::default_for_kind(kind, dia_mm);
    Tool {
        id: ToolId("p50_neg_tool".into()),
        tool_number: 1,
        length_offset_number: 1,
        diameter_offset_number: 1,
        name: "Neg Test Tool".into(),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::Flood,
        stickout_length_mm: geometry.default_stickout_length_mm(),
        geometry,
        presets: Vec::new(),
    }
}

fn blank_sim(diags: Vec<SimDiagnostic>) -> DriverSimResult {
    let counts = SimDiagnosticCounts::from_diagnostics(&diags);
    DriverSimResult {
        carried_over_from_setup: None,
        stock_kind: "tridexel".into(),
        initial_stock_volume_mm3: 10_000.0,
        starting_stock_volume_mm3: 10_000.0,
        remaining_stock_volume_mm3: 9_800.0,
        removed_volume_mm3: 200.0,
        total_time_sec: 10.0,
        critical_error_count: counts.critical_errors,
        warning_count: counts.warnings,
        diagnostics: diags,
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

fn blank_backplot() -> BackplotRunObservation {
    BackplotRunObservation {
        label: "p50_neg.nc".into(),
        passed: true,
        initial_units: UnitsFallback::Millimeters,
        detected_rotary_axis: None,
        total_segments: 8,
        section_count: 1,
        tool_numbers_used: vec![1],
        stock_source: BackplotStockSource::HeaderComment,
        stock_kind: "box".into(),
        stock_size_mm: [76.2, 50.8, 19.05],
        stock_rotary_axis: None,
        header_tool_numbers: vec![1],
        header_tool_diameters_mm: BTreeMap::new(),
        header_wcs_origin_hint: None,
        header_safe_clearance_z_mm: None,
        header_safe_retract_z_mm: None,
        resolved_tools: BTreeMap::new(),
        resolved_tool_details: BTreeMap::new(),
        total_time_sec: 4.0,
        cutting_distance_mm: 40.0,
        rapid_distance_mm: 10.0,
        removed_volume_mm3: 100.0,
        critical_error_count: 0,
        warning_count: 0,
        machine_warnings: Vec::new(),
        parse_diagnostics: Vec::new(),
        sim_diagnostics: Vec::new(),
    }
}

fn modal_report(drift_px: f32, frames: usize, exotic: Vec<String>) -> ModalStabilityReport {
    ModalStabilityReport {
        window_id: "chipcutter_tool_library_modal".into(),
        frame_count: frames,
        settled_rect: egui::Rect::from_min_size(egui::pos2(10.0, 10.0), egui::vec2(900.0, 640.0)),
        max_width_drift_px: drift_px,
        max_height_drift_px: drift_px,
        exotic_glyph_violations: exotic,
        rendered_texts: vec!["Holder Stickout".into()],
    }
}

fn make_holder_diag(severity: SimSeverity, max_excess_mm: f64, msg: &str) -> SimDiagnostic {
    SimDiagnostic {
        severity,
        kind: SimIssueKind::HolderCollision,
        op_idx: 0,
        op_id: "op1".into(),
        op_name: "Op 1".into(),
        tool_number: 1,
        global_seg_idx: 0,
        timeline_time_sec: 1.0,
        location_wcs: DVec3::ZERO,
        max_excess_mm,
        message: msg.into(),
        fixture_id: None,
        fixture_name: None,
        part_name: None,
        source_line: None,
        source_gcode: None,
    }
}

fn make_post_file(filename: &str, content: &str) -> PostOutputFile {
    PostOutputFile {
        filename: filename.into(),
        content: content.into(),
        line_count: content.lines().count(),
        max_line_chars: content.lines().map(str::len).max().unwrap_or(0),
        tool_numbers: vec![1],
        operation_names: vec!["Op 1".into()],
        est_time_sec: 5.0,
        warnings: Vec::new(),
    }
}

#[test]
fn p50_step_param_enums_parse_all_variants_and_reject_unknown() {
    for &t in P50HolderBaseSimMode::VARIANTS {
        assert!(P50HolderBaseSimMode::parse(t).is_some());
    }
    assert!(P50HolderBaseSimMode::parse("invalid-mode").is_none());

    for &t in P50HolderSimMode::VARIANTS {
        assert!(P50HolderSimMode::parse(t).is_some());
    }
    assert!(P50HolderSimMode::parse("gpu-unknown").is_none());

    for &t in P50SpecialtyCutter::VARIANTS {
        assert!(P50SpecialtyCutter::parse(t).is_some());
    }
    assert!(P50SpecialtyCutter::parse("flat-endmill").is_none());

    for &t in P50DefaultCutter::VARIANTS {
        assert!(P50DefaultCutter::parse(t).is_some());
    }
    assert!(P50DefaultCutter::parse("bogus-cutter").is_none());

    for &t in P50StepoverStrategy::VARIANTS {
        assert!(P50StepoverStrategy::parse(t).is_some());
    }
    assert!(P50StepoverStrategy::parse("drill-bore").is_none());

    for &t in P50InvalidParamKind::VARIANTS {
        assert!(P50InvalidParamKind::parse(t).is_some());
    }
    assert!(P50InvalidParamKind::parse("unknown-param").is_none());
}

#[test]
fn negative_holder_collision_verifier_rejects_missing_warning_or_zero_excess() {
    assert!(
        verify_sim_reports_critical_holder_collision(None, P50HolderSimMode::TopDown25d).is_err()
    );
    let empty = blank_sim(Vec::new());
    assert!(
        verify_sim_reports_critical_holder_collision(
            Some(&empty),
            P50HolderSimMode::GpuVolumetric3d
        )
        .is_err()
    );
    let warn_only = blank_sim(vec![make_holder_diag(
        SimSeverity::Warning,
        1.5,
        "warning only",
    )]);
    assert!(
        verify_sim_reports_critical_holder_collision(
            Some(&warn_only),
            P50HolderSimMode::RotaryCylindrical
        )
        .is_err()
    );
    let zero_excess = blank_sim(vec![make_holder_diag(
        SimSeverity::CriticalError,
        0.0,
        "zero excess",
    )]);
    assert!(
        verify_sim_reports_critical_holder_collision(
            Some(&zero_excess),
            P50HolderSimMode::GpuRotaryCylindrical
        )
        .is_err()
    );
    let good = blank_sim(vec![make_holder_diag(
        SimSeverity::CriticalError,
        1.2,
        "holder hit",
    )]);
    assert!(
        verify_sim_reports_critical_holder_collision(Some(&good), P50HolderSimMode::Volumetric3d)
            .is_ok()
    );
}

#[test]
fn negative_gcode_header_roundtrip_verifiers_reject_misclassified_double_scaled_and_duplicate_wcs()
{
    let mut bp = blank_backplot();
    // Missing tool details fails kind & diameter checks
    assert!(verify_backplot_cutter_kind(&bp, P50SpecialtyCutter::LollipopCutter).is_err());
    assert!(verify_backplot_cutter_diameter(&bp, 8.0).is_err());

    bp.resolved_tool_details.insert(
        1,
        BackplotResolvedToolDetail {
            source: BackplotToolSource::HeaderComment,
            kind: CutterKind::FlatEndmill.label().to_string(),
            diameter_mm: 8.0,
            tip_diameter_mm: None,
            included_angle_deg: None,
            taper_angle_deg: None,
        },
    );
    // FlatEndmill misclassified instead of LollipopEndmill must fail
    assert!(verify_backplot_cutter_kind(&bp, P50SpecialtyCutter::LollipopCutter).is_err());
    // Out-of-tolerance diameter must fail
    assert!(verify_backplot_cutter_diameter(&bp, 8.05).is_err());
    assert!(verify_backplot_cutter_diameter(&bp, 8.0).is_ok());

    // Double-scaled inch stock (25.4x) must fail
    bp.stock_size_mm = [3.0 * MM_PER_INCH * MM_PER_INCH, 2.0 * MM_PER_INCH, 19.05];
    assert!(verify_backplot_inch_stock_dims(&bp, 3.0, 2.0).is_err());
    bp.stock_size_mm = [3.0 * MM_PER_INCH, 2.0 * MM_PER_INCH, 19.05];
    assert!(verify_backplot_inch_stock_dims(&bp, 3.0, 2.0).is_ok());

    // Missing or double-scaled inch safe Z must fail
    assert!(verify_backplot_inch_safe_z(&bp, 12.7, 5.08).is_err());
    bp.header_safe_clearance_z_mm = Some(12.7 * MM_PER_INCH);
    bp.header_safe_retract_z_mm = Some(5.08);
    assert!(verify_backplot_inch_safe_z(&bp, 12.7, 5.08).is_err());
    bp.header_safe_clearance_z_mm = Some(12.7);
    assert!(verify_backplot_inch_safe_z(&bp, 12.7, 5.08).is_ok());

    // Duplicate WCS Zero comment lines must fail
    let dup_file = make_post_file("dup.nc", "(WCS Zero: Stock Top)\n(WCS Zero: Pin A)\nM30\n");
    assert!(verify_single_wcs_zero_header_line(&[dup_file]).is_err());
    let zero_file = make_post_file("none.nc", "G90 G21\nM30\n");
    assert!(verify_single_wcs_zero_header_line(&[zero_file]).is_err());
    let single_file = make_post_file("ok.nc", "(WCS Zero: Datum Dowel Pin A)\nM30\n");
    assert!(verify_single_wcs_zero_header_line(&[single_file]).is_ok());

    // Missing or generic WCS origin hint must fail datum-pin verifier
    assert!(verify_backplot_preserves_datum_pin_wcs(&bp, "Datum Dowel Pin A").is_err());
    bp.header_wcs_origin_hint = Some("Stock Top Center".into());
    assert!(verify_backplot_preserves_datum_pin_wcs(&bp, "Datum Dowel Pin A").is_err());
    bp.header_wcs_origin_hint = Some("Fixture Plate Pin 'Datum Dowel Pin A'".into());
    assert!(verify_backplot_preserves_datum_pin_wcs(&bp, "Datum Dowel Pin A").is_ok());
}

#[test]
fn negative_explicit_placement_and_gui_mirrored_and_rotary_verifiers() {
    let included = P50SecondPartImportObs {
        second_model_id: "m2".into(),
        effective_included: Some(true),
        placement_list_included: Some(true),
    };
    assert!(verify_second_part_effective_excluded(&included).is_err());
    assert!(verify_second_part_placement_list_excluded(&included).is_err());
    let missing = P50SecondPartImportObs {
        second_model_id: "m2".into(),
        effective_included: None,
        placement_list_included: None,
    };
    assert!(verify_second_part_effective_excluded(&missing).is_err());
    assert!(verify_second_part_placement_list_excluded(&missing).is_err());

    // Tool Library 3D mesh & 2D schematic holder parity
    let tool = make_tool(CutterKind::FlatEndmill, 6.0);
    let bad_visual = P50ToolHolderVisualObs {
        stability: modal_report(2.5, 10, Vec::new()),
        selected_tool: Some(tool.clone()),
        mesh_vertex_count: 100,
        mesh_triangle_count: 180,
        max_3d_holder_mesh_dev_mm: 0.25,
        schematic_station_count: 12,
        schematic_holder_station_count: 5,
        max_2d_holder_schematic_dev_mm: 0.05,
        observed_schematic_stickout_z_mm: Some(25.0),
    };
    assert!(verify_tool_library_holder_stability(&bad_visual).is_err());
    assert!(verify_3d_holder_mesh_parity(&bad_visual).is_err());
    assert!(verify_2d_holder_schematic_parity(&bad_visual, 25.0).is_err());
    assert!(verify_2d_holder_schematic_parity(&bad_visual, 20.0).is_err());

    // Mirrored part gizmo pivot & picker bounds
    let canonical = Aabb3::new(DVec3::new(10.0, 0.0, 0.0), DVec3::new(30.0, 20.0, 10.0));
    let shifted = Aabb3::new(DVec3::new(12.0, 0.0, 0.0), DVec3::new(32.0, 20.0, 10.0));
    let bad_mirror = P50MirroredPartObs {
        mirror_x_active: false,
        gizmo_pivot_world: Some(canonical.center()),
        canonical_posed_aabb: canonical,
        picker_bounds_aabb: canonical,
    };
    assert!(verify_mirrored_gizmo_pivot_parity(&bad_mirror).is_err());
    assert!(verify_mirrored_picker_bounds_parity(&bad_mirror).is_err());
    let off_pivot = P50MirroredPartObs {
        mirror_x_active: true,
        gizmo_pivot_world: Some(shifted.center()),
        canonical_posed_aabb: canonical,
        picker_bounds_aabb: shifted,
    };
    assert!(verify_mirrored_gizmo_pivot_parity(&off_pivot).is_err());
    assert!(verify_mirrored_picker_bounds_parity(&off_pivot).is_err());

    // Rotary Heights circumscribed radius (half * sqrt(2)) rejects un-circumscribed `half`
    let bar_w = 24.0;
    let half_only_obs = P50RotaryHeightsObs {
        frames_checked: 10,
        max_width_drift_px: 0.0,
        max_height_drift_px: 0.0,
        exotic_glyph_violations: Vec::new(),
        displayed_r_max_mm: Some(bar_w * 0.5),
        rendered_texts: vec!["R_max = 12.00 mm".into()],
    };
    assert!(verify_rotary_heights_circumscribed_radius(&half_only_obs, bar_w).is_err());
    assert!(verify_operation_inspector_stability(&half_only_obs).is_ok());

    let drifty_obs = P50RotaryHeightsObs {
        frames_checked: 10,
        max_width_drift_px: 0.0,
        max_height_drift_px: 1.5,
        exotic_glyph_violations: Vec::new(),
        displayed_r_max_mm: Some(bar_w * 0.5 * std::f64::consts::SQRT_2),
        rendered_texts: Vec::new(),
    };
    assert!(verify_rotary_heights_circumscribed_radius(&drifty_obs, bar_w).is_ok());
    assert!(verify_operation_inspector_stability(&drifty_obs).is_err());
}

#[test]
fn negative_cutter_defaults_stepover_and_parser_rejection_verifiers() {
    let flat = make_tool(CutterKind::FlatEndmill, 8.0);
    assert!(verify_added_tool_cutter_kind(&flat, P50DefaultCutter::LollipopCutter).is_err());
    assert!(verify_added_tool_diameter(&flat, 8.5).is_err());
    assert!(verify_added_tool_diameter(&flat, 8.0).is_ok());

    let mut invalid_bull = make_tool(CutterKind::BullNoseEndmill, 0.25);
    invalid_bull.geometry = CutterGeometry::BullNoseEndmill {
        diameter_mm: 0.25,
        corner_radius_mm: 0.20, // >= half of 0.25!
        flute_length_mm: 1.0,
        overall_length_mm: 38.0,
        shank_diameter_mm: 3.175,
        flutes: 2,
    };
    assert!(verify_micro_bull_nose_corner_radius(&invalid_bull, 0.25).is_err());
    assert!(verify_tool_validates_cleanly(&invalid_bull).is_err());
    let valid_bull = make_tool(CutterKind::BullNoseEndmill, 0.25);
    assert!(verify_micro_bull_nose_corner_radius(&valid_bull, 0.25).is_ok());
    assert!(verify_tool_validates_cleanly(&valid_bull).is_ok());

    // Stepover persistence verifier
    assert!(
        verify_effective_stepover_persisted(None, 0.8, P50StepoverStrategy::Adaptive2D).is_err()
    );
    assert!(
        verify_effective_stepover_persisted(Some(1.2), 0.8, P50StepoverStrategy::Dovetail).is_err()
    );
    assert!(
        verify_effective_stepover_persisted(Some(0.8), 0.8, P50StepoverStrategy::SlotUndercut)
            .is_ok()
    );

    // Invalid parameter parse rejection verifier
    let accepted = P50ParamRejectOutcome {
        kind: P50InvalidParamKind::StockAnchor,
        rejected: false,
        error_message: String::new(),
    };
    assert!(verify_invalid_param_rejected(&accepted, P50InvalidParamKind::StockAnchor).is_err());
    let unrelated = P50ParamRejectOutcome {
        kind: P50InvalidParamKind::NonPositiveRpm,
        rejected: true,
        error_message: "disk I/O permission denied".into(),
    };
    assert!(
        verify_invalid_param_rejected(&unrelated, P50InvalidParamKind::NonPositiveRpm).is_err()
    );
}

#[test]
fn negative_catalog_limits_and_workholding_verifiers() {
    let drifted = P50SampleCatalogObs {
        gallery_count: 10,
        canonical_slug_count: 10,
        unique_canonical_slugs: 9,
        aliases_checked: 3,
        all_aliases_resolved: false,
        drift_errors: vec!["alias mismatch".into()],
    };
    assert!(verify_sample_catalog_zero_slug_drift(&drifted).is_err());

    // Travel-only without RPM warning must fail both project validation and backplot verifiers
    let travel_only = ProjectValidationReport {
        diagnostics: vec![ValidationDiagnostic {
            severity: DiagnosticSeverity::Warning,
            scope: "Setup 1".into(),
            message: "Setup X travel span exceeds machine X travel limit".into(),
        }],
    };
    assert!(verify_project_validation_travel_and_rpm_warnings(&travel_only).is_err());

    let mut bp_rpm_only = blank_backplot();
    bp_rpm_only
        .machine_warnings
        .push("Spindle speed 28000 RPM exceeds machine max RPM".into());
    assert!(verify_backplot_travel_and_rpm_warnings(&bp_rpm_only).is_err());

    // 1-2-3 setup block duplication verifier rejects count != 2 and stacked X offset (< 10 mm)
    let stacked = P50Block123DupObs {
        block123_count: 2,
        original_offset_x_mm: 0.0,
        duplicate_offset_x_mm: 0.0,
        delta_x_mm: 0.0,
    };
    assert!(verify_two_block123_fixtures(&stacked).is_ok());
    assert!(verify_block123_duplicate_offset_clear(&stacked).is_err());
    let single = P50Block123DupObs {
        block123_count: 1,
        original_offset_x_mm: 0.0,
        duplicate_offset_x_mm: 30.0,
        delta_x_mm: 30.0,
    };
    assert!(verify_two_block123_fixtures(&single).is_err());

    // Out-of-range clamp overhang rejects warning-only or unrelated errors
    let warn_clamp = ProjectValidationReport {
        diagnostics: vec![ValidationDiagnostic {
            severity: DiagnosticSeverity::Warning,
            scope: "Setup 1".into(),
            message: "clamp nose_overhang warning".into(),
        }],
    };
    assert!(verify_validation_clamp_overhang_error(&warn_clamp).is_err());
    let err_clamp = ProjectValidationReport {
        diagnostics: vec![ValidationDiagnostic {
            severity: DiagnosticSeverity::Error,
            scope: "Setup 1".into(),
            message:
                "clamp 'C1' nose_overhang (35.00 mm) must be smaller than strap_length (30.00 mm)."
                    .into(),
        }],
    };
    assert!(verify_validation_clamp_overhang_error(&err_clamp).is_ok());
}
