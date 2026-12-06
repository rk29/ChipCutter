# Milestone 145 Implementation Plan — 3-Driver BDD Coverage, GUI Integration Verification, Spec Sync, & Phase 37 Release Gate

## Goal

Complete Phase 37 end-to-end verification, behavioral test coverage, GUI integration validation, and specification synchronization across `behavior/`, `chip-bdd`, `chip-gui`, `chip-cli`, `chip-mcp`, and `specs/`:
1. **3-Driver BDD Verification & Zero-`@ignore` Enforcement (`179` → `190` Active Scenarios):** Complete multi-driver verification (`CHIP_BDD_SEEDS=3`), negative step-library unit tests (Rule 4), and any final binding polish across all **11 Phase 37 scenarios** authored at planning time across `behavior/setups/expanded_workholding_fixtures.feature` (5), `behavior/project/builtin_sample_persistence.feature` (2), and `behavior/gui/workspace_polish_and_status_bar.feature` (4), enforcing **`bdd-report --driver all --fail-on-unsupported --fail-on-ignored`** (**`0` `@ignore` remaining**, **`0` `Not Yet Supported`**, and **ZERO edits to pre-existing `.feature` files** per Rule 5).
2. **GUI Integration Verification (`7.1`, `7.2`, `7.4`):** Add dedicated headless GUI integration tests verifying Sample Projects Gallery 30-frame Dark/Light stability & lazy JPEG thumbnail decode, Reset & Fit Isometric Camera across every load path (and preservation on `ReloadRebind`), and Persistent Bottom Status Bar stability, job progress/cancel, dirty badge, and clickable MCP toggle (including mandatory network-token Settings redirect).
3. **Full Specification Sync & `AGENTS.md` §4 Release Gate:** Synchronize `specs/{03,08,09,10,12,13}*.md` (marking Phase 37 `Completed — M141–M145`) and pass every check in `AGENTS.md` §4 cleanly.

---

## Scope & Ownership

- **Crates & Files:**
  - `behavior/` & `chip-bdd`:
    - Verify all **11 Phase 37 scenarios** across `behavior/setups/expanded_workholding_fixtures.feature` (5), `behavior/project/builtin_sample_persistence.feature` (2), and `behavior/gui/workspace_polish_and_status_bar.feature` (4) are untagged (zero `@ignore` remaining; zero edits to any pre-existing `.feature` file!)
    - `crates/chip-bdd/src/tests.rs` & `crates/chip-bdd/src/steps/` — add negative assertion unit tests (Rule 4) for new Phase 37 assertion steps and close any remaining multi-seed or cross-driver edge cases across `InProcess`, `CLI`, and `GUI`
  - `chip-gui`:
    - `crates/chip-gui/tests/phase37_workspace_polish.rs` *(NEW)* — headless GUI integration suite covering:
      - `7.1` Sample Projects Gallery visual card grid: 30-frame stability (`<= 1.0 px` outer-rect drift in Dark & Light themes across category switches and search filtering), lazy thumbnail decode for all 33 catalog cards, and 0-match empty state recovery
      - `7.2` Reset & Fit Isometric Camera: verifies prior pan/zoom/orbit is completely cleared and camera frames the full workspace (model + stock + enabled fixtures) in `StandardView::Isometric` across project open, `.chipz` open, built-in sample open, and MCP `project_open` / `samples_manage(load)`—while verifying `LoadPurpose::ReloadRebind` preserves custom user orbit/pan/zoom
      - `7.4` Persistent Bottom Status Bar: 30-frame Dark/Light height stability (`<= 1.0 px`), active job progress + inline `Cancel` visibility, dirty/saved indicator sync, setup/WCS/units/sim-backend telemetry readout, and clickable MCP toggle (starts/stops cleanly on loopback `127.0.0.1`, and redirects to `SettingsSection::McpServer` without starting when network mode `0.0.0.0` lacks a bearer token)
  - `specs/`:
    - `specs/03-setups-wcs.md` — mark Phase 37 workholding additions (`VisePreset::InceptionLowProfile`, `FixtureKind::VBlock`, `FixtureKind::ParallelsPair`, `FixtureKind::SetupBlock123`) `Completed`
    - `specs/08-ui-viewport.md` — mark Phase 37 Sample Projects Gallery redesign (`7.1`), Reset & Fit Isometric Camera (`7.2`), and Persistent Bottom Status Bar with clickable MCP toggle (`7.4`) `Completed`
    - `specs/09-persistence-cli.md` — mark Phase 37 `builtin://sample/<slug>/<asset>` persistence + `.chipz` materialization (`7.3`) and new `workholding` CLI subcommands (`4.5`–`4.7`) `Completed`
    - `specs/10-roadmap.md` — update Phase 37 heading from `(Planned — M141–M145)` to `(Completed — M141–M145)` with final verified metrics
    - `specs/12-behavior-testing.md` — update BDD scoreboard to `190` Active scenarios (`0` `@ignore`, `0` `Not Yet Supported`) across 9 domain directories (`in-process: 190/190`, `cli: 170/170` applicable + `20` N/A, `gui: 189/189` applicable + `1` N/A)
    - `specs/13-mcp-automation.md` — mark Phase 37 `workholding_add` extensions (`vblock`, `parallels`, `block_123`, `inception_low_profile`) and Bottom Status Bar clickable MCP toggle `Implemented`
