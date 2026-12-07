# ChipCutter Project Progression Analysis (`6441f7e` → `7333b2c` · `v0.38.0`)

> **Companion interactive dashboard:** [progression.html](./progression.html)  
> **Scope analyzed:** All **480** first-parent mainline commits (`6441f7e` → `7333b2c`, covering **`v0.37.1`** (`efaf92a`: full legacy BDD decomposition across 32 remaining `.feature` files, workholding polish + `workholding/tests.rs` extraction, BDD step-reuse & aggregate token ledger telemetry, Flatpak network + `xdg-documents` permissions) + **Planning Reorganization** (`25bb70d`: standalone `BACKLOG.md`, `PLANNING.md`, & per-phase `plans/pXXX-*/`) + **Phase 38 (`p38-m1–p38-m5`)** (Surface Cutting-Speed & Finish-Estimate Heatmap, Lock-Isolated MCP Session Tracking & Status Bar Connected-Agent Indicator, & BDD Scenario Step Convergence) + **Pre-Release MCP Session Revival (`e994373`) & Windows DX12/FXC GPU Tri-Dexel Hardening (`c1e4ca3`)** through tagged **`v0.38.0`** (`7333b2c`) — 11 commits since `v0.37.1` `efaf92a`, 21 commits since `v0.37.0` `5c981d6`), **5,155** unique blobs (`4,032` `.rs`, `50` `.wgsl`, `181` `.feature`, `892` `.md`)  
> **Time span:** **Nov 17, 2026 01:02 UTC → Dec 07, 2026 17:17 UTC** (**20.7 days**)  
> **Delivery milestones:** **150 / 150** milestones (`M1`–`M145` + `p38-m1`–`p38-m5`), **49** tagged releases (`v0.7.0`–`v0.38.0`: `32` minor, `17` patch), **33** gallery cards (**33** embedded `320×198` JPEG thumbnails, `607.5 KB`; **34** documented / CLI `--sample` slugs), **34** illustrated tutorials (`00`–`33`), **53** MCP tools (`47` core headless + `6` live GUI)

---

## 1. Snapshot Summary at `v0.38.0` (`7333b2c`)

| Metric | `7333b2c` (`v0.38.0`) | `Δ` vs `v0.37.1` (`efaf92a`) | `Δ` vs `v0.37.0` (`5c981d6`) | Notes |
|---|---:|---:|---:|---|
| **Total Rust SLOC** | `382,127` | `+8,345` (`+2.2%`) | `+10,094` (`+2.7%`) | `425,110` physical `.rs` lines (`318,016` shipped 19 crates + `64,111` `chip-bdd`); `v0.37.1` added `+1,749`, Phase 38 (`p38-m1–p38-m5`) added `+6,961`, and pre-release MCP revival + DX12/FXC GPU hardening added `+1,384` |
| **Shipped-Crate Rust SLOC** | `318,016` | `+6,827` (`+2.2%`) | `+7,072` (`+2.3%`) | `19` shipped crates; `v0.38.0` expanded `chip-gui` (`+2,816`), `chip-mcp` (`+1,565`), `chip-sim` (`+1,009`), `chip-stock` (`+923`), `chip-tools` (`+450`), `chip-cli` (`+44`), & `chip-project` (`+20`) |
| **BDD Harness (`chip-bdd`) SLOC** | `64,111` | `+1,518` (`+2.4%`) | `+3,022` (`+4.9%`) | `v0.37.1` grew `chip-bdd` `+1,504` (`5829476` full legacy split across 32 files); Phase 38 added `8` new scenarios (`+1,521`) then `p38-m4` trimmed redundant handlers (`-3` net SLOC, `avg_fn_cx → 4.74`) at **`568/568` (`0` NYS, `0` `@ignore`)** |
| **WGSL Shader SLOC** | `6,958` | `+198` (`+2.9%`) | `+198` (`+2.9%`) | Across `7` `.wgsl` compute & render shaders — **WebGPU `8/8` storage-buffer ceiling preserved** via pure-Rust surface finish post-pass, while `c1e4ca3` hardened Tri-Dexel/metrics WGSL for Windows DX12/FXC |
| **Gherkin `.feature` Specs** | `1,572` SLOC | **`+70`** (`+4.7%`) | **`+269`** (`+20.6%`) | **`73`** `.feature` files (`+2`: `surface_speed_and_finish_heatmap.feature`, `mcp_agent_status_indicator.feature`) · **`198`** active scenarios (`+8`), **`0` `@ignore`**, `0` `@disabled` |
| **Docs & Specs Lines** | `25,864` | `+714` (`+2.8%`) | `+771` (`+3.1%`) | Non-empty Markdown lines across `docs/`, `skills/`, `specs/`, `plans/`, `behavior/`, `BACKLOG.md`, `PLANNING.md`, & root docs (`25bb70d` planning reorg `+199`, `35898d9` Phase 38 plans `+449`, `24847ee` spec sync `+62`) |
| **Source Files** | `643` | **`+4`** (`+0.6%`) | **`+6`** (`+0.9%`) | `636` `.rs` (`+4` in Phase 38: `transport/sessions.rs`, `surface_finish.rs`, etc.; `+2` in `v0.37.1` including `workholding/tests.rs`) + `7` `.wgsl` (plus `73` `.feature` = `716` code/spec files) |
| **Workspace Crates** | `20` | `±0` | `±0` | `4` (M1) → `10` (M7) → `13` (M50) → `18` (`v0.27.x`) → `19` (`chip-bdd`) → **`20`** (`chip-mcp`); **`0` `cargo deny` warnings** (default + `flatpak-portal`) |
| **Design Surface** | `9` traits · `1,509` types · `8,300` fns | `±0` · `+27` · `+279` | `±0` · `+25` · `+464` | Surface cutting-speed/finish structs (`SurfaceSpeedMetrics`, `FinishHeatmapOverlay`), lock-isolated `McpSessionRegistry` & `McpSessionsSnapshot`, FXC GPU self-test helpers, & canonical BDD helpers (`46.0` avg SLOC/fn) |
| **Automated Tests** | `899` `#[test]` + `198` BDD scenarios | **`+32`** / **`+8`** | **`+34`** / **`+8`** | **`1,097`** distinct tests (`815` shipped `#[test]` + `84` `chip-bdd` meta-tests + `198` BDD scenarios; `1,096` passing + `1` ignored in `cargo test --locked --workspace`); `docs_samples_parity` **`8/8`** |
| **3-Driver BDD Parity** | **`568 / 568`** (`0` NYS · `0` `@ignore`) | **`+19`** runs | **`+19`** runs | `198/198` in-process · `173/173` CLI (`25` `@gui`/desktop N/A) · `197/197` GUI (`1` CLI-only N/A); enforced in `--release` CI/release gate with `--fail-on-unsupported --fail-on-ignored` |
| **BDD Step Reuse** | **`81 / 646` (`12.54%`)** · `1,008` steps · **`1.56x`** | **`+46`** reused (**`+7.9 pp`** · `+0.30x`) | **`+51`** reused (**`+7.7 pp`** · `+0.34x`) | `p38-m4` (`419c78d`) converged `778 → 646` unique steps (`-132`, eliminating all `13` zero-reuse `I simulate ...` variants) — **`443 / 1,008` (`43.9%`)** of all invocations now execute canonical reused steps! |
| **Verification SLOC** | `150,978` (`39.1%` of Rust) | **`+4,434`** (`+0.3 pp`) | **`+6,291`** (`+0.6 pp`) | `85,295` unit/integration test SLOC (`22.3%`, `+2,846` vs `v0.37.1`) + `64,111` `chip-bdd` (`+1,518`) + `1,572` `.feature` (`+70`) — **`0.65:1`** verification-to-production ratio (`232,721` prod SLOC) |
| **Cyclomatic Complexity** | `39,333` total · **`4.74`** avg/fn | `+1,076` · **`-0.03`** | `+1,410` · **`-0.10`** | **New all-time workspace low (`4.74` vs `4.77` `v0.37.1` / `4.84` `v0.37.0` / `5.00` `v0.36.0`)** — avg fn length shrank `47.5 → 46.6 → 46.0` SLOC (`-1.5` since `v0.37.0`) |
| **Max Prod File LOC (shipped)** | **`2,370`** (`envelope.rs`) | `+151` | `+151` | **`-46.1%` below historical peak (`4,399`)**; **`0` shipped files exceed `2,500` LOC** across all `442` shipped prod files (`130` LOC headroom; `envelope.rs` carries `651` inline test SLOC — clean next extraction) |
| **P95 / Avg Prod File LOC** | **`1,676`** / **`663.6`** | `+3` / `+11.9` | **`±0`** / `+7.4` | P95 held flat at exact `v0.37.0` level (`1,676` LOC) across `442` shipped production `.rs` files despite shipping `+7,072` shipped SLOC |
| **Max `chip-bdd` File LOC** | **`2,044`** (`chip-bdd/src/tests.rs`) | `+128` | **`-54`** | **`0` `chip-bdd` files exceed `2,500` LOC** across `132` harness files (`456` LOC headroom; `steps/cam.rs` shrank `2,098 → 1,834` via `p38-m4` & `2d899a7`) |
| **Largest File Overall** | **`2,933`** (`project_integration.rs`) | `+1` | `+1` | Traditional integration test file (`crates/chip-project/tests/project_integration.rs`, `25` tests) |
| **LLM Token Usage** | **`5.31B`** @HEAD · **`5.32B`** ledger · **`96.0%`** hit | `+179.9M` (`+1.16M` out) | `+377.6M` (`+2.53M` out) | `23,375` calls through `7333b2c` (`34.6M` out, `5.07B` cache read, `210.1M` in); full aggregate ledger ([`token-usage.json`](./token-usage.json)) reaches **`5.32B`** total / **`34.7M`** out (`23,389` calls, `90.7` out tok/SLOC) across `21` active UTC days |

