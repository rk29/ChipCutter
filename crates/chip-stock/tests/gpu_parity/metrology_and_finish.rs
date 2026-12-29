use chip_math::{Aabb3, DVec3};
use chip_stock::gpu::*;
use chip_stock::{
    Axis3, CpuExactBackend, CylindricalStock, HeightfieldStock, RotaryStockSpec, SimResolution,
    SimStockBackend, SimulatedStock, StockShapeSpec, StockVerifyTolerances, SweepChord,
    SweepMotion,
};

use super::{all_seven_tools, make_box_trimesh, make_cylinder_trimesh_x};

#[test]
fn gpu_bvh_target_rasterization_and_closest_point_match_cpu() {
    let ctx = GpuSimContext::shared_headless().expect("expected Vulkan/wgpu compute adapter");

    // 1. Tri-Dexel GPU BVH voxelization vs CPU `from_target_geometry`
    let stock_aabb = Aabb3::new(DVec3::new(0.0, 0.0, -15.0), DVec3::new(50.0, 40.0, 0.0));
    let target_aabb = Aabb3::new(DVec3::new(5.0, 5.0, -12.0), DVec3::new(45.0, 35.0, -2.0));
    let box_mesh = make_box_trimesh(target_aabb.min, target_aabb.max);
    let raw_tris: Vec<[DVec3; 3]> = (0..box_mesh.len())
        .filter_map(|i| box_mesh.triangle_vertices(i).map(|(a, b, c)| [a, b, c]))
        .collect();

    let td_template = chip_stock::tridexel::TriDexelStock::from_stock_spec(
        &StockShapeSpec::Box {
            aabb_wcs: stock_aabb,
        },
        SimResolution::Standard,
    )
    .unwrap();
    let td_cpu = chip_stock::tridexel::TriDexelStock::from_target_geometry(
        &raw_tris,
        &raw_tris,
        &[],
        &td_template,
    );
    let td_gpu = ctx.rasterize_tridexel_target_mesh(&td_template, &box_mesh);
    let vol_expected = 40.0 * 30.0 * 10.0;
    let vol_cpu = td_cpu.compute_volume_mm3();
    let vol_gpu = td_gpu.compute_volume_mm3();
    assert!(
        (vol_gpu - vol_expected).abs() / vol_expected < 0.01,
        "GPU BVH TriDexel vol={vol_gpu:.2} vs analytical={vol_expected:.2}"
    );
    assert!(
        (vol_gpu - vol_cpu).abs() / vol_cpu < 0.005,
        "GPU vs CPU BVH TriDexel vol mismatch: gpu={vol_gpu:.2}, cpu={vol_cpu:.2}"
    );

    // 2. Cylindrical GPU BVH inward radial raycast vs CPU `rasterize_target_mesh`
    let rotary = RotaryStockSpec {
        axis: Axis3::X,
        direction_sign: 1.0,
        axis_letter: 'A',
        center_wcs: DVec3::ZERO,
        stock_u_min: -30.0,
        stock_u_max: 30.0,
        stock_outer_radius_mm: 22.0,
        chuck_u_min: -45.0,
        chuck_u_max: -30.0,
        chuck_radius_mm: 30.0,
    };
    let cyl_spec = StockShapeSpec::Cylinder {
        axis: Axis3::X,
        center_wcs: DVec3::ZERO,
        radius_mm: 22.0,
        min_axial_mm: -30.0,
        max_axial_mm: 30.0,
        aabb_wcs: Aabb3::new(
            DVec3::new(-30.0, -22.0, -22.0),
            DVec3::new(30.0, 22.0, 22.0),
        ),
    };
    let cyl_mesh = make_cylinder_trimesh_x(-20.0, 20.0, 15.0, 48);
    let mut cyl_cpu =
        CylindricalStock::from_stock_spec(&cyl_spec, rotary, SimResolution::Standard).unwrap();
    let mut cyl_gpu = cyl_cpu.clone();
    cyl_cpu.rasterize_target_mesh(&cyl_mesh);
    ctx.rasterize_cylindrical_target_mesh(&mut cyl_gpu, &cyl_mesh);

    let mut cyl_max_diff = 0.0_f64;
    let mut cyl_hits_both = 0usize;
    let mut cyl_hit_mismatch = 0usize;
    for (a, b) in cyl_cpu.r_target.iter().zip(cyl_gpu.r_target.iter()) {
        if (*a >= 0.0) != (*b >= 0.0) {
            cyl_hit_mismatch += 1;
        } else if *a >= 0.0 {
            cyl_hits_both += 1;
            cyl_max_diff = cyl_max_diff.max((f64::from(*a) - f64::from(*b)).abs());
        }
    }
    assert!(cyl_hits_both > 50_000);
    assert!(
        (cyl_hit_mismatch as f64) / (cyl_cpu.r_target.len() as f64) < 0.002,
        "GPU vs CPU BVH Cylindrical hit/miss mismatch too high: {cyl_hit_mismatch} / {}",
        cyl_cpu.r_target.len()
    );
    assert!(
        cyl_max_diff < 2e-3,
        "GPU BVH Cylindrical r_target max diff {cyl_max_diff:.6} mm > 2e-3 mm"
    );

    // 3. Heightfield GPU BVH top-down raycast vs CPU `rasterize_target`
    let mut hf_cpu = HeightfieldStock::from_stock_spec(
        &StockShapeSpec::Box {
            aabb_wcs: stock_aabb,
        },
        SimResolution::Standard,
    )
    .unwrap();
    let mut hf_gpu = hf_cpu.clone();
    let target_tris: Vec<chip_stock::types::TargetTriangle> = raw_tris
        .iter()
        .map(|&v| chip_stock::types::TargetTriangle {
            v,
            analytic_plane: None,
        })
        .collect();
    hf_cpu.rasterize_target(&[], &target_tris);
    ctx.rasterize_heightfield_target_mesh(&mut hf_gpu, &box_mesh);

    let mut hf_matches = 0usize;
    let mut hf_max_diff = 0.0_f64;
    for (a, b) in hf_cpu.z_target.iter().zip(hf_gpu.z_target.iter()) {
        if a.is_finite() && b.is_finite() {
            hf_matches += 1;
            hf_max_diff = hf_max_diff.max((f64::from(*a) - f64::from(*b)).abs());
        }
    }
    assert!(hf_matches > 10_000);
    assert!(
        hf_max_diff < 2e-3,
        "GPU BVH Heightfield z_target max diff {hf_max_diff:.6} mm > 2e-3 mm"
    );

    // 4. GPU point-to-mesh closest-point distance vs CPU `TriMesh3D::closest_point`
    let queries = vec![
        DVec3::new(0.0, 20.0, -7.0),  // 5 mm outside -X face
        DVec3::new(25.0, 20.0, 3.0),  // 5 mm above +Z face
        DVec3::new(50.0, 40.0, 0.0),  // outside corner
        DVec3::new(25.0, 20.0, -7.0), // interior point
        DVec3::new(15.0, 15.0, -2.0), // on +Z face (dist = 0)
    ];
    let gpu_closest = ctx.query_mesh_closest_points(&box_mesh, &queries);
    for (q, g_res) in queries.iter().zip(gpu_closest.iter()) {
        let c_hit = box_mesh.closest_point(*q).unwrap();
        let (g_pt, g_dist) = g_res.expect("expected GPU closest point hit");
        assert!(
            (g_dist - c_hit.distance).abs() < 1e-3,
            "closest distance mismatch at {q:?}: cpu={:.5}, gpu={:.5}",
            c_hit.distance,
            g_dist
        );
        assert!(
            (g_pt - c_hit.point).length() < 1e-3,
            "closest point mismatch at {q:?}: cpu={:?}, gpu={:?}",
            c_hit.point,
            g_pt
        );
    }
}

