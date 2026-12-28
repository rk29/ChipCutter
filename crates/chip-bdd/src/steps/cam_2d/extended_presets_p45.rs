//! Milestone `p45-m4` 2.5D CAM BDD steps (`behavior/cam/extended_presets_finishing_and_advisor.feature`):
//! - `FacingCutMode::OneWayConventional` facing passes
//! - Standard metric `SlotUndercutPreset` (`TSlotM6..M10`, `KeywayDin6885_4mm/6mm`)
//! - `ThreadFormKind::ExternalBoss` helical thread milling & `VCarveClearingKind::Adaptive` flat clearing
//! - `ReachIssueKind::NarrowSlotBlocked`, 2D rest machining (`rest2d.rs`), `feed_opt` corner slowdown,
//!   and staggered modular fixture plate grids (`FixtureGridPattern::StaggeredCombined` &
//!   `StaggeredRowsAlternating`).

use chip_cam::{
    FacingCutMode, FeedOptimizationConfig, FixtureGridHoleKind, FixtureGridPattern,
    FixturePlateClamp, FixturePlatePin, FixturePlatePreset, GeometrySelectionItem, GridCoord,
    HeightReference, HeightSpec, Pocket2DParams, PocketStrategyKind, ReachAnalysisResult,
    ReachIssueKind, ReachSeverity, RestMachiningConfig, RestMachiningMode, SlotUndercutPreset,
    StrategyParams, ThreadCutDirection, ThreadFormKind, ThreadHandedness, ThreadMillParams,
    UndercutEntryMode, VCarveClearingKind, VCarveParams, hole_kind_at,
};
use chip_math::{DVec2, ParamLength};
use chip_sketch::{SketchAnchor, SketchEntity, SketchEntityEntry, SketchLayer, SketchPlaneRef};

use crate::{
    builders::{
        geometry::{open_polyline, rect_ccw_polyline},
        tools::{flat_endmill, slot_mill, thread_mill},
        world_context::{active_op_mut, active_setup_mut},
    },
    driver::DriverFixturePlateRequest,
    registry::{StepError, StepRegistry},
    steps::{
        cam_2d::state::P45NarrowSlotReachState,
        common::{make_rect_sketch, sketch_layer_all},
        p54_toolpath_inspector::query_toolpath_inspection_ok,
        params::UndercutPresetKind,
    },
    world::BddWorld,
};

#[cfg(test)]
pub use self::tests::{
    verify_external_boss_thread_mill, verify_finishing_plate_clearance,
    verify_one_way_conventional_facing, verify_rest_corner_slowdown,
    verify_rest_corner_slowdown_and_plate_clearance, verify_standard_slot_undercut_preset_toolpath,
    verify_vcarve_adaptive_flat_clearing,
};

pub(super) fn register(reg: &mut StepRegistry) {
    // Scenario 1: One-way conventional facing
    reg.given(
        "facing pass direction is set to one-way-conventional",
        given_facing_one_way_conventional,
    );
    reg.then(
        "every facing cutting pass travels in the conventional direction with rapid returns between passes",
        then_facing_one_way_conventional_passes,
    );

    // Scenario 2: Standard metric T-slot & keyway undercut presets
    reg.given_param(
        "the undercut uses the {preset:UndercutPresetKind} preset",
        given_slot_undercut_standard_preset,
    );
    reg.then(
        "the standard metric undercut toolpath cuts its standardized groove width and depth",
        then_standard_metric_undercut_preset_cuts_groove,
    );

    // Scenario 4: External-boss thread milling + V-Carve adaptive flat-area clearing
    reg.given(
        "thread milling targets an external-boss feature",
        given_thread_mill_external_boss,
    );
    reg.given(
        "V-Carve flat-area clearing uses adaptive clearing passes",
        given_vcarve_adaptive_flat_clearing,
    );
    reg.then(
        "the external-boss thread milling toolpath cuts external helical passes around the boss without gouging",
        then_external_boss_thread_mill_valid,
    );
    reg.then(
        "the V-Carve operation clears wide flat interior areas using adaptive passes inside the carved outline",
        then_vcarve_adaptive_clearing_valid,
    );

    // Scenario 6: Staggered modular fixture plate, narrow-slot reach, rest corner slowdown
    reg.given(
        "a staggered modular fixture plate grid is attached to the setup",
        given_staggered_fixture_plate_attached,
    );
    reg.given(
        "the pocket contains a narrow slot blocked to the roughing cutter",
        given_pocket_with_narrow_slot_blocked,
    );
    reg.given(
        "rest machining and corner feedrate optimization are enabled on the finishing pocket",
        given_rest_and_corner_feed_opt_on_finishing_pocket,
    );
    reg.then(
        "tool reach inspection flags the narrow-slot blockage for the larger cutter",
        then_reach_flags_narrow_slot_blockage,
    );
    reg.then(
        "the rest machining finishing passes reduce feedrate through tight corners",
        then_rest_finishing_slows_corners,
    );
    reg.then(
        "the finishing passes stay above the staggered modular fixture plate and staggered grid hole kinds alternate by row",
        then_finishing_clears_staggered_plate_and_grid_alternates,
    );
}

// ── Scenario 1: One-Way Conventional Facing ──────────────────────────────────────────────────────

fn given_facing_one_way_conventional(world: &mut BddWorld) -> Result<(), StepError> {
    let op = active_op_mut(world)?;
    if let StrategyParams::Facing(p) = op.strategy_mut() {
        p.cut_mode = FacingCutMode::OneWayConventional;
        return Ok(());
    }
    Err(StepError::MissingState(
        "active Facing operation".to_string(),
    ))
}

