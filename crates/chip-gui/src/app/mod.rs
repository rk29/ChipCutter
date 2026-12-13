pub mod backplot;
pub mod commands;
pub mod headless_api;
pub mod loader;
pub mod mcp_bridge;
pub mod menus;
pub mod modals;
pub mod pane_behavior;
mod self_test;
pub mod shortcuts;
pub mod status_bar;
pub mod toolbar;
pub mod viewport_controller;

pub use backplot::{BackplotSessionState, WorkspaceMode, is_gcode_backplot_path};
pub use mcp_bridge::{
    GuiMcpActivityEntry, GuiMcpBackend, GuiMcpStatus, GuiMcpTelemetry, McpLaunchOverride,
    URI_GUI_STATE, format_mcp_client_config_json, gui_state_resource_definition,
    gui_tool_definitions, parse_mcp_launch_override,
};

use std::{
    collections::{BTreeMap, HashMap},
    hash::{Hash as _, Hasher as _},
    path::{Path, PathBuf},
    sync::Arc,
    time::Instant,
};

use chip_cad::{
    CadDocument, CadPicker, PickFilter, TopologyGraph, is_mesh_path, load_model_bytes_cad_doc,
};
use chip_cam::{
    BoundaryPreviewCache, ExtractedSelectionSummary, FixtureBody, FixturePlateGridOverlay,
    OperationStatus, ReachAnalysisResult, ResolvedFixtureSolid, ResolvedSetup, TriMesh3D,
    extract_selection_features_with_sketches, resolve_fixture_body_for_stock,
};
use chip_math::EvalContext;
use chip_project::{
    JobDispatcher, ModelEntry, ProjectDocument, ToolpathCache, UndoHistory, compute_sha256_hex,
    is_chipz_path, portable_model_path,
};
use chip_sim::SimDiagnostic;
use chip_tools::{ToolLibrary, load_user_global_tool_library};
use crossbeam_channel::{Receiver, Sender};

use crate::{
    app::{loader::LoadJobResult, modals::ModalStates, pane_behavior::PaneBehavior},
    camera::CadCamera,
    capture::CaptureSpec,
    layout::{
        WorkspacePane, create_workspace_tree_with_shares, extract_workspace_shares,
        focus_workspace_pane,
    },
    panels::{
        GeometryPickTarget, InspectorFocus, OperationTab, SetupTab, ViewportPickMode,
        about::APP_VERSION,
        gcode_preview::GCodePreviewPanelState,
        simulation::{SimTriggerArgs, SimulationPanelState},
        welcome_gallery::SampleProjectId,
    },
    prefs::{UserPreferences, load_or_default_prefs, save_prefs},
    theme::{AppTheme, ThemeTokens, apply_theme},
    viewport::{HighlightState, MeasureToolState, ViewportRenderer},
    widgets::ExpressionInput,
};

#[derive(Clone)]
pub(crate) struct LoadedModelState {
    pub raw_doc: Arc<CadDocument>,
    pub applied_transform: chip_cad::ModelTransform,
    pub applied_unit_override: Option<chip_cad::MeshUnitKind>,
    pub doc: Arc<CadDocument>,
    pub picker: Arc<CadPicker>,
    pub topo: Arc<TopologyGraph>,
    pub raw_step_bytes: Vec<u8>,
    pub source_path: Option<PathBuf>,
    pub revision: u64,
}

/// Cached per-Setup composed CAD document, spatial picker, topology graph, and provenance so idle
/// 60 FPS frames never recompose B-Rep documents or rebuild BVHs (`p42-m3`).
#[derive(Clone)]
pub(crate) struct CachedComposedSetup {
    pub sig: u64,
    pub doc: Arc<CadDocument>,
    pub picker: Arc<CadPicker>,
    pub topo: Arc<TopologyGraph>,
    pub revision: u64,
}

/// Cached Setup WCS + resolved 3D workholding fixtures + focused Operation 2.5D selection extraction
/// so idle 60 FPS frames perform zero redundant B-Rep loop chaining, stock/WCS, or fixture recomputations.
#[derive(Clone)]
pub(crate) struct CachedFrameGeo {
    pub sig: u64,
    pub resolved_setup: Option<Result<ResolvedSetup, String>>,
    pub resolved_fixtures: Vec<ResolvedFixtureSolid>,
    pub fixture_mesh_arcs: Vec<Arc<TriMesh3D>>,
    pub fixture_plate_overlays: Vec<Option<Arc<FixturePlateGridOverlay>>>,
    pub sketch_arcs: Vec<Arc<chip_sketch::SketchLayer>>,
    pub focused_extracted: Option<Result<ExtractedSelectionSummary, String>>,
}

/// Optional startup demo mode for CLI flags (`--sample`, `--demo-*`, `--welcome`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StartupDemoMode {
    #[default]
    None,
    CamTorture,
    Pure2dPanel,
    EngravedNameplate,
    VCarveSign,
    Sample(SampleProjectId),
    WelcomeScreen,
}

/// Self-test automation configuration for headless CI & tutorial screenshot capture.
pub struct SelfTestConfig {
    pub screenshot_path: PathBuf,
    pub capture: CaptureSpec,
    pub(crate) frames_rendered: u32,
    pub(crate) idle_wait_frames: u32,
    pub(crate) generate_triggered: bool,
    pub(crate) capture_applied: bool,
    pub(crate) requested: bool,
}

impl SelfTestConfig {
    pub fn with_capture(screenshot_path: PathBuf, capture: CaptureSpec) -> Self {
        Self {
            screenshot_path,
            capture,
            frames_rendered: 0,
            idle_wait_frames: 0,
            generate_triggered: false,
            capture_applied: false,
            requested: false,
        }
    }
}

/// Persistent file/session state, window title cache, external STEP watcher, and user prefs.
pub(crate) struct WorkspaceSession {
    pub project_file_path: Option<PathBuf>,
    pub bundle_extract_dir: Option<PathBuf>,
    pub clean_undo_len: Option<usize>,
    pub allow_close_without_prompt: bool,
    pub suppress_prefs_save: bool,
    pub last_window_title: String,
    pub last_disk_check: Instant,
    pub external_step_modified: bool,
    pub last_reload_banner: Option<(String, bool)>,
    pub last_reload_report: Option<chip_project::CadReloadReport>,
    pub prefs: UserPreferences,
    pub last_saved_prefs: UserPreferences,
}

/// Active browser/inspector focus, tabs, viewport pick mode, sketch authoring, and measure tool state.
pub(crate) struct SelectionAndPickState {
    pub active_setup_idx: usize,
    pub inspector_focus: InspectorFocus,
    pub setup_tab: SetupTab,
    pub op_tab: OperationTab,
    pub pick_mode: ViewportPickMode,
    pub geometry_pick_target: GeometryPickTarget,
    pub editing_shared_avoid_id: Option<String>,
    pub selected_fixture_idx: Option<usize>,
    pub selected_sketch_entity_idx: Option<usize>,
    pub sketch_snap_grid_mm: Option<f64>,
    pub sketch_author_start_xy: Option<chip_math::DVec2>,
    pub pick_filter: PickFilter,
    pub measure_state: MeasureToolState,
    /// Selected part/body inside the active Setup Inspector's **Setup Parts & Placement** section.
    pub selected_setup_part: Option<chip_cad::PartKey>,
    /// Interactive 3D Translate / Rotate gizmo state for the selected part in Setup context.
    pub part_gizmo: crate::viewport::gizmos::PartTransformGizmoState,
}

impl Default for SelectionAndPickState {
    fn default() -> Self {
        Self {
            active_setup_idx: 0,
            inspector_focus: InspectorFocus::Setup { setup_idx: 0 },
            setup_tab: SetupTab::Wcs,
            op_tab: OperationTab::Passes,
            pick_mode: ViewportPickMode::InspectEntity,
            geometry_pick_target: GeometryPickTarget::CuttingArea,
            editing_shared_avoid_id: None,
            selected_fixture_idx: None,
            selected_sketch_entity_idx: None,
            sketch_snap_grid_mm: None,
            sketch_author_start_xy: None,
            pick_filter: PickFilter::Any,
            measure_state: MeasureToolState::default(),
            selected_setup_part: None,
            part_gizmo: crate::viewport::gizmos::PartTransformGizmoState::default(),
        }
    }
}

/// Viewport visual overlay toggles, inspector lock flags, and per-operation visibility overrides.
pub(crate) struct ViewportOverlayPrefs {
    pub lock_chipload: bool,
    pub lock_model_uniform_scale: bool,
    pub show_27pt_dots: bool,
    pub show_z_planes: bool,
    pub show_all_setup_toolpaths: bool,
    pub hidden_operation_ids: std::collections::HashSet<String>,
    pub auto_sim_after_gen: bool,
}

impl ViewportOverlayPrefs {
    fn new(auto_sim_after_gen: bool) -> Self {
        Self {
            lock_chipload: true,
            lock_model_uniform_scale: true,
            show_27pt_dots: true,
            show_z_planes: true,
            show_all_setup_toolpaths: true,
            hidden_operation_ids: std::collections::HashSet::new(),
            auto_sim_after_gen,
        }
    }
}

/// Background worker channels, DAG job dispatcher, and per-frame geometry / reach analysis caches.
pub(crate) struct BackgroundWorkers {
    pub dispatcher: JobDispatcher,
    pub loading_in_flight: bool,
    pub load_generation: u64,
    pub last_load_error: Option<String>,
    pub job_tx: Sender<LoadJobResult>,
    pub job_rx: Receiver<LoadJobResult>,
    pub cached_frame_geo: Option<Arc<CachedFrameGeo>>,
    pub boundary_preview_cache: BoundaryPreviewCache,
    pub reach_cache_key: Option<u64>,
    pub reach_in_flight_key: Option<u64>,
    pub reach_job_tx: Sender<(u64, Arc<ReachAnalysisResult>)>,
    pub reach_job_rx: Receiver<(u64, Arc<ReachAnalysisResult>)>,
    pub reach_result: Option<Arc<ReachAnalysisResult>>,
}

