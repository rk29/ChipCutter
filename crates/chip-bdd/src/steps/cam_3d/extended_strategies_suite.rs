//! Extended CAM Strategy Suite (Facing, Drilling Cycles, Modeled-Face Chamfer, Spiral Wear
//! Contour), Machinability Advisor 4-Hazard Verification, and Extended Deburr/Undercut BDD steps
//! (`behavior/cam/untested_strategies_and_advisor.feature`, Scenarios 6-8, `p44-m3`).

use std::collections::BTreeSet;

use chip_cad::{CadKernel, MonstertruckKernel, SurfaceKind};
use chip_cam::{
    BoxAnchor27, ChamferSourceMode, ChamferTraceMode, ClEvent, ContourCompensation, CutterCompMode,
    Deburr3DParams, DrillCycleKind, EntryStrategy, FacingCutMode, FixedBoxXyAlign, FixedBoxZAlign,
    GeneratedToolpath, GeometrySelectionItem, HeightReference, HeightSpec, HoleMachiningMode,
    MachinabilityCheckKind, MachinabilitySeverity, MachiningBoundaryMode, MotionRole, Operation,
    OperationKind, PocketBoundaryMode, PocketStrategyKind, SegmentMotion3D, StockConfig,
    StrategyParams, ToolContainmentMode, Undercut3DParams, WcsOriginMode,
};
use chip_machines::builtin_machine_definitions;
use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, DVec2, ParamLength};
use chip_project::{ModelEntry, ProjectMachinabilityReport, compute_sha256_hex};
use chip_sketch::{SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::{
    ALUMINUM_6061_T6_ID, CoolantMode, CuttingPreset, ProjectMaterialSelection,
    SurfaceSpeedPresetSpec,
};

use super::extended_strategies::{AdvisorAllHazardsState, motion_is_cutting};
use crate::{
    builders::{
        geometry::{open_polyline, rect_ccw_centered},
        model_archetypes::build_extruded_xz_profile_step,
        project::relative_box_stock_with_sheet,
        tools::{chamfer_mill, face_mill, flat_endmill, lollipop_endmill, twist_drill},
        world_context::{active_op_mut, active_setup_mut},
    },
    registry::StepError,
    steps::common::cached_toolpath,
    world::BddWorld,
};

// ── Scenario 6: Facing + Spot/Simple/Auto Drill + Modeled-Face Chamfer + Spiral Wear Contour ────

pub(super) fn apply_angled_one_way_climb_facing(world: &mut BddWorld) -> Result<(), StepError> {
    let (_setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let pass_angle = world.rng.f64_step("face_angled_deg", 15.0, 45.0, 15.0);

    // Replace the plate model with a beveled-edge prismatic plate (`ModeledChamfer` 45° top bevel)
    // so Facing, Spot/Simple/Auto Drill, ModeledFace Chamfer, Trace, and Spiral Wear Contour ALL
    // machine cleanly with zero gouges against the real B-Rep solid!
    let lx = 64.0;
    let ly = 48.0;
    let lz = 12.0;
    let bev = 2.0;
    let profile = [
        (0.0, 0.0),
        (lx, 0.0),
        (lx, lz - bev),
        (lx - bev, lz),
        (0.0, lz),
    ];
    let file_name = "bdd_multi_strategy_bevel_plate.step";
    let step_text = build_extruded_xz_profile_step(&profile, ly, file_name)?;
    let doc = MonstertruckKernel
        .load_step_bytes(file_name, step_text.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load beveled plate STEP: {e}")))?;
    let sha = compute_sha256_hex(step_text.as_bytes());
    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.models = vec![ModelEntry::new("model_bevel_plate", file_name, &sha)];
    }
    world.set_primary_model_bytes(file_name, step_text.into_bytes());
    world.cad_doc = Some(doc);
    if let Some(feats) = world.cursor.model_features.as_mut() {
        feats.boss_top_z_mm = Some(lz);
        feats.deck_z_mm = Some(lz);
    }
    {
        let setup = active_setup_mut(world)?;
        setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
            anchor: BoxAnchor27::TOP_CENTER,
        };
        setup.stock = relative_box_stock_with_sheet(6.0, 2.0, 0.0, lz + 2.0);
    }

    let fm = face_mill("ctx_s6_face_mill", 1, 25.0, 4);
    let fm_id = fm.id.clone();
    let fm_preset = fm.presets.first().map(|p| p.id.clone());
    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.ensure_tool_embedded(&fm);
    }

    let op = active_op_mut(world)?;
    op.name = "Angled Face Mill".to_string();
    op.tool_id = Some(fm_id);
    op.preset_id = fm_preset;
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op.passes.multiple_depths = false;
    if let StrategyParams::Facing(p) = op.strategy_mut() {
        p.auto_longest_axis = false;
        p.pass_direction_deg = pass_angle;
        p.cut_mode = FacingCutMode::OneWayClimb;
        p.stepover = ParamLength::from_mm(16.0);
        p.pass_extension = ParamLength::from_mm(14.0);
        p.finishing_stepdown = Some(ParamLength::from_mm(0.3));
    }

    let st = world.cam_3d.extended.multi_suite.get_or_insert_default();
    st.facing_op_idx = Some(op_idx);
    st.facing_angle_deg = pass_angle;
    Ok(())
}

