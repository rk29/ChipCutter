//! Deterministic negative unit tests (`assert_rejects_mutations!`) for every Tier 3
//! `chip-cam` and `chip-tools` `Then` verifier.

use chip_cam::{MachinabilityCheckKind, MachinabilityFix, MachinabilitySeverity};
use chip_tools::{
    AxialProfileProbe, CutterGeometry, CutterKind, CutterProfileZone, HolderStepEntry, Tool,
    ToolId, ToolProfileReport,
};

use crate::{
    driver::tier3_types::*,
    steps::{cam_advisor_and_faults::*, cam_specialty_cutters_and_imports::*, params::*},
};

fn base_advisor_fix_obs() -> AdvisorFixObservation {
    AdvisorFixObservation {
        fix_applied: true,
        op_dirty_after: true,
        initial_finding_kinds: vec![MachinabilityCheckKind::ThinChipRubbingWeld],
        post_finding_kinds: Vec::new(),
        initial_severity: MachinabilitySeverity::Warning,
        post_severity: MachinabilitySeverity::Ok,
        before_param_value: 40.0,
        after_param_value: 900.0,
        before_flag: false,
        after_flag: true,
        applied_fix: MachinabilityFix::SetCuttingFeed { feed_mm_min: 900.0 },
    }
}

#[test]
fn negative_advisor_fix_and_stepover_verifiers() {
    let base = base_advisor_fix_obs();
    assert_rejects_mutations!(
        base,
        |o| verify_advisor_fix_param_updated(o, AdvisorFixKind::SetCuttingFeed),
        [|o| o.fix_applied = false, |o| o.after_param_value = 40.0,]
    );
    assert_rejects_mutations!(
        base,
        |o| verify_advisor_fix_advisory_resolved(o, AdvisorFixKind::SetCuttingFeed),
        [
            |o| o.initial_finding_kinds.clear(),
            |o| o
                .post_finding_kinds
                .push(MachinabilityCheckKind::ThinChipRubbingWeld),
        ]
    );

    let mut stepover_base = base.clone();
    stepover_base.before_param_value = 4.0;
    stepover_base.after_param_value = 1.25;
    assert_rejects_mutations!(
        stepover_base,
        verify_stepover_strategy_updated,
        [|o| o.fix_applied = false, |o| o.after_param_value = 3.5,]
    );
    assert_rejects_mutations!(
        stepover_base,
        verify_op_marked_dirty_after_fix,
        [|o| o.op_dirty_after = false]
    );
}

