//! Phase 54 (`p54-m5`) `GuiDriver` implementations observing desktop GUI readouts strictly via
//! `ChipCutterApp::observe_*_headless` / `probe_simulated_stock_headless` /
//! `set_operation_bottom_z_from_measure_headless` / `undo_headless` with real rendered frames
//! and zero direct `app.project_mut()` mutation.

use std::sync::Arc;

use chip_cad::CadDocument;
use chip_gui::WorkspacePane;
use chip_project::{CommandError, CommandOutcome, ProjectDocument, QueryError, ToolpathCache};

use super::GuiDriver;
use crate::{
    builders::gui_harness::pump_ui_frame,
    driver::measurement_queries_types::{
        CadMeasureTargetSpec, CadMeasurementReport, CadModelInspectionReport, DriverQueryEnv,
        SetOperationBottomHeightRequest, SetupClearanceReport, SetupInspectionReport,
        SetupToolpathSummaryReport, SimulationMetricsReport, SketchInspectionReport,
        StockCaliperProbe, StockCaliperReport, ToolProfileReport, ToolpathInspectionReport,
    },
    registry::StepError,
};

const GUI_QUERY_SCREEN: egui::Vec2 = egui::vec2(520.0, 960.0);

impl GuiDriver {
    fn sync_scene_for_p54_query(
        &mut self,
        env: &DriverQueryEnv<'_>,
        setup_idx: usize,
        preserve_live_sim: bool,
    ) -> Result<(), StepError> {
        if preserve_live_sim && self.has_live_sim_state {
            return Ok(());
        }
        let default_proj;
        let project = match env.project {
            Some(p) => p,
            None => {
                default_proj = ProjectDocument::default();
                &default_proj
            }
        };
        let clamped_setup = setup_idx.min(project.setups.len().saturating_sub(1));
        if let Some(cad) = env.cad_doc {
            self.install_scene_or_multimodel_for_driver(
                project,
                cad,
                env.cad_revision,
                env.toolpath_cache,
                clamped_setup,
                (!env.model_files.is_empty()).then_some(env.model_files),
            )?;
        } else {
            self.app
                .install_headless_project_only(project.clone(), env.project_dir, clamped_setup);
        }
        if let Some(dir) = env.project_dir {
            self.app.set_project_dir_headless(Some(dir));
        }
        Ok(())
    }

    fn pump_inspector_frame(&mut self) {
        let _ = pump_ui_frame(&self.ctx, GUI_QUERY_SCREEN, 1.0, vec![], |ui| {
            self.app
                .render_headless_single_pane(ui, WorkspacePane::Inspector);
        });
    }

    pub(super) fn query_cad_inspection_impl(
        &mut self,
        env: &DriverQueryEnv<'_>,
        model_key: Option<&str>,
        include_topology: bool,
        expansion_seed_face: Option<u32>,
    ) -> Result<Result<CadModelInspectionReport, QueryError>, StepError> {
        self.sync_scene_for_p54_query(env, 0, false)?;
        self.pump_inspector_frame();
        Ok(self.app.observe_cad_model_inspection_headless(
            model_key,
            include_topology,
            expansion_seed_face,
        ))
    }

    pub(super) fn query_cad_measure_impl(
        &mut self,
        env: &DriverQueryEnv<'_>,
        setup_idx: Option<usize>,
        target_a: CadMeasureTargetSpec,
        target_b: Option<CadMeasureTargetSpec>,
    ) -> Result<Result<CadMeasurementReport, QueryError>, StepError> {
        self.sync_scene_for_p54_query(env, setup_idx.unwrap_or(0), false)?;
        self.pump_inspector_frame();
        Ok(self
            .app
            .observe_cad_measure_headless(setup_idx, target_a, target_b))
    }

    pub(super) fn query_setup_inspection_impl(
        &mut self,
        env: &DriverQueryEnv<'_>,
        setup_idx: usize,
    ) -> Result<Result<SetupInspectionReport, QueryError>, StepError> {
        self.sync_scene_for_p54_query(env, setup_idx, false)?;
        self.pump_inspector_frame();
        Ok(self.app.observe_setup_inspection_headless(setup_idx))
    }

    pub(super) fn query_toolpath_summary_impl(
        &mut self,
        env: &DriverQueryEnv<'_>,
        setup_idx: usize,
        op_idx: Option<usize>,
    ) -> Result<Result<SetupToolpathSummaryReport, QueryError>, StepError> {
        self.sync_scene_for_p54_query(env, setup_idx, false)?;
        self.pump_inspector_frame();
        Ok(self
            .app
            .observe_toolpath_summary_headless(setup_idx, op_idx))
    }

    pub(super) fn query_toolpath_inspection_impl(
        &mut self,
        env: &DriverQueryEnv<'_>,
        setup_idx: usize,
        op_idx: usize,
        include_clearances: bool,
    ) -> Result<Result<ToolpathInspectionReport, QueryError>, StepError> {
        self.sync_scene_for_p54_query(env, setup_idx, false)?;
        self.pump_inspector_frame();
        Ok(self
            .app
            .observe_toolpath_inspection_headless(setup_idx, op_idx, include_clearances))
    }

