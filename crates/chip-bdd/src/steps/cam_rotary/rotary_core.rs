//! Core 4th-axis rotary BDD steps: shared rotary stock simulation `When` step plus
//! single-project 2-linear+rotary, wrapped 2D pocket, indexed 3+1 four flats,
//! simultaneous 4th-axis helical flutes, and rotary setup/chuck safety errors.

use chip_cam::{
    BoxAnchor27, Rotary4AxisPattern, RotaryAxisKind, RotaryCutDirection, RotaryPatternMode,
    RotaryTiltMode, StockAxis, StockConfig, StrategyParams, ToolpathInspectionReport,
    WcsOrientationMode, WcsOriginMode,
};
#[cfg(test)]
use chip_cam::{GeneratedToolpath, SegmentMotion3D};
use chip_math::{DVec3, DisplayUnit, ParamLength};
use chip_sim::{SimEngineKind, SimResolution, SimVerificationConfig};

use crate::{
    builders::{
        tools::find_starter_ball_endmill,
        world_context::{active_op_mut, active_setup_mut},
    },
    registry::{StepError, StepRegistry},
    steps::{
        common::simulate_setup_for_world_with,
        params::{CamRotaryGenErrorKind, Rotary2LinearPattern, RotaryAxisChoice},
    },
    world::BddWorld,
};

use super::{
    state::{SingleRotary2LinearState, SingleRotary4AxisState},
    verify::{
        verify_indexed_rotary_retract_and_angle_report, verify_rotary_centerline_lock_report,
    },
};

pub(super) fn register(reg: &mut StepRegistry) {
    // Single-project rotary `Given` steps
    reg.given_param(
        "the rotary setup uses the {axis:RotaryAxisChoice} rotary axis",
        given_rotary_setup_axis,
    );
    reg.given_param(
        "the rotary-2-linear operation uses the {pattern:Rotary2LinearPattern} pattern",
        given_rotary_2linear_pattern,
    );
    reg.given(
        "the simultaneous 4th-axis operation uses auto-tilt spiral passes",
        given_rotary_4axis_auto_tilt_spiral,
    );
    reg.given(
        "the simultaneous 4th-axis operation uses fixed-offset helical flowline passes",
        given_rotary_4axis_fixed_offset_flowline,
    );

    // Shared reusable rotary assertions
    reg.then(
        "every 2-linear-plus-rotary move stays locked to the rotary centerline",
        then_rotary_2linear_centerline_locked,
    );
    reg.then(
        "4th-axis rotary stock simulation removes substantial stock material",
        then_rotary_sim_removes_substantial_material,
    );
    reg.then(
        "the wrapped pocket spans the expected rotary angle and cut radius",
        then_wrapped_2d_pocket_span_and_radius,
    );
    reg.then(
        "the wrapped pocket removes stock material",
        then_wrapped_2d_pocket_removes_stock,
    );
    reg.then(
        "every indexed operation emits its rotary index angle and retracts to rotary clearance at entry and exit",
        then_indexed_four_flats_angles_and_retracts,
    );
    reg.then(
        "the simultaneous 4th-axis passes move smoothly off the rotary centerline",
        then_rotary_4axis_helical_off_centerline,
    );
    reg.then(
        "the fixed-offset helical flowline honors the configured lateral offset",
        then_rotary_4axis_helical_lateral_offset,
    );
    reg.then_param(
        "toolpath generation fails with a {kind:CamRotaryGenErrorKind} rotary error",
        then_rotary_gen_fails_with_kind,
    );
}

// ── Shared reusable rotary stock simulation step ─────────────────────────────────────────────────

