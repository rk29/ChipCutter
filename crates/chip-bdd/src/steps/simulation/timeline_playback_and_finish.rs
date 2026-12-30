//! Interactive simulation timeline playback transitions (`M6` lift/lower, `G4` dwell,
//! single-step forward/backward, jump-to-next-operation, checkpoint restore), simulation
//! cancellation, and shaped-cutter `FinishEstimateHeatmap` BDD steps
//! (`behavior/simulation/timeline_playback_and_finish_cutters.feature`).

use chip_cam::{
    BoxAnchor27, ClEvent, HeightReference, HeightSpec, MotionRole, Operation, OperationKind,
    Parallel3DParams, Setup, StrategyParams, ToolpathBuilder, WcsOriginMode, WorkOffsetSlot,
};
use chip_math::{DVec3, DisplayUnit, ParamLength};
use chip_project::{ModelEntry, ProjectDocument, compute_sha256_hex};
use chip_sim::{SimComputeBackendChoice, SimEngineKind, SimResolution};
use chip_tools::{
    CoolantMode, CutterGeometry, CuttingPreset, SpindleDirection, SurfaceSpeedPresetSpec, Tool,
    ToolId,
};

use crate::{
    builders::{
        geometry::build_parametric_plate_step,
        tools::{chamfer_mill, flat_endmill, lollipop_endmill},
    },
    driver::{
        DriverSimSetupRequest,
        sim_playback_types::{SimCancelObservation, SimPlaybackObservation},
    },
    registry::{StepError, StepRegistry},
    steps::{
        common::{fixed_box_stock, load_step_doc, relative_box_stock_z},
        params::{FinishHeatmapCutterKind, SimPlaybackActionKind},
    },
    world::BddWorld,
};

/// Scenario state for `behavior/simulation/timeline_playback_and_finish_cutters.feature`.
#[derive(Debug, Clone, Default)]
pub struct TimelinePlaybackAndFinishState {
    pub last_playback: Option<SimPlaybackObservation>,
    pub last_cancel: Option<SimCancelObservation>,
    pub prior_setup_count: usize,
    pub prior_op_count: usize,
}

pub(super) fn register(reg: &mut StepRegistry) {
    reg.given(
        "a multi-tool simulation timeline with an M6 tool change",
        given_multitool_m6_timeline_project,
    );
    reg.given(
        "a multi-operation simulation timeline containing a G4 spot-drill dwell",
        given_multiop_g4_dwell_timeline_project,
    );
    reg.when_param(
        "I perform the {action:SimPlaybackActionKind} playback action",
        when_perform_playback_action,
    );

    reg.then(
        "timeline playback reports M6 tool-change lift metadata with raised tool tip Z",
        then_slot!(simulation.playback.last_playback => verify_m6_tool_change_lift),
    );
    reg.then(
        "timeline playback reports M6 tool-change lower metadata for the incoming tool",
        then_slot!(simulation.playback.last_playback => verify_m6_tool_change_lower),
    );
    reg.then(
        "timeline playback reports G4 dwell state with zero commanded feedrate",
        then_slot!(simulation.playback.last_playback => verify_g4_dwell_snapshot),
    );
    reg.then(
        "timeline playback advances the active segment index by 1",
        then_slot!(simulation.playback.last_playback => verify_step_forward),
    );
    reg.then(
        "timeline playback steps back the active segment index by 1",
        then_slot!(simulation.playback.last_playback => verify_step_backward),
    );
    reg.then(
        "timeline playback lands on the second operation start timestamp",
        then_slot!(simulation.playback.last_playback => verify_jump_next_operation),
    );
    reg.then(
        "the restored stock checkpoint volume lies strictly between final and raw stock volume",
        then_slot!(simulation.playback.last_playback => verify_restored_checkpoint_volume),
    );

    reg.when(
        "I run stock simulation with cancellation requested",
        when_run_cancelled_stock_simulation,
    );
    reg.then(
        "the stock simulation cancellation reports cancelled status and preserves prior setup state",
        then_cancel_preserves_prior_state,
    );

    reg.given_param(
        "a finish-heatmap test setup using a {cutter:FinishHeatmapCutterKind} cutter",
        given_finish_heatmap_cutter_setup,
    );
    reg.then_param(
        "stock simulation reports finite surface finish metrics for the {cutter:FinishHeatmapCutterKind} cutter",
        then_finish_metrics_for_cutter,
    );
}

// ── Multi-tool M6 and G4 dwell timeline projects ─────────────────────────────────────────────────

