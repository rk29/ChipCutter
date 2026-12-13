# ChipCutter Project Progression Analysis (`6441f7e` → `6d84e03` · `v0.42.0`)

> **Companion interactive dashboard:** [progression.html](./progression.html)  
> **Scope analyzed:** All **522** first-parent mainline commits (`6441f7e` → `6d84e03`, covering **Phase 42 (`p42-m1–p42-m6`, `v0.42.0`)**: Multi-Model & Multi-Body STEP Part Placement, Standalone G-Code Backplot & 6-Rule Verification (`chip-gcode`, crate `#21`), and Setup-Scoped Model Inspector Cleanup through tagged **`v0.42.0`** (`6d84e03`) — 9 commits since `v0.41.0` `5b2fb72`, 18 commits since `v0.40.1` `621e2af`), **5,901** unique blobs (`4,537` `.rs`, `51` `.wgsl`, `331` `.feature`, `982` `.md`)  
> **Time span:** **Nov 17, 2026 01:02 UTC → Dec 13, 2026 07:12 UTC** (**26.3 days**)  
> **Delivery milestones:** **171 / 171** milestones (`M1`–`M145` + `p38-m1`–`p38-m5` + `p39-m1`–`p39-m5` + `p40-m1`–`p40-m5` + `p41-m1`–`p41-m5` + `p42-m1`–`p42-m6`), **54** tagged releases (`v0.7.0`–`v0.42.0`: `36` minor, `18` patch), **33** gallery cards (**33** embedded `320×198` JPEG thumbnails, `607.5 KB`; **34** documented / CLI `--sample` slugs), **34** illustrated tutorials (`00`–`33`), **58** MCP tools (`49` core headless + `9` live GUI)

---

## 1. Snapshot Summary at `v0.42.0` (`6d84e03`)

| Metric | `6d84e03` (`v0.42.0`) | `Δ` vs `v0.41.0` (`5b2fb72`) | `Δ` vs `v0.40.1` (`621e2af`) | Notes |
|---|---:|---:|---:|---|
| **Total Rust SLOC** | **`425,483`** | `+24,930` (`+6.2%`) | `+33,341` (`+8.5%`) | `473,083` physical `.rs` lines (`340,953` shipped 20 crates + `84,530` `chip-bdd`); Phase 42 added `+19,460` shipped SLOC (incl. new Layer 4 `chip-gcode` crate `+3,739`) & `+5,470` `chip-bdd` SLOC |
| **Shipped-Crate Rust SLOC** | `340,953` | `+19,460` (`+6.1%`) | `+21,614` (`+6.8%`) | `20` shipped crates; `10 / 20` crates expanded in Phase 42 (`chip-gui` `+5,723`, new `chip-gcode` `+3,739`, `chip-project` `+3,250`, `chip-cad` `+2,395`, `chip-cli` `+1,776`, `chip-mcp` `+1,311`, `chip-sim` `+611`, `chip-cam` `+378`, `chip-stock` `+277` — of which `+4,357` is new unit/integration tests and `+15,103` is shipped production SLOC) |
| **BDD Harness (`chip-bdd`) SLOC** | `84,530` | `+5,470` (`+6.9%`) | `+11,727` (`+16.1%`) | Added modular `steps/gui/model_inspector_scope.rs`, `steps/cad/multi_body_step.rs`, `steps/setups/multi_model.rs`, `steps/simulation/standalone_backplot.rs`, & `p42_negative_tests.rs` across all 3 drivers |
| **WGSL Shader SLOC** | `7,005` | `+47` (`+0.7%`) | `+47` (`+0.7%`) | Across `7` `.wgsl` compute & render shaders — extended `bvh_distance.wgsl` with signed nonzero winding-number multi-body target distance while keeping the **WebGPU `8/8` storage-buffer ceiling & Windows DX12/FXC hardening intact** |
| **Gherkin `.feature` Specs** | `2,312` SLOC | **`+132`** (`+6.1%`) | **`+358`** (`+18.3%`) | **`83`** `.feature` files (`+4`) · **`240`** active scenarios (`+18`), **`0` `@ignore`**, `0` `@disabled` (`6.90` avg steps/scenario) |
| **Docs & Specs Lines** | `28,378` | `+1,070` (`+3.9%`) | `+1,530` (`+5.7%`) | Non-empty Markdown lines across `docs/`, `skills/`, `specs/`, `plans/`, `behavior/`, `BACKLOG.md`, `PLANNING.md`, & root docs |
| **Source Files** | `704` | **`+33`** (`+4.9%`) | **`+41`** (`+6.2%`) | `697` `.rs` + `7` `.wgsl` (plus `83` `.feature` = `787` code/spec files) |
| **Workspace Crates** | `21` | **`+1`** | **`+1`** | `4` (M1) → `10` (M7) → `13` (M50) → `18` (`v0.27.x`) → `19` (`chip-bdd`) → `20` (`chip-mcp`) → **`21`** (`chip-gcode`, zero new external dependencies); **`0` `cargo deny` errors** (default + `flatpak-portal`) |
| **Design Surface** | `10` traits · `1,734` types · `9,300` fns | `±0` · `+104` · `+487` | `±0` · `+117` · `+664` | Multi-model `SetupPartPlacement`, STEP assembly `CadDocument::compose`, `chip-gcode` RS274NGC lexer/parser/modal/cycles/backplot engine, & 3D part gizmo; average function length **`45.8` SLOC/fn** |
| **Automated Tests** | `1,026` `#[test]` + `240` BDD scenarios | **`+52`** / **`+18`** | **`+84`** / **`+38`** | Crossed **1,000 `#[test]` functions** — **`1,266`** distinct tests (`877` shipped `#[test]` + `149` `chip-bdd` meta-tests + `240` BDD scenarios; `+12` Python progression parity unit tests in `scripts/tests/`); `docs_samples_parity` **`8/8`** |
| **3-Driver BDD Parity** | **`687 / 687`** (`0` NYS · `0` `@ignore`) | **`+51` runs** | **`+110` runs** | `240/240` in-process · `208/208` CLI (`32` `@gui`/desktop N/A) · `239/239` GUI (`1` CLI-only N/A); enforced in `--release` CI/release gate with `--fail-on-unsupported --fail-on-ignored` |
| **BDD Step Reuse (Template-Aware)** | **`120 / 520` (`23.08%`)** · `1,655` steps · **`3.18×`** | `+3` reused (`-2.7 pp` · `-0.27×`) | `+4` reused (`-4.2 pp` · `-0.07×`) | **`69`** parameterized templates (**`81`** global `kebab-case` `StepParam` enums / **`435`** variants, `0` unused bindings/variants) match **`942`** invocations (`56.9%`); **`1,255 / 1,655` (`75.8%`)** of all invocations reuse canonical steps (Rust↔Python parity verified); `+64` new domain-specific multi-model/backplot single-use steps across `4` brand-new subsystems drove the dilution |
| **BDD Behavioral Coverage** | **`83` features · `240` scen · `0.96`/kLOC** | **`+4`** · **`+18`** · **`+0.01`/kLOC** | **`+9`** · **`+38`** · **`+0.09`/kLOC** | `2.89` scen/feature · `6.90` steps/scen across `9` functional areas (`cam` `43.3%`, `setups` `16.7%`, `gui` `12.1%`, `simulation` `7.9%`, `cad` `7.5%`, `post` `4.2%`, `sketches` `3.8%`, `project` `3.3%`, `automation` `1.2%`) |
| **Verification SLOC** | `178,939` (`41.5%` of Rust) | **`+9,959`** (`-0.1 pp`) | **`+17,965`** (`+0.9 pp`) | `92,097` unit/integration test SLOC (`21.6%`, `+4,357`) + `84,530` `chip-bdd` (`+5,470`) + `2,312` `.feature` (`+132`) — **`0.72:1`** verification-to-production ratio (`248,856` prod SLOC) |
| **Cyclomatic Complexity** | `44,355` total · **`4.77`** avg/fn | `+2,683` · **`+0.04`** | `+3,645` · **`+0.06`** | Nudged `+0.02` above the `4.75` watch threshold (**`4.77`**) due to RS274NGC G-code modal/cycle parsing and multi-body STEP assembly dispatch — flagged for Phase 43 hygiene |
| **Max Prod File LOC (shipped)** | **`2,424`** (`app/mod.rs`) | `+19` | `+54` | **`-44.9%` below historical peak (`4,399`)**; **`0` shipped files exceed `2,500` LOC** (`app/mod.rs` `2,424` LOC / `-76` margin, `pocket2d.rs` `2,405` LOC / `-95` margin, `envelope.rs` `2,370` LOC / `-130` margin) |
| **P95 / Avg Prod File LOC** | **`1,754`** / **`682.9`** | `+72` / `+13.5` | `+72` / `+17.3` | Zero files `> 2,500` LOC after `p42-m6` split `driver_tests.rs` & `operation_inspector/tests.rs`; `app/mod.rs` (`2,424` LOC) joins `pocket2d.rs` (`2,405`) & `envelope.rs` (`2,370`) on the pre-touch split watchlist |
| **Max `chip-bdd` File LOC** | **`2,049`** (`chip-bdd/src/tests.rs`) | `+5` | `+5` | **`0` `chip-bdd` files exceed `2,500` LOC** across `164` harness `.rs` files (`451` LOC headroom) |
| **Largest File Overall** | **`2,936`** (`project_integration.rs`) | **`±0`** | **`±0`** | Traditional integration test file (`crates/chip-project/tests/project_integration.rs`, `25` tests) |
| **LLM Token Usage** | **`5.93B`** @HEAD · **`5.93B`** ledger · **`96.0%`** hit | `+215.8M` (`+1.17M` out) | `+311.2M` (`+1.69M` out) | `26,264` calls through `6d84e03` (`38.44M` out, `5.66B` cache read, `233.8M` in); full aggregate ledger ([`token-usage.json`](./token-usage.json)) reaches **`5.93B`** total / **`38.46M`** out (`26,295` calls, **`90.4` out tok/SLOC**, **`-2.6` vs `v0.41.0`**) across `24` active UTC days |

