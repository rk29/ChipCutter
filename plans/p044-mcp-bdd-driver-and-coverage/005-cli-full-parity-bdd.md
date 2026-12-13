# Milestone p44-m5 Implementation Plan — Complete `chip-cli` Subcommand & Flag Matrix BDD Parity

## Goal

Exercise all `54/118` previously uncalled `chip-cli` leaf subcommands and verification/analysis flags end-to-end through `CliDriver` (with cross-driver parity across `InProcess`, `GUI`, and `MCP` wherever semantically shared, and strictly justified `NotApplicableToDriver` classification only for genuinely CLI-flag-only checks) by untagging `6` scenarios in `behavior/automation/cli_full_subcommand_parity.feature`—driving `chip-cli` line and branch coverage sharply upward from its `v0.43.0` baseline (`41.36%` L / `30.57%` B; `8,124` uncovered lines, `1,890` uncovered branches) while preserving the `768 KiB` Windows stack guard and CLI docgen/skill parity.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-44-m5` / `../ChipCutter-wt-p44-m5`
- **Target Coverage Footprint (`v0.43.0` ledger):**
  - `chip-cli`: `5,731 / 13,855` lines (`41.36%`, `8,124` uncovered) and `832 / 2,722` branches (`30.57%`, `1,890` uncovered) across `40` files—concentrated in uncalled CRUD/inspection/analysis leaf subcommands across `commands/{project,setup,op,keepout,tools,workholding,posts,generate_sample,verify_gcode,validate_sim_build,measure}.rs`.
- **Files:**
  - `crates/chip-bdd/src/steps/params/gui_mcp.rs` *(or a focused `cli_parity` section in `crates/chip-bdd/src/steps/params/`)* — compact closed-set `kebab-case` `StepParam` enums grouping the CLI parity command families (`CliCommandGroup`, `VerifyGcodeFlagCase`, etc.) to stay clean under `behavior/RULES.md` Rules 1 & 4
  - `crates/chip-bdd/src/steps/cli_parity.rs` *(NEW)* & `crates/chip-bdd/src/steps/mod.rs` — step bindings orchestrating complete project, setup, op, keepout, tool/preset/material, workholding, post/sample, and `verify-gcode`/`validate`/`simulate`/`measure` flag-matrix workflows
  - `crates/chip-bdd/src/driver/mod.rs` & `crates/chip-bdd/src/driver/{cli,in_process,gui,mcp}/` — wire `CliDriver` invocations covering every one of the `54` leaf subcommands and flags (both JSON and human-readable output assertions where relevant), plus matching `InProcess`/`Gui`/`Mcp` implementations for shared domain workflows and clean `StepError::NotApplicableToDriver` only for strictly CLI-only flags/commands (`generate-sample-step`, `--benchmark`, `--export-stock-stl`, `--report`, `--units-fallback`, `--arc-ijk`, `--rapid-tol`, `--strict`, etc.)
  - `crates/chip-bdd/src/p44_negative_tests.rs` — Rule 4 negative unit tests for every new `StepParam` enum/variant and CLI error exit-code assertions (invalid subcommand flags, `--strict` verification failure, missing entity/target errors)
  - `crates/chip-cli/src/commands/` *(only if exercising previously uncalled subcommands uncovers real bugs in argument handling, exit codes, or serialization)*
  - `behavior/automation/cli_full_subcommand_parity.feature` — untag `6` scenarios
- **New Dependencies:** None.
- **Invariants Preserved:**
  - `cli_parser_fits_inside_small_windows_stack` (`768 KiB` stack ceiling in `crates/chip-cli/src/main.rs`) remains green.
  - `cli_docs_parity` and `cli_skill_parity` remain `100%` green (if any CLI bugfix touches help/flag docs, regenerate `docs/cli-reference.{md,html}` and update `skills/chipcutter-cli/` in lockstep).
  - Zero `Not Yet Supported` rows across all `4` drivers (`in-process`, `cli`, `gui`, `mcp`); `NotApplicableToDriver` is used **only** for genuinely CLI-specific flags/subcommands with no equivalent surface on non-CLI drivers.
  - Zero edits to any of the `83` pre-existing `.feature` files (`behavior/RULES.md` Rule 5).
  - Every new or touched `.rs` file stays strictly `<= 2,500` LOC.

---

## Proposed Changes

### 1. Full 54-Subcommand & Flag Coverage Matrix (`CliDriver` + Shared Drivers)
Organize all `54/118` previously uncalled `chip-cli` leaf subcommands and flags into `6` cohesive, realistic operator workflows so every command runs against real project state and asserts observable persisted/JSON/exit-code outcomes (never hollow `--help` invocations):

1. **Project & Multi-Model Lifecycle (`project` + `workholding`):**
   - `project swap-machine` (swap machine profile on existing project, verify machine/spindle/travel updates)
   - `project add-model`, `project list-models`, `project remove-model` (add second model, assert list output, remove cleanly and verify persisted `.chip.toml`)
   - `workholding add-model`, `workholding remove` (attach custom STEP fixture model, verify persistence, remove cleanly)
2. **Setup CRUD, Ordering, Targets, & Post/Rotary Configuration (`setup`):**
   - `setup list`, `setup list-parts`, `setup add`, `setup duplicate`, `setup remove`, `setup reorder`
   - `setup set-rotary`, `setup set-post`, `setup set-target-bodies`
   - Verify ordering, cloned parameters, rotary axis configuration, post override, and target-body filtering persist cleanly across reload.
3. **Operation Inspection, Selection, Lifecycle, & Ordering (`op`):**
   - `op list`, `op inspect`, `op select`, `op unsuppress`, `op duplicate`, `op remove`, `op reorder`
   - Verify suppression → unsuppression round-trip, selection binding update, duplication, reordering, and removal produce deterministic persisted project state and JSON inspection output.
4. **Keepout Zone Full CRUD & Setup Linking (`keepout`):**
   - `keepout list`, `keepout add`, `keepout edit`, `keepout remove`, `keepout unlink`, `keepout apply-to-setup`
   - Verify keepout bounds/height edits, linking to a setup via `apply-to-setup`, unlinking, and deletion cleanly update setup collision configuration.
5. **Tool Library, Derived Presets, Materials, & Machine Sync (`tools` + `list-posts` + `generate-sample-step`):**
   - `tools inspect`, `tools edit`, `tools duplicate`, `tools remove`, `tools prune-unused`, `tools sync-from-machine`
   - `tools preset add`, `tools preset delete`, `tools materials`
   - `list-posts` (verify built-in post catalog listing) and `generate-sample-step` (generate sample STEP to temp path and verify valid loadable STEP bytes)
6. **Standalone G-Code Verification, Validate/Generate, Benchmark Simulation, & Entity Metrology (`verify-gcode`, `validate`, `simulate`, `measure`):**
   - `verify-gcode` full flag matrix: `--target`, `--tool-library`, `--units-fallback`, `--arc-ijk`, `--rapid-tol`, `--strict`, `--export-stock-stl`, `--report` (including both clean-pass and `--strict` non-zero exit failure paths, plus validating exported STL and JSON/Markdown report files)
   - `validate --generate` (end-to-end validation + toolpath generation in one invocation)
   - `simulate --benchmark --export-stock-stl` (benchmark timing metrics + non-empty residual stock STL verification)
   - `measure --entities` (CAD entity metrology output matching exact `f64` reference dimensions)

### 2. Clean Cross-Driver Semantics (`InProcess`, `CLI`, `GUI`, `MCP`)
- For scenarios representing shared domain workflows (e.g., setup/op/keepout/tool/workholding lifecycle), execute the equivalent assertions on `InProcess`, `GUI`, and `MCP` as well as `CLI` so 4-driver behavioral parity stays maximally strong.
- For scenarios or steps testing strictly CLI-specific switches (`generate-sample-step`, `verify-gcode --units-fallback/--arc-ijk/--rapid-tol/--strict/--export-stock-stl/--report`, `simulate --benchmark --export-stock-stl`, `validate --generate`), return `StepError::NotApplicableToDriver` cleanly on non-CLI drivers (`InProcess`, `GUI`, `MCP`)—never `NotYetSupported`.
- Keep all CLI invocations running inside `CliDriver` via the in-process `chip_cli::run_from_args` / command dispatch path already used by `bdd-report` so LLVM source-based instrumentation in `p44-m7` captures `100%` of the executed `chip-cli` lines and branches inside the `cli` profile.

### 3. Rule 4 Negative Tests & CLI Regression Guards
- Add Rule 4 negative unit tests in `crates/chip-bdd` validating every new `StepParam` enum token and verifying CLI error paths (`verify-gcode --strict` on colliding G-code, invalid target/ID references on `remove`/`edit`/`inspect`) return structured non-zero errors rather than panicking.
- Verify `cli_parser_fits_inside_small_windows_stack`, `cli_docs_parity`, and `cli_skill_parity` remain completely green.

---

## BDD Scenarios Planned

Untags **`6` scenarios** in **`1` new `.feature` file** (bringing cumulative Phase 44 active totals from `271` after `p44-m4` to `277` across `94` `.feature` files):

| Feature File | Scenarios Untagged | Subcommands / Flags Exercised | 4-Driver Expectation |
|---|---:|---|---|
| `behavior/automation/cli_full_subcommand_parity.feature` | `6` | All `54/118` previously uncalled `chip-cli` leaf subcommands & flags (`project`, `workholding`, `setup`, `op`, `keepout`, `tools`, `list-posts`, `generate-sample-step`, `verify-gcode` full flag matrix, `validate --generate`, `simulate --benchmark --export-stock-stl`, `measure --entities`) | `CLI` executes `6/6`; `InProcess`/`GUI`/`MCP` pass shared workflow scenarios and cleanly report `NotApplicableToDriver` only on strictly CLI-flag-only scenarios (`0` NYS) |

- **Rule 4 Negative Tests:** Every new `StepParam` enum variant and negative CLI error path covered by unit tests in `crates/chip-bdd`.

---

## Verification Plan

1. **Formatting & Lints:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
2. **CLI Stack Guard, Docgen Parity, & Unit Tests:**
   - `cargo test --locked -p chip-cli` (explicitly confirming `cli_parser_fits_inside_small_windows_stack` under `768 KiB` stack passes)
   - `cargo test --locked -p chip-cli --test cli_docs_parity --test cli_skill_parity`
   - `WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd`
3. **4-Driver BDD Execution & Multi-Seed Parity:**
   - `CHIP_BDD_DRIVER=cli WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=in-process WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=gui WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=mcp WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd`
   - `WGPU_BACKEND=vulkan CHIP_BDD_SEEDS=3 cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported`
4. **Step-Stats Parity & Hygiene Audits:**
   - `cargo run --locked -p chip-bdd --bin bdd-report -- --step-stats`
   - `python3 scripts/update_progression.py --check-step-stats-parity`
   - Confirm zero modifications to any of the `83` pre-existing `.feature` files and every modified/added `.rs` file stays `<= 2,500` LOC.
