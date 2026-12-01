# ChipCutter Project Progression Analysis (`6441f7e` → `4762a0c` · `v0.29.0 + fix`)

> **Companion interactive dashboard:** [progression.html](./progression.html)  
> **Scope analyzed:** All **338** first-parent mainline commits (`6441f7e` → `4762a0c`, `v0.29.0` + StockTop clamp Z fix), **3,455** unique blobs (`2,752` `.rs`, `46` `.wgsl`, `68` `.feature`, `589` `.md`)  
> **Time span:** **Nov 17, 2026 01:02 UTC → Dec 01, 2026 21:05 UTC** (**14.8 days**)  
> **Delivery milestones:** **110 / 110** milestones (`M1`–`M110`), **38** tagged releases (`v0.7.0`–`v0.29.0`: `23` minor, `15` patch), **26** sample projects, **27** illustrated tutorials

---

## 1. Snapshot Summary at `v0.29.0 + fix` (`4762a0c`)

| Metric | `4762a0c` (`v0.29.0 + fix`) | `Δ` vs `v0.28.1` (`bfb2604`) | Notes |
|---|---:|---:|---|
| **Total Rust SLOC** | `297,496` | `+14,107` (`+5.0%`) | `330,185` physical `.rs` lines (`248,310` shipped 18 crates + `49,186` `chip-bdd`); `v0.29.0` = `297,172` + `+324` clamp Z fix |
| **Shipped-Crate Rust SLOC** | `248,310` | `+12,079` (`+5.1%`) | `18` shipped crates (`chip-project` `+3,984`, `chip-gui` `+3,387`, `chip-cam` `+2,616`, `chip-cli` `+1,628`, `chip-post` `+359`, `chip-demos` `+99`) |
| **BDD Harness (`chip-bdd`) SLOC** | `49,186` | `+2,028` (`+4.3%`) | Compile-time Gherkin runner, 3-driver harness (`in-process`/`cli`/`gui`), & `steps/fixture_plate.rs` (`publish = false`) |
| **WGSL Shader SLOC** | `6,705` | `±0` | Across `7` `.wgsl` compute & render shaders |
| **Gherkin `.feature` Specs** | `1,066` SLOC | `+25` | **`63`** `.feature` files (`+1`: `modular_fixture_plates.feature`) · **`165`** active scenarios (`+4`), `0` `@ignore`, `0` `@disabled` |
| **Docs & Specs Lines** | `15,981` | `+437` | Non-empty Markdown lines across `docs/`, `specs/`, `plans/`, `behavior/`, and root docs (**26** samples, **27** tutorials) |
| **Source Files** | `435` | `+14` | `428` `.rs` + `7` `.wgsl` (plus `63` `.feature` files = `498` behavioral+source files) |
| **Workspace Crates** | `19` | `±0` | `4` (M1) → `10` (M7) → `13` (M50) → `18` (`v0.27.x`) → **`19`** (`chip-bdd`) |
| **Design Surface** | `8` traits · `1,274` types · `5,988` fns | `±0` · `+44` · `+222` | Zero new traits in Phase 29; shipped crates remain at `7` traits (`+ BddDriver` = `8` total) |
| **Automated Tests** | `634` `#[test]` + `165` BDD scenarios | `+29` / `+4` | **`799`** distinct tests (`562` shipped `#[test]` + `72` `chip-bdd` meta-tests + `165` compiled BDD scenarios) |
| **3-Driver BDD Parity** | `479 / 479` (`0` NYS) | `+12` runs | `165/165` in-process · `150/150` CLI (`15` N/A) · `164/164` GUI (`1` N/A); enforced in CI (`--fail-on-unsupported`) |
| **Verification SLOC** | `108,505` (`36.1%` of Rust) | `+5,929` (`+0.3 pp`) | `58,253` unit/integration test SLOC (`+3,876`) + `49,186` `chip-bdd` (`+2,028`) + `1,066` `.feature` (`+25`) |
| **Cyclomatic Complexity** | `30,863` total · **`5.15`** avg/fn | `+1,188` · **`±0.00`** | Held all-time cycle low (**`5.15`**) across `+14.1K` Phase 29 SLOC; avg fn length `49.1 → 49.7` SLOC |
| **Max Prod File LOC (shipped)** | **`3,008`** (`crates/chip-cad/src/step_periodic.rs`) | **`±0`** | Unchanged from `v0.28.1` (`-31.6%` below historical peak `4,399`); **0** Phase 29 files crossed `1,800` LOC |
| **P95 / Avg Prod File LOC** | `1,655` / `670.9` | `+22` / `+14.3` | Measured across shipped production `.rs` files (excluding `tests/`, `*_tests.rs`, `tests.rs`, `chip-bdd`) |
| **Largest File Overall** | `5,558` | `±0` | `crates/chip-bdd/src/steps/rotary_keepout_mig.rs` (largest traditional test file: `project_integration.rs` at `2,932` LOC) |