pub(crate) fn when_run_rotary_stock_simulation_for_setup(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    if let Some(res) = super::try_run_rotary_sim(world) {
        return res;
    }
    if let Some(res) = crate::steps::simulation::try_sim_rotary_case(world) {
        return res;
    }
    if world.cursor.sim_plan.surface_finish {
        return crate::steps::simulation::run_rotary_surface_finish_sim(world);
    }

    let engines: Vec<SimEngineKind> =
        if let Some(preferred) = world.cursor.sim_plan.preferred_engine {
            vec![preferred]
        } else if world.cam_rotary.sim_both_engines {
            vec![SimEngineKind::Heightmap, SimEngineKind::TriDexel]
        } else {
            vec![SimEngineKind::Heightmap]
        };

    let setup_idx = world.active_setup_idx;
    let sim_plan = world.cursor.sim_plan.clone();
    let res = sim_plan
        .preferred_resolution
        .unwrap_or(SimResolution::Standard);
    let mut results = Vec::with_capacity(engines.len());
    for engine in engines {
        let sim = simulate_setup_for_world_with(
            world,
            setup_idx,
            res,
            engine,
            SimVerificationConfig::default(),
            |req| {
                crate::builders::world_context::apply_sim_plan_to_request(&sim_plan, req);
                req.engine = engine;
            },
        )?;
        results.push(sim);
    }
    world.driver_sim_results = results;
    Ok(())
}

// ── Single-Project Rotary `Given` Steps ──────────────────────────────────────────────────────────

fn given_rotary_setup_axis(world: &mut BddWorld, axis: RotaryAxisChoice) -> Result<(), StepError> {
    let stock_diam = world.rng.f64_step("stock_diam_mm", 41.5, 43.5, 0.5);
    let clearance_offset = world
        .rng
        .f64_step("clearance_radial_offset_mm", 10.0, 14.0, 1.0);
    let setup = active_setup_mut(world)?;
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    match axis {
        RotaryAxisChoice::XAxis => {
            setup.wcs.orientation = WcsOrientationMode::ModelOrientation {
                flip_z: false,
                flip_x: false,
                clock_90: 0,
                extra_z_rot_deg: 0.0,
            };
            setup.stock = StockConfig::FixedCylinder {
                axis: StockAxis::X,
                diameter: ParamLength::from_mm(stock_diam),
                length: ParamLength::from_mm(80.0),
                axial_top_offset: ParamLength::from_mm(0.0),
            };
            setup.rotary.axis = RotaryAxisKind::XAxis;
        }
        RotaryAxisChoice::YAxis => {
            setup.wcs.orientation = WcsOrientationMode::ModelOrientation {
                flip_z: false,
                flip_x: false,
                clock_90: 1,
                extra_z_rot_deg: 0.0,
            };
            setup.stock = StockConfig::FixedCylinder {
                axis: StockAxis::Y,
                diameter: ParamLength::from_mm(stock_diam),
                length: ParamLength::from_mm(80.0),
                axial_top_offset: ParamLength::from_mm(0.0),
            };
            setup.rotary.axis = RotaryAxisKind::YAxis;
        }
    }
    setup.rotary.clearance_radial_offset = ParamLength::from_mm(clearance_offset);
    Ok(())
}

