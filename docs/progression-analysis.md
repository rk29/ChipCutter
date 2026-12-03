# ChipCutter Project Progression Analysis (`6441f7e` → `74a6340` · `v0.31.0 + cleanup`)

> **Companion interactive dashboard:** [progression.html](./progression.html)  
> **Scope analyzed:** All **372** first-parent mainline commits (`6441f7e` → `74a6340`, **Phase 31 — High-Speed Bounded-Memory STEP Loading (`v0.31.0`) + Dead-Code & Visibility Cleanup**), **3,738** unique blobs (`3,016` `.rs`, `46` `.wgsl`, `68` `.feature`, `608` `.md`)  
> **Time span:** **Nov 17, 2026 01:02 UTC → Dec 03, 2026 08:28 UTC** (**16.3 days**)  
> **Delivery milestones:** **119 / 119** milestones (`M1`–`M119`), **41** releases (`v0.7.0`–`v0.31.0`: `25` minor, `16` patch), **26** sample projects, **27** illustrated tutorials

---

## 1. Snapshot Summary at `v0.31.0 + cleanup` (`74a6340`)

| Metric | `74a6340` (`v0.31.0 + cleanup`) | `Δ` vs `v0.30.0` (`d40c791`) | `Δ` vs `v0.31.0` (`8a50826`) | Notes |
|---|---:|---:|---:|---|
| **Total Rust SLOC** | `304,631` | `+5,273` (`+1.8%`) | **`-351`** (`-0.1%`) | `338,961` physical `.rs` lines (`255,433` shipped 18 crates + `49,198` `chip-bdd`); crossed **300k SLOC** in Ph 31 (`+5,624`), then trimmed **`-351` SLOC** (`-408` phys) across `93` files in `74a6340` |
| **Shipped-Crate Rust SLOC** | `255,433` | `+5,358` (`+2.1%`) | **`-266`** (`-0.1%`) | `18` shipped crates; Phase 31 focused on `chip-cad` (`+5,019`) & `chip-bvh` (`+458`), then `74a6340` trimmed dead code across `15` shipped crates |
| **BDD Harness (`chip-bdd`) SLOC** | `49,198` | **`-85`** (`-0.2%`) | **`-85`** (`-0.2%`) | Removed `2` unused deps, `4` dead runner/world fns, & `21` write-only scenario fields while preserving `479/479` parity (`publish = false`) |
| **WGSL Shader SLOC** | `6,705` | `±0` | `±0` | Across `7` `.wgsl` compute & render shaders |
| **Gherkin `.feature` Specs** | `1,066` SLOC | `±0` | `±0` | **`63`** `.feature` files · **`165`** active scenarios, `0` `@ignore`, `0` `@disabled` |
| **Docs & Specs Lines** | `16,444` | `+321` | `±0` | Non-empty Markdown lines across `docs/`, `specs/`, `plans/`, `behavior/`, and root docs (**26** samples, **27** tutorials) |
| **Source Files** | `497` | **`+2`** | `±0` | `490` `.rs` (`+2` STEP modules: `step_periodic/planar.rs` & `bounded_surface.rs`) + `7` `.wgsl` (plus `63` `.feature` = `560` files) |
| **Workspace Crates** | `19` | `±0` | `±0` | `4` (M1) → `10` (M7) → `13` (M50) → `18` (`v0.27.x`) → **`19`** (`chip-bdd`) |
| **Design Surface** | `8` traits · `1,308` types · `6,341` fns | `+1` · `+16` · `+144` | `±0` · `±0` · **`-25`** | Added internal `PeriodicAxisHint` trait in `chip-cad`; `74a6340` removed `25` dead fns & tightened `105` `pub mod`s -> `pub(crate) mod` |
| **Automated Tests** | `685` `#[test]` + `165` BDD scenarios | **`+23`** / `±0` | `±0` / `±0` | **`850`** distinct tests (`608` shipped `#[test]` + `77` `chip-bdd` meta-tests + `165` BDD scenarios); `849` passing + `1` ignored in `cargo test --workspace` |
| **3-Driver BDD Parity** | `479 / 479` (`0` NYS) | `±0` | `±0` | `165/165` in-process · `150/150` CLI (`15` N/A) · `164/164` GUI (`1` N/A); enforced in CI (`--fail-on-unsupported`) |
| **Verification SLOC** | `112,571` (`36.6%` of Rust) | **`+2,104`** (`+0.1 pp`) | `-79` (`+0.0 pp`) | `62,307` unit/integration test SLOC + `49,198` `chip-bdd` + `1,066` `.feature` |
| **Cyclomatic Complexity** | `31,705` total · **`5.00`** avg/fn | `+813` · `+0.02` | **`-46`** · `+0.01` | Held `≤ 5.00` through `+5.3k` SLOC of STEP/BVH optimization; avg fn length shrank `48.3 → 48.0` SLOC |
| **Max Prod File LOC (shipped)** | **`2,305`** (`tool_library/mod.rs`) | `±0` (`+0.0%`) | `±0` (`+0.0%`) | **Held `< 2,500` LOC ceiling (`-47.6%` below historical peak `4,399`)**; `0` shipped files exceed `2,500` LOC |
| **P95 / Avg Prod File LOC** | **`1,647`** / **`643.7`** | `+63` / `+9.5` | **`-3`** / **`-0.8`** | Measured across shipped production `.rs` files (excluding `tests/`, `*_tests.rs`, `tests.rs`, `chip-bdd`) |
| **Largest File Overall** | **`3,550`** (`gui_domain_mig.rs`) | `-3` | `-3` | `crates/chip-bdd/src/steps/gui_domain_mig.rs` (largest traditional test file: `project_integration.rs` at `2,932` LOC) |

