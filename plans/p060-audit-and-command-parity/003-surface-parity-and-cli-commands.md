[Phase 60 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Milestone p60-m3 — Cross-Surface Parity, Canonical Defaults, & Command Completeness

**Wave:** 3 *(Three disjoint parallel tracks `3A || 3B || 3C` after `p60-m2`, followed by one post-merge BDD DTO & bypass-site sync)*
**Branches / Worktrees:**
- **Track 3A (MCP):** `phase-60-m3-a` / `../ChipCutter-wt-p60-m3-a` (`crates/chip-mcp/` ONLY)
- **Track 3B (CLI):** `phase-60-m3-b` / `../ChipCutter-wt-p60-m3-b` (`crates/chip-cli/`, `docs/cli-reference.{md,html}`, `skills/chipcutter-cli/` ONLY)
- **Track 3C (GUI):** `phase-60-m3-c` / `../ChipCutter-wt-p60-m3-c` (`crates/chip-gui/` ONLY)
- **Post-Merge Sync:** runs on the Phase 60 integration branch after `3A` + `3B` + `3C` land (`crates/chip-bdd/src/driver/`, `crates/chip-bdd/src/steps/`, `crates/chip-{project,cam}/tests/`).

---

## 1. Bottom Line & Goal

Close every cross-surface bug, default mismatch, JSON schema divergence, and CLI/MCP/GUI command-parity gap in one parallel wave: wire all three surfaces onto `crates/chip-project/src/reports/` from `p60-m2`, add MCP `workholding_add(action="update")` (`56` core / `65` GUI tools preserved) and all `18` missing CLI commands (`size_of::<Cli>() <= 64`, `size_of::<Commands>() <= 32`), fix MCP `build_gcode` carryover, CLI `advisor fix --op`, Embedded GUI MCP `simulate`, GUI backplot `sim_error`, GUI `Validate Project Invariants`, and GUI bulk-replace/fan-out duplication.

---

## 2. Track 3A — Standalone MCP Parity & `UpdateFixture` (`crates/chip-mcp/` ONLY)

1. **`build_gcode` Carryover, Backend Default, & Custom-Post Warning (`crates/chip-mcp/src/executor/ops_pipeline.rs:976-1046`):**
   - When any setup in the project has `carryover_from_setup_id.is_some()`, execute `simulate_all_setups_with_parts` (`TriDexel` carryover chain) matching CLI `build` (`validate_sim_build.rs:1244-1261`) instead of simulating every setup independently on raw stock.
   - Default `backend` to `Auto` across `simulate`, `build_gcode`, and `verify_gcode` (deterministic fallback to CPU when no GPU adapter is present) instead of hardcoded `Cpu`; update tool schema descriptions in `crates/chip-mcp/src/catalog/tools_schema.rs` accordingly.
   - Emit custom-post provenance warnings in `build_gcode` matching CLI and GUI.
2. **`ImportedModel` Default Clearance (`crates/chip-mcp/src/executor/workholding_helpers.rs:896`):**
   - Replace hardcoded `2.0 mm` clearance with canonical `FixtureBody::default_imported_model` (`1.0 mm`), and derive all other fixture archetype defaults from `FixtureBody::default_*`.
3. **Close Sole MCP Command Gap — `UpdateFixture` (`crates/chip-mcp/src/catalog/tools_schema.rs:644-730`, `crates/chip-mcp/src/executor/setups_workholding.rs:678-974`):**
   - Extend existing `workholding_add` with `action: "update"` routing through `ProjectCommand::UpdateFixture` (accepting `fixture_id` plus editable pose/clearance/dimensions/name fields).
   - **Invariant:** Locked tool counts remain strictly **`56` core / `65` GUI** (`0` new tools added).
4. **`advisor_check` Scope Filters (`crates/chip-mcp/src/executor/op_config_advisor.rs` & `catalog/tools_schema.rs`):**
   - Add optional `setup` and `op` filter parameters to `advisor_check`, delegating to `ProjectMachinabilityReport::filter` (matching CLI `advisor check`).
5. **Canonical Report DTO Adoption (`crates/chip-mcp/src/executor/{ops_pipeline,backplot,op_config_advisor}.rs`):**
   - Emit `GenerateReportJson`, `ClExportBundle`, `BuildSummaryJson`, `AdvisorFixReportJson`, `VerifyGcodeReportJson`, and `ProjectSimReportJson` from `chip_project::reports::*`.
   - Delete duplicate `BackplotReport` tally code in `crates/chip-mcp/src/executor/backplot.rs:534-580` and duplicate `byte_len` field in `build_gcode`.
   - Update unit and integration tests under `crates/chip-mcp/tests/`.

---

## 3. Track 3B — CLI Defaults, `advisor fix`, Canonical DTOs, & `18` Missing Commands (`crates/chip-cli/`, `docs/cli-reference.*`, `skills/chipcutter-cli/` ONLY)

1. **`advisor fix --op` Fix (`crates/chip-cli/src/commands/advisor.rs:315`):**
   - Change `let apply_non_critical = args.all || args.op_filter.is_some();` to **`let apply_non_critical = args.all;`** (approved Option A) so `--op` acts strictly as a scope filter and `--all` is always required to apply Warning/Info fixes.
   - Replace manual severity filter/tally loops (`advisor.rs:131-178`) with `ProjectMachinabilityReport::{filter, recompute_counts}`.
2. **Canonical Fixture & Simulation Defaults (`commands/workholding.rs`, `commands/workholding_fixtures.rs`, `commands/validate_sim_build.rs`, `commands/verify_gcode.rs`):**
   - Derive fixture defaults from `FixtureBody::default_*` constructors rather than duplicated `default_value_t` raw literals (preserving identical CLI help/defaults where already matching canonical values).
   - Standardize simulation `--backend` default to `Auto` across `simulate`, `build`, and `verify-gcode` (with deterministic CPU fallback when no GPU adapter is available) and verify help descriptions match.
3. **Canonical Report DTO Adoption (`commands/{generate,validate_sim_build,advisor,verify_gcode}.rs`):**
   - Emit `GenerateReportJson`, `ClExportBundle`, `BuildSummaryJson`, `AdvisorFixReportJson`, `VerifyGcodeReportJson`, and `ProjectSimReportJson` from `chip_project::reports::*`.
   - Delete duplicate `BackplotReport` tally code in `commands/verify_gcode.rs:593-639`.
4. **Add All `18` Missing CLI Commands (Zero `ProjectCommand` Coverage Gaps):**
   - Every new subcommand uses boxed `Box<...Args>` + `#[inline(never)]` handlers to preserve **`size_of::<Cli>() <= 64`** and **`size_of::<Commands>() <= 32`** (`crates/chip-cli/src/main.rs:25-28`). Keep all files `<= 2,200` LOC (split `workholding.rs` or `op.rs` into sibling submodules if adding commands would push either above `2,000` LOC).

| Command Family | New CLI Subcommands / Flags (`18` Total) | Backing `ProjectCommand` |
| :--- | :--- | :--- |
| **Workholding (`7`)** | `workholding edit`, `workholding duplicate`, `workholding reorder`, `workholding set-auto-avoid`, `workholding remove --hardware-id`, `workholding edit-pin`, `workholding edit-plate-clamp` | `UpdateFixture`, `DuplicateFixture`, `ReorderFixture`, `SetSetupFixtureAutoAvoid`, `RemovePlateHardware`, `UpdatePlatePin`, `UpdatePlateClamp` |
| **Operations (`2`)** | `op set-tabs`, `op materialize-preset` | `ConfigureOperationTabs`, `MaterializeDerivedPreset` |
| **Keep-Outs (`3`)** | `keepout promote`, `keepout detach`, `keepout reorder` | `PromoteKeepoutToShared`, `DetachKeepoutFromShared`, `ReorderKeepout` |
| **Sketches (`5`)** | `sketch remove`, `sketch duplicate`, `sketch reorder`, `sketch edit`, `sketch duplicate-entity` | `RemoveSketch`, `DuplicateSketch`, `ReorderSketch`, `UpdateSketchProperties`, `DuplicateSketchEntity` |
| **Project (`1`)** | `project edit-model` | `UpdateModelMetadata` |

5. **CLI Reference & Agent Skill Synchronization:**
   - Regenerate `docs/cli-reference.md` and `docs/cli-reference.html` via `chip-cli` docgen.
   - Update `skills/chipcutter-cli/references/{workholding.md, operations-and-strategies.md, project-and-cad.md}` and `skills/chipcutter-cli/SKILL.md` for all `18` commands and `advisor fix --op` / `Auto` backend semantics.
   - Verify `cli_docs_parity` (`3/3`) and `cli_skill_parity` (`4/4`) pass.

---

## 4. Track 3C — Desktop GUI & Embedded GUI MCP Parity + Cleanup (`crates/chip-gui/` ONLY)

1. **Embedded GUI MCP `simulate` (`all_setups=false`) & `generate` DTO Alignment (`crates/chip-gui/src/app/mcp_bridge/jobs.rs:365,514-565,699-717`):**
   - Route single-setup `simulate` through `SimulationMetricsReport` + canonical `ProjectSimReportJson` (restoring all `18` omitted JSON fields and unifying `all_setups=false` with `all_setups=true` and Standalone MCP).
   - Forward `verify_tabs`, `probe_rays`, `rotary_u_zones`, `surface_finish`, `smooth_preview`, `tolerance_mm`, and `from_cl_bundle`.
   - Parse `engine`, `resolution`, and `backend` via `from_str_loose` (rejecting invalid strings with structured errors instead of silently falling back to `Heightmap`), defaulting `backend` to `Auto`.
   - Emit canonical `GenerateReportJson` and `ClExportBundle` from `mcp_bridge/jobs.rs`.
2. **Targeted Desktop GUI Bug & Helper Fixes:**
   - **Backplot `sim_error` under-count (`crates/chip-gui/src/app/backplot.rs:228-255,482-485`):** Delegate status/log tallies to canonical `BackplotReport::{warning_count, critical_error_count, fallback_warning_count, passed_strict, removed_volume_mm3}` so `sim_error` is counted accurately.
   - **Validation menu (`crates/chip-gui/src/app/menus.rs:586-590`):** Call `validate_project_with_machine_and_parts` instead of `validate_project` (matching CLI, MCP, and `headless_api/analysis.rs:230`).
   - **Multi-setup simulation rollups (`crates/chip-gui/src/panels/simulation/{ui.rs:987-996, mod.rs:1095-1155}`):** Delegate to `SimulationMetricsReport::build_multi_setup_summary` and `chip_stock::stock_kind_slug`.
   - **Machinability card (`crates/chip-gui/src/panels/operation_inspector/machinability_card.rs:46-48,396-405`):** Delegate severity count to `OperationMachinabilityReport::warning_or_critical_count`.
3. **Desktop GUI `Export All Setups…` Simulation Safety Gate (`crates/chip-gui/src/panels/gcode_preview.rs:515-532,777-835`):** *(Approved)*
   - Implement the pre-export simulation safety gate matching single-setup `Export G-Code…`: evaluate simulation state across every setup to be exported, blocking export when any setup has critical simulation errors/collisions and warning when any setup is unverified or stale, with an explicit override confirmation modal before writing multi-setup G-code files.
4. **GUI Bulk-Replace & Command-Construction Fan-Out Cleanup:**
   - **Keep `SyncProjectTools`** (retained for explicit project-local copy and load-time re-sync from the global/machine tool library in `p60-m4`, because `ToolLibraryModal` edits the global library while `ProjectToolInspector` is read-only); delete only the redundant no-op branch at `crates/chip-gui/src/panels/browser/mod.rs:718`.
   - **Retire dead `ReplaceSetupPartPlacements` fallback** at `crates/chip-gui/src/panels/setup_inspector/mod.rs:981` (viewport gizmos already execute granular `SetSetupPartPlacement`).
   - **Replace `ReplaceSetupFixtures` draft-diff fallback** (`crates/chip-gui/src/panels/setup_inspector/mod.rs:952,959`) with a granular `UpdateFixture` loop for changed fixtures.
   - **Keep `SetOperationBottomHeightWcs`**, deduplicating both GUI call sites (`measure_controller.rs` and `headless_api/measurement.rs:289`) via `ProjectTab::set_op_bottom_height_wcs`.
   - **Consolidate GUI command-construction fan-out helpers:**
     - `AddFixture` (`16` sites) -> shared helper on `ProjectTab` / `setup_inspector`
     - `UpdateProjectProperties` (`12` sites) -> `ProjectCommand::update_project_properties()` from `p60-m2`
     - `ConfigureSetupWcs` (`12` sites) -> shared WCS command builder helper
     - `AddSketchEntity` (`8` sites) & `UpdateSketchEntity` (`7` sites) -> shared sketch-entity command helpers

---

## 5. Post-Merge Integration Sync (After `3A` + `3B` + `3C` Merge)

Because `3A` and `3B` unify CLI and MCP JSON outputs onto `chip_project::reports::*`, run one short integration sync on the merged Phase 60 branch before `p60-m4`:
- Update `crates/chip-bdd/src/driver/cli/json_dto.rs` and `crates/chip-bdd/src/driver/mcp/json_dto.rs` to deserialize directly into `chip_project::reports::*` DTOs:
  - Fix `cli/json_dto.rs:913-925` (`SimDiagnosticCounts::from_diagnostics(&r.diagnostics)` instead of manual severity loop leaving per-kind counts at `0`).
  - Fix `cli/json_dto.rs:99-103,932` (`ActiveSimBackendInfo.adapter_name` instead of nonexistent `backend.name`).
- Replace the remaining `18` canonical-helper bypass sites audited in `codebase-audit-v059.md` §4.1 across `crates/chip-bdd/src/{driver/types.rs, driver/backplot_shared.rs, driver/{gui,in_process}/p44_m4_ops.rs, steps/fixture_plate.rs, steps/cam_rotary/rotary_hardening.rs, steps/simulation/{gpu_and_scrub.rs, setup_sim.rs}, *negative_tests.rs}` and `crates/chip-{project,cam}/tests/{workholding_e2e.rs, mesh_25d_cam_synergy.rs, vcarve_arc_torture.rs}`.

---

## 6. Invariants

- **Zero `.feature` file edits** (`git diff behavior/` is empty).
- **Exact MCP tool counts preserved:** `56` core / `65` GUI tools.
- **Exact CLI stack-size caps preserved:** `size_of::<Cli>() <= 64`, `size_of::<Commands>() <= 32`.
- **`command_encapsulation_guard` stays `6/6` PASS at `0 / 0 / 0 / 0` direct sites.**
- Every modified `.rs` file remains `<= 2,500` LOC.

---

## 7. Verification Commands

```bash
# Track 3A:
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-mcp -- --test-threads=4
# Track 3B:
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-cli -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-cli --test cli_docs_parity --test cli_skill_parity
# Track 3C:
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-gui -- --test-threads=4
# Post-merge full check:
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-project --test command_encapsulation_guard
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked --workspace --all-targets -- -D warnings
WGPU_BACKEND=vulkan CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported --fail-on-ignored
```
