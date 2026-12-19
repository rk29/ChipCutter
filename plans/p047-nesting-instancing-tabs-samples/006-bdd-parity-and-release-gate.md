# Milestone p47-m6 Implementation Plan — 4-Driver BDD Parity, Honesty Guards, Coverage Refresh, & Release Gate

## Goal

First split pure DTO and helper definitions out of `crates/chip-bdd/src/driver/mod.rs` (currently `2,498` LOC) so it drops well below `2,300` LOC before adding Phase 47 driver methods; then promote all **`19` incoming `@ignore` scenarios** across the **`5` new `.feature` files** to `100%` Active 4-driver parity (`InProcess`, `CLI`, `GUI`, `MCP`) strictly adhering to `behavior/RULES.md` Rules 1–9. Pair every new `Then` assertion helper with Rule 4 negative unit tests in `p47_negative_tests.rs`, verify `honesty_guards.rs` (`8/8` passing, zero allowlist additions), confirm live 4-backend LLVM coverage maintains **`20/20` crates `>= 80.0%`**, refresh `docs/bdd-coverage.json` and `docs/progression.html`, synchronize all affected subsystem specifications, and pass the complete `AGENTS.md` §4 release gate.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-47-m6` / `../ChipCutter-wt-p47-m6` (Wave 3 — converges after Wave 1 `p47-m1`/`p47-m2`/`p47-m3` and Wave 2 `p47-m4`/`p47-m5` land on the phase branch)
- **Crates & Files Owned:**
  - `crates/chip-bdd/src/driver/`:
    - **Step 0 (Mandatory Pre-Flight LOC Split):** Extract pure driver DTO structs/enums currently in `driver/mod.rs` (`2,498` LOC, lines `253–1088` and trailing DTOs) into `crates/chip-bdd/src/driver/types.rs` (re-exported cleanly via `pub use types::*;` in `driver/mod.rs`), and place all new Phase 47 DTOs in `crates/chip-bdd/src/driver/p47_types.rs` — dropping `driver/mod.rs` to ~`1,700` LOC (`<< 2,300` LOC ceiling) with zero external API breakage.
    - `mod.rs`, `in_process/`, `cli/`, `gui/`, `mcp/` — implement clean, atomic `BddDriver` methods for patterned model instancing, reflection mirroring, 2D sheet nesting, shared holding tabs, built-in sample zero-warning audits, and multi-project desktop tabs.
  - `crates/chip-bdd/src/steps/`:
    - Wire clean, parameterized `kebab-case` step definitions routing strictly through `world.driver` (zero hand-rolled `match world.driver_kind`, zero no-op steps, zero `in_process` delegation in `GuiDriver`, zero `app.project_mut()` Rule 7 shortcuts).
    - Add `crates/chip-bdd/src/steps/p47_negative_tests.rs` containing deterministic `#[cfg(test)]` Rule 4 negative unit tests proving every new `Then` assertion helper fails cleanly on violated invariants.
  - `behavior/` (`5` incoming `.feature` files, `19` scenarios total, plus **`1` explicit user-approved Rule 5 update**; **zero edits** to the remaining `125` pre-existing `.feature` files):
    1. `behavior/setups/patterned_model_instancing.feature` (`4` scenarios) — untag `@ignore`
    2. `behavior/setups/sheet_nesting_and_shared_tabs.feature` (`5` scenarios) — untag `@ignore`
    3. `behavior/gui/tabbed_multi_project_workspace.feature` (`5` scenarios, `@gui`) — untag `@ignore` (wired for the zero-tab main-window Welcome View lifecycle, tab isolation, duplicate-path focus, individual/`Close All Tabs` dirty prompts returning to the Welcome screen, and Light/Dark tab bar stability)
    4. `behavior/gui/nesting_patterns_and_shared_tabs_ui.feature` (`3` scenarios, `@gui`) — untag `@ignore`
    5. `behavior/project/builtin_sample_zero_warnings.feature` (`2` scenarios) — untag `@ignore`
    6. **User-Approved Rule 5 Update (`behavior/gui/workspace_shortcuts_and_gizmos.feature`):** Update Scenario `"Welcome dialog opens a built-in sample project into the workspace, tracks recent projects, and fits the 3D viewport camera"` (and the feature header mention of `Welcome Dialog`) to launch a built-in sample directly from the zero-tab main-window Welcome screen (creating the first workspace tab, recording it in recent projects, and fitting the 3D viewport camera) because the floating Welcome dialog modal is eliminated in `p47-m3`. *(Note: `behavior/gui/app_shell_menus_and_picking.feature` Scenario 6 already says `"Welcome screen"` and needs zero `.feature` edits — only `GuiDriver` step wiring to drive the embedded zero-tab Welcome View instead of the removed modal.)*
  - Specifications, Coverage, & Progression Docs:
    - `specs/03-setups-wcs.md`, `specs/05-operations.md`, `specs/08-ui-viewport.md`, `specs/09-persistence-cli.md`, `specs/10-roadmap.md`, `specs/12-behavior-testing.md`, `specs/13-mcp-automation.md`
    - `docs/bdd-coverage.json`, `docs/progression.html`, `docs/progression-analysis.md`
    - `plans/p047-nesting-instancing-tabs-samples/000-overview.md` (mark `Completed`, record verified Phase 47 metrics, and check off all Phase Exit Criteria)