> **Methodology note:** Extracted deterministically across all `338` first-parent commits (`6441f7e → 4762a0c`) using a stateful Rust/WGSL comment+string lexer and brace-matched inline `#[cfg(test)]` scanner. Combined Rust verification SLOC (`58,253` unit/integration + `49,186` `chip-bdd` = **`107,439`**, **`36.1%`** of all Rust SLOC) — or **`108,505` SLOC** including Gherkin `.feature` files — guards `190,057` SLOC of shipped non-test Rust code (a **`0.57:1`** verification-to-production ratio).

---

## 2. Progression Over Time

### Daily Velocity & Quality Trajectory (Nov 17 – Dec 1, 2026)

| Date (UTC) | Commits | Δ Rust SLOC | Total SLOC | Δ Milestones | `#[test]` Fns | BDD Scenarios | Unit Test % | Total Verif % | Avg Cx/Fn | Max Prod File | P95 Prod File |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 2026-11-17 | 10 | +24,759 | 24,759 | +3 (`3`) | 27 | 0 | 7.4% | 7.4% | 5.44 | 2,461 | 1,077 |
| 2026-11-18 | 20 | +28,335 | 53,094 | +6 (`9`) | 57 | 0 | 9.6% | 9.6% | 5.82 | 1,458 | 1,160 |
| 2026-11-19 | 15 | +7,742 | 60,836 | +6 (`15`) | 75 | 0 | 9.7% | 9.7% | 5.43 | 2,217 | 1,207 |
| 2026-11-20 | 53 | +28,947 | 89,783 | +22 (`37`) | 144 | 0 | 13.4% | 13.4% | 5.53 | 3,952 | 1,383 |
| 2026-11-21 | 33 | +17,604 | 107,387 | +12 (`49`) | 205 | 0 | 16.3% | 16.3% | 5.44 | 4,305 | 1,591 |
| 2026-11-22 | 38 | +51,051 | 158,438 | +18 (`67`) | 313 | 0 | 20.7% | 20.7% | 5.29 | 3,552 | 1,504 |
| 2026-11-23 | 47 | +26,028 | 184,466 | +15 (`82`) | 416 | 0 | 24.3% | 24.3% | 5.50 | 4,339 | 1,792 |
| 2026-11-24 | 27 | +21,472 | 205,938 | +7 (`89`) | 465 | 0 | 26.4% | 26.4% | 5.57 | 4,345 | 1,848 |
| 2026-11-25 | 23 | +17,381 | 223,319 | +7 (`96`) | 503 | 0 | 26.4% | 26.4% | 5.69 | 4,345 | 2,072 |
| 2026-11-26 | 2 | -625 | 222,694 | +0 (`96`) | 503 | 0 | 26.5% | 26.5% | 5.73 | 4,335 | 2,072 |
| 2026-11-27 | 3 | -196 | 222,498 | +2 (`98`) | 513 | 0 | 26.7% | 26.7% | 5.66 | 4,398 | 1,906 |
| 2026-11-28 | 9 | +1,429 | 223,927 | +2 (`100`) | 521 | 0 | 26.9% | 26.9% | 5.56 | 2,157 | 1,464 |
| 2026-11-29 | 16 | +3,879 | 227,806 | +0 (`100`) | 545 | 0 | 27.4% | 27.4% | 5.50 | 2,157 | 1,518 |
| **2026-11-30** | **29** | **+54,032** | **281,838** | **+5 (`105`)** | **602** | **161** | **19.2%** | **35.9%** | **5.15** | **2,535** | **1,569** |
| **2026-12-01** | **13** | **+15,658** | **297,496** | **+5 (`110`)** | **634** | **165** | **19.6%** | **36.1%** | **5.15** | **3,008** | **1,655** |

