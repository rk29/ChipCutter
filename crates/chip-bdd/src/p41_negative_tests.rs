//! Rule 4 negative assertion unit tests for Phase 41 Milestones `p41-m2`, `p41-m3`, and `p41-m4`:
//! proves every new `Pocket2D`, `2D Adaptive`, indexed `3+1` rotary open-pocket, `Adaptive3D`,
//! `Waterline3D`, and Operation Inspector parity `verify_*` assertion fails deterministically
//! with `StepError::Assertion` when the corresponding defect is injected.

use chip_cam::{
    MotionRole, ResolvedRotaryConfig, RotaryAxisKind, RotaryDirection, RotaryDriveMode,
    RotaryUnwindMode, ToolpathBuilder, XyArcMove,
};
use chip_gui::panels::operation_inspector::{
    linking_tab::LinkingTabVisibility, passes_tab::DepthStockCardVisibility,
};
use chip_math::{DVec2, DVec3};

use crate::{
    driver::{DriverRayProbeResult, DriverRaySpan},
    registry::StepError,
    steps::{
        cam_2d::{
            WallFinishExpectation, verify_adaptive_options_trio, verify_direct_plunge_entry,
            verify_even_stepdown_minimum_retract, verify_invalid_pocket_ops_errors,
            verify_linear_ramp_entry, verify_open_channel_free_air_and_breakout,
            verify_pre_drilled_pilot_entry, verify_rough_only_pocket_omits_finish,
            verify_u_channel_simulated_stock_probes, verify_uneven_stepdown_full_clearance,
            verify_wall_finish_leads_overlap_and_allowance, verify_zigzag_angle_and_perimeter,
        },
        cam_3d::{
            verify_adaptive3d_analytical_previous_tool_rest, verify_adaptive3d_empty_cad_error,
            verify_adaptive3d_enclosed_cavity_helical_and_full_clearance,
            verify_adaptive3d_fine_stepup_and_flat_detection, verify_adaptive3d_preceding_op_rest,
            verify_waterline_adaptive_cusp_and_flats, verify_waterline_boundary_stock_and_ramp,
            verify_waterline_even_vs_uneven_stepdowns, verify_waterline_excluded_slope_error,
            verify_waterline_ordering_and_cut_direction, verify_waterline_steep_walls_only,
        },
        cam_rotary::{
            verify_indexed_open_pocket_cross_and_axial_bounds,
            verify_rotary_chuck_and_tailstock_guards, verify_rotary_holding_stub_probes,
        },
        gui::{
            PocketLinkingInspectCapture, WaterlinePassesInspectCapture,
            verify_pocket_linking_inspector_parity, verify_waterline_passes_inspector_parity,
        },
    },
};

fn z_probe(x: f64, y: f64, z_bottom: f64, z_top: f64) -> DriverRayProbeResult {
    DriverRayProbeResult {
        origin_wcs: [x, y, z_bottom - 5.0],
        dir_wcs: [0.0, 0.0, 1.0],
        hit: true,
        span_count: 1,
        spans: vec![DriverRaySpan {
            t_enter: 5.0,
            t_exit: 5.0 + (z_top - z_bottom),
            length_mm: z_top - z_bottom,
            entry_wcs: [x, y, z_bottom],
            exit_wcs: [x, y, z_top],
        }],
    }
}

