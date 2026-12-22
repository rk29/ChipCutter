#![allow(clippy::unwrap_used, clippy::expect_used)]

use chip_math::{Aabb3, DVec3, DisplayUnit};
use chip_stock::{
    Axis3, CylindricalStock, HeightfieldStock, RadialCutterProfile, RotaryStockSpec, SimResolution,
    StockShapeSpec, StockVerifyTolerances, SweepChord, SweepMotion, SweepToolSpec, TriDexelStock,
};
#[cfg(feature = "gpu-compute")]
use chip_stock::{
    CpuExactBackend, GpuSimContext, SimStockBackend, SimulatedStock, WgpuComputeBackend,
};
use chip_tools::{CoolantMode, CutterGeometry, SpindleDirection, Tool, ToolId};

fn make_tool(id: &str, stickout_mm: f64, geometry: CutterGeometry) -> SweepToolSpec {
    let is_flat_endmill = matches!(geometry, CutterGeometry::FlatEndmill { .. });
    let tool = Tool {
        id: ToolId(id.to_string()),
        tool_number: 1,
        length_offset_number: 1,
        diameter_offset_number: 1,
        name: id.to_string(),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::Mist,
        stickout_length_mm: stickout_mm,
        geometry,
        presets: Vec::new(),
    };
    SweepToolSpec {
        profile: RadialCutterProfile::from_tool(&tool),
        is_flat_endmill,
    }
}

fn carvera_20deg_vbit() -> SweepToolSpec {
    make_tool(
        "carvera_v20",
        24.0,
        CutterGeometry::ChamferMill {
            diameter_mm: 3.175,
            tip_diameter_mm: 0.1,
            included_angle_deg: 20.0,
            flute_length_mm: 12.0,
            overall_length_mm: 40.0,
            shank_diameter_mm: 3.175,
            flutes: 2,
        },
    )
}

fn chamfer_90deg_bit() -> SweepToolSpec {
    make_tool(
        "chamfer_90",
        24.0,
        CutterGeometry::ChamferMill {
            diameter_mm: 10.0,
            tip_diameter_mm: 0.1,
            included_angle_deg: 90.0,
            flute_length_mm: 12.0,
            overall_length_mm: 45.0,
            shank_diameter_mm: 10.0,
            flutes: 2,
        },
    )
}

fn carvera_5deg_tapered_ball() -> SweepToolSpec {
    make_tool(
        "carvera_tb5",
        26.0,
        CutterGeometry::TaperedBallEndmill {
            tip_diameter_mm: 1.0,
            taper_angle_deg: 5.0,
            flute_length_mm: 15.0,
            overall_length_mm: 50.0,
            shank_diameter_mm: 3.175,
            flutes: 2,
        },
    )
}

fn straight_1mm_ball() -> SweepToolSpec {
    make_tool(
        "ball_1mm",
        26.0,
        CutterGeometry::BallEndmill {
            diameter_mm: 1.0,
            flute_length_mm: 15.0,
            overall_length_mm: 50.0,
            shank_diameter_mm: 3.175,
            flutes: 2,
        },
    )
}

fn short_flute_20deg_vbit() -> SweepToolSpec {
    make_tool(
        "short_flute_v20",
        24.0,
        CutterGeometry::ChamferMill {
            diameter_mm: 6.0,
            tip_diameter_mm: 0.1,
            included_angle_deg: 20.0,
            flute_length_mm: 5.0,
            overall_length_mm: 40.0,
            shank_diameter_mm: 6.0,
            flutes: 2,
        },
    )
}

fn linear_chord(p0: DVec3, p1: DVec3, profile_idx: usize) -> SweepChord {
    SweepChord {
        motion: SweepMotion::Linear {
            p0,
            p1,
            rotary_deg_0: 0.0,
            rotary_deg_1: 0.0,
        },
        op_idx: 0,
        is_rapid: false,
        profile_idx,
        verify_tol: StockVerifyTolerances::default(),
    }
}

fn theoretical_vbit_width_mm(tip_diameter_mm: f64, included_angle_deg: f64, depth_mm: f64) -> f64 {
    let half_rad = (0.5 * included_angle_deg).to_radians();
    tip_diameter_mm + 2.0 * depth_mm * half_rad.tan()
}

fn theoretical_tapered_ball_width_mm(
    tip_diameter_mm: f64,
    taper_angle_deg: f64,
    depth_mm: f64,
) -> f64 {
    let r_ball = 0.5 * tip_diameter_mm;
    let a = taper_angle_deg.to_radians();
    let r_tan = r_ball * a.cos();
    let z_tan = r_ball * (1.0 - a.sin());
    let r_at_d = if depth_mm <= z_tan {
        (2.0 * r_ball * depth_mm - depth_mm * depth_mm)
            .max(0.0)
            .sqrt()
    } else {
        r_tan + (depth_mm - z_tan) * a.tan()
    };
    2.0 * r_at_d
}

/// Measures groove top width (`mm`) and minimum floor Z (`mm`) across a Y-slice at `x_wcs`
/// on a `HeightfieldStock` whose raw top is `top_z_wcs`.
fn measure_hf_groove_y(hf: &HeightfieldStock, x_wcs: f64, top_z_wcs: f64) -> (f64, f64) {
    let ix = (((x_wcs - hf.origin_wcs.x) / hf.dx_mm).floor() as isize).clamp(0, hf.nx as isize - 1)
        as usize;
    let mut cut_ys = Vec::new();
    let mut min_z = f64::INFINITY;
    for iy in 0..hf.ny {
        let idx = iy * hf.nx + ix;
        let z_wcs = hf.z_local_to_wcs(hf.z_stock[idx]);
        if z_wcs < top_z_wcs - 1e-3 {
            let y_wcs = hf.origin_wcs.y + (iy as f64 + 0.5) * hf.dy_mm;
            cut_ys.push(y_wcs);
            if z_wcs < min_z {
                min_z = z_wcs;
            }
        }
    }
    assert!(
        !cut_ys.is_empty(),
        "expected carved heightfield cells at x={x_wcs}"
    );
    let y_lo = cut_ys[0] - 0.5 * hf.dy_mm;
    let y_hi = *cut_ys.last().unwrap() + 0.5 * hf.dy_mm;
    (y_hi - y_lo, min_z)
}