> **Methodology note:** Extracted deterministically across all `522` first-parent commits (`6441f7e → 6d84e03`) via [`scripts/update_progression.py`](../scripts/update_progression.py) using the same stateful Rust/WGSL comment+string lexer, brace-matched inline `#[cfg(test)] mod` scanner, template-aware BDD step canonicalization matching `chip-bdd`'s `StepRegistry` (`--check-step-stats-parity` passes 100% against `bdd-report --step-stats --json`), and per-area BDD behavioral coverage extraction (`behavior/<area>/*.feature`). `Δ vs v0.41.0` (`5b2fb72`) isolates the `9` commits of **Phase 42 (`v0.42.0`)** (`ef38687..6d84e03`: `v0.41.0` progression sync `ef38687`, Phase 42 planning baseline + 18 incoming `@ignore` scenarios `b585592`, Model Properties global scope + legacy pose migration relocation `p42-m1` `1623b2c`, standalone `chip-gcode` parser & Tri-Dexel 6-rule backplot engine `p42-m4` `3441050`, standalone backplot GUI/CLI/MCP/BDD `p42-m5` `0edb4f0`, multi-model & multi-body STEP core/persistence/sim `p42-m2` `d9ae503`, multi-model GUI/CLI/MCP/BDD + 3D part gizmo `p42-m3` `bb27162a`, Phase 42 spec sync & test-file splits `p42-m6` `752e8fc`, and version bump `6d84e03`). Combined Rust verification SLOC (`92,097` unit/integration + `84,530` `chip-bdd` = **`176,627`**, **`41.5%`** of all Rust SLOC) — or **`178,939` SLOC** including Gherkin `.feature` files — guards `248,856` SLOC of shipped non-test Rust code (preserving the **`0.72:1`** verification-to-production ratio).

---

## 2. Progression Over Time

### Daily Velocity & Quality Trajectory (Nov 17 – Dec 13, 2026)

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
| 2026-12-01 | 17 | +15,658 | 297,496 | +5 (`110`) | 634 | 165 | 19.6% | 36.1% | 5.15 | 3,008 | 1,655 |
| 2026-12-02 | 26 | +6,235 | 303,731 | +9 (`119`) | 682 | 165 | 20.4% | 36.7% | 5.00 | 2,305 | 1,650 |
| 2026-12-03 | 5 | +900 | 304,631 | +0 (`119`) | 685 | 165 | 20.5% | 36.6% | 5.00 | 2,305 | 1,647 |
| 2026-12-04 | 8 | +7,129 | 311,760 | +4 (`123`) | 708 | 169 | 20.9% | 37.2% | 5.03 | 2,511 | 1,720 |
| 2026-12-05 | 27 | +25,591 | 337,351 | +12 (`135`) | 787 | 176 | 21.9% | 38.1% | 5.03 | 3,039 | 1,825 |
| 2026-12-06 | 56 | +34,719 | 372,070 | +10 (`145`) | 866 | 190 | 22.1% | 38.5% | 4.83 | 2,219 | 1,673 |
| 2026-12-07 | 17 | +10,057 | 382,127 | +5 (`150`) | 899 | 198 | 22.3% | 39.1% | 4.74 | 2,370 | 1,676 |
| 2026-12-08 | 17 | +8,958 | 391,085 | +10 (`160`) | 939 | 202 | 21.9% | 40.5% | 4.71 | 2,370 | 1,676 |
| 2026-12-09 | 16 | +9,468 | 400,553 | +5 (`165`) | 974 | 222 | 21.9% | 41.6% | 4.73 | 2,405 | 1,682 |
| **2026-12-13** | **8** | **+24,930** | **425,483** | **+6 (`171`)** | **1,026** | **240** | **21.6%** | **41.5%** | **4.77** | **2,424** | **1,754** |

### 21-Crate Architecture Breakdown at `v0.42.0` (`6d84e03`)

