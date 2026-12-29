use std::f64::consts::PI;

use chip_math::{Aabb3, DVec2, DVec3};
use chip_stock::gpu::*;
use chip_stock::{
    Axis3, CpuExactBackend, SimResolution, SimStockBackend, SimulatedStock,
    StockCheckpointSnapshot, StockShapeSpec, StockVerifyTolerances, SweepChord, SweepMotion,
};
use chip_tools::CutterGeometry;

use super::{all_seven_tools, make_box_trimesh, make_tool};

#[test]
fn gpu_tridexel_box_and_cylinder_analytical_volumes_across_all_3_axes() {
    let ctx = GpuSimContext::shared_headless().expect("expected Vulkan/wgpu compute adapter");
    let box_spec = StockShapeSpec::Box {
        aabb_wcs: Aabb3::new(DVec3::new(0.0, 0.0, -20.0), DVec3::new(80.0, 60.0, 0.0)),
    };
    let td_box =
        chip_stock::tridexel::TriDexelStock::from_stock_spec(&box_spec, SimResolution::Standard)
            .unwrap();
    let expected_box = 80.0 * 60.0 * 20.0;
    let gpu_box = WgpuComputeBackend::new(
        std::sync::Arc::clone(&ctx),
        SimulatedStock::TriDexel(Box::new(td_box)),
        None,
    );
    assert!(gpu_box.backend_info().is_gpu);
    let vol_gpu = gpu_box.compute_volume_mm3();
    assert!(
        (vol_gpu - expected_box).abs() / expected_box < 1e-4,
        "GPU TriDexel box volume mismatch: gpu={vol_gpu:.3} vs expected={expected_box:.3}"
    );

    let r = 20.0;
    let len = 80.0;
    let expected_cyl = PI * r * r * len;
    for cyl_axis in Axis3::ALL {
        let aabb = match cyl_axis {
            Axis3::X => Aabb3::new(DVec3::new(-40.0, -r, -r), DVec3::new(40.0, r, r)),
            Axis3::Y => Aabb3::new(DVec3::new(-r, -40.0, -r), DVec3::new(r, 40.0, r)),
            Axis3::Z => Aabb3::new(DVec3::new(-r, -r, -40.0), DVec3::new(r, r, 40.0)),
        };
        let cyl_spec = StockShapeSpec::Cylinder {
            axis: cyl_axis,
            center_wcs: DVec3::ZERO,
            radius_mm: r,
            min_axial_mm: -40.0,
            max_axial_mm: 40.0,
            aabb_wcs: aabb,
        };
        let td_cyl = chip_stock::tridexel::TriDexelStock::from_stock_spec(
            &cyl_spec,
            SimResolution::Standard,
        )
        .unwrap();
        let vol_cpu = td_cyl.compute_volume_mm3();
        let gpu_cyl = WgpuComputeBackend::new(
            std::sync::Arc::clone(&ctx),
            SimulatedStock::TriDexel(Box::new(td_cyl)),
            None,
        );
        let vol_gpu = gpu_cyl.compute_volume_mm3();
        assert!(
            (vol_gpu - expected_cyl).abs() / expected_cyl < 0.005,
            "GPU TriDexel {cyl_axis:?} cylinder analytical err: gpu={vol_gpu:.2}, exp={expected_cyl:.2}"
        );
        assert!(
            (vol_gpu - vol_cpu).abs() / vol_cpu < 1e-4,
            "GPU vs CPU TriDexel {cyl_axis:?} cylinder volume mismatch: gpu={vol_gpu:.2}, cpu={vol_cpu:.2}"
        );
    }
}

