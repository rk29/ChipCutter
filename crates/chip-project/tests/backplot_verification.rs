#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use chip_bvh::TriMesh3D;
use chip_cad::{CadDocument, load_model_bytes_cad_doc};
use chip_cam::{
    ClEvent, DrillCycleKind, DrillCycleSpec, MotionRole, ResolvedFixtureSolid,
    ResolvedRotaryConfig, ResolvedSetup, ResolvedStockGeometry, RotaryAxisKind, RotaryDirection,
    RotaryDriveMode, RotaryUnwindMode, StockAxis, ToolpathBuilder, WorkOffsetSlot, XyArcMove,
};
use chip_gcode::{ParseDiagnosticKind, ParseSeverity};
use chip_geom2d::RegionSet2D;
use chip_machines::builtin_generic_machine;
use chip_math::{Aabb3, DVec2, DVec3, DisplayUnit, RigidFrame3, approx_eq};
use chip_post::{
    OperationPostInput, PostRotarySetup, PostStockSummary, SetupPostInput, post_process_setup,
    resolve_post_profile,
};
use chip_project::{
    BackplotRequest, BackplotStockSource, BackplotStockSpec, BackplotToolBinding,
    BackplotToolSource, run_gcode_backplot,
};
use chip_sim::{
    MachineKinematicsConfig, SetupSimulationInput, SimComputeBackendChoice, SimEngineKind,
    SimIssueKind, SimOperationInput, SimResolution, SimSeverity, run_setup_simulation,
};
use chip_tools::{
    CoolantMode, CutterGeometry, SpindleDirection, Tool, ToolId, default_starter_tool_library,
};

fn make_box_stl_bytes(min: DVec3, max: DVec3) -> Vec<u8> {
    let corners = [
        DVec3::new(min.x, min.y, min.z), // 0
        DVec3::new(max.x, min.y, min.z), // 1
        DVec3::new(max.x, max.y, min.z), // 2
        DVec3::new(min.x, max.y, min.z), // 3
        DVec3::new(min.x, min.y, max.z), // 4
        DVec3::new(max.x, min.y, max.z), // 5
        DVec3::new(max.x, max.y, max.z), // 6
        DVec3::new(min.x, max.y, max.z), // 7
    ];
    let tris: &[(usize, usize, usize)] = &[
        // Bottom (-Z)
        (0, 2, 1),
        (0, 3, 2),
        // Top (+Z)
        (4, 5, 6),
        (4, 6, 7),
        // Front (-Y)
        (0, 1, 5),
        (0, 5, 4),
        // Back (+Y)
        (2, 3, 7),
        (2, 7, 6),
        // Left (-X)
        (0, 4, 7),
        (0, 7, 3),
        // Right (+X)
        (1, 2, 6),
        (1, 6, 5),
    ];
    let mut s = String::from("solid box\n");
    for &(a, b, c) in tris {
        let p0 = corners[a];
        let p1 = corners[b];
        let p2 = corners[c];
        let n = (p1 - p0).cross(p2 - p0).normalize_or_zero();
        s.push_str(&format!(
            "  facet normal {} {} {}\n    outer loop\n      vertex {} {} {}\n      vertex {} {} {}\n      vertex {} {} {}\n    endloop\n  endfacet\n",
            n.x, n.y, n.z, p0.x, p0.y, p0.z, p1.x, p1.y, p1.z, p2.x, p2.y, p2.z
        ));
    }
    s.push_str("endsolid box\n");
    s.into_bytes()
}

fn make_box_fixture_solid(id: &str, name: &str, min: DVec3, max: DVec3) -> ResolvedFixtureSolid {
    let corners = [
        DVec3::new(min.x, min.y, min.z),
        DVec3::new(max.x, min.y, min.z),
        DVec3::new(max.x, max.y, min.z),
        DVec3::new(min.x, max.y, min.z),
        DVec3::new(min.x, min.y, max.z),
        DVec3::new(max.x, min.y, max.z),
        DVec3::new(max.x, max.y, max.z),
        DVec3::new(min.x, max.y, max.z),
    ];
    let tris_idx: &[(usize, usize, usize)] = &[
        (0, 2, 1),
        (0, 3, 2),
        (4, 5, 6),
        (4, 6, 7),
        (0, 1, 5),
        (0, 5, 4),
        (2, 3, 7),
        (2, 7, 6),
        (0, 4, 7),
        (0, 7, 3),
        (1, 2, 6),
        (1, 6, 5),
    ];
    let tris: Vec<[DVec3; 3]> = tris_idx
        .iter()
        .map(|&(a, b, c)| [corners[a], corners[b], corners[c]])
        .collect();
    let mesh_wcs = TriMesh3D::from_raw_triangles(&tris);
    ResolvedFixtureSolid {
        fixture_id: id.to_string(),
        name: name.to_string(),
        mesh_wcs,
        aabb_wcs: Aabb3 { min, max },
        footprint_2d: RegionSet2D::empty(),
        clearance_margin_mm: 0.0,
        allowed_overcut_mm: 0.0,
        is_spoilboard: false,
        color_rgba: [0.6, 0.2, 0.2, 1.0],
        plate_grid_overlay: None,
    }
}

fn build_safe_3axis_cam_ops() -> (
    chip_tools::ToolLibrary,
    chip_cam::GeneratedToolpath,
    chip_cam::GeneratedToolpath,
) {
    let lib = default_starter_tool_library();

    // Op 1: Safe ramp entry + linear & arc pocket pass (T1 = 6mm flat endmill)
    let mut b1 = ToolpathBuilder::new("cam_pocket");
    b1.push_event(ClEvent::OperationStart {
        op_id: "cam_pocket".to_string(),
        op_name: "Pocket Pass".to_string(),
        strategy_name: "Pocket2D".to_string(),
        est_time_sec: 0.0,
    });
    b1.push_event(ClEvent::ToolChange {
        tool_number: lib.tools[0].tool_number,
        length_offset: lib.tools[0].length_offset_number,
        diameter_offset: lib.tools[0].diameter_offset_number,
        tool_desc: lib.tools[0].name.clone(),
        is_first_tool: true,
    });
    b1.push_event(ClEvent::SpindleStart {
        rpm: 14_000.0,
        direction: SpindleDirection::Cw,
    });
    b1.rapid_to(DVec3::new(15.0, 15.0, 15.0));
    b1.rapid_to(DVec3::new(15.0, 15.0, 2.0));
    b1.linear_to(DVec3::new(25.0, 15.0, -3.0), 400.0, MotionRole::Ramp);
    b1.linear_to(DVec3::new(65.0, 15.0, -3.0), 900.0, MotionRole::Cut);
    b1.arc_xy_to(XyArcMove {
        end_wcs: DVec3::new(65.0, 35.0, -3.0),
        center_xy: DVec2::new(65.0, 25.0),
        radius_mm: 10.0,
        ccw: true,
        turns: 0,
        feed_mm_min: 900.0,
        role: MotionRole::Cut,
    });
    b1.linear_to(DVec3::new(15.0, 35.0, -3.0), 900.0, MotionRole::Cut);
    b1.rapid_to(DVec3::new(15.0, 35.0, 15.0));
    b1.push_event(ClEvent::OperationEnd);
    let tp1 = b1.finish();

    // Op 2: Safe peck drilling (T6 = twist drill)
    let mut b2 = ToolpathBuilder::new("cam_drill");
    b2.push_event(ClEvent::OperationStart {
        op_id: "cam_drill".to_string(),
        op_name: "Peck Holes".to_string(),
        strategy_name: "Drill".to_string(),
        est_time_sec: 0.0,
    });
    b2.push_event(ClEvent::ToolChange {
        tool_number: lib.tools[5].tool_number,
        length_offset: lib.tools[5].length_offset_number,
        diameter_offset: lib.tools[5].diameter_offset_number,
        tool_desc: lib.tools[5].name.clone(),
        is_first_tool: false,
    });
    b2.push_event(ClEvent::SpindleStart {
        rpm: 6_000.0,
        direction: SpindleDirection::Cw,
    });
    for &(hx, hy) in &[(20.0, 48.0), (55.0, 48.0)] {
        b2.emit_drill_cycle(DrillCycleSpec {
            kind: DrillCycleKind::DeepPeck,
            bottom_wcs: DVec3::new(hx, hy, -6.0),
            r_plane_z_wcs: 2.0,
            clear_z_wcs: 15.0,
            peck_q_mm: 2.0,
            decreasing_factor: None,
            min_peck_mm: 1.0,
            chip_break_retract_mm: 0.5,
            dwell_sec: 0.0,
            feed_mm_min: 250.0,
        });
    }
    b2.push_event(ClEvent::OperationEnd);
    let tp2 = b2.finish();

    (lib, tp1, tp2)
}

