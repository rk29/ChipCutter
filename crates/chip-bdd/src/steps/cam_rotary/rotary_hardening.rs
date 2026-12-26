//! Single-project 4th-axis rotary hardening BDD steps across all 4 drivers:
//! - Box-stock rotary roughing from circumscribed corner radius + stock-aware skipping,
//! - Off-axis / eccentric simultaneous 4-axis finishing reaching undersides in Tri-Dexel,
//! - Rotary Machinability Advisor radial depth + preceding-op allowance + cycle-time parity,
//! - Off-axis polar centerline-void warning + part-window vs. holding-stub metrology.

use chip_cad::{MeshImportOptions, encode_binary_stl, load_mesh_cad_document};
use chip_cam::{
    AxisAnchor, BoxAnchor27, HeightReference, HeightSpec, MachinabilitySeverity, MotionRole,
    Operation, OperationKind, Rotary4AxisPattern, RotaryAxialBoundaryMode, RotaryAxisKind,
    RotaryDriveMode, RotaryPatternMode, RotaryTiltMode, Setup, StockAxis, StockConfig,
    StrategyParams, ToolpathBuilder, ToolpathInspectionReport, WcsOriginMode,
};
#[cfg(test)]
use chip_cam::{GeneratedToolpath, toolpath::SegmentMotion3D};
use chip_machines::builtin_carvera_air_machine;
use chip_math::{DVec3, ParamLength};
use chip_project::{ModelEntry, ToolpathCache, compute_sha256_hex};
use chip_sim::{SimEngineKind, SimIssueKind, SimResolution, SimSeverity, SimVerificationConfig};
use chip_stock::StockErrorReport;
use chip_tools::{ALUMINUM_6061_T6_ID, ProjectMaterialSelection, Tool};

use crate::{
    builders::{
        geometry::push_x_cylinder_tris,
        tools::{ball_endmill, find_starter_ball_endmill, find_starter_flat_endmill, flat_endmill},
        world_context::{active_op_mut, active_setup_mut},
    },
    driver::{DriverRayProbeResult, DriverSimSetupRequest},
    registry::{StepError, StepRegistry},
    steps::{cam_3d::MachinabilityAdvisorState, common::simulate_setup_for_world_with},
    world::BddWorld,
};

use super::state::{
    EccentricPolarVoidState, SingleBoxStockRotaryState, StubbedShaftMetrologyState,
};

pub(super) fn register(reg: &mut StepRegistry) {
    // Single-project `Given` steps
    reg.given(
        "the box-stock rotary operation uses circumscribed multi-depth spiral roughing",
        given_box_stock_circumscribed_spiral,
    );
    reg.given(
        "the rotary setup has a roughing operation followed by a finishing operation",
        given_rotary_advisor_preceded_rough_and_finish,
    );
    reg.given(
        "the rotary setup has an unroughed single-depth finishing operation",
        given_rotary_advisor_unroughed_finish,
    );
    reg.given(
        "the rotary-2-linear operation uses coarse multi-depth spiral passes for cycle-time parity",
        given_rotary_cycle_time_parity_op,
    );
    reg.given(
        "the eccentric shaft setup is configured for polar versus volumetric void inspection",
        given_eccentric_polar_void_setup,
    );
    reg.given(
        "the stubbed shaft setup is configured for chuck-stub metrology separation",
        given_stubbed_shaft_metrology_setup,
    );

    // `Then` steps
    reg.then(
        "the first roughing cut starts within one stepdown of the circumscribed corner radius with stock-aware turn skipping and bounded plunges",
        then_box_stock_rotary_passes_safe,
    );
    reg.then(
        "the simultaneous 4-axis finish pass dips below centerline with lateral reach",
        then_offaxis_eccentric_reaches_underside,
    );
    reg.then(
        "volumetric rotary stock simulation confirms gouges within tolerance and clean eccentric undersides",
        then_offaxis_eccentric_sim_clean,
    );
    reg.then(
        "fixing the unroughed rotary finishing pass enables multiple depths and resolves critical findings",
        then_rotary_advisor_unroughed_fixed,
    );
    reg.then(
        "the generated rotary cycle time matches simulated cycle time within ten percent",
        then_rotary_cycle_time_parity_ok,
    );
    reg.then(
        "polar rotary simulation emits a non-critical centerline-void warning recommending volumetric simulation",
        then_polar_emits_centerline_void_warning,
    );
    reg.then(
        "volumetric rotary simulation emits no centerline-void warning",
        then_volumetric_emits_no_centerline_void_warning,
    );
    reg.then(
        "stubbed-shaft rotary metrology separates holding-stub volume from part surface accuracy",
        then_stubbed_shaft_metrology_separates_stub,
    );
}

fn make_flat_3175_tool(id: &str, tool_number: u32) -> Tool {
    flat_endmill(id, tool_number, 3.175)
        .name("3.175mm Flat Endmill")
        .flutes(3)
        .flute_length(24.0)
        .stickout(30.0)
        .overall_length(50.0)
        .build()
}

fn make_ball_3175_tool(id: &str, tool_number: u32) -> Tool {
    ball_endmill(id, tool_number, 3.175)
        .name("3.175mm Ball Endmill")
        .flutes(2)
        .flute_length(24.0)
        .stickout(30.0)
        .overall_length(50.0)
        .build()
}

