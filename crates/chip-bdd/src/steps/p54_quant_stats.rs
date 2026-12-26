//! Phase 54 (`p54-m5`) reusable quantitative simulation metrology `Then I expect that ...`
//! assertion templates & scenario bindings for
//! `behavior/simulation/simulation_metrology_quantitative_stats.feature`.
//!
//! Every `Then` verifier routes exclusively through `world.driver.query_simulation_metrics(...)`
//! and records exact observed values + compared bounds in `world.value_log`.

use chip_cad::{CadKernel, MonstertruckKernel, SurfaceKind};
use chip_cam::{
    AxisAnchor, BoxAnchor27, GeometrySelectionItem, HeightReference, HeightSpec, Operation,
    OperationKind, OperationRotaryMode, PocketBoundaryMode, PocketStrategyKind, RotaryAxisKind,
    RotaryDriveMode, Setup, StockAxis, StockConfig, StrategyParams, WcsOriginMode, WorkOffsetSlot,
};
use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, ParamLength};
use chip_project::{ModelEntry, compute_sha256_hex};
use chip_sim::{SimEngineKind, SimResolution, SimVerificationConfig};

use crate::{
    builders::{
        geometry::build_parametric_plate_step,
        tools::flat_endmill,
        world_context::{ContextSetupKind, add_contextual_setup},
    },
    context::{ModelFeatures, ModelFormat, OpTag},
    driver::{DriverSimSetupRequest, p54_types::SimulationMetricsReport},
    registry::{StepError, StepRegistry},
    steps::params::{P54SimMetrologyFault, SetupKind, StockPreset},
    template::StepArgs,
    world::BddWorld,
};

/// Comparison operator for quantitative `Then I expect that <metric> ...` assertions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuantCmp {
    Gt,
    Ge,
    Lt,
    Le,
}

impl QuantCmp {
    #[must_use]
    pub const fn symbol(self) -> &'static str {
        match self {
            Self::Gt => ">",
            Self::Ge => ">=",
            Self::Lt => "<",
            Self::Le => "<=",
        }
    }

    #[must_use]
    pub fn holds(self, observed: f64, bound: f64) -> bool {
        if !observed.is_finite() || !bound.is_finite() {
            return false;
        }
        match self {
            Self::Gt => observed > bound,
            Self::Ge => observed >= bound,
            Self::Lt => observed < bound,
            Self::Le => observed <= bound,
        }
    }
}

/// Evaluates `observed <cmp> bound`, logging the exact numeric observation to `world.value_log`.
pub fn assert_quant_metric(
    world: &mut BddWorld,
    metric_label: &str,
    observed: f64,
    cmp: QuantCmp,
    bound: f64,
    unit: &str,
) -> Result<(), StepError> {
    let suffix = if unit.is_empty() {
        String::new()
    } else {
        format!(" {unit}")
    };
    world.record_observation(
        metric_label,
        format!(
            "{observed:.4}{suffix} (expected {} {bound:.4}{suffix})",
            cmp.symbol()
        ),
    );
    if !cmp.holds(observed, bound) {
        return Err(StepError::Assertion(format!(
            "{metric_label} = {observed:.4}{suffix} failed expectation {} {bound:.4}{suffix}",
            cmp.symbol()
        )));
    }
    Ok(())
}

/// Evaluates `low <= observed <= high`, logging the exact numeric observation to `world.value_log`.
pub fn assert_quant_between(
    world: &mut BddWorld,
    metric_label: &str,
    observed: f64,
    low: f64,
    high: f64,
    unit: &str,
) -> Result<(), StepError> {
    let suffix = if unit.is_empty() {
        String::new()
    } else {
        format!(" {unit}")
    };
    world.record_observation(
        metric_label,
        format!("{observed:.4}{suffix} (expected in [{low:.4}..{high:.4}]{suffix})"),
    );
    if !observed.is_finite()
        || !low.is_finite()
        || !high.is_finite()
        || observed < low
        || observed > high
    {
        return Err(StepError::Assertion(format!(
            "{metric_label} = {observed:.4}{suffix} outside expected range [{low:.4}..{high:.4}]{suffix}"
        )));
    }
    Ok(())
}

