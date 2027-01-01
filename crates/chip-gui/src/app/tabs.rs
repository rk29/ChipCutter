//! Multi-project tabbed desktop workspace state, per-tab isolation, and unsaved-changes close
//! orchestration.
//!
//! Invariants:
//! - [`TabManager::tabs`] may be **empty (`0` tabs)**, in which case `active_tab_idx == None` and
//!   the main window renders the embedded Welcome View directly inside `egui::CentralPanel`.
//! - Whenever `tabs` is non-empty, `active_tab_idx` is guaranteed `Some(idx)` with
//!   `idx < tabs.len()`.
//! - Every [`ProjectTab`] owns completely isolated document, undo history, CAD asset, toolpath
//!   cache, selection, camera, highlight, simulation, G-code preview, backplot, background worker,
//!   and temporary `.chipz` extraction directory state (`Drop` cancels workers and cleans up
//!   `bundle_extract_dir`).
//! - A single monotonic `global_cad_revision` counter shared across all tabs ensures GPU scene
//!   revisions never alias across tab switches.

use std::{
    hash::{Hash as _, Hasher as _},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Instant,
};

use chip_cad::{CadDocument, CadPicker, TopologyGraph};
use chip_cam::{
    BoundaryPreviewCache, ExtractedSelectionSummary, OperationStatus, ResolvedFixtureSolid,
    ResolvedSetup, TriMesh3D, extract_selection_features_with_sketches,
    resolve_fixture_body_for_stock,
};
use chip_math::EvalContext;
use chip_project::{
    CommandError, CommandOutcome, JobDispatcher, NewProjectSpec, ProjectCommand, ProjectDocument,
    ProjectQuery, ProjectSession, QueryContext, QueryError, QueryOutcome, SketchEntityInsert,
    ToolpathCache, resolve_model_path,
};
use chip_sim::SetupSimulationResult;
use chip_sketch::{CustomFontMap, SketchEntity, SketchFontSource};

use crate::{
    app::{
        BackgroundWorkers, CachedFocusedOpMachinability, CachedFrameGeo, CachedSetupMachinability,
        CadAssetsState, ChipCutterApp, MachinabilityCache, SelectionAndPickState,
        ViewportOverlayPrefs, WorkbenchEvalInputs,
        backplot_tab::BackplotTab,
        machine_post_tabs::{MachineEditorTab, PostEditorTab, TabKind},
        tool_library_tab::ToolLibraryTab,
        viewport_controller,
    },
    camera::CadCamera,
    panels::{
        InspectorFocus, about::APP_VERSION, gcode_preview::GCodePreviewPanelState,
        simulation::SimulationPanelState,
    },
    viewport::HighlightState,
};

/// Unique monotonic identifier assigned to each open [`ProjectTab`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TabId(pub u64);

/// Per-tab file/bundle session metadata and external STEP change-tracking state.
///
/// Dropping a [`TabSessionState`] automatically removes its private temporary `.chipz` extraction
/// directory (`bundle_extract_dir`), guaranteeing zero orphaned temp directories when tabs close
/// or the application exits.
pub(crate) struct TabSessionState {
    pub project_file_path: Option<PathBuf>,
    /// Canonical path of the opened `.chip.toml`, `.chipz`, or backplot file for duplicate-tab
    /// detection & focus.
    pub canonical_source_path: Option<PathBuf>,
    pub bundle_extract_dir: Option<PathBuf>,
    pub clean_undo_len: Option<usize>,
    pub last_disk_check: Instant,
    pub external_step_modified: bool,
    pub last_reload_banner: Option<(String, bool)>,
    pub last_reload_report: Option<chip_project::CadReloadReport>,
}

impl Default for TabSessionState {
    fn default() -> Self {
        Self {
            project_file_path: None,
            canonical_source_path: None,
            bundle_extract_dir: None,
            clean_undo_len: Some(0),
            last_disk_check: Instant::now(),
            external_step_modified: false,
            last_reload_banner: None,
            last_reload_report: None,
        }
    }
}