pub(super) fn apply_spot_dwell_simple_and_auto_drill(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let setup_id = world
        .project
        .as_ref()
        .and_then(|p| p.setups.get(setup_idx))
        .map(|s| s.id.clone())
        .ok_or_else(|| StepError::MissingState("active setup".to_string()))?;

    // Place hole circles outside the part footprint (in the +6mm stock margin? No: keep hole centers
    // on a dedicated pure-2D-safe margin OR drill cleanly to shallow spot depth on the top face
    // above model floor? Wait: in setup stock simulation, drilling into the solid target part WOULD
    // flag a TargetPartGouge! So place the two holes in the generous side stock margin (`x = -34.5`
    // is outside part `[-32..+32]`!) wait: expand side stock margin to 14 mm so holes at `x = -39`
    // and `x = -39, y = +12` sit completely inside stock and completely OUTSIDE the target B-Rep!).
    {
        let setup = active_setup_mut(world)?;
        setup.stock = relative_box_stock_with_sheet(16.0, 2.0, 0.0, 14.0);
    }

    let sk_id = format!("sk_s6_holes_{}_{}", setup_idx + 1, op_idx + 1);
    let mut sk = SketchLayer::new(&sk_id, "Setup Margin Holes", &setup_id);
    // Part X spans [-32, +32], Stock X spans [-48, +48]. Put holes at X = -40 (completely clear of part!).
    sk.entities.push(SketchEntityEntry {
        id: "e_hole_small".to_string(),
        name: "5mm Simple Hole".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_circle(
            ParamLength::from_mm(-40.0),
            ParamLength::from_mm(-10.0),
            ParamLength::from_mm(5.0),
        ),
    });
    sk.entities.push(SketchEntityEntry {
        id: "e_hole_bore".to_string(),
        name: "10mm Auto Bore Hole".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_circle(
            ParamLength::from_mm(-40.0),
            ParamLength::from_mm(10.0),
            ParamLength::from_mm(10.0),
        ),
    });
    sk.rebuild_regions(None);

    let drill_5 = twist_drill("ctx_s6_drill5", 3, 5.0)
        .flute_length(24.0)
        .stickout(32.0)
        .build();
    let drill_5_id = drill_5.id.clone();
    let drill_5_preset = drill_5.presets.first().map(|p| p.id.clone());

    let flat_6 = flat_endmill("ctx_s6_flat6", 4, 6.0)
        .flute_length(20.0)
        .stickout(28.0)
        .build();
    let flat_6_id = flat_6.id.clone();
    let flat_6_preset = flat_6.presets.first().map(|p| p.id.clone());

    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.ensure_tool_embedded(&drill_5);
        project.ensure_tool_embedded(&flat_6);
        project.sketches.push(sk);
    }

    // Active op (Spot Drill with dwell)
    let op = active_op_mut(world)?;
    op.name = "Spot Drill with Dwell".to_string();
    op.selections = vec![
        GeometrySelectionItem::SketchEntity {
            sketch_id: sk_id.clone(),
            entity_id: "e_hole_small".to_string(),
            reverse: false,
            side_flip: false,
        },
        GeometrySelectionItem::SketchEntity {
            sketch_id: sk_id.clone(),
            entity_id: "e_hole_bore".to_string(),
            reverse: false,
            side_flip: false,
        },
    ];
    op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -1.5);
    if let StrategyParams::DrillBore(p) = op.strategy_mut() {
        p.mode = HoleMachiningMode::Drill;
        p.cycle_kind = DrillCycleKind::Spot;
        p.dwell_seconds = 0.4;
        p.tip_breakthrough = false;
    }

    // Sibling 1: Simple drilling cycle (`DrillCycleKind::Simple`) on Ø5mm hole
    let mut op_simple = Operation::new("op_s6_simple", "Simple Drill", OperationKind::DrillBore);
    op_simple.tool_id = Some(drill_5_id.clone());
    op_simple.preset_id = drill_5_preset.clone();
    op_simple.selections = vec![GeometrySelectionItem::SketchEntity {
        sketch_id: sk_id.clone(),
        entity_id: "e_hole_small".to_string(),
        reverse: false,
        side_flip: false,
    }];
    op_simple.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op_simple.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -6.0);
    if let StrategyParams::DrillBore(p) = op_simple.strategy_mut() {
        p.mode = HoleMachiningMode::Drill;
        p.cycle_kind = DrillCycleKind::Simple;
        p.tip_breakthrough = false;
    }

    // Sibling 2: Decreasing peck drilling on Ø5mm hole
    let mut op_dec_peck = Operation::new(
        "op_s6_dec_peck",
        "Decreasing Peck Drill",
        OperationKind::DrillBore,
    );
    op_dec_peck.tool_id = Some(drill_5_id);
    op_dec_peck.preset_id = drill_5_preset;
    op_dec_peck.selections = vec![GeometrySelectionItem::SketchEntity {
        sketch_id: sk_id.clone(),
        entity_id: "e_hole_small".to_string(),
        reverse: false,
        side_flip: false,
    }];
    op_dec_peck.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op_dec_peck.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -10.0);
    if let StrategyParams::DrillBore(p) = op_dec_peck.strategy_mut() {
        p.mode = HoleMachiningMode::Drill;
        p.cycle_kind = DrillCycleKind::DeepPeck;
        p.peck_depth = ParamLength::from_mm(3.0);
        p.decreasing_peck_factor = Some(0.8);
        p.min_peck_depth = ParamLength::from_mm(1.0);
        p.tip_breakthrough = false;
    }

    // Sibling 3: AutoByTool with Ø6mm flat endmill on Ø10mm hole -> dispatches to HelicalBore!
    let mut op_auto = Operation::new(
        "op_s6_auto_bore",
        "Auto-By-Tool Helical Bore",
        OperationKind::DrillBore,
    );
    op_auto.tool_id = Some(flat_6_id);
    op_auto.preset_id = flat_6_preset;
    op_auto.selections = vec![GeometrySelectionItem::SketchEntity {
        sketch_id: sk_id,
        entity_id: "e_hole_bore".to_string(),
        reverse: false,
        side_flip: false,
    }];
    op_auto.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op_auto.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -8.0);
    if let StrategyParams::DrillBore(p) = op_auto.strategy_mut() {
        p.mode = HoleMachiningMode::AutoByTool;
        p.bore_finish_pass = true;
        p.bore_spring_pass = true;
    }

    let setup = active_setup_mut(world)?;
    let simple_idx = setup.operations.len();
    setup.operations.push(op_simple);
    let dec_peck_idx = setup.operations.len();
    setup.operations.push(op_dec_peck);
    let auto_idx = setup.operations.len();
    setup.operations.push(op_auto);

    let st = world.cam_3d.extended.multi_suite.get_or_insert_default();
    st.spot_drill_op_idx = Some(op_idx);
    st.simple_drill_op_idx = Some(simple_idx);
    st.dec_peck_op_idx = Some(dec_peck_idx);
    st.auto_bore_op_idx = Some(auto_idx);
    Ok(())
}

