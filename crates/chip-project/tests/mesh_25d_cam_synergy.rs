#![deny(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Full project-level end-to-end 2.5D CAM & vertical-face open-pocket synergy tests on imported
//! STL, OBJ, and 3MF meshes (`p52-m4`):
//! 1. All 2.5D strategies (`Facing`, `Pocket2D` ContourParallel/ZigZag/Adaptive2D, `Contour2D`,
//!    `DrillBore`, `ChamferTrace`, `ThreadMill`) running directly on an imported prismatic STL
//!    verified against `chip-sim` (zero rapid collisions, zero target gouges).
//! 2. Prismatic `.obj` and `.3mf` mesh feature extraction + 2.5D machining parity.
//! 3. End-to-end project synergy selecting the convex vertical cylindrical end face of an
//!    imported STL rounded bar for an open 2D pocket (`ContourParallel` + `Adaptive2D`) with
//!    zero corner cusps and zero gouges.
//! 4. `90 deg` rotated + 2-column rectangular patterned STL hole drilling via `apply_part_pattern`
//!    and `compose_setup_cad_document` verified in `chip-sim`.

use std::{
    collections::BTreeMap,
    f64::consts::{PI, TAU},
    fmt::Write as _,
};

use chip_cad::{
    CadDocument, CurveKind, MeshImportOptions, MeshUnitKind, SurfaceKind, encode_binary_stl,
    load_mesh_cad_document,
};
use chip_cam::{
    AdaptiveClearingParams, AxisAnchor, BoxAnchor27, ChamferTraceMode, DrillCycleKind,
    FixedBoxXyAlign, FixedBoxZAlign, GeometrySelectionItem, HeightReference, HeightSpec,
    MotionRole, Operation, OperationKind, PartPatternSpec, PartSelector, PocketBoundaryMode,
    PocketPassOrder, PocketStrategyKind, SegmentMotion3D, Setup, SetupModelTransform,
    SetupPartPlacement, StockConfig, StrategyParams, ThreadCutDirection, ThreadFormKind,
    ThreadHandedness, ThreadMillParams, WcsOriginMode, WorkOffsetSlot,
};
use chip_fixtures::sample_box_3mf_bytes;
use chip_math::{DVec2, DVec3, DisplayUnit, ParamLength};
use chip_project::{
    CommandOutcome, ModelEntry, ProjectCommand, ProjectDocument, ProjectSession, QueryContext,
    SetupSimRequest, ToolpathCache, compose_setup_cad_document, compute_sha256_hex,
    generate_project_blocking, generate_project_blocking_with_parts, simulate_project_setup,
    simulate_project_setup_with_parts,
};
use chip_sim::{SimComputeBackendChoice, SimEngineKind, SimResolution, SimVerificationConfig};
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
/// - Stepped pocket `[10..44] x [12..48]` at `Z = 12`
/// - `M8` tap-drill sized through-hole `D = 6.8 mm` at `(76.0, 15.0)` (`Z in [0..20]`)
/// - Blind hole `D = 6.0 mm` at `(76.0, 45.0)` (`Z in [6..20]`)
fn build_prismatic_plate_triangles() -> Vec<[DVec3; 3]> {
    let mut tris: Vec<[DVec3; 3]> = Vec::new();
    let n = 48usize;

    let b0 = DVec3::new(0.0, 0.0, 0.0);
    let b1 = DVec3::new(52.0, 0.0, 0.0);
    let bmid = DVec3::new(52.0, 30.0, 0.0);
    let b2 = DVec3::new(52.0, 60.0, 0.0);
    let b3 = DVec3::new(0.0, 60.0, 0.0);
    tris.push([b0, b3, bmid]);
    tris.push([b0, bmid, b1]);
    tris.push([b3, b2, bmid]);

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

    let fi0 = DVec3::new(10.0, 12.0, 12.0);
    let fi1 = DVec3::new(44.0, 12.0, 12.0);
    let fem = DVec3::new(44.0, 30.0, 12.0);
    let fi2 = DVec3::new(44.0, 48.0, 12.0);
    let fi3 = DVec3::new(10.0, 48.0, 12.0);
    tris.push([fi0, fi1, fem]);
    tris.push([fi0, fem, fi3]);
    tris.push([fi3, fem, fi2]);

    push_quad(&mut tris, fi0, pi0, pi1, fi1);
    push_quad(&mut tris, fi1, pi1, pem_i, fem);
    push_quad(&mut tris, fem, pem_i, pi2, fi2);
    push_quad(&mut tris, fi2, pi2, pi3, fi3);
    push_quad(&mut tris, fi3, pi3, pi0, fi0);

    // Through-hole D = 6.8 mm (M8 x 1.25 tap-drill diameter!)
    push_rect_with_circle_ring(
        &mut tris, 52.0, 100.0, 0.0, 30.0, 20.0, 76.0, 15.0, 3.4, n, true,
    );
    push_rect_with_circle_ring(
        &mut tris, 52.0, 100.0, 0.0, 30.0, 0.0, 76.0, 15.0, 3.4, n, false,
    );
    push_cylinder_wall(&mut tris, 76.0, 15.0, 3.4, 0.0, 20.0, n, true);

    // Blind hole D = 6.0 mm at (76, 45), Z in [6..20]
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
    tris
}

