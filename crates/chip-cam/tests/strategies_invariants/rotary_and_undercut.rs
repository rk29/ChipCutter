use std::sync::atomic::AtomicBool;

use chip_cad::{CadKernel, MonstertruckKernel};
use chip_cam::{
    BoxAnchor27, GeometrySelectionItem, HeightReference, HeightSpec, MotionRole, Operation,
    OperationKind, PocketStrategyKind, SegmentMotion3D, Setup, StockConfig, StrategyParams,
    WcsOriginMode, WorkOffsetSlot, generate_operation_toolpath,
};
use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, DisplayUnit, ParamLength};
use chip_tools::{CutterGeometry, default_starter_tool_library};

use super::{FlatToolSpec, find_upward_plane_z, make_flat_endmill};

fn push_box_stl_tris(tris: &mut Vec<([f32; 3], [f32; 3], [f32; 3])>, min: [f32; 3], max: [f32; 3]) {
    let [x0, y0, z0] = min;
    let [x1, y1, z1] = max;
    let p000 = [x0, y0, z0];
    let p100 = [x1, y0, z0];
    let p110 = [x1, y1, z0];
    let p010 = [x0, y1, z0];
    let p001 = [x0, y0, z1];
    let p101 = [x1, y0, z1];
    let p111 = [x1, y1, z1];
    let p011 = [x0, y1, z1];
    let quads = [
        (p000, p010, p110, p100), // -Z
        (p001, p101, p111, p011), // +Z
        (p000, p100, p101, p001), // -Y
        (p010, p011, p111, p110), // +Y
        (p000, p001, p011, p010), // -X
        (p100, p110, p111, p101), // +X
    ];
    for (a, b, c, d) in quads {
        tris.push((a, b, c));
        tris.push((a, c, d));
    }
}

fn build_binary_stl(tris: &[([f32; 3], [f32; 3], [f32; 3])]) -> Vec<u8> {
    let mut out = Vec::with_capacity(84 + tris.len() * 50);
    out.extend_from_slice(&[0u8; 80]);
    out.extend_from_slice(&(tris.len() as u32).to_le_bytes());
    for &(a, b, c) in tris {
        out.extend_from_slice(&[0u8; 12]); // normal recomputed on load
        for v in [a, b, c] {
            for coord in v {
                out.extend_from_slice(&coord.to_le_bytes());
            }
        }
        out.extend_from_slice(&0u16.to_le_bytes());
    }
    out
}

fn push_cyl_stl_tris(
    tris: &mut Vec<([f32; 3], [f32; 3], [f32; 3])>,
    x0: f32,
    x1: f32,
    cy: f32,
    cz: f32,
    r: f32,
    segs: usize,
) {
    let mut ring0 = Vec::with_capacity(segs);
    let mut ring1 = Vec::with_capacity(segs);
    for i in 0..segs {
        let ang = (i as f32) * std::f32::consts::TAU / (segs as f32);
        let y = cy + r * ang.cos();
        let z = cz + r * ang.sin();
        ring0.push([x0, y, z]);
        ring1.push([x1, y, z]);
    }
    let c0 = [x0, cy, cz];
    let c1 = [x1, cy, cz];
    for i in 0..segs {
        let j = (i + 1) % segs;
        tris.push((ring0[i], ring1[i], ring1[j]));
        tris.push((ring0[i], ring1[j], ring0[j]));
        tris.push((c0, ring0[j], ring0[i]));
        tris.push((c1, ring1[i], ring1[j]));
    }
}