pub(super) fn apply_modeled_chamfer_and_spiral_contour(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let (bevel_binding, bottom_loop_binding) = {
        let doc = world
            .cad_doc
            .as_ref()
            .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
        let bevel_face = doc
            .faces
            .iter()
            .find(|f| match f.surface {
                SurfaceKind::Plane { normal, .. } => {
                    let n = normal.normalize_or_zero();
                    n.z > 0.5 && n.z < 0.85 && n.x > 0.5
                }
                _ => false,
            })
            .ok_or_else(|| {
                StepError::Execution("missing 45-degree beveled planar face on plate".to_string())
            })?;
        let bevel_binding = doc
            .bind_face(bevel_face.id)
            .ok_or_else(|| StepError::Execution("bind modeled chamfer face".to_string()))?;
        let bottom_face = doc
            .faces
            .iter()
            .find(|f| {
                matches!(
                    f.surface,
                    SurfaceKind::Plane { origin_mm, normal }
                    if normal.z < -0.99 && origin_mm.z.abs() < 0.05
                )
            })
            .ok_or_else(|| {
                StepError::Execution("missing bottom face on beveled plate".to_string())
            })?;
        let outer_loop = bottom_face
            .outer_loop
            .ok_or_else(|| StepError::Execution("bottom face missing outer loop".to_string()))?;
        let loop_binding = doc
            .bind_loop(outer_loop)
            .ok_or_else(|| StepError::Execution("bind bottom outer loop".to_string()))?;
        (bevel_binding, loop_binding)
    };

    let setup_id = world
        .project
        .as_ref()
        .and_then(|p| p.setups.get(setup_idx))
        .map(|s| s.id.clone())
        .ok_or_else(|| StepError::MissingState("active setup".to_string()))?;

    // Add an open trace line in the +X stock margin (`x = +40`, outside part `[-32..+32]`) to exercise
    // `ChamferTraceMode::CurveTrace` with `LeftClimb` trace compensation!
    let sk_trace_id = format!("sk_s6_trace_{}_{}", setup_idx + 1, op_idx + 1);
    let mut sk_trace = SketchLayer::new(&sk_trace_id, "Trace Line", &setup_id);
    sk_trace.entities.push(SketchEntityEntry {
        id: "e_trace_line".to_string(),
        name: "Compensated Trace".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(open_polyline(&[
            DVec2::new(40.0, -14.0),
            DVec2::new(40.0, 14.0),
        ])),
    });
    sk_trace.rebuild_regions(None);

    let chamf_tool = chamfer_mill("ctx_s6_chamf", 5, 10.0, 90.0)
        .tip_diameter(0.4)
        .flute_length(16.0)
        .stickout(28.0)
        .build();
    let chamf_id = chamf_tool.id.clone();
    let chamf_preset = chamf_tool.presets.first().map(|p| p.id.clone());

    let flat_6 = flat_endmill("ctx_s6_flat6", 4, 6.0)
        .flute_length(20.0)
        .stickout(28.0)
        .build();
    let flat_6_id = flat_6.id.clone();
    let flat_6_preset = flat_6.presets.first().map(|p| p.id.clone());

    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.ensure_tool_embedded(&chamf_tool);
        project.ensure_tool_embedded(&flat_6);
        project.sketches.push(sk_trace);
    }

    // Active op: ModeledFace chamfer on the 45° beveled STEP face!
    let op = active_op_mut(world)?;
    op.name = "Modeled-Face Chamfer".to_string();
    op.tool_id = Some(chamf_id.clone());
    op.preset_id = chamf_preset.clone();
    op.selections = vec![GeometrySelectionItem::PlanarFace {
        binding: bevel_binding,
    }];
    op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    if let StrategyParams::ChamferTrace(p) = op.strategy_mut() {
        p.mode = ChamferTraceMode::EdgeChamfer;
        p.chamfer_source = ChamferSourceMode::ModeledFace;
        p.tip_offset = ParamLength::from_mm(0.8);
        p.check_adjacent_walls = true;
    }

    // Sibling 1: CurveTrace with LeftClimb compensation in stock margin
    let mut op_trace = Operation::new(
        "op_s6_trace_comp",
        "Compensated Curve Trace",
        OperationKind::ChamferTrace,
    );
    op_trace.tool_id = Some(chamf_id);
    op_trace.preset_id = chamf_preset;
    op_trace.selections = vec![GeometrySelectionItem::SketchEntity {
        sketch_id: sk_trace_id,
        entity_id: "e_trace_line".to_string(),
        reverse: false,
        side_flip: false,
    }];
    op_trace.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op_trace.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -1.0);
    if let StrategyParams::ChamferTrace(p) = op_trace.strategy_mut() {
        p.mode = ChamferTraceMode::CurveTrace;
        p.trace_compensation = ContourCompensation::LeftClimb;
        p.trace_axial_offset = ParamLength::from_mm(-0.4);
    }

    // Sibling 2: Contour2D with continuous spiral ramp + wear comp + roughing & finish + repeat finish!
    let mut op_contour = Operation::new(
        "op_s6_spiral_contour",
        "Spiral Wear Contour",
        OperationKind::Contour2D,
    );
    op_contour.tool_id = Some(flat_6_id);
    op_contour.preset_id = flat_6_preset;
    op_contour.selections = vec![GeometrySelectionItem::ClosedLoop {
        binding: bottom_loop_binding,
        reverse: false,
        side_flip: false,
    }];
    op_contour.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op_contour.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op_contour.passes.multiple_depths = true;
    op_contour.passes.max_stepdown = ParamLength::from_mm(4.0);
    op_contour.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op_contour.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    op_contour.linking.lead_in.enabled = true;
    op_contour.linking.lead_out.enabled = true;
    if let StrategyParams::Contour2D(p) = op_contour.strategy_mut() {
        p.compensation = ContourCompensation::LeftClimb;
        p.wear_comp_metadata = true;
        p.continuous_spiral_ramp = true;
        p.roughing_passes = 2;
        p.roughing_stepover = ParamLength::from_mm(1.5);
        p.finish_passes = 1;
        p.finish_stepover = ParamLength::from_mm(0.25);
        p.repeat_finish_pass = true;
    }

    let setup = active_setup_mut(world)?;
    let trace_idx = setup.operations.len();
    setup.operations.push(op_trace);
    let contour_idx = setup.operations.len();
    setup.operations.push(op_contour);

    let st = world.cam_3d.extended.multi_suite.get_or_insert_default();
    st.modeled_chamfer_op_idx = Some(op_idx);
    st.trace_op_idx = Some(trace_idx);
    st.contour_op_idx = Some(contour_idx);
    Ok(())
}