fn configure_box_stub_setup(setup: &mut Setup, y_pad_pos: f64, y_pad_neg: f64, z_pad: f64) {
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27 {
            x: AxisAnchor::Min,
            y: AxisAnchor::Center,
            z: AxisAnchor::Center,
        },
    };
    setup.stock = StockConfig::RelativeBox {
        side_neg_x: ParamLength::from_mm(8.0),
        side_pos_x: ParamLength::from_mm(0.0),
        side_pos_y: ParamLength::from_mm(y_pad_pos),
        side_neg_y: ParamLength::from_mm(y_pad_neg),
        symmetric_xy: false,
        top_offset_z: ParamLength::from_mm(z_pad),
        bottom_offset_z: ParamLength::from_mm(z_pad),
        sheet_thickness_z: ParamLength::from_mm(12.0),
        round_increment_mm: None,
    };
    setup.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    setup.rotary.axis = RotaryAxisKind::XAxis;
    setup.rotary.chuck_length = ParamLength::from_mm(20.0);
    setup.rotary.chuck_diameter = ParamLength::from_mm(65.0);
}

// ── Toolpath metric helpers ──────────────────────────────────────────────────────────────────────

#[cfg(test)]
fn measure_rotary_tp_metrics(tp: &GeneratedToolpath) -> (f64, f64, usize) {
    let mut first_cut_z: Option<f64> = None;
    let mut total_deg = 0.0_f64;
    let mut plunges = 0usize;
    for seg in &tp.segments_wcs {
        total_deg += (seg.end_rotary_deg - seg.start_rotary_deg).abs();
        if let SegmentMotion3D::Linear { role, .. } = seg.motion {
            if role == MotionRole::Plunge {
                plunges += 1;
            }
            if matches!(role, MotionRole::Cut | MotionRole::FinishCut) && first_cut_z.is_none() {
                first_cut_z = Some(seg.start_wcs.z.min(seg.end_wcs.z));
            }
        }
    }
    (first_cut_z.unwrap_or(0.0), total_deg / 360.0, plunges)
}

fn underside_excess_from_z_ray(probe: &DriverRayProbeResult, cz: f64, r: f64) -> f64 {
    if cz > 0.0 {
        let z_expected = cz - r;
        let z_min = probe
            .spans
            .iter()
            .filter(|s| s.exit_wcs[2] > z_expected - 4.0 && s.entry_wcs[2] < cz + r)
            .map(|s| s.entry_wcs[2])
            .fold(f64::INFINITY, f64::min);
        if z_min.is_finite() {
            (z_expected - z_min).max(0.0)
        } else {
            0.0
        }
    } else {
        let z_expected = cz + r;
        let z_max = probe
            .spans
            .iter()
            .filter(|s| s.entry_wcs[2] < z_expected + 4.0 && s.exit_wcs[2] > cz - r)
            .map(|s| s.exit_wcs[2])
            .fold(f64::NEG_INFINITY, f64::max);
        if z_max.is_finite() {
            (z_max - z_expected).max(0.0)
        } else {
            0.0
        }
    }
}

// ── Box-stock rotary roughing (single op per outline row) ────────────────────────────────────────

fn given_box_stock_circumscribed_spiral(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let op_kind = world
        .project
        .as_ref()
        .and_then(|p| p.setups.get(setup_idx))
        .and_then(|s| s.operations.get(op_idx))
        .map(|o| o.kind)
        .ok_or_else(|| StepError::MissingState("active box rotary op".to_string()))?;

    let tool = make_flat_3175_tool("t_flat_box_rot", 1);
    let tool_id = tool.id.clone();
    let max_stepdown = world.rng.f64_step("box_stepdown_mm", 1.8, 2.2, 0.2);
    let stepover = world.rng.f64_step("box_stepover_mm", 2.0, 2.4, 0.2);
    let r_stock = 20.0_f64.hypot(20.0);

    {
        let setup = active_setup_mut(world)?;
        setup.wcs.origin = WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27::VOLUMETRIC_CENTER,
        };
        setup.stock = StockConfig::FixedBox {
            width_x: ParamLength::from_mm(60.0),
            depth_y: ParamLength::from_mm(40.0),
            height_z: ParamLength::from_mm(40.0),
            xy_align: chip_cam::FixedBoxXyAlign::CenterXy,
            z_align: chip_cam::FixedBoxZAlign::CenterZ,
        };
        setup.rotary.mode = match op_kind {
            OperationKind::Rotary2Linear => RotaryDriveMode::TwoLinearPlusRotary,
            _ => RotaryDriveMode::Simultaneous4Axis,
        };
        setup.rotary.axis = RotaryAxisKind::XAxis;
        setup.rotary.clearance_radial_offset = ParamLength::from_mm(10.0);
    }
    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.ensure_tool_embedded(&tool);
    }

    let label = {
        let op = active_op_mut(world)?;
        op.tool_id = Some(tool_id);
        op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
        op.heights.bottom = HeightSpec::new(HeightReference::WcsOrigin, 0.0);
        op.passes.multiple_depths = true;
        op.passes.max_stepdown = ParamLength::from_mm(max_stepdown);
        op.passes.even_stepdowns = false;
        match op.strategy_mut() {
            StrategyParams::Rotary2Linear(p) => {
                p.pattern = RotaryPatternMode::ContinuousSpiral;
                p.axial_boundary.axial_boundary_mode = RotaryAxialBoundaryMode::ModelBounds;
                p.use_cusp_height = false;
                p.stepover = ParamLength::from_mm(stepover);
                p.smoothing_tolerance = ParamLength::from_mm(0.008);
                "Rotary2Linear".to_string()
            }
            StrategyParams::Rotary4AxisSim(p) => {
                p.pattern = Rotary4AxisPattern::SimultaneousSpiral;
                p.tilt_mode = RotaryTiltMode::SurfaceNormalAutoTilt;
                p.max_tilt_deg = 12.0;
                p.axial_boundary.axial_boundary_mode = RotaryAxialBoundaryMode::ModelBounds;
                p.use_cusp_height = false;
                p.stepover = ParamLength::from_mm(stepover);
                p.smoothing_tolerance = ParamLength::from_mm(0.008);
                "Rotary4AxisSim".to_string()
            }
            other => {
                return Err(StepError::InvalidParameter(format!(
                    "box-stock rotary roughing requires rotary-2-linear or rotary-4-axis-sim, got {other:?}"
                )));
            }
        }
    };

    world.cam_rotary.box_stock_single = Some(SingleBoxStockRotaryState {
        label,
        r_stock_mm: r_stock,
        max_stepdown_mm: max_stepdown,
        stepover_mm: stepover,
    });
    Ok(())
}

