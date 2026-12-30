//! Negative assertion unit tests for Phase 41 Milestones `p41-m2`, `p41-m3`, and `p41-m4`:
//! proves every new `Pocket2D`, `2D Adaptive`, indexed `3+1` rotary open-pocket, `Adaptive3D`,
//! `Waterline3D`, and Operation Inspector parity `verify_*` assertion fails deterministically
//! with `StepError::Assertion` when the corresponding defect is injected.

use chip_cam::{
    GeneratedToolpath, MotionRole, ResolvedRotaryConfig, RotaryAxisKind, RotaryDirection,
    RotaryDriveMode, RotaryUnwindMode, ToolpathBuilder, XyArcMove,
};
use chip_gui::panels::operation_inspector::{
    linking_tab::LinkingTabVisibility, passes_tab::DepthStockCardVisibility,
};
use chip_math::{DVec2, DVec3};

use super::z_probe;
use crate::{
    driver::DriverRayProbeResult,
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

fn levels_tp(name: &str, zs: &[f64], role: MotionRole) -> GeneratedToolpath {
    let mut b = ToolpathBuilder::new(name);
    for &z in zs {
        b.rapid_to(DVec3::new(0.0, 0.0, 5.0));
        b.linear_to(DVec3::new(0.0, 0.0, z), 300.0, MotionRole::Plunge);
        b.linear_to(DVec3::new(15.0, 0.0, z), 800.0, role);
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
fn negative_open_channel_rejects_inside_stock_plunge_and_short_breakout() {
    let mut b_in = ToolpathBuilder::new("bad_plunge");
    b_in.rapid_to(DVec3::new(0.0, 0.0, 5.0));
    b_in.linear_to(DVec3::new(0.0, 0.0, -6.0), 300.0, MotionRole::Plunge);
    b_in.linear_to(DVec3::new(0.0, 30.0, -6.0), 800.0, MotionRole::Cut);
    b_in.linear_to(DVec3::new(0.0, -30.0, -6.0), 800.0, MotionRole::Cut);
    assert_step_assertion_err!(verify_open_channel_free_air_and_breakout(
        &b_in.finish(),
        30.0,
        24.0,
        20.0,
        3.0,
        "inside"
    ));

    let mut b_short = ToolpathBuilder::new("bad_breakout");
    b_short.rapid_to(DVec3::new(0.0, -29.0, 5.0));
    b_short.linear_to(DVec3::new(0.0, -29.0, -6.0), 300.0, MotionRole::Plunge);
    b_short.linear_to(DVec3::new(0.0, 22.0, -6.0), 800.0, MotionRole::Cut);
    assert_step_assertion_err!(verify_open_channel_free_air_and_breakout(
        &b_short.finish(),
        30.0,
        24.0,
        20.0,
        3.0,
        "short"
    ));
}

#[test]
fn negative_u_channel_stock_probes_reject_leftover_rim_wall() {
    let mut probes: Vec<DriverRayProbeResult> = (0..9)
        .map(|i| z_probe(0.0, i as f64, -12.0, -6.0))
        .collect();
    probes[0] = z_probe(0.0, -22.0, -12.0, 0.0);
    probes.push(z_probe(-24.0, 0.0, -12.0, 0.0));
    probes.push(z_probe(24.0, 0.0, -12.0, 0.0));
    assert_step_assertion_err!(verify_u_channel_simulated_stock_probes(&probes, -6.0));
}

#[test]
fn negative_zigzag_rejects_wrong_pass_angle_and_missing_perimeter() {
    let mut b = ToolpathBuilder::new("bad_zz_angle");
    b.rapid_to(DVec3::new(-10.0, -5.0, 5.0));
    b.linear_to(DVec3::new(-10.0, -5.0, -4.0), 300.0, MotionRole::Plunge);
    for (x, y) in [
        (10.0, -5.0),
        (10.0, 0.0),
        (-10.0, 0.0),
        (-10.0, 5.0),
        (10.0, 5.0),
    ] {
        b.linear_to(DVec3::new(x, y, -4.0), 800.0, MotionRole::Cut);
    }
    assert_step_assertion_err!(verify_zigzag_angle_and_perimeter(
        &b.finish(),
        36.0,
        26.0,
        3.0,
        45.0,
        "wrong_angle"
    ));
}

#[test]
fn negative_wall_finish_rejects_missing_leads_or_missing_overlap() {
    let mut b = ToolpathBuilder::new("bad_finish");
    b.rapid_to(DVec3::new(-10.0, -8.0, 5.0));
    b.linear_to(DVec3::new(-10.0, -8.0, -4.5), 300.0, MotionRole::Plunge);
    b.linear_to(DVec3::new(10.0, -8.0, -4.5), 800.0, MotionRole::Cut);
    for (x, y) in [(15.5, -11.5), (15.5, 11.5), (-15.5, 11.5), (-15.5, -11.5)] {
        b.linear_to(DVec3::new(x, y, -4.5), 800.0, MotionRole::FinishCut);
    }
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
    assert_step_assertion_err!(verify_wall_finish_leads_overlap_and_allowance(
        &b.finish(),
        exp
    ));
}

#[test]
fn negative_rough_only_rejects_unexpected_finish_pass() {
    let mut b = ToolpathBuilder::new("bad_rough_only");
    b.rapid_to(DVec3::new(0.0, 0.0, 5.0));
    b.linear_to(DVec3::new(0.0, 0.0, -4.0), 300.0, MotionRole::Plunge);
    b.linear_to(DVec3::new(5.0, 0.0, -4.0), 800.0, MotionRole::Cut);
    b.linear_to(DVec3::new(10.0, 0.0, -4.0), 800.0, MotionRole::FinishCut);
    assert_step_assertion_err!(verify_rough_only_pocket_omits_finish(
        &b.finish(),
        36.0,
        28.0,
        3.0
    ));
}

#[test]
fn negative_cavity_entry_modes_reject_mismatched_entries() {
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
    assert_step_assertion_err!(verify_linear_ramp_entry(
        &b_arc.finish(),
        false,
        "arc_as_linear"
    ));

    let mut b_ramp = ToolpathBuilder::new("bad_plunge");
    b_ramp.rapid_to(DVec3::new(0.0, 0.0, 1.0));
    b_ramp.linear_to(DVec3::new(10.0, 0.0, -4.0), 300.0, MotionRole::Ramp);
    assert_step_assertion_err!(verify_direct_plunge_entry(&b_ramp.finish(), -4.0));

    let mut b_pre = ToolpathBuilder::new("bad_pre");
    b_pre.rapid_to(DVec3::new(0.0, 0.0, 1.0));
    b_pre.linear_to(DVec3::new(0.0, 0.0, -4.0), 300.0, MotionRole::Plunge);
    b_pre.linear_to(DVec3::new(5.0, 0.0, -4.0), 600.0, MotionRole::LeadIn);
    assert_step_assertion_err!(verify_pre_drilled_pilot_entry(
        &b_pre.finish(),
        DVec2::new(4.0, -3.0),
        -4.0
    ));

    let mut b_nowarn = ToolpathBuilder::new("bad_nowarn");
    b_nowarn.rapid_to(DVec3::new(0.0, 0.0, 0.5));
    b_nowarn.linear_to(DVec3::new(10.0, 0.0, -4.0), 300.0, MotionRole::Ramp);
    assert_step_assertion_err!(verify_linear_ramp_entry(
        &b_nowarn.finish(),
        true,
        "missing_warn"
    ));
}

#[test]
fn negative_stepdown_and_retract_policies_reject_swapped_behavior() {
    let build_stepdowns = |name: &str, zs: &[f64], ret_z: f64| {
        let mut b = ToolpathBuilder::new(name);
        for &z in zs {
            b.rapid_to(DVec3::new(-18.0, 0.0, ret_z));
            b.linear_to(DVec3::new(-18.0, 0.0, z), 300.0, MotionRole::Plunge);
            b.linear_to(DVec3::new(-14.0, 0.0, z), 800.0, MotionRole::Cut);
            b.rapid_to(DVec3::new(-14.0, 0.0, ret_z));
            b.rapid_to(DVec3::new(18.0, 0.0, ret_z));
            b.linear_to(DVec3::new(18.0, 0.0, z), 300.0, MotionRole::Plunge);
            b.linear_to(DVec3::new(14.0, 0.0, z), 800.0, MotionRole::Cut);
        }
        b.finish()
    };
    let tp_uneven = build_stepdowns("uneven", &[-3.5, -7.0, -8.5], 14.0);
    assert_step_assertion_err!(verify_even_stepdown_minimum_retract(
        &tp_uneven, 8.5, 3, 5.0, 14.0
    ));

    let tp_even = build_stepdowns("even", &[-2.833, -5.667, -8.5], 5.0);
    assert_step_assertion_err!(verify_uneven_stepdown_full_clearance(
        &tp_even, 3.5, 1.5, 3, 5.0, 14.0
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
    let tp_climb = make_loop(true, 600.0);
    let tp_conv = make_loop(false, 600.0);
    let tp_both = make_loop(true, 600.0);
    assert_step_assertion_err!(verify_adaptive_options_trio(
        &tp_climb, &tp_conv, &tp_both, 600.0, -4.0, 0.5, 5.0
    ));
}

#[test]
fn negative_invalid_pocket_ops_errors_rejects_single_error() {
    assert_step_assertion_err!(verify_invalid_pocket_ops_errors(&[(
        "op_1".into(),
        "EmptySelection: no geometry".into()
    )]));
}

#[test]
fn negative_rotary_open_pocket_rejects_stub_intrusion_and_guard_breach() {
    let mut b_spill = ToolpathBuilder::new("bad_stub_spill");
    b_spill.rapid_to(DVec3::new(-40.0, -20.0, 25.0));
    b_spill.linear_to(DVec3::new(-40.0, -20.0, 12.0), 300.0, MotionRole::Plunge);
    b_spill.linear_to(DVec3::new(40.0, 20.0, 12.0), 800.0, MotionRole::Cut);
    assert_step_assertion_err!(verify_indexed_open_pocket_cross_and_axial_bounds(
        &b_spill.finish(),
        24.0,
        16.0,
        3.0,
        1.0
    ));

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
    assert_step_assertion_err!(verify_rotary_chuck_and_tailstock_guards(
        &b_guard.finish(),
        &rot,
        6.0
    ));

    let bad_probes = vec![
        z_probe(-36.0, 0.0, -16.0, 12.0),
        z_probe(36.0, 0.0, -16.0, 16.0),
        z_probe(0.0, 0.0, -16.0, 12.0),
        z_probe(0.0, -15.0, -16.0, 12.0),
        z_probe(0.0, 15.0, -16.0, 12.0),
    ];
    assert_step_assertion_err!(verify_rotary_holding_stub_probes(&bad_probes, 16.0, 12.0));
}

// ── Phase 41 Milestone p41-m3: Adaptive3D Negative Assertion Unit Tests ──────────────────────────

#[test]
fn negative_adaptive3d_fine_stepup_and_flat_detection_rejects_missing_levels_and_missed_flat() {
    let tp_coarse = levels_tp("a3d_levels", &[-5.6, -11.2], MotionRole::Cut);
    let tp_missed_flat = levels_tp(
        "a3d_levels",
        &[-2.0, -4.0, -5.6, -6.5, -8.5, -11.2],
        MotionRole::Cut,
    );
    assert_step_assertion_err!(verify_adaptive3d_fine_stepup_and_flat_detection(
        &tp_coarse,
        &tp_missed_flat,
        -7.3,
        0.0,
        -11.2
    ));

    let tp_no_stepups = levels_tp("a3d_levels", &[-5.6, -7.3, -11.2], MotionRole::Cut);
    assert_step_assertion_err!(verify_adaptive3d_fine_stepup_and_flat_detection(
        &tp_coarse,
        &tp_no_stepups,
        -7.3,
        0.0,
        -11.2
    ));
}

#[test]
fn negative_adaptive3d_enclosed_cavity_rejects_non_helical_entry_and_low_retract() {
    let mut b_plunge = ToolpathBuilder::new("bad_plunge_cav");
    b_plunge.rapid_to(DVec3::new(-15.0, 0.0, 12.0));
    b_plunge.linear_to(DVec3::new(-15.0, 0.0, -3.0), 300.0, MotionRole::Plunge);
    b_plunge.linear_to(DVec3::new(-12.0, 0.0, -3.0), 800.0, MotionRole::Cut);
    b_plunge.rapid_to(DVec3::new(-12.0, 0.0, 12.0));
    b_plunge.rapid_to(DVec3::new(15.0, 0.0, 12.0));
    b_plunge.linear_to(DVec3::new(15.0, 0.0, -3.0), 300.0, MotionRole::Plunge);
    b_plunge.linear_to(DVec3::new(12.0, 0.0, -3.0), 800.0, MotionRole::Cut);
    assert_step_assertion_err!(
        verify_adaptive3d_enclosed_cavity_helical_and_full_clearance(
            &b_plunge.finish(),
            28.0,
            18.0,
            3.0,
            1.5,
            4.0,
            12.0
        )
    );

    let mut b_low_ret = ToolpathBuilder::new("bad_low_ret");
    for (cx, end_x, cut_x) in [(-15.0, -16.0, -12.0), (15.0, 16.0, 12.0)] {
        b_low_ret.rapid_to(DVec3::new(cx + if cx < 0.0 { 1.0 } else { -1.0 }, 0.0, 4.0));
        b_low_ret.arc_xy_to(XyArcMove {
            end_wcs: DVec3::new(end_x, 0.0, -3.0),
            center_xy: DVec2::new(cx, 0.0),
            radius_mm: 1.0,
            ccw: true,
            turns: 0,
            feed_mm_min: 300.0,
            role: MotionRole::Ramp,
        });
        b_low_ret.linear_to(DVec3::new(cut_x, 0.0, -3.0), 800.0, MotionRole::Cut);
        if cx < 0.0 {
            b_low_ret.rapid_to(DVec3::new(cut_x, 0.0, 4.0));
        }
    }
    assert_step_assertion_err!(
        verify_adaptive3d_enclosed_cavity_helical_and_full_clearance(
            &b_low_ret.finish(),
            28.0,
            18.0,
            3.0,
            1.5,
            4.0,
            12.0
        )
    );
}

#[test]
fn negative_adaptive3d_preceding_op_rest_rejects_unreduced_full_length() {
    let mut b = ToolpathBuilder::new("full_a3d");
    b.rapid_to(DVec3::new(-32.0, -32.0, 5.0));
    b.linear_to(DVec3::new(-32.0, -32.0, -5.0), 300.0, MotionRole::Plunge);
    for (x, y) in [(32.0, -32.0), (32.0, 32.0), (-32.0, 32.0)] {
        b.linear_to(DVec3::new(x, y, -5.0), 800.0, MotionRole::Cut);
    }
    let tp_full = b.finish();
    assert_step_assertion_err!(verify_adaptive3d_preceding_op_rest(
        &tp_full, &tp_full, &tp_full, 24.0, 0.75, 1.5
    ));
}

#[test]
fn negative_adaptive3d_analytical_rest_rejects_center_cuts_and_missing_corners() {
    let mut b_full = ToolpathBuilder::new("full_cav");
    b_full.rapid_to(DVec3::new(-25.0, -15.0, 5.0));
    b_full.linear_to(DVec3::new(-25.0, -15.0, -3.0), 300.0, MotionRole::Plunge);
    for (x, y) in [(-5.0, -15.0), (-5.0, 15.0), (-25.0, 15.0), (-25.0, -15.0)] {
        b_full.linear_to(DVec3::new(x, y, -3.0), 800.0, MotionRole::Cut);
    }
    let mut b_center = ToolpathBuilder::new("bad_center_rest");
    b_center.rapid_to(DVec3::new(-18.0, 0.0, 5.0));
    b_center.linear_to(DVec3::new(-18.0, 0.0, -3.0), 300.0, MotionRole::Plunge);
    b_center.linear_to(DVec3::new(-13.0, 0.0, -3.0), 800.0, MotionRole::Cut);
    b_center.linear_to(DVec3::new(-13.0, 3.0, -3.0), 800.0, MotionRole::Cut);
    assert_step_assertion_err!(verify_adaptive3d_analytical_previous_tool_rest(
        &b_full.finish(),
        &b_center.finish(),
        28.0,
        18.0,
        3.0,
        12.0
    ));
}

#[test]
fn negative_adaptive3d_empty_cad_error_rejects_empty_and_unrelated_errors() {
    assert_step_assertion_err!(verify_adaptive3d_empty_cad_error(&[]));
    assert_step_assertion_err!(verify_adaptive3d_empty_cad_error(&[(
        "op_1".into(),
        "stepover exceeds tool diameter".into()
    )]));
}

// ── Phase 41 Milestone p41-m4: Waterline3D & Inspector Parity Negative Assertion Unit Tests ──────

#[test]
fn negative_waterline_adaptive_cusp_and_flats_rejects_missed_flat_and_coarse_spacing() {
    let tp_uniform = levels_tp("wl_levels", &[-4.4, -8.8, -10.5], MotionRole::FinishCut);
    let tp_missed_flat = levels_tp(
        "wl_levels",
        &[-1.0, -2.0, -3.5, -5.0, -6.2, -8.8, -10.5],
        MotionRole::FinishCut,
    );
    assert_step_assertion_err!(verify_waterline_adaptive_cusp_and_flats(
        &tp_uniform,
        &tp_missed_flat,
        -7.0,
        0.0,
        4.4
    ));

    let tp_no_subdiv = levels_tp(
        "wl_levels",
        &[-3.0, -6.0, -7.0, -8.5, -9.5, -10.5],
        MotionRole::FinishCut,
    );
    assert_step_assertion_err!(verify_waterline_adaptive_cusp_and_flats(
        &tp_uniform,
        &tp_no_subdiv,
        -7.0,
        0.0,
        4.4
    ));
}

#[test]
fn negative_waterline_even_vs_uneven_rejects_swapped_and_unequal_spacing() {
    let tp_even = levels_tp("wl_levels", &[-2.8, -5.6, -8.4], MotionRole::FinishCut);
    let tp_uneven = levels_tp("wl_levels", &[-3.5, -7.0, -8.4], MotionRole::FinishCut);
    assert_step_assertion_err!(verify_waterline_even_vs_uneven_stepdowns(
        &tp_uneven, &tp_even, 0.0, -8.4, 3.5, 1.4, 3
    ));
    assert_step_assertion_err!(verify_waterline_even_vs_uneven_stepdowns(
        &tp_even, &tp_even, 0.0, -8.4, 3.5, 1.4, 3
    ));
}

#[test]
fn negative_waterline_steep_walls_and_excluded_slope_reject_defects() {
    let tp_with_crown = levels_tp("wl_levels", &[-0.8, -8.0, -9.5], MotionRole::FinishCut);
    assert_step_assertion_err!(verify_waterline_steep_walls_only(
        &tp_with_crown,
        -1.5,
        -7.0
    ));

    let tp_no_skirt = levels_tp("wl_levels", &[-5.0, -6.0], MotionRole::FinishCut);
    assert_step_assertion_err!(verify_waterline_steep_walls_only(&tp_no_skirt, -1.5, -7.0));

    assert_step_assertion_err!(verify_waterline_excluded_slope_error(&[]));
    assert_step_assertion_err!(verify_waterline_excluded_slope_error(&[(
        "Op Pocket".into(),
        "empty selection".into()
    )]));
}

#[test]
fn negative_waterline_ordering_and_cut_direction_rejects_wrong_order_and_reversed_winding() {
    let mut b_level_climb = ToolpathBuilder::new("lvl_climb");
    let mut b_level_wrong_wind = ToolpathBuilder::new("lvl_ccw");
    for z in [-2.5, -5.0, -7.5] {
        push_boss_square_loop(&mut b_level_climb, -18.0, z, 8.0, true);
        push_boss_square_loop(&mut b_level_climb, 18.0, z, 8.0, true);
        push_boss_square_loop(&mut b_level_wrong_wind, -18.0, z, 8.0, false);
        push_boss_square_loop(&mut b_level_wrong_wind, 18.0, z, 8.0, false);
    }
    let tp_level_climb = b_level_climb.finish();

    let mut b_depth_conv = ToolpathBuilder::new("dep_conv");
    for cx in [-18.0, 18.0] {
        for z in [-2.5, -5.0, -7.5] {
            push_boss_square_loop(&mut b_depth_conv, cx, z, 8.0, false);
        }
    }
    let tp_depth_conv = b_depth_conv.finish();

    assert_step_assertion_err!(verify_waterline_ordering_and_cut_direction(
        &tp_depth_conv,
        &tp_level_climb,
        18.0
    ));
    assert_step_assertion_err!(verify_waterline_ordering_and_cut_direction(
        &b_level_wrong_wind.finish(),
        &tp_depth_conv,
        18.0
    ));
}

#[test]
fn negative_waterline_boundary_stock_and_ramp_rejects_outside_breach_stock_violation_and_direct_plunge()
 {
    let mut b_outside = ToolpathBuilder::new("bad_outside");
    b_outside.rapid_to(DVec3::new(16.5, 0.0, 5.0));
    b_outside.linear_to(DVec3::new(16.5, 0.0, -2.0), 300.0, MotionRole::Ramp);
    b_outside.linear_to(DVec3::new(16.5, 5.0, -2.0), 800.0, MotionRole::FinishCut);
    assert_step_assertion_err!(verify_waterline_boundary_stock_and_ramp(
        &b_outside.finish(),
        18.0,
        -19.0,
        3.0,
        0.6,
        0.5,
        3.0
    ));

    let mut b_no_stock = ToolpathBuilder::new("bad_no_stock");
    b_no_stock.rapid_to(DVec3::new(8.0, 0.0, 2.0));
    b_no_stock.linear_to(DVec3::new(0.0, 8.0, -2.5), 300.0, MotionRole::Ramp);
    b_no_stock.linear_to(DVec3::new(-8.0, 0.0, -2.5), 800.0, MotionRole::FinishCut);
    b_no_stock.linear_to(DVec3::new(0.0, -8.0, -3.5), 300.0, MotionRole::Ramp);
    b_no_stock.linear_to(DVec3::new(8.0, 0.0, -3.5), 800.0, MotionRole::FinishCut);
    assert_step_assertion_err!(verify_waterline_boundary_stock_and_ramp(
        &b_no_stock.finish(),
        18.0,
        -19.0,
        3.0,
        0.6,
        0.5,
        3.0
    ));

    let mut b_plunge = ToolpathBuilder::new("bad_plunge");
    b_plunge.rapid_to(DVec3::new(10.0, 0.0, 5.0));
    b_plunge.linear_to(DVec3::new(10.0, 0.0, -0.5), 300.0, MotionRole::Plunge);
    b_plunge.linear_to(DVec3::new(0.0, 10.0, -0.5), 800.0, MotionRole::FinishCut);
    b_plunge.linear_to(DVec3::new(0.0, 10.0, -1.5), 300.0, MotionRole::Plunge);
    b_plunge.linear_to(DVec3::new(-10.0, 0.0, -1.5), 800.0, MotionRole::FinishCut);
    assert_step_assertion_err!(verify_waterline_boundary_stock_and_ramp(
        &b_plunge.finish(),
        18.0,
        -19.0,
        3.0,
        0.6,
        0.5,
        3.0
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
    assert_step_assertion_err!(verify_waterline_passes_inspector_parity(&bad_wl_cap));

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
    assert_step_assertion_err!(verify_pocket_linking_inspector_parity(&bad_pkt_cap));
}
