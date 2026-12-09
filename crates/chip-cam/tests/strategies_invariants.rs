#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::atomic::AtomicBool;

use chip_cad::{CadKernel, MonstertruckKernel, SurfaceKind, find_same_diameter_holes};
use chip_cam::{
    BoxAnchor27, CamError, ChamferSourceMode, ChamferTraceMode, ClEvent, ContourCompensation,
    GeometrySelectionItem, HeightReference, HeightSpec, HoleMachiningMode, MotionRole, Operation,
    OperationGenRequest, OperationKind, PocketStrategyKind, SegmentMotion3D, Setup, StockConfig,
    StrategyParams, WcsOriginMode, WorkOffsetSlot, generate_operation_toolpath,
    generate_operation_toolpath_with_rest,
};
use chip_fixtures::sample_cam_torture_block_step;
use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, DVec2, DisplayUnit, ParamLength, approx_eq};
use chip_tools::{CutterGeometry, Tool, default_starter_tool_library};

fn point_to_seg2d_dist(p: DVec2, a: DVec2, b: DVec2) -> f64 {
    let ab = b - a;
    let l2 = ab.length_squared();
    if l2 <= 1e-18 {
        return p.distance(a);
    }
    let t = ((p - a).dot(ab) / l2).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

/// Asserts that no `RapidMove` plunges below `min_safe_rapid_z` (except vertical chip-break/peck
/// retracts/resumes strictly coaxial with a hole center).
fn assert_no_plunge_rapids(
    tp: &chip_cam::GeneratedToolpath,
    min_safe_rapid_z: f64,
    allowed_hole_shafts: &[(DVec2, f64)],
) {
    for seg in &tp.segments_wcs {
        if matches!(seg.motion, SegmentMotion3D::Rapid) && seg.end_wcs.z < min_safe_rapid_z - 1e-3 {
            let end_xy = DVec2::new(seg.end_wcs.x, seg.end_wcs.y);
            let start_xy = DVec2::new(seg.start_wcs.x, seg.start_wcs.y);
            let in_drilled_shaft = start_xy.distance(end_xy) <= 1e-4
                && allowed_hole_shafts
                    .iter()
                    .any(|&(c, min_z)| end_xy.distance(c) <= 1e-3 && seg.end_wcs.z >= min_z - 1e-3);
            assert!(
                in_drilled_shaft,
                "UNSAFE G0 RAPID below feed/retract plane ({min_safe_rapid_z:.3} mm): {:?} -> {:?}",
                seg.start_wcs, seg.end_wcs
            );
        }
    }
}

fn torture_block_setup() -> (chip_cad::CadDocument, Setup, chip_cam::ResolvedSetup) {
    let step = sample_cam_torture_block_step().unwrap();
    let doc = MonstertruckKernel
        .load_step_bytes(
            "torture_block.step",
            step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .unwrap();

    // Anchor WCS at Model Bottom-Front-Left (0, 0, 0) so WCS coordinates match exact CAD coordinates:
    // Model Z ∈ [0..22], Stock Top Z = 23.0 mm (1 mm top facing stock), Stock XY = [-1..101] x [-1..81].
    let mut setup = Setup::new("setup_1", "Torture Block Op 1", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::BOTTOM_FRONT_LEFT,
    };
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(1.0),
        side_neg_x: ParamLength::from_mm(1.0),
        side_pos_y: ParamLength::from_mm(1.0),
        side_neg_y: ParamLength::from_mm(1.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(1.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(12.0),
        round_increment_mm: None,
    };
    let resolved = setup.resolve(&doc, DisplayUnit::Millimeter).unwrap();
    (doc, setup, resolved)
}

fn find_upward_plane_z(doc: &chip_cad::CadDocument, z: f64, min_area: f64) -> chip_cad::FaceId {
    doc.faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { origin_mm, normal }
                if normal.z > 0.99 && approx_eq(origin_mm.z, z, 1e-2) && f.area_mm2 >= min_area
            )
        })
        .unwrap()
        .id
}

fn gen_op_simple(
    doc: &chip_cad::CadDocument,
    resolved: &chip_cam::ResolvedSetup,
    op: &Operation,
    tool: &Tool,
    is_first: bool,
) -> chip_cam::GeneratedToolpath {
    let cancel = AtomicBool::new(false);
    generate_operation_toolpath_with_rest(&OperationGenRequest {
        doc,
        sketches: &[],
        setup: resolved,
        op,
        tool,
        clearing_tool: None,
        display_unit: DisplayUnit::Millimeter,
        is_first_tool_in_setup: is_first,
        upstream_rest: &[],
        carryover_stock: None,
        fixtures: &[],
        shared_avoid_regions: &[],
        cancel: &cancel,
    })
    .unwrap()
}

struct FlatToolSpec<'a> {
    id: &'a str,
    tool_number: u32,
    diameter_mm: f64,
    flute_length_mm: f64,
    stickout_length_mm: f64,
    stepdown_mm: f64,
    stepover_mm: f64,
    surface_speed_m_min: f64,
    chipload_mm_tooth: f64,
}

fn make_flat_endmill(spec: FlatToolSpec<'_>) -> Tool {
    use chip_tools::{
        CoolantMode, CuttingPreset, SpindleDirection, SurfaceSpeedPresetSpec, ToolId,
    };
    Tool {
        id: ToolId(spec.id.to_string()),
        tool_number: spec.tool_number,
        length_offset_number: spec.tool_number,
        diameter_offset_number: spec.tool_number,
        name: format!("{}mm 3FL Flat", spec.diameter_mm),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::AirBlast,
        stickout_length_mm: spec.stickout_length_mm,
        geometry: CutterGeometry::FlatEndmill {
            diameter_mm: spec.diameter_mm,
            flute_length_mm: spec.flute_length_mm,
            overall_length_mm: spec.stickout_length_mm + 30.0,
            shank_diameter_mm: spec.diameter_mm,
            flutes: 3,
        },
        presets: vec![CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "al",
            name: "Al 6061",
            material: "Al 6061",
            diameter_mm: spec.diameter_mm,
            flutes: 3,
            surface_speed_m_min: spec.surface_speed_m_min,
            chipload_mm_tooth: spec.chipload_mm_tooth,
            default_stepdown_mm: spec.stepdown_mm,
            default_stepover_mm: spec.stepover_mm,
            coolant_override: None,
        })],
    }
}

