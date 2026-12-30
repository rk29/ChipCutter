[Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Phase 63 — 20/20 Crate Line Coverage, Reachable Branch Coverage, & High-ROI Behavioral Completeness (Planned — p63-m1–p63-m5)

**Bottom Line:** Phase 63 lifts live 4-backend behavior-test-only LLVM coverage to **`20 / 20` workspace crates `>= 80.0%` line coverage** (`All 20 >= 83.5%` lines), drives all four cleanly reachable crates (`chip-fixtures`, `chip-mesh-io`, `chip-sim`, `chip-gcode`; plus `chip-stock` stretch) to **`>= 80.0%` branch coverage**, and raises overall workspace branch coverage from `60.52%` to **`>= 68.0%`** (`Core 18 >= 68.0%`, `All 20 >= 68.0%`) by adding `~180–230` strictly rule-compliant, user-facing BDD scenarios and outline rows across `5` sequential milestones (`p63-m1`–`p63-m5`).

All new scenarios live in dedicated domain `.feature` files with **zero edits to the `166` pre-existing `.feature` files**, **zero new external Rust crates**, **zero breaking `.chip.toml` project-file schema changes**, and **zero coverage-padding sweeps**. Every milestone reuses the compact BDD harness patterns introduced in Phase 62 (`define_step_param!`, `ensure_step!`, `ensure_approx_eq!`, `require_state!`, `define_capture_verifiers!`, `define_multi_verifiers!`, `assert_rejects_mutations!`, `cli_args!`, `UiDriver`, and `Scenario Outline:` matrices) to keep `chip-bdd` lean and every `.rs` source file strictly below `2,500` LOC.

---

## Why `80%` Per-Crate Branch Coverage Is Structurally Unreachable in Pure User-Facing BDD

Direct inspection of all **`48,928` deduplicated LLVM 23.1.8 branch arms** (`24,464` branch sites) on the `v0.62.0` (`382f4cf6`) `bdd-report` binary establishes why `20 / 20` crates can reach `>= 80.0%` line coverage via honest user-facing BDD while only `4` crates (`chip-fixtures`, `chip-mesh-io`, `chip-sim`, `chip-gcode` — plus `chip-stock` on the `~78–80%` boundary) can reach `>= 80.0%` branch coverage without violating [`behavior/RULES.md`](../../behavior/RULES.md):

1. **Short-circuit `&&` / `||` operand inflation (`15,014` arms = `30.7%` of all workspace branches):** Every sub-predicate emits two directed branch arms (for example, `chip-machines` has `95.85%` line coverage yet `53.50%` branch coverage because half its crate branches live in compound `&&` validation predicates inside `MachineDefinition::validate()`).
2. **Physically unreachable `.is_finite()` / `.is_nan()` float guards (`2,404` arms = `4.9%` workspace-wide; `23.1%` of `chip-tools`):** Finite JSON, TOML, CLI, and GUI inputs cannot construct `NaN` or `Inf`, leaving `~1,202` branch arms outside user-facing surfaces.
3. **Optional JSON / CLI patch-key `if let Some(...)` chains:** Account for `48.7%` of all `chip-mcp` branches (`1,286 / 2,638`) and `34.3%` of all `chip-cli` branches (`1,046 / 3,050`).
4. **Immediate-mode `egui` UI micro-guards and OS dialogs (`chip-gui`):** `~867` widget interaction guards (`~1,734+` arms), `1,275` defensive `if let Some(...)` checks, native OS file dialogs, mutually exclusive GPU-present vs. GPU-unavailable paths, and the non-user-facing `--self-test` screenshot harness (`app/self_test.rs`) place `~3,120–4,090` uncovered branches outside user-facing desktop workflows.
5. **Static compiled-in fixtures and defensive kernel guards:** `chip-demos` runs `if let Some(...)` and compound predicates over fixed bundled STEP/STL assets whose failure arms cannot fire (`~400+` impossible arms), while `chip-cam`, `chip-cad`, `chip-stock`, `chip-geom2d`, `chip-bvh`, and `chip-math` contain `22%–32%` defensive geometric epsilon, zero-length, collinear-normal, Earcut self-intersection, Gauss-Newton divergence, 64-deep BVH stack, and `catch_unwind` guards owned by crate-level `#[cfg(test)]` unit tests.
6. **Non-runtime code currently compiled into library coverage:**
   - `crates/chip-cli/src/docgen/{mod,render_html,render_md}.rs` (`1,447` lines / `168` branches = `8.78%` of `chip-cli`) is not wired into any `chipcutter` CLI subcommand and is invoked solely by `examples/generate_cli_docs.rs` and `tests/cli_docs_parity.rs`.
   - `crates/chip-gui/src/app/self_test.rs` (`594` lines / `~148` branches) is the `--self-test` tutorial and gallery screenshot capture harness (`0%` exercised by BDD).
   - Both non-runtime targets are excluded transparently in `scripts/bdd_coverage.py` alongside `crates/chip-cli/src/main.rs`, `crates/chip-gui/src/main.rs`, and `crates/chip-gui/src/linux_gsettings.rs`, reported explicitly in `docs/bdd-coverage.json`.

---

## Empirical 20-Crate Baseline (`v0.62.0`) vs. Phase 63 Target Matrix

| Crate | `v0.62.0` Lines | `v0.62.0` Branches | Phase 63 Milestone | Target Lines | Target Branches | Phase 63 Focus |
| :--- | ---: | ---: | :---: | :---: | :---: | :--- |
| **`chip-fixtures`** | `76.61%` (`2,473/3,228`) | `68.33%` (`82/120`) | `p63-m1` | **`>= 80.0%`** (`~95%`) | **`>= 80.0%`** (`~85%`) | `7` untested Welcome Gallery samples, `--empty` starter mode, aliases, `builtin://` URI security |
| **`chip-demos`** | `83.42%` (`6,920/8,295`) | `54.37%` (`635/1,168`) | `p63-m1` | `>= 80.0%` (`~96%`) | `~60–62%` | `7` untested built-in samples + `--empty` / alias / invalid slug handling |
| **`chip-post`** | `77.77%` (`1,998/2,569`) | `61.78%` (`388/628`) | `p63-m1` | **`>= 80.0%`** (`~89%`) | `~73–76%` | Fixture datum/probe headers, `G90.1`/`R`-arc/chord & helix linearization, `M0`/line-wrap, rotary unwind & `ReplaceX` |
| **`chip-mcp`** | `77.13%` (`11,296/14,646`) | `55.69%` (`1,469/2,638`) | `p63-m2` | **`>= 80.0%`** (`~82–84%`) | `~64–66%` | Face-anchored sketches, CAD/toolpath inspection, `tools_calc`/presets/resources, op boundaries & setup modes |
| **`chip-cli`** | `68.08%` (`11,225/16,487`) | `52.49%` (`1,601/3,050`) | `p63-m1`, `p63-m2` | **`>= 80.0%`** (`~88–91%` ex-`docgen`) | `~68–70%` | Exclude non-runtime `docgen/`; human terminal reports, `preset-add`/`delete`, `op set-suppressed`, profile/workholding flags |
| **`chip-mesh-io`** | `84.64%` (`777/918`) | `73.02%` (`184/252`) | `p63-m3` | `>= 80.0%` (`~90%`) | **`>= 80.0%`** (`~85–88%`) | OBJ/ASCII STL/3MF syntax variants and archive/zip-bomb/path/object-ref safety |
| **`chip-sim`** | `85.91%` (`2,932/3,413`) | `73.34%` (`487/664`) | `p63-m3` | `>= 80.0%` (`~90%`) | **`>= 80.0%`** (`~83–86%`) | Multi-part gouge attribution, `M6`/`G4` timeline scrub, polar void/fixture collisions, 2-sided Heightmap, finish shapes, severed tabs |
| **`chip-gcode`** | `80.67%` (`2,057/2,550`) | `64.88%` (`532/820`) | `p63-m3` | `>= 80.0%` (`~88%`) | **`>= 80.0%`** (`~80–84%`) | Multi-turn `P` arcs & faults, `L0`/`G91 L3`/`G82` cycles, lexer/macros, `T<n> Spec:`/`STOCK/BLOCK`/`B`-`C` headers, modals |
| **`chip-stock`** | `81.32%` (`12,376/15,218`) | `71.66%` (`2,276/3,176`) | `p63-m3` | `>= 80.0%` (`~86%`) | `~78–80%` *(stretch `>= 80.0%`)* | Oriented/cylindrical stocks, `45°` oblique 3+1 carryover, full `StockCaliper` matrix, GPU BVH/LRU, `B`/`45°` Tri-Dexel rotary, preview modes |
| **`chip-cam`** | `81.34%` (`33,794/41,549`) | `62.18%` (`7,009/11,272`) | `p63-m4` | `>= 80.0%` (`~83%`) | `~66–68%` | `6` missing Machinability Advisor auto-fixes + undercut/strategy validation fault matrix |
| **`chip-project`** | `82.57%` (`19,251/23,315`) | `62.95%` (`2,966/4,712`) | `p63-m4` | `>= 80.0%` (`~86%`) | `~69–72%` | Backplot header inference (`10` cutters, `5` WCS, `B`/`C` rotary), single-fault validation diagnostics, tool/4th-axis machine drift |
| **`chip-tools`** | `83.17%` (`5,184/6,233`) | `57.96%` (`772/1,332`) | `p63-m4` | `>= 80.0%` (`~87%`) | `~67–70%` | Specialty cutter `Tool::validate()` faults, material presets + `UNC`/`UNF`/Metric Fine threads, bare-JSON & tapered-mill Fusion imports |
| **`chip-sketch`** | `80.07%` (`3,174/3,964`) | `54.57%` (`418/766`) | `p63-m4` | `>= 80.0%` (`~85%`) | `~66–70%` | Non-uniform XY scaling & transform faults, DXF `INSERT` blocks/layers/healing diagnostics |
| **`chip-cad`** | `80.22%` (`9,286/11,576`) | `57.92%` (`1,820/3,142`) | `p63-m4` | `>= 80.0%` (`~83%`) | `~64–67%` | STEP `cm`/`m` units, horizontal-bore STL extraction, extended CAD measurement & error outline |
| **`chip-gui`** | `80.44%` (`57,199/71,105`) | `57.99%` (`7,297/12,584`) | `p63-m1`, `p63-m4` | `>= 80.0%` (`~82–83%` ex-`self_test`) | `~62–65%` | Exclude non-runtime `self_test.rs`; interactive viewport picking modes, keyboard shortcuts/`Escape` cascade, sim transport & display toggles |
| **`chip-bvh`** | `83.54%` (`1,330/1,592`) | `64.90%` (`379/584`) | *(indirect)* | `>= 80.0%` | `>= 65%` | Exercised via CAD/stock/GUI picking scenarios |
| **`chip-cl`** | `84.42%` (`1,111/1,316`) | `61.14%` (`247/404`) | *(indirect)* | `>= 80.0%` | `>= 63%` | Exercised via `chip-post` & `chip-project` backplot header scenarios |
| **`chip-geom2d`** | `86.22%` (`2,078/2,410`) | `64.87%` (`615/948`) | *(indirect)* | `>= 80.0%` | `>= 65%` | Exercised via sketch/CAM scenarios |
| **`chip-machines`** | `95.85%` (`4,411/4,602`) | `53.50%` (`107/200`) | *(indirect)* | `>= 95.0%` | `>= 56%` | Exercised via CLI `machines edit`, post headers, and drift scenarios |
| **`chip-math`** | `88.75%` (`1,380/1,555`) | `70.30%` (`329/468`) | *(indirect)* | `>= 88.0%` | `>= 71%` | Exercised via transforms, oblique 3+1, and measurement scenarios |
| **`Core 18`** | **`80.38%`** (`180,859/225,018`) | **`60.65%`** (`28,896/47,640`) | `p63-m1`–`p63-m5` | **`>= 83.5%`** | **`>= 68.0%`** | `18 / 18` core crates `>= 80.0%` lines |
| **`All 20`** | **`80.43%`** (`190,252/236,541`) | **`60.52%`** (`29,613/48,928`) | `p63-m1`–`p63-m5` | **`>= 83.5%`** | **`>= 68.0%`** | **`20 / 20` crates `>= 80.0%` lines; `4–5` crates `>= 80.0%` branches** |

---

## Execution DAG & Sequential Milestone Plan

```text
main (v0.62.0 / 382f4cf6 baseline)
 │
 ├── Wave 1 (p63-m1 — Coverage Exclusions + Tier 1 Fixtures/Demos/Post):
 │    scripts/{bdd_coverage.py, tests/test_bdd_coverage.py},
 │    behavior/{project, post}/ (new .feature files only),
 │    crates/chip-bdd/src/{steps, driver, negative_tests}/
 │
 ├── Wave 2 (p63-m2 — Tier 1 MCP & CLI -> 20/20 Crates >= 80% Lines Checkpoint):
 │    behavior/automation/ (new .feature files only),
 │    crates/chip-bdd/src/{steps, driver/{cli, mcp}, negative_tests}/
 │
 ├── Wave 3 (p63-m3 — Tier 2 Reachable 80%-Branch Crates):
 │    behavior/{cad, simulation}/ (new .feature files only),
 │    crates/chip-bdd/src/{steps, driver, negative_tests}/
 │
 ├── Wave 4 (p63-m4 — Tier 3 Top-ROI Core & GUI Gaps):
 │    behavior/{cam, project, sketches, cad, gui}/ (new .feature files only),
 │    crates/chip-bdd/src/{steps, driver, negative_tests}/
 │
 └── Wave 5 (p63-m5 — Convergence Gate, 3-Seed + Live LLVM Coverage, & Dashboards):
      docs/{bdd-coverage.json, progression.html, progression-analysis.md, bdd-step-graph.html},
      specs/{10-roadmap.md, 12-behavior-testing.md},
      plans/p063-behavior-coverage-20-of-20/000-overview.md
```

| Milestone | Wave | Branch / Worktree | New Scenarios / Rows | Primary Coverage Targets |
| :--- | :---: | :--- | :---: | :--- |
| `p63-m1` | 1 | `phase-63-m1` / `../ChipCutter-wt-p63-m1` | `~20–24` | Exclude non-runtime `docgen/` & `self_test.rs`; `chip-fixtures >= 80%` L & **`>= 80%` B**; `chip-demos ~96%` L; `chip-post >= 80%` L (`~89%` L / `~73–76%` B) |
| `p63-m2` | 2 | `phase-63-m2` / `../ChipCutter-wt-p63-m2` | `~54–68` | `chip-mcp >= 80%` L (`~82–84%` L); `chip-cli >= 80%` L (`~88–91%` L ex-`docgen`); **`20 / 20` crates `>= 80.0%` L checkpoint** |
| `p63-m3` | 3 | `phase-63-m3` / `../ChipCutter-wt-p63-m3` | `~72–98` | **`chip-mesh-io >= 80%` B**, **`chip-sim >= 80%` B**, **`chip-gcode >= 80%` B**, `chip-stock ~78–80%` B (stretch `>= 80%` B) |
| `p63-m4` | 4 | `phase-63-m4` / `../ChipCutter-wt-p63-m4` | `~55–75` | Top-ROI user gaps across `chip-cam`, `chip-project`, `chip-tools`, `chip-sketch`, `chip-cad`, `chip-gui` (lifting `All 20` & `Core 18` to `>= 68.0%` B) |
| `p63-m5` | 5 | `phase-63-m5` / `../ChipCutter-wt-p63-m5` | `0` | Single-pass 4-driver × 3-seed + live LLVM coverage gate, `5/5` proofs, guards, dashboards, & specs |

*(Total new scenarios and `Scenario Outline:` rows across `p63-m1`–`p63-m4` are budgeted at `~180–230` net scenarios/rows by consolidating symmetric matrices into compact `Scenario Outline:` tables rather than duplicating standalone scenarios.)*

---

## Mandatory Harness & Behavioral-Testing Discipline Across Every Milestone

Every milestone in Phase 63 must obey these invariants without exception:

1. **Behavior testing rules (`behavior/RULES.md`):**
   - **Zero edits to the `166` pre-existing `.feature` files** (per the contract-stability rule). All Phase 63 scenarios live in new domain-named `.feature` files (never `p63_*` filenames).
   - **One cohesive behavior per scenario** with monotonic `Given* -> When+ -> Then+` ordering, a single primary `When` target, separated positive and single-fault negative scenarios, standalone Undo/Redo scenarios where applicable, and concrete, atomic, current-state `Then` assertions.
   - **Behaviorally significant or randomized values:** Hardcode literals only when they define a behavioral regime; use randomized `$var` scenario variables (`Given a variable "<name>" with an arbitrary value|integer between <low> and <high>`) or `GenCtx` procedural geometry for arbitrary dimensions, and `Scenario Outline:` only for finite closed-set behavioral or fault matrices.
   - **Honest surface applicability:** Surface-specific scenarios (CLI terminal output, MCP tool/resource protocols, GUI widget picking/shortcuts) return `NotApplicableToDriver` on non-applicable drivers with zero fake parity.
   - **Zero GUI `When`-action `ProjectCommand` shortcuts:** Every GUI `When` interaction drives real `egui` widgets and input events via `UiDriver` (`crates/chip-bdd/src/driver/gui/inspector_coverage/ui_helpers.rs`) and `crates/chip-bdd/src/driver/gui/ui_driver.rs`, keeping `zero_gui_driver_when_project_command_shortcuts` at `0` violations.
2. **Lean `chip-bdd` macros and shared harness reuse (introduced in Phase 62):**
   - Register all new closed-set lowercase ASCII `kebab-case` `StepParam` enums via `define_step_param!` (`crates/chip-bdd/src/steps/params/mod.rs`), keeping `<= 8` variants per cohesive enum (or `<= 50%` single-use above `8`) with `0` unused bindings and `0` unused variants.
   - Use `ensure_step!`, `ensure_approx_eq!`, `require_state!`, `define_capture_verifiers!`, and `define_multi_verifiers!` (`crates/chip-bdd/src/steps/common.rs`) instead of multi-line assertion/guard boilerplate.
   - Back every new `Then` verifier with deterministic negative unit tests using `assert_rejects_mutations!` and shared builders in `crates/chip-bdd/src/negative_tests/` (domain-named files, zero `pNN` filenames).
   - Use `cli_args!` and `CliDriver::with_project_workspace` (`crates/chip-bdd/src/driver/cli/mod.rs`) and `McpDriver::{open_surface_session, open_edge_session, call_mcp_project_mutation, call_mcp_project_fault_probe, read_resource_text, read_resource_json}` (`crates/chip-bdd/src/driver/mcp/mod.rs`) while keeping `driver_call_fanout_ceiling <= 5` in every function body.
   - Keep `0` `.rs` files `> 2,500` LOC across the entire workspace.
3. **Zero product-crate hacks:** Product-crate edits are permitted **only** if a genuine user-facing bug is uncovered by a new honest scenario (documented and unit-tested cleanly); never modify product code solely to inflate coverage.

---

## Milestones

### Milestone p63-m1 — Non-Runtime Coverage Exclusions & Tier 1 Fixtures, Demos, & Post Coverage ([`001-instrumentation-and-tier1-core.md`](001-instrumentation-and-tier1-core.md))
- Exclude non-runtime `crates/chip-cli/src/docgen/{mod,render_html,render_md}.rs` and `crates/chip-gui/src/app/self_test.rs` in `scripts/bdd_coverage.py` alongside `main.rs` and `linux_gsettings.rs` with updated unit tests in `scripts/tests/test_bdd_coverage.py` and transparent reporting in `docs/bdd-coverage.json`. Add rule-compliant scenarios for the `7` missing built-in Welcome Gallery samples, `--empty` starter mode, sample aliases/invalid slugs, `builtin://sample/...` URI security rejections (`chip-fixtures >= 80.0%` L & **`>= 80.0%` B**; `chip-demos ~96%` L), and `chip-post` datum/probe headers, arc/linearization dialects, and rotary unwind/`ReplaceX` (`chip-post >= 80.0%` L / `~73–76%` B).

### Milestone p63-m2 — Tier 1 CLI & MCP Scenarios: 20/20 Crates `>= 80%` Line Coverage Checkpoint ([`002-tier1-cli-and-mcp-20-of-20-lines.md`](002-tier1-cli-and-mcp-20-of-20-lines.md))
- Add `4` new MCP feature files (`mcp_sketch_and_face_authoring`, `mcp_measurement_and_toolpath_inspection`, `mcp_tool_presets_calc_and_resources`, `mcp_operation_boundaries_and_setup_modes`) lifting `chip-mcp` to **`>= 80.0%` L** (`~82–84%` L / `~64–66%` B), and `3` new CLI feature files (`cli_human_terminal_reports`, `cli_tool_presets_and_op_controls`, `cli_profile_and_workholding_flag_options`) lifting `chip-cli` to **`>= 80.0%` L** (`~88–91%` L ex-`docgen` / `~68–70%` B) — achieving the **`20 / 20` crates `>= 80.0%` line coverage checkpoint**.

### Milestone p63-m3 — Tier 2 Reachable `>= 80%` Branch Coverage Crates ([`003-tier2-reachable-branch-crates.md`](003-tier2-reachable-branch-crates.md))
- Lift all remaining structurally reachable crates over **`80.0%` branch coverage** via honest user-facing scenarios: `chip-mesh-io` (`mesh_codec_syntax_and_safety.feature` -> **`>= 80.0%` B**), `chip-sim` (multi-part gouge attribution, `M6`/`G4` timeline scrub, polar void/fixture collisions, 2-sided Heightmap carryover, simulation cancel, finish-estimate cutter shapes, severed holding tabs -> **`>= 80.0%` B**), `chip-gcode` (`gcode_extended_dialects_and_diagnostics.feature` -> **`>= 80.0%` B**), and `chip-stock` (oriented/cylindrical stocks, `45°` oblique 3+1 carryover, full `StockCaliper` matrix, pure-STL GPU BVH/LRU, `B`/`45°` Tri-Dexel rotary, preview modes -> **`~78–80%` B**, stretch **`>= 80.0%` B**).

### Milestone p63-m4 — Tier 3 High-ROI Core & Desktop GUI Behavioral Gaps ([`004-tier3-high-roi-core-and-gui-gaps.md`](004-tier3-high-roi-core-and-gui-gaps.md))
- Close the highest-value real user-facing gaps across `chip-cam` (`6` missing Machinability Advisor auto-fixes + undercut/strategy validation faults), `chip-project` (backplot header inference across `10` cutter shapes/`5` WCS/`B`-`C` rotary, single-fault validation diagnostics, tool/4th-axis machine drift), `chip-tools` (specialty cutter `Tool::validate()` faults, material presets + `UNC`/`UNF`/Metric Fine threads, bare-JSON/tapered-mill Fusion imports), `chip-sketch` & `chip-cad` (non-uniform XY scaling, DXF `INSERT` blocks/layers/healing, STEP `cm`/`m` units, horizontal-bore STL, extended CAD measurement/faults), and `chip-gui` (real-widget viewport picking modes, global keyboard shortcuts & `Escape` cascade, simulation transport & display toggles).

### Milestone p63-m5 — Convergence Gate, Live 4-Backend LLVM Coverage, & Dashboards ([`005-convergence-coverage-and-dashboards.md`](005-convergence-coverage-and-dashboards.md))
- Run the single-pass 4-driver × 3-seed + live 4-backend LLVM coverage gate (`WGPU_BACKEND=vulkan python3 scripts/bdd_coverage.py --cov-jobs 1 --extra-seeds 2 --update-ledger`), verify all quantitative line/branch/proof/guard/LOC thresholds, pass `100%` of Python tests and dual `clippy`/`deny`/`fmt`, and synchronize `docs/{bdd-coverage.json,progression.html,progression-analysis.md,bdd-step-graph.html}`, `specs/{10-roadmap.md,12-behavior-testing.md}`, and this overview.

---

## Phase Exit Criteria

- [ ] **Non-runtime exclusion transparency (`p63-m1`):** `crates/chip-cli/src/docgen/{mod,render_html,render_md}.rs` and `crates/chip-gui/src/app/self_test.rs` are excluded alongside `main.rs` and `linux_gsettings.rs` in `scripts/bdd_coverage.py`, verified by updated unit tests in `scripts/tests/test_bdd_coverage.py` (`100%` Python suite PASS), and recorded transparently in `docs/bdd-coverage.json`.
- [ ] **`20 / 20` workspace crates `>= 80.0%` line coverage (`p63-m2`, `p63-m5`):** Live deduplicated 4-backend LLVM coverage achieves `>= 80.0%` lines on every one of the `20` library crates, with **`All 20 >= 83.5%` lines** and **`Core 18 >= 83.5%` lines**.
- [ ] **Reachable branch coverage & overall branch lift (`p63-m1`, `p63-m3`–`p63-m5`):** Live deduplicated 4-backend LLVM branch coverage achieves **`>= 80.0%` branches** on **`chip-fixtures`**, **`chip-mesh-io`**, **`chip-sim`**, and **`chip-gcode`** (`chip-stock` stretch `>= 80.0%` branches), with **`All 20 >= 68.0%` branches** and **`Core 18 >= 68.0%` branches**, verified by **`5/5` exact deduplication proofs** (`0` double-counting).
- [ ] **100% 4-driver × 3-seed parity & contract stability (`p63-m5`):** Every Active BDD scenario passes across `in-process`, `cli`, `gui`, and `mcp` over `3` seeds (`0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported`, `0` edits to the `166` pre-existing `.feature` files), with exact Rust↔Python `--check-step-stats-parity`, `0` unused bindings, and `0` unused enum variants.
- [ ] **Static, encapsulation, & negative-test guards (`p63-m5`):** `19/19` `honesty_guards` PASS at `0` allowlists (including `zero_gui_driver_when_project_command_shortcuts` and `driver_call_fanout_ceiling <= 5`), `7/7` `command_encapsulation_guard` PASS at `0 / 0 / 0 / 0` direct sites (`100.0%` 4-surface routing), every new `Then` verifier has deterministic negative unit tests (`assert_rejects_mutations!`) in `crates/chip-bdd/src/negative_tests/`, `0` `.rs` files exceed `2,500` LOC, `0` new external Rust crates, and dual `clippy`/`deny`/`fmt` pass cleanly.
- [ ] **Synchronized dashboards & specifications (`p63-m5`):** `docs/{bdd-coverage.json,progression.html,progression-analysis.md,bdd-step-graph.html}` (`--check-step-stats-parity --check-coverage-ledger --check-command-burndown`, `generate_bdd_step_graph.py --check`), [`specs/10-roadmap.md`](../../specs/10-roadmap.md), [`specs/12-behavior-testing.md`](../../specs/12-behavior-testing.md), and this overview reflect the final verified metrics.