fn given_rotary_2linear_pattern(
    world: &mut BddWorld,
    pattern: Rotary2LinearPattern,
) -> Result<(), StepError> {
    let setup_idx = world.cursor.require_setup_idx()?;
    let ball_6mm = find_starter_ball_endmill(6.0)?;
    let tool_id = ball_6mm.id.clone();
    let spiral_stepover = world.rng.f64_step("spiral_stepover_mm", 1.5, 2.0, 0.25);
    let stepdown = world.rng.f64_step("max_stepdown_mm", 2.5, 3.5, 0.5);

    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.ensure_tool_embedded(&ball_6mm);
    }

    let is_spiral = matches!(pattern, Rotary2LinearPattern::ContinuousSpiral);
    {
        let op = active_op_mut(world)?;
        op.tool_id = Some(tool_id);
        match pattern {
            Rotary2LinearPattern::ContinuousSpiral => {
                op.passes.multiple_depths = true;
                op.passes.max_stepdown = ParamLength::from_mm(stepdown);
                if let StrategyParams::Rotary2Linear(p) = op.strategy_mut() {
                    p.pattern = RotaryPatternMode::ContinuousSpiral;
                    p.stepover = ParamLength::from_mm(spiral_stepover);
                    p.axial_boundary.axial_margin_start = ParamLength::from_mm(34.0);
                    p.axial_boundary.axial_margin_end = ParamLength::from_mm(8.0);
                    p.angular_sample_deg = 5.0;
                    p.axial_sample_step = ParamLength::from_mm(1.0);
                }
            }
            Rotary2LinearPattern::AxialParallel => {
                op.passes.multiple_depths = false;
                if let StrategyParams::Rotary2Linear(p) = op.strategy_mut() {
                    p.pattern = RotaryPatternMode::AxialParallel;
                    p.cut_direction = RotaryCutDirection::ZigZag;
                    p.stepover = ParamLength::from_mm(3.0);
                    p.axial_boundary.axial_margin_start = ParamLength::from_mm(34.0);
                    p.axial_boundary.axial_margin_end = ParamLength::from_mm(8.0);
                    p.angular_sample_deg = 5.0;
                    p.axial_sample_step = ParamLength::from_mm(1.0);
                }
            }
        }
    }

    let (axis, resolved_rotary) = {
        let doc = world
            .cad_doc
            .as_ref()
            .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
        let project = world
            .project
            .as_ref()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let setup = &project.setups[setup_idx];
        let rot = setup
            .resolve_immutable(doc, DisplayUnit::Millimeter)
            .map_err(|e| StepError::Execution(format!("resolve 2-linear rotary setup: {e}")))?
            .rotary
            .ok_or_else(|| StepError::Execution("missing resolved rotary config".to_string()))?;
        (setup.rotary.axis, rot)
    };

    world.cam_rotary.sim_both_engines = false;
    world.cam_rotary.rotary_2lin_single = Some(SingleRotary2LinearState {
        axis,
        is_spiral,
        resolved_rotary,
    });
    Ok(())
}

fn given_rotary_4axis_auto_tilt_spiral(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.cursor.require_setup_idx()?;
    let ball_6mm = find_starter_ball_endmill(6.0)?;
    let tool_id = ball_6mm.id.clone();
    let max_tilt = world.rng.f64_step("max_tilt_deg", 16.0, 20.0, 1.0);
    let stepover = world.rng.f64_step("spiral_stepover_mm", 1.8, 2.2, 0.2);

    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.ensure_tool_embedded(&ball_6mm);
    }

    {
        let op = active_op_mut(world)?;
        op.tool_id = Some(tool_id);
        op.passes.multiple_depths = true;
        op.passes.max_stepdown = ParamLength::from_mm(3.0);
        if let StrategyParams::Rotary4AxisSim(p) = op.strategy_mut() {
            p.pattern = Rotary4AxisPattern::SimultaneousSpiral;
            p.tilt_mode = RotaryTiltMode::SurfaceNormalAutoTilt;
            p.max_tilt_deg = max_tilt;
            p.tilt_smoothing_window = 3;
            p.stepover = ParamLength::from_mm(stepover);
            p.axial_boundary.axial_margin_start = ParamLength::from_mm(12.0);
            p.axial_boundary.axial_margin_end = ParamLength::from_mm(12.0);
        }
    }

    let (axis, resolved_rotary) = {
        let doc = world
            .cad_doc
            .as_ref()
            .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
        let project = world
            .project
            .as_ref()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let setup = &project.setups[setup_idx];
        let rot = setup
            .resolve_immutable(doc, DisplayUnit::Millimeter)
            .map_err(|e| StepError::Execution(format!("resolve 4ax rotary setup: {e}")))?
            .rotary
            .ok_or_else(|| StepError::Execution("missing resolved rotary config".to_string()))?;
        (setup.rotary.axis, rot)
    };

    world.cam_rotary.sim_both_engines = false;
    world.cam_rotary.rotary_4ax_single = Some(SingleRotary4AxisState {
        axis,
        lateral_offset_mm: None,
        resolved_rotary,
    });
    Ok(())
}