#[test]
fn gpu_parallel_reduction_error_report_and_quick_summary_match_cpu_all_three_engines() {
    let ctx = GpuSimContext::shared_headless().expect("expected Vulkan/wgpu compute adapter");
    let tools = all_seven_tools();
    let tol = StockVerifyTolerances::default();

    // === 1. Heightfield GPU vs CPU metrology ===
    {
        let stock_aabb = Aabb3::new(DVec3::new(0.0, 0.0, -15.0), DVec3::new(60.0, 60.0, 0.0));
        let mut hf = HeightfieldStock::from_stock_spec(
            &StockShapeSpec::Box {
                aabb_wcs: stock_aabb,
            },
            SimResolution::Standard,
        )
        .unwrap();
        let target_mesh =
            make_box_trimesh(DVec3::new(5.0, 5.0, -15.0), DVec3::new(55.0, 55.0, -4.0));
        ctx.rasterize_heightfield_target_mesh(&mut hf, &target_mesh);
        let init_vol = hf.compute_volume_mm3();

        // Cut with both excess (uncut areas) and a deliberate 1.5 mm gouge down to Z = -5.5
        let chords = vec![
            SweepChord {
                motion: SweepMotion::Linear {
                    p0: DVec3::new(10.0, 20.0, -3.5),
                    p1: DVec3::new(50.0, 20.0, -3.5),
                    rotary_deg_0: 0.0,
                    rotary_deg_1: 0.0,
                },
                op_idx: 0,
                is_rapid: false,
                profile_idx: 5,
                verify_tol: tol,
            },
            SweepChord {
                motion: SweepMotion::Linear {
                    p0: DVec3::new(20.0, 40.0, -5.5),
                    p1: DVec3::new(40.0, 40.0, -5.5),
                    rotary_deg_0: 0.0,
                    rotary_deg_1: 0.0,
                },
                op_idx: 1,
                is_rapid: false,
                profile_idx: 0,
                verify_tol: tol,
            },
        ];
        let mut cpu = CpuExactBackend::new(SimulatedStock::Heightfield(hf.clone()), None);
        let mut gpu = WgpuComputeBackend::new(
            std::sync::Arc::clone(&ctx),
            SimulatedStock::Heightfield(hf),
            None,
        );
        let _ = cpu.sweep_batch(&chords, &tools, false);
        let _ = gpu.sweep_batch(&chords, &tools, false);

        let (ce, cg, crms) = cpu.compute_quick_error_summary().unwrap();
        let (ge, gg, grms) = gpu.compute_quick_error_summary().unwrap();
        assert!((ge - ce).abs() / ce.max(1.0) < 0.002);
        assert!((gg - cg).abs() / cg.max(1.0) < 0.005);
        assert!((grms - crms).abs() < 0.005);

        let rc = cpu
            .compute_error_report(init_vol, 0.05, Vec::new())
            .unwrap();
        let rg = gpu
            .compute_error_report(init_vol, 0.05, Vec::new())
            .unwrap();
        assert!((rg.rms_error_mm - rc.rms_error_mm).abs() < 0.005);
        assert!((rg.mean_abs_error_mm - rc.mean_abs_error_mm).abs() < 0.005);
        assert!((rg.mean_signed_error_mm - rc.mean_signed_error_mm).abs() < 0.005);
        assert!((rg.max_excess_mm - rc.max_excess_mm).abs() < 0.005);
        assert!((rg.max_gouge_mm - rc.max_gouge_mm).abs() < 0.005);
        assert!((rg.in_tolerance_surface_pct - rc.in_tolerance_surface_pct).abs() < 0.2);
    }

    // === 2. Cylindrical GPU vs CPU metrology ===
    {
        let rotary = RotaryStockSpec {
            axis: Axis3::X,
            direction_sign: 1.0,
            axis_letter: 'A',
            center_wcs: DVec3::ZERO,
            stock_u_min: -30.0,
            stock_u_max: 30.0,
            stock_outer_radius_mm: 20.0,
            chuck_u_min: -45.0,
            chuck_u_max: -30.0,
            chuck_radius_mm: 30.0,
        };
        let cyl_spec = StockShapeSpec::Cylinder {
            axis: Axis3::X,
            center_wcs: DVec3::ZERO,
            radius_mm: 20.0,
            min_axial_mm: -30.0,
            max_axial_mm: 30.0,
            aabb_wcs: Aabb3::new(
                DVec3::new(-30.0, -20.0, -20.0),
                DVec3::new(30.0, 20.0, 20.0),
            ),
        };
        let mut cyl =
            CylindricalStock::from_stock_spec(&cyl_spec, rotary, SimResolution::Standard).unwrap();
        cyl.r_target.fill(16.0);
        let init_vol = cyl.current_volume_mm3();

        let chords = vec![
            SweepChord {
                motion: SweepMotion::Linear {
                    p0: DVec3::new(-15.0, 0.0, 17.0),
                    p1: DVec3::new(5.0, 0.0, 17.0),
                    rotary_deg_0: 0.0,
                    rotary_deg_1: 360.0,
                },
                op_idx: 0,
                is_rapid: false,
                profile_idx: 0,
                verify_tol: tol,
            },
            SweepChord {
                motion: SweepMotion::Linear {
                    p0: DVec3::new(10.0, 0.0, 14.5),
                    p1: DVec3::new(18.0, 0.0, 14.5),
                    rotary_deg_0: 0.0,
                    rotary_deg_1: 180.0,
                },
                op_idx: 1,
                is_rapid: false,
                profile_idx: 0,
                verify_tol: tol,
            },
        ];
        let mut cpu = CpuExactBackend::new(SimulatedStock::Cylindrical(cyl.clone()), None);
        let mut gpu = WgpuComputeBackend::new(
            std::sync::Arc::clone(&ctx),
            SimulatedStock::Cylindrical(cyl),
            None,
        );
        let _ = cpu.sweep_batch(&chords, &tools, false);
        let _ = gpu.sweep_batch(&chords, &tools, false);

        let (ce, cg, crms) = cpu.compute_quick_error_summary().unwrap();
        let (ge, gg, grms) = gpu.compute_quick_error_summary().unwrap();
        assert!((ge - ce).abs() / ce.max(1.0) < 0.005);
        assert!((gg - cg).abs() / cg.max(1.0) < 0.01);
        assert!((grms - crms).abs() < 0.005);

        let rc = cpu
            .compute_error_report(init_vol, 0.05, Vec::new())
            .unwrap();
        let rg = gpu
            .compute_error_report(init_vol, 0.05, Vec::new())
            .unwrap();
        assert!((rg.rms_error_mm - rc.rms_error_mm).abs() < 0.005);
        assert!((rg.mean_abs_error_mm - rc.mean_abs_error_mm).abs() < 0.005);
        assert!((rg.max_excess_mm - rc.max_excess_mm).abs() < 0.005);
        assert!((rg.max_gouge_mm - rc.max_gouge_mm).abs() < 0.005);
        assert!((rg.in_tolerance_surface_pct - rc.in_tolerance_surface_pct).abs() < 0.2);
    }

    // === 3. Tri-Dexel GPU vs CPU metrology (including rasterize_target_mesh_gpu) ===
    {
        let stock_aabb = Aabb3::new(DVec3::ZERO, DVec3::new(42.0, 32.0, 12.0));
        let target_mesh = make_box_trimesh(DVec3::splat(1.0), DVec3::new(41.0, 31.0, 11.0));
        let td = chip_stock::tridexel::TriDexelStock::from_stock_spec(
            &StockShapeSpec::Box {
                aabb_wcs: stock_aabb,
            },
            SimResolution::Standard,
        )
        .unwrap();
        let init_vol = td.compute_volume_mm3();

        let mut gpu = WgpuComputeBackend::new(
            std::sync::Arc::clone(&ctx),
            SimulatedStock::TriDexel(Box::new(td.clone())),
            None,
        );
        gpu.rasterize_target_mesh_gpu(&target_mesh);
        let target_for_cpu = ctx.rasterize_tridexel_target_mesh(&td, &target_mesh);
        let cpu =
            CpuExactBackend::new(SimulatedStock::TriDexel(Box::new(td)), Some(target_for_cpu));

        let rc = cpu
            .compute_error_report(init_vol, 0.05, Vec::new())
            .unwrap();
        let rg = gpu
            .compute_error_report(init_vol, 0.05, Vec::new())
            .unwrap();
        assert!(
            (rg.rms_error_mm - rc.rms_error_mm).abs() < 0.005,
            "TriDexel uniform-offset RMS: cpu={:.5}, gpu={:.5}",
            rc.rms_error_mm,
            rg.rms_error_mm
        );
        assert!((rg.mean_abs_error_mm - rc.mean_abs_error_mm).abs() < 0.005);
        assert!((rg.mean_signed_error_mm - rc.mean_signed_error_mm).abs() < 0.005);
        assert!((rg.max_excess_mm - rc.max_excess_mm).abs() < 0.005);
        assert!((rg.max_gouge_mm - rc.max_gouge_mm).abs() < 0.005);
        assert!((rg.p95_abs_error_mm - rc.p95_abs_error_mm).abs() < 0.05);
        assert!((rg.p99_abs_error_mm - rc.p99_abs_error_mm).abs() < 0.05);
        assert!((rg.in_tolerance_surface_pct - rc.in_tolerance_surface_pct).abs() < 0.2);
        assert!(
            (rg.excess_volume_mm3 - rc.excess_volume_mm3).abs() / rc.excess_volume_mm3.max(1.0)
                < 0.001
        );
    }
}

