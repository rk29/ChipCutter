# Milestone p44-m6 Implementation Plan — `chip-gui` Inspectors, Modals, Shortcuts, & Gizmos BDD Expansion

## Goal

Drive the single largest Core behavioral coverage gain of Phase 44 by exercising ChipCutter's desktop UI inspectors, modals, workspace panes, keyboard shortcuts, command palette, welcome gallery, 3D gizmos, and viewport overlays in `chip-gui` (`41,107` uncovered lines and `8,508` uncovered branches in `v0.43.0`—`47.2%` of all Core uncovered lines!) via `3` compact closed-set `kebab-case` parameterized templates (`GuiModalKind`, `InspectorTabKind`, `WorkspaceShortcutKind`) driven through `HeadlessBrowserSession` / `ChipCutterApp::new_headless` (`WGPU_BACKEND=vulkan`), untagging `15` `@gui` scenarios across `2` new `.feature` files while enforcing `AGENTS.md` §4 `egui` UI guardrails (10-frame `<= 1.0 px` outer-rect layout stability and zero exotic Unicode glyphs).

---

## Scope & Ownership

- **Branch / Worktree:** `phase-44-m6` / `../ChipCutter-wt-p44-m6`
- **Target Coverage Footprint (`v0.43.0` ledger):**
  - `chip-gui`: `18,607 / 59,714` lines (`31.16%`, `41,107` uncovered) and `2,186 / 10,694` branches (`20.44%`, `8,508` uncovered) across `131` source files.
  - Major uncovered panel/modal/gizmo modules directly exercised by this milestone:
    - `panels/operation_inspector/` (`passes_tab/{milling_2d,surface_3d,thread_mill,vcarve,undercut_cards,deburr3d_card,mod}.rs`, `tool_tab.rs`, `geometry_tab.rs`, `heights_tab.rs`, `linking_tab.rs`, `avoid_card.rs`, `cutting_area_cards.rs`, `machinability_card.rs`)
    - `panels/setup_inspector/` (`stock_tab.rs`, `wcs_tab.rs`, `heights_tab.rs`, `fixtures_tab.rs`, `fixtures_catalog_editors.rs`, `fixture_plate_editor.rs`, `part_placements_card.rs`, `rotary_tab.rs`)
    - `panels/tool_library/` (`mod.rs`, `geometry_editor.rs`, `presets_editor.rs`), `panels/project_tool_inspector.rs`
    - `panels/machine_manager.rs`, `panels/machine_tool_swap.rs`, `panels/post_profile_inspector.rs`
    - `panels/settings.rs`, `panels/project_properties.rs`, `panels/about.rs`
    - `panels/workholding_wizards/{soft_jaws,fixture_plate,flip_jig,mod}.rs`, `panels/mesh_import_modal.rs`, `panels/vector_import_modal.rs`
    - `panels/sketch_inspector/{mod,entity_editors}.rs`
    - `panels/simulation/{mod,ui,playback,metrology_ui}.rs`, `panels/gcode_preview.rs`, `panels/diagnostics.rs`, `panels/backplot_inspector.rs`, `app/backplot.rs`
    - `panels/command_palette.rs`, `panels/welcome_gallery.rs`, `panels/sample_thumbs.rs`, `panels/keepout_inspector.rs`
    - `app/{shortcuts,commands,menus,toolbar,modals,pane_behavior,status_bar}.rs`
    - `viewport/gizmos/{part_transform,stock_wcs,measure_reach,boundary,rotary,sketch,mod}.rs`, `viewport/overlays.rs`