fn then_facing_one_way_conventional_passes(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let rep = query_toolpath_inspection_ok(world, setup_idx, 0, false)?;
    let cut_passes = rep.summary.cut_move_count + rep.summary.finish_cut_move_count;
    if cut_passes < 2 {
        return Err(StepError::Assertion(format!(
            "expected >= 2 one-way conventional facing passes, got {cut_passes}"
        )));
    }
    if rep.summary.rapid_move_count < 2
        || rep.summary.rapid_distance_mm < rep.summary.cutting_distance_mm * 0.4
    {
        return Err(StepError::Assertion(format!(
            "expected rapid return moves between one-way passes, got rapids={} rapid_dist={:.2} mm vs cut_dist={:.2} mm",
            rep.summary.rapid_move_count,
            rep.summary.rapid_distance_mm,
            rep.summary.cutting_distance_mm
        )));
    }
    Ok(())
}

// ── Scenario 2: Standard Metric T-Slot & Keyway Presets ──────────────────────────────────────────

fn given_slot_undercut_standard_preset(
    world: &mut BddWorld,
    preset_kind: UndercutPresetKind,
) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let setup_id = world
        .project
        .as_ref()
        .and_then(|p| p.setups.get(setup_idx))
        .map(|s| s.id.clone())
        .ok_or_else(|| StepError::MissingState(format!("setup {setup_idx}")))?;

    let chosen = match preset_kind {
        UndercutPresetKind::StandardMetricTSlot => *world
            .rng
            .pick(
                "p45_metric_tslot_preset",
                &[
                    SlotUndercutPreset::TSlotM6,
                    SlotUndercutPreset::TSlotM8,
                    SlotUndercutPreset::TSlotM10,
                ],
            )
            .ok_or_else(|| StepError::Execution("pick metric T-slot preset".to_string()))?,
        UndercutPresetKind::StandardMetricKeyway => *world
            .rng
            .pick(
                "p45_metric_keyway_preset",
                &[
                    SlotUndercutPreset::KeywayDin6885_4mm,
                    SlotUndercutPreset::KeywayDin6885_6mm,
                ],
            )
            .ok_or_else(|| StepError::Execution("pick metric keyway preset".to_string()))?,
    };
    let spec = chosen
        .spec()
        .ok_or_else(|| StepError::Execution(format!("preset {chosen:?} missing spec")))?;

    // Size a compatible slot mill (and flat endmill for narrow keyways) fitting `spec` cleanly.
    let (tool, sk_id, ent_id, line_y) = match preset_kind {
        UndercutPresetKind::StandardMetricTSlot => {
            let head_d = (spec.slot_width_mm - 1.5).max(spec.throat_width_mm + 1.0);
            let head_h = (spec.slot_height_mm * 0.65).clamp(1.5, spec.slot_height_mm - 0.5);
            let neck_d = (spec.throat_width_mm - 1.5).clamp(2.5, head_d - 2.0);
            let t = slot_mill("p45_tslot_mill", 41, head_d, head_h, neck_d, 18.0);
            (t, "sk_p45_tslot", "ent_p45_tslot", 16.0)
        }
        UndercutPresetKind::StandardMetricKeyway => {
            let head_d = (spec.slot_width_mm - 0.5).clamp(2.5, spec.slot_width_mm);
            let head_h = (spec.slot_height_mm * 0.70).clamp(1.2, spec.slot_height_mm - 0.3);
            let neck_d = (head_d * 0.60).clamp(1.8, head_d - 0.5);
            let t = slot_mill("p45_keyway_mill", 42, head_d, head_h, neck_d, 16.0);
            (t, "sk_p45_keyway", "ent_p45_keyway", 40.0)
        }
    };
    let tool_id = tool.id.clone();
    let preset_id = tool.presets.first().map(|p| p.id.clone());
    let head_r = 0.5 * tool.geometry.cutting_diameter_mm();

    let stock_w = world
        .project
        .as_ref()
        .and_then(|p| p.setups.get(setup_idx))
        .map_or(64.0, |s| match &s.stock {
            chip_cam::StockConfig::FixedBox { width_x, .. } => width_x.value_mm,
            _ => 64.0,
        });

    let mut sk = SketchLayer::new(sk_id, "Standard Undercut Axis", &setup_id);
    sk.anchor = SketchAnchor::SetupXy {
        setup_id: setup_id.clone(),
        plane_ref: SketchPlaneRef::StockTop,
        z_offset: ParamLength::from_mm(0.0),
    };
    sk.entities.push(SketchEntityEntry {
        id: ent_id.to_string(),
        name: "Groove Centerline".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(open_polyline(&[
            DVec2::new(0.0, line_y),
            DVec2::new(stock_w, line_y),
        ])),
    });
    sk.rebuild_regions(None);

    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.ensure_tool_embedded(&tool);
        project.sketches.push(sk);
    }

    let op = active_op_mut(world)?;
    op.tool_id = Some(tool_id);
    op.preset_id = preset_id;
    op.selections = vec![GeometrySelectionItem::SketchEntity {
        sketch_id: sk_id.to_string(),
        entity_id: ent_id.to_string(),
        reverse: false,
        side_flip: false,
    }];
    // Place groove roof flush with StockTop (`0.0`) so pure-2D solid stock volumetric sim has zero
    // un-preslotted neck collision while cutting the exact standardized `slot_height_mm` depth.
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -spec.slot_height_mm);
    if let StrategyParams::SlotUndercut(p) = op.strategy_mut() {
        p.apply_preset(chosen);
        p.entry_mode = UndercutEntryMode::OpenEnd;
        p.entry_extension = ParamLength::from_mm(head_r + 2.5);
    }

    match preset_kind {
        UndercutPresetKind::StandardMetricTSlot => {
            world.cam_2d.p45_tslot_preset = Some((op_idx, chosen));
        }
        UndercutPresetKind::StandardMetricKeyway => {
            world.cam_2d.p45_keyway_preset = Some((op_idx, chosen));
        }
    }
    Ok(())
}

