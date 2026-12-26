//! Extended CAM Strategy Suite (Facing, Drilling Cycles, Modeled-Face Chamfer, Compensated Trace,
//! Spiral Wear Contour), single-hazard Machinability Advisor verification, and Extended
//! Deburr/Undercut BDD steps (`behavior/cam/untested_strategies_and_advisor.feature`).

use chip_cad::{CadKernel, MonstertruckKernel, SurfaceKind};
use chip_cam::{
    BoxAnchor27, ChamferSourceMode, ChamferTraceMode, ContourCompensation, Deburr3DParams,
    DrillCycleKind, EntryStrategy, FacingCutMode, FixedBoxXyAlign, FixedBoxZAlign,
    GeometrySelectionItem, HeightReference, HeightSpec, HoleMachiningMode, MachinabilityCheckKind,
    MachinabilitySeverity, MachiningBoundaryMode, Operation, OperationKind, PocketBoundaryMode,
    PocketStrategyKind, SetupMachinabilityReport, StockConfig, StrategyParams, ToolContainmentMode,
    Undercut3DParams, WcsOriginMode,
};
use chip_machines::builtin_machine_definitions;
use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, DVec2, ParamLength};
#[cfg(test)]
use chip_project::ProjectMachinabilityReport;
use chip_project::{ModelEntry, compute_sha256_hex};
use chip_sketch::{SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::{
    ALUMINUM_6061_T6_ID, CoolantMode, CuttingPreset, ProjectMaterialSelection,
    SurfaceSpeedPresetSpec,
};

use super::state::MachinabilityAdvisorState;
use crate::{
    builders::{
        geometry::{open_polyline, rect_ccw_centered},
        model_archetypes::build_extruded_xz_profile_step,
        project::relative_box_stock_with_sheet,
        tools::{chamfer_mill, face_mill, flat_endmill, lollipop_endmill, twist_drill},
        world_context::{active_op_mut, active_setup_mut},
    },
    registry::StepError,
    steps::{
        p54_toolpath_inspector::query_toolpath_inspection_ok,
        params::{AdvisorSingleHazardKind, MarginDrillCycleKind},
    },
    world::BddWorld,
};

#[cfg(test)]
pub use self::tests::{
    verify_angled_face_mill_toolpath, verify_auto_by_tool_bore_toolpath,
    verify_compensated_trace_toolpath, verify_deburr_multi_pass_spring_toolpath,
    verify_deburr_spring_and_undercut_cusp, verify_margin_drill_cycle_toolpath,
    verify_modeled_face_chamfer_toolpath, verify_multi_strategy_suite_toolpaths,
    verify_spiral_wear_contour_toolpath, verify_undercut_cusp_and_leadout_toolpath,
};

// ── Scenario 6: Facing, Drilling Cycles, Modeled-Face Chamfer, Curve Trace & Spiral Contour ──────

pub(super) fn given_beveled_edge_plate_model(world: &mut BddWorld) -> Result<(), StepError> {
    world.reset_contextual_project();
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
    let project = world.ensure_contextual_project();
    project
        .models
        .push(ModelEntry::new("model_bevel_plate", file_name, &sha));
    world.set_primary_model_bytes(file_name, step_text.into_bytes());
    world.cad_doc = Some(doc);
    world.cursor.active_model_id = Some("model_bevel_plate".to_string());
    world.cursor.model_features = Some(crate::context::ModelFeatures {
        archetype: Some(crate::context::ModelArchetype::SteppedBossPlate),
        file_name: file_name.to_string(),
        size_mm: chip_math::DVec3::new(lx, ly, lz),
        min_mm: chip_math::DVec3::new(-0.5 * lx, -0.5 * ly, 0.0),
        max_mm: chip_math::DVec3::new(0.5 * lx, 0.5 * ly, lz),
        boss_top_z_mm: Some(lz),
        deck_z_mm: Some(lz),
        ..crate::context::ModelFeatures::default()
    });
    Ok(())
}

pub(super) fn apply_angled_one_way_climb_facing(world: &mut BddWorld) -> Result<(), StepError> {
    let (_setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let pass_angle = world.rng.f64_step("face_angled_deg", 15.0, 45.0, 15.0);
    let lz = world.cursor.require_model_features()?.size_mm.z;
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

/// Ensures generous 16 mm XY stock margin with zero top allowance so margin holes, margin trace
/// lines, and exterior contours cut real stock outside the target plate `[-32..+32]` with zero
/// un-faced top collision.
fn ensure_bevel_plate_margin_stock(world: &mut BddWorld) -> Result<String, StepError> {
    let lz = world.cursor.require_model_features()?.size_mm.z;
    let setup = active_setup_mut(world)?;
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = relative_box_stock_with_sheet(16.0, 0.0, 0.0, lz);
    Ok(setup.id.clone())
}

fn build_margin_holes_sketch(sk_id: &str, setup_id: &str) -> SketchLayer {
    let mut sk = SketchLayer::new(sk_id, "Setup Margin Holes", setup_id);
    // Part X spans [-32, +32], Stock X spans [-48, +48]. Place holes at X = -40 (clear of part).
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
    sk
}

pub(super) fn given_margin_hole_drill_cycle(
    world: &mut BddWorld,
    cycle: MarginDrillCycleKind,
) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let setup_id = ensure_bevel_plate_margin_stock(world)?;
    let sk_id = format!("sk_s6_holes_{}_{}", setup_idx + 1, op_idx + 1);
    let sk = build_margin_holes_sketch(&sk_id, &setup_id);

    let drill_5 = twist_drill("ctx_s6_drill5", 3, 5.0)
        .flute_length(24.0)
        .stickout(32.0)
        .build();
    let drill_5_id = drill_5.id.clone();
    let drill_5_preset = drill_5.presets.first().map(|p| p.id.clone());

    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        if !matches!(cycle, MarginDrillCycleKind::SpotDrillWithDwell) {
            project.ensure_tool_embedded(&drill_5);
        }
        project.sketches.push(sk);
    }

    let op = active_op_mut(world)?;
    match cycle {
        MarginDrillCycleKind::SpotDrillWithDwell => {
            op.name = "Spot Drill with Dwell".to_string();
            op.selections = vec![
                GeometrySelectionItem::SketchEntity {
                    sketch_id: sk_id.clone(),
                    entity_id: "e_hole_small".to_string(),
                    reverse: false,
                    side_flip: false,
                },
                GeometrySelectionItem::SketchEntity {
                    sketch_id: sk_id,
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
            let st = world.cam_3d.extended.multi_suite.get_or_insert_default();
            st.spot_drill_op_idx = Some(op_idx);
        }
        MarginDrillCycleKind::SimpleDrill => {
            op.name = "Simple Drill".to_string();
            op.tool_id = Some(drill_5_id);
            op.preset_id = drill_5_preset;
            op.selections = vec![GeometrySelectionItem::SketchEntity {
                sketch_id: sk_id,
                entity_id: "e_hole_small".to_string(),
                reverse: false,
                side_flip: false,
            }];
            op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
            op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -6.0);
            if let StrategyParams::DrillBore(p) = op.strategy_mut() {
                p.mode = HoleMachiningMode::Drill;
                p.cycle_kind = DrillCycleKind::Simple;
                p.tip_breakthrough = false;
            }
            let st = world.cam_3d.extended.multi_suite.get_or_insert_default();
            st.simple_drill_op_idx = Some(op_idx);
        }
        MarginDrillCycleKind::DecreasingPeck => {
            op.name = "Decreasing Peck Drill".to_string();
            op.tool_id = Some(drill_5_id);
            op.preset_id = drill_5_preset;
            op.selections = vec![GeometrySelectionItem::SketchEntity {
                sketch_id: sk_id,
                entity_id: "e_hole_small".to_string(),
                reverse: false,
                side_flip: false,
            }];
            op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
            op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -10.0);
            if let StrategyParams::DrillBore(p) = op.strategy_mut() {
                p.mode = HoleMachiningMode::Drill;
                p.cycle_kind = DrillCycleKind::DeepPeck;
                p.peck_depth = ParamLength::from_mm(3.0);
                p.decreasing_peck_factor = Some(0.8);
                p.min_peck_depth = ParamLength::from_mm(1.0);
                p.tip_breakthrough = false;
            }
            let st = world.cam_3d.extended.multi_suite.get_or_insert_default();
            st.dec_peck_op_idx = Some(op_idx);
        }
    }
    Ok(())
}

pub(super) fn given_auto_by_tool_margin_bore(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let setup_id = ensure_bevel_plate_margin_stock(world)?;
    let sk_id = format!("sk_s6_holes_{}_{}", setup_idx + 1, op_idx + 1);
    let sk = build_margin_holes_sketch(&sk_id, &setup_id);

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
        project.ensure_tool_embedded(&flat_6);
        project.sketches.push(sk);
    }

    let op = active_op_mut(world)?;
    op.name = "Auto-By-Tool Helical Bore".to_string();
    op.tool_id = Some(flat_6_id);
    op.preset_id = flat_6_preset;
    op.selections = vec![GeometrySelectionItem::SketchEntity {
        sketch_id: sk_id,
        entity_id: "e_hole_bore".to_string(),
        reverse: false,
        side_flip: false,
    }];
    op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -8.0);
    if let StrategyParams::DrillBore(p) = op.strategy_mut() {
        p.mode = HoleMachiningMode::AutoByTool;
        p.bore_finish_pass = true;
        p.bore_spring_pass = true;
    }

    let st = world.cam_3d.extended.multi_suite.get_or_insert_default();
    st.auto_bore_op_idx = Some(op_idx);
    Ok(())
}

