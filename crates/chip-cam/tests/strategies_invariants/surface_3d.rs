use chip_cam::{
    BoxAnchor27, HeightReference, HeightSpec, MotionRole, Operation, OperationKind,
    SegmentMotion3D, Setup, StockConfig, StrategyParams, WcsOriginMode, WorkOffsetSlot,
};
use chip_math::{DisplayUnit, ParamLength};
use chip_tools::{CutterGeometry, Tool, default_starter_tool_library};

use super::{gen_op_simple, torture_block_setup};

fn sculpted_dome_setup() -> (chip_cad::CadDocument, chip_cam::ResolvedSetup) {
    use chip_cad::{MeshImportOptions, load_mesh_cad_document};
    use chip_fixtures::sample_sculpted_dome_stl_bytes;

    let dome_stl = sample_sculpted_dome_stl_bytes();
    let dome_doc = load_mesh_cad_document(
        "sculpted_dome.stl",
        &dome_stl,
        &MeshImportOptions::default(),
    )
    .unwrap();
    let mut setup = Setup::new("setup_dome", "3D Dome Setup", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::RelativeBox {
        symmetric_xy: true,
        side_pos_x: ParamLength::from_mm(2.0),
        side_neg_x: ParamLength::from_mm(2.0),
        side_pos_y: ParamLength::from_mm(2.0),
        side_neg_y: ParamLength::from_mm(2.0),
        top_offset_z: ParamLength::from_mm(1.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(12.0),
        round_increment_mm: None,
    };
    let resolved = setup.resolve(&dome_doc, DisplayUnit::Millimeter).unwrap();
    (dome_doc, resolved)
}

#[test]
fn adaptive3d_detect_flats_and_waterline3d_machine_stl_dome_crash_free() {
    use chip_cam::WaterlineOrderMode;
    use chip_sim::{
        MachineKinematicsConfig, SetupSimulationInput, SimOperationInput, SimResolution,
        SimVerificationConfig, run_setup_simulation,
    };

    let starter = default_starter_tool_library();
    let flat_6mm = &starter.tools[0];
    let ball_6mm = starter
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::BallEndmill { .. }))
        .unwrap();
    let (dome_doc, resolved_dome) = sculpted_dome_setup();
    // Stock top = 0.0, Model top (dome apex) = -1.0, Pedestal flat top = -26.0, Model bottom = -34.0

    let mut op_adap3d = Operation::new("op_adap3d", "3D Adaptive Rough", OperationKind::Adaptive3D);
    op_adap3d.tool_id = Some(flat_6mm.id.clone());
    op_adap3d.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -25.0);
    op_adap3d.passes.stock_to_leave_radial = ParamLength::from_mm(0.5);
    op_adap3d.passes.stock_to_leave_axial = ParamLength::from_mm(0.3);
    if let StrategyParams::Adaptive3D(p) = op_adap3d.strategy_mut() {
        p.max_roughing_stepdown = ParamLength::from_mm(6.0);
        p.fine_stepdown = ParamLength::from_mm(2.0);
        p.adaptive.optimal_load = ParamLength::from_mm(1.5);
        p.detect_flats = true;
    }
    let tp_adap3d = gen_op_simple(&dome_doc, &resolved_dome, &op_adap3d, flat_6mm, true);
    assert!(
        tp_adap3d.segments_wcs.len() > 40,
        "Adaptive3D should generate rich multi-level trochoidal passes"
    );

    // Verify flat-plateau landing near pedestal top `Z = -26.0 + 0.3 = -25.7 mm`
    let landed_on_pedestal = tp_adap3d.segments_wcs.iter().any(|s| {
        matches!(s.motion, SegmentMotion3D::Linear { .. }) && (s.end_wcs.z - (-25.7)).abs() < 0.08
    });
    assert!(
        landed_on_pedestal,
        "Adaptive3D with detect_flats=true must land cleanly on pedestal plateau (-25.7 mm)"
    );

    let mut op_wl3d = Operation::new(
        "op_wl3d",
        "3D Waterline Semi-Finish",
        OperationKind::Waterline3D,
    );
    op_wl3d.tool_id = Some(ball_6mm.id.clone());
    op_wl3d.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -25.0);
    op_wl3d.passes.max_stepdown = ParamLength::from_mm(2.0);
    if let StrategyParams::Waterline3D(p) = op_wl3d.strategy_mut() {
        p.adaptive_stepdown = true;
        p.detect_flats = true;
        p.order_mode = WaterlineOrderMode::ByLevel;
    }
    let tp_wl3d = gen_op_simple(&dome_doc, &resolved_dome, &op_wl3d, ball_6mm, false);
    assert!(
        tp_wl3d.segments_wcs.len() > 40,
        "Waterline3D should emit smooth Z-level dome contours"
    );

    let sim_ops = vec![
        SimOperationInput::from_operation(&op_adap3d, flat_6mm, &tp_adap3d),
        SimOperationInput::from_operation(&op_wl3d, ball_6mm, &tp_wl3d),
    ];
    let sim_res = run_setup_simulation(&SetupSimulationInput {
        doc: &dome_doc,
        setup: &resolved_dome,
        target_bodies: &[],
        fixtures: &[],
        operations: &sim_ops,
        kinematics: MachineKinematicsConfig::default(),
        resolution: SimResolution::Standard,
        verify_config: SimVerificationConfig::default(),
        initial_stock: None,
        initial_raw_volume_mm3: None,
        carried_over_from_setup: None,
        cancel: None,
        ..SetupSimulationInput::new(&dome_doc, &resolved_dome, &[])
    })
    .unwrap();
    assert_eq!(
        sim_res.critical_error_count(),
        0,
        "Sculpted Dome Adaptive3D + Waterline3D must pass 5-rule simulation with 0 crashes/gouges, got: {:#?}",
        sim_res.diagnostics
    );
    assert!(
        sim_res.removed_volume_mm3 > 25_000.0,
        "Expected substantial 3D stock removal around dome, got {:.1} mm³",
        sim_res.removed_volume_mm3
    );
}

