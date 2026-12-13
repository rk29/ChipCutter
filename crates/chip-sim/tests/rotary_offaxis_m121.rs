//! Milestone 121 Tri-Dexel verification tests: Off-Axis / Eccentric 4-Axis Reach & Under-Axis
//! Finishing (`OperationKind::Rotary4AxisSim`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::f64::consts::{PI, TAU};
use std::sync::atomic::AtomicBool;

use chip_cad::{MeshImportOptions, load_mesh_cad_document};
use chip_cam::{
    AxisAnchor, BoxAnchor27, FixedBoxXyAlign, FixedBoxZAlign, HeightReference, HeightSpec,
    Operation, OperationGenRequest, OperationKind, Rotary4AxisPattern, RotaryAxialBoundaryMode,
    RotaryAxisKind, RotaryDriveMode, RotaryPatternMode, RotaryTiltMode, Setup, StockConfig,
    StrategyParams, ToolContainmentMode, WcsOriginMode, WorkOffsetSlot,
    generate_operation_toolpath_with_rest,
};
use chip_math::{DisplayUnit, ParamLength};
use chip_sim::{
    Axis3, MachineKinematicsConfig, SetupSimulationInput, SimComputeBackendChoice, SimEngineKind,
    SimOperationInput, SimResolution, SimVerificationConfig, TriDexelStock, run_setup_simulation,
};
use chip_tools::{CutterGeometry, Tool, ToolId, default_starter_tool_library};

fn build_binary_stl(tris: &[([f32; 3], [f32; 3], [f32; 3])]) -> Vec<u8> {
    let mut buf = Vec::with_capacity(84 + tris.len() * 50);
    buf.extend_from_slice(&[0u8; 80]);
    buf.extend_from_slice(&(tris.len() as u32).to_le_bytes());
    for &(v0, v1, v2) in tris {
        let ux = v1[0] - v0[0];
        let uy = v1[1] - v0[1];
        let uz = v1[2] - v0[2];
        let vx = v2[0] - v0[0];
        let vy = v2[1] - v0[1];
        let vz = v2[2] - v0[2];
        let nx = uy * vz - uz * vy;
        let ny = uz * vx - ux * vz;
        let nz = ux * vy - uy * vx;
        let len = (nx * nx + ny * ny + nz * nz).sqrt().max(1e-12);
        for c in [nx / len, ny / len, nz / len] {
            buf.extend_from_slice(&c.to_le_bytes());
        }
        for v in [v0, v1, v2] {
            for c in v {
                buf.extend_from_slice(&c.to_le_bytes());
            }
        }
        buf.extend_from_slice(&0u16.to_le_bytes());
    }
    buf
}

fn circle_ring(x: f64, cz: f64, r: f64, n_seg: usize) -> Vec<[f32; 3]> {
    (0..n_seg)
        .map(|i| {
            let ang = TAU * (i as f64) / (n_seg as f64);
            [
                x as f32,
                (r * ang.cos()) as f32,
                (cz + r * ang.sin()) as f32,
            ]
        })
        .collect()
}

/// Stadium / pill cross-section enclosing both `Z = -10` and `Z = +10` cylinders of radius `r`,
/// parameterized with `n_seg` vertices in matching CCW order around `+X` so lofting between
/// eccentric cylinders and connecting webs yields a strictly positive-area, watertight 2-manifold.
fn stadium_ring(x: f64, z_half_span: f64, r: f64, n_seg: usize) -> Vec<[f32; 3]> {
    let half = n_seg / 2;
    let mut pts = Vec::with_capacity(n_seg);
    for i in 0..n_seg {
        if i < half {
            // Top semicircle (`ang ∈ [0, π)`) centered at `+z_half_span`
            let t = (i as f64) / (half as f64);
            let ang = t * PI;
            pts.push([
                x as f32,
                (r * ang.cos()) as f32,
                (z_half_span + r * ang.sin()) as f32,
            ]);
        } else {
            // Bottom semicircle (`ang ∈ [π, 2π)`) centered at `-z_half_span`
            let t = ((i - half) as f64) / ((n_seg - half) as f64);
            let ang = PI + t * PI;
            pts.push([
                x as f32,
                (r * ang.cos()) as f32,
                (-z_half_span + r * ang.sin()) as f32,
            ]);
        }
    }
    pts
}

