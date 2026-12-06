# ChipCutter Project Progression Analysis (`6441f7e` → `2c98f4f` · `v0.36.0`)

> **Companion interactive dashboard:** [progression.html](./progression.html)  
> **Scope analyzed:** All **431** first-parent mainline commits (`6441f7e` → `2c98f4f`, covering **Phase 36: `v0.36.0` (`M136–M140`)** — 18 commits since `v0.35.0` `f0e0be8`), **4,287** unique blobs (`3,395` `.rs`, `48` `.wgsl`, `73` `.feature`, `771` `.md`)  
> **Time span:** **Nov 17, 2026 01:02 UTC → Dec 06, 2026 08:10 UTC** (**19.3 days**)  
> **Delivery milestones:** **140 / 140** milestones (`M1`–`M140`), **46** releases (`v0.7.0`–`v0.36.0`: `30` minor, `16` patch), **33** gallery cards (**34** documented / CLI `--sample` slugs), **34** illustrated tutorials (`00`–`33`), **53** MCP tools (`47` core headless + `6` live GUI)

---

## 1. Snapshot Summary at `v0.36.0` (`2c98f4f`)

| Metric | `2c98f4f` (`v0.36.0`) | `Δ` vs `v0.35.0` (`f0e0be8`) | `Δ` vs `v0.31.0+cln` (`74a6340`) | Notes |
|---|---:|---:|---:|---|
| **Total Rust SLOC** | `357,766` | `+20,312` (`+6.0%`) | `+53,135` (`+17.4%`) | `397,440` physical `.rs` lines (`301,349` shipped 19 crates + `56,417` `chip-bdd`) |
| **Shipped-Crate Rust SLOC** | `301,349` | `+18,665` (`+6.6%`) | `+45,916` (`+18.0%`) | `19` shipped crates (crossed 300k!); Phase 36 led by new `chip-mcp` (`+9,575`), `chip-gui` (`+4,518`), `chip-cli` (`+3,956`), `chip-post` (`+226`), `chip-stock` (`+155`), & `chip-sim` (`+149`) |
| **BDD Harness (`chip-bdd`) SLOC** | `56,417` | `+1,647` (`+3.0%`) | `+7,219` (`+14.7%`) | Added 3-driver MCP/automation BDD coverage + Phase 34 CLI CPU backend pinning while holding **`520/520` (`0` NYS)** parity (`publish = false`) |
| **WGSL Shader SLOC** | `6,760` | **`+10`** (`+0.1%`) | `+55` (`+0.8%`) | Across `7` `.wgsl` compute & render shaders (`tridexel_sweep.wgsl` refactored by value to eliminate DX12/FXC miscompilation in `12a8532`) |
| **Gherkin `.feature` Specs** | `1,151` SLOC | `+18` (`+1.6%`) | `+85` (`+8.0%`) | **`68`** `.feature` files (`+1`: `behavior/automation/mcp_and_cli_automation.feature`) · **`179`** active scenarios (`+3`), `0` `@ignore`, `0` `@disabled` |
| **Docs & Specs Lines** | `24,074` | **`+5,037`** (`+26.5%`) | **`+7,630`** (`+46.4%`) | Non-empty Markdown lines across `docs/`, `skills/`, `specs/`, `plans/`, `behavior/`, and root docs (auto-generated `docs/cli-reference.md`, `skills/chipcutter-cli/`, `skills/chipcutter-tutorial-author/`, `docs/mcp-and-agents.md`, `33` gallery / `34` CLI samples, `34` tutorials `00–33`) |
| **Source Files** | `545` | **`+35`** (`+6.9%`) | **`+48`** (`+9.7%`) | `538` `.rs` (`+35`) + `7` `.wgsl` (plus `68` `.feature` = `613` code/spec files) |
| **Workspace Crates** | `20` | **`+1`** | **`+1`** | `4` (M1) → `10` (M7) → `13` (M50) → `18` (`v0.27.x`) → `19` (`chip-bdd`) → **`20`** (`chip-mcp`, zero new third-party dependencies) |
| **Design Surface** | `9` traits · `1,446` types · `7,266` fns | `+1` · `+82` · `+416` | `+1` · `+138` · `+925` | Added trait `#9` (`McpBackend` in `chip-mcp/src/backend.rs`) cleanly decoupling MCP protocol/transports from standalone CLI & embedded GUI backends |
| **Automated Tests** | `824` `#[test]` + `179` BDD scenarios | **`+37`** / **`+3`** | **`+139`** / **`+14`** | **`1,003`** distinct tests (**crossed 1,000!** `744` shipped `#[test]` + `80` `chip-bdd` meta-tests + `179` BDD scenarios); `1,002` passing + `1` ignored in `cargo test --workspace` |
| **3-Driver BDD Parity** | `520 / 520` (`0` NYS) | **`+8`** runs | **`+41`** runs | `179/179` in-process · `163/163` CLI (`16` `@gui` N/A) · `178/178` GUI (`1` CLI-only N/A); enforced in CI (`--fail-on-unsupported`) |
| **Verification SLOC** | `136,488` (`37.8%` of Rust) | **`+6,664`** (`-0.3 pp`) | **`+23,919`** (`+1.2 pp`) | `78,920` unit/integration test SLOC (`22.1%`, `+0.2 pp`) + `56,417` `chip-bdd` + `1,151` `.feature` (`0.61:1` verification-to-production ratio) |
| **Cyclomatic Complexity** | `36,304` total · **`5.00`** avg/fn | `+1,837` · **`-0.03`** | `+4,599` · `±0.00` | Returned to the **`5.00`** target across Phase 36; avg fn length edged down `49.3 → 49.2` SLOC |
| **Max Prod File LOC (shipped)** | **`3,039`** (`tool_library/mod.rs`) | `±0` | `+734` | **`-30.9%` below historical peak (`4,399`)**; **`6`** shipped files now exceed `2,500` LOC (`+1`: `chip-gui/src/app/mcp_bridge.rs` at `2,561` LOC — 3 driven by inline `mod tests`, 3 pure prod) — **Sawtooth #4 watch-item** |
| **P95 / Avg Prod File LOC** | **`1,825`** / **`699.8`** | `±0` / **`-5.3`** | `+178` / `+56.1` | `avg_file_loc` dropped below `700` LOC across shipped production `.rs` files (excluding `tests/`, `*_tests.rs`, `*_test.rs`, `tests.rs`, `chip-bdd`) |
| **Largest File Overall** | **`3,551`** (`gui_domain_mig.rs`) | `±0` | `+1` | `crates/chip-bdd/src/steps/gui_domain_mig.rs` (largest traditional test file: `project_integration.rs` at `2,932` LOC) |

