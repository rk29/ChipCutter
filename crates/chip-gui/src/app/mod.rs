pub mod backplot;
pub mod backplot_tab;
pub mod commands;
pub mod headless_api;
pub mod loader;
pub mod machine_post_tabs;
pub mod mcp_bridge;
pub mod menus;
pub mod modals;
pub mod pane_behavior;
#[cfg(test)]
mod perf_regression_tests;
mod self_test;
pub mod shortcuts;
pub mod status_bar;
pub mod tab_bar;
pub mod tabs;
pub mod tool_library_tab;
pub mod toolbar;
pub mod viewport_controller;

pub use backplot::{BackplotSessionState, WorkspaceMode, is_gcode_backplot_path};
pub use backplot_tab::{BackplotPane, BackplotTab, create_default_backplot_tree};
pub use machine_post_tabs::{
    FileDialogRecord, MachineEditorTab, PendingPostSwitchDivergence, PostEditorTab,
    PostRefSourceMode, TabKind, is_machine_file_path, is_post_file_path,
};
pub use mcp_bridge::{
    GuiMcpActivityEntry, GuiMcpBackend, GuiMcpStatus, GuiMcpTelemetry, McpLaunchOverride,
    URI_GUI_STATE, format_mcp_client_config_json, gui_state_resource_definition,
    gui_tool_definitions, parse_mcp_launch_override,
};
pub use tab_bar::{PROJECT_TAB_BAR_HEIGHT, PROJECT_TAB_BAR_PANEL_ID};
pub use tabs::{
    PendingCloseAction, PendingCloseKind, ProjectTab, TabContent, TabId, TabManager, TabSummary,
    WorkspaceTab,
};
pub use tool_library_tab::{ToolLibrarySourceKind, ToolLibraryTab, is_tools_file_path};

use std::{
    collections::{BTreeMap, HashMap},
    hash::{Hash as _, Hasher as _},
    path::{Path, PathBuf},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
    time::Instant,
};

use chip_cad::{
    CadDocument, CadPicker, PickFilter, TopologyGraph, is_mesh_path, load_model_bytes_cad_doc,
};
use chip_cam::{
    BoundaryPreviewCache, ExtractedSelectionSummary, FixtureBody, FixturePlateGridOverlay,
    ReachAnalysisResult, ResolvedFixtureSolid, ResolvedSetup, TriMesh3D,
};
use chip_project::{
    JobDispatcher, ModelEntry, ProjectDocument, ToolpathCache, compute_sha256_hex, is_chipz_path,
    portable_model_path,
};
use chip_sim::SimDiagnostic;
use chip_tools::{
    ToolLibrary, ToolLibraryCommand, ToolLibraryError, ToolLibraryOutcome, ToolLibrarySession,
    default_global_tool_library_path,
};
use crossbeam_channel::{Receiver, Sender};