| Crate | `6d84e03` SLOC | Share | `Δ` vs `5b2fb72` (`v0.41.0`) | Primary Change in `v0.42.0` (`ef38687 → 6d84e03`) |
|---|---:|---:|---:|---|
| **`chip-gui`** | **104,751** | **24.6%** | **`+5,723`** | Scoped `model_inspector.rs` globally & moved legacy pose banner to `setup_inspector/wcs_tab.rs` (`p42-m1`); added `WorkspaceMode::GCodeBackplot`, `app/backplot.rs`, & `panels/backplot_inspector.rs` (`p42-m5`); added `part_placements_card.rs` & interactive 3D Translate/Rotate gizmo `viewport/gizmos/part_transform.rs` (`p42-m3`); split `operation_inspector/tests.rs` (`p42-m6`) |
| **`chip-bdd`** | **84,530** | **19.9%** | **`+5,470`** | Added `18` Active scenarios (`687/687` 3-driver parity, `0` NYS, `0` `@ignore`) across `steps/gui/model_inspector_scope.rs`, `steps/cad/multi_body_step.rs`, `steps/setups/multi_model.rs`, `steps/simulation/standalone_backplot.rs`, `builders/geometry.rs`, & `p42_negative_tests.rs` (`+6` meta-tests → `149`) |
| **`chip-cam`** | **64,138** | **15.1%** | **`+378`** | Multi-model `SetupPartPlacement` union stock, per-part `selection/brep.rs`, reach analysis updates, & `tests/multimodel_setup_tests.rs` (`+281` LOC) |
| **`chip-cli`** | **30,105** | **7.1%** | **`+1,776`** | Added `verify-gcode` subcommand (`commands/verify_gcode.rs`, `tests/verify_gcode_cli.rs`), multi-model `project`/`setup`/`inspect` part placement commands, & regenerated 130-node CLI docs (`26` top-level commands) |
| **`chip-project`** | **27,976** | **6.6%** | **`+3,250`** | Added standalone G-code backplot orchestration (`src/backplot.rs`, `tests/backplot_verification.rs`) and multi-model project persistence, validation, carryover divergence checks, & `tests/multimodel_project_tests.rs` |
| **`chip-stock`** | **23,673** | **5.6%** | **`+277`** | Signed nonzero winding-number multi-body target distance in CPU `tridexel/grid.rs` & GPU `bvh.rs` / `bvh_distance.wgsl` (`+47` WGSL SLOC) + `tests/multibody_union_tests.rs` |
| **`chip-cad`** | **15,597** | **3.7%** | **`+2,395`** | AP203/AP214/AP242 STEP `NAUO`/`ITEM_DEFINED_TRANSFORMATION` assembly parser (`step_assembly.rs`), multi-model `CadDocument::compose` (`compose.rs`), & `tests/multimodel_assembly_tests.rs` |
| **`chip-mcp`** | **13,359** | **3.1%** | **`+1,311`** | Added `backplot_gcode` + live GUI backplot & multi-model part-placement tools (`executor/backplot.rs`, `project_cad.rs`, `setups_workholding.rs`), expanding MCP catalog from `53` → **`58` tools** (`49` core + `9` live GUI) |
| **`chip-sim`** | **11,733** | **2.8%** | **`+611`** | Added per-part `SimDiagnostic.part_name` & `source_line`/`source_gcode` backplot attribution, `tests/multibody_gouge_tests.rs`, & split `tests/driver_tests.rs` into `driver_tridexel_gpu_tests.rs` (`p42-m6`) |
| `chip-demos` | 8,884 | 2.1% | `±0` | Stable |
| `chip-tools` | 8,778 | 2.1% | `±0` | Stable |
| `chip-machines` | 5,060 | 1.2% | `±0` | Stable |
| `chip-sketch` | 4,772 | 1.1% | `±0` | Stable |
| `chip-post` | 3,900 | 0.9% | `±0` | Stable (validated via `chip-gcode` round-trip post verification tests) |
| **`chip-gcode`** *(NEW `#21`)* | **3,739** | **0.9%** | **`+3,739`** | **New UI-agnostic Layer 4 crate** (`p42-m4` `3441050`, `0` new external deps): RS274NGC/GRBL/grblHAL/Carvera/LinuxCNC/Fanuc/Haas lexer, modal parser, planar/helical `G2`/`G3` arcs, `G81`/`G82`/`G83`/`G73` canned cycles, 4-axis rotary `G93`/`G94`, `T# M6` sectioning, ChipCutter & Fusion 360 header extractors, & round-trip post tests |
| `chip-geom2d` | 3,347 | 0.8% | `±0` | Stable |
| `chip-fixtures` | 3,155 | 0.7% | `±0` | Stable |
| `chip-bvh` | 2,790 | 0.7% | `±0` | Stable |
| `chip-math` | 2,506 | 0.6% | `±0` | Stable |
| `chip-cl` | 1,476 | 0.3% | `±0` | Stable |
| `chip-mesh-io` | 1,214 | 0.3% | `±0` | Stable |

### `v0.41.0` → `v0.42.0` Commit-by-Commit Audit (`ef38687..6d84e03`, 9 Commits)

| Commit | Track / MS | Δ Rust SLOC (Phys) | Δ `.rs` Files | Δ `#[test]` (Test SLOC) | Δ BDD (`@ignore`) | BDD Reuse (`Unique` · `Ratio`) | Avg Cx/Fn | Max Prod / Max BDD | Key Engineering Changes |
|---|---|---:|---:|---:|---:|---:|---:|---:|---|
| `ef38687` | Prog Docs | `±0` (`±0`) | `±0` | `±0` (`+0`) | `±0` (`0`) | `25.8%` (`453` · `3.45×`) | `4.73` | `2,405` / `2,044` | Updated progression dashboard, aggregate token ledger, & analysis for `v0.41.0` |
| `b585592` | Ph 42 Plan | `±0` (`±0`) | `±0` | `±0` (`+0`) | `±0` (`18`) | `23.0%` (`522` · `3.17×`) | `4.73` | `2,405` / `2,044` | Scheduled Phase 42 (`plans/p042-multimodel-backplot-and-inspector/`, `specs/10-roadmap.md`, `BACKLOG.md`) & authored `18` incoming `@ignore` scenarios across `4` new `.feature` files |
| `1623b2c` | **`p42-m1`** | `+986` (`+1,122`) | `+2` | `+5` (`+321`) | **`+2`** (`16`) | `23.0%` (`522` · `3.17×`) | `4.72` | `2,405` / `2,044` | Scoped `Model Properties` globally, relocated legacy rigid pose migration to `Setup Inspector` WCS tab with atomic Undo, retired dead `PickModelLayFlatFace`, & untagged `2` GUI inspector BDD scenarios |
| `3441050` | **`p42-m4`** | `+6,036` (`+6,690`) | `+11` | `+20` (`+1,635`) | `±0` (`16`) | `23.0%` (`522` · `3.17×`) | `4.74` | `2,405` / `2,048` | Added Layer 4 `chip-gcode` crate (`#21`, `3,739` SLOC, `0` new external deps) & Tri-Dexel 6-rule standalone G-code backplot engine (`chip-project/src/backplot.rs`) with `source_line`/`source_gcode` diagnostics |
| `0edb4f0` | **`p42-m5`** | `+5,747` (`+6,331`) | `+7` | `+9` (`+657`) | **`+7`** (`9`) | `23.0%` (`522` · `3.17×`) | `4.75` | `2,405` / `2,048` | Wired standalone G-code backplot across CLI (`verify-gcode`), MCP (`backplot_gcode`), GUI (`WorkspaceMode::GCodeBackplot`, `backplot_inspector.rs`), & untagged `7` backplot BDD scenarios |
| `d9ae503` | **`p42-m2`** | `+4,437` (`+5,025`) | `+7` | `+13` (`+1,296`) | `±0` (`9`) | `23.0%` (`522` · `3.17×`) | `4.75` | `2,405` / `2,049` | Added STEP `NAUO`/`ITEM_DEFINED_TRANSFORMATION` assembly parsing (`step_assembly.rs`), `CadDocument::compose`, `SetupPartPlacement` union stock, signed nonzero winding-number Tri-Dexel (`+47` WGSL), & per-part `SimDiagnostic.part_name` |
| `bb27162a` | **`p42-m3`** | `+7,702` (`+8,340`) | `+4` | `+5` (`+428`) | **`+9`** (`0`) | **`23.1%` (`520` · `3.18×`)** | `4.77` | `2,424` / `2,049` | Delivered `part_placements_card.rs`, interactive 3D Translate/Rotate part gizmo (`part_transform.rs`), full CLI/MCP multi-model parity (`58` MCP tools), & untagged final `9` multi-body/multi-model BDD scenarios (`0` `@ignore`) |
| `752e8fc` | **`p42-m6`** | `+22` (`+28`) | `+2` | `±0` (`+20`) | `±0` (`0`) | `23.1%` (`520` · `3.18×`) | `4.77` | `2,424` / `2,049` | Synced `10` subsystem specs, `README.md`, `ARCHITECTURE.md`, `DEVELOPMENT.md`, & split `driver_tests.rs` (`2,684 → 1,285 + 1,418`) and `operation_inspector/tests.rs` (`2,652 → 2,205 + 456`) |
| `6d84e03` | **`v0.42.0`** | `±0` (`±0`) | `±0` | `±0` (`+0`) | `±0` (`0`) | **`23.1%` (`520` · `3.18×`)** | **`4.77`** | **`2,424`** / **`2,049`** | Bumped workspace (all `21` crates)/CLI docs/`21` golden G-code headers/metainfo to `0.42.0` and tagged **`v0.42.0`** (`54`th release; full `fmt`, dual `clippy`, dual `deny`, `chip-cli` golden/parity/verify-gcode tests, & `687/687` 3-driver BDD green) |