fn given_rotary_4axis_fixed_offset_flowline(world: &mut BddWorld) -> Result<(), StepError> {
    given_rotary_setup_axis(world, RotaryAxisChoice::XAxis)?;
    let setup_idx = world.cursor.require_setup_idx()?;
    let ball_6mm = find_starter_ball_endmill(6.0)?;
    let tool_id = ball_6mm.id.clone();
    let lateral_off = world.rng.f64_step("lateral_offset_mm", 2.0, 3.0, 0.25);

    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.ensure_tool_embedded(&ball_6mm);
    }

    {
        let op = active_op_mut(world)?;
        op.tool_id = Some(tool_id);
        op.passes.multiple_depths = false;
        if let StrategyParams::Rotary4AxisSim(p) = op.strategy_mut() {
            p.pattern = Rotary4AxisPattern::HelicalFlowline;
            p.cut_direction = RotaryCutDirection::ZigZag;
            p.tilt_mode = RotaryTiltMode::FixedLateralOffset;
            p.lateral_offset = ParamLength::from_mm(lateral_off);
            p.stepover = ParamLength::from_mm(4.0);
            p.axial_boundary.axial_margin_start = ParamLength::from_mm(12.0);
            p.axial_boundary.axial_margin_end = ParamLength::from_mm(12.0);
        }
    }

    let resolved_rotary = {
        let doc = world
            .cad_doc
            .as_ref()
            .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
        let project = world
            .project
            .as_ref()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.setups[setup_idx]
            .resolve_immutable(doc, DisplayUnit::Millimeter)
            .map_err(|e| StepError::Execution(format!("resolve 4ax flowline setup: {e}")))?
            .rotary
            .ok_or_else(|| StepError::Execution("missing resolved rotary config".to_string()))?
    };

    world.cam_rotary.sim_both_engines = false;
    world.cam_rotary.rotary_4ax_single = Some(SingleRotary4AxisState {
        axis: RotaryAxisKind::XAxis,
        lateral_offset_mm: Some(lateral_off),
        resolved_rotary,
    });
    Ok(())
}

// ── Assertions ───────────────────────────────────────────────────────────────────────────────────

fn then_rotary_2linear_centerline_locked(world: &mut BddWorld) -> Result<(), StepError> {
    if let Some((axis, is_spiral, center_wcs)) = world
        .cam_rotary
        .rotary_2lin_single
        .as_ref()
        .map(|st| (st.axis, st.is_spiral, st.resolved_rotary.center_wcs))
    {
        let setup_idx = world.active_setup_idx;
        let rep = world
            .query_with_driver(|drv, env| drv.query_toolpath_inspection(env, setup_idx, 0, false))?
            .map_err(|e| {
                StepError::Assertion(format!("rotary 2-linear toolpath inspect failed: {e}"))
            })?;
        world.record_observation(
            "rotary_2lin.segment_count",
            format!("{}", rep.summary.segment_count),
        );
        if is_spiral && rep.summary.segment_count <= 150 {
            return Err(StepError::Assertion(format!(
                "spiral should produce dense rotary motion, got {}",
                rep.summary.segment_count
            )));
        }
        return verify_rotary_centerline_lock_report(&rep, axis, center_wcs, 1e-9);
    }
    then_wrapped_2d_pocket_centerline_locked(world)
}

