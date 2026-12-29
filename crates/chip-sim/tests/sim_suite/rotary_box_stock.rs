//! Milestone 120 Tri-Dexel verification tests: Box-Stock Rotary Corner Safety & Stock-Aware
//! Multi-Depth Roughing (`Rotary2Linear` & `Rotary4AxisSim`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::f64::consts::TAU;
use std::sync::atomic::AtomicBool;

use chip_cam::{
    AxisAnchor, BoxAnchor27, FixedBoxXyAlign, FixedBoxZAlign, HeightReference, HeightSpec,
    MotionRole, Operation, OperationKind, Rotary4AxisPattern, RotaryAxialBoundaryMode,
    RotaryAxisKind, RotaryCutDirection, RotaryDriveMode, RotaryPatternMode, RotaryTiltMode, Setup,
    StrategyParams, WcsOriginMode, WorkOffsetSlot, toolpath::SegmentMotion3D,
};
use chip_math::{DisplayUnit, ParamLength};
use chip_sim::SimEngineKind;
use chip_tools::Tool;

use super::common;

/// Builds a single watertight, outward-oriented, zero-internal-cap 2-manifold eccentric
/// multi-throw crankshaft inside a `60 × 40 × 40 mm` box blank:
/// - Main journals (`R = 8 mm`), tall crank webs (`R = 16 mm`, eccentric to `18 mm`), and
///   two 180°-opposed eccentric crankpins (`R = 5 mm` at `Z = ±9 mm`, leaving `r_min = 0 mm`
///   through the throw pockets).
fn build_eccentric_crankshaft_doc() -> chip_cad::CadDocument {
    // Ordered axial cross-section rings `(x, cy, cz, r)` where every adjacent radius transition
    // is strictly nested so the lofted skin is a clean 2-manifold with zero coplanar internal caps.
    let profile: &[(f64, f64, f64, f64)] = &[
        (-26.0, 0.0, 0.0, 8.0),  // Main left journal start
        (-18.0, 0.0, 0.0, 8.0),  // Main left journal end
        (-18.0, 0.0, 2.0, 16.0), // Left crank web start (max R = 18 mm)
        (-12.0, 0.0, 2.0, 16.0), // Left crank web end
        (-12.0, 0.0, 9.0, 5.0),  // Eccentric crankpin #1 start (+Z = 9, R = 5)
        (-2.0, 0.0, 9.0, 5.0),   // Eccentric crankpin #1 end
        (-2.0, 0.0, 0.0, 16.0),  // Center crank web start (R = 16 mm)
        (2.0, 0.0, 0.0, 16.0),   // Center crank web end
        (2.0, 0.0, -9.0, 5.0),   // Eccentric crankpin #2 start (-Z = -9, R = 5)
        (12.0, 0.0, -9.0, 5.0),  // Eccentric crankpin #2 end
        (12.0, 0.0, -2.0, 16.0), // Right crank web start (max R = 18 mm)
        (18.0, 0.0, -2.0, 16.0), // Right crank web end
        (18.0, 0.0, 0.0, 8.0),   // Main right journal start
        (26.0, 0.0, 0.0, 8.0),   // Main right journal end
    ];

    let n_seg = 48usize;
    let rings: Vec<Vec<[f32; 3]>> = profile
        .iter()
        .map(|&(x, cy, cz, r)| {
            (0..n_seg)
                .map(|i| {
                    let ang = TAU * (i as f64) / (n_seg as f64);
                    [
                        x as f32,
                        (cy + r * ang.cos()) as f32,
                        (cz + r * ang.sin()) as f32,
                    ]
                })
                .collect()
        })
        .collect();

    let first = profile[0];
    let c0 = [first.0 as f32, first.1 as f32, first.2 as f32];
    let last = profile[profile.len() - 1];
    let c1 = [last.0 as f32, last.1 as f32, last.2 as f32];
    common::loft_rings_and_caps_to_cad("eccentric_crankshaft_m120.stl", &rings, c0, c1)
}

fn flat_3175_endmill() -> Tool {
    common::make_flat_3175_tool(
        "t_flat_3175_m120",
        "3.175mm Flat Endmill (M120)",
        None,
        None,
    )
}

