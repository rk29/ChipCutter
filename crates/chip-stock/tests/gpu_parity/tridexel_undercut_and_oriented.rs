use chip_math::{Aabb3, DVec3, RigidFrame3};
use chip_stock::gpu::*;
use chip_stock::{
    Axis3, CpuExactBackend, CylindricalStock, RotaryStockSpec, SimResolution, SimStockBackend,
    SimulatedStock, StockShapeSpec, StockVerifyTolerances, SweepChord, SweepMotion,
};
use chip_tools::CutterGeometry;

use super::make_tool;

#[test]
fn m64_tridexel_undercut_tslot_dovetail_lollipop_cpu_vs_gpu_parity_and_fault_injection() {
    let ctx = GpuSimContext::shared_headless().expect("expected Vulkan/wgpu compute adapter");
    let tol = StockVerifyTolerances::default();

    // Stock block: X in [0, 40], Y in [-15, +15], Z in [-18, 0] (40 x 30 x 18 = 21,600 mm^3)
    let stock_aabb = Aabb3::new(DVec3::new(0.0, -15.0, -18.0), DVec3::new(40.0, 15.0, 0.0));
    let base_td = chip_stock::tridexel::TriDexelStock::from_stock_spec(
        &StockShapeSpec::Box {
            aabb_wcs: stock_aabb,
        },
        SimResolution::Standard,
    )
    .unwrap();

    let flat_6 = make_tool(
        "flat_6",
        24.0,
        CutterGeometry::FlatEndmill {
            diameter_mm: 6.0,
            flute_length_mm: 18.0,
            overall_length_mm: 55.0,
            shank_diameter_mm: 6.0,
            flutes: 3,
        },
    );
    // Sharp-corner 12x4 T-slot mill (neck D=5 -> r_neck=2.5 < pre-slot half-width 3.0)
    let slot_12 = make_tool(
        "slot_12",
        26.0,
        CutterGeometry::SlotMill {
            diameter_mm: 12.0,
            cutting_thickness_mm: 4.0,
            corner_radius_mm: 0.0,
            neck_diameter_mm: 5.0,
            neck_length_mm: 18.0,
            overall_length_mm: 58.0,
            shank_diameter_mm: 6.0,
            flutes: 4,
        },
    );
    // Sharp-corner 12mm 60deg Dovetail (H=5 -> R_top = 6 - 5/sqrt(3) = 3.1132 mm, neck D=5 -> r_neck=2.5)
    let dove_12 = make_tool(
        "dove_12",
        26.0,
        CutterGeometry::DovetailCutter {
            diameter_mm: 12.0,
            side_angle_deg: 60.0,
            cutting_height_mm: 5.0,
            corner_radius_mm: 0.0,
            neck_diameter_mm: 5.0,
            neck_length_mm: 18.0,
            overall_length_mm: 58.0,
            shank_diameter_mm: 6.0,
            flutes: 4,
        },
    );
    // 8mm Lollipop (R=4, neck D=4 -> r_neck=2 < pre-slot half-width 3.0)
    let lolli_8 = make_tool(
        "lolli_8",
        26.0,
        CutterGeometry::LollipopEndmill {
            diameter_mm: 8.0,
            neck_diameter_mm: 4.0,
            neck_length_mm: 18.0,
            flute_length_mm: CutterGeometry::lollipop_sphere_height_mm(8.0, 4.0),
            overall_length_mm: 58.0,
            shank_diameter_mm: 6.0,
            flutes: 4,
        },
    );
    let tools = vec![flat_6, slot_12, dove_12, lolli_8];

    // Pre-cut through-slot along X in [-10, 50] at Y = 0, Z = -12 (width 6 mm -> Y in [-3, +3], Z in [-12, 0])
    let preslot_chords = vec![SweepChord {
        motion: SweepMotion::Linear {
            p0: DVec3::new(-10.0, 0.0, -12.0),
            p1: DVec3::new(50.0, 0.0, -12.0),
            rotary_deg_0: 0.0,
            rotary_deg_1: 0.0,
        },
        op_idx: 0,
        is_rapid: false,
        profile_idx: 0,
        verify_tol: tol,
    }];

    let mut preslot_td = base_td.clone();
    let _ = preslot_td.sweep_chords(&preslot_chords, &tools, None, false);
    let preslot_vol = preslot_td.compute_volume_mm3();

    // === 1. Horizontal T-Slot with SlotMill at Z_tip = -12.0 (cavity Z in [-12, -8], Y in [-6, +6]) ===
    {
        let tslot_chords = vec![SweepChord {
            motion: SweepMotion::Linear {
                p0: DVec3::new(-10.0, 0.0, -12.0),
                p1: DVec3::new(50.0, 0.0, -12.0),
                rotary_deg_0: 0.0,
                rotary_deg_1: 0.0,
            },
            op_idx: 1,
            is_rapid: false,
            profile_idx: 1,
            verify_tol: tol,
        }];
        let mut cpu =
            CpuExactBackend::new(SimulatedStock::TriDexel(Box::new(preslot_td.clone())), None);
        let mut gpu = WgpuComputeBackend::new(
            std::sync::Arc::clone(&ctx),
            SimulatedStock::TriDexel(Box::new(preslot_td.clone())),
            None,
        );
        let out_cpu = cpu.sweep_batch(&tslot_chords, &tools, true);
        let out_gpu = gpu.sweep_batch(&tslot_chords, &tools, true);
        assert!(
            out_cpu.violations.neck.is_none(),
            "clean T-slot must have zero neck collision on CPU"
        );
        assert!(
            out_gpu.violations.neck.is_none(),
            "clean T-slot must have zero neck collision on GPU"
        );
        assert!(out_cpu.violations.flute.is_none());
        assert!(out_gpu.violations.flute.is_none());

        // Exact undercut removed volume: 2 wings of width (6 - 3) = 3 mm each x 4 mm tall x 40 mm long = 960 mm^3!
        // Discrete ray-center sampling on an axis-aligned 4 mm x 6 mm slot has a ±0.5*pitch/dim
        // Nyquist discretization bound (~4% at ~0.18 mm pitch when slot walls don't align with cell edges).
        let removed_cpu = preslot_vol - cpu.compute_volume_mm3();
        let removed_gpu = preslot_vol - gpu.compute_volume_mm3();
        let expected_removed = 2.0 * 3.0 * 4.0 * 40.0;
        assert!(
            (removed_cpu - expected_removed).abs() / expected_removed < 0.045,
            "T-slot CPU removed vol {removed_cpu:.2} vs exact {expected_removed:.2}"
        );
        assert!(
            (removed_gpu - removed_cpu).abs() / expected_removed < 0.002,
            "T-slot CPU/GPU volume parity: cpu={removed_cpu:.2}, gpu={removed_gpu:.2}"
        );

        // Verify overhanging roof preservation on BOTH CPU & GPU at (X=20, Y=+4.5):
        // Z-ray must have 2 disjoint spans: floor [-18, -12] and intact overhanging roof [-8, 0]!
        let (SimulatedStock::TriDexel(td_cpu), _) = cpu.into_parts() else {
            panic!("expected TriDexel");
        };
        let (SimulatedStock::TriDexel(td_gpu), _) = gpu.into_parts() else {
            panic!("expected TriDexel");
        };
        for (label, td) in [("CPU", &td_cpu), ("GPU", &td_gpu)] {
            let z_plane = td.z_plane();
            let ix = ((20.0 - z_plane.origin_u_mm) / z_plane.du_mm).floor() as usize;
            let iy = ((4.5 - z_plane.origin_v_mm) / z_plane.dv_mm).floor() as usize;
            let spans = z_plane.ray_spans(ix, iy);
            assert_eq!(
                spans.len(),
                2,
                "{label} T-slot overhang at Y=4.5 must have 2 Z-spans (floor + roof), got {spans:?}"
            );
            assert!(
                (spans[0].max_mm - (-12.0)).abs() < 0.05,
                "{label} floor z={}",
                spans[0].max_mm
            );
            assert!(
                (spans[1].min_mm - (-8.0)).abs() < 0.05,
                "{label} roof underside z={}",
                spans[1].min_mm
            );
            assert!(
                (spans[1].max_mm - 0.0).abs() < 0.05,
                "{label} roof top z={}",
                spans[1].max_mm
            );
        }
    }

    // === 2. 60-deg Dovetail Slot at Z_tip = -12.0 (cavity Z in [-12, -7]) ===
    {
        let dove_chords = vec![SweepChord {
            motion: SweepMotion::Linear {
                p0: DVec3::new(-10.0, 0.0, -12.0),
                p1: DVec3::new(50.0, 0.0, -12.0),
                rotary_deg_0: 0.0,
                rotary_deg_1: 0.0,
            },
            op_idx: 2,
            is_rapid: false,
            profile_idx: 2,
            verify_tol: tol,
        }];
        let mut cpu =
            CpuExactBackend::new(SimulatedStock::TriDexel(Box::new(preslot_td.clone())), None);
        let mut gpu = WgpuComputeBackend::new(
            std::sync::Arc::clone(&ctx),
            SimulatedStock::TriDexel(Box::new(preslot_td.clone())),
            None,
        );
        let out_cpu = cpu.sweep_batch(&dove_chords, &tools, true);
        let out_gpu = gpu.sweep_batch(&dove_chords, &tools, true);
        assert!(out_cpu.violations.neck.is_none());
        assert!(out_gpu.violations.neck.is_none());

        // Exact trapezoidal undercut wing area outside Y in [-3, +3]:
        // At dz=0: r=6.0 (wing=3.0); at dz=5: r=6 - 5/sqrt(3)=3.11324865 (wing=0.11324865)
        // Single wing area = 0.5 * (3.0 + 0.11324865) * 5.0 = 7.7831216 mm^2 -> 2 wings * 40 mm = 622.6497 mm^3!
        let tan60 = 3.0_f64.sqrt();
        let wing_top = (6.0 - 5.0 / tan60) - 3.0;
        let expected_removed = 2.0 * 0.5 * (3.0 + wing_top) * 5.0 * 40.0;
        let removed_cpu = preslot_vol - cpu.compute_volume_mm3();
        let removed_gpu = preslot_vol - gpu.compute_volume_mm3();
        assert!(
            (removed_cpu - expected_removed).abs() / expected_removed < 0.045,
            "Dovetail CPU removed vol {removed_cpu:.2} vs exact {expected_removed:.2}"
        );
        assert!(
            (removed_gpu - removed_cpu).abs() / expected_removed < 0.002,
            "Dovetail CPU/GPU parity: cpu={removed_cpu:.2}, gpu={removed_gpu:.2}"
        );

        // Verify exact angled dovetail cross-section width on Y-rays AND roof overhang on Z-rays!
        let (SimulatedStock::TriDexel(td_cpu), _) = cpu.into_parts() else {
            panic!("expected TriDexel");
        };
        let (SimulatedStock::TriDexel(td_gpu), _) = gpu.into_parts() else {
            panic!("expected TriDexel");
        };
        for (label, td) in [("CPU", &td_cpu), ("GPU", &td_gpu)] {
            let y_plane = td.plane(Axis3::Y);
            let ix = ((20.0 - y_plane.origin_u_mm) / y_plane.du_mm).floor() as usize;
            // Sample at Z = -9.5 (dz = 2.5 above tip) -> expected half-width = 6.0 - 2.5/sqrt(3) = 4.5566 mm
            let iz_mid = ((-9.5 - y_plane.origin_v_mm) / y_plane.dv_mm).floor() as usize;
            let pz_actual = y_plane.origin_v_mm + (iz_mid as f64 + 0.5) * y_plane.dv_mm;
            let expected_half_w = 6.0 - (pz_actual - (-12.0)) / tan60;
            let y_spans = y_plane.ray_spans(ix, iz_mid);
            assert_eq!(
                y_spans.len(),
                2,
                "{label} dovetail Y-ray at mid-height must split into 2 walls"
            );
            let actual_half_w = 0.5 * (y_spans[1].min_mm - y_spans[0].max_mm);
            assert!(
                (actual_half_w - expected_half_w).abs() < 0.05,
                "{label} dovetail angled wall half-width at Z={pz_actual:.2}: got {actual_half_w:.3}, expected {expected_half_w:.3}"
            );

            // Above Z = -7.0 (e.g. Z = -4.0), pre-slot roof remains at half-width = 3.0 mm!
            let iz_roof = ((-4.0 - y_plane.origin_v_mm) / y_plane.dv_mm).floor() as usize;
            let y_roof_spans = y_plane.ray_spans(ix, iz_roof);
            assert_eq!(y_roof_spans.len(), 2);
            let roof_half_w = 0.5 * (y_roof_spans[1].min_mm - y_roof_spans[0].max_mm);
            assert!(
                (roof_half_w - 3.0).abs() < 0.05,
                "{label} dovetail roof half-width must remain 3.0 mm, got {roof_half_w:.3}"
            );
        }
    }

    // === 3. Concave Spherical Undercut Groove with LollipopEndmill at Z_tip = -12.0 ===
    {
        let lolli_chords = vec![SweepChord {
            motion: SweepMotion::Linear {
                p0: DVec3::new(-10.0, 0.0, -12.0),
                p1: DVec3::new(50.0, 0.0, -12.0),
                rotary_deg_0: 0.0,
                rotary_deg_1: 0.0,
            },
            op_idx: 3,
            is_rapid: false,
            profile_idx: 3,
            verify_tol: tol,
        }];
        let mut cpu =
            CpuExactBackend::new(SimulatedStock::TriDexel(Box::new(preslot_td.clone())), None);
        let mut gpu = WgpuComputeBackend::new(
            std::sync::Arc::clone(&ctx),
            SimulatedStock::TriDexel(Box::new(preslot_td.clone())),
            None,
        );
        let out_cpu = cpu.sweep_batch(&lolli_chords, &tools, true);
        let out_gpu = gpu.sweep_batch(&lolli_chords, &tools, true);
        assert!(out_cpu.violations.neck.is_none());
        assert!(out_gpu.violations.neck.is_none());

        // Exact circular segment area outside |y| <= 3.0 of circle R=4.0:
        // Two circular caps with chord at y=3.0 (half-angle alpha = acos(3/4)):
        // Each cap area = R^2 * (alpha - sin(alpha)*cos(alpha)) = 16 * (acos(0.75) - 0.75 * sqrt(7)/4)
        let alpha = (0.75_f64).acos();
        let cap_area = 16.0 * (alpha - 0.75 * (1.0 - 0.75 * 0.75_f64).sqrt());
        let expected_removed = 2.0 * cap_area * 40.0;
        let removed_cpu = preslot_vol - cpu.compute_volume_mm3();
        let removed_gpu = preslot_vol - gpu.compute_volume_mm3();
        assert!(
            (removed_cpu - expected_removed).abs() / expected_removed < 0.06,
            "Lollipop CPU removed vol {removed_cpu:.2} vs exact {expected_removed:.2}"
        );
        assert!(
            (removed_gpu - removed_cpu).abs() / expected_removed < 0.005,
            "Lollipop CPU/GPU parity: cpu={removed_cpu:.2}, gpu={removed_gpu:.2}"
        );

        // Verify concave spherical roof preservation at Y = 3.5 (within sphere R=4, outside pre-slot 3.0)
        let (SimulatedStock::TriDexel(td_cpu), _) = cpu.into_parts() else {
            panic!("expected TriDexel");
        };
        let (SimulatedStock::TriDexel(td_gpu), _) = gpu.into_parts() else {
            panic!("expected TriDexel");
        };
        for (label, td) in [("CPU", &td_cpu), ("GPU", &td_gpu)] {
            let z_plane = td.z_plane();
            let ix = ((20.0 - z_plane.origin_u_mm) / z_plane.du_mm).floor() as usize;
            let iy = ((3.5 - z_plane.origin_v_mm) / z_plane.dv_mm).floor() as usize;
            let py_actual = z_plane.origin_v_mm + (iy as f64 + 0.5) * z_plane.dv_mm;
            let half_h = (16.0 - py_actual * py_actual).sqrt();
            let spans = z_plane.ray_spans(ix, iy);
            assert_eq!(
                spans.len(),
                2,
                "{label} Lollipop overhang at Y={py_actual:.2} must have 2 Z-spans"
            );
            assert!((spans[0].max_mm - (-12.0 + 4.0 - half_h)).abs() < 0.05);
            assert!((spans[1].min_mm - (-12.0 + 4.0 + half_h)).abs() < 0.05);
            assert!((spans[1].max_mm - 0.0).abs() < 0.05);
        }
    }

    // === 4. Fault-Injection (A): Vertical plunge of SlotMill / Dovetail into uncut solid roof ===
    for (label, prof_idx) in [("SlotMill", 1usize), ("DovetailCutter", 2usize)] {
        let plunge_chords = vec![SweepChord {
            motion: SweepMotion::Linear {
                p0: DVec3::new(20.0, 0.0, 2.0),
                p1: DVec3::new(20.0, 0.0, -12.0),
                rotary_deg_0: 0.0,
                rotary_deg_1: 0.0,
            },
            op_idx: 4,
            is_rapid: false,
            profile_idx: prof_idx,
            verify_tol: tol,
        }];
        let mut cpu =
            CpuExactBackend::new(SimulatedStock::TriDexel(Box::new(base_td.clone())), None);
        let mut gpu = WgpuComputeBackend::new(
            std::sync::Arc::clone(&ctx),
            SimulatedStock::TriDexel(Box::new(base_td.clone())),
            None,
        );
        let out_cpu = cpu.sweep_batch(&plunge_chords, &tools, true);
        let out_gpu = gpu.sweep_batch(&plunge_chords, &tools, true);
        assert!(
            out_cpu.violations.neck.is_some(),
            "{label} vertical plunge into uncut solid must trigger neck collision on CPU"
        );
        assert!(
            out_gpu.violations.neck.is_some(),
            "{label} vertical plunge into uncut solid must trigger neck collision on GPU"
        );
        let d_cpu = out_cpu.violations.neck.unwrap().0;
        let d_gpu = out_gpu.violations.neck.unwrap().0;
        assert!(
            (d_cpu - d_gpu).abs() < 0.2,
            "{label} vertical plunge neck depth parity: cpu={d_cpu:.3}, gpu={d_gpu:.3}"
        );
    }

    // === 5. Fault-Injection (B): Lateral neck crash into overhanging lip ===
    // Pre-slot opens Y in [-3, +3]; shifting SlotMill (r_neck=2.5) to Y=+2.0 puts neck out to Y=+4.5 (> 3.0)!
    {
        let crash_chords = vec![SweepChord {
            motion: SweepMotion::Linear {
                p0: DVec3::new(5.0, 2.0, -12.0),
                p1: DVec3::new(35.0, 2.0, -12.0),
                rotary_deg_0: 0.0,
                rotary_deg_1: 0.0,
            },
            op_idx: 5,
            is_rapid: false,
            profile_idx: 1,
            verify_tol: tol,
        }];
        let mut cpu =
            CpuExactBackend::new(SimulatedStock::TriDexel(Box::new(preslot_td.clone())), None);
        let mut gpu = WgpuComputeBackend::new(
            std::sync::Arc::clone(&ctx),
            SimulatedStock::TriDexel(Box::new(preslot_td.clone())),
            None,
        );
        let out_cpu = cpu.sweep_batch(&crash_chords, &tools, true);
        let out_gpu = gpu.sweep_batch(&crash_chords, &tools, true);
        assert!(
            out_cpu.violations.neck.is_some(),
            "SlotMill neck ramming overhanging lip must trigger neck violation on CPU"
        );
        assert!(
            out_gpu.violations.neck.is_some(),
            "SlotMill neck ramming overhanging lip must trigger neck violation on GPU"
        );
        let d_cpu = out_cpu.violations.neck.unwrap().0;
        let d_gpu = out_gpu.violations.neck.unwrap().0;
        assert!(
            (d_cpu - d_gpu).abs() < 0.2,
            "Overhang lip neck crash parity: cpu={d_cpu:.3}, gpu={d_gpu:.3}"
        );
    }
}