fn given_multitool_m6_timeline_project(world: &mut BddWorld) -> Result<(), StepError> {
    world.reset_contextual_project();
    let t1 = flat_endmill("t_pb_1", 1, 8.0).build();
    let t2 = flat_endmill("t_pb_2", 2, 4.0).build();

    let mut project = ProjectDocument::new("Timeline M6 Playback");
    project.machine_id = Some("carvera".to_string());
    project.setups.clear();
    project.tools.push(t1);
    project.tools.push(t2);

    let mut setup = Setup::new("setup_pb", "Playback Setup", WorkOffsetSlot::G54);
    setup.stock = fixed_box_stock(60.0, 50.0, 14.0);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };

    let mut op1 = Operation::new("op_pb_1", "Rough Face", OperationKind::Facing);
    op1.tool_id = Some(ToolId("t_pb_1".to_string()));
    let mut op2 = Operation::new("op_pb_2", "Finish Pocket", OperationKind::Pocket2D);
    op2.tool_id = Some(ToolId("t_pb_2".to_string()));
    let mut op3 = Operation::new("op_pb_3", "Same-Tool Cleanup", OperationKind::Pocket2D);
    op3.tool_id = Some(ToolId("t_pb_2".to_string()));
    setup.operations.push(op1);
    setup.operations.push(op2);
    setup.operations.push(op3);
    project.setups.push(setup);

    // Multi-segment CL toolpaths for Op 1 (T1), Op 2 (T2), and Op 3 (same T2 with 0-seg/short span)
    // so M6 window, same-tool boundary, stepping, and checkpoint restore cover all timeline paths.
    let mut tb1 = ToolpathBuilder::new("op_pb_1");
    tb1.rapid_to(DVec3::new(-20.0, -15.0, 12.0));
    tb1.linear_to(DVec3::new(-20.0, -15.0, -2.0), 300.0, MotionRole::Plunge);
    for row in 0..5 {
        let y = -15.0 + (row as f64) * 7.5;
        let x_end = if row % 2 == 0 { 20.0 } else { -20.0 };
        tb1.linear_to(DVec3::new(x_end, y, -2.0), 800.0, MotionRole::Cut);
    }
    tb1.rapid_to(DVec3::new(20.0, 15.0, 12.0));

    let mut tb2 = ToolpathBuilder::new("op_pb_2");
    tb2.rapid_to(DVec3::new(-12.0, -10.0, 12.0));
    tb2.linear_to(DVec3::new(-12.0, -10.0, -5.0), 250.0, MotionRole::Plunge);
    for row in 0..5 {
        let y = -10.0 + (row as f64) * 5.0;
        let x_end = if row % 2 == 0 { 12.0 } else { -12.0 };
        tb2.linear_to(DVec3::new(x_end, y, -5.0), 600.0, MotionRole::Cut);
    }
    tb2.rapid_to(DVec3::new(12.0, 10.0, 12.0));

    let tb3 = ToolpathBuilder::new("op_pb_3");

    world.install_project(project);
    world.cad_doc = Some(chip_cad::CadDocument::empty());
    world.active_setup_idx = 0;
    world.cursor.sim_config.engine = Some(SimEngineKind::Heightmap);
    world.cursor.sim_config.backend = Some(SimComputeBackendChoice::Cpu);
    world.cursor.sim_plan.cl_override = Some(vec![
        ("op_pb_1".to_string(), tb1.finish()),
        ("op_pb_2".to_string(), tb2.finish()),
        ("op_pb_3".to_string(), tb3.finish()),
    ]);
    Ok(())
}