fn make_rough_10mm_tool() -> Tool {
    make_flat_endmill(FlatToolSpec {
        id: "t10_rough",
        tool_number: 10,
        diameter_mm: 10.0,
        flute_length_mm: 22.0,
        stickout_length_mm: 28.0,
        stepdown_mm: 10.0,
        stepover_mm: 2.0,
        surface_speed_m_min: 260.0,
        chipload_mm_tooth: 0.05,
    })
}

fn make_rest_3mm_tool() -> Tool {
    make_flat_endmill(FlatToolSpec {
        id: "t8_rest_3mm",
        tool_number: 8,
        diameter_mm: 3.0,
        flute_length_mm: 12.0,
        stickout_length_mm: 18.0,
        stepdown_mm: 4.5,
        stepover_mm: 0.6,
        surface_speed_m_min: 200.0,
        chipload_mm_tooth: 0.02,
    })
}

#[test]
fn drill_tsp_orders_scrambled_holes_monotonically() {
    let (doc, _, resolved_setup) = torture_block_setup();
    let lib = default_starter_tool_library();
    let mut drill_6mm = lib
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::TwistDrill { .. }))
        .unwrap()
        .clone();
    if let CutterGeometry::TwistDrill { diameter_mm, .. } = &mut drill_6mm.geometry {
        *diameter_mm = 6.0;
    }

    let r3_seed = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder {
                    radius_mm,
                    is_internal: true,
                    ..
                } if approx_eq(radius_mm, 3.0, 1e-3)
            )
        })
        .unwrap()
        .id;
    let mut hole_fids = find_same_diameter_holes(&doc, r3_seed, 1e-3, 1e-3);
    hole_fids.swap(0, 4); // Intentionally scramble selection order for Nearest-Neighbor + 2-Opt

    let mut op_drill = Operation::new("op_drill", "4x M6 Clearance", OperationKind::DrillBore);
    op_drill.tool_id = Some(drill_6mm.id.clone());
    op_drill.selections = hole_fids
        .into_iter()
        .map(|fid| GeometrySelectionItem::CylindricalHole {
            binding: doc.bind_face(fid).unwrap(),
        })
        .collect();

    let cancel = AtomicBool::new(false);
    let tp_drill = generate_operation_toolpath(
        &doc,
        &resolved_setup,
        &op_drill,
        &drill_6mm,
        DisplayUnit::Millimeter,
        true,
        &cancel,
    )
    .unwrap();
    assert_eq!(tp_drill.stats.drill_cycle_count, 4);
    let drill_centers: Vec<(DVec2, f64)> = tp_drill
        .events
        .iter()
        .filter_map(|ev| match ev {
            ClEvent::DrillCycle { bottom_wcs, .. } => {
                Some((DVec2::new(bottom_wcs.x, bottom_wcs.y), bottom_wcs.z))
            }
            _ => None,
        })
        .collect();
    assert_no_plunge_rapids(&tp_drill, 15.0, &drill_centers);
    // Verify monotonic Y path ordering along X = 88 (`14 -> 32 -> 48 -> 66` or reverse)
    let ys: Vec<f64> = drill_centers.iter().map(|(c, _)| c.y).collect();
    let monotonic_up = ys.windows(2).all(|w| w[1] > w[0]);
    let monotonic_dn = ys.windows(2).all(|w| w[1] < w[0]);
    assert!(
        monotonic_up || monotonic_dn,
        "hole TSP sorter failed to eliminate zig-zag rapids: {ys:?}"
    );
}

#[test]
fn helical_bore_clears_wide_counterbore_without_wall_gouge_or_center_pin() {
    // Wide Ø18.0 mm blind counterbore (`hole_d > 2 * tool_d`) with Ø6 mm flat endmill
    let (doc, _, resolved_setup) = torture_block_setup();
    let lib = default_starter_tool_library();
    let flat_6mm = &lib.tools[0];
    let r9_bore = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder {
                    radius_mm,
                    is_internal: true,
                    ..
                } if approx_eq(radius_mm, 9.0, 1e-3)
            )
        })
        .unwrap()
        .id;

    let mut op_bore = Operation::new("op_bore", "Ø18mm Counterbore", OperationKind::DrillBore);
    op_bore.tool_id = Some(flat_6mm.id.clone());
    op_bore.selections = vec![GeometrySelectionItem::CylindricalHole {
        binding: doc.bind_face(r9_bore).unwrap(),
    }];
    if let StrategyParams::DrillBore(p) = op_bore.strategy_mut() {
        p.mode = HoleMachiningMode::HelicalBore;
        p.bore_spring_pass = true;
    }

    let cancel = AtomicBool::new(false);
    let tp_bore = generate_operation_toolpath(
        &doc,
        &resolved_setup,
        &op_bore,
        flat_6mm,
        DisplayUnit::Millimeter,
        true,
        &cancel,
    )
    .unwrap();
    assert_no_plunge_rapids(&tp_bore, 21.0, &[]);
    assert!(tp_bore.stats.arc_move_count >= 12);

    // Verify ZERO bore wall gouge (`dist(tool_xy, (60, 22)) <= 6.01 mm`) AND 100% floor clearing (zero center pin!)
    let bore_center = DVec2::new(60.0, 22.0);
    let mut bore_bottom_samples: Vec<DVec2> = Vec::new();
    for seg in &tp_bore.segments_wcs {
        if !matches!(seg.motion, SegmentMotion3D::Rapid) {
            for k in 0..=8 {
                let pt = seg.sample_point(f64::from(k) / 8.0);
                if pt.z < 20.0 {
                    let r_xy = DVec2::new(pt.x, pt.y).distance(bore_center);
                    assert!(
                        r_xy <= 6.01,
                        "Helical bore gouged Ø18mm wall: tool center radius {r_xy:.4} > 6.0 mm"
                    );
                }
                if (pt.z - 10.0).abs() <= 1e-3 {
                    bore_bottom_samples.push(DVec2::new(pt.x, pt.y));
                }
            }
        }
    }
    for r_probe in [0.0, 1.5, 3.0, 4.5, 6.0, 7.5, 8.8] {
        let probe = bore_center + DVec2::new(r_probe, 0.0);
        let min_d = bore_bottom_samples
            .iter()
            .map(|&s| s.distance(probe))
            .fold(f64::INFINITY, f64::min);
        assert!(
            min_d <= 3.05,
            "Uncut pin/ring left in Ø18mm bore at radius {r_probe} mm (nearest tool center {min_d:.3} mm > 3.0 mm)"
        );
    }
}

