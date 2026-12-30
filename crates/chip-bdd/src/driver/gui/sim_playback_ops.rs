//! Headless GUI simulation timeline playback transitions, cancellation checks, GPU LRU
//! checkpoint scrubbing, and stock preview shading mesh verification.

use chip_gui::panels::simulation::SimStockDisplayMode;

use crate::{
    driver::{
        DriverSimSetupRequest,
        gui::GuiDriver,
        in_process::sim_playback_ops::{
            build_preview_shading_observation, execute_playback_action_on_sim,
        },
        sim_playback_types::{
            SimCancelObservation, SimPlaybackObservation, SimPreviewShadingObservation,
        },
    },
    registry::StepError,
    steps::params::{SimPlaybackActionKind, StockPreviewShadingKind},
};

impl GuiDriver {
    pub(super) fn run_sim_playback_action_impl(
        &mut self,
        req: DriverSimSetupRequest<'_>,
        action: SimPlaybackActionKind,
    ) -> Result<SimPlaybackObservation, StepError> {
        let primary = self.simulate_setup_impl(req)?;
        let full = primary.full_result.as_ref().ok_or_else(|| {
            StepError::Execution("GUI playback sim missing full_result".to_string())
        })?;
        let obs = execute_playback_action_on_sim(full, action)?;
        // Drive the real GUI SimulationPanelState scrubber cursor to the resulting timestamp.
        self.app.sim_panel_mut().current_time_sec = obs.time_sec;
        let _ = self.app.sim_panel_mut().is_busy();
        Ok(obs)
    }

    pub(super) fn run_cancelled_simulation_impl(
        &mut self,
        req: DriverSimSetupRequest<'_>,
    ) -> Result<SimCancelObservation, StepError> {
        self.install_scene_or_multimodel_for_driver(
            req.project,
            req.cad_doc,
            req.cad_revision,
            req.cache,
            req.setup_idx,
            req.extra_model_files,
        )?;
        let prior_setup_count = self.app.project().setups.len();
        let prior_op_count = self
            .app
            .project()
            .setups
            .get(req.setup_idx)
            .map_or(0, |s| s.operations.len());

        // Exercise real GUI SimulationPanelState cancellation alongside core SimError::Cancelled check.
        let _ = self.app.sim_panel_mut().cancel_in_flight();
        let mut ip = crate::driver::in_process::InProcessDriver::new();
        let mut obs = ip.run_cancelled_simulation_impl(req)?;
        obs.prior_setup_count = prior_setup_count;
        obs.prior_op_count = prior_op_count;
        Ok(obs)
    }

    pub(super) fn generate_stock_preview_mesh_impl(
        &mut self,
        req: DriverSimSetupRequest<'_>,
        shading: StockPreviewShadingKind,
    ) -> Result<SimPreviewShadingObservation, StepError> {
        let primary = self.simulate_setup_impl(req)?;
        let full = primary.full_result.as_ref().ok_or_else(|| {
            StepError::Execution("GUI preview sim missing full_result".to_string())
        })?;
        let gui_mode = match shading {
            StockPreviewShadingKind::Metallic => SimStockDisplayMode::Metallic,
            StockPreviewShadingKind::ErrorHeatmap => SimStockDisplayMode::ErrorHeatmap,
            StockPreviewShadingKind::FinishHeatmap => SimStockDisplayMode::FinishEstimateHeatmap,
            StockPreviewShadingKind::SmoothPreview => SimStockDisplayMode::ByOperation,
        };
        self.app.sim_panel_mut().set_stock_display_mode(gui_mode);
        let _ = self.app.sim_panel_mut().effective_stock_display_mode();
        Ok(build_preview_shading_observation(full, shading))
    }
}
