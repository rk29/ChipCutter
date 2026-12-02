//! Rule 3 BDD steps for Drilling cycles (deep peck, chip-breaking, tip breakthrough),
//! deep helical bore milling (inner-arc feed compensation, chip-clear retracts), undersized
//! hole rejection, and internal helical thread milling
//! (`drilling_and_helical_boring.feature`, `helical_thread_milling.feature`).

use chip_cad::{CadKernel, MonstertruckKernel, SurfaceKind};
use chip_cam::{
    ArcDir, BoxAnchor27, ClEvent, DrillCycleKind, GeneratedToolpath, GeometrySelectionItem,
    HeightReference, HeightSpec, HoleMachiningMode, MotionRole, Operation, OperationKind,
    SegmentMotion3D, Setup, StockConfig, StrategyParams, ThreadCutDirection, ThreadFormKind,
    ThreadHandedness, WcsOriginMode, WorkOffsetSlot, compute_thread_mill_centerline_feed,
    compute_thread_minor_diameter_mm,
};
use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, ParamLength};
use chip_project::{ModelEntry, ProjectDocument, compute_sha256_hex};
use chip_tools::CoolantMode;

use super::make_thread_mill_tool;
use crate::{
    registry::{StepError, StepRegistry},
    steps::{
        cad::build_parametric_plate_step,
        common::{active_op_toolpath, flat_endmill, twist_drill},
    },
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    // File 5: drilling_and_helical_boring.feature
    reg.given(
        "a setup with a through-hole plate configured with deep peck drilling and chip-breaking drilling operations with drill-tip breakthrough enabled",
        given_setup_with_peck_and_chipbreak_drilling,
    );
    reg.then(
        "each drilling operation emits its configured drilling cycle with tip breakthrough depth past the bottom of the plate",
        then_drilling_emits_cycles_with_tip_breakthrough,
    );
    reg.given(
        "a setup with a deep cylindrical bore configured for helical bore milling with inner-arc feed compensation and a chip-clear retract depth",
        given_setup_with_deep_helical_bore,
    );
    reg.then(
        "the helical bore toolpath reduces centerline feedrates proportionally to the inner orbit radius",
        then_helical_bore_compensates_inner_arc_feed,
    );
    reg.then(
        "the toolpath performs intermediate chip-clear retracts to the retract plane between deep helical stages",
        then_helical_bore_performs_chip_clear_retracts,
    );
    reg.given(
        "a setup with drilling and helical boring operations targeting a hole smaller than the assigned cutter diameter",
        given_setup_with_undersized_hole_for_drill_and_bore,
    );
    reg.then(
        "toolpath generation fails for both operations with a clear error stating the hole is smaller than the cutter",
        then_undersized_hole_fails_for_both_ops,
    );

    // File 6: helical_thread_milling.feature
    reg.given(
        "a setup with a pre-drilled pilot hole configured for internal helical thread milling with centerline feed compensation",
        given_setup_with_internal_thread_milling,
    );
    reg.then(
        "the thread milling toolpath enters and exits tangentially with helical arcs at the configured thread pitch",
        then_thread_mill_has_tangential_helical_passes_at_pitch,
    );
    reg.then(
        "the cutting pass feedrate is scaled by the centerline-to-major-diameter compensation ratio",
        then_thread_mill_scales_centerline_feed,
    );
    reg.given(
        "a setup with thread milling operations that have a multi-form pitch mismatch or insufficient pilot-hole clearance",
        given_setup_with_invalid_thread_mill_ops,
    );
    reg.then(
        "toolpath generation fails for both thread milling operations with clear geometry errors",
        then_invalid_thread_mill_ops_fail,
    );
}

// ── File 5: Drilling & Helical Bore Milling ──────────────────────────────────────────────────────

