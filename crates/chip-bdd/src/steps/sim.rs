//! Stock simulation & metrology BDD steps (shared `When` + Scenarios 5 & 6 `Then` assertions).

use chip_cam::{GeneratedToolpath, StrategyParams, TabProfileKind};
use chip_math::DVec2;
use chip_project::{SetupSimRequest, simulate_project_setup};
use chip_sim::{
    SetupSimulationResult, SimComputeBackendChoice, SimEngineKind, SimResolution,
    SimVerificationConfig,
};

use crate::{
    registry::{StepError, StepRegistry},
    world::BddWorld,
};

pub fn register(reg: &mut StepRegistry) {
    // Shared canonical When step (Rule 4 — used by Scenarios 5 & 6)
    reg.when(
        "I run stock simulation for the setup",
        when_run_stock_simulation_for_setup,
    );

    // Scenario 5: Holding tab bridge material check
    reg.then(
        "uncut bridge material remains at every generated tab location connecting the part to the surrounding stock",
        then_uncut_bridge_remains_at_all_tabs,
    );

    // Scenario 6: 3D finishing gouge accuracy check
    reg.then(
        "the maximum simulated gouge depth into the target surface does not exceed the configured gouge tolerance",
        then_max_simulated_gouge_within_tolerance,
    );
}

fn when_run_stock_simulation_for_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;

    let mut verify_config = SimVerificationConfig::default();
    if let Some(f3d) = &world.finishing_3d {
        verify_config.gouge_tol_mm = f3d.gouge_tolerance_mm;
    }

    // Use Fine Heightmap for crisp 3D curved surface metrology & holding tab bridge sampling
    // (exact CPU deterministic kernel).
    let mut req = SetupSimRequest::new(
        project,
        world.active_setup_idx,
        cad_doc,
        world.cad_revision,
        &world.toolpath_cache,
    );
    req.resolution = SimResolution::Fine;
    req.engine = SimEngineKind::Heightmap;
    req.backend_choice = SimComputeBackendChoice::Cpu;
    req.verify_config = verify_config;

    let sim = simulate_project_setup(&req)
        .map_err(|e| StepError::Execution(format!("simulate_project_setup failed: {e}")))?;

    world.sim_results = vec![sim];
    Ok(())
}

/// Verifies uncut bridge material remains in `sim.final_stock` at every generated holding tab
/// location in `tp.tab_markers_wcs` (strictly above `part_bottom_z_wcs`).
/// Exposed publicly for negative unit testing.
pub fn verify_uncut_tab_bridges_in_stock(
    sim: &SetupSimulationResult,
    tp: &GeneratedToolpath,
    part_bottom_z_wcs: f64,
    expected_tab_height_mm: f64,
    tool_radius_mm: f64,
) -> Result<(), StepError> {
    if tp.tab_markers_wcs.is_empty() {
        return Err(StepError::Assertion(
            "no holding tab markers present on toolpath".to_string(),
        ));
    }

    let min_bridge_z = part_bottom_z_wcs + (expected_tab_height_mm * 0.45).max(0.35);

    for (idx, tab) in tp.tab_markers_wcs.iter().enumerate() {
        let center_xy = DVec2::new(tab.center_wcs.x, tab.center_wcs.y);
        let tan = tab.tangent_xy.normalize_or_zero();
        // Bottom loop winds CW viewed from +Z, so left-hand normal `(-tan.y, tan.x)` points OUTWARD
        // into the cut kerf! Sample both normals in case a contour orientation differs and pick the
        // side whose non-tab kerf is cut lower, verifying the tab center itself retains bridge material.
        let n_left = DVec2::new(-tan.y, tan.x);
        let n_right = -n_left;

        let kerf_left = center_xy + n_left * tool_radius_mm;
        let kerf_right = center_xy + n_right * tool_radius_mm;

        // Check a point shifted along the edge outside the tab width to identify the machined kerf side.
        // Note: `HeightfieldStock::sample_stock_z` returns `None` when stock is cut all the way through
        // to the bottom (`z <= z_bottom`), so treat `None` inside the stock XY bounds as `part_bottom_z_wcs`.
        let shift = tan * (tab.width_mm + tool_radius_mm + 2.0);
        let away_left_z = sim
            .final_stock
            .sample_stock_z(kerf_left.x + shift.x, kerf_left.y + shift.y)
            .unwrap_or(part_bottom_z_wcs);
        let away_right_z = sim
            .final_stock
            .sample_stock_z(kerf_right.x + shift.x, kerf_right.y + shift.y)
            .unwrap_or(part_bottom_z_wcs);

        let (kerf_pt, away_z) = if away_left_z <= away_right_z {
            (kerf_left, away_left_z)
        } else {
            (kerf_right, away_right_z)
        };

        // Sample the exact tab bridge apex in the machined kerf right at the tab center
        let bridge_z = sim
            .final_stock
            .sample_stock_z(kerf_pt.x, kerf_pt.y)
            .unwrap_or(part_bottom_z_wcs);

        if bridge_z < min_bridge_z {
            return Err(StepError::Assertion(format!(
                "tab #{idx} at ({:.2}, {:.2}) lacks uncut bridge material: kerf Z={bridge_z:.3} mm < min_bridge_z={min_bridge_z:.3} mm (adjacent cut kerf Z={away_z:.3} mm)",
                kerf_pt.x, kerf_pt.y
            )));
        }
        if bridge_z <= away_z + 0.35 {
            return Err(StepError::Assertion(format!(
                "tab #{idx} at ({:.2}, {:.2}) bridge Z={bridge_z:.3} mm is not raised above surrounding cut kerf Z={away_z:.3} mm",
                kerf_pt.x, kerf_pt.y
            )));
        }
    }
    Ok(())
}