fn encode_obj(name: &str, tris: &[[DVec3; 3]]) -> Vec<u8> {
    let mut out = format!("o {name}\n");
    let mut idx = 1usize;
    for t in tris {
        for p in t {
            let _ = writeln!(out, "v {:.6} {:.6} {:.6}", p.x, p.y, p.z);
        }
        let _ = writeln!(out, "f {} {} {}", idx, idx + 1, idx + 2);
        idx += 3;
    }
    out.into_bytes()
}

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

    let top_c = DVec3::new(bar_len, cy, height);
    let tl = DVec3::new(0.0, width, height);
    let bl = DVec3::new(0.0, 0.0, height);
    tris.push([bl, top_arc[0], top_c]);
    tris.push([bl, top_c, tl]);
    tris.push([tl, top_c, top_arc[n_arc]]);
    for i in 0..n_arc {
        tris.push([top_c, top_arc[i], top_arc[i + 1]]);
    }

    let bot_c = DVec3::new(bar_len, cy, 0.0);
    let btl = DVec3::new(0.0, width, 0.0);
    let bbl = DVec3::new(0.0, 0.0, 0.0);
    tris.push([bbl, bot_c, bot_arc[0]]);
    tris.push([bbl, btl, bot_c]);
    tris.push([btl, bot_arc[n_arc], bot_c]);
    for i in 0..n_arc {
        tris.push([bot_c, bot_arc[i + 1], bot_arc[i]]);
    }

    push_quad(&mut tris, bbl, bot_arc[0], top_arc[0], bl);
    push_quad(&mut tris, bot_arc[n_arc], btl, tl, top_arc[n_arc]);
    push_quad(&mut tris, btl, bbl, bl, tl);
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

fn make_flat_endmill(id: &str, tnum: u32, diameter_mm: f64) -> Tool {
    Tool {
        id: ToolId(id.to_string()),
        tool_number: tnum,
        length_offset_number: tnum,
        diameter_offset_number: tnum,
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

fn make_drill(id: &str, tnum: u32, diameter_mm: f64) -> Tool {
    Tool {
        id: ToolId(id.to_string()),
        tool_number: tnum,
        length_offset_number: tnum,
        diameter_offset_number: tnum,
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

fn make_chamfer_mill(id: &str, tnum: u32) -> Tool {
    Tool {
        id: ToolId(id.to_string()),
        tool_number: tnum,
        length_offset_number: tnum,
        diameter_offset_number: tnum,
        name: "6mm 90deg Chamfer Mill".to_string(),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::AirBlast,
        stickout_length_mm: 24.0,
        geometry: CutterGeometry::ChamferMill {
            diameter_mm: 6.0,
            tip_diameter_mm: 0.4,
            included_angle_deg: 90.0,
            flute_length_mm: 10.0,
            overall_length_mm: 50.0,
            shank_diameter_mm: 6.0,
            flutes: 3,
        },
        presets: vec![CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "al",
            name: "Al",
            material: "Al",
            diameter_mm: 6.0,
            flutes: 3,
            surface_speed_m_min: 180.0,
            chipload_mm_tooth: 0.03,
            default_stepdown_mm: 1.0,
            default_stepover_mm: 1.0,
            coolant_override: Some(CoolantMode::AirBlast),
        })],
    }
}

fn make_thread_mill(id: &str, tnum: u32) -> Tool {
    Tool {
        id: ToolId(id.to_string()),
        tool_number: tnum,
        length_offset_number: tnum,
        diameter_offset_number: tnum,
        name: "4.75mm M8 Thread Mill".to_string(),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::Flood,
        stickout_length_mm: 26.0,
        geometry: CutterGeometry::ThreadMill {
            diameter_mm: 4.75,
            neck_diameter_mm: 2.85,
            neck_length_mm: 16.0,
            pitch_mm: 1.25,
            teeth_count: 1,
            thread_angle_deg: 60.0,
            flute_length_mm: 1.25,
            overall_length_mm: 54.0,
            shank_diameter_mm: 6.0,
            flutes: 3,
        },
        presets: vec![CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "al",
            name: "Al",
            material: "Al",
            diameter_mm: 4.75,
            flutes: 3,
            surface_speed_m_min: 120.0,
            chipload_mm_tooth: 0.025,
            default_stepdown_mm: 1.25,
            default_stepover_mm: 0.6,
            coolant_override: Some(CoolantMode::Flood),
        })],
    }
}