fn given_setup_with_peck_and_chipbreak_drilling(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("drill_lx_mm", 64.0, 84.0, 4.0);
    let ly = world.rng.f64_step("drill_ly_mm", 48.0, 64.0, 4.0);
    let lz = world.rng.f64_step("drill_lz_mm", 10.0, 18.0, 2.0);
    let drill_d = world.rng.f64_step("drill_dia_mm", 5.0, 8.0, 1.0);
    let point_angle = *world
        .rng
        .pick("drill_point_angle_deg", &[118.0_f64, 135.0_f64])
        .ok_or_else(|| StepError::Execution("pick drill point angle".to_string()))?;
    let extra = world
        .rng
        .f64_step("drill_breakthrough_extra_mm", 0.5, 1.5, 0.25);
    let peck_q = world.rng.f64_step("drill_peck_q_mm", 2.0, 4.0, 0.5);

    let holes = [
        (0.3 * lx, 0.5 * ly, 0.5 * drill_d),
        (0.7 * lx, 0.5 * ly, 0.5 * drill_d),
    ];
    let step =
        build_parametric_plate_step("bdd_drill.step", [lx, ly, lz], 0.0, &holes, &[], false)?;
    let doc = MonstertruckKernel
        .load_step_bytes("bdd_drill.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load drill STEP: {e}")))?;
    let sha = compute_sha256_hex(step.as_bytes());

    let mut hole_sels = Vec::new();
    for f in &doc.faces {
        if matches!(f.surface, SurfaceKind::Cylinder { .. })
            && let Some(binding) = doc.bind_face(f.id)
        {
            hole_sels.push(GeometrySelectionItem::CylindricalHole { binding });
        }
    }
    if hole_sels.is_empty() {
        return Err(StepError::Execution(
            "failed to find cylindrical through-holes in drill plate".to_string(),
        ));
    }

    let drill = twist_drill("bdd_drill_1", 1, drill_d)
        .point_angle(point_angle)
        .coolant(CoolantMode::Flood)
        .flute_length(32.0)
        .overall_length(75.0)
        .build();
    let mut project = ProjectDocument::new("Drilling Cycles & Tip Breakthrough Project");
    project
        .models
        .push(ModelEntry::new("model_1", "bdd_drill.step", &sha));
    world.set_primary_model_bytes("bdd_drill.step", step.into_bytes());
    project.ensure_tool_embedded(&drill);

    let mut setup = Setup::new("setup_1", "Setup 1 — Drilling", WorkOffsetSlot::G54);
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

    let make_drill_op = |id: &str, name: &str, kind: DrillCycleKind| {
        let mut op = Operation::new(id, name, OperationKind::DrillBore);
        op.tool_id = Some(drill.id.clone());
        op.preset_id = drill.presets.first().map(|p| p.id.clone());
        op.selections = hole_sels.clone();
        op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
        op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
        if let StrategyParams::DrillBore(p) = op.strategy_mut() {
            p.mode = HoleMachiningMode::Drill;
            p.cycle_kind = kind;
            p.peck_depth = ParamLength::from_mm(peck_q);
            p.chip_break_retract = ParamLength::from_mm(0.6);
            p.tip_breakthrough = true;
            p.breakthrough_extra = ParamLength::from_mm(extra);
        }
        op
    };

    setup.operations = vec![
        make_drill_op("op_peck", "Deep Peck Drill", DrillCycleKind::DeepPeck),
        make_drill_op("op_chip", "Chip-Breaking Drill", DrillCycleKind::ChipBreak),
    ];
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.cam_2d.drill_plate_thick_mm = lz;
    world.cam_2d.drill_dia_mm = drill_d;
    world.cam_2d.drill_point_angle_deg = point_angle;
    world.cam_2d.drill_breakthrough_extra_mm = extra;
    world.cam_2d.drill_peck_depth_mm = peck_q;
    world.cam_2d.drill_hole_count = holes.len();
    Ok(())
}