/// Helper executing `world.driver.query_simulation_metrics` and unwrapping domain errors cleanly.
pub(crate) fn query_sim_metrics_ok(
    world: &mut BddWorld,
    setup_idx: Option<usize>,
    include_multi_setup: bool,
    include_surface_finish: bool,
) -> Result<SimulationMetricsReport, StepError> {
    let res = world.query_with_driver(|drv, env| {
        drv.query_simulation_metrics(env, setup_idx, include_multi_setup, include_surface_finish)
    })?;
    let rep = res.map_err(|e| {
        StepError::Assertion(format!(
            "query_simulation_metrics returned error [{}]: {e}",
            e.error_code()
        ))
    })?;
    world.p54.last_sim_metrics = Some(rep.clone());
    Ok(rep)
}

/// Registers all quantitative simulation metrology steps on `reg`.
pub fn register(reg: &mut StepRegistry) {
    // Given preconditions
    reg.given_template(
        "a {kind:SetupKind} setup with {stock:StockPreset} stock with {allowance:VarNum} mm top facing allowance",
        given_setup_with_top_facing_allowance,
    );
    reg.given(
        "a rotary-cylinder-with-pocket 3D model",
        given_rotary_cylinder_with_pocket_model,
    );
    reg.given_template(
        "a 4-axis rotary setup with {stock:StockPreset} stock",
        given_4axis_rotary_setup_with_stock,
    );
    reg.given(
        "a rotary-indexed operation with a flat-endmill cutter preserving end holding stubs",
        given_rotary_indexed_op_preserving_stubs,
    );

    // When actions
    reg.when(
        "I run setup stock simulation with surface finish metrology",
        when_run_setup_sim_with_surface_finish,
    );
    reg.when_param(
        "I submit an invalid {fault:P54SimMetrologyFault} simulation metrology query",
        when_submit_invalid_sim_metrology_query,
    );

    // Reusable quantitative simulation metrology Then templates
    reg.then_template(
        "I expect that simulation removed volume is > {bound:VarNum} mm3",
        then_sim_removed_volume_gt,
    );
    reg.then(
        "I expect that simulation remaining volume is < simulation initial volume",
        then_sim_remaining_lt_initial,
    );
    reg.then_template(
        "I expect that simulation max gouge is <= {bound:VarNum} mm",
        then_sim_max_gouge_le,
    );
    reg.then_template(
        "I expect that simulation RMS deviation is <= {bound:VarNum} mm",
        then_sim_rms_deviation_le,
    );
    reg.then_template(
        "I expect that simulation in-tolerance surface coverage is >= {bound:VarNum} %",
        then_sim_in_tol_coverage_ge,
    );
    reg.then_template(
        "I expect that simulation cycle time is > {bound:VarNum} s",
        then_sim_cycle_time_gt,
    );
    reg.then_template(
        "I expect that simulation median surface speed is > {bound:VarNum} m/min",
        then_sim_median_vc_gt,
    );
    reg.then_template(
        "I expect that simulation center-tip rubbing area is > {bound:VarNum} %",
        then_sim_center_rubbing_gt,
    );
    reg.then_template(
        "I expect that simulation finish score is between {low:VarNum} and {high:VarNum}",
        then_sim_finish_score_between,
    );
    reg.then(
        "I expect that cumulative removed volume is > single-setup removed volume",
        then_cumulative_removed_gt_single,
    );
    reg.then_template(
        "I expect that cumulative max gouge is <= {bound:VarNum} mm",
        then_cumulative_max_gouge_le,
    );
    reg.then_template(
        "I expect that cumulative in-tolerance surface coverage is >= {bound:VarNum} %",
        then_cumulative_in_tol_coverage_ge,
    );
    reg.then_template(
        "I expect that simulation holding stub volume is > {bound:VarNum} mm3",
        then_sim_holding_stub_volume_gt,
    );
    reg.then_param(
        "the simulation metrology query is rejected with a {fault:P54SimMetrologyFault} error",
        then_sim_metrology_query_rejected,
    );
}