#[test]
fn pocket2d_with_internal_island_preserves_boss_and_clears_floor() {
    // Closed pocket [12..46] x [16..64], Z=12..20, with Ø10mm raised island at (29, 40)
    let (doc, _, resolved_setup) = torture_block_setup();
    let lib = default_starter_tool_library();
    let flat_6mm = &lib.tools[0];
    let island_pkt_floor = find_upward_plane_z(&doc, 12.0, 0.0);
    let cancel = AtomicBool::new(false);

    for strat_kind in [
        PocketStrategyKind::ContourParallel,
        PocketStrategyKind::ZigZag {
            pass_angle_deg: 0.0,
        },
        PocketStrategyKind::Adaptive(chip_cam::AdaptiveClearingParams::default()),
    ] {
        let mut op_pkt = Operation::new("op_pkt", "Island Cavity", OperationKind::Pocket2D);
        op_pkt.tool_id = Some(flat_6mm.id.clone());
        op_pkt.selections = vec![GeometrySelectionItem::PlanarFace {
            binding: doc.bind_face(island_pkt_floor).unwrap(),
        }];
        if let StrategyParams::Pocket2D(p) = op_pkt.strategy_mut() {
            p.strategy = strat_kind.clone();
        }

        let tp_pkt = generate_operation_toolpath(
            &doc,
            &resolved_setup,
            &op_pkt,
            flat_6mm,
            DisplayUnit::Millimeter,
            true,
            &cancel,
        )
        .unwrap();
        assert_no_plunge_rapids(&tp_pkt, 21.0, &[]);
        assert!(
            tp_pkt.stats.arc_move_count >= 4,
            "Pocket with circular island must preserve true ArcMoves"
        );

        let island_c = DVec2::new(29.0, 40.0);
        let mut floor_segs: Vec<(DVec2, DVec2)> = Vec::new();
        for seg in &tp_pkt.segments_wcs {
            if !matches!(seg.motion, SegmentMotion3D::Rapid) {
                for k in 0..8 {
                    let p0 = seg.sample_point(f64::from(k) / 8.0);
                    let p1 = seg.sample_point(f64::from(k + 1) / 8.0);
                    if p0.z < 19.99 || p1.z < 19.99 {
                        for p in [p0, p1] {
                            let xy = DVec2::new(p.x, p.y);
                            assert!(
                                xy.x >= 14.98 && xy.x <= 43.02 && xy.y >= 18.98 && xy.y <= 61.02,
                                "Pocket outer wall gouge by {strat_kind:?} at {xy:?}"
                            );
                            let d_isl = xy.distance(island_c);
                            assert!(
                                d_isl >= 7.98,
                                "Pocket gouged raised Ø10mm island boss ({strat_kind:?}): tool dist {d_isl:.4} < 8.0 mm"
                            );
                        }
                    }
                    if (p0.z - 12.0).abs() <= 1e-3 && (p1.z - 12.0).abs() <= 1e-3 {
                        floor_segs.push((DVec2::new(p0.x, p0.y), DVec2::new(p1.x, p1.y)));
                    }
                }
            }
        }

        for ix in 0..=10 {
            let x = 15.5 + 27.0 * (f64::from(ix) / 10.0);
            for iy in 0..=12 {
                let y = 19.5 + 41.0 * (f64::from(iy) / 12.0);
                let pt = DVec2::new(x, y);
                if pt.distance(island_c) < 8.5 {
                    continue;
                }
                let min_d = floor_segs
                    .iter()
                    .map(|&(a, b)| point_to_seg2d_dist(pt, a, b))
                    .fold(f64::INFINITY, f64::min);
                assert!(
                    min_d <= 3.08,
                    "Uncut pocket floor sliver ({strat_kind:?}) at {pt:?}: nearest tool pass {min_d:.3} mm > 3.0 mm"
                );
            }
        }
    }
}

#[test]
fn pocket2d_open_shoulder_plunges_outside_stock_and_protects_wall() {
    // 3-open-side shoulder pocket [76..100] x [0..80] at Z = 14.0 mm
    let (doc, _, resolved_setup) = torture_block_setup();
    let lib = default_starter_tool_library();
    let flat_6mm = &lib.tools[0];
    let open_step_floor = find_upward_plane_z(&doc, 14.0, 0.0);

    let mut op_open_pkt = Operation::new("op_open_step", "Open Shoulder", OperationKind::Pocket2D);
    op_open_pkt.tool_id = Some(flat_6mm.id.clone());
    op_open_pkt.selections = vec![GeometrySelectionItem::PlanarFace {
        binding: doc.bind_face(open_step_floor).unwrap(),
    }];
    let cancel = AtomicBool::new(false);
    let tp_open = generate_operation_toolpath(
        &doc,
        &resolved_setup,
        &op_open_pkt,
        flat_6mm,
        DisplayUnit::Millimeter,
        true,
        &cancel,
    )
    .unwrap();
    assert_no_plunge_rapids(&tp_open, 21.0, &[]);

    let first_plunge = tp_open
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
        .unwrap();
    let fp_xy = DVec2::new(first_plunge.end_wcs.x, first_plunge.end_wcs.y);
    assert!(
        fp_xy.x > 100.1 || fp_xy.y < -0.1 || fp_xy.y > 80.1,
        "Open-edge step pocket should plunge in air outside stock boundary, got {fp_xy:?}"
    );
    for seg in &tp_open.segments_wcs {
        if !matches!(seg.motion, SegmentMotion3D::Rapid) {
            for k in 0..=4 {
                let p = seg.sample_point(f64::from(k) / 4.0);
                if p.z < 19.99 {
                    assert!(
                        p.x >= 78.95,
                        "Open-edge step pocket gouged rising X=76 wall: tool X = {:.4} < 79.0",
                        p.x
                    );
                }
            }
        }
    }
}

