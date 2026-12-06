# ChipCutter Project Progression Analysis (`6441f7e` → `f0e0be8` · `v0.35.0`)

> **Companion interactive dashboard:** [progression.html](./progression.html)  
> **Scope analyzed:** All **413** first-parent mainline commits (`6441f7e` → `f0e0be8`, covering **Phase 35: `v0.35.0` (`M132–M135`)** — 12 commits since prior snapshot `10ba589`, 13 commits since tag `v0.34.0` `4697520`), **4,164** unique blobs (`3,320` `.rs`, `47` `.wgsl`, `72` `.feature`, `725` `.md`)  
> **Time span:** **Nov 17, 2026 01:02 UTC → Dec 06, 2026 02:55 UTC** (**19.1 days**)  
> **Delivery milestones:** **135 / 135** milestones (`M1`–`M135`), **45** releases (`v0.7.0`–`v0.35.0`: `29` minor, `16` patch), **33** gallery cards (**34** documented / CLI `--sample` slugs), **34** illustrated tutorials (`00`–`33`)

---

## 1. Snapshot Summary at `v0.35.0` (`f0e0be8`)

| Metric | `f0e0be8` (`v0.35.0`) | `Δ` vs `10ba589` (`v0.34.0+CI`) | `Δ` vs `v0.34.0` (`4697520`) | Notes |
|---|---:|---:|---:|---|
| **Total Rust SLOC** | `337,454` | `+3,011` (`+0.9%`) | `+3,018` (`+0.9%`) | `375,031` physical `.rs` lines (`282,684` shipped 18 crates + `54,770` `chip-bdd`) |
| **Shipped-Crate Rust SLOC** | `282,684` | `+3,011` (`+1.1%`) | `+3,018` (`+1.1%`) | `18` shipped crates; Phase 35 led by `chip-demos` (`+1,537`), `chip-project` (`+655`), `chip-gui` (`+449`), `chip-fixtures` (`+353`), & `chip-cli` (`+17`) |
| **BDD Harness (`chip-bdd`) SLOC** | `54,770` | `±0` | `±0` | Zero churn in `behavior/` and `chip-bdd` during Phase 35 while holding **`512/512` (`0` NYS)** parity (`publish = false`) |
| **WGSL Shader SLOC** | `6,750` | `±0` | `±0` | Across `7` `.wgsl` compute & render shaders (unchanged since M123 GPU part-window metrology) |
| **Gherkin `.feature` Specs** | `1,133` SLOC | `±0` | `±0` | **`67`** `.feature` files · **`176`** active scenarios, `0` `@ignore`, `0` `@disabled` |
| **Docs & Specs Lines** | `19,037` | **`+1,599`** (`+9.2%`) | **`+1,599`** (`+9.2%`) | Non-empty Markdown lines across `docs/`, `specs/`, `plans/`, `behavior/`, and root docs (**33** gallery / **34** CLI samples, **34** tutorials `00–33`) |
| **Source Files** | `510` | **`+1`** | **`+1`** | `503` `.rs` (`+1`: `crates/chip-demos/src/phase35_samples.rs`) + `7` `.wgsl` (plus `67` `.feature` = `577` code/spec files) |
| **Workspace Crates** | `19` | `±0` | `±0` | `4` (M1) → `10` (M7) → `13` (M50) → `18` (`v0.27.x`) → **`19`** (`chip-bdd`) |
| **Design Surface** | `8` traits · `1,364` types · `6,850` fns | `±0` · `±0` · `+43` | `±0` · `±0` · `+43` | Trait count held at `8` and type count at `1,364` while shipping 7 new showcase samples & E2E/parity verification |
| **Automated Tests** | `787` `#[test]` + `176` BDD scenarios | **`+14`** / `±0` | **`+14`** / `±0` | **`963`** distinct tests (`708` shipped `#[test]` + `79` `chip-bdd` meta-tests + `176` BDD scenarios); `962` passing + `1` ignored in `cargo test --workspace` |
| **3-Driver BDD Parity** | `512 / 512` (`0` NYS) | `±0` | `±0` | `176/176` in-process · `161/161` CLI (`15` N/A) · `175/175` GUI (`1` N/A); enforced in CI (`--fail-on-unsupported`) |
| **Verification SLOC** | `129,824` (`38.1%` of Rust) | **`+1,039`** (`-0.1 pp`) | **`+1,046`** (`-0.1 pp`) | `73,921` unit/integration test SLOC (`21.9%`, `+0.1 pp`) + `54,770` `chip-bdd` + `1,133` `.feature` (`0.62:1` verification-to-production ratio) |
| **Cyclomatic Complexity** | `34,467` total · **`5.03`** avg/fn | `+176` · **`-0.01`** | `+179` · **`-0.01`** | Edged down `5.04 → 5.03` across Phase 35; avg fn length `49.1 → 49.3` SLOC |
| **Max Prod File LOC (shipped)** | **`3,039`** (`tool_library/mod.rs`) | `±0` | `±0` | **`-30.9%` below historical peak (`4,399`)**; same `5` shipped files exceed `2,500` LOC (3 driven by inline `mod tests`, 2 pure prod) — **Sawtooth #4 watch-item** |
| **P95 / Avg Prod File LOC** | **`1,825`** / **`705.1`** | `±0` / `+4.6` | `±0` / `+4.6` | Measured across shipped production `.rs` files (excluding `tests/`, `*_tests.rs`, `*_test.rs`, `tests.rs`, `chip-bdd`) |
| **Largest File Overall** | **`3,551`** (`gui_domain_mig.rs`) | `±0` | `±0` | `crates/chip-bdd/src/steps/gui_domain_mig.rs` (largest traditional test file: `project_integration.rs` at `2,932` LOC) |