    pub(super) fn query_simulation_metrics_impl(
        &mut self,
        env: &DriverQueryEnv<'_>,
        setup_idx: Option<usize>,
        include_multi_setup: bool,
        include_surface_finish: bool,
    ) -> Result<Result<SimulationMetricsReport, QueryError>, StepError> {
        self.sync_scene_for_p54_query(env, setup_idx.unwrap_or(0), true)?;
        if !self.has_live_sim_state && !env.sim_results.is_empty() {
            let idx = setup_idx.unwrap_or(env.sim_results.len().saturating_sub(1));
            if let Some(sim) = env.sim_results.get(idx) {
                self.app
                    .sim_panel_mut()
                    .install_headless_result(idx, Arc::new(sim.clone()));
            }
        }
        let _ = pump_ui_frame(&self.ctx, GUI_QUERY_SCREEN, 1.0, vec![], |ui| {
            self.app
                .render_headless_single_pane(ui, WorkspacePane::SimulationTimeline);
        });
        Ok(self.app.observe_simulation_metrics_headless(
            setup_idx,
            include_multi_setup,
            include_surface_finish,
        ))
    }

    pub(super) fn probe_simulated_stock_impl(
        &mut self,
        env: &DriverQueryEnv<'_>,
        setup_idx: usize,
        probe: StockCaliperProbe,
    ) -> Result<Result<StockCaliperReport, QueryError>, StepError> {
        self.sync_scene_for_p54_query(env, setup_idx, true)?;
        if !self.has_live_sim_state
            && let Some(sim) = env.sim_results.get(setup_idx)
        {
            self.app
                .sim_panel_mut()
                .install_headless_result(setup_idx, Arc::new(sim.clone()));
        }
        let res = self.app.probe_simulated_stock_headless(setup_idx, probe);
        self.pump_inspector_frame();
        Ok(res)
    }

    pub(super) fn query_setup_clearances_impl(
        &mut self,
        env: &DriverQueryEnv<'_>,
        setup_idx: usize,
    ) -> Result<Result<SetupClearanceReport, QueryError>, StepError> {
        self.sync_scene_for_p54_query(env, setup_idx, false)?;
        self.pump_inspector_frame();
        Ok(self.app.observe_setup_clearances_headless(setup_idx))
    }

    pub(super) fn query_sketch_inspection_impl(
        &mut self,
        env: &DriverQueryEnv<'_>,
        sketch_id: &str,
        measure_pair: Option<(usize, usize)>,
        setup_idx: Option<usize>,
    ) -> Result<Result<SketchInspectionReport, QueryError>, StepError> {
        self.sync_scene_for_p54_query(env, setup_idx.unwrap_or(0), false)?;
        self.pump_inspector_frame();
        Ok(self
            .app
            .observe_sketch_inspection_headless(sketch_id, measure_pair, setup_idx))
    }

    pub(super) fn query_tool_profile_impl(
        &mut self,
        env: &DriverQueryEnv<'_>,
        tool_id: &str,
        probe_dz_mm: &[f64],
    ) -> Result<Result<ToolProfileReport, QueryError>, StepError> {
        self.sync_scene_for_p54_query(env, 0, false)?;
        let res = self.app.observe_tool_profile_headless(tool_id, probe_dz_mm);
        self.pump_inspector_frame();
        Ok(res)
    }

    pub(super) fn apply_measured_operation_bottom_height_impl(
        &mut self,
        project: &mut ProjectDocument,
        cad_doc: Option<&CadDocument>,
        cad_revision: u64,
        cache: &ToolpathCache,
        req: SetOperationBottomHeightRequest,
    ) -> Result<Result<CommandOutcome, CommandError>, StepError> {
        if !self.dirty_live_gui_state {
            if let Some(cad) = cad_doc {
                self.app.install_headless_scene(
                    project.clone(),
                    Arc::new(cad.clone()),
                    cad_revision,
                    cache.clone(),
                    req.setup_idx.min(project.setups.len().saturating_sub(1)),
                );
            } else {
                self.app.install_headless_project_only(
                    project.clone(),
                    None,
                    req.setup_idx.min(project.setups.len().saturating_sub(1)),
                );
            }
            self.dirty_live_gui_state = true;
        }
        let outcome = self.app.set_operation_bottom_z_from_measure_headless(
            req.setup_idx,
            req.op_idx,
            req.z_wcs,
        );
        self.pump_inspector_frame();
        if outcome.is_ok() {
            *project = self.app.project().clone();
        }
        Ok(outcome)
    }

    pub(super) fn undo_measured_operation_bottom_height_impl(
        &mut self,
        project: &mut ProjectDocument,
    ) -> Result<Option<String>, StepError> {
        let undone = self.app.undo_headless();
        self.pump_inspector_frame();
        *project = self.app.project().clone();
        Ok(undone.then(|| "Undo Set Operation Bottom Height".to_string()))
    }
}