> **Methodology note:** Extracted deterministically across all `480` first-parent commits (`6441f7e → 7333b2c`) via [`scripts/update_progression.py`](../scripts/update_progression.py) using the same stateful Rust/WGSL comment+string lexer and brace-matched inline `#[cfg(test)] mod` scanner used in prior snapshots (plus desktop-workspace `cli_na` detection for exact `568/568` 3-driver parity and the 3-way workspace token-attribution guard landed in `24847ee`). `Δ vs v0.37.1` (`efaf92a`) isolates the `11` commits through **`v0.38.0`** (`25c8383..7333b2c`: planning reorganization, Phase 38 `p38-m1–p38-m5`, MCP session revival `e994373`, Windows DX12/FXC GPU Tri-Dexel hardening `c1e4ca3`, and version bump `7333b2c`), while `Δ vs v0.37.0` (`5c981d6`) spans all `21` commits since `v0.37.0` including `v0.37.1`. Combined Rust verification SLOC (`85,295` unit/integration + `64,111` `chip-bdd` = **`149,406`**, **`39.1%`** of all Rust SLOC) — or **`150,978` SLOC** including Gherkin `.feature` files — guards `232,721` SLOC of shipped non-test Rust code (a **`0.65:1`** verification-to-production ratio).

---

## 2. Progression Over Time

### Daily Velocity & Quality Trajectory (Nov 17 – Dec 7, 2026)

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
| **2026-12-07** | **16** | **+10,057** | **382,127** | **+5 (`150`)** | **899** | **198** | **22.3%** | **39.1%** | **4.74** | **2,370** | **1,676** |

### 20-Crate Architecture Breakdown at `v0.38.0` (`7333b2c`)