> **Methodology note:** Extracted deterministically across all `372` first-parent commits (`6441f7e → 74a6340`) using a stateful Rust/WGSL comment+string lexer and brace-matched inline `#[cfg(test)]` scanner. `Δ vs v0.30.0` (`d40c791`) captures all Phase 31 (`M116–M119`, `v0.31.0`) STEP optimization commits plus the post-release dead-code & visibility hardening commit (`74a6340`), while `Δ vs v0.31.0` (`8a50826`) isolates `74a6340` cleanly. Combined Rust verification SLOC (`62,307` unit/integration + `49,198` `chip-bdd` = **`111,505`**, **`36.6%`** of all Rust SLOC) — or **`112,571` SLOC** including Gherkin `.feature` files — guards `193,126` SLOC of shipped non-test Rust code (a **`0.58:1`** verification-to-production ratio).

---

## 2. Progression Over Time

### Daily Velocity & Quality Trajectory (Nov 17 – Dec 3, 2026)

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
| **2026-12-02** | **26** | **+6,235** | **303,731** | **+9 (`119`)** | **682** | **165** | **20.4%** | **36.7%** | **5.00** | **2,305** | **1,650** |
| **2026-12-03** | **4** | **+900** | **304,631** | **+0 (`119`)** | **685** | **165** | **20.5%** | **36.6%** | **5.00** | **2,305** | **1,647** |

### 19-Crate Architecture Breakdown at `v0.31.0 + cleanup` (`74a6340`)