> **Methodology note:** Extracted deterministically across all `413` first-parent commits (`6441f7e → f0e0be8`) via [`scripts/update_progression.py`](../scripts/update_progression.py) using the same stateful Rust/WGSL comment+string lexer and brace-matched inline `#[cfg(test)] mod` scanner used in prior snapshots (reproducing all historical baselines without discontinuities). Combined Rust verification SLOC (`73,921` unit/integration + `54,770` `chip-bdd` = **`128,691`**, **`38.1%`** of all Rust SLOC) — or **`129,824` SLOC** including Gherkin `.feature` files — guards `208,763` SLOC of shipped non-test Rust code (a **`0.62:1`** verification-to-production ratio).

---

## 2. Progression Over Time

### Daily Velocity & Quality Trajectory (Nov 17 – Dec 6, 2026)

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
| **2026-12-05** | **27** | **+25,591** | **337,351** | **+12 (`135`)** | **787** | **176** | **21.9%** | **38.1%** | **5.03** | **3,039** | **1,825** |
| **2026-12-06** | **5** | **+103** | **337,454** | **+0 (`135`)** | **787** | **176** | **21.9%** | **38.1%** | **5.03** | **3,039** | **1,825** |

### 19-Crate Architecture Breakdown at `v0.35.0` (`f0e0be8`)