| Crate | `7333b2c` SLOC | Share | `Δ` vs `efaf92a` (`v0.38.0`) | `Δ` vs `5c981d6` (`v0.37.1` + `v0.38.0`) | Primary Change in `v0.37.1` & `v0.38.0` (`5c981d6 → 7333b2c`) |
|---|---:|---:|---:|---:|---|
| **`chip-gui`** | **98,724** | **25.8%** | **`+2,816`** | `+2,808` | `p38-m2` (`7b8816d`) Simulation Timeline heatmap selector, floating scale legends, & MCP visibility keys (`cutting_speed_heatmap`, `finish_heatmap`); `p38-m3` (`629bf0c`) Status Bar connected-agent states (`MCP: <Agent>` / `N Agents`) + sanitized hover tooltips & `panels/settings.rs` live mirror; `e994373` live HTTP revival/auto-attach E2E tests (`gui_mcp_e2e.rs`); `6139db6` Flatpak portal polish |
| **`chip-bdd`** | **64,111** | **16.8%** | **`+1,518`** | `+3,022` | `5829476` decomposed all 32 remaining legacy `.feature` files (`+1,667` SLOC); `p38-m1–m3` wired 8 new Phase 38 scenarios (`568/568` parity); `p38-m4` (`419c78d`) converged fragmented steps (`778 → 646` unique, **`12.54%`** / **`1.56×`**) & deleted redundant handlers (`-3` net SLOC, `steps/cam.rs` `2,098 → 1,834`) |
| `chip-cam` | 60,867 | 15.9% | `±0` | `+2` | `2472fc4` extracted `workholding/tests.rs` (`workholding/mod.rs` `2,183 → 44` LOC!) & fixed vise overflow severity; `987b20a` unified `Thin3mm` parallels default |
| **`chip-cli`** | **28,319** | **7.4%** | **`+44`** | `+48` | `p38-m1` (`663b942`) exposed surface cutting-speed & finish-estimate summary metrics in `chipcutter simulate --json`, `c1e4ca3` GPU parity CLI check, & `987b20a` fixture parity |
| **`chip-project`** | **24,723** | **6.5%** | **`+20`** | `+17` | `p38-m1` (`663b942`) simulation finish-analysis options while preserving `schema_version = 3` backward compatibility |
| **`chip-stock`** | **23,396** | **6.1%** | **`+923`** | `+923` | `p38-m1` (`663b942`) per-vertex surface cutting-speed & finish-estimate color/scalar buffers across CPU/GPU Heightfield, TriDexel, & Cylindrical meshes; `c1e4ca3` Windows DX12/FXC GPU Tri-Dexel/metrics WGSL hardening (`+198` WGSL SLOC) & automated GPU self-test (`tridexel.rs` `2,260` LOC) |
| `chip-cad` | 13,202 | 3.5% | `±0` | `±0` | Stable |
| **`chip-mcp`** | **12,048** | **3.2%** | **`+1,565`** | `+1,815` | `p38-m3` (`629bf0c`) lock-isolated `McpSessionRegistry` (`transport/sessions.rs`, bounded `32` sessions, `120 s` TTL, `Mcp-Session-Id`, printable-ASCII sanitization, token-free `session_snapshot()`); `e994373` idle session revival & active HTTP client auto-attach; `p38-m1–m2` finish metrics & viewport heatmap visibility keys |
| **`chip-sim`** | **11,122** | **2.9%** | **`+1,009`** | `+1,009` | `p38-m1` (`663b942`) backend-agnostic `rayon` + `SegmentBvh` surface cutting-speed & finish-estimate post-pass (`surface_finish.rs`) with zero impact on `StockErrorReport` or 6-rule collision checks; `c1e4ca3` GPU self-test fallback hook in `driver.rs` |
| `chip-demos` | 8,884 | 2.3% | `±0` | `±0` | Stable (`2d899a7` domain-renamed demo helpers) |
| **`chip-tools`** | **8,778** | **2.3%** | **`+450`** | `+450` | `p38-m1` (`663b942`) ball-nose effective cutting radius, contact-angle surface speed (`SFM` / `m/min`), & rubbing-zone physics in `envelope.rs` (`2,077 → 2,370` LOC, `651` inline test SLOC) |
| `chip-machines` | 5,060 | 1.3% | `±0` | `±0` | Stable (`carvera.rs` `2,219` LOC now `#3` shipped prod file) |
| `chip-sketch` | 4,772 | 1.2% | `±0` | `±0` | Stable |
| `chip-post` | 3,765 | 1.0% | `±0` | `±0` | Stable |
| `chip-geom2d` | 3,303 | 0.9% | `±0` | `±0` | Stable |
| `chip-fixtures` | 3,155 | 0.8% | `±0` | `±0` | Stable |
| `chip-bvh` | 2,790 | 0.7% | `±0` | `±0` | Stable (`SegmentBvh` reused directly by `chip-sim` surface-finish post-pass) |
| `chip-math` | 2,418 | 0.6% | `±0` | `±0` | Stable |
| `chip-cl` | 1,476 | 0.4% | `±0` | `±0` | Stable |
| `chip-mesh-io` | 1,214 | 0.3% | `±0` | `±0` | Stable |

### `v0.37.1` & `v0.38.0` Commit-by-Commit Audit (`6c961f4..7333b2c`, 21 Commits)