/// Loaded per-model CAD documents (`part_cads`), cached per-Setup composed CAD documents,
/// active Setup model view (`model`), imported fixture CAD documents, and revision counters.
pub(crate) struct CadAssetsState {
    pub model: Option<LoadedModelState>,
    pub part_cads: BTreeMap<String, LoadedModelState>,
    pub composed_setup_cache: HashMap<String, CachedComposedSetup>,
    pub fixture_models: HashMap<String, Arc<CadDocument>>,
    pub fixture_models_revision: u64,
    pub empty_cad: Arc<CadDocument>,
    pub next_revision: u64,
}

impl Default for CadAssetsState {
    fn default() -> Self {
        Self {
            model: None,
            part_cads: BTreeMap::new(),
            composed_setup_cache: HashMap::new(),
            fixture_models: HashMap::new(),
            fixture_models_revision: 0,
            empty_cad: Arc::new(CadDocument::empty()),
            next_revision: 1,
        }
    }
}

impl CadAssetsState {
    /// Returns the primary `ModelRole::Part` model state (or first loaded part when unnamed).
    pub(crate) fn primary_part_model(
        &self,
        project: &ProjectDocument,
    ) -> Option<&LoadedModelState> {
        if let Some(primary) = project.primary_part_model()
            && let Some(loaded) = self.part_cads.get(&primary.id)
        {
            return Some(loaded);
        }
        self.part_cads.values().next().or(self.model.as_ref())
    }

    /// Returns a cloned `BTreeMap<String, CadDocument>` of all loaded part CAD documents for
    /// multi-part composition, generation, validation, and simulation APIs.
    pub(crate) fn part_cad_docs(&self, project: &ProjectDocument) -> BTreeMap<String, CadDocument> {
        if !self.part_cads.is_empty() {
            return self
                .part_cads
                .iter()
                .map(|(k, v)| (k.clone(), (*v.doc).clone()))
                .collect();
        }
        let mut map = BTreeMap::new();
        if let Some(m) = &self.model {
            let key = project
                .primary_part_model()
                .map_or_else(|| "model_1".to_string(), |e| e.id.clone());
            map.insert(key, (*m.doc).clone());
        }
        map
    }

    /// Inserts or replaces a loaded part model keyed by `model_id` and invalidates composed caches.
    pub(crate) fn insert_part(&mut self, model_id: impl Into<String>, state: LoadedModelState) {
        self.part_cads.insert(model_id.into(), state);
        self.composed_setup_cache.clear();
    }

    /// Removes a loaded part model by `model_id` and invalidates composed caches.
    pub(crate) fn remove_part(&mut self, model_id: &str) {
        self.part_cads.remove(model_id);
        self.composed_setup_cache.clear();
    }

    /// Clears all loaded part models and composed Setup caches.
    pub(crate) fn clear_parts(&mut self) {
        self.model = None;
        self.part_cads.clear();
        self.composed_setup_cache.clear();
    }

    /// Invalidates all cached composed Setup CAD documents.
    pub(crate) fn invalidate_composed_cache(&mut self) {
        self.composed_setup_cache.clear();
    }

    /// Synchronizes `self.model` with the active Setup's composed (or single-model fast-path)
    /// [`CadDocument`], returning `true` if `self.model`'s revision changed.
    ///
    /// Runs an O(1) signature check on idle 60 FPS frames with zero B-Rep recomposition or clones.
    pub(crate) fn sync_active_setup_composed_model(
        &mut self,
        project: &ProjectDocument,
        active_setup_idx: usize,
    ) -> bool {
        if self.part_cads.is_empty() {
            return false;
        }
        let part_models: Vec<&ModelEntry> =
            project.models.iter().filter(|m| m.role.is_part()).collect();
        let setup_opt = project.setups.get(active_setup_idx);

        // Zero-overhead fast path: single part model and no explicit `part_placements`.
        let use_single_fast_path =
            part_models.len() <= 1 && setup_opt.is_none_or(|s| s.part_placements.is_empty());
        if use_single_fast_path {
            let primary_opt = part_models
                .first()
                .and_then(|m| self.part_cads.get(&m.id))
                .or_else(|| self.part_cads.values().next());
            if let Some(primary) = primary_opt {
                let already_synced = self.model.as_ref().is_some_and(|m| {
                    m.revision == primary.revision && Arc::ptr_eq(&m.doc, &primary.doc)
                });
                if !already_synced {
                    self.model = Some(primary.clone());
                    return true;
                }
            }
            return false;
        }

        let Some(setup) = setup_opt else {
            return false;
        };

        // Compute deterministic signature for this Setup's composition inputs.
        let mut h = std::collections::hash_map::DefaultHasher::new();
        setup.id.hash(&mut h);
        chip_project::hash_serde(&setup.part_placements, &mut h);
        for m in &part_models {
            m.id.hash(&mut h);
            if let Some(loaded) = self.part_cads.get(&m.id) {
                loaded.revision.hash(&mut h);
            }
        }
        let sig = h.finish();

        if let Some(cached) = self.composed_setup_cache.get(&setup.id)
            && cached.sig == sig
        {
            let already_active = self
                .model
                .as_ref()
                .is_some_and(|m| m.revision == cached.revision && Arc::ptr_eq(&m.doc, &cached.doc));
            if !already_active {
                let primary_meta = self.primary_part_model(project);
                self.model = Some(LoadedModelState {
                    raw_doc: Arc::clone(&cached.doc),
                    applied_transform: primary_meta
                        .map_or(chip_cad::ModelTransform::IDENTITY, |m| m.applied_transform),
                    applied_unit_override: primary_meta.and_then(|m| m.applied_unit_override),
                    doc: Arc::clone(&cached.doc),
                    picker: Arc::clone(&cached.picker),
                    topo: Arc::clone(&cached.topo),
                    raw_step_bytes: primary_meta
                        .map(|m| m.raw_step_bytes.clone())
                        .unwrap_or_default(),
                    source_path: primary_meta.and_then(|m| m.source_path.clone()),
                    revision: cached.revision,
                });
                return true;
            }
            return false;
        }

        // Compose Setup CAD document from `part_cads` and cache it.
        let docs_map = self.part_cad_docs(project);
        let Ok(composed) =
            chip_project::compose_setup_cad_document(project, active_setup_idx, &docs_map)
        else {
            return false;
        };
        let doc_arc = Arc::new(composed.doc);
        let picker_arc = Arc::new(CadPicker::build(&doc_arc));
        let topo_arc = Arc::new(TopologyGraph::build(&doc_arc));
        let rev = self.next_revision;
        self.next_revision = self.next_revision.saturating_add(1);

        let entry = CachedComposedSetup {
            sig,
            doc: Arc::clone(&doc_arc),
            picker: Arc::clone(&picker_arc),
            topo: Arc::clone(&topo_arc),
            revision: rev,
        };
        self.composed_setup_cache.insert(setup.id.clone(), entry);

        let primary_meta = self.primary_part_model(project);
        self.model = Some(LoadedModelState {
            raw_doc: Arc::clone(&doc_arc),
            applied_transform: primary_meta
                .map_or(chip_cad::ModelTransform::IDENTITY, |m| m.applied_transform),
            applied_unit_override: primary_meta.and_then(|m| m.applied_unit_override),
            doc: doc_arc,
            picker: picker_arc,
            topo: topo_arc,
            raw_step_bytes: primary_meta
                .map(|m| m.raw_step_bytes.clone())
                .unwrap_or_default(),
            source_path: primary_meta.and_then(|m| m.source_path.clone()),
            revision: rev,
        });
        true
    }
}

/// Parametric expression scratchpad inputs displayed in the CAD Entity Inspector.
pub(crate) struct WorkbenchEvalInputs {
    pub wb_tool_dia: ExpressionInput,
    pub wb_stepover: ExpressionInput,
    pub wb_clearance_z: ExpressionInput,
}

impl Default for WorkbenchEvalInputs {
    fn default() -> Self {
        Self {
            wb_tool_dia: ExpressionInput::new(6.35, Some("1/4 in")),
            wb_stepover: ExpressionInput::new(2.54, Some("tool_d * 0.4")),
            wb_clearance_z: ExpressionInput::new(26.0, Some("model_top_z + 10 mm")),
        }
    }
}

/// Main ChipCutter desktop application state (`eframe` + `wgpu` + `egui_tiles`).
pub struct ChipCutterApp {
    pub(crate) tree: egui_tiles::Tree<WorkspacePane>,
    pub(crate) theme: AppTheme,
    pub(crate) camera: CadCamera,
    pub(crate) viewport_renderer: Option<ViewportRenderer>,
    pub(crate) wgpu_render_state: Option<egui_wgpu::RenderState>,
    pub(crate) highlight: HighlightState,

    pub(crate) project: ProjectDocument,
    pub(crate) history: UndoHistory,
    pub(crate) toolpath_cache: ToolpathCache,
    pub(crate) machines: Vec<chip_machines::MachineDefinition>,
    pub(crate) user_global_tools: ToolLibrary,
    pub(crate) global_tool_catalog: chip_machines::GlobalToolCatalog,
    pub(crate) global_tools: ToolLibrary,

    pub(crate) modals: ModalStates,
    pub(crate) sim_panel: SimulationPanelState,
    pub(crate) gcode_panel: GCodePreviewPanelState,

    pub(crate) session: WorkspaceSession,
    pub(crate) selection: SelectionAndPickState,
    pub(crate) overlay_prefs: ViewportOverlayPrefs,
    pub(crate) workers: BackgroundWorkers,
    pub(crate) assets: CadAssetsState,
    pub(crate) workbench: WorkbenchEvalInputs,

    pub(crate) logs: Vec<String>,
    pub(crate) workspace_mode: WorkspaceMode,
    pub(crate) backplot: BackplotSessionState,
    pub(crate) self_test: Option<SelfTestConfig>,
    pub(crate) mcp: mcp_bridge::GuiMcpRuntime,
}

