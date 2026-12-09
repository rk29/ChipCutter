# ChipCutter Project Progression Analysis (`6441f7e` → `5b2fb72` · `v0.41.0`)

> **Companion interactive dashboard:** [progression.html](./progression.html)  
> **Scope analyzed:** All **513** first-parent mainline commits (`6441f7e` → `5b2fb72`, covering **Phase 41 (`p41-m1–p41-m5`, `v0.41.0`)**: Pocket & 3D Clearing Behavioral Completeness, Analytical `FromPreviousTool` 3D Rest, `Waterline3D` `even_stepdowns`, `Pocket2D` finish-wall tangent leads/seam-overlap & `linking_tab_visibility` inspector parity, and `chip-geom2d` courtyard-hole boolean fix through tagged **`v0.41.0`** (`5b2fb72`) — 9 commits since `v0.40.1` `621e2af`, 14 commits since `v0.40.0` `8b392a6`), **5,628** unique blobs (`4,303` `.rs`, `50` `.wgsl`, `323` `.feature`, `952` `.md`)  
> **Time span:** **Nov 17, 2026 01:02 UTC → Dec 09, 2026 07:55 UTC** (**22.3 days**)  
> **Delivery milestones:** **165 / 165** milestones (`M1`–`M145` + `p38-m1`–`p38-m5` + `p39-m1`–`p39-m5` + `p40-m1`–`p40-m5` + `p41-m1`–`p41-m5`), **53** tagged releases (`v0.7.0`–`v0.41.0`: `35` minor, `18` patch), **33** gallery cards (**33** embedded `320×198` JPEG thumbnails, `607.5 KB`; **34** documented / CLI `--sample` slugs), **34** illustrated tutorials (`00`–`33`), **53** MCP tools (`47` core headless + `6` live GUI)

---

## 1. Snapshot Summary at `v0.41.0` (`5b2fb72`)

| Metric | `5b2fb72` (`v0.41.0`) | `Δ` vs `v0.40.1` (`621e2af`) | `Δ` vs `v0.40.0` (`8b392a6`) | Notes |
|---|---:|---:|---:|---|
| **Total Rust SLOC** | **`400,553`** | `+8,411` (`+2.1%`) | `+9,468` (`+2.4%`) | Crossed **400k Rust SLOC** (`445,547` physical `.rs` lines: `321,493` shipped 19 crates + `79,060` `chip-bdd`); Phase 41 added `+2,154` shipped SLOC (`chip-cam`, `chip-gui`, `chip-geom2d`) & `+6,257` `chip-bdd` SLOC |
| **Shipped-Crate Rust SLOC** | `321,493` | `+2,154` (`+0.7%`) | `+3,211` (`+1.0%`) | `19` shipped crates; `16 / 19` crates untouched in Phase 41 (`chip-cam` `+1,836`, `chip-gui` `+274`, `chip-geom2d` `+44` — of which `+1,523` is new unit/integration tests and only `+631` is net shipped production SLOC) |
| **BDD Harness (`chip-bdd`) SLOC** | `79,060` | `+6,257` (`+8.6%`) | `+6,257` (`+8.6%`) | Added modular `steps/cam_2d/pocket_strategies.rs`, `steps/cam_rotary/open_pocket_stubs.rs`, `steps/cam_3d/{adaptive_roughing,waterline_steps}.rs`, `steps/gui/pocket_inspector.rs`, `steps/contextual/passes_pocket2d.rs`, & `p41_negative_tests.rs` |
| **WGSL Shader SLOC** | `6,958` | `±0` (`0.0%`) | `±0` (`0.0%`) | Across `7` `.wgsl` compute & render shaders — **WebGPU `8/8` storage-buffer ceiling & Windows DX12/FXC hardening preserved untouched** |
| **Gherkin `.feature` Specs** | `2,180` SLOC | **`+226`** (`+11.6%`) | **`+226`** (`+11.6%`) | **`79`** `.feature` files (`+5`) · **`222`** active scenarios (`+20`), **`0` `@ignore`**, `0` `@disabled` (`7.03` avg steps/scenario) |
| **Docs & Specs Lines** | `27,308` | `+460` (`+1.7%`) | `+465` (`+1.7%`) | Non-empty Markdown lines across `docs/`, `skills/`, `specs/`, `plans/`, `behavior/`, `BACKLOG.md`, `PLANNING.md`, & root docs |
| **Source Files** | `671` | **`+8`** (`+1.2%`) | **`+8`** (`+1.2%`) | `664` `.rs` + `7` `.wgsl` (plus `79` `.feature` = `750` code/spec files) |
| **Workspace Crates** | `20` | `±0` | `±0` | `4` (M1) → `10` (M7) → `13` (M50) → `18` (`v0.27.x`) → `19` (`chip-bdd`) → **`20`** (`chip-mcp`); **`0` `cargo deny` warnings** (default + `flatpak-portal`) |
| **Design Surface** | `10` traits · `1,630` types · `8,813` fns | `±0` · `+13` · `+177` | `±0` · `+13` · `+187` | Focused 3D rest/waterline/pocket helpers, `linking_tab_visibility` struct, & BDD verification helpers; average function length **`45.5` SLOC/fn** |
| **Automated Tests** | `974` `#[test]` + `222` BDD scenarios | **`+32`** / **`+20`** | **`+35`** / **`+20`** | **`1,196`** distinct tests (`831` shipped `#[test]` + `143` `chip-bdd` meta-tests + `222` BDD scenarios; `+12` Python progression parity unit tests in `scripts/tests/`); `docs_samples_parity` **`8/8`** |
| **3-Driver BDD Parity** | **`636 / 636`** (`0` NYS · `0` `@ignore`) | **`+59` runs** | **`+59` runs** | `222/222` in-process · `193/193` CLI (`29` `@gui`/desktop N/A) · `221/221` GUI (`1` CLI-only N/A); enforced in `--release` CI/release gate with `--fail-on-unsupported --fail-on-ignored` |
| **BDD Step Reuse (Template-Aware)** | **`117 / 453` (`25.83%`)** · `1,561` steps · **`3.45×`** | `+1` reused (`-1.5 pp` · **`+0.20×`**) | `+1` reused (`-1.5 pp` · **`+0.20×`**) | **`69`** parameterized templates (**`81`** global `kebab-case` `StepParam` enums / **`433`** variants) match **`934`** invocations (`59.8%`); **`1,225 / 1,561` (`78.5%`, `+0.9 pp`)** of all invocations reuse canonical steps while single-use `Given`s grew only **`34 → 35` (`+1`)** across `20` new scenarios (Rust↔Python parity verified)! |
| **BDD Behavioral Coverage** | **`79` features · `222` scen · `0.95`/kLOC** | **`+5`** · **`+20`** · **`+0.08`/kLOC** | **`+5`** · **`+20`** · **`+0.08`/kLOC** | `2.81` scen/feature · `7.03` steps/scen across `9` functional areas (`cam` `46.8%`, `setups` `15.8%`, `gui` `12.2%`, `cad` `6.3%`, `simulation` `5.4%`, `post` `4.5%`, `sketches` `4.1%`, `project` `3.6%`, `automation` `1.4%`) |
| **Verification SLOC** | `168,980` (`41.6%` of Rust) | **`+8,006`** (`+1.0 pp`) | **`+8,712`** (`+1.1 pp`) | `87,740` unit/integration test SLOC (`21.9%`, `+1,523`) + `79,060` `chip-bdd` (`+6,257`) + `2,180` `.feature` (`+226`) — **`0.72:1`** verification-to-production ratio (`233,753` prod SLOC) |
| **Cyclomatic Complexity** | `41,672` total · **`4.73`** avg/fn | `+962` · **`+0.02`** | `+1,076` · **`+0.02`** | Held firmly below the `< 4.75` ceiling (**`4.73`**) |
| **Max Prod File LOC (shipped)** | **`2,405`** (`pocket2d.rs`) | `+35` | `+35` | **`-45.3%` below historical peak (`4,399`)**; **`0` shipped files exceed `2,500` LOC** (`pocket2d.rs` `2,405` LOC / `-95` margin, `envelope.rs` `2,370` LOC / `-130` margin) |
| **P95 / Avg Prod File LOC** | **`1,682`** / **`669.4`** | **`±0`** / `+3.8` | `+6` / `+5.5` | P95 held completely flat at `1,682` LOC; `pocket2d.rs` (`2,405` LOC) is the top Phase 42 modularization candidate alongside `envelope.rs` (`2,370` LOC) |
| **Max `chip-bdd` File LOC** | **`2,044`** (`chip-bdd/src/tests.rs`) | **`±0`** | **`±0`** | **`0` `chip-bdd` files exceed `2,500` LOC** across `159` harness `.rs` files (`456` LOC headroom) |
| **Largest File Overall** | **`2,936`** (`project_integration.rs`) | **`±0`** | **`±0`** | Traditional integration test file (`crates/chip-project/tests/project_integration.rs`, `25` tests) |
| **LLM Token Usage** | **`5.71B`** @HEAD · **`5.71B`** ledger · **`96.0%`** hit | `+93.7M` (`+508.6K` out) | `+147.8M` (`+852.0K` out) | `25,293` calls through `5b2fb72` (`37.26M` out, `5.45B` cache read, `227.7M` in); full aggregate ledger ([`token-usage.json`](./token-usage.json)) reaches **`5.71B`** total / **`37.26M`** out (`25,295` calls, **`93.0` out tok/SLOC**) across `23` active UTC days |

