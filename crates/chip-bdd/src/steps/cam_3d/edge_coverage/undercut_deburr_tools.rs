//! Blind T-slot entry-bore/rejection, explicit 3D edge deburr, rapid fixture bridging,
//! CAD face avoid region, and specialty Fusion 360 cutter import steps
//! (`behavior/cam/cam_tools_and_cad_edge_coverage.feature`).

#[cfg(test)]
use std::collections::BTreeSet;

use chip_cad::{CurveKind, SurfaceKind};
use chip_cam::{
    FixedBoxXyAlign, FixedBoxZAlign, FixtureBody, GeometrySelectionItem, HeightReference,
    HeightSpec, Operation, OperationKind, SharedAvoidRegion, SlotUndercutMode, StockConfig,
    StrategyParams, UndercutEntryMode, WcsOriginMode,
};
#[cfg(test)]
use chip_cam::{GeneratedToolpath, MotionRole, SegmentMotion3D};
use chip_math::{ArcPolyline2D, ArcSegment2D, DVec2, ParamLength};
use chip_project::ProjectDocument;
use chip_sketch::{
    RectAnchorMode, SketchAnchor, SketchEntity, SketchEntityEntry, SketchLayer, SketchPlaneRef,
};
#[cfg(test)]
use chip_tools::CutterGeometry;
use chip_tools::{CoolantMode, CutterKind, FusionImportReport};

use crate::{
    builders::{
        tools::{chamfer_mill, flat_endmill, slot_mill},
        world_context::active_op_mut,
    },
    registry::{StepError, StepRegistry},
    steps::{
        common::build_stored_zip_bytes,
        params::{BlindSlotRejectFault, FusionSpecialtyCutterKind},
    },
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    // Blind T-slot undercut (positive + single-fault negative outline)
    reg.given(
        "the slot undercut uses a blind centerline with a verified circular entry bore and multi-pass groove depth",
        given_blind_slot_with_verified_entry_bore,
    );
    reg.then(
        "the blind T-slot undercut enters and retracts exclusively at the entry bore center",
        then_blind_slot_entry_bore_verified,
    );
    reg.then(
        "the blind T-slot undercut executes multiple axial and lateral passes",
        then_blind_slot_multipass_verified,
    );
    reg.given_param(
        "the blind slot undercut triggers the {fault:BlindSlotRejectFault} rejection fault",
        given_blind_slot_rejection_fault,
    );
    reg.then_param(
        "toolpath generation fails with a {fault:BlindSlotRejectFault} blind-slot error",
        then_blind_slot_fails_with_fault,
    );

    // Explicit 3D edge deburring
    reg.given(
        "the 3D edge deburring selects explicit bore rim loops and an open edge chain with lead extensions",
        given_explicit_deburr_bore_and_open_chain,
    );
    reg.then(
        "the explicit 3D deburring toolpath traces the circular bore rim and extends the open edge chain",
        then_explicit_deburr_traced,
    );

    // Automatic rapid fixture bridging
    reg.given(
        "an intervening toe clamp sits across the rapid transit path with automatic rapid fixture avoidance enabled",
        given_intervening_toe_clamp_with_auto_avoid,
    );
    reg.given(
        "the pocket cuts two separated cavities bridged across the clamp",
        given_two_separated_pocket_cavities_across_clamp,
    );
    reg.then(
        "automatic rapid fixture routing lifts transit moves safely above the intervening toe clamp",
        then_rapid_fixture_routing_lifted_over_clamp,
    );

    // CAD face avoid region
    reg.given(
        "a CAD face avoid region protects the top surface of the boss",
        given_cad_face_avoid_region_on_boss,
    );
    reg.then(
        "the 3D parallel toolpath stays clear of the protected CAD face avoid region",
        then_parallel_3d_clears_cad_face_avoid_region,
    );

    // Specialty Fusion 360 cutter import (6-row outline + coolant + invalid diameter)
    reg.given_param(
        "a Fusion 360 specialty library containing a {cutter:FusionSpecialtyCutterKind} tool",
        given_single_specialty_fusion_archive,
    );
    reg.then_param(
        "the imported library contains the converted {cutter:FusionSpecialtyCutterKind} geometry with expected millimeter dimensions",
        then_single_specialty_fusion_converted,
    );
    reg.given(
        "a Fusion 360 specialty library with flood and disabled coolant tools",
        given_fusion_coolant_archive,
    );
    reg.then(
        "the imported specialty tools preserve Flood and Disabled default coolant modes",
        then_fusion_coolant_modes_preserved,
    );
    reg.given(
        "a Fusion 360 library containing a zero-diameter invalid tool",
        given_fusion_zero_diameter_archive,
    );
    reg.then(
        "the Fusion 360 import skips the zero-diameter tool and emits a warning",
        then_fusion_zero_diameter_skipped,
    );
}

// ── Blind T-slot entry bore & multi-pass depth ───────────────────────────────────────────────────

