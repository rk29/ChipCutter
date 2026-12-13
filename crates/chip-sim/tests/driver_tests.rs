#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::f64::consts::PI;

use chip_cad::{
    CadDocument, CadKernel, MeshImportOptions, MonstertruckKernel, load_mesh_cad_document,
};
use chip_cam::{
    AxisAnchor, BoxAnchor27, ClEvent, MotionRole, RotaryAxisKind, RotaryDriveMode, Setup,
    StockAxis, StockConfig, ToolpathBuilder, WcsOriginMode, WorkOffsetSlot, XyArcMove,
};
use chip_fixtures::{sample_machined_plate_step, sample_rotary_shaft_stl_bytes};
use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, DVec2, DVec3, DisplayUnit, ParamLength, approx_eq};
use chip_stock::{
    DexelSpan, RAW_STOCK_SIDE_COLOR, RAW_STOCK_TOP_COLOR, UNCUT_OP_IDX, deviation_to_heatmap_rgba,
    subtract_dexel_interval, tessellate_cylindrical_stock_mesh,
    tessellate_cylindrical_stock_mesh_colored, tessellate_tridexel_stock_mesh,
};
use chip_tools::{CutterGeometry, default_starter_tool_library};

use chip_sim::{SimIssueKind, SimVerificationConfig};

use chip_sim::*;

#[test]
fn tridexel_slot_cut_undercut_split_and_watertight_meshing_are_accurate() {
    let lib = default_starter_tool_library();
    let flat_6 = &lib.tools[0];

    let mut setup = Setup::new("s1", "Slot Test", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(100.0),
        depth_y: ParamLength::from_mm(100.0),
        height_z: ParamLength::from_mm(20.0),
        xy_align: chip_cam::FixedBoxXyAlign::CenterXy,
        z_align: chip_cam::FixedBoxZAlign::default(),
    };
    let empty_doc = CadDocument::empty();
    let resolved = setup.resolve(&empty_doc, DisplayUnit::Millimeter).unwrap();

    let mut b = ToolpathBuilder::new("op_slot");
    b.push_event(ClEvent::SpindleStart {
        rpm: 12_000.0,
        direction: chip_tools::SpindleDirection::Cw,
    });
    b.rapid_to(DVec3::new(-10.0, 0.0, 5.0));
    b.linear_to(DVec3::new(-10.0, 0.0, -5.0), 300.0, MotionRole::Plunge);
    b.linear_to(DVec3::new(10.0, 0.0, -5.0), 1000.0, MotionRole::Cut);
    b.rapid_to(DVec3::new(10.0, 0.0, 5.0));
    let tp = b.finish();

    let sim = run_setup_simulation(&SetupSimulationInput {
        doc: &empty_doc,
        setup: &resolved,
        target_bodies: &[],
        fixtures: &[],
        operations: &[SimOperationInput {
            op_id: "op_slot",
            op_name: "Slot",
            tool: flat_6,
            fallback_spindle_rpm: 12_000.0,
            toolpath: &tp,
            intentional_edge_break_mm: 0.0,
            source_provenance: None,
        }],
        resolution: SimResolution::Standard,
        kinematics: MachineKinematicsConfig::default(),
        verify_config: SimVerificationConfig::default(),
        initial_stock: None,
        initial_raw_volume_mm3: None,
        carried_over_from_setup: None,
        cancel: None,
        engine: SimEngineKind::TriDexel,
        ..SetupSimulationInput::new(&empty_doc, &resolved, &[])
    })
    .unwrap();

    assert_eq!(sim.engine, SimEngineKind::TriDexel);
    assert!(!sim.has_critical_errors(), "diags: {:?}", sim.diagnostics);

    let expected_removed = (20.0 * 6.0 + PI * 9.0) * 5.0;
    let rel_err = (sim.removed_volume_mm3 - expected_removed).abs() / expected_removed;
    assert!(
        rel_err < 0.035,
        "Standard removed vol {:.2} vs expected {:.2} (err {:.2}%)",
        sim.removed_volume_mm3,
        expected_removed,
        rel_err * 100.0
    );

    let sim_fine = run_setup_simulation(&SetupSimulationInput {
        doc: &empty_doc,
        setup: &resolved,
        target_bodies: &[],
        fixtures: &[],
        operations: &[SimOperationInput {
            op_id: "op_slot",
            op_name: "Slot",
            tool: flat_6,
            fallback_spindle_rpm: 12_000.0,
            toolpath: &tp,
            intentional_edge_break_mm: 0.0,
            source_provenance: None,
        }],
        resolution: SimResolution::Fine,
        kinematics: MachineKinematicsConfig::default(),
        verify_config: SimVerificationConfig::default(),
        initial_stock: None,
        initial_raw_volume_mm3: None,
        carried_over_from_setup: None,
        cancel: None,
        engine: SimEngineKind::TriDexel,
        ..SetupSimulationInput::new(&empty_doc, &resolved, &[])
    })
    .unwrap();
    let fine_err = (sim_fine.removed_volume_mm3 - expected_removed).abs() / expected_removed;
    assert!(
        fine_err < 0.015,
        "Fine removed vol {:.2} vs expected {:.2} (err {:.2}%)",
        sim_fine.removed_volume_mm3,
        expected_removed,
        fine_err * 100.0
    );

    let td = sim.as_tridexel().unwrap();
    let mesh = tessellate_tridexel_stock_mesh(td, true);
    assert!(mesh.vertices.len() > 100);
    assert_eq!(mesh.indices.len() % 3, 0);

    let mut ray = vec![DexelSpan::new(-20.0, 0.0, UNCUT_OP_IDX, UNCUT_OP_IDX)];
    let rem = subtract_dexel_interval(&mut ray, -12.0, -8.0, 0);
    assert!((rem - 4.0).abs() < 1e-12);
    assert_eq!(ray.len(), 2, "undercut must split span into 2 intervals");
    assert!((ray[0].max_mm - (-12.0)).abs() < 1e-12);
    assert!((ray[1].min_mm - (-8.0)).abs() < 1e-12);
}

