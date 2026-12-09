# ChipCutter Project Progression Analysis (`6441f7e` → `621e2af` · `v0.40.1`)

> **Companion interactive dashboard:** [progression.html](./progression.html)  
> **Scope analyzed:** All **504** first-parent mainline commits (`6441f7e` → `621e2af`, covering **Phase 40 (`p40-m1–p40-m5`, `v0.40.0`)** + **`v0.40.1` Point Release** (U/L-shaped B-Rep open-edge detection, unified `ContourParallel`/`ZigZag`/`Adaptive` open-pocket free-air stock clearance, & 4th-axis rotary axial holding-stub and chuck/tailstock clipping guard) through tagged **`v0.40.1`** (`621e2af`) — 5 commits since `v0.40.0` `8b392a6`, 14 commits since `v0.39.0` `5d543de`), **5,551** unique blobs (`4,251` `.rs`, `50` `.wgsl`, `313` `.feature`, `937` `.md`)  
> **Time span:** **Nov 17, 2026 01:02 UTC → Dec 09, 2026 03:06 UTC** (**22.1 days**)  
> **Delivery milestones:** **160 / 160** milestones (`M1`–`M145` + `p38-m1`–`p38-m5` + `p39-m1`–`p39-m5` + `p40-m1`–`p40-m5`), **52** tagged releases (`v0.7.0`–`v0.40.1`: `34` minor, `18` patch), **33** gallery cards (**33** embedded `320×198` JPEG thumbnails, `607.5 KB`; **34** documented / CLI `--sample` slugs), **34** illustrated tutorials (`00`–`33`), **53** MCP tools (`47` core headless + `6` live GUI)

---

## 1. Snapshot Summary at `v0.40.1` (`621e2af`)

| Metric | `621e2af` (`v0.40.1`) | `Δ` vs `v0.40.0` (`8b392a6`) | `Δ` vs `v0.39.0` (`5d543de`) | Notes |
|---|---:|---:|---:|---|
| **Total Rust SLOC** | `392,142` | `+1,057` (`+0.3%`) | `+4,041` (`+1.0%`) | `436,290` physical `.rs` lines (`319,339` shipped 19 crates + `72,803` `chip-bdd`); `v0.40.1` landed `+1,057` SLOC exclusively in `chip-cam` (`+351` prod + `+706` tests) for U/L-channel B-Rep open-edge detection, unified open-pocket stock clearance, & 4th-axis rotary holding-stub / chuck/tailstock axial guards |
| **Shipped-Crate Rust SLOC** | `319,339` | `+1,057` (`+0.3%`) | `+1,145` (`+0.4%`) | `19` shipped crates; `v0.40.1` kept `18 / 19` shipped crates untouched (`±0`), with the targeted `+1,057` SLOC in `chip-cam` (`selection/brep.rs`, `strategies/pocket2d.rs`, `tests/strategies_invariants.rs`) |
| **BDD Harness (`chip-bdd`) SLOC** | `72,803` | `±0` (`0.0%`) | `+2,896` (`+4.1%`) | Phase 40 composable contextual BDD architecture (`WorldCursor`, `ModelFeatures`, `ContextSimPlan`, global lowercase ASCII `kebab-case`) held stable at **`577/577` (`0` NYS, `0` `@ignore`)** |
| **WGSL Shader SLOC** | `6,958` | `±0` (`0.0%`) | `±0` (`0.0%`) | Across `7` `.wgsl` compute & render shaders — **WebGPU `8/8` storage-buffer ceiling & Windows DX12/FXC hardening preserved untouched** |
| **Gherkin `.feature` Specs** | `1,954` SLOC | `±0` (`0.0%`) | **`+351`** (`+21.9%`) | **`74`** `.feature` files · **`202`** active scenarios, **`0` `@ignore`**, `0` `@disabled` (`6.84` avg steps/scenario) |
| **Docs & Specs Lines** | `26,848` | `+5` (`+0.02%`) | `+493` (`+1.9%`) | Non-empty Markdown lines across `docs/`, `skills/`, `specs/`, `plans/`, `behavior/`, `BACKLOG.md`, `PLANNING.md`, & root docs |
| **Source Files** | `663` | `±0` (`0.0%`) | **`+12`** (`+1.8%`) | `656` `.rs` + `7` `.wgsl` (plus `74` `.feature` = `737` code/spec files) |
| **Workspace Crates** | `20` | `±0` | `±0` | `4` (M1) → `10` (M7) → `13` (M50) → `18` (`v0.27.x`) → `19` (`chip-bdd`) → **`20`** (`chip-mcp`); **`0` `cargo deny` warnings** (default + `flatpak-portal`) |
| **Design Surface** | `10` traits · `1,617` types · `8,636` fns | `±0` · `±0` · `+10` | `±0` · `+25` · `+98` | `+10` focused open-edge / rotary-guard helpers and tests in `chip-cam`; average function length **`45.4` SLOC/fn** |
| **Automated Tests** | `942` `#[test]` + `202` BDD scenarios | **`+3`** / `±0` | **`+13`** / **`+1`** | **`1,144`** distinct tests (`820` shipped `#[test]` + `122` `chip-bdd` meta-tests + `202` BDD scenarios; `+12` Python progression parity unit tests in `scripts/tests/`); `docs_samples_parity` **`8/8`** |
| **3-Driver BDD Parity** | **`577 / 577`** (`0` NYS · `0` `@ignore`) | `±0` | **`+3`** runs | `202/202` in-process · `174/174` CLI (`28` `@gui`/desktop N/A) · `201/201` GUI (`1` CLI-only N/A); enforced in `--release` CI/release gate with `--fail-on-unsupported --fail-on-ignored` |
| **BDD Step Reuse (Template-Aware)** | **`116 / 425` (`27.29%`)** · `1,381` steps · **`3.25×`** | `±0` | **`+6`** reused (**`+6.6 pp`** · **`+1.31×`**) | **`68`** parameterized templates (**`67`** global `kebab-case` `StepParam` enums / **`371`** variants) match **`805`** invocations (`58.3%`), keeping single-use `Given`s at **`34`** and **`1,072 / 1,381` (`77.6%`)** reused invocations (Rust↔Python parity verified)! |
| **BDD Behavioral Coverage** | **`74` features · `202` scen · `0.87`/kLOC** | `±0` | `±0` · `+1` · `+0.01`/kLOC | `2.73` scen/feature · `6.84` steps/scen across `9` functional areas (`cam` `42.1%`, `setups` `17.3%`, `gui` `12.9%`, `cad` `6.9%`, `simulation` `5.9%`, `post` `5.0%`, `sketches` `4.5%`, `project` `4.0%`, `automation` `1.5%`) |
| **Verification SLOC** | `160,974` (`40.6%` of Rust) | **`+706`** (`+0.1 pp`) | **`+4,020`** (`+0.6 pp`) | `86,217` unit/integration test SLOC (`22.0%`, `+706`) + `72,803` `chip-bdd` + `1,954` `.feature` — **`0.69:1`** verification-to-production ratio (`233,122` prod SLOC) |
| **Cyclomatic Complexity** | `40,710` total · **`4.71`** avg/fn | `+114` · **`±0.00`** | `+683` · `+0.02` | Held firmly below the `< 4.75` ceiling (**`4.71`**, unchanged vs `v0.40.0`) |
| **Max Prod File LOC (shipped)** | **`2,370`** (`envelope.rs`) | **`±0`** | **`±0`** | **`-46.1%` below historical peak (`4,399`)**; **`0` shipped files exceed `2,500` LOC** (`pocket2d.rs` `2,000` LOC, `brep.rs` `1,665` LOC) |
| **P95 / Avg Prod File LOC** | **`1,682`** / **`665.6`** | `+6` / `+1.7` | `+6` / `+2.0` | Driven cleanly by `brep.rs` & `pocket2d.rs` open-pocket / rotary-guard fixes (both well under `2,500` LOC) |
| **Max `chip-bdd` File LOC** | **`2,044`** (`chip-bdd/src/tests.rs`) | **`±0`** | **`±0`** | **`0` `chip-bdd` files exceed `2,500` LOC** across `152` harness files (`456` LOC headroom) |
| **Largest File Overall** | **`2,936`** (`project_integration.rs`) | **`±0`** | **`±0`** | Traditional integration test file (`crates/chip-project/tests/project_integration.rs`, `25` tests) |
| **LLM Token Usage** | **`5.62B`** @HEAD · **`5.62B`** ledger · **`96.0%`** hit | `+52.0M` (`+326.6K` out) | `+193.3M` (`+1.25M` out) | `24,882` calls through `621e2af` (`36.74M` out, `5.36B` cache read, `223.6M` in); full aggregate ledger ([`token-usage.json`](./token-usage.json)) reaches **`5.62B`** total / **`36.75M`** out (`24,901` calls, `93.7` out tok/SLOC) across `23` active UTC days |

