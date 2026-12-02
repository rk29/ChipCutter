//! Rule 3 BDD steps for Stepped Edge Chamfering, Curve Trace Engraving, Two-Stage Flat-Depth
//! V-Carving, and V-Inlay Male Plugs
//! (`chamfer_and_engraving.feature`, `vcarve_clearing_and_inlay.feature`).

use chip_cad::{CadDocument, CadKernel, MonstertruckKernel, SurfaceKind};
use chip_cam::{
    BoxAnchor27, ChamferSourceMode, ChamferTraceMode, ContourCompensation, FixedBoxXyAlign,
    FixedBoxZAlign, GeneratedToolpath, GeometrySelectionItem, HeightReference, HeightSpec,
    MotionRole, Operation, OperationKind, SegmentMotion3D, Setup, StockConfig, StrategyParams,
    VCarveClearingKind, VCarveInlayMode, WcsOriginMode, WorkOffsetSlot,
};
use chip_math::{ArcPolyline2D, DEFAULT_TESS_CHORD_TOL_MM, DVec2, ParamLength};
use chip_project::{ModelEntry, ProjectDocument, compute_sha256_hex};
use chip_sketch::{SketchEntity, SketchEntityEntry, SketchLayer};
use monstertruck_modeling::{Face, Point3, Shell, Solid, Vector3, Wire, builder};

use crate::{
    registry::{StepError, StepRegistry},
    steps::common::{
        active_op_toolpath, chamfer_mill, closed_polygon_polyline, cutting_xy_aabb, flat_endmill,
        is_cut_or_finish_motion, open_polyline, rect_ccw_centered, serialize_solid_step,
    },
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    // File 7: chamfer_and_engraving.feature
    reg.given(
        "a setup with a stepped part configured with an edge chamfer operation whose tip depth stays clear of the adjacent lower floor",
        given_setup_with_stepped_edge_chamfer,
    );
    reg.then(
        "the chamfer toolpath cuts along the offset upper edge at the exact chamfer tip depth strictly above the adjacent lower floor",
        then_edge_chamfer_clear_of_adjacent_floor,
    );
    reg.given(
        "a setup on flat stock with open single-line strokes configured for a curve trace engraving operation at a positive cutting depth",
        given_setup_with_curve_trace_engraving,
    );
    reg.then(
        "the engraving toolpath traces every open stroke along its centerline at the configured cutting depth and retracts between strokes",
        then_curve_trace_follows_open_strokes_at_depth,
    );

    // File 8: vcarve_clearing_and_inlay.feature
    reg.given(
        "a setup on flat stock with a wide closed vector shape configured for two-stage flat-depth V-Carving with a clearing endmill and a V-bit",
        given_setup_with_two_stage_flat_vcarve,
    );
    reg.then(
        "the clearing endmill clears the flat-bottom interior at the configured carve depth inset from the bevel walls",
        then_vcarve_clearing_endmill_clears_interior_inset,
    );
    reg.then(
        "the V-bit finishes the perimeter bevels and corners down to the configured carve depth without cutting outside the outline",
        then_vcarve_vbit_finishes_bevels_inside_outline,
    );
    reg.given(
        "a setup on flat stock with an asymmetric closed vector shape configured for a V-inlay male plug with a start depth and glue gap",
        given_setup_with_vcarve_male_plug_inlay,
    );
    reg.then(
        "the V-inlay male plug toolpath carves a bordered pocket down to the combined start depth and glue gap around the mirrored plug",
        then_inlay_plug_carves_bordered_pocket_to_depth,
    );
    reg.then(
        "the uncut raised plug matches the horizontally mirrored outline inset for the V-bit bevel at the start depth",
        then_inlay_plug_matches_mirrored_eroded_outline,
    );
}

// ── Stepped Boss STEP Builder ────────────────────────────────────────────────────────────────────

