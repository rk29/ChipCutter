# Milestone p45-m8 Implementation Plan — Wave 3 Convergence: Live 4-Backend LLVM `20/20 >= 80%` Proof, BDD Honesty Audit, Spec Sync, & Phase 45 Release Gate

## Goal

Execute the live 4-backend LLVM line & branch coverage capture (`in-process`, `cli`, `gui`, `mcp`) via `scripts/bdd_coverage.py --update-ledger`, prove mathematically that **all `20 / 20` non-BDD workspace crates achieve `>= 80.0%` combined behavior-test-only line coverage** with exact `schema_version = 2` weighted inclusion-exclusion deduplication (`0` double-counting)—running a strictly honest remediation pass first if any crate lands marginally below `80.0%`—verify the full **BDD Honesty Audit** confirming all `27 / 27` stretched-step cleanup items (`H1`–`H13`, `M1`–`M9`, `L1`–`L5`) are closed permanently, refresh `docs/bdd-coverage.json`, `docs/progression.html`, and `docs/progression-analysis.md`, synchronize `specs/10-roadmap.md`, `specs/12-behavior-testing.md`, and `plans/p045-honest-bdd-80-coverage/000-overview.md`, and pass the complete `AGENTS.md` §4 verification and release gate with **`0` `@ignore`**, **`0` `@disabled`**, and **`0` `Not Yet Supported`** across all `4` drivers (`CHIP_BDD_SEEDS=3`).

---

## Scope & Ownership

- **Branch / Worktree:** `phase-45-m8` / `../ChipCutter-wt-p45-m8`
- **Hard Coverage Floor (`v0.44.0` → `v0.45.0`):**

| Scope & Metric | Verified `v0.44.0` Baseline | Phase 45 Hard Floor (`p45-m8`) |
|---|---:|---:|
| **Workspace Crates `>= 80.0%` Combined Lines** | `9 / 20` crates | **`20 / 20` crates** *(every single non-BDD crate `>= 80.0%`, zero exceptions)* |
| **`chip-gui` Combined Lines** | `63.53%` (`38,248 / 60,209`) | **`>= 80.0%`** *(target `>= 80.5%`)* |
| **10 Previously `< 80%` Non-GUI Crates** (`chip-mesh-io`, `chip-cad`, `chip-cli`, `chip-math`, `chip-gcode`, `chip-project`, `chip-mcp`, `chip-sketch`, `chip-stock`, `chip-cam`) | `63.83%`–`79.53%` | **Every crate `>= 80.0%`** |
| **9 Already `>= 80%` Crates** (`chip-machines`, `chip-fixtures`, `chip-demos`, `chip-geom2d`, `chip-sim`, `chip-bvh`, `chip-cl`, `chip-post`, `chip-tools`) | `80.43%`–`97.05%` | **All 9 remain `>= 80.0%`** *(no post-cleanup regression)* |
| **Core (18) Combined Lines / Branches** | `73.09%` / `53.35%` | **`>= 82.0%` lines** / **`>= 60.0%` branches** |
| **All (20) Combined Lines / Branches** | `74.15%` / `53.62%` | **`>= 82.5%` lines** / **`>= 60.0%` branches** |
| **4-Backend Mathematical Deduplication (`schema_version = 2`)** | `5/5` proofs `true` | **`5/5` proofs `true`** (`0` double-counting; `v0.43.0` + `v0.44.0` history preserved) |

- **Files Owned:**
  - **Live Coverage Ledger & Progression Dashboard:**
    - `docs/bdd-coverage.json` — live 4-backend `schema_version = 2` snapshot (`in-process`, `cli`, `gui`, `mcp` + deduplicated combined union), monotonically preserving `v0.43.0` and `v0.44.0` history entries with zero local paths.
    - `scripts/update_progression.py` — update milestone ID formatter (`fmt_ms_id` for `183..190` → `p45-m1..p45-m8`) and Phase 45 milestone summary entries when cutting the release.
    - `docs/progression.html` — update `fmtMs` (`183..190` → `p45-m1..p45-m8`) and regenerate via `python3 scripts/update_progression.py --update-html --no-ledger-refresh` (or full `--update-html` on release `v0.45.0`).
    - `docs/progression-analysis.md` — add the Phase 45 analysis section documenting the honest BDD cleanup (`27/27` items), `9/20 → 20/20` crates `>= 80%` milestone, per-crate gains (`chip-gui` Levers A/B/C + 10 non-GUI crates), and 4-backend overlap breakdown.
  - **Final Ratchet of Static Honesty Guards:**
    - `crates/chip-bdd/tests/honesty_guards.rs` — lock the final post-Wave-2 ceilings (confirming `deep_coverage.rs` absent, `0` unasserted `let _ =` sweeps in `crates/chip-bdd/src/steps/`, `0` Rule 7 `app.project_mut()` / `app.global_tools_mut()` / `app.prefs_mut()` mutations in `steps/gui/`, `0` hand-rolled driver switches, `0` direct `generate_project_blocking`, and final minimized `try_*` count).
  - **Specification & Plan Synchronization Matrix:**

