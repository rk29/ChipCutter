//! Milestone `p45-m4` Negative assertion tests proving every new or refactored `Then`
//! verifier (`H12` timeline scrub, `H13` per-strategy keep-outs, `chip-stock` GPU 2.5D/shaped
//! cutter parity, resolution tiers, 90°-indexed carryover, and `chip-cam` extended presets,
//! bull-nose cusp finishing, external thread milling, adaptive V-Carve, Machinability Advisor,
//! narrow-slot reach, and rest corner slowdown) fails deterministically on defective state.

use chip_cam::{
    ClearingSubToolpath, MachinabilityCheckKind, MachinabilityFinding, MachinabilityFix,
    MachinabilitySeverity, MotionRole, OperationKind, OperationMachinabilityReport,
    ReachAnalysisResult, ReachHighlightEdge, ReachIssueKind, ReachSeverity,
    SetupMachinabilityReport, SlotUndercutPreset, ToolpathBuilder, XyArcMove,
};
use chip_math::{DVec2, DVec3};
use chip_sim::SimResolution;
use chip_stock::StockErrorReport;
use chip_tools::ToolId;

use crate::{
    driver::{DriverSimResult, DriverTimelineScrubReport, DriverTimelineScrubSample},
    registry::StepError,
    steps::{
        cam_2d::{
            verify_external_boss_thread_mill, verify_narrow_slot_reach_blocked,
            verify_one_way_conventional_facing, verify_rest_corner_slowdown_and_plate_clearance,
            verify_standard_slot_undercut_preset_toolpath, verify_vcarve_adaptive_flat_clearing,
        },
        cam_3d::{
            verify_bull_nose_cusp_height_parallel, verify_deep_bore_three_hazards_flagged,
            verify_deep_bore_three_hazards_resolved,
        },
        keepout_reach::{
            verify_drill_skips_blocked_hole, verify_no_cuts_inside_keepout_rect,
            verify_unblocked_cuts_remain,
        },
        params::{
            CutterClass, KeepoutPreset, PocketBoundaryModifier, SimResolutionTier, StockPreset,
            TimelineScrubPoint, UndercutDeburrModifier, UndercutPresetKind, UserSimBackend,
            UserSimEngine, VCarveAndSetupRegionModifier,
        },
        setups::verify_90_degree_indexed_carryover_start,
        simulation::gpu_and_scrub::{
            verify_gpu_cpu_sim_parity, verify_gpu_shaped_cutters_parity,
            verify_resolution_tier_consistency, verify_scrub_invocations_recorded,
            verify_timeline_scrub_monotonic_and_crash,
        },
    },
    template::{StepParam, is_valid_kebab_case},
};

fn assert_param_strict_kebab<T: StepParam + std::fmt::Debug>(expected_tokens: &[&str]) {
    for &tok in expected_tokens {
        assert!(
            is_valid_kebab_case(tok),
            "{}: token '{tok}' is not strict kebab-case",
            T::TYPE_NAME
        );
        assert!(
            T::parse(tok).is_some(),
            "{}: expected valid token '{tok}' to parse",
            T::TYPE_NAME
        );
        let snake = tok.replace('-', "_");
        if snake != tok {
            assert!(
                T::parse(&snake).is_none(),
                "{}: snake_case '{snake}' must be rejected",
                T::TYPE_NAME
            );
        }
    }
    assert!(T::parse("").is_none());
    assert!(T::parse("unknown-p45-m4-token").is_none());
}

fn synthetic_sim(
    init_vol: f64,
    start_vol: f64,
    rem_vol: f64,
    rmv_vol: f64,
    backend_is_gpu: bool,
    critical_errors: usize,
) -> DriverSimResult {
    DriverSimResult {
        carried_over_from_setup: None,
        stock_kind: "tri_dexel".to_string(),
        initial_stock_volume_mm3: init_vol,
        starting_stock_volume_mm3: start_vol,
        remaining_stock_volume_mm3: rem_vol,
        removed_volume_mm3: rmv_vol,
        total_time_sec: 12.0,
        critical_error_count: critical_errors,
        warning_count: 0,
        diagnostics: Vec::new(),
        error_report: Some(StockErrorReport {
            tolerance_mm: 0.05,
            target_volume_mm3: 10_000.0,
            excess_volume_mm3: 100.0,
            gouge_volume_mm3: 0.0,
            total_error_volume_mm3: 100.0,
            error_volume_pct_of_target: 1.0,
            material_removal_efficiency_pct: 95.0,
            sample_count: 1000,
            rms_error_mm: 0.05,
            excess_rms_mm: 0.05,
            gouge_rms_mm: 0.0,
            mean_abs_error_mm: 0.03,
            mean_signed_error_mm: 0.03,
            p95_abs_error_mm: 0.10,
            p99_abs_error_mm: 0.18,
            max_excess_mm: 0.25,
            max_excess_location_wcs: None,
            max_gouge_mm: 0.01,
            max_gouge_location_wcs: None,
            in_tolerance_surface_pct: 95.0,
            per_operation: Vec::new(),
            holding_stub_volume_mm3: None,
            part_excess_volume_mm3: None,
        }),
        surface_finish_report: None,
        smooth_preview: None,
        ray_probes: Vec::new(),
        tab_verification: None,
        rotary_zone_metrics: None,
        full_result: None,
        backend_is_gpu,
        exported_stock_stl_bytes: None,
    }
}