impl Drop for TabSessionState {
    fn drop(&mut self) {
        if let Some(dir) = self.bundle_extract_dir.take() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

/// Completely isolated per-project workspace tab.
pub struct ProjectTab {
    pub id: TabId,
    pub(crate) doc_session: ProjectSession,
    pub(crate) toolpath_cache: ToolpathCache,
    pub(crate) assets: CadAssetsState,
    pub(crate) workers: BackgroundWorkers,
    pub(crate) selection: SelectionAndPickState,
    pub(crate) camera: CadCamera,
    pub(crate) highlight: HighlightState,
    pub(crate) sim_panel: SimulationPanelState,
    pub(crate) gcode_panel: GCodePreviewPanelState,
    pub(crate) logs: Vec<String>,
    pub(crate) overlay_prefs: ViewportOverlayPrefs,
    pub(crate) workbench: WorkbenchEvalInputs,
    pub(crate) session: TabSessionState,
}

impl Drop for ProjectTab {
    fn drop(&mut self) {
        self.workers.load_generation = self.workers.load_generation.wrapping_add(1);
        self.workers.loading_in_flight = false;
        self.workers.dispatcher.reset();
        self.sim_panel.cancel_in_flight();
        // `self.session` drops immediately after this, removing `bundle_extract_dir`.
    }
}

impl ProjectTab {
    /// Returns this tab's unique [`TabId`].
    #[must_use]
    pub const fn id(&self) -> TabId {
        self.id
    }

    /// Read-only access to this tab's [`ProjectDocument`].
    #[must_use]
    pub fn project(&self) -> &ProjectDocument {
        self.doc_session.doc()
    }

    /// Executes a typed lifecycle [`ProjectCommand`] transactionally against this tab's session.
    pub(crate) fn execute_command(
        &mut self,
        cmd: ProjectCommand,
    ) -> Result<CommandOutcome, CommandError> {
        self.doc_session.execute(cmd)
    }

    /// Executes a typed [`ProjectCommand`] transactionally against this tab's [`ProjectSession`],
    /// wiring `primary_cad`, `tool_library`, `project_dir`, and `custom_fonts` (including any
    /// newly referenced `CustomFile` font inside the command payload) into [`QueryContext`].
    pub(crate) fn execute_command_with_context(
        &mut self,
        cmd: ProjectCommand,
        tool_library: Option<&chip_tools::ToolLibrary>,
    ) -> Result<CommandOutcome, CommandError> {
        let proj_dir = self.active_project_dir().map(Path::to_path_buf);
        let mut custom_fonts = self.project().load_custom_fonts(proj_dir.as_deref());
        collect_cmd_custom_fonts(&cmd, proj_dir.as_deref(), &mut custom_fonts);
        let mut qctx = QueryContext::empty();
        if let Some(m) = &self.assets.model {
            qctx = qctx.with_primary_cad(m.doc.as_ref());
        }
        if let Some(lib) = tool_library {
            qctx = qctx.with_tool_library(lib);
        }
        if !custom_fonts.is_empty() {
            qctx = qctx.with_custom_fonts(&custom_fonts);
        }
        if let Some(dir) = proj_dir.as_deref() {
            qctx = qctx.with_project_dir(dir);
        }
        self.doc_session.execute_with_context(cmd, &qctx)
    }

    /// Renames the project with an explicit Undo label via [`ProjectCommand::UpdateProjectProperties`].
    pub(crate) fn rename_project_with_label(
        &mut self,
        description: &str,
        new_name: String,
    ) -> Result<CommandOutcome, CommandError> {
        self.execute_command_with_context(
            ProjectCommand::update_project_properties()
                .with_name(new_name)
                .with_undo_label(description)
                .build(),
            None,
        )
    }

    /// Sets the focused operation's Bottom Height directly to a WCS Z coordinate via
    /// [`ProjectCommand::SetOperationBottomHeightWcs`].
    pub(crate) fn set_op_bottom_height_wcs(
        &mut self,
        setup_idx: usize,
        op_idx: usize,
        z_wcs: f64,
    ) -> Result<CommandOutcome, CommandError> {
        self.execute_command(ProjectCommand::SetOperationBottomHeightWcs {
            setup_idx,
            op_idx,
            z_wcs,
        })
    }

    /// Appends a workholding [`chip_cam::FixtureBody`] to `setup_idx` via
    /// [`ProjectCommand::AddFixture`].
    pub(crate) fn add_fixture(
        &mut self,
        setup_idx: usize,
        fixture: chip_cam::FixtureBody,
        register_fixture_model: Option<chip_project::ModelEntry>,
        undo_label: impl Into<String>,
    ) -> Result<CommandOutcome, CommandError> {
        self.execute_command(ProjectCommand::AddFixture {
            setup_idx,
            fixture: Box::new(fixture),
            register_fixture_model,
            undo_label: Some(undo_label.into()),
        })
    }

    /// Updates `wcs` on `setup_idx` via [`ProjectCommand::ConfigureSetupWcs`].
    pub(crate) fn set_setup_wcs(
        &mut self,
        setup_idx: usize,
        wcs: chip_cam::WcsConfig,
    ) -> Result<CommandOutcome, CommandError> {
        self.set_setup_wcs_with_probe(setup_idx, Some(wcs), None)
    }

    /// Updates `wcs` and/or `emit_probe_datum_macro` on `setup_idx` via
    /// [`ProjectCommand::ConfigureSetupWcs`].
    pub(crate) fn set_setup_wcs_with_probe(
        &mut self,
        setup_idx: usize,
        wcs: Option<chip_cam::WcsConfig>,
        emit_probe_datum_macro: Option<bool>,
    ) -> Result<CommandOutcome, CommandError> {
        self.execute_command(ProjectCommand::ConfigureSetupWcs {
            setup_idx,
            wcs_slot: None,
            wcs: wcs.map(Box::new),
            heights: None,
            emit_probe_datum_macro,
        })
    }

    /// Updates `heights` on `setup_idx` via [`ProjectCommand::ConfigureSetupWcs`].
    pub(crate) fn set_setup_heights(
        &mut self,
        setup_idx: usize,
        heights: chip_cam::SetupHeights,
    ) -> Result<CommandOutcome, CommandError> {
        self.execute_command(ProjectCommand::ConfigureSetupWcs {
            setup_idx,
            wcs_slot: None,
            wcs: None,
            heights: Some(heights),
            emit_probe_datum_macro: None,
        })
    }

    /// Inserts a sketch entity into `sketch_idx` via [`ProjectCommand::AddSketchEntity`].
    pub(crate) fn add_sketch_entity(
        &mut self,
        sketch_idx: usize,
        entity: SketchEntityInsert,
        undo_label: impl Into<String>,
        tool_library: Option<&chip_tools::ToolLibrary>,
    ) -> Result<CommandOutcome, CommandError> {
        self.execute_command_with_context(
            ProjectCommand::AddSketchEntity {
                sketch_idx,
                entity,
                undo_label: Some(undo_label.into()),
            },
            tool_library,
        )
    }

    /// Patches fields on `sketches[sketch_idx].entities[entity_idx]` via
    /// [`ProjectCommand::UpdateSketchEntity`].
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn update_sketch_entity(
        &mut self,
        sketch_idx: usize,
        entity_idx: usize,
        name: Option<String>,
        is_construction: Option<bool>,
        undo_label: impl Into<String>,
        tool_library: Option<&chip_tools::ToolLibrary>,
    ) -> Result<CommandOutcome, CommandError> {
        self.execute_command_with_context(
            ProjectCommand::UpdateSketchEntity {
                sketch_idx,
                entity_idx,
                id: None,
                name,
                sub_layer: None,
                is_construction,
                entity: None,
                undo_label: Some(undo_label.into()),
                undo_coalesce_key: None,
            },
            tool_library,
        )
    }

    /// Appends a new Setup-XY 2D sketch anchored to the active setup via [`ProjectCommand::AddSketch`].
    pub(crate) fn create_new_setup_xy_sketch(
        &mut self,
        tool_library: Option<&chip_tools::ToolLibrary>,
    ) {
        let setup_id = self
            .project()
            .setups
            .get(self.selection.active_setup_idx)
            .map_or_else(|| "setup_1".to_string(), |s| s.id.clone());
        let n = self.project().sketches.len() + 1;
        let sk = chip_sketch::SketchLayer::new(
            String::new(),
            format!("Sketch {n} (Setup XY)"),
            setup_id,
        );
        if let Ok(CommandOutcome::SketchAdded { sketch_idx, .. }) = self
            .execute_command_with_context(
                ProjectCommand::AddSketch {
                    sketch: Box::new(sk),
                    initial_transform: None,
                    undo_label: Some("New 2D Sketch".to_string()),
                },
                tool_library,
            )
        {
            self.selection.inspector_focus = InspectorFocus::Sketch { sketch_idx };
            self.selection.selected_sketch_entity_idx = None;
            self.selection.pick_mode = crate::panels::ViewportPickMode::InspectEntity;
            self.workers.cached_frame_geo = None;
        }
    }

    /// Snapshots all available per-setup [`SetupSimulationResult`]s for this tab keyed by `setup.id`
    /// (covering both the active single-setup simulation and any cached multi-setup summary).
    ///
    /// Intended for on-demand queries (`ProbeSimulatedStock`, `QuerySimulationMetrics`, MCP bridge,
    /// headless observations) — never call unconditionally on idle 60 FPS frames.
    pub(crate) fn active_sim_results_map(
        &self,
    ) -> std::collections::BTreeMap<String, SetupSimulationResult> {
        let mut map = std::collections::BTreeMap::new();
        if let Some(summary) = &self.sim_panel.multi_setup_summary {
            for entry in &summary.setups {
                map.insert(entry.setup_id.clone(), (*entry.result).clone());
            }
        }
        if let Some(res) = &self.sim_panel.active_result
            && let Some(setup) = self.project().setups.get(self.sim_panel.active_setup_idx)
        {
            map.insert(setup.id.clone(), (**res).clone());
        }
        map
    }

    /// Snapshots loaded multi-part CAD documents keyed by model ID for [`QueryContext::cad_docs`].
    pub(crate) fn part_cad_docs_map(&self) -> std::collections::BTreeMap<String, CadDocument> {
        self.assets
            .part_cads
            .iter()
            .map(|(id, m)| (id.clone(), (*m.doc).clone()))
            .collect()
    }

    /// Executes a typed read-only [`ProjectQuery`] against this tab's [`ProjectSession`],
    /// automatically wiring primary/multi-part CAD, toolpath cache, simulation results (only when
    /// needed by simulation queries), global tool library, custom fonts, and project directory.
    pub(crate) fn query_project(
        &self,
        query: ProjectQuery,
        tool_library: Option<&chip_tools::ToolLibrary>,
    ) -> Result<QueryOutcome, QueryError> {
        let needs_sim = matches!(
            query,
            ProjectQuery::QuerySimulationMetrics { .. } | ProjectQuery::ProbeSimulatedStock { .. }
        );
        let needs_part_cads = matches!(
            query,
            ProjectQuery::InspectCadModel { .. }
                | ProjectQuery::MeasureCad { .. }
                | ProjectQuery::InspectSetup { .. }
                | ProjectQuery::MeasureSetupClearances { .. }
                | ProjectQuery::InspectToolpath { .. }
                | ProjectQuery::InspectSketch { .. }
        ) && !self.assets.part_cads.is_empty();
        let needs_fonts = matches!(query, ProjectQuery::InspectSketch { .. });

        let sim_map = needs_sim.then(|| self.active_sim_results_map());
        let part_cads = needs_part_cads.then(|| self.part_cad_docs_map());
        let proj_dir = self.active_project_dir();
        let custom_fonts = needs_fonts
            .then(|| self.project().load_custom_fonts(proj_dir))
            .filter(|f| !f.is_empty());

        let cad_rev = self.effective_cad_arc().map_or(0, |(_, r)| r);
        let mut qctx = QueryContext::empty().with_toolpath_cache(&self.toolpath_cache, cad_rev);
        if let Some(m) = &self.assets.model {
            qctx = qctx.with_primary_cad(m.doc.as_ref());
        }
        if let Some(docs) = part_cads.as_ref() {
            qctx = qctx.with_cad_docs(docs);
        }
        if let Some(sim) = sim_map.as_ref() {
            qctx = qctx.with_sim_results(sim);
        }
        if let Some(lib) = tool_library {
            qctx = qctx.with_tool_library(lib);
        }
        if let Some(fonts) = custom_fonts.as_ref() {
            qctx = qctx.with_custom_fonts(fonts);
        }
        if let Some(dir) = proj_dir {
            qctx = qctx.with_project_dir(dir);
        }
        self.doc_session.query(query, &qctx)
    }

    /// Returns the number of Undo snapshots currently recorded on this tab.
    #[must_use]
    pub(crate) fn undo_len(&self) -> usize {
        self.doc_session.undo_len()
    }

    /// Returns the number of Redo snapshots currently recorded on this tab.
    #[must_use]
    pub(crate) fn redo_len(&self) -> usize {
        self.doc_session.redo_len()
    }

    /// Returns whether this tab has any unsaved edits relative to its clean save/open point.
    #[must_use]
    pub fn is_dirty(&self) -> bool {
        self.session.clean_undo_len != Some(self.doc_session.undo_len())
    }

    /// Human-readable short title rendered in the top tab strip (plain ASCII safe).
    #[must_use]
    pub fn display_title(&self) -> String {
        if let Some(path) = &self.session.project_file_path
            && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
        {
            let trimmed = stem.strip_suffix(".chip").unwrap_or(stem);
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
        let name = self.project().project_name.trim();
        if !name.is_empty() {
            name.to_string()
        } else {
            "Untitled".to_string()
        }
    }

    /// Full hover tooltip text for this tab pill (full path or unsaved label + dirty status).
    #[must_use]
    pub fn tooltip_text(&self) -> String {
        let base = self
            .session
            .project_file_path
            .as_ref()
            .or(self.session.canonical_source_path.as_ref())
            .map_or_else(
                || format!("{} (unsaved)", self.display_title()),
                |p| p.display().to_string(),
            );
        if self.is_dirty() {
            format!("{base} - unsaved changes")
        } else {
            base
        }
    }

    pub(crate) fn matches_canonical_path(&self, canonical: &Path) -> bool {
        if let Some(src) = &self.session.canonical_source_path
            && src == canonical
        {
            return true;
        }
        if let Some(p) = &self.session.project_file_path
            && TabManager::canonicalize_path(p) == canonical
        {
            return true;
        }
        false
    }

    pub(crate) fn active_project_dir(&self) -> Option<&Path> {
        self.session
            .project_file_path
            .as_deref()
            .and_then(Path::parent)
            .or(self.session.bundle_extract_dir.as_deref())
    }

    pub(crate) fn virtual_project_file_path(&self) -> Option<PathBuf> {
        self.session.project_file_path.clone().or_else(|| {
            self.session
                .bundle_extract_dir
                .as_ref()
                .map(|d| d.join("project.chip.toml"))
        })
    }

    pub(crate) fn clear_bundle_extract_dir(&mut self) {
        if let Some(dir) = self.session.bundle_extract_dir.take() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    pub(crate) fn eval_context(&self) -> EvalContext {
        let (stock_x, stock_y, stock_z, top_z, bot_z) = match &self.assets.model {
            Some(m) if m.doc.aabb_mm.is_valid() => {
                let sz = m.doc.aabb_mm.size();
                (sz.x, sz.y, sz.z, m.doc.aabb_mm.max.z, m.doc.aabb_mm.min.z)
            }
            _ => (90.0, 70.0, 20.0, 20.0, 0.0),
        };
        let tool_d = self.workbench.wb_tool_dia.value_mm();
        EvalContext::new(self.project().display_units)
            .with_var("tool_d", tool_d)
            .with_var("tool_r", 0.5 * tool_d)
            .with_var("stock_x", stock_x)
            .with_var("stock_y", stock_y)
            .with_var("stock_z", stock_z)
            .with_var("model_top_z", top_z)
            .with_var("model_bottom_z", bot_z)
    }

    pub(crate) fn refresh_dependent_expressions(&mut self) {
        let ctx = self.eval_context();
        self.workbench.wb_stepover.refresh(&ctx);
        self.workbench.wb_clearance_z.refresh(&ctx);
    }

    pub(crate) fn has_geometry(&self) -> bool {
        self.assets.model.is_some() || !self.project().sketches.is_empty()
    }

    /// Returns `(Arc<CadDocument>, cad_revision)` for either the loaded 3D model or Pure-2D (`empty_cad`).
    pub(crate) fn effective_cad_arc(&self) -> Option<(Arc<CadDocument>, u64)> {
        if let Some(m) = &self.assets.model {
            Some((Arc::clone(&m.doc), m.revision))
        } else if !self.project().sketches.is_empty() {
            Some((Arc::clone(&self.assets.empty_cad), 0))
        } else {
            None
        }
    }

    pub(crate) fn begin_model_load_generation(&mut self) -> u64 {
        self.workers.load_generation = self.workers.load_generation.wrapping_add(1);
        self.workers.loading_in_flight = true;
        self.workers.last_load_error = None;
        self.workers.load_generation
    }

    pub(crate) fn cancel_in_flight_model_loads(&mut self) {
        self.workers.load_generation = self.workers.load_generation.wrapping_add(1);
        self.workers.loading_in_flight = false;
        while self.workers.job_rx.try_recv().is_ok() {}
    }

    pub(crate) fn reload_fixture_models_from_disk(&mut self) {
        self.assets.fixture_models.clear();
        let proj_dir = self.active_project_dir().map(Path::to_path_buf);
        for (id, doc) in self
            .project()
            .load_fixture_cad_documents(proj_dir.as_deref())
        {
            self.assets.fixture_models.insert(id, Arc::new(doc));
        }
        self.assets.fixture_models_revision = self.assets.alloc_revision();
        self.workers.cached_frame_geo = None;
    }

    pub(crate) fn sync_loaded_model_transform(&mut self) -> bool {
        let mut any_rebuilt = false;
        let mut latest_rev = self.assets.model.as_ref().map_or(0, |m| m.revision);

        if !self.assets.part_cads.is_empty() {
            let desired_list: Vec<(String, chip_cad::ModelTransform)> = self
                .project()
                .models
                .iter()
                .filter(|m| m.role.is_part())
                .map(|m| (m.id.clone(), m.transform))
                .collect();
            for (mid, desired_xf) in desired_list {
                let needs_rebuild = self
                    .assets
                    .part_cads
                    .get(&mid)
                    .is_some_and(|m| m.applied_transform != desired_xf);
                if !needs_rebuild {
                    continue;
                }
                let next_rev = self.assets.alloc_revision();
                if let Some(loaded) = self.assets.part_cads.get_mut(&mid) {
                    let new_doc = if desired_xf.is_identity() {
                        Arc::clone(&loaded.raw_doc)
                    } else {
                        Arc::new(loaded.raw_doc.transformed(&desired_xf))
                    };
                    loaded.picker = Arc::new(CadPicker::build(&new_doc));
                    loaded.topo = Arc::new(TopologyGraph::build(&new_doc));
                    loaded.doc = new_doc;
                    loaded.applied_transform = desired_xf;
                    loaded.revision = next_rev;
                    latest_rev = loaded.revision;
                    any_rebuilt = true;
                }
            }
            if any_rebuilt {
                self.assets.invalidate_composed_cache();
                self.assets.sync_active_setup_composed_model(
                    self.doc_session.doc(),
                    self.selection.active_setup_idx,
                );
            }
        } else if let Some(desired_xf) = self.project().primary_part_model().map(|m| m.transform)
            && self
                .assets
                .model
                .as_ref()
                .is_some_and(|m| m.applied_transform != desired_xf)
        {
            let next_rev = self.assets.alloc_revision();
            if let Some(loaded) = self.assets.model.as_mut() {
                let new_doc = if desired_xf.is_identity() {
                    Arc::clone(&loaded.raw_doc)
                } else {
                    Arc::new(loaded.raw_doc.transformed(&desired_xf))
                };
                loaded.picker = Arc::new(CadPicker::build(&new_doc));
                loaded.topo = Arc::new(TopologyGraph::build(&new_doc));
                loaded.doc = new_doc;
                loaded.applied_transform = desired_xf;
                loaded.revision = next_rev;
                latest_rev = loaded.revision;
                any_rebuilt = true;
            }
        }

        if !any_rebuilt {
            return false;
        }

        self.workers
            .dispatcher
            .cancel_stale_jobs(self.doc_session.doc(), latest_rev);
        self.sim_panel.cancel_in_flight();
        self.sim_panel.active_result = None;
        self.gcode_panel.invalidate_preview();
        self.highlight.hovered = None;
        self.highlight.selected = None;
        self.workers.cached_frame_geo = None;
        self.refresh_dependent_expressions();
        true
    }

    pub(crate) fn compute_frame_geo_signature(&self, auto_rotate_indexed_op: bool) -> u64 {
        use chip_project::hash_serde;
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.assets
            .model
            .as_ref()
            .map_or(0, |m| m.revision)
            .hash(&mut h);
        self.assets.fixture_models_revision.hash(&mut h);
        self.selection.active_setup_idx.hash(&mut h);
        match self.project().display_units {
            chip_math::DisplayUnit::Millimeter => 0_u8,
            chip_math::DisplayUnit::Inch => 1_u8,
        }
        .hash(&mut h);
        match self.selection.inspector_focus {
            InspectorFocus::Project => 0_u8.hash(&mut h),
            InspectorFocus::CadEntity => 1_u8.hash(&mut h),
            InspectorFocus::Model { model_idx } => {
                2_u8.hash(&mut h);
                model_idx.hash(&mut h);
            }
            InspectorFocus::Sketch { sketch_idx } => {
                3_u8.hash(&mut h);
                sketch_idx.hash(&mut h);
            }
            InspectorFocus::Setup { setup_idx } => {
                4_u8.hash(&mut h);
                setup_idx.hash(&mut h);
            }
            InspectorFocus::Operation { setup_idx, op_idx } => {
                5_u8.hash(&mut h);
                setup_idx.hash(&mut h);
                op_idx.hash(&mut h);
            }
            InspectorFocus::KeepOutRegion { region_idx } => {
                6_u8.hash(&mut h);
                region_idx.hash(&mut h);
            }
            InspectorFocus::ProjectTool { tool_idx } => {
                7_u8.hash(&mut h);
                tool_idx.hash(&mut h);
            }
        }
        hash_serde(&self.project().sketches, &mut h);
        if let Some(setup) = self.project().setups.get(self.selection.active_setup_idx) {
            for b in &setup.target_bodies {
                b.0.hash(&mut h);
            }
            hash_serde(&setup.model_transform, &mut h);
            hash_serde(&setup.wcs, &mut h);
            hash_serde(&setup.stock, &mut h);
            hash_serde(&setup.heights, &mut h);
            hash_serde(&setup.rotary, &mut h);
            hash_serde(&setup.fixtures, &mut h);
            setup.auto_avoid_fixtures_on_rapids.hash(&mut h);
            setup.emit_probe_datum_macro.hash(&mut h);
        }
        auto_rotate_indexed_op.hash(&mut h);
        let sim_active = self.highlight.is_sim_active();
        sim_active.hash(&mut h);
        if let InspectorFocus::Operation { setup_idx, op_idx } = self.selection.inspector_focus
            && let Some(setup) = self.project().setups.get(setup_idx)
            && let Some(op) = setup.operations.get(op_idx)
        {
            hash_serde(&op.selections, &mut h);
            hash_serde(&op.rotary, &mut h);
            matches!(op.runtime_status, OperationStatus::NeedsRepick { .. }).hash(&mut h);
        }
        if let InspectorFocus::KeepOutRegion { region_idx } = self.selection.inspector_focus
            && let Some(sr) = self.project().avoid_regions.get(region_idx)
        {
            hash_serde(sr, &mut h);
        }
        h.finish()
    }

    pub(crate) fn ensure_frame_geo_cached(
        &mut self,
        auto_rotate_indexed_op: bool,
    ) -> Arc<CachedFrameGeo> {
        let sig = self.compute_frame_geo_signature(auto_rotate_indexed_op);
        if self.workers.cached_frame_geo.as_ref().map(|c| c.sig) != Some(sig) {
            let eff_cad = self.effective_cad_arc();
            let resolved_setup = match self.project().setups.get(self.selection.active_setup_idx) {
                Some(setup) => {
                    let has_explicit_stock = matches!(
                        setup.stock,
                        chip_cam::StockConfig::FixedBox { .. }
                            | chip_cam::StockConfig::FixedCylinder { .. }
                    );
                    let doc_ref: Option<&CadDocument> = match eff_cad.as_ref() {
                        Some((doc, _)) => Some(doc.as_ref()),
                        None if setup.fixtures.iter().any(|f| f.enabled) || has_explicit_stock => {
                            Some(self.assets.empty_cad.as_ref())
                        }
                        None => None,
                    };
                    doc_ref.map(|doc| {
                        setup
                            .resolve_with_sketches(
                                doc,
                                &self.project().sketches,
                                self.project().display_units,
                            )
                            .map_err(|e| e.to_string())
                    })
                }
                None => None,
            };

            let mut resolved_fixtures: Vec<ResolvedFixtureSolid> = Vec::new();
            let mut fixture_mesh_arcs: Vec<Arc<TriMesh3D>> = Vec::new();
            let mut fixture_plate_overlays = Vec::new();
            if let (Some(Ok(rs)), Some(setup)) = (
                &resolved_setup,
                self.project().setups.get(self.selection.active_setup_idx),
            ) && !setup.fixtures.is_empty()
            {
                let eval_ctx = rs.eval_context(self.project().display_units);
                for fix in &setup.fixtures {
                    if !fix.enabled {
                        continue;
                    }
                    if let Ok(sol) = resolve_fixture_body_for_stock(
                        fix,
                        &rs.stock,
                        &eval_ctx,
                        rs.fixture_plate_wcs_shift_xy_mm,
                        &mut |id| self.assets.fixture_models.get(id).map(Arc::as_ref),
                    ) {
                        let mesh_arc = Arc::new(sol.mesh_wcs.clone());
                        let plate_ov = sol.plate_grid_overlay.clone().map(Arc::new);
                        fixture_mesh_arcs.push(mesh_arc);
                        fixture_plate_overlays.push(plate_ov);
                        resolved_fixtures.push(sol);
                    }
                }
            }

            let sketch_arcs: Vec<Arc<chip_sketch::SketchLayer>> = self
                .project()
                .sketches
                .iter()
                .map(|sk| Arc::new(sk.clone()))
                .collect();

            let sim_active = self.highlight.is_sim_active();
            let focused_extracted: Option<Result<ExtractedSelectionSummary, String>> = match (
                eff_cad.as_ref(),
                &resolved_setup,
                self.selection.inspector_focus,
            ) {
                (Some((doc, _)), Some(Ok(rs)), InspectorFocus::Operation { setup_idx, op_idx }) => {
                    if let Some(setup) = self.project().setups.get(setup_idx)
                        && let Some(op) = setup.operations.get(op_idx)
                        && !matches!(op.runtime_status, OperationStatus::NeedsRepick { .. })
                    {
                        let eff_rs = if setup_idx == self.selection.active_setup_idx {
                            viewport_controller::effective_setup_for_indexed_preview(
                                rs,
                                auto_rotate_indexed_op,
                                sim_active,
                                op,
                            )
                        } else {
                            std::borrow::Cow::Borrowed(rs)
                        };
                        Some(
                            extract_selection_features_with_sketches(
                                doc,
                                &self.project().sketches,
                                eff_rs.as_ref(),
                                &op.selections,
                            )
                            .map_err(|e| e.to_string()),
                        )
                    } else {
                        None
                    }
                }
                _ => None,
            };

            let built = Arc::new(CachedFrameGeo {
                sig,
                resolved_setup,
                resolved_fixtures,
                fixture_mesh_arcs,
                fixture_plate_overlays,
                sketch_arcs,
                focused_extracted,
            });
            self.workers.cached_frame_geo = Some(Arc::clone(&built));
            return built;
        }
        // Safe: just verified `cached_frame_geo` is `Some` with matching signature above.
        if let Some(cached) = &self.workers.cached_frame_geo {
            Arc::clone(cached)
        } else {
            Arc::new(CachedFrameGeo {
                sig,
                resolved_setup: None,
                resolved_fixtures: Vec::new(),
                fixture_mesh_arcs: Vec::new(),
                fixture_plate_overlays: Vec::new(),
                sketch_arcs: Vec::new(),
                focused_extracted: None,
            })
        }
    }

    pub(crate) fn active_resolved_setup(
        &mut self,
        auto_rotate_indexed_op: bool,
    ) -> Option<Result<ResolvedSetup, String>> {
        self.ensure_frame_geo_cached(auto_rotate_indexed_op)
            .resolved_setup
            .clone()
    }

    pub(crate) fn compute_setup_machinability_signature(
        &self,
        setup_idx: usize,
        global_tools: &chip_tools::ToolLibrary,
        active_machine: Option<&chip_machines::MachineDefinition>,
    ) -> Option<u64> {
        use chip_project::hash_serde;
        let setup = self.project().setups.get(setup_idx)?;
        let mut h = std::collections::hash_map::DefaultHasher::new();
        setup_idx.hash(&mut h);
        (setup_idx == self.selection.active_setup_idx).hash(&mut h);
        self.assets
            .model
            .as_ref()
            .map_or(0_u64, |m| m.revision)
            .hash(&mut h);
        match self.project().display_units {
            chip_math::DisplayUnit::Millimeter => 0_u8,
            chip_math::DisplayUnit::Inch => 1_u8,
        }
        .hash(&mut h);
        hash_serde(&self.project().workpiece_material, &mut h);
        hash_serde(&self.project().sketches, &mut h);
        match active_machine {
            Some(m) => {
                1_u8.hash(&mut h);
                hash_serde(m, &mut h);
            }
            None => 0_u8.hash(&mut h),
        }
        setup.id.hash(&mut h);
        setup.name.hash(&mut h);
        for b in &setup.target_bodies {
            b.0.hash(&mut h);
        }
        hash_serde(&setup.model_transform, &mut h);
        hash_serde(&setup.wcs, &mut h);
        hash_serde(&setup.stock, &mut h);
        hash_serde(&setup.stock_transform, &mut h);
        hash_serde(&setup.heights, &mut h);
        hash_serde(&setup.rotary, &mut h);
        hash_serde(&setup.part_placements, &mut h);
        setup.operations.len().hash(&mut h);
        for op in &setup.operations {
            hash_serde(op, &mut h);
            if let Some(tid) = &op.tool_id
                && let Some(tool) = self.project().tool(tid).or_else(|| global_tools.tool(tid))
            {
                1_u8.hash(&mut h);
                hash_serde(tool, &mut h);
            } else {
                0_u8.hash(&mut h);
            }
        }
        Some(h.finish())
    }

    /// Returns cached `(SetupMachinabilityReport, machine_limit_warnings)` for `setup_idx`,
    /// recomputing only when the setup's deterministic input signature changes.
    pub(crate) fn ensure_setup_machinability_cached(
        &mut self,
        setup_idx: usize,
        global_tools: &chip_tools::ToolLibrary,
        active_machine: Option<&chip_machines::MachineDefinition>,
    ) -> Option<(Arc<chip_cam::SetupMachinabilityReport>, Arc<Vec<String>>)> {
        let sig =
            self.compute_setup_machinability_signature(setup_idx, global_tools, active_machine)?;
        if let Some(entry) = self
            .workers
            .machinability_cache
            .by_setup_idx
            .get(&setup_idx)
            && entry.sig == sig
        {
            return Some((
                Arc::clone(&entry.report),
                Arc::clone(&entry.machine_warnings),
            ));
        }

        let is_active_setup = setup_idx == self.selection.active_setup_idx;
        let same_uncomposed_cad = !is_active_setup
            && self
                .project()
                .setups
                .get(setup_idx)
                .is_some_and(|s| s.part_placements.is_empty())
            && self
                .project()
                .setups
                .get(self.selection.active_setup_idx)
                .is_none_or(|s| s.part_placements.is_empty());
        let cad_ref = (is_active_setup || same_uncomposed_cad)
            .then(|| self.assets.model.as_ref().map(|m| m.doc.as_ref()))
            .flatten();

        let report = chip_project::evaluate_setup_machinability(
            self.project(),
            setup_idx,
            global_tools,
            active_machine,
            cad_ref,
        )?;
        let machine_warnings = match (active_machine, self.project().setups.get(setup_idx)) {
            (Some(m), Some(setup)) => {
                chip_project::validate_setup_machine_limits(self.project(), setup, m, cad_ref)
            }
            _ => Vec::new(),
        };

        let report_arc = Arc::new(report);
        let warnings_arc = Arc::new(machine_warnings);
        self.workers.machinability_cache.recompute_count += 1;
        self.workers.machinability_cache.by_setup_idx.insert(
            setup_idx,
            CachedSetupMachinability {
                sig,
                report: Arc::clone(&report_arc),
                machine_warnings: Arc::clone(&warnings_arc),
            },
        );
        let setup_count = self.project().setups.len();
        self.workers
            .machinability_cache
            .by_setup_idx
            .retain(|&idx, _| idx < setup_count);
        Some((report_arc, warnings_arc))
    }

    /// Returns a cached [`chip_cam::OperationMachinabilityReport`] for `(setup_idx, op_idx)`.
    ///
    /// Reuses the per-setup machinability cache directly for standard 3-axis / rotary-native
    /// operations, and caches the virtual-frame report separately when `Indexed3Plus1` preview
    /// auto-rotation alters the resolved setup frame.
    pub(crate) fn ensure_operation_machinability_cached(
        &mut self,
        setup_idx: usize,
        op_idx: usize,
        global_tools: &chip_tools::ToolLibrary,
        active_machine: Option<&chip_machines::MachineDefinition>,
        eff_resolved: Option<&ResolvedSetup>,
        uses_indexed_virtual_setup: bool,
    ) -> Option<chip_cam::OperationMachinabilityReport> {
        if !uses_indexed_virtual_setup {
            let (setup_rep, _) =
                self.ensure_setup_machinability_cached(setup_idx, global_tools, active_machine)?;
            return setup_rep.operations.get(op_idx).cloned();
        }
        let base_sig =
            self.compute_setup_machinability_signature(setup_idx, global_tools, active_machine)?;
        let mut h = std::collections::hash_map::DefaultHasher::new();
        base_sig.hash(&mut h);
        op_idx.hash(&mut h);
        uses_indexed_virtual_setup.hash(&mut h);
        if let Some(rs) = eff_resolved {
            1_u8.hash(&mut h);
            rs.frame.origin_mm.x.to_bits().hash(&mut h);
            rs.frame.origin_mm.y.to_bits().hash(&mut h);
            rs.frame.origin_mm.z.to_bits().hash(&mut h);
            rs.frame.z_axis.x.to_bits().hash(&mut h);
            rs.frame.z_axis.y.to_bits().hash(&mut h);
            rs.frame.z_axis.z.to_bits().hash(&mut h);
        } else {
            0_u8.hash(&mut h);
        }
        let op_sig = h.finish();
        if let Some(cached) = &self.workers.machinability_cache.focused_indexed_op
            && cached.sig == op_sig
        {
            return Some((*cached.report).clone());
        }
        let cad_ref = self.assets.model.as_ref().map(|m| m.doc.as_ref());
        let rep = chip_project::evaluate_operation_machinability(
            self.project(),
            setup_idx,
            op_idx,
            global_tools,
            active_machine,
            eff_resolved,
            cad_ref,
        )?;
        self.workers.machinability_cache.recompute_count += 1;
        self.workers.machinability_cache.focused_indexed_op = Some(CachedFocusedOpMachinability {
            sig: op_sig,
            report: Arc::new(rep.clone()),
        });
        Some(rep)
    }
}

/// Document payload hosted inside a unified [`WorkspaceTab`].
pub enum TabContent {
    CamProject(Box<ProjectTab>),
    GCodeBackplot(Box<BackplotTab>),
    MachineDefinition(Box<MachineEditorTab>),
    PostProfile(Box<PostEditorTab>),
    ToolLibrary(Box<ToolLibraryTab>),
}

/// Unified first-class workspace tab hosting any of the five desktop document kinds
/// (`CamProject`, `GCodeBackplot`, `MachineDefinition`, `PostProfile`, `ToolLibrary`).
pub struct WorkspaceTab {
    pub id: TabId,
    pub content: TabContent,
}

impl WorkspaceTab {
    #[must_use]
    pub const fn id(&self) -> TabId {
        self.id
    }

    #[must_use]
    pub const fn kind(&self) -> TabKind {
        match &self.content {
            TabContent::CamProject(_) => TabKind::CamProject,
            TabContent::GCodeBackplot(_) => TabKind::GCodeBackplot,
            TabContent::MachineDefinition(_) => TabKind::MachineDefinition,
            TabContent::PostProfile(_) => TabKind::PostProfile,
            TabContent::ToolLibrary(_) => TabKind::ToolLibrary,
        }
    }

    #[must_use]
    pub fn as_project(&self) -> Option<&ProjectTab> {
        match &self.content {
            TabContent::CamProject(p) => Some(p),
            _ => None,
        }
    }

    pub fn as_project_mut(&mut self) -> Option<&mut ProjectTab> {
        match &mut self.content {
            TabContent::CamProject(p) => Some(p),
            _ => None,
        }
    }

    #[must_use]
    pub fn as_backplot(&self) -> Option<&BackplotTab> {
        match &self.content {
            TabContent::GCodeBackplot(b) => Some(b),
            _ => None,
        }
    }

    pub fn as_backplot_mut(&mut self) -> Option<&mut BackplotTab> {
        match &mut self.content {
            TabContent::GCodeBackplot(b) => Some(b),
            _ => None,
        }
    }

    #[must_use]
    pub fn as_machine(&self) -> Option<&MachineEditorTab> {
        match &self.content {
            TabContent::MachineDefinition(m) => Some(m),
            _ => None,
        }
    }

    pub fn as_machine_mut(&mut self) -> Option<&mut MachineEditorTab> {
        match &mut self.content {
            TabContent::MachineDefinition(m) => Some(m),
            _ => None,
        }
    }

    #[must_use]
    pub fn as_post(&self) -> Option<&PostEditorTab> {
        match &self.content {
            TabContent::PostProfile(p) => Some(p),
            _ => None,
        }
    }

    pub fn as_post_mut(&mut self) -> Option<&mut PostEditorTab> {
        match &mut self.content {
            TabContent::PostProfile(p) => Some(p),
            _ => None,
        }
    }

    #[must_use]
    pub fn as_tool_library(&self) -> Option<&ToolLibraryTab> {
        match &self.content {
            TabContent::ToolLibrary(t) => Some(t),
            _ => None,
        }
    }

    pub fn as_tool_library_mut(&mut self) -> Option<&mut ToolLibraryTab> {
        match &mut self.content {
            TabContent::ToolLibrary(t) => Some(t),
            _ => None,
        }
    }

    #[must_use]
    pub fn display_title(&self) -> String {
        match &self.content {
            TabContent::CamProject(p) => p.display_title(),
            TabContent::GCodeBackplot(b) => b.display_title(),
            TabContent::MachineDefinition(m) => m.display_title(),
            TabContent::PostProfile(p) => p.display_title(),
            TabContent::ToolLibrary(t) => t.display_title(),
        }
    }

    #[must_use]
    pub fn tooltip_text(&self) -> String {
        match &self.content {
            TabContent::CamProject(p) => p.tooltip_text(),
            TabContent::GCodeBackplot(b) => b.tooltip_text(),
            TabContent::MachineDefinition(m) => m.tooltip_text(),
            TabContent::PostProfile(p) => p.tooltip_text(),
            TabContent::ToolLibrary(t) => t.tooltip_text(),
        }
    }

    #[must_use]
    pub fn is_dirty(&self) -> bool {
        match &self.content {
            TabContent::CamProject(p) => p.is_dirty(),
            TabContent::GCodeBackplot(_) => false,
            TabContent::MachineDefinition(m) => m.is_dirty(),
            TabContent::PostProfile(p) => p.is_dirty(),
            TabContent::ToolLibrary(t) => t.is_dirty(),
        }
    }

    #[must_use]
    pub fn file_path(&self) -> Option<&Path> {
        match &self.content {
            TabContent::CamProject(p) => p
                .session
                .project_file_path
                .as_deref()
                .or(p.session.canonical_source_path.as_deref()),
            TabContent::GCodeBackplot(b) => b
                .session
                .file_path
                .as_deref()
                .or(b.canonical_source_path.as_deref()),
            TabContent::MachineDefinition(m) => m.file_path.as_deref(),
            TabContent::PostProfile(p) => p.file_path.as_deref(),
            TabContent::ToolLibrary(t) => t.file_path.as_deref(),
        }
    }

    #[must_use]
    pub fn matches_canonical_path(&self, canonical: &Path) -> bool {
        match &self.content {
            TabContent::CamProject(p) => p.matches_canonical_path(canonical),
            TabContent::GCodeBackplot(b) => b.matches_canonical_path(canonical),
            TabContent::MachineDefinition(m) => m.matches_canonical_path(canonical),
            TabContent::PostProfile(p) => p.matches_canonical_path(canonical),
            TabContent::ToolLibrary(t) => t.matches_canonical_path(canonical),
        }
    }
}

/// Read-only structured metadata describing one open workspace tab (for MCP, tests, and UI).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabSummary {
    pub tab_id: u64,
    pub kind: TabKind,
    pub title: String,
    pub path: Option<String>,
    pub dirty: bool,
    pub active: bool,
}

/// Scope of an interactive unsaved-changes close flow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PendingCloseKind {
    CloseTab,
    CloseOtherTabs { keep_id: TabId },
    CloseAllTabs,
    QuitApp,
}

/// State machine driving sequential unsaved-changes prompts across 1 or many dirty tabs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingCloseAction {
    pub kind: PendingCloseKind,
    pub current_tab_id: TabId,
    pub remaining_tab_ids: Vec<TabId>,
}

impl PendingCloseAction {
    /// Counts how many dirty tabs (including `current_tab_id`) remain in this close batch.
    #[must_use]
    pub fn dirty_count(&self, manager: &TabManager) -> usize {
        let cur = usize::from(
            manager
                .workspace_tab_by_id(self.current_tab_id)
                .is_some_and(WorkspaceTab::is_dirty),
        );
        let rest = self
            .remaining_tab_ids
            .iter()
            .filter(|&&id| {
                manager
                    .workspace_tab_by_id(id)
                    .is_some_and(WorkspaceTab::is_dirty)
            })
            .count();
        cur + rest
    }
}

/// Validated index into [`TabManager::tabs`] known to refer to a [`TabContent::CamProject`] tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ProjectTabIdx(pub(crate) usize);

impl std::ops::Index<ProjectTabIdx> for TabManager {
    type Output = ProjectTab;

