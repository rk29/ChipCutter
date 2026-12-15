# Milestone p45-m7 Implementation Plan — `chip-gui` Atomic Desktop UX (Lever C) & Stretched-Step Cleanup (`H1`, `H2`, `M5`, `L2`)

## Goal

Complete **Lever C** of the `chip-gui` honest BDD push (`~3,540` uncovered lines across `11` single-behavior interactive desktop UX scenarios) to lift `chip-gui` combined BDD line coverage cleanly past **`80.0%`** (reaching `~81–82%` so all **`20/20`** workspace crates exceed `80%`), while simultaneously executing the four GUI stretched-step cleanups from the Phase 45 audit backlog (**`H1`** deleting `deep_coverage.rs` `888` LOC, **`H2`** refactoring `inspectors_and_modals.feature` / `workspace_shortcuts_and_gizmos.feature` and their compound CRUD/direct-mutation step bindings, **`M5`** eliminating Rule 7 drift in `pocket_inspector.rs`, and **`L2`** removing the `Then` state mutation in `workspace_polish.rs`). Every rendered panel, modal, and dialog is verified with 10-frame headless `egui` layout stability (`<= 1.0 px` drift) and zero exotic Unicode glyphs.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-45-m7` / `../ChipCutter-wt-p45-m7`
- **Target Coverage Footprint (entering from `p45-m6` at `~75.5%`, targeting `>= 80.5%` AFTER `deep_coverage.rs` deletion):**
  - **Lever C — Atomic Interactive Desktop UX Workflows (`11` scenarios, est. `~3,540` L lift):**
    1. **Standard Camera Views & Projection (`~340` L):** `crates/chip-gui/src/camera.rs` (`StandardView`, `ProjectionMode`, `CadCamera`), `crates/chip-gui/src/viewport/overlays.rs` (`draw_view_cube_overlay`)
    2. **Mouse Navigation Presets (`~280` L):** `crates/chip-gui/src/camera.rs` (`MousePreset::{Fusion360, SolidWorks, FreeCadBlender}`, `OrbitMode`), `crates/chip-gui/src/app/viewport_controller/mod.rs`
    3. **Project Browser Tree Keyboard Navigation (`~310` L):** `crates/chip-gui/src/panels/browser/tree_widget.rs` (`resolve_tree_keyboard_nav`), `crates/chip-gui/src/panels/browser/{mod,actions,setups_section,sketches_section}.rs`
    4. **Interactive Face-Pick Lay Flat & Align Edge (`~420` L):** `crates/chip-gui/src/panels/mod.rs` (`ViewportPickMode::{PickSetupLayFlatFace, PickSetupAlignEdge, PickStockAlignEdge}`, `AlignEdgeTarget`), `crates/chip-gui/src/app/viewport_controller/picking.rs`, `crates/chip-gui/src/panels/setup_inspector/{wcs_tab,stock_tab,part_placements_card}.rs`, `crates/chip-gui/src/widgets/orientation_panel.rs`
    5. **Interactive Toe-Clamp & Cylindrical Keep-Out Placement (`~360` L):** `crates/chip-gui/src/panels/mod.rs` (`FixturePlaceKind::{ToeClamp, CylinderKeepOut}`), `crates/chip-gui/src/app/viewport_controller/placement_modes.rs`, `crates/chip-gui/src/panels/setup_inspector/fixtures_tab.rs`
    6. **Interactive 2D Sketch Primitive Drawing (`~480` L):** `crates/chip-gui/src/panels/mod.rs` (`SketchAuthorTool`), `crates/chip-gui/src/app/viewport_controller/sketch_authoring.rs` (`handle_sketch_author_viewport_interaction`), `crates/chip-gui/src/panels/sketch_inspector/{mod,entity_editors}.rs`
    7. **Preferences TOML Persistence & Workspace Layout Reset (`~290` L):** `crates/chip-gui/src/prefs.rs` (`UserPreferences`, `from_toml_str`, `to_toml_string`, `save_prefs_to_path`), `crates/chip-gui/src/layout.rs` (`WorkspaceLayoutShares`, `create_default_workspace_tree`, `create_workspace_tree_with_shares`, `extract_workspace_shares`), `crates/chip-gui/src/panels/settings.rs`
    8. **Command Palette & Post-Processor Profile Tabs (`~380` L):** `crates/chip-gui/src/panels/command_palette.rs` (`CommandId`, `CommandPaletteState`, `fuzzy_match_score`, `show_command_palette`), `crates/chip-gui/src/panels/post_profile_inspector.rs` (`PostProfileTab`, `PostProfileInspectorModalState`)
    9. **About Dialog (`~90` L):** `crates/chip-gui/src/panels/about.rs` (`AboutModalState`, `show_about_modal`, `format_copy_summary`, `APP_VERSION`, `APP_LICENSE`, `platform_label`)
    10. **Multi-Setup Simulation Timeline & Metrology Cards (`~320` L):** `crates/chip-gui/src/panels/simulation/{mod,ui,playback,metrology_ui}.rs` (`MultiSetupSimEntry`, `MultiSetupSimSummary`, `SimulationPanelState`, `SimMetrologyReportJson`)
    11. **Standalone Backplot Diagnostics & G-Code Line Jump (`~270` L):** `crates/chip-gui/src/panels/diagnostics.rs` (`BackplotDiagnosticsAction`, `show_backplot_diagnostics_panel`), `crates/chip-gui/src/panels/backplot_inspector.rs`, `crates/chip-gui/src/panels/gcode_preview.rs`, `crates/chip-gui/src/app/backplot.rs`
  - **GUI Stretched-Step Cleanup Scope (`H1`, `H2`, `M5`, `L2`):**
    - **`H1`:** Delete `crates/chip-bdd/src/steps/gui/inspectors_modals/deep_coverage.rs` (`944` total LOC; `888` LOC sweep code L57–L944).
    - **`H2`:** Refactor `behavior/gui/inspectors_and_modals.feature`, `behavior/gui/workspace_shortcuts_and_gizmos.feature`, `crates/chip-bdd/src/steps/gui/inspectors_modals/{mod,modals}.rs` (`1,521` L / `1,227` L), and `crates/chip-bdd/src/steps/gui/workspace_gizmos.rs` (`1,599` L), retiring compound CRUD/mutation macros in `InspectorTabKind`, `WorkspaceShortcutKind`, and `GuiModalKind` (`crates/chip-bdd/src/steps/params/gui_mcp.rs`).
    - **`M5`:** Refactor `crates/chip-bdd/src/steps/gui/pocket_inspector.rs` (`469` L, specifically L222–L320) to drive `Waterline3D` (`adaptive_stepdown`) and `Pocket2D` (`finish_wall_pass`) strictly through rendered `egui` checkboxes inside `ChipCutterApp` rather than direct `app.project_mut()` writes and direct internal `depth_stock_card_visibility` / `linking_tab_visibility` calls.
    - **`L2`:** Fix `crates/chip-bdd/src/steps/gui/workspace_polish.rs` (`736` L, specifically L582–L584) by removing `app.record_project_rename_edit(...)` from `then_bottom_status_bar_maintains_stable_height` and moving dirty-project status bar exercise into `When`.
- **Files:**
  - `crates/chip-bdd/src/steps/gui/desktop_navigation.rs` *(NEW, `<= 1,500` LOC)* — Lever C scenarios 1–6 (camera views/projection, mouse presets, browser keyboard nav, Lay Flat / Align Edge picks, toe-clamp / cylinder keep-out placement, interactive 2D sketch drawing)
  - `crates/chip-bdd/src/steps/gui/desktop_panels.rs` *(NEW, `<= 1,500` LOC)* — Lever C scenarios 7–11 (preferences TOML persistence & layout reset, Command Palette & Post-Processor tabs, About dialog, multi-setup simulation timeline/metrology cards, standalone backplot diagnostics line jump)
  - `crates/chip-bdd/src/steps/gui/inspectors_modals/deep_coverage.rs` *(DELETED — `H1`)*
  - `crates/chip-bdd/src/steps/gui/inspectors_modals/{mod,modals}.rs` & `crates/chip-bdd/src/steps/gui/workspace_gizmos.rs` *(REFACTORED — `H2`)*
  - `crates/chip-bdd/src/steps/gui/pocket_inspector.rs` *(REFACTORED — `M5`)*
  - `crates/chip-bdd/src/steps/gui/workspace_polish.rs` *(FIXED — `L2`)*
  - `crates/chip-bdd/src/steps/params/gui_mcp.rs` & `crates/chip-bdd/src/steps/gui/{mod,state}.rs`
  - `crates/chip-bdd/src/p45_m7_negative_tests.rs` *(NEW)* — Rule 4 negative assertion unit tests for Lever C verifiers and cleaned-up GUI step assertions
  - `crates/chip-gui/src/` *(unit tests only for any genuine smoke-render coverage relocated out of `deep_coverage.rs`, plus root-cause fixes if 10-frame stability / glyph checks expose real UI defects)*
  - `behavior/gui/desktop_camera_navigation_and_panels.feature` — untag `11` `@gui` scenarios
  - `behavior/gui/inspectors_and_modals.feature` & `behavior/gui/workspace_shortcuts_and_gizmos.feature` — explicit Phase 45 `H2` cleanup refactor so Gherkin phrasing matches literal widget-driven actions honestly (approved Phase 45 cleanup scope)
- **New Dependencies:** None.
- **Invariants Preserved:**
  - **Zero `deep_coverage.rs` / Zero Hidden Sweeps:** `deep_coverage.rs` is deleted completely; zero `let _ = ...` unasserted UI sweeps remain in `chip-bdd`.
  - **Rule 7 Widget-Driven GUI Interaction:** All inspector/modal/gizmo mutations in `desktop_navigation.rs`, `desktop_panels.rs`, `inspectors_modals/*`, `workspace_gizmos.rs`, and `pocket_inspector.rs` execute through rendered `egui` widgets, keyboard events, viewport pointer events, or public `ChipCutterApp` UI commands—never bypassing UI via `app.project_mut()` / `app.global_tools_mut()` / `app.prefs_mut()` in `When`/`Then`.
  - **Strict Read-Only `Then` Steps (`L2`):** Zero project or preference mutations inside any `Then` binding.
  - **10-Frame Layout Stability (`AGENTS.md` §4):** Every panel, inspector, modal, and dialog exercised in `p45-m7` is pumped for `10` consecutive headless frames and asserted to have `<= 1.0 px` outer-rect width/height drift.
  - **Zero Exotic Unicode Glyphs (`AGENTS.md` §4):** Assert rendered `egui` text shapes across all Lever C and cleaned-up scenarios contain zero tofu-prone symbols (`☑`, `☐`, `▾`, `▸`, `↳`, `✓`, etc.).
  - **Lavapipe Serialization:** All `wgpu` / GUI BDD runs use `WGPU_BACKEND=vulkan` with `-- --test-threads=1`.
  - **File Hygiene:** Every new or modified `.rs` file stays strictly `<= 2,500` LOC.

---

## Proposed Changes

### 1. Lever C — Atomic Desktop UX Step Bindings (`behavior/gui/desktop_camera_navigation_and_panels.feature` — `11` `@gui` Scenarios)
Split cleanly into two cohesive modules (`desktop_navigation.rs` and `desktop_panels.rs`, each `<= 1,500` LOC) reusing existing clean `Given` builders (`Given an open desktop workspace`, `And an open project with {fixture:BrowserProjectFixture} in the Project Browser`, `And standalone backplot mode has loaded an external G-code file with verification diagnostics`):
1. **Standard Camera Views & Projection:** Drive `StandardView` presets (`Top`, `Bottom`, `Front`, `Back`, `Left`, `Right`, `Isometric`) via ViewCube/camera controls and toggle `ProjectionMode::{Perspective, Orthographic}`; verify camera basis vectors and projection flag update accurately on each transition.
2. **Mouse Navigation Presets:** Synthesize pointer drag and scroll events across `MousePreset::Fusion360`, `MousePreset::SolidWorks`, and `MousePreset::FreeCadBlender`; verify yaw/pitch orbit, screen-space pan target shift, and zoom distance change for every preset.
3. **Browser Tree Keyboard Navigation:** Pump real `egui::Event::Key` events (`ArrowDown`, `ArrowUp`, `ArrowRight`, `ArrowLeft`, `F2`/rename, `Delete`) through `resolve_tree_keyboard_nav` and the rendered Project Browser tree; verify focus transitions, expand/collapse state, inline rename, row deletion, and 10-frame layout stability.
4. **Interactive Lay Flat & Align Edge:** Activate `ViewportPickMode::PickSetupLayFlatFace`, `PickSetupAlignEdge`, and `PickStockAlignEdge` from the Setup/Stock inspector orientation controls, cast real viewport clicks onto part faces/edges via `viewport_controller/picking.rs`, and verify the setup orientation quaternion aligns the picked face normal to `+Z` and the picked edge along the target axis.
5. **Interactive Toe-Clamp & Cylindrical Keep-Out Placement:** Activate `FixturePlaceKind::ToeClamp` and `FixturePlaceKind::CylinderKeepOut` from `fixtures_tab.rs`, click target points in the 3D viewport through `viewport_controller/placement_modes.rs`, and verify the active setup contains both placed items at the clicked world coordinates.
6. **Interactive 2D Sketch Drawing:** Select `SketchAuthorTool` modes (rectangle, circle, slot, polygon, bolt-circle) in `sketch_inspector`, click start/end sketch coordinates through `handle_sketch_author_viewport_interaction`, and verify all 5 closed entity entries appear in `self.project.sketches` with valid 2D bounds and 10-frame stability.
7. **Preferences Persistence & Layout Reset:** Edit theme and display unit preferences in `settings.rs`, persist via `save_prefs_to_path` to a scenario-private temp file, reload via `UserPreferences::from_toml_str`, verify round-trip fidelity, then invoke `ResetWorkspaceLayout` (`create_default_workspace_tree`) and verify `extract_workspace_shares` matches defaults.
8. **Command Palette & Post-Processor Profile Tabs:** Open `show_command_palette`, type a search query exercising `fuzzy_match_score`, execute the matched `CommandId` and confirm its side effect; open `PostProfileInspectorModalState`, click every `PostProfileTab`, and assert 10-frame `<= 1.0 px` stability and zero exotic glyphs.
9. **About Dialog:** Open `AboutModalState` via `show_about_modal`, assert rendered text includes `APP_VERSION`, `platform_label()`, and `APP_LICENSE`, verify `format_copy_summary` output, and confirm 10-frame `<= 1.0 px` stability and zero exotic glyphs.
10. **Multi-Setup Simulation Timeline & Metrology Cards:** Populate a two-setup simulated workspace, render `panels/simulation/{ui,playback,metrology_ui}.rs`, inspect `MultiSetupSimSummary` cards and metrology readouts, and verify per-setup card visibility, consistent metrology metrics, 10-frame stability, and zero exotic glyphs.
11. **Standalone Backplot Diagnostics & G-Code Line Jump:** Load an external G-code file with diagnostics into standalone backplot mode, click a diagnostic row in `show_backplot_diagnostics_panel`, verify `BackplotDiagnosticsAction` updates the focused line in `gcode_preview.rs`, and verify 10-frame stability and zero exotic glyphs.

### 2. Cleanup `H1` — Delete `deep_coverage.rs` (`888` LOC Hidden Sweeps)
- Delete `crates/chip-bdd/src/steps/gui/inspectors_modals/deep_coverage.rs` entirely and remove `mod deep_coverage;` from `crates/chip-bdd/src/steps/gui/inspectors_modals/mod.rs`.
- Remove all 5 hidden sweep calls (`viewport-overlays-and-tab-pick`, `setup-all-tabs`, `tool-library`, `simulation-hud`, `command-palette-and-escape-cascade`).
- Move any purely structural render-smoke invariants (not user scenarios) that still add regression value into asserting `#[test]` unit tests inside `crates/chip-gui/src/` so they assert real postconditions rather than `let _ = ...`.

### 3. Cleanup `H2` — Honest Widget-Driven Refactor of Phase 44 GUI Inspectors, Modals, & Gizmos
- Refactor `behavior/gui/inspectors_and_modals.feature` and `behavior/gui/workspace_shortcuts_and_gizmos.feature` so Gherkin steps state explicit user actions (`When I open the ... dialog`, `And I create and edit ...`, `When I drag the 3D part transform gizmo ...`, `And I invoke undo`) instead of hiding CRUD, corrupt-file writes, and hidden `app.undo()` behind read-only `"open"` / `"inspect"` / `"shortcut"` wording.
- Refactor `crates/chip-bdd/src/steps/gui/inspectors_modals/{mod,modals}.rs` and `crates/chip-bdd/src/steps/gui/workspace_gizmos.rs` so every edit runs through rendered `egui` controls / viewport drags / UI commands (removing direct `app.project_mut()`, `app.global_tools_mut()`, and `app.prefs_mut()` mutations in `When`/`Then`).
- Prune single-use compound workflow variants from `InspectorTabKind`, `WorkspaceShortcutKind`, and `GuiModalKind` in `crates/chip-bdd/src/steps/params/gui_mcp.rs` (keeping zero unused step bindings and zero unused enum variants per `all_discovered_feature_steps_are_bound`).

### 4. Cleanup `M5` & `L2` — `pocket_inspector.rs` & `workspace_polish.rs`
- **`M5` (`crates/chip-bdd/src/steps/gui/pocket_inspector.rs` L222–L320):** Render the active operation's Passes and Linking tabs inside `ChipCutterApp`, locate and click the rendered `Adaptive Stepdown` / `Finish Wall Pass` `egui` checkboxes via pointer events instead of mutating `op.strategy_mut()` directly through `app.project_mut()`, and assert rendered widget labels directly from collected `egui` text shapes (with 10-frame stability + zero exotic glyphs).
- **`L2` (`crates/chip-bdd/src/steps/gui/workspace_polish.rs` L582–L584):** Remove `app.record_project_rename_edit(...)` from `then_bottom_status_bar_maintains_stable_height`. Record dirty-state status bar frame heights during `When` (or a dedicated read-only check of already-recorded frames) so `Then` performs zero project mutations.

### 5. Rule 4 Negative Assertion Tests (`crates/chip-bdd/src/p45_m7_negative_tests.rs`)
- Add unit tests verifying that:
  - Camera preset, mouse preset, keyboard tree nav, Lay Flat/Align Edge, interactive placement, 2D sketch authoring, preferences round-trip, Command Palette, About dialog, multi-setup metrology, and backplot line-jump verifiers all fail cleanly on defective state.
  - Updated `pocket_inspector` and `workspace_polish` verifiers reject missing/spurious widget controls and `> 1.0 px` height drift without mutating project state.
  - Any retained/new `StepParam` enum tokens enforce lowercase ASCII `kebab-case`.

---

## BDD Scenarios Planned

Untags **`11` `@gui` scenarios** in `behavior/gui/desktop_camera_navigation_and_panels.feature` (plus refactors `behavior/gui/inspectors_and_modals.feature` and `behavior/gui/workspace_shortcuts_and_gizmos.feature` under approved `H2` cleanup):

| Feature File | Action | Scope Tag | 4-Driver Expectation |
|---|---|---|---|
| `behavior/gui/desktop_camera_navigation_and_panels.feature` | Untag `11` scenarios | `@gui` | `InProcess` (`11/11`) & `GUI` (`11/11`) pass; `CLI` & `MCP` classify `NotApplicableToDriver` (`0` NYS) |
| `behavior/gui/inspectors_and_modals.feature` | Refactor (`H1`/`H2` honest steps) | `@gui` | `InProcess` & `GUI` pass; `CLI` & `MCP` classify `NotApplicableToDriver` (`0` NYS) |
| `behavior/gui/workspace_shortcuts_and_gizmos.feature` | Refactor (`H1`/`H2` honest steps) | `@gui` | `InProcess` & `GUI` pass; `CLI` & `MCP` classify `NotApplicableToDriver` (`0` NYS) |
| `behavior/gui/pocket_inspector_parity.feature` | Unchanged (step impl fixed under `M5`) | `@gui` | `InProcess` & `GUI` pass; `CLI` & `MCP` classify `NotApplicableToDriver` (`0` NYS) |
| `behavior/gui/workspace_polish_and_status_bar.feature` | Unchanged (step impl fixed under `L2`) | `@gui` | `InProcess` & `GUI` pass; `CLI` & `MCP` classify `NotApplicableToDriver` (`0` NYS) |

---

## Verification Plan

1. **Formatting & Lints (Standard + Flatpak Portal):**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
   - `cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings`
2. **GUI Hygiene & Unit Tests (Serialized Vulkan/Lavapipe):**
   - `WGPU_BACKEND=vulkan cargo test --locked -p chip-gui --test ui_hygiene_guards --test workspace_polish --test docs_samples_parity --test gui_mcp_e2e -- --test-threads=1`
   - `WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd --lib -- --test-threads=1`
3. **Full 4-Driver BDD Execution & Multi-Seed Determinism:**
   - `CHIP_BDD_DRIVER=gui WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd --test behavior_scenarios -- --test-threads=1`
   - `CHIP_BDD_DRIVER=in-process WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd --test behavior_scenarios -- --test-threads=1`
   - `CHIP_BDD_DRIVER=cli WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd --test behavior_scenarios -- --test-threads=1`
   - `CHIP_BDD_DRIVER=mcp WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd --test behavior_scenarios -- --test-threads=1`
   - `WGPU_BACKEND=vulkan CHIP_BDD_SEEDS=3 cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported --fail-on-ignored`
4. **Step-Stats Parity, Coverage Gate, & Hygiene Audits:**
   - `cargo run --locked -p chip-bdd --bin bdd-report -- --step-stats`
   - `python3 scripts/update_progression.py --check-step-stats-parity`
   - Confirm `deep_coverage.rs` no longer exists, `chip-gui` combined BDD line coverage is **`>= 80.0%`** (all `20/20` workspace crates `>= 80%`), and every new or modified `.rs` file stays strictly `<= 2,500` LOC.
