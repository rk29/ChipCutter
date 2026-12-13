# Milestone p43-m1 Implementation Plan — Behavior-Test-Only Coverage Collection Engine & Deduplication Verifier

## Goal

Build ChipCutter's deterministic, behavior-test-only **line and branch code coverage** collection engine: add a dedicated `[profile.bdd-coverage]` profile in `Cargo.toml`, implement `scripts/bdd_coverage.py` to compile `bdd-report` once with LLVM source-based line+branch instrumentation and execute all three `chip-bdd` backends (`in-process`, `cli`, `gui`) into isolated `.profraw` profiles, merge per-driver and deduplicated `combined.profdata` via sysroot-matched `llvm-profdata`, parse full `llvm-cov export` JSON to compute exact crate-level and aggregate metrics plus unique-vs.-shared backend overlap counts, verify mathematical non-double-counting invariants in code, persist results in `docs/bdd-coverage.json` (`schema_version = 1`), and verify all parsing, merging, and invariant-rejection logic with a standalone Python `unittest` suite (`scripts/tests/test_bdd_coverage.py`).

---

## Scope & Ownership

- **Branch / Worktree:** `phase-43-m1` / `../ChipCutter-wt-p43-m1`
- **Files:**
  - `Cargo.toml` — add `[profile.bdd-coverage]` directly beneath `[profile.release]` (`inherits = "release"`, `opt-level = 1`, `lto = false`, `strip = "none"`, `debug = true`, `debug-assertions = false`, `codegen-units = 16`)
  - `scripts/bdd_coverage.py` *(NEW)* — standalone Python 3 standard-library CLI tool orchestrating toolchain/sysroot `llvm-tools` discovery, isolated instrumented `bdd-report` build, 3-driver sequential execution, `llvm-profdata merge -sparse`, `llvm-cov export` full per-file line & branch extraction, exact set-union deduplication & overlap verification, `docs/bdd-coverage.json` schema v1 serialization/monotonic ledger updates, Markdown report rendering, and optional `llvm-cov show --format=html` drill-down output
  - `scripts/tests/test_bdd_coverage.py` *(NEW)* — comprehensive Python `unittest` suite exercising `llvm-cov export` line/branch parsing, crate & path filtering, exact set-union deduplication, unique/shared overlap math, monotonic ledger upsert/history ordering, Markdown formatting, and explicit negative tests rejecting double-counted metrics or broken set-union invariants
- **New Dependencies:** None (Python standard library only; zero new Rust crates; requires `rustup component add llvm-tools` at runtime when running live coverage collection).
- **Invariants Preserved:**
  - **Behavior-Test-Only Purity:** Only `crates/chip-bdd/src/bin/bdd_report.rs` is compiled and executed (`cfg(test) = false`), guaranteeing zero `#[cfg(test)]` unit tests, zero `crates/*/tests/` integration tests, zero `examples/`, zero `benches/`, and zero `behavior_scenarios.rs` meta-audit tests execute or contribute counters.
  - **Zero Double-Counting (Mathematically Verified):** `covered(combined) == covered(in-process) ∪ covered(cli) ∪ covered(gui)` per file and in aggregate for **both** lines and branches, and `max(in_process, cli, gui) <= combined <= in_process + cli + gui` for every crate and scope.
  - **Zero Build Cache Thrashing:** Instrumented artifacts write strictly to an isolated target directory (default `<repo>/target/bdd-coverage`, configurable via `--target-dir`), leaving normal `target/` and shared `/workspace/cargo-target-cache` untouched.
  - **Zero Rust Source or `.feature` Edits:** Only the dedicated profile block in root `Cargo.toml` plus Python scripts/tests are touched in `p43-m1`.

---

## Proposed Changes

### 1. Dedicated Coverage Profile (`Cargo.toml`)
- Add `[profile.bdd-coverage]` immediately below `[profile.release]`:
  ```toml
  [profile.bdd-coverage]
  inherits = "release"
  opt-level = 1
  lto = false
  strip = "none"
  debug = true
  debug-assertions = false
  codegen-units = 16
  ```
- Rationale:
  - Avoids `[profile.release]`'s `strip = "symbols"` and `lto = "thin"` (which drop or break `llvm-cov` mapping tables).
  - Keeps Tri-Dexel/CAM/GUI BDD scenarios fast (`opt-level = 1`, `debug-assertions = false`) while eliminating `debug_assert!` branch noise and preserving full DWARF/covmap records (`debug = true`, `strip = "none"`).