#[test]
fn rotary_4axis_and_2linear_clear_empty_center_without_leaving_stem() {
    use chip_cad::{MeshImportOptions, load_mesh_cad_document};
    use chip_cam::{
        OperationGenRequest, Rotary4AxisPattern, RotaryAxisKind, RotaryCutDirection,
        RotaryDriveMode, RotaryPatternMode, RotaryTiltMode, StockAxis,
        generate_operation_toolpath_with_rest,
    };
    use chip_sim::{
        MachineKinematicsConfig, SetupSimulationInput, SimComputeBackendChoice, SimEngineKind,
        SimOperationInput, SimResolution, SimVerificationConfig, run_setup_simulation,
    };

    // 1. Star-shaped watertight part: centered cylindrical base (`x ∈ [-10, 0], R = 9 mm`) plus
    // an eccentric lobe (`x ∈ [0, 10], center (0, 4.5), R = 4.5 mm`) tangent to the rotary axis,
    // leaving the entire `θ ∈ (90°, 270°)` half empty at the centerline (`r_target = -1`).
    let mut half_tris = Vec::new();
    push_cyl_stl_tris(&mut half_tris, -10.0, 0.0, 0.0, 0.0, 9.0, 72);
    push_cyl_stl_tris(&mut half_tris, 0.0, 10.0, 0.0, 4.5, 4.5, 72);
    let half_stl = build_binary_stl(&half_tris);
    let doc = load_mesh_cad_document("offset_cyl.stl", &half_stl, &MeshImportOptions::default())
        .expect("load synthetic eccentric-lobe mesh");

    let lib = default_starter_tool_library();
    let flat_3mm = lib
        .tools
        .iter()
        .find(|t| {
            matches!(
                t.geometry,
                CutterGeometry::FlatEndmill { diameter_mm, .. } if diameter_mm < 4.0
            )
        })
        .expect("small flat endmill in starter library")
        .clone();
    let mut ball_3mm = flat_3mm.clone();
    ball_3mm.id = chip_tools::ToolId("t_ball_3175".to_string());
    ball_3mm.name = "3.175mm Ball Endmill".to_string();
    ball_3mm.geometry = CutterGeometry::BallEndmill {
        diameter_mm: 3.175,
        flute_length_mm: 12.0,
        overall_length_mm: 38.0,
        shank_diameter_mm: 3.175,
        flutes: 2,
    };
    let cancel = AtomicBool::new(false);

    let mut setup_4ax = Setup::new("s_empty_4ax", "Empty Center 4-Axis", WorkOffsetSlot::G54);
    setup_4ax.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup_4ax.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(30.0),
        length: ParamLength::from_mm(26.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup_4ax.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    setup_4ax.rotary.axis = RotaryAxisKind::XAxis;
    setup_4ax.rotary.clearance_radial_offset = ParamLength::from_mm(10.0);
    let resolved_4ax = setup_4ax.resolve(&doc, DisplayUnit::Millimeter).unwrap();
    let rot_4ax = resolved_4ax.rotary.unwrap();

    // 1a. Simultaneous 4-Axis (`Rotary4AxisSim`) — Auto-Tilt Spiral (multi-depth)
    let mut op_autotilt = Operation::new(
        "op_empty_autotilt",
        "4-Axis Auto-Tilt Spiral",
        OperationKind::Rotary4AxisSim,
    );
    op_autotilt.tool_id = Some(flat_3mm.id.clone());
    op_autotilt.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op_autotilt.passes.multiple_depths = true;
    op_autotilt.passes.max_stepdown = ParamLength::from_mm(5.0);
    if let StrategyParams::Rotary4AxisSim(p) = op_autotilt.strategy_mut() {
        p.pattern = Rotary4AxisPattern::SimultaneousSpiral;
        p.tilt_mode = RotaryTiltMode::SurfaceNormalAutoTilt;
        p.max_tilt_deg = 16.0;
        p.tilt_smoothing_window = 3;
        p.stepover = ParamLength::from_mm(1.5);
        p.angular_sample_deg = 2.0;
    }

    let tp_autotilt = generate_operation_toolpath_with_rest(&OperationGenRequest {
        doc: &doc,
        sketches: &[],
        setup: &resolved_4ax,
        op: &op_autotilt,
        tool: &flat_3mm,
        clearing_tool: None,
        display_unit: DisplayUnit::Millimeter,
        is_first_tool_in_setup: true,
        upstream_rest: &[],
        carryover_stock: None,
        fixtures: &[],
        shared_avoid_regions: &[],
        cancel: &cancel,
    })
    .unwrap();

    let min_r_autotilt = tp_autotilt
        .segments_wcs
        .iter()
        .filter(|s| !matches!(s.motion, SegmentMotion3D::Rapid))
        .map(|s| (s.end_wcs.y - rot_4ax.center_wcs.y).hypot(s.end_wcs.z - rot_4ax.center_wcs.z))
        .fold(f64::INFINITY, f64::min);
    assert!(
        min_r_autotilt <= 1e-4,
        "Rotary4AxisSim Auto-Tilt must cut all the way to rotary centerline (r=0), got min_r={min_r_autotilt:.4} mm"
    );

    let sim_autotilt = run_setup_simulation(&SetupSimulationInput {
        doc: &doc,
        setup: &resolved_4ax,
        target_bodies: &[],
        fixtures: &[],
        operations: &[SimOperationInput::from_operation(
            &op_autotilt,
            &flat_3mm,
            &tp_autotilt,
        )],
        kinematics: MachineKinematicsConfig::default(),
        resolution: SimResolution::Standard,
        verify_config: SimVerificationConfig::default(),
        initial_stock: None,
        initial_raw_volume_mm3: None,
        carried_over_from_setup: None,
        cancel: None,
        ..SetupSimulationInput::new(&doc, &resolved_4ax, &[])
    })
    .unwrap();
    assert_eq!(
        sim_autotilt.critical_error_count(),
        0,
        "Rotary4AxisSim Auto-Tilt empty-center must verify crash-free & gouge-free, got: {:#?}",
        sim_autotilt.diagnostics
    );
    let cyl_auto = sim_autotilt.as_cylindrical().unwrap();
    let mut empty_max_r = 0.0_f32;
    let mut empty_count = 0usize;
    for iu in 0..cyl_auto.nu {
        let u = cyl_auto.u_min + (iu as f64 + 0.5) * cyl_auto.du;
        // Sample inside the half-shaft zone (in WCS the step from full block to half-shaft is at x = 3.0)
        if !(6.0..=11.5).contains(&u) {
            continue;
        }
        for it in 0..cyl_auto.ntheta {
            let theta_deg = (it as f64 * cyl_auto.dtheta).to_degrees();
            if !(135.0..=225.0).contains(&theta_deg) {
                continue;
            }
            let idx = iu * cyl_auto.ntheta + it;
            if cyl_auto.r_target[idx] < 0.0 {
                empty_count += 1;
                empty_max_r = empty_max_r.max(cyl_auto.r_stock[idx]);
            }
        }
    }
    assert!(empty_count > 50, "expected empty-center target cells");
    assert!(
        empty_max_r < 0.05,
        "Rotary4AxisSim Auto-Tilt must not leave a center stem, got max r_stock={empty_max_r:.4} mm"
    );

    // 1b. Simultaneous 4-Axis (`Rotary4AxisSim`) — Fixed Lateral Offset (`2.5 mm`) must taper to center
    let mut op_fixed = Operation::new(
        "op_empty_fixed",
        "4-Axis Fixed Offset Flowline",
        OperationKind::Rotary4AxisSim,
    );
    op_fixed.tool_id = Some(flat_3mm.id.clone());
    op_fixed.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op_fixed.passes.multiple_depths = false;
    if let StrategyParams::Rotary4AxisSim(p) = op_fixed.strategy_mut() {
        p.pattern = Rotary4AxisPattern::HelicalFlowline;
        p.cut_direction = RotaryCutDirection::ZigZag;
        p.tilt_mode = RotaryTiltMode::FixedLateralOffset;
        p.lateral_offset = ParamLength::from_mm(2.5);
        p.stepover = ParamLength::from_mm(2.5);
    }
    let tp_fixed = generate_operation_toolpath_with_rest(&OperationGenRequest {
        doc: &doc,
        sketches: &[],
        setup: &resolved_4ax,
        op: &op_fixed,
        tool: &flat_3mm,
        clearing_tool: None,
        display_unit: DisplayUnit::Millimeter,
        is_first_tool_in_setup: true,
        upstream_rest: &[],
        carryover_stock: None,
        fixtures: &[],
        shared_avoid_regions: &[],
        cancel: &cancel,
    })
    .unwrap();
    let min_r_fixed = tp_fixed
        .segments_wcs
        .iter()
        .filter(|s| !matches!(s.motion, SegmentMotion3D::Rapid))
        .map(|s| (s.end_wcs.y - rot_4ax.center_wcs.y).hypot(s.end_wcs.z - rot_4ax.center_wcs.z))
        .fold(f64::INFINITY, f64::min);
    assert!(
        min_r_fixed <= 1e-4,
        "Rotary4AxisSim FixedLateralOffset must taper to centerline where no center material exists, got min_r={min_r_fixed:.4} mm"
    );
    let sim_fixed = run_setup_simulation(&SetupSimulationInput {
        doc: &doc,
        setup: &resolved_4ax,
        target_bodies: &[],
        fixtures: &[],
        operations: &[SimOperationInput::from_operation(
            &op_fixed, &flat_3mm, &tp_fixed,
        )],
        kinematics: MachineKinematicsConfig::default(),
        resolution: SimResolution::Standard,
        verify_config: SimVerificationConfig::default(),
        initial_stock: None,
        initial_raw_volume_mm3: None,
        carried_over_from_setup: None,
        cancel: None,
        ..SetupSimulationInput::new(&doc, &resolved_4ax, &[])
    })
    .unwrap();
    assert_eq!(
        sim_fixed.critical_error_count(),
        0,
        "Rotary4AxisSim FixedLateralOffset empty-center must verify crash-free & gouge-free, got: {:#?}",
        sim_fixed.diagnostics
    );

    // 1c. Explicit positive Bottom Height (`WCS Origin + 3.0 mm`) must still preserve the requested core radius
    let mut op_core = op_autotilt.clone();
    op_core.id = "op_keep_core".to_string();
    op_core.heights.bottom = HeightSpec::new(HeightReference::WcsOrigin, 3.0);
    op_core.passes.multiple_depths = false;
    let tp_core = generate_operation_toolpath_with_rest(&OperationGenRequest {
        doc: &doc,
        sketches: &[],
        setup: &resolved_4ax,
        op: &op_core,
        tool: &flat_3mm,
        clearing_tool: None,
        display_unit: DisplayUnit::Millimeter,
        is_first_tool_in_setup: true,
        upstream_rest: &[],
        carryover_stock: None,
        fixtures: &[],
        shared_avoid_regions: &[],
        cancel: &cancel,
    })
    .unwrap();
    let min_z_core = tp_core
        .segments_wcs
        .iter()
        .filter(|s| !matches!(s.motion, SegmentMotion3D::Rapid))
        .map(|s| s.end_wcs.z - rot_4ax.center_wcs.z)
        .fold(f64::INFINITY, f64::min);
    assert!(
        min_z_core >= 3.0 - 1e-4,
        "Explicit positive Bottom Height (+3.0 mm) must be respected, got min_z_rel={min_z_core:.4} mm"
    );

    // 1d. 2-Linear + Rotary (`Rotary2Linear`) must also cut all the way to r = 0 without a stem
    let mut setup_2lin = setup_4ax.clone();
    setup_2lin.rotary.mode = RotaryDriveMode::TwoLinearPlusRotary;
    let resolved_2lin = setup_2lin.resolve(&doc, DisplayUnit::Millimeter).unwrap();
    let rot_2lin = resolved_2lin.rotary.unwrap();

    let mut op_2lin = Operation::new(
        "op_empty_2lin",
        "Rotary 2-Linear Spiral",
        OperationKind::Rotary2Linear,
    );
    op_2lin.tool_id = Some(flat_3mm.id.clone());
    op_2lin.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op_2lin.passes.multiple_depths = true;
    op_2lin.passes.max_stepdown = ParamLength::from_mm(5.0);
    if let StrategyParams::Rotary2Linear(p) = op_2lin.strategy_mut() {
        p.pattern = RotaryPatternMode::ContinuousSpiral;
        p.stepover = ParamLength::from_mm(1.5);
    }
    let tp_2lin = generate_operation_toolpath_with_rest(&OperationGenRequest {
        doc: &doc,
        sketches: &[],
        setup: &resolved_2lin,
        op: &op_2lin,
        tool: &flat_3mm,
        clearing_tool: None,
        display_unit: DisplayUnit::Millimeter,
        is_first_tool_in_setup: true,
        upstream_rest: &[],
        carryover_stock: None,
        fixtures: &[],
        shared_avoid_regions: &[],
        cancel: &cancel,
    })
    .unwrap();
    let min_r_2lin = tp_2lin
        .segments_wcs
        .iter()
        .filter(|s| !matches!(s.motion, SegmentMotion3D::Rapid))
        .map(|s| s.end_wcs.z - rot_2lin.center_wcs.z)
        .fold(f64::INFINITY, f64::min);
    assert!(
        min_r_2lin <= 1e-6,
        "Rotary2Linear must cut all the way to rotary centerline (r=0), got min_r={min_r_2lin:.4} mm"
    );
    let sim_2lin = run_setup_simulation(&SetupSimulationInput {
        doc: &doc,
        setup: &resolved_2lin,
        target_bodies: &[],
        fixtures: &[],
        operations: &[SimOperationInput::from_operation(
            &op_2lin, &flat_3mm, &tp_2lin,
        )],
        kinematics: MachineKinematicsConfig::default(),
        resolution: SimResolution::Standard,
        verify_config: SimVerificationConfig::default(),
        initial_stock: None,
        initial_raw_volume_mm3: None,
        carried_over_from_setup: None,
        cancel: None,
        ..SetupSimulationInput::new(&doc, &resolved_2lin, &[])
    })
    .unwrap();
    assert_eq!(
        sim_2lin.critical_error_count(),
        0,
        "Rotary2Linear empty-center must verify crash-free & gouge-free, got: {:#?}",
        sim_2lin.diagnostics
    );
    let cyl_2lin = sim_2lin.as_cylindrical().unwrap();
    let mut empty_max_r_2lin = 0.0_f32;
    for iu in 0..cyl_2lin.nu {
        let u = cyl_2lin.u_min + (iu as f64 + 0.5) * cyl_2lin.du;
        if !(6.0..=11.5).contains(&u) {
            continue;
        }
        for it in 0..cyl_2lin.ntheta {
            let theta_deg = (it as f64 * cyl_2lin.dtheta).to_degrees();
            if !(135.0..=225.0).contains(&theta_deg) {
                continue;
            }
            let idx = iu * cyl_2lin.ntheta + it;
            if cyl_2lin.r_target[idx] < 0.0 {
                empty_max_r_2lin = empty_max_r_2lin.max(cyl_2lin.r_stock[idx]);
            }
        }
    }
    assert!(
        empty_max_r_2lin < 0.05,
        "Rotary2Linear must not leave a center stem, got max r_stock={empty_max_r_2lin:.4} mm"
    );

    // 2. Two-prong ("bunny ears") hollow-center geometry with a ball endmill + Auto-Tilt smoothing:
    // base block + two symmetrically offset prongs (`|y| ∈ [6, 11]`) leaving a completely open
    // channel down the rotary centerline. Must cut out the center to r = 0 while preserving both
    // outer prongs without gouging on both CPU and GPU cylindrical backends.
    let mut prong_tris = Vec::new();
    push_box_stl_tris(&mut prong_tris, [-10.0, -9.0, -9.0], [0.0, 9.0, 9.0]);
    push_box_stl_tris(&mut prong_tris, [0.0, -11.0, -3.0], [10.0, -6.0, 3.0]);
    push_box_stl_tris(&mut prong_tris, [0.0, 6.0, -3.0], [10.0, 11.0, 3.0]);
    let prong_stl = build_binary_stl(&prong_tris);
    let prong_doc =
        load_mesh_cad_document("two_prongs.stl", &prong_stl, &MeshImportOptions::default())
            .expect("load two-prong mesh");

    let mut op_prongs = op_autotilt.clone();
    op_prongs.id = "op_prongs_ball".to_string();
    op_prongs.tool_id = Some(ball_3mm.id.clone());
    op_prongs.passes.multiple_depths = false;
    if let StrategyParams::Rotary4AxisSim(p) = op_prongs.strategy_mut() {
        p.stepover = ParamLength::from_mm(0.65);
        p.max_tilt_deg = 18.0;
        p.tilt_smoothing_window = 3;
        p.angular_sample_deg = 2.0;
    }

    let mut setup_prongs = setup_4ax.clone();
    let resolved_prongs = setup_prongs
        .resolve(&prong_doc, DisplayUnit::Millimeter)
        .unwrap();
    let rot_prongs = resolved_prongs.rotary.unwrap();
    let tp_prongs = generate_operation_toolpath_with_rest(&OperationGenRequest {
        doc: &prong_doc,
        sketches: &[],
        setup: &resolved_prongs,
        op: &op_prongs,
        tool: &ball_3mm,
        clearing_tool: None,
        display_unit: DisplayUnit::Millimeter,
        is_first_tool_in_setup: true,
        upstream_rest: &[],
        carryover_stock: None,
        fixtures: &[],
        shared_avoid_regions: &[],
        cancel: &cancel,
    })
    .unwrap();
    let min_r_prongs = tp_prongs
        .segments_wcs
        .iter()
        .filter(|s| !matches!(s.motion, SegmentMotion3D::Rapid))
        .map(|s| {
            (s.end_wcs.y - rot_prongs.center_wcs.y).hypot(s.end_wcs.z - rot_prongs.center_wcs.z)
        })
        .fold(f64::INFINITY, f64::min);
    assert!(
        min_r_prongs <= 1e-4,
        "Two-prong empty-center model must be cut to r = 0 without leaving a stem, got min_r={min_r_prongs:.4} mm"
    );

    let prong_sim_input = SetupSimulationInput {
        doc: &prong_doc,
        setup: &resolved_prongs,
        target_bodies: &[],
        fixtures: &[],
        operations: &[SimOperationInput::from_operation(
            &op_prongs, &ball_3mm, &tp_prongs,
        )],
        kinematics: MachineKinematicsConfig::default(),
        resolution: SimResolution::Standard,
        verify_config: SimVerificationConfig::default(),
        initial_stock: None,
        initial_raw_volume_mm3: None,
        carried_over_from_setup: None,
        cancel: None,
        ..SetupSimulationInput::new(&prong_doc, &resolved_prongs, &[])
    };

    for backend in [SimComputeBackendChoice::Cpu, SimComputeBackendChoice::Auto] {
        let sim_prongs = run_setup_simulation(&SetupSimulationInput {
            engine: SimEngineKind::Heightmap,
            backend_choice: backend,
            ..prong_sim_input
        })
        .unwrap();
        assert_eq!(
            sim_prongs.critical_error_count(),
            0,
            "Two-prong ({backend:?}) toolpath must verify crash-free & gouge-free, got: {:#?}",
            sim_prongs.diagnostics
        );
        let cyl_prongs = sim_prongs.as_cylindrical().unwrap();
        let mut prong_empty_max_r = 0.0_f32;
        let mut prong_outer_min_r = f32::INFINITY;
        for iu in 0..cyl_prongs.nu {
            let u = cyl_prongs.u_min + (iu as f64 + 0.5) * cyl_prongs.du;
            if !(6.0..=11.5).contains(&u) {
                continue;
            }
            for it in 0..cyl_prongs.ntheta {
                let theta_deg = (it as f64 * cyl_prongs.dtheta).to_degrees();
                let idx = iu * cyl_prongs.ntheta + it;
                let in_open_channel =
                    theta_deg <= 20.0 || theta_deg >= 340.0 || (160.0..=200.0).contains(&theta_deg);
                if in_open_channel && cyl_prongs.r_target[idx] < 0.0 {
                    prong_empty_max_r = prong_empty_max_r.max(cyl_prongs.r_stock[idx]);
                }
                let on_prong_crown =
                    (85.0..=95.0).contains(&theta_deg) || (265.0..=275.0).contains(&theta_deg);
                if on_prong_crown && cyl_prongs.r_target[idx] > 10.0 {
                    prong_outer_min_r = prong_outer_min_r.min(cyl_prongs.r_stock[idx]);
                }
            }
        }
        assert!(
            prong_empty_max_r < 0.05,
            "Two-prong ({backend:?}) empty center must not retain a stem, got max r_stock={prong_empty_max_r:.4} mm"
        );
        assert!(
            prong_outer_min_r > 10.5,
            "Two-prong ({backend:?}) outer prongs must remain intact (not erased by center pass), got min r_stock={prong_outer_min_r:.4} mm"
        );
    }
}

/// Emits a closed manifold AP214 STEP solid obtained by extruding a CCW `(y, z)` polygon along
/// `+X` over `[0.0, x_len]`, producing single `n`-edge planar end faces at `X = 0` and `X = x_len`.
fn build_u_channel_step_bytes() -> String {
    use std::fmt::Write as _;

    use chip_math::DVec3;

    let profile_yz = [
        (0.0, 0.0),
        (30.0, 0.0),
        (30.0, 20.0),
        (25.0, 20.0),
        (25.0, 8.0),
        (5.0, 8.0),
        (5.0, 20.0),
        (0.0, 20.0),
    ];
    let x_len = 20.0;
    let n = profile_yz.len();
    let mut s = String::new();
    let _ = writeln!(s, "ISO-10303-21;");
    let _ = writeln!(s, "HEADER;");
    let _ = writeln!(
        s,
        "FILE_DESCRIPTION(('ChipCutter U-channel integration test'),'2;1');"
    );
    let _ = writeln!(
        s,
        "FILE_NAME('u_channel.step','2026-12-09T00:00:00',(''),(''),'ChipCutter','ChipCutter','');"
    );
    let _ = writeln!(
        s,
        "FILE_SCHEMA(('AUTOMOTIVE_DESIGN {{ 1 0 10303 214 1 1 1 1 }}'));"
    );
    let _ = writeln!(s, "ENDSEC;");
    let _ = writeln!(s, "DATA;");

    let mut next_id = 1usize;
    let mut emit = |line: &str| -> usize {
        let id = next_id;
        next_id += 1;
        let _ = writeln!(s, "#{id}={line};");
        id
    };

    let app_ctx = emit("APPLICATION_CONTEXT('automotive design')");
    let _ = emit(&format!(
        "APPLICATION_PROTOCOL_DEFINITION('international standard','automotive_design',2000,#{app_ctx})"
    ));
    let prod_ctx = emit(&format!("PRODUCT_CONTEXT('',#{app_ctx},'mechanical')"));
    let def_ctx = emit(&format!(
        "PRODUCT_DEFINITION_CONTEXT('part definition',#{app_ctx},'design')"
    ));
    let len_u = emit("(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.))");
    let ang_u = emit("(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.))");
    let sol_u = emit("(NAMED_UNIT(*)SI_UNIT($,.STERADIAN.)SOLID_ANGLE_UNIT())");
    let unc = emit(&format!(
        "UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-5),#{len_u},'distance_accuracy_value','')"
    ));
    let rep_ctx = emit(&format!(
        "(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#{unc}))GLOBAL_UNIT_ASSIGNED_CONTEXT((#{len_u},#{ang_u},#{sol_u}))REPRESENTATION_CONTEXT('Context','3D'))"
    ));
    let origin = emit("CARTESIAN_POINT('',(0.0,0.0,0.0))");
    let dir_x = emit("DIRECTION('',(1.0,0.0,0.0))");
    let dir_z = emit("DIRECTION('',(0.0,0.0,1.0))");
    let world_ax = emit(&format!(
        "AXIS2_PLACEMENT_3D('',#{origin},#{dir_z},#{dir_x})"
    ));
    let prod = emit(&format!(
        "PRODUCT('u_channel','u_channel','',(#{prod_ctx}))"
    ));
    let pdf = emit(&format!("PRODUCT_DEFINITION_FORMATION('','',#{prod})"));
    let pd = emit(&format!(
        "PRODUCT_DEFINITION('design','',#{pdf},#{def_ctx})"
    ));
    let pds = emit(&format!("PRODUCT_DEFINITION_SHAPE('','',#{pd})"));

    let mut cp_front = Vec::with_capacity(n);
    let mut cp_back = Vec::with_capacity(n);
    let mut v_front = Vec::with_capacity(n);
    let mut v_back = Vec::with_capacity(n);
    for &(y, z) in &profile_yz {
        let pf = emit(&format!("CARTESIAN_POINT('',(0.0,{y:.6},{z:.6}))"));
        let pb = emit(&format!("CARTESIAN_POINT('',({x_len:.6},{y:.6},{z:.6}))"));
        cp_front.push(pf);
        cp_back.push(pb);
        v_front.push(emit(&format!("VERTEX_POINT('',#{pf})")));
        v_back.push(emit(&format!("VERTEX_POINT('',#{pb})")));
    }

    let mut make_line_edge = |v0: usize, v1: usize, p0_id: usize, d: DVec3| -> usize {
        let u = d.normalize();
        let dir = emit(&format!(
            "DIRECTION('',({:.12},{:.12},{:.12}))",
            u.x, u.y, u.z
        ));
        let vec_id = emit(&format!("VECTOR('',#{dir},1.0)"));
        let line_id = emit(&format!("LINE('',#{p0_id},#{vec_id})"));
        emit(&format!("EDGE_CURVE('',#{v0},#{v1},#{line_id},.T.)"))
    };

    let mut e_front = Vec::with_capacity(n);
    let mut e_back = Vec::with_capacity(n);
    let mut e_long = Vec::with_capacity(n);
    for i in 0..n {
        let j = (i + 1) % n;
        let (yi, zi) = profile_yz[i];
        let (yj, zj) = profile_yz[j];
        let d_prof = DVec3::new(0.0, yj - yi, zj - zi);
        e_front.push(make_line_edge(v_front[i], v_front[j], cp_front[i], d_prof));
        e_back.push(make_line_edge(v_back[i], v_back[j], cp_back[i], d_prof));
        e_long.push(make_line_edge(
            v_front[i],
            v_back[i],
            cp_front[i],
            DVec3::new(x_len, 0.0, 0.0),
        ));
    }

    let mut make_face = |origin_p: DVec3,
                         normal: DVec3,
                         ref_dir: DVec3,
                         oriented_edges: &[(usize, bool)]|
     -> usize {
        let n_u = normal.normalize();
        let r_u = ref_dir.normalize();
        let p_id = emit(&format!(
            "CARTESIAN_POINT('',({:.6},{:.6},{:.6}))",
            origin_p.x, origin_p.y, origin_p.z
        ));
        let n_id = emit(&format!(
            "DIRECTION('',({:.12},{:.12},{:.12}))",
            n_u.x, n_u.y, n_u.z
        ));
        let r_id = emit(&format!(
            "DIRECTION('',({:.12},{:.12},{:.12}))",
            r_u.x, r_u.y, r_u.z
        ));
        let ax = emit(&format!("AXIS2_PLACEMENT_3D('',#{p_id},#{n_id},#{r_id})"));
        let pl = emit(&format!("PLANE('',#{ax})"));
        let mut oe_ids = Vec::with_capacity(oriented_edges.len());
        for &(eid, fwd) in oriented_edges {
            let flag = if fwd { ".T." } else { ".F." };
            oe_ids.push(format!(
                "#{}",
                emit(&format!("ORIENTED_EDGE('',*,*,#{eid},{flag})"))
            ));
        }
        let eloop = emit(&format!("EDGE_LOOP('',({}))", oe_ids.join(",")));
        let fbound = emit(&format!("FACE_OUTER_BOUND('',#{eloop},.T.)"));
        emit(&format!("ADVANCED_FACE('',(#{fbound}),#{pl},.T.)"))
    };

    let mut face_ids = Vec::with_capacity(n + 2);
    let front_oe: Vec<(usize, bool)> = (0..n).rev().map(|i| (e_front[i], false)).collect();
    face_ids.push(make_face(
        DVec3::new(0.0, 0.0, 0.0),
        DVec3::NEG_X,
        DVec3::Y,
        &front_oe,
    ));
    let back_oe: Vec<(usize, bool)> = (0..n).map(|i| (e_back[i], true)).collect();
    face_ids.push(make_face(
        DVec3::new(x_len, 0.0, 0.0),
        DVec3::X,
        DVec3::Y,
        &back_oe,
    ));
    for i in 0..n {
        let j = (i + 1) % n;
        let (yi, zi) = profile_yz[i];
        let (yj, zj) = profile_yz[j];
        let dy = yj - yi;
        let dz = zj - zi;
        let out_n = DVec3::new(0.0, dz, -dy).normalize();
        let oe = [
            (e_front[i], true),
            (e_long[j], true),
            (e_back[i], false),
            (e_long[i], false),
        ];
        face_ids.push(make_face(DVec3::new(0.0, yi, zi), out_n, DVec3::X, &oe));
    }

    let face_list: Vec<String> = face_ids.iter().map(|id| format!("#{id}")).collect();
    let shell = emit(&format!("CLOSED_SHELL('',({}))", face_list.join(",")));
    let solid = emit(&format!("MANIFOLD_SOLID_BREP('u_channel',#{shell})"));
    let rep = emit(&format!(
        "ADVANCED_BREP_SHAPE_REPRESENTATION('u_channel',(#{world_ax},#{solid}),#{rep_ctx})"
    ));
    let _ = emit(&format!("SHAPE_DEFINITION_REPRESENTATION(#{pds},#{rep})"));
    let _ = writeln!(s, "ENDSEC;");
    let _ = writeln!(s, "END-ISO-10303-21;");
    s
}

#[test]
fn u_channel_open_pocket_clears_past_stock_with_free_air_entry_across_all_strategies() {
    use chip_cam::AdaptiveClearingParams;
    use chip_sim::{
        MachineKinematicsConfig, SetupSimulationInput, SimComputeBackendChoice, SimEngineKind,
        SimOperationInput, SimResolution, SimVerificationConfig, run_setup_simulation,
    };

    let step = build_u_channel_step_bytes();
    let doc = MonstertruckKernel
        .load_step_bytes("u_channel.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .unwrap();

    // Match TestBlock2 setup: 2 mm side stock on all XY sides, 1 mm top stock, 0 mm bottom stock,
    // WCS origin at stock top front-left -> stock X=[0, 24], Y=[0, 34], Z=[-21, 0],
    // channel floor in WCS at X=[2, 22], Y=[7, 27], Z=-13.
    let mut setup = Setup::new("setup_u", "U-Channel Top Op", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_FRONT_LEFT,
    };
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(2.0),
        side_neg_x: ParamLength::from_mm(2.0),
        side_pos_y: ParamLength::from_mm(2.0),
        side_neg_y: ParamLength::from_mm(2.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(1.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        round_increment_mm: None,
        sheet_thickness_z: ParamLength::from_mm(0.0),
    };
    let resolved_setup = setup.resolve(&doc, DisplayUnit::Millimeter).unwrap();
    let stock_aabb = resolved_setup.stock.aabb_wcs();

    let tool = make_flat_endmill(FlatToolSpec {
        id: "t1_3175",
        tool_number: 1,
        diameter_mm: 3.175,
        flute_length_mm: 15.0,
        stickout_length_mm: 18.0,
        stepdown_mm: 3.0,
        stepover_mm: 1.5,
        surface_speed_m_min: 130.0,
        chipload_mm_tooth: 0.036,
    });
    let tool_r = 0.5 * tool.geometry.cutting_diameter_mm();

    let floor_id = find_upward_plane_z(&doc, 8.0, 100.0);
    let strategies = [
        ("ContourParallel", PocketStrategyKind::ContourParallel),
        (
            "ZigZag",
            PocketStrategyKind::ZigZag {
                pass_angle_deg: 0.0,
            },
        ),
        (
            "Adaptive",
            PocketStrategyKind::Adaptive(AdaptiveClearingParams {
                optimal_load: ParamLength::from_mm(0.8),
                ..AdaptiveClearingParams::default()
            }),
        ),
    ];

    for (label, strategy_kind) in strategies {
        let mut op = Operation::new(
            format!("op_u_{label}"),
            format!("U-Channel {label}"),
            OperationKind::Pocket2D,
        );
        op.tool_id = Some(tool.id.clone());
        op.selections = vec![GeometrySelectionItem::PlanarFace {
            binding: doc.bind_face(floor_id).unwrap(),
        }];
        op.passes.multiple_depths = true;
        op.passes.max_stepdown = ParamLength::from_mm(3.0);
        op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
        op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
        if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
            p.strategy = strategy_kind;
            p.stepover = ParamLength::from_mm(1.8);
            p.open_edge_overhang = ParamLength::from_mm(2.0);
            p.finish_wall_pass = true;
            p.finish_wall_stepover = ParamLength::from_mm(0.0);
        }

        let cancel = AtomicBool::new(false);
        let tp = generate_operation_toolpath(
            &doc,
            &resolved_setup,
            &op,
            &tool,
            DisplayUnit::Millimeter,
            true,
            &cancel,
        )
        .unwrap();

        // 1. Cutting moves must break completely past both open stock ends (`X < -tool_r` and `X > 24 + tool_r`)
        let mut min_cut_x = f64::INFINITY;
        let mut max_cut_x = f64::NEG_INFINITY;
        for seg in &tp.segments_wcs {
            if !matches!(seg.motion, SegmentMotion3D::Rapid) {
                min_cut_x = min_cut_x.min(seg.start_wcs.x).min(seg.end_wcs.x);
                max_cut_x = max_cut_x.max(seg.start_wcs.x).max(seg.end_wcs.x);
            }
        }
        assert!(
            min_cut_x <= stock_aabb.min.x - tool_r,
            "{label}: toolpath must clear -X open stock edge (min_cut_x={min_cut_x:.4} > {:.4})",
            stock_aabb.min.x - tool_r
        );
        assert!(
            max_cut_x >= stock_aabb.max.x + tool_r,
            "{label}: toolpath must clear +X open stock edge (max_cut_x={max_cut_x:.4} < {:.4})",
            stock_aabb.max.x + tool_r
        );

        // 2. First entry plunge must happen in free air outside raw stock
        let first_plunge = tp
            .segments_wcs
            .iter()
            .find(|s| {
                matches!(
                    s.motion,
                    SegmentMotion3D::Linear {
                        role: MotionRole::Plunge,
                        ..
                    }
                )
            })
            .expect("expected entry plunge");
        let px = first_plunge.end_wcs.x;
        let outside_stock_x =
            px <= stock_aabb.min.x - tool_r + 1e-3 || px >= stock_aabb.max.x + tool_r - 1e-3;
        assert!(
            outside_stock_x,
            "{label}: first plunge X={px:.4} must be in free air outside stock [{:.3}, {:.3}] ± tool_r={tool_r:.4}",
            stock_aabb.min.x, stock_aabb.max.x
        );

        // 3. Full heightmap simulation: zero crashes, zero target gouges, zero leftover rim walls
        let sim = run_setup_simulation(&SetupSimulationInput {
            doc: &doc,
            setup: &resolved_setup,
            target_bodies: &[],
            fixtures: &[],
            operations: &[SimOperationInput::from_operation(&op, &tool, &tp)],
            kinematics: MachineKinematicsConfig::default(),
            resolution: SimResolution::Standard,
            verify_config: SimVerificationConfig::default(),
            engine: SimEngineKind::Heightmap,
            backend_choice: SimComputeBackendChoice::Cpu,
            initial_stock: None,
            initial_raw_volume_mm3: None,
            carried_over_from_setup: None,
            cancel: None,
            ..SetupSimulationInput::new(&doc, &resolved_setup, &[])
        })
        .unwrap();
        assert_eq!(
            sim.critical_error_count(),
            0,
            "{label}: simulation reported critical errors: {:#?}",
            sim.diagnostics
        );
        let err = sim.error_report.as_ref().unwrap();
        assert!(
            err.max_gouge_mm <= 0.02,
            "{label}: unexpected target gouge max_gouge_mm={:.4}",
            err.max_gouge_mm
        );
        // Unfaced top rails are 1.0 mm below stock top; any leftover rim wall at the open ends
        // would leave up to 13.0 mm excess!
        assert!(
            err.max_excess_mm <= 1.05,
            "{label}: leftover rim wall or uncleared stock detected (max_excess_mm={:.4} > 1.05)",
            err.max_excess_mm
        );

        // Explicitly inspect the heightmap across the full X span of the open channel (including both
        // 2 mm raw stock rim zones at X=[0.2..2.0] and X=[22.0..23.8]) to prove zero rim walls remain!
        let hm = sim.as_heightfield().unwrap();
        let mut max_channel_z = f64::NEG_INFINITY;
        for iy in 0..hm.ny {
            let y = hm.origin_wcs.y + (iy as f64 + 0.5) * hm.dy_mm;
            if !(8.0..=26.0).contains(&y) {
                continue;
            }
            for ix in 0..hm.nx {
                let x = hm.origin_wcs.x + (ix as f64 + 0.5) * hm.dx_mm;
                if !(0.2..=23.8).contains(&x) {
                    continue;
                }
                let z_wcs = hm.origin_wcs.z + f64::from(hm.z_stock[iy * hm.nx + ix]);
                max_channel_z = max_channel_z.max(z_wcs);
            }
        }
        assert!(
            max_channel_z <= -12.95,
            "{label}: open U-channel rim/floor was not cleared to Z=-13.0 (max_channel_z={max_channel_z:.4})"
        );
    }
}