/// Verifies emitted `ClEvent::DrillCycle` kind, count, peck depth, and exact tip-cone breakthrough Z.
/// Exposed publicly for negative unit testing.
pub fn verify_drill_cycles_and_tip_breakthrough(
    tp: &GeneratedToolpath,
    expected_kind: DrillCycleKind,
    expected_hole_count: usize,
    expected_bottom_z: f64,
    expected_peck_q: f64,
) -> Result<(), StepError> {
    let mut matched = 0usize;
    for ev in &tp.events {
        if let ClEvent::DrillCycle {
            kind,
            bottom_wcs,
            peck_q_mm,
            ..
        } = *ev
        {
            if kind != expected_kind {
                return Err(StepError::Assertion(format!(
                    "expected drill cycle {expected_kind:?}, got {kind:?}"
                )));
            }
            if (bottom_wcs.z - expected_bottom_z).abs() > 0.03 {
                return Err(StepError::Assertion(format!(
                    "drill cycle bottom Z={:.4} mm != expected tip breakthrough Z={expected_bottom_z:.4} mm",
                    bottom_wcs.z
                )));
            }
            if (peck_q_mm - expected_peck_q).abs() > 1e-4 {
                return Err(StepError::Assertion(format!(
                    "drill peck_q_mm={peck_q_mm:.3} != expected {expected_peck_q:.3}"
                )));
            }
            matched += 1;
        }
    }
    if matched != expected_hole_count {
        return Err(StepError::Assertion(format!(
            "expected {expected_hole_count} {expected_kind:?} drill cycles, got {matched}"
        )));
    }
    Ok(())
}

fn then_drilling_emits_cycles_with_tip_breakthrough(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cam_2d;
    let half_rad = 0.5 * st.drill_point_angle_deg.to_radians();
    let tip_cone = (0.5 * st.drill_dia_mm) / half_rad.tan();
    let expected_z = -(st.drill_plate_thick_mm + tip_cone + st.drill_breakthrough_extra_mm);

    let tp_peck = active_op_toolpath(world, 0)?;
    let tp_chip = active_op_toolpath(world, 1)?;
    verify_drill_cycles_and_tip_breakthrough(
        &tp_peck,
        DrillCycleKind::DeepPeck,
        st.drill_hole_count,
        expected_z,
        st.drill_peck_depth_mm,
    )?;
    verify_drill_cycles_and_tip_breakthrough(
        &tp_chip,
        DrillCycleKind::ChipBreak,
        st.drill_hole_count,
        expected_z,
        st.drill_peck_depth_mm,
    )?;
    Ok(())
}

fn given_setup_with_deep_helical_bore(world: &mut BddWorld) -> Result<(), StepError> {
    let tool_d = world.rng.f64_step("bore_tool_d_mm", 4.0, 6.0, 1.0);
    // Keep `hole_d` in `[1.45 * tool_d, 1.75 * tool_d]` so single-core helical bore runs clean Z stages!
    let hole_d = (tool_d * world.rng.f64_range("bore_dia_ratio", 1.48, 1.72) * 2.0).round() * 0.5;
    let lz = world.rng.f64_step("bore_depth_mm", 18.0, 26.0, 2.0);
    let stage_depth = world.rng.f64_step("bore_chip_clear_mm", 5.0, 7.0, 1.0);

    let lx = 50.0;
    let ly = 50.0;
    let step = build_parametric_plate_step(
        "bdd_bore.step",
        [lx, ly, lz],
        0.0,
        &[(0.5 * lx, 0.5 * ly, 0.5 * hole_d)],
        &[],
        false,
    )?;
    let doc = MonstertruckKernel
        .load_step_bytes("bdd_bore.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load bore STEP: {e}")))?;
    let sha = compute_sha256_hex(step.as_bytes());

    let hole_face = doc
        .faces
        .iter()
        .find(|f| matches!(f.surface, SurfaceKind::Cylinder { .. }))
        .ok_or_else(|| StepError::Execution("missing cylinder face for bore".to_string()))?;
    let hole_bind = doc
        .bind_face(hole_face.id)
        .ok_or_else(|| StepError::Execution("bind bore cylinder face".to_string()))?;

    let tool = flat_endmill("bore_flat", 1, tool_d)
        .overall_length(60.0)
        .build();
    let base_cut_feed = tool
        .presets
        .first()
        .map_or(800.0, |p| p.cutting_feed_mm_min);
    let base_ramp_feed = tool.presets.first().map_or(400.0, |p| p.ramp_feed_mm_min);

    let mut project = ProjectDocument::new("Deep Helical Bore Milling Project");
    project
        .models
        .push(ModelEntry::new("model_1", "bdd_bore.step", &sha));
    world.set_primary_model_bytes("bdd_bore.step", step.into_bytes());
    project.ensure_tool_embedded(&tool);

    let mut setup = Setup::new("setup_1", "Setup 1 — Helical Bore", WorkOffsetSlot::G54);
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

    let mut op = Operation::new("op_bore", "Deep Helical Bore", OperationKind::DrillBore);
    op.tool_id = Some(tool.id.clone());
    op.preset_id = tool.presets.first().map(|p| p.id.clone());
    op.selections
        .push(GeometrySelectionItem::CylindricalHole { binding: hole_bind });
    op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op.heights.feed = HeightSpec::new(HeightReference::ModelTop, 2.0);
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::DrillBore(p) = op.strategy_mut() {
        p.mode = HoleMachiningMode::HelicalBore;
        p.bore_inner_arc_feed_comp = true;
        p.bore_chip_clear_depth = Some(ParamLength::from_mm(stage_depth));
        p.bore_finish_pass = false;
    }

    setup.operations.push(op);
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.cam_2d.bore_depth_mm = lz;
    world.cam_2d.bore_hole_d_mm = hole_d;
    world.cam_2d.bore_tool_d_mm = tool_d;
    world.cam_2d.bore_base_cut_feed = base_cut_feed;
    world.cam_2d.bore_base_ramp_feed = base_ramp_feed;
    world.cam_2d.bore_chip_clear_depth_mm = stage_depth;
    world.cam_2d.bore_r_plane_z_wcs = 2.0;
    Ok(())
}

