# ChipCutter Project Progression Analysis (`6441f7e` → `f8fbd43` · `v0.29.1 + refactor`)

> **Companion interactive dashboard:** [progression.html](./progression.html)  
> **Scope analyzed:** All **353** first-parent mainline commits (`6441f7e` → `f8fbd43`, `v0.29.1` + 9-commit Sawtooth Wave #3 Refactor), **3,527** unique blobs (`2,823` `.rs`, `46` `.wgsl`, `68` `.feature`, `590` `.md`)  
> **Time span:** **Nov 17, 2026 01:02 UTC → Dec 02, 2026 04:49 UTC** (**15.2 days**)  
> **Delivery milestones:** **110 / 110** milestones (`M1`–`M110`), **39** tagged releases (`v0.7.0`–`v0.29.1`: `23` minor, `16` patch), **26** sample projects, **27** illustrated tutorials

---

## 1. Snapshot Summary at `v0.29.1 + refactor` (`f8fbd43`)

| Metric | `f8fbd43` (`v0.29.1 + refactor`) | `Δ` vs `v0.29.1` (`d9b91c8`) | `Δ` vs `v0.28.1` (`bfb2604`) | Notes |
|---|---:|---:|---:|---|
| **Total Rust SLOC** | `297,020` | **`-476`** (`-0.2%`) | `+13,631` (`+4.8%`) | `330,123` physical `.rs` lines (`247,737` shipped 18 crates + `49,283` `chip-bdd`); net SLOC shrank during refactor via helper deduplication |
| **Shipped-Crate Rust SLOC** | `247,737` | **`-573`** (`-0.2%`) | `+11,506` (`+4.9%`) | `18` shipped crates (`chip-fixtures` `-492`, `chip-gui` `-52`, `chip-cad` `-29` in Sawtooth #3) |
| **BDD Harness (`chip-bdd`) SLOC** | `49,283` | `+97` (`+0.2%`) | `+2,125` (`+4.5%`) | Added zero-dead-code `steps/common.rs` (`1,101` LOC) & `TempWorkspacePool` while trimming duplication across 40 decomposed submodules (`publish = false`) |
| **WGSL Shader SLOC** | `6,705` | `±0` | `±0` | Across `7` `.wgsl` compute & render shaders |
| **Gherkin `.feature` Specs** | `1,066` SLOC | `±0` | `+25` | **`63`** `.feature` files · **`165`** active scenarios, `0` `@ignore`, `0` `@disabled` |
| **Docs & Specs Lines** | `16,134` | `±0` | `+590` | Non-empty Markdown lines across `docs/`, `specs/`, `plans/`, `behavior/`, and root docs (**26** samples, **27** tutorials) |
| **Source Files** | `489` | **`+54`** | `+68` | `482` `.rs` (`+54` modular submodules in Sawtooth #3) + `7` `.wgsl` (plus `63` `.feature` = `552` files) |
| **Workspace Crates** | `19` | `±0` | `±0` | `4` (M1) → `10` (M7) → `13` (M50) → `18` (`v0.27.x`) → **`19`** (`chip-bdd`) |
| **Design Surface** | `8` traits · `1,279` types · `6,105` fns | `±0` · `+5` · `+117` | `±0` · `+49` · `+339` | `+117` smaller focused helper functions extracted from monoliths; shipped crates remain at `7` traits (`+ BddDriver` = `8` total) |
| **Automated Tests** | `639` `#[test]` + `165` BDD scenarios | `+5` / `±0` | `+34` / `+4` | **`804`** distinct tests (`562` shipped `#[test]` + `77` `chip-bdd` meta-tests + `165` compiled BDD scenarios) |
| **3-Driver BDD Parity** | `479 / 479` (`0` NYS) | `±0` | `+12` runs | `165/165` in-process · `150/150` CLI (`15` N/A) · `164/164` GUI (`1` N/A); enforced in CI (`--fail-on-unsupported`) |
| **Verification SLOC** | `108,511` (`36.2%` of Rust) | `+6` (`+0.1 pp`) | `+5,935` (`+0.4 pp`) | `58,162` unit/integration test SLOC + `49,283` `chip-bdd` + `1,066` `.feature` |
| **Cyclomatic Complexity** | `30,803` total · **`5.05`** avg/fn | **`-60`** · **`-0.10`** | `+1,128` · **`-0.10`** | **Lowest `avg_fn_cx` since M61 (199 commits ago!)**; avg fn length shrank `49.7 → 48.7` SLOC |
| **Max Prod File LOC (shipped)** | **`2,130`** (`render_handle.rs`) | **`-878`** (`-29.2%`) | **`-878`** (`-29.2%`) | **Restored `< 2,500` LOC ceiling (`-51.6%` below historical peak `4,399`)**; **0** shipped production files exceed `2,130` LOC |
| **P95 / Avg Prod File LOC** | **`1,569`** / **`637.0`** | **`-86`** / **`-33.9`** | `-64` / `-19.6` | Measured across shipped production `.rs` files (excluding `tests/`, `*_tests.rs`, `tests.rs`, `chip-bdd`) |
| **Largest File Overall** | **`3,553`** (`gui_domain_mig.rs`) | **`-2,005`** (`-36.1%`) | **`-2,005`** (`-36.1%`) | `crates/chip-bdd/src/steps/gui_domain_mig.rs` (largest traditional test file: `project_integration.rs` at `2,932` LOC) |

> **Methodology note:** Extracted deterministically across all `353` first-parent commits (`6441f7e → f8fbd43`) using a stateful Rust/WGSL comment+string lexer and brace-matched inline `#[cfg(test)]` scanner. Note that `4762a0c` (last progression snapshot) and `v0.29.1` (`d9b91c8`) share identical Rust telemetry (`297,496` SLOC, `3,008` max prod LOC, `5,558` max BDD LOC, `5.15` avg Cx/fn), so `Δ vs v0.29.1` cleanly isolates the 9-commit Sawtooth Wave #3 Refactor plus the `epaint` `TexturesDelta` test fix (`32e62fb`). Combined Rust verification SLOC (`58,162` unit/integration + `49,283` `chip-bdd` = **`107,445`**, **`36.2%`** of all Rust SLOC) — or **`108,511` SLOC** including Gherkin `.feature` files — guards `189,575` SLOC of shipped non-test Rust code (a **`0.57:1`** verification-to-production ratio).

---

## 2. Progression Over Time

### Daily Velocity & Quality Trajectory (Nov 17 – Dec 2, 2026)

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
| 2026-11-30 | 29 | +54,032 | 281,838 | +5 (`105`) | 602 | 161 | 19.2% | 35.9% | 5.15 | 2,535 | 1,569 |
| **2026-12-01** | **17** | **+15,658** | **297,496** | **+5 (`110`)** | **634** | **165** | **19.6%** | **36.1%** | **5.15** | **3,008** | **1,655** |
| **2026-12-02** | **11** | **-476** | **297,020** | **+0 (`110`)** | **639** | **165** | **19.6%** | **36.2%** | **5.05** | **2,130** | **1,569** |

### 19-Crate Architecture Breakdown at `v0.29.1 + refactor` (`f8fbd43`)

| Crate | `f8fbd43` SLOC | Share | `Δ` vs `v0.29.1` | `Δ` vs `v0.28.1` | Primary Change (`v0.28.1 → f8fbd43`) |
|---|---:|---:|---:|---:|---|
| **`chip-gui`** | **76,860** | **25.9%** | **`-52`** | `+3,335` | Unified `headless_api.rs` (`2,535`) + `headless_fixture_plate.rs` (`349`) → 9 submodules (max `669` LOC), shared `normalize_project_paths_for_save` in `loader/mod.rs`, `epaint` `TexturesDelta` drop fix (`32e62fb`); Ph 29 plate editor/gizmos |
| `chip-cam` | 51,770 | 17.4% | ±0 | `+2,616` | M106–M107 modular fixture plates, SMW Carvera Air staggered grid, Probed-Pin WCS, StockTop clamp Z seating (`4762a0c`) |
| **`chip-bdd`** | **49,283** | **16.6%** | **`+97`** | `+2,125` | Split `driver/cli.rs` (`4,511` → 7 modules, max `831`) + shared `TempWorkspacePool`; added zero-dead-code `steps/common.rs` (`1,101` LOC); split 4 `>4k` step monoliths → 33 submodules (`≤1,180` LOC); `479/479` (`0` NYS) |
| `chip-project` | 22,017 | 7.4% | ±0 | `+3,984` | **#4 crate:** M108 Dowel Flip Wizard (`wizards/fixture_plate{,_grid,_builders}.rs`), M106–M108 mutations & E2E suites |
| `chip-stock` | 21,337 | 7.2% | ±0 | ±0 | Stable |
| `chip-cli` | 21,185 | 7.1% | ±0 | `+1,628` | M109 fixture-plate CLI parity (`commands/workholding_plate.rs`, probed-pin WCS & StockTop clamp Z flags) |
| **`chip-cad`** | **8,033** | **2.7%** | **`-29`** | `-29` | Split `step_periodic.rs` (`3,008` LOC) → 7 submodules (max `803` LOC) with deduplicated `tessellate_periodic_bucket`, periodic wrap/unwrap math, `UnwrappedChart`, & `wrap_step_data` (`-29` SLOC) |
| `chip-sim` | 7,710 | 2.6% | ±0 | `+6` | Minor `ProbedFixturePin` WCS adapter update (`M107`) |
| `chip-demos` | 7,309 | 2.5% | ±0 | `+99` | M110 26th sample project (`fixture_plate_flip.rs`, `99` LOC) |
| `chip-tools` | 6,549 | 2.2% | ±0 | ±0 | Stable |
| `chip-sketch` | 4,780 | 1.6% | ±0 | ±0 | Stable |
| `chip-machines` | 3,705 | 1.2% | ±0 | ±0 | Stable |
| `chip-post` | 3,548 | 1.2% | ±0 | `+359` | M107 GRBL-safe Setup Sheet & probed dowel-pin WCS offset callout post headers + integration tests |
| `chip-geom2d` | 3,304 | 1.1% | ±0 | ±0 | Stable |
| `chip-math` | 2,420 | 0.8% | ±0 | ±0 | Stable |
| `chip-bvh` | 2,332 | 0.8% | ±0 | ±0 | Stable |
| **`chip-fixtures`** | **2,296** | **0.8%** | **`-492`** | `-492` | Split `step.rs` (`2,157` → `1,668` LOC) → 6 submodules with shared `step/builder.rs` (**`-492` SLOC**, 29/29 STEP outputs byte-for-byte identical) |
| `chip-cl` | 1,366 | 0.5% | ±0 | ±0 | Stable |
| `chip-mesh-io` | 1,216 | 0.4% | ±0 | ±0 | Stable |

### Sawtooth Wave #3 Decomposition Audit (`572d027..f8fbd43`)

| Commit | Target Monolith(s) | Before LOC | After Decomposition | Max Submodule | Reuse & Structural Wins |
|---|---|---:|---|---:|---|
| `572d027` | `chip-cad/src/step_periodic.rs` | `3,008` | **7** submodules (`step_periodic/{mod,placement,edge_trim,periodic_surface,unwrap_chart,unwrap_types,tests}.rs`) | `803` | Deduplicated `tessellate_periodic_bucket`, periodic wrap/unwrap math, `UnwrappedChart`, & `wrap_step_data` (`-29` SLOC) |
| `e9891fb` | `chip-fixtures/src/step.rs` | `2,157` | **6** submodules (`step/{mod,builder,prismatic,periodic_helical,specialty,tutorials}.rs`, `1,668` total) | `519` | Shared `step/builder.rs` cut **`-489` physical / `-492` SLOC** (`-22.7%`); **29/29** STEP outputs byte-for-byte identical |
| `17516a2` | `headless_api.rs` (`2,535`) + `headless_fixture_plate.rs` (`349`) | `2,884` | **9** unified domain submodules (`headless_api/{mod,io,pipeline,setup_sketch,profiles_tools,workholding,fixture_plate,analysis,tests}.rs`) | `669` | Shared `normalize_project_paths_for_save` in `loader/mod.rs`, `mutate_setup_with_undo`, `poll_until_settled`, cache invalidators, & wizard harness (`-52` SLOC) |
| `19a47de` + `f8fbd43` | *(New shared BDD helper crate layer)* | — | `chip-bdd/src/steps/common.rs` (`1,101` LOC; zero `dead_code` allows) | `1,101` | Shared `ToolBuilder`, binary STL/box/STEP encoders, polylines/sketches, ZIP/CRC-32, world/driver/toolpath helpers |
| `c8cd664` | `chip-bdd/src/driver/cli.rs` | `4,511` | **7** noun-family submodules (`driver/cli/{mod,json_dto,analysis_guards,workholding,cam_ops,cad_vector,sim_post_bundle}.rs`) | `831` | Extracted shared `TempWorkspacePool` reused across both `CliDriver` and `GuiDriver` |
| `0073dd8` | `chip-bdd/src/steps/cam_bounds_mig.rs` | `4,669` | **9** domain submodules (`cam_bounds_mig/{mod,state,geometry,bounds_25d,bounds_3d_regions,bounds_3d_silhouette,overhang_clearance,undercut_thread_sim,verify}.rs`) | `1,006` | Adopted `steps::common` helpers (`-129` physical LOC) |
| `40ec017` | `chip-bdd/src/steps/cam_3d.rs` | `4,234` | **8** domain submodules (`cam_3d/{mod,state,geometry,surfacing,rotary,deburr_undercut,lifecycle_advisor,tests}.rs`) | `1,170` | Adopted `steps::common` helpers (`-138` physical LOC) |
| `c7ea7ff` | `chip-bdd/src/steps/rotary_keepout_mig.rs` | `5,558` | **9** domain submodules (`rotary_keepout_mig/{mod,state,fixtures,keepout_25d_3d,keepout_rotary,reach_advisor,rotary_core,rotary_quality,verify}.rs`) | `1,180` | Adopted `steps::common` helpers (`-308` physical LOC; former #1 repo monolith eliminated!) |
| `d0d8a8c` | `chip-bdd/src/steps/cam_2d.rs` | `4,515` | **7** domain submodules (`cam_2d/{mod,state,facing_and_pocket,tools_and_fusion,chamfer_and_vcarve,drilling_and_thread,tests}.rs`) | `1,138` | Adopted `steps::common` helpers (`-161` physical LOC) |

#### Top 10 Shipped Production `.rs` Files (All Below `2,500` Ceiling!)

| Rank | File | Physical LOC | SLOC | Fns | Status vs `2,500` Ceiling |
|---:|---|---:|---:|---:|---|
| 1 | `crates/chip-gui/src/viewport/sim_gpu_render/render_handle.rs` | **2,130** | 1,911 | 38 | Below ceiling (`-370` margin; #1 shipped file after Sawtooth #3) |
| 2 | `crates/chip-gui/src/panels/tool_library/mod.rs` | **2,110** | 1,979 | 13 | Below ceiling (`-390` margin) |
| 3 | `crates/chip-tools/src/envelope.rs` | **2,077** | 1,894 | 47 | Below ceiling (`-423` margin) |
| 4 | `crates/chip-cli/src/commands/tools.rs` | **2,057** | 1,826 | 29 | Below ceiling (`-443` margin; watch if Phase 30 expands) |
| 5 | `crates/chip-cli/src/commands/sketch.rs` | **2,050** | 1,794 | 24 | Below ceiling (`-450` margin; watch if Phase 30 expands) |
| 6 | `crates/chip-gui/src/app/mod.rs` | **1,919** | 1,732 | 84 | Healthy (`-581` margin; `-1` LOC from `headless_fixture_plate` cleanup) |
| 7 | `crates/chip-cli/src/commands/setup.rs` | **1,836** | 1,650 | 19 | Healthy (`-664` margin) |
| 8 | `crates/chip-demos/src/milling_2d.rs` | **1,831** | 1,654 | 8 | Healthy (`-669` margin) |
| 9 | `crates/chip-stock/src/gpu/tridexel.rs` | **1,814** | 1,682 | 31 | Healthy (`-686` margin) |
| 10 | `crates/chip-gui/src/panels/setup_inspector/mod.rs` | **1,799** | 1,702 | 25 | Healthy (`-701` margin; `+2` SLOC `TexturesDelta` drop fix) |

#### Top 5 Traditional Integration / Unit Test Files & Top 5 `chip-bdd` Harness Files

| Category | Rank | File | Physical LOC | SLOC | Notes |
|---|---:|---|---:|---:|---|
| **Rust Tests** | 1 | `crates/chip-project/tests/project_integration.rs` | **2,932** | 2,659 | `25` tests — largest traditional test file |
| **Rust Tests** | 2 | `crates/chip-stock/tests/gpu_parity.rs` | **2,749** | 2,491 | `16` tests — CPU/GPU heightmap & Tri-Dexel parity |
| **Rust Tests** | 3 | `crates/chip-sim/tests/driver_tests.rs` | **2,639** | 2,456 | `15` tests — simulation driver invariants |
| **Rust Tests** | 4 | `crates/chip-gui/src/panels/operation_inspector/tests.rs` | **2,363** | 2,207 | `9` tests — inspector UI state coverage |
| **Rust Tests** | 5 | `crates/chip-gui/src/viewport/pipeline_tests.rs` | **2,334** | 2,110 | `17` tests — viewport rendering & Phase 29 plate/datum gizmo tests |
| **`chip-bdd`** | 1 | `crates/chip-bdd/src/steps/gui_domain_mig.rs` | **3,553** | 3,233 | `77` fns — largest file overall (down `-2,005` / `-36.1%` from `rotary_keepout_mig.rs` `5,558`; wave-2 split candidate #1) |
| **`chip-bdd`** | 2 | `crates/chip-bdd/src/steps/setups_ext.rs` | **2,563** | 2,332 | `65` fns — only other `chip-bdd` file above `2,500` LOC (wave-2 split candidate #2) |
| **`chip-bdd`** | 3 | `crates/chip-bdd/src/steps/cam.rs` | **2,100** | 1,885 | `35` fns — below `2,500` LOC |
| **`chip-bdd`** | 4 | `crates/chip-bdd/src/steps/gui_ext.rs` | **1,995** | 1,782 | `37` fns — below `2,000` LOC |
| **`chip-bdd`** | 5 | `crates/chip-bdd/src/steps/sketches.rs` | **1,950** | 1,762 | `50` fns — below `2,000` LOC *(followed by `driver/in_process.rs` `1,946` & `steps/post_ext.rs` `1,850`)* |

---

## 3. Key Engineering Conclusions (`4762a0c` → `f8fbd43` · `v0.29.1` + Sawtooth Wave #3)

### 1. Third Sawtooth Refactor Restored `< 2,500` Production Ceiling (`3,008 → 2,130`, `-29.2%`)
Following M51 (`4,305 → 2,078`) and M97–M100 (`4,399 → 2,157`), **Sawtooth Wave #3 (`572d027..f8fbd43`)** cleanly eliminated every remaining shipped production monolith:
- **`step_periodic.rs` (`3,008` → 7 files, max `803`)**, **`headless_api.rs` + `headless_fixture_plate.rs` (`2,535 + 349` → 9 unified domain files, max `669`)**, and **`chip-fixtures/src/step.rs` (`2,157 → 1,668` across 6 files, `-489` LOC)** brought `max_file_loc` down **`-878` LOC (`-29.2%`)** to **`2,130`** (`render_handle.rs`) — **`-51.6%` below the historical peak (`4,399`)** and **`-370` LOC below the `2,500` ceiling**.
- Distribution-wide health improved across the board: **P95 shipped prod file** fell `1,655 → 1,569` (`-86` LOC) and **Avg shipped prod file** fell `670.9 → 637.0` (`-33.9` LOC).

### 2. Net SLOC Shrinkage (`-476`) & Lowest Complexity Since Milestone 61 (`avg_fn_cx = 5.05`)
Rather than merely moving lines across files, Sawtooth Wave #3 extracted real reusable abstractions (`step/builder.rs`, `normalize_project_paths_for_save`, `mutate_setup_with_undo`, `poll_until_settled`, `TempWorkspacePool`, and zero-dead-code `steps/common.rs`):
- Total Rust SLOC **shrank by `-476` SLOC** (`297,496 → 297,020`) — with `chip-fixtures` alone shedding **`-492` SLOC** while preserving **29/29 byte-for-byte identical STEP outputs**!
- Total cyclomatic complexity fell `-60` (`30,863 → 30,803`) while function count rose `+117` (`5,988 → 6,105`), driving **`avg_fn_cx` down `-0.10` (`5.15 → 5.05`)** — the lowest complexity per function since **Milestone 61 (Nov 22, 199 commits ago)** — and trimming `avg_fn_len` from `49.7 → 48.7` SLOC/fn.

### 3. `chip-bdd` Monoliths Tamed (`5,558 → 3,553`, `-36.1%`) at Unbroken `479/479` Parity
- Splitting `driver/cli.rs` (`4,511` → 7 noun-family submodules, max `831`) and all four `>4k` step files (`rotary_keepout_mig.rs` `5,558`, `cam_bounds_mig.rs` `4,669`, `cam_2d.rs` `4,515`, `cam_3d.rs` `4,234` → 33 domain submodules, max `1,180`) slashed the largest file in the entire repository by **`-2,005` LOC (`-36.1%`)**.
- All **3 drivers** remain at **`479/479` (`0` NYS)** (`165/165` in-process, `150/150` CLI, `164/164` GUI), with `+5` new unit/meta tests bringing total distinct tests to **`804`** (`639` `#[test]` + `165` compiled BDD scenarios) and Rust verification share to **`36.2%`** (`108,511` total verification SLOC including `.feature` specs, a **`0.57:1`** verification-to-production ratio).

### 4. `v0.29.1` Release Polish & Release Automation (`a6cfb91..32e62fb`)
Between `4762a0c` and the refactor wave, ChipCutter shipped its **39th tagged release (`v0.29.1`, `d9b91c8`)**:
- **`a8de248`**: Switched application, packaging (Linux hicolor/SVG, Windows `.ico`, macOS/docs), and website icons to the **cyan-emerald fluted endmill badge**.
- **`cd643bf`**: Automated AppStream release highlights in GitHub Release notes via `scripts/extract_release_notes.py` and `.github/workflows/release.yml`.
- **`32e62fb`**: Fixed debug-only `epaint` `TexturesDelta` drop assertions in `setup_inspector` tests so debug test runs stay clean alongside release runs.

---

## 4. Prior (`v0.29.0+` / `4762a0c`) Recommendations — Status Scorecard

| # | `4762a0c` Recommendation | Status | Exact Before → After Evidence (`4762a0c → f8fbd43`) |
|---:|---|---|---|
| **1** | **Execute pre-Phase-30 sawtooth micro-refactor to restore `< 2,500` LOC production ceiling** (`step_periodic.rs`, `headless_api.rs`, `chip-fixtures/src/step.rs`) | **Completed** | `step_periodic.rs` (`3,008`) → **7** submodules (max `803`, `572d027`); `chip-fixtures/src/step.rs` (`2,157`) → **6** submodules (`1,668` LOC / **`-489` LOC** via shared `step/builder.rs`, 29/29 byte-identical, `e9891fb`); `headless_api.rs` (`2,535`) + `headless_fixture_plate.rs` (`349`) → **9** unified domain submodules (max `669`, `17516a2`). **Max shipped prod file dropped `3,008 → 2,130` (`-29.2%`), P95 `1,655 → 1,569`, Avg `670.9 → 637.0` — 0 production files exceed `2,500` LOC!** |
| **2** | **Split `chip-bdd/src/driver/cli.rs` (`4,511`) and top `>4k` BDD step monoliths by domain** | **Completed** | `driver/cli.rs` (`4,511`) → **7** noun-family submodules (max `831`) + shared `TempWorkspacePool` (`c8cd664`); added zero-dead-code `steps/common.rs` (`1,101` LOC, `19a47de` + `f8fbd43`); split `rotary_keepout_mig.rs` (`5,558` → 9), `cam_bounds_mig.rs` (`4,669` → 9), `cam_2d.rs` (`4,515` → 7), and `cam_3d.rs` (`4,234` → 8) onto `steps::common` (`0073dd8`, `40ec017`, `c7ea7ff`, `d0d8a8c`). **Max BDD file dropped `5,558 → 3,553` (`-36.1%`) with `479/479` (`0` NYS) parity intact!** |
| **3** | **Institutionalize `< 1,000`-LOC module & concurrent 3-driver parity template for Phase 30** | **Active Standard** | Reinforced across all 9 refactor commits (`steps::common`, `step::builder`, `TempWorkspacePool`, `normalize_project_paths_for_save`), cutting `avg_fn_cx` to **`5.05`** (lowest since M61) while preserving `479/479` (`0` NYS) 3-driver parity. |
| **4** | **Ship the multi-CAD STEP regression corpus alongside the `step_periodic.rs` split** | **Queued for Phase 30** | `chip-cad/src/step_periodic/` is now cleanly modularized (`7` files, max `803` LOC), providing a clean foundation for the multi-CAD STEP corpus in Phase 30. |
| **5** | **Parallelize 3-driver `bdd-report` CI & add offscreen `wgpu` viewport golden-frame checks** | **Queued for Phase 30** | Extracting shared `TempWorkspacePool` and modularizing `driver/cli/` cleared key prerequisites for parallelizing independent `CliDriver`/`GuiDriver` runs (`479` executions; `1,437` at `CHIP_BDD_SEEDS=3`). |

---

## 5. New Recommendations & Watch-Items Going Into Phase 30 (`v0.29.1+` / `f8fbd43`)

1. **Complete Wave-2 `chip-bdd` cleanup on the final two `> 2,500`-LOC harness files:**
   - Only `crates/chip-bdd/src/steps/gui_domain_mig.rs` (`3,553` LOC) and `crates/chip-bdd/src/steps/setups_ext.rs` (`2,563` LOC) remain above `2,500` LOC in `chip-bdd`. Splitting them onto `steps::common` will bring **every shipped production and BDD file in the repository below `2,500` LOC**.
2. **Guard the five `2,050–2,130`-LOC shipped production files against creeping past `2,500`:**
   - All 18 shipped crates now sit at or below `2,130` LOC (`render_handle.rs` `2,130`, `tool_library/mod.rs` `2,110`, `envelope.rs` `2,077`, `commands/tools.rs` `2,057`, `commands/sketch.rs` `2,050`). If Phase 30 adds features to any of these five files, split them proactively before they cross `2,300` LOC.
3. **Build the multi-CAD STEP torture & regression corpus on the new `step_periodic/` architecture:**
   - Leverage the decoupled `step_periodic/{placement,edge_trim,periodic_surface,unwrap_chart,unwrap_types,tests}.rs` modules to add a compact synthetic + sanitized STEP CI corpus covering Alibre, FreeCAD, Fusion 360, SolidWorks, and Onshape quirks (`-X` placements, closed B-spline seams, non-planar periodic bores/cutouts, sliver faces, multi-body assemblies).
4. **Parallelize 3-driver `bdd-report` CI & add offscreen `wgpu` viewport golden-frame checks:**
   - Use the newly extracted `TempWorkspacePool` and modular `driver/cli/` layout to parallelize independent `CliDriver` and headless `GuiDriver` scenarios across `479` executions (`1,437` under `CHIP_BDD_SEEDS=3`), and add lightweight offscreen `wgpu` golden-frame checks covering 3D viewport overlays (plate hole grids, gold datum crosshair, StockTop clamp seating).
5. **Preserve the shared-helper & `< 1k`-LOC module discipline to keep `avg_fn_cx ≤ 5.10`:**
   - Sawtooth Wave #3 proved that extracting shared builders/helpers (`step::builder`, `steps::common`, `normalize_project_paths_for_save`) reduces total SLOC (`-476`) while lowering complexity (`5.15 → 5.05`). Maintain this standard alongside concurrent 3-driver (`0 NYS`) parity throughout Phase 30.
