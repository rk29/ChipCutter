[Phase 63 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Milestone p63-m1 — Non-Runtime Coverage Exclusions & Tier 1 Fixtures, Demos, & Post Coverage

**Wave:** 1 *(Sequential foundation milestone — branches from `v0.62.0` / `main`)*
**Branch / Worktree:** `phase-63-m1` / `../ChipCutter-wt-p63-m1`

---

## 1. Bottom Line & Goal

Clean up non-runtime library coverage instrumentation in `scripts/bdd_coverage.py` (excluding `crates/chip-cli/src/docgen/{mod,render_html,render_md}.rs` and `crates/chip-gui/src/app/self_test.rs` alongside `main.rs` and `linux_gsettings.rs`) and add `~20–24` rule-compliant scenarios/outline rows closing `chip-fixtures`, `chip-demos`, and `chip-post` gaps — lifting `chip-fixtures` to `~95%` lines and **`>= 80.0%` branches**, `chip-demos` to `~96%` lines, and `chip-post` to **`>= 80.0%` lines** (`~89%` lines / `~73–76%` branches) while keeping all `166` pre-existing `.feature` files untouched.

---

## 2. Scope & Deliverables

### 2.1 Non-Runtime Coverage Exclusion Cleanup (`scripts/bdd_coverage.py`, `scripts/tests/test_bdd_coverage.py`)
- **Why:**
  - `crates/chip-cli/src/docgen/{mod,render_html,render_md}.rs` (`1,447` lines / `168` branches) is not wired into any `chipcutter` CLI subcommand and is invoked only by `examples/generate_cli_docs.rs` and `tests/cli_docs_parity.rs`.
  - `crates/chip-gui/src/app/self_test.rs` (`594` lines / `~148` branches) is the `--self-test` screenshot-capture harness (`0%` exercised by user-facing BDD).
- **Changes:**
  - Add the four exact repo-relative paths to `EXCLUDED_BINARY_WRAPPERS` (or an explicit union reported cleanly under `excluded_binary_wrappers` in `docs/bdd-coverage.json` so `schema_version = 2` backward compatibility and `scripts/update_progression.py --check-coverage-ledger` stay intact):
    - `crates/chip-cli/src/docgen/mod.rs`
    - `crates/chip-cli/src/docgen/render_html.rs`
    - `crates/chip-cli/src/docgen/render_md.rs`
    - `crates/chip-gui/src/app/self_test.rs`
  - Update `scripts/tests/test_bdd_coverage.py`:
    - Replace `crates/chip-gui/src/app/self_test.rs` in the synthetic included-file test fixtures (previously asserting `self_test.rs` was not excluded) with a genuine runtime `chip-gui` source file (for example `crates/chip-gui/src/app/status_bar.rs`).
    - Add explicit unit assertions proving `classify_source_path` excludes `crates/chip-gui/src/app/self_test.rs` and all three `crates/chip-cli/src/docgen/*.rs` files while keeping runtime `chip-cli` and `chip-gui` modules included, and confirming `docs/bdd-coverage.json` validation reports the full exclusion list cleanly.

### 2.2 Built-In Sample Gallery Extensions, Starter Mode, & `builtin://` URI Security (`chip-fixtures`, `chip-demos`)
- **Target:** `chip-fixtures` `76.61% -> ~95%` lines (`+615–655` L) and **`68.33% -> >= 80.0%` branches** (`~85%` B); `chip-demos` `83.42% -> ~96%` lines (`+1,100` L).
- **New `.feature` files (zero edits to existing `behavior/project/builtin_sample_*.feature` or `persistence_security_and_migration.feature`):**
  1. `behavior/project/builtin_sample_gallery_extensions.feature` (`~8` scenarios/rows):
     - `Scenario Outline:` opening, validating with zero warnings/errors, and generating non-empty toolpaths for the **`7` built-in Welcome Gallery samples currently unexercised by BDD**:
       - `sheet-nesting-shared-tabs` (`SheetNestingSharedTabs`)
       - `mirrored-pair-brackets` (`MirroredPairBrackets`)
       - `batch-rectangular-array` (`BatchRectangularArray`)
       - `polar-radial-array` (`PolarRadialArray`)
       - `vertical-wall-bar-rounding` (`VerticalWallBarRounding`)
       - `stl-prismatic-25d` (`StlPrismatic25d`)
       - `multi-feature-bracket-tilted` (`MultiFeatureBracketTilted`)
     - Starter `--empty` sample project mode (opening an empty starter project with valid default setup/machine configuration and zero operations).
     - Built-in sample alias resolution (opening a sample by documented alias slug) and single-fault unknown/invalid sample slug rejection.
  2. `behavior/project/builtin_sample_uri_security.feature` (`~4` outline rows):
     - `Scenario Outline:` single-fault project-load rejections for unsafe or invalid `builtin://sample/...` model URIs written on disk in `Given` (controlled fixture exception per [`behavior/RULES.md`](../../behavior/RULES.md)):
       - `malformed-builtin-uri` (missing host/path structure)
       - `path-traversal-builtin-uri` (`builtin://sample/../...`)
       - `multi-slash-builtin-uri` (nested or extra path segments)
       - `unregistered-builtin-sample-uri` (unknown sample asset slug)
     - Assert specific rejection reason and zero loaded models for each fault class.

### 2.3 Extended Post-Processor Dialects, Datum Probe Headers, & Rotary Unwind (`chip-post`)
- **Target:** `chip-post` `77.77% -> ~89%` lines (`+295` L) and `61.78% -> ~73–76%` branches (`+68–86` B).
- **New `.feature` files (`11–12` scenarios total):**
  1. `behavior/post/fixture_datum_probe_headers.feature` (`4` scenarios):
     - Post a modular fixture-plate setup anchored directly to a datum pin under GRBL, verifying WCS datum header comments and `G38.2` / `G10 L20` probe-datum comment blocks.
     - Post a modular fixture-plate setup offset from a datum pin under GRBL (randomized `$dx`/`$dy` offset variables), verifying exact offset callouts in posted headers.
     - Post a modular fixture-plate setup under LinuxCNC with extended work offset `G59.1`, verifying extended WCS selection and LinuxCNC datum/probe headers.
     - Post with probe-datum header emission disabled, verifying datum comment omission while retaining safe motion output.
  2. `behavior/post/arc_modes_and_linearization.feature` (`5` scenarios):
     - Post pocket/helical-bore toolpaths with a profile configured for `G90.1` absolute IJK mode, verifying `G90.1` header emission and absolute arc centers.
     - Post with `R`-format arc mode enabled, verifying `R` word emission (and no `I`/`J` conflict) within safe sweep bounds.
     - Post with `allow_arcs = false`, verifying complete chord linearization (`G1` moves, zero `G2`/`G3` commands).
     - Post with `allow_helical_arcs = false`, verifying helical ramps linearize to `G1` while planar arcs remain intact.
     - Post with semicolon comments, `max_line_length` line wrapping, and `ManualPause` (`M0`) tool change mode, verifying `;` comment syntax, bounded line length, and `M0` pause output.
  3. `behavior/post/rotary_swap_and_interop_unwind.feature` (`2–3` scenarios):
     - Post a multi-operation continuous 4th-axis rotary setup, verifying zero spurious full-revolution unwind commands between consecutive operations.
     - Post a cylindrical rotary-wrap setup configured for `ReplaceX` axis mapping, verifying `A` rotary output replacing the linear axis without conflicting dual-axis moves.

---

## 3. Clean Harness & Guard Discipline

- **Reuse Phase 62 macros:** Define all new closed-set lowercase ASCII `kebab-case` `StepParam` enums via `define_step_param!` in `crates/chip-bdd/src/steps/params/` (`<= 8` variants per enum where needed, zero single-variant enums, zero unconstrained string/float wildcards). Use `ensure_step!`, `ensure_approx_eq!`, `require_state!`, and `define_capture_verifiers!` in `crates/chip-bdd/src/steps/`.
- **Deterministic negative tests:** Add domain-named negative verifier tests (for example `crates/chip-bdd/src/negative_tests/post_dialects_and_samples.rs` — zero `pNN` filenames) using `assert_rejects_mutations!` covering every new `Then` verifier.
- **Driver routing:** Route every step through `world.driver` using existing `CliDriver::with_project_workspace` + `cli_args!`, `McpDriver::open_surface_session`, and `UiDriver` / `driver/gui/ui_driver.rs` (`zero_gui_driver_when_project_command_shortcuts` and `driver_call_fanout_ceiling <= 5` intact).
- **Contract stability:** `git diff behavior/` contains strictly newly added `.feature` files (`0` modifications to the `166` pre-existing `.feature` files).

---

## 4. Verification Commands

```bash
python3 -m unittest discover -s scripts/tests -v
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-bdd --lib --test honesty_guards --test behavior_scenarios -- \
  all_discovered_feature_steps_are_bound all_feature_personas_are_defined no_runner_mechanic_tags_in_feature_files no_ambiguous_adjacent_contextual_ops
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-project --test command_encapsulation_guard
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo run --release --locked -p chip-bdd --bin bdd-report -- --step-stats
python3 scripts/update_progression.py --check-step-stats-parity
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-bdd --all-targets -- -D warnings
WGPU_BACKEND=vulkan CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported --fail-on-ignored
find crates -name '*.rs' -exec wc -l {} + | awk '$1 > 2500 && $2 != "total"'
```
