#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::atomic::AtomicBool;

use chip_cad::{
    CadDocument, CadKernel, MeshImportOptions, MonstertruckKernel, load_mesh_cad_document,
};
use chip_fixtures::{sample_multi_feature_bracket_step, sample_sculpted_dome_stl_bytes};
use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, DisplayUnit, ParamLength};
use chip_sketch::{RectAnchorMode, SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::{
    CoolantMode, CutterGeometry, CuttingPreset, SpindleDirection, SurfaceSpeedPresetSpec, Tool,
    ToolId,
};

use crate::{
    BoxAnchor27, ChamferSourceMode, ChamferTraceMode, ContourCompensation, FixedBoxXyAlign,
    FixedBoxZAlign, GeometrySelectionItem, HeightReference, HeightSpec, MachiningBoundaryMode,
    MotionRole, Operation, OperationGenRequest, OperationKind, ReachIssueKind, RotaryAxisKind,
    RotaryConfig, RotaryDriveMode, SegmentMotion3D, Setup, StockConfig, StrategyParams,
    SurfaceCutterProfile, SurfaceMesh3D, ToolContainmentMode, ToolOperationClass, WcsOriginMode,
    WorkOffsetSlot, analyze_machinability_reach, cutter_supports_operation, drop_cutter_z,
    generate_operation_toolpath_with_rest,
};

/// Carvera T28 — 5° Tapered Ball Nose (`tip = 1.0 mm`, `LOC = 15 mm`, `OAL = 38 mm`, `shank = 3.175 mm`, `2FL`).
fn carvera_t28_tapered_ball() -> Tool {
    Tool {
        id: ToolId("carvera_t28".to_string()),
        tool_number: 28,
        length_offset_number: 28,
        diameter_offset_number: 28,
        name: "Carvera T28 5deg R0.5 Tapered Ball".to_string(),
        vendor: Some("Makera".to_string()),
        product_id: Some("T28".to_string()),
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::AirBlast,
        stickout_length_mm: 20.0,
        geometry: CutterGeometry::TaperedBallEndmill {
            tip_diameter_mm: 1.0,
            taper_angle_deg: 5.0,
            flute_length_mm: 15.0,
            overall_length_mm: 38.0,
            shank_diameter_mm: 3.175,
            flutes: 2,
        },
        presets: vec![CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "al_finish",
            name: "Al Finish",
            material: "Aluminum 6061",
            diameter_mm: 1.0,
            flutes: 2,
            surface_speed_m_min: 45.0,
            chipload_mm_tooth: 0.015,
            default_stepdown_mm: 0.5,
            default_stepover_mm: 0.25,
            coolant_override: Some(CoolantMode::AirBlast),
        })],
    }
}

/// Carvera T27 — 20° V-Engraving Bit (`diameter = 3.175 mm`, `tip = 0.1 mm`, `LOC = 10 mm`, `1FL`).
fn carvera_t27_v_engraver(included_angle_deg: f64) -> Tool {
    Tool {
        id: ToolId(format!("carvera_t27_{included_angle_deg:.0}deg")),
        tool_number: 27,
        length_offset_number: 27,
        diameter_offset_number: 27,
        name: format!("Carvera T27 {included_angle_deg:.0}deg 0.1mm V-Bit"),
        vendor: Some("Makera".to_string()),
        product_id: Some("T27".to_string()),
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::Disabled,
        stickout_length_mm: 18.0,
        geometry: CutterGeometry::ChamferMill {
            diameter_mm: 3.175,
            tip_diameter_mm: 0.1,
            included_angle_deg,
            flute_length_mm: 10.0,
            overall_length_mm: 38.0,
            shank_diameter_mm: 3.175,
            flutes: 1,
        },
        presets: vec![CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "engrave",
            name: "Engrave",
            material: "Aluminum 6061",
            diameter_mm: 3.175,
            flutes: 1,
            surface_speed_m_min: 60.0,
            chipload_mm_tooth: 0.015,
            default_stepdown_mm: 0.5,
            default_stepover_mm: 0.25,
            coolant_override: Some(CoolantMode::Disabled),
        })],
    }
}

fn count_cutting_segments(tp: &crate::GeneratedToolpath) -> usize {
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
        .count()
}