/// Builds a manifold stepped boss STEP solid:
/// base block `[0..base_x] × [0..base_y] × [0..base_h]` with centered raised boss
/// `[margin..base_x-margin] × [margin..base_y-margin] × [base_h..base_h+boss_h]`.
fn build_stepped_boss_step(
    base_x: f64,
    base_y: f64,
    base_h: f64,
    margin: f64,
    boss_h: f64,
) -> Result<String, StepError> {
    let v0 = builder::vertex(Point3::new(0.0, 0.0, 0.0));
    let v1 = builder::vertex(Point3::new(base_x, 0.0, 0.0));
    let v2 = builder::vertex(Point3::new(base_x, base_y, 0.0));
    let v3 = builder::vertex(Point3::new(0.0, base_y, 0.0));
    let outer_wire: Wire = vec![
        builder::line(&v0, &v1),
        builder::line(&v1, &v2),
        builder::line(&v2, &v3),
        builder::line(&v3, &v0),
    ]
    .into();
    let base_face = builder::try_attach_plane(vec![outer_wire])
        .map_err(|e| StepError::Execution(format!("stepped base plane: {e}")))?;
    let base_solid = builder::extrude(&base_face, Vector3::new(0.0, 0.0, base_h));
    let mut shell_faces: Vec<Face> = base_solid
        .into_boundaries()
        .into_iter()
        .next()
        .ok_or_else(|| StepError::Execution("missing base shell".to_string()))?
        .into_iter()
        .collect();
    let old_top = shell_faces
        .pop()
        .ok_or_else(|| StepError::Execution("empty base shell".to_string()))?;
    let mut step_wires = old_top.boundaries();

    // Raised boss extruded upward from `z = base_h` to `z = base_h + boss_h`
    let b0 = builder::vertex(Point3::new(margin, margin, base_h));
    let b1 = builder::vertex(Point3::new(base_x - margin, margin, base_h));
    let b2 = builder::vertex(Point3::new(base_x - margin, base_y - margin, base_h));
    let b3 = builder::vertex(Point3::new(margin, base_y - margin, base_h));
    let boss_wire: Wire = vec![
        builder::line(&b0, &b1),
        builder::line(&b1, &b2),
        builder::line(&b2, &b3),
        builder::line(&b3, &b0),
    ]
    .into();
    let boss_base = builder::try_attach_plane(vec![boss_wire])
        .map_err(|e| StepError::Execution(format!("boss base plane: {e}")))?;
    let boss_solid = builder::extrude(&boss_base, Vector3::new(0.0, 0.0, boss_h));
    let mut boss_faces: Vec<Face> = boss_solid
        .into_boundaries()
        .into_iter()
        .next()
        .ok_or_else(|| StepError::Execution("missing boss shell".to_string()))?
        .into_iter()
        .collect();
    // Remove the bottom face of the boss (index 0) where it joins `old_top`
    let boss_bottom = boss_faces.remove(0);
    let boss_footprint_wire = boss_bottom
        .boundaries()
        .into_iter()
        .next()
        .ok_or_else(|| StepError::Execution("missing boss footprint wire".to_string()))?;
    // `boss_bottom` faces -Z (CW viewed from +Z), which is already the right hole winding for `step_wires` (+Z top face)!
    step_wires.push(boss_footprint_wire);

    let step_face = builder::try_attach_plane(step_wires)
        .map_err(|e| StepError::Execution(format!("stepped flange face: {e}")))?;
    shell_faces.push(step_face);
    shell_faces.extend(boss_faces);

    let shell: Shell = shell_faces.into();
    let solid = Solid::try_new(vec![shell])
        .map_err(|e| StepError::Execution(format!("non-manifold stepped boss solid: {e}")))?;
    serialize_solid_step(solid, "bdd_stepped_boss.step")
}

// ── File 7: Edge Chamfering & Curve Trace Engraving ──────────────────────────────────────────────

