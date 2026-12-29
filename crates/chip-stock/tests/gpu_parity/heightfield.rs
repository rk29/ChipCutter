use std::f64::consts::PI;

use chip_math::{Aabb3, DVec2, DVec3};
use chip_stock::gpu::*;
use chip_stock::{
    CpuExactBackend, HeightfieldStock, SimResolution, SimStockBackend, SimulatedStock,
    StockShapeSpec, StockVerifyTolerances, SweepChord, SweepMotion,
};
use chip_tools::CutterGeometry;

use super::{all_seven_tools, make_tool};

#[test]
fn gpu_heightfield_all_seven_cutters_match_cpu_within_tolerance() {
    let ctx = GpuSimContext::shared_headless().expect("expected Vulkan/wgpu compute adapter");
    let stock_spec = StockShapeSpec::Box {
        aabb_wcs: Aabb3::new(DVec3::new(0.0, 0.0, -15.0), DVec3::new(100.0, 80.0, 0.0)),
    };
    let hf = HeightfieldStock::from_stock_spec(&stock_spec, SimResolution::Standard).unwrap();
    let tools = all_seven_tools();
    let tol = StockVerifyTolerances::default();

    let chords = vec![
        // 0: Flat sloped 3D ramp (checks v0.14.1 interval fix #15)
        SweepChord {
            motion: SweepMotion::Linear {
                p0: DVec3::new(10.0, 12.0, -1.0),
                p1: DVec3::new(28.0, 20.0, -6.5),
                rotary_deg_0: 0.0,
                rotary_deg_1: 0.0,
            },
            op_idx: 0,
            is_rapid: false,
            profile_idx: 0,
            verify_tol: tol,
        },
        // 0b: Flat closed-form PlanarArcXY
        SweepChord {
            motion: SweepMotion::PlanarArcXY {
                start: DVec3::new(35.0, 15.0, -4.0),
                end: DVec3::new(25.0, 25.0, -4.0),
                center_xy: DVec2::new(25.0, 15.0),
                radius_mm: 10.0,
                a0_rad: 0.0,
                signed_sweep_rad: PI * 0.5,
                rotary_deg_0: 0.0,
                rotary_deg_1: 0.0,
            },
            op_idx: 0,
            is_rapid: false,
            profile_idx: 0,
            verify_tol: tol,
        },
        // 1: Ball sloped 3D ramp
        SweepChord {
            motion: SweepMotion::Linear {
                p0: DVec3::new(45.0, 12.0, -2.0),
                p1: DVec3::new(62.0, 24.0, -7.0),
                rotary_deg_0: 0.0,
                rotary_deg_1: 0.0,
            },
            op_idx: 1,
            is_rapid: false,
            profile_idx: 1,
            verify_tol: tol,
        },
        // 2: BullNose horizontal + ramp
        SweepChord {
            motion: SweepMotion::Linear {
                p0: DVec3::new(72.0, 14.0, -3.5),
                p1: DVec3::new(88.0, 24.0, -6.0),
                rotary_deg_0: 0.0,
                rotary_deg_1: 0.0,
            },
            op_idx: 2,
            is_rapid: false,
            profile_idx: 2,
            verify_tol: tol,
        },
        // 3: V-Bit / ChamferMill sloped corner climb (closed-form conical t*)
        SweepChord {
            motion: SweepMotion::Linear {
                p0: DVec3::new(12.0, 42.0, -4.8),
                p1: DVec3::new(30.0, 52.0, -0.5),
                rotary_deg_0: 0.0,
                rotary_deg_1: 0.0,
            },
            op_idx: 3,
            is_rapid: false,
            profile_idx: 3,
            verify_tol: tol,
        },
        // 4: TwistDrill through-hole (z_cut <= z_bottom -> -inf empty cells!)
        SweepChord {
            motion: SweepMotion::Linear {
                p0: DVec3::new(48.0, 50.0, 2.0),
                p1: DVec3::new(48.0, 50.0, -18.0),
                rotary_deg_0: 0.0,
                rotary_deg_1: 0.0,
            },
            op_idx: 4,
            is_rapid: false,
            profile_idx: 4,
            verify_tol: tol,
        },
        // 5: FaceMill skim pass
        SweepChord {
            motion: SweepMotion::Linear {
                p0: DVec3::new(62.0, 62.0, -1.8),
                p1: DVec3::new(86.0, 62.0, -1.8),
                rotary_deg_0: 0.0,
                rotary_deg_1: 0.0,
            },
            op_idx: 5,
            is_rapid: false,
            profile_idx: 5,
            verify_tol: tol,
        },
        // 6: ThreadMill sweep
        SweepChord {
            motion: SweepMotion::Linear {
                p0: DVec3::new(18.0, 66.0, -8.0),
                p1: DVec3::new(28.0, 66.0, -6.75),
                rotary_deg_0: 0.0,
                rotary_deg_1: 0.0,
            },
            op_idx: 6,
            is_rapid: false,
            profile_idx: 6,
            verify_tol: tol,
        },
    ];

    let mut cpu = CpuExactBackend::new(SimulatedStock::Heightfield(hf.clone()), None);
    let mut gpu = WgpuComputeBackend::new(ctx, SimulatedStock::Heightfield(hf), None);
    assert!(gpu.backend_info().is_gpu);

    let cp0 = gpu.capture_checkpoint(0);
    let out_cpu = cpu.sweep_batch(&chords, &tools, true);
    let out_gpu = gpu.sweep_batch(&chords, &tools, true);
    assert_eq!(out_cpu.mutated, out_gpu.mutated);

    let vol_cpu = cpu.compute_volume_mm3();
    let vol_gpu = gpu.compute_volume_mm3();
    let vol_rel_err = (vol_gpu - vol_cpu).abs() / vol_cpu.max(1.0);
    assert!(
        vol_rel_err < 0.0005,
        "Heightfield volume parity failed: cpu={vol_cpu:.4}, gpu={vol_gpu:.4}, rel_err={:.5}%",
        vol_rel_err * 100.0
    );

    let (SimulatedStock::Heightfield(hf_cpu), _) = cpu.into_parts() else {
        panic!("expected heightfield");
    };

    // Test checkpoint restore + re-sweep parity on GPU before consuming
    gpu.reset_from_checkpoint(&cp0);
    let _ = gpu.sweep_batch(&chords, &tools, true);
    let (SimulatedStock::Heightfield(hf_gpu), _) = gpu.into_parts() else {
        panic!("expected heightfield");
    };

    let mut max_delta = 0.0_f64;
    let mut through_count_cpu = 0usize;
    let mut through_count_gpu = 0usize;
    for idx in 0..hf_cpu.z_stock.len() {
        let zc = hf_cpu.z_stock[idx];
        let zg = hf_gpu.z_stock[idx];
        if !zc.is_finite() {
            through_count_cpu += 1;
        }
        if !zg.is_finite() {
            through_count_gpu += 1;
        }
        assert_eq!(
            zc.is_finite(),
            zg.is_finite(),
            "Through-drill empty-cell mismatch at cell {idx}: cpu={zc}, gpu={zg}"
        );
        if zc.is_finite() {
            let d = (f64::from(zg) - f64::from(zc)).abs();
            max_delta = max_delta.max(d);
        }
    }
    assert!(
        through_count_cpu > 50,
        "expected through-drilled empty cells"
    );
    assert_eq!(through_count_cpu, through_count_gpu);
    assert!(
        max_delta <= 2e-3,
        "Heightfield max cell delta {max_delta:.6} mm exceeded 2e-3 mm"
    );
}

