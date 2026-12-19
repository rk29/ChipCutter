# Milestone p47-m5 Implementation Plan — Setup & Contour Inspector Pattern, Nesting, & Shared-Tab GUI

## Goal

Expose ChipCutter's parametric model patterning, per-placement mirroring, 2D true-shape sheet nesting, and `Contour2D` shared holding tabs cleanly inside the desktop GUI (`chip-gui`), complete with single atomic Undo/Redo snapshots, live utilization and overflow feedback, distinct viewport rendering for shared holding bridges, and clean headless API hooks for `p47-m6` GUI BDD testing. Respect all `<= 2,500` LOC guardrails by adding a dedicated `nesting_patterns_card.rs` submodule and placing all new Phase 47 Setup Inspector GUI tests in `nesting_patterns_tests.rs` (never growing `setup_inspector/tests.rs`, which is already at `2,411` LOC).

---

## Scope & Ownership

- **Branch / Worktree:** `phase-47-m5` / `../ChipCutter-wt-p47-m5` (Wave 2 — depends on `p47-m1` landing on phase branch, and integrates `p47-m4` sheet-nesting/shared-tab DTOs upon landing; 100% disjoint from `p47-m4`)
- **Crates & Files Owned:**
  - `crates/chip-gui/src/panels/setup_inspector/`:
    - `nesting_patterns_card.rs` (new module wired into `wcs_tab.rs` / `mod.rs`):
      - Collapsible **Patterns & 2D Sheet Nesting** card with two clean sub-tabs/sections:
        1. **Pattern Generator:** Mode selector (`Rectangular 2D` | `Polar` | `Mirror`), source part picker, counts/spacings/radius/angles/mirror-plane controls, `Apply Pattern` and `Clear Pattern` buttons — committing a single atomic `UndoHistory` snapshot (`"Apply Part Pattern"` / `"Clear Part Pattern"`) and invalidating CAD compose caches.
        2. **2D Sheet Nesting:** Sheet `W` / `H` (`ParamLength`/display-unit inputs), Border Margin, Tool-D / Part Spacing, Grain Direction selector (`Locked 0 deg` | `Grain Parallel 0/180` | `Orthogonal 90` | `Free Angle`), per-part quantity spinners (`1..=64`), `Allow Mirror` toggle, `Sync Stock to Sheet` toggle, `Nest Sheet` action button (single atomic `UndoHistory` snapshot `"Nest Sheet Parts"`), and live **Utilization `%` + Overflow badge** readout (`Placed X / Y | Utilization ZZ.Z%` + amber overflow warning pill when `unplaced_overflow` is non-empty).
    - `part_placements_card.rs` (currently `1,742` LOC — keep strictly `<= 2,100` LOC):
      - Add per-placement `Mirror X` and `Mirror Y` toggle controls (single atomic `UndoHistory` snapshot + CAD compose refresh).
      - Display compact ASCII instance/pattern badges (e.g., `[#r0_c1]`, `[MX]`, `[MY]`) beside instanced or mirrored placements.
    - `nesting_patterns_tests.rs` (new `#[cfg(test)]` submodule — **do not add** to `setup_inspector/tests.rs`, which is already `2,411` LOC!):
      - Unit tests and 10-frame headless `egui` layout stability tests (`<= 1.0 px` width/height drift) across Dark and Light themes for `nesting_patterns_card.rs`, `part_placements_card.rs` mirror/instance controls, and Contour Inspector `Shared Holding Tabs`, plus static check verifying zero exotic Unicode glyphs.
  - `crates/chip-gui/src/panels/operation_inspector/passes_tab/milling_2d.rs` (currently `841` LOC):
    - Inside the `Contour2D` **Holding Tabs** section, add a `Shared Holding Tabs (Bridge Adjacent Parts)` checkbox and optional `Max Bridge Gap` numeric input bound to `HoldingTabsConfig.shared_tabs` and `shared_tab_max_gap_mm`, marking the operation `Dirty` and recording an atomic Undo snapshot on edit.
  - `crates/chip-gui/src/viewport/`:
    - Update `TabMarker3D` viewport overlay/mesh builder so shared bridges (`marker.is_shared_bridge == true`) render with a distinct visual accent (e.g., cyan/teal bridge span color + dual-end bridge brackets) clearly distinguishable from standard single-contour amber holding tabs in both Dark and Light viewport themes.
  - `crates/chip-gui/src/app/headless_api/`:
    - Expose clean programmatic UI-inspection helpers (reading rendered card status, utilization/overflow badge text, placement mirror/instance state, and Contour2D shared-tab state) while ensuring `p47-m6`'s `GuiDriver` drives real rendered `egui` widgets/buttons rather than bypassing the UI.
