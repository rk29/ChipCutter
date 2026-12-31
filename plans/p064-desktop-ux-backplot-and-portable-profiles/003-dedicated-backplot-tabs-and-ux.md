[Phase 64 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Milestone p64-m3 — Dedicated `[NC]` Backplot Tabs & Ergonomic Workspace

**Wave:** 3 *(Sequential — runs after `p64-m2` lands on the Phase 64 branch)*
**Branch / Worktree:** `phase-64-m3` / `../ChipCutter-wt-p64-m3`

---

## 1. Bottom Line & Goal

Elevate external G-code backplotting and 6-check volumetric verification from a CAM-project sub-mode (`WorkspaceMode::GCodeBackplot`) into first-class **`TabContent::GCodeBackplot` (`[NC]`) workspace tabs** with zero CAM chrome leaks across all `6` shell surfaces, simultaneous 3D Viewport + searchable Interactive G-Code Listing + docked Playback Scrubber & Display Bar + Diagnostics + `DisplayUnit`-aware collapsible `backplot_inspector`, sticky amber `"Config changed — Re-Verify"` indicator + opt-in debounced auto-reverify, `ParseOptions` / `Box Min/Max` / `Auto/CPU/GPU` controls, `Reload from Disk`, JSON report export, `Open Recent`, and `Space`/`Esc` shortcuts.

---

## 2. Architecture & Design Invariants

### 2.1 First-Class `TabContent::GCodeBackplot` (`crates/chip-gui/src/app/backplot_tab.rs`, `backplot.rs`, `tabs.rs`)
- **Dedicated Tab Isolation:**
  - Opening any `.nc`, `.ngc`, `.tap`, `.gcode`, or `.cnc` file via `File -> Open...`, drag-and-drop, `Open Recent`, Command Palette, or embedded MCP `gui_open_gcode_backplot` opens a dedicated `TabContent::GCodeBackplot(Box<BackplotTab>)` tab (or focuses the already-open `[NC]` tab for that canonical path).
  - Multiple external G-code backplot tabs, CAM project tabs, Machine Definition tabs, and Post-Processor tabs coexist side-by-side without hijacking an open CAM project tab, spawning orphaned `"Untitled Job"` tabs, or triggering unsaved-CAM close prompts.
  - Closing a `[NC]` tab cancels any in-flight background verification worker immediately and closes without prompting to save a CAM project.
  - Retire `WorkspaceMode::GCodeBackplot` inside `ProjectTab` so CAM projects and external backplots never share or leak mutable mode flags.

### 2.2 Zero CAM Chrome Leaks Across All 6 Shell Surfaces
When a `TabContent::GCodeBackplot` tab is active, every desktop shell surface adapts cleanly to Backplot mode:
1. **Top Menu Bar (`app/menus.rs`):** Shows `File` (Open, Open Recent, Reload from Disk, Export Verification JSON..., Close Tab), `View` (Camera presets, Display toggles, Reset Layout), and `Help` — hiding CAM-only `Setup`, `Operation`, `Sketch`, and `Post` authoring menus.
2. **Top Toolbar (`app/toolbar.rs`):** Shows Backplot actions (`Re-Verify`, `Reload from Disk`, `Export JSON`, `Camera Fit`, and active `Auto/CPU/GPU` engine status) — hiding CAM `Generate`, `New Op`, `Workholding`, and `Post G-Code` buttons.
3. **Left Pane (`panels/backplot_listing.rs`):** Hosts the **Interactive G-Code Listing** (line numbers, syntax-accented G/M words, search input with match navigation, `Prev Issue` / `Next Issue` jump buttons synchronized with Diagnostics and 3D playback move highlight) paired at the bottom with a docked compact **Playback Scrubber & Display Bar** (`Play/Pause`, `Step Prev Move`, `Step Next Move`, timeline scrubber, speed selector `0.25x–16x`, and `Stock` / `Heatmap` / `Trail` visibility toggles).
4. **Bottom Pane (`panels/diagnostics.rs`):** Shows Backplot Verification Diagnostics (clickable issue rows that scroll and highlight the offending G-code line in the left pane and seek the 3D playback cursor).
5. **Right Pane (`panels/backplot_inspector.rs`):** Hosts the `DisplayUnit`-aware collapsible `backplot_inspector` configuration cards.
6. **Persistent Bottom Status Bar & Viewport HUD (`app/status_bar.rs`, `viewport_controller/`):** Shows active NC filename, line count, verification pass/warning/error summary, active compute backend, and playback cursor line/XYZ/feed — omitting CAM setup/operation counts and CAD picking prompts.

### 2.3 Ergonomic `DisplayUnit`-Aware `backplot_inspector` & Auto-Reverify
- **Sticky Header Bar:** Always visible above the scrollable inspector cards:
  - Primary **`Re-Verify`** action button, **`Reload from Disk`**, **`Export Verification JSON...`**, an amber **`Config changed — Re-Verify`** badge whenever stock, tool, target CAD, parser, or engine parameters diverge from `last_report`, and an opt-in **`Auto Re-Verify`** toggle (debounced `~350 ms` to avoid thrashing background workers while typing numeric values).
- **Collapsible `section_card`s Using `DisplayUnit` Numeric Inputs (`widgets/numeric.rs`):**
  1. **`Tool Table`:** Detected `T<n>` tools with editable cutter geometry, diameter, flute length, and stickout formatted in active `DisplayUnit` (`mm` or `in`).
  2. **`Raw Stock`:** Explicit stock-bounds mode selector (`Box Min/Max` vs. `Centered` + `Cylinder`) with unit-aware numeric bounds (`X/Y/Z Min/Max` or `Width/Depth/Height` + `Origin`).
  3. **`Target CAD`:** Optional `.step`/`.stl`/`.obj`/`.3mf` target solid selector & clear control for gouge/excess metrology.
  4. **`Parser & Units`:** Exposes `ParseOptions` directly — `Units Fallback` (`mm`/`in`), `Arc IJK Mode` (`Incremental`/`Absolute`), and `Block Delete` (`/` skip toggle).
  5. **`Machine & Verification`:** Machine travel/spindle envelope selection, simulation engine/resolution, and compute backend (`Auto` / `CPU` / `GPU`).
- **Keyboard Shortcuts (`app/shortcuts.rs`):** In an active dedicated backplot tab, `Space` toggles playback Play/Pause (when no text input has focus) and `Escape` clears listing search focus or active diagnostic highlight cleanly.
- **Persistence & Recent Files:** Record opened `.nc`/`.ngc`/`.tap`/`.gcode`/`.cnc` paths in `prefs.recent_files` (`Open Recent`) and add structured JSON export via canonical `VerifyGcodeReportJson` (`crates/chip-project/src/reports/`).

### 2.4 Embedded GUI MCP & Proactive Modularization
- Route `gui_open_gcode_backplot` (`crates/chip-gui/src/app/mcp_bridge/`) to open or focus a dedicated `TabContent::GCodeBackplot` tab and return its `tab_id` + `VerifyGcodeReportJson`.
- Extract `crates/chip-gui/src/app/backplot_tab.rs` and `crates/chip-gui/src/panels/backplot_listing.rs` so `app/mod.rs`, `app/tabs.rs`, `app/pane_behavior.rs`, and `panels/backplot_inspector.rs` remain well below `2,500` LOC.

---

## 3. Crate & File Ownership

- `crates/chip-project/src/backplot.rs` *(if additive `BoxMinMax` / report helper extensions are needed)*
- `crates/chip-gui/src/app/{mod.rs, tabs.rs, tab_bar.rs, backplot.rs, backplot_tab.rs, menus.rs, toolbar.rs, status_bar.rs, shortcuts.rs, pane_behavior.rs, mcp_bridge/}`
- `crates/chip-gui/src/panels/{backplot_inspector.rs, backplot_listing.rs, diagnostics.rs}`
- `behavior/gui/dedicated_backplot_tabs_and_workspace.feature`
- `crates/chip-bdd/src/{driver/gui/, steps/, negative_tests/}`

---

## 4. Incoming `@ignore` BDD Scenarios Untagged by `p64-m3`

All `16` scenarios (`23` expanded rows) in [`behavior/gui/dedicated_backplot_tabs_and_workspace.feature`](../../behavior/gui/dedicated_backplot_tabs_and_workspace.feature):

1. `Opening an external G-code file creates a dedicated backplot tab beside an open CAM project tab`
2. `Re-opening an already open external G-code file focuses its existing backplot tab without creating a duplicate`
3. `Active dedicated backplot tab hides CAM authoring menus, toolbars, and status chrome`
4. `Closing a dedicated backplot tab closes immediately without prompting to save a CAM project`
5. `Dedicated backplot workspace displays the interactive G-code listing, playback scrubber, diagnostics, and inspector together`
6. `Searching G-code text and jumping to the next verification issue scrolls and highlights the matching G-code line`
7. `Editing backplot stock or parser settings displays the stale configuration indicator until re-verified`
8. `Enabling opt-in auto-reverify in the backplot inspector triggers re-verification after a configuration change`
9. `Configuring backplot stock mode <stock_mode> and compute backend <backend_mode> updates verification execution` (`box-min-max / auto`, `centered / cpu`, `box-min-max / gpu`)
10. `Configuring backplot parser option <parser_option> updates external G-code parsing` (`units-fallback-inch`, `arc-ijk-absolute`, `block-delete-enabled`)
11. `Backplot inspector numeric controls format dimensions in <unit> display units` (`millimeter`, `inch`)
12. `Reloading a modified external G-code file from disk refreshes the backplot listing and diagnostics`
13. `Pressing <shortcut_action> inside an active dedicated backplot tab executes its backplot shortcut` (`space-toggle-playback`, `escape-clear-search`)
14. `Exporting a backplot verification report writes a structured JSON file matching active diagnostics`
15. `Opening an external G-code file adds it to Open Recent for direct reopening`
16. `Dedicated backplot tab bar and workspace panels maintain within 1 px drift and zero exotic glyphs in <theme> theme` (`light`, `dark`)

Back every new `Then` verifier with deterministic negative unit tests (`assert_rejects_mutations!`) in `crates/chip-bdd/src/negative_tests/dedicated_backplot_tabs.rs`.

---

## 5. Verification Commands

```bash
cargo fmt --all -- --check
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked --workspace --all-targets -- -D warnings
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-project -p chip-gui -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-bdd --lib --test honesty_guards -- --test-threads=4
WGPU_BACKEND=vulkan CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver gui --filter "dedicated_backplot_tabs_and_workspace|gcode_backplot|desktop_camera_navigation_and_panels" --fail-on-unsupported
```