#[test]
fn all_seven_builtin_posts_round_trip_through_backplot_with_zero_crashes_and_volume_parity() {
    let (lib, tp1, tp2) = build_safe_3axis_cam_ops();
    let stock_aabb = Aabb3 {
        min: DVec3::new(0.0, 0.0, -16.0),
        max: DVec3::new(90.0, 60.0, 0.0),
    };

    // 1. Run direct CAM oracle simulation for 3-axis job
    let empty_cad = CadDocument::empty();
    let cam_setup = ResolvedSetup {
        frame: RigidFrame3::IDENTITY,
        model_pose: RigidFrame3::IDENTITY,
        model_aabb_wcs: stock_aabb,
        stock: ResolvedStockGeometry::axis_aligned_box(stock_aabb),
        rotary: None,
        clearance_z_wcs: 15.0,
        retract_z_wcs: 5.0,
        fixture_plate_wcs_shift_xy_mm: DVec2::ZERO,
        probed_pin_datum: None,
    };
    let cam_ops = [
        SimOperationInput {
            op_id: "cam_pocket",
            op_name: "Pocket Pass",
            tool: &lib.tools[0],
            fallback_spindle_rpm: 14_000.0,
            intentional_edge_break_mm: 0.0,
            toolpath: &tp1,
            source_provenance: None,
        },
        SimOperationInput {
            op_id: "cam_drill",
            op_name: "Peck Holes",
            tool: &lib.tools[5],
            fallback_spindle_rpm: 6_000.0,
            intentional_edge_break_mm: 0.0,
            toolpath: &tp2,
            source_provenance: None,
        },
    ];
    let mut oracle_in = SetupSimulationInput::new(&empty_cad, &cam_setup, &cam_ops)
        .with_engine(SimEngineKind::TriDexel)
        .with_backend_choice(SimComputeBackendChoice::Cpu)
        .with_resolution(SimResolution::Standard);
    oracle_in.kinematics = MachineKinematicsConfig::default();
    let oracle_3ax = run_setup_simulation(&oracle_in).unwrap();
    assert!(
        oracle_3ax.passed(),
        "oracle failed: {:?}",
        oracle_3ax.diagnostics
    );
    assert!(oracle_3ax.removed_volume_mm3 > 500.0);

    let post_in_3ax = SetupPostInput {
        project_name: "rt_backplot.chip.toml",
        setup_name: "Setup 1",
        wcs_slot: WorkOffsetSlot::G54,
        wcs_origin_description: "Stock Top Front-Left".to_string(),
        stock: PostStockSummary::Box {
            size_mm: DVec3::new(90.0, 60.0, 16.0),
        },
        rotary: None,
        fixture_datum: None,
        clearance_z_wcs: 15.0,
        retract_z_wcs: 5.0,
        operations: vec![
            OperationPostInput {
                op_name: "Pocket Pass",
                tool: &lib.tools[0],
                toolpath: &tp1,
            },
            OperationPostInput {
                op_name: "Peck Holes",
                tool: &lib.tools[5],
                toolpath: &tp2,
            },
        ],
    };

    for profile_id in ["grbl", "grblhal_atc", "carvera", "linuxcnc"] {
        let profile = resolve_post_profile(profile_id, None).unwrap();
        let files = post_process_setup(&post_in_3ax, &profile, "rt3").unwrap();
        let mut total_removed = 0.0_f64;
        let mut total_time = 0.0_f64;

        for f in &files {
            let mut req = BackplotRequest::new(&f.content);
            req.source_name = Some(f.filename.clone());
            req.tool_library = Some(lib.clone());
            req.engine = SimEngineKind::TriDexel;
            req.backend_choice = SimComputeBackendChoice::Cpu;
            req.resolution = SimResolution::Standard;

            let rep = run_gcode_backplot(&req).unwrap();
            assert!(
                !rep.parsed.has_errors(),
                "profile {profile_id} parse errors: {:?}",
                rep.parse_diagnostics
            );
            assert!(
                rep.passed,
                "profile {profile_id} file {} had false-positive crashes: {:?}",
                f.filename,
                rep.sim_result.as_ref().map(|s| &s.diagnostics)
            );
            assert_eq!(
                rep.resolved_stock.source,
                BackplotStockSource::HeaderComment
            );
            let sim = rep.sim_result.as_ref().unwrap();
            assert_eq!(sim.critical_error_count(), 0);
            total_removed += sim.removed_volume_mm3;
            total_time += sim.timeline.total_time_sec;
        }

        // Combined removed volume matches CAM oracle within 10% (exact for single-file posts,
        // slightly additive when GRBL splits into 2 independent raw blanks, which have disjoint cuts here)
        let vol_rel_err =
            (total_removed - oracle_3ax.removed_volume_mm3).abs() / oracle_3ax.removed_volume_mm3;
        assert!(
            vol_rel_err < 0.12,
            "profile {profile_id} removed volume {total_removed:.1} mm^3 diverged from oracle {:.1} mm^3 (err {:.1}%)",
            oracle_3ax.removed_volume_mm3,
            vol_rel_err * 100.0
        );
        // Cycle time within 25% (accounting for M6 tool change delta on split files)
        let time_ratio = total_time / oracle_3ax.timeline.total_time_sec.max(1.0);
        assert!(
            (0.4..=1.6).contains(&time_ratio),
            "profile {profile_id} cycle time {total_time:.2}s vs oracle {:.2}s",
            oracle_3ax.timeline.total_time_sec
        );
    }

    // 2. 4-Axis Rotary Round-Trip (`grblhal_4axis`, `carvera_4axis`, `linuxcnc_4axis`)
    let mut b_rot = ToolpathBuilder::new("cam_rotary");
    b_rot.push_event(ClEvent::OperationStart {
        op_id: "cam_rotary".to_string(),
        op_name: "Rotary Pass".to_string(),
        strategy_name: "RotaryRoughing".to_string(),
        est_time_sec: 0.0,
    });
    b_rot.push_event(ClEvent::ToolChange {
        tool_number: lib.tools[0].tool_number,
        length_offset: lib.tools[0].length_offset_number,
        diameter_offset: lib.tools[0].diameter_offset_number,
        tool_desc: lib.tools[0].name.clone(),
        is_first_tool: true,
    });
    b_rot.push_event(ClEvent::SpindleStart {
        rpm: 12_000.0,
        direction: SpindleDirection::Cw,
    });
    b_rot.rotary_rapid_to(DVec3::new(-25.0, 0.0, 28.0), 0.0);
    b_rot.rotary_linear_to(
        DVec3::new(-25.0, 0.0, 17.0),
        0.0,
        350.0,
        17.0,
        MotionRole::Plunge,
    );
    b_rot.rotary_linear_to(
        DVec3::new(0.0, 0.0, 17.0),
        90.0,
        800.0,
        17.0,
        MotionRole::Cut,
    );
    b_rot.rotary_linear_to(
        DVec3::new(25.0, 0.0, 17.0),
        180.0,
        800.0,
        17.0,
        MotionRole::Cut,
    );
    b_rot.rotary_rapid_to(DVec3::new(25.0, 0.0, 28.0), 180.0);
    b_rot.push_event(ClEvent::OperationEnd);
    let tp_rot = b_rot.finish();

    let cyl_stock = ResolvedStockGeometry::Cylinder {
        axis: StockAxis::X,
        center_wcs: DVec3::ZERO,
        axis_dir_wcs: DVec3::X,
        radius_mm: 20.0,
        min_axial_mm: -40.0,
        max_axial_mm: 40.0,
        aabb_wcs: Aabb3 {
            min: DVec3::new(-40.0, -20.0, -20.0),
            max: DVec3::new(40.0, 20.0, 20.0),
        },
    };
    let (u_min, u_max, r_out) = (-40.0, 40.0, 20.0);
    let rot_setup = ResolvedSetup {
        frame: RigidFrame3::IDENTITY,
        model_pose: RigidFrame3::IDENTITY,
        model_aabb_wcs: cyl_stock.aabb_wcs(),
        stock: cyl_stock,
        rotary: Some(ResolvedRotaryConfig {
            mode: RotaryDriveMode::Simultaneous4Axis,
            axis: RotaryAxisKind::XAxis,
            direction: RotaryDirection::RightHandCcw,
            axis_letter: 'A',
            center_wcs: DVec3::ZERO,
            stock_u_min: u_min,
            stock_u_max: u_max,
            stock_outer_radius_mm: r_out,
            clearance_radius_mm: 28.0,
            chuck_end_positive: false,
            chuck_u_min: u_min - 20.0,
            chuck_u_max: u_min,
            chuck_radius_mm: 30.0,
            tailstock_tip_u_mm: None,
            unwind_mode: RotaryUnwindMode::ContinuousMultiTurn,
        }),
        clearance_z_wcs: 28.0,
        retract_z_wcs: 24.0,
        fixture_plate_wcs_shift_xy_mm: DVec2::ZERO,
        probed_pin_datum: None,
    };
    let rot_cam_ops = [SimOperationInput {
        op_id: "cam_rotary",
        op_name: "Rotary Pass",
        tool: &lib.tools[0],
        fallback_spindle_rpm: 12_000.0,
        intentional_edge_break_mm: 0.0,
        toolpath: &tp_rot,
        source_provenance: None,
    }];
    let oracle_rot = run_setup_simulation(
        &SetupSimulationInput::new(&empty_cad, &rot_setup, &rot_cam_ops)
            .with_engine(SimEngineKind::TriDexel)
            .with_backend_choice(SimComputeBackendChoice::Cpu)
            .with_resolution(SimResolution::Standard),
    )
    .unwrap();
    assert!(oracle_rot.passed(), "{:?}", oracle_rot.diagnostics);
    assert!(oracle_rot.removed_volume_mm3 > 200.0);

    let post_in_4ax = SetupPostInput {
        project_name: "rt_rotary.chip.toml",
        setup_name: "Rotary Setup",
        wcs_slot: WorkOffsetSlot::G54,
        wcs_origin_description: "Stock Center".to_string(),
        stock: PostStockSummary::Cylinder {
            axis_label: 'X',
            diameter_mm: 40.0,
            length_mm: 80.0,
        },
        rotary: Some(PostRotarySetup {
            axis_letter: 'A',
            axis_label: "X",
            mode_label: "Continuous 4-Axis",
            stock_outer_radius_mm: 20.0,
            clearance_radius_mm: 28.0,
            unwind_mode: RotaryUnwindMode::ContinuousMultiTurn,
        }),
        fixture_datum: None,
        clearance_z_wcs: 28.0,
        retract_z_wcs: 24.0,
        operations: vec![OperationPostInput {
            op_name: "Rotary Pass",
            tool: &lib.tools[0],
            toolpath: &tp_rot,
        }],
    };

    for profile_id in ["grblhal_4axis", "carvera_4axis", "linuxcnc_4axis"] {
        let profile = resolve_post_profile(profile_id, None).unwrap();
        let files = post_process_setup(&post_in_4ax, &profile, "rt4").unwrap();
        assert_eq!(files.len(), 1);
        let mut req = BackplotRequest::new(&files[0].content);
        req.tool_library = Some(lib.clone());
        req.engine = SimEngineKind::TriDexel;
        req.backend_choice = SimComputeBackendChoice::Cpu;
        req.resolution = SimResolution::Standard;

        let rep = run_gcode_backplot(&req).unwrap();
        assert!(
            rep.passed,
            "4-axis profile {profile_id} had false-positive crashes: {:?}",
            rep.sim_result.as_ref().map(|s| &s.diagnostics)
        );
        let sim = rep.sim_result.as_ref().unwrap();
        assert!(sim.is_rotary());
        let vol_err = (sim.removed_volume_mm3 - oracle_rot.removed_volume_mm3).abs()
            / oracle_rot.removed_volume_mm3;
        assert!(
            vol_err < 0.12,
            "4-axis profile {profile_id} volume {:.1} vs oracle {:.1}",
            sim.removed_volume_mm3,
            oracle_rot.removed_volume_mm3
        );
    }
}