/// Verifies helical bore arc feedrates are scaled by `(orbit_r / (orbit_r + tool_r)).clamp(0.20, 1.0)`.
/// Exposed publicly for negative unit testing.
pub fn verify_helical_bore_inner_arc_feed(
    tp: &GeneratedToolpath,
    hole_d: f64,
    tool_d: f64,
    base_cut_feed: f64,
    base_ramp_feed: f64,
) -> Result<(), StepError> {
    let tool_r = 0.5 * tool_d;
    let orbit_r = 0.5 * (hole_d - tool_d);
    let expected_scale = (orbit_r / (orbit_r + tool_r)).clamp(0.20, 1.0);
    let expected_cut = base_cut_feed * expected_scale;
    let expected_ramp = base_ramp_feed * expected_scale;

    let mut checked_ramp = 0usize;
    let mut checked_cut = 0usize;
    for seg in &tp.segments_wcs {
        if let SegmentMotion3D::Arc {
            feed_mm_min, role, ..
        } = seg.motion
        {
            match role {
                MotionRole::Ramp => {
                    checked_ramp += 1;
                    if (feed_mm_min - expected_ramp).abs() > 1.0 {
                        return Err(StepError::Assertion(format!(
                            "helical bore ramp feed {feed_mm_min:.2} != compensated {expected_ramp:.2} (base {base_ramp_feed:.2})"
                        )));
                    }
                }
                MotionRole::Cut => {
                    checked_cut += 1;
                    if (feed_mm_min - expected_cut).abs() > 1.0 {
                        return Err(StepError::Assertion(format!(
                            "helical bore cut feed {feed_mm_min:.2} != compensated {expected_cut:.2} (base {base_cut_feed:.2})"
                        )));
                    }
                }
                _ => {}
            }
        }
    }
    if checked_ramp == 0 || checked_cut == 0 {
        return Err(StepError::Assertion(format!(
            "expected helical bore Ramp and Cut arcs, found ramp={checked_ramp}, cut={checked_cut}"
        )));
    }
    Ok(())
}

fn then_helical_bore_compensates_inner_arc_feed(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cam_2d;
    let tp = active_op_toolpath(world, 0)?;
    verify_helical_bore_inner_arc_feed(
        &tp,
        st.bore_hole_d_mm,
        st.bore_tool_d_mm,
        st.bore_base_cut_feed,
        st.bore_base_ramp_feed,
    )
}

