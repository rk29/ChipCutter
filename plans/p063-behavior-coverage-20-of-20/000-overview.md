[Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Phase 63 — 20/20 Crate Line Coverage, Reachable Branch Coverage, & High-ROI Behavioral Completeness (Shipped — v0.63.0, p63-m1–p63-m5)

**Bottom Line:** Phase 63 achieved **`20 / 20` workspace library crates `>= 80.0%` live deduplicated 4-backend LLVM line coverage** (**`Core 18: 83.48%` L [`+3.10 pp`, `186,235/223,080`] / `64.02%` B [`+3.37 pp`, `30,235/47,230`]**, **`All 20: 84.03%` L [`+3.60 pp`, `197,137/234,603`] / `63.96%` B [`+3.44 pp`, `31,032/48,518`]**) and lifted all four cleanly reachable crates (**`chip-mesh-io 84.52%` B**, **`chip-sim 81.02%` B**, **`chip-gcode 80.98%` B**, **`chip-fixtures 80.83%` B**, plus **`chip-stock 77.55%` B**) past **`80.0%` branch coverage** by adding **`625`** strictly rule-compliant, user-facing BDD scenarios and **`546`** expanded `Scenario Outline:` rows across **`28`** new domain `.feature` files (`1,651 -> 2,276` Active scenarios across `194` `.feature` files; **`6,136/6,136`** per seed = **`18,408/18,408`** across 3 seeds, `0` failed, `0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported`). In `p63-m4`, strict adherence to the single-behavior cohesion and user-facing discipline of [`behavior/RULES.md`](../../behavior/RULES.md) was intentionally prioritized over kitchen-sink branch padding, landing honestly at **`64.02%` Core 18 / `63.96%` All 20** branches (`+3.37 pp` / `+3.44 pp` over `v0.62.0`) rather than forcing artificial branch inflation toward the original `68.0%` planning stretch estimate.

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

## Empirical 20-Crate Baseline (`v0.62.0`) vs. Verified Phase 63 Live Results (`08f0f3fe`, `rustc 1.101.0` / `LLVM 23.1.8`)

| Crate | `v0.62.0` Lines | `v0.62.0` Branches | Phase 63 Milestone | Verified Lines (`08f0f3fe`) | Verified Branches (`08f0f3fe`) | Phase 63 Focus |
| :--- | ---: | ---: | :---: | ---: | ---: | :--- |
| **`chip-fixtures`** | `76.61%` (`2,473/3,228`) | `68.33%` (`82/120`) | `p63-m1` | **`95.94%`** (`3,097/3,228`) | **`80.83%`** (`97/120`) | `7` untested Welcome Gallery samples, `--empty` starter mode, aliases, `builtin://` URI security |
| **`chip-demos`** | `83.42%` (`6,920/8,295`) | `54.37%` (`635/1,168`) | `p63-m1` | **`94.09%`** (`7,805/8,295`) | `59.93%` (`700/1,168`) | `7` untested built-in samples + `--empty` / alias / invalid slug handling |
| **`chip-post`** | `77.77%` (`1,998/2,569`) | `61.78%` (`388/628`) | `p63-m1` | **`84.04%`** (`2,159/2,569`) | `65.92%` (`414/628`) | Fixture datum/probe headers, `G90.1`/`R`-arc/chord & helix linearization, `M0`/line-wrap, rotary unwind & `ReplaceX` |
| **`chip-mcp`** | `77.13%` (`11,296/14,646`) | `55.69%` (`1,469/2,638`) | `p63-m2` | **`82.29%`** (`12,052/14,646`) | `62.51%` (`1,649/2,638`) | Face-anchored sketches, CAD/toolpath inspection, `tools_calc`/presets/resources, op boundaries & setup modes |
| **`chip-cli`** | `68.08%` (`11,225/16,487`) | `52.49%` (`1,601/3,050`) | `p63-m1`, `p63-m2` | **`81.52%`** (`12,260/15,040`) | `63.60%` (`1,833/2,882`) | Exclude non-runtime `docgen/`; human terminal reports, `preset-add`/`delete`, `op set-suppressed`, profile/workholding flags |
| **`chip-mesh-io`** | `84.64%` (`777/918`) | `73.02%` (`184/252`) | `p63-m3` | **`90.74%`** (`833/918`) | **`84.52%`** (`213/252`) | OBJ/ASCII STL/3MF syntax variants and archive/zip-bomb/path/object-ref safety |
| **`chip-sim`** | `85.91%` (`2,932/3,413`) | `73.34%` (`487/664`) | `p63-m3` | **`90.65%`** (`3,094/3,413`) | **`81.02%`** (`538/664`) | Multi-part gouge attribution, `M6`/`G4` timeline scrub, polar void/fixture collisions, 2-sided Heightmap, finish shapes, severed tabs |
| **`chip-gcode`** | `80.67%` (`2,057/2,550`) | `64.88%` (`532/820`) | `p63-m3` | **`94.20%`** (`2,402/2,550`) | **`80.98%`** (`664/820`) | Multi-turn `P` arcs & faults, `L0`/`G91 L3`/`G82` cycles, lexer/macros, `T<n> Spec:`/`STOCK/BLOCK`/`B`-`C` headers, modals |
| **`chip-stock`** | `81.32%` (`12,376/15,218`) | `71.66%` (`2,276/3,176`) | `p63-m3` | **`88.12%`** (`13,410/15,218`) | `77.55%` (`2,463/3,176`) | Oriented/cylindrical stocks, `45°` oblique 3+1 carryover, full `StockCaliper` matrix, GPU BVH/LRU, `B`/`45°` Tri-Dexel rotary, preview modes |
| **`chip-cam`** | `81.34%` (`33,794/41,549`) | `62.18%` (`7,009/11,272`) | `p63-m4` | **`83.00%`** (`34,485/41,549`) | `64.15%` (`7,231/11,272`) | `6` missing Machinability Advisor auto-fixes + undercut/strategy validation fault matrix |
| **`chip-project`** | `82.57%` (`19,251/23,315`) | `62.95%` (`2,966/4,712`) | `p63-m4` | **`83.86%`** (`19,553/23,315`) | `64.22%` (`3,026/4,712`) | Backplot header inference (`10` cutters, `5` WCS, `B`/`C` rotary), single-fault validation diagnostics, tool/4th-axis machine drift |
| **`chip-tools`** | `83.17%` (`5,184/6,233`) | `57.96%` (`772/1,332`) | `p63-m4` | **`85.80%`** (`5,348/6,233`) | `60.59%` (`807/1,332`) | Specialty cutter `Tool::validate()` faults, material presets + `UNC`/`UNF`/Metric Fine threads, bare-JSON & tapered-mill Fusion imports |
| **`chip-sketch`** | `80.07%` (`3,174/3,964`) | `54.57%` (`418/766`) | `p63-m4` | **`86.53%`** (`3,430/3,964`) | `61.88%` (`474/766`) | Non-uniform XY scaling & transform faults, DXF `INSERT` blocks/layers/healing diagnostics |
| **`chip-cad`** | `80.22%` (`9,286/11,576`) | `57.92%` (`1,820/3,142`) | `p63-m4` | **`80.62%`** (`9,333/11,576`) | `58.75%` (`1,846/3,142`) | STEP `cm`/`m` units, horizontal-bore STL extraction, extended CAD measurement & error outline |
| **`chip-gui`** | `80.44%` (`57,199/71,105`) | `57.99%` (`7,297/12,584`) | `p63-m1`, `p63-m4` | **`81.34%`** (`57,439/70,614`) | `59.72%` (`7,371/12,342`) | Exclude non-runtime `self_test.rs`; interactive viewport picking modes, keyboard shortcuts/`Escape` cascade, sim transport & display toggles |
| **`chip-bvh`** | `83.54%` (`1,330/1,592`) | `64.90%` (`379/584`) | *(indirect)* | **`85.43%`** (`1,360/1,592`) | `65.58%` (`383/584`) | Exercised via CAD/stock/GUI picking scenarios |
| **`chip-cl`** | `84.42%` (`1,111/1,316`) | `61.14%` (`247/404`) | *(indirect)* | **`87.84%`** (`1,156/1,316`) | `64.85%` (`262/404`) | Exercised via `chip-post` & `chip-project` backplot header scenarios |
| **`chip-geom2d`** | `86.22%` (`2,078/2,410`) | `64.87%` (`615/948`) | *(indirect)* | **`87.22%`** (`2,102/2,410`) | `65.40%` (`620/948`) | Exercised via sketch/CAM scenarios |
| **`chip-machines`** | `95.85%` (`4,411/4,602`) | `53.50%` (`107/200`) | *(indirect)* | **`96.44%`** (`4,438/4,602`) | `56.00%` (`112/200`) | Exercised via CLI `machines edit`, post headers, and drift scenarios |
| **`chip-math`** | `88.75%` (`1,380/1,555`) | `70.30%` (`329/468`) | *(indirect)* | **`88.81%`** (`1,381/1,555`) | `70.30%` (`329/468`) | Exercised via transforms, oblique 3+1, and measurement scenarios |
| **`Core 18`** | **`80.38%`** (`180,859/225,018`) | **`60.65%`** (`28,896/47,640`) | `p63-m1`–`p63-m5` | **`83.48%`** (`186,235/223,080`, `+3.10 pp`) | **`64.02%`** (`30,235/47,230`, `+3.37 pp`) | **`18 / 18` core crates `>= 80.0%` lines** |
| **`All 20`** | **`80.43%`** (`190,252/236,541`) | **`60.52%`** (`29,613/48,928`) | `p63-m1`–`p63-m5` | **`84.03%`** (`197,137/234,603`, `+3.60 pp`) | **`63.96%`** (`31,032/48,518`, `+3.44 pp`) | **`20 / 20` crates `>= 80.0%` lines; `4 / 20` crates `>= 80.0%` branches** |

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

- [x] **Non-runtime exclusion transparency (`p63-m1`):** `crates/chip-cli/src/docgen/{mod,render_html,render_md}.rs` and `crates/chip-gui/src/app/self_test.rs` are excluded alongside `main.rs` and `linux_gsettings.rs` in `scripts/bdd_coverage.py`, verified by updated unit tests in `scripts/tests/test_bdd_coverage.py` (`107/107` Python suite PASS), and recorded transparently in `docs/bdd-coverage.json`.
- [x] **`20 / 20` workspace crates `>= 80.0%` line coverage (`p63-m2`, `p63-m5`):** Live deduplicated 4-backend LLVM coverage achieves `>= 80.0%` lines on all `20 / 20` library crates (lowest crate `chip-cad` at `80.62%` L), with **`All 20: 84.03%` lines (`197,137/234,603`, `+3.60 pp`)** and **`Core 18: 83.48%` lines (`186,235/223,080`, `+3.10 pp`)**.
- [x] **Reachable branch coverage & honest cohesion-first branch lift (`p63-m1`, `p63-m3`–`p63-m5`):** Live deduplicated 4-backend LLVM branch coverage achieves **`>= 80.0%` branches** on all `4` structurally reachable crates (**`chip-mesh-io 84.52%`**, **`chip-sim 81.02%`**, **`chip-gcode 80.98%`**, **`chip-fixtures 80.83%`**, plus **`chip-stock 77.55%`** B), lifting **`Core 18` to `64.02%` B (`+3.37 pp`, `30,235/47,230`)** and **`All 20` to `63.96%` B (`+3.44 pp`, `31,032/48,518`)** (intentionally prioritizing strict `behavior/RULES.md` cohesion over kitchen-sink branch padding in `p63-m4` rather than inflating toward the initial `68.0%` stretch estimate), verified by **`5/5` exact deduplication proofs** (`0` double-counting, `38` monotonic history entries).
- [x] **100% 4-driver × 3-seed parity & contract stability (`p63-m5`):** All `2,276` Active BDD scenarios (`194` `.feature` files, `1,237` expanded `Scenario Outline:` rows) pass across `in-process` (`1,708`), `cli` (`1,425`), `gui` (`1,676`), and `mcp` (`1,327`) — **`6,136 / 6,136` per seed** = **`18,408 / 18,408`** over `3` seeds (`0` failed, `0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported`, `0` edits to all `166` pre-existing `.feature` files), with exact Rust↔Python `--check-step-stats-parity` (`1,101 / 2,923` = `37.67%` / `3.83×` template-aware reuse across `1,042` templates and `11,182` invocations), `0` unused bindings, and `0` unused enum variants.
- [x] **Static, encapsulation, & negative-test guards (`p63-m5`):** `19/19` `honesty_guards` PASS at `0` allowlists (including `zero_gui_driver_when_project_command_shortcuts` and `driver_call_fanout_ceiling <= 5`), `7/7` `command_encapsulation_guard` PASS at `0 / 0 / 0 / 0` direct sites (`1,372` cmd/query = `100.0%` 4-surface routing), `464/464` `chip-bdd --lib` unit & negative-assertion verifier tests PASS, `1,303` passed (+ `1` `#[ignore]`) non-BDD workspace tests PASS, `0` `.rs` files exceed `2,500` LOC (max `.rs` `2,438`, max non-test prod `2,201`), `0` new external Rust crates, and dual `clippy`/`deny`/`fmt` pass cleanly.
- [x] **Synchronized dashboards & specifications (`p63-m5`):** `docs/{bdd-coverage.json,progression.html,progression-analysis.md,bdd-step-graph.html}` (`--check-step-stats-parity --check-coverage-ledger --check-command-burndown`, `generate_bdd_step_graph.py --check`, `107/107` Python unit tests), [`specs/10-roadmap.md`](../../specs/10-roadmap.md), [`specs/12-behavior-testing.md`](../../specs/12-behavior-testing.md), and this overview reflect the final verified metrics.