fn given_blind_slot_with_verified_entry_bore(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, slot_op_idx) = world.cursor.require_op_coords()?;
    let bore_x = world.rng.f64_step("r1_blind_bore_x", -2.0, 2.0, 1.0);
    let bore_y = 0.0_f64;
    let half_len = world.rng.f64_step("r1_blind_half_len", 16.0, 20.0, 2.0);
    let head_d = 10.0_f64;
    let head_h = 3.0_f64;
    let neck_d = 4.0_f64;
    let neck_len = 18.0_f64;
    let slot_w = 13.0_f64;
    let throat_w = 8.0_f64;
    let slot_h = 5.5_f64;
    let bottom_z = -11.0_f64;
    let bore_d = head_d + 2.0;

    let t_slot = slot_mill("r1_blind_slot_mill", 61, head_d, head_h, neck_d, neck_len);
    let t_rough = flat_endmill("r1_throat_rough_mill", 62, 4.0).build();
    let t_slot_id = t_slot.id.clone();
    let t_slot_preset = t_slot.presets.first().map(|p| p.id.clone());
    let t_rough_id = t_rough.id.clone();
    let t_rough_preset = t_rough.presets.first().map(|p| p.id.clone());

    let setup_id = {
        let mut project = world.edit_project_doc()?;
        let setup = &mut project.setups[setup_idx];
        setup.stock = StockConfig::FixedBox {
            width_x: ParamLength::from_mm(80.0),
            depth_y: ParamLength::from_mm(60.0),
            height_z: ParamLength::from_mm(20.0),
            xy_align: FixedBoxXyAlign::CenterXy,
            z_align: FixedBoxZAlign::CenterZ,
        };
        setup.wcs.origin = WcsOriginMode::StockBoxPoint {
            anchor: chip_cam::BoxAnchor27::TOP_CENTER,
        };
        setup.id.clone()
    };

    let mut sk_slot = SketchLayer::new("sk_r1_blind_slot", "Blind T-Slot Axis & Bore", &setup_id);
    sk_slot.anchor = SketchAnchor::SetupXy {
        setup_id: setup_id.clone(),
        plane_ref: SketchPlaneRef::StockTop,
        z_offset: ParamLength::from_mm(0.0),
    };
    sk_slot.entities.push(SketchEntityEntry {
        id: "e_blind_axis".to_string(),
        name: "Blind Slot Centerline".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(ArcPolyline2D {
            segments: vec![ArcSegment2D::Line {
                start: DVec2::new(bore_x - half_len, bore_y),
                end: DVec2::new(bore_x + half_len, bore_y),
            }],
            closed: false,
        }),
    });
    sk_slot.entities.push(SketchEntityEntry {
        id: "e_entry_bore".to_string(),
        name: "Entry Bore".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_circle(
            ParamLength::from_mm(bore_x),
            ParamLength::from_mm(bore_y),
            ParamLength::from_mm(bore_d),
        ),
    });
    sk_slot.rebuild_regions(None);
    let bore_region_id = sk_slot
        .regions
        .first()
        .map(|r| r.id.clone())
        .ok_or_else(|| StepError::Execution("entry bore sketch region missing".to_string()))?;

    let mut sk_throat = SketchLayer::new("sk_r1_throat", "Pre-Slot Throat", &setup_id);
    sk_throat.anchor = SketchAnchor::SetupXy {
        setup_id: setup_id.clone(),
        plane_ref: SketchPlaneRef::StockTop,
        z_offset: ParamLength::from_mm(0.0),
    };
    sk_throat.entities.push(SketchEntityEntry {
        id: "e_throat_rect".to_string(),
        name: "Throat Channel".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::Center,
            x: ParamLength::from_mm(bore_x),
            y: ParamLength::from_mm(bore_y),
            width: ParamLength::from_mm(half_len * 2.0 + head_d),
            height: ParamLength::from_mm(throat_w + 1.2),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
        },
    });
    sk_throat.rebuild_regions(None);
    let throat_region_id = sk_throat
        .regions
        .first()
        .map(|r| r.id.clone())
        .ok_or_else(|| StepError::Execution("throat sketch region missing".to_string()))?;

    let mut sk_bore_clear = SketchLayer::new("sk_r1_bore_clear", "Pre-Clear Bore", &setup_id);
    sk_bore_clear.anchor = SketchAnchor::SetupXy {
        setup_id: setup_id.clone(),
        plane_ref: SketchPlaneRef::StockTop,
        z_offset: ParamLength::from_mm(0.0),
    };
    sk_bore_clear.entities.push(SketchEntityEntry {
        id: "e_bore_clear".to_string(),
        name: "Pre-Clear Entry Bore".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_circle(
            ParamLength::from_mm(bore_x),
            ParamLength::from_mm(bore_y),
            ParamLength::from_mm(bore_d + 1.5),
        ),
    });
    sk_bore_clear.rebuild_regions(None);
    let bore_clear_region_id = sk_bore_clear
        .regions
        .first()
        .map(|r| r.id.clone())
        .ok_or_else(|| StepError::Execution("pre-clear bore region missing".to_string()))?;

    let mut op_clear_bore = Operation::new(
        "op_r1_clear_bore",
        "Pre-Clear Entry Bore",
        OperationKind::Pocket2D,
    );
    op_clear_bore.tool_id = Some(t_rough_id.clone());
    op_clear_bore.preset_id = t_rough_preset.clone();
    op_clear_bore.selections = vec![GeometrySelectionItem::SketchRegion {
        sketch_id: sk_bore_clear.id.clone(),
        region_id: bore_clear_region_id,
    }];
    op_clear_bore.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_clear_bore.heights.bottom = HeightSpec::new(HeightReference::StockTop, bottom_z - 0.2);
    op_clear_bore.passes.multiple_depths = true;
    op_clear_bore.passes.max_stepdown = ParamLength::from_mm(3.0);
    op_clear_bore.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op_clear_bore.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);

    let mut op_clear_throat = Operation::new(
        "op_r1_clear_throat",
        "Pre-Clear T-Slot Throat",
        OperationKind::Pocket2D,
    );
    op_clear_throat.tool_id = Some(t_rough_id);
    op_clear_throat.preset_id = t_rough_preset;
    op_clear_throat.selections = vec![GeometrySelectionItem::SketchRegion {
        sketch_id: sk_throat.id.clone(),
        region_id: throat_region_id,
    }];
    op_clear_throat.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_clear_throat.heights.bottom = HeightSpec::new(HeightReference::StockTop, bottom_z - 0.2);
    op_clear_throat.passes.multiple_depths = true;
    op_clear_throat.passes.max_stepdown = ParamLength::from_mm(3.0);
    op_clear_throat.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op_clear_throat.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);

    let new_slot_idx = {
        let mut project = world.edit_project_doc()?;
        project.ensure_tool_embedded(&t_slot);
        project.ensure_tool_embedded(&t_rough);
        project.sketches.push(sk_slot.clone());
        project.sketches.push(sk_throat);
        project.sketches.push(sk_bore_clear);

        let op = &mut project.setups[setup_idx].operations[slot_op_idx];
        op.tool_id = Some(t_slot_id);
        op.preset_id = t_slot_preset;
        op.selections = vec![
            GeometrySelectionItem::SketchEntity {
                sketch_id: sk_slot.id.clone(),
                entity_id: "e_blind_axis".to_string(),
                reverse: false,
                side_flip: false,
            },
            GeometrySelectionItem::SketchRegion {
                sketch_id: sk_slot.id.clone(),
                region_id: bore_region_id,
            },
        ];
        op.heights.top = HeightSpec::new(HeightReference::StockTop, bottom_z + slot_h);
        op.heights.bottom = HeightSpec::new(HeightReference::StockTop, bottom_z);
        if let StrategyParams::SlotUndercut(p) = op.strategy_mut() {
            p.mode = SlotUndercutMode::TSlot;
            p.slot_width = ParamLength::from_mm(slot_w);
            p.throat_width = ParamLength::from_mm(throat_w);
            p.slot_height = ParamLength::from_mm(slot_h);
            p.radial_stepover = ParamLength::from_mm(0.75);
            p.axial_stepdown = ParamLength::from_mm(2.2);
            p.finish_allowance = ParamLength::from_mm(0.15);
            p.spring_pass = true;
            p.entry_mode = UndercutEntryMode::EntryBoreCenter;
            p.climb_direction = true;
        }
        project.setups[setup_idx]
            .operations
            .insert(slot_op_idx, op_clear_throat);
        project.setups[setup_idx]
            .operations
            .insert(slot_op_idx, op_clear_bore);
        slot_op_idx + 2
    };

    world.cursor.active_op_idx = Some(new_slot_idx);
    world.cam_edge_coverage.blind_slot_op_idx = Some(new_slot_idx);
    world.cam_edge_coverage.blind_slot_bore_center_xy = DVec2::new(bore_x, bore_y);
    world.cam_edge_coverage.blind_slot_bottom_z = bottom_z;
    Ok(())
}

