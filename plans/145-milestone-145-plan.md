# Milestone 145 Implementation Plan — 3-Driver BDD Coverage, GUI Integration Verification, Spec Sync, & Phase 37 Release Gate

## Goal

Complete Phase 37 end-to-end verification, behavioral test coverage, GUI integration validation, and specification synchronization across `behavior/`, `chip-bdd`, `chip-gui`, `chip-cli`, `chip-mcp`, and `specs/`:
1. **3-Driver BDD Coverage (`179` → `184` scenarios):** Author two new persona-grounded Gherkin feature files (`behavior/setups/expanded_workholding_fixtures.feature` and `behavior/project/builtin_sample_persistence.feature`) wired across `InProcess`, `CLI`, and `GUI` with **ZERO edits to existing `.feature` files** (strict Rule 5!) and `bdd-report --driver all --fail-on-unsupported` passing with **`0` `Not Yet Supported`**.
2. **GUI Integration Verification (`7.1`, `7.2`, `7.4`):** Add dedicated headless GUI integration tests verifying Sample Projects Gallery 30-frame Dark/Light stability & lazy JPEG thumbnail decode, Reset & Fit Isometric Camera across every load path (and preservation on `ReloadRebind`), and Persistent Bottom Status Bar stability, job progress/cancel, dirty badge, and clickable MCP toggle (including mandatory network-token Settings redirect).
3. **Full Specification Sync & `AGENTS.md` §4 Release Gate:** Synchronize `specs/{03,08,09,10,12,13}*.md` (marking Phase 37 `Completed — M141–M145`) and pass every check in `AGENTS.md` §4 cleanly.

---

## Scope & Ownership

- **Crates & Files:**
  - `behavior/` & `chip-bdd`:
    - **NEW** `behavior/setups/expanded_workholding_fixtures.feature` (3 scenarios; ZERO edits to any existing `.feature` file!)
    - **NEW** `behavior/project/builtin_sample_persistence.feature` (2 scenarios; ZERO edits to any existing `.feature` file!)
    - `crates/chip-bdd/src/driver/mod.rs`, `driver/in_process.rs`, `driver/cli/`, `driver/gui/` — add typed `BddDriver` domain hooks:
      - `exercise_vblock_fixture_seating_and_collision`
      - `exercise_low_profile_vise_jaws_capacity_and_collision`
      - `exercise_parallels_and_block123_elevation_and_collision`
      - `exercise_builtin_sample_save_and_reload`
      - `exercise_builtin_sample_chipz_materialization`
    - `crates/chip-bdd/src/steps/phase37_workholding_and_samples.rs` & `steps/mod.rs` — canonical step bindings + negative assertion unit tests (Rule 4)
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
    - `specs/12-behavior-testing.md` — update BDD scoreboard to `184` scenarios across 9 domain directories (`in-process: 184/184`, `cli: 168/168` applicable + `16` N/A, `gui: 183/183` applicable + `1` N/A; `0` `Not Yet Supported`)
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

### 1. New 3-Driver BDD Scenarios (`behavior/`, `chip-bdd`)
- **`behavior/setups/expanded_workholding_fixtures.feature` (`@setups @workholding`, `As a CNC Machinist`):**
  1. `V-block fixture seats cylindrical or diamond-oriented bar stock and protects block cheeks and bridge clamp from collisions`
     - **Drivers:** `InProcess`, `CLI` (`workholding add-vblock` + `validate` + `simulate`), `GUI` (`add_vblock_fixture_headless` + `simulate_and_wait_headless`).
     - Uses `GenCtx` to sample valid bar diameter/stock dimensions and V-angle class (`90°` / custom angle) with bridge clamp enabled; verifies exact seated placement, rapid avoidance over the clamp, and simulation catching an intentional fixture collision while safe operations pass with zero collisions.
  2. `Low-profile machinist vise with reversible serrated or step jaws validates jaw opening capacity and protects the vise body from collisions`
     - **Drivers:** `InProcess`, `CLI` (`workholding add-vise --preset inception-low-profile` + `soft-jaws --bolt-pattern inception-low-profile` + `validate` + `simulate`), `GUI` (`add_vise_preset_headless` + `simulate_and_wait_headless`).
     - Exercises both serrated and stepped smooth jaw modes, confirms oversized stock triggers a jaw-opening capacity warning during validation, and verifies simulation catches vise jaw/body collisions while safe operations finish collision-free.
  3. `Machinist parallels and 1-2-3 setup blocks elevate stock cleanly across imperial, metric, and face-up orientations while catching fixture collisions`
     - **Drivers:** `InProcess`, `CLI` (`workholding add-parallels` + `workholding add-block-123` + `validate` + `simulate`), `GUI` (`add_parallels_fixture_headless` + `add_block123_fixture_headless` + `simulate_and_wait_headless`).
     - Exercises matched parallels auto-spaced for through-cut clearance and 1-2-3 setup blocks across imperial/metric standards, all three face-up orientations, and riser-pair/end-stop layouts; verifies simulation detects fixture collisions when a tool encroaches into a parallel or end stop while safe cuts complete cleanly.