use crate::{
    app::{loader::LoadJobResult, modals::ModalStates, pane_behavior::PaneBehavior},
    camera::CadCamera,
    capture::{CaptureModal, CaptureSpec},
    layout::{
        WorkspacePane, create_workspace_tree_with_shares, extract_workspace_shares,
        focus_workspace_pane,
    },
    panels::{
        GeometryPickTarget, InspectorFocus, OperationTab, SetupTab, ViewportPickMode,
        about::APP_VERSION,
        simulation::SimTriggerArgs,
        welcome_gallery::{SampleId, show_welcome_view},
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
/// 60 FPS frames never recompose B-Rep documents or rebuild BVHs.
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
    Sample(SampleId),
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

/// Global desktop session state, window title cache, close guard flag, and persistent user prefs.
pub(crate) struct WorkspaceSession {
    pub allow_close_without_prompt: bool,
    pub suppress_prefs_save: bool,
    pub last_window_title: String,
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
    /// Per-tab draft pattern/sheet-nesting UI inputs and last sheet-nest report, keyed by setup ID.
    pub nesting_ui: crate::panels::setup_inspector::SetupNestingUiState,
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
            nesting_ui: crate::panels::setup_inspector::SetupNestingUiState::default(),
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
    pub(crate) fn new(auto_sim_after_gen: bool) -> Self {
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

/// Cached per-setup machinability report & machine-envelope warnings so steady-state UI frames
/// (`CamBrowser`, `OperationInspector`, `DiagnosticsLog`) perform zero B-Rep extraction or
/// physics re-evaluation unless inputs actually change.
pub(crate) struct CachedSetupMachinability {
    pub sig: u64,
    pub report: Arc<chip_cam::SetupMachinabilityReport>,
    pub machine_warnings: Arc<Vec<String>>,
}

/// Cached single-operation machinability report for an indexed-preview focused operation whose
/// virtual setup frame differs from the base Setup frame.
pub(crate) struct CachedFocusedOpMachinability {
    pub sig: u64,
    pub report: Arc<chip_cam::OperationMachinabilityReport>,
}

/// Per-tab machinability & machine-limit evaluation cache.
#[derive(Default)]
pub(crate) struct MachinabilityCache {
    pub by_setup_idx: HashMap<usize, CachedSetupMachinability>,
    pub focused_indexed_op: Option<CachedFocusedOpMachinability>,
    pub recompute_count: u64,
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
    pub machinability_cache: MachinabilityCache,
    pub boundary_preview_cache: BoundaryPreviewCache,
    pub reach_cache_key: Option<u64>,
    pub reach_in_flight_key: Option<u64>,
    pub reach_job_tx: Sender<(u64, Arc<ReachAnalysisResult>)>,
    pub reach_job_rx: Receiver<(u64, Arc<ReachAnalysisResult>)>,
    pub reach_result: Option<Arc<ReachAnalysisResult>>,
}

/// Loaded per-model CAD documents (`part_cads`), cached per-Setup composed CAD documents,
/// active Setup model view (`model`), imported fixture CAD documents, and shared monotonic
/// cross-tab revision counter.
pub(crate) struct CadAssetsState {
    pub model: Option<LoadedModelState>,
    pub part_cads: BTreeMap<String, LoadedModelState>,
    pub composed_setup_cache: HashMap<String, CachedComposedSetup>,
    pub fixture_models: HashMap<String, Arc<CadDocument>>,
    pub fixture_models_revision: u64,
    pub empty_cad: Arc<CadDocument>,
    pub revision_counter: Arc<AtomicU64>,
}

impl Default for CadAssetsState {
    fn default() -> Self {
        Self::with_revision_counter(Arc::new(AtomicU64::new(1)))
    }
}

impl CadAssetsState {
    pub(crate) fn with_revision_counter(revision_counter: Arc<AtomicU64>) -> Self {
        Self {
            model: None,
            part_cads: BTreeMap::new(),
            composed_setup_cache: HashMap::new(),
            fixture_models: HashMap::new(),
            fixture_models_revision: 0,
            empty_cad: Arc::new(CadDocument::empty()),
            revision_counter,
        }
    }

    pub(crate) fn alloc_revision(&self) -> u64 {
        self.revision_counter.fetch_add(1, Ordering::Relaxed)
    }

    pub(crate) fn bump_fixture_models_revision(&mut self) {
        self.fixture_models_revision = self.alloc_revision();
    }

    pub(crate) fn bump_revision_above(&self, min_rev: u64) {
        self.revision_counter
            .fetch_max(min_rev.saturating_add(1), Ordering::Relaxed);
    }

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
        let rev = self.alloc_revision();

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

fn fallback_empty_project() -> &'static ProjectDocument {
    static EMPTY: OnceLock<ProjectDocument> = OnceLock::new();
    EMPTY.get_or_init(|| ProjectDocument::new("Untitled Job"))
}

fn fallback_camera() -> &'static CadCamera {
    static CAM: OnceLock<CadCamera> = OnceLock::new();
    CAM.get_or_init(CadCamera::default)
}

fn fallback_highlight() -> &'static HighlightState {
    static HL: OnceLock<HighlightState> = OnceLock::new();
    HL.get_or_init(HighlightState::default)
}

fn fallback_measure_state() -> &'static MeasureToolState {
    static MS: OnceLock<MeasureToolState> = OnceLock::new();
    MS.get_or_init(MeasureToolState::default)
}

/// Main ChipCutter desktop application state (`eframe` + `wgpu` + `egui_tiles`).
pub struct ChipCutterApp {
    pub(crate) egui_ctx: egui::Context,
    pub(crate) tab_manager: TabManager,
    pub(crate) tree: egui_tiles::Tree<WorkspacePane>,
    pub(crate) theme: AppTheme,
    pub(crate) viewport_renderer: Option<ViewportRenderer>,
    pub(crate) wgpu_render_state: Option<egui_wgpu::RenderState>,
    #[cfg(feature = "gpu-compute")]
    pub(crate) shared_gpu_ctx: Option<Arc<chip_sim::GpuSimContext>>,

    pub(crate) machines: Vec<chip_machines::MachineDefinition>,
    pub(crate) machine_library_session: chip_machines::MachineLibrarySession,
    pub(crate) post_profile_session: chip_post::PostProfileSession,
    pub(crate) tool_library_session: ToolLibrarySession,
    pub(crate) global_tool_catalog: chip_machines::GlobalToolCatalog,
    pub(crate) global_tools: ToolLibrary,

    pub(crate) modals: ModalStates,
    pub(crate) session: WorkspaceSession,
    pub(crate) global_logs: Vec<String>,
    pub(crate) backplot_staging: BackplotSessionState,
    pub(crate) self_test: Option<SelfTestConfig>,
    pub(crate) mcp: mcp_bridge::GuiMcpRuntime,
}

impl Drop for ChipCutterApp {
    fn drop(&mut self) {
        self.stop_embedded_mcp_server();
        // Drops every open `ProjectTab`, cancelling background workers and removing each tab's
        // temporary `.chipz` extraction directory (`TabSessionState::drop`).
        self.tab_manager.tabs.clear();
        self.tab_manager.active_tab_idx = None;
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

        let is_isolated = self_test.is_some() || cfg!(test);
        let machine_library_session = if is_isolated {
            chip_machines::MachineLibrarySession::in_memory(chip_machines::load_available_machines(
                None,
            ))
        } else {
            chip_machines::MachineLibrarySession::load(chip_machines::user_machines_dir(), None)
        };
        let post_profile_session = if is_isolated {
            chip_post::PostProfileSession::in_memory(chip_post::load_available_post_profiles(None))
        } else {
            chip_post::PostProfileSession::load(chip_post::user_post_profiles_dir(), None)
        };
        let machines = machine_library_session.machines().to_vec();
        let default_mid = prefs.default_machine_id.clone();
        let initial_machine = machines
            .iter()
            .find(|m| m.id.eq_ignore_ascii_case(&default_mid))
            .or_else(|| machines.first());
        let builtins = chip_machines::builtin_global_tool_ids();
        let empty_user_tools = ToolLibrary {
            schema_version: ToolLibrary::CURRENT_SCHEMA_VERSION,
            name: "User Global Tools".to_string(),
            tools: Vec::new(),
        };
        let tool_library_session = if is_isolated {
            ToolLibrarySession::in_memory(empty_user_tools, builtins)
        } else if let Some(path) = default_global_tool_library_path() {
            ToolLibrarySession::load_or_empty(path, builtins.clone())
                .unwrap_or_else(|_| ToolLibrarySession::in_memory(empty_user_tools, builtins))
        } else {
            ToolLibrarySession::in_memory(empty_user_tools, builtins)
        };
        let active_mid_str = initial_machine.map(|m| m.id.as_str());
        let global_tool_catalog = chip_machines::build_global_tool_catalog(
            Some(tool_library_session.library()),
            &machines,
            active_mid_str,
        );
        let global_tools = global_tool_catalog.library.clone();

        let wants_welcome_capture = self_test
            .as_ref()
            .is_some_and(|st| st.capture.modal == Some(CaptureModal::Welcome));

        let mut app = Self {
            egui_ctx: cc.egui_ctx.clone(),
            tab_manager: TabManager::new(),
            tree: create_workspace_tree_with_shares(prefs.layout_shares),
            theme: active_theme,
            viewport_renderer,
            wgpu_render_state,
            #[cfg(feature = "gpu-compute")]
            shared_gpu_ctx,
            machines,
            machine_library_session,
            post_profile_session,
            tool_library_session,
            global_tool_catalog,
            global_tools,
            modals: ModalStates::new(),
            session: WorkspaceSession {
                allow_close_without_prompt: false,
                suppress_prefs_save: false,
                last_window_title: String::new(),
                last_saved_prefs: prefs.clone(),
                prefs,
            },
            global_logs: vec![format!("ChipCutter v{APP_VERSION} initialized.")],
            backplot_staging: BackplotSessionState::new(
                #[cfg(feature = "gpu-compute")]
                None,
            ),
            self_test,
            mcp: mcp_bridge::GuiMcpRuntime::default(),
        };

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
                    // Bare zero-tab state: embedded Welcome View renders in CentralPanel.
                }
                StartupDemoMode::None => {
                    if app.self_test.is_some() && !wants_welcome_capture {
                        app.spawn_cam_torture_sample_load(true, cc.egui_ctx.clone());
                    }
                    // Otherwise stay at 0 tabs so the embedded main-window Welcome View displays.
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
                self.push_log(format!("Backplot open error: {err}"));
            }
            return;
        }
        if is_machine_file_path(path) {
            if let Err(err) = self.open_machine_file_tab(path) {
                self.push_log(format!(
                    "[MACHINES] Error opening '{}': {err}",
                    path.display()
                ));
            }
            return;
        }
        if is_post_file_path(path) {
            if let Err(err) = self.open_post_file_tab(path) {
                self.push_log(format!("[POST] Error opening '{}': {err}", path.display()));
            }
            return;
        }
        if is_tools_file_path(path) {
            if let Err(err) = self.open_tool_library_file_tab(path) {
                self.push_log(format!("[TOOLS] Error opening '{}': {err}", path.display()));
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
                    self.ensure_active_tab();
                    self.spawn_step_file_load(path.to_path_buf(), egui_ctx);
                } else {
                    self.record_recent_file(path);
                    self.modals
                        .mesh_import
                        .load_from_disk_path(path.to_path_buf());
                    self.modals.mesh_import.open = true;
                }
            } else {
                self.ensure_active_tab();
                self.spawn_step_file_load(path.to_path_buf(), egui_ctx);
            }
        }
    }

    /// Creates a headless [`ChipCutterApp`] starting in the zero-tab embedded Welcome View
    /// (`tabs.is_empty()`, `active_tab_idx == None`), matching real bare desktop startup.
    pub fn new_headless_welcome(egui_ctx: &egui::Context) -> Self {
        let prefs = UserPreferences::default();
        let active_theme = prefs.theme;
        let machines = chip_machines::load_available_machines(None);
        let machine_library_session =
            chip_machines::MachineLibrarySession::in_memory(machines.clone());
        let post_profile_session =
            chip_post::PostProfileSession::in_memory(chip_post::load_available_post_profiles(None));
        let tool_library_session = ToolLibrarySession::in_memory(
            ToolLibrary {
                schema_version: ToolLibrary::CURRENT_SCHEMA_VERSION,
                name: "User Global Tools".to_string(),
                tools: Vec::new(),
            },
            chip_machines::builtin_global_tool_ids(),
        );
        let global_tool_catalog = chip_machines::build_global_tool_catalog(
            Some(tool_library_session.library()),
            &machines,
            machines.first().map(|m| m.id.as_str()),
        );
        let global_tools = global_tool_catalog.library.clone();
        Self {
            egui_ctx: egui_ctx.clone(),
            tab_manager: TabManager::new(),
            tree: create_workspace_tree_with_shares(prefs.layout_shares),
            theme: active_theme,
            viewport_renderer: None,
            wgpu_render_state: None,
            #[cfg(feature = "gpu-compute")]
            shared_gpu_ctx: None,
            machines,
            machine_library_session,
            post_profile_session,
            tool_library_session,
            global_tool_catalog,
            global_tools,
            modals: ModalStates::new(),
            session: WorkspaceSession {
                allow_close_without_prompt: false,
                suppress_prefs_save: true,
                last_window_title: String::new(),
                last_saved_prefs: prefs.clone(),
                prefs,
            },
            global_logs: Vec::new(),
            backplot_staging: BackplotSessionState::new(
                #[cfg(feature = "gpu-compute")]
                None,
            ),
            self_test: None,
            mcp: mcp_bridge::GuiMcpRuntime::default(),
        }
    }

    /// Creates a headless [`ChipCutterApp`] instance with one initial blank `"Untitled Job"` tab
    /// open, preserving ergonomic compatibility with headless viewport and CAM pipeline tests.
    /// Use [`Self::new_headless_welcome`] to test bare zero-tab Welcome View startup.
    pub fn new_headless(egui_ctx: &egui::Context) -> Self {
        let mut app = Self::new_headless_welcome(egui_ctx);
        app.open_new_blank_tab("Untitled Job");
        app
    }

    /// Loads a project, CAD document, and toolpath cache into the active headless tab (creating
    /// one if currently in the Welcome View).
    pub fn install_headless_scene(
        &mut self,
        project: ProjectDocument,
        cad_doc: Arc<CadDocument>,
        cad_revision: u64,
        cache: ToolpathCache,
        active_setup_idx: usize,
    ) {
        self.ensure_active_tab();
        let has_builtin_fixtures = project
            .fixture_models()
            .any(|m| chip_project::is_builtin_asset_uri(&m.path));
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.assets.bump_revision_above(cad_revision);
            let picker = Arc::new(CadPicker::build(&cad_doc));
            let topo = Arc::new(TopologyGraph::build(&cad_doc));
            let primary_entry = project.primary_part_model();
            let applied_transform =
                primary_entry.map_or(chip_cad::ModelTransform::IDENTITY, |m| m.transform);
            let applied_unit_override = primary_entry.and_then(|m| m.unit_override);
            let state = LoadedModelState {
                raw_doc: Arc::clone(&cad_doc),
                applied_transform,
                applied_unit_override,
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
            tab.assets.clear_parts();
            tab.assets.insert_part(primary_id, state.clone());
            tab.assets.model = Some(state);
            if tab.doc_session.doc() != &project {
                tab.doc_session.replace_document(project);
            }
            tab.toolpath_cache = cache;
            tab.selection.active_setup_idx =
                active_setup_idx.min(tab.project().setups.len().saturating_sub(1));
            tab.selection.inspector_focus = InspectorFocus::Setup {
                setup_idx: tab.selection.active_setup_idx,
            };
            if has_builtin_fixtures {
                tab.reload_fixture_models_from_disk();
            }
            tab.workers.cached_frame_geo = None;
        }
        self.invalidate_viewport_for_tab_change();
        self.reset_and_fit_isometric_workspace_camera();
    }

    /// Installs a multi-part project and its per-model [`CadDocument`] map (`model_id -> doc`)
    /// directly into the active headless GUI tab.
    pub fn install_headless_multimodel_scene(
        &mut self,
        project: ProjectDocument,
        part_cads: std::collections::BTreeMap<String, CadDocument>,
        cad_revision: u64,
        cache: ToolpathCache,
        active_setup_idx: usize,
    ) {
        self.ensure_active_tab();
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.assets.bump_revision_above(cad_revision);
            tab.assets.clear_parts();
            let mut first_state: Option<LoadedModelState> = None;
            for (model_id, doc) in &part_cads {
                let doc_arc = Arc::new(doc.clone());
                let picker = Arc::new(CadPicker::build(&doc_arc));
                let topo = Arc::new(TopologyGraph::build(&doc_arc));
                let entry = project.models.iter().find(|m| m.id == *model_id);
                let applied_transform =
                    entry.map_or(chip_cad::ModelTransform::IDENTITY, |m| m.transform);
                let applied_unit_override = entry.and_then(|m| m.unit_override);
                let state = LoadedModelState {
                    raw_doc: Arc::clone(&doc_arc),
                    applied_transform,
                    applied_unit_override,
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
                tab.assets.insert_part(model_id.clone(), state);
            }
            tab.assets.model = first_state;
            if tab.doc_session.doc() != &project {
                tab.doc_session.replace_document(project);
            }
            tab.toolpath_cache = cache;
            tab.selection.active_setup_idx =
                active_setup_idx.min(tab.project().setups.len().saturating_sub(1));
            tab.selection.inspector_focus = InspectorFocus::Setup {
                setup_idx: tab.selection.active_setup_idx,
            };
            tab.assets.sync_active_setup_composed_model(
                tab.doc_session.doc(),
                tab.selection.active_setup_idx,
            );
            // Pin composed CAD & cache entry revision to `cad_revision` (matching
            // `install_headless_scene`) so `tab.effective_cad_arc()` aligns with
            // `tab.toolpath_cache` keyed by `cad_revision`.
            if let Some(model) = tab.assets.model.as_mut() {
                model.revision = cad_revision;
            }
            if let Some(setup_id) = tab
                .doc_session
                .doc()
                .setups
                .get(tab.selection.active_setup_idx)
                .map(|s| s.id.clone())
                && let Some(cached) = tab.assets.composed_setup_cache.get_mut(&setup_id)
            {
                cached.revision = cad_revision;
            }
            let docs_map = tab.assets.part_cad_docs(tab.doc_session.doc());
            tab.sim_panel
                .set_part_cads((!docs_map.is_empty()).then_some(docs_map.clone()));
            tab.workers
                .dispatcher
                .set_part_cads((!docs_map.is_empty()).then_some(docs_map));
            tab.workers.cached_frame_geo = None;
        }
        self.invalidate_viewport_for_tab_change();
        self.reset_and_fit_isometric_workspace_camera();
    }

    /// Installs a completed simulation result and optional GPU compute context into the active tab.
    #[cfg(feature = "gpu-compute")]
    pub fn install_headless_simulation(
        &mut self,
        setup_idx: usize,
        sim_result: Arc<chip_sim::SetupSimulationResult>,
        gpu_ctx: Option<Arc<chip_sim::GpuSimContext>>,
    ) {
        self.shared_gpu_ctx = gpu_ctx.clone();
        let tab = self.ensure_active_tab_mut();
        tab.sim_panel.set_gpu_context(gpu_ctx);
        tab.sim_panel.install_headless_result(setup_idx, sim_result);
        let _ = tab
            .sim_panel
            .resolve_viewport_visuals_sync(tab.doc_session.doc(), setup_idx);
    }

    /// Read-only access to the active tab's 3D viewport camera for programmatic navigation tests.
    pub fn camera(&self) -> &CadCamera {
        match self.tab_manager.active_tab() {
            Some(t) => &t.camera,
            None => fallback_camera(),
        }
    }

    /// Mutable access to the active tab's 3D viewport camera for programmatic navigation tests.
    pub fn camera_mut(&mut self) -> &mut CadCamera {
        &mut self.ensure_active_tab_mut().camera
    }

    /// Read-only access to the active tab's [`HighlightState`].
    pub fn highlight(&self) -> &HighlightState {
        match self.tab_manager.active_tab() {
            Some(t) => &t.highlight,
            None => fallback_highlight(),
        }
    }

    /// Returns the active tab's primary CAD document and its revision counter.
    pub fn effective_cad_doc_and_rev(&self) -> Option<(&CadDocument, u64)> {
        self.tab_manager.active_tab().and_then(|t| {
            t.assets
                .model
                .as_ref()
                .map(|m| (m.doc.as_ref(), m.revision))
        })
    }

    /// Returns the active project's display unit (or default user preference unit when no tab is open).
    pub fn display_unit(&self) -> chip_math::DisplayUnit {
        self.tab_manager
            .active_tab()
            .map_or(self.session.prefs.default_units, |t| {
                t.project().display_units
            })
    }

    /// Read-only access to the active [`ProjectDocument`] (falling back to the most recent open
    /// CAM project tab when a Backplot/Machine/Post tab is focused, or an empty fallback in Welcome View).
    pub fn project(&self) -> &ProjectDocument {
        if let Some(t) = self.tab_manager.active_tab() {
            t.project()
        } else if let Some(t) = self.tab_manager.iter_project_tabs().last() {
            t.project()
        } else {
            fallback_empty_project()
        }
    }

    /// Returns whether the active tab has unsaved edits relative to its last save/open point.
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

    /// Records a project rename edit into Undo history on the active tab for headless testing.
    pub fn record_project_rename_edit(&mut self, description: &str, new_name: String) {
        let _ = self
            .ensure_active_tab_mut()
            .rename_project_with_label(description, new_name);
    }

    /// Requests closing the desktop application, activating the unsaved-changes prompt if any tab is dirty.
    pub fn trigger_app_close(&mut self, ctx: &egui::Context) {
        self.request_app_close(ctx);
    }

    /// Confirms discarding unsaved changes so subsequent close checks proceed without prompting.
    pub fn confirm_discard_on_close(&mut self) {
        self.session.allow_close_without_prompt = true;
    }

    /// Saves the active project tab to `path` on disk and clears its unsaved-changes guard on success.
    pub fn save_project_file(&mut self, path: &Path) {
        self.save_project_to_disk(path);
    }

    /// Loads a `.chip.toml` project file from disk (into a new tab or focusing an already-open tab).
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

    /// Polls background model-load jobs until the active tab is idle or `timeout` elapses.
    pub fn wait_for_model_load_settled(
        &mut self,
        ctx: &egui::Context,
        timeout: std::time::Duration,
    ) -> bool {
        let deadline = Instant::now() + timeout;
        while self
            .tab_manager
            .active_tab()
            .is_some_and(|t| t.workers.loading_in_flight)
            && Instant::now() < deadline
        {
            self.poll_background_jobs(ctx);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        self.poll_background_jobs(ctx);
        !self
            .tab_manager
            .active_tab()
            .is_some_and(|t| t.workers.loading_in_flight)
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

    /// Processes global keyboard shortcuts (such as `Escape`, `M`, `Ctrl+T`, `Ctrl+W`) for the current egui frame.
    pub fn process_global_shortcuts(&mut self, ctx: &egui::Context) {
        self.handle_global_shortcuts(ctx);
    }

    /// Applies a measured WCS Z coordinate to the focused operation's Bottom Height with atomic Undo.
    pub fn apply_measured_bottom_z(&mut self, z_wcs: f64) {
        self.apply_measure_bottom_z_to_focused_op(z_wcs);
    }

    /// Invokes document-level Undo on the active tab.
    pub fn undo(&mut self) {
        self.perform_undo();
    }

    /// Returns the active tab's inspector focus.
    pub fn inspector_focus(&self) -> InspectorFocus {
        self.tab_manager
            .active_tab()
            .map_or(InspectorFocus::Setup { setup_idx: 0 }, |t| {
                t.selection.inspector_focus
            })
    }

    /// Returns the active tab's viewport pick mode.
    pub fn pick_mode(&self) -> ViewportPickMode {
        self.tab_manager
            .active_tab()
            .map_or(ViewportPickMode::InspectEntity, |t| t.selection.pick_mode)
    }

    /// Read-only access to the active tab's viewport measurement tool state.
    pub fn measure_state(&self) -> &MeasureToolState {
        match self.tab_manager.active_tab() {
            Some(t) => &t.selection.measure_state,
            None => fallback_measure_state(),
        }
    }

    /// Mutable access to the active tab's viewport measurement tool state.
    pub fn measure_state_mut(&mut self) -> &mut MeasureToolState {
        &mut self.ensure_active_tab_mut().selection.measure_state
    }

    /// Sets the active viewport pick mode and cutting/keep-out pick target for headless picking tests.
    pub fn set_headless_pick_state(
        &mut self,
        pick_mode: ViewportPickMode,
        pick_target: GeometryPickTarget,
    ) {
        let tab = self.ensure_active_tab_mut();
        tab.selection.pick_mode = pick_mode;
        tab.selection.geometry_pick_target = pick_target;
    }

    /// Casts a viewport picking ray using the active pick filter, dispatches the resulting CAD pick
    /// through [`Self::handle_viewport_pick_click`], and synchronizes viewport state.
    pub fn pick_viewport_ray_click(
        &mut self,
        ray: &chip_math::Ray3,
        mm_per_px: f64,
    ) -> Option<chip_cad::PickTarget> {
        let filter = self.effective_pick_filter();
        let picked = self.tab_manager.active_tab().and_then(|tab| {
            tab.assets.model.as_ref().and_then(|m| {
                let pick_ray = tab.highlight.world_ray_to_cad_model_space(ray);
                m.picker
                    .pick(&m.doc, &pick_ray, mm_per_px, filter)
                    .map(|h| h.target)
            })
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

    pub(crate) fn load_sample_project(&mut self, id: SampleId, ctx: &egui::Context) {
        match id {
            SampleId::RevisionDemoV1 => {
                self.spawn_revision_demo_load(false, ctx.clone());
            }
            SampleId::TutorialReloadV2 => {
                self.spawn_revision_demo_load(true, ctx.clone());
            }
            SampleId::MachinedPlate | SampleId::MultiFeatureBracketTilted => {
                self.spawn_catalog_sample_load(id, false, ctx.clone());
            }
            _ => match id.spec().asset_kind {
                chip_demos::SampleAssetKind::None
                | chip_demos::SampleAssetKind::Dxf
                | chip_demos::SampleAssetKind::Svg => {
                    self.load_catalog_pure2d_demo(id, ctx);
                }
                chip_demos::SampleAssetKind::Step
                | chip_demos::SampleAssetKind::Stl
                | chip_demos::SampleAssetKind::Obj
                | chip_demos::SampleAssetKind::ThreeMf => {
                    self.spawn_catalog_sample_load(id, true, ctx.clone());
                }
            },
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
        if let Some(tab) = self.tab_manager.active_tab() {
            self.session.prefs.mouse_preset = tab.camera.mouse_preset;
            self.session.prefs.orbit_mode = tab.camera.orbit_mode;
            self.session.prefs.orthographic = tab.camera.projection.is_orthographic();
            self.session.prefs.show_toolpaths = tab.highlight.show_toolpaths;
            self.session.prefs.show_rapids = tab.highlight.show_rapids;
            self.session.prefs.show_stock = tab.highlight.show_stock;
            self.session.prefs.show_fixtures = tab.highlight.show_fixtures;
            self.session.prefs.ghost_part = tab.highlight.ghost_part;
            self.session.prefs.sim_engine = tab.sim_panel.engine;
            self.session.prefs.sim_resolution = tab.sim_panel.resolution;
            self.session.prefs.sim_backend = tab.sim_panel.backend_choice;
            self.session.prefs.sim_mesh_skinning = tab.sim_panel.mesh_skinning;
        }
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
        self.session.prefs.theme = theme;
        for tab in self.tab_manager.iter_project_tabs_mut() {
            tab.highlight.theme = theme;
        }
        apply_theme(ctx, theme);
        ctx.request_repaint();
    }

    pub(crate) fn active_project_dir(&self) -> Option<&Path> {
        self.tab_manager
            .active_tab()
            .and_then(ProjectTab::active_project_dir)
    }

    pub(crate) fn virtual_project_file_path(&self) -> Option<PathBuf> {
        self.tab_manager
            .active_tab()
            .and_then(ProjectTab::virtual_project_file_path)
    }

    pub(crate) fn clear_bundle_extract_dir(&mut self) {
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.clear_bundle_extract_dir();
        }
    }

    pub(crate) fn refresh_dependent_expressions(&mut self) {
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.refresh_dependent_expressions();
        }
    }

    pub(crate) fn has_geometry(&self) -> bool {
        self.tab_manager
            .active_tab()
            .is_some_and(ProjectTab::has_geometry)
    }

    /// Returns `(Arc<CadDocument>, cad_revision)` for either the active tab's 3D model or Pure-2D (`empty_cad`).
    pub(crate) fn effective_cad_arc(&self) -> Option<(Arc<CadDocument>, u64)> {
        self.tab_manager
            .active_tab()
            .and_then(ProjectTab::effective_cad_arc)
    }

    pub(crate) fn fit_scene_to_viewport(&mut self) {
        if self.tab_manager.active_backplot_tab().is_some() {
            self.fit_active_backplot_camera();
            return;
        }
        let bounds = self.compute_active_workspace_bounds_world();
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            if let Some(b) = bounds {
                tab.camera.fit_aabb(&b);
            } else if let Some(m) = &tab.assets.model
                && m.doc.aabb_mm.is_valid()
            {
                tab.camera.fit_aabb(&m.doc.aabb_mm);
            }
        }
    }

    pub(crate) fn ensure_frame_geo_cached(&mut self) -> Arc<CachedFrameGeo> {
        let auto_rot = self.session.prefs.auto_rotate_indexed_op;
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.ensure_frame_geo_cached(auto_rot)
        } else {
            Arc::new(CachedFrameGeo {
                sig: 0,
                resolved_setup: None,
                resolved_fixtures: Vec::new(),
                fixture_mesh_arcs: Vec::new(),
                fixture_plate_overlays: Vec::new(),
                sketch_arcs: Vec::new(),
                focused_extracted: None,
            })
        }
    }

    pub(crate) fn active_resolved_setup(&mut self) -> Option<Result<ResolvedSetup, String>> {
        self.ensure_frame_geo_cached().resolved_setup.clone()
    }

    pub(crate) fn align_camera_to_active_setup(&mut self) {
        if let Some(Ok(rs)) = self.active_resolved_setup()
            && let Some(tab) = self.tab_manager.active_tab_mut()
        {
            tab.camera
                .align_to_setup_top(&rs.frame, &rs.stock.aabb_wcs());
        }
    }

    pub(crate) fn align_camera_to_sketch(&mut self, sketch_idx: usize) {
        let Some(Ok(rs)) = self.active_resolved_setup() else {
            return;
        };
        let Some(tab) = self.tab_manager.active_tab_mut() else {
            return;
        };
        let Some(sk) = tab.project().sketches.get(sketch_idx) else {
            return;
        };
        let wf = if let Some(m) = &tab.assets.model {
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
        tab.camera.align_to_sketch_plane(&wf, &bounds_2d);
    }

    pub(crate) fn create_new_setup_xy_sketch(&mut self) {
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.create_new_setup_xy_sketch(Some(&self.global_tools));
        }
    }

    pub(crate) fn trigger_simulation_for_tab_id(
        &mut self,
        tab_id: TabId,
        egui_ctx: &egui::Context,
    ) {
        let Some(tab) = self.tab_manager.tab_by_id_mut(tab_id) else {
            return;
        };
        tab.assets.sync_active_setup_composed_model(
            tab.doc_session.doc(),
            tab.selection.active_setup_idx,
        );
        let Some((cad_doc, cad_rev)) = tab.effective_cad_arc() else {
            tab.logs
                .push("Cannot simulate: load a STEP model or 2D Sketch first.".to_string());
            return;
        };
        let part_cads = tab.assets.part_cad_docs(tab.doc_session.doc());
        tab.sim_panel
            .set_part_cads((!part_cads.is_empty()).then_some(part_cads));
        let proj_dir = tab
            .session
            .project_file_path
            .as_deref()
            .and_then(Path::parent)
            .or(tab.session.bundle_extract_dir.as_deref());
        tab.sim_panel.trigger_simulation(SimTriggerArgs {
            project: tab.doc_session.doc(),
            setup_idx: tab.selection.active_setup_idx,
            cad_doc,
            cad_revision: cad_rev,
            cache: &tab.toolpath_cache,
            project_dir: proj_dir,
            preloaded_fixture_models: Some(&tab.assets.fixture_models),
            egui_ctx: egui_ctx.clone(),
            logs: &mut tab.logs,
        });
    }

    pub(crate) fn trigger_active_setup_simulation(&mut self, egui_ctx: &egui::Context) {
        if let Some(tab_id) = self.tab_manager.active_tab_id() {
            self.trigger_simulation_for_tab_id(tab_id, egui_ctx);
        }
    }

    pub(crate) fn jump_to_sim_diagnostic(&mut self, diag: &SimDiagnostic) {
        if self.tab_manager.active_backplot_tab().is_some() {
            self.jump_to_backplot_diagnostic(diag);
            return;
        }
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.sim_panel.jump_to_time(diag.timeline_time_sec);
        }
        focus_workspace_pane(&mut self.tree, WorkspacePane::SimulationTimeline);
        if let Some(Ok(rs)) = self.active_resolved_setup()
            && let Some(tab) = self.tab_manager.active_tab_mut()
        {
            tab.camera.target_mm = rs.frame.local_to_world_point(diag.location_wcs);
        }
    }

    pub(crate) fn trigger_generate_dirty(
        &mut self,
        only_setup_idx: Option<usize>,
        only_op_id: Option<&str>,
    ) {
        let machine_z = self.active_machine().map(|m| m.travel_mm.z_mm);
        let Some(tab) = self.tab_manager.active_tab_mut() else {
            return;
        };
        tab.assets.sync_active_setup_composed_model(
            tab.doc_session.doc(),
            tab.selection.active_setup_idx,
        );
        let Some((cad_doc, cad_rev)) = tab.effective_cad_arc() else {
            tab.logs.push(
                "Cannot generate toolpaths: load a STEP model or 2D Sketch first.".to_string(),
            );
            return;
        };
        let fix_docs: std::collections::BTreeMap<String, Arc<CadDocument>> = tab
            .assets
            .fixture_models
            .iter()
            .map(|(k, v)| (k.clone(), Arc::clone(v)))
            .collect();
        tab.workers
            .dispatcher
            .set_workholding_context(fix_docs, machine_z);
        let part_cads = tab.assets.part_cad_docs(tab.doc_session.doc());
        tab.workers
            .dispatcher
            .set_part_cads((!part_cads.is_empty()).then_some(part_cads));
        let spawned = tab.doc_session.dispatch_operations(
            &mut tab.workers.dispatcher,
            cad_doc,
            cad_rev,
            &tab.toolpath_cache,
            only_setup_idx,
            only_op_id,
        );
        if spawned > 0 {
            tab.logs.push(format!(
                "Dispatched {spawned} operation(s) onto background rayon pool..."
            ));
        } else {
            tab.logs
                .push("All enabled operations are already up-to-date (Clean).".to_string());
        }
    }

    pub(crate) fn active_machine(&self) -> Option<&chip_machines::MachineDefinition> {
        let mid = self
            .tab_manager
            .active_tab()
            .map_or(self.session.prefs.default_machine_id.as_str(), |t| {
                t.project().effective_machine_id()
            });
        self.machines
            .iter()
            .find(|m| m.id.eq_ignore_ascii_case(mid))
            .or_else(|| self.machines.first())
    }

    pub(crate) fn sync_active_machine_tools(&mut self) {
        let active_mid = self.tab_manager.active_tab().map_or_else(
            || self.session.prefs.default_machine_id.clone(),
            |t| t.project().effective_machine_id().to_string(),
        );
        self.global_tool_catalog = chip_machines::build_global_tool_catalog(
            Some(self.tool_library_session.library()),
            &self.machines,
            Some(&active_mid),
        );
        self.global_tools = self.global_tool_catalog.library.clone();
    }

    /// Executes a typed [`ToolLibraryCommand`] against the app's global tool library session and
    /// rebuilds `global_tool_catalog` / `global_tools` automatically.
    pub fn execute_tool_library_command(
        &mut self,
        cmd: ToolLibraryCommand,
    ) -> Result<ToolLibraryOutcome, ToolLibraryError> {
        let out = self.tool_library_session.execute(cmd)?;
        self.sync_active_machine_tools();
        Ok(out)
    }

    /// Executes a typed [`chip_machines::MachineLibraryCommand`] against the app's machine library
    /// session, syncing `self.machines` and rebuilding `global_tool_catalog`.
    pub fn execute_machine_library_command(
        &mut self,
        cmd: chip_machines::MachineLibraryCommand,
    ) -> Result<chip_machines::MachineLibraryOutcome, chip_machines::MachineLibraryError> {
        let out = self.machine_library_session.execute(cmd)?;
        self.machines = self.machine_library_session.machines().to_vec();
        self.sync_active_machine_tools();
        Ok(out)
    }

    /// Executes a typed [`chip_post::PostProfileCommand`] against the app's post profile session
    /// and updates the active tab's G-code preview panel profile roster.
    pub fn execute_post_profile_command(
        &mut self,
        cmd: chip_post::PostProfileCommand,
    ) -> Result<chip_post::PostProfileOutcome, chip_post::PostProfileError> {
        let out = self.post_profile_session.execute(cmd)?;
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            *tab.gcode_panel.available_profiles_mut() =
                self.post_profile_session.profiles().to_vec();
            tab.gcode_panel.invalidate_preview();
        }
        Ok(out)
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
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.reload_fixture_models_from_disk();
        }
    }

    /// Removes `project.models[model_idx]` with atomic Undo on the active tab, clearing loaded CAD
    /// or fixture state and marking operations Dirty cleanly.
    pub(crate) fn remove_project_model(&mut self, model_idx: usize) {
        let Some(tab) = self.tab_manager.active_tab_mut() else {
            return;
        };
        if model_idx >= tab.project().models.len() {
            return;
        }
        let is_primary = tab.project().primary_part_model_index() == Some(model_idx);
        let removed_entry = tab.project().models[model_idx].clone();
        if tab
            .execute_command(chip_project::ProjectCommand::RemoveModel {
                model_id: removed_entry.id.clone(),
            })
            .is_err()
        {
            return;
        }
        if removed_entry.role.is_part() {
            tab.assets.remove_part(&removed_entry.id);
            if tab.assets.part_cads.is_empty() {
                tab.assets.model = None;
            } else {
                tab.assets.sync_active_setup_composed_model(
                    tab.doc_session.doc(),
                    tab.selection.active_setup_idx,
                );
            }
            if is_primary || tab.assets.model.is_none() {
                tab.highlight.hovered = None;
                tab.highlight.selected = None;
            }
        }
        if removed_entry.role.is_fixture() {
            tab.reload_fixture_models_from_disk();
        }
        tab.sim_panel.cancel_in_flight();
        tab.sim_panel.active_result = None;
        tab.gcode_panel.invalidate_preview();
        tab.workers.boundary_preview_cache.clear();
        tab.workers.cached_frame_geo = None;
        if matches!(
            tab.selection.inspector_focus,
            InspectorFocus::Model { .. } | InspectorFocus::CadEntity
        ) {
            tab.selection.inspector_focus = InspectorFocus::Setup {
                setup_idx: tab
                    .selection
                    .active_setup_idx
                    .min(tab.project().setups.len().saturating_sub(1)),
            };
        }
        tab.logs
            .push(format!("Removed model '{}'.", removed_entry.path));
    }

    pub(crate) fn import_fixture_model_dialog(&mut self, setup_idx: usize) {
        let Some(tab) = self.tab_manager.active_tab_mut() else {
            return;
        };
        if setup_idx >= tab.project().setups.len() {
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
                tab.logs.push(format!(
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
                tab.logs.push(format!(
                    "ERROR parsing fixture model '{}': {err}",
                    path.display()
                ));
                return;
            }
        };
        let rel_path = portable_model_path(tab.session.project_file_path.as_deref(), &path);
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Fixture")
            .to_string();

        let mut m_num = tab.project().models.len() + 1;
        let model_id = loop {
            let cand = format!("fixture_model_{m_num}");
            if tab.project().model_by_id(&cand).is_none() {
                break cand;
            }
            m_num += 1;
        };
        let mut f_num = tab.project().setups[setup_idx].fixtures.len() + 1;
        let fix_id = loop {
            let cand = format!("imported_{f_num}");
            if !tab.project().setups[setup_idx]
                .fixtures
                .iter()
                .any(|f| f.id == cand)
            {
                break cand;
            }
            f_num += 1;
        };

        match tab.add_fixture(
            setup_idx,
            FixtureBody::default_imported_model(fix_id, stem.clone(), model_id.clone()),
            Some(ModelEntry::new_fixture(model_id.clone(), rel_path, sha)),
            "Import 3D Fixture Model",
        ) {
            Ok(chip_project::CommandOutcome::FixtureAdded { fixture_idx, .. }) => {
                tab.selection.selected_fixture_idx = Some(fixture_idx);
                tab.highlight.show_fixtures = true;
                tab.assets
                    .fixture_models
                    .insert(model_id, Arc::new(cad_doc));
                tab.assets.fixture_models_revision = tab.assets.alloc_revision();
                tab.workers.cached_frame_geo = None;
                tab.logs
                    .push(format!("Imported 3D fixture model '{stem}'."));
            }
            Ok(_) => {}
            Err(err) => {
                tab.logs
                    .push(format!("ERROR importing fixture model '{stem}': {err}"));
            }
        }
    }

    pub(crate) fn sync_loaded_model_transform(&mut self) -> bool {
        self.tab_manager
            .active_tab_mut()
            .is_some_and(ProjectTab::sync_loaded_model_transform)
    }

    /// Re-parses the active tab's primary triangle mesh on a background `rayon` worker whenever
    /// `ModelEntry::unit_override` changes.
    pub(crate) fn reload_active_mesh_unit_override(&mut self, egui_ctx: &egui::Context) -> bool {
        let (source_name, raw_bytes, source_path, desired_unit) = {
            let Some(tab) = self.tab_manager.active_tab() else {
                return false;
            };
            let Some(entry) = tab.project().primary_part_model() else {
                return false;
            };
            let desired_unit = entry.unit_override;
            let Some(loaded) = &tab.assets.model else {
                return false;
            };
            if loaded.doc.meshes.is_empty() && !is_mesh_path(Path::new(&entry.path)) {
                return false;
            }
            (
                loaded.doc.source_name.clone(),
                loaded.raw_step_bytes.clone(),
                loaded.source_path.clone(),
                desired_unit,
            )
        };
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
        let needs_reload = self.tab_manager.active_tab().is_some_and(|tab| {
            if tab.workers.loading_in_flight {
                return false;
            }
            let Some(desired_unit) = tab.project().primary_part_model().map(|m| m.unit_override)
            else {
                return false;
            };
            tab.assets.model.as_ref().is_some_and(|m| {
                !m.doc.meshes.is_empty() && m.applied_unit_override != desired_unit
            })
        });
        if !needs_reload {
            return false;
        }
        self.reload_active_mesh_unit_override(egui_ctx)
    }

    pub fn is_project_dirty(&self) -> bool {
        self.tab_manager
            .active_workspace_tab()
            .is_some_and(WorkspaceTab::is_dirty)
    }

    pub(crate) fn should_intercept_close(&self) -> bool {
        self.tab_manager.any_dirty()
            && !self.session.allow_close_without_prompt
            && self.self_test.is_none()
    }

    pub(crate) fn request_app_close(&mut self, ctx: &egui::Context) {
        self.begin_quit_close_flow(ctx);
    }

    pub(crate) fn handle_viewport_close_guard(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) && self.should_intercept_close() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.begin_quit_close_flow(ctx);
        }
    }

    pub(crate) fn perform_undo(&mut self) {
        if let Some(mt) = self.tab_manager.active_machine_tab_mut() {
            if let Some(lbl) = mt.undo() {
                mt.status_banner = Some((false, format!("Undo: {lbl}")));
            }
            return;
        }
        if let Some(pt) = self.tab_manager.active_post_tab_mut() {
            if let Some(lbl) = pt.undo() {
                pt.status_banner = Some((false, format!("Undo: {lbl}")));
            }
            return;
        }
        if let Some(tl) = self.tab_manager.active_tool_library_tab_mut() {
            let is_global = tl.source == ToolLibrarySourceKind::GlobalUserTools;
            if let Some(lbl) = tl.undo() {
                tl.editor.status_banner = Some(format!("Undo: {lbl}"));
                if is_global {
                    self.sync_global_tools_from_active_tab();
                }
            }
            return;
        }
        let undone_label = if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.doc_session.undo()
        } else {
            None
        };
        if let Some(lbl) = undone_label {
            self.sync_active_machine_tools();
            self.sync_loaded_model_transform();
            if let Some(tab) = self.tab_manager.active_tab_mut() {
                tab.assets.invalidate_composed_cache();
                tab.assets.sync_active_setup_composed_model(
                    tab.doc_session.doc(),
                    tab.selection.active_setup_idx,
                );
                if let Some((_, cad_rev)) = tab.effective_cad_arc() {
                    tab.workers
                        .dispatcher
                        .cancel_stale_jobs(tab.doc_session.doc(), cad_rev);
                    let inflight = tab.workers.dispatcher.in_flight_ids();
                    tab.doc_session.reconcile_runtime_statuses(
                        &tab.toolpath_cache,
                        cad_rev,
                        &inflight,
                    );
                }
                tab.workers.cached_frame_geo = None;
                tab.logs.push(format!("Undo: {lbl}"));
            }
        }
    }

    pub(crate) fn perform_redo(&mut self) {
        if let Some(mt) = self.tab_manager.active_machine_tab_mut() {
            if let Some(lbl) = mt.redo() {
                mt.status_banner = Some((false, format!("Redo: {lbl}")));
            }
            return;
        }
        if let Some(pt) = self.tab_manager.active_post_tab_mut() {
            if let Some(lbl) = pt.redo() {
                pt.status_banner = Some((false, format!("Redo: {lbl}")));
            }
            return;
        }
        if let Some(tl) = self.tab_manager.active_tool_library_tab_mut() {
            let is_global = tl.source == ToolLibrarySourceKind::GlobalUserTools;
            if let Some(lbl) = tl.redo() {
                tl.editor.status_banner = Some(format!("Redo: {lbl}"));
                if is_global {
                    self.sync_global_tools_from_active_tab();
                }
            }
            return;
        }
        let redone_label = if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.doc_session.redo()
        } else {
            None
        };
        if let Some(lbl) = redone_label {
            self.sync_active_machine_tools();
            self.sync_loaded_model_transform();
            if let Some(tab) = self.tab_manager.active_tab_mut() {
                tab.assets.invalidate_composed_cache();
                tab.assets.sync_active_setup_composed_model(
                    tab.doc_session.doc(),
                    tab.selection.active_setup_idx,
                );
                if let Some((_, cad_rev)) = tab.effective_cad_arc() {
                    tab.workers
                        .dispatcher
                        .cancel_stale_jobs(tab.doc_session.doc(), cad_rev);
                    let inflight = tab.workers.dispatcher.in_flight_ids();
                    tab.doc_session.reconcile_runtime_statuses(
                        &tab.toolpath_cache,
                        cad_rev,
                        &inflight,
                    );
                }
                tab.workers.cached_frame_geo = None;
                tab.logs.push(format!("Redo: {lbl}"));
            }
        }
    }

    /// Renders either the embedded zero-tab Welcome View, a first-class Machine/Post document
    /// editor tab, or the tiled CAM workspace inside `egui::CentralPanel`.
    pub(crate) fn draw_central_workspace(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let tok = ThemeTokens::for_theme(self.theme);
        match self.tab_manager.active_tab_kind() {
            None => {
                let mut welcome_action = None;
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE.fill(tok.app_bg))
                    .show(ui, |ui| {
                        welcome_action = show_welcome_view(ui, &mut self.session.prefs);
                    });
                if let Some(act) = welcome_action {
                    self.handle_welcome_action(act, ctx);
                }
            }
            Some(TabKind::MachineDefinition) => {
                self.draw_machine_editor_central_panel(ui, ctx);
            }
            Some(TabKind::PostProfile) => {
                self.draw_post_editor_central_panel(ui, ctx);
            }
            Some(TabKind::ToolLibrary) => {
                self.draw_tool_library_central_panel(ui, ctx);
            }
            Some(TabKind::GCodeBackplot) => {
                self.draw_backplot_central_panel(ui, ctx);
            }
            Some(TabKind::CamProject) => {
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
            }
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
        if !self.tab_manager.is_welcome_view() {
            self.sync_loaded_model_unit_override(&ctx);
            self.sync_loaded_model_transform();
            if let Some(tab) = self.tab_manager.active_tab_mut() {
                if tab.assets.sync_active_setup_composed_model(
                    tab.doc_session.doc(),
                    tab.selection.active_setup_idx,
                ) {
                    tab.workers.cached_frame_geo = None;
                }
                tab.sim_panel.update_playback_and_shortcuts(&ctx);
            } else if let Some(bp_tab) = self.tab_manager.active_backplot_tab_mut() {
                let prev_t = bp_tab.session.sim_panel.current_time_sec;
                bp_tab.session.sim_panel.update_playback_and_shortcuts(&ctx);
                if bp_tab.session.sim_panel.is_playing
                    || (bp_tab.session.sim_panel.current_time_sec - prev_t).abs() > 1e-9
                {
                    bp_tab.session.sync_active_line_from_scrubber();
                }
            }
            self.sync_reach_heatmap_worker(&ctx);
            self.sync_viewport_scene_state();
        }
        self.draw_top_bars(ui);
        self.draw_bottom_status_bar(ui);
        self.show_primary_modals(&ctx);
        self.draw_central_workspace(ui, &ctx);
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
    use chip_cam::{OperationKind, WorkOffsetSlot};
    use chip_project::ProjectCommand;

    use super::ChipCutterApp;
    use crate::panels::{InspectorFocus, command_palette::CommandId};

    #[test]
    fn active_setup_receives_top_bar_operations_and_undo_restores() {
        let ctx = egui::Context::default();
        let mut app = ChipCutterApp::new_headless_for_test(&ctx);
        {
            let tab = app.active_tab_mut().unwrap();
            tab.execute_command(ProjectCommand::AddSetup {
                name: Some("Setup 2 — Flip Op".to_string()),
                work_offset: Some(WorkOffsetSlot::G55),
                explicit_id: None,
                post_profile: None,
                post_profile_file: None,
            })
            .unwrap();
            tab.selection.active_setup_idx = 1;
        }

        app.add_standard_operation(OperationKind::Contour2D);
        assert_eq!(app.project().setups[0].operations.len(), 0);
        assert_eq!(app.project().setups[1].operations.len(), 1);
        assert_eq!(
            app.inspector_focus(),
            InspectorFocus::Operation {
                setup_idx: 1,
                op_idx: 0
            }
        );

        app.create_new_adaptive_operation();
        assert_eq!(app.project().setups[1].operations.len(), 2);
        assert!(app.project().setups[1].operations[1].is_adaptive_2d());

        app.perform_undo();
        assert_eq!(app.project().setups[1].operations.len(), 1);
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
                    .eq_ignore_ascii_case(app.project().effective_machine_id())
            })
            .map(|m| m.id.clone());
        if let Some(mid) = other_mid {
            app.request_machine_switch(mid.clone(), false);
            assert!(!app.modals.machine_tool_swap.open);
            assert_eq!(app.project().effective_machine_id(), mid);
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

        // Click "Edit" menu and verify Project Properties, Tool Library submenu, and Application Settings.
        for (item_label, check_opened) in [
            (
                "Project Properties...",
                (|a: &ChipCutterApp| a.modals.project_properties.open)
                    as fn(&ChipCutterApp) -> bool,
            ),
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
        // Verify Edit -> Tool Library submenu renders and opens a [T] document tab
        {
            let bar_texts = run_menu(&mut app, Vec::new(), &mut time);
            let edit_pos = bar_texts
                .iter()
                .find(|(t, _)| t == "Edit")
                .expect("Edit menu must render")
                .1
                .center();
            let _ = run_menu(&mut app, click_at(edit_pos), &mut time);
            let menu_texts = run_menu(&mut app, Vec::new(), &mut time);
            assert!(
                menu_texts.iter().any(|(t, _)| t == "Tool Library"),
                "Edit menu must expose 'Tool Library' submenu"
            );
        }

        // Command Palette action also opens Project Properties.
        app.modals.project_properties.open = false;
        app.execute_palette_command(CommandId::OpenProjectProperties, &ctx);
        assert!(app.modals.project_properties.open);
    }
}