fn given_multiop_g4_dwell_timeline_project(world: &mut BddWorld) -> Result<(), StepError> {
    world.reset_contextual_project();
    let t1 = flat_endmill("t_dwell_1", 1, 6.0).build();
    let mut project = ProjectDocument::new("Timeline G4 Dwell");
    project.setups.clear();
    project.tools.push(t1);

    let mut setup = Setup::new("setup_dwell", "Dwell Setup", WorkOffsetSlot::G54);
    setup.stock = fixed_box_stock(60.0, 50.0, 14.0);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };

    let mut op1 = Operation::new("op_dwell_1", "Spot Dwell", OperationKind::Facing);
    op1.tool_id = Some(ToolId("t_dwell_1".to_string()));
    let mut op2 = Operation::new("op_dwell_2", "Follow-Up Cut", OperationKind::Facing);
    op2.tool_id = Some(ToolId("t_dwell_1".to_string()));
    setup.operations.push(op1);
    setup.operations.push(op2);
    project.setups.push(setup);

    // Same tool number on Op 1 and Op 2 with a 2.5s ClEvent::Dwell on Op 1 produces a pure G4
    // dwell gap between Op 1's last motion span and Op 2's first motion span!
    let mut tb1 = ToolpathBuilder::new("op_dwell_1");
    tb1.rapid_to(DVec3::new(-10.0, 0.0, 10.0));
    tb1.linear_to(DVec3::new(-10.0, 0.0, -2.0), 300.0, MotionRole::Plunge);
    tb1.push_event(ClEvent::Dwell { seconds: 2.5 });
    tb1.rapid_to(DVec3::new(-10.0, 0.0, 10.0));

    let mut tb2 = ToolpathBuilder::new("op_dwell_2");
    tb2.rapid_to(DVec3::new(10.0, 0.0, 10.0));
    tb2.linear_to(DVec3::new(10.0, 0.0, -2.0), 300.0, MotionRole::Plunge);
    tb2.linear_to(DVec3::new(20.0, 0.0, -2.0), 600.0, MotionRole::Cut);
    tb2.rapid_to(DVec3::new(20.0, 0.0, 10.0));

    world.install_project(project);
    world.cad_doc = Some(chip_cad::CadDocument::empty());
    world.active_setup_idx = 0;
    world.cursor.sim_config.engine = Some(SimEngineKind::Heightmap);
    world.cursor.sim_config.backend = Some(SimComputeBackendChoice::Cpu);
    world.cursor.sim_plan.cl_override = Some(vec![
        ("op_dwell_1".to_string(), tb1.finish()),
        ("op_dwell_2".to_string(), tb2.finish()),
    ]);
    Ok(())
}

fn when_perform_playback_action(
    world: &mut BddWorld,
    action: SimPlaybackActionKind,
) -> Result<(), StepError> {
    let project = require_state!(world.project_doc().cloned(), "project");
    let cad_doc = require_state!(world.cad_doc.as_ref()).clone();
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    let mut req = DriverSimSetupRequest::with_defaults(
        &project,
        world.active_setup_idx,
        &cad_doc,
        world.cad_revision,
        &world.toolpath_cache,
        model_ref,
    );
    crate::builders::world_context::apply_sim_plan_to_request(&world.cursor.sim_plan, &mut req);
    crate::builders::world_context::apply_user_sim_config_to_request(
        &world.cursor.sim_config,
        &mut req,
    );

    let obs = world.driver.run_sim_playback_action(req, action)?;
    world.mark_driver_exercised();
    world.simulation.playback.last_playback = Some(obs);
    Ok(())
}

