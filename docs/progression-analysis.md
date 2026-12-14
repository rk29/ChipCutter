# ChipCutter Project Progression Analysis (`6441f7e` → `026c0a7` · `v0.43.0`)

> **Companion interactive dashboard:** [progression.html](./progression.html)  
> **Scope analyzed:** All **530** first-parent mainline commits (`6441f7e` → `026c0a7`, covering **Phase 43 (`p43-m1–p43-m4`, `v0.43.0`)**: Behavior-Test-Only Line & Branch Coverage Reporting & Progression Integration through tagged **`v0.43.0`** (`026c0a7`) — 8 commits since `v0.42.0` `6d84e03`, 17 commits since `v0.41.0` `5b2fb72`), **5,916** unique blobs (`4,537` `.rs`, `51` `.wgsl`, `331` `.feature`, `997` `.md`)  
> **Time span:** **Nov 17, 2026 01:02 UTC → Dec 13, 2026 19:02 UTC** (**26.8 days**)  
> **Delivery milestones:** **175 / 175** milestones (`M1`–`M145` + `p38-m1`–`p38-m5` + `p39-m1`–`p39-m5` + `p40-m1`–`p40-m5` + `p41-m1`–`p41-m5` + `p42-m1`–`p42-m6` + `p43-m1`–`p43-m4`), **55** tagged releases (`v0.7.0`–`v0.43.0`: `37` minor, `18` patch), **33** gallery cards (**33** embedded `320×198` JPEG thumbnails, `607.5 KB`; **34** documented / CLI `--sample` slugs), **34** illustrated tutorials (`00`–`33`), **58** MCP tools (`49` core headless + `9` live GUI)

---

## 1. Snapshot Summary at `v0.43.0` (`026c0a7`)