#[test]
fn waterline3d_steep_slope_filter_skips_shallow_dome_apex() {
    let starter = default_starter_tool_library();
    let ball_6mm = starter
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::BallEndmill { .. }))
        .unwrap();
    let (dome_doc, resolved_dome) = sculpted_dome_setup();

    let mut op_wl_steep =
        Operation::new("op_wl_steep", "Steep Waterline", OperationKind::Waterline3D);
    op_wl_steep.tool_id = Some(ball_6mm.id.clone());
    op_wl_steep.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -24.0);
    op_wl_steep.passes.max_stepdown = ParamLength::from_mm(2.0);
    if let StrategyParams::Waterline3D(p) = op_wl_steep.strategy_mut() {
        p.min_slope_deg = 35.0;
        p.max_slope_deg = 90.0;
        p.adaptive_stepdown = false;
    }

    let tp_steep = gen_op_simple(&dome_doc, &resolved_dome, &op_wl_steep, ball_6mm, true);
    let max_cut_z = tp_steep
        .segments_wcs
        .iter()
        .filter(|s| {
            matches!(
                s.motion,
                SegmentMotion3D::Linear {
                    role: MotionRole::FinishCut,
                    ..
                } | SegmentMotion3D::Arc {
                    role: MotionRole::FinishCut,
                    ..
                }
            )
        })
        .map(|s| s.end_wcs.z)
        .fold(f64::NEG_INFINITY, f64::max);
    assert!(
        max_cut_z < -3.0,
        "min_slope_deg=35° should skip shallow dome apex, got max_cut_z={max_cut_z:.2}"
    );
}