#[test]
fn gpu_tridexel_all_seven_cutters_and_fault_injection_match_cpu() {
    let ctx = GpuSimContext::shared_headless().expect("expected Vulkan/wgpu compute adapter");
    let stock_aabb = Aabb3::new(DVec3::new(0.0, 0.0, -25.0), DVec3::new(100.0, 80.0, 0.0));
    let target_aabb = Aabb3::new(DVec3::new(5.0, 5.0, -22.0), DVec3::new(95.0, 75.0, -8.0));
    let stock_spec = StockShapeSpec::Box {
        aabb_wcs: stock_aabb,
    };
    let td =
        chip_stock::tridexel::TriDexelStock::from_stock_spec(&stock_spec, SimResolution::Standard)
            .unwrap();
    let target_mesh = make_box_trimesh(target_aabb.min, target_aabb.max);
    let raw_tris: Vec<[DVec3; 3]> = (0..target_mesh.len())
        .filter_map(|i| target_mesh.triangle_vertices(i).map(|(a, b, c)| [a, b, c]))
        .collect();
    let target_td =
        chip_stock::tridexel::TriDexelStock::from_target_geometry(&raw_tris, &raw_tris, &[], &td);

    let mut tools = all_seven_tools();
    // Add short-flute flat endmill (idx 7) for flute + holder collision fault injection
    tools.push(make_tool(
        "short_flat",
        10.0,
        CutterGeometry::FlatEndmill {
            diameter_mm: 6.0,
            flute_length_mm: 5.0,
            overall_length_mm: 40.0,
            shank_diameter_mm: 6.0,
            flutes: 2,
        },
    ));
    let tol = StockVerifyTolerances::default();

    let chords = vec![
        // 0: Flat sloped ramp
        SweepChord {
            motion: SweepMotion::Linear {
                p0: DVec3::new(10.0, 12.0, -1.0),
                p1: DVec3::new(28.0, 20.0, -6.0),
                rotary_deg_0: 0.0,
                rotary_deg_1: 0.0,
            },
            op_idx: 0,
            is_rapid: false,
            profile_idx: 0,
            verify_tol: tol,
        },
        // 0b: Flat PlanarArcXY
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
        // 1: Ball sloped ramp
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
        // 2: BullNose ramp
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
        // 3: Chamfer / V-Bit sloped climb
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
        // 4: TwistDrill through-hole
        SweepChord {
            motion: SweepMotion::Linear {
                p0: DVec3::new(48.0, 50.0, 2.0),
                p1: DVec3::new(48.0, 50.0, -26.0),
                rotary_deg_0: 0.0,
                rotary_deg_1: 0.0,
            },
            op_idx: 4,
            is_rapid: false,
            profile_idx: 4,
            verify_tol: tol,
        },
        // 5: FaceMill skim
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
        // 6: Multi-form ThreadMill deep cut triggering relieved-neck collision
        SweepChord {
            motion: SweepMotion::Linear {
                p0: DVec3::new(18.0, 66.0, -14.0),
                p1: DVec3::new(28.0, 66.0, -12.75),
                rotary_deg_0: 0.0,
                rotary_deg_1: 0.0,
            },
            op_idx: 6,
            is_rapid: false,
            profile_idx: 6,
            verify_tol: tol,
        },
        // 7: Short flat rapid crash + target gouge + holder crash + non-rapid flute rub
        SweepChord {
            motion: SweepMotion::Linear {
                p0: DVec3::new(70.0, 42.0, -15.0),
                p1: DVec3::new(82.0, 42.0, -15.0),
                rotary_deg_0: 0.0,
                rotary_deg_1: 0.0,
            },
            op_idx: 7,
            is_rapid: true,
            profile_idx: 7,
            verify_tol: tol,
        },
        SweepChord {
            motion: SweepMotion::Linear {
                p0: DVec3::new(70.0, 48.0, -15.0),
                p1: DVec3::new(82.0, 48.0, -15.0),
                rotary_deg_0: 0.0,
                rotary_deg_1: 0.0,
            },
            op_idx: 7,
            is_rapid: false,
            profile_idx: 7,
            verify_tol: tol,
        },
    ];

    let initial_vol = td.compute_volume_mm3();
    let mut cpu = CpuExactBackend::new(
        SimulatedStock::TriDexel(Box::new(td.clone())),
        Some(target_td.clone()),
    );
    let mut gpu =
        WgpuComputeBackend::new(ctx, SimulatedStock::TriDexel(Box::new(td)), Some(target_td));

    let cp0 = gpu.capture_checkpoint(0);
    let out_cpu = cpu.sweep_batch(&chords, &tools, true);
    let out_gpu = gpu.sweep_batch(&chords, &tools, true);
    assert_eq!(out_cpu.mutated, out_gpu.mutated);

    // Rules 1-4 + relieved neck must match between CPU and GPU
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
            (dg - dc).abs() <= 5e-3,
            "TriDexel {name} violation depth mismatch: cpu={dc:.5}, gpu={dg:.5}"
        );
    }

    // Volume parity < 0.1%
    let vol_cpu = cpu.compute_volume_mm3();
    let vol_gpu = gpu.compute_volume_mm3();
    let vol_rel_err = (vol_gpu - vol_cpu).abs() / vol_cpu.max(1.0);
    assert!(
        vol_rel_err < 0.001,
        "TriDexel volume parity failed: cpu={vol_cpu:.3}, gpu={vol_gpu:.3}, rel_err={:.4}%",
        vol_rel_err * 100.0
    );

    // GPU vs CPU StockErrorReport parity (RMS & MAE within 0.005 mm)
    let rep_cpu = cpu
        .compute_error_report(initial_vol, 0.05, Vec::new())
        .unwrap();
    let rep_gpu = gpu
        .compute_error_report(initial_vol, 0.05, Vec::new())
        .unwrap();
    assert!(
        (rep_gpu.rms_error_mm - rep_cpu.rms_error_mm).abs() < 0.005,
        "TriDexel RMS mismatch: cpu={:.5}, gpu={:.5}",
        rep_cpu.rms_error_mm,
        rep_gpu.rms_error_mm
    );
    assert!(
        (rep_gpu.mean_abs_error_mm - rep_cpu.mean_abs_error_mm).abs() < 0.005,
        "TriDexel MAE mismatch: cpu={:.5}, gpu={:.5}",
        rep_cpu.mean_abs_error_mm,
        rep_gpu.mean_abs_error_mm
    );
    assert!(
        (rep_gpu.in_tolerance_surface_pct - rep_cpu.in_tolerance_surface_pct).abs() < 0.5,
        "TriDexel in_tol mismatch: cpu={:.2}%, gpu={:.2}%",
        rep_cpu.in_tolerance_surface_pct,
        rep_gpu.in_tolerance_surface_pct
    );
    assert!(
        (rep_gpu.max_excess_mm - rep_cpu.max_excess_mm).abs() < 0.01,
        "TriDexel max_excess mismatch: cpu={:.4}, gpu={:.4}",
        rep_cpu.max_excess_mm,
        rep_gpu.max_excess_mm
    );
    assert!(
        (rep_gpu.max_gouge_mm - rep_cpu.max_gouge_mm).abs() < 0.01,
        "TriDexel max_gouge mismatch: cpu={:.4}, gpu={:.4}",
        rep_cpu.max_gouge_mm,
        rep_gpu.max_gouge_mm
    );

    // Verify checkpoint reset + re-sweep yields identical volume
    gpu.reset_from_checkpoint(&cp0);
    let _ = gpu.sweep_batch(&chords, &tools, true);
    let vol_gpu_reswept = gpu.compute_volume_mm3();
    assert!(
        (vol_gpu_reswept - vol_gpu).abs() < 1e-2,
        "TriDexel checkpoint restore mismatch: before={vol_gpu:.3}, after={vol_gpu_reswept:.3}"
    );
}