> **Methodology note:** Extracted deterministically across all `513` first-parent commits (`6441f7e → 5b2fb72`) via [`scripts/update_progression.py`](../scripts/update_progression.py) using the same stateful Rust/WGSL comment+string lexer, brace-matched inline `#[cfg(test)] mod` scanner, template-aware BDD step canonicalization matching `chip-bdd`'s `StepRegistry` (`--check-step-stats-parity` passes 100% against `bdd-report --step-stats --json`), and per-area BDD behavioral coverage extraction (`behavior/<area>/*.feature`). `Δ vs v0.40.1` (`621e2af`) isolates the `9` commits of **Phase 41 (`v0.41.0`)** (`940d8c9..5b2fb72`: `v0.40.1` progression sync, Phase 41 plan + 20 incoming `@ignore` scenarios `72c5d09`, kernel/UI parity implementation `p41-m1` `657901d`, Pocket2D/rotary BDD `p41-m2` `51c6ab6`, Adaptive3D BDD + `chip-geom2d` courtyard-hole boolean fix `p41-m3` `19b6ac3`, Waterline3D + pocket inspector parity BDD `p41-m4` `ecca1ea`, Phase 41 spec sync `p41-m5` `bde0854`, backlog additions `abf925e`, and version bump `5b2fb72`). Combined Rust verification SLOC (`87,740` unit/integration + `79,060` `chip-bdd` = **`166,800`**, **`41.6%`** of all Rust SLOC) — or **`168,980` SLOC** including Gherkin `.feature` files — guards `233,753` SLOC of shipped non-test Rust code (a **`0.72:1`** verification-to-production ratio).

---

## 2. Progression Over Time

### Daily Velocity & Quality Trajectory (Nov 17 – Dec 9, 2026)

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
| **2026-12-09** | **15** | **+9,468** | **400,553** | **+5 (`165`)** | **974** | **222** | **21.9%** | **41.6%** | **4.73** | **2,405** | **1,682** |

