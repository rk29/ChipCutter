//! Undercut, 3D Deburr, and Thread-Milling Verification BDD `When`/`Then` steps
//! (`undercut_and_thread_verification.feature`) plus the shared machined-part volumetric
//! simulation `When` step.

use chip_cad::CadDocument;
use chip_cam::{
    BoxAnchor27, ClEvent, GeneratedToolpath, MotionRole, Operation, OperationKind, Setup,
    ToolpathBuilder, WcsOriginMode, WorkOffsetSlot, XyArcMove,
};
use chip_math::{DVec2, DVec3};
use chip_project::ProjectDocument;
use chip_sim::{SimEngineKind, SimIssueKind, SimResolution, SimSeverity, SimVerificationConfig};
use chip_tools::{CutterGeometry, SpindleDirection, default_starter_tool_library};

use super::verify::{verify_diagnostics_report_issue, verify_lollipop_neck_clipping_and_open_air};
use crate::{
    builders::world_context::apply_sim_plan_to_request,
    driver::{
        DriverSimSetupRequest,
        p54_types::{StockCaliperProbe, StockCaliperReport},
    },
    registry::{StepError, StepRegistry},
    steps::{
        common::{
            cached_toolpath, is_cut_or_finish_motion, simulate_setup_for_world_with, twist_drill,
        },
        params::ThreadMillFault,
    },
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.then(
        "the lollipop deburring toolpath machines the underside overhang rims and removes measurable bevel material",
        then_lollipop_underside_deburr_removes_bevel,
    );
    reg.then(
        "the auto-detected 3D deburring toolpath cuts only sharp horizontal upper edges at the configured chamfer depth",
        then_auto_detect_sharp_edges_at_depth,
    );
    reg.then(
        "the 3D lollipop undercut passes preserve neck clearance beneath the overhanging lip and enter and exit in open air",
        then_lollipop_undercut_preserves_neck_clearance_and_open_air,
    );
    reg.given_param(
        "a helical thread milling {fault:ThreadMillFault} fault target is configured",
        when_configure_thread_mill_fault,
    );
}

fn when_configure_thread_mill_fault(
    world: &mut BddWorld,
    fault: ThreadMillFault,
) -> Result<(), StepError> {
    match fault {
        ThreadMillFault::UnDrilledPlungeIntoSolidStock => {
            world.cam_boundaries.pending_thread_fault = Some(super::ThreadFaultKind::NoPilot);
            Ok(())
        }
        ThreadMillFault::OverDepthExceedingNeckReach => {
            world.cam_boundaries.pending_thread_fault = Some(super::ThreadFaultKind::TooDeep);
            Ok(())
        }
    }
}

// ── Shared Machined-Part Volumetric Simulation `When` Step ───────────────────────────────────────

pub(super) fn when_run_volumetric_sim_on_machined_part(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let sim_plan = world.cursor.sim_plan.clone();
    let sim = simulate_setup_for_world_with(
        world,
        setup_idx,
        SimResolution::Standard,
        SimEngineKind::TriDexel,
        SimVerificationConfig::default(),
        |req| {
            apply_sim_plan_to_request(&sim_plan, req);
            req.initial_stock_from_part = true;
        },
    )?;
    world.driver_sim_results = vec![sim];
    Ok(())
}

// ── Lollipop Underside Back-Chamfer ──────────────────────────────────────────────────────────────

fn then_lollipop_underside_deburr_removes_bevel(world: &mut BddWorld) -> Result<(), StepError> {
    let tp = cached_toolpath(world, 0, 0, "op_deburr_underside")?;
    let underside_cut_count = tp
        .segments_wcs
        .iter()
        .filter(|s| is_cut_or_finish_motion(s) && s.start_wcs.z < 9.0 && s.end_wcs.z < 9.0)
        .count();
    if underside_cut_count < 10 {
        return Err(StepError::Assertion(format!(
            "expected >= 10 lollipop underside back-chamfer cut segments (tip Z < 9 mm), got {underside_cut_count}"
        )));
    }
    let setup_idx = world.active_setup_idx;
    let metrics = world
        .query_with_driver(|drv, env| {
            drv.query_simulation_metrics(env, Some(setup_idx), false, false)
        })?
        .map_err(|e| StepError::Assertion(format!("query simulation metrics failed: {e}")))?;
    if metrics.removed_volume_mm3 <= 5.0 {
        return Err(StepError::Assertion(format!(
            "Lollipop underside back-chamfer expected removed bevel volume > 5 mm³, got {:.3}",
            metrics.removed_volume_mm3
        )));
    }
    Ok(())
}