#[test]
fn gpu_tridexel_rotary_indexed_below_equator_cardinal_and_simultaneous_match_cpu() {
    let Some(ctx) = GpuSimContext::shared_headless() else {
        return;
    };

    let r_stock = 21.0;
    let len = 60.0;
    let stock_spec = StockShapeSpec::Cylinder {
        axis: Axis3::X,
        center_wcs: DVec3::ZERO,
        radius_mm: r_stock,
        min_axial_mm: -0.5 * len,
        max_axial_mm: 0.5 * len,
        aabb_wcs: Aabb3::new(
            DVec3::new(-0.5 * len, -r_stock, -r_stock),
            DVec3::new(0.5 * len, r_stock, r_stock),
        ),
    };
    let rotary = RotaryStockSpec {
        axis: Axis3::X,
        direction_sign: 1.0,
        axis_letter: 'A',
        center_wcs: DVec3::ZERO,
        stock_u_min: -0.5 * len,
        stock_u_max: 0.5 * len,
        stock_outer_radius_mm: r_stock,
        chuck_u_min: -50.0,
        chuck_u_max: -30.0,
        chuck_radius_mm: 32.5,
    };

    let mut td_init =
        chip_stock::TriDexelStock::from_stock_spec(&stock_spec, SimResolution::Standard).unwrap();
    td_init.rotary = Some(rotary);

    let specs = vec![
        make_tool(
            "t_flat_3175",
            28.0,
            CutterGeometry::FlatEndmill {
                diameter_mm: 3.175,
                flute_length_mm: 25.0,
                overall_length_mm: 50.0,
                shank_diameter_mm: 3.175,
                flutes: 1,
            },
        ),
        make_tool(
            "t_ball_4",
            26.0,
            CutterGeometry::BallEndmill {
                diameter_mm: 4.0,
                flute_length_mm: 20.0,
                overall_length_mm: 50.0,
                shank_diameter_mm: 4.0,
                flutes: 2,
            },
        ),
    ];

    let tol = StockVerifyTolerances::default();
    let chords = vec![
        // 1. Indexed A=0° deep off-centerline roughing cut below cylinder centerline (Z = -10.5)
        //    leaving outer rim at |Y| ∈ [18.8, 21.0] intact while cutting clean through bottom.
        SweepChord {
            motion: SweepMotion::Linear {
                p0: DVec3::new(-12.0, -17.15, -10.5),
                p1: DVec3::new(12.0, -17.15, -10.5),
                rotary_deg_0: 0.0,
                rotary_deg_1: 0.0,
            },
            op_idx: 0,
            profile_idx: 0,
            is_rapid: false,
            verify_tol: tol,
        },
        // 2. Cardinal indexed A=90° flat pass
        SweepChord {
            motion: SweepMotion::Linear {
                p0: DVec3::new(-10.0, 0.0, 14.0),
                p1: DVec3::new(10.0, 0.0, 14.0),
                rotary_deg_0: 90.0,
                rotary_deg_1: 90.0,
            },
            op_idx: 1,
            profile_idx: 0,
            is_rapid: false,
            verify_tol: tol,
        },
        // 3. Cardinal indexed A=180° flat pass
        SweepChord {
            motion: SweepMotion::Linear {
                p0: DVec3::new(-10.0, 5.0, 15.0),
                p1: DVec3::new(10.0, 5.0, 15.0),
                rotary_deg_0: 180.0,
                rotary_deg_1: 180.0,
            },
            op_idx: 2,
            profile_idx: 0,
            is_rapid: false,
            verify_tol: tol,
        },
        // 4. Cardinal indexed A=270° flat pass
        SweepChord {
            motion: SweepMotion::Linear {
                p0: DVec3::new(-10.0, 0.0, 15.0),
                p1: DVec3::new(10.0, 0.0, 15.0),
                rotary_deg_0: 270.0,
                rotary_deg_1: 270.0,
            },
            op_idx: 3,
            profile_idx: 0,
            is_rapid: false,
            verify_tol: tol,
        },
        // 5. Non-cardinal indexed A=45° ball endmill pass
        SweepChord {
            motion: SweepMotion::Linear {
                p0: DVec3::new(-8.0, 0.0, 16.0),
                p1: DVec3::new(8.0, 0.0, 16.0),
                rotary_deg_0: 45.0,
                rotary_deg_1: 45.0,
            },
            op_idx: 4,
            profile_idx: 1,
            is_rapid: false,
            verify_tol: tol,
        },
        // 6. Simultaneous 4-axis helical sweep with ball endmill
        SweepChord {
            motion: SweepMotion::Linear {
                p0: DVec3::new(-15.0, 2.0, 17.0),
                p1: DVec3::new(15.0, -2.0, 17.0),
                rotary_deg_0: 0.0,
                rotary_deg_1: 180.0,
            },
            op_idx: 5,
            profile_idx: 1,
            is_rapid: false,
            verify_tol: tol,
        },
        // 7. Deliberate chuck collision fault injection
        SweepChord {
            motion: SweepMotion::Linear {
                p0: DVec3::new(-32.0, 0.0, 20.0),
                p1: DVec3::new(-32.0, 0.0, 20.0),
                rotary_deg_0: 0.0,
                rotary_deg_1: 0.0,
            },
            op_idx: 6,
            profile_idx: 0,
            is_rapid: false,
            verify_tol: tol,
        },
    ];

    let mut cpu_be =
        CpuExactBackend::new(SimulatedStock::TriDexel(Box::new(td_init.clone())), None);
    let mut gpu_be = WgpuComputeBackend::new(
        std::sync::Arc::clone(&ctx),
        SimulatedStock::TriDexel(Box::new(td_init)),
        None,
    );

    let out_cpu = cpu_be.sweep_batch(&chords, &specs, true);
    let out_gpu = gpu_be.sweep_batch(&chords, &specs, true);

    assert!(out_cpu.mutated && out_gpu.mutated);
    assert!(
        out_cpu.violations.holder.is_some() && out_gpu.violations.holder.is_some(),
        "rotary Tri-Dexel must catch chuck collision on both CPU and GPU"
    );

    let v_cpu = cpu_be.compute_volume_mm3();
    let v_gpu = gpu_be.compute_volume_mm3();
    let rel_err = (v_cpu - v_gpu).abs() / v_cpu.max(1.0);
    assert!(
        rel_err < 1e-3,
        "rotary Tri-Dexel CPU vs GPU volume parity mismatch: cpu={v_cpu:.2}, gpu={v_gpu:.2}, rel={rel_err:.6}"
    );

    // Verify the deep A=0° cut at (X=0, Y=-17.15, Z=-10.5) completely cleared the Z-ray
    // through the bottom of the cylinder while preserving the outer uncut rim at Y=-20.0!
    let (SimulatedStock::TriDexel(td_cpu), _) = cpu_be.into_parts() else {
        panic!("expected TriDexel");
    };
    let (SimulatedStock::TriDexel(td_gpu), _) = gpu_be.into_parts() else {
        panic!("expected TriDexel");
    };
    for (label, td) in [("cpu", &td_cpu), ("gpu", &td_gpu)] {
        // At Y=-17.15, cylinder bottom is Z=-sqrt(21^2 - 17.15^2)≈-12.12, so cutting to
        // Z=-10.5 must lower top_z all the way down to -10.5 (below the equator!).
        let z_center = td.sample_top_z(0.0, -17.15);
        assert!(
            z_center.is_some_and(|z| (z - (-10.5)).abs() < 0.05),
            "{label}: deep A=0° cut to Z=-10.5 must remove all material down to -10.5 at Y=-17.15, got top_z={z_center:?}"
        );
        // At Y=-18.4 (inside cutter radius [-18.74, -15.56]), cylinder bottom is Z≈-10.12,
        // so cutting to Z=-10.5 breaks cleanly out the bottom of the cylinder!
        let z_break = td.sample_top_z(0.0, -18.4);
        assert!(
            z_break.is_none(),
            "{label}: deep A=0° cut to Z=-10.5 must break cleanly through cylinder bottom at Y=-18.4, got top_z={z_break:?}"
        );
        let z_rim = td.sample_top_z(0.0, -20.0);
        assert!(
            z_rim.is_some_and(|z| z > 5.0),
            "{label}: outer uncut cylindrical rim at Y=-20.0 must remain intact, got top_z={z_rim:?}"
        );
    }

    // Also verify CylindricalStock's below-centerline angular bounding fix on CPU & GPU:
    // A cutter at (X=0, Y=-5, Z=-15) must remove upper-hemisphere material at θ≈14° (Z>0).
    let cyl_init =
        CylindricalStock::from_stock_spec(&stock_spec, rotary, SimResolution::Standard).unwrap();
    let deep_chord = vec![SweepChord {
        motion: SweepMotion::Linear {
            p0: DVec3::new(-5.0, -5.0, -15.0),
            p1: DVec3::new(5.0, -5.0, -15.0),
            rotary_deg_0: 0.0,
            rotary_deg_1: 0.0,
        },
        op_idx: 0,
        profile_idx: 0,
        is_rapid: false,
        verify_tol: tol,
    }];
    let mut cyl_cpu = CpuExactBackend::new(SimulatedStock::Cylindrical(cyl_init.clone()), None);
    let mut cyl_gpu = WgpuComputeBackend::new(
        std::sync::Arc::clone(&ctx),
        SimulatedStock::Cylindrical(cyl_init),
        None,
    );
    let oc = cyl_cpu.sweep_batch(&deep_chord, &specs, false);
    let og = cyl_gpu.sweep_batch(&deep_chord, &specs, false);
    assert!(oc.mutated && og.mutated);
    let vc = cyl_cpu.compute_volume_mm3();
    let vg = cyl_gpu.compute_volume_mm3();
    assert!(
        vc < std::f64::consts::PI * r_stock * r_stock * len - 200.0,
        "CylindricalStock must remove upper-hemisphere stock when cutter tip is below Z=0 (vc={vc:.1})"
    );
    assert!(
        (vc - vg).abs() / vc.max(1.0) < 1e-3,
        "CylindricalStock below-Z=0 CPU vs GPU parity mismatch: cpu={vc:.2}, gpu={vg:.2}"
    );
}