- **New External Dependencies:** None.
- **Invariants Preserved:**
  - Strict Rule 5: **ZERO edits** to any pre-existing `.feature` file under `behavior/`.
  - Strict Rule 1: Setup dimensions, stock sizes, and fixture parameters in new scenarios are generated dynamically via `GenCtx` within valid domain constraints (zero arbitrary hardcoded literals in Gherkin prose).
  - Strict Rule 6: All new scenarios use `As a CNC Machinist` and stay strictly within `behavior/personas/cnc-machinist.md` vocabulary (zero internal Rust/BVH/wgpu/Tri-Dexel/URI implementation jargon in `.feature` prose).
  - Byte-for-byte parity on all existing `v1`–`v4` golden G-code snapshots.
  - Zero `unsafe`, zero `unwrap()`/`expect()` in library crates.

---

## Proposed Changes

### 1. Multi-Driver BDD Hardening & Zero-`@ignore` Gate (`behavior/`, `chip-bdd`)
- Confirm all **11 Phase 37 scenarios** (authored `@ignore` at planning time and untagged in M142–M144) pass deterministically across `CHIP_BDD_SEEDS=3` on every applicable driver:
  - **`behavior/setups/expanded_workholding_fixtures.feature` (5 scenarios — `InProcess`, `CLI`, `GUI`; untagged in M142)**
  - **`behavior/project/builtin_sample_persistence.feature` (2 scenarios — `InProcess`, `CLI`, `GUI`; untagged in M143)**
  - **`behavior/gui/workspace_polish_and_status_bar.feature` (4 scenarios — `InProcess`, `GUI`; `Not Applicable` on `CLI`; untagged in M143–M144)**
- Add Rule 4 negative assertion unit tests in `crates/chip-bdd/src/tests.rs` proving every new Phase 37 `Then` assertion genuinely rejects defective inputs.
- Enforce `bdd-report --driver all --fail-on-unsupported --fail-on-ignored` to mechanically verify **zero `@ignore`** and **zero `Not Yet Supported`** across the entire `190`-scenario catalog before phase completion.

### 2. Dedicated GUI Integration Suite (`crates/chip-gui/tests/phase37_workspace_polish.rs`)
- **Sample Gallery (`7.1`):** Runs 30 consecutive headless frames in both Studio Dark and Daylight Light while toggling categories and typing search queries; asserts `<= 1.0 px` outer window rect drift, verifies all 33 embedded thumbnails decode to non-empty `320×198` textures, and asserts `"Clear Filter"` recovers cleanly from a 0-match query.
- **Reset & Fit Isometric Camera (`7.2`):** Perturbs camera pan, zoom, yaw, pitch, and `turntable_frame` to extreme off-axis poses, then loads (a) a `.chip.toml` project, (b) a `.chipz` bundle, (c) a 3D built-in sample with fixtures, (d) a Pure-2D sample, and (e) an MCP `project_open` / `samples_manage` load—asserting every path resets to `StandardView::Isometric` and frames the combined model + stock + enabled fixtures AABB cleanly; then triggers associative `LoadPurpose::ReloadRebind` and asserts the user's custom orbit/pan/zoom is preserved unchanged.
- **Bottom Status Bar & Clickable MCP Toggle (`7.4`):** Renders 30 consecutive headless frames in Dark & Light themes across idle, job-in-flight, dirty/saved, and MCP running/stopped/error states; asserts `<= 1.0 px` bar height drift; verifies clicking the MCP pill starts & stops the loopback server cleanly (`127.0.0.1:<ephemeral>`); and verifies clicking the MCP pill when `mcp_bind_host = "0.0.0.0"` with no bearer token refuses to bind and opens `Application Settings` directly on `SettingsSection::McpServer`.

