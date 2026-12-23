#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Cross-engine CPU and GPU upper-holder collision parity tests (`p50-m1`):
//! verifies that `HeightfieldStock`, `TriDexelStock` (cardinal & oriented), and
//! `CylindricalStock` — plus their `wgpu` GPU counterparts when available — consume
//! the exact canonical `chip_tools::HolderProfile` (collet nut + tapered cone +
//! `1.25×` upper holder body extending to `+∞` with zero `stickout + 40 mm` cap).

use chip_math::{Aabb3, DVec3, DisplayUnit};
use chip_stock::{
    Axis3, CpuExactBackend, CylindricalStock, HeightfieldStock, RadialCutterProfile,
    RotaryStockSpec, SimResolution, SimStockBackend, SimulatedStock, StockShapeSpec,
    StockVerifyTolerances, SweepChord, SweepMotion, SweepToolSpec, TriDexelStock,
};
use chip_tools::{
    CoolantMode, CutterGeometry, SpindleDirection, Tool, ToolAssemblyEnvelope, ToolAssemblyPart,
    ToolId,
};

#[cfg(feature = "gpu-compute")]
use chip_stock::{GpuSimContext, WgpuComputeBackend};

fn test_flat_6mm_tool(stickout_length_mm: f64) -> (Tool, SweepToolSpec) {
    let tool = Tool {
        id: ToolId("p50_m1_flat6".to_string()),
        tool_number: 1,
        length_offset_number: 1,
        diameter_offset_number: 1,
        name: "6mm Flat Endmill".to_string(),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::Flood,
        stickout_length_mm,
        geometry: CutterGeometry::FlatEndmill {
            diameter_mm: 6.0,
            flute_length_mm: 12.0,
            overall_length_mm: 60.0,
            shank_diameter_mm: 6.0,
            flutes: 3,
        },
        presets: Vec::new(),
    };
    let spec = SweepToolSpec {
        profile: RadialCutterProfile::from_tool(&tool),
        is_flat_endmill: true,
    };
    (tool, spec)
}

