#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{fmt::Write as _, sync::atomic::AtomicBool};

use chip_cad::{CadDocument, CadKernel, FaceId, MonstertruckKernel, SurfaceKind};
use chip_geom2d::PocketRegion2D;
use chip_math::{
    Aabb3, ArcPolyline2D, ArcSegment2D, DEFAULT_TESS_CHORD_TOL_MM, DVec2, DVec3, DisplayUnit,
    ParamLength,
};
use chip_tools::{
    CoolantMode, CutterGeometry, CuttingPreset, SpindleDirection, SurfaceSpeedPresetSpec, Tool,
    ToolId,
};

use crate::{
    AxisAnchor, BoundaryPreviewCache, BoundaryPreviewInput, BoundaryPreviewOverlay, BoxAnchor27,
    CamError, ExtractedFeature25D, FixedBoxXyAlign, FixedBoxZAlign, GeometrySelectionItem,
    HeightReference, HeightSpec, MotionRole, Operation, OperationGenRequest, OperationKind,
    PocketBoundaryMode, PocketPassOrder, PocketStrategyKind, SegmentMotion3D, Setup, StockConfig,
    StrategyParams, WcsOriginMode, WorkOffsetSlot, extract_selection_features,
    generate_operation_toolpath_with_rest,
    rotary::{
        ResolvedRotaryConfig, RotaryAxisKind, RotaryDirection, RotaryDriveMode, RotaryUnwindMode,
    },
    validation::{CamValidationSeverity, validate_operation_extracted_geometry},
};

use super::{clip_pocket_region_to_rotary_guards, open_edges_stock_margin_mm};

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
        id: ToolId(format!("pkt_{diameter_mm}")),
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

struct StepWriter {
    s: String,
    next_id: usize,
}

impl StepWriter {
    fn new(name: &str) -> Self {
        let mut s = String::with_capacity(4096);
        let _ = writeln!(s, "ISO-10303-21;");
        let _ = writeln!(s, "HEADER;");
        let _ = writeln!(s, "FILE_DESCRIPTION(('vertical wall test'),'2;1');");
        let _ = writeln!(s, "FILE_NAME('{name}','2026-01-01',(''),(''),'','','');");
        let _ = writeln!(s, "FILE_SCHEMA(('AUTOMOTIVE_DESIGN'));");
        let _ = writeln!(s, "ENDSEC;");
        let _ = writeln!(s, "DATA;");
        Self { s, next_id: 1 }
    }

    fn emit(&mut self, body: &str) -> usize {
        let id = self.next_id;
        self.next_id += 1;
        let _ = writeln!(self.s, "#{id} = {body};");
        id
    }

    fn line_edge(&mut self, va: usize, vb: usize, p0_id: usize, d: DVec3) -> usize {
        let u = d.normalize();
        let dir = self.emit(&format!(
            "DIRECTION('',({:.12},{:.12},{:.12}))",
            u.x, u.y, u.z
        ));
        let vec_id = self.emit(&format!("VECTOR('',#{dir},1.0)"));
        let line_id = self.emit(&format!("LINE('',#{p0_id},#{vec_id})"));
        self.emit(&format!("EDGE_CURVE('',#{va},#{vb},#{line_id},.T.)"))
    }

