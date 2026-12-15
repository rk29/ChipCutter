//! Headless toolpath generation, material-removal simulation, preview mesh extraction, and
//! G-code post-processing pipeline hooks on [`ChipCutterApp`].

use std::{path::Path, sync::Arc, time::Duration};

use chip_cad::CadDocument;
use chip_cam::{
    FixturePlateClamp, FixturePlatePin, GeneratedToolpath, OperationStatus, ResolvedSetup, Setup,
    resolve_setup_fixtures_parametric,
};
use chip_post::{PostError, PostOutputFile, PostProfile};
use chip_project::{
    BatchExportSummary, GenerationProgressSnapshot, ToolpathCache, collect_ready_setup_operations,
    create_and_link_shared_avoid, detach_shared_avoid_to_local, export_all_setups_to_dir,
    move_operation_to_slot, move_sketch_to_slot_in_project, promote_local_avoid_to_shared,
    remove_plate_hardware, resolve_setup_kinematics, setup_requires_volumetric_sim,
    update_plate_clamp, update_plate_dowel_pin,
};
use chip_sim::{
    SetupSimulationInput, SetupSimulationResult, SimComputeBackendChoice, SimEngineKind,
    SimOperationInput, SimResolution, SimStockMesh, SimVerificationConfig, SurfaceFinishReport,
    TriDexelStock, extract_tridexel_target_from_cad, run_setup_simulation,
    stock_shape_spec_from_cam,
};

use crate::{
    app::ChipCutterApp,
    panels::simulation::{
        SimPanelCtx, SimStockDisplayMode, SimTriggerArgs, SimulationPanelState,
        ViewportStockHeatmapLegend,
    },
    viewport::draw_sim_heatmap_legend_overlay,
};

/// Result of filtered headless toolpath generation through [`ChipCutterApp::generate_filtered_and_wait_headless`].
#[derive(Debug, Default)]
pub struct HeadlessGenerateOutcome {
    pub generated: Vec<(String, String, Arc<GeneratedToolpath>)>,
    pub errors: Vec<(String, String)>,
}

/// Observation of asynchronous background toolpath generation through [`ChipCutterApp::workers.dispatcher`].
#[derive(Debug, Default)]
pub struct HeadlessBackgroundGenObservation {
    pub queued_count: usize,
    pub progress_snapshots: Vec<GenerationProgressSnapshot>,
    pub event_logs: Vec<String>,
    pub elapsed_ms: u64,
    pub idle_at_end: bool,
}

/// Observation of cancelling an in-flight background generation batch through [`ChipCutterApp::workers.dispatcher`].
#[derive(Debug, Default)]
pub struct HeadlessBackgroundCancelObservation {
    pub queued_count: usize,
    pub in_flight_before_cancel: usize,
    pub cancelled_count: usize,
    pub idle_after_cancel: bool,
    pub event_logs: Vec<String>,
}

/// Options for [`ChipCutterApp::simulate_setup_with_options_headless`].
pub struct HeadlessSimOptions<'a> {
    pub engine: SimEngineKind,
    pub resolution: SimResolution,
    pub backend_choice: SimComputeBackendChoice,
    pub verify_config: SimVerificationConfig,
    pub initial_stock_from_part: bool,
    pub tolerance_mm: Option<f64>,
    pub cl_override: Option<&'a [(String, GeneratedToolpath)]>,
    pub auto_generate_if_needed: bool,
}

struct DirectSimParams<'a> {
    setup_idx: usize,
    opts: &'a HeadlessSimOptions<'a>,
    engine: SimEngineKind,
    initial_stock: Option<&'a TriDexelStock>,
    err_prefix: &'a str,
}

fn setup_matches_filter(setup: &Setup, setup_idx: usize, filter: &str) -> bool {
    filter.eq_ignore_ascii_case(&setup.id)
        || filter.eq_ignore_ascii_case(&setup.name)
        || filter.parse::<usize>().is_ok_and(|i| i == setup_idx)
}