fn given_setup_with_stepped_edge_chamfer(world: &mut BddWorld) -> Result<(), StepError> {
    let base_x = world.rng.f64_step("chamf_base_x_mm", 64.0, 80.0, 4.0);
    let base_y = world.rng.f64_step("chamf_base_y_mm", 52.0, 68.0, 4.0);
    let base_h = world.rng.f64_step("chamf_base_h_mm", 6.0, 10.0, 2.0);
    let margin = world.rng.f64_step("chamf_margin_mm", 10.0, 14.0, 2.0);
    let boss_h = world.rng.f64_step("chamf_boss_h_mm", 6.0, 10.0, 1.0);
    let chamfer_w = world.rng.f64_step("chamf_width_mm", 0.6, 1.4, 0.2);
    let tip_offset = world.rng.f64_step("chamf_tip_offset_mm", 0.4, 1.0, 0.2);
    let tip_dia = world.rng.f64_step("chamf_tip_dia_mm", 0.2, 0.8, 0.2);
    let included_deg = 90.0;

    let step = build_stepped_boss_step(base_x, base_y, base_h, margin, boss_h)?;
    let doc = MonstertruckKernel
        .load_step_bytes(
            "bdd_stepped_boss.step",
            step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("load stepped boss STEP: {e}")))?;
    let sha = compute_sha256_hex(step.as_bytes());

    let top_z_world = base_h + boss_h;
    let boss_top_face = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { origin_mm, normal }
                    if normal.z > 0.99 && (origin_mm.z - top_z_world).abs() < 0.05
            )
        })
        .ok_or_else(|| StepError::Execution("missing raised boss top planar face".to_string()))?;
    let boss_bind = doc
        .bind_face(boss_top_face.id)
        .ok_or_else(|| StepError::Execution("bind boss top face".to_string()))?;

    let chamfer_mill_tool = chamfer_mill("chamf_tool", 1, 10.0, included_deg)
        .tip_diameter(tip_dia)
        .flute_length(18.0)
        .shank_diameter(6.35)
        .build();
    let mut project = ProjectDocument::new("Stepped Edge Chamfering Project");
    project
        .models
        .push(ModelEntry::new("model_1", "bdd_stepped_boss.step", &sha));
    world.set_primary_model_bytes("bdd_stepped_boss.step", step.into_bytes());
    project.ensure_tool_embedded(&chamfer_mill_tool);

    let mut setup = Setup::new("setup_1", "Setup 1 — Edge Chamfer", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(0.0),
        side_neg_x: ParamLength::from_mm(0.0),
        side_pos_y: ParamLength::from_mm(0.0),
        side_neg_y: ParamLength::from_mm(0.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(0.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(top_z_world),
        round_increment_mm: None,
    };

    let mut op = Operation::new(
        "op_chamfer",
        "Boss Top Edge Chamfer",
        OperationKind::ChamferTrace,
    );
    op.tool_id = Some(chamfer_mill_tool.id.clone());
    op.preset_id = chamfer_mill_tool.presets.first().map(|p| p.id.clone());
    op.selections
        .push(GeometrySelectionItem::PlanarFace { binding: boss_bind });
    op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -boss_h);
    if let StrategyParams::ChamferTrace(p) = op.strategy_mut() {
        p.mode = ChamferTraceMode::EdgeChamfer;
        p.chamfer_source = ChamferSourceMode::SharpEdge {
            width: ParamLength::from_mm(chamfer_w),
        };
        p.tip_offset = ParamLength::from_mm(tip_offset);
        p.check_adjacent_walls = true;
    }

    setup.operations.push(op);
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.cam_2d.chamfer_width_mm = chamfer_w;
    world.cam_2d.chamfer_tip_offset_mm = tip_offset;
    world.cam_2d.chamfer_tip_dia_mm = tip_dia;
    world.cam_2d.chamfer_included_deg = included_deg;
    world.cam_2d.chamfer_upper_z_wcs = 0.0;
    world.cam_2d.chamfer_lower_floor_z_wcs = -boss_h;
    world.cam_2d.chamfer_boss_half_x_mm = 0.5 * base_x - margin;
    world.cam_2d.chamfer_boss_half_y_mm = 0.5 * base_y - margin;
    Ok(())
}

/// Expected geometry & kinematics parameters for edge chamfering verification.
#[derive(Debug, Clone, Copy)]
pub struct EdgeChamferExpectation {
    pub upper_z_wcs: f64,
    pub lower_floor_z_wcs: f64,
    pub chamfer_w: f64,
    pub tip_offset: f64,
    pub tip_dia: f64,
    pub included_deg: f64,
    pub boss_half_x: f64,
    pub boss_half_y: f64,
}

/// Verifies edge chamfer tip Z and radial offset are exact and strictly above `lower_floor_z_wcs`.
/// Exposed publicly for negative unit testing.
pub fn verify_edge_chamfer_kinematics_and_floor_clearance(
    tp: &GeneratedToolpath,
    exp: &EdgeChamferExpectation,
) -> Result<(), StepError> {
    let theta = 0.5 * exp.included_deg.to_radians();
    let expected_tip_z = exp.upper_z_wcs - (exp.chamfer_w / theta.tan() + exp.tip_offset);
    let expected_rad_off = 0.5 * exp.tip_dia + exp.tip_offset * theta.tan();
    let expected_hx = exp.boss_half_x + expected_rad_off;
    let expected_hy = exp.boss_half_y + expected_rad_off;

    let mut cut_count = 0usize;
    let mut max_abs_x = 0.0_f64;
    let mut max_abs_y = 0.0_f64;
    for seg in &tp.segments_wcs {
        if !is_cut_or_finish_motion(seg) {
            continue;
        }
        cut_count += 1;
        for pt in [seg.start_wcs, seg.sample_point(0.5), seg.end_wcs] {
            if (pt.z - expected_tip_z).abs() > 0.03 {
                return Err(StepError::Assertion(format!(
                    "chamfer cut Z={:.4} mm != expected tip Z={expected_tip_z:.4} mm",
                    pt.z
                )));
            }
            if pt.z <= exp.lower_floor_z_wcs + 0.05 {
                return Err(StepError::Assertion(format!(
                    "chamfer cut Z={:.4} mm collided with or failed to clear lower floor Z={:.4} mm",
                    pt.z, exp.lower_floor_z_wcs
                )));
            }
            max_abs_x = max_abs_x.max(pt.x.abs());
            max_abs_y = max_abs_y.max(pt.y.abs());
        }
    }
    if cut_count == 0 {
        return Err(StepError::Assertion(
            "edge chamfer produced zero cutting segments".to_string(),
        ));
    }
    if (max_abs_x - expected_hx).abs() > 0.15 || (max_abs_y - expected_hy).abs() > 0.15 {
        return Err(StepError::Assertion(format!(
            "chamfer radial offset bounds ({max_abs_x:.3}, {max_abs_y:.3}) != expected ({expected_hx:.3}, {expected_hy:.3})"
        )));
    }
    Ok(())
}