/// Programmatic eccentric multi-throw crankshaft (`X:[8..60]` inside `60 × 40 × 40 mm` box stock):
/// - Left end journal (`X:[8..18]`): `R = 7.5 mm` centered at `(Y = 0, Z = -10 mm)`
/// - Left connecting web (`X:[18..24]`): stadium enclosing `Z = ±10 mm` (`R_web = 8.0 mm`)
/// - Center crankpin (`X:[24..44]`): `R = 7.5 mm` centered at `(Y = 0, Z = +10 mm)`
/// - Right connecting web (`X:[44..50]`): stadium enclosing `Z = ±10 mm` (`R_web = 8.0 mm`)
/// - Right end journal (`X:[50..60]`): `R = 7.5 mm` centered at `(Y = 0, Z = -10 mm)`
///
/// Neither the journals nor the crankpin enclose the rotary axis `(Y = 0, Z = 0)` — every cylinder
/// leaves a `2.5 mm` air gap between the rotary centerline and its inner underside (`Z = ±2.5 mm`).
fn build_m121_eccentric_crankshaft_doc() -> chip_cad::CadDocument {
    let n_seg = 64usize;
    let rings: Vec<Vec<[f32; 3]>> = vec![
        circle_ring(8.0, -10.0, 7.5, n_seg),
        circle_ring(18.0, -10.0, 7.5, n_seg),
        stadium_ring(18.0, 10.0, 8.0, n_seg),
        stadium_ring(24.0, 10.0, 8.0, n_seg),
        circle_ring(24.0, 10.0, 7.5, n_seg),
        circle_ring(44.0, 10.0, 7.5, n_seg),
        stadium_ring(44.0, 10.0, 8.0, n_seg),
        stadium_ring(50.0, 10.0, 8.0, n_seg),
        circle_ring(50.0, -10.0, 7.5, n_seg),
        circle_ring(60.0, -10.0, 7.5, n_seg),
    ];

    let mut tris = Vec::new();
    for s in 0..(rings.len() - 1) {
        let ra = &rings[s];
        let rb = &rings[s + 1];
        for i in 0..n_seg {
            let j = (i + 1) % n_seg;
            tris.push((ra[i], ra[j], rb[j]));
            tris.push((ra[i], rb[j], rb[i]));
        }
    }
    // Outer -X and +X end caps
    let c0 = [8.0_f32, 0.0, -10.0];
    let c1 = [60.0_f32, 0.0, -10.0];
    let r_first = &rings[0];
    let r_last = &rings[rings.len() - 1];
    for i in 0..n_seg {
        let j = (i + 1) % n_seg;
        tris.push((c0, r_first[j], r_first[i]));
        tris.push((c1, r_last[i], r_last[j]));
    }

    let stl = build_binary_stl(&tris);
    load_mesh_cad_document(
        "eccentric_crankshaft_m121.stl",
        &stl,
        &MeshImportOptions::default(),
    )
    .expect("load programmatic M121 eccentric crankshaft STL")
}

fn flat_3175_rougher() -> Tool {
    let lib = default_starter_tool_library();
    let mut t = lib
        .tools
        .iter()
        .find(|tool| matches!(tool.geometry, CutterGeometry::FlatEndmill { .. }))
        .expect("flat endmill in starter library")
        .clone();
    t.id = ToolId("t_flat_3175_m121".to_string());
    t.tool_number = 1;
    t.name = "3.175mm Flat Rougher (M121)".to_string();
    t.stickout_length_mm = 30.0;
    t.geometry = CutterGeometry::FlatEndmill {
        diameter_mm: 3.175,
        flute_length_mm: 24.0,
        overall_length_mm: 50.0,
        shank_diameter_mm: 3.175,
        flutes: 3,
    };
    t
}

