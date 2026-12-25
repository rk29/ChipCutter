[Phase 54 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p54-m2 — Desktop GUI Measurement Tools, HUD Parity, & Entity Inspector Extraction

**Wave:** 2 *(Parallel with `p54-m3` and `p54-m4` in a disjoint worktree owning `crates/chip-gui/` ONLY)*
**Branch / Worktree:** `phase-54-m2` / `../ChipCutter-wt-p54-m2`

---

## 1. Goal

Surface all Part-A readout parity improvements and all **6 new user-facing measurement tools (B1–B6)** across `crates/chip-gui/` backed exclusively by `tab.doc_session.query(ProjectQuery::..., &ctx)` and `ProjectCommand::SetOperationBottomHeightWcs`—closing every desktop inspection parity gap, retiring `measure_controller.rs`'s `legacy_doc_and_history_mut()` call (`106` -> `105`), forwarding active simulation results cleanly across the embedded GUI MCP bridge, and keeping every `.rs` file strictly `<= 2,500` LOC.

---

## 2. Scope & Ownership (`crates/chip-gui/` ONLY)

- **Mandatory Structural Extractions & LOC Guardrails:**
  - Extract the B-Rep/Mesh Entity Inspector out of `crates/chip-gui/src/app/pane_behavior.rs` (`2,066` LOC) into a dedicated `crates/chip-gui/src/panels/entity_inspector.rs` *(NEW)* before adding Tool B6 surface topology readouts (outward normals, surface kind/area, inner hole loops, periodic boundary closure, topology expansion preview).
  - **NEVER append** to `crates/chip-gui/src/panels/setup_inspector/tests.rs` (`2,498` LOC) or `crates/chip-gui/src/panels/operation_inspector/tests.rs` (`2,206` LOC); place all new headless GUI tests in sibling `setup_inspector/clearances_tests.rs` and `operation_inspector/toolpath_inspector_tests.rs`.
  - Place the Simulated Stock Caliper floating viewport overlay card in sibling `crates/chip-gui/src/viewport/stock_caliper_overlay.rs` rather than growing `viewport/overlays.rs` (`1,511` LOC).

- **Part A — Desktop Readout Parity:**
  - **Single-Setup Simulation Volumes (`panels/simulation/ui.rs`):** Display `Initial`, `Removed`, and `Remaining Volume (mm³)` in the single-setup Simulation Timeline HUD (matching Multi-Setup Summary, CLI, and MCP) queried via `ProjectQuery::QuerySimulationMetrics`.
  - **Setup Inspector Resolved Summary Card (`panels/setup_inspector/resolved_summary_card.rs`, *NEW*):** Render a unified read-only card via `ProjectQuery::InspectSetup` showing resolved WCS origin/axes, Stock AABB/OBB/cylinder dimensions, Model AABB in WCS, Clearance/Retract heights, Rotary envelope (`R_stock`/`R_clear`/`U`/`chuck_u`), and Probed Pin Datum XY offsets.
  - **Diagnostics Panel Toolpath Summary (`panels/diagnostics.rs`):** Extend per-operation Diagnostics rows with move-type counts, cutting/rapid distances, min/max feedrates, rapid-lift counts, and XYZ bounds via `ProjectQuery::InspectToolpathSummary`.

- **Part B — All 6 User-Facing Measurement Tools in `chip-gui`:**
  - **Tool B1 — Interactive Simulated Stock Caliper (`app/viewport_controller/measure_controller.rs`, `viewport/stock_caliper_overlay.rs`, `viewport/gizmos/measure_reach.rs`):**
    - Add a `CAD` / `Simulated Stock` / `Both` source toggle in Viewport `Measure` mode when simulation results exist for the active setup.
    - Clicking/hovering simulated stock invokes `ProjectQuery::ProbeSimulatedStock` (`Point`, two-point `Ray`, one-click `VerifyTabs`, `GrooveSection`, and `RotaryUZones`), displaying live spans, cavity height, cut depth, target deviation, tab bridge thickness, groove widths, and rotary stub radii on the floating caliper card with a 3D leader/span gizmo.
  - **Tool B2 — Operation Toolpath Inspector Card (`panels/operation_inspector/toolpath_inspector_card.rs`, *NEW*, mounted in `operation_inspector/mod.rs`):**
    - Displays `ProjectQuery::InspectToolpath` readouts: spatial/rotary envelope, boundary containment margin, distinct cutting Z-levels & stepdowns, lateral stepover & cusp, entry/linking/retract/tab-ramp alignment, minimum clearances (fixtures, keep-outs, chuck, islands, walls, neck), climb share `%`, and corner-slowdown feed modulation.
  - **Tool B3 — Setup Layout Clearances Card (`panels/setup_inspector/clearances_card.rs`, *NEW*, mounted in `setup_inspector/mod.rs` + `Measure` mode stock/fixture/instance snapping):**
    - Displays `ProjectQuery::MeasureSetupClearances`: part-to-part / pattern / nesting gap matrix, sheet border margins, vise jaw engagement, parallels channel width, V-block seating, clamp span, 1-2-3 block spacing, flip-jig dowel symmetry & clearance, and multi-body poses.
  - **Tool B4 — Sketch Dimension & Topology Inspector (`panels/sketch_inspector/dimension_inspector_card.rs`, *NEW*, mounted in `sketch_inspector/mod.rs`):**
    - Displays `ProjectQuery::InspectSketch` per-entity dimensions, bolt/linear pattern hole centers, typography mode/cap-height/mirror status, closed regions & preserved inner islands, open-chain/healed state, face-anchored 3D WCS plane, and Measure-mode inter-entity distances.
  - **Tool B5 — Tool Library Axial `dZ` Profile Caliper (`panels/tool_library/mod.rs` & `geometry_editor.rs`):**
    - Adds an interactive axial `dZ` crosshair slider/input on the 2D cutter schematic plus derived-dimensions & holder-step card backed by `ProjectQuery::InspectToolProfile`, reporting live `R(dZ)`, `Dia(dZ)`, and `ProfileZone`.
  - **Tool B6 — Extracted Entity & Surface Topology Inspector (`panels/entity_inspector.rs`, *NEW*):**
    - Queries `ProjectQuery::InspectCadModel { include_topology: true, .. }` and `ProjectQuery::MeasureCad` to surface per-face surface kind, area, outward normal check, inner hole loops, periodic boundary closure, and topology expansion preview.

- **Command Encapsulation Tightening & Headless/Bridge Plumbing:**
  - `crates/chip-gui/src/app/viewport_controller/measure_controller.rs:282`: Replace `tab.legacy_doc_and_history_mut()` in `Set Op Bottom Z` with `tab.doc_session.execute(ProjectCommand::SetOperationBottomHeightWcs { setup_idx, op_idx, z_wcs })`, giving atomic Undo/Redo + Rest Machining invalidation and tightening `chip-gui`'s `legacy_doc_and_history_mut` count from `106` to `105`.
  - `crates/chip-gui/src/app/mcp_bridge/{dispatch.rs,jobs.rs}`: Forward active tab `sim_results` (`active_result`) and cached `toolpath_cache` into the embedded `McpSessionExecutor` so live desktop MCP clients can query post-simulation stock calipers and toolpath inspections identically to standalone MCP.
  - `crates/chip-gui/src/app/headless_api/`: Expose read-only headless observation accessors (reading directly from rendered UI panel/card state—zero direct document mutation!) so the GUI BDD driver in Wave 3 verifies rendered desktop widgets cleanly.

- **Headless GUI Unit Tests (`clearances_tests.rs`, `toolpath_inspector_tests.rs`, `entity_inspector.rs`):**
  - Verify rendered frame stability (`<= 1.0 px`), accurate readout text for all 6 tools and Part-A HUD cards, `Set Op Bottom Z` Undo round-trip, and error banner rendering on negative query errors.

- **New Dependencies:** None (`0` new external crates).

---

## 3. Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache WGPU_BACKEND=vulkan cargo test --locked -p chip-gui --lib -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-gui --all-targets -- -D warnings
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-project --test command_encapsulation_guard
wc -l crates/chip-gui/src/app/pane_behavior.rs crates/chip-gui/src/panels/entity_inspector.rs crates/chip-gui/src/panels/setup_inspector/tests.rs crates/chip-gui/src/viewport/overlays.rs
```
