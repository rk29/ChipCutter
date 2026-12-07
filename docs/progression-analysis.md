# ChipCutter Project Progression Analysis (`6441f7e` → `5c981d6` · `v0.37.0`)

> **Companion interactive dashboard:** [progression.html](./progression.html)  
> **Scope analyzed:** All **459** first-parent mainline commits (`6441f7e` → `5c981d6`, covering **Waves 1–5 `chip-bdd` & Diagnostic-Counts Refactoring (`a3b3838`) + Phase 37 Workholding & Workspace Polish (`M141–M145`, `025e2ac`) + Legacy BDD Scenario Decomposition (`7b6af2d`) + Final Hardening (`dfae1dc`, `c582be4`, `c027347`) + Tagged `v0.37.0` Release (`5c981d6`)** — 19 commits since Sawtooth #4 `efd8e81`, 28 commits since `v0.36.0` `2c98f4f`), **4,708** unique blobs (`3,757` `.rs`, `48` `.wgsl`, `90` `.feature`, `813` `.md`)  
> **Time span:** **Nov 17, 2026 01:02 UTC → Dec 06, 2026 21:53 UTC** (**19.9 days**)  
> **Delivery milestones:** **145 / 145** milestones (`M1`–`M145`), **47** tagged releases (`v0.7.0`–`v0.37.0`: `31` minor, `16` patch), **33** gallery cards (**33** embedded `320×198` JPEG thumbnails, `607.5 KB`; **34** documented / CLI `--sample` slugs), **34** illustrated tutorials (`00`–`33`), **53** MCP tools (`47` core headless + `6` live GUI)

---

## 1. Snapshot Summary at `v0.37.0` (`5c981d6` · Phase 37 + Waves 1–5)

| Metric | `5c981d6` (`v0.37.0`) | `Δ` vs `v0.36.0+cln` (`efd8e81`) | `Δ` vs `v0.36.0` (`2c98f4f`) | Notes |
|---|---:|---:|---:|---|
| **Total Rust SLOC** | `372,033` | `+11,945` (`+3.3%`) | `+14,267` (`+4.0%`) | `413,676` physical `.rs` lines (`310,944` shipped 19 crates + `61,089` `chip-bdd`); Waves 1–5 trimmed `-393` SLOC before Phase 37 (`M141–M145`), legacy BDD split, & final polish added `+12,338` |
| **Shipped-Crate Rust SLOC** | `310,944` | `+8,643` (`+2.9%`) | `+9,595` (`+3.2%`) | `19` shipped crates; Phase 37 & final hardening expanded `chip-gui` (`+3,310`), `chip-cam` (`+1,724`), `chip-project` (`+1,025`), `chip-cli` (`+1,020`), `chip-mcp` (`+658`), `chip-fixtures` (`+527`), `chip-sim` (`+337`), & `chip-demos` (`+42`) |
| **BDD Harness (`chip-bdd`) SLOC** | `61,089` | `+3,302` (`+5.7%`) | `+4,672` (`+8.3%`) | Waves 1–5 cut `chip-bdd` `-869` (`57,787 → 56,918`) via domain renaming, `builders/`, & zero `exercise_*` vertical slices + `workflows/`; Phase 37 + legacy split + MCP Start/Stop grew composable 3-driver coverage to **`549/549` (`0` NYS, `0` `@ignore`)** |
| **WGSL Shader SLOC** | `6,760` | `±0` | `±0` | Across `7` `.wgsl` compute & render shaders (`tridexel_sweep.wgsl` by-value DX12/FXC guard active) |
| **Gherkin `.feature` Specs** | `1,303` SLOC | **`+152`** (`+13.2%`) | **`+152`** (`+13.2%`) | **`71`** `.feature` files (`+3`) · **`190`** active scenarios (`+11`), **`0` `@ignore`** (`11 → 0`), `0` `@disabled`; `15` legacy mega-scenarios decomposed across `7` `.feature` files in `7b6af2d` |
| **Docs & Specs Lines** | `25,093` | `+1,014` (`+4.2%`) | `+1,019` (`+4.2%`) | Non-empty Markdown lines across `docs/`, `skills/`, `specs/`, `plans/`, `behavior/`, and root docs (M141–M145 plans/spec sync, CLI Reference & skill workholding updates, & new `CODEBASE_AUDIT_INSTRUCTIONS.md` `+316` lines) |
| **Source Files** | `637` | **`+32`** (`+5.3%`) | **`+92`** (`+16.9%`) | `630` `.rs` (`+32` modular files across `builders/`, `workflows/`, workholding catalog/CLI/GUI, `status_bar`, `sample_thumbs`, & `empty_project_fixtures_viewport.rs`) + `7` `.wgsl` (plus `71` `.feature` = `708` code/spec files) |
| **Workspace Crates** | `20` | `±0` | `±0` | `4` (M1) → `10` (M7) → `13` (M50) → `18` (`v0.27.x`) → `19` (`chip-bdd`) → **`20`** (`chip-mcp`); **`0` `cargo deny` warnings** |
| **Design Surface** | `9` traits · `1,484` types · `7,836` fns | `±0` · `+38` · `+434` | `±0` · `+38` · `+570` | Expanded workholding catalog types, `SimDiagnosticCounts`, `builtin://` persistence helpers, Start/Stop MCP controls, model-less fixture viewport sync, & atomic `chip-bdd` primitives/workflows (`+434` fns, shorter avg length) |
| **Automated Tests** | `865` `#[test]` + `190` BDD scenarios | **`+36`** / **`+11`** | **`+41`** / **`+11`** | **`1,055`** distinct tests (`782` shipped `#[test]` + `83` `chip-bdd` meta-tests + `190` BDD scenarios; `1,054` passing + `1` ignored); `docs_samples_parity` expanded to **`8/8`** (embedded JPEG thumb parity) |
| **3-Driver BDD Parity** | **`549 / 549`** (`0` NYS · `0` `@ignore`) | **`+29`** runs | **`+29`** runs | `190/190` in-process · `170/170` CLI (`20` `@gui` N/A) · `189/189` GUI (`1` CLI-only N/A); enforced in 9-job CI matrix with `--fail-on-unsupported` & new **`--fail-on-ignored`** release gate |
| **BDD Step Reuse** | **`30 / 623` (`4.8%`)** · `757` steps · **`1.22x`** | **`+12`** reused (**`+1.4 pp`** · `+0.04x`) | **`+12`** reused (**`+1.4 pp`** · `+0.04x`) | Up from `18 / 534` (`3.4%`, `631` steps, `1.18x`) pre-Wave 1 (`v0.36.0` / `v0.36.0+cln`) & `18 / 489` (`3.7%`, `586` steps, `1.20x`) at `v0.31.0+cln` — Waves 1–5 (`+8` reused) + legacy BDD split (`+4` reused) grew reused canonical steps **`+66.7%`** (`164 / 757` = `21.7%` of all invocations) |
| **Verification SLOC** | `144,687` (`38.5%` of Rust) | **`+6,192`** (`+0.4 pp`) | **`+8,199`** (`+0.7 pp`) | `82,295` unit/integration test SLOC (`22.1%`, `+2,738`) + `61,089` `chip-bdd` (`+3,302`) + `1,303` `.feature` (`+152`) — **`0.63:1`** verification-to-production ratio |
| **Cyclomatic Complexity** | `37,923` total · **`4.84`** avg/fn | `+1,361` · **`-0.10`** | `+1,619` · **`-0.16`** | **All-time workspace low (`4.84` vs `4.94` S#4 / `5.00` `v0.36.0`)** — Waves 1–5 drove `4.94 → 4.88`, Phase 37 + legacy split + final hardening drove `4.88 → 4.84`; avg fn length shrank `48.6 → 47.5` SLOC (`-1.1`) |
| **Max Prod File LOC (shipped)** | **`2,219`** (`carvera.rs`) | **`±0`** | **`-820`** (`-27.0%`) | **`-49.6%` below historical peak (`4,399`)**; **`0` shipped files exceed `2,500` LOC** across all `440` shipped prod files (`281` LOC headroom preserved across all 5 Phase 37 milestones & release polish!) |
| **P95 / Avg Prod File LOC** | **`1,676`** / **`656.2`** | `+13` / `+4.2` | **`-149`** / **`-43.6`** | Held flat within `+0.8%` across `440` shipped production `.rs` files despite shipping `+8,643` SLOC of new workholding & workspace features |
| **Max `chip-bdd` File LOC** | **`2,098`** (`steps/cam.rs`) | **`±0`** | **`-1,453`** (`-40.9%`) | **`0` `chip-bdd` files exceed `2,500` LOC** (`402` LOC headroom preserved through Waves 1–5, Phase 37, & legacy mega-scenario decomposition) |
| **Largest File Overall** | **`2,932`** (`project_integration.rs`) | `±0` | **`-619`** (`-17.4%`) | Traditional integration test file (`crates/chip-project/tests/project_integration.rs`, `25` tests) |
| **LLM Token Usage** | **`4.94B`** total · **`32.1M`** out · **`96.0%`** hit | `+340.7M` (`+2.07M` out) | `+431.2M` (`+2.84M` out) | `21,537` model calls through `v0.37.0` (`4.71B` cache read, `195.3M` uncached input; `86.3` output tok/SLOC); full aggregate ledger ([`token-usage.json`](./token-usage.json)) reaches `5.13B` total / `33.4M` out (`89.8` output tok/SLOC) across `21` active UTC days |

> **Methodology note:** Extracted deterministically across all `459` first-parent commits (`6441f7e → 5c981d6`) via [`scripts/update_progression.py`](../scripts/update_progression.py) using the same stateful Rust/WGSL comment+string lexer and brace-matched inline `#[cfg(test)] mod` scanner used in prior snapshots (reproducing all historical baselines without discontinuities). `Δ vs v0.36.0+cln` (`efd8e81`) isolates Waves 1–5 (`b2cf122..a3b3838`), Phase 37 (`M141–M145`, `6b29805..025e2ac`), legacy BDD scenario decomposition (`7b6af2d`), and final `v0.37.0` hardening (`dfae1dc`, `c582be4`, `c027347`, `5c981d6`), while `Δ vs v0.36.0` (`2c98f4f`) captures the entire `v0.36.0 → v0.37.0` release cycle (`28` commits, including Sawtooth #4). Combined Rust verification SLOC (`82,295` unit/integration + `61,089` `chip-bdd` = **`143,384`**, **`38.5%`** of all Rust SLOC) — or **`144,687` SLOC** including Gherkin `.feature` files — guards `228,649` SLOC of shipped non-test Rust code (a **`0.63:1`** verification-to-production ratio).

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
| **2026-12-06** | **51** | **+34,682** | **372,033** | **+10 (`145`)** | **865** | **190** | **22.1%** | **38.5%** | **4.84** | **2,219** | **1,676** |

### 20-Crate Architecture Breakdown at `v0.37.0` (`5c981d6`)

| Crate | `5c981d6` SLOC | Share | `Δ` vs `efd8e81` (W1–5 + Ph 37) | `Δ` vs `2c98f4f` (S#4 + W1–5 + Ph 37) | Primary Change in Waves 1–5 & Phase 37 (`efd8e81 → 5c981d6`) |
|---|---:|---:|---:|---:|---|
| **`chip-gui`** | **95,916** | **25.8%** | **`+3,310`** | `+4,037` | M144 `sample_thumbs` (`33` embedded `320×198` JPEGs, `607.5 KB`) & `24 px` `status_bar` with Start/Stop-only MCP control defaulting to stopped (`dfae1dc`), M143 isometric camera reset/fit & `builtin://` reload, M142 `fixtures_catalog_editors.rs` + model-less viewport fixture rendering & `empty_project_fixtures_viewport.rs` (`c582be4`) |
| **`chip-bdd`** | **61,089** | **16.4%** | **`+3,302`** | `+4,672` | **Overtook `chip-cam` for `#2`**: Waves 1–5 trimmed `-869` SLOC (`builders/`, domain renames, zero `exercise_*` slices + `workflows/`, `--fail-on-ignored`), then M141–M145 (`+11` scenarios → `190` / `549` runs), legacy decomposition (`7b6af2d`), & MCP Start/Stop assertions added `+4,171` composable step/driver SLOC |
| **`chip-cam`** | **60,865** | **16.4%** | **`+1,724`** | `+1,796` | M141 modular `workholding/catalog_model.rs` & `catalog_mesh.rs` implementing V-blocks, Inception Machines Low Profile Vise, matched parallels, & single-by-default 1-2-3 setup blocks (`c582be4`) with analytic collision envelopes |
| **`chip-cli`** | **28,271** | **7.6%** | **`+1,020`** | `+1,173` | Wave 2 unified `SimDiagnosticCounts` warning gate (`8cdf65c`), M142 modular `commands/workholding_fixtures.rs` + individual 1-2-3 block default (`c582be4`), `m142_expanded_workholding_cli.rs` tests, & `cli-reference.{html,md}` / skill sync |
| **`chip-project`** | **24,706** | **6.6%** | **`+1,025`** | `+1,025` | M141 workholding serialization & validation (`validation.rs` → `2,012` LOC) + individual 1-2-3 block mutation default (`c582be4`) + M143 `builtin://sample/<slug>/<asset>` URI persistence & reload roundtrip |
| `chip-stock` | 22,473 | 6.0% | `±0` | `±0` | Stable (`+10` WGSL DX12/FXC fix from Ph 36 retained) |
| `chip-cad` | 13,202 | 3.5% | `±0` | `±0` | Stable |
| **`chip-mcp`** | **10,233** | **2.8%** | **`+658`** | `+658` | **Crossed `10k` SLOC & overtook `chip-sim` for `#8`**: Wave 2 unified `SimDiagnosticCounts` warning gate + M142 expanded `workholding_add` schema/executor (with single 1-2-3 block default) & `mcp_suite.rs` parity tests |
| **`chip-sim`** | **10,113** | **2.7%** | **`+337`** | `+337` | **Crossed `10k` SLOC**: Wave 2 centralized `SimDiagnosticCounts` (`from_diagnostics`, `has_warnings`, `has_blocking_errors`) eliminating scattered warning counters |
| **`chip-demos`** | **8,884** | **2.4%** | **`+42`** | `+42` | M143 `builtin://sample/<slug>/<asset>` resolver hooks for built-in starter assets (`#10` crate) |
| `chip-tools` | 8,328 | 2.2% | `±0` | `±0` | Stable (`#11` crate) |
| `chip-machines` | 5,060 | 1.4% | `±0` | `±0` | Stable (`carvera.rs` at `2,219` LOC remains largest shipped prod file — `281` LOC under ceiling) |
| `chip-sketch` | 4,772 | 1.3% | `±0` | `±0` | Stable |
| `chip-post` | 3,765 | 1.0% | `±0` | `±0` | Stable |
| `chip-geom2d` | 3,303 | 0.9% | `±0` | `±0` | Stable |
| **`chip-fixtures`** | **3,155** | **0.8%** | **`+527`** | `+527` | **Overtook `chip-bvh` for `#16`**: M141 V-block, Inception Low Profile Vise, matched parallels, & 1-2-3 setup block geometric fixtures & collision primitives |
| `chip-bvh` | 2,790 | 0.7% | `±0` | `±0` | Stable |
| `chip-math` | 2,418 | 0.6% | `±0` | `±0` | Stable |
| `chip-cl` | 1,476 | 0.4% | `±0` | `±0` | Stable |
| `chip-mesh-io` | 1,214 | 0.3% | `±0` | `±0` | Stable |

### Waves 1–5 & Phase 37 Commit-by-Commit Audit (`1d818a7..5c981d6`, 19 Commits)

| Commit | Track / MS | Δ Rust SLOC (Phys) | Δ `.rs` Files | Δ `#[test]` (Test SLOC) | Δ BDD (`@ignore`) | Avg Cx/Fn | Max Prod / Max BDD | Key Engineering Changes |
|---|---|---:|---:|---:|---:|---:|---:|---|
| `1d818a7` | S#4 Docs | `±0` (`±0`) | `±0` | `±0` (`+0`) | `±0` (`0`) | `4.94` | `2,219` / `2,098` | Updated progression dashboard, written analysis, & `scripts/update_progression.py` through Sawtooth #4 (`v0.36.0+cln`) |
| `b2cf122` | Ph 37 Plan | `±0` (`±0`) | `±0` | `±0` (`+0`) | `±0` (`0`) | `4.94` | `2,219` / `2,098` | Added `plans/141..145` implementation plans & synced Phase 37 specifications (`+645` docs lines) |
| `184bc73` | **Wave 1** | `+193` (`+222`) | `±0` | `+2` (`+0`) | `±0` (`11`) | `4.94` | `2,219` / `2,098` | Adopted planning-time `@ignore` BDD workflow, added `--fail-on-ignored` to `bdd_report`, & authored `11` Phase 37 `@ignore` scenarios across `3` new `.feature` files |
| `8cdf65c` | **Wave 2** | `+459` (`+548`) | `±0` | `+5` (`+390`) | `±0` (`11`) | `4.93` | `2,219` / `2,098` | Centralized `SimDiagnosticCounts` in `chip-sim` & enforced unified CLI/MCP simulation warning gate across `sim`, `cli`, `mcp`, `gui`, & `bdd` |
| `96fbe51` | **Wave 3a** | `±0` (`±0`) | `±0` | `±0` (`+0`) | `±0` (`11`) | `4.93` | `2,219` / `2,098` | Refined all `11` Phase 37 `@ignore` scenarios into crisp, composable domain steps before implementation |
| `d0dc5a9` | **Wave 3b** | `+115` (`+179`) | `+10` | `+1` (`+0`) | `±0` (`11`) | `4.92` | `2,219` / `2,098` | Domain-renamed `chip-bdd` modules, state structs, & identifiers (`phase34`/`phase36`/`*_mig` → `orientation_workholding`, `mcp_automation`, `steps/{gui,post,simulation}/*`) |
| `ad7514d` | **Wave 4** | **`-497`** (`-424`) | `+4` | `±0` (`+0`) | `±0` (`11`) | `4.91` | `2,219` / `2,098` | Consolidated duplicated geometry, tool, project, & GUI harness helpers into `chip-bdd/src/builders/{geometry,gui_harness,project,tools}.rs` (`-497` net SLOC!) |
| `a3b3838` | **Wave 5** | **`-663`** (`-704`) | `+4` | `±0` (`+0`) | `±0` (`11`) | **`4.88`** | `2,219` / `2,098` | Eliminated `exercise_*` vertical slices from `BddDriver` into atomic driver primitives + shared `workflows/` (`-663` SLOC; Cx `4.94 → 4.88`, `-393` net SLOC across Waves 1–5) |
| `6b29805` | **M144** | `+1,976` (`+2,242`) | `+5` | `+7` (`+553`) | **`+3`** (`8`) | `4.87` | `2,219` / `2,098` | Embedded `33` `320×198` JPEG gallery thumbnails (`607.5 KB`, `docs_samples_parity` `8/8`) & added `24 px` bottom status bar with clickable MCP status & network-token gate |
| `fdfe1b9` | **M141** | `+2,593` (`+2,972`) | `+3` | `+9` (`+516`) | `±0` (`8`) | `4.86` | `2,219` / `2,098` | Implemented V-blocks, Inception Machines Low Profile Vise, matched parallels, & 1-2-3 setup blocks in modular `chip-fixtures` + `chip-cam/src/workholding/catalog_{model,mesh}.rs` + `chip-project` |
| `cd68cc3` | **M143** | `+1,662` (`+1,817`) | `+1` | `+4` (`+270`) | **`+3`** (`5`) | `4.86` | `2,219` / `2,098` | Added `builtin://sample/<slug>/<asset>` persistence roundtrip (`chip-project`/`chip-demos`/`chip-gui`) & isometric camera reset/fit on project & sample load |
| `7114c0d` | **M142** | `+3,858` (`+4,220`) | `+4` | `+4` (`+504`) | **`+5`** (`0`) | `4.85` | `2,219` / `2,098` | Delivered full CLI (`workholding_fixtures.rs`), MCP (`workholding_add`), GUI (`fixtures_catalog_editors.rs`), docs/skill, & 3-driver BDD parity for expanded workholding — cleared all `11` `@ignore` (`0` left!) |
| `025e2ac` | **M145** | `±0` (`±0`) | `±0` | `±0` (`+0`) | `±0` (`0`) | `4.85` | `2,219` / `2,098` | Synced `specs/{03,08,09,10,12}` & `skills/chipcutter-cli/SKILL.md` for Phase 37 (`M141–M145`) & passed full release verification gate (`190` BDD / `549/549` / `0` `@ignore`) |
| `7b6af2d` | **BDD Split** | `+1,522` (`+1,609`) | `±0` | `±0` (`+0`) | `±0` (`0`) | **`4.84`** | `2,219` / `2,098` | Decomposed `15` legacy monolithic mega-scenarios across `7` `.feature` files into composable domain steps — `avg_fn_cx` hit all-time low **`4.84`**, `549/549` green |
| `74b047f` | Prog Docs | `±0` (`±0`) | `±0` | `±0` (`+0`) | `±0` (`0`) | `4.84` | `2,219` / `2,098` | Interim Phase 37 (`M141–M145`) progression dashboard & analysis snapshot (`+6` docs lines) |
| `dfae1dc` | **MCP UX** | `+365` (`+395`) | `±0` | `+1` (`+308`) | `±0` (`0`) | `4.84` | `2,219` / `2,098` | Replaced MCP enable checkbox with explicit **Start/Stop-only** controls in Settings & status bar, defaulting the embedded GUI MCP server to **stopped** on launch |
| `c582be4` | **Fixture Fix** | `+362` (`+425`) | `+1` | `+3` (`+197`) | `±0` (`0`) | `4.84` | `2,219` / `2,098` | Defaulted 1-2-3 setup blocks to individual (`single`) across CAM/CLI/MCP/GUI & enabled rendering workholding fixtures in empty model-less viewports (`+empty_project_fixtures_viewport.rs`) |
| `c027347` | **Audit Docs** | `±0` (`±0`) | `±0` | `±0` (`+0`) | `±0` (`0`) | `4.84` | `2,219` / `2,098` | Added `CODEBASE_AUDIT_INSTRUCTIONS.md` (`+316` docs lines) & referenced it from `AGENTS.md` §1 as the canonical pre-phase/post-milestone refactoring & audit playbook |
| `5c981d6` | **`v0.37.0`** | `±0` (`±0`) | `±0` | `±0` (`+0`) | `±0` (`0`) | **`4.84`** | **`2,219`** / **`2,098`** | Bumped workspace, golden G-code headers, CLI Reference, landing page, & Flatpak AppStream metadata and tagged **`v0.37.0`** (`47`th tagged release) |

#### Top 10 Shipped Production `.rs` Files at `v0.37.0` (`0` Above `2,500` Ceiling!)

| Rank | File | Physical LOC | SLOC | Fns | Inline Test SLOC | Status vs `2,500` Ceiling |
|---:|---|---:|---:|---:|---:|---|
| 1 | `crates/chip-machines/src/builtin_machines/carvera.rs` | **2,219** | 2,143 | 11 | `0` | **Below ceiling (`-281` margin)** — machine catalog & harmonized tools (`Carvera` / `Carvera Air` / `Makera Z1`) |
| 2 | `crates/chip-gui/src/panels/machine_manager.rs` | **2,193** | 2,062 | 20 | `590` | Below ceiling (`-307` margin; `590` inline test SLOC — pure prod ~`1,540` LOC) |
| 3 | `crates/chip-cam/src/workholding/mod.rs` | **2,183** | 1,931 | 17 | `1,900` | Below ceiling (`-317` margin; `+11` LOC in M141; `98.4%` inline `mod tests` — trivial future extraction) |
| 4 | `crates/chip-gui/src/panels/setup_inspector/stock_tab.rs` | **2,130** | 2,048 | 19 | `1,002` | Below ceiling (`-370` margin; `48.9%` inline `mod tests`) |
| 5 | `crates/chip-gui/src/viewport/sim_gpu_render/render_handle.rs` | **2,130** | 1,911 | 38 | `1,212` | Below ceiling (`-370` margin; `63.4%` inline `mod tests`) |
| 6 | `crates/chip-tools/src/envelope.rs` | **2,077** | 1,894 | 47 | `465` | Below ceiling (`-423` margin; tool geometry & collision envelopes) |
| 7 | `crates/chip-cli/src/commands/sketch.rs` | **2,050** | 1,794 | 24 | `0` | Below ceiling (`-450` margin; pure-prod CLI sketch commands) |
| 8 | `crates/chip-gui/src/app/mod.rs` | **2,050** | 1,849 | 88 | `155` | Below ceiling (`-450` margin; shrank `-7` LOC vs S#4 via clean status-bar/MCP & viewport sync delegation) |
| 9 | `crates/chip-cam/src/rotary/mod.rs` | **2,028** | 1,760 | 51 | `850` | Below ceiling (`-472` margin; `48.3%` inline `mod tests`) |
| 10 | `crates/chip-project/src/validation.rs` | **2,012** | 1,869 | 17 | `566` | Below ceiling (`-488` margin; entered Top 10 after M141/M143 validation additions; `30.3%` inline `mod tests`) |

#### Top 6 Traditional Integration / Unit Test Files & Top 6 `chip-bdd` Harness Files (`0` `chip-bdd` Above `2,500`!)

| Category | Rank | File | Physical LOC | SLOC | Notes |
|---|---:|---|---:|---:|---|
| **Rust Tests** | 1 | `crates/chip-project/tests/project_integration.rs` | **2,932** | 2,659 | `25` tests — largest file overall |
| **Rust Tests** | 2 | `crates/chip-stock/tests/gpu_parity.rs` | **2,881** | 2,610 | `17` tests — CPU/GPU heightmap & Tri-Dexel parity |
| **Rust Tests** | 3 | `crates/chip-sim/tests/driver_tests.rs` | **2,660** | 2,477 | `15` tests — simulation driver & metrology invariants (`-14` LOC via `SimDiagnosticCounts`) |
| **Rust Tests** | 4 | `crates/chip-gui/src/panels/operation_inspector/tests.rs` | **2,648** | 2,461 | `10` tests — inspector UI state coverage |
| **Rust Tests** | 5 | `crates/chip-sim/tests/sim_integration.rs` | **2,436** | 2,191 | `18` tests — end-to-end simulation integration & Phase 32 rotary metrology |
| **Rust Tests** | 6 | `crates/chip-gui/src/viewport/pipeline_tests.rs` | **2,382** | 2,152 | `18` tests — viewport rendering, plate/datum & rotary gizmo tests |
| **`chip-bdd`** | 1 | `crates/chip-bdd/src/steps/cam.rs` | **2,098** | 1,883 | `35` fns — **largest `chip-bdd` file (`-402` below `2,500` ceiling!)** |
| **`chip-bdd`** | 2 | `crates/chip-bdd/src/steps/post/extended.rs` | **1,991** | 1,816 | `48` fns — domain-renamed from `steps/post_ext.rs`, still below `2,000` LOC |
| **`chip-bdd`** | 3 | `crates/chip-bdd/src/steps/sketches.rs` | **1,946** | 1,758 | `50` fns — below `2,000` LOC |
| **`chip-bdd`** | 4 | `crates/chip-bdd/src/tests.rs` | **1,900** | 1,698 | `34` fns (`24` meta-tests) — below `2,000` LOC |
| **`chip-bdd`** | 5 | `crates/chip-bdd/src/steps/gui/extended.rs` | **1,583** | 1,396 | `28` fns — domain-renamed & slimmed `-413` LOC from `steps/gui_ext.rs` (`1,996 → 1,583`) |
| **`chip-bdd`** | 6 | `crates/chip-bdd/src/steps/simulation/extended.rs` | **1,565** | 1,384 | `37` fns — domain-renamed & slimmed `-152` LOC from `steps/sim_ext.rs` (`1,717 → 1,565`) |

### BDD Step Reuse Breakdown (Phase 28 Launch → `v0.37.0`)

Tracked deterministically across every commit in [`scripts/update_progression.py`](../scripts/update_progression.py) and [`docs/progression.html`](./progression.html) by extracting normalized `(resolved_kind, step_text)` tuples across all `behavior/**/*.feature` blobs (resolving `And`/`But` to the preceding `Given`/`When`/`Then` keyword within each scenario/background block):

#### Historical Step Reuse Trajectory

| Milestone / Commit | Invocations | Unique Steps | Reused (`> 1×`) | Reuse % | Reuse Ratio | Engineering Context |
|---|---:|---:|---:|---:|---:|---|
| `4f0ef1a` (`#297`, BDD Launch) | `46` | `42` | `2` | `4.8%` | `1.10x` | Initial Option C compile-time Gherkin BDD harness |
| `9cc1c88` (`v0.27.5`, `#310`) | `370` | `318` | `14` | `4.4%` | `1.16x` | Initial Rule 3 scenario sweep across core CAM/CAD/Sim domains |
| `e99a012` (`v0.28.0`, `#326`) | `570` | `474` | `17` | `3.6%` | `1.20x` | Phase 28 full 3-driver BDD migration (`161` scenarios) |
| `74a6340` (`v0.31.0+cln`, `#372`) | `586` | `489` | `18` | `3.7%` | `1.20x` | Fixture-plate 3-driver BDD expansion (`+1` reused step) |
| `2c98f4f` / `efd8e81` (`v0.36.0` / `v0.36.0+cln`) | `631` | `534` | `18` | `3.4%` | `1.18x` | **Pre-Wave 1 trough:** `114` commits (`c53c1b5..efd8e81`) added `+45` single-use steps with `0` newly reused steps |
| `184bc73` (`#443`, Wave 1) | `682` | `572` | `21` | `3.7%` | `1.19x` | Planning-time `@ignore` Phase 37 scenarios (`+3` reused steps) |
| `96fbe51` / `a3b3838` (`#445`/`#448`, Waves 3a–5) | `698` | `577` | `26` | `4.5%` | `1.21x` | Composable-step refinement of Phase 37 scenarios (`+5` reused steps, `+0.8 pp`) |
| **`7b6af2d` / `5c981d6` (`v0.37.0`)** | **`757`** | **`623`** | **`30`** | **`4.8%`** | **`1.22x`** | Legacy BDD split Batch 1 (`15` mega-scenarios across `7` files; `+4` reused steps, `+12` / `+1.4 pp` vs `v0.36.0`) |
| **`5829476` (`v0.37.0+6`, Full Legacy Split)** | **`956`** | **`756`** | **`35`** | **`4.6%`** | **`1.26x`** | **Full legacy BDD split (`32` remaining `.feature` files, `+199` atomic steps, `+5` reused canonical steps — `235 / 956` = `24.6%` of all invocations; `avg_fn_cx` → `4.77`)** |

#### Top 10 Reused Canonical BDD Steps at HEAD (`5829476` · `35` Reused Steps = `235 / 956` = `24.6%` of Invocations)

| Rank | Kind | Canonical Step Text | Uses | Share |
|---:|---|---|---:|---:|
| 1 | `When` | `I generate toolpaths for the setup` | **78×** | `8.2%` |
| 2 | `When` | `I run stock simulation for the setup` | **22×** | `2.3%` |
| 3 | `When` | `I validate the project` | **18×** | `1.9%` |
| 4 | `Then` | `4th-axis rotary stock simulation reports zero collisions` | **10×** | `1.0%` |
| 5 | `Then` | `stock simulation reports zero critical crashes or gouges` | **9×** | `0.9%` |
| 6 | `When` | `I attempt to generate toolpaths for the setup` | **8×** | `0.8%` |
| 7 | `When` | `I run volumetric 3D stock simulation for the setup` | **8×** | `0.8%` |
| 8 | `Then` | `volumetric stock simulation reports zero critical collisions or gouges` | **7×** | `0.7%` |
| 9 | `Then` | `project validation succeeds with zero errors` | **5×** | `0.5%` |
| 10 | `When` | `I invoke Undo in the Project Browser` | **5×** | `0.5%` |

### LLM Token Usage Breakdown (`2026-11-17` → `2026-12-07` · Aggregate Numeric Ledger)

Tracked deterministically in the privacy-safe aggregate ledger [`docs/token-usage.json`](./token-usage.json) (strictly numeric UTC-hourly and per-model counters; zero host paths, conversation IDs, titles, or prompts) and aligned onto commits and tagged release windows via proportional intra-hour UTC interpolation in [`scripts/update_progression.py`](../scripts/update_progression.py):

- **Cumulative Totals (Full Ledger, `21` active UTC days):** **`5.13B`** total tokens (`5,127,317,116`) across **`22,418`** model calls — split into **`4.89B`** prompt cache-read tokens (**`96.0%`** prompt cache hit ratio), **`201.3M`** uncached input tokens, and **`33.4M`** output tokens.
- **Code Generation Efficiency:** **`89.4` output tokens / Rust SLOC** (`~13.7K` total tokens / Rust SLOC; `~628` non-cached input + output tokens / Rust SLOC thanks to `96.0%` cache reuse), reflecting both shipped production code (`310,944+` SLOC) and the `144.7k+`-SLOC test/BDD verification suite plus specs, plans, and tutorials.
- **Peak Daily Spend:** **`2026-12-06`** (`957.2M` total, `7.16M` output, `4,807` calls, `96.5%` cache hit) — covering Phase 36 (`v0.36.0`), Sawtooth #4, Waves 1–5, Phase 37 (`M141–M145`), legacy BDD decomposition, and the `v0.37.0` release.

#### Cumulative Per-Model Breakdown

| Model | Calls | Uncached Input | Cache Read | Output | Total Tokens | Share |
|---|---:|---:|---:|---:|---:|---:|
| `gemini-4-neon-high` | `20,592` | `176.0M` | `4.47B` | `30.4M` | **`4.68B`** | **`91.21%`** |
| `gemini-4-carbon-medium` | `1,523` | `17.1M` | `362.8M` | `2.28M` | **`382.2M`** | `7.45%` |
| `unspecified` *(Day-1 legacy & compaction checkpoints)* | `294` | `8.11M` | `59.4M` | `700.8K` | **`68.2M`** | `1.33%` |
| `gemini-4-hydrogen-tiered-high` | `9` | `26.7K` | `19.4K` | `7.7K` | **`53.7K`** | `<0.01%` |

#### Notable Release-Window Token Spend

| Release Window | Scope | Calls | Output Tokens | Total Tokens | Cache Hit % | Δ Rust SLOC |
|---|---|---:|---:|---:|---:|---:|
| **`v0.7.0`** | `M1–M28` initial core architecture (`81k` SLOC) | `3,147` | `4.13M` | **`706.6M`** | `94.3%` | `+81,107` |
| **`v0.37.0`** | Sawtooth #4 + Waves 1–5 + `M141–M145` + BDD split (`28` commits) | `1,998` | `2.84M` | **`431.2M`** | `96.9%` | `+14,267` |
| **`v0.36.0`** | `M136–M140` CLI Reference, Agent Skill, & `chip-mcp` (`53` tools) | `1,647` | `2.58M` | **`307.5M`** | `96.1%` | `+20,312` |
| **`v0.28.0`** | `M101–M105` full 3-driver BDD migration (`161` scenarios) | `1,214` | `1.96M` | **`282.7M`** | `96.5%` | `+27,192` |
| **`v0.32.0`** | `M120–M123` 4th-axis rotary safety, reach, & GPU metrology | `720` | `1.06M` | **`165.3M`** | `94.4%` | `+6,534` |
| **`v0.33.0`–`v0.35.0`** | Global tools/presets, OBB pose/rotary chucks, 33 samples & 34 tutorials | `2,042` | `2.67M` | **`433.9M`** | `96.5%` | `+25,938` |

---

## 3. Key Engineering Conclusions (`efd8e81` → `5c981d6` · Waves 1–5 + Phase 37 `v0.37.0`)

### 1. Waves 1–5 Architecture Hardening: Cleaner Diagnostics, Domain-Named `chip-bdd`, & `-393` Net SLOC (`184bc73..a3b3838`)
Before writing a single line of Phase 37 feature code, five focused architectural waves hardened the simulation diagnostic pipeline and transformed `chip-bdd` into a composable domain-first architecture:
- **Wave 1 (`184bc73`):** Institutionalized the planning-time `@ignore` BDD workflow (authoring `11` Phase 37 `@ignore` scenarios across `3` new `.feature` files upfront) and added `--fail-on-ignored` to `bdd_report` so no release can ship with leftover pending specs.
- **Wave 2 (`8cdf65c`):** Centralized `SimDiagnosticCounts` inside `chip-sim` and wired a unified CLI/MCP simulation warning gate across `sim`, `cli`, `mcp`, `gui`, and `bdd`, eliminating ad-hoc diagnostic counting drift.
- **Waves 3–5 (`96fbe51`, `d0dc5a9`, `ad7514d`, `a3b3838`):** Domain-renamed all phase-numbered/`*_mig` `chip-bdd` modules and states, consolidated duplicated geometry/tool/project/GUI harness helpers into `chip-bdd/src/builders/` (`-497` SLOC), and replaced every `exercise_*` vertical slice on `BddDriver` with atomic driver primitives + shared `workflows/` (`-663` SLOC). Across Waves 1–5, `chip-bdd` shrank `-869` SLOC (`57,787 → 56,918`) and workspace `avg_fn_cx` dropped `4.94 → 4.88`.

### 2. Phase 37 (`M141–M145`) & Final `v0.37.0` Hardening: Expanded Shop Workholding & Workspace Polish With Zero Ceiling Regressions
All five Phase 37 milestones plus final UX/fixture polish landed cleanly inside modular submodules while holding `0` shipped files and `0` `chip-bdd` files over `2,500` LOC:
- **Expanded Workholding (`M141` `fdfe1b9`, `M142` `7114c0d`, `c582be4`):** Added V-blocks, the Inception Machines Low Profile Vise, matched machinist parallels, and individual-by-default 1-2-3 setup blocks in dedicated `chip-fixtures`, `chip-cam/src/workholding/catalog_{model,mesh}.rs` (keeping `workholding/mod.rs` at `2,183` LOC), `chip-cli/src/commands/workholding_fixtures.rs`, `chip-mcp` `workholding_add`, and `chip-gui/src/panels/setup_inspector/fixtures_catalog_editors.rs`. Commit `c582be4` refined 1-2-3 blocks to single-block defaults across CAM/CLI/MCP/GUI and enabled workholding fixture rendering in empty model-less viewports (verified by `empty_project_fixtures_viewport.rs`).
- **Sample Persistence & Isometric Camera Fit (`M143` `cd68cc3`):** Introduced `builtin://sample/<slug>/<asset>` URI persistence across `chip-project`, `chip-demos`, and `chip-gui` so saved projects created from built-in samples reload cleanly without missing-file errors, paired with deterministic isometric camera reset & bounding-fit on project/sample load.
- **Gallery Thumbnails, Status Bar, & Start/Stop MCP Control (`M144` `6b29805`, `dfae1dc`):** Embedded **33** `320×198` JPEG thumbnails (`607.5 KB` total) directly in the Sample Projects Gallery (guarded by an 8th test in `docs_samples_parity` → **`8/8`**) and shipped a persistent **`24 px` bottom status bar** with live MCP status and network-bind bearer-token safety gate. Commit `dfae1dc` replaced the MCP enable checkbox with explicit **Start/Stop-only** controls that default the embedded MCP server to **stopped** on launch.
- **Spec Sync, Audit Playbook, & Tagged `v0.37.0` (`M145` `025e2ac`, `c027347`, `5c981d6`):** Synchronized `specs/{03,08,09,10,12}` and `skills/chipcutter-cli/SKILL.md`, burned down all `11` Phase 37 `@ignore` tags to **`0`** (`190` active BDD scenarios, **`549/549`** 3-driver executions), codified the codebase refactoring & audit playbook in [`CODEBASE_AUDIT_INSTRUCTIONS.md`](../CODEBASE_AUDIT_INSTRUCTIONS.md) (`c027347`), and tagged **`v0.37.0`** (`5c981d6`, `47`th release).

### 3. Single-Commit Legacy BDD Decomposition (`7b6af2d`) & All-Time Complexity Low (`4.84`)
- In `7b6af2d`, **15** legacy monolithic mega-scenarios across **7** `.feature` files (`mcp_and_cli_automation`, `global_tools_and_derived_presets`, `workpiece_material_presets`, `machine_definitions_and_limits`, `post_safety_and_profile_guards`, `per_setup_orientation_and_stock_placement`, `rotary_fixtures_and_plate_clamps`) were decomposed into reusable, composable domain `Given`/`When`/`Then` steps without changing scenario counts or losing a single assertion (`549/549`, `0` NYS, `0` `@ignore`).
- Combined with Waves 1–5, modular Phase 37 authoring, and final hardening (`dfae1dc`, `c582be4`), workspace **`avg_fn_cx`** held at an **all-time low of `4.84`** (`-0.10` vs Sawtooth #4 `4.94`, `-0.16` vs `v0.36.0` `5.00`) and `avg_fn_len` held at **`47.5` SLOC** (`-1.1` vs Sawtooth #4), while total distinct tests reached **`1,055`** (`865` `#[test]` + `190` BDD scenarios) at a **`38.5%`** verification share (`0.63:1` verification-to-production ratio).

---

## 4. Prior (`v0.36.0+cln` / `efd8e81`) Recommendations — Status Scorecard

| # | `v0.36.0+cln` Recommendation | Status | Exact Before → After Evidence (`efd8e81 → 5c981d6`) |
|---:|---|---|---|
| **1** | **Preserve `< 2,500` LOC ceiling across shipped & `chip-bdd` crates** | **Completed** | Delivered `+11,945` net SLOC (`+32` `.rs` files) across Waves 1–5, `M141–M145`, & release polish with **`0` shipped files `> 2,500`** (`max 2,219`, `±0`) and **`0` `chip-bdd` files `> 2,500`** (`max 2,098`, `±0`). `workholding/mod.rs` grew only `+11` LOC (`2,172 → 2,183`) because M141 placed new fixtures in `catalog_{model,mesh}.rs`. |
| **2** | **Burn down legacy `ui_hygiene_guards` allowlists opportunistically** | **Active & Enforced** | All new M142/M143/M144 & final-polish GUI modules (`fixtures_catalog_editors.rs`, `status_bar.rs`, `sample_thumbs.rs`, `empty_project_fixtures_viewport.rs`) passed all `5/5` static `ui_hygiene_guards` tests with zero new allowlist entries; legacy allowlist burn-down remains open for future touches of older panels. |
| **3** | **Deliver UX polish backlog (`7.2–7.4`) with full MCP/BDD/CLI parity** | **Exceeded (`6b29805`, `cd68cc3`, `dfae1dc`)** | Shipped `builtin://sample/<slug>/<asset>` persistence, isometric camera reset/fit, `24 px` bottom status bar with Start/Stop-only MCP control (defaulting stopped on launch) & network-token gate, **plus** `33` embedded `320×198` JPEG gallery thumbnails (`607.5 KB`) with `docs_samples_parity` `8/8` and `549/549` 3-driver BDD parity. |
| **4** | **Add workholding presets (`4.5–4.7`) in dedicated submodules** | **Completed (`fdfe1b9`, `7114c0d`, `c582be4`)** | Implemented V-blocks, Inception Machines Low Profile Vise, matched parallels, & single-by-default 1-2-3 setup blocks + model-less viewport fixture rendering across `chip-fixtures`, `workholding/catalog_{model,mesh}.rs`, `commands/workholding_fixtures.rs`, `fixtures_catalog_editors.rs`, & `chip-mcp` `workholding_add` with `+5` active 3-driver BDD scenarios. |
| **5** | **Keep complexity (`≤ 5.00`) & supply chain (`0` `cargo deny` warnings) automated** | **Exceeded (`184bc73..5c981d6`)** | Drove **`avg_fn_cx`** from `4.94 → 4.84` (**all-time low**), added `--fail-on-ignored` to CI/release BDD gates, centralized `SimDiagnosticCounts`, codified `CODEBASE_AUDIT_INSTRUCTIONS.md`, and shipped **`v0.37.0`** with `0` `cargo deny` warnings. |

---

## 5. Next Recommendations & Watch-Items Going Into Phase 38 (`v0.37.0` / `5c981d6`)

1. **Apply `CODEBASE_AUDIT_INSTRUCTIONS.md`, Planning-Time `@ignore`, & Grow BDD Step Reuse in Phase 38:**
   - Carry the newly codified [`CODEBASE_AUDIT_INSTRUCTIONS.md`](../CODEBASE_AUDIT_INSTRUCTIONS.md) playbook and planning-time `@ignore` composable-step workflow into Phase 38 so every milestone begins with domain-level Gherkin specs (`@ignore`), reuses canonical shared steps (`30 / 623` / `4.8%` / `1.22x` baseline tracked automatically in `scripts/update_progression.py` & `docs/progression.html`) instead of bespoke mega-steps, and closes with `--fail-on-unsupported --fail-on-ignored` (`0` NYS, `0` `@ignore`) and `0` `cargo deny` warnings.
2. **Keep the `2,500` LOC Upper Watch Ceiling & Focus on Conceptual Decomposition:**
   - Retain **`2,500` physical LOC** as the upper watch ceiling (no artificial `< 2,200` LOC lowering) so cohesive modules like `carvera.rs` (`2,219` LOC) are never split arbitrarily. Focus instead on **conceptual decomposition** when a file genuinely mixes distinct responsibilities or approaches `2,500` LOC (e.g., `chip-cam/src/workholding/mod.rs`'s `2,138` lines of inline tests were cleanly extracted to `workholding/tests.rs` in `2472fc4`, bringing `mod.rs` to `44` LOC).
3. **Target Advanced 4-Axis Toolpath & Surface-Finish Optimization (`Backlog 7.1–7.3`) in Phase 38:**
   - Prioritize `7.2` (eccentric orbital helical finishing, sub-axis vs. empty-air distinction in `rotary_2linear`, and `z_part` flank-contact tracking in `rotary4axis_sim::probe_eccentric_void_tangent_c`), `7.1` (consistent 4-axis effective tool-tip surface velocity / `G93` inverse-time feed modulation), and `7.3` (surface cutting-speed & finish-estimate viewport heatmap) inside modular `rotary4axis_sim/` and `viewport/` submodules.
4. **Prioritize High-Leverage Ecosystem Workflows (`Backlog 4.1–4.4`):**
   - Advance standalone G-code backplot & 6-rule crash verification (`4.2`), live CAD auto-reload with face diff preview (`4.1`), printable HTML/PDF setup sheets & broader tool-library interop (`4.3`), and deterministic simulation video export (`4.4`), reusing the centralized `SimDiagnosticCounts` warning gate and `chip-mcp` / `chip-cli` parity tests.
5. **Continue Burning Down Legacy `ui_hygiene_guards` Allowlists & Deepen GUI Journey Coverage (`Backlog 5.1`):**
   - Keep `avg_fn_cx < 4.90` (currently `4.84`), opportunistically trim legacy allowlist entries in [`crates/chip-gui/tests/ui_hygiene_guards.rs`](../crates/chip-gui/tests/ui_hygiene_guards.rs) when modifying older panels (`machine_manager.rs`, `setup_inspector/stock_tab.rs`, `app/mod.rs`), and expand headless `GuiDriver` multi-step interactive journeys alongside new Phase 38 features.