#[test]
fn tapered_ball_and_narrow_vbit_operation_compatibility_matrix() {
    let t28 = carvera_t28_tapered_ball();
    let allowed = [
        ToolOperationClass::Contour2D,
        ToolOperationClass::Pocket2D,
        ToolOperationClass::Trace,
        ToolOperationClass::Waterline3D,
        ToolOperationClass::Adaptive3D,
        ToolOperationClass::Parallel3D,
        ToolOperationClass::Scallop3D,
        ToolOperationClass::Pencil3D,
        ToolOperationClass::Rotary2Linear,
        ToolOperationClass::Rotary4AxisSim,
        ToolOperationClass::Deburr3D,
    ];
    for cls in allowed {
        assert!(
            cutter_supports_operation(&t28.geometry, cls),
            "TaperedBallEndmill must support {cls:?}"
        );
    }
    let disallowed = [
        ToolOperationClass::Facing,
        ToolOperationClass::Drill,
        ToolOperationClass::HelicalBore,
        ToolOperationClass::Chamfer,
        ToolOperationClass::VCarve,
        ToolOperationClass::VCarveFlatClearance,
        ToolOperationClass::ThreadMill,
        ToolOperationClass::SlotUndercut,
        ToolOperationClass::Dovetail,
        ToolOperationClass::Undercut3D,
    ];
    for cls in disallowed {
        assert!(
            !cutter_supports_operation(&t28.geometry, cls),
            "TaperedBallEndmill must NOT support {cls:?}"
        );
    }

    // Carvera 20° and ultra-narrow 5° engraving V-bits must be accepted for VCarve & Chamfer
    for angle in [5.0_f64, 6.0, 10.0, 20.0, 60.0, 90.0] {
        let vbit = carvera_t27_v_engraver(angle);
        assert!(
            cutter_supports_operation(&vbit.geometry, ToolOperationClass::VCarve),
            "{angle}° V-bit must be compatible with VCarve"
        );
        assert!(
            cutter_supports_operation(&vbit.geometry, ToolOperationClass::Chamfer),
            "{angle}° V-bit must be compatible with Chamfer"
        );
    }
    let too_narrow = carvera_t27_v_engraver(4.0);
    assert!(!cutter_supports_operation(
        &too_narrow.geometry,
        ToolOperationClass::VCarve
    ));
}