#[test]
fn tridexel_fault_injection_catches_rapid_crash_and_vertical_wall_target_gouge() {
    let step = sample_machined_plate_step().unwrap();
    let doc = MonstertruckKernel
        .load_step_bytes("plate.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .unwrap();
    let lib = default_starter_tool_library();
    let flat_6 = &lib.tools[0];

    let mut setup = Setup::new("s1", "Fault Test", WorkOffsetSlot::G54);
    let resolved = setup.resolve(&doc, DisplayUnit::Millimeter).unwrap();
    let maabb = resolved.model_aabb_wcs;
    let center = maabb.center();

    let mut b = ToolpathBuilder::new("op_bad");
    b.push_event(ClEvent::SpindleStart {
        rpm: 12_000.0,
        direction: chip_tools::SpindleDirection::Cw,
    });
    b.rapid_to(DVec3::new(center.x, center.y, maabb.max.z + 15.0));
    b.rapid_to(DVec3::new(center.x, center.y, maabb.max.z - 5.0));
    b.linear_to(
        DVec3::new(center.x + 15.0, center.y, maabb.max.z - 5.0),
        800.0,
        MotionRole::Cut,
    );
    let tp = b.finish();

    let sim = run_setup_simulation(&SetupSimulationInput {
        doc: &doc,
        setup: &resolved,
        target_bodies: &[],
        fixtures: &[],
        operations: &[SimOperationInput {
            op_id: "op_bad",
            op_name: "Bad Cut",
            tool: flat_6,
            fallback_spindle_rpm: 12_000.0,
            toolpath: &tp,
            intentional_edge_break_mm: 0.0,
            source_provenance: None,
        }],
        resolution: SimResolution::Standard,
        kinematics: MachineKinematicsConfig::default(),
        verify_config: SimVerificationConfig::default(),
        initial_stock: None,
        initial_raw_volume_mm3: None,
        carried_over_from_setup: None,
        cancel: None,
        engine: SimEngineKind::TriDexel,
        ..SetupSimulationInput::new(&doc, &resolved, &[])
    })
    .unwrap();

    let counts = sim.diagnostic_counts();
    assert!(counts.has_critical_errors());
    assert!(
        counts.has_kind(SimIssueKind::RapidIntoStock),
        "expected RapidIntoStock diagnostic: {:?}",
        sim.diagnostics
    );
    assert!(
        counts.has_kind(SimIssueKind::TargetModelGouge),
        "expected TargetModelGouge diagnostic: {:?}",
        sim.diagnostics
    );
}

#[test]
fn cylindrical_stock_turning_volume_and_chucked_square_bar_are_exact() {
    let lib = default_starter_tool_library();
    let flat_6mm = &lib.tools[0];

    let mut setup = Setup::new("s_rot", "Rotary A", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27 {
            x: AxisAnchor::Center,
            y: AxisAnchor::Center,
            z: AxisAnchor::Center,
        },
    };
    setup.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(44.0),
        length: ParamLength::from_mm(80.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup.rotary.mode = RotaryDriveMode::TwoLinearPlusRotary;
    setup.rotary.axis = RotaryAxisKind::XAxis;

    let doc = CadDocument::empty();
    let resolved = setup.resolve(&doc, DisplayUnit::Millimeter).unwrap();
    assert!(resolved.rotary.is_some());

    let mut b = ToolpathBuilder::new("op_turn");
    b.rapid_to(DVec3::new(-10.0, 0.0, 30.0));
    b.linear_to(DVec3::new(-10.0, 0.0, 18.0), 400.0, MotionRole::Plunge);
    b.rotary_linear_to(
        DVec3::new(-10.0, 0.0, 18.0),
        360.0,
        800.0,
        18.0,
        MotionRole::Cut,
    );
    let n_turns = 10usize;
    let steps = n_turns * 36;
    for s in 1..=steps {
        let frac = s as f64 / steps as f64;
        let x = -10.0 + 20.0 * frac;
        let deg = 360.0 + 360.0 * n_turns as f64 * frac;
        b.rotary_linear_to(DVec3::new(x, 0.0, 18.0), deg, 800.0, 18.0, MotionRole::Cut);
    }
    b.rotary_linear_to(
        DVec3::new(10.0, 0.0, 18.0),
        360.0 * (n_turns as f64 + 2.0),
        800.0,
        18.0,
        MotionRole::FinishCut,
    );
    b.rapid_to(DVec3::new(10.0, 0.0, 30.0));
    let tp = b.finish();

    let sim = run_setup_simulation(&SetupSimulationInput {
        doc: &doc,
        setup: &resolved,
        target_bodies: &[],
        fixtures: &[],
        operations: &[SimOperationInput {
            op_id: "op_turn",
            op_name: "Rotary Turn Groove",
            tool: flat_6mm,
            fallback_spindle_rpm: 12_000.0,
            intentional_edge_break_mm: 0.0,
            toolpath: &tp,
            source_provenance: None,
        }],
        resolution: SimResolution::Standard,
        kinematics: MachineKinematicsConfig::default(),
        verify_config: SimVerificationConfig::default(),
        initial_stock: None,
        initial_raw_volume_mm3: None,
        carried_over_from_setup: None,
        cancel: None,
        ..SetupSimulationInput::new(&doc, &resolved, &[])
    })
    .unwrap();

    assert_eq!(
        sim.critical_error_count(),
        0,
        "Clean rotary turning groove should have 0 crashes, got: {:#?}",
        sim.diagnostics
    );
    let exact_v = PI * (22.0_f64.powi(2) - 18.0_f64.powi(2)) * 26.0;
    let err_pct = ((sim.removed_volume_mm3 - exact_v).abs() / exact_v) * 100.0;
    assert!(
        err_pct < 3.0,
        "Removed volume {:.1} mm³ should match analytical {:.1} mm³ within 3% (err={err_pct:.2}%)",
        sim.removed_volume_mm3,
        exact_v
    );

    let cyl_stock = sim.as_cylindrical().unwrap();
    let mesh = tessellate_cylindrical_stock_mesh(cyl_stock, true, 45.0);
    assert!(mesh.vertices.len() > 1_000);
    assert_eq!(mesh.indices.len() % 3, 0);

    let mut sq_setup = Setup::new("s_sq", "Square Bar", WorkOffsetSlot::G54);
    sq_setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27 {
            x: AxisAnchor::Center,
            y: AxisAnchor::Center,
            z: AxisAnchor::Center,
        },
    };
    sq_setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(120.0),
        depth_y: ParamLength::from_mm(100.0),
        height_z: ParamLength::from_mm(100.0),
        xy_align: chip_cam::FixedBoxXyAlign::CenterXy,
        z_align: chip_cam::FixedBoxZAlign::CenterZ,
    };
    sq_setup.rotary.mode = RotaryDriveMode::Indexed3Plus1;
    sq_setup.rotary.axis = RotaryAxisKind::XAxis;
    let sq_res = sq_setup.resolve(&doc, DisplayUnit::Millimeter).unwrap();
    let sq_cyl = CylindricalStock::from_stock_spec(
        &stock_shape_spec_from_cam(&sq_res.stock),
        rotary_stock_spec_from_cam(sq_res.rotary.unwrap()),
        SimResolution::Standard,
    )
    .unwrap();
    assert!(
        approx_eq(sq_cyl.initial_volume_mm3(), 1_200_000.0, 2_000.0),
        "Square bar polar volume should be ~1,200,000 mm³, got {:.1}",
        sq_cyl.initial_volume_mm3()
    );
}