// ── Given builders ───────────────────────────────────────────────────────────────────────────────

fn given_setup_with_top_facing_allowance(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let kind: SetupKind = args.param("kind")?;
    let stock: StockPreset = args.param("stock")?;
    let allowance = args.var_num("allowance")?;

    let setup_idx = add_contextual_setup(world, kind.to_context(), stock.to_context(), None)?;
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".into()))?;
    let setup = &mut project.setups[setup_idx];
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(0.0),
        side_neg_x: ParamLength::from_mm(0.0),
        side_pos_y: ParamLength::from_mm(0.0),
        side_neg_y: ParamLength::from_mm(0.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(allowance),
        bottom_offset_z: ParamLength::from_mm(0.0),
        round_increment_mm: None,
        sheet_thickness_z: ParamLength::from_mm(0.0),
    };
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    world.record_observation("setup.top_facing_allowance_mm", format!("{allowance:.3}"));
    Ok(())
}

/// Builds a deterministic rotary bar centered on X with generous cylindrical end holding stubs
/// so both `holding_stub_volume_mm3 > 0` and rotary axial stub-vs-machined zone calipers work
/// identically across all 4 drivers.
fn given_rotary_cylinder_with_pocket_model(world: &mut BddWorld) -> Result<(), StepError> {
    world.reset_contextual_project();
    let part_len_x = world.rng.f64_step("p54_rot_part_len_mm", 36.0, 44.0, 2.0);
    let stub_len_x = world.rng.f64_step("p54_rot_stub_len_mm", 18.0, 22.0, 2.0);
    let stock_radius = 14.0_f64;
    let flat_size = 18.0_f64;
    let cut_depth_z = stock_radius - 0.5 * flat_size;

    let file_name = "rotary_cylinder_with_pocket.step";
    let step = build_parametric_plate_step(
        file_name,
        [part_len_x, flat_size, flat_size],
        -0.5 * flat_size,
        &[],
        &[],
        false,
    )?;
    let bytes = step.into_bytes();
    let doc = MonstertruckKernel
        .load_step_bytes(file_name, &bytes, DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load rotary cylinder STEP: {e}")))?;

    let sha = compute_sha256_hex(&bytes);
    let project = world.ensure_contextual_project();
    project.models.push(ModelEntry::new(
        "model_rotary_cylinder_with_pocket",
        file_name,
        &sha,
    ));

    let mut features = ModelFeatures::from_bounds(
        None,
        file_name,
        ModelFormat::Step,
        doc.aabb_mm.min,
        doc.aabb_mm.max,
    );
    features.rotary_stub_bar_spec = Some([
        part_len_x,
        flat_size,
        flat_size,
        stub_len_x,
        stock_radius - 0.5 * flat_size,
        cut_depth_z,
    ]);
    features.outer_radius_mm = Some(stock_radius);

    world.set_primary_model_bytes(file_name, bytes);
    world.cad_doc = Some(doc);
    world.cursor.active_model_id = Some("model_rotary_cylinder_with_pocket".to_string());
    world.cursor.model_features = Some(features);
    Ok(())
}

fn given_4axis_rotary_setup_with_stock(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let stock: StockPreset = args.param("stock")?;
    if let Some(spec) = world
        .cursor
        .model_features
        .as_ref()
        .and_then(|f| f.rotary_stub_bar_spec)
    {
        let [
            part_len_x,
            _part_w_y,
            _part_h_z,
            stub_len_x,
            _margin,
            _cut_z,
        ] = spec;
        let stock_r = world
            .cursor
            .model_features
            .as_ref()
            .and_then(|f| f.outer_radius_mm)
            .unwrap_or(15.0);
        let stock_len = part_len_x + 2.0 * stub_len_x;

        let project = world.ensure_contextual_project();
        let setup_idx = project.setups.len();
        let mut setup = Setup::new(
            format!("setup_{}", setup_idx + 1),
            format!("Rotary Setup {}", setup_idx + 1),
            WorkOffsetSlot::G54,
        );
        setup.wcs.origin = WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27 {
                x: AxisAnchor::Center,
                y: AxisAnchor::Center,
                z: AxisAnchor::Center,
            },
        };
        setup.stock = StockConfig::FixedCylinder {
            axis: StockAxis::X,
            diameter: ParamLength::from_mm(2.0 * stock_r),
            length: ParamLength::from_mm(stock_len),
            axial_top_offset: ParamLength::from_mm(0.0),
        };
        setup.rotary.mode = RotaryDriveMode::Indexed3Plus1;
        setup.rotary.axis = RotaryAxisKind::XAxis;
        setup.rotary.chuck_end_positive = false;
        setup.rotary.clearance_radial_offset = ParamLength::from_mm(12.0);
        project.setups.push(setup);
        world.set_active_setup(setup_idx);
        world.cursor.sim_plan.preferred_engine = Some(SimEngineKind::Heightmap);
        world.cursor.sim_plan.preferred_resolution = Some(SimResolution::Standard);
        return Ok(());
    }

    let _ = add_contextual_setup(
        world,
        ContextSetupKind::FourAxisRotary,
        stock.to_context(),
        None,
    )?;
    world.cursor.sim_plan.preferred_engine = Some(SimEngineKind::Heightmap);
    world.cursor.sim_plan.preferred_resolution = Some(SimResolution::Standard);
    Ok(())
}