| Crate | `74a6340` SLOC | Share | `Δ` vs `v0.30.0` | `Δ` vs `v0.31.0` (Cleanup) | Primary Change (`v0.30.0 → 74a6340`) |
|---|---:|---:|---:|---:|---|
| `chip-gui` | 79,356 | 26.0% | `+158` | `+12` | **Phase 31 (`M118–M119`) + Cleanup:** Parallel STEP load concurrency, file-log routing (`tracing-subscriber` -> app log), `viewport`/`widgets` tightened to `pub(crate) mod`, unit-test `*_headless` & widget helpers gated behind `#[cfg(test)]` |
| `chip-cam` | 51,720 | 17.0% | `-50` | `-50` | Tightened `20` internal `pub mod`s -> `pub(crate) mod` & pruned `85` unused root re-exports; removed unread `AdaptiveSliceSpec.pocket_params`, `PocketEngagementParams.tool_radius_mm`, `ResolvedAvoidAxialBands::is_empty`, & dead helpers (`-50` SLOC) |
| `chip-bdd` | 49,198 | 16.2% | `-85` | `-85` | Unbroken at **`479/479` (`0` NYS)**; removed `2` unused Cargo deps (`chip-bvh`, `chip-geom2d`), `4` dead runner/world fns, & `21` write-only scenario state fields; gated negative-test `verify_*` helpers behind `#[cfg(test)]` (`-85` SLOC) |
| `chip-project` | 21,991 | 7.2% | `-26` | `-26` | Tightened `11` internal `pub mod`s; removed dead `DispatcherEvent::Started` no-op variant, `ToolpathCache::get_setup_carryover_digest`, & `CarryoverStockResult.source_setup_id` (`-26` SLOC) |
| `chip-stock` | 21,238 | 7.0% | `-99` | `-99` | Removed `~80`-LOC dead `SimulatedStock::sync_to_cursor` playback state machine & `RotaryStockSpec::stock_center_wcs`; gated `3` unit-test-only helpers behind `#[cfg(test)]` (`-99` SLOC) |
| `chip-cli` | 21,168 | 6.9% | `-17` | `-17` | Moved `chip-fixtures` from `[dependencies]` -> `[dev-dependencies]`; removed `CliExitCode::is_success` & tightened `cli`/`io` modules (`-17` SLOC) |
| **`chip-cad`** | **13,052** | **4.3%** | **`+5,019`** | **`-2`** | **Phase 31 centerpiece (`+5,019` SLOC, `2.7% → 4.3%` share):** `O(V)` spatial welding (`M116`), periodic pre-filter & parallel multi-shell (`M117`), bounded-memory face-budgeted streaming (`M119`), Morton-indexed earcut `step_periodic/planar.rs`, `BoundedDivisionSurface` UV/trim sanitizer, & `O(H)` hole grouping |
| `chip-sim` | 7,672 | 2.5% | `-38` | `-38` | Removed `7` unused `SetupSimulationInput::with_*` builders & tightened `5` internal `pub mod`s (`-38` SLOC) |
| `chip-demos` | 7,305 | 2.4% | `-4` | `-4` | Tightened `catalog` visibility (`26` sample projects; `-4` SLOC) |
| `chip-tools` | 6,549 | 2.1% | ±0 | ±0 | Tightened `6` internal `pub mod`s + `sanitize_slug_id` -> private; gated `all_thread_specs` & `suggest_thread_for_hole_diameter` behind `#[cfg(test)]` |
| `chip-sketch` | 4,772 | 1.6% | `-8` | `-8` | Tightened `9` internal `pub mod`s & pruned `16` unused root re-exports (`-8` SLOC) |
| `chip-machines` | 3,705 | 1.2% | ±0 | ±0 | Removed dead `sanitize_machine_id` & tightened `builtin_machines`/`machine` modules |
| `chip-post` | 3,539 | 1.2% | `-9` | `-9` | Removed dead `sanitize_post_id` & tightened `4` internal `pub mod`s (`-9` SLOC) |
| `chip-geom2d` | 3,303 | 1.1% | `-1` | `-1` | Tightened `6` internal `pub mod`s (`-1` SLOC) |
| **`chip-bvh`** | **2,790** | **0.9%** | **`+458`** | **`+1`** | **Phase 31 (`M118–M119`, `+458` SLOC):** Parallel binned-SAH BVH construction & picker speedup (overtook `chip-math` & `chip-fixtures`); gated `FlatBvh::query_xy_circle` behind `#[cfg(test)]` |
| `chip-math` | 2,418 | 0.8% | `-2` | `-2` | Removed unused `pub use glam::DAffine3` & tightened `6` internal `pub mod`s (`-2` SLOC) |
| `chip-fixtures` | 2,275 | 0.7% | `-21` | `-21` | Removed dead `sample_machined_plate_step_inches` & tightened `3` internal `pub mod`s (`-21` SLOC) |
| `chip-cl` | 1,366 | 0.4% | ±0 | ±0 | Stable (`cl_data` & `toolpath` re-exported by `chip-cam`) |
| `chip-mesh-io` | 1,214 | 0.4% | `-2` | `-2` | Tightened `obj`/`stl`/`threemf` modules (`-2` SLOC) |