/// Verifies box-stock rotary roughing starts within 1 stepdown of `r_stock_mm`, applies
/// stock-aware turn skipping, and avoids excessive per-revolution plunges via
/// [`ToolpathInspectionReport`].
pub fn verify_box_stock_rotary_report(
    label: &str,
    rep: &ToolpathInspectionReport,
    r_stock_mm: f64,
    max_stepdown_mm: f64,
    stepover_mm: f64,
) -> Result<(), StepError> {
    if rep.summary.cut_move_count + rep.summary.finish_cut_move_count == 0 {
        return Err(StepError::Assertion(format!(
            "{label}: produced zero cutting moves"
        )));
    }
    let first_z = rep.cutting_bounds_max_wcs[2];
    let turns = rep.rotary_angular_span_deg / 360.0;
    let plunges = rep.summary.plunge_move_count;
    let min_first_z = r_stock_mm - max_stepdown_mm - 0.05;
    if first_z < min_first_z || first_z > r_stock_mm + 0.05 {
        return Err(StepError::Assertion(format!(
            "{label}: first_cut_z={first_z:.3} mm must start within 1 stepdown ({max_stepdown_mm:.2} mm) of R_stock={r_stock_mm:.3} mm"
        )));
    }
    let naive_turns = (r_stock_mm / max_stepdown_mm).ceil() * ((52.0 / stepover_mm).ceil() + 2.0);
    if turns > naive_turns * 0.65 {
        return Err(StepError::Assertion(format!(
            "{label}: expected stock-aware skipping to cut turns below {:.1}, got {turns:.1}",
            naive_turns * 0.65
        )));
    }
    if plunges >= 100 {
        return Err(StepError::Assertion(format!(
            "{label}: expected bounded plunges (< 100, no per-revolution thrashing), got {plunges}"
        )));
    }
    Ok(())
}

/// Verifies box-stock rotary roughing starts within 1 stepdown of `r_stock_mm`, applies
/// stock-aware turn skipping, and avoids excessive per-revolution plunges.
/// Exposed publicly for negative unit testing.
#[cfg(test)]
pub fn verify_box_stock_rotary_metrics(
    label: &str,
    tp: &GeneratedToolpath,
    r_stock_mm: f64,
    max_stepdown_mm: f64,
    stepover_mm: f64,
) -> Result<(), StepError> {
    let (first_z, turns, plunges) = measure_rotary_tp_metrics(tp);
    let min_first_z = r_stock_mm - max_stepdown_mm - 0.05;
    if first_z < min_first_z || first_z > r_stock_mm + 0.05 {
        return Err(StepError::Assertion(format!(
            "{label}: first_cut_z={first_z:.3} mm must start within 1 stepdown ({max_stepdown_mm:.2} mm) of R_stock={r_stock_mm:.3} mm"
        )));
    }
    let naive_turns = (r_stock_mm / max_stepdown_mm).ceil() * ((52.0 / stepover_mm).ceil() + 2.0);
    if turns > naive_turns * 0.65 {
        return Err(StepError::Assertion(format!(
            "{label}: expected stock-aware skipping to cut turns below {:.1}, got {turns:.1}",
            naive_turns * 0.65
        )));
    }
    if plunges >= 100 {
        return Err(StepError::Assertion(format!(
            "{label}: expected bounded plunges (< 100, no per-revolution thrashing), got {plunges}"
        )));
    }
    Ok(())
}

fn then_box_stock_rotary_passes_safe(world: &mut BddWorld) -> Result<(), StepError> {
    let (label, r_stock_mm, max_stepdown_mm, stepover_mm) = {
        let st = world
            .cam_rotary
            .box_stock_single
            .as_ref()
            .ok_or_else(|| StepError::MissingState("box_stock_single".to_string()))?;
        (
            st.label.clone(),
            st.r_stock_mm,
            st.max_stepdown_mm,
            st.stepover_mm,
        )
    };
    let setup_idx = world.active_setup_idx;
    let rep = world
        .query_with_driver(|drv, env| drv.query_toolpath_inspection(env, setup_idx, 0, false))?
        .map_err(|e| StepError::Assertion(format!("{label}: toolpath inspection failed: {e}")))?;
    world.record_observation(
        "box_stock_rotary.first_z_turns_plunges",
        format!(
            "z={:.3} mm, turns={:.1}, plunges={}",
            rep.cutting_bounds_max_wcs[2],
            rep.rotary_angular_span_deg / 360.0,
            rep.summary.plunge_move_count
        ),
    );
    verify_box_stock_rotary_report(&label, &rep, r_stock_mm, max_stepdown_mm, stepover_mm)
}