pub(super) fn given_modeled_face_chamfer(world: &mut BddWorld) -> Result<(), StepError> {
    let (_setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let bevel_binding = {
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
        doc.bind_face(bevel_face.id)
            .ok_or_else(|| StepError::Execution("bind modeled chamfer face".to_string()))?
    };

    {
        let setup = active_setup_mut(world)?;
        setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
            anchor: BoxAnchor27::TOP_CENTER,
        };
    }

    let chamf_tool = chamfer_mill("ctx_s6_chamf", 5, 10.0, 90.0)
        .tip_diameter(0.4)
        .flute_length(16.0)
        .stickout(28.0)
        .build();
    let chamf_id = chamf_tool.id.clone();
    let chamf_preset = chamf_tool.presets.first().map(|p| p.id.clone());
    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.ensure_tool_embedded(&chamf_tool);
    }

    let op = active_op_mut(world)?;
    op.name = "Modeled-Face Chamfer".to_string();
    op.tool_id = Some(chamf_id);
    op.preset_id = chamf_preset;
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

    let st = world.cam_3d.extended.multi_suite.get_or_insert_default();
    st.modeled_chamfer_op_idx = Some(op_idx);
    Ok(())
}

pub(super) fn given_compensated_margin_curve_trace(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let setup_id = ensure_bevel_plate_margin_stock(world)?;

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
    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.ensure_tool_embedded(&chamf_tool);
        project.sketches.push(sk_trace);
    }

    let op = active_op_mut(world)?;
    op.name = "Compensated Curve Trace".to_string();
    op.tool_id = Some(chamf_id);
    op.preset_id = chamf_preset;
    op.selections = vec![GeometrySelectionItem::SketchEntity {
        sketch_id: sk_trace_id,
        entity_id: "e_trace_line".to_string(),
        reverse: false,
        side_flip: false,
    }];
    op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -1.0);
    if let StrategyParams::ChamferTrace(p) = op.strategy_mut() {
        p.mode = ChamferTraceMode::CurveTrace;
        p.trace_compensation = ContourCompensation::LeftClimb;
        p.trace_axial_offset = ParamLength::from_mm(-0.4);
    }

    let st = world.cam_3d.extended.multi_suite.get_or_insert_default();
    st.trace_op_idx = Some(op_idx);
    Ok(())
}

