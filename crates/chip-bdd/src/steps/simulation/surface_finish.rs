//! Surface cutting-speed & finish-estimate heatmap BDD steps (`p38-m1`).

use std::sync::Arc;

use chip_cam::{
    HeightReference, HeightSpec, MachiningBoundaryMode, OperationKind, ParallelCutDirection,
    StrategyParams, ToolContainmentMode,
};
use chip_gui::panels::simulation::SimStockDisplayMode;
use chip_math::{DisplayUnit, ParamLength};
use chip_project::{
    SetupSimRequest, ToolpathCache, resolve_setup_kinematics, simulate_project_setup,
};
use chip_sim::{SimComputeBackendChoice, SimEngineKind, SimResolution, SimVerificationConfig};

use crate::{
    builders::{
        gui_harness::{collect_texts, pump_ui_frame},
        world_context::{
            ContextBoundarySpec, ContextCutterClass, ContextSetupKind, ContextStockPreset,
            active_op_mut, add_contextual_setup, append_contextual_operation,
            apply_boundary_to_active_op, attach_model_archetype,
        },
    },
    context::ModelArchetype,
    driver::DriverSimSetupRequest,
    registry::{StepError, StepRegistry},
    steps::{params::ViewportHeatmapMode, simulation::state::ViewportHeatmapObservation},
    world::BddWorld,
};

pub fn register(reg: &mut StepRegistry) {
    reg.given(
        "a completed stock simulation result",
        given_completed_stock_simulation_result,
    );
    reg.given(
        "a baseline setup stock simulation has completed without surface finish analysis",
        given_baseline_setup_sim_without_surface_finish,
    );

    reg.when(
        "I enable surface cutting-speed and finish analysis for stock simulation",
        when_enable_surface_finish_analysis,
    );
    reg.when_param(
        "I switch the stock simulation viewport display to the {mode:ViewportHeatmapMode} heatmap",
        when_switch_viewport_stock_heatmap_mode,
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
        "stock simulation reports combined linear-and-rotary effective surface velocity",
        then_reports_combined_rotary_velocity,
    );
    reg.then(
        "stock simulation reports finite dwell and speed-spike percentages",
        then_reports_dwell_and_speed_spikes,
    );
    reg.then(
        "remaining-stock metrology matches identically with surface finish analysis enabled",
        then_remaining_stock_metrology_matches_identically,
    );
    reg.then(
        "collision verification diagnostics match identically with surface finish analysis enabled",
        then_collision_diagnostics_match_identically,
    );
    reg.then_param(
        "the 3D viewport displays the {mode:ViewportHeatmapMode} stock heatmap and matching scale legend within 1 px layout stability",
        then_viewport_displays_heatmap_mode_without_drift,
    );
}

fn given_baseline_setup_sim_without_surface_finish(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .cloned()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    let mut req = DriverSimSetupRequest::with_defaults(
        &project,
        world.active_setup_idx,
        cad_doc,
        world.cad_revision,
        &world.toolpath_cache,
        model_ref,
    );
    req.extra_model_files = (!world.model_files.is_empty()).then_some(&world.model_files);
    req.resolution = Some(SimResolution::Fine);
    req.smooth_preview = true;
    req.surface_finish = false;
    crate::builders::world_context::apply_sim_plan_to_request(&world.cursor.sim_plan, &mut req);
    crate::builders::world_context::apply_user_sim_config_to_request(
        &world.cursor.sim_config,
        &mut req,
    );

    let sim = world.driver.simulate_setup(req)?;
    world.mark_driver_exercised();
    world.simulation.baseline_sim_without_surface_finish = Some(sim);
    Ok(())
}

fn when_enable_surface_finish_analysis(world: &mut BddWorld) -> Result<(), StepError> {
    if let Some(baseline) = world.driver_sim_results.pop() {
        world.simulation.baseline_sim_without_surface_finish = Some(baseline);
    }
    world.cursor.sim_plan.surface_finish = true;
    Ok(())
}

fn query_surface_finish_report(
    world: &mut BddWorld,
) -> Result<chip_sim::SurfaceFinishReport, StepError> {
    let setup_idx = world.active_setup_idx;
    let metrics = world
        .query_with_driver(|drv, env| {
            drv.query_simulation_metrics(env, Some(setup_idx), false, true)
        })?
        .map_err(|e| StepError::Assertion(format!("query simulation metrics failed: {e}")))?;
    metrics.surface_finish_report.ok_or_else(|| {
        StepError::Assertion(
            "expected surface_finish_report to be populated when surface finish analysis is enabled"
                .to_string(),
        )
    })
}