| Metric | `026c0a7` (`v0.43.0`) | `Δ` vs `v0.42.0` (`6d84e03`) | `Δ` vs `v0.41.0` (`5b2fb72`) | Notes |
|---|---:|---:|---:|---|
| **Total Rust SLOC** | **`425,483`** | `±0` (`0.0%`) | `+24,930` (`+6.2%`) | `473,083` physical `.rs` lines (`340,953` shipped 20 crates + `84,530` `chip-bdd`); Phase 43 was a pure tooling/telemetry/CI/docs release (`+9` lines `[profile.bdd-coverage]` in `Cargo.toml`, `+4,438` Python engine/tests/dashboard lines, `0` Rust library mutations) |
| **Shipped-Crate Rust SLOC** | `340,953` | `±0` (`0.0%`) | `+19,460` (`+6.1%`) | `20` shipped crates (`0` new Rust dependencies; `0` `cargo deny` errors across default + `flatpak-portal`) |
| **BDD Harness (`chip-bdd`) SLOC** | `84,530` | `±0` (`0.0%`) | `+5,470` (`+6.9%`) | Single-binary `bdd-report` (`cfg(test) = false`) links all `20` workspace library crates directly with zero child subprocess spawns, enabling exact behavior-test-only LLVM profiling |
| **WGSL Shader SLOC** | `7,005` | `±0` (`0.0%`) | `+47` (`+0.7%`) | Across `7` `.wgsl` compute & render shaders (WebGPU `8/8` storage-buffer ceiling & Windows DX12/FXC hardening intact) |
| **Gherkin `.feature` Specs** | `2,312` SLOC | `±0` (`0.0%`) | **`+132`** (`+6.1%`) | **`83`** `.feature` files · **`240`** active scenarios, **`0` `@ignore`**, `0` `@disabled` (`6.90` avg steps/scenario; **`0` `.feature` files modified** under `behavior/RULES.md` Rule 5) |
| **Docs & Specs Lines** | `28,926` | **`+548`** (`+1.9%`) | `+1,618` (`+5.9%`) | Non-empty Markdown lines across `docs/`, `skills/`, `specs/`, `plans/`, `behavior/`, `BACKLOG.md`, `PLANNING.md`, & root docs (Phase 43 plans, `specs/10-roadmap.md`, `specs/12-behavior-testing.md`, `AGENTS.md`, `DEVELOPMENT.md`) |
| **Source Files** | `704` | `±0` (`0.0%`) | **`+33`** (`+4.9%`) | `697` `.rs` + `7` `.wgsl` (plus `83` `.feature` = `787` Rust/WGSL/Gherkin files, plus new `scripts/bdd_coverage.py`, `scripts/tests/test_bdd_coverage.py`, `scripts/tests/test_progression_coverage.py`, & `docs/bdd-coverage.json`) |
| **Workspace Crates** | `21` | `±0` | **`+1`** | `20` non-BDD library crates (`18` core production + `2` built-in samples/fixtures) + `chip-bdd`; **`0` new dependencies**; **`0` `cargo deny` errors** (default + `flatpak-portal`) |
| **Design Surface** | `10` traits · `1,734` types · `9,300` fns | `±0` · `±0` · `±0` | `±0` · `+104` · `+487` | Average function length **`45.8` SLOC/fn** |
| **Automated Tests** | `1,026` `#[test]` + `240` BDD + `51` Py | `±0` / `±0` / **`+39`** | **`+52`** / **`+18`** / **`+39`** | **`1,266`** distinct Rust/BDD tests (`877` shipped `#[test]` + `149` `chip-bdd` meta-tests + `240` BDD scenarios) + **`51`** deterministic Python telemetry & negative coverage tests (`test_bdd_coverage.py`, `test_progression_coverage.py`, `test_progression_templates.py`) |
| **3-Driver BDD Parity** | **`687 / 687`** (`0` NYS · `0` `@ignore`) | `±0` | **`+51` runs** | `240/240` in-process · `208/208` CLI (`32` `@gui`/desktop N/A) · `239/239` GUI (`1` CLI-only N/A); enforced in `--release` CI/release gate with `--fail-on-unsupported --fail-on-ignored` |
| **BDD Code Coverage (`Core 18` · LLVM)** | **`51.64%` L · `40.05%` B** | **NEW Baseline!** | **NEW Baseline!** | **`93,053 / 180,181` lines** & **`15,210 / 37,982` branches** (`All 20`: **`49.88%` L** [`94,646/189,729`] / **`39.14%` B** [`15,319/39,140`]); `in-process` `46.37%`/`36.53%`, `cli` `39.75%`/`33.02%`, `gui` `47.93%`/`37.42%`; exact set-union deduplication verified (**`0` double-counting**) in [`docs/bdd-coverage.json`](./bdd-coverage.json) |
| **BDD Step Reuse (Template-Aware)** | **`120 / 520` (`23.08%`)** · `1,655` steps · **`3.18×`** | `±0` | `+3` reused (`-2.7 pp` · `-0.27×`) | **`69`** parameterized templates (**`81`** global `kebab-case` `StepParam` enums / **`435`** variants, `0` unused bindings/variants) match **`942`** invocations (`56.9%`); **`1,255 / 1,655` (`75.8%`)** of all invocations reuse canonical steps (Rust↔Python parity verified) |
| **BDD Behavioral Coverage** | **`83` features · `240` scen · `0.96`/kLOC** | `±0` | **`+4`** · **`+18`** · **`+0.01`/kLOC** | `2.89` scen/feature · `6.90` steps/scen across `9` functional areas (`cam` `43.3%`, `setups` `16.7%`, `gui` `12.1%`, `simulation` `7.9%`, `cad` `7.5%`, `post` `4.2%`, `sketches` `3.8%`, `project` `3.3%`, `automation` `1.2%`) |
| **Verification SLOC** | `178,939` (`41.5%` of Rust) | `±0` | **`+9,959`** (`-0.1 pp`) | `92,097` unit/integration test SLOC (`21.6%`) + `84,530` `chip-bdd` + `2,312` `.feature` — **`0.72:1`** verification-to-production ratio (`248,856` prod SLOC) |
| **Cyclomatic Complexity** | `44,355` total · **`4.77`** avg/fn | `±0` | `+2,683` · **`+0.04`** | Unchanged at **`4.77`** (Phase 43 touched zero `.rs` files; remains `+0.02` above the `4.75` watch ceiling for Phase 44+ hygiene) |
| **Max Prod File LOC (shipped)** | **`2,424`** (`app/mod.rs`) | `±0` | `+19` | **`-44.9%` below historical peak (`4,399`)**; **`0` shipped files exceed `2,500` LOC** (`app/mod.rs` `2,424` LOC / `-76` margin, `pocket2d.rs` `2,405` LOC / `-95` margin, `envelope.rs` `2,370` LOC / `-130` margin) |
| **P95 / Avg Prod File LOC** | **`1,754`** / **`682.9`** | `±0` / `±0` | `+72` / `+13.5` | Zero files `> 2,500` LOC; `app/mod.rs` (`2,424` LOC), `pocket2d.rs` (`2,405`), & `envelope.rs` (`2,370`) remain on the pre-touch split watchlist |
| **Max `chip-bdd` File LOC** | **`2,049`** (`chip-bdd/src/tests.rs`) | `±0` | `+5` | **`0` `chip-bdd` files exceed `2,500` LOC** across `164` harness `.rs` files (`451` LOC headroom) |
| **Largest File Overall** | **`2,936`** (`project_integration.rs`) | **`±0`** | **`±0`** | Traditional integration test file (`crates/chip-project/tests/project_integration.rs`, `25` tests) |
| **LLM Token Usage** | **`5.96B`** @HEAD · **`5.96B`** ledger · **`96.0%`** hit | `+27.4M` (`+317.3K` out) | `+246.5M` (`+1.54M` out) | `26,527` calls through `026c0a7` (`38.81M` out, `5.69B` cache read, `236.2M` in); full aggregate ledger ([`token-usage.json`](./token-usage.json)) reaches **`5.96B`** total / **`38.82M`** out (`26,538` calls, **`91.2` out tok/SLOC**) across `24` active UTC days |

