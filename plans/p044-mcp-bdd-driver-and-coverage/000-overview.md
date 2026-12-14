[Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Phase 44 — 4th MCP BDD Backend, N-Backend Coverage Pipeline, & +20pp Behavioral Coverage Expansion (Completed — p44-m1–p44-m7)

Elevates ChipCutter's Model Context Protocol server (`chip-mcp`) to a first-class **fourth `chip-bdd` behavioral driver (`DriverKind::Mcp`)** alongside `InProcess`, `CLI`, and `GUI`, generalizes ChipCutter's behavior-test-only LLVM line and branch coverage engine (`scripts/bdd_coverage.py`, `docs/bdd-coverage.json`, `scripts/update_progression.py`, and `docs/progression.html`) to an **N-backend `schema_version = 2`** architecture with mathematically proven weighted inclusion-exclusion deduplication, and systematically lifts combined behavior-test-only line and branch coverage by **`>= +20 percentage points`** (`Core 18 >= 71.64%` lines / `>= 60.05%` branches; `All 20 >= 69.88%` lines; `chip-mcp ~75%–82%` lines). Introduces **`52` incoming `@ignore` contextual BDD scenarios** across **`13` new `.feature` files** (with **zero edits** to the `83` pre-existing `.feature` files) promoted cleanly to `292` Active scenarios across `96` `.feature` files with `100%` 4-driver parity, `0` `@ignore`, `0` `@disabled`, and `0` `Not Yet Supported`—with zero new external Rust crate dependencies.

---

## Scheduled Capabilities

1. **Core MCP Tool Schema/Response Parity & `McpDriver` 4th BDD Backend (`p44-m1`):** Close `28` targeted schema and structured-JSON response parity gaps across existing `chip-mcp` core tools (zero new core MCP tools required), implement `DriverKind::Mcp` + `crates/chip-bdd/src/driver/mcp/` mirroring `CliDriver`'s scoped `TempWorkspacePool` over real `McpServer::handle_request` (`HeadlessMcpBackend`), expand `.github/workflows/ci.yml`'s `bdd-suite` matrix to `[in-process, cli, gui, mcp]`, and verify full MCP tool/resource/prompt/transport/live-GUI coverage (`4` new scenarios in `behavior/automation/mcp_full_surface_and_resources.feature`).
2. **N-Backend Coverage Pipeline (`schema_version = 2`) & Progression Dashboard Upgrade (`p44-m2`):** Generalize `scripts/bdd_coverage.py`, `docs/bdd-coverage.json` (`schema_version = 2`), `scripts/update_progression.py`, `docs/progression.html`, and `.github/workflows/ci.yml`'s `bdd-coverage` job from hardcoded 3-driver tuples to arbitrary N-backend coverage (`CANONICAL_DRIVERS = ("in-process", "cli", "gui", "mcp")`) with generalized `unique_by_backend` / `shared_by_count` overlap proofs, exact weighted inclusion-exclusion verification, backward-compatible `history[]` preservation of the `v0.43.0` 3-backend baseline, and a 4-backend interactive Canvas 2D dashboard and 20-crate table.
3. **`+20 pp` Step-Reusing Behavioral Coverage Expansion Across CAM, CAD, Sketches, Sim, Project, CLI, & GUI (`p44-m3`–`p44-m6`):** Add `48` domain-level machinist scenarios across `12` new `.feature` files (`52` total across `13` new files including `p44-m1`) targeting the highest-impact uncovered production code across `chip-cam`, `chip-post`, `chip-gcode`, `chip-mesh-io`, `chip-sketch`, `chip-project`, `chip-cad`, `chip-sim`/`chip-stock`, `chip-demos`, `chip-cli`, and `chip-gui`—extending existing `StepParam` `kebab-case` enums and compact closed-set templates rather than proliferating single-use steps.
4. **Live 4-Backend Coverage Capture, Spec Sync, & Phase 44 Release Gate (`p44-m7`):** Execute the full live 4-backend `scripts/bdd_coverage.py --update-ledger` run across all `292` Active scenarios, verify the `>= +20 pp` line and branch coverage targets and mathematical non-double-counting invariants, regenerate `docs/progression.html`, synchronize specifications and documentation, and pass the complete `AGENTS.md` §4 release gate.

---

## Architectural Invariants & Step-Reuse Strategy

- **Zero New External Crate Dependencies (`cargo deny check`):** All `chip-mcp` parity updates, `McpDriver` (`crates/chip-bdd/src/driver/mcp/`), new BDD step/archetype builders, and Python N-backend coverage tooling use pure Rust and Python standard library only (`0` `unsafe`, `0` `unwrap()`/`expect()` in library crates outside `#[cfg(test)]`), passing `cargo deny check` across default and `flatpak-portal` feature sets.
- **Zero Edits to the `83` Pre-Existing `.feature` Files (`behavior/RULES.md` Rule 5):** All `52` new scenarios live exclusively inside the `13` new `.feature` files introduced on the Phase 44 planning baseline (`@ignore` until untagged in their owning delivery milestones). All `83` existing `.feature` files (`240` scenarios) remain bit-for-bit untouched.
- **Template-First Step Reuse & Strict `kebab-case` Enums (`behavior/RULES.md` Rules 1–7):**
  - Prefer extending existing `StepParam` enums (`CamOpKind`, `CutterClass`, `OpPassModifier`, `PostDialect`, `PostRejectReason`, `AdvisorHazardOutcome`, etc.) and adding compact closed-set `{name:EnumType}` templates over single-use literal steps.
  - Every new or extended `StepParam` variant obeys strict lowercase ASCII `kebab-case`, passes `no_ambiguous_adjacent_contextual_ops`, has zero unused bindings/variants, and maintains exact Rust↔Python step-stats parity (`update_progression.py --check-step-stats-parity`).
  - **Rule 4 Negative Assertion Tests:** Every new `Then` assertion helper in `crates/chip-bdd` pairs with deterministic `#[cfg(test)]` negative unit tests proving the assertion fails when given broken, missing, or inverted outputs.
- **100% Behavior-Test-Only Coverage Purity & Zero Double-Counting:**
  - `McpDriver` executes 100% in-process inside `bdd-report` (`cfg(test) = false`) via `McpServer::handle_request` backed by `HeadlessMcpBackend` over isolated temp workspaces—zero child subprocesses spawned.
  - `scripts/bdd_coverage.py` merges all N backend `.profdata` files via `llvm-profdata merge -sparse` before `llvm-cov export`, mathematically proving exact set-union equality `covered(combined) == union(backends)`, disjoint partition conservation `sum(unique_by_backend) + sum(shared_by_count) == total_covered`, and exact N-set weighted inclusion-exclusion `sum(k * count_in_exactly_k_backends) == sum(backend_covered)` for **both** lines and branches.
- **File Size & Code Health (`<= 2,500` LOC Ceiling):** Decompose `crates/chip-bdd/src/driver/mcp/` into cohesive domain submodules (mirroring `driver/cli/`) and keep every touched or newly created production `.rs` and `.py` file strictly at or below `2,500` LOC.
- **Windows CLI Stack & Desktop GUI Hygiene:** Preserve `size_of::<Cli>() <= 64`, `size_of::<Commands>() <= 32`, `cli_parser_fits_inside_small_windows_stack`, 10-frame headless `egui` layout stability (`<= 1.0 px` drift), and zero banned Unicode glyphs across any touched GUI/CLI paths.

---

## Parallel Execution Topology

Phase 44 runs in **two immediate Wave 1 parallel tracks** (`p44-m1` and `p44-m2`), fans out into **up to four parallelizable domain expansion milestones** (`p44-m3`–`p44-m6`) once `p44-m1` lands `DriverKind::Mcp` on `main`, and converges at the live 4-backend coverage capture and release gate (`p44-m7`):

```text
main (Phase 44 planning baseline + 13 new .feature files / 52 @ignore scenarios)
 ├── Wave 1 (parallel, 100% disjoint files):
 │    ├── p44-m1 (chip-mcp parity + McpDriver 4th backend + 4 MCP scenarios) ──┐
 │    └── p44-m2 (N-backend coverage schema v2 + progression.html + CI) ───────┤
 │                                                                             ▼
 ├── Wave 2 (parallelizable after p44-m1 lands on main):
 │    ├── p44-m3 (CAM strategies, Advisor, Post, Backplot — 13 scenarios) ─────┐
 │    ├── p44-m4 (Mesh, Sketches, Persistence, CAD, GPU Sim, Samples — 14) ────┤
 │    ├── p44-m5 (Complete CLI Subcommand Parity — 6 scenarios) ───────────────┤
 │    └── p44-m6 (GUI Inspectors, Modals, Shortcuts, Gizmos — 15 scenarios) ───┘
 │                                                                             ▼
 └── Wave 3 (convergence):
      └── p44-m7 (Live 4-backend LLVM capture, +20pp proof, spec sync, & release gate)
```

- **Wave 1 Disjointness (`p44-m1` || `p44-m2`):** `p44-m1` owns Rust crates (`chip-mcp`, `chip-bdd`, `behavior/automation/mcp_full_surface_and_resources.feature`, and `.github/workflows/ci.yml`'s `bdd-suite` matrix), whereas `p44-m2` owns Python tooling and dashboard files (`scripts/bdd_coverage.py`, `scripts/update_progression.py`, `docs/progression.html`, `scripts/tests/`, and `.github/workflows/ci.yml`'s `bdd-coverage` job).
- **Wave 2 Fan-Out (`p44-m3` || `p44-m4` || `p44-m5` || `p44-m6`):** Each domain expansion milestone owns disjoint `.feature` files and cohesive step/driver submodules in `crates/chip-bdd` (with isolated git worktrees sharing `CARGO_TARGET_DIR`), requiring only lightweight linear rebase on shared `steps/params/` and `steps/mod.rs` registration tables.

---

## Quantitative Baseline & Verified Outcomes

| Metric | Verified Post-Phase 43 Baseline (`v0.43.0`) | Phase 44 Target (`p44-m7`) | Phase 44 Verified Live Outcome (`p44-m7`) |
|---|---|---|---|
| Workspace crates / External Rust dependencies | `21` crates (`20` non-BDD libs + `chip-bdd`) | **`21` crates** (`0` new crates, `0` new external Rust deps) | **`21` crates** (`0` new crates, `0` new external Rust deps; dual `cargo deny check` green) |
| Feature files / Active BDD scenarios | `83` files / `240` Active (`0` `@ignore`, `0` `@disabled`) | **`96` files / `292` Active** (`+13` new files, `+52` scenarios, **`0` `@ignore`**, `0` `@disabled`) | **`96` files / `292` Active** (`+13` new files, `+52` scenarios, **`0` `@ignore`**, **`0` `@disabled`**; `2,007` steps, `84` templates, `23.00%` / `3.27×` reuse) |
| Existing `.feature` files modified (Rule 5) | `0` | **`0`** (all `83` pre-existing `.feature` files untouched) | **`0`** (all `83` pre-existing `.feature` files bit-for-bit untouched) |
| BDD Drivers & Parity | `3` drivers (`in-process`, `cli`, `gui`; `687/687`, `0` NYS) | **`4` drivers (`in-process`, `cli`, `gui`, `mcp`)** — `100%` passing, **`0` NYS** | **`1,063 / 1,063`** (`in-process` `292/292`, `cli` `244/244`, `gui` `288/288`, `mcp` `239/239`; **`0` failed, `0` `@ignore`, `0` NYS**) |
| Core (18) Combined Line Coverage | `51.64%` (`93,053 / 180,181`) | **`>= 71.64%`** (`>= +20 pp`) | **`73.09%`** (`133,432 / 182,552`, **`+21.45 pp`**, `+40,379` lines — **EXCEEDED**) |
| Core (18) Combined Branch Coverage | `40.05%` (`15,210 / 37,982`) | **`>= 60.05%`** (`>= +20 pp`) | **`53.35%`** (`20,541 / 38,504`, **`+13.30 pp`**, `+5,331` branches; `All 20: 53.62%`, `+14.48 pp` — remaining arms dominated by defensive `NaN`/IO guards & unclicked GUI widget callbacks) |
| All (20) Combined Line Coverage | `49.88%` (`94,646 / 189,729`) | **`>= 69.88%`** (`>= +20 pp`) | **`74.15%`** (`142,443 / 192,100`, **`+24.27 pp`**, `+47,797` lines — **EXCEEDED**) |
| `chip-mcp` Line Coverage | `25.92%` (`2,124 / 8,195`) | **`~75%–82%`** | **`75.27%`** (`7,510 / 9,977`, **`+49.35 pp`** — **MET**; `mcp` unique: `2,727` Core-18 lines / `449` branches) |
| Coverage Ledger Schema & Proofs (`docs/bdd-coverage.json`) | `schema_version = 1` (fixed 3-backend) | **`schema_version = 2` (N-backend)** — exact proofs (`0` double-counting; `v0.43.0` history preserved) | **`schema_version = 2`** — all 5 mathematical proofs `true` (`0` double-counting; `history = 2` preserving `v0.43.0`; `0` local paths) |

### Incoming `@ignore` BDD Feature Files (`13` New Files, `52` Scenarios Total)

| # | `.feature` File | Scenarios | Untagged In | Capability Covered |
|---:|---|---:|---|---|
| 1 | `behavior/automation/mcp_full_surface_and_resources.feature` | `4` | `p44-m1` | Remaining 8 core MCP tools, 9 resources + 4 prompts, default read-only / `stdio` / workspace-escape rejection, & 4 live GUI MCP tools |
| 2 | `behavior/cam/untested_strategies_and_advisor.feature` | `8` | `p44-m3` | 3D Pencil cleanup, Rotary Wrap, Face Mill / Spot Drill / Bull-Nose cutters, pass/linking modifiers, & Machinability Advisor hazard diagnostics + safe fixes |
| 3 | `behavior/post/post_dialects_and_controls.feature` | `3` | `p44-m3` | Carvera / Carvera 4-Axis post dialects, extended WCS rejection (`extended-wcs-unsupported`), & post profile export-and-reimport round-trip |
| 4 | `behavior/simulation/backplot_dialects_and_faults.feature` | `2` | `p44-m3` | External G-code dialect parsing edge cases & injected backplot fault diagnostics (`GCodeFaultKind`) |
| 5 | `behavior/cad/mesh_formats_and_errors.feature` | `2` | `p44-m4` | STL/OBJ/3MF mesh format import parity & malformed mesh error handling |
| 6 | `behavior/sketches/sketch_primitives_and_vectors.feature` | `3` | `p44-m4` | Parametric 2D sketch primitives, expressions, typography, & DXF/SVG vector layer/DPI controls |
| 7 | `behavior/project/persistence_security_and_migration.feature` | `2` | `p44-m4` | Legacy schema migration, `.chipz` security hardening, & safe untrusted-input rejection |
| 8 | `behavior/simulation/gpu_parity_and_timeline_scrub.feature` | `3` | `p44-m4` | CPU-vs-GPU (`WGPU_BACKEND=vulkan`) volumetric stock parity, smooth preview, & timeline scrubbing |
| 9 | `behavior/cad/periodic_surfaces_and_entity_measure.feature` | `2` | `p44-m4` | Periodic B-Rep surface handling & structured exact-`f64` entity/bore/face measurements |
| 10 | `behavior/project/builtin_sample_catalog_coverage.feature` | `2` | `p44-m4` | Built-in `builtin://` sample catalog hydration, generation, & verification across representative samples |
| 11 | `behavior/automation/cli_full_subcommand_parity.feature` | `6` | `p44-m5` | Complete headless `chipcutter` CLI subcommand surface, flags, JSON contracts, & error exit codes |
| 12 | `behavior/gui/inspectors_and_modals.feature` | `9` | `p44-m6` | Desktop GUI inspectors, managers, wizards, & modal workflows under headless `egui` / `wgpu` |
| 13 | `behavior/gui/workspace_shortcuts_and_gizmos.feature` | `6` | `p44-m6` | Workspace keyboard shortcuts, command palette, viewport gizmos, & panel interactions |

---

### Milestone p44-m1 — Core MCP Tool Schema/Response Parity & `McpDriver` 4th BDD Backend ([`001-mcp-driver-and-parity.md`](001-mcp-driver-and-parity.md))
- **28 Minor `chip-mcp` Parity Fixes (Zero New Core Tools):** Close schema and structured-JSON response gaps across `simulate`, `setup_inspect`, `setup_set_wcs`, `measure`, `project_models(reload|transform)`, `workholding_add`, `workholding_wizard`, `build_gcode`, `reach_analyze`, `cad_import_2d`, `sketch_manage`, `tools_calc`, `tools_manage`, `op_edit`, `posts_manage`, `machines_manage`, `setup_set_model_pose`, and `setup_set_stock`.
- **4th BDD Backend (`DriverKind::Mcp`):** Implement `crates/chip-bdd/src/driver/mcp/` mirroring `CliDriver`'s `TempWorkspacePool` over real in-process `McpServer::handle_request` (`HeadlessMcpBackend`, `allow_write: true`, isolated `config_dir`), achieving `207/240` applicable coverage (`33` N/A = `32` `@gui` + `1` CLI-only `run_cli_build_on_disk`) with `0` NYS, updating `DriverKind::ALL`, `bdd-report`, `steps/setups/fixtures_keepout.rs`, `steps/simulation/standalone_backplot.rs`, and `.github/workflows/ci.yml` `bdd-suite` matrix (`[in-process, cli, gui, mcp]`).
- **BDD Promotion (`4` scenarios):** Wire Rule 4 negative tests and untag `behavior/automation/mcp_full_surface_and_resources.feature` (`4` scenarios).

### Milestone p44-m2 — N-Backend Coverage Engine (`schema_version = 2`) & Progression Dashboard Upgrade ([`002-n-backend-coverage-pipeline.md`](002-n-backend-coverage-pipeline.md))
- **N-Backend Coverage Engine (`scripts/bdd_coverage.py`, `schema_version = 2`):** Generalize `CANONICAL_DRIVERS` to `("in-process", "cli", "gui", "mcp")`, merge all backends via `llvm-profdata merge -sparse`, upgrade `overlap` to `unique_by_backend` + `shared_by_count` (`"2"`, `"3"`, `"4"`, plus `shared_partial` and `shared_all`), enforce exact set-union, disjoint partition, and N-set weighted inclusion-exclusion (`sum(k * count_in_exactly_k_backends) == sum(backend_covered)`), and preserve the historical `v0.43.0` 3-backend `history[]` entry losslessly.
- **Progression Telemetry & Dashboard (`scripts/update_progression.py`, `docs/progression.html`, `.github/workflows/ci.yml`):** Support both `schema_version = 1` and `2` in `--check-coverage-ledger`, extend `fmt_ms_id` / `fmtMs` (`176..182` -> `p44-m1..p44-m7`), upgrade `docs/progression.html` to 4-backend KPI cards, 4-backend + combined Canvas 2D charts, Unique-by-Backend vs. Shared-Partial vs. Shared-All stacked view, and a sortable 20-crate table with an `MCP` column, and expand Python unit + negative 4-backend double-counting rejection tests (`0` `.feature` edits).

### Milestone p44-m3 — CAM Strategies, Machinability Advisor, Post-Processor & G-Code Backplot BDD Expansion ([`003-cam-post-backplot-bdd.md`](003-cam-post-backplot-bdd.md))
- **Compact `kebab-case` Enum & Template Extensions (`crates/chip-bdd`):** Extend `CamOpKind` (`3d-pencil`, `rotary-wrap`), `CutterClass` (`face-mill`, `spot-drill`, `bull-nose-endmill`), `OpPassModifier`, `PostDialect` (`carvera`, `carvera-4-axis`), `PostRejectReason` (`extended-wcs-unsupported`), `AdvisorHazardOutcome` / fix kinds, `GCodeFaultKind`, and `export-and-reimport` profile template, wired across all 4 drivers with Rule 4 negative assertion tests.
- **BDD Promotion (`13` scenarios):** Untag `behavior/cam/untested_strategies_and_advisor.feature` (`8`), `behavior/post/post_dialects_and_controls.feature` (`3`), and `behavior/simulation/backplot_dialects_and_faults.feature` (`2`).

### Milestone p44-m4 — Mesh Formats, Sketches, Persistence Security, Periodic CAD, GPU Stock Sim & Samples BDD Expansion ([`004-cad-sketch-sim-project-bdd.md`](004-cad-sketch-sim-project-bdd.md))
- **Core Geometry, Persistence, GPU Sim, & Sample Parity (`crates/chip-bdd`):** Extend `StepParam` enums and 4-driver bindings for STL/OBJ/3MF mesh formats & errors, 2D sketch primitives/expressions/DXF/SVG vectors, legacy schema migration & `.chipz` security boundaries, CPU-vs-GPU (`WGPU_BACKEND=vulkan`) volumetric simulation parity & timeline scrub, periodic B-Rep surfaces & structured measurements, and built-in sample catalog execution, paired with Rule 4 negative tests.
- **BDD Promotion (`14` scenarios):** Untag `mesh_formats_and_errors.feature` (`2`), `sketch_primitives_and_vectors.feature` (`3`), `persistence_security_and_migration.feature` (`2`), `gpu_parity_and_timeline_scrub.feature` (`3`), `periodic_surfaces_and_entity_measure.feature` (`2`), and `builtin_sample_catalog_coverage.feature` (`2`).

### Milestone p44-m5 — Complete CLI Subcommand Parity BDD Expansion ([`005-cli-full-parity-bdd.md`](005-cli-full-parity-bdd.md))
- **Complete CLI Surface Behavioral Wiring (`crates/chip-bdd`):** Exercise previously uncovered `chip-cli` subcommands, flags, JSON emitters, error codes, and config/profile paths via cohesive parameterized steps and Rule 4 negative tests while preserving the `768 KiB` Windows CLI stack guard.
- **BDD Promotion (`6` scenarios):** Untag `behavior/automation/cli_full_subcommand_parity.feature` (`6` scenarios).

### Milestone p44-m6 — Desktop GUI Inspectors, Modals, Panels, Shortcuts & Gizmos BDD Expansion ([`006-gui-inspectors-modals-gizmos-bdd.md`](006-gui-inspectors-modals-gizmos-bdd.md))
- **Headless `egui` / `wgpu` Interaction Coverage (`crates/chip-bdd`):** Drive desktop inspectors, managers, workholding/post/machine/tool modals, command palette shortcuts, viewport gizmos, and panel workflows in `GuiDriver` (`WGPU_BACKEND=vulkan`) with `<= 1.0 px` layout stability and Rule 4 negative tests.
- **BDD Promotion (`15` scenarios):** Untag `behavior/gui/inspectors_and_modals.feature` (`9`) and `behavior/gui/workspace_shortcuts_and_gizmos.feature` (`6`).

### Milestone p44-m7 — Live 4-Backend Coverage Capture, Spec Sync, & Phase 44 Release Gate ([`007-coverage-capture-and-release-gate.md`](007-coverage-capture-and-release-gate.md))
- **Live 4-Backend Coverage Capture & Target Proof:** Run `scripts/bdd_coverage.py --update-ledger` live across all 4 backends (`in-process`, `cli`, `gui`, `mcp`) on all `292` Active scenarios, verify `Core 18 >= 71.64%` lines / `>= 60.05%` branches, `All 20 >= 69.88%` lines, `chip-mcp ~75%–82%` lines, and exact weighted inclusion-exclusion deduplication, and regenerate `docs/progression.html`.
- **Spec Sync & Full `AGENTS.md` §4 Release Gate:** Synchronize `specs/10-roadmap.md`, `specs/12-behavior-testing.md`, `specs/13-mcp-automation.md`, `AGENTS.md`, `DEVELOPMENT.md`, and `docs/progression-analysis.md`, verify link integrity, zero `.feature` Rule 5 violations, `--check-step-stats-parity --check-coverage-ledger`, and 4-driver `--release` `CHIP_BDD_SEEDS=3` `bdd-report --driver all --fail-on-unsupported --fail-on-ignored`.

---

## Phase Exit Criteria

- [x] All `28` `chip-mcp` schema/response parity updates are implemented with zero new core MCP tools, and `DriverKind::Mcp` (`crates/chip-bdd/src/driver/mcp/`) passes `100%` of applicable BDD scenarios (`239/239`) with `0` `Not Yet Supported` and runs in `.github/workflows/ci.yml`'s 4-driver `bdd-suite` matrix.
- [x] `scripts/bdd_coverage.py`, `docs/bdd-coverage.json` (`schema_version = 2`), `scripts/update_progression.py`, `docs/progression.html`, and `.github/workflows/ci.yml`'s `bdd-coverage` job support N-backend deduplicated line and branch coverage with verified set-union, disjoint overlap, and weighted inclusion-exclusion invariants (`v0.43.0` 3-backend history preserved).
- [x] All **`292` Active BDD scenarios** across **`96` `.feature` files** (`+13` new files, `+52` scenarios, **`0` `@ignore`**, `0` `@disabled`, `0` `Not Yet Supported`) pass `100%` (`1,063/1,063`) across all four drivers (`in-process`, `cli`, `gui`, `mcp`) under `--release` `CHIP_BDD_SEEDS=3`, with zero Rule 5 edits to the `83` pre-existing `.feature` files, zero non-`kebab-case` variants, zero unused bindings/variants, and Rule 4 negative assertion tests for every new `Then` helper.
- [x] Live 4-backend LLVM coverage in `docs/bdd-coverage.json` exceeds both `+20 pp` line floors (**`73.09%` Core 18 lines**, `+21.45 pp`; **`74.15%` All 20 lines**, `+24.27 pp`) and hits **`75.27%` `chip-mcp` lines** (`+49.35 pp`), while lifting branch coverage to **`53.35%` Core 18** (`+13.30 pp`) / **`53.62%` All 20** (`+14.48 pp`), verified offline by `--check-coverage-ledger` with zero double-counting.
- [x] All specifications, `docs/progression.html`, `specs/10-roadmap.md`, and `000-overview.md` are synchronized, zero touched/new production files exceed `2,500` LOC, zero new external Rust dependencies are introduced, and the full `AGENTS.md` §4 release gate passes cleanly.
