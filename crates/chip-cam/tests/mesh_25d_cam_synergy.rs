#![deny(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! End-to-end 2.5D CAM & vertical-face open-pocket synergy tests directly on imported STL
//! triangle meshes (`p52-m4` verifying `p52-m2` x `p52-m3` against `chip-sim`).

use std::{
    f64::consts::{PI, TAU},
    sync::atomic::AtomicBool,
};

use chip_cad::{
    CadDocument, MeshImportOptions, SurfaceKind, encode_binary_stl, load_mesh_cad_document,
};
use chip_cam::{
    AdaptiveClearingParams, AxisAnchor, BoxAnchor27, DrillCycleKind, ExtractedFeature25D,
    FixedBoxXyAlign, FixedBoxZAlign, GeometrySelectionItem, HeightReference, HeightSpec,
    MotionRole, Operation, OperationGenRequest, OperationKind, PocketBoundaryMode, PocketPassOrder,
    PocketStrategyKind, ResolvedSetup, SegmentMotion3D, Setup, StockConfig, StrategyParams,
    ToolpathSegment3D, WcsOriginMode, WorkOffsetSlot, extract_selection_features,
    generate_operation_toolpath_with_rest,
};
use chip_math::{Aabb3, DVec3, DisplayUnit, ParamLength, RigidFrame3};
use chip_sim::{
    MachineKinematicsConfig, SetupSimulationInput, SimComputeBackendChoice, SimEngineKind,
    SimOperationInput, SimResolution, SimVerificationConfig, run_setup_simulation,
};
use chip_tools::{
    CoolantMode, CutterGeometry, CuttingPreset, SpindleDirection, SurfaceSpeedPresetSpec, Tool,
    ToolId,
};

fn push_quad(tris: &mut Vec<[DVec3; 3]>, a: DVec3, b: DVec3, c: DVec3, d: DVec3) {
    tris.push([a, b, c]);
    tris.push([a, c, d]);
}

#[allow(clippy::too_many_arguments)]
fn push_rect_with_circle_ring(
    tris: &mut Vec<[DVec3; 3]>,
    x0: f64,
    x1: f64,
    y0: f64,
    y1: f64,
    z: f64,
    cx: f64,
    cy: f64,
    r: f64,
    n_seg: usize,
    up: bool,
) {
    let q = n_seg / 4;
    let ring: Vec<DVec3> = (0..n_seg)
        .map(|i| {
            let theta = (i as f64) * TAU / (n_seg as f64);
            DVec3::new(cx + r * theta.cos(), cy + r * theta.sin(), z)
        })
        .collect();
    let corners = [
        DVec3::new(x1, y1, z),
        DVec3::new(x0, y1, z),
        DVec3::new(x0, y0, z),
        DVec3::new(x1, y0, z),
    ];
    let mut emit = |a: DVec3, b: DVec3, c: DVec3| {
        if up {
            tris.push([a, b, c]);
        } else {
            tris.push([a, c, b]);
        }
    };
    for qi in 0..4 {
        let corner = corners[qi];
        let next_corner = corners[(qi + 1) % 4];
        let start_i = qi * q;
        for step in 0..q {
            emit(
                corner,
                ring[(start_i + step + 1) % n_seg],
                ring[start_i + step],
            );
        }
        emit(corner, next_corner, ring[(start_i + q) % n_seg]);
    }
}

#[allow(clippy::too_many_arguments)]
fn push_cylinder_wall(
    tris: &mut Vec<[DVec3; 3]>,
    cx: f64,
    cy: f64,
    r: f64,
    z_bot: f64,
    z_top: f64,
    n_seg: usize,
    is_internal: bool,
) {
    for i in 0..n_seg {
        let t0 = (i as f64) * TAU / (n_seg as f64);
        let t1 = ((i + 1) % n_seg) as f64 * TAU / (n_seg as f64);
        let b0 = DVec3::new(cx + r * t0.cos(), cy + r * t0.sin(), z_bot);
        let b1 = DVec3::new(cx + r * t1.cos(), cy + r * t1.sin(), z_bot);
        let u0 = DVec3::new(cx + r * t0.cos(), cy + r * t0.sin(), z_top);
        let u1 = DVec3::new(cx + r * t1.cos(), cy + r * t1.sin(), z_top);
        if is_internal {
            push_quad(tris, b0, u0, u1, b1);
        } else {
            push_quad(tris, b0, b1, u1, u0);
        }
    }
}

