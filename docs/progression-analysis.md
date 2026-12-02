# ChipCutter Project Progression Analysis (`6441f7e` → `92fcdfc` · `Phase 30 · v0.30.0`)

> **Companion interactive dashboard:** [progression.html](./progression.html)  
> **Scope analyzed:** All **359** first-parent mainline commits (`6441f7e` → `92fcdfc`, **Phase 30 — GUI Component Architecture & Design-System Unification, `v0.30.0`**), **3,596** unique blobs (`2,891` `.rs`, `46` `.wgsl`, `68` `.feature`, `591` `.md`)  
> **Time span:** **Nov 17, 2026 01:02 UTC → Dec 02, 2026 08:12 UTC** (**15.3 days**)  
> **Delivery milestones:** **115 / 115** milestones (`M1`–`M115`), **40** releases (`v0.7.0`–`v0.30.0`: `24` minor, `16` patch), **26** sample projects, **27** illustrated tutorials

---

## 1. Snapshot Summary at `Phase 30 · v0.30.0` (`92fcdfc`)

| Metric | `92fcdfc` (`Phase 30 · v0.30.0`) | `Δ` vs `f899042` (Phase 30) | `Δ` vs `v0.29.1` (`d9b91c8`) | Notes |
|---|---:|---:|---:|---|
| **Total Rust SLOC** | `299,358` | `+2,338` (`+0.8%`) | `+1,862` (`+0.6%`) | `332,873` physical `.rs` lines (`250,075` shipped 18 crates + `49,283` `chip-bdd`); **`83.7%`** of Ph 30 delta is new test SLOC (`+1,956` tests vs only **`+382` net prod SLOC**) |
| **Shipped-Crate Rust SLOC** | `250,075` | `+2,338` (`+0.9%`) | `+1,765` (`+0.7%`) | `18` shipped crates; all Phase 30 edits landed cleanly inside `chip-gui` (`+6` widget modules; `-1,660` phys LOC across 28 inspectors) |
| **BDD Harness (`chip-bdd`) SLOC** | `49,283` | `±0` | `+97` (`+0.2%`) | Unchanged in Ph 30; `publish = false` 3-driver Gherkin test harness |
| **WGSL Shader SLOC** | `6,705` | `±0` | `±0` | Across `7` `.wgsl` compute & render shaders |
| **Gherkin `.feature` Specs** | `1,066` SLOC | `±0` | `±0` | **`63`** `.feature` files · **`165`** active scenarios, `0` `@ignore`, `0` `@disabled` |
| **Docs & Specs Lines** | `16,127` | `±0` | `-7` | Non-empty Markdown lines across `docs/`, `specs/`, `plans/`, `behavior/`, and root docs (**26** samples, **27** tutorials) |
| **Source Files** | `495` | **`+6`** | `+60` | `488` `.rs` (`+6` WCAG-AA widget modules in `M111`) + `7` `.wgsl` (plus `63` `.feature` = `558` files) |
| **Workspace Crates** | `19` | `±0` | `±0` | `4` (M1) → `10` (M7) → `13` (M50) → `18` (`v0.27.x`) → **`19`** (`chip-bdd`) |
| **Design Surface** | `7` traits · `1,292` types · `6,197` fns | **`-1`** · `+13` · `+92` | **`-1`** · `+18` · `+209` | Deleted private `EnumChoice` trait in `M113` (`6` shipped traits + `BddDriver` = `7` total) while adding reusable widget builders |
| **Automated Tests** | `662` `#[test]` + `165` BDD scenarios | **`+23`** / `±0` | `+28` / `±0` | **`827`** distinct tests (`585` shipped `#[test]` incl. **`180` `chip-gui` lib unit tests** + `77` `chip-bdd` meta-tests + `165` BDD scenarios) |
| **3-Driver BDD Parity** | `479 / 479` (`0` NYS) | `±0` | `±0` | `165/165` in-process · `150/150` CLI (`15` N/A) · `164/164` GUI (`1` N/A); enforced in CI (`--fail-on-unsupported`) |
| **Verification SLOC** | `110,467` (`36.5%` of Rust) | **`+1,956`** (`+0.3 pp`) | `+1,962` (`+0.4 pp`) | `60,118` unit/integration test SLOC + `49,283` `chip-bdd` + `1,066` `.feature` |
| **Cyclomatic Complexity** | `30,892` total · **`4.98`** avg/fn | `+89` · **`-0.07`** | `+29` · **`-0.17`** | **Broke below `5.00` for the first time since M60 (`206` commits ago!)**; avg fn length shrank `48.7 → 48.3` SLOC |
| **Max Prod File LOC (shipped)** | **`2,305`** (`tool_library/mod.rs`) | `+175` (`+8.2%`) | **`-703`** (`-23.4%`) | **Held `< 2,500` LOC ceiling (`-47.6%` below historical peak `4,399`)**; `0` shipped files exceed `2,500` LOC (`1,275` LOC of `tool_library/mod.rs` is inline `mod tests`) |
| **P95 / Avg Prod File LOC** | **`1,584`** / **`634.2`** | `+15` / **`-2.8`** | `-71` / **`-36.7`** | Measured across shipped production `.rs` files (excluding `tests/`, `*_tests.rs`, `tests.rs`, `chip-bdd`) |
| **Largest File Overall** | **`3,553`** (`gui_domain_mig.rs`) | `±0` | **`-2,005`** (`-36.1%`) | `crates/chip-bdd/src/steps/gui_domain_mig.rs` (largest traditional test file: `project_integration.rs` at `2,932` LOC) |