### 20-Crate Architecture Breakdown at `v0.41.0` (`5b2fb72`)

| Crate | `5b2fb72` SLOC | Share | `Δ` vs `621e2af` (`v0.40.1`) | Primary Change in `v0.41.0` (`940d8c9 → 5b2fb72`) |
|---|---:|---:|---:|---|
| **`chip-gui`** | **99,028** | **24.7%** | **`+274`** | `p41-m1` (`657901d`) wired `linking_tab_visibility` & cleaned up `Pocket2D` / `Adaptive3D` / `Waterline3D` inspector parity across `linking_tab.rs`, `passes_tab/mod.rs`, & `passes_tab/surface_3d.rs` |
| **`chip-bdd`** | **79,060** | **19.7%** | **`+6,257`** | `p41-m2–p41-m4` added 20 Active scenarios (`636/636` 3-driver parity, `0` NYS, `0` `@ignore`) across modular `steps/cam_2d/pocket_strategies.rs`, `steps/cam_rotary/open_pocket_stubs.rs`, `steps/cam_3d/{adaptive_roughing,waterline_steps}.rs`, `steps/gui/pocket_inspector.rs`, `steps/contextual/passes_pocket2d.rs`, & `p41_negative_tests.rs` |
| **`chip-cam`** | **63,760** | **15.9%** | **`+1,836`** | `p41-m1` (`657901d`) implemented `Adaptive3D` analytical `FromPreviousTool` Minkowski rest subtraction (`adaptive3d.rs`), wired `Waterline3D` `even_stepdowns` (`waterline3d.rs`), added `Pocket2D` finish-wall tangent leads & seam-overlap (`pocket2d.rs`), & locked invariants in `tests/p41_parity.rs` (`+672` LOC) |
| `chip-cli` | 28,329 | 7.1% | `±0` | Stable (all 21 golden G-code headers & CLI reference synced to `0.41.0`) |
| `chip-project` | 24,726 | 6.2% | `±0` | Stable |
| `chip-stock` | 23,396 | 5.8% | `±0` | Stable |
| `chip-cad` | 13,202 | 3.3% | `±0` | Stable |
| `chip-mcp` | 12,048 | 3.0% | `±0` | Stable |
| `chip-sim` | 11,122 | 2.8% | `±0` | Stable (validated all 20 new Phase 41 2.5D/3D/rotary scenarios crash-free) |
| `chip-demos` | 8,884 | 2.2% | `±0` | Stable |
| `chip-tools` | 8,778 | 2.2% | `±0` | Stable |
| `chip-machines` | 5,060 | 1.3% | `±0` | Stable |
| `chip-sketch` | 4,772 | 1.2% | `±0` | Stable |
| `chip-post` | 3,900 | 1.0% | `±0` | Stable |
| **`chip-geom2d`** | **3,347** | **0.8%** | **`+44`** | `p41-m3` (`19b6ac3`) fixed courtyard-hole preservation in `region::union_simple_ccw_loops` exposed by 3D Adaptive `FromPrecedingOperations` swept coverage around a boss (`+34` test SLOC) |
| `chip-fixtures` | 3,155 | 0.8% | `±0` | Stable |
| `chip-bvh` | 2,790 | 0.7% | `±0` | Stable |
| `chip-math` | 2,506 | 0.6% | `±0` | Stable |
| `chip-cl` | 1,476 | 0.4% | `±0` | Stable |
| `chip-mesh-io` | 1,214 | 0.3% | `±0` | Stable |

### `v0.40.1` → `v0.41.0` Commit-by-Commit Audit (`940d8c9..5b2fb72`, 9 Commits)