/// Measures groove width (`mm`) along the Y-axis dexel ray at `(x_wcs, z_probe_wcs)` and floor Z
/// (`mm`) on the Z-axis plane at `(x_wcs, y_center_wcs)` of a `TriDexelStock`.
fn measure_td_groove_y(
    td: &TriDexelStock,
    x_wcs: f64,
    y_center_wcs: f64,
    z_probe_wcs: f64,
) -> (f64, f64) {
    // Y-plane rays march along Y; its (u, v) axes are (X, Z).
    let y_plane = td.y_plane();
    let iu = (((x_wcs - y_plane.origin_u_mm) / y_plane.du_mm).floor() as isize)
        .clamp(0, y_plane.nu as isize - 1) as usize;
    let iv = (((z_probe_wcs - y_plane.origin_v_mm) / y_plane.dv_mm).floor() as isize)
        .clamp(0, y_plane.nv as isize - 1) as usize;
    let spans = y_plane.ray_spans(iu, iv);
    assert_eq!(
        spans.len(),
        2,
        "expected groove to split horizontal Y-ray at z={z_probe_wcs} into 2 spans, got {:?}",
        &*spans
    );
    let width_y = spans[1].min_mm - spans[0].max_mm;
    let floor_z = td.sample_top_z(x_wcs, y_center_wcs).unwrap();
    (width_y, floor_z)
}

/// Measures rotary circumferential groove axial width (`mm`) and minimum floor radius (`mm`)
/// on a `CylindricalStock` along `Axis3::X` at `theta_idx = 0`.
fn measure_cyl_groove_x(cyl: &CylindricalStock, r_outer_mm: f64) -> (f64, f64) {
    let mut cut_us = Vec::new();
    let mut min_r = f64::INFINITY;
    for iu in 0..cyl.nu {
        let idx = iu * cyl.ntheta; // theta = 0
        let r = f64::from(cyl.r_stock[idx]);
        if r < r_outer_mm - 1e-2 {
            let u = cyl.u_min + (iu as f64 + 0.5) * cyl.du;
            cut_us.push(u);
            if r < min_r {
                min_r = r;
            }
        }
    }
    assert!(
        !cut_us.is_empty(),
        "expected carved cylindrical groove cells"
    );
    let u_lo = cut_us[0] - 0.5 * cyl.du;
    let u_hi = *cut_us.last().unwrap() + 0.5 * cyl.du;
    (u_hi - u_lo, min_r)
}

#[test]
fn cpu_vbit_20deg_vs_90deg_analytical_groove_widths_heightfield_and_tridexel() {
    let stock_spec = StockShapeSpec::Box {
        aabb_wcs: Aabb3::new(DVec3::new(0.0, 0.0, -10.0), DVec3::new(30.0, 20.0, 0.0)),
    };
    let v20 = carvera_20deg_vbit();
    let v90 = chamfer_90deg_bit();

    // Multi-depth metrology for 20-deg V-bit: d in {0.5, 1.5, 3.0} mm
    for depth in [0.5_f64, 1.5, 3.0] {
        let w_theory = theoretical_vbit_width_mm(0.1, 20.0, depth);
        let chord = linear_chord(
            DVec3::new(5.0, 10.0, -depth),
            DVec3::new(25.0, 10.0, -depth),
            0,
        );

        let mut hf =
            HeightfieldStock::from_stock_spec(&stock_spec, SimResolution::Standard).unwrap();
        let out_hf = hf.sweep_chords(&[chord], &[v20], true);
        assert!(out_hf.mutated);
        assert!(
            out_hf.violations.is_empty(),
            "unexpected hf violations: {:?}",
            out_hf.violations
        );
        let (w_hf, z_hf) = measure_hf_groove_y(&hf, 15.0, 0.0);
        assert!(
            (w_hf - w_theory).abs() <= 2.0 * hf.dy_mm + 0.02,
            "CPU HF 20-deg V-bit width at d={depth}: measured={w_hf:.4} vs theory={w_theory:.4} (dy={:.4})",
            hf.dy_mm
        );
        assert!(
            (z_hf - (-depth)).abs() <= 0.06,
            "CPU HF 20-deg V-bit floor at d={depth}: measured={z_hf:.4} vs expected={:.4}",
            -depth
        );

        let mut td = TriDexelStock::from_stock_spec(&stock_spec, SimResolution::Standard).unwrap();
        let out_td = td.sweep_chords(&[chord], &[v20], None, true);
        assert!(out_td.mutated);
        assert!(
            out_td.violations.is_empty(),
            "unexpected td violations: {:?}",
            out_td.violations
        );
        let z_probe = -0.5 * td.y_plane().dv_mm;
        let w_theory_probe = theoretical_vbit_width_mm(0.1, 20.0, depth + z_probe);
        let (w_td, z_td) = measure_td_groove_y(&td, 15.0, 10.0, z_probe);
        assert!(
            (w_td - w_theory_probe).abs() <= 0.05,
            "CPU TD 20-deg V-bit width at d={depth} (z={z_probe:.4}): measured={w_td:.4} vs theory={w_theory_probe:.4}"
        );
        assert!(
            (z_td - (-depth)).abs() <= 0.12,
            "CPU TD 20-deg V-bit floor at d={depth}: measured={z_td:.4} vs expected={:.4}",
            -depth
        );
    }

    // Direct 20-deg vs 90-deg width contrast at d = 3.0 mm (1.158 mm vs 6.100 mm -> >5x wider)
    let chord_3mm = linear_chord(DVec3::new(5.0, 10.0, -3.0), DVec3::new(25.0, 10.0, -3.0), 0);
    let mut hf_20 =
        HeightfieldStock::from_stock_spec(&stock_spec, SimResolution::Standard).unwrap();
    hf_20.sweep_chords(&[chord_3mm], &[v20], false);
    let (w_20, _) = measure_hf_groove_y(&hf_20, 15.0, 0.0);

    let mut hf_90 =
        HeightfieldStock::from_stock_spec(&stock_spec, SimResolution::Standard).unwrap();
    hf_90.sweep_chords(&[chord_3mm], &[v90], false);
    let (w_90, _) = measure_hf_groove_y(&hf_90, 15.0, 0.0);

    assert!(
        w_90 / w_20 > 5.0,
        "90-deg chamfer ({w_90:.3} mm) must cut >5x wider than 20-deg V-bit ({w_20:.3} mm)"
    );

    // Verify flute-capped Conical radius reconciliation (short-flute 20-deg V-bit)
    let v_short = short_flute_20deg_vbit();
    let expected_cap_r = 0.05 + 5.0 * 10.0_f64.to_radians().tan();
    assert!((v_short.profile.cutting_radius_mm - expected_cap_r).abs() < 1e-6);
    let cap_chord = linear_chord(DVec3::new(5.0, 10.0, -4.0), DVec3::new(25.0, 10.0, -4.0), 0);
    let mut hf_cap =
        HeightfieldStock::from_stock_spec(&stock_spec, SimResolution::Standard).unwrap();
    let out_cap = hf_cap.sweep_chords(&[cap_chord], &[v_short], true);
    assert!(out_cap.mutated && out_cap.violations.is_empty());
    let (w_cap, _) = measure_hf_groove_y(&hf_cap, 15.0, 0.0);
    let w_cap_theory = theoretical_vbit_width_mm(0.1, 20.0, 4.0);
    assert!(
        (w_cap - w_cap_theory).abs() <= 2.0 * hf_cap.dy_mm + 0.02,
        "flute-capped V-bit width: measured={w_cap:.4} vs theory={w_cap_theory:.4}"
    );
}