#[test]
fn gpu_tridexel_overflow_safety_valve_six_stacked_grooves_and_migration_back() {
    let ctx = GpuSimContext::shared_headless().expect("expected Vulkan/wgpu compute adapter");
    let stock_aabb = Aabb3::new(DVec3::new(0.0, 0.0, 0.0), DVec3::new(24.0, 24.0, 24.0));
    let td = chip_stock::tridexel::TriDexelStock::from_stock_spec(
        &StockShapeSpec::Box {
            aabb_wcs: stock_aabb,
        },
        SimResolution::Standard,
    )
    .unwrap();

    // 6-tooth multi-form ThreadMill (teeth_count = 6) carves 6 stacked annular grooves in a
    // single undercut zone -> interior rays split into 7 disjoint Z-spans (> K = 4)!
    let six_tooth_tm = make_tool(
        "tm_6tooth",
        26.0,
        CutterGeometry::ThreadMill {
            diameter_mm: 8.0,
            neck_diameter_mm: 2.0,
            neck_length_mm: 22.0,
            pitch_mm: 2.5,
            teeth_count: 6,
            thread_angle_deg: 60.0,
            flute_length_mm: 15.0,
            overall_length_mm: 60.0,
            shank_diameter_mm: 6.0,
            flutes: 3,
        },
    );
    // Clearing flat endmill to merge/clear the stacked grooves back to <= K = 4 spans
    let clear_flat = make_tool(
        "clear_flat",
        30.0,
        CutterGeometry::FlatEndmill {
            diameter_mm: 14.0,
            flute_length_mm: 26.0,
            overall_length_mm: 60.0,
            shank_diameter_mm: 10.0,
            flutes: 4,
        },
    );
    let tools = vec![six_tooth_tm, clear_flat];
    let tol = StockVerifyTolerances::default();

    // Sweep 6-tooth ThreadMill horizontally across center at Z = 3.0 -> teeth span Z in [3..18],
    // leaving solid material below Z=3 and above Z=18, plus 5 ridges between the 6 grooves -> 7 spans!
    let groove_chords = vec![SweepChord {
        motion: SweepMotion::Linear {
            p0: DVec3::new(8.0, 12.0, 3.0),
            p1: DVec3::new(16.0, 12.0, 3.0),
            rotary_deg_0: 0.0,
            rotary_deg_1: 0.0,
        },
        op_idx: 0,
        is_rapid: false,
        profile_idx: 0,
        verify_tol: tol,
    }];

    let mut cpu = CpuExactBackend::new(SimulatedStock::TriDexel(Box::new(td.clone())), None);
    let mut gpu = WgpuComputeBackend::new(ctx, SimulatedStock::TriDexel(Box::new(td)), None);

    let _ = cpu.sweep_batch(&groove_chords, &tools, false);
    let _ = gpu.sweep_batch(&groove_chords, &tools, false);

    let vol_cpu_ov = cpu.compute_volume_mm3();
    let vol_gpu_ov = gpu.compute_volume_mm3();
    let rel_err_ov = (vol_gpu_ov - vol_cpu_ov).abs() / vol_cpu_ov.max(1.0);
    assert!(
        rel_err_ov < 0.0005,
        "Overflow 7-span volume parity failed: cpu={vol_cpu_ov:.3}, gpu={vol_gpu_ov:.3}, rel_err={:.5}%",
        rel_err_ov * 100.0
    );

    // Inspect checkpoint snapshot to verify overflow_ray_count > 0 and exact 7-span rays on GPU!
    let cp_ov = gpu.capture_checkpoint(1);
    let StockCheckpointSnapshot::TriDexel { stock: td_ov, .. } = &cp_ov else {
        panic!("expected TriDexel checkpoint");
    };
    let z_ov_count = td_ov.z_plane().overflow_ray_count();
    assert!(
        z_ov_count > 20,
        "expected > 20 overflow Z-rays (> K = 4 spans), got {z_ov_count}"
    );
    let max_spans = td_ov
        .z_plane()
        .overflow
        .values()
        .map(Vec::len)
        .max()
        .unwrap_or(0);
    assert_eq!(
        max_spans, 7,
        "6 stacked grooves must produce exact 7-span rays with zero dropped spans"
    );

    // Now sweep clearing flat endmill across the entire grooved zone -> shrinks all overflow
    // rays from 7 spans down to <= 2 spans, cleanly migrating them BACK into GPU inline slots!
    let merge_chords = vec![SweepChord {
        motion: SweepMotion::Linear {
            p0: DVec3::new(6.0, 12.0, 2.0),
            p1: DVec3::new(18.0, 12.0, 2.0),
            rotary_deg_0: 0.0,
            rotary_deg_1: 0.0,
        },
        op_idx: 1,
        is_rapid: false,
        profile_idx: 1,
        verify_tol: tol,
    }];
    let _ = cpu.sweep_batch(&merge_chords, &tools, false);
    let _ = gpu.sweep_batch(&merge_chords, &tools, false);

    let vol_cpu_after = cpu.compute_volume_mm3();
    let vol_gpu_after = gpu.compute_volume_mm3();
    let rel_err_after = (vol_gpu_after - vol_cpu_after).abs() / vol_cpu_after.max(1.0);
    assert!(
        rel_err_after < 0.0005,
        "Post-migration volume parity failed: cpu={vol_cpu_after:.3}, gpu={vol_gpu_after:.3}"
    );

    let (SimulatedStock::TriDexel(final_td_gpu), _) = gpu.into_parts() else {
        panic!("expected TriDexel");
    };
    assert_eq!(
        final_td_gpu.z_plane().overflow_ray_count(),
        0,
        "all overflow rays must cleanly migrate back to GPU inline pool once <= K spans"
    );
}