- **New Dependencies:** None (`0` new external crates).
- **Invariants Preserved:**
  - Zero exotic Unicode glyphs (`☑`, `☐`, `▾`, `▸`, `↳`, `✓`) in any inspector card, badge, or viewport overlay; use `widgets::paint_icon` or plain ASCII (`[x]`, `[ ]`, `[MX]`, `[MY]`, `#id`).
  - Zero frame-to-frame resize creep (`<= 1.0 px` drift across 10 consecutive headless `egui` frames in Dark and Light themes; never pair `ui.horizontal_top` + `ui.add_space(gap)` against `available_width()`).
  - `crates/chip-gui/src/panels/setup_inspector/tests.rs` remains untouched at `2,411` LOC; every touched/new `.rs` file remains `<= 2,500` LOC.
  - Zero `unwrap()`/`expect()` in library code outside `#[cfg(test)]`.

---

## Proposed Design

### 1. Setup Inspector Patterns & Nesting Card (`nesting_patterns_card.rs`)

- **UI Layout Discipline:**
  - Use `egui::Grid` or bounded `ui.spacing_mut().item_spacing.x = 6.0` rows with explicit `DragValue` / `ComboBox` widths so the card never feeds `available_width()` back into its parent `ScrollArea`.
  - Persist ephemeral form inputs (`SetupNestingUiState`: pattern mode, counts, spacings, sheet W/H, margin, tool-D spacing, grain rule, per-part quantities map, `allow_mirror`, `sync_stock`, `last_nest_report: Option<SheetNestReport>`) cleanly inside `SetupInspectorState` (reset or refreshed when switching active setup or tab).
- **Atomic Undo/Redo Integration:**
  - Applying a pattern, clearing a pattern, running `Nest Sheet`, or toggling `Mirror X` / `Mirror Y` emits a single `SetupInspectorMutation` label (`"Apply Part Pattern"`, `"Nest Sheet Parts"`, `"Toggle Part Mirror"`) so `Ctrl+Z` restores the exact pre-pattern/pre-nest placements (and pre-sync stock if `sync_stock` was enabled) in one step, and `Ctrl+Y` reapplies them cleanly.
- **Utilization & Overflow Readout:**
  - After running `Nest Sheet`, display a compact status strip:
    - All placed: `Nested 6/6 parts | Sheet utilization: 68.4%`
    - Overflow present: `Nested 4/6 parts (2 overflow) | Sheet utilization: 79.2%` with tooltip listing the unplaced part keys and reasons.

### 2. Per-Placement Mirror & Instance Badges (`part_placements_card.rs`)

- For each placement row in `PartPlacementsCard`:
  - Show compact ASCII instance tag `#<instance_id>` when `placement.instance_id.is_some()`.
  - Add inline `MX` and `MY` toggle buttons (`selectable_label` with tooltip `"Mirror part across local X (YZ plane)"` / `"Mirror part across local Y (XZ plane)"`) that flip `placement.mirror_x` / `placement.mirror_y`, invalidate the composed setup CAD cache, and mark setup ops `Dirty`.

### 3. Contour2D Shared Holding Tabs UI & Viewport Bridge Markers (`milling_2d.rs`, `viewport/`)

- In `operation_inspector/passes_tab/milling_2d.rs`, when `tabs.enabled` is checked, show:
  - `Shared holding tabs` checkbox (`tabs.shared_tabs`), with tooltip explaining automatic bridge pairing between closely spaced adjacent nested contours.
  - When `tabs.shared_tabs` is checked, show an optional `Max bridge gap` field (defaulting to auto `1.5 * tool_d + 2 mm` when cleared).
- In `viewport/` tab marker geometry generation, color `is_shared_bridge == true` markers with a dedicated high-contrast shared-bridge palette entry in `AppTheme` (distinct in both Dark and Light themes) so operators can visually verify every shared bridge before posting G-code.

---

## BDD Scenarios Prepared

- Prepares the desktop GUI surface for `behavior/gui/nesting_patterns_and_shared_tabs_ui.feature` (`3` scenarios, untagged in `p47-m6`).

---

## Verification Plan

1. **Unit & Headless `egui` / `wgpu` Tests:**
   - `WGPU_BACKEND=vulkan cargo test --locked -p chip-gui` including all new tests in `nesting_patterns_tests.rs`:
     - Rectangular/Polar/Mirror pattern application & single-step Undo/Redo.
     - Sheet nesting UI invocation, utilization `%` & overflow badge verification, and Undo/Redo.
     - Per-placement `Mirror X` / `Mirror Y` toggle & instance badge rendering.
     - Contour2D `Shared Holding Tabs` toggle & viewport `TabMarker3D.is_shared_bridge` rendering.
     - 10-frame headless `egui` layout stability (`<= 1.0 px` drift) in Dark & Light themes and zero exotic Unicode glyphs check.
2. **Lint & Format:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked -p chip-gui --all-targets -- -D warnings`
   - `cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings`
3. **File Size Guardrail Check:**
   - Confirm `setup_inspector/tests.rs` remains untouched (`2,411` LOC) and every touched/new `.rs` file (`nesting_patterns_card.rs`, `part_placements_card.rs`, `nesting_patterns_tests.rs`, `milling_2d.rs`) stays `<= 2,500` LOC.
