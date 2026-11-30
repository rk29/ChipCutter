#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::atomic::AtomicBool;

use chip_cad::{MeshImportOptions, load_mesh_cad_document};
use chip_cam::{
    AdaptiveClearingParams, BoxAnchor27, Contour2DParams, FacingParams, FixedBoxXyAlign,
    FixedBoxZAlign, GeometrySelectionItem, HeightReference, HeightSpec, MachiningBoundaryMode,
    MotionRole, Operation, OperationGenRequest, OperationKind, Pocket2DParams, PocketBoundaryMode,
    PocketStrategyKind, SegmentMotion3D, Setup, StockConfig, StrategyParams, ToolContainmentMode,
    ToolpathSegment3D, WcsOriginMode, WorkOffsetSlot, generate_operation_toolpath_with_rest,
};
use chip_math::{DVec3, DisplayUnit, ParamLength};
use chip_sim::{
    MachineKinematicsConfig, SetupSimulationInput, SimComputeBackendChoice, SimEngineKind,
    SimOperationInput, SimResolution, SimVerificationConfig, run_setup_simulation,
};
use chip_sketch::{SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::{CutterGeometry, Tool, ToolId, default_starter_tool_library};

fn seg_role(seg: &ToolpathSegment3D) -> Option<MotionRole> {
    match seg.motion {
        SegmentMotion3D::Rapid => None,
        SegmentMotion3D::Linear { role, .. } | SegmentMotion3D::Arc { role, .. } => Some(role),
    }
}

fn encode_test_stl(tris: &[[DVec3; 3]]) -> Vec<u8> {
    let mut out = Vec::with_capacity(84 + tris.len() * 50);
    out.extend_from_slice(&[0u8; 80]);
    out.extend_from_slice(&(tris.len() as u32).to_le_bytes());
    for &[a, b, c] in tris {
        let n = (b - a).cross(c - a).normalize_or_zero();
        for v in [n, a, b, c] {
            out.extend_from_slice(&(v.x as f32).to_le_bytes());
            out.extend_from_slice(&(v.y as f32).to_le_bytes());
            out.extend_from_slice(&(v.z as f32).to_le_bytes());
        }
        out.extend_from_slice(&0u16.to_le_bytes());
    }
    out
}

fn push_box_tris(tris: &mut Vec<[DVec3; 3]>, x0: f64, y0: f64, z0: f64, x1: f64, y1: f64, z1: f64) {
    let v = [
        DVec3::new(x0, y0, z0),
        DVec3::new(x1, y0, z0),
        DVec3::new(x1, y1, z0),
        DVec3::new(x0, y1, z0),
        DVec3::new(x0, y0, z1),
        DVec3::new(x1, y0, z1),
        DVec3::new(x1, y1, z1),
        DVec3::new(x0, y1, z1),
    ];
    let quads = [
        [0, 3, 2, 1], // -Z
        [4, 5, 6, 7], // +Z
        [0, 1, 5, 4], // -Y
        [2, 3, 7, 6], // +Y
        [0, 4, 7, 3], // -X
        [1, 2, 6, 5], // +X
    ];
    for [a, b, c, d] in quads {
        tris.push([v[a], v[b], v[c]]);
        tris.push([v[a], v[c], v[d]]);
    }
}

fn push_cylinder_tris(
    tris: &mut Vec<[DVec3; 3]>,
    cx: f64,
    cy: f64,
    radius: f64,
    z0: f64,
    z1: f64,
    segments: usize,
) {
    let bot_c = DVec3::new(cx, cy, z0);
    let top_c = DVec3::new(cx, cy, z1);
    for i in 0..segments {
        let a0 = std::f64::consts::TAU * (i as f64) / (segments as f64);
        let a1 = std::f64::consts::TAU * ((i + 1) as f64) / (segments as f64);
        let b0 = DVec3::new(cx + radius * a0.cos(), cy + radius * a0.sin(), z0);
        let b1 = DVec3::new(cx + radius * a1.cos(), cy + radius * a1.sin(), z0);
        let t0 = DVec3::new(b0.x, b0.y, z1);
        let t1 = DVec3::new(b1.x, b1.y, z1);
        tris.push([bot_c, b1, b0]);
        tris.push([top_c, t0, t1]);
        tris.push([b0, b1, t1]);
        tris.push([b0, t1, t0]);
    }
}

fn flat_endmill(diameter_mm: f64) -> Tool {
    let lib = default_starter_tool_library();
    let mut tool = lib
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::FlatEndmill { .. }))
        .unwrap()
        .clone();
    tool.id = ToolId(format!("flat_{diameter_mm:.1}mm"));
    tool.name = format!("Ø{diameter_mm:.1}mm Flat Endmill");
    tool.geometry = CutterGeometry::FlatEndmill {
        diameter_mm,
        flute_length_mm: 24.0,
        overall_length_mm: 60.0,
        shank_diameter_mm: diameter_mm,
        flutes: 3,
    };
    tool.stickout_length_mm = 30.0;
    tool
}