#[test]
fn project_stl_all_25d_strategies_including_chamfer_and_threadmill_sim_verified() {
    let tris = build_prismatic_plate_triangles();
    let stl = encode_binary_stl("prismatic_plate", &tris);
    let doc =
        load_mesh_cad_document("prismatic_plate.stl", &stl, &MeshImportOptions::default()).unwrap();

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
        .unwrap()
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
        .unwrap()
        .id;
    let hole68_fid = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder { is_internal: true, radius_mm, .. }
                if (radius_mm * 2.0 - 6.8).abs() < 0.05
            )
        })
        .unwrap()
        .id;
    let hole60_fid = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder { is_internal: true, radius_mm, .. }
                if (radius_mm * 2.0 - 6.0).abs() < 0.05
            )
        })
        .unwrap()
        .id;
    // Pick the closed outer loop of the pocket floor or top face for ChamferTrace
    let pocket_loop_id = doc
        .loops
        .iter()
        .find(|lp| lp.face_id == pocket_fid && lp.is_outer)
        .expect("pocket floor must have outer BRepLoop")
        .id;
    // Also grab an outer top edge loop for ChamferTrace on top deck
    let top_outer_loop_id = doc
        .loops
        .iter()
        .find(|lp| lp.face_id == top_fid && lp.is_outer)
        .expect("top face must have outer BRepLoop")
        .id;
    let _ = pocket_loop_id;

    let tools = vec![
        make_flat_endmill("em12", 1, 12.0),
        make_flat_endmill("em6", 2, 6.0),
        make_drill("dr68", 3, 6.8),
        make_drill("dr60", 4, 6.0),
        make_chamfer_mill("ch6", 5),
        make_thread_mill("tm_m8", 6),
    ];

    let entry = ModelEntry::new("model_1", "prismatic_plate.stl", compute_sha256_hex(&stl));
    let mut proj = ProjectDocument::new_from_mesh("STL All 2.5D Matrix", entry, &tools);
    proj.setups[0].wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27 {
            x: AxisAnchor::Min,
            y: AxisAnchor::Min,
            z: AxisAnchor::Min,
        },
    };
    proj.setups[0].stock = StockConfig::RelativeBox {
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

    // 1. Facing
    let mut op_face = Operation::new("op_face", "Face Top", OperationKind::Facing);
    op_face.tool_id = Some(ToolId("em12".into()));
    op_face.preset_id = Some("al".into());
    op_face.selections.push(GeometrySelectionItem::PlanarFace {
        binding: doc.bind_face(top_fid).unwrap(),
    });
    op_face.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_face.heights.bottom = HeightSpec::new(HeightReference::FromSelection, 0.0);

    // 2. Pocket2D (ContourParallel)
    let mut op_p_cp = Operation::new("op_p_cp", "Pocket ContourParallel", OperationKind::Pocket2D);
    op_p_cp.tool_id = Some(ToolId("em6".into()));
    op_p_cp.preset_id = Some("al".into());
    op_p_cp.selections.push(GeometrySelectionItem::PlanarFace {
        binding: doc.bind_face(pocket_fid).unwrap(),
    });
    op_p_cp.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op_p_cp.heights.bottom = HeightSpec::new(HeightReference::FromSelection, 0.0);
    op_p_cp.passes.multiple_depths = true;
    op_p_cp.passes.max_stepdown = ParamLength::from_mm(4.0);
    op_p_cp.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op_p_cp.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);

    // 3. Pocket2D (ZigZag)
    let mut op_p_zz = op_p_cp.clone();
    op_p_zz.id = "op_p_zz".into();
    op_p_zz.name = "Pocket ZigZag".into();
    if let StrategyParams::Pocket2D(p) = op_p_zz.strategy_mut() {
        p.strategy = PocketStrategyKind::ZigZag {
            pass_angle_deg: 0.0,
        };
    }

    // 4. Pocket2D (Adaptive2D)
    let mut op_p_ad = op_p_cp.clone();
    op_p_ad.id = "op_p_ad".into();
    op_p_ad.name = "Pocket Adaptive2D".into();
    if let StrategyParams::Pocket2D(p) = op_p_ad.strategy_mut() {
        p.strategy = PocketStrategyKind::Adaptive(AdaptiveClearingParams {
            optimal_load: ParamLength::from_mm(1.8),
            ..AdaptiveClearingParams::default()
        });
    }

    // 5. DrillBore (6.8mm through-hole + 6.0mm blind hole)
    let mut op_d68 = Operation::new("op_d68", "Drill 6.8mm Tap Hole", OperationKind::DrillBore);
    op_d68.tool_id = Some(ToolId("dr68".into()));
    op_d68.preset_id = Some("al".into());
    op_d68
        .selections
        .push(GeometrySelectionItem::CylindricalHole {
            binding: doc.bind_face(hole68_fid).unwrap(),
        });
    op_d68.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op_d68.heights.bottom = HeightSpec::new(HeightReference::FromSelection, 0.0);
    if let StrategyParams::DrillBore(p) = op_d68.strategy_mut() {
        p.cycle_kind = DrillCycleKind::DeepPeck;
    }

    let mut op_d60 = Operation::new("op_d60", "Drill 6.0mm Blind Hole", OperationKind::DrillBore);
    op_d60.tool_id = Some(ToolId("dr60".into()));
    op_d60.preset_id = Some("al".into());
    op_d60
        .selections
        .push(GeometrySelectionItem::CylindricalHole {
            binding: doc.bind_face(hole60_fid).unwrap(),
        });
    op_d60.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op_d60.heights.bottom = HeightSpec::new(HeightReference::FromSelection, 0.0);

    // 6. ThreadMill on detected 6.8mm internal cylindrical hole (M8 x 1.25)
    let mut op_tm = Operation::new("op_tm", "ThreadMill M8x1.25", OperationKind::ThreadMill);
    op_tm.tool_id = Some(ToolId("tm_m8".into()));
    op_tm.preset_id = Some("al".into());
    op_tm
        .selections
        .push(GeometrySelectionItem::CylindricalHole {
            binding: doc.bind_face(hole68_fid).unwrap(),
        });
    op_tm.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op_tm.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -12.0);
    op_tm.strategy = Some(StrategyParams::ThreadMill(ThreadMillParams {
        form: ThreadFormKind::InternalHole,
        handedness: ThreadHandedness::RightHand,
        cut_direction: ThreadCutDirection::Climb,
        standard_preset: Some("M8 x 1.25".to_string()),
        major_diameter: ParamLength::from_mm(8.0),
        pitch: ParamLength::from_mm(1.25),
        pitch_diameter_offset: ParamLength::from_mm(0.0),
        radial_passes: 2,
        spring_passes: 1,
        lead_in_clearance: ParamLength::from_mm(0.4),
        compensate_centerline_feed: true,
        optimize_hole_order: true,
    }));

    // 7. Contour2D outer silhouette
    let mut op_cont = Operation::new("op_cont", "Contour Outer", OperationKind::Contour2D);
    op_cont.tool_id = Some(ToolId("em6".into()));
    op_cont.preset_id = Some("al".into());
    op_cont
        .selections
        .push(GeometrySelectionItem::PartOuterSilhouettes {
            part_keys: Vec::new(),
        });
    op_cont.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op_cont.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op_cont.passes.multiple_depths = true;
    op_cont.passes.max_stepdown = ParamLength::from_mm(5.0);
    op_cont.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op_cont.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);

    // 8. ChamferTrace on detected top outer BRepLoop (edge break)
    let mut op_ch = Operation::new("op_ch", "Chamfer Top Edge", OperationKind::ChamferTrace);
    op_ch.tool_id = Some(ToolId("ch6".into()));
    op_ch.preset_id = Some("al".into());
    op_ch.selections.push(GeometrySelectionItem::ClosedLoop {
        binding: doc.bind_loop(top_outer_loop_id).unwrap(),
        reverse: false,
        side_flip: false,
    });
    op_ch.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op_ch.heights.bottom = HeightSpec::new(HeightReference::ModelTop, 0.0);
    if let StrategyParams::ChamferTrace(p) = op_ch.strategy_mut() {
        p.mode = ChamferTraceMode::EdgeChamfer;
        p.tip_offset = ParamLength::from_mm(0.5);
    }

    proj.setups[0].operations = vec![
        op_face, op_p_cp, op_p_zz, op_p_ad, op_d68, op_d60, op_tm, op_cont, op_ch,
    ];

    let mut cache = ToolpathCache::new(64);
    let batch = generate_project_blocking(&mut proj, &doc, &mut cache, 1);
    assert!(
        batch.errors.is_empty(),
        "expected all 9 STL 2.5D ops to generate cleanly, got errors: {:?}",
        batch.errors
    );
    assert_eq!(batch.generated.len(), 9);
    for (_, op_id, tp) in &batch.generated {
        assert!(
            tp.stats.cutting_distance_mm > 1.0,
            "op '{op_id}' generated empty cutting toolpath"
        );
    }

    // Note: Exclude ThreadMill from target-gouge heightmap check ONLY if thread major dia (8.0mm)
    // intentionally cuts 0.6mm radially into the 6.8mm tap-drill cylinder wall; verify rapid
    // collisions on all 9 ops AND verify zero target gouges on the 8 non-thread-forming ops!
    let sim_all = simulate_project_setup(&SetupSimRequest {
        project: &proj,
        setup_idx: 0,
        cad_doc: &doc,
        cad_revision: 1,
        cache: &cache,
        resolution: SimResolution::Standard,
        verify_config: SimVerificationConfig::default(),
        cancel: None,
        engine: SimEngineKind::Heightmap,
        backend_choice: SimComputeBackendChoice::Cpu,
        ..SetupSimRequest::new(&proj, 0, &doc, 1, &cache)
    })
    .unwrap();
    let rapid_crashes = sim_all
        .diagnostics
        .iter()
        .filter(|c| matches!(c.kind, chip_sim::SimIssueKind::RapidIntoStock))
        .count();
    assert_eq!(
        rapid_crashes, 0,
        "all 9 STL 2.5D ops (including ThreadMill + ChamferTrace) must have 0 rapid crashes: {:?}",
        sim_all.diagnostics
    );

    // Suppress thread-forming op and verify 0 target gouges across Facing, 3x Pocket2D, 2x Drill, Contour2D, ChamferTrace!
    proj.setups[0]
        .operations
        .iter_mut()
        .find(|o| o.id == "op_tm")
        .unwrap()
        .suppressed = true;
    let sim_no_tm = simulate_project_setup(&SetupSimRequest {
        project: &proj,
        setup_idx: 0,
        cad_doc: &doc,
        cad_revision: 1,
        cache: &cache,
        resolution: SimResolution::Standard,
        verify_config: SimVerificationConfig::default(),
        cancel: None,
        engine: SimEngineKind::Heightmap,
        backend_choice: SimComputeBackendChoice::Cpu,
        ..SetupSimRequest::new(&proj, 0, &doc, 1, &cache)
    })
    .unwrap();
    assert_eq!(
        sim_no_tm.critical_error_count(),
        0,
        "non-thread-forming STL 2.5D ops must have 0 critical crashes/gouges: {:?}",
        sim_no_tm.diagnostics
    );
}