- **New Dependencies:** None (`0` new external crates).
- **Invariants Preserved:**
  - Only `1` explicit user-approved Rule 5 edit to pre-existing `.feature` files (`behavior/gui/workspace_shortcuts_and_gizmos.feature`, Welcome dialog → zero-tab main-window Welcome screen); zero edits to the other `125` pre-existing `.feature` files (`behavior/RULES.md` Rule 5).
  - `crates/chip-bdd/tests/honesty_guards.rs` passes `8/8` with zero allowlist additions (`0` `fn try_*` side-channels, `0` macro-enum regressions, `0` `world.driver` bypasses, `0` Rule 7 shortcuts).
  - `GuiDriver` drives real rendered `egui` widgets/events (tab bar clicks, `Ctrl+T`/`Ctrl+W`, close-all modal buttons, Setup Inspector pattern/nesting controls, mirror toggles, Contour2D shared-tab checkbox) with zero `in_process` delegation.
  - All `20/20` non-BDD workspace crates remain `>= 80.0%` combined behavior-test-only LLVM line coverage with `5/5` mathematical deduplication proofs passing (`0` double-counting).
  - Zero production `.rs` files exceed `2,500` LOC (`driver/mod.rs` strictly `< 2,300` LOC).

---

## Proposed Execution Steps

### 1. Pre-Flight `driver/mod.rs` LOC Split (`2,498` → `< 2,300` LOC)

1. Move pure DTO structs/enums from `crates/chip-bdd/src/driver/mod.rs` into `crates/chip-bdd/src/driver/types.rs` and re-export with `pub use types::*;`.
2. Create `crates/chip-bdd/src/driver/p47_types.rs` for Phase 47 request/observation DTOs (`DriverPartPatternRequest`, `DriverSheetNestRequest`, `DriverSheetNestReport`, `DriverSharedTabVerification`, `DriverWorkspaceTabsSnapshot`, `DriverSampleAuditReport`).
3. Verify `cargo test --locked -p chip-bdd --lib` and confirm `wc -l crates/chip-bdd/src/driver/mod.rs` is well below `2,300` LOC before adding any new `BddDriver` methods.

### 2. 4-Driver Step Wiring & Rule 4 Negative Tests

