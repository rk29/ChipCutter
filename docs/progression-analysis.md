# ChipCutter Project Progression Analysis (`6441f7e` → `10ba589` · `v0.34.0`)

> **Companion interactive dashboard:** [progression.html](./progression.html)  
> **Scope analyzed:** All **401** first-parent mainline commits (`6441f7e` → `10ba589`, covering **Phases 32–34: `v0.32.0`, `v0.33.0`, and `v0.34.0` (`4697520`) + `1` CI test-budget commit (`10ba589`)**), **4,060** unique blobs (`3,293` `.rs`, `47` `.wgsl`, `72` `.feature`, `648` `.md`)  
> **Time span:** **Nov 17, 2026 01:02 UTC → Dec 05, 2026 14:11 UTC** (**18.5 days**)  
> **Delivery milestones:** **131 / 131** milestones (`M1`–`M131`), **44** releases (`v0.7.0`–`v0.34.0`: `28` minor, `16` patch), **26** gallery samples (**27** CLI `--sample` slugs), **28** illustrated tutorials (`00`–`27`)

---

## 1. Snapshot Summary at `v0.34.0` (`10ba589` · tag `4697520` + CI test fix)

| Metric | `10ba589` (`v0.34.0` HEAD) | `Δ` vs `v0.31.0+cln` (`74a6340`) | `Δ` vs `v0.33.0` (`b144025`) | Notes |
|---|---:|---:|---:|---|
| **Total Rust SLOC** | `334,443` | `+29,812` (`+9.8%`) | `+13,004` (`+4.0%`) | `371,651` physical `.rs` lines (`279,673` shipped 18 crates + `54,770` `chip-bdd`); `v0.34.0` tag `4697520` = `334,436` (`+7` SLOC in `10ba589`) |
| **Shipped-Crate Rust SLOC** | `279,673` | `+24,240` (`+9.5%`) | `+10,822` (`+4.0%`) | `18` shipped crates; Phases 32–34 led by `chip-gui` (`+7,556`), `chip-cam` (`+7,349`), `chip-cli` (`+1,957`), `chip-sim` (`+1,955`), `chip-tools` (`+1,779`), & `chip-machines` (`+1,355`) |
| **BDD Harness (`chip-bdd`) SLOC** | `54,770` | `+5,572` (`+11.3%`) | `+2,182` (`+4.1%`) | Added full 3-driver coverage for Phases 32, 33, & 34 while holding **`512/512` (`0` NYS)** parity (`publish = false`) |
| **WGSL Shader SLOC** | `6,750` | **`+45`** (`+0.7%`) | `±0` | Across `7` `.wgsl` compute & render shaders (`stock_metrics.wgsl` `+45` SLOC for M123 GPU part-window vs holding-stub metrology) |
| **Gherkin `.feature` Specs** | `1,133` SLOC | `+67` (`+6.3%`) | `+28` (`+2.5%`) | **`67`** `.feature` files (`+4`) · **`176`** active scenarios (`+11`), `0` `@ignore`, `0` `@disabled` |
| **Docs & Specs Lines** | `17,438` | `+994` (`+6.0%`) | `+473` (`+2.8%`) | Non-empty Markdown lines across `docs/`, `specs/`, `plans/`, `behavior/`, and root docs (**26** gallery / **27** CLI samples, **28** tutorials `00–27`) |
| **Source Files** | `509` | **`+12`** | `+4` | `502` `.rs` (`+12`) + `7` `.wgsl` (plus `67` `.feature` = `576` code/spec files) |
| **Workspace Crates** | `19` | `±0` | `±0` | `4` (M1) → `10` (M7) → `13` (M50) → `18` (`v0.27.x`) → **`19`** (`chip-bdd`) |
| **Design Surface** | `8` traits · `1,364` types · `6,807` fns | `±0` · `+56` · `+466` | `±0` · `+33` · `+249` | Trait count held at `8` across `+29.8k` SLOC of 4-axis CAM, physics-derived tools/materials, and arbitrary 3D pose/OBB stock |
| **Automated Tests** | `773` `#[test]` + `176` BDD scenarios | **`+88`** / **`+11`** | **`+41`** / **`+4`** | **`949`** distinct tests (`694` shipped `#[test]` + `79` `chip-bdd` meta-tests + `176` BDD scenarios); `948` passing + `1` ignored in `cargo test --workspace` |
| **3-Driver BDD Parity** | `512 / 512` (`0` NYS) | **`+33` runs** | **`+12` runs** | `176/176` in-process · `161/161` CLI (`15` N/A) · `175/175` GUI (`1` N/A); enforced in CI (`--fail-on-unsupported`) |
| **Verification SLOC** | `128,785` (`38.2%` of Rust) | **`+16,216`** (`+1.6 pp`) | **`+6,809`** (`+0.6 pp`) | `72,882` unit/integration test SLOC + `54,770` `chip-bdd` + `1,133` `.feature` (`0.62:1` verification-to-production ratio) |
| **Cyclomatic Complexity** | `34,291` total · **`5.04`** avg/fn | `+2,586` · `+0.04` | `+1,186` · **`-0.01`** | Held remarkably steady (`5.00 → 5.03 → 5.05 → 5.04`) through `+29.8k` SLOC; avg fn length `48.0 → 49.1` SLOC |
| **Max Prod File LOC (shipped)** | **`3,039`** (`tool_library/mod.rs`) | `+734` (`+31.8%`) | `±0` | **`-30.9%` below historical peak (`4,399`)**; `5` shipped files exceed `2,500` LOC (3 driven by inline `mod tests`, 2 pure prod) — **Sawtooth #4 watch-item** |
| **P95 / Avg Prod File LOC** | **`1,825`** / **`700.5`** | `+178` / `+56.8` | `+83` / `+28.0` | Measured across shipped production `.rs` files (excluding `tests/`, `*_tests.rs`, `*_test.rs`, `tests.rs`, `chip-bdd`) |
| **Largest File Overall** | **`3,551`** (`gui_domain_mig.rs`) | `+1` | `±0` | `crates/chip-bdd/src/steps/gui_domain_mig.rs` (largest traditional test file: `project_integration.rs` at `2,932` LOC) |