- **`behavior/project/builtin_sample_persistence.feature` (`@project @bundle`, `As a CNC Machinist`):**
  4. `Saving a built-in sample project as a standalone project file reloads its primary and fixture geometry cleanly in a new session`
     - **Drivers:** `InProcess`, `CLI`, `GUI`.
     - Opens a built-in sample (covering both primary 3D geometry and preloaded fixture geometry), saves it to an isolated directory as a standalone `.chip.toml` without manually copying external geometry files, reloads it cleanly into a fresh session, and verifies validation and toolpath generation succeed.
  5. `Packing a saved built-in sample project into a portable .chipz bundle materializes concrete geometry files for offline sharing`
     - **Drivers:** `InProcess`, `CLI` (`bundle pack` + `bundle unpack` + `validate`), `GUI` (`export_chipz_headless` + `open_chipz_headless`).
     - Packs the saved built-in sample `.chip.toml` into a `.chipz` archive, unpacks into a clean directory, confirms concrete model/fixture files exist on disk inside the extracted archive, and verifies the unpacked project validates cleanly.

### 2. Dedicated GUI Integration Suite (`crates/chip-gui/tests/phase37_workspace_polish.rs`)
- **Sample Gallery (`7.1`):** Runs 30 consecutive headless frames in both Studio Dark and Daylight Light while toggling categories and typing search queries; asserts `<= 1.0 px` outer window rect drift, verifies all 33 embedded thumbnails decode to non-empty `320×198` textures, and asserts `"Clear Filter"` recovers cleanly from a 0-match query.
- **Reset & Fit Isometric Camera (`7.2`):** Perturbs camera pan, zoom, yaw, pitch, and `turntable_frame` to extreme off-axis poses, then loads (a) a `.chip.toml` project, (b) a `.chipz` bundle, (c) a 3D built-in sample with fixtures, (d) a Pure-2D sample, and (e) an MCP `project_open` / `samples_manage` load—asserting every path resets to `StandardView::Isometric` and frames the combined model + stock + enabled fixtures AABB cleanly; then triggers associative `LoadPurpose::ReloadRebind` and asserts the user's custom orbit/pan/zoom is preserved unchanged.
- **Bottom Status Bar & Clickable MCP Toggle (`7.4`):** Renders 30 consecutive headless frames in Dark & Light themes across idle, job-in-flight, dirty/saved, and MCP running/stopped/error states; asserts `<= 1.0 px` bar height drift; verifies clicking the MCP pill starts & stops the loopback server cleanly (`127.0.0.1:<ephemeral>`); and verifies clicking the MCP pill when `mcp_bind_host = "0.0.0.0"` with no bearer token refuses to bind and opens `Application Settings` directly on `SettingsSection::McpServer`.

### 3. Final Spec Synchronization & Full Verification Gate
- Synchronize `specs/{03,08,09,10,12,13}*.md` with final Phase 37 implementation status and counts.
- Execute the full `AGENTS.md` §4 verification checklist with zero warnings, zero failures, and `0` `Not Yet Supported` across all 3 BDD drivers.

---

## BDD Scenarios Planned

- **New file 1:** `behavior/setups/expanded_workholding_fixtures.feature` (3 scenarios; **0 modifications** to existing `.feature` files):
  1. `V-block fixture seats cylindrical or diamond-oriented bar stock and protects block cheeks and bridge clamp from collisions` (`InProcess`, `CLI`, `GUI`)
  2. `Low-profile machinist vise with reversible serrated or step jaws validates jaw opening capacity and protects the vise body from collisions` (`InProcess`, `CLI`, `GUI`)
  3. `Machinist parallels and 1-2-3 setup blocks elevate stock cleanly across imperial, metric, and face-up orientations while catching fixture collisions` (`InProcess`, `CLI`, `GUI`)
- **New file 2:** `behavior/project/builtin_sample_persistence.feature` (2 scenarios; **0 modifications** to existing `.feature` files):
  4. `Saving a built-in sample project as a standalone project file reloads its primary and fixture geometry cleanly in a new session` (`InProcess`, `CLI`, `GUI`)
  5. `Packing a saved built-in sample project into a portable .chipz bundle materializes concrete geometry files for offline sharing` (`InProcess`, `CLI`, `GUI`)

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
9. All 3 BDD drivers + parity gate:
   - `CHIP_BDD_DRIVER=in-process cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=cli cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=gui WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd`
   - `WGPU_BACKEND=vulkan CHIP_BDD_SEEDS=3 cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported`
10. License & advisory checks:
    - `cargo deny check`
    - `cargo deny --no-default-features --features chip-gui/flatpak-portal check`
