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
    driver::{DriverGenerateSummary, DriverKind, DriverSimResult},
    gen_ctx::GenCtx,
    registry::{StepError, StepSpec},
    trace::ExecutionValueLog,
    vars::ScenarioVars,
    world::{BddWorld, PureDomainStates},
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
    pub domain: Box<PureDomainStates>,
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
        let domain = world.domain.clone_pure_snapshot()?;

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
            domain,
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
        self.domain
            .copy_pure_snapshot_into(&mut world.domain)
            .ok_or_else(|| {
                StepError::Execution("PrefixSnapshot domain state became non-cloneable".to_string())
            })?;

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

    /// Records one scenario's prefix-cache hit/reuse telemetry counters.
    pub fn record_outcome(
        &mut self,
        given_len: usize,
        reused_steps: usize,
        executed_given_steps: usize,
        bypassed_ineligible: bool,
    ) {
        self.scenarios_total += 1;
        self.given_steps_total += given_len;
        self.given_steps_reused += reused_steps;
        self.given_steps_executed += executed_given_steps;
        if reused_steps > 0 {
            self.scenarios_with_hit += 1;
            if reused_steps == given_len {
                self.scenarios_full_given_hit += 1;
            }
        }
        if bypassed_ineligible {
            self.snapshots_bypassed_ineligible += 1;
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

const fn driver_bucket_idx(driver: DriverKind) -> usize {
    match driver {
        DriverKind::InProcess => 0,
        DriverKind::Cli => 1,
        DriverKind::Gui => 2,
        DriverKind::Mcp => 3,
    }
}

type RawPrefixKey = (u64, usize, u64, usize);

struct CacheCore<B> {
    buckets: [B; 4],
    max_entries_per_backend: usize,
    shared_prefixes: Option<Arc<HashSet<(u64, usize)>>>,
}

impl<B: Default> CacheCore<B> {
    fn new(
        max_entries_per_backend: usize,
        shared_prefixes: Option<Arc<HashSet<(u64, usize)>>>,
    ) -> Self {
        Self {
            buckets: Default::default(),
            max_entries_per_backend: max_entries_per_backend.max(1),
            shared_prefixes,
        }
    }

    fn should_capture(&self, prefix_hash: u64, prefix_len: usize) -> bool {
        self.shared_prefixes
            .as_ref()
            .is_none_or(|set| set.contains(&(prefix_hash, prefix_len)))
    }

    fn bucket(&self, driver: DriverKind) -> &B {
        &self.buckets[driver_bucket_idx(driver)]
    }

    fn bucket_mut(&mut self, driver: DriverKind) -> &mut B {
        &mut self.buckets[driver_bucket_idx(driver)]
    }
}

macro_rules! impl_cache_core_constructors {
    ($ty:ident) => {
        impl Default for $ty {
            fn default() -> Self {
                Self::new(DEFAULT_MAX_ENTRIES_PER_BACKEND)
            }
        }

        impl $ty {
            /// Creates an empty per-backend cache with a bounded snapshot ceiling per backend.
            #[must_use]
            pub fn new(max_entries_per_backend: usize) -> Self {
                Self {
                    core: CacheCore::new(max_entries_per_backend, None),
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
                    core: CacheCore::new(max_entries_per_backend, Some(shared_prefixes)),
                }
            }

            /// Creates a suite-scoped cache pre-indexed with every `(prefix_hash, prefix_len)`
            /// shared by at least two scenarios in `scenarios`.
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
                self.core.should_capture(prefix_hash, prefix_len)
            }
        }
    };
}

#[derive(Default)]
struct BackendCacheBucket {
    entries: HashMap<RawPrefixKey, Box<PrefixSnapshot>>,
    stats: PrefixCacheStats,
}

/// Strictly per-backend isolated `PrefixSnapshot` cache (`in-process`, `cli`, `gui`, `mcp` never
/// share snapshots across backends).
pub struct PrefixCache {
    core: CacheCore<BackendCacheBucket>,
}

impl_cache_core_constructors!(PrefixCache);

impl PrefixCache {
    /// Looks up a snapshot strictly inside `key.driver_kind`'s isolated bucket.
    #[must_use]
    pub fn get(&self, key: &PrefixCacheKey) -> Option<&PrefixSnapshot> {
        self.core
            .bucket(key.driver_kind)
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
        let cap = self.core.max_entries_per_backend;
        let bucket = self.core.bucket_mut(key.driver_kind);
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
        self.core.bucket_mut(driver_kind).stats.record_outcome(
            given_len,
            reused_steps,
            executed_given_steps,
            bypassed_ineligible,
        );
    }

    /// Returns accumulated [`PrefixCacheStats`] for `driver_kind`.
    #[must_use]
    pub fn stats(&self, driver_kind: DriverKind) -> PrefixCacheStats {
        self.core.bucket(driver_kind).stats.clone()
    }

    /// Returns the number of cached snapshots stored for `driver_kind`.
    #[must_use]
    pub fn len_for_driver(&self, driver_kind: DriverKind) -> usize {
        self.core.bucket(driver_kind).entries.len()
    }
}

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
    core: CacheCore<SharedBackendBucket>,
}

impl_cache_core_constructors!(SharedPrefixCache);

impl SharedPrefixCache {
    /// Looks up a shared snapshot strictly inside `key.driver_kind`'s isolated bucket.
    #[must_use]
    pub fn get(&self, key: &PrefixCacheKey) -> Option<Arc<PrefixSnapshot>> {
        self.core
            .bucket(key.driver_kind)
            .entries
            .read()
            .unwrap_or_else(PoisonError::into_inner)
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
        let bucket = self.core.bucket(key.driver_kind);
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
            if entries.contains_key(&raw_key) || entries.len() >= self.core.max_entries_per_backend
            {
                false
            } else {
                entries.insert(raw_key, snapshot);
                true
            }
        };
        if inserted {
            bucket
                .stats
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .snapshots_stored += 1;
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
            .core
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
        self.core
            .bucket(driver_kind)
            .stats
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .record_outcome(
                given_len,
                reused_steps,
                executed_given_steps,
                bypassed_ineligible,
            );
    }

    /// Returns accumulated [`PrefixCacheStats`] for `driver_kind`.
    #[must_use]
    pub fn stats(&self, driver_kind: DriverKind) -> PrefixCacheStats {
        self.core
            .bucket(driver_kind)
            .stats
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Returns the number of cached snapshots stored for `driver_kind`.
    #[must_use]
    pub fn len_for_driver(&self, driver_kind: DriverKind) -> usize {
        self.core
            .bucket(driver_kind)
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