| Commit | Track / MS | Δ Rust SLOC (Phys) | Δ `.rs` Files | Δ `#[test]` (Test SLOC) | Δ BDD (`@ignore`) | BDD Reuse (`Unique` · `Ratio`) | Avg Cx/Fn | Max Prod / Max BDD | Key Engineering Changes |
|---|---|---:|---:|---:|---:|---:|---:|---:|---|
| `940d8c9` | Prog Docs | `±0` (`±0`) | `±0` | `±0` (`+0`) | `±0` (`0`) | `27.3%` (`425` · `3.25×`) | `4.71` | `2,370` / `2,044` | Updated progression dashboard, aggregate token ledger, & analysis for `v0.40.1` |
| `72c5d09` | Ph 41 Plan | `±0` (`±0`) | `±0` | `±0` (`+0`) | `±0` (`20`) | `24.0%` (`492` · `3.17×`) | `4.71` | `2,370` / `2,044` | Scheduled Phase 41 (`plans/p041-pocket-3d-clearing-bdd/`, `specs/10-roadmap.md`) & authored `20` incoming `@ignore` scenarios across `5` new `.feature` files |
| `657901d` | **`p41-m1`** | `+2,110` (`+2,259`) | `+1` | `+10` (`+1,489`) | `±0` (`20`) | `24.0%` (`492` · `3.17×`) | `4.72` | `2,405` / `2,044` | Implemented `Adaptive3D` analytical `FromPreviousTool` Minkowski rest subtraction, wired `Waterline3D` `even_stepdowns`, added `Pocket2D` finish-wall tangent leads/seam-overlap & `linking_tab_visibility` inspector cleanup, & added `chip-cam/tests/p41_parity.rs` |
| `51c6ab6` | **`p41-m2`** | `+2,951` (`+3,235`) | `+4` | `+10` (`+0`) | **`+9`** (`11`) | `25.3%` (`470` · `3.32×`) | `4.73` | `2,405` / `2,044` | Implemented and untagged `8` `Pocket2D` strategy + `1` rotary open-pocket holding-stub BDD scenarios across InProcess/CLI/GUI + Rule 4 negative tests in `p41_negative_tests.rs` |
| `19b6ac3` | **`p41-m3`** | `+1,361` (`+1,518`) | `+1` | `+6` (`+34`) | **`+5`** (`6`) | `25.3%` (`463` · `3.37×`) | `4.73` | `2,405` / `2,044` | Implemented and untagged `5` `Adaptive3D` strategy & analytical rest BDD scenarios (`stepped-sloped-dome`, `closed-cavity-mold`) & fixed `chip_geom2d::region::union_simple_ccw_loops` courtyard-hole boolean bug |
| `ecca1ea` | **`p41-m4`** | `+1,989` (`+2,245`) | `+2` | `+6` (`+0`) | **`+6`** (`0`) | **`25.8%` (`453` · `3.45×`)** | `4.73` | `2,405` / `2,044` | Implemented and untagged `5` `Waterline3D` + `1` `@gui` pocket inspector parity BDD scenarios, burning `@ignore` down to `0` (`222` Active, `636/636` 3-driver parity) |
| `bde0854` | **`p41-m5`** | `±0` (`±0`) | `±0` | `±0` (`+0`) | `±0` (`0`) | `25.8%` (`453` · `3.45×`) | `4.73` | `2,405` / `2,044` | Synced Phase 41 overview, `specs/05-operations.md`, `specs/08-ui-viewport.md`, `specs/10-roadmap.md`, & `specs/12-behavior-testing.md` |
| `abf925e` | Backlog | `±0` (`±0`) | `±0` | `±0` (`+0`) | `±0` (`0`) | `25.8%` (`453` · `3.45×`) | `4.73` | `2,405` / `2,044` | Added `BACKLOG.md` §3.3 (Multi-Model Projects & Multi-Body STEP Part Placement) and §8.1 (Remove setup-scoped Orientation & Placement panel from Model Properties inspector) |
| `5b2fb72` | **`v0.41.0`** | `±0` (`±0`) | `±0` | `±0` (`+0`) | `±0` (`0`) | **`25.8%` (`453` · `3.45×`)** | **`4.73`** | **`2,405`** / **`2,044`** | Bumped workspace/CLI docs/21 golden G-code headers/metainfo to `0.41.0` and tagged **`v0.41.0`** (`53`rd release; full `fmt`, dual `clippy`, dual `deny`, workspace tests, `636/636` 3-driver `--release` BDD, & parity green) |

#### Top 10 Shipped Production `.rs` Files at `v0.41.0` (`0` Above `2,500` Ceiling!)

| Rank | File | Physical LOC | SLOC | Fns | Inline Test SLOC | Status vs `2,500` Ceiling |
|---:|---|---:|---:|---:|---:|---|
| 1 | `crates/chip-cam/src/strategies/pocket2d.rs` | **2,405** | 2,218 | 28 | `258` | **Below ceiling (`-95` margin)** — grew `+405` LOC in `p41-m1` (finish-wall tangent leads & seam-overlap); **top Phase 42 modularization candidate** |
| 2 | `crates/chip-tools/src/envelope.rs` | **2,370** | 2,162 | 50 | `651` | **Below ceiling (`-130` margin)** — unchanged across `v0.39.0`–`v0.41.0` (`30.1%` inline `mod tests` — top test-extraction candidate) |
| 3 | `crates/chip-stock/src/gpu/tridexel.rs` | **2,260** | 2,077 | 37 | `102` | Below ceiling (`-240` margin) — unchanged across `v0.39.0`–`v0.41.0` |
| 4 | `crates/chip-machines/src/builtin_machines/carvera.rs` | **2,219** | 2,143 | 11 | `0` | Below ceiling (`-281` margin) — machine catalog & harmonized tools |
| 5 | `crates/chip-gui/src/panels/machine_manager.rs` | **2,193** | 2,062 | 20 | `590` | Below ceiling (`-307` margin; `28.6%` inline `mod tests`) |
| 6 | `crates/chip-gui/src/viewport/sim_gpu_render/render_handle.rs` | **2,136** | 1,917 | 38 | `1,216` | Below ceiling (`-364` margin; `63.4%` inline `mod tests`) |
| 7 | `crates/chip-gui/src/panels/setup_inspector/stock_tab.rs` | **2,130** | 2,048 | 19 | `1,002` | Below ceiling (`-370` margin; `48.9%` inline `mod tests`) |
| 8 | `crates/chip-gui/src/app/mod.rs` | **2,050** | 1,849 | 88 | `155` | Below ceiling (`-450` margin) |
| 9 | `crates/chip-cli/src/commands/sketch.rs` | **2,050** | 1,794 | 24 | `0` | Below ceiling (`-450` margin; pure-prod CLI sketch commands) |
| 10 | `crates/chip-gui/src/panels/settings.rs` | **2,049** | 1,942 | 17 | `656` | Below ceiling (`-451` margin; `33.8%` inline `mod tests`) |

#### Top 6 Traditional Integration / Unit Test Files & Top 6 `chip-bdd` Harness Files (`0` `chip-bdd` Above `2,500`!)

