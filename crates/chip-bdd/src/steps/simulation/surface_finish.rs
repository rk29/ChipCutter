//! Surface cutting-speed & finish-estimate heatmap BDD steps (`p38-m1`).

use std::sync::Arc;

use chip_cad::{MeshImportOptions, load_mesh_cad_document};
use chip_cam::{
    BoxAnchor27, HeightReference, HeightSpec, MachiningBoundaryMode, Operation, OperationKind,
    ParallelCutDirection, Rotary4AxisPattern, RotaryAxisKind, RotaryDriveMode, RotaryTiltMode,
    Setup, StockAxis, StockConfig, StrategyParams, ToolContainmentMode, WcsOriginMode,
    WorkOffsetSlot,
};
use chip_fixtures::sample_rotary_shaft_stl_bytes;
use chip_gui::{panels::simulation::SimStockDisplayMode, theme::AppTheme};
use chip_math::{DisplayUnit, ParamLength};
use chip_project::{
    ModelEntry, ProjectDocument, SetupSimRequest, ToolpathCache, compute_sha256_hex,
    generate_project_blocking, resolve_setup_kinematics, simulate_project_setup,
};
use chip_sim::{SimComputeBackendChoice, SimEngineKind, SimResolution, SimVerificationConfig};

use crate::{
    builders::{
        geometry::build_curved_dome_stl,
        gui_harness::{collect_texts, new_headless_app_with_theme, pump_ui_frame},
        project::relative_box_stock,
        tools::{ball_endmill, find_starter_ball_endmill},
    },
    driver::DriverSimSetupRequest,
    registry::{StepError, StepRegistry},
    steps::simulation::state::ViewportHeatmapObservation,
    world::BddWorld,
};

pub fn register(reg: &mut StepRegistry) {
    reg.given(
        "a setup with a curved 3D part model inside raw stock and a ball-nose finishing pass",
        given_curved_3d_part_with_ball_nose_finishing,
    );
    reg.given(
        "a 4th-axis rotary setup with a cylindrical part and a simultaneous 4th-axis finishing pass",
        given_rotary_4axis_cylindrical_part_finishing,
    );
    reg.given(
        "an open desktop workspace with a completed stock simulation result",
        given_open_desktop_workspace_with_completed_stock_sim,
    );

    reg.when(
        "I run stock simulation for the setup with surface cutting-speed and finish analysis enabled",
        when_run_stock_sim_with_surface_finish,
    );
    reg.when(
        "I run 4th-axis rotary stock simulation for the setup with surface cutting-speed and finish analysis enabled",
        when_run_rotary_sim_with_surface_finish,
    );
    reg.when(
        "I re-run stock simulation for the setup with surface cutting-speed and finish analysis enabled",
        when_rerun_stock_sim_with_surface_finish,
    );
    reg.when(
        "I switch the stock simulation viewport display between Error Heatmap, Cutting-Speed Heatmap, and Finish-Estimate Heatmap",
        when_switch_viewport_stock_heatmap_modes,
    );

    reg.then(
        "stock simulation reports finite effective surface speed, rubbing-zone percentage, and estimated surface finish metrics",
        then_reports_finite_surface_speed_and_finish_metrics,
    );
    reg.then(
        "stock simulation flags low-speed center-tip rubbing on shallow surfaces cut near the ball-nose tip",
        then_flags_low_speed_center_tip_rubbing,
    );
    reg.then(
        "stock simulation reports combined linear-and-rotary effective surface velocity along with dwell and speed-spike percentages",
        then_reports_combined_rotary_velocity_dwell_and_spikes,
    );
    reg.then(
        "remaining-stock metrology and collision verification diagnostics match identically with and without surface finish analysis",
        then_metrology_and_diagnostics_match_identically,
    );
    reg.then(
        "the 3D viewport updates its active stock heatmap mode and displays the matching scale legend without layout drift",
        then_viewport_updates_heatmap_mode_and_legend_without_drift,
    );
}