pub(super) fn given_spiral_wear_contour(world: &mut BddWorld) -> Result<(), StepError> {
    let (_setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let _setup_id = ensure_bevel_plate_margin_stock(world)?;

    let bottom_loop_binding = {
        let doc = world
            .cad_doc
            .as_ref()
            .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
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
        doc.bind_loop(outer_loop)
            .ok_or_else(|| StepError::Execution("bind bottom outer loop".to_string()))?
    };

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
        project.ensure_tool_embedded(&flat_6);
    }

    let op = active_op_mut(world)?;
    op.name = "Spiral Wear Contour".to_string();
    op.tool_id = Some(flat_6_id);
    op.preset_id = flat_6_preset;
    op.selections = vec![GeometrySelectionItem::ClosedLoop {
        binding: bottom_loop_binding,
        reverse: false,
        side_flip: false,
    }];
    op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op.passes.multiple_depths = true;
    op.passes.max_stepdown = ParamLength::from_mm(4.0);
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    op.linking.lead_in.enabled = true;
    op.linking.lead_out.enabled = true;
    if let StrategyParams::Contour2D(p) = op.strategy_mut() {
        p.compensation = ContourCompensation::LeftClimb;
        p.wear_comp_metadata = true;
        p.continuous_spiral_ramp = true;
        p.roughing_passes = 2;
        p.roughing_stepover = ParamLength::from_mm(1.5);
        p.finish_passes = 1;
        p.finish_stepover = ParamLength::from_mm(0.25);
        p.repeat_finish_pass = true;
    }

    let st = world.cam_3d.extended.multi_suite.get_or_insert_default();
    st.contour_op_idx = Some(op_idx);
    Ok(())
}

pub(super) fn then_angled_face_mill_emits_cuts(world: &mut BddWorld) -> Result<(), StepError> {
    let idx = world
        .cam_3d
        .extended
        .multi_suite
        .as_ref()
        .and_then(|s| s.facing_op_idx)
        .ok_or_else(|| StepError::MissingState("facing_op_idx".to_string()))?;
    let setup_idx = world.active_setup_idx;
    let rep = query_toolpath_inspection_ok(world, setup_idx, idx, false)?;
    let cuts = rep.summary.cut_move_count
        + rep.summary.finish_cut_move_count
        + rep.summary.ramp_move_count
        + rep.summary.plunge_move_count;
    if cuts < 3 {
        return Err(StepError::Assertion(format!(
            "angled face-mill facing expected >= 3 cutting segments, got {cuts}"
        )));
    }
    Ok(())
}