| Crate | `f0e0be8` SLOC | Share | `Δ` vs `10ba589` (Ph 35) | `Δ` vs `4697520` (`v0.34.0`) | `Δ` vs `74a6340` (Ph 32–35) | Primary Change in Phase 35 (`10ba589 → f0e0be8`) |
|---|---:|---:|---:|---:|---:|---|
| **`chip-gui`** | **87,361** | **25.9%** | **`+449`** | `+449` | `+8,005` | Sample Projects Gallery modal sizing stability (`auto_shrink([false, false])`, 13-frame Dark/Light test, `M132`), 7 new gallery cards (`26 → 33`), loader/headless wiring, & extended `docs_samples_parity.rs` (`+153` test SLOC, `+2` tests, `M135`) |
| `chip-cam` | 59,069 | 17.5% | `±0` | `±0` | `+7,349` | Stable (zero kernel churn in Phase 35) |
| `chip-bdd` | 54,770 | 16.2% | `±0` | `±0` | `+5,572` | Stable (`512/512` 3-driver parity, `0` NYS) |
| **`chip-project`** | **23,595** | **7.0%** | **`+655`** | `+655` | `+1,604` | **Retook `#4` from `chip-cli`:** 7 full E2E showcase sample verification tests in `samples_coverage_e2e.rs` (`M132`) + tightened rotary/overhang metrology assertions (`7361ab6`, `f7b922b`, `8cccebd`) |
| `chip-cli` | 23,142 | 6.9% | `+17` | `+17` | `+1,974` | CLI `--sample` slug parity in `generate_sample.rs` (`27 → 34` documented slugs, `M132`) |
| `chip-stock` | 22,318 | 6.6% | `±0` | `±0` | `+1,080` | Stable |
| `chip-cad` | 13,202 | 3.9% | `±0` | `+7` | `+150` | Stable (`+7` since `v0.34.0` tag from `10ba589` CI debug timing budget relaxation) |
| `chip-sim` | 9,627 | 2.9% | `±0` | `±0` | `+1,955` | Stable |
| **`chip-demos`** | **8,842** | **2.6%** | **`+1,537`** | `+1,537` | `+1,537` | **Phase 35 centerpiece — retook `#9` from `chip-tools`:** New `phase35_samples.rs` (`7` showcase samples, `M132`) + rotary/overhang machining & metrology refinements (`7361ab6`, `f7b922b`, `8cccebd`) |
| `chip-tools` | 8,328 | 2.5% | `±0` | `±0` | `+1,779` | Stable (`#10` crate) |
| `chip-machines` | 5,060 | 1.5% | `±0` | `±0` | `+1,355` | Stable |
| `chip-sketch` | 4,772 | 1.4% | `±0` | `±0` | `±0` | Stable |
| `chip-post` | 3,539 | 1.0% | `±0` | `±0` | `±0` | Stable |
| `chip-geom2d` | 3,303 | 1.0% | `±0` | `±0` | `±0` | Stable |
| `chip-bvh` | 2,790 | 0.8% | `±0` | `±0` | `±0` | Stable |
| **`chip-fixtures`** | **2,628** | **0.8%** | **`+353`** | `+353` | `+353` | **Overtook `chip-math` → `#16` crate:** Deterministic synthetic STEP/STL showcase fixtures (`eccentric_crankshaft`, `step_stop_fixture`, `multibody_oriented_part`, `reach_measure_bosses`, `M132`) |
| `chip-math` | 2,418 | 0.7% | `±0` | `±0` | `±0` | Stable |
| `chip-cl` | 1,476 | 0.4% | `±0` | `±0` | `+110` | Stable |
| `chip-mesh-io` | 1,214 | 0.4% | `±0` | `±0` | `±0` | Stable |

### Phase 35 Commit-by-Commit Audit (`M132–M135`, `1014988..f0e0be8`)

| Commit | Phase / Milestone | Δ Rust SLOC (Phys) | Δ `#[test]` (Test SLOC) | Δ Docs Lines | Avg Cx/Fn | Key Engineering Changes |
|---|---|---:|---:|---:|---:|---|
| `1014988` | Ph 34 Docs | `±0` (`±0`) | `±0` (`+0`) | `+31` | `5.04` | Updated progression dashboard, analysis report, & `scripts/update_progression.py` through `v0.34.0` |
| `8134cd3` | Ph 35 Plan | `±0` (`±0`) | `±0` (`+0`) | `+403` | `5.04` | Added Phase 35 plans (`M132–M135`), specs, post-release progression rule in `AGENTS.md`, & future roadmap items |
| `9274442` | `M134` | `±0` (`±0`) | `±0` (`+0`) | `+57` | `5.04` | Refreshed existing tutorials, `fixture-plate-dowel-flip` sample doc, `README.md`, & landing page for Phases 30–34 |
| `815585d` | `M132` | **`+2,755`** (`+3,092`) | **`+12`** (`+810`) | `+211` | `5.03` | Added `7` built-in showcase samples (`phase35_samples.rs`, `33` gallery / `34` CLI slugs), synthetic STEP/STL fixtures, Sample Gallery modal sizing stability + 13-frame headless test, `7` E2E sample tests, sample docs & PNGs |
| `6d823b1` | `M133` | `±0` (`±0`) | `±0` (`+0`) | **`+871`** | `5.03` | Authored `6` illustrated tutorials (`28–33`, expanding library to `34` guides `00–33`) and cross-linked tutorial index & samples |
| `30156bb` | Roadmap | `±0` (`±0`) | `±0` (`+0`) | `+2` | `5.03` | Added future phase items `4.4` (sim video export) and `8.3` (cutting-speed heatmap) |
| `0646d0f` | `M135` | `+153` (`+166`) | `+2` (`+153`) | `+13` | `5.03` | Refreshed headless Xvfb+Vulkan sample & tutorial screenshots (`34/34` samples, `+26` tutorial PNGs), extended `docs_samples_parity` to `5/5`, & finalized Phase 35 specs |
| `7361ab6` | Demo Fix | `+50` (`+66`) | `±0` (`+25`) | `+1` | `5.03` | Fixed `triple-helix-overhang` machining window & 6-index finishing with refreshed E2E assertions & screenshots |
| `f7b922b` | Demo Fix | `+25` (`+25`) | `±0` (`+25`) | `+2` | `5.03` | Fixed `rotary-b-axis-fixture` to machine all 4 cardinal wrench flats (`B0/90/180/270`), lifting In-Tol `33.4% → 60.2%` & cutting RMS `1.411 → 0.466 mm` |
| `8cccebd` | Demo Fix | `+28` (`+31`) | `±0` (`+26`) | `±0` | `5.03` | Refined `rotary-crankshaft-fixture` with `HelicalFlowline` & `ToolCenterOnBoundary`, lifting In-Tol `43.7% → 89.3%` & cutting part error volume `16.13% → 1.27%` |
| `9733c86` | Roadmap | `±0` (`±0`) | `±0` (`+0`) | `+8` | `5.03` | Added future roadmap items `4.5`, `6.2`, `7.2`, and `9.1–9.4` (V-blocks, tutorial skill, camera fit, CLI/MCP) |
| `f0e0be8` | **Release** | `±0` (`±0`) | `±0` (`+0`) | `±0` | `5.03` | Tagged **`v0.35.0`** (`M132–M135`) |