    fn index(&self, index: ProjectTabIdx) -> &Self::Output {
        match &self.tabs[index.0].content {
            TabContent::CamProject(p) => p,
            _ => unreachable!("ProjectTabIdx always points to a CamProject tab"),
        }
    }
}

impl std::ops::IndexMut<ProjectTabIdx> for TabManager {
    fn index_mut(&mut self, index: ProjectTabIdx) -> &mut Self::Output {
        match &mut self.tabs[index.0].content {
            TabContent::CamProject(p) => p,
            _ => unreachable!("ProjectTabIdx always points to a CamProject tab"),
        }
    }
}

/// Manages zero or more open [`WorkspaceTab`]s, active tab focus, global monotonic CAD revision
/// allocation, and the unsaved-changes close queue.
pub struct TabManager {
    pub tabs: Vec<WorkspaceTab>,
    pub active_tab_idx: Option<usize>,
    pub next_tab_id: u64,
    pub global_cad_revision: Arc<AtomicU64>,
    pub pending_close: Option<PendingCloseAction>,
}

impl Default for TabManager {
    fn default() -> Self {
        Self::new()
    }
}

impl TabManager {
    /// Creates an empty [`TabManager`] (`0` tabs, `active_tab_idx == None`, Welcome View active).
    #[must_use]
    pub fn new() -> Self {
        Self {
            tabs: Vec::new(),
            active_tab_idx: None,
            next_tab_id: 1,
            global_cad_revision: Arc::new(AtomicU64::new(1)),
            pending_close: None,
        }
    }