fn then_helical_bore_performs_chip_clear_retracts(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cam_2d;
    let tp = active_op_toolpath(world, 0)?;
    let expected_stages = (st.bore_depth_mm / st.bore_chip_clear_depth_mm).ceil() as usize;
    let expected_retracts = expected_stages.saturating_sub(1);

    let mut chip_clear_retracts = 0usize;
    for seg in &tp.segments_wcs {
        if matches!(seg.motion, SegmentMotion3D::Rapid)
            && seg.start_wcs.z < -0.5
            && seg.start_wcs.z > -st.bore_depth_mm + 0.5
            && (seg.end_wcs.z - st.bore_r_plane_z_wcs).abs() < 0.25
        {
            chip_clear_retracts += 1;
        }
    }

    if chip_clear_retracts < expected_retracts {
        return Err(StepError::Assertion(format!(
            "expected at least {expected_retracts} intermediate chip-clear retracts to r_plane Z={:.2} mm (depth={:.1}, stage={:.1}), found {chip_clear_retracts}",
            st.bore_r_plane_z_wcs, st.bore_depth_mm, st.bore_chip_clear_depth_mm
        )));
    }
    Ok(())
}

fn given_setup_with_undersized_hole_for_drill_and_bore(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let hole_d = world.rng.f64_step("small_hole_d_mm", 4.0, 6.0, 1.0);
    let tool_d = hole_d + world.rng.f64_step("oversize_tool_delta_mm", 2.0, 4.0, 1.0);
    let lz = 12.0;

    let step = build_parametric_plate_step(
        "bdd_small_hole.step",
        [50.0, 50.0, lz],
        0.0,
        &[(25.0, 25.0, 0.5 * hole_d)],
        &[],
        false,
    )?;
    let doc = MonstertruckKernel
        .load_step_bytes(
            "bdd_small_hole.step",
            step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("load small hole STEP: {e}")))?;
    let sha = compute_sha256_hex(step.as_bytes());

    let hole_face = doc
        .faces
        .iter()
        .find(|f| matches!(f.surface, SurfaceKind::Cylinder { .. }))
        .ok_or_else(|| StepError::Execution("missing cylinder face".to_string()))?;
    let hole_bind = doc
        .bind_face(hole_face.id)
        .ok_or_else(|| StepError::Execution("bind cylinder face".to_string()))?;

    let big_drill = twist_drill("big_drill", 1, tool_d)
        .point_angle(118.0)
        .coolant(CoolantMode::Flood)
        .flute_length(32.0)
        .overall_length(75.0)
        .build();
    let big_endmill = flat_endmill("big_endmill", 2, tool_d)
        .overall_length(60.0)
        .build();

    let mut project = ProjectDocument::new("Undersized Hole Error Project");
    project
        .models
        .push(ModelEntry::new("model_1", "bdd_small_hole.step", &sha));
    world.set_primary_model_bytes("bdd_small_hole.step", step.into_bytes());
    project.ensure_tool_embedded(&big_drill);
    project.ensure_tool_embedded(&big_endmill);

    let mut setup = Setup::new("setup_1", "Setup 1 — Undersized Hole", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };

    let mut op_drill = Operation::new(
        "op_small_drill",
        "Oversized Drill",
        OperationKind::DrillBore,
    );
    op_drill.tool_id = Some(big_drill.id.clone());
    op_drill.preset_id = big_drill.presets.first().map(|p| p.id.clone());
    op_drill
        .selections
        .push(GeometrySelectionItem::CylindricalHole {
            binding: hole_bind.clone(),
        });
    if let StrategyParams::DrillBore(p) = op_drill.strategy_mut() {
        p.mode = HoleMachiningMode::Drill;
    }

    let mut op_bore = Operation::new("op_small_bore", "Oversized Bore", OperationKind::DrillBore);
    op_bore.tool_id = Some(big_endmill.id.clone());
    op_bore.preset_id = big_endmill.presets.first().map(|p| p.id.clone());
    op_bore
        .selections
        .push(GeometrySelectionItem::CylindricalHole { binding: hole_bind });
    if let StrategyParams::DrillBore(p) = op_bore.strategy_mut() {
        p.mode = HoleMachiningMode::HelicalBore;
    }

    setup.operations = vec![op_drill, op_bore];
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    Ok(())
}