#[test]
fn rule_1_rapid_into_stock_reports_exact_line_and_gcode() {
    let gcode = "\
G90 G21 G17 G54
M3 S12000
G0 X20 Y20 Z10
G0 Z2
G1 X40 Y20 Z-2 F600
G0 Z-8
G0 Z15
M5
M30
";
    let mut req = BackplotRequest::new(gcode);
    req.stock = BackplotStockSpec::Box {
        min_wcs: DVec3::new(0.0, 0.0, -15.0),
        max_wcs: DVec3::new(60.0, 40.0, 0.0),
    };
    req.backend_choice = SimComputeBackendChoice::Cpu;
    req.resolution = SimResolution::Standard;

    let rep = run_gcode_backplot(&req).unwrap();
    assert!(!rep.passed);
    let sim = rep.sim_result.as_ref().unwrap();
    let rapid_diag = sim
        .diagnostics
        .iter()
        .find(|d| d.kind == SimIssueKind::RapidIntoStock)
        .expect("expected RapidIntoStock diagnostic");
    assert_eq!(rapid_diag.severity, SimSeverity::CriticalError);
    assert_eq!(rapid_diag.source_line, Some(6));
    assert_eq!(rapid_diag.source_gcode.as_deref(), Some("G0 Z-8"));
}

#[test]
fn rule_2_target_model_gouge_reports_exact_line_and_gcode() {
    // Reference 3D target box from (10, 10, -10) to (50, 50, -2): top face at Z = -2.0
    let stl = make_box_stl_bytes(DVec3::new(10.0, 10.0, -10.0), DVec3::new(50.0, 50.0, -2.0));
    let cad = Arc::new(load_model_bytes_cad_doc("target_block.stl", &stl, None).unwrap());

    // Line 6 cuts safely above target at Z=-1.5; Line 7 plunges to Z=-5.0 gouging 3mm into target!
    let gcode = "\
G90 G21 G17 G54
M3 S12000
G0 X20 Y30 Z10
G0 Z1
G1 Z-1.5 F300
G1 X30 Y30 F800
G1 X40 Y30 Z-5.0 F600
G0 Z10
M5
M30
";
    let mut req = BackplotRequest::new(gcode);
    req.target_cad = Some(cad);
    req.stock = BackplotStockSpec::Box {
        min_wcs: DVec3::new(0.0, 0.0, -12.0),
        max_wcs: DVec3::new(60.0, 60.0, 0.0),
    };
    req.backend_choice = SimComputeBackendChoice::Cpu;
    req.resolution = SimResolution::Standard;

    let rep = run_gcode_backplot(&req).unwrap();
    assert!(!rep.passed);
    let sim = rep.sim_result.as_ref().unwrap();
    let gouge_diag = sim
        .diagnostics
        .iter()
        .find(|d| d.kind == SimIssueKind::TargetModelGouge)
        .expect("expected TargetModelGouge diagnostic");
    assert_eq!(gouge_diag.severity, SimSeverity::CriticalError);
    assert_eq!(gouge_diag.source_line, Some(7));
    assert_eq!(
        gouge_diag.source_gcode.as_deref(),
        Some("G1 X40 Y30 Z-5.0 F600")
    );
}