> **Methodology note:** Extracted deterministically across all `504` first-parent commits (`6441f7e → 621e2af`) via [`scripts/update_progression.py`](../scripts/update_progression.py) using the same stateful Rust/WGSL comment+string lexer, brace-matched inline `#[cfg(test)] mod` scanner, template-aware BDD step canonicalization matching `chip-bdd`'s `StepRegistry` (`--check-step-stats-parity` passes 100% against `bdd-report --step-stats --json`), and per-area BDD behavioral coverage extraction (`behavior/<area>/*.feature`). `Δ vs v0.40.0` (`8b392a6`) isolates the `5` commits through **`v0.40.1`** (`6deb9e6..621e2af`: `v0.40.0` progression sync, open-pocket U/L-channel B-Rep edge detection & stock clearance `d249200`, 4th-axis rotary holding-stub preservation `fd2bb67`, and version bump `621e2af`). Combined Rust verification SLOC (`86,217` unit/integration + `72,803` `chip-bdd` = **`159,020`**, **`40.6%`** of all Rust SLOC) — or **`160,974` SLOC** including Gherkin `.feature` files — guards `233,122` SLOC of shipped non-test Rust code (a **`0.69:1`** verification-to-production ratio).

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
| **2026-12-08** | **17** | **+8,958** | **391,085** | **+10 (`160`)** | **939** | **202** | **21.9%** | **40.5%** | **4.71** | **2,370** | **1,676** |
| **2026-12-09** | **6** | **+1,057** | **392,142** | **+0 (`160`)** | **942** | **202** | **22.0%** | **40.6%** | **4.71** | **2,370** | **1,682** |

### 20-Crate Architecture Breakdown at `v0.40.1` (`621e2af`)