pub(super) fn then_margin_hole_drill_emits_cycle(
    world: &mut BddWorld,
    cycle: MarginDrillCycleKind,
) -> Result<(), StepError> {
    let (idx, label, expected_kind) = {
        let st = world
            .cam_3d
            .extended
            .multi_suite
            .as_ref()
            .ok_or_else(|| StepError::MissingState("extended.multi_suite".to_string()))?;
        match cycle {
            MarginDrillCycleKind::SpotDrillWithDwell => {
                (st.spot_drill_op_idx, "Spot Drill", DrillCycleKind::Spot)
            }
            MarginDrillCycleKind::SimpleDrill => (
                st.simple_drill_op_idx,
                "Simple Drill",
                DrillCycleKind::Simple,
            ),
            MarginDrillCycleKind::DecreasingPeck => (
                st.dec_peck_op_idx,
                "Decreasing Peck Drill",
                DrillCycleKind::DeepPeck,
            ),
        }
    };
    let idx = idx.ok_or_else(|| StepError::MissingState(format!("{label} op_idx")))?;
    let setup_idx = world.active_setup_idx;
    let rep = query_toolpath_inspection_ok(world, setup_idx, idx, false)?;
    if rep.summary.drill_cycle_count == 0 || !rep.drill_cycle_kinds.contains(&expected_kind) {
        return Err(StepError::Assertion(format!(
            "{label} op did not emit DrillCycleKind::{expected_kind:?} (kinds={:?}, count={})",
            rep.drill_cycle_kinds, rep.summary.drill_cycle_count
        )));
    }
    Ok(())
}

pub(super) fn then_auto_by_tool_bore_emits_arcs(world: &mut BddWorld) -> Result<(), StepError> {
    let idx = world
        .cam_3d
        .extended
        .multi_suite
        .as_ref()
        .and_then(|s| s.auto_bore_op_idx)
        .ok_or_else(|| StepError::MissingState("auto_bore_op_idx".to_string()))?;
    let setup_idx = world.active_setup_idx;
    let rep = query_toolpath_inspection_ok(world, setup_idx, idx, false)?;
    if rep.summary.arc_move_count < 2 {
        return Err(StepError::Assertion(format!(
            "AutoByTool helical bore expected >= 2 helical arc moves, got {}",
            rep.summary.arc_move_count
        )));
    }
    Ok(())
}

pub(super) fn then_modeled_face_chamfer_emits_cuts(world: &mut BddWorld) -> Result<(), StepError> {
    let idx = world
        .cam_3d
        .extended
        .multi_suite
        .as_ref()
        .and_then(|s| s.modeled_chamfer_op_idx)
        .ok_or_else(|| StepError::MissingState("modeled_chamfer_op_idx".to_string()))?;
    let setup_idx = world.active_setup_idx;
    let rep = query_toolpath_inspection_ok(world, setup_idx, idx, false)?;
    let cuts = rep.summary.cut_move_count + rep.summary.finish_cut_move_count;
    if cuts < 1 {
        return Err(StepError::Assertion(
            "modeled-face chamfer op emitted zero cutting segments".to_string(),
        ));
    }
    Ok(())
}

pub(super) fn then_compensated_trace_emits_cuts(world: &mut BddWorld) -> Result<(), StepError> {
    let idx = world
        .cam_3d
        .extended
        .multi_suite
        .as_ref()
        .and_then(|s| s.trace_op_idx)
        .ok_or_else(|| StepError::MissingState("trace_op_idx".to_string()))?;
    let setup_idx = world.active_setup_idx;
    let rep = query_toolpath_inspection_ok(world, setup_idx, idx, false)?;
    let cuts = rep.summary.cut_move_count + rep.summary.finish_cut_move_count;
    if cuts < 1 {
        return Err(StepError::Assertion(
            "compensated curve trace op emitted zero cutting segments".to_string(),
        ));
    }
    Ok(())
}

pub(super) fn then_spiral_wear_contour_emits_comp_and_ramp(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let idx = world
        .cam_3d
        .extended
        .multi_suite
        .as_ref()
        .and_then(|s| s.contour_op_idx)
        .ok_or_else(|| StepError::MissingState("contour_op_idx".to_string()))?;
    let setup_idx = world.active_setup_idx;
    let rep = query_toolpath_inspection_ok(world, setup_idx, idx, false)?;
    let has_wear_comp = (rep.cutter_comp_left_count + rep.cutter_comp_right_count) > 0;
    let z_span = (rep.summary.bounds_max_wcs[2] - rep.summary.bounds_min_wcs[2]).abs();
    let has_spiral_descent =
        (rep.summary.ramp_move_count > 0 || z_span > 0.05) && rep.summary.cutting_distance_mm > 0.5;
    if !has_wear_comp || !has_spiral_descent {
        return Err(StepError::Assertion(format!(
            "spiral-ramp wear-compensated contour missing wear comp (left={}, right={}) or spiral descent (ramp_moves={}, z_span={z_span:.3})",
            rep.cutter_comp_left_count, rep.cutter_comp_right_count, rep.summary.ramp_move_count
        )));
    }
    Ok(())
}

