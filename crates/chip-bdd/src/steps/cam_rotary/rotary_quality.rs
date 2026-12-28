//! 4th-axis rotary quality, safety, and metrology BDD steps:
//! stepped shaft radial top ceiling, chuck keep-out guard, over-360° wrap overlap warning,
//! cusp-height finishing quality oracle, and per-operation metrology tolerance sweep.

#[cfg(test)]
use chip_cam::GeneratedToolpath;
use chip_cam::{
    BoxAnchor27, HeightReference, HeightSpec, Operation, OperationKind, OperationRotaryMode,
    Rotary4AxisPattern, Rotary4AxisSimParams, RotaryAxialBoundaryConfig, RotaryAxialBoundaryMode,
    RotaryAxisKind, RotaryDriveMode, RotaryPatternMode, RotaryTiltMode, Setup, StockAxis,
    StockConfig, StrategyParams, WcsOriginMode, WorkOffsetSlot,
};
use chip_math::ParamLength;
use chip_project::ToolpathCache;
use chip_sim::{SimEngineKind, SimResolution, SimVerificationConfig};

use crate::{
    builders::{
        geometry::make_centered_rect_sketch,
        tools::{find_starter_ball_endmill, find_starter_flat_endmill},
        world_context::{active_op_mut, active_setup_mut},
    },
    driver::DriverSimSetupRequest,
    registry::{StepError, StepRegistry},
    steps::{
        common::sketch_layer_all,
        params::{RotaryChuckEnd, RotaryChuckIntrusionMode},
    },
    world::BddWorld,
};

use super::{
    state::{RotaryZoneQualityMetrics, SingleSteppedCeilingState},
    verify::{verify_monotonic_tolerance_coverage, verify_rotary_zone_quality_metrics},
};

pub(super) fn register(reg: &mut StepRegistry) {
    // Stepped radial top ceiling (single rotary mode per outline row)
    reg.given(
        "the rotary operation compares full versus lowered outer radial top height",
        given_stepped_radial_top_ceiling_single_mode,
    );
    reg.then(
        "lowering the outer radial top height reduces roughing passes",
        then_stepped_ceiling_reduces_passes,
    );
    reg.then(
        "4th-axis rotary stock simulation stays within configured gouge tolerance",
        then_rotary_sim_within_gouge_tolerance,
    );

    // Chuck keep-out guard (single mode + chuck end per outline row)
    reg.given_param(
        "the rotary chuck is mounted on the {end:RotaryChuckEnd} end",
        given_rotary_chuck_end,
    );
    reg.given_param(
        "the rotary pocket uses {mode:RotaryChuckIntrusionMode} intruding into the rotary chuck",
        given_rotary_pocket_intruding_chuck,
    );

    // Per-op metrology & monotonic tolerance sweep
    reg.when(
        "I evaluate rotary surface metrology across tighter and looser tolerances",
        when_eval_rotary_metrology_tolerances,
    );
    reg.then(
        "rotary stock simulation reports finite per-operation surface metrology",
        then_rotary_metrology_finite_per_op,
    );
    reg.then(
        "in-tolerance surface coverage increases monotonically with looser tolerance",
        then_rotary_metrology_monotonic_coverage,
    );
}

fn then_rotary_sim_within_gouge_tolerance(world: &mut BddWorld) -> Result<(), StepError> {
    if world.cam_rotary.stepped_ceiling.is_some() {
        return then_stepped_ceiling_within_gouge_tol(world);
    }
    then_rotary_cusp_finishing_ok(world)
}

// ── Lowering outer radial top height on stepped rotary shaft (single mode per row) ───────────────

