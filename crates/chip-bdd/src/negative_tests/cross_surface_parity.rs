//! Deterministic negative-assertion unit tests for Phase 50 (`p50-m6`) `Then` verifiers and
//! `StepParam` enums.

use chip_math::{Aabb3, DVec3, MM_PER_INCH};
use chip_project::{
    BackplotStockSource, BackplotToolSource, DiagnosticSeverity, ProjectValidationReport,
    ValidationDiagnostic,
};
use chip_sim::{SimIssueKind, SimSeverity};
use chip_tools::{CutterGeometry, CutterKind, Tool};

use super::{
    assert_step_param_hygiene, blank_backplot_obs, make_driver_sim, make_post_file, make_sim_diag,
    valid_stability,
};
use crate::{
    driver::{
        BackplotRunObservation,
        backplot_shared::BackplotResolvedToolDetail,
        cross_surface_parity_types::{
            P50Block123DupObs, P50MirroredPartObs, P50ParamRejectOutcome, P50RotaryHeightsObs,
            P50SampleCatalogObs, P50SecondPartImportObs, P50ToolHolderVisualObs,
        },
    },
    steps::{
        cross_surface_parity::*,
        gui::cross_surface_parity_ui::*,
        params::{
            DefaultCutterKind, HolderBaseSimMode, HolderSimMode, InvalidCamParamKind,
            SpecialtyCutterKind, StepoverStrategyKind,
        },
    },
    template::StepParam,
};

fn make_tool(kind: CutterKind, dia_mm: f64) -> Tool {
    let geometry = CutterGeometry::default_for_kind(kind, dia_mm);
    let stickout = geometry.default_stickout_length_mm();
    crate::builders::tools::custom_tool("p50_neg_tool", 1, "Neg Test Tool", stickout, geometry)
}

fn blank_backplot() -> BackplotRunObservation {
    BackplotRunObservation {
        label: "p50_neg.nc".into(),
        total_segments: 8,
        section_count: 1,
        tool_numbers_used: vec![1],
        stock_source: BackplotStockSource::HeaderComment,
        stock_size_mm: [76.2, 50.8, 19.05],
        header_tool_numbers: vec![1],
        total_time_sec: 4.0,
        cutting_distance_mm: 40.0,
        rapid_distance_mm: 10.0,
        removed_volume_mm3: 100.0,
        ..blank_backplot_obs()
    }
}

#[test]
fn p50_step_param_enums_parse_all_variants_and_reject_unknown() {
    assert_step_param_hygiene::<HolderBaseSimMode>();
    assert_step_param_hygiene::<HolderSimMode>();
    assert_step_param_hygiene::<SpecialtyCutterKind>();
    assert_step_param_hygiene::<DefaultCutterKind>();
    assert_step_param_hygiene::<StepoverStrategyKind>();
    assert_step_param_hygiene::<InvalidCamParamKind>();
    assert!(HolderBaseSimMode::parse("invalid-mode").is_none());
    assert!(HolderSimMode::parse("gpu-unknown").is_none());
    assert!(SpecialtyCutterKind::parse("flat-endmill").is_none());
    assert!(DefaultCutterKind::parse("bogus-cutter").is_none());
    assert!(StepoverStrategyKind::parse("drill-bore").is_none());
    assert!(InvalidCamParamKind::parse("unknown-param").is_none());
}

#[test]
fn negative_holder_collision_verifier_rejects_missing_warning_or_zero_excess() {
    let holder_diag = |sev, excess, msg: &str| {
        let mut d = make_sim_diag(SimIssueKind::HolderCollision, sev, "op1");
        d.max_excess_mm = excess;
        d.message = msg.into();
        d
    };
    assert!(verify_sim_reports_critical_holder_collision(None, HolderSimMode::TopDown25d).is_err());
    assert!(
        verify_sim_reports_critical_holder_collision(
            Some(&make_driver_sim(Vec::new())),
            HolderSimMode::GpuVolumetric3d
        )
        .is_err()
    );
    assert!(
        verify_sim_reports_critical_holder_collision(
            Some(&make_driver_sim(vec![holder_diag(
                SimSeverity::Warning,
                1.5,
                "warning only"
            )])),
            HolderSimMode::RotaryCylindrical
        )
        .is_err()
    );
    assert!(
        verify_sim_reports_critical_holder_collision(
            Some(&make_driver_sim(vec![holder_diag(
                SimSeverity::CriticalError,
                0.0,
                "zero excess"
            )])),
            HolderSimMode::GpuRotaryCylindrical
        )
        .is_err()
    );
    assert!(
        verify_sim_reports_critical_holder_collision(
            Some(&make_driver_sim(vec![holder_diag(
                SimSeverity::CriticalError,
                1.2,
                "holder hit"
            )])),
            HolderSimMode::Volumetric3d
        )
        .is_ok()
    );
}