// ── Off-axis eccentric simultaneous 4-axis finishing ─────────────────────────────────────────────

pub(super) fn when_sim_offaxis_eccentric(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let sim = simulate_setup_for_world_with(
        world,
        setup_idx,
        SimResolution::Standard,
        SimEngineKind::TriDexel,
        SimVerificationConfig::default(),
        |_req| {},
    )?;
    world.driver_sim_results = vec![sim];
    Ok(())
}

fn then_offaxis_eccentric_reaches_underside(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let rep = world
        .query_with_driver(|drv, env| drv.query_toolpath_inspection(env, setup_idx, 1, false))?
        .map_err(|e| {
            StepError::Assertion(format!("op_ecc_finish toolpath inspection failed: {e}"))
        })?;
    let min_finish_z = rep.summary.bounds_min_wcs[2];
    let max_abs_finish_y = rep.summary.bounds_min_wcs[1]
        .abs()
        .max(rep.summary.bounds_max_wcs[1].abs());
    world.record_observation(
        "eccentric_finish.min_z_max_y_mm",
        format!("min_z={min_finish_z:.3}, max_abs_y={max_abs_finish_y:.3}"),
    );

    if min_finish_z >= -1.0 {
        return Err(StepError::Assertion(format!(
            "ball-nose finish pass must dip below centerline (< -1.0 mm), got {min_finish_z:.3} mm"
        )));
    }
    if max_abs_finish_y <= 2.0 {
        return Err(StepError::Assertion(format!(
            "ball-nose finish pass must shift laterally (> 2.0 mm), got {max_abs_finish_y:.3} mm"
        )));
    }
    Ok(())
}

fn then_offaxis_eccentric_sim_clean(world: &mut BddWorld) -> Result<(), StepError> {
    if world.cam_rotary.rotary_offaxis_reach.is_none() {
        return Err(StepError::MissingState("rotary_offaxis_reach".to_string()));
    }
    let setup_idx = world.active_setup_idx;
    let metrics = world
        .query_with_driver(|drv, env| {
            drv.query_simulation_metrics(env, Some(setup_idx), false, false)
        })?
        .map_err(|e| {
            StepError::Assertion(format!("eccentric query_simulation_metrics failed: {e}"))
        })?;
    let err_rep = metrics.error_report.as_ref().ok_or_else(|| {
        StepError::Assertion("eccentric Tri-Dexel missing error_report".to_string())
    })?;
    let max_gouge_mm = err_rep.max_gouge_mm;
    if max_gouge_mm > 0.05 {
        return Err(StepError::Assertion(format!(
            "eccentric crankshaft max_gouge {max_gouge_mm:.4} mm exceeded 0.05 mm"
        )));
    }

    for (label, origin_wcs, cz, r) in [
        ("crankpin underside", [34.0, 0.0, -25.0], 10.0, 7.5),
        ("left journal underside", [13.0, 0.0, -25.0], -10.0, 7.5),
        ("right journal underside", [55.0, 0.0, -25.0], -10.0, 7.5),
    ] {
        let rep = world
            .query_with_driver(|drv, env| {
                drv.probe_simulated_stock(
                    env,
                    setup_idx,
                    crate::driver::p54_types::StockCaliperProbe::Ray {
                        origin_wcs,
                        dir_wcs: [0.0, 0.0, 1.0],
                    },
                )
            })?
            .map_err(|e| StepError::Assertion(format!("{label} caliper ray failed: {e}")))?;
        let crate::driver::p54_types::StockCaliperReport::Ray(ray) = rep else {
            return Err(StepError::Assertion(
                "expected StockCaliperReport::Ray".into(),
            ));
        };
        let probe = crate::driver::p54_types::stock_ray_report_to_driver_probe(&ray);
        let excess = underside_excess_from_z_ray(&probe, cz, r);
        if excess > 0.10 {
            return Err(StepError::Assertion(format!(
                "{label} excess {excess:.3} mm exceeded 0.10 mm"
            )));
        }
    }
    Ok(())
}

// ── Rotary Machinability Advisor (single project on `world.cam_3d.advisor`) & Cycle Parity ───────