#[test]
fn adaptive3d_on_obj_wave_and_waterline3d_on_step_solid_succeed() {
    use chip_cad::{MeshImportOptions, load_mesh_cad_document};
    use chip_fixtures::sample_relief_wave_obj_text;
    use chip_sim::{
        MachineKinematicsConfig, SetupSimulationInput, SimOperationInput, SimResolution,
        SimVerificationConfig, run_setup_simulation,
    };

    let starter = default_starter_tool_library();
    let flat_6mm = &starter.tools[0];
    let ball_6mm = starter
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::BallEndmill { .. }))
        .unwrap();

    // 1. Relief Wave (OBJ) Adaptive3D + 5-rule sim
    let wave_obj = sample_relief_wave_obj_text();
    let wave_doc = load_mesh_cad_document(
        "relief_wave.obj",
        wave_obj.as_bytes(),
        &MeshImportOptions::default(),
    )
    .unwrap();
    let mut wave_setup = Setup::new("setup_wave", "Wave Setup", WorkOffsetSlot::G54);
    let resolved_wave = wave_setup
        .resolve(&wave_doc, DisplayUnit::Millimeter)
        .unwrap();
    let mut op_wave = Operation::new("op_wave_a3d", "Wave 3D Adaptive", OperationKind::Adaptive3D);
    op_wave.tool_id = Some(flat_6mm.id.clone());
    op_wave.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -8.0);
    if let StrategyParams::Adaptive3D(p) = op_wave.strategy_mut() {
        p.max_roughing_stepdown = ParamLength::from_mm(4.0);
        p.fine_stepdown = ParamLength::from_mm(2.0);
        p.adaptive.optimal_load = ParamLength::from_mm(1.5);
    }
    let tp_wave = gen_op_simple(&wave_doc, &resolved_wave, &op_wave, flat_6mm, true);
    let sim_wave = run_setup_simulation(&SetupSimulationInput {
        doc: &wave_doc,
        setup: &resolved_wave,
        target_bodies: &[],
        fixtures: &[],
        operations: &[SimOperationInput::from_operation(
            &op_wave, flat_6mm, &tp_wave,
        )],
        kinematics: MachineKinematicsConfig::default(),
        resolution: SimResolution::Standard,
        verify_config: SimVerificationConfig::default(),
        initial_stock: None,
        initial_raw_volume_mm3: None,
        carried_over_from_setup: None,
        cancel: None,
        ..SetupSimulationInput::new(&wave_doc, &resolved_wave, &[])
    })
    .unwrap();
    assert_eq!(
        sim_wave.critical_error_count(),
        0,
        "OBJ Relief Wave Adaptive3D sim errors: {:#?}",
        sim_wave.diagnostics
    );

    // 2. Waterline3D on STEP B-Rep solid (`sample_cam_torture_block_step`)
    let (step_doc, _, _) = torture_block_setup();
    let mut step_setup = Setup::new("setup_step3d", "STEP 3D", WorkOffsetSlot::G54);
    let resolved_step = step_setup
        .resolve(&step_doc, DisplayUnit::Millimeter)
        .unwrap();
    let mut op_step_wl = Operation::new("op_step_wl", "STEP Waterline", OperationKind::Waterline3D);
    op_step_wl.tool_id = Some(ball_6mm.id.clone());
    op_step_wl.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -8.0);
    op_step_wl.passes.max_stepdown = ParamLength::from_mm(2.5);
    let tp_step_wl = gen_op_simple(&step_doc, &resolved_step, &op_step_wl, ball_6mm, true);
    assert!(!tp_step_wl.segments_wcs.is_empty());
}