| Commit | Track / MS | Δ Rust SLOC (Phys) | Δ `.rs` Files | Δ `#[test]` (Test SLOC) | Δ BDD (`@ignore`) | BDD Reuse (`Unique`) | Avg Cx/Fn | Max Prod / Max BDD | Key Engineering Changes |
|---|---|---:|---:|---:|---:|---:|---:|---:|---|
| `6c961f4` | Prog Docs | `±0` (`±0`) | `±0` | `±0` (`+0`) | `±0` (`0`) | `4.8%` (`623`) | `4.84` | `2,219` / `2,098` | Updated progression dashboard & analysis through `v0.37.0` |
| `941265f` | Telemetry | `±0` (`±0`) | `±0` | `±0` (`+0`) | `±0` (`0`) | `4.8%` (`623`) | `4.84` | `2,219` / `2,098` | Added deterministic BDD step-reuse tracking to `scripts/update_progression.py` & `docs/progression.html` |
| `2472fc4` | Polish | `-11` (`-12`) | `+1` | `±0` (`-11`) | `±0` (`0`) | `4.8%` (`623`) | `4.84` | `2,219` / `2,098` | Fixed vise overflow severity, extracted `workholding/tests.rs` (`mod.rs` `2,183 → 44`), removed dead code |
| `987b20a` | Parity | `+211` (`+242`) | `±0` | `+1` (`+120`) | `±0` (`0`) | `4.8%` (`623`) | `4.84` | `2,219` / `2,098` | Unified `Thin3mm` parallels default & MCP/CLI/GUI fixture parity |
| `2d899a7` | Refactor | `-163` (`-132`) | `+1` | `±0` (`+0`) | `±0` (`0`) | `4.8%` (`623`) | `4.83` | `2,219` / `1,900` | Domain-renamed `chip-bdd` extended modules (`browser_and_undo.rs`, `volumetric_and_collision.rs`) & consolidated builders |
| `5829476` | **BDD Split** | `+1,667` (`+1,824`) | `±0` | `±0` (`+0`) | `±0` (`0`) | `4.6%` (`756`) | **`4.77`** | `2,219` / `1,916` | Decomposed all `32` remaining legacy `.feature` files into composable domain steps (`956` inv, `35` reused, `1.26x`, Cx `4.83 → 4.77`) |
| `ee030c4` | Token UI | `±0` (`±0`) | `±0` | `±0` (`+0`) | `±0` (`0`) | `4.6%` (`756`) | `4.77` | `2,219` / `1,916` | Added privacy-safe aggregate numeric token ledger (`docs/token-usage.json`) & dashboard token charts |
| `ea96364` | Backlog | `±0` (`±0`) | `±0` | `±0` (`+0`) | `±0` (`0`) | `4.6%` (`756`) | `4.77` | `2,219` / `1,916` | Queued BDD step convergence & reuse cleanup on backlog |
| `6139db6` | Flatpak | `+45` (`+49`) | `±0` | `+1` (`+45`) | `±0` (`0`) | `4.6%` (`756`) | `4.77` | `2,219` / `1,916` | Added Flatpak `--share=network` (for embedded MCP) & scoped filesystem access to `xdg-documents` |
| `efaf92a` | **`v0.37.1`** | `±0` (`±0`) | `±0` | `±0` (`+0`) | `±0` (`0`) | `4.6%` (`756`) | `4.77` | `2,219` / `1,916` | Bumped workspace & release metadata and tagged **`v0.37.1`** (`48`th tagged release) |
| `25c8383` | Backlog | `±0` (`±0`) | `±0` | `±0` (`+0`) | `±0` (`0`) | `4.6%` (`756`) | `4.77` | `2,219` / `1,916` | Added status bar connected-agent indicator to backlog |
| `25bb70d` | **Planning** | `±0` (`±0`) | `±0` | `±0` (`+0`) | `±0` (`0`) | `4.6%` (`756`) | `4.77` | `2,219` / `1,916` | Split `BACKLOG.md`, authored `PLANNING.md`, & reorganized all `plans/pXXX-*/` directories (`+199` docs lines) |
| `35898d9` | Ph 38 Plan | `±0` (`±0`) | `±0` | `±0` (`+0`) | `±0` (`8`) | `4.8%` (`778`) | `4.77` | `2,219` / `1,916` | Planned Phase 38 (`plans/p038-finish-heatmap-mcp-bdd/`, `+449` docs) & authored `8` `@ignore` BDD scenarios (`2` new `.feature` files) |
| `629bf0c` | **`p38-m3`** | `+2,523` (`+2,859`) | `+2` | `+10` (`+1,004`) | **`+4`** (`4`) | `4.8%` (`778`) | `4.76` | `2,219` / `1,916` | Lock-isolated `McpSessionRegistry` (`transport/sessions.rs`), Status Bar connected-agent indicator + hover details, Settings mirror, & `4` untagged GUI BDD scenarios |
| `663b942` | **`p38-m1`** | `+2,466` (`+2,724`) | `+2` | `+9` (`+684`) | **`+3`** (`1`) | `4.8%` (`778`) | `4.77` | `2,370` / `1,916` | Ball-nose contact-angle physics (`chip-tools`), pure-Rust Rayon/BVH surface cutting-speed & finish post-pass (`chip-sim`/`chip-stock`), CLI/MCP JSON metrics, & `3` untagged BDD scenarios |
| `7b8816d` | **`p38-m2`** | `+1,975` (`+2,151`) | `±0` | `+3` (`+457`) | **`+1`** (`0`) | `4.8%` (`778`) | `4.77` | `2,370` / `1,916` | Simulation Timeline heatmap mode switcher, floating viewport scale legends, MCP `gui_set_visibility` heatmap keys, & final Phase 38 `@ignore` untagged (`0` left!) |
| `419c78d` | **`p38-m4`** | **`-3`** (`+144`) | `±0` | `+1` (`+0`) | `±0` (`0`) | **`12.5%` (`646`)** | **`4.74`** | `2,370` / `2,044` | Converged fragmented Gherkin steps onto canonical reusable vocabulary (`778 → 646` unique, **`81/646` = `12.54%`**, **`1.56×`** ratio, `0` single-use `I simulate ...`), new all-time low **`4.74`** Cx! |
| `24847ee` | **`p38-m5`** | `±0` (`±0`) | `±0` | `±0` (`+0`) | `±0` (`0`) | **`12.5%` (`646`)** | **`4.74`** | `2,370` / `2,044` | Synced Phase 38 specs (`06`, `08`, `10`, `12`, `13`) & skill, added 3-way workspace token-attribution guard, & passed full Phase 38 BDD gate |
| `e994373` | **MCP Fix** | `+820` (`+934`) | `±0` | `+7` (`+587`) | `±0` (`0`) | `12.5%` (`646`) | `4.74` | `2,370` / `2,044` | Revived idle-expired MCP sessions and auto-attached active HTTP clients in Status Bar + E2E GUI/MCP regression tests |
| `c1e4ca3` | **GPU FXC** | `+564` (`+651`) | `±0` | `+2` (`+114`) | `±0` (`0`) | `12.5%` (`646`) | `4.74` | `2,370` / `2,044` | Hardened Tri-Dexel/metrics WGSL (`+198` WGSL) for Windows DX12/FXC, added automated GPU Tri-Dexel self-test with CPU fallback, & enabled Windows GPU CI coverage |
| `7333b2c` | **`v0.38.0`** | `±0` (`±0`) | `±0` | `±0` (`+0`) | `±0` (`0`) | **`12.5%` (`646`)** | **`4.74`** | **`2,370`** / **`2,044`** | Bumped workspace/CLI docs/golden G-code/metainfo to `0.38.0` and tagged **`v0.38.0`** (`49`th release; `1,096/1,096` workspace tests + release GPU parity) |