#[test]
fn chamfer_rejects_floor_gouge_and_traces_modeled_45deg_bevel_flush() {
    let (doc, _, resolved_setup) = torture_block_setup();
    let lib = default_starter_tool_library();
    let mut big_chamfer = lib
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::ChamferMill { .. }))
        .unwrap()
        .clone();
    if let CutterGeometry::ChamferMill { diameter_mm, .. } = &mut big_chamfer.geometry {
        *diameter_mm = 16.0;
    }
    let cancel = AtomicBool::new(false);

    // 1. SharpEdge excessive tip_offset (5.8 mm -> tip Z = 13.7 mm < 14.0 mm step floor) -> ChamferTipCollision!
    let step_top_edge = doc
        .edges
        .iter()
        .find(|e| {
            approx_eq(e.aabb_mm.min.z, 20.0, 1e-2)
                && approx_eq(e.aabb_mm.max.z, 20.0, 1e-2)
                && approx_eq(e.aabb_mm.min.x, 76.0, 1e-2)
                && approx_eq(e.aabb_mm.max.x, 76.0, 1e-2)
        })
        .unwrap()
        .id;
    let mut op_chamf_bad =
        Operation::new("op_chamf", "Step Edge Chamfer", OperationKind::ChamferTrace);
    op_chamf_bad.tool_id = Some(big_chamfer.id.clone());
    op_chamf_bad.selections = vec![GeometrySelectionItem::OpenChain {
        body_id: doc.bodies[0].id,
        start_edge: doc.bind_edge(step_top_edge).unwrap(),
        end_edge: doc.bind_edge(step_top_edge).unwrap(),
        resolved_edges: vec![chip_cad::OrientedEdgeUse {
            edge_id: step_top_edge,
            forward: true,
        }],
        reverse: false,
        side_flip: true,
    }];
    if let StrategyParams::ChamferTrace(p) = op_chamf_bad.strategy_mut() {
        p.mode = ChamferTraceMode::EdgeChamfer;
        p.chamfer_source = ChamferSourceMode::SharpEdge {
            width: ParamLength::from_mm(0.5),
        };
        p.tip_offset = ParamLength::from_mm(5.8);
    }
    let err = generate_operation_toolpath(
        &doc,
        &resolved_setup,
        &op_chamf_bad,
        &big_chamfer,
        DisplayUnit::Millimeter,
        true,
        &cancel,
    )
    .unwrap_err();
    assert!(
        matches!(err, CamError::ChamferTipCollision { .. }),
        "expected ChamferTipCollision against Z=14 step floor, got {err:?}"
    );

    // 2. Modeled 45° x 2.0 mm chamfer face on the Z=20..22 boss pad:
    //    tip_offset = 0.6 mm gouges Z=20 plateau floor -> rejected; tip_offset = 0.0 traces flush at Z=20.0!
    let modeled_bevel_face = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { normal, .. }
                if approx_eq(normal.z, std::f64::consts::FRAC_1_SQRT_2, 1e-2)
            )
        })
        .unwrap()
        .id;
    let mut op_mod_chamf = Operation::new(
        "op_mod_chamf",
        "Modeled Boss Chamfer",
        OperationKind::ChamferTrace,
    );
    op_mod_chamf.tool_id = Some(big_chamfer.id.clone());
    op_mod_chamf.selections = vec![GeometrySelectionItem::PlanarFace {
        binding: doc.bind_face(modeled_bevel_face).unwrap(),
    }];
    if let StrategyParams::ChamferTrace(p) = op_mod_chamf.strategy_mut() {
        p.chamfer_source = ChamferSourceMode::ModeledFace;
        p.tip_offset = ParamLength::from_mm(0.6);
    }
    let gouge_err = generate_operation_toolpath(
        &doc,
        &resolved_setup,
        &op_mod_chamf,
        &big_chamfer,
        DisplayUnit::Millimeter,
        false,
        &cancel,
    )
    .unwrap_err();
    assert!(matches!(gouge_err, CamError::ChamferTipCollision { .. }));

    if let StrategyParams::ChamferTrace(p) = op_mod_chamf.strategy_mut() {
        p.tip_offset = ParamLength::from_mm(0.0);
    }
    let tp_mod_chamf = generate_operation_toolpath(
        &doc,
        &resolved_setup,
        &op_mod_chamf,
        &big_chamfer,
        DisplayUnit::Millimeter,
        false,
        &cancel,
    )
    .unwrap();
    assert!(approx_eq(tp_mod_chamf.stats.bounds_wcs.min.z, 20.0, 2e-2));
}