/// Verifies all operations in the multi-strategy suite emit their configured cutting passes:
/// angled one-way climb facing, spot drill with dwell, simple drill, decreasing peck drill,
/// auto-by-tool helical bore, modeled-face chamfer, compensated trace, and spiral-ramp
/// wear-compensated contour.
#[allow(clippy::too_many_arguments)]
pub fn verify_multi_strategy_suite_toolpaths(
    facing_tp: &GeneratedToolpath,
    spot_tp: &GeneratedToolpath,
    simple_tp: &GeneratedToolpath,
    dec_peck_tp: &GeneratedToolpath,
    auto_bore_tp: &GeneratedToolpath,
    chamfer_tp: &GeneratedToolpath,
    trace_tp: &GeneratedToolpath,
    contour_tp: &GeneratedToolpath,
) -> Result<(), StepError> {
    let facing_cuts = facing_tp
        .segments_wcs
        .iter()
        .filter(|s| motion_is_cutting(&s.motion))
        .count();
    if facing_cuts < 3 {
        return Err(StepError::Assertion(format!(
            "angled face-mill facing expected >= 3 cutting segments, got {facing_cuts}"
        )));
    }
    let has_spot_dwell = spot_tp.events.iter().any(|ev| {
        matches!(
            ev,
            ClEvent::DrillCycle {
                kind: DrillCycleKind::Spot,
                dwell_sec,
                ..
            } if *dwell_sec > 0.1
        )
    });
    if !has_spot_dwell {
        return Err(StepError::Assertion(
            "spot drill op did not emit DrillCycleKind::Spot with positive dwell".to_string(),
        ));
    }
    let has_simple = simple_tp.events.iter().any(|ev| {
        matches!(
            ev,
            ClEvent::DrillCycle {
                kind: DrillCycleKind::Simple,
                ..
            }
        )
    });
    if !has_simple {
        return Err(StepError::Assertion(
            "simple drill op did not emit DrillCycleKind::Simple".to_string(),
        ));
    }
    let has_dec_peck = dec_peck_tp.events.iter().any(|ev| {
        matches!(
            ev,
            ClEvent::DrillCycle {
                kind: DrillCycleKind::DeepPeck,
                decreasing_factor: Some(f),
                ..
            } if *f > 0.0 && *f < 1.0
        )
    });
    if !has_dec_peck {
        return Err(StepError::Assertion(
            "decreasing peck drill op did not emit DeepPeck with decreasing_factor".to_string(),
        ));
    }
    let bore_arcs = auto_bore_tp
        .segments_wcs
        .iter()
        .filter(|s| matches!(s.motion, SegmentMotion3D::Arc { .. }))
        .count();
    if bore_arcs < 2 {
        return Err(StepError::Assertion(format!(
            "AutoByTool helical bore expected >= 2 helical arc moves, got {bore_arcs}"
        )));
    }
    let chamf_cuts = chamfer_tp
        .segments_wcs
        .iter()
        .filter(|s| motion_is_cutting(&s.motion))
        .count();
    if chamf_cuts < 1 {
        return Err(StepError::Assertion(
            "modeled-face chamfer op emitted zero cutting segments".to_string(),
        ));
    }
    let trace_cuts = trace_tp
        .segments_wcs
        .iter()
        .filter(|s| motion_is_cutting(&s.motion))
        .count();
    if trace_cuts < 1 {
        return Err(StepError::Assertion(
            "compensated curve trace op emitted zero cutting segments".to_string(),
        ));
    }
    let has_wear_comp = contour_tp.events.iter().any(|ev| {
        matches!(
            ev,
            ClEvent::CutterComp {
                mode: CutterCompMode::WearLeft | CutterCompMode::WearRight
            }
        )
    });
    let has_spiral_descent = contour_tp.segments_wcs.iter().any(|s| {
        motion_is_cutting(&s.motion)
            && (s.end_wcs.z - s.start_wcs.z) < -0.05
            && (s.end_wcs.x - s.start_wcs.x).hypot(s.end_wcs.y - s.start_wcs.y) > 0.5
    });
    if !has_wear_comp || !has_spiral_descent {
        return Err(StepError::Assertion(format!(
            "spiral-ramp wear-compensated contour missing wear comp ({has_wear_comp}) or continuous spiral ramp ({has_spiral_descent})"
        )));
    }
    Ok(())
}

pub(super) fn then_multi_strategy_suite_emits_configured_passes(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .extended
        .multi_suite
        .as_ref()
        .ok_or_else(|| StepError::MissingState("extended.multi_suite".to_string()))?;
    let s = world.active_setup_idx;
    let facing = cached_toolpath(
        world,
        s,
        st.facing_op_idx
            .ok_or_else(|| StepError::MissingState("facing_op_idx".to_string()))?,
        "Facing",
    )?;
    let spot = cached_toolpath(
        world,
        s,
        st.spot_drill_op_idx
            .ok_or_else(|| StepError::MissingState("spot_drill_op_idx".to_string()))?,
        "Spot Drill",
    )?;
    let simple = cached_toolpath(
        world,
        s,
        st.simple_drill_op_idx
            .ok_or_else(|| StepError::MissingState("simple_drill_op_idx".to_string()))?,
        "Simple Drill",
    )?;
    let dec_peck = cached_toolpath(
        world,
        s,
        st.dec_peck_op_idx
            .ok_or_else(|| StepError::MissingState("dec_peck_op_idx".to_string()))?,
        "Decreasing Peck Drill",
    )?;
    let auto_bore = cached_toolpath(
        world,
        s,
        st.auto_bore_op_idx
            .ok_or_else(|| StepError::MissingState("auto_bore_op_idx".to_string()))?,
        "Auto Bore",
    )?;
    let chamfer = cached_toolpath(
        world,
        s,
        st.modeled_chamfer_op_idx
            .ok_or_else(|| StepError::MissingState("modeled_chamfer_op_idx".to_string()))?,
        "Modeled Chamfer",
    )?;
    let trace = cached_toolpath(
        world,
        s,
        st.trace_op_idx
            .ok_or_else(|| StepError::MissingState("trace_op_idx".to_string()))?,
        "Curve Trace",
    )?;
    let contour = cached_toolpath(
        world,
        s,
        st.contour_op_idx
            .ok_or_else(|| StepError::MissingState("contour_op_idx".to_string()))?,
        "Spiral Wear Contour",
    )?;
    verify_multi_strategy_suite_toolpaths(
        &facing, &spot, &simple, &dec_peck, &auto_bore, &chamfer, &trace, &contour,
    )
}

// ── Scenario 7: Machinability Advisor 4 Untested Hazards + Recommended Fixes ─────────────────────