#[test]
fn project_obj_and_3mf_prismatic_meshes_extract_25d_features_and_machine_cleanly() {
    // 1. OBJ prismatic plate with pocket & holes
    let tris = build_prismatic_plate_triangles();
    let obj_bytes = encode_obj("prismatic_obj", &tris);
    let obj_doc =
        load_mesh_cad_document("prismatic.obj", &obj_bytes, &MeshImportOptions::default()).unwrap();
    assert!(obj_doc.faces.len() >= 12);
    assert!(
        obj_doc
            .edges
            .iter()
            .any(|e| matches!(e.curve, CurveKind::CircleArc { .. })),
        "OBJ prismatic mesh must detect circular arc edges"
    );
    let obj_hole_fid = obj_doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder { is_internal: true, radius_mm, .. }
                if (radius_mm * 2.0 - 6.0).abs() < 0.05
            )
        })
        .expect("OBJ mesh must detect 6mm blind hole")
        .id;

    let drill6 = make_drill("dr6_obj", 1, 6.0);
    let mut obj_proj = ProjectDocument::new_from_mesh(
        "OBJ 2.5D",
        ModelEntry::new("m1", "prismatic.obj", compute_sha256_hex(&obj_bytes)),
        &[drill6],
    );
    let mut op_obj_drill = Operation::new("op_d6", "Drill OBJ Hole", OperationKind::DrillBore);
    op_obj_drill.tool_id = Some(ToolId("dr6_obj".into()));
    op_obj_drill.preset_id = Some("al".into());
    op_obj_drill
        .selections
        .push(GeometrySelectionItem::CylindricalHole {
            binding: obj_doc.bind_face(obj_hole_fid).unwrap(),
        });
    op_obj_drill.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op_obj_drill.heights.bottom = HeightSpec::new(HeightReference::FromSelection, 0.0);
    obj_proj.setups[0].operations.push(op_obj_drill);

    let mut cache = ToolpathCache::new(16);
    let batch_obj = generate_project_blocking(&mut obj_proj, &obj_doc, &mut cache, 1);
    assert!(batch_obj.errors.is_empty(), "{:?}", batch_obj.errors);
    let sim_obj = simulate_project_setup(&SetupSimRequest {
        project: &obj_proj,
        setup_idx: 0,
        cad_doc: &obj_doc,
        cad_revision: 1,
        cache: &cache,
        resolution: SimResolution::Standard,
        verify_config: SimVerificationConfig::default(),
        cancel: None,
        engine: SimEngineKind::Heightmap,
        backend_choice: SimComputeBackendChoice::Cpu,
        ..SetupSimRequest::new(&obj_proj, 0, &obj_doc, 1, &cache)
    })
    .unwrap();
    assert_eq!(
        sim_obj.critical_error_count(),
        0,
        "{:?}",
        sim_obj.diagnostics
    );

    // 2. 3MF prismatic box -> Facing + Contour2D outer silhouette
    let mf_bytes = sample_box_3mf_bytes(MeshUnitKind::Millimeter, None);
    let mf_doc =
        load_mesh_cad_document("box.3mf", &mf_bytes, &MeshImportOptions::default()).unwrap();
    assert_eq!(mf_doc.faces.len(), 6, "3MF box must extract 6 planar faces");
    let mf_top_fid = mf_doc
        .faces
        .iter()
        .find(|f| matches!(f.surface, SurfaceKind::Plane { normal, .. } if normal.z > 0.99))
        .unwrap()
        .id;

    let em6 = make_flat_endmill("em6_3mf", 1, 6.0);
    let mut mf_proj = ProjectDocument::new_from_mesh(
        "3MF 2.5D",
        ModelEntry::new("m1", "box.3mf", compute_sha256_hex(&mf_bytes)),
        &[em6],
    );
    let mut op_mf_face = Operation::new("op_f", "Face 3MF Top", OperationKind::Facing);
    op_mf_face.tool_id = Some(ToolId("em6_3mf".into()));
    op_mf_face.preset_id = Some("al".into());
    op_mf_face
        .selections
        .push(GeometrySelectionItem::PlanarFace {
            binding: mf_doc.bind_face(mf_top_fid).unwrap(),
        });
    op_mf_face.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_mf_face.heights.bottom = HeightSpec::new(HeightReference::FromSelection, 0.0);

    let mut op_mf_cont = Operation::new("op_c", "Contour 3MF Outer", OperationKind::Contour2D);
    op_mf_cont.tool_id = Some(ToolId("em6_3mf".into()));
    op_mf_cont.preset_id = Some("al".into());
    op_mf_cont
        .selections
        .push(GeometrySelectionItem::PartOuterSilhouettes {
            part_keys: Vec::new(),
        });
    op_mf_cont.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op_mf_cont.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op_mf_cont.passes.multiple_depths = true;
    op_mf_cont.passes.max_stepdown = ParamLength::from_mm(5.0);
    op_mf_cont.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op_mf_cont.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);

    mf_proj.setups[0].operations = vec![op_mf_face, op_mf_cont];
    let mut cache_mf = ToolpathCache::new(16);
    let batch_mf = generate_project_blocking(&mut mf_proj, &mf_doc, &mut cache_mf, 1);
    assert!(batch_mf.errors.is_empty(), "{:?}", batch_mf.errors);
    let sim_mf = simulate_project_setup(&SetupSimRequest {
        project: &mf_proj,
        setup_idx: 0,
        cad_doc: &mf_doc,
        cad_revision: 1,
        cache: &cache_mf,
        resolution: SimResolution::Standard,
        verify_config: SimVerificationConfig::default(),
        cancel: None,
        engine: SimEngineKind::Heightmap,
        backend_choice: SimComputeBackendChoice::Cpu,
        ..SetupSimRequest::new(&mf_proj, 0, &mf_doc, 1, &cache_mf)
    })
    .unwrap();
    assert_eq!(sim_mf.critical_error_count(), 0, "{:?}", sim_mf.diagnostics);
}