fn then_edge_chamfer_clear_of_adjacent_floor(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cam_2d;
    let tp = active_op_toolpath(world, 0)?;
    verify_edge_chamfer_kinematics_and_floor_clearance(
        &tp,
        &EdgeChamferExpectation {
            upper_z_wcs: st.chamfer_upper_z_wcs,
            lower_floor_z_wcs: st.chamfer_lower_floor_z_wcs,
            chamfer_w: st.chamfer_width_mm,
            tip_offset: st.chamfer_tip_offset_mm,
            tip_dia: st.chamfer_tip_dia_mm,
            included_deg: st.chamfer_included_deg,
            boss_half_x: st.chamfer_boss_half_x_mm,
            boss_half_y: st.chamfer_boss_half_y_mm,
        },
    )
}

fn given_setup_with_curve_trace_engraving(world: &mut BddWorld) -> Result<(), StepError> {
    let span = world.rng.f64_step("trace_span_mm", 20.0, 36.0, 4.0);
    let depth = world.rng.f64_step("trace_depth_mm", 0.3, 1.2, 0.15);
    let gap = world.rng.f64_step("trace_gap_mm", 8.0, 14.0, 2.0);

    // Two disconnected open single-line strokes (a V-chevron and an open horizontal bar)
    let stroke_a = open_polyline(&[
        DVec2::new(-0.5 * span, -0.5 * gap),
        DVec2::new(0.0, 0.5 * gap),
        DVec2::new(0.5 * span, -0.5 * gap),
    ]);
    let stroke_b = open_polyline(&[
        DVec2::new(-0.4 * span, -gap - 4.0),
        DVec2::new(0.4 * span, -gap - 4.0),
    ]);

    let engraver = chamfer_mill("trace_vbit", 1, 6.0, 60.0)
        .tip_diameter(0.2)
        .flute_length(18.0)
        .build();
    let mut project = ProjectDocument::new("Curve Trace Engraving Project");
    project.ensure_tool_embedded(&engraver);

    let mut sk = SketchLayer::new("sk_trace", "Single-Line Strokes", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "stroke_a".to_string(),
        name: "Stroke A".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(stroke_a.clone()),
    });
    sk.entities.push(SketchEntityEntry {
        id: "stroke_b".to_string(),
        name: "Stroke B".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(stroke_b.clone()),
    });
    project.sketches.push(sk);

    let mut setup = Setup::new("setup_1", "Setup 1 — Engraving", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(span + 24.0),
        depth_y: ParamLength::from_mm(gap * 2.0 + 28.0),
        height_z: ParamLength::from_mm(10.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromTop {
            top_allowance: ParamLength::from_mm(0.0),
        },
    };

    let mut op = Operation::new("op_trace", "Curve Trace", OperationKind::ChamferTrace);
    op.tool_id = Some(engraver.id.clone());
    op.preset_id = engraver.presets.first().map(|p| p.id.clone());
    op.selections = vec![
        GeometrySelectionItem::SketchEntity {
            sketch_id: "sk_trace".to_string(),
            entity_id: "stroke_a".to_string(),
            reverse: false,
            side_flip: false,
        },
        GeometrySelectionItem::SketchEntity {
            sketch_id: "sk_trace".to_string(),
            entity_id: "stroke_b".to_string(),
            reverse: false,
            side_flip: false,
        },
    ];
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -depth);
    op.heights.retract = HeightSpec::new(HeightReference::StockTop, 5.0);
    op.passes.multiple_depths = false;
    if let StrategyParams::ChamferTrace(p) = op.strategy_mut() {
        p.mode = ChamferTraceMode::CurveTrace;
        p.trace_compensation = ContourCompensation::CenterOff;
    }

    setup.operations.push(op);
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(CadDocument::empty());
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.cam_2d.trace_strokes = vec![stroke_a, stroke_b];
    world.cam_2d.trace_depth_mm = depth;
    world.cam_2d.trace_retract_z_wcs = 5.0;
    Ok(())
}