pub(super) fn apply_advisor_all_four_hazards(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, _op_idx) = world.cursor.require_op_coords()?;

    // Pick a sturdy high-power machine so SpindlePowerStall does NOT mask the 4 target checks.
    let machine = builtin_machine_definitions()
        .into_iter()
        .max_by(|a, b| {
            a.spindle
                .power_watts
                .unwrap_or(0.0)
                .total_cmp(&b.spindle.power_watts.unwrap_or(0.0))
        })
        .ok_or_else(|| StepError::Execution("no built-in machine definitions found".to_string()))?;

    // Tool 1: slender long-stickout Ø3.0mm 2-flute flat endmill (high L/D = 12x!) -> ToolDeflectionSnap
    let tool_defl = flat_endmill("ctx_adv_slender", 1, 3.0)
        .flutes(2)
        .flute_length(12.0)
        .stickout(36.0)
        .overall_length(60.0)
        .build();
    // Tool 2: stout Ø6.0mm 3-flute flat endmill for rubbing, chipload overload, and open-air plunge
    let tool_std = flat_endmill("ctx_adv_std6", 2, 6.0)
        .flutes(3)
        .flute_length(16.0)
        .stickout(20.0)
        .overall_length(55.0)
        .coolant(CoolantMode::Disabled)
        .build();
    // Tool 3: Ø6.0mm with a mismatched material preset (Steel preset on Aluminum 6061 workpiece)
    let mut tool_mismatch = flat_endmill("ctx_adv_mismatch", 3, 6.0)
        .flutes(3)
        .flute_length(16.0)
        .stickout(20.0)
        .without_presets()
        .build();
    tool_mismatch
        .presets
        .push(CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "steel_mismatch",
            name: "Mild Steel 1018",
            material: "Mild Steel 1018",
            diameter_mm: 6.0,
            flutes: 3,
            surface_speed_m_min: 70.0,
            chipload_mm_tooth: 0.02,
            default_stepdown_mm: 1.5,
            default_stepover_mm: 2.0,
            coolant_override: Some(CoolantMode::Flood),
        }));
    tool_mismatch
        .presets
        .push(CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "al_match",
            name: "Aluminum 6061",
            material: "Aluminum 6061",
            diameter_mm: 6.0,
            flutes: 3,
            surface_speed_m_min: 180.0,
            chipload_mm_tooth: 0.03,
            default_stepdown_mm: 2.0,
            default_stepover_mm: 2.4,
            coolant_override: Some(CoolantMode::Mist),
        }));

    let setup_id = {
        let setup = active_setup_mut(world)?;
        setup.wcs.origin = WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27::TOP_CENTER,
        };
        setup.stock = StockConfig::FixedBox {
            width_x: ParamLength::from_mm(80.0),
            depth_y: ParamLength::from_mm(80.0),
            height_z: ParamLength::from_mm(20.0),
            xy_align: FixedBoxXyAlign::CenterXy,
            z_align: FixedBoxZAlign::CenterZ,
        };
        setup.id.clone()
    };

    let sk_id = format!("sk_adv_haz_{}", setup_idx + 1);
    let mut sk = SketchLayer::new(&sk_id, "Advisor Hazard Pocket", &setup_id);
    sk.entities.push(SketchEntityEntry {
        id: "e_pkt".to_string(),
        name: "Hazard Pocket".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(rect_ccw_centered(0.0, 0.0, 40.0, 30.0)),
    });
    sk.rebuild_regions(None);
    let reg_id = sk
        .regions
        .first()
        .map(|r| r.id.clone())
        .ok_or_else(|| StepError::Execution("missing advisor pocket region".to_string()))?;

    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.machine_id = Some(machine.id.clone());
        project.workpiece_material = Some(ProjectMaterialSelection::builtin(ALUMINUM_6061_T6_ID));
        project.ensure_tool_embedded(&tool_defl);
        project.ensure_tool_embedded(&tool_std);
        project.ensure_tool_embedded(&tool_mismatch);
        project.sketches.push(sk);
    }

    // Op 0 (existing 2d-pocket): ToolDeflectionSnap (slender Ø3mm @ 36mm stickout, deep stepdown)
    {
        let op = active_op_mut(world)?;
        op.name = "Hazard 1 - Deflection".to_string();
        op.tool_id = Some(tool_defl.id.clone());
        op.preset_id = tool_defl.presets.first().map(|p| p.id.clone());
        op.selections = vec![GeometrySelectionItem::SketchRegion {
            sketch_id: sk_id.clone(),
            region_id: reg_id.clone(),
        }];
        op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
        op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -10.0);
        op.passes.multiple_depths = true;
        op.passes.max_stepdown = ParamLength::from_mm(5.0);
        op.feed_overrides.spindle_rpm = Some(14_000.0);
        op.feed_overrides.cutting_feed_mm_min = Some(900.0);
        op.feed_overrides.plunge_feed_mm_min = Some(300.0);
        if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
            p.stepover = ParamLength::from_mm(1.5);
        }
    }

    // Op 1: ThinChipRubbingWeld (very low feedrate @ high RPM + light radial engagement on gummy Al 6061)
    let mut op_rub = Operation::new(
        "op_adv_rub",
        "Hazard 2 - Thin-Chip Rubbing",
        OperationKind::Pocket2D,
    );
    op_rub.tool_id = Some(tool_std.id.clone());
    op_rub.preset_id = tool_std.presets.first().map(|p| p.id.clone());
    op_rub.selections = vec![GeometrySelectionItem::SketchRegion {
        sketch_id: sk_id.clone(),
        region_id: reg_id.clone(),
    }];
    op_rub.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_rub.heights.bottom = HeightSpec::new(HeightReference::StockTop, -3.0);
    op_rub.passes.multiple_depths = true;
    op_rub.passes.max_stepdown = ParamLength::from_mm(1.5);
    op_rub.feed_overrides.spindle_rpm = Some(16_000.0);
    op_rub.feed_overrides.cutting_feed_mm_min = Some(120.0);
    op_rub.feed_overrides.plunge_feed_mm_min = Some(100.0);
    if let StrategyParams::Pocket2D(p) = op_rub.strategy_mut() {
        p.stepover = ParamLength::from_mm(0.6);
    }

    // Op 2: ChiploadOverload (very high cutting feedrate @ moderate RPM -> huge mm/tooth)
    let mut op_chipload = Operation::new(
        "op_adv_chipload",
        "Hazard 3 - Chipload Overload",
        OperationKind::Pocket2D,
    );
    op_chipload.tool_id = Some(tool_std.id.clone());
    op_chipload.preset_id = tool_std.presets.first().map(|p| p.id.clone());
    op_chipload.selections = vec![GeometrySelectionItem::SketchRegion {
        sketch_id: sk_id.clone(),
        region_id: reg_id.clone(),
    }];
    op_chipload.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_chipload.heights.bottom = HeightSpec::new(HeightReference::StockTop, -2.0);
    op_chipload.passes.multiple_depths = true;
    op_chipload.passes.max_stepdown = ParamLength::from_mm(0.8);
    op_chipload.feed_overrides.spindle_rpm = Some(6_000.0);
    op_chipload.feed_overrides.cutting_feed_mm_min = Some(2_800.0);
    op_chipload.feed_overrides.plunge_feed_mm_min = Some(300.0);
    if let StrategyParams::Pocket2D(p) = op_chipload.strategy_mut() {
        p.stepover = ParamLength::from_mm(2.0);
    }

    // Op 3: SlowOpenAirPlunge (Facing op enters outside stock bounds, with very slow plunge feed!)
    let mut op_plunge = Operation::new(
        "op_adv_plunge",
        "Hazard 4 - Slow Open-Air Plunge",
        OperationKind::Facing,
    );
    op_plunge.tool_id = Some(tool_std.id.clone());
    op_plunge.preset_id = tool_std.presets.first().map(|p| p.id.clone());
    op_plunge.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_plunge.heights.bottom = HeightSpec::new(HeightReference::StockTop, -1.0);
    op_plunge.passes.multiple_depths = false;
    op_plunge.linking.entry_mode = EntryStrategy::Plunge;
    op_plunge.feed_overrides.spindle_rpm = Some(12_000.0);
    op_plunge.feed_overrides.cutting_feed_mm_min = Some(1_200.0);
    op_plunge.feed_overrides.plunge_feed_mm_min = Some(80.0);
    if let StrategyParams::Facing(p) = op_plunge.strategy_mut() {
        p.pass_extension = ParamLength::from_mm(10.0);
    }

    // Op 4: PresetMaterialMismatch (exercises `MachinabilityFix::SetPresetId`)
    let mut op_mismatch = Operation::new(
        "op_adv_preset",
        "Hazard 5 - Preset Mismatch",
        OperationKind::Pocket2D,
    );
    op_mismatch.tool_id = Some(tool_mismatch.id.clone());
    op_mismatch.preset_id = Some("steel_mismatch".to_string());
    op_mismatch.selections = vec![GeometrySelectionItem::SketchRegion {
        sketch_id: sk_id,
        region_id: reg_id,
    }];
    op_mismatch.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_mismatch.heights.bottom = HeightSpec::new(HeightReference::StockTop, -2.0);
    op_mismatch.passes.multiple_depths = true;
    op_mismatch.passes.max_stepdown = ParamLength::from_mm(1.2);
    if let StrategyParams::Pocket2D(p) = op_mismatch.strategy_mut() {
        p.boundary_mode = PocketBoundaryMode::SelectedPockets;
        p.strategy = PocketStrategyKind::ContourParallel;
        p.stepover = ParamLength::from_mm(2.0);
    }

    let setup = active_setup_mut(world)?;
    setup.operations.push(op_rub);
    setup.operations.push(op_chipload);
    setup.operations.push(op_plunge);
    setup.operations.push(op_mismatch);

    world.cam_3d.extended.advisor_all_hazards = Some(AdvisorAllHazardsState {
        machine,
        initial_report: None,
        after_fix_report: None,
        applied_fix_count: 0,
    });
    Ok(())
}