| Crate | `621e2af` SLOC | Share | `Δ` vs `8b392a6` (`v0.40.0`) | Primary Change in `v0.40.1` (`6deb9e6 → 621e2af`) |
|---|---:|---:|---:|---|
| `chip-gui` | 98,754 | 25.2% | `±0` | Stable |
| `chip-bdd` | 72,803 | 18.6% | `±0` | Stable (`577/577` 3-driver parity, `0` NYS, `0` `@ignore`) |
| **`chip-cam`** | **61,924** | **15.8%** | **`+1,057`** | `d249200` (`+935`) fixed U/L-shaped B-Rep open-edge detection (`selection/brep.rs`), unified open-pocket stock-margin & free-air clearance across `ContourParallel`/`ZigZag`/`Adaptive` (`strategies/pocket2d.rs`), & added full heightmap U-channel invariant tests (`tests/strategies_invariants.rs`); `fd2bb67` (`+122`) added 4th-axis rotary axial holding-stub preservation alongside chuck/tailstock clipping guards (`strategies/pocket2d.rs`) |
| `chip-cli` | 28,329 | 7.2% | `±0` | Stable (updated 5 affected golden G-code snapshots + all 21 version headers) |
| `chip-project` | 24,726 | 6.3% | `±0` | Stable |
| `chip-stock` | 23,396 | 6.0% | `±0` | Stable |
| `chip-cad` | 13,202 | 3.4% | `±0` | Stable |
| `chip-mcp` | 12,048 | 3.1% | `±0` | Stable |
| `chip-sim` | 11,122 | 2.8% | `±0` | Stable (`indexed_step_cylindrical_target_metrics` holding-stub invariant caught & verified rotary axial cap) |
| `chip-demos` | 8,884 | 2.3% | `±0` | Stable |
| `chip-tools` | 8,778 | 2.2% | `±0` | Stable |
| `chip-machines` | 5,060 | 1.3% | `±0` | Stable |
| `chip-sketch` | 4,772 | 1.2% | `±0` | Stable |
| `chip-post` | 3,900 | 1.0% | `±0` | Stable |
| `chip-geom2d` | 3,303 | 0.8% | `±0` | Stable |
| `chip-fixtures` | 3,155 | 0.8% | `±0` | Stable |
| `chip-bvh` | 2,790 | 0.7% | `±0` | Stable |
| `chip-math` | 2,506 | 0.6% | `±0` | Stable |
| `chip-cl` | 1,476 | 0.4% | `±0` | Stable |
| `chip-mesh-io` | 1,214 | 0.3% | `±0` | Stable |

### `v0.40.0` → `v0.40.1` Commit-by-Commit Audit (`609209b..621e2af`, 14 Commits)

| Commit | Track / MS | Δ Rust SLOC (Phys) | Δ `.rs` Files | Δ `#[test]` (Test SLOC) | Δ BDD (`@ignore`) | BDD Reuse (`Unique` · `Ratio`) | Avg Cx/Fn | Max Prod / Max BDD | Key Engineering Changes |
|---|---|---:|---:|---:|---:|---:|---:|---:|---|
| `609209b` | Prog Docs | `±0` (`±0`) | `±0` | `±0` (`+0`) | `±0` (`0`) | `20.7%` (`531` · `1.94×`) | `4.69` | `2,370` / `2,044` | Updated progression dashboard, aggregate token ledger, & analysis through `v0.39.0` |
| `1791932` | Process | `±0` (`±0`) | `±0` | `±0` (`+0`) | `±0` (`0`) | `20.7%` (`531` · `1.94×`) | `4.69` | `2,370` / `2,044` | Mandated release progression update & verification before pushing in `AGENTS.md` §1 & §4 |
| `0cbae6b` | Ph 40 Plan | `±0` (`±0`) | `±0` | `±0` (`+0`) | `±0` (`0`) | `20.7%` (`531` · `1.94×`) | `4.69` | `2,370` / `2,044` | Scheduled Phase 40 (`plans/p040-contextual-bdd-builders/`, `+453` docs) & synced `specs/10-roadmap.md` + `BACKLOG.md` |
| `1aa08c0` | **`p40-m1`** | `+2,347` (`+2,718`) | `+4` | `+8` (`+0`) | `±0` (`0`) | `20.7%` (`531` · `1.94×`) | **`4.67`** | `2,370` / `2,044` | Added `WorldCursor`, `ModelFeatures`, `SetupTag`/`OpTag`, `OpContextParams`, `ContextSimPlan`, multi-model `CliDriver`, implicit project init, & contextual + `kebab-case` audits |
| `7f317c1` | **`p40-m2`** | `+274` (`+286`) | `+5` | `+1` (`+0`) | **`+1`** (`0`) | **`22.8%` (`522` · `2.12×`)** | `4.68` | `2,370` / `2,044` | Completed 2-file contextual BDD Pilot (`202` Active scenarios, `577/577` 3-driver parity) for approved User Go/No-Go checkpoint |
| `fe02c52` | **`p40-m3`** | `+459` (`+168`) | `+2` | `±0` (`+0`) | `±0` (`0`) | **`25.7%` (`451` · `2.94×`)** | `4.70` | `2,370` / `2,044` | Rolled contextual builders across `cam/` & `simulation/` (`-71` unique steps, `1,324` inv), replacing `setup_sim.rs` side-channel peeks with `ContextSimPlan` |
| `302fb1c` | **`p40-m4`** | **`-195`** (`-269`) | `+1` | `±0` (`+0`) | `±0` (`0`) | **`27.3%` (`425` · `3.25×`)** | `4.71` | `2,370` / `2,044` | Extended contextual builders to `setups/` & `post/`, retired `6` shadow state structs, & enforced global lowercase ASCII `kebab-case` across all `67` `StepParam` enums (`371` variants) |
| `c99a721` | **`p40-m5`** | `+99` (`+115`) | `±0` | `+1` (`+67`) | `±0` (`0`) | **`27.3%` (`425` · `3.25×`)** | `4.71` | `2,370` / `2,044` | Synced Phase 40 specs (`10`, `12`), `behavior/RULES.md`, & `CODEBASE_AUDIT_INSTRUCTIONS.md`; fixed `chip-math` `ArcPolyline2D::contains_point` 1-ULP ray-casting precision seam uncovered during multi-seed BDD hardening |
| `8b392a6` | **`v0.40.0`** | `±0` (`±0`) | `±0` | `±0` (`+0`) | `±0` (`0`) | **`27.3%` (`425` · `3.25×`)** | **`4.71`** | **`2,370`** / **`2,044`** | Bumped workspace/CLI docs/golden G-code/metainfo to `0.40.0` and tagged **`v0.40.0`** (`51`st release; full `fmt`, dual `clippy`, dual `deny`, `test`, 3-driver `--release` BDD, & parity green) |
| `6deb9e6` | Prog Docs | `±0` (`±0`) | `±0` | `±0` (`+0`) | `±0` (`0`) | `27.3%` (`425` · `3.25×`) | `4.71` | `2,370` / `2,044` | Updated progression dashboard, aggregate token ledger, & analysis for `v0.40.0` |
| `1b20c70` | Prog Docs | `±0` (`±0`) | `±0` | `±0` (`+0`) | `±0` (`0`) | `27.3%` (`425` · `3.25×`) | `4.71` | `2,370` / `2,044` | Synced `v0.40.0` dashboard markup, added live `hydrateFromData()`, & refreshed Phase 41 recommendations |
| `d249200` | CAM Fix | `+935` (`+1,041`) | `±0` | `+2` (`+617`) | `±0` (`0`) | `27.3%` (`425` · `3.25×`) | `4.71` | `2,370` / `2,044` | Fixed U/L-shaped B-Rep open-edge detection (`brep.rs`), unified open-pocket stock-margin/free-air clearance across `ContourParallel`/`ZigZag`/`Adaptive` (`pocket2d.rs`), added U-channel heightmap tests, & refreshed 5 affected golden files |
| `fd2bb67` | CAM Fix | `+122` (`+141`) | `±0` | `+1` (`+89`) | `±0` (`0`) | `27.3%` (`425` · `3.25×`) | `4.71` | `2,370` / `2,044` | Preserved 4th-axis rotary holding stubs during open-pocket expansion while keeping cross-axis bar-corner clearing & chuck/tailstock guards (`pocket2d.rs`) |
| `621e2af` | **`v0.40.1`** | `±0` (`±0`) | `±0` | `±0` (`+0`) | `±0` (`0`) | **`27.3%` (`425` · `3.25×`)** | **`4.71`** | **`2,370`** / **`2,044`** | Bumped workspace/CLI docs/21 golden G-code headers/metainfo to `0.40.1` and tagged **`v0.40.1`** (`52`nd release; 100% workspace tests + `577/577` 3-driver `--release` BDD gate green) |