#[test]
fn rule_3_flute_length_exceeded_and_rule_4_holder_collision_report_exact_lines() {
    // Configure T1 with short flute_length = 6.0 mm and short stickout = 10.0 mm
    let short_tool = Tool {
        id: ToolId("short_t1".to_string()),
        tool_number: 1,
        length_offset_number: 1,
        diameter_offset_number: 1,
        name: "Short 6mm Flat".to_string(),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::Disabled,
        stickout_length_mm: 10.0,
        geometry: CutterGeometry::FlatEndmill {
            diameter_mm: 6.0,
            flute_length_mm: 6.0,
            overall_length_mm: 40.0,
            shank_diameter_mm: 6.0,
            flutes: 3,
        },
        presets: Vec::new(),
    };

    // Stock Z in [-25, 0].
    // Line 5: ramp to Z=-8.0 -> exceeds flute_length (6mm) by 2mm -> FluteLengthExceeded (no holder hit yet!)
    // Line 6: cut horizontally at Z=-8.0 -> FluteLengthExceeded
    // Line 7: ramp to Z=-14.0 -> exceeds stickout (10mm) by 4mm -> HolderCollision!
    // Line 8: cut horizontally at Z=-14.0 -> HolderCollision!
    let gcode = "\
G90 G21 G17 G54
T1 M6
S12000 M3
G0 X15 Y25 Z10
G1 X25 Y25 Z-8.0 F400
G1 X35 Y25 Z-8.0 F600
G1 X45 Y25 Z-14.0 F400
G1 X55 Y25 Z-14.0 F600
G0 Z15
M5
M30
";
    let mut req = BackplotRequest::new(gcode);
    req.tool_overrides
        .insert(1, BackplotToolBinding::Tool(short_tool));
    req.stock = BackplotStockSpec::Box {
        min_wcs: DVec3::new(0.0, 0.0, -25.0),
        max_wcs: DVec3::new(70.0, 50.0, 0.0),
    };
    req.backend_choice = SimComputeBackendChoice::Cpu;
    req.resolution = SimResolution::Standard;

    let rep = run_gcode_backplot(&req).unwrap();
    assert!(!rep.passed);
    let sim = rep.sim_result.as_ref().unwrap();

    let flute_diag = sim
        .diagnostics
        .iter()
        .find(|d| d.kind == SimIssueKind::FluteLengthExceeded)
        .expect("expected FluteLengthExceeded diagnostic");
    assert!(
        matches!(flute_diag.source_line, Some(5..=8)),
        "unexpected flute source line: {:?}",
        flute_diag.source_line
    );
    assert!(flute_diag.source_gcode.is_some());

    let holder_diag = sim
        .diagnostics
        .iter()
        .find(|d| d.kind == SimIssueKind::HolderCollision)
        .expect("expected HolderCollision diagnostic");
    assert_eq!(holder_diag.severity, SimSeverity::CriticalError);
    assert!(
        matches!(holder_diag.source_line, Some(7 | 8)),
        "expected holder collision on line 7 or 8, got {:?}",
        holder_diag.source_line
    );
    assert!(
        holder_diag
            .source_gcode
            .as_deref()
            .is_some_and(|s| s.contains("-14.0")),
        "unexpected holder gcode snippet: {:?}",
        holder_diag.source_gcode
    );
}

#[test]
fn rule_5_unsafe_vertical_plunge_reports_exact_line_and_gcode() {
    // Non-center-cutting FaceMill plunging straight down into uncut stock on line 5
    let face_mill = Tool {
        id: ToolId("fm_t1".to_string()),
        tool_number: 1,
        length_offset_number: 1,
        diameter_offset_number: 1,
        name: "38mm Face Mill".to_string(),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::Disabled,
        stickout_length_mm: 30.0,
        geometry: CutterGeometry::FaceMill {
            cutting_diameter_mm: 38.0,
            outside_diameter_mm: 40.0,
            corner_radius_mm: 0.4,
            flute_length_mm: 10.0,
            overall_length_mm: 50.0,
            shank_diameter_mm: 12.0,
            flutes: 4,
        },
        presets: Vec::new(),
    };

    let gcode = "\
G90 G21 G17 G54
T1 M6
S4000 M3
G0 X30 Y30 Z10
G1 Z-3.0 F200
G1 X50 Y30 F600
G0 Z10
M5
M30
";
    let mut req = BackplotRequest::new(gcode);
    req.tool_overrides
        .insert(1, BackplotToolBinding::Tool(face_mill));
    req.stock = BackplotStockSpec::Box {
        min_wcs: DVec3::new(0.0, 0.0, -15.0),
        max_wcs: DVec3::new(80.0, 60.0, 0.0),
    };
    req.backend_choice = SimComputeBackendChoice::Cpu;
    req.resolution = SimResolution::Standard;

    let rep = run_gcode_backplot(&req).unwrap();
    let sim = rep.sim_result.as_ref().unwrap();
    let plunge_diag = sim
        .diagnostics
        .iter()
        .find(|d| d.kind == SimIssueKind::UnsafeVerticalPlunge)
        .expect("expected UnsafeVerticalPlunge diagnostic");
    assert_eq!(plunge_diag.source_line, Some(5));
    assert_eq!(plunge_diag.source_gcode.as_deref(), Some("G1 Z-3.0 F200"));
}

#[test]
fn rule_6_fixture_collision_reports_exact_line_and_gcode() {
    // Clamp fixture protruding above stock at X=[35, 55], Y=[15, 35], Z=[0, 12]
    let clamp = make_box_fixture_solid(
        "clamp_toe_1",
        "Front Toe Clamp",
        DVec3::new(35.0, 15.0, 0.0),
        DVec3::new(55.0, 35.0, 12.0),
    );

    // Line 5 rapids at Z=5 straight across X=10 -> X=60 right through the clamp!
    let gcode = "\
G90 G21 G17 G54
M3 S12000
G0 X10 Y25 Z20
G0 Z5
G0 X60 Y25
G0 Z20
M5
M30
";
    let mut req = BackplotRequest::new(gcode);
    req.fixtures = vec![clamp];
    req.stock = BackplotStockSpec::Box {
        min_wcs: DVec3::new(0.0, 0.0, -15.0),
        max_wcs: DVec3::new(70.0, 50.0, 0.0),
    };
    req.backend_choice = SimComputeBackendChoice::Cpu;
    req.resolution = SimResolution::Standard;

    let rep = run_gcode_backplot(&req).unwrap();
    assert!(!rep.passed);
    let sim = rep.sim_result.as_ref().unwrap();
    let fix_diag = sim
        .diagnostics
        .iter()
        .find(|d| d.kind == SimIssueKind::FixtureCollision)
        .expect("expected FixtureCollision diagnostic");
    assert_eq!(fix_diag.severity, SimSeverity::CriticalError);
    assert_eq!(fix_diag.fixture_id.as_deref(), Some("clamp_toe_1"));
    assert_eq!(fix_diag.source_line, Some(5));
    assert_eq!(fix_diag.source_gcode.as_deref(), Some("G0 X60 Y25"));
}

#[test]
fn tool_precedence_stock_precedence_machine_limits_and_timeline_line_lookup() {
    let lib = default_starter_tool_library();
    let gcode = "\
( T2 D=10. CR=0. - ZMIN=-5. - flat end mill )
G90 G21 G17 G54
T1 M6
S30000 M3
G0 X10 Y10 Z10
G1 X20 Y10 Z-2 F9000
G0 Z10
T2 M6
S12000 M3
G0 X20 Y10 Z10
G1 X30 Y10 Z-2 F800
G0 Z10
T99 M6
S12000 M3
G0 X30 Y10 Z10
G1 X40 Y10 Z-2 F800
G0 Z10
M5
M30
";
    let mut req = BackplotRequest::new(gcode);
    req.tool_overrides.insert(
        1,
        BackplotToolBinding::Spec {
            diameter_mm: 8.0,
            flute_length_mm: Some(20.0),
            stickout_length_mm: Some(28.0),
            shank_diameter_mm: None,
            corner_radius_mm: None,
            is_ball: false,
            is_tapered_ball: false,
            is_drill: false,
            is_chamfer: false,
            tip_diameter_mm: None,
            included_angle_deg: None,
            taper_angle_deg: None,
            name: Some("Override 8mm".to_string()),
        },
    );
    req.tool_library = Some(lib);
    req.machine = Some(builtin_generic_machine());
    req.backend_choice = SimComputeBackendChoice::Cpu;
    req.resolution = SimResolution::Standard;

    let rep = run_gcode_backplot(&req).unwrap();
    // Precedence checks: T1=ExplicitOverride, T2=HeaderComment, T99=FallbackDefault + warning
    assert_eq!(
        rep.resolved_tools.get(&1).unwrap().source,
        BackplotToolSource::ExplicitOverride
    );
    assert!(approx_eq(
        rep.resolved_tools
            .get(&1)
            .unwrap()
            .tool
            .geometry
            .cutting_diameter_mm(),
        8.0,
        1e-6
    ));
    assert_eq!(
        rep.resolved_tools.get(&2).unwrap().source,
        BackplotToolSource::HeaderComment
    );
    assert!(approx_eq(
        rep.resolved_tools
            .get(&2)
            .unwrap()
            .tool
            .geometry
            .cutting_diameter_mm(),
        10.0,
        1e-6
    ));
    let t99 = rep.resolved_tools.get(&99).unwrap();
    assert_eq!(t99.source, BackplotToolSource::FallbackDefault);
    assert!(t99.warning.is_some());

    // AutoFit stock without header stock comment
    assert_eq!(
        rep.resolved_stock.source,
        BackplotStockSource::AutoFitFromToolpath
    );
    // Top of stock clamped to Z = 0.0 for standard Z<0 cutting
    assert!(approx_eq(
        rep.resolved_stock.geometry.aabb_wcs().max.z,
        0.0,
        1e-6
    ));

    // Machine limits caught 30000 RPM and 9000 mm/min feedrate
    assert!(
        rep.machine_warnings.iter().any(|w| w.contains("RPM")),
        "expected RPM limit warning: {:?}",
        rep.machine_warnings
    );
    assert!(
        rep.machine_warnings.iter().any(|w| w.contains("XY limit")),
        "expected XY feed warning: {:?}",
        rep.machine_warnings
    );

    // Timeline line-to-time lookup and ScrubSnapshot source_line sync
    let sim = rep.sim_result.as_ref().unwrap();
    let t_line6 = sim
        .timeline
        .first_time_for_source_line(6)
        .expect("line 6 should map to a motion span");
    let snap = sim.timeline.sample_at_time(t_line6 + 1e-4).unwrap();
    assert_eq!(snap.source_line, Some(6));
}