> **Methodology note:** Extracted deterministically across all `359` first-parent commits (`6441f7e → 92fcdfc`) using a stateful Rust/WGSL comment+string lexer and brace-matched inline `#[cfg(test)]` scanner. `Δ vs f899042` cleanly isolates the 5 Phase 30 commits (`cf90465..92fcdfc`, `M111–M115`), while `Δ vs v0.29.1` (`d9b91c8`) captures both Sawtooth Wave #3 and Phase 30 combined. Combined Rust verification SLOC (`60,118` unit/integration + `49,283` `chip-bdd` = **`109,401`**, **`36.5%`** of all Rust SLOC) — or **`110,467` SLOC** including Gherkin `.feature` files — guards `189,957` SLOC of shipped non-test Rust code (a **`0.58:1`** verification-to-production ratio). Release count (`40`) includes the `39` prior git tags (`v0.7.0`–`v0.29.1`) plus `v0.30.0` at the Phase 30 tip (`92fcdfc`).

---

## 2. Progression Over Time

### Daily Velocity & Quality Trajectory (Nov 17 – Dec 2, 2026)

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
| **2026-12-01** | **17** | **+15,658** | **297,496** | **+5 (`110`)** | **634** | **165** | **19.6%** | **36.1%** | **5.15** | **3,008** | **1,655** |
| **2026-12-02** | **17** | **+1,862** | **299,358** | **+5 (`115`)** | **662** | **165** | **20.1%** | **36.5%** | **4.98** | **2,305** | **1,584** |

### 19-Crate Architecture Breakdown at `Phase 30 · v0.30.0` (`92fcdfc`)