define_multi_verifiers! {
    /// Verifies M6 tool-change lift half (`progress_t < 0.5`, raised tip Z, outgoing -> incoming tool).
    pub fn verify_m6_tool_change_lift(obs: &SimPlaybackObservation) {
        obs.motion_code == "M6" => "expected motion_code M6 during lift, got '{}'", obs.motion_code;
        obs.commanded_feed_mm_min == 0.0 => "expected 0 feed during M6 lift, got {}", obs.commanded_feed_mm_min;
        obs.tool_change_from_tool == Some(1) && obs.tool_change_to_tool == Some(2) =>
            "expected M6 tool change 1 -> 2, got {:?} -> {:?}",
            obs.tool_change_from_tool, obs.tool_change_to_tool;
        obs.tool_change_progress_t.is_some_and(|p| p > 0.0 && p < 0.5) =>
            "expected M6 lift progress_t in (0, 0.5), got {:?}", obs.tool_change_progress_t;
        obs.tip_pos_wcs.z > obs.baseline_tip_z_wcs + 5.0 =>
            "expected raised tool tip Z ({:.2}) > baseline ({:.2}) + 5.0 mm",
            obs.tip_pos_wcs.z, obs.baseline_tip_z_wcs;
    }

    /// Verifies M6 tool-change lower half (`progress_t >= 0.5`, incoming tool active).
    pub fn verify_m6_tool_change_lower(obs: &SimPlaybackObservation) {
        obs.motion_code == "M6" => "expected motion_code M6 during lower, got '{}'", obs.motion_code;
        obs.tool_change_to_tool == Some(2) && obs.tool_number == 2 =>
            "expected incoming tool #2 during M6 lower, got to={:?} active={}",
            obs.tool_change_to_tool, obs.tool_number;
        obs.tool_change_progress_t.is_some_and(|p| (0.5..1.0).contains(&p)) =>
            "expected M6 lower progress_t in [0.5, 1.0), got {:?}", obs.tool_change_progress_t;
    }

    /// Verifies G4 dwell interval reports `motion_code == "G4"` with zero feedrate.
    pub fn verify_g4_dwell_snapshot(obs: &SimPlaybackObservation) {
        obs.motion_code == "G4" => "expected motion_code G4 during dwell, got '{}'", obs.motion_code;
        obs.commanded_feed_mm_min == 0.0 => "expected 0 feed during G4 dwell, got {}", obs.commanded_feed_mm_min;
        obs.tool_change_to_tool.is_none() => "expected no tool_change metadata during G4 dwell";
    }

    /// Verifies single-step forward incremented active segment index by 1.
    pub fn verify_step_forward(obs: &SimPlaybackObservation) {
        obs.global_seg_idx == obs.prev_seg_idx + 1 =>
            "expected step-forward segment index {} == {} + 1",
            obs.global_seg_idx, obs.prev_seg_idx;
        obs.time_sec > 0.0 && obs.distance_sample_time_sec > 0.0 =>
            "expected positive step-forward time ({:.4}) and distance-sample time ({:.4})",
            obs.time_sec, obs.distance_sample_time_sec;
    }

    /// Verifies single-step backward decremented active segment index by 1.
    pub fn verify_step_backward(obs: &SimPlaybackObservation) {
        obs.global_seg_idx + 1 == obs.prev_seg_idx =>
            "expected step-backward segment index {} == {} - 1",
            obs.global_seg_idx, obs.prev_seg_idx;
    }

    /// Verifies jump-to-next-operation landed on Operation 2's start timestamp.
    pub fn verify_jump_next_operation(obs: &SimPlaybackObservation) {
        (obs.time_sec - obs.second_op_start_sec).abs() <= 1e-3 =>
            "expected jump-next-op time {:.4} to match second_op_start_sec {:.4}",
            obs.time_sec, obs.second_op_start_sec;
        obs.next_tool_change_sec > 0.0 && obs.next_tool_change_sec < obs.total_time_sec =>
            "expected valid next_tool_change_sec ({:.4}) inside (0, {:.4})",
            obs.next_tool_change_sec, obs.total_time_sec;
    }

    /// Verifies restoring an earlier stock checkpoint increases remaining volume above final stock.
    pub fn verify_restored_checkpoint_volume(obs: &SimPlaybackObservation) {
        obs.restored_volume_mm3.is_finite() => "restored volume not finite";
        obs.restored_volume_mm3 > obs.final_volume_mm3 + 1.0 =>
            "expected restored checkpoint volume ({:.1}) > final volume ({:.1})",
            obs.restored_volume_mm3, obs.final_volume_mm3;
        obs.restored_volume_mm3 < obs.initial_volume_mm3 - 1.0 =>
            "expected restored checkpoint volume ({:.1}) < initial raw volume ({:.1})",
            obs.restored_volume_mm3, obs.initial_volume_mm3;
    }
}

// ── Simulation cancellation ──────────────────────────────────────────────────────────────────────

fn when_run_cancelled_stock_simulation(world: &mut BddWorld) -> Result<(), StepError> {
    let project = require_state!(world.project_doc().cloned(), "project");
    let cad_doc = require_state!(world.cad_doc.as_ref()).clone();
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    world.simulation.playback.prior_setup_count = project.setups.len();
    world.simulation.playback.prior_op_count = project
        .setups
        .get(world.active_setup_idx)
        .map_or(0, |s| s.operations.len());

    let mut req = DriverSimSetupRequest::with_defaults(
        &project,
        world.active_setup_idx,
        &cad_doc,
        world.cad_revision,
        &world.toolpath_cache,
        model_ref,
    );
    req.engine = Some(SimEngineKind::Heightmap);
    req.backend_choice = Some(SimComputeBackendChoice::Cpu);
    let obs = world.driver.run_cancelled_simulation(req)?;
    world.mark_driver_exercised();
    world.simulation.playback.last_cancel = Some(obs);
    Ok(())
}