#### Top 10 Shipped Production `.rs` Files at `v0.42.0` (`0` Above `2,500` Ceiling!)

| Rank | File | Physical LOC | SLOC | Fns | Inline Test SLOC | Status vs `2,500` Ceiling |
|---:|---|---:|---:|---:|---:|---|
| 1 | `crates/chip-gui/src/app/mod.rs` | **2,424** | 2,183 | 96 | `155` | **Below ceiling (`-76` margin)** — grew `+374` LOC in Phase 42 (`WorkspaceMode::GCodeBackplot` + multi-model/gizmo wiring); **#1 Phase 43 modularization target** |
| 2 | `crates/chip-cam/src/strategies/pocket2d.rs` | **2,405** | 2,218 | 28 | `258` | **Below ceiling (`-95` margin)** — unchanged in `v0.42.0`; top CAM split candidate before next pocket touch |
| 3 | `crates/chip-tools/src/envelope.rs` | **2,370** | 2,162 | 50 | `651` | **Below ceiling (`-130` margin)** — unchanged across `v0.39.0`–`v0.42.0` (`30.1%` inline `mod tests`) |
| 4 | `crates/chip-stock/src/gpu/tridexel.rs` | **2,260** | 2,077 | 37 | `102` | Below ceiling (`-240` margin) — unchanged across `v0.39.0`–`v0.42.0` |
| 5 | `crates/chip-machines/src/builtin_machines/carvera.rs` | **2,219** | 2,143 | 11 | `0` | Below ceiling (`-281` margin) — machine catalog & harmonized tools |
| 6 | `crates/chip-project/src/validation.rs` | **2,199** | 2,034 | 24 | `566` | Below ceiling (`-301` margin) — entered top 10 with multi-model carryover & placement validation (`27.8%` inline `mod tests`) |
| 7 | `crates/chip-gui/src/panels/machine_manager.rs` | **2,193** | 2,062 | 20 | `590` | Below ceiling (`-307` margin; `28.6%` inline `mod tests`) |
| 8 | `crates/chip-gui/src/viewport/sim_gpu_render/render_handle.rs` | **2,136** | 1,917 | 38 | `1,216` | Below ceiling (`-364` margin; `63.4%` inline `mod tests`) |
| 9 | `crates/chip-gui/src/panels/setup_inspector/stock_tab.rs` | **2,133** | 2,051 | 19 | `1,005` | Below ceiling (`-367` margin; `49.0%` inline `mod tests`) |
| 10 | `crates/chip-cli/src/commands/sketch.rs` | **2,051** | 1,795 | 24 | `0` | Below ceiling (`-449` margin; pure-prod CLI sketch commands) |

#### Top 6 Traditional Integration / Unit Test Files & Top 6 `chip-bdd` Harness Files (`0` `chip-bdd` Above `2,500`!)

| Category | Rank | File | Physical LOC | SLOC | Notes |
|---|---:|---|---:|---:|---|
| **Rust Tests** | 1 | `crates/chip-project/tests/project_integration.rs` | **2,936** | 2,663 | `25` tests — largest file overall (unchanged in `v0.42.0`) |
| **Rust Tests** | 2 | `crates/chip-stock/tests/gpu_parity.rs` | **2,881** | 2,610 | `17` tests — CPU/GPU heightmap & Tri-Dexel parity |
| **Rust Tests** | 3 | `crates/chip-cam/tests/strategies_invariants.rs` | **2,660** | 2,468 | `18` tests — 2.5D/3-axis/4th-axis & open-pocket invariants (`driver_tests.rs` & `operation_inspector/tests.rs` split below `2,500` in `p42-m6`!) |
| **Rust Tests** | 4 | `crates/chip-sim/tests/sim_integration.rs` | **2,455** | 2,210 | `18` tests — end-to-end simulation integration & rotary metrology |
| **Rust Tests** | 5 | `crates/chip-gui/src/viewport/pipeline_tests.rs` | **2,386** | 2,156 | `18` tests — viewport rendering & gizmo pipeline tests |
| **Rust Tests** | 6 | `crates/chip-gui/src/panels/setup_inspector/tests.rs` | **2,366** | 2,224 | `12` tests — Setup Inspector WCS/stock/part-placements UI & legacy pose tests |
| **`chip-bdd`** | 1 | `crates/chip-bdd/src/tests.rs` | **2,049** | 1,836 | **Largest `chip-bdd` file (`-451` below `2,500` ceiling!)** (`+5` LOC in `v0.42.0`) |
| **`chip-bdd`** | 2 | `crates/chip-bdd/src/steps/gui/browser_and_undo.rs` | **1,940** | 1,722 | GUI workspace, undo/redo, & multi-agent status bar steps |
| **`chip-bdd`** | 3 | `crates/chip-bdd/src/builders/model_archetypes.rs` | **1,906** | 1,756 | Procedural B-Rep & 3D mold/dome archetypes (`-594` below ceiling) |
| **`chip-bdd`** | 4 | `crates/chip-bdd/src/steps/sketches.rs` | **1,866** | 1,689 | Sketch, vector import, & text step bindings |
| **`chip-bdd`** | 5 | `crates/chip-bdd/src/steps/contextual/passes_rotary.rs` | **1,764** | 1,627 | Contextual operation-pass & rotary modifier step builders (`-736` below ceiling) |
| **`chip-bdd`** | 6 | `crates/chip-bdd/src/builders/geometry.rs` | **1,629** | 1,437 | Multi-body STEP assembly & procedural geometry fixtures (`+418` LOC in Phase 42; `-871` below ceiling) |

---

### BDD Behavioral Coverage & Functional-Area Breakdown (`v0.42.0` `6d84e03`)

Tracked deterministically in [`scripts/update_progression.py`](../scripts/update_progression.py) and [`docs/progression.html`](./progression.html): `83` `.feature` files (`+4`), `240` active scenarios (`+18`, `0` `@ignore`, `0` `@disabled`), `2.89` scenarios/feature, `6.90` steps/scenario, and **`0.96` active scenarios / kLOC** (`+0.01`/kLOC even while adding `+15.1k` shipped production SLOC!) across `248,856` shipped production SLOC:

| Functional Area | `.feature` Files | Active Scenarios | Share | Step Invocations | Avg Steps / Scenario |
|---|---:|---:|---:|---:|---:|
| **`cam`** | `28` | **`104`** | **`43.3%`** | `849` | `8.16` |
| **`setups`** | `14` (`+1`) | **`40`** (`+5`) | **`16.7%`** | `287` | `7.17` |
| **`gui`** | `14` (`+1`) | **`29`** (`+2`) | **`12.1%`** | `180` | `6.21` |
| **`simulation`** | `5` (`+1`) | **`19`** (`+7`) | **`7.9%`** | `120` | `6.32` |
| **`cad`** | `9` (`+1`) | **`18`** (`+4`) | **`7.5%`** | `64` | `3.56` |
| **`post`** | `5` | `10` | `4.2%` | `64` | `6.40` |
| **`sketches`** | `4` | `9` | `3.8%` | `36` | `4.00` |
| **`project`** | `3` | `8` | `3.3%` | `35` | `4.38` |
| **`automation`** | `1` | `3` | `1.2%` | `20` | `6.67` |
| **Total** | **`83`** | **`240`** (`0` `@ignore` · `0` `@disabled`) | **`100.0%`** | **`1,655`** | **`6.90`** |

---

### BDD Code Coverage (Line & Branch — Phase 43 Verified Baseline)

