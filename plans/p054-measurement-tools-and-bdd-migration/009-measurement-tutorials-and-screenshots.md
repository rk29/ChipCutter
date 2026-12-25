[Phase 54 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p54-m9 — Illustrated Measurement Tutorials & GUI Screenshot Capture

**Wave:** 4 *(Parallel Worktree — runs concurrently with `p54-m6`, `p54-m7`, and `p54-m8` after Wave 2 GUI/CLI/MCP features land; owns `docs/tutorials/`, `docs/images/tutorials/`, `docs/index.html`, and `docs_samples_parity.rs` exclusively)*
**Branch / Worktree:** `phase-54-m9` / `../ChipCutter-wt-p54-m9`

---

## 1. Goal

Author three illustrated, end-to-end machinist tutorials (`36`–`38`, expanding the tutorial library from `36` tutorials [`00`..=`35`] to **`39` tutorials [`00`..=`38`]**) teaching real CNC workflows for every new Phase 54 measurement and inspection feature across the desktop GUI, headless CLI (`chipcutter`), and MCP tools, strictly following [`TUTORIAL_AUTHORING.md`](../../TUTORIAL_AUTHORING.md) and [`skills/chipcutter-tutorial-author/SKILL.md`](../../skills/chipcutter-tutorial-author/SKILL.md). Capture verified live GUI screenshots via headless `xvfb-run` and verify every CLI command against the live compiled binary.

---

## 2. Scope & Ownership

- **Files Owned (100% Disjoint from Wave 4 BDD Migration Worktrees `p54-m6`–`p54-m8`):**
  - `docs/tutorials/36-interactive-stock-caliper-and-sim-metrology.md` *(NEW)*:
    - Walks through reading single-setup **Removed / Remaining Volume** and quantitative metrology readouts (`RMS`, `P95`, `In-Tol %`, `Max Gouge / Excess`, `Holding Stub Volume`) in the GUI Simulation HUD and CLI `chipcutter simulate --json`.
    - Demonstrates switching viewport `Measure` mode (`M`) to `Simulated Stock` / `Both`, probing remaining stock surface height and target deviation, casting a vertical thickness/cavity ray across a T-slot undercut and holding-tab bridge, checking a tapered V-carve/ball-nose groove width section, and inspecting rotary axial U-zones—paired with reproducible `chipcutter measure --simulated-stock` and MCP `measure(source="simulated_stock")` snippets.
  - `docs/tutorials/37-toolpath-geometry-and-setup-clearance-inspection.md` *(NEW)*:
    - Walks through auditing a generated operation in the **Operation Toolpath Inspector** card (`Z` levels, stepdowns, lateral stepover & theoretical cusp, entry/retract/rapid-lift & holding-tab alignment, minimum clearances to fixtures, keep-out regions, rotary chucks, islands, and walls, plus climb-vs.-conventional share and engagement-aware corner feed slowdown) alongside `chipcutter op inspect-toolpath --json` and MCP `toolpath_inspect`.
    - Demonstrates measuring multi-part/patterned/nested sheet part-to-part gaps, stock border margins, and vise/parallels/V-block/dowel-pin seating via the **Setup Layout Clearances** card, viewport `Measure` mode snapping onto stock/fixtures/part instances, `chipcutter measure --setup-clearances --json`, and MCP `measure(mode="layout_clearances")`.
  - `docs/tutorials/38-sketch-cutter-and-cad-topology-inspection.md` *(NEW)*:
    - Walks through verifying 2D parametric sketches, DXF/SVG imports, bolt/linear hole-pattern centers, letter islands, and face-anchored 3D sketch planes in the **Sketch Dimension Inspector** (`chipcutter sketch inspect --json` / MCP `sketch_inspect`).
    - Demonstrates the Tool Library **Axial `dZ` Profile Caliper** (`chipcutter tools inspect --at-z` / MCP `tools_inspect`) to confirm exact `R(dZ)` / `Dia(dZ)` and holder collet clearance at cut depth on tapered ball-nose and V-engraving cutters.
    - Demonstrates the extracted **Entity & Surface Topology Inspector** (`chipcutter inspect --topology --json` / MCP `cad_inspect`) and expanded single-entity `Measure` modes (planar face, edge length/radius, vertex, sketch entity, mesh point, plus `Set Op Bottom Z` with Undo).
  - `docs/images/tutorials/t36-*.png`, `docs/images/tutorials/t37-*.png`, `docs/images/tutorials/t38-*.png` *(NEW)*:
    - Crisp, verified desktop screenshots captured via headless `xvfb-run` (`WAYLAND_DISPLAY= WINIT_UNIX_BACKEND=x11 WGPU_BACKEND=vulkan timeout --foreground -k 5 120s xvfb-run -a ... </dev/null`) showing the real Phase 54 Measurement Card / Stock Caliper overlay, Operation Toolpath Inspector card, Setup Layout Clearances card, Sketch Dimension Inspector, Tool Library axial `dZ` caliper, and Entity & Topology Inspector.
  - `docs/tutorials/README.md` & `docs/index.html`:
    - Index Tutorials `36`, `37`, and `38` cleanly in the tutorial table of contents and update the website tutorial count (`36` -> `39`).
  - `crates/chip-gui/tests/docs_samples_parity.rs`:
    - Update `EXPECTED_TUTORIAL_COUNT` from `36` to `39` (`00..=38`) and verify all tutorial image references, starter-asset links, and CLI snippet parity pass.

- **Disjointness Guarantee:** Zero edits to `crates/chip-bdd/`, `behavior/`, or any product library crate (`chip-project`, `chip-cam`, `chip-sim`, `chip-cli`, `chip-mcp`, or `chip-gui/src/`).
- **New Dependencies:** None (`0` new external crates).

---

## 3. Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-gui --test docs_samples_parity -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo fmt --all -- --check
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-gui --test docs_samples_parity -- -D warnings
```