#[test]
fn heightfield_cpu_and_gpu_detect_upper_holder_cone_collision_matching_cam_envelope() {
    // 6mm flat endmill with 20mm stickout:
    // nut_r = 12.0 mm, body_r = 15.0 mm, cone_z0 = 38.0 mm, cone_z1 = 48.0 mm.
    // Wall sits at x >= 13.2 mm (strictly outside nut_r = 12.0 mm!) and rises to z = 45.0 mm
    // (25 mm above stickout, where cone radius R(45) = 14.1 mm > 13.2 mm).
    let (tool, spec) = test_flat_6mm_tool(20.0);
    let asm = ToolAssemblyEnvelope::from_tool(&tool);
    let (cam_min_dz, cam_part) = asm.min_dz_and_part_for_radius(13.2).unwrap();
    assert_eq!(cam_part, ToolAssemblyPart::Holder);
    assert!(
        (cam_min_dz - 42.0).abs() < 1e-6,
        "expected CAM holder cone min_dz = 42.0 mm at r=13.2 mm, got {cam_min_dz}"
    );

    let colliding_spec = StockShapeSpec::Box {
        aabb_wcs: Aabb3::new(DVec3::new(13.2, -15.0, -5.0), DVec3::new(35.0, 15.0, 45.0)),
    };
    let clearing_spec = StockShapeSpec::Box {
        aabb_wcs: Aabb3::new(DVec3::new(13.2, -15.0, -5.0), DVec3::new(35.0, 15.0, 41.0)),
    };

    let chord = SweepChord {
        motion: SweepMotion::Linear {
            p0: DVec3::new(0.0, -4.0, 0.0),
            p1: DVec3::new(0.0, 4.0, 0.0),
            rotary_deg_0: 0.0,
            rotary_deg_1: 0.0,
        },
        op_idx: 1,
        is_rapid: false,
        profile_idx: 0,
        verify_tol: StockVerifyTolerances::default(),
    };

    // CPU Heightfield: collides at z = 45.0 mm, clears at z = 41.0 mm
    let hf_hit =
        HeightfieldStock::from_stock_spec(&colliding_spec, SimResolution::Standard).unwrap();
    let mut cpu_hit = CpuExactBackend::new(SimulatedStock::Heightfield(hf_hit.clone()), None);
    let out_hit = cpu_hit.sweep_batch(&[chord], &[spec], true);
    let (cpu_depth, _) = out_hit
        .violations
        .holder
        .expect("CPU Heightfield must detect upper holder cone collision at wall z=45 mm");
    assert!(
        cpu_depth > 2.0 && cpu_depth < 3.5,
        "expected ~2.9 mm upper holder cone penetration, got {cpu_depth:.3}"
    );

    let hf_clr =
        HeightfieldStock::from_stock_spec(&clearing_spec, SimResolution::Standard).unwrap();
    let mut cpu_clr = CpuExactBackend::new(SimulatedStock::Heightfield(hf_clr.clone()), None);
    let out_clr = cpu_clr.sweep_batch(&[chord], &[spec], true);
    assert!(
        out_clr.violations.holder.is_none(),
        "CPU Heightfield must not false-trigger when wall top (41 mm) < cone height (42 mm), got {:?}",
        out_clr.violations.holder
    );

    // GPU Heightfield parity
    #[cfg(feature = "gpu-compute")]
    if let Some(ctx) = GpuSimContext::shared_headless() {
        let mut gpu_hit =
            WgpuComputeBackend::try_new(ctx.clone(), SimulatedStock::Heightfield(hf_hit), None)
                .unwrap();
        let gpu_out_hit = gpu_hit.sweep_batch(&[chord], &[spec], true);
        let (gpu_depth, _) = gpu_out_hit
            .violations
            .holder
            .expect("GPU Heightfield must detect upper holder cone collision at wall z=45 mm");
        assert!(
            (gpu_depth - cpu_depth).abs() < 0.05,
            "CPU ({cpu_depth:.4}) vs GPU ({gpu_depth:.4}) Heightfield upper-holder cone penetration diverged"
        );

        let mut gpu_clr =
            WgpuComputeBackend::try_new(ctx, SimulatedStock::Heightfield(hf_clr), None).unwrap();
        let gpu_out_clr = gpu_clr.sweep_batch(&[chord], &[spec], true);
        assert!(
            gpu_out_clr.violations.holder.is_none(),
            "GPU Heightfield must not false-trigger at wall z=41 mm, got {:?}",
            gpu_out_clr.violations.holder
        );
    }
}