#[test]
fn negative_drill_substrate_and_cam_fault_verifiers() {
    let drill = DrillMachinabilityObs {
        cutting_power_watts: 120.0,
        mrr_cm3_min: 3.5,
        has_deflection_finding: false,
        has_thin_chip_finding: false,
    };
    assert_rejects_mutations!(
        fields: drill,
        verify_pure_drill_machinability,
        [
            cutting_power_watts = 0.0,
            mrr_cm3_min = 0.0,
            has_deflection_finding = true,
            has_thin_chip_finding = true,
        ]
    );

    let sub = SubstratePhysicsComparison {
        carbide_deflection_um: 10.0,
        hss_deflection_um: 28.5,
        carbide_safety_factor: 4.0,
        hss_safety_factor: 2.2,
    };
    assert_rejects_mutations!(
        fields: sub,
        verify_hss_higher_deflection,
        [hss_deflection_um = 12.0]
    );
    assert_rejects_mutations!(
        fields: sub,
        verify_hss_lower_safety_factor,
        [hss_safety_factor = 4.5]
    );

    let val = SingleFaultValidationObs {
        error_count: 1,
        warning_count: 0,
        messages: vec![(
            true,
            "3D Deburr chamfer width (0.000 mm) must be > 0".into(),
        )],
    };
    assert_rejects_mutations!(
        val,
        |o| verify_undercut_validation_fault(o, UndercutValidationFault::DeburrZeroWidth),
        [
            |o| o.error_count = 0,
            |o| o.messages[0].0 = false,
            |o| o.messages[0].1 = "unrelated".into(),
        ]
    );

    let dr_val = SingleFaultValidationObs {
        error_count: 1,
        warning_count: 0,
        messages: vec![(true, "Rotary angular span invalid".into())],
    };
    assert_rejects_mutations!(
        dr_val,
        |o| verify_depth_rotary_validation_fault(
            o,
            StrategyRotaryValidationFault::RotaryInvalidAngularSpan
        ),
        [
            |o| o.error_count = 0,
            |o| o.messages[0].1 = "other error".into(),
        ]
    );

    let ext = ExtendedStrategyObs {
        segment_count: 42,
        cutting_segment_count: 30,
        arc_segment_count: 12,
        rapid_crash_count: 0,
        target_gouge_count: 0,
        has_cutter_comp: true,
        total_cut_length_mm: 85.0,
        min_z_wcs: -4.0,
        max_z_wcs: 10.0,
    };
    assert_rejects_mutations!(
        ext,
        |o| verify_extended_strategy_passes(o, ExtendedStrategyMode::OpenContourLeadsWearComp),
        [
            |o| o.segment_count = 0,
            |o| o.cutting_segment_count = 0,
            |o| o.has_cutter_comp = false,
        ]
    );
    assert_rejects_mutations!(
        fields: ext,
        verify_extended_strategy_zero_crashes,
        [rapid_crash_count = 1]
    );

    let eng = CamEngineeringObs {
        passed_contract: true,
        detail: "ok".into(),
        metric_a: 1.0,
        metric_b: 2.0,
        count_a: 1,
        count_b: 1,
    };
    assert_rejects_mutations!(
        eng,
        |o| verify_cam_engineering_outcome(o, CamFeedRotaryStockMode::CornerArcFeedOptimization),
        [|o| o.passed_contract = false]
    );
}