fn given_stepped_radial_top_ceiling_single_mode(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let op_kind = world
        .project
        .as_ref()
        .and_then(|p| p.setups.get(setup_idx))
        .and_then(|s| s.operations.get(op_idx))
        .map(|o| o.kind)
        .ok_or_else(|| StepError::MissingState("active rotary ceiling op".to_string()))?;

    let ball_6mm = find_starter_ball_endmill(6.0)?;
    let stock_diam = world.rng.f64_step("stock_diam_mm", 42.0, 44.0, 0.5);
    let lowered_r = world.rng.f64_step("lowered_top_radius_mm", 16.0, 17.5, 0.5);
    let stepdown = world.rng.f64_step("stepdown_mm", 1.8, 2.2, 0.2);

    let mut setup_low = Setup::new(
        "setup_ceil_low",
        "Stepped Shaft Ceiling (Lowered)",
        WorkOffsetSlot::G54,
    );
    setup_low.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup_low.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(stock_diam),
        length: ParamLength::from_mm(80.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup_low.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    setup_low.rotary.axis = RotaryAxisKind::XAxis;
    setup_low.rotary.clearance_radial_offset = ParamLength::from_mm(12.0);

    let groove_boundary = RotaryAxialBoundaryConfig {
        axial_boundary_mode: RotaryAxialBoundaryMode::ExplicitRange,
        explicit_u_start: ParamLength::from_mm(-2.0),
        explicit_u_end: ParamLength::from_mm(7.0),
        ..Default::default()
    };

    let (label, op_full) = match op_kind {
        OperationKind::Rotary2Linear => {
            let mut op = Operation::new("op_full", "2Lin Full Top", OperationKind::Rotary2Linear);
            op.tool_id = Some(ball_6mm.id.clone());
            op.passes.multiple_depths = true;
            op.passes.max_stepdown = ParamLength::from_mm(stepdown);
            op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
            if let StrategyParams::Rotary2Linear(p) = op.strategy_mut() {
                p.pattern = RotaryPatternMode::ContinuousSpiral;
                p.stepover = ParamLength::from_mm(2.0);
                p.axial_boundary = groove_boundary;
            }
            ("2-linear lowered ceiling".to_string(), op)
        }
        OperationKind::Rotary4AxisSim => {
            let mut op = Operation::new("op_full", "4Ax Full Top", OperationKind::Rotary4AxisSim);
            op.tool_id = Some(ball_6mm.id.clone());
            op.passes.multiple_depths = true;
            op.passes.max_stepdown = ParamLength::from_mm(stepdown);
            op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
            op.strategy = Some(StrategyParams::Rotary4AxisSim(Rotary4AxisSimParams {
                pattern: Rotary4AxisPattern::SimultaneousSpiral,
                tilt_mode: RotaryTiltMode::SurfaceNormalAutoTilt,
                stepover: ParamLength::from_mm(2.0),
                axial_boundary: groove_boundary,
                ..Default::default()
            }));
            ("4-axis lowered ceiling".to_string(), op)
        }
        other => {
            return Err(StepError::InvalidParameter(format!(
                "stepped radial top ceiling requires rotary-2-linear or rotary-4-axis-sim, got {other:?}"
            )));
        }
    };
    let mut op_low = op_full.clone();
    op_low.id = "op_low".to_string();
    op_low.heights.top = HeightSpec::new(HeightReference::WcsOrigin, lowered_r);

    let mut setup_full = setup_low.clone();
    setup_full.id = "setup_ceil_full".to_string();
    setup_full.name = "Stepped Shaft Ceiling (Full)".to_string();
    setup_full.wcs_slot = WorkOffsetSlot::G55;

    setup_low.operations = vec![op_low];
    setup_full.operations = vec![op_full];

    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.project_name = label.clone();
        project.ensure_tool_embedded(&ball_6mm);
        project.setups = vec![setup_low, setup_full];
    }
    world.toolpath_cache.clear();
    world.set_active_setup(0);
    world.cursor.active_op_idx = Some(0);

    world.cam_rotary.stepped_ceiling = Some(SingleSteppedCeilingState {
        label,
        low_setup_idx: 0,
        full_setup_idx: 1,
    });
    Ok(())
}

fn then_stepped_ceiling_reduces_passes(world: &mut BddWorld) -> Result<(), StepError> {
    let (label, full_setup_idx, low_setup_idx) = {
        let st = world
            .cam_rotary
            .stepped_ceiling
            .as_ref()
            .ok_or_else(|| StepError::MissingState("stepped_ceiling".to_string()))?;
        (st.label.clone(), st.full_setup_idx, st.low_setup_idx)
    };
    let rep_full = world
        .query_with_driver(|drv, env| drv.query_toolpath_inspection(env, full_setup_idx, 0, false))?
        .map_err(|e| {
            StepError::Assertion(format!("inspect stepped ceiling op_full failed: {e}"))
        })?;
    let rep_low = world
        .query_with_driver(|drv, env| drv.query_toolpath_inspection(env, low_setup_idx, 0, false))?
        .map_err(|e| StepError::Assertion(format!("inspect stepped ceiling op_low failed: {e}")))?;
    let pass_full = rep_full.summary.pass_count;
    let pass_low = rep_low.summary.pass_count;
    if pass_full == 0 || pass_low == 0 || pass_low >= pass_full {
        return Err(StepError::Assertion(format!(
            "{label}: lowered radial top did not reduce passes ({pass_low} vs {pass_full})"
        )));
    }
    Ok(())
}