// ── 1. StepParam Hygiene & Retired OpPassModifier Macro Guard ────────────────────────────────────

#[test]
fn p45_m4_step_params_strict_kebab_and_retired_multi_op_keepout() {
    assert_param_strict_kebab::<UserSimEngine>(&["top-down-25d", "volumetric-3d", "rotary-4-axis"]);
    assert_param_strict_kebab::<UserSimBackend>(&["auto", "cpu", "gpu"]);
    assert_param_strict_kebab::<SimResolutionTier>(&["fast", "standard", "fine"]);
    assert_param_strict_kebab::<StockPreset>(&["indexed-90-carryover-box"]);
    assert_param_strict_kebab::<CutterClass>(&["bull-nose"]);
    assert_param_strict_kebab::<KeepoutPreset>(&["sketched-partial-avoidance"]);
    assert_param_strict_kebab::<UndercutPresetKind>(&[
        "standard-metric-t-slot",
        "standard-metric-keyway",
    ]);

    // H13 regression guard: `multi-op-sketched-keepouts` is permanently retired across all
    // domain pass-modifier enums.
    assert!(
        PocketBoundaryModifier::parse("multi-op-sketched-keepouts").is_none()
            && VCarveAndSetupRegionModifier::parse("multi-op-sketched-keepouts").is_none()
            && UndercutDeburrModifier::parse("multi-op-sketched-keepouts").is_none(),
        "multi-op-sketched-keepouts must remain retired"
    );
}

// ── 2. H12 Timeline Scrub, GPU Stock Parity, Resolution Tiers, & 90° Carryover ───────────────────