- **Files:**
  - `crates/chip-bdd/src/steps/params/gui_mcp.rs` — add `3` compact closed-set `kebab-case` `StepParam` enums: `GuiModalKind`, `InspectorTabKind`, and `WorkspaceShortcutKind`
  - `crates/chip-bdd/src/steps/gui/inspectors_modals.rs` *(NEW)* — headless `egui` step bindings for operation/setup/sketch inspectors and modals (with multi-frame `<= 1.0 px` outer-rect stability checks and zero-exotic-glyph assertions)
  - `crates/chip-bdd/src/steps/gui/workspace_gizmos.rs` *(NEW)* — headless `egui` step bindings for simulation/G-code/diagnostics panes, backplot inspector, command palette/shortcuts/menus/toolbar/`Esc` cascade, welcome gallery, `PartTransformGizmo` `G`/`R` drag + Undo + `KeepoutInspector`, and 27-pt WCS overlay / ViewCube / reach legend / manual tab placement
  - `crates/chip-bdd/src/steps/gui/mod.rs` & `crates/chip-bdd/src/builders/gui_harness.rs` — register new GUI step modules and extend headless frame-pumping / rect-stability / drag-interaction / glyph-audit helpers as needed (keeping every `.rs` file `<= 2,500` LOC)
  - `crates/chip-bdd/src/p44_negative_tests.rs` — Rule 4 negative unit tests for `GuiModalKind`, `InspectorTabKind`, and `WorkspaceShortcutKind`, plus negative assertions (e.g., modal validation errors, out-of-range expression rejections, `Esc` dismiss order)
  - `crates/chip-gui/src/` *(only if headless 10-frame stability or glyph/interaction tests uncover genuine resize-creep bugs, tofu glyphs, or broken modal/shortcut state transitions—fix root causes directly)*
  - `behavior/gui/inspectors_and_modals.feature` — untag `9` `@gui` scenarios
  - `behavior/gui/workspace_shortcuts_and_gizmos.feature` — untag `6` `@gui` scenarios
- **New Dependencies:** None.
- **Invariants Preserved:**
  - **10-Frame Layout Stability (`AGENTS.md` §4):** Every modal and inspector opened during `p44-m6` is pumped for `10` consecutive headless frames and asserted to exhibit `<= 1.0 px` outer-rect width/height drift after layout settles.
  - **Zero Exotic Unicode Glyphs (`AGENTS.md` §4):** Assert rendered `egui` text shapes contain zero tofu-prone symbols (`☑`, `☐`, `▾`, `▸`, `↳`, `✓`, etc.).
  - **`@gui` 4-Driver Semantics:** All `15` scenarios carry `@gui` so they pass on `InProcess` and `GUI` (`15/15` each) and cleanly classify as `NotApplicableToDriver` on `CLI` and `MCP` (`0` `Not Yet Supported`).
  - Zero modifications to any of the `83` pre-existing `.feature` files (`behavior/RULES.md` Rule 5).
  - Both default and `--no-default-features --features flatpak-portal` Clippy/builds on `chip-gui` remain warning-free.
  - Every new or touched `.rs` file stays strictly `<= 2,500` LOC.

---

## Proposed Changes

### 1. Three Closed-Set `StepParam` Templates (`GuiModalKind`, `InspectorTabKind`, `WorkspaceShortcutKind`)
Keep the BDD step vocabulary compact and high-reuse per `behavior/RULES.md` Rules 1 & 4:
- **`GuiModalKind`** (`kebab-case`):
  - `tool-library`, `machine-manager`, `post-profile-inspector`, `settings`, `project-properties`, `soft-jaws-wizard`, `fixture-plate-wizard`, `flip-jig-wizard`, `mesh-import`, `vector-import`, `welcome-gallery`, `command-palette`.
- **`InspectorTabKind`** (`kebab-case`):
  - Operation tabs: `op-tool`, `op-geometry`, `op-heights`, `op-passes`, `op-linking`, `op-advisor`.
  - Setup tabs: `setup-stock`, `setup-wcs`, `setup-heights`, `setup-fixtures`, `setup-parts`, `setup-rotary`.
  - Dedicated inspectors: `sketch-inspector`, `keepout-inspector`, `backplot-inspector`, `simulation-timeline`, `gcode-preview`, `diagnostics-log`.
- **`WorkspaceShortcutKind`** (`kebab-case`):
  - `command-palette-toggle`, `escape-cascade`, `gizmo-translate-g`, `gizmo-rotate-r`, `undo-ctrl-z`, `redo-ctrl-y`, `regenerate-ctrl-g`, `camera-reset-fit`, `wcs-27pt-overlay`, `viewcube-snap`, `reach-legend-toggle`, `manual-tab-placement`.