#[test]
fn gpu_heightfield_fault_injection_matches_cpu_rules_1_to_4_and_neck() {
    let ctx = GpuSimContext::shared_headless().expect("expected Vulkan/wgpu compute adapter");
    let stock_spec = StockShapeSpec::Box {
        aabb_wcs: Aabb3::new(DVec3::new(0.0, 0.0, -30.0), DVec3::new(80.0, 80.0, 0.0)),
    };
    let mut hf = HeightfieldStock::from_stock_spec(&stock_spec, SimResolution::Standard).unwrap();
    // Flat target plane at Z = -5.0 WCS (stock-local Z = 25.0)
    let target_local = hf.z_wcs_to_local(-5.0);
    hf.z_target.fill(target_local);

    // Short-flute / short-stickout flat endmill to trigger flute rub + holder collision
    let short_flat = make_tool(
        "short_flat",
        12.0,
        CutterGeometry::FlatEndmill {
            diameter_mm: 6.0,
            flute_length_mm: 6.0,
            overall_length_mm: 40.0,
            shank_diameter_mm: 6.0,
            flutes: 2,
        },
    );
    // ThreadMill for relieved-neck collision
    let tm = make_tool(
        "tm",
        22.0,
        CutterGeometry::ThreadMill {
            diameter_mm: 6.0,
            neck_diameter_mm: 3.5,
            neck_length_mm: 16.0,
            pitch_mm: 1.0,
            teeth_count: 1,
            thread_angle_deg: 60.0,
            flute_length_mm: 3.0,
            overall_length_mm: 50.0,
            shank_diameter_mm: 6.0,
            flutes: 3,
        },
    );
    let tools = vec![short_flat, tm];
    let tol = StockVerifyTolerances::default();

    let chords = vec![
        // Rapid crash + target gouge + flute rub + holder collision at Z = -18 (stickout=12 -> holder Z=-6 < 0)
        SweepChord {
            motion: SweepMotion::Linear {
                p0: DVec3::new(20.0, 20.0, -18.0),
                p1: DVec3::new(35.0, 20.0, -18.0),
                rotary_deg_0: 0.0,
                rotary_deg_1: 0.0,
            },
            op_idx: 0,
            is_rapid: true,
            profile_idx: 0,
            verify_tol: tol,
        },
        // Non-rapid ThreadMill deep cut triggering relieved-neck collision
        SweepChord {
            motion: SweepMotion::Linear {
                p0: DVec3::new(55.0, 55.0, -10.0),
                p1: DVec3::new(62.0, 55.0, -10.0),
                rotary_deg_0: 0.0,
                rotary_deg_1: 0.0,
            },
            op_idx: 1,
            is_rapid: false,
            profile_idx: 1,
            verify_tol: tol,
        },
    ];

    let mut cpu = CpuExactBackend::new(SimulatedStock::Heightfield(hf.clone()), None);
    let mut gpu = WgpuComputeBackend::new(ctx, SimulatedStock::Heightfield(hf), None);

    let out_cpu = cpu.sweep_batch(&chords, &tools, true);
    let out_gpu = gpu.sweep_batch(&chords, &tools, true);

    for (name, c, g) in [
        ("rapid", out_cpu.violations.rapid, out_gpu.violations.rapid),
        ("gouge", out_cpu.violations.gouge, out_gpu.violations.gouge),
        ("flute", out_cpu.violations.flute, out_gpu.violations.flute),
        ("neck", out_cpu.violations.neck, out_gpu.violations.neck),
        (
            "holder",
            out_cpu.violations.holder,
            out_gpu.violations.holder,
        ),
    ] {
        let (dc, _) = c.unwrap_or_else(|| panic!("CPU should detect {name} violation"));
        let (dg, _) = g.unwrap_or_else(|| panic!("GPU should detect {name} violation"));
        assert!(
            (dg - dc).abs() <= 2e-3,
            "{name} violation depth mismatch: cpu={dc:.5}, gpu={dg:.5}"
        );
    }
}