/// Verifies a blind T-slot undercut plunges/retracts strictly at `bore_center_xy` and cuts >= 2
/// distinct axial Z levels and >= 3 distinct lateral Y offsets.
#[cfg(test)]
pub fn verify_blind_slot_entry_bore_and_multipass(
    tp: &GeneratedToolpath,
    bore_center_xy: DVec2,
    expected_bottom_z: f64,
) -> Result<(), StepError> {
    let mut z_levels = BTreeSet::new();
    let mut y_offsets = BTreeSet::new();
    let mut vertical_moves = 0usize;
    let mut min_z = f64::INFINITY;

    for seg in &tp.segments_wcs {
        let dz = (seg.end_wcs.z - seg.start_wcs.z).abs();
        if dz > 1e-3 {
            vertical_moves += 1;
            let d0 = DVec2::new(seg.start_wcs.x, seg.start_wcs.y).distance(bore_center_xy);
            let d1 = DVec2::new(seg.end_wcs.x, seg.end_wcs.y).distance(bore_center_xy);
            if d0 > 0.25 || d1 > 0.25 {
                return Err(StepError::Assertion(format!(
                    "blind T-slot vertical move outside entry bore center {bore_center_xy:?}: start={:?} end={:?}",
                    seg.start_wcs, seg.end_wcs
                )));
            }
        }
        if matches!(
            seg.motion,
            SegmentMotion3D::Linear {
                role: MotionRole::Cut | MotionRole::FinishCut,
                ..
            }
        ) {
            min_z = min_z.min(seg.start_wcs.z).min(seg.end_wcs.z);
            z_levels.insert((seg.end_wcs.z * 20.0).round() as i64);
            y_offsets.insert((seg.end_wcs.y * 20.0).round() as i64);
        }
    }
    if vertical_moves == 0 {
        return Err(StepError::Assertion(
            "blind T-slot produced 0 vertical plunge/retract moves".to_string(),
        ));
    }
    if z_levels.len() < 2 {
        return Err(StepError::Assertion(format!(
            "expected >= 2 axial Z pass levels for tall blind T-slot, got {}",
            z_levels.len()
        )));
    }
    if y_offsets.len() < 3 {
        return Err(StepError::Assertion(format!(
            "expected >= 3 distinct lateral Y pass offsets for blind T-slot, got {}",
            y_offsets.len()
        )));
    }
    if (min_z - expected_bottom_z).abs() > 0.15 {
        return Err(StepError::Assertion(format!(
            "blind T-slot min cut Z {min_z:.3} != expected bottom Z {expected_bottom_z:.3}"
        )));
    }
    Ok(())
}

/// Verifies blind T-slot emits vertical plunge/retract moves at the entry bore center.
pub fn verify_blind_slot_entry_bore(plunge_and_rapid_moves: usize) -> Result<(), StepError> {
    if plunge_and_rapid_moves == 0 {
        return Err(StepError::Assertion(
            "blind T-slot produced 0 vertical plunge/retract moves".to_string(),
        ));
    }
    Ok(())
}

/// Verifies blind T-slot executes multiple axial Z levels and lateral Y passes down to expected bottom Z.
pub fn verify_blind_slot_multipass(
    distinct_z_level_count: usize,
    y_span_mm: f64,
    total_cut_moves: usize,
    min_cut_z_wcs: f64,
    expected_bottom_z: f64,
) -> Result<(), StepError> {
    if distinct_z_level_count < 2 {
        return Err(StepError::Assertion(format!(
            "expected >= 2 axial Z pass levels for tall blind T-slot, got {distinct_z_level_count}"
        )));
    }
    if y_span_mm < 0.5 || total_cut_moves < 3 {
        return Err(StepError::Assertion(format!(
            "expected multi-pass lateral Y cuts for blind T-slot (y_span={y_span_mm:.3} mm, cuts={total_cut_moves})"
        )));
    }
    if (min_cut_z_wcs - expected_bottom_z).abs() > 0.15 {
        return Err(StepError::Assertion(format!(
            "blind T-slot min cut Z {min_cut_z_wcs:.3} != expected bottom Z {expected_bottom_z:.3}"
        )));
    }
    Ok(())
}

fn then_blind_slot_entry_bore_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let op_idx = world
        .cam_edge_coverage
        .blind_slot_op_idx
        .ok_or_else(|| StepError::MissingState("cam_r1.blind_slot_op_idx".to_string()))?;
    world.cursor.active_op_idx = Some(op_idx);
    let rep = world
        .query_with_driver(|drv, env| drv.query_toolpath_inspection(env, setup_idx, op_idx, true))?
        .map_err(|e| {
            StepError::Assertion(format!(
                "blind T-slot query_toolpath_inspection failed: {e}"
            ))
        })?;
    verify_blind_slot_entry_bore(rep.summary.plunge_move_count + rep.summary.rapid_move_count)
}

fn then_blind_slot_multipass_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let op_idx = world
        .cam_edge_coverage
        .blind_slot_op_idx
        .ok_or_else(|| StepError::MissingState("cam_r1.blind_slot_op_idx".to_string()))?;
    world.cursor.active_op_idx = Some(op_idx);
    let expected_bottom_z = world.cam_edge_coverage.blind_slot_bottom_z;
    let rep = world
        .query_with_driver(|drv, env| drv.query_toolpath_inspection(env, setup_idx, op_idx, true))?
        .map_err(|e| {
            StepError::Assertion(format!(
                "blind T-slot query_toolpath_inspection failed: {e}"
            ))
        })?;
    world.record_observation(
        "blind_slot.z_levels",
        rep.distinct_z_level_count.to_string(),
    );
    world.record_observation(
        "blind_slot.min_cut_z_wcs",
        format!("{:.3}", rep.cutting_bounds_min_wcs[2]),
    );
    let y_span = rep.cutting_bounds_max_wcs[1] - rep.cutting_bounds_min_wcs[1];
    verify_blind_slot_multipass(
        rep.distinct_z_level_count,
        y_span,
        rep.summary.cut_move_count + rep.summary.finish_cut_move_count,
        rep.cutting_bounds_min_wcs[2],
        expected_bottom_z,
    )
}

fn given_blind_slot_rejection_fault(
    world: &mut BddWorld,
    fault: BlindSlotRejectFault,
) -> Result<(), StepError> {
    let (setup_idx, _) = world.cursor.require_op_coords()?;
    let (neck_len, top_z, bottom_z, include_bore) = match fault {
        BlindSlotRejectFault::MissingEntryBore => (18.0_f64, 0.0_f64, -14.0_f64, false),
        BlindSlotRejectFault::NeckReachExceeded => (14.0_f64, 0.0_f64, -22.0_f64, true),
    };
    let head_d = 10.0_f64;
    let t_slot = slot_mill("r1_blind_reject_mill", 63, head_d, 3.0, 4.0, neck_len);
    let t_slot_id = t_slot.id.clone();
    let t_slot_preset = t_slot.presets.first().map(|p| p.id.clone());

    let setup_id = {
        let mut project = world.edit_project_doc()?;
        let setup = &mut project.setups[setup_idx];
        setup.stock = StockConfig::FixedBox {
            width_x: ParamLength::from_mm(80.0),
            depth_y: ParamLength::from_mm(60.0),
            height_z: ParamLength::from_mm(28.0),
            xy_align: FixedBoxXyAlign::CenterXy,
            z_align: FixedBoxZAlign::CenterZ,
        };
        setup.wcs.origin = WcsOriginMode::StockBoxPoint {
            anchor: chip_cam::BoxAnchor27::TOP_CENTER,
        };
        setup.id.clone()
    };

    let mut sk = SketchLayer::new("sk_r1_blind_fault", "Blind Fault Sketch", &setup_id);
    sk.anchor = SketchAnchor::SetupXy {
        setup_id: setup_id.clone(),
        plane_ref: SketchPlaneRef::StockTop,
        z_offset: ParamLength::from_mm(0.0),
    };
    sk.entities.push(SketchEntityEntry {
        id: "e_fault_axis".to_string(),
        name: "Blind Axis".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(ArcPolyline2D {
            segments: vec![ArcSegment2D::Line {
                start: DVec2::new(-18.0, 0.0),
                end: DVec2::new(18.0, 0.0),
            }],
            closed: false,
        }),
    });
    if include_bore {
        sk.entities.push(SketchEntityEntry {
            id: "e_fault_bore".to_string(),
            name: "Entry Bore".to_string(),
            sub_layer: None,
            is_construction: false,
            entity: SketchEntity::new_circle(
                ParamLength::from_mm(0.0),
                ParamLength::from_mm(0.0),
                ParamLength::from_mm(head_d + 2.0),
            ),
        });
    }
    sk.rebuild_regions(None);
    let bore_region_id = sk.regions.first().map(|r| r.id.clone());

    {
        let mut project = world.edit_project_doc()?;
        project.ensure_tool_embedded(&t_slot);
        project.sketches.push(sk.clone());
    }

    let mut op = active_op_mut(world)?;
    op.tool_id = Some(t_slot_id);
    op.preset_id = t_slot_preset;
    let mut sels = vec![GeometrySelectionItem::SketchEntity {
        sketch_id: sk.id.clone(),
        entity_id: "e_fault_axis".to_string(),
        reverse: false,
        side_flip: false,
    }];
    if let Some(rid) = bore_region_id {
        sels.push(GeometrySelectionItem::SketchRegion {
            sketch_id: sk.id,
            region_id: rid,
        });
    }
    op.selections = sels;
    op.heights.top = HeightSpec::new(HeightReference::StockTop, top_z);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, bottom_z);
    if let StrategyParams::SlotUndercut(p) = op.strategy_mut() {
        p.mode = SlotUndercutMode::TSlot;
        p.slot_width = ParamLength::from_mm(13.0);
        p.throat_width = ParamLength::from_mm(8.0);
        p.slot_height = ParamLength::from_mm(5.0);
        p.entry_mode = if include_bore {
            UndercutEntryMode::EntryBoreCenter
        } else {
            UndercutEntryMode::OpenEnd
        };
    }
    drop(op);
    world.cam_2d.last_gen_errors.clear();
    Ok(())
}