### 2. Inspectors & Modals Coverage (`behavior/gui/inspectors_and_modals.feature` — `9` `@gui` Scenarios)
Drive real `ChipCutterApp::new_headless` / `HeadlessBrowserSession` sessions with realistic project fixtures and interactive widget clicks/edits + 10-frame `<= 1.0 px` stability & glyph audits:
1. **2.5D & Specialty Operation Pass Tabs:** Open `op-passes` across Face, Pocket, Contour, Adaptive, Drill, Thread Mill, V-Carve, Slot/Chamfer, and Undercut operations; toggle key controls (`stepover`, `stepdown`, `finishing passes`, `holding tabs`, `helical/ramp entry`) and verify dirty flagging + layout stability.
2. **3D Surface & Rotary Operation Pass Tabs:** Open `op-passes` across Parallel, Scallop, Contour 3D, Pencil, Spiral, Radial, 3D Deburr, and 4th-axis Rotary operations; edit cusp/stepover/boundary/rotary settings and verify state mutation + stability.
3. **Operation Shared Tabs & Machinability Advisor Card:** Exercise `op-tool`, `op-geometry`, `op-heights`, `op-linking`, `avoid_card`, `cutting_area_cards`, and `op-advisor` (apply recommended feeds/speeds, inspect spindle power/deflection warnings) with clean Undo/Redo verification.
4. **Setup Inspector All Tabs:** Cycle through `setup-stock`, `setup-wcs`, `setup-heights`, `setup-fixtures` (including catalog editors & fixture plate grid), `setup-parts` (part placement cards), and `setup-rotary` (A-axis orientation & tailstock), editing values and verifying document updates.
5. **`ToolLibraryModal` & Project Tool Inspector:** Open `tool-library`, create/duplicate/edit cutter geometry (`geometry_editor.rs`) and material presets (`presets_editor.rs`), filter/search tools, inspect project tool overrides, and verify 10-frame rect stability.
6. **`MachineManager` & `PostProfileInspector` Modals:** Open `machine-manager` and `post-profile-inspector`, inspect built-in read-only guardrails, clone a user profile, edit machine/post parameters (plus machine tool-swap flow), and verify persistence and read-only protection of built-ins.
7. **`SettingsModal` & `ProjectProperties`:** Open `settings` (units, theme, rendering/simulation preferences, MCP settings) and `project-properties` (metadata, active machine/post summary, stock defaults), toggle settings, verify persistence and 10-frame stability.
8. **Workholding Wizards & Mesh/Vector Import Modals:** Open `soft-jaws-wizard`, `fixture-plate-wizard`, `flip-jig-wizard`, `mesh-import`, and `vector-import` modals; configure parameters, preview/apply valid inputs, test invalid-input validation feedback, and verify 10-frame stability.
9. **`SketchInspector` Interactive Authoring:** Open `sketch-inspector`, create/select/edit/remove parametric sketch entities (`entity_editors.rs`), verify live geometry update and dirty-op propagation.