#### Top 10 Shipped Production `.rs` Files at `v0.38.0` (`0` Above `2,500` Ceiling!)

| Rank | File | Physical LOC | SLOC | Fns | Inline Test SLOC | Status vs `2,500` Ceiling |
|---:|---|---:|---:|---:|---:|---|
| 1 | `crates/chip-tools/src/envelope.rs` | **2,370** | 2,162 | 50 | `651` | **Below ceiling (`-130` margin)** — grew `+293` LOC in `p38-m1` for ball-nose effective radius/contact-angle physics (`30.1%` inline `mod tests` — top next extraction candidate) |
| 2 | `crates/chip-stock/src/gpu/tridexel.rs` | **2,260** | 2,077 | 37 | `102` | **Below ceiling (`-240` margin)** — grew in `c1e4ca3` with Windows DX12/FXC GPU Tri-Dexel self-test & diagnostics |
| 3 | `crates/chip-machines/src/builtin_machines/carvera.rs` | **2,219** | 2,143 | 11 | `0` | Below ceiling (`-281` margin) — machine catalog & harmonized tools (`Carvera` / `Carvera Air` / `Makera Z1`) |
| 4 | `crates/chip-gui/src/panels/machine_manager.rs` | **2,193** | 2,062 | 20 | `590` | Below ceiling (`-307` margin; `28.6%` inline `mod tests`) |
| 5 | `crates/chip-gui/src/viewport/sim_gpu_render/render_handle.rs` | **2,136** | 1,917 | 38 | `1,216` | Below ceiling (`-364` margin; `+6` LOC in `p38-m2`; `63.4%` inline `mod tests`) |
| 6 | `crates/chip-gui/src/panels/setup_inspector/stock_tab.rs` | **2,130** | 2,048 | 19 | `1,002` | Below ceiling (`-370` margin; `48.9%` inline `mod tests`) |
| 7 | `crates/chip-gui/src/app/mod.rs` | **2,050** | 1,849 | 88 | `155` | Below ceiling (`-450` margin; held flat across Phase 38) |
| 8 | `crates/chip-cli/src/commands/sketch.rs` | **2,050** | 1,794 | 24 | `0` | Below ceiling (`-450` margin; pure-prod CLI sketch commands) |
| 9 | `crates/chip-gui/src/panels/settings.rs` | **2,049** | 1,942 | 17 | `656` | Below ceiling (`-451` margin; live MCP connected-agent summary; `33.8%` inline `mod tests`) |
| 10 | `crates/chip-cam/src/rotary/mod.rs` | **2,028** | 1,760 | 51 | `850` | Below ceiling (`-472` margin; `48.3%` inline `mod tests`) |

#### Top 6 Traditional Integration / Unit Test Files & Top 6 `chip-bdd` Harness Files (`0` `chip-bdd` Above `2,500`!)

| Category | Rank | File | Physical LOC | SLOC | Notes |
|---|---:|---|---:|---:|---|
| **Rust Tests** | 1 | `crates/chip-project/tests/project_integration.rs` | **2,933** | 2,660 | `25` tests — largest file overall (`+1` LOC vs `v0.37.0`) |
| **Rust Tests** | 2 | `crates/chip-stock/tests/gpu_parity.rs` | **2,881** | 2,610 | `17` tests — CPU/GPU heightmap & Tri-Dexel parity |
| **Rust Tests** | 3 | `crates/chip-sim/tests/driver_tests.rs` | **2,660** | 2,477 | `15` tests — simulation driver & metrology invariants |
| **Rust Tests** | 4 | `crates/chip-gui/src/panels/operation_inspector/tests.rs` | **2,648** | 2,461 | `10` tests — inspector UI state coverage |
| **Rust Tests** | 5 | `crates/chip-sim/tests/sim_integration.rs` | **2,436** | 2,191 | `18` tests — end-to-end simulation integration & Phase 32 rotary metrology |
| **Rust Tests** | 6 | `crates/chip-gui/src/viewport/pipeline_tests.rs` | **2,382** | 2,152 | `18` tests — viewport rendering, plate/datum & rotary gizmo tests |
| **`chip-bdd`** | 1 | `crates/chip-bdd/src/tests.rs` | **2,044** | 1,831 | `35` fns (`25` meta-tests) — **largest `chip-bdd` file (`-456` below `2,500` ceiling!)** |
| **`chip-bdd`** | 2 | `crates/chip-bdd/src/steps/gui/browser_and_undo.rs` | **1,915** | 1,701 | `55` fns — domain-renamed in `2d899a7`, below `2,000` LOC |
| **`chip-bdd`** | 3 | `crates/chip-bdd/src/steps/sketches.rs` | **1,868** | 1,693 | `51` fns — slimmed `-78` LOC in `p38-m4` (`1,946 → 1,868`) |
| **`chip-bdd`** | 4 | `crates/chip-bdd/src/steps/cam.rs` | **1,834** | 1,640 | `36` fns — slimmed `-264` LOC since `v0.37.0` (`2,098 → 1,834`) via `p38-m4` convergence |
| **`chip-bdd`** | 5 | `crates/chip-bdd/src/steps/simulation/volumetric_and_collision.rs` | **1,654** | 1,465 | `45` fns — domain-renamed in `2d899a7` |
| **`chip-bdd`** | 6 | `crates/chip-bdd/src/steps/project.rs` | **1,512** | 1,348 | `42` fns — canonical project & validation step handlers |