    fn plane_face(
        &mut self,
        origin_p: DVec3,
        normal: DVec3,
        ref_dir: DVec3,
        oriented_edges: &[(usize, bool)],
    ) -> usize {
        let n_u = normal.normalize();
        let r_u = ref_dir.normalize();
        let p_id = self.emit(&format!(
            "CARTESIAN_POINT('',({:.6},{:.6},{:.6}))",
            origin_p.x, origin_p.y, origin_p.z
        ));
        let n_id = self.emit(&format!(
            "DIRECTION('',({:.12},{:.12},{:.12}))",
            n_u.x, n_u.y, n_u.z
        ));
        let r_id = self.emit(&format!(
            "DIRECTION('',({:.12},{:.12},{:.12}))",
            r_u.x, r_u.y, r_u.z
        ));
        let ax = self.emit(&format!("AXIS2_PLACEMENT_3D('',#{p_id},#{n_id},#{r_id})"));
        let pl = self.emit(&format!("PLANE('',#{ax})"));
        let mut oe_ids = Vec::with_capacity(oriented_edges.len());
        for &(eid, fwd) in oriented_edges {
            let flag = if fwd { ".T." } else { ".F." };
            let oe = self.emit(&format!("ORIENTED_EDGE('',*,*,#{eid},{flag})"));
            oe_ids.push(format!("#{oe}"));
        }
        let eloop = self.emit(&format!("EDGE_LOOP('',({}))", oe_ids.join(",")));
        let fbound = self.emit(&format!("FACE_OUTER_BOUND('',#{eloop},.T.)"));
        self.emit(&format!("ADVANCED_FACE('',(#{fbound}),#{pl},.T.)"))
    }

    fn finish(mut self) -> String {
        let _ = writeln!(self.s, "ENDSEC;");
        let _ = writeln!(self.s, "END-ISO-10303-21;");
        self.s
    }
}

/// Builds a closed STEP solid by extruding a CCW 2D profile `(x, z)` along `Y ∈ [y0, y1]`.
fn build_extruded_xz_profile_step(
    name: &str,
    profile_xz: &[(f64, f64)],
    y0: f64,
    y1: f64,
) -> String {
    let mut w = StepWriter::new(name);

    let app_ctx = w.emit("APPLICATION_CONTEXT('automotive_design')");
    let prod_ctx = w.emit(&format!("PRODUCT_CONTEXT('',#{app_ctx},'mechanical')"));
    let prod = w.emit(&format!("PRODUCT('{name}','{name}','',(#{prod_ctx}))"));
    let pdf = w.emit(&format!("PRODUCT_DEFINITION_FORMATION('','',#{prod})"));
    let pdc = w.emit(&format!(
        "PRODUCT_DEFINITION_CONTEXT('part definition',#{app_ctx},'design')"
    ));
    let pd = w.emit(&format!("PRODUCT_DEFINITION('design','',#{pdf},#{pdc})"));
    let pds = w.emit(&format!("PRODUCT_DEFINITION_SHAPE('','',#{pd})"));
    let lu = w.emit("( LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.) )");
    let au = w.emit("( NAMED_UNIT(*) PLANE_ANGLE_UNIT() SI_UNIT($,.RADIAN.) )");
    let su = w.emit("( NAMED_UNIT(*) SI_UNIT($,.STERADIAN.) SOLID_ANGLE_UNIT() )");
    let unc = w.emit(&format!(
        "UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-07),#{lu},'distance_accuracy_value','')"
    ));
    let rep_ctx = w.emit(&format!(
        "( GEOMETRIC_REPRESENTATION_CONTEXT(3) GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#{unc})) GLOBAL_UNIT_ASSIGNED_CONTEXT((#{lu},#{au},#{su})) REPRESENTATION_CONTEXT('Context3D','3D') )"
    ));
    let origin = w.emit("CARTESIAN_POINT('',(0.,0.,0.))");
    let dir_z = w.emit("DIRECTION('',(0.,0.,1.))");
    let dir_x = w.emit("DIRECTION('',(1.,0.,0.))");
    let world_ax = w.emit(&format!(
        "AXIS2_PLACEMENT_3D('',#{origin},#{dir_z},#{dir_x})"
    ));

    let n = profile_xz.len();
    let mut cp_front = Vec::with_capacity(n);
    let mut cp_back = Vec::with_capacity(n);
    let mut v_front = Vec::with_capacity(n);
    let mut v_back = Vec::with_capacity(n);
    for &(x, z) in profile_xz {
        let pf = w.emit(&format!("CARTESIAN_POINT('',({x:.6},{y0:.6},{z:.6}))"));
        let pb = w.emit(&format!("CARTESIAN_POINT('',({x:.6},{y1:.6},{z:.6}))"));
        cp_front.push(pf);
        cp_back.push(pb);
        v_front.push(w.emit(&format!("VERTEX_POINT('',#{pf})")));
        v_back.push(w.emit(&format!("VERTEX_POINT('',#{pb})")));
    }

    let mut e_front = Vec::with_capacity(n);
    let mut e_back = Vec::with_capacity(n);
    let mut e_long = Vec::with_capacity(n);
    for i in 0..n {
        let j = (i + 1) % n;
        let (xi, zi) = profile_xz[i];
        let (xj, zj) = profile_xz[j];
        let d_prof = DVec3::new(xj - xi, 0.0, zj - zi);
        e_front.push(w.line_edge(v_front[i], v_front[j], cp_front[i], d_prof));
        e_back.push(w.line_edge(v_back[i], v_back[j], cp_back[i], d_prof));
        e_long.push(w.line_edge(
            v_front[i],
            v_back[i],
            cp_front[i],
            DVec3::new(0.0, y1 - y0, 0.0),
        ));
    }

    let mut face_ids = Vec::with_capacity(n + 2);
    let front_oe: Vec<(usize, bool)> = (0..n).map(|i| (e_front[i], true)).collect();
    face_ids.push(w.plane_face(DVec3::new(0.0, y0, 0.0), DVec3::NEG_Y, DVec3::X, &front_oe));
    let back_oe: Vec<(usize, bool)> = (0..n).rev().map(|i| (e_back[i], false)).collect();
    face_ids.push(w.plane_face(DVec3::new(0.0, y1, 0.0), DVec3::Y, DVec3::X, &back_oe));
    for i in 0..n {
        let j = (i + 1) % n;
        let (xi, zi) = profile_xz[i];
        let (xj, zj) = profile_xz[j];
        let dx = xj - xi;
        let dz = zj - zi;
        let out_n = DVec3::new(dz, 0.0, -dx).normalize();
        let oe = [
            (e_front[i], false),
            (e_long[i], true),
            (e_back[i], true),
            (e_long[j], false),
        ];
        face_ids.push(w.plane_face(DVec3::new(xi, y0, zi), out_n, DVec3::Y, &oe));
    }

    let face_list: Vec<String> = face_ids.iter().map(|id| format!("#{id}")).collect();
    let shell = w.emit(&format!("CLOSED_SHELL('',({}))", face_list.join(",")));
    let solid = w.emit(&format!("MANIFOLD_SOLID_BREP('{name}',#{shell})"));
    let rep = w.emit(&format!(
        "ADVANCED_BREP_SHAPE_REPRESENTATION('{name}',(#{world_ax},#{solid}),#{rep_ctx})"
    ));
    let _ = w.emit(&format!("SHAPE_DEFINITION_REPRESENTATION(#{pds},#{rep})"));
    w.finish()
}