#### Top 10 Shipped Production `.rs` Files at `v0.35.0` (`5` Above `2,500` Ceiling — Sawtooth #4 Watch)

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
| **`chip-bdd`** | 2 | `crates/chip-bdd/src/driver/in_process.rs` | **2,685** | 2,510 | `62` fns — crossed `2.5k` in Phases 32–34; split by domain |
| **`chip-bdd`** | 3 | `crates/chip-bdd/src/steps/setups_ext.rs` | **2,565** | 2,334 | `65` fns — wave-2 split candidate #3 |
| **`chip-bdd`** | 4 | `crates/chip-bdd/src/driver/gui.rs` | **2,270** | 2,067 | `64` fns — below `2,500` LOC |
| **`chip-bdd`** | 5 | `crates/chip-bdd/src/steps/cam.rs` | **2,098** | 1,883 | `35` fns — below `2,500` LOC |
| **`chip-bdd`** | 6 | `crates/chip-bdd/src/steps/gui_ext.rs` | **1,996** | 1,783 | `37` fns — below `2,000` LOC *(followed by `steps/sketches.rs` `1,946`)* |

---

## 3. Key Engineering Conclusions (`10ba589` → `f0e0be8` · Phase 35)

### 1. Showcase Sample Gallery Expansion & Modal Stability (`M132` + Demo Metrology Polish)
Phase 35 closed the discoverability gap flagged at `v0.34.0` by expanding `SAMPLE_CATALOG` from **`26 → 33` gallery cards** (**`27 → 34`** documented / CLI `--sample` slugs) with `+1,537` SLOC in `chip-demos`, `+353` SLOC in `chip-fixtures`, `+655` SLOC in `chip-project`, and `+449` SLOC in `chip-gui`:
- **7 new built-in showcase samples** (`crates/chip-demos/src/phase35_samples.rs`): `rotary-crankshaft-fixture`, `rotary-b-axis-fixture` (YAxis/B-axis), `multi-setup-oriented-stock`, `aluminum-6063-deep-bore`, `triple-helix-overhang`, `reach-measure-bosses`, and `yup-stl-rescue`, backed by deterministic synthetic STEP/STL fixtures in `chip-fixtures`.
- **Sample Gallery modal stability:** Stabilized `welcome_gallery.rs` sizing while preserving `resizable(true)` via `ScrollArea::auto_shrink([false, false])`, `modal_body_height`, plain-ASCII 0-match empty state with Clear Filter, and a 13-frame Dark/Light headless stability test.
- **E2E metrology verification & post-M135 demo hardening:** Added 7 full end-to-end sample tests in `samples_coverage_e2e.rs` (`0` crashes, `0` gouges, `0` fixture collisions) and tightened three flagship demos before tagging `v0.35.0` — `triple-helix-overhang` (6-index finishing), `rotary-b-axis-fixture` (all 4 cardinal wrench flats `B0/90/180/270`, In-Tol `33.4% → 60.2%`, RMS `1.411 → 0.466 mm`), and `rotary-crankshaft-fixture` (`HelicalFlowline` + `ToolCenterOnBoundary`, In-Tol `43.7% → 89.3%`, part error volume `16.13% → 1.27%`).