impl ChipCutterApp {
    fn run_direct_setup_simulation(
        &self,
        params: &DirectSimParams<'_>,
        cad_doc: &CadDocument,
        resolved: &ResolvedSetup,
        sim_ops: &[SimOperationInput<'_>],
    ) -> Result<SetupSimulationResult, String> {
        let setup = &self.project.setups[params.setup_idx];
        let resolved_fixtures = if setup.fixtures.iter().any(|f| f.enabled) {
            resolve_setup_fixtures_parametric(setup, resolved, self.project.display_units)
                .map_err(|e| format!("resolve fixtures: {e}"))?
        } else {
            Vec::new()
        };
        let mut input = SetupSimulationInput::new(cad_doc, resolved, sim_ops);
        input.target_bodies = &setup.target_bodies;
        input.fixtures = &resolved_fixtures;
        input.resolution = params.opts.resolution;
        input.engine = params.engine;
        input.backend_choice = params.opts.backend_choice;
        input.verify_config = params.opts.verify_config;
        input.kinematics =
            resolve_setup_kinematics(&self.project, params.setup_idx, self.active_project_dir());
        input.initial_stock = params.initial_stock;
        run_setup_simulation(&input).map_err(|e| format!("{}: {e}", params.err_prefix))
    }

    /// Read-only access to the app's content-addressed [`ToolpathCache`].
    pub fn toolpath_cache(&self) -> &ToolpathCache {
        &self.toolpath_cache
    }

    /// Mutable access to the active [`SimulationPanelState`].
    pub fn sim_panel_mut(&mut self) -> &mut SimulationPanelState {
        &mut self.sim_panel
    }

    /// Returns the active 3D simulation stock display mode.
    #[must_use]
    pub fn sim_stock_display_mode(&self) -> SimStockDisplayMode {
        self.sim_panel.effective_stock_display_mode()
    }

    /// Sets the active 3D simulation stock display mode and resolves the resulting stock mesh,
    /// surface-finish analysis, and viewport highlight state synchronously for deterministic
    /// headless & BDD verification.
    pub fn set_sim_stock_display_mode_headless(&mut self, mode: SimStockDisplayMode) {
        self.sim_panel.show_simulation = true;
        self.sim_panel.show_machined_stock = true;
        self.sim_panel.set_stock_display_mode(mode);
        let setup_idx = self.selection.active_setup_idx;
        let vis = self
            .sim_panel
            .resolve_viewport_visuals_sync(&self.project, setup_idx);
        self.highlight.sim_active = vis.sim_active;
        self.highlight.sim_stock_source = vis.stock;
        self.highlight.sim_tool_mesh = vis.cutter;
        self.highlight.sim_trail_limit = vis.trail_limit;
    }

    /// Returns the latest cached or result-embedded [`SurfaceFinishReport`] on [`SimulationPanelState`].
    #[must_use]
    pub fn active_surface_finish_report(&self) -> Option<&SurfaceFinishReport> {
        self.sim_panel.active_surface_finish_report()
    }

    /// Returns the active floating 3D viewport stock-heatmap legend snapshot when a stock heatmap
    /// (`ErrorHeatmap`, `CuttingSpeedHeatmap`, or `FinishEstimateHeatmap`) is active.
    #[must_use]
    pub fn active_sim_heatmap_legend(&self) -> Option<ViewportStockHeatmapLegend> {
        self.sim_panel
            .active_viewport_heatmap_legend(&self.project, self.selection.active_setup_idx)
    }

    /// Draws the floating 3D viewport stock-heatmap legend pill into `ui` over `viewport_rect`
    /// and returns its painted outer [`egui::Rect`] (or `None` if no stock heatmap is active).
    pub fn draw_sim_heatmap_legend_headless(
        &self,
        ui: &mut egui::Ui,
        viewport_rect: egui::Rect,
    ) -> Option<egui::Rect> {
        let legend = self.active_sim_heatmap_legend()?;
        draw_sim_heatmap_legend_overlay(ui, viewport_rect, &legend, 0.0)
    }

    /// Draws the `[Simulation Timeline]` panel into `ui` for headless UI / layout-stability testing.
    pub fn draw_sim_panel_headless(&mut self, ui: &mut egui::Ui) {
        let eff = self.effective_cad_arc();
        let cad_doc = eff.as_ref().map(|(d, _)| d);
        let cad_rev = eff.as_ref().map_or(0, |(_, r)| *r);
        let proj_dir = self.active_project_dir().map(Path::to_path_buf);
        let _ = self.sim_panel.show_ui(
            ui,
            SimPanelCtx {
                project: &self.project,
                setup_idx: self.selection.active_setup_idx,
                cad_doc,
                cad_revision: cad_rev,
                cache: &self.toolpath_cache,
                project_dir: proj_dir.as_deref(),
                preloaded_fixture_models: Some(&self.assets.fixture_models),
                logs: &mut self.logs,
            },
        );
    }

    /// Triggers dirty toolpath generation through the real GUI [`chip_project::JobDispatcher`] and
    /// polls [`Self::poll_background_jobs`] until all worker tasks settle or `timeout` elapses.
    #[cfg(test)]
    pub fn generate_and_wait_headless(
        &mut self,
        ctx: &egui::Context,
        timeout: Duration,
    ) -> Result<(), String> {
        if self.effective_cad_arc().is_none() {
            return Err(
                "Cannot generate toolpaths: load a STEP model or 2D Sketch first.".to_string(),
            );
        }
        self.overlay_prefs.auto_sim_after_gen = false;
        self.trigger_generate_dirty(None, None);
        if let Err(err) = self.poll_until_settled(
            ctx,
            timeout,
            |app| app.workers.dispatcher.is_busy(),
            "toolpath generation",
        ) {
            self.workers.dispatcher.reset();
            return Err(err);
        }
        Ok(())
    }

    /// Triggers dirty toolpath generation through the GUI [`chip_project::JobDispatcher`] with
    /// optional setup/operation filters, polls until settled, and returns generated toolpaths plus
    /// any operation errors.
    pub fn generate_filtered_and_wait_headless(
        &mut self,
        ctx: &egui::Context,
        setup_filter: Option<&str>,
        op_filter: Option<&str>,
        timeout: Duration,
    ) -> Result<HeadlessGenerateOutcome, String> {
        let Some((_, cad_rev)) = self.effective_cad_arc() else {
            return Err(
                "Cannot generate toolpaths: load a STEP model or 2D Sketch first.".to_string(),
            );
        };

        // Resolve matching (setup_idx, op_idx) pairs without altering Rest DAG upstream semantics.
        let mut matched_targets: Vec<(usize, usize)> = Vec::new();
        for (s_idx, setup) in self.project.setups.iter().enumerate() {
            let s_match = setup_filter.is_none_or(|sf| setup_matches_filter(setup, s_idx, sf));
            if !s_match {
                continue;
            }
            for (o_idx, op) in setup.operations.iter().enumerate() {
                if op.suppressed {
                    continue;
                }
                let o_match = op_filter.is_none_or(|of| {
                    of.eq_ignore_ascii_case(&op.id) || of.eq_ignore_ascii_case(&op.name)
                });
                if o_match {
                    matched_targets.push((s_idx, o_idx));
                }
            }
        }

        if matched_targets.is_empty() {
            return Ok(HeadlessGenerateOutcome::default());
        }

        self.overlay_prefs.auto_sim_after_gen = false;
        let has_filter = setup_filter.is_some() || op_filter.is_some();
        if !has_filter {
            self.trigger_generate_dirty(None, None);
        } else if let Some(sf) = setup_filter
            && op_filter.is_none()
        {
            let matching_setups: Vec<usize> = self
                .project
                .setups
                .iter()
                .enumerate()
                .filter(|(s_idx, setup)| setup_matches_filter(setup, *s_idx, sf))
                .map(|(s_idx, _)| s_idx)
                .collect();
            for s_idx in matching_setups {
                self.trigger_generate_dirty(Some(s_idx), None);
            }
        } else {
            let targets: Vec<(usize, String)> = matched_targets
                .iter()
                .map(|&(s_idx, o_idx)| {
                    (
                        s_idx,
                        self.project.setups[s_idx].operations[o_idx].id.clone(),
                    )
                })
                .collect();
            for (s_idx, op_id) in targets {
                self.trigger_generate_dirty(Some(s_idx), Some(&op_id));
            }
        }

        if let Err(err) = self.poll_until_settled(
            ctx,
            timeout,
            |app| app.workers.dispatcher.is_busy(),
            "toolpath generation",
        ) {
            self.workers.dispatcher.reset();
            return Err(err);
        }

        let snap = self.toolpath_cache.snapshot_hashes(&self.project, cad_rev);
        let mut generated = Vec::new();
        let mut errors = Vec::new();
        for &(s_idx, o_idx) in &matched_targets {
            let setup = &self.project.setups[s_idx];
            let op = &setup.operations[o_idx];
            let scope = format!("Setup '{}' -> Op '{}'", setup.name, op.name);
            if let Some(hash) = snap.op_hash(s_idx, o_idx) {
                if let Some(tp) = self.toolpath_cache.get(&op.id, hash) {
                    generated.push((scope, op.id.clone(), tp));
                } else if let Some(err_msg) = self.toolpath_cache.get_error(&op.id, hash) {
                    errors.push((scope, err_msg.to_string()));
                } else if let OperationStatus::Error { message } = &op.runtime_status {
                    errors.push((scope, message.clone()));
                }
            }
        }
        Ok(HeadlessGenerateOutcome { generated, errors })
    }

    /// Runs single-setup simulation through [`SimulationPanelState::trigger_simulation`], polls
    /// background workers until settled, and returns the completed [`SetupSimulationResult`].
    pub fn simulate_setup_and_wait_headless(
        &mut self,
        ctx: &egui::Context,
        setup_idx: usize,
        engine: SimEngineKind,
        resolution: SimResolution,
        verify_config: SimVerificationConfig,
        timeout: Duration,
    ) -> Result<SetupSimulationResult, String> {
        self.validate_setup_idx(setup_idx)?;
        self.assets
            .sync_active_setup_composed_model(&self.project, setup_idx);
        let part_cads = self.assets.part_cad_docs(&self.project);
        self.sim_panel
            .set_part_cads((!part_cads.is_empty()).then_some(part_cads));
        let (cad_doc, cad_rev) = self
            .effective_cad_arc()
            .ok_or_else(|| "Cannot simulate: load a STEP model or 2D Sketch first.".to_string())?;
        let proj_dir = self.active_project_dir().map(Path::to_path_buf);

        self.sim_panel.engine = engine;
        self.sim_panel.resolution = resolution;
        self.sim_panel.verify_config = verify_config;
        self.sim_panel.active_result = None;
        self.sim_panel.last_error = None;

        self.sim_panel.trigger_simulation(SimTriggerArgs {
            project: &self.project,
            setup_idx,
            cad_doc,
            cad_revision: cad_rev,
            cache: &self.toolpath_cache,
            project_dir: proj_dir.as_deref(),
            preloaded_fixture_models: Some(&self.assets.fixture_models),
            egui_ctx: ctx.clone(),
            logs: &mut self.logs,
        });

        let what = format!("simulation for setup {setup_idx}");
        if let Err(err) =
            self.poll_until_settled(ctx, timeout, |app| app.sim_panel.is_busy(), &what)
        {
            let _ = self.sim_panel.cancel_in_flight();
            return Err(err);
        }
        if let Some(err) = self.sim_panel.last_error.clone() {
            return Err(err);
        }
        self.sim_panel
            .active_result
            .as_deref()
            .cloned()
            .ok_or_else(|| format!("simulation for setup {setup_idx} produced no result"))
    }

    /// Runs single-setup simulation with full options (including CPU backend override, auto
    /// dirty-generation when needed, initial-stock-from-part, synthetic CL override, and tolerance
    /// override), installing the settled result on [`SimulationPanelState`].
    pub fn simulate_setup_with_options_headless(
        &mut self,
        ctx: &egui::Context,
        setup_idx: usize,
        opts: &HeadlessSimOptions<'_>,
        timeout: Duration,
    ) -> Result<SetupSimulationResult, String> {
        self.validate_setup_idx(setup_idx)?;
        let (cad_doc, cad_rev) = self
            .effective_cad_arc()
            .ok_or_else(|| "Cannot simulate: load a STEP model or 2D Sketch first.".to_string())?;

        self.sim_panel.backend_choice = opts.backend_choice;
        self.sim_panel.engine = opts.engine;
        self.sim_panel.resolution = opts.resolution;
        self.sim_panel.verify_config = opts.verify_config;

        if opts.cl_override.is_none() && opts.auto_generate_if_needed {
            let needs_gen = {
                let snap = self.toolpath_cache.snapshot_hashes(&self.project, cad_rev);
                self.project.setups[setup_idx]
                    .operations
                    .iter()
                    .enumerate()
                    .any(|(o_idx, op)| {
                        !op.suppressed
                            && snap
                                .op_hash(setup_idx, o_idx)
                                .is_none_or(|h| self.toolpath_cache.get(&op.id, h).is_none())
                    })
            };
            if needs_gen {
                let setup_id = self.project.setups[setup_idx].id.clone();
                let outcome =
                    self.generate_filtered_and_wait_headless(ctx, Some(&setup_id), None, timeout)?;
                if !outcome.errors.is_empty() {
                    return Err(format!(
                        "auto-generation before simulation failed: {:?}",
                        outcome.errors
                    ));
                }
            }
        }

        let mut sim = if let Some(cl_ops) = opts.cl_override {
            self.selection.active_setup_idx = setup_idx;
            let resolved = self
                .resolve_active_setup_headless()
                .map_err(|e| format!("resolve setup for cl sim: {e}"))?;
            let res = {
                let setup = &self.project.setups[setup_idx];
                let mut sim_ops = Vec::with_capacity(cl_ops.len());
                for (op_id, tp) in cl_ops {
                    let op = setup
                        .operations
                        .iter()
                        .find(|o| &o.id == op_id)
                        .ok_or_else(|| format!("missing op '{op_id}'"))?;
                    let tid = op
                        .tool_id
                        .as_ref()
                        .ok_or_else(|| format!("missing tool_id on op '{op_id}'"))?;
                    let tool = self
                        .project
                        .tool(tid)
                        .ok_or_else(|| format!("missing tool '{}'", tid.0))?;
                    sim_ops.push(SimOperationInput::from_operation(op, tool, tp));
                }
                let params = DirectSimParams {
                    setup_idx,
                    opts,
                    engine: opts.engine,
                    initial_stock: None,
                    err_prefix: "cl override sim failed",
                };
                self.run_direct_setup_simulation(&params, cad_doc.as_ref(), &resolved, &sim_ops)?
            };
            self.sim_panel
                .install_headless_result(setup_idx, Arc::new(res.clone()));
            res
        } else if opts.initial_stock_from_part {
            self.selection.active_setup_idx = setup_idx;
            let resolved = self
                .resolve_active_setup_headless()
                .map_err(|e| format!("resolve setup for part sim: {e}"))?;
            let template = TriDexelStock::from_stock_spec(
                &stock_shape_spec_from_cam(&resolved.stock),
                opts.resolution,
            )
            .map_err(|e| format!("build TriDexel template: {e}"))?;
            let init_stock = extract_tridexel_target_from_cad(
                cad_doc.as_ref(),
                &resolved,
                &self.project.setups[setup_idx].target_bodies,
                &template,
            )
            .ok_or_else(|| "extract machined part stock failed".to_string())?;
            let res = {
                let ready = collect_ready_setup_operations(
                    &self.project,
                    setup_idx,
                    &self.toolpath_cache,
                    cad_rev,
                );
                let sim_ops: Vec<SimOperationInput<'_>> = ready
                    .iter()
                    .map(|item| {
                        SimOperationInput::from_operation(
                            item.op,
                            item.tool,
                            item.toolpath.as_ref(),
                        )
                    })
                    .collect();
                let params = DirectSimParams {
                    setup_idx,
                    opts,
                    engine: SimEngineKind::TriDexel,
                    initial_stock: Some(&init_stock),
                    err_prefix: "machined-part sim failed",
                };
                self.run_direct_setup_simulation(&params, cad_doc.as_ref(), &resolved, &sim_ops)?
            };
            self.sim_panel
                .install_headless_result(setup_idx, Arc::new(res.clone()));
            res
        } else {
            self.simulate_setup_and_wait_headless(
                ctx,
                setup_idx,
                opts.engine,
                opts.resolution,
                opts.verify_config,
                timeout,
            )?
        };

        if let Some(tol) = opts.tolerance_mm {
            self.sim_panel.heatmap_tolerance_mm = tol;
            if let Some(recomputed) = sim.compute_error_report_at_tolerance(tol) {
                sim.error_report = Some(recomputed);
                self.sim_panel
                    .install_headless_result(setup_idx, Arc::new(sim.clone()));
            }
        }
        Ok(sim)
    }

    /// Runs sequential multi-setup simulation (preserving volumetric Tri-Dexel carryover chains)
    /// through [`SimulationPanelState::trigger_simulate_all_setups`] and waits until settled.
    pub fn simulate_all_setups_and_wait_headless(
        &mut self,
        ctx: &egui::Context,
        timeout: Duration,
    ) -> Result<Vec<SetupSimulationResult>, String> {
        self.assets
            .sync_active_setup_composed_model(&self.project, self.selection.active_setup_idx);
        let part_cads = self.assets.part_cad_docs(&self.project);
        self.sim_panel
            .set_part_cads((!part_cads.is_empty()).then_some(part_cads));
        let (cad_doc, cad_rev) = self
            .effective_cad_arc()
            .ok_or_else(|| "Cannot simulate: load a STEP model or 2D Sketch first.".to_string())?;
        let proj_dir = self.active_project_dir().map(Path::to_path_buf);

        if self.project.setups.iter().enumerate().any(|(idx, s)| {
            s.carryover_from_setup_id.is_some() || setup_requires_volumetric_sim(&self.project, idx)
        }) {
            self.sim_panel.engine = SimEngineKind::TriDexel;
        }
        self.sim_panel.multi_setup_summary = None;
        self.sim_panel.last_error = None;

        self.sim_panel.trigger_simulate_all_setups(SimTriggerArgs {
            project: &self.project,
            setup_idx: self.selection.active_setup_idx,
            cad_doc,
            cad_revision: cad_rev,
            cache: &self.toolpath_cache,
            project_dir: proj_dir.as_deref(),
            preloaded_fixture_models: Some(&self.assets.fixture_models),
            egui_ctx: ctx.clone(),
            logs: &mut self.logs,
        });

        if let Err(err) = self.poll_until_settled(
            ctx,
            timeout,
            |app| app.sim_panel.is_busy(),
            "multi-setup simulation",
        ) {
            let _ = self.sim_panel.cancel_in_flight();
            return Err(err);
        }
        if let Some(err) = self.sim_panel.last_error.clone() {
            return Err(err);
        }
        let summary = self
            .sim_panel
            .multi_setup_summary
            .as_ref()
            .ok_or_else(|| "multi-setup simulation produced no summary".to_string())?;
        Ok(summary
            .setups
            .iter()
            .map(|entry| entry.result.as_ref().clone())
            .collect())
    }

    /// Extracts `(vertex_count, triangle_count)` from the active [`SimulationPanelState`] preview
    /// stock mesh extractor with the requested `smooth_skinning` toggle.
    #[cfg(test)]
    pub fn extract_preview_mesh_headless(
        &self,
        smooth_skinning: bool,
    ) -> Result<(usize, usize), String> {
        let mesh = self.sim_panel.extract_preview_mesh(smooth_skinning)?;
        Ok((mesh.vertices.len(), mesh.indices.len() / 3))
    }

    /// Extracts the full [`SimStockMesh`] from [`SimulationPanelState::extract_preview_mesh`] with
    /// the requested `smooth_skinning` toggle.
    pub fn extract_preview_stock_mesh_headless(
        &self,
        smooth_skinning: bool,
    ) -> Result<SimStockMesh, String> {
        self.sim_panel.extract_preview_mesh(smooth_skinning)
    }

    /// Post-processes `setup_idx` through [`crate::panels::gcode_preview::GCodePreviewPanelState`]
    /// using `profile_override` (or the setup's configured `post_profile`), returning typed
    /// [`PostError`] diagnostics while updating the panel's cached G-code preview.
    pub fn post_setup_headless(
        &mut self,
        setup_idx: usize,
        profile_override: Option<&PostProfile>,
        file_stem: &str,
    ) -> Result<Vec<PostOutputFile>, PostError> {
        let (cad_doc, cad_rev) =
            self.effective_cad_arc()
                .ok_or_else(|| PostError::NoOperations {
                    setup_name: self
                        .project
                        .setups
                        .get(setup_idx)
                        .map_or_else(|| format!("setup #{setup_idx}"), |s| s.name.clone()),
                })?;
        let proj_path = self.virtual_project_file_path();
        self.gcode_panel.post_setup_headless(
            &self.project,
            setup_idx,
            cad_doc.as_ref(),
            cad_rev,
            &self.toolpath_cache,
            proj_path.as_deref(),
            profile_override,
            file_stem,
        )
    }

    /// Runs asynchronous background toolpath generation for `setup_idx` through the live GUI
    /// [`chip_project::JobDispatcher`], polling [`GenerationProgressSnapshot`] updates until idle.
    pub fn run_background_generation_with_progress_headless(
        &mut self,
        setup_filter: Option<usize>,
        timeout: Duration,
    ) -> Result<HeadlessBackgroundGenObservation, String> {
        let (cad_doc, cad_rev) = self
            .effective_cad_arc()
            .ok_or_else(|| "no loaded CAD document for background generation".to_string())?;
        self.overlay_prefs.auto_sim_after_gen = false;
        self.workers.dispatcher.reset();
        let queued_count = self.workers.dispatcher.dispatch_operations(
            &mut self.project,
            cad_doc,
            cad_rev,
            &self.toolpath_cache,
            setup_filter,
            None,
        );
        let mut progress_snapshots = Vec::new();
        let mut event_logs = Vec::new();
        if let Some(snap) = self.workers.dispatcher.batch_progress() {
            progress_snapshots.push(snap);
        }
        let started = std::time::Instant::now();
        let deadline = started + timeout;
        while self.workers.dispatcher.is_busy() && std::time::Instant::now() < deadline {
            if let Some(snap) = self.workers.dispatcher.batch_progress()
                && progress_snapshots.last() != Some(&snap)
            {
                progress_snapshots.push(snap);
            }
            let logs = self.workers.dispatcher.poll_events(
                &mut self.project,
                &mut self.toolpath_cache,
                cad_rev,
            );
            event_logs.extend(logs);
            std::thread::sleep(Duration::from_millis(2));
        }
        let final_logs = self.workers.dispatcher.poll_events(
            &mut self.project,
            &mut self.toolpath_cache,
            cad_rev,
        );
        event_logs.extend(final_logs);
        let idle_at_end = !self.workers.dispatcher.is_busy();
        if !idle_at_end {
            self.workers.dispatcher.reset();
            return Err(format!(
                "GUI background generation timed out after {} ms",
                timeout.as_millis()
            ));
        }
        Ok(HeadlessBackgroundGenObservation {
            queued_count,
            progress_snapshots,
            event_logs,
            elapsed_ms: started.elapsed().as_millis() as u64,
            idle_at_end,
        })
    }

    /// Starts asynchronous background toolpath generation for `setup_idx` and immediately cancels
    /// all in-flight jobs via [`chip_project::JobDispatcher::cancel_all`], draining events cleanly.
    pub fn start_and_cancel_background_generation_headless(
        &mut self,
        setup_idx: usize,
    ) -> Result<HeadlessBackgroundCancelObservation, String> {
        let (cad_doc, cad_rev) = self
            .effective_cad_arc()
            .ok_or_else(|| "no loaded CAD document for background cancellation".to_string())?;
        self.overlay_prefs.auto_sim_after_gen = false;
        self.workers.dispatcher.reset();
        let queued_count = self.workers.dispatcher.dispatch_operations(
            &mut self.project,
            cad_doc,
            cad_rev,
            &self.toolpath_cache,
            Some(setup_idx),
            None,
        );
        let in_flight_before_cancel = self.workers.dispatcher.in_flight_count();
        let cancelled_count = self.workers.dispatcher.cancel_all();
        // Give cancelled rayon workers a brief moment to emit `DispatcherEvent::Cancelled`
        let mut event_logs = Vec::new();
        for _ in 0..25 {
            let logs = self.workers.dispatcher.poll_events(
                &mut self.project,
                &mut self.toolpath_cache,
                cad_rev,
            );
            event_logs.extend(logs);
            std::thread::sleep(Duration::from_millis(2));
        }
        let idle_after_cancel = !self.workers.dispatcher.is_busy();
        // Reset epoch cleanly so any late worker completions from cancelled tasks are discarded.
        self.workers.dispatcher.reset();
        Ok(HeadlessBackgroundCancelObservation {
            queued_count,
            in_flight_before_cancel,
            cancelled_count,
            idle_after_cancel,
            event_logs,
        })
    }

    /// Reorders a sketch and an operation in `self.project` via canonical `chip-project` mutation
    /// helpers, recording an Undo snapshot and invalidating preview caches.
    pub fn reorder_sketches_and_ops_headless(
        &mut self,
        setup_idx: usize,
        sketch_from: usize,
        sketch_to: usize,
        op_from: usize,
        op_to: usize,
    ) -> Result<(), String> {
        self.validate_setup_idx(setup_idx)?;
        self.history
            .record_before_edit("Reorder sketches & operations", None, &self.project);
        let sk_slot = if sketch_to > sketch_from {
            sketch_to + 1
        } else {
            sketch_to
        };
        if move_sketch_to_slot_in_project(&mut self.project, sketch_from, sk_slot).is_none() {
            return Err(format!(
                "move_sketch_to_slot_in_project({sketch_from} -> slot {sk_slot}) did not move sketch"
            ));
        }
        let op_slot = if op_to > op_from { op_to + 1 } else { op_to };
        if move_operation_to_slot(&mut self.project.setups[setup_idx], op_from, op_slot).is_none() {
            return Err(format!(
                "move_operation_to_slot(setup={setup_idx}, {op_from} -> slot {op_slot}) did not move operation"
            ));
        }
        self.invalidate_headless_preview_caches();
        Ok(())
    }

    /// Batch-exports G-code for every setup in `self.project` into `output_dir` via
    /// [`chip_project::export_all_setups_to_dir`].
    pub fn export_all_setups_headless(
        &self,
        output_dir: &Path,
    ) -> Result<BatchExportSummary, String> {
        let Some((cad_arc, cad_rev)) = self.effective_cad_arc() else {
            return Err("No CAD document loaded for batch G-code export.".to_string());
        };
        export_all_setups_to_dir(
            &self.project,
            cad_arc.as_ref(),
            cad_rev,
            &self.toolpath_cache,
            self.active_project_dir(),
            &[],
            output_dir,
        )
    }

    /// Exercises undoable shared keep-out promotion/creation/detachment and modular fixture-plate
    /// pin/clamp update & removal mutations through `self.history`.
    pub fn mutate_keepout_and_plate_hardware_headless(
        &mut self,
        setup_idx: usize,
        op_idx: usize,
        fixture_idx: usize,
        updated_pin: FixturePlatePin,
        updated_clamp: FixturePlateClamp,
        remove_hardware_id: &str,
    ) -> Result<(String, String, bool, bool, bool, bool), String> {
        self.validate_setup_idx(setup_idx)?;
        let promoted_id = promote_local_avoid_to_shared(
            &mut self.project,
            &mut self.history,
            setup_idx,
            op_idx,
            Some("Promoted Shared Keepout"),
        )
        .ok_or_else(|| "promote_local_avoid_to_shared returned None".to_string())?;
        let created_id = create_and_link_shared_avoid(
            &mut self.project,
            &mut self.history,
            setup_idx,
            op_idx,
            Some("Aux Shared Keepout"),
        )
        .ok_or_else(|| "create_and_link_shared_avoid returned None".to_string())?;
        let detached_ok = detach_shared_avoid_to_local(
            &mut self.project,
            &mut self.history,
            setup_idx,
            op_idx,
            &promoted_id,
        );
        let pin_updated = update_plate_dowel_pin(
            &mut self.project,
            setup_idx,
            fixture_idx,
            0,
            updated_pin,
            true,
        );
        let clamp_updated = update_plate_clamp(
            &mut self.project,
            setup_idx,
            fixture_idx,
            0,
            updated_clamp,
            true,
        );
        let hardware_removed = remove_plate_hardware(
            &mut self.project,
            setup_idx,
            fixture_idx,
            remove_hardware_id,
        );
        self.invalidate_headless_preview_caches();
        Ok((
            promoted_id,
            created_id,
            detached_ok,
            pin_updated,
            clamp_updated,
            hardware_removed,
        ))
    }
}