#[test]
fn gpu_shared_headless_isolates_gl_contexts_per_thread_and_runs_concurrent_tridexel_safely() {
    let Some(main_ctx) = GpuSimContext::shared_headless() else {
        return;
    };
    let is_gl = main_ctx.adapter_info().backend_api == "Gl";
    let main_ptr = std::sync::Arc::as_ptr(&main_ctx) as usize;

    let worker_count = 3usize;
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(worker_count));
    let handles: Vec<_> = (0..worker_count)
        .map(|idx| {
            let barrier = std::sync::Arc::clone(&barrier);
            std::thread::spawn(move || {
                let ctx = GpuSimContext::shared_headless()
                    .expect("worker expected headless compute context");

                let stock_spec = StockShapeSpec::Box {
                    aabb_wcs: Aabb3::new(
                        DVec3::new(0.0, 0.0, -12.0),
                        DVec3::new(40.0, 30.0, 0.0),
                    ),
                };
                let td = chip_stock::tridexel::TriDexelStock::from_stock_spec(
                    &stock_spec,
                    SimResolution::Standard,
                )
                .unwrap();
                let initial_vol = td.compute_volume_mm3();
                let tools = vec![make_tool(
                    "flat_6",
                    20.0,
                    CutterGeometry::FlatEndmill {
                        diameter_mm: 6.0,
                        flute_length_mm: 14.0,
                        overall_length_mm: 50.0,
                        shank_diameter_mm: 6.0,
                        flutes: 3,
                    },
                )];
                let chords = vec![SweepChord {
                    motion: SweepMotion::Linear {
                        p0: DVec3::new(8.0, 15.0, -4.0),
                        p1: DVec3::new(32.0, 15.0, -4.0),
                        rotary_deg_0: 0.0,
                        rotary_deg_1: 0.0,
                    },
                    op_idx: 0,
                    is_rapid: false,
                    profile_idx: 0,
                    verify_tol: StockVerifyTolerances::default(),
                }];

                // Align all worker threads so GLES contexts execute buffer creation,
                // compute sweeps, and readbacks simultaneously.
                barrier.wait();
                let mut gpu = WgpuComputeBackend::new(
                    std::sync::Arc::clone(&ctx),
                    SimulatedStock::TriDexel(Box::new(td)),
                    None,
                );
                let out = gpu.sweep_batch(&chords, &tools, true);
                assert!(out.mutated);
                let final_vol = gpu.compute_volume_mm3();
                assert!(
                    final_vol < initial_vol - 400.0,
                    "worker {idx} expected material removal (initial={initial_vol:.1}, final={final_vol:.1})"
                );
                std::sync::Arc::as_ptr(&ctx) as usize
            })
        })
        .collect();

    let worker_ptrs: Vec<usize> = handles
        .into_iter()
        .map(|h| h.join().expect("worker thread must not panic"))
        .collect();

    if is_gl {
        let unique: std::collections::HashSet<usize> = worker_ptrs
            .iter()
            .copied()
            .chain(std::iter::once(main_ptr))
            .collect();
        assert_eq!(
            unique.len(),
            worker_count + 1,
            "Backend::Gl must hand out distinct pooled GpuSimContexts to concurrent callers to avoid wgpu-hal adapter context lock timeouts"
        );

        // After worker contexts are dropped, repeated sequential checkouts must reuse idle
        // pooled contexts rather than allocating a fresh GL context on every call.
        let mut sequential_ptrs = std::collections::HashSet::new();
        for _ in 0..6 {
            let reused = GpuSimContext::shared_headless().expect("reused pooled GL context");
            sequential_ptrs.insert(std::sync::Arc::as_ptr(&reused) as usize);
        }
        assert!(
            sequential_ptrs.len() < 6,
            "idle pooled GL contexts should be reused across sequential calls (saw {} distinct contexts in 6 calls)",
            sequential_ptrs.len()
        );
    } else {
        for ptr in worker_ptrs {
            assert_eq!(
                ptr, main_ptr,
                "non-GL headless backends must share a single process-wide GpuSimContext"
            );
        }
    }
}