#### Top 10 Shipped Production `.rs` Files at `v0.40.1` (`0` Above `2,500` Ceiling!)

| Rank | File | Physical LOC | SLOC | Fns | Inline Test SLOC | Status vs `2,500` Ceiling |
|---:|---|---:|---:|---:|---:|---|
| 1 | `crates/chip-tools/src/envelope.rs` | **2,370** | 2,162 | 50 | `651` | **Below ceiling (`-130` margin)** — unchanged across `v0.39.0`–`v0.40.0` (`30.1%` inline `mod tests` — top next extraction candidate) |
| 2 | `crates/chip-stock/src/gpu/tridexel.rs` | **2,260** | 2,077 | 37 | `102` | Below ceiling (`-240` margin) — unchanged across `v0.39.0`–`v0.40.0` |
| 3 | `crates/chip-machines/src/builtin_machines/carvera.rs` | **2,219** | 2,143 | 11 | `0` | Below ceiling (`-281` margin) — machine catalog & harmonized tools |
| 4 | `crates/chip-gui/src/panels/machine_manager.rs` | **2,193** | 2,062 | 20 | `590` | Below ceiling (`-307` margin; `28.6%` inline `mod tests`) |
| 5 | `crates/chip-gui/src/viewport/sim_gpu_render/render_handle.rs` | **2,136** | 1,917 | 38 | `1,216` | Below ceiling (`-364` margin; `63.4%` inline `mod tests`) |
| 6 | `crates/chip-gui/src/panels/setup_inspector/stock_tab.rs` | **2,130** | 2,048 | 19 | `1,002` | Below ceiling (`-370` margin; `48.9%` inline `mod tests`) |
| 7 | `crates/chip-gui/src/app/mod.rs` | **2,050** | 1,849 | 88 | `155` | Below ceiling (`-450` margin) |
| 8 | `crates/chip-cli/src/commands/sketch.rs` | **2,050** | 1,794 | 24 | `0` | Below ceiling (`-450` margin; pure-prod CLI sketch commands) |
| 9 | `crates/chip-gui/src/panels/settings.rs` | **2,049** | 1,942 | 17 | `656` | Below ceiling (`-451` margin; `33.8%` inline `mod tests`) |
| 10 | `crates/chip-cam/src/rotary/mod.rs` | **2,028** | 1,760 | 51 | `850` | Below ceiling (`-472` margin; `48.3%` inline `mod tests`) |

#### Top 6 Traditional Integration / Unit Test Files & Top 6 `chip-bdd` Harness Files (`0` `chip-bdd` Above `2,500`!)