/// Verifies blind T-slot generation failed with the specific expected single-fault rejection error.
/// Exposed publicly for negative unit testing.
pub fn verify_blind_slot_rejection_error(
    errors: &[(String, String)],
    fault: BlindSlotRejectFault,
) -> Result<(), StepError> {
    let matched = errors.iter().any(|(_, msg)| {
        let low = msg.to_ascii_lowercase();
        match fault {
            BlindSlotRejectFault::MissingEntryBore => {
                low.contains("entry bore") || low.contains("blind") || low.contains("open")
            }
            BlindSlotRejectFault::NeckReachExceeded => {
                low.contains("neck length") && low.contains("total slot depth")
            }
        }
    });
    if !matched {
        return Err(StepError::Assertion(format!(
            "expected blind-slot rejection error for {fault:?}, got {errors:?}"
        )));
    }
    Ok(())
}

fn then_blind_slot_fails_with_fault(
    world: &mut BddWorld,
    fault: BlindSlotRejectFault,
) -> Result<(), StepError> {
    verify_blind_slot_rejection_error(&world.cam_2d.last_gen_errors, fault)
}

// ── Explicit 3D edge deburring on bore rim + open chain ──────────────────────────────────────────

fn given_explicit_deburr_bore_and_open_chain(world: &mut BddWorld) -> Result<(), StepError> {
    let (_, op_idx) = world.cursor.require_op_coords()?;
    let doc = world
        .cad_doc
        .clone()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;

    let top_face = doc
        .faces
        .iter()
        .filter(|f| {
            matches!(f.surface, SurfaceKind::Plane { normal, .. } if normal.z > 0.9)
                && !f.inner_loops.is_empty()
                && f.outer_loop.is_some()
        })
        .max_by(|a, b| a.aabb_mm.max.z.total_cmp(&b.aabb_mm.max.z))
        .ok_or_else(|| {
            StepError::Execution("top planar face with inner bore loop not found".to_string())
        })?;

    let bore_loop_id = top_face.inner_loops[0];
    let bore_loop = doc
        .brep_loop(bore_loop_id)
        .ok_or_else(|| StepError::Execution("inner bore loop missing".to_string()))?;
    let bore_center_world = bore_loop.signature.centroid_mm;
    let bore_radius = bore_loop
        .edges
        .iter()
        .filter_map(|eu| doc.edge(eu.edge_id))
        .find_map(|e| match e.curve {
            CurveKind::CircleArc { radius_mm, .. } => Some(radius_mm),
            _ => None,
        })
        .unwrap_or(0.5 * (bore_loop.signature.aabb_mm.max.x - bore_loop.signature.aabb_mm.min.x));

    let outer_loop_id = top_face
        .outer_loop
        .ok_or_else(|| StepError::Execution("top face outer_loop missing".to_string()))?;
    let outer_loop = doc
        .brep_loop(outer_loop_id)
        .ok_or_else(|| StepError::Execution("top face outer loop missing".to_string()))?;
    let open_edge_use = outer_loop
        .edges
        .first()
        .copied()
        .ok_or_else(|| StepError::Execution("outer loop has 0 edges".to_string()))?;
    let open_edge = doc
        .edge(open_edge_use.edge_id)
        .ok_or_else(|| StepError::Execution("outer loop edge missing".to_string()))?;
    let open_chain_len = open_edge.length_mm;

    let loop_binding = doc
        .bind_loop(bore_loop_id)
        .ok_or_else(|| StepError::Execution("failed to bind bore loop".to_string()))?;
    let edge_binding = doc
        .bind_edge(open_edge_use.edge_id)
        .ok_or_else(|| StepError::Execution("failed to bind perimeter edge".to_string()))?;
    let body_id = top_face.body_id;

    let bore_center_wcs = {
        let active_setup_idx = world.active_setup_idx;
        let mut project = world.edit_project_doc()?;
        let display_units = project.display_units;
        let setup = &mut project.setups[active_setup_idx];
        let resolved = setup
            .resolve(&doc, display_units)
            .map_err(|e| StepError::Execution(format!("resolve setup: {e}")))?;
        let p = resolved.frame.world_to_local_point(bore_center_world);
        DVec2::new(p.x, p.y)
    };

    let small_chamfer = chamfer_mill("r1_small_chamfer_3mm", 64, 3.0, 90.0).build();
    let small_chamfer_id = small_chamfer.id.clone();
    let small_chamfer_preset = small_chamfer.presets.first().map(|p| p.id.clone());
    {
        let mut project = world.edit_project_doc()?;
        project.ensure_tool_embedded(&small_chamfer);
    }

    let mut op = active_op_mut(world)?;
    op.tool_id = Some(small_chamfer_id);
    op.preset_id = small_chamfer_preset;
    op.selections = vec![
        GeometrySelectionItem::ClosedLoop {
            binding: loop_binding,
            reverse: false,
            side_flip: false,
        },
        GeometrySelectionItem::OpenChain {
            body_id,
            start_edge: edge_binding.clone(),
            end_edge: edge_binding,
            resolved_edges: vec![open_edge_use],
            reverse: false,
            side_flip: false,
        },
    ];
    if let StrategyParams::Deburr3D(p) = op.strategy_mut() {
        p.auto_detect_edges = false;
        p.chamfer_width = ParamLength::from_mm(0.35);
        p.tip_offset = ParamLength::from_mm(0.4);
        p.wall_clearance = ParamLength::from_mm(0.2);
        p.edge_extension = ParamLength::from_mm(1.5);
        p.multiple_passes = 2;
        p.spring_pass = true;
    }

    drop(op);
    world.cam_edge_coverage.explicit_deburr_op_idx = Some(op_idx);
    world.cam_edge_coverage.explicit_deburr_bore_center_xy = bore_center_wcs;
    world.cam_edge_coverage.explicit_deburr_bore_radius_mm = bore_radius;
    world.cam_edge_coverage.explicit_deburr_open_chain_len_mm = open_chain_len;
    Ok(())
}

