#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::f64::consts::TAU;

use chip_cad::{MeshImportOptions, encode_binary_stl, load_mesh_cad_document};
use chip_cam::{
    AxisAnchor, BoxAnchor27, MotionRole, RotaryAxisKind, RotaryDriveMode, Setup, StockAxis,
    StockConfig, ToolpathBuilder, WcsOriginMode, WorkOffsetSlot,
};
use chip_fixtures::sample_rotary_shaft_stl_bytes;
use chip_math::{DVec3, DisplayUnit, ParamLength};
use chip_sim::*;
use chip_tools::default_starter_tool_library;

fn push_x_cylinder_tris(
    tris: &mut Vec<[DVec3; 3]>,
    x_min: f64,
    x_max: f64,
    cy: f64,
    cz: f64,
    radius: f64,
    segs: usize,
) {
    let c0 = DVec3::new(x_min, cy, cz);
    let c1 = DVec3::new(x_max, cy, cz);
    for i in 0..segs {
        let a0 = TAU * (i as f64) / (segs as f64);
        let a1 = TAU * ((i + 1) % segs) as f64 / (segs as f64);
        let p00 = DVec3::new(x_min, cy + radius * a0.cos(), cz + radius * a0.sin());
        let p01 = DVec3::new(x_min, cy + radius * a1.cos(), cz + radius * a1.sin());
        let p10 = DVec3::new(x_max, cy + radius * a0.cos(), cz + radius * a0.sin());
        let p11 = DVec3::new(x_max, cy + radius * a1.cos(), cz + radius * a1.sin());
        tris.push([p00, p10, p11]);
        tris.push([p00, p11, p01]);
        tris.push([c0, p01, p00]);
        tris.push([c1, p10, p11]);
    }
}

fn make_box_rotary_setup_with_stub(y_pad_pos: f64, y_pad_neg: f64, z_pad: f64) -> Setup {
    let mut setup = Setup::new("s_rot_m123", "Rotary M123 Box+Stub", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27 {
            x: AxisAnchor::Min,
            y: AxisAnchor::Center,
            z: AxisAnchor::Center,
        },
    };
    setup.stock = StockConfig::RelativeBox {
        side_neg_x: ParamLength::from_mm(8.0),
        side_pos_x: ParamLength::from_mm(0.0),
        side_pos_y: ParamLength::from_mm(y_pad_pos),
        side_neg_y: ParamLength::from_mm(y_pad_neg),
        symmetric_xy: false,
        top_offset_z: ParamLength::from_mm(z_pad),
        bottom_offset_z: ParamLength::from_mm(z_pad),
        sheet_thickness_z: ParamLength::from_mm(12.0),
        round_increment_mm: None,
    };
    setup.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    setup.rotary.axis = RotaryAxisKind::XAxis;
    setup.rotary.chuck_length = ParamLength::from_mm(20.0);
    setup.rotary.chuck_diameter = ParamLength::from_mm(65.0);
    setup
}