1. Implement new atomic `BddDriver` methods across all applicable drivers:
   - **Patterned Instancing & Mirroring (`patterned_model_instancing.feature`):** `InProcess` (`apply_part_pattern`, `compose_setup_cad_document`), `CLI` (`setup pattern-parts`, `setup set-part-pose --mirror-x/--mirror-y`), `GUI` (`SetupInspector` Pattern card & `PartPlacementsCard` mirror toggles), and `MCP` (`setup_pattern_parts`, `setup_set_part_pose`).
   - **2D Sheet Nesting & Shared Holding Tabs (`sheet_nesting_and_shared_tabs.feature`):** `InProcess` (`nest_setup_parts_on_sheet`, `Contour2D` + `chip-sim`), `CLI` (`setup nest-sheet`, Contour2D `--shared-tabs`, `sim`), `GUI` (`SetupInspector` Nesting card, Contour2D `Shared Holding Tabs`, simulation), and `MCP` (`setup_nest_sheet`, `op_configure`, `sim_verify`).
   - **Built-In Sample Zero-Warning Audit (`builtin_sample_zero_warnings.feature`):** `InProcess`, `CLI`, `GUI`, and `MCP` verification of wood/V-carve, helical-bore, rotary, and full 50-sample catalog zero-warning guarantees.
   - **Tabbed Multi-Project Workspace (`tabbed_multi_project_workspace.feature`, `@gui`), Welcome View Parity (`workspace_shortcuts_and_gizmos.feature` Rule 5 update & `app_shell_menus_and_picking.feature` `GuiDriver` wiring), & Nesting/Patterns/Tabs UI (`nesting_patterns_and_shared_tabs_ui.feature`, `@gui`):** Real rendered headless `egui` widget/event interaction inside `GuiDriver` covering the zero-tab main-window Welcome View (confirming no separate Welcome dialog modal, opening first project/sample creates the first workspace tab), tab bar clicks, `+`, `x`, `Close All Tabs` modal confirmation returning cleanly to the zero-tab Welcome View, Dark/Light 10-frame layout stability, and atomic Undo/Redo.
2. Add `crates/chip-bdd/src/steps/p47_negative_tests.rs` verifying every new `Then` assertion helper fails with a clear error when presented with negative/violated observations (e.g., flipped reflection normal, unplaced overflow mismatch, severed shared bridge, leaked dirty tab state, unexpected Welcome dialog modal or non-empty tab state after closing final tab, unexempted sample warning).
3. Apply the user-approved Rule 5 update to `behavior/gui/workspace_shortcuts_and_gizmos.feature` and remove `@ignore` from all `19` scenarios across the `5` new `.feature` files.

### 3. Honesty Guards & 4-Driver Parity Verification

- `cargo test --locked -p chip-bdd --test honesty_guards` (`8/8` passing, zero allowlist additions).
- `cargo test --locked -p chip-bdd --lib` (including `p47_negative_tests.rs`).
- `WGPU_BACKEND=vulkan CHIP_BDD_SEEDS=3 cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported --fail-on-ignored` — confirm **`505` Active scenarios** across **`131` `.feature` files** (`0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported`, `100%` pass rate across all 4 drivers).

### 4. Live 4-Backend LLVM Coverage & Progression Refresh

- Run `python3 scripts/bdd_coverage.py --update-ledger` across all 4 backends (`in-process`, `cli`, `gui`, `mcp`).
- Verify `python3 scripts/bdd_coverage.py --check-invariants --ledger docs/bdd-coverage.json` (`5/5` proofs passing, all `20/20` crates `>= 80.0%` combined line coverage).
- Run `python3 scripts/update_progression.py --check-step-stats-parity --check-coverage-ledger` and `python3 scripts/update_progression.py --update-html`, and update `docs/progression-analysis.md`.

### 5. Spec Sync & Full `AGENTS.md` §4 Release Gate

- Synchronize `specs/03-setups-wcs.md`, `specs/05-operations.md`, `specs/08-ui-viewport.md`, `specs/09-persistence-cli.md`, `specs/10-roadmap.md`, `specs/12-behavior-testing.md`, `specs/13-mcp-automation.md`, and `plans/p047-nesting-instancing-tabs-samples/000-overview.md`.
- Pass every `AGENTS.md` §4 gate check cleanly:
  - `cargo fmt --all -- --check`
  - `cargo clippy --locked --workspace --all-targets -- -D warnings`
  - `cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings`
  - `WGPU_BACKEND=vulkan cargo test --locked --workspace`
  - `CHIP_BDD_DRIVER=in-process cargo test --locked -p chip-bdd`
  - `CHIP_BDD_DRIVER=cli cargo test --locked -p chip-bdd`
  - `CHIP_BDD_DRIVER=gui WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd`
  - `CHIP_BDD_DRIVER=mcp cargo test --locked -p chip-bdd`
  - `WGPU_BACKEND=vulkan CHIP_BDD_SEEDS=3 cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported --fail-on-ignored`
  - `python3 -m unittest discover -s scripts/tests -p 'test_*.py' -v` (`60+` Python tests)
  - `cargo deny check` and `cargo deny --no-default-features --features chip-gui/flatpak-portal check`
  - Verify `0` production `.rs` files across the workspace exceed `2,500` LOC.
