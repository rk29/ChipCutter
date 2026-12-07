# Milestone p38-m5 Implementation Plan — 3-Driver BDD Verification, Spec Sync, & Phase 38 Release Gate

## Goal

Complete Phase 38 end-to-end verification, specification synchronization, CLI skill alignment, and the full `AGENTS.md` §4 release gate across `specs/`, `skills/`, `plans/`, `behavior/`, and the entire Cargo workspace—ensuring all **198 Active BDD scenarios** (`190` pre-existing + `8` Phase 38) pass with **`0` `@ignore`** and **`0` `Not Yet Supported`** across `InProcess`, `CLI`, and `GUI`, verifying BDD step reuse targets via `scripts/update_progression.py`, and confirming zero regressions on Vulkan GPU `TriDexel` parity, desktop UI hygiene/stability, and license compliance.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-38-m5` / `../ChipCutter-wt-p38-m5`
- **Crates & Files:**
  - `specs/`:
    - `specs/06-simulation.md` — document `SurfaceFinishReport`, `SimStockColorMode::{CuttingSpeedHeatmap, FinishEstimateHeatmap}`, effective contact diameter $D_{\text{eff}}(\theta, \Delta z)$, rubbing/dwell/speed-spike classification, and the `rayon`-accelerated `SegmentBvh` post-pass architecture (preserving WebGPU's `8/8` buffer ceiling)
    - `specs/08-ui-viewport.md` — document the unified Simulation Timeline stock display modes (`Metallic`, `By Operation`, `Error Heatmap`, `Cutting Speed`, `Finish Estimate`), floating viewport colorbar legends, metrology finish card, and the Persistent Bottom Status Bar connected-agent indicator + `Settings -> MCP Server` live session summary
    - `specs/10-roadmap.md` — update Phase 38 heading from `(Planned — p38-m1–p38-m5)` to `(Completed — p38-m1–p38-m5)` with final verified 2–3 sentence summary and metrics
    - `specs/12-behavior-testing.md` — update BDD catalog counts (`198` Active scenarios, `0` `@ignore`, `0` `Not Yet Supported`) and record the post-`p38-m4` canonical step reuse metrics (`reuse %`, `reuse ratio`, canonical step library guidance)
    - `specs/13-mcp-automation.md` — document `McpSessionRegistry`, `Mcp-Session-Id` lifecycle, `DELETE /mcp` teardown, idle TTL expiration, sanitized `client_info`, `HttpServerHandle::session_snapshot()`, `simulate` `surface_finish` / `surface_finish_report`, and `gui_set_visibility` / `gui_get_session_state` `cutting_speed_heatmap` & `finish_heatmap` keys
  - `plans/p038-finish-heatmap-mcp-bdd/000-overview.md` — update Phase 38 status from `(Planned — p38-m1–p38-m5)` to `(Completed — p38-m1–p38-m5)` and record final verified milestone outcomes and metrics
  - `skills/chipcutter-cli/SKILL.md` — ensure `--surface-finish` and `surface_finish_report` guidance is fully synchronized with `chipcutter simulate`
  - `crates/chip-bdd/` & `crates/chip-gui/tests/` — close any final multi-seed flake, negative assertion test gap (Rule 4), or documentation link issue found during the release gate
- **New Dependencies:** None.
- **Invariants Preserved:**
  - All `AGENTS.md` §2 architectural invariants and §4 verification standards strictly green.
  - Zero `@ignore` scenarios and zero `Not Yet Supported` rows across all 3 BDD drivers.
  - Byte-for-byte parity on all existing golden G-code snapshots and lossless `schema_version = 1/2/3` `.chip.toml` / `.chipz` loading.
  - All relative Markdown links across `specs/10-roadmap.md`, `BACKLOG.md`, and `plans/p038-finish-heatmap-mcp-bdd/*.md` resolve cleanly.

---

## Proposed Changes

### 1. Specification & Skill Synchronization (`specs/`, `skills/`, `plans/`)
- Update `specs/06-simulation.md`, `specs/08-ui-viewport.md`, `specs/12-behavior-testing.md`, and `specs/13-mcp-automation.md` so every Phase 38 data contract, CLI flag, MCP schema field, GUI status bar state, and BDD metric matches shipped code verbatim.
- Synchronize `skills/chipcutter-cli/SKILL.md` and confirm `cli_docs_parity` + `cli_skill_parity` pass with zero drift.
- Mark `plans/p038-finish-heatmap-mcp-bdd/000-overview.md` and `specs/10-roadmap.md` Phase 38 entry `Completed — p38-m1–p38-m5` with final verified metrics.

### 2. Multi-Driver BDD & Progression Metric Audit
- Run `WGPU_BACKEND=vulkan CHIP_BDD_SEEDS=3 cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported --fail-on-ignored` and confirm `0` `@ignore`, `0` `Not Yet Supported`, and `198` Active scenarios across `InProcess`, `CLI`, and `GUI`.
- Inspect `scripts/update_progression.py` BDD reuse metrics to confirm `p38-m4` targets (`>= 12%` reuse, `>= 1.55×` ratio, `>= 100` fewer unique steps, `0` `I simulate ...` variations) hold across the final merged catalog.

### 3. Full `AGENTS.md` §4 Release Gate
- Execute formatting, Clippy (default and `flatpak-portal`), `cargo deny check` (default and `flatpak-portal`), Vulkan GPU `TriDexel` release parity, workspace unit/integration/hygiene/parity suites, and 3-driver BDD release verification cleanly with zero warnings and zero failures.

---

## BDD Scenarios Planned

- **Zero `@ignore` Verification Gate (all 8 incoming Phase 38 scenarios Active across all applicable drivers):**
  - `behavior/simulation/surface_speed_and_finish_heatmap.feature` (4 scenarios; scenarios 1–3 untagged in `p38-m1`, scenario 4 untagged in `p38-m2`):
    1. `Ball-nose finishing pass flags low-speed center-tip rubbing zones with quantitative surface speed and finish metrics`
    2. `Simultaneous 4th-axis rotary machining evaluates combined linear and rotary surface velocity for spikes and dwell zones`
    3. `Enabling surface cutting-speed and finish analysis leaves remaining-stock metrology and collision diagnostics unchanged`
    4. `Switching the 3D viewport between error, cutting-speed, and finish-estimate heatmaps updates the active display mode and legend cleanly`
  - `behavior/gui/mcp_agent_status_indicator.feature` (4 scenarios; all 4 untagged in `p38-m3`):
    5. `Starting the local automation server shows a listening status bar indicator with zero connected agents until an agent connects`
    6. `Connecting an automation agent updates the bottom status bar to indicate an active agent with sanitized client details`
    7. `Disconnecting an automation agent or letting an idle session expire reverts the bottom status bar to listening while keeping the server running`
    8. `Network-bound automation server with an active connected agent never exposes the access token in the status bar indicator or hover details`
- **Hard Gate:** `bdd-report --driver all --fail-on-unsupported --fail-on-ignored` must exit `0` (**0 `@ignore`**, **0 `Not Yet Supported`**) before Phase 38 is marked complete or released.

---

## Verification Plan

Run the complete `AGENTS.md` §4 verification gate:
1. `cargo fmt --all -- --check`
2. `cargo clippy --locked --workspace --all-targets -- -D warnings`
3. `cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings`
4. `cargo deny check`
5. `cargo deny --no-default-features --features chip-gui/flatpak-portal check`
6. `WGPU_BACKEND=vulkan cargo test --locked --workspace`
7. `WGPU_BACKEND=vulkan cargo test --release --locked -p chip-sim --features gpu-compute gpu_tridexel`
8. `cargo test --locked -p chip-cli --test cli_docs_parity --test cli_skill_parity`
9. `cargo test --locked -p chip-cli --bin chipcutter cli_parser_fits_inside_small_windows_stack`
10. `cargo test --locked -p chip-gui --test docs_samples_parity --test ui_hygiene_guards --test workspace_polish --test gui_mcp_e2e`
11. `cargo test --locked -p chip-mcp --test mcp_e2e`
12. All 3 BDD drivers + parity & zero-`@ignore` gate:
    - `CHIP_BDD_DRIVER=in-process cargo test --locked -p chip-bdd`
    - `CHIP_BDD_DRIVER=cli cargo test --locked -p chip-bdd`
    - `CHIP_BDD_DRIVER=gui WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd`
    - `WGPU_BACKEND=vulkan CHIP_BDD_SEEDS=3 cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported --fail-on-ignored`
13. BDD step reuse check:
    - `python3 scripts/update_progression.py` (confirm `>= 12%` reuse, `>= 1.55×` ratio, `>= 100` fewer unique steps)