| Spec / Doc File | Required Phase 45 Updates |
|---|---|
| `specs/10-roadmap.md` | Update the Phase 45 entry from `(Planned — p45-m1–p45-m8)` to `(Completed — p45-m1–p45-m8)` with a concise 2–3 sentence verified summary recording `27/27` stretched-step cleanup items closed, `109` `.feature` files / verified Active scenario count (`0` `@ignore`, `0` NYS across 4 drivers), and verified `20/20` crates `>= 80%` (`Core 18` / `All 20` line & branch coverage). |
| `specs/12-behavior-testing.md` | Update the BDD catalog scoreboard (`109` `.feature` files, verified Active scenarios, `0` `@ignore`, `0` `@disabled`, `0` NYS, per-driver counts, template-aware step-stats reuse), document the `13` new Phase 45 `.feature` files, document the Phase 45 BDD Honesty Guardrails (`honesty_guards.rs`, anti-pattern bans, and User-Approved Rule 5 cleanup), and update the verified 4-backend LLVM coverage table (`20/20 >= 80%`). |
| `plans/p045-honest-bdd-80-coverage/000-overview.md` | Mark status `(Completed — p45-m1–p45-m8)`, populate verified post-Phase-45 coverage & scoreboard figures from `docs/bdd-coverage.json` and `bdd-report`, and check off all Phase Exit Criteria. |

  - **Targeted Honest Remediation (only if live capture reveals a crate `< 80.0%`):**
    - Add strictly honest, single-behavior scenarios/steps under the appropriate Phase 45 `.feature` file (never violating any Phase 45 honesty guardrail, never adding `let _ =` sweeps, never adding unit-test coverage to game BDD metrics, and never touching non-inventory `.feature` files).
- **New Dependencies:** None (`0` new crates).
- **Invariants Preserved:**
  - **Zero Double-Counting & Exact Set-Union Deduplication:** `scripts/bdd_coverage.py --check-invariants --ledger docs/bdd-coverage.json` passes `100%` (`set_union_exact_lines`, `set_union_exact_branches`, `bounds_verified`, `overlap_partition_verified`, weighted inclusion-exclusion).
  - **Strict Honesty Audit Purity:** Zero stretched-step padding, zero `deep_coverage.rs`, zero Rule 7 shortcuts, zero driver bypasses, zero unapproved `.feature` edits outside the User-Approved Cleanup Inventory.
  - **Zero `@ignore` / Zero `@disabled` / Zero NYS Across 4 Drivers:** `bdd-report --driver all --fail-on-unsupported --fail-on-ignored` passes `100%` over `CHIP_BDD_SEEDS=3`.
  - **Modularity & Link Integrity:** Every touched/new `.rs` and `.py` file stays `<= 2,500` LOC, zero `Backlog X.Y` item number references exist anywhere, and every relative Markdown link resolves cleanly.

---

## Proposed Changes

### 1. Live 4-Backend LLVM Coverage Capture & `20/20 >= 80.0%` Gate

- Verify version-matched `llvm-tools` is installed (`rustup component add llvm-tools`) and execute the live 4-backend capture:
  ```bash
  python3 scripts/bdd_coverage.py \
    --target-dir /workspace/cargo-target-cache/bdd-coverage \
    --update-ledger \
    --print-summary
  ```