define_multi_verifiers! {
    /// Verifies simulation cancellation returned cancelled status and preserved setup/op counts.
    pub fn verify_sim_cancel_preserved(
        obs: &SimCancelObservation,
        expected_setups: usize,
        expected_ops: usize,
    ) {
        obs.cancelled => "expected simulation cancellation to report cancelled=true, got '{}'", obs.error_message;
        obs.prior_setup_count == expected_setups && obs.prior_op_count == expected_ops =>
            "expected setup/op counts ({expected_setups}, {expected_ops}) preserved, got ({}, {})",
            obs.prior_setup_count, obs.prior_op_count;
    }
}

fn then_cancel_preserves_prior_state(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = require_state!(world.simulation.playback.last_cancel.as_ref());
    verify_sim_cancel_preserved(
        obs,
        world.simulation.playback.prior_setup_count,
        world.simulation.playback.prior_op_count,
    )
}

// ── FinishEstimateHeatmap across TaperedBall, BullNose, Lollipop, Chamfer ────────────────────────

fn build_finish_cutter_tool(kind: FinishHeatmapCutterKind) -> Tool {
    match kind {
        FinishHeatmapCutterKind::TaperedBall => Tool {
            id: ToolId("t_fin_tapered_ball".to_string()),
            tool_number: 1,
            length_offset_number: 1,
            diameter_offset_number: 1,
            name: "2mm 5deg Tapered Ball".to_string(),
            vendor: None,
            product_id: None,
            native_unit: DisplayUnit::Millimeter,
            spindle_direction: SpindleDirection::Cw,
            default_coolant: CoolantMode::AirBlast,
            stickout_length_mm: 24.0,
            geometry: CutterGeometry::TaperedBallEndmill {
                tip_diameter_mm: 2.0,
                taper_angle_deg: 5.0,
                flute_length_mm: 15.0,
                shank_diameter_mm: 6.0,
                overall_length_mm: 55.0,
                flutes: 2,
            },
            presets: vec![CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
                id: "al_tb",
                name: "Al TB",
                material: "Aluminum 6061",
                diameter_mm: 2.0,
                flutes: 2,
                surface_speed_m_min: 150.0,
                chipload_mm_tooth: 0.02,
                default_stepdown_mm: 0.5,
                default_stepover_mm: 0.3,
                coolant_override: None,
            })],
        },
        FinishHeatmapCutterKind::BullNose => Tool {
            id: ToolId("t_fin_bull_nose".to_string()),
            tool_number: 1,
            length_offset_number: 1,
            diameter_offset_number: 1,
            name: "6mm R1 Bull Nose".to_string(),
            vendor: None,
            product_id: None,
            native_unit: DisplayUnit::Millimeter,
            spindle_direction: SpindleDirection::Cw,
            default_coolant: CoolantMode::Flood,
            stickout_length_mm: 24.0,
            geometry: CutterGeometry::BullNoseEndmill {
                diameter_mm: 6.0,
                corner_radius_mm: 1.0,
                flute_length_mm: 16.0,
                shank_diameter_mm: 6.0,
                overall_length_mm: 55.0,
                flutes: 3,
            },
            presets: vec![CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
                id: "al_bn",
                name: "Al BN",
                material: "Aluminum 6061",
                diameter_mm: 6.0,
                flutes: 3,
                surface_speed_m_min: 180.0,
                chipload_mm_tooth: 0.03,
                default_stepdown_mm: 1.0,
                default_stepover_mm: 0.8,
                coolant_override: None,
            })],
        },
        FinishHeatmapCutterKind::Lollipop => {
            let mut t = lollipop_endmill("t_fin_lollipop", 1, 6.0, 3.0, 6.0, 12.0, 26.0);
            t.presets
                .push(CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
                    id: "al_lolli",
                    name: "Al Lollipop",
                    material: "Aluminum 6061",
                    diameter_mm: 6.0,
                    flutes: 3,
                    surface_speed_m_min: 160.0,
                    chipload_mm_tooth: 0.025,
                    default_stepdown_mm: 1.0,
                    default_stepover_mm: 0.6,
                    coolant_override: None,
                }));
            t
        }
        FinishHeatmapCutterKind::Chamfer => chamfer_mill("t_fin_chamfer", 1, 6.0, 90.0).build(),
    }
}

