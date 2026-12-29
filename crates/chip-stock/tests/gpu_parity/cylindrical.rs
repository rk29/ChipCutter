use chip_math::{Aabb3, DVec3};
use chip_stock::gpu::*;
use chip_stock::{
    Axis3, CpuExactBackend, CylindricalStock, RotaryStockSpec, SimResolution, SimStockBackend,
    SimulatedStock, StockShapeSpec, StockVerifyTolerances, SweepChord, SweepMotion,
};

use super::all_seven_tools;

#[test]
fn gpu_cylindrical_rotary_and_fault_injection_match_cpu_within_tolerance() {
    let ctx = GpuSimContext::shared_headless().expect("expected Vulkan/wgpu compute adapter");
    let rotary = RotaryStockSpec {
        axis: Axis3::X,
        direction_sign: 1.0,
        axis_letter: 'A',
        center_wcs: DVec3::ZERO,
        stock_u_min: -40.0,
        stock_u_max: 40.0,
        stock_outer_radius_mm: 22.0,
        chuck_u_min: -55.0,
        chuck_u_max: -38.0,
        chuck_radius_mm: 32.5,
    };
    let stock_spec = StockShapeSpec::Cylinder {
        axis: Axis3::X,
        center_wcs: DVec3::ZERO,
        radius_mm: 22.0,
        min_axial_mm: -40.0,
        max_axial_mm: 40.0,
        aabb_wcs: Aabb3::new(
            DVec3::new(-40.0, -22.0, -22.0),
            DVec3::new(40.0, 22.0, 22.0),
        ),
    };
    let mut cyl =
        CylindricalStock::from_stock_spec(&stock_spec, rotary, SimResolution::Standard).unwrap();
    // Set target cylinder radius at 15.0 mm
    cyl.r_target.fill(15.0_f32);

    let tools = all_seven_tools();
    let tol = StockVerifyTolerances::default();
    let chords = vec![
        // Turning spiral (flat endmill, 360° wrap)
        SweepChord {
            motion: SweepMotion::Linear {
                p0: DVec3::new(-15.0, 0.0, 18.0),
                p1: DVec3::new(10.0, 0.0, 18.0),
                rotary_deg_0: 0.0,
                rotary_deg_1: 360.0,
            },
            op_idx: 0,
            is_rapid: false,
            profile_idx: 0,
            verify_tol: tol,
        },
        // Off-centerline simultaneous 4-axis helical flute (ball endmill)
        SweepChord {
            motion: SweepMotion::Linear {
                p0: DVec3::new(-10.0, 7.0, 15.5),
                p1: DVec3::new(15.0, 7.0, 15.5),
                rotary_deg_0: 15.0,
                rotary_deg_1: 120.0,
            },
            op_idx: 1,
            is_rapid: false,
            profile_idx: 1,
            verify_tol: tol,
        },
        // Rapid crash + target gouge (r < 15.0)
        SweepChord {
            motion: SweepMotion::Linear {
                p0: DVec3::new(20.0, 0.0, 25.0),
                p1: DVec3::new(20.0, 0.0, 12.0),
                rotary_deg_0: 180.0,
                rotary_deg_1: 180.0,
            },
            op_idx: 2,
            is_rapid: true,
            profile_idx: 0,
            verify_tol: tol,
        },
        // Chuck keep-out violation
        SweepChord {
            motion: SweepMotion::Linear {
                p0: DVec3::new(-42.0, 0.0, 25.0),
                p1: DVec3::new(-42.0, 0.0, 20.0),
                rotary_deg_0: 0.0,
                rotary_deg_1: 0.0,
            },
            op_idx: 3,
            is_rapid: false,
            profile_idx: 0,
            verify_tol: tol,
        },
    ];

    let mut cpu = CpuExactBackend::new(SimulatedStock::Cylindrical(cyl.clone()), None);
    let mut gpu = WgpuComputeBackend::new(ctx, SimulatedStock::Cylindrical(cyl), None);

    let out_cpu = cpu.sweep_batch(&chords, &tools, true);
    let out_gpu = gpu.sweep_batch(&chords, &tools, true);
    assert_eq!(out_cpu.mutated, out_gpu.mutated);

    assert!(out_cpu.violations.rapid.is_some());
    assert!(out_gpu.violations.rapid.is_some());
    assert!(out_cpu.violations.gouge.is_some());
    assert!(out_gpu.violations.gouge.is_some());
    assert!(out_cpu.violations.holder.is_some());
    assert!(out_gpu.violations.holder.is_some());

    let vol_cpu = cpu.compute_volume_mm3();
    let vol_gpu = gpu.compute_volume_mm3();
    let vol_rel_err = (vol_gpu - vol_cpu).abs() / vol_cpu.max(1.0);
    assert!(
        vol_rel_err < 0.001,
        "Cylindrical volume parity failed: cpu={vol_cpu:.4}, gpu={vol_gpu:.4}, rel_err={:.5}%",
        vol_rel_err * 100.0
    );

    let (SimulatedStock::Cylindrical(cyl_cpu), _) = cpu.into_parts() else {
        panic!("expected cylindrical");
    };
    let (SimulatedStock::Cylindrical(cyl_gpu), _) = gpu.into_parts() else {
        panic!("expected cylindrical");
    };

    let mut max_delta = 0.0_f64;
    let mut worst = (0usize, 0usize, 0.0_f32, 0.0_f32, 0u32, 0u32);
    let mut diff_gt_5um = 0usize;
    for idx in 0..cyl_cpu.r_stock.len() {
        let rc = cyl_cpu.r_stock[idx];
        let rg = cyl_gpu.r_stock[idx];
        let d = (f64::from(rg) - f64::from(rc)).abs();
        if d > 5e-3 {
            diff_gt_5um += 1;
        }
        if d > max_delta {
            max_delta = d;
            worst = (
                idx / cyl_cpu.ntheta,
                idx % cyl_cpu.ntheta,
                rc,
                rg,
                cyl_cpu.last_op_idx[idx],
                cyl_gpu.last_op_idx[idx],
            );
        }
    }
    assert!(
        max_delta <= 5e-3,
        "Cylindrical max cell delta {max_delta:.6} mm exceeded 5e-3 mm ({diff_gt_5um} cells > 5um) at (iu={}, it={}): cpu={} (op {}), gpu={} (op {})",
        worst.0,
        worst.1,
        worst.2,
        worst.4,
        worst.3,
        worst.5
    );
}