/// Verifies curve trace cutting moves lie on the open stroke centerlines at `-depth` and retract between strokes.
/// Exposed publicly for negative unit testing.
pub fn verify_curve_trace_strokes(
    tp: &GeneratedToolpath,
    strokes: &[ArcPolyline2D],
    depth_mm: f64,
    retract_z_wcs: f64,
) -> Result<(), StepError> {
    let expected_z = -depth_mm;
    let mut stroke_hit = vec![false; strokes.len()];
    let mut cut_count = 0usize;
    let mut retracts_after_cut = 0usize;

    for seg in &tp.segments_wcs {
        match seg.motion {
            SegmentMotion3D::Linear {
                role: MotionRole::Cut | MotionRole::FinishCut,
                ..
            } => {
                cut_count += 1;
                for t in [0.0, 0.5, 1.0] {
                    let pt = seg.sample_point(t);
                    if (pt.z - expected_z).abs() > 0.02 {
                        return Err(StepError::Assertion(format!(
                            "curve trace cut Z={:.4} mm != expected {expected_z:.4} mm",
                            pt.z
                        )));
                    }
                    let p2 = DVec2::new(pt.x, pt.y);
                    let mut best_dist = f64::INFINITY;
                    let mut best_idx = None;
                    for (si, st) in strokes.iter().enumerate() {
                        if let Some(proj) = st.project_point(p2)
                            && proj.distance_mm < best_dist
                        {
                            best_dist = proj.distance_mm;
                            best_idx = Some(si);
                        }
                    }
                    if best_dist > 0.05 {
                        return Err(StepError::Assertion(format!(
                            "curve trace cut point ({:.2}, {:.2}) deviated {best_dist:.3} mm from all strokes",
                            p2.x, p2.y
                        )));
                    }
                    if let Some(idx) = best_idx {
                        stroke_hit[idx] = true;
                    }
                }
            }
            SegmentMotion3D::Rapid
                if seg.start_wcs.z <= expected_z + 0.1 && seg.end_wcs.z >= retract_z_wcs - 0.1 =>
            {
                retracts_after_cut += 1;
            }
            _ => {}
        }
    }

    if cut_count == 0 {
        return Err(StepError::Assertion(
            "curve trace engraving produced zero cutting moves".to_string(),
        ));
    }
    if !stroke_hit.iter().all(|&h| h) {
        return Err(StepError::Assertion(format!(
            "curve trace missed one or more strokes: {stroke_hit:?}"
        )));
    }
    if retracts_after_cut < strokes.len() {
        return Err(StepError::Assertion(format!(
            "expected at least {} retracts to Z={retract_z_wcs:.1} mm for {} disconnected strokes, found {retracts_after_cut}",
            strokes.len(),
            strokes.len()
        )));
    }
    Ok(())
}

fn then_curve_trace_follows_open_strokes_at_depth(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cam_2d;
    let tp = active_op_toolpath(world, 0)?;
    verify_curve_trace_strokes(
        &tp,
        &st.trace_strokes,
        st.trace_depth_mm,
        st.trace_retract_z_wcs,
    )
}

// ── File 8: Two-Stage Flat-Depth V-Carving & V-Inlay Male Plugs ──────────────────────────────────

fn given_setup_with_two_stage_flat_vcarve(world: &mut BddWorld) -> Result<(), StepError> {
    let shape_w = world.rng.f64_step("vc_wide_w_mm", 38.0, 50.0, 4.0);
    let shape_h = world.rng.f64_step("vc_wide_h_mm", 28.0, 38.0, 2.0);
    let flat_depth = world.rng.f64_step("vc_flat_depth_mm", 2.0, 3.5, 0.5);
    let angle_deg = *world
        .rng
        .pick("vc_two_stage_angle", &[60.0_f64, 90.0_f64])
        .ok_or_else(|| StepError::Execution("pick V-bit angle".to_string()))?;
    let clear_d = world.rng.f64_step("vc_clear_d_mm", 3.0, 4.0, 0.5);

    let contour = rect_ccw_centered(0.0, 0.0, shape_w, shape_h);
    let vbit = chamfer_mill("vc_vbit", 2, 12.7, angle_deg)
        .tip_diameter(0.1)
        .flute_length(18.0)
        .shank_diameter(6.35)
        .build();
    let clear_mill = flat_endmill("vc_clear_flat", 1, clear_d)
        .overall_length(60.0)
        .build();

    let mut project = ProjectDocument::new("Two-Stage Flat-Depth V-Carve Project");
    project.ensure_tool_embedded(&clear_mill);
    project.ensure_tool_embedded(&vbit);

    let mut sk = SketchLayer::new("sk_vc_wide", "Wide Plaque Shape", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "ent_wide".to_string(),
        name: "Wide Shape".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(contour.clone()),
    });
    sk.rebuild_regions(None);
    let reg_id = sk
        .regions
        .first()
        .map(|r| r.id.clone())
        .ok_or_else(|| StepError::Execution("missing wide V-Carve region".to_string()))?;
    project.sketches.push(sk);

    let mut setup = Setup::new(
        "setup_1",
        "Setup 1 — Two-Stage V-Carve",
        WorkOffsetSlot::G54,
    );
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(shape_w + 20.0),
        depth_y: ParamLength::from_mm(shape_h + 20.0),
        height_z: ParamLength::from_mm(16.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromTop {
            top_allowance: ParamLength::from_mm(0.0),
        },
    };

    let mut op = Operation::new("op_vcarve_2stage", "Flat V-Carve", OperationKind::VCarve);
    op.tool_id = Some(vbit.id.clone());
    op.preset_id = vbit.presets.first().map(|p| p.id.clone());
    op.selections.push(GeometrySelectionItem::SketchRegion {
        sketch_id: "sk_vc_wide".to_string(),
        region_id: reg_id,
    });
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -(flat_depth + 2.0));
    op.passes.multiple_depths = false;
    if let StrategyParams::VCarve(p) = op.strategy_mut() {
        p.flat_depth = Some(ParamLength::from_mm(flat_depth));
        p.clearing_tool_id = Some(clear_mill.id.clone());
        p.clearing_preset_id = clear_mill.presets.first().map(|pr| pr.id.clone());
        p.clearing_strategy = VCarveClearingKind::ContourParallel;
        p.clearing_radial_allowance = ParamLength::from_mm(0.1);
        p.inlay_mode = VCarveInlayMode::Disabled;
    }

    setup.operations.push(op);
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(CadDocument::empty());
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.cam_2d.vcarve_flat_depth_mm = flat_depth;
    world.cam_2d.vcarve_angle_deg = angle_deg;
    world.cam_2d.vcarve_tip_dia_mm = 0.1;
    world.cam_2d.vcarve_clear_tool_id = clear_mill.id.0;
    world.cam_2d.vcarve_clear_tool_r_mm = 0.5 * clear_d;
    world.cam_2d.vcarve_shape_half_w_mm = 0.5 * shape_w;
    world.cam_2d.vcarve_shape_half_h_mm = 0.5 * shape_h;
    world.cam_2d.vcarve_contour_wcs = Some(contour);
    Ok(())
}