> **Methodology note:** Extracted deterministically across all `401` first-parent commits (`6441f7e → 10ba589`) via [`scripts/update_progression.py`](../scripts/update_progression.py) using the same stateful Rust/WGSL comment+string lexer and brace-matched inline `#[cfg(test)] mod` scanner used in prior snapshots (reproducing all historical baselines without discontinuities). Combined Rust verification SLOC (`72,882` unit/integration + `54,770` `chip-bdd` = **`127,652`**, **`38.2%`** of all Rust SLOC) — or **`128,785` SLOC** including Gherkin `.feature` files — guards `206,791` SLOC of shipped non-test Rust code (a **`0.62:1`** verification-to-production ratio, up from `0.58:1` at `v0.31.0`).

---

## 2. Progression Over Time

### Daily Velocity & Quality Trajectory (Nov 17 – Dec 5, 2026)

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
| **2026-12-04** | **8** | **+7,129** | **311,760** | **+4 (`123`)** | **708** | **169** | **20.9%** | **37.2%** | **5.03** | **2,511** | **1,720** |
| **2026-12-05** | **20** | **+22,683** | **334,443** | **+8 (`131`)** | **773** | **176** | **21.8%** | **38.2%** | **5.04** | **3,039** | **1,825** |

### 19-Crate Architecture Breakdown at `v0.34.0` (`10ba589`)