#[test]
fn cpu_tapered_ball_5deg_analytical_groove_widths_all_three_engines() {
    let tb5 = carvera_5deg_tapered_ball();
    let ball1 = straight_1mm_ball();
    let box_spec = StockShapeSpec::Box {
        aabb_wcs: Aabb3::new(DVec3::new(0.0, 0.0, -12.0), DVec3::new(30.0, 20.0, 0.0)),
    };

    // 1. Shallow spherical depth (d = 0.35 mm < z_tan = 0.4564 mm) + deep tapered depth (d = 6.0 mm)
    for depth in [0.35_f64, 6.0] {
        let w_theory = theoretical_tapered_ball_width_mm(1.0, 5.0, depth);
        let chord = linear_chord(
            DVec3::new(5.0, 10.0, -depth),
            DVec3::new(25.0, 10.0, -depth),
            0,
        );

        let mut hf = HeightfieldStock::from_stock_spec(&box_spec, SimResolution::Standard).unwrap();
        let out_hf = hf.sweep_chords(&[chord], &[tb5], true);
        assert!(out_hf.mutated);
        assert!(out_hf.violations.is_empty());
        let (w_hf, z_hf) = measure_hf_groove_y(&hf, 15.0, 0.0);
        assert!(
            (w_hf - w_theory).abs() <= 2.0 * hf.dy_mm + 0.02,
            "CPU HF 5-deg tapered ball width at d={depth}: measured={w_hf:.4} vs theory={w_theory:.4}"
        );
        assert!((z_hf - (-depth)).abs() <= 0.03);

        let mut td = TriDexelStock::from_stock_spec(&box_spec, SimResolution::Standard).unwrap();
        let out_td = td.sweep_chords(&[chord], &[tb5], None, true);
        assert!(out_td.mutated);
        assert!(out_td.violations.is_empty());
        let z_probe = -0.5 * td.y_plane().dv_mm;
        let w_theory_probe = theoretical_tapered_ball_width_mm(1.0, 5.0, depth + z_probe);
        let (w_td, z_td) = measure_td_groove_y(&td, 15.0, 10.0, z_probe);
        assert!(
            (w_td - w_theory_probe).abs() <= 0.05,
            "CPU TD 5-deg tapered ball width at d={depth}: measured={w_td:.4} vs theory={w_theory_probe:.4}"
        );
        assert!((z_td - (-depth)).abs() <= 0.06);
    }

    // 2. Compare 5-deg tapered ball (~1.966 mm) vs straight 1 mm ball (~1.000 mm) at d = 6.0 mm
    let chord_6mm = linear_chord(DVec3::new(5.0, 10.0, -6.0), DVec3::new(25.0, 10.0, -6.0), 0);
    let mut hf_tb = HeightfieldStock::from_stock_spec(&box_spec, SimResolution::Standard).unwrap();
    hf_tb.sweep_chords(&[chord_6mm], &[tb5], false);
    let (w_tb, _) = measure_hf_groove_y(&hf_tb, 15.0, 0.0);

    let mut hf_ball =
        HeightfieldStock::from_stock_spec(&box_spec, SimResolution::Standard).unwrap();
    hf_ball.sweep_chords(&[chord_6mm], &[ball1], false);
    let (w_ball, _) = measure_hf_groove_y(&hf_ball, 15.0, 0.0);

    assert!(
        w_tb > w_ball + 0.85,
        "5-deg tapered ball ({w_tb:.3} mm) must cut much wider at d=6mm than straight 1mm ball ({w_ball:.3} mm)"
    );

    // 3. CPU Cylindrical 4th-axis rotary circumferential groove at depth d = 6.0 mm
    let r_outer = 15.0_f64;
    let rot = RotaryStockSpec {
        axis: Axis3::X,
        direction_sign: 1.0,
        axis_letter: 'A',
        center_wcs: DVec3::ZERO,
        stock_u_min: -15.0,
        stock_u_max: 15.0,
        stock_outer_radius_mm: r_outer,
        chuck_u_min: -35.0,
        chuck_u_max: -16.0,
        chuck_radius_mm: 20.0,
    };
    let cyl_spec = StockShapeSpec::Cylinder {
        axis: Axis3::X,
        center_wcs: DVec3::ZERO,
        radius_mm: r_outer,
        min_axial_mm: -15.0,
        max_axial_mm: 15.0,
        aabb_wcs: Aabb3::new(
            DVec3::new(-15.0, -15.0, -15.0),
            DVec3::new(15.0, 15.0, 15.0),
        ),
    };
    let mut cyl =
        CylindricalStock::from_stock_spec(&cyl_spec, rot, SimResolution::Standard).unwrap();
    let rotary_chord = SweepChord {
        motion: SweepMotion::Linear {
            p0: DVec3::new(0.0, 0.0, r_outer - 6.0),
            p1: DVec3::new(0.0, 0.0, r_outer - 6.0),
            rotary_deg_0: 0.0,
            rotary_deg_1: 360.0,
        },
        op_idx: 0,
        is_rapid: false,
        profile_idx: 0,
        verify_tol: StockVerifyTolerances::default(),
    };
    let out_cyl = cyl.sweep_chords(&[rotary_chord], &[tb5], true);
    assert!(out_cyl.mutated);
    assert!(
        out_cyl.violations.is_empty(),
        "unexpected cyl violations: {:?}",
        out_cyl.violations
    );
    let (w_cyl, min_r_cyl) = measure_cyl_groove_x(&cyl, r_outer);
    let w_theory_6 = theoretical_tapered_ball_width_mm(1.0, 5.0, 6.0);
    assert!(
        (w_cyl - w_theory_6).abs() <= 2.5 * cyl.du + 0.05,
        "CPU Cylindrical 5-deg tapered ball width at d=6mm: measured={w_cyl:.4} vs theory={w_theory_6:.4} (du={:.4})",
        cyl.du
    );
    assert!(
        (min_r_cyl - (r_outer - 6.0)).abs() <= 0.06,
        "CPU Cylindrical groove floor radius: measured={min_r_cyl:.4} vs expected={:.4}",
        r_outer - 6.0
    );
}