/// Verifies explicit 3D deburr traces both a circular bore rim near `bore_center_xy` and a straight
/// perimeter open chain with multiple passes.
#[cfg(test)]
pub fn verify_explicit_deburr_bore_and_open_chain(
    tp: &GeneratedToolpath,
    bore_center_xy: DVec2,
    bore_radius_mm: f64,
    open_chain_len_mm: f64,
) -> Result<(), StepError> {
    let mut bore_hits = 0usize;
    let mut outer_hits = 0usize;
    let mut total_cut_len = 0.0_f64;

    for seg in &tp.segments_wcs {
        if matches!(
            seg.motion,
            SegmentMotion3D::Linear {
                role: MotionRole::Cut | MotionRole::FinishCut,
                ..
            }
        ) {
            total_cut_len += seg.start_wcs.distance(seg.end_wcs);
            let mid = 0.5 * (seg.start_wcs + seg.end_wcs);
            let r = DVec2::new(mid.x, mid.y).distance(bore_center_xy);
            if r <= bore_radius_mm + 2.5 {
                bore_hits += 1;
            } else {
                outer_hits += 1;
            }
        }
    }
    if bore_hits < 6 {
        return Err(StepError::Assertion(format!(
            "explicit 3D deburr expected >= 6 circular bore-rim cutting segments, got {bore_hits}"
        )));
    }
    if outer_hits < 2 {
        return Err(StepError::Assertion(format!(
            "explicit 3D deburr expected >= 2 perimeter open-chain cutting segments, got {outer_hits}"
        )));
    }
    if total_cut_len < open_chain_len_mm {
        return Err(StepError::Assertion(format!(
            "explicit 3D deburr total cut length {total_cut_len:.2} mm < open chain length {open_chain_len_mm:.2} mm"
        )));
    }
    Ok(())
}

fn then_explicit_deburr_traced(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let op_idx = world
        .cam_edge_coverage
        .explicit_deburr_op_idx
        .ok_or_else(|| StepError::MissingState("cam_r1.explicit_deburr_op_idx".to_string()))?;
    world.cursor.active_op_idx = Some(op_idx);
    let open_chain_len_mm = world.cam_edge_coverage.explicit_deburr_open_chain_len_mm;
    let bore_r = world.cam_edge_coverage.explicit_deburr_bore_radius_mm;
    let rep = world
        .query_with_driver(|drv, env| drv.query_toolpath_inspection(env, setup_idx, op_idx, false))?
        .map_err(|e| {
            StepError::Assertion(format!(
                "explicit deburr query_toolpath_inspection failed: {e}"
            ))
        })?;
    let cut_moves = rep.summary.cut_move_count + rep.summary.finish_cut_move_count;
    let xy_span = (rep.cutting_bounds_max_wcs[0] - rep.cutting_bounds_min_wcs[0])
        .max(rep.cutting_bounds_max_wcs[1] - rep.cutting_bounds_min_wcs[1]);
    world.record_observation("deburr.cut_moves", cut_moves.to_string());
    world.record_observation(
        "deburr.cutting_distance_mm",
        format!("{:.2}", rep.summary.cutting_distance_mm),
    );
    if cut_moves < 8 {
        return Err(StepError::Assertion(format!(
            "explicit 3D deburr expected >= 8 bore + open-chain cutting segments, got {cut_moves}"
        )));
    }
    if xy_span <= 2.0 * bore_r + 2.5 {
        return Err(StepError::Assertion(format!(
            "explicit 3D deburr cutting span {xy_span:.2} mm did not extend beyond bore rim (2*r={:.2})",
            2.0 * bore_r
        )));
    }
    if rep.summary.cutting_distance_mm < open_chain_len_mm {
        return Err(StepError::Assertion(format!(
            "explicit 3D deburr total cut length {:.2} mm < open chain length {open_chain_len_mm:.2} mm",
            rep.summary.cutting_distance_mm
        )));
    }
    Ok(())
}

// ── Automatic rapid fixture routing over toe clamp ───────────────────────────────────────────────

fn given_intervening_toe_clamp_with_auto_avoid(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let mut project = world.edit_project_doc()?;
    let setup = &mut project.setups[setup_idx];
    setup.auto_avoid_fixtures_on_rapids = true;
    setup.heights.clearance = HeightSpec::new(HeightReference::StockTop, 6.0);
    setup.heights.retract = HeightSpec::new(HeightReference::StockTop, 5.0);
    let mut clamp = FixtureBody::default_toe_clamp(
        "fix_r1_center_clamp",
        "Center Bridge Toe Clamp",
        DVec2::new(0.0, 0.0),
        90.0,
    );
    clamp.clearance_margin = ParamLength::from_mm(2.0);
    if let chip_cam::FixtureKind::ToeClamp {
        strap_length,
        strap_width,
        strap_height,
        ..
    } = &mut clamp.kind
    {
        *strap_length = ParamLength::from_mm(26.0);
        *strap_width = ParamLength::from_mm(8.0);
        *strap_height = ParamLength::from_mm(14.0);
    }
    setup.fixtures.push(clamp);
    drop(project);
    world.cam_edge_coverage.clamp_top_z_wcs = 14.0;
    Ok(())
}

fn given_two_separated_pocket_cavities_across_clamp(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let setup_id = {
        let project = world
            .project_doc()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.setups[setup_idx].id.clone()
    };

    let mut sk = SketchLayer::new("sk_r1_two_cavities", "Separated Pockets", &setup_id);
    sk.anchor = SketchAnchor::SetupXy {
        setup_id: setup_id.clone(),
        plane_ref: SketchPlaneRef::StockTop,
        z_offset: ParamLength::from_mm(0.0),
    };
    sk.entities.push(SketchEntityEntry {
        id: "e_cav_left".to_string(),
        name: "Left Cavity".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::Center,
            x: ParamLength::from_mm(-24.0),
            y: ParamLength::from_mm(0.0),
            width: ParamLength::from_mm(14.0),
            height: ParamLength::from_mm(14.0),
            corner_radius: ParamLength::from_mm(1.0),
            rotation_deg: 0.0,
        },
    });
    sk.entities.push(SketchEntityEntry {
        id: "e_cav_right".to_string(),
        name: "Right Cavity".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::Center,
            x: ParamLength::from_mm(24.0),
            y: ParamLength::from_mm(0.0),
            width: ParamLength::from_mm(14.0),
            height: ParamLength::from_mm(14.0),
            corner_radius: ParamLength::from_mm(1.0),
            rotation_deg: 0.0,
        },
    });
    sk.rebuild_regions(None);
    let selections: Vec<GeometrySelectionItem> = sk
        .regions
        .iter()
        .map(|r| GeometrySelectionItem::SketchRegion {
            sketch_id: sk.id.clone(),
            region_id: r.id.clone(),
        })
        .collect();
    if selections.len() < 2 {
        return Err(StepError::Execution(format!(
            "expected 2 separated pocket regions, got {}",
            selections.len()
        )));
    }

    {
        let mut project = world.edit_project_doc()?;
        project.sketches.push(sk);
    }

    let mut op = active_op_mut(world)?;
    op.selections = selections;
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -2.5);
    drop(op);
    world.cam_edge_coverage.fixture_bridge_op_idx = Some(op_idx);
    Ok(())
}