| Category | Rank | File | Physical LOC | SLOC | Notes |
|---|---:|---|---:|---:|---|
| **Rust Tests** | 1 | `crates/chip-project/tests/project_integration.rs` | **2,936** | 2,663 | `25` tests — largest file overall (unchanged in `v0.41.0`) |
| **Rust Tests** | 2 | `crates/chip-stock/tests/gpu_parity.rs` | **2,881** | 2,610 | `17` tests — CPU/GPU heightmap & Tri-Dexel parity |
| **Rust Tests** | 3 | `crates/chip-sim/tests/driver_tests.rs` | **2,660** | 2,477 | `15` tests — simulation driver & metrology invariants |
| **Rust Tests** | 4 | `crates/chip-cam/tests/strategies_invariants.rs` | **2,660** | 2,468 | `18` tests — 2.5D/3-axis/4th-axis & U-channel open-pocket invariants |
| **Rust Tests** | 5 | `crates/chip-gui/src/panels/operation_inspector/tests.rs` | **2,648** | 2,461 | `10` tests — inspector UI state coverage |
| **Rust Tests** | 6 | `crates/chip-sim/tests/sim_integration.rs` | **2,436** | 2,191 | `18` tests — end-to-end simulation integration & rotary metrology |
| **`chip-bdd`** | 1 | `crates/chip-bdd/src/tests.rs` | **2,044** | 1,831 | **Largest `chip-bdd` file (`-456` below `2,500` ceiling!)** — unchanged in `v0.41.0` |
| **`chip-bdd`** | 2 | `crates/chip-bdd/src/steps/gui/browser_and_undo.rs` | **1,940** | 1,722 | GUI workspace, undo/redo, & multi-agent status bar steps |
| **`chip-bdd`** | 3 | `crates/chip-bdd/src/builders/model_archetypes.rs` | **1,906** | 1,756 | Procedural B-Rep & 3D mold/dome archetypes (`+527` LOC in Phase 41; `-594` below ceiling) |
| **`chip-bdd`** | 4 | `crates/chip-bdd/src/steps/sketches.rs` | **1,866** | 1,689 | Sketch, vector import, & text step bindings |
| **`chip-bdd`** | 5 | `crates/chip-bdd/src/steps/contextual/passes_rotary.rs` | **1,764** | 1,627 | Contextual operation-pass & rotary modifier step builders (`+110` LOC; `-736` below ceiling) |
| **`chip-bdd`** | 6 | `crates/chip-bdd/src/builders/world_context.rs` | **1,498** | 1,395 | Contextual `BddWorld` setup/op cursor builder (`-1,002` below ceiling) |

---

### BDD Behavioral Coverage & Functional-Area Breakdown (`v0.41.0` `5b2fb72`)

Tracked deterministically in [`scripts/update_progression.py`](../scripts/update_progression.py) and [`docs/progression.html`](./progression.html): `79` `.feature` files (`+5`), `222` active scenarios (`+20`, `0` `@ignore`, `0` `@disabled`), `2.81` scenarios/feature, `7.03` steps/scenario, and **`0.95` active scenarios / kLOC** (`+0.08`/kLOC) across `233,753` shipped production SLOC:

| Functional Area | `.feature` Files | Active Scenarios | Share | Step Invocations | Avg Steps / Scenario |
|---|---:|---:|---:|---:|---:|
| **`cam`** | `28` (`+4`) | **`104`** (`+19`) | **`46.8%`** | `849` | `8.16` |
| **`setups`** | `13` | **`35`** | **`15.8%`** | `257` | `7.34` |
| **`gui`** | `13` (`+1`) | **`27`** (`+1`) | **`12.2%`** | `169` | `6.26` |
| **`cad`** | `8` | `14` | `6.3%` | `46` | `3.29` |
| **`simulation`** | `4` | `12` | `5.4%` | `85` | `7.08` |
| **`post`** | `5` | `10` | `4.5%` | `64` | `6.40` |
| **`sketches`** | `4` | `9` | `4.1%` | `36` | `4.00` |
| **`project`** | `3` | `8` | `3.6%` | `35` | `4.38` |
| **`automation`** | `1` | `3` | `1.4%` | `20` | `6.67` |
| **Total** | **`79`** | **`222`** (`0` `@ignore` · `0` `@disabled`) | **`100.0%`** | **`1,561`** | **`7.03`** |

---

### BDD Step Reuse Breakdown (Phase 28 Launch → `v0.41.0` `5b2fb72`)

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
| **`ecca1ea` / `5b2fb72` (`v0.41.0`, Phase 41)** | **`1,561`** | **`453`** | **`117`** | **`25.83%`** | **`3.45×`** | **Contextual BDD stress-test across `+20` complex Pocket2D / Adaptive3D / Waterline3D / Inspector scenarios (`+180` invocations): reuse ratio hit an all-time high of `3.45×` (`+0.20×`), `1,225 / 1,561` (`78.5%`, `+0.9 pp`) of all invocations reuse canonical steps, `69` templates (`81` `StepParam` enums / `433` variants) match `934` inv (`59.8%`), and single-use `Given`s grew only `34 → 35` (`+1`) while `+27` new domain-specific `Then` verification assertions drove the `+28` unique delta (exact baseline `152/816` = `18.63%`, `1.91×`)!** |

#### Top 10 Reused Canonical BDD Steps at `v0.41.0` (`5b2fb72` · `117` Reused Steps = `1,225 / 1,561` = `78.5%` of Invocations)

| Rank | Type | Kind | Canonical Step / Parameterized Template | Uses | Share |
|---:|:---:|---|---|---:|---:|
| 1 | **`[T]`** | `Given` | `a {op:CamOpKind} operation with a {cutter:CutterClass} cutter` | **147×** | `9.4%` |
| 2 | **`[T]`** | `Given` | `a {kind:SetupKind} setup with {stock:StockPreset} stock` | **138×** | `8.8%` |
| 3 | **`[T]`** | `Given` | `the operation uses {modifier:OpPassModifier}` | **119×** | `7.6%` |
| 4 | `[L]` | `When` | `I generate toolpaths for the setup` | **107×** | `6.9%` |
| 5 | **`[T]`** | `Given` | `a {model:ModelArchetype} 3D model` | **93×** | `6.0%` |
| 6 | **`[T]`** | `When` | `I run {mode:StockSimMode} stock simulation` | **79×** | `5.1%` |
| 7 | **`[T]`** | `Then` | `{engine:SimScope} stock simulation reports zero {outcome:SimCleanOutcome}` | **50×** | `3.2%` |
| 8 | **`[T]`** | `Given` | `a {op:CamOpKind} operation` | **27×** | `1.7%` |
| 9 | **`[T]`** | `Then` | `project validation reports {outcome:ValidationOutcome}` | **23×** | `1.5%` |
| 10 | `[L]` | `When` | `I validate the project` | **20×** | `1.3%` |