#[test]
fn vertical_planar_face_extraction_height_inference_and_live_preview() {
    // Stepped block: base `[0, 32] x [-20, 20] x [0, 10]`, upper step `[0, 20] x [-20, 20] x [10, 20]`.
    let step_xz = [
        (0.0, 0.0),
        (32.0, 0.0),
        (32.0, 10.0),
        (20.0, 10.0),
        (20.0, 20.0),
        (0.0, 20.0),
    ];
    let step = build_extruded_xz_profile_step("step_block.step", &step_xz, -20.0, 20.0);
    let doc = MonstertruckKernel
        .load_step_bytes(
            "step_block.step",
            step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .unwrap();

    // Locate the single vertical planar step wall at `x = 20, z ∈ [10, 20]`, outward normal `+X`.
    let wall_fid: FaceId = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { origin_mm, normal }
                if normal.x > 0.99 && (origin_mm.x - 20.0).abs() < 0.05
            )
        })
        .expect("step block must contain vertical +X face at X=20")
        .id;

    let mut setup = Setup::new("s_step", "Step Setup", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27 {
            x: AxisAnchor::Min,
            y: AxisAnchor::Center,
            z: AxisAnchor::Min,
        },
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(32.0),
        depth_y: ParamLength::from_mm(40.0),
        height_z: ParamLength::from_mm(20.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromBottom {
            bottom_allowance: ParamLength::from_mm(0.0),
        },
    };
    let resolved = setup.resolve(&doc, DisplayUnit::Millimeter).unwrap();
    let binding = doc.bind_face(wall_fid).unwrap();

    let summary = extract_selection_features(
        &doc,
        &resolved,
        &[GeometrySelectionItem::PlanarFace {
            binding: binding.clone(),
        }],
    )
    .unwrap();
    assert_eq!(summary.features.len(), 1);
    match &summary.features[0] {
        ExtractedFeature25D::VerticalWall {
            wall_curve_wcs,
            start_outward_normal_xy,
            is_convex_arc,
            top_z_wcs,
            bottom_z_wcs,
            ..
        } => {
            assert!(!is_convex_arc);
            assert!((start_outward_normal_xy.x - 1.0).abs() < 1e-4);
            assert!((*top_z_wcs - 20.0).abs() < 1e-3);
            assert!((*bottom_z_wcs - 10.0).abs() < 1e-3);
            // Air (`+X`) must sit on the LEFT of `wall_curve_wcs` -> curve travels `-Y`!
            let (_, tan) = wall_curve_wcs.sample_at_fraction(0.5).unwrap();
            let left_n = DVec2::new(-tan.y, tan.x);
            assert!(
                left_n.dot(*start_outward_normal_xy) > 0.99,
                "air normal must sit on LEFT of wall_curve_wcs"
            );
        }
        other => panic!("expected VerticalWall, got {other:?}"),
    }
    assert!((summary.inferred_top_z_wcs - 20.0).abs() < 1e-3);
    assert!((summary.inferred_bottom_z_wcs - 10.0).abs() < 1e-3);

    // Verify live `BoundaryPreviewCache` emits a Planar2D clearing preview for vertical-wall Pocket2D.
    let tool = make_pocket_tool(6.0);
    let mut op = Operation::new("op_step", "Step Open Pocket", OperationKind::Pocket2D);
    op.tool_id = Some(tool.id.clone());
    op.preset_id = Some("al".to_string());
    op.selections
        .push(GeometrySelectionItem::PlanarFace { binding });
    op.heights.top = HeightSpec::new(HeightReference::FromSelection, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::FromSelection, 0.0);

    let mut cache = BoundaryPreviewCache::default();
    let overlay = cache
        .get_or_compute(&BoundaryPreviewInput {
            active: true,
            setup_idx: 0,
            op_idx: 0,
            cad_rev: 1,
            frame_geo_sig: 1,
            display_unit: DisplayUnit::Millimeter,
            doc: Some(&doc),
            sketches: &[],
            resolved_setup: &resolved,
            fixtures_frame: &resolved.frame,
            resolved_fixtures: &[],
            shared_avoid_regions: &[],
            op: &op,
            active_tool: Some(&tool),
            extracted: Some(&summary),
        })
        .expect("vertical-wall Pocket2D must emit a live BoundaryPreviewOverlay");
    match overlay.as_ref() {
        BoundaryPreviewOverlay::Planar2D {
            nominal_region,
            effective_region,
            show_effective,
            top_z_wcs,
            bottom_z_wcs,
            ..
        } => {
            assert!(*show_effective);
            assert!((*top_z_wcs - 20.0).abs() < 1e-3);
            assert!((*bottom_z_wcs - 10.0).abs() < 1e-3);
            // Air-side stock overhang is `12 mm x 40 mm = 480 mm²`!
            assert!(
                (nominal_region.total_area_mm2() - 480.0).abs() < 5.0,
                "expected ~480 mm² air-side nominal area, got {:.2}",
                nominal_region.total_area_mm2()
            );
            assert!(effective_region.total_area_mm2() > 480.0);
        }
        other => panic!("expected Planar2D overlay, got {other:?}"),
    }
}

