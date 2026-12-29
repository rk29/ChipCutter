#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::atomic::AtomicBool;

use chip_cad::{
    BodyId, CadDocument, MeshDiagnostics, MeshFormat, MeshTriangle, MeshUnitKind, TriangleMeshBody,
};
use chip_cam::{
    BoxAnchor27, FixedBoxXyAlign, FixedBoxZAlign, GeneratedToolpath, GeometrySelectionItem,
    HeightReference, HeightSpec, MachiningBoundaryMode, MotionRole, Operation, OperationGenRequest,
    OperationKind, PocketStrategyKind, RestMachiningMode, SegmentMotion3D, Setup, StockConfig,
    StrategyParams, ToolContainmentMode, WcsOriginMode, WorkOffsetSlot,
    generate_operation_toolpath_with_rest,
};
use chip_math::{Aabb3, ArcPolyline2D, ArcSegment2D, DVec2, DVec3, DisplayUnit, ParamLength};
use chip_tools::{
    CoolantMode, CutterGeometry, CuttingPreset, SpindleDirection, SurfaceSpeedPresetSpec, Tool,
    ToolId,
};

fn rect_ccw_poly(cx: f64, cy: f64, w: f64, h: f64) -> ArcPolyline2D {
    let hx = 0.5 * w;
    let hy = 0.5 * h;
    let pts = [
        DVec2::new(cx - hx, cy - hy),
        DVec2::new(cx + hx, cy - hy),
        DVec2::new(cx + hx, cy + hy),
        DVec2::new(cx - hx, cy + hy),
    ];
    ArcPolyline2D {
        segments: vec![
            ArcSegment2D::Line {
                start: pts[0],
                end: pts[1],
            },
            ArcSegment2D::Line {
                start: pts[1],
                end: pts[2],
            },
            ArcSegment2D::Line {
                start: pts[2],
                end: pts[3],
            },
            ArcSegment2D::Line {
                start: pts[3],
                end: pts[0],
            },
        ],
        closed: true,
    }
}