fn then_vcarve_clearing_endmill_clears_interior_inset(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let st = &world.cam_2d;
    let tp = active_op_toolpath(world, 0)?;
    let stage1 = tp.clearing_stage.as_ref().ok_or_else(|| {
        StepError::Assertion(
            "two-stage V-Carve did not generate Stage 1 clearing_stage".to_string(),
        )
    })?;
    if stage1.tool_id.0 != st.vcarve_clear_tool_id {
        return Err(StepError::Assertion(format!(
            "Stage 1 clearing tool_id '{}' != expected '{}'",
            stage1.tool_id.0, st.vcarve_clear_tool_id
        )));
    }

    let tan_theta = (0.5 * st.vcarve_angle_deg).to_radians().tan();
    let bevel_r = st.vcarve_flat_depth_mm * tan_theta + 0.5 * st.vcarve_tip_dia_mm;
    let max_x = st.vcarve_shape_half_w_mm - bevel_r - st.vcarve_clear_tool_r_mm + 0.25;
    let max_y = st.vcarve_shape_half_h_mm - bevel_r - st.vcarve_clear_tool_r_mm + 0.25;

    let (aabb, min_z) = cutting_xy_aabb(&stage1.toolpath).ok_or_else(|| {
        StepError::Assertion("Stage 1 clearing endmill produced zero cutting passes".to_string())
    })?;
    if (min_z - (-st.vcarve_flat_depth_mm)).abs() > 0.05 {
        return Err(StepError::Assertion(format!(
            "Stage 1 flat clearing Z={min_z:.3} mm != expected -{:.3} mm",
            st.vcarve_flat_depth_mm
        )));
    }
    if aabb.min.x < -max_x || aabb.max.x > max_x || aabb.min.y < -max_y || aabb.max.y > max_y {
        return Err(StepError::Assertion(format!(
            "Stage 1 clearing cuts [{:.2}..{:.2}] x [{:.2}..{:.2}] encroached on V-bit bevel walls (±{max_x:.2}, ±{max_y:.2})",
            aabb.min.x, aabb.max.x, aabb.min.y, aabb.max.y
        )));
    }
    Ok(())
}

fn then_vcarve_vbit_finishes_bevels_inside_outline(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cam_2d;
    let tp = active_op_toolpath(world, 0)?;
    let tan_theta = (0.5 * st.vcarve_angle_deg).to_radians().tan();
    let r_tip = 0.5 * st.vcarve_tip_dia_mm;

    let mut cut_count = 0usize;
    let mut min_z = f64::INFINITY;
    for seg in &tp.segments_wcs {
        if !is_cut_or_finish_motion(seg) {
            continue;
        }
        cut_count += 1;
        for t in [0.0, 0.5, 1.0] {
            let p = seg.sample_point(t);
            min_z = min_z.min(p.z);
            if p.z < -st.vcarve_flat_depth_mm - 0.05 {
                return Err(StepError::Assertion(format!(
                    "Stage 2 V-bit cut Z={:.3} mm exceeded flat depth -{:.3} mm",
                    p.z, st.vcarve_flat_depth_mm
                )));
            }
            let depth = (-p.z).max(0.0);
            let groove_r = r_tip + depth * tan_theta;
            if p.x.abs() + groove_r > st.vcarve_shape_half_w_mm + 0.25
                || p.y.abs() + groove_r > st.vcarve_shape_half_h_mm + 0.25
            {
                return Err(StepError::Assertion(format!(
                    "Stage 2 V-bit groove at ({:.2}, {:.2}, z={:.2}, r={groove_r:.2}) extended outside outline ±({:.2}, {:.2})",
                    p.x, p.y, p.z, st.vcarve_shape_half_w_mm, st.vcarve_shape_half_h_mm
                )));
            }
        }
    }
    if cut_count == 0 {
        return Err(StepError::Assertion(
            "Stage 2 V-bit produced zero finishing passes".to_string(),
        ));
    }
    if (min_z - (-st.vcarve_flat_depth_mm)).abs() > 0.15 {
        return Err(StepError::Assertion(format!(
            "Stage 2 V-bit min Z={min_z:.3} mm did not reach flat depth -{:.3} mm",
            st.vcarve_flat_depth_mm
        )));
    }
    Ok(())
}