// ── Auto-Detect Sharp Edges Ignores Smooth Fillets & Vertical Walls ──────────────────────────────

fn then_auto_detect_sharp_edges_at_depth(world: &mut BddWorld) -> Result<(), StepError> {
    let expected_z = world.cam_boundaries.auto_deburr_expected_z_mm;
    let tp = cached_toolpath(world, 0, 0, "op_auto_deburr")?;

    let mut cut_count = 0usize;
    for seg in &tp.segments_wcs {
        if is_cut_or_finish_motion(seg) {
            cut_count += 1;
            let dz = (seg.end_wcs.z - seg.start_wcs.z).abs();
            if dz >= 1e-3 {
                return Err(StepError::Assertion(format!(
                    "expected only horizontal top sharp edges (vertical excluded), got dz={dz:.4}"
                )));
            }
            if (seg.start_wcs.z - expected_z).abs() >= 0.05 {
                return Err(StepError::Assertion(format!(
                    "expected chamfer tip Z ~{expected_z:.3}, got {:.3}",
                    seg.start_wcs.z
                )));
            }
        }
    }
    if cut_count < 20 {
        return Err(StepError::Assertion(format!(
            "expected >= 20 sharp upper edge cut segments, got {cut_count}"
        )));
    }
    Ok(())
}

// ── 3D Lollipop Undercut Neck Clipping & Open-Air Entry ──────────────────────────────────────────

fn then_lollipop_undercut_preserves_neck_clearance_and_open_air(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let st = &world.cam_boundaries;
    let tp = cached_toolpath(world, 0, 0, "op_u3d")?;
    verify_lollipop_neck_clipping_and_open_air(
        &tp,
        st.lollipop_lip_y_mm,
        st.lollipop_r_sphere_mm,
        st.lollipop_r_neck_mm,
        st.lollipop_neck_clr_mm,
    )
}

pub(super) fn then_lollipop_undercut_carves_cavity_preserves_roof(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let wall_len_x = world.cam_boundaries.lollipop_wall_len_x_mm;
    let lip_y = world.cam_boundaries.lollipop_lip_y_mm;
    let setup_idx = world.active_setup_idx;
    let metrics = world
        .query_with_driver(|drv, env| {
            drv.query_simulation_metrics(env, Some(setup_idx), false, false)
        })?
        .map_err(|e| StepError::Assertion(format!("query simulation metrics failed: {e}")))?;
    if metrics.removed_volume_mm3 <= 15.0 {
        return Err(StepError::Assertion(format!(
            "Undercut3D Lollipop must carve measurable undercut material (> 15 mm³), got {:.3}",
            metrics.removed_volume_mm3
        )));
    }
    let mid_x = 0.5 * wall_len_x;
    let rep = world
        .query_with_driver(|drv, env| {
            drv.probe_simulated_stock(
                env,
                setup_idx,
                StockCaliperProbe::Ray {
                    origin_wcs: [mid_x, -100.0, 18.0],
                    dir_wcs: [0.0, 1.0, 0.0],
                },
            )
        })?
        .map_err(|e| StepError::Assertion(format!("lollipop roof caliper ray failed: {e}")))?;
    let StockCaliperReport::Ray(probe) = rep else {
        return Err(StepError::Assertion(
            "expected StockCaliperReport::Ray for lollipop roof probe".into(),
        ));
    };
    if probe.spans.len() != 1 || probe.spans[0].exit_wcs[1] <= lip_y - 0.2 {
        return Err(StepError::Assertion(format!(
            "overhanging roof at Z=18 must stay intact out to Y={lip_y:.1}, got probe={probe:?}"
        )));
    }
    Ok(())
}