### BDD Step Reuse Breakdown (Phase 28 Launch → `v0.38.0` `7333b2c`)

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
| `7b6af2d` / `5c981d6` (`v0.37.0`) | `757` | `623` | `30` | `4.8%` | `1.22x` | Legacy BDD split Batch 1 (`15` mega-scenarios across `7` files; `+4` reused steps) |
| `5829476` / `efaf92a` (`v0.37.1`) | `956` | `756` | `35` | `4.6%` | `1.26x` | Full legacy BDD split (`32` remaining `.feature` files, `+199` atomic steps, `235 / 956` = `24.6%` of invocations; `avg_fn_cx → 4.77`) |
| `35898d9`..`7b8816d` (`p38-m1–m3`) | `986` | `778` | `37` | `4.8%` | `1.27x` | Phase 38 pre-convergence peak (`+8` new scenarios, `+30` invocations, `+2` reused steps) |
| **`419c78d` / `7333b2c` (`v0.38.0`, Phase 38)** | **`1,008`** | **`646`** | **`81`** | **`12.54%`** | **`1.56x`** | **Step convergence pass (`-132` unique steps, `+44` reused steps, `0` single-use `I simulate ...` variants — `443 / 1,008` = `43.9%` of all invocations reuse canonical steps; `avg_fn_cx → 4.74`)** |

#### Top 10 Reused Canonical BDD Steps at `v0.38.0` (`7333b2c` · `81` Reused Steps = `443 / 1,008` = `43.9%` of Invocations)

| Rank | Kind | Canonical Step Text | Uses | Share |
|---:|---|---|---:|---:|
| 1 | `When` | `I generate toolpaths for the setup` | **90×** | `8.9%` |
| 2 | `When` | `I run stock simulation for the setup` | **30×** | `3.0%` |
| 3 | `When` | `I validate the project` | **20×** | `2.0%` |
| 4 | `Then` | `project validation reports a validation error` | **15×** | `1.5%` |
| 5 | `When` | `I run volumetric 3D stock simulation for the setup` | **14×** | `1.4%` |
| 6 | `When` | `I run 4th-axis rotary stock simulation for the setup` | **13×** | `1.3%` |
| 7 | `Then` | `4th-axis rotary stock simulation reports zero collisions` | **10×** | `1.0%` |
| 8 | `Then` | `stock simulation reports zero critical crashes or gouges` | **10×** | `1.0%` |
| 9 | `Given` | `an open desktop workspace` | **9×** | `0.9%` |
| 10 | `When` | `I attempt to generate toolpaths for the setup` | **9×** | `0.9%` |

### LLM Token Usage Breakdown (`2026-11-17` → `2026-12-07` · Aggregate Numeric Ledger)

Tracked deterministically in the privacy-safe aggregate ledger [`docs/token-usage.json`](./token-usage.json) (strictly numeric UTC-hourly and per-model counters; zero host paths, conversation IDs, titles, or prompts), hardened in `24847ee` with a 3-way workspace attribution guard (`include` ChipCutter workspaces, `exclude` other `/workspace/<Other>` repos unconditionally, `fallback` on generic workspaces), and aligned onto commits and tagged release windows via proportional intra-hour UTC interpolation in [`scripts/update_progression.py`](../scripts/update_progression.py):

- **Cumulative Totals (Full Ledger through `2026-12-07T17`, `21` active UTC days):** **`5.32B`** total tokens (`5,315,714,798`) across **`23,389`** model calls — split into **`5.07B`** prompt cache-read tokens (**`96.0%`** prompt cache hit ratio), **`210.2M`** uncached input tokens, and **`34.7M`** output tokens. (Commit-aligned cumulative at `v0.38.0` `7333b2c` `17:17 UTC`: `5.31B` total / `34.6M` output / `23,375` calls.)
- **Code Generation Efficiency:** **`90.7` output tokens / Rust SLOC** (`~13.9K` total tokens / Rust SLOC; `~641` non-cached input + output tokens / Rust SLOC thanks to `96.0%` cache reuse), reflecting shipped production code (`318,016` SLOC), the `151.0k`-SLOC test/BDD verification suite, plus specs, plans, and tutorials.
- **Peak Daily Spend:** **`2026-12-06`** (`957.2M` total, `7.16M` output, `4,807` calls, `96.5%` cache hit) — covering Phase 36 (`v0.36.0`), Sawtooth #4, Waves 1–5, Phase 37 (`M141–M145`), legacy BDD decomposition, and `v0.37.0`. **`2026-12-07`** (through `17:xx UTC`): `223.7M` total, `1.33M` output, `1,114` calls, `95.7%` cache hit — covering `v0.37.1`, `PLANNING.md`/`BACKLOG.md` reorg, all five Phase 38 milestones (`p38-m1–p38-m5`), pre-release MCP & DX12/FXC GPU hardening, and the **`v0.38.0`** release.

#### Cumulative Per-Model Breakdown

| Model | Calls | Uncached Input | Cache Read | Output | Total Tokens | Share |
|---|---:|---:|---:|---:|---:|---:|
| `gemini-4-neon-high` | `21,562` | `184.9M` | `4.65B` | `31.7M` | **`4.86B`** | **`91.52%`** |
| `gemini-4-carbon-medium` | `1,523` | `17.1M` | `362.8M` | `2.28M` | **`382.2M`** | `7.19%` |
| `unspecified` *(Day-1 legacy & compaction checkpoints)* | `295` | `8.11M` | `59.9M` | `709.0K` | **`68.8M`** | `1.29%` |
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
| **`v0.38.0`** | Planning reorg + `p38-m1–p38-m5` finish heatmap, MCP sessions/revival, BDD convergence, DX12/FXC GPU fix (`11` commits) | `860` | `1.16M` | **`179.9M`** | `95.3%` | `+8,345` |

---

## 3. Key Engineering Conclusions (`5c981d6` → `7333b2c` · `v0.37.1` + `v0.38.0`)

