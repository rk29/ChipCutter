[Phase 62 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Milestone p62-m3 — Step Dispatch Tables & Negative-Test Harness Macros

**Wave:** 3 *(Sequential `chip-bdd` milestone — runs after `p62-m2` lands on `main`)*
**Branch / Worktree:** `phase-62-m3` / `../ChipCutter-wt-p62-m3`

---

## 1. Bottom Line & Goal

Remove **`-10,000` to `-19,000` net Rust LOC** inside `crates/chip-bdd/src/` with **zero `.feature` edits** by consolidating repetitive clone-mutate-assert scaffolding across all `38` `negative_tests/` files plus `param_negative_tests.rs` (`-5,500` to `-10,000` LOC) and collapsing structural step dispatch/verifier clones into `#[track_caller]`-preserving registration tables (`-4,500` to `-9,000` LOC) with verified `source_file`/`source_line` accuracy in `docs/bdd-step-graph.html`.

---

## 2. Scope & File Ownership

**Owned Scope:** `crates/chip-bdd/src/negative_tests/**`, `crates/chip-bdd/src/param_negative_tests.rs`, `crates/chip-bdd/src/steps/cli_full_parity/**`, `crates/chip-bdd/src/steps/gui/inspector_coverage/**`, `crates/chip-bdd/src/steps/gui/shell_panels_coverage/**`, `crates/chip-bdd/src/steps/mcp_edge_coverage.rs`, and the `5` `crates/chip-bdd/src/steps/*_command_parity/**` directories (`cam_config_command_parity`, `models_persistence_command_parity`, `project_tools_sketch_command_parity`, `surface_command_parity`, `workholding_placement_command_parity`).

### 2.1 Negative-Test Harness & Mutation-Table Macros (`-5,500` to `-10,000` LOC)
- **Baseline:** `crates/chip-bdd/src/negative_tests/` (`38` files, `20,894` LOC) + `param_negative_tests.rs` contain `279` tests performing `1,687` `is_ok`/`is_err` checks with repeated clone-mutate-assert blocks, hand-populated 30–50 field report/outcome structs (largest: `measurement_queries.rs` `1,457` LOC, `cli_mcp_project_clarity.rs` `1,289` LOC), and `10` duplicate local `build_default_registry()` helpers.
- **Consolidation levers in `crates/chip-bdd/src/negative_tests/mod.rs`:**
  1. **Shared registry & world harness:** Centralize one `default_registry()`, `world_with_state(...)`, `run_then_ok(...)`, and `run_then_err(...)` helper set in `negative_tests/mod.rs` and delete all `10` duplicate local `build_default_registry()` definitions.
  2. **`assert_rejects_mutations!` macro:** Accept a clean baseline state/outcome fixture, a step text (or verifier closure), an initial passing assertion check, and a declarative list of `(case_name, |fixture| mutate(fixture))` mutation entries—verifying both the baseline PASS and every mutated FAIL with descriptive panic diagnostics naming `case_name`.
  3. **`Default` fixtures & struct-update syntax (`..baseline()`):** Add `Default` (or compact `baseline_*()` builders) for large outcome/report DTOs used in `negative_tests/` so each negative test overrides only the 1–2 fields under test instead of repeating 30–50 field literals.
  4. **Rollout across all `38` `negative_tests/` files + `param_negative_tests.rs`:** Preserve **100% of existing mutation cases and negative assertions** (zero deleted negative checks; every mutated invariant still triggers an assertion error).

### 2.2 `#[track_caller]`-Preserving Step Dispatch & Verifier Registration Tables (`-4,500` to `-9,000` LOC)
- **Baseline:** Structural clustering identified `97` exact structural clusters (`500` functions, `~4,306` strictly redundant LOC plus surrounding registration boilerplate) across:
  - `steps/cli_full_parity/` (`14+` identical `when_cli_*` dispatchers)
  - `steps/gui/inspector_coverage/` (`40+` identical `dispatch_*` wrappers)
  - `steps/gui/shell_panels_coverage/` (`50+` identical match-outcome wrappers)
  - `steps/mcp_edge_coverage.rs` (`10+` identical 17-LOC dispatchers)
  - `5` `steps/*_command_parity/` directories (cloned `Then` verifiers and `When` dispatchers)
- **Design:**
  - Introduce declarative registration macros (`register_dispatch_steps!`, `register_then_verifiers!`) that expand directly at each registration call site (or invoke `#[track_caller]` helpers whose caller is the table row) so `std::panic::Location::caller()` captures the exact table-entry file and line number in `StepRegistry`.
  - **Mandatory `source_file` / `source_line` Attribution Audit:**
    - Do **not** collapse all registrations inside one non-`#[track_caller]` loop where every step resolves to the same helper line.
    - Verify via `bdd-report --catalog-json` and `python3 scripts/generate_bdd_step_graph.py --check` that every registered step retains its exact, distinct `source_file` and `source_line` pointing to its entry in the registration table.

---

## 3. Invariants

- **Zero tests, scenarios, or negative assertions removed:** Every mutation case previously asserted across all `38` `negative_tests/` files and `param_negative_tests.rs` remains executed and verified, and all `1,651` Active BDD scenarios remain unchanged.
- **Zero `.feature` file edits** (`git diff behavior/` is empty).
- **Accurate step-graph source attribution:** `bdd-report --catalog-json` emits distinct, accurate `source_file` and `source_line` entries for every macro-registered step, and `generate_bdd_step_graph.py --check` passes (regenerate `docs/bdd-step-graph.html` only if line numbers moved as expected, or confirm `--check` parity at milestone close).
- **`honesty_guards` (`19/19`) passes at `0` allowlists**, including `driver_call_fanout_ceiling <= 5` and `MAX_TOTAL_TRY_FNS == 2`.
- **Zero `.rs` files `> 2,500` LOC.**

---

## 4. Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-bdd --lib --test honesty_guards --test behavior_scenarios -- \
  all_discovered_feature_steps_are_bound all_feature_personas_are_defined no_runner_mechanic_tags_in_feature_files no_ambiguous_adjacent_contextual_ops
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-bdd --all-targets -- -D warnings
# Verify catalog source_file/source_line accuracy (no collapsed single-line macro bug):
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo run --release --locked -p chip-bdd --bin bdd-report -- --catalog-json > /tmp/p62_m3_catalog.json
python3 -c 'import json; d=json.load(open("/tmp/p62_m3_catalog.json")); locs=[(s.get("source_file"),s.get("source_line")) for s in d.get("steps",[])]; print("steps:", len(locs), "distinct_locs:", len(set(locs)))'
rm -f /tmp/p62_m3_catalog.json
python3 scripts/generate_bdd_step_graph.py
python3 scripts/generate_bdd_step_graph.py --check
WGPU_BACKEND=vulkan CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported --fail-on-ignored
git diff --stat behavior/
```