#[test]
fn parallel3d_cross_pass_and_shallow_slope_filter_on_dome() {
    use chip_cam::{MachiningBoundaryMode, ParallelCutDirection, ToolContainmentMode};

    let mut ball_6mm = default_starter_tool_library()
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::BallEndmill { .. }))
        .unwrap()
        .clone();
    ball_6mm.stickout_length_mm = 32.0;
    let (dome_doc, resolved_dome) = sculpted_dome_setup();

    let mut op_par = Operation::new("op_par3d", "3D Parallel 45°", OperationKind::Parallel3D);
    op_par.tool_id = Some(ball_6mm.id.clone());
    op_par.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -25.0);
    if let StrategyParams::Parallel3D(p) = op_par.strategy_mut() {
        p.boundary.boundary_mode = MachiningBoundaryMode::ModelSilhouette;
        p.boundary.tool_containment = ToolContainmentMode::ToolInsideBoundary;
        p.use_cusp_height = true;
        p.cusp_height = ParamLength::from_mm(0.08);
        p.pass_angle_deg = 45.0;
        p.cross_pass = false;
        p.cut_direction = ParallelCutDirection::ZigZag;
    }
    let tp_par_single = gen_op_simple(&dome_doc, &resolved_dome, &op_par, &ball_6mm, true);

    // 1. cross_pass=true roughly doubles Parallel3D cutting distance
    let mut op_par_cross = op_par.clone();
    op_par_cross.id = "op_par3d_cross".to_string();
    if let StrategyParams::Parallel3D(p) = op_par_cross.strategy_mut() {
        p.cross_pass = true;
    }
    let tp_par_cross = gen_op_simple(&dome_doc, &resolved_dome, &op_par_cross, &ball_6mm, true);
    assert!(
        tp_par_cross.stats.cutting_distance_mm > 1.8 * tp_par_single.stats.cutting_distance_mm,
        "cross_pass=true should roughly double Parallel3D cutting distance ({:.1} vs {:.1})",
        tp_par_cross.stats.cutting_distance_mm,
        tp_par_single.stats.cutting_distance_mm
    );

    // 2. Shallow slope filter (`0°..40°`) skips steep dome equator walls (`r ∈ [21.5..24.5 mm]`)
    let mut op_par_shallow = op_par;
    op_par_shallow.id = "op_par3d_shallow".to_string();
    if let StrategyParams::Parallel3D(p) = op_par_shallow.strategy_mut() {
        p.min_slope_deg = 0.0;
        p.max_slope_deg = 40.0;
    }
    let tp_par_shallow = gen_op_simple(&dome_doc, &resolved_dome, &op_par_shallow, &ball_6mm, true);
    let finish_dist = |tp: &chip_cam::GeneratedToolpath| -> f64 {
        tp.segments_wcs
            .iter()
            .filter(|s| {
                matches!(
                    s.motion,
                    SegmentMotion3D::Linear {
                        role: MotionRole::FinishCut,
                        ..
                    }
                )
            })
            .map(chip_cam::ToolpathSegment3D::length_mm)
            .sum()
    };
    let shallow_fin = finish_dist(&tp_par_shallow);
    let full_fin = finish_dist(&tp_par_single);
    assert!(
        shallow_fin < 0.80 * full_fin,
        "Shallow slope filter 0..40° should skip steep dome walls (finish_dist {shallow_fin:.1} vs {full_fin:.1})"
    );
    for seg in &tp_par_shallow.segments_wcs {
        if matches!(
            seg.motion,
            SegmentMotion3D::Linear {
                role: MotionRole::FinishCut,
                ..
            }
        ) {
            let mid = seg.start_wcs.lerp(seg.end_wcs, 0.5);
            let r = mid.x.hypot(mid.y);
            assert!(
                !(21.5..=24.5).contains(&r),
                "Shallow 0..40° Parallel3D cut steep dome wall at r={r:.2}, z={:.2}",
                mid.z
            );
        }
    }
}

#[test]
fn scallop3d_packs_tighter_rings_on_steep_dome_walls_than_shallow_crest() {
    use chip_cam::{MachiningBoundaryMode, ToolContainmentMode};

    let mut ball_6mm = default_starter_tool_library()
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::BallEndmill { .. }))
        .unwrap()
        .clone();
    ball_6mm.stickout_length_mm = 32.0;
    let (dome_doc, resolved_dome) = sculpted_dome_setup();

    let mut op_scallop = Operation::new("op_scallop3d", "3D Scallop", OperationKind::Scallop3D);
    op_scallop.tool_id = Some(ball_6mm.id.clone());
    op_scallop.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -25.0);
    if let StrategyParams::Scallop3D(p) = op_scallop.strategy_mut() {
        p.boundary.boundary_mode = MachiningBoundaryMode::ModelSilhouette;
        p.boundary.tool_containment = ToolContainmentMode::ToolInsideBoundary;
        p.cusp_height = ParamLength::from_mm(0.08);
        p.max_stepover = ParamLength::from_mm(2.0);
        p.min_stepover = ParamLength::from_mm(0.2);
    }
    let tp_scallop = gen_op_simple(&dome_doc, &resolved_dome, &op_scallop, &ball_6mm, true);

    let mut steep_xs: Vec<f64> = Vec::new();
    let mut shallow_xs: Vec<f64> = Vec::new();
    for seg in &tp_scallop.segments_wcs {
        if matches!(
            seg.motion,
            SegmentMotion3D::Linear {
                role: MotionRole::FinishCut,
                ..
            }
        ) && (seg.start_wcs.y * seg.end_wcs.y <= 0.0)
            && seg.start_wcs.x > 0.0
            && seg.end_wcs.x > 0.0
        {
            let x_cross = 0.5 * (seg.start_wcs.x + seg.end_wcs.x);
            if (16.0..=26.0).contains(&x_cross) {
                steep_xs.push(x_cross);
            } else if (2.0..=12.0).contains(&x_cross) {
                shallow_xs.push(x_cross);
            }
        }
    }
    assert!(
        steep_xs.len() > shallow_xs.len(),
        "Scallop3D must pack tighter XY rings on steep dome wall (r=16..26: {} crossings) than shallow crest (r=2..12: {} crossings)",
        steep_xs.len(),
        shallow_xs.len()
    );
}