> **Methodology note:** Extracted deterministically across all `431` first-parent commits (`6441f7e → 2c98f4f`) via [`scripts/update_progression.py`](../scripts/update_progression.py) using the same stateful Rust/WGSL comment+string lexer and brace-matched inline `#[cfg(test)] mod` scanner used in prior snapshots (reproducing all historical baselines without discontinuities). Combined Rust verification SLOC (`78,920` unit/integration + `56,417` `chip-bdd` = **`135,337`**, **`37.8%`** of all Rust SLOC) — or **`136,488` SLOC** including Gherkin `.feature` files — guards `222,429` SLOC of shipped non-test Rust code (a **`0.61:1`** verification-to-production ratio).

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
| **2026-12-06** | **23** | **+20,415** | **357,766** | **+5 (`140`)** | **824** | **179** | **22.1%** | **37.8%** | **5.00** | **3,039** | **1,825** |

### 20-Crate Architecture Breakdown at `v0.36.0` (`2c98f4f`)

| Crate | `2c98f4f` SLOC | Share | `Δ` vs `f0e0be8` (Ph 36) | `Δ` vs `74a6340` (Ph 32–36) | Primary Change in Phase 36 (`f0e0be8 → 2c98f4f`) |
|---|---:|---:|---:|---:|---|
| **`chip-gui`** | **91,879** | **25.7%** | **`+4,518`** | `+12,523` | Embedded opt-in Streamable HTTP MCP server (`app/mcp_bridge.rs`, `2,561` LOC), 6 live GUI tools + `chipcutter://gui/state`, `Settings → MCP Server` & in-app client setup guide (`settings.rs`), `--mcp-*` launch flags, `gui_mcp_integration.rs`, `gui_mcp_e2e.rs`, & `docs_samples_parity.rs` (`7/7` tests) |
| `chip-cam` | 59,069 | 16.5% | `±0` | `+7,349` | Stable (zero kernel churn in Phase 36) |
| **`chip-bdd`** | **56,417** | **15.8%** | **`+1,647`** | `+7,219` | Added 3-driver MCP/automation BDD (`phase36_shared.rs`, `phase36_mcp_automation.rs`, `driver/cli/phase36.rs`, `in_process.rs`, `gui.rs`, `M140`) + CPU backend pinning in Phase 34 CLI BDD (`12a8532`); **`520/520` (`0` NYS)** |
| **`chip-cli`** | **27,098** | **7.6%** | **`+3,956`** | `+5,930` | **Retook `#4` from `chip-project`:** Pure-Rust `clap` CLI reference generator `docgen` + `cli_docs_parity.rs` (`M136`), `cli_skill_parity.rs` (`M137`), standalone `chipcutter mcp` subcommand (`M138`), `mcp_cli_smoke.rs` (`M140`), & CPU-vs-GPU positive removal assertions (`12a8532`) |
| `chip-project` | 23,681 | 6.6% | `+86` | `+1,690` | Undo/history hooks for GUI MCP (`M139`), portable saved asset path normalization (`6d63336`), & triple-helix modulo-360 zero-unwind test (`edd6b49`) |
| **`chip-stock`** | **22,473** | **6.3%** | **`+155`** | `+1,235` | Static DX12/FXC WGSL guard in `gpu/context.rs` + tilted-stock multi-chord GPU parity test (`12a8532`), paired with `+10` WGSL SLOC (`6,750 → 6,760`) in `tridexel_sweep.wgsl` |
| `chip-cad` | 13,202 | 3.7% | `±0` | `+150` | Stable |
| `chip-sim` | 9,776 | 2.7% | `+149` | `+2,104` | Prevented multi-turn inter-operation rotary unwinds in `timeline.rs` (`9403921`) |
| **`chip-mcp`** | **9,575** | **2.7%** | **`+9,575`** | **`+9,575`** | **NEW `#9` crate (Phase 36 centerpiece, `M138`):** UI-agnostic, zero-new-dep JSON-RPC 2.0 MCP engine (`stdio` + Streamable HTTP), `McpBackend` trait (`#9`), 47 core CAM tools, 7 static resources, 2 templates, 4 prompts, bearer/Host/Origin security guards, `mcp_e2e.rs`, & portable saved asset normalization (`6d63336`) |
| `chip-demos` | 8,842 | 2.5% | `±0` | `+1,537` | Stable (`#10` crate; shifted `chip-tools` into `#11` / "Other") |
| `chip-tools` | 8,328 | 2.3% | `±0` | `+1,779` | Stable (`#11` crate) |
| `chip-machines` | 5,060 | 1.4% | `±0` | `+1,355` | Stable |
| `chip-sketch` | 4,772 | 1.3% | `±0` | `±0` | Stable |
| `chip-post` | 3,765 | 1.1% | `+226` | `+226` | Prevented multi-turn inter-operation rotary unwinds in post emitter (`9403921`) |
| `chip-geom2d` | 3,303 | 0.9% | `±0` | `±0` | Stable |
| `chip-bvh` | 2,790 | 0.8% | `±0` | `±0` | Stable |
| `chip-fixtures` | 2,628 | 0.7% | `±0` | `+353` | Stable |
| `chip-math` | 2,418 | 0.7% | `±0` | `±0` | Stable |
| `chip-cl` | 1,476 | 0.4% | `±0` | `+110` | Stable |
| `chip-mesh-io` | 1,214 | 0.3% | `±0` | `±0` | Stable |