fn run_puck_facing(
    mode: MachiningBoundaryMode,
    containment: ToolContainmentMode,
    offset_mm: f64,
) -> chip_cam::GeneratedToolpath {
    // Circular puck `R = 25 mm`, `Z = 0..10` inside `60 x 60 x 12` stock box (`[-30..30]^2`)
    let mut tris = Vec::new();
    push_cylinder_tris(&mut tris, 0.0, 0.0, 25.0, 0.0, 10.0, 72);
    let stl = encode_test_stl(&tris);
    let doc = load_mesh_cad_document("puck.stl", &stl, &MeshImportOptions::default()).unwrap();

    let mut setup = Setup::new("s_puck", "Puck Setup", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(60.0),
        depth_y: ParamLength::from_mm(60.0),
        height_z: ParamLength::from_mm(12.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromBottom {
            bottom_allowance: ParamLength::from_mm(0.0),
        },
    };
    let resolved = setup.resolve(&doc, DisplayUnit::Millimeter).unwrap();
    let tool = flat_endmill(8.0); // R = 4.0 mm
    let cancel = AtomicBool::new(false);

    let mut op = Operation::new("op_face", "Face Puck", OperationKind::Facing);
    op.tool_id = Some(tool.id.clone());
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op.passes.multiple_depths = false;
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Facing(p) = op.strategy_mut() {
        p.boundary.boundary_mode = mode;
        p.boundary.tool_containment = containment;
        p.boundary.boundary_offset = ParamLength::from_mm(offset_mm);
        p.stepover = ParamLength::from_mm(4.0);
        p.pass_extension = ParamLength::from_mm(2.0);
    }
    generate_operation_toolpath_with_rest(&OperationGenRequest {
        doc: &doc,
        sketches: &[],
        setup: &resolved,
        op: &op,
        tool: &tool,
        clearing_tool: None,
        display_unit: DisplayUnit::Millimeter,
        is_first_tool_in_setup: true,
        upstream_rest: &[],
        carryover_stock: None,
        fixtures: &[],
        shared_avoid_regions: &[],
        cancel: &cancel,
    })
    .unwrap()
}

#[test]
fn facing_model_silhouette_eliminates_square_stock_corners_on_circular_puck() {
    let tp_sil = run_puck_facing(
        MachiningBoundaryMode::ModelSilhouette,
        ToolContainmentMode::ToolCenterOnBoundary,
        0.0,
    );
    let max_r_sil = tp_sil
        .segments_wcs
        .iter()
        .filter(|s| seg_role(s) == Some(MotionRole::Cut))
        .flat_map(|s| [s.start_wcs, s.end_wcs])
        .map(|pt| pt.x.hypot(pt.y))
        .fold(0.0_f64, f64::max);
    assert!(
        max_r_sil > 20.0 && max_r_sil <= 25.35,
        "ModelSilhouette ToolCenterOnBoundary max radius expected in (20, 25.35], got {max_r_sil:.3}"
    );
}

#[test]
fn facing_stock_box_negative_boundary_offset_insets_tool_centers() {
    // Stock is `[-30..30]^2`, offset -2 -> `[-28..28]^2`, inside by R=4 -> tool center stays inside `[-24..24]^2`!
    let tp_inside = run_puck_facing(
        MachiningBoundaryMode::StockBox,
        ToolContainmentMode::ToolInsideBoundary,
        -2.0,
    );
    let (max_abs_x, max_abs_y) = tp_inside
        .segments_wcs
        .iter()
        .filter(|s| seg_role(s) == Some(MotionRole::Cut))
        .flat_map(|s| [s.start_wcs, s.end_wcs])
        .fold((0.0_f64, 0.0_f64), |(mx, my), pt| {
            (mx.max(pt.x.abs()), my.max(pt.y.abs()))
        });
    assert!(
        max_abs_x <= 24.05 && max_abs_y <= 24.05 && max_abs_x > 23.0,
        "StockBox ToolInsideBoundary (-2mm) expected tool centers within [-24..24], got max=({max_abs_x:.3}, {max_abs_y:.3})"
    );
}

#[test]
fn facing_empty_selected_regions_emits_fallback_warning() {
    let tp_warn = run_puck_facing(
        MachiningBoundaryMode::SelectedRegions,
        ToolContainmentMode::ToolOutsideBoundary,
        0.0,
    );
    assert!(
        tp_warn
            .warnings
            .iter()
            .any(|w| w.contains("Selected 2D Contours")),
        "Empty SelectedRegions on Facing must emit fallback warning, got: {:?}",
        tp_warn.warnings
    );
}

#[test]
fn adaptive2d_clears_outside_selected_boss_to_stock_gouge_free() {
    // Circular boss `R = 12 mm` centered at `(30, 30)` rising from `Z = 7.5` to `Z = 16`
    // on a `60 x 60 x 7.5` baseplate inside `[0..60] x [0..60] x [0..16]` stock.
    let deck_z = 7.5_f64;
    let mut tris = Vec::new();
    push_box_tris(&mut tris, 0.0, 0.0, 0.0, 60.0, 60.0, deck_z);
    push_cylinder_tris(&mut tris, 30.0, 30.0, 12.0, deck_z, 16.0, 72);
    let stl = encode_test_stl(&tris);
    let doc = load_mesh_cad_document("boss_part.stl", &stl, &MeshImportOptions::default()).unwrap();

    let mut setup = Setup::new("s_boss", "Boss Clear Setup", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::BOTTOM_FRONT_LEFT,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(60.0),
        depth_y: ParamLength::from_mm(60.0),
        height_z: ParamLength::from_mm(16.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromBottom {
            bottom_allowance: ParamLength::from_mm(0.0),
        },
    };
    let resolved = setup.resolve(&doc, DisplayUnit::Millimeter).unwrap();

    // Sketch containing ONLY the circular boss outline (no manual stock rectangle!)
    let mut sk = SketchLayer::new("sk_boss", "Boss Outline", &setup.id);
    sk.entities.push(SketchEntityEntry {
        id: "e_boss_circle".to_string(),
        name: "Boss Circle".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_circle(
            ParamLength::from_mm(30.0),
            ParamLength::from_mm(30.0),
            ParamLength::from_mm(24.0),
        ),
    });
    sk.rebuild_regions(None);
    let boss_reg = sk.regions.first().unwrap().clone();

    let tool = flat_endmill(6.0);
    let cancel = AtomicBool::new(false);

    let mut op = Operation::new(
        "op_boss_Adaptive2D",
        "Clear Outside Boss (Adaptive2D)",
        OperationKind::Pocket2D,
    );
    op.tool_id = Some(tool.id.clone());
    op.selections.push(GeometrySelectionItem::SketchRegion {
        sketch_id: sk.id.clone(),
        region_id: boss_reg.id.clone(),
    });
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, deck_z);
    op.passes.multiple_depths = true;
    op.passes.max_stepdown = ParamLength::from_mm(4.25);
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
        p.boundary_mode = PocketBoundaryMode::ClearOutsideSelectedToStock;
        p.strategy = PocketStrategyKind::Adaptive(AdaptiveClearingParams {
            optimal_load: ParamLength::from_mm(1.5),
            ..AdaptiveClearingParams::default()
        });
        p.stepover = ParamLength::from_mm(2.4);
        p.finish_wall_pass = true;
    }

    let tp = generate_operation_toolpath_with_rest(&OperationGenRequest {
        doc: &doc,
        sketches: std::slice::from_ref(&sk),
        setup: &resolved,
        op: &op,
        tool: &tool,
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

    // First plunge must occur strictly in open air outside `[0..60] x [0..60]`!
    let first_plunge = tp
        .segments_wcs
        .iter()
        .find(|s| seg_role(s) == Some(MotionRole::Plunge))
        .expect("must emit a plunge into open air outside stock");
    let px = first_plunge.end_wcs.x;
    let py = first_plunge.end_wcs.y;
    assert!(
        px < -2.9 || px > 62.9 || py < -2.9 || py > 62.9,
        "Adaptive2D: first plunge ({px:.2}, {py:.2}) must occur strictly in open air outside stock [0..60]^2 + R=3"
    );

    // Verify in `chip-sim` Heightmap AND TriDexel: zero crashes, zero boss gouges, deck cleared!
    let sim_ops = vec![SimOperationInput::from_operation(&op, &tool, &tp)];
    for engine in [SimEngineKind::Heightmap, SimEngineKind::TriDexel] {
        let sim = run_setup_simulation(&SetupSimulationInput {
            doc: &doc,
            setup: &resolved,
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
            engine,
            backend_choice: SimComputeBackendChoice::Cpu,
            ..SetupSimulationInput::new(&doc, &resolved, &[])
        })
        .unwrap();

        assert_eq!(
            sim.critical_error_count(),
            0,
            "Adaptive2D ({engine:?}): expected zero crashes/gouges, got: {:#?}",
            sim.diagnostics
        );

        let z_boss = sim.final_stock.sample_stock_z(30.0, 30.0).unwrap();
        assert!(
            z_boss >= 15.9,
            "Adaptive2D ({engine:?}): boss top must remain intact at Z=16, got {z_boss:.3}"
        );
        for (x, y) in [(5.0, 5.0), (55.0, 5.0), (55.0, 55.0), (5.0, 55.0)] {
            let z_corner = sim.final_stock.sample_stock_z(x, y).unwrap();
            assert!(
                (z_corner - deck_z).abs() <= 0.15,
                "Adaptive2D ({engine:?}): exterior corner ({x}, {y}) expected cleared to Z={deck_z}, got {z_corner:.3}"
            );
        }
    }
}

#[test]
fn m82_params_default_invariants() {
    let face = FacingParams::default();
    assert_eq!(face.boundary.boundary_mode, MachiningBoundaryMode::StockBox);
    assert_eq!(
        face.boundary.tool_containment,
        ToolContainmentMode::ToolOutsideBoundary
    );
    assert!((face.boundary.boundary_offset.value_mm - 0.0).abs() < 1e-9);

    let pkt = Pocket2DParams::default();
    assert_eq!(pkt.boundary_mode, PocketBoundaryMode::SelectedPockets);
    assert!(!pkt.treat_outer_boundary_as_open);

    let cnt = Contour2DParams::default();
    assert!(!cnt.clip_to_stock_bounds);
    assert!((cnt.open_chain_extension.value_mm - 0.0).abs() < 1e-9);
}