#[test]
fn torture_block_multi_op_step_heightmap_oracle() {
    let (doc, setup, resolved_setup) = torture_block_setup();
    let lib = default_starter_tool_library();
    let flat_6mm = &lib.tools[0];
    let face_mill_38mm = lib
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::FaceMill { .. }))
        .unwrap();
    let mut big_chamfer = lib
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::ChamferMill { .. }))
        .unwrap()
        .clone();
    if let CutterGeometry::ChamferMill { diameter_mm, .. } = &mut big_chamfer.geometry {
        *diameter_mm = 16.0;
    }
    let mut drill_6mm = lib
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::TwistDrill { .. }))
        .unwrap()
        .clone();
    if let CutterGeometry::TwistDrill { diameter_mm, .. } = &mut drill_6mm.geometry {
        *diameter_mm = 6.0;
    }

    let mut op_face = Operation::new("op_face", "Face Stock Top", OperationKind::Facing);
    op_face.tool_id = Some(face_mill_38mm.id.clone());
    let tp_face = gen_op_simple(&doc, &resolved_setup, &op_face, face_mill_38mm, true);

    let plateau_z20_face = find_upward_plane_z(&doc, 20.0, 1500.0);
    let mut op_plateau = Operation::new(
        "op_plateau",
        "Plateau Deck Around Boss",
        OperationKind::Pocket2D,
    );
    op_plateau.tool_id = Some(flat_6mm.id.clone());
    op_plateau.selections = vec![GeometrySelectionItem::PlanarFace {
        binding: doc.bind_face(plateau_z20_face).unwrap(),
    }];
    let tp_plateau = gen_op_simple(&doc, &resolved_setup, &op_plateau, flat_6mm, false);

    let open_step_floor = find_upward_plane_z(&doc, 14.0, 0.0);
    let mut op_open_pkt = Operation::new("op_open_step", "Open Shoulder", OperationKind::Pocket2D);
    op_open_pkt.tool_id = Some(flat_6mm.id.clone());
    op_open_pkt.selections = vec![GeometrySelectionItem::PlanarFace {
        binding: doc.bind_face(open_step_floor).unwrap(),
    }];
    let tp_open = gen_op_simple(&doc, &resolved_setup, &op_open_pkt, flat_6mm, false);

    let island_pkt_floor = find_upward_plane_z(&doc, 12.0, 0.0);
    let mut op_pkt_sim = Operation::new("op_pkt_sim", "Island Cavity", OperationKind::Pocket2D);
    op_pkt_sim.tool_id = Some(flat_6mm.id.clone());
    op_pkt_sim.selections = vec![GeometrySelectionItem::PlanarFace {
        binding: doc.bind_face(island_pkt_floor).unwrap(),
    }];
    let tp_pkt_sim = gen_op_simple(&doc, &resolved_setup, &op_pkt_sim, flat_6mm, false);

    let r9_bore = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder { radius_mm, is_internal: true, .. }
                if approx_eq(radius_mm, 9.0, 1e-3)
            )
        })
        .unwrap()
        .id;
    let mut op_bore = Operation::new("op_bore", "Ø18mm Counterbore", OperationKind::DrillBore);
    op_bore.tool_id = Some(flat_6mm.id.clone());
    op_bore.selections = vec![GeometrySelectionItem::CylindricalHole {
        binding: doc.bind_face(r9_bore).unwrap(),
    }];
    if let StrategyParams::DrillBore(p) = op_bore.strategy_mut() {
        p.mode = HoleMachiningMode::HelicalBore;
        p.bore_spring_pass = true;
    }
    let tp_bore = gen_op_simple(&doc, &resolved_setup, &op_bore, flat_6mm, false);

    let r3_seed = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder { radius_mm, is_internal: true, .. }
                if approx_eq(radius_mm, 3.0, 1e-3)
            )
        })
        .unwrap()
        .id;
    let mut op_drill = Operation::new("op_drill", "4x M6 Clearance", OperationKind::DrillBore);
    op_drill.tool_id = Some(drill_6mm.id.clone());
    op_drill.selections = find_same_diameter_holes(&doc, r3_seed, 1e-3, 1e-3)
        .into_iter()
        .map(|fid| GeometrySelectionItem::CylindricalHole {
            binding: doc.bind_face(fid).unwrap(),
        })
        .collect();
    let tp_drill = gen_op_simple(&doc, &resolved_setup, &op_drill, &drill_6mm, false);

    let modeled_bevel_face = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { normal, .. }
                if approx_eq(normal.z, std::f64::consts::FRAC_1_SQRT_2, 1e-2)
            )
        })
        .unwrap()
        .id;
    let mut op_mod_chamf = Operation::new(
        "op_mod_chamf",
        "Modeled Boss Chamfer",
        OperationKind::ChamferTrace,
    );
    op_mod_chamf.tool_id = Some(big_chamfer.id.clone());
    op_mod_chamf.selections = vec![GeometrySelectionItem::PlanarFace {
        binding: doc.bind_face(modeled_bevel_face).unwrap(),
    }];
    if let StrategyParams::ChamferTrace(p) = op_mod_chamf.strategy_mut() {
        p.chamfer_source = ChamferSourceMode::ModeledFace;
        p.tip_offset = ParamLength::from_mm(0.0);
    }
    let tp_mod_chamf = gen_op_simple(&doc, &resolved_setup, &op_mod_chamf, &big_chamfer, false);

    let sim_ops = [
        chip_sim::SimOperationInput::from_operation(&op_face, face_mill_38mm, &tp_face),
        chip_sim::SimOperationInput::from_operation(&op_plateau, flat_6mm, &tp_plateau),
        chip_sim::SimOperationInput::from_operation(&op_open_pkt, flat_6mm, &tp_open),
        chip_sim::SimOperationInput::from_operation(&op_pkt_sim, flat_6mm, &tp_pkt_sim),
        chip_sim::SimOperationInput::from_operation(&op_bore, flat_6mm, &tp_bore),
        chip_sim::SimOperationInput::from_operation(&op_drill, &drill_6mm, &tp_drill),
        chip_sim::SimOperationInput::from_operation(&op_mod_chamf, &big_chamfer, &tp_mod_chamf),
    ];

    let sim_res = chip_sim::run_setup_simulation(&chip_sim::SetupSimulationInput {
        doc: &doc,
        setup: &resolved_setup,
        target_bodies: &setup.target_bodies,
        fixtures: &[],
        operations: &sim_ops,
        resolution: chip_sim::SimResolution::Fine,
        kinematics: chip_sim::MachineKinematicsConfig::default(),
        verify_config: chip_sim::SimVerificationConfig::default(),
        initial_stock: None,
        initial_raw_volume_mm3: None,
        carried_over_from_setup: None,
        cancel: None,
        ..chip_sim::SetupSimulationInput::new(&doc, &resolved_setup, &[])
    })
    .unwrap();

    assert_eq!(
        sim_res.critical_error_count(),
        0,
        "Expected ZERO critical rapid crashes, target gouges, or holder collisions across torture block operations, got: {:#?}",
        sim_res.diagnostics
    );

    let z_pkt_floor = sim_res.final_stock.sample_stock_z(20.0, 25.0).unwrap();
    assert!(
        approx_eq(z_pkt_floor, 12.0, 0.02),
        "Island pocket floor should be at Z = 12.00 mm, got {z_pkt_floor:.4}"
    );
    let z_island_top = sim_res.final_stock.sample_stock_z(29.0, 40.0).unwrap();
    assert!(
        approx_eq(z_island_top, 20.0, 0.02),
        "Central Ø10mm island boss top should remain at Z = 20.00 mm, got {z_island_top:.4}"
    );
    let z_bore_floor = sim_res.final_stock.sample_stock_z(60.0, 22.0).unwrap();
    assert!(
        approx_eq(z_bore_floor, 10.0, 0.02),
        "Ø18mm counterbore floor should be at Z = 10.00 mm, got {z_bore_floor:.4}"
    );
    assert!(
        sim_res.final_stock.sample_stock_z(88.0, 14.0).is_none(),
        "Through-hole center (88, 14) must be completely drilled through Z=0!"
    );
    let z_boss_pad = sim_res.final_stock.sample_stock_z(60.0, 58.0).unwrap();
    assert!(
        approx_eq(z_boss_pad, 22.0, 0.02),
        "Chamfered boss pad top should be at Z = 22.00 mm, got {z_boss_pad:.4}"
    );
}

