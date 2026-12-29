use std::sync::atomic::AtomicBool;

use chip_cad::{SurfaceKind, find_same_diameter_holes};
use chip_cam::{
    BoxAnchor27, CamError, ChamferSourceMode, ChamferTraceMode, ClEvent, ContourCompensation,
    GeometrySelectionItem, HoleMachiningMode, MotionRole, Operation, OperationGenRequest,
    OperationKind, PocketStrategyKind, SegmentMotion3D, Setup, StockConfig, StrategyParams,
    WcsOriginMode, WorkOffsetSlot, generate_operation_toolpath,
    generate_operation_toolpath_with_rest,
};
use chip_math::{DVec2, DisplayUnit, ParamLength, approx_eq};
use chip_tools::{CutterGeometry, Tool, default_starter_tool_library};

use super::{
    assert_no_plunge_rapids, find_upward_plane_z, gen_op_simple, make_rest_3mm_tool,
    make_rough_10mm_tool, point_to_seg2d_dist, torture_block_setup,
};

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