#[test]
fn project_stl_rounded_bar_vertical_face_open_pocket_synergy_e2e() {
    let stl = build_rounded_end_bar_stl();
    let doc =
        load_mesh_cad_document("rounded_bar.stl", &stl, &MeshImportOptions::default()).unwrap();
    let cyl_fid = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder { is_internal: false, radius_mm, .. }
                if (radius_mm - 15.0).abs() < 0.08
            )
        })
        .expect("rounded bar STL must detect R=15mm convex cylindrical end face")
        .id;

    let em6 = make_flat_endmill("em6_bar", 1, 6.0);
    let mut proj = ProjectDocument::new_from_mesh(
        "STL Bar Vertical-Wall Synergy",
        ModelEntry::new("m1", "rounded_bar.stl", compute_sha256_hex(&stl)),
        &[em6],
    );
    proj.setups[0].wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27 {
            x: AxisAnchor::Min,
            y: AxisAnchor::Center,
            z: AxisAnchor::Min,
        },
    };
    proj.setups[0].stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(55.0),
        depth_y: ParamLength::from_mm(30.0),
        height_z: ParamLength::from_mm(12.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromBottom {
            bottom_allowance: ParamLength::from_mm(0.0),
        },
    };

    let mut op = Operation::new("op_round_end", "Round STL Bar End", OperationKind::Pocket2D);
    op.tool_id = Some(ToolId("em6_bar".into()));
    op.preset_id = Some("al".into());
    op.selections.push(GeometrySelectionItem::PlanarFace {
        binding: doc.bind_face(cyl_fid).unwrap(),
    });
    op.heights.top = HeightSpec::new(HeightReference::FromSelection, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::FromSelection, 0.0);
    op.passes.multiple_depths = true;
    op.passes.max_stepdown = ParamLength::from_mm(6.0);
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
        p.boundary_mode = PocketBoundaryMode::SelectedPockets;
        p.strategy = PocketStrategyKind::Adaptive(AdaptiveClearingParams {
            optimal_load: ParamLength::from_mm(1.8),
            ..AdaptiveClearingParams::default()
        });
        p.pass_order = PocketPassOrder::Auto;
        p.finish_wall_pass = true;
    }
    proj.setups[0].operations = vec![op];

    let mut cache = ToolpathCache::new(16);
    let batch = generate_project_blocking(&mut proj, &doc, &mut cache, 1);
    assert!(batch.errors.is_empty(), "{:?}", batch.errors);
    let sim = simulate_project_setup(&SetupSimRequest {
        project: &proj,
        setup_idx: 0,
        cad_doc: &doc,
        cad_revision: 1,
        cache: &cache,
        resolution: SimResolution::Standard,
        verify_config: SimVerificationConfig::default(),
        cancel: None,
        engine: SimEngineKind::Heightmap,
        backend_choice: SimComputeBackendChoice::Cpu,
        ..SetupSimRequest::new(&proj, 0, &doc, 1, &cache)
    })
    .unwrap();
    assert_eq!(sim.critical_error_count(), 0, "{:?}", sim.diagnostics);
    for (x, y) in [(53.5, 13.5), (53.5, -13.5), (43.5, 14.8), (43.5, -14.8)] {
        let z = sim.final_stock.sample_stock_z(x, y).unwrap_or(0.0);
        assert!(z <= 0.25, "residual cusp at ({x:.1}, {y:.1}): Z={z:.3}");
    }
    let interior_z = sim.final_stock.sample_stock_z(40.0, 0.0).unwrap();
    assert!(
        interior_z >= 11.85,
        "bar interior gouged: Z={interior_z:.3}"
    );
}

