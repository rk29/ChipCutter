[Phase 59 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p59-m3 — Composable Preconditions & Explicit `Then` Non-Empty Assertions

**Wave:** 2/3 *(Executes cleanly against `crates/chip-bdd/` after `p59-m2` lands, before `p59-m4`)*
**Branch / Worktree:** `phase-59-m3` / `../ChipCutter-wt-p59-m3`

---

## 1. Goal

Route all fragmented toolpath-generation `Given` preconditions (`85` lines across `26` `.feature` files) and `When I generate toolpaths...` actions (`184` lines across `51` `.feature` files) through one shared user-driver generation path without embedded side-work or `try_*` interceptors, and move implicit `outcome.generated.is_empty()` failure checks out of `When` into explicit `Then` verifiers — with **zero edits to pre-existing `.feature` files**.

---

## 2. Scope & Ownership

- **Crate Owned:** `crates/chip-bdd/` ONLY (`0` edits to pre-existing `.feature` files).

### 2.1 Unify All `Given` & `When` Toolpath Generation Paths
- Audit and unify the `4` existing `Given` toolpath-precondition bindings and the canonical `When` binding onto a single shared driver-backed helper (`steps::common::run_setup_toolpath_generation(world, setup_filter, op_filter) -> Result<DriverGenerateOutcome, StepError>`):
  1. `Given toolpaths have been generated for the setup` (`steps/project_dispatch_cache_p45/cache.rs:61`, `24` lines)
  2. `Given baseline toolpaths have been generated for the setup` (`steps/cam_3d/lifecycle_advisor.rs:35`, `43` lines)
  3. `Given baseline toolpaths have been generated for all setups` (`steps/p53_lifecycle_parity.rs:31`, `17` lines)
  4. `Given toolpaths have been generated and posted for the setup` (`steps/p50_ssot_parity.rs:219`, `1` line)
  5. `When I generate toolpaths for the setup` (`steps/cam.rs:27`, `184` lines)
- Every `Given` toolpath precondition calls the exact same user-driver generation helper as `When I generate toolpaths for the setup` (and `Given toolpaths have been generated and posted for the setup` composes the shared generation helper followed by the shared posting helper), ensuring zero behavioral divergence between precondition setup and direct `When` generation across all 4 drivers (`InProcess`, `CLI`, `GUI`, `MCP`).
- Preserve full `PrefixSnapshot` cache compatibility (`prefix_cache_eligible` stays `true` for pure-data `Given` preconditions).

### 2.2 Delete Hidden Side-Work & `try_generate_rotary_toolpaths`
- Delete `crate::steps::cam_rotary::try_generate_rotary_toolpaths` (`steps/cam_rotary/mod.rs:50` and its callsite at `steps/cam.rs:69`), routing `stepped_ceiling` and `rotary_cusp_quality` generation through declarative `ProjectDocument` setup/operation construction in their `Given` steps so canonical `When I generate toolpaths for the setup` generates all setups/operations uniformly without hidden rotary branch interception.
- Confirm any remaining hidden adaptive-fixture capture in `steps/cam.rs:115-129` is completely removed (with `AdaptiveFixtureState::resolved_fixtures` and `expected_fixture_clearance_z_wcs` retired if no longer read).
- Record `world.last_generate_outcome: Option<DriverGenerateSummary>` (generated op IDs, error count, warning count) on `BddWorld` whenever the shared generation helper runs so `Then` verifiers can inspect generation counts and errors explicitly.

### 2.3 Move Implicit `outcome.generated.is_empty()` Assertion Out of `When` Into `Then`
- Remove the implicit `if outcome.generated.is_empty() { return Err(...); }` check from `when_generate_toolpaths_for_setup` (`steps/cam.rs:105-111`), leaving `When I generate toolpaths for the setup` responsible strictly for executing generation and recording the structured `DriverGenerateSummary` (surfacing hard driver/execution errors only when `outcome.errors` is non-empty on positive-path steps, or recording errors cleanly when error-assertion `Then` steps inspect them).
- Audit every scenario that invokes `When I generate toolpaths for the setup` (`182` scenarios across `51` `.feature` files):
  - `163` scenarios already assert explicit toolpath, simulation, or G-code outcomes in `Then` (`query_toolpath_inspection`, `query_toolpath_summary`, `query_simulation_metrics`, or posted G-code verification — all of which fail cleanly if `generated` is empty).
  - Verify all **`19` remaining scenarios** whose `Then` prose does not explicitly mention toolpath/sim/G-code (e.g., CAM warnings, validation diagnostics, status transitions, or cache reuse) to confirm each `Then` handler asserts the exact expected generated/empty/error state explicitly and cannot pass vacuously on zero generated toolpaths.
- Add unit tests in `crates/chip-bdd/src/` verifying:
  - Running `When I generate toolpaths for the setup` on a setup with all operations suppressed returns `Ok(())` with `generated_count == 0` instead of failing inside `When`.
  - Downstream `Then` toolpath/summary verifiers fail deterministically when `generated_count == 0`.
  - `Given toolpaths have been generated for the setup` and `When I generate toolpaths for the setup` produce identical `ToolpathCache` hashes and `SetupToolpathSummaryReport` metrics on the same project.

---

## 3. Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-bdd --all-targets -- -D warnings
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-bdd --lib --test honesty_guards -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache WGPU_BACKEND=vulkan \
  cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported
```
