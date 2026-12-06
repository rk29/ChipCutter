# ChipCutter Project Progression Analysis (`6441f7e` → `efd8e81` · `v0.36.0+cln`)

> **Companion interactive dashboard:** [progression.html](./progression.html)  
> **Scope analyzed:** All **440** first-parent mainline commits (`6441f7e` → `efd8e81`, covering **Phase 36: `v0.36.0` (`M136–M140`) + Sawtooth #4 Maintenance & Hygiene Bundle (`v0.36.0+cln`, Tracks A–E)** — 9 commits since `v0.36.0` `2c98f4f`, 27 commits since `v0.35.0` `f0e0be8`), **4,360** unique blobs (`3,467` `.rs`, `48` `.wgsl`, `73` `.feature`, `772` `.md`)  
> **Time span:** **Nov 17, 2026 01:02 UTC → Dec 06, 2026 10:03 UTC** (**19.4 days**)  
> **Delivery milestones:** **140 / 140** milestones (`M1`–`M140`), **46** releases (`v0.7.0`–`v0.36.0`: `30` minor, `16` patch), **33** gallery cards (**34** documented / CLI `--sample` slugs), **34** illustrated tutorials (`00`–`33`), **53** MCP tools (`47` core headless + `6` live GUI)

---

## 1. Snapshot Summary at `v0.36.0+cln` (`efd8e81` · Sawtooth #4)

| Metric | `efd8e81` (`v0.36.0+cln`) | `Δ` vs `v0.36.0` (`2c98f4f`) | `Δ` vs `v0.35.0` (`f0e0be8`) | Notes |
|---|---:|---:|---:|---|
| **Total Rust SLOC** | `360,088` | `+2,322` (`+0.6%`) | `+22,634` (`+6.7%`) | `400,175` physical `.rs` lines (`302,301` shipped 19 crates + `57,787` `chip-bdd`); crossed **360k SLOC / 400k phys lines** via module-split headers + `ui_hygiene_guards.rs` |
| **Shipped-Crate Rust SLOC** | `302,301` | `+952` (`+0.3%`) | `+19,617` (`+6.9%`) | `19` shipped crates; Sawtooth #4 touched `chip-gui` (`+727`, incl. `+672` `ui_hygiene_guards.rs`), `chip-cli` (`+153`), & `chip-cam` (`+72`) |
| **BDD Harness (`chip-bdd`) SLOC** | `57,787` | `+1,370` (`+2.4%`) | `+3,017` (`+5.5%`) | Split all 4 largest files (`gui_domain_mig`, `in_process`, `setups_ext`, `gui`) into `36` domain submodules while holding **`520/520` (`0` NYS)** parity (`publish = false`) |
| **WGSL Shader SLOC** | `6,760` | `±0` | `+10` (`+0.1%`) | Across `7` `.wgsl` compute & render shaders (`tridexel_sweep.wgsl` by-value DX12/FXC guard active) |
| **Gherkin `.feature` Specs** | `1,151` SLOC | `±0` | `+18` (`+1.6%`) | **`68`** `.feature` files · **`179`** active scenarios, `0` `@ignore`, `0` `@disabled` |
| **Docs & Specs Lines** | `24,079` | `+5` (`+0.0%`) | **`+5,042`** (`+26.5%`) | Non-empty Markdown lines across `docs/`, `skills/`, `specs/`, `plans/`, `behavior/`, and root docs (`33` gallery / `34` CLI samples, `34` tutorials `00–33`) |
| **Source Files** | `605` | **`+60`** (`+11.0%`) | **`+95`** (`+18.6%`) | `598` `.rs` (`+60` focused submodules, sibling `tests.rs`, & `ui_hygiene_guards.rs`) + `7` `.wgsl` (plus `68` `.feature` = `673` code/spec files) |
| **Workspace Crates** | `20` | `±0` | **`+1`** | `4` (M1) → `10` (M7) → `13` (M50) → `18` (`v0.27.x`) → `19` (`chip-bdd`) → **`20`** (`chip-mcp`); **`0` `cargo deny` warnings** after updating yanked `pin-project-lite` (`0.2.17 → 0.2.19`) |
| **Design Surface** | `9` traits · `1,446` types · `7,402` fns | `±0` · `±0` · `+136` | `+1` · `+82` · `+552` | Clean module decomposition factored large handlers into smaller domain helpers (`+136` fns) with zero public trait or type churn |
| **Automated Tests** | `829` `#[test]` + `179` BDD scenarios | **`+5`** / `±0` | **`+42`** / **`+3`** | **`1,008`** distinct tests (`749` shipped `#[test]` + `80` `chip-bdd` meta-tests + `179` BDD scenarios; `1,007` passing + `1` ignored); `+5` static `ui_hygiene_guards` tests in `chip-gui` |
| **3-Driver BDD Parity** | `520 / 520` (`0` NYS) | `±0` | **`+8`** runs | `179/179` in-process · `163/163` CLI (`16` `@gui` N/A) · `178/178` GUI (`1` CLI-only N/A); **sharded into 9 parallel CI matrix jobs** (`3 OS × 3 drivers`, `--fail-on-unsupported`) |
| **Verification SLOC** | `138,495` (`38.1%` of Rust) | **`+2,007`** (`+0.3 pp`) | **`+8,671`** (`±0.0 pp`) | `79,557` unit/integration test SLOC (`22.1%`, `+637`) + `57,787` `chip-bdd` (`+1,370`) + `1,151` `.feature` (**`0.62:1`** verification-to-production ratio) |
| **Cyclomatic Complexity** | `36,562` total · **`4.94`** avg/fn | `+258` · **`-0.06`** | `+2,095` · **`-0.09`** | **Beat Phase 30's `4.98` post-M100 low** (well below the `≤ 5.00` target); avg fn length shrank `49.2 → 48.6` SLOC (`-0.6`) |
| **Max Prod File LOC (shipped)** | **`2,219`** (`carvera.rs`) | **`-820`** (`-27.0%`) | **`-820`** (`-27.0%`) | **`-49.6%` below historical peak (`4,399`)**; **`0` shipped files exceed `2,500` LOC** (down from `6`, restoring `281` LOC headroom to ceiling) |
| **P95 / Avg Prod File LOC** | **`1,663`** / **`652.0`** | **`-162`** / **`-47.8`** | **`-162`** / **`-53.1`** | Sharp drop across `431` shipped production `.rs` files (excluding `tests/`, `*_tests.rs`, `*_test.rs`, `tests.rs`, `chip-bdd`) |
| **Max `chip-bdd` File LOC** | **`2,098`** (`steps/cam.rs`) | **`-1,453`** (`-40.9%`) | **`-1,453`** (`-40.9%`) | **`0` `chip-bdd` files exceed `2,500` LOC** (down from `3`, plus `driver/gui.rs` split at `2,486` before crossing) |
| **Largest File Overall** | **`2,932`** (`project_integration.rs`) | **`-619`** (`-17.4%`) | **`-619`** (`-17.4%`) | Traditional integration test file (`crates/chip-project/tests/project_integration.rs`, `25` tests) |

> **Methodology note:** Extracted deterministically across all `440` first-parent commits (`6441f7e → efd8e81`) via [`scripts/update_progression.py`](../scripts/update_progression.py) using the same stateful Rust/WGSL comment+string lexer and brace-matched inline `#[cfg(test)] mod` scanner used in prior snapshots (reproducing all historical baselines without discontinuities). `Δ vs v0.36.0` (`2c98f4f`) isolates the Sawtooth #4 maintenance & hygiene bundle (`424dd5d..efd8e81`, Tracks A–E), while `Δ vs v0.35.0` (`f0e0be8`) captures all of Phase 36 plus Sawtooth #4. Combined Rust verification SLOC (`79,557` unit/integration + `57,787` `chip-bdd` = **`137,344`**, **`38.1%`** of all Rust SLOC) — or **`138,495` SLOC** including Gherkin `.feature` files — guards `222,744` SLOC of shipped non-test Rust code (a **`0.62:1`** verification-to-production ratio).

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
| 2026-12-05 | 27 | +25,591 | 337,351 | +12 (`135`) | 787 | 176 | 21.9% | 38.1% | 5.03 | 3,039 | 1,825 |
| **2026-12-06** | **32** | **+22,737** | **360,088** | **+5 (`140`)** | **829** | **179** | **22.1%** | **38.1%** | **4.94** | **2,219** | **1,663** |

### 20-Crate Architecture Breakdown at `v0.36.0+cln` (`efd8e81`)

| Crate | `efd8e81` SLOC | Share | `Δ` vs `2c98f4f` (Sawtooth #4) | `Δ` vs `f0e0be8` (Ph 36 + S#4) | Primary Change in Sawtooth #4 (`2c98f4f → efd8e81`) |
|---|---:|---:|---:|---:|---|
| **`chip-gui`** | **92,606** | **25.7%** | **`+727`** | `+5,245` | Extracted inline tests from `tool_library/mod.rs` (`3,039 → 1,265`) & `setup_inspector/mod.rs` (`2,782 → 699`), split `app/mcp_bridge.rs` (`2,561`) into 7 submodules (max `664` LOC), & added `ui_hygiene_guards.rs` (`+672` SLOC, `+5` static `#[test]` guards) |
| **`chip-cam`** | **59,141** | **16.4%** | **`+72`** | `+72` | Extracted inline tests from `stock.rs` (`2,535 → 1,898`) & `machinability_advisor.rs` (`2,446 → 1,673`) and split `strategies/rotary4axis_sim.rs` (`2,511`) into 6 focused submodules (max `756` LOC) |
| **`chip-bdd`** | **57,787** | **16.0%** | **`+1,370`** | `+3,017` | Completed Wave-2 modularization: split `driver/in_process.rs` (`2,912 → 8` files), `driver/gui.rs` (`2,486 → 8` files), `steps/gui_domain_mig.rs` (`3,551 → 10` files), & `steps/setups_ext.rs` (`2,565 → 10` files); max file dropped `3,551 → 2,098` (`-40.9%`), `520/520` (`0` NYS) |
| **`chip-cli`** | **27,251** | **7.6%** | **`+153`** | `+4,109` | Split `commands/tools.rs` (`2,550`) into 7 submodules (max `611` LOC) and `commands/setup.rs` (`2,493`) into 7 submodules (max `745` LOC), preserving `#4` rank ahead of `chip-project` |
| `chip-project` | 23,681 | 6.6% | `±0` | `+86` | Stable |
| `chip-stock` | 22,473 | 6.2% | `±0` | `+155` | Stable (`+10` WGSL DX12/FXC fix from Ph 36 retained) |
| `chip-cad` | 13,202 | 3.7% | `±0` | `±0` | Stable |
| `chip-sim` | 9,776 | 2.7% | `±0` | `+149` | Stable |
| `chip-mcp` | 9,575 | 2.7% | `±0` | **`+9,575`** | Stable (`#9` crate, `47` core tools, `McpBackend` trait `#9`, zero external deps added in Ph 36) |
| `chip-demos` | 8,842 | 2.5% | `±0` | `±0` | Stable (`#10` crate) |
| `chip-tools` | 8,328 | 2.3% | `±0` | `±0` | Stable (`#11` crate) |
| `chip-machines` | 5,060 | 1.4% | `±0` | `±0` | Stable (`carvera.rs` at `2,219` LOC is now the largest shipped production file — `281` LOC under ceiling) |
| `chip-sketch` | 4,772 | 1.3% | `±0` | `±0` | Stable |
| `chip-post` | 3,765 | 1.0% | `±0` | `+226` | Stable |
| `chip-geom2d` | 3,303 | 0.9% | `±0` | `±0` | Stable |
| `chip-bvh` | 2,790 | 0.8% | `±0` | `±0` | Stable |
| `chip-fixtures` | 2,628 | 0.7% | `±0` | `±0` | Stable |
| `chip-math` | 2,418 | 0.7% | `±0` | `±0` | Stable |
| `chip-cl` | 1,476 | 0.4% | `±0` | `±0` | Stable |
| `chip-mesh-io` | 1,214 | 0.3% | `±0` | `±0` | Stable |

### Sawtooth #4 Commit-by-Commit Audit (`v0.36.0+cln`, Tracks A–E, `424dd5d..efd8e81`)

| Commit | Track | Δ Rust SLOC (Phys) | Δ `.rs` Files | Δ `#[test]` (Test SLOC) | Avg Cx/Fn | Max Prod / Max BDD | Key Engineering Changes |
|---|---|---:|---:|---:|---:|---:|---|
| `424dd5d` | Ph 36 Docs | `±0` (`±0`) | `±0` | `±0` (`+0`) | `5.00` | `3,039` / `3,551` | Updated progression dashboard, written analysis, & `scripts/update_progression.py` through `v0.36.0` (`+5` docs lines) |
| `ba3c0ac` | **Track B** | `+153` (`+191`) | `+12` | `±0` (`+3`) | `5.00` | `3,039` / `3,551` | Split `chip-cli/src/commands/tools.rs` (`2,550`) → 7 submodules (`args`, `catalog`, `crud`, `geometry`, `import_calc`, `mod`, `presets`; max `611` LOC) & `commands/setup.rs` (`2,493`) → 7 submodules (max `745` LOC); P95 `1,825 → 1,771` |
| `9a9afd4` | **Track A** | `-28` (`-25`) | `+4` | `±0` (`-38`) | `5.00` | **`2,561`** / `3,551` | Extracted inline `mod tests` into sibling test modules for `tool_library/mod.rs` (`3,039 → 1,265`), `setup_inspector/mod.rs` (`2,782 → 699`), `chip-cam/src/stock.rs` (`2,535 → 1,898`), & `machinability_advisor.rs` (`2,446 → 1,673`); P95 `1,771 → 1,676` |
| `1bebd27` | **Track B** | `+74` (`+84`) | `+6` | `±0` (`+0`) | `5.00` | **`2,511`** / `3,551` | Split `chip-gui/src/app/mcp_bridge.rs` (`2,561`) into 7 submodules (`dispatch`, `gui_tools`, `helpers`, `jobs`, `mod`, `schema`, `server`; max `664` LOC); P95 `1,676 → 1,667` |
| `518ebb9` | **Track E** | `±0` (`±0`) | `±0` | `±0` (`+0`) | `5.00` | `2,511` / `3,551` | Updated yanked `pin-project-lite` (`0.2.17 → 0.2.19`) in `Cargo.lock` — restored **`0` `cargo deny` warnings** |
| `fe5b5ad` | **Track B** | `+81` (`+107`) | `+5` | `±0` (`+0`) | `5.00` | **`2,219`** / `3,551` | Split `chip-cam/src/strategies/rotary4axis_sim.rs` (`2,511`) into 6 submodules (`flowline`, `mod`, `offset_field`, `spiral`, `strip_eval`, `void_probe`; max `756` LOC) — restored **`0` shipped files `> 2,500` LOC** (`P95 → 1,663`, `avg → 652.0`) |
| `4786bf9` | **Track C** | `+1,139` (`+1,293`) | `+14` | `±0` (`+0`) | **`4.94`** | `2,219` / `3,551` | Split `chip-bdd/src/driver/in_process.rs` (`2,912`) → 8 domain submodules (max `907` LOC) & `driver/gui.rs` (`2,486`) → 8 domain submodules (max `828` LOC), mirroring `driver/cli/`; `avg_fn_cx` dropped `5.00 → 4.94` |
| `3de81d5` | **Track D** | `+672` (`+799`) | `+1` | **`+5`** (`+672`) | `4.95` | `2,219` / `3,551` | Sharded CI `bdd-suite` into **9 parallel jobs** (`3 OS × 3 drivers`: `in-process`, `cli`, `gui`) & added `crates/chip-gui/tests/ui_hygiene_guards.rs` (`+5` static WCAG/unit/ModalShell/Unicode source guards wired into CI) |
| `efd8e81` | **Track C** | `+231` (`+286`) | `+18` | `±0` (`+0`) | **`4.94`** | **`2,219`** / **`2,098`** | Split `chip-bdd/src/steps/gui_domain_mig.rs` (`3,551`) → 10 submodules (max `799` LOC) & `steps/setups_ext.rs` (`2,565`) → 10 submodules (max `574` LOC) — restored **`0` `chip-bdd` files `> 2,500` LOC** (`max_bdd → 2,098`) |

#### Top 10 Shipped Production `.rs` Files at `v0.36.0+cln` (`0` Above `2,500` Ceiling!)

| Rank | File | Physical LOC | SLOC | Fns | Inline Test SLOC | Status vs `2,500` Ceiling |
|---:|---|---:|---:|---:|---:|---|
| 1 | `crates/chip-machines/src/builtin_machines/carvera.rs` | **2,219** | 2,143 | 11 | `0` | **Below ceiling (`-281` margin)** — machine catalog & harmonized tools (`Carvera` / `Carvera Air` / `Makera Z1`) |
| 2 | `crates/chip-gui/src/panels/machine_manager.rs` | **2,193** | 2,062 | 20 | `590` | Below ceiling (`-307` margin; `590` inline test SLOC — pure prod ~`1,540` LOC) |
| 3 | `crates/chip-cam/src/workholding/mod.rs` | **2,172** | 1,921 | 17 | `1,900` | Below ceiling (`-328` margin; `98.9%` inline `mod tests` — trivial future extraction) |
| 4 | `crates/chip-gui/src/panels/setup_inspector/stock_tab.rs` | **2,130** | 2,048 | 19 | `1,002` | Below ceiling (`-370` margin; `48.9%` inline `mod tests`) |
| 5 | `crates/chip-gui/src/viewport/sim_gpu_render/render_handle.rs` | **2,130** | 1,911 | 38 | `1,212` | Below ceiling (`-370` margin; `63.4%` inline `mod tests`) |
| 6 | `crates/chip-tools/src/envelope.rs` | **2,077** | 1,894 | 47 | `465` | Below ceiling (`-423` margin; tool geometry & collision envelopes) |
| 7 | `crates/chip-gui/src/app/mod.rs` | **2,057** | 1,860 | 87 | `155` | Below ceiling (`-443` margin; central desktop app coordinator) |
| 8 | `crates/chip-cli/src/commands/sketch.rs` | **2,050** | 1,794 | 24 | `0` | Below ceiling (`-450` margin; pure-prod CLI sketch commands) |
| 9 | `crates/chip-cam/src/rotary/mod.rs` | **2,028** | 1,760 | 51 | `850` | Below ceiling (`-472` margin; `48.3%` inline `mod tests`) |
| 10 | `crates/chip-cam/src/stock.rs` | **1,898** | 1,734 | 50 | `0` | Below ceiling (`-602` margin; down from `2,535` after Track A inline test extraction) |

#### Top 6 Traditional Integration / Unit Test Files & Top 6 `chip-bdd` Harness Files (`0` `chip-bdd` Above `2,500`!)

| Category | Rank | File | Physical LOC | SLOC | Notes |
|---|---:|---|---:|---:|---|
| **Rust Tests** | 1 | `crates/chip-project/tests/project_integration.rs` | **2,932** | 2,659 | `25` tests — largest file overall after `gui_domain_mig.rs` split |
| **Rust Tests** | 2 | `crates/chip-stock/tests/gpu_parity.rs` | **2,881** | 2,610 | `17` tests — CPU/GPU heightmap & Tri-Dexel parity |
| **Rust Tests** | 3 | `crates/chip-sim/tests/driver_tests.rs` | **2,674** | 2,491 | `15` tests — simulation driver & metrology invariants |
| **Rust Tests** | 4 | `crates/chip-gui/src/panels/operation_inspector/tests.rs` | **2,648** | 2,461 | `10` tests — inspector UI state coverage |
| **Rust Tests** | 5 | `crates/chip-sim/tests/sim_integration.rs` | **2,443** | 2,198 | `18` tests — end-to-end simulation integration & Phase 32 rotary metrology |
| **Rust Tests** | 6 | `crates/chip-gui/src/viewport/pipeline_tests.rs` | **2,382** | 2,152 | `18` tests — viewport rendering, plate/datum & rotary gizmo tests |
| **`chip-bdd`** | 1 | `crates/chip-bdd/src/steps/cam.rs` | **2,098** | 1,883 | `35` fns — **new largest `chip-bdd` file (`-402` below `2,500` ceiling!)** |
| **`chip-bdd`** | 2 | `crates/chip-bdd/src/steps/gui_ext.rs` | **1,996** | 1,783 | `37` fns — below `2,000` LOC |
| **`chip-bdd`** | 3 | `crates/chip-bdd/src/steps/sketches.rs` | **1,946** | 1,758 | `50` fns — below `2,000` LOC |
| **`chip-bdd`** | 4 | `crates/chip-bdd/src/steps/post_ext.rs` | **1,850** | 1,679 | `37` fns — below `2,000` LOC |
| **`chip-bdd`** | 5 | `crates/chip-bdd/src/tests.rs` | **1,735** | 1,542 | `32` fns (`22` meta-tests) — below `2,000` LOC |
| **`chip-bdd`** | 6 | `crates/chip-bdd/src/steps/sim_ext.rs` | **1,717** | 1,537 | `40` fns — below `2,000` LOC *(followed by `steps/cad_ext.rs` `1,617`)* |

---

## 3. Key Engineering Conclusions (`2c98f4f` → `efd8e81` · Sawtooth #4 `v0.36.0+cln`)

### 1. Shipped Production Modularity Restored to `0` Files Over `2,500` LOC (Tracks A & B)
In 4 surgical refactoring commits (`ba3c0ac`, `9a9afd4`, `1bebd27`, `fe5b5ad`) with **zero behavioral changes**, Sawtooth #4 cleared all **6** over-ceiling shipped files plus both near-ceiling files (`setup.rs` at `2,493`, `machinability_advisor.rs` at `2,446`):
- **Track A (`9a9afd4`):** Extracted inline `mod tests` into sibling test modules for `tool_library/mod.rs` (`3,039 → 1,265` LOC), `setup_inspector/mod.rs` (`2,782 → 699` LOC), `chip-cam/src/stock.rs` (`2,535 → 1,898` LOC), and `machinability_advisor.rs` (`2,446 → 1,673` LOC).
- **Track B (`ba3c0ac`, `1bebd27`, `fe5b5ad`):** Decomposed all 4 pure-production files into cohesive domain submodules: `commands/tools.rs` (`2,550 → 7` files, max `611`), `commands/setup.rs` (`2,493 → 7` files, max `745`), `app/mcp_bridge.rs` (`2,561 → 7` files, max `664`), and `strategies/rotary4axis_sim.rs` (`2,511 → 6` files, max `756`).
- **Result:** `max_file_loc` plunged **`3,039 → 2,219` (`-820` LOC, `-27.0%`, `-49.6%` below historical peak `4,399`)**, `P95` fell **`1,825 → 1,663` (`-162`)**, and `avg_file_loc` fell **`699.8 → 652.0` (`-47.8`)**.

### 2. Wave-2 `chip-bdd` Modularization & New Post-M100 Low Complexity `4.94` (Track C)
- **`4786bf9` & `efd8e81`:** Split all 4 largest `chip-bdd` files into **36** domain-aligned submodules mirroring `driver/cli/`: `driver/in_process.rs` (`2,912 → 8` files, max `907`), `driver/gui.rs` (`2,486 → 8` files, max `828`), `steps/gui_domain_mig.rs` (`3,551 → 10` files, max `799`), and `steps/setups_ext.rs` (`2,565 → 10` files, max `574`).
- **Result:** `max_bdd_loc` plunged **`3,551 → 2,098` (`-1,453` LOC, `-40.9%`)** with **`0` `chip-bdd` files `> 2,500` LOC** and zero loss of 3-driver parity (**`520/520`**, `0` NYS), while cleaner helper factoring pulled workspace-wide **`avg_fn_cx`** down **`5.00 → 4.94` (`-0.06`, beating Phase 30's `4.98` post-M100 low)** and shortened `avg_fn_len` (`49.2 → 48.6` SLOC).

### 3. CI Parallelization, Static UI Hygiene Guards, & Zero-Warning Supply Chain (Tracks D & E)
- **Track D (`3de81d5`):** Extracted BDD execution in `.github/workflows/ci.yml` into a **`3 OS × 3 driver` (`9`-job) parallel `bdd-suite` matrix** (`in-process`, `cli`, `gui` on Ubuntu, Windows, macOS), cutting wall-clock CI latency across `520` scenario runs. Added [`crates/chip-gui/tests/ui_hygiene_guards.rs`](../crates/chip-gui/tests/ui_hygiene_guards.rs) (`799` phys LOC, **`+5` `#[test]` fns**, pushing total distinct tests to **`1,008`**) to statically block exotic Unicode UI glyphs, hardcoded `" mm"` `DragValue` suffixes, unguarded `egui::Window::new` modals bypassing `ModalShell`, and raw `Color32::from_rgb` colors in panels.
- **Track E (`518ebb9`):** Updated yanked `pin-project-lite` (`0.2.17 → 0.2.19`) in `Cargo.lock`, restoring **`0` `cargo deny` warnings** across the 20-crate workspace.

### 4. Phase 36 (`v0.36.0`) Foundation Remains Intact & Battle-Hardened
Sawtooth #4 sits cleanly atop Phase 36's (`M136–M140`) major capabilities — auto-generated `docs/cli-reference.{html,md}`, full-parity `skills/chipcutter-cli/` + `skills/chipcutter-tutorial-author/`, zero-new-dep `chip-mcp` (`#20` crate, `McpBackend` trait `#9`), **53** MCP tools (`47` core headless + `6` live GUI), `docs/mcp-and-agents.md`, and DX12/FXC `tridexel_sweep.wgsl` protection — leaving the codebase at its cleanest structural state before Phase 37 backlog delivery.

---

## 4. Prior (`v0.36.0` / `2c98f4f`) Recommendations — Status Scorecard

| # | `v0.36.0` Recommendation | Status | Exact Before → After Evidence (`2c98f4f → efd8e81`) |
|---:|---|---|---|
| **1** | **Sawtooth #4 quick win: extract inline `mod tests` from Top 3 shipped files `> 2,500` LOC** | **Exceeded (`9a9afd4`)** | Extracted inline tests from **4** files (including near-ceiling `machinability_advisor.rs`): `tool_library/mod.rs` (`3,039 → 1,265`), `setup_inspector/mod.rs` (`2,782 → 699`), `stock.rs` (`2,535 → 1,898`), & `machinability_advisor.rs` (`2,446 → 1,673`). |
| **2** | **Modularize 3 pure-production files `> 2,500` LOC & guard near-ceiling `setup.rs`** | **Completed (`ba3c0ac`, `1bebd27`, `fe5b5ad`)** | Split all 4 pure-prod files into 27 submodules (`mcp_bridge` max `664`, `tools` max `611`, `setup` max `745`, `rotary4axis_sim` max `756`), restoring **`0` shipped files `> 2,500` LOC** (`max_file_loc 3,039 → 2,219`, `-27.0%`). |
| **3** | **Complete Wave-2 `chip-bdd` modularization before `driver/gui.rs` crosses `2,500` LOC** | **Completed (`4786bf9`, `efd8e81`)** | Split all 4 largest `chip-bdd` files (`in_process`, `gui`, `gui_domain_mig`, `setups_ext`) into 36 domain submodules; **`max_bdd_loc` plunged `3,551 → 2,098` (`-40.9%`)** with **`0` BDD files `> 2,500` LOC** and `avg_fn_cx → 4.94`. |
| **4** | **Parallelize `bdd-report` CI (`520` runs) & add static WCAG/unit/ModalShell UI guards** | **Completed (`3de81d5`, `518ebb9`)** | Sharded `bdd-suite` into a **9-job (`3 OS × 3 drivers`) CI matrix**, added **`+5` static `ui_hygiene_guards` tests** in `chip-gui` wired into CI, and cleared yanked `pin-project-lite` (`0` `cargo deny` warnings). |
| **5** | **Preserve full CLI Reference, Agent Skill, MCP, & Sample parity across Phase 37+ delivery** | **Active & Green** | All parity gates remain `100%` green post-Sawtooth #4 (`docs_samples_parity` `7/7`, `ui_hygiene_guards` `5/5`, `cli_docs_parity`, `cli_skill_parity`, `mcp_e2e`, `gui_mcp_e2e`, `520/520` BDD `0` NYS), ready for Phase 37 backlog work. |

---

## 5. New Recommendations & Watch-Items Going Into Phase 37 (`v0.36.0+cln` / `efd8e81`)

1. **Preserve the `< 2,500` LOC Shipped & `chip-bdd` Ceiling With Zero Regressions:**
   - With `max_file_loc` at `2,219` (`281` LOC headroom) and `max_bdd_loc` at `2,098` (`402` LOC headroom), keep new Phase 37 features modular from day one. Keep an eye on `chip-cam/src/workholding/mod.rs` (`2,172` LOC, `1,900` inline test SLOC) as workholding backlog items `4.5–4.7` land — extracting its inline tests into `workholding/tests.rs` will drop it to `~270` LOC in one step.
2. **Tighten Existing Static `ui_hygiene_guards` Allowlists Opportunistically:**
   - Now that `crates/chip-gui/tests/ui_hygiene_guards.rs` (`5/5` tests) prevents new Light-theme raw `Color32`, hardcoded `" mm"` `DragValue`, exotic Unicode, and non-`ModalShell` dialog regressions in CI, opportunistically burn down legacy allowlist entries whenever touching older panels (`machine_manager.rs`, `setup_inspector/stock_tab.rs`, `app/mod.rs`).
3. **Deliver Queued UX & Workflow Polish (`Backlog 7.2–7.4`) With Full MCP/BDD/CLI Parity:**
   - Implement Backlog `7.3` (built-in sample model persistence on save), `7.4` (persistent bottom status bar with clickable MCP status toggle), and `7.2` (isometric camera reset/fit on load) while keeping `cli_docs_parity`, `cli_skill_parity`, `mcp_e2e`, `gui_mcp_e2e`, `docs_samples_parity` (`7/7`), and `520/520` 3-driver BDD parity green.
4. **Deliver Workholding Presets (`Backlog 4.5–4.7`) Inside Clean Modular Submodules:**
   - Add V-blocks (`4.5`), Inception Machines Low Profile Vise (`4.6`), and machinist parallels / 1-2-3 blocks (`4.7`) in dedicated workholding submodules with analytic collision envelopes, CLI/MCP parameters, and `chip-bdd` coverage inside the newly sharded `steps/setups_ext/fixtures_keepout.rs` and `driver/*/workholding.rs` modules.
5. **Keep Supply-Chain & Complexity Hygiene Automated (`avg_fn_cx ≤ 5.00`, `0` `cargo deny` Warnings):**
   - Retain `avg_fn_cx < 5.00` (currently `4.94`) and run `cargo deny check` alongside the new 9-job sharded `bdd-suite` CI matrix before every release cut so yanked crates or complexity drift are caught before tagging `v0.37.0`.