fn given_rotary_indexed_op_preserving_stubs(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.cursor.require_setup_idx()?;
    let features = world.cursor.require_model_features()?.clone();
    let [
        part_len_x,
        flat_size,
        _part_h_z,
        _stub_len_x,
        _margin,
        _cut_z,
    ] = features
        .rotary_stub_bar_spec
        .ok_or_else(|| StepError::MissingState("rotary_stub_bar_spec".into()))?;
    let half_flat = 0.5 * flat_size;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".into()))?;

    let find_face_binding = |pred: &dyn Fn(chip_math::DVec3) -> bool, label: &str| {
        let face = doc
            .faces
            .iter()
            .find(|f| matches!(f.surface, SurfaceKind::Plane { normal, .. } if pred(normal)))
            .ok_or_else(|| StepError::Execution(format!("missing {label} planar face")))?;
        doc.bind_face(face.id)
            .ok_or_else(|| StepError::Execution(format!("bind {label} planar face")))
    };
    let face_bindings = [
        (0.0_f64, find_face_binding(&|n| n.z > 0.99, "+Z")?),
        (90.0_f64, find_face_binding(&|n| n.y > 0.99, "+Y")?),
        (180.0_f64, find_face_binding(&|n| n.z < -0.99, "-Z")?),
        (270.0_f64, find_face_binding(&|n| n.y < -0.99, "-Y")?),
    ];

    let tool_d = 6.0;
    let tool = flat_endmill("p54_rotary_flat", 1, tool_d)
        .flute_length(24.0)
        .stickout(32.0)
        .overall_length(60.0)
        .build();
    let tool_id = tool.id.clone();
    let preset_id = tool.presets.first().map(|p| p.id.clone());

    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".into()))?;
    project.ensure_tool_embedded(&tool);

    let setup = &mut project.setups[setup_idx];
    let first_op_idx = setup.operations.len();
    for (idx, (angle_deg, binding)) in face_bindings.into_iter().enumerate() {
        let mut op = Operation::new(
            format!("op_rot_flat_{}", first_op_idx + idx + 1),
            format!("Rotary Indexed Flat {angle_deg:.0}°"),
            OperationKind::Pocket2D,
        );
        op.tool_id = Some(tool_id.clone());
        op.preset_id = preset_id.clone();
        op.rotary = OperationRotaryMode::Indexed3Plus1 { angle_deg };
        op.selections = vec![GeometrySelectionItem::PlanarFace { binding }];
        op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
        op.heights.bottom = HeightSpec::new(HeightReference::WcsOrigin, half_flat);
        op.passes.multiple_depths = false;
        op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
        op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
        if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
            p.boundary_mode = PocketBoundaryMode::SelectedPockets;
            p.treat_outer_boundary_as_open = false;
            p.strategy = PocketStrategyKind::ContourParallel;
            p.stepover = ParamLength::from_mm(tool_d * 0.45);
            p.open_edge_overhang = ParamLength::from_mm(3.0);
            p.finish_wall_pass = false;
        }
        setup.operations.push(op);
    }

    let _ = part_len_x;
    world.cursor.active_op_idx = Some(first_op_idx);
    world
        .cursor
        .tag_op(OpTag::IndexedOpenFlatStubs, setup_idx, first_op_idx);
    Ok(())
}