// ── Pre-Drilled STEP Hole + Helical Thread Milling ───────────────────────────────────────────────

pub(super) fn then_pre_drilled_thread_mill_zero_flute_reach(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let tm_op_id = world
        .project
        .as_ref()
        .and_then(|p| p.setups.get(world.active_setup_idx))
        .and_then(|s| {
            s.operations
                .iter()
                .find(|o| o.kind == OperationKind::ThreadMill)
                .map(|o| o.id.as_str())
        })
        .unwrap_or("op_tm_m9")
        .to_string();
    let setup_idx = world.active_setup_idx;
    let metrics = world
        .query_with_driver(|drv, env| {
            drv.query_simulation_metrics(env, Some(setup_idx), false, false)
        })?
        .map_err(|e| StepError::Assertion(format!("query simulation metrics failed: {e}")))?;
    let bad_tm = metrics.diagnostics.iter().any(|d| {
        d.op_id == tm_op_id
            && matches!(
                d.kind,
                SimIssueKind::FluteLengthExceeded | SimIssueKind::TargetModelGouge
            )
    });
    if bad_tm {
        return Err(StepError::Assertion(format!(
            "Thread mill within neck reach must not report gouge or flute-reach diagnostics: {:#?}",
            metrics.diagnostics
        )));
    }
    Ok(())
}

// ── Thread Mill Fault Injection (Missing Pilot & Over-Depth Neck Reach) ──────────────────────────

fn build_internal_helical_thread_tp(
    op_id: &str,
    center: DVec2,
    r_path: f64,
    pitch: f64,
    z_bottom: f64,
    n_turns: u32,
) -> GeneratedToolpath {
    let mut b = ToolpathBuilder::new(op_id);
    b.push_event(ClEvent::SpindleStart {
        rpm: 10_000.0,
        direction: SpindleDirection::Cw,
    });
    b.rapid_to(DVec3::new(center.x, center.y, 8.0));
    b.rapid_to(DVec3::new(center.x, center.y, 2.0));
    b.linear_to(
        DVec3::new(center.x, center.y, z_bottom),
        400.0,
        MotionRole::Plunge,
    );

    let dz_lead = 0.5 * pitch;
    let r_lead = 0.5 * r_path;
    let c_lead = DVec2::new(center.x + r_lead, center.y);
    let z_helix_start = z_bottom + dz_lead;
    b.arc_xy_to(XyArcMove {
        end_wcs: DVec3::new(center.x + r_path, center.y, z_helix_start),
        center_xy: c_lead,
        radius_mm: r_lead,
        ccw: true,
        turns: 0,
        feed_mm_min: 300.0,
        role: MotionRole::LeadIn,
    });

    let mut cur_z = z_helix_start;
    for _ in 0..n_turns {
        let quads = [
            (
                DVec2::new(center.x, center.y + r_path),
                cur_z + 0.25 * pitch,
            ),
            (
                DVec2::new(center.x - r_path, center.y),
                cur_z + 0.50 * pitch,
            ),
            (
                DVec2::new(center.x, center.y - r_path),
                cur_z + 0.75 * pitch,
            ),
            (DVec2::new(center.x + r_path, center.y), cur_z + pitch),
        ];
        for (xy, z_end) in quads {
            b.arc_xy_to(XyArcMove {
                end_wcs: DVec3::new(xy.x, xy.y, z_end),
                center_xy: center,
                radius_mm: r_path,
                ccw: true,
                turns: 0,
                feed_mm_min: 400.0,
                role: MotionRole::FinishCut,
            });
        }
        cur_z += pitch;
    }

    b.arc_xy_to(XyArcMove {
        end_wcs: DVec3::new(center.x, center.y, cur_z + dz_lead),
        center_xy: c_lead,
        radius_mm: r_lead,
        ccw: true,
        turns: 0,
        feed_mm_min: 300.0,
        role: MotionRole::LeadOut,
    });
    b.rapid_to(DVec3::new(center.x, center.y, 8.0));
    b.finish()
}