#[cfg(feature = "gpu-compute")]
#[test]
fn gpu_vs_cpu_vbit_20deg_groove_width_and_flute_capped_conical_parity() {
    let ctx = GpuSimContext::shared_headless().expect("expected Vulkan/wgpu compute adapter");
    let stock_spec = StockShapeSpec::Box {
        aabb_wcs: Aabb3::new(DVec3::new(0.0, 0.0, -10.0), DVec3::new(30.0, 20.0, 0.0)),
    };
    let v20 = carvera_20deg_vbit();
    let v90 = chamfer_90deg_bit();
    let v_short = short_flute_20deg_vbit();

    let depth = 3.0_f64;
    let w_theory_20 = theoretical_vbit_width_mm(0.1, 20.0, depth);
    let w_theory_90 = theoretical_vbit_width_mm(0.1, 90.0, depth);

    // Groove 1 (Y=10, flat d=3.0mm) + Groove 2 (Y=4, sloped ramp Z: -0.5 -> -3.0mm for conical t*)
    let chords = vec![
        linear_chord(
            DVec3::new(5.0, 10.0, -depth),
            DVec3::new(25.0, 10.0, -depth),
            0,
        ),
        linear_chord(DVec3::new(5.0, 4.0, -0.5), DVec3::new(25.0, 4.0, -depth), 0),
    ];

    // --- 1. CPU vs GPU Heightfield (20-deg V-bit) ---
    let hf_init = HeightfieldStock::from_stock_spec(&stock_spec, SimResolution::Standard).unwrap();
    let raw_vol_hf = hf_init.compute_volume_mm3();
    let mut cpu_hf = CpuExactBackend::new(SimulatedStock::Heightfield(hf_init.clone()), None);
    let mut gpu_hf =
        WgpuComputeBackend::new(ctx.clone(), SimulatedStock::Heightfield(hf_init), None);
    assert!(gpu_hf.backend_info().is_gpu);

    let out_cpu_hf = cpu_hf.sweep_batch(&chords, &[v20], true);
    let out_gpu_hf = gpu_hf.sweep_batch(&chords, &[v20], true);
    assert!(out_cpu_hf.mutated && out_gpu_hf.mutated);
    assert!(
        out_cpu_hf.violations.is_empty(),
        "CPU HF violations: {:?}",
        out_cpu_hf.violations
    );
    assert!(
        out_gpu_hf.violations.is_empty(),
        "GPU HF violations: {:?}",
        out_gpu_hf.violations
    );

    let rem_cpu_hf = raw_vol_hf - cpu_hf.compute_volume_mm3();
    let rem_gpu_hf = raw_vol_hf - gpu_hf.compute_volume_mm3();
    let rel_hf = (rem_gpu_hf - rem_cpu_hf).abs() / rem_cpu_hf.max(1e-6);
    assert!(
        rel_hf < 0.005,
        "V20 Heightfield removed-volume parity failed: cpu={rem_cpu_hf:.4}, gpu={rem_gpu_hf:.4}, rel={:.3}%",
        rel_hf * 100.0
    );

    let (SimulatedStock::Heightfield(hf_c), _) = cpu_hf.into_parts() else {
        unreachable!()
    };
    let (SimulatedStock::Heightfield(hf_g), _) = gpu_hf.into_parts() else {
        unreachable!()
    };
    // Measure at Y=10 groove (restrict scan to Y in [7..13] so Y=4 ramp is excluded)
    let measure_band_hf =
        |hf: &HeightfieldStock, x_wcs: f64, y_min: f64, y_max: f64| -> (f64, f64) {
            let ix = (((x_wcs - hf.origin_wcs.x) / hf.dx_mm).floor() as isize)
                .clamp(0, hf.nx as isize - 1) as usize;
            let mut ys = Vec::new();
            let mut min_z = f64::INFINITY;
            for iy in 0..hf.ny {
                let y_wcs = hf.origin_wcs.y + (iy as f64 + 0.5) * hf.dy_mm;
                if y_wcs < y_min || y_wcs > y_max {
                    continue;
                }
                let z_wcs = hf.z_local_to_wcs(hf.z_stock[iy * hf.nx + ix]);
                if z_wcs < -1e-3 {
                    ys.push(y_wcs);
                    min_z = min_z.min(z_wcs);
                }
            }
            let w = (*ys.last().unwrap() + 0.5 * hf.dy_mm) - (ys[0] - 0.5 * hf.dy_mm);
            (w, min_z)
        };
    let (w_hf_cpu, z_hf_cpu) = measure_band_hf(&hf_c, 15.0, 7.0, 13.0);
    let (w_hf_gpu, z_hf_gpu) = measure_band_hf(&hf_g, 15.0, 7.0, 13.0);
    assert!((w_hf_cpu - w_theory_20).abs() <= 2.0 * hf_c.dy_mm + 0.02);
    assert!((w_hf_gpu - w_theory_20).abs() <= 2.0 * hf_g.dy_mm + 0.02);
    assert!((w_hf_cpu - w_hf_gpu).abs() <= 1e-4);
    assert!((z_hf_cpu - z_hf_gpu).abs() <= 1e-3);

    // --- 2. CPU vs GPU Tri-Dexel (20-deg V-bit) ---
    let td_init = TriDexelStock::from_stock_spec(&stock_spec, SimResolution::Standard).unwrap();
    let raw_vol_td = td_init.compute_volume_mm3();
    let mut cpu_td =
        CpuExactBackend::new(SimulatedStock::TriDexel(Box::new(td_init.clone())), None);
    let mut gpu_td = WgpuComputeBackend::new(
        ctx.clone(),
        SimulatedStock::TriDexel(Box::new(td_init)),
        None,
    );

    let out_cpu_td = cpu_td.sweep_batch(&chords, &[v20], true);
    let out_gpu_td = gpu_td.sweep_batch(&chords, &[v20], true);
    assert!(out_cpu_td.mutated && out_gpu_td.mutated);
    assert!(
        out_cpu_td.violations.is_empty(),
        "CPU TD violations: {:?}",
        out_cpu_td.violations
    );
    assert!(
        out_gpu_td.violations.is_empty(),
        "GPU TD violations: {:?}",
        out_gpu_td.violations
    );

    let rem_cpu_td = raw_vol_td - cpu_td.compute_volume_mm3();
    let rem_gpu_td = raw_vol_td - gpu_td.compute_volume_mm3();
    let rel_td = (rem_gpu_td - rem_cpu_td).abs() / rem_cpu_td.max(1e-6);
    assert!(
        rel_td < 0.005,
        "V20 TriDexel removed-volume parity failed: cpu={rem_cpu_td:.4}, gpu={rem_gpu_td:.4}, rel={:.3}%",
        rel_td * 100.0
    );

    let (SimulatedStock::TriDexel(td_c), _) = cpu_td.into_parts() else {
        unreachable!()
    };
    let (SimulatedStock::TriDexel(td_g), _) = gpu_td.into_parts() else {
        unreachable!()
    };
    // On Y-plane ray at x=15, z just below top: 3 spans (split by Y=4 groove and Y=10 groove)
    let measure_y10_td = |td: &TriDexelStock| -> f64 {
        let yp = td.y_plane();
        let iu = (((15.0 - yp.origin_u_mm) / yp.du_mm).floor() as isize)
            .clamp(0, yp.nu as isize - 1) as usize;
        let z_probe = -0.5 * yp.dv_mm;
        let iv = (((z_probe - yp.origin_v_mm) / yp.dv_mm).floor() as isize)
            .clamp(0, yp.nv as isize - 1) as usize;
        let spans = yp.ray_spans(iu, iv);
        assert!(
            spans.len() >= 2,
            "expected carved spans at z={z_probe}, got {:?}",
            &*spans
        );
        // Find the gap bracketing Y = 10.0
        for pair in spans.windows(2) {
            if pair[0].max_mm < 10.0 && pair[1].min_mm > 10.0 {
                return pair[1].min_mm - pair[0].max_mm;
            }
        }
        panic!("did not find Y=10 groove gap in spans {:?}", &*spans);
    };
    let z_probe = -0.5 * td_c.y_plane().dv_mm;
    let w_theory_20_probe = theoretical_vbit_width_mm(0.1, 20.0, depth + z_probe);
    let w_td_cpu = measure_y10_td(&td_c);
    let w_td_gpu = measure_y10_td(&td_g);
    assert!((w_td_cpu - w_theory_20_probe).abs() <= 0.04);
    assert!((w_td_gpu - w_theory_20_probe).abs() <= 0.04);
    assert!((w_td_cpu - w_td_gpu).abs() <= 1e-3);

    // --- 3. Verify 90-deg chamfer on GPU Heightfield is >5x wider than 20-deg V-bit ---
    let hf90_init =
        HeightfieldStock::from_stock_spec(&stock_spec, SimResolution::Standard).unwrap();
    let mut gpu_hf90 =
        WgpuComputeBackend::new(ctx.clone(), SimulatedStock::Heightfield(hf90_init), None);
    let _ = gpu_hf90.sweep_batch(&[chords[0]], &[v90], true);
    let (SimulatedStock::Heightfield(hf90_g), _) = gpu_hf90.into_parts() else {
        unreachable!()
    };
    let (w_90_gpu, _) = measure_hf_groove_y(&hf90_g, 15.0, 0.0);
    assert!((w_90_gpu - w_theory_90).abs() <= 2.0 * hf90_g.dy_mm + 0.02);
    assert!(w_90_gpu / w_hf_gpu > 5.0);

    // --- 4. Flute-capped Conical agreement (short-flute 20-deg V-bit, zero phantom mushroom) ---
    let expected_cap_r = 0.05 + 5.0 * 10.0_f64.to_radians().tan();
    assert!((v_short.profile.cutting_radius_mm - expected_cap_r).abs() < 1e-6);
    let cap_chord = linear_chord(DVec3::new(5.0, 10.0, -4.0), DVec3::new(25.0, 10.0, -4.0), 0);

    let hf_sf = HeightfieldStock::from_stock_spec(&stock_spec, SimResolution::Standard).unwrap();
    let raw_sf_hf = hf_sf.compute_volume_mm3();
    let mut cpu_sf_hf = CpuExactBackend::new(SimulatedStock::Heightfield(hf_sf.clone()), None);
    let mut gpu_sf_hf =
        WgpuComputeBackend::new(ctx.clone(), SimulatedStock::Heightfield(hf_sf), None);
    let o1 = cpu_sf_hf.sweep_batch(&[cap_chord], &[v_short], true);
    let o2 = gpu_sf_hf.sweep_batch(&[cap_chord], &[v_short], true);
    assert!(o1.violations.is_empty() && o2.violations.is_empty());
    let r_sf_c = raw_sf_hf - cpu_sf_hf.compute_volume_mm3();
    let r_sf_g = raw_sf_hf - gpu_sf_hf.compute_volume_mm3();
    assert!((r_sf_g - r_sf_c).abs() / r_sf_c.max(1e-6) < 0.005);

    let td_sf = TriDexelStock::from_stock_spec(&stock_spec, SimResolution::Standard).unwrap();
    let raw_sf_td = td_sf.compute_volume_mm3();
    let mut cpu_sf_td =
        CpuExactBackend::new(SimulatedStock::TriDexel(Box::new(td_sf.clone())), None);
    let mut gpu_sf_td =
        WgpuComputeBackend::new(ctx, SimulatedStock::TriDexel(Box::new(td_sf)), None);
    let o3 = cpu_sf_td.sweep_batch(&[cap_chord], &[v_short], true);
    let o4 = gpu_sf_td.sweep_batch(&[cap_chord], &[v_short], true);
    assert!(o3.violations.is_empty() && o4.violations.is_empty());
    let r_sft_c = raw_sf_td - cpu_sf_td.compute_volume_mm3();
    let r_sft_g = raw_sf_td - gpu_sf_td.compute_volume_mm3();
    assert!((r_sft_g - r_sft_c).abs() / r_sft_c.max(1e-6) < 0.005);
}