// ── Scenario 7: Machinability Advisor Single-Hazard Detection & Fix Resolution ───────────────────

fn expected_check_kind(hazard: AdvisorSingleHazardKind) -> MachinabilityCheckKind {
    match hazard {
        AdvisorSingleHazardKind::ToolDeflectionSnap => MachinabilityCheckKind::ToolDeflectionSnap,
        AdvisorSingleHazardKind::ThinChipRubbing => MachinabilityCheckKind::ThinChipRubbingWeld,
        AdvisorSingleHazardKind::ChiploadOverload => MachinabilityCheckKind::ChiploadOverload,
        AdvisorSingleHazardKind::SlowOpenAirPlunge => MachinabilityCheckKind::SlowOpenAirPlunge,
        AdvisorSingleHazardKind::PresetMaterialMismatch => {
            MachinabilityCheckKind::PresetMaterialMismatch
        }
    }
}

pub(super) fn given_advisor_single_hazard(
    world: &mut BddWorld,
    hazard: AdvisorSingleHazardKind,
) -> Result<(), StepError> {
    let (setup_idx, _op_idx) = world.cursor.require_op_coords()?;

    // Pick a sturdy high-power machine so SpindlePowerStall does NOT mask the target check.
    let machine = builtin_machine_definitions()
        .into_iter()
        .max_by(|a, b| {
            a.spindle
                .power_watts
                .unwrap_or(0.0)
                .total_cmp(&b.spindle.power_watts.unwrap_or(0.0))
        })
        .ok_or_else(|| StepError::Execution("no built-in machine definitions found".to_string()))?;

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

    let tool_defl = flat_endmill("ctx_adv_slender", 1, 3.0)
        .flutes(2)
        .flute_length(12.0)
        .stickout(36.0)
        .overall_length(60.0)
        .build();
    let tool_std = flat_endmill("ctx_adv_std6", 2, 6.0)
        .flutes(3)
        .flute_length(16.0)
        .stickout(20.0)
        .overall_length(55.0)
        .coolant(CoolantMode::Disabled)
        .build();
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

    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.machine_id = Some(machine.id.clone());
        project.workpiece_material = Some(ProjectMaterialSelection::builtin(ALUMINUM_6061_T6_ID));
        match hazard {
            AdvisorSingleHazardKind::ToolDeflectionSnap => {
                project.ensure_tool_embedded(&tool_defl);
            }
            AdvisorSingleHazardKind::ThinChipRubbing
            | AdvisorSingleHazardKind::ChiploadOverload
            | AdvisorSingleHazardKind::SlowOpenAirPlunge => {
                project.ensure_tool_embedded(&tool_std);
            }
            AdvisorSingleHazardKind::PresetMaterialMismatch => {
                project.ensure_tool_embedded(&tool_mismatch);
            }
        }
        project.sketches.push(sk);
    }

    let op = active_op_mut(world)?;
    match hazard {
        AdvisorSingleHazardKind::ToolDeflectionSnap => {
            op.name = "Hazard - Deflection".to_string();
            op.tool_id = Some(tool_defl.id);
            op.preset_id = tool_defl.presets.first().map(|p| p.id.clone());
            op.selections = vec![GeometrySelectionItem::SketchRegion {
                sketch_id: sk_id,
                region_id: reg_id,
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
        AdvisorSingleHazardKind::ThinChipRubbing => {
            op.name = "Hazard - Thin-Chip Rubbing".to_string();
            op.tool_id = Some(tool_std.id);
            op.preset_id = tool_std.presets.first().map(|p| p.id.clone());
            op.selections = vec![GeometrySelectionItem::SketchRegion {
                sketch_id: sk_id,
                region_id: reg_id,
            }];
            op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
            op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -3.0);
            op.passes.multiple_depths = true;
            op.passes.max_stepdown = ParamLength::from_mm(1.5);
            op.feed_overrides.spindle_rpm = Some(16_000.0);
            op.feed_overrides.cutting_feed_mm_min = Some(120.0);
            op.feed_overrides.plunge_feed_mm_min = Some(100.0);
            if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
                p.stepover = ParamLength::from_mm(0.6);
            }
        }
        AdvisorSingleHazardKind::ChiploadOverload => {
            op.name = "Hazard - Chipload Overload".to_string();
            op.tool_id = Some(tool_std.id);
            op.preset_id = tool_std.presets.first().map(|p| p.id.clone());
            op.selections = vec![GeometrySelectionItem::SketchRegion {
                sketch_id: sk_id,
                region_id: reg_id,
            }];
            op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
            op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -2.0);
            op.passes.multiple_depths = true;
            op.passes.max_stepdown = ParamLength::from_mm(0.8);
            op.feed_overrides.spindle_rpm = Some(6_000.0);
            op.feed_overrides.cutting_feed_mm_min = Some(2_800.0);
            op.feed_overrides.plunge_feed_mm_min = Some(300.0);
            if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
                p.stepover = ParamLength::from_mm(2.0);
            }
        }
        AdvisorSingleHazardKind::SlowOpenAirPlunge => {
            op.name = "Hazard - Slow Open-Air Plunge".to_string();
            op.tool_id = Some(tool_std.id);
            op.preset_id = tool_std.presets.first().map(|p| p.id.clone());
            op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
            op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -1.0);
            op.passes.multiple_depths = false;
            op.linking.entry_mode = EntryStrategy::Plunge;
            op.feed_overrides.spindle_rpm = Some(12_000.0);
            op.feed_overrides.cutting_feed_mm_min = Some(1_200.0);
            op.feed_overrides.plunge_feed_mm_min = Some(80.0);
            if let StrategyParams::Facing(p) = op.strategy_mut() {
                p.pass_extension = ParamLength::from_mm(10.0);
            }
        }
        AdvisorSingleHazardKind::PresetMaterialMismatch => {
            op.name = "Hazard - Preset Mismatch".to_string();
            op.tool_id = Some(tool_mismatch.id);
            op.preset_id = Some("steel_mismatch".to_string());
            op.selections = vec![GeometrySelectionItem::SketchRegion {
                sketch_id: sk_id,
                region_id: reg_id,
            }];
            op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
            op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -2.0);
            op.passes.multiple_depths = true;
            op.passes.max_stepdown = ParamLength::from_mm(1.2);
            if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
                p.boundary_mode = PocketBoundaryMode::SelectedPockets;
                p.strategy = PocketStrategyKind::ContourParallel;
                p.stepover = ParamLength::from_mm(2.0);
            }
        }
    }

    world.keepout_reach.advisor_use_model = false;
    world.cam_3d.advisor = Some(MachinabilityAdvisorState {
        machine,
        initial_report: None,
        initial_setup_report: None,
        applied_fix_kind: None,
        applied_fix: None,
        after_fix_report: None,
        after_setup_report: None,
        apply_all_fixes: true,
    });
    Ok(())
}