#[test]
fn negative_open_channel_rejects_inside_stock_plunge_and_short_breakout() {
    // Defect 1: first plunge inside raw stock XY bounds
    let mut b_in = ToolpathBuilder::new("bad_plunge");
    b_in.rapid_to(DVec3::new(0.0, 0.0, 5.0));
    b_in.linear_to(DVec3::new(0.0, 0.0, -6.0), 300.0, MotionRole::Plunge);
    b_in.linear_to(DVec3::new(0.0, 30.0, -6.0), 800.0, MotionRole::Cut);
    b_in.linear_to(DVec3::new(0.0, -30.0, -6.0), 800.0, MotionRole::Cut);
    assert!(matches!(
        verify_open_channel_free_air_and_breakout(&b_in.finish(), 30.0, 24.0, 20.0, 3.0, "inside"),
        Err(StepError::Assertion(_))
    ));

    // Defect 2: enters from free air on -Y, but stops short on +Y without breaking past stock_hy + tool_r
    let mut b_short = ToolpathBuilder::new("bad_breakout");
    b_short.rapid_to(DVec3::new(0.0, -29.0, 5.0));
    b_short.linear_to(DVec3::new(0.0, -29.0, -6.0), 300.0, MotionRole::Plunge);
    b_short.linear_to(DVec3::new(0.0, 22.0, -6.0), 800.0, MotionRole::Cut);
    assert!(matches!(
        verify_open_channel_free_air_and_breakout(
            &b_short.finish(),
            30.0,
            24.0,
            20.0,
            3.0,
            "short"
        ),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn negative_u_channel_stock_probes_reject_leftover_rim_wall() {
    let mut probes: Vec<DriverRayProbeResult> = (0..9)
        .map(|i| z_probe(0.0, i as f64, -12.0, -6.0))
        .collect();
    // Inject a leftover rim wall at probe #0 (standing uncut at Z = 0.0 instead of floor Z = -6.0)
    probes[0] = z_probe(0.0, -22.0, -12.0, 0.0);
    probes.push(z_probe(-24.0, 0.0, -12.0, 0.0));
    probes.push(z_probe(24.0, 0.0, -12.0, 0.0));
    assert!(matches!(
        verify_u_channel_simulated_stock_probes(&probes, -6.0),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn negative_zigzag_rejects_wrong_pass_angle_and_missing_perimeter() {
    // Defect: horizontal 0-degree passes checked against 45-degree expectation
    let mut b = ToolpathBuilder::new("bad_zz_angle");
    b.rapid_to(DVec3::new(-10.0, -5.0, 5.0));
    b.linear_to(DVec3::new(-10.0, -5.0, -4.0), 300.0, MotionRole::Plunge);
    b.linear_to(DVec3::new(10.0, -5.0, -4.0), 800.0, MotionRole::Cut);
    b.linear_to(DVec3::new(10.0, 0.0, -4.0), 800.0, MotionRole::Cut);
    b.linear_to(DVec3::new(-10.0, 0.0, -4.0), 800.0, MotionRole::Cut);
    b.linear_to(DVec3::new(-10.0, 5.0, -4.0), 800.0, MotionRole::Cut);
    b.linear_to(DVec3::new(10.0, 5.0, -4.0), 800.0, MotionRole::Cut);
    assert!(matches!(
        verify_zigzag_angle_and_perimeter(&b.finish(), 36.0, 26.0, 3.0, 45.0, "wrong_angle"),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn negative_wall_finish_rejects_missing_leads_or_missing_overlap() {
    let mut b = ToolpathBuilder::new("bad_finish");
    b.rapid_to(DVec3::new(-10.0, -8.0, 5.0));
    b.linear_to(DVec3::new(-10.0, -8.0, -4.5), 300.0, MotionRole::Plunge);
    b.linear_to(DVec3::new(10.0, -8.0, -4.5), 800.0, MotionRole::Cut);
    // Finish pass with ZERO LeadIn / LeadOut and zero seam overlap
    b.linear_to(DVec3::new(15.5, -11.5, -4.5), 800.0, MotionRole::FinishCut);
    b.linear_to(DVec3::new(15.5, 11.5, -4.5), 800.0, MotionRole::FinishCut);
    b.linear_to(DVec3::new(-15.5, 11.5, -4.5), 800.0, MotionRole::FinishCut);
    b.linear_to(DVec3::new(-15.5, -11.5, -4.5), 800.0, MotionRole::FinishCut);
    let exp = WallFinishExpectation {
        pocket_w_mm: 38.0,
        pocket_h_mm: 30.0,
        pocket_depth_mm: 5.0,
        tool_r_mm: 3.0,
        radial_stl_mm: 0.5,
        axial_stl_mm: 0.5,
        finish_stepover_mm: 0.4,
        seam_overlap_mm: 1.5,
    };
    assert!(matches!(
        verify_wall_finish_leads_overlap_and_allowance(&b.finish(), exp),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn negative_rough_only_rejects_unexpected_finish_pass() {
    let mut b = ToolpathBuilder::new("bad_rough_only");
    b.rapid_to(DVec3::new(0.0, 0.0, 5.0));
    b.linear_to(DVec3::new(0.0, 0.0, -4.0), 300.0, MotionRole::Plunge);
    b.linear_to(DVec3::new(5.0, 0.0, -4.0), 800.0, MotionRole::Cut);
    b.linear_to(DVec3::new(10.0, 0.0, -4.0), 800.0, MotionRole::FinishCut);
    assert!(matches!(
        verify_rough_only_pocket_omits_finish(&b.finish(), 36.0, 28.0, 3.0),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn negative_cavity_entry_modes_reject_mismatched_entries() {
    // 1. LinearRamp verifier rejects helical arc ramp
    let mut b_arc = ToolpathBuilder::new("bad_linear");
    b_arc.rapid_to(DVec3::new(2.0, 0.0, 1.0));
    b_arc.arc_xy_to(XyArcMove {
        end_wcs: DVec3::new(-2.0, 0.0, -2.0),
        center_xy: DVec2::ZERO,
        radius_mm: 2.0,
        ccw: true,
        turns: 0,
        feed_mm_min: 300.0,
        role: MotionRole::Ramp,
    });
    assert!(matches!(
        verify_linear_ramp_entry(&b_arc.finish(), false, "arc_as_linear"),
        Err(StepError::Assertion(_))
    ));

    // 2. DirectPlunge verifier rejects sloped linear ramp
    let mut b_ramp = ToolpathBuilder::new("bad_plunge");
    b_ramp.rapid_to(DVec3::new(0.0, 0.0, 1.0));
    b_ramp.linear_to(DVec3::new(10.0, 0.0, -4.0), 300.0, MotionRole::Ramp);
    assert!(matches!(
        verify_direct_plunge_entry(&b_ramp.finish(), -4.0),
        Err(StepError::Assertion(_))
    ));

    // 3. PreDrilled verifier rejects plunge at wrong XY coordinate
    let mut b_pre = ToolpathBuilder::new("bad_pre");
    b_pre.rapid_to(DVec3::new(0.0, 0.0, 1.0));
    b_pre.linear_to(DVec3::new(0.0, 0.0, -4.0), 300.0, MotionRole::Plunge);
    b_pre.linear_to(DVec3::new(5.0, 0.0, -4.0), 600.0, MotionRole::LeadIn);
    assert!(matches!(
        verify_pre_drilled_pilot_entry(&b_pre.finish(), DVec2::new(4.0, -3.0), -4.0),
        Err(StepError::Assertion(_))
    ));

    // 4. Narrow-slot fallback verifier rejects missing diagnostic warning
    let mut b_nowarn = ToolpathBuilder::new("bad_nowarn");
    b_nowarn.rapid_to(DVec3::new(0.0, 0.0, 0.5));
    b_nowarn.linear_to(DVec3::new(10.0, 0.0, -4.0), 300.0, MotionRole::Ramp);
    assert!(matches!(
        verify_linear_ramp_entry(&b_nowarn.finish(), true, "missing_warn"),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn negative_stepdown_and_retract_policies_reject_swapped_behavior() {
    // Uneven stepdowns + clearance retract passed to even-min-retract verifier -> must fail!
    let mut b_uneven = ToolpathBuilder::new("uneven");
    for &z in &[-3.5, -7.0, -8.5] {
        b_uneven.rapid_to(DVec3::new(-18.0, 0.0, 14.0));
        b_uneven.linear_to(DVec3::new(-18.0, 0.0, z), 300.0, MotionRole::Plunge);
        b_uneven.linear_to(DVec3::new(-14.0, 0.0, z), 800.0, MotionRole::Cut);
        b_uneven.rapid_to(DVec3::new(-14.0, 0.0, 14.0));
        b_uneven.rapid_to(DVec3::new(18.0, 0.0, 14.0));
        b_uneven.linear_to(DVec3::new(18.0, 0.0, z), 300.0, MotionRole::Plunge);
        b_uneven.linear_to(DVec3::new(14.0, 0.0, z), 800.0, MotionRole::Cut);
    }
    let tp_uneven = b_uneven.finish();
    assert!(matches!(
        verify_even_stepdown_minimum_retract(&tp_uneven, 8.5, 3, 5.0, 14.0),
        Err(StepError::Assertion(_))
    ));

    // Even stepdowns + minimum retract passed to uneven-full-clearance verifier -> must fail!
    let mut b_even = ToolpathBuilder::new("even");
    for &z in &[-2.833, -5.667, -8.5] {
        b_even.rapid_to(DVec3::new(-18.0, 0.0, 5.0));
        b_even.linear_to(DVec3::new(-18.0, 0.0, z), 300.0, MotionRole::Plunge);
        b_even.linear_to(DVec3::new(-14.0, 0.0, z), 800.0, MotionRole::Cut);
        b_even.rapid_to(DVec3::new(-14.0, 0.0, 5.0));
        b_even.rapid_to(DVec3::new(18.0, 0.0, 5.0));
        b_even.linear_to(DVec3::new(18.0, 0.0, z), 300.0, MotionRole::Plunge);
        b_even.linear_to(DVec3::new(14.0, 0.0, z), 800.0, MotionRole::Cut);
    }
    let tp_even = b_even.finish();
    assert!(matches!(
        verify_uneven_stepdown_full_clearance(&tp_even, 3.5, 1.5, 3, 5.0, 14.0),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn negative_adaptive_options_reject_unboosted_feed_and_missing_micro_lift() {
    let make_loop = |ccw: bool, feed: f64| {
        let mut b = ToolpathBuilder::new("loop");
        let pts = if ccw {
            [
                DVec3::new(6.0, -6.0, -4.0),
                DVec3::new(6.0, 6.0, -4.0),
                DVec3::new(-6.0, 6.0, -4.0),
                DVec3::new(-6.0, -6.0, -4.0),
            ]
        } else {
            [
                DVec3::new(6.0, -6.0, -4.0),
                DVec3::new(-6.0, -6.0, -4.0),
                DVec3::new(-6.0, 6.0, -4.0),
                DVec3::new(6.0, 6.0, -4.0),
            ]
        };
        b.rapid_to(DVec3::new(pts[0].x, pts[0].y, 5.0));
        b.linear_to(pts[0], 300.0, MotionRole::Plunge);
        for &p in &pts[1..] {
            b.linear_to(p, feed, MotionRole::Cut);
        }
        b.linear_to(pts[0], feed, MotionRole::Cut);
        b.finish()
    };

    // Defect: Climb op has unboosted nominal feed (600 instead of >690) and BothWays lacks CW cuts & micro-lift
    let tp_climb_unboosted = make_loop(true, 600.0);
    let tp_conv = make_loop(false, 600.0);
    let tp_both_bad = make_loop(true, 600.0);
    assert!(matches!(
        verify_adaptive_options_trio(
            &tp_climb_unboosted,
            &tp_conv,
            &tp_both_bad,
            600.0,
            -4.0,
            0.5,
            5.0,
        ),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn negative_invalid_pocket_ops_errors_rejects_single_error() {
    let only_one = vec![(
        "op_1".to_string(),
        "EmptySelection: no geometry".to_string(),
    )];
    assert!(matches!(
        verify_invalid_pocket_ops_errors(&only_one),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn negative_rotary_open_pocket_rejects_stub_intrusion_and_guard_breach() {
    // Defect 1: cutting passes spill axially into the ±X holding stubs (x = ±40 > part_half_x 24 + overhang 1)
    let mut b_spill = ToolpathBuilder::new("bad_stub_spill");
    b_spill.rapid_to(DVec3::new(-40.0, -20.0, 25.0));
    b_spill.linear_to(DVec3::new(-40.0, -20.0, 12.0), 300.0, MotionRole::Plunge);
    b_spill.linear_to(DVec3::new(40.0, 20.0, 12.0), 800.0, MotionRole::Cut);
    let tp_spill = b_spill.finish();
    assert!(matches!(
        verify_indexed_open_pocket_cross_and_axial_bounds(&tp_spill, 24.0, 16.0, 3.0, 1.0),
        Err(StepError::Assertion(_))
    ));

    // Defect 2: cutting pass breaches the +X tailstock guard (tailstock_tip_u = 44 -> guard = 40.5)
    let rot = ResolvedRotaryConfig {
        mode: RotaryDriveMode::Indexed3Plus1,
        axis: RotaryAxisKind::XAxis,
        direction: RotaryDirection::RightHandCcw,
        axis_letter: 'A',
        center_wcs: DVec3::ZERO,
        stock_u_min: -44.0,
        stock_u_max: 44.0,
        stock_outer_radius_mm: 23.0,
        clearance_radius_mm: 35.0,
        chuck_end_positive: false,
        chuck_u_min: -64.0,
        chuck_u_max: -36.0,
        chuck_radius_mm: 25.0,
        tailstock_tip_u_mm: Some(44.0),
        unwind_mode: RotaryUnwindMode::WrapShortestPath,
    };
    let mut b_guard = ToolpathBuilder::new("bad_guard");
    b_guard.rapid_to(DVec3::new(0.0, 0.0, 25.0));
    b_guard.linear_to(DVec3::new(0.0, 0.0, 12.0), 300.0, MotionRole::Plunge);
    b_guard.linear_to(DVec3::new(42.5, 0.0, 12.0), 800.0, MotionRole::Cut);
    assert!(matches!(
        verify_rotary_chuck_and_tailstock_guards(&b_guard.finish(), &rot, 6.0),
        Err(StepError::Assertion(_))
    ));

    // Defect 3: simulated stock probes show -X holding stub was milled down to flat height
    let bad_probes = vec![
        z_probe(-36.0, 0.0, -16.0, 12.0), // -X stub cut down from 16.0 to 12.0!
        z_probe(36.0, 0.0, -16.0, 16.0),
        z_probe(0.0, 0.0, -16.0, 12.0),
        z_probe(0.0, -15.0, -16.0, 12.0),
        z_probe(0.0, 15.0, -16.0, 12.0),
    ];
    assert!(matches!(
        verify_rotary_holding_stub_probes(&bad_probes, 16.0, 12.0),
        Err(StepError::Assertion(_))
    ));
}

// ── Phase 41 Milestone p41-m3: Adaptive3D Negative Assertion Unit Tests ──────────────────────────

#[test]
fn negative_adaptive3d_fine_stepup_and_flat_detection_rejects_missing_levels_and_missed_flat() {
    let make_levels_tp = |zs: &[f64]| {
        let mut b = ToolpathBuilder::new("a3d_levels");
        for &z in zs {
            b.rapid_to(DVec3::new(0.0, 0.0, 5.0));
            b.linear_to(DVec3::new(0.0, 0.0, z), 300.0, MotionRole::Plunge);
            b.linear_to(DVec3::new(15.0, 0.0, z), 800.0, MotionRole::Cut);
        }
        b.finish()
    };

    let tp_coarse = make_levels_tp(&[-5.6, -11.2]);

    // Defect 1: fine op has fine terraces, but MISSES expected flat plateau Z=-7.3 mm
    let tp_missed_flat = make_levels_tp(&[-2.0, -4.0, -5.6, -6.5, -8.5, -11.2]);
    assert!(matches!(
        verify_adaptive3d_fine_stepup_and_flat_detection(
            &tp_coarse,
            &tp_missed_flat,
            -7.3,
            0.0,
            -11.2,
        ),
        Err(StepError::Assertion(_))
    ));

    // Defect 2: fine op hits flat plateau Z=-7.3 mm, but inserts too few intermediate step-up levels
    let tp_no_stepups = make_levels_tp(&[-5.6, -7.3, -11.2]);
    assert!(matches!(
        verify_adaptive3d_fine_stepup_and_flat_detection(
            &tp_coarse,
            &tp_no_stepups,
            -7.3,
            0.0,
            -11.2,
        ),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn negative_adaptive3d_enclosed_cavity_rejects_non_helical_entry_and_low_retract() {
    // Defect 1: direct plunges instead of helical ramp arcs (even with FullClearance rapid)
    let mut b_plunge = ToolpathBuilder::new("bad_plunge_cav");
    b_plunge.rapid_to(DVec3::new(-15.0, 0.0, 12.0));
    b_plunge.linear_to(DVec3::new(-15.0, 0.0, -3.0), 300.0, MotionRole::Plunge);
    b_plunge.linear_to(DVec3::new(-12.0, 0.0, -3.0), 800.0, MotionRole::Cut);
    b_plunge.rapid_to(DVec3::new(-12.0, 0.0, 12.0));
    b_plunge.rapid_to(DVec3::new(15.0, 0.0, 12.0));
    b_plunge.linear_to(DVec3::new(15.0, 0.0, -3.0), 300.0, MotionRole::Plunge);
    b_plunge.linear_to(DVec3::new(12.0, 0.0, -3.0), 800.0, MotionRole::Cut);
    assert!(matches!(
        verify_adaptive3d_enclosed_cavity_helical_and_full_clearance(
            &b_plunge.finish(),
            28.0,
            18.0,
            3.0,
            1.5,
            4.0,
            12.0,
        ),
        Err(StepError::Assertion(_))
    ));

    // Defect 2: valid helical ramp entries in both lobes, but inter-lobe rapid at MinimumRetract (Z=4.0) instead of FullClearance (Z=12.0)
    let mut b_low_ret = ToolpathBuilder::new("bad_low_ret");
    b_low_ret.rapid_to(DVec3::new(-14.0, 0.0, 4.0));
    b_low_ret.arc_xy_to(XyArcMove {
        end_wcs: DVec3::new(-16.0, 0.0, -3.0),
        center_xy: DVec2::new(-15.0, 0.0),
        radius_mm: 1.0,
        ccw: true,
        turns: 0,
        feed_mm_min: 300.0,
        role: MotionRole::Ramp,
    });
    b_low_ret.linear_to(DVec3::new(-12.0, 0.0, -3.0), 800.0, MotionRole::Cut);
    b_low_ret.rapid_to(DVec3::new(-12.0, 0.0, 4.0));
    b_low_ret.rapid_to(DVec3::new(14.0, 0.0, 4.0));
    b_low_ret.arc_xy_to(XyArcMove {
        end_wcs: DVec3::new(16.0, 0.0, -3.0),
        center_xy: DVec2::new(15.0, 0.0),
        radius_mm: 1.0,
        ccw: true,
        turns: 0,
        feed_mm_min: 300.0,
        role: MotionRole::Ramp,
    });
    b_low_ret.linear_to(DVec3::new(12.0, 0.0, -3.0), 800.0, MotionRole::Cut);
    assert!(matches!(
        verify_adaptive3d_enclosed_cavity_helical_and_full_clearance(
            &b_low_ret.finish(),
            28.0,
            18.0,
            3.0,
            1.5,
            4.0,
            12.0,
        ),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn negative_adaptive3d_preceding_op_rest_rejects_unreduced_full_length() {
    let mut b = ToolpathBuilder::new("full_a3d");
    b.rapid_to(DVec3::new(-32.0, -32.0, 5.0));
    b.linear_to(DVec3::new(-32.0, -32.0, -5.0), 300.0, MotionRole::Plunge);
    b.linear_to(DVec3::new(32.0, -32.0, -5.0), 800.0, MotionRole::Cut);
    b.linear_to(DVec3::new(32.0, 32.0, -5.0), 800.0, MotionRole::Cut);
    b.linear_to(DVec3::new(-32.0, 32.0, -5.0), 800.0, MotionRole::Cut);
    let tp_full = b.finish();
    // Passing identical full-length toolpath as rest toolpath must fail!
    assert!(matches!(
        verify_adaptive3d_preceding_op_rest(&tp_full, &tp_full, &tp_full, 24.0, 0.75, 1.5),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn negative_adaptive3d_analytical_rest_rejects_center_cuts_and_missing_corners() {
    let mut b_full = ToolpathBuilder::new("full_cav");
    b_full.rapid_to(DVec3::new(-25.0, -15.0, 5.0));
    b_full.linear_to(DVec3::new(-25.0, -15.0, -3.0), 300.0, MotionRole::Plunge);
    b_full.linear_to(DVec3::new(-5.0, -15.0, -3.0), 800.0, MotionRole::Cut);
    b_full.linear_to(DVec3::new(-5.0, 15.0, -3.0), 800.0, MotionRole::Cut);
    b_full.linear_to(DVec3::new(-25.0, 15.0, -3.0), 800.0, MotionRole::Cut);
    b_full.linear_to(DVec3::new(-25.0, -15.0, -3.0), 800.0, MotionRole::Cut);
    let tp_full = b_full.finish();

    // Defect: short path that cuts straight through the left lobe center (-15.5, 0.0) and misses corners
    let mut b_center = ToolpathBuilder::new("bad_center_rest");
    b_center.rapid_to(DVec3::new(-18.0, 0.0, 5.0));
    b_center.linear_to(DVec3::new(-18.0, 0.0, -3.0), 300.0, MotionRole::Plunge);
    b_center.linear_to(DVec3::new(-13.0, 0.0, -3.0), 800.0, MotionRole::Cut);
    b_center.linear_to(DVec3::new(-13.0, 3.0, -3.0), 800.0, MotionRole::Cut);
    assert!(matches!(
        verify_adaptive3d_analytical_previous_tool_rest(
            &tp_full,
            &b_center.finish(),
            28.0,
            18.0,
            3.0,
            12.0,
        ),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn negative_adaptive3d_empty_cad_error_rejects_empty_and_unrelated_errors() {
    assert!(matches!(
        verify_adaptive3d_empty_cad_error(&[]),
        Err(StepError::Assertion(_))
    ));
    let unrelated = vec![(
        "op_1".to_string(),
        "stepover exceeds tool diameter".to_string(),
    )];
    assert!(matches!(
        verify_adaptive3d_empty_cad_error(&unrelated),
        Err(StepError::Assertion(_))
    ));
}

// ── Phase 41 Milestone p41-m4: Waterline3D & Inspector Parity Negative Assertion Unit Tests ──────

fn make_wl_levels_tp(zs: &[f64]) -> chip_cam::GeneratedToolpath {
    let mut b = ToolpathBuilder::new("wl_levels");
    for &z in zs {
        b.rapid_to(DVec3::new(0.0, 0.0, 5.0));
        b.linear_to(DVec3::new(0.0, 0.0, z), 300.0, MotionRole::Plunge);
        b.linear_to(DVec3::new(15.0, 0.0, z), 800.0, MotionRole::FinishCut);
    }
    b.finish()
}

fn push_boss_square_loop(b: &mut ToolpathBuilder, cx: f64, z: f64, half: f64, cw: bool) {
    let pts = if cw {
        [
            DVec2::new(cx - half, -half),
            DVec2::new(cx - half, half),
            DVec2::new(cx + half, half),
            DVec2::new(cx + half, -half),
        ]
    } else {
        [
            DVec2::new(cx - half, -half),
            DVec2::new(cx + half, -half),
            DVec2::new(cx + half, half),
            DVec2::new(cx - half, half),
        ]
    };
    b.rapid_to(DVec3::new(pts[0].x, pts[0].y, 5.0));
    b.linear_to(DVec3::new(pts[0].x, pts[0].y, z), 300.0, MotionRole::Plunge);
    for p in &pts[1..] {
        b.linear_to(DVec3::new(p.x, p.y, z), 800.0, MotionRole::FinishCut);
    }
    b.linear_to(
        DVec3::new(pts[0].x, pts[0].y, z),
        800.0,
        MotionRole::FinishCut,
    );
}

#[test]
fn negative_waterline_adaptive_cusp_and_flats_rejects_missed_flat_and_coarse_spacing() {
    let tp_uniform = make_wl_levels_tp(&[-4.4, -8.8, -10.5]);

    // Defect 1: refined upper slope levels, but misses horizontal flat plateau Z = -7.0
    let tp_missed_flat = make_wl_levels_tp(&[-1.0, -2.0, -3.5, -5.0, -6.2, -8.8, -10.5]);
    assert!(matches!(
        verify_waterline_adaptive_cusp_and_flats(&tp_uniform, &tp_missed_flat, -7.0, 0.0, 4.4),
        Err(StepError::Assertion(_))
    ));

    // Defect 2: hits flat plateau Z = -7.0, but fails to subdivide shallow upper slope below 60% of max_step
    let tp_no_subdiv = make_wl_levels_tp(&[-3.0, -6.0, -7.0, -8.5, -9.5, -10.5]);
    assert!(matches!(
        verify_waterline_adaptive_cusp_and_flats(&tp_uniform, &tp_no_subdiv, -7.0, 0.0, 4.4),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn negative_waterline_even_vs_uneven_rejects_swapped_and_unequal_spacing() {
    let tp_even = make_wl_levels_tp(&[-2.8, -5.6, -8.4]);
    let tp_uneven = make_wl_levels_tp(&[-3.5, -7.0, -8.4]);

    // Defect 1: swapped even/uneven toolpaths must fail
    assert!(matches!(
        verify_waterline_even_vs_uneven_stepdowns(&tp_uneven, &tp_even, 0.0, -8.4, 3.5, 1.4, 3),
        Err(StepError::Assertion(_))
    ));

    // Defect 2: both uniform even (missing shorter final remainder on uneven op) must fail
    assert!(matches!(
        verify_waterline_even_vs_uneven_stepdowns(&tp_even, &tp_even, 0.0, -8.4, 3.5, 1.4, 3),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn negative_waterline_steep_walls_and_excluded_slope_reject_defects() {
    // Defect 1: emits shallow crown level at Z=-0.8 above shallow limit Z=-1.5
    let tp_with_crown = make_wl_levels_tp(&[-0.8, -8.0, -9.5]);
    assert!(matches!(
        verify_waterline_steep_walls_only(&tp_with_crown, -1.5, -7.0),
        Err(StepError::Assertion(_))
    ));

    // Defect 2: omits steep vertical skirt passes below flat shelf Z=-7.0
    let tp_no_skirt = make_wl_levels_tp(&[-5.0, -6.0]);
    assert!(matches!(
        verify_waterline_steep_walls_only(&tp_no_skirt, -1.5, -7.0),
        Err(StepError::Assertion(_))
    ));

    // Defect 3: empty or non-waterline error list must fail excluded-slope verification
    assert!(matches!(
        verify_waterline_excluded_slope_error(&[]),
        Err(StepError::Assertion(_))
    ));
    let unrelated = vec![("Op Pocket".to_string(), "empty selection".to_string())];
    assert!(matches!(
        verify_waterline_excluded_slope_error(&unrelated),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn negative_waterline_ordering_and_cut_direction_rejects_wrong_order_and_reversed_winding() {
    let mut b_level_climb = ToolpathBuilder::new("lvl_climb");
    for z in [-2.5, -5.0, -7.5] {
        push_boss_square_loop(&mut b_level_climb, -18.0, z, 8.0, true);
        push_boss_square_loop(&mut b_level_climb, 18.0, z, 8.0, true);
    }
    let tp_level_climb = b_level_climb.finish();

    let mut b_depth_conv = ToolpathBuilder::new("dep_conv");
    for cx in [-18.0, 18.0] {
        for z in [-2.5, -5.0, -7.5] {
            push_boss_square_loop(&mut b_depth_conv, cx, z, 8.0, false);
        }
    }
    let tp_depth_conv = b_depth_conv.finish();

    // Defect 1: swapped ByLevel vs ByDepthRegion must fail
    assert!(matches!(
        verify_waterline_ordering_and_cut_direction(&tp_depth_conv, &tp_level_climb, 18.0),
        Err(StepError::Assertion(_))
    ));

    // Defect 2: ByLevel ordering with WRONG winding (CCW instead of CW Climb) must fail
    let mut b_level_wrong_wind = ToolpathBuilder::new("lvl_ccw");
    for z in [-2.5, -5.0, -7.5] {
        push_boss_square_loop(&mut b_level_wrong_wind, -18.0, z, 8.0, false);
        push_boss_square_loop(&mut b_level_wrong_wind, 18.0, z, 8.0, false);
    }
    assert!(matches!(
        verify_waterline_ordering_and_cut_direction(
            &b_level_wrong_wind.finish(),
            &tp_depth_conv,
            18.0,
        ),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn negative_waterline_boundary_stock_and_ramp_rejects_outside_breach_stock_violation_and_direct_plunge()
 {
    // Dome R=18, center Z=-19, tool_r=3 -> max_inside_r=15, nominal_contact_r=21
    // Defect 1: cutting point outside ModelSilhouette + ToolInside (r=16.5 > 15.0)
    let mut b_outside = ToolpathBuilder::new("bad_outside");
    b_outside.rapid_to(DVec3::new(16.5, 0.0, 5.0));
    b_outside.linear_to(DVec3::new(16.5, 0.0, -2.0), 300.0, MotionRole::Ramp);
    b_outside.linear_to(DVec3::new(16.5, 5.0, -2.0), 800.0, MotionRole::FinishCut);
    assert!(matches!(
        verify_waterline_boundary_stock_and_ramp(
            &b_outside.finish(),
            18.0,
            -19.0,
            3.0,
            0.6,
            0.5,
            3.0
        ),
        Err(StepError::Assertion(_))
    ));

    // Defect 2: inside silhouette and ramped, but breaches stock-to-leave (zero allowance contact)
    let mut b_no_stock = ToolpathBuilder::new("bad_no_stock");
    b_no_stock.rapid_to(DVec3::new(8.0, 0.0, 2.0));
    b_no_stock.linear_to(DVec3::new(0.0, 8.0, -2.5), 300.0, MotionRole::Ramp);
    b_no_stock.linear_to(DVec3::new(-8.0, 0.0, -2.5), 800.0, MotionRole::FinishCut);
    b_no_stock.linear_to(DVec3::new(0.0, -8.0, -3.5), 300.0, MotionRole::Ramp);
    b_no_stock.linear_to(DVec3::new(8.0, 0.0, -3.5), 800.0, MotionRole::FinishCut);
    assert!(matches!(
        verify_waterline_boundary_stock_and_ramp(
            &b_no_stock.finish(),
            18.0,
            -19.0,
            3.0,
            0.6,
            0.5,
            3.0
        ),
        Err(StepError::Assertion(_))
    ));

    // Defect 3: preserves stock allowance & silhouette, but plunges straight down onto cut Z without ramps
    let mut b_plunge = ToolpathBuilder::new("bad_plunge");
    b_plunge.rapid_to(DVec3::new(10.0, 0.0, 5.0));
    b_plunge.linear_to(DVec3::new(10.0, 0.0, -0.5), 300.0, MotionRole::Plunge);
    b_plunge.linear_to(DVec3::new(0.0, 10.0, -0.5), 800.0, MotionRole::FinishCut);
    b_plunge.linear_to(DVec3::new(0.0, 10.0, -1.5), 300.0, MotionRole::Plunge);
    b_plunge.linear_to(DVec3::new(-10.0, 0.0, -1.5), 800.0, MotionRole::FinishCut);
    assert!(matches!(
        verify_waterline_boundary_stock_and_ramp(
            &b_plunge.finish(),
            18.0,
            -19.0,
            3.0,
            0.6,
            0.5,
            3.0
        ),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn negative_inspector_parity_verifiers_reject_hidden_or_leaked_controls() {
    let good_vis = DepthStockCardVisibility {
        show_card: true,
        show_multiple_depths: false,
        show_radial_stock: true,
        show_axial_stock: true,
    };

    // Defect 1: Waterline3D leaks Multiple Depths toggle or shows Even Stepdowns in adaptive mode
    let bad_wl_cap = WaterlinePassesInspectCapture {
        adaptive_vis: DepthStockCardVisibility {
            show_multiple_depths: true,
            ..good_vis
        },
        fixed_vis: good_vis,
        adaptive_texts: vec![
            "Maximum Stepdown".into(),
            "Min Stepdown".into(),
            "Max Cusp Height".into(),
            "Even Stepdowns".into(),
        ],
        fixed_texts: vec![
            "Maximum Stepdown".into(),
            "Even Stepdowns".into(),
            "Equalize Z Levels".into(),
        ],
    };
    assert!(matches!(
        verify_waterline_passes_inspector_parity(&bad_wl_cap),
        Err(StepError::Assertion(_))
    ));

    // Defect 2: Pocket2D leaks Finish Wall Lead-In / Lead-Out & Seam when finish_wall_pass=false
    let bad_pkt_cap = PocketLinkingInspectCapture {
        finish_on_vis: LinkingTabVisibility {
            show_retract_card: true,
            show_entry_card: true,
            show_lead_card: true,
            lead_card_title: "Finish Wall Lead-In / Lead-Out & Seam",
        },
        finish_off_vis: LinkingTabVisibility {
            show_retract_card: true,
            show_entry_card: true,
            show_lead_card: false,
            lead_card_title: "Finish Wall Lead-In / Lead-Out & Seam",
        },
        finish_on_texts: vec![
            "Retract & Stay-Down Policy".into(),
            "Ramp & Cavity Entry".into(),
            "Finish Wall Lead-In / Lead-Out & Seam".into(),
            "Tangent Lead-In".into(),
            "Lead-Out".into(),
            "Seam Overlap".into(),
        ],
        finish_off_texts: vec![
            "Retract & Stay-Down Policy".into(),
            "Ramp & Cavity Entry".into(),
            "Tangent Lead-In".into(),
        ],
    };
    assert!(matches!(
        verify_pocket_linking_inspector_parity(&bad_pkt_cap),
        Err(StepError::Assertion(_))
    ));
}