> **Methodology note:** Extracted deterministically across all `530` first-parent commits (`6441f7e → 026c0a7`) via [`scripts/update_progression.py`](../scripts/update_progression.py) using the same stateful Rust/WGSL comment+string lexer, brace-matched inline `#[cfg(test)] mod` scanner, template-aware BDD step canonicalization matching `chip-bdd`'s `StepRegistry` (`--check-step-stats-parity` passes 100% against `bdd-report --step-stats --json`), offline BDD coverage ledger verification (`--check-coverage-ledger` passes 100% against `docs/bdd-coverage.json`), and per-area BDD behavioral coverage extraction (`behavior/<area>/*.feature`). `Δ vs v0.42.0` (`6d84e03`) isolates the `8` commits of **Phase 43 (`v0.43.0`)** (`d6a4214..026c0a7`: `v0.42.0` progression sync `d6a4214`, Phase 43 plans `8724d32`, progression dashboard & offline coverage ledger gate `p43-m2` `3ae6a18`, `[profile.bdd-coverage]` & LLVM coverage collection engine `p43-m1` `9eaebc3`, backlog addition `7bf5235`, live 3-backend LLVM 23.1.5 baseline capture & `bdd-coverage` CI job `p43-m3` `99b7dfb`, Phase 43 spec/docs/release-gate sync `p43-m4` `9df75bb`, and version bump `026c0a7`). Combined Rust verification SLOC remains **`176,627`** (`41.5%` of all Rust SLOC) — or **`178,939` SLOC** including Gherkin `.feature` files — guarding `248,856` SLOC of shipped non-test Rust code (**`0.72:1`** ratio).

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
| **2026-12-13** | **16** | **+24,930** | **425,483** | **+10 (`175`)** | **1,026** | **240** | **21.6%** | **41.5%** | **4.77** | **2,424** | **1,754** |

### 21-Crate Architecture Breakdown at `v0.43.0` (`026c0a7` · Unchanged Rust SLOC from `v0.42.0`)

