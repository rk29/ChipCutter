[Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Phase 43 — Behavior-Test-Only Line & Branch Coverage Reporting & Progression Integration (Completed — p43-m1–p43-m4)

Delivers deterministic, script-driven **line and branch code coverage** measured **exclusively from ChipCutter's behavior test suite** (`chip-bdd` via `bdd-report`), broken down per test backend (`in-process`, `cli`, `gui`) alongside a **deduplicated combined result** that mathematically never double-counts code exercised by multiple backends. Persists verified coverage snapshots and release history in a privacy-safe monotonic JSON ledger (`docs/bdd-coverage.json`), integrates interactive Canvas 2D coverage charts, overlap proofs, and a sortable 20-crate breakdown directly into `docs/progression.html`, and adds a reproducible `bdd-coverage` CI job—all with **zero LLM interpretation of coverage results**, **zero new Rust crate dependencies**, and **zero modifications to existing `.feature` files**.

---

## Scheduled Capability

1. **Behavior-Test-Only Line & Branch Coverage Engine & Progression Dashboard (`p43-m1`–`p43-m4`):** Build an automated, single-command coverage pipeline (`scripts/bdd_coverage.py`) backed by LLVM source-based instrumentation (`-C instrument-coverage -Z coverage-options=branch`) and a dedicated `[profile.bdd-coverage]` Cargo profile that runs `bdd-report` sequentially across all three behavior test backends (`in-process`, `cli`, `gui`), merges profiles via `llvm-profdata merge -sparse` so combined line and branch coverage is an exact deduplicated set union across backends, computes per-backend unique vs. shared overlap counts, commits results to a monotonic ledger (`docs/bdd-coverage.json`), and renders headline KPIs, interactive Canvas 2D charts, and a 20-crate breakdown table directly inside `docs/progression.html`.

---

## Architectural Invariants & Design Decisions

- **100% Behavior-Test-Only Execution (`bdd-report`, `cfg(test) = false`):**
  - All three `chip-bdd` drivers (`InProcessDriver`, `CliDriver` calling `chip_cli::run_from_args(...)`, and `GuiDriver` driving `ChipCutterApp::new_headless(...)` with `WGPU_BACKEND=vulkan`) execute 100% in-process inside the single `bdd-report` binary with **zero** child subprocess spawns.
  - Compiling and running `crates/chip-bdd/src/bin/bdd_report.rs` links all `20` other workspace library crates directly with `cfg(test) = false`—guaranteeing that zero `#[cfg(test)]` unit tests, zero `crates/*/tests/` integration tests, zero `examples/`, zero `benches/`, and zero of the `4` meta-audit tests in `behavior_scenarios.rs` execute or pollute coverage measurements.
  - Because `bdd-report` executes all `240` scenarios sequentially within each backend run, headless Lavapipe (`WGPU_BACKEND=vulkan`) avoids multi-thread contention natively while preserving deterministic execution.
- **LLVM Source-Based Line + Branch Instrumentation & `llvm-tools` Prerequisite:**
  - Both `rustc 1.100.1` (`stable`, LLVM `23.1.5`) and `rustc 1.102.0-nightly` (`nightly`, LLVM `23.1.7`) ship `libprofiler_builtins` and support `-C instrument-coverage -Z coverage-options=branch`.
  - Default execution uses the workspace `stable` toolchain with `RUSTC_BOOTSTRAP=1` for exact CI and `Cargo.lock` parity, with an explicit `--toolchain nightly` option that enables `-Z coverage-options=branch` natively without `RUSTC_BOOTSTRAP`.
  - **Environment Prerequisite:** `rustup component add llvm-tools` is required (locally and in CI) so `scripts/bdd_coverage.py` resolves version-matched `llvm-profdata` and `llvm-cov` directly from `$(rustc --print sysroot)/lib/rustlib/<host>/bin/` (matching LLVM `23.x`). System `apt` LLVM binaries (e.g., LLVM `22`) must **never** be mixed with `rustc`'s LLVM `23.x` profraw format.
- **Dedicated Cargo Profile (`[profile.bdd-coverage]`) & Build Cache Isolation:**
  - Root `Cargo.toml`'s `[profile.release]` sets `strip = "symbols"` and `lto = "thin"`, which breaks or degrades `llvm-cov` mapping extraction.
  - Add `[profile.bdd-coverage]` in `Cargo.toml`: `inherits = "release"`, `opt-level = 1`, `lto = false`, `strip = "none"`, `debug = true`, `debug-assertions = false`, `codegen-units = 16`—delivering fast runtime for Tri-Dexel/CAM/GUI scenarios, full DWARF/covmap preservation, and zero `debug_assert!` branch noise.
  - Isolate instrumented build outputs in a dedicated `CARGO_TARGET_DIR` (default `target/bdd-coverage` or `<target-dir>/bdd-coverage`, overridable via `--target-dir`) so normal developer/agent target caches (e.g., `/workspace/cargo-target-cache`) are never invalidated or thrashed.
- **Exact Zero-Double-Counting Combined Merge & Deterministic Set-Union Proofs:**
  - `scripts/bdd_coverage.py` executes the single instrumented `bdd-report` binary three times with isolated `LLVM_PROFILE_FILE="<work>/raw/<driver>/prof-%p-%m.profraw"` (`--driver in-process`, `--driver cli`, and `WGPU_BACKEND=vulkan ... --driver gui`, each with `--fail-on-unsupported --fail-on-ignored`).
  - Raw profiles are merged per driver (`llvm-profdata merge -sparse raw/<driver>/*.profraw -o <driver>.profdata`) and then combined (`llvm-profdata merge -sparse in-process.profdata cli.profdata gui.profdata -o combined.profdata`).
  - Because `llvm-profdata merge` sums execution counters per `(function_name, structural_hash)` **before** `llvm-cov export` evaluates `count > 0` per executable line and per branch arm, any line or branch covered by 1, 2, or 3 backends is counted **exactly once** in `combined`.
  - `scripts/bdd_coverage.py` exports full per-file JSON via `llvm-cov export` for all four profiles (`in-process`, `cli`, `gui`, `combined`), filters strictly to workspace `crates/` (excluding `crates/chip-bdd/`, `tests/`, `examples/`, `benches/`, `build.rs`, Cargo registry sources, and Rust stdlib), and **mathematically asserts** in Python:
    1. Exact per-file and aggregate set-union equality: `covered(combined) == covered(in-process) ∪ covered(cli) ∪ covered(gui)` for **both** lines and branches.
    2. Bounds invariant: `max(in_process, cli, gui) <= combined <= in_process + cli + gui` for every crate and aggregate scope.
    3. Exact unique vs. shared overlap partition (`only_in_process + only_cli + only_gui + shared_2 + shared_all_3 == total_covered`, and `total_covered + uncovered == total_count`) for **both** lines and branches—computed 100% deterministically in code with zero LLM post-processing.
- **Transparent Crate Scope Classification (`Core Production 18` vs. `All Libraries 20`):**
  - **Core Production Crates (`18` — primary headline metric):** `chip-math`, `chip-mesh-io`, `chip-bvh`, `chip-geom2d`, `chip-cad`, `chip-sketch`, `chip-tools`, `chip-machines`, `chip-cl`, `chip-stock`, `chip-cam`, `chip-sim`, `chip-post`, `chip-gcode`, `chip-project`, `chip-mcp`, `chip-cli` (lib), `chip-gui` (lib).
  - **Built-In Samples & Fixtures (`2`):** `chip-demos`, `chip-fixtures`.
  - Both `Core Production (18 crates)` and `All Workspace Libraries (20 crates)` aggregates plus a complete 20-crate breakdown table are persisted in `docs/bdd-coverage.json` and switchable in `docs/progression.html`. Thin binary-only launcher wrappers not linked by `bdd-report` (`crates/chip-cli/src/main.rs` [10 LOC], `crates/chip-gui/src/main.rs`, `crates/chip-gui/src/linux_gsettings.rs`) are documented transparently in the methodology footer.
- **Zero `.feature` Changes (`behavior/RULES.md` Rules 5–7) & Zero New Dependencies:**
  - Following prior tooling/telemetry milestones (`p39-m1`, `p39-m3`, `p40-m1`), all `83` `.feature` files (`240` Active scenarios, `0` `@ignore`, `0` `@disabled`) remain completely untouched—no developer/CI persona or LLVM coverage jargon is added to `behavior/*.feature`.
  - All coverage aggregation, deduplication math, ledger schema validation, and dashboard integration are verified deterministically via Python `unittest` suites (`scripts/tests/test_bdd_coverage.py` and `scripts/tests/test_progression_templates.py`, including negative tests that explicitly reject double-counted metrics) plus live `scripts/bdd_coverage.py` runs.
  - Zero new Rust crate dependencies (`cargo deny check` remains green) and zero external JavaScript/CSS CDN dependencies in `docs/progression.html` (vanilla HTML5 Canvas 2D + existing dark CSS custom properties only; Python standard library only in `scripts/`).

---

## Quantitative Baseline & Verified Outcomes

| Metric | Verified Post-Phase 42 Baseline (`v0.42.0`) | Verified Phase 43 Outcome (`p43-m4`) |
|---|---|---|
| Workspace crates | `21` (`20` non-BDD libs + `chip-bdd`) | **`21`** (`0` new crates, `0` new Rust dependencies) |
| Feature files / Active BDD scenarios | `83` files / `240` Active (`0` `@ignore`, `0` `@disabled`) | **`83` files / `240` Active** (`0` `.feature` files modified under Rule 5) |
| 3-driver parity (`InProcess` / `CLI` / `GUI`) | `687/687` (`240` / `208` / `239`, `0` NYS) | **`687/687`** (`100%` passing, `0` NYS, `0` `@ignore`) |
| Behavior-test-only line & branch coverage (`Core 18`) | None | **`51.64%` lines** (`93,053 / 180,181`) / **`40.05%` branches** (`15,210 / 37,982`) — `in-process` `46.37%`/`36.53%`, `cli` `39.75%`/`33.02%`, `gui` `47.93%`/`37.42%` |
| Behavior-test-only line & branch coverage (`All 20`) | None | **`49.88%` lines** (`94,646 / 189,729`) / **`39.14%` branches** (`15,319 / 39,140`) — `in-process` `44.88%`/`35.72%`, `cli` `38.29%`/`32.25%`, `gui` `46.36%`/`36.59%` |
| Committed ledger & set-union proof (`docs/bdd-coverage.json`) | None | **`schema_version = 1` committed & 100% verified** (`set_union_exact_lines`, `set_union_exact_branches`, `bounds_verified`, `overlap_partition_verified` all `true`; `0` double-counting) |
| Progression dashboard (`docs/progression.html`) | Behavioral scenario coverage only | **Live BDD Code Coverage (Line & Branch)** panel: KPI strip, `Core (18)` / `All (20)` scope toggle, 3-view Canvas 2D chart, & sortable 20-crate breakdown |
| Python test suite (`scripts/tests/`) | `12` tests (`test_progression_templates.py`) | **`51` deterministic unit & negative tests** (`test_bdd_coverage.py`, `test_progression_coverage.py`, `test_progression_templates.py`, including double-count rejection) |
| CI coverage automation (`.github/workflows/ci.yml`) | None | **Reproducible `bdd-coverage` job** (`push` on `main` + `workflow_dispatch`, `llvm-tools` + `mesa-vulkan-drivers`, `$GITHUB_STEP_SUMMARY`, JSON/Markdown/HTML artifact upload) |

---

### Milestone p43-m1 — Behavior-Test-Only Coverage Collection Engine & Deduplication Verifier ([`001-coverage-collection-engine.md`](001-coverage-collection-engine.md))
- **Dedicated Cargo Profile (`Cargo.toml`):** Add `[profile.bdd-coverage]` (`inherits = "release"`, `opt-level = 1`, `lto = false`, `strip = "none"`, `debug = true`, `debug-assertions = false`, `codegen-units = 16`) so LLVM coverage maps and DWARF metadata survive cleanly without `debug_assert!` branch noise or cache thrashing.
- **Deterministic Coverage Runner (`scripts/bdd_coverage.py`):** Discover version-matched `llvm-profdata` and `llvm-cov` from `rustc --print sysroot`, build `bdd-report` once in an isolated target directory with `-C instrument-coverage -Z coverage-options=branch` (`RUSTC_BOOTSTRAP=1` default or `--toolchain nightly`), run `in-process`, `cli`, and `gui` (`WGPU_BACKEND=vulkan`) sequentially into isolated `.profraw` directories, merge per-driver and deduplicated `combined.profdata` via `llvm-profdata merge -sparse`, parse full `llvm-cov export` JSON (lines + branches), filter to the `20` workspace library crates (`core_18` + `samples_fixtures_2`), prove exact set-union deduplication and unique/shared overlap invariants in code, and emit `docs/bdd-coverage.json` (`schema_version = 1`), Markdown summaries, and optional `llvm-cov show --format=html` drill-down reports.
- **Python Unit & Negative Test Suite (`scripts/tests/test_bdd_coverage.py`):** Exercise synthetic multi-backend `llvm-cov export` payloads covering partial/full overlap, branch arm merging, path/crate filtering, ledger monotonic upsert semantics, and explicit negative tests rejecting double-counted totals or violated set-union invariants.

### Milestone p43-m2 — Progression Telemetry & Interactive Coverage Dashboard (`docs/progression.html`) ([`002-progression-coverage-dashboard.md`](002-progression-coverage-dashboard.md))
- **Progression Extractor Integration (`scripts/update_progression.py`):** Add `--coverage-ledger <path>` (default `docs/bdd-coverage.json`) and `--check-coverage-ledger` (validating schema version, required fields, crate classification, and non-double-counting math offline without running LLVM), embed `DATA.bdd_code_coverage`, preserve zero-mutation guarantees in check/summary modes, and extend `fmt_ms_id` (`172..175` -> `p43-m1..p43-m4`).
- **Interactive Dashboard Section (`docs/progression.html`):** Add a zero-dependency **BDD Code Coverage (Line & Branch)** card matching existing dark CSS custom properties and vanilla HTML5 Canvas 2D styling—with headline KPI cards (Combined Line %, Combined Branch %, per-backend chips with unique-hit badges), `Core Production (18)` vs. `All Libraries (20)` scope toggle, 3-mode Canvas 2D chart (**Backend vs. Deduplicated Combined**, **Unique vs. Shared Coverage Overlap**, and **Release History Trend**), sortable 20-crate breakdown table with inline percentage bars, methodology footer, and synchronized `fmtMs` range mapping.
- **Dashboard & Ledger Parity Tests (`scripts/tests/test_progression_templates.py`):** Add deterministic tests verifying `DATA.bdd_code_coverage` embedding, `--check-coverage-ledger` pass/fail behavior (including double-counting rejection), graceful fallback when the ledger is absent, and `fmt_ms_id` Phase 43 mappings.

### Milestone p43-m3 — Live 3-Backend Coverage Baseline, Audit, & Reproducible CI Workflow ([`003-live-baseline-and-ci.md`](003-live-baseline-and-ci.md))
- **Live Full-Suite Execution & Committed Baseline (`docs/bdd-coverage.json`, `docs/progression.html`):** Install `rustup component add llvm-tools`, execute `python3 scripts/bdd_coverage.py --update-ledger` live across all `240` Active BDD scenarios on `in-process`, `cli`, and `gui` (`WGPU_BACKEND=vulkan`), audit real per-file/per-crate set-union invariants and unique vs. shared overlap across all `20` library crates, and regenerate `docs/progression.html` via `scripts/update_progression.py --update-html --no-ledger-refresh` so the live interactive dashboard displays verified ChipCutter coverage data.
- **Reproducible CI Coverage Job (`.github/workflows/ci.yml`):** Add a dedicated `bdd-coverage` job triggered on `push` to `main` and `workflow_dispatch` (keeping PR CI turnaround fast) with `dtolnay/rust-toolchain` (`components: llvm-tools`), `libgtk-3-dev`, `pkg-config`, and `mesa-vulkan-drivers`, running `scripts/bdd_coverage.py`, publishing the Markdown summary to `$GITHUB_STEP_SUMMARY`, verifying `--check-coverage-ledger`, and uploading JSON + HTML coverage artifacts.

### Milestone p43-m4 — Specification Sync, Documentation, & Phase 43 Release Gate ([`004-spec-sync-and-release-gate.md`](004-spec-sync-and-release-gate.md))
- **Documentation & Spec Synchronization:** Sync `specs/10-roadmap.md`, `specs/12-behavior-testing.md`, `AGENTS.md`, `DEVELOPMENT.md`, `docs/progression-analysis.md`, and `plans/p043-bdd-line-branch-coverage/000-overview.md` with the shipped coverage workflow, `llvm-tools` setup instructions, baseline metrics, and CI integration.
- **Full `AGENTS.md` §4 Release Gate:** Pass `cargo fmt`, `cargo clippy` (default + `flatpak-portal`), `cargo deny check` (default + `flatpak-portal`), workspace tests, 3-driver `bdd-report --driver all --fail-on-unsupported --fail-on-ignored`, full Python `scripts/tests` suite, `update_progression.py --check-step-stats-parity --check-coverage-ledger`, link integrity audit, zero `.feature` diffs, and zero backlog-number references.

---

## Phase Exit Criteria

- [x] `[profile.bdd-coverage]` in `Cargo.toml` and `scripts/bdd_coverage.py` build `bdd-report` once in an isolated target directory and collect behavior-test-only line and branch coverage for `in-process`, `cli`, `gui`, and deduplicated `combined` using sysroot-matched `llvm-profdata` and `llvm-cov`.
- [x] Exact set-union deduplication (`covered(combined) == covered(in-process) ∪ covered(cli) ∪ covered(gui)`) and overlap partitions (`only_in_process + only_cli + only_gui + shared_2 + shared_all_3 == total_covered`) are mechanically verified for **both** lines and branches across all `20` library crates, backed by positive and negative Python unit tests (`scripts/tests/test_bdd_coverage.py`).
- [x] `docs/bdd-coverage.json` (`schema_version = 1`) commits ChipCutter's live verified 3-backend baseline (`core_18` + `all_20` + 20-crate breakdown + monotonic `history`), and `scripts/update_progression.py --check-coverage-ledger` validates schema and deduplication math offline with zero working-tree mutations.
- [x] `docs/progression.html` renders the interactive zero-dependency **BDD Code Coverage (Line & Branch)** dashboard (KPI cards, `Core (18)` / `All (20)` toggle, 3-view Canvas 2D chart, sortable 20-crate table, and methodology footer) from `DATA.bdd_code_coverage`.
- [x] `.github/workflows/ci.yml` includes the reproducible `bdd-coverage` job (`push` on `main` + `workflow_dispatch`) with `llvm-tools` and `mesa-vulkan-drivers` publishing coverage summaries and artifacts.
- [x] Zero `.feature` files are modified (`83` files, `240` Active scenarios, `687/687` 3-driver parity, `0` `@ignore`, `0` `@disabled`, `0` NYS), zero new Rust crate dependencies are added, all specs/docs are synchronized with valid relative links, and the full `AGENTS.md` §4 release gate passes cleanly.