| Category | Rank | File | Physical LOC | SLOC | Notes |
|---|---:|---|---:|---:|---|
| **Rust Tests** | 1 | `crates/chip-project/tests/project_integration.rs` | **2,936** | 2,663 | `25` tests — largest file overall (unchanged in `v0.40.0`) |
| **Rust Tests** | 2 | `crates/chip-stock/tests/gpu_parity.rs` | **2,881** | 2,610 | `17` tests — CPU/GPU heightmap & Tri-Dexel parity |
| **Rust Tests** | 3 | `crates/chip-sim/tests/driver_tests.rs` | **2,660** | 2,477 | `15` tests — simulation driver & metrology invariants |
| **Rust Tests** | 4 | `crates/chip-cam/tests/strategies_invariants.rs` | **2,660** | 2,456 | `18` tests — 2.5D/3-axis/4th-axis & U-channel open-pocket invariants (`+402` LOC in `v0.40.1`) |
| **Rust Tests** | 5 | `crates/chip-gui/src/panels/operation_inspector/tests.rs` | **2,648** | 2,461 | `10` tests — inspector UI state coverage |
| **Rust Tests** | 6 | `crates/chip-sim/tests/sim_integration.rs` | **2,436** | 2,191 | `18` tests — end-to-end simulation integration & Phase 32 rotary metrology |
| **`chip-bdd`** | 1 | `crates/chip-bdd/src/tests.rs` | **2,044** | 1,831 | **Largest `chip-bdd` file (`-456` below `2,500` ceiling!)** — unchanged in `v0.40.0` |
| **`chip-bdd`** | 2 | `crates/chip-bdd/src/steps/gui/browser_and_undo.rs` | **1,940** | 1,722 | GUI workspace, undo/redo, & multi-agent status bar steps |
| **`chip-bdd`** | 3 | `crates/chip-bdd/src/steps/sketches.rs` | **1,866** | 1,689 | Sketch, vector import, & text step bindings |
| **`chip-bdd`** | 4 | `crates/chip-bdd/src/steps/contextual/passes_rotary.rs` | **1,654** | 1,529 | New Phase 40 contextual operation-pass & rotary modifier step builders (`-846` below ceiling) |
| **`chip-bdd`** | 5 | `crates/chip-bdd/src/steps/project.rs` | **1,488** | 1,326 | Project persistence, validation, & load-error step bindings |
| **`chip-bdd`** | 6 | `crates/chip-bdd/src/steps/cad/mesh_and_transforms.rs` | **1,478** | 1,323 | CAD mesh import, orientation, & measurement step bindings |

*(Note: `steps/cam.rs` and `steps/simulation/volumetric_and_collision.rs` dropped completely out of the top 6 `chip-bdd` files after Phase 40 retired their monolithic fixture `Given` bindings!)*

---

### BDD Behavioral Coverage & Functional-Area Breakdown (`v0.40.1` `621e2af`)

Tracked deterministically in [`scripts/update_progression.py`](../scripts/update_progression.py) and [`docs/progression.html`](./progression.html): `74` `.feature` files, `202` active scenarios (`0` `@ignore`, `0` `@disabled`), `2.73` scenarios/feature, `6.84` steps/scenario, and `0.87` active scenarios / kLOC across `233,122` shipped production SLOC:

| Functional Area | `.feature` Files | Active Scenarios | Share | Step Invocations | Avg Steps / Scenario |
|---|---:|---:|---:|---:|---:|
| **`cam`** | `24` | **`85`** | **`42.1%`** | `675` | `7.94` |
| **`setups`** | `13` | **`35`** | **`17.3%`** | `257` | `7.34` |
| **`gui`** | `12` | **`26`** | **`12.9%`** | `163` | `6.27` |
| **`cad`** | `8` | `14` | `6.9%` | `46` | `3.29` |
| **`simulation`** | `4` | `12` | `5.9%` | `85` | `7.08` |
| **`post`** | `5` | `10` | `5.0%` | `64` | `6.40` |
| **`sketches`** | `4` | `9` | `4.5%` | `36` | `4.00` |
| **`project`** | `3` | `8` | `4.0%` | `35` | `4.38` |
| **`automation`** | `1` | `3` | `1.5%` | `20` | `6.67` |
| **Total** | **`74`** | **`202`** (`0` `@ignore` · `0` `@disabled`) | **`100.0%`** | **`1,381`** | **`6.84`** |

---

### BDD Step Reuse Breakdown (Phase 28 Launch → `v0.40.0` `8b392a6`)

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
| `7f317c1` (`p40-m2`, Phase 40 Pilot) | `1,107` | `522` | `119` | `22.80%` | `2.12×` | 2-file contextual BDD Pilot validated (`+1` Active scenario → `202`, User Go/No-Go approved) |
| `fe02c52` (`p40-m3`, Phase 40 Rollout) | `1,324` | `451` | `116` | `25.72%` | `2.94×` | `cam/` & `simulation/` contextual rollout with `ContextSimPlan` (`-71` unique steps) |
| **`302fb1c` / `8b392a6` (`v0.40.0`, Phase 40)** | **`1,381`** | **`425`** | **`116`** | **`27.29%`** | **`3.25×`** | **Composable contextual BDD leap: single-use `Given`s slashed `146 → 34`, `68` templates (`67` global `kebab-case` `StepParam` enums / `371` variants) match `805` inv (`58.3%`), `1,072 / 1,381` (`77.6%`) of all invocations reuse canonical steps (`-106` unique vs `v0.39.0`, `-353` vs Phase 38 peak; exact baseline `146/747` = `19.54%`, `1.85×`)!** |

#### Top 10 Reused Canonical BDD Steps at `v0.40.0` (`8b392a6` · `116` Reused Steps = `1,072 / 1,381` = `77.6%` of Invocations)