*(Phase 43 touched zero Rust `.rs` files across all `21` workspace crates; the table below reflects the verified `v0.42.0` → `v0.43.0` crate footprint alongside each crate's newly measured combined LLVM BDD line/branch coverage from `docs/bdd-coverage.json`.)*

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

### `v0.42.0` → `v0.43.0` Commit-by-Commit Audit (`d6a4214..026c0a7`, 8 Commits)

| Commit | Track / MS | Δ Rust SLOC | Δ Docs Lines | Δ Python / Ledger / CI | BDD Parity (`@ignore`) | Avg Cx/Fn | Max Prod / Max BDD | Key Engineering Changes |
|---|---|---:|---:|---|---|---:|---:|---|
| `d6a4214` | Prog Docs | `±0` | `+3` | `update_progression.py` (`+25`), `token-usage.json`, `progression.html`, `progression-analysis.md` | `687/687` (`0`) | `4.77` | `2,424` / `2,049` | Updated progression dashboard, aggregate token ledger, & analysis for `v0.42.0` (`6d84e03`) |
| `8724d32` | Ph 43 Plan | `±0` | `+477` | `plans/p043-bdd-line-branch-coverage/` (`5` files), `specs/10-roadmap.md`, `BACKLOG.md` | `687/687` (`0`) | `4.77` | `2,424` / `2,049` | Scheduled Phase 43 (`p43-m1–p43-m4`) behavior-test-only LLVM line & branch coverage reporting & progression integration (`0` `.feature` changes under Rule 5) |
| `3ae6a18` | **`p43-m2`** | `±0` | `±0` | `update_progression.py` (`+563`), `progression.html` (`+1,105`), `test_progression_coverage.py` (`+657`) | `687/687` (`0`) | `4.77` | `2,424` / `2,049` | Added `--coverage-ledger` & offline `--check-coverage-ledger` gate in `update_progression.py`, embedded `DATA.bdd_code_coverage`, built zero-dep Canvas 2D coverage dashboard in `progression.html`, & added `17` Python coverage/dashboard tests |
| `9eaebc3` | **`p43-m1`** | `±0` | `±0` | `Cargo.toml` (`+9` `[profile.bdd-coverage]`), `scripts/bdd_coverage.py` (`+2,337`), `test_bdd_coverage.py` (`+876`) | `687/687` (`0`) | `4.77` | `2,424` / `2,049` | Added `[profile.bdd-coverage]` & deterministic LLVM source-based coverage runner (`in-process`, `cli`, `gui`, deduplicated `combined` via `llvm-profdata merge -sparse`) with exact set-union & overlap partition proofs + `22` unit/negative tests |
| `7bf5235` | Backlog | `±0` | `+3` | `BACKLOG.md` (`+3`) | `687/687` (`0`) | `4.77` | `2,424` / `2,049` | Recorded new future backlog items |
| `99b7dfb` | **`p43-m3`** | `±0` | `±0` | `docs/bdd-coverage.json` (`+1,543`), `.github/workflows/ci.yml` (`+51`), `progression.html` | `687/687` (`0`) | `4.77` | `2,424` / `2,049` | Executed live 3-backend LLVM `23.1.5` coverage capture (`Core 18`: `51.64%` L / `40.05%` B; `All 20`: `49.88%` L / `39.14%` B; `0` double-counting), committed verified ledger, & wired reproducible `bdd-coverage` CI job |
| `9df75bb` | **`p43-m4`** | `±0` | `+65` | `AGENTS.md`, `DEVELOPMENT.md`, `specs/10-roadmap.md`, `specs/12-behavior-testing.md`, `progression-analysis.md` | `687/687` (`0`) | `4.77` | `2,424` / `2,049` | Synced Phase 43 specs, contributor docs, `llvm-tools` setup, & verified full `AGENTS.md` §4 release gate (`51/51` Python tests, `687/687` BDD, dual `clippy`/`deny`) |
| `026c0a7` | **`v0.43.0`** | `±0` | `±0` | `28` release files (`Cargo.toml`, `Cargo.lock`, `chip-bdd/Cargo.toml`, CLI docs, `21` golden headers, `docs/index.html`, Flatpak metainfo) | **`687/687`** (`0`) | **`4.77`** | **`2,424`** / **`2,049`** | Bumped all `21` workspace crates, CLI reference docs, `21` golden G-code headers, `docs/index.html`, & Flatpak metainfo to `0.43.0` and tagged **`v0.43.0`** (`55`th release; full `fmt`, dual `clippy`, dual `deny`, & `chip-cli` golden/parity/verify-gcode suites green) |

### Prior Phase Reference: `v0.41.0` → `v0.42.0` (`ef38687..6d84e03`, 9 Commits)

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

#### Top 10 Shipped Production `.rs` Files at `v0.43.0` (`0` Above `2,500` Ceiling!)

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

### BDD Behavioral Coverage & Functional-Area Breakdown (`v0.43.0` `026c0a7`)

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

### BDD Code Coverage (Line & Branch — Phase 44 4-Backend Lift vs. `v0.43.0` Baseline)

Measured deterministically via [`scripts/bdd_coverage.py`](../scripts/bdd_coverage.py) (`[profile.bdd-coverage]`, `rustc 1.100.1` / `LLVM 23.1.5`, single-binary `bdd-report` with `cfg(test) = false`, zero unit/integration tests executed), upgraded to **`schema_version = 2`** in [`docs/bdd-coverage.json`](./bdd-coverage.json) (monotonically preserving the `v0.43.0` 3-backend baseline in `history[0]`), and rendered interactively inside [`docs/progression.html`](./progression.html). Sparse profile merging (`llvm-profdata merge -sparse`) and automated per-file/aggregate mathematical proofs confirm **zero double-counting** (`set_union_exact_lines = true`, `set_union_exact_branches = true`, `bounds_verified = true`, `overlap_partition_verified = true`, `weighted_inclusion_exclusion_verified = true`) across all **`292` Active scenarios** (**`1,063/1,063`** 4-driver executions: `292` `in-process`, `244` `cli`, `288` `gui`, `239` `mcp`; `0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported`):

#### Aggregate Per-Backend & Deduplicated Combined Lift (`v0.43.0` → Phase 44)

| Scope | Metric | `v0.43.0` Combined | Phase 44 Combined | Lift (`Δ`) | `in-process` | `cli` | `gui` | `mcp` | Unique (`IP`/`CLI`/`GUI`/`MCP`) | Shared (`2`/`3`/`All 4`) |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| **Core (`18`)** | **Lines** (`182,552`) | `51.64%` (`93,053`) | **`73.09%` (`133,432`)** | **`+21.45 pp`** (`+40,379`) | `68.08%` | `48.15%` | `65.53%` | `43.85%` | `26` / `3,768` / `2,370` / `2,727` | `47,169` / `867` / `76,505` |
| **Core (`18`)** | **Branches** (`38,504`) | `40.05%` (`15,210`) | **`53.35%` (`20,541`)** | **`+13.30 pp`** (`+5,331`) | `49.52%` | `38.90%` | `48.17%` | `36.21%` | `4` / `681` / `303` / `449` | `5,601` / `116` / `13,387` |
| **All (`20`)** | **Lines** (`192,100`) | `49.88%` (`94,646`) | **`74.15%` (`142,443`)** | **`+24.27 pp`** (`+47,797`) | `69.37%` | `50.42%` | `66.95%` | `46.34%` | `26` / `3,768` / `2,370` / `2,727` | `47,227` / `898` / `85,427` |
| **All (`20`)** | **Branches** (`39,662`) | `39.14%` (`15,319`) | **`53.62%` (`21,265`)** | **`+14.48 pp`** (`+5,946`) | `49.81%` | `39.51%` | `48.50%` | `36.97%` | `4` / `681` / `303` / `483` | `5,604` / `119` / `14,071` |

#### Phase 44 4-Backend Overlap & Crate-by-Crate Gains (`v0.43.0` → Phase 44)
- **Both `+20 pp` Line Floors Exceeded & Honest Branch Telemetry:** `Core (18)` lines jumped **`+21.45 pp`** (`51.64% → 73.09%`, exceeding `71.64%` by `+1.45 pp`) and `All (20)` lines jumped **`+24.27 pp`** (`49.88% → 74.15%`, exceeding `69.88%` by `+4.27 pp`). `Core (18)` branches jumped **`+13.30 pp`** (`40.05% → 53.35%`, `+33.2%` relative; `All 20`: `+14.48 pp`, `39.14% → 53.62%`), with remaining uncovered branch arms concentrated in one-sided defensive `NaN`/degenerate/IO-error guards and unclicked interactive `egui` widget callbacks / OS file dialogs in `chip-gui`.
- **Genuine 4th-Backend (`McpDriver`) Unique Contribution:** `mcp` contributes **`2,727` unique Core-18 lines** and **`449` unique Core-18 branches** (and `483` All-20 branches) never executed by `in-process`, `cli`, or `gui` alone, lifting `chip-mcp` from `25.92%` → **`75.27%`** lines (**`+49.35 pp`**) and `27.12%` → **`53.76%`** branches (**`+26.64 pp`**), while **`76,505` Core-18 lines (`57.3%` of covered)** and **`13,387` Core-18 branches (`65.2%` of covered)** converge across all four drivers simultaneously (`in-process` unique shrank to just `26` lines / `4` branches).
- **Zero Crate Regressions Across All 20 Libraries:** Every single workspace crate gained coverage from `v0.43.0` to Phase 44:
  - **Headline Jumps:** `chip-demos` (`9.66% → 94.20%` L, `+84.54 pp` / `+55.68 pp` B), `chip-fixtures` (`38.10% → 94.91%` L, `+56.81 pp`), `chip-mcp` (`25.92% → 75.27%` L, `+49.35 pp`), `chip-mesh-io` (`18.52% → 63.83%` L, `+45.31 pp` / `+46.43 pp` B), `chip-gui` (`31.16% → 63.53%` L across `60,209` lines, `+32.37 pp` / `+19.55 pp` B), `chip-cad` (`39.56% → 70.97%` L, `+31.41 pp` / `+25.47 pp` B), `chip-sketch` (`45.41% → 76.38%` L, `+30.97 pp`), and `chip-cli` (`41.36% → 71.98%` L, `+30.62 pp`).
  - **Strong Kernel Gains:** `chip-gcode` (`59.77% → 74.66%` L), `chip-stock` (`64.87% → 79.24%` L / `70.12%` B), `chip-cl` (`71.84% → 82.55%` L), `chip-cam` (`70.96% → 79.53%` L / `60.67%` B across `36,848` lines), `chip-tools` (`74.50% → 80.43%` L), `chip-sim` (`79.49% → 84.70%` L / `72.10%` B), `chip-post` (`75.87% → 80.93%` L / `65.97%` B), `chip-project` (`70.24% → 74.86%` L), `chip-math` (`73.76%` L), `chip-bvh` (`83.29%` L), `chip-geom2d` (`85.45%` L), and `chip-machines` (`97.05%` L).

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

### BDD Step Reuse Breakdown (Phase 28 Launch → `v0.43.0` `026c0a7`)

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
| `bb27162a` / `6d84e03` (`v0.42.0`, Phase 42) | `1,655` | `520` | `120` | `23.08%` | `3.18×` | Four brand-new subsystems (`model_inspector_setup_scope`, `multi_body_step_parts`, `multi_model_shared_stock`, `standalone_gcode_backplot`: `+18` scenarios, `+94` invocations): `120` reused canonical steps cover `1,255 / 1,655` (`75.8%`) of invocations (`69` templates / `81` `StepParam` enums / `435` variants match `942` inv = `56.9%`, `0` unused bindings/variants), `+64` new domain-specific steps diluted reuse `25.83% → 23.08%` |
| **`026c0a7` (`v0.43.0`, Phase 43)** | **`1,655`** | **`520`** | **`120`** | **`23.08%`** | **`3.18×`** | **Zero `.feature` modifications under `behavior/RULES.md` Rule 5 (`240` Active scenarios across `83` features, `687/687` 3-driver parity, `0` NYS, `0` `@ignore`), paired with verified LLVM `23.1.5` line & branch coverage baseline (`Core 18`: `51.64%` lines / `40.05%` branches; `All 20`: `49.88%` / `39.14%`; `0` double-counting)** |

#### Top 10 Reused Canonical BDD Steps at `v0.43.0` (`026c0a7` · `120` Reused Steps = `1,255 / 1,655` = `75.8%` of Invocations)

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

- **Cumulative Totals (Full Ledger through `2026-12-13T19`, `24` active UTC days):** **`5.96B`** total tokens (`5,963,730,862`) across **`26,538`** model calls — split into **`5.69B`** prompt cache-read tokens (**`96.0%`** prompt cache hit ratio), **`236.3M`** uncached input tokens, and **`38.82M`** output tokens. (Commit-aligned cumulative at `v0.43.0` `026c0a7` `19:02 UTC`: `5.96B` total / `38.81M` output / `26,527` calls.)
- **Code Generation Efficiency:** **`91.2` output tokens / Rust SLOC** (`~14.0K` total tokens / Rust SLOC; `~647` non-cached input + output tokens / Rust SLOC thanks to `96.0%` cache reuse), reflecting shipped production code (`340,953` SLOC across `20` crates), the `178.9k`-SLOC test/BDD verification suite, the `4.4k`-LOC Python coverage/progression telemetry tooling, plus specs, plans, and tutorials.
- **Peak Daily & Recent Spend:** Peak day remains **`2026-12-06`** (`957.2M` total, `7.16M` output, `4,807` calls, `96.5%` cache hit). **`v0.43.0`**'s 8-commit Phase 43 window (`d6a4214..026c0a7`, delivering `[profile.bdd-coverage]`, `scripts/bdd_coverage.py` LLVM line/branch coverage engine with set-union proofs, interactive Canvas 2D coverage dashboard in `docs/progression.html`, live 3-backend LLVM 23.1.5 coverage baseline in `docs/bdd-coverage.json`, reproducible `bdd-coverage` CI job, `+39` Python unit/negative tests, & full release verification) consumed just **`27.4M`** total / **`317.3K`** output (`237` calls, **`92.2%`** cache hit — ChipCutter's lightest minor-phase token footprint!).