*(Legend: `[T]` = typed parameterized template; `[L]` = literal canonical step. Eight of the top 10 most-reused steps are typed parameterized templates — and the top five contextual `Given` templates alone account for `524` composed invocations across `cam`, `setups`, `simulation`, and `post`, absorbing nearly all `+20` Phase 41 scenario setups without creating new monolithic `Given` steps!)*

---

### LLM Token Usage Breakdown (`2026-11-17` → `2026-12-09` · Aggregate Numeric Ledger)

Tracked deterministically in the privacy-safe aggregate ledger [`docs/token-usage.json`](./token-usage.json) (strictly numeric UTC-hourly and per-model counters; zero host paths, conversation IDs, titles, or prompts), protected by the 3-way workspace attribution guard, and aligned onto commits and tagged release windows via proportional intra-hour UTC interpolation in [`scripts/update_progression.py`](../scripts/update_progression.py):

- **Cumulative Totals (Full Ledger through `2026-12-09T07`, `23` active UTC days):** **`5.71B`** total tokens (`5,714,895,894`) across **`25,295`** model calls — split into **`5.45B`** prompt cache-read tokens (**`96.0%`** prompt cache hit ratio), **`227.7M`** uncached input tokens, and **`37.26M`** output tokens. (Commit-aligned cumulative at `v0.41.0` `5b2fb72` `07:55 UTC`: `5.71B` total / `37.26M` output / `25,293` calls.)
- **Code Generation Efficiency:** **`93.0` output tokens / Rust SLOC** (`-0.7` vs `v0.40.1`; `~14.3K` total tokens / Rust SLOC; `~662` non-cached input + output tokens / Rust SLOC thanks to `96.0%` cache reuse), reflecting shipped production code (`321,493` SLOC), the `169.0k`-SLOC test/BDD verification suite, plus specs, plans, and tutorials.
- **Peak Daily & Recent Spend:** Peak day remains **`2026-12-06`** (`957.2M` total, `7.16M` output, `4,807` calls, `96.5%` cache hit). **`v0.41.0`**'s 9-commit Phase 41 window (`940d8c9..5b2fb72`, delivering analytical `Adaptive3D` Minkowski rest, `Waterline3D` `even_stepdowns`, `Pocket2D` finish-wall tangent leads/seam-overlap & inspector parity, `chip-geom2d` courtyard-hole boolean fix, `+20` 3-driver BDD scenarios, & full release verification) consumed **`93.7M`** total / **`508.6K`** output (`401` calls, **`95.7%`** cache hit — just `60.5` output tokens per net new Rust SLOC!).

#### Cumulative Per-Model Breakdown

| Model | Calls | Uncached Input | Cache Read | Output | Total Tokens | Share |
|---|---:|---:|---:|---:|---:|---:|
| `gemini-4-neon-high` | `23,449` | `202.4M` | `5.03B` | `34.25M` | **`5.26B`** | **`92.08%`** |
| `gemini-4-carbon-medium` | `1,523` | `17.1M` | `362.8M` | `2.28M` | **`382.2M`** | `6.69%` |
| `unspecified` *(Day-1 legacy & compaction checkpoints)* | `297` | `8.15M` | `61.0M` | `721.6K` | **`69.8M`** | `1.22%` |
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
| **`v0.37.1`** | Full legacy BDD split (32 files), workholding polish, token UI, Flatpak (`10` commits) | `978` | `1.37M` | **`197.7M`** | `96.8%` | `+1,749` |
| **`v0.38.0`** | Planning reorg + `p38-m1–p38-m5` finish heatmap, MCP sessions/revival, BDD convergence, DX12/FXC GPU fix (`11` commits) | `864` | `1.17M` | **`180.7M`** | `95.3%` | `+8,345` |
| **`v0.40.0`** | `p40-m1–p40-m5` composable contextual BDD builders, global `kebab-case` enums, & `chip-math` precision fix (`9` commits) | `556` | `927.7K` | **`142.0M`** | `96.3%` | `+2,984` |
| **`v0.39.0`** | Carvera built-in G28/M2 posts + `p39-m1–p39-m5` parameterized BDD templates & coverage telemetry (`10` commits) | `601` | `828.2K` | **`109.8M`** | `95.3%` | `+5,974` |
| **`v0.41.0`** | `p41-m1–p41-m5` Analytical `Adaptive3D` rest, `Waterline3D` `even_stepdowns`, `Pocket2D` finish-wall leads, `chip-geom2d` fix, & `+20` BDD scenarios (`9` commits) | `401` | `508.6K` | **`93.7M`** | **`95.7%`** | **`+8,411`** |
| **`v0.40.1`** | Open-pocket U/L-channel B-Rep edge detection, free-air stock clearance, & 4th-axis rotary holding-stub guard (`5` commits) | `356` | `343.4K` | **`54.1M`** | `94.1%` | `+1,057` |

---

## 3. Key Engineering Conclusions (`621e2af` → `5b2fb72` · `v0.41.0` Phase 41)