Measured deterministically via [`scripts/bdd_coverage.py`](../scripts/bdd_coverage.py) (`[profile.bdd-coverage]`, `rustc 1.100.1` / `LLVM 23.1.5`, single-binary `bdd-report` with `cfg(test) = false`, zero unit/integration tests executed), persisted in [`docs/bdd-coverage.json`](./bdd-coverage.json) (`schema_version = 1`), and rendered interactively inside [`docs/progression.html`](./progression.html). Sparse profile merging (`llvm-profdata merge -sparse`) and automated per-file/aggregate set-union assertions confirm **zero double-counting** (`set_union_exact_lines = true`, `set_union_exact_branches = true`, `bounds_verified = true`, `overlap_partition_verified = true`) across all `240` Active scenarios (`687/687` executions: `240` `in-process`, `208` `cli`, `239` `gui`):

#### Aggregate Per-Backend & Deduplicated Combined Baseline

| Scope | Metric | Total | `in-process` | `cli` | `gui` | Deduplicated `combined` | Unique (`in-proc` / `cli` / `gui`) | Shared (`2` / `All 3`) |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| **Core Production (`18` crates)** | **Lines** | `180,181` | `83,551` (`46.37%`) | `71,630` (`39.75%`) | `86,366` (`47.93%`) | **`93,053` (`51.64%`)** | `60` / `6,203` / `3,167` | `18,752` / `64,871` |
| **Core Production (`18` crates)** | **Branches** | `37,982` | `13,873` (`36.53%`) | `12,542` (`33.02%`) | `14,211` (`37.42%`) | **`15,210` (`40.05%`)** | `6` / `948` / `368` | `2,360` / `11,528` |
| **All Libraries (`20` crates)** | **Lines** | `189,729` | `85,141` (`44.88%`) | `72,651` (`38.29%`) | `87,959` (`46.36%`) | **`94,646` (`49.88%`)** | `60` / `6,203` / `3,167` | `19,327` / `65,889` |
| **All Libraries (`20` crates)** | **Branches** | `39,140` | `13,982` (`35.72%`) | `12,621` (`32.25%`) | `14,320` (`36.59%`) | **`15,319` (`39.14%`)** | `6` / `948` / `368` | `2,390` / `11,607` |

#### Unique vs. Shared Overlap & Notable Per-Crate Observations
- **Strong Core Cross-Driver Convergence:** In `Core 18`, **`64,871` lines (`69.7%` of covered)** and **`11,528` branches (`75.8%` of covered)** are exercised by **all three** backends simultaneously, while **`18,752` lines / `2,360` branches** are shared by two backends (`18,196` lines / `2,294` branches shared by `in-process + gui` across headless desktop scenarios).
- **Genuine Multi-Driver Lift:** Combining all three drivers lifts `Core 18` line coverage **`+3.71 pp` above `gui` alone** (`47.93% → 51.64%`) and **`+5.27 pp` above `in-process` alone** (`46.37% → 51.64%`):
  - **`cli`-only (`6,203` lines / `948` branches):** Driven primarily by `chip-cli` (`5,610` unique lines / `818` branches), plus `chip-project` (`190` L / `55` B), `chip-cam` (`150` L / `32` B), `chip-sketch` (`58` L / `9` B), `chip-cad` (`54` L / `6` B), and `chip-tools` (`46` L / `16` B) exercising CLI argument parsing, JSON formatting, and on-disk `build`/persistence paths.
  - **`gui`-only (`3,167` lines / `368` branches):** Driven primarily by `chip-gui` (`2,712` unique lines / `279` branches via `ChipCutterApp::new_headless()` and offscreen `wgpu` viewport frames), plus `chip-project` (`270` L / `51` B), `chip-sim` (`90` L / `25` B), and `chip-cam` (`65` L / `8` B).
  - **`in-process`-only (`60` lines / `6` branches):** Confirms that virtually all domain behavior tested in-process is also exercised through real CLI or GUI surfaces (`23` L in `chip-project`, `16` L in `chip-tools`, `11` L in `chip-machines`, `10` L in `chip-cad`).
- **Highest Core Crate Coverage (Combined):** `chip-machines` (`96.37%` L / `50.00%` B), `chip-geom2d` (`84.53%` L / `61.86%` B), `chip-bvh` (`80.90%` L / `61.47%` B), `chip-sim` (`79.49%` L / **`67.59%` B** — highest branch coverage), `chip-post` (`75.87%` L / `62.30%` B), `chip-tools` (`74.50%` L / `45.15%` B), `chip-cl` (`71.84%` L / `48.78%` B), `chip-math` (`71.30%` L / `58.70%` B), `chip-cam` (`70.96%` L / `53.11%` B across `36,848` executable lines), `chip-project` (`70.24%` L / `49.41%` B), `chip-stock` (`64.87%` L / `63.19%` B), and newly added `chip-gcode` (`59.77%` L / `49.17%` B).
- **Highest Headroom for Future BDD Expansion:** `chip-gui` (`31.16%` L / `20.44%` B across `59,714` lines — accounting for `33.1%` of `Core 18` lines), `chip-cli` (`41.36%` L / `30.57%` B), `chip-cad` (`39.56%` L / `23.07%` B), `chip-sketch` (`45.41%` L / `39.12%` B), `chip-mcp` (`25.92%` L / `27.12%` B), and `chip-mesh-io` (`18.52%` L / `13.49%` B), alongside the two built-in sample/fixture crates (`chip-fixtures` `38.10%` L / `49.02%` B; `chip-demos` `9.66%` L / `5.59%` B). Thin binary-only entrypoints not linked by `bdd-report` (`crates/chip-cli/src/main.rs`, `crates/chip-gui/src/main.rs`, `crates/chip-gui/src/linux_gsettings.rs`) are excluded transparently.

---

### BDD Step Reuse Breakdown (Phase 28 Launch → `v0.42.0` `6d84e03`)

Tracked deterministically across every commit in [`scripts/update_progression.py`](../scripts/update_progression.py) and [`docs/progression.html`](./progression.html) by resolving `And`/`But` keywords, prepending `Feature`/`Rule` `Background:` blocks, and canonicalizing invocations against the `StepParam` typed template definitions in `crates/chip-bdd` (verified byte-for-byte against `bdd-report --step-stats --json` via `--check-step-stats-parity`):

#### Historical Step Reuse Trajectory