#### Cumulative Per-Model Breakdown

| Model | Calls | Uncached Input | Cache Read | Output | Total Tokens | Share |
|---|---:|---:|---:|---:|---:|---:|
| `gemini-4-neon-high` | `24,686` | `210.9M` | `5.26B` | `35.79M` | **`5.51B`** | **`92.40%`** |
| `gemini-4-carbon-medium` | `1,523` | `17.1M` | `362.8M` | `2.28M` | **`382.2M`** | `6.41%` |
| `unspecified` *(Day-1 legacy & compaction checkpoints)* | `299` | `8.16M` | `62.0M` | `736.1K` | **`70.9M`** | `1.19%` |
| `claude-sonnet-5-5-low` | `10` | `51.7K` | `163.6K` | `7.9K` | **`223.1K`** | `<0.01%` |
| `gemini-4-hydrogen-medium` | `11` | `47.4K` | `95.5K` | `2.6K` | **`145.5K`** | `<0.01%` |
| `gemini-4-hydrogen-tiered-high` | `9` | `26.7K` | `19.4K` | `7.7K` | **`53.7K`** | `<0.01%` |

#### Notable Release & Phase-Window Token Spend

| Window | Scope | Calls | Output Tokens | Total Tokens | Cache Hit % | Δ Rust SLOC |
|---|---|---:|---:|---:|---:|---:|
| **`v0.7.0`** | `M1–M28` initial core architecture (`81k` SLOC) | `3,147` | `4.13M` | **`706.6M`** | `94.3%` | `+81,107` |
| **`v0.33.0`–`v0.35.0`** | Global tools/presets, OBB pose/rotary chucks, 33 samples & 34 tutorials | `2,042` | `2.67M` | **`433.9M`** | `96.5%` | `+25,938` |
| **`v0.37.0`** | Sawtooth #4 + Waves 1–5 + `M141–M145` + BDD split Batch 1 (`28` commits) | `1,998` | `2.84M` | **`431.2M`** | `96.9%` | `+14,267` |
| **`v0.36.0`** | `M136–M140` CLI Reference, Agent Skill, & `chip-mcp` (`53` tools) | `1,647` | `2.58M` | **`307.5M`** | `96.1%` | `+20,312` |
| **`v0.28.0`** | `M101–M105` full 3-driver BDD migration (`161` scenarios) | `1,214` | `1.96M` | **`282.7M`** | `96.5%` | `+27,192` |
| **`v0.42.0`** | `p42-m1–p42-m6` Multi-model/multi-body STEP, `chip-gcode` (`#21`), standalone 6-rule backplot (GUI/CLI/MCP), inspector cleanup, & `+18` BDD scenarios (`9` commits) | `984` | `1.22M` | **`219.2M`** | `97.1%` | `+24,930` |
| **`v0.37.1`** | Full legacy BDD split (32 files), workholding polish, token UI, Flatpak (`10` commits) | `978` | `1.37M` | **`197.7M`** | `96.8%` | `+1,749` |
| **`v0.38.0`** | Planning reorg + `p38-m1–p38-m5` finish heatmap, MCP sessions/revival, BDD convergence, DX12/FXC GPU fix (`11` commits) | `864` | `1.17M` | **`180.7M`** | `95.3%` | `+8,345` |
| **`v0.40.0`** | `p40-m1–p40-m5` composable contextual BDD builders, global `kebab-case` enums, & `chip-math` precision fix (`9` commits) | `556` | `927.7K` | **`142.0M`** | `96.3%` | `+2,984` |
| **`v0.39.0`** | Carvera built-in G28/M2 posts + `p39-m1–p39-m5` parameterized BDD templates & coverage telemetry (`10` commits) | `601` | `828.2K` | **`109.8M`** | `95.3%` | `+5,974` |
| **`v0.41.0`** | `p41-m1–p41-m5` Analytical `Adaptive3D` rest, `Waterline3D` `even_stepdowns`, `Pocket2D` finish-wall leads, `chip-geom2d` fix, & `+20` BDD scenarios (`9` commits) | `414` | `519.7K` | **`95.4M`** | `95.7%` | `+8,411` |
| **`v0.43.0`** | `p43-m1–p43-m4` Behavior-test-only LLVM line/branch coverage engine, `docs/bdd-coverage.json` ledger, Canvas 2D dashboard, & `bdd-coverage` CI job (`8` commits) | **`237`** | **`317.3K`** | **`27.4M`** | **`92.2%`** | **`±0`** *(+4.4k Py/CI)* |

