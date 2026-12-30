[Phase 63 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Milestone p63-m3 — Tier 2 Reachable `>= 80%` Branch Coverage Crates

**Wave:** 3 *(Sequential milestone — runs after `p63-m2` lands on `main`)*
**Branch / Worktree:** `phase-63-m3` / `../ChipCutter-wt-p63-m3`

---

## 1. Bottom Line & Goal

Add `~72–98` rule-compliant scenarios and `Scenario Outline:` rows across `chip-mesh-io`, `chip-sim`, `chip-gcode`, and `chip-stock` to lift all remaining structurally reachable crates over **`80.0%` LLVM branch coverage**: **`chip-mesh-io >= 80.0%` B** (`~85–88%`), **`chip-sim >= 80.0%` B** (`~83–86%`), **`chip-gcode >= 80.0%` B** (`~80–84%`), and **`chip-stock ~78–80%` B** (stretch **`>= 80.0%` B**), with zero edits to pre-existing `.feature` files and zero simulation-preference bypasses.

---

## 2. Scope & Deliverables

### 2.1 `chip-mesh-io` — Codec Syntax Variants & Archive Safety (`10–14` scenarios/rows)
- **Target:** `73.02% -> >= 80.0%` branches (`~85–88%` B, `+35–45` B) and `~90%` lines.
- **New `.feature` file:** `behavior/cad/mesh_codec_syntax_and_safety.feature`
  - **OBJ positive syntax & single-fault errors:**
    - Valid OBJ files with inline `#` comments, UTF-8 BOM, named `o` objects, and unit header annotations import with expected triangle/body counts and dimensions.
    - Single-fault `Scenario Outline:` rejecting invalid UTF-8, non-integer face index, zero face index, and face-less OBJ files with distinct format error diagnostics.
  - **ASCII STL positive syntax & fault:**
    - Valid ASCII STL files with UTF-8 BOM, unnamed `solid` block, and quad-facet triangulation import cleanly.
    - Single-fault rejection of non-UTF-8 ASCII STL input.
  - **3MF positive syntax & archive-safety faults:**
    - Valid 3MF archives with custom `_rels` relationship targets, XML comments, single-quoted attributes, and XML-namespaced tags import with intact geometry.
    - Single-fault `Scenario Outline:` rejecting zip-bomb compression ratio/size violation, DAG component triangle-count cap overflow, unsafe archive entry path traversal, and broken object reference IDs.
  - *(Malformed/hostile mesh files are written on disk strictly inside `Given` steps under the controlled-fixture exception in [`behavior/RULES.md`](../../behavior/RULES.md).)*

### 2.2 `chip-sim` — Multi-Part Gouge Attribution, Timeline Playback, Finish Shapes, & Holding Tabs (`16–22` scenarios)
- **Target:** `73.34% -> >= 80.0%` branches (`~83–86%` B, `+70–95` B) and `~90%` lines.
- **New `.feature` files (`2` focused files in `behavior/simulation/`):**
  1. `behavior/simulation/multipart_gouge_and_tab_verification.feature` (`8–10` scenarios):
     - Multi-part and nested-plate simulation gouge attribution naming the exact gouged part body (`SimDiagnostic.part_name`), plus 4th-axis rotary gouge attribution at a non-zero `A` index angle.
     - Polar rotary centerline-void advisory diagnostic when cutting near the rotary centerline.
     - Rapid-motion and shank-envelope fixture collision diagnostics verifying distinct issue categories against workholding fixtures.
     - Two-sided stock carryover feeding into a 2.5D Heightmap downstream setup.
     - Severed holding-tab failure detection (tab cut through completely) versus intact shared-bridge holding-tab verification between adjacent nested parts.
  2. `behavior/simulation/timeline_playback_and_finish_cutters.feature` (`8–12` scenarios):
     - Timeline scrubbing directly into `M6` tool-change lift/lower intervals and `G4` dwell intervals, asserting exact active tool/motion state at the scrubbed position.
     - Single-step forward, single-step backward, jump-to-next-operation, and checkpoint-restore playback transitions (each as a focused single-action scenario with prior playback state established in `Given`).
     - Simulation cancellation reporting clean cancelled state without corrupting prior setup state.
     - `FinishEstimateHeatmap` surface-finish verification across `tapered-ball`, `bull-nose`, `lollipop`, and `chamfer` cutter shapes via a `Scenario Outline:`.

### 2.3 `chip-gcode` — Extended Dialects, Canned Cycles, Lexer Faults, & Headers (`22–30` scenarios/rows)
- **Target:** `64.88% -> >= 80.0%` branches (`~80–84%` B, `+125–160` B) and `~88%` lines.
- **New `.feature` file:** `behavior/simulation/gcode_extended_dialects_and_diagnostics.feature`
  - **Arcs (`Scenario Outline:` + positive scenario):**
    - Multi-turn helical `P`-word arcs execute cleanly with expected helical motion count and Z travel.
    - Single-fault arc error and warning outline: conflicting `R` + `I`/`J`, zero arc radius, start/end radius mismatch, huge-`R` GRBL numerical risk warning, and implicit 360° full-circle diagnostic.
  - **Canned cycles (`Scenario Outline:` + positive scenarios):**
    - `L0` modal cycle preload (no plunge on initial positioning line), `G91` incremental `L3` repeat hole pattern, and `G82` spot-drill dwell cycle.
    - Single-fault canned cycle error outline (missing required `R`/`Z` planes, invalid `Q` peck depth, invalid `P` dwell, missing `L` count constraints).
  - **Lexer & program structure (`Scenario Outline:` + positive scenario):**
    - Valid program with `%` tape delimiters, nested parenthesized comments, and `O`-word program headers parses cleanly.
    - Single-fault lexer/parser diagnostic outline: unsupported macro expressions, unbalanced brackets, unsupported subroutine calls, and malformed numeric tokens.
  - **Standalone backplot headers & modal codes:**
    - Standalone `T<n> Spec:` tool header parsing, Fusion 360 `STOCK/BLOCK` and `TAPER=` header parsing, and `B`/`C`-axis rotary header parsing.
    - Modal G/M code coverage (`G4` dwell, `G53` machine coordinates, `G30` secondary home, `G55`–`G59.3` work offsets, `M4` CCW spindle, `M7`/`M8`/`M9` coolant states, and single-fault `G93` inverse-time feedrate errors).

### 2.4 `chip-stock` — Oriented Stocks, Oblique 3+1, Caliper Matrix, GPU BVH/LRU, & Tri-Dexel Rotary (`24–32` scenarios)
- **Target:** `71.66% -> ~78–80%` branches (stretch **`>= 80.0%` B**, `+180–255` B) and `~86%` lines.
- **New `.feature` files (`2` focused files in `behavior/simulation/`):**
  1. `behavior/simulation/oriented_stock_and_caliper_matrix.feature` (`12–16` scenarios/rows):
     - `OrientedBox`, `OrientedCylinder`, and `X`-/`Y`-/`Z`-axis cylindrical stock simulations across applicable stock engines (configured strictly through real user simulation preferences — zero hidden `StockSimMode` overrides).
     - Non-cardinal `45°` oblique indexed `3+1` multi-setup volumetric stock carryover verifying accurate material removal on the angled face.
     - Full-matrix `StockCaliper` probes (`Point`, `Ray`, `GrooveSection`, `RotaryUZones`) covering verified hits, clean misses outside stock, and engine-unsupported rejections via compact `Scenario Outline:` matrices.
  2. `behavior/simulation/rotary_tridexel_and_preview_modes.feature` (`12–16` scenarios/rows):
     - Pure-STL GPU BVH rasterization and GPU LRU checkpoint restore under Vulkan compute backend (`WGPU_BACKEND=vulkan`).
     - `B`-axis rotary and `45°` oriented Tri-Dexel rotary simulation across both CPU and GPU backends.
     - Stacked double-T-slot dexel multi-span handling (exercising dexel span overflow cleanly on stacked undercuts).
     - Stock preview shading modes (`Metallic`, `ErrorHeatmap`, and smooth preview) across Heightmap, Cylindrical, and Tri-Dexel engines.

---

## 3. Clean Harness & Guard Discipline

- **User-configured simulation honesty:** Never reintroduce `StockSimMode` overrides, `simulate_setup_with_options_headless`, or hidden dual CPU+GPU `When` passes; configure simulation engine, backend, and resolution exclusively through user-facing GUI Settings, CLI flags, and MCP `simulate` parameters.
- **Phase 62 macros & guards:** Reuse `define_step_param!`, `ensure_step!`, `ensure_approx_eq!`, `require_state!`, `define_capture_verifiers!`, `define_multi_verifiers!`, and `assert_rejects_mutations!` in domain-named `crates/chip-bdd/src/negative_tests/` files (e.g., `mesh_codec_and_gcode.rs`, `sim_timeline_and_stock.rs`).
- **Keep `0` `.rs` files `> 2,500` LOC**, `driver_call_fanout_ceiling <= 5`, `19/19` `honesty_guards` at `0` allowlists, and `7/7` `command_encapsulation_guard` at `0 / 0 / 0 / 0` direct sites.

---

## 4. Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-bdd --lib --test honesty_guards --test behavior_scenarios -- \
  all_discovered_feature_steps_are_bound all_feature_personas_are_defined no_runner_mechanic_tags_in_feature_files no_ambiguous_adjacent_contextual_ops
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-project --test command_encapsulation_guard
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo run --release --locked -p chip-bdd --bin bdd-report -- --step-stats
python3 scripts/update_progression.py --check-step-stats-parity
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-bdd --all-targets -- -D warnings
WGPU_BACKEND=vulkan CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported --fail-on-ignored
# Intermediate Tier 2 branch checkpoint (verify chip-fixtures, chip-mesh-io, chip-sim, chip-gcode >= 80.0% B):
WGPU_BACKEND=vulkan CARGO_TARGET_DIR=/workspace/cargo-target-cache python3 scripts/bdd_coverage.py --cov-jobs 1
find crates -name '*.rs' -exec wc -l {} + | awk '$1 > 2500 && $2 != "total"'
```
