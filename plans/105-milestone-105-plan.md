# Milestone 105 Implementation Plan — Multi-Driver Parity CI Gate, CLI Reference & Spec Sync, & Phase 28 Verification

## Goal

Lock in permanent **0 `Not Yet Supported`** multi-driver parity across `in-process` (`161/161`), `cli` (`146/146`), and `gui` (`160/160`) via strict CI and `bdd-report` enforcement, synchronize all CLI/BDD architecture documentation and user-facing command references, and verify the complete workspace across every release gate.

---

## Proposed Changes

### 1. Strict Parity Gate in `bdd-report` & CI (`chip-bdd`, `.github/workflows/ci.yml`)
- **Add `--fail-on-unsupported` flag to `bdd-report`** (`crates/chip-bdd/src/bin/bdd_report.rs`):
  - Exits non-zero if any selected driver reports `unsupported_by_driver > 0` (while continuing to allow `not_applicable_to_driver` for permanently out-of-surface scenarios).
  - Add a unit test in `crates/chip-bdd/src/tests.rs` verifying `--fail-on-unsupported` / `MultiDriverReport::has_unsupported()` behavior.
- **Update `.github/workflows/ci.yml`:**
  - Run `cargo run --release -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported` so any future PR that adds a new BDD scenario without wiring both `CliDriver` and `GuiDriver` (or marking a genuinely single-surface action `NotApplicableToDriver`) is caught immediately in CI!
  - Publish the full 3-driver parity table to `$GITHUB_STEP_SUMMARY`.

### 2. Documentation & Specification Sync (`specs/`, `README.md`, `DEVELOPMENT.md`)
- **`specs/09-persistence-cli.md`:** Document the complete composable CLI noun-verb grammar (`project`, `setup`, `sketch`, `op`, `keepout`, `tools`, `machines`, `posts`, `measure`, `reach`, `advisor`, `generate`, `validate`, `simulate`, `build`, `bundle`), `--json` schemas, `--config-dir` / `CHIPCUTTER_CONFIG_DIR`, and `768 KiB` stack-size boxing convention.
- **`specs/12-behavior-testing.md`:** Update the multi-driver parity table and `--fail-on-unsupported` CI enforcement contract; record the finalized `BddDriver` trait surface and headless `ChipCutterApp` driver integration.
- **`specs/10-roadmap.md`:** Mark **Phase 28 (M101–M105)** Completed.
- **`README.md`:** Update the CLI quick-reference examples to highlight scriptable project authoring, `generate`, `measure`, `reach`, `advisor`, and `posts` commands.

### 3. Clean Up Redundant Non-Golden CLI Smoke Overlap (If Any)
- Audit `crates/chip-cli/tests/cli_end_to_end.rs` one final time: ensure all 6 byte-for-byte golden G-code regression tests, CPU-vs-GPU benchmark parity, undercut `.chipz` byte-for-byte parity, and the Windows `768 KiB` stack guard remain untouched and green.

---

## Verification Plan

- `cargo fmt --all -- --check`
- `cargo clippy --locked --workspace --all-targets -- -D warnings`
- `cargo clippy -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings`
- `cargo deny check` & `cargo deny --no-default-features --features chip-gui/flatpak-portal check`
- `cargo test --release --workspace`
- `CHIP_BDD_DRIVER=all CHIP_BDD_SEEDS=3 cargo test --release -p chip-bdd --test behavior_scenarios`
- `cargo run --release -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported` — MUST print:
  - `in-process`: `161 / 161` Applicable (`0` Not Yet Supported, `0` N/A)
  - `cli`: `146 / 146` Applicable (`0` Not Yet Supported, `15` N/A)
  - `gui`: `160 / 160` Applicable (`0` Not Yet Supported, `1` N/A)
- Smoke-test `chipcutter --help` and key subcommand `--help` pages outside the repository directory.