### 2. Six New Illustrated Tutorials (`28–33`) & Phases 30–34 Documentation Refresh (`M133`, `M134`)
Documentation volume grew by **`+1,599` non-empty Markdown lines (`+9.2%`, `17,438 → 19,037`)** — the largest single-phase documentation expansion in recent releases:
- **`M133` (`6d823b1`, `+871` docs lines):** Authored Tutorials `28`–`33` (`28` Per-Setup Orientation & Oriented Stock, `29` Off-Axis Rotary & Rotary Fixtures, `30` Global Tool Library & Auto Presets, `31` Overhang-Safe Milling & Advanced CAD, `32` Parametric Sketching / 3MF / SVG, `33` Scriptable CLI Project Authoring), expanding the library from **`28 → 34`** illustrated guides (`00`–`33`).
- **`M134` (`9274442`):** Refreshed existing tutorials, `fixture-plate-dowel-flip` (for the Phase 34 SMW 20mm `StaggeredCombined` grid & opposing clamps), root `README.md`, and `docs/index.html` to reflect Phases 30–34 accurately.

### 3. Headless Screenshot Capture & Automated Docs/Progression Parity Gates (`M135`)
- Extended `scripts/capture_sample_gallery.sh` (`1/34..34/34`) and `scripts/capture_tutorial_screenshots.sh` (`capture_27..capture_33`) with deterministic Xvfb+Vulkan headless recipes, adding `26` dedicated tutorial PNGs and refreshing Tutorials `00/15/16/23/25/26` plus `fixture-plate-dowel-flip`.
- Extended `crates/chip-gui/tests/docs_samples_parity.rs` (`+153` test SLOC, `+2` tests → **`5/5` passing**) to continuously enforce sample catalog parity (`33` cards / `34` documented), Markdown link/PNG header integrity, tutorial index `00–33` parity, landing page (`docs/index.html`) `34/34` + thumbnail sync, and `docs/progression.html` embedded JSON validity.

### 4. Zero Core-Kernel Complexity Drift (`5.04 → 5.03`) While Sawtooth #4 Awaits Phase 36
- Because Phase 35 added zero changes to `chip-cam`, `chip-stock`, `chip-sim`, `chip-tools`, `chip-machines`, `chip-bdd`, or `.wgsl` shaders, **`avg_fn_cx` edged down to `5.03` (`-0.01`)**, workspace traits stayed at **`8`**, types held at **`1,364`**, and unit-test share ticked up **`21.8% → 21.9%`** (`963` distinct tests, `129,824` total verification SLOC = `38.1%` of Rust, `512/512` 3-driver BDD parity with `0` NYS).
- The same **5 shipped production files** remain over the `2,500`-LOC guardrail (`max_file_loc = 3,039`, `P95 = 1,825`, `3` of the `5` dominated by inline `mod tests`), making a clean **Sawtooth #4** extraction pass the #1 maintainability priority entering Phase 36.

---

## 4. Prior (`v0.34.0` / `10ba589`) Recommendations — Status Scorecard