fn configure_rotary_advisor_setup(
    world: &mut BddWorld,
    include_roughing: bool,
) -> Result<(), StepError> {
    let machine = builtin_carvera_air_machine();
    let flat_tool = make_flat_3175_tool("t_flat_adv_rot", 1);
    let ball_tool = make_ball_3175_tool("t_ball_adv_rot", 2);
    let stock_diam = world.rng.f64_step("adv_rot_diam_mm", 36.0, 40.0, 2.0);

    let mut op_rough = Operation::new("op_adv_rough", "Rotary Rough", OperationKind::Rotary2Linear);
    op_rough.tool_id = Some(flat_tool.id.clone());
    op_rough.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_rough.heights.bottom = HeightSpec::new(HeightReference::WcsOrigin, 0.0);
    op_rough.passes.multiple_depths = true;
    op_rough.passes.max_stepdown = ParamLength::from_mm(0.45);
    op_rough.passes.stock_to_leave_radial = ParamLength::from_mm(0.35);
    op_rough.passes.stock_to_leave_axial = ParamLength::from_mm(0.35);
    op_rough.feed_overrides.spindle_rpm = Some(12_000.0);
    op_rough.feed_overrides.cutting_feed_mm_min = Some(500.0);
    if let StrategyParams::Rotary2Linear(p) = op_rough.strategy_mut() {
        p.stepover = ParamLength::from_mm(1.0);
        p.use_cusp_height = false;
    }

    let mut op_finish = Operation::new(
        "op_adv_finish",
        "Rotary Finish",
        OperationKind::Rotary4AxisSim,
    );
    op_finish.tool_id = Some(ball_tool.id.clone());
    op_finish.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_finish.heights.bottom = HeightSpec::new(HeightReference::WcsOrigin, 0.0);
    op_finish.passes.multiple_depths = false;
    op_finish.feed_overrides.spindle_rpm = Some(12_000.0);
    op_finish.feed_overrides.cutting_feed_mm_min = Some(600.0);
    if let StrategyParams::Rotary4AxisSim(p) = op_finish.strategy_mut() {
        p.stepover = ParamLength::from_mm(0.6);
        p.use_cusp_height = false;
    }

    {
        let setup = active_setup_mut(world)?;
        setup.wcs.origin = WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27::VOLUMETRIC_CENTER,
        };
        setup.stock = StockConfig::FixedCylinder {
            axis: StockAxis::X,
            diameter: ParamLength::from_mm(stock_diam),
            length: ParamLength::from_mm(80.0),
            axial_top_offset: ParamLength::from_mm(0.0),
        };
        setup.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
        setup.rotary.axis = RotaryAxisKind::XAxis;
        setup.rotary.clearance_radial_offset = ParamLength::from_mm(10.0);
        setup.operations = if include_roughing {
            vec![op_rough, op_finish]
        } else {
            vec![op_finish]
        };
    }
    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.machine_id = Some(machine.id.clone());
        project.workpiece_material = Some(ProjectMaterialSelection::builtin(ALUMINUM_6061_T6_ID));
        project.tools = if include_roughing {
            vec![flat_tool, ball_tool]
        } else {
            vec![ball_tool]
        };
    }

    world.keepout_reach.advisor_use_model = true;
    world.keepout_reach.advisor_require_ok_severity = false;
    world.keepout_reach.advisor_require_zero_warnings = false;
    world.cam_3d.advisor = Some(MachinabilityAdvisorState {
        machine,
        initial_report: None,
        applied_fix_kind: None,
        applied_fix: None,
        after_fix_report: None,
        apply_all_fixes: !include_roughing,
        initial_setup_report: None,
        after_setup_report: None,
    });
    Ok(())
}

fn given_rotary_advisor_preceded_rough_and_finish(world: &mut BddWorld) -> Result<(), StepError> {
    configure_rotary_advisor_setup(world, true)
}

fn given_rotary_advisor_unroughed_finish(world: &mut BddWorld) -> Result<(), StepError> {
    configure_rotary_advisor_setup(world, false)
}

fn given_rotary_cycle_time_parity_op(world: &mut BddWorld) -> Result<(), StepError> {
    let ball_6 = find_starter_ball_endmill(6.0)?;
    let ball_6_id = ball_6.id.clone();
    let parity_stepover = world.rng.f64_step("parity_stepover_mm", 4.0, 5.0, 0.5);
    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.ensure_tool_embedded(&ball_6);
    }
    {
        let op = active_op_mut(world)?;
        op.tool_id = Some(ball_6_id);
        op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
        op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
        op.passes.multiple_depths = true;
        op.passes.max_stepdown = ParamLength::from_mm(4.0);
        if let StrategyParams::Rotary2Linear(p) = op.strategy_mut() {
            p.stepover = ParamLength::from_mm(parity_stepover);
            p.use_cusp_height = false;
        }
    }
    world.cam_rotary.sim_both_engines = false;
    Ok(())
}

fn then_rotary_advisor_unroughed_fixed(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .advisor
        .as_ref()
        .ok_or_else(|| StepError::MissingState("advisor".to_string()))?;
    let rep_before = st
        .initial_setup_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("initial_setup_report".to_string()))?;
    let rep_after = st
        .after_setup_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("after_setup_report".to_string()))?;
    let multi_depths_after = world
        .project
        .as_ref()
        .and_then(|p| p.setups.get(world.active_setup_idx))
        .and_then(|s| s.operations.first())
        .is_some_and(|op| op.passes.multiple_depths);

    if rep_before.severity != MachinabilitySeverity::Critical {
        return Err(StepError::Assertion(format!(
            "unroughed single-depth rotary finish expected Critical severity before fix, got {:?}",
            rep_before.severity
        )));
    }
    if !multi_depths_after {
        return Err(StepError::Assertion(
            "applying MachinabilityFix::SetMaxStepdown on single-depth rotary op must enable multiple_depths = true"
                .to_string(),
        ));
    }
    if rep_after.critical_count != 0 {
        return Err(StepError::Assertion(format!(
            "expected 0 Critical findings after applying rotary advisor fix, got {}",
            rep_after.critical_count
        )));
    }
    Ok(())
}