#[cfg(feature = "gpu-compute")]
#[test]
fn gpu_vs_cpu_tapered_ball_5deg_all_six_backends_parity() {
    let ctx = GpuSimContext::shared_headless().expect("expected Vulkan/wgpu compute adapter");
    let tb5 = carvera_5deg_tapered_ball();
    let ball1 = straight_1mm_ball();
    let depth = 6.0_f64;
    let w_theory = theoretical_tapered_ball_width_mm(1.0, 5.0, depth);
    assert!(
        (w_theory - 1.9662).abs() < 1e-3,
        "sanity check theoretical width: {w_theory:.6}"
    );

    let box_spec = StockShapeSpec::Box {
        aabb_wcs: Aabb3::new(DVec3::new(0.0, 0.0, -12.0), DVec3::new(30.0, 20.0, 0.0)),
    };
    // Flat deep slot (Y=12, d=6.0mm) + sloped ramp (Y=4, Z: -1.0 -> -6.0mm exercising PROF_FLAG_CONICAL t*)
    let box_chords = vec![
        linear_chord(
            DVec3::new(5.0, 12.0, -depth),
            DVec3::new(25.0, 12.0, -depth),
            0,
        ),
        linear_chord(DVec3::new(5.0, 4.0, -1.0), DVec3::new(25.0, 4.0, -depth), 0),
    ];

    // === Backends 1 & 2: CPU vs GPU Heightfield ===
    let hf_init = HeightfieldStock::from_stock_spec(&box_spec, SimResolution::Standard).unwrap();
    let raw_hf = hf_init.compute_volume_mm3();
    let mut cpu_hf = CpuExactBackend::new(SimulatedStock::Heightfield(hf_init.clone()), None);
    let mut gpu_hf =
        WgpuComputeBackend::new(ctx.clone(), SimulatedStock::Heightfield(hf_init), None);

    let o_chf = cpu_hf.sweep_batch(&box_chords, &[tb5], true);
    let o_ghf = gpu_hf.sweep_batch(&box_chords, &[tb5], true);
    assert!(o_chf.mutated && o_ghf.mutated);
    assert!(
        o_chf.violations.is_empty(),
        "CPU HF violations: {:?}",
        o_chf.violations
    );
    assert!(
        o_ghf.violations.is_empty(),
        "GPU HF violations: {:?}",
        o_ghf.violations
    );

    let rem_chf = raw_hf - cpu_hf.compute_volume_mm3();
    let rem_ghf = raw_hf - gpu_hf.compute_volume_mm3();
    let rel_hf = (rem_ghf - rem_chf).abs() / rem_chf.max(1e-6);
    assert!(
        rel_hf < 0.005,
        "TB5 Heightfield parity failed: cpu={rem_chf:.4}, gpu={rem_ghf:.4}, rel={:.3}%",
        rel_hf * 100.0
    );

    let (SimulatedStock::Heightfield(hf_c), _) = cpu_hf.into_parts() else {
        unreachable!()
    };
    let (SimulatedStock::Heightfield(hf_g), _) = gpu_hf.into_parts() else {
        unreachable!()
    };
    let measure_band_hf = |hf: &HeightfieldStock| -> (f64, f64) {
        let ix = (((15.0 - hf.origin_wcs.x) / hf.dx_mm).floor() as isize)
            .clamp(0, hf.nx as isize - 1) as usize;
        let mut ys = Vec::new();
        let mut min_z = f64::INFINITY;
        for iy in 0..hf.ny {
            let y_wcs = hf.origin_wcs.y + (iy as f64 + 0.5) * hf.dy_mm;
            if !(9.0..=15.0).contains(&y_wcs) {
                continue;
            }
            let z_wcs = hf.z_local_to_wcs(hf.z_stock[iy * hf.nx + ix]);
            if z_wcs < -1e-3 {
                ys.push(y_wcs);
                min_z = min_z.min(z_wcs);
            }
        }
        let w = (*ys.last().unwrap() + 0.5 * hf.dy_mm) - (ys[0] - 0.5 * hf.dy_mm);
        (w, min_z)
    };
    let (w_hf_cpu, z_hf_cpu) = measure_band_hf(&hf_c);
    let (w_hf_gpu, z_hf_gpu) = measure_band_hf(&hf_g);
    assert!((w_hf_cpu - w_theory).abs() <= 2.0 * hf_c.dy_mm + 0.02);
    assert!((w_hf_gpu - w_theory).abs() <= 2.0 * hf_g.dy_mm + 0.02);
    assert!((w_hf_cpu - w_hf_gpu).abs() <= 1e-4);
    assert!((z_hf_cpu - (-depth)).abs() <= 0.03 && (z_hf_gpu - (-depth)).abs() <= 0.03);

    // Compare against straight 1mm ball on GPU Heightfield
    let hf_b1 = HeightfieldStock::from_stock_spec(&box_spec, SimResolution::Standard).unwrap();
    let mut gpu_b1 = WgpuComputeBackend::new(ctx.clone(), SimulatedStock::Heightfield(hf_b1), None);
    let _ = gpu_b1.sweep_batch(&[box_chords[0]], &[ball1], true);
    let (SimulatedStock::Heightfield(hf_b1_out), _) = gpu_b1.into_parts() else {
        unreachable!()
    };
    let (w_ball1_gpu, _) = measure_band_hf(&hf_b1_out);
    assert!(
        w_hf_gpu > w_ball1_gpu + 0.85,
        "GPU HF 5-deg tapered ball ({w_hf_gpu:.3}) must be much wider than straight 1mm ball ({w_ball1_gpu:.3})"
    );

    // === Backends 3 & 4: CPU vs GPU Tri-Dexel (Cardinal + Oriented Rotary Pose) ===
    let td_init = TriDexelStock::from_stock_spec(&box_spec, SimResolution::Standard).unwrap();
    let raw_td = td_init.compute_volume_mm3();
    let mut cpu_td =
        CpuExactBackend::new(SimulatedStock::TriDexel(Box::new(td_init.clone())), None);
    let mut gpu_td = WgpuComputeBackend::new(
        ctx.clone(),
        SimulatedStock::TriDexel(Box::new(td_init)),
        None,
    );

    let o_ctd = cpu_td.sweep_batch(&box_chords, &[tb5], true);
    let o_gtd = gpu_td.sweep_batch(&box_chords, &[tb5], true);
    assert!(o_ctd.mutated && o_gtd.mutated);
    assert!(
        o_ctd.violations.is_empty(),
        "CPU TD violations: {:?}",
        o_ctd.violations
    );
    assert!(
        o_gtd.violations.is_empty(),
        "GPU TD violations: {:?}",
        o_gtd.violations
    );

    let rem_ctd = raw_td - cpu_td.compute_volume_mm3();
    let rem_gtd = raw_td - gpu_td.compute_volume_mm3();
    let rel_td = (rem_gtd - rem_ctd).abs() / rem_ctd.max(1e-6);
    assert!(
        rel_td < 0.005,
        "TB5 TriDexel parity failed: cpu={rem_ctd:.4}, gpu={rem_gtd:.4}, rel={:.3}%",
        rel_td * 100.0
    );

    let (SimulatedStock::TriDexel(td_c), _) = cpu_td.into_parts() else {
        unreachable!()
    };
    let (SimulatedStock::TriDexel(td_g), _) = gpu_td.into_parts() else {
        unreachable!()
    };
    let measure_y12_td = |td: &TriDexelStock| -> f64 {
        let yp = td.y_plane();
        let iu = (((15.0 - yp.origin_u_mm) / yp.du_mm).floor() as isize)
            .clamp(0, yp.nu as isize - 1) as usize;
        let z_probe = -0.5 * yp.dv_mm;
        let iv = (((z_probe - yp.origin_v_mm) / yp.dv_mm).floor() as isize)
            .clamp(0, yp.nv as isize - 1) as usize;
        let spans = yp.ray_spans(iu, iv);
        for pair in spans.windows(2) {
            if pair[0].max_mm < 12.0 && pair[1].min_mm > 12.0 {
                return pair[1].min_mm - pair[0].max_mm;
            }
        }
        panic!("did not find Y=12 groove gap in spans {:?}", &*spans);
    };
    let z_probe = -0.5 * td_c.y_plane().dv_mm;
    let w_theory_probe = theoretical_tapered_ball_width_mm(1.0, 5.0, depth + z_probe);
    let w_td_cpu = measure_y12_td(&td_c);
    let w_td_gpu = measure_y12_td(&td_g);
    assert!((w_td_cpu - w_theory_probe).abs() <= 0.04);
    assert!((w_td_gpu - w_theory_probe).abs() <= 0.04);
    assert!((w_td_cpu - w_td_gpu).abs() <= 1e-3);

    // === Backends 5 & 6: CPU vs GPU 4th-Axis Cylindrical Rotary ===
    let r_outer = 15.0_f64;
    let rot = RotaryStockSpec {
        axis: Axis3::X,
        direction_sign: 1.0,
        axis_letter: 'A',
        center_wcs: DVec3::ZERO,
        stock_u_min: -15.0,
        stock_u_max: 15.0,
        stock_outer_radius_mm: r_outer,
        chuck_u_min: -35.0,
        chuck_u_max: -16.0,
        chuck_radius_mm: 20.0,
    };
    let cyl_spec = StockShapeSpec::Cylinder {
        axis: Axis3::X,
        center_wcs: DVec3::ZERO,
        radius_mm: r_outer,
        min_axial_mm: -15.0,
        max_axial_mm: 15.0,
        aabb_wcs: Aabb3::new(
            DVec3::new(-15.0, -15.0, -15.0),
            DVec3::new(15.0, 15.0, 15.0),
        ),
    };
    let cyl_init =
        CylindricalStock::from_stock_spec(&cyl_spec, rot, SimResolution::Standard).unwrap();
    let raw_cyl = cyl_init.current_volume_mm3();
    let mut cpu_cyl = CpuExactBackend::new(SimulatedStock::Cylindrical(cyl_init.clone()), None);
    let mut gpu_cyl =
        WgpuComputeBackend::new(ctx.clone(), SimulatedStock::Cylindrical(cyl_init), None);

    let rotary_chord = SweepChord {
        motion: SweepMotion::Linear {
            p0: DVec3::new(0.0, 0.0, r_outer - depth),
            p1: DVec3::new(0.0, 0.0, r_outer - depth),
            rotary_deg_0: 0.0,
            rotary_deg_1: 360.0,
        },
        op_idx: 0,
        is_rapid: false,
        profile_idx: 0,
        verify_tol: StockVerifyTolerances::default(),
    };

    let o_ccyl = cpu_cyl.sweep_batch(&[rotary_chord], &[tb5], true);
    let o_gcyl = gpu_cyl.sweep_batch(&[rotary_chord], &[tb5], true);
    assert!(o_ccyl.mutated && o_gcyl.mutated);
    assert!(
        o_ccyl.violations.is_empty(),
        "CPU Cyl violations: {:?}",
        o_ccyl.violations
    );
    assert!(
        o_gcyl.violations.is_empty(),
        "GPU Cyl violations: {:?}",
        o_gcyl.violations
    );

    let rem_ccyl = raw_cyl - cpu_cyl.compute_volume_mm3();
    let rem_gcyl = raw_cyl - gpu_cyl.compute_volume_mm3();
    let rel_cyl = (rem_gcyl - rem_ccyl).abs() / rem_ccyl.max(1e-6);
    assert!(
        rel_cyl < 0.015,
        "TB5 Cylindrical parity failed: cpu={rem_ccyl:.4}, gpu={rem_gcyl:.4}, rel={:.3}%",
        rel_cyl * 100.0
    );

    let (SimulatedStock::Cylindrical(cyl_c), _) = cpu_cyl.into_parts() else {
        unreachable!()
    };
    let (SimulatedStock::Cylindrical(cyl_g), _) = gpu_cyl.into_parts() else {
        unreachable!()
    };
    let (w_cyl_cpu, min_r_cpu) = measure_cyl_groove_x(&cyl_c, r_outer);
    let (w_cyl_gpu, min_r_gpu) = measure_cyl_groove_x(&cyl_g, r_outer);
    assert!((w_cyl_cpu - w_theory).abs() <= 2.5 * cyl_c.du + 0.05);
    assert!((w_cyl_gpu - w_theory).abs() <= 2.5 * cyl_g.du + 0.05);
    assert!((w_cyl_cpu - w_cyl_gpu).abs() <= 0.02);
    assert!((min_r_cpu - (r_outer - depth)).abs() <= 0.06);
    assert!((min_r_gpu - (r_outer - depth)).abs() <= 0.06);

    // === Bonus: Oriented 4th-axis rotary Tri-Dexel (`main_oriented` GPU vs CPU) ===
    let mut td_rot = TriDexelStock::from_stock_spec(&cyl_spec, SimResolution::Standard).unwrap();
    td_rot.rotary = Some(rot);
    let raw_td_rot = td_rot.compute_volume_mm3();
    let mut cpu_td_rot =
        CpuExactBackend::new(SimulatedStock::TriDexel(Box::new(td_rot.clone())), None);
    let mut gpu_td_rot =
        WgpuComputeBackend::new(ctx, SimulatedStock::TriDexel(Box::new(td_rot)), None);
    let oriented_chord = SweepChord {
        motion: SweepMotion::Linear {
            p0: DVec3::new(-4.0, 0.0, r_outer - depth),
            p1: DVec3::new(4.0, 0.0, r_outer - depth),
            rotary_deg_0: 35.0,
            rotary_deg_1: 35.0,
        },
        op_idx: 0,
        is_rapid: false,
        profile_idx: 0,
        verify_tol: StockVerifyTolerances::default(),
    };
    let o_cor = cpu_td_rot.sweep_batch(&[oriented_chord], &[tb5], true);
    let o_gor = gpu_td_rot.sweep_batch(&[oriented_chord], &[tb5], true);
    assert!(o_cor.mutated && o_gor.mutated);
    assert!(
        o_cor.violations.is_empty(),
        "CPU Oriented TD violations: {:?}",
        o_cor.violations
    );
    assert!(
        o_gor.violations.is_empty(),
        "GPU Oriented TD violations: {:?}",
        o_gor.violations
    );
    let rem_cor = raw_td_rot - cpu_td_rot.compute_volume_mm3();
    let rem_gor = raw_td_rot - gpu_td_rot.compute_volume_mm3();
    let rel_or = (rem_gor - rem_cor).abs() / rem_cor.max(1e-6);
    assert!(
        rel_or < 0.015,
        "TB5 Oriented TriDexel parity failed: cpu={rem_cor:.4}, gpu={rem_gor:.4}, rel={:.3}%",
        rel_or * 100.0
    );
}