#[test]
fn gpu_tridexel_mixed_cardinal_and_oriented_single_batch_matches_cpu() {
    let Some(ctx) = GpuSimContext::shared_headless() else {
        return;
    };
    let r_stock = 15.0;
    let half_len = 20.0;
    let rotary = RotaryStockSpec {
        axis: chip_stock::types::Axis3::X,
        center_wcs: DVec3::ZERO,
        direction_sign: 1.0,
        axis_letter: 'A',
        stock_u_min: -half_len,
        stock_u_max: half_len,
        stock_outer_radius_mm: r_stock,
        chuck_u_min: -40.0,
        chuck_u_max: -half_len,
        chuck_radius_mm: 24.0,
    };
    let stock_spec = StockShapeSpec::Cylinder {
        center_wcs: DVec3::ZERO,
        axis: chip_stock::types::Axis3::X,
        radius_mm: r_stock,
        min_axial_mm: -half_len,
        max_axial_mm: half_len,
        aabb_wcs: Aabb3::new(
            DVec3::new(-half_len, -r_stock, -r_stock),
            DVec3::new(half_len, r_stock, r_stock),
        ),
    };
    let mut td_cpu =
        chip_stock::tridexel::TriDexelStock::from_stock_spec(&stock_spec, SimResolution::Standard)
            .unwrap();
    td_cpu.rotary = Some(rotary);
    let td_gpu = td_cpu.clone();

    let tools = vec![make_tool(
        "ball_6",
        22.0,
        CutterGeometry::BallEndmill {
            diameter_mm: 6.0,
            flute_length_mm: 14.0,
            overall_length_mm: 50.0,
            shank_diameter_mm: 6.0,
            flutes: 2,
        },
    )];
    // Single batch interleaving: indexed cardinal (0 deg) -> continuous oriented (0..45 deg)
    // -> indexed cardinal (90 deg) -> continuous oriented (90..135 deg).
    let chords = vec![
        SweepChord {
            motion: SweepMotion::Linear {
                p0: DVec3::new(-12.0, 0.0, 12.0),
                p1: DVec3::new(12.0, 0.0, 12.0),
                rotary_deg_0: 0.0,
                rotary_deg_1: 0.0,
            },
            op_idx: 0,
            is_rapid: false,
            profile_idx: 0,
            verify_tol: StockVerifyTolerances::default(),
        },
        SweepChord {
            motion: SweepMotion::Linear {
                p0: DVec3::new(12.0, 0.0, 12.0),
                p1: DVec3::new(-12.0, 0.0, 12.0),
                rotary_deg_0: 0.0,
                rotary_deg_1: 45.0,
            },
            op_idx: 0,
            is_rapid: false,
            profile_idx: 0,
            verify_tol: StockVerifyTolerances::default(),
        },
        SweepChord {
            motion: SweepMotion::Linear {
                p0: DVec3::new(-12.0, 0.0, 11.5),
                p1: DVec3::new(12.0, 0.0, 11.5),
                rotary_deg_0: 90.0,
                rotary_deg_1: 90.0,
            },
            op_idx: 1,
            is_rapid: false,
            profile_idx: 0,
            verify_tol: StockVerifyTolerances::default(),
        },
        SweepChord {
            motion: SweepMotion::Linear {
                p0: DVec3::new(12.0, 0.0, 11.5),
                p1: DVec3::new(-12.0, 0.0, 11.5),
                rotary_deg_0: 90.0,
                rotary_deg_1: 135.0,
            },
            op_idx: 1,
            is_rapid: false,
            profile_idx: 0,
            verify_tol: StockVerifyTolerances::default(),
        },
    ];

    let mut cpu = CpuExactBackend::new(SimulatedStock::TriDexel(Box::new(td_cpu)), None);
    let mut gpu = WgpuComputeBackend::new(ctx, SimulatedStock::TriDexel(Box::new(td_gpu)), None);
    let out_cpu = cpu.sweep_batch(&chords, &tools, true);
    let out_gpu = gpu.sweep_batch(&chords, &tools, true);
    assert!(out_cpu.mutated && out_gpu.mutated);

    let vol_cpu = cpu.compute_volume_mm3();
    let vol_gpu = gpu.compute_volume_mm3();
    let rel_err = ((vol_gpu - vol_cpu) / vol_cpu.max(1.0)).abs();
    assert!(
        rel_err < 0.005,
        "mixed cardinal+oriented batch GPU volume ({vol_gpu:.2}) must match CPU ({vol_cpu:.2}), rel_err={rel_err:.5}"
    );
}