impl Drop for ChipCutterApp {
    fn drop(&mut self) {
        self.stop_embedded_mcp_server();
        if let Some(dir) = self.session.bundle_extract_dir.take() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

impl ChipCutterApp {
    pub fn new_with_options(
        cc: &eframe::CreationContext<'_>,
        initial_path: Option<PathBuf>,
        demo_mode: StartupDemoMode,
        theme_override: Option<AppTheme>,
        self_test: Option<SelfTestConfig>,
        mcp_override: Option<McpLaunchOverride>,
    ) -> Self {
        let mut prefs = if self_test.is_some() {
            UserPreferences::default()
        } else {
            load_or_default_prefs()
        };
        let active_theme = theme_override.unwrap_or(prefs.theme);
        prefs.theme = active_theme;
        apply_theme(&cc.egui_ctx, active_theme);

        let wgpu_render_state = cc.wgpu_render_state.clone();
        let viewport_renderer = wgpu_render_state
            .as_ref()
            .map(|rs| ViewportRenderer::new(&rs.device));
        #[cfg(feature = "gpu-compute")]
        let shared_gpu_ctx = wgpu_render_state.as_ref().map(|rs| {
            let info = rs.adapter.get_info();
            Arc::new(chip_sim::GpuSimContext::from_shared(
                Arc::new(rs.device.clone()),
                Arc::new(rs.queue.clone()),
                chip_sim::ActiveSimBackendInfo {
                    is_gpu: true,
                    adapter_name: info.name,
                    backend_api: format!("{:?}", info.backend),
                },
            ))
        });

        let (job_tx, job_rx) = crossbeam_channel::unbounded();
        let (reach_job_tx, reach_job_rx) = crossbeam_channel::unbounded();
        let machines = chip_machines::load_available_machines(None);
        let default_mid = prefs.default_machine_id.clone();
        let initial_machine = machines
            .iter()
            .find(|m| m.id.eq_ignore_ascii_case(&default_mid))
            .or_else(|| machines.first());
        let user_global_tools = if self_test.is_some() || cfg!(test) {
            ToolLibrary {
                schema_version: ToolLibrary::CURRENT_SCHEMA_VERSION,
                name: "User Global Tools".to_string(),
                tools: Vec::new(),
            }
        } else {
            load_user_global_tool_library().unwrap_or_else(|| ToolLibrary {
                schema_version: ToolLibrary::CURRENT_SCHEMA_VERSION,
                name: "User Global Tools".to_string(),
                tools: Vec::new(),
            })
        };
        let active_mid_str = initial_machine.map(|m| m.id.as_str());
        let global_tool_catalog = chip_machines::build_global_tool_catalog(
            Some(&user_global_tools),
            &machines,
            active_mid_str,
        );
        let global_tools = global_tool_catalog.library.clone();
        let repaint_ctx = cc.egui_ctx.clone();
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

        let mut initial_project = ProjectDocument::new("Untitled Job");
        initial_project.display_units = prefs.default_units;
        if let Some(m) = initial_machine
            && m.id != chip_machines::DEFAULT_MACHINE_ID
        {
            initial_project.apply_machine_defaults(m, true);
        }

        let mut app = Self {
            tree: create_workspace_tree_with_shares(prefs.layout_shares),
            theme: active_theme,
            camera,
            viewport_renderer,
            wgpu_render_state,
            highlight: HighlightState {
                theme: active_theme,
                show_toolpaths: true,
                show_rapids: true,
                show_stock: true,
                ghost_part: false,
                ..HighlightState::default()
            },
            project: initial_project,
            history: UndoHistory::new(100),
            toolpath_cache: ToolpathCache::new(128),
            machines,
            user_global_tools,
            global_tool_catalog,
            global_tools,
            modals: ModalStates::new(),
            #[cfg(feature = "gpu-compute")]
            sim_panel: SimulationPanelState::with_prefs_and_gpu(
                prefs.sim_engine,
                prefs.sim_backend,
                shared_gpu_ctx.clone(),
            ),
            #[cfg(not(feature = "gpu-compute"))]
            sim_panel: SimulationPanelState::with_prefs(prefs.sim_engine, prefs.sim_backend),
            gcode_panel: GCodePreviewPanelState::default(),
            session: WorkspaceSession {
                project_file_path: None,
                bundle_extract_dir: None,
                clean_undo_len: Some(0),
                allow_close_without_prompt: false,
                suppress_prefs_save: false,
                last_window_title: String::new(),
                last_disk_check: Instant::now(),
                external_step_modified: false,
                last_reload_banner: None,
                last_reload_report: None,
                last_saved_prefs: prefs.clone(),
                prefs,
            },
            selection: SelectionAndPickState::default(),
            overlay_prefs: ViewportOverlayPrefs::new(true),
            workers: BackgroundWorkers {
                dispatcher,
                loading_in_flight: false,
                load_generation: 0,
                last_load_error: None,
                job_tx,
                job_rx,
                cached_frame_geo: None,
                boundary_preview_cache: BoundaryPreviewCache::default(),
                reach_cache_key: None,
                reach_in_flight_key: None,
                reach_job_tx,
                reach_job_rx,
                reach_result: None,
            },
            assets: CadAssetsState::default(),
            workbench: WorkbenchEvalInputs::default(),
            logs: vec![format!("ChipCutter v{APP_VERSION} initialized.")],
            workspace_mode: WorkspaceMode::CamProject,
            backplot: BackplotSessionState::new(
                #[cfg(feature = "gpu-compute")]
                shared_gpu_ctx,
            ),
            self_test,
            mcp: mcp_bridge::GuiMcpRuntime::default(),
        };
        app.highlight.show_toolpaths = app.session.prefs.show_toolpaths;
        app.highlight.show_rapids = app.session.prefs.show_rapids;
        app.highlight.show_stock = app.session.prefs.show_stock;
        app.highlight.show_fixtures = app.session.prefs.show_fixtures;
        app.highlight.ghost_part = app.session.prefs.ghost_part;
        app.sim_panel.resolution = app.session.prefs.sim_resolution;
        app.sim_panel.mesh_skinning = app.session.prefs.sim_mesh_skinning;
        if let Some(st) = &app.self_test {
            if let Some(eng) = st.capture.sim_engine {
                app.sim_panel.engine = eng;
            }
            if let Some(backend) = st.capture.sim_backend {
                app.sim_panel.backend_choice = backend;
            }
            if let Some(res) = st.capture.sim_resolution {
                app.sim_panel.resolution = res;
            }
            app.sim_panel.show_error_heatmap = st.capture.sim_heatmap;
        }

        if let Some(path) = initial_path {
            app.open_any_path(&path, cc.egui_ctx.clone());
        } else {
            match demo_mode {
                StartupDemoMode::Pure2dPanel => app.load_pure2d_router_panel_demo(&cc.egui_ctx),
                StartupDemoMode::EngravedNameplate => {
                    app.load_engraved_nameplate_demo(&cc.egui_ctx)
                }
                StartupDemoMode::VCarveSign => app.load_vcarve_sign_demo(&cc.egui_ctx),
                StartupDemoMode::CamTorture => {
                    app.spawn_cam_torture_sample_load(true, cc.egui_ctx.clone())
                }
                StartupDemoMode::Sample(sample_id) => {
                    app.load_sample_project(sample_id, &cc.egui_ctx)
                }
                StartupDemoMode::WelcomeScreen => {
                    app.modals.welcome.open = true;
                }
                StartupDemoMode::None => {
                    if app.self_test.is_some() {
                        app.spawn_cam_torture_sample_load(true, cc.egui_ctx.clone());
                    } else if app.session.prefs.show_welcome_on_startup {
                        app.modals.welcome.open = true;
                    }
                }
            }
        }

        // Embedded MCP always starts Stopped on launch; only explicit `--mcp-*` CLI launch
        // flags start an ephemeral listener for automated sessions.
        if let Some(override_cfg) = mcp_override {
            let http_cfg = override_cfg.to_http_config();
            app.mcp.launch_override = Some(override_cfg);
            let _ = app.start_embedded_mcp_server(&cc.egui_ctx, http_cfg);
        }

        app
    }

    pub(crate) fn open_any_path(&mut self, path: &Path, egui_ctx: egui::Context) {
        if is_gcode_backplot_path(path) {
            if let Err(err) = self.open_gcode_backplot_file(path, &egui_ctx) {
                self.logs.push(format!("Backplot open error: {err}"));
            }
            return;
        }
        if is_chipz_path(path) {
            self.load_chipz_from_disk(path, egui_ctx);
        } else if path
            .to_string_lossy()
            .to_ascii_lowercase()
            .ends_with(".toml")
        {
            self.load_project_from_disk(path, egui_ctx);
        } else {
            let ext_low = path
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            if ext_low == "dxf" || ext_low == "svg" {
                self.record_recent_file(path);
                self.modals
                    .vector_import
                    .load_from_disk_path(path.to_path_buf());
                self.modals.vector_import.open = true;
            } else if is_mesh_path(path) {
                if self.self_test.is_some() {
                    self.spawn_step_file_load(path.to_path_buf(), egui_ctx);
                } else {
                    self.record_recent_file(path);
                    self.modals
                        .mesh_import
                        .load_from_disk_path(path.to_path_buf());
                    self.modals.mesh_import.open = true;
                }
            } else {
                self.spawn_step_file_load(path.to_path_buf(), egui_ctx);
            }
        }
    }

    /// Creates a headless [`ChipCutterApp`] instance without an OS window or presentation surface,
    /// suitable for automated UI/viewport verification.
    pub fn new_headless(egui_ctx: &egui::Context) -> Self {
        let prefs = UserPreferences::default();
        let active_theme = prefs.theme;
        let (job_tx, job_rx) = crossbeam_channel::unbounded();
        let (reach_job_tx, reach_job_rx) = crossbeam_channel::unbounded();
        let machines = chip_machines::load_available_machines(None);
        let user_global_tools = ToolLibrary {
            schema_version: ToolLibrary::CURRENT_SCHEMA_VERSION,
            name: "User Global Tools".to_string(),
            tools: Vec::new(),
        };
        let global_tool_catalog = chip_machines::build_global_tool_catalog(
            Some(&user_global_tools),
            &machines,
            machines.first().map(|m| m.id.as_str()),
        );
        let global_tools = global_tool_catalog.library.clone();
        let repaint_ctx = egui_ctx.clone();
        let dispatcher = JobDispatcher::new(Some(Arc::new(move || {
            repaint_ctx.request_repaint();
        })));
        let initial_project = ProjectDocument::new("Untitled Job");
        Self {
            tree: create_workspace_tree_with_shares(prefs.layout_shares),
            theme: active_theme,
            camera: CadCamera::default(),
            viewport_renderer: None,
            wgpu_render_state: None,
            highlight: HighlightState {
                theme: active_theme,
                show_toolpaths: true,
                show_rapids: true,
                show_stock: true,
                ghost_part: false,
                ..HighlightState::default()
            },
            project: initial_project,
            history: UndoHistory::new(100),
            toolpath_cache: ToolpathCache::new(128),
            machines,
            user_global_tools,
            global_tool_catalog,
            global_tools,
            modals: ModalStates::new(),
            sim_panel: SimulationPanelState::with_prefs(prefs.sim_engine, prefs.sim_backend),
            gcode_panel: GCodePreviewPanelState::default(),
            session: WorkspaceSession {
                project_file_path: None,
                bundle_extract_dir: None,
                clean_undo_len: Some(0),
                allow_close_without_prompt: false,
                suppress_prefs_save: true,
                last_window_title: String::new(),
                last_disk_check: Instant::now(),
                external_step_modified: false,
                last_reload_banner: None,
                last_reload_report: None,
                last_saved_prefs: prefs.clone(),
                prefs,
            },
            selection: SelectionAndPickState::default(),
            overlay_prefs: ViewportOverlayPrefs::new(false),
            workers: BackgroundWorkers {
                dispatcher,
                loading_in_flight: false,
                load_generation: 0,
                last_load_error: None,
                job_tx,
                job_rx,
                cached_frame_geo: None,
                boundary_preview_cache: BoundaryPreviewCache::default(),
                reach_cache_key: None,
                reach_in_flight_key: None,
                reach_job_tx,
                reach_job_rx,
                reach_result: None,
            },
            assets: CadAssetsState::default(),
            workbench: WorkbenchEvalInputs::default(),
            logs: Vec::new(),
            workspace_mode: WorkspaceMode::CamProject,
            backplot: BackplotSessionState::new(
                #[cfg(feature = "gpu-compute")]
                None,
            ),
            self_test: None,
            mcp: mcp_bridge::GuiMcpRuntime::default(),
        }
    }

    /// Loads a project, CAD document, and toolpath cache into a headless [`ChipCutterApp`].
    pub fn install_headless_scene(
        &mut self,
        project: ProjectDocument,
        cad_doc: Arc<CadDocument>,
        cad_revision: u64,
        cache: ToolpathCache,
        active_setup_idx: usize,
    ) {
        self.assets.next_revision = cad_revision.saturating_add(1);
        let picker = Arc::new(CadPicker::build(&cad_doc));
        let topo = Arc::new(TopologyGraph::build(&cad_doc));
        let state = LoadedModelState {
            raw_doc: Arc::clone(&cad_doc),
            applied_transform: chip_cad::ModelTransform::IDENTITY,
            applied_unit_override: None,
            doc: cad_doc,
            picker,
            topo,
            raw_step_bytes: Vec::new(),
            source_path: None,
            revision: cad_revision,
        };
        let primary_id = project
            .primary_part_model()
            .map_or_else(|| "model_1".to_string(), |m| m.id.clone());
        self.assets.clear_parts();
        self.assets.insert_part(primary_id, state.clone());
        self.assets.model = Some(state);
        self.project = project;
        self.toolpath_cache = cache;
        self.selection.active_setup_idx =
            active_setup_idx.min(self.project.setups.len().saturating_sub(1));
        self.selection.inspector_focus = InspectorFocus::Setup {
            setup_idx: self.selection.active_setup_idx,
        };
        if self
            .project
            .fixture_models()
            .any(|m| chip_project::is_builtin_asset_uri(&m.path))
        {
            self.reload_fixture_models_from_disk();
        }
        self.workers.cached_frame_geo = None;
        self.reset_and_fit_isometric_workspace_camera();
    }

    /// Installs a multi-part project and its per-model [`CadDocument`] map (`model_id -> doc`)
    /// directly into the headless GUI app, synchronizing composed Setup CAD, simulation, and
    /// background generation worker state.
    pub fn install_headless_multimodel_scene(
        &mut self,
        project: ProjectDocument,
        part_cads: std::collections::BTreeMap<String, CadDocument>,
        cad_revision: u64,
        cache: ToolpathCache,
        active_setup_idx: usize,
    ) {
        self.assets.next_revision = cad_revision;
        self.assets.clear_parts();
        let mut first_state: Option<LoadedModelState> = None;
        for (model_id, doc) in &part_cads {
            let doc_arc = Arc::new(doc.clone());
            let picker = Arc::new(CadPicker::build(&doc_arc));
            let topo = Arc::new(TopologyGraph::build(&doc_arc));
            let state = LoadedModelState {
                raw_doc: Arc::clone(&doc_arc),
                applied_transform: chip_cad::ModelTransform::IDENTITY,
                applied_unit_override: None,
                doc: doc_arc,
                picker,
                topo,
                raw_step_bytes: Vec::new(),
                source_path: None,
                revision: cad_revision,
            };
            if first_state.is_none() {
                first_state = Some(state.clone());
            }
            self.assets.insert_part(model_id.clone(), state);
        }
        self.assets.model = first_state;
        self.project = project;
        self.toolpath_cache = cache;
        self.selection.active_setup_idx =
            active_setup_idx.min(self.project.setups.len().saturating_sub(1));
        self.selection.inspector_focus = InspectorFocus::Setup {
            setup_idx: self.selection.active_setup_idx,
        };
        self.assets
            .sync_active_setup_composed_model(&self.project, self.selection.active_setup_idx);
        let docs_map = self.assets.part_cad_docs(&self.project);
        self.sim_panel
            .set_part_cads((!docs_map.is_empty()).then_some(docs_map.clone()));
        self.workers
            .dispatcher
            .set_part_cads((!docs_map.is_empty()).then_some(docs_map));
        self.workers.cached_frame_geo = None;
        self.reset_and_fit_isometric_workspace_camera();
    }

    /// Installs a completed simulation result and optional GPU compute context for headless
    /// viewport rendering.
    #[cfg(feature = "gpu-compute")]
    pub fn install_headless_simulation(
        &mut self,
        setup_idx: usize,
        sim_result: Arc<chip_sim::SetupSimulationResult>,
        gpu_ctx: Option<Arc<chip_sim::GpuSimContext>>,
    ) {
        self.sim_panel.set_gpu_context(gpu_ctx);
        self.sim_panel
            .install_headless_result(setup_idx, sim_result);
        // Resolve the initial stock mesh/GPU handle synchronously once so steady-state navigation
        // frames exercise the exact cached GPU/CPU viewport path without background worker delay.
        let _ = self
            .sim_panel
            .resolve_viewport_visuals_sync(&self.project, setup_idx);
    }

    /// Read-only access to the 3D viewport camera for programmatic navigation tests.
    pub fn camera(&self) -> &CadCamera {
        &self.camera
    }

    /// Mutable access to the 3D viewport camera for programmatic navigation tests.
    pub fn camera_mut(&mut self) -> &mut CadCamera {
        &mut self.camera
    }

    /// Read-only access to the current synchronized [`HighlightState`].
    pub fn highlight(&self) -> &HighlightState {
        &self.highlight
    }

    /// Returns the active primary CAD document and its revision counter.
    pub fn effective_cad_doc_and_rev(&self) -> Option<(&CadDocument, u64)> {
        self.assets
            .model
            .as_ref()
            .map(|m| (m.doc.as_ref(), m.revision))
    }

    /// Returns the project's active display unit.
    pub fn display_unit(&self) -> chip_math::DisplayUnit {
        self.project.display_units
    }

    /// Read-only access to the active [`ProjectDocument`] for headless verification.
    pub fn project(&self) -> &ProjectDocument {
        &self.project
    }

    /// Mutable access to the active [`ProjectDocument`] for headless verification.
    pub fn project_mut(&mut self) -> &mut ProjectDocument {
        &mut self.project
    }

    /// Returns whether the project has unsaved edits relative to its last save/open point.
    pub fn has_unsaved_changes(&self) -> bool {
        self.is_project_dirty()
    }

    /// Returns whether closing the window should currently prompt for unsaved changes.
    pub fn should_prompt_on_close(&self) -> bool {
        self.should_intercept_close()
    }

    /// Returns whether the unsaved-changes close confirmation modal is currently open.
    pub fn is_unsaved_close_modal_open(&self) -> bool {
        self.modals.show_unsaved_close
    }

    /// Records a project rename edit into Undo history for headless session testing.
    pub fn record_project_rename_edit(&mut self, description: &str, new_name: String) {
        self.history
            .record_before_edit(description, None, &self.project);
        self.project.project_name = new_name;
    }

    /// Requests closing the desktop application, activating the unsaved-changes prompt if dirty.
    pub fn trigger_app_close(&mut self, ctx: &egui::Context) {
        self.request_app_close(ctx);
    }

    /// Confirms discarding unsaved changes so subsequent close checks proceed without prompting.
    pub fn confirm_discard_on_close(&mut self) {
        self.session.allow_close_without_prompt = true;
    }

    /// Saves the active project to `path` on disk and clears the unsaved-changes guard on success.
    pub fn save_project_file(&mut self, path: &Path) {
        self.save_project_to_disk(path);
    }

    /// Loads a `.chip.toml` project file from disk and kicks off loading any referenced CAD model.
    pub fn open_project_file(&mut self, path: &Path, egui_ctx: egui::Context) {
        self.load_project_from_disk(path, egui_ctx);
    }

    /// Loads a replacement STEP model via associative reload/rebind, updating the stored model path.
    pub fn replace_step_model_with_rebind(&mut self, path: PathBuf, egui_ctx: egui::Context) {
        self.spawn_step_file_load_with_purpose(
            path,
            loader::LoadPurpose::ReloadRebind {
                update_path: true,
                model_id: None,
            },
            egui_ctx,
        );
    }

    /// Polls background model-load jobs until idle or `timeout` elapses; returns `true` if settled.
    pub fn wait_for_model_load_settled(
        &mut self,
        ctx: &egui::Context,
        timeout: std::time::Duration,
    ) -> bool {
        let deadline = Instant::now() + timeout;
        while self.workers.loading_in_flight && Instant::now() < deadline {
            self.poll_background_jobs(ctx);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        self.poll_background_jobs(ctx);
        !self.workers.loading_in_flight
    }

    /// Switches the active machine definition (optionally syncing setups) for headless testing.
    pub fn switch_active_machine(&mut self, target_machine_id: String, sync_setups: bool) {
        self.request_machine_switch(target_machine_id, sync_setups);
    }

    /// Applies Project Properties panel actions (such as workpiece material changes or preset sync).
    pub fn apply_project_properties(
        &mut self,
        actions: crate::panels::project_properties::ProjectPropertiesActions,
    ) {
        self.apply_project_properties_actions(actions);
    }

    /// Adds a standard CAM operation to the active setup and focuses it in the inspector.
    pub fn add_operation(&mut self, kind: chip_cam::OperationKind) {
        self.add_standard_operation(kind);
    }

    /// Creates a new 2D Adaptive operation in the active setup and focuses it in the inspector.
    pub fn add_adaptive_operation(&mut self) {
        self.create_new_adaptive_operation();
    }

    /// Executes a command-palette command against the active headless application state.
    pub fn run_palette_command(
        &mut self,
        cmd: crate::panels::command_palette::CommandId,
        ctx: &egui::Context,
    ) {
        self.execute_palette_command(cmd, ctx);
    }

    /// Processes global keyboard shortcuts (such as `Escape` and `M`) for the current egui frame.
    pub fn process_global_shortcuts(&mut self, ctx: &egui::Context) {
        self.handle_global_shortcuts(ctx);
    }

    /// Applies a measured WCS Z coordinate to the focused operation's Bottom Height with atomic Undo.
    pub fn apply_measured_bottom_z(&mut self, z_wcs: f64) {
        self.apply_measure_bottom_z_to_focused_op(z_wcs);
    }

    /// Invokes document-level Undo on the active application state.
    pub fn undo(&mut self) {
        self.perform_undo();
    }

    /// Returns the active inspector focus.
    pub fn inspector_focus(&self) -> InspectorFocus {
        self.selection.inspector_focus
    }

    /// Returns the active viewport pick mode.
    pub fn pick_mode(&self) -> ViewportPickMode {
        self.selection.pick_mode
    }

    /// Read-only access to the viewport measurement tool state.
    pub fn measure_state(&self) -> &MeasureToolState {
        &self.selection.measure_state
    }

    /// Mutable access to the viewport measurement tool state.
    pub fn measure_state_mut(&mut self) -> &mut MeasureToolState {
        &mut self.selection.measure_state
    }

    /// Sets the active viewport pick mode and cutting/keep-out pick target for headless picking tests.
    pub fn set_headless_pick_state(
        &mut self,
        pick_mode: ViewportPickMode,
        pick_target: GeometryPickTarget,
    ) {
        self.selection.pick_mode = pick_mode;
        self.selection.geometry_pick_target = pick_target;
    }

    /// Casts a viewport picking ray using the active pick filter, dispatches the resulting CAD pick
    /// through [`Self::handle_viewport_pick_click`], and synchronizes viewport state.
    pub fn pick_viewport_ray_click(
        &mut self,
        ray: &chip_math::Ray3,
        mm_per_px: f64,
    ) -> Option<chip_cad::PickTarget> {
        let filter = self.effective_pick_filter();
        let picked = self.assets.model.as_ref().and_then(|m| {
            let pick_ray = self.highlight.world_ray_to_cad_model_space(ray);
            m.picker
                .pick(&m.doc, &pick_ray, mm_per_px, filter)
                .map(|h| h.target)
        });
        self.handle_viewport_pick_click(picked.clone());
        self.sync_viewport_scene_state();
        picked
    }

    #[cfg(test)]
    pub(crate) fn new_headless_for_test(egui_ctx: &egui::Context) -> Self {
        Self::new_headless(egui_ctx)
    }

    pub(crate) fn record_recent_file(&mut self, path: &Path) {
        self.session.prefs.push_recent_file(path);
        if self.self_test.is_none() && !self.session.suppress_prefs_save && !cfg!(test) {
            let _ = save_prefs(&self.session.prefs);
            self.session.last_saved_prefs = self.session.prefs.clone();
        }
    }

    pub(crate) fn load_sample_project(&mut self, id: SampleProjectId, ctx: &egui::Context) {
        match id {
            SampleProjectId::CamTortureBlock => {
                self.spawn_cam_torture_sample_load(true, ctx.clone());
            }
            SampleProjectId::AdaptiveRest => {
                self.spawn_adaptive_rest_demo_load(ctx.clone());
            }
            SampleProjectId::Pure2dPanel => {
                self.load_pure2d_router_panel_demo(ctx);
            }
            SampleProjectId::EngravedNameplate => {
                self.load_engraved_nameplate_demo(ctx);
            }
            SampleProjectId::VCarveSignInlay => {
                self.load_vcarve_sign_demo(ctx);
            }
            SampleProjectId::MultiFeatureBracket => {
                self.spawn_multi_feature_sample_load(false, true, ctx.clone());
            }
            SampleProjectId::Tilted30Bracket => {
                self.spawn_multi_feature_sample_load(true, false, ctx.clone());
            }
            SampleProjectId::CadRevisionV1 => {
                self.spawn_revision_demo_load(false, ctx.clone());
            }
            SampleProjectId::CadRevisionV2Reload => {
                self.spawn_revision_demo_load(true, ctx.clone());
            }
            SampleProjectId::SamplePlate => {
                self.spawn_sample_plate_load(ctx.clone());
            }
            SampleProjectId::SculptedMeshDome => {
                self.spawn_sculpted_mesh_dome_load(ctx.clone());
            }
            SampleProjectId::ReliefWaveMesh => {
                self.spawn_relief_wave_mesh_load(ctx.clone());
            }
            SampleProjectId::RotaryIndexedShaft => {
                self.spawn_rotary_shaft_load(ctx.clone());
            }
            SampleProjectId::RotaryWrappedEngraving => {
                self.load_rotary_wrapped_engraving_demo(ctx);
            }
            SampleProjectId::RotaryHelicalFlute => {
                self.spawn_rotary_helical_flute_load(ctx.clone());
            }
            SampleProjectId::ThreadMillManifold => {
                self.spawn_thread_mill_manifold_load(ctx.clone());
            }
            SampleProjectId::TwoSidedViseWorkholding => {
                self.spawn_two_sided_vise_load(ctx.clone());
            }
            SampleProjectId::UndercutAndDeburrBlock => {
                self.spawn_undercut_deburr_load(ctx.clone());
            }
            SampleProjectId::FeedOptPocket => {
                self.spawn_feed_opt_pocket_load(ctx.clone());
            }
            SampleProjectId::FlipJigSoftJaws => {
                self.spawn_flip_jig_softjaws_load(ctx.clone());
            }
            SampleProjectId::CurvedDeburr3D => {
                self.spawn_curved_deburr_3d_load(ctx.clone());
            }
            SampleProjectId::DovetailRailKeyway => {
                self.spawn_dovetail_rail_keyway_load(ctx.clone());
            }
            SampleProjectId::SvgBadgeSign => {
                self.load_svg_badge_sign_demo(ctx);
            }
            SampleProjectId::Mesh3mfBracket => {
                self.spawn_mesh_3mf_bracket_load(ctx.clone());
            }
            SampleProjectId::KeepOutClamps => {
                self.spawn_keepout_clamps_load(ctx.clone());
            }
            SampleProjectId::IndexedModelBounds => {
                self.spawn_indexed_model_bounds_load(ctx.clone());
            }
            SampleProjectId::FixturePlateDowelFlip => {
                self.spawn_fixture_plate_dowel_flip_load(ctx.clone());
            }
            SampleProjectId::RotaryCrankshaftFixture => {
                self.spawn_rotary_crankshaft_fixture_load(ctx.clone());
            }
            SampleProjectId::RotaryBAxisFixture => {
                self.spawn_rotary_b_axis_fixture_load(ctx.clone());
            }
            SampleProjectId::MultiSetupOrientedStock => {
                self.spawn_multi_setup_oriented_stock_load(ctx.clone());
            }
            SampleProjectId::Aluminum6063DeepBore => {
                self.load_aluminum_6063_deep_bore_demo(ctx);
            }
            SampleProjectId::TripleHelixOverhang => {
                self.spawn_triple_helix_overhang_load(ctx.clone());
            }
            SampleProjectId::ReachMeasureBosses => {
                self.spawn_reach_measure_bosses_load(ctx.clone());
            }
            SampleProjectId::YupStlRescue => {
                self.spawn_yup_stl_rescue_load(ctx.clone());
            }
        }
    }

    pub(crate) fn sync_and_save_prefs_if_changed(&mut self, pointer_down: bool) {
        if self.self_test.is_some()
            || self.session.suppress_prefs_save
            || pointer_down
            || cfg!(test)
        {
            return;
        }
        self.session.prefs.theme = self.theme;
        self.session.prefs.mouse_preset = self.camera.mouse_preset;
        self.session.prefs.orbit_mode = self.camera.orbit_mode;
        self.session.prefs.orthographic = self.camera.projection.is_orthographic();
        self.session.prefs.show_toolpaths = self.highlight.show_toolpaths;
        self.session.prefs.show_rapids = self.highlight.show_rapids;
        self.session.prefs.show_stock = self.highlight.show_stock;
        self.session.prefs.show_fixtures = self.highlight.show_fixtures;
        self.session.prefs.ghost_part = self.highlight.ghost_part;
        self.session.prefs.sim_engine = self.sim_panel.engine;
        self.session.prefs.sim_resolution = self.sim_panel.resolution;
        self.session.prefs.sim_backend = self.sim_panel.backend_choice;
        self.session.prefs.sim_mesh_skinning = self.sim_panel.mesh_skinning;
        let shares = extract_workspace_shares(&self.tree);
        if !shares.approx_eq(self.session.prefs.layout_shares) {
            self.session.prefs.layout_shares = shares;
        }
        if self.session.prefs != self.session.last_saved_prefs {
            let _ = save_prefs(&self.session.prefs);
            self.session.last_saved_prefs = self.session.prefs.clone();
        }
    }

    pub fn set_theme(&mut self, ctx: &egui::Context, theme: AppTheme) {
        self.theme = theme;
        self.highlight.theme = theme;
        apply_theme(ctx, theme);
        ctx.request_repaint();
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
        EvalContext::new(self.project.display_units)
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
        self.assets.model.is_some() || !self.project.sketches.is_empty()
    }

    /// Returns `(Arc<CadDocument>, cad_revision)` for either the loaded 3D STEP model OR Pure-2D (`empty_cad`).
    pub(crate) fn effective_cad_arc(&self) -> Option<(Arc<CadDocument>, u64)> {
        if let Some(m) = &self.assets.model {
            Some((Arc::clone(&m.doc), m.revision))
        } else if !self.project.sketches.is_empty() {
            Some((Arc::clone(&self.assets.empty_cad), 0))
        } else {
            None
        }
    }

    pub(crate) fn fit_scene_to_viewport(&mut self) {
        if let Some(bounds) = self.compute_active_workspace_bounds_world() {
            self.camera.fit_aabb(&bounds);
        } else if let Some(m) = &self.assets.model
            && m.doc.aabb_mm.is_valid()
        {
            self.camera.fit_aabb(&m.doc.aabb_mm);
        }
    }

    fn compute_frame_geo_signature(&self) -> u64 {
        use chip_project::hash_serde;
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.assets
            .model
            .as_ref()
            .map_or(0, |m| m.revision)
            .hash(&mut h);
        self.assets.fixture_models_revision.hash(&mut h);
        self.selection.active_setup_idx.hash(&mut h);
        match self.project.display_units {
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
        hash_serde(&self.project.sketches, &mut h);
        if let Some(setup) = self.project.setups.get(self.selection.active_setup_idx) {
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
        self.session.prefs.auto_rotate_indexed_op.hash(&mut h);
        let sim_active = self.highlight.is_sim_active();
        sim_active.hash(&mut h);
        if let InspectorFocus::Operation { setup_idx, op_idx } = self.selection.inspector_focus
            && let Some(setup) = self.project.setups.get(setup_idx)
            && let Some(op) = setup.operations.get(op_idx)
        {
            hash_serde(&op.selections, &mut h);
            hash_serde(&op.rotary, &mut h);
            matches!(op.runtime_status, OperationStatus::NeedsRepick { .. }).hash(&mut h);
        }
        if let InspectorFocus::KeepOutRegion { region_idx } = self.selection.inspector_focus
            && let Some(sr) = self.project.avoid_regions.get(region_idx)
        {
            hash_serde(sr, &mut h);
        }
        h.finish()
    }

    pub(crate) fn ensure_frame_geo_cached(&mut self) -> Arc<CachedFrameGeo> {
        let sig = self.compute_frame_geo_signature();
        if self.workers.cached_frame_geo.as_ref().map(|c| c.sig) != Some(sig) {
            let eff_cad = self.effective_cad_arc();
            let resolved_setup = match self.project.setups.get(self.selection.active_setup_idx) {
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
                                &self.project.sketches,
                                self.project.display_units,
                            )
                            .map_err(|e| e.to_string())
                    })
                }
                None => None,
            };

            let mut resolved_fixtures = Vec::new();
            let mut fixture_mesh_arcs = Vec::new();
            let mut fixture_plate_overlays = Vec::new();
            if let (Some(Ok(rs)), Some(setup)) = (
                &resolved_setup,
                self.project.setups.get(self.selection.active_setup_idx),
            ) && !setup.fixtures.is_empty()
            {
                let eval_ctx = rs.eval_context(self.project.display_units);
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
                .project
                .sketches
                .iter()
                .map(|sk| Arc::new(sk.clone()))
                .collect();

            let sim_active = self.highlight.is_sim_active();
            let focused_extracted = match (
                eff_cad.as_ref(),
                &resolved_setup,
                self.selection.inspector_focus,
            ) {
                (Some((doc, _)), Some(Ok(rs)), InspectorFocus::Operation { setup_idx, op_idx }) => {
                    if let Some(setup) = self.project.setups.get(setup_idx)
                        && let Some(op) = setup.operations.get(op_idx)
                        && !matches!(op.runtime_status, OperationStatus::NeedsRepick { .. })
                    {
                        let eff_rs = if setup_idx == self.selection.active_setup_idx {
                            viewport_controller::effective_setup_for_indexed_preview(
                                rs,
                                self.session.prefs.auto_rotate_indexed_op,
                                sim_active,
                                op,
                            )
                        } else {
                            std::borrow::Cow::Borrowed(rs)
                        };
                        Some(
                            extract_selection_features_with_sketches(
                                doc,
                                &self.project.sketches,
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

            self.workers.cached_frame_geo = Some(Arc::new(CachedFrameGeo {
                sig,
                resolved_setup,
                resolved_fixtures,
                fixture_mesh_arcs,
                fixture_plate_overlays,
                sketch_arcs,
                focused_extracted,
            }));
        }
        // Safe: populated immediately above when None or stale
        Arc::clone(
            self.workers
                .cached_frame_geo
                .as_ref()
                .unwrap_or_else(|| unreachable!()),
        )
    }

    pub(crate) fn active_resolved_setup(&mut self) -> Option<Result<ResolvedSetup, String>> {
        self.ensure_frame_geo_cached().resolved_setup.clone()
    }

    pub(crate) fn align_camera_to_active_setup(&mut self) {
        if let Some(Ok(rs)) = self.active_resolved_setup() {
            self.camera
                .align_to_setup_top(&rs.frame, &rs.stock.aabb_wcs());
        }
    }

    pub(crate) fn align_camera_to_sketch(&mut self, sketch_idx: usize) {
        let Some(Ok(rs)) = self.active_resolved_setup() else {
            return;
        };
        let Some(sk) = self.project.sketches.get(sketch_idx) else {
            return;
        };
        let wf = if let Some(m) = &self.assets.model {
            chip_cam::resolve_sketch_world_frame_with_doc(&m.doc, sk, &rs)
        } else {
            chip_cam::resolve_sketch_world_frame(false, sk, &rs)
        };
        let mut bounds_2d = sk.exact_aabb();
        if !bounds_2d.is_valid() || bounds_2d.size().length() < 1.0 {
            let st = rs.stock.aabb_wcs();
            if st.is_valid() {
                bounds_2d = chip_math::Aabb2::from_points([
                    chip_math::DVec2::new(st.min.x, st.min.y),
                    chip_math::DVec2::new(st.max.x, st.max.y),
                ]);
            }
        }
        self.camera.align_to_sketch_plane(&wf, &bounds_2d);
    }

    pub(crate) fn create_new_setup_xy_sketch(&mut self) {
        self.history
            .record_before_edit("New 2D Sketch", None, &self.project);
        let setup_id = self
            .project
            .setups
            .get(self.selection.active_setup_idx)
            .map_or_else(|| "setup_1".to_string(), |s| s.id.clone());
        let n = self.project.sketches.len() + 1;
        let sk = chip_sketch::SketchLayer::new(
            format!("sketch_{n}"),
            format!("Sketch {n} (Setup XY)"),
            setup_id,
        );
        self.project.sketches.push(sk);
        let sk_idx = self.project.sketches.len() - 1;
        self.selection.inspector_focus = InspectorFocus::Sketch { sketch_idx: sk_idx };
        self.selection.selected_sketch_entity_idx = None;
        self.selection.pick_mode = ViewportPickMode::InspectEntity;
        self.workers.cached_frame_geo = None;
    }

    pub(crate) fn trigger_active_setup_simulation(&mut self, egui_ctx: &egui::Context) {
        self.assets
            .sync_active_setup_composed_model(&self.project, self.selection.active_setup_idx);
        let Some((cad_doc, cad_rev)) = self.effective_cad_arc() else {
            self.logs
                .push("Cannot simulate: load a STEP model or 2D Sketch first.".to_string());
            return;
        };
        let part_cads = self.assets.part_cad_docs(&self.project);
        self.sim_panel
            .set_part_cads((!part_cads.is_empty()).then_some(part_cads));
        let proj_dir = self
            .session
            .project_file_path
            .as_deref()
            .and_then(Path::parent)
            .or(self.session.bundle_extract_dir.as_deref());
        self.sim_panel.trigger_simulation(SimTriggerArgs {
            project: &self.project,
            setup_idx: self.selection.active_setup_idx,
            cad_doc,
            cad_revision: cad_rev,
            cache: &self.toolpath_cache,
            project_dir: proj_dir,
            preloaded_fixture_models: Some(&self.assets.fixture_models),
            egui_ctx: egui_ctx.clone(),
            logs: &mut self.logs,
        });
    }

    pub(crate) fn jump_to_sim_diagnostic(&mut self, diag: &SimDiagnostic) {
        if self.workspace_mode == WorkspaceMode::GCodeBackplot {
            self.jump_to_backplot_diagnostic(diag);
            return;
        }
        self.sim_panel.jump_to_time(diag.timeline_time_sec);
        focus_workspace_pane(&mut self.tree, WorkspacePane::SimulationTimeline);
        if let Some(Ok(rs)) = self.active_resolved_setup() {
            self.camera.target_mm = rs.frame.local_to_world_point(diag.location_wcs);
        }
    }

    pub(crate) fn trigger_generate_dirty(
        &mut self,
        only_setup_idx: Option<usize>,
        only_op_id: Option<&str>,
    ) {
        self.assets
            .sync_active_setup_composed_model(&self.project, self.selection.active_setup_idx);
        let Some((cad_doc, cad_rev)) = self.effective_cad_arc() else {
            self.logs.push(
                "Cannot generate toolpaths: load a STEP model or 2D Sketch first.".to_string(),
            );
            return;
        };
        let machine_z = self.active_machine().map(|m| m.travel_mm.z_mm);
        let fix_docs: std::collections::BTreeMap<String, Arc<CadDocument>> = self
            .assets
            .fixture_models
            .iter()
            .map(|(k, v)| (k.clone(), Arc::clone(v)))
            .collect();
        self.workers
            .dispatcher
            .set_workholding_context(fix_docs, machine_z);
        let part_cads = self.assets.part_cad_docs(&self.project);
        self.workers
            .dispatcher
            .set_part_cads((!part_cads.is_empty()).then_some(part_cads));
        let spawned = self.workers.dispatcher.dispatch_operations(
            &mut self.project,
            cad_doc,
            cad_rev,
            &self.toolpath_cache,
            only_setup_idx,
            only_op_id,
        );
        if spawned > 0 {
            self.logs.push(format!(
                "Dispatched {spawned} operation(s) onto background rayon pool…"
            ));
        } else {
            self.logs
                .push("All enabled operations are already up-to-date (Clean).".to_string());
        }
    }

    pub(crate) fn active_machine(&self) -> Option<&chip_machines::MachineDefinition> {
        let mid = self.project.effective_machine_id();
        self.machines
            .iter()
            .find(|m| m.id.eq_ignore_ascii_case(mid))
            .or_else(|| self.machines.first())
    }

    pub(crate) fn sync_active_machine_tools(&mut self) {
        let active_mid = self.project.effective_machine_id().to_string();
        self.global_tool_catalog = chip_machines::build_global_tool_catalog(
            Some(&self.user_global_tools),
            &self.machines,
            Some(&active_mid),
        );
        self.global_tools = self.global_tool_catalog.library.clone();
    }

    /// Returns the active machine's preferred starter tools (falling back to the starter shop
    /// library), used for seeding demo projects without embedding every machine's full catalog.
    pub(crate) fn active_machine_preferred_tools(&self) -> Vec<chip_tools::Tool> {
        let preferred: Vec<chip_tools::Tool> = self
            .global_tool_catalog
            .preferred_tools()
            .into_iter()
            .cloned()
            .collect();
        if !preferred.is_empty() {
            preferred
        } else {
            chip_tools::default_starter_tool_library().tools
        }
    }

    /// Returns a [`ToolLibrary`] ordered with the active machine's preferred tools first, followed
    /// by all other global catalog tools, so automatic default tool selection prefers the active
    /// machine while retaining full global tool fallback.
    pub(crate) fn global_tools_preferred_first(&self) -> ToolLibrary {
        let mut tools: Vec<chip_tools::Tool> = self
            .global_tool_catalog
            .preferred_tools()
            .into_iter()
            .cloned()
            .collect();
        tools.extend(self.global_tool_catalog.other_tools().into_iter().cloned());
        ToolLibrary {
            schema_version: ToolLibrary::CURRENT_SCHEMA_VERSION,
            name: self.global_tools.name.clone(),
            tools,
        }
    }

    /// Read-only access to the aggregated [`chip_machines::GlobalToolCatalog`] for headless testing.
    pub fn global_tool_catalog(&self) -> &chip_machines::GlobalToolCatalog {
        &self.global_tool_catalog
    }

    pub(crate) fn reload_fixture_models_from_disk(&mut self) {
        self.assets.fixture_models.clear();
        let proj_dir = self.active_project_dir().map(Path::to_path_buf);
        for (id, doc) in self.project.load_fixture_cad_documents(proj_dir.as_deref()) {
            self.assets.fixture_models.insert(id, Arc::new(doc));
        }
        self.assets.fixture_models_revision = self.assets.fixture_models_revision.wrapping_add(1);
        self.workers.cached_frame_geo = None;
    }

    /// Removes `project.models[model_idx]` with atomic Undo, clearing loaded CAD or fixture state
    /// and marking operations Dirty cleanly.
    pub(crate) fn remove_project_model(&mut self, model_idx: usize) {
        if model_idx >= self.project.models.len() {
            return;
        }
        let is_primary = self.project.primary_part_model_index() == Some(model_idx);
        let removed_entry = self.project.models[model_idx].clone();
        self.history
            .record_before_edit("Remove Model", None, &self.project);
        self.project.models.remove(model_idx);
        for setup in &mut self.project.setups {
            setup
                .part_placements
                .retain(|p| p.model_id != removed_entry.id);
            if removed_entry.role.is_fixture() {
                setup.fixtures.retain(|f| {
                    !matches!(
                        &f.kind,
                        chip_cam::FixtureKind::ImportedModel { model_id, .. }
                            if model_id == &removed_entry.id
                    )
                });
            }
            for op in &mut setup.operations {
                op.mark_dirty();
            }
        }
        if removed_entry.role.is_part() {
            self.assets.remove_part(&removed_entry.id);
            if self.assets.part_cads.is_empty() {
                self.assets.model = None;
            } else {
                self.assets.sync_active_setup_composed_model(
                    &self.project,
                    self.selection.active_setup_idx,
                );
            }
            if is_primary || self.assets.model.is_none() {
                self.highlight.hovered = None;
                self.highlight.selected = None;
            }
        }
        if removed_entry.role.is_fixture() {
            self.reload_fixture_models_from_disk();
        }
        self.sim_panel.cancel_in_flight();
        self.sim_panel.active_result = None;
        self.gcode_panel.invalidate_preview();
        self.workers.boundary_preview_cache.clear();
        self.workers.cached_frame_geo = None;
        if matches!(
            self.selection.inspector_focus,
            InspectorFocus::Model { .. } | InspectorFocus::CadEntity
        ) {
            self.selection.inspector_focus = InspectorFocus::Setup {
                setup_idx: self
                    .selection
                    .active_setup_idx
                    .min(self.project.setups.len().saturating_sub(1)),
            };
        }
        self.logs
            .push(format!("Removed model '{}'.", removed_entry.path));
    }

    pub(crate) fn import_fixture_model_dialog(&mut self, setup_idx: usize) {
        if setup_idx >= self.project.setups.len() {
            return;
        }
        let Some(path) = rfd::FileDialog::new()
            .add_filter(
                "3D Fixture Models (.step, .stp, .stl, .obj, .3mf)",
                &[
                    "step", "stp", "stl", "obj", "3mf", "STEP", "STP", "STL", "OBJ", "3MF",
                ],
            )
            .pick_file()
        else {
            return;
        };

        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(err) => {
                self.logs.push(format!(
                    "ERROR reading fixture model '{}': {err}",
                    path.display()
                ));
                return;
            }
        };
        let source_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("fixture.step");
        let (sha, cad_doc_res) = rayon::join(
            || compute_sha256_hex(&bytes),
            || load_model_bytes_cad_doc(source_name, &bytes, None),
        );
        let cad_doc = match cad_doc_res {
            Ok(d) => d,
            Err(err) => {
                self.logs.push(format!(
                    "ERROR parsing fixture model '{}': {err}",
                    path.display()
                ));
                return;
            }
        };
        let rel_path = portable_model_path(self.session.project_file_path.as_deref(), &path);
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Fixture")
            .to_string();

        let mut m_num = self.project.models.len() + 1;
        let model_id = loop {
            let cand = format!("fixture_model_{m_num}");
            if self.project.model_by_id(&cand).is_none() {
                break cand;
            }
            m_num += 1;
        };
        let mut f_num = self.project.setups[setup_idx].fixtures.len() + 1;
        let fix_id = loop {
            let cand = format!("imported_{f_num}");
            if !self.project.setups[setup_idx]
                .fixtures
                .iter()
                .any(|f| f.id == cand)
            {
                break cand;
            }
            f_num += 1;
        };

        self.history
            .record_before_edit("Import 3D Fixture Model", None, &self.project);
        self.project
            .models
            .push(ModelEntry::new_fixture(model_id.clone(), rel_path, sha));
        self.project.setups[setup_idx]
            .fixtures
            .push(FixtureBody::default_imported_model(
                fix_id,
                stem.clone(),
                model_id.clone(),
            ));
        for op in &mut self.project.setups[setup_idx].operations {
            op.mark_dirty();
        }
        self.selection.selected_fixture_idx =
            Some(self.project.setups[setup_idx].fixtures.len() - 1);
        self.highlight.show_fixtures = true;
        self.assets
            .fixture_models
            .insert(model_id, Arc::new(cad_doc));
        self.assets.fixture_models_revision = self.assets.fixture_models_revision.wrapping_add(1);
        self.workers.cached_frame_geo = None;
        self.logs
            .push(format!("Imported 3D fixture model '{stem}'."));
    }

    pub(crate) fn sync_loaded_model_transform(&mut self) -> bool {
        let mut any_rebuilt = false;
        let mut latest_rev = self.assets.model.as_ref().map_or(0, |m| m.revision);

        if !self.assets.part_cads.is_empty() {
            let desired_list: Vec<(String, chip_cad::ModelTransform)> = self
                .project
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
                    loaded.revision = self.assets.next_revision;
                    self.assets.next_revision += 1;
                    latest_rev = loaded.revision;
                    any_rebuilt = true;
                }
            }
            if any_rebuilt {
                self.assets.invalidate_composed_cache();
                self.assets.sync_active_setup_composed_model(
                    &self.project,
                    self.selection.active_setup_idx,
                );
            }
        } else if let Some(desired_xf) = self.project.primary_part_model().map(|m| m.transform)
            && let Some(loaded) = self.assets.model.as_mut()
            && loaded.applied_transform != desired_xf
        {
            let new_doc = if desired_xf.is_identity() {
                Arc::clone(&loaded.raw_doc)
            } else {
                Arc::new(loaded.raw_doc.transformed(&desired_xf))
            };
            loaded.picker = Arc::new(CadPicker::build(&new_doc));
            loaded.topo = Arc::new(TopologyGraph::build(&new_doc));
            loaded.doc = new_doc;
            loaded.applied_transform = desired_xf;
            loaded.revision = self.assets.next_revision;
            self.assets.next_revision += 1;
            latest_rev = loaded.revision;
            any_rebuilt = true;
        }

        if !any_rebuilt {
            return false;
        }

        self.workers
            .dispatcher
            .cancel_stale_jobs(&self.project, latest_rev);
        self.sim_panel.cancel_in_flight();
        self.sim_panel.active_result = None;
        self.gcode_panel.invalidate_preview();
        self.highlight.hovered = None;
        self.highlight.selected = None;
        self.workers.cached_frame_geo = None;
        self.refresh_dependent_expressions();
        true
    }

    /// Re-parses the loaded primary triangle mesh on a background `rayon` worker whenever
    /// `ModelEntry::unit_override` changes (including after Undo/Redo) without touching the
    /// project's model list or losing `ModelTransform`.
    pub(crate) fn reload_active_mesh_unit_override(&mut self, egui_ctx: &egui::Context) -> bool {
        let Some(entry) = self.project.primary_part_model() else {
            return false;
        };
        let desired_unit = entry.unit_override;
        let Some(loaded) = &self.assets.model else {
            return false;
        };
        if loaded.doc.meshes.is_empty() && !is_mesh_path(Path::new(&entry.path)) {
            return false;
        }
        let source_name = loaded.doc.source_name.clone();
        let raw_bytes = loaded.raw_step_bytes.clone();
        let source_path = loaded.source_path.clone();
        if raw_bytes.is_empty() {
            if let Some(path) = source_path {
                self.spawn_model_file_load_with_options(
                    path,
                    desired_unit,
                    crate::app::loader::LoadPurpose::ReloadMeshUnits,
                    egui_ctx.clone(),
                );
                return true;
            }
            return false;
        }
        self.spawn_mesh_unit_reload_from_bytes(
            source_name,
            raw_bytes,
            source_path,
            desired_unit,
            egui_ctx.clone(),
        );
        true
    }

    pub(crate) fn sync_loaded_model_unit_override(&mut self, egui_ctx: &egui::Context) -> bool {
        if self.workers.loading_in_flight {
            return false;
        }
        let Some(desired_unit) = self.project.primary_part_model().map(|m| m.unit_override) else {
            return false;
        };
        let needs_reload =
            self.assets.model.as_ref().is_some_and(|m| {
                !m.doc.meshes.is_empty() && m.applied_unit_override != desired_unit
            });
        if !needs_reload {
            return false;
        }
        self.reload_active_mesh_unit_override(egui_ctx)
    }

    pub fn is_project_dirty(&self) -> bool {
        self.session.clean_undo_len != Some(self.history.undo_len())
    }

    pub(crate) fn should_intercept_close(&self) -> bool {
        self.is_project_dirty()
            && !self.session.allow_close_without_prompt
            && self.self_test.is_none()
    }

    pub(crate) fn request_app_close(&mut self, ctx: &egui::Context) {
        if self.should_intercept_close() {
            self.modals.show_unsaved_close = true;
        } else {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    pub(crate) fn handle_viewport_close_guard(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) && self.should_intercept_close() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.modals.show_unsaved_close = true;
        }
    }

    pub(crate) fn perform_undo(&mut self) {
        if let Some(lbl) = self.history.undo(&mut self.project) {
            self.sync_active_machine_tools();
            self.sync_loaded_model_transform();
            if let Some((_, cad_rev)) = self.effective_cad_arc() {
                self.workers
                    .dispatcher
                    .cancel_stale_jobs(&self.project, cad_rev);
                let inflight = self.workers.dispatcher.in_flight_ids();
                self.toolpath_cache.reconcile_project_statuses(
                    &mut self.project,
                    cad_rev,
                    &inflight,
                );
            }
            self.workers.cached_frame_geo = None;
            self.logs.push(format!("Undo: {lbl}"));
        }
    }

    pub(crate) fn perform_redo(&mut self) {
        if let Some(lbl) = self.history.redo(&mut self.project) {
            self.sync_active_machine_tools();
            self.sync_loaded_model_transform();
            if let Some((_, cad_rev)) = self.effective_cad_arc() {
                self.workers
                    .dispatcher
                    .cancel_stale_jobs(&self.project, cad_rev);
                let inflight = self.workers.dispatcher.in_flight_ids();
                self.toolpath_cache.reconcile_project_statuses(
                    &mut self.project,
                    cad_rev,
                    &inflight,
                );
            }
            self.workers.cached_frame_geo = None;
            self.logs.push(format!("Redo: {lbl}"));
        }
    }
}

impl eframe::App for ChipCutterApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll_background_jobs(&ctx);
        self.poll_mcp_requests(&ctx);
        let dropped_paths: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        for path in dropped_paths {
            self.open_any_path(&path, ctx.clone());
        }
        self.sync_loaded_model_unit_override(&ctx);
        self.sync_loaded_model_transform();
        if self
            .assets
            .sync_active_setup_composed_model(&self.project, self.selection.active_setup_idx)
        {
            self.workers.cached_frame_geo = None;
        }
        self.sync_reach_heatmap_worker(&ctx);
        match self.workspace_mode {
            WorkspaceMode::CamProject => self.sim_panel.update_playback_and_shortcuts(&ctx),
            WorkspaceMode::GCodeBackplot => {
                self.backplot.sim_panel.update_playback_and_shortcuts(&ctx);
                self.backplot.sync_active_line_from_scrubber();
            }
        }
        self.sync_viewport_scene_state();
        self.draw_top_bars(ui);
        self.draw_bottom_status_bar(ui);
        self.show_primary_modals(&ctx);

        let tok = ThemeTokens::for_theme(self.theme);
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(tok.app_bg))
            .show(ui, |ui| {
                let mut tree = std::mem::replace(
                    &mut self.tree,
                    egui_tiles::Tree::empty(egui::Id::unique("placeholder")),
                );
                let mut behavior = PaneBehavior { app: self };
                tree.ui(&mut behavior, ui);
                self.tree = tree;
            });

        self.show_overlay_modals(&ctx);
        self.handle_viewport_close_guard(&ctx);
        self.show_unsaved_close_prompt(&ctx);

        let ptr_down = ctx.input(|i| i.pointer.any_down());
        self.sync_and_save_prefs_if_changed(ptr_down);
        self.handle_self_test(&ctx);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod phase21_ui_tests {
    use chip_cam::{OperationKind, Setup, WorkOffsetSlot};

    use super::ChipCutterApp;
    use crate::panels::{InspectorFocus, command_palette::CommandId};

    #[test]
    fn active_setup_receives_top_bar_operations_and_undo_restores() {
        let ctx = egui::Context::default();
        let mut app = ChipCutterApp::new_headless_for_test(&ctx);
        app.project.setups.push(Setup::new(
            "setup_2",
            "Setup 2 — Flip Op",
            WorkOffsetSlot::G55,
        ));
        app.selection.active_setup_idx = 1;

        app.add_standard_operation(OperationKind::Contour2D);
        assert_eq!(app.project.setups[0].operations.len(), 0);
        assert_eq!(app.project.setups[1].operations.len(), 1);
        assert_eq!(
            app.selection.inspector_focus,
            InspectorFocus::Operation {
                setup_idx: 1,
                op_idx: 0
            }
        );

        app.create_new_adaptive_operation();
        assert_eq!(app.project.setups[1].operations.len(), 2);
        assert!(app.project.setups[1].operations[1].is_adaptive_2d());

        app.perform_undo();
        assert_eq!(app.project.setups[1].operations.len(), 1);
    }

    #[test]
    fn settings_command_opens_modal_and_empty_project_switches_machine_directly() {
        let ctx = egui::Context::default();
        let mut app = ChipCutterApp::new_headless_for_test(&ctx);
        assert!(!app.modals.settings.open);
        app.execute_palette_command(CommandId::OpenSettings, &ctx);
        assert!(app.modals.settings.open);

        // Switching machine on an empty project (no operations) switches immediately without modal
        let other_mid = app
            .machines
            .iter()
            .find(|m| {
                !m.id
                    .eq_ignore_ascii_case(app.project.effective_machine_id())
            })
            .map(|m| m.id.clone());
        if let Some(mid) = other_mid {
            app.request_machine_switch(mid.clone(), false);
            assert!(!app.modals.machine_tool_swap.open);
            assert_eq!(app.project.effective_machine_id(), mid);
        }
    }

    #[test]
    #[allow(clippy::expect_used)]
    fn edit_menu_exposes_project_properties_manage_tools_and_application_settings() {
        fn collect_texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, egui::Rect)> {
            fn visit(shape: &egui::Shape, out: &mut Vec<(String, egui::Rect)>) {
                match shape {
                    egui::Shape::Text(ts) => {
                        out.push((ts.galley.text().to_string(), ts.visual_bounding_rect()));
                    }
                    egui::Shape::Vec(v) => {
                        for s in v {
                            visit(s, out);
                        }
                    }
                    _ => {}
                }
            }
            let mut out = Vec::new();
            for cs in shapes {
                visit(&cs.shape, &mut out);
            }
            out
        }
        fn click_at(pos: egui::Pos2) -> Vec<egui::Event> {
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ]
        }

        let ctx = egui::Context::default();
        let mut app = ChipCutterApp::new_headless_for_test(&ctx);
        let mut time = 1.0;

        let run_menu = |app: &mut ChipCutterApp, events: Vec<egui::Event>, t: &mut f64| {
            *t += 0.1;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1280.0, 800.0),
                    )),
                    time: Some(*t),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let c = ui.ctx().clone();
                    app.draw_menu_bar(ui, &c);
                },
            );
            out.textures_delta.clear();
            collect_texts(&out.shapes)
        };

        // Click "Edit" menu and verify all 3 entries exist & open their modals.
        for (item_label, check_opened) in [
            (
                "Project Properties...",
                (|a: &ChipCutterApp| a.modals.project_properties.open)
                    as fn(&ChipCutterApp) -> bool,
            ),
            ("Manage Tools...", |a: &ChipCutterApp| {
                a.modals.tool_library.open
            }),
            ("Application Settings... (Ctrl+,)", |a: &ChipCutterApp| {
                a.modals.settings.open
            }),
        ] {
            let bar_texts = run_menu(&mut app, Vec::new(), &mut time);
            let edit_pos = bar_texts
                .iter()
                .find(|(t, _)| t == "Edit")
                .expect("Edit menu must render")
                .1
                .center();
            let _ = run_menu(&mut app, click_at(edit_pos), &mut time);
            let menu_texts = run_menu(&mut app, Vec::new(), &mut time);
            let item_pos = menu_texts
                .iter()
                .find(|(t, _)| t == item_label)
                .unwrap_or_else(|| panic!("Edit menu must contain '{item_label}'"))
                .1
                .center();
            let _ = run_menu(&mut app, click_at(item_pos), &mut time);
            assert!(
                check_opened(&app),
                "Clicking Edit -> '{item_label}' must open its modal"
            );
        }

        // Command Palette action also opens Project Properties.
        app.modals.project_properties.open = false;
        app.execute_palette_command(CommandId::OpenProjectProperties, &ctx);
        assert!(app.modals.project_properties.open);
    }
}
