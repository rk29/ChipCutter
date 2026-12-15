//! Multi-setup & two-sided stock carryover BDD steps.

use chip_math::{DVec3, DisplayUnit};

use crate::{
    driver::DriverSimResult,
    registry::{StepError, StepRegistry},
    world::BddWorld,
};

pub fn register(reg: &mut StepRegistry) {
    reg.then(
        "Setup 2 begins from the stock already machined by Setup 1 rather than an uncut raw block",
        then_setup2_begins_from_setup1_remaining_stock,
    );
    reg.then(
        "the simulated stock after Setup 2 preserves the cumulative material removed by both setups",
        then_setup2_preserves_cumulative_removal,
    );
    reg.then(
        "Setup 2 begins from Setup 1's remaining stock rotated by 90 degrees rather than an uncut raw block",
        then_setup2_begins_from_setup1_rotated_90_deg,
    );
    reg.then(
        "the simulated stock after Setup 2 preserves the cumulative material removed across the 90-degree index",
        then_setup2_preserves_cumulative_removal,
    );
}

pub(super) fn when_run_stock_simulation_across_all_setups(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    if let Some(res) = crate::steps::keepout_reach::try_sim_fixture_trimmed(world) {
        return res;
    }

    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    let sims = world.driver.simulate_all_setups(
        &mut project,
        cad_doc,
        world.cad_revision,
        &mut world.toolpath_cache,
        model_ref,
    )?;
    world.mark_driver_exercised();

    world.project = Some(project);
    world.driver_sim_results = sims;
    Ok(())
}

fn then_setup2_begins_from_setup1_remaining_stock(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    if world.driver_sim_results.len() < 2 {
        return Err(StepError::Assertion(format!(
            "expected >= 2 simulated setups, got {}",
            world.driver_sim_results.len()
        )));
    }

    let sim1 = &world.driver_sim_results[0];
    let sim2 = &world.driver_sim_results[1];

    let expected_src_name = project
        .setups
        .first()
        .map(|s| s.name.as_str())
        .ok_or_else(|| StepError::MissingState("setup 1".to_string()))?;
    if sim2.carried_over_from_setup.as_deref() != Some(expected_src_name) {
        return Err(StepError::Assertion(format!(
            "expected Setup 2 carried_over_from_setup == Some({expected_src_name:?}), got {:?}",
            sim2.carried_over_from_setup
        )));
    }

    let s2_t0_vol = sim2.starting_stock_volume_mm3;
    let s1_end_vol = sim1.remaining_stock_volume_mm3;
    let raw_vol = sim1.initial_stock_volume_mm3;

    if s2_t0_vol >= raw_vol - 1.0 {
        return Err(StepError::Assertion(format!(
            "Setup 2 started from uncut raw stock ({s2_t0_vol:.1} mm³ vs raw {raw_vol:.1} mm³)"
        )));
    }
    let vol_tol = (raw_vol * 0.015).max(5.0);
    if (s2_t0_vol - s1_end_vol).abs() > vol_tol {
        return Err(StepError::Assertion(format!(
            "Setup 2 t=0 stock volume ({s2_t0_vol:.1} mm³) does not match Setup 1 remaining stock ({s1_end_vol:.1} mm³, tol={vol_tol:.1})"
        )));
    }

    Ok(())
}