#[test]
fn polar_heightmap_warns_on_off_axis_crankshaft_and_passes_without_blocking() {
    // Programmatic eccentric crankshaft spanning X:[8..60] inside X:[0..60] x 40 x 40 mm box stock:
    // main journals centered on X-axis + eccentric crankpin at Y=+10 mm, R=5 mm leaving axis open.
    let mut tris = Vec::new();
    push_x_cylinder_tris(&mut tris, 8.0, 22.0, 0.0, 0.0, 8.0, 36);
    push_x_cylinder_tris(&mut tris, 22.0, 26.0, 5.0, 0.0, 11.0, 36);
    push_x_cylinder_tris(&mut tris, 26.0, 42.0, 10.0, 0.0, 5.0, 36);
    push_x_cylinder_tris(&mut tris, 42.0, 46.0, 5.0, 0.0, 11.0, 36);
    push_x_cylinder_tris(&mut tris, 46.0, 60.0, 0.0, 0.0, 8.0, 36);
    let stl = encode_binary_stl("eccentric_crankshaft", &tris);
    let doc =
        load_mesh_cad_document("crankshaft.stl", &stl, &MeshImportOptions::default()).unwrap();

    // Model spans X:[8..60], Y:[-8..16], Z:[-11..11] -> pad to Y:[-20..20], Z:[-20..20] so WCS Y=0, Z=0 is rotary centerline!
    let mut setup = make_box_rotary_setup_with_stub(4.0, 12.0, 9.0);
    let resolved = setup.resolve(&doc, DisplayUnit::Millimeter).unwrap();
    let lib = default_starter_tool_library();
    let flat_6 = &lib.tools[0];

    // Safe air-only move above stock so there are 0 crashes/gouges.
    let mut b = ToolpathBuilder::new("op_air");
    b.rotary_rapid_to(DVec3::new(30.0, 0.0, 35.0), 0.0);
    b.rotary_linear_to(
        DVec3::new(40.0, 0.0, 35.0),
        90.0,
        800.0,
        35.0,
        MotionRole::Cut,
    );
    let tp = b.finish();
    let sim_ops = [SimOperationInput {
        op_id: "op_air",
        op_name: "Rotary Air Check",
        tool: flat_6,
        fallback_spindle_rpm: 12_000.0,
        intentional_edge_break_mm: 0.0,
        toolpath: &tp,
    }];

    // 1. Polar Heightmap MUST emit a non-critical warning recommending Tri-Dexel.
    let polar_res = run_setup_simulation(&SetupSimulationInput {
        engine: SimEngineKind::Heightmap,
        backend_choice: SimComputeBackendChoice::Cpu,
        resolution: SimResolution::Standard,
        ..SetupSimulationInput::new(&doc, &resolved, &sim_ops)
    })
    .unwrap();
    assert_eq!(
        polar_res.critical_error_count(),
        0,
        "polar centerline void advisory must never block passed=true: {:#?}",
        polar_res.diagnostics
    );
    let void_diag = polar_res
        .diagnostics
        .iter()
        .find(|d| d.kind == SimIssueKind::PolarRotaryCenterlineVoid)
        .expect(
            "Polar simulation on eccentric crankshaft must emit PolarRotaryCenterlineVoid warning",
        );
    assert_eq!(void_diag.severity, SimSeverity::Warning);
    assert!(
        void_diag.message.contains("Tri-Dexel"),
        "warning must recommend Tri-Dexel: {}",
        void_diag.message
    );

    // 2. Tri-Dexel (3D Volumetric) MUST NOT emit PolarRotaryCenterlineVoid warning!
    let td_res = run_setup_simulation(&SetupSimulationInput {
        engine: SimEngineKind::TriDexel,
        backend_choice: SimComputeBackendChoice::Cpu,
        resolution: SimResolution::Standard,
        ..SetupSimulationInput::new(&doc, &resolved, &sim_ops)
    })
    .unwrap();
    assert_eq!(td_res.critical_error_count(), 0);
    assert!(
        !td_res
            .diagnostics
            .iter()
            .any(|d| d.kind == SimIssueKind::PolarRotaryCenterlineVoid),
        "Tri-Dexel handles off-axis voids natively and must not emit Polar warning"
    );
}

