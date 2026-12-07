//! Scenario state carried on [`crate::world::BddWorld`] for stock simulation and
//! crash/gouge verification scenarios.

use crate::driver::DriverSimResult;

/// Stock simulation BDD scenario state stored on `BddWorld`.
#[derive(Debug, Default)]
pub struct SimulationState {
    pub part_size_xyz_mm: [f64; 3],
    pub allowed_overcut_mm: f64,
    pub shallow_overcut_mm: f64,
    pub clamp_strike_sim: Option<DriverSimResult>,
    pub spoilboard_overcut_sim: Option<DriverSimResult>,
    pub undercut_throat_width_mm: f64,
    pub undercut_slot_width_mm: f64,
    pub undercut_bottom_z_wcs: f64,
    pub undercut_slot_height_mm: f64,
    pub rotary_valid_sim: Option<DriverSimResult>,
    pub rotary_chuck_sim: Option<DriverSimResult>,
    pub baseline_sim_without_surface_finish: Option<DriverSimResult>,
    pub surface_finish_rerun_sim: Option<DriverSimResult>,
}