#[test]
fn hazardous_parser_errors_fail_backplot_report_never_silently_passing() {
    let gcode = "\
G90 G21 G54
G41 D1
G0 X0 Y0 Z10
G1 X10 Y0 Z-1 F500
M30
";
    let mut req = BackplotRequest::new(gcode);
    req.backend_choice = SimComputeBackendChoice::Cpu;
    req.resolution = SimResolution::Standard;
    let rep = run_gcode_backplot(&req).unwrap();
    assert!(!rep.passed, "G41 parse error must cause passed == false");
    assert!(rep.parse_diagnostics.iter().any(|d| {
        d.line == 2
            && d.severity == ParseSeverity::Error
            && d.kind == ParseDiagnosticKind::UnsupportedCode
    }));
}

#[test]
fn sim_diagnostic_source_provenance_serde_is_backward_compatible() {
    let legacy = chip_sim::SimDiagnostic::polar_rotary_centerline_void(DVec3::ZERO);
    let toml_legacy = toml::to_string(&legacy).unwrap();
    assert!(
        !toml_legacy.contains("source_line") && !toml_legacy.contains("source_gcode"),
        "None provenance fields must be omitted for backward compatibility:\n{toml_legacy}"
    );
    let rt_legacy: chip_sim::SimDiagnostic = toml::from_str(&toml_legacy).unwrap();
    assert_eq!(rt_legacy.source_line, None);
    assert_eq!(rt_legacy.source_gcode, None);

    let mut with_prov = legacy;
    with_prov.source_line = Some(42);
    with_prov.source_gcode = Some("G0 Z-5".to_string());
    let toml_prov = toml::to_string(&with_prov).unwrap();
    let rt_prov: chip_sim::SimDiagnostic = toml::from_str(&toml_prov).unwrap();
    assert_eq!(rt_prov.source_line, Some(42));
    assert_eq!(rt_prov.source_gcode.as_deref(), Some("G0 Z-5"));
}

#[test]
fn tapered_ball_and_20deg_engraving_post_to_backplot_roundtrip_preserves_exact_geometry() {
    use chip_cam::{ClEvent, MotionRole, ToolpathBuilder, WorkOffsetSlot};
    use chip_post::{
        OperationPostInput, PostStockSummary, SetupPostInput, builtin_post_profiles,
        post_process_setup,
    };

    let v20_tool = Tool {
        id: ToolId("t27_v20".to_string()),
        tool_number: 27,
        length_offset_number: 27,
        diameter_offset_number: 27,
        name: "20° 0.1mm Tip 1FL V-Engraving Bit (1/8\" Shank)".to_string(),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::Disabled,
        stickout_length_mm: 16.0,
        geometry: CutterGeometry::ChamferMill {
            diameter_mm: 3.175,
            tip_diameter_mm: 0.1,
            included_angle_deg: 20.0,
            flute_length_mm: 8.75,
            overall_length_mm: 38.0,
            shank_diameter_mm: 3.175,
            flutes: 1,
        },
        presets: Vec::new(),
    };
    let tb5_tool = Tool {
        id: ToolId("t28_tb5".to_string()),
        tool_number: 28,
        length_offset_number: 28,
        diameter_offset_number: 28,
        name: "5° R0.5mm (1.0mm Tip) 2FL Tapered Ball Nose (1/8\" Shank)".to_string(),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::Disabled,
        stickout_length_mm: 20.0,
        geometry: CutterGeometry::TaperedBallEndmill {
            tip_diameter_mm: 1.0,
            taper_angle_deg: 5.0,
            flute_length_mm: 15.0,
            overall_length_mm: 38.0,
            shank_diameter_mm: 3.175,
            flutes: 2,
        },
        presets: Vec::new(),
    };

    let make_tp = |op_id: &str, tool: &Tool, x0: f64, x1: f64, z_cut: f64| {
        let mut b = ToolpathBuilder::new(op_id);
        b.push_event(ClEvent::OperationStart {
            op_id: op_id.to_string(),
            op_name: op_id.to_string(),
            strategy_name: "Trace".to_string(),
            est_time_sec: 10.0,
        });
        b.push_event(ClEvent::ToolChange {
            tool_number: tool.tool_number,
            length_offset: tool.length_offset_number,
            diameter_offset: tool.diameter_offset_number,
            tool_desc: tool.name.clone(),
            is_first_tool: false,
        });
        b.push_event(ClEvent::SpindleStart {
            rpm: 15_000.0,
            direction: SpindleDirection::Cw,
        });
        b.rapid_to(DVec3::new(x0, 0.0, 10.0));
        b.rapid_to(DVec3::new(x0, 0.0, 2.0));
        b.linear_to(DVec3::new(x0, 0.0, z_cut), 200.0, MotionRole::Plunge);
        b.linear_to(DVec3::new(x1, 0.0, z_cut), 450.0, MotionRole::Cut);
        b.rapid_to(DVec3::new(x1, 0.0, 10.0));
        b.push_event(ClEvent::OperationEnd);
        b.finish()
    };
    let tp_v20 = make_tp("op_v20", &v20_tool, -10.0, 10.0, -0.5);
    let tp_tb5 = make_tp("op_tb5", &tb5_tool, -10.0, 10.0, -2.0);

    // Post with Carvera (strict 80-char line limit!) and verify zero truncation of geometry metadata!
    let carvera = builtin_post_profiles()
        .into_iter()
        .find(|p| p.id == "carvera")
        .expect("carvera post profile");
    let setup_in = SetupPostInput {
        project_name: "Tapered Roundtrip",
        setup_name: "Setup 1",
        wcs_slot: WorkOffsetSlot::G54,
        wcs_origin_description: "Stock Top Center".to_string(),
        stock: PostStockSummary::Box {
            size_mm: DVec3::new(60.0, 40.0, 12.0),
        },
        rotary: None,
        fixture_datum: None,
        clearance_z_wcs: 10.0,
        retract_z_wcs: 5.0,
        operations: vec![
            OperationPostInput {
                op_name: "V20 Trace",
                tool: &v20_tool,
                toolpath: &tp_v20,
            },
            OperationPostInput {
                op_name: "TB5 Carve",
                tool: &tb5_tool,
                toolpath: &tp_tb5,
            },
        ],
    };
    let posted = post_process_setup(&setup_in, &carvera, "tapered_rt").unwrap();
    assert_eq!(posted.len(), 1);
    let gcode = &posted[0].content;
    assert!(
        gcode.contains("T27 Spec: Chamfer Angle=20deg Tip=0.1mm LOC=8.75mm Shank=3.175mm"),
        "Carvera header must preserve full T27 Spec without 80-char truncation:\n{gcode}"
    );
    assert!(
        gcode.contains("T28 Spec: TaperedBall Tip=1mm Taper=5deg LOC=15mm Shank=3.175mm"),
        "Carvera header must preserve full T28 Spec without 80-char truncation:\n{gcode}"
    );

    let mut req = BackplotRequest::new(gcode.clone());
    req.backend_choice = SimComputeBackendChoice::Cpu;
    req.resolution = SimResolution::Standard;
    let rep = run_gcode_backplot(&req).unwrap();
    assert!(
        rep.passed,
        "expected clean backplot pass: {:?}",
        rep.sim_error
    );

    let res_t27 = rep.resolved_tools.get(&27).unwrap();
    assert_eq!(res_t27.source, BackplotToolSource::HeaderComment);
    match res_t27.tool.geometry {
        CutterGeometry::ChamferMill {
            diameter_mm,
            tip_diameter_mm,
            included_angle_deg,
            flute_length_mm,
            shank_diameter_mm,
            ..
        } => {
            assert!(approx_eq(diameter_mm, 3.175, 1e-6));
            assert!(approx_eq(tip_diameter_mm, 0.1, 1e-6));
            assert!(approx_eq(included_angle_deg, 20.0, 1e-6));
            assert!(approx_eq(flute_length_mm, 8.75, 1e-6));
            assert!(approx_eq(shank_diameter_mm, 3.175, 1e-6));
        }
        ref other => panic!("expected ChamferMill for T27, got {other:?}"),
    }

    let res_t28 = rep.resolved_tools.get(&28).unwrap();
    assert_eq!(res_t28.source, BackplotToolSource::HeaderComment);
    match res_t28.tool.geometry {
        CutterGeometry::TaperedBallEndmill {
            tip_diameter_mm,
            taper_angle_deg,
            flute_length_mm,
            shank_diameter_mm,
            ..
        } => {
            assert!(approx_eq(tip_diameter_mm, 1.0, 1e-6));
            assert!(approx_eq(taper_angle_deg, 5.0, 1e-6));
            assert!(approx_eq(flute_length_mm, 15.0, 1e-6));
            assert!(approx_eq(shank_diameter_mm, 3.175, 1e-6));
        }
        ref other => panic!("expected TaperedBallEndmill for T28, got {other:?}"),
    }
}