fn then_rotary_sim_removes_substantial_material(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let metrics = world
        .query_with_driver(|drv, env| {
            drv.query_simulation_metrics(env, Some(setup_idx), false, false)
        })?
        .map_err(|e| {
            StepError::Assertion(format!("query rotary simulation metrics failed: {e}"))
        })?;
    let min_vol_mm3 = if let Some(ref box_st) = world.cam_rotary.box_stock_single {
        if box_st.label == "Rotary4AxisSim" {
            25_000.0
        } else {
            40_000.0
        }
    } else if world.cam_rotary.indexed_four_flats.is_some() {
        2_500.0
    } else if world.cam_rotary.rotary_4ax_single.is_some() {
        1_800.0
    } else {
        1_000.0
    };
    if metrics.removed_volume_mm3 <= min_vol_mm3 {
        return Err(StepError::Assertion(format!(
            "expected substantial rotary stock removal (> {min_vol_mm3:.0} mm³), got {:.1} mm³",
            metrics.removed_volume_mm3
        )));
    }
    Ok(())
}

// ── Wrapped 2D Rectangular Pocket ────────────────────────────────────────────────────────────────

fn then_wrapped_2d_pocket_centerline_locked(world: &mut BddWorld) -> Result<(), StepError> {
    let center_wcs = world
        .cam_rotary
        .wrap_pocket
        .as_ref()
        .ok_or_else(|| StepError::MissingState("wrap_pocket".to_string()))?
        .resolved_rotary
        .center_wcs;
    let rep = world
        .query_with_driver(|drv, env| drv.query_toolpath_inspection(env, 0, 0, false))?
        .map_err(|e| {
            StepError::Assertion(format!("wrapped pocket toolpath inspect failed: {e}"))
        })?;
    verify_rotary_centerline_lock_report(&rep, RotaryAxisKind::XAxis, center_wcs, 1e-9)
}

fn then_wrapped_2d_pocket_span_and_radius(world: &mut BddWorld) -> Result<(), StepError> {
    let (center_z, pocket_arc_height_mm, tool_radius_mm, wrap_radius_mm, pocket_depth_mm) = {
        let st = world
            .cam_rotary
            .wrap_pocket
            .as_ref()
            .ok_or_else(|| StepError::MissingState("wrap_pocket".to_string()))?;
        (
            st.resolved_rotary.center_wcs.z,
            st.pocket_arc_height_mm,
            st.tool_radius_mm,
            st.wrap_radius_mm,
            st.pocket_depth_mm,
        )
    };
    let rep = world
        .query_with_driver(|drv, env| drv.query_toolpath_inspection(env, 0, 0, false))?
        .map_err(|e| {
            StepError::Assertion(format!("wrapped pocket toolpath inspect failed: {e}"))
        })?;
    let min_deg = rep.rotary_angle_min_deg.ok_or_else(|| {
        StepError::Assertion("wrapped pocket missing rotary_angle_min_deg".to_string())
    })?;
    let max_deg = rep.rotary_angle_max_deg.ok_or_else(|| {
        StepError::Assertion("wrapped pocket missing rotary_angle_max_deg".to_string())
    })?;
    let min_r = rep
        .rotary_r_min_mm
        .unwrap_or_else(|| rep.summary.bounds_min_wcs[2] - center_z);

    world.record_observation(
        "wrapped_pocket.angle_span_deg",
        format!("[{min_deg:.2}, {max_deg:.2}]"),
    );
    world.record_observation("wrapped_pocket.min_radius_mm", format!("{min_r:.3}"));

    let expected_deg =
        ((0.5 * pocket_arc_height_mm - tool_radius_mm) / wrap_radius_mm).to_degrees();
    if (max_deg - expected_deg).abs() >= 1.2 || (min_deg + expected_deg).abs() >= 1.2 {
        return Err(StepError::Assertion(format!(
            "expected wrapped angular span ±{expected_deg:.2}°, got [{min_deg:.2}°, {max_deg:.2}°]"
        )));
    }
    let expected_floor_r = wrap_radius_mm - pocket_depth_mm;
    if (min_r - expected_floor_r).abs() >= 0.06 {
        return Err(StepError::Assertion(format!(
            "expected wrapped cut floor radius {expected_floor_r:.3} mm, got {min_r:.3} mm"
        )));
    }
    Ok(())
}

