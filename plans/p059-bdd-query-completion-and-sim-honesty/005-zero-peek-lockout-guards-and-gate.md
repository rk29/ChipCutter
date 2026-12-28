[Phase 59 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p59-m5 — Permanent `100.0%` Lockout Guards, `BddWorld::project` Privacy, & 4-Driver Gate

**Wave:** 4 *(Convergence — runs after `p59-m1`–`p59-m4` land on the Phase 59 branch)*
**Branch / Worktree:** `phase-59-m5` / `../ChipCutter-wt-p59-m5`

---

## 1. Goal

Lock ChipCutter's **`100.0%` Command/Query routing across all 4 surfaces (`0 / 0 / 0 / 0` direct sites)** permanently into compile-time privacy and static CI guards: privatize `BddWorld::project` behind `Option<ProjectSession>` (`16` `as_mut()` sites), expand `harness_bypass_ratchet.rs` from `Then`-only to all production `crates/chip-bdd/src/{steps,driver}/` at ceiling `0`, ratchet `MAX_TOTAL_TRY_FNS` to the exact post-`p59-m4` count (`<= 7`), add a permanent 4th-surface `0`-direct-site guard in `command_encapsulation_guard.rs`, wire and untag all `10` incoming Phase 59 `@ignore` scenarios with `p59_negative_tests.rs`, synchronize `specs/*.md` and progression/burndown/step-graph dashboards, and pass the streamlined single-pass verification gate.

---

## 2. Scope & Ownership

### 2.1 Privatize `BddWorld::project` Behind `Option<ProjectSession>`
- Migrate all **`16` `world.project.as_mut()` callsites** (`builders/world_context.rs:684`, `steps/cam_3d/remediation_r1_p45/rotary_stock_compose.rs:945`, `steps/contextual/passes_3d.rs:491`, `steps/contextual/passes_setups_post.rs:57,69,156,569`, `steps/contextual/setup_and_ops.rs:513,539`, `steps/p53_lifecycle_parity.rs:243`, `steps/p55_command_parity/keepout.rs:273`, `steps/p55_command_parity/op_config.rs:360`, `steps/p58_command_parity/models_and_reload.rs:267`, `steps/setups/wizards.rs:146`, `steps/sketches_p44.rs:995,1024`) and all `6` `world.project.take()` sites onto `world.execute_project_command(...)`, `world.execute_project_command_with_context(...)`, `world.session()` / `world.project_doc()` read-only accessors, or typed builder methods on `BddWorld`.
- Change `BddWorld::project` in `crates/chip-bdd/src/world.rs` from `pub project: Option<ProjectDocument>` to private `session: Option<ProjectSession>` (with read-only `pub fn project_doc(&self) -> Option<&ProjectDocument>`, `pub fn session(&self) -> Option<&ProjectSession>`, `pub fn install_project(&mut self, project: ProjectDocument)`, and `pub fn install_session(&mut self, session: ProjectSession)`), ensuring no step or driver file can ever mutate `ProjectDocument` directly on `BddWorld`.
- Update `crates/chip-bdd/src/prefix_cache.rs` to snapshot/restore `Option<ProjectSession>` (preserving `UndoHistory` cleanly across cached `Given` prefixes).

### 2.2 Permanent Lockout Guards (`harness_bypass_ratchet.rs`, `honesty_guards/main.rs`, `command_encapsulation_guard.rs`)
- **`crates/chip-bdd/tests/honesty_guards/harness_bypass_ratchet.rs` (`260` -> `~310` LOC):**
  - Expand the `FORBIDDEN_THEN_PEEK_TOKENS` check from `Then` handlers only to **all production code in `crates/chip-bdd/src/steps/` and `crates/chip-bdd/src/driver/`** at ceiling `0` (`world.sim_results`, `sample_stock_z(`, `ray_intersect(`, `toolpath_cache.get_for_operation`, `.segments_wcs`, `cad_doc.aabb_mm`, `.resolve_with_sketches(`, `.exact_aabb(`, `radius_at_z(`).
  - Add permanent bans on retired simulation harness bypasses (`StockSimMode`, `simulate_setup_with_options_headless`, `world.project.as_mut()`, `world.project = Some(`) across all production `crates/chip-bdd/src/`.
- **`crates/chip-bdd/tests/honesty_guards/main.rs`:**
  - Tighten `MAX_TOTAL_TRY_FNS` from `14` to the exact remaining post-`p59-m4` count (`<= 7`) and trim `LEGACY_TRY_FN_ALLOWLIST` to exact surviving entries with zero slack.
- **`crates/chip-project/tests/command_encapsulation_guard.rs` (`723` -> `~800` LOC):**
  - Add a permanent 4th-surface (`chip-bdd`) test (`bdd_surface_has_zero_direct_peeks_or_project_mut`) locking `world_project_mut == 0`, `internal_peeks == 0`, and `locked_lifecycle_helpers == 0` across all production `crates/chip-bdd/src/{steps,driver}/`, matching `scripts/command_burndown.py` identically.
  - Add `simulate_setup_with_options_headless` to the workspace-wide deleted-symbol check so the GUI Settings bypass can never be reintroduced.

### 2.3 Wire & Untag All `10` Incoming Phase 59 Scenarios + Negative Assertion Unit Tests
- Wire and untag (`@ignore` -> Active) [`behavior/simulation/user_configured_simulation_and_precondition_parity.feature`](../../behavior/simulation/user_configured_simulation_and_precondition_parity.feature) (`6` blocks, `10` expanded scenarios) across all 4 drivers (`InProcess`, `CLI`, `GUI`, `MCP`):
  1. Default automatic engine selection outline (`3-axis-25d` -> `top-down-25d`, `3d-volumetric` -> `volumetric-3d`, `4th-axis-rotary` -> `rotary-4-axis`) (`3` rows).
  2. Explicit user simulation settings (`volumetric-3d`, `cpu`, `fine`) governing subsequent `When I run stock simulation` (`1` scenario).
  3. Single-pass GPU compute backend configuration executing on GPU with `exactly 1` recorded simulation pass (`1` scenario).
  4. Composable `Given toolpaths have been generated for the setup` matching direct `When I generate toolpaths for the setup` counts and bounds (`1` scenario).
  5. Generating toolpaths on a setup with all operations suppressed completing inside `When` and asserting `zero generated toolpaths` and `zero execution errors` in `Then` (`1` scenario).
  6. Invalid simulation configuration single-fault rejection outline (`unknown-simulation-engine`, `unknown-compute-backend`, `unknown-resolution-tier`) (`3` rows).
- Add deterministic negative-assertion unit tests in `crates/chip-bdd/src/p59_negative_tests.rs` proving every new or modified `Then` verifier fails on:
  - wrong resolved simulation engine (`top-down-25d` vs `volumetric-3d` vs `rotary-4-axis`),
  - wrong compute backend (`cpu` vs `gpu`) or wrong resolution tier (`standard` vs `fine`),
  - hidden extra simulation pass (`recorded_passes != 1`),
  - mismatched precondition vs. direct generation toolpath counts or bounds,
  - non-empty generated count when zero toolpaths were expected (and zero generated count when positive cutting distance was expected),
  - missing or wrong error code on invalid simulation configuration rejection.
- Confirm `crates/chip-bdd/tests/honesty_guards/` passes **`18 / 18`** with **`0` allowlists**.

### 2.4 Coverage, Progression, Command Burndown, Step Graph, & Spec Synchronization
- Run single-pass `python3 scripts/bdd_coverage.py --update-ledger` and parallel `bdd-report --driver all --seed-offset 1 --seeds 2 --fail-on-unsupported --fail-on-ignored`.
- Register `p59-m1`–`p59-m5` in `scripts/update_progression.py`, verify `scripts/command_burndown.py` reports **`0 / 0 / 0 / 0` direct sites (`100.0%` routed across all 4 surfaces)**, refresh `docs/progression.html` and `docs/bdd-step-graph.html` (`--check`), update `docs/progression-analysis.md`, and run `python3 -m unittest discover -s scripts/tests -p 'test_*.py' -v`.
- Synchronize specifications (all paths verified against `specs/`):
  - [`specs/01-architecture.md`](../../specs/01-architecture.md) (`100.0%` Command/Query routing across all 4 surfaces, `0 / 0 / 0 / 0` direct sites, private `BddWorld::session`).
  - [`specs/06-simulation.md`](../../specs/06-simulation.md) (unified user-configured simulation routing via GUI Settings / CLI flags / MCP options; deletion of `simulate_setup_with_options_headless`).
  - [`specs/10-roadmap.md`](../../specs/10-roadmap.md) (mark Phase 59 `Shipped` / `Completed` with verified metrics).
  - [`specs/12-behavior-testing.md`](../../specs/12-behavior-testing.md) (`1,600` Active scenarios across `162` `.feature` files, `0` `@ignore`, `0` `@disabled`, `0` NYS, `0` BDD internal peeks across all `steps/` + `driver/`, `MAX_TOTAL_TRY_FNS <= 7`, and Phase 59 scoreboard).
  - [`plans/p059-bdd-query-completion-and-sim-honesty/000-overview.md`](000-overview.md) (record verified metrics & check off all Phase Exit Criteria).

- **New Dependencies:** None (`0` new external crates).

---

## 3. Streamlined Single-Pass Verification Gate (`AGENTS.md` §4)

```bash
# 1. Formatting, dual Clippy, & dual cargo-deny
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo fmt --all -- --check
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked --workspace --all-targets -- -D warnings
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo deny check
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo deny --no-default-features --features chip-gui/flatpak-portal check

# 2. Encapsulation guard (0/0/0/0 across all 4 surfaces) + deduplicated workspace tests + chip-bdd unit/meta/honesty guards
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-project --test command_encapsulation_guard
CARGO_TARGET_DIR=/workspace/cargo-target-cache WGPU_BACKEND=vulkan \
  cargo test --locked --workspace --exclude chip-bdd -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache \
  cargo test --locked -p chip-bdd --lib --test honesty_guards -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache \
  cargo test --locked -p chip-bdd --test behavior_scenarios -- \
    all_discovered_feature_steps_are_bound \
    all_feature_personas_are_defined \
    no_runner_mechanic_tags_in_feature_files \
    no_ambiguous_adjacent_contextual_ops

# 3. Single-pass Seed-0 4-driver correctness + live LLVM coverage + telemetry
CARGO_TARGET_DIR=/workspace/cargo-target-cache WGPU_BACKEND=vulkan \
  python3 scripts/bdd_coverage.py --update-ledger
python3 scripts/bdd_coverage.py --check-invariants --ledger docs/bdd-coverage.json

# 4. Zero-duplicate-seed-0 multi-seed fuzzing (Seeds 1 & 2, parallel 4t / prefix-partitioned)
CARGO_TARGET_DIR=/workspace/cargo-target-cache WGPU_BACKEND=vulkan \
  cargo run --release --locked -p chip-bdd --bin bdd-report -- \
    --driver all --seed-offset 1 --seeds 2 --fail-on-unsupported --fail-on-ignored

# 5. Command Burndown (0/0/0/0 = 100.0%), progression, step-graph --check, & Python unit suite
python3 scripts/command_burndown.py
python3 scripts/update_progression.py --update-html
python3 scripts/update_progression.py --check-step-stats-parity --check-coverage-ledger
python3 scripts/generate_bdd_step_graph.py --check
python3 -m unittest discover -s scripts/tests -p 'test_*.py' -v
```