### 2. Sysroot LLVM Tooling & Toolchain Resolution (`scripts/bdd_coverage.py`)
- CLI interface:
  - `--toolchain <stable|nightly>` (default `stable`, setting `RUSTC_BOOTSTRAP=1` so `-Z coverage-options=branch` works on the workspace stable toolchain with exact `Cargo.lock` parity; `--toolchain nightly` invokes `cargo +nightly` / `rustc +nightly` natively without `RUSTC_BOOTSTRAP`).
  - `--target-dir <path>` (default `<repo>/target/bdd-coverage`; respects `BDD_COVERAGE_TARGET_DIR` if set).
  - `--work-dir <path>` (default temporary directory cleaned on exit unless `--keep-work-dir` is passed).
  - `--drivers <csv>` (default `in-process,cli,gui`; full ledger updates require all three canonical drivers).
  - `--json-out <path>` (write standalone snapshot JSON).
  - `--update-ledger [path]` (upsert snapshot into monotonic ledger, defaulting to `docs/bdd-coverage.json`).
  - `--markdown-out <path>` (write GFM summary table; also supports `$GITHUB_STEP_SUMMARY` via `--github-summary`).
  - `--html-dir <path>` (optional: invoke `llvm-cov show --format=html --output-dir <path> --show-branches=count` on `combined.profdata` filtered to workspace crates for local/CI line-by-line drill-down).
  - `--from-exports-dir <path>` (offline replay mode: read pre-exported `in-process.json`, `cli.json`, `gui.json`, `combined.json` to run aggregation, deduplication proofs, and ledger generation without invoking Cargo/LLVM).
  - `--check-ledger <path>` (verify an existing `docs/bdd-coverage.json` file's schema and mathematical invariants offline).
- Sysroot discovery:
  - Query `rustc --print sysroot` and `rustc -vV` (`host:` triple) to locate `<sysroot>/lib/rustlib/<host>/bin/llvm-profdata` and `llvm-cov` (`.exe` on Windows).
  - Fail fast with a crisp, actionable remediation message (`rustup component add llvm-tools`) if either binary is missing; never fall back to mismatched system `/usr/bin/llvm-cov`.

### 3. Single Instrumented Build & Isolated 3-Backend Execution
- Build `bdd-report` once:
  - `CARGO_TARGET_DIR=<isolated>`
  - `RUSTFLAGS="-C instrument-coverage -Z coverage-options=branch"` (plus `RUSTC_BOOTSTRAP=1` when `--toolchain stable`)
  - `cargo build --locked --profile bdd-coverage -p chip-bdd --bin bdd-report`
- Resolve the compiled binary path (`<target-dir>/bdd-coverage/bdd-report`) and run it sequentially three times (zero child processes spawned by `bdd-report`):
  1. `in-process`: `LLVM_PROFILE_FILE="<work>/raw/in-process/prof-%p-%m.profraw"` -> `bdd-report --driver in-process --fail-on-unsupported --fail-on-ignored`
  2. `cli`: `LLVM_PROFILE_FILE="<work>/raw/cli/prof-%p-%m.profraw"` -> `bdd-report --driver cli --fail-on-unsupported --fail-on-ignored`
  3. `gui`: `WGPU_BACKEND=vulkan LLVM_PROFILE_FILE="<work>/raw/gui/prof-%p-%m.profraw"` -> `bdd-report --driver gui --fail-on-unsupported --fail-on-ignored`
- Parse each driver's `bdd-report` stdout scoreboard to capture verified scenario counts (`passed`, `applicable`, `total`, `unsupported`, `ignored`) alongside coverage numbers.
- Merge profiles with `llvm-profdata merge -sparse`:
  - `raw/<driver>/*.profraw` -> `<work>/merged/<driver>.profdata` (for each of `in-process`, `cli`, `gui`)
  - `in-process.profdata cli.profdata gui.profdata` -> `<work>/merged/combined.profdata`
- Export full JSON for all four merged profiles via:
  - `llvm-cov export --format=text --instr-profile=<profile>.profdata <bdd-report-bin>`
  - Note: do **not** pass `--summary-only` so per-file `segments` and `branches` arrays are available for exact per-line / per-branch set-union proofs and overlap partitioning.

### 4. Exact Per-File Filtering, Line/Branch Set Extraction, & Deduplication Proofs
- **Workspace Crate Filter & Scope Classification:**
  - Normalize exported `filename` paths relative to repository root.
  - Keep **only** files matching `crates/<crate>/src/**/*.rs` where `<crate>` is one of the `20` non-BDD workspace crates:
    - **`core_18` (`group: "core"`):** `chip-math`, `chip-mesh-io`, `chip-bvh`, `chip-geom2d`, `chip-cad`, `chip-sketch`, `chip-tools`, `chip-machines`, `chip-cl`, `chip-stock`, `chip-cam`, `chip-sim`, `chip-post`, `chip-gcode`, `chip-project`, `chip-mcp`, `chip-cli`, `chip-gui`.
    - **`samples_fixtures_2` (`group: "samples_fixtures"`):** `chip-demos`, `chip-fixtures`.
  - Explicitly exclude `crates/chip-bdd/**`, `**/tests/**`, `**/examples/**`, `**/benches/**`, `**/build.rs`, Cargo registry paths, and Rust stdlib paths.
  - Track excluded binary-only wrapper files (`crates/chip-cli/src/main.rs`, `crates/chip-gui/src/main.rs`, `crates/chip-gui/src/linux_gsettings.rs`) in snapshot metadata (`excluded_binary_wrappers`) for full transparency.
- **Per-File Executable Line & Branch Arm Sets:**
  - From each file's `llvm-cov export` `segments` (matching LLVM's `SourceCoverageData` line-coverage rules: lines belonging to at least one region entry with `has_count=true` and `is_gap_region=false`, covered iff max execution count across executable regions on that line `> 0`) cross-checked against `file["summary"]["lines"]` (`count`, `covered`) so our extracted per-line set matches `llvm-cov`'s authoritative `summary.lines` 100%.
  - From each file's `llvm-cov export` `branches` entries (LLVM 23 branch tuple `[line_start, col_start, line_end, col_end, execution_count, false_execution_count, file_id, expanded_file_id, kind]` — filtering to active branch records matching `file["summary"]["branches"]`): each branch site contributes two directed arms `(site_key, "true")` covered iff `execution_count > 0` and `(site_key, "false")` covered iff `false_execution_count > 0`, cross-checked against `file["summary"]["branches"]` (`count`, `covered`) for 100% agreement with `llvm-cov`.