| Crate | `10ba589` SLOC | Share | `Δ` vs `74a6340` | `Δ` Ph 32 | `Δ` Ph 33 | `Δ` Ph 34 | Primary Change (`v0.31.0+cln → v0.34.0`) |
|---|---:|---:|---:|---:|---:|---:|---|
| **`chip-gui`** | **86,912** | **26.0%** | **`+7,556`** | `+91` | `+2,870` | `+4,595` | **Ph 33–34 UI centerpiece:** Global Tool Library & unified material/derived preset UX (`M127-B`), Machine Manager layout polish (`25bdd85`), sim-visibility split (`39a8a78`), unified per-setup orientation/stock Setup Inspector, 27-pt OBB overlay, & rotary chuck gizmo sync (`M129–M131`, Track B) |
| **`chip-cam`** | **59,069** | **17.7%** | **`+7,349`** | `+2,845` | `+578` | `+3,926` | **Ph 32 & Ph 34 kernel surge:** Box-stock rotary corner safety & multi-depth roughing (`M120`), off-axis eccentric 4-axis reach & spiral crest skimming (`M121`), rotary/preset-mismatch advisor (`M122`, `M127-A`), rotary chuck fixtures & SMW 20mm staggered opposing clamps (`M128`), zero-copy `model_transform` & arbitrary oriented OBB `stock_transform` + local-frame WCS (`M129–M130`, Track A) |
| **`chip-bdd`** | **54,770** | **16.4%** | **`+5,572`** | `+1,349` | `+2,041` | `+2,182` | Extended all 3 drivers (`InProcess`, `CliDriver`, `GuiDriver`) across `4` new `.feature` files (`+11` scenarios → **`512/512`, `0` NYS**) |
| **`chip-cli`** | **23,125** | **6.9%** | **`+1,957`** | `+32` | `+1,007` | `+918` | **Overtook `chip-project` & `chip-stock` → #4 crate:** CLI global tool catalog & derived preset parity (`M127-A`), per-setup model/stock orientation & rotary fixture CLI commands (`M128–M131`) |
| `chip-project` | 22,940 | 6.9% | `+949` | `+24` | `+333` | `+592` | Canonical `material_id` & derived preset serialization (`M124–M125`), `Setup.model_transform` / `Setup.stock_transform` schema & lossless stock mode switching (`M129–M130`, Track A) |
| `chip-stock` | 22,318 | 6.7% | `+1,080` | `+622` | `±0` | `+458` | Part-window vs holding-stub metrology & GPU mask (`M123`, `+45` WGSL), analytic OBB/cylinder rotated stock simulation (`M130`, Track A) |
| `chip-cad` | 13,202 | 3.9% | `+150` | `±0` | `±0` | `+150` | Zero-copy model pose support (`M129`, `+143`) + debug CI wall-clock test budget relaxation (`10ba589`, `+7`) |
| **`chip-sim`** | **9,627** | **2.9%** | **`+1,955`** | `+1,812` | `±0` | `+143` | **Phase 32 metrology centerpiece (`+1,812`):** Off-axis rotary centerline-void warning, part-window vs holding-stub error metrics (`M123`), & rotated OBB simulation plumbing (`M130`) |
| **`chip-tools`** | **8,328** | **2.5%** | **`+1,779`** | `±0` | `+1,779` | `±0` | **Overtook `chip-demos` → #9 crate (Phase 33):** Canonical `material_id`, `PresetMatchQuality`, 13 built-in materials (`epoxy-tooling-board`, `machinable-wax`), global tool catalog, & physics-derived `Auto (Derived)` engine (`M124–M126`) |
| `chip-demos` | 7,305 | 2.2% | `±0` | `±0` | `±0` | `±0` | Stable (`26` gallery / `27` CLI `--sample` projects) |
| **`chip-machines`** | **5,060** | **1.5%** | **`+1,355`** | `±0` | `+1,315` | `+40` | **Overtook `chip-sketch` → #11 crate:** Harmonized global tool/preset references per built-in machine (`M126`) & Makera Z1 naming/alias (`M128`) |
| `chip-sketch` | 4,772 | 1.4% | `±0` | `±0` | `±0` | `±0` | Stable |
| `chip-post` | 3,539 | 1.1% | `±0` | `±0` | `±0` | `±0` | Stable |
| `chip-geom2d` | 3,303 | 1.0% | `±0` | `±0` | `±0` | `±0` | Stable |
| `chip-bvh` | 2,790 | 0.8% | `±0` | `±0` | `±0` | `±0` | Stable |
| `chip-math` | 2,418 | 0.7% | `±0` | `±0` | `±0` | `±0` | Stable |
| `chip-fixtures` | 2,275 | 0.7% | `±0` | `±0` | `±0` | `±0` | Stable |
| `chip-cl` | 1,476 | 0.4% | `+110` | `+110` | `±0` | `±0` | Rotary cycle-time parity (`M122`) |
| `chip-mesh-io` | 1,214 | 0.4% | `±0` | `±0` | `±0` | `±0` | Stable |

### Phases 32–34 Commit-by-Commit Audit (`M120–M131`, `a59cf83..10ba589`)