| Rank | Type | Kind | Canonical Step / Parameterized Template | Uses | Share |
|---:|:---:|---|---|---:|---:|
| 1 | **`[T]`** | `Given` | `a {kind:SetupKind} setup with {stock:StockPreset} stock` | **119×** | `8.6%` |
| 2 | **`[T]`** | `Given` | `a {op:CamOpKind} operation with a {cutter:CutterClass} cutter` | **114×** | `8.3%` |
| 3 | `[L]` | `When` | `I generate toolpaths for the setup` | **91×** | `6.6%` |
| 4 | **`[T]`** | `Given` | `the operation uses {modifier:OpPassModifier}` | **87×** | `6.3%` |
| 5 | **`[T]`** | `Given` | `a {model:ModelArchetype} 3D model` | **82×** | `5.9%` |
| 6 | **`[T]`** | `When` | `I run {mode:StockSimMode} stock simulation` | **65×** | `4.7%` |
| 7 | **`[T]`** | `Then` | `{engine:SimScope} stock simulation reports zero {outcome:SimCleanOutcome}` | **36×** | `2.6%` |
| 8 | **`[T]`** | `Given` | `a {op:CamOpKind} operation` | **27×** | `2.0%` |
| 9 | **`[T]`** | `Then` | `project validation reports {outcome:ValidationOutcome}` | **23×** | `1.7%` |
| 10 | `[L]` | `When` | `I validate the project` | **20×** | `1.4%` |

*(Legend: `[T]` = typed parameterized template; `[L]` = literal canonical step. Eight of the top 10 most-reused steps are now typed parameterized templates — and the top five contextual `Given` templates alone account for `429` composed invocations across `cam`, `setups`, `simulation`, and `post`!)*

---

### LLM Token Usage Breakdown (`2026-11-17` → `2026-12-09` · Aggregate Numeric Ledger)

Tracked deterministically in the privacy-safe aggregate ledger [`docs/token-usage.json`](./token-usage.json) (strictly numeric UTC-hourly and per-model counters; zero host paths, conversation IDs, titles, or prompts), protected by the 3-way workspace attribution guard, and aligned onto commits and tagged release windows via proportional intra-hour UTC interpolation in [`scripts/update_progression.py`](../scripts/update_progression.py):

- **Cumulative Totals (Full Ledger through `2026-12-09T03`, `23` active UTC days):** **`5.62B`** total tokens (`5,621,537,683`) across **`24,901`** model calls — split into **`5.36B`** prompt cache-read tokens (**`96.0%`** prompt cache hit ratio), **`223.8M`** uncached input tokens, and **`36.75M`** output tokens. (Commit-aligned cumulative at `v0.40.1` `621e2af` `03:06 UTC`: `5.62B` total / `36.74M` output / `24,882` calls.)
- **Code Generation Efficiency:** **`93.7` output tokens / Rust SLOC** (`~14.3K` total tokens / Rust SLOC; `~665` non-cached input + output tokens / Rust SLOC thanks to `96.0%` cache reuse), reflecting shipped production code (`319,339` SLOC), the `161.0k`-SLOC test/BDD verification suite, plus specs, plans, and tutorials.
- **Peak Daily & Recent Spend:** Peak day remains **`2026-12-06`** (`957.2M` total, `7.16M` output, `4,807` calls, `96.5%` cache hit). **`v0.40.1`**'s 5-commit point-release window (`6deb9e6..621e2af`, covering open-pocket B-Rep debugging, rotary holding-stub diagnosis/fix, full workspace + 3-driver release BDD verification, & progression refresh) consumed **`52.0M`** total / **`326.6K`** output (`346` calls, **`94.1%`** cache hit).

#### Cumulative Per-Model Breakdown

| Model | Calls | Uncached Input | Cache Read | Output | Total Tokens | Share |
|---|---:|---:|---:|---:|---:|---:|
| `gemini-4-neon-high` | `23,062` | `198.5M` | `4.94B` | `33.73M` | **`5.17B`** | **`91.95%`** |
| `gemini-4-carbon-medium` | `1,523` | `17.1M` | `362.8M` | `2.28M` | **`382.2M`** | `6.80%` |
| `unspecified` *(Day-1 legacy & compaction checkpoints)* | `297` | `8.15M` | `61.0M` | `721.6K` | **`69.8M`** | `1.24%` |
| `claude-sonnet-5-5-low` | `10` | `51.7K` | `163.6K` | `7.9K` | **`223.1K`** | `<0.01%` |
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
| **`v0.40.0`** | `p40-m1–p40-m5` composable contextual BDD builders, global `kebab-case` enums, & `chip-math` precision fix (`9` commits) | `553` | `923.7K` | **`141.4M`** | **`96.3%`** | `+2,984` |
| **`v0.39.0`** | Carvera built-in G28/M2 posts + `p39-m1–p39-m5` parameterized BDD templates & coverage telemetry (`10` commits) | `601` | `828.2K` | **`109.8M`** | `95.3%` | `+5,974` |
| **`v0.40.1`** | Open-pocket U/L-channel B-Rep edge detection, free-air stock clearance, & 4th-axis rotary holding-stub guard (`5` commits) | `346` | `326.6K` | **`52.0M`** | `94.1%` | `+1,057` |

---

## 3. Key Engineering Conclusions (`5d543de` → `621e2af` · `v0.40.0`–`v0.40.1`)