#[test]
fn adaptive2d_applies_chip_thinning_feed_boost_at_low_radial_engagement() {
    let (doc, _, resolved_setup) = torture_block_setup();
    let tool_10mm = make_rough_10mm_tool();
    let island_pkt_floor = find_upward_plane_z(&doc, 12.0, 0.0);

    let mut op_rough_10 = Operation::new_adaptive_2d("op_rough_10", "Island Ø10mm Adaptive");
    op_rough_10.tool_id = Some(tool_10mm.id.clone());
    op_rough_10.selections = vec![GeometrySelectionItem::PlanarFace {
        binding: doc.bind_face(island_pkt_floor).unwrap(),
    }];
    let tp_rough_10 = gen_op_simple(&doc, &resolved_setup, &op_rough_10, &tool_10mm, true);

    // Radial chip-thinning at `ae = 0.2 * D` boosts feedrate ~1.25x above nominal
    let nom_feed_10 = op_rough_10
        .effective_cutting_params(&tool_10mm)
        .cutting_feed_mm_min;
    let has_boosted_cut = tp_rough_10.segments_wcs.iter().any(|s| {
        matches!(
            s.motion,
            SegmentMotion3D::Linear { feed_mm_min, role: MotionRole::Cut }
            | SegmentMotion3D::Arc { feed_mm_min, role: MotionRole::Cut, .. }
            if feed_mm_min > nom_feed_10 * 1.20
        )
    });
    assert!(
        has_boosted_cut,
        "2D Adaptive with auto_chip_thinning must apply ~1.25x feedrate compensation at ae = 0.20 * D"
    );
}

#[test]
fn contour2d_rest_from_previous_tool_isolates_uncut_corners() {
    use chip_cam::{RestMachiningConfig, RestMachiningMode};

    let (doc, _, resolved_setup) = torture_block_setup();
    let tool_3mm = make_rest_3mm_tool();
    let island_pkt_floor = find_upward_plane_z(&doc, 12.0, 0.0);
    let pkt_outer_loop = doc.face(island_pkt_floor).unwrap().outer_loop.unwrap();

    let mut op_cnt_full =
        Operation::new("op_cnt_full", "Full Ø3mm Contour", OperationKind::Contour2D);
    op_cnt_full.tool_id = Some(tool_3mm.id.clone());
    op_cnt_full.selections = vec![GeometrySelectionItem::ClosedLoop {
        binding: doc.bind_loop(pkt_outer_loop).unwrap(),
        reverse: true,
        side_flip: false,
    }];
    if let StrategyParams::Contour2D(cp) = op_cnt_full.strategy_mut() {
        cp.compensation = ContourCompensation::LeftClimb;
    }
    let tp_cnt_full = gen_op_simple(&doc, &resolved_setup, &op_cnt_full, &tool_3mm, true);

    let mut op_cnt_rest = op_cnt_full;
    op_cnt_rest.passes.rest_machining = RestMachiningConfig {
        mode: RestMachiningMode::FromPreviousTool {
            prev_tool_diameter: ParamLength::from_mm(10.0),
            prev_stock_to_leave: ParamLength::from_mm(0.0),
        },
        rest_overlap: ParamLength::from_mm(0.30),
        min_rest_thickness: ParamLength::from_mm(0.05),
    };
    let tp_cnt_rest = gen_op_simple(&doc, &resolved_setup, &op_cnt_rest, &tool_3mm, false);

    let cut_only_len = |tp: &chip_cam::GeneratedToolpath| -> f64 {
        tp.segments_wcs
            .iter()
            .filter(|s| {
                matches!(
                    s.motion,
                    SegmentMotion3D::Linear {
                        role: MotionRole::Cut | MotionRole::FinishCut,
                        ..
                    } | SegmentMotion3D::Arc {
                        role: MotionRole::Cut | MotionRole::FinishCut,
                        ..
                    }
                )
            })
            .map(|s| s.start_wcs.distance(s.end_wcs))
            .sum()
    };
    let full_cut_len = cut_only_len(&tp_cnt_full);
    let rest_cut_len = cut_only_len(&tp_cnt_rest);
    assert!(
        rest_cut_len < 0.30 * full_cut_len,
        "2D Contour Rest active wall cut distance ({rest_cut_len:.1} mm) must be < 30% of full contour ({full_cut_len:.1} mm)"
    );
    assert!(
        tp_cnt_rest.stats.cutting_distance_mm < 0.50 * tp_cnt_full.stats.cutting_distance_mm,
        "2D Contour Rest total feed distance ({:.1} mm) must be < 50% of full contour ({:.1} mm)",
        tp_cnt_rest.stats.cutting_distance_mm,
        tp_cnt_full.stats.cutting_distance_mm,
    );
}