| Commit | Phase / Milestone | Δ Rust SLOC (Phys) | Δ `#[test]` (Test SLOC) | Δ BDD | Avg Cx/Fn | Key Engineering Changes |
|---|---|---:|---:|---:|---:|---|
| `a59cf83` | Ph 31 Docs | `±0` (`±0`) | `±0` (`+0`) | `±0` | `5.00` | Refreshed progression dashboard & report for `v0.31.0 + cleanup` |
| `f806f66` | Ph 32 Plan | `±0` (`±0`) | `±0` (`+0`) | `±0` | `5.00` | Added Phase 32 roadmap & `M120–M123` plans for 4th-axis rotary hardening |
| `e9f257f` | `M122` | `+911` (`+1,001`) | `+5` (`+512`) | `±0` | `5.00` | Rotary-aware machinability advisor & `chip-cl` cycle-time parity (`+5` tests) |
| `80659ba` | `M120` | `+2,196` (`+2,372`) | `+4` (`+721`) | `±0` | `5.03` | Box-stock rotary corner safety & stock-aware multi-depth roughing (`+4` tests) |
| `02f3a03` | `M123` | `+1,225` (`+1,348`) | `+7` (`+778`) | `±0` | `5.03` | Off-axis rotary centerline-void warning & CPU/GPU part-window vs holding-stub metrology (`+45` WGSL, `+7` tests) |
| `bdbacf8` | `M121` | `+1,184` (`+1,329`) | `+5` (`+808`) | `±0` | `5.03` | Off-axis eccentric 4-axis reach & under-axis finishing (`+5` tests) |
| `c29be97` | Ph 32 Polish | `+1,369` (`+1,494`) | `±0` (`+12`) | **`+4`** | `5.03` | Spiral crest skimming, 3-driver Phase 32 BDD (`169` scenarios / `491` runs), & spec sync |
| `747ea25` | **Release** | `±0` (`±0`) | `±0` (`+0`) | `±0` | `5.03` | Tagged **`v0.32.0`** (`M120–M123`) |
| `39a8a78` | UX Fix | `+244` (`+271`) | `+2` (`+164`) | `±0` | `5.03` | Split simulation visibility from remaining stock & preserve rotary angle (`+2` tests) |
| `65a3d61` | Ph 33 Plan | `±0` (`±0`) | `±0` (`+0`) | `±0` | `5.03` | Updated `AGENTS.md` & added Phase 33 plans (`M124–M127`) |
| `bd259e4` | Roadmap | `±0` (`±0`) | `±0` (`+0`) | `±0` | `5.03` | Added future-phase orientation, fixture, & Makera Z1 roadmap items |
| `2d91299` | `M124` | `+537` (`+617`) | `+4` (`+315`) | `±0` | `5.03` | Canonical `material_id`, `PresetMatchQuality`, & 13 built-in materials (`epoxy-tooling-board`, `machinable-wax`) |
| `38bb198` | `M126` | `+2,176` (`+2,279`) | `+4` (`+302`) | `±0` | `5.03` | Unified global tool catalog & harmonized built-in material presets (`+4` tests) |
| `66eb193` | `M125` | `+1,055` (`+1,208`) | `+4` (`+487`) | `±0` | `5.03` | Physics-derived `Auto (Derived)` presets for any workpiece material (`+4` tests) |
| `41fac6b` | `M127-A` | `+1,245` (`+1,338`) | `+3` (`+653`) | `±0` | `5.04` | Preset-mismatch machinability advisor check & CLI global tool/derived preset parity (`+3` tests) |
| `7ae46f9` | `M127-B` | `+1,901` (`+2,005`) | `+4` (`+842`) | `±0` | `5.05` | GUI global Tool Library & unified material/preset UX (`tool_library/mod.rs` → `3,039` LOC, `+4` tests) |
| `876b01f` | `M127` | `+2,172` (`+2,383`) | `+1` (`+0`) | **`+3`** | `5.05` | `M127-C`: 3-driver Phase 33 BDD scenarios (`172` scenarios / `500` runs) & spec sync |
| `25bdd85` | UX Fix | `+593` (`+640`) | `+4` (`+384`) | `±0` | `5.05` | Fixed Machine Manager vertical creep, overlapping shanks, & card layout (`+4` tests) |
| `a0c9c60` | Roadmap | `±0` (`±0`) | `±0` (`+0`) | `±0` | `5.05` | Numbered future-phase subitems in roadmap |
| `b144025` | **Release** | `±0` (`±0`) | `±0` (`+0`) | `±0` | `5.05` | Tagged **`v0.33.0`** (`M124–M127`) |
| `fea5a32` | Ph 34 Plan | `±0` (`±0`) | `±0` (`+0`) | `±0` | `5.05` | Added Phase 34 plans & specs (`M128–M131`) |
| `b419b4d` | `M129` | `+1,560` (`+1,807`) | `+5` (`+673`) | `±0` | `5.04` | Per-setup arbitrary model pose (`Setup.model_transform`), zero-copy WCS composition, viewport sync & CLI (`+5` tests) |
| `4bbc073` | `M128` | `+2,024` (`+2,255`) | `+6` (`+502`) | `±0` | `5.04` | Built-in Carvera Air / Makera Z1 4-jaw & 3-jaw rotary chucks, SMW 20mm `StaggeredCombined` default, opposing clamps, & Makera Z1 naming (`+6` tests) |
| `c0f349c` | `M130` | `+1,828` (`+2,072`) | `+12` (`+657`) | `±0` | `5.03` | Per-setup arbitrary oriented stock (`Setup.stock_transform`), analytic OBB/cylinder simulation, placement, & CLI (`+12` tests) |
| `c052a9b` | `M131` | `+3,946` (`+4,332`) | `+6` (`+687`) | **`+4`** | `5.02` | Unified desktop orientation & placement UX, 3-driver Phase 34 BDD parity (`176` scenarios / `512` runs), & spec sync (`+6` tests) |
| `b58874b` | Track A | `+1,683` (`+1,855`) | `+6` (`+701`) | `±0` | `5.03` | Per-axis `FixedBox` alignment, local-frame rotated stock & OBB WCS, lossless stock mode switching, & stock-clamping rotary workholding (`stock_grip_depth`, radially auto-opening jaws, bidirectional `Setup.rotary` sync, jaw/tailstock axial guards) |
| `33fb837` | Track B | `+1,956` (`+2,075`) | `+6` (`+1,372`) | `±0` | `5.04` | Setup Inspector usability polish, 27-pt OBB overlay, rotary gizmo deduplication, & headless GUI tests (`+6` tests) |
| `4697520` | **Release** | `±0` (`±0`) | `±0` (`+0`) | `±0` | `5.04` | Tagged **`v0.34.0`** (`M128–M131` + Track A/B polish) |
| `10ba589` | CI Test Fix | `+7` (`+9`) | `±0` (`+7`) | `±0` | `5.04` | Relaxed debug-build wall-clock budgets in `chip-cad` STEP timing tests for CI stability |