#[test]
fn gpu_tridexel_coplanar_vertical_retract_matches_cpu_with_zero_false_rapid() {
    let ctx = GpuSimContext::shared_headless().expect("expected Vulkan/wgpu compute adapter");
    // 180 x 84 x 12 mm stock at Standard resolution: place the stepdown floor on an exact
    // horizontal dexel ray plane `pz = td_cpu.y_plane().center_v(k)`.
    let stock_spec = StockShapeSpec::Box {
        aabb_wcs: Aabb3::new(DVec3::new(-90.0, -42.0, -12.0), DVec3::new(90.0, 42.0, 0.0)),
    };
    let td_cpu =
        chip_stock::tridexel::TriDexelStock::from_stock_spec(&stock_spec, SimResolution::Standard)
            .unwrap();
    let k = td_cpu.nz() / 2;
    let pz = td_cpu.y_plane().center_v(k);
    assert!((td_cpu.x_plane().center_v(k) - pz).abs() < 1e-12);
    let td_gpu = td_cpu.clone();

    let tools = vec![make_tool(
        "flat_6",
        24.0,
        CutterGeometry::FlatEndmill {
            diameter_mm: 6.0,
            flute_length_mm: 18.0,
            overall_length_mm: 55.0,
            shank_diameter_mm: 6.0,
            flutes: 3,
        },
    )];
    let tol = StockVerifyTolerances::default();

    let safe_chords = vec![
        SweepChord {
            motion: SweepMotion::Linear {
                p0: DVec3::new(1.4, 38.0, 5.0),
                p1: DVec3::new(1.4, 38.0, pz),
                rotary_deg_0: 0.0,
                rotary_deg_1: 0.0,
            },
            op_idx: 0,
            is_rapid: false,
            profile_idx: 0,
            verify_tol: tol,
        },
        SweepChord {
            motion: SweepMotion::Linear {
                p0: DVec3::new(1.4, 38.0, pz),
                p1: DVec3::new(2.9, 39.5, pz),
                rotary_deg_0: 0.0,
                rotary_deg_1: 0.0,
            },
            op_idx: 0,
            is_rapid: false,
            profile_idx: 0,
            verify_tol: tol,
        },
        SweepChord {
            motion: SweepMotion::Linear {
                p0: DVec3::new(2.9, 39.5, pz),
                p1: DVec3::new(2.9, 39.5, 5.0),
                rotary_deg_0: 0.0,
                rotary_deg_1: 0.0,
            },
            op_idx: 0,
            is_rapid: true,
            profile_idx: 0,
            verify_tol: tol,
        },
    ];

    let mut cpu = CpuExactBackend::new(SimulatedStock::TriDexel(Box::new(td_cpu)), None);
    let mut gpu = WgpuComputeBackend::new(ctx, SimulatedStock::TriDexel(Box::new(td_gpu)), None);
    let out_cpu = cpu.sweep_batch(&safe_chords, &tools, true);
    let out_gpu = gpu.sweep_batch(&safe_chords, &tools, true);
    assert!(
        out_cpu.violations.rapid.is_none(),
        "CPU Tri-Dexel must not report rapid crash on coplanar vertical retract: {:?}",
        out_cpu.violations.rapid
    );
    assert!(
        out_gpu.violations.rapid.is_none(),
        "GPU Tri-Dexel must not report rapid crash on coplanar vertical retract: {:?}",
        out_gpu.violations.rapid
    );

    // Genuine rapid plunge into uncut stock must still trigger on both CPU and GPU.
    let crash_chords = vec![SweepChord {
        motion: SweepMotion::Linear {
            p0: DVec3::new(20.0, 0.0, 5.0),
            p1: DVec3::new(20.0, 0.0, pz - 1.0),
            rotary_deg_0: 0.0,
            rotary_deg_1: 0.0,
        },
        op_idx: 0,
        is_rapid: true,
        profile_idx: 0,
        verify_tol: tol,
    }];
    let crash_cpu = cpu.sweep_batch(&crash_chords, &tools, true);
    let crash_gpu = gpu.sweep_batch(&crash_chords, &tools, true);
    assert!(
        crash_cpu
            .violations
            .rapid
            .is_some_and(|(excess, _)| excess > 1.0),
        "CPU Tri-Dexel must still detect genuine rapid plunge"
    );
    assert!(
        crash_gpu
            .violations
            .rapid
            .is_some_and(|(excess, _)| excess > 1.0),
        "GPU Tri-Dexel must still detect genuine rapid plunge"
    );
}