fn then_undersized_hole_fails_for_both_ops(world: &mut BddWorld) -> Result<(), StepError> {
    for op_name in ["Oversized Drill", "Oversized Bore"] {
        let matched = world.cam_2d.last_gen_errors.iter().any(|(scope, msg)| {
            let lower = msg.to_ascii_lowercase();
            scope.contains(op_name) && lower.contains("smaller than")
        });
        if !matched {
            return Err(StepError::Assertion(format!(
                "expected HoleSmallerThanTool error for '{op_name}', got: {:?}",
                world.cam_2d.last_gen_errors
            )));
        }
    }
    Ok(())
}

// ── File 6: Helical Thread Milling ───────────────────────────────────────────────────────────────

fn given_setup_with_internal_thread_milling(world: &mut BddWorld) -> Result<(), StepError> {
    let &(major_d, pitch, tool_d) = world
        .rng
        .pick(
            "thread_iso_spec",
            &[
                (8.0_f64, 1.25_f64, 4.8_f64),
                (10.0_f64, 1.5_f64, 6.0_f64),
                (12.0_f64, 1.75_f64, 7.2_f64),
            ],
        )
        .ok_or_else(|| StepError::Execution("pick ISO thread spec".to_string()))?;
    let minor_d =
        compute_thread_minor_diameter_mm(ThreadFormKind::InternalHole, major_d, pitch, 60.0);
    let lz = world.rng.f64_step("thread_plate_z_mm", 12.0, 18.0, 2.0);

    let step = build_parametric_plate_step(
        "bdd_thread.step",
        [56.0, 56.0, lz],
        0.0,
        &[(28.0, 28.0, 0.5 * minor_d)],
        &[],
        false,
    )?;
    let doc = MonstertruckKernel
        .load_step_bytes(
            "bdd_thread.step",
            step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("load thread STEP: {e}")))?;
    let sha = compute_sha256_hex(step.as_bytes());

    let hole_face = doc
        .faces
        .iter()
        .find(|f| matches!(f.surface, SurfaceKind::Cylinder { .. }))
        .ok_or_else(|| StepError::Execution("missing pilot hole cylinder face".to_string()))?;
    let hole_bind = doc
        .bind_face(hole_face.id)
        .ok_or_else(|| StepError::Execution("bind pilot hole face".to_string()))?;

    let tm = make_thread_mill_tool("bdd_tm_1", 1, tool_d, pitch, 1);
    let edge_feed = tm.presets.first().map_or(600.0, |p| p.cutting_feed_mm_min);

    let mut project = ProjectDocument::new("Helical Thread Milling Project");
    project
        .models
        .push(ModelEntry::new("model_1", "bdd_thread.step", &sha));
    world.set_primary_model_bytes("bdd_thread.step", step.into_bytes());
    project.ensure_tool_embedded(&tm);

    let mut setup = Setup::new("setup_1", "Setup 1 — Thread Mill", WorkOffsetSlot::G54);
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

    let mut op = Operation::new(
        "op_thread",
        "Internal Thread Mill",
        OperationKind::ThreadMill,
    );
    op.tool_id = Some(tm.id.clone());
    op.preset_id = tm.presets.first().map(|p| p.id.clone());
    op.selections
        .push(GeometrySelectionItem::CylindricalHole { binding: hole_bind });
    op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -(lz * 0.75));
    if let StrategyParams::ThreadMill(p) = op.strategy_mut() {
        p.form = ThreadFormKind::InternalHole;
        p.handedness = ThreadHandedness::RightHand;
        p.cut_direction = ThreadCutDirection::Climb;
        p.major_diameter = ParamLength::from_mm(major_d);
        p.pitch = ParamLength::from_mm(pitch);
        p.radial_passes = 2;
        p.spring_passes = 0;
        p.compensate_centerline_feed = true;
    }

    setup.operations.push(op);
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.cam_2d.thread_major_d_mm = major_d;
    world.cam_2d.thread_minor_d_mm = minor_d;
    world.cam_2d.thread_pitch_mm = pitch;
    world.cam_2d.thread_tool_d_mm = tool_d;
    world.cam_2d.thread_edge_feed_mm_min = edge_feed;
    Ok(())
}