fn ball_3175_finisher() -> Tool {
    let lib = default_starter_tool_library();
    let mut t = lib
        .tools
        .iter()
        .find(|tool| matches!(tool.geometry, CutterGeometry::BallEndmill { .. }))
        .expect("ball endmill in starter library")
        .clone();
    t.id = ToolId("t_ball_3175_m121".to_string());
    t.tool_number = 2;
    t.name = "3.175mm Ball Finisher (M121)".to_string();
    t.stickout_length_mm = 30.0;
    t.geometry = CutterGeometry::BallEndmill {
        diameter_mm: 3.175,
        flute_length_mm: 24.0,
        overall_length_mm: 50.0,
        shank_diameter_mm: 3.175,
        flutes: 2,
    };
    t
}

fn build_m121_setup() -> Setup {
    let mut setup = Setup::new(
        "s_m121_crank",
        "Eccentric Crankshaft 4-Axis",
        WorkOffsetSlot::G54,
    );
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27 {
            x: AxisAnchor::Min,
            y: AxisAnchor::Center,
            z: AxisAnchor::Center,
        },
    };
    // 60 x 40 x 40 mm box stock: X:[0..60] (8 mm holding stub at X:[0..8], part at X:[8..60]),
    // Y:[-20..20], Z:[-20..20], rotary centerline at (Y=0, Z=0).
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(60.0),
        depth_y: ParamLength::from_mm(40.0),
        height_z: ParamLength::from_mm(40.0),
        xy_align: FixedBoxXyAlign::OffsetFromFrontLeft {
            dx: ParamLength::from_mm(8.0),
            dy: ParamLength::from_mm(12.0), // model Y is [-8..+8] (16 mm) -> (40-16)/2 = 12 mm
        },
        z_align: FixedBoxZAlign::CenterZ,
    };
    setup.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    setup.rotary.axis = RotaryAxisKind::XAxis;
    setup.rotary.clearance_radial_offset = ParamLength::from_mm(10.0);
    setup
}

/// Measures the underside radial excess (`mm`) on an eccentric cylinder centered at `(Y = 0, Z = cz)`
/// with radius `r` at axial slice `x_slice`, comparing simulated Tri-Dexel Z-ray spans against the
/// analytical inner underside (`Z = cz - signum(cz) * r`).
fn measure_cylinder_underside_excess_mm(
    stock: &TriDexelStock,
    x_slice: f64,
    cz: f64,
    r: f64,
) -> f64 {
    let z_plane = stock.plane(Axis3::Z);
    // Find closest ray to (x_slice, 0.0)
    let iu = (0..z_plane.nu)
        .min_by(|&a, &b| {
            (z_plane.center_u(a) - x_slice)
                .abs()
                .total_cmp(&(z_plane.center_u(b) - x_slice).abs())
        })
        .unwrap();
    let iv = (0..z_plane.nv)
        .min_by(|&a, &b| {
            z_plane
                .center_v(a)
                .abs()
                .total_cmp(&z_plane.center_v(b).abs())
        })
        .unwrap();

    let spans = z_plane.ray_spans(iu, iv);
    if cz > 0.0 {
        // Upper eccentric cylinder (Z ∈ [cz - r, cz + r]): underside is at `z_expected = cz - r` (+2.5 mm)
        let z_expected = cz - r;
        let z_min_stock = spans
            .iter()
            .filter(|s| s.max_mm > z_expected - 4.0 && s.min_mm < cz + r)
            .map(|s| s.min_mm)
            .fold(f64::INFINITY, f64::min);
        if z_min_stock.is_finite() {
            (z_expected - z_min_stock).max(0.0)
        } else {
            0.0
        }
    } else {
        // Lower eccentric cylinder (Z ∈ [cz - r, cz + r]): underside is at `z_expected = cz + r` (-2.5 mm)
        let z_expected = cz + r;
        let z_max_stock = spans
            .iter()
            .filter(|s| s.min_mm < z_expected + 4.0 && s.max_mm > cz - r)
            .map(|s| s.max_mm)
            .fold(f64::NEG_INFINITY, f64::max);
        if z_max_stock.is_finite() {
            (z_max_stock - z_expected).max(0.0)
        } else {
            0.0
        }
    }
}