fn push_circle_cap(
    tris: &mut Vec<[DVec3; 3]>,
    cx: f64,
    cy: f64,
    r: f64,
    z: f64,
    n_seg: usize,
    up: bool,
) {
    let center = DVec3::new(cx, cy, z);
    for i in 0..n_seg {
        let t0 = (i as f64) * TAU / (n_seg as f64);
        let t1 = ((i + 1) % n_seg) as f64 * TAU / (n_seg as f64);
        let p0 = DVec3::new(cx + r * t0.cos(), cy + r * t0.sin(), z);
        let p1 = DVec3::new(cx + r * t1.cos(), cy + r * t1.sin(), z);
        if up {
            tris.push([center, p0, p1]);
        } else {
            tris.push([center, p1, p0]);
        }
    }
}

/// Watertight prismatic STL plate `[0..100] x [0..60] x [0..20]` with:
/// - Flat top deck at `Z = 20`
/// - Rectangular pocket `[10..44] x [12..48]` with floor at `Z = 12`
/// - Through-hole `D = 8.0 mm` at `(76.0, 15.0)` (`Z in [0..20]`)
/// - Blind hole `D = 6.0 mm` at `(76.0, 45.0)` (`Z in [6..20]`)
fn build_prismatic_plate_stl() -> Vec<u8> {
    let mut tris: Vec<[DVec3; 3]> = Vec::new();
    let n = 48usize;

    // Left column [0..52] x [0..60] with pocket [10..44] x [12..48] at Z=12
    // Bottom face split at (52, 30, 0) to conform with right column
    let b0 = DVec3::new(0.0, 0.0, 0.0);
    let b1 = DVec3::new(52.0, 0.0, 0.0);
    let bmid = DVec3::new(52.0, 30.0, 0.0);
    let b2 = DVec3::new(52.0, 60.0, 0.0);
    let b3 = DVec3::new(0.0, 60.0, 0.0);
    tris.push([b0, b3, bmid]);
    tris.push([b0, bmid, b1]);
    tris.push([b3, b2, bmid]);

    // Top deck around pocket (split on east rim at y=30)
    let po0 = DVec3::new(0.0, 0.0, 20.0);
    let po1 = DVec3::new(52.0, 0.0, 20.0);
    let po2 = DVec3::new(52.0, 60.0, 20.0);
    let po3 = DVec3::new(0.0, 60.0, 20.0);
    let pi0 = DVec3::new(10.0, 12.0, 20.0);
    let pi1 = DVec3::new(44.0, 12.0, 20.0);
    let pi2 = DVec3::new(44.0, 48.0, 20.0);
    let pi3 = DVec3::new(10.0, 48.0, 20.0);
    let pem_o = DVec3::new(52.0, 30.0, 20.0);
    let pem_i = DVec3::new(44.0, 30.0, 20.0);
    push_quad(&mut tris, po0, po1, pi1, pi0);
    push_quad(&mut tris, po1, pem_o, pem_i, pi1);
    push_quad(&mut tris, pem_o, po2, pi2, pem_i);
    push_quad(&mut tris, po2, po3, pi3, pi2);
    push_quad(&mut tris, po3, po0, pi0, pi3);

    // Pocket floor at Z=12
    let fi0 = DVec3::new(10.0, 12.0, 12.0);
    let fi1 = DVec3::new(44.0, 12.0, 12.0);
    let fem = DVec3::new(44.0, 30.0, 12.0);
    let fi2 = DVec3::new(44.0, 48.0, 12.0);
    let fi3 = DVec3::new(10.0, 48.0, 12.0);
    tris.push([fi0, fi1, fem]);
    tris.push([fi0, fem, fi3]);
    tris.push([fi3, fem, fi2]);

    // Pocket inward walls
    push_quad(&mut tris, fi0, pi0, pi1, fi1);
    push_quad(&mut tris, fi1, pi1, pem_i, fem);
    push_quad(&mut tris, fem, pem_i, pi2, fi2);
    push_quad(&mut tris, fi2, pi2, pi3, fi3);
    push_quad(&mut tris, fi3, pi3, pi0, fi0);

    // Right-bottom [52..100] x [0..30]: D=8 through-hole at (76, 15)
    push_rect_with_circle_ring(
        &mut tris, 52.0, 100.0, 0.0, 30.0, 20.0, 76.0, 15.0, 4.0, n, true,
    );
    push_rect_with_circle_ring(
        &mut tris, 52.0, 100.0, 0.0, 30.0, 0.0, 76.0, 15.0, 4.0, n, false,
    );
    push_cylinder_wall(&mut tris, 76.0, 15.0, 4.0, 0.0, 20.0, n, true);

    // Right-top [52..100] x [30..60]: D=6 blind hole at (76, 45), Z=[6..20]
    push_rect_with_circle_ring(
        &mut tris, 52.0, 100.0, 30.0, 60.0, 20.0, 76.0, 45.0, 3.0, n, true,
    );
    push_cylinder_wall(&mut tris, 76.0, 45.0, 3.0, 6.0, 20.0, n, true);
    push_circle_cap(&mut tris, 76.0, 45.0, 3.0, 6.0, n, true);
    push_quad(
        &mut tris,
        DVec3::new(52.0, 30.0, 0.0),
        DVec3::new(52.0, 60.0, 0.0),
        DVec3::new(100.0, 60.0, 0.0),
        DVec3::new(100.0, 30.0, 0.0),
    );

    // Outer perimeter walls
    for (xa, xb) in [(0.0, 52.0), (52.0, 100.0)] {
        push_quad(
            &mut tris,
            DVec3::new(xa, 0.0, 0.0),
            DVec3::new(xb, 0.0, 0.0),
            DVec3::new(xb, 0.0, 20.0),
            DVec3::new(xa, 0.0, 20.0),
        );
    }
    for (xa, xb) in [(100.0, 52.0), (52.0, 0.0)] {
        push_quad(
            &mut tris,
            DVec3::new(xa, 60.0, 0.0),
            DVec3::new(xb, 60.0, 0.0),
            DVec3::new(xb, 60.0, 20.0),
            DVec3::new(xa, 60.0, 20.0),
        );
    }
    push_quad(
        &mut tris,
        DVec3::new(0.0, 60.0, 0.0),
        DVec3::new(0.0, 0.0, 0.0),
        DVec3::new(0.0, 0.0, 20.0),
        DVec3::new(0.0, 60.0, 20.0),
    );
    for (ya, yb) in [(0.0, 30.0), (30.0, 60.0)] {
        push_quad(
            &mut tris,
            DVec3::new(100.0, ya, 0.0),
            DVec3::new(100.0, yb, 0.0),
            DVec3::new(100.0, yb, 20.0),
            DVec3::new(100.0, ya, 20.0),
        );
    }
    encode_binary_stl("prismatic_plate", &tris)
}