### 3. Workspace Panes, Shortcuts, & 3D Gizmos (`behavior/gui/workspace_shortcuts_and_gizmos.feature` — `6` `@gui` Scenarios)
1. **`SimulationTimeline`, `GCodePreview`, & `DiagnosticsLog` Panes:** Run simulation in headless GUI, scrub `simulation-timeline` playback controls (`play/pause`, `step`, `scrub`, metrology toggles), inspect synchronized `gcode-preview` line highlighting, and click diagnostics in `diagnostics-log` to jump timeline position.
2. **`BackplotInspector` Override, Reload, & Exit:** Enter standalone G-code backplot mode, override tool diameter/target/stock parameters in `backplot-inspector`, trigger reload/re-verification, and cleanly exit back to normal CAM workspace mode.
3. **`CommandPalette`, Global Shortcuts, Menus/Toolbar, & `Esc` Cascade:** Open `command-palette`, fuzzy-search and execute commands, traverse top menu bar and toolbar actions, trigger keyboard shortcuts (`Ctrl+G`, `Ctrl+Z`, `Ctrl+Y`), and verify deterministic `Esc` dismiss cascade (palette → modal → active tool/gizmo → selection).
4. **`WelcomeModal` & Sample Launch:** Open `welcome-gallery`, filter categories, inspect sample thumbnails/cards, and launch a built-in sample project into an active workspace with camera fit.
5. **`PartTransformGizmo` `G`/`R` Drag + Undo + `KeepoutInspector`:** Select a Setup part placement, activate `PartTransformGizmo` translate (`G`) and rotate (`R`) modes, synthesize pointer drag events to move/rotate the part, verify exact transform delta and single-step `Ctrl+Z` Undo restoration, and edit/toggle a keepout zone in `keepout-inspector`.
6. **27-Point WCS Overlay, ViewCube, Reach Legend, & Manual Tab Placement:** Toggle the 27-point WCS anchor overlay (`stock_wcs.rs`) and select an alternate box/cylinder anchor point, click ViewCube faces/corners to snap camera orientation, enable the tool-reach legend overlay (`measure_reach.rs`), and place/remove a manual holding tab via viewport interaction (`boundary.rs`).

### 4. Headless Guardrails & Rule 4 Negative Tests
- Add a shared `assert_modal_stability_and_ascii_glyphs` helper in `crates/chip-bdd/src/builders/gui_harness.rs` invoked across every modal/inspector scenario so regressions in `egui` frame-to-frame layout stability (`> 1.0 px` over 10 frames) or exotic Unicode glyph usage fail immediately.
- Add Rule 4 negative tests in `crates/chip-bdd` covering `GuiModalKind`, `InspectorTabKind`, and `WorkspaceShortcutKind` parsing rejection and invalid GUI input paths.

---

## BDD Scenarios Planned

Untags **`15` `@gui` scenarios** across **`2` new `.feature` files** (bringing cumulative Phase 44 active totals from `277` after `p44-m5` to the full **`292` Active scenarios** across **`96` `.feature` files**):

| Feature File | Scenarios Untagged | Tag | 4-Driver Expectation |
|---|---:|---|---|
| `behavior/gui/inspectors_and_modals.feature` | `9` | `@gui` | `InProcess` (`9/9`) & `GUI` (`9/9`) pass; `CLI` & `MCP` cleanly classify `NotApplicableToDriver` (`0` NYS) |
| `behavior/gui/workspace_shortcuts_and_gizmos.feature` | `6` | `@gui` | `InProcess` (`6/6`) & `GUI` (`6/6`) pass; `CLI` & `MCP` cleanly classify `NotApplicableToDriver` (`0` NYS) |

- **Rule 4 Negative Tests:** All `3` new GUI `StepParam` enums and modal/input validation failure cases covered by unit tests in `crates/chip-bdd`.

---

## Verification Plan

1. **Formatting & Lints (Standard + Flatpak Portal):**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
   - `cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings`
2. **GUI Hygiene & Unit Tests:**
   - `WGPU_BACKEND=vulkan cargo test --locked -p chip-gui --test ui_hygiene_guards --test workspace_polish --test docs_samples_parity --test gui_mcp_e2e`
   - `WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd`
3. **4-Driver BDD Execution & Multi-Seed Determinism:**
   - `CHIP_BDD_DRIVER=gui WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=in-process WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=cli WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=mcp WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd`
   - `WGPU_BACKEND=vulkan CHIP_BDD_SEEDS=3 cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported --fail-on-ignored`
4. **Step-Stats Parity & Hygiene Audits:**
   - `cargo run --locked -p chip-bdd --bin bdd-report -- --step-stats`
   - `python3 scripts/update_progression.py --check-step-stats-parity`
   - Confirm every new/modified `.rs` file stays `<= 2,500` LOC and zero edits occurred to any of the `83` pre-existing `.feature` files.