fn then_stepped_ceiling_within_gouge_tol(world: &mut BddWorld) -> Result<(), StepError> {
    let (label, low_setup_idx) = {
        let st = world
            .cam_rotary
            .stepped_ceiling
            .as_ref()
            .ok_or_else(|| StepError::MissingState("stepped_ceiling".to_string()))?;
        (st.label.clone(), st.low_setup_idx)
    };
    let metrics = world
        .query_with_driver(|drv, env| {
            drv.query_simulation_metrics(env, Some(low_setup_idx), false, false)
        })?
        .map_err(|e| StepError::Assertion(format!("{label}: query_simulation_metrics: {e}")))?;
    if metrics.critical_error_count > 0 {
        return Err(StepError::Assertion(format!(
            "{label}: reported {} critical simulation error(s)",
            metrics.critical_error_count
        )));
    }
    let err_rep = metrics
        .error_report
        .as_ref()
        .ok_or_else(|| StepError::Assertion(format!("{label}: missing StockErrorReport")))?;
    let max_allowed = if metrics.stock_kind == "tri_dexel" {
        0.12
    } else {
        0.015
    };
    if err_rep.max_gouge_mm > max_allowed {
        return Err(StepError::Assertion(format!(
            "{label}: max_gouge {:.4} mm exceeded {max_allowed:.4} mm",
            err_rep.max_gouge_mm
        )));
    }
    Ok(())
}

// ── Chuck keep-out guard (single mode + chuck end per outline row) ───────────────────────────────

fn given_rotary_chuck_end(world: &mut BddWorld, end: RotaryChuckEnd) -> Result<(), StepError> {
    let chuck_len = world.rng.f64_step("chuck_length_mm", 18.0, 24.0, 2.0);
    let setup = active_setup_mut(world)?;
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(40.0),
        length: ParamLength::from_mm(80.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    setup.rotary.axis = RotaryAxisKind::XAxis;
    setup.rotary.chuck_end_positive = matches!(end, RotaryChuckEnd::PositiveU);
    setup.rotary.chuck_length = ParamLength::from_mm(chuck_len);
    setup.rotary.clearance_radial_offset = ParamLength::from_mm(10.0);
    Ok(())
}

fn given_rotary_pocket_intruding_chuck(
    world: &mut BddWorld,
    mode: RotaryChuckIntrusionMode,
) -> Result<(), StepError> {
    let setup_idx = world.cursor.require_setup_idx()?;
    let flat_6mm = find_starter_flat_endmill(5.5, 6.5)?;
    let tool_id = flat_6mm.id.clone();
    let idx_angle = world.rng.f64_step("indexed_angle_deg", 30.0, 270.0, 30.0);
    let cut_depth = world.rng.f64_step("cut_depth_mm", 1.5, 2.5, 0.5);

    let (setup_id, chuck_pos) = {
        let project = world
            .project
            .as_ref()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let s = &project.setups[setup_idx];
        (s.id.clone(), s.rotary.chuck_end_positive)
    };
    let x_center = if chuck_pos { 36.0 } else { -36.0 };
    let sk = make_centered_rect_sketch(
        "sk_chuck_hit",
        "Chuck Hit",
        &setup_id,
        x_center,
        0.0,
        14.0,
        14.0,
    );
    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.ensure_tool_embedded(&flat_6mm);
        project.sketches.push(sk);
    }

    let op = active_op_mut(world)?;
    op.tool_id = Some(tool_id);
    op.selections = vec![sketch_layer_all("sk_chuck_hit")];
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -cut_depth);
    op.rotary = match mode {
        RotaryChuckIntrusionMode::WrapCylinder => OperationRotaryMode::WrapCylinder {
            wrap_radius: ParamLength::from_mm(20.0),
            axial_offset: ParamLength::from_mm(0.0),
            angle_offset_deg: 0.0,
        },
        RotaryChuckIntrusionMode::Indexed3Plus1 => OperationRotaryMode::Indexed3Plus1 {
            angle_deg: idx_angle,
        },
    };
    world.cam_2d.last_gen_errors.clear();
    Ok(())
}