/// Watertight rounded-end rectangular bar STL:
/// - Body `[0..40] x [0..30] x [0..12]`
/// - Tangent `180 deg` convex vertical cylindrical end centered at `(40, 15)`, `R = 15.0 mm`,
///   `Z in [0..12]` (`36` arc segments).
fn build_rounded_end_bar_stl() -> Vec<u8> {
    let mut tris: Vec<[DVec3; 3]> = Vec::new();
    let bar_len = 40.0;
    let radius = 15.0;
    let width = 2.0 * radius;
    let cy = radius;
    let height = 12.0;
    let n_arc = 36usize;

    let arc_pts = |z: f64| -> Vec<DVec3> {
        (0..=n_arc)
            .map(|i| {
                let theta = -0.5 * PI + (i as f64) * PI / (n_arc as f64);
                DVec3::new(bar_len + radius * theta.cos(), cy + radius * theta.sin(), z)
            })
            .collect()
    };
    let bot_arc = arc_pts(0.0);
    let top_arc = arc_pts(height);

    // Top face (Z = height, +Z normal)
    let top_c = DVec3::new(bar_len, cy, height);
    let tl = DVec3::new(0.0, width, height);
    let bl = DVec3::new(0.0, 0.0, height);
    tris.push([bl, top_arc[0], top_c]);
    tris.push([bl, top_c, tl]);
    tris.push([tl, top_c, top_arc[n_arc]]);
    for i in 0..n_arc {
        tris.push([top_c, top_arc[i], top_arc[i + 1]]);
    }

    // Bottom face (Z = 0, -Z normal)
    let bot_c = DVec3::new(bar_len, cy, 0.0);
    let btl = DVec3::new(0.0, width, 0.0);
    let bbl = DVec3::new(0.0, 0.0, 0.0);
    tris.push([bbl, bot_c, bot_arc[0]]);
    tris.push([bbl, btl, bot_c]);
    tris.push([btl, bot_arc[n_arc], bot_c]);
    for i in 0..n_arc {
        tris.push([bot_c, bot_arc[i + 1], bot_arc[i]]);
    }

    // Flat side walls + back wall
    push_quad(&mut tris, bbl, bot_arc[0], top_arc[0], bl); // South y=0 (-Y)
    push_quad(&mut tris, bot_arc[n_arc], btl, tl, top_arc[n_arc]); // North y=width (+Y)
    push_quad(&mut tris, btl, bbl, bl, tl); // West x=0 (-X)

    // Convex vertical cylindrical end wall (outward normal)
    for i in 0..n_arc {
        push_quad(
            &mut tris,
            bot_arc[i],
            bot_arc[i + 1],
            top_arc[i + 1],
            top_arc[i],
        );
    }
    encode_binary_stl("rounded_end_bar", &tris)
}