### Phase 36 Commit-by-Commit Audit (`M136–M140`, `6beeede..2c98f4f`)

| Commit | Phase / Milestone | Δ Rust SLOC (Phys) | Δ `#[test]` (Test SLOC) | Δ Docs Lines | Avg Cx/Fn | Key Engineering Changes |
|---|---|---:|---:|---:|---:|---|
| `6beeede` | Ph 35 Docs | `±0` (`±0`) | `±0` (`+0`) | `-23` | `5.03` | Updated progression dashboard, analysis report, & `scripts/update_progression.py` through `v0.35.0` |
| `d73ef52` | Chore | `±0` (`±0`) | `±0` (`+0`) | `±0` | `5.03` | Kept worktree guidance portable and resolved Cargo `target_dir` via `cargo metadata` |
| `61677c3` | Ph 36 Plan | `±0` (`±0`) | `±0` (`+0`) | `+615` | `5.03` | Added Phase 36 plans (`M136–M140`), `specs/13-mcp-automation.md`, & roadmap entries |
| `9403921` | Rotary Fix | `+441` (`+474`) | `+2` (`+402`) | `±0` | `5.03` | Prevented multi-turn inter-operation rotary unwinds in `chip-sim` timeline and `chip-post` emitter |
| `0abdc64` | `M136` | **`+3,054`** (`+3,324`) | `+4` (`+338`) | **`+2,852`** | `5.04` | Added pure-Rust `clap` CLI reference generator (`docs/cli-reference.{html,md}`) & `cli_docs_parity` tests (`+5` `.rs` files) |
| `a4d57f8` | `M137` | `+574` (`+627`) | `+4` (`+574`) | **`+1,051`** | `5.03` | Added portable full-parity `skills/chipcutter-cli/` agent skill (7 domain sheets) & `cli_skill_parity` tests |
| `df550de` | `M138` | **`+8,530`** (`+9,418`) | **`+10`** (`+778`) | `+39` | `5.01` | Created zero-new-dep `crates/chip-mcp` (`#20` crate, `McpBackend` trait, 47 core tools, stdio + HTTP) & read-only-by-default `chipcutter mcp` (`+22` `.rs` files) |
| `5321575` | `M139` | **`+3,646`** (`+4,029`) | `+5` (`+753`) | `±0` | `5.01` | Embedded opt-in Streamable HTTP MCP server inside `chip-gui` (`app/mcp_bridge.rs`, 6 live GUI tools, Undo-backed edits, `Settings → MCP Server`) |
| `ef398f7` | Roadmap | `±0` (`±0`) | `±0` (`+0`) | `+1` | `5.01` | Added Backlog `7.3` (built-in sample model persistence on save) |
| `d43e1cf` | `M140` | **`+3,125`** (`+3,500`) | **`+8`** (`+1,520`) | `+180` | **`5.00`** | Added `mcp_e2e.rs`, `gui_mcp_e2e.rs`, `mcp_cli_smoke.rs`, 3-driver MCP BDD (`+3` scenarios → `179`, `520/520` parity), `docs/mcp-and-agents.md`, & Phase 36 spec sync |
| `edd6b49` | Test Fix | `+17` (`+17`) | `±0` (`+17`) | `±0` | `5.00` | Checked `triple-helix-overhang` indexed A-words modulo 360 with zero multi-turn unwind |
| `525a73c` | Backlog 6.2 | `±0` (`±0`) | `±0` (`+0`) | `+301` | `5.00` | Added `TUTORIAL_AUTHORING.md` and companion contributor skill `skills/chipcutter-tutorial-author/` |
| `3dcce1e` | MCP Polish | `+258` (`+269`) | `±0` (`+141`) | `+19` | `5.00` | Added in-app MCP client setup guide in `Settings → MCP Server`, polished MCP docs, & added Backlog `7.4` |
| `1d6a944` | Roadmap | `±0` (`±0`) | `±0` (`+0`) | `+1` | `5.00` | Added Backlog `4.6` (Inception Machines Low Profile Vise) |
| `a6c616a` | Roadmap | `±0` (`±0`) | `±0` (`+0`) | `+1` | `5.00` | Added Backlog `4.7` (machinist parallels and 1-2-3 blocks) |
| `6d63336` | MCP Fix | `+454` (`+518`) | `+3` (`+305`) | `±0` | `5.00` | Fixed `portable_model_path` off-by-one in `chip-mcp`, normalized saved model/sketch/font asset paths, & added E2E regressions |
| `12a8532` | GPU/CI Fix | `+213` (`+233`) | `+1` (`+171`) | `±0` | `5.00` | Refactored `tridexel_sweep.wgsl` (`+10` WGSL) by value to eliminate DX12/FXC miscompilation, added static WGSL guard + release GPU CI gate, & pinned CPU backend in Phase 34 CLI BDD |
| `2c98f4f` | **Release** | `±0` (`±0`) | `±0` (`+0`) | `±0` | `5.00` | Tagged **`v0.36.0`** (`M136–M140`) |