#[test]
fn fault_injection_catches_rotary_rapid_crash_and_target_gouge() {
    let stl = sample_rotary_shaft_stl_bytes();
    let doc =
        load_mesh_cad_document("rotary_shaft.stl", &stl, &MeshImportOptions::default()).unwrap();
    let lib = default_starter_tool_library();
    let flat_6mm = &lib.tools[0];

    let mut setup = Setup::new("s_shaft", "Rotary Shaft", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27 {
            x: AxisAnchor::Center,
            y: AxisAnchor::Center,
            z: AxisAnchor::Center,
        },
    };
    setup.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(44.0),
        length: ParamLength::from_mm(80.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    setup.rotary.axis = RotaryAxisKind::XAxis;
    let resolved = setup.resolve(&doc, DisplayUnit::Millimeter).unwrap();

    let mut b = ToolpathBuilder::new("op_fault");
    b.rapid_to(DVec3::new(0.0, 0.0, 35.0));
    b.rapid_to(DVec3::new(0.0, 0.0, 17.0));
    b.linear_to(DVec3::new(0.0, 0.0, 10.0), 400.0, MotionRole::Cut);
    b.rapid_to(DVec3::new(0.0, 0.0, 35.0));
    let tp = b.finish();

    let sim = run_setup_simulation(&SetupSimulationInput {
        doc: &doc,
        setup: &resolved,
        target_bodies: &[],
        fixtures: &[],
        operations: &[SimOperationInput {
            op_id: "op_fault",
            op_name: "Fault Injection",
            tool: flat_6mm,
            fallback_spindle_rpm: 10_000.0,
            intentional_edge_break_mm: 0.0,
            toolpath: &tp,
            source_provenance: None,
        }],
        resolution: SimResolution::Standard,
        kinematics: MachineKinematicsConfig::default(),
        verify_config: SimVerificationConfig::default(),
        initial_stock: None,
        initial_raw_volume_mm3: None,
        carried_over_from_setup: None,
        cancel: None,
        ..SetupSimulationInput::new(&doc, &resolved, &[])
    })
    .unwrap();

    let counts = sim.diagnostic_counts();
    assert!(
        counts.has_kind(SimIssueKind::RapidIntoStock),
        "Must detect rotary RapidIntoStock, got: {:#?}",
        sim.diagnostics
    );
    assert!(
        counts.has_kind(SimIssueKind::TargetModelGouge),
        "Must detect rotary TargetModelGouge on shaft STL, got: {:#?}",
        sim.diagnostics
    );
}

#[test]
fn off_centerline_simultaneous_4axis_fault_injection_catches_flank_gouge_and_holder_crash() {
    let stl = chip_fixtures::sample_helical_flute_shaft_stl_bytes();
    let doc = load_mesh_cad_document(
        "helical_flute_shaft.stl",
        &stl,
        &MeshImportOptions::default(),
    )
    .unwrap();
    assert!(doc.meshes[0].diagnostics.is_watertight);
    let lib = default_starter_tool_library();
    let flat_6mm = &lib.tools[0];

    let mut setup = Setup::new("s_helical", "Helical Shaft", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(42.0),
        length: ParamLength::from_mm(80.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    setup.rotary.axis = RotaryAxisKind::XAxis;
    let resolved = setup.resolve(&doc, DisplayUnit::Millimeter).unwrap();

    let mut b = ToolpathBuilder::new("op_4ax_fault");
    b.rotary_rapid_to(DVec3::new(0.0, 8.0, 35.0), 0.0);
    b.rotary_linear_to(DVec3::new(0.0, 8.0, 9.0), 0.0, 400.0, 12.0, MotionRole::Cut);
    b.rotary_linear_to(
        DVec3::new(10.0, 8.0, 9.0),
        45.0,
        400.0,
        12.0,
        MotionRole::Cut,
    );
    b.rotary_rapid_to(DVec3::new(10.0, 8.0, 35.0), 45.0);
    b.rotary_rapid_to(DVec3::new(-32.0, -7.0, 35.0), 45.0);
    b.rotary_linear_to(
        DVec3::new(-32.0, -7.0, -25.0),
        45.0,
        300.0,
        20.0,
        MotionRole::Plunge,
    );
    let tp = b.finish();

    let sim = run_setup_simulation(&SetupSimulationInput {
        doc: &doc,
        setup: &resolved,
        target_bodies: &[],
        fixtures: &[],
        operations: &[SimOperationInput {
            op_id: "op_4ax_fault",
            op_name: "Off-Centerline Faults",
            tool: flat_6mm,
            fallback_spindle_rpm: 10_000.0,
            intentional_edge_break_mm: 0.0,
            toolpath: &tp,
            source_provenance: None,
        }],
        resolution: SimResolution::Standard,
        kinematics: MachineKinematicsConfig::default(),
        verify_config: SimVerificationConfig::default(),
        initial_stock: None,
        initial_raw_volume_mm3: None,
        carried_over_from_setup: None,
        cancel: None,
        ..SetupSimulationInput::new(&doc, &resolved, &[])
    })
    .unwrap();

    let counts = sim.diagnostic_counts();
    assert!(
        counts.has_kind(SimIssueKind::TargetModelGouge),
        "Off-centerline 4-axis verifier must catch helical flank gouge, got: {:#?}",
        sim.diagnostics
    );
    assert!(
        counts.has_kind(SimIssueKind::HolderCollision),
        "Off-centerline 4-axis verifier must catch deep holder crash, got: {:#?}",
        sim.diagnostics
    );
}

#[test]
fn cylindrical_error_heatmap_tessellation_colors_in_tol_excess_and_gouge_bands() {
    let mut setup = Setup::new("s_hm", "Rotary Heatmap", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(40.0),
        length: ParamLength::from_mm(60.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    setup.rotary.axis = RotaryAxisKind::XAxis;

    let doc = CadDocument::empty();
    let resolved = setup.resolve(&doc, DisplayUnit::Millimeter).unwrap();
    let mut stock = CylindricalStock::from_stock_spec(
        &stock_shape_spec_from_cam(&resolved.stock),
        rotary_stock_spec_from_cam(resolved.rotary.unwrap()),
        SimResolution::Standard,
    )
    .unwrap();

    let nu = stock.nu;
    let nt = stock.ntheta;
    for iu in 0..nu {
        for it in 0..nt {
            let idx = iu * nt + it;
            stock.r_target[idx] = 18.0_f32;
            stock.r_stock[idx] = if iu < nu / 3 {
                19.0_f32
            } else if iu < (2 * nu) / 3 {
                18.0_f32
            } else {
                17.0_f32
            };
        }
    }

    let hm_mesh = tessellate_cylindrical_stock_mesh_colored(
        &stock,
        SimStockColorMode::ErrorHeatmap {
            tolerance_mm: 0.05,
            max_scale_mm: 1.0,
        },
        0.0,
    );
    let green = deviation_to_heatmap_rgba(0.0, 0.05, 1.0);
    let blue = deviation_to_heatmap_rgba(1.0, 0.05, 1.0);
    let red = deviation_to_heatmap_rgba(-1.0, 0.05, 1.0);
    let close = |a: [f32; 4], b: [f32; 4]| {
        (a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3 && (a[2] - b[2]).abs() < 1e-3
    };
    assert!(hm_mesh.vertices.iter().any(|v| close(v.color_rgba, green)));
    assert!(hm_mesh.vertices.iter().any(|v| close(v.color_rgba, blue)));
    assert!(hm_mesh.vertices.iter().any(|v| close(v.color_rgba, red)));

    let metal_mesh =
        tessellate_cylindrical_stock_mesh_colored(&stock, SimStockColorMode::Metallic, 0.0);
    assert!(metal_mesh.vertices.iter().all(|v| {
        close(v.color_rgba, RAW_STOCK_TOP_COLOR) || close(v.color_rgba, RAW_STOCK_SIDE_COLOR)
    }));
}

#[test]
fn unified_playback_cursor_matches_full_reconstruction_across_all_three_stock_engines() {
    let lib = default_starter_tool_library();
    let flat_6mm = &lib.tools[0];
    let doc = CadDocument::empty();

    // 1. 3-axis Box Setup (tested on both Heightfield and TriDexel)
    let mut setup_3ax = Setup::new("s_3ax", "3-Axis Scrub", WorkOffsetSlot::G54);
    setup_3ax.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup_3ax.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(100.0),
        depth_y: ParamLength::from_mm(100.0),
        height_z: ParamLength::from_mm(20.0),
        xy_align: chip_cam::FixedBoxXyAlign::CenterXy,
        z_align: chip_cam::FixedBoxZAlign::CenterZ,
    };
    let resolved_3ax = setup_3ax.resolve(&doc, DisplayUnit::Millimeter).unwrap();

    let mut b3 = ToolpathBuilder::new("op_3ax");
    b3.rapid_to(DVec3::new(-25.0, 0.0, 10.0));
    b3.linear_to(DVec3::new(-25.0, 0.0, -5.0), 300.0, MotionRole::Plunge);
    b3.linear_to(DVec3::new(25.0, 0.0, -5.0), 600.0, MotionRole::Cut);
    b3.arc_xy_to(XyArcMove {
        end_wcs: DVec3::new(-25.0, 0.0, -5.0),
        center_xy: DVec2::ZERO,
        radius_mm: 25.0,
        ccw: true,
        turns: 0,
        feed_mm_min: 600.0,
        role: MotionRole::Cut,
    });
    b3.rapid_to(DVec3::new(-25.0, 0.0, 10.0));
    let tp3 = b3.finish();

    // 2. 4-axis Rotary Cylinder Setup (Cylindrical engine)
    let mut setup_4ax = Setup::new("s_4ax", "4-Axis Scrub", WorkOffsetSlot::G54);
    setup_4ax.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup_4ax.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(40.0),
        length: ParamLength::from_mm(60.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup_4ax.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    setup_4ax.rotary.axis = RotaryAxisKind::XAxis;
    let resolved_4ax = setup_4ax.resolve(&doc, DisplayUnit::Millimeter).unwrap();

    let mut b4 = ToolpathBuilder::new("op_4ax");
    b4.rotary_rapid_to(DVec3::new(-20.0, 0.0, 26.0), 0.0);
    b4.rotary_linear_to(
        DVec3::new(-20.0, 0.0, 16.0),
        0.0,
        400.0,
        16.0,
        MotionRole::Plunge,
    );
    b4.rotary_linear_to(
        DVec3::new(20.0, 0.0, 16.0),
        180.0,
        600.0,
        16.0,
        MotionRole::Cut,
    );
    b4.rotary_rapid_to(DVec3::new(20.0, 0.0, 26.0), 180.0);
    let tp4 = b4.finish();

    let sim_hf = run_setup_simulation(&SetupSimulationInput {
        doc: &doc,
        setup: &resolved_3ax,
        target_bodies: &[],
        fixtures: &[],
        operations: &[SimOperationInput {
            op_id: "op_3ax",
            op_name: "3-Axis Cut",
            tool: flat_6mm,
            fallback_spindle_rpm: 12_000.0,
            intentional_edge_break_mm: 0.0,
            toolpath: &tp3,
            source_provenance: None,
        }],
        resolution: SimResolution::Standard,
        kinematics: MachineKinematicsConfig::default(),
        verify_config: SimVerificationConfig::default(),
        initial_stock: None,
        initial_raw_volume_mm3: None,
        carried_over_from_setup: None,
        cancel: None,
        engine: SimEngineKind::Heightmap,
        ..SetupSimulationInput::new(&doc, &resolved_3ax, &[])
    })
    .unwrap();

    let sim_td = run_setup_simulation(&SetupSimulationInput {
        doc: &doc,
        setup: &resolved_3ax,
        target_bodies: &[],
        fixtures: &[],
        operations: &[SimOperationInput {
            op_id: "op_3ax",
            op_name: "3-Axis Cut",
            tool: flat_6mm,
            fallback_spindle_rpm: 12_000.0,
            intentional_edge_break_mm: 0.0,
            toolpath: &tp3,
            source_provenance: None,
        }],
        resolution: SimResolution::Standard,
        kinematics: MachineKinematicsConfig::default(),
        verify_config: SimVerificationConfig::default(),
        initial_stock: None,
        initial_raw_volume_mm3: None,
        carried_over_from_setup: None,
        cancel: None,
        engine: SimEngineKind::TriDexel,
        ..SetupSimulationInput::new(&doc, &resolved_3ax, &[])
    })
    .unwrap();

    let sim_cyl = run_setup_simulation(&SetupSimulationInput {
        doc: &doc,
        setup: &resolved_4ax,
        target_bodies: &[],
        fixtures: &[],
        operations: &[SimOperationInput {
            op_id: "op_4ax",
            op_name: "4-Axis Cut",
            tool: flat_6mm,
            fallback_spindle_rpm: 12_000.0,
            intentional_edge_break_mm: 0.0,
            toolpath: &tp4,
            source_provenance: None,
        }],
        resolution: SimResolution::Standard,
        kinematics: MachineKinematicsConfig::default(),
        verify_config: SimVerificationConfig::default(),
        initial_stock: None,
        initial_raw_volume_mm3: None,
        carried_over_from_setup: None,
        cancel: None,
        ..SetupSimulationInput::new(&doc, &resolved_4ax, &[])
    })
    .unwrap();

    assert!(sim_hf.as_heightfield().is_some());
    assert!(sim_td.as_tridexel().is_some());
    assert!(sim_cyl.as_cylindrical().is_some());

    for (label, sim) in [
        ("Heightfield", &sim_hf),
        ("TriDexel", &sim_td),
        ("Cylindrical", &sim_cyl),
    ] {
        let mut working = sim.final_stock.clone();
        let mut cursor: Option<StockPlaybackCursor> = None;
        let total_t = sim.timeline.total_time_sec;
        let fracs = [0.0, 0.20, 0.45, 0.70, 0.90, 0.30, 0.60, 1.0];

        for frac in fracs {
            let t = total_t * frac;
            let snap = sim.timeline.sample_at_time(t).unwrap();
            let _ = working.sync_to_scrub_snapshot(&mut cursor, sim, &snap);
            let reference = sim.reconstruct_stock_at_time(t);

            let vol_work = working.compute_volume_mm3();
            let vol_ref = reference.compute_volume_mm3();
            let tol = (sim.initial_stock_volume_mm3 * 1e-4).max(1.0);
            assert!(
                (vol_work - vol_ref).abs() <= tol,
                "{label} incremental scrub volume diverged at frac={frac}: work={vol_work:.3}, ref={vol_ref:.3}"
            );
        }
    }
}

#[cfg(feature = "gpu-compute")]
#[test]
fn gpu_vs_cpu_heightfield_end_to_end_parity_all_rules_and_cutters() {
    let step = sample_machined_plate_step().unwrap();
    let doc = MonstertruckKernel
        .load_step_bytes("plate.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .unwrap();
    let lib = default_starter_tool_library();
    let flat_6 = &lib.tools[0];
    let vbit = lib
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::ChamferMill { .. }))
        .unwrap();
    let face = lib
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::FaceMill { .. }))
        .unwrap();

    let mut setup = Setup::new("s_hf_parity", "HF Parity", WorkOffsetSlot::G54);
    let resolved = setup.resolve(&doc, DisplayUnit::Millimeter).unwrap();
    let maabb = resolved.model_aabb_wcs;
    let c = maabb.center();

    // Op 0: Clean sloped ramp + XY arc + deliberate rapid crash + target gouge
    let mut b0 = ToolpathBuilder::new("op_flat_fault");
    b0.rapid_to(DVec3::new(c.x - 12.0, c.y, maabb.max.z + 10.0));
    b0.linear_to(
        DVec3::new(c.x - 12.0, c.y, maabb.max.z - 1.5),
        300.0,
        MotionRole::Plunge,
    );
    b0.linear_to(
        DVec3::new(c.x, c.y + 4.0, maabb.max.z - 3.0),
        800.0,
        MotionRole::Cut,
    );
    b0.arc_xy_to(XyArcMove {
        end_wcs: DVec3::new(c.x + 10.0, c.y + 4.0, maabb.max.z - 3.0),
        center_xy: DVec2::new(c.x + 5.0, c.y + 4.0),
        radius_mm: 5.0,
        ccw: true,
        turns: 0,
        feed_mm_min: 700.0,
        role: MotionRole::Cut,
    });
    // Rapid crash + target gouge
    b0.rapid_to(DVec3::new(c.x, c.y - 6.0, maabb.max.z - 6.0));
    b0.rapid_to(DVec3::new(c.x, c.y - 6.0, maabb.max.z + 10.0));
    let tp0 = b0.finish();

    // Op 1: V-bit sloped climb
    let mut b1 = ToolpathBuilder::new("op_vbit");
    b1.rapid_to(DVec3::new(c.x - 8.0, c.y + 8.0, maabb.max.z + 10.0));
    b1.linear_to(
        DVec3::new(c.x - 8.0, c.y + 8.0, maabb.max.z - 3.5),
        400.0,
        MotionRole::Plunge,
    );
    b1.linear_to(
        DVec3::new(c.x + 8.0, c.y + 12.0, maabb.max.z - 0.5),
        600.0,
        MotionRole::Cut,
    );
    b1.rapid_to(DVec3::new(c.x + 8.0, c.y + 12.0, maabb.max.z + 10.0));
    let tp1 = b1.finish();

    // Op 2: Non-center-cutting FaceMill vertical plunge (Rule 5 check!)
    let mut b2 = ToolpathBuilder::new("op_face_plunge");
    b2.rapid_to(DVec3::new(c.x + 14.0, c.y - 10.0, maabb.max.z + 8.0));
    b2.linear_to(
        DVec3::new(c.x + 14.0, c.y - 10.0, maabb.max.z - 2.0),
        200.0,
        MotionRole::Plunge,
    );
    b2.rapid_to(DVec3::new(c.x + 14.0, c.y - 10.0, maabb.max.z + 8.0));
    let tp2 = b2.finish();

    let ops = [
        SimOperationInput {
            op_id: "op_flat_fault",
            op_name: "Flat Ramp & Fault",
            tool: flat_6,
            fallback_spindle_rpm: 12_000.0,
            intentional_edge_break_mm: 0.0,
            toolpath: &tp0,
            source_provenance: None,
        },
        SimOperationInput {
            op_id: "op_vbit",
            op_name: "V-Carve Climb",
            tool: vbit,
            fallback_spindle_rpm: 14_000.0,
            intentional_edge_break_mm: 0.0,
            toolpath: &tp1,
            source_provenance: None,
        },
        SimOperationInput {
            op_id: "op_face_plunge",
            op_name: "Face Plunge Rule 5",
            tool: face,
            fallback_spindle_rpm: 8_000.0,
            intentional_edge_break_mm: 0.0,
            toolpath: &tp2,
            source_provenance: None,
        },
    ];

    let input = SetupSimulationInput {
        doc: &doc,
        setup: &resolved,
        target_bodies: &[],
        fixtures: &[],
        operations: &ops,
        resolution: SimResolution::Standard,
        kinematics: MachineKinematicsConfig::default(),
        verify_config: SimVerificationConfig::default(),
        initial_stock: None,
        initial_raw_volume_mm3: None,
        carried_over_from_setup: None,
        cancel: None,
        ..SetupSimulationInput::new(&doc, &resolved, &[])
    };

    let sim_cpu = run_setup_simulation(&SetupSimulationInput {
        engine: SimEngineKind::Heightmap,
        backend_choice: SimComputeBackendChoice::Cpu,
        ..input
    })
    .unwrap();
    let sim_gpu = run_setup_simulation(&SetupSimulationInput {
        engine: SimEngineKind::Heightmap,
        backend_choice: SimComputeBackendChoice::Gpu,
        ..input
    })
    .unwrap();

    assert!(!sim_cpu.active_backend.is_gpu);
    assert!(sim_gpu.active_backend.is_gpu);

    let vol_err = (sim_gpu.remaining_stock_volume_mm3 - sim_cpu.remaining_stock_volume_mm3).abs()
        / sim_cpu.remaining_stock_volume_mm3.max(1.0);
    assert!(
        vol_err < 0.0005,
        "Heightfield E2E volume parity failed: cpu={:.3}, gpu={:.3}, err={:.5}%",
        sim_cpu.remaining_stock_volume_mm3,
        sim_gpu.remaining_stock_volume_mm3,
        vol_err * 100.0
    );

    let hf_cpu = sim_cpu.as_heightfield().unwrap();
    let hf_gpu = sim_gpu.as_heightfield().unwrap();
    let mut max_delta = 0.0_f64;
    let mut worst = (0usize, 0usize, 0.0_f32, 0.0_f32, 0u32, 0u32);
    for (idx, (zc, zg)) in hf_cpu.z_stock.iter().zip(hf_gpu.z_stock.iter()).enumerate() {
        assert_eq!(zc.is_finite(), zg.is_finite());
        if zc.is_finite() {
            let d = (f64::from(*zg) - f64::from(*zc)).abs();
            if d > max_delta {
                max_delta = d;
                worst = (
                    idx % hf_cpu.nx,
                    idx / hf_cpu.nx,
                    *zc,
                    *zg,
                    hf_cpu.last_op_idx[idx],
                    hf_gpu.last_op_idx[idx],
                );
            }
        }
    }
    assert!(
        max_delta <= 2e-3,
        "Heightfield E2E max cell delta {max_delta:.6} mm > 2e-3 mm at ({}, {}) wcs=({:.4},{:.4}) origin=({:.4},{:.4},{:.4}) d=({:.5},{:.5}) c=({:.4},{:.4},{:.4}) maxz={:.4}: cpu={} (op {}), gpu={} (op {})",
        worst.0,
        worst.1,
        hf_cpu.origin_wcs.x + (worst.0 as f64 + 0.5) * hf_cpu.dx_mm,
        hf_cpu.origin_wcs.y + (worst.1 as f64 + 0.5) * hf_cpu.dy_mm,
        hf_cpu.origin_wcs.x,
        hf_cpu.origin_wcs.y,
        hf_cpu.origin_wcs.z,
        hf_cpu.dx_mm,
        hf_cpu.dy_mm,
        c.x,
        c.y,
        c.z,
        maabb.max.z,
        worst.2,
        worst.4,
        worst.3,
        worst.5
    );

    // Identical Rule 1-5 diagnostic counts & severities
    assert_eq!(
        sim_cpu.diagnostics.len(),
        sim_gpu.diagnostics.len(),
        "Diagnostic count mismatch:\nCPU: {:#?}\nGPU: {:#?}",
        sim_cpu.diagnostics,
        sim_gpu.diagnostics
    );
    for (dc, dg) in sim_cpu.diagnostics.iter().zip(sim_gpu.diagnostics.iter()) {
        assert_eq!(dc.kind, dg.kind);
        assert_eq!(dc.severity, dg.severity);
        assert_eq!(dc.op_idx, dg.op_idx);
    }
    assert!(
        sim_gpu.has_issue(SimIssueKind::UnsafeVerticalPlunge),
        "Rule 5 must fire identically on GPU backend"
    );
}

#[cfg(feature = "gpu-compute")]
#[test]
fn gpu_vs_cpu_cylindrical_end_to_end_parity_rotary_shaft_wrapped_and_4axis_sim() {
    let lib = default_starter_tool_library();
    let flat_6 = &lib.tools[0];
    let vbit = lib
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::ChamferMill { .. }))
        .unwrap();

    // Case 1: Rotary shaft turning + wrapped V-engraving + rapid/gouge/chuck faults
    let stl_shaft = sample_rotary_shaft_stl_bytes();
    let doc_shaft = load_mesh_cad_document(
        "rotary_shaft.stl",
        &stl_shaft,
        &MeshImportOptions::default(),
    )
    .unwrap();
    let mut setup_shaft = Setup::new("s_shaft_gpu", "Rotary Shaft GPU", WorkOffsetSlot::G54);
    setup_shaft.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup_shaft.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(44.0),
        length: ParamLength::from_mm(80.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup_shaft.rotary.mode = RotaryDriveMode::TwoLinearPlusRotary;
    setup_shaft.rotary.axis = RotaryAxisKind::XAxis;
    setup_shaft.rotary.chuck_length = ParamLength::from_mm(20.0);
    setup_shaft.rotary.chuck_diameter = ParamLength::from_mm(65.0);
    let res_shaft = setup_shaft
        .resolve(&doc_shaft, DisplayUnit::Millimeter)
        .unwrap();

    let mut bt = ToolpathBuilder::new("op_turn_wrap");
    bt.rotary_rapid_to(DVec3::new(-12.0, 0.0, 32.0), 0.0);
    bt.rotary_linear_to(
        DVec3::new(-12.0, 0.0, 19.0),
        0.0,
        400.0,
        19.0,
        MotionRole::Plunge,
    );
    bt.rotary_linear_to(
        DVec3::new(12.0, 0.0, 19.0),
        360.0,
        800.0,
        19.0,
        MotionRole::Cut,
    );
    // Rapid crash + target gouge + chuck collision
    bt.rotary_rapid_to(DVec3::new(0.0, 0.0, 11.0), 360.0);
    bt.rotary_rapid_to(DVec3::new(0.0, 0.0, 35.0), 360.0);
    bt.rotary_rapid_to(DVec3::new(-46.0, 0.0, 24.0), 360.0);
    let tp_turn = bt.finish();

    // Wrapped V-bit engraving groove around cylinder
    let mut bw = ToolpathBuilder::new("op_wrapped");
    bw.rotary_rapid_to(DVec3::new(-8.0, 0.0, 26.0), 45.0);
    bw.rotary_linear_to(
        DVec3::new(-8.0, 0.0, 17.5),
        45.0,
        350.0,
        17.5,
        MotionRole::Plunge,
    );
    bw.rotary_linear_to(
        DVec3::new(8.0, 0.0, 17.5),
        225.0,
        600.0,
        17.5,
        MotionRole::Cut,
    );
    bw.rotary_rapid_to(DVec3::new(8.0, 0.0, 26.0), 225.0);
    let tp_wrap = bw.finish();

    let ops_shaft = [
        SimOperationInput {
            op_id: "op_turn_wrap",
            op_name: "Rotary Turn & Faults",
            tool: flat_6,
            fallback_spindle_rpm: 10_000.0,
            intentional_edge_break_mm: 0.0,
            toolpath: &tp_turn,
            source_provenance: None,
        },
        SimOperationInput {
            op_id: "op_wrapped",
            op_name: "Wrapped V-Engrave",
            tool: vbit,
            fallback_spindle_rpm: 14_000.0,
            intentional_edge_break_mm: 0.0,
            toolpath: &tp_wrap,
            source_provenance: None,
        },
    ];
    let in_shaft = SetupSimulationInput {
        doc: &doc_shaft,
        setup: &res_shaft,
        target_bodies: &[],
        fixtures: &[],
        operations: &ops_shaft,
        resolution: SimResolution::Standard,
        kinematics: MachineKinematicsConfig::default(),
        verify_config: SimVerificationConfig::default(),
        initial_stock: None,
        initial_raw_volume_mm3: None,
        carried_over_from_setup: None,
        cancel: None,
        ..SetupSimulationInput::new(&doc_shaft, &res_shaft, &[])
    };
    let shaft_cpu = run_setup_simulation(&SetupSimulationInput {
        engine: SimEngineKind::Heightmap,
        backend_choice: SimComputeBackendChoice::Cpu,
        ..in_shaft
    })
    .unwrap();
    let shaft_gpu = run_setup_simulation(&SetupSimulationInput {
        engine: SimEngineKind::Heightmap,
        backend_choice: SimComputeBackendChoice::Gpu,
        ..in_shaft
    })
    .unwrap();
    assert!(shaft_gpu.active_backend.is_gpu);

    let shaft_vol_err =
        (shaft_gpu.remaining_stock_volume_mm3 - shaft_cpu.remaining_stock_volume_mm3).abs()
            / shaft_cpu.remaining_stock_volume_mm3.max(1.0);
    assert!(
        shaft_vol_err < 0.001,
        "Rotary shaft volume parity failed: cpu={:.3}, gpu={:.3}, err={:.5}%",
        shaft_cpu.remaining_stock_volume_mm3,
        shaft_gpu.remaining_stock_volume_mm3,
        shaft_vol_err * 100.0
    );
    let mut max_d_shaft = 0.0_f64;
    let mut worst_shaft = (0usize, 0usize, 0.0_f32, 0.0_f32, 0u32, 0u32);
    let sc = shaft_cpu.as_cylindrical().unwrap();
    let sg = shaft_gpu.as_cylindrical().unwrap();
    for (idx, (a, b)) in sc.r_stock.iter().zip(sg.r_stock.iter()).enumerate() {
        let d = (f64::from(*a) - f64::from(*b)).abs();
        if d > max_d_shaft {
            max_d_shaft = d;
            worst_shaft = (
                idx / sc.ntheta,
                idx % sc.ntheta,
                *a,
                *b,
                sc.last_op_idx[idx],
                sg.last_op_idx[idx],
            );
        }
    }
    assert!(
        max_d_shaft <= 5e-3,
        "Rotary shaft max cell delta {max_d_shaft:.6} mm > 5e-3 mm at (iu={}, it={}): cpu={} (op {}), gpu={} (op {})",
        worst_shaft.0,
        worst_shaft.1,
        worst_shaft.2,
        worst_shaft.4,
        worst_shaft.3,
        worst_shaft.5
    );
    assert_eq!(shaft_cpu.diagnostics.len(), shaft_gpu.diagnostics.len());
    for (dc, dg) in shaft_cpu
        .diagnostics
        .iter()
        .zip(shaft_gpu.diagnostics.iter())
    {
        assert_eq!(dc.kind, dg.kind);
        assert_eq!(dc.severity, dg.severity);
    }

    // Case 2: Simultaneous 4-axis off-centerline helical flute shaft + flank gouge & holder crash
    let stl_helical = chip_fixtures::sample_helical_flute_shaft_stl_bytes();
    let doc_helical = load_mesh_cad_document(
        "helical_flute_shaft.stl",
        &stl_helical,
        &MeshImportOptions::default(),
    )
    .unwrap();
    let mut setup_4ax = Setup::new("s_4ax_gpu", "Helical 4-Axis GPU", WorkOffsetSlot::G54);
    setup_4ax.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup_4ax.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(42.0),
        length: ParamLength::from_mm(80.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup_4ax.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    setup_4ax.rotary.axis = RotaryAxisKind::XAxis;
    let res_4ax = setup_4ax
        .resolve(&doc_helical, DisplayUnit::Millimeter)
        .unwrap();

    let mut b4 = ToolpathBuilder::new("op_4ax_helical");
    b4.rotary_rapid_to(DVec3::new(-10.0, 7.5, 34.0), 0.0);
    b4.rotary_linear_to(
        DVec3::new(-10.0, 7.5, 10.0),
        0.0,
        400.0,
        12.0,
        MotionRole::Cut,
    );
    b4.rotary_linear_to(
        DVec3::new(12.0, 7.5, 10.0),
        60.0,
        400.0,
        12.0,
        MotionRole::Cut,
    );
    b4.rotary_rapid_to(DVec3::new(12.0, 7.5, 34.0), 60.0);
    b4.rotary_rapid_to(DVec3::new(-30.0, -7.0, 34.0), 60.0);
    b4.rotary_linear_to(
        DVec3::new(-30.0, -7.0, -24.0),
        60.0,
        300.0,
        20.0,
        MotionRole::Plunge,
    );
    let tp_4ax = b4.finish();

    let in_4ax = SetupSimulationInput {
        doc: &doc_helical,
        setup: &res_4ax,
        target_bodies: &[],
        fixtures: &[],
        operations: &[SimOperationInput {
            op_id: "op_4ax_helical",
            op_name: "4-Axis Helical Flute",
            tool: flat_6,
            fallback_spindle_rpm: 10_000.0,
            intentional_edge_break_mm: 0.0,
            toolpath: &tp_4ax,
            source_provenance: None,
        }],
        resolution: SimResolution::Standard,
        kinematics: MachineKinematicsConfig::default(),
        verify_config: SimVerificationConfig::default(),
        initial_stock: None,
        initial_raw_volume_mm3: None,
        carried_over_from_setup: None,
        cancel: None,
        ..SetupSimulationInput::new(&doc_helical, &res_4ax, &[])
    };
    let sim4_cpu = run_setup_simulation(&SetupSimulationInput {
        engine: SimEngineKind::Heightmap,
        backend_choice: SimComputeBackendChoice::Cpu,
        ..in_4ax
    })
    .unwrap();
    let sim4_gpu = run_setup_simulation(&SetupSimulationInput {
        engine: SimEngineKind::Heightmap,
        backend_choice: SimComputeBackendChoice::Gpu,
        ..in_4ax
    })
    .unwrap();
    assert!(sim4_gpu.active_backend.is_gpu);

    let vol4_err = (sim4_gpu.remaining_stock_volume_mm3 - sim4_cpu.remaining_stock_volume_mm3)
        .abs()
        / sim4_cpu.remaining_stock_volume_mm3.max(1.0);
    assert!(
        vol4_err < 0.001,
        "4-axis helical volume parity failed: cpu={:.3}, gpu={:.3}, err={:.5}%",
        sim4_cpu.remaining_stock_volume_mm3,
        sim4_gpu.remaining_stock_volume_mm3,
        vol4_err * 100.0
    );
    let max_d_4ax = sim4_cpu
        .as_cylindrical()
        .unwrap()
        .r_stock
        .iter()
        .zip(sim4_gpu.as_cylindrical().unwrap().r_stock.iter())
        .map(|(a, b)| (f64::from(*a) - f64::from(*b)).abs())
        .fold(0.0_f64, f64::max);
    assert!(
        max_d_4ax <= 5e-3,
        "4-axis helical max cell delta {max_d_4ax:.6} mm > 5e-3 mm"
    );
    assert_eq!(
        sim4_cpu.diagnostics.len(),
        sim4_gpu.diagnostics.len(),
        "4-axis diag mismatch:\nCPU: {:#?}\nGPU: {:#?}",
        sim4_cpu.diagnostics,
        sim4_gpu.diagnostics
    );
    for (dc, dg) in sim4_cpu.diagnostics.iter().zip(sim4_gpu.diagnostics.iter()) {
        assert_eq!(dc.kind, dg.kind);
        assert_eq!(dc.severity, dg.severity);
    }

    // Case 3: TriDexel now executes end-to-end on GPU under Auto (Milestone 53)
    let empty_doc = CadDocument::empty();
    let mut setup_td = Setup::new("s_td_gpu", "TriDexel GPU Auto", WorkOffsetSlot::G54);
    setup_td.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup_td.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(100.0),
        depth_y: ParamLength::from_mm(100.0),
        height_z: ParamLength::from_mm(20.0),
        xy_align: chip_cam::FixedBoxXyAlign::CenterXy,
        z_align: chip_cam::FixedBoxZAlign::default(),
    };
    let res_td = setup_td
        .resolve(&empty_doc, DisplayUnit::Millimeter)
        .unwrap();
    let sim_td = run_setup_simulation(&SetupSimulationInput {
        doc: &empty_doc,
        setup: &res_td,
        target_bodies: &[],
        fixtures: &[],
        operations: &[],
        resolution: SimResolution::Standard,
        kinematics: MachineKinematicsConfig::default(),
        verify_config: SimVerificationConfig::default(),
        initial_stock: None,
        initial_raw_volume_mm3: None,
        carried_over_from_setup: None,
        cancel: None,
        engine: SimEngineKind::TriDexel,
        backend_choice: SimComputeBackendChoice::Auto,
        ..SetupSimulationInput::new(&empty_doc, &res_td, &[])
    })
    .unwrap();
    assert!(sim_td.active_backend.is_gpu);
}