fn make_flat_endmill(id: &str, diameter_mm: f64) -> Tool {
    Tool {
        id: ToolId(id.to_string()),
        tool_number: 1,
        length_offset_number: 1,
        diameter_offset_number: 1,
        name: format!("{diameter_mm:.1}mm Flat Endmill"),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::AirBlast,
        stickout_length_mm: 30.0,
        geometry: CutterGeometry::FlatEndmill {
            diameter_mm,
            flute_length_mm: 24.0,
            overall_length_mm: 60.0,
            shank_diameter_mm: diameter_mm,
            flutes: 3,
        },
        presets: vec![CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "al",
            name: "Al",
            material: "Al",
            diameter_mm,
            flutes: 3,
            surface_speed_m_min: 220.0,
            chipload_mm_tooth: 0.04,
            default_stepdown_mm: 5.0,
            default_stepover_mm: diameter_mm * 0.45,
            coolant_override: Some(CoolantMode::AirBlast),
        })],
    }
}

fn make_drill(id: &str, diameter_mm: f64) -> Tool {
    Tool {
        id: ToolId(id.to_string()),
        tool_number: 2,
        length_offset_number: 2,
        diameter_offset_number: 2,
        name: format!("{diameter_mm:.1}mm Twist Drill"),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::Flood,
        stickout_length_mm: 32.0,
        geometry: CutterGeometry::TwistDrill {
            diameter_mm,
            flute_length_mm: 28.0,
            overall_length_mm: 65.0,
            shank_diameter_mm: diameter_mm,
            point_angle_deg: 118.0,
            flutes: 2,
        },
        presets: vec![CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "al",
            name: "Al",
            material: "Al",
            diameter_mm,
            flutes: 2,
            surface_speed_m_min: 90.0,
            chipload_mm_tooth: 0.06,
            default_stepdown_mm: diameter_mm * 0.75,
            default_stepover_mm: diameter_mm,
            coolant_override: Some(CoolantMode::Flood),
        })],
    }
}

fn seg_role(seg: &ToolpathSegment3D) -> Option<MotionRole> {
    match seg.motion {
        SegmentMotion3D::Rapid => None,
        SegmentMotion3D::Linear { role, .. } | SegmentMotion3D::Arc { role, .. } => Some(role),
    }
}

fn assert_first_plunge_in_free_air(
    tp: &chip_cam::GeneratedToolpath,
    stock_aabb: Aabb3,
    tool_r: f64,
    label: &str,
) {
    let first_plunge = tp
        .segments_wcs
        .iter()
        .find(|s| seg_role(s) == Some(MotionRole::Plunge))
        .unwrap_or_else(|| panic!("{label}: expected Plunge segment"));
    let px = first_plunge.end_wcs.x;
    let py = first_plunge.end_wcs.y;
    let out_x = px < stock_aabb.min.x - tool_r + 0.15 || px > stock_aabb.max.x + tool_r - 0.15;
    let out_y = py < stock_aabb.min.y - tool_r + 0.15 || py > stock_aabb.max.y + tool_r - 0.15;
    assert!(
        out_x || out_y,
        "{label}: first plunge ({px:.2}, {py:.2}) must be outside stock X=[{:.1}..{:.1}] Y=[{:.1}..{:.1}]",
        stock_aabb.min.x,
        stock_aabb.max.x,
        stock_aabb.min.y,
        stock_aabb.max.y
    );
}