fn build_box_rotary_setup(mode: RotaryDriveMode) -> Setup {
    let mut setup = Setup::new("s_box_crank", "Box Stock Crankshaft", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27 {
            x: AxisAnchor::Center,
            y: AxisAnchor::Center,
            z: AxisAnchor::Center,
        },
    };
    setup.stock = crate::common::fixed_box_stock(
        60.0,
        40.0,
        40.0,
        FixedBoxXyAlign::CenterXy,
        FixedBoxZAlign::CenterZ,
    );
    setup.rotary.mode = mode;
    setup.rotary.axis = RotaryAxisKind::XAxis;
    setup.rotary.clearance_radial_offset = ParamLength::from_mm(10.0);
    setup
}

fn measure_toolpath_rotary_metrics(
    tp: &chip_cam::toolpath::GeneratedToolpath,
) -> (f64, usize, f64, usize) {
    let mut first_cut_z: Option<f64> = None;
    let mut total_deg = 0.0_f64;
    let mut plunge_count = 0usize;
    for seg in &tp.segments_wcs {
        total_deg += (seg.end_rotary_deg - seg.start_rotary_deg).abs();
        if let SegmentMotion3D::Linear { role, .. } = seg.motion {
            if role == MotionRole::Plunge {
                plunge_count += 1;
            }
            if matches!(role, MotionRole::Cut | MotionRole::FinishCut) && first_cut_z.is_none() {
                first_cut_z = Some(seg.start_wcs.z.min(seg.end_wcs.z));
            }
        }
    }
    (
        first_cut_z.unwrap_or(0.0),
        tp.segments_wcs.len(),
        total_deg / 360.0,
        plunge_count,
    )
}