// ── When actions ─────────────────────────────────────────────────────────────────────────────────

fn when_run_setup_sim_with_surface_finish(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".into()))?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".into()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    let mut req = DriverSimSetupRequest::new(
        project,
        world.active_setup_idx,
        cad_doc,
        world.cad_revision,
        &world.toolpath_cache,
        model_ref,
        SimResolution::Standard,
        SimEngineKind::Heightmap,
        SimVerificationConfig::default(),
    );
    req.extra_model_files = (!world.model_files.is_empty()).then_some(&world.model_files);
    req.surface_finish = true;
    crate::builders::world_context::apply_sim_plan_to_request(&world.cursor.sim_plan, &mut req);

    let mut sim = world.driver.simulate_setup(req)?;
    world.mark_driver_exercised();
    world.sim_results.clear();
    if let Some(full) = sim.full_result.take() {
        world.sim_results.push(full);
    }
    world.driver_sim_results = vec![sim];
    Ok(())
}

fn when_submit_invalid_sim_metrology_query(
    world: &mut BddWorld,
    fault: P54SimMetrologyFault,
) -> Result<(), StepError> {
    let setup_idx = match fault {
        P54SimMetrologyFault::UnsimulatedSetup => Some(0),
        P54SimMetrologyFault::OutOfRangeSetupIndex => Some(99),
    };
    let outcome = world
        .query_with_driver(|drv, env| drv.query_simulation_metrics(env, setup_idx, false, false))?;
    match outcome {
        Ok(rep) => {
            world.p54.last_sim_metrics = Some(rep);
            world.p54.last_query_error = None;
        }
        Err(qerr) => {
            world.record_observation("sim_metrology.rejected_code", qerr.error_code());
            world.p54.last_query_error = Some(qerr);
        }
    }
    Ok(())
}

// ── Quantitative Then verifiers ──────────────────────────────────────────────────────────────────

fn then_sim_removed_volume_gt(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let bound = args.var_num("bound")?;
    let rep = query_sim_metrics_ok(world, Some(world.active_setup_idx), false, false)?;
    assert_quant_metric(
        world,
        "simulation.removed_volume_mm3",
        rep.removed_volume_mm3,
        QuantCmp::Gt,
        bound,
        "mm3",
    )
}

fn then_sim_remaining_lt_initial(world: &mut BddWorld) -> Result<(), StepError> {
    let rep = query_sim_metrics_ok(world, Some(world.active_setup_idx), false, false)?;
    assert_quant_metric(
        world,
        "simulation.remaining_volume_mm3",
        rep.remaining_stock_volume_mm3,
        QuantCmp::Lt,
        rep.initial_stock_volume_mm3,
        "mm3",
    )
}

fn then_sim_max_gouge_le(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let bound = args.var_num("bound")?;
    let rep = query_sim_metrics_ok(world, Some(world.active_setup_idx), false, false)?;
    let max_gouge = rep
        .error_report
        .as_ref()
        .ok_or_else(|| StepError::Assertion("missing error_report for max gouge check".into()))?
        .max_gouge_mm;
    assert_quant_metric(
        world,
        "simulation.max_gouge_mm",
        max_gouge,
        QuantCmp::Le,
        bound,
        "mm",
    )
}