/// Computes part-region (`x ∈ [x_min, x_max]`) surface accuracy (`in_tol_pct`, `max_excess_mm`,
/// `max_gouge_mm`) directly from the aligned simulated & target `TriDexelStock` Z- and Y-rays.
fn measure_part_window_surface_accuracy(
    stock: &TriDexelStock,
    target: &TriDexelStock,
    x_min: f64,
    x_max: f64,
    tol_mm: f64,
) -> (f64, f64, f64) {
    let mut total_pts = 0usize;
    let mut in_tol_pts = 0usize;
    let mut max_excess = 0.0_f64;
    let mut max_gouge = 0.0_f64;

    for axis in [Axis3::Z, Axis3::Y] {
        let sp = stock.plane(axis);
        let tp = target.plane(axis);
        for iu in 0..tp.nu {
            let u_x = tp.center_u(iu);
            if u_x < x_min || u_x > x_max {
                continue;
            }
            for iv in 0..tp.nv {
                let t_spans = tp.ray_spans(iu, iv);
                if t_spans.is_empty() {
                    continue;
                }
                let s_spans = sp.ray_spans(iu, iv);
                // Measure outer envelope endpoints of target vs stock along this ray
                let t_min = t_spans
                    .iter()
                    .map(|s| s.min_mm)
                    .fold(f64::INFINITY, f64::min);
                let t_max = t_spans
                    .iter()
                    .map(|s| s.max_mm)
                    .fold(f64::NEG_INFINITY, f64::max);
                let s_min = s_spans
                    .iter()
                    .map(|s| s.min_mm)
                    .fold(f64::INFINITY, f64::min);
                let s_max = s_spans
                    .iter()
                    .map(|s| s.max_mm)
                    .fold(f64::NEG_INFINITY, f64::max);

                if !s_min.is_finite() || !s_max.is_finite() {
                    continue;
                }
                // Lower surface endpoint error: positive = excess, negative = gouge
                let err_lo = t_min - s_min;
                // Upper surface endpoint error: positive = excess, negative = gouge
                let err_hi = s_max - t_max;
                for err in [err_lo, err_hi] {
                    total_pts += 1;
                    if err > 0.0 {
                        max_excess = max_excess.max(err);
                    } else {
                        max_gouge = max_gouge.max(-err);
                    }
                    if err.abs() <= tol_mm {
                        in_tol_pts += 1;
                    }
                }
            }
        }
    }

    let pct = if total_pts > 0 {
        100.0 * (in_tol_pts as f64) / (total_pts as f64)
    } else {
        0.0
    };
    (pct, max_excess, max_gouge)
}