/// Regression test for Windows release-mode DX12/FXC `tridexel_sweep.wgsl` optimization bugs:
/// verifies multi-chord subtraction on a tilted `StockShapeSpec::OrientedBox` removes positive
/// volume matching CPU `TriDexelStock` across all 3 orthogonal dexel planes.
#[test]
fn gpu_tridexel_oriented_tilted_stock_multi_chord_removal_matches_cpu() {
    let ctx = GpuSimContext::shared_headless().expect("expected wgpu compute adapter");

    // Tilted/yawed 60 x 40 x 20 mm stock block (`StockShapeSpec::OrientedBox`).
    let tilt_z = DVec3::new(0.22, -0.18, 1.0).normalize();
    let yaw_x_hint = DVec3::new(0.97, 0.24, 0.0).normalize();
    let frame = RigidFrame3::from_z_and_x_hint(
        DVec3::new(2.0, -1.5, -10.0),
        tilt_z,
        Some(yaw_x_hint),
        false,
        false,
        0,
    )
    .unwrap();
    let stock_spec = StockShapeSpec::oriented_box(frame, DVec3::new(30.0, 20.0, 10.0));
    let td =
        chip_stock::tridexel::TriDexelStock::from_stock_spec(&stock_spec, SimResolution::Standard)
            .unwrap();
    let initial_vol = td.compute_volume_mm3();
    assert!(
        initial_vol > 45_000.0 && initial_vol < 51_000.0,
        "expected ~48,000 mm^3 oriented box volume, got {initial_vol:.2}"
    );

    let tools = vec![
        make_tool(
            "flat_8",
            28.0,
            CutterGeometry::FlatEndmill {
                diameter_mm: 8.0,
                flute_length_mm: 18.0,
                overall_length_mm: 60.0,
                shank_diameter_mm: 8.0,
                flutes: 3,
            },
        ),
        make_tool(
            "ball_6",
            26.0,
            CutterGeometry::BallEndmill {
                diameter_mm: 6.0,
                flute_length_mm: 14.0,
                overall_length_mm: 55.0,
                shank_diameter_mm: 6.0,
                flutes: 2,
            },
        ),
    ];
    let tol = StockVerifyTolerances::default();
    let mut chords = Vec::new();
    // Multi-pass zig-zag facing across the tilted top surface
    for (pass, y) in [-14.0, -7.0, 0.0, 7.0, 14.0].into_iter().enumerate() {
        let (x0, x1) = if pass % 2 == 0 {
            (-36.0, 36.0)
        } else {
            (36.0, -36.0)
        };
        chords.push(SweepChord {
            motion: SweepMotion::Linear {
                p0: DVec3::new(x0, y, -3.0),
                p1: DVec3::new(x1, y, -3.0),
                rotary_deg_0: 0.0,
                rotary_deg_1: 0.0,
            },
            op_idx: 0,
            is_rapid: false,
            profile_idx: 0,
            verify_tol: tol,
        });
    }
    // Cross-axis ramped pocket + ball-endmill groove (splits spans along X/Y/Z rays)
    chords.push(SweepChord {
        motion: SweepMotion::Linear {
            p0: DVec3::new(-16.0, -12.0, -3.0),
            p1: DVec3::new(16.0, 12.0, -9.5),
            rotary_deg_0: 0.0,
            rotary_deg_1: 0.0,
        },
        op_idx: 1,
        is_rapid: false,
        profile_idx: 0,
        verify_tol: tol,
    });
    chords.push(SweepChord {
        motion: SweepMotion::Linear {
            p0: DVec3::new(-18.0, 8.0, -5.0),
            p1: DVec3::new(18.0, -8.0, -8.5),
            rotary_deg_0: 0.0,
            rotary_deg_1: 0.0,
        },
        op_idx: 2,
        is_rapid: false,
        profile_idx: 1,
        verify_tol: tol,
    });

    let mut cpu = CpuExactBackend::new(SimulatedStock::TriDexel(Box::new(td.clone())), None);
    let mut gpu = WgpuComputeBackend::new(ctx, SimulatedStock::TriDexel(Box::new(td)), None);

    let out_cpu = cpu.sweep_batch(&chords, &tools, true);
    let out_gpu = gpu.sweep_batch(&chords, &tools, true);
    assert!(out_cpu.mutated, "CPU TriDexel sweep must mutate stock");
    assert!(out_gpu.mutated, "GPU TriDexel sweep must mutate stock");

    let vol_cpu = cpu.compute_volume_mm3();
    let vol_gpu = gpu.compute_volume_mm3();
    let removed_cpu = initial_vol - vol_cpu;
    let removed_gpu = initial_vol - vol_gpu;
    assert!(
        removed_cpu > 1_000.0,
        "expected substantial CPU removed volume on tilted stock, got {removed_cpu:.2} mm^3"
    );
    assert!(
        removed_gpu > 1_000.0,
        "expected substantial GPU removed volume on tilted stock (zero indicates shader miscompilation), got {removed_gpu:.2} mm^3"
    );

    let rem_rel_err = (removed_gpu - removed_cpu).abs() / removed_cpu;
    assert!(
        rem_rel_err < 0.005,
        "tilted oriented stock GPU removed volume ({removed_gpu:.2}) must match CPU ({removed_cpu:.2}), rel_err={:.4}%",
        rem_rel_err * 100.0
    );
    let vol_rel_err = (vol_gpu - vol_cpu).abs() / vol_cpu.max(1.0);
    assert!(
        vol_rel_err < 0.002,
        "tilted oriented stock GPU remaining volume ({vol_gpu:.2}) must match CPU ({vol_cpu:.2}), rel_err={:.4}%",
        vol_rel_err * 100.0
    );
}
