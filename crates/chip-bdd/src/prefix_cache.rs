//! Per-backend pure-data `Given`-prefix state snapshot caching (`PrefixSnapshot` & `PrefixCache`).
//!
//! Eliminates repeated `Given` setup work (procedural B-Rep STEP tessellation, setup/operation
//! composition, baseline toolpath generation, and standalone Undo/Redo `When`-as-`Given` setup)
//! while preserving strict safety invariants:
//!
//! 1. **Per-backend isolation:** `in-process`, `cli`, `gui`, and `mcp` each own an independent
//!    cache bucket keyed by `(DriverKind, canonical_given_prefix_hash, prefix_len, base_seed,
//!    iteration)` so backends never cross-contaminate state.
//! 2. **Variables & execution value log preserved verbatim:** `PrefixSnapshot` stores `world.vars`
//!    and `world.value_log` and records `ValueLogEntry::CacheRestored { prefix_steps, snapshot_key }`
//!    on restore so traces and failure dumps always show every variable assignment and prefix step.
//! 3. **Deterministic prefix seeding + per-scenario tail re-seeding:** `Given` steps run under
//!    `GenCtx::for_prefix(...)` and transition to `GenCtx::reseed_for_scenario_tail(...)` upon
//!    entering `When` so shared prefixes are reproducible while every scenario tail stays fuzzed.
//! 4. **Automatic bypass on non-cloneable handles:** Any `Given` step allocating RAII temp dirs
//!    (`TempExtractGuard`), RAII temp files (`TempDiskFile`), live loopback HTTP MCP sockets
//!    (`active_http.is_some()`), or live interactive `@gui` widget/modal/viewport state returns
//!    `None` from pure-data capture and cleanly stops snapshotting for the remainder of the prefix.
//! 5. **Hybrid `GuiDriver` scene re-install:** Never clones `ChipCutterApp`, `egui::Context`,
//!    `JobDispatcher`, or `wgpu` handles; instead fast-installs cached pure-data `ProjectDocument`,
//!    `Arc<CadDocument>`, and `ToolpathCache` into a fresh headless `ChipCutterApp` via
//!    `install_headless_scene(...)`.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fmt,
    str::FromStr,
    sync::{Arc, Mutex, PoisonError, RwLock},
};

use chip_cad::CadDocument;
use chip_post::PostOutputFile;
use chip_project::{ProjectSession, ToolpathCache, UndoHistory};
use chip_sim::SetupSimulationResult;

use crate::{
    context::WorldCursor,
    driver::{
        DriverGenerateSummary, DriverKind, DriverSimResult,
        cam_config_commands_types::CamConfigCommandsState,
        cross_surface_parity_types::CrossSurfaceParityState,
        lifecycle_commands_types::LifecycleCommandsState,
        measurement_queries_types::MeasurementQueriesState,
        mesh_features_vcarve_types::MeshFeaturesVcarveState,
        nesting_patterns_types::NestingPatternsState, part_placement_types::PartPlacementState,
        project_tools_sketch_commands_types::ProjectToolsSketchCommandsState,
        tapered_cutters_types::TaperedCuttersState,
        workholding_placement_commands_types::WorkholdingPlacementCommandsState,
    },
    gen_ctx::GenCtx,
    registry::{StepError, StepSpec},
    steps::{
        cad::CadState,
        cam_2d::Cam2dState,
        cam_3d::{Cam3dState, CamEdgeCoverageState},
        cam_boundaries::CamBoundariesState,
        cam_rotary::CamRotaryState,
        cli_command_coverage::CliCommandCoverageState,
        cli_full_parity::CliFullParityState,
        cli_human_errors::CliHumanErrorsState,
        fixture_plate::FixturePlateBddState,
        global_tools_derived_presets::GlobalToolsDerivedPresetsState,
        keepout_reach::KeepoutReachState,
        materials::MaterialsState,
        mcp_automation::McpAutomationState,
        mcp_edge_coverage::McpEdgeCoverageState,
        mcp_http_sessions::McpHttpSessionsState,
        orientation_workholding::OrientationWorkholdingState,
        post::PostState,
        project::ProjectState,
        setups::SetupsState,
        simulation::SimulationState,
        sketches::SketchesState,
    },
    trace::ExecutionValueLog,
    vars::ScenarioVars,
    world::{BddWorld, ReloadRebindState, StepIntegrityState, ViewportPerfState},
};

/// Default maximum cached prefix snapshots stored per backend bucket to bound peak memory.
pub const DEFAULT_MAX_ENTRIES_PER_BACKEND: usize = 1_024;

/// Default prefix-cache concurrency mode for `bdd-report` (empirically validated in Phase 51).
pub const DEFAULT_PREFIX_CACHE_MODE: PrefixCacheMode = PrefixCacheMode::PrefixPartitioned;

/// Concurrency strategy for per-backend `Given`-prefix [`PrefixSnapshot`] caching.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PrefixCacheMode {
    /// Disable prefix snapshot caching completely.
    Off,
    /// Each worker thread owns an independent local [`PrefixCache`] while pulling
    /// scenarios dynamically via an atomic index.
    PerThread,
    /// Partition scenarios into shared `Given`-prefix buckets (largest-bucket-first) so
    /// sibling scenarios run sequentially against the same worker's local [`PrefixCache`].
    PrefixPartitioned,
    /// Share immutable `Arc<PrefixSnapshot>` entries across workers via a per-driver
    /// [`SharedPrefixCache`], performing `restore_into_world` clones outside locks.
    SharedArc,
}

