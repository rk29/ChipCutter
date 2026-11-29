//! Regression tests for [`expand_drill_cycle_segments`] and [`ToolpathBuilder::emit_drill_cycle`].
//!
//! Specifically guards against an LLVM 22/23 baseline x86-64 SSE2 `opt-level = 3` miscompilation
//! (reproduced on rustc 1.95.0, 1.99.1, and 1.100.0) where peck-retract rapids in `DeepPeck`
//! silently zeroed `start_wcs.y` to `0.0`. Inputs are passed through `std::hint::black_box` so
//! release-mode tests cannot constant-fold away the loop.

use std::hint::black_box;

use chip_cl::{
    DrillCycleKind, DrillCycleSpec, MotionRole, SegmentMotion3D, ToolpathBuilder,
    expand_drill_cycle_segments,
};
use chip_math::DVec3;

fn assert_approx(actual: f64, expected: f64, label: &str) {
    assert!(
        (actual - expected).abs() <= 1e-9,
        "{label}: expected {expected}, got {actual}"
    );
}

#[test]
fn deep_peck_retract_preserves_xy_and_continuity_under_release_opt() {
    let hole_x = 90.0_f64;
    for hole_y in [16.0_f64, 34.0, 50.0, 68.0] {
        let start = black_box(DVec3::new(hole_x, hole_y, 10.0));
        let spec = black_box(DrillCycleSpec {
            kind: DrillCycleKind::DeepPeck,
            bottom_wcs: DVec3::new(hole_x, hole_y, -25.303),
            r_plane_z_wcs: -7.0,
            clear_z_wcs: 5.0,
            peck_q_mm: 4.8,
            decreasing_factor: None,
            min_peck_mm: 0.5,
            chip_break_retract_mm: 0.5,
            dwell_sec: 0.0,
            feed_mm_min: 175.0,
        });

        let segs = expand_drill_cycle_segments(start, spec);
        assert_eq!(segs.len(), 12, "expected 4 pecks + retracts for Y={hole_y}");

        for (i, seg) in segs.iter().enumerate() {
            assert_approx(seg.start_wcs.x, hole_x, &format!("seg[{i}].start.x"));
            assert_approx(seg.start_wcs.y, hole_y, &format!("seg[{i}].start.y"));
            assert_approx(seg.end_wcs.x, hole_x, &format!("seg[{i}].end.x"));
            assert_approx(seg.end_wcs.y, hole_y, &format!("seg[{i}].end.y"));
            if i > 0 {
                let prev = segs[i - 1].end_wcs;
                assert!(
                    prev.distance(seg.start_wcs) <= 1e-9,
                    "discontinuity between seg[{}] end {:?} and seg[{i}] start {:?}",
                    i - 1,
                    prev,
                    seg.start_wcs
                );
            }
        }

        // Verify exact Z trajectory: approach -> 4 pecks with R-plane retracts -> clear plane
        let expected_z = [
            (10.0, -7.0, true),
            (-7.0, -11.8, false),
            (-11.8, -7.0, true),
            (-7.0, -11.3, true),
            (-11.3, -16.6, false),
            (-16.6, -7.0, true),
            (-7.0, -16.1, true),
            (-16.1, -21.4, false),
            (-21.4, -7.0, true),
            (-7.0, -20.9, true),
            (-20.9, -25.303, false),
            (-25.303, 5.0, true),
        ];
        for (i, &(z0, z1, is_rapid)) in expected_z.iter().enumerate() {
            assert_approx(segs[i].start_wcs.z, z0, &format!("seg[{i}].start.z"));
            assert_approx(segs[i].end_wcs.z, z1, &format!("seg[{i}].end.z"));
            match segs[i].motion {
                SegmentMotion3D::Rapid => assert!(is_rapid, "seg[{i}] should not be rapid"),
                SegmentMotion3D::Linear {
                    feed_mm_min,
                    role: MotionRole::Plunge,
                } => {
                    assert!(!is_rapid, "seg[{i}] should be rapid");
                    assert_approx(feed_mm_min, 175.0, &format!("seg[{i}].feed"));
                }
                other => panic!("unexpected motion on seg[{i}]: {other:?}"),
            }
        }
    }
}