fn given_curved_3d_part_with_ball_nose_finishing(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("sf_dome_lx_mm", 44.0, 56.0, 4.0);
    let ly = world.rng.f64_step("sf_dome_ly_mm", 36.0, 48.0, 4.0);
    let base_h = 8.0;
    let amp = world.rng.f64_step("sf_dome_amp_mm", 6.0, 10.0, 2.0);
    let stl_bytes = build_curved_dome_stl(lx, ly, base_h, amp, 20);
    let model_name = "curved_dome_sf.stl";
    let cad_doc = load_mesh_cad_document(model_name, &stl_bytes, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load curved dome STL: {e}")))?;

    let ball_d = 6.0;
    let tool = ball_endmill("bdd_sf_ball_6", 1, ball_d)
        .flute_length(22.0)
        .build();

    let mut setup = Setup::new("setup_sf_dome", "Curved Dome Finish", WorkOffsetSlot::G54);
    setup.stock = relative_box_stock(3.0, 1.5, 0.0);

    let mut op = Operation::new(
        "op_sf_ball_finish",
        "Parallel 3D Ball Finish",
        OperationKind::Parallel3D,
    );
    op.tool_id = Some(tool.id.clone());
    op.preset_id = tool.presets.first().map(|p| p.id.clone());
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Parallel3D(p) = op.strategy_mut() {
        p.boundary.boundary_mode = MachiningBoundaryMode::ModelSilhouette;
        p.boundary.tool_containment = ToolContainmentMode::ToolCenterOnBoundary;
        p.stepover = ParamLength::from_mm(1.2);
        p.pass_angle_deg = 0.0;
        p.cut_direction = ParallelCutDirection::ZigZag;
    }
    setup.operations = vec![op];

    let mut project = ProjectDocument::new("BDD Surface Finish Ball Nose");
    let sha = compute_sha256_hex(&stl_bytes);
    project
        .models
        .push(ModelEntry::new("model_dome", model_name, &sha));
    project.ensure_tool_embedded(&tool);
    project.setups = vec![setup];

    world.cad_doc = Some(cad_doc);
    world.cad_revision = 1;
    world.primary_model_bytes = Some((model_name.to_string(), stl_bytes));
    world.project = Some(project);
    world.active_setup_idx = 0;
    world.toolpath_cache = ToolpathCache::new(16);
    world.sim_results.clear();
    world.driver_sim_results.clear();
    Ok(())
}

fn given_rotary_4axis_cylindrical_part_finishing(world: &mut BddWorld) -> Result<(), StepError> {
    let stl_bytes = sample_rotary_shaft_stl_bytes();
    let model_name = "rotary_shaft_sf.stl";
    let cad_doc = load_mesh_cad_document(model_name, &stl_bytes, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load rotary shaft STL: {e}")))?;
    let ball_6mm = find_starter_ball_endmill(6.0)?;

    let mut setup = Setup::new(
        "setup_sf_rotary",
        "Rotary 4-Axis Finish",
        WorkOffsetSlot::G54,
    );
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(42.0),
        length: ParamLength::from_mm(80.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    setup.rotary.axis = RotaryAxisKind::XAxis;
    setup.rotary.clearance_radial_offset = ParamLength::from_mm(12.0);

    let mut op = Operation::new(
        "op_sf_4ax_finish",
        "Simultaneous 4-Axis Spiral Finish",
        OperationKind::Rotary4AxisSim,
    );
    op.tool_id = Some(ball_6mm.id.clone());
    op.preset_id = ball_6mm.presets.first().map(|p| p.id.clone());
    op.passes.multiple_depths = false;
    if let StrategyParams::Rotary4AxisSim(p) = op.strategy_mut() {
        p.pattern = Rotary4AxisPattern::SimultaneousSpiral;
        p.tilt_mode = RotaryTiltMode::SurfaceNormalAutoTilt;
        p.max_tilt_deg = 12.0;
        p.tilt_smoothing_window = 3;
        p.stepover = ParamLength::from_mm(2.5);
        p.axial_boundary.axial_margin_start = ParamLength::from_mm(14.0);
        p.axial_boundary.axial_margin_end = ParamLength::from_mm(14.0);
    }
    setup.operations = vec![op];

    let mut project = ProjectDocument::new("BDD Surface Finish 4-Axis Rotary");
    let sha = compute_sha256_hex(&stl_bytes);
    project
        .models
        .push(ModelEntry::new("model_shaft", model_name, &sha));
    project.ensure_tool_embedded(&ball_6mm);
    project.setups = vec![setup];

    world.cad_doc = Some(cad_doc);
    world.cad_revision = 1;
    world.primary_model_bytes = Some((model_name.to_string(), stl_bytes));
    world.project = Some(project);
    world.active_setup_idx = 0;
    world.toolpath_cache = ToolpathCache::new(16);
    world.sim_results.clear();
    world.driver_sim_results.clear();
    Ok(())
}

fn run_sim_with_surface_finish(
    world: &mut BddWorld,
    resolution: SimResolution,
    smooth_preview: bool,
) -> Result<crate::driver::DriverSimResult, StepError> {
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

    let mut verify_config = SimVerificationConfig::default();
    if let Some(f3d) = &world.finishing_3d {
        verify_config.gouge_tol_mm = f3d.gouge_tolerance_mm;
    }

    let mut req = DriverSimSetupRequest::new(
        project,
        world.active_setup_idx,
        cad_doc,
        world.cad_revision,
        &world.toolpath_cache,
        model_ref,
        resolution,
        SimEngineKind::Heightmap,
        verify_config,
    );
    req.verify_tabs = world.holding_tabs.is_some();
    req.smooth_preview = smooth_preview;
    req.surface_finish = true;
    if let Some(f3d) = &world.finishing_3d {
        req.tolerance_mm = Some(f3d.gouge_tolerance_mm);
    }

    let sim = world.driver.simulate_setup(req)?;
    world.mark_driver_exercised();
    Ok(sim)
}

fn when_run_stock_sim_with_surface_finish(world: &mut BddWorld) -> Result<(), StepError> {
    let mut sim = run_sim_with_surface_finish(world, SimResolution::Standard, false)?;
    world.sim_results.clear();
    if let Some(full) = sim.full_result.take() {
        world.sim_results.push(full);
    }
    world.driver_sim_results = vec![sim];
    Ok(())
}

fn when_run_rotary_sim_with_surface_finish(world: &mut BddWorld) -> Result<(), StepError> {
    let mut sim = run_sim_with_surface_finish(world, SimResolution::Standard, false)?;
    world.sim_results.clear();
    if let Some(full) = sim.full_result.take() {
        world.sim_results.push(full);
    }
    world.driver_sim_results = vec![sim];
    Ok(())
}

fn when_rerun_stock_sim_with_surface_finish(world: &mut BddWorld) -> Result<(), StepError> {
    let baseline = world.driver_sim_results.pop().ok_or_else(|| {
        StepError::MissingState("baseline simulation result before re-run".to_string())
    })?;
    world.simulation.baseline_sim_without_surface_finish = Some(baseline);

    // Match the exact parameters used by `when_run_stock_simulation_for_setup` (`Fine`, `smooth_preview = true`)
    let mut rerun = run_sim_with_surface_finish(world, SimResolution::Fine, true)?;
    world.sim_results.clear();
    if let Some(full) = rerun.full_result.take() {
        world.sim_results.push(full);
    }
    world.simulation.surface_finish_rerun_sim = Some(rerun);
    Ok(())
}

fn require_surface_finish_report(
    world: &BddWorld,
) -> Result<&chip_sim::SurfaceFinishReport, StepError> {
    let sim = world
        .driver_sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("driver_sim_results".to_string()))?;
    sim.surface_finish_report.as_ref().ok_or_else(|| {
        StepError::Assertion(
            "expected surface_finish_report to be populated when surface finish analysis is enabled"
                .to_string(),
        )
    })
}

fn then_reports_finite_surface_speed_and_finish_metrics(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let rep = require_surface_finish_report(world)?;
    if rep.analyzed_vertex_count == 0 {
        return Err(StepError::Assertion(
            "surface_finish_report analyzed 0 machined vertices".to_string(),
        ));
    }
    for (label, v) in [
        ("min_vc_m_min", rep.min_vc_m_min),
        ("median_vc_m_min", rep.median_vc_m_min),
        ("p95_vc_m_min", rep.p95_vc_m_min),
        ("max_vc_m_min", rep.max_vc_m_min),
        ("rubbing_area_pct", rep.rubbing_area_pct),
        ("median_estimated_cusp_um", rep.median_estimated_cusp_um),
        ("p95_estimated_cusp_um", rep.p95_estimated_cusp_um),
        ("estimated_finish_score", rep.estimated_finish_score),
    ] {
        if !v.is_finite() || v < 0.0 {
            return Err(StepError::Assertion(format!(
                "surface_finish_report.{label} is invalid: {v}"
            )));
        }
    }
    if !(rep.min_vc_m_min <= rep.median_vc_m_min + 1e-9
        && rep.median_vc_m_min <= rep.p95_vc_m_min + 1e-9
        && rep.p95_vc_m_min <= rep.max_vc_m_min + 1e-9)
    {
        return Err(StepError::Assertion(format!(
            "Vc quantiles not monotonic: min={} med={} p95={} max={}",
            rep.min_vc_m_min, rep.median_vc_m_min, rep.p95_vc_m_min, rep.max_vc_m_min
        )));
    }
    if rep.rubbing_area_pct > 100.0 + 1e-6 || rep.estimated_finish_score > 1.0 + 1e-6 {
        return Err(StepError::Assertion(format!(
            "percentages/score out of bounds: rubbing={}%, finish_score={}",
            rep.rubbing_area_pct, rep.estimated_finish_score
        )));
    }
    if rep.per_operation.is_empty() {
        return Err(StepError::Assertion(
            "surface_finish_report.per_operation is empty".to_string(),
        ));
    }
    Ok(())
}

fn then_flags_low_speed_center_tip_rubbing(world: &mut BddWorld) -> Result<(), StepError> {
    let rep = require_surface_finish_report(world)?;
    let rub_threshold = 0.25 * rep.material_recommended_vc_range_m_min.0;
    if rep.rubbing_area_pct <= 0.0 {
        return Err(StepError::Assertion(format!(
            "expected positive ball-nose center-tip rubbing_area_pct on curved dome apex, got {:.3}% (min_vc={:.2} m/min, threshold={:.2} m/min)",
            rep.rubbing_area_pct, rep.min_vc_m_min, rub_threshold
        )));
    }
    if rep.min_vc_m_min >= rub_threshold {
        return Err(StepError::Assertion(format!(
            "expected low-speed center-tip contact below {:.2} m/min, got min_vc={:.2} m/min",
            rub_threshold, rep.min_vc_m_min
        )));
    }
    if rep.max_vc_m_min <= rep.min_vc_m_min + 1.0 {
        return Err(StepError::Assertion(format!(
            "expected curved dome flanks to reach higher effective cutting speed than shallow apex (min_vc={:.2}, max_vc={:.2})",
            rep.min_vc_m_min, rep.max_vc_m_min
        )));
    }
    Ok(())
}

fn then_reports_combined_rotary_velocity_dwell_and_spikes(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let rep = require_surface_finish_report(world)?;
    if rep.analyzed_vertex_count == 0 {
        return Err(StepError::Assertion(
            "rotary surface_finish_report analyzed 0 vertices".to_string(),
        ));
    }
    if !rep.median_surface_feed_mm_min.is_finite() || rep.median_surface_feed_mm_min <= 0.0 {
        return Err(StepError::Assertion(format!(
            "expected positive combined rotary surface velocity, got median={} mm/min",
            rep.median_surface_feed_mm_min
        )));
    }
    if !(rep.min_surface_feed_mm_min <= rep.median_surface_feed_mm_min + 1e-9
        && rep.median_surface_feed_mm_min <= rep.max_surface_feed_mm_min + 1e-9)
    {
        return Err(StepError::Assertion(format!(
            "surface feed quantiles not monotonic: min={} med={} max={}",
            rep.min_surface_feed_mm_min,
            rep.median_surface_feed_mm_min,
            rep.max_surface_feed_mm_min
        )));
    }
    if !rep.dwell_area_pct.is_finite() || !(0.0..=100.0).contains(&rep.dwell_area_pct) {
        return Err(StepError::Assertion(format!(
            "dwell_area_pct out of range: {}",
            rep.dwell_area_pct
        )));
    }
    if !rep.speed_spike_area_pct.is_finite() || !(0.0..=100.0).contains(&rep.speed_spike_area_pct) {
        return Err(StepError::Assertion(format!(
            "speed_spike_area_pct out of range: {}",
            rep.speed_spike_area_pct
        )));
    }
    Ok(())
}

fn then_metrology_and_diagnostics_match_identically(world: &mut BddWorld) -> Result<(), StepError> {
    let base = world
        .simulation
        .baseline_sim_without_surface_finish
        .as_ref()
        .ok_or_else(|| {
            StepError::MissingState("baseline_sim_without_surface_finish".to_string())
        })?;
    let rerun = world
        .simulation
        .surface_finish_rerun_sim
        .as_ref()
        .ok_or_else(|| StepError::MissingState("surface_finish_rerun_sim".to_string()))?;

    if base.surface_finish_report.is_some() {
        return Err(StepError::Assertion(
            "baseline simulation without --surface-finish unexpectedly produced surface_finish_report"
                .to_string(),
        ));
    }
    if rerun.surface_finish_report.is_none() {
        return Err(StepError::Assertion(
            "re-run simulation with surface finish enabled did not emit surface_finish_report"
                .to_string(),
        ));
    }

    for (label, a, b) in [
        (
            "initial_stock_volume_mm3",
            base.initial_stock_volume_mm3,
            rerun.initial_stock_volume_mm3,
        ),
        (
            "remaining_stock_volume_mm3",
            base.remaining_stock_volume_mm3,
            rerun.remaining_stock_volume_mm3,
        ),
        (
            "removed_volume_mm3",
            base.removed_volume_mm3,
            rerun.removed_volume_mm3,
        ),
    ] {
        if (a - b).abs() > 1e-9 {
            return Err(StepError::Assertion(format!(
                "{label} drifted when surface finish analysis was enabled: baseline={a} vs rerun={b}"
            )));
        }
    }

    if base.critical_error_count != rerun.critical_error_count
        || base.warning_count != rerun.warning_count
        || base.diagnostics != rerun.diagnostics
    {
        return Err(StepError::Assertion(format!(
            "collision/verification diagnostics differed: baseline={:?} vs rerun={:?}",
            base.diagnostics, rerun.diagnostics
        )));
    }

    match (&base.error_report, &rerun.error_report) {
        (Some(ea), Some(eb)) => {
            for (label, a, b) in [
                (
                    "excess_volume_mm3",
                    ea.excess_volume_mm3,
                    eb.excess_volume_mm3,
                ),
                ("gouge_volume_mm3", ea.gouge_volume_mm3, eb.gouge_volume_mm3),
                (
                    "total_error_volume_mm3",
                    ea.total_error_volume_mm3,
                    eb.total_error_volume_mm3,
                ),
                ("rms_error_mm", ea.rms_error_mm, eb.rms_error_mm),
                (
                    "mean_abs_error_mm",
                    ea.mean_abs_error_mm,
                    eb.mean_abs_error_mm,
                ),
                ("p95_abs_error_mm", ea.p95_abs_error_mm, eb.p95_abs_error_mm),
                ("p99_abs_error_mm", ea.p99_abs_error_mm, eb.p99_abs_error_mm),
                (
                    "in_tolerance_surface_pct",
                    ea.in_tolerance_surface_pct,
                    eb.in_tolerance_surface_pct,
                ),
                ("max_excess_mm", ea.max_excess_mm, eb.max_excess_mm),
                ("max_gouge_mm", ea.max_gouge_mm, eb.max_gouge_mm),
            ] {
                if (a - b).abs() > 1e-9 {
                    return Err(StepError::Assertion(format!(
                        "StockErrorReport.{label} drifted: baseline={a} vs rerun={b}"
                    )));
                }
            }
        }
        (None, None) => {}
        (a, b) => {
            return Err(StepError::Assertion(format!(
                "StockErrorReport presence mismatched: baseline={} vs rerun={}",
                a.is_some(),
                b.is_some()
            )));
        }
    }
    Ok(())
}

// ── Scenario 4: Viewport Stock Heatmap Mode Switching & Scale Legend Stability (`p38-m2`) ────

fn given_open_desktop_workspace_with_completed_stock_sim(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    world.require_gui("given_open_desktop_workspace_with_completed_stock_sim")?;

    let theme = if world.rng.bool_choice("sf_viewport_theme_light") {
        AppTheme::Light
    } else {
        AppTheme::Dark
    };
    let display_unit = if world.rng.bool_choice("sf_viewport_units_inch") {
        DisplayUnit::Inch
    } else {
        DisplayUnit::Millimeter
    };

    given_curved_3d_part_with_ball_nose_finishing(world)?;
    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    project.display_units = display_unit;
    let cad_doc = world
        .cad_doc
        .clone()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let mut cache = ToolpathCache::new(16);
    let batch = generate_project_blocking(&mut project, &cad_doc, &mut cache, world.cad_revision);
    if !batch.is_ok() {
        return Err(StepError::Execution(format!(
            "viewport heatmap setup generation failed: {:?}",
            batch.errors
        )));
    }
    let kin = resolve_setup_kinematics(&project, 0, None);
    let sim = simulate_project_setup(&SetupSimRequest {
        project: &project,
        setup_idx: 0,
        cad_doc: &cad_doc,
        cad_revision: world.cad_revision,
        cache: &cache,
        project_dir: None,
        kinematics: kin,
        resolution: SimResolution::Standard,
        engine: SimEngineKind::Heightmap,
        backend_choice: SimComputeBackendChoice::Cpu,
        verify_config: SimVerificationConfig::default(),
        evaluate_surface_finish: false,
        cancel: None,
        progress: None,
    })
    .map_err(|e| StepError::Execution(format!("viewport heatmap setup simulation failed: {e}")))?;

    let (ctx, mut app) = new_headless_app_with_theme(theme);
    app.install_headless_scene(project, Arc::new(cad_doc), world.cad_revision, cache, 0);
    app.sim_panel_mut()
        .install_headless_result(0, Arc::new(sim));

    world.gui_state.app_ctx = Some(ctx);
    world.gui_state.app = Some(app);
    world.simulation.viewport_heatmap_unit = Some(display_unit);
    world.simulation.viewport_heatmap_observations.clear();
    Ok(())
}

fn when_switch_viewport_stock_heatmap_modes(world: &mut BddWorld) -> Result<(), StepError> {
    let ctx = world
        .gui_state
        .app_ctx
        .as_ref()
        .ok_or_else(|| StepError::MissingState("gui_state.app_ctx".to_string()))?
        .clone();
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("gui_state.app".to_string()))?;

    let modes = [
        SimStockDisplayMode::ErrorHeatmap,
        SimStockDisplayMode::ErrorHeatmap,
        SimStockDisplayMode::CuttingSpeedHeatmap,
        SimStockDisplayMode::CuttingSpeedHeatmap,
        SimStockDisplayMode::FinishEstimateHeatmap,
        SimStockDisplayMode::FinishEstimateHeatmap,
        SimStockDisplayMode::ErrorHeatmap,
        SimStockDisplayMode::CuttingSpeedHeatmap,
        SimStockDisplayMode::FinishEstimateHeatmap,
    ];
    let vp_rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 560.0));
    let mut t = 1.0_f64;
    let mut observations = Vec::with_capacity(modes.len());

    for mode in modes {
        t += 0.016;
        app.set_sim_stock_display_mode_headless(mode);
        let active_mode = app.sim_stock_display_mode();
        let legend = app.active_sim_heatmap_legend();
        let has_stock_visual = app.highlight().sim_stock_source.is_some();
        let (has_surface_finish_report, analyzed_vertex_count) = app
            .active_surface_finish_report()
            .map_or((false, 0), |r| (true, r.analyzed_vertex_count));

        let mut painted_rect = None;
        let shapes = pump_ui_frame(&ctx, egui::vec2(1280.0, 860.0), t, Vec::new(), |ui| {
            egui::Panel::bottom("bdd_sim_timeline_pane")
                .exact_size(280.0)
                .show(ui, |ui| {
                    app.draw_sim_panel_headless(ui);
                });
            egui::CentralPanel::default().show(ui, |ui| {
                painted_rect = app.draw_sim_heatmap_legend_headless(ui, vp_rect);
            });
        });
        let mut rendered_texts = Vec::new();
        for cs in &shapes {
            collect_texts(&cs.shape, &mut rendered_texts);
        }

        observations.push(ViewportHeatmapObservation {
            requested_mode: mode,
            active_mode,
            legend,
            painted_rect,
            rendered_texts,
            has_stock_visual,
            has_surface_finish_report,
            analyzed_vertex_count,
        });
    }

    world.simulation.viewport_heatmap_observations = observations;
    world.mark_driver_exercised();
    Ok(())
}