#[test]
fn m120_box_stock_eccentric_crankshaft_2linear_corner_safety_and_efficiency() {
    let doc = build_eccentric_crankshaft_doc();
    let tool = flat_3175_endmill();
    let mut setup = build_box_rotary_setup(RotaryDriveMode::TwoLinearPlusRotary);
    let resolved = setup.resolve(&doc, DisplayUnit::Millimeter).unwrap();
    let rot = resolved.rotary.unwrap();
    let r_stock = 20.0_f64.hypot(20.0); // 28.28427 mm
    assert!((rot.stock_outer_radius_mm - r_stock).abs() < 1e-4);

    let max_stepdown = 0.65_f64;
    let stepover = 1.5_f64;

    // 1. ContinuousSpiral multi-depth roughing + finishing on 60x40x40 box stock
    let mut op = Operation::new(
        "op_r2_spiral",
        "Crankshaft Box Rough+Finish 2-Linear",
        OperationKind::Rotary2Linear,
    );
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::WcsOrigin, 0.0);
    op.passes.multiple_depths = true;
    op.passes.max_stepdown = ParamLength::from_mm(max_stepdown);
    op.passes.even_stepdowns = false;
    if let StrategyParams::Rotary2Linear(p) = op.strategy_mut() {
        p.pattern = RotaryPatternMode::ContinuousSpiral;
        p.axial_boundary.axial_boundary_mode = RotaryAxialBoundaryMode::ModelBounds;
        p.use_cusp_height = false;
        p.stepover = ParamLength::from_mm(stepover);
        p.smoothing_tolerance = ParamLength::from_mm(0.005);
    }

    let _cancel = AtomicBool::new(false);
    let tp = crate::common::gen_op_simple(&doc, &resolved, &op, &tool, true);

    let (first_cut_z, seg_count, total_turns, plunge_count) = measure_toolpath_rotary_metrics(&tp);
    let first_pass_doc = r_stock - first_cut_z;
    eprintln!(
        "[M120 2-Linear] first_cut_z={first_cut_z:.3} mm (doc={first_pass_doc:.3} mm), segs={seg_count}, turns={total_turns:.1}, plunges={plunge_count}"
    );
    assert!(
        first_cut_z >= r_stock - max_stepdown - 0.05 && first_cut_z <= r_stock,
        "Pass 1 must start within 1 stepdown of R_stock={r_stock:.3} mm (never plunging to 19.35 mm!), got first_cut_z={first_cut_z:.3} mm"
    );
    assert!(
        first_pass_doc <= max_stepdown + 0.05,
        "First-pass corner radial depth of cut {first_pass_doc:.3} mm exceeds max_stepdown {max_stepdown:.3} mm"
    );

    // Compare against naive full-spiral baseline:
    // 44 levels * ((52 / 1.5).ceil() + 2 = 37 turns/level) = 1,628 turns, ~160k+ segments
    let n_levels_est = (r_stock / max_stepdown).ceil();
    let naive_turns = n_levels_est * ((52.0 / stepover).ceil() + 2.0);
    assert!(
        total_turns <= naive_turns * 0.50,
        "Expected >= 50% revolution reduction vs naive {naive_turns:.1} turns, got {total_turns:.1} turns ({seg_count} segments)"
    );
    assert!(
        seg_count < 100_000,
        "Expected < 100k segments after stock-aware roughing + coarse rough_tol, got {seg_count}"
    );
    assert!(
        plunge_count < 200,
        "Expected < 200 plunges (no per-revolution lift/plunge thrashing over cleared crests), got {plunge_count}"
    );

    // Verify full Tri-Dexel simulation on multi-depth box-stock crankshaft (fast 2.0 mm stepdown
    // exercises box-corner axial clearing, spiral already-cleared skipping, crank-web jumps, and finish pass).
    let mut op_sim = op.clone();
    op_sim.passes.max_stepdown = ParamLength::from_mm(2.0);
    if let StrategyParams::Rotary2Linear(p) = op_sim.strategy_mut() {
        p.stepover = ParamLength::from_mm(2.0);
    }
    let tp_sim = crate::common::gen_op_simple(&doc, &resolved, &op_sim, &tool, true);

    // Tri-Dexel verification: zero critical crashes, zero rapid-into-stock, zero target gouges!
    let sim = crate::common::sim_std_cpu(
        &doc,
        &resolved,
        &[crate::common::sim_op(
            "op_r2_spiral",
            "Crankshaft Box Rough+Finish 2-Linear",
            &tool,
            12_000.0,
            &tp_sim,
        )],
        SimEngineKind::TriDexel,
    );

    assert_eq!(
        sim.critical_error_count(),
        0,
        "Rotary2Linear box-stock crankshaft must have 0 critical crashes/gouges (segs={seg_count}, turns={total_turns:.1}), got: {:#?}",
        sim.diagnostics
    );
    assert!(
        sim.removed_volume_mm3 > 40_000.0,
        "Expected substantial material removal from 96,000 mm³ box blank, got {:.1} mm³",
        sim.removed_volume_mm3
    );

    // 2. AxialParallel pattern on the same box stock also starts at corner radius and verifies crash-free
    let mut op_ax = op.clone();
    op_ax.id = "op_r2_axial".to_string();
    op_ax.name = "Crankshaft Box AxialParallel".to_string();
    op_ax.passes.max_stepdown = ParamLength::from_mm(3.0);
    if let StrategyParams::Rotary2Linear(p) = op_ax.strategy_mut() {
        p.pattern = RotaryPatternMode::AxialParallel;
        p.cut_direction = RotaryCutDirection::ZigZag;
        p.stepover = ParamLength::from_mm(2.5);
    }
    let tp_ax = crate::common::gen_op_simple(&doc, &resolved, &op_ax, &tool, true);

    let (ax_first_z, _, _, _) = measure_toolpath_rotary_metrics(&tp_ax);
    assert!(
        ax_first_z >= r_stock - 3.0 - 0.05,
        "AxialParallel pass 1 must start within 1 stepdown of R_stock={r_stock:.3}, got {ax_first_z:.3}"
    );

    let sim_ax = crate::common::sim_std_cpu(
        &doc,
        &resolved,
        &[crate::common::sim_op(
            "op_r2_axial",
            "Crankshaft Box AxialParallel",
            &tool,
            12_000.0,
            &tp_ax,
        )],
        SimEngineKind::TriDexel,
    );

    assert_eq!(
        sim_ax.critical_error_count(),
        0,
        "Rotary2Linear AxialParallel box-stock must have 0 critical crashes/gouges, got: {:#?}",
        sim_ax.diagnostics
    );
}