### 1. `v0.37.1` & Planning Reorganization: Full Composable BDD Foundation, Flatpak Readiness, & Scalable Plans (`6c961f4..25bb70d`)
Between `v0.37.0` and Phase 38 kickoff, ten patch commits plus a structural planning reorganization cleared structural debt and modernized project planning:
- **Full Legacy BDD Split (`5829476`, `2d899a7`):** Completed decomposition of all **32** remaining legacy `.feature` files into atomic composable steps (`956` invocations, `35 / 756` reused = `4.6%` / `1.26x`), driving workspace `avg_fn_cx` from `4.84 → 4.77` and slimming the largest `chip-bdd` file from `2,098 → 1,916` LOC.
- **Workholding & Packaging Hardening (`2472fc4`, `987b20a`, `6139db6`, `efaf92a`):** Extracted `workholding/tests.rs` (dropping `chip-cam/src/workholding/mod.rs` from `2,183 → 44` LOC), unified `Thin3mm` parallels across CAM/CLI/MCP/GUI, added Flatpak `--share=network` (required for the opt-in embedded MCP server) while tightening filesystem permissions to `xdg-documents`, shipped privacy-safe aggregate token telemetry (`docs/token-usage.json`), and tagged **`v0.37.1`** (`48`th release).
- **Planning Architecture (`25bb70d`):** Separated unscheduled ideas into root [`BACKLOG.md`](../BACKLOG.md), codified the roadmap/plan/backlog lifecycle in [`PLANNING.md`](../PLANNING.md), reorganized all 37 historical phases into `plans/pXXX-<short-name>/` subdirectories with `000-overview.md` overviews, and transitioned Phase 38+ milestones to per-phase `p<N>-m<M>` numbering.

### 2. Phase 38 (`p38-m1–p38-m3`) & Pre-Release Hardening: Surface Finish Heatmap, Live MCP Agent Indicator, & Windows DX12/FXC GPU Resilience (`35898d9..c1e4ca3`)
Phase 38 and the pre-release hardening fixes delivered shop-floor finish analysis, live MCP session awareness, and Windows GPU compute resilience while honoring strict WebGPU, thread-safety, and security invariants:
- **Surface Cutting-Speed & Finish-Estimate Heatmap (`p38-m1` `663b942`, `p38-m2` `7b8816d`):** Because the WGSL compute sweepers already sit at WebGPU's `8/8` `max_storage_buffers_per_shader_stage` ceiling and Windows DX12/FXC compiler budget, surface speed and finish estimation was architected as a **backend-agnostic, `rayon`-accelerated pure-Rust post-pass** over the simulated stock mesh + per-operation `chip-bvh::SegmentBvh` motion spans. It computes ball-nose effective cutting diameter at contact angle (`chip-tools`), local chipload, and 4-axis linear+rotary surface velocity across CPU and GPU Heightfield, TriDexel, and Cylindrical simulations without altering `StockErrorReport` or 6-rule collision checks, and surfaces interactive Simulation Timeline heatmap selectors, floating scale legends, CLI/MCP JSON metrics, and `gui_set_visibility` keys (`cutting_speed_heatmap`, `finish_heatmap`).
- **Lock-Isolated MCP Session Tracking, Revival, & Active HTTP Auto-Attach (`p38-m3` `629bf0c`, `e994373`):** Added a bounded `McpSessionRegistry` (`MAX_TRACKED_SESSIONS = 32`, configurable idle TTL defaulting to `120 s`) behind an **isolated mutex** completely separate from `McpServer<B>` so UI-thread polling of `session_snapshot()` can never deadlock behind an in-flight `call_tool` waiting on the GUI thread. Mints per-client `Mcp-Session-Id` headers on `initialize`, revives idle-expired sessions and auto-attaches active HTTP clients, strictly sanitizes `client_info` to printable ASCII, never exposes bearer tokens in snapshots/labels/tooltips/Settings, and drives clear Status Bar states (`MCP: <Agent> ({port})` / `MCP: {N} Agents ({port})`) with `4` untagged GUI BDD scenarios plus dedicated live GUI/MCP E2E tests.
- **Windows DX12/FXC GPU Tri-Dexel Hardening & Self-Test (`c1e4ca3`):** Hardened `tridexel_sweep.wgsl` and `stock_metrics.wgsl` (`+198` WGSL SLOC) against Windows FXC miscompilation, added an automated GPU Tri-Dexel self-test with safe CPU fallback in `chip-stock`/`chip-sim`, and expanded CI coverage.

### 3. Phase 38 (`p38-m4–p38-m5`) & `v0.38.0` Release Gate: Breakthrough BDD Step Convergence (`12.54%` / `1.56×`) & New All-Time Complexity Low (`4.74`)
- Under explicit Rule 5 plan approval, **`p38-m4` (`419c78d`)** converged fragmented single-use Gherkin steps across `behavior/` onto canonical reusable vocabulary—eliminating all **13** zero-reuse `I simulate ...` variants and consolidating repeated `Given`/`When`/`Then` families with zero dropped scenarios and zero weakened assertions.
- Unique step strings dropped by **`-132`** (`778 → 646`), reused steps (`>1×`) more than doubled from **`37 → 81`** (**`12.54%`** exact reuse, **`1.56×`** reuse ratio), and **`443 / 1,008` (`43.9%`)** of all Gherkin invocations across the 198-scenario suite now execute canonical reused steps (up from `21.7%` at `v0.37.0` and `24.6%` at `v0.37.1`)—while trimming `-3` net Rust SLOC and pushing workspace **`avg_fn_cx`** down to a **new all-time low of `4.74`** (`46.0` avg SLOC/fn).
- **`p38-m5` (`24847ee`)** & **`v0.38.0` (`7333b2c`)** synced `specs/{06,08,10,12,13}`, `skills/chipcutter-cli/SKILL.md`, CLI reference docs, golden G-code headers, and Flatpak metainfo, hardened the 3-way workspace token-attribution guard in `scripts/update_progression.py`, and passed the full `AGENTS.md` §4 release gate (**`1,097`** distinct tests / `1,096` passing workspace tests + release `gpu_tridexel` & CLI CPU-vs-GPU parity, **`568/568`** 3-driver BDD parity, `0` NYS, `0` `@ignore`, `0` `cargo deny` warnings, `0` files `> 2,500` LOC).

---

## 4. Prior (`v0.37.0` / `5c981d6`) Recommendations — Status Scorecard