    pub fn alloc_tab_id(&mut self) -> TabId {
        let id = TabId(self.next_tab_id);
        self.next_tab_id = self.next_tab_id.saturating_add(1);
        id
    }

    /// Allocates the next globally unique CAD/fixture revision across all open tabs.
    #[must_use]
    pub fn alloc_revision(&self) -> u64 {
        self.global_cad_revision.fetch_add(1, Ordering::Relaxed)
    }

    /// Returns `true` when zero workspace tabs are open and the main window shows the Welcome View.
    #[must_use]
    pub fn is_welcome_view(&self) -> bool {
        self.tabs.is_empty()
    }

    #[must_use]
    pub fn tab_count(&self) -> usize {
        self.tabs.len()
    }

    #[must_use]
    pub fn active_workspace_tab(&self) -> Option<&WorkspaceTab> {
        self.active_tab_idx.and_then(|idx| self.tabs.get(idx))
    }

    pub fn active_workspace_tab_mut(&mut self) -> Option<&mut WorkspaceTab> {
        self.active_tab_idx.and_then(|idx| self.tabs.get_mut(idx))
    }

    #[must_use]
    pub fn active_tab_kind(&self) -> Option<TabKind> {
        self.active_workspace_tab().map(WorkspaceTab::kind)
    }