fn then_setup2_preserves_cumulative_removal(world: &mut BddWorld) -> Result<(), StepError> {
    let part_size = world.cursor.require_model_features()?.size_mm;
    if world.driver_sim_results.len() < 2 {
        return Err(StepError::Assertion(format!(
            "expected >= 2 simulated setups, got {}",
            world.driver_sim_results.len()
        )));
    }

    let sim1 = &world.driver_sim_results[0];
    let sim2 = &world.driver_sim_results[1];

    let raw_vol = sim1.initial_stock_volume_mm3;
    let s1_removed = raw_vol - sim1.remaining_stock_volume_mm3;
    let s2_incremental_removed = sim1.remaining_stock_volume_mm3 - sim2.remaining_stock_volume_mm3;
    let cumulative_removed = raw_vol - sim2.remaining_stock_volume_mm3;

    if s1_removed <= 10.0 {
        return Err(StepError::Assertion(format!(
            "Setup 1 removed negligible stock ({s1_removed:.1} mm³)"
        )));
    }
    if s2_incremental_removed <= 10.0 {
        return Err(StepError::Assertion(format!(
            "Setup 2 removed negligible additional stock ({s2_incremental_removed:.1} mm³)"
        )));
    }

    if let Some(full) = sim2.full_result.as_ref()
        && full.as_tridexel().is_none()
    {
        return Err(StepError::Assertion(
            "Setup 2 did not produce TriDexelStock".to_string(),
        ));
    }
    let expected_vol_min = part_size.x * part_size.y * part_size.z * 0.90;
    if sim2.remaining_stock_volume_mm3 < expected_vol_min {
        return Err(StepError::Assertion(format!(
            "Setup 2 remaining volume {:.1} mm³ fell below expected part volume {:.1} mm³",
            sim2.remaining_stock_volume_mm3, expected_vol_min
        )));
    }
    if cumulative_removed <= s1_removed.max(s2_incremental_removed) {
        return Err(StepError::Assertion(format!(
            "cumulative removed ({cumulative_removed:.1} mm³) did not exceed both individual setups ({s1_removed:.1}, {s2_incremental_removed:.1})"
        )));
    }
    let _ = DisplayUnit::Millimeter;
    Ok(())
}

/// Verifies Setup 2's WCS `+Z` axis is orthogonal (90° rotated) to Setup 1's WCS `+Z` axis and
/// Setup 2 begins from Setup 1's remaining stock rather than an uncut raw blank.
pub fn verify_90_degree_indexed_carryover_start(
    sim1: &DriverSimResult,
    sim2: &DriverSimResult,
    expected_src_name: &str,
    setup1_z_axis: DVec3,
    setup2_z_axis: DVec3,
) -> Result<(), StepError> {
    let z_dot = setup1_z_axis
        .normalize_or_zero()
        .dot(setup2_z_axis.normalize_or_zero());
    if z_dot.abs() > 1e-3 {
        return Err(StepError::Assertion(format!(
            "expected Setup 2 WCS Z-axis ({setup2_z_axis:?}) to be rotated 90° from Setup 1 Z-axis ({setup1_z_axis:?}), got |dot|={:.4}",
            z_dot.abs()
        )));
    }
    if sim2.carried_over_from_setup.as_deref() != Some(expected_src_name) {
        return Err(StepError::Assertion(format!(
            "expected Setup 2 carried_over_from_setup == Some({expected_src_name:?}), got {:?}",
            sim2.carried_over_from_setup
        )));
    }
    let s2_t0_vol = sim2.starting_stock_volume_mm3;
    let s1_end_vol = sim1.remaining_stock_volume_mm3;
    let raw_vol = sim1.initial_stock_volume_mm3;
    if s2_t0_vol >= raw_vol - 1.0 {
        return Err(StepError::Assertion(format!(
            "Setup 2 started from uncut raw stock ({s2_t0_vol:.1} mm³ vs raw {raw_vol:.1} mm³)"
        )));
    }
    let vol_tol = (raw_vol * 0.015).max(5.0);
    if (s2_t0_vol - s1_end_vol).abs() > vol_tol {
        return Err(StepError::Assertion(format!(
            "Setup 2 t=0 stock volume ({s2_t0_vol:.1} mm³) does not match Setup 1 remaining stock ({s1_end_vol:.1} mm³, tol={vol_tol:.1})"
        )));
    }
    Ok(())
}

fn then_setup2_begins_from_setup1_rotated_90_deg(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    if project.setups.len() < 2 {
        return Err(StepError::Assertion(format!(
            "expected >= 2 setups for 90-degree carryover, got {}",
            project.setups.len()
        )));
    }
    if world.driver_sim_results.len() < 2 {
        return Err(StepError::Assertion(format!(
            "expected >= 2 simulated setups, got {}",
            world.driver_sim_results.len()
        )));
    }
    let rs1 = project.setups[0]
        .resolve_with_sketches(cad_doc, &project.sketches, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve setup 1: {e}")))?;
    let rs2 = project.setups[1]
        .resolve_with_sketches(cad_doc, &project.sketches, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve setup 2: {e}")))?;

    verify_90_degree_indexed_carryover_start(
        &world.driver_sim_results[0],
        &world.driver_sim_results[1],
        &project.setups[0].name,
        rs1.frame.z_axis,
        rs2.frame.z_axis,
    )
}