fn then_viewport_updates_heatmap_mode_and_legend_without_drift(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let unit = world
        .simulation
        .viewport_heatmap_unit
        .unwrap_or(DisplayUnit::Millimeter);
    let obs = &world.simulation.viewport_heatmap_observations;
    if obs.len() < 3 {
        return Err(StepError::Assertion(format!(
            "expected at least 3 heatmap mode observations, got {}",
            obs.len()
        )));
    }

    let expected_speed_unit = unit.surface_speed_suffix();
    let expected_cusp_unit = match unit {
        DisplayUnit::Millimeter => "um",
        DisplayUnit::Inch => "uin",
    };

    let mut base_rect: Option<egui::Rect> = None;
    for (idx, o) in obs.iter().enumerate() {
        if o.active_mode != o.requested_mode {
            return Err(StepError::Assertion(format!(
                "frame {idx}: expected active display mode {:?}, got {:?}",
                o.requested_mode, o.active_mode
            )));
        }
        if !o.has_stock_visual {
            return Err(StepError::Assertion(format!(
                "frame {idx} ({:?}): viewport stock render source missing after mode switch",
                o.requested_mode
            )));
        }
        let legend = o.legend.as_ref().ok_or_else(|| {
            StepError::Assertion(format!(
                "frame {idx} ({:?}): active_sim_heatmap_legend returned None",
                o.requested_mode
            ))
        })?;
        let rect = o.painted_rect.ok_or_else(|| {
            StepError::Assertion(format!(
                "frame {idx} ({:?}): viewport heatmap legend pill did not paint",
                o.requested_mode
            ))
        })?;

        let (expected_title, expected_unit) = match o.requested_mode {
            SimStockDisplayMode::ErrorHeatmap => ("Error Deviation Heatmap", unit.suffix()),
            SimStockDisplayMode::CuttingSpeedHeatmap => {
                ("Cutting-Speed Heatmap", expected_speed_unit)
            }
            SimStockDisplayMode::FinishEstimateHeatmap => {
                ("Finish-Estimate Heatmap", expected_cusp_unit)
            }
            other => {
                return Err(StepError::Assertion(format!(
                    "unexpected non-heatmap mode in scenario 4: {other:?}"
                )));
            }
        };

        if legend.title != expected_title {
            return Err(StepError::Assertion(format!(
                "frame {idx}: legend title mismatch: expected '{expected_title}', got '{}'",
                legend.title
            )));
        }
        if legend.unit_label != expected_unit {
            return Err(StepError::Assertion(format!(
                "frame {idx}: legend unit mismatch: expected '{expected_unit}', got '{}'",
                legend.unit_label
            )));
        }
        if !o
            .rendered_texts
            .iter()
            .any(|txt| txt.contains(expected_title))
        {
            return Err(StepError::Assertion(format!(
                "frame {idx}: rendered viewport shapes missing legend title '{expected_title}'"
            )));
        }
        if o.requested_mode.is_surface_analysis_heatmap()
            && (!o.has_surface_finish_report || o.analyzed_vertex_count == 0)
        {
            return Err(StepError::Assertion(format!(
                "frame {idx} ({:?}): expected populated SurfaceFinishReport with >0 analyzed vertices",
                o.requested_mode
            )));
        }

        if let Some(base) = base_rect {
            let dx = (rect.min.x - base.min.x).abs();
            let dy = (rect.min.y - base.min.y).abs();
            let dw = (rect.width() - base.width()).abs();
            let dh = (rect.height() - base.height()).abs();
            if dx > 1.0 || dy > 1.0 || dw > 1.0 || dh > 1.0 {
                return Err(StepError::Assertion(format!(
                    "frame {idx} ({:?}): viewport legend pill drifted dx={dx:.2} dy={dy:.2} dw={dw:.2} dh={dh:.2} (limit <= 1.0 px)",
                    o.requested_mode
                )));
            }
        } else {
            base_rect = Some(rect);
        }
    }

    Ok(())
}