#[test]
fn m121_eccentric_crankshaft_under_axis_finishing_and_tri_dexel_accuracy() {
    let doc = build_m121_eccentric_crankshaft_doc();
    let rough_tool = flat_3175_rougher();
    let finish_tool = ball_3175_finisher();

    let mut setup = build_m121_setup();
    let resolved = setup.resolve(&doc, DisplayUnit::Millimeter).unwrap();
    let stock_aabb = resolved.stock.aabb_wcs();
    assert!((stock_aabb.min.x - 0.0).abs() < 1e-4);
    assert!((stock_aabb.max.x - 60.0).abs() < 1e-4);
    assert!((stock_aabb.min.y - -20.0).abs() < 1e-4);
    assert!((stock_aabb.max.y - 20.0).abs() < 1e-4);
    assert!((stock_aabb.min.z - -20.0).abs() < 1e-4);
    assert!((stock_aabb.max.z - 20.0).abs() < 1e-4);

    // Op 1: Rotary2Linear roughing (0.4 mm radial & axial stock-to-leave)
    let mut op_rough = Operation::new(
        "op_m121_rough",
        "Crankshaft Rough (Rotary2Linear)",
        OperationKind::Rotary2Linear,
    );
    op_rough.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_rough.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op_rough.passes.multiple_depths = true;
    op_rough.passes.max_stepdown = ParamLength::from_mm(3.0);
    op_rough.passes.stock_to_leave_radial = ParamLength::from_mm(0.4);
    op_rough.passes.stock_to_leave_axial = ParamLength::from_mm(0.4);
    if let StrategyParams::Rotary2Linear(p) = op_rough.strategy_mut() {
        p.pattern = RotaryPatternMode::ContinuousSpiral;
        p.axial_boundary.axial_boundary_mode = RotaryAxialBoundaryMode::ModelBounds;
        p.axial_boundary.axial_containment = ToolContainmentMode::ToolCenterOnBoundary;
        p.stepover = ParamLength::from_mm(2.0);
        p.use_cusp_height = false;
    }

    // Op 2: Rotary4AxisSim ball-nose finish with cusp-height stepover
    let mut op_finish = Operation::new(
        "op_m121_finish",
        "Crankshaft Finish (Rotary4AxisSim)",
        OperationKind::Rotary4AxisSim,
    );
    op_finish.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_finish.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op_finish.passes.multiple_depths = false;
    if let StrategyParams::Rotary4AxisSim(p) = op_finish.strategy_mut() {
        p.pattern = Rotary4AxisPattern::SimultaneousSpiral;
        p.tilt_mode = RotaryTiltMode::SurfaceNormalAutoTilt;
        p.max_tilt_deg = 20.0;
        p.axial_boundary.axial_boundary_mode = RotaryAxialBoundaryMode::ModelBounds;
        p.axial_boundary.axial_containment = ToolContainmentMode::ToolCenterOnBoundary;
        p.use_cusp_height = true;
        p.cusp_height = ParamLength::from_mm(0.04);
        p.smoothing_tolerance = ParamLength::from_mm(0.008);
    }

    let cancel = AtomicBool::new(false);

    // Rotary2Linear requires TwoLinearPlusRotary or Simultaneous4Axis setup; check if Rotary2Linear accepts Simultaneous4Axis.
    let mut rough_setup = setup.clone();
    rough_setup.rotary.mode = RotaryDriveMode::TwoLinearPlusRotary;
    let resolved_rough = rough_setup.resolve(&doc, DisplayUnit::Millimeter).unwrap();

    let tp_rough = generate_operation_toolpath_with_rest(&OperationGenRequest {
        doc: &doc,
        sketches: &[],
        setup: &resolved_rough,
        op: &op_rough,
        tool: &rough_tool,
        display_unit: DisplayUnit::Millimeter,
        upstream_rest: &[],
        carryover_stock: None,
        fixtures: &[],
        shared_avoid_regions: &[],
        is_first_tool_in_setup: true,
        clearing_tool: None,
        cancel: &cancel,
    })
    .expect("generate Op 1 Rotary2Linear roughing toolpath");

    let tp_finish = generate_operation_toolpath_with_rest(&OperationGenRequest {
        doc: &doc,
        sketches: &[],
        setup: &resolved,
        op: &op_finish,
        tool: &finish_tool,
        display_unit: DisplayUnit::Millimeter,
        upstream_rest: &[],
        carryover_stock: None,
        fixtures: &[],
        shared_avoid_regions: &[],
        is_first_tool_in_setup: false,
        clearing_tool: None,
        cancel: &cancel,
    })
    .expect("generate Op 2 Rotary4AxisSim finish toolpath");

    let min_finish_z = tp_finish
        .segments_wcs
        .iter()
        .map(|s| s.start_wcs.z.min(s.end_wcs.z))
        .fold(f64::INFINITY, f64::min);
    let max_abs_finish_y = tp_finish
        .segments_wcs
        .iter()
        .map(|s| s.start_wcs.y.abs().max(s.end_wcs.y.abs()))
        .fold(0.0_f64, f64::max);

    let sim = run_setup_simulation(&SetupSimulationInput {
        doc: &doc,
        setup: &resolved,
        target_bodies: &[],
        fixtures: &[],
        operations: &[
            SimOperationInput {
                op_id: "op_m121_rough",
                op_name: "Crankshaft Rough (Rotary2Linear)",
                tool: &rough_tool,
                fallback_spindle_rpm: 12_000.0,
                intentional_edge_break_mm: 0.0,
                toolpath: &tp_rough,
                source_provenance: None,
            },
            SimOperationInput {
                op_id: "op_m121_finish",
                op_name: "Crankshaft Finish (Rotary4AxisSim)",
                tool: &finish_tool,
                fallback_spindle_rpm: 15_000.0,
                intentional_edge_break_mm: 0.0,
                toolpath: &tp_finish,
                source_provenance: None,
            },
        ],
        resolution: SimResolution::Standard,
        engine: SimEngineKind::TriDexel,
        backend_choice: SimComputeBackendChoice::Cpu,
        kinematics: MachineKinematicsConfig::default(),
        verify_config: SimVerificationConfig::default(),
        cancel: None,
        ..SetupSimulationInput::new(&doc, &resolved, &[])
    })
    .expect("run Tri-Dexel verification for M121 eccentric crankshaft");

    let td_stock = sim.as_tridexel().expect("Tri-Dexel simulated stock");
    let td_target = sim
        .target_tridexel_stock
        .as_ref()
        .expect("Tri-Dexel target stock");

    let crankpin_underside_excess = measure_cylinder_underside_excess_mm(td_stock, 34.0, 10.0, 7.5);
    let left_journal_underside_excess =
        measure_cylinder_underside_excess_mm(td_stock, 13.0, -10.0, 7.5);
    let right_journal_underside_excess =
        measure_cylinder_underside_excess_mm(td_stock, 55.0, -10.0, 7.5);

    let (part_in_tol_pct, part_max_excess, part_max_gouge) =
        measure_part_window_surface_accuracy(td_stock, td_target, 8.5, 59.5, 0.15);

    let err_rep = sim.error_report.as_ref().expect("StockErrorReport");

    eprintln!(
        "[M121 Crankshaft] finish_segs={}, min_z={min_finish_z:.3} mm, max_|y|={max_abs_finish_y:.3} mm",
        tp_finish.segments_wcs.len()
    );
    eprintln!(
        "[M121 Crankshaft] underside_excess: crankpin(X=34)={crankpin_underside_excess:.3} mm, left_journal(X=13)={left_journal_underside_excess:.3} mm, right_journal(X=55)={right_journal_underside_excess:.3} mm"
    );
    eprintln!(
        "[M121 Crankshaft] part_window(X:8.5..59.5, tol=0.15mm): in_tol={part_in_tol_pct:.1}%, max_excess={part_max_excess:.3} mm, max_gouge={part_max_gouge:.3} mm"
    );
    eprintln!(
        "[M121 Crankshaft] global error_report: max_gouge={:.3} mm, in_tol_pct={:.1}%, crit_errs={}, warns={}",
        err_rep.max_gouge_mm,
        err_rep.in_tolerance_surface_pct,
        sim.critical_error_count(),
        sim.warning_count()
    );

    assert!(
        min_finish_z < -1.0,
        "Ball-nose finish on eccentric crankshaft must dip tip below centerline (expected < -1.0 mm), got {min_finish_z:.3} mm"
    );
    assert_eq!(
        sim.critical_error_count(),
        0,
        "Eccentric crankshaft must have 0 critical crashes/gouges, got: {:#?}",
        sim.diagnostics
    );
    assert!(
        err_rep.max_gouge_mm <= 0.05,
        "Tri-Dexel global max_gouge_mm ({:.4} mm) must be <= 0.05 mm",
        err_rep.max_gouge_mm
    );
    assert!(
        crankpin_underside_excess <= 0.08,
        "Crankpin underside excess at X=34 ({crankpin_underside_excess:.3} mm) must be <= 0.08 mm"
    );
    assert!(
        left_journal_underside_excess <= 0.08,
        "Left journal underside excess at X=13 ({left_journal_underside_excess:.3} mm) must be <= 0.08 mm"
    );
    assert!(
        right_journal_underside_excess <= 0.08,
        "Right journal underside excess at X=55 ({right_journal_underside_excess:.3} mm) must be <= 0.08 mm"
    );
    assert!(
        part_in_tol_pct >= 90.0,
        "Part-region surface accuracy ({part_in_tol_pct:.1}%) must be >= 90.0%"
    );
}