#[test]
fn tridexel_cardinal_cpu_and_gpu_detect_upper_holder_cone_collision_parity() {
    let (_tool, spec) = test_flat_6mm_tool(20.0);
    let colliding_spec = StockShapeSpec::Box {
        aabb_wcs: Aabb3::new(DVec3::new(13.2, -15.0, -5.0), DVec3::new(35.0, 15.0, 45.0)),
    };
    let clearing_spec = StockShapeSpec::Box {
        aabb_wcs: Aabb3::new(DVec3::new(13.2, -15.0, -5.0), DVec3::new(35.0, 15.0, 41.0)),
    };
    let chord = SweepChord {
        motion: SweepMotion::Linear {
            p0: DVec3::new(0.0, -4.0, 0.0),
            p1: DVec3::new(0.0, 4.0, 0.0),
            rotary_deg_0: 0.0,
            rotary_deg_1: 0.0,
        },
        op_idx: 1,
        is_rapid: false,
        profile_idx: 0,
        verify_tol: StockVerifyTolerances::default(),
    };

    let td_hit = TriDexelStock::from_stock_spec(&colliding_spec, SimResolution::Standard).unwrap();
    let mut cpu_hit =
        CpuExactBackend::new(SimulatedStock::TriDexel(Box::new(td_hit.clone())), None);
    let out_hit = cpu_hit.sweep_batch(&[chord], &[spec], true);
    let (cpu_depth, _) = out_hit
        .violations
        .holder
        .expect("CPU Tri-Dexel cardinal must detect upper holder cone collision at wall z=45 mm");
    assert!(
        cpu_depth > 2.0 && cpu_depth < 3.5,
        "expected ~2.9 mm cardinal Tri-Dexel cone penetration, got {cpu_depth:.3}"
    );

    let td_clr = TriDexelStock::from_stock_spec(&clearing_spec, SimResolution::Standard).unwrap();
    let mut cpu_clr =
        CpuExactBackend::new(SimulatedStock::TriDexel(Box::new(td_clr.clone())), None);
    let out_clr = cpu_clr.sweep_batch(&[chord], &[spec], true);
    assert!(
        out_clr.violations.holder.is_none(),
        "CPU Tri-Dexel cardinal must clear at z=41 mm, got {:?}",
        out_clr.violations.holder
    );

    #[cfg(feature = "gpu-compute")]
    if let Some(ctx) = GpuSimContext::shared_headless() {
        let mut gpu_hit = WgpuComputeBackend::try_new(
            ctx.clone(),
            SimulatedStock::TriDexel(Box::new(td_hit)),
            None,
        )
        .unwrap();
        let gpu_out_hit = gpu_hit.sweep_batch(&[chord], &[spec], true);
        let (gpu_depth, _) = gpu_out_hit
            .violations
            .holder
            .expect("GPU Tri-Dexel cardinal must detect upper holder cone collision");
        assert!(
            (gpu_depth - cpu_depth).abs() < 0.05,
            "CPU ({cpu_depth:.4}) vs GPU ({gpu_depth:.4}) Tri-Dexel cardinal upper-holder parity diverged"
        );

        let mut gpu_clr =
            WgpuComputeBackend::try_new(ctx, SimulatedStock::TriDexel(Box::new(td_clr)), None)
                .unwrap();
        let gpu_out_clr = gpu_clr.sweep_batch(&[chord], &[spec], true);
        assert!(
            gpu_out_clr.violations.holder.is_none(),
            "GPU Tri-Dexel cardinal must clear at z=41 mm, got {:?}",
            gpu_out_clr.violations.holder
        );
    }
}