#[test]
fn adaptive2d_rest_clears_tight_corner_while_preserving_island_in_fine_heightmap_sim() {
    use std::sync::Arc;

    use chip_cam::{RestMachiningConfig, RestMachiningMode, UpstreamSweptInput};

    let (doc, setup, resolved_setup) = torture_block_setup();
    let starter = default_starter_tool_library();
    let face_mill_38mm = starter
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::FaceMill { .. }))
        .unwrap();
    let flat_6mm = &starter.tools[0];
    let tool_10mm = make_rough_10mm_tool();
    let tool_3mm = make_rest_3mm_tool();
    let cancel = AtomicBool::new(false);

    let mut op_face = Operation::new("op_face", "Face Top", OperationKind::Facing);
    op_face.tool_id = Some(face_mill_38mm.id.clone());
    let tp_face = gen_op_simple(&doc, &resolved_setup, &op_face, face_mill_38mm, true);

    let plateau_face = find_upward_plane_z(&doc, 20.0, 1500.0);
    let mut op_plat = Operation::new_adaptive_2d("op_plat", "Plateau Adaptive");
    op_plat.tool_id = Some(flat_6mm.id.clone());
    op_plat.selections = vec![GeometrySelectionItem::PlanarFace {
        binding: doc.bind_face(plateau_face).unwrap(),
    }];
    let tp_plat = gen_op_simple(&doc, &resolved_setup, &op_plat, flat_6mm, false);

    let island_pkt_floor = find_upward_plane_z(&doc, 12.0, 0.0);
    let pkt_binding = doc.bind_face(island_pkt_floor).unwrap();

    let mut op_rough_10 = Operation::new_adaptive_2d("op_rough_10", "Island Ø10mm Adaptive");
    op_rough_10.tool_id = Some(tool_10mm.id.clone());
    op_rough_10.selections = vec![GeometrySelectionItem::PlanarFace {
        binding: pkt_binding.clone(),
    }];
    let tp_rough_10 = Arc::new(gen_op_simple(
        &doc,
        &resolved_setup,
        &op_rough_10,
        &tool_10mm,
        false,
    ));

    let mut op_full_3 = Operation::new_adaptive_2d("op_full_3", "Full Ø3mm Adaptive");
    op_full_3.tool_id = Some(tool_3mm.id.clone());
    op_full_3.selections = vec![GeometrySelectionItem::PlanarFace {
        binding: pkt_binding.clone(),
    }];
    let tp_full_3 = gen_op_simple(&doc, &resolved_setup, &op_full_3, &tool_3mm, false);

    let mut op_rest_3 = Operation::new_adaptive_2d("op_rest_3", "Rest Ø3mm Adaptive");
    op_rest_3.tool_id = Some(tool_3mm.id.clone());
    op_rest_3.selections = vec![GeometrySelectionItem::PlanarFace {
        binding: pkt_binding,
    }];
    op_rest_3.passes.rest_machining = RestMachiningConfig {
        mode: RestMachiningMode::FromPrecedingOperations {
            source_op_ids: vec!["op_rough_10".to_string()],
        },
        rest_overlap: ParamLength::from_mm(0.25),
        min_rest_thickness: ParamLength::from_mm(0.06),
    };
    let upstream = [UpstreamSweptInput {
        op_id: "op_rough_10".to_string(),
        tool_diameter_mm: 10.0,
        corner_radius_mm: 0.0,
        toolpath: Arc::clone(&tp_rough_10),
        indexed_angle_deg: None,
        is_rotary_native: false,
    }];
    let tp_rest_3 = generate_operation_toolpath_with_rest(&OperationGenRequest {
        doc: &doc,
        sketches: &[],
        setup: &resolved_setup,
        op: &op_rest_3,
        tool: &tool_3mm,
        clearing_tool: None,
        display_unit: DisplayUnit::Millimeter,
        is_first_tool_in_setup: false,
        upstream_rest: &upstream,
        carryover_stock: None,
        fixtures: &[],
        shared_avoid_regions: &[],
        cancel: &cancel,
    })
    .unwrap();
    assert!(
        tp_rest_3.stats.cutting_distance_mm < 0.35 * tp_full_3.stats.cutting_distance_mm,
        "Rest Machining cutting distance ({:.1} mm) must be < 35% of full Ø3mm clear ({:.1} mm)",
        tp_rest_3.stats.cutting_distance_mm,
        tp_full_3.stats.cutting_distance_mm,
    );

    // Fine Heightmap oracle: corner (13.0, 17.0) is uncut (~20mm) after Ø10mm rougher,
    // cleared to Z=12.00 after Ø3mm Rest, while Ø10mm island boss at (29, 40) stays intact at Z=20.00!
    let sim_before = chip_sim::run_setup_simulation(&chip_sim::SetupSimulationInput {
        doc: &doc,
        setup: &resolved_setup,
        target_bodies: &setup.target_bodies,
        fixtures: &[],
        operations: &[
            chip_sim::SimOperationInput::from_operation(&op_face, face_mill_38mm, &tp_face),
            chip_sim::SimOperationInput::from_operation(&op_plat, flat_6mm, &tp_plat),
            chip_sim::SimOperationInput::from_operation(&op_rough_10, &tool_10mm, &tp_rough_10),
        ],
        resolution: chip_sim::SimResolution::Fine,
        kinematics: chip_sim::MachineKinematicsConfig::default(),
        verify_config: chip_sim::SimVerificationConfig::default(),
        initial_stock: None,
        initial_raw_volume_mm3: None,
        carried_over_from_setup: None,
        cancel: None,
        ..chip_sim::SetupSimulationInput::new(&doc, &resolved_setup, &[])
    })
    .unwrap();
    assert_eq!(sim_before.critical_error_count(), 0);
    let z_corner_before = sim_before.final_stock.sample_stock_z(13.0, 17.0).unwrap();
    assert!(
        z_corner_before > 19.5,
        "Tight corner (13.0, 17.0) unreachable by Ø10mm rougher, expected Z ~ 20, got {z_corner_before:.3}"
    );

    let sim_after = chip_sim::run_setup_simulation(&chip_sim::SetupSimulationInput {
        doc: &doc,
        setup: &resolved_setup,
        target_bodies: &setup.target_bodies,
        fixtures: &[],
        operations: &[
            chip_sim::SimOperationInput::from_operation(&op_face, face_mill_38mm, &tp_face),
            chip_sim::SimOperationInput::from_operation(&op_plat, flat_6mm, &tp_plat),
            chip_sim::SimOperationInput::from_operation(&op_rough_10, &tool_10mm, &tp_rough_10),
            chip_sim::SimOperationInput::from_operation(&op_rest_3, &tool_3mm, &tp_rest_3),
        ],
        resolution: chip_sim::SimResolution::Fine,
        kinematics: chip_sim::MachineKinematicsConfig::default(),
        verify_config: chip_sim::SimVerificationConfig::default(),
        initial_stock: None,
        initial_raw_volume_mm3: None,
        carried_over_from_setup: None,
        cancel: None,
        ..chip_sim::SetupSimulationInput::new(&doc, &resolved_setup, &[])
    })
    .unwrap();
    assert_eq!(
        sim_after.critical_error_count(),
        0,
        "Expected 0 critical errors after Adaptive + Rest sequence, got: {:#?}",
        sim_after.diagnostics
    );
    let z_corner_after = sim_after.final_stock.sample_stock_z(13.0, 17.0).unwrap();
    assert!(
        approx_eq(z_corner_after, 12.0, 0.03),
        "Ø3mm Adaptive Rest must clear tight corner (13.0, 17.0) down to Z = 12.00 mm, got {z_corner_after:.4}"
    );
    let z_island_after = sim_after.final_stock.sample_stock_z(29.0, 40.0).unwrap();
    assert!(approx_eq(z_island_after, 20.0, 0.02));
}