#[test]
fn gpu_checkpoint_cache_enforces_vram_budget_lru_eviction_and_cpu_spill_restore() {
    let ctx = GpuSimContext::shared_headless().expect("expected Vulkan/wgpu compute adapter");
    let stock_spec = StockShapeSpec::Box {
        aabb_wcs: Aabb3::new(DVec3::new(0.0, 0.0, -20.0), DVec3::new(80.0, 60.0, 0.0)),
    };
    let hf = HeightfieldStock::from_stock_spec(&stock_spec, SimResolution::Standard).unwrap();
    let tools = all_seven_tools();
    let tol = StockVerifyTolerances::default();

    let mut gpu = WgpuComputeBackend::new(ctx, SimulatedStock::Heightfield(hf), None);
    let cp_0_cpu = gpu.capture_checkpoint(0);
    let single_bytes = GpuCheckpointCache::snapshot_byte_size(&cp_0_cpu);
    assert!(single_bytes > 0);

    // Tight budget: fits at most 2 GPU checkpoints simultaneously
    let budget = single_bytes * 2;
    let mut cache = GpuCheckpointCache::new(budget);
    assert!(cache.capture_from_backend(&gpu, 0));
    let vol_0 = gpu.compute_volume_mm3();

    // Cut #1 -> state at seg 10
    let _ = gpu.sweep_batch(
        &[SweepChord {
            motion: SweepMotion::Linear {
                p0: DVec3::new(10.0, 20.0, -6.0),
                p1: DVec3::new(60.0, 20.0, -6.0),
                rotary_deg_0: 0.0,
                rotary_deg_1: 0.0,
            },
            op_idx: 0,
            is_rapid: false,
            profile_idx: 0,
            verify_tol: tol,
        }],
        &tools,
        false,
    );
    let cp_10_cpu = gpu.capture_checkpoint(10);
    let vol_10 = gpu.compute_volume_mm3();
    assert!(vol_10 < vol_0 - 100.0);
    assert!(cache.capture_from_backend(&gpu, 10));
    assert_eq!(cache.len(), 2);
    assert_eq!(cache.used_bytes(), budget);
    assert_eq!(cache.eviction_count(), 0);

    // Touch seg 0 via VRAM restore so seg 10 becomes the LRU entry
    assert!(cache.restore_into_backend(&mut gpu, 0, Some(&cp_0_cpu)));
    assert_eq!(cache.hit_count(), 1);
    assert!((gpu.compute_volume_mm3() - vol_0).abs() < 1e-2);

    // Restore seg 10 (wait: instead sweep directly from seg 0 to create distinct seg 20 state!)
    let _ = gpu.sweep_batch(
        &[SweepChord {
            motion: SweepMotion::Linear {
                p0: DVec3::new(15.0, 42.0, -10.0),
                p1: DVec3::new(65.0, 42.0, -10.0),
                rotary_deg_0: 0.0,
                rotary_deg_1: 0.0,
            },
            op_idx: 1,
            is_rapid: false,
            profile_idx: 0,
            verify_tol: tol,
        }],
        &tools,
        false,
    );
    let vol_20 = gpu.compute_volume_mm3();
    assert!((vol_20 - vol_10).abs() > 100.0);

    // Capturing seg 20 must evict LRU entry (seg 10) while keeping seg 0 and seg 20 in VRAM
    assert!(cache.capture_from_backend(&gpu, 20));
    assert_eq!(cache.eviction_count(), 1);
    assert_eq!(cache.len(), 2);
    assert!(cache.used_bytes() <= budget);
    assert!(cache.contains(0));
    assert!(cache.contains(20));
    assert!(!cache.contains(10));

    // Restoring evicted seg 10 transparently spills back from CPU snapshot and restores exact volume
    assert!(cache.restore_into_backend(&mut gpu, 10, Some(&cp_10_cpu)));
    assert_eq!(cache.miss_count(), 1);
    assert!(cache.used_bytes() <= budget);
    assert!(cache.contains(10));
    assert!(
        (gpu.compute_volume_mm3() - vol_10).abs() < 1e-2,
        "restored evicted checkpoint volume mismatch: got={:.3}, expected={:.3}",
        gpu.compute_volume_mm3(),
        vol_10
    );

    // Zero-budget cache gracefully refuses VRAM storage and still restores from CPU fallback
    let mut zero_cache = GpuCheckpointCache::new(0);
    assert!(!zero_cache.capture_from_backend(&gpu, 10));
    assert!(zero_cache.is_empty());
    assert!(zero_cache.restore_into_backend(&mut gpu, 0, Some(&cp_0_cpu)));
    assert!((gpu.compute_volume_mm3() - vol_0).abs() < 1e-2);
}