---

## 3. Key Engineering Conclusions (`6d84e03` → `026c0a7` · `v0.43.0` Phase 43)

### 1. Deterministic Behavior-Test-Only LLVM Coverage Engine (`p43-m1` `9eaebc3`): Zero Unit-Test Pollution & Mathematical Deduplication
- Added `[profile.bdd-coverage]` to `Cargo.toml` (`inherits = "release"`, `opt-level = 1`, `lto = false`, `strip = "none"`, `debug = true`, `debug-assertions = false`, `codegen-units = 16`) and [`scripts/bdd_coverage.py`](../scripts/bdd_coverage.py) (`2,337` LOC, stdlib-only), compiling `bdd-report` (`cfg(test) = false`) once into an isolated target directory with `-C instrument-coverage -Z coverage-options=branch`.
- Executes all three behavior drivers (`in-process`, `cli`, `gui` with `WGPU_BACKEND=vulkan`) sequentially into isolated `.profraw` directories, merges per-driver and deduplicated combined profiles via `llvm-profdata merge -sparse`, and mechanically asserts `covered(combined) == covered(in-process) ∪ covered(cli) ∪ covered(gui)` plus exact unique/shared overlap partitions across every crate and aggregate scope—backed by `22` unit and negative tests in [`scripts/tests/test_bdd_coverage.py`](../scripts/tests/test_bdd_coverage.py) that explicitly reject double-counted totals.