#### Top 10 Shipped Production `.rs` Files at `v0.34.0` (`5` Above `2,500` Ceiling — Sawtooth #4 Watch)

| Rank | File | Physical LOC | SLOC | Fns | Inline Test SLOC | Status vs `2,500` Ceiling |
|---:|---|---:|---:|---:|---:|---|
| 1 | `crates/chip-gui/src/panels/tool_library/mod.rs` | **3,039** | 2,858 | 18 | `1,673` | **Over ceiling (`+539`)** — `58.5%` inline `mod tests` (pure prod ~`1,280` LOC; #1 extraction target) |
| 2 | `crates/chip-gui/src/panels/setup_inspector/mod.rs` | **2,782** | 2,623 | 29 | `1,962` | **Over ceiling (`+282`)** — `74.8%` inline `mod tests` (pure prod ~`720` LOC; #2 extraction target) |
| 3 | `crates/chip-cli/src/commands/tools.rs` | **2,550** | 2,295 | 33 | `0` | **Over ceiling (`+50`)** — #1 pure-production file (Phase 33 global tool CLI commands) |
| 4 | `crates/chip-cam/src/stock.rs` | **2,535** | 2,308 | 57 | `577` | **Over ceiling (`+35`)** — grew with M130/Track A rotated OBB stock; extracting inline tests drops it `< 2,000` |
| 5 | `crates/chip-cam/src/strategies/rotary4axis_sim.rs` | **2,511** | 2,303 | 20 | `0` | **Over ceiling (`+11`)** — #2 pure-production file (Phase 32 box-stock & eccentric 4-axis roughing/finishing) |
| 6 | `crates/chip-cli/src/commands/setup.rs` | **2,493** | 2,227 | 26 | `259` | Near ceiling (`-7` margin; Phase 34 orientation/stock/fixture CLI flags) |
| 7 | `crates/chip-cam/src/machinability_advisor.rs` | **2,446** | 2,255 | 25 | `708` | Near ceiling (`-54` margin; Phase 32 rotary + Phase 33 preset-mismatch checks) |
| 8 | `crates/chip-machines/src/builtin_machines/carvera.rs` | **2,219** | 2,143 | 11 | `0` | Below ceiling (`-281` margin; Phase 33–34 harmonized tools & Makera Z1 alias) |
| 9 | `crates/chip-gui/src/panels/machine_manager.rs` | **2,193** | 2,062 | 20 | `590` | Below ceiling (`-307` margin; Phase 33 Machine Manager modal polish) |
| 10 | `crates/chip-cam/src/workholding/mod.rs` | **2,172** | 1,921 | 17 | `1,900` | Below ceiling (`-328` margin; `98.9%` inline `mod tests`) |

#### Top 6 Traditional Integration / Unit Test Files & Top 6 `chip-bdd` Harness Files

| Category | Rank | File | Physical LOC | SLOC | Notes |
|---|---:|---|---:|---:|---|
| **Rust Tests** | 1 | `crates/chip-project/tests/project_integration.rs` | **2,932** | 2,659 | `25` tests — largest traditional test file |
| **Rust Tests** | 2 | `crates/chip-stock/tests/gpu_parity.rs` | **2,745** | 2,487 | `16` tests — CPU/GPU heightmap & Tri-Dexel parity |
| **Rust Tests** | 3 | `crates/chip-sim/tests/driver_tests.rs` | **2,674** | 2,491 | `15` tests — simulation driver & metrology invariants |
| **Rust Tests** | 4 | `crates/chip-gui/src/panels/operation_inspector/tests.rs` | **2,648** | 2,461 | `10` tests — inspector UI state coverage |
| **Rust Tests** | 5 | `crates/chip-sim/tests/sim_integration.rs` | **2,443** | 2,198 | `18` tests — end-to-end simulation integration & Phase 32 rotary metrology |
| **Rust Tests** | 6 | `crates/chip-gui/src/viewport/pipeline_tests.rs` | **2,382** | 2,152 | `18` tests — viewport rendering, plate/datum & rotary gizmo tests |
| **`chip-bdd`** | 1 | `crates/chip-bdd/src/steps/gui_domain_mig.rs` | **3,551** | 3,231 | `77` fns — largest file overall (wave-2 split candidate #1) |
| **`chip-bdd`** | 2 | `crates/chip-bdd/src/driver/in_process.rs` | **2,685** | 2,510 | `62` fns — grew `+740` LOC across Phases 32–34 (crossed `2.5k`; split by domain) |
| **`chip-bdd`** | 3 | `crates/chip-bdd/src/steps/setups_ext.rs` | **2,565** | 2,334 | `65` fns — wave-2 split candidate #3 |
| **`chip-bdd`** | 4 | `crates/chip-bdd/src/driver/gui.rs` | **2,270** | 2,067 | `64` fns — below `2,500` LOC |
| **`chip-bdd`** | 5 | `crates/chip-bdd/src/steps/cam.rs` | **2,098** | 1,883 | `35` fns — below `2,500` LOC |
| **`chip-bdd`** | 6 | `crates/chip-bdd/src/steps/gui_ext.rs` | **1,996** | 1,783 | `37` fns — below `2,000` LOC *(followed by `steps/sketches.rs` `1,946`)* |

---

## 3. Key Engineering Conclusions (`74a6340` → `10ba589` · Phases 32–34)

### 1. Phase 32 (`v0.32.0`, `M120–M123`): Production-Grade 4th-Axis Rotary Safety & GPU Metrology
Phase 32 added `+6,885` Rust SLOC (`+45` WGSL SLOC), `+21` unit tests, and `+4` 3-driver BDD scenarios (`169` scenarios / `491` runs):
- **`M120` (`80659ba`):** Box-stock rotary corner safety & stock-aware multi-depth roughing, preventing first-pass over-engagement on rectangular blanks rotated on the A-axis.
- **`M121` (`bdbacf8`) + Polish (`c29be97`):** Off-axis eccentric 4-axis reach, under-axis finishing, and spiral crest skimming for eccentric rotary parts.
- **`M122` (`e9f257f`):** Rotary-aware machinability advisor checks and accurate `chip-cl` rotary cycle-time estimation (`+110` SLOC in `chip-cl`).
- **`M123` (`02f3a03`):** Off-axis rotary centerline-void warnings and CPU/GPU part-window vs holding-stub metrology (`stock_metrics.wgsl` `+45` SLOC, `chip-sim` `+1,812` SLOC).

### 2. Phase 33 (`v0.33.0`, `M124–M127`): Unified Global Tool Library & Physics-Derived Presets
Phase 33 added `+9,923` Rust SLOC, `+26` unit tests, and `+3` 3-driver BDD scenarios (`172` scenarios / `500` runs), pushing `chip-tools` past `chip-demos` (`#9`) and `chip-machines` past `chip-sketch` (`#11`):
- **`M124` (`2d91299`):** Canonical `material_id`, `PresetMatchQuality`, and an expanded **13-material** built-in catalog adding `epoxy-tooling-board` and `machinable-wax`.
- **`M125` (`66eb193`):** Physics-derived `Auto (Derived)` feeds/speeds engine computing safe cutting parameters automatically for any tool + workpiece material pairing.
- **`M126` (`38bb198`):** Unified global tool catalog and harmonized built-in material presets across all shipped machine definitions (`chip-machines` `+1,315` SLOC).
- **`M127` (`41fac6b`, `7ae46f9`, `876b01f`) + `25bdd85`:** Preset-mismatch machinability advisor warnings, CLI global tool/derived preset parity (`chip-cli` `+1,007` SLOC), unified desktop Tool Library & material/preset UX (`chip-gui` `+2,870` SLOC), Machine Manager layout fixes (vertical creep & shank overlap), and 3-driver BDD coverage.

### 3. Phase 34 (`v0.34.0`, `M128–M131` + Track A/B): Arbitrary 3D Model/Stock Pose, OBB Simulation & Rotary Chucks
Phase 34 was the largest single-phase architectural expansion since Phase 29 (`+13,004` Rust SLOC including `10ba589`, `+41` unit tests, `+4` 3-driver BDD scenarios → **`176` scenarios / `512` runs**):
- **`M128` (`4bbc073`) + Track A (`b58874b`):** Built-in **Carvera Air / Makera Z1 4-jaw & 3-jaw rotary module fixtures** with `stock_grip_depth`, radially auto-opening jaws, bidirectional `Setup.rotary` synchronization, axial jaw/tailstock toolpath guards, SMW 20mm `StaggeredCombined` default & opposing balanced clamps, and Makera Z1 naming/alias.
- **`M129` (`b419b4d`):** Per-setup arbitrary model orientation (`Setup.model_transform`) with zero-copy WCS composition, viewport sync, and CLI parity.
- **`M130` (`c0f349c`) + Track A (`b58874b`):** Per-setup arbitrary oriented stock (`Setup.stock_transform`), analytic OBB/cylinder simulation in `chip-stock` (`+458` SLOC), local-frame rotated bounds & OBB WCS, per-axis `FixedBox` alignment, and lossless stock mode switching.
- **`M131` (`c052a9b`) + Track B (`33fb837`):** Unified desktop orientation & placement UX in the Setup Inspector, 27-point OBB WCS overlay, rotary gizmo deduplication, headless GUI tests, and 3-driver Phase 34 BDD parity.

### 4. Rising Verification Discipline (`36.6% → 38.2%`) Alongside a Clear Sawtooth #4 Refactor Signal
- Verification share rose monotonically across all three releases: **`36.6%`** (`v0.31.0+cln`) → **`37.1%`** (`v0.32.0`) → **`37.6%`** (`v0.33.0`) → **`38.2%`** (`v0.34.0`), reaching **`128,785` total verification SLOC** (`0.62:1` verification-to-production ratio) and **`949` distinct automated tests** (`773` `#[test]` + `176` BDD scenarios; **`512/512`** 3-driver runs with **`0` NYS**).
- **`avg_fn_cx`** stayed virtually flat at **`5.04`** (`+0.04` over `+29.8k` SLOC) and workspace traits stayed at **`8`**.
- However, after 3 consecutive feature-heavy releases without a dedicated refactor pass, **5 shipped production files** have crossed the `2,500`-LOC guardrail (`max_file_loc = 3,039`, P95 `1,647 → 1,825`, Avg `643.7 → 700.5`). Encouragingly, **3 of the 5** (`tool_library/mod.rs`, `setup_inspector/mod.rs`, `stock.rs`) are only over `2,500` LOC because of inline `mod tests` (`4,212` combined inline test SLOC!), making a targeted **Sawtooth #4** cleanup fast and low-risk.

---

## 4. Prior (`v0.31.0 + cleanup` / `74a6340`) Recommendations — Status Scorecard

| # | `v0.31.0 + cleanup` Recommendation | Status | Exact Before → After Evidence (`74a6340 → 10ba589`) |
|---:|---|---|---|
| **1** | **Extract `tool_library/mod.rs` inline `mod tests` (`1,275` LOC) into `tool_library/tests.rs`** | **Overdue (Sawtooth #4)** | Grew `2,305 → 3,039` LOC during Phase 33 (`1,673` inline test SLOC); joined by `setup_inspector/mod.rs` (`2,782` LOC, `1,962` inline test SLOC) during Phase 34. |
| **2** | **Complete Wave-2 `chip-bdd` cleanup on `gui_domain_mig.rs` & `setups_ext.rs`** | **Deferred to Phase 35** | Both stayed flat (`3,551` and `2,565` LOC), while `driver/in_process.rs` grew `1,945 → 2,685` LOC across Phases 32–34. |
| **3** | **Keep deferred STEP roadmap Options B–D strictly data-driven** | **Held Discipline** | Zero speculative STEP rewrites; `chip-cad` added only `+150` SLOC (`M129` pose support + `10ba589` CI debug wall-clock relaxation). |
| **4** | **Guard `chip-bvh/src/bvh.rs` (`1,885`) & `step_periodic/planar.rs` (`1,834`)** | **Held Flat (`<2k`)** | Both held completely unchanged at `1,885` and `1,834` LOC, dropping cleanly out of the Top 12 shipped production files. |
| **5** | **Pair `rustc dead_code` CI with WCAG/unit source guards & sharded `bdd-report`** | **Queued for Phase 35** | Maintained `0` Clippy/`dead_code` warnings and `512/512` (`0` NYS) BDD parity across 3 releases; static UI lint and CI driver sharding remain queued. |

---

## 5. New Recommendations & Watch-Items Going Into Phase 35 (`v0.34.0` / `10ba589`)

1. **Sawtooth #4 Quick Win — Extract Inline `mod tests` From Top 3 Shipped Files Above `2,500` LOC:**
   - `crates/chip-gui/src/panels/tool_library/mod.rs` (`3,039` LOC; `1,673` inline test SLOC), `crates/chip-gui/src/panels/setup_inspector/mod.rs` (`2,782` LOC; `1,962` inline test SLOC), and `crates/chip-cam/src/stock.rs` (`2,535` LOC; `577` inline test SLOC) all drop cleanly below `2,000` LOC by moving their inline `mod tests` into sibling `tests.rs` files — cutting `max_file_loc` from `3,039` to `2,550` with zero production logic churn.
2. **Modularize the 2 Pure-Production Files Over `2,500` LOC (and Guard Two Near-Ceiling Files):**
   - Split `crates/chip-cli/src/commands/tools.rs` (`2,550` LOC) and `crates/chip-cam/src/strategies/rotary4axis_sim.rs` (`2,511` LOC) by subcommand/pass-stage, and watch `crates/chip-cli/src/commands/setup.rs` (`2,493` LOC, `-7` margin) and `crates/chip-cam/src/machinability_advisor.rs` (`2,446` LOC, `708` inline test SLOC). Doing so restores **0 shipped production files `> 2,500` LOC** and pulls `avg_fn_cx` back `≤ 5.00`.
3. **Complete Wave-2 `chip-bdd` Modularization (`3` Files `> 2,500` LOC):**
   - Split `crates/chip-bdd/src/steps/gui_domain_mig.rs` (`3,551` LOC), `crates/chip-bdd/src/driver/in_process.rs` (`2,685` LOC, `+740` in Phases 32–34), and `crates/chip-bdd/src/steps/setups_ext.rs` (`2,565` LOC) into domain-scoped submodules so parallel phase feature branches avoid merge contention on `in_process.rs`.
4. **Add Sample & Tutorial Coverage for Phase 34 Arbitrary Pose, OBB Stock & Rotary Chucks:**
   - The sample catalog (`26` gallery / `27` CLI `--sample` slugs) and illustrated tutorials (`28` guides, `00`–`27`) held steady through Phases 32–34. Adding a flagship sample/tutorial demonstrating per-setup `model_transform`, rotated OBB stock with local-frame WCS, and Carvera Air / Makera Z1 4-jaw rotary chuck workholding will make Phase 34's capabilities immediately discoverable.
5. **Parallelize `bdd-report` CI (`512` Runs) & Add Static WCAG/Unit Source Guards:**
   - With `512` 3-driver BDD runs per CI invocation (`1,536` under `CHIP_BDD_SEEDS=3`), shard `InProcess`, `CliDriver`, and `GuiDriver` jobs in CI and add a lightweight static source guard blocking Light-theme raw `Color32::from_rgb` regressions, raw `" mm"` `DragValue` suffixes, and non-`ModalShell` dialogs.
