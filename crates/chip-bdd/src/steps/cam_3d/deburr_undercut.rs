//! BDD steps for 3D edge deburring wall clearance, open-air T-slot/dovetail undercut
//! entry/exit, and invalid undercut/deburr validation (`undercuts_and_3d_deburr.feature`).

use chip_cad::{CadDocument, CadKernel, MonstertruckKernel, OrientedEdgeUse};
use chip_cam::{
    BoxAnchor27, DovetailMode, FixedBoxXyAlign, FixedBoxZAlign, GeneratedToolpath,
    GeometrySelectionItem, HeightReference, HeightSpec, MotionRole, Operation, OperationKind,
    SegmentMotion3D, Setup, SlotUndercutMode, StockConfig, StrategyParams, UndercutEntryMode,
    WcsOriginMode, WorkOffsetSlot,
};
use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, DVec2, DVec3, DisplayUnit, ParamLength};
use chip_project::{DiagnosticSeverity, ProjectDocument, ProjectValidationReport};
use chip_sketch::{SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::CutterGeometry;

use crate::{
    registry::{StepError, StepRegistry},
    steps::{
        cad::build_parametric_plate_step,
        common::{
            cached_toolpath, chamfer_mill, is_cut_or_finish_motion, open_polyline,
            project_with_model,
        },
    },
    world::BddWorld,
};

use super::{
    geometry::{build_extruded_xz_profile_step, make_dovetail_cutter, make_slot_mill},
    state::{DeburrWallClearanceState, UndercutOpenAirState, UndercutValidationState},
};

pub(super) fn register(reg: &mut StepRegistry) {
    // File 2: undercuts_and_3d_deburr.feature
    reg.given(
        "a setup with a stepped 3D part whose lower shelf edge meets an adjacent vertical wall",
        given_setup_with_stepped_shelf_adjacent_wall,
    );
    reg.given(
        "a 3D edge deburring operation configured with a positive wall clearance on that shelf edge",
        given_deburr3d_with_wall_clearance_on_shelf_edge,
    );
    reg.then(
        "the 3D deburring cutting pass trims back short of the adjacent wall by at least the generated wall clearance without gouging nearby faces",
        then_deburr3d_trims_clear_of_adjacent_wall,
    );

    reg.given(
        "a setup with raw stock and open-ended T-slot and dovetail undercut operations using matching relieved-neck cutters",
        given_setup_with_open_ended_tslot_and_dovetail,
    );
    reg.then(
        "both the T-slot and dovetail undercut toolpaths perform all vertical plunges and retracts in open air outside the overhanging roof",
        then_undercut_plunges_and_retracts_in_open_air,
    );

    reg.given(
        "a setup containing an underside 3D deburr operation with a non-lollipop cutter, a dovetail operation with a mismatched cutter angle, and a T-slot operation with insufficient neck clearance",
        given_setup_with_invalid_undercut_and_deburr_ops,
    );
    reg.when(
        "I validate the undercut and deburr operations in the project",
        when_validate_undercut_and_deburr_ops,
    );
    reg.then(
        "validation rejects each invalid configuration with a clear error explaining the cutter, angle, or neck clearance violation",
        then_validation_rejects_invalid_undercut_and_deburr_ops,
    );
}

// ── Scenario 3: 3D Edge Deburring Wall-Clearance Trimming ────────────────────────────────────────

fn given_setup_with_stepped_shelf_adjacent_wall(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("s3_part_x_mm", 54.0, 72.0, 4.0);
    let ly = world.rng.f64_step("s3_part_y_mm", 32.0, 46.0, 2.0);
    let wall_w = world.rng.f64_step("s3_wall_w_mm", 12.0, 18.0, 2.0);
    let shelf_h = world.rng.f64_step("s3_shelf_h_mm", 8.0, 12.0, 2.0);
    let wall_extra = world.rng.f64_step("s3_wall_extra_h_mm", 12.0, 18.0, 2.0);
    let wall_h = shelf_h + wall_extra;

    // L-shaped stepped block: tall vertical wall on X in [0, wall_w], lower shelf on X in [wall_w, lx]
    let profile = [
        (0.0, 0.0),
        (lx, 0.0),
        (lx, shelf_h),
        (wall_w, shelf_h),
        (wall_w, wall_h),
        (0.0, wall_h),
    ];
    let step_text = build_extruded_xz_profile_step(&profile, ly, "bdd_stepped_deburr.step")?;
    let cad_doc = MonstertruckKernel
        .load_step_bytes(
            "bdd_stepped_deburr.step",
            step_text.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("load stepped deburr STEP: {e}")))?;

    let mut setup = Setup::new("setup_1", "Setup 1 — 3D Deburr", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::BOTTOM_FRONT_LEFT,
    };
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(0.0),
        side_neg_x: ParamLength::from_mm(0.0),
        side_pos_y: ParamLength::from_mm(0.0),
        side_neg_y: ParamLength::from_mm(0.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(0.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(wall_h),
        round_increment_mm: None,
    };

    let resolved = setup
        .resolve_immutable(&cad_doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve stepped deburr setup: {e}")))?;
    let wall_pt_wcs = resolved
        .frame
        .world_to_local_point(DVec3::new(wall_w, 0.0, wall_h));
    let shelf_pt_wcs = resolved
        .frame
        .world_to_local_point(DVec3::new(wall_w, 0.0, shelf_h));

    let project = project_with_model(
        world,
        "3D Edge Deburring Wall Clearance Project",
        "bdd_stepped_deburr.step",
        step_text.as_bytes(),
        setup,
    );
    world.project = Some(project);
    world.cad_doc = Some(cad_doc);
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.cam_3d.deburr_wall = Some(DeburrWallClearanceState {
        wall_x_wcs: wall_pt_wcs.x,
        wall_top_z_wcs: wall_pt_wcs.z,
        shelf_top_z_wcs: shelf_pt_wcs.z,
        wall_clearance_mm: 0.0,
        chamfer_width_mm: 0.0,
        tip_offset_mm: 0.0,
        cutter_diameter_mm: 0.0,
    });
    Ok(())
}

fn given_deburr3d_with_wall_clearance_on_shelf_edge(world: &mut BddWorld) -> Result<(), StepError> {
    let cutter_d = world.rng.f64_step("s3_chamfer_d_mm", 6.0, 8.0, 2.0);
    let chamfer_w = world.rng.f64_step("s3_chamfer_w_mm", 0.4, 0.7, 0.1);
    let tip_offset = world.rng.f64_step("s3_tip_offset_mm", 0.5, 0.8, 0.1);
    // Positive wall clearance compatible with the chamfer bevel wedge margin
    let wall_clear = world.rng.f64_step("s3_wall_clearance_mm", 0.10, 0.20, 0.05);

    let (wall_x_wcs, shelf_z_wcs) = {
        let st = world
            .cam_3d
            .deburr_wall
            .as_mut()
            .ok_or_else(|| StepError::MissingState("deburr_wall".to_string()))?;
        st.cutter_diameter_mm = cutter_d;
        st.chamfer_width_mm = chamfer_w;
        st.tip_offset_mm = tip_offset;
        st.wall_clearance_mm = wall_clear;
        (st.wall_x_wcs, st.shelf_top_z_wcs)
    };

    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let resolved = project.setups[world.active_setup_idx]
        .resolve_immutable(cad_doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve deburr setup: {e}")))?;

    // Find the horizontal convex shelf edge at Z ≈ shelf_z_wcs running from X = wall_x_wcs outward along +X
    let target_edge = cad_doc
        .edges
        .iter()
        .find(|edge| {
            let b_min = resolved.frame.world_to_local_point(edge.aabb_mm.min);
            let b_max = resolved.frame.world_to_local_point(edge.aabb_mm.max);
            let z_lo = b_min.z.min(b_max.z);
            let z_hi = b_min.z.max(b_max.z);
            let x_lo = b_min.x.min(b_max.x);
            let x_hi = b_min.x.max(b_max.x);
            let y_lo = b_min.y.min(b_max.y);
            let y_hi = b_min.y.max(b_max.y);
            (z_lo - shelf_z_wcs).abs() < 0.05
                && (z_hi - shelf_z_wcs).abs() < 0.05
                && (x_lo - wall_x_wcs).abs() < 0.05
                && (x_hi - x_lo) > 15.0
                && (y_hi - y_lo) < 0.05
                && y_lo.abs() < 0.05
        })
        .ok_or_else(|| {
            StepError::Execution("failed to locate stepped shelf edge meeting wall".to_string())
        })?;
    let edge_binding = cad_doc
        .bind_edge(target_edge.id)
        .ok_or_else(|| StepError::Execution("failed to bind stepped shelf edge".to_string()))?;
    let body_id = cad_doc
        .bodies
        .first()
        .map(|b| b.id)
        .ok_or_else(|| StepError::Execution("missing CAD body for deburr".to_string()))?;

    let tool = chamfer_mill("bdd_s3_chamfer", 1, cutter_d, 90.0)
        .flutes(4)
        .flute_length(0.5 * cutter_d + 2.0)
        .stickout(24.0)
        .overall_length(50.0)
        .build();
    project.ensure_tool_embedded(&tool);

    let mut op = Operation::new("op_s3_deburr", "3D Shelf Deburr", OperationKind::Deburr3D);
    op.tool_id = Some(tool.id.clone());
    op.preset_id = tool.presets.first().map(|p| p.id.clone());
    op.selections = vec![GeometrySelectionItem::OpenChain {
        body_id,
        start_edge: edge_binding.clone(),
        end_edge: edge_binding,
        resolved_edges: vec![OrientedEdgeUse {
            edge_id: target_edge.id,
            forward: true,
        }],
        reverse: false,
        side_flip: false,
    }];
    op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    if let StrategyParams::Deburr3D(p) = op.strategy_mut() {
        p.auto_detect_edges = false;
        p.chamfer_width = ParamLength::from_mm(chamfer_w);
        p.tip_offset = ParamLength::from_mm(tip_offset);
        p.wall_clearance = ParamLength::from_mm(wall_clear);
        p.edge_extension = ParamLength::from_mm(0.0);
    }

    project.setups[world.active_setup_idx].operations = vec![op];
    Ok(())
}

/// Verifies that the 3D deburring cutting pass trims back short of the adjacent raised wall
/// (`x <= wall_x_wcs, y >= 0.0`) by at least `0.5 * cutter_diameter_mm + wall_clearance_mm - tol_mm`
/// in exact 2D Euclidean distance without gouging nearby faces.
/// Exposed publicly for negative unit testing.
pub fn verify_deburr3d_wall_clearance(
    tp: &GeneratedToolpath,
    st: &DeburrWallClearanceState,
    tol_mm: f64,
) -> Result<(), StepError> {
    let tool_r = 0.5 * st.cutter_diameter_mm;
    let min_safe_dist = tool_r + st.wall_clearance_mm - tol_mm;
    let mut cut_count = 0usize;

    for seg in &tp.segments_wcs {
        if !is_cut_or_finish_motion(seg) {
            continue;
        }
        cut_count += 1;
        for k in 0..=4 {
            let pt = seg.sample_point(k as f64 / 4.0);
            if pt.z < st.wall_top_z_wcs - 0.05 {
                // Nearest point on raised vertical wall solid (`x <= wall_x_wcs, y >= 0.0`)
                let dx = (pt.x - st.wall_x_wcs).max(0.0);
                let dy = (0.0 - pt.y).max(0.0);
                let wall_dist = dx.hypot(dy);
                if wall_dist < min_safe_dist {
                    return Err(StepError::Assertion(format!(
                        "3D deburr cutting pass intruded toward adjacent wall at ({:.3}, {:.3}): wall distance={wall_dist:.3} mm < min safe {min_safe_dist:.3} mm (cutter R={tool_r:.3} mm, wall clearance={:.3} mm)",
                        pt.x, pt.y, st.wall_clearance_mm
                    )));
                }
            }
        }
    }

    if cut_count == 0 {
        return Err(StepError::Assertion(
            "3D deburr emitted zero cutting segments along the open shelf edge".to_string(),
        ));
    }
    Ok(())
}

fn then_deburr3d_trims_clear_of_adjacent_wall(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .deburr_wall
        .as_ref()
        .ok_or_else(|| StepError::MissingState("deburr_wall".to_string()))?;
    let tp = cached_toolpath(world, world.active_setup_idx, 0, "deburr3d")?;
    verify_deburr3d_wall_clearance(&tp, st, 0.08)
}

// ── Scenario 4: Undercut T-Slot & Dovetail Open-Air Entry/Exit ───────────────────────────────────

fn given_setup_with_open_ended_tslot_and_dovetail(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("s4_stock_x_mm", 80.0, 110.0, 10.0);
    let ly = world.rng.f64_step("s4_stock_y_mm", 70.0, 90.0, 10.0);
    let lz = world.rng.f64_step("s4_stock_z_mm", 22.0, 28.0, 2.0);
    let half_x = 0.5 * lx;

    // T-slot parameters & matched relieved-neck T-slot cutter
    let tslot_tool_d = world.rng.f64_step("s4_tslot_tool_d_mm", 10.0, 12.0, 2.0);
    let tslot_width = tslot_tool_d + world.rng.f64_step("s4_tslot_extra_w_mm", 2.0, 3.0, 0.5);
    let tslot_throat = world.rng.f64_step("s4_tslot_throat_w_mm", 8.0, 9.0, 0.5);
    let tslot_neck_d = (tslot_throat - (tslot_width - tslot_tool_d) - 1.5).clamp(4.0, 5.5);
    let tslot_height = world.rng.f64_step("s4_tslot_height_mm", 5.0, 6.5, 0.5);
    let tslot_depth = world.rng.f64_step("s4_tslot_depth_mm", 12.0, 15.0, 1.0);

    // Dovetail parameters & matched relieved-neck dovetail cutter (sized so top_d >= 6 mm > neck_d)
    let dove_angle = world
        .rng
        .pick("s4_dovetail_angle_deg", &[45.0_f64, 60.0_f64])
        .copied()
        .unwrap_or(60.0);
    let dove_depth = world.rng.f64_step("s4_dovetail_depth_mm", 3.5, 4.5, 0.5);
    let dove_tool_d = (2.0 * dove_depth / dove_angle.to_radians().tan() + 6.5).ceil();
    let dove_top_d =
        CutterGeometry::dovetail_top_diameter_mm(dove_tool_d, dove_angle, dove_depth, 0.2);
    let dove_throat = (dove_top_d + 2.0).ceil();
    let dove_neck_d = (dove_top_d - 1.5).max(3.5);
    let dove_bottom_z = -(dove_depth + 6.0);

    let entry_mode = world
        .rng
        .pick(
            "s4_entry_mode",
            &[
                UndercutEntryMode::OpenEnd,
                UndercutEntryMode::BothEndsThrough,
            ],
        )
        .copied()
        .unwrap_or(UndercutEntryMode::OpenEnd);

    let mut project = ProjectDocument::new("Undercut Open-Air Entry Exit Project");
    let tslot_tool = make_slot_mill(
        "bdd_s4_tslot",
        1,
        tslot_tool_d,
        3.5,
        tslot_neck_d,
        tslot_depth + 4.0,
    );
    let dove_tool = make_dovetail_cutter(
        "bdd_s4_dove",
        2,
        dove_tool_d,
        dove_angle,
        dove_depth + 1.0,
        dove_neck_d,
        dove_bottom_z.abs() + 4.0,
    );
    project.ensure_tool_embedded(&tslot_tool);
    project.ensure_tool_embedded(&dove_tool);

    let mut setup = Setup::new("setup_1", "Setup 1 — Undercuts", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(lx),
        depth_y: ParamLength::from_mm(ly),
        height_z: ParamLength::from_mm(lz),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::CenterZ,
    };

    // Sketch with two full-through open-ended centerlines from -half_x to +half_x
    let mut sk = SketchLayer::new("sk_undercuts", "Undercut Centerlines", &setup.id);
    sk.entities.push(SketchEntityEntry {
        id: "ent_tslot".to_string(),
        name: "T-Slot Centerline".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(open_polyline(&[
            DVec2::new(-half_x, -15.0),
            DVec2::new(half_x, -15.0),
        ])),
    });
    sk.entities.push(SketchEntityEntry {
        id: "ent_dovetail".to_string(),
        name: "Dovetail Centerline".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(open_polyline(&[
            DVec2::new(-half_x, 15.0),
            DVec2::new(half_x, 15.0),
        ])),
    });
    sk.rebuild_regions(None);
    project.sketches.push(sk);

    // Op 0: T-Slot Undercut
    let mut op_tslot = Operation::new(
        "op_s4_tslot",
        "T-Slot Undercut",
        OperationKind::SlotUndercut,
    );
    op_tslot.tool_id = Some(tslot_tool.id.clone());
    op_tslot.preset_id = tslot_tool.presets.first().map(|p| p.id.clone());
    op_tslot.selections = vec![GeometrySelectionItem::SketchEntity {
        sketch_id: "sk_undercuts".to_string(),
        entity_id: "ent_tslot".to_string(),
        reverse: false,
        side_flip: false,
    }];
    op_tslot.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_tslot.heights.bottom = HeightSpec::new(HeightReference::StockTop, -tslot_depth);
    if let StrategyParams::SlotUndercut(p) = op_tslot.strategy_mut() {
        p.mode = SlotUndercutMode::TSlot;
        p.slot_width = ParamLength::from_mm(tslot_width);
        p.throat_width = ParamLength::from_mm(tslot_throat);
        p.slot_height = ParamLength::from_mm(tslot_height);
        p.entry_mode = entry_mode;
        p.entry_extension = ParamLength::from_mm(0.5 * tslot_tool_d + 2.5);
    }

    // Op 1: Internal Dovetail Undercut
    let mut op_dove = Operation::new("op_s4_dove", "Dovetail Undercut", OperationKind::Dovetail);
    op_dove.tool_id = Some(dove_tool.id.clone());
    op_dove.preset_id = dove_tool.presets.first().map(|p| p.id.clone());
    op_dove.selections = vec![GeometrySelectionItem::SketchEntity {
        sketch_id: "sk_undercuts".to_string(),
        entity_id: "ent_dovetail".to_string(),
        reverse: false,
        side_flip: false,
    }];
    op_dove.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_dove.heights.bottom = HeightSpec::new(HeightReference::StockTop, dove_bottom_z);
    if let StrategyParams::Dovetail(p) = op_dove.strategy_mut() {
        p.mode = DovetailMode::InternalSlot;
        p.side_angle_deg = dove_angle;
        p.top_throat_width = ParamLength::from_mm(dove_throat);
        p.dovetail_depth = ParamLength::from_mm(dove_depth);
        p.entry_mode = entry_mode;
        p.entry_extension = ParamLength::from_mm(0.5 * dove_tool_d + 2.5);
    }

    setup.operations = vec![op_tslot, op_dove];
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(CadDocument::empty());
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.cam_3d.undercut_open_air = Some(UndercutOpenAirState {
        stock_half_x_mm: half_x,
        stock_top_z_wcs: 0.0,
        tslot_tool_r_mm: 0.5 * tslot_tool_d,
        dovetail_tool_r_mm: 0.5 * dove_tool_d,
    });
    Ok(())
}

/// Verifies an undercut toolpath cuts horizontally beneath `stock_top_z_wcs` inside the stock while
/// performing ALL vertical moves (`|dz| > 1e-4`) strictly in open air outside `stock_half_x_mm + tool_r_mm`.
/// Exposed publicly for negative unit testing.
pub fn verify_undercut_open_air_entry_exit(
    tp: &GeneratedToolpath,
    stock_half_x_mm: f64,
    stock_top_z_wcs: f64,
    tool_r_mm: f64,
    label: &str,
) -> Result<(), StepError> {
    let min_open_air_x = stock_half_x_mm + tool_r_mm - 0.05;
    let mut interior_horizontal_cuts = 0usize;

    for seg in &tp.segments_wcs {
        let dz = (seg.end_wcs.z - seg.start_wcs.z).abs();
        if dz > 1e-4 {
            // Any vertical plunge/retract reaching below stock top MUST occur completely outside stock footprint
            if (seg.start_wcs.z < stock_top_z_wcs - 1e-3 || seg.end_wcs.z < stock_top_z_wcs - 1e-3)
                && (seg.start_wcs.x.abs() < min_open_air_x || seg.end_wcs.x.abs() < min_open_air_x)
            {
                return Err(StepError::Assertion(format!(
                    "{label} vertical move {:?} -> {:?} plunged/retracted through overhanging roof inside |X| < {min_open_air_x:.2} mm",
                    seg.start_wcs, seg.end_wcs
                )));
            }
        } else if matches!(
            seg.motion,
            SegmentMotion3D::Linear {
                role: MotionRole::Cut | MotionRole::FinishCut,
                ..
            }
        ) && seg.start_wcs.z < stock_top_z_wcs - 0.5
        {
            let mid = seg.sample_point(0.5);
            if mid.x.abs() < stock_half_x_mm {
                interior_horizontal_cuts += 1;
            }
        }
    }

    if interior_horizontal_cuts == 0 {
        return Err(StepError::Assertion(format!(
            "{label} emitted zero horizontal undercut passes beneath stock top"
        )));
    }
    Ok(())
}

fn then_undercut_plunges_and_retracts_in_open_air(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .undercut_open_air
        .as_ref()
        .ok_or_else(|| StepError::MissingState("undercut_open_air".to_string()))?;
    let tp_tslot = cached_toolpath(world, world.active_setup_idx, 0, "T-slot")?;
    let tp_dove = cached_toolpath(world, world.active_setup_idx, 1, "dovetail")?;

    verify_undercut_open_air_entry_exit(
        &tp_tslot,
        st.stock_half_x_mm,
        st.stock_top_z_wcs,
        st.tslot_tool_r_mm,
        "T-Slot undercut",
    )?;
    verify_undercut_open_air_entry_exit(
        &tp_dove,
        st.stock_half_x_mm,
        st.stock_top_z_wcs,
        st.dovetail_tool_r_mm,
        "Dovetail undercut",
    )?;
    Ok(())
}

// ── Scenario 5: Invalid Undercut / Underside Deburr Validation Errors ────────────────────────────

fn given_setup_with_invalid_undercut_and_deburr_ops(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("s5_plate_x_mm", 70.0, 90.0, 10.0);
    let ly = world.rng.f64_step("s5_plate_y_mm", 60.0, 80.0, 10.0);
    let lz = world.rng.f64_step("s5_plate_z_mm", 18.0, 24.0, 2.0);
    let step_text = build_parametric_plate_step(
        "bdd_invalid_undercut.step",
        [lx, ly, lz],
        0.0,
        &[],
        &[],
        false,
    )?;
    let cad_doc = MonstertruckKernel
        .load_step_bytes(
            "bdd_invalid_undercut.step",
            step_text.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("load plate STEP: {e}")))?;

    let chamfer_d = world.rng.f64_step("s5_chamfer_d_mm", 6.0, 8.0, 2.0);
    let target_dove_angle = world
        .rng
        .pick("s5_target_dove_angle", &[45.0_f64, 60.0_f64])
        .copied()
        .unwrap_or(60.0);
    let wrong_dove_angle = if (target_dove_angle - 60.0).abs() < 1.0 {
        45.0
    } else {
        60.0
    };
    let throat_w = world.rng.f64_step("s5_throat_w_mm", 7.0, 9.0, 0.5);
    let oversized_neck_d = throat_w + world.rng.f64_step("s5_neck_excess_mm", 0.5, 1.5, 0.5);

    let chamfer_tool = chamfer_mill("bdd_s5_chamfer", 1, chamfer_d, 90.0)
        .flutes(4)
        .flute_length(0.5 * chamfer_d + 2.0)
        .stickout(24.0)
        .overall_length(50.0)
        .build();
    let bad_dove_tool =
        make_dovetail_cutter("bdd_s5_bad_dove", 2, 12.0, wrong_dove_angle, 6.0, 5.0, 18.0);
    let bad_slot_tool = make_slot_mill("bdd_s5_bad_slot", 3, 14.0, 4.0, oversized_neck_d, 18.0);

    let mut setup = Setup::new(
        "setup_1",
        "Setup 1 — Invalid Undercuts",
        WorkOffsetSlot::G54,
    );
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
        sheet_thickness_z: ParamLength::from_mm(lz),
        round_increment_mm: None,
    };

    let mut sk = SketchLayer::new("sk_s5", "Slot Lines", &setup.id);
    sk.entities.push(SketchEntityEntry {
        id: "ent_line".to_string(),
        name: "Slot Axis".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(open_polyline(&[
            DVec2::new(-0.5 * lx, 0.0),
            DVec2::new(0.5 * lx, 0.0),
        ])),
    });
    sk.rebuild_regions(None);

    // 1. Underside 3D deburr with non-lollipop chamfer mill
    let mut op_deburr = Operation::new(
        "op_s5_bad_deburr",
        "Underside Deburr Bad Tool",
        OperationKind::Deburr3D,
    );
    op_deburr.tool_id = Some(chamfer_tool.id.clone());
    if let StrategyParams::Deburr3D(p) = op_deburr.strategy_mut() {
        p.auto_detect_edges = true;
        p.allow_underside_back_chamfer = true;
    }

    // 2. Dovetail with mismatched cutter angle
    let mut op_dove = Operation::new(
        "op_s5_bad_dove",
        "Dovetail Angle Mismatch",
        OperationKind::Dovetail,
    );
    op_dove.tool_id = Some(bad_dove_tool.id.clone());
    op_dove.selections = vec![GeometrySelectionItem::SketchEntity {
        sketch_id: "sk_s5".to_string(),
        entity_id: "ent_line".to_string(),
        reverse: false,
        side_flip: false,
    }];
    op_dove.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_dove.heights.bottom = HeightSpec::new(HeightReference::StockTop, -10.0);
    if let StrategyParams::Dovetail(p) = op_dove.strategy_mut() {
        p.mode = DovetailMode::InternalSlot;
        p.side_angle_deg = target_dove_angle;
        p.top_throat_width = ParamLength::from_mm(11.0);
        p.dovetail_depth = ParamLength::from_mm(4.5);
    }

    // 3. T-slot with insufficient neck clearance (neck_diameter >= throat_width)
    let mut op_slot = Operation::new(
        "op_s5_bad_slot",
        "T-Slot Neck Clearance Error",
        OperationKind::SlotUndercut,
    );
    op_slot.tool_id = Some(bad_slot_tool.id.clone());
    op_slot.selections = vec![GeometrySelectionItem::SketchEntity {
        sketch_id: "sk_s5".to_string(),
        entity_id: "ent_line".to_string(),
        reverse: false,
        side_flip: false,
    }];
    op_slot.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_slot.heights.bottom = HeightSpec::new(HeightReference::StockTop, -12.0);
    if let StrategyParams::SlotUndercut(p) = op_slot.strategy_mut() {
        p.mode = SlotUndercutMode::TSlot;
        p.slot_width = ParamLength::from_mm(16.0);
        p.throat_width = ParamLength::from_mm(throat_w);
        p.slot_height = ParamLength::from_mm(5.0);
    }

    setup.operations = vec![op_deburr, op_dove, op_slot];

    let mut project = project_with_model(
        world,
        "Invalid Undercut & Deburr Validation Project",
        "bdd_invalid_undercut.step",
        step_text.as_bytes(),
        setup,
    );
    project.ensure_tool_embedded(&chamfer_tool);
    project.ensure_tool_embedded(&bad_dove_tool);
    project.ensure_tool_embedded(&bad_slot_tool);
    project.sketches.push(sk);

    world.project = Some(project);
    world.cad_doc = Some(cad_doc);
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.cam_3d.undercut_validation = Some(UndercutValidationState {
        bad_deburr_op_id: "op_s5_bad_deburr".to_string(),
        bad_dovetail_op_id: "op_s5_bad_dove".to_string(),
        bad_tslot_op_id: "op_s5_bad_slot".to_string(),
        validation_report: None,
    });
    Ok(())
}

fn when_validate_undercut_and_deburr_ops(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let report = world
        .driver
        .validate_project(project, None, Some(cad_doc), model_ref, None)?;
    world.mark_driver_exercised();
    let st = world
        .cam_3d
        .undercut_validation
        .as_mut()
        .ok_or_else(|| StepError::MissingState("undercut_validation".to_string()))?;
    st.validation_report = Some(report);
    Ok(())
}

/// Verifies `report` contains clear `Error` diagnostics for the incompatible underside deburr tool,
/// mismatched dovetail angle, and insufficient T-slot neck clearance.
/// Exposed publicly for negative unit testing.
pub fn verify_invalid_undercut_and_deburr_errors(
    report: &ProjectValidationReport,
) -> Result<(), StepError> {
    let errors: Vec<&str> = report
        .diagnostics
        .iter()
        .filter(|d| d.severity == DiagnosticSeverity::Error)
        .map(|d| d.message.as_str())
        .collect();

    let has_lollipop_err = errors.iter().any(|m| {
        let low = m.to_ascii_lowercase();
        low.contains("lollipop") && low.contains("underside")
    });
    if !has_lollipop_err {
        return Err(StepError::Assertion(format!(
            "missing Error rejecting non-lollipop cutter for underside deburr; errors: {errors:?}"
        )));
    }

    let has_angle_err = errors.iter().any(|m| {
        let low = m.to_ascii_lowercase();
        low.contains("dovetail") && low.contains("angle") && low.contains("mismatch")
    });
    if !has_angle_err {
        return Err(StepError::Assertion(format!(
            "missing Error rejecting mismatched dovetail cutter angle; errors: {errors:?}"
        )));
    }

    let has_neck_err = errors.iter().any(|m| {
        let low = m.to_ascii_lowercase();
        low.contains("neck") && (low.contains("throat") || low.contains("collides"))
    });
    if !has_neck_err {
        return Err(StepError::Assertion(format!(
            "missing Error rejecting insufficient T-slot neck clearance; errors: {errors:?}"
        )));
    }
    Ok(())
}

fn then_validation_rejects_invalid_undercut_and_deburr_ops(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .undercut_validation
        .as_ref()
        .ok_or_else(|| StepError::MissingState("undercut_validation".to_string()))?;
    let report = st
        .validation_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("validation_report".to_string()))?;
    verify_invalid_undercut_and_deburr_errors(report)
}