### 2. Zero-Dependency Interactive Dashboard & Offline Ledger Verification (`p43-m2` `3ae6a18`)
- Extended [`scripts/update_progression.py`](../scripts/update_progression.py) with `--coverage-ledger` and offline `--check-coverage-ledger` (validating schema v1, required keys, 20-crate classification, and exact non-double-counting math without invoking LLVM), embedding `DATA.bdd_code_coverage` into [`docs/progression.html`](./progression.html).
- Shipped a vanilla HTML5 Canvas 2D **BDD Code Coverage (Line & Branch)** dashboard inside [`docs/progression.html`](./progression.html) featuring headline KPI cards, a `Core Production (18)` / `All Libraries (20)` scope switch, 3-mode interactive charts (**Backend vs. Deduplicated Combined**, **Unique vs. Shared Coverage Overlap**, **Release History Trend**), and a sortable 20-crate breakdown table, verified by `17` deterministic tests in [`scripts/tests/test_progression_coverage.py`](../scripts/tests/test_progression_coverage.py) (bringing `scripts/tests/` to `51/51` passing).

### 3. Live 3-Backend LLVM `23.1.5` Baseline & Reproducible CI Automation (`p43-m3` `99b7dfb` + `p43-m4` `9df75bb`)
- Captured ChipCutter's first real 3-backend behavior-test-only coverage baseline in [`docs/bdd-coverage.json`](./bdd-coverage.json): **`51.64%` lines** (`93,053 / 180,181`) and **`40.05%` branches** (`15,210 / 37,982`) across `Core 18` (**`49.88%` L / `39.14%` B** across `All 20`) with `100%` of set-union and overlap invariants proven (`0` double-counting).
- Quantified real multi-driver lift: combining `in-process`, `cli`, and `gui` adds **`+3.71 pp` above `gui` alone** and **`+5.27 pp` above `in-process` alone**, while `69.7%` of covered lines (`64,871`) and `75.8%` of covered branches (`11,528`) converge across all three drivers—and immediately pinpointed the highest-headroom crates for future BDD expansion (`chip-gui` `31.16%` L across `59.7k` lines, `chip-mcp` `25.92%`, `chip-cad` `39.56%`, `chip-cli` `41.36%`, `chip-mesh-io` `18.52%`).
- Wired a reproducible `bdd-coverage` job into [`.github/workflows/ci.yml`](../.github/workflows/ci.yml) (`push` to `main` + `workflow_dispatch`) and synchronized `specs/10-roadmap.md`, `specs/12-behavior-testing.md`, `AGENTS.md`, and `DEVELOPMENT.md` with zero `.feature` changes and zero new Rust dependencies.

---

## 4. Prior (`v0.42.0`) Recommendations — Status Scorecard

| # | `v0.42.0` Recommendation | Status | Exact Before → After Evidence (`6d84e03 → 026c0a7`) |
|---:|---|---|---|
| **1** | **Deliver Behavior-Test-Only Line & Branch Coverage Telemetry (Phase 43) & Schedule Next Domain Track from [`BACKLOG.md`](../BACKLOG.md)** | **Phase 43 Delivered (`p43-m1–p43-m4`)!** | Shipped deterministic LLVM `23.1.5` behavior-test-only line & branch coverage engine (`Core 18`: `51.64%` L / `40.05%` B; `0` double-counting), committed ledger (`docs/bdd-coverage.json`), Canvas 2D dashboard in `docs/progression.html`, `bdd-coverage` CI job, and `51/51` Python tests; domain tracks (4-Axis Simultaneous Speed Control `G93`, Progressive STEP Tessellation, Guided Recipes) remain ready in [`BACKLOG.md`](../BACKLOG.md). |
| **2** | **Pre-Touch Modularization of `app/mod.rs` (`2,424` LOC), `pocket2d.rs` (`2,405` LOC), & `envelope.rs` (`2,370` LOC)** | **Untouched (Cleanly Held)** | Phase 43 touched zero `.rs` files (`0` shipped files `> 2,500` LOC); all three files remain at their exact `v0.42.0` footprints and stay #1–#3 on the Phase 44+ pre-touch split watchlist. |
| **3** | **Pull `avg_fn_cx` Back Below `< 4.75` (`4.77` → `<= 4.73`)** | **Deferred to Next Rust Phase** | `avg_fn_cx` remained unchanged at `4.77` (`+0.02` above watch ceiling) during this tooling-only phase; stays queued for the next Rust hygiene/feature sweep. |
| **4** | **Parameterize Recurring Phase 42 Multi-Model & Backplot BDD Steps (`23.08%` → `> 25%`)** | **Deferred (Zero `.feature` Diffs in Ph 43)** | Preserved `0` `.feature` changes under Rule 5 (`120/520` = `23.08%`, `3.18×`, `75.8%` invocations reused); ready to pair with the next BDD feature phase. |
| **5** | **Preserve Release Progression Discipline, Zero-`@ignore` BDD Gate, & CI Hygiene** | **Expanded & Passed 100%** | Added `--check-coverage-ledger` & `bdd-coverage` CI job alongside existing `687/687` 3-driver parity, `--check-step-stats-parity`, `51/51` Python tests, dual `cargo deny` & `clippy`, and mandatory pre-push progression refresh. |