#[test]
fn cylindrical_cpu_and_gpu_detect_upper_holder_cone_collision_parity() {
    // 6mm flat endmill with stickout = 20 mm (nut_r = 12.0, body_r = 15.0, cone_z0 = 38, cone_z1 = 48).
    // Cylindrical stock spans X in [0..30] with R_stock = 45.0 mm around the X axis.
    // Tool tip sits at X = -13.2 mm, Y = 0, Z = 0, A = 0 deg -> distance to cylinder end face is 13.2 mm
    // (strictly > nut_r = 12.0 mm, strictly < cone R(45.0) = 14.1 mm).
    let (_tool, spec) = test_flat_6mm_tool(20.0);
    let make_cyl = |outer_r_mm: f64| {
        let rotary = RotaryStockSpec {
            axis: Axis3::X,
            direction_sign: 1.0,
            axis_letter: 'A',
            center_wcs: DVec3::ZERO,
            stock_u_min: 0.0,
            stock_u_max: 30.0,
            stock_outer_radius_mm: outer_r_mm,
            chuck_u_min: 0.0,
            chuck_u_max: 0.0,
            chuck_radius_mm: 0.0,
        };
        let stock_spec = StockShapeSpec::Cylinder {
            axis: Axis3::X,
            center_wcs: DVec3::ZERO,
            radius_mm: outer_r_mm,
            min_axial_mm: 0.0,
            max_axial_mm: 30.0,
            aabb_wcs: Aabb3::new(
                DVec3::new(0.0, -outer_r_mm, -outer_r_mm),
                DVec3::new(30.0, outer_r_mm, outer_r_mm),
            ),
        };
        CylindricalStock::from_stock_spec(&stock_spec, rotary, SimResolution::Standard).unwrap()
    };

    let chord = SweepChord {
        motion: SweepMotion::Linear {
            p0: DVec3::new(-13.2, 0.0, 0.0),
            p1: DVec3::new(-13.2, 0.0, 0.0),
            rotary_deg_0: 0.0,
            rotary_deg_1: 0.0,
        },
        op_idx: 1,
        is_rapid: false,
        profile_idx: 0,
        verify_tol: StockVerifyTolerances::default(),
    };

    let cyl_hit = make_cyl(45.0);
    let cyl_clr = make_cyl(41.0);

    let mut cpu_hit = CpuExactBackend::new(SimulatedStock::Cylindrical(cyl_hit.clone()), None);
    let out_hit = cpu_hit.sweep_batch(&[chord], &[spec], true);
    let (cpu_depth, _) = out_hit
        .violations
        .holder
        .expect("CPU Cylindrical must detect upper holder cone collision at R=45 mm");
    assert!(
        cpu_depth > 1.0,
        "expected positive cylindrical upper-holder cone penetration, got {cpu_depth:.3}"
    );

    let mut cpu_clr = CpuExactBackend::new(SimulatedStock::Cylindrical(cyl_clr.clone()), None);
    let out_clr = cpu_clr.sweep_batch(&[chord], &[spec], true);
    assert!(
        out_clr.violations.holder.is_none(),
        "CPU Cylindrical must clear when outer R (41 mm) < cone height (42 mm), got {:?}",
        out_clr.violations.holder
    );

    #[cfg(feature = "gpu-compute")]
    if let Some(ctx) = GpuSimContext::shared_headless() {
        let mut gpu_hit =
            WgpuComputeBackend::try_new(ctx.clone(), SimulatedStock::Cylindrical(cyl_hit), None)
                .unwrap();
        let gpu_out_hit = gpu_hit.sweep_batch(&[chord], &[spec], true);
        let (gpu_depth, _) = gpu_out_hit
            .violations
            .holder
            .expect("GPU Cylindrical must detect upper holder cone collision at R=45 mm");
        assert!(
            (gpu_depth - cpu_depth).abs() < 0.08,
            "CPU ({cpu_depth:.4}) vs GPU ({gpu_depth:.4}) Cylindrical upper-holder parity diverged"
        );

        let mut gpu_clr =
            WgpuComputeBackend::try_new(ctx, SimulatedStock::Cylindrical(cyl_clr), None).unwrap();
        let gpu_out_clr = gpu_clr.sweep_batch(&[chord], &[spec], true);
        assert!(
            gpu_out_clr.violations.holder.is_none(),
            "GPU Cylindrical must clear at R=41 mm, got {:?}",
            gpu_out_clr.violations.holder
        );
    }
}