fn then_rotary_cycle_time_parity_ok(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let tp_rep = world
        .query_with_driver(|drv, env| drv.query_toolpath_inspection(env, setup_idx, 0, false))?
        .map_err(|e| StepError::Assertion(format!("op_rot_par toolpath inspect failed: {e}")))?;
    let sim_rep = world
        .query_with_driver(|drv, env| {
            drv.query_simulation_metrics(env, Some(setup_idx), false, false)
        })?
        .map_err(|e| StepError::Assertion(format!("op_rot_par sim metrics failed: {e}")))?;
    let est_time_sec = tp_rep.summary.total_est_time_sec;
    let sim_time_sec = sim_rep.total_time_sec;
    world.record_observation(
        "rotary_cycle_time.est_vs_sim_sec",
        format!("est={est_time_sec:.2}s, sim={sim_time_sec:.2}s"),
    );

    if est_time_sec <= 5.0 || sim_time_sec <= 5.0 {
        return Err(StepError::Assertion(format!(
            "expected non-trivial rotary cycle time (> 5s), got est={est_time_sec:.2}s sim={sim_time_sec:.2}s"
        )));
    }
    let rel_err = (est_time_sec - sim_time_sec).abs() / sim_time_sec.max(1e-6);
    if rel_err > 0.10 {
        return Err(StepError::Assertion(format!(
            "generated rotary est ({est_time_sec:.2}s) diverged from simulated ({sim_time_sec:.2}s) by {:.1}% (must be <= 10%)",
            rel_err * 100.0
        )));
    }
    Ok(())
}

// ── Eccentric Polar Centerline-Void Warning (single project) ─────────────────────────────────────

fn given_eccentric_polar_void_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let pin_y = world
        .cursor
        .model_features
        .as_ref()
        .and_then(|f| f.eccentric_pin_y_mm)
        .unwrap_or(10.0);
    let flat_6 = find_starter_flat_endmill(5.5, 6.5)?;
    let tool_id = flat_6.id.clone();

    let y_max = (0.5 * pin_y + 11.0).max(pin_y + 5.0);
    let y_min = (-8.0_f64).min(0.5 * pin_y - 11.0);
    {
        let setup = active_setup_mut(world)?;
        configure_box_stub_setup(setup, (20.0 - y_max).max(1.0), (20.0 + y_min).max(1.0), 9.0);
    }
    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.ensure_tool_embedded(&flat_6);
    }
    let op_id = {
        let op = active_op_mut(world)?;
        op.id = "op_air".to_string();
        op.name = "Rotary Air Check".to_string();
        op.tool_id = Some(tool_id);
        op.feed_overrides.spindle_rpm = Some(12_000.0);
        op.id.clone()
    };

    let mut b_air = ToolpathBuilder::new(&op_id);
    b_air.rotary_rapid_to(DVec3::new(30.0, 0.0, 35.0), 0.0);
    b_air.rotary_linear_to(
        DVec3::new(40.0, 0.0, 35.0),
        90.0,
        800.0,
        35.0,
        MotionRole::Cut,
    );
    let air_tp = b_air.finish();

    world.cam_rotary.eccentric_polar_void = Some(EccentricPolarVoidState {
        air_tp,
        polar_has_void_warn: false,
        polar_warn_mentions_tridexel: false,
        td_eccentric_has_void_warn: false,
    });
    Ok(())
}

pub(super) fn when_run_polar_void_sim(world: &mut BddWorld) -> Result<(), StepError> {
    let mut st = world
        .cam_rotary
        .eccentric_polar_void
        .take()
        .ok_or_else(|| StepError::MissingState("eccentric_polar_void".to_string()))?;
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let model_ref = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let empty_cache = ToolpathCache::new(4);
    let cl = vec![("op_air".to_string(), st.air_tp.clone())];

    let mut req = DriverSimSetupRequest::new(
        project,
        world.active_setup_idx,
        doc,
        world.cad_revision,
        &empty_cache,
        model_ref,
        SimResolution::Standard,
        SimEngineKind::Heightmap,
        SimVerificationConfig::default(),
    );
    req.cl_override = Some(&cl);
    let sim = world.driver.simulate_setup(req)?;
    if let Some(d) = sim
        .diagnostics
        .iter()
        .find(|d| d.kind == SimIssueKind::PolarRotaryCenterlineVoid)
    {
        st.polar_has_void_warn = d.severity == SimSeverity::Warning;
        st.polar_warn_mentions_tridexel = d.message.contains("Tri-Dexel");
    }
    world.mark_driver_exercised();
    world.driver_sim_results = vec![sim];
    world.cam_rotary.eccentric_polar_void = Some(st);
    Ok(())
}

pub(super) fn when_run_volumetric_void_sim(world: &mut BddWorld) -> Result<(), StepError> {
    let mut st = world
        .cam_rotary
        .eccentric_polar_void
        .take()
        .ok_or_else(|| StepError::MissingState("eccentric_polar_void".to_string()))?;
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let model_ref = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let empty_cache = ToolpathCache::new(4);
    let cl = vec![("op_air".to_string(), st.air_tp.clone())];

    let mut req = DriverSimSetupRequest::new(
        project,
        world.active_setup_idx,
        doc,
        world.cad_revision,
        &empty_cache,
        model_ref,
        SimResolution::Standard,
        SimEngineKind::TriDexel,
        SimVerificationConfig::default(),
    );
    req.cl_override = Some(&cl);
    let sim = world.driver.simulate_setup(req)?;
    st.td_eccentric_has_void_warn = sim
        .diagnostics
        .iter()
        .any(|d| d.kind == SimIssueKind::PolarRotaryCenterlineVoid);
    world.mark_driver_exercised();
    world.driver_sim_results.push(sim);
    world.cam_rotary.eccentric_polar_void = Some(st);
    Ok(())
}