#[test]
fn gpu_tridexel_adaptive_thin_plaque_vcarve_sweep_matches_cpu() {
    let ctx = GpuSimContext::shared_headless().expect("expected Vulkan/wgpu compute adapter");
    let stock_spec = StockShapeSpec::Box {
        aabb_wcs: Aabb3::new(DVec3::new(-90.0, -42.0, -12.0), DVec3::new(90.0, 42.0, 0.0)),
    };
    let td_cpu =
        chip_stock::tridexel::TriDexelStock::from_stock_spec(&stock_spec, SimResolution::Standard)
            .unwrap();
    // Adaptive Standard plaque should have > 2x finer pitch than legacy 160x75x11
    assert!(td_cpu.nx() > 300 && td_cpu.ny() > 150 && td_cpu.nz() >= 20);
    assert!(td_cpu.dx_mm() < 0.55 && td_cpu.dy_mm() < 0.55 && td_cpu.dz_mm() < 0.55);
    let td_gpu = td_cpu.clone();

    let tools = vec![make_tool(
        "vbit_60",
        22.0,
        CutterGeometry::ChamferMill {
            diameter_mm: 6.0,
            tip_diameter_mm: 0.2,
            included_angle_deg: 60.0,
            flute_length_mm: 14.0,
            overall_length_mm: 50.0,
            shank_diameter_mm: 6.0,
            flutes: 2,
        },
    )];
    let tol = StockVerifyTolerances::default();

    // Fine 11mm-tall V-carve letter-like strokes at -1.5 mm depth
    let chords = vec![
        SweepChord {
            motion: SweepMotion::Linear {
                p0: DVec3::new(-30.0, -5.0, 2.0),
                p1: DVec3::new(-30.0, -5.0, -1.5),
                rotary_deg_0: 0.0,
                rotary_deg_1: 0.0,
            },
            op_idx: 0,
            is_rapid: false,
            profile_idx: 0,
            verify_tol: tol,
        },
        SweepChord {
            motion: SweepMotion::Linear {
                p0: DVec3::new(-30.0, -5.0, -1.5),
                p1: DVec3::new(-24.0, 5.0, -1.5),
                rotary_deg_0: 0.0,
                rotary_deg_1: 0.0,
            },
            op_idx: 0,
            is_rapid: false,
            profile_idx: 0,
            verify_tol: tol,
        },
        SweepChord {
            motion: SweepMotion::Linear {
                p0: DVec3::new(-24.0, 5.0, -1.5),
                p1: DVec3::new(-18.0, -5.0, -1.5),
                rotary_deg_0: 0.0,
                rotary_deg_1: 0.0,
            },
            op_idx: 0,
            is_rapid: false,
            profile_idx: 0,
            verify_tol: tol,
        },
        SweepChord {
            motion: SweepMotion::Linear {
                p0: DVec3::new(-18.0, -5.0, -1.5),
                p1: DVec3::new(-18.0, -5.0, 2.0),
                rotary_deg_0: 0.0,
                rotary_deg_1: 0.0,
            },
            op_idx: 0,
            is_rapid: true,
            profile_idx: 0,
            verify_tol: tol,
        },
    ];

    let mut cpu = CpuExactBackend::new(SimulatedStock::TriDexel(Box::new(td_cpu)), None);
    let mut gpu = WgpuComputeBackend::new(ctx, SimulatedStock::TriDexel(Box::new(td_gpu)), None);
    let out_cpu = cpu.sweep_batch(&chords, &tools, true);
    let out_gpu = gpu.sweep_batch(&chords, &tools, true);

    assert!(out_cpu.violations.rapid.is_none());
    assert!(out_gpu.violations.rapid.is_none());

    let vol_cpu = cpu.compute_volume_mm3();
    let vol_gpu = gpu.compute_volume_mm3();
    let initial_vol = 180.0 * 84.0 * 12.0;
    let rem_cpu = initial_vol - vol_cpu;
    let rem_gpu = initial_vol - vol_gpu;
    assert!(rem_cpu > 10.0, "expected material removed, got {rem_cpu}");
    let rel_err = (rem_gpu - rem_cpu).abs() / rem_cpu.max(1.0);
    assert!(
        rel_err < 0.01,
        "adaptive thin plaque GPU removed volume ({rem_gpu:.2}) must match CPU ({rem_cpu:.2}), rel_err={rel_err:.5}"
    );
}

