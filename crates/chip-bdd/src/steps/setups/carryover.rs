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

fn then_setup2_begins_from_setup1_remaining_stock(world: &mut BddWorld) -> Result<(), StepError> {
    let expected_src_name = require_state!(
        world
            .project_doc()
            .and_then(|p| p.setups.first())
            .map(|s| s.name.clone())
    );

    let sim1 = require_ok!(
        world.query_with_driver(|drv, env| drv.query_simulation_metrics(
            env,
            Some(0),
            false,
            false
        ))?,
        "Setup 1 query_simulation_metrics failed"
    );
    let sim2 = require_ok!(
        world.query_with_driver(|drv, env| drv.query_simulation_metrics(
            env,
            Some(1),
            false,
            false
        ))?,
        "Setup 2 query_simulation_metrics failed"
    );

    ensure_step!(
        sim2.carried_over_from_setup.as_deref() == Some(expected_src_name.as_str()),
        "expected Setup 2 carried_over_from_setup == Some({expected_src_name:?}), got {:?}",
        sim2.carried_over_from_setup
    );

    let s2_t0_vol = sim2.starting_stock_volume_mm3;
    let s1_end_vol = sim1.remaining_stock_volume_mm3;
    let raw_vol = sim1.initial_stock_volume_mm3;

    ensure_step!(
        s2_t0_vol < raw_vol - 1.0,
        "Setup 2 started from uncut raw stock ({s2_t0_vol:.1} mm³ vs raw {raw_vol:.1} mm³)"
    );
    let vol_tol = (raw_vol * 0.015).max(5.0);
    ensure_approx_eq!(
        s2_t0_vol,
        s1_end_vol,
        vol_tol,
        "Setup 2 t=0 stock volume ({s2_t0_vol:.1} mm³) does not match Setup 1 remaining stock ({s1_end_vol:.1} mm³, tol={vol_tol:.1})"
    );

    Ok(())
}

fn then_setup2_preserves_cumulative_removal(world: &mut BddWorld) -> Result<(), StepError> {
    let part_size = world.cursor.require_model_features()?.size_mm;
    let sim1 = require_ok!(
        world.query_with_driver(|drv, env| drv.query_simulation_metrics(
            env,
            Some(0),
            false,
            false
        ))?,
        "Setup 1 query_simulation_metrics failed"
    );
    let sim2 = require_ok!(
        world.query_with_driver(|drv, env| drv.query_simulation_metrics(
            env,
            Some(1),
            true,
            false
        ))?,
        "Setup 2 query_simulation_metrics failed"
    );

    let raw_vol = sim1.initial_stock_volume_mm3;
    let s1_removed = raw_vol - sim1.remaining_stock_volume_mm3;
    let s2_incremental_removed = sim1.remaining_stock_volume_mm3 - sim2.remaining_stock_volume_mm3;
    let cumulative_removed = raw_vol - sim2.remaining_stock_volume_mm3;

    ensure_step!(
        s1_removed > 10.0,
        "Setup 1 removed negligible stock ({s1_removed:.1} mm³)"
    );
    ensure_step!(
        s2_incremental_removed > 10.0,
        "Setup 2 removed negligible additional stock ({s2_incremental_removed:.1} mm³)"
    );

    ensure_step!(
        sim2.stock_kind == "tri_dexel",
        "Setup 2 did not produce TriDexelStock (got '{}')",
        sim2.stock_kind
    );
    let expected_vol_min = part_size.x * part_size.y * part_size.z * 0.90;
    ensure_step!(
        sim2.remaining_stock_volume_mm3 >= expected_vol_min,
        "Setup 2 remaining volume {:.1} mm³ fell below expected part volume {:.1} mm³",
        sim2.remaining_stock_volume_mm3,
        expected_vol_min
    );
    ensure_step!(
        cumulative_removed > s1_removed.max(s2_incremental_removed),
        "cumulative removed ({cumulative_removed:.1} mm³) did not exceed both individual setups ({s1_removed:.1}, {s2_incremental_removed:.1})"
    );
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
    ensure_step!(
        z_dot.abs() <= 1e-3,
        "expected Setup 2 WCS Z-axis ({setup2_z_axis:?}) to be rotated 90° from Setup 1 Z-axis ({setup1_z_axis:?}), got |dot|={:.4}",
        z_dot.abs()
    );
    ensure_step!(
        sim2.carried_over_from_setup.as_deref() == Some(expected_src_name),
        "expected Setup 2 carried_over_from_setup == Some({expected_src_name:?}), got {:?}",
        sim2.carried_over_from_setup
    );
    let s2_t0_vol = sim2.starting_stock_volume_mm3;
    let s1_end_vol = sim1.remaining_stock_volume_mm3;
    let raw_vol = sim1.initial_stock_volume_mm3;
    ensure_step!(
        s2_t0_vol < raw_vol - 1.0,
        "Setup 2 started from uncut raw stock ({s2_t0_vol:.1} mm³ vs raw {raw_vol:.1} mm³)"
    );
    let vol_tol = (raw_vol * 0.015).max(5.0);
    ensure_approx_eq!(
        s2_t0_vol,
        s1_end_vol,
        vol_tol,
        "Setup 2 t=0 stock volume ({s2_t0_vol:.1} mm³) does not match Setup 1 remaining stock ({s1_end_vol:.1} mm³, tol={vol_tol:.1})"
    );
    Ok(())
}