fn given_finish_heatmap_cutter_setup(
    world: &mut BddWorld,
    cutter: FinishHeatmapCutterKind,
) -> Result<(), StepError> {
    world.reset_contextual_project();
    let step_text = build_parametric_plate_step(
        "finish_block.step",
        [40.0, 32.0, 10.0],
        0.0,
        &[],
        &[],
        false,
    )?;
    let bytes = step_text.into_bytes();
    let doc = load_step_doc("finish_block.step", &bytes)?;
    let sha = compute_sha256_hex(&bytes);

    let tool = build_finish_cutter_tool(cutter);
    let tool_id = tool.id.clone();

    let mut project = ProjectDocument::new("Finish Heatmap Cutter");
    project.setups.clear();
    project
        .models
        .push(ModelEntry::new("model_fin", "finish_block.step", &sha));
    project.tools.push(tool);

    let mut setup = Setup::new("setup_fin", "Finish Setup", WorkOffsetSlot::G54);
    setup.stock = relative_box_stock_z(2.0, 2.0, 0.0, 12.0);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };

    let mut op = Operation::new("op_fin_pass", "Finish Pass", OperationKind::Parallel3D);
    op.tool_id = Some(tool_id);
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op.strategy = Some(StrategyParams::Parallel3D(Parallel3DParams {
        stepover: ParamLength::from_mm(1.5),
        ..Default::default()
    }));
    setup.operations.push(op);
    project.setups.push(setup);

    // Deterministic multi-pass finishing raster over the top surface (including a gentle ramp)
    // so every specialty cutter shape (including Lollipop/Chamfer) runs fast and cleanly!
    let mut tb = ToolpathBuilder::new("op_fin_pass");
    tb.push_event(ClEvent::SpindleStart {
        rpm: 14_000.0,
        direction: SpindleDirection::Cw,
    });
    tb.rapid_to(DVec3::new(-14.0, -10.0, 8.0));
    tb.linear_to(DVec3::new(-14.0, -10.0, -1.8), 300.0, MotionRole::Plunge);
    for row in 0..7 {
        let y = -10.0 + (row as f64) * 3.0;
        let z = -1.8 - 0.15 * ((row % 2) as f64);
        let x_end = if row % 2 == 0 { 14.0 } else { -14.0 };
        let feed = match row {
            2 => 15.0,   // deliberate slow dwell-like feed
            4 => 3000.0, // deliberate feedrate spike
            _ => 900.0,
        };
        tb.linear_to(DVec3::new(x_end, y, z), feed, MotionRole::FinishCut);
    }
    tb.rapid_to(DVec3::new(14.0, 10.0, 8.0));

    world.install_project(project);
    world.set_primary_model_bytes("finish_block.step", bytes);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    world.cursor.sim_config.engine = Some(SimEngineKind::Heightmap);
    world.cursor.sim_config.backend = Some(SimComputeBackendChoice::Cpu);
    world.cursor.sim_config.resolution = Some(SimResolution::Standard);
    world.cursor.sim_plan.cl_override = Some(vec![("op_fin_pass".to_string(), tb.finish())]);
    Ok(())
}

define_multi_verifiers! {
    /// Verifies `SurfaceFinishReport` has analyzed vertices, positive finite `Vc`, finite cusp,
    /// and a valid `[0, 1]` finish score.
    pub fn verify_cutter_surface_finish_report(rep: &chip_sim::SurfaceFinishReport) {
        rep.analyzed_vertex_count > 0 => "surface finish report analyzed 0 vertices";
        rep.median_vc_m_min.is_finite() && rep.median_vc_m_min > 0.0 =>
            "expected positive finite median_vc_m_min, got {}", rep.median_vc_m_min;
        rep.median_estimated_cusp_um.is_finite() && rep.median_estimated_cusp_um >= 0.0 =>
            "expected non-negative finite median_estimated_cusp_um, got {}",
            rep.median_estimated_cusp_um;
        rep.estimated_finish_score.is_finite() && (0.0..=1.0).contains(&rep.estimated_finish_score) =>
            "expected estimated_finish_score in [0, 1], got {}", rep.estimated_finish_score;
    }
}

fn then_finish_metrics_for_cutter(
    world: &mut BddWorld,
    _cutter: FinishHeatmapCutterKind,
) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let metrics = require_ok!(
        world.query_with_driver(|drv, env| {
            drv.query_simulation_metrics(env, Some(setup_idx), false, true)
        })?,
        "query_simulation_metrics for finish cutter failed"
    );
    let rep = require_step!(
        metrics.surface_finish_report.as_ref(),
        "expected surface_finish_report to be populated"
    );
    world.record_observation(
        "finish_cutter.median_vc_m_min",
        format!("{:.2}", rep.median_vc_m_min),
    );
    world.record_observation(
        "finish_cutter.median_cusp_um",
        format!("{:.2}", rep.median_estimated_cusp_um),
    );
    verify_cutter_surface_finish_report(rep)
}
