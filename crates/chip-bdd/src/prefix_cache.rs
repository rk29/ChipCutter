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
    sync::Arc,
};

use chip_cad::CadDocument;
use chip_post::PostOutputFile;
use chip_project::{ProjectDocument, ToolpathCache, UndoHistory};
use chip_sim::SetupSimulationResult;

use crate::{
    context::WorldCursor,
    driver::{
        DriverKind, DriverSimResult, p46_types::P46BddState, p47_types::P47BddState,
        p49_types::P49BddState, p50_types::P50BddState,
    },
    gen_ctx::GenCtx,
    registry::{StepError, StepSpec},
    steps::{
        cad::CadState,
        cam_2d::Cam2dState,
        cam_3d::{Cam3dState, CamRemediationR1State},
        cam_boundaries::CamBoundariesState,
        cam_rotary::CamRotaryState,
        cli_full_parity::CliFullParityState,
        cli_human_errors_p45::CliHumanErrorsState,
        cli_remediation_r2_p45::CliRemediationR2State,
        fixture_plate::FixturePlateBddState,
        global_tools_derived_presets::GlobalToolsDerivedPresetsState,
        keepout_reach::KeepoutReachState,
        materials::MaterialsState,
        mcp_automation::McpAutomationState,
        mcp_http_sessions_p45::McpHttpSessionsState,
        mcp_remediation_r1_p45::McpRemediationR1State,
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
    pub project: Option<Box<ProjectDocument>>,
    pub cad_doc: Option<Arc<CadDocument>>,
    pub primary_model_bytes: Option<(String, Vec<u8>)>,
    pub model_files: BTreeMap<String, Vec<u8>>,
    pub cad_revision: u64,
    pub toolpath_cache: ToolpathCache,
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
    pub cli_r2: Box<CliRemediationR2State>,
    pub mcp_http_sessions: Box<McpHttpSessionsState>,
    pub mcp_remediation_r1: Box<McpRemediationR1State>,
    pub cam_r1: Box<CamRemediationR1State>,
    pub p46: Box<P46BddState>,
    pub p47: Box<P47BddState>,
    pub p49: Box<P49BddState>,
    pub p50: Box<P50BddState>,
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
            project: world.project.clone().map(Box::new),
            cad_doc: world.cad_doc.clone().map(Arc::new),
            primary_model_bytes: world.primary_model_bytes.clone(),
            model_files: world.model_files.clone(),
            cad_revision: world.cad_revision,
            toolpath_cache: world.toolpath_cache.clone(),
            active_setup_idx: world.active_setup_idx,
            cursor: Box::new(world.cursor.clone()),
            sim_results: world.sim_results.clone(),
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
            cli_r2: Box::new(world.cli_r2.clone()),
            mcp_http_sessions: Box::new(world.mcp_http_sessions.clone()),
            mcp_remediation_r1: Box::new(world.mcp_remediation_r1.clone()),
            cam_r1: Box::new(world.cam_r1.clone()),
            p46: Box::new(world.p46.clone()),
            p47: Box::new(world.p47.clone()),
            p49: Box::new(world.p49.clone()),
            p50: Box::new(world.p50.clone()),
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
        world.project = self.project.as_deref().cloned();
        world.cad_doc = self.cad_doc.as_deref().cloned();
        world.primary_model_bytes = self.primary_model_bytes.clone();
        world.model_files = self.model_files.clone();
        world.cad_revision = self.cad_revision;
        world.toolpath_cache = self.toolpath_cache.clone();
        world.active_setup_idx = self.active_setup_idx;
        world.cursor = (*self.cursor).clone();
        world.sim_results = self.sim_results.clone();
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
        world.cli_r2 = (*self.cli_r2).clone();
        world.mcp_http_sessions = (*self.mcp_http_sessions).clone();
        world.mcp_remediation_r1 = (*self.mcp_remediation_r1).clone();
        world.cam_r1 = (*self.cam_r1).clone();
        world.p46 = (*self.p46).clone();
        world.p47 = (*self.p47).clone();
        world.p49 = (*self.p49).clone();
        world.p50 = (*self.p50).clone();

        world.driver.restore_prefix_state(
            self.driver_state.as_ref(),
            self.project.as_deref(),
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
    shared_prefixes: Option<HashSet<(u64, usize)>>,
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

    /// Creates a suite-scoped cache pre-indexed with every `(prefix_hash, prefix_len)` shared by
    /// at least two scenarios in `scenarios` so single-use `Given` prefixes incur zero snapshot
    /// capture overhead.
    #[must_use]
    pub fn for_suite(scenarios: &[crate::registry::ScenarioSpec]) -> Self {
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
        let shared: HashSet<(u64, usize)> = counts
            .into_iter()
            .filter_map(|(k, c)| (c >= 2).then_some(k))
            .collect();
        Self {
            shared_prefixes: Some(shared),
            ..Self::default()
        }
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
