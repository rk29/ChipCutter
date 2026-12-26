//! Multi-setup & two-sided stock carryover BDD steps.

use chip_math::{DVec3, DisplayUnit};

#[cfg(test)]
use crate::driver::DriverSimResult;
use crate::{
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

    world.install_project(project);
    world.driver_sim_results = sims;
    Ok(())
}

fn then_setup2_begins_from_setup1_remaining_stock(world: &mut BddWorld) -> Result<(), StepError> {
    let expected_src_name = world
        .project
        .as_ref()
        .and_then(|p| p.setups.first())
        .map(|s| s.name.clone())
        .ok_or_else(|| StepError::MissingState("setup 1".to_string()))?;

    let sim1 = world
        .query_with_driver(|drv, env| drv.query_simulation_metrics(env, Some(0), false, false))?
        .map_err(|e| {
            StepError::Assertion(format!("Setup 1 query_simulation_metrics failed: {e}"))
        })?;
    let sim2 = world
        .query_with_driver(|drv, env| drv.query_simulation_metrics(env, Some(1), false, false))?
        .map_err(|e| {
            StepError::Assertion(format!("Setup 2 query_simulation_metrics failed: {e}"))
        })?;

    if sim2.carried_over_from_setup.as_deref() != Some(expected_src_name.as_str()) {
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
    let sim1 = world
        .query_with_driver(|drv, env| drv.query_simulation_metrics(env, Some(0), false, false))?
        .map_err(|e| {
            StepError::Assertion(format!("Setup 1 query_simulation_metrics failed: {e}"))
        })?;
    let sim2 = world
        .query_with_driver(|drv, env| drv.query_simulation_metrics(env, Some(1), true, false))?
        .map_err(|e| {
            StepError::Assertion(format!("Setup 2 query_simulation_metrics failed: {e}"))
        })?;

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

    if sim2.stock_kind != "tri_dexel" {
        return Err(StepError::Assertion(format!(
            "Setup 2 did not produce TriDexelStock (got '{}')",
            sim2.stock_kind
        )));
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
#[cfg(test)]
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
    let expected_src_name = world
        .project
        .as_ref()
        .and_then(|p| p.setups.first())
        .map(|s| s.name.clone())
        .ok_or_else(|| StepError::MissingState("setup 1".to_string()))?;

    let insp1 = world
        .query_with_driver(|drv, env| drv.query_setup_inspection(env, 0))?
        .map_err(|e| StepError::Execution(format!("inspect setup 1: {e}")))?;
    let insp2 = world
        .query_with_driver(|drv, env| drv.query_setup_inspection(env, 1))?
        .map_err(|e| StepError::Execution(format!("inspect setup 2: {e}")))?;
    let m1 = world
        .query_with_driver(|drv, env| drv.query_simulation_metrics(env, Some(0), false, false))?
        .map_err(|e| {
            StepError::Assertion(format!("Setup 1 query_simulation_metrics failed: {e}"))
        })?;
    let m2 = world
        .query_with_driver(|drv, env| drv.query_simulation_metrics(env, Some(1), false, false))?
        .map_err(|e| {
            StepError::Assertion(format!("Setup 2 query_simulation_metrics failed: {e}"))
        })?;

    let z1 = DVec3::from_array(insp1.wcs_z_axis);
    let z2 = DVec3::from_array(insp2.wcs_z_axis);
    let z_dot = z1.normalize_or_zero().dot(z2.normalize_or_zero());
    if z_dot.abs() > 1e-3 {
        return Err(StepError::Assertion(format!(
            "expected Setup 2 WCS Z-axis ({z2:?}) to be rotated 90° from Setup 1 Z-axis ({z1:?}), got |dot|={:.4}",
            z_dot.abs()
        )));
    }
    if m2.carried_over_from_setup.as_deref() != Some(expected_src_name.as_str()) {
        return Err(StepError::Assertion(format!(
            "expected Setup 2 carried_over_from_setup == Some({expected_src_name:?}), got {:?}",
            m2.carried_over_from_setup
        )));
    }
    let s2_t0_vol = m2.starting_stock_volume_mm3;
    let s1_end_vol = m1.remaining_stock_volume_mm3;
    let raw_vol = m1.initial_stock_volume_mm3;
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