#[test]
fn negative_h12_scrub_rejects_uninvoked_noop_points_and_non_monotonic_volume() {
    let requested = vec![
        TimelineScrubPoint::Midpoint,
        TimelineScrubPoint::End,
        TimelineScrubPoint::CrashTimestamp,
    ];
    // H12 regression: only CrashTimestamp executed while Midpoint/End were no-ops.
    let noop_invocations = vec![(TimelineScrubPoint::CrashTimestamp, 5.0, 9_500.0)];
    assert!(matches!(
        verify_scrub_invocations_recorded(&requested, &noop_invocations),
        Err(StepError::Assertion(_))
    ));

    // Non-monotonic timeline: end volume > midpoint volume.
    let bad_report = DriverTimelineScrubReport {
        total_time_sec: 10.0,
        initial_volume_mm3: 10_000.0,
        final_volume_mm3: 9_000.0,
        samples: vec![
            DriverTimelineScrubSample {
                label: "midpoint".to_string(),
                time_sec: 5.0,
                remaining_volume_mm3: 9_200.0,
                global_seg_idx: 10,
                op_id: "op1".to_string(),
                tip_pos_wcs: DVec3::ZERO,
            },
            DriverTimelineScrubSample {
                label: "end".to_string(),
                time_sec: 10.0,
                remaining_volume_mm3: 9_800.0,
                global_seg_idx: 20,
                op_id: "op2".to_string(),
                tip_pos_wcs: DVec3::ZERO,
            },
        ],
        crash_diagnostic: None,
        crash_sample: None,
    };
    assert!(matches!(
        verify_timeline_scrub_monotonic_and_crash(&bad_report),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn negative_gpu_heightfield_and_shaped_cutters_reject_divergence_and_missing_ops() {
    let cpu = synthetic_sim(20_000.0, 20_000.0, 15_000.0, 5_000.0, false, 0);
    // 1. GPU volume divergence beyond tolerance on gpu-heightfield-25d
    let gpu_divergent = synthetic_sim(20_000.0, 20_000.0, 11_000.0, 9_000.0, true, 0);
    assert!(matches!(
        verify_gpu_cpu_sim_parity(&cpu, &gpu_divergent, "gpu-top-down-25d"),
        Err(StepError::Assertion(_))
    ));
    // 2. GPU fallback to CPU (`backend_is_gpu = false`)
    let gpu_fallback = synthetic_sim(20_000.0, 20_000.0, 15_000.0, 5_000.0, false, 0);
    assert!(matches!(
        verify_gpu_cpu_sim_parity(&cpu, &gpu_fallback, "gpu-top-down-25d"),
        Err(StepError::Assertion(_))
    ));
    // 3. Shaped cutters: fewer than 6 operations generated
    let gpu_ok = synthetic_sim(20_000.0, 20_000.0, 15_000.0, 5_000.0, true, 0);
    assert!(matches!(
        verify_gpu_shaped_cutters_parity(&cpu, &gpu_ok, 4),
        Err(StepError::Assertion(_))
    ));
    // 4. Shaped cutters: RMS metrology divergence
    let mut gpu_bad_rms = synthetic_sim(20_000.0, 20_000.0, 15_000.0, 5_000.0, true, 0);
    if let Some(ref mut rep) = gpu_bad_rms.error_report {
        rep.rms_error_mm = 1.25;
    }
    assert!(matches!(
        verify_gpu_shaped_cutters_parity(&cpu, &gpu_bad_rms, 6),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn negative_resolution_tiers_and_90_deg_carryover_reject_defective_states() {
    let s_std = synthetic_sim(20_000.0, 20_000.0, 16_000.0, 4_000.0, false, 0);
    let s_fine = synthetic_sim(20_000.0, 20_000.0, 16_010.0, 3_990.0, false, 0);
    let s_ultra_bad = synthetic_sim(20_000.0, 20_000.0, 12_000.0, 8_000.0, false, 0);
    assert!(matches!(
        verify_resolution_tier_consistency(&[
            (SimResolution::Standard, s_std.clone_summary()),
            (SimResolution::Fine, s_fine.clone_summary()),
            (SimResolution::Ultra, s_ultra_bad),
        ]),
        Err(StepError::Assertion(_))
    ));
    // Missing Ultra tier
    assert!(matches!(
        verify_resolution_tier_consistency(&[
            (SimResolution::Standard, s_std),
            (SimResolution::Fine, s_fine),
        ]),
        Err(StepError::Assertion(_))
    ));

    // 90-degree carryover: reject parallel (unrotated 0°) Z-axes and reject uncut raw stock
    let sim1 = synthetic_sim(20_000.0, 20_000.0, 18_000.0, 2_000.0, false, 0);
    let mut sim2_unrotated = synthetic_sim(20_000.0, 18_000.0, 16_000.0, 4_000.0, false, 0);
    sim2_unrotated.carried_over_from_setup = Some("Setup 1".to_string());
    assert!(matches!(
        verify_90_degree_indexed_carryover_start(
            &sim1,
            &sim2_unrotated,
            "Setup 1",
            DVec3::Z,
            DVec3::Z
        ),
        Err(StepError::Assertion(_))
    ));
    let mut sim2_raw = synthetic_sim(20_000.0, 20_000.0, 18_000.0, 2_000.0, false, 0);
    sim2_raw.carried_over_from_setup = Some("Setup 1".to_string());
    assert!(matches!(
        verify_90_degree_indexed_carryover_start(&sim1, &sim2_raw, "Setup 1", DVec3::Z, DVec3::Y),
        Err(StepError::Assertion(_))
    ));
}

// ── 3. H13 Per-Strategy Keep-Outs ────────────────────────────────────────────────────────────────

#[test]
fn negative_h13_per_strategy_keepout_verifiers_reject_defective_toolpaths() {
    // Intruding cutting move
    let mut b_intrude = ToolpathBuilder::new("op_intrude");
    b_intrude.rapid_to(DVec3::new(-10.0, 0.0, 5.0));
    b_intrude.linear_to(DVec3::new(-10.0, 0.0, -2.0), 300.0, MotionRole::Plunge);
    b_intrude.linear_to(DVec3::new(10.0, 0.0, -2.0), 800.0, MotionRole::Cut);
    let tp_intrude = b_intrude.finish();
    assert!(matches!(
        verify_no_cuts_inside_keepout_rect("Contour2D", &tp_intrude, [-2.0, -2.0, 2.0, 2.0], 1.0),
        Err(StepError::Assertion(_))
    ));

    // Drilling without skip warning
    let mut tp_drill_no_warn = ToolpathBuilder::new("op_drill").finish();
    tp_drill_no_warn.stats.pass_count = 3;
    assert!(matches!(
        verify_drill_skips_blocked_hole(&tp_drill_no_warn, 4),
        Err(StepError::Assertion(_))
    ));

    // Empty unblocked toolpath
    let tp_empty = ToolpathBuilder::new("op_empty").finish();
    assert!(matches!(
        verify_unblocked_cuts_remain("Waterline3D", &tp_empty, 1),
        Err(StepError::Assertion(_))
    ));
}

// ── 4. Extended CAM Strategies, Bull-Nose Cusp, Advisor, Reach, & Rest FeedOpt ───────────────────

#[test]
fn negative_one_way_facing_rejects_bidirectional_passes() {
    let mut b = ToolpathBuilder::new("op_face_zigzag");
    b.rapid_to(DVec3::new(-20.0, -10.0, 5.0));
    b.linear_to(DVec3::new(-20.0, -10.0, -2.0), 300.0, MotionRole::Plunge);
    b.linear_to(DVec3::new(20.0, -10.0, -2.0), 1000.0, MotionRole::Cut);
    b.linear_to(DVec3::new(20.0, -4.0, -2.0), 1000.0, MotionRole::Cut);
    b.linear_to(DVec3::new(-20.0, -4.0, -2.0), 1000.0, MotionRole::Cut);
    let tp = b.finish();
    assert!(matches!(
        verify_one_way_conventional_facing(&tp),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn negative_standard_slot_undercut_rejects_mismatched_width_and_depth() {
    let mut b = ToolpathBuilder::new("op_bad_tslot");
    b.rapid_to(DVec3::new(-10.0, 16.0, 5.0));
    b.linear_to(DVec3::new(-10.0, 16.0, -3.0), 300.0, MotionRole::Plunge);
    b.linear_to(DVec3::new(50.0, 16.0, -3.0), 600.0, MotionRole::Cut);
    let tp = b.finish();
    // M8 T-slot expects width 14.5 mm and floor Z -6.0 mm, not width 10.0 mm / Z -3.0 mm
    assert!(matches!(
        verify_standard_slot_undercut_preset_toolpath(
            "T-Slot",
            &tp,
            SlotUndercutPreset::TSlotM8,
            10.0
        ),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn negative_bull_nose_cusp_parallel_rejects_coarse_fixed_stepover() {
    let mut b = ToolpathBuilder::new("op_coarse_par");
    for i in 0..6 {
        let y = -10.0 + (i as f64) * 4.2; // 4.2 mm fixed stepover vs ~0.5 mm cusp stepover
        b.rapid_to(DVec3::new(-15.0, y, 5.0));
        b.linear_to(DVec3::new(-15.0, y, -1.0), 300.0, MotionRole::Plunge);
        b.linear_to(DVec3::new(15.0, y, -1.0), 1000.0, MotionRole::Cut);
    }
    let tp = b.finish();
    assert!(matches!(
        verify_bull_nose_cusp_height_parallel(&tp, 6.0, 1.5, 0.03, 4.2),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn negative_external_boss_thread_and_vcarve_adaptive_reject_defective_toolpaths() {
    // External boss M6x1.0 with Ø3.0 mm cutter: internal orbit radius (~1.5 mm) must fail!
    let mut b_tm = ToolpathBuilder::new("op_bad_ext_tm");
    b_tm.rapid_to(DVec3::new(1.5, 0.0, 5.0));
    b_tm.linear_to(DVec3::new(1.5, 0.0, -3.0), 200.0, MotionRole::Plunge);
    b_tm.arc_xy_to(XyArcMove {
        end_wcs: DVec3::new(-1.5, 0.0, -2.5),
        center_xy: DVec2::ZERO,
        radius_mm: 1.5,
        ccw: true,
        turns: 1,
        feed_mm_min: 500.0,
        role: MotionRole::Cut,
    });
    let tp_tm = b_tm.finish();
    assert!(matches!(
        verify_external_boss_thread_mill(&tp_tm, 6.0, 1.0, 3.0),
        Err(StepError::Assertion(_))
    ));

    // V-Carve missing Stage 1 clearing sub-toolpath must fail
    let mut b_vc = ToolpathBuilder::new("op_vc_no_clear");
    b_vc.linear_to(DVec3::new(10.0, 0.0, -1.0), 500.0, MotionRole::Cut);
    b_vc.linear_to(DVec3::new(20.0, 0.0, -1.0), 500.0, MotionRole::Cut);
    let mut tp_vc = b_vc.finish();
    assert!(matches!(
        verify_vcarve_adaptive_flat_clearing(&tp_vc),
        Err(StepError::Assertion(_))
    ));
    // Stage 1 with 0 cutting segments must also fail
    tp_vc.clearing_stage = Some(Box::new(ClearingSubToolpath {
        tool_id: ToolId("flat_2".to_string()),
        toolpath: ToolpathBuilder::new("empty_s1").finish(),
    }));
    assert!(matches!(
        verify_vcarve_adaptive_flat_clearing(&tp_vc),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn negative_deep_bore_advisor_reach_and_rest_feed_opt_reject_defective_states() {
    // 1. Advisor missing one of the 3 required hazards
    let partial_setup_rep = SetupMachinabilityReport {
        setup_id: "s1".to_string(),
        setup_name: "Setup 1".to_string(),
        severity: MachinabilitySeverity::Critical,
        critical_count: 1,
        warning_count: 0,
        info_count: 0,
        operations: vec![OperationMachinabilityReport {
            setup_id: "s1".to_string(),
            setup_name: "Setup 1".to_string(),
            op_id: "op1".to_string(),
            op_name: "Helical Bore".to_string(),
            op_kind: OperationKind::DrillBore,
            tool_id: Some("flat_5".to_string()),
            tool_name: Some("5mm Flat".to_string()),
            suppressed: false,
            severity: MachinabilitySeverity::Critical,
            axial_depth_mm: 22.0,
            radial_engagement_mm: 2.0,
            total_cut_depth_mm: 22.0,
            metrics: None,
            findings: vec![MachinabilityFinding {
                severity: MachinabilitySeverity::Critical,
                kind: MachinabilityCheckKind::HelicalInnerArcOverload,
                title: "Inner arc".to_string(),
                detail: "test".to_string(),
                suggested_fix: Some(MachinabilityFix::EnableHelicalInnerArcComp),
            }],
        }],
    };
    assert!(matches!(
        verify_deep_bore_three_hazards_flagged(&partial_setup_rep),
        Err(StepError::Assertion(_))
    ));
    // Unresolved hazard remaining after fix must fail
    assert!(matches!(
        verify_deep_bore_three_hazards_resolved(&partial_setup_rep),
        Err(StepError::Assertion(_))
    ));

    // 2. Reach analysis missing NarrowSlotBlocked
    let mut reach_empty = ReachAnalysisResult::default();
    assert!(matches!(
        verify_narrow_slot_reach_blocked(&reach_empty),
        Err(StepError::Assertion(_))
    ));
    reach_empty.narrow_slot_count = 1;
    reach_empty.crimson_count = 1;
    reach_empty.highlight_edges.push(ReachHighlightEdge {
        edge_id: None,
        kind: ReachIssueKind::TightCorner,
        severity: ReachSeverity::Warning,
        segments_world: Vec::new(),
        measured_value_mm: 1.5,
        limit_value_mm: 5.0,
        detail: "corner only".to_string(),
    });
    assert!(matches!(
        verify_narrow_slot_reach_blocked(&reach_empty),
        Err(StepError::Assertion(_))
    ));

    // 3. Rest finishing without corner feed slowdown (constant 800 mm/min)
    let mut b_const = ToolpathBuilder::new("op_const_feed");
    b_const.rapid_to(DVec3::new(0.0, 0.0, 5.0));
    b_const.linear_to(DVec3::new(0.0, 0.0, -3.0), 300.0, MotionRole::Plunge);
    b_const.linear_to(DVec3::new(10.0, 0.0, -3.0), 800.0, MotionRole::Cut);
    b_const.linear_to(DVec3::new(10.0, 10.0, -3.0), 800.0, MotionRole::Cut);
    let tp_const = b_const.finish();
    assert!(matches!(
        verify_rest_corner_slowdown_and_plate_clearance(&tp_const, -15.0),
        Err(StepError::Assertion(_))
    ));

    // 4. Rest finishing encroaching on fixture plate Z
    let mut b_low = ToolpathBuilder::new("op_low_z");
    b_low.rapid_to(DVec3::new(0.0, 0.0, 5.0));
    b_low.linear_to(DVec3::new(0.0, 0.0, -16.0), 300.0, MotionRole::Plunge);
    b_low.linear_to(DVec3::new(10.0, 0.0, -16.0), 800.0, MotionRole::Cut);
    b_low.linear_to(DVec3::new(10.0, 10.0, -16.0), 400.0, MotionRole::Cut);
    let tp_low = b_low.finish();
    assert!(matches!(
        verify_rest_corner_slowdown_and_plate_clearance(&tp_low, -15.0),
        Err(StepError::Assertion(_))
    ));
}