fn run_sim_check(
    doc: &CadDocument,
    resolved: &ResolvedSetup,
    ops: &[(&Operation, &Tool, &chip_cam::GeneratedToolpath)],
    engine: SimEngineKind,
    label: &str,
) -> chip_sim::SetupSimulationResult {
    let sim_ops: Vec<SimOperationInput<'_>> = ops
        .iter()
        .map(|(op, tool, tp)| SimOperationInput::from_operation(op, tool, tp))
        .collect();
    let sim = run_setup_simulation(&SetupSimulationInput {
        doc,
        setup: resolved,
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
        ..SetupSimulationInput::new(doc, resolved, &[])
    })
    .unwrap();
    assert_eq!(
        sim.critical_error_count(),
        0,
        "{label} ({engine:?}): expected 0 critical crashes/gouges, got {:?}",
        sim.diagnostics
    );
    sim
}

#[test]
fn stl_prismatic_25d_cam_matrix_facing_pocket_contour_drill_zero_gouge() {
    let stl = build_prismatic_plate_stl();
    let doc =
        load_mesh_cad_document("prismatic_plate.stl", &stl, &MeshImportOptions::default()).unwrap();
    assert!(doc.meshes[0].diagnostics.is_watertight);
    assert!(doc.faces.len() >= 12);

    let top_fid = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { origin_mm, normal }
                if normal.z > 0.99 && (origin_mm.z - 20.0).abs() < 0.05
            )
        })
        .expect("STL must detect Z=20 top plane")
        .id;
    let pocket_fid = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { origin_mm, normal }
                if normal.z > 0.99 && (origin_mm.z - 12.0).abs() < 0.05
            )
        })
        .expect("STL must detect Z=12 pocket floor")
        .id;
    let hole8_fid = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder { is_internal: true, radius_mm, .. }
                if (radius_mm * 2.0 - 8.0).abs() < 0.05
            )
        })
        .expect("STL must detect D=8mm through-hole")
        .id;
    let hole6_fid = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder { is_internal: true, radius_mm, .. }
                if (radius_mm * 2.0 - 6.0).abs() < 0.05
            )
        })
        .expect("STL must detect D=6mm blind hole")
        .id;

    let mut setup = Setup::new("s_stl_25d", "STL 2.5D Setup", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27 {
            x: AxisAnchor::Min,
            y: AxisAnchor::Min,
            z: AxisAnchor::Min,
        },
    };
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(2.0),
        side_neg_x: ParamLength::from_mm(2.0),
        side_pos_y: ParamLength::from_mm(2.0),
        side_neg_y: ParamLength::from_mm(2.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(1.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(20.0),
        round_increment_mm: None,
    };
    let resolved = setup.resolve(&doc, DisplayUnit::Millimeter).unwrap();
    let cancel = AtomicBool::new(false);

    let face_tool = make_flat_endmill("em12", 12.0);
    let pocket_tool = make_flat_endmill("em6", 6.0);
    let drill8 = make_drill("dr8", 8.0);
    let drill6 = make_drill("dr6", 6.0);

    // 1. Facing Z=21 -> Z=20
    let mut op_face = Operation::new("op_face", "Face STL Top", OperationKind::Facing);
    op_face.tool_id = Some(face_tool.id.clone());
    op_face.preset_id = Some("al".to_string());
    op_face.selections.push(GeometrySelectionItem::PlanarFace {
        binding: doc.bind_face(top_fid).unwrap(),
    });
    op_face.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_face.heights.bottom = HeightSpec::new(HeightReference::FromSelection, 0.0);
    let tp_face = generate_operation_toolpath_with_rest(&OperationGenRequest {
        doc: &doc,
        sketches: &[],
        setup: &resolved,
        op: &op_face,
        tool: &face_tool,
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
    assert!(tp_face.stats.cutting_distance_mm > 50.0);

    // 2. Pocket2D (ContourParallel) on detected Z=12 pocket floor
    let mut op_pocket = Operation::new("op_pocket", "Pocket STL Cavity", OperationKind::Pocket2D);
    op_pocket.tool_id = Some(pocket_tool.id.clone());
    op_pocket.preset_id = Some("al".to_string());
    op_pocket
        .selections
        .push(GeometrySelectionItem::PlanarFace {
            binding: doc.bind_face(pocket_fid).unwrap(),
        });
    op_pocket.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op_pocket.heights.bottom = HeightSpec::new(HeightReference::FromSelection, 0.0);
    op_pocket.passes.multiple_depths = true;
    op_pocket.passes.max_stepdown = ParamLength::from_mm(4.0);
    op_pocket.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op_pocket.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    let tp_pocket = generate_operation_toolpath_with_rest(&OperationGenRequest {
        doc: &doc,
        sketches: &[],
        setup: &resolved,
        op: &op_pocket,
        tool: &pocket_tool,
        clearing_tool: None,
        display_unit: DisplayUnit::Millimeter,
        is_first_tool_in_setup: false,
        upstream_rest: &[],
        carryover_stock: None,
        fixtures: &[],
        shared_avoid_regions: &[],
        cancel: &cancel,
    })
    .unwrap();
    assert!(tp_pocket.stats.cutting_distance_mm > 100.0);

    // 3. DrillBore on both detected cylindrical holes
    let mut op_d8 = Operation::new("op_d8", "Drill 8mm Through", OperationKind::DrillBore);
    op_d8.tool_id = Some(drill8.id.clone());
    op_d8.preset_id = Some("al".to_string());
    op_d8
        .selections
        .push(GeometrySelectionItem::CylindricalHole {
            binding: doc.bind_face(hole8_fid).unwrap(),
        });
    op_d8.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op_d8.heights.bottom = HeightSpec::new(HeightReference::FromSelection, 0.0);
    if let StrategyParams::DrillBore(p) = op_d8.strategy_mut() {
        p.cycle_kind = DrillCycleKind::DeepPeck;
    }
    let tp_d8 = generate_operation_toolpath_with_rest(&OperationGenRequest {
        doc: &doc,
        sketches: &[],
        setup: &resolved,
        op: &op_d8,
        tool: &drill8,
        clearing_tool: None,
        display_unit: DisplayUnit::Millimeter,
        is_first_tool_in_setup: false,
        upstream_rest: &[],
        carryover_stock: None,
        fixtures: &[],
        shared_avoid_regions: &[],
        cancel: &cancel,
    })
    .unwrap();
    assert!(!tp_d8.segments_wcs.is_empty());

    let mut op_d6 = Operation::new("op_d6", "Drill 6mm Blind", OperationKind::DrillBore);
    op_d6.tool_id = Some(drill6.id.clone());
    op_d6.preset_id = Some("al".to_string());
    op_d6
        .selections
        .push(GeometrySelectionItem::CylindricalHole {
            binding: doc.bind_face(hole6_fid).unwrap(),
        });
    op_d6.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op_d6.heights.bottom = HeightSpec::new(HeightReference::FromSelection, 0.0);
    let tp_d6 = generate_operation_toolpath_with_rest(&OperationGenRequest {
        doc: &doc,
        sketches: &[],
        setup: &resolved,
        op: &op_d6,
        tool: &drill6,
        clearing_tool: None,
        display_unit: DisplayUnit::Millimeter,
        is_first_tool_in_setup: false,
        upstream_rest: &[],
        carryover_stock: None,
        fixtures: &[],
        shared_avoid_regions: &[],
        cancel: &cancel,
    })
    .unwrap();
    assert!(!tp_d6.segments_wcs.is_empty());

    // 4. Contour2D on exact PartOuterSilhouettes
    let mut op_contour =
        Operation::new("op_contour", "Contour STL Outer", OperationKind::Contour2D);
    op_contour.tool_id = Some(pocket_tool.id.clone());
    op_contour.preset_id = Some("al".to_string());
    op_contour
        .selections
        .push(GeometrySelectionItem::PartOuterSilhouettes {
            part_keys: Vec::new(),
        });
    op_contour.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op_contour.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op_contour.passes.multiple_depths = true;
    op_contour.passes.max_stepdown = ParamLength::from_mm(5.0);
    op_contour.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op_contour.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    let tp_contour = generate_operation_toolpath_with_rest(&OperationGenRequest {
        doc: &doc,
        sketches: &[],
        setup: &resolved,
        op: &op_contour,
        tool: &pocket_tool,
        clearing_tool: None,
        display_unit: DisplayUnit::Millimeter,
        is_first_tool_in_setup: false,
        upstream_rest: &[],
        carryover_stock: None,
        fixtures: &[],
        shared_avoid_regions: &[],
        cancel: &cancel,
    })
    .unwrap();
    assert!(tp_contour.stats.cutting_distance_mm > 300.0);

    let sim = run_sim_check(
        &doc,
        &resolved,
        &[
            (&op_face, &face_tool, &tp_face),
            (&op_pocket, &pocket_tool, &tp_pocket),
            (&op_d8, &drill8, &tp_d8),
            (&op_d6, &drill6, &tp_d6),
            (&op_contour, &pocket_tool, &tp_contour),
        ],
        SimEngineKind::Heightmap,
        "stl_prismatic_25d_matrix",
    );

    // Verify exact feature stock heights after machining
    let deck_z = sim.final_stock.sample_stock_z(5.0, 5.0).unwrap();
    assert!(
        (deck_z - 20.0).abs() <= 0.25,
        "top deck must be faced to Z=20.0, got {deck_z:.3}"
    );
    let pocket_z = sim.final_stock.sample_stock_z(27.0, 30.0).unwrap();
    assert!(
        (pocket_z - 12.0).abs() <= 0.25,
        "pocket center must be machined to Z=12.0, got {pocket_z:.3}"
    );
    let hole8_z = sim.final_stock.sample_stock_z(76.0, 15.0).unwrap_or(0.0);
    assert!(
        hole8_z <= 1.0,
        "through-hole (76, 15) must be drilled through, got Z={hole8_z:.3}"
    );
    let hole6_z = sim.final_stock.sample_stock_z(76.0, 45.0).unwrap_or(0.0);
    assert!(
        hole6_z <= 7.0,
        "blind hole (76, 45) must be drilled to ~Z=6.0, got Z={hole6_z:.3}"
    );
}

#[test]
fn stl_rounded_bar_vertical_face_open_pocket_synergy_all_strategies_zero_cusp_zero_gouge() {
    let stl = build_rounded_end_bar_stl();
    let doc =
        load_mesh_cad_document("rounded_end_bar.stl", &stl, &MeshImportOptions::default()).unwrap();
    assert!(doc.meshes[0].diagnostics.is_watertight);

    // Tangent flat-wall exclusion must keep both bar side walls planar (`y=0` and `y=30`).
    let side_plane_count = doc
        .faces
        .iter()
        .filter(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { normal, .. } if normal.y.abs() > 0.99
            )
        })
        .count();
    assert_eq!(
        side_plane_count, 2,
        "tangent flat-wall exclusion must preserve both flat side walls as planar faces"
    );

    let cyl_fid = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder {
                    is_internal: false,
                    radius_mm,
                    axis_dir,
                    ..
                } if (radius_mm - 15.0).abs() < 0.08 && axis_dir.z.abs() > 0.99
            )
        })
        .expect("rounded bar STL must expose convex vertical cylindrical end face (R=15mm)")
        .id;
    let binding = doc.bind_face(cyl_fid).unwrap();
    let tool = make_flat_endmill("em6_bar", 6.0);

    let strategies: [(&str, PocketStrategyKind); 3] = [
        ("ContourParallel", PocketStrategyKind::ContourParallel),
        (
            "ZigZag",
            PocketStrategyKind::ZigZag {
                pass_angle_deg: 0.0,
            },
        ),
        (
            "Adaptive2D",
            PocketStrategyKind::Adaptive(AdaptiveClearingParams {
                optimal_load: ParamLength::from_mm(1.8),
                ..AdaptiveClearingParams::default()
            }),
        ),
    ];

    let mut setup = Setup::new("s_stl_bar", "STL Rounded Bar", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27 {
            x: AxisAnchor::Min,
            y: AxisAnchor::Center,
            z: AxisAnchor::Min,
        },
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(55.0),
        depth_y: ParamLength::from_mm(30.0),
        height_z: ParamLength::from_mm(12.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromBottom {
            bottom_allowance: ParamLength::from_mm(0.0),
        },
    };
    let resolved = setup.resolve(&doc, DisplayUnit::Millimeter).unwrap();

    let summary = extract_selection_features(
        &doc,
        &resolved,
        &[GeometrySelectionItem::PlanarFace {
            binding: binding.clone(),
        }],
    )
    .unwrap();
    assert!(
        matches!(
            summary.features.first(),
            Some(ExtractedFeature25D::VerticalWall {
                is_convex_arc: true,
                ..
            })
        ),
        "selected STL rounded bar end must extract as convex VerticalWall: {:?}",
        summary.features
    );

    let cancel = AtomicBool::new(false);
    for (strat_lbl, strat_kind) in strategies {
        let mut op = Operation::new(strat_lbl, strat_lbl, OperationKind::Pocket2D);
        op.tool_id = Some(tool.id.clone());
        op.preset_id = Some("al".to_string());
        op.selections.push(GeometrySelectionItem::PlanarFace {
            binding: binding.clone(),
        });
        op.heights.top = HeightSpec::new(HeightReference::FromSelection, 0.0);
        op.heights.bottom = HeightSpec::new(HeightReference::FromSelection, 0.0);
        op.passes.multiple_depths = true;
        op.passes.max_stepdown = ParamLength::from_mm(6.0);
        op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
        op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
        if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
            p.boundary_mode = PocketBoundaryMode::SelectedPockets;
            p.strategy = strat_kind;
            p.pass_order = PocketPassOrder::Auto;
            p.stepover = ParamLength::from_mm(2.4);
            p.finish_wall_pass = true;
        }

        let tp = generate_operation_toolpath_with_rest(&OperationGenRequest {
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
        .unwrap();

        assert_first_plunge_in_free_air(&tp, resolved.stock.aabb_wcs(), 3.0, strat_lbl);
        let sim = run_sim_check(
            &doc,
            &resolved,
            &[(&op, &tool, &tp)],
            SimEngineKind::Heightmap,
            strat_lbl,
        );

        // Both rectangular bar-end corners past arc tangency must be cleared with zero cusps
        for (x, y) in [
            (53.5, 13.5),
            (53.5, -13.5),
            (48.0, 14.2),
            (48.0, -14.2),
            (43.5, 14.8),
            (43.5, -14.8),
        ] {
            let z = sim.final_stock.sample_stock_z(x, y).unwrap_or(0.0);
            assert!(
                z <= 0.25,
                "STL bar {strat_lbl}: residual corner cusp at ({x:.1}, {y:.1}): Z={z:.3}"
            );
        }

        // Rounded bar interior must remain untouched
        for (x, y) in [
            (10.0, 0.0),
            (40.0, 0.0),
            (52.0, 0.0),
            (40.0, 12.0),
            (40.0, -12.0),
        ] {
            let z = sim.final_stock.sample_stock_z(x, y).unwrap();
            assert!(
                z >= 11.85,
                "STL bar {strat_lbl}: bar interior gouged at ({x:.1}, {y:.1}): Z={z:.3}"
            );
        }
    }
}

#[test]
fn segmented_stl_3axis_drop_cutter_has_no_triangle_double_counting_and_zero_gouges() {
    let stl = build_prismatic_plate_stl();
    let doc =
        load_mesh_cad_document("prismatic_plate.stl", &stl, &MeshImportOptions::default()).unwrap();
    assert!(!doc.faces.is_empty(), "STL must be segmented");
    assert!(
        !doc.render_mesh.pick_triangles.is_empty(),
        "pick_triangles populated"
    );

    // Invariant: build_wcs_tri_mesh must NOT double-count pick_triangles alongside self.meshes!
    let raw_tri_count = doc.meshes[0].triangles.len();
    let wcs_tris = doc.build_wcs_tri_mesh(&[], &RigidFrame3::IDENTITY);
    assert_eq!(
        wcs_tris.len(),
        raw_tri_count,
        "build_wcs_tri_mesh must emit exact mesh triangle count without double-counting pick_triangles"
    );

    let mut setup = Setup::new("s_3axis", "3-Axis STL Surface", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27 {
            x: AxisAnchor::Min,
            y: AxisAnchor::Min,
            z: AxisAnchor::Min,
        },
    };
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(0.0),
        side_neg_x: ParamLength::from_mm(0.0),
        side_pos_y: ParamLength::from_mm(0.0),
        side_neg_y: ParamLength::from_mm(0.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(1.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(20.0),
        round_increment_mm: None,
    };
    let resolved = setup.resolve(&doc, DisplayUnit::Millimeter).unwrap();
    let tool = make_flat_endmill("em6_3d", 6.0);

    let mut op = Operation::new("op_par3d", "Parallel 3D", OperationKind::Parallel3D);
    op.tool_id = Some(tool.id.clone());
    op.preset_id = Some("al".to_string());
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    if let StrategyParams::Parallel3D(p) = op.strategy_mut() {
        p.stepover = ParamLength::from_mm(3.0);
    }

    let cancel = AtomicBool::new(false);
    let tp = generate_operation_toolpath_with_rest(&OperationGenRequest {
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
    .unwrap();
    assert!(tp.stats.cutting_distance_mm > 200.0);

    let _ = run_sim_check(
        &doc,
        &resolved,
        &[(&op, &tool, &tp)],
        SimEngineKind::Heightmap,
        "segmented_stl_parallel3d",
    );
}
