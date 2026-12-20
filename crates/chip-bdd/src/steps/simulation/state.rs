//! Scenario state carried on [`crate::world::BddWorld`] for stock simulation and
//! crash/gouge verification scenarios.

use chip_gui::panels::simulation::{SimStockDisplayMode, ViewportStockHeatmapLegend};
use chip_math::DisplayUnit;

use crate::{
    driver::DriverSimResult, steps::simulation::standalone_backplot::StandaloneBackplotBddState,
};

/// Captured viewport state for one stock-heatmap mode switch in `surface_speed_and_finish_heatmap.feature`.
#[derive(Debug, Clone)]
pub struct ViewportHeatmapObservation {
    pub requested_mode: SimStockDisplayMode,
    pub active_mode: SimStockDisplayMode,
    pub legend: Option<ViewportStockHeatmapLegend>,
    pub painted_rect: Option<egui::Rect>,
    pub rendered_texts: Vec<String>,
    pub has_stock_visual: bool,
    pub has_surface_finish_report: bool,
    pub analyzed_vertex_count: usize,
}

/// Pending rotary cut case configured prior to running 4th-axis rotary stock simulation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RotarySimCase {
    ValidCuts,
    ChuckIntrusion,
}

/// Stock simulation BDD scenario state stored on `BddWorld`.
#[derive(Debug, Default)]
pub struct SimulationState {
    pub part_size_xyz_mm: [f64; 3],
    pub clamp_strike_sim: Option<DriverSimResult>,
    pub undercut_throat_width_mm: f64,
    pub undercut_slot_width_mm: f64,
    pub undercut_bottom_z_wcs: f64,
    pub undercut_slot_height_mm: f64,
    pub pending_rotary_case: Option<RotarySimCase>,
    pub rotary_valid_sim: Option<DriverSimResult>,
    pub rotary_chuck_sim: Option<DriverSimResult>,
    pub baseline_sim_without_surface_finish: Option<DriverSimResult>,
    pub surface_finish_rerun_sim: Option<DriverSimResult>,
    pub viewport_heatmap_unit: Option<DisplayUnit>,
    pub viewport_heatmap_observations: Vec<ViewportHeatmapObservation>,
    pub backplot: StandaloneBackplotBddState,
    pub p44_m4: super::gpu_and_scrub::GpuScrubP44State,
}

impl SimulationState {
    /// Clones pure-data simulation state for [`crate::prefix_cache::PrefixSnapshot`], returning
    /// `None` if an RAII temporary G-code disk file is held.
    #[must_use]
    pub fn clone_pure_snapshot(&self) -> Option<Self> {
        Some(Self {
            part_size_xyz_mm: self.part_size_xyz_mm,
            clamp_strike_sim: self.clamp_strike_sim.clone(),
            undercut_throat_width_mm: self.undercut_throat_width_mm,
            undercut_slot_width_mm: self.undercut_slot_width_mm,
            undercut_bottom_z_wcs: self.undercut_bottom_z_wcs,
            undercut_slot_height_mm: self.undercut_slot_height_mm,
            pending_rotary_case: self.pending_rotary_case,
            rotary_valid_sim: self.rotary_valid_sim.clone(),
            rotary_chuck_sim: self.rotary_chuck_sim.clone(),
            baseline_sim_without_surface_finish: self.baseline_sim_without_surface_finish.clone(),
            surface_finish_rerun_sim: self.surface_finish_rerun_sim.clone(),
            viewport_heatmap_unit: self.viewport_heatmap_unit,
            viewport_heatmap_observations: self.viewport_heatmap_observations.clone(),
            backplot: self.backplot.clone_pure_snapshot()?,
            p44_m4: self.p44_m4.clone(),
        })
    }
}