| Milestone / Commit | Invocations | Canonical Unique Steps | Reused (`> 1×`) | Reuse % | Reuse Ratio | Engineering Context |
|---|---:|---:|---:|---:|---:|---|
| `4f0ef1a` (`#297`, BDD Launch) | `46` | `42` | `2` | `4.8%` | `1.10×` | Initial Option C compile-time Gherkin BDD harness |
| `9cc1c88` (`v0.27.5`, `#310`) | `370` | `318` | `14` | `4.4%` | `1.16×` | Initial Rule 3 scenario sweep across core CAM/CAD/Sim domains |
| `e99a012` (`v0.28.0`, `#326`) | `570` | `474` | `17` | `3.6%` | `1.20×` | Phase 28 full 3-driver BDD migration (`161` scenarios) |
| `74a6340` (`v0.31.0+cln`, `#372`) | `586` | `489` | `18` | `3.7%` | `1.20×` | Fixture-plate 3-driver BDD expansion (`+1` reused step) |
| `2c98f4f` / `efd8e81` (`v0.36.0` / `v0.36.0+cln`) | `631` | `534` | `18` | `3.4%` | `1.18×` | **Pre-Wave 1 trough:** `114` commits added `+45` single-use steps with `0` newly reused steps |
| `184bc73` (`#443`, Wave 1) | `682` | `572` | `21` | `3.7%` | `1.19×` | Planning-time `@ignore` Phase 37 scenarios (`+3` reused steps) |
| `7b6af2d` / `5c981d6` (`v0.37.0`) | `757` | `623` | `30` | `4.8%` | `1.22×` | Legacy BDD split Batch 1 (`15` mega-scenarios across `7` files; `+4` reused steps) |
| `5829476` / `efaf92a` (`v0.37.1`) | `956` | `756` | `35` | `4.6%` | `1.26×` | Full legacy BDD split (`32` remaining `.feature` files, `+199` atomic steps; `avg_fn_cx → 4.77`) |
| `35898d9`..`7b8816d` (`p38-m1–m3`) | `986` | `778` | `37` | `4.8%` | `1.27×` | Phase 38 pre-convergence peak (`+8` new scenarios, `+30` invocations) |
| `419c78d` / `7333b2c` (`v0.38.0`, Phase 38) | `1,008` | `646` | `81` | `12.54%` | `1.56×` | Exact-step convergence pass (`-132` unique steps, `443 / 1,008` = `43.9%` reused inv; `avg_fn_cx → 4.74`) |
| `1c63162` / `5d543de` (`v0.39.0`, Phase 39) | `1,031` | `531` | `110` | `20.72%` | `1.94×` | Parameterized BDD templates (`59` templates / `58` `StepParam` enums matching `334` inv; `610 / 1,031` = `59.2%` reused inv; `avg_fn_cx → 4.69`) |
| `302fb1c` / `8b392a6` (`v0.40.0`, Phase 40) | `1,381` | `425` | `116` | `27.29%` | `3.25×` | Composable contextual BDD leap: single-use `Given`s slashed `146 → 34`, `68` templates (`67` enums / `371` variants) match `805` inv (`58.3%`), `1,072 / 1,381` (`77.6%`) inv reused |
| `ecca1ea` / `5b2fb72` (`v0.41.0`, Phase 41) | `1,561` | `453` | `117` | `25.83%` | `3.45×` | Contextual BDD stress-test across `+20` Pocket2D / Adaptive3D / Waterline3D / Inspector scenarios (`+180` inv): `1,225 / 1,561` (`78.5%`) inv reused, `69` templates matching `934` inv (`59.8%`), single-use `Given`s `34 → 35` |
| **`bb27162a` / `6d84e03` (`v0.42.0`, Phase 42)** | **`1,655`** | **`520`** | **`120`** | **`23.08%`** | **`3.18×`** | **Four brand-new subsystems (`model_inspector_setup_scope`, `multi_body_step_parts`, `multi_model_shared_stock`, `standalone_gcode_backplot`: `+18` scenarios, `+94` invocations): `120` reused canonical steps still cover `1,255 / 1,655` (`75.8%`) of all invocations (`69` templates / `81` `StepParam` enums / `435` variants match `942` inv = `56.9%`, `0` unused bindings/variants), while `+64` new domain-specific steps (single-use `Given` `35 → 58`, `When` `82`, `Then` `260`) are prime Phase 43 parameterization targets (exact baseline `156/885` = `17.63%`, `1.87×`)!** |

#### Top 10 Reused Canonical BDD Steps at `v0.42.0` (`6d84e03` · `120` Reused Steps = `1,255 / 1,655` = `75.8%` of Invocations)

| Rank | Type | Kind | Canonical Step / Parameterized Template | Uses | Share |
|---:|:---:|---|---|---:|---:|
| 1 | **`[T]`** | `Given` | `a {op:CamOpKind} operation with a {cutter:CutterClass} cutter` | **147×** | `8.9%` |
| 2 | **`[T]`** | `Given` | `a {kind:SetupKind} setup with {stock:StockPreset} stock` | **138×** | `8.3%` |
| 3 | **`[T]`** | `Given` | `the operation uses {modifier:OpPassModifier}` | **119×** | `7.2%` |
| 4 | `[L]` | `When` | `I generate toolpaths for the setup` | **110×** | `6.6%` |
| 5 | **`[T]`** | `Given` | `a {model:ModelArchetype} 3D model` | **93×** | `5.6%` |
| 6 | **`[T]`** | `When` | `I run {mode:StockSimMode} stock simulation` | **81×** | `4.9%` |
| 7 | **`[T]`** | `Then` | `{engine:SimScope} stock simulation reports zero {outcome:SimCleanOutcome}` | **51×** | `3.1%` |
| 8 | **`[T]`** | `Given` | `a {op:CamOpKind} operation` | **27×** | `1.6%` |
| 9 | **`[T]`** | `Then` | `project validation reports {outcome:ValidationOutcome}` | **25×** | `1.5%` |
| 10 | `[L]` | `When` | `I validate the project` | **22×** | `1.3%` |

*(Legend: `[T]` = typed parameterized template; `[L]` = literal canonical step. Eight of the top 10 most-reused steps are typed parameterized templates — and even across four new non-CAM-strategy feature areas in Phase 42, existing canonical steps such as `I generate toolpaths for the setup` (`107 → 110×`), `I run {mode:StockSimMode} stock simulation` (`79 → 81×`), `project validation reports {outcome:ValidationOutcome}` (`23 → 25×`), and `I validate the project` (`20 → 22×`) absorbed shared verification steps seamlessly.)*

---

### LLM Token Usage Breakdown (`2026-11-17` → `2026-12-13` · Aggregate Numeric Ledger)

Tracked deterministically in the privacy-safe aggregate ledger [`docs/token-usage.json`](./token-usage.json) (strictly numeric UTC-hourly and per-model counters; zero host paths, conversation IDs, titles, or prompts), protected by the 3-way workspace attribution guard, and aligned onto commits and tagged release windows via proportional intra-hour UTC interpolation in [`scripts/update_progression.py`](../scripts/update_progression.py):

- **Cumulative Totals (Full Ledger through `2026-12-13T07`, `24` active UTC days):** **`5.93B`** total tokens (`5,934,735,480`) across **`26,295`** model calls — split into **`5.66B`** prompt cache-read tokens (**`96.0%`** prompt cache hit ratio), **`234.0M`** uncached input tokens, and **`38.46M`** output tokens. (Commit-aligned cumulative at `v0.42.0` `6d84e03` `07:12 UTC`: `5.93B` total / `38.44M` output / `26,264` calls.)
- **Code Generation Efficiency:** **`90.4` output tokens / Rust SLOC** (**`-2.6` vs `v0.41.0`**; `~13.9K` total tokens / Rust SLOC; `~640` non-cached input + output tokens / Rust SLOC thanks to `96.0%` cache reuse), reflecting shipped production code (`340,953` SLOC across `20` crates), the `178.9k`-SLOC test/BDD verification suite, plus specs, plans, and tutorials.
- **Peak Daily & Recent Spend:** Peak day remains **`2026-12-06`** (`957.2M` total, `7.16M` output, `4,807` calls, `96.5%` cache hit). **`v0.42.0`**'s 9-commit Phase 42 window (`ef38687..6d84e03`, delivering Model Properties global scope cleanup, multi-body STEP NAUO parsing + `CadDocument::compose` + `SetupPartPlacement` union stock + 3D part gizmo, Layer 4 `chip-gcode` crate `#21`, standalone Tri-Dexel 6-rule G-code backplot across GUI/CLI/MCP, `+18` 3-driver BDD scenarios, `+52` `#[test]` functions, & full release verification) consumed **`215.8M`** total / **`1.17M`** output (`958` calls, **`97.2%`** cache hit — a record-low **`47.0` output tokens per net new Rust SLOC**!).

#### Cumulative Per-Model Breakdown

| Model | Calls | Uncached Input | Cache Read | Output | Total Tokens | Share |
|---|---:|---:|---:|---:|---:|---:|
| `gemini-4-neon-high` | `24,447` | `208.7M` | `5.24B` | `35.43M` | **`5.48B`** | **`92.36%`** |
| `gemini-4-carbon-medium` | `1,523` | `17.1M` | `362.8M` | `2.28M` | **`382.2M`** | `6.44%` |
| `unspecified` *(Day-1 legacy & compaction checkpoints)* | `299` | `8.16M` | `62.0M` | `736.1K` | **`70.9M`** | `1.19%` |
| `claude-sonnet-5-5-low` | `10` | `51.7K` | `163.6K` | `7.9K` | **`223.1K`** | `<0.01%` |
| `gemini-4-hydrogen-medium` | `7` | `27.5K` | `66.6K` | `1.5K` | **`95.7K`** | `<0.01%` |
| `gemini-4-hydrogen-tiered-high` | `9` | `26.7K` | `19.4K` | `7.7K` | **`53.7K`** | `<0.01%` |