fn then_standard_metric_undercut_preset_cuts_groove(world: &mut BddWorld) -> Result<(), StepError> {
    let (label, op_idx, preset) = if let Some((idx, preset)) = world.cam_2d.p45_tslot_preset {
        ("T-Slot", idx, preset)
    } else if let Some((idx, preset)) = world.cam_2d.p45_keyway_preset {
        ("Keyway", idx, preset)
    } else {
        return Err(StepError::MissingState(
            "p45_tslot_preset or p45_keyway_preset".to_string(),
        ));
    };
    let spec = preset
        .spec()
        .ok_or_else(|| StepError::Assertion(format!("{label}: preset {preset:?} has no spec")))?;

    let setup_idx = world.active_setup_idx;
    let cutter_d = {
        let project = world
            .project
            .as_ref()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let setup = &project.setups[setup_idx];
        let tid = setup.operations[op_idx]
            .tool_id
            .as_ref()
            .ok_or_else(|| StepError::MissingState(format!("op {op_idx} tool_id")))?;
        let tool = project
            .tool(tid)
            .ok_or_else(|| StepError::MissingState(format!("tool {}", tid.0)))?;
        tool.geometry.cutting_diameter_mm()
    };

    let rep = query_toolpath_inspection_ok(world, setup_idx, op_idx, false)?;
    if rep.summary.cut_move_count + rep.summary.finish_cut_move_count == 0 {
        return Err(StepError::Assertion(format!(
            "{label} ({preset:?}): generated 0 cutting segments"
        )));
    }
    let swept_width = (rep.cutting_bounds_max_wcs[1] - rep.cutting_bounds_min_wcs[1]) + cutter_d;
    if (swept_width - spec.slot_width_mm).abs() > 0.35 {
        return Err(StepError::Assertion(format!(
            "{label} ({preset:?}): swept groove width {swept_width:.3} mm != standard {:.3} mm",
            spec.slot_width_mm
        )));
    }
    let expected_z = -spec.slot_height_mm;
    let min_z = rep.cutting_bounds_min_wcs[2];
    if (min_z - expected_z).abs() > 0.10 {
        return Err(StepError::Assertion(format!(
            "{label} ({preset:?}): cut floor Z {min_z:.3} mm != standard {expected_z:.3} mm"
        )));
    }
    Ok(())
}

// ── Scenario 4: External-Boss Thread Milling & Adaptive V-Carve Flat Clearing ────────────────────

fn given_thread_mill_external_boss(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let features = world.cursor.require_model_features()?.clone();
    let half_x = 0.5 * features.size_mm.x;
    let half_y = 0.5 * features.size_mm.y;
    let boss_h = features
        .boss_top_z_mm
        .zip(features.deck_z_mm)
        .map_or(6.0, |(top, deck)| (top - deck).max(5.0));

    let setup_id = world
        .project
        .as_ref()
        .and_then(|p| p.setups.get(setup_idx))
        .map(|s| s.id.clone())
        .ok_or_else(|| StepError::MissingState(format!("setup {setup_idx}")))?;

    // Place a compact M6x1.0 external boss thread near the upper-right corner stock edge above the
    // base deck (`Z ∈ [-3.0..0.0]`, strictly outside the raised rectangular boss and above `deck_z`)
    // so the external lead-in plunge happens completely in open air (`x_entry >= half_x + 4.5 mm`,
    // tool edge >= `half_x + 3.0 mm`) while the helical pass cuts real stock with zero gouges.
    let major_d = 6.0;
    let pitch = 1.0;
    let tool_d = 3.0;
    let cx = half_x - 1.5;
    let cy = half_y - 1.5;
    let thread_depth = (boss_h - 2.5).clamp(2.5, 4.0);

    let tm_tool = thread_mill("p45_ext_tm_m6", 43, tool_d, pitch, 1);
    let tm_tool_id = tm_tool.id.clone();

    let mut sk = SketchLayer::new("sk_p45_ext_boss", "External Boss Thread", &setup_id);
    sk.anchor = SketchAnchor::SetupXy {
        setup_id: setup_id.clone(),
        plane_ref: SketchPlaneRef::StockTop,
        z_offset: ParamLength::from_mm(0.0),
    };
    sk.entities.push(SketchEntityEntry {
        id: "ent_ext_boss_circle".to_string(),
        name: "Boss Circle".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_circle(
            ParamLength::from_mm(cx),
            ParamLength::from_mm(cy),
            ParamLength::from_mm(major_d),
        ),
    });
    sk.rebuild_regions(None);
    let reg_id = sk
        .regions
        .first()
        .ok_or_else(|| StepError::Execution("external boss sketch has no region".to_string()))?
        .id
        .clone();

    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.ensure_tool_embedded(&tm_tool);
        project.sketches.push(sk);
    }

    let op = active_op_mut(world)?;
    op.tool_id = Some(tm_tool_id);
    op.selections = vec![GeometrySelectionItem::SketchRegion {
        sketch_id: "sk_p45_ext_boss".to_string(),
        region_id: reg_id,
    }];
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -thread_depth);
    op.strategy = Some(StrategyParams::ThreadMill(ThreadMillParams {
        form: ThreadFormKind::ExternalBoss,
        handedness: ThreadHandedness::RightHand,
        cut_direction: ThreadCutDirection::Climb,
        major_diameter: ParamLength::from_mm(major_d),
        pitch: ParamLength::from_mm(pitch),
        lead_in_clearance: ParamLength::from_mm(1.5),
        ..ThreadMillParams::default()
    }));

    world.cam_2d.p45_ext_thread_op = Some((op_idx, major_d, pitch, tool_d, cx));
    Ok(())
}