### 1. Kernel & Inspector Parity (`p41-m1` `657901d`): Analytical 3D Rest, Even Waterline Stepdowns, & Pocket2D Finish-Wall Leads
- **`Adaptive3D` Analytical `FromPreviousTool` Minkowski Rest (`crates/chip-cam/src/strategies/adaptive3d.rs`):** Implemented exact per-Z-slice Minkowski coverage subtraction from a larger prior tool diameter so 3D Adaptive rest roughing targets strictly uncut corners and valleys instead of re-cutting cleared air.
- **`Waterline3D` `even_stepdowns` & `Pocket2D` Finish-Wall Geometry (`waterline3d.rs`, `pocket2d.rs`):** Wired `even_stepdowns` uniform Z-level distribution in `Waterline3D`, added tangent lead-in/lead-out transitions and configurable `finish_wall_seam_overlap_mm` on `Pocket2D` finish walls, and locked all three behaviors with `crates/chip-cam/tests/p41_parity.rs` (`+672` LOC, `+10` `#[test]` functions).
- **Inspector Control Parity (`crates/chip-gui/src/panels/operation_inspector/`):** Extracted explicit `linking_tab_visibility` rules and aligned `Pocket2D`, `Adaptive3D`, and `Waterline3D` passes/linking tabs so irrelevant parameters stay hidden while active controls match kernel semantics identically across GUI and CLI.

### 2. Real Geometry Bug Caught Directly by Phase 41 BDD (`p41-m3` `19b6ac3`): `chip-geom2d` Courtyard-Hole Boolean Fix
- Implementing the 3D Adaptive `FromPrecedingOperations` rest scenario on a bossed cavity exposed a subtle 2D boolean bug in `crates/chip-geom2d/src/region.rs` (`union_simple_ccw_loops`), where uniting overlapping swept regions enclosing an interior island could drop the enclosed courtyard hole.
- Fixed `union_simple_ccw_loops` (`+44` SLOC including `+34` dedicated test SLOC) to preserve interior courtyard holes faithfully, validating the core engineering thesis of behavioral BDD testing across real 3D/2.5D CAM workflows.

### 3. Contextual BDD Architecture Stress-Test (`p41-m2–p41-m4`): `+20` Complex Scenarios, Only `+1` Single-Use `Given`!
- Delivered **`+20` new Active BDD scenarios** across `5` new `.feature` files (`behavior/cam/pocket_2d_strategies.feature`, `rotary_open_pocket_holding_stubs.feature`, `adaptive_3d_roughing.feature`, `waterline_3d_machining.feature`, and `behavior/gui/pocket_inspector_parity.feature`), expanding total coverage to **`222` Active scenarios across `79` features (`636 / 636` 3-driver runs, `0` `@ignore`, `0` NYS)** and lifting coverage density from **`0.87 → 0.95` active scenarios / kLOC**.
- Every new scenario composed cleanly on Phase 40's `WorldCursor`, `ModelFeatures`, and `ContextSimPlan` with strictly lowercase ASCII `kebab-case` `StepParam` variants (`81` enums / `433` variants, `0` unused bindings, `0` unused variants): **single-use `Given`s grew only `34 → 35` (`+1`) across `+180` new step invocations**, while overall **reuse ratio climbed `3.25× → 3.45×`** and **reused invocation share rose `77.6% → 78.5%` (`1,225 / 1,561`)** with `69` templates matching `934` invocations (`59.8%`).
- Every new assertion module was paired with Rule 4 negative assertion unit tests in `crates/chip-bdd/src/p41_negative_tests.rs` (`+22` new `chip-bdd` meta-tests → `143` total), guaranteeing assertions fail cleanly on broken toolpaths.

### 4. Codebase Crosses 400k Rust SLOC With Zero Ceiling Breaches (`0` Files `> 2,500` LOC)
- ChipCutter crossed **`400,553` Rust SLOC** (`1,196` distinct automated tests, `41.6%` verification share / `0.72:1` verif-to-prod ratio) while holding **`avg_fn_cx` at `4.73` (`< 4.75`)**, P95 production file size completely flat at **`1,682` LOC**, `0` shipped production files `> 2,500` LOC, and `0` `chip-bdd` files `> 2,500` LOC (`max_bdd` flat at `2,044` LOC across `159` files).
- Notably, adding finish-wall tangent leads/seam-overlap pushed `crates/chip-cam/src/strategies/pocket2d.rs` to **`2,405` LOC (`-95` headroom)**, overtaking `envelope.rs` (`2,370` LOC) as the #1 shipped production file to split before its next feature touch.

---

## 4. Prior (`v0.40.0` / `v0.40.1`) Recommendations — Status Scorecard