#[test]
fn m121_bottom_height_wcs_origin_disables_negative_z_dip() {
    let doc = build_m121_eccentric_crankshaft_doc();
    let finish_tool = ball_3175_finisher();
    let mut setup = build_m121_setup();
    let resolved = setup.resolve(&doc, DisplayUnit::Millimeter).unwrap();

    let mut op = Operation::new(
        "op_m121_bottom_zero",
        "Crankshaft Bottom=WcsOrigin",
        OperationKind::Rotary4AxisSim,
    );
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::WcsOrigin, 0.0);
    op.passes.multiple_depths = false;
    if let StrategyParams::Rotary4AxisSim(p) = op.strategy_mut() {
        p.pattern = Rotary4AxisPattern::SimultaneousSpiral;
        p.tilt_mode = RotaryTiltMode::SurfaceNormalAutoTilt;
        p.max_tilt_deg = 20.0;
        p.stepover = ParamLength::from_mm(2.0);
        p.use_cusp_height = false;
    }

    let cancel = AtomicBool::new(false);
    let tp = generate_operation_toolpath_with_rest(&OperationGenRequest {
        doc: &doc,
        sketches: &[],
        setup: &resolved,
        op: &op,
        tool: &finish_tool,
        display_unit: DisplayUnit::Millimeter,
        upstream_rest: &[],
        carryover_stock: None,
        fixtures: &[],
        shared_avoid_regions: &[],
        is_first_tool_in_setup: true,
        clearing_tool: None,
        cancel: &cancel,
    })
    .expect("generate Rotary4AxisSim with Bottom=WcsOrigin");

    let min_z = tp
        .segments_wcs
        .iter()
        .map(|s| s.start_wcs.z.min(s.end_wcs.z))
        .fold(f64::INFINITY, f64::min);
    assert!(
        min_z >= -1e-6,
        "Bottom=WcsOrigin (0.0) must never dip tip below centerline, got min_z={min_z:.4} mm"
    );

    // Still probes eccentric void laterally near A = 90° / 270° around X = 34 (crankpin)
    let void_max_abs_y = tp
        .segments_wcs
        .iter()
        .filter(|s| {
            let x = 0.5 * (s.start_wcs.x + s.end_wcs.x);
            let a = s.end_rotary_deg.rem_euclid(360.0);
            (x - 34.0).abs() < 3.0 && ((a - 90.0).abs() < 10.0 || (a - 270.0).abs() < 10.0)
        })
        .map(|s| s.end_wcs.y.abs())
        .fold(0.0_f64, f64::max);
    assert!(
        void_max_abs_y > 0.5,
        "Eccentric void at X=34, A=90°/270° must still shift laterally even when bottom=0, got max |Y|={void_max_abs_y:.3} mm"
    );
}