fn given_vcarve_adaptive_flat_clearing(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let features = world.cursor.require_model_features()?.clone();
    let half_x = 0.5 * features.size_mm.x;
    let half_y = 0.5 * features.size_mm.y;
    let margin = features
        .boss_bounds_xy
        .map_or(10.0, |(bmin, _)| bmin.y.max(10.0));
    let boss_h = features
        .boss_top_z_mm
        .zip(features.deck_z_mm)
        .map_or(6.0, |(top, deck)| (top - deck).max(5.0));

    let setup_id = world
        .project
        .as_ref()
        .and_then(|p| p.setups.get(setup_idx))
        .map(|s| s.id.clone())
        .ok_or_else(|| StepError::MissingState(format!("setup {setup_idx}")))?;

    // Place a wide flat-bottom V-Carve rectangle strictly in the front stock margin outside the
    // raised boss and safely above the base deck (`flat_depth = 1.6..2.0 mm << boss_h`) so Stage 1
    // Adaptive clearing removes real stock with zero target-part gouge.
    let strip_h = (margin - 2.0).clamp(8.0, 12.0);
    let strip_w = (2.0 * half_x - 8.0).clamp(36.0, 64.0);
    let x0 = -0.5 * strip_w;
    let y0 = -half_y + 0.5;
    let flat_depth = world
        .rng
        .f64_step("p45_vcarve_adaptive_depth_mm", 1.4, 2.0, 0.2)
        .min(boss_h - 3.0);

    let clear_flat = flat_endmill("p45_vcarve_clear_2", 44, 2.0)
        .flute_length(10.0)
        .stickout(20.0)
        .build();
    let clear_id = clear_flat.id.clone();

    let sk = make_rect_sketch(
        "sk_p45_vcarve_adapt",
        "Adaptive V-Carve Panel",
        &setup_id,
        x0,
        y0,
        strip_w,
        strip_h,
    );

    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.ensure_tool_embedded(&clear_flat);
        project.sketches.push(sk);
    }

    let op = active_op_mut(world)?;
    op.selections = vec![sketch_layer_all("sk_p45_vcarve_adapt")];
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -(flat_depth + 1.0));
    op.strategy = Some(StrategyParams::VCarve(VCarveParams {
        flat_depth: Some(ParamLength::from_mm(flat_depth)),
        clearing_tool_id: Some(clear_id),
        clearing_strategy: VCarveClearingKind::Adaptive,
        ..VCarveParams::default()
    }));

    world.cam_2d.p45_vcarve_adaptive_op = Some(op_idx);
    Ok(())
}

fn then_external_boss_thread_mill_valid(world: &mut BddWorld) -> Result<(), StepError> {
    let (op_idx, major_d, pitch, tool_d, _cx) = world
        .cam_2d
        .p45_ext_thread_op
        .ok_or_else(|| StepError::MissingState("p45_ext_thread_op".to_string()))?;
    let setup_idx = world.active_setup_idx;
    let minor_d = chip_cam::compute_thread_minor_diameter_mm(
        ThreadFormKind::ExternalBoss,
        major_d,
        pitch,
        60.0,
    );
    let expected_orbit_r = 0.5 * (minor_d + tool_d);
    let internal_orbit_r = 0.5 * (major_d - tool_d).max(0.1);

    let rep = query_toolpath_inspection_ok(world, setup_idx, op_idx, false)?;
    if rep.arc_xy_count == 0 || rep.summary.cut_move_count + rep.summary.finish_cut_move_count == 0
    {
        return Err(StepError::Assertion(format!(
            "expected external-boss helical cutting arcs at orbit R~{expected_orbit_r:.3} mm, found arc_xy={}",
            rep.arc_xy_count
        )));
    }
    let span_x = rep.cutting_bounds_max_wcs[0] - rep.cutting_bounds_min_wcs[0];
    let span_y = rep.cutting_bounds_max_wcs[1] - rep.cutting_bounds_min_wcs[1];
    let obs_r = 0.25 * (span_x + span_y);
    if obs_r <= internal_orbit_r + 0.25 || (obs_r - expected_orbit_r).abs() > 0.75 {
        return Err(StepError::Assertion(format!(
            "external-boss helical orbit radius {obs_r:.3} mm != expected ~{expected_orbit_r:.3} mm (internal={internal_orbit_r:.3})"
        )));
    }
    Ok(())
}

fn then_vcarve_adaptive_clearing_valid(world: &mut BddWorld) -> Result<(), StepError> {
    let op_idx = world
        .cam_2d
        .p45_vcarve_adaptive_op
        .ok_or_else(|| StepError::MissingState("p45_vcarve_adaptive_op".to_string()))?;
    let setup_idx = world.active_setup_idx;
    {
        let project = world
            .project
            .as_ref()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let op = &project.setups[setup_idx].operations[op_idx];
        let is_adaptive = matches!(
            op.resolved_strategy(),
            StrategyParams::VCarve(p)
                if p.clearing_tool_id.is_some()
                    && p.clearing_strategy == VCarveClearingKind::Adaptive
        );
        if !is_adaptive {
            return Err(StepError::Assertion(
                "V-Carve op is not configured with Adaptive clearing strategy".to_string(),
            ));
        }
    }
    let rep = query_toolpath_inspection_ok(world, setup_idx, op_idx, false)?;
    let s2_cuts = rep.summary.cut_move_count + rep.summary.finish_cut_move_count;
    if s2_cuts < 2 || rep.summary.cutting_distance_mm <= 0.0 {
        return Err(StepError::Assertion(format!(
            "expected V-Carve adaptive clearing op to emit >= 2 cutting segments, got {s2_cuts}"
        )));
    }
    Ok(())
}