| # | `v0.40.0` / `v0.40.1` Recommendation | Status | Exact Before → After Evidence (`621e2af → 5b2fb72`) |
|---:|---|---|---|
| **1** | **Schedule 4-Axis Simultaneous Speed Control (`G93`) & Reachability Audit (`BACKLOG.md` §7.1–§7.2)** | **Queued for Phase 42** | Deferred cleanly while Phase 41 closed high-priority `Pocket2D` / `Adaptive3D` / `Waterline3D` behavioral & analytical-rest completeness (directly following `v0.40.1`'s open-pocket fixes). Remains ready in [`BACKLOG.md`](../BACKLOG.md) §7.1–§7.2. |
| **2** | **Advance High-Leverage CAD Prep, Verification, Guided Setup, & Multi-Model Tracks (`BACKLOG.md` §1–§4)** | **Expanded & Queued** | Preserved cleanly and enriched in [`BACKLOG.md`](../BACKLOG.md) (`abf925e`) with **§3.3 Multi-Model Projects & Multi-Body STEP Part Placement** and **§8.1 Model Properties Inspector UX Cleanup**. |
| **3** | **Extract Inline Tests From `crates/chip-tools/src/envelope.rs` Before Next Tool-Geometry Touch** | **Deferred cleanly (Watchlist +1)** | `envelope.rs` stayed flat at **`2,370` LOC** (`-130` margin, untouched in Phase 41), while `crates/chip-cam/src/strategies/pocket2d.rs` rose to **`2,405` LOC** (`-95` margin, `258` inline test SLOC); **`0` shipped files `> 2,500`** held, with both queued for pre-feature splits. |
| **4** | **Enforce Contextual BDD & `kebab-case` Discipline Across All New Scenarios** | **Completed & Proven (`p41-m2–p41-m4`)** | Authored **`+20` new scenarios** (`+180` invocations, `636/636` 3-driver parity, `0` `@ignore`, `0` NYS) purely on `WorldCursor`/`ModelFeatures`/`ContextSimPlan` and `81` lowercase `kebab-case` `StepParam` enums (`433` variants) — holding single-use `Given`s at **`35` (`+1`)** and lifting reuse ratio **`3.25× → 3.45×`** (`78.5%` inv reused)! |
| **5** | **Preserve `avg_fn_cx < 4.75`, Release Progression Discipline, & CI Parity Gates** | **Passed (`940d8c9..5b2fb72`)** | Held **`avg_fn_cx` at `4.73`** (`< 4.75`), passed `bdd-report --driver all --fail-on-unsupported --fail-on-ignored` (`636/636`), `--check-step-stats-parity`, `0` unused bindings/variants, `0` `cargo deny` warnings (default + `flatpak-portal`), and executed the mandatory pre-push progression refresh. |

---

## 5. Next Recommendations & Watch-Items Going Into Phase 42 (`5b2fb72` · `v0.41.0` Released)

1. **Schedule Multi-Model Projects & Multi-Body STEP Part Placement ([`BACKLOG.md`](../BACKLOG.md) §3.3) or 4-Axis Simultaneous Speed Control (`G93`) & Reachability Audit (§7.1–§7.2):**
   - With `Pocket2D`, `Adaptive3D`, and `Waterline3D` now backed by `222` Active 3-driver BDD scenarios (`636/636`, `0.95` scen/kLOC), the two highest-impact next feature phases in [`BACKLOG.md`](../BACKLOG.md) are:
     - **§3.3 Multi-Model Projects & Multi-Body STEP Part Placement** (loading multiple CAD/mesh files or decomposing multi-body STEP assemblies into independently selectable/transformable parts machined from shared stock with full GUI/CLI/MCP parity and unified multi-body gouge/collision checks — pairable with **§8.1** removing the redundant setup-scoped Orientation & Placement panel from the Model Properties inspector), and
     - **§7.1–§7.2 4-Axis Simultaneous Speed Control (`G93`) & Reachability Audit** (constant-engagement inverse-time feed modulation, eccentric orbital helical finishing, `rotary_2linear` sub-axis vs. empty-air distinction, and `z_part` flank contact smoothing).
2. **Modularize `crates/chip-cam/src/strategies/pocket2d.rs` (`2,405` LOC) & Extract Inline Tests From `crates/chip-tools/src/envelope.rs` (`2,370` LOC) Before Their Next Touches:**
   - `pocket2d.rs` now sits just **`95` LOC** below the `2,500`-LOC ceiling (`2,405` LOC, `258` inline test SLOC), and `envelope.rs` remains at **`2,370` LOC** (`651` inline test SLOC). Split `pocket2d.rs` into focused submodules (`open_pocket.rs`, `finish_wall.rs`, `tests.rs`) and extract `envelope.rs` inline tests ahead of the next 2.5D pocket or tool-geometry change so shipped production files stay well under `2,500` LOC.
3. **Advance High-Leverage CAD Prep, Verification, Guided Setup, & Large-STEP Tracks ([`BACKLOG.md`](../BACKLOG.md) §1, §2, §4):**
   - Prioritize *Standalone G-Code Backplot & Crash Verification Mode* (§4.2), *Live CAD Auto-Reload & Diff Preview* (§4.1), *Broader Tool Library Interop & Printable Setup Sheets* (§4.3), and *Simulation Video Export* (§4.4) atop `SimDiagnosticCounts`, alongside *Adaptive/Progressive STEP Tessellation & Local Binary Cache* (§1.1–§1.2) or *Guided Operation Setup & Reusable Recipes* (§2.1–§2.3).
4. **Keep Contextual BDD Reuse Climbing While Deepening GUI Journeys ([`BACKLOG.md`](../BACKLOG.md) §5.1):**
   - Phase 41 proved `WorldCursor`/`ModelFeatures`/`ContextSimPlan` can absorb 20 complex CAM/inspector scenarios with only `+1` single-use `Given` (`34 → 35`). Continue authoring Phase 42+ scenarios on contextual builders (`0` unused bindings/variants, `0` non-`kebab-case` variants, Rule 4 negative assertion tests), consider parameterizing recurring Phase 41 `Then` assertions when a second strategy reuses them, and expand interactive multi-step GUI user-journey & visual/layout regression coverage.
5. **Preserve `avg_fn_cx < 4.75`, Release Progression Discipline, & CI Parity Gates:**
   - With `avg_fn_cx` now at **`4.73`** (`0.02` below the `< 4.75` watch ceiling), keep new Phase 42 functions concise and modular, maintain `bdd-report --driver all --fail-on-unsupported --fail-on-ignored`, `python3 scripts/update_progression.py --check-step-stats-parity`, and `0` `cargo deny` warnings green on every milestone, enforce the `AGENTS.md` §1/§4 pre-push progression refresh on every release, and continue trimming legacy allowlist entries in [`crates/chip-gui/tests/ui_hygiene_guards.rs`](../crates/chip-gui/tests/ui_hygiene_guards.rs).