#### Notable Release & Phase-Window Token Spend

| Window | Scope | Calls | Output Tokens | Total Tokens | Cache Hit % | Δ Rust SLOC |
|---|---|---:|---:|---:|---:|---:|
| **`v0.7.0`** | `M1–M28` initial core architecture (`81k` SLOC) | `3,147` | `4.13M` | **`706.6M`** | `94.3%` | `+81,107` |
| **`v0.33.0`–`v0.35.0`** | Global tools/presets, OBB pose/rotary chucks, 33 samples & 34 tutorials | `2,042` | `2.67M` | **`433.9M`** | `96.5%` | `+25,938` |
| **`v0.37.0`** | Sawtooth #4 + Waves 1–5 + `M141–M145` + BDD split Batch 1 (`28` commits) | `1,998` | `2.84M` | **`431.2M`** | `96.9%` | `+14,267` |
| **`v0.36.0`** | `M136–M140` CLI Reference, Agent Skill, & `chip-mcp` (`53` tools) | `1,647` | `2.58M` | **`307.5M`** | `96.1%` | `+20,312` |
| **`v0.28.0`** | `M101–M105` full 3-driver BDD migration (`161` scenarios) | `1,214` | `1.96M` | **`282.7M`** | `96.5%` | `+27,192` |
| **`v0.42.0`** | `p42-m1–p42-m6` Multi-model/multi-body STEP, `chip-gcode` (`#21`), standalone 6-rule backplot (GUI/CLI/MCP), inspector cleanup, & `+18` BDD scenarios (`9` commits) | **`958`** | **`1.17M`** | **`215.8M`** | **`97.2%`** | **`+24,930`** |
| **`v0.37.1`** | Full legacy BDD split (32 files), workholding polish, token UI, Flatpak (`10` commits) | `978` | `1.37M` | **`197.7M`** | `96.8%` | `+1,749` |
| **`v0.38.0`** | Planning reorg + `p38-m1–p38-m5` finish heatmap, MCP sessions/revival, BDD convergence, DX12/FXC GPU fix (`11` commits) | `864` | `1.17M` | **`180.7M`** | `95.3%` | `+8,345` |
| **`v0.40.0`** | `p40-m1–p40-m5` composable contextual BDD builders, global `kebab-case` enums, & `chip-math` precision fix (`9` commits) | `556` | `927.7K` | **`142.0M`** | `96.3%` | `+2,984` |
| **`v0.39.0`** | Carvera built-in G28/M2 posts + `p39-m1–p39-m5` parameterized BDD templates & coverage telemetry (`10` commits) | `601` | `828.2K` | **`109.8M`** | `95.3%` | `+5,974` |
| **`v0.41.0`** | `p41-m1–p41-m5` Analytical `Adaptive3D` rest, `Waterline3D` `even_stepdowns`, `Pocket2D` finish-wall leads, `chip-geom2d` fix, & `+20` BDD scenarios (`9` commits) | `414` | `519.7K` | **`95.4M`** | `95.7%` | `+8,411` |

---

## 3. Key Engineering Conclusions (`5b2fb72` → `6d84e03` · `v0.42.0` Phase 42)

### 1. Setup-Scoped Model Inspector Cleanup (`p42-m1` `1623b2c`): Clear Project vs. Setup Ownership Boundary
- Removed the redundant setup-scoped `Quick Orientation & Placement (Active Setup)` section from `crates/chip-gui/src/panels/model_inspector.rs`, keeping `Model Properties` strictly project-global (`Model Info`, `Role`, `Import Units`, `Scale & Target Dimensions`) with a concise footer button routing directly to Setup Inspector WCS.
- Relocated the conditional legacy project-level rigid pose migration banner (`Migrate Pose to Active Setup` / `Clear Legacy Pose`) into `crates/chip-gui/src/panels/setup_inspector/wcs_tab.rs` with atomic Undo and targeted Setup dirty invalidation, retired dead `ViewportPickMode::PickModelLayFlatFace`, and locked both behaviors with 10-frame headless `egui` layout-stability tests (`<= 1.0 px`) and `2` `@gui` BDD scenarios.

### 2. Multi-Model & Multi-Body STEP Assemblies End-to-End (`p42-m2` `d9ae503` + `p42-m3` `bb27162a`): Shared Stock, Signed Winding-Number Tri-Dexel, & 3D Gizmo
- **Exact STEP Assembly Hierarchy (`crates/chip-cad/src/step_assembly.rs`, `compose.rs`):** Parsed AP203/AP214/AP242 `NEXT_ASSEMBLY_USAGE_OCCURRENCE` and `ITEM_DEFINED_TRANSFORMATION` graphs and implemented `CadDocument::compose`, turning multi-body STEP assemblies and multi-file projects into independently selectable, transformable `SetupPartPlacement` instances machined from shared union stock (with carryover divergence validation).
- **Signed Nonzero Winding-Number Multi-Body Targets (`crates/chip-stock`, `chip-sim`):** Extended CPU `tridexel/grid.rs` and GPU `bvh_distance.wgsl` (`+47` WGSL SLOC, preserving the `8/8` WebGPU storage-buffer ceiling) with signed nonzero winding-number multi-body target distance and mixed-winding fallback, attributing gouge/collision events directly to `SimDiagnostic.part_name`.
- **Cross-Surface Parity:** Shipped `part_placements_card.rs`, an interactive 3D Translate/Rotate part gizmo (`viewport/gizmos/part_transform.rs`), full CLI (`project`/`setup`/`inspect`) & MCP part-placement parity, and `9` new multi-driver BDD scenarios across `multi_body_step_parts.feature` and `multi_model_shared_stock.feature`.

### 3. Standalone G-Code Backplot & 6-Rule Verification (`p42-m4` `3441050` + `p42-m5` `0edb4f0`): New Layer 4 Crate `chip-gcode` (`#21`)
- **Zero-New-Dependency RS274NGC Parser (`crates/chip-gcode`, `3,739` SLOC):** Introduced UI-agnostic Layer 4 crate `#21` depending strictly on `chip-cl`, `chip-math`, `chip-tools`, `serde`, and `thiserror`, supporting RS274NGC / GRBL / grblHAL / Carvera / LinuxCNC / Fanuc / Haas dialects, boundary `G20→mm` conversion, planar/helical `G2`/`G3` arcs, `G81`/`G82`/`G83`/`G73` canned cycles, 4-axis rotary + `G93`/`G94`, `T# M6` sectioning, safe `G53`/`G28`/`G30` handling, and ChipCutter/Fusion 360 header extractors.
- **Standalone 6-Rule Tri-Dexel Verification Across All Surfaces:** Wired `chip-project/src/backplot.rs` to feed parsed `ClEvent` streams directly into ChipCutter's Tri-Dexel 6-rule crash/gouge engine with exact `source_line` and `source_gcode` diagnostics — exposed uniformly in GUI (`WorkspaceMode::GCodeBackplot`, `backplot_inspector.rs`), CLI (`chipcutter verify-gcode`, `26` top-level commands), MCP (`backplot_gcode`, `58` total tools), and `7` 3-driver BDD scenarios (`standalone_gcode_backplot.feature`).