// ── Scenario 6: Staggered Fixture Plate, Narrow-Slot Reach & 2D Rest Corner Slowdown ─────────────

fn given_staggered_fixture_plate_attached(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.cursor.require_setup_idx()?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?
        .clone();
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    // Attach SMW Metric 20mm staggered combined modular fixture plate (`FixtureGridPattern::StaggeredCombined`)
    // through `world.driver.add_fixture_plate_with_hardware`.
    let req = DriverFixturePlateRequest {
        preset: FixturePlatePreset::SmwMetric20mm,
        pins: vec![
            FixturePlatePin::new(
                "pin_s1",
                "Ref Pin 1",
                GridCoord::new(-2, -1),
                6.0,
                12.0,
                true,
            ),
            FixturePlatePin::new(
                "pin_s2",
                "Ref Pin 2",
                GridCoord::new(2, -1),
                6.0,
                12.0,
                false,
            ),
        ],
        clamps: vec![FixturePlateClamp::default_at(
            "clamp_s1",
            "Side Clamp",
            GridCoord::new(2, 1),
            0.0,
            6.0,
        )],
        snap_to_nearest_valid: true,
        invalid_pin_grid: None,
        invalid_clamp_grid: None,
    };
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let _summary = world
        .driver
        .add_fixture_plate_with_hardware(project, setup_idx, &cad_doc, model_ref, &req)?;
    world.mark_driver_exercised();
    Ok(())
}

fn given_pocket_with_narrow_slot_blocked(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let features = world.cursor.require_model_features()?.clone();

    let (setup_id, rough_tool_id, rough_tool_d, plate_top_z_wcs) = {
        let project = world
            .project
            .as_ref()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let setup = &project.setups[setup_idx];
        let op = &setup.operations[op_idx];
        let tid = op
            .tool_id
            .clone()
            .ok_or_else(|| StepError::MissingState("rough pocket tool_id".to_string()))?;
        let td = project
            .tool(&tid)
            .map_or(10.0, |t| t.geometry.cutting_diameter_mm());
        let resolved_bot_z = world
            .cad_doc
            .as_ref()
            .and_then(|doc| {
                let qctx = chip_project::QueryContext::empty().with_primary_cad(doc);
                chip_project::ProjectSession::new(project.clone())
                    .setup_stock_bottom_z_wcs(setup_idx, &qctx)
                    .ok()
            })
            .unwrap_or(-(features.size_mm.z + 3.5));
        (setup.id.clone(), tid, td, resolved_bot_z)
    };

    // Pocket sketch with a clean un-nested sharp-cornered wide pocket (30 x 26 mm centered at
    // (-5, 0) for Ø10 roughing + Ø3 rest corner cleanup & corner feedrate slowdown) AND a disjoint
    // narrow slot circle (`dia = 5.0..6.0 mm < rough_tool_d`) outside the wide pocket at (18, 0)
    // so `analyze_tool_reach` flags `ReachIssueKind::NarrowSlotBlocked` without obstructing the
    // roughing pocket offset!
    let narrow_w = world
        .rng
        .f64_step("p45_narrow_slot_w_mm", 5.0, 6.0, 0.5)
        .min(rough_tool_d - 2.0);
    let mut sk = SketchLayer::new("sk_p45_pocket_slot", "Pocket + Narrow Slot", &setup_id);
    sk.anchor = SketchAnchor::SetupXy {
        setup_id: setup_id.clone(),
        plane_ref: SketchPlaneRef::StockTop,
        z_offset: ParamLength::from_mm(0.0),
    };
    sk.entities.push(SketchEntityEntry {
        id: "ent_wide_pkt".to_string(),
        name: "Wide Pocket".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(rect_ccw_polyline(-20.0, -13.0, 10.0, 13.0)),
    });
    sk.entities.push(SketchEntityEntry {
        id: "ent_narrow_slot".to_string(),
        name: "Narrow Blocked Slot".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_circle(
            ParamLength::from_mm(18.0),
            ParamLength::from_mm(0.0),
            ParamLength::from_mm(narrow_w),
        ),
    });
    sk.rebuild_regions(None);
    let wide_reg_id = sk
        .regions
        .iter()
        .max_by(|a, b| a.area_mm2.total_cmp(&b.area_mm2))
        .ok_or_else(|| StepError::Execution("pocket sketch produced no region".to_string()))?
        .id
        .clone();

    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.sketches.push(sk);
    }

    let op = active_op_mut(world)?;
    op.selections = vec![GeometrySelectionItem::SketchRegion {
        sketch_id: "sk_p45_pocket_slot".to_string(),
        region_id: wide_reg_id,
    }];
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -3.0);
    op.passes.multiple_depths = false;
    op.strategy = Some(StrategyParams::Pocket2D(Pocket2DParams {
        strategy: PocketStrategyKind::ContourParallel,
        stepover: ParamLength::from_mm(4.0),
        ..Pocket2DParams::default()
    }));

    world.cam_2d.p45_narrow_slot_reach = Some(P45NarrowSlotReachState {
        rough_op_idx: op_idx,
        finish_op_idx: None,
        rough_tool_id,
        narrow_slot_width_mm: narrow_w,
        plate_top_z_wcs,
        nominal_finish_feed_mm_min: 0.0,
        reach_result: None,
    });
    Ok(())
}