impl PrefixCacheMode {
    /// Canonical CLI/report identifier for this cache concurrency mode.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::PerThread => "per-thread",
            Self::PrefixPartitioned => "prefix-partitioned",
            Self::SharedArc => "shared-arc",
        }
    }

    /// Returns `true` when prefix snapshot caching is enabled in this mode.
    #[must_use]
    pub const fn is_enabled(self) -> bool {
        !matches!(self, Self::Off)
    }
}

impl fmt::Display for PrefixCacheMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for PrefixCacheMode {
    type Err = String;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "off" | "none" | "disabled" => Ok(Self::Off),
            "per-thread" | "per_thread" => Ok(Self::PerThread),
            "prefix-partitioned" | "prefix_partitioned" => Ok(Self::PrefixPartitioned),
            "shared-arc" | "shared_arc" => Ok(Self::SharedArc),
            other => Err(format!(
                "invalid cache mode `{other}` (expected `off`, `per-thread`, `prefix-partitioned`, or `shared-arc`)"
            )),
        }
    }
}

/// Returns `true` when per-backend `PrefixSnapshot` caching is enabled (default `true`; set
/// `CHIP_BDD_PREFIX_CACHE=0` / `false` / `off` / `no` to disable).
#[must_use]
pub fn configured_prefix_cache_enabled() -> bool {
    match std::env::var("CHIP_BDD_PREFIX_CACHE") {
        Ok(raw) => !matches!(
            raw.trim().to_ascii_lowercase().as_str(),
            "0" | "false" | "no" | "off"
        ),
        Err(_) => true,
    }
}

/// Resolves the configured [`PrefixCacheMode`] from environment variables.
///
/// Preserves full backward compatibility: `CHIP_BDD_PREFIX_CACHE=0` (or `false`/`no`/`off`)
/// always resolves to [`PrefixCacheMode::Off`]. Otherwise `CHIP_BDD_CACHE_MODE` is parsed,
/// defaulting to [`DEFAULT_PREFIX_CACHE_MODE`].
pub fn configured_prefix_cache_mode() -> Result<PrefixCacheMode, String> {
    if !configured_prefix_cache_enabled() {
        return Ok(PrefixCacheMode::Off);
    }
    match std::env::var("CHIP_BDD_CACHE_MODE") {
        Ok(raw) if !raw.trim().is_empty() => PrefixCacheMode::from_str(&raw),
        _ => Ok(DEFAULT_PREFIX_CACHE_MODE),
    }
}