#[test]
fn all_drill_cycle_kinds_preserve_xy_and_continuity() {
    let hole_x = 42.5_f64;
    let hole_y = 27.25_f64;
    let start = black_box(DVec3::new(10.0, 5.0, 12.0));

    for kind in [
        DrillCycleKind::Spot,
        DrillCycleKind::Simple,
        DrillCycleKind::ChipBreak,
        DrillCycleKind::DeepPeck,
    ] {
        let spec = black_box(DrillCycleSpec {
            kind,
            bottom_wcs: DVec3::new(hole_x, hole_y, -18.0),
            r_plane_z_wcs: -2.0,
            clear_z_wcs: 6.0,
            peck_q_mm: 5.0,
            decreasing_factor: Some(0.8),
            min_peck_mm: 1.0,
            chip_break_retract_mm: 0.75,
            dwell_sec: 0.0,
            feed_mm_min: 200.0,
        });

        let segs = expand_drill_cycle_segments(start, spec);
        assert!(segs.len() >= 3, "{kind:?}: expected at least 3 segments");

        // Segment 0 positions from start to R-plane above the hole
        assert!(segs[0].start_wcs.distance(start) <= 1e-9);
        assert_approx(segs[0].end_wcs.x, hole_x, "approach.end.x");
        assert_approx(segs[0].end_wcs.y, hole_y, "approach.end.y");
        assert_approx(segs[0].end_wcs.z, -2.0, "approach.end.z");

        // All subsequent segments must stay strictly on the hole axis and stay continuous
        for i in 1..segs.len() {
            assert!(
                segs[i - 1].end_wcs.distance(segs[i].start_wcs) <= 1e-9,
                "{kind:?}: discontinuity at seg[{i}]"
            );
            assert_approx(
                segs[i].start_wcs.x,
                hole_x,
                &format!("{kind:?}[{i}].start.x"),
            );
            assert_approx(
                segs[i].start_wcs.y,
                hole_y,
                &format!("{kind:?}[{i}].start.y"),
            );
            assert_approx(segs[i].end_wcs.x, hole_x, &format!("{kind:?}[{i}].end.x"));
            assert_approx(segs[i].end_wcs.y, hole_y, &format!("{kind:?}[{i}].end.y"));
        }

        let last = segs.last().map(|s| s.end_wcs);
        assert_eq!(last, Some(DVec3::new(hole_x, hole_y, 6.0)));
    }
}

#[test]
fn emit_drill_cycle_multi_hole_sequence_never_drags_below_clear_z() {
    let mut builder = ToolpathBuilder::new("op_shelf_holes");
    let holes = [(90.0, 16.0), (90.0, 34.0), (90.0, 50.0), (90.0, 68.0)];
    builder.rapid_to(black_box(DVec3::new(holes[0].0, holes[0].1, 10.0)));

    for &(hx, hy) in &holes {
        builder.emit_drill_cycle(black_box(DrillCycleSpec {
            kind: DrillCycleKind::DeepPeck,
            bottom_wcs: DVec3::new(hx, hy, -25.303),
            r_plane_z_wcs: -7.0,
            clear_z_wcs: 5.0,
            peck_q_mm: 4.8,
            decreasing_factor: None,
            min_peck_mm: 0.5,
            chip_break_retract_mm: 0.5,
            dwell_sec: 0.0,
            feed_mm_min: 175.0,
        }));
    }

    let tp = builder.finish();
    for (i, seg) in tp.segments_wcs.iter().enumerate() {
        let xy_delta = (seg.end_wcs.x - seg.start_wcs.x).hypot(seg.end_wcs.y - seg.start_wcs.y);
        if xy_delta > 1e-6 {
            assert!(
                seg.start_wcs.z >= 5.0 - 1e-6 && seg.end_wcs.z >= 5.0 - 1e-6,
                "seg[{i}] moved laterally (d_xy={xy_delta:.3}) below clear Z=5.0: {:?} -> {:?}",
                seg.start_wcs,
                seg.end_wcs
            );
        }
        if i > 0 {
            assert!(
                tp.segments_wcs[i - 1].end_wcs.distance(seg.start_wcs) <= 1e-9,
                "discontinuity at seg[{i}]: prev end {:?}, cur start {:?}",
                tp.segments_wcs[i - 1].end_wcs,
                seg.start_wcs
            );
        }
    }
}