#[test]
fn project_transformed_and_patterned_stl_hole_drilling_e2e() {
    let tris = build_prismatic_plate_triangles();
    let stl = encode_binary_stl("prismatic_plate", &tris);
    let doc =
        load_mesh_cad_document("prismatic_plate.stl", &stl, &MeshImportOptions::default()).unwrap();

    let drill6 = make_drill("dr6_pat", 1, 6.0);
    let mut proj = ProjectDocument::new("Transformed & Patterned STL Holes");
    proj.models = vec![ModelEntry::new(
        "model_1",
        "prismatic_plate.stl",
        compute_sha256_hex(&stl),
    )];
    proj.tools = vec![drill6];
    let mut setup = Setup::new("setup_1", "Rotated Pattern Setup", WorkOffsetSlot::G54);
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
        top_offset_z: ParamLength::from_mm(0.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(20.0),
        round_increment_mm: None,
    };

    // Base placement rotated 90 degrees about Z
    let mut base_placement = SetupPartPlacement::new("model_1");
    base_placement.transform =
        SetupModelTransform::with_euler_deg([0.0, 0.0, 90.0], [0.0, 0.0, 0.0]);
    setup.part_placements = vec![base_placement];
    proj.setups = vec![setup];

    let local_hole6_fid = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder { is_internal: true, radius_mm, .. }
                if (radius_mm * 2.0 - 6.0).abs() < 0.05
            )
        })
        .expect("source STL must detect D=6.0mm blind hole")
        .id;
    let local_hole_binding = doc
        .bind_face_for_model(Some("model_1"), local_hole6_fid)
        .unwrap();

    let mut part_cads: BTreeMap<String, CadDocument> = BTreeMap::new();
    part_cads.insert("model_1".to_string(), doc);

    // Apply 2-column rectangular pattern spaced 80 mm along X (rotated plate is 60mm wide in X!)
    let pitch_x = 80.0;
    let mut session = ProjectSession::new(proj);
    let ctx = QueryContext::empty().with_cad_docs(&part_cads);
    let pat_rep = match session
        .execute_with_context(
            ProjectCommand::ApplyPartPattern {
                setup_idx: 0,
                specs: vec![PartPatternSpec::Rectangular2D {
                    pattern_id: "pat_1".to_string(),
                    source: PartSelector::whole_model("model_1"),
                    count_x: 2,
                    count_y: 1,
                    spacing_x_mm: pitch_x,
                    spacing_y_mm: 0.0,
                    alternating_mirror_x: false,
                }],
                undo_label: None,
            },
            &ctx,
        )
        .expect("rectangular pattern on STL must succeed")
    {
        CommandOutcome::PartPatternApplied { mut reports, .. } => reports.remove(0),
        other => panic!("expected PartPatternApplied, got {other:?}"),
    };
    let mut proj = session.into_document();
    assert_eq!(pat_rep.derived_count, 1);

    let composed = compose_setup_cad_document(&proj, 0, &part_cads)
        .expect("compose_setup_cad_document must preserve segmented STL features across pattern");
    let hole6_faces: Vec<_> = composed
        .doc
        .faces
        .iter()
        .filter(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder { is_internal: true, radius_mm, .. }
                if (radius_mm * 2.0 - 6.0).abs() < 0.05
            )
        })
        .collect();
    assert_eq!(
        hole6_faces.len(),
        2,
        "patterned rotated STL must expose exactly 2 matching D=6.0mm blind holes"
    );

    // Select the single part-local hole binding; compose provenance must expand automatically to both patterned instances!
    let mut op_drill = Operation::new(
        "op_drill_pat",
        "Drill Patterned STL",
        OperationKind::DrillBore,
    );
    op_drill.tool_id = Some(ToolId("dr6_pat".into()));
    op_drill.preset_id = Some("al".into());
    op_drill
        .selections
        .push(GeometrySelectionItem::CylindricalHole {
            binding: local_hole_binding,
        });
    op_drill.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op_drill.heights.bottom = HeightSpec::new(HeightReference::FromSelection, 0.0);
    proj.setups[0].operations = vec![op_drill];

    let mut cache = ToolpathCache::new(16);
    let batch = generate_project_blocking_with_parts(&mut proj, &part_cads, None, &mut cache, 1);
    assert!(batch.errors.is_empty(), "{:?}", batch.errors);
    let tp = &batch.generated[0].2;

    // Collect distinct plunged hole XY centers from the generated drill toolpath
    let mut centers: Vec<DVec2> = Vec::new();
    for seg in &tp.segments_wcs {
        if matches!(
            seg.motion,
            SegmentMotion3D::Linear {
                role: MotionRole::Plunge | MotionRole::Cut,
                ..
            }
        ) && seg.end_wcs.z < 10.0
        {
            let xy = DVec2::new(seg.end_wcs.x, seg.end_wcs.y);
            if !centers.iter().any(|c| c.distance(xy) < 0.1) {
                centers.push(xy);
            }
        }
    }
    centers.sort_by(|a, b| a.x.total_cmp(&b.x));
    assert_eq!(
        centers.len(),
        2,
        "expected 2 drilled hole centers across patterned instances, got {centers:?}"
    );
    assert!(
        ((centers[1].x - centers[0].x) - pitch_x).abs() < 0.05
            && (centers[1].y - centers[0].y).abs() < 0.05,
        "patterned hole centers must be pitched by {pitch_x}mm along X: {centers:?}"
    );

    let sim = simulate_project_setup_with_parts(
        &SetupSimRequest {
            project: &proj,
            setup_idx: 0,
            cad_doc: &composed.doc,
            cad_revision: 1,
            cache: &cache,
            resolution: SimResolution::Standard,
            verify_config: SimVerificationConfig::default(),
            cancel: None,
            engine: SimEngineKind::Heightmap,
            backend_choice: SimComputeBackendChoice::Cpu,
            ..SetupSimRequest::new(&proj, 0, &composed.doc, 1, &cache)
        },
        &part_cads,
    )
    .unwrap();
    assert_eq!(sim.critical_error_count(), 0, "{:?}", sim.diagnostics);
}