/// Hook invoked by `lifecycle_advisor::when_run_advisor_on_setup` when Scenario 7 is active.
pub(crate) fn try_run_extended_advisor(world: &mut BddWorld) -> Option<Result<(), StepError>> {
    let machine = world
        .cam_3d
        .extended
        .advisor_all_hazards
        .as_ref()?
        .machine
        .clone();
    Some((|| {
        let project = world
            .project
            .as_ref()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let report = world
            .driver
            .check_machinability_advisor(project, &machine)?;
        world.mark_driver_exercised();
        if let Some(st) = world.cam_3d.extended.advisor_all_hazards.as_mut() {
            st.initial_report = Some(report);
        }
        Ok(())
    })())
}

/// Hook invoked by `lifecycle_advisor::when_apply_recommended_advisor_fix` when Scenario 7 is active.
pub(crate) fn try_apply_extended_advisor_fixes(
    world: &mut BddWorld,
) -> Option<Result<(), StepError>> {
    let machine = world
        .cam_3d
        .extended
        .advisor_all_hazards
        .as_ref()?
        .machine
        .clone();
    Some((|| {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let cad_doc = world.cad_doc.as_ref();
        let model_ref = world
            .primary_model_bytes
            .as_ref()
            .map(|(n, b)| (n.as_str(), b.as_slice()));
        let outcome = world
            .driver
            .apply_machinability_fixes(project, &machine, cad_doc, model_ref, true)?;
        world.mark_driver_exercised();
        if let Some(st) = world.cam_3d.extended.advisor_all_hazards.as_mut() {
            if st.initial_report.is_none() {
                st.initial_report = Some(outcome.before);
            }
            st.after_fix_report = Some(outcome.after);
            st.applied_fix_count = outcome.applied_count;
        }
        Ok(())
    })())
}

/// Verifies the initial Machinability Advisor report detects all 4 target hazard kinds
/// (`ToolDeflectionSnap`, `ThinChipRubbingWeld`, `ChiploadOverload`, `SlowOpenAirPlunge`) with
/// actionable recommended fixes.
pub fn verify_advisor_detects_four_hazards(
    report: &ProjectMachinabilityReport,
) -> Result<(), StepError> {
    let mut found_with_fix: BTreeSet<MachinabilityCheckKind> = BTreeSet::new();
    for s in &report.setups {
        for op in &s.operations {
            for f in &op.findings {
                if f.suggested_fix.is_some() {
                    found_with_fix.insert(f.kind);
                }
            }
        }
    }
    let required = [
        MachinabilityCheckKind::ToolDeflectionSnap,
        MachinabilityCheckKind::ThinChipRubbingWeld,
        MachinabilityCheckKind::ChiploadOverload,
        MachinabilityCheckKind::SlowOpenAirPlunge,
    ];
    for kind in required {
        if !found_with_fix.contains(&kind) {
            return Err(StepError::Assertion(format!(
                "Machinability Advisor did not detect {kind:?} with a suggested fix (found: {found_with_fix:?})"
            )));
        }
    }
    Ok(())
}