#[test]
fn sloped_45_deg_chamfer_face_rejected_by_pocket2d_and_validation() {
    // 45° sloped chamfer block: `(0,0) -> (30,0) -> (30,10) -> (20,20) -> (0,20)`.
    let sloped_xz = [
        (0.0, 0.0),
        (30.0, 0.0),
        (30.0, 10.0),
        (20.0, 20.0),
        (0.0, 20.0),
    ];
    let step = build_extruded_xz_profile_step("sloped_block.step", &sloped_xz, -15.0, 15.0);
    let doc = MonstertruckKernel
        .load_step_bytes(
            "sloped_block.step",
            step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .unwrap();

    let sloped_fid = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { normal, .. }
                if normal.z.abs() > 0.5 && normal.z.abs() < 0.85
            )
        })
        .expect("sloped block must contain 45° planar face")
        .id;

    let mut setup = Setup::new("s_slope", "Slope Setup", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::BOTTOM_FRONT_LEFT,
    };
    let resolved = setup.resolve(&doc, DisplayUnit::Millimeter).unwrap();
    let binding = doc.bind_face(sloped_fid).unwrap();
    let tool = make_pocket_tool(6.0);

    let mut op = Operation::new("op_slope", "Sloped Pocket", OperationKind::Pocket2D);
    op.tool_id = Some(tool.id.clone());
    op.preset_id = Some("al".to_string());
    op.selections.push(GeometrySelectionItem::PlanarFace {
        binding: binding.clone(),
    });

    let cancel = AtomicBool::new(false);
    let err = generate_operation_toolpath_with_rest(&OperationGenRequest {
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
    .expect_err("sloped 45° face must fail Pocket2D toolpath generation");
    assert!(
        matches!(err, CamError::UnsupportedPocketFaceOrientation { .. }),
        "expected UnsupportedPocketFaceOrientation, got: {err:?}"
    );

    let summary = extract_selection_features(
        &doc,
        &resolved,
        &[GeometrySelectionItem::PlanarFace { binding }],
    )
    .unwrap();
    let eval_ctx = resolved.eval_context(DisplayUnit::Millimeter);
    let issues =
        validate_operation_extracted_geometry(&op, Some(&tool), &resolved, &summary, &eval_ctx);
    assert!(
        issues
            .iter()
            .any(|i| i.severity == CamValidationSeverity::Error),
        "expected blocking error issue for sloped face on Pocket2D, got: {issues:?}"
    );
}

#[test]
fn genuinely_narrow_slot_pocket_still_falls_back_to_linear_ramp() {
    let tool_d = 5.0;
    let (enc_w, enc_h) = (26.0, 6.2);

    let doc = CadDocument::empty();
    let mut sk = chip_sketch::SketchLayer::new("sk_slot", "Narrow Slot", "setup_1");
    sk.entities.push(chip_sketch::SketchEntityEntry {
        id: "ent_slot".to_string(),
        name: "Narrow Slot".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: chip_sketch::SketchEntity::new_polyline(rect_ccw_poly(0.0, 0.0, enc_w, enc_h)),
    });
    sk.rebuild_regions(None);
    let reg_id = sk.regions[0].id.clone();

    let mut setup = Setup::new("setup_1", "Top", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(40.0),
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

    let mut op = Operation::new("op_slot", "Narrow Slot", OperationKind::Pocket2D);
    op.tool_id = Some(tool.id.clone());
    op.preset_id = Some("al".to_string());
    op.selections.push(GeometrySelectionItem::SketchRegion {
        sketch_id: "sk_slot".to_string(),
        region_id: reg_id,
    });
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -4.0);
    op.passes.multiple_depths = false;
    op.linking.entry_mode = crate::EntryStrategy::HelicalRamp;
    op.linking.min_ramp_diameter = ParamLength::from_mm(2.0);
    if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
        p.boundary_mode = PocketBoundaryMode::SelectedPockets;
        p.strategy = PocketStrategyKind::ContourParallel;
        p.pass_order = PocketPassOrder::InsideOut;
        p.stepover = ParamLength::from_mm(2.0);
        p.finish_wall_pass = false;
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

    let helical_ramp_arcs = tp
        .segments_wcs
        .iter()
        .filter(|s| {
            matches!(
                s.motion,
                SegmentMotion3D::Arc {
                    role: MotionRole::Ramp,
                    ..
                }
            ) && s.end_wcs.z < s.start_wcs.z - 1e-4
        })
        .count();
    assert_eq!(helical_ramp_arcs, 0);
    assert!(
        tp.warnings
            .iter()
            .any(|w| w.contains("narrower than min helix diameter")),
        "expected linear-ramp fallback warning on genuinely narrow slot, got: {:?}",
        tp.warnings
    );
}

#[test]
fn rotary_open_pocket_preserves_axial_holding_stubs_and_clears_cross_axis_margin() {
    let outer = ArcPolyline2D {
        segments: vec![
            ArcSegment2D::Line {
                start: DVec2::new(-35.0, -12.0),
                end: DVec2::new(35.0, -12.0),
            },
            ArcSegment2D::Line {
                start: DVec2::new(35.0, -12.0),
                end: DVec2::new(35.0, 12.0),
            },
            ArcSegment2D::Line {
                start: DVec2::new(35.0, 12.0),
                end: DVec2::new(-35.0, 12.0),
            },
            ArcSegment2D::Line {
                start: DVec2::new(-35.0, 12.0),
                end: DVec2::new(-35.0, -12.0),
            },
        ],
        closed: true,
    };
    let all_open = [true, true, true, true];
    let stock_aabb = Aabb3 {
        min: DVec3::new(-45.0, -18.0, -18.0),
        max: DVec3::new(45.0, 18.0, 18.0),
    };
    let rot = ResolvedRotaryConfig {
        mode: RotaryDriveMode::Indexed3Plus1,
        axis: RotaryAxisKind::XAxis,
        direction: RotaryDirection::RightHandCcw,
        axis_letter: 'A',
        center_wcs: DVec3::ZERO,
        stock_u_min: -45.0,
        stock_u_max: 45.0,
        stock_outer_radius_mm: 25.5,
        clearance_radius_mm: 35.5,
        chuck_end_positive: false,
        chuck_u_min: -65.0,
        chuck_u_max: -45.0,
        chuck_radius_mm: 32.5,
        tailstock_tip_u_mm: None,
        unwind_mode: RotaryUnwindMode::WrapShortestPath,
    };

    let margin = open_edges_stock_margin_mm(&outer, &all_open, stock_aabb, Some(rot));
    assert!(
        (margin - 6.0).abs() < 1e-6,
        "expected 6.0 mm cross-axis margin ignoring axial stub, got {margin:.4}"
    );

    let tool_d = 6.0;
    let tool_r = 3.0;
    let d_finish = tool_r;
    let base_open_shift = 2.0 * tool_r + 0.5;
    let axial_overhang = tool_r + 0.5;
    let expanded = PocketRegion2D::from_face_with_open_extensions(
        &outer,
        &all_open,
        &[],
        base_open_shift + margin,
    );
    let clipped = clip_pocket_region_to_rotary_guards(
        expanded,
        outer.exact_aabb(),
        Some(rot),
        tool_d,
        d_finish,
        axial_overhang,
    );
    let bb = clipped.exact_aabb();
    assert!(
        (bb.min.x - (-35.0 - axial_overhang)).abs() < 1e-4
            && (bb.max.x - (35.0 + axial_overhang)).abs() < 1e-4,
        "expected axial bounds capped to feature ± {axial_overhang} mm, got [{:.3}, {:.3}]",
        bb.min.x,
        bb.max.x
    );
    assert!(
        bb.min.y <= -18.0 - tool_r && bb.max.y >= 18.0 + tool_r,
        "expected full cross-axis stock clearing beyond ±18 mm stock edges, got [{:.3}, {:.3}]",
        bb.min.y,
        bb.max.y
    );
}