fn make_pocket_tool(diameter_mm: f64) -> Tool {
    Tool {
        id: ToolId(format!("p41_pkt_{diameter_mm}")),
        tool_number: 1,
        length_offset_number: 1,
        diameter_offset_number: 1,
        name: format!("{diameter_mm}mm Flat"),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::AirBlast,
        stickout_length_mm: 25.0,
        geometry: CutterGeometry::FlatEndmill {
            diameter_mm,
            flute_length_mm: 16.0,
            overall_length_mm: 55.0,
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

#[test]
fn pocket2d_finish_wall_emits_tangent_leads_and_seam_overlap_gouge_free() {
    let tool_d = 6.0;
    let tool_r = 0.5 * tool_d;
    let (pkt_w, pkt_h) = (40.0, 30.0);
    let (isl_w, isl_h) = (10.0, 10.0);

    let doc = chip_cad::CadDocument::empty();
    let mut sk = chip_sketch::SketchLayer::new("sk_fin_lead", "Pocket With Island", "setup_1");
    sk.entities.push(chip_sketch::SketchEntityEntry {
        id: "ent_outer".to_string(),
        name: "Outer".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: chip_sketch::SketchEntity::new_polyline(rect_ccw_poly(0.0, 0.0, pkt_w, pkt_h)),
    });
    sk.entities.push(chip_sketch::SketchEntityEntry {
        id: "ent_island".to_string(),
        name: "Island".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: chip_sketch::SketchEntity::new_polyline(rect_ccw_poly(0.0, 0.0, isl_w, isl_h)),
    });
    sk.rebuild_regions(None);
    let outer_reg = sk
        .regions
        .iter()
        .max_by(|a, b| a.area_mm2.total_cmp(&b.area_mm2))
        .unwrap();
    let reg_id = outer_reg.id.clone();

    let mut setup = Setup::new("setup_fin", "Top", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(60.0),
        depth_y: ParamLength::from_mm(50.0),
        height_z: ParamLength::from_mm(12.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromTop {
            top_allowance: ParamLength::from_mm(0.0),
        },
    };
    let resolved = setup
        .resolve_immutable(&doc, DisplayUnit::Millimeter)
        .unwrap();
    let tool = make_pocket_tool(tool_d);

    let build_op = |leads_enabled: bool| {
        let mut op = Operation::new("op_fin", "Pocket Finish", OperationKind::Pocket2D);
        op.tool_id = Some(tool.id.clone());
        op.preset_id = Some("al".to_string());
        op.selections.push(GeometrySelectionItem::SketchRegion {
            sketch_id: "sk_fin_lead".to_string(),
            region_id: reg_id.clone(),
        });
        op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
        op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -4.0);
        op.passes.multiple_depths = false;
        op.linking.lead_in.enabled = leads_enabled;
        op.linking.lead_in.horizontal_radius = ParamLength::from_mm(1.5);
        op.linking.lead_in.horizontal_sweep_deg = 90.0;
        op.linking.lead_in.linear_length = ParamLength::from_mm(0.8);
        op.linking.lead_out_same_as_in = false;
        op.linking.lead_out.enabled = leads_enabled;
        op.linking.lead_out.horizontal_radius = ParamLength::from_mm(1.0);
        op.linking.lead_out.horizontal_sweep_deg = 90.0;
        op.linking.lead_out.linear_length = ParamLength::from_mm(0.5);
        op.linking.seam_overlap = ParamLength::from_mm(if leads_enabled { 1.5 } else { 0.0 });
        if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
            p.strategy = PocketStrategyKind::ContourParallel;
            p.stepover = ParamLength::from_mm(2.5);
            p.finish_wall_pass = true;
            p.finish_wall_stepover = ParamLength::from_mm(0.4);
        }
        op
    };

    let cancel = AtomicBool::new(false);
    let op_with_leads = build_op(true);
    let tp_with = generate_operation_toolpath_with_rest(&OperationGenRequest {
        doc: &doc,
        sketches: std::slice::from_ref(&sk),
        setup: &resolved,
        op: &op_with_leads,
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

    let op_no_leads = build_op(false);
    let tp_without = generate_operation_toolpath_with_rest(&OperationGenRequest {
        doc: &doc,
        sketches: std::slice::from_ref(&sk),
        setup: &resolved,
        op: &op_no_leads,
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

    let lead_in_arcs: Vec<f64> = tp_with
        .segments_wcs
        .iter()
        .filter_map(|s| match s.motion {
            SegmentMotion3D::Arc {
                role: MotionRole::LeadIn,
                radius_mm,
                ..
            } => Some(radius_mm),
            _ => None,
        })
        .collect();
    let lead_out_arcs: Vec<f64> = tp_with
        .segments_wcs
        .iter()
        .filter_map(|s| match s.motion {
            SegmentMotion3D::Arc {
                role: MotionRole::LeadOut,
                radius_mm,
                ..
            } => Some(radius_mm),
            _ => None,
        })
        .collect();

    assert!(
        lead_in_arcs.len() >= 2 && lead_in_arcs.iter().all(|&r| (r - 1.5).abs() < 1e-3),
        "expected R=1.5 mm finish-wall LeadIn arcs on outer + island walls, got {lead_in_arcs:?}"
    );
    assert!(
        lead_out_arcs.len() >= 2 && lead_out_arcs.iter().all(|&r| (r - 1.0).abs() < 1e-3),
        "expected independent R=1.0 mm finish-wall LeadOut arcs on outer + island walls, got {lead_out_arcs:?}"
    );

    let finish_len = |tp: &GeneratedToolpath| -> f64 {
        tp.segments_wcs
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
            .map(|s| s.length_mm())
            .sum()
    };
    let extra_overlap = finish_len(&tp_with) - finish_len(&tp_without);
    assert!(
        extra_overlap >= 2.5,
        "expected >= 2.5 mm extra finish cut length from 1.5 mm seam_overlap across outer+island, got {extra_overlap:.3} mm"
    );

    let no_lead_arcs = tp_without
        .segments_wcs
        .iter()
        .filter(|s| {
            matches!(
                s.motion,
                SegmentMotion3D::Arc {
                    role: MotionRole::LeadIn | MotionRole::LeadOut,
                    ..
                }
            )
        })
        .count();
    assert_eq!(no_lead_arcs, 0);

    let max_x = 0.5 * pkt_w - tool_r + 1e-2;
    let max_y = 0.5 * pkt_h - tool_r + 1e-2;
    let isl_hx = 0.5 * isl_w;
    let isl_hy = 0.5 * isl_h;
    for seg in &tp_with.segments_wcs {
        if matches!(seg.motion, SegmentMotion3D::Rapid) {
            continue;
        }
        for pt in [seg.start_wcs, seg.end_wcs] {
            assert!(
                pt.x.abs() <= max_x && pt.y.abs() <= max_y,
                "finish/lead move gouged outer wall: ({:.3}, {:.3}) outside ±({max_x:.3}, {max_y:.3})",
                pt.x,
                pt.y
            );
            let dx = (pt.x.abs() - isl_hx).max(0.0);
            let dy = (pt.y.abs() - isl_hy).max(0.0);
            let dist_to_island = dx.hypot(dy);
            assert!(
                dist_to_island >= tool_r - 0.02,
                "finish/lead move gouged internal island: ({:.3}, {:.3}) dist={dist_to_island:.3} < tool_r={tool_r:.3}",
                pt.x,
                pt.y
            );
        }
    }

    let sim_ops = [chip_sim::SimOperationInput::from_operation(
        &op_with_leads,
        &tool,
        &tp_with,
    )];
    let sim_res = chip_sim::run_setup_simulation(&chip_sim::SetupSimulationInput {
        doc: &doc,
        setup: &resolved,
        target_bodies: &[],
        fixtures: &[],
        operations: &sim_ops,
        resolution: chip_sim::SimResolution::Standard,
        kinematics: chip_sim::MachineKinematicsConfig::default(),
        verify_config: chip_sim::SimVerificationConfig::default(),
        initial_stock: None,
        initial_raw_volume_mm3: None,
        carried_over_from_setup: None,
        cancel: None,
        ..chip_sim::SetupSimulationInput::new(&doc, &resolved, &[])
    })
    .unwrap();
    assert_eq!(
        sim_res.critical_error_count(),
        0,
        "Pocket2D finish-wall tangent leads must have 0 critical simulation errors, got: {:#?}",
        sim_res.diagnostics
    );
}

#[test]
fn pocket2d_finish_wall_tight_channel_safely_falls_back_without_gouge() {
    let tool_d = 6.0;
    let tool_r = 0.5 * tool_d;
    let (ch_w, ch_h) = (32.0, 7.5);

    let doc = chip_cad::CadDocument::empty();
    let mut sk = chip_sketch::SketchLayer::new("sk_tight", "Tight Channel", "setup_1");
    sk.entities.push(chip_sketch::SketchEntityEntry {
        id: "ent_ch".to_string(),
        name: "Channel".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: chip_sketch::SketchEntity::new_polyline(rect_ccw_poly(0.0, 0.0, ch_w, ch_h)),
    });
    sk.rebuild_regions(None);
    let reg_id = sk.regions[0].id.clone();

    let mut setup = Setup::new("setup_tight", "Top", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(44.0),
        depth_y: ParamLength::from_mm(20.0),
        height_z: ParamLength::from_mm(10.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromTop {
            top_allowance: ParamLength::from_mm(0.0),
        },
    };
    let resolved = setup
        .resolve_immutable(&doc, DisplayUnit::Millimeter)
        .unwrap();
    let tool = make_pocket_tool(tool_d);

    let mut op = Operation::new("op_tight", "Tight Finish", OperationKind::Pocket2D);
    op.tool_id = Some(tool.id.clone());
    op.preset_id = Some("al".to_string());
    op.selections.push(GeometrySelectionItem::SketchRegion {
        sketch_id: "sk_tight".to_string(),
        region_id: reg_id,
    });
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -3.0);
    op.passes.multiple_depths = false;
    op.linking.lead_in.enabled = true;
    op.linking.lead_in.horizontal_radius = ParamLength::from_mm(4.0);
    op.linking.lead_in.horizontal_sweep_deg = 90.0;
    op.linking.lead_in.linear_length = ParamLength::from_mm(2.0);
    op.linking.lead_out_same_as_in = true;
    if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
        p.strategy = PocketStrategyKind::ContourParallel;
        p.stepover = ParamLength::from_mm(2.0);
        p.finish_wall_pass = true;
        p.finish_wall_stepover = ParamLength::from_mm(0.2);
    }

    let cancel = AtomicBool::new(false);
    let tp = generate_operation_toolpath_with_rest(&OperationGenRequest {
        doc: &doc,
        sketches: &[sk],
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

    let max_x = 0.5 * ch_w - tool_r + 1e-2;
    let max_y = 0.5 * ch_h - tool_r + 1e-2;
    for seg in &tp.segments_wcs {
        if matches!(seg.motion, SegmentMotion3D::Rapid) {
            continue;
        }
        for pt in [seg.start_wcs, seg.end_wcs] {
            assert!(
                pt.x.abs() <= max_x && pt.y.abs() <= max_y,
                "tight channel lead/finish move gouged wall: ({:.3}, {:.3}) outside ±({max_x:.3}, {max_y:.3})",
                pt.x,
                pt.y
            );
        }
    }
}

#[test]
fn adaptive3d_from_previous_tool_two_op_simulation_zero_crashes_zero_gouges() {
    let mut verts = Vec::new();
    let mut tris = Vec::new();
    let mut quad = |a: DVec3, b: DVec3, c: DVec3, d: DVec3| {
        let base = verts.len() as u32;
        verts.extend_from_slice(&[a, b, c, d]);
        for [i0, i1, i2] in [[base, base + 1, base + 2], [base, base + 2, base + 3]] {
            let v0 = verts[i0 as usize];
            let v1 = verts[i1 as usize];
            let v2 = verts[i2 as usize];
            tris.push(MeshTriangle {
                indices: [i0, i1, i2],
                normal: (v1 - v0).cross(v2 - v0).normalize_or_zero(),
                aabb: Aabb3 {
                    min: v0.min(v1).min(v2),
                    max: v0.max(v1).max(v2),
                },
            });
        }
    };
    let (ox, oy, ix, iy, z_top, z_cav, z_bot) = (30.0, 30.0, 22.0, 22.0, 0.0, -8.0, -15.0);
    quad(
        DVec3::new(-ox, -oy, z_top),
        DVec3::new(ox, -oy, z_top),
        DVec3::new(ox, -iy, z_top),
        DVec3::new(-ox, -iy, z_top),
    );
    quad(
        DVec3::new(-ox, iy, z_top),
        DVec3::new(ox, iy, z_top),
        DVec3::new(ox, oy, z_top),
        DVec3::new(-ox, oy, z_top),
    );
    quad(
        DVec3::new(-ox, -iy, z_top),
        DVec3::new(-ix, -iy, z_top),
        DVec3::new(-ix, iy, z_top),
        DVec3::new(-ox, iy, z_top),
    );
    quad(
        DVec3::new(ix, -iy, z_top),
        DVec3::new(ox, -iy, z_top),
        DVec3::new(ox, iy, z_top),
        DVec3::new(ix, iy, z_top),
    );
    quad(
        DVec3::new(-ix, -iy, z_cav),
        DVec3::new(ix, -iy, z_cav),
        DVec3::new(ix, iy, z_cav),
        DVec3::new(-ix, iy, z_cav),
    );
    quad(
        DVec3::new(-ix, -iy, z_top),
        DVec3::new(ix, -iy, z_top),
        DVec3::new(ix, -iy, z_cav),
        DVec3::new(-ix, -iy, z_cav),
    );
    quad(
        DVec3::new(ix, -iy, z_top),
        DVec3::new(ix, iy, z_top),
        DVec3::new(ix, iy, z_cav),
        DVec3::new(ix, -iy, z_cav),
    );
    quad(
        DVec3::new(ix, iy, z_top),
        DVec3::new(-ix, iy, z_top),
        DVec3::new(-ix, iy, z_cav),
        DVec3::new(ix, iy, z_cav),
    );
    quad(
        DVec3::new(-ix, iy, z_top),
        DVec3::new(-ix, -iy, z_top),
        DVec3::new(-ix, -iy, z_cav),
        DVec3::new(-ix, iy, z_cav),
    );
    quad(
        DVec3::new(-ox, oy, z_bot),
        DVec3::new(ox, oy, z_bot),
        DVec3::new(ox, -oy, z_bot),
        DVec3::new(-ox, -oy, z_bot),
    );
    quad(
        DVec3::new(-ox, -oy, z_bot),
        DVec3::new(ox, -oy, z_bot),
        DVec3::new(ox, -oy, z_top),
        DVec3::new(-ox, -oy, z_top),
    );
    quad(
        DVec3::new(ox, -oy, z_bot),
        DVec3::new(ox, oy, z_bot),
        DVec3::new(ox, oy, z_top),
        DVec3::new(ox, -oy, z_top),
    );
    quad(
        DVec3::new(ox, oy, z_bot),
        DVec3::new(-ox, oy, z_bot),
        DVec3::new(-ox, oy, z_top),
        DVec3::new(ox, oy, z_top),
    );
    quad(
        DVec3::new(-ox, oy, z_bot),
        DVec3::new(-ox, -oy, z_bot),
        DVec3::new(-ox, -oy, z_top),
        DVec3::new(-ox, oy, z_top),
    );
    let tri_count = tris.len();
    let vert_count = verts.len();
    let doc = CadDocument::from_mesh(
        "CavityBlock.stl".to_string(),
        TriangleMeshBody {
            id: BodyId(1),
            name: "CavityBlock".to_string(),
            format: MeshFormat::StlBinary,
            detected_unit: Some(MeshUnitKind::Millimeter),
            applied_unit: MeshUnitKind::Millimeter,
            vertices_mm: verts,
            triangles: tris,
            aabb_mm: Aabb3 {
                min: DVec3::new(-ox, -oy, z_bot),
                max: DVec3::new(ox, oy, z_top),
            },
            diagnostics: MeshDiagnostics {
                raw_triangle_count: tri_count,
                valid_triangle_count: tri_count,
                welded_vertex_count: vert_count,
                degenerate_triangles_removed: 0,
                open_boundary_edges: 0,
                non_manifold_edges: 0,
                is_watertight: true,
                signed_volume_mm3: 38_512.0,
            },
        },
    );

    let mut setup = Setup::new("setup_a3d_sim", "Top", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(60.0),
        depth_y: ParamLength::from_mm(60.0),
        height_z: ParamLength::from_mm(15.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromTop {
            top_allowance: ParamLength::from_mm(0.0),
        },
    };
    let resolved = setup
        .resolve_immutable(&doc, DisplayUnit::Millimeter)
        .unwrap();

    let tool_12 = make_pocket_tool(12.0);
    let tool_4 = make_pocket_tool(4.0);
    let make_op = |id: &str, tool: &Tool, rest_mode: RestMachiningMode| {
        let mut op = Operation::new(id, id, OperationKind::Adaptive3D);
        op.tool_id = Some(tool.id.clone());
        op.preset_id = Some("al".to_string());
        op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
        op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -8.0);
        op.passes.stock_to_leave_radial = ParamLength::from_mm(0.5);
        op.passes.stock_to_leave_axial = ParamLength::from_mm(0.2);
        op.passes.rest_machining.mode = rest_mode;
        op.passes.rest_machining.rest_overlap = ParamLength::from_mm(0.5);
        op.passes.rest_machining.min_rest_thickness = ParamLength::from_mm(0.1);
        if let StrategyParams::Adaptive3D(p) = op.strategy_mut() {
            p.boundary.boundary_mode = MachiningBoundaryMode::StockBox;
            p.boundary.tool_containment = ToolContainmentMode::ToolInsideBoundary;
            p.boundary.boundary_offset = ParamLength::from_mm(0.0);
            p.max_roughing_stepdown = ParamLength::from_mm(4.0);
            p.fine_stepdown = ParamLength::from_mm(2.0);
            p.adaptive.optimal_load =
                ParamLength::from_mm(tool.geometry.cutting_diameter_mm() * 0.25);
        }
        op
    };

    let op_rough = make_op("rough_12", &tool_12, RestMachiningMode::Disabled);
    let op_rest = make_op(
        "rest_4",
        &tool_4,
        RestMachiningMode::FromPreviousTool {
            prev_tool_diameter: ParamLength::from_mm(12.0),
            prev_stock_to_leave: ParamLength::from_mm(0.5),
        },
    );
    let cancel = AtomicBool::new(false);
    let tp_rough = generate_operation_toolpath_with_rest(&OperationGenRequest {
        doc: &doc,
        sketches: &[],
        setup: &resolved,
        op: &op_rough,
        tool: &tool_12,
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
    let tp_rest = generate_operation_toolpath_with_rest(&OperationGenRequest {
        doc: &doc,
        sketches: &[],
        setup: &resolved,
        op: &op_rest,
        tool: &tool_4,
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

    let sim_ops = [
        chip_sim::SimOperationInput::from_operation(&op_rough, &tool_12, &tp_rough),
        chip_sim::SimOperationInput::from_operation(&op_rest, &tool_4, &tp_rest),
    ];
    let sim_res = chip_sim::run_setup_simulation(&chip_sim::SetupSimulationInput {
        doc: &doc,
        setup: &resolved,
        target_bodies: &[],
        fixtures: &[],
        operations: &sim_ops,
        resolution: chip_sim::SimResolution::Standard,
        kinematics: chip_sim::MachineKinematicsConfig::default(),
        verify_config: chip_sim::SimVerificationConfig::default(),
        initial_stock: None,
        initial_raw_volume_mm3: None,
        carried_over_from_setup: None,
        cancel: None,
        ..chip_sim::SetupSimulationInput::new(&doc, &resolved, &[])
    })
    .unwrap();
    assert_eq!(
        sim_res.critical_error_count(),
        0,
        "Adaptive3D rough + FromPreviousTool rest must pass simulation with 0 crashes/gouges, got: {:#?}",
        sim_res.diagnostics
    );
}