#[test]
fn pencil3d_traces_exact_bitangent_crease_and_multi_offset_passes() {
    use chip_cam::{MachiningBoundaryMode, ToolContainmentMode};
    use chip_tools::{
        CoolantMode, CuttingPreset, SpindleDirection, SurfaceSpeedPresetSpec, ToolId,
    };

    let ball_3mm = Tool {
        id: ToolId("t_3mm_ball_finish".to_string()),
        tool_number: 11,
        length_offset_number: 11,
        diameter_offset_number: 11,
        name: "3mm 2FL Carbide Ball Endmill".to_string(),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::AirBlast,
        stickout_length_mm: 32.0,
        geometry: CutterGeometry::BallEndmill {
            diameter_mm: 3.0,
            flute_length_mm: 16.0,
            overall_length_mm: 55.0,
            shank_diameter_mm: 3.0,
            flutes: 2,
        },
        presets: vec![CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "al6061_finish",
            name: "Aluminum 6061 - 3D Finish",
            material: "Aluminum 6061",
            diameter_mm: 3.0,
            flutes: 2,
            surface_speed_m_min: 220.0,
            chipload_mm_tooth: 0.020,
            default_stepdown_mm: 0.8,
            default_stepover_mm: 0.5,
            coolant_override: Some(CoolantMode::Mist),
        })],
    };
    let (dome_doc, resolved_dome) = sculpted_dome_setup();

    // Dome hemisphere R_d = 25 mm meets flat pedestal -> Ø3mm ball (R = 1.5 mm) exact bi-tangent
    // crease radius is `r = sqrt(25^2 + 2 * 25 * 1.5) = 26.46 mm`!
    let mut op_pencil = Operation::new("op_pencil3d", "3D Pencil Crease", OperationKind::Pencil3D);
    op_pencil.tool_id = Some(ball_3mm.id.clone());
    op_pencil.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -25.0);
    if let StrategyParams::Pencil3D(p) = op_pencil.strategy_mut() {
        p.boundary.boundary_mode = MachiningBoundaryMode::ModelSilhouette;
        p.boundary.tool_containment = ToolContainmentMode::ToolInsideBoundary;
        p.reference_tool_diameter = ParamLength::from_mm(6.0);
        p.valley_threshold = ParamLength::from_mm(0.15);
        p.num_offset_passes = 0;
    }
    let tp_pencil = gen_op_simple(&dome_doc, &resolved_dome, &op_pencil, &ball_3mm, false);

    let pencil_radii: Vec<f64> = tp_pencil
        .segments_wcs
        .iter()
        .filter(|s| {
            matches!(
                s.motion,
                SegmentMotion3D::Linear {
                    role: MotionRole::FinishCut,
                    ..
                }
            )
        })
        .map(|s| s.end_wcs.x.hypot(s.end_wcs.y))
        .collect();
    assert!(
        pencil_radii.len() >= 20,
        "Pencil3D should trace the full circular dome-pedestal crease, got {} segments",
        pencil_radii.len()
    );
    let mean_r = pencil_radii.iter().sum::<f64>() / pencil_radii.len() as f64;
    let exact_crease_r = (25.0_f64 * 25.0 + 2.0 * 25.0 * 1.5).sqrt(); // 26.4575 mm
    assert!(
        (mean_r - exact_crease_r).abs() < 0.6,
        "Pencil3D crease radius mean {mean_r:.3} mm should match exact bi-tangent radius {exact_crease_r:.3} mm"
    );

    // Multi-pass lateral offsets (`num_offset_passes = 2`) emits 5 passes (center + 2 each side)
    let mut op_pencil_multi = op_pencil;
    op_pencil_multi.id = "op_pencil3d_multi".to_string();
    if let StrategyParams::Pencil3D(p) = op_pencil_multi.strategy_mut() {
        p.num_offset_passes = 2;
        p.offset_stepover = ParamLength::from_mm(0.5);
    }
    let tp_pencil_multi = gen_op_simple(
        &dome_doc,
        &resolved_dome,
        &op_pencil_multi,
        &ball_3mm,
        false,
    );
    assert!(
        tp_pencil_multi.stats.cutting_distance_mm > 3.0 * tp_pencil.stats.cutting_distance_mm,
        "Pencil3D num_offset_passes=2 should emit 5 passes (center + 2 each side), got {:.1} vs {:.1}",
        tp_pencil_multi.stats.cutting_distance_mm,
        tp_pencil.stats.cutting_distance_mm
    );
}