#[test]
fn negative_specialty_tool_material_thread_fusion_caliper_verifiers() {
    let tool_err = ToolValidationAndConvertObs {
        valid: false,
        error_variant: Some("zero-flutes".into()),
        error_message: Some("zero flutes".into()),
        converted_tool: None,
        preserved_diameter_mm: 6.0,
    };
    assert_rejects_mutations!(
        tool_err,
        |o| verify_core_tool_validation_defect(o, CoreToolValidationFault::ZeroFlutes),
        [
            |o| o.valid = true,
            |o| o.error_variant = Some("empty-identity".into()),
        ]
    );

    let spec_err = ToolValidationAndConvertObs {
        valid: false,
        error_variant: Some("thread-mill-zero-pitch".into()),
        error_message: Some("pitch".into()),
        converted_tool: None,
        preserved_diameter_mm: 6.0,
    };
    assert_rejects_mutations!(
        spec_err,
        |o| verify_specialty_tool_validation_defect(
            o,
            SpecialtyToolValidationFault::ThreadMillZeroPitch
        ),
        [|o| o.valid = true, |o| o.error_variant = None,]
    );

    let conv = ToolValidationAndConvertObs {
        valid: true,
        error_variant: None,
        error_message: None,
        converted_tool: Some(Tool {
            id: ToolId("t_c".into()),
            tool_number: 1,
            length_offset_number: 1,
            diameter_offset_number: 1,
            name: "Ball".into(),
            vendor: None,
            product_id: None,
            native_unit: chip_math::DisplayUnit::Millimeter,
            spindle_direction: chip_tools::SpindleDirection::Cw,
            default_coolant: chip_tools::CoolantMode::Disabled,
            stickout_length_mm: 24.0,
            geometry: CutterGeometry::default_for_kind(CutterKind::BallEndmill, 6.0),
            presets: Vec::new(),
        }),
        preserved_diameter_mm: 6.0,
    };
    assert_rejects_mutations!(
        conv,
        |o| verify_cutter_conversion(o, CutterConversionTarget::BallEndmill),
        [
            |o| o.valid = false,
            |o| o.preserved_diameter_mm = 0.0,
            |o| o.converted_tool = None,
        ]
    );

    let mat = MaterialAndThreadObs {
        rpm: 12_000.0,
        feed_mm_min: 950.0,
        chipload_mm: 0.03,
        nominal_dia_mm: 6.35,
        pitch_mm: 1.27,
        suggestion_count: 1,
        label: "Brass".into(),
    };
    assert_rejects_mutations!(
        fields: mat,
        verify_derived_material_preset,
        [rpm = 0.0, feed_mm_min = 0.0, chipload_mm = 0.0]
    );
    assert_rejects_mutations!(
        mat,
        |o| verify_thread_catalog_result(o, ThreadStandardCase::UncQuarter20),
        [|o| o.nominal_dia_mm = 10.0, |o| o.pitch_mm = 2.0]
    );

    let fusion_ok = FusionAndCaliperObs {
        imported_ok: true,
        imported_count: 1,
        first_kind: Some(CutterKind::FlatEndmill),
        error_kind: None,
        caliper: Some(ToolProfileReport {
            tool_id: "t1".into(),
            tool_number: 1,
            tool_name: "TM".into(),
            cutter_kind: CutterKind::ThreadMill,
            cutting_diameter_mm: 10.0,
            tip_diameter_mm: None,
            upper_diameter_mm: 10.0,
            corner_radius_mm: None,
            taper_half_angle_deg: None,
            included_angle_deg: None,
            flute_length_mm: 3.0,
            neck_diameter_mm: Some(5.0),
            neck_length_mm: Some(18.0),
            shank_diameter_mm: 10.0,
            overall_length_mm: 50.0,
            stickout_length_mm: 30.0,
            effective_non_rubbing_reach_mm: 18.0,
            holder_start_z_mm: 30.0,
            holder_nut_diameter_mm: 28.0,
            holder_body_diameter_mm: 40.0,
            holder_steps: vec![HolderStepEntry {
                z_mm: 30.0,
                radius_mm: 14.0,
                diameter_mm: 28.0,
            }],
            probes: vec![
                AxialProfileProbe {
                    dz_mm: 0.0,
                    radius_mm: 5.0,
                    diameter_mm: 10.0,
                    zone: CutterProfileZone::Flute,
                },
                AxialProfileProbe {
                    dz_mm: 1.5,
                    radius_mm: 5.0,
                    diameter_mm: 10.0,
                    zone: CutterProfileZone::Flute,
                },
                AxialProfileProbe {
                    dz_mm: 6.0,
                    radius_mm: 2.5,
                    diameter_mm: 5.0,
                    zone: CutterProfileZone::Neck,
                },
                AxialProfileProbe {
                    dz_mm: 14.0,
                    radius_mm: 2.5,
                    diameter_mm: 5.0,
                    zone: CutterProfileZone::Neck,
                },
                AxialProfileProbe {
                    dz_mm: 26.0,
                    radius_mm: 5.0,
                    diameter_mm: 10.0,
                    zone: CutterProfileZone::Shank,
                },
                AxialProfileProbe {
                    dz_mm: 45.0,
                    radius_mm: 20.0,
                    diameter_mm: 40.0,
                    zone: CutterProfileZone::Holder,
                },
            ],
        }),
    };
    assert_rejects_mutations!(
        fusion_ok,
        |o| verify_fusion_import_variant(o, FusionImportVariant::BareWrappedJson),
        [
            |o| o.imported_ok = false,
            |o| o.imported_count = 0,
            |o| o.first_kind = Some(CutterKind::BallEndmill),
        ]
    );
    assert_rejects_mutations!(
        fusion_ok,
        |o| verify_specialty_caliper_zones(o, SpecialtyCaliperCutter::ThreadMill),
        [
            |o| o.caliper = None,
            |o| {
                if let Some(c) = o.caliper.as_mut() {
                    c.neck_diameter_mm = None;
                }
            },
            |o| {
                if let Some(c) = o.caliper.as_mut() {
                    let _ = c.probes.pop();
                }
            },
        ]
    );
}