    #[must_use]
    pub fn active_tab(&self) -> Option<&ProjectTab> {
        self.active_workspace_tab()
            .and_then(WorkspaceTab::as_project)
    }

    pub fn active_tab_mut(&mut self) -> Option<&mut ProjectTab> {
        self.active_workspace_tab_mut()
            .and_then(WorkspaceTab::as_project_mut)
    }

    #[must_use]
    pub fn active_project_tab_idx(&self) -> Option<usize> {
        let idx = self.active_tab_idx?;
        self.tabs.get(idx)?.as_project()?;
        Some(idx)
    }

    #[must_use]
    pub(crate) fn active_project_tab_handle(&self) -> Option<ProjectTabIdx> {
        self.active_project_tab_idx().map(ProjectTabIdx)
    }

    #[must_use]
    pub fn active_backplot_tab(&self) -> Option<&BackplotTab> {
        self.active_workspace_tab()
            .and_then(WorkspaceTab::as_backplot)
    }

    pub fn active_backplot_tab_mut(&mut self) -> Option<&mut BackplotTab> {
        self.active_workspace_tab_mut()
            .and_then(WorkspaceTab::as_backplot_mut)
    }

    #[must_use]
    pub fn backplot_tab_by_id(&self, id: TabId) -> Option<&BackplotTab> {
        self.workspace_tab_by_id(id)
            .and_then(WorkspaceTab::as_backplot)
    }