### Phase 31 & Cleanup Commit-by-Commit Audit (`M116–M119` + `74a6340`, `83df159..74a6340`)

| Commit | Milestone | Δ Rust SLOC (Phys) | Δ `#[test]` (Test SLOC) | Avg Cx/Fn | Key Performance & Hygiene Changes |
|---|---|---:|---:|---:|---|
| `83df159` | Plan | `±0` (`±0` phys) | `±0` (`+0` SLOC) | `4.98` | Added Phase 31 STEP loading optimization roadmap & `M116–M118` implementation plans |
| `dda0552` | `M116` | `+630` (`+721` phys) | `+5` (`+344` SLOC) | `4.99` | `O(V)` spatial-grid vertex welding, analytic plane/cylinder fast paths, & zero-clone STEP extraction (`+5` tests) |
| `7724cfd` | `M117` | `+867` (`+957` phys) | `+2` (`+443` SLOC) | `4.99` | Periodic-surface pre-filter & `rayon` parallel multi-shell STEP tessellation pipeline (`+2` tests) |
| `c2f315f` | `M118` | `+404` (`+464` phys) | `+2` (`+242` SLOC) | `4.99` | Parallel binned-SAH BVH & picker build (`chip-bvh`), GUI load concurrency, & spec sync (`+2` tests) |
| `5049e46` | Plan | `±0` (`±0` phys) | `±0` (`+0` SLOC) | `4.99` | Added `M119` plan for bounded-memory STEP loading, adaptive tolerance, & log routing |
| `4d18185` | `M119` | `+625` (`+687` phys) | `+4` (`+487` SLOC) | `4.98` | Bounded-memory STEP extraction, adaptive chord tolerance for massive models, & file-log routing silencing console spam (`+4` tests) |
| `00db0fb` | `M119+` | `+1,847` (`+2,176` phys) | `+7` (`+452` SLOC) | `5.00` | Morton-indexed earcut planar tessellator (`step_periodic/planar.rs`) & face-budgeted shell batching (`+7` tests) |
| `1c18dfe` | `M119+` | `+1,190` (`+1,426` phys) | `+3` (`+215` SLOC) | `4.99` | `BoundedDivisionSurface` & out-of-domain UV/trim sanitization (`step_periodic/bounded_surface.rs`, `+3` tests) |
| `26fb95f` | `M119+` | `+61` (`+65` phys) | `±0` (`+0` SLOC) | `4.99` | Eliminated `O(H*E)` & `O(H*F)` scans in cylindrical hole grouping — 431 MB STEP down to **36 s / 4.38 GB RSS** |
| `8a50826` | Release | `±0` (`±0` phys) | `±0` (`+0` SLOC) | `4.99` | Tagged **`v0.31.0`** (synchronized workspace versions, `Cargo.lock`, golden headers, AppStream metainfo, & docs) |
| `74a6340` | Cleanup | **`-351`** (`-408` phys) | `±0` (`+6` SLOC) | `5.00` | 3-tier dead-code removal (`-351` SLOC across `93` files), `105` internal `pub mod` -> `pub(crate) mod` (unlocking `rustc dead_code` + removing `DispatcherEvent::Started` & unread CAM fields), & `#[cfg(test)]` gating for in-crate unit-test helpers |

#### Top 10 Shipped Production `.rs` Files (All Below `2,500` Ceiling!)