#[test]
fn vcarve_90deg_square_carves_analytical_inverted_pyramid_in_heightmap_sim() {
    use chip_cad::CadDocument;
    use chip_cam::{FixedBoxXyAlign, FixedBoxZAlign};
    use chip_sketch::{RectAnchorMode, SketchEntity, SketchEntityEntry, SketchLayer};
    use chip_tools::{CoolantMode, SpindleDirection, ToolId};

    let empty_doc = CadDocument::empty();
    let cancel = AtomicBool::new(false);
    let starter = default_starter_tool_library();
    let vbit_60 = starter
        .tools
        .iter()
        .find(|t| t.id.0 == "t8_6mm_60deg_vbit")
        .unwrap();

    // Sharp 90° V-bit with Ø24mm cone so a 20×20mm square carves a single inverted pyramid to Z = -10.0 mm
    let vbit_90_wide = Tool {
        id: ToolId("vbit_90_24mm".to_string()),
        tool_number: 12,
        length_offset_number: 12,
        diameter_offset_number: 12,
        name: "24mm 90° Sign V-Bit".to_string(),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::Disabled,
        stickout_length_mm: 24.0,
        geometry: CutterGeometry::ChamferMill {
            diameter_mm: 24.0,
            tip_diameter_mm: 0.0,
            included_angle_deg: 90.0,
            flute_length_mm: 14.0,
            overall_length_mm: 55.0,
            shank_diameter_mm: 6.35,
            flutes: 2,
        },
        presets: vbit_60.presets.clone(),
    };

    let mut sk_sq = SketchLayer::new("sk_sq", "Square Test", "setup_1");
    sk_sq.entities.push(SketchEntityEntry {
        id: "sq_20".to_string(),
        name: "20x20 Square".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::Center,
            x: ParamLength::from_mm(0.0),
            y: ParamLength::from_mm(0.0),
            width: ParamLength::from_mm(20.0),
            height: ParamLength::from_mm(20.0),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
        },
    });
    sk_sq.rebuild_regions(None);

    let mut setup = Setup::new("setup_1", "V-Carve Test", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(140.0),
        depth_y: ParamLength::from_mm(80.0),
        height_z: ParamLength::from_mm(15.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromTop {
            top_allowance: ParamLength::from_mm(0.0),
        },
    };
    let sketches_sq = [sk_sq];
    let resolved_sq = setup
        .resolve_with_sketches(&empty_doc, &sketches_sq, DisplayUnit::Millimeter)
        .unwrap();

    let mut op_pure = Operation::new("op_pure_vc", "Pure Square V-Carve", OperationKind::VCarve);
    op_pure.tool_id = Some(vbit_90_wide.id.clone());
    op_pure.passes.multiple_depths = false;
    op_pure
        .selections
        .push(GeometrySelectionItem::SketchRegion {
            sketch_id: "sk_sq".to_string(),
            region_id: sketches_sq[0].regions[0].id.clone(),
        });
    if let StrategyParams::VCarve(vp) = op_pure.strategy_mut() {
        vp.flat_depth = None;
    }

    let tp_pure = generate_operation_toolpath_with_rest(&OperationGenRequest {
        doc: &empty_doc,
        sketches: &sketches_sq,
        setup: &resolved_sq,
        op: &op_pure,
        tool: &vbit_90_wide,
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
    assert!(approx_eq(tp_pure.stats.bounds_wcs.min.z, -10.0, 0.05));
    for &(cx, cy) in &[(10.0, 10.0), (-10.0, 10.0), (10.0, -10.0), (-10.0, -10.0)] {
        let hit_corner = tp_pure.segments_wcs.iter().any(|s| {
            (s.end_wcs.x - cx).hypot(s.end_wcs.y - cy) <= 0.15 && s.end_wcs.z.abs() <= 0.15
        });
        assert!(
            hit_corner,
            "90° V-bit corner climb must reach sharp square corner ({cx}, {cy}, Z=0)"
        );
    }

    // Analytical conical 3D sweeper produces exact inverted pyramid (`z(5, 0) = -5.0 mm`, `z(0, 0) = -10.0 mm`, 0 crashes)
    let sim_sq = chip_sim::run_setup_simulation(&chip_sim::SetupSimulationInput {
        doc: &empty_doc,
        setup: &resolved_sq,
        target_bodies: &[],
        fixtures: &[],
        operations: &[chip_sim::SimOperationInput::from_operation(
            &op_pure,
            &vbit_90_wide,
            &tp_pure,
        )],
        resolution: chip_sim::SimResolution::Fine,
        kinematics: chip_sim::MachineKinematicsConfig::default(),
        verify_config: chip_sim::SimVerificationConfig::default(),
        initial_stock: None,
        initial_raw_volume_mm3: None,
        carried_over_from_setup: None,
        cancel: None,
        ..chip_sim::SetupSimulationInput::new(&empty_doc, &resolved_sq, &[])
    })
    .unwrap();
    assert_eq!(sim_sq.critical_error_count(), 0);
    let z_center = sim_sq.final_stock.sample_stock_z(0.0, 0.0).unwrap();
    let z_wall_mid = sim_sq.final_stock.sample_stock_z(5.0, 0.0).unwrap();
    assert!(approx_eq(z_center, -10.0, 0.08), "got z_center={z_center}");
    assert!(
        approx_eq(z_wall_mid, -5.0, 0.12),
        "analytical 45° bevel wall at x=5 must be Z=-5.0 mm, got {z_wall_mid}"
    );
}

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
