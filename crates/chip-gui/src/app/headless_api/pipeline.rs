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
    BatchExportSummary, CommandOutcome, GenerationProgressSnapshot, ProjectCommand, ToolpathCache,
    collect_ready_setup_operations, export_all_setups_to_dir, resolve_setup_kinematics,
    setup_requires_volumetric_sim,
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
        let tab = self
            .tab_manager
            .active_tab()
            .ok_or_else(|| "no active project tab".to_string())?;
        let setup = &tab.project().setups[params.setup_idx];
        let resolved_fixtures = if setup.fixtures.iter().any(|f| f.enabled) {
            resolve_setup_fixtures_parametric(setup, resolved, tab.project().display_units)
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
            resolve_setup_kinematics(tab.project(), params.setup_idx, self.active_project_dir());
        input.initial_stock = params.initial_stock;
        run_setup_simulation(&input).map_err(|e| format!("{}: {e}", params.err_prefix))
    }

    /// Read-only access to the active tab's content-addressed [`ToolpathCache`].
    pub fn toolpath_cache(&self) -> &ToolpathCache {
        static EMPTY_CACHE: std::sync::OnceLock<ToolpathCache> = std::sync::OnceLock::new();
        self.tab_manager.active_tab().map_or_else(
            || EMPTY_CACHE.get_or_init(ToolpathCache::default),
            |t| &t.toolpath_cache,
        )
    }

    /// Mutable access to the active tab's [`SimulationPanelState`].
    pub fn sim_panel_mut(&mut self) -> &mut SimulationPanelState {
        &mut self.ensure_active_tab_mut().sim_panel
    }

    /// Returns the active 3D simulation stock display mode.
    #[must_use]
    pub fn sim_stock_display_mode(&self) -> SimStockDisplayMode {
        self.tab_manager
            .active_tab()
            .map_or_else(SimStockDisplayMode::default, |t| {
                t.sim_panel.effective_stock_display_mode()
            })
    }

    /// Sets the active 3D simulation stock display mode and resolves the resulting stock mesh,
    /// surface-finish analysis, and viewport highlight state synchronously for deterministic
    /// headless & BDD verification.
    pub fn set_sim_stock_display_mode_headless(&mut self, mode: SimStockDisplayMode) {
        let Some(tab) = self.tab_manager.active_tab_mut() else {
            return;
        };
        tab.sim_panel.show_simulation = true;
        tab.sim_panel.show_machined_stock = true;
        tab.sim_panel.set_stock_display_mode(mode);
        let setup_idx = tab.selection.active_setup_idx;
        let vis = tab
            .sim_panel
            .resolve_viewport_visuals_sync(tab.doc_session.doc(), setup_idx);
        tab.highlight.sim_active = vis.sim_active;
        tab.highlight.sim_stock_source = vis.stock;
        tab.highlight.sim_tool_mesh = vis.cutter;
        tab.highlight.sim_trail_limit = vis.trail_limit;
    }

    /// Returns the latest cached or result-embedded [`SurfaceFinishReport`] on [`SimulationPanelState`].
    #[must_use]
    pub fn active_surface_finish_report(&self) -> Option<&SurfaceFinishReport> {
        self.tab_manager
            .active_tab()?
            .sim_panel
            .active_surface_finish_report()
    }

    /// Returns the active floating 3D viewport stock-heatmap legend snapshot when a stock heatmap
    /// (`ErrorHeatmap`, `CuttingSpeedHeatmap`, or `FinishEstimateHeatmap`) is active.
    #[must_use]
    pub fn active_sim_heatmap_legend(&self) -> Option<ViewportStockHeatmapLegend> {
        let tab = self.tab_manager.active_tab()?;
        tab.sim_panel
            .active_viewport_heatmap_legend(tab.project(), tab.selection.active_setup_idx)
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
        let Some(tab) = self.tab_manager.active_tab_mut() else {
            return;
        };
        let _ = tab.sim_panel.show_ui(
            ui,
            SimPanelCtx {
                project: tab.doc_session.doc(),
                setup_idx: tab.selection.active_setup_idx,
                cad_doc,
                cad_revision: cad_rev,
                cache: &tab.toolpath_cache,
                project_dir: proj_dir.as_deref(),
                preloaded_fixture_models: Some(&tab.assets.fixture_models),
                logs: &mut tab.logs,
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
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.overlay_prefs.auto_sim_after_gen = false;
        }
        self.trigger_generate_dirty(None, None);
        if let Err(err) = self.poll_until_settled(
            ctx,
            timeout,
            |app| {
                app.tab_manager
                    .active_tab()
                    .is_some_and(|t| t.workers.dispatcher.is_busy())
            },
            "toolpath generation",
        ) {
            if let Some(tab) = self.tab_manager.active_tab_mut() {
                tab.workers.dispatcher.reset();
            }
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
        let (matched_targets, matching_setups, op_targets) = {
            let tab = self
                .tab_manager
                .active_tab()
                .ok_or_else(|| "no active project tab".to_string())?;
            let mut matched_targets: Vec<(usize, usize)> = Vec::new();
            for (s_idx, setup) in tab.project().setups.iter().enumerate() {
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
            let matching_setups: Vec<usize> = if let Some(sf) = setup_filter {
                tab.project()
                    .setups
                    .iter()
                    .enumerate()
                    .filter(|(s_idx, setup)| setup_matches_filter(setup, *s_idx, sf))
                    .map(|(s_idx, _)| s_idx)
                    .collect()
            } else {
                Vec::new()
            };
            let op_targets: Vec<(usize, String)> = matched_targets
                .iter()
                .map(|&(s_idx, o_idx)| {
                    (
                        s_idx,
                        tab.project().setups[s_idx].operations[o_idx].id.clone(),
                    )
                })
                .collect();
            (matched_targets, matching_setups, op_targets)
        };

        if matched_targets.is_empty() {
            return Ok(HeadlessGenerateOutcome::default());
        }

        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.overlay_prefs.auto_sim_after_gen = false;
        }
        let has_filter = setup_filter.is_some() || op_filter.is_some();
        if !has_filter {
            self.trigger_generate_dirty(None, None);
        } else if setup_filter.is_some() && op_filter.is_none() {
            for s_idx in matching_setups {
                self.trigger_generate_dirty(Some(s_idx), None);
            }
        } else {
            for (s_idx, op_id) in op_targets {
                self.trigger_generate_dirty(Some(s_idx), Some(&op_id));
            }
        }

        if let Err(err) = self.poll_until_settled(
            ctx,
            timeout,
            |app| {
                app.tab_manager
                    .active_tab()
                    .is_some_and(|t| t.workers.dispatcher.is_busy())
            },
            "toolpath generation",
        ) {
            if let Some(tab) = self.tab_manager.active_tab_mut() {
                tab.workers.dispatcher.reset();
            }
            return Err(err);
        }

        let tab = self
            .tab_manager
            .active_tab()
            .ok_or_else(|| "no active project tab".to_string())?;
        let snap = tab.toolpath_cache.snapshot_hashes(tab.project(), cad_rev);
        let mut generated = Vec::new();
        let mut errors = Vec::new();
        for &(s_idx, o_idx) in &matched_targets {
            let setup = &tab.project().setups[s_idx];
            let op = &setup.operations[o_idx];
            let scope = format!("Setup '{}' -> Op '{}'", setup.name, op.name);
            if let Some(hash) = snap.op_hash(s_idx, o_idx) {
                if let Some(tp) = tab.toolpath_cache.get(&op.id, hash) {
                    generated.push((scope, op.id.clone(), tp));
                } else if let Some(err_msg) = tab.toolpath_cache.get_error(&op.id, hash) {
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
        let proj_dir = self.active_project_dir().map(Path::to_path_buf);
        let (cad_doc, cad_rev) = {
            let tab = self
                .tab_manager
                .active_tab_mut()
                .ok_or_else(|| "no active project tab".to_string())?;
            tab.assets
                .sync_active_setup_composed_model(tab.doc_session.doc(), setup_idx);
            let part_cads = tab.assets.part_cad_docs(tab.doc_session.doc());
            tab.sim_panel
                .set_part_cads((!part_cads.is_empty()).then_some(part_cads));
            tab.effective_cad_arc().ok_or_else(|| {
                "Cannot simulate: load a STEP model or 2D Sketch first.".to_string()
            })?
        };

        {
            let tab = self
                .tab_manager
                .active_tab_mut()
                .ok_or_else(|| "no active project tab".to_string())?;
            tab.sim_panel.engine = engine;
            tab.sim_panel.resolution = resolution;
            tab.sim_panel.verify_config = verify_config;
            tab.sim_panel.active_result = None;
            tab.sim_panel.last_error = None;

            tab.sim_panel.trigger_simulation(SimTriggerArgs {
                project: tab.doc_session.doc(),
                setup_idx,
                cad_doc,
                cad_revision: cad_rev,
                cache: &tab.toolpath_cache,
                project_dir: proj_dir.as_deref(),
                preloaded_fixture_models: Some(&tab.assets.fixture_models),
                egui_ctx: ctx.clone(),
                logs: &mut tab.logs,
            });
        }

        let what = format!("simulation for setup {setup_idx}");
        if let Err(err) = self.poll_until_settled(
            ctx,
            timeout,
            |app| {
                app.tab_manager
                    .active_tab()
                    .is_some_and(|t| t.sim_panel.is_busy())
            },
            &what,
        ) {
            if let Some(tab) = self.tab_manager.active_tab_mut() {
                let _ = tab.sim_panel.cancel_in_flight();
            }
            return Err(err);
        }
        let tab = self
            .tab_manager
            .active_tab()
            .ok_or_else(|| "no active project tab".to_string())?;
        if let Some(err) = tab.sim_panel.last_error.clone() {
            return Err(err);
        }
        tab.sim_panel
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

        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.sim_panel.backend_choice = opts.backend_choice;
            tab.sim_panel.engine = opts.engine;
            tab.sim_panel.resolution = opts.resolution;
            tab.sim_panel.verify_config = opts.verify_config;
        }

        if opts.cl_override.is_none() && opts.auto_generate_if_needed {
            let needs_gen_setup_id = {
                let tab = self
                    .tab_manager
                    .active_tab()
                    .ok_or_else(|| "no active project tab".to_string())?;
                let snap = tab.toolpath_cache.snapshot_hashes(tab.project(), cad_rev);
                let needs = tab.project().setups[setup_idx]
                    .operations
                    .iter()
                    .enumerate()
                    .any(|(o_idx, op)| {
                        !op.suppressed
                            && snap
                                .op_hash(setup_idx, o_idx)
                                .is_none_or(|h| tab.toolpath_cache.get(&op.id, h).is_none())
                    });
                needs.then(|| tab.project().setups[setup_idx].id.clone())
            };
            if let Some(setup_id) = needs_gen_setup_id {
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
            if let Some(tab) = self.tab_manager.active_tab_mut() {
                tab.selection.active_setup_idx = setup_idx;
            }
            let resolved = self
                .resolve_active_setup_headless()
                .map_err(|e| format!("resolve setup for cl sim: {e}"))?;
            let res = {
                let tab = self
                    .tab_manager
                    .active_tab()
                    .ok_or_else(|| "no active project tab".to_string())?;
                let setup = &tab.project().setups[setup_idx];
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
                    let tool = tab
                        .project()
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
            if let Some(tab) = self.tab_manager.active_tab_mut() {
                tab.sim_panel
                    .install_headless_result(setup_idx, Arc::new(res.clone()));
            }
            res
        } else if opts.initial_stock_from_part {
            if let Some(tab) = self.tab_manager.active_tab_mut() {
                tab.selection.active_setup_idx = setup_idx;
            }
            let resolved = self
                .resolve_active_setup_headless()
                .map_err(|e| format!("resolve setup for part sim: {e}"))?;
            let template = TriDexelStock::from_stock_spec(
                &stock_shape_spec_from_cam(&resolved.stock),
                opts.resolution,
            )
            .map_err(|e| format!("build TriDexel template: {e}"))?;
            let init_stock = {
                let tab = self
                    .tab_manager
                    .active_tab()
                    .ok_or_else(|| "no active project tab".to_string())?;
                extract_tridexel_target_from_cad(
                    cad_doc.as_ref(),
                    &resolved,
                    &tab.project().setups[setup_idx].target_bodies,
                    &template,
                )
                .ok_or_else(|| "extract machined part stock failed".to_string())?
            };
            let res = {
                let tab = self
                    .tab_manager
                    .active_tab()
                    .ok_or_else(|| "no active project tab".to_string())?;
                let ready = collect_ready_setup_operations(
                    tab.project(),
                    setup_idx,
                    &tab.toolpath_cache,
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
            if let Some(tab) = self.tab_manager.active_tab_mut() {
                tab.sim_panel
                    .install_headless_result(setup_idx, Arc::new(res.clone()));
            }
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

        if let Some(tol) = opts.tolerance_mm
            && let Some(tab) = self.tab_manager.active_tab_mut()
        {
            tab.sim_panel.heatmap_tolerance_mm = tol;
            if let Some(recomputed) = sim.compute_error_report_at_tolerance(tol) {
                sim.error_report = Some(recomputed);
                tab.sim_panel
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
        let proj_dir = self.active_project_dir().map(Path::to_path_buf);
        let (cad_doc, cad_rev) = {
            let tab = self
                .tab_manager
                .active_tab_mut()
                .ok_or_else(|| "no active project tab".to_string())?;
            tab.assets.sync_active_setup_composed_model(
                tab.doc_session.doc(),
                tab.selection.active_setup_idx,
            );
            let part_cads = tab.assets.part_cad_docs(tab.doc_session.doc());
            tab.sim_panel
                .set_part_cads((!part_cads.is_empty()).then_some(part_cads));
            tab.effective_cad_arc().ok_or_else(|| {
                "Cannot simulate: load a STEP model or 2D Sketch first.".to_string()
            })?
        };

        {
            let tab = self
                .tab_manager
                .active_tab_mut()
                .ok_or_else(|| "no active project tab".to_string())?;
            if tab.project().setups.iter().enumerate().any(|(idx, s)| {
                s.carryover_from_setup_id.is_some()
                    || setup_requires_volumetric_sim(tab.project(), idx)
            }) {
                tab.sim_panel.engine = SimEngineKind::TriDexel;
            }
            tab.sim_panel.multi_setup_summary = None;
            tab.sim_panel.last_error = None;

            tab.sim_panel.trigger_simulate_all_setups(SimTriggerArgs {
                project: tab.doc_session.doc(),
                setup_idx: tab.selection.active_setup_idx,
                cad_doc,
                cad_revision: cad_rev,
                cache: &tab.toolpath_cache,
                project_dir: proj_dir.as_deref(),
                preloaded_fixture_models: Some(&tab.assets.fixture_models),
                egui_ctx: ctx.clone(),
                logs: &mut tab.logs,
            });
        }

        if let Err(err) = self.poll_until_settled(
            ctx,
            timeout,
            |app| {
                app.tab_manager
                    .active_tab()
                    .is_some_and(|t| t.sim_panel.is_busy())
            },
            "multi-setup simulation",
        ) {
            if let Some(tab) = self.tab_manager.active_tab_mut() {
                let _ = tab.sim_panel.cancel_in_flight();
            }
            return Err(err);
        }
        let tab = self
            .tab_manager
            .active_tab()
            .ok_or_else(|| "no active project tab".to_string())?;
        if let Some(err) = tab.sim_panel.last_error.clone() {
            return Err(err);
        }
        let summary = tab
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
        let tab = self
            .tab_manager
            .active_tab()
            .ok_or_else(|| "no active project tab".to_string())?;
        let mesh = tab.sim_panel.extract_preview_mesh(smooth_skinning)?;
        Ok((mesh.vertices.len(), mesh.indices.len() / 3))
    }

    /// Extracts the full [`SimStockMesh`] from [`SimulationPanelState::extract_preview_mesh`] with
    /// the requested `smooth_skinning` toggle.
    pub fn extract_preview_stock_mesh_headless(
        &self,
        smooth_skinning: bool,
    ) -> Result<SimStockMesh, String> {
        let tab = self
            .tab_manager
            .active_tab()
            .ok_or_else(|| "no active project tab".to_string())?;
        tab.sim_panel.extract_preview_mesh(smooth_skinning)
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
        let proj_path = self.virtual_project_file_path();
        let tab = self
            .tab_manager
            .active_tab_mut()
            .ok_or_else(|| PostError::NoOperations {
                setup_name: format!("setup #{setup_idx}"),
            })?;
        let (cad_doc, cad_rev) =
            tab.effective_cad_arc()
                .ok_or_else(|| PostError::NoOperations {
                    setup_name: tab
                        .project()
                        .setups
                        .get(setup_idx)
                        .map_or_else(|| format!("setup #{setup_idx}"), |s| s.name.clone()),
                })?;
        tab.gcode_panel.post_setup_headless(
            tab.doc_session.doc(),
            setup_idx,
            cad_doc.as_ref(),
            cad_rev,
            &tab.toolpath_cache,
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
        let tab = self
            .tab_manager
            .active_tab_mut()
            .ok_or_else(|| "no active project tab".to_string())?;
        tab.overlay_prefs.auto_sim_after_gen = false;
        tab.workers.dispatcher.reset();
        let queued_count = tab.doc_session.dispatch_operations(
            &mut tab.workers.dispatcher,
            cad_doc,
            cad_rev,
            &tab.toolpath_cache,
            setup_filter,
            None,
        );
        let mut progress_snapshots = Vec::new();
        let mut event_logs = Vec::new();
        if let Some(snap) = tab.workers.dispatcher.batch_progress() {
            progress_snapshots.push(snap);
        }
        let started = std::time::Instant::now();
        let deadline = started + timeout;
        while tab.workers.dispatcher.is_busy() && std::time::Instant::now() < deadline {
            if let Some(snap) = tab.workers.dispatcher.batch_progress()
                && progress_snapshots.last() != Some(&snap)
            {
                progress_snapshots.push(snap);
            }
            let logs = tab.doc_session.poll_dispatcher_events(
                &mut tab.workers.dispatcher,
                &mut tab.toolpath_cache,
                cad_rev,
            );
            event_logs.extend(logs);
            std::thread::sleep(Duration::from_millis(2));
        }
        let final_logs = tab.doc_session.poll_dispatcher_events(
            &mut tab.workers.dispatcher,
            &mut tab.toolpath_cache,
            cad_rev,
        );
        event_logs.extend(final_logs);
        let idle_at_end = !tab.workers.dispatcher.is_busy();
        if !idle_at_end {
            tab.workers.dispatcher.reset();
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
        let tab = self
            .tab_manager
            .active_tab_mut()
            .ok_or_else(|| "no active project tab".to_string())?;
        tab.overlay_prefs.auto_sim_after_gen = false;
        tab.workers.dispatcher.reset();
        let queued_count = tab.doc_session.dispatch_operations(
            &mut tab.workers.dispatcher,
            cad_doc,
            cad_rev,
            &tab.toolpath_cache,
            Some(setup_idx),
            None,
        );
        let in_flight_before_cancel = tab.workers.dispatcher.in_flight_count();
        let cancelled_count = tab.workers.dispatcher.cancel_all();
        // Give cancelled rayon workers a brief moment to emit `DispatcherEvent::Cancelled`
        let mut event_logs = Vec::new();
        for _ in 0..25 {
            let logs = tab.doc_session.poll_dispatcher_events(
                &mut tab.workers.dispatcher,
                &mut tab.toolpath_cache,
                cad_rev,
            );
            event_logs.extend(logs);
            std::thread::sleep(Duration::from_millis(2));
        }
        let idle_after_cancel = !tab.workers.dispatcher.is_busy();
        // Reset epoch cleanly so any late worker completions from cancelled tasks are discarded.
        tab.workers.dispatcher.reset();
        Ok(HeadlessBackgroundCancelObservation {
            queued_count,
            in_flight_before_cancel,
            cancelled_count,
            idle_after_cancel,
            event_logs,
        })
    }

    /// Reorders a sketch and an operation in the active tab's `project` via canonical `chip-project` mutation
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
        {
            let tab = self
                .tab_manager
                .active_tab_mut()
                .ok_or_else(|| "no active project tab".to_string())?;
            let sk_slot = if sketch_to > sketch_from {
                sketch_to + 1
            } else {
                sketch_to
            };
            match tab.execute_command(ProjectCommand::ReorderSketch {
                from_idx: sketch_from,
                to_slot: sk_slot,
            }) {
                Ok(CommandOutcome::SketchReordered { changed: true, .. }) => {}
                Ok(_) => {
                    return Err(format!(
                        "ReorderSketch({sketch_from} -> slot {sk_slot}) did not move sketch"
                    ));
                }
                Err(err) => return Err(err.to_string()),
            }
            let op_slot = if op_to > op_from { op_to + 1 } else { op_to };
            match tab.execute_command(ProjectCommand::ReorderOperation {
                setup_idx,
                from_idx: op_from,
                to_slot: op_slot,
            }) {
                Ok(CommandOutcome::OperationReordered { changed: true, .. }) => {}
                Ok(_) => {
                    return Err(format!(
                        "ReorderOperation(setup={setup_idx}, {op_from} -> slot {op_slot}) did not move operation"
                    ));
                }
                Err(err) => return Err(err.to_string()),
            }
        }
        self.invalidate_headless_preview_caches();
        Ok(())
    }

    /// Batch-exports G-code for every setup in the active tab's `project` into `output_dir` via
    /// [`chip_project::export_all_setups_to_dir`].
    pub fn export_all_setups_headless(
        &self,
        output_dir: &Path,
    ) -> Result<BatchExportSummary, String> {
        let tab = self
            .tab_manager
            .active_tab()
            .ok_or_else(|| "no active project tab".to_string())?;
        let Some((cad_arc, cad_rev)) = tab.effective_cad_arc() else {
            return Err("No CAD document loaded for batch G-code export.".to_string());
        };
        export_all_setups_to_dir(
            tab.project(),
            cad_arc.as_ref(),
            cad_rev,
            &tab.toolpath_cache,
            self.active_project_dir(),
            &[],
            output_dir,
        )
    }

    /// Exercises undoable shared keep-out promotion/creation/detachment and modular fixture-plate
    /// pin/clamp update & removal mutations through the active tab's `history`.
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
        let res = {
            let tab = self
                .tab_manager
                .active_tab_mut()
                .ok_or_else(|| "no active project tab".to_string())?;
            let promoted_id = match tab
                .execute_command(ProjectCommand::PromoteLocalKeepOutToShared {
                    setup_idx,
                    op_idx,
                    name: Some("Promoted Shared Keepout".to_string()),
                })
                .map_err(|e| e.to_string())?
            {
                CommandOutcome::LocalKeepOutPromotedToShared { region_id, .. } => region_id,
                _ => return Err("unexpected PromoteLocalKeepOutToShared outcome".to_string()),
            };
            let created_id = match tab
                .execute_command(ProjectCommand::AddSharedKeepOut {
                    id: None,
                    name: Some("Aux Shared Keepout".to_string()),
                    selections: Vec::new(),
                    fixture_ids: Vec::new(),
                    radial_clearance: None,
                    axial_clearance: None,
                    suppressed: false,
                    insert_at: None,
                    link_to_op: Some((setup_idx, op_idx)),
                })
                .map_err(|e| e.to_string())?
            {
                CommandOutcome::SharedKeepOutAdded { region_id, .. } => region_id,
                _ => return Err("unexpected AddSharedKeepOut outcome".to_string()),
            };
            let detached_ok = tab
                .execute_command(ProjectCommand::DetachSharedKeepOutToLocal {
                    setup_idx,
                    op_idx,
                    region_id: promoted_id.clone(),
                })
                .is_ok();
            let pin_updated = tab
                .execute_command(ProjectCommand::UpdatePlateDowelPin {
                    setup_idx,
                    fixture_idx,
                    pin_idx: 0,
                    pin: updated_pin,
                    snap_to_nearest_valid: true,
                })
                .is_ok();
            let clamp_updated = tab
                .execute_command(ProjectCommand::UpdatePlateClamp {
                    setup_idx,
                    fixture_idx,
                    clamp_idx: 0,
                    clamp: updated_clamp,
                    snap_to_nearest_valid: true,
                })
                .is_ok();
            let hardware_removed = tab
                .execute_command(ProjectCommand::RemovePlateHardware {
                    setup_idx,
                    fixture_idx,
                    hardware_id: remove_hardware_id.to_string(),
                })
                .is_ok();
            (
                promoted_id,
                created_id,
                detached_ok,
                pin_updated,
                clamp_updated,
                hardware_removed,
            )
        };
        self.invalidate_headless_preview_caches();
        Ok(res)
    }

    /// Generates operations matching read-only [`chip_project::GenerationScope`] (plus transitive
    /// upstream Rest Machining dependencies) through `tab.doc_session` without mutating
    /// `op.suppressed` or unrelated operations.
    pub fn generate_scoped_headless(
        &mut self,
        setup_filter: Option<&str>,
        op_filter: Option<&str>,
    ) -> Result<chip_project::BatchGenerationReport, chip_project::CommandError> {
        let part_cads = self.part_cad_docs_headless();
        let report = {
            let tab = self.ensure_active_tab_mut();
            let scope = chip_project::GenerationScope::from_filters(
                tab.doc_session.doc(),
                setup_filter,
                op_filter,
            )?;
            let cad_rev = tab.effective_cad_arc().map_or(1, |(_, r)| r);
            let proj_dir = tab.active_project_dir().map(std::path::Path::to_path_buf);
            let mut effective_parts = part_cads;
            if effective_parts.is_empty()
                && let Some((doc, _)) = tab.effective_cad_arc()
            {
                let pid = tab
                    .project()
                    .primary_part_model()
                    .map_or_else(|| "model_1".to_string(), |m| m.id.clone());
                effective_parts.insert(pid, (*doc).clone());
            }
            tab.doc_session.generate_blocking_with_parts_filtered(
                &effective_parts,
                proj_dir.as_deref(),
                &mut tab.toolpath_cache,
                cad_rev,
                &scope,
            )
        };
        self.invalidate_headless_preview_caches();
        Ok(report)
    }
}