---

## 5. Next Recommendations & Watch-Items Going Into Phase 44+ (`026c0a7` · `v0.43.0` Released)

1. **Schedule 4-Axis Simultaneous Speed Control (`G93`) & Reachability Audit or High-Leverage CAD/Guided-Setup Tracks from [`BACKLOG.md`](../BACKLOG.md):**
   - With Multi-Model/Multi-Body STEP Placement, Standalone G-Code Backplot (`chip-gcode`), Model Inspector Cleanup, and Behavior-Test-Only Line & Branch Coverage (`Core 18: 51.64%` lines / `40.05%` branches) now shipped (`240` Active BDD scenarios, `687/687` 3-driver parity, `58` MCP tools), the highest-leverage next phases in [`BACKLOG.md`](../BACKLOG.md) are:
     - **4-Axis Simultaneous Speed Control (`G93`) & Reachability Audit** (constant-engagement inverse-time feed modulation, eccentric orbital helical finishing, `rotary_2linear` sub-axis vs. empty-air distinction, and `z_part` flank contact smoothing),
     - **Adaptive/Progressive STEP Tessellation & Local Binary Cache** (accelerating large multi-body STEP assemblies built on Phase 42's `step_assembly.rs` / `CadDocument::compose`), or
     - **Guided Operation Setup & Reusable Machining Recipes** / **Live CAD Auto-Reload, Tool Library Interop, & Simulation Video Export**.
2. **Use the Live `docs/bdd-coverage.json` Baseline to Target High-Headroom Crates:**
   - Core CAM/Sim/Post kernels already achieve `65–96%` behavior-test line coverage (`chip-machines` `96.4%`, `chip-geom2d` `84.5%`, `chip-bvh` `80.9%`, `chip-sim` `79.5%` L / `67.6%` B, `chip-post` `75.9%`, `chip-cam` `71.0%`), while **`chip-gui` (`31.16%` L / `20.44%` B across `59,714` lines)**, **`chip-mcp` (`25.92%` L)**, **`chip-cad` (`39.56%` L)**, **`chip-cli` (`41.36%` L)**, and **`chip-mesh-io` (`18.52%` L)** represent the largest verified BDD coverage headroom.
3. **Pre-Touch Modularization of `crates/chip-gui/src/app/mod.rs` (`2,424` LOC), `pocket2d.rs` (`2,405` LOC), & `envelope.rs` (`2,370` LOC):**
   - `app/mod.rs` (`2,424` LOC, `96` fns, `-76` margin) sits closest to the `2,500`-LOC shipped ceiling, followed by `pocket2d.rs` (`2,405` LOC, `-95` margin) and `envelope.rs` (`2,370` LOC, `-130` margin). Extract `app/mod.rs` workspace-mode/backplot/multi-model handlers into sibling `app/` submodules before the next GUI feature touch.
4. **Pull `avg_fn_cx` Back Below `< 4.75` (`4.77` → `<= 4.73`) & Lift BDD Step Reuse Back Above `25%`:**
   - Factor long match arms in `chip-gcode/src/parser.rs`, `chip-gui/src/app/mod.rs`, and `chip-gui/src/panels/setup_inspector/part_placements_card.rs` to pull `avg_fn_cx` below `4.75`, and consolidate Phase 42's repeated backplot/multi-model fixtures onto typed `StepParam` templates in the next BDD feature wave.
5. **Preserve Release Progression Discipline, Live Coverage Ledger Refresh, & CI Hygiene:**
   - Keep `bdd-report --driver all --fail-on-unsupported --fail-on-ignored`, `python3 scripts/bdd_coverage.py --check-invariants --ledger docs/bdd-coverage.json`, `python3 scripts/update_progression.py --check-step-stats-parity --check-coverage-ledger`, `python3 -m unittest discover -s scripts/tests -p 'test_*.py' -v`, and dual `cargo deny` / `clippy` green on every milestone and release, refreshing `docs/bdd-coverage.json` on each Rust-code release to build the multi-release coverage trend line in `docs/progression.html`.