/// Verifies thread milling has tangential helical LeadIn/LeadOut arcs and CCW rising helix at `pitch`.
/// Exposed publicly for negative unit testing.
pub fn verify_thread_mill_helical_entry_exit_and_pitch(
    tp: &GeneratedToolpath,
    expected_pitch_mm: f64,
) -> Result<(), StepError> {
    let mut lead_in_arcs = 0usize;
    let mut lead_out_arcs = 0usize;
    let mut helical_cut_arcs = 0usize;

    for seg in &tp.segments_wcs {
        if let SegmentMotion3D::Arc {
            dir,
            signed_sweep_rad,
            role,
            ..
        } = seg.motion
        {
            let dz = seg.end_wcs.z - seg.start_wcs.z;
            match role {
                MotionRole::LeadIn if dz > 1e-4 => lead_in_arcs += 1,
                MotionRole::LeadOut if dz > 1e-4 => lead_out_arcs += 1,
                MotionRole::Cut | MotionRole::FinishCut => {
                    if dir != ArcDir::CCW {
                        return Err(StepError::Assertion(format!(
                            "expected CCW (G3) internal climb thread helix, got {dir:?}"
                        )));
                    }
                    let turns = signed_sweep_rad.abs() / std::f64::consts::TAU;
                    if turns > 0.2 {
                        let actual_pitch = dz / turns;
                        if (actual_pitch - expected_pitch_mm).abs() > 0.02 {
                            return Err(StepError::Assertion(format!(
                                "thread helix pitch {actual_pitch:.4} mm/rev != expected {expected_pitch_mm:.4} mm/rev"
                            )));
                        }
                        helical_cut_arcs += 1;
                    }
                }
                _ => {}
            }
        }
    }

    if lead_in_arcs == 0 || lead_out_arcs == 0 || helical_cut_arcs == 0 {
        return Err(StepError::Assertion(format!(
            "missing thread milling helical arcs (lead_in={lead_in_arcs}, lead_out={lead_out_arcs}, cut={helical_cut_arcs})"
        )));
    }
    Ok(())
}

fn then_thread_mill_has_tangential_helical_passes_at_pitch(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let tp = active_op_toolpath(world, 0)?;
    verify_thread_mill_helical_entry_exit_and_pitch(&tp, world.cam_2d.thread_pitch_mm)
}

fn then_thread_mill_scales_centerline_feed(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cam_2d;
    let tp = active_op_toolpath(world, 0)?;
    let expected_feed = compute_thread_mill_centerline_feed(
        ThreadFormKind::InternalHole,
        st.thread_edge_feed_mm_min,
        st.thread_major_d_mm,
        st.thread_minor_d_mm,
        st.thread_tool_d_mm,
        true,
    );

    let mut cut_arc_count = 0usize;
    for seg in &tp.segments_wcs {
        if let SegmentMotion3D::Arc {
            feed_mm_min,
            role: MotionRole::Cut | MotionRole::FinishCut,
            ..
        } = seg.motion
        {
            cut_arc_count += 1;
            if (feed_mm_min - expected_feed).abs() > 1.0 {
                return Err(StepError::Assertion(format!(
                    "thread mill cutting feed {feed_mm_min:.2} != centerline-compensated {expected_feed:.2} (edge feed {:.2})",
                    st.thread_edge_feed_mm_min
                )));
            }
            if feed_mm_min >= st.thread_edge_feed_mm_min {
                return Err(StepError::Assertion(format!(
                    "internal thread mill feed {feed_mm_min:.2} was not reduced below edge feed {:.2}",
                    st.thread_edge_feed_mm_min
                )));
            }
        }
    }
    if cut_arc_count == 0 {
        return Err(StepError::Assertion(
            "no cutting arcs found in thread milling toolpath".to_string(),
        ));
    }
    Ok(())
}