pub fn verify_polar_emits_centerline_void_warning(
    polar_has_void_warn: bool,
    polar_warn_mentions_tridexel: bool,
) -> Result<(), StepError> {
    if !polar_has_void_warn || !polar_warn_mentions_tridexel {
        return Err(StepError::Assertion(
            "polar simulation on eccentric part must emit PolarRotaryCenterlineVoid warning recommending Tri-Dexel"
                .to_string(),
        ));
    }
    Ok(())
}

pub fn verify_volumetric_emits_no_centerline_void_warning(
    td_eccentric_has_void_warn: bool,
) -> Result<(), StepError> {
    if td_eccentric_has_void_warn {
        return Err(StepError::Assertion(
            "Tri-Dexel on eccentric part expected no polar centerline-void warning".to_string(),
        ));
    }
    Ok(())
}

/// Verifies polar rotary sim emits a non-critical `PolarRotaryCenterlineVoid` warning recommending
/// Tri-Dexel while volumetric Tri-Dexel sim emits none. Exposed publicly for negative unit tests.
#[cfg(test)]
pub fn verify_polar_void_vs_volumetric_warning(
    polar_has_void_warn: bool,
    polar_warn_mentions_tridexel: bool,
    td_eccentric_has_void_warn: bool,
) -> Result<(), StepError> {
    verify_polar_emits_centerline_void_warning(polar_has_void_warn, polar_warn_mentions_tridexel)?;
    verify_volumetric_emits_no_centerline_void_warning(td_eccentric_has_void_warn)
}

fn then_polar_emits_centerline_void_warning(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_rotary
        .eccentric_polar_void
        .as_ref()
        .ok_or_else(|| StepError::MissingState("eccentric_polar_void".to_string()))?;
    verify_polar_emits_centerline_void_warning(
        st.polar_has_void_warn,
        st.polar_warn_mentions_tridexel,
    )
}

fn then_volumetric_emits_no_centerline_void_warning(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_rotary
        .eccentric_polar_void
        .as_ref()
        .ok_or_else(|| StepError::MissingState("eccentric_polar_void".to_string()))?;
    verify_volumetric_emits_no_centerline_void_warning(st.td_eccentric_has_void_warn)
}

// ── Stubbed-Shaft Holding-Stub vs Part-Window Metrology (single project) ─────────────────────────

fn given_stubbed_shaft_metrology_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let flat_6 = find_starter_flat_endmill(5.5, 6.5)?;
    let tool_id = flat_6.id.clone();
    let stub_r = world.rng.f64_step("stub_shaft_r_mm", 11.5, 12.5, 0.5);

    let mut stub_tris = Vec::new();
    push_x_cylinder_tris(&mut stub_tris, 8.0, 60.0, 0.0, 0.0, stub_r, 64);
    let stub_stl = encode_binary_stl("bdd_stub_shaft", &stub_tris);
    let stub_doc =
        load_mesh_cad_document("stub_shaft.stl", &stub_stl, &MeshImportOptions::default())
            .map_err(|e| StepError::Execution(format!("load stub_shaft: {e}")))?;
    let sha = compute_sha256_hex(&stub_stl);
    world.set_primary_model_bytes("stub_shaft.stl", stub_stl);
    world.cad_doc = Some(stub_doc);

    let pad = 20.0 - stub_r;
    {
        let setup = active_setup_mut(world)?;
        configure_box_stub_setup(setup, pad, pad, pad);
    }
    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.models = vec![ModelEntry::new("model_stub_shaft", "stub_shaft.stl", &sha)];
        project.ensure_tool_embedded(&flat_6);
    }
    let op_id = {
        let op = active_op_mut(world)?;
        op.id = "op_turn".to_string();
        op.name = "Rotary Turn Part".to_string();
        op.tool_id = Some(tool_id);
        op.feed_overrides.spindle_rpm = Some(12_000.0);
        op.id.clone()
    };

    let mut b_turn = ToolpathBuilder::new(&op_id);
    b_turn.rotary_rapid_to(DVec3::new(11.0, 0.0, 32.0), 0.0);
    let mut cur_deg = 0.0_f64;
    for &z in &[24.0, 18.0, stub_r] {
        b_turn.rotary_linear_to(DVec3::new(11.0, 0.0, z), cur_deg, 600.0, z, MotionRole::Cut);
        cur_deg += 360.0;
        b_turn.rotary_linear_to(
            DVec3::new(11.0, 0.0, z),
            cur_deg,
            1200.0,
            z,
            MotionRole::Cut,
        );
        let n_revs = 18usize;
        for rev in 0..n_revs {
            let x_next = 11.0 + 52.0 * ((rev + 1) as f64 / n_revs as f64);
            cur_deg += 360.0;
            b_turn.rotary_linear_to(
                DVec3::new(x_next, 0.0, z),
                cur_deg,
                1200.0,
                z,
                MotionRole::Cut,
            );
        }
        cur_deg += 360.0;
        b_turn.rotary_linear_to(
            DVec3::new(63.0, 0.0, z),
            cur_deg,
            1200.0,
            z,
            MotionRole::Cut,
        );
        b_turn.rotary_rapid_to(DVec3::new(63.0, 0.0, 32.0), cur_deg);
        b_turn.rotary_rapid_to(DVec3::new(11.0, 0.0, 32.0), cur_deg);
    }
    let turn_tp = b_turn.finish();

    world.cam_rotary.stubbed_shaft_metrology = Some(StubbedShaftMetrologyState {
        turn_tp,
        stub_cyl_report: None,
        stub_td_report: None,
    });
    Ok(())
}