#[test]
fn rotary_part_with_8mm_holding_stub_excludes_stub_from_surface_metrics_cpu_and_gpu() {
    // Centered Ø24 mm shaft spanning X:[8..60] inside X:[0..60] x 40 x 40 mm box blank
    // leaving an intentionally unmachined 8 mm chuck holding stub X:[0..8] (~12,800 mm^3).
    let mut tris = Vec::new();
    push_x_cylinder_tris(&mut tris, 8.0, 60.0, 0.0, 0.0, 12.0, 64);
    let stl = encode_binary_stl("stubbed_shaft", &tris);
    let doc =
        load_mesh_cad_document("stubbed_shaft.stl", &stl, &MeshImportOptions::default()).unwrap();

    let mut setup = make_box_rotary_setup_with_stub(8.0, 8.0, 8.0);
    let resolved = setup.resolve(&doc, DisplayUnit::Millimeter).unwrap();
    let stock_aabb = resolved.stock.aabb_wcs();
    assert!(
        stock_aabb.min.x.abs() < 0.05 && (stock_aabb.max.x - 60.0).abs() < 0.05,
        "expected stock X:[0..60], got [{:.2}, {:.2}]",
        stock_aabb.min.x,
        stock_aabb.max.x
    );

    let lib = default_starter_tool_library();
    let flat_6 = &lib.tools[0]; // 6 mm flat endmill (R = 3 mm)

    // Turn X:[11.0..63.0] (with R=3 mm cutter covering X:[8.0..60.0] exact!) down to Z=12.0 mm
    // in continuous rotary spiral passes, leaving the 8 mm chuck stub X:[0..8] untouched!
    let mut b = ToolpathBuilder::new("op_turn");
    b.rotary_rapid_to(DVec3::new(11.0, 0.0, 32.0), 0.0);
    let step_z = [24.0, 18.0, 12.0];
    let mut cur_deg = 0.0_f64;
    for &z in &step_z {
        b.rotary_linear_to(DVec3::new(11.0, 0.0, z), cur_deg, 600.0, z, MotionRole::Cut);
        // Full 360 deg revolution at X=11.0 so the chuck-side end X=8.0 is cleared cleanly all around
        cur_deg += 360.0;
        b.rotary_linear_to(
            DVec3::new(11.0, 0.0, z),
            cur_deg,
            1200.0,
            z,
            MotionRole::Cut,
        );
        // 18 revolutions across 52 mm -> ~2.9 mm/rev (< 6 mm cutter diameter -> 100% coverage)
        let n_revs = 18usize;
        for rev in 0..n_revs {
            let x_next = 11.0 + 52.0 * ((rev + 1) as f64 / n_revs as f64);
            cur_deg += 360.0;
            b.rotary_linear_to(
                DVec3::new(x_next, 0.0, z),
                cur_deg,
                1200.0,
                z,
                MotionRole::Cut,
            );
        }
        // Final full revolution at the end to clear the far end cleanly
        cur_deg += 360.0;
        b.rotary_linear_to(
            DVec3::new(63.0, 0.0, z),
            cur_deg,
            1200.0,
            z,
            MotionRole::Cut,
        );
        b.rotary_rapid_to(DVec3::new(63.0, 0.0, 32.0), cur_deg);
        b.rotary_rapid_to(DVec3::new(11.0, 0.0, 32.0), cur_deg);
    }
    let tp = b.finish();
    let sim_ops = [SimOperationInput {
        op_id: "op_turn",
        op_name: "Rotary Turn Part",
        tool: flat_6,
        fallback_spindle_rpm: 12_000.0,
        intentional_edge_break_mm: 0.0,
        toolpath: &tp,
    }];

    // --- 1. Polar Cylindrical (CPU + GPU) ---
    let cyl_cpu = run_setup_simulation(&SetupSimulationInput {
        engine: SimEngineKind::Heightmap,
        backend_choice: SimComputeBackendChoice::Cpu,
        resolution: SimResolution::Standard,
        ..SetupSimulationInput::new(&doc, &resolved, &sim_ops)
    })
    .unwrap();
    assert_eq!(cyl_cpu.critical_error_count(), 0);
    assert!(
        !cyl_cpu
            .diagnostics
            .iter()
            .any(|d| d.kind == SimIssueKind::PolarRotaryCenterlineVoid),
        "centered shaft must emit zero PolarRotaryCenterlineVoid warnings"
    );
    let rep_cyl = cyl_cpu
        .error_report
        .as_ref()
        .expect("cylindrical error report");
    let stub_cyl = rep_cyl
        .holding_stub_volume_mm3
        .expect("cylindrical report must populate holding_stub_volume_mm3");
    let part_ex_cyl = rep_cyl
        .part_excess_volume_mm3
        .expect("cylindrical report must populate part_excess_volume_mm3");
    assert!(
        (stub_cyl - 12_800.0).abs() < 600.0,
        "expected ~12,800 mm^3 8 mm box stub, got {stub_cyl:.1}"
    );
    assert!(
        part_ex_cyl < 1_000.0,
        "machined part excess should be small (not folded with 12,800 mm^3 stub), got {part_ex_cyl:.1}"
    );
    assert!(
        rep_cyl.rms_error_mm < 0.25,
        "stub must not hijack cylindrical RMS, got {:.4}",
        rep_cyl.rms_error_mm
    );
    assert!(
        rep_cyl.max_excess_mm < 1.0,
        "stub corner (+28.284 mm) must not hijack MaxExcess, got {:.4}",
        rep_cyl.max_excess_mm
    );
    assert!(
        rep_cyl.in_tolerance_surface_pct >= 90.0,
        "machined part In-Tol should be >=90%, got {:.2}%",
        rep_cyl.in_tolerance_surface_pct
    );

    #[cfg(feature = "gpu-compute")]
    if GpuSimContext::shared_headless().is_some() {
        let cyl_gpu = run_setup_simulation(&SetupSimulationInput {
            engine: SimEngineKind::Heightmap,
            backend_choice: SimComputeBackendChoice::Gpu,
            resolution: SimResolution::Standard,
            ..SetupSimulationInput::new(&doc, &resolved, &sim_ops)
        })
        .unwrap();
        let rg = cyl_gpu.error_report.as_ref().unwrap();
        assert!(
            (rg.holding_stub_volume_mm3.unwrap() - stub_cyl).abs() < 25.0,
            "cylindrical GPU stub parity"
        );
        assert!(
            (rg.part_excess_volume_mm3.unwrap() - part_ex_cyl).abs() < 25.0,
            "cylindrical GPU part_excess parity"
        );
        assert!((rg.rms_error_mm - rep_cyl.rms_error_mm).abs() < 0.02);
        assert!((rg.max_excess_mm - rep_cyl.max_excess_mm).abs() < 0.02);
    }

    // --- 2. Tri-Dexel 3D Volumetric (CPU + GPU) ---
    let td_cpu = run_setup_simulation(&SetupSimulationInput {
        engine: SimEngineKind::TriDexel,
        backend_choice: SimComputeBackendChoice::Cpu,
        resolution: SimResolution::Standard,
        ..SetupSimulationInput::new(&doc, &resolved, &sim_ops)
    })
    .unwrap();
    assert_eq!(td_cpu.critical_error_count(), 0);
    let rep_td = td_cpu
        .error_report
        .as_ref()
        .expect("Tri-Dexel error report");
    let stub_td = rep_td
        .holding_stub_volume_mm3
        .expect("Tri-Dexel report must populate holding_stub_volume_mm3");
    let part_ex_td = rep_td
        .part_excess_volume_mm3
        .expect("Tri-Dexel report must populate part_excess_volume_mm3");
    assert!(
        (stub_td - 12_800.0).abs() < 800.0,
        "Tri-Dexel expected ~12,800 mm^3 stub, got {stub_td:.1}"
    );
    assert!(
        part_ex_td < 1_500.0,
        "Tri-Dexel part excess should exclude 12,800 mm^3 stub, got {part_ex_td:.1}"
    );
    assert!(
        rep_td.max_excess_mm < 1.5,
        "Tri-Dexel MaxExcess must not be hijacked by +8.0 mm chuck stub face, got {:.4}",
        rep_td.max_excess_mm
    );
    assert!(
        rep_td.rms_error_mm < 0.3,
        "Tri-Dexel RMS must reflect machined part only, got {:.4}",
        rep_td.rms_error_mm
    );
    assert!(
        rep_td.in_tolerance_surface_pct >= 85.0,
        "Tri-Dexel part In-Tol should be >=85%, got {:.2}%",
        rep_td.in_tolerance_surface_pct
    );

    #[cfg(feature = "gpu-compute")]
    if GpuSimContext::shared_headless().is_some() {
        let td_gpu = run_setup_simulation(&SetupSimulationInput {
            engine: SimEngineKind::TriDexel,
            backend_choice: SimComputeBackendChoice::Gpu,
            resolution: SimResolution::Standard,
            ..SetupSimulationInput::new(&doc, &resolved, &sim_ops)
        })
        .unwrap();
        let rg = td_gpu.error_report.as_ref().unwrap();
        assert!(
            (rg.holding_stub_volume_mm3.unwrap() - stub_td).abs() < 50.0,
            "Tri-Dexel GPU stub parity cpu={stub_td:.1} gpu={:.1}",
            rg.holding_stub_volume_mm3.unwrap()
        );
        assert!(
            (rg.part_excess_volume_mm3.unwrap() - part_ex_td).abs() < 50.0,
            "Tri-Dexel GPU part_excess parity cpu={part_ex_td:.1} gpu={:.1}",
            rg.part_excess_volume_mm3.unwrap()
        );
        assert!((rg.rms_error_mm - rep_td.rms_error_mm).abs() < 0.03);
        assert!((rg.max_excess_mm - rep_td.max_excess_mm).abs() < 0.05);
    }
}