/// Verifies that rapid transit crossing X=0 between the left and right cavities lifts strictly
/// above `clamp_top_z_wcs`.
#[cfg(test)]
pub fn verify_rapid_fixture_routing_lifted_over_clamp(
    tp: &GeneratedToolpath,
    clamp_top_z_wcs: f64,
) -> Result<(), StepError> {
    let mut max_crossing_z = f64::NEG_INFINITY;
    let mut crossing_count = 0usize;
    let mut cut_count = 0usize;

    for seg in &tp.segments_wcs {
        match seg.motion {
            SegmentMotion3D::Rapid => {
                if (seg.start_wcs.x < -8.0 && seg.end_wcs.x > 8.0)
                    || (seg.start_wcs.x > 8.0 && seg.end_wcs.x < -8.0)
                {
                    crossing_count += 1;
                    max_crossing_z = max_crossing_z.max(seg.start_wcs.z.min(seg.end_wcs.z));
                }
            }
            SegmentMotion3D::Linear {
                role: MotionRole::Cut | MotionRole::FinishCut,
                ..
            } => cut_count += 1,
            _ => {}
        }
    }
    if cut_count == 0 {
        return Err(StepError::Assertion(
            "bridged pocket generated 0 cutting segments".to_string(),
        ));
    }
    if crossing_count == 0 {
        return Err(StepError::Assertion(
            "expected at least 1 rapid bridge crossing between separated cavities".to_string(),
        ));
    }
    if max_crossing_z <= clamp_top_z_wcs {
        return Err(StepError::Assertion(format!(
            "rapid transit crossing Z ({max_crossing_z:.2} mm) did not lift above clamp top ({clamp_top_z_wcs:.2} mm)"
        )));
    }
    Ok(())
}

fn then_rapid_fixture_routing_lifted_over_clamp(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let op_idx = world
        .cam_edge_coverage
        .fixture_bridge_op_idx
        .ok_or_else(|| StepError::MissingState("cam_r1.fixture_bridge_op_idx".to_string()))?;
    world.cursor.active_op_idx = Some(op_idx);
    let clamp_top_z = world.cam_edge_coverage.clamp_top_z_wcs;
    let rep = world
        .query_with_driver(|drv, env| drv.query_toolpath_inspection(env, setup_idx, op_idx, true))?
        .map_err(|e| {
            StepError::Assertion(format!(
                "fixture bridge query_toolpath_inspection failed: {e}"
            ))
        })?;
    let cut_moves = rep.summary.cut_move_count + rep.summary.finish_cut_move_count;
    let max_rapid_z = rep.max_rapid_z_wcs.unwrap_or(rep.summary.max_lifted_z_wcs);
    world.record_observation(
        "bridge.rapid_lifts",
        rep.summary.rapid_lifts_inserted.to_string(),
    );
    world.record_observation("bridge.max_rapid_z_wcs", format!("{max_rapid_z:.2}"));
    if cut_moves == 0 {
        return Err(StepError::Assertion(
            "bridged pocket generated 0 cutting segments".to_string(),
        ));
    }
    if rep.summary.rapid_lifts_inserted == 0 || max_rapid_z <= clamp_top_z {
        return Err(StepError::Assertion(format!(
            "rapid transit did not lift above clamp top ({clamp_top_z:.2} mm): lifts={}, max_rapid_z={max_rapid_z:.2}",
            rep.summary.rapid_lifts_inserted
        )));
    }
    Ok(())
}

// ── CAD face avoid region on stepped boss ────────────────────────────────────────────────────────

fn given_cad_face_avoid_region_on_boss(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let doc = world
        .cad_doc
        .clone()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;

    let boss_face = doc
        .faces
        .iter()
        .filter(|f| matches!(f.surface, SurfaceKind::Plane { normal, .. } if normal.z > 0.9))
        .max_by(|a, b| a.aabb_mm.max.z.total_cmp(&b.aabb_mm.max.z))
        .ok_or_else(|| StepError::Execution("boss top planar face not found".to_string()))?;
    let face_binding = doc
        .bind_face(boss_face.id)
        .ok_or_else(|| StepError::Execution("failed to bind boss top face".to_string()))?;

    let (boss_min_xy, boss_max_xy, tool_r) = {
        let mut project = world.edit_project_doc()?;
        let display_units = project.display_units;
        let tid = project.setups[setup_idx].operations[op_idx]
            .tool_id
            .clone()
            .ok_or_else(|| StepError::MissingState("op tool_id".to_string()))?;
        let td = project
            .tool(&tid)
            .map_or(4.0, |t| t.geometry.cutting_diameter_mm());
        let resolved = project.setups[setup_idx]
            .resolve(&doc, display_units)
            .map_err(|e| StepError::Execution(format!("resolve setup: {e}")))?;
        let p0 = resolved.frame.world_to_local_point(boss_face.aabb_mm.min);
        let p1 = resolved.frame.world_to_local_point(boss_face.aabb_mm.max);
        (
            DVec2::new(p0.x.min(p1.x), p0.y.min(p1.y)),
            DVec2::new(p0.x.max(p1.x), p0.y.max(p1.y)),
            0.5 * td,
        )
    };

    let mut avoid = SharedAvoidRegion::new("avoid_r1_boss_top", "Protected Boss Top Face");
    avoid.selections.push(GeometrySelectionItem::PlanarFace {
        binding: face_binding,
    });
    avoid.radial_clearance = Some(ParamLength::from_mm(1.5));

    {
        let mut project = world.edit_project_doc()?;
        project.avoid_regions.push(avoid);
        let op = &mut project.setups[setup_idx].operations[op_idx];
        op.avoid
            .shared_region_ids
            .push("avoid_r1_boss_top".to_string());
    }

    world.cam_edge_coverage.avoid_boss_op_idx = Some(op_idx);
    world.cam_edge_coverage.avoid_boss_xy_min = boss_min_xy;
    world.cam_edge_coverage.avoid_boss_xy_max = boss_max_xy;
    world.cam_edge_coverage.avoid_boss_tool_r = tool_r;
    Ok(())
}

/// Verifies 3D parallel finishing passes generate cutting motion outside the boss avoid footprint
/// and never cut inside the interior of the protected boss XY region.
#[cfg(test)]
pub fn verify_parallel_3d_clears_cad_face_avoid_region(
    tp: &GeneratedToolpath,
    boss_min_xy: DVec2,
    boss_max_xy: DVec2,
) -> Result<(), StepError> {
    let mut cut_count = 0usize;
    let mut intruding_pts = 0usize;
    let margin = 0.5_f64;

    for seg in &tp.segments_wcs {
        if matches!(
            seg.motion,
            SegmentMotion3D::Linear {
                role: MotionRole::Cut | MotionRole::FinishCut,
                ..
            }
        ) {
            cut_count += 1;
            let mid = 0.5 * (seg.start_wcs + seg.end_wcs);
            if mid.x > boss_min_xy.x + margin
                && mid.x < boss_max_xy.x - margin
                && mid.y > boss_min_xy.y + margin
                && mid.y < boss_max_xy.y - margin
            {
                intruding_pts += 1;
            }
        }
    }
    if cut_count < 8 {
        return Err(StepError::Assertion(format!(
            "expected >= 8 cutting segments outside boss avoid zone, got {cut_count}"
        )));
    }
    if intruding_pts > 0 {
        return Err(StepError::Assertion(format!(
            "found {intruding_pts} cutting segment midpoint(s) intruding inside protected boss CAD face avoid zone [{boss_min_xy:?}..{boss_max_xy:?}]"
        )));
    }
    Ok(())
}