fn given_setup_with_vcarve_male_plug_inlay(world: &mut BddWorld) -> Result<(), StepError> {
    // Asymmetric L-shape centered around X = 0 (vertical bar on the LEFT `-X`, foot extending `+X` on bottom)
    // so horizontal X-mirroring moves the vertical bar to the RIGHT (`+X`)!
    let w = world.rng.f64_step("inlay_w_mm", 28.0, 36.0, 4.0);
    let h = world.rng.f64_step("inlay_h_mm", 28.0, 36.0, 4.0);
    let arm = world.rng.f64_step("inlay_arm_mm", 10.0, 14.0, 2.0);
    let start_depth = world.rng.f64_step("inlay_start_depth_mm", 2.0, 3.0, 0.5);
    let glue_gap = world.rng.f64_step("inlay_glue_gap_mm", 1.0, 2.0, 0.5);
    let border_margin = world.rng.f64_step("inlay_border_mm", 3.0, 5.0, 1.0);
    let angle_deg = 60.0;
    let tip_dia = 0.0;

    let hx = 0.5 * w;
    let hy = 0.5 * h;
    let l_shape = closed_polygon_polyline(&[
        DVec2::new(-hx, -hy),
        DVec2::new(hx, -hy),
        DVec2::new(hx, -hy + arm),
        DVec2::new(-hx + arm, -hy + arm),
        DVec2::new(-hx + arm, hy),
        DVec2::new(-hx, hy),
    ]);
    let artwork_aabb = l_shape.exact_aabb();

    // Unmirrored top-left arm center is `(-hx + 0.5*arm, +hy - 0.5*arm)`.
    // After X-mirroring about center X = 0, the raised plug island's upper arm is at `(+hx - 0.5*arm, +hy - 0.5*arm)`!
    let mirrored_solid_probe = DVec2::new(hx - 0.5 * arm, hy - 0.5 * arm);
    let unmirrored_only_probe = DVec2::new(-hx + 0.5 * arm, hy - 0.5 * arm);

    let vbit = chamfer_mill("inlay_vbit", 1, 12.7, angle_deg)
        .tip_diameter(tip_dia)
        .flute_length(18.0)
        .shank_diameter(6.35)
        .build();
    let mut project = ProjectDocument::new("V-Inlay Male Plug Project");
    project.ensure_tool_embedded(&vbit);

    let mut sk = SketchLayer::new("sk_inlay", "Asymmetric Inlay Artwork", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "ent_l_shape".to_string(),
        name: "Asymmetric L".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(l_shape),
    });
    sk.rebuild_regions(None);
    let reg_id = sk
        .regions
        .first()
        .map(|r| r.id.clone())
        .ok_or_else(|| StepError::Execution("missing inlay sketch region".to_string()))?;
    project.sketches.push(sk);

    let mut setup = Setup::new(
        "setup_1",
        "Setup 1 — V-Inlay Male Plug",
        WorkOffsetSlot::G54,
    );
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(w + 30.0),
        depth_y: ParamLength::from_mm(h + 30.0),
        height_z: ParamLength::from_mm(16.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromTop {
            top_allowance: ParamLength::from_mm(0.0),
        },
    };

    let mut op = Operation::new("op_inlay_plug", "V-Inlay Male Plug", OperationKind::VCarve);
    op.tool_id = Some(vbit.id.clone());
    op.preset_id = vbit.presets.first().map(|p| p.id.clone());
    op.selections.push(GeometrySelectionItem::SketchRegion {
        sketch_id: "sk_inlay".to_string(),
        region_id: reg_id,
    });
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -(start_depth + glue_gap + 2.0));
    op.passes.multiple_depths = false;
    if let StrategyParams::VCarve(p) = op.strategy_mut() {
        p.flat_depth = None;
        p.clearing_tool_id = None;
        p.inlay_mode = VCarveInlayMode::MalePlug {
            start_depth: ParamLength::from_mm(start_depth),
            glue_gap_bottom: ParamLength::from_mm(glue_gap),
            border_margin: ParamLength::from_mm(border_margin),
            auto_mirror_x: true,
        };
    }

    setup.operations.push(op);
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(CadDocument::empty());
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.cam_2d.inlay_start_depth_mm = start_depth;
    world.cam_2d.inlay_glue_gap_mm = glue_gap;
    world.cam_2d.inlay_border_margin_mm = border_margin;
    world.cam_2d.inlay_angle_deg = angle_deg;
    world.cam_2d.inlay_tip_dia_mm = tip_dia;
    world.cam_2d.inlay_artwork_aabb = Some(artwork_aabb);
    world.cam_2d.inlay_mirrored_solid_probe = mirrored_solid_probe;
    world.cam_2d.inlay_unmirrored_only_probe = unmirrored_only_probe;
    Ok(())
}