fn make_thread_fault_setup() -> Setup {
    let mut setup = Setup::new("setup_1", "Thread Fault Stock", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = crate::steps::common::fixed_box_stock(30.0, 30.0, 22.0);
    setup
}

fn find_starter_thread_mill() -> Result<chip_tools::Tool, StepError> {
    let lib = default_starter_tool_library();
    lib.tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::ThreadMill { .. }))
        .cloned()
        .ok_or_else(|| StepError::Execution("missing starter ThreadMill".to_string()))
}

pub(super) fn try_run_thread_fault_volumetric_sim(
    world: &mut BddWorld,
) -> Option<Result<(), StepError>> {
    match world.cam_boundaries.pending_thread_fault.take()? {
        super::ThreadFaultKind::NoPilot => Some(when_simulate_thread_mill_no_pilot_fault(world)),
        super::ThreadFaultKind::TooDeep => Some(when_simulate_thread_mill_too_deep_fault(world)),
    }
}

fn when_simulate_thread_mill_no_pilot_fault(world: &mut BddWorld) -> Result<(), StepError> {
    let tm_475 = find_starter_thread_mill()?;
    let doc = CadDocument::empty();

    let mut proj_no_pilot = ProjectDocument::new("Thread Mill No Pilot Fault");
    proj_no_pilot.ensure_tool_embedded(&tm_475);
    let mut setup_np = make_thread_fault_setup();
    let mut op_np = Operation::new(
        "op_no_pilot",
        "Un-Drilled Thread Plunge",
        OperationKind::ThreadMill,
    );
    op_np.tool_id = Some(tm_475.id.clone());
    op_np.feed_overrides.spindle_rpm = Some(10_000.0);
    setup_np.operations = vec![op_np];
    proj_no_pilot.setups = vec![setup_np];

    let tp_no_pilot = build_internal_helical_thread_tp(
        "op_no_pilot",
        DVec2::ZERO,
        1.625,
        1.25,
        world.cam_boundaries.tm_fault_no_pilot_z_mm,
        4,
    );
    let cl_no_pilot = vec![("op_no_pilot".to_string(), tp_no_pilot)];

    let mut no_pilot_sims = Vec::new();
    for (label, engine) in [
        ("Heightmap", SimEngineKind::Heightmap),
        ("TriDexel", SimEngineKind::TriDexel),
    ] {
        let mut req_np = DriverSimSetupRequest::new(
            &proj_no_pilot,
            0,
            &doc,
            1,
            &world.toolpath_cache,
            None,
            SimResolution::Standard,
            engine,
            SimVerificationConfig::default(),
        );
        req_np.cl_override = Some(&cl_no_pilot);
        let sim_no_pilot = world.driver.simulate_setup(req_np)?;
        no_pilot_sims.push((label, sim_no_pilot));
    }
    world.mark_driver_exercised();
    world.cam_boundaries.tm_no_pilot_sims = no_pilot_sims;
    Ok(())
}