#[test]
fn m121_short_stickout_and_wider_shank_guard_negative_z_reach() {
    let doc = build_m121_eccentric_crankshaft_doc();
    let mut setup = build_m121_setup();
    let resolved = setup.resolve(&doc, DisplayUnit::Millimeter).unwrap();

    let mut op = Operation::new(
        "op_m121_reach_guard",
        "Crankshaft Reach Guard",
        OperationKind::Rotary4AxisSim,
    );
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op.passes.multiple_depths = false;
    if let StrategyParams::Rotary4AxisSim(p) = op.strategy_mut() {
        p.pattern = Rotary4AxisPattern::SimultaneousSpiral;
        p.tilt_mode = RotaryTiltMode::SurfaceNormalAutoTilt;
        p.max_tilt_deg = 20.0;
        p.stepover = ParamLength::from_mm(2.5);
        p.use_cusp_height = false;
    }

    let cancel = AtomicBool::new(false);

    // 1. Short stickout tool (`stickout = 18.0 mm` <= r_part_max `18.0 mm` + clearance)
    let mut short_stickout = ball_3175_finisher();
    short_stickout.stickout_length_mm = 18.0;
    if let CutterGeometry::BallEndmill {
        flute_length_mm, ..
    } = &mut short_stickout.geometry
    {
        *flute_length_mm = 16.0;
    }
    let tp_short = generate_operation_toolpath_with_rest(&OperationGenRequest {
        doc: &doc,
        sketches: &[],
        setup: &resolved,
        op: &op,
        tool: &short_stickout,
        display_unit: DisplayUnit::Millimeter,
        upstream_rest: &[],
        carryover_stock: None,
        fixtures: &[],
        shared_avoid_regions: &[],
        is_first_tool_in_setup: true,
        clearing_tool: None,
        cancel: &cancel,
    })
    .expect("generate Rotary4AxisSim with short stickout");
    let min_z_short = tp_short
        .segments_wcs
        .iter()
        .map(|s| s.start_wcs.z.min(s.end_wcs.z))
        .fold(f64::INFINITY, f64::min);
    assert!(
        min_z_short >= -1e-6,
        "Short-stickout tool must clamp under-axis dip to >= 0.0 to prevent holder crash, got {min_z_short:.4} mm"
    );

    // 2. Wider-shank short-flute tool (`Ø3.175` ball, `Ø6.0` shank, `flute_length = 12.0 mm`)
    let mut wider_shank = ball_3175_finisher();
    wider_shank.stickout_length_mm = 30.0;
    if let CutterGeometry::BallEndmill {
        flute_length_mm,
        shank_diameter_mm,
        ..
    } = &mut wider_shank.geometry
    {
        *flute_length_mm = 12.0;
        *shank_diameter_mm = 6.0;
    }
    let tp_shank = generate_operation_toolpath_with_rest(&OperationGenRequest {
        doc: &doc,
        sketches: &[],
        setup: &resolved,
        op: &op,
        tool: &wider_shank,
        display_unit: DisplayUnit::Millimeter,
        upstream_rest: &[],
        carryover_stock: None,
        fixtures: &[],
        shared_avoid_regions: &[],
        is_first_tool_in_setup: true,
        clearing_tool: None,
        cancel: &cancel,
    })
    .expect("generate Rotary4AxisSim with wider shank");
    let min_z_shank = tp_shank
        .segments_wcs
        .iter()
        .map(|s| s.start_wcs.z.min(s.end_wcs.z))
        .fold(f64::INFINITY, f64::min);
    assert!(
        min_z_shank >= -1e-6,
        "Wider-shank short-flute tool must clamp under-axis dip to >= 0.0, got {min_z_shank:.4} mm"
    );
}