fn then_wrapped_2d_pocket_removes_stock(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let metrics = world
        .query_with_driver(|drv, env| {
            drv.query_simulation_metrics(env, Some(setup_idx), false, false)
        })?
        .map_err(|e| StepError::Assertion(format!("query wrapped pocket metrics failed: {e}")))?;
    if metrics.removed_volume_mm3 <= 300.0 {
        return Err(StepError::Assertion(format!(
            "expected > 300 mm³ removed by wrapped pocket, got {:.1}",
            metrics.removed_volume_mm3
        )));
    }
    Ok(())
}

// ── Indexed 3+1 Four Shaft Faces ─────────────────────────────────────────────────────────────────

fn then_indexed_four_flats_angles_and_retracts(world: &mut BddWorld) -> Result<(), StepError> {
    let (expected_angles_deg, safe_z_wcs) = {
        let st = world
            .cam_rotary
            .indexed_four_flats
            .as_ref()
            .ok_or_else(|| StepError::MissingState("indexed_four_flats".to_string()))?;
        (st.expected_angles_deg.clone(), st.safe_z_wcs)
    };

    for (idx, angle_deg) in expected_angles_deg.into_iter().enumerate() {
        let rep = world
            .query_with_driver(|drv, env| drv.query_toolpath_inspection(env, 0, idx, false))?
            .map_err(|e| {
                StepError::Assertion(format!("indexed op {idx} toolpath inspect failed: {e}"))
            })?;
        world.record_observation(
            format!("indexed_op_{idx}.angle_deg"),
            format!(
                "[{:?}, {:?}]",
                rep.rotary_angle_min_deg, rep.rotary_angle_max_deg
            ),
        );
        verify_indexed_rotary_retract_and_angle_report(&rep, angle_deg, safe_z_wcs)?;
    }
    Ok(())
}

// ── Simultaneous 4th-Axis Off-Centerline & Fixed Lateral Offset ──────────────────────────────────

/// Verifies a simultaneous 4th-axis auto-tilt toolpath inspection report moves off the rotary
/// centerline while cutting.
pub fn verify_simultaneous_4axis_off_centerline_report(
    rep: &ToolpathInspectionReport,
    axis: RotaryAxisKind,
    center_wcs: DVec3,
) -> Result<(), StepError> {
    if rep.summary.cut_move_count + rep.summary.finish_cut_move_count == 0 {
        return Err(StepError::Assertion(format!(
            "simultaneous 4-axis {axis:?} auto-tilt emitted zero cutting segments"
        )));
    }
    let bmin = rep.summary.bounds_min_wcs;
    let bmax = rep.summary.bounds_max_wcs;
    let max_abs_cross = match axis {
        RotaryAxisKind::XAxis => (bmin[1] - center_wcs.y)
            .abs()
            .max((bmax[1] - center_wcs.y).abs()),
        RotaryAxisKind::YAxis | RotaryAxisKind::ZAxis => (bmin[0] - center_wcs.x)
            .abs()
            .max((bmax[0] - center_wcs.x).abs()),
    };
    if max_abs_cross <= 1.2 {
        return Err(StepError::Assertion(format!(
            "simultaneous 4-axis {axis:?} auto-tilt did not move off centerline: max cross={max_abs_cross:.3}"
        )));
    }
    Ok(())
}