    pub fn backplot_tab_by_id_mut(&mut self, id: TabId) -> Option<&mut BackplotTab> {
        self.workspace_tab_by_id_mut(id)
            .and_then(WorkspaceTab::as_backplot_mut)
    }

    pub fn iter_backplot_tabs(&self) -> impl Iterator<Item = &BackplotTab> {
        self.tabs.iter().filter_map(WorkspaceTab::as_backplot)
    }

    #[must_use]
    pub fn backplot_tab_count(&self) -> usize {
        self.iter_backplot_tabs().count()
    }

    #[must_use]
    pub fn find_backplot_tab_by_canonical_path(&self, path: &Path) -> Option<TabId> {
        let canonical = Self::canonicalize_path(path);
        self.tabs
            .iter()
            .find(|t| {
                t.as_backplot()
                    .is_some_and(|b| b.matches_canonical_path(&canonical))
            })
            .map(WorkspaceTab::id)
    }

    #[must_use]
    pub fn active_machine_tab(&self) -> Option<&MachineEditorTab> {
        self.active_workspace_tab()
            .and_then(WorkspaceTab::as_machine)
    }

    pub fn active_machine_tab_mut(&mut self) -> Option<&mut MachineEditorTab> {
        self.active_workspace_tab_mut()
            .and_then(WorkspaceTab::as_machine_mut)
    }

    #[must_use]
    pub fn active_post_tab(&self) -> Option<&PostEditorTab> {
        self.active_workspace_tab().and_then(WorkspaceTab::as_post)
    }

    pub fn active_post_tab_mut(&mut self) -> Option<&mut PostEditorTab> {
        self.active_workspace_tab_mut()
            .and_then(WorkspaceTab::as_post_mut)
    }

    #[must_use]
    pub fn active_tool_library_tab(&self) -> Option<&ToolLibraryTab> {
        self.active_workspace_tab()
            .and_then(WorkspaceTab::as_tool_library)
    }

    pub fn active_tool_library_tab_mut(&mut self) -> Option<&mut ToolLibraryTab> {
        self.active_workspace_tab_mut()
            .and_then(WorkspaceTab::as_tool_library_mut)
    }

    #[must_use]
    pub fn active_tab_id(&self) -> Option<TabId> {
        self.active_workspace_tab().map(WorkspaceTab::id)
    }

    #[must_use]
    pub fn workspace_tab_by_id(&self, id: TabId) -> Option<&WorkspaceTab> {
        self.tabs.iter().find(|t| t.id == id)
    }

    pub fn workspace_tab_by_id_mut(&mut self, id: TabId) -> Option<&mut WorkspaceTab> {
        self.tabs.iter_mut().find(|t| t.id == id)
    }

    #[must_use]
    pub fn tab_by_id(&self, id: TabId) -> Option<&ProjectTab> {
        self.workspace_tab_by_id(id)
            .and_then(WorkspaceTab::as_project)
    }

    pub fn tab_by_id_mut(&mut self, id: TabId) -> Option<&mut ProjectTab> {
        self.workspace_tab_by_id_mut(id)
            .and_then(WorkspaceTab::as_project_mut)
    }

    #[must_use]
    pub fn project_tab_at(&self, idx: usize) -> Option<&ProjectTab> {
        self.tabs.get(idx).and_then(WorkspaceTab::as_project)
    }

    pub fn project_tab_at_mut(&mut self, idx: usize) -> Option<&mut ProjectTab> {
        self.tabs
            .get_mut(idx)
            .and_then(WorkspaceTab::as_project_mut)
    }

    pub fn iter_project_tabs(&self) -> impl Iterator<Item = &ProjectTab> {
        self.tabs.iter().filter_map(WorkspaceTab::as_project)
    }

    pub fn iter_project_tabs_mut(&mut self) -> impl Iterator<Item = &mut ProjectTab> {
        self.tabs
            .iter_mut()
            .filter_map(WorkspaceTab::as_project_mut)
    }

    #[must_use]
    pub fn index_of(&self, id: TabId) -> Option<usize> {
        self.tabs.iter().position(|t| t.id == id)
    }

    #[must_use]
    pub fn canonicalize_path(path: &Path) -> PathBuf {
        std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
    }

    #[must_use]
    pub fn find_by_canonical_path(&self, path: &Path) -> Option<TabId> {
        let canonical = Self::canonicalize_path(path);
        self.tabs
            .iter()
            .find(|t| t.matches_canonical_path(&canonical))
            .map(WorkspaceTab::id)
    }

    #[must_use]
    pub fn find_machine_tab_by_id(&self, machine_id: &str) -> Option<TabId> {
        self.tabs
            .iter()
            .find(|t| {
                t.as_machine()
                    .is_some_and(|m| m.matches_library_id(machine_id))
            })
            .map(WorkspaceTab::id)
    }

    #[must_use]
    pub fn find_post_tab_by_id(&self, post_id: &str) -> Option<TabId> {
        self.tabs
            .iter()
            .find(|t| t.as_post().is_some_and(|p| p.matches_library_id(post_id)))
            .map(WorkspaceTab::id)
    }

    pub fn push_and_activate(&mut self, tab: ProjectTab) -> TabId {
        let id = tab.id;
        self.push_workspace_tab_and_activate(WorkspaceTab {
            id,
            content: TabContent::CamProject(Box::new(tab)),
        })
    }

    pub fn push_workspace_tab_and_activate(&mut self, tab: WorkspaceTab) -> TabId {
        let id = tab.id;
        self.tabs.push(tab);
        self.active_tab_idx = Some(self.tabs.len() - 1);
        id
    }

    pub fn switch_to_index(&mut self, idx: usize) -> bool {
        if idx >= self.tabs.len() {
            return false;
        }
        let changed = self.active_tab_idx != Some(idx);
        self.active_tab_idx = Some(idx);
        changed
    }

    pub fn switch_to_id(&mut self, id: TabId) -> bool {
        let Some(idx) = self.index_of(id) else {
            return false;
        };
        self.switch_to_index(idx)
    }

    pub fn cycle_tab(&mut self, delta: isize) -> Option<TabId> {
        let len = self.tabs.len();
        if len <= 1 {
            return None;
        }
        let cur = self.active_tab_idx.unwrap_or(0) as isize;
        let next = (cur + delta).rem_euclid(len as isize) as usize;
        self.active_tab_idx = Some(next);
        self.tabs.get(next).map(WorkspaceTab::id)
    }

    /// Removes the tab with `id`, adjusting `active_tab_idx` to the nearest remaining tab or `None`
    /// if the last tab was closed.
    pub fn remove_tab_by_id(&mut self, id: TabId) -> Option<WorkspaceTab> {
        let idx = self.index_of(id)?;
        let removed = self.tabs.remove(idx);
        if self.tabs.is_empty() {
            self.active_tab_idx = None;
        } else {
            let new_idx = match self.active_tab_idx {
                Some(active) if active > idx => active - 1,
                Some(active) if active >= self.tabs.len() => self.tabs.len() - 1,
                Some(active) => active,
                None => 0,
            };
            self.active_tab_idx = Some(new_idx);
        }
        Some(removed)
    }

    #[must_use]
    pub fn any_dirty(&self) -> bool {
        self.tabs.iter().any(WorkspaceTab::is_dirty)
    }