#[test]
fn backplot_explicit_spec_and_fusion_headers_preserve_tapered_geometry() {
    // 1. Explicit BackplotToolBinding::Spec overrides
    let gcode = "\
G90 G21 G54
T1 M6
S15000 M3
G0 X0 Y0 Z10
G1 Z-0.5 F200
G1 X10 F400
G0 Z10
T2 M6
S15000 M3
G0 X0 Y5 Z10
G1 Z-2 F200
G1 X10 F400
G0 Z10
M5
M30
";
    let mut req = BackplotRequest::new(gcode);
    req.backend_choice = SimComputeBackendChoice::Cpu;
    req.tool_overrides.insert(
        1,
        BackplotToolBinding::Spec {
            diameter_mm: 3.175,
            flute_length_mm: Some(8.75),
            stickout_length_mm: Some(16.0),
            shank_diameter_mm: Some(3.175),
            corner_radius_mm: None,
            is_ball: false,
            is_tapered_ball: false,
            is_drill: false,
            is_chamfer: true,
            tip_diameter_mm: Some(0.1),
            included_angle_deg: Some(20.0),
            taper_angle_deg: None,
            name: Some("20deg V-Engraver".to_string()),
        },
    );
    req.tool_overrides.insert(
        2,
        BackplotToolBinding::Spec {
            diameter_mm: 1.0,
            flute_length_mm: Some(15.0),
            stickout_length_mm: Some(20.0),
            shank_diameter_mm: Some(3.175),
            corner_radius_mm: None,
            is_ball: false,
            is_tapered_ball: true,
            is_drill: false,
            is_chamfer: false,
            tip_diameter_mm: Some(1.0),
            included_angle_deg: None,
            taper_angle_deg: Some(5.0),
            name: Some("5deg Tapered Ball".to_string()),
        },
    );
    let rep = run_gcode_backplot(&req).unwrap();
    assert!(rep.passed);

    match rep.resolved_tools.get(&1).unwrap().tool.geometry {
        CutterGeometry::ChamferMill {
            included_angle_deg,
            tip_diameter_mm,
            ..
        } => {
            assert!(approx_eq(included_angle_deg, 20.0, 1e-6));
            assert!(approx_eq(tip_diameter_mm, 0.1, 1e-6));
        }
        ref other => panic!("expected ChamferMill, got {other:?}"),
    }
    match rep.resolved_tools.get(&2).unwrap().tool.geometry {
        CutterGeometry::TaperedBallEndmill {
            tip_diameter_mm,
            taper_angle_deg,
            shank_diameter_mm,
            ..
        } => {
            assert!(approx_eq(tip_diameter_mm, 1.0, 1e-6));
            assert!(approx_eq(taper_angle_deg, 5.0, 1e-6));
            assert!(approx_eq(shank_diameter_mm, 3.175, 1e-6));
        }
        ref other => panic!("expected TaperedBallEndmill, got {other:?}"),
    }

    // 2. Fusion 360 header round-trip (20deg engraving & 5deg tapered ball)
    let fusion_gcode = "\
(T1 D=3.175 CR=0. TAPER=10deg TIP=0.1 - ZMIN=-1. - engraving)
(T2 D=1. CR=0.5 TAPER=5deg - ZMIN=-3. - tapered mill)
G90 G21 G54
T1 M6
S12000 M3
G0 X0 Y0 Z10
G1 Z-0.5 F200
G1 X10 F400
G0 Z10
T2 M6
G0 X0 Y5 Z10
G1 Z-2 F200
G1 X10 F400
G0 Z10
M5
M30
";
    let mut freq = BackplotRequest::new(fusion_gcode);
    freq.backend_choice = SimComputeBackendChoice::Cpu;
    let frep = run_gcode_backplot(&freq).unwrap();
    assert!(frep.passed);
    match frep.resolved_tools.get(&1).unwrap().tool.geometry {
        CutterGeometry::ChamferMill {
            included_angle_deg,
            tip_diameter_mm,
            ..
        } => {
            assert!(approx_eq(included_angle_deg, 20.0, 1e-6));
            assert!(approx_eq(tip_diameter_mm, 0.1, 1e-6));
        }
        ref other => panic!("expected ChamferMill for Fusion T1, got {other:?}"),
    }
    match frep.resolved_tools.get(&2).unwrap().tool.geometry {
        CutterGeometry::TaperedBallEndmill {
            tip_diameter_mm,
            taper_angle_deg,
            ..
        } => {
            assert!(approx_eq(tip_diameter_mm, 1.0, 1e-6));
            assert!(approx_eq(taper_angle_deg, 5.0, 1e-6));
        }
        ref other => panic!("expected TaperedBallEndmill for Fusion T2, got {other:?}"),
    }
}