fn when_simulate_thread_mill_too_deep_fault(world: &mut BddWorld) -> Result<(), StepError> {
    let tm_475 = find_starter_thread_mill()?;
    let pilot_drill = twist_drill("t_pilot_68", 6, 6.8).flute_length(26.0).build();
    let doc = CadDocument::empty();

    let mut proj_too_deep = ProjectDocument::new("Thread Mill Too Deep Fault");
    proj_too_deep.ensure_tool_embedded(&pilot_drill);
    proj_too_deep.ensure_tool_embedded(&tm_475);
    let mut setup_td = make_thread_fault_setup();
    let mut op_drill = Operation::new(
        "op_deep_pilot",
        "Deep Pilot Drill",
        OperationKind::DrillBore,
    );
    op_drill.tool_id = Some(pilot_drill.id.clone());
    op_drill.feed_overrides.spindle_rpm = Some(3_500.0);
    let mut op_td = Operation::new(
        "op_too_deep",
        "Over-Reach Thread Mill",
        OperationKind::ThreadMill,
    );
    op_td.tool_id = Some(tm_475.id.clone());
    op_td.feed_overrides.spindle_rpm = Some(10_000.0);
    setup_td.operations = vec![op_drill, op_td];
    proj_too_deep.setups = vec![setup_td];

    let mut b_deep_drill = ToolpathBuilder::new("op_deep_pilot");
    b_deep_drill.rapid_to(DVec3::new(0.0, 0.0, 8.0));
    b_deep_drill.linear_to(DVec3::new(0.0, 0.0, -25.0), 300.0, MotionRole::Plunge);
    b_deep_drill.rapid_to(DVec3::new(0.0, 0.0, 8.0));
    let tp_deep_drill = b_deep_drill.finish();

    let tp_too_deep = build_internal_helical_thread_tp(
        "op_too_deep",
        DVec2::ZERO,
        1.625,
        1.25,
        world.cam_boundaries.tm_fault_too_deep_z_mm,
        2,
    );
    let cl_too_deep = vec![
        ("op_deep_pilot".to_string(), tp_deep_drill),
        ("op_too_deep".to_string(), tp_too_deep),
    ];

    let mut too_deep_sims = Vec::new();
    for (label, engine) in [
        ("Heightmap", SimEngineKind::Heightmap),
        ("TriDexel", SimEngineKind::TriDexel),
    ] {
        let mut req_td = DriverSimSetupRequest::new(
            &proj_too_deep,
            0,
            &doc,
            1,
            &world.toolpath_cache,
            None,
            SimResolution::Standard,
            engine,
            SimVerificationConfig::default(),
        );
        req_td.cl_override = Some(&cl_too_deep);
        let sim_too_deep = world.driver.simulate_setup(req_td)?;
        too_deep_sims.push((label, sim_too_deep));
    }
    world.mark_driver_exercised();
    world.cam_boundaries.tm_too_deep_sims = too_deep_sims;
    Ok(())
}

pub(super) fn then_thread_mill_no_pilot_flags_unsafe_plunge(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    if world.cam_boundaries.tm_no_pilot_sims.is_empty() {
        return Err(StepError::MissingState("tm_no_pilot_sims".to_string()));
    }
    for (label, sim) in &world.cam_boundaries.tm_no_pilot_sims {
        verify_diagnostics_report_issue(
            &sim.diagnostics,
            SimIssueKind::UnsafeVerticalPlunge,
            Some(SimSeverity::CriticalError),
            Some("op_no_pilot"),
            label,
        )?;
    }
    Ok(())
}

pub(super) fn then_thread_mill_too_deep_flags_flute_reach(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    if world.cam_boundaries.tm_too_deep_sims.is_empty() {
        return Err(StepError::MissingState("tm_too_deep_sims".to_string()));
    }
    for (label, sim) in &world.cam_boundaries.tm_too_deep_sims {
        verify_diagnostics_report_issue(
            &sim.diagnostics,
            SimIssueKind::FluteLengthExceeded,
            None,
            Some("op_too_deep"),
            label,
        )?;
    }
    Ok(())
}

// ── Missing Entry Throat Pre-Slot Triggers T-Slot & Dovetail Neck Collisions ─────────────────────

pub(super) fn then_undercut_missing_preslot_flags_neck_collisions(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let sim = world
        .driver_sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("driver_sim_results".to_string()))?;
    if !sim.has_critical_errors() {
        return Err(StepError::Assertion(
            "omitting entry throat pre-slot must trigger critical neck collision diagnostics"
                .to_string(),
        ));
    }
    let op_ids: Vec<(String, &'static str)> = world
        .project
        .as_ref()
        .and_then(|p| p.setups.get(world.active_setup_idx))
        .map(|s| {
            s.operations
                .iter()
                .filter_map(|op| match op.kind {
                    OperationKind::SlotUndercut => Some((op.id.clone(), "T-Slot missing pre-slot")),
                    OperationKind::Dovetail => Some((op.id.clone(), "Dovetail missing pre-slot")),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();
    if op_ids.is_empty() {
        return Err(StepError::MissingState(
            "missing-preslot undercut op in active setup".to_string(),
        ));
    }
    for (op_id, label) in &op_ids {
        verify_diagnostics_report_issue(
            &sim.diagnostics,
            SimIssueKind::FluteLengthExceeded,
            Some(SimSeverity::CriticalError),
            Some(op_id.as_str()),
            label,
        )?;
    }
    Ok(())
}