#[test]
fn negative_gcode_header_roundtrip_verifiers_reject_misclassified_double_scaled_and_duplicate_wcs()
{
    let mut bp = blank_backplot();
    assert!(verify_backplot_cutter_kind(&bp, SpecialtyCutterKind::LollipopCutter).is_err());
    assert!(verify_backplot_cutter_diameter(&bp, 8.0).is_err());

    bp.resolved_tool_details.insert(
        1,
        BackplotResolvedToolDetail {
            source: BackplotToolSource::HeaderComment,
            kind: CutterKind::FlatEndmill.label().into(),
            diameter_mm: 8.0,
            tip_diameter_mm: None,
            included_angle_deg: None,
            taper_angle_deg: None,
        },
    );
    assert!(verify_backplot_cutter_kind(&bp, SpecialtyCutterKind::LollipopCutter).is_err());
    assert!(verify_backplot_cutter_diameter(&bp, 8.05).is_err());
    assert!(verify_backplot_cutter_diameter(&bp, 8.0).is_ok());

    bp.stock_size_mm = [3.0 * MM_PER_INCH * MM_PER_INCH, 2.0 * MM_PER_INCH, 19.05];
    assert!(verify_backplot_inch_stock_dims(&bp, 3.0, 2.0).is_err());
    bp.stock_size_mm = [3.0 * MM_PER_INCH, 2.0 * MM_PER_INCH, 19.05];
    assert!(verify_backplot_inch_stock_dims(&bp, 3.0, 2.0).is_ok());

    assert!(verify_backplot_inch_safe_z(&bp, 12.7, 5.08).is_err());
    bp.header_safe_clearance_z_mm = Some(12.7 * MM_PER_INCH);
    bp.header_safe_retract_z_mm = Some(5.08);
    assert!(verify_backplot_inch_safe_z(&bp, 12.7, 5.08).is_err());
    bp.header_safe_clearance_z_mm = Some(12.7);
    assert!(verify_backplot_inch_safe_z(&bp, 12.7, 5.08).is_ok());

    assert!(
        verify_single_wcs_zero_header_line(&[make_post_file(
            "dup.nc",
            "(WCS Zero: Stock Top)\n(WCS Zero: Pin A)\nM30\n"
        )])
        .is_err()
    );
    assert!(
        verify_single_wcs_zero_header_line(&[make_post_file("none.nc", "G90 G21\nM30\n")]).is_err()
    );
    assert!(
        verify_single_wcs_zero_header_line(&[make_post_file(
            "ok.nc",
            "(WCS Zero: Datum Dowel Pin A)\nM30\n"
        )])
        .is_ok()
    );

    assert!(verify_backplot_preserves_datum_pin_wcs(&bp, "Datum Dowel Pin A").is_err());
    bp.header_wcs_origin_hint = Some("Stock Top Center".into());
    assert!(verify_backplot_preserves_datum_pin_wcs(&bp, "Datum Dowel Pin A").is_err());
    bp.header_wcs_origin_hint = Some("Fixture Plate Pin 'Datum Dowel Pin A'".into());
    assert!(verify_backplot_preserves_datum_pin_wcs(&bp, "Datum Dowel Pin A").is_ok());
}