    #[must_use]
    pub fn summaries(&self) -> Vec<TabSummary> {
        let active_idx = self.active_tab_idx;
        self.tabs
            .iter()
            .enumerate()
            .map(|(idx, tab)| TabSummary {
                tab_id: tab.id.0,
                kind: tab.kind(),
                title: tab.display_title(),
                path: tab.file_path().map(|p| p.display().to_string()),
                dirty: tab.is_dirty(),
                active: active_idx == Some(idx),
            })
            .collect()
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// High-Level Tab Lifecycle & Unsaved-Close Orchestration on `ChipCutterApp`
// ─────────────────────────────────────────────────────────────────────────────

impl ChipCutterApp {
    /// Returns `true` when zero project tabs are open and the embedded Welcome View is active.
    #[must_use]
    pub fn is_welcome_view(&self) -> bool {
        self.tab_manager.is_welcome_view()
    }

    /// Returns the number of currently open project tabs (`0` in the Welcome View).
    #[must_use]
    pub fn tab_count(&self) -> usize {
        self.tab_manager.tab_count()
    }

    /// Read-only access to the active [`ProjectTab`], or `None` in the zero-tab Welcome View.
    #[must_use]
    pub fn active_tab(&self) -> Option<&ProjectTab> {
        self.tab_manager.active_tab()
    }

    /// Mutable access to the active [`ProjectTab`], or `None` in the zero-tab Welcome View.
    pub fn active_tab_mut(&mut self) -> Option<&mut ProjectTab> {
        self.tab_manager.active_tab_mut()
    }

    /// Returns the active tab's [`TabId`], or `None` in the zero-tab Welcome View.
    #[must_use]
    pub fn active_tab_id(&self) -> Option<TabId> {
        self.tab_manager.active_tab_id()
    }

    /// Returns structured metadata for every open tab in display order.
    #[must_use]
    pub fn tab_summaries(&self) -> Vec<TabSummary> {
        self.tab_manager.summaries()
    }

    /// Returns the currently pending unsaved-changes close action, if any.
    #[must_use]
    pub fn pending_close_action(&self) -> Option<&PendingCloseAction> {
        self.tab_manager.pending_close.as_ref()
    }

    /// Clears GPU scene caches so a tab switch or closing the last tab never flashes stale geometry.
    pub(crate) fn invalidate_viewport_for_tab_change(&mut self) {
        if let Some(vp) = &mut self.viewport_renderer {
            vp.invalidate_scene_caches();
        }
    }

    /// Appends a log line to the active tab's log (or the global app log when in Welcome View).
    pub(crate) fn push_log(&mut self, msg: impl Into<String>) {
        let text = msg.into();
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.logs.push(text);
        } else {
            self.global_logs.push(text);
        }
    }

    /// Constructs a fresh, isolated blank [`ProjectTab`] inheriting global user preferences,
    /// active theme, default machine, and shared GPU compute context.
    pub(crate) fn build_blank_tab(&mut self, name: &str, auto_sim_after_gen: bool) -> ProjectTab {
        let id = self.tab_manager.alloc_tab_id();
        let rev_counter = Arc::clone(&self.tab_manager.global_cad_revision);
        let prefs = &self.session.prefs;
        let (job_tx, job_rx) = crossbeam_channel::unbounded();
        let (reach_job_tx, reach_job_rx) = crossbeam_channel::unbounded();
        let repaint_ctx = self.egui_ctx.clone();
        let dispatcher = JobDispatcher::new(Some(Arc::new(move || {
            repaint_ctx.request_repaint();
        })));

        let mut camera = CadCamera {
            mouse_preset: prefs.mouse_preset,
            ..CadCamera::default()
        };
        camera.set_orbit_mode(prefs.orbit_mode);
        if !prefs.orthographic && camera.projection.is_orthographic() {
            camera.toggle_projection();
        }

        let default_mid = &prefs.default_machine_id;
        let non_default_machine = self
            .machines
            .iter()
            .find(|m| m.id.eq_ignore_ascii_case(default_mid))
            .or_else(|| self.machines.first())
            .filter(|m| m.id != chip_machines::DEFAULT_MACHINE_ID)
            .cloned()
            .map(Box::new);
        let tab_name = if name.trim().is_empty() {
            "Untitled Job"
        } else {
            name
        };
        let doc_session = ProjectSession::create_new(NewProjectSpec {
            name: tab_name.to_string(),
            display_units: prefs.default_units,
            machine_id: None,
            machine_file: None,
            machine_definition: non_default_machine,
            workpiece_material: None,
            pure_2d: false,
            pure_2d_sheet_thickness_mm: None,
            stock: None,
            starter_tools: Some(Vec::new()),
            enable_rotary: false,
            config_dir: None,
        })
        .unwrap_or_else(|_| {
            let mut fallback = ProjectDocument::new(tab_name);
            fallback.display_units = prefs.default_units;
            ProjectSession::with_history_depth(fallback, 100)
        });

        #[cfg(feature = "gpu-compute")]
        let mut sim_panel = SimulationPanelState::with_prefs_and_gpu(
            prefs.sim_engine,
            prefs.sim_backend,
            self.shared_gpu_ctx.clone(),
        );
        #[cfg(not(feature = "gpu-compute"))]
        let mut sim_panel = SimulationPanelState::with_prefs(prefs.sim_engine, prefs.sim_backend);
        sim_panel.resolution = prefs.sim_resolution;
        sim_panel.mesh_skinning = prefs.sim_mesh_skinning;
        if let Some(st) = &self.self_test {
            if let Some(eng) = st.capture.sim_engine {
                sim_panel.engine = eng;
            }
            if let Some(backend) = st.capture.sim_backend {
                sim_panel.backend_choice = backend;
            }
            if let Some(res) = st.capture.sim_resolution {
                sim_panel.resolution = res;
            }
            sim_panel.show_error_heatmap = st.capture.sim_heatmap;
        }

        let highlight = HighlightState {
            theme: self.theme,
            show_toolpaths: prefs.show_toolpaths,
            show_rapids: prefs.show_rapids,
            show_stock: prefs.show_stock,
            show_fixtures: prefs.show_fixtures,
            ghost_part: prefs.ghost_part,
            ..HighlightState::default()
        };

        let logs = if self.session.suppress_prefs_save {
            Vec::new()
        } else {
            vec![format!("ChipCutter v{APP_VERSION} initialized.")]
        };

        ProjectTab {
            id,
            doc_session,
            toolpath_cache: ToolpathCache::new(128),
            assets: CadAssetsState::with_revision_counter(rev_counter),
            workers: BackgroundWorkers {
                dispatcher,
                loading_in_flight: false,
                load_generation: 0,
                last_load_error: None,
                job_tx,
                job_rx,
                cached_frame_geo: None,
                machinability_cache: MachinabilityCache::default(),
                boundary_preview_cache: BoundaryPreviewCache::default(),
                reach_cache_key: None,
                reach_in_flight_key: None,
                reach_job_tx,
                reach_job_rx,
                reach_result: None,
            },
            selection: SelectionAndPickState::default(),
            camera,
            highlight,
            sim_panel,
            gcode_panel: GCodePreviewPanelState::default(),
            logs,
            overlay_prefs: ViewportOverlayPrefs::new(auto_sim_after_gen),
            workbench: WorkbenchEvalInputs::default(),
            session: TabSessionState::default(),
        }
    }

    /// Creates a new blank project tab, activates it, invalidates GPU scene caches, and syncs
    /// active machine tools.
    pub fn open_new_blank_tab(&mut self, name: &str) -> TabId {
        let auto_sim = !self.session.suppress_prefs_save;
        let tab = self.build_blank_tab(name, auto_sim);
        let id = self.tab_manager.push_and_activate(tab);
        self.invalidate_viewport_for_tab_change();
        self.sync_active_machine_tools();
        self.egui_ctx.request_repaint();
        id
    }

    /// Ensures a `CamProject` tab is active, activating an existing `CamProject` tab if one is
    /// open or creating `"Untitled Job"` if none exists.
    pub(crate) fn ensure_active_tab(&mut self) -> TabId {
        if let Some(tab) = self.tab_manager.active_tab() {
            return tab.id;
        }
        if let Some(existing_id) = self
            .tab_manager
            .tabs
            .iter()
            .rev()
            .find(|t| t.kind() == TabKind::CamProject)
            .map(WorkspaceTab::id)
        {
            let _ = self.switch_to_tab(existing_id);
            return existing_id;
        }
        self.open_new_blank_tab("Untitled Job")
    }

    /// Returns a mutable reference to the active [`ProjectTab`], focusing an existing CAM project
    /// tab or creating a blank tab first if none is active.
    pub(crate) fn ensure_active_tab_mut(&mut self) -> &mut ProjectTab {
        let id = self.ensure_active_tab();
        let idx = self.tab_manager.index_of(id).unwrap_or(0);
        match &mut self.tab_manager.tabs[idx].content {
            TabContent::CamProject(p) => p.as_mut(),
            _ => unreachable!("ensure_active_tab always activates a CamProject tab"),
        }
    }

    /// Focuses the open tab with `target_id`, invalidating GPU scene caches, clearing transient
    /// hover/drag highlights, and synchronizing active machine tools.
    pub fn switch_to_tab(&mut self, target_id: TabId) -> bool {
        let Some(idx) = self.tab_manager.index_of(target_id) else {
            return false;
        };
        let changed = self.tab_manager.switch_to_index(idx);
        if changed {
            self.invalidate_viewport_for_tab_change();
            if let Some(tab) = self.tab_manager.active_tab_mut() {
                tab.highlight.hovered = None;
                tab.selection.part_gizmo.active_drag = None;
                tab.selection.part_gizmo.hovered_handle = None;
                tab.workers.cached_frame_geo = None;
            }
            self.sync_active_machine_tools();
            self.egui_ctx.request_repaint();
        }
        changed
    }

    /// Cycles the active tab forward (`+1`) or backward (`-1`), wrapping around.
    pub fn cycle_active_tab(&mut self, delta: isize) -> bool {
        if let Some(next_id) = self.tab_manager.cycle_tab(delta) {
            self.invalidate_viewport_for_tab_change();
            if let Some(tab) = self.tab_manager.active_tab_mut() {
                tab.highlight.hovered = None;
                tab.selection.part_gizmo.active_drag = None;
                tab.selection.part_gizmo.hovered_handle = None;
                tab.workers.cached_frame_geo = None;
            }
            self.sync_active_machine_tools();
            self.egui_ctx.request_repaint();
            let _ = next_id;
            true
        } else {
            false
        }
    }

    /// Initiates closing a single tab (`id`). Clean tabs close immediately; dirty tabs focus that
    /// tab and open the unsaved-changes confirmation modal.
    pub fn request_close_tab(&mut self, id: TabId) {
        if self.tab_manager.index_of(id).is_none() {
            return;
        }
        let ctx = self.egui_ctx.clone();
        self.begin_close_queue(PendingCloseKind::CloseTab, vec![id], &ctx);
    }

    /// Initiates closing every open tab except `keep_id`.
    pub fn request_close_other_tabs(&mut self, keep_id: TabId) {
        let targets: Vec<TabId> = self
            .tab_manager
            .tabs
            .iter()
            .map(WorkspaceTab::id)
            .filter(|&id| id != keep_id)
            .collect();
        let ctx = self.egui_ctx.clone();
        self.begin_close_queue(PendingCloseKind::CloseOtherTabs { keep_id }, targets, &ctx);
    }

    /// Initiates closing all open tabs, returning to the embedded Welcome View once complete.
    pub fn request_close_all_tabs(&mut self) {
        let targets: Vec<TabId> = self.tab_manager.tabs.iter().map(WorkspaceTab::id).collect();
        let ctx = self.egui_ctx.clone();
        self.begin_close_queue(PendingCloseKind::CloseAllTabs, targets, &ctx);
    }

    /// Initiates closing the desktop application, walking dirty tabs before exiting.
    pub(crate) fn begin_quit_close_flow(&mut self, ctx: &egui::Context) {
        if !self.should_intercept_close() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        let targets: Vec<TabId> = self.tab_manager.tabs.iter().map(WorkspaceTab::id).collect();
        self.begin_close_queue(PendingCloseKind::QuitApp, targets, ctx);
    }

    fn begin_close_queue(
        &mut self,
        kind: PendingCloseKind,
        targets: Vec<TabId>,
        ctx: &egui::Context,
    ) {
        self.advance_close_queue(kind, targets, ctx);
    }

    fn advance_close_queue(
        &mut self,
        kind: PendingCloseKind,
        mut queue: Vec<TabId>,
        ctx: &egui::Context,
    ) {
        let mut closed_any = false;
        while !queue.is_empty() {
            let next_id = queue.remove(0);
            let Some(tab) = self.tab_manager.workspace_tab_by_id(next_id) else {
                continue;
            };
            let needs_prompt = tab.is_dirty()
                && !self.session.allow_close_without_prompt
                && self.self_test.is_none();
            if needs_prompt {
                self.switch_to_tab(next_id);
                self.tab_manager.pending_close = Some(PendingCloseAction {
                    kind,
                    current_tab_id: next_id,
                    remaining_tab_ids: queue,
                });
                self.modals.show_unsaved_close = true;
                ctx.request_repaint();
                return;
            }
            if self.tab_manager.remove_tab_by_id(next_id).is_some() {
                closed_any = true;
            }
        }

        // Queue completed cleanly!
        self.tab_manager.pending_close = None;
        self.modals.show_unsaved_close = false;
        if let PendingCloseKind::CloseOtherTabs { keep_id } = kind {
            let _ = self.tab_manager.switch_to_id(keep_id);
        }
        if closed_any {
            self.invalidate_viewport_for_tab_change();
            self.sync_active_machine_tools();
            ctx.request_repaint();
        }
        if kind == PendingCloseKind::QuitApp {
            self.session.allow_close_without_prompt = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    /// Resolves the active unsaved-changes prompt by saving the prompted tab via Save dialog
    /// (or existing file path) and advancing the close queue if saving succeeds.
    pub fn resolve_pending_close_save(&mut self, ctx: &egui::Context) -> bool {
        let Some(pending) = self.tab_manager.pending_close.clone() else {
            return false;
        };
        self.switch_to_tab(pending.current_tab_id);
        if !self.save_active_document_dialog() {
            return false;
        }
        self.finish_current_pending_close_tab(pending, ctx);
        true
    }

    /// Headless-friendly variant of [`Self::resolve_pending_close_save`] saving the prompted tab
    /// directly to `path` (or its existing file path when `path` is `None`).
    pub fn resolve_pending_close_save_to_path(
        &mut self,
        path: Option<&Path>,
        ctx: &egui::Context,
    ) -> bool {
        let Some(pending) = self.tab_manager.pending_close.clone() else {
            return false;
        };
        self.switch_to_tab(pending.current_tab_id);
        let kind = self
            .tab_manager
            .workspace_tab_by_id(pending.current_tab_id)
            .map(WorkspaceTab::kind);
        match kind {
            Some(TabKind::CamProject) => {
                let target_path = path.map(Path::to_path_buf).or_else(|| {
                    self.tab_manager
                        .tab_by_id(pending.current_tab_id)
                        .and_then(|t| t.session.project_file_path.clone())
                });
                let Some(save_path) = target_path else {
                    return false;
                };
                self.save_project_to_disk(&save_path);
            }
            Some(TabKind::MachineDefinition) => {
                if self.save_active_machine_tab(path).is_err() {
                    return false;
                }
            }
            Some(TabKind::PostProfile) => {
                if self.save_active_post_tab(path).is_err() {
                    return false;
                }
            }
            Some(TabKind::ToolLibrary) => {
                if self.save_active_tool_library_tab(path).is_err() {
                    return false;
                }
            }
            Some(TabKind::GCodeBackplot) | None => return false,
        }
        if self
            .tab_manager
            .workspace_tab_by_id(pending.current_tab_id)
            .is_some_and(WorkspaceTab::is_dirty)
        {
            return false;
        }
        self.finish_current_pending_close_tab(pending, ctx);
        true
    }

    /// Resolves the active unsaved-changes prompt by discarding edits in the prompted tab and
    /// advancing to any remaining tabs in the queue.
    pub fn resolve_pending_close_discard(&mut self, ctx: &egui::Context) {
        let Some(pending) = self.tab_manager.pending_close.clone() else {
            return;
        };
        self.finish_current_pending_close_tab(pending, ctx);
    }

    /// Resolves a multi-tab unsaved-changes prompt by discarding all remaining dirty tabs in the
    /// current close batch immediately.
    pub fn resolve_pending_close_discard_all(&mut self, ctx: &egui::Context) {
        let Some(pending) = self.tab_manager.pending_close.take() else {
            return;
        };
        self.modals.show_unsaved_close = false;
        let _ = self.tab_manager.remove_tab_by_id(pending.current_tab_id);
        for id in pending.remaining_tab_ids {
            let _ = self.tab_manager.remove_tab_by_id(id);
        }
        if let PendingCloseKind::CloseOtherTabs { keep_id } = pending.kind {
            let _ = self.tab_manager.switch_to_id(keep_id);
        }
        self.invalidate_viewport_for_tab_change();
        self.sync_active_machine_tools();
        if pending.kind == PendingCloseKind::QuitApp {
            self.session.allow_close_without_prompt = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        ctx.request_repaint();
    }

    /// Cancels the active unsaved-changes close flow without closing the prompted tab.
    pub fn resolve_pending_close_cancel(&mut self) {
        self.tab_manager.pending_close = None;
        self.modals.show_unsaved_close = false;
    }

    fn finish_current_pending_close_tab(
        &mut self,
        pending: PendingCloseAction,
        ctx: &egui::Context,
    ) {
        self.tab_manager.pending_close = None;
        self.modals.show_unsaved_close = false;
        let _ = self.tab_manager.remove_tab_by_id(pending.current_tab_id);
        self.invalidate_viewport_for_tab_change();
        self.sync_active_machine_tools();
        self.advance_close_queue(pending.kind, pending.remaining_tab_ids, ctx);
    }
}

fn collect_entity_custom_font(
    entity: &SketchEntity,
    proj_dir: Option<&Path>,
    fonts: &mut CustomFontMap,
) {
    if let SketchEntity::Text(txt) = entity
        && let SketchFontSource::CustomFile { path, sha256, .. } = &txt.font
        && !fonts.contains_key(path)
    {
        let disk_path = resolve_model_path(proj_dir, path);
        if let Ok(bytes) = std::fs::read(&disk_path) {
            let arc_buf = Arc::new(bytes);
            fonts.insert(path.clone(), Arc::clone(&arc_buf));
            if !sha256.is_empty() {
                fonts.insert(sha256.clone(), arc_buf);
            }
        }
    }
}

fn collect_cmd_custom_fonts(
    cmd: &ProjectCommand,
    proj_dir: Option<&Path>,
    fonts: &mut CustomFontMap,
) {
    match cmd {
        ProjectCommand::AddSketch { sketch, .. } => {
            for ent in &sketch.entities {
                collect_entity_custom_font(&ent.entity, proj_dir, fonts);
            }
        }
        ProjectCommand::AddSketchEntity {
            entity: SketchEntityInsert::Entry { entry },
            ..
        } => {
            collect_entity_custom_font(&entry.entity, proj_dir, fonts);
        }
        ProjectCommand::UpdateSketchEntity {
            entity: Some(ent), ..
        } => {
            collect_entity_custom_font(ent.as_ref(), proj_dir, fonts);
        }
        _ => {}
    }
}