fn then_setup2_begins_from_setup1_rotated_90_deg(world: &mut BddWorld) -> Result<(), StepError> {
    let expected_src_name = require_state!(
        world
            .project_doc()
            .and_then(|p| p.setups.first())
            .map(|s| s.name.clone())
    );

    let insp1 = world
        .query_with_driver(|drv, env| drv.query_setup_inspection(env, 0))?
        .map_err(|e| StepError::Execution(format!("inspect setup 1: {e}")))?;
    let insp2 = world
        .query_with_driver(|drv, env| drv.query_setup_inspection(env, 1))?
        .map_err(|e| StepError::Execution(format!("inspect setup 2: {e}")))?;
    let m1 = require_ok!(
        world.query_with_driver(|drv, env| drv.query_simulation_metrics(
            env,
            Some(0),
            false,
            false
        ))?,
        "Setup 1 query_simulation_metrics failed"
    );
    let m2 = require_ok!(
        world.query_with_driver(|drv, env| drv.query_simulation_metrics(
            env,
            Some(1),
            false,
            false
        ))?,
        "Setup 2 query_simulation_metrics failed"
    );

    let z1 = DVec3::from_array(insp1.wcs_z_axis);
    let z2 = DVec3::from_array(insp2.wcs_z_axis);
    let z_dot = z1.normalize_or_zero().dot(z2.normalize_or_zero());
    ensure_step!(
        z_dot.abs() <= 1e-3,
        "expected Setup 2 WCS Z-axis ({z2:?}) to be rotated 90° from Setup 1 Z-axis ({z1:?}), got |dot|={:.4}",
        z_dot.abs()
    );
    ensure_step!(
        m2.carried_over_from_setup.as_deref() == Some(expected_src_name.as_str()),
        "expected Setup 2 carried_over_from_setup == Some({expected_src_name:?}), got {:?}",
        m2.carried_over_from_setup
    );
    let s2_t0_vol = m2.starting_stock_volume_mm3;
    let s1_end_vol = m1.remaining_stock_volume_mm3;
    let raw_vol = m1.initial_stock_volume_mm3;
    ensure_step!(
        s2_t0_vol < raw_vol - 1.0,
        "Setup 2 started from uncut raw stock ({s2_t0_vol:.1} mm³ vs raw {raw_vol:.1} mm³)"
    );
    let vol_tol = (raw_vol * 0.015).max(5.0);
    ensure_approx_eq!(
        s2_t0_vol,
        s1_end_vol,
        vol_tol,
        "Setup 2 t=0 stock volume ({s2_t0_vol:.1} mm³) does not match Setup 1 remaining stock ({s1_end_vol:.1} mm³, tol={vol_tol:.1})"
    );
    Ok(())
}