- **Deterministic Set-Union & Overlap Verification (Hard Assertions):**
  - For every filtered file, every crate, `core_18`, and `all_20`, for **both** lines and branches:
    1. Assert identical denominator across all 4 profiles (`total(in_process) == total(cli) == total(gui) == total(combined)`).
    2. Assert exact union equality: `covered_set(combined) == covered_set(in_process) | covered_set(cli) | covered_set(gui)`.
    3. Assert bounds: `max(len(ip), len(cli), len(gui)) <= len(combined) <= len(ip) + len(cli) + len(gui)`.
    4. Partition `covered_set(combined)` into disjoint buckets:
       - `only_in_process`: covered exclusively by `in-process`
       - `only_cli`: covered exclusively by `cli`
       - `only_gui`: covered exclusively by `gui`
       - `shared_2`: covered by exactly two backends (`in_process+cli`, `in_process+gui`, `cli+gui`, also storing pairwise sub-counts)
       - `shared_all_3`: covered by all three backends
       - `uncovered`: `total - len(combined)`
    5. Assert exact partition identity: `only_in_process + only_cli + only_gui + shared_2 + shared_all_3 == len(combined)` and `len(combined) + uncovered == total`.
  - Any invariant violation aborts with a non-zero exit code and diagnostic diff; double-counted results can never be written to the ledger.