fn run_stubbed_metrology_sim(world: &mut BddWorld, engine: SimEngineKind) -> Result<(), StepError> {
    let mut st = world
        .cam_rotary
        .stubbed_shaft_metrology
        .take()
        .ok_or_else(|| StepError::MissingState("stubbed_shaft_metrology".to_string()))?;
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let model_ref = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let empty_cache = ToolpathCache::new(4);
    let cl = vec![("op_turn".to_string(), st.turn_tp.clone())];

    let mut req = DriverSimSetupRequest::new(
        project,
        world.active_setup_idx,
        doc,
        world.cad_revision,
        &empty_cache,
        model_ref,
        SimResolution::Standard,
        engine,
        SimVerificationConfig::default(),
    );
    req.cl_override = Some(&cl);
    req.tolerance_mm = Some(0.05);
    let sim = world.driver.simulate_setup(req)?;
    match engine {
        SimEngineKind::Heightmap => {
            st.stub_cyl_report = sim.error_report.clone();
            world.driver_sim_results = vec![sim];
        }
        _ => {
            st.stub_td_report = sim.error_report.clone();
            world.driver_sim_results.push(sim);
        }
    }
    world.mark_driver_exercised();
    world.cam_rotary.stubbed_shaft_metrology = Some(st);
    Ok(())
}

pub(super) fn when_run_stubbed_polar_sim(world: &mut BddWorld) -> Result<(), StepError> {
    run_stubbed_metrology_sim(world, SimEngineKind::Heightmap)
}

pub(super) fn when_run_stubbed_volumetric_sim(world: &mut BddWorld) -> Result<(), StepError> {
    run_stubbed_metrology_sim(world, SimEngineKind::TriDexel)
}

/// Verifies stubbed-shaft rotary metrology separates the ~12,800 mm³ chuck holding stub from
/// machined part surface accuracy (`part_excess_volume_mm3 <= 1,500`, `in_tolerance >= 85%`).
/// Exposed publicly for negative unit testing.
pub fn verify_stubbed_shaft_metrology(
    cyl_report: Option<&StockErrorReport>,
    td_report: Option<&StockErrorReport>,
) -> Result<(), StepError> {
    for (label, rep_opt) in [("Cylindrical", cyl_report), ("Tri-Dexel", td_report)] {
        let rep = rep_opt
            .ok_or_else(|| StepError::Assertion(format!("{label}: missing StockErrorReport")))?;
        let stub_vol = rep.holding_stub_volume_mm3.ok_or_else(|| {
            StepError::Assertion(format!("{label}: missing holding_stub_volume_mm3"))
        })?;
        let part_ex = rep.part_excess_volume_mm3.ok_or_else(|| {
            StepError::Assertion(format!("{label}: missing part_excess_volume_mm3"))
        })?;
        if (stub_vol - 12_800.0).abs() > 1_200.0 {
            return Err(StepError::Assertion(format!(
                "{label}: expected holding_stub_volume_mm3 near 12,800 mm³, got {stub_vol:.1}"
            )));
        }
        if part_ex > 1_500.0 {
            return Err(StepError::Assertion(format!(
                "{label}: part_excess_volume_mm3 ({part_ex:.1} mm³) must exclude the 12,800 mm³ stub"
            )));
        }
        if rep.max_excess_mm >= 1.5 {
            return Err(StepError::Assertion(format!(
                "{label}: max_excess_mm ({:.3} mm) must reflect part window, not chuck stub",
                rep.max_excess_mm
            )));
        }
        if rep.in_tolerance_surface_pct < 85.0 {
            return Err(StepError::Assertion(format!(
                "{label}: in_tolerance_surface_pct ({:.1}%) must be >= 85%",
                rep.in_tolerance_surface_pct
            )));
        }
    }
    Ok(())
}

fn then_stubbed_shaft_metrology_separates_stub(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let latest_td = world
        .query_with_driver(|drv, env| {
            drv.query_simulation_metrics(env, Some(setup_idx), false, false)
        })?
        .map_err(|e| {
            StepError::Assertion(format!(
                "stubbed shaft query_simulation_metrics failed: {e}"
            ))
        })?;
    let st = world
        .cam_rotary
        .stubbed_shaft_metrology
        .as_ref()
        .ok_or_else(|| StepError::MissingState("stubbed_shaft_metrology".to_string()))?;
    verify_stubbed_shaft_metrology(
        st.stub_cyl_report.as_ref(),
        latest_td
            .error_report
            .as_ref()
            .or(st.stub_td_report.as_ref()),
    )
}

#[cfg(test)]
mod p54_m7_tests {
    use chip_cam::{ToolpathInspectContext, inspect_toolpath};
    use chip_math::DisplayUnit;

    use super::*;

    #[test]
    fn negative_box_stock_rotary_report_verifier_rejects_empty_report() {
        let op = Operation::new("op_b", "Box", OperationKind::Rotary2Linear);
        let rep = inspect_toolpath(&ToolpathInspectContext {
            op: &op,
            toolpath: &ToolpathBuilder::new("op_b").finish(),
            resolved_setup: None,
            tool: None,
            doc: None,
            sketches: &[],
            shared_avoid_regions: &[],
            fixtures: &[],
            display_unit: DisplayUnit::Millimeter,
            include_clearances: false,
        });
        assert!(verify_box_stock_rotary_report("TestBox", &rep, 28.0, 2.0, 2.0).is_err());
    }
}