fn then_inlay_plug_carves_bordered_pocket_to_depth(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cam_2d;
    let tp = active_op_toolpath(world, 0)?;
    let art = st
        .inlay_artwork_aabb
        .ok_or_else(|| StepError::MissingState("inlay_artwork_aabb".to_string()))?;
    let expected_depth = st.inlay_start_depth_mm + st.inlay_glue_gap_mm;

    let (aabb, min_z) = cutting_xy_aabb(&tp)
        .ok_or_else(|| StepError::Assertion("V-Inlay male plug produced zero cuts".to_string()))?;
    if (min_z - (-expected_depth)).abs() > 0.1 {
        return Err(StepError::Assertion(format!(
            "V-Inlay male plug depth Z={min_z:.3} mm != expected combined -(start_depth+glue_gap) = -{expected_depth:.3} mm"
        )));
    }
    // Bordered pocket must extend outward strictly past the raw artwork XY AABB!
    if aabb.min.x >= art.min.x - 0.5
        || aabb.max.x <= art.max.x + 0.5
        || aabb.min.y >= art.min.y - 0.5
        || aabb.max.y <= art.max.y + 0.5
    {
        return Err(StepError::Assertion(format!(
            "V-Inlay male plug XY bounds [{:.2}..{:.2}] x [{:.2}..{:.2}] did not form a bordered pocket outside artwork [{:.2}..{:.2}] x [{:.2}..{:.2}]",
            aabb.min.x,
            aabb.max.x,
            aabb.min.y,
            aabb.max.y,
            art.min.x,
            art.max.x,
            art.min.y,
            art.max.y
        )));
    }
    Ok(())
}

/// Verifies V-Inlay male plug preserves the X-mirrored raised plateau while carving the unmirrored side.
/// Exposed publicly for negative unit testing.
pub fn verify_inlay_mirrored_plug_preservation(
    tp: &GeneratedToolpath,
    mirrored_solid_probe: DVec2,
    unmirrored_only_probe: DVec2,
    angle_deg: f64,
    tip_dia_mm: f64,
) -> Result<(), StepError> {
    let tan_theta = (0.5 * angle_deg).to_radians().tan();
    let r_tip = 0.5 * tip_dia_mm;

    let mut carved_unmirrored_side = false;
    for seg in &tp.segments_wcs {
        if !is_cut_or_finish_motion(seg) {
            continue;
        }
        for i in 0..=4 {
            let p3 = seg.sample_point(f64::from(i) / 4.0);
            let p2 = DVec2::new(p3.x, p3.y);
            let depth = (-p3.z).max(0.0);
            let groove_r = r_tip + depth * tan_theta;

            // Mirrored plateau center MUST remain completely untouched by V-bit cuts!
            if p2.distance(mirrored_solid_probe) < (groove_r - 0.1).max(0.5) {
                return Err(StepError::Assertion(format!(
                    "V-Inlay cut at ({:.2}, {:.2}, z={:.2}, r={groove_r:.2}) gouged the mirrored plug plateau probe ({:.2}, {:.2})",
                    p2.x, p2.y, p3.z, mirrored_solid_probe.x, mirrored_solid_probe.y
                )));
            }
            // Unmirrored-only side MUST be carved down into the bordered pocket!
            if p2.distance(unmirrored_only_probe) <= groove_r + 0.6 && depth > 1.0 {
                carved_unmirrored_side = true;
            }
        }
    }

    if !carved_unmirrored_side {
        return Err(StepError::Assertion(format!(
            "V-Inlay male plug did not carve the unmirrored-only probe ({:.2}, {:.2}) — artwork may not have been horizontally mirrored",
            unmirrored_only_probe.x, unmirrored_only_probe.y
        )));
    }
    Ok(())
}

fn then_inlay_plug_matches_mirrored_eroded_outline(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cam_2d;
    let tp = active_op_toolpath(world, 0)?;
    verify_inlay_mirrored_plug_preservation(
        &tp,
        st.inlay_mirrored_solid_probe,
        st.inlay_unmirrored_only_probe,
        st.inlay_angle_deg,
        st.inlay_tip_dia_mm,
    )
}