fn then_sim_rms_deviation_le(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let bound = args.var_num("bound")?;
    let rep = query_sim_metrics_ok(world, Some(world.active_setup_idx), false, false)?;
    let rms = rep
        .error_report
        .as_ref()
        .ok_or_else(|| StepError::Assertion("missing error_report for RMS check".into()))?
        .rms_error_mm;
    assert_quant_metric(
        world,
        "simulation.rms_error_mm",
        rms,
        QuantCmp::Le,
        bound,
        "mm",
    )
}

fn then_sim_in_tol_coverage_ge(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let bound = args.var_num("bound")?;
    let rep = query_sim_metrics_ok(world, Some(world.active_setup_idx), false, false)?;
    let pct = rep
        .error_report
        .as_ref()
        .ok_or_else(|| {
            StepError::Assertion("missing error_report for in-tolerance coverage check".into())
        })?
        .in_tolerance_surface_pct;
    assert_quant_metric(
        world,
        "simulation.in_tolerance_surface_pct",
        pct,
        QuantCmp::Ge,
        bound,
        "%",
    )
}

fn then_sim_cycle_time_gt(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let bound = args.var_num("bound")?;
    let rep = query_sim_metrics_ok(world, Some(world.active_setup_idx), false, false)?;
    assert_quant_metric(
        world,
        "simulation.total_time_sec",
        rep.total_time_sec,
        QuantCmp::Gt,
        bound,
        "s",
    )
}

fn then_sim_median_vc_gt(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let bound = args.var_num("bound")?;
    let rep = query_sim_metrics_ok(world, Some(world.active_setup_idx), false, true)?;
    let sf = rep.surface_finish_report.as_ref().ok_or_else(|| {
        StepError::Assertion("missing surface_finish_report for median Vc check".into())
    })?;
    assert_quant_metric(
        world,
        "simulation.median_vc_m_min",
        sf.median_vc_m_min,
        QuantCmp::Gt,
        bound,
        "m/min",
    )
}

fn then_sim_center_rubbing_gt(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let bound = args.var_num("bound")?;
    let rep = query_sim_metrics_ok(world, Some(world.active_setup_idx), false, true)?;
    let sf = rep.surface_finish_report.as_ref().ok_or_else(|| {
        StepError::Assertion("missing surface_finish_report for center-tip rubbing check".into())
    })?;
    assert_quant_metric(
        world,
        "simulation.rubbing_area_pct",
        sf.rubbing_area_pct,
        QuantCmp::Gt,
        bound,
        "%",
    )
}

fn then_sim_finish_score_between(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let low = args.var_num("low")?;
    let high = args.var_num("high")?;
    let rep = query_sim_metrics_ok(world, Some(world.active_setup_idx), false, true)?;
    let sf = rep.surface_finish_report.as_ref().ok_or_else(|| {
        StepError::Assertion("missing surface_finish_report for finish score check".into())
    })?;
    assert_quant_between(
        world,
        "simulation.estimated_finish_score",
        sf.estimated_finish_score,
        low,
        high,
        "",
    )
}

fn then_cumulative_removed_gt_single(world: &mut BddWorld) -> Result<(), StepError> {
    let single = query_sim_metrics_ok(world, Some(0), false, false)?;
    let cum_rep = query_sim_metrics_ok(world, None, true, false)?;
    let multi = cum_rep.multi_setup.as_ref().ok_or_else(|| {
        StepError::Assertion("missing multi_setup summary in SimulationMetricsReport".into())
    })?;
    assert_quant_metric(
        world,
        "simulation.cumulative_removed_volume_mm3",
        multi.cumulative_removed_volume_mm3,
        QuantCmp::Gt,
        single.removed_volume_mm3,
        "mm3",
    )
}

fn then_cumulative_max_gouge_le(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let bound = args.var_num("bound")?;
    let cum_rep = query_sim_metrics_ok(world, None, true, false)?;
    let multi = cum_rep.multi_setup.as_ref().ok_or_else(|| {
        StepError::Assertion("missing multi_setup summary for cumulative max gouge".into())
    })?;
    let gouge = multi.final_max_gouge_mm.ok_or_else(|| {
        StepError::Assertion("missing final_max_gouge_mm in multi_setup summary".into())
    })?;
    assert_quant_metric(
        world,
        "simulation.cumulative_max_gouge_mm",
        gouge,
        QuantCmp::Le,
        bound,
        "mm",
    )
}