fn given_setup_with_invalid_thread_mill_ops(world: &mut BddWorld) -> Result<(), StepError> {
    let major_d = 10.0;
    let target_pitch = 1.5;
    let minor_d =
        compute_thread_minor_diameter_mm(ThreadFormKind::InternalHole, major_d, target_pitch, 60.0);
    let bad_pitch = target_pitch + world.rng.f64_step("tm_pitch_mismatch_mm", 0.25, 0.75, 0.25);
    let oversized_d = minor_d + world.rng.f64_step("tm_oversize_delta_mm", 0.5, 2.0, 0.5);

    let step = build_parametric_plate_step(
        "bdd_bad_tm.step",
        [50.0, 50.0, 14.0],
        0.0,
        &[(25.0, 25.0, 0.5 * minor_d)],
        &[],
        false,
    )?;
    let doc = MonstertruckKernel
        .load_step_bytes(
            "bdd_bad_tm.step",
            step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("load bad tm STEP: {e}")))?;
    let sha = compute_sha256_hex(step.as_bytes());

    let hole_face = doc
        .faces
        .iter()
        .find(|f| matches!(f.surface, SurfaceKind::Cylinder { .. }))
        .ok_or_else(|| StepError::Execution("missing cylinder face".to_string()))?;
    let hole_bind = doc
        .bind_face(hole_face.id)
        .ok_or_else(|| StepError::Execution("bind cylinder face".to_string()))?;

    let multi_mismatch_tm = make_thread_mill_tool("tm_pitch_bad", 1, 6.0, bad_pitch, 4);
    let oversized_tm = make_thread_mill_tool("tm_oversize", 2, oversized_d, target_pitch, 1);

    let mut project = ProjectDocument::new("Invalid Thread Mill Config Project");
    project
        .models
        .push(ModelEntry::new("model_1", "bdd_bad_tm.step", &sha));
    world.set_primary_model_bytes("bdd_bad_tm.step", step.into_bytes());
    project.ensure_tool_embedded(&multi_mismatch_tm);
    project.ensure_tool_embedded(&oversized_tm);

    let mut setup = Setup::new("setup_1", "Setup 1 — Invalid Thread", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };

    let mut op_pitch = Operation::new(
        "op_tm_pitch_bad",
        "Pitch Mismatch",
        OperationKind::ThreadMill,
    );
    op_pitch.tool_id = Some(multi_mismatch_tm.id.clone());
    op_pitch.preset_id = multi_mismatch_tm.presets.first().map(|p| p.id.clone());
    op_pitch
        .selections
        .push(GeometrySelectionItem::CylindricalHole {
            binding: hole_bind.clone(),
        });
    if let StrategyParams::ThreadMill(p) = op_pitch.strategy_mut() {
        p.major_diameter = ParamLength::from_mm(major_d);
        p.pitch = ParamLength::from_mm(target_pitch);
    }

    let mut op_clear = Operation::new(
        "op_tm_clearance_bad",
        "Insufficient Pilot Clearance",
        OperationKind::ThreadMill,
    );
    op_clear.tool_id = Some(oversized_tm.id.clone());
    op_clear.preset_id = oversized_tm.presets.first().map(|p| p.id.clone());
    op_clear
        .selections
        .push(GeometrySelectionItem::CylindricalHole { binding: hole_bind });
    if let StrategyParams::ThreadMill(p) = op_clear.strategy_mut() {
        p.major_diameter = ParamLength::from_mm(major_d);
        p.pitch = ParamLength::from_mm(target_pitch);
    }

    setup.operations = vec![op_pitch, op_clear];
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    Ok(())
}

fn then_invalid_thread_mill_ops_fail(world: &mut BddWorld) -> Result<(), StepError> {
    let pitch_err = world.cam_2d.last_gen_errors.iter().any(|(scope, msg)| {
        scope.contains("Pitch Mismatch") && msg.to_ascii_lowercase().contains("pitch")
    });
    if !pitch_err {
        return Err(StepError::Assertion(format!(
            "expected multi-form pitch mismatch error for 'Pitch Mismatch', got: {:?}",
            world.cam_2d.last_gen_errors
        )));
    }
    let clear_err = world.cam_2d.last_gen_errors.iter().any(|(scope, msg)| {
        let lower = msg.to_ascii_lowercase();
        scope.contains("Insufficient Pilot Clearance")
            && (lower.contains("too large") || lower.contains("minor"))
    });
    if !clear_err {
        return Err(StepError::Assertion(format!(
            "expected pilot-hole clearance error for 'Insufficient Pilot Clearance', got: {:?}",
            world.cam_2d.last_gen_errors
        )));
    }
    Ok(())
}