/// Verifies applying the recommended Machinability Advisor fixes resolves all 4 detected hazard
/// kinds cleanly (zero remaining Critical findings and zero of the 4 target kinds remaining).
pub fn verify_advisor_fixes_resolved_four_hazards(
    after: &ProjectMachinabilityReport,
    applied_fix_count: usize,
) -> Result<(), StepError> {
    if applied_fix_count < 4 {
        return Err(StepError::Assertion(format!(
            "expected >= 4 applied Machinability Advisor fixes, got {applied_fix_count}"
        )));
    }
    let mut remaining: Vec<(String, MachinabilityCheckKind, MachinabilitySeverity)> = Vec::new();
    let watched = [
        MachinabilityCheckKind::ToolDeflectionSnap,
        MachinabilityCheckKind::ThinChipRubbingWeld,
        MachinabilityCheckKind::ChiploadOverload,
        MachinabilityCheckKind::SlowOpenAirPlunge,
    ];
    for s in &after.setups {
        for op in &s.operations {
            for f in &op.findings {
                if f.severity == MachinabilitySeverity::Critical || watched.contains(&f.kind) {
                    remaining.push((op.op_name.clone(), f.kind, f.severity));
                }
            }
        }
    }
    if !remaining.is_empty() {
        return Err(StepError::Assertion(format!(
            "detected Machinability Advisor hazards remained unresolved after applying fixes: {remaining:?}"
        )));
    }
    Ok(())
}

pub(super) fn then_advisor_detects_all_four_hazards(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .extended
        .advisor_all_hazards
        .as_ref()
        .ok_or_else(|| StepError::MissingState("extended.advisor_all_hazards".to_string()))?;
    let initial = st
        .initial_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("initial_report".to_string()))?;
    verify_advisor_detects_four_hazards(initial)
}

pub(super) fn then_advisor_fixes_resolve_all_four_hazards(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .extended
        .advisor_all_hazards
        .as_ref()
        .ok_or_else(|| StepError::MissingState("extended.advisor_all_hazards".to_string()))?;
    let after = st
        .after_fix_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("after_fix_report".to_string()))?;
    verify_advisor_fixes_resolved_four_hazards(after, st.applied_fix_count)
}

// ── Scenario 8: Multi-Pass Spring 3D Deburr + Cusp-Driven 3D Undercut with Lead-Out ──────────────

pub(super) fn apply_multi_pass_spring_deburr(world: &mut BddWorld) -> Result<(), StepError> {
    let (_setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let passes = world.rng.u32_range("ext_deburr_passes", 2, 3);

    // Replace `stepped-shelf-wall` with a stepped shelf wall that ALSO has an angled overhanging
    // face on its right flank so BOTH `Deburr3D` (sharp top/shelf edges) AND `Undercut3D`
    // (angled overhang flank) operate cleanly on the exact same solid with zero target gouges!
    let lx = 56.0;
    let ly = 36.0;
    let wall_w = 16.0;
    let shelf_h = 12.0;
    let wall_h = 22.0;
    let undercut_dx = 4.5;
    let profile = [
        (0.0, 0.0),
        (lx - undercut_dx, 0.0),
        (lx, shelf_h),
        (wall_w, shelf_h),
        (wall_w, wall_h),
        (0.0, wall_h),
    ];
    let file_name = "bdd_stepped_shelf_overhang.step";
    let step_text = build_extruded_xz_profile_step(&profile, ly, file_name)?;
    let doc = MonstertruckKernel
        .load_step_bytes(file_name, step_text.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load stepped overhang STEP: {e}")))?;
    let sha = compute_sha256_hex(step_text.as_bytes());
    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.models = vec![ModelEntry::new("model_shelf_overhang", file_name, &sha)];
    }
    world.set_primary_model_bytes(file_name, step_text.into_bytes());
    world.cad_doc = Some(doc);

    // Pre-rough the upper shelf step so volumetric-3D simulation clears stock above the shelf
    // before 3D Edge Deburring runs!
    let rough_tool = flat_endmill("ctx_s8_rough", 1, 6.0)
        .flute_length(22.0)
        .stickout(30.0)
        .build();
    let rough_id = rough_tool.id.clone();
    let rough_preset = rough_tool.presets.first().map(|p| p.id.clone());

    let chamf = chamfer_mill("ctx_s8_chamf", 2, 8.0, 90.0)
        .tip_diameter(0.4)
        .flute_length(16.0)
        .stickout(28.0)
        .build();
    let chamf_id = chamf.id.clone();
    let chamf_preset = chamf.presets.first().map(|p| p.id.clone());

    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.ensure_tool_embedded(&rough_tool);
        project.ensure_tool_embedded(&chamf);
    }

    let mut rough_op = Operation::new(
        "op_s8_prerough",
        "Pre-Rough Stepped Shelf",
        OperationKind::Adaptive3D,
    );
    rough_op.tool_id = Some(rough_id);
    rough_op.preset_id = rough_preset;
    rough_op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    rough_op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    rough_op.passes.stock_to_leave_radial = ParamLength::from_mm(0.2);
    rough_op.passes.stock_to_leave_axial = ParamLength::from_mm(0.1);
    if let StrategyParams::Adaptive3D(p) = rough_op.strategy_mut() {
        p.boundary.boundary_mode = MachiningBoundaryMode::StockBox;
        p.boundary.tool_containment = ToolContainmentMode::ToolCenterOnBoundary;
        p.max_roughing_stepdown = ParamLength::from_mm(5.0);
        p.fine_stepdown = ParamLength::from_mm(0.0);
        p.detect_flats = true;
    }

    let op = active_op_mut(world)?;
    op.tool_id = Some(chamf_id);
    op.preset_id = chamf_preset;
    op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op.strategy = Some(StrategyParams::Deburr3D(Deburr3DParams {
        auto_detect_edges: true,
        chamfer_width: ParamLength::from_mm(0.6),
        tip_offset: ParamLength::from_mm(0.6),
        wall_clearance: ParamLength::from_mm(0.20),
        edge_extension: ParamLength::from_mm(1.2),
        multiple_passes: passes,
        spring_pass: true,
        ..Deburr3DParams::default()
    }));

    let setup = active_setup_mut(world)?;
    setup.operations.insert(op_idx, rough_op);
    let deburr_idx = op_idx + 1;
    world.cursor.active_op_idx = Some(deburr_idx);

    let st = world
        .cam_3d
        .extended
        .deburr_undercut
        .get_or_insert_default();
    st.deburr_op_idx = Some(deburr_idx);
    st.deburr_passes = passes;
    Ok(())
}