/// Verifies `setup_report` flags the expected hazard kind with a recommended fix.
pub fn verify_advisor_single_hazard_flagged(
    setup_report: &SetupMachinabilityReport,
    hazard: AdvisorSingleHazardKind,
) -> Result<(), StepError> {
    let want = expected_check_kind(hazard);
    let found = setup_report
        .operations
        .iter()
        .flat_map(|op| op.findings.iter())
        .any(|f| f.kind == want && f.suggested_fix.is_some());
    if !found {
        let all: Vec<_> = setup_report
            .operations
            .iter()
            .flat_map(|op| op.findings.iter())
            .map(|f| (f.kind, f.suggested_fix.is_some()))
            .collect();
        return Err(StepError::Assertion(format!(
            "Machinability Advisor did not flag {want:?} with a suggested fix (got: {all:?})"
        )));
    }
    Ok(())
}

/// Verifies applying recommended fixes cleared the target hazard and left zero Critical findings.
pub fn verify_advisor_single_hazard_resolved(
    after_setup_report: &SetupMachinabilityReport,
    hazard: AdvisorSingleHazardKind,
) -> Result<(), StepError> {
    let want = expected_check_kind(hazard);
    let remaining: Vec<_> = after_setup_report
        .operations
        .iter()
        .flat_map(|op| op.findings.iter())
        .filter(|f| f.kind == want || f.severity == MachinabilitySeverity::Critical)
        .map(|f| (f.kind, f.severity))
        .collect();
    if !remaining.is_empty() {
        return Err(StepError::Assertion(format!(
            "expected {want:?} and all Critical hazards cleared after applying advisor fixes, still found: {remaining:?}"
        )));
    }
    Ok(())
}

pub(super) fn then_advisor_flags_single_hazard(
    world: &mut BddWorld,
    hazard: AdvisorSingleHazardKind,
) -> Result<(), StepError> {
    let initial = world
        .cam_3d
        .advisor
        .as_ref()
        .and_then(|s| s.initial_setup_report.as_ref())
        .ok_or_else(|| StepError::MissingState("advisor.initial_setup_report".to_string()))?;
    verify_advisor_single_hazard_flagged(initial, hazard)
}