- Inspect the live 20-crate JSON breakdown in `docs/bdd-coverage.json` and verify:
  1. Every single one of the `20` non-BDD crates has `combined.lines.percent >= 80.0` (zero crates below `80.0%`).
  2. `Core (18)` combined line coverage `>= 82.0%` and `All (20)` combined line coverage `>= 82.5%`.
  3. `python3 scripts/bdd_coverage.py --check-invariants --ledger docs/bdd-coverage.json` exits `0`, confirming exact 4-backend deduplication (`0` double-counting), monotonic retention of `v0.43.0` and `v0.44.0` in `history[]`, and zero absolute local paths (`/workspace`, `/home`, `C:\`).
  4. **Honest Remediation Loop (if any crate lands `< 80.0%`):** Inspect the top uncovered user-facing functions in that crate from the live `llvm-cov` export, add a focused, literal, asserted behavioral scenario inside the corresponding Phase 45 `.feature` file (respecting `honesty_guards.rs` and `behavior/RULES.md` Rules 1–9), and re-run `scripts/bdd_coverage.py --update-ledger` until `20 / 20` crates clear `80.0%`.

### 2. Mechanical BDD Honesty Audit (`27 / 27` Cleanup Items Verified Closed)

Verify every item on the Phase 45 BDD Honesty Audit Checklist mechanically and via code review:
1. **`deep_coverage.rs` Deleted (`H1`):** Confirm `crates/chip-bdd/src/steps/gui/inspectors_modals/deep_coverage.rs` does not exist and zero references to `deep_coverage` remain anywhere in `crates/chip-bdd/`.
2. **Zero Unasserted `let _ = ...` Sweeps in `steps/` (`H1`, `H3`, `H7`, `H8`):** Audit `grep -rn "let _ =" crates/chip-bdd/src/steps/` confirming zero unasserted API/JSON-RPC/envelope/import loops remain (only legitimate explicit drop/cleanup lines such as temp-dir cleanup if any, with zero discarded domain calls).
3. **Zero Rule 7 Direct State Bypasses in GUI Steps (`H2`, `M5`, `L2`, `H6`):** Audit `grep -rn "project_mut\|global_tools_mut\|prefs_mut\|show_passes_tab\|linking_tab_visibility\|new_headless(" crates/chip-bdd/src/steps/` confirming zero direct Rust state mutations simulating user widget actions, zero fake `0`-frame `new_headless_app()` GUI parity in `cli_full_parity/`, and zero mutating `Then` steps (`L2`).
4. **Zero `world.driver` Bypasses (`H3`, `H6`, `H10`, `M3`, `M6`, `L4`):** Audit `crates/chip-bdd/src/steps/` confirming zero `McpServer::new(HeadlessMcpBackend)` bypasses outside `DriverKind::Mcp`, zero direct `generate_project_blocking(` calls, zero hand-rolled 4-way `match world.driver_kind` dispatch blocks, and zero internal `chip_cli::docgen` calls (`H4`) or hidden `sketch` CLI blocks (`H5`).
5. **All `27 / 27` Traceability Items Verified (`H1`–`H13`, `M1`–`M9`, `L1`–`L5`):** Walk the `000-overview.md` 27-item matrix row by row and confirm `cargo test --locked -p chip-bdd --test honesty_guards` passes with final ratcheted ceilings locked in.
6. **Rule 5 `.feature` Diff Audit:** Confirm `git diff <phase-45-base>..HEAD -- behavior/` modifies **only** the `13` newly added Phase 45 `.feature` files plus the explicitly User-Approved Cleanup Inventory listed in `000-overview.md` (zero edits to unrelated pre-existing `.feature` files, zero dropped behaviors).

### 3. Progression Dashboard, Spec Sync, & Release `v0.45.0` Sequence

- Update `scripts/update_progression.py` (`fmt_ms_id` for `183..190` → `p45-m1..p45-m8`) and `docs/progression.html` (`fmtMs` for `183..190` → `p45-m1..p45-m8`).
- Run `python3 scripts/update_progression.py --check-step-stats-parity --check-coverage-ledger` and `python3 scripts/update_progression.py --update-html --no-ledger-refresh`.
- Update `docs/progression-analysis.md`, `specs/10-roadmap.md`, `specs/12-behavior-testing.md`, and `plans/p045-honest-bdd-80-coverage/000-overview.md` with strictly verified live metrics.
- **When cutting release `v0.45.0` (only when explicitly requested by the user, after tagging `v0.45.0` and before pushing `main` and the tag, per `AGENTS.md` §1 & §4):**
  1. Synchronize version metadata (`Cargo.toml`, `crates/chip-bdd/Cargo.toml`, `Cargo.lock`, `docs/index.html`, `docs/cli-reference.{md,html}`, golden G-code header comments in `crates/chip-cli/tests/golden/`, and `packaging/flatpak/io.github.rk29.ChipCutter.metainfo.xml`) and create annotated tag `v0.45.0`.
  2. Re-run `python3 scripts/bdd_coverage.py --target-dir /workspace/cargo-target-cache/bdd-coverage --update-ledger --print-summary` so `docs/bdd-coverage.json` records the tagged `v0.45.0` snapshot cleanly in `history[]`.
  3. Run `python3 scripts/bdd_coverage.py --check-invariants --ledger docs/bdd-coverage.json`, `python3 scripts/update_progression.py --check-step-stats-parity --check-coverage-ledger`, and `python3 scripts/update_progression.py --update-html` (monotonically refreshing `docs/token-usage.json` and `docs/progression.html`).
  4. Finalize `docs/progression-analysis.md`, re-run `python3 -m unittest discover -s scripts/tests -p 'test_*.py' -v`, and commit the refreshed coverage/progression artifacts (staging explicit paths only) before pushing `main` and `v0.45.0`.

---

## BDD Scenarios Planned

- **Zero `@ignore` Verification Gate:**
  - All **`109` `.feature` files** (`96` pre-existing with User-Approved Rule 5 cleanups + `13` new Phase 45 `.feature` files totaling `+72` new scenarios across `p45-m2`–`p45-m7`) pass `100%` across all `4` drivers (`in-process`, `cli`, `gui`, `mcp`) over `CHIP_BDD_SEEDS=3`.
- **Hard Gate:** `WGPU_BACKEND=vulkan CHIP_BDD_SEEDS=3 cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported --fail-on-ignored` must exit `0` (**`0` `@ignore`**, **`0` `@disabled`**, **`0` `Not Yet Supported`**) before Phase 45 is marked complete or released.

---

## Verification Plan

Run the complete `AGENTS.md` §4 verification and Phase 45 honesty/coverage release gate:

1. **Formatting, Clippy, & Dependency Licenses:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
   - `cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings`
   - `cargo deny check`
   - `cargo deny --no-default-features --features chip-gui/flatpak-portal check`
2. **Full Workspace & Parity Test Suites:**
   - `WGPU_BACKEND=vulkan cargo test --locked --workspace`
   - `cargo test --locked -p chip-cli --test cli_docs_parity --test cli_skill_parity`
   - `WGPU_BACKEND=vulkan cargo test --locked -p chip-gui --test docs_samples_parity --test ui_hygiene_guards --test workspace_polish --test gui_mcp_e2e`
   - `cargo test --locked -p chip-bdd --test honesty_guards --test behavior_scenarios`
3. **All 4 BDD Drivers + Multi-Seed Parity, Zero-`@ignore`, & Step-Stats Gates:**
   - `CHIP_BDD_DRIVER=in-process WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=cli WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=gui WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=mcp WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd`
   - `WGPU_BACKEND=vulkan CHIP_BDD_SEEDS=3 cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported --fail-on-ignored`
   - `cargo run --locked -p chip-bdd --bin bdd-report -- --step-stats`
4. **Live 4-Backend LLVM Coverage (`20/20 >= 80.0%`), Invariant Proofs, & Python Telemetry Suite:**
   - `python3 scripts/bdd_coverage.py --target-dir /workspace/cargo-target-cache/bdd-coverage --update-ledger --print-summary`
   - `python3 scripts/bdd_coverage.py --check-invariants --ledger docs/bdd-coverage.json`
   - Verify programmatically that `all(c["combined"]["lines"]["percent"] >= 80.0 for c in ledger["latest"]["crates"].values())` across all `20` workspace crates.
   - `python3 scripts/update_progression.py --check-step-stats-parity --check-coverage-ledger`
   - `python3 scripts/update_progression.py --print-summary`
   - `python3 -m unittest discover -s scripts/tests -p 'test_*.py' -v`
5. **BDD Honesty, Rule 5, Link Integrity, & Modularity Audits:**
   - Confirm `crates/chip-bdd/src/steps/gui/inspectors_modals/deep_coverage.rs` does not exist (`H1`).
   - Confirm zero unasserted `let _ =` sweeps, zero Rule 7 `app.project_mut()` / `app.global_tools_mut()` / `app.prefs_mut()` mutations, zero `generate_project_blocking` calls, and zero hand-rolled 4-way `match world.driver_kind` blocks remain in `crates/chip-bdd/src/steps/`.
   - Confirm every new or modified `.rs` and `.py` file stays strictly `<= 2,500` LOC.
   - Confirm relative Markdown links resolve across `specs/*.md`, `plans/p045-honest-bdd-80-coverage/*.md`, `AGENTS.md`, `DEVELOPMENT.md`, `docs/progression-analysis.md`, and `BACKLOG.md`.
   - Confirm zero backlog item number references (`Backlog [0-9]`) exist in `plans/p045-honest-bdd-80-coverage/` or any updated spec/doc (`PLANNING.md` §2.1).
   - Confirm `docs/bdd-coverage.json` contains zero absolute local paths and `git status` shows zero tracked `.profraw`/`.profdata` artifacts.