| Rank | File | Physical LOC | SLOC | Fns | Status vs `2,500` Ceiling |
|---:|---|---:|---:|---:|---|
| 1 | `crates/chip-gui/src/panels/tool_library/mod.rs` | **2,305** | 2,158 | 15 | Below ceiling (`-195` margin; `1,275` LOC is inline `mod tests` — #1 Phase 32 test-extraction target) |
| 2 | `crates/chip-gui/src/viewport/sim_gpu_render/render_handle.rs` | **2,130** | 1,911 | 38 | Below ceiling (`-370` margin; #1 pure-production file) |
| 3 | `crates/chip-tools/src/envelope.rs` | **2,077** | 1,894 | 47 | Below ceiling (`-423` margin) |
| 4 | `crates/chip-cli/src/commands/tools.rs` | **2,057** | 1,826 | 29 | Below ceiling (`-443` margin) |
| 5 | `crates/chip-cli/src/commands/sketch.rs` | **2,050** | 1,794 | 24 | Below ceiling (`-450` margin) |
| 6 | `crates/chip-gui/src/app/mod.rs` | **1,920** | 1,734 | 84 | Healthy (`-580` margin) |
| 7 | `crates/chip-bvh/src/bvh.rs` | **1,885** | 1,638 | 50 | Healthy (`-615` margin; entered Top 10 after `M118` parallel BVH) |
| 8 | `crates/chip-cli/src/commands/setup.rs` | **1,836** | 1,650 | 19 | Healthy (`-664` margin) |
| 9 | `crates/chip-cad/src/step_periodic/planar.rs` | **1,834** | 1,578 | 52 | Healthy (`-666` margin; new `M119` Morton-indexed earcut planar tessellator) |
| 10 | `crates/chip-demos/src/milling_2d.rs` | **1,831** | 1,654 | 8 | Healthy (`-669` margin) |

#### Top 5 Traditional Integration / Unit Test Files & Top 5 `chip-bdd` Harness Files

| Category | Rank | File | Physical LOC | SLOC | Notes |
|---|---:|---|---:|---:|---|
| **Rust Tests** | 1 | `crates/chip-project/tests/project_integration.rs` | **2,932** | 2,659 | `25` tests — largest traditional test file |
| **Rust Tests** | 2 | `crates/chip-stock/tests/gpu_parity.rs` | **2,745** | 2,487 | `16` tests — CPU/GPU heightmap & Tri-Dexel parity |
| **Rust Tests** | 3 | `crates/chip-sim/tests/driver_tests.rs` | **2,639** | 2,456 | `15` tests — simulation driver invariants |
| **Rust Tests** | 4 | `crates/chip-gui/src/panels/operation_inspector/tests.rs` | **2,363** | 2,207 | `9` tests — inspector UI state coverage |
| **Rust Tests** | 5 | `crates/chip-gui/src/viewport/pipeline_tests.rs` | **2,334** | 2,110 | `17` tests — viewport rendering & Phase 29 plate/datum gizmo tests |
| **`chip-bdd`** | 1 | `crates/chip-bdd/src/steps/gui_domain_mig.rs` | **3,550** | 3,230 | `77` fns — largest file overall (`-3` LOC in cleanup; wave-2 split candidate #1 for Phase 32) |
| **`chip-bdd`** | 2 | `crates/chip-bdd/src/steps/setups_ext.rs` | **2,563** | 2,332 | `65` fns — only other `chip-bdd` file above `2,500` LOC (wave-2 split candidate #2) |
| **`chip-bdd`** | 3 | `crates/chip-bdd/src/steps/cam.rs` | **2,098** | 1,883 | `35` fns — below `2,500` LOC |
| **`chip-bdd`** | 4 | `crates/chip-bdd/src/steps/gui_ext.rs` | **1,995** | 1,782 | `37` fns — below `2,000` LOC |
| **`chip-bdd`** | 5 | `crates/chip-bdd/src/steps/sketches.rs` | **1,946** | 1,758 | `50` fns — below `2,000` LOC *(followed by `driver/in_process.rs` `1,945` & `steps/post_ext.rs` `1,850`)* |

---

## 3. Key Engineering Conclusions (`v0.30.0` → `74a6340` · Phase 31 + Cleanup)

### 1. Massive STEP Performance & Memory Breakthrough (`>45 min` / `18+ GB OOM` → `36 s` / `4.38 GB RSS`)
Phase 31 (`M116–M119`, `v0.31.0`) tackled real-world 400 MB+ multi-shell CAD assemblies (benchmarked on 431 MB `siboor-trident.step`) without forking `monstertruck`:
- **`M116` (`dda0552`):** Replaced quadratic vertex welding with `O(V)` spatial-grid hashing, added analytic plane/cylinder fast paths, and eliminated redundant STEP extraction clones (`+630` SLOC, `+5` tests).
- **`M117` (`7724cfd`):** Added periodic-surface pre-filtering and a `rayon` parallel multi-shell STEP tessellation pipeline (`+867` SLOC, `+2` tests).
- **`M118` (`c2f315f`):** Parallelized binned-SAH BVH & picker construction in `chip-bvh` (`+458` SLOC) and tuned GUI background load concurrency (`+2` tests).
- **`M119` (`4d18185`, `00db0fb`, `1c18dfe`, `26fb95f`):** Bounded peak RSS via face-budgeted streaming shell batching, adaptive chord tolerance, a custom Morton-indexed earcut planar tessellator (`step_periodic/planar.rs`, `1,834` LOC), `BoundedDivisionSurface` with out-of-domain UV/trim sanitization (`step_periodic/bounded_surface.rs`), `O(H)` cylindrical hole grouping (eliminating `O(H*E)` & `O(H*F)` scans), and file-log routing silencing console warning floods (`+3,723` SLOC, `+14` tests).

### 2. Permanent Compiler-Enforced Dead-Code Hygiene (`74a6340`, `-351` SLOC across `93` Files)
- Prior to `74a6340`, `105 / 123` internal modules across `crates/*/src/lib.rs` were declared `pub mod` even though external crates imported exclusively via crate-root `pub use` re-exports — silently suppressing `rustc`'s built-in `dead_code` lint workspace-wide.
- Tightening those `105` internal modules to `pub(crate) mod` and pruning ~240 externally unused root re-exports **permanently unlocked `rustc dead_code` on every build**, immediately surfacing a second wave of real dead code (`DispatcherEvent::Started` no-op channel send, unread `AdaptiveSliceSpec.pocket_params` + `pocket_defaults` plumbing, `PocketEngagementParams.tool_radius_mm`, `ResolvedAvoidAxialBands::is_empty`, `InspectorForm::display_unit`) on top of the Tier 1 removals (`SimulatedStock::sync_to_cursor`, 7 unused `SetupSimulationInput::with_*` builders, 22 write-only fields, 3 unused/misplaced Cargo deps).
- Gating strictly in-crate unit-test helpers behind `#[cfg(test)]` kept production surfaces lean while preserving 100% of external integration tests and `chip-bdd` 3-driver parity (`849` passed, `0` failed, `0` warnings across default + `flatpak-portal` Clippy + `cargo deny`).

### 3. Crossed 300k SLOC While Holding Complexity `≤ 5.00` & `< 2.5k` Shipped File Ceiling
- ChipCutter crossed **`300,000` Rust SLOC** in Phase 31 (now **`304,631` SLOC** across **`497`** source files + **`63`** `.feature` specs), with **`850`** distinct automated tests (`685` `#[test]` + `165` BDD scenarios; **`36.6%`** verification SLOC; **`0.58:1`** verification-to-production ratio).
- Despite adding `+5,019` SLOC of algorithmic CAD tessellation and `+458` SLOC of parallel BVH kernels, **`avg_fn_cx` held at `5.00`**, **`avg_fn_len` improved `48.3 → 48.0` SLOC/fn**, and **0 shipped production files exceed `2,500` LOC** (`max_file_loc = 2,305`, **`-47.6%`** below historical peak `4,399`).

---

## 4. Prior (`v0.30.0` / `92fcdfc`) Recommendations — Status Scorecard

| # | `v0.30.0` Recommendation | Status | Exact Before → After Evidence (`v0.30.0 → 74a6340`) |
|---:|---|---|---|
| **1** | **Extract `tool_library/mod.rs` inline `mod tests` (`1,275` LOC) into `tool_library/tests.rs`** | **Deferred to Phase 32** | Held steady at `2,305` LOC (`-195` below `2,500` ceiling) while Phase 31 focused on STEP loading & dead-code hardening. |
| **2** | **Complete Wave-2 `chip-bdd` cleanup on the final two `> 2,500`-LOC harness files** (`gui_domain_mig.rs`, `setups_ext.rs`) | **Deferred to Phase 32** | Trimmed `21` write-only scenario state fields in `74a6340` (`gui_domain_mig.rs` `3,553 → 3,550` LOC; `setups_ext.rs` `2,563` LOC); structural split queued for Phase 32. |
| **3** | **Lock in static CI hygiene & lint guards** | **Partial (Dead-Code Unlocked)** | Tightening `105` `pub mod`s + ~240 root re-exports unlocked permanent `rustc dead_code` enforcement in CI; WCAG/unit source guard queued for Phase 32. |
| **4** | **Build on `step_periodic/` for large/multi-CAD STEP workloads** | **Exceeded (`M116–M119`)** | Expanded `step_periodic/` with `planar.rs` (Morton earcut) & `bounded_surface.rs` (UV/trim sanitizer), cutting 431 MB STEP load from `>45 min` / `18+ GB OOM` to **`36 s` / `4.38 GB RSS`**. |
| **5** | **Parallelize `bdd-report` CI & pair offscreen `wgpu` golden checks while holding `avg_fn_cx ≤ 5.00`** | **Held Cx (`5.00`)** | Held `avg_fn_cx = 5.00` & shrank `avg_fn_len` `48.3 → 48.0` across `+5.3k` SLOC; CI sharding & GPU golden checks queued for Phase 32. |

---

## 5. New Recommendations & Watch-Items Going Into Phase 32 (`v0.31.0 + cleanup` / `74a6340`)

1. **Extract `tool_library/mod.rs` inline `mod tests` (`1,275` LOC) into `tool_library/tests.rs`:**
   - `crates/chip-gui/src/panels/tool_library/mod.rs` remains the #1 shipped file (`2,305` phys LOC, `-195` below the `2,500` ceiling) solely because its inline `mod tests` block occupies `1,275` LOC. Extracting it to a sibling `tool_library/tests.rs` drops it to `~1,030` LOC and restores the max shipped production file to `2,130` LOC (`render_handle.rs`).
2. **Complete Wave-2 `chip-bdd` cleanup on the final two `> 2,500`-LOC harness files:**
   - Only `crates/chip-bdd/src/steps/gui_domain_mig.rs` (`3,550` LOC) and `crates/chip-bdd/src/steps/setups_ext.rs` (`2,563` LOC) remain above `2,500` LOC across the entire repository. Splitting them onto `steps::common` brings **100% of shipped production and BDD files below `2,500` LOC**.
3. **Evaluate Backlogged STEP Roadmap Options (B–D) Only When Profiling Warrants:**
   - With Option A (`M116–M119`) delivering `36 s` / `4.38 GB` on 431 MB `siboor-trident.step`, keep deferred options (upstream `monstertruck` tessellation fixes, persistent disk tessellation cache, or streaming P21 parsing) strictly data-driven.
4. **Guard New Top-10 Files (`chip-bvh/src/bvh.rs` `1,885` LOC & `step_periodic/planar.rs` `1,834` LOC):**
   - Both entered the Top 10 shipped production files in Phase 31. Keep future BVH and earcut regression tests in dedicated sibling test modules so both stay comfortably below the `2,500`-LOC ceiling.
5. **Pair Newly Unlocked `rustc dead_code` CI Enforcement with WCAG/Unit Source Guards & Sharded `bdd-report`:**
   - Add a fast CI source-audit test preventing regressions in Light-theme `Color32::from_rgb`, raw `DragValue` `" mm"` suffixes, or non-`ModalShell` dialogs, and parallelize independent `CliDriver`/`GuiDriver` runs (`479` executions; `1,437` under `CHIP_BDD_SEEDS=3`) alongside offscreen `wgpu` golden-frame checks.