#[test]
fn m121_helical_flowline_eccentric_crankshaft_reaches_under_axis() {
    let doc = build_m121_eccentric_crankshaft_doc();
    let finish_tool = ball_3175_finisher();
    let mut setup = build_m121_setup();
    let resolved = setup.resolve(&doc, DisplayUnit::Millimeter).unwrap();

    let mut op = Operation::new(
        "op_m121_flowline",
        "Crankshaft HelicalFlowline",
        OperationKind::Rotary4AxisSim,
    );
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op.passes.multiple_depths = false;
    if let StrategyParams::Rotary4AxisSim(p) = op.strategy_mut() {
        p.pattern = Rotary4AxisPattern::HelicalFlowline;
        p.tilt_mode = RotaryTiltMode::SurfaceNormalAutoTilt;
        p.max_tilt_deg = 20.0;
        p.stepover = ParamLength::from_mm(2.0);
        p.use_cusp_height = false;
    }

    let cancel = AtomicBool::new(false);
    let tp = generate_operation_toolpath_with_rest(&OperationGenRequest {
        doc: &doc,
        sketches: &[],
        setup: &resolved,
        op: &op,
        tool: &finish_tool,
        display_unit: DisplayUnit::Millimeter,
        upstream_rest: &[],
        carryover_stock: None,
        fixtures: &[],
        shared_avoid_regions: &[],
        is_first_tool_in_setup: true,
        clearing_tool: None,
        cancel: &cancel,
    })
    .expect("generate HelicalFlowline on eccentric crankshaft");

    let min_z = tp
        .segments_wcs
        .iter()
        .map(|s| s.start_wcs.z.min(s.end_wcs.z))
        .fold(f64::INFINITY, f64::min);
    assert!(
        min_z < -1.0,
        "HelicalFlowline on eccentric crankshaft must dip ball tip below centerline (expected < -1.0 mm), got {min_z:.3} mm"
    );
    assert!(
        tp.segments_wcs
            .iter()
            .all(|s| s.start_wcs.is_finite() && s.end_wcs.is_finite()),
        "All HelicalFlowline segments must have finite coordinates"
    );
}