#[test]
fn tridexel_oriented_cpu_and_gpu_detect_upper_holder_body_collision_beyond_40mm_above_stickout() {
    // 6mm flat endmill with stickout = 20 mm (nut_r = 12.0, body_r = 15.0, cone_z1 = 48.0).
    // Indexed 4th-axis rotation A = 37 deg (non-cardinal -> exercises SweptPrimitive::OrientedPose!).
    // In workpiece coordinates, spindle = rotate(+Z, -37 deg around X).
    // Place an overhead stock block centered at `tip + 75.0 * spindle` (which is stickout + 55.0 mm,
    // strictly beyond the removed `stickout + 40.0 mm` cap!) shifted radially along +X by 13.5 mm
    // (strictly > nut_r = 12.0 mm and < body_r = 15.0 mm!).
    let (_tool, spec) = test_flat_6mm_tool(20.0);
    let rot_deg = 37.0_f64;
    let rotary = RotaryStockSpec {
        axis: Axis3::X,
        direction_sign: 1.0,
        axis_letter: 'A',
        center_wcs: DVec3::ZERO,
        stock_u_min: -20.0,
        stock_u_max: 40.0,
        stock_outer_radius_mm: 95.0,
        chuck_u_min: 0.0,
        chuck_u_max: 0.0,
        chuck_radius_mm: 0.0,
    };

    let spindle_part = rotary.rotate_vector_wcs(DVec3::Z, -rot_deg);
    let obs_center = spindle_part * 75.0; // stickout (20) + 55 mm above stickout!
    let obs_hit_spec = StockShapeSpec::Box {
        aabb_wcs: Aabb3::new(
            DVec3::new(13.5, obs_center.y - 6.0, obs_center.z - 6.0),
            DVec3::new(26.0, obs_center.y + 6.0, obs_center.z + 6.0),
        ),
    };
    let obs_clr_spec = StockShapeSpec::Box {
        aabb_wcs: Aabb3::new(
            DVec3::new(16.0, obs_center.y - 6.0, obs_center.z - 6.0),
            DVec3::new(28.0, obs_center.y + 6.0, obs_center.z + 6.0),
        ),
    };

    let chord = SweepChord {
        motion: SweepMotion::Linear {
            p0: DVec3::new(0.0, 0.0, 0.0),
            p1: DVec3::new(0.0, 0.0, 0.0),
            rotary_deg_0: rot_deg,
            rotary_deg_1: rot_deg,
        },
        op_idx: 1,
        is_rapid: false,
        profile_idx: 0,
        verify_tol: StockVerifyTolerances::default(),
    };

    let mut td_hit =
        TriDexelStock::from_stock_spec(&obs_hit_spec, SimResolution::Standard).unwrap();
    td_hit.rotary = Some(rotary);
    let mut cpu_hit =
        CpuExactBackend::new(SimulatedStock::TriDexel(Box::new(td_hit.clone())), None);
    let out_hit = cpu_hit.sweep_batch(&[chord], &[spec], true);
    let (cpu_depth, _) = out_hit.violations.holder.expect(
        "CPU Oriented Tri-Dexel must detect upper holder body collision at stickout + 55 mm",
    );
    assert!(
        cpu_depth > 0.5,
        "expected significant oriented upper-holder body overlap at stickout+55 mm, got {cpu_depth:.3}"
    );

    let mut td_clr =
        TriDexelStock::from_stock_spec(&obs_clr_spec, SimResolution::Standard).unwrap();
    td_clr.rotary = Some(rotary);
    let mut cpu_clr =
        CpuExactBackend::new(SimulatedStock::TriDexel(Box::new(td_clr.clone())), None);
    let out_clr = cpu_clr.sweep_batch(&[chord], &[spec], true);
    assert!(
        out_clr.violations.holder.is_none(),
        "CPU Oriented Tri-Dexel must clear obstruction at r=16.0 mm > body_r=15.0 mm, got {:?}",
        out_clr.violations.holder
    );

    #[cfg(feature = "gpu-compute")]
    if let Some(ctx) = GpuSimContext::shared_headless() {
        let mut gpu_hit = WgpuComputeBackend::try_new(
            ctx.clone(),
            SimulatedStock::TriDexel(Box::new(td_hit)),
            None,
        )
        .unwrap();
        let gpu_out_hit = gpu_hit.sweep_batch(&[chord], &[spec], true);
        let (gpu_depth, _) = gpu_out_hit.violations.holder.expect(
            "GPU Oriented Tri-Dexel must detect upper holder body collision at stickout + 55 mm",
        );
        assert!(
            (gpu_depth - cpu_depth).abs() < 0.15,
            "CPU ({cpu_depth:.4}) vs GPU ({gpu_depth:.4}) Oriented Tri-Dexel stickout+55mm parity diverged"
        );

        let mut gpu_clr =
            WgpuComputeBackend::try_new(ctx, SimulatedStock::TriDexel(Box::new(td_clr)), None)
                .unwrap();
        let gpu_out_clr = gpu_clr.sweep_batch(&[chord], &[spec], true);
        assert!(
            gpu_out_clr.violations.holder.is_none(),
            "GPU Oriented Tri-Dexel must clear at r=16.0 mm, got {:?}",
            gpu_out_clr.violations.holder
        );
    }
}