#### Top 10 Shipped Production `.rs` Files at `v0.36.0` (`6` Above `2,500` Ceiling — Sawtooth #4 Watch)

| Rank | File | Physical LOC | SLOC | Fns | Inline Test SLOC | Status vs `2,500` Ceiling |
|---:|---|---:|---:|---:|---:|---|
| 1 | `crates/chip-gui/src/panels/tool_library/mod.rs` | **3,039** | 2,858 | 18 | `1,673` | **Over ceiling (`+539`)** — `58.5%` inline `mod tests` (pure prod ~`1,280` LOC; #1 extraction target) |
| 2 | `crates/chip-gui/src/panels/setup_inspector/mod.rs` | **2,782** | 2,623 | 29 | `1,962` | **Over ceiling (`+282`)** — `74.8%` inline `mod tests` (pure prod ~`720` LOC; #2 extraction target) |
| 3 | `crates/chip-gui/src/app/mcp_bridge.rs` | **2,561** | 2,344 | 63 | `0` | **Over ceiling (`+61`)** — **New #1 pure-production file** (`M139` embedded GUI MCP bridge; clean module-split candidate) |
| 4 | `crates/chip-cli/src/commands/tools.rs` | **2,550** | 2,295 | 33 | `0` | **Over ceiling (`+50`)** — #2 pure-production file (Phase 33 global tool CLI commands) |
| 5 | `crates/chip-cam/src/stock.rs` | **2,535** | 2,308 | 57 | `577` | **Over ceiling (`+35`)** — grew with M130 rotated OBB stock; extracting inline tests drops it `< 2,000` |
| 6 | `crates/chip-cam/src/strategies/rotary4axis_sim.rs` | **2,511** | 2,303 | 20 | `0` | **Over ceiling (`+11`)** — #3 pure-production file (Phase 32 box-stock & eccentric 4-axis roughing/finishing) |
| 7 | `crates/chip-cli/src/commands/setup.rs` | **2,493** | 2,227 | 26 | `259` | Near ceiling (`-7` margin; Phase 34 orientation/stock/fixture CLI flags) |
| 8 | `crates/chip-cam/src/machinability_advisor.rs` | **2,446** | 2,255 | 25 | `708` | Near ceiling (`-54` margin; Phase 32 rotary + Phase 33 preset-mismatch checks) |
| 9 | `crates/chip-machines/src/builtin_machines/carvera.rs` | **2,219** | 2,143 | 11 | `0` | Below ceiling (`-281` margin; Phase 33–34 harmonized tools & Makera Z1 alias) |
| 10 | `crates/chip-gui/src/panels/machine_manager.rs` | **2,193** | 2,062 | 20 | `590` | Below ceiling (`-307` margin; Phase 33 Machine Manager modal polish) |

#### Top 6 Traditional Integration / Unit Test Files & Top 6 `chip-bdd` Harness Files

| Category | Rank | File | Physical LOC | SLOC | Notes |
|---|---:|---|---:|---:|---|
| **Rust Tests** | 1 | `crates/chip-project/tests/project_integration.rs` | **2,932** | 2,659 | `25` tests — largest traditional test file |
| **Rust Tests** | 2 | `crates/chip-stock/tests/gpu_parity.rs` | **2,881** | 2,610 | `17` tests (`+136` LOC in `12a8532`) — CPU/GPU heightmap & Tri-Dexel parity |
| **Rust Tests** | 3 | `crates/chip-sim/tests/driver_tests.rs` | **2,674** | 2,491 | `15` tests — simulation driver & metrology invariants |
| **Rust Tests** | 4 | `crates/chip-gui/src/panels/operation_inspector/tests.rs` | **2,648** | 2,461 | `10` tests — inspector UI state coverage |
| **Rust Tests** | 5 | `crates/chip-sim/tests/sim_integration.rs` | **2,443** | 2,198 | `18` tests — end-to-end simulation integration & Phase 32 rotary metrology |
| **Rust Tests** | 6 | `crates/chip-gui/src/viewport/pipeline_tests.rs` | **2,382** | 2,152 | `18` tests — viewport rendering, plate/datum & rotary gizmo tests |
| **`chip-bdd`** | 1 | `crates/chip-bdd/src/steps/gui_domain_mig.rs` | **3,551** | 3,231 | `77` fns — largest file overall (wave-2 split candidate #1) |
| **`chip-bdd`** | 2 | `crates/chip-bdd/src/driver/in_process.rs` | **2,912** | 2,718 | `65` fns (`+227` LOC in Ph 36) — split by domain next |
| **`chip-bdd`** | 3 | `crates/chip-bdd/src/steps/setups_ext.rs` | **2,565** | 2,334 | `65` fns — wave-2 split candidate #3 |
| **`chip-bdd`** | 4 | `crates/chip-bdd/src/driver/gui.rs` | **2,486** | 2,263 | `67` fns (`+216` LOC in Ph 36) — `-14` margin from `2,500` ceiling |
| **`chip-bdd`** | 5 | `crates/chip-bdd/src/steps/cam.rs` | **2,098** | 1,883 | `35` fns — below `2,500` LOC |
| **`chip-bdd`** | 6 | `crates/chip-bdd/src/steps/gui_ext.rs` | **1,996** | 1,783 | `37` fns — below `2,000` LOC *(followed by `steps/sketches.rs` `1,946`)* |

---

## 3. Key Engineering Conclusions (`f0e0be8` → `2c98f4f` · Phase 36)

### 1. Self-Documenting CLI Reference & Full-Parity Agent Skills (`M136`, `M137`, Backlog `6.2`)
Phase 36 drove the largest single-phase documentation expansion in repository history (**`+5,037` non-empty Markdown lines, `+26.5%`**, `19,037 → 24,074`) while binding every generated doc and skill sheet to automated `clap` parity tests:
- **`M136` (`0abdc64`, `+3,054` Rust SLOC, `+2,852` docs lines):** Implemented pure-Rust `chip_cli::docgen` (`extract_cli_schema`, `render_cli_reference_html`, `render_cli_reference_markdown`) + `generate_cli_docs`, publishing searchable `docs/cli-reference.html` and companion `docs/cli-reference.md` guarded by `cli_docs_parity.rs`.
- **`M137` (`a4d57f8`, `+574` test SLOC, `+1,051` docs lines):** Shipped portable `skills/chipcutter-cli/` (`SKILL.md` + 7 modular domain sheets) enforced by `cli_skill_parity.rs` (100% subcommand coverage + live Pure-2D recipe smoke test), followed by `TUTORIAL_AUTHORING.md` and `skills/chipcutter-tutorial-author/` (`525a73c`, Backlog `6.2`).

### 2. Zero-New-Dependency `chip-mcp` Crate (`#20`) & Standalone Headless MCP Server (`M138`)
- **`M138` (`df550de`, `+8,530` Rust SLOC, `+22` `.rs` files):** Added Layer-6 UI-agnostic `crates/chip-mcp` (`9,575` SLOC at release, entering immediately at **`#9` crate** with **zero new external Cargo dependencies**) and introduced workspace trait **`#9`** (`McpBackend`), cleanly separating JSON-RPC 2.0 MCP framing (`2025-03-26` + `2024-11-05` fallback) and transports (`stdio` + `std::net::TcpListener` Streamable HTTP on `127.0.0.1:7842/mcp`) from standalone and GUI execution.
- **Safety & Security First:** Standalone `chipcutter mcp` defaults to **read-only (`allow_write = false`)** unless `--allow-write` is explicitly passed, exposes **47 core CAM tools**, **7 static resources**, **2 templates**, and **4 machinist prompts**, enforces mandatory bearer-token auth for any non-loopback bind, blocks DNS-rebinding `Host` and cross-origin `Origin` headers, and preserves the boxed CLI stack guard (`Commands::Mcp(Box<McpArgs>)`).

### 3. Embedded Desktop GUI MCP Collaboration & Post-M140 Production Hardening (`M139`, `M140`, `6d63336`, `12a8532`)
- **`M139` (`5321575`, `+3,646` Rust SLOC) & `3dcce1e`:** Embedded opt-in Streamable HTTP MCP inside `chip-gui` (disabled by default, `127.0.0.1:7843/mcp`, atomic Undo-backed UI-thread marshaling, non-blocking background generate/simulate) adding **6 live GUI tools** (`gui_get_session_state`, `gui_set_camera`, `gui_set_visibility`, `gui_focus_item`, `gui_capture_viewport`, `gui_undo_redo`) + `chipcutter://gui/state` (**53 total GUI MCP tools**), plain-ASCII `Settings → MCP Server` with in-app client setup guide and `0o600` Unix token prefs protection, plus `--mcp-host`/`--mcp-port`/`--mcp-token` overrides.
- **`M140` (`d43e1cf`, `+3,125` Rust SLOC) & Hardening Fixes:** Added `mcp_e2e.rs`, `gui_mcp_e2e.rs`, `mcp_cli_smoke.rs`, `docs/mcp-and-agents.md`, and 3 new BDD scenarios (`behavior/automation/mcp_and_cli_automation.feature`, zero edits to existing `.feature` files), pushing total distinct tests past **1,000** (**`1,003`** total; **`520/520`** 3-driver BDD parity with `0` NYS). Pre-release hardening prevented multi-turn rotary unwinds (`9403921`, `edd6b49`), fixed `portable_model_path` & saved asset normalization in `chip-mcp` (`6d63336`), and eliminated a Windows DX12/FXC `--release` miscompilation in `tridexel_sweep.wgsl` (`+10` WGSL SLOC) backed by a static WGSL guard and release GPU CI gate (`12a8532`).

### 4. Complexity Returned to `5.00` Target & `avg_file_loc < 700`, While `mcp_bridge.rs` Joins Sawtooth #4 Watch
- Adding `+20,312` SLOC across 35 new `.rs` files in Phase 36 **reduced** `avg_fn_cx` from **`5.03 → 5.00` (`-0.03`, hitting the `≤ 5.00` target)** and dropped `avg_file_loc` from **`705.1 → 699.8` (`-5.3`)** while keeping `P95` flat at `1,825` and `max_file_loc` flat at `3,039`.
- However, `crates/chip-gui/src/app/mcp_bridge.rs` landed at **`2,561` LOC** (`63` fns, `0` inline tests), increasing shipped production files above `2,500` LOC from **`5 → 6`** (`3` inline-test-heavy, `3` pure production), while `chip-bdd/src/driver/in_process.rs` (`2,912`) and `driver/gui.rs` (`2,486`, `-14` margin) underscore the urgency of a focused **Sawtooth #4** modularization pass.

---

## 4. Prior (`v0.35.0` / `f0e0be8`) Recommendations — Status Scorecard

| # | `v0.35.0` Recommendation | Status | Exact Before → After Evidence (`f0e0be8 → 2c98f4f`) |
|---:|---|---|---|
| **1** | **Sawtooth #4 quick win: extract inline `mod tests` from Top 3 shipped files `> 2,500` LOC** | **Deferred to Phase 37** | Phase 36 prioritized CLI Reference, Agent Skill, and standalone/embedded MCP; `tool_library/mod.rs` (`3,039`), `setup_inspector/mod.rs` (`2,782`), and `stock.rs` (`2,535`) held completely flat with zero growth. |
| **2** | **Modularize 2 pure-production files `> 2,500` LOC & pull `avg_fn_cx ≤ 5.00`** | **Partial (Cx Target Hit)** | **`avg_fn_cx` returned to `5.00` (`-0.03`)** and `avg_file_loc` dropped below `700` (`699.8`), though `tools.rs` (`2,550`) and `rotary4axis_sim.rs` (`2,511`) remain unsplit and new `app/mcp_bridge.rs` (`2,561`) became the 3rd pure-prod file `> 2.5k`. |
| **3** | **Complete Wave-2 `chip-bdd` modularization (`3` files `> 2,500` LOC)** | **Deferred (Urgent)** | New Phase 36 BDD code was modularized cleanly into `phase36_shared.rs` & `cli/phase36.rs`, but `driver/in_process.rs` grew `2,685 → 2,912` LOC and `driver/gui.rs` reached `2,486` LOC (`-14` margin from `2,500`). |
| **4** | **Parallelize `bdd-report` CI & add static UI/shader hygiene guards** | **Partial (WGSL + CI Gate)** | Added static DX12/FXC WGSL guard in `gpu/context.rs` and a release-mode GPU `TriDexel` parity CI gate (`12a8532`); CI BDD driver sharding (`520` runs) and static Light-theme/unit source lint remain queued for Phase 37. |
| **5** | **Preserve sample, tutorial & parity automation across Phase 36+ additions** | **Exceeded** | Expanded `docs_samples_parity` from `5/5 → 7/7`, added `cli_docs_parity`, `cli_skill_parity`, `mcp_e2e`, `gui_mcp_e2e`, `mcp_cli_smoke`, & 3-driver MCP BDD (`520/520`, `0` NYS). |

---

## 5. New Recommendations & Watch-Items Going Into Phase 37 (`v0.36.0` / `2c98f4f`)

1. **Sawtooth #4 Quick Win — Extract Inline `mod tests` From Top 3 Shipped Files Above `2,500` LOC:**
   - `crates/chip-gui/src/panels/tool_library/mod.rs` (`3,039` LOC; `1,673` inline test SLOC), `crates/chip-gui/src/panels/setup_inspector/mod.rs` (`2,782` LOC; `1,962` inline test SLOC), and `crates/chip-cam/src/stock.rs` (`2,535` LOC; `577` inline test SLOC) all drop cleanly below `2,000` LOC by moving their inline `mod tests` into sibling `tests.rs` files — cutting `max_file_loc` from `3,039` to `2,561` with zero production logic churn.
2. **Modularize the 3 Pure-Production Files Over `2,500` LOC (and Guard Two Near-Ceiling Files):**
   - Split new `crates/chip-gui/src/app/mcp_bridge.rs` (`2,561` LOC, `63` fns) into `mcp_bridge/{mod,dispatch,gui_tools,jobs}.rs` alongside `crates/chip-cli/src/commands/tools.rs` (`2,550` LOC) and `crates/chip-cam/src/strategies/rotary4axis_sim.rs` (`2,511` LOC), while guarding `crates/chip-cli/src/commands/setup.rs` (`2,493` LOC, `-7` margin) and `crates/chip-cam/src/machinability_advisor.rs` (`2,446` LOC, `708` inline test SLOC). Together with item #1, this restores **0 shipped production files `> 2,500` LOC** while preserving `avg_fn_cx ≤ 5.00`.
3. **Complete Wave-2 `chip-bdd` Modularization Before `driver/gui.rs` Crosses `2,500` LOC:**
   - Split `crates/chip-bdd/src/driver/in_process.rs` (`2,912` LOC, `+227` in Phase 36) and `crates/chip-bdd/src/driver/gui.rs` (`2,486` LOC, `-14` margin) into domain-scoped submodules mirroring `driver/cli/`, alongside `steps/gui_domain_mig.rs` (`3,551` LOC) and `steps/setups_ext.rs` (`2,565` LOC), eliminating merge contention on future phase branches.
4. **Parallelize `bdd-report` CI (`520` Runs) & Add Static WCAG/Unit Source Guards:**
   - With `520` 3-driver BDD runs per CI invocation (`1,560` under `CHIP_BDD_SEEDS=3`), shard `InProcess`, `CliDriver`, and `GuiDriver` jobs in CI and pair the new static FXC WGSL guard and `docs_samples_parity` (`7/7`) with a lightweight static source guard blocking Light-theme raw `Color32::from_rgb` regressions, raw `" mm"` `DragValue` suffixes, and non-`ModalShell` dialogs.
5. **Preserve Full CLI Reference, Agent Skill, MCP, & Sample Parity Across Backlog Delivery:**
   - Keep `cli_docs_parity`, `cli_skill_parity`, `mcp_e2e`, `gui_mcp_e2e`, `docs_samples_parity` (`7/7`), and `samples_coverage_e2e` synchronized as newly queued Phase 37+ items land — particularly Backlog `7.3` (built-in sample model persistence on save), `7.4` (persistent bottom status bar with clickable MCP toggle), `7.2` (isometric camera reset/fit on load), and workholding presets `4.5–4.7` (V-blocks, Inception Machines Low Profile Vise, machinist parallels, and 1-2-3 blocks).