### 4. Milestone Scale vs. Discipline: `425.5k` SLOC, `1,266` Tests, `0` Files `> 2,500` LOC — With Two Watch-Items for Phase 43
- Phase 42 was ChipCutter's largest feature expansion since Phase 28 (`+24,930` Rust SLOC, `+1` crate, `+52` `#[test]` crossing `1,026`, `+18` BDD scenarios reaching `240` Active / `687/687` 3-driver parity / `0.96` scen/kLOC, record-efficient `47.0` out tok/SLOC) while keeping **`0` shipped files `> 2,500` LOC** and **`0` `chip-bdd` files `> 2,500` LOC** (with `p42-m6` proactively splitting `driver_tests.rs` and `operation_inspector/tests.rs` below `2,500` LOC).
- Two hygiene metrics warrant attention early in Phase 43: **`avg_fn_cx` edged up `4.73 → 4.77`** (crossing the `4.75` watch ceiling by `+0.02`), and **`crates/chip-gui/src/app/mod.rs` reached `2,424` LOC (`-76` headroom)** while `bdd_step_reuse_pct` diluted `25.83% → 23.08%` from `+64` new domain-specific multi-model/backplot steps.

---

## 4. Prior (`v0.41.0`) Recommendations — Status Scorecard

| # | `v0.41.0` Recommendation | Status | Exact Before → After Evidence (`5b2fb72 → 6d84e03`) |
|---:|---|---|---|
| **1** | **Schedule Multi-Model Projects & Multi-Body STEP Part Placement + Model Properties Cleanup or 4-Axis Simultaneous Speed Control** | **Delivered (Multi-Model + Inspector Cleanup in Phase 42!)** | Shipped complete multi-model/multi-body STEP part placement (`p42-m2`, `p42-m3`) and Model Properties global-scope cleanup (`p42-m1`) across Core, GPU Tri-Dexel, GUI, CLI, MCP, and 3-driver BDD; 4-Axis Simultaneous Speed Control & Reachability Audit remains top candidate in [`BACKLOG.md`](../BACKLOG.md). |
| **2** | **Modularize `pocket2d.rs` (`2,405` LOC) & Extract Inline Tests From `envelope.rs` (`2,370` LOC) Before Next Touches** | **Deferred cleanly (Watchlist +1: `app/mod.rs`)** | Neither `pocket2d.rs` (`2,405` LOC) nor `envelope.rs` (`2,370` LOC) was touched in Phase 42; `p42-m6` split `driver_tests.rs` & `operation_inspector/tests.rs` below `2,500`, keeping **`0` shipped files `> 2,500`**, while `app/mod.rs` rose to **`2,424` LOC (`-76` margin)** and takes the #1 split slot. |
| **3** | **Advance High-Leverage Verification Track (`Standalone G-Code Backplot`)** | **Delivered (`p42-m4`–`p42-m5`)!** | Introduced Layer 4 `chip-gcode` crate (`#21`, `3,739` SLOC, `0` new deps) and standalone 6-rule Tri-Dexel G-code backplot across GUI (`WorkspaceMode::GCodeBackplot`), CLI (`verify-gcode`), MCP (`backplot_gcode`), and `7` 3-driver BDD scenarios (`687/687` parity). |
| **4** | **Keep Contextual BDD Reuse Climbing While Deepening GUI Journeys** | **Expanded coverage (`+18` scen), reuse diluted `-2.7 pp`** | Delivered `18` new scenarios (`240` Active across `83` features, `687/687` parity, `0` `@ignore`, `0` NYS, `0` unused bindings/variants, `0.96` scen/kLOC), keeping `75.8%` (`1,255/1,655`) of invocations reused; `+64` new domain-specific steps in `4` brand-new areas diluted reuse `25.83% → 23.08%`, making a focused parameterization pass high-leverage in future phases. |
| **5** | **Preserve `avg_fn_cx < 4.75`, Release Progression Discipline, & CI Parity Gates** | **Watch-Item (`4.77`, `+0.02`); all gates passed** | Passed `bdd-report --driver all --fail-on-unsupported --fail-on-ignored` (`687/687`), `--check-step-stats-parity`, `0` unused bindings/variants, dual `cargo deny` & `clippy`, and mandatory pre-push progression refresh; **`avg_fn_cx` reached `4.77`**, triggering a targeted complexity-reduction watch item. |

---

## 5. Next Recommendations & Watch-Items Going Into Future Phases (`6d84e03` · `v0.42.0` Released; Phase 43 Coverage Baseline Verified)

1. **Schedule 4-Axis Simultaneous Speed Control (`G93`) & Reachability Audit or High-Leverage CAD/Guided-Setup Tracks from [`BACKLOG.md`](../BACKLOG.md):**
   - With Multi-Model/Multi-Body STEP Placement, Standalone G-Code Backplot (`chip-gcode`), Model Inspector Cleanup, and Behavior-Test-Only Line & Branch Coverage (`Core 18: 51.64%` lines / `40.05%` branches) now shipped (`240` Active BDD scenarios, `687/687` 3-driver parity, `58` MCP tools), the highest-leverage next phases in [`BACKLOG.md`](../BACKLOG.md) are:
     - **4-Axis Simultaneous Speed Control (`G93`) & Reachability Audit** (constant-engagement inverse-time feed modulation, eccentric orbital helical finishing, `rotary_2linear` sub-axis vs. empty-air distinction, and `z_part` flank contact smoothing),
     - **Adaptive/Progressive STEP Tessellation & Local Binary Cache** (accelerating large multi-body STEP assemblies built on Phase 42's `step_assembly.rs` / `CadDocument::compose`), or
     - **Guided Operation Setup & Reusable Machining Recipes** / **Live CAD Auto-Reload, Tool Library Interop, & Simulation Video Export**.
2. **Pre-Touch Modularization of `crates/chip-gui/src/app/mod.rs` (`2,424` LOC), `pocket2d.rs` (`2,405` LOC), & `envelope.rs` (`2,370` LOC):**
   - `app/mod.rs` (`2,424` LOC, `96` fns, `-76` margin) now sits closest to the `2,500`-LOC shipped ceiling, followed by `pocket2d.rs` (`2,405` LOC, `-95` margin) and `envelope.rs` (`2,370` LOC, `-130` margin). Extract `app/mod.rs` workspace-mode/backplot/multi-model handlers into sibling `app/` submodules before the next GUI feature touch so shipped production files maintain comfortable headroom below `2,500` LOC.
3. **Pull `avg_fn_cx` Back Below `< 4.75` (`4.77` → `<= 4.73`):**
   - Phase 42's RS274NGC G-code modal/cycle parsing and multi-body STEP/gizmo dispatch nudged `avg_fn_cx` from `4.73` to `4.77`. Factor long match arms and dispatch helpers in `chip-gcode/src/parser.rs`, `chip-gui/src/app/mod.rs`, and `chip-gui/src/panels/setup_inspector/part_placements_card.rs` as a lightweight hygiene sweep to restore `< 4.75`.
4. **Parameterize Recurring Phase 42 Multi-Model & Backplot BDD Steps to Lift Step Reuse Back Above `25%`:**
   - Phase 42 introduced `+64` single-use steps across `multi_body_step_parts.feature`, `multi_model_shared_stock.feature`, `standalone_gcode_backplot.feature`, and `model_inspector_setup_scope.feature` (single-use `Given`s `35 → 58`, reuse `25.83% → 23.08%`). As Phase 43+ adds new backplot/multi-model/rotary scenarios, consolidate repeated G-code program fixtures, diagnostic line/part assertions, and part-placement transforms onto typed `StepParam` templates while keeping `0` unused bindings/variants and Rule 4 negative tests green.
5. **Preserve Release Progression Discipline, Zero-`@ignore` BDD Gate, & CI Hygiene:**
   - Keep `bdd-report --driver all --fail-on-unsupported --fail-on-ignored`, `python3 scripts/update_progression.py --check-step-stats-parity`, `python3 -m unittest discover -s scripts/tests -p 'test_*.py' -v`, and dual `cargo deny` / `clippy` green on every milestone, enforce the `AGENTS.md` §1/§4 pre-push progression refresh on every release, and continue trimming legacy allowlist entries in [`crates/chip-gui/tests/ui_hygiene_guards.rs`](../crates/chip-gui/tests/ui_hygiene_guards.rs).