### 19-Crate Architecture Breakdown at `v0.29.0 + fix` (`4762a0c`)

| Crate | `4762a0c` SLOC | Share | `v0.28.1` SLOC | `Δ` SLOC | Primary Change (`v0.28.1 → 4762a0c`) |
|---|---:|---:|---:|---:|---|
| `chip-gui` | 76,912 | 25.9% | 73,525 | `+3,387` | M109 Fixtures tab plate editor (`fixture_plate_editor.rs`), Dowel Flip Wizard modal, 3D plate/datum viewport gizmos, `headless_fixture_plate.rs`, ScrollArea snap fix (`58bb113`), clamp Z controls (`4762a0c`) |
| **`chip-cam`** | **51,770** | **17.4%** | 49,154 | **`+2,616`** | M106 parametric modular fixture plates (`plate_grid.rs`, `workholding/{model,mesh_gen,mod}.rs`), M107 `ProbedFixturePin` WCS, SMW Carvera Air staggered 20 mm grid (`2a8bbf3`), StockTop clamp Z seating (`4762a0c`) |
| **`chip-bdd`** | **49,186** | **16.5%** | 47,158 | **`+2,028`** | M110 3-driver fixture-plate BDD coverage (`steps/fixture_plate.rs` at `994` LOC + `InProcess`/`Cli`/`Gui` driver bindings, `479/479` runs, `0` NYS) |
| **`chip-project`** | **22,017** | **7.4%** | 18,033 | **`+3,984`** | **Climbed #6 → #4:** M108 Vise-to-Fixture-Plate Dowel Flip Wizard (`wizards/fixture_plate{,_grid,_builders}.rs`), M106/M107/M108 mutations, validation & E2E suites |
| `chip-stock` | 21,337 | 7.2% | 21,337 | ±0 | Stable |
| `chip-cli` | 21,185 | 7.1% | 19,557 | `+1,628` | M109 fixture-plate CLI parity (`commands/workholding_plate.rs` at `1,043` LOC, probed-pin WCS setup flags, clamp Z ref options, `m109_fixture_plate_cli.rs`) |
| `chip-cad` | 8,062 | 2.7% | 8,062 | ±0 | Stable (Alibre Issue #1 fixes retained from `v0.28.1`) |
| `chip-sim` | 7,710 | 2.6% | 7,704 | `+6` | Minor `ProbedFixturePin` WCS adapter update (`M107`) |
| `chip-demos` | 7,309 | 2.5% | 7,210 | `+99` | M110 26th sample project (`fixture_plate_flip.rs`, `99` LOC) |
| `chip-tools` | 6,549 | 2.2% | 6,549 | ±0 | Stable |
| `chip-sketch` | 4,780 | 1.6% | 4,780 | ±0 | Stable |
| `chip-machines` | 3,705 | 1.2% | 3,705 | ±0 | Stable |
| `chip-post` | 3,548 | 1.2% | 3,189 | `+359` | M107 GRBL-safe Setup Sheet & probed dowel-pin WCS offset callout post headers + integration tests |
| `chip-geom2d` | 3,304 | 1.1% | 3,304 | ±0 | Stable |
| `chip-fixtures` | 2,788 | 0.9% | 2,788 | ±0 | Unchanged (`step.rs` remains at `2,157` LOC; modular fixture plates implemented cleanly in `chip-cam/src/workholding/`) |
| `chip-math` | 2,420 | 0.8% | 2,420 | ±0 | Stable |
| `chip-bvh` | 2,332 | 0.8% | 2,332 | ±0 | Stable |
| `chip-cl` | 1,366 | 0.5% | 1,366 | ±0 | Stable |
| `chip-mesh-io` | 1,216 | 0.4% | 1,216 | ±0 | Stable |

### Largest Files Snapshot & Phase 29 Modularity Audit (`4762a0c`)

#### Phase 29 New Modules — Every New `.rs` File Stayed `≤ 1,043` LOC

| Module | Physical LOC | Role in Phase 29 (`M106–M110` + `2a8bbf3` + `4762a0c`) |
|---|---:|---|
| `crates/chip-cli/src/commands/workholding_plate.rs` | `1,043` | M109 CLI modular plate, pin, clamp, & wizard authoring + StockTop clamp Z ref flags |
| `crates/chip-bdd/src/steps/fixture_plate.rs` | `994` | M110 3-driver Gherkin step definitions for modular fixture plates & dowel flips |
| `crates/chip-project/tests/m108_fixture_plate_wizard.rs` | `898` | M108 + staggered-grid Dowel Flip Wizard E2E regression tests |
| `crates/chip-gui/src/panels/workholding_wizards/fixture_plate.rs` | `861` | M109 GUI Vise-to-Fixture-Plate Dowel Flip Wizard modal |
| `crates/chip-gui/src/panels/setup_inspector/fixture_plate_editor.rs` | `854` | M109 GUI Fixtures tab modular plate editor, slot-error badges & Z ref controls |
| `crates/chip-project/src/wizards/fixture_plate.rs` | `828` | M108 Vise-to-Fixture-Plate Dowel Flip Wizard orchestration & atomic undo |
| `crates/chip-project/src/wizards/fixture_plate_grid.rs` | `768` | M108 + `2a8bbf3` flip-invariant reamed-hole solver & staggered-row grid placement |
| `crates/chip-project/src/wizards/fixture_plate_builders.rs` | `572` | M108 Setup 0 / Setup 1 / Setup 2 localized facing, tab contour & carryover op builders |
| `crates/chip-cam/src/workholding/plate_grid.rs` | `456` | M106 + `2a8bbf3` rectangular & `+½ pitch` staggered-row hole grid math & snapping |
| `crates/chip-cli/tests/m109_fixture_plate_cli.rs` | `441` | M109 CLI parity & StockTop clamp Z integration tests |
| `crates/chip-gui/src/app/headless_fixture_plate.rs` | `349` | M109 dialog-free `GuiDriver` headless hooks (kept isolated from `headless_api.rs`!) |
| `crates/chip-project/tests/m106_modular_fixture_plates.rs` | `317` | M106 parametric plate library, slot validation & clamp Z elevation tests |
| `crates/chip-project/tests/probed_pin_wcs_e2e.rs` | `213` | M107 probed dowel-pin WCS origin & post-header E2E verification |
| `crates/chip-demos/src/fixture_plate_flip.rs` | `99` | M110 26th built-in sample project (`fixture-plate-dowel-flip`) |

#### Top 10 Shipped Production `.rs` Files (excluding `tests/`, `*_tests.rs`, `tests.rs`, `chip-bdd`)

| Rank | File | Physical LOC | SLOC | Fns | Status vs `2,500` Ceiling |
|---:|---|---:|---:|---:|---|
| 1 | `crates/chip-cad/src/step_periodic.rs` | **3,008** | 2,605 | 88 | **Over (`+508`)** — unchanged since `v0.28.1` Issue #1 (Phase 30 split #1) |
| 2 | `crates/chip-gui/src/app/headless_api.rs` | **2,535** | 2,170 | 69 | **Over (`+35`)** — unchanged since M104b (Phase 29 isolated hooks into `headless_fixture_plate.rs` at `349` LOC) |
| 3 | `crates/chip-fixtures/src/step.rs` | **2,157** | 1,686 | 31 | Watch (unchanged since `v0.27.4`; untouched in Phase 29) |
| 4 | `crates/chip-gui/src/viewport/sim_gpu_render/render_handle.rs` | **2,130** | 1,911 | 38 | Below ceiling |
| 5 | `crates/chip-gui/src/panels/tool_library/mod.rs` | **2,110** | 1,979 | 13 | Below ceiling |
| 6 | `crates/chip-tools/src/envelope.rs` | **2,077** | 1,894 | 47 | Below ceiling |
| 7 | `crates/chip-cli/src/commands/tools.rs` | **2,057** | 1,826 | 29 | Watch (unchanged since Phase 28) |
| 8 | `crates/chip-cli/src/commands/sketch.rs` | **2,050** | 1,794 | 24 | Watch (unchanged since Phase 28) |
| 9 | `crates/chip-gui/src/app/mod.rs` | **1,920** | 1,733 | 84 | Healthy (`+14` LOC in Phase 29) |
| 10 | `crates/chip-cli/src/commands/setup.rs` | **1,836** | 1,650 | 19 | Healthy (`+149` LOC in Phase 29 for probed-pin WCS flags) |

#### Top 5 Traditional Integration / Unit Test Files & Top 5 `chip-bdd` Harness Files

| Category | Rank | File | Physical LOC | SLOC | Notes |
|---|---:|---|---:|---:|---|
| **Rust Tests** | 1 | `crates/chip-project/tests/project_integration.rs` | **2,932** | 2,659 | `25` tests — largest traditional test file |
| **Rust Tests** | 2 | `crates/chip-stock/tests/gpu_parity.rs` | **2,749** | 2,491 | `16` tests — CPU/GPU heightmap & Tri-Dexel parity |
| **Rust Tests** | 3 | `crates/chip-sim/tests/driver_tests.rs` | **2,639** | 2,456 | `15` tests — simulation driver invariants |
| **Rust Tests** | 4 | `crates/chip-gui/src/panels/operation_inspector/tests.rs` | **2,363** | 2,207 | `9` tests — inspector UI state coverage |
| **Rust Tests** | 5 | `crates/chip-gui/src/viewport/pipeline_tests.rs` | **2,334** | 2,110 | `17` tests — viewport rendering & Phase 29 plate/datum gizmo tests (`+170` LOC) |
| **`chip-bdd`** | 1 | `crates/chip-bdd/src/steps/rotary_keepout_mig.rs` | **5,558** | 5,142 | Largest file overall in repo (`85` fns, unchanged in Ph 29) |
| **`chip-bdd`** | 2 | `crates/chip-bdd/src/steps/cam_bounds_mig.rs` | **4,669** | 4,219 | `86` fns — boundary/overhang/undercut step impls |
| **`chip-bdd`** | 3 | `crates/chip-bdd/src/steps/cam_2d.rs` | **4,515** | 4,075 | `84` fns — 2.5D CAM & V-Carve step impls |
| **`chip-bdd`** | 4 | `crates/chip-bdd/src/driver/cli.rs` | **4,511** | 4,222 | `67` fns — **`+416` LOC in Phase 29** (`4,095 → 4,511`), climbed #5 → #4 in `chip-bdd` |
| **`chip-bdd`** | 5 | `crates/chip-bdd/src/steps/cam_3d.rs` | **4,234** | 3,787 | `74` fns — 3D surfacing & rotary step impls *(plus `gui_domain_mig.rs` `3,553` & `setups_ext.rs` `2,563`)* |

---

## 3. Key Engineering Conclusions (Phase 29: `v0.28.1` → `4762a0c`)

### 1. Phase 29 proved that major multi-crate features can land with zero complexity creep (`avg_fn_cx = 5.15`)
Across **10 commits** (`#329–#338`, `M106–M110` + `v0.29.0` + `4762a0c`), Phase 29 added **`+14,107` Rust SLOC** (`+5.0%`), **`+222` functions**, **`+44` types**, and **5 end-to-end milestones** spanning 8 crates (`chip-project`, `chip-gui`, `chip-cam`, `chip-bdd`, `chip-cli`, `chip-post`, `chip-demos`, `chip-sim`). Yet **`avg_fn_cx` stayed completely flat at `5.15`** (`±0.00`), **`traits` stayed flat at `8`** (`±0`), and **`max_file_loc` did not budge (`3,008`)** — demonstrating strong structural discipline.

### 2. Modular Fixture Plates, SMW Carvera Air Staggered Grid, & StockTop Clamp Z Elevation
- **M106 (`d18620c`)** established a full parametric fixture-plate model in `chip-cam/src/workholding/` (`SmwMetric20mm`, `SmwImperialHalfInch`, `SmwImperialOneInch`, `SmwMicro10mm`, `Custom`), deterministic Voronoi/nearest-valid-hole snapping, threaded-vs-reamed slot occupancy validation (`validate_fixture_plate_slots`), and watertight full-assembly collision solids (`plate + pins + clamps`) wired into Rule 6 `FixtureCollision` and Auto-Avoid Rapids.
- **`2a8bbf3`** extended the grid engine with `+½ pitch X & Y` staggered-row patterns (`StaggeredCombined`, `StaggeredRowsAlternating`) and the flagship **`SmwCarveraAir20mm`** preset (`306 × 222 × 17.8 mm` Makera Carvera Air 20 mm tooling plate).
- **`4762a0c`** (post-`v0.29.0` refinement) fixed real-world physical clamp seating so fixture-plate clamps sit accurately at **`StockTop` Z** with stud-shaft geometry and explicit Z-reference controls across `chip-cam`, `chip-cli`, and `chip-gui`.

### 3. Probed-Pin WCS, GRBL-Safe Setup Sheets, Dowel Flip Wizard, & 3D Viewport Gizmos
- **M107 (`77b550f`)** introduced `WcsOriginMode::ProbedFixturePin` with explicit XY/Z offset callouts and GRBL-safe Setup Sheet / G-code post-processor headers (`chip-post` `+359` SLOC).
- **M108 (`5284f90`)** delivered the 3-setup **Vise-to-Fixture-Plate Dowel Flip Wizard** (`build_fixture_plate_workflow` / `apply_fixture_plate_workflow_plan`) spanning optional Setup 0 (Vise Dowel-Prep), Setup 1 (Plate Op 1 with localized facing + perimeter tabs), and Setup 2 (`180°` flip with `< 1e-9 mm` flip-invariant reamed-hole matching and Tri-Dexel stock carryover).
- **M109 (`fbb39df`)** delivered full CLI parity (`workholding_plate.rs`), GUI inspector/wizard panels (`fixture_plate_editor.rs`, `workholding_wizards/fixture_plate.rs`), dialog-free `GuiDriver` hooks (`headless_fixture_plate.rs`), and 3D viewport rendering (translucent plate slabs, color-coded threaded/reamed hole overlays, and a gold **Probed Datum Pin** crosshair gizmo), followed by a Fixtures tab `ScrollArea` snap-back fix (`58bb113`).

### 4. Concurrent 3-Driver BDD Parity (`479 / 479`, `0 NYS`) & Documentation Completeness
- **M110 (`c53c1b5`)** added `behavior/setups/modular_fixture_plates.feature` (`+4` scenarios → **`165` active scenarios** across **`63` `.feature` files**) wired concurrently across all three drivers: **`165/165` in-process**, **`150/150` CLI**, and **`164/164` GUI** = **`479` verified driver-scenario executions** with **`0` Not Yet Supported** (`1,437` runs under `CHIP_BDD_SEEDS=3`).
- Verification code rose to **`107,439` Rust SLOC (`36.1%` of all Rust SLOC)** — **`108,505` SLOC** including `.feature` specs (`0.57:1` verification-to-production ratio) across **`799` distinct tests** (`634` `#[test]` + `165` BDD scenarios).
- User-facing docs stayed in lockstep: **26** illustrated sample projects (`fixture-plate-dowel-flip` added with hero, Setup 2 flipped plate, and thumbnail captures) and **27** illustrated tutorials (`27-modular-fixture-plates-dowel-flip.md`).

### 5. `chip-project` Climbed to #4 Workspace Crate
With the multi-setup Dowel Flip Wizard (`wizards/fixture_plate{,_grid,_builders}.rs`) and E2E suites adding `+3,984` SLOC (`18,033 → 22,017`, `7.4%`), `chip-project` overtook both `chip-stock` (`21,337`, `7.2%`) and `chip-cli` (`21,185`, `7.1%`) to become the **#4 largest crate** behind `chip-gui` (`25.9%`), `chip-cam` (`17.4%`), and `chip-bdd` (`16.5%`).

---

## 4. Prior (`v0.28.1`) Recommendations — Status Scorecard

| # | `v0.28.1` Recommendation | Status | Exact Before → After Evidence (`v0.28.1 → 4762a0c`) |
|---:|---|---|---|
| **1** | **Restore `< 2,500` LOC production ceiling** (`step_periodic.rs` `3,008`, `headless_api.rs` `2,535`, `chip-fixtures/src/step.rs` `2,157`) | **Still Open (No New Regressions)** | `step_periodic.rs` (`3,008`), `headless_api.rs` (`2,535`), and `chip-fixtures/src/step.rs` (`2,157`) were not yet split (Phase 29 placed modular plates in `chip-cam/src/workholding/` rather than `chip-fixtures/src/step.rs`). Crucially, **zero** Phase 29 files regressed `max_file_loc` (`±0`) and new GUI headless hooks went into a dedicated `headless_fixture_plate.rs` (`349` LOC) instead of bloating `headless_api.rs`! |
| **2** | **Decompose `chip-bdd` harness monoliths** (`rotary_keepout_mig.rs` `5,558`, `driver/cli.rs` `4,095`, etc.) | **Still Open (`driver/cli.rs` `+416`)** | The new Phase 29 step module (`steps/fixture_plate.rs`) was kept cleanly under `1,000` LOC (`994`), but `driver/cli.rs` grew `4,095 → 4,511` LOC (`+416`), overtaking `steps/cam_3d.rs` to become #4 in `chip-bdd`. All 7 existing `>2.5k` harness files remain unsplit. |
| **3** | **Keep Phase 29 Fixture Plates modular Day 1 (`< 1,000` LOC) + concurrent 3-driver parity** | **Exceeded** | **All 14 new Phase 29 `.rs` files landed between `99` and `1,043` LOC** — `plate_grid.rs` (`456`), `fixture_plate.rs` (`828`), `fixture_plate_grid.rs` (`768`), `fixture_plate_builders.rs` (`572`), `fixture_plate_editor.rs` (`854`), `workholding_wizards/fixture_plate.rs` (`861`), `headless_fixture_plate.rs` (`349`), `steps/fixture_plate.rs` (`994`), and `workholding_plate.rs` (`1,043`) — while `mesh_gen.rs` stayed at `1,259` LOC, `avg_fn_cx` stayed flat at `5.15`, and M110 delivered **`479/479` 3-driver parity (`0` NYS)** inside the same phase! |
| **4** | **Curate a multi-CAD real-world STEP torture & regression corpus** | **Deferred to Phase 30** | Phase 29 focused entirely on modular fixture plates (`M106–M110`); `chip-cad` stayed unchanged at `8,062` SLOC. |
| **5** | **Parallelize 3-driver `bdd-report` CI & explore GPU golden checks** | **Deferred to Phase 30** | Driver executions grew `467 → 479` (`1,437` under `CHIP_BDD_SEEDS=3`) with `--fail-on-unsupported` green; CI parallelization and GPU golden frames remain high-leverage Phase 30 targets. |

---

## 5. New Recommendations & Watch-Items Going Into Phase 30 (`v0.29.0+` / `4762a0c`)

1. **Execute a targeted pre-Phase-30 sawtooth micro-refactor to restore the `< 2,500` LOC production ceiling:**
   - Split **`crates/chip-cad/src/step_periodic.rs` (`3,008` LOC)** into `step_periodic/{placement_sanitize,bspline_seam,periodic_unwrap,tests}.rs`.
   - Split **`crates/chip-gui/src/app/headless_api.rs` (`2,535` LOC)** by domain — following the clean pattern Phase 29 already demonstrated with `headless_fixture_plate.rs` (`349` LOC).
   - Split **`crates/chip-fixtures/src/step.rs` (`2,157` LOC)** before any fixture STEP import/export work resumes, and keep an eye on `commands/tools.rs` (`2,057`), `commands/sketch.rs` (`2,050`), `commands/setup.rs` (`1,836`), and `chip-cam/src/workholding/mod.rs` (`1,737`).
2. **Split `chip-bdd/src/driver/cli.rs` (`4,511` LOC) and top `*_mig.rs` step monoliths by domain:**
   - `driver/cli.rs` absorbed `+416` LOC in Phase 29 alone (`4,095 → 4,511`). Splitting `driver/cli.rs` by CLI noun family (`driver/cli/{project,cam,workholding,sim,profiles}.rs`) and breaking up the four `> 4k` step files (`rotary_keepout_mig.rs` `5,558`, `cam_bounds_mig.rs` `4,669`, `cam_2d.rs` `4,515`, `cam_3d.rs` `4,234`) will keep incremental `chip-bdd` compile cycles crisp as the catalog approaches 200 scenarios.
3. **Institutionalize Phase 29's `< 1,000`-LOC module & concurrent 3-driver parity template for Phase 30:**
   - Phase 29 proved that isolating math (`plate_grid.rs`), planning (`fixture_plate*.rs`), CLI (`workholding_plate.rs`), GUI (`fixture_plate_editor.rs`, `headless_fixture_plate.rs`), and BDD (`steps/fixture_plate.rs`) keeps `avg_fn_cx` flat at `5.15` while preserving `0 Not Yet Supported` from day one. Treat that decomposition blueprint as the standing standard for Phase 30 milestones.
4. **Ship the multi-CAD STEP regression corpus alongside the `step_periodic.rs` split:**
   - Bundle synthetic + sanitized STEP edge cases spanning Alibre, FreeCAD, Fusion 360, SolidWorks, and Onshape quirks (`-X` placements, closed B-spline seams, non-planar periodic bores/cutouts, sliver faces, multi-body assemblies) into CI while `chip-cad` is already open for refactoring.
5. **Parallelize 3-driver `bdd-report` CI & add offscreen `wgpu` viewport golden-frame checks:**
   - Parallelizing independent `CliDriver` and headless `GuiDriver` scenarios across `479` executions (`1,437` under `CHIP_BDD_SEEDS=3`) keeps CI wall-clock time tight. Adding lightweight offscreen `wgpu` golden-frame checks will catch visual regressions in the growing 3D viewport overlay suite (modular plate grids, gold probed-datum pin crosshairs, and StockTop clamp seating).