| # | `v0.37.0` Recommendation | Status | Exact Before → After Evidence (`5c981d6 → 7333b2c`) |
|---:|---|---|---|
| **1** | **Apply `CODEBASE_AUDIT_INSTRUCTIONS.md`, planning-time `@ignore`, & grow BDD step reuse** | **Exceeded (`35898d9..7333b2c`)** | Authored `8` Phase 38 `@ignore` scenarios upfront, untagged all `8 → 0` (`198` active, `568/568` parity), and drove BDD step reuse from `30 / 623` (`4.8%`, `1.22x`) → **`81 / 646` (`12.54%`, `1.56x`, `-132` unique steps, `43.9%` of all invocations reused)**! |
| **2** | **Keep `2,500` LOC watch ceiling & favor conceptual decomposition** | **Completed (`2472fc4..7333b2c`)** | Extracted `workholding/tests.rs` (`workholding/mod.rs` `2,183 → 44` LOC) and shipped `+10,094` net SLOC across `v0.37.1` & `v0.38.0` while maintaining **`0` shipped files `> 2,500`** (`max 2,370` in `envelope.rs`, `651` inline test SLOC) and **`0` `chip-bdd` files `> 2,500`** (`max 2,044`). |
| **3** | **Deliver 4-axis toolpath & surface-finish optimization** | **Finish Shipped (`p38-m1–m2`)** | Delivered full Surface Cutting-Speed & Finish-Estimate Heatmap (ball-nose contact angle, chipload, & 4-axis linear+rotary velocity) across `tools`/`sim`/`stock`/`cli`/`mcp`/`gui`/`bdd` preserving the `8/8` WGSL storage-buffer ceiling; 4-axis `G93` speed control & reachability audit remain queued in [`BACKLOG.md`](../BACKLOG.md). |
| **4** | **Advance high-leverage ecosystem workflows on shared gates** | **Queued in `BACKLOG.md`** | Separated [`BACKLOG.md`](../BACKLOG.md) & [`PLANNING.md`](../PLANNING.md) (`25bb70d`) while shipping lock-isolated MCP session tracking, revival, & Status Bar agent indicator (`p38-m3`, `e994373`) and Flatpak network/`xdg-documents` permissions (`v0.37.1`). |
| **5** | **Hold `avg_fn_cx < 4.90` & deepen GUI hygiene & journeys** | **Exceeded (`5829476..7333b2c`)** | Drove **`avg_fn_cx`** from `4.84 → 4.74` (**new all-time low**, `46.0` SLOC/fn), passed `ui_hygiene_guards` & 30-frame Dark/Light layout stability (`<= 1.0 px`) on all Phase 38 UI, and added `5` new GUI/desktop BDD journeys (`197/197` GUI parity). |

---

## 5. Next Recommendations & Watch-Items Going Into Phase 39 (`7333b2c` · `v0.38.0` Released)

1. **Extract Inline Tests From `crates/chip-tools/src/envelope.rs` Before Next Tool-Geometry Feature:**
   - `envelope.rs` grew to **`2,370` LOC** (`130` LOC below the `2,500` watch ceiling) during `p38-m1`, with **`651` SLOC** residing in inline `mod tests` (and `crates/chip-stock/src/gpu/tridexel.rs` reached `2,260` LOC in `c1e4ca3`). Following the clean `chip-cam/src/workholding/tests.rs` split (`2472fc4`), extract inline tests into sibling test modules when next touched so shipped production files maintain comfortable headroom under `2,500` LOC without arbitrary splits.
2. **Schedule Remaining 4-Axis Simultaneous Speed Control & Reachability Work From [`BACKLOG.md`](../BACKLOG.md):**
   - Advance *Consistent Speed Control for 4-Axis Simultaneous Milling* (inverse-time `G93` / kinematics-aware angular-rate clamping and constant-engagement feed modulation) and the *4-Axis Milling Reachability Audit & Additional Rotary Strategies* (eccentric orbital helical finishing, `rotary_2linear` sub-axis vs. empty-air distinction, and `z_part` flank contact smoothing) in modular `rotary4axis_sim/` submodules—leveraging the new Phase 38 surface cutting-speed heatmap directly to visually verify velocity-spike elimination.
3. **Add Parameterized BDD Step Templates From [`BACKLOG.md`](../BACKLOG.md):**
   - Build on `p38-m4`'s `81 / 646` (`12.54%`, `1.56x`) exact-step breakthrough by implementing *Parameterized BDD Step Templates* in `chip-bdd`'s `StepRegistry` (and `scripts/update_progression.py` template accounting), allowing controlled numeric/enum variations (e.g., active agent counts, preset thresholds) to share a single canonical step definition while preserving ambiguity detection and Rule 1 equivalence-class discipline.
4. **Advance High-Leverage Ecosystem & CAD Prep Workflows From [`BACKLOG.md`](../BACKLOG.md):**
   - Prioritize *Standalone G-Code Backplot & Crash Verification Mode*, *Live CAD Auto-Reload & Diff Preview*, *Broader Tool Library Interop & Printable Setup Sheets*, and *Simulation Video Export* atop `SimDiagnosticCounts`, the pure-Rust surface-finish post-pass, and full CLI/MCP/BDD parity.
5. **Preserve `avg_fn_cx < 4.80`, `PLANNING.md` Discipline, & `ui_hygiene_guards` Burn-Down:**
   - Hold workspace `avg_fn_cx < 4.80` (currently **`4.74`**), keep moving scheduled items atomically from [`BACKLOG.md`](../BACKLOG.md) into `plans/pXXX-<short-name>/000-overview.md` alongside planning-time `@ignore` scenarios per [`PLANNING.md`](../PLANNING.md), opportunistically trim legacy allowlist entries in [`crates/chip-gui/tests/ui_hygiene_guards.rs`](../crates/chip-gui/tests/ui_hygiene_guards.rs) when touching older panels (`machine_manager.rs`, `setup_inspector/stock_tab.rs`, `settings.rs`, `app/mod.rs`), and keep `--fail-on-unsupported --fail-on-ignored` and `0` `cargo deny` warnings green.