#[test]
fn carvera_t28_generates_gouge_free_parallel3d_scallop3d_waterline3d_and_rotary2linear() {
    let stl = sample_sculpted_dome_stl_bytes();
    let doc =
        load_mesh_cad_document("sculpted_dome.stl", &stl, &MeshImportOptions::default()).unwrap();
    let t28 = carvera_t28_tapered_ball();
    let cancel = AtomicBool::new(false);

    // 3-Axis Setup on sculpted dome
    let mut setup = Setup::new("s_3ax", "3-Axis Dome", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    let resolved = setup.resolve(&doc, DisplayUnit::Millimeter).unwrap();
    let surface = SurfaceMesh3D::from_cad_document(&doc, &[], &resolved.frame);
    let cutter = SurfaceCutterProfile::from_tool(&t28, 0.0, 0.0, 0.5);

    // 1. Parallel3D with T28 (5° tapered ball)
    let mut op_par = Operation::new("op_par_t28", "Parallel T28", OperationKind::Parallel3D);
    op_par.tool_id = Some(t28.id.clone());
    op_par.preset_id = Some("al_finish".to_string());
    op_par.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op_par.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    if let StrategyParams::Parallel3D(p) = op_par.strategy_mut() {
        p.use_cusp_height = false;
        p.stepover = ParamLength::from_mm(4.0);
        p.boundary.boundary_mode = MachiningBoundaryMode::ModelBoundingBox;
        p.boundary.tool_containment = ToolContainmentMode::ToolInsideBoundary;
    }
    let tp_par = generate_operation_toolpath_with_rest(&OperationGenRequest {
        doc: &doc,
        sketches: &[],
        setup: &resolved,
        op: &op_par,
        tool: &t28,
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
    assert!(
        count_cutting_segments(&tp_par) > 20,
        "Parallel3D with T28 must emit cutting passes"
    );
    // Verify ZERO gouge against exact tapered-ball drop-cutter across every cut endpoint
    let z_floor = resolved.model_aabb_wcs.min.z;
    for seg in &tp_par.segments_wcs {
        if matches!(
            seg.motion,
            SegmentMotion3D::Linear {
                role: MotionRole::FinishCut | MotionRole::Cut,
                ..
            }
        ) && let Some(z_exact) =
            drop_cutter_z(&surface, &cutter, seg.end_wcs.x, seg.end_wcs.y, z_floor)
        {
            assert!(
                seg.end_wcs.z >= z_exact - 0.02,
                "Parallel3D T28 gouge at ({:.2}, {:.2}): emitted z={:.4} < exact tapered drop_cutter_z={:.4}",
                seg.end_wcs.x,
                seg.end_wcs.y,
                seg.end_wcs.z,
                z_exact
            );
        }
    }

    // 2. Scallop3D with T28 (5° tapered ball)
    let mut op_scal = Operation::new("op_scal_t28", "Scallop T28", OperationKind::Scallop3D);
    op_scal.tool_id = Some(t28.id.clone());
    op_scal.preset_id = Some("al_finish".to_string());
    op_scal.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op_scal.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    if let StrategyParams::Scallop3D(p) = op_scal.strategy_mut() {
        p.cusp_height = ParamLength::from_mm(0.25);
        p.max_stepover = ParamLength::from_mm(4.0);
        p.min_stepover = ParamLength::from_mm(2.0);
        p.boundary.boundary_mode = MachiningBoundaryMode::ModelBoundingBox;
        p.boundary.tool_containment = ToolContainmentMode::ToolInsideBoundary;
    }
    let tp_scal = generate_operation_toolpath_with_rest(&OperationGenRequest {
        doc: &doc,
        sketches: &[],
        setup: &resolved,
        op: &op_scal,
        tool: &t28,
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
    assert!(
        count_cutting_segments(&tp_scal) > 20,
        "Scallop3D with T28 must emit cutting passes"
    );

    // 3. Waterline3D with T28 (5° tapered ball)
    let mut op_wl = Operation::new("op_wl_t28", "Waterline T28", OperationKind::Waterline3D);
    op_wl.tool_id = Some(t28.id.clone());
    op_wl.preset_id = Some("al_finish".to_string());
    op_wl.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op_wl.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -12.0);
    op_wl.passes.max_stepdown = ParamLength::from_mm(4.0);
    if let StrategyParams::Waterline3D(p) = op_wl.strategy_mut() {
        p.adaptive_stepdown = true;
        p.min_stepdown = ParamLength::from_mm(1.5);
        p.boundary.boundary_mode = MachiningBoundaryMode::StockBox;
        p.boundary.tool_containment = ToolContainmentMode::ToolOutsideBoundary;
    }
    let tp_wl = generate_operation_toolpath_with_rest(&OperationGenRequest {
        doc: &doc,
        sketches: &[],
        setup: &resolved,
        op: &op_wl,
        tool: &t28,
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
    assert!(
        count_cutting_segments(&tp_wl) > 10,
        "Waterline3D with T28 must emit Z-level contours"
    );

    // 4. Rotary2Linear with T28 (5° tapered ball)
    let mut rot_setup = Setup::new("s_rot", "4th-Axis Dome", WorkOffsetSlot::G54);
    rot_setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    rot_setup.rotary = RotaryConfig {
        axis: RotaryAxisKind::XAxis,
        mode: RotaryDriveMode::Simultaneous4Axis,
        ..RotaryConfig::default()
    };
    let resolved_rot = rot_setup.resolve(&doc, DisplayUnit::Millimeter).unwrap();
    let mut op_rot = Operation::new("op_rot_t28", "Rotary T28", OperationKind::Rotary2Linear);
    op_rot.tool_id = Some(t28.id.clone());
    op_rot.preset_id = Some("al_finish".to_string());
    op_rot.passes.multiple_depths = false;
    if let StrategyParams::Rotary2Linear(p) = op_rot.strategy_mut() {
        p.use_cusp_height = false;
        p.stepover = ParamLength::from_mm(6.0);
        p.angular_sample_deg = 15.0;
        p.axial_sample_step = ParamLength::from_mm(2.0);
    }
    let tp_rot = generate_operation_toolpath_with_rest(&OperationGenRequest {
        doc: &doc,
        sketches: &[],
        setup: &resolved_rot,
        op: &op_rot,
        tool: &t28,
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
    assert!(
        count_cutting_segments(&tp_rot) > 20,
        "Rotary2Linear with T28 must emit rotary passes"
    );
}

#[test]
fn carvera_t27_and_narrow_vbit_generate_vcarve_and_chamfer_trace_cleanly() {
    let cancel = AtomicBool::new(false);
    let doc = CadDocument::empty();
    let mut setup = Setup::new("s_engrave", "Engrave Setup", WorkOffsetSlot::G54);
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(60.0),
        depth_y: ParamLength::from_mm(60.0),
        height_z: ParamLength::from_mm(12.0),
        xy_align: FixedBoxXyAlign::default(),
        z_align: FixedBoxZAlign::default(),
    };
    let resolved = setup.resolve(&doc, DisplayUnit::Millimeter).unwrap();

    // Closed rectangular sketch contour for V-Carve & ChamferTrace
    let mut sketch = SketchLayer::new("sk_engrave", "Engrave Contour", "s_engrave");
    sketch.entities.push(SketchEntityEntry {
        id: "rect_1".to_string(),
        name: "Engrave Rect".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::Center,
            x: ParamLength::from_mm(0.0),
            y: ParamLength::from_mm(0.0),
            width: ParamLength::from_mm(20.0),
            height: ParamLength::from_mm(10.0),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
        },
    });
    let sketches = [sketch];
    let sk_sel = vec![GeometrySelectionItem::SketchEntity {
        sketch_id: "sk_engrave".to_string(),
        entity_id: "rect_1".to_string(),
        reverse: false,
        side_flip: false,
    }];

    for angle_deg in [20.0_f64, 6.0] {
        let vbit = carvera_t27_v_engraver(angle_deg);

        // 1. VCarve with narrow engraving V-bit (`20°` Carvera T27 & `6°` ultra-narrow V-bit)
        let mut op_vc = Operation::new("op_vc", "VCarve", OperationKind::VCarve);
        op_vc.tool_id = Some(vbit.id.clone());
        op_vc.preset_id = Some("engrave".to_string());
        op_vc.selections = sk_sel.clone();
        op_vc.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
        op_vc.heights.bottom = HeightSpec::new(HeightReference::StockTop, -2.0);
        if let StrategyParams::VCarve(p) = op_vc.strategy_mut() {
            p.flat_depth = Some(ParamLength::from_mm(1.2));
        }
        let tp_vc = generate_operation_toolpath_with_rest(&OperationGenRequest {
            doc: &doc,
            sketches: &sketches,
            setup: &resolved,
            op: &op_vc,
            tool: &vbit,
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
        assert!(
            count_cutting_segments(&tp_vc) > 4,
            "VCarve with {angle_deg}° V-bit must generate cutting segments"
        );

        // 2. ChamferTrace (EdgeChamfer mode) with `20°` & `6°` V-bits
        let mut op_ch = Operation::new("op_ch", "Edge Chamfer", OperationKind::ChamferTrace);
        op_ch.tool_id = Some(vbit.id.clone());
        op_ch.preset_id = Some("engrave".to_string());
        op_ch.selections = sk_sel.clone();
        op_ch.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
        op_ch.heights.bottom = HeightSpec::new(HeightReference::StockTop, -1.0);
        if let StrategyParams::ChamferTrace(p) = op_ch.strategy_mut() {
            p.mode = ChamferTraceMode::EdgeChamfer;
            p.chamfer_source = ChamferSourceMode::SharpEdge {
                width: ParamLength::from_mm(0.25),
            };
            p.tip_offset = ParamLength::from_mm(0.2);
        }
        let tp_ch = generate_operation_toolpath_with_rest(&OperationGenRequest {
            doc: &doc,
            sketches: &sketches,
            setup: &resolved,
            op: &op_ch,
            tool: &vbit,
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
        assert!(
            count_cutting_segments(&tp_ch) >= 4,
            "EdgeChamfer with {angle_deg}° V-bit must generate chamfer contour"
        );

        // 3. ChamferTrace (CurveTrace mode) with `20°` & `6°` V-bits
        let mut op_tr = Operation::new("op_tr", "Curve Trace", OperationKind::ChamferTrace);
        op_tr.tool_id = Some(vbit.id.clone());
        op_tr.preset_id = Some("engrave".to_string());
        op_tr.selections = sk_sel.clone();
        op_tr.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
        op_tr.heights.bottom = HeightSpec::new(HeightReference::StockTop, -0.5);
        if let StrategyParams::ChamferTrace(p) = op_tr.strategy_mut() {
            p.mode = ChamferTraceMode::CurveTrace;
            p.trace_compensation = ContourCompensation::CenterOff;
        }
        let tp_tr = generate_operation_toolpath_with_rest(&OperationGenRequest {
            doc: &doc,
            sketches: &sketches,
            setup: &resolved,
            op: &op_tr,
            tool: &vbit,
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
        assert!(
            count_cutting_segments(&tp_tr) >= 4,
            "CurveTrace with {angle_deg}° V-bit must generate trace contour"
        );
    }
}

#[test]
fn reach_analysis_and_deburr3d_support_tapered_ball_with_tip_and_flank_clearance() {
    // Multi-feature bracket has Ø6 mm through holes (`depth = 20 mm`), Pocket A (`depth = 8 mm`), etc.
    let step = sample_multi_feature_bracket_step(false).unwrap();
    let doc = MonstertruckKernel
        .load_step_bytes("bracket.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .unwrap();
    let mut setup = Setup::new("s_reach", "Reach Setup", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::BOTTOM_FRONT_LEFT,
    };
    let resolved = setup.resolve(&doc, DisplayUnit::Millimeter).unwrap();

    // 1. Wide-angle 15° tapered ball with Ø1.0 mm tip (`R = 0.5 mm`) and Ø10 mm shank (`LOC = 20 mm`):
    // At 20 mm depth of the Ø6 mm holes, `2 * cutting_radius_at_dz(20.0) = 10.0 mm > 6.0 mm` ->
    // MUST flag the deep Ø6 mm holes as NarrowSlotBlocked even though tip_diameter (1.0) << 6.0!
    // Meanwhile a sketch corner arc of `R0.8 mm` MUST fit cleanly (`0.8 > tip_r = 0.5`)!
    let wide_taper = Tool {
        id: ToolId("wide_tb".to_string()),
        tool_number: 29,
        length_offset_number: 29,
        diameter_offset_number: 29,
        name: "15deg Wide Tapered Ball".to_string(),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::AirBlast,
        stickout_length_mm: 25.0,
        geometry: CutterGeometry::TaperedBallEndmill {
            tip_diameter_mm: 1.0,
            taper_angle_deg: 15.0,
            flute_length_mm: 20.0,
            overall_length_mm: 50.0,
            shank_diameter_mm: 10.0,
            flutes: 2,
        },
        presets: Vec::new(),
    };

    let mut sk = SketchLayer::new("sk_fillet", "Rounded Rect", "s_reach");
    sk.entities.push(SketchEntityEntry {
        id: "rrect".to_string(),
        name: "Rounded Rect".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::Center,
            x: ParamLength::from_mm(0.0),
            y: ParamLength::from_mm(0.0),
            width: ParamLength::from_mm(20.0),
            height: ParamLength::from_mm(20.0),
            corner_radius: ParamLength::from_mm(0.8),
            rotation_deg: 0.0,
        },
    });

    let res = analyze_machinability_reach(&doc, &[sk], &setup, &resolved, &wide_taper);
    // Deep Ø6 mm holes must be caught by tapered flank clearance at 20 mm depth!
    let blocked_holes = res
        .highlight_faces
        .iter()
        .filter(|hf| hf.kind == ReachIssueKind::NarrowSlotBlocked)
        .count();
    assert!(
        blocked_holes > 0,
        "15° tapered ball expanding to Ø10 mm at 20 mm depth must flag deep Ø6 mm holes as blocked"
    );
    // Sketch R0.8 mm corner arcs must NOT be flagged as TightCorner because tip radius is R0.5 mm!
    let tight_sketch_arcs = res
        .highlight_edges
        .iter()
        .filter(|he| he.edge_id.is_none() && he.kind == ReachIssueKind::TightCorner)
        .count();
    assert_eq!(
        tight_sketch_arcs, 0,
        "R0.8 mm sketch corners must clear Ø1.0 mm (R0.5 mm) tapered ball tip"
    );

    // 2. End-to-end Deburr3D generation on the bracket with Carvera T28 (5° tapered ball)
    let t28 = carvera_t28_tapered_ball();
    let cancel = AtomicBool::new(false);
    let mut op_deb = Operation::new("op_deb_t28", "Deburr T28", OperationKind::Deburr3D);
    op_deb.tool_id = Some(t28.id.clone());
    op_deb.preset_id = Some("al_finish".to_string());
    if let StrategyParams::Deburr3D(p) = op_deb.strategy_mut() {
        p.chamfer_width = ParamLength::from_mm(0.2);
        p.wall_clearance = ParamLength::from_mm(0.25);
        p.allow_underside_back_chamfer = false;
    }
    let tp_deb = generate_operation_toolpath_with_rest(&OperationGenRequest {
        doc: &doc,
        sketches: &[],
        setup: &resolved,
        op: &op_deb,
        tool: &t28,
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
    assert!(
        count_cutting_segments(&tp_deb) > 4,
        "Deburr3D with Carvera T28 must emit collision-trimmed bevel passes"
    );
}