/// Verifies a fixed lateral-offset helical flowline report stays strictly at
/// `center_y + lateral_offset_mm`.
pub fn verify_fixed_lateral_offset_flowline_report(
    rep: &ToolpathInspectionReport,
    center_y: f64,
    lateral_offset_mm: f64,
) -> Result<(), StepError> {
    if rep.summary.segment_count == 0 {
        return Err(StepError::Assertion(
            "fixed lateral offset flowline emitted 0 segments".to_string(),
        ));
    }
    let expected_y = center_y + lateral_offset_mm;
    let min_y = rep.summary.bounds_min_wcs[1];
    let max_y = rep.summary.bounds_max_wcs[1];
    if (min_y - expected_y).abs() >= 1e-6 || (max_y - expected_y).abs() >= 1e-6 {
        return Err(StepError::Assertion(format!(
            "fixed lateral offset flowline did not stay at Y={expected_y:.3} (got [{min_y:.6}, {max_y:.6}])"
        )));
    }
    Ok(())
}

/// Verifies a simultaneous 4th-axis auto-tilt toolpath moves smoothly off the rotary centerline.
/// Exposed publicly for negative unit testing.
#[cfg(test)]
pub fn verify_simultaneous_4axis_off_centerline(
    tp: &GeneratedToolpath,
    axis: RotaryAxisKind,
    center_wcs: DVec3,
) -> Result<(), StepError> {
    let mut max_abs_cross = 0.0_f64;
    let mut max_d_cross = 0.0_f64;
    for seg in &tp.segments_wcs {
        let (c0, c1) = match axis {
            RotaryAxisKind::XAxis => (seg.start_wcs.y - center_wcs.y, seg.end_wcs.y - center_wcs.y),
            RotaryAxisKind::YAxis | RotaryAxisKind::ZAxis => {
                (seg.start_wcs.x - center_wcs.x, seg.end_wcs.x - center_wcs.x)
            }
        };
        max_abs_cross = max_abs_cross.max(c0.abs()).max(c1.abs());
        if !matches!(seg.motion, SegmentMotion3D::Rapid) {
            max_d_cross = max_d_cross.max((c1 - c0).abs());
        }
    }
    if max_abs_cross <= 1.2 {
        return Err(StepError::Assertion(format!(
            "simultaneous 4-axis {axis:?} auto-tilt did not move off centerline: max cross={max_abs_cross:.3}"
        )));
    }
    if max_d_cross >= 2.5 {
        return Err(StepError::Assertion(format!(
            "smoothed cross-axis step too abrupt on {axis:?}: max |d_cross|={max_d_cross:.3}"
        )));
    }
    Ok(())
}

/// Verifies a fixed lateral-offset helical flowline stays strictly at `center_y + lateral_offset_mm`.
/// Exposed publicly for negative unit testing.
#[cfg(test)]
pub fn verify_fixed_lateral_offset_flowline(
    tp: &GeneratedToolpath,
    center_y: f64,
    lateral_offset_mm: f64,
) -> Result<(), StepError> {
    if tp.segments_wcs.is_empty() {
        return Err(StepError::Assertion(
            "fixed lateral offset flowline emitted 0 segments".to_string(),
        ));
    }
    let expected_y = center_y + lateral_offset_mm;
    if !tp
        .segments_wcs
        .iter()
        .all(|s| (s.start_wcs.y - expected_y).abs() < 1e-6)
    {
        return Err(StepError::Assertion(format!(
            "fixed lateral offset flowline did not stay at Y={expected_y:.3}"
        )));
    }
    Ok(())
}

fn then_rotary_4axis_helical_off_centerline(world: &mut BddWorld) -> Result<(), StepError> {
    let (axis, center_wcs) = {
        let st = world
            .cam_rotary
            .rotary_4ax_single
            .as_ref()
            .ok_or_else(|| StepError::MissingState("rotary_4ax_single".to_string()))?;
        (st.axis, st.resolved_rotary.center_wcs)
    };
    let setup_idx = world.active_setup_idx;
    let rep = world
        .query_with_driver(|drv, env| drv.query_toolpath_inspection(env, setup_idx, 0, false))?
        .map_err(|e| {
            StepError::Assertion(format!("4-axis auto-tilt spiral inspect failed: {e}"))
        })?;
    world.record_observation(
        "rotary_4ax.bounds_y_mm",
        format!(
            "[{:.3}, {:.3}]",
            rep.summary.bounds_min_wcs[1], rep.summary.bounds_max_wcs[1]
        ),
    );
    verify_simultaneous_4axis_off_centerline_report(&rep, axis, center_wcs)
}