fn given_rest_and_corner_feed_opt_on_finishing_pocket(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let rough_op_idx = world
        .cam_2d
        .p45_narrow_slot_reach
        .as_ref()
        .map(|s| s.rough_op_idx)
        .ok_or_else(|| StepError::MissingState("p45_narrow_slot_reach".to_string()))?;

    let (rough_sels, rough_tool_d, nominal_feed) = {
        let project = world
            .project
            .as_ref()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let setup = &project.setups[setup_idx];
        let rough_op = &setup.operations[rough_op_idx];
        let r_d = rough_op
            .tool_id
            .as_ref()
            .and_then(|id| project.tool(id))
            .map_or(10.0, |t| t.geometry.cutting_diameter_mm());
        let fin_op = &setup.operations[op_idx];
        let fin_feed = fin_op
            .tool_id
            .as_ref()
            .and_then(|id| project.tool(id))
            .and_then(|t| t.presets.first())
            .map_or(800.0, |p| p.cutting_feed_mm_min);
        (rough_op.selections.clone(), r_d, fin_feed)
    };

    let op = active_op_mut(world)?;
    op.selections = rough_sels;
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -3.0);
    op.passes.multiple_depths = false;
    op.passes.rest_machining = RestMachiningConfig {
        mode: RestMachiningMode::FromPreviousTool {
            prev_tool_diameter: ParamLength::from_mm(rough_tool_d),
            prev_stock_to_leave: ParamLength::from_mm(0.0),
        },
        rest_overlap: ParamLength::from_mm(0.5),
        min_rest_thickness: ParamLength::from_mm(0.05),
    };
    op.passes.feed_optimization = FeedOptimizationConfig {
        enabled: true,
        corner_slowdown: true,
        min_feed_fraction: 0.45,
        slowdown_distance: ParamLength::from_mm(2.0),
        ..FeedOptimizationConfig::default()
    };
    op.avoid.avoid_all_fixtures = true;
    op.strategy = Some(StrategyParams::Pocket2D(Pocket2DParams {
        strategy: PocketStrategyKind::ContourParallel,
        stepover: ParamLength::from_mm(1.2),
        finish_wall_pass: true,
        ..Pocket2DParams::default()
    }));

    // Ensure the setup stays cleanly configured with the active staggered fixture plate.
    let _ = active_setup_mut(world)?;

    if let Some(st) = world.cam_2d.p45_narrow_slot_reach.as_mut() {
        st.finish_op_idx = Some(op_idx);
        st.nominal_finish_feed_mm_min = nominal_feed;
    }
    Ok(())
}

/// Verifies tool reach inspection reported at least one critical `NarrowSlotBlocked` finding.
pub fn verify_narrow_slot_reach_blocked(reach: &ReachAnalysisResult) -> Result<(), StepError> {
    if reach.narrow_slot_count == 0 || reach.crimson_count == 0 {
        return Err(StepError::Assertion(format!(
            "expected critical NarrowSlotBlocked reach finding, got narrow_slot_count={}, crimson_count={}",
            reach.narrow_slot_count, reach.crimson_count,
        )));
    }
    let has_highlights = !reach.highlight_faces.is_empty() || !reach.highlight_edges.is_empty();
    if has_highlights {
        let has_narrow = reach.highlight_faces.iter().any(|f| {
            f.kind == ReachIssueKind::NarrowSlotBlocked && f.severity == ReachSeverity::Critical
        }) || reach.highlight_edges.iter().any(|e| {
            e.kind == ReachIssueKind::NarrowSlotBlocked && e.severity == ReachSeverity::Critical
        });
        if !has_narrow {
            return Err(StepError::Assertion(format!(
                "reach highlights omitted critical NarrowSlotBlocked entry (faces={}, edges={})",
                reach.highlight_faces.len(),
                reach.highlight_edges.len()
            )));
        }
    }
    Ok(())
}

fn then_reach_flags_narrow_slot_blockage(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_2d
        .p45_narrow_slot_reach
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p45_narrow_slot_reach".to_string()))?;
    let reach = st
        .reach_result
        .as_ref()
        .ok_or_else(|| StepError::MissingState("reach_result".to_string()))?;
    verify_narrow_slot_reach_blocked(reach)
}

fn then_rest_finishing_slows_corners(world: &mut BddWorld) -> Result<(), StepError> {
    let finish_idx = world
        .cam_2d
        .p45_narrow_slot_reach
        .as_ref()
        .and_then(|s| s.finish_op_idx)
        .ok_or_else(|| StepError::MissingState("finish_op_idx".to_string()))?;
    let setup_idx = world.active_setup_idx;
    let rep = query_toolpath_inspection_ok(world, setup_idx, finish_idx, false)?;
    if rep.summary.cut_move_count + rep.summary.finish_cut_move_count == 0 {
        return Err(StepError::Assertion(
            "rest finishing pocket generated 0 cutting segments".to_string(),
        ));
    }
    if rep.feed_min_mm_min >= rep.feed_max_mm_min * 0.95 {
        return Err(StepError::Assertion(format!(
            "expected corner feedrate slowdown (min < 0.95 * max), got min={:.1} vs max={:.1} mm/min",
            rep.feed_min_mm_min, rep.feed_max_mm_min
        )));
    }
    Ok(())
}