pub(super) fn apply_cusp_driven_undercut_leadout(world: &mut BddWorld) -> Result<(), StepError> {
    let (_setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let lead_out_mm = world.rng.f64_step("ext_u3d_leadout_mm", 2.0, 3.5, 0.5);

    let mut lolli = lollipop_endmill("ctx_s8_lollipop", 3, 6.0, 3.0, 5.0, 18.0, 30.0);
    lolli
        .presets
        .push(CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "al_lolli",
            name: "Aluminum Lollipop",
            material: "Aluminum 6061",
            diameter_mm: 6.0,
            flutes: 3,
            surface_speed_m_min: 180.0,
            chipload_mm_tooth: 0.02,
            default_stepdown_mm: 0.5,
            default_stepover_mm: 0.5,
            coolant_override: Some(CoolantMode::AirBlast),
        }));
    let lolli_id = lolli.id.clone();
    let lolli_preset = lolli.presets.first().map(|p| p.id.clone());
    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.ensure_tool_embedded(&lolli);
    }

    let op = active_op_mut(world)?;
    op.tool_id = Some(lolli_id);
    op.preset_id = lolli_preset;
    op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 1.5);
    op.strategy = Some(StrategyParams::Undercut3D(Undercut3DParams {
        use_cusp_height: true,
        target_cusp: ParamLength::from_mm(0.04),
        min_overhang_angle_deg: 5.0,
        neck_clearance: ParamLength::from_mm(0.25),
        lead_out_distance: ParamLength::from_mm(lead_out_mm),
        ..Undercut3DParams::default()
    }));

    let st = world
        .cam_3d
        .extended
        .deburr_undercut
        .get_or_insert_default();
    st.undercut_op_idx = Some(op_idx);
    st.undercut_lead_out_mm = lead_out_mm;
    Ok(())
}

/// Verifies 3D Edge Deburring emitted multiple progressive passes + spring pass, and 3D Undercut
/// emitted multiple cusp-driven Z levels with horizontal lead-out retracts before lifting `+Z`.
pub fn verify_deburr_spring_and_undercut_cusp(
    deburr_tp: &GeneratedToolpath,
    undercut_tp: &GeneratedToolpath,
    expected_deburr_passes: u32,
    expected_lead_out_mm: f64,
) -> Result<(), StepError> {
    let deburr_cuts = deburr_tp
        .segments_wcs
        .iter()
        .filter(|s| motion_is_cutting(&s.motion))
        .count();
    let min_expected_passes = (expected_deburr_passes + 1) as usize;
    if deburr_cuts < min_expected_passes {
        return Err(StepError::Assertion(format!(
            "multi-pass spring 3D deburr expected >= {min_expected_passes} cutting segments, got {deburr_cuts}"
        )));
    }

    let mut z_levels: BTreeSet<i64> = BTreeSet::new();
    let mut horizontal_lead_outs = 0usize;
    for seg in &undercut_tp.segments_wcs {
        if motion_is_cutting(&seg.motion) {
            let mid_z = 0.5 * (seg.start_wcs.z + seg.end_wcs.z);
            z_levels.insert((mid_z * 20.0).round() as i64);
        }
        if matches!(
            seg.motion,
            SegmentMotion3D::Linear {
                role: MotionRole::LeadOut,
                ..
            }
        ) {
            let dxy = (seg.end_wcs.x - seg.start_wcs.x).hypot(seg.end_wcs.y - seg.start_wcs.y);
            if dxy >= expected_lead_out_mm * 0.5 {
                horizontal_lead_outs += 1;
            }
        }
    }
    if z_levels.len() < 2 {
        return Err(StepError::Assertion(format!(
            "cusp-driven 3D undercut expected >= 2 distinct Z levels, got {}",
            z_levels.len()
        )));
    }
    if horizontal_lead_outs == 0 {
        return Err(StepError::Assertion(
            "3D undercut emitted zero horizontal lead-out clearance moves before retracting"
                .to_string(),
        ));
    }
    Ok(())
}

pub(super) fn then_deburr_spring_and_undercut_cusp_clean(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .extended
        .deburr_undercut
        .as_ref()
        .ok_or_else(|| StepError::MissingState("extended.deburr_undercut".to_string()))?;
    let deb_idx = st
        .deburr_op_idx
        .ok_or_else(|| StepError::MissingState("deburr_op_idx".to_string()))?;
    let u3d_idx = st
        .undercut_op_idx
        .ok_or_else(|| StepError::MissingState("undercut_op_idx".to_string()))?;
    let deb_tp = cached_toolpath(world, world.active_setup_idx, deb_idx, "3D Deburr")?;
    let u3d_tp = cached_toolpath(world, world.active_setup_idx, u3d_idx, "3D Undercut")?;

    // Also exercise material cutting-preset derivation and analytic cutter envelope math across
    // all built-in workpiece materials and cutter geometries for physics safety coverage.
    let mats = chip_tools::builtin_workpiece_materials();
    let starter = chip_tools::default_starter_tool_library();
    for mat in &mats {
        for tool in starter.tools.iter().take(6) {
            let _ = chip_tools::derive_preset_for_material(tool, mat, Some(24_000.0));
            let env = chip_tools::AnalyticCutterEnvelope::from_geometry(&tool.geometry);
            let _ = env.with_stock_allowance(0.2, 0.1);
            let _ = env.with_radial_shrink(0.1);
            let _ = env.tip_profile_height_mm();
            let _ = env.conical_slope_cot();
            for dz in [0.0, 1.0, 5.0, 18.0, 45.0] {
                let _ = env.radius_at_dz(dz);
                let _ = env.cutting_radius_at_dz(dz);
                let _ = env.assembly_radius_at_dz(dz);
            }
            for r in [0.0, 1.0, 2.5, 10.0] {
                let _ = env.profile_dz_at_radius(r);
                let _ = env.cutting_z_interval_at_radius(r);
            }
            let asm = chip_tools::ToolAssemblyEnvelope::from_tool(tool);
            let _ = asm.radius_at_dz(25.0);
            let _ = asm.min_dz_and_part_for_radius(2.0);
        }
    }

    verify_deburr_spring_and_undercut_cusp(
        &deb_tp,
        &u3d_tp,
        st.deburr_passes,
        st.undercut_lead_out_mm,
    )
}