### 5. Monotonic Ledger Schema (`docs/bdd-coverage.json`, `schema_version = 1`)
- Privacy-safe, deterministic JSON (zero local usernames, hostnames, or absolute machine paths):
  ```json
  {
    "schema_version": 1,
    "description": "Behavior-test-only line and branch code coverage measured via chip-bdd bdd-report across in-process, cli, gui, and deduplicated combined LLVM profiles.",
    "latest": {
      "generated_utc": "2026-12-13T12:00:00Z",
      "git_sha": "abcdef1",
      "git_tag": "v0.42.0",
      "toolchain": "rustc 1.100.1 (LLVM 23.1.5)",
      "profile": "bdd-coverage",
      "drivers_executed": ["in-process", "cli", "gui"],
      "bdd_scenarios": {
        "active": 240,
        "in_process": "240/240",
        "cli": "208/208",
        "gui": "239/239",
        "total_executions": 687
      },
      "excluded_binary_wrappers": [
        "crates/chip-cli/src/main.rs",
        "crates/chip-gui/src/main.rs",
        "crates/chip-gui/src/linux_gsettings.rs"
      ],
      "scopes": {
        "core_18": {
          "crate_count": 18,
          "lines": {
            "total": 0,
            "in_process": { "covered": 0, "pct": 0.0 },
            "cli": { "covered": 0, "pct": 0.0 },
            "gui": { "covered": 0, "pct": 0.0 },
            "combined": { "covered": 0, "pct": 0.0 },
            "overlap": {
              "only_in_process": 0,
              "only_cli": 0,
              "only_gui": 0,
              "shared_2": 0,
              "shared_all_3": 0,
              "total_covered": 0,
              "uncovered": 0
            }
          },
          "branches": { "...": "same exact structure as lines" }
        },
        "all_20": { "...": "same exact structure as core_18" }
      },
      "crates": [
        {
          "name": "chip-cam",
          "group": "core",
          "files": 0,
          "lines": { "...": "total, in_process, cli, gui, combined, overlap" },
          "branches": { "...": "total, in_process, cli, gui, combined, overlap" }
        }
      ],
      "verification": {
        "set_union_exact_lines": true,
        "set_union_exact_branches": true,
        "bounds_verified": true,
        "overlap_partition_verified": true
      }
    },
    "history": [
      {
        "label": "v0.42.0",
        "git_sha": "abcdef1",
        "generated_utc": "2026-12-13T12:00:00Z",
        "core_18": {
          "lines_pct": 0.0,
          "lines_covered": 0,
          "lines_total": 0,
          "branches_pct": 0.0,
          "branches_covered": 0,
          "branches_total": 0,
          "in_process_lines_pct": 0.0,
          "cli_lines_pct": 0.0,
          "gui_lines_pct": 0.0,
          "in_process_branches_pct": 0.0,
          "cli_branches_pct": 0.0,
          "gui_branches_pct": 0.0
        },
        "all_20": { "...": "same compact summary fields" }
      }
    ]
  }
  ```
- Monotonic upsert rules (mirroring `docs/token-usage.json`):
  - `history` preserves all prior tagged/commit entries in chronological order and upserts the current `(label, git_sha)` entry cleanly without deleting older releases.
  - Shared validation function `validate_coverage_ledger(data: dict) -> list[str]` is importable directly by `scripts/update_progression.py`.

### 6. Standalone Python Unit & Negative Tests (`scripts/tests/test_bdd_coverage.py`)
- Synthetic multi-backend `llvm-cov export` fixtures testing:
  1. Line segment & branch arm extraction matching LLVM summary totals accurately (including gap regions, multi-segment lines, and skipped branch kinds).
  2. Strict path filtering: includes `crates/<lib>/src/**/*.rs`, classifies `core` (`18`) vs `samples_fixtures` (`2`), and excludes `crates/chip-bdd/`, `tests/`, `examples/`, `benches/`, `build.rs`, Cargo registry, and stdlib files.
  3. Exact set-union deduplication across `in-process`, `cli`, `gui`, and `combined`, verifying unique/shared overlap partition counts (`only_in_process`, `only_cli`, `only_gui`, `shared_2`, `shared_all_3`, `uncovered`) for both lines and branches.
  4. **Negative double-counting tests:**
     - Mutating `combined.covered` to equal naive sum `in_process + cli + gui` (exceeding true union) triggers a hard validation failure.
     - Mutating `combined` to miss a line/branch covered by `gui` (`combined != union`) triggers a hard validation failure.
     - Mutating `overlap` buckets so their sum diverges from `combined.covered` triggers a hard validation failure.
     - Denominator mismatch across drivers (`total(cli) != total(combined)`) triggers a hard validation failure.
  5. Monotonic `history` upsert preservation and `--from-exports-dir` + `--check-ledger` end-to-end CLI flow in a temporary directory.

---

## BDD Scenarios Planned

- **Zero `@ignore` scenarios untagged in `p43-m1`; zero `.feature` files modified** (strictly honoring `behavior/RULES.md` Rules 5–7; coverage tooling is developer/CI infrastructure, not a machinist/CAM user-domain capability).

---

## Verification Plan

1. **Cargo Profile & Metadata Validation:**
   - `cargo metadata --locked --format-version 1 > /dev/null`
   - `cargo check --locked --profile bdd-coverage -p chip-bdd --bin bdd-report --target-dir target/bdd-coverage-smoke` (then remove `target/bdd-coverage-smoke` or verify isolated build cleanly)
2. **Python Unit & Negative Test Suite:**
   - `python3 -m unittest discover -s scripts/tests -p 'test_*.py' -v`
3. **CLI Help & Offline Replay Smoke Check:**
   - `python3 scripts/bdd_coverage.py --help`
4. **Workspace Hygiene Check:**
   - `git status` confirms zero `.feature` or Rust `.rs` files were modified and no temporary build artifacts remain tracked.
