//! Scenario state carried on [`crate::world::BddWorld`] for stock simulation and
//! crash/gouge verification scenarios.

use chip_gui::panels::simulation::{SimStockDisplayMode, ViewportStockHeatmapLegend};
use chip_math::DisplayUnit;

use crate::{
    driver::DriverSimResult,
    steps::{
        params::SimResolutionTier, simulation::standalone_backplot::StandaloneBackplotBddState,
    },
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

/// Read-only per-operation toolpath count/bounds snapshot used to verify precondition vs. direct
/// toolpath generation parity.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolpathParitySnapshot {
    pub op_id: String,
    pub segment_count: usize,
    pub cutting_distance_mm: f64,
    pub bounds_min_wcs: [f64; 3],
    pub bounds_max_wcs: [f64; 3],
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
    pub baseline_sim: Option<DriverSimResult>,
    pub last_sim_pass_count: usize,
    pub last_sim_resolution_tier: Option<SimResolutionTier>,
    pub precondition_toolpath_summaries: Vec<ToolpathParitySnapshot>,
    pub direct_toolpath_summaries: Vec<ToolpathParitySnapshot>,
    pub last_config_error: Option<(String, String)>,
    pub baseline_sim_without_surface_finish: Option<DriverSimResult>,
    pub surface_finish_rerun_sim: Option<DriverSimResult>,
    pub viewport_heatmap_unit: Option<DisplayUnit>,
    pub viewport_heatmap_observations: Vec<ViewportHeatmapObservation>,
    pub backplot: StandaloneBackplotBddState,
    pub p44_m4: super::gpu_and_scrub::GpuScrubP44State,
    pub multipart: super::multipart_gouge_and_tabs::MultipartGougeAndTabsState,
    pub playback: super::timeline_playback_and_finish::TimelinePlaybackAndFinishState,
    pub oriented_caliper: super::oriented_stock_and_caliper::OrientedStockAndCaliperState,
    pub rotary_preview: super::rotary_tridexel_and_preview::RotaryTridexelAndPreviewState,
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
            baseline_sim: self.baseline_sim.clone(),
            last_sim_pass_count: self.last_sim_pass_count,
            last_sim_resolution_tier: self.last_sim_resolution_tier,
            precondition_toolpath_summaries: self.precondition_toolpath_summaries.clone(),
            direct_toolpath_summaries: self.direct_toolpath_summaries.clone(),
            last_config_error: self.last_config_error.clone(),
            baseline_sim_without_surface_finish: self.baseline_sim_without_surface_finish.clone(),
            surface_finish_rerun_sim: self.surface_finish_rerun_sim.clone(),
            viewport_heatmap_unit: self.viewport_heatmap_unit,
            viewport_heatmap_observations: self.viewport_heatmap_observations.clone(),
            backplot: self.backplot.clone_pure_snapshot()?,
            p44_m4: self.p44_m4.clone(),
            multipart: self.multipart.clone(),
            playback: self.playback.clone(),
            oriented_caliper: self.oriented_caliper.clone(),
            rotary_preview: self.rotary_preview.clone(),
        })
    }
}