/// Deterministic 64-bit FNV-1a hash of a leading slice of canonical `Given` [`StepSpec`]s.
#[must_use]
pub fn hash_given_prefix(steps: &[StepSpec]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for step in steps {
        for &b in step.kind.as_str().as_bytes() {
            hash ^= u64::from(b);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        hash ^= 0x1f;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
        for &b in step.text.as_bytes() {
            hash ^= u64::from(b);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        hash ^= 0x1e;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

/// Unique key identifying a cached pure-data `Given`-prefix snapshot for one backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PrefixCacheKey {
    pub driver_kind: DriverKind,
    pub prefix_hash: u64,
    pub prefix_len: usize,
    pub base_seed: u64,
    pub iteration: usize,
}

impl PrefixCacheKey {
    /// Formats a compact, deterministic provenance string recorded inside
    /// [`crate::trace::ValueLogEntry::CacheRestored`].
    #[must_use]
    pub fn format_key(&self) -> String {
        format!(
            "{}:{:016x}:len{}:s{}:i{}",
            self.driver_kind.as_str(),
            self.prefix_hash,
            self.prefix_len,
            self.base_seed,
            self.iteration
        )
    }
}

/// Optional pure-data driver state captured alongside a [`PrefixSnapshot`].
#[derive(Debug, Clone)]
pub enum DriverPrefixState {
    /// Cloned [`UndoHistory`] owned by [`crate::driver::InProcessDriver`].
    InProcessUndo(UndoHistory),
}

/// Pure-data snapshot of [`BddWorld`] and optional driver state after executing `N` leading
/// `Given` steps cleanly without allocating non-cloneable handles.
///
/// Large domain-state slots are individually boxed so capturing or restoring a snapshot never
/// inflates stack frames in unoptimized debug test threads.
pub struct PrefixSnapshot {
    pub rng: GenCtx,
    pub vars: ScenarioVars,
    pub value_log: ExecutionValueLog,
    pub driver_invoked: bool,
    pub session: Option<Box<ProjectSession>>,
    pub cad_doc: Option<Arc<CadDocument>>,
    pub primary_model_bytes: Option<(String, Vec<u8>)>,
    pub model_files: BTreeMap<String, Vec<u8>>,
    pub cad_revision: u64,
    pub toolpath_cache: ToolpathCache,
    pub last_generate_outcome: Option<DriverGenerateSummary>,
    pub active_setup_idx: usize,
    pub cursor: Box<WorldCursor>,
    pub sim_results: Vec<SetupSimulationResult>,
    pub driver_sim_results: Vec<DriverSimResult>,
    pub posted_files: Vec<PostOutputFile>,
    pub step_integrity: Option<Box<StepIntegrityState>>,
    pub reload_rebind: Option<Box<ReloadRebindState>>,
    pub viewport_perf: Option<Box<ViewportPerfState>>,
    pub cad_state: Box<CadState>,
    pub cam_2d: Box<Cam2dState>,
    pub sketches: Box<SketchesState>,
    pub setups_state: Box<SetupsState>,
    pub fixture_plate: Box<FixturePlateBddState>,
    pub simulation: Box<SimulationState>,
    pub post_state: Box<PostState>,
    pub project_state: Box<ProjectState>,
    pub materials: Box<MaterialsState>,
    pub global_tools_derived_presets: Box<GlobalToolsDerivedPresetsState>,
    pub orientation_workholding: Box<OrientationWorkholdingState>,
    pub mcp_automation: Box<McpAutomationState>,
    pub cam_3d: Box<Cam3dState>,
    pub cam_boundaries: Box<CamBoundariesState>,
    pub cam_rotary: Box<CamRotaryState>,
    pub keepout_reach: Box<KeepoutReachState>,
    pub cli_full_parity: Box<CliFullParityState>,
    pub cli_human_errors: Box<CliHumanErrorsState>,
    pub cli_command_coverage: Box<CliCommandCoverageState>,
    pub mcp_http_sessions: Box<McpHttpSessionsState>,
    pub mcp_edge_coverage: Box<McpEdgeCoverageState>,
    pub cam_edge_coverage: Box<CamEdgeCoverageState>,
    pub part_placement: Box<PartPlacementState>,
    pub nesting_patterns: Box<NestingPatternsState>,
    pub tapered_cutters: Box<TaperedCuttersState>,
    pub cross_surface_parity: Box<CrossSurfaceParityState>,
    pub mesh_features_vcarve: Box<MeshFeaturesVcarveState>,
    pub lifecycle_commands: Box<LifecycleCommandsState>,
    pub measurement_queries: Box<MeasurementQueriesState>,
    pub cam_config_commands: Box<CamConfigCommandsState>,
    pub workholding_placement_commands: Box<WorkholdingPlacementCommandsState>,
    pub project_tools_sketch_commands: Box<ProjectToolsSketchCommandsState>,
    pub driver_state: Option<DriverPrefixState>,
}

impl PrefixSnapshot {
    /// Captures a pure-data snapshot of `world` iff every world and driver slot is free of
    /// non-cloneable handles (`TempExtractGuard`, `TempDiskFile`, live HTTP MCP sockets, or live
    /// interactive GUI widget/modal/viewport state).
    #[must_use]
    pub fn capture_from_world(world: &BddWorld) -> Option<Box<Self>> {
        if !world.prefix_cache_eligible
            || world.browser_hover.is_some()
            || world.gui_state.has_non_cloneable_state()
            || !world.driver.is_prefix_snapshot_eligible()
        {
            return None;
        }
        let cad_state = Box::new(world.cad_state.clone_pure_snapshot()?);
        let cam_2d = Box::new(world.cam_2d.clone_pure_snapshot()?);
        let sketches = Box::new(world.sketches.clone_pure_snapshot()?);
        let simulation = Box::new(world.simulation.clone_pure_snapshot()?);
        let post_state = Box::new(world.post_state.clone_pure_snapshot()?);
        let project_state = Box::new(world.project_state.clone_pure_snapshot()?);
        let global_tools_derived_presets =
            Box::new(world.global_tools_derived_presets.clone_pure_snapshot()?);
        let mcp_automation = Box::new(world.mcp_automation.clone_pure_snapshot()?);
        let cli_human_errors = Box::new(world.cli_human_errors.clone_pure_snapshot()?);

        Some(Box::new(Self {
            rng: world.rng.clone(),
            vars: world.vars.clone(),
            value_log: world.value_log.clone(),
            driver_invoked: world.driver_invoked,
            session: world.session().cloned().map(Box::new),
            cad_doc: world.cad_doc.clone().map(Arc::new),
            primary_model_bytes: world.primary_model_bytes.clone(),
            model_files: world.model_files.clone(),
            cad_revision: world.cad_revision,
            toolpath_cache: world.toolpath_cache.clone(),
            last_generate_outcome: world.last_generate_outcome.clone(),
            active_setup_idx: world.active_setup_idx,
            cursor: Box::new(world.cursor.clone()),
            sim_results: world.sim_results_slice().to_vec(),
            driver_sim_results: world.driver_sim_results.clone(),
            posted_files: world.posted_files.clone(),
            step_integrity: world.step_integrity.clone().map(Box::new),
            reload_rebind: world.reload_rebind.clone().map(Box::new),
            viewport_perf: world.viewport_perf.clone().map(Box::new),
            cad_state,
            cam_2d,
            sketches,
            setups_state: Box::new(world.setups_state.clone()),
            fixture_plate: Box::new(world.fixture_plate.clone()),
            simulation,
            post_state,
            project_state,
            materials: Box::new(world.materials.clone()),
            global_tools_derived_presets,
            orientation_workholding: Box::new(world.orientation_workholding.clone()),
            mcp_automation,
            cam_3d: Box::new(world.cam_3d.clone()),
            cam_boundaries: Box::new(world.cam_boundaries.clone()),
            cam_rotary: Box::new(world.cam_rotary.clone()),
            keepout_reach: Box::new(world.keepout_reach.clone()),
            cli_full_parity: Box::new(world.cli_full_parity.clone()),
            cli_human_errors,
            cli_command_coverage: Box::new(world.cli_command_coverage.clone()),
            mcp_http_sessions: Box::new(world.mcp_http_sessions.clone()),
            mcp_edge_coverage: Box::new(world.mcp_edge_coverage.clone()),
            cam_edge_coverage: Box::new(world.cam_edge_coverage.clone()),
            part_placement: Box::new(world.part_placement.clone()),
            nesting_patterns: Box::new(world.nesting_patterns.clone()),
            tapered_cutters: Box::new(world.tapered_cutters.clone()),
            cross_surface_parity: Box::new(world.cross_surface_parity.clone()),
            mesh_features_vcarve: Box::new(world.mesh_features_vcarve.clone()),
            lifecycle_commands: Box::new(world.lifecycle_commands.clone()),
            measurement_queries: Box::new(world.measurement_queries.clone()),
            cam_config_commands: Box::new(world.cam_config_commands.clone()),
            workholding_placement_commands: Box::new(world.workholding_placement_commands.clone()),
            project_tools_sketch_commands: Box::new(world.project_tools_sketch_commands.clone()),
            driver_state: world.driver.snapshot_driver_state(),
        }))
    }

    /// Restores this snapshot into a freshly created `world` (preserving `world.vars`,
    /// `world.value_log` plus a `CacheRestored` trace marker, all pure-data domain slots, and
    /// driver-specific restoration such as `InProcessDriver` `UndoHistory` or `GuiDriver`
    /// hybrid scene re-install via `install_headless_scene(...)`).
    pub fn restore_into_world(
        &self,
        world: &mut BddWorld,
        key: &PrefixCacheKey,
    ) -> Result<(), StepError> {
        world.rng = self.rng.clone();
        world.vars = self.vars.clone();
        world.value_log = self.value_log.clone();
        world
            .value_log
            .record_cache_restored(key.prefix_len, key.format_key());
        world.driver_invoked = self.driver_invoked;
        if let Some(sess) = self.session.as_deref().cloned() {
            world.install_session(sess);
        } else {
            world.clear_project();
        }
        world.cad_doc = self.cad_doc.as_deref().cloned();
        world.primary_model_bytes = self.primary_model_bytes.clone();
        world.model_files = self.model_files.clone();
        world.cad_revision = self.cad_revision;
        world.toolpath_cache = self.toolpath_cache.clone();
        world.last_generate_outcome = self.last_generate_outcome.clone();
        world.active_setup_idx = self.active_setup_idx;
        world.cursor = (*self.cursor).clone();
        world.set_sim_results(self.sim_results.clone());
        world.driver_sim_results = self.driver_sim_results.clone();
        world.posted_files = self.posted_files.clone();
        world.step_integrity = self.step_integrity.as_deref().cloned();
        world.reload_rebind = self.reload_rebind.as_deref().cloned();
        world.viewport_perf = self.viewport_perf.as_deref().cloned();
        world.cad_state = self.cad_state.clone_pure_snapshot().ok_or_else(|| {
            StepError::Execution("PrefixSnapshot cad_state became non-cloneable".to_string())
        })?;
        world.cam_2d = self.cam_2d.clone_pure_snapshot().ok_or_else(|| {
            StepError::Execution("PrefixSnapshot cam_2d became non-cloneable".to_string())
        })?;
        world.sketches = self.sketches.clone_pure_snapshot().ok_or_else(|| {
            StepError::Execution("PrefixSnapshot sketches became non-cloneable".to_string())
        })?;
        world.setups_state = (*self.setups_state).clone();
        world.fixture_plate = (*self.fixture_plate).clone();
        world.simulation = self.simulation.clone_pure_snapshot().ok_or_else(|| {
            StepError::Execution("PrefixSnapshot simulation became non-cloneable".to_string())
        })?;
        world.post_state = self.post_state.clone_pure_snapshot().ok_or_else(|| {
            StepError::Execution("PrefixSnapshot post_state became non-cloneable".to_string())
        })?;
        world.project_state = self.project_state.clone_pure_snapshot().ok_or_else(|| {
            StepError::Execution("PrefixSnapshot project_state became non-cloneable".to_string())
        })?;
        world.materials = (*self.materials).clone();
        world.global_tools_derived_presets = self
            .global_tools_derived_presets
            .clone_pure_snapshot()
            .ok_or_else(|| {
                StepError::Execution(
                    "PrefixSnapshot global_tools_derived_presets became non-cloneable".to_string(),
                )
            })?;
        world.orientation_workholding = (*self.orientation_workholding).clone();
        world.mcp_automation = self.mcp_automation.clone_pure_snapshot().ok_or_else(|| {
            StepError::Execution("PrefixSnapshot mcp_automation became non-cloneable".to_string())
        })?;
        world.cam_3d = (*self.cam_3d).clone();
        world.cam_boundaries = (*self.cam_boundaries).clone();
        world.cam_rotary = (*self.cam_rotary).clone();
        world.keepout_reach = (*self.keepout_reach).clone();
        world.cli_full_parity = (*self.cli_full_parity).clone();
        world.cli_human_errors = self.cli_human_errors.clone_pure_snapshot().ok_or_else(|| {
            StepError::Execution("PrefixSnapshot cli_human_errors became non-cloneable".to_string())
        })?;
        world.cli_command_coverage = (*self.cli_command_coverage).clone();
        world.mcp_http_sessions = (*self.mcp_http_sessions).clone();
        world.mcp_edge_coverage = (*self.mcp_edge_coverage).clone();
        world.cam_edge_coverage = (*self.cam_edge_coverage).clone();
        world.part_placement = (*self.part_placement).clone();
        world.nesting_patterns = (*self.nesting_patterns).clone();
        world.tapered_cutters = (*self.tapered_cutters).clone();
        world.cross_surface_parity = (*self.cross_surface_parity).clone();
        world.mesh_features_vcarve = (*self.mesh_features_vcarve).clone();
        world.lifecycle_commands = (*self.lifecycle_commands).clone();
        world.measurement_queries = (*self.measurement_queries).clone();
        world.cam_config_commands = (*self.cam_config_commands).clone();
        world.workholding_placement_commands = (*self.workholding_placement_commands).clone();
        world.project_tools_sketch_commands = (*self.project_tools_sketch_commands).clone();

        world.driver.restore_prefix_state(
            self.driver_state.as_ref(),
            self.session.as_deref().map(ProjectSession::doc),
            self.cad_doc.as_ref(),
            self.cad_revision,
            &self.toolpath_cache,
            self.active_setup_idx,
            &self.model_files,
        )
    }
}

/// Per-backend `PrefixSnapshot` reuse and hit-rate telemetry.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PrefixCacheStats {
    pub scenarios_total: usize,
    pub scenarios_with_hit: usize,
    pub scenarios_full_given_hit: usize,
    pub given_steps_total: usize,
    pub given_steps_reused: usize,
    pub given_steps_executed: usize,
    pub snapshots_stored: usize,
    pub snapshots_bypassed_ineligible: usize,
}

impl PrefixCacheStats {
    /// Percentage of executed scenarios that restored at least one cached `Given` prefix step.
    #[must_use]
    pub fn scenario_hit_rate_pct(&self) -> f64 {
        if self.scenarios_total == 0 {
            0.0
        } else {
            (self.scenarios_with_hit as f64) * 100.0 / (self.scenarios_total as f64)
        }
    }

    /// Percentage of `Given` step invocations skipped via cached [`PrefixSnapshot`] restoration.
    #[must_use]
    pub fn given_step_reuse_pct(&self) -> f64 {
        if self.given_steps_total == 0 {
            0.0
        } else {
            (self.given_steps_reused as f64) * 100.0 / (self.given_steps_total as f64)
        }
    }

    /// Accumulates another worker's [`PrefixCacheStats`] into `self`.
    pub fn merge(&mut self, other: &Self) {
        self.scenarios_total += other.scenarios_total;
        self.scenarios_with_hit += other.scenarios_with_hit;
        self.scenarios_full_given_hit += other.scenarios_full_given_hit;
        self.given_steps_total += other.given_steps_total;
        self.given_steps_reused += other.given_steps_reused;
        self.given_steps_executed += other.given_steps_executed;
        self.snapshots_stored += other.snapshots_stored;
        self.snapshots_bypassed_ineligible += other.snapshots_bypassed_ineligible;
    }
}

/// Computes the set of `(prefix_hash, prefix_len)` pairs shared by at least two scenarios in
/// `scenarios` so single-use `Given` prefixes incur zero snapshot capture overhead.
#[must_use]
pub fn compute_shared_prefixes(
    scenarios: &[crate::registry::ScenarioSpec],
) -> HashSet<(u64, usize)> {
    let mut counts: HashMap<(u64, usize), usize> = HashMap::new();
    for spec in scenarios {
        let given_len = spec
            .steps
            .iter()
            .take_while(|s| s.kind == crate::registry::StepKind::Given)
            .count();
        for len in 1..=given_len {
            let h = hash_given_prefix(&spec.steps[..len]);
            *counts.entry((h, len)).or_insert(0) += 1;
        }
    }
    counts
        .into_iter()
        .filter_map(|(k, c)| (c >= 2).then_some(k))
        .collect()
}

#[derive(Default)]
struct BackendCacheBucket {
    entries: HashMap<(u64, usize, u64, usize), Box<PrefixSnapshot>>,
    stats: PrefixCacheStats,
}

/// Strictly per-backend isolated `PrefixSnapshot` cache (`in-process`, `cli`, `gui`, `mcp` never
/// share snapshots across backends).
pub struct PrefixCache {
    in_process: BackendCacheBucket,
    cli: BackendCacheBucket,
    gui: BackendCacheBucket,
    mcp: BackendCacheBucket,
    max_entries_per_backend: usize,
    /// Optional precomputed set of `(prefix_hash, prefix_len)` pairs shared by `>= 2` scenarios
    /// in the active suite so single-use `Given` prefixes skip snapshot cloning entirely.
    shared_prefixes: Option<Arc<HashSet<(u64, usize)>>>,
}

impl Default for PrefixCache {
    fn default() -> Self {
        Self::new(DEFAULT_MAX_ENTRIES_PER_BACKEND)
    }
}

impl PrefixCache {
    /// Creates an empty per-backend cache with a bounded snapshot ceiling per backend.
    #[must_use]
    pub fn new(max_entries_per_backend: usize) -> Self {
        Self {
            in_process: BackendCacheBucket::default(),
            cli: BackendCacheBucket::default(),
            gui: BackendCacheBucket::default(),
            mcp: BackendCacheBucket::default(),
            max_entries_per_backend: max_entries_per_backend.max(1),
            shared_prefixes: None,
        }
    }

    /// Creates a cache backed by a precomputed shared-prefix index (`Arc<HashSet<...>>`) so
    /// parallel workers avoid redundantly hashing the catalog.
    #[must_use]
    pub fn with_shared_prefixes(
        shared_prefixes: Arc<HashSet<(u64, usize)>>,
        max_entries_per_backend: usize,
    ) -> Self {
        Self {
            shared_prefixes: Some(shared_prefixes),
            ..Self::new(max_entries_per_backend)
        }
    }

    /// Creates a suite-scoped cache pre-indexed with every `(prefix_hash, prefix_len)` shared by
    /// at least two scenarios in `scenarios` so single-use `Given` prefixes incur zero snapshot
    /// capture overhead.
    #[must_use]
    pub fn for_suite(scenarios: &[crate::registry::ScenarioSpec]) -> Self {
        Self::with_shared_prefixes(
            Arc::new(compute_shared_prefixes(scenarios)),
            DEFAULT_MAX_ENTRIES_PER_BACKEND,
        )
    }

    /// Returns `true` iff `(prefix_hash, prefix_len)` should be snapshotted (always `true` when
    /// no suite pre-index is attached; otherwise only for prefixes shared by `>= 2` scenarios).
    #[must_use]
    pub fn should_capture(&self, prefix_hash: u64, prefix_len: usize) -> bool {
        self.shared_prefixes
            .as_ref()
            .is_none_or(|set| set.contains(&(prefix_hash, prefix_len)))
    }

    fn bucket(&self, driver: DriverKind) -> &BackendCacheBucket {
        match driver {
            DriverKind::InProcess => &self.in_process,
            DriverKind::Cli => &self.cli,
            DriverKind::Gui => &self.gui,
            DriverKind::Mcp => &self.mcp,
        }
    }

    fn bucket_mut(&mut self, driver: DriverKind) -> &mut BackendCacheBucket {
        match driver {
            DriverKind::InProcess => &mut self.in_process,
            DriverKind::Cli => &mut self.cli,
            DriverKind::Gui => &mut self.gui,
            DriverKind::Mcp => &mut self.mcp,
        }
    }

    /// Looks up a snapshot strictly inside `key.driver_kind`'s isolated bucket.
    #[must_use]
    pub fn get(&self, key: &PrefixCacheKey) -> Option<&PrefixSnapshot> {
        self.bucket(key.driver_kind)
            .entries
            .get(&(
                key.prefix_hash,
                key.prefix_len,
                key.base_seed,
                key.iteration,
            ))
            .map(Box::as_ref)
    }

    /// Inserts a pure-data snapshot into `key.driver_kind`'s isolated bucket (bounded by
    /// `max_entries_per_backend`).
    pub fn insert(&mut self, key: PrefixCacheKey, snapshot: Box<PrefixSnapshot>) {
        let cap = self.max_entries_per_backend;
        let bucket = self.bucket_mut(key.driver_kind);
        let raw_key = (
            key.prefix_hash,
            key.prefix_len,
            key.base_seed,
            key.iteration,
        );
        if !bucket.entries.contains_key(&raw_key) && bucket.entries.len() >= cap {
            return;
        }
        bucket.entries.insert(raw_key, snapshot);
        bucket.stats.snapshots_stored += 1;
    }

    /// Finds the longest cached `Given` prefix (`1..=given_steps.len()`) strictly inside
    /// `driver_kind`'s isolated bucket.
    #[must_use]
    pub fn find_longest_prefix(
        &self,
        driver_kind: DriverKind,
        given_steps: &[StepSpec],
        base_seed: u64,
        iteration: usize,
    ) -> Option<(PrefixCacheKey, &PrefixSnapshot)> {
        for len in (1..=given_steps.len()).rev() {
            let key = PrefixCacheKey {
                driver_kind,
                prefix_hash: hash_given_prefix(&given_steps[..len]),
                prefix_len: len,
                base_seed,
                iteration,
            };
            if let Some(snap) = self.get(&key) {
                return Some((key, snap));
            }
        }
        None
    }

    /// Records per-scenario prefix hit/step reuse counters for `driver_kind`.
    pub fn record_scenario_outcome(
        &mut self,
        driver_kind: DriverKind,
        given_len: usize,
        reused_steps: usize,
        executed_given_steps: usize,
        bypassed_ineligible: bool,
    ) {
        let stats = &mut self.bucket_mut(driver_kind).stats;
        stats.scenarios_total += 1;
        stats.given_steps_total += given_len;
        stats.given_steps_reused += reused_steps;
        stats.given_steps_executed += executed_given_steps;
        if reused_steps > 0 {
            stats.scenarios_with_hit += 1;
            if reused_steps == given_len {
                stats.scenarios_full_given_hit += 1;
            }
        }
        if bypassed_ineligible {
            stats.snapshots_bypassed_ineligible += 1;
        }
    }

    /// Returns accumulated [`PrefixCacheStats`] for `driver_kind`.
    #[must_use]
    pub fn stats(&self, driver_kind: DriverKind) -> PrefixCacheStats {
        self.bucket(driver_kind).stats.clone()
    }

    /// Returns the number of cached snapshots stored for `driver_kind`.
    #[must_use]
    pub fn len_for_driver(&self, driver_kind: DriverKind) -> usize {
        self.bucket(driver_kind).entries.len()
    }
}

type RawPrefixKey = (u64, usize, u64, usize);

#[derive(Default)]
struct SharedBackendBucket {
    entries: RwLock<HashMap<RawPrefixKey, Arc<PrefixSnapshot>>>,
    stats: Mutex<PrefixCacheStats>,
}

/// Thread-safe, per-backend isolated `Arc<PrefixSnapshot>` cache (`shared-arc` mode).
///
/// Workers acquire only a brief read lock to clone an `Arc<PrefixSnapshot>` pointer and perform
/// all `restore_into_world(...)` cloning outside the lock. Per-backend buckets remain strictly
/// isolated so `in-process`, `cli`, `gui`, and `mcp` never share cached state.
pub struct SharedPrefixCache {
    in_process: SharedBackendBucket,
    cli: SharedBackendBucket,
    gui: SharedBackendBucket,
    mcp: SharedBackendBucket,
    max_entries_per_backend: usize,
    shared_prefixes: Option<Arc<HashSet<(u64, usize)>>>,
}

impl Default for SharedPrefixCache {
    fn default() -> Self {
        Self::new(DEFAULT_MAX_ENTRIES_PER_BACKEND)
    }
}

impl SharedPrefixCache {
    /// Creates an empty thread-safe per-backend cache with a bounded snapshot ceiling per backend.
    #[must_use]
    pub fn new(max_entries_per_backend: usize) -> Self {
        Self {
            in_process: SharedBackendBucket::default(),
            cli: SharedBackendBucket::default(),
            gui: SharedBackendBucket::default(),
            mcp: SharedBackendBucket::default(),
            max_entries_per_backend: max_entries_per_backend.max(1),
            shared_prefixes: None,
        }
    }

    /// Creates a thread-safe cache backed by a precomputed shared-prefix index.
    #[must_use]
    pub fn with_shared_prefixes(
        shared_prefixes: Arc<HashSet<(u64, usize)>>,
        max_entries_per_backend: usize,
    ) -> Self {
        Self {
            shared_prefixes: Some(shared_prefixes),
            ..Self::new(max_entries_per_backend)
        }
    }

    /// Creates a suite-scoped thread-safe cache pre-indexed with every shared `Given` prefix.
    #[must_use]
    pub fn for_suite(scenarios: &[crate::registry::ScenarioSpec]) -> Self {
        Self::with_shared_prefixes(
            Arc::new(compute_shared_prefixes(scenarios)),
            DEFAULT_MAX_ENTRIES_PER_BACKEND,
        )
    }

    /// Returns `true` iff `(prefix_hash, prefix_len)` should be snapshotted.
    #[must_use]
    pub fn should_capture(&self, prefix_hash: u64, prefix_len: usize) -> bool {
        self.shared_prefixes
            .as_ref()
            .is_none_or(|set| set.contains(&(prefix_hash, prefix_len)))
    }

    fn bucket(&self, driver: DriverKind) -> &SharedBackendBucket {
        match driver {
            DriverKind::InProcess => &self.in_process,
            DriverKind::Cli => &self.cli,
            DriverKind::Gui => &self.gui,
            DriverKind::Mcp => &self.mcp,
        }
    }

    /// Looks up a shared snapshot strictly inside `key.driver_kind`'s isolated bucket.
    #[must_use]
    pub fn get(&self, key: &PrefixCacheKey) -> Option<Arc<PrefixSnapshot>> {
        let entries = self
            .bucket(key.driver_kind)
            .entries
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        entries
            .get(&(
                key.prefix_hash,
                key.prefix_len,
                key.base_seed,
                key.iteration,
            ))
            .cloned()
    }

    /// Inserts a pure-data snapshot into `key.driver_kind`'s isolated bucket, strictly enforcing
    /// `max_entries_per_backend` under concurrent inserts.
    pub fn insert(&self, key: PrefixCacheKey, snapshot: Arc<PrefixSnapshot>) {
        let bucket = self.bucket(key.driver_kind);
        let raw_key = (
            key.prefix_hash,
            key.prefix_len,
            key.base_seed,
            key.iteration,
        );
        let inserted = {
            let mut entries = bucket
                .entries
                .write()
                .unwrap_or_else(PoisonError::into_inner);
            if entries.contains_key(&raw_key) || entries.len() >= self.max_entries_per_backend {
                false
            } else {
                entries.insert(raw_key, snapshot);
                true
            }
        };
        if inserted {
            let mut stats = bucket.stats.lock().unwrap_or_else(PoisonError::into_inner);
            stats.snapshots_stored += 1;
        }
    }

    /// Finds the longest cached `Given` prefix (`1..=given_steps.len()`) strictly inside
    /// `driver_kind`'s isolated bucket using a single read-lock acquisition.
    #[must_use]
    pub fn find_longest_prefix(
        &self,
        driver_kind: DriverKind,
        given_steps: &[StepSpec],
        base_seed: u64,
        iteration: usize,
    ) -> Option<(PrefixCacheKey, Arc<PrefixSnapshot>)> {
        let entries = self
            .bucket(driver_kind)
            .entries
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        for len in (1..=given_steps.len()).rev() {
            let prefix_hash = hash_given_prefix(&given_steps[..len]);
            if let Some(snap) = entries.get(&(prefix_hash, len, base_seed, iteration)) {
                let key = PrefixCacheKey {
                    driver_kind,
                    prefix_hash,
                    prefix_len: len,
                    base_seed,
                    iteration,
                };
                return Some((key, Arc::clone(snap)));
            }
        }
        None
    }

    /// Records per-scenario prefix hit/step reuse counters for `driver_kind`.
    pub fn record_scenario_outcome(
        &self,
        driver_kind: DriverKind,
        given_len: usize,
        reused_steps: usize,
        executed_given_steps: usize,
        bypassed_ineligible: bool,
    ) {
        let mut stats = self
            .bucket(driver_kind)
            .stats
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        stats.scenarios_total += 1;
        stats.given_steps_total += given_len;
        stats.given_steps_reused += reused_steps;
        stats.given_steps_executed += executed_given_steps;
        if reused_steps > 0 {
            stats.scenarios_with_hit += 1;
            if reused_steps == given_len {
                stats.scenarios_full_given_hit += 1;
            }
        }
        if bypassed_ineligible {
            stats.snapshots_bypassed_ineligible += 1;
        }
    }

    /// Returns accumulated [`PrefixCacheStats`] for `driver_kind`.
    #[must_use]
    pub fn stats(&self, driver_kind: DriverKind) -> PrefixCacheStats {
        self.bucket(driver_kind)
            .stats
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Returns the number of cached snapshots stored for `driver_kind`.
    #[must_use]
    pub fn len_for_driver(&self, driver_kind: DriverKind) -> usize {
        self.bucket(driver_kind)
            .entries
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }
}

/// Borrowed or `Arc`-shared handle to a cached [`PrefixSnapshot`].
pub(crate) enum SnapshotHandle<'a> {
    Borrowed(&'a PrefixSnapshot),
    Shared(Arc<PrefixSnapshot>),
}

impl SnapshotHandle<'_> {
    pub(crate) fn as_snapshot(&self) -> &PrefixSnapshot {
        match self {
            Self::Borrowed(snap) => snap,
            Self::Shared(snap) => snap.as_ref(),
        }
    }
}

/// Unified per-execution reference to either a thread-local [`PrefixCache`] or a
/// cross-thread [`SharedPrefixCache`].
pub(crate) enum ActivePrefixCache<'a> {
    Local(&'a mut PrefixCache),
    Shared(&'a SharedPrefixCache),
}

impl ActivePrefixCache<'_> {
    pub(crate) fn find_longest_prefix(
        &self,
        driver_kind: DriverKind,
        given_steps: &[StepSpec],
        base_seed: u64,
        iteration: usize,
    ) -> Option<(PrefixCacheKey, SnapshotHandle<'_>)> {
        match self {
            Self::Local(cache) => cache
                .find_longest_prefix(driver_kind, given_steps, base_seed, iteration)
                .map(|(k, s)| (k, SnapshotHandle::Borrowed(s))),
            Self::Shared(cache) => cache
                .find_longest_prefix(driver_kind, given_steps, base_seed, iteration)
                .map(|(k, s)| (k, SnapshotHandle::Shared(s))),
        }
    }

    pub(crate) fn should_capture(&self, prefix_hash: u64, prefix_len: usize) -> bool {
        match self {
            Self::Local(cache) => cache.should_capture(prefix_hash, prefix_len),
            Self::Shared(cache) => cache.should_capture(prefix_hash, prefix_len),
        }
    }

    pub(crate) fn insert(&mut self, key: PrefixCacheKey, snapshot: Box<PrefixSnapshot>) {
        match self {
            Self::Local(cache) => cache.insert(key, snapshot),
            Self::Shared(cache) => cache.insert(key, Arc::from(snapshot)),
        }
    }

    pub(crate) fn record_scenario_outcome(
        &mut self,
        driver_kind: DriverKind,
        given_len: usize,
        reused_steps: usize,
        executed_given_steps: usize,
        bypassed_ineligible: bool,
    ) {
        match self {
            Self::Local(cache) => cache.record_scenario_outcome(
                driver_kind,
                given_len,
                reused_steps,
                executed_given_steps,
                bypassed_ineligible,
            ),
            Self::Shared(cache) => cache.record_scenario_outcome(
                driver_kind,
                given_len,
                reused_steps,
                executed_given_steps,
                bypassed_ineligible,
            ),
        }
    }
}

const fn assert_send_sync<T: Send + Sync>() {}

const _: () = {
    assert_send_sync::<PrefixSnapshot>();
    assert_send_sync::<SharedPrefixCache>();
};