fn then_reports_finite_surface_speed_and_finish_metrics(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let rep = query_surface_finish_report(world)?;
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
    let rep = query_surface_finish_report(world)?;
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

/// Verifies rotary surface finish report reports positive monotonic combined linear-and-rotary surface velocity.
pub fn verify_combined_rotary_surface_velocity(
    rep: &chip_sim::SurfaceFinishReport,
) -> Result<(), StepError> {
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
    Ok(())
}

/// Verifies rotary surface finish report reports finite dwell and speed-spike percentages in [0, 100].
pub fn verify_rotary_dwell_and_speed_spikes(
    rep: &chip_sim::SurfaceFinishReport,
) -> Result<(), StepError> {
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

fn then_reports_combined_rotary_velocity(world: &mut BddWorld) -> Result<(), StepError> {
    let rep = query_surface_finish_report(world)?;
    verify_combined_rotary_surface_velocity(&rep)
}

fn then_reports_dwell_and_speed_spikes(world: &mut BddWorld) -> Result<(), StepError> {
    let rep = query_surface_finish_report(world)?;
    verify_rotary_dwell_and_speed_spikes(&rep)
}

/// Verifies remaining-stock volumes and error metrology match identically with surface finish analysis enabled.
pub fn verify_remaining_stock_metrology_matches(
    base: &crate::driver::DriverSimResult,
    rerun: &crate::driver::DriverSimResult,
) -> Result<(), StepError> {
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

/// Verifies collision and verification diagnostics match identically with surface finish analysis enabled.
pub fn verify_collision_diagnostics_match(
    base: &crate::driver::DriverSimResult,
    rerun: &crate::driver::DriverSimResult,
) -> Result<(), StepError> {
    if base.critical_error_count != rerun.critical_error_count
        || base.warning_count != rerun.warning_count
        || base.diagnostics != rerun.diagnostics
    {
        return Err(StepError::Assertion(format!(
            "collision/verification diagnostics differed: baseline={:?} vs rerun={:?}",
            base.diagnostics, rerun.diagnostics
        )));
    }
    Ok(())
}

fn then_remaining_stock_metrology_matches_identically(
    world: &mut BddWorld,
) -> Result<(), StepError> {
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
    verify_remaining_stock_metrology_matches(base, rerun)
}

fn then_collision_diagnostics_match_identically(world: &mut BddWorld) -> Result<(), StepError> {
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
    verify_collision_diagnostics_match(base, rerun)
}

// ── Viewport Stock Heatmap Mode Switching & Scale Legend Stability (`p38-m2`) ────

fn given_completed_stock_simulation_result(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_completed_stock_simulation_result")?;

    let display_unit = if world.rng.bool_choice("sf_viewport_units_inch") {
        DisplayUnit::Inch
    } else {
        DisplayUnit::Millimeter
    };

    attach_model_archetype(world, ModelArchetype::CurvedDome)?;
    add_contextual_setup(
        world,
        ContextSetupKind::ThreeAxis,
        ContextStockPreset::RectangularBox,
        None,
    )?;
    append_contextual_operation(
        world,
        OperationKind::Parallel3D,
        "Parallel 3D Ball Finish",
        Some(ContextCutterClass::BallEndmill),
        None,
    )?;
    {
        let mut op = active_op_mut(world)?;
        op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
        op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
        op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
        op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
        if let StrategyParams::Parallel3D(p) = op.strategy_mut() {
            p.stepover = ParamLength::from_mm(1.2);
            p.pass_angle_deg = 0.0;
            p.cut_direction = ParallelCutDirection::ZigZag;
        }
    }
    apply_boundary_to_active_op(
        world,
        ContextBoundarySpec {
            mode: MachiningBoundaryMode::ModelSilhouette,
            containment: ToolContainmentMode::ToolCenterOnBoundary,
            offset_mm: 0.0,
            silhouette_fill_holes: true,
            ..ContextBoundarySpec::default()
        },
        None,
    )?;
    let mut project = world
        .take_project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    project.display_units = display_unit;
    let cad_doc = world
        .cad_doc
        .clone()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let model_ref = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let extra_model_files = (!world.model_files.is_empty()).then_some(&world.model_files);
    let mut cache = ToolpathCache::new(16);
    let batch = crate::workflows::cam_config::generate_project_all_setups(
        world.driver.as_mut(),
        &mut project,
        &cad_doc,
        &mut cache,
        world.cad_revision,
        model_ref,
        extra_model_files,
    )?;
    world.mark_driver_exercised();
    if !batch.errors.is_empty() {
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

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("gui_state.app".to_string()))?;
    app.install_headless_scene(project, Arc::new(cad_doc), world.cad_revision, cache, 0);
    app.sim_panel_mut()
        .install_headless_result(0, Arc::new(sim));

    world.simulation.viewport_heatmap_unit = Some(display_unit);
    world.simulation.viewport_heatmap_observations.clear();
    Ok(())
}

fn to_display_mode(mode: ViewportHeatmapMode) -> SimStockDisplayMode {
    match mode {
        ViewportHeatmapMode::Error => SimStockDisplayMode::ErrorHeatmap,
        ViewportHeatmapMode::CuttingSpeed => SimStockDisplayMode::CuttingSpeedHeatmap,
        ViewportHeatmapMode::SurfaceFinish => SimStockDisplayMode::FinishEstimateHeatmap,
    }
}

fn when_switch_viewport_stock_heatmap_mode(
    world: &mut BddWorld,
    mode: ViewportHeatmapMode,
) -> Result<(), StepError> {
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

    let target_mode = to_display_mode(mode);
    let vp_rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 560.0));
    let mut t = 1.0_f64;
    let mut observations = Vec::with_capacity(2);

    for _ in 0..2 {
        t += 0.016;
        app.set_sim_stock_display_mode_headless(target_mode);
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
            requested_mode: target_mode,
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

/// Verifies a single viewport stock heatmap mode rendered with matching title/units and `<= 1.0 px`
/// legend layout drift across consecutive frames.
pub fn verify_single_viewport_heatmap_mode(
    obs: &[ViewportHeatmapObservation],
    unit: DisplayUnit,
    mode: ViewportHeatmapMode,
) -> Result<(), StepError> {
    if obs.len() < 2 {
        return Err(StepError::Assertion(format!(
            "expected at least 2 consecutive frames for heatmap mode {mode:?}, got {}",
            obs.len()
        )));
    }
    let expected_mode = to_display_mode(mode);
    let expected_speed_unit = unit.surface_speed_suffix();
    let expected_cusp_unit = match unit {
        DisplayUnit::Millimeter => "um",
        DisplayUnit::Inch => "uin",
    };

    let mut base_rect: Option<egui::Rect> = None;
    for (idx, o) in obs.iter().enumerate() {
        if o.active_mode != expected_mode {
            return Err(StepError::Assertion(format!(
                "frame {idx}: expected active display mode {:?}, got {:?}",
                expected_mode, o.active_mode
            )));
        }
        if !o.has_stock_visual {
            return Err(StepError::Assertion(format!(
                "frame {idx} ({:?}): viewport stock render source missing after mode switch",
                expected_mode
            )));
        }
        let legend = o.legend.as_ref().ok_or_else(|| {
            StepError::Assertion(format!(
                "frame {idx} ({:?}): active_sim_heatmap_legend returned None",
                expected_mode
            ))
        })?;
        let rect = o.painted_rect.ok_or_else(|| {
            StepError::Assertion(format!(
                "frame {idx} ({:?}): viewport heatmap legend pill did not paint",
                expected_mode
            ))
        })?;

        let (expected_title, expected_unit) = match expected_mode {
            SimStockDisplayMode::ErrorHeatmap => ("Error Deviation Heatmap", unit.suffix()),
            SimStockDisplayMode::CuttingSpeedHeatmap => {
                ("Cutting-Speed Heatmap", expected_speed_unit)
            }
            SimStockDisplayMode::FinishEstimateHeatmap => {
                ("Finish-Estimate Heatmap", expected_cusp_unit)
            }
            other => {
                return Err(StepError::Assertion(format!(
                    "unexpected non-heatmap mode: {other:?}"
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
        if expected_mode.is_surface_analysis_heatmap()
            && (!o.has_surface_finish_report || o.analyzed_vertex_count == 0)
        {
            return Err(StepError::Assertion(format!(
                "frame {idx} ({:?}): expected populated SurfaceFinishReport with >0 analyzed vertices",
                expected_mode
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
                    expected_mode
                )));
            }
        } else {
            base_rect = Some(rect);
        }
    }

    Ok(())
}

fn then_viewport_displays_heatmap_mode_without_drift(
    world: &mut BddWorld,
    mode: ViewportHeatmapMode,
) -> Result<(), StepError> {
    let unit = world
        .simulation
        .viewport_heatmap_unit
        .unwrap_or(DisplayUnit::Millimeter);
    verify_single_viewport_heatmap_mode(&world.simulation.viewport_heatmap_observations, unit, mode)
}