### 1. Composable Contextual `BddWorld` & Step Builders (`p40-m1–p40-m4`): Single-Use `Given`s Slashed `146 → 34`
- **`p40-m1` (`1aa08c0`) & `p40-m2` (`7f317c1`):** Built the cursor-based composable BDD architecture (`WorldCursor`, `ModelFeatures`, `SetupTag`/`OpTag`, `OpContextParams`, `ContextSimPlan`, and multi-model `CliDriver` materialization via `world.model_files`) with implicit project initialization on root contextual steps and a mechanical `no_ambiguous_adjacent_contextual_ops` static audit. Validated readability and 3-driver fidelity on a 2-file Pilot (`+1` Active scenario → `202` Active / `577/577` 3-driver parity) with an approved User Go/No-Go checkpoint before full rollout.
- **`p40-m3` (`fe02c52`) & `p40-m4` (`302fb1c`):** Rolled contextual builders across `cam/`, `simulation/`, `setups/`, and `post/`, retiring six top-level `BddWorld` shadow state structs and replacing side-channel peeks in `setup_sim.rs` with typed `ContextSimPlan` declarations — delivering **`-195` net Rust SLOC** in `p40-m4` while dropping `steps/cam.rs` and `steps/simulation/volumetric_and_collision.rs` out of the top 6 `chip-bdd` files.
- **Step Reuse Leap:** Single-use `Given`s plummeted from **`146 → 34`**, canonical unique steps fell **`531 → 425`** (`-106` vs `v0.39.0`, `-353` vs Phase 38's `778` peak), template-aware reuse rose **`20.72% → 27.29%`** (`116 / 425`, **`3.25×`** reuse ratio across `1,381` invocations), **`68` parameterized templates** now match **`805` invocations** (`58.3%`), and **`1,072 / 1,381` (`77.6%`)** of all Gherkin step invocations reuse canonical steps!

### 2. Strict Global Lowercase ASCII `kebab-case` `StepParam` Enforcement (`p40-m4`, `p40-m5`)
- Migrated all **`67` `StepParam` enums** (`371` domain variants) onto uniform lowercase ASCII `kebab-case` tokens guarded by compile-time/unit validation (`0` non-`kebab-case` variants, `0` unused bindings, `0` unused variants, `0` ambiguous adjacent contextual operations).
- Synchronized `specs/10-roadmap.md`, `specs/12-behavior-testing.md`, `behavior/RULES.md`, and `CODEBASE_AUDIT_INSTRUCTIONS.md` (`p40-m5`), and locked `AGENTS.md` §1 & §4 (`1791932`) so progression telemetry & dashboard refreshes execute inside every release verification sequence before pushing.

### 3. Multi-Seed Geometry Hardening in `chip-math` (`c99a721`): Watertight `ArcPolyline2D::contains_point`
- Multi-seed randomized BDD runs during `p40-m5` release verification exposed a subtle 1-ULP ray-casting seam in `crates/chip-math/src/geom2d.rs` when splitting `180°`/`360°` arcs with `1e-15` floating-point center perturbations.
- Hardened `ArcSegment2D::split_at` to preserve exact endpoints at `a == 0.0` / `b == 1.0`, upgraded `ArcPolyline2D::contains_point` with iterative minor-arc subdivision (`<= 2.0 rad`), watertight chord vertex rings, and consistent `(ε_x, ε_y)` chord tie-breaking, and locked the fix with dedicated full-circle, quadrant-chord, and perturbed-CW-hole regression tests (`+21` prod SLOC, `+67` test SLOC — the **only** shipped-crate diff across the entire `v0.40.0` release).

### 4. `v0.40.1` Point Release (`d249200`, `fd2bb67`, `621e2af`): Open-Pocket U/L-Channel B-Rep Edge Detection & 4th-Axis Rotary Holding-Stub Guard
- **U/L-Channel B-Rep Open-Edge Classification (`d249200`):** Fixed `crates/chip-cam/src/selection/brep.rs` so outward floor edges of U-shaped and L-shaped open-channel planar faces without adjacent rising walls classify accurately as open edges rather than closed walls.
- **Unified Open-Pocket Free-Air Stock Clearance (`d249200`):** Unified `open_edges_stock_margin_mm` and free-air stock-margin clearance across `ContourParallel`, `ZigZag`, and `Adaptive` 2D pockets in `crates/chip-cam/src/strategies/pocket2d.rs`, eliminating leftover uncut standing rims at open stock boundaries and locking the behavior with full heightmap U-channel simulation invariants (`+402` LOC in `crates/chip-cam/tests/strategies_invariants.rs`).
- **4th-Axis Rotary Holding-Stub Preservation (`fd2bb67`):** Pre-tag release verification (`chip-sim` `driver_tests::indexed_step_cylindrical_target_metrics_non_zero_rms_and_cpu_gpu_parity`) caught axial open-pocket expansion chewing into unmachined rotary bar holding stubs. Fixed `pocket2d.rs` so active 4th-axis rotary setups (`XAxis` / `YAxis`) keep full cross-axis square-bar corner clearing and chuck/tailstock safety guards while capping open-edge expansion along the rotary axis `U` to the feature's axial bounds plus local overhang (`+1` unit test; `1,144` distinct workspace tests and `577/577` 3-driver `--release` BDD scenarios green).

---

## 4. Prior (`v0.39.0` / `5d543de`) Recommendations — Status Scorecard

| # | `v0.39.0` Recommendation | Status | Exact Before → After Evidence (`5d543de → 8b392a6`) |
|---:|---|---|---|
| **1** | **Evaluate Composable Contextual BDD World & Step Builders (Candidate Phase 40)** | **Completed & Exceeded (`p40-m1–p40-m5`)** | Shipped `WorldCursor`, `ModelFeatures`, `ContextSimPlan`, multi-model `CliDriver`, & global lowercase ASCII `kebab-case` across `67` `StepParam` enums (`371` variants); slashed single-use `Given`s **`146 → 34`**, lifted template-aware reuse **`20.72% (1.94×) → 27.29% (3.25×)`** (`116/425`, `805` template inv, **`77.6%`** of all invocations reused), retired `6` shadow structs, and reached **`577/577`** 3-driver parity (`0` `@ignore`, `0` NYS)! |
| **2** | **Extract inline tests from `crates/chip-tools/src/envelope.rs` before next tool-geometry feature** | **Deferred cleanly (untouched)** | `envelope.rs` stayed flat at **`2,370` LOC** (`-130` margin, `651` inline test SLOC) and `tridexel.rs` stayed flat at **`2,260` LOC** because `v0.40.0` left `18/19` shipped crates untouched (`0` shipped files `> 2,500`). Remains queued ahead of the next tool-geometry touch. |
| **3** | **Schedule 4-axis simultaneous speed control (`G93`) & reachability audit from `BACKLOG.md`** | **Queued in `BACKLOG.md`** | Preserved cleanly in [`BACKLOG.md`](../BACKLOG.md) while Phase 40 completed the contextual BDD architecture & geometry precision hardening. |
| **4** | **Advance high-leverage ecosystem & CAD prep workflows from `BACKLOG.md`** | **Queued in `BACKLOG.md`** | Standalone G-code backplot, live CAD auto-reload, tool interop/setup sheets, & sim video export remain cleanly prioritized in [`BACKLOG.md`](../BACKLOG.md). |
| **5** | **Preserve `avg_fn_cx < 4.75`, template hygiene, & CI parity gates** | **Passed (`609209b..8b392a6`)** | Held **`avg_fn_cx` at `4.71`** (`< 4.75` target, avg fn length shrank `45.5 → 45.3` SLOC), passed `bdd-report --driver all --fail-on-unsupported --fail-on-ignored` (`577/577`), `--check-step-stats-parity`, `0` unused bindings/variants, `0` non-`kebab-case` variants, `0` ambiguous adjacent ops, and `0` `cargo deny` warnings. |

---

## 5. Next Recommendations & Watch-Items Going Into Phase 41 (`621e2af` · `v0.40.1` Released)

1. **Schedule 4-Axis Simultaneous Speed Control (`G93`) & Reachability Audit ([`BACKLOG.md`](../BACKLOG.md) §7.1–§7.2):**
   - With Phases 38–40 establishing a low-friction, composable BDD harness (`27.29%` template reuse, `3.25×` ratio, `77.6%` reused invocations, `0` `@ignore`), pivot back to high-impact CAM capabilities by scheduling *Consistent Speed Control for 4-Axis Simultaneous Milling* (`G93` inverse-time / constant-engagement feed modulation) and the *4-Axis Milling Reachability Audit & Additional Rotary Strategies* (eccentric orbital helical finishing, `rotary_2linear` sub-axis vs. empty-air distinction, and `z_part` flank contact smoothing) in modular `rotary4axis_sim/` submodules, leveraging Phase 38's surface cutting-speed heatmap and Phase 40's contextual rotary BDD builders directly.
2. **Advance High-Leverage CAD Prep, Verification, Guided Setup, & Large-STEP Tracks ([`BACKLOG.md`](../BACKLOG.md) §1, §2, §4):**
   - Prioritize *Standalone G-Code Backplot & Crash Verification Mode* (§4.2), *Live CAD Auto-Reload & Diff Preview* (§4.1), *Broader Tool Library Interop & Printable Setup Sheets* (§4.3), and *Simulation Video Export* (§4.4) atop `SimDiagnosticCounts`, alongside *Adaptive/Progressive STEP Tessellation & Local Binary Cache* (§1.1–§1.2) or *Guided Operation Setup & Reusable Recipes* (§2.1–§2.3) as major upcoming feature phases.
3. **Extract Inline Tests From `crates/chip-tools/src/envelope.rs` Before Next Tool-Geometry Touch:**
   - `envelope.rs` remains at **`2,370` LOC** (`130` LOC below the `2,500` watch ceiling, with `651` SLOC in inline `mod tests`), and `crates/chip-stock/src/gpu/tridexel.rs` sits at `2,260` LOC. Extract inline tests into sibling test modules when next touched so all shipped production files retain comfortable headroom under `2,500` LOC.
4. **Enforce Contextual BDD & `kebab-case` Discipline While Deepening GUI User-Journey & Visual Regression Coverage ([`BACKLOG.md`](../BACKLOG.md) §5.1):**
   - Author all Phase 41+ scenarios on `WorldCursor`, `ModelFeatures`, and `ContextSimPlan` (keeping `single-use Givens <= 34`, `0` non-`kebab-case` `StepParam` variants, `0` ambiguous adjacent contextual ops, and `0` unused bindings/variants), while expanding interactive multi-step GUI user journeys (modal dialogs, 3D gizmo drags, keyboard shortcuts, visual/layout regression) and automated Rule 5 version-boundary CI checks.
5. **Preserve `avg_fn_cx < 4.75`, Release Progression Discipline, & CI Parity Gates:**
   - Hold workspace `avg_fn_cx < 4.75` (currently **`4.71`**), keep `bdd-report --driver all --fail-on-unsupported --fail-on-ignored`, `python3 scripts/update_progression.py --check-step-stats-parity`, and `0` `cargo deny` warnings green on every milestone, enforce the `AGENTS.md` §1/§4 pre-push progression refresh on every future release, and continue trimming legacy allowlist entries in [`crates/chip-gui/tests/ui_hygiene_guards.rs`](../crates/chip-gui/tests/ui_hygiene_guards.rs) when touching older panels.