#[test]
fn gpu_tridexel_coplanar_horizontal_floor_and_ceiling_target_matches_cpu() {
    let ctx = GpuSimContext::shared_headless().expect("expected Vulkan/wgpu compute adapter");
    // 100 x 80 x 20 mm stock at Standard adaptive resolution has odd nz (51), placing ray layer
    // k = nz / 2 at Z = -10.000000 mm exactly coplanar with a horizontal floor or overhang ceiling.
    let stock_aabb = Aabb3::new(DVec3::new(0.0, 0.0, -20.0), DVec3::new(100.0, 80.0, 0.0));
    let template = chip_stock::tridexel::TriDexelStock::from_stock_spec(
        &StockShapeSpec::Box {
            aabb_wcs: stock_aabb,
        },
        SimResolution::Standard,
    )
    .unwrap();
    let k = template.nz() / 2;
    let pz = template.y_plane().center_v(k);
    assert!((pz - (-10.0)).abs() < 1e-12);

    // 1. Coplanar floor slab Z ∈ [-20, -10] (normal +Z at Z = -10.0): must be SOLID at iv = k.
    let floor_mesh = make_box_trimesh(DVec3::new(0.0, 0.0, -20.0), DVec3::new(100.0, 80.0, -10.0));
    let floor_tris: Vec<[DVec3; 3]> = floor_mesh
        .triangles
        .iter()
        .map(|t| {
            [
                floor_mesh.vertices[t.indices[0] as usize],
                floor_mesh.vertices[t.indices[1] as usize],
                floor_mesh.vertices[t.indices[2] as usize],
            ]
        })
        .collect();
    let floor_cpu = chip_stock::tridexel::TriDexelStock::from_target_geometry(
        &floor_tris,
        &floor_tris,
        &[],
        &template,
    );
    let floor_gpu = ctx.rasterize_tridexel_target_mesh(&template, &floor_mesh);

    let ray_len = |plane: &chip_stock::tridexel::DexelPlane, iu: usize, iv: usize| -> f64 {
        plane.ray_spans(iu, iv).iter().map(|s| s.len_mm()).sum()
    };

    for (label, target) in [("CPU", &floor_cpu), ("GPU", &floor_gpu)] {
        let x_solid = (0..target.x_plane().nu)
            .filter(|&iu| ray_len(target.x_plane(), iu, k) > 99.0)
            .count();
        let y_solid = (0..target.y_plane().nu)
            .filter(|&iu| ray_len(target.y_plane(), iu, k) > 79.0)
            .count();
        assert_eq!(
            x_solid,
            target.x_plane().nu,
            "{label} coplanar floor Z=-10.0 must be SOLID on all X-rays"
        );
        assert_eq!(
            y_solid,
            target.y_plane().nu,
            "{label} coplanar floor Z=-10.0 must be SOLID on all Y-rays"
        );
    }

    // 2. Coplanar ceiling slab Z ∈ [-10, 0] (normal -Z at Z = -10.0): must be AIR at iv = k.
    let ceil_mesh = make_box_trimesh(DVec3::new(0.0, 0.0, -10.0), DVec3::new(100.0, 80.0, 0.0));
    let ceil_tris: Vec<[DVec3; 3]> = ceil_mesh
        .triangles
        .iter()
        .map(|t| {
            [
                ceil_mesh.vertices[t.indices[0] as usize],
                ceil_mesh.vertices[t.indices[1] as usize],
                ceil_mesh.vertices[t.indices[2] as usize],
            ]
        })
        .collect();
    let ceil_cpu = chip_stock::tridexel::TriDexelStock::from_target_geometry(
        &ceil_tris,
        &ceil_tris,
        &[],
        &template,
    );
    let ceil_gpu = ctx.rasterize_tridexel_target_mesh(&template, &ceil_mesh);

    for (label, target) in [("CPU", &ceil_cpu), ("GPU", &ceil_gpu)] {
        let x_air = (0..target.x_plane().nu)
            .filter(|&iu| ray_len(target.x_plane(), iu, k) <= 1e-6)
            .count();
        let y_air = (0..target.y_plane().nu)
            .filter(|&iu| ray_len(target.y_plane(), iu, k) <= 1e-6)
            .count();
        assert_eq!(
            x_air,
            target.x_plane().nu,
            "{label} coplanar ceiling Z=-10.0 must be AIR on all X-rays"
        );
        assert_eq!(
            y_air,
            target.y_plane().nu,
            "{label} coplanar ceiling Z=-10.0 must be AIR on all Y-rays"
        );
    }
}