| Crate | `92fcdfc` SLOC | Share | `Δ` vs `f899042` (Ph 30) | `Δ` vs `v0.29.1` | Primary Change (`v0.29.1 → 92fcdfc`) |
|---|---:|---:|---:|---:|---|
| **`chip-gui`** | **79,198** | **26.5%** | **`+2,338`** | **`+2,286`** | **Phase 30 (`M111–M115`):** +6 WCAG-AA widget modules (`numeric`, `pills`, `modal`, `master_detail`, `pick`, `status`), `ModalShell`/`WorkholdingWizardShell`/`SplitPaneLayout` across 18 modals/managers, `InspectorForm` across 28 inspectors (`-1,660` phys LOC), DRY browser/chrome/status, live search, **`180`** unit tests (`+23`), `0` Light-theme RGB leaks |
| `chip-cam` | 51,770 | 17.3% | ±0 | ±0 | Stable in Ph 30 (Ph 29: modular fixture plates, SMW Carvera Air grid, Probed-Pin WCS, StockTop clamp Z) |
| `chip-bdd` | 49,283 | 16.5% | ±0 | `+97` | Stable in Ph 30 at **`479/479` (`0` NYS)** (Sawtooth #3: split `driver/cli.rs` + 4 `>4k` step monoliths onto `steps/common.rs` & `TempWorkspacePool`) |
| `chip-project` | 22,017 | 7.4% | ±0 | ±0 | **#4 crate:** Stable in Ph 30 (Ph 29: Dowel Flip Wizard & fixture-plate mutations) |
| `chip-stock` | 21,337 | 7.1% | ±0 | ±0 | Stable |
| `chip-cli` | 21,185 | 7.1% | ±0 | ±0 | Stable in Ph 30 (Ph 29: fixture-plate CLI parity) |
| `chip-cad` | 8,033 | 2.7% | ±0 | `-29` | Stable in Ph 30 (Sawtooth #3: split `step_periodic.rs` `3,008` → 7 submodules, max `803` LOC, `-29` SLOC) |
| `chip-sim` | 7,710 | 2.6% | ±0 | ±0 | Stable |
| `chip-demos` | 7,309 | 2.4% | ±0 | ±0 | Stable (`26` sample projects) |
| `chip-tools` | 6,549 | 2.2% | ±0 | ±0 | Stable |
| `chip-sketch` | 4,780 | 1.6% | ±0 | ±0 | Stable |
| `chip-machines` | 3,705 | 1.2% | ±0 | ±0 | Stable |
| `chip-post` | 3,548 | 1.2% | ±0 | ±0 | Stable |
| `chip-geom2d` | 3,304 | 1.1% | ±0 | ±0 | Stable |
| `chip-math` | 2,420 | 0.8% | ±0 | ±0 | Stable |
| `chip-bvh` | 2,332 | 0.8% | ±0 | ±0 | Stable |
| `chip-fixtures` | 2,296 | 0.8% | ±0 | `-492` | Stable in Ph 30 (Sawtooth #3: split `step.rs` `2,157 → 1,668` LOC via shared `step/builder.rs`, `-492` SLOC) |
| `chip-cl` | 1,366 | 0.5% | ±0 | ±0 | Stable |
| `chip-mesh-io` | 1,216 | 0.4% | ±0 | ±0 | Stable |

### Phase 30 Commit-by-Commit Audit (`M111–M115`, `cf90465..92fcdfc`)

| Commit | Milestone | Δ Rust SLOC (Phys) | Δ `#[test]` (Test SLOC) | Avg Cx/Fn | Key Architectural & UX Changes |
|---|---|---:|---:|---:|---|
| `cf90465` | `M111` | `+3,227` (`+3,642` phys) | `+19` (`+1,538` SLOC) | `5.01` | 6 WCAG-AA theme-tokenized widget modules (`numeric`, `pills`, `modal`, `master_detail`, `pick`, `status`) + extended `inspector.rs` (`InspectorForm`, `COMBO_COL_WIDTH`, `BannerKind::Dirty`, `inspector_tab_bar`, `inspector_scroll_area`, `removable_list_row`, `selectable_crud_row`, `preset_reset_controls`) + `19` headless debug/release unit tests |
| `41897cf` | `M114` | **`-17`** (`+10` phys) | `+1` (`+82` SLOC) | `5.00` | Adopted status/verification widgets, `code_frame`, `copy_with_feedback_button`, and `ModalShell` across Diagnostics, Simulation (Imperial metrology summaries), and G-Code Preview (Safety Gate Escape/Cancel); DRY'd `browser/` tree helpers & `badge_pill_custom`; unified toolbar/menus operation catalog & `cancel_generation_with_log` |
| `3d9204c` | `M112` | `+193` (`+154` phys) | `±0` (`+2` SLOC) | `4.99` | Adopted `ModalShell` (desktop right-aligned `[Cancel] [Primary]` footer; fixed missing Escape on `11/17` modals), `WorkholdingWizardShell` (fixed 720p scroll clipping in `flip_jig` & `soft_jaws`), `SplitPaneLayout` + `InlineCloneBar` + `ReadOnlyBuiltInBanner` across 18 modals/managers; fixed `17+` Imperial hardcoded-`mm` bugs & eliminated all `5` Light-theme WCAG `Color32::from_rgb` leaks |
| `92ee57e` | `M113` | **`-1,622`** (`-1,660` phys) | `±0` (`+0` SLOC) | `4.99` | Adopted `InspectorForm`, `widgets::{numeric,pills,pick}`, `SharedAvoidEditor`, & inspector shells across all `28` right-hand inspector files (**`-1,660` phys LOC**!), deleting `4` private form wrappers (`GridForm`, `SetupGrid`, `EntityGrid`, `len_row`/`z_ref_row`) & `1` redundant trait (`EnumChoice`); fixed Inch clamping in `model_inspector`, non-cancellable Re-Pick in `sketch_inspector`, missing preset resets in `tool_tab`, wrapping tabs, & `ScrollArea` `id_salt`s |
| `92fcdfc` | `M115` | `+557` (`+604` phys) | `+3` (`+334` SLOC) | `4.98` | Added live `widgets::search_input` filtering with `"N / M"` active counts, empty-match `"Clear filter"`, preserved original-index selection, & `3` debug/release headless tests across Tool Library, Machine Manager, & Post Profile Inspector |

#### Top 10 Shipped Production `.rs` Files (All Below `2,500` Ceiling!)

| Rank | File | Physical LOC | SLOC | Fns | Status vs `2,500` Ceiling |
|---:|---|---:|---:|---:|---|
| 1 | `crates/chip-gui/src/panels/tool_library/mod.rs` | **2,305** | 2,158 | 15 | Below ceiling (`-195` margin; `1,275` LOC is inline `mod tests` — #1 Phase 31 test-extraction target) |
| 2 | `crates/chip-gui/src/viewport/sim_gpu_render/render_handle.rs` | **2,130** | 1,911 | 38 | Below ceiling (`-370` margin; #1 pure-production file) |
| 3 | `crates/chip-tools/src/envelope.rs` | **2,077** | 1,894 | 47 | Below ceiling (`-423` margin) |
| 4 | `crates/chip-cli/src/commands/tools.rs` | **2,057** | 1,826 | 29 | Below ceiling (`-443` margin) |
| 5 | `crates/chip-cli/src/commands/sketch.rs` | **2,050** | 1,794 | 24 | Below ceiling (`-450` margin) |
| 6 | `crates/chip-gui/src/app/mod.rs` | **1,919** | 1,732 | 84 | Healthy (`-581` margin) |
| 7 | `crates/chip-cli/src/commands/setup.rs` | **1,836** | 1,650 | 19 | Healthy (`-664` margin) |
| 8 | `crates/chip-demos/src/milling_2d.rs` | **1,831** | 1,654 | 8 | Healthy (`-669` margin) |
| 9 | `crates/chip-stock/src/gpu/tridexel.rs` | **1,814** | 1,682 | 31 | Healthy (`-686` margin) |
| 10 | `crates/chip-cam/src/strategies/slot_undercut.rs` | **1,771** | 1,583 | 29 | Healthy (`-729` margin; entered Top 10 after `setup_inspector/mod.rs` shrank `1,799 → 1,746` in M113) |

#### Top 5 Traditional Integration / Unit Test Files & Top 5 `chip-bdd` Harness Files

| Category | Rank | File | Physical LOC | SLOC | Notes |
|---|---:|---|---:|---:|---|
| **Rust Tests** | 1 | `crates/chip-project/tests/project_integration.rs` | **2,932** | 2,659 | `25` tests — largest traditional test file |
| **Rust Tests** | 2 | `crates/chip-stock/tests/gpu_parity.rs` | **2,749** | 2,491 | `16` tests — CPU/GPU heightmap & Tri-Dexel parity |
| **Rust Tests** | 3 | `crates/chip-sim/tests/driver_tests.rs` | **2,639** | 2,456 | `15` tests — simulation driver invariants |
| **Rust Tests** | 4 | `crates/chip-gui/src/panels/operation_inspector/tests.rs` | **2,363** | 2,207 | `9` tests — inspector UI state coverage |
| **Rust Tests** | 5 | `crates/chip-gui/src/viewport/pipeline_tests.rs` | **2,334** | 2,110 | `17` tests — viewport rendering & Phase 29 plate/datum gizmo tests |
| **`chip-bdd`** | 1 | `crates/chip-bdd/src/steps/gui_domain_mig.rs` | **3,553** | 3,233 | `77` fns — largest file overall (wave-2 split candidate #1 for Phase 31) |
| **`chip-bdd`** | 2 | `crates/chip-bdd/src/steps/setups_ext.rs` | **2,563** | 2,332 | `65` fns — only other `chip-bdd` file above `2,500` LOC (wave-2 split candidate #2) |
| **`chip-bdd`** | 3 | `crates/chip-bdd/src/steps/cam.rs` | **2,100** | 1,885 | `35` fns — below `2,500` LOC |
| **`chip-bdd`** | 4 | `crates/chip-bdd/src/steps/gui_ext.rs` | **1,995** | 1,782 | `37` fns — below `2,000` LOC |
| **`chip-bdd`** | 5 | `crates/chip-bdd/src/steps/sketches.rs` | **1,950** | 1,762 | `50` fns — below `2,000` LOC *(followed by `driver/in_process.rs` `1,946` & `steps/post_ext.rs` `1,850`)* |

---

## 3. Key Engineering Conclusions (`f899042` → `92fcdfc` · Phase 30 · `v0.30.0`)

### 1. Design-System Unification Paid for Itself (`+382` Net Prod SLOC; `-1,660` Inspector LOC)
Across all 10 GUI reusable-component refactoring items (`M111–M115`), Phase 30 proved that a strict shared widget layer compresses feature surface rather than bloating it:
- **`M111` (`cf90465`)** built 6 new WCAG-AA theme-tokenized widget modules (`numeric.rs`, `pills.rs`, `modal.rs`, `master_detail.rs`, `pick.rs`, `status.rs`) and extended `inspector.rs` (`+3,227` SLOC total, of which `1,538` SLOC was `19` new headless debug/release unit tests and `1,689` SLOC was reusable widget primitives).
- **`M113` (`92ee57e`)** adopted `InspectorForm`, `widgets::{numeric,pills,pick}`, `SharedAvoidEditor`, and inspector shells across all **28** right-hand inspector files — erasing **`-1,660` physical LOC (`-1,622` SLOC)**, deleting **4** private form wrappers (`GridForm`, `SetupGrid`, `EntityGrid`, `len_row`/`z_ref_row`), and removing **1** redundant internal trait (`EnumChoice`, bringing workspace traits from `8 → 7`).
- Combined across all 5 Phase 30 commits (`+2,338` total Rust SLOC), **`83.7%` (`+1,956` SLOC)** is new automated test coverage — leaving only **`+382` net production SLOC** (`+0.2%`) for an entire design system + live search across three managers!

### 2. Sub-5.0 Complexity Milestone (`avg_fn_cx = 4.98`, Lowest Since Milestone 60)
- Replacing ad-hoc modal chrome, unit-conversion branches, tree-row paint routines, and hand-rolled inspector grids with shared declarative primitives drove **`avg_fn_cx` down `-0.07` (`5.05 → 4.98`)** — breaking below **`5.00`** for the first time since **Milestone 60 (commit `#153`, Nov 22 — 206 commits ago!)**.
- Every complementary size-health indicator improved alongside it: **`avg_fn_len`** shrank `48.7 → 48.3` SLOC/fn, **`avg_file_loc`** fell `637.0 → 634.2` LOC, and **`setup_inspector/mod.rs`** dropped out of the Top 10 shipped files (`1,799 → 1,746` LOC).

### 3. UX, Accessibility & Imperial Metrology Hardening (`0` Light-Theme WCAG RGB Leaks)
- **Light-theme accessibility:** Eliminated all **5** Light-theme WCAG `Color32::from_rgb` violations so every badge, banner, status pill, and callout now derives exclusively from theme tokens (`0` Light-theme WCAG RGB leaks).
- **Modal & keyboard ergonomics (`M112` & `M114`):** `ModalShell` unified desktop right-aligned `[Cancel] [Primary]` footers and fixed missing Escape dismissal on **`11/17`** modals (plus Safety Gate Escape/Cancel in G-Code Preview); `WorkholdingWizardShell` eliminated 720p vertical scroll clipping in `flip_jig` & `soft_jaws`.
- **Imperial & inspector bug fixes (`M112`–`M114`):** Fixed **`17+`** Imperial hardcoded-`mm` bugs across managers/wizards/metrology summaries, Inch clamping in `model_inspector.rs`, non-cancellable `"Re-Pick…"` in `sketch_inspector`, missing `Reset`/`(preset)` hints in `tool_tab`, non-wrapping tabs in `operation_inspector`, and missing `ScrollArea` `id_salt`s.
- **Live Search (`M115`, `92fcdfc`):** Added `widgets::search_input` live filtering with `"N / M"` active match counts, empty-match `"Clear filter"`, and preserved original-index selection across Tool Library, Machine Manager, and Post Profile Inspector.

### 4. Verification Surface Expanded (`180` `chip-gui` Unit Tests, `827` Distinct Tests, `479/479` Parity)
- Phase 30 added **`+23`** headless debug/release `#[test]` functions (`+19` in `M111`, `+1` in `M114`, `+3` in `M115`), bringing `chip-gui` to **`180` lib unit tests**, the workspace to **`662` `#[test]` + `165` BDD scenarios = `827` distinct tests**, and total Rust verification share to **`36.5%`** (`110,467` SLOC including `.feature` specs; **`0.58:1`** verification-to-production ratio).
- All **3 BDD drivers** remain unbroken at **`479/479` (`0` NYS)** (`165/165` in-process, `150/150` CLI, `164/164` GUI).

---

## 4. Prior (`v0.29.1+` / `f899042`) Recommendations — Status Scorecard

| # | `f899042` Recommendation | Status | Exact Before → After Evidence (`f899042 → 92fcdfc`) |
|---:|---|---|---|
| **1** | **Complete Wave-2 `chip-bdd` cleanup on the final two `> 2,500`-LOC harness files** (`gui_domain_mig.rs`, `setups_ext.rs`) | **Deferred to Phase 31** | Phase 30 focused 100% on `chip-gui` component unification; both `chip-bdd` files remain untouched at `3,553` & `2,563` LOC. |
| **2** | **Guard the five `2,050–2,130`-LOC shipped production files against creeping past `2,500`** | **Held (`< 2,500`)** | **0** shipped production files exceed `2,500` LOC. `tool_library/mod.rs` rose `2,110 → 2,305` (`-195` margin) from M115 search + inline tests (`1,275` LOC is inline `mod tests`), while `render_handle.rs` (`2,130`), `envelope.rs` (`2,077`), `commands/tools.rs` (`2,057`), and `commands/sketch.rs` (`2,050`) stayed flat. |
| **3** | **Build the multi-CAD STEP torture & regression corpus on `step_periodic/`** | **Queued for Phase 31** | Modular `step_periodic/` (`7` files, max `803` LOC) remains ready as the foundation for the Phase 31 multi-CAD STEP corpus. |
| **4** | **Parallelize 3-driver `bdd-report` CI & add offscreen `wgpu` viewport golden-frame checks** | **Queued for Phase 31** | `TempWorkspacePool` & modular `driver/cli/` remain ready to shard `479` runs (`1,437` at `CHIP_BDD_SEEDS=3`), now complemented by `180` headless `chip-gui` unit tests. |
| **5** | **Preserve shared-helper & `< 1k`-LOC module discipline to keep `avg_fn_cx ≤ 5.10`** | **Exceeded (`4.98`)** | Phase 30 widget unification drove `avg_fn_cx` from **`5.05 → 4.98`** — breaking below `5.00` for the first time since Milestone 60 (`206` commits ago!). |

---

## 5. New Recommendations & Watch-Items Going Into Phase 31 (`v0.30.0` / `92fcdfc`)

1. **Extract `tool_library/mod.rs` inline `mod tests` (`1,275` LOC) into `tool_library/tests.rs`:**
   - `crates/chip-gui/src/panels/tool_library/mod.rs` is now the #1 shipped file (`2,305` phys LOC, `-195` below the `2,500` ceiling) solely because its inline `#[cfg(test)] mod tests` block occupies lines `1030–2305`. Extracting it to a sibling `tool_library/tests.rs` (matching `operation_inspector/tests.rs`) drops `tool_library/mod.rs` to `~1,030` LOC and restores the max shipped production file to `2,130` LOC (`render_handle.rs`).
2. **Complete Wave-2 `chip-bdd` cleanup on the final two `> 2,500`-LOC harness files:**
   - Only `crates/chip-bdd/src/steps/gui_domain_mig.rs` (`3,553` LOC) and `crates/chip-bdd/src/steps/setups_ext.rs` (`2,563` LOC) remain above `2,500` LOC across the entire repository. Splitting them onto `steps::common` will bring **100% of shipped production and BDD files below `2,500` LOC**.
3. **Lock in Phase 30 WCAG-AA & Unit-Awareness Invariants with a Lightweight CI Lint Guard:**
   - Now that `chip-gui` has `0` Light-theme WCAG `Color32::from_rgb` violations, `0` hardcoded-`mm` modal/manager bugs, and unified `ModalShell` Escape handling across all `17` modals, add a fast CI source-audit test preventing regressions (`Color32::from_rgb` outside theme definitions, raw `.suffix(" mm")` on `DragValue` in `panels/`, or hand-rolled `egui::Window` modals bypassing `ModalShell`).
4. **Build the Multi-CAD STEP Torture & Regression Corpus on `step_periodic/`:**
   - Leverage the decoupled `step_periodic/{placement,edge_trim,periodic_surface,unwrap_chart,unwrap_types,tests}.rs` stack to add compact synthetic + sanitized STEP CI fixtures spanning Alibre, FreeCAD, Fusion 360, SolidWorks, and Onshape quirks (`-X` placements, closed B-spline seams, non-planar periodic bores/cutouts, sliver faces, multi-body assemblies).
5. **Parallelize 3-Driver `bdd-report` CI & Pair Offscreen `wgpu` Golden Frames with the `180`-Test GUI Suite:**
   - Use shared `TempWorkspacePool` and modular `driver/cli/` to parallelize independent `CliDriver` & `GuiDriver` scenarios (`479` executions; `1,437` under `CHIP_BDD_SEEDS=3`), and add lightweight offscreen `wgpu` golden-frame checks alongside the expanded `180`-test headless `egui` unit suite while holding `avg_fn_cx < 5.00`.