#[test]
fn negative_explicit_placement_and_gui_mirrored_and_rotary_verifiers() {
    for (eff, list) in [(Some(true), Some(true)), (None, None)] {
        let obs = P50SecondPartImportObs {
            second_model_id: "m2".into(),
            effective_included: eff,
            placement_list_included: list,
        };
        assert!(verify_second_part_effective_excluded(&obs).is_err());
        assert!(verify_second_part_placement_list_excluded(&obs).is_err());
    }

    let mut stab = valid_stability("chipcutter_tool_library_modal");
    stab.max_width_drift_px = 2.5;
    stab.max_height_drift_px = 2.5;
    let bad_visual = P50ToolHolderVisualObs {
        stability: stab,
        selected_tool: Some(make_tool(CutterKind::FlatEndmill, 6.0)),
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

    let canonical = Aabb3::new(DVec3::new(10.0, 0.0, 0.0), DVec3::new(30.0, 20.0, 10.0));
    let shifted = Aabb3::new(DVec3::new(12.0, 0.0, 0.0), DVec3::new(32.0, 20.0, 10.0));
    for obs in [
        P50MirroredPartObs {
            mirror_x_active: false,
            gizmo_pivot_world: Some(canonical.center()),
            canonical_posed_aabb: canonical,
            picker_bounds_aabb: canonical,
        },
        P50MirroredPartObs {
            mirror_x_active: true,
            gizmo_pivot_world: Some(shifted.center()),
            canonical_posed_aabb: canonical,
            picker_bounds_aabb: shifted,
        },
    ] {
        assert!(verify_mirrored_gizmo_pivot_parity(&obs).is_err());
        assert!(verify_mirrored_picker_bounds_parity(&obs).is_err());
    }

    let bar_w = 24.0;
    let half_only = P50RotaryHeightsObs {
        frames_checked: 10,
        max_width_drift_px: 0.0,
        max_height_drift_px: 0.0,
        exotic_glyph_violations: Vec::new(),
        displayed_r_max_mm: Some(bar_w * 0.5),
        rendered_texts: vec!["R_max = 12.00 mm".into()],
    };
    assert!(verify_rotary_heights_circumscribed_radius(&half_only, bar_w).is_err());
    assert!(verify_operation_inspector_stability(&half_only).is_ok());

    let drifty = P50RotaryHeightsObs {
        max_height_drift_px: 1.5,
        displayed_r_max_mm: Some(bar_w * 0.5 * std::f64::consts::SQRT_2),
        rendered_texts: Vec::new(),
        ..half_only
    };
    assert!(verify_rotary_heights_circumscribed_radius(&drifty, bar_w).is_ok());
    assert!(verify_operation_inspector_stability(&drifty).is_err());
}

#[test]
fn negative_cutter_defaults_stepover_and_parser_rejection_verifiers() {
    let flat = make_tool(CutterKind::FlatEndmill, 8.0);
    assert!(verify_added_tool_cutter_kind(&flat, DefaultCutterKind::LollipopCutter).is_err());
    assert!(verify_added_tool_diameter(&flat, 8.5).is_err());
    assert!(verify_added_tool_diameter(&flat, 8.0).is_ok());

    let mut invalid_bull = make_tool(CutterKind::BullNoseEndmill, 0.25);
    invalid_bull.geometry = CutterGeometry::BullNoseEndmill {
        diameter_mm: 0.25,
        corner_radius_mm: 0.20,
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

    assert!(
        verify_effective_stepover_persisted(None, 0.8, StepoverStrategyKind::Adaptive2D).is_err()
    );
    assert!(
        verify_effective_stepover_persisted(Some(1.2), 0.8, StepoverStrategyKind::Dovetail)
            .is_err()
    );
    assert!(
        verify_effective_stepover_persisted(Some(0.8), 0.8, StepoverStrategyKind::SlotUndercut)
            .is_ok()
    );

    assert!(
        verify_invalid_param_rejected(
            &P50ParamRejectOutcome {
                kind: InvalidCamParamKind::StockAnchor,
                rejected: false,
                error_message: String::new()
            },
            InvalidCamParamKind::StockAnchor
        )
        .is_err()
    );
    assert!(
        verify_invalid_param_rejected(
            &P50ParamRejectOutcome {
                kind: InvalidCamParamKind::NonPositiveRpm,
                rejected: true,
                error_message: "disk I/O permission denied".into()
            },
            InvalidCamParamKind::NonPositiveRpm
        )
        .is_err()
    );
}

#[test]
fn negative_catalog_limits_and_workholding_verifiers() {
    assert!(
        verify_sample_catalog_zero_slug_drift(&P50SampleCatalogObs {
            gallery_count: 10,
            canonical_slug_count: 10,
            unique_canonical_slugs: 9,
            aliases_checked: 3,
            all_aliases_resolved: false,
            drift_errors: vec!["alias mismatch".into()],
        })
        .is_err()
    );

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

    let stacked = P50Block123DupObs {
        block123_count: 2,
        original_offset_x_mm: 0.0,
        duplicate_offset_x_mm: 0.0,
        delta_x_mm: 0.0,
    };
    assert!(verify_two_block123_fixtures(&stacked).is_ok());
    assert!(verify_block123_duplicate_offset_clear(&stacked).is_err());
    assert!(
        verify_two_block123_fixtures(&P50Block123DupObs {
            block123_count: 1,
            original_offset_x_mm: 0.0,
            duplicate_offset_x_mm: 30.0,
            delta_x_mm: 30.0
        })
        .is_err()
    );

    let clamp_rep = |severity, msg: &str| ProjectValidationReport {
        diagnostics: vec![ValidationDiagnostic {
            severity,
            scope: "Setup 1".into(),
            message: msg.into(),
        }],
    };
    assert!(
        verify_validation_clamp_overhang_error(&clamp_rep(
            DiagnosticSeverity::Warning,
            "clamp nose_overhang warning"
        ))
        .is_err()
    );
    assert!(
        verify_validation_clamp_overhang_error(&clamp_rep(
            DiagnosticSeverity::Error,
            "clamp 'C1' nose_overhang (35.00 mm) must be smaller than strap_length (30.00 mm)."
        ))
        .is_ok()
    );
}