// ── WrapCylinder > 360° overlap warning ──────────────────────────────────────────────────────────

/// Verifies a wrapped-contour toolpath emitted a full-circumference (`360°`) overlap warning.
/// Exposed publicly for negative unit testing.
#[cfg(test)]
pub fn verify_wrap_over_360_warning(tp: &GeneratedToolpath) -> Result<(), StepError> {
    if !tp.warnings.iter().any(|w| w.contains("360°")) {
        return Err(StepError::Assertion(format!(
            "expected full-circumference (360°) overlap warning, got: {:?}",
            tp.warnings
        )));
    }
    Ok(())
}

pub(crate) fn then_wrap_over_360_warns(world: &mut BddWorld) -> Result<(), StepError> {
    let summary = world
        .query_with_driver(|drv, env| drv.query_toolpath_summary(env, 0, Some(0)))?
        .map_err(|e| StepError::Assertion(format!("wrap 360 toolpath summary failed: {e}")))?;
    let op_sum = summary.operations.first().ok_or_else(|| {
        StepError::Assertion("wrap 360 toolpath summary returned 0 operations".to_string())
    })?;
    let has_warn = op_sum.warnings.iter().any(|w| {
        let l = w.to_ascii_lowercase();
        (l.contains("360") || l.contains("circumference")) && l.contains("overlap")
    });
    if !has_warn {
        return Err(StepError::Assertion(format!(
            "expected full-circumference (360°) overlap warning, got: {:?}",
            op_sum.warnings
        )));
    }
    Ok(())
}

// ── Rotary finishing with cusp-height control quality oracle ─────────────────────────────────────

fn query_rotary_cusp_zone_metrics(
    world: &mut BddWorld,
    setup_idx: usize,
    zones: Vec<chip_stock::RotaryUZoneSpec>,
    tolerance_mm: f64,
    label: &str,
) -> Result<RotaryZoneQualityMetrics, StepError> {
    let sim_metrics = world
        .query_with_driver(|drv, env| {
            drv.query_simulation_metrics(env, Some(setup_idx), false, false)
        })?
        .map_err(|e| StepError::Assertion(format!("{label} query_simulation_metrics: {e}")))?;
    let rep = world
        .query_with_driver(|drv, env| {
            drv.probe_simulated_stock(
                env,
                setup_idx,
                crate::driver::p54_types::StockCaliperProbe::RotaryUZones {
                    zones,
                    tolerance_mm,
                },
            )
        })?
        .map_err(|e| StepError::Assertion(format!("{label} rotary U-zone probe failed: {e}")))?;
    let crate::driver::p54_types::StockCaliperReport::RotaryUZones(rz) = rep else {
        return Err(StepError::Assertion(format!(
            "expected StockCaliperReport::RotaryUZones for {label}"
        )));
    };
    let crit_summary = sim_metrics
        .diagnostics
        .iter()
        .map(|d| format!("{:?}/{:?}: {}", d.severity, d.kind, d.message))
        .collect::<Vec<_>>()
        .join("; ");
    Ok(RotaryZoneQualityMetrics {
        critical_count: sim_metrics.critical_error_count,
        critical_summary: crit_summary,
        sample_count: rz.sample_count,
        rms_mm: rz.rms_mm,
        signed_bias_mm: rz.signed_bias_mm,
        max_gouge_mm: rz.max_gouge_mm,
        in_tol_pct: rz.in_tol_pct,
    })
}

fn then_rotary_cusp_finishing_ok(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_4ax_idx, setup_2lin_idx, gouge_tol_mm) = {
        let st = world
            .cam_rotary
            .rotary_cusp_quality
            .as_ref()
            .ok_or_else(|| StepError::MissingState("rotary_cusp_quality".to_string()))?;
        (st.setup_4ax_idx, st.setup_2lin_idx, st.gouge_tol_mm)
    };
    let m4 = query_rotary_cusp_zone_metrics(
        world,
        setup_4ax_idx,
        vec![chip_stock::RotaryUZoneSpec {
            u_min_mm: -27.5,
            u_max_mm: 27.5,
        }],
        gouge_tol_mm,
        "4ax",
    )?;
    let m2 = query_rotary_cusp_zone_metrics(
        world,
        setup_2lin_idx,
        vec![
            chip_stock::RotaryUZoneSpec {
                u_min_mm: 0.0,
                u_max_mm: 5.0,
            },
            chip_stock::RotaryUZoneSpec {
                u_min_mm: 14.0,
                u_max_mm: 26.0,
            },
        ],
        gouge_tol_mm,
        "2lin",
    )?;

    verify_rotary_zone_quality_metrics(
        "Simultaneous 4-axis cusp finish",
        &m4,
        0.08,
        0.03,
        gouge_tol_mm,
        85.0,
    )?;
    verify_rotary_zone_quality_metrics(
        "2-linear-plus-rotary cusp finish",
        &m2,
        0.05,
        0.02,
        gouge_tol_mm,
        90.0,
    )?;
    Ok(())
}