#[test]
fn full_length_centered_rotary_shaft_without_stub_keeps_stub_fields_none_and_zero_warnings() {
    let stl = sample_rotary_shaft_stl_bytes();
    let doc =
        load_mesh_cad_document("rotary_shaft.stl", &stl, &MeshImportOptions::default()).unwrap();

    let mut setup = Setup::new("s_full_shaft", "Full Shaft", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27 {
            x: AxisAnchor::Center,
            y: AxisAnchor::Center,
            z: AxisAnchor::Center,
        },
    };
    setup.stock = StockConfig::RelativeCylinder {
        axis: StockAxis::X,
        radial_offset: ParamLength::from_mm(1.0),
        top_offset: ParamLength::from_mm(0.0),
        bottom_offset: ParamLength::from_mm(0.0),
    };
    setup.rotary.mode = RotaryDriveMode::TwoLinearPlusRotary;
    setup.rotary.axis = RotaryAxisKind::XAxis;
    let resolved = setup.resolve(&doc, DisplayUnit::Millimeter).unwrap();

    let lib = default_starter_tool_library();
    let flat_6 = &lib.tools[0];
    let mut b = ToolpathBuilder::new("op_noop");
    b.rotary_rapid_to(DVec3::new(0.0, 0.0, 35.0), 0.0);
    let tp = b.finish();
    let sim_ops = [SimOperationInput {
        op_id: "op_noop",
        op_name: "Air",
        tool: flat_6,
        fallback_spindle_rpm: 12_000.0,
        intentional_edge_break_mm: 0.0,
        toolpath: &tp,
    }];

    for engine in [SimEngineKind::Heightmap, SimEngineKind::TriDexel] {
        let res = run_setup_simulation(&SetupSimulationInput {
            engine,
            backend_choice: SimComputeBackendChoice::Cpu,
            resolution: SimResolution::Standard,
            ..SetupSimulationInput::new(&doc, &resolved, &sim_ops)
        })
        .unwrap();
        assert_eq!(res.critical_error_count(), 0);
        assert!(
            !res.diagnostics
                .iter()
                .any(|d| d.kind == SimIssueKind::PolarRotaryCenterlineVoid),
            "centered rotary shaft must never emit PolarRotaryCenterlineVoid"
        );
        let rep = res.error_report.as_ref().unwrap();
        assert!(
            rep.holding_stub_volume_mm3.is_none(),
            "{engine:?}: full-length rotary shaft with no stub must leave holding_stub_volume_mm3 = None, got {:?}",
            rep.holding_stub_volume_mm3
        );
        assert!(
            rep.part_excess_volume_mm3.is_none(),
            "{engine:?}: full-length rotary shaft with no stub must leave part_excess_volume_mm3 = None"
        );
    }
}