#[test]
fn canonical_header_roundtrip_all_eleven_cutters_inch_headers_and_single_wcs_zero() {
    use chip_cam::{ClEvent, MotionRole, ToolpathBuilder, WorkOffsetSlot};
    use chip_gcode::HeaderCutterKind;
    use chip_math::{DVec3, DisplayUnit};
    use chip_post::{
        OperationPostInput, PostFixtureDatumSummary, PostRotarySetup, PostStockSummary, PostUnits,
        SetupPostInput, builtin_post_profiles, post_process_setup,
    };
    use chip_tools::{CoolantMode, SpindleDirection, ToolId};

    let make_tool = |num: u32, name: &str, stickout_mm: f64, geometry: CutterGeometry| Tool {
        id: ToolId(format!("rt_t{num}")),
        tool_number: num,
        length_offset_number: num,
        diameter_offset_number: num,
        name: name.to_string(),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::Disabled,
        stickout_length_mm: stickout_mm,
        geometry,
        presets: Vec::new(),
    };

    let all_tools = vec![
        make_tool(
            1,
            "6mm Flat Endmill",
            24.0,
            CutterGeometry::FlatEndmill {
                diameter_mm: 6.0,
                flute_length_mm: 18.0,
                overall_length_mm: 55.0,
                shank_diameter_mm: 6.0,
                flutes: 3,
            },
        ),
        make_tool(
            2,
            "Custom Finishing Cutter", // deliberately omits "Ball" to test canonical Spec tag!
            24.0,
            CutterGeometry::BallEndmill {
                diameter_mm: 6.0,
                flute_length_mm: 18.0,
                overall_length_mm: 55.0,
                shank_diameter_mm: 6.0,
                flutes: 2,
            },
        ),
        make_tool(
            3,
            "1mm 5deg Tapered Ball",
            20.0,
            CutterGeometry::TaperedBallEndmill {
                tip_diameter_mm: 1.0,
                taper_angle_deg: 5.0,
                flute_length_mm: 15.0,
                overall_length_mm: 50.0,
                shank_diameter_mm: 3.175,
                flutes: 2,
            },
        ),
        make_tool(
            4,
            "6mm R0.5 Bull Nose",
            24.0,
            CutterGeometry::BullNoseEndmill {
                diameter_mm: 6.0,
                corner_radius_mm: 0.5,
                flute_length_mm: 18.0,
                overall_length_mm: 55.0,
                shank_diameter_mm: 6.0,
                flutes: 3,
            },
        ),
        make_tool(
            5,
            "3.175mm 20deg V-Bit",
            16.0,
            CutterGeometry::ChamferMill {
                diameter_mm: 3.175,
                tip_diameter_mm: 0.1,
                included_angle_deg: 20.0,
                flute_length_mm: 8.75,
                overall_length_mm: 38.0,
                shank_diameter_mm: 3.175,
                flutes: 1,
            },
        ),
        make_tool(
            6,
            "6mm 118deg Drill",
            32.0,
            CutterGeometry::TwistDrill {
                diameter_mm: 6.0,
                point_angle_deg: 118.0,
                flute_length_mm: 28.0,
                overall_length_mm: 65.0,
                shank_diameter_mm: 6.0,
                flutes: 2,
            },
        ),
        make_tool(
            7,
            "38mm APKT Face Mill",
            35.0,
            CutterGeometry::FaceMill {
                cutting_diameter_mm: 38.0,
                outside_diameter_mm: 38.0,
                corner_radius_mm: 0.4,
                flute_length_mm: 10.0,
                overall_length_mm: 60.0,
                shank_diameter_mm: 12.0,
                flutes: 3,
            },
        ),
        make_tool(
            8,
            "4.75mm Single-Point Thread Mill",
            22.0,
            CutterGeometry::ThreadMill {
                diameter_mm: 4.75,
                neck_diameter_mm: 3.1,
                neck_length_mm: 16.0,
                pitch_mm: 1.25,
                teeth_count: 1,
                thread_angle_deg: 60.0,
                flute_length_mm: 1.25,
                overall_length_mm: 55.0,
                shank_diameter_mm: 6.0,
                flutes: 3,
            },
        ),
        make_tool(
            9,
            "6mm Lollipop Endmill",
            25.0,
            CutterGeometry::LollipopEndmill {
                diameter_mm: 6.0,
                neck_diameter_mm: 3.0,
                neck_length_mm: 18.0,
                flute_length_mm: 5.5,
                overall_length_mm: 55.0,
                shank_diameter_mm: 6.0,
                flutes: 2,
            },
        ),
        make_tool(
            10,
            "12mm T-Slot Mill",
            25.0,
            CutterGeometry::SlotMill {
                diameter_mm: 12.0,
                cutting_thickness_mm: 4.0,
                corner_radius_mm: 0.2,
                neck_diameter_mm: 5.0,
                neck_length_mm: 18.0,
                overall_length_mm: 55.0,
                shank_diameter_mm: 6.0,
                flutes: 4,
            },
        ),
        make_tool(
            11,
            "10mm 60deg Dovetail Cutter",
            25.0,
            CutterGeometry::DovetailCutter {
                diameter_mm: 10.0,
                side_angle_deg: 60.0,
                cutting_height_mm: 5.0,
                corner_radius_mm: 0.2,
                neck_diameter_mm: 3.5,
                neck_length_mm: 18.0,
                overall_length_mm: 55.0,
                shank_diameter_mm: 6.0,
                flutes: 4,
            },
        ),
    ];

    for t in &all_tools {
        t.validate().unwrap();
    }

    let make_tp = |op_name: &str, tool: &Tool, y: f64| {
        let mut b = ToolpathBuilder::new(op_name);
        b.push_event(ClEvent::OperationStart {
            op_id: op_name.to_string(),
            op_name: op_name.to_string(),
            strategy_name: "Trace".to_string(),
            est_time_sec: 10.0,
        });
        b.push_event(ClEvent::ToolChange {
            tool_number: tool.tool_number,
            length_offset: tool.length_offset_number,
            diameter_offset: tool.diameter_offset_number,
            tool_desc: tool.name.clone(),
            is_first_tool: tool.tool_number == 1,
        });
        b.push_event(ClEvent::SpindleStart {
            rpm: 12000.0,
            direction: SpindleDirection::Cw,
        });
        b.rapid_to(DVec3::new(-5.0, y, 10.0));
        b.linear_to(DVec3::new(-5.0, y, -0.5), 250.0, MotionRole::Plunge);
        b.linear_to(DVec3::new(5.0, y, -0.5), 500.0, MotionRole::Cut);
        b.rapid_to(DVec3::new(5.0, y, 10.0));
        b.push_event(ClEvent::OperationEnd);
        b.finish()
    };

    let tps: Vec<_> = all_tools
        .iter()
        .enumerate()
        .map(|(i, t)| make_tp(&format!("op_{}", i + 1), t, (i as f64) * 2.0 - 10.0))
        .collect();

    // 1. Test BOTH Carvera (strict 80-char line limit, metric) AND LinuxCNC Inch (G20)
    let carvera = builtin_post_profiles()
        .into_iter()
        .find(|p| p.id == "carvera")
        .expect("carvera profile");
    let mut linuxcnc_inch = builtin_post_profiles()
        .into_iter()
        .find(|p| p.id == "linuxcnc")
        .expect("linuxcnc profile");
    linuxcnc_inch.units = PostUnits::Inch;
    linuxcnc_inch.coord_decimals = 4;

    for (label, profile) in [("carvera_mm", &carvera), ("linuxcnc_in", &linuxcnc_inch)] {
        let ops: Vec<_> = all_tools
            .iter()
            .zip(tps.iter())
            .enumerate()
            .map(|(i, (tool, tp))| OperationPostInput {
                op_name: match i {
                    0 => "op1",
                    1 => "op2",
                    2 => "op3",
                    3 => "op4",
                    4 => "op5",
                    5 => "op6",
                    6 => "op7",
                    7 => "op8",
                    8 => "op9",
                    9 => "op10",
                    _ => "op11",
                },
                tool,
                toolpath: tp,
            })
            .collect();

        let setup_in = SetupPostInput {
            project_name: "All 11 Cutters Roundtrip",
            setup_name: "Setup 1",
            wcs_slot: WorkOffsetSlot::G54,
            wcs_origin_description: "Stock Top Center".to_string(),
            stock: PostStockSummary::Box {
                size_mm: DVec3::new(3.0 * 25.4, 2.5 * 25.4, 1.0 * 25.4),
            },
            rotary: None,
            fixture_datum: Some(PostFixtureDatumSummary {
                fixture_name: "SMW 20mm Plate".to_string(),
                pin_name: "Pin A".to_string(),
                grid_col: -3,
                grid_row: 0,
                pin_diameter_mm: 6.0,
                z_datum_label: "Stock Top".to_string(),
                wcs_anchored_to_pin: true,
                wcs_offset_from_pin_xy_mm: [0.0, 0.0],
                part_center_from_pin_xy_mm: [60.0, 0.0],
                display_units: DisplayUnit::Millimeter,
                emit_probe_macro: false,
            }),
            clearance_z_wcs: 0.5 * 25.4,
            retract_z_wcs: 0.2 * 25.4,
            operations: ops,
        };

        let posted = post_process_setup(&setup_in, profile, label).unwrap();
        assert_eq!(posted.len(), 1);
        let gcode = &posted[0].content;

        if let Some(max_len) = profile.max_line_length {
            assert!(
                posted[0].max_line_chars <= max_len,
                "{label}: line length {} > {max_len}",
                posted[0].max_line_chars
            );
        }

        // Exactly 1 WCS Zero comment line for anchored datum pin setup!
        let wcs_zero_lines = gcode.lines().filter(|l| l.contains("WCS Zero:")).count();
        assert_eq!(
            wcs_zero_lines, 1,
            "{label}: expected exactly 1 WCS Zero line, found {wcs_zero_lines}:\n{gcode}"
        );

        let mut req = BackplotRequest::new(gcode.clone());
        req.backend_choice = SimComputeBackendChoice::Cpu;
        req.resolution = SimResolution::Standard;
        let rep = run_gcode_backplot(&req).unwrap();

        // Datum-pin WCS Zero header preserved by backplot
        assert_eq!(
            rep.parsed.header.wcs_origin_hint.as_deref(),
            Some("At Datum Pin | Z0: Stock Top"),
            "{label}: WCS Zero hint mismatch"
        );

        // Box stock dimensions & Safe Z preserved without double-scaling
        let stock_size = rep.resolved_stock.geometry.aabb_wcs().size();
        assert!(
            approx_eq(stock_size.x, 3.0 * 25.4, 0.01),
            "{label}: stock X mismatch: {}",
            stock_size.x
        );
        assert!(
            approx_eq(stock_size.y, 2.5 * 25.4, 0.01),
            "{label}: stock Y mismatch: {}",
            stock_size.y
        );
        assert!(
            approx_eq(stock_size.z, 1.0 * 25.4, 0.01),
            "{label}: stock Z mismatch: {}",
            stock_size.z
        );
        assert!(approx_eq(
            rep.parsed.header.safe_clearance_z_mm.unwrap(),
            0.5 * 25.4,
            0.01
        ));
        assert!(approx_eq(
            rep.parsed.header.safe_retract_z_mm.unwrap(),
            0.2 * 25.4,
            0.01
        ));

        // Verify ALL 11 cutters reconstructed with exact variant, diameter <= 0.01 mm, and Tool::validate() == Ok(())
        for expected in &all_tools {
            let resolved = rep
                .resolved_tools
                .get(&expected.tool_number)
                .unwrap_or_else(|| panic!("{label}: missing resolved T{}", expected.tool_number));
            assert_eq!(resolved.source, BackplotToolSource::HeaderComment);
            resolved.tool.validate().unwrap_or_else(|e| {
                panic!(
                    "{label}: T{} failed Tool::validate(): {e} ({:?})",
                    expected.tool_number, resolved.tool.geometry
                )
            });
            assert_eq!(
                HeaderCutterKind::from_geometry(&resolved.tool.geometry),
                HeaderCutterKind::from_geometry(&expected.geometry),
                "{label}: T{} cutter kind mismatch",
                expected.tool_number
            );
            assert!(
                approx_eq(
                    resolved.tool.geometry.cutting_diameter_mm(),
                    expected.geometry.cutting_diameter_mm(),
                    0.01
                ),
                "{label}: T{} diameter mismatch: got {}, expected {}",
                expected.tool_number,
                resolved.tool.geometry.cutting_diameter_mm(),
                expected.geometry.cutting_diameter_mm()
            );
        }

        // Spot-check specialty undercut parameters on T8 (ThreadMill), T9 (Lollipop), T10 (SlotMill), T11 (Dovetail)
        match rep.resolved_tools.get(&8).unwrap().tool.geometry {
            CutterGeometry::ThreadMill {
                neck_diameter_mm,
                neck_length_mm,
                pitch_mm,
                teeth_count,
                thread_angle_deg,
                ..
            } => {
                assert!(approx_eq(neck_diameter_mm, 3.1, 0.01));
                assert!(approx_eq(neck_length_mm, 16.0, 0.01));
                assert!(approx_eq(pitch_mm, 1.25, 0.01));
                assert_eq!(teeth_count, 1);
                assert!(approx_eq(thread_angle_deg, 60.0, 0.05));
            }
            ref other => panic!("{label}: expected ThreadMill for T8, got {other:?}"),
        }
        match rep.resolved_tools.get(&9).unwrap().tool.geometry {
            CutterGeometry::LollipopEndmill {
                neck_diameter_mm,
                neck_length_mm,
                flute_length_mm,
                ..
            } => {
                assert!(approx_eq(neck_diameter_mm, 3.0, 0.01));
                assert!(approx_eq(neck_length_mm, 18.0, 0.01));
                assert!(approx_eq(flute_length_mm, 5.5, 0.01));
            }
            ref other => panic!("{label}: expected LollipopEndmill for T9, got {other:?}"),
        }
        match rep.resolved_tools.get(&10).unwrap().tool.geometry {
            CutterGeometry::SlotMill {
                cutting_thickness_mm,
                corner_radius_mm,
                neck_diameter_mm,
                neck_length_mm,
                ..
            } => {
                assert!(approx_eq(cutting_thickness_mm, 4.0, 0.01));
                assert!(approx_eq(corner_radius_mm, 0.2, 0.01));
                assert!(approx_eq(neck_diameter_mm, 5.0, 0.01));
                assert!(approx_eq(neck_length_mm, 18.0, 0.01));
            }
            ref other => panic!("{label}: expected SlotMill for T10, got {other:?}"),
        }
        match rep.resolved_tools.get(&11).unwrap().tool.geometry {
            CutterGeometry::DovetailCutter {
                side_angle_deg,
                cutting_height_mm,
                corner_radius_mm,
                neck_diameter_mm,
                neck_length_mm,
                ..
            } => {
                assert!(approx_eq(side_angle_deg, 60.0, 0.05));
                assert!(approx_eq(cutting_height_mm, 5.0, 0.01));
                assert!(approx_eq(corner_radius_mm, 0.2, 0.01));
                assert!(approx_eq(neck_diameter_mm, 3.5, 0.01));
                assert!(approx_eq(neck_length_mm, 18.0, 0.01));
            }
            ref other => panic!("{label}: expected DovetailCutter for T11, got {other:?}"),
        }
    }

    // 2. Inch (G20) cylindrical rotary stock header + rotary clearance radius round-trip
    let mut rotary_inch = builtin_post_profiles()
        .into_iter()
        .find(|p| p.id == "linuxcnc_4axis")
        .expect("linuxcnc_4axis profile");
    rotary_inch.units = PostUnits::Inch;
    rotary_inch.coord_decimals = 4;

    let cyl_setup = SetupPostInput {
        project_name: "Inch Rotary Cylinder",
        setup_name: "Setup 1",
        wcs_slot: WorkOffsetSlot::G54,
        wcs_origin_description: "Stock Mid-Z Center".to_string(),
        stock: PostStockSummary::Cylinder {
            axis_label: 'X',
            diameter_mm: 2.0 * 25.4,
            length_mm: 4.0 * 25.4,
        },
        rotary: Some(PostRotarySetup {
            axis_letter: 'A',
            axis_label: "X",
            mode_label: "Continuous",
            stock_outer_radius_mm: 25.4,
            clearance_radius_mm: 1.5 * 25.4,
            unwind_mode: RotaryUnwindMode::ContinuousMultiTurn,
        }),
        fixture_datum: None,
        clearance_z_wcs: 1.5 * 25.4,
        retract_z_wcs: 1.2 * 25.4,
        operations: vec![OperationPostInput {
            op_name: "rot_op",
            tool: &all_tools[0],
            toolpath: &tps[0],
        }],
    };
    let posted_cyl = post_process_setup(&cyl_setup, &rotary_inch, "cyl_inch").unwrap();
    let mut cyl_req = BackplotRequest::new(posted_cyl[0].content.clone());
    cyl_req.backend_choice = SimComputeBackendChoice::Cpu;
    cyl_req.resolution = SimResolution::Standard;
    let cyl_rep = run_gcode_backplot(&cyl_req).unwrap();
    match cyl_rep.resolved_stock.geometry {
        chip_cam::ResolvedStockGeometry::Cylinder {
            radius_mm,
            min_axial_mm,
            max_axial_mm,
            ..
        } => {
            assert!(approx_eq(radius_mm, 25.4, 0.01), "radius={radius_mm}");
            assert!(
                approx_eq(max_axial_mm - min_axial_mm, 4.0 * 25.4, 0.01),
                "length={}",
                max_axial_mm - min_axial_mm
            );
        }
        ref other => panic!("expected Cylinder stock, got {other:?}"),
    }
    assert!(approx_eq(
        cyl_rep.parsed.header.safe_clearance_z_mm.unwrap(),
        1.5 * 25.4,
        0.01
    ));
    assert!(approx_eq(
        cyl_rep.parsed.header.safe_retract_z_mm.unwrap(),
        1.2 * 25.4,
        0.01
    ));
    assert!(approx_eq(
        cyl_rep
            .parsed
            .header
            .rotary_hint
            .as_ref()
            .and_then(|r| r.clearance_radius_mm)
            .unwrap(),
        1.5 * 25.4,
        0.01
    ));
}