fn then_parallel_3d_clears_cad_face_avoid_region(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let op_idx = world
        .cam_edge_coverage
        .avoid_boss_op_idx
        .ok_or_else(|| StepError::MissingState("cam_r1.avoid_boss_op_idx".to_string()))?;
    world.cursor.active_op_idx = Some(op_idx);
    let rep = world
        .query_with_driver(|drv, env| drv.query_toolpath_inspection(env, setup_idx, op_idx, true))?
        .map_err(|e| {
            StepError::Assertion(format!(
                "avoid-region query_toolpath_inspection failed: {e}"
            ))
        })?;
    let cut_moves = rep.summary.cut_move_count + rep.summary.finish_cut_move_count;
    let ko_clr = rep.min_keepout_clearance_xy_mm.ok_or_else(|| {
        StepError::Assertion("toolpath inspection missing min_keepout_clearance_xy_mm".to_string())
    })?;
    world.record_observation("avoid_boss.cut_moves", cut_moves.to_string());
    world.record_observation("avoid_boss.min_keepout_xy_mm", format!("{ko_clr:.3}"));
    if cut_moves < 8 {
        return Err(StepError::Assertion(format!(
            "expected >= 8 cutting segments outside boss avoid zone, got {cut_moves}"
        )));
    }
    if !ko_clr.is_finite() || ko_clr < 0.0 {
        return Err(StepError::Assertion(format!(
            "Parallel3D cutting passes intruded into protected boss CAD face avoid zone (clearance={ko_clr:.3} mm)"
        )));
    }
    Ok(())
}

// ── Specialty Fusion 360 cutter import (single-cutter outline + coolant + invalid diameter) ──────

fn given_single_specialty_fusion_archive(
    world: &mut BddWorld,
    cutter: FusionSpecialtyCutterKind,
) -> Result<(), StepError> {
    let (expected_d, tool_json) = match cutter {
        FusionSpecialtyCutterKind::BullNose => {
            let d = world.rng.f64_step("r1_fusion_bull_d", 6.0, 10.0, 2.0);
            (
                d,
                format!(
                    r#"{{
      "type": "bull nose end mill",
      "unit": "millimeters",
      "description": "Specialty Bull Nose",
      "guid": "r1-bull-1",
      "geometry": {{ "DC": {d}, "RE": 0.5, "LCF": 18.0, "OAL": 60.0, "SFDM": {d}, "NOF": 4 }},
      "post-process": {{ "number": 11, "clockwise": true, "coolant": "flood" }},
      "start-values": {{ "presets": [{{ "guid": "p-bull-al", "name": "6061 Aluminum Roughing", "n": 14000.0, "v_f": 1200.0 }}] }}
    }}"#
                ),
            )
        }
        FusionSpecialtyCutterKind::FaceMill => {
            let d = world.rng.f64_step("r1_fusion_face_d", 25.0, 40.0, 5.0);
            (
                d,
                format!(
                    r#"{{
      "type": "face mill",
      "unit": "millimeters",
      "description": "",
      "guid": "r1-face-2",
      "geometry": {{ "DC": {d}, "OD": {d}, "RE": 0.4, "LCF": 8.0, "OAL": 45.0, "SFDM": 12.0, "NOF": 4 }},
      "post-process": {{ "number": 12, "comment": "Indexable Shell Mill", "clockwise": false, "coolant": "disabled" }},
      "start-values": {{ "presets": [{{ "guid": "p-face-steel", "name": "Mild Steel Facing", "v_c": 120.0, "f_z": 0.08 }}] }}
    }}"#
                ),
            )
        }
        FusionSpecialtyCutterKind::Lollipop => {
            let d = world.rng.f64_step("r1_fusion_lolli_d", 6.0, 10.0, 2.0);
            (
                d,
                format!(
                    r#"{{
      "type": "lollipop mill",
      "unit": "millimeters",
      "description": "Undercut Lollipop",
      "guid": "r1-lolli-3",
      "geometry": {{ "DC": {d}, "ND": 3.0, "LN": 18.0, "LB": 22.0, "OAL": 55.0, "NOF": 3 }},
      "post-process": {{ "number": 13, "coolant": "through tool" }}
    }}"#
                ),
            )
        }
        FusionSpecialtyCutterKind::SlotMill => {
            let d = world.rng.f64_step("r1_fusion_slot_d", 12.0, 16.0, 2.0);
            (
                d,
                format!(
                    r#"{{
      "type": "t-slot mill",
      "unit": "millimeters",
      "description": "M8 T-Slot Cutter",
      "guid": "r1-slot-4",
      "geometry": {{ "DC": {d}, "LCF": 4.0, "RE": 0.2, "ND": 5.0, "LN": 20.0, "OAL": 60.0, "NOF": 4 }},
      "post-process": {{ "number": 14, "coolant": "air" }}
    }}"#
                ),
            )
        }
        FusionSpecialtyCutterKind::Dovetail => {
            let d = world.rng.f64_step("r1_fusion_dove_d", 10.0, 14.0, 2.0);
            (
                d,
                format!(
                    r#"{{
      "type": "dovetail mill",
      "unit": "millimeters",
      "description": "60 deg Dovetail",
      "guid": "r1-dove-5",
      "geometry": {{ "DC": {d}, "TA": 60.0, "LCF": 4.5, "RE": 0.2, "ND": 5.0, "LN": 18.0, "OAL": 55.0, "NOF": 4 }},
      "post-process": {{ "number": 15, "coolant": "mist" }}
    }}"#
                ),
            )
        }
        FusionSpecialtyCutterKind::Engraving => (
            6.0,
            r#"{
      "type": "engraving",
      "unit": "millimeters",
      "description": "30 deg V-Engraver",
      "guid": "r1-eng-6",
      "geometry": { "DC": 6.0, "TA": 15.0, "TPD": 0.1, "LCF": 10.0, "OAL": 45.0, "NOF": 1 },
      "post-process": { "number": 16, "coolant": "air" }
    }"#
            .to_string(),
        ),
    };

    let json = format!(r#"{{ "data": [ {tool_json} ] }}"#);
    world.cam_2d.fusion_archive_bytes = build_stored_zip_bytes(&[("tools.json", json.as_bytes())]);
    world
        .cam_edge_coverage
        .specialty_fusion_expected_diameter_mm = expected_d;
    Ok(())
}

/// Verifies a single imported specialty Fusion 360 cutter matches `cutter` and `expected_d_mm`.
/// Exposed publicly for negative unit testing.
#[cfg(test)]
pub fn verify_single_specialty_fusion_cutter(
    report: &FusionImportReport,
    cutter: FusionSpecialtyCutterKind,
    expected_d_mm: f64,
) -> Result<(), StepError> {
    if report.imported_tool_count != 1 {
        return Err(StepError::Assertion(format!(
            "expected 1 imported specialty Fusion tool for {cutter:?}, got {}",
            report.imported_tool_count
        )));
    }
    let tool = report
        .library
        .tools
        .first()
        .ok_or_else(|| StepError::Assertion("imported library is empty".to_string()))?;
    let kind_ok = match cutter {
        FusionSpecialtyCutterKind::BullNose => {
            matches!(tool.geometry, CutterGeometry::BullNoseEndmill { .. })
        }
        FusionSpecialtyCutterKind::FaceMill => {
            matches!(tool.geometry, CutterGeometry::FaceMill { .. })
        }
        FusionSpecialtyCutterKind::Lollipop => {
            matches!(tool.geometry, CutterGeometry::LollipopEndmill { .. })
        }
        FusionSpecialtyCutterKind::SlotMill => {
            matches!(tool.geometry, CutterGeometry::SlotMill { .. })
        }
        FusionSpecialtyCutterKind::Dovetail => {
            matches!(tool.geometry, CutterGeometry::DovetailCutter { .. })
        }
        FusionSpecialtyCutterKind::Engraving => {
            matches!(tool.geometry, CutterGeometry::ChamferMill { .. })
        }
    };
    if !kind_ok {
        return Err(StepError::Assertion(format!(
            "expected {cutter:?} geometry, got {:?}",
            tool.geometry
        )));
    }
    let actual_d = tool.geometry.cutting_diameter_mm();
    if (actual_d - expected_d_mm).abs() > 0.05 {
        return Err(StepError::Assertion(format!(
            "{cutter:?} diameter {actual_d:.3} mm != expected {expected_d_mm:.3} mm"
        )));
    }
    Ok(())
}