### 3. Final Spec Synchronization & Full Verification Gate
- Synchronize `specs/{03,08,09,10,12,13}*.md` with final Phase 37 implementation status and counts.
- Execute the full `AGENTS.md` §4 verification checklist with zero warnings, zero failures, and `0` `Not Yet Supported` across all 3 BDD drivers.

---

## BDD Scenarios Planned

- **Zero `@ignore` Verification Gate (all 11 Phase 37 scenarios Active across all applicable drivers):**
  - `behavior/setups/expanded_workholding_fixtures.feature` (5 scenarios; untagged in M142):
    1. `V-block workholding seats cylindrical stock on the V-cradle and guards against rapid collisions`
    2. `Low-profile vise preset clamps stock within its jaw capacity with reversible step jaws and guards against rapid collisions`
    3. `Low-profile vise reports a validation error when stock width exceeds maximum jaw opening`
    4. `Matched machinist parallels elevate stock for through-cuts while guarding against cutter collisions into the parallels`
    5. `1-2-3 setup blocks support stock in any of the three face-up orientations with collision guarding and project persistence`
  - `behavior/project/builtin_sample_persistence.feature` (2 scenarios; untagged in M143):
    6. `Saving a built-in sample project with synthetic part and fixture geometry as a standalone project file reloads cleanly`
    7. `Exporting a built-in sample project as a portable archive packages its geometry files and reloads cleanly after unpacking`
  - `behavior/gui/workspace_polish_and_status_bar.feature` (4 scenarios; untagged in M143–M144):
    8. `Opening a project or built-in sample resets the 3D viewport camera to an isometric view fitted to the model, stock, and enabled fixtures`
    9. `Sample Projects Gallery displays preview thumbnails for every built-in sample while keeping dialog dimensions stable across filters`
    10. `Clicking the bottom status bar automation control toggles the local automation server cleanly while keeping status bar layout stable`
    11. `Clicking the bottom status bar automation control in network mode without an access token opens server settings instead of starting unauthenticated`
- **Hard Gate:** `bdd-report --driver all --fail-on-unsupported --fail-on-ignored` must exit `0` (**0 `@ignore`**, **0 `Not Yet Supported`**) before Phase 37 is marked complete or released.

---

## Verification Plan

Run the complete `AGENTS.md` §4 verification gate:
1. `cargo fmt --all -- --check`
2. `cargo clippy --locked --workspace --all-targets -- -D warnings`
3. `cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings`
4. `WGPU_BACKEND=vulkan cargo test --locked --workspace`
5. `cargo test --locked -p chip-cli --test cli_docs_parity --test cli_skill_parity`
6. `cargo test --locked -p chip-cli --bin chipcutter cli_parser_fits_inside_small_windows_stack`
7. `cargo test --locked -p chip-gui --test docs_samples_parity --test ui_hygiene_guards --test phase37_workspace_polish --test gui_mcp_e2e`
8. `cargo test --locked -p chip-mcp --test mcp_e2e`
9. All 3 BDD drivers + parity & zero-`@ignore` gate:
   - `CHIP_BDD_DRIVER=in-process cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=cli cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=gui WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd`
   - `WGPU_BACKEND=vulkan CHIP_BDD_SEEDS=3 cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported --fail-on-ignored`
10. License & advisory checks:
    - `cargo deny check`
    - `cargo deny --no-default-features --features chip-gui/flatpak-portal check`