// ── Rotary stock simulation per-op metrology & monotonic tolerance sweep ─────────────────────────

fn when_eval_rotary_metrology_tolerances(world: &mut BddWorld) -> Result<(), StepError> {
    let mut st = world
        .cam_rotary
        .rotary_metrology
        .take()
        .ok_or_else(|| StepError::MissingState("rotary_metrology".to_string()))?;

    let full_opt = world.sim_result_at(0);
    if let Some(full) = full_opt {
        st.tight_report = full.compute_error_report_at_tolerance(st.tight_tol_mm);
        st.loose_report = full.compute_error_report_at_tolerance(st.loose_tol_mm);
    } else {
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
        let empty_cache = ToolpathCache::new(4);
        let cl_override = world.cursor.sim_plan.cl_override.as_deref();

        let mut req_tight = DriverSimSetupRequest::new(
            project,
            0,
            cad_doc,
            world.cad_revision,
            &empty_cache,
            model_ref,
            SimResolution::Standard,
            SimEngineKind::TriDexel,
            SimVerificationConfig::default(),
        );
        req_tight.tolerance_mm = Some(st.tight_tol_mm);
        req_tight.cl_override = cl_override;
        st.tight_report = world.driver.simulate_setup(req_tight)?.error_report;

        let mut req_loose = DriverSimSetupRequest::new(
            project,
            0,
            cad_doc,
            world.cad_revision,
            &empty_cache,
            model_ref,
            SimResolution::Standard,
            SimEngineKind::TriDexel,
            SimVerificationConfig::default(),
        );
        req_loose.tolerance_mm = Some(st.loose_tol_mm);
        req_loose.cl_override = cl_override;
        st.loose_report = world.driver.simulate_setup(req_loose)?.error_report;
        world.mark_driver_exercised();
    }
    world.cam_rotary.rotary_metrology = Some(st);
    Ok(())
}

fn then_rotary_metrology_finite_per_op(world: &mut BddWorld) -> Result<(), StepError> {
    let op_name = world
        .cam_rotary
        .rotary_metrology
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rotary_metrology".to_string()))?
        .op_name
        .clone();
    let metrics = world
        .query_with_driver(|drv, env| drv.query_simulation_metrics(env, Some(0), false, false))?
        .map_err(|e| StepError::Assertion(format!("rotary metrology query failed: {e}")))?;
    let rep = metrics
        .error_report
        .as_ref()
        .ok_or_else(|| StepError::Assertion("missing rotary error_report".to_string()))?;

    if rep.target_volume_mm3 <= 10_000.0
        || rep.sample_count <= 1_000
        || !rep.rms_error_mm.is_finite()
        || rep.rms_error_mm < 0.0
        || rep.total_error_volume_mm3 <= 0.0
    {
        return Err(StepError::Assertion(format!(
            "invalid rotary metrology summary: target_vol={:.1}, samples={}, rms={:.4}, err_vol={:.1}",
            rep.target_volume_mm3, rep.sample_count, rep.rms_error_mm, rep.total_error_volume_mm3
        )));
    }
    if rep.per_operation.len() != 1 || rep.per_operation[0].op_name != op_name {
        return Err(StepError::Assertion(format!(
            "expected 1 per-operation entry named '{op_name}', got {:?}",
            rep.per_operation
        )));
    }
    Ok(())
}

fn then_rotary_metrology_monotonic_coverage(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_rotary
        .rotary_metrology
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rotary_metrology".to_string()))?;
    let tight = st.tight_report.as_ref().ok_or_else(|| {
        StepError::Assertion("tight tolerance recompute returned None".to_string())
    })?;
    let loose = st.loose_report.as_ref().ok_or_else(|| {
        StepError::Assertion("loose tolerance recompute returned None".to_string())
    })?;
    verify_monotonic_tolerance_coverage(tight, loose)
}