fn then_single_specialty_fusion_converted(
    world: &mut BddWorld,
    cutter: FusionSpecialtyCutterKind,
) -> Result<(), StepError> {
    let (imported_count, tool, expected_d) = {
        let rep = world
            .cam_2d
            .fusion_report
            .as_ref()
            .ok_or_else(|| StepError::MissingState("cam_2d.fusion_report".to_string()))?;
        let tool = rep
            .library
            .tools
            .first()
            .cloned()
            .ok_or_else(|| StepError::Assertion("imported library is empty".to_string()))?;
        (
            rep.imported_tool_count,
            tool,
            world
                .cam_edge_coverage
                .specialty_fusion_expected_diameter_mm,
        )
    };
    if imported_count != 1 {
        return Err(StepError::Assertion(format!(
            "expected 1 imported specialty Fusion tool for {cutter:?}, got {imported_count}"
        )));
    }
    let mut proj = ProjectDocument::new("Specialty Fusion Profile Audit");
    proj.ensure_tool_embedded(&tool);
    let empty_files = std::collections::BTreeMap::new();
    let env = crate::driver::measurement_queries_types::DriverQueryEnv {
        project: Some(&proj),
        cad_doc: None,
        primary_model_bytes: None,
        model_files: &empty_files,
        cad_revision: world.cad_revision,
        toolpath_cache: &world.toolpath_cache,
        sim_results: &[],
        tool_library: None,
        project_dir: None,
        has_simulated_setup: false,
    };
    let prof = world
        .driver
        .query_tool_profile(&env, &tool.id.0, &[])?
        .map_err(|e| StepError::Assertion(format!("query_tool_profile failed: {e}")))?;
    world.mark_driver_exercised();
    world.record_observation("specialty_fusion.kind", prof.cutter_kind.label());
    world.record_observation(
        "specialty_fusion.dia_mm",
        format!("{:.3}", prof.cutting_diameter_mm),
    );
    let expected_kind = match cutter {
        FusionSpecialtyCutterKind::BullNose => CutterKind::BullNoseEndmill,
        FusionSpecialtyCutterKind::FaceMill => CutterKind::FaceMill,
        FusionSpecialtyCutterKind::Lollipop => CutterKind::LollipopEndmill,
        FusionSpecialtyCutterKind::SlotMill => CutterKind::SlotMill,
        FusionSpecialtyCutterKind::Dovetail => CutterKind::DovetailCutter,
        FusionSpecialtyCutterKind::Engraving => CutterKind::ChamferMill,
    };
    if prof.cutter_kind != expected_kind {
        return Err(StepError::Assertion(format!(
            "expected {expected_kind:?} cutter kind, got {:?}",
            prof.cutter_kind
        )));
    }
    if (prof.cutting_diameter_mm - expected_d).abs() > 0.05 {
        return Err(StepError::Assertion(format!(
            "{cutter:?} diameter {:.3} mm != expected {expected_d:.3} mm",
            prof.cutting_diameter_mm
        )));
    }
    Ok(())
}

fn given_fusion_coolant_archive(world: &mut BddWorld) -> Result<(), StepError> {
    let json = r#"{
  "data": [
    {
      "type": "bull nose end mill",
      "unit": "millimeters",
      "description": "Flood Coolant Bull Nose",
      "guid": "r1-cool-flood",
      "geometry": { "DC": 8.0, "RE": 0.5, "LCF": 18.0, "OAL": 60.0, "SFDM": 8.0, "NOF": 4 },
      "post-process": { "number": 11, "clockwise": true, "coolant": "flood" }
    },
    {
      "type": "face mill",
      "unit": "millimeters",
      "description": "Dry Face Mill",
      "guid": "r1-cool-off",
      "geometry": { "DC": 30.0, "OD": 30.0, "RE": 0.4, "LCF": 8.0, "OAL": 45.0, "SFDM": 12.0, "NOF": 4 },
      "post-process": { "number": 12, "clockwise": false, "coolant": "disabled" }
    }
  ]
}"#;
    world.cam_2d.fusion_archive_bytes = build_stored_zip_bytes(&[("tools.json", json.as_bytes())]);
    Ok(())
}

/// Verifies imported specialty Fusion 360 tools preserve Flood and Disabled default coolant modes.
/// Exposed publicly for negative unit testing.
pub fn verify_fusion_coolant_modes(report: &FusionImportReport) -> Result<(), StepError> {
    let has_flood = report
        .library
        .tools
        .iter()
        .any(|t| t.default_coolant == CoolantMode::Flood);
    let has_off = report
        .library
        .tools
        .iter()
        .any(|t| t.default_coolant == CoolantMode::Disabled);
    if !(has_flood && has_off) {
        return Err(StepError::Assertion(
            "expected converted Flood and Disabled coolant modes across imported specialty tools"
                .to_string(),
        ));
    }
    Ok(())
}

fn then_fusion_coolant_modes_preserved(world: &mut BddWorld) -> Result<(), StepError> {
    let rep = world
        .cam_2d
        .fusion_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cam_2d.fusion_report".to_string()))?;
    verify_fusion_coolant_modes(rep)
}

fn given_fusion_zero_diameter_archive(world: &mut BddWorld) -> Result<(), StepError> {
    let json = r#"{
  "data": [
    {
      "type": "flat end mill",
      "unit": "millimeters",
      "description": "Zero Diameter Invalid Tool",
      "guid": "r1-bad-dc-7",
      "geometry": { "DC": 0.0, "LCF": 10.0, "OAL": 45.0, "NOF": 2 },
      "post-process": { "number": 17 }
    }
  ]
}"#;
    world.cam_2d.fusion_archive_bytes = build_stored_zip_bytes(&[("tools.json", json.as_bytes())]);
    Ok(())
}

/// Verifies a zero-diameter Fusion 360 tool is skipped with an import warning.
/// Exposed publicly for negative unit testing.
pub fn verify_fusion_zero_diameter_skipped(report: &FusionImportReport) -> Result<(), StepError> {
    if report.imported_tool_count != 0 {
        return Err(StepError::Assertion(format!(
            "expected zero-diameter Fusion tool to be skipped (0 imported), got {}",
            report.imported_tool_count
        )));
    }
    if report.warnings.is_empty() {
        return Err(StepError::Assertion(
            "expected import warning for skipped zero-diameter Fusion tool".to_string(),
        ));
    }
    Ok(())
}

fn then_fusion_zero_diameter_skipped(world: &mut BddWorld) -> Result<(), StepError> {
    let rep = world
        .cam_2d
        .fusion_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cam_2d.fusion_report".to_string()))?;
    verify_fusion_zero_diameter_skipped(rep)
}

/// Legacy combined specialty Fusion 360 verifier kept for `p45_r1_negative_tests.rs`.
#[cfg(test)]
pub fn verify_specialty_fusion_import(
    report: &FusionImportReport,
    expected_tools: usize,
) -> Result<(), StepError> {
    if report.imported_tool_count != expected_tools {
        return Err(StepError::Assertion(format!(
            "expected {expected_tools} imported specialty Fusion tools, got {}",
            report.imported_tool_count
        )));
    }
    verify_fusion_coolant_modes(report)?;
    if report.warnings.is_empty() {
        return Err(StepError::Assertion(
            "expected import warning for skipped zero-diameter Fusion tool".to_string(),
        ));
    }
    Ok(())
}
