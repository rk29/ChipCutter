# Milestone 131 Implementation Plan — Unified Quick Orientation & Stock Placement Desktop UX, 3-Driver BDD Parity, & Spec Sync

## Goal

Unify per-setup model orientation/placement and stock orientation/placement into cohesive, intuitive desktop UI panels (Future Phase items **4.1 UX** and **4.2 UX**), verify all Phase 34 capabilities end-to-end across all three BDD drivers (`InProcess`, `CLI`, `GUI`) with zero unsupported scenarios, and pass the complete Phase 34 release verification gate and spec synchronization:
1. **Upgraded Quick Orientation & Placement Panel (`chip-gui`):** Deliver a unified, intuitive **Model Orientation & Placement** control set in the Setup Inspector (scoped cleanly to the active Setup's rigid `Setup.model_transform`) and clarify the Model Inspector's boundary between **Per-Setup Orientation & Placement** vs. **Project-Level Scale, Role, & Import Units** — supporting arbitrary axis/angle rotation, interactive 3D face & edge picking (`Lay Flat on Face`, `Align Edge to +X/+Y`), direct Euler `Rx/Ry/Rz`, explicit XYZ translation, and quick placement buttons (`Center XY`, `Drop Bottom to Z=0`, `Align Top to Z=0`, `Reset`), all atomically undoable.
2. **Stock Orientation & Placement UI (`chip-gui`):** Add a matching **Stock Orientation & Placement** `section_card` in `Setup Inspector → [Stock]` (`stock_tab.rs`) using the exact same two-column `inspector_grid` vocabulary (arbitrary axis/angle, direct `Rx/Ry/Rz`, `Move X/Y/Z`, and `Reset`) plus an inline volumetric-sim indicator when X/Y tilt is active.
3. **UI Guardrails & Multi-Frame Stability:** Enforce plain ASCII / procedural vector icons only (no exotic Unicode glyphs) and add headless multi-frame `egui` layout-stability tests (`<= 1.0 px` drift across 10 consecutive frames).
4. **3-Driver BDD Parity & Phase 34 Verification Gate:** Wire all new Phase 34 `.feature` scenarios across `InProcessDriver`, `CliDriver`, and `GuiDriver` (leaving all existing `.feature` files untouched per Rule 5), pass `bdd-report --driver all --fail-on-unsupported` with `CHIP_BDD_SEEDS=5`, and finalize all subsystem specs.

---

## Scope & Ownership

- **Crates & Files:**
  - `chip-gui`:
    - `crates/chip-gui/src/widgets/orientation_panel.rs` (shared reusable two-column rigid orientation & placement widget used by Setup Model Pose & Setup Stock Pose for 100% consistent UX)
    - `crates/chip-gui/src/panels/mod.rs` (`ViewportPickMode::PickSetupLayFlatFace`, `ViewportPickMode::PickSetupAlignEdge { target_axis }`)
    - `crates/chip-gui/src/panels/setup_inspector/mod.rs`, `wcs_tab.rs`, `stock_tab.rs`
    - `crates/chip-gui/src/panels/model_inspector.rs`
    - `crates/chip-gui/src/app/viewport_controller/picking.rs` (handling face/edge pick actions for per-setup `Lay Flat on Face` and `Align Edge to +X/+Y` on both STEP B-Rep and STL/OBJ/3MF meshes)
    - `crates/chip-gui/src/app/pane_behavior.rs` (Viewport Pick Guidance HUD banners for the new per-setup face/edge pick modes)
    - `crates/chip-gui/src/app/headless_api/` (ensuring `GuiDriver` covers all new M128–M131 actions)
  - `chip-bdd`:
    - New feature files (zero edits to existing `.feature` files!):
      - `behavior/setups/rotary_fixtures_and_plate_clamps.feature`
      - `behavior/setups/per_setup_orientation_and_stock_placement.feature`
    - `crates/chip-bdd/src/driver/mod.rs`, `in_process/`, `cli/`, `gui/`, `crates/chip-bdd/src/steps/`
  - `specs/`:
    - `specs/03-setups-wcs.md`, `specs/06-simulation.md`, `specs/08-ui-viewport.md`, `specs/09-persistence-cli.md`, `specs/10-roadmap.md`
- **New Dependencies:** None.
- **Invariants Preserved:**
  - Zero `unsafe`, zero `unwrap()`/`expect()` in library crates.
  - Zero exotic Unicode glyphs in `chip-gui` (only procedural vector icons via `widgets::paint_icon` or plain ASCII labels like `+X`, `+Y`, `Rx/Ry/Rz`, `deg`, `[x]`).
  - Zero frame-to-frame layout creep (`<= 1.0 px` outer rect drift over 10 consecutive headless `egui` frames).
  - Zero idle per-frame document clones; every committed edit records a single atomic `UndoHistory` snapshot.
  - Zero modifications to existing `.feature` files (Rule 5).

---

## Proposed Changes

### 1. Shared Rigid Orientation & Placement Widget (`crates/chip-gui/src/widgets/orientation_panel.rs`)
- Build a clean, reusable two-column `inspector_grid` control component for rigid 3D pose editing (`rotate_deg: [f64; 3]`, `translate_mm: [f64; 3]`):
  - **Arbitrary Axis & Angle Row:**
    - Axis selector (`X`, `Y`, `Z`, or `Custom [ax, ay, az]` vector inputs) + unit-aware angle input (`deg`, supporting negative angles and drag-scrubbing) + **`Apply Rotation`** button (invoking exact quaternion/matrix `rotated_axis_angle_deg`, never fighting gimbal lock).
    - Compact quick-increment chips (`-90`, `+90`, `180`) for the selected axis without cluttering the panel.
  - **Direct Euler Rotation Rows (`Rotate X`, `Rotate Y`, `Rotate Z`):**
    - Three aligned `drag_angle_deg` controls (`deg`) showing live canonical angles and allowing exact numeric entry (e.g., `22.5`, `-15.0`, `180.0`).
  - **Explicit Translation / Placement Rows (`Move X`, `Move Y`, `Move Z`):**
    - Three aligned unit-aware `drag_length_mm` inputs (`mm` or `in`, respecting `project.display_units`).
  - **Reset Button:** Single-click **`Reset Orientation & Placement`** restoring `[0, 0, 0]` rotation and `[0, 0, 0]` translation (disabled when already identity).
  - Strictly uses `ui.spacing_mut().item_spacing.x` (no `horizontal_top` + `add_space` feedback loops) and plain ASCII text only.

### 2. Upgraded Per-Setup Model Orientation & Placement UX (`setup_inspector/`, `model_inspector.rs`, `picking.rs`)
- **Setup Inspector → Model Orientation & Placement Card (`wcs_tab.rs` / `setup_inspector/mod.rs`):**
  - Add a collapsible **`Model Orientation & Placement (This Setup)`** `section_card` in the Setup Inspector (visible whenever a 3D STEP/mesh model is loaded), clearly showing the active Setup name (e.g., `"Applies only to Setup 2 (G55) — other Setups keep their own orientation"`).
  - Include:
    - **Interactive 3D Viewport Alignment Row:**
      - **`Lay Flat on Clicked Face...`** (`ViewportPickMode::PickSetupLayFlatFace { setup_idx }`) — clicks any STEP planar face or mesh triangle to orient its normal to `-Z` for this Setup only.
      - **`Align Edge to +X...`** (`ViewportPickMode::PickSetupAlignEdge { setup_idx, target_axis: AlignEdgeTarget::PosX }`) and **`Align Edge to +Y...`** (`AlignEdgeTarget::PosY`) — clicks any linear STEP edge (or straight chord) to clock the part cleanly along `+X` or `+Y` without disturbing the Z normal.
      - **`Y-Up -> Z-Up (+90 X)`** one-click shortcut for Y-up exports.
    - **Shared Arbitrary Orientation & Placement Controls** (`orientation_panel.rs`: Axis/Angle, direct `Rx/Ry/Rz`, explicit `Move X/Y/Z`).
    - **Quick Placement Row:** **`Center XY`**, **`Drop Bottom to Z=0`**, **`Align Top to Z=0`**, and **`Reset`**.
  - Update `SetupParamsSnapshot` in `setup_inspector/mod.rs` to track `model_transform` and `stock_transform` so idle 60 FPS frames perform zero project clones while any committed edit records an atomic Undo snapshot and marks only the affected Setup + downstream carryover dependents `Dirty`.
- **Model Inspector Clarity (`crates/chip-gui/src/panels/model_inspector.rs`):**
  - Keep **Model Role & Import Units** and **Scale & Target Dimensions** (project-level `ModelEntry.transform.scale`) as the primary project-level cards.
  - Upgrade the **Quick Orientation & Placement** card in `model_inspector.rs` so its active-setup orientation controls edit the active Setup's `Setup.model_transform` directly (with an explicit info banner naming the active Setup and a 1-click **"Jump to Setup Inspector"** link), while displaying a compact read-only/resettable notice if a legacy project carries a non-zero project-level `ModelEntry.transform.{rotate_deg, translate_mm}` (with a 1-click **"Migrate Pose to Active Setup"** button so legacy projects are handled gracefully and non-destructively!).
- **Viewport Guidance HUD (`pane_behavior.rs`):**
  - Add clear plain-ASCII top-center Viewport Pick Guidance HUD banners for `PickSetupLayFlatFace` and `PickSetupAlignEdge` with `[Done]` and `[Cancel (Esc)]` controls.

### 3. Stock Orientation & Placement UI (`crates/chip-gui/src/panels/setup_inspector/stock_tab.rs`)
- Add a collapsible **`Stock Orientation & Placement`** `section_card` in `stock_tab.rs` (directly below `Stock Offsets`, collapsed by default when `setup.stock_transform.is_identity()` and auto-expanded whenever non-identity):
  - Embed the exact same shared rigid `orientation_panel.rs` controls (arbitrary Axis/Angle + `Apply`, direct `Rotate X/Y/Z`, explicit `Move X/Y/Z`, and `Reset`).
  - When `setup.stock_transform.has_xy_tilt()` is `true`, display a compact info `inline_banner` noting *"Tilted stock automatically uses volumetric Tri-Dexel simulation for accurate sloped-blank verification."*
  - Updating any stock orientation/placement control updates the 3D viewport stock wireframe/shell immediately in real time and pushes an atomic Undo snapshot on commit.

### 4. New 3-Driver BDD Scenarios (`behavior/setups/`, `chip-bdd`)
- Keep all existing `.feature` files 100% untouched (Rule 5).
- Wire all new Phase 34 driver actions across `InProcessDriver`, `CliDriver`, and `GuiDriver`:
  1. **`behavior/setups/per_setup_orientation_and_stock_placement.feature`:**
     - *Scenario 1 — Independent per-setup model orientation and placement across Op 1 and Op 2 with Tri-Dexel carryover and Undo:* Orients Op 1 and Op 2 independently using arbitrary axis/angle, direct Euler, and XYZ placement on one shared 3D model, verifies Setup 1 and Setup 2 resolve independent WCS bounds and caches without cloning CAD, simulates Op 1 -> Op 2 carryover with zero crashes/gouges, and verifies Undo restores the prior pose.
     - *Scenario 2 — Arbitrary rotated and translated stock orientation with Tri-Dexel simulation and 2D/3D toolpath clearance:* Rotates and translates box/cylindrical stock using arbitrary axis/angle + Euler + XYZ offset, verifies automatic `TriDexel` promotion on X/Y tilt, verifies Facing and 3D roughing clear the oriented blank with zero rapid crashes and zero gouges, and verifies `.chip.toml` round-trip persistence.
  2. **`behavior/setups/rotary_fixtures_and_plate_clamps.feature`** (authored in M128, gated across all 3 drivers here):
     - *Scenario 1 — Carvera Air and Makera Z1 4th-axis rotary module fixtures protect headstock, chuck, and tailstock from collisions.*
     - *Scenario 2 — SMW 20mm modular fixture plate defaults to staggered combined holes, `"makera-z1"` resolves `"Makera Z1"`, and wizard clamps sit on opposite ends.*

### 5. Spec Synchronization & Phase 34 Release Gate
- Finalize Phase 34 documentation in `specs/03-setups-wcs.md`, `specs/06-simulation.md`, `specs/08-ui-viewport.md`, `specs/09-persistence-cli.md`, and `specs/10-roadmap.md` (marking Phase 34 `M128–M131` Completed upon landing).
- Run the complete verification checklist from `AGENTS.md` §4.

---

## BDD Scenarios Planned

- `behavior/setups/per_setup_orientation_and_stock_placement.feature` (2 new scenarios, 3-driver parity: `InProcess`, `CLI`, `GUI`)
- `behavior/setups/rotary_fixtures_and_plate_clamps.feature` (2 new scenarios, 3-driver parity: `InProcess`, `CLI`, `GUI`)
- Total: **4 new Gherkin scenarios**, **0 modifications to existing `.feature` files**, **`0` Not Yet Supported** across all 3 drivers.

---

## Verification Plan

1. **GUI & Multi-Frame Layout Stability Tests (`chip-gui`):**
   - Headless `egui` multi-frame stability tests (10 consecutive frames) on Setup Inspector (`[WCS]` with `Model Orientation & Placement` expanded, `[Stock]` with `Stock Orientation & Placement` expanded, `[Fixtures]` with `RotaryModule` selected) and Model Inspector asserting `<= 1.0 px` outer rect width/height drift after layout settles.
   - Static/unit check confirming zero exotic Unicode glyphs (`☑`, `☐`, `▾`, `▸`, `↳`, `✓`) in new/modified `chip-gui` files.
   - Unit tests verifying atomic Undo/Redo for per-setup model pose edits, stock pose edits, face/edge pick alignment, and legacy pose migration.
2. **Full Phase 34 Verification Gate (`AGENTS.md` §4):**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
   - `cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings`
   - `WGPU_BACKEND=vulkan cargo test --locked --workspace`
   - `CHIP_BDD_DRIVER=in-process cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=cli cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=gui WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd`
   - `CHIP_BDD_SEEDS=5 cargo run --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported`
   - `cargo deny check` and `cargo deny --no-default-features --features chip-gui/flatpak-portal check`