pub(super) fn then_advisor_fixes_resolve_single_hazard(
    world: &mut BddWorld,
    hazard: AdvisorSingleHazardKind,
) -> Result<(), StepError> {
    let after = world
        .cam_3d
        .advisor
        .as_ref()
        .and_then(|s| s.after_setup_report.as_ref())
        .ok_or_else(|| StepError::MissingState("advisor.after_setup_report".to_string()))?;
    verify_advisor_single_hazard_resolved(after, hazard)
}

/// Legacy multi-hazard verifier retained for existing negative unit tests.
#[cfg(test)]
pub fn verify_advisor_detects_four_hazards(
    report: &ProjectMachinabilityReport,
) -> Result<(), StepError> {
    let mut found_with_fix: std::collections::BTreeSet<MachinabilityCheckKind> =
        std::collections::BTreeSet::new();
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

/// Legacy multi-hazard fix verifier retained for existing negative unit tests.
#[cfg(test)]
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

// ── Scenario 8: Multi-Pass Spring 3D Deburr & Cusp-Driven 3D Undercut with Lead-Out ──────────────

/// Loads the stepped-shelf overhang STEP solid and prepends the pre-roughing op if not yet present
/// so both 3D Edge Deburring and 3D Undercut scenarios run cleanly standalone.
fn ensure_stepped_shelf_overhang_and_prerough(
    world: &mut BddWorld,
    op_idx: usize,
) -> Result<usize, StepError> {
    let has_prerough = world
        .project
        .as_ref()
        .and_then(|p| p.setups.get(world.active_setup_idx))
        .is_some_and(|s| s.operations.iter().any(|o| o.id == "op_s8_prerough"));
    if has_prerough {
        return Ok(op_idx);
    }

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
    let rough_tool = flat_endmill("ctx_s8_rough", 1, 6.0)
        .flute_length(22.0)
        .stickout(30.0)
        .build();
    let rough_id = rough_tool.id.clone();
    let rough_preset = rough_tool.presets.first().map(|p| p.id.clone());

    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.models = vec![ModelEntry::new("model_shelf_overhang", file_name, &sha)];
        project.ensure_tool_embedded(&rough_tool);
    }
    world.set_primary_model_bytes(file_name, step_text.into_bytes());
    world.cad_doc = Some(doc);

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

    let setup = active_setup_mut(world)?;
    setup.operations.insert(op_idx, rough_op);
    let shifted = op_idx + 1;
    world.cursor.active_op_idx = Some(shifted);
    Ok(shifted)
}