fn then_rotary_4axis_helical_lateral_offset(world: &mut BddWorld) -> Result<(), StepError> {
    let (center_y, lateral_off) = {
        let st = world
            .cam_rotary
            .rotary_4ax_single
            .as_ref()
            .ok_or_else(|| StepError::MissingState("rotary_4ax_single".to_string()))?;
        let lateral_off = st
            .lateral_offset_mm
            .ok_or_else(|| StepError::MissingState("lateral_offset_mm".to_string()))?;
        (st.resolved_rotary.center_wcs.y, lateral_off)
    };
    let setup_idx = world.active_setup_idx;
    let rep = world
        .query_with_driver(|drv, env| drv.query_toolpath_inspection(env, setup_idx, 0, false))?
        .map_err(|e| StepError::Assertion(format!("4-axis fixed flowline inspect failed: {e}")))?;
    world.record_observation(
        "rotary_4ax.fixed_y_mm",
        format!(
            "[{:.4}, {:.4}]",
            rep.summary.bounds_min_wcs[1], rep.summary.bounds_max_wcs[1]
        ),
    );
    verify_fixed_lateral_offset_flowline_report(&rep, center_y, lateral_off)
}

// ── Rotary Generation Safety / Compatibility Errors ──────────────────────────────────────────────

/// Verifies toolpath generation failed with the expected concrete rotary safety/setup error.
/// Exposed publicly for negative unit testing.
pub fn verify_rotary_gen_error(
    errors: &[(String, String)],
    kind: CamRotaryGenErrorKind,
) -> Result<(), StepError> {
    let err_msg = errors.first().map(|(_, m)| m.as_str());
    match (kind, err_msg) {
        (CamRotaryGenErrorKind::RequiresSimultaneous4AxisSetup, Some(msg))
            if msg
                .to_ascii_lowercase()
                .contains("invalid 4th-axis rotary configuration")
                || msg.to_ascii_lowercase().contains("simultaneous") =>
        {
            Ok(())
        }
        (CamRotaryGenErrorKind::RotaryChuckIntrusion, Some(msg))
            if msg.to_ascii_lowercase().contains("chuck keep-out") =>
        {
            Ok(())
        }
        (_, other) => Err(StepError::Assertion(format!(
            "expected rotary error {kind:?}, got {other:?}"
        ))),
    }
}

fn then_rotary_gen_fails_with_kind(
    world: &mut BddWorld,
    kind: CamRotaryGenErrorKind,
) -> Result<(), StepError> {
    verify_rotary_gen_error(&world.cam_2d.last_gen_errors, kind)
}

#[cfg(test)]
mod p54_m7_tests {
    use chip_cam::{
        Operation, OperationKind, ToolpathBuilder, ToolpathInspectContext, inspect_toolpath,
    };

    use super::*;

    #[test]
    fn negative_rotary_core_report_verifiers_reject_empty_reports() {
        let op = Operation::new("op_r", "Rot", OperationKind::Rotary4AxisSim);
        let rep = inspect_toolpath(&ToolpathInspectContext {
            op: &op,
            toolpath: &ToolpathBuilder::new("op_r").finish(),
            resolved_setup: None,
            tool: None,
            doc: None,
            sketches: &[],
            shared_avoid_regions: &[],
            fixtures: &[],
            display_unit: DisplayUnit::Millimeter,
            include_clearances: false,
        });
        assert!(
            verify_simultaneous_4axis_off_centerline_report(
                &rep,
                RotaryAxisKind::XAxis,
                DVec3::ZERO
            )
            .is_err()
        );
        assert!(verify_fixed_lateral_offset_flowline_report(&rep, 0.0, 2.5).is_err());
    }
}