| # | `v0.34.0` Recommendation | Status | Exact Before → After Evidence (`10ba589 → f0e0be8`) |
|---:|---|---|---|
| **1** | **Sawtooth #4 quick win: extract inline `mod tests` from Top 3 shipped files `> 2,500` LOC** | **Deferred to Phase 36** | Phase 35 was exclusively samples/tutorials/docs; `tool_library/mod.rs` (`3,039`), `setup_inspector/mod.rs` (`2,782`), and `stock.rs` (`2,535`) held completely flat with zero new growth. |
| **2** | **Modularize 2 pure-production files `> 2,500` LOC (`tools.rs`, `rotary4axis_sim.rs`)** | **Deferred to Phase 36** | Both held unchanged at `2,550` and `2,511` LOC; `avg_fn_cx` improved slightly (`5.04 → 5.03`). |
| **3** | **Complete Wave-2 `chip-bdd` modularization (`3` files `> 2,500` LOC)** | **Deferred to Phase 36** | Zero churn in `chip-bdd` and `behavior/` during Phase 35; `gui_domain_mig.rs` (`3,551`), `in_process.rs` (`2,685`), and `setups_ext.rs` (`2,565`) held flat. |
| **4** | **Add Phase 34 sample & tutorial coverage for arbitrary pose, OBB stock & rotary chucks** | **Exceeded** | Shipped **7** new showcase samples (`26 → 33` gallery / `27 → 34` CLI slugs), **6** illustrated tutorials (`28–33` → `34` total `00–33`), full Phases 30–34 doc & headless Vulkan screenshot refresh, and `7` E2E sample verification tests. |
| **5** | **Parallelize `bdd-report` CI (`512` runs) & add static UI hygiene guards** | **Partial (Docs Gate)** | Extended `docs_samples_parity` to `5/5` tests (tutorials `00–33`, PNG headers, `docs/index.html` `34/34`, `progression.html` JSON); CI BDD sharding and static Light-theme/unit source lint remain queued for Phase 36. |

---

## 5. New Recommendations & Watch-Items Going Into Phase 36 (`v0.35.0` / `f0e0be8`)

1. **Sawtooth #4 Quick Win — Extract Inline `mod tests` From Top 3 Shipped Files Above `2,500` LOC:**
   - `crates/chip-gui/src/panels/tool_library/mod.rs` (`3,039` LOC; `1,673` inline test SLOC), `crates/chip-gui/src/panels/setup_inspector/mod.rs` (`2,782` LOC; `1,962` inline test SLOC), and `crates/chip-cam/src/stock.rs` (`2,535` LOC; `577` inline test SLOC) all drop cleanly below `2,000` LOC by moving their inline `mod tests` into sibling `tests.rs` files — cutting `max_file_loc` from `3,039` to `2,550` with zero production logic churn.
2. **Modularize the 2 Pure-Production Files Over `2,500` LOC (and Guard Two Near-Ceiling Files):**
   - Split `crates/chip-cli/src/commands/tools.rs` (`2,550` LOC) and `crates/chip-cam/src/strategies/rotary4axis_sim.rs` (`2,511` LOC) by subcommand/pass-stage, and watch `crates/chip-cli/src/commands/setup.rs` (`2,493` LOC, `-7` margin) and `crates/chip-cam/src/machinability_advisor.rs` (`2,446` LOC, `708` inline test SLOC). Doing so restores **0 shipped production files `> 2,500` LOC** and pulls `avg_fn_cx` back `≤ 5.00`.
3. **Complete Wave-2 `chip-bdd` Modularization (`3` Files `> 2,500` LOC):**
   - Split `crates/chip-bdd/src/steps/gui_domain_mig.rs` (`3,551` LOC), `crates/chip-bdd/src/driver/in_process.rs` (`2,685` LOC), and `crates/chip-bdd/src/steps/setups_ext.rs` (`2,565` LOC) into domain-scoped submodules so parallel phase feature branches avoid merge contention on `in_process.rs`.
4. **Parallelize `bdd-report` CI (`512` Runs) & Add Static WCAG/Unit Source Guards:**
   - With `512` 3-driver BDD runs per CI invocation (`1,536` under `CHIP_BDD_SEEDS=3`), shard `InProcess`, `CliDriver`, and `GuiDriver` jobs in CI and pair the M135 `docs_samples_parity` gate with a lightweight static source guard blocking Light-theme raw `Color32::from_rgb` regressions, raw `" mm"` `DragValue` suffixes, and non-`ModalShell` dialogs.
5. **Preserve Sample, Tutorial & E2E Metrology Parity Across Phase 36+ Roadmap Additions:**
   - Keep `docs_samples_parity` (`5/5`), `samples_coverage_e2e`, and headless Xvfb+Vulkan screenshot scripts synchronized as newly queued roadmap items (V-blocks `4.5`, sim video export `4.4`, cutting-speed heatmap `8.3`, camera fit `7.2`, CLI/MCP `9.1–9.4`) land.