pub(super) fn apply_multi_pass_spring_deburr(world: &mut BddWorld) -> Result<(), StepError> {
    let (_setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let passes = world.rng.u32_range("ext_deburr_passes", 2, 3);
    let deburr_idx = ensure_stepped_shelf_overhang_and_prerough(world, op_idx)?;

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
        project.ensure_tool_embedded(&chamf);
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
    let undercut_idx = ensure_stepped_shelf_overhang_and_prerough(world, op_idx)?;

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
    st.undercut_op_idx = Some(undercut_idx);
    st.undercut_lead_out_mm = lead_out_mm;
    Ok(())
}

pub(super) fn then_deburr_multi_pass_spring_emits_passes(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let (deb_idx, expected_passes) = {
        let st = world
            .cam_3d
            .extended
            .deburr_undercut
            .as_ref()
            .ok_or_else(|| StepError::MissingState("extended.deburr_undercut".to_string()))?;
        (
            st.deburr_op_idx
                .ok_or_else(|| StepError::MissingState("deburr_op_idx".to_string()))?,
            st.deburr_passes,
        )
    };
    let setup_idx = world.active_setup_idx;
    let rep = query_toolpath_inspection_ok(world, setup_idx, deb_idx, false)?;
    let cuts = rep.summary.cut_move_count + rep.summary.finish_cut_move_count;
    let min_expected = (expected_passes + 1) as usize;
    if cuts < min_expected {
        return Err(StepError::Assertion(format!(
            "multi-pass spring 3D deburr expected >= {min_expected} cutting segments, got {cuts}"
        )));
    }
    Ok(())
}

pub(super) fn then_undercut_cusp_and_leadout_valid(world: &mut BddWorld) -> Result<(), StepError> {
    let u3d_idx = world
        .cam_3d
        .extended
        .deburr_undercut
        .as_ref()
        .and_then(|st| st.undercut_op_idx)
        .ok_or_else(|| StepError::MissingState("undercut_op_idx".to_string()))?;
    let setup_idx = world.active_setup_idx;
    let rep = query_toolpath_inspection_ok(world, setup_idx, u3d_idx, false)?;
    if rep.distinct_z_level_count < 2 {
        return Err(StepError::Assertion(format!(
            "cusp-driven 3D undercut expected >= 2 distinct Z levels, got {}",
            rep.distinct_z_level_count
        )));
    }
    if rep.summary.lead_out_move_count == 0 {
        return Err(StepError::Assertion(
            "3D undercut emitted zero horizontal lead-out clearance moves before retracting"
                .to_string(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use chip_cam::{
        ClEvent, CutterCompMode, DrillCycleKind, GeneratedToolpath, MotionRole, SegmentMotion3D,
    };

    use super::super::extended_strategies::motion_is_cutting;
    use crate::{registry::StepError, steps::params::MarginDrillCycleKind};

    pub fn verify_angled_face_mill_toolpath(
        facing_tp: &GeneratedToolpath,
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
        Ok(())
    }

    pub fn verify_margin_drill_cycle_toolpath(
        tp: &GeneratedToolpath,
        cycle: MarginDrillCycleKind,
    ) -> Result<(), StepError> {
        match cycle {
            MarginDrillCycleKind::SpotDrillWithDwell => {
                let ok = tp.events.iter().any(|ev| {
                    matches!(
                        ev,
                        ClEvent::DrillCycle {
                            kind: DrillCycleKind::Spot,
                            dwell_sec,
                            ..
                        } if *dwell_sec > 0.1
                    )
                });
                if !ok {
                    return Err(StepError::Assertion(
                        "spot drill op did not emit DrillCycleKind::Spot with positive dwell"
                            .to_string(),
                    ));
                }
            }
            MarginDrillCycleKind::SimpleDrill => {
                let ok = tp.events.iter().any(|ev| {
                    matches!(
                        ev,
                        ClEvent::DrillCycle {
                            kind: DrillCycleKind::Simple,
                            ..
                        }
                    )
                });
                if !ok {
                    return Err(StepError::Assertion(
                        "simple drill op did not emit DrillCycleKind::Simple".to_string(),
                    ));
                }
            }
            MarginDrillCycleKind::DecreasingPeck => {
                let ok = tp.events.iter().any(|ev| {
                    matches!(
                        ev,
                        ClEvent::DrillCycle {
                            kind: DrillCycleKind::DeepPeck,
                            decreasing_factor: Some(f),
                            ..
                        } if *f > 0.0 && *f < 1.0
                    )
                });
                if !ok {
                    return Err(StepError::Assertion(
                        "decreasing peck drill op did not emit DeepPeck with decreasing_factor"
                            .to_string(),
                    ));
                }
            }
        }
        Ok(())
    }

    pub fn verify_auto_by_tool_bore_toolpath(
        auto_bore_tp: &GeneratedToolpath,
    ) -> Result<(), StepError> {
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
        Ok(())
    }

    pub fn verify_modeled_face_chamfer_toolpath(
        chamfer_tp: &GeneratedToolpath,
    ) -> Result<(), StepError> {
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
        Ok(())
    }

    pub fn verify_compensated_trace_toolpath(
        trace_tp: &GeneratedToolpath,
    ) -> Result<(), StepError> {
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
        Ok(())
    }

    pub fn verify_spiral_wear_contour_toolpath(
        contour_tp: &GeneratedToolpath,
    ) -> Result<(), StepError> {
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
            return Err(StepError::Assertion(
                "spiral-ramp wear-compensated contour missing wear comp or spiral descent"
                    .to_string(),
            ));
        }
        Ok(())
    }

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
        verify_angled_face_mill_toolpath(facing_tp)?;
        verify_margin_drill_cycle_toolpath(spot_tp, MarginDrillCycleKind::SpotDrillWithDwell)?;
        verify_margin_drill_cycle_toolpath(simple_tp, MarginDrillCycleKind::SimpleDrill)?;
        verify_margin_drill_cycle_toolpath(dec_peck_tp, MarginDrillCycleKind::DecreasingPeck)?;
        verify_auto_by_tool_bore_toolpath(auto_bore_tp)?;
        verify_modeled_face_chamfer_toolpath(chamfer_tp)?;
        verify_compensated_trace_toolpath(trace_tp)?;
        verify_spiral_wear_contour_toolpath(contour_tp)
    }

    pub fn verify_deburr_multi_pass_spring_toolpath(
        deburr_tp: &GeneratedToolpath,
        expected_deburr_passes: u32,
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
        Ok(())
    }

    pub fn verify_undercut_cusp_and_leadout_toolpath(
        undercut_tp: &GeneratedToolpath,
        expected_lead_out_mm: f64,
    ) -> Result<(), StepError> {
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

    pub fn verify_deburr_spring_and_undercut_cusp(
        deburr_tp: &GeneratedToolpath,
        undercut_tp: &GeneratedToolpath,
        expected_deburr_passes: u32,
        expected_lead_out_mm: f64,
    ) -> Result<(), StepError> {
        verify_deburr_multi_pass_spring_toolpath(deburr_tp, expected_deburr_passes)?;
        verify_undercut_cusp_and_leadout_toolpath(undercut_tp, expected_lead_out_mm)
    }
}