fn then_cumulative_in_tol_coverage_ge(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let bound = args.var_num("bound")?;
    let cum_rep = query_sim_metrics_ok(world, None, true, false)?;
    let multi = cum_rep.multi_setup.as_ref().ok_or_else(|| {
        StepError::Assertion("missing multi_setup summary for cumulative in-tol coverage".into())
    })?;
    let pct = multi.final_in_tolerance_surface_pct.ok_or_else(|| {
        StepError::Assertion("missing final_in_tolerance_surface_pct in multi_setup summary".into())
    })?;
    assert_quant_metric(
        world,
        "simulation.cumulative_in_tolerance_surface_pct",
        pct,
        QuantCmp::Ge,
        bound,
        "%",
    )
}

fn then_sim_holding_stub_volume_gt(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let bound = args.var_num("bound")?;
    let rep = query_sim_metrics_ok(world, Some(world.active_setup_idx), false, false)?;
    let stub_vol = rep
        .error_report
        .as_ref()
        .and_then(|e| e.holding_stub_volume_mm3)
        .ok_or_else(|| {
            StepError::Assertion(
                "missing holding_stub_volume_mm3 in SimulationMetricsReport".into(),
            )
        })?;
    assert_quant_metric(
        world,
        "simulation.holding_stub_volume_mm3",
        stub_vol,
        QuantCmp::Gt,
        bound,
        "mm3",
    )
}

fn then_sim_metrology_query_rejected(
    world: &mut BddWorld,
    fault: P54SimMetrologyFault,
) -> Result<(), StepError> {
    let expected = fault.expected_error_code();
    let (actual, detail) = {
        let err = world.p54.last_query_error.as_ref().ok_or_else(|| {
            StepError::Assertion(format!(
                "expected simulation metrology query rejection `{expected}`, but query succeeded"
            ))
        })?;
        (err.error_code(), err.to_string())
    };
    world.record_observation("sim_metrology.error_code", actual);
    if actual != expected {
        return Err(StepError::Assertion(format!(
            "expected simulation metrology error code `{expected}`, got `{actual}` ({detail})"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gen_ctx::GenCtx;

    #[test]
    fn quant_metric_and_between_reject_out_of_bounds_and_nan() {
        let mut world = BddWorld::new(GenCtx::new(1));
        assert!(assert_quant_metric(&mut world, "removed", 0.0, QuantCmp::Gt, 0.0, "mm3").is_err());
        assert!(assert_quant_metric(&mut world, "gouge", 0.08, QuantCmp::Le, 0.05, "mm").is_err());
        assert!(assert_quant_metric(&mut world, "nan", f64::NAN, QuantCmp::Ge, 0.0, "%").is_err());
        assert!(assert_quant_between(&mut world, "score", 105.0, 0.0, 100.0, "").is_err());
        assert!(assert_quant_between(&mut world, "score", -1.0, 0.0, 100.0, "").is_err());
        assert!(assert_quant_between(&mut world, "score", 85.0, 0.0, 100.0, "").is_ok());
    }

    #[test]
    fn sim_metrology_rejection_verifier_fails_when_missing_or_wrong_code() {
        let mut world = BddWorld::new(GenCtx::new(2));
        assert!(
            then_sim_metrology_query_rejected(&mut world, P54SimMetrologyFault::UnsimulatedSetup)
                .is_err()
        );
        world.p54.last_query_error = Some(chip_project::QueryError::SetupOutOfRange {
            setup_idx: 9,
            setup_count: 1,
        });
        assert!(
            then_sim_metrology_query_rejected(&mut world, P54SimMetrologyFault::UnsimulatedSetup)
                .is_err()
        );
        assert!(
            then_sim_metrology_query_rejected(
                &mut world,
                P54SimMetrologyFault::OutOfRangeSetupIndex
            )
            .is_ok()
        );
    }
}