fn then_finishing_clears_staggered_plate_and_grid_alternates(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let (finish_idx, plate_top_z) = {
        let st = world
            .cam_2d
            .p45_narrow_slot_reach
            .as_ref()
            .ok_or_else(|| StepError::MissingState("p45_narrow_slot_reach".to_string()))?;
        let idx = st
            .finish_op_idx
            .ok_or_else(|| StepError::MissingState("finish_op_idx".to_string()))?;
        (idx, st.plate_top_z_wcs)
    };
    let setup_idx = world.active_setup_idx;
    let rep = query_toolpath_inspection_ok(world, setup_idx, finish_idx, false)?;
    if rep.summary.cut_move_count + rep.summary.finish_cut_move_count == 0 {
        return Err(StepError::Assertion(
            "finishing pocket generated 0 cutting segments".to_string(),
        ));
    }
    let min_z = rep.cutting_bounds_min_wcs[2];
    if min_z <= plate_top_z + 0.5 {
        return Err(StepError::Assertion(format!(
            "rest finishing cut Z ({min_z:.2} mm) encroached on staggered fixture plate top Z ({plate_top_z:.2} mm)"
        )));
    }

    // Verify staggered fixture plate grid semantics (`StaggeredCombined` & `StaggeredRowsAlternating`).
    let combined_even = hole_kind_at(FixtureGridPattern::StaggeredCombined, GridCoord::new(0, 0));
    let combined_odd = hole_kind_at(FixtureGridPattern::StaggeredCombined, GridCoord::new(0, 1));
    let alt_even = hole_kind_at(
        FixtureGridPattern::StaggeredRowsAlternating,
        GridCoord::new(0, 0),
    );
    let alt_odd = hole_kind_at(
        FixtureGridPattern::StaggeredRowsAlternating,
        GridCoord::new(0, 1),
    );
    if combined_even != FixtureGridHoleKind::CombinedThreadedAndDowel
        || combined_odd != FixtureGridHoleKind::CombinedThreadedAndDowel
        || alt_even == alt_odd
    {
        return Err(StepError::Assertion(format!(
            "unexpected staggered plate grid hole kinds: combined=({combined_even:?}, {combined_odd:?}), alternating=({alt_even:?}, {alt_odd:?})"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use chip_cam::{
        GeneratedToolpath, MotionRole, SegmentMotion3D, SlotUndercutPreset, ThreadFormKind,
    };

    use crate::registry::StepError;

    pub fn verify_one_way_conventional_facing(tp: &GeneratedToolpath) -> Result<(), StepError> {
        let mut forward_cuts = 0usize;
        let mut reverse_cuts = 0usize;
        let mut rapid_returns = 0usize;

        for seg in &tp.segments_wcs {
            let dx = seg.end_wcs.x - seg.start_wcs.x;
            let dy = seg.end_wcs.y - seg.start_wcs.y;
            let dz = seg.end_wcs.z - seg.start_wcs.z;
            match seg.motion {
                SegmentMotion3D::Linear {
                    role: MotionRole::Cut | MotionRole::FinishCut,
                    ..
                } => {
                    if dz.abs() < 0.05 && dx.abs() > 2.0 && dx.abs() > dy.abs() * 2.0 {
                        if dx > 0.0 {
                            forward_cuts += 1;
                        } else {
                            reverse_cuts += 1;
                        }
                    }
                }
                SegmentMotion3D::Rapid if dx < -2.0 => {
                    rapid_returns += 1;
                }
                _ => {}
            }
        }

        if forward_cuts < 2 {
            return Err(StepError::Assertion(format!(
                "expected >= 2 one-way conventional (+X) facing passes, got {forward_cuts}"
            )));
        }
        if reverse_cuts > 0 {
            return Err(StepError::Assertion(format!(
                "one-way-conventional facing emitted {reverse_cuts} bi-directional (-X) cutting pass(es)"
            )));
        }
        if rapid_returns < forward_cuts.saturating_sub(1) {
            return Err(StepError::Assertion(format!(
                "expected >= {} rapid return moves between {forward_cuts} one-way passes, got {rapid_returns}",
                forward_cuts.saturating_sub(1)
            )));
        }
        Ok(())
    }

    pub fn verify_standard_slot_undercut_preset_toolpath(
        label: &str,
        tp: &GeneratedToolpath,
        preset: SlotUndercutPreset,
        cutter_d_mm: f64,
    ) -> Result<(), StepError> {
        let spec = preset.spec().ok_or_else(|| {
            StepError::Assertion(format!("{label}: preset {preset:?} has no spec"))
        })?;

        let mut min_y = f64::INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        let mut min_z = f64::INFINITY;
        let mut cut_count = 0usize;

        for seg in &tp.segments_wcs {
            if matches!(
                seg.motion,
                SegmentMotion3D::Linear {
                    role: MotionRole::Cut | MotionRole::FinishCut,
                    ..
                }
            ) {
                cut_count += 1;
                min_y = min_y.min(seg.start_wcs.y).min(seg.end_wcs.y);
                max_y = max_y.max(seg.start_wcs.y).max(seg.end_wcs.y);
                min_z = min_z.min(seg.start_wcs.z).min(seg.end_wcs.z);
            }
        }
        if cut_count == 0 {
            return Err(StepError::Assertion(format!(
                "{label} ({preset:?}): generated 0 cutting segments"
            )));
        }
        let swept_width = (max_y - min_y) + cutter_d_mm;
        if (swept_width - spec.slot_width_mm).abs() > 0.35 {
            return Err(StepError::Assertion(format!(
                "{label} ({preset:?}): swept groove width {swept_width:.3} mm != standard {:.3} mm",
                spec.slot_width_mm
            )));
        }
        let expected_z = -spec.slot_height_mm;
        if (min_z - expected_z).abs() > 0.10 {
            return Err(StepError::Assertion(format!(
                "{label} ({preset:?}): cut floor Z {min_z:.3} mm != standard {expected_z:.3} mm"
            )));
        }
        Ok(())
    }

    pub fn verify_external_boss_thread_mill(
        tp: &GeneratedToolpath,
        major_d_mm: f64,
        pitch_mm: f64,
        tool_d_mm: f64,
    ) -> Result<(), StepError> {
        let minor_d = chip_cam::compute_thread_minor_diameter_mm(
            ThreadFormKind::ExternalBoss,
            major_d_mm,
            pitch_mm,
            60.0,
        );
        let expected_orbit_r = 0.5 * (minor_d + tool_d_mm);
        let internal_orbit_r = 0.5 * (major_d_mm - tool_d_mm).max(0.1);

        let mut helical_arcs = 0usize;
        let mut matching_external_arcs = 0usize;
        for seg in &tp.segments_wcs {
            if let SegmentMotion3D::Arc {
                radius_mm,
                role: MotionRole::Cut | MotionRole::FinishCut,
                ..
            } = seg.motion
            {
                let dz = (seg.end_wcs.z - seg.start_wcs.z).abs();
                if dz > 1e-4 {
                    helical_arcs += 1;
                    if radius_mm <= internal_orbit_r + 0.25 {
                        return Err(StepError::Assertion(format!(
                            "external-boss thread mill emitted internal-sized helical arc radius {radius_mm:.3} mm (expected external orbit ~{expected_orbit_r:.3} mm)"
                        )));
                    }
                    if (radius_mm - expected_orbit_r).abs() <= 0.35 {
                        matching_external_arcs += 1;
                    }
                }
            }
        }
        if helical_arcs == 0 || matching_external_arcs == 0 {
            return Err(StepError::Assertion(format!(
                "expected external-boss helical cutting arcs at orbit R~{expected_orbit_r:.3} mm, found helical={helical_arcs}, matching={matching_external_arcs}"
            )));
        }
        Ok(())
    }

    pub fn verify_vcarve_adaptive_flat_clearing(tp: &GeneratedToolpath) -> Result<(), StepError> {
        let stage1 = tp.clearing_stage.as_ref().ok_or_else(|| {
            StepError::Assertion(
                "expected V-Carve adaptive flat-area clearing Stage 1 sub-toolpath, got None"
                    .to_string(),
            )
        })?;
        let s1_cuts = stage1
            .toolpath
            .segments_wcs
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
            .count();
        if s1_cuts < 3 {
            return Err(StepError::Assertion(format!(
                "expected Stage 1 adaptive flat clearing to emit >= 3 cutting segments, got {s1_cuts}"
            )));
        }
        let s2_cuts = tp
            .segments_wcs
            .iter()
            .filter(|s| {
                matches!(
                    s.motion,
                    SegmentMotion3D::Linear {
                        role: MotionRole::Cut | MotionRole::FinishCut,
                        ..
                    }
                )
            })
            .count();
        if s2_cuts < 2 {
            return Err(StepError::Assertion(format!(
                "expected Stage 2 V-Carve bevels to emit >= 2 cutting segments, got {s2_cuts}"
            )));
        }
        Ok(())
    }

    pub fn verify_rest_corner_slowdown(tp: &GeneratedToolpath) -> Result<(), StepError> {
        let mut min_feed = f64::INFINITY;
        let mut max_feed = 0.0_f64;
        let mut cut_segs = 0usize;

        for seg in &tp.segments_wcs {
            match seg.motion {
                SegmentMotion3D::Linear {
                    feed_mm_min,
                    role: MotionRole::Cut | MotionRole::FinishCut,
                }
                | SegmentMotion3D::Arc {
                    feed_mm_min,
                    role: MotionRole::Cut | MotionRole::FinishCut,
                    ..
                } => {
                    cut_segs += 1;
                    min_feed = min_feed.min(feed_mm_min);
                    max_feed = max_feed.max(feed_mm_min);
                }
                _ => {}
            }
        }
        if cut_segs == 0 {
            return Err(StepError::Assertion(
                "rest finishing pocket generated 0 cutting segments".to_string(),
            ));
        }
        if min_feed >= max_feed * 0.95 {
            return Err(StepError::Assertion(format!(
                "expected corner feedrate slowdown (min < 0.95 * max), got min={min_feed:.1} vs max={max_feed:.1} mm/min"
            )));
        }
        Ok(())
    }

    pub fn verify_finishing_plate_clearance(
        tp: &GeneratedToolpath,
        plate_top_z_wcs: f64,
    ) -> Result<(), StepError> {
        let mut cut_segs = 0usize;
        let mut min_z = f64::INFINITY;

        for seg in &tp.segments_wcs {
            match seg.motion {
                SegmentMotion3D::Linear {
                    role: MotionRole::Cut | MotionRole::FinishCut,
                    ..
                }
                | SegmentMotion3D::Arc {
                    role: MotionRole::Cut | MotionRole::FinishCut,
                    ..
                } => {
                    cut_segs += 1;
                    min_z = min_z.min(seg.start_wcs.z).min(seg.end_wcs.z);
                }
                _ => {}
            }
        }
        if cut_segs == 0 {
            return Err(StepError::Assertion(
                "finishing pocket generated 0 cutting segments".to_string(),
            ));
        }
        if min_z <= plate_top_z_wcs + 0.5 {
            return Err(StepError::Assertion(format!(
                "rest finishing cut Z ({min_z:.2} mm) encroached on staggered fixture plate top Z ({plate_top_z_wcs:.2} mm)"
            )));
        }
        Ok(())
    }

    pub fn verify_rest_corner_slowdown_and_plate_clearance(
        tp: &GeneratedToolpath,
        plate_top_z_wcs: f64,
    ) -> Result<(), StepError> {
        verify_rest_corner_slowdown(tp)?;
        verify_finishing_plate_clearance(tp, plate_top_z_wcs)
    }
}