fn then_uncut_bridge_remains_at_all_tabs(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .holding_tabs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("holding_tabs".to_string()))?;
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let sim = world
        .sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("sim_results".to_string()))?;
    let (_, tp) = world
        .toolpath_cache
        .get_for_operation(project, world.active_setup_idx, 0, world.cad_revision)
        .ok_or_else(|| StepError::MissingState("contour toolpath".to_string()))?;
    let op = &project.setups[world.active_setup_idx].operations[0];
    let tool_id = op
        .tool_id
        .as_ref()
        .ok_or_else(|| StepError::MissingState("contour tool_id".to_string()))?;
    let tool = project
        .tool(tool_id)
        .ok_or_else(|| StepError::MissingState("contour tool".to_string()))?;
    let tool_r = 0.5 * tool.geometry.cutting_diameter_mm();

    verify_uncut_tab_bridges_in_stock(sim, &tp, st.part_bottom_z_wcs, st.tab_height_mm, tool_r)?;

    // For roughing + finishing outer contour operations with triangular holding tabs (S2),
    // also verify every radial roughing and finishing pass below tab top height emits `TabRamp`
    // lifts and never slices through any tab center.
    if let Some(StrategyParams::Contour2D(p)) = &op.strategy
        && p.tabs.enabled
        && matches!(p.tabs.profile, TabProfileKind::Triangular { .. })
        && p.finish_passes > 0
    {
        let radial_leave = op.passes.stock_to_leave_radial.value_mm.max(0.0);
        let finish_count = p.finish_passes as usize;
        let finish_step = p.finish_stepover.value_mm.max(0.01);
        let rough_count = p.roughing_passes as usize;
        let rough_step = p.roughing_stepover.value_mm.max(0.05);
        let total_finish_stock = (finish_count as f64) * finish_step;

        let mut expected_offsets = Vec::with_capacity(rough_count + finish_count);
        for r_idx in (0..rough_count).rev() {
            expected_offsets
                .push(tool_r + radial_leave + total_finish_stock + (r_idx as f64) * rough_step);
        }
        for f_idx in (0..finish_count).rev() {
            expected_offsets.push(tool_r + radial_leave + (f_idx as f64) * finish_step);
        }

        let tab_top_z = st.part_bottom_z_wcs + st.tab_height_mm;
        crate::steps::cam::verify_all_radial_passes_ramp_over_tabs(
            &tp,
            &expected_offsets,
            tab_top_z,
        )?;
    }

    Ok(())
}

/// Verifies `sim.error_report.max_gouge_mm <= configured_gouge_tolerance_mm`.
/// Exposed publicly for negative unit testing.
pub fn verify_max_gouge_within_tolerance(
    sim: &SetupSimulationResult,
    configured_gouge_tolerance_mm: f64,
) -> Result<(), StepError> {
    let report = sim.error_report.as_ref().ok_or_else(|| {
        StepError::Assertion("simulation result has no StockErrorReport for 3D target".to_string())
    })?;
    if !report.max_gouge_mm.is_finite() {
        return Err(StepError::Assertion(
            "simulated max_gouge_mm is non-finite".to_string(),
        ));
    }
    if report.max_gouge_mm > configured_gouge_tolerance_mm {
        return Err(StepError::Assertion(format!(
            "simulated max gouge {:.4} mm exceeds configured gouge tolerance {:.4} mm",
            report.max_gouge_mm, configured_gouge_tolerance_mm
        )));
    }
    Ok(())
}

fn then_max_simulated_gouge_within_tolerance(world: &mut BddWorld) -> Result<(), StepError> {
    let f3d = world
        .finishing_3d
        .as_ref()
        .ok_or_else(|| StepError::MissingState("finishing_3d".to_string()))?;
    let sim = world
        .sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("sim_results".to_string()))?;
    verify_max_gouge_within_tolerance(sim, f3d.gouge_tolerance_mm)
}