#[test]
fn m120_box_stock_eccentric_crankshaft_4axis_sim_corner_safety_and_efficiency() {
    let doc = build_eccentric_crankshaft_doc();
    let tool = flat_3175_endmill();
    let mut setup = build_box_rotary_setup(RotaryDriveMode::Simultaneous4Axis);
    let resolved = setup.resolve(&doc, DisplayUnit::Millimeter).unwrap();
    let rot = resolved.rotary.unwrap();
    let r_stock = 20.0_f64.hypot(20.0); // 28.28427 mm
    assert!((rot.stock_outer_radius_mm - r_stock).abs() < 1e-4);

    let max_stepdown = 0.65_f64;
    let stepover = 1.5_f64;

    let mut op = Operation::new(
        "op_r4_spiral",
        "Crankshaft Box Rough+Finish 4-Axis Sim",
        OperationKind::Rotary4AxisSim,
    );
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::WcsOrigin, 0.0);
    op.passes.multiple_depths = true;
    op.passes.max_stepdown = ParamLength::from_mm(max_stepdown);
    op.passes.even_stepdowns = false;
    if let StrategyParams::Rotary4AxisSim(p) = op.strategy_mut() {
        p.pattern = Rotary4AxisPattern::SimultaneousSpiral;
        p.tilt_mode = RotaryTiltMode::SurfaceNormalAutoTilt;
        p.max_tilt_deg = 12.0;
        p.axial_boundary.axial_boundary_mode = RotaryAxialBoundaryMode::ModelBounds;
        p.use_cusp_height = false;
        p.stepover = ParamLength::from_mm(stepover);
        p.smoothing_tolerance = ParamLength::from_mm(0.005);
    }

    let _cancel = AtomicBool::new(false);
    let tp = crate::common::gen_op_simple(&doc, &resolved, &op, &tool, true);

    let (first_cut_z, seg_count, total_turns, plunge_count) = measure_toolpath_rotary_metrics(&tp);
    let first_pass_doc = r_stock - first_cut_z;
    eprintln!(
        "[M120 4-AxisSim] first_cut_z={first_cut_z:.3} mm (doc={first_pass_doc:.3} mm), segs={seg_count}, turns={total_turns:.1}, plunges={plunge_count}"
    );
    assert!(
        first_cut_z >= r_stock - max_stepdown - 0.05 && first_cut_z <= r_stock,
        "4-axis pass 1 must start within 1 stepdown of R_stock={r_stock:.3} mm, got first_cut_z={first_cut_z:.3} mm"
    );
    assert!(
        first_pass_doc <= max_stepdown + 0.05,
        "4-axis first-pass corner radial depth of cut {first_pass_doc:.3} mm exceeds max_stepdown {max_stepdown:.3} mm"
    );

    let n_levels_est = (r_stock / max_stepdown).ceil();
    let naive_turns = n_levels_est * ((52.0 / stepover).ceil() + 2.0);
    assert!(
        total_turns <= naive_turns * 0.50,
        "4-axis expected >= 50% revolution reduction vs naive {naive_turns:.1} turns, got {total_turns:.1} turns ({seg_count} segments)"
    );
    assert!(
        seg_count < 100_000,
        "4-axis expected < 100k segments, got {seg_count}"
    );
    assert!(
        plunge_count < 200,
        "4-axis expected < 200 plunges (no per-revolution lift/plunge thrashing over cleared crests), got {plunge_count}"
    );

    let mut op_sim = op.clone();
    op_sim.passes.max_stepdown = ParamLength::from_mm(2.0);
    if let StrategyParams::Rotary4AxisSim(p) = op_sim.strategy_mut() {
        p.stepover = ParamLength::from_mm(2.0);
    }
    let tp_sim = crate::common::gen_op_simple(&doc, &resolved, &op_sim, &tool, true);

    let sim = crate::common::sim_std_cpu(
        &doc,
        &resolved,
        &[crate::common::sim_op(
            "op_r4_spiral",
            "Crankshaft Box Rough+Finish 4-Axis Sim",
            &tool,
            12_000.0,
            &tp_sim,
        )],
        SimEngineKind::TriDexel,
    );

    assert_eq!(
        sim.critical_error_count(),
        0,
        "Rotary4AxisSim box-stock crankshaft must have 0 critical crashes/gouges (segs={seg_count}, turns={total_turns:.1}), got: {:#?}",
        sim.diagnostics
    );
    assert!(
        sim.removed_volume_mm3 > 40_000.0,
        "Expected substantial material removal from 96,000 mm³ box blank, got {:.1} mm³",
        sim.removed_volume_mm3
    );
}
